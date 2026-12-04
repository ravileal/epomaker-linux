//! The macro recorder: it listens to **this app's own** keyboard events and
//! turns them into the same `press(…) delay(…) release(…)` line the editor
//! already speaks.
//!
//! # What it records, and what it does not
//!
//! It reads `egui`'s input queue, so it sees the keys pressed while the window
//! has focus — nothing else. The vendor records with a system-wide keyboard hook
//! (`keydown`/`keyup` plus the mouse), because its editor records while you use
//! another program. That needs a global hook (libuinput/`SetWindowsHookEx` style
//! privileges, or an X11 grab that steals input from every window), which this
//! GUI does not install: capturing keys outside the app is out of scope and is
//! declared as such in the coverage record. What is here is honest in-app
//! capture: press, release and the delay between them, with the modifiers that
//! were held.
//!
//! The result never writes: it is a text line handed to the macro editor, which
//! still goes through the one confirmation and the one write engine.

use eframe::egui;
use egui::{Key, Modifiers};

use royuan_codec::macro_edit::{Macro, MacroEvent, MOD_LALT, MOD_LCTRL, MOD_LGUI, MOD_LSHIFT};

/// One captured key event, in the order they happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordedKey {
    /// HID usage, `0x04..=0xEF`.
    pub usage: u8,
    /// Modifier mask held at the event, `MOD_*` bits.
    pub mods: u8,
    /// `true` for a press, `false` for a release.
    pub down: bool,
    /// Milliseconds that follow this event (the wire's delay field).
    pub delay_ms: u16,
}

/// In-app key capture.
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    active: bool,
    events: Vec<RecordedKey>,
    /// `egui` time of the last captured event, seconds.
    last: f64,
    /// How many events were dropped for lack of a HID usage (F13+, media keys
    /// `egui` names but the macro format does not).
    dropped: usize,
}

impl Recorder {
    /// Start a capture at `now` (the frame time, in seconds).
    pub fn start(&mut self, now: f64) {
        self.active = true;
        self.events.clear();
        self.last = now;
        self.dropped = 0;
    }

    /// Stop and hand back what was captured. The recorder keeps the events so
    /// the page can still render a preview after the stop.
    pub fn stop(&mut self) -> Vec<RecordedKey> {
        self.active = false;
        self.events.clone()
    }

    /// Whether a capture is running.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Captured events so far.
    pub fn events(&self) -> &[RecordedKey] {
        &self.events
    }

    /// Keys the macro format cannot name, refused during this capture.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Forget everything, including the last capture.
    pub fn clear(&mut self) {
        self.active = false;
        self.events.clear();
        self.dropped = 0;
    }

    /// Record one key event. `now` is the frame time; the gap to the previous
    /// event becomes that event's delay, which is where the wire keeps it.
    ///
    /// Returns whether the event was captured.
    pub fn feed(&mut self, key: Key, modifiers: Modifiers, pressed: bool, now: f64) -> bool {
        if !self.active {
            return false;
        }
        let Some(usage) = key_to_usage(key) else {
            self.dropped += 1;
            return false;
        };
        let delay = ((now - self.last).max(0.0) * 1000.0).round();
        let delay = delay.min(f64::from(u16::MAX)) as u16;
        if let Some(previous) = self.events.last_mut() {
            previous.delay_ms = delay;
        }
        self.last = now;
        self.events.push(RecordedKey {
            usage,
            mods: mods_mask(&modifiers),
            down: pressed,
            delay_ms: 0,
        });
        true
    }

    /// The capture as a `Macro`: name, one repeat, the events in order.
    pub fn to_macro(&self, name: &str) -> Macro {
        Macro {
            name: name.to_string(),
            repeat: 1,
            events: self
                .events
                .iter()
                .map(|record| MacroEvent::Key {
                    usage: record.usage,
                    mods: record.mods,
                    down: record.down,
                    delay_ms: record.delay_ms,
                })
                .collect(),
        }
    }

    /// The capture as the editor's own line, for `slot`.
    pub fn to_text(&self, slot: usize, name: &str) -> Option<String> {
        if self.events.is_empty() {
            return None;
        }
        Some(self.to_macro(name).to_text(slot))
    }
}

/// Drain this frame's key events into the recorder.
///
/// `egui` reports a key press and its release as separate [`egui::Event::Key`]
/// values, with the modifiers held at that instant — exactly what the wire's
/// record needs. Only [`egui::Event::Key`] is read: text, pointer and IME events
/// are not part of a keyboard macro.
pub fn capture(ui: &egui::Ui, recorder: &mut Recorder) -> usize {
    if !recorder.is_active() {
        return 0;
    }
    let (events, now) = ui.input(|input| (input.events.clone(), input.time));
    let mut captured = 0;
    for event in events {
        if let egui::Event::Key {
            key,
            pressed,
            modifiers,
            repeat,
            ..
        } = event
        {
            // An auto-repeat is the same physical press held down: recording it
            // would replay a stutter the operator never made.
            if repeat {
                continue;
            }
            if recorder.feed(key, modifiers, pressed, now) {
                captured += 1;
            }
        }
    }
    captured
}

/// HID usage for an `egui` key, or `None` when the macro format cannot name it.
///
/// The names follow [`royuan_codec::macro_edit::key_name`]: letters `A`..`Z`,
/// digits `1`..`0`, and the named keys (`Enter`, `Space`, `Left`, …). Anything
/// else is refused instead of invented.
pub fn key_to_usage(key: Key) -> Option<u8> {
    Some(match key {
        Key::A => 0x04,
        Key::B => 0x05,
        Key::C => 0x06,
        Key::D => 0x07,
        Key::E => 0x08,
        Key::F => 0x09,
        Key::G => 0x0A,
        Key::H => 0x0B,
        Key::I => 0x0C,
        Key::J => 0x0D,
        Key::K => 0x0E,
        Key::L => 0x0F,
        Key::M => 0x10,
        Key::N => 0x11,
        Key::O => 0x12,
        Key::P => 0x13,
        Key::Q => 0x14,
        Key::R => 0x15,
        Key::S => 0x16,
        Key::T => 0x17,
        Key::U => 0x18,
        Key::V => 0x19,
        Key::W => 0x1A,
        Key::X => 0x1B,
        Key::Y => 0x1C,
        Key::Z => 0x1D,
        Key::Num1 => 0x1E,
        Key::Num2 => 0x1F,
        Key::Num3 => 0x20,
        Key::Num4 => 0x21,
        Key::Num5 => 0x22,
        Key::Num6 => 0x23,
        Key::Num7 => 0x24,
        Key::Num8 => 0x25,
        Key::Num9 => 0x26,
        Key::Num0 => 0x27,
        Key::Enter => 0x28,
        Key::Escape => 0x29,
        Key::Backspace => 0x2A,
        Key::Tab => 0x2B,
        Key::Space => 0x2C,
        Key::Minus => 0x2D,
        Key::Equals => 0x2E,
        Key::OpenBracket => 0x2F,
        Key::CloseBracket => 0x30,
        Key::Backslash => 0x31,
        Key::Semicolon => 0x33,
        Key::Quote => 0x34,
        Key::Backtick => 0x35,
        Key::Comma => 0x36,
        Key::Period => 0x37,
        Key::Slash => 0x38,
        Key::Home => 0x4A,
        Key::PageUp => 0x4B,
        Key::Delete => 0x4C,
        Key::End => 0x4D,
        Key::PageDown => 0x4E,
        Key::ArrowRight => 0x4F,
        Key::ArrowLeft => 0x50,
        Key::ArrowDown => 0x51,
        Key::ArrowUp => 0x52,
        _ => return None,
    })
}

/// `MOD_*` mask for the modifiers held at an event.
///
/// `egui` cannot tell left from right for Shift and Control, so the left bit is
/// the one set; the macro format has both and the wire accepts either, but
/// claiming the right key would be a measurement the app did not make. On
/// Linux `Modifiers::command` is `ctrl`, so it is deliberately not read as the
/// Windows key: only `mac_cmd` maps to the GUI bit.
pub fn mods_mask(modifiers: &Modifiers) -> u8 {
    let mut mask = 0u8;
    if modifiers.mac_cmd {
        mask |= MOD_LGUI;
    } else if modifiers.ctrl {
        mask |= MOD_LCTRL;
    }
    if modifiers.shift {
        mask |= MOD_LSHIFT;
    }
    if modifiers.alt {
        mask |= MOD_LALT;
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_and_its_release_become_the_editor_line() {
        let mut recorder = Recorder::default();
        recorder.start(10.0);
        assert!(recorder.feed(Key::A, Modifiers::NONE, true, 10.0));
        assert!(recorder.feed(Key::A, Modifiers::NONE, false, 10.12));
        let events = recorder.events();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].usage, 0x04);
        assert!(events[0].down && !events[1].down);
        // The delay belongs to the event it follows, which is where the wire
        // stores it.
        assert_eq!(events[0].delay_ms, 120);
        assert_eq!(events[1].delay_ms, 0);

        let text = recorder.to_text(3, "Gravação").expect("linha");
        assert_eq!(
            text,
            "macro(3) name=\"Gravação\": press(A) delay(120) release(A)"
        );
        // And the editor's own parser accepts what the recorder produced.
        let (slot, macro_) = Macro::parse_text(&text).expect("o texto gerado tem de ser válido");
        assert_eq!(slot, 3);
        // The parser keeps the delay as its own step; the key events are two.
        let keys = macro_
            .events
            .iter()
            .filter(|event| matches!(event, MacroEvent::Key { .. }))
            .count();
        assert_eq!(keys, 2);
    }

    #[test]
    fn the_modifiers_travel_with_the_event() {
        let mut recorder = Recorder::default();
        recorder.start(0.0);
        let ctrl = Modifiers {
            ctrl: true,
            ..Default::default()
        };
        recorder.feed(Key::C, ctrl, true, 0.0);
        recorder.feed(Key::C, ctrl, false, 0.05);
        let text = recorder.to_text(1, "copia").expect("linha");
        assert!(text.contains("press(C, mods=lctrl)"), "{text}");
        assert!(text.contains("delay(50)"), "{text}");
    }

    #[test]
    fn a_key_the_format_cannot_name_is_refused_not_invented() {
        let mut recorder = Recorder::default();
        recorder.start(0.0);
        assert!(!recorder.feed(Key::F13, Modifiers::NONE, true, 0.0));
        assert!(
            recorder.events().is_empty(),
            "nada gravado para uma tecla sem nome"
        );
        assert_eq!(recorder.dropped(), 1);
        assert!(recorder.to_text(0, "x").is_none());
        // A named key still works, and every macro name round-trips.
        for key in [Key::Space, Key::Enter, Key::ArrowLeft, Key::Num7] {
            let usage = key_to_usage(key).expect("tecla nomeada");
            assert!(
                royuan_codec::macro_edit::parse_key(&royuan_codec::macro_edit::key_name(usage))
                    .is_some(),
                "{key:?} gerou um nome que o parser não lê"
            );
        }
        assert!(
            key_to_usage(Key::Copy).is_none(),
            "atalho de edição não é tecla de macro"
        );
    }

    #[test]
    fn an_idle_recorder_ignores_events() {
        let mut recorder = Recorder::default();
        assert!(!recorder.feed(Key::A, Modifiers::NONE, true, 0.0));
        assert!(recorder.events().is_empty());
        recorder.start(0.0);
        recorder.feed(Key::A, Modifiers::NONE, true, 0.0);
        assert_eq!(recorder.stop().len(), 1);
        assert!(!recorder.is_active());
        assert!(
            !recorder.feed(Key::B, Modifiers::NONE, true, 0.1),
            "parado não grava"
        );
        recorder.clear();
        assert!(recorder.events().is_empty());
    }

    #[test]
    fn the_shift_and_alt_bits_are_the_left_ones() {
        let mask = mods_mask(&Modifiers {
            shift: true,
            alt: true,
            ..Default::default()
        });
        assert_eq!(mask, MOD_LSHIFT | MOD_LALT);
        assert_eq!(mods_mask(&Modifiers::NONE), 0);
    }
}
