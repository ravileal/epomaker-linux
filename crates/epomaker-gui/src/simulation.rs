//! Synthetic input for the two test screens: the same rows, without evdev.
//!
//! The demo exists so the counters can be exercised on a machine with no
//! keyboard node, no permission on `/dev/input` and no board attached. It does
//! **not** open, grab or write anything: it pushes [`RawEvent`]s into the very
//! log the reader fills, stamped with the current wall clock, and the page
//! marks the mode on screen so a synthetic row is never mistaken for a real
//! one.
//!
//! The script is fixed and small on purpose: three key presses for the
//! keyboard, one move plus a click and a wheel notch for the mouse. Every code
//! is a real evdev code the page already names, so nothing is invented.

use crate::rawinput::{self, InputKind, RawEvent, RawPanel, MAX_EVENTS};

/// One scripted event relative to the start of the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimStep {
    pub relative: bool,
    pub code: u16,
    pub value: i32,
    /// Milliseconds after the previous step.
    pub gap_ms: i64,
}

const fn key(code: u16, value: i32, gap_ms: i64) -> SimStep {
    SimStep {
        relative: false,
        code,
        value,
        gap_ms,
    }
}

const fn axis(code: u16, value: i32, gap_ms: i64) -> SimStep {
    SimStep {
        relative: true,
        code,
        value,
        gap_ms,
    }
}

/// A, S and D, each pressed and released.
static KEYBOARD: [SimStep; 6] = [
    key(30, 1, 0),   // A down
    key(30, 0, 70),  // A up
    key(31, 1, 90),  // S down
    key(31, 0, 60),  // S up
    key(32, 1, 80),  // D down
    key(32, 0, 55),  // D up
];

/// One small move, one left click and one wheel notch.
static MOUSE: [SimStep; 5] = [
    axis(0, 12, 0),     // REL_X +12
    axis(1, -8, 15),    // REL_Y -8
    key(0x110, 1, 40),  // BTN_LEFT down
    key(0x110, 0, 45),  // BTN_LEFT up
    axis(8, 1, 60),     // wheel +1
];

/// The fixed script per screen.
pub fn script(kind: InputKind) -> &'static [SimStep] {
    match kind {
        InputKind::Keyboard => &KEYBOARD,
        InputKind::Mouse => &MOUSE,
    }
}

/// What the mode does, for the page's own copy.
pub fn description(kind: InputKind) -> &'static str {
    match kind {
        InputKind::Keyboard => {
            "modo de simulação: injeta A, S e D (pressão e soltura) no mesmo log, sem abrir \
             /dev/input — serve para ver contadores e a tabela, e nada é escrito na placa"
        }
        InputKind::Mouse => {
            "modo de simulação: injeta movimento X/Y, um clique esquerdo e um passo de roda no \
             mesmo log, sem abrir /dev/input — serve para ver os contadores, e nada é escrito na \
             placa"
        }
    }
}

/// Build the events of one run, stamped from `start_ms`.
pub fn events(kind: InputKind, layer: u8, start_ms: i64) -> Vec<RawEvent> {
    let mut at_ms = start_ms;
    script(kind)
        .iter()
        .map(|step| {
            at_ms += step.gap_ms;
            let seconds = at_ms.div_euclid(1000);
            let millis = at_ms.rem_euclid(1000);
            RawEvent {
                relative: step.relative,
                code: step.code,
                value: step.value,
                label: if step.relative {
                    rawinput::rel_name(step.code)
                } else {
                    rawinput::key_name(step.code)
                },
                layer,
                at: rawinput::clock_label(seconds, millis * 1000),
                at_ms,
                synthetic: true,
            }
        })
        .collect()
}

/// Push one run into the panel's log, with the profile currently selected.
/// Returns how many events were injected.
pub fn inject(panel: &mut RawPanel) -> usize {
    let events = events(
        panel.kind,
        panel.pending_layer,
        rawinput::wall_clock_ms(),
    );
    let count = events.len();
    panel.events.extend(events);
    if panel.events.len() > MAX_EVENTS {
        let extra = panel.events.len() - MAX_EVENTS;
        panel.events.drain(0..extra);
    }
    count
}

/// How many key/button **presses** (not repeats, not motion) a run carries.
/// The click sound uses it: one beep per run, never one per synthetic axis.
pub fn presses(kind: InputKind) -> usize {
    script(kind)
        .iter()
        .filter(|step| !step.relative && step.value == 1)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputstats;

    #[test]
    fn the_keyboard_script_presses_and_releases_three_real_keys() {
        let events = events(InputKind::Keyboard, 2, 1_000_000);
        assert_eq!(events.len(), 6);
        assert_eq!(events[0].label, Some("A"));
        assert_eq!(events[2].label, Some("S"));
        assert_eq!(events[4].label, Some("D"));
        assert!(events.iter().all(|event| event.layer == 2));
        assert!(events.windows(2).all(|pair| pair[0].at_ms <= pair[1].at_ms));

        let stats = inputstats::key_stats(&events, 1_001_000);
        assert_eq!(stats.tested_count(), 3);
        assert_eq!(stats.actions, 6);
    }

    #[test]
    fn the_mouse_script_moves_clicks_and_turns_the_wheel() {
        let events = events(InputKind::Mouse, 1, 0);
        assert_eq!(events.len(), 5);
        assert_eq!(events[0].label, Some("X"));
        assert_eq!(events[2].label, Some("Botão esquerdo"));
        let stats = inputstats::mouse_stats_with_window(&events, 40);
        assert_eq!(stats.presses(), 1);
        assert_eq!(stats.buttons.len(), 1);
        assert_eq!(stats.buttons[0].presses, 1);
        assert_eq!(stats.buttons[0].releases, 1);
    }

    #[test]
    fn injecting_stamps_the_current_layer_and_never_opens_a_device() {
        let mut panel = RawPanel::new(InputKind::Keyboard);
        panel.set_layer(3);
        assert_eq!(inject(&mut panel), 6);
        assert!(panel.events.iter().all(|event| event.layer == 3));
        assert!(!panel.is_listening());
        assert!(panel.events.iter().all(|event| event.synthetic));
        // The page's read-only property is untouched: no reader was created.
        assert!(panel.nodes.is_empty());
        assert_eq!(presses(InputKind::Keyboard), 3);
        assert_eq!(presses(InputKind::Mouse), 1);
    }

    #[test]
    fn the_cap_still_holds_after_many_runs() {
        let mut panel = RawPanel::new(InputKind::Mouse);
        for _ in 0..200 {
            inject(&mut panel);
        }
        assert_eq!(panel.events.len(), MAX_EVENTS);
    }
}
