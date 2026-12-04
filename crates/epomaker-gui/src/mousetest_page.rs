//! The mouse test screen: raw evdev events from the selected mouse, plus the
//! click, anomaly, coordinate and tracking counters.
//!
//! The same read-only panel as the keyboard test, with the relative axes
//! (`REL_X`, `REL_Y`, wheel) and the mouse buttons (`BTN_*`, in the key space).
//! With no mouse present the page shows the empty state and the reason. Every
//! number below comes from the same event log; clearing it resets them.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::inputstats::{self, MouseStats};
use crate::rawinput::InputKind;
use crate::rawtest_page::{RawTestContext, RawTestPage};

pub(crate) struct MouseTestPage {
    pub(crate) page: RawTestPage,
}

impl Default for MouseTestPage {
    fn default() -> Self {
        Self {
            page: RawTestPage::new(InputKind::Mouse),
        }
    }
}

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
        self.counters(ui, ctx);
    }

    fn counters(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        let theme = ctx.theme;
        let p = theme.palette;
        let stats = inputstats::mouse_stats(&self.page.panel.events);
        ui.add_space(theme.spacing.md);
        let mut reset = false;
        widgets::card(
            ui,
            &theme,
            "Cliques, Anomaly Detection e Live Coordinates",
            Some("estatísticas de clique · detecção de anomalia · coordenadas ao vivo · tracking"),
            |ui| {
                clicks(ui, &theme, &stats);
                ui.add_space(theme.spacing.sm);
                coordinates(ui, &theme, &stats);
                ui.add_space(theme.spacing.sm);
                anomalies(ui, &theme, &stats);
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(
                        "Anomalia = segundo clique do mesmo botão dentro de 40 ms (janela típica \
                         de debounce): é o duplo clique acidental, não o duplo clique normal. \
                         Eixos são relativos: x/y são o deslocamento desde o primeiro evento, \
                         não uma posição de tela.",
                    )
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

fn clicks(ui: &mut egui::Ui, theme: &Theme, stats: &MouseStats) {
    let p = theme.palette;
    ui.label(
        RichText::new(format!("cliques · {} pressão(ões) no total", stats.presses()))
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
            for column in ["botão", "pressões", "solturas", "menor intervalo", "anomalias"] {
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
                        .color(if button.anomalies > 0 { p.warn } else { p.text_muted }),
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
                "x {} · y {} · {} evento(s) de eixo · distância {} px · roda {}",
                stats.x, stats.y, stats.motion_events, stats.travel, stats.wheel
            ))
            .family(FontFamily::Monospace)
            .size(theme.type_scale.mono)
            .color(p.text),
        );
    });
}

fn anomalies(ui: &mut egui::Ui, theme: &Theme, stats: &MouseStats) {
    let p = theme.palette;
    if stats.anomalies.is_empty() {
        ui.label(
            RichText::new("Abnormal Double Click · nenhuma anomalia nesta sessão")
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        return;
    }
    ui.label(
        RichText::new(format!(
            "Abnormal Double Click · {} anomalia(s) dentro da janela",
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
}
