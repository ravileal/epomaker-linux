//! Counters for the two raw-input test screens, derived from the events the
//! evdev reader already produced.
//!
//! Nothing here opens a device or builds a frame: the input is a slice of
//! [`RawEvent`], the output is a read-only summary. That keeps "the counter is
//! computed from what the kernel delivered" testable with synthetic events,
//! and makes the numbers impossible to fabricate when the log is empty.

use rust_i18n::t;

use crate::rawinput::{key_name, RawEvent};

/// Trailing window the keyboard APM reads. APM is "presses observed in the last
/// minute", not an extrapolation from a two-second session.
pub const APM_WINDOW_MS: i64 = 60_000;

/// Two presses of the same mouse button closer than this are reported as an
/// unintended double click: the second lands inside a typical debounce window.
/// The test screen can edit the window; this is the default and the value the
/// no-argument [`mouse_stats`] uses.
pub const DOUBLE_CLICK_WINDOW_MS: i64 = 40;

/// Upper bound of the normal double click: a pair of presses farther apart than
/// this is two separate clicks, not a double click. The anomaly counter only
/// looks below the window; this bound keeps the "normal" counter from counting
/// presses seconds apart.
pub const NORMAL_DOUBLE_CLICK_MAX_MS: i64 = 500;

/// Editable double-click window: the default 40 ms, clamped to a range the
/// screen can show. A zero/negative window would make every press an anomaly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoubleClickWindow {
    pub window_ms: i64,
}

impl Default for DoubleClickWindow {
    fn default() -> Self {
        Self {
            window_ms: DOUBLE_CLICK_WINDOW_MS,
        }
    }
}

impl DoubleClickWindow {
    pub const MIN_MS: i64 = 5;
    pub const MAX_MS: i64 = 500;

    pub fn new(window_ms: i64) -> Self {
        Self {
            window_ms: window_ms.clamp(Self::MIN_MS, Self::MAX_MS),
        }
    }

    pub fn is_default(self) -> bool {
        self.window_ms == DOUBLE_CLICK_WINDOW_MS
    }
}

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
    /// Net `EV_REL` wheel value, in the kernel's units (a legacy
    /// `REL_WHEEL` notch is 1; `REL_WHEEL_HI_RES` sends 120 per notch).
    pub wheel: i32,
    /// Net horizontal wheel value, same kernel units.
    pub wheel_horizontal: i32,
    /// Wheel displacement: `sum(|value|)` over every wheel event, in kernel
    /// units. This counts both directions, unlike the net [`MouseStats::wheel`].
    pub wheel_travel: u64,
    /// `EV_REL` wheel events (vertical, horizontal and high-resolution).
    pub wheel_events: u32,
    /// Variação do movimento: média de `|delta_n - delta_{n-1}|` no mesmo
    /// eixo, em unidades evdev. É o "Abnormal Jitter" do fornecedor medido
    /// sobre o que o kernel entregou, não uma estimativa do sensor.
    pub jitter: f64,
    /// Quantos pares consecutivos entraram na média acima. Zero significa
    /// "ainda não há dois eventos no mesmo eixo": o rótulo mostra `—`.
    pub jitter_samples: u32,
    /// Two presses of the same button with a gap in
    /// `[window_ms, NORMAL_DOUBLE_CLICK_MAX_MS]`: a normal double click.
    pub normal_double_clicks: u32,
    /// The window this summary was computed with, in ms.
    pub window_ms: i64,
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

    /// O "Abnormal Jitter" em uma linha: média por par de eventos do mesmo
    /// eixo, ou `—` quando ainda não há dois eventos no mesmo eixo.
    pub fn jitter_label(&self) -> String {
        if self.jitter_samples == 0 {
            t!("inputstats.jitter.needs_two_events").into_owned()
        } else {
            t!(
                "inputstats.jitter.per_event",
                value = format!("{:.1}", self.jitter)
            )
            .into_owned()
        }
    }
}

/// APM do mouse: pressões de botão dentro da janela de 60 s que termina em
/// `now_ms`, contadas do mesmo log que o resto da página mostra.
///
/// Mesma regra do teclado ([`key_stats`]): só `value == 1` conta, e a janela
/// segue o relógio da tela, não o último evento.
pub fn mouse_apm(events: &[RawEvent], now_ms: i64) -> u32 {
    let window_start = now_ms.saturating_sub(APM_WINDOW_MS);
    events
        .iter()
        .filter(|event| {
            !event.relative && event.value == 1 && event.code >= 0x110 && event.at_ms >= window_start
        })
        .count() as u32
}

/// Read the mouse counters out of the event log with the default 40 ms window.
pub fn mouse_stats(events: &[RawEvent]) -> MouseStats {
    mouse_stats_with_window(events, DOUBLE_CLICK_WINDOW_MS)
}

/// Read the mouse counters with an explicit double-click window.
///
/// `window_ms` is clamped to the screen's range, so a hand-built call cannot
/// turn every press into an anomaly. A press pair is a normal double click when
/// the gap is at least the window and no more than
/// [`NORMAL_DOUBLE_CLICK_MAX_MS`]; below the window it is an anomaly.
pub fn mouse_stats_with_window(events: &[RawEvent], window_ms: i64) -> MouseStats {
    let window = DoubleClickWindow::new(window_ms).window_ms;
    let mut stats = MouseStats {
        window_ms: window,
        ..MouseStats::default()
    };
    let mut last_press: Vec<(u16, i64)> = Vec::new();
    // Último delta por eixo (0 = X, 1 = Y) e a soma acumulada da variação.
    let mut last_delta: [Option<i32>; 2] = [None, None];
    let mut jitter_sum: u64 = 0;
    let mut jitter_samples: u32 = 0;
    for event in events {
        stats.last = Some((event.name_pt(), event.value));
        if event.relative {
            stats.motion_events += 1;
            match event.code {
                0 => {
                    stats.x += event.value;
                    stats.travel += event.value.unsigned_abs() as u64;
                    if let Some(step) = jitter_step(&mut last_delta[0], event.value) {
                        jitter_sum += step;
                        jitter_samples += 1;
                    }
                }
                1 => {
                    stats.y += event.value;
                    stats.travel += event.value.unsigned_abs() as u64;
                    if let Some(step) = jitter_step(&mut last_delta[1], event.value) {
                        jitter_sum += step;
                        jitter_samples += 1;
                    }
                }
                // REL_WHEEL / REL_WHEEL_HI_RES (vertical)
                8 | 11 => {
                    stats.wheel += event.value;
                    stats.wheel_travel += event.value.unsigned_abs() as u64;
                    stats.wheel_events += 1;
                }
                // REL_HWHEEL / REL_HWHEEL_HI_RES (horizontal)
                6 | 12 => {
                    stats.wheel_horizontal += event.value;
                    stats.wheel_travel += event.value.unsigned_abs() as u64;
                    stats.wheel_events += 1;
                }
                _ => {}
            }
            continue;
        }
        // Buttons live in the EV_KEY space, starting at BTN_LEFT (0x110).
        if event.code < 0x110 {
            continue;
        }
        let index = match stats
            .buttons
            .iter()
            .position(|button| button.code == event.code)
        {
            Some(index) => index,
            None => {
                stats.buttons.push(ButtonStat {
                    code: event.code,
                    label: key_name(event.code)
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            t!(
                                "inputstats.button.unknown_label",
                                code = format!("0x{:03x}", event.code)
                            )
                            .into_owned()
                        }),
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
                        if gap < window {
                            record.anomalies += 1;
                            stats.anomalies.push(ClickAnomaly {
                                code: event.code,
                                label: record.label.clone(),
                                gap_ms: gap,
                                at: event.at.clone(),
                            });
                        } else if gap <= NORMAL_DOUBLE_CLICK_MAX_MS {
                            stats.normal_double_clicks += 1;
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
    stats.jitter = if jitter_samples == 0 {
        0.0
    } else {
        jitter_sum as f64 / f64::from(jitter_samples)
    };
    stats.jitter_samples = jitter_samples;
    stats
}

/// Passo de jitter de um eixo: `|atual − anterior|`, ou `None` no primeiro
/// evento do eixo. Atualiza o "anterior" para o próximo passo.
fn jitter_step(last: &mut Option<i32>, value: i32) -> Option<u64> {
    let step = last.map(|previous| (i64::from(value) - i64::from(previous)).unsigned_abs());
    *last = Some(value);
    step
}

/// Rate measured from the kernel's own report timestamps.
///
/// The mouse sends one report per poll; consecutive motion events therefore
/// arrive at the polling interval. `hz` is `1000 / mean interval` and `jitter`
/// the standard deviation of those intervals — both derived from evdev, not
/// from a sensor register.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReportRate {
    /// Intervals that entered the mean (one less than the event count).
    pub samples: u32,
    /// Mean interval in ms.
    pub mean_interval_ms: f64,
    /// Derived report rate in Hz.
    pub hz: f64,
    /// Standard deviation of the intervals, in ms.
    pub jitter_ms: f64,
}

impl ReportRate {
    pub fn hz_label(&self) -> String {
        if self.samples == 0 {
            "—".to_string()
        } else {
            format!("{:.0} Hz", self.hz)
        }
    }

    pub fn interval_label(&self) -> String {
        if self.samples == 0 {
            "—".to_string()
        } else {
            format!("{:.2} ms", self.mean_interval_ms)
        }
    }

    pub fn jitter_label(&self) -> String {
        if self.samples == 0 {
            "—".to_string()
        } else {
            format!("{:.2} ms", self.jitter_ms)
        }
    }
}

/// Measure the report interval over motion events (`REL_X`/`REL_Y`), optionally
/// only those at or after `since_ms` (the 5-second test).
pub fn report_rate(events: &[RawEvent], since_ms: Option<i64>) -> ReportRate {
    let mut stamps: Vec<i64> = events
        .iter()
        .filter(|event| event.relative && (event.code == 0 || event.code == 1))
        .filter(|event| since_ms.is_none_or(|since| event.at_ms >= since))
        .map(|event| event.at_ms)
        .collect();
    stamps.sort_unstable();
    stamps.dedup();
    if stamps.len() < 2 {
        return ReportRate::default();
    }
    let gaps: Vec<f64> = stamps
        .windows(2)
        .map(|pair| (pair[1] - pair[0]) as f64)
        .filter(|gap| *gap > 0.0)
        .collect();
    if gaps.is_empty() {
        return ReportRate::default();
    }
    let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
    let variance = gaps
        .iter()
        .map(|gap| (gap - mean).powi(2))
        .sum::<f64>()
        / gaps.len() as f64;
    ReportRate {
        samples: gaps.len() as u32,
        mean_interval_ms: mean,
        hz: if mean > 0.0 { 1000.0 / mean } else { 0.0 },
        jitter_ms: variance.sqrt(),
    }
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
            synthetic: false,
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
            synthetic: false,
        }
    }

    #[test]
    fn the_report_rate_is_the_mean_interval_between_motion_reports() {
        // 1000 Hz = um relatório por ms; 8 eventos → 7 intervalos de 1 ms.
        let events: Vec<RawEvent> = (0..8).map(|ms| rel(0, 5, 1_000 + ms)).collect();
        let rate = report_rate(&events, None);
        assert_eq!(rate.samples, 7);
        assert!((rate.mean_interval_ms - 1.0).abs() < 1e-9);
        assert!((rate.hz - 1000.0).abs() < 0.001, "{}", rate.hz);
        assert_eq!(rate.hz_label(), "1000 Hz");

        // Intervalos irregulares: média 2 ms (500 Hz) e jitter > 0.
        let jittered = vec![rel(0, 1, 0), rel(1, 1, 1), rel(0, 1, 4), rel(1, 1, 5)];
        let rate = report_rate(&jittered, None);
        assert_eq!(rate.samples, 3);
        assert!((rate.mean_interval_ms - 5.0 / 3.0).abs() < 1e-9);
        assert!(rate.jitter_ms > 0.0);

        // Menos de dois relatórios não inventa taxa.
        assert_eq!(report_rate(&[], None).samples, 0);
        assert_eq!(report_rate(&[rel(0, 1, 10)], None).hz_label(), "—");

        // A janela do teste de 5 s descarta o que veio antes.
        let rate = report_rate(&events, Some(1_003));
        assert_eq!(rate.samples, 4);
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

    #[test]
    fn the_wheel_displacement_is_the_sum_of_the_absolute_notches_in_both_axes() {
        let events = vec![
            rel(8, -1, 1_000),
            rel(8, 3, 1_001),
            rel(6, 2, 1_002),
            rel(12, -1, 1_003),
            rel(8, 0, 1_004),
        ];
        let stats = mouse_stats(&events);
        // Net vertical: -1 + 3 + 0 = 2; the horizontal axis is separate.
        assert_eq!(stats.wheel, 2);
        assert_eq!(stats.wheel_horizontal, 1);
        // The displacement is what the wheel travelled: 1 + 3 + 2 + 1 + 0.
        assert_eq!(stats.wheel_travel, 7);
        assert_eq!(stats.wheel_events, 5);
    }

    #[test]
    fn the_double_click_window_separates_normal_clicks_from_anomalies() {
        let events = vec![
            key(0x110, 1, 1_000, 1),
            key(0x110, 0, 1_010, 1),
            key(0x110, 1, 1_050, 1),
            key(0x110, 0, 1_060, 1),
        ];
        // With the default 40 ms window, the 50 ms gap is a normal double click.
        let default = mouse_stats(&events);
        assert_eq!(default.window_ms, 40);
        assert_eq!(default.normal_double_clicks, 1);
        assert!(default.anomalies.is_empty());

        // A wider window turns the same 50 ms pair into an anomaly.
        let wide = mouse_stats_with_window(&events, 80);
        assert_eq!(wide.window_ms, 80);
        assert_eq!(wide.normal_double_clicks, 0);
        assert_eq!(wide.anomalies.len(), 1);
        assert_eq!(wide.anomalies[0].gap_ms, 50);

        // A zero/negative window is clamped, never accepted as "everything is
        // an anomaly".
        assert_eq!(mouse_stats_with_window(&events, 0).window_ms, 5);
        assert_eq!(mouse_stats_with_window(&events, 9_999).window_ms, 500);
    }

    #[test]
    fn jitter_is_the_mean_change_between_consecutive_deltas_of_one_axis() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // X: 10 → 12 → 9. Passos: |12-10| = 2, |9-12| = 3. Média 2,5.
        let events = vec![rel(0, 10, 1_000), rel(0, 12, 1_001), rel(0, 9, 1_002)];
        let stats = mouse_stats(&events);
        assert_eq!(stats.jitter_samples, 2);
        assert!((stats.jitter - 2.5).abs() < f64::EPSILON, "{}", stats.jitter);
        assert!(stats.jitter_label().contains("2.5"), "{}", stats.jitter_label());

        // Um evento só por eixo não produz par: jitter zero, rótulo honesto.
        let single = vec![rel(0, 10, 1_000), rel(1, -4, 1_001)];
        let stats = mouse_stats(&single);
        assert_eq!(stats.jitter_samples, 0);
        assert_eq!(stats.jitter, 0.0);
        assert!(stats.jitter_label().contains("precisa de dois eventos"));

        // O eixo Y entra na mesma conta, separado do X.
        let both = vec![rel(0, 10, 1_000), rel(1, 5, 1_001), rel(0, 10, 1_002), rel(1, 8, 1_003)];
        let stats = mouse_stats(&both);
        assert_eq!(stats.jitter_samples, 2);
        // X: |10-10| = 0; Y: |8-5| = 3 → média 1,5.
        assert!((stats.jitter - 1.5).abs() < f64::EPSILON, "{}", stats.jitter);
    }

    #[test]
    fn mouse_apm_counts_only_button_presses_inside_the_trailing_minute() {
        let events = vec![
            key(0x110, 1, 1_000, 1),
            key(0x110, 0, 1_010, 1),
            key(0x110, 1, 50_000, 1),
            // Um evento de eixo não conta como pressão.
            rel(0, 5, 50_010),
        ];
        assert_eq!(mouse_apm(&events, 50_500), 2);
        // A janela é [now-60s, now]: em 62 s a pressão de 1 s já saiu.
        assert_eq!(mouse_apm(&events, 62_000), 1);
        assert_eq!(mouse_apm(&[], 62_000), 0);
    }

    #[test]
    fn a_gap_above_the_normal_bound_is_two_clicks_not_a_double_click() {
        let events = vec![key(0x110, 1, 1_000, 1), key(0x110, 1, 1_700, 1)];
        let stats = mouse_stats(&events);
        assert_eq!(stats.normal_double_clicks, 0);
        assert!(stats.anomalies.is_empty());
        assert_eq!(stats.button(0x110).unwrap().min_gap_ms, Some(700));
    }
}
