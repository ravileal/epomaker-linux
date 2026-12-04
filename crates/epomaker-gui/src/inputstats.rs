//! Counters for the two raw-input test screens, derived from the events the
//! evdev reader already produced.
//!
//! Nothing here opens a device or builds a frame: the input is a slice of
//! [`RawEvent`], the output is a read-only summary. That keeps "the counter is
//! computed from what the kernel delivered" testable with synthetic events,
//! and makes the numbers impossible to fabricate when the log is empty.

use crate::rawinput::{key_name, RawEvent};

/// Trailing window the keyboard APM reads. APM is "presses observed in the last
/// minute", not an extrapolation from a two-second session.
pub const APM_WINDOW_MS: i64 = 60_000;

/// Two presses of the same mouse button closer than this are reported as an
/// unintended double click: the second lands inside a typical debounce window.
pub const DOUBLE_CLICK_WINDOW_MS: i64 = 40;

/// The keyboard test summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyStats {
    /// `EV_KEY` events with value 1 (a press).
    pub presses: u32,
    /// `EV_KEY` events with value 0 (a release).
    pub releases: u32,
    /// `EV_KEY` events with value 2 (auto-repeat).
    pub repeated: u32,
    /// Every key action observed, press + release + repeat.
    pub actions: u32,
    /// Distinct physical keys seen, in first-seen order.
    pub tested: Vec<u16>,
    /// Presses inside the trailing [`APM_WINDOW_MS`] window, ending at `now_ms`.
    pub apm: u32,
    /// Profile stamped on the newest event (1-based).
    pub mode: u8,
    /// Newest event: (label, value).
    pub last: Option<(String, i32)>,
    /// Time from the first to the last event, in ms.
    pub elapsed_ms: i64,
}

impl KeyStats {
    /// Number of distinct keys the operator has pressed or released.
    pub fn tested_count(&self) -> usize {
        self.tested.len()
    }

    /// `modo Pn` for the strip/table, empty when nothing arrived yet.
    pub fn mode_label(&self) -> String {
        if self.actions == 0 {
            "—".to_string()
        } else {
            format!("P{}", self.mode)
        }
    }
}

/// Read the keyboard counters out of the event log.
///
/// `now_ms` is the wall clock at paint time; the caller uses it so the APM
/// window follows the screen, not the last event.
pub fn key_stats(events: &[RawEvent], now_ms: i64) -> KeyStats {
    let mut stats = KeyStats::default();
    let mut first_ms: Option<i64> = None;
    for event in events {
        if event.relative {
            continue;
        }
        first_ms.get_or_insert(event.at_ms);
        if !stats.tested.contains(&event.code) {
            stats.tested.push(event.code);
        }
        match event.value {
            1 => stats.presses += 1,
            0 => stats.releases += 1,
            2 => stats.repeated += 1,
            _ => {}
        }
        stats.actions += 1;
        stats.mode = event.layer;
        stats.last = Some((event.name_pt(), event.value));
    }
    if let Some(first) = first_ms {
        let last = events
            .iter()
            .filter(|event| !event.relative)
            .map(|event| event.at_ms)
            .last()
            .unwrap_or(first);
        stats.elapsed_ms = (last - first).max(0);
    }
    let window_start = now_ms.saturating_sub(APM_WINDOW_MS);
    stats.apm = events
        .iter()
        .filter(|event| !event.relative && event.value == 1 && event.at_ms >= window_start)
        .count() as u32;
    stats
}

/// One mouse button's metrics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonStat {
    /// evdev `BTN_*` code.
    pub code: u16,
    /// Label from the evdev table, or the raw code when outside it.
    pub label: String,
    pub presses: u32,
    pub releases: u32,
    /// Shortest interval between two presses of this button, in ms.
    pub min_gap_ms: Option<i64>,
    /// Number of presses that landed inside the debounce window.
    pub anomalies: u32,
}

/// One unintended double click: two presses of the same button inside
/// [`DOUBLE_CLICK_WINDOW_MS`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClickAnomaly {
    pub code: u16,
    pub label: String,
    /// Gap between the two presses, in ms.
    pub gap_ms: i64,
    /// Kernel clock label of the second press.
    pub at: String,
}

/// The mouse test summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MouseStats {
    pub buttons: Vec<ButtonStat>,
    pub anomalies: Vec<ClickAnomaly>,
    /// Accumulated `REL_X` / `REL_Y` since the first event (the evdev node is
    /// relative: this is displacement from the start, not a screen position).
    pub x: i32,
    pub y: i32,
    /// `EV_REL` motion events (X, Y and wheel alike).
    pub motion_events: u32,
    /// Accumulated absolute deltas of the motion axes.
    pub travel: u64,
    /// Wheel notches, positive = away from the user.
    pub wheel: i32,
    /// Newest event: (label, value).
    pub last: Option<(String, i32)>,
}

impl MouseStats {
    /// Total presses over every button.
    pub fn presses(&self) -> u32 {
        self.buttons.iter().map(|button| button.presses).sum()
    }

    /// One button's row, if it was used.
    pub fn button(&self, code: u16) -> Option<&ButtonStat> {
        self.buttons.iter().find(|button| button.code == code)
    }
}

/// Read the mouse counters out of the event log.
pub fn mouse_stats(events: &[RawEvent]) -> MouseStats {
    let mut stats = MouseStats::default();
    let mut last_press: Vec<(u16, i64)> = Vec::new();
    for event in events {
        stats.last = Some((event.name_pt(), event.value));
        if event.relative {
            stats.motion_events += 1;
            match event.code {
                0 => {
                    stats.x += event.value;
                    stats.travel += event.value.unsigned_abs() as u64;
                }
                1 => {
                    stats.y += event.value;
                    stats.travel += event.value.unsigned_abs() as u64;
                }
                8 | 11 => stats.wheel += event.value,
                _ => {}
            }
            continue;
        }
        // Buttons live in the EV_KEY space, starting at BTN_LEFT (0x110).
        if event.code < 0x110 {
            continue;
        }
        let index = match stats.buttons.iter().position(|button| button.code == event.code) {
            Some(index) => index,
            None => {
                stats.buttons.push(ButtonStat {
                    code: event.code,
                    label: key_name(event.code)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("botão 0x{:03x}", event.code)),
                    presses: 0,
                    releases: 0,
                    min_gap_ms: None,
                    anomalies: 0,
                });
                stats.buttons.len() - 1
            }
        };
        match event.value {
            1 => {
                stats.buttons[index].presses += 1;
                if let Some((_, previous)) =
                    last_press.iter_mut().find(|(code, _)| *code == event.code)
                {
                    let gap = event.at_ms - *previous;
                    if gap >= 0 {
                        let record = &mut stats.buttons[index];
                        record.min_gap_ms = Some(record.min_gap_ms.map_or(gap, |old| old.min(gap)));
                        if gap < DOUBLE_CLICK_WINDOW_MS {
                            record.anomalies += 1;
                            stats.anomalies.push(ClickAnomaly {
                                code: event.code,
                                label: record.label.clone(),
                                gap_ms: gap,
                                at: event.at.clone(),
                            });
                        }
                    }
                    *previous = event.at_ms;
                } else {
                    last_press.push((event.code, event.at_ms));
                }
            }
            0 => stats.buttons[index].releases += 1,
            _ => {}
        }
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: u16, value: i32, at_ms: i64, layer: u8) -> RawEvent {
        RawEvent {
            relative: false,
            code,
            value,
            label: key_name(code),
            layer,
            at: format!("00:00:{:02}.000", (at_ms / 1000) % 60),
            at_ms,
        }
    }

    fn rel(code: u16, value: i32, at_ms: i64) -> RawEvent {
        RawEvent {
            relative: true,
            code,
            value,
            label: crate::rawinput::rel_name(code),
            layer: 1,
            at: "00:00:00.000".to_string(),
            at_ms,
        }
    }

    #[test]
    fn the_keyboard_counter_separates_presses_releases_and_repeats() {
        let events = vec![
            key(30, 1, 1_000, 2),
            key(30, 2, 1_020, 2),
            key(30, 0, 1_040, 2),
            key(31, 1, 2_000, 2),
        ];
        let stats = key_stats(&events, 2_100);
        assert_eq!(stats.presses, 2);
        assert_eq!(stats.releases, 1);
        assert_eq!(stats.repeated, 1);
        assert_eq!(stats.actions, 4);
        assert_eq!(stats.tested_count(), 2);
        assert_eq!(stats.tested, vec![30, 31]);
        assert_eq!(stats.mode, 2);
        assert_eq!(stats.mode_label(), "P2");
        assert_eq!(stats.elapsed_ms, 1_000);
        assert_eq!(stats.last, Some(("S".to_string(), 1)));
    }

    #[test]
    fn apm_counts_only_presses_inside_the_trailing_minute() {
        let events = vec![
            key(30, 1, 0, 1),
            key(30, 0, 10, 1),
            key(31, 1, 50_000, 1),
            key(31, 0, 50_010, 1),
        ];
        // At t=61s the press at t=0 is outside the window, the one at 50s is in.
        let stats = key_stats(&events, 61_000);
        assert_eq!(stats.apm, 1);
        // The same log read at t=50.5s sees both presses.
        assert_eq!(key_stats(&events, 50_500).apm, 2);
        // Empty log: zero, never a fabricated rate.
        assert_eq!(key_stats(&[], 10_000).apm, 0);
        assert_eq!(KeyStats::default().mode_label(), "—");
    }

    #[test]
    fn mouse_buttons_accumulate_presses_releases_and_the_shortest_gap() {
        let events = vec![
            key(0x110, 1, 1_000, 1),
            key(0x110, 0, 1_060, 1),
            key(0x110, 1, 1_200, 1),
            key(0x110, 0, 1_260, 1),
            key(0x111, 1, 1_300, 1),
        ];
        let stats = mouse_stats(&events);
        let left = stats.button(0x110).expect("botão esquerdo");
        assert_eq!(left.presses, 2);
        assert_eq!(left.releases, 2);
        assert_eq!(left.min_gap_ms, Some(200));
        assert_eq!(left.anomalies, 0);
        assert_eq!(stats.button(0x111).unwrap().presses, 1);
        assert_eq!(stats.presses(), 3);
        assert!(stats.anomalies.is_empty());
    }

    #[test]
    fn a_second_press_inside_the_window_is_an_anomaly() {
        let events = vec![
            key(0x110, 1, 1_000, 1),
            key(0x110, 0, 1_010, 1),
            key(0x110, 1, 1_020, 1),
        ];
        let stats = mouse_stats(&events);
        assert_eq!(stats.anomalies.len(), 1);
        assert_eq!(stats.anomalies[0].code, 0x110);
        assert_eq!(stats.anomalies[0].gap_ms, 20);
        assert_eq!(stats.button(0x110).unwrap().anomalies, 1);
        assert_eq!(stats.button(0x110).unwrap().min_gap_ms, Some(20));
        // Two presses outside the window are a normal double click.
        let normal = vec![key(0x110, 1, 1_000, 1), key(0x110, 1, 1_100, 1)];
        assert!(mouse_stats(&normal).anomalies.is_empty());
    }

    #[test]
    fn relative_axes_accumulate_a_position_a_distance_and_wheel_notches() {
        let events = vec![
            rel(0, 10, 1_000),
            rel(1, -4, 1_001),
            rel(0, -2, 1_002),
            rel(8, 1, 1_003),
        ];
        let stats = mouse_stats(&events);
        assert_eq!(stats.x, 8);
        assert_eq!(stats.y, -4);
        assert_eq!(stats.travel, 16);
        assert_eq!(stats.wheel, 1);
        assert_eq!(stats.motion_events, 4);
        assert_eq!(stats.presses(), 0);
        assert_eq!(stats.last, Some(("Roda".to_string(), 1)));
    }
}
