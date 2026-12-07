//! The mouse test screen: raw evdev events from the selected mouse, plus the
//! click, anomaly, coordinate and tracking counters.
//!
//! The same read-only panel as the keyboard test, with the relative axes
//! (`REL_X`, `REL_Y`, wheel) and the mouse buttons (`BTN_*`, in the key space).
//! With no mouse present the page shows the empty state and the reason. Every
//! number below comes from the same event log; clearing it resets them.

use rust_i18n::t;

use crate::inputstats::{self, DoubleClickWindow, MouseStats};
#[allow(unused_imports)]
use crate::prelude::*;
use crate::rawinput::InputKind;
use crate::rawtest_page::{RawTestContext, RawTestPage};

pub(crate) struct MouseTestPage {
    pub(crate) page: RawTestPage,
    /// Editable double-click window, default 40 ms.
    pub(crate) window: DoubleClickWindow,
    /// Início do teste de 5 s (ms do relógio de parede), `None` = parado.
    pub(crate) test_started: Option<i64>,
}

impl Default for MouseTestPage {
    fn default() -> Self {
        Self {
            page: RawTestPage::new(InputKind::Mouse),
            window: DoubleClickWindow::default(),
            test_started: None,
        }
    }
}

/// Duração do teste de taxa: o "8K polling test" do fornecedor mede uma janela
/// curta, e 5 s já dão amostras suficientes em 125 Hz (625 relatórios).
pub const REPORT_TEST_MS: i64 = 5_000;

impl MouseTestPage {
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        self.page.ui(
            ui,
            ctx,
            &t!("mousetest.intro").into_owned(),
            &t!("mousetest.listen_button").into_owned(),
        );
        pointer_header(ui, ctx);
        self.counters(ui, ctx);
    }

    fn counters(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        let theme = ctx.theme;
        let p = theme.palette;
        let stats =
            inputstats::mouse_stats_with_window(&self.page.panel.events, self.window.window_ms);
        let apm = inputstats::mouse_apm(&self.page.panel.events, crate::rawinput::wall_clock_ms());
        let now = crate::rawinput::wall_clock_ms();
        let since = self.test_started;
        let rate = inputstats::report_rate(&self.page.panel.events, since);
        ui.add_space(theme.spacing.md);
        let mut reset = false;
        widgets::card(
            ui,
            &theme,
            &t!("mousetest.card.title").into_owned(),
            Some(&t!("mousetest.card.subtitle").into_owned()),
            |ui| {
                rate_test(ui, &theme, ctx, &mut self.test_started, &rate, now);
                ui.add_space(theme.spacing.sm);
                window_controls(ui, &theme, &mut self.window);
                ui.add_space(theme.spacing.sm);
                clicks(ui, &theme, &stats);
                ui.add_space(theme.spacing.sm);
                coordinates(ui, &theme, &stats);
                ui.add_space(theme.spacing.sm);
                performance(ui, &theme, &stats, apm);
                ui.add_space(theme.spacing.sm);
                anomalies(ui, &theme, &stats);
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(
                        t!(
                            "mousetest.note",
                            window = stats.window_ms,
                            max = inputstats::NORMAL_DOUBLE_CLICK_MAX_MS
                        )
                        .into_owned(),
                    )
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
                ui.add_space(theme.spacing.xs);
                if ui
                    .add_enabled(
                        !self.page.panel.events.is_empty(),
                        egui::Button::new(t!("keytest.reset_button").into_owned()),
                    )
                    .on_disabled_hover_text(t!("keytest.reset_disabled_hover").into_owned())
                    .clicked()
                {
                    reset = true;
                }
            },
        );
        if reset {
            self.page.panel.clear();
        }
    }
}

/// Cabeçalho do teste: o DPI/estágio e a taxa que a configuração do mouse
/// carrega, para o número medido ter com o que ser comparado.
fn pointer_header(ui: &mut egui::Ui, ctx: &RawTestContext) {
    let theme = ctx.theme;
    let p = theme.palette;
    ui.add_space(theme.spacing.sm);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(t!("mousetest.header.configured_mouse").into_owned())
                .size(theme.type_scale.small)
                .color(p.text_muted)
                .strong(),
        );
        match ctx.dpi {
            Some((dpi, slot, count)) => {
                ui.label(
                    RichText::new(
                        t!(
                            "mousetest.header.dpi_line",
                            dpi = dpi,
                            slot = slot,
                            count = count
                        )
                        .into_owned(),
                    )
                        .size(theme.type_scale.small)
                        .color(p.text),
                );
            }
            None => {
                ui.label(
                    RichText::new(t!("mousetest.header.dpi_none").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            }
        }
        if let Some(hz) = ctx.polling_hz {
            ui.label(
                RichText::new(
                    t!("mousetest.header.polling_line", hz = hz).into_owned(),
                )
                    .size(theme.type_scale.small)
                    .color(p.text),
            );
        }
        if ctx.has_board && !ctx.pointer_read {
            ui.label(
                RichText::new(t!("mousetest.header.draft_note").into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
        }
    });
}

/// Veredito da taxa medida contra a configurada: dentro de 10% ou abaixo.
pub(crate) fn rate_verdict(measured_hz: f64, configured_hz: u32) -> String {
    if measured_hz <= 0.0 || configured_hz == 0 {
        return t!("mousetest.verdict.insufficient").into_owned();
    }
    let ratio = measured_hz / f64::from(configured_hz);
    let percent = (ratio - 1.0) * 100.0;
    if ratio >= 0.9 {
        t!(
            "mousetest.verdict.within",
            measured = format!("{measured_hz:.0}"),
            configured = configured_hz,
            percent = format!("{percent:+.0}")
        )
        .into_owned()
    } else {
        t!(
            "mousetest.verdict.below",
            measured = format!("{measured_hz:.0}"),
            configured = configured_hz,
            percent = format!("{percent:+.0}")
        )
        .into_owned()
    }
}

/// Taxa de relatório medida no evdev, com o teste de 5 s comparando com a taxa
/// configurada. Nada é lido do sensor: o intervalo vem do instante do kernel.
fn rate_test(
    ui: &mut egui::Ui,
    theme: &Theme,
    ctx: &RawTestContext,
    started: &mut Option<i64>,
    rate: &inputstats::ReportRate,
    now: i64,
) {
    let p = theme.palette;
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(if started.is_some() {
                t!("mousetest.rate.restart_button").into_owned()
            } else {
                t!("mousetest.rate.test_button").into_owned()
            })
            .on_hover_text(t!("mousetest.rate.test_hover").into_owned())
            .clicked()
        {
            *started = Some(crate::rawinput::wall_clock_ms());
        }
        if started.is_some()
            && ui
                .button(t!("mousetest.rate.stop_button").into_owned())
                .clicked()
        {
            *started = None;
        }
        ui.label(
            RichText::new(
                t!(
                    "mousetest.rate.measured_line",
                    hz = rate.hz_label(),
                    interval = rate.interval_label(),
                    jitter = rate.jitter_label(),
                    samples = rate.samples
                )
                .into_owned(),
            )
            .family(FontFamily::Monospace)
            .size(theme.type_scale.mono)
            .color(p.text),
        );
    });
    ui.label(
        RichText::new(t!("mousetest.rate.note").into_owned())
        .size(theme.type_scale.micro)
        .color(p.text_faint),
    );
    if let Some(start) = *started {
        let elapsed = (now - start).clamp(0, REPORT_TEST_MS);
        let verdict = match ctx.polling_hz {
            Some(configured) => rate_verdict(rate.hz, configured),
            None => t!("mousetest.rate.no_configured").into_owned(),
        };
        ui.label(
            RichText::new(
                t!(
                    "mousetest.rate.progress_line",
                    elapsed = elapsed,
                    window = REPORT_TEST_MS,
                    verdict = verdict
                )
                .into_owned(),
            )
            .size(theme.type_scale.small)
            .color(if elapsed >= REPORT_TEST_MS {
                p.info
            } else {
                p.text_muted
            }),
        );
        if elapsed < REPORT_TEST_MS {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

/// The editable debounce window: 5..=500 ms, default 40.
fn window_controls(ui: &mut egui::Ui, theme: &Theme, window: &mut DoubleClickWindow) {
    let p = theme.palette;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(t!("mousetest.window.label").into_owned())
                .size(theme.type_scale.small)
                .color(p.text_muted)
                .strong(),
        );
        let mut window_ms = window.window_ms;
        if ui
            .add(
                egui::DragValue::new(&mut window_ms)
                    .range(DoubleClickWindow::MIN_MS..=DoubleClickWindow::MAX_MS)
                    .speed(1)
                    .suffix(" ms"),
            )
            .changed()
        {
            *window = DoubleClickWindow::new(window_ms);
        }
        if !window.is_default() && ui.button("40 ms").clicked() {
            *window = DoubleClickWindow::default();
        }
        ui.label(
            RichText::new(t!("mousetest.window.hint").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_faint),
        );
    });
}

fn clicks(ui: &mut egui::Ui, theme: &Theme, stats: &MouseStats) {
    let p = theme.palette;
    ui.label(
        RichText::new(
            t!(
                "mousetest.clicks.heading",
                presses = stats.presses(),
                doubles = stats.normal_double_clicks
            )
            .into_owned(),
        )
        .size(theme.type_scale.small)
        .color(p.text_muted)
        .strong(),
    );
    if stats.buttons.is_empty() {
        ui.label(
            RichText::new(t!("mousetest.clicks.none_pressed").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_faint),
        );
        return;
    }
    egui::Grid::new("mousetest-buttons")
        .num_columns(5)
        .striped(true)
        .spacing([22.0, 4.0])
        .show(ui, |ui| {
            for column in [
                t!("mousetest.clicks.col_button").into_owned(),
                t!("mousetest.clicks.col_presses").into_owned(),
                t!("mousetest.clicks.col_releases").into_owned(),
                t!("mousetest.clicks.col_min_gap").into_owned(),
                t!("mousetest.clicks.col_anomalies").into_owned(),
            ] {
                ui.label(
                    RichText::new(column)
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
            }
            ui.end_row();
            for button in &stats.buttons {
                ui.label(RichText::new(&button.label).size(theme.type_scale.small));
                ui.label(RichText::new(format!("{}", button.presses)).monospace());
                ui.label(RichText::new(format!("{}", button.releases)).monospace());
                ui.label(
                    RichText::new(
                        button
                            .min_gap_ms
                            .map(|gap| format!("{gap} ms"))
                            .unwrap_or_else(|| "—".to_string()),
                    )
                    .monospace()
                    .size(theme.type_scale.mono),
                );
                ui.label(
                    RichText::new(format!("{}", button.anomalies))
                        .monospace()
                        .color(if button.anomalies > 0 {
                            p.warn
                        } else {
                            p.text_muted
                        }),
                );
                ui.end_row();
            }
        });
}

fn coordinates(ui: &mut egui::Ui, theme: &Theme, stats: &MouseStats) {
    let p = theme.palette;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t!("mousetest.coords.heading").into_owned())
                .size(theme.type_scale.small)
                .color(p.text_muted)
                .strong(),
        );
        ui.label(
            RichText::new(
                t!(
                    "mousetest.coords.line",
                    x = stats.x,
                    y = stats.y,
                    motion = stats.motion_events,
                    travel = stats.travel,
                    wheel = stats.wheel,
                    wheel_travel = stats.wheel_travel,
                    wheel_events = stats.wheel_events,
                    wheel_horizontal = stats.wheel_horizontal
                )
                .into_owned(),
            )
            .family(FontFamily::Monospace)
            .size(theme.type_scale.mono)
            .color(p.text),
        );
    });
}

/// APM, variação do movimento e deslocamento da roda: os três contadores
/// derivados do mesmo log evdev (o fornecedor só publica o rótulo "APM
/// Counter"; os outros dois são nossos e a tela diz isso).
fn performance(ui: &mut egui::Ui, theme: &Theme, stats: &MouseStats, apm: u32) {
    let p = theme.palette;
    egui::Grid::new("mousetest-performance")
        .num_columns(2)
        .spacing([24.0, 4.0])
        .show(ui, |ui| {
            for (label, value) in [
                (
                    t!("mousetest.perf.apm_label").into_owned(),
                    format!("{apm}"),
                ),
                (
                    t!("mousetest.perf.jitter_label").into_owned(),
                    stats.jitter_label(),
                ),
                (
                    t!("mousetest.perf.wheel_label").into_owned(),
                    t!(
                        "mousetest.perf.wheel_value",
                        travel = stats.wheel_travel,
                        events = stats.wheel_events,
                        net = stats.wheel,
                        horizontal = stats.wheel_horizontal
                    )
                    .into_owned(),
                ),
            ] {
                ui.label(
                    RichText::new(label)
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(value)
                        .family(FontFamily::Monospace)
                        .size(theme.type_scale.mono)
                        .color(p.text),
                );
                ui.end_row();
            }
        });
    ui.label(
        RichText::new(t!("mousetest.perf.note").into_owned())
        .size(theme.type_scale.micro)
        .color(p.text_faint),
    );
}

fn anomalies(ui: &mut egui::Ui, theme: &Theme, stats: &MouseStats) {
    let p = theme.palette;
    if stats.anomalies.is_empty() {
        ui.label(
            RichText::new(t!("mousetest.anomalies.empty").into_owned())
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        return;
    }
    ui.label(
        RichText::new(
            t!(
                "mousetest.anomalies.heading",
                count = stats.anomalies.len()
            )
            .into_owned(),
        )
        .size(theme.type_scale.small)
        .color(p.warn)
        .strong(),
    );
    for anomaly in stats.anomalies.iter().rev().take(6) {
        ui.label(
            RichText::new(
                t!(
                    "mousetest.anomalies.line",
                    label = anomaly.label.clone(),
                    gap = anomaly.gap_ms,
                    at = anomaly.at.clone()
                )
                .into_owned(),
            )
            .family(FontFamily::Monospace)
            .size(theme.type_scale.micro)
            .color(p.warn),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_page_is_read_only() {
        let source = include_str!("mousetest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        for forbidden in ["can_send", "ConfirmAction", "send_frame", "MousePlan"] {
            assert!(
                !source.contains(forbidden),
                "a página de teste não pode conter {forbidden}"
            );
        }
    }

    #[test]
    fn with_no_mouse_the_empty_state_explains_the_group_and_the_pair() {
        let mut page = MouseTestPage::default();
        page.page.panel.scanned = true;
        let reason = page.page.panel.empty_reason(true, false).unwrap();
        assert!(reason.contains("Nenhum nó evdev mouse"));
        assert!(reason.contains("grupo input"));
    }

    #[test]
    fn the_counters_speak_portuguese_and_admit_the_evdev_origin() {
        use rust_i18n::t;
        let source = include_str!("mousetest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        for (key, label) in [
            ("mousetest.card.title", "Cliques e coordenadas"),
            (
                "mousetest.perf.apm_label",
                "APM · pressões no último minuto",
            ),
            (
                "mousetest.perf.jitter_label",
                "variação do movimento · derivada do evdev",
            ),
            (
                "mousetest.perf.wheel_label",
                "deslocamento da roda · derivado do evdev",
            ),
            (
                "mousetest.anomalies.empty",
                "duplo clique acidental · nenhuma anomalia nesta sessão",
            ),
        ] {
            assert!(source.contains(key), "rótulo ausente: {key}");
            let resolved = t!(key.to_string(), locale = "pt-BR");
            assert!(resolved.contains(label), "rótulo ausente: {label}");
        }
        for vendor_label in ["Abnormal Jitter", "Scroll Displacement", "Live Coordinates"] {
            assert!(
                !source.contains(vendor_label),
                "vocabulário do fornecedor voltou: {vendor_label}"
            );
        }
    }

    #[test]
    fn the_report_rate_verdict_compares_with_the_configured_rate() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let ok = rate_verdict(980.0, 1000);
        assert!(ok.contains("dentro de 10%"), "{ok}");
        let low = rate_verdict(700.0, 1000);
        assert!(low.contains("abaixo de 90%"), "{low}");
        assert!(rate_verdict(0.0, 1000).contains("sem relatórios"));
        assert!(rate_verdict(500.0, 0).contains("sem relatórios"));
    }

    #[test]
    fn the_click_window_defaults_to_40_ms_and_never_goes_below_5() {
        let mut page = MouseTestPage::default();
        assert_eq!(page.window.window_ms, 40);
        assert!(page.window.is_default());
        page.window = DoubleClickWindow::new(80);
        assert_eq!(page.window.window_ms, 80);
        assert!(!page.window.is_default());
        assert_eq!(DoubleClickWindow::new(0).window_ms, 5);
        assert_eq!(DoubleClickWindow::new(5_000).window_ms, 500);
    }
}
