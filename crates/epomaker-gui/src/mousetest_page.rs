//! The mouse test screen: raw evdev events from the selected mouse, plus the
//! click, anomaly, coordinate and tracking counters.
//!
//! The same read-only panel as the keyboard test, with the relative axes
//! (`REL_X`, `REL_Y`, wheel) and the mouse buttons (`BTN_*`, in the key space).
//! With no mouse present the page shows the empty state and the reason. Every
//! number below comes from the same event log; clearing it resets them.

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
            "Teste de mouse",
            "Mexa o mouse e clique num botão: a página mostra o eixo ou o botão, o código evdev, \
             o valor, o perfil selecionado e o instante do kernel. Sem mouse presente, o estado \
             vazio diz o que falta — nenhum evento é inventado.",
            "Escutar mouse",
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
            "Cliques e coordenadas",
            Some(
                "cliques, duplo clique, eixos e roda · tudo derivado dos eventos do evdev, \
                 nenhuma métrica do fornecedor",
            ),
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
                    RichText::new(format!(
                        "Duplo clique normal = duas pressões do mesmo botão com intervalo entre \
                         a janela ({} ms) e {} ms; anomalia = segundo clique dentro da janela, o \
                         duplo clique acidental. Eixos são relativos: x/y são o deslocamento \
                         desde o primeiro evento, não uma posição de tela. O deslocamento da \
                         roda soma o valor absoluto de cada evento, então ida e volta contam.",
                        stats.window_ms,
                        inputstats::NORMAL_DOUBLE_CLICK_MAX_MS,
                    ))
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
                ui.add_space(theme.spacing.xs);
                if ui
                    .add_enabled(
                        !self.page.panel.events.is_empty(),
                        egui::Button::new("Zerar contadores"),
                    )
                    .on_disabled_hover_text("ainda não há evento para zerar")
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
            RichText::new("mouse configurado")
                .size(theme.type_scale.small)
                .color(p.text_muted)
                .strong(),
        );
        match ctx.dpi {
            Some((dpi, slot, count)) => {
                ui.label(
                    RichText::new(format!("DPI {dpi} · slot {slot} de {count}"))
                        .size(theme.type_scale.small)
                        .color(p.text),
                );
            }
            None => {
                ui.label(
                    RichText::new("DPI/slot: sem configuração lida")
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            }
        }
        if let Some(hz) = ctx.polling_hz {
            ui.label(
                RichText::new(format!("taxa de polling configurada: {hz} Hz"))
                    .size(theme.type_scale.small)
                    .color(p.text),
            );
        }
        if ctx.has_board && !ctx.pointer_read {
            ui.label(
                RichText::new("(rascunho local: a placa ainda não respondeu os dois campos)")
                    .size(theme.type_scale.micro)
                    .color(p.warn),
            );
        }
    });
}

/// Veredito da taxa medida contra a configurada: dentro de 10% ou abaixo.
pub(crate) fn rate_verdict(measured_hz: f64, configured_hz: u32) -> String {
    if measured_hz <= 0.0 || configured_hz == 0 {
        return "sem relatórios de movimento suficientes para medir".to_string();
    }
    let ratio = measured_hz / f64::from(configured_hz);
    let percent = (ratio - 1.0) * 100.0;
    if ratio >= 0.9 {
        format!(
            "{measured_hz:.0} Hz medidos contra {configured_hz} Hz configurados ({percent:+.0}%) \
             — dentro de 10%"
        )
    } else {
        format!(
            "{measured_hz:.0} Hz medidos contra {configured_hz} Hz configurados ({percent:+.0}%) \
             — abaixo de 90% da taxa configurada"
        )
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
                "Reiniciar teste de 5 s"
            } else {
                "Testar 5 s"
            })
            .on_hover_text("mede o intervalo entre relatórios por 5 s e compara com a taxa configurada")
            .clicked()
        {
            *started = Some(crate::rawinput::wall_clock_ms());
        }
        if started.is_some() && ui.button("Encerrar teste").clicked() {
            *started = None;
        }
        ui.label(
            RichText::new(format!(
                "taxa medida {} · intervalo médio {} · jitter {} · {} amostra(s)",
                rate.hz_label(),
                rate.interval_label(),
                rate.jitter_label(),
                rate.samples
            ))
            .family(FontFamily::Monospace)
            .size(theme.type_scale.mono)
            .color(p.text),
        );
    });
    ui.label(
        RichText::new(
            "Hz e jitter saem do intervalo entre relatórios de movimento do evdev (desvio padrão \
             dos intervalos); não são leitura do sensor nem um contador do fornecedor.",
        )
        .size(theme.type_scale.micro)
        .color(p.text_faint),
    );
    if let Some(start) = *started {
        let elapsed = (now - start).clamp(0, REPORT_TEST_MS);
        let verdict = match ctx.polling_hz {
            Some(configured) => rate_verdict(rate.hz, configured),
            None => "sem taxa configurada para comparar (leia o mouse na aba Mouse)".to_string(),
        };
        ui.label(
            RichText::new(format!(
                "teste de 5 s · {} de {} ms de janela · {verdict}",
                elapsed, REPORT_TEST_MS
            ))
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
            RichText::new("janela de duplo clique")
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
            RichText::new("abaixo da janela é anomalia; acima até 500 ms é duplo clique normal")
                .size(theme.type_scale.micro)
                .color(p.text_faint),
        );
    });
}

fn clicks(ui: &mut egui::Ui, theme: &Theme, stats: &MouseStats) {
    let p = theme.palette;
    ui.label(
        RichText::new(format!(
            "cliques · {} pressão(ões) no total · {} duplo(s) clique(s) normal(is)",
            stats.presses(),
            stats.normal_double_clicks
        ))
        .size(theme.type_scale.small)
        .color(p.text_muted)
        .strong(),
    );
    if stats.buttons.is_empty() {
        ui.label(
            RichText::new("nenhum botão pressionado ainda")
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
                "botão",
                "pressões",
                "solturas",
                "menor intervalo",
                "anomalias",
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
            RichText::new("rastreio")
                .size(theme.type_scale.small)
                .color(p.text_muted)
                .strong(),
        );
        ui.label(
            RichText::new(format!(
                "x {} · y {} · {} evento(s) de eixo · distância {} px · roda {} (líquido) · \
                 deslocamento {} em {} evento(s) · horizontal {} · unidade evdev (alta \
                 resolução: 120 por notch)",
                stats.x,
                stats.y,
                stats.motion_events,
                stats.travel,
                stats.wheel,
                stats.wheel_travel,
                stats.wheel_events,
                stats.wheel_horizontal
            ))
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
                ("APM · pressões no último minuto", format!("{apm}")),
                (
                    "variação do movimento · derivada do evdev",
                    stats.jitter_label(),
                ),
                (
                    "deslocamento da roda · derivado do evdev",
                    format!(
                        "{} em {} evento(s) · líquido {} · horizontal {} · unidade evdev",
                        stats.wheel_travel,
                        stats.wheel_events,
                        stats.wheel,
                        stats.wheel_horizontal
                    ),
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
        RichText::new(
            "Gire a roda para mover o ícone: cada evento entra no deslocamento acima, que soma \
             o valor absoluto (ida e volta contam). O jitter é a média de |Δ − Δanterior| no \
             mesmo eixo; com menos de dois eventos no eixo ele mostra —.",
        )
        .size(theme.type_scale.micro)
        .color(p.text_faint),
    );
}

fn anomalies(ui: &mut egui::Ui, theme: &Theme, stats: &MouseStats) {
    let p = theme.palette;
    if stats.anomalies.is_empty() {
        ui.label(
            RichText::new("duplo clique acidental · nenhuma anomalia nesta sessão")
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        return;
    }
    ui.label(
        RichText::new(format!(
            "duplo clique acidental · {} anomalia(s) dentro da janela",
            stats.anomalies.len()
        ))
        .size(theme.type_scale.small)
        .color(p.warn)
        .strong(),
    );
    for anomaly in stats.anomalies.iter().rev().take(6) {
        ui.label(
            RichText::new(format!(
                "{} · 2º clique {} ms depois · {}",
                anomaly.label, anomaly.gap_ms, anomaly.at
            ))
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
        let source = include_str!("mousetest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        for label in [
            "Cliques e coordenadas",
            "APM · pressões no último minuto",
            "derivada do evdev",
            "derivado do evdev",
            "duplo clique acidental",
        ] {
            assert!(source.contains(label), "rótulo ausente: {label}");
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
