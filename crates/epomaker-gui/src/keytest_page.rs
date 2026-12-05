//! The keyboard test screen: raw evdev events from the selected board, plus
//! the counters that turn the stream into a measurement.
//!
//! Read-only by construction: the page owns a [`RawTestPage`], which opens the
//! node `O_RDONLY` and carries no plan, no gate and no frame. The empty state
//! names exactly what is missing instead of showing a fake key. The counters
//! (APM, total actions, tested keys, current profile, last value) are derived
//! from the same events the table shows — clearing the log resets them.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::inputstats;
use crate::rawinput::{self, InputKind};
use crate::rawtest_page::{RawTestContext, RawTestPage};

pub(crate) struct KeyTestPage {
    pub(crate) page: RawTestPage,
}

impl Default for KeyTestPage {
    fn default() -> Self {
        Self {
            page: RawTestPage::new(InputKind::Keyboard),
        }
    }
}

impl KeyTestPage {
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        let intro = if crate::debug::enabled() {
            "Pressione uma tecla na placa e veja o evento cru: posição física, código evdev, \
             ação, o perfil selecionado e o instante do kernel. Esta página não monta frame, não \
             abre o transporte de escrita e não tem botão de enviar."
        } else {
            "Pressione uma tecla na placa e veja o evento cru: posição física, código evdev, \
             ação, o perfil selecionado e o instante do kernel. Esta página não envia nada para \
             a placa e não tem botão de enviar."
        };
        self.page.ui(ui, ctx, "Teste de teclado", intro, "Escutar teclado");
        self.counters(ui, ctx);
    }

    /// APM, actions, tested keys, current profile and the last input value.
    fn counters(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        let theme = ctx.theme;
        let p = theme.palette;
        let stats = inputstats::key_stats(
            &self.page.panel.events,
            rawinput::wall_clock_ms(),
        );
        ui.add_space(theme.spacing.md);
        let mut reset = false;
        widgets::card(
            ui,
            &theme,
            "Contadores",
            Some("derivados do mesmo fluxo evdev · nada é inventado sem evento"),
            |ui| {
                egui::Grid::new("keytest-counters")
                    .num_columns(2)
                    .spacing([28.0, 6.0])
                    .show(ui, |ui| {
                        for (label, value) in [
                            (
                                "APM (últimos 60 s)",
                                format!("{}", stats.apm),
                            ),
                            ("Total Actions · total de ações", format!("{}", stats.actions)),
                            (
                                "Tested Keys · teclas testadas",
                                format!("{} ({})", stats.tested_count(), names_of(&stats.tested)),
                            ),
                            ("Current Mode · modo atual", stats.mode_label()),
                            (
                                "Input Value · valor de entrada",
                                stats
                                    .last
                                    .as_ref()
                                    .map(|(name, value)| format!("{name} = {value}"))
                                    .unwrap_or_else(|| "—".to_string()),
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
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(
                        "APM conta apenas presses (valor 1) na janela de 60 s que termina agora. \
                         O modo é o perfil da barra do topo gravado no evento, não uma leitura do \
                         kernel. Zerar contadores limpa o log desta sessão.",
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

/// `A, B, Seta cima` for the keys already tested, bounded for the label.
fn names_of(codes: &[u16]) -> String {
    let mut names: Vec<String> = codes
        .iter()
        .take(6)
        .map(|code| {
            rawinput::key_name(*code)
                .map(str::to_string)
                .unwrap_or_else(|| format!("0x{code:03x}"))
        })
        .collect();
    if codes.len() > 6 {
        names.push("…".to_string());
    }
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_page_is_read_only() {
        // Only the non-test body can carry a write route; the assertions below
        // name the forbidden strings themselves.
        let source = include_str!("keytest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        for forbidden in ["can_send", "ConfirmAction", "send_frame", "WritePlan"] {
            assert!(
                !source.contains(forbidden),
                "a página de teste não pode conter {forbidden}"
            );
        }
        let raw = include_str!("rawinput.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(raw.contains("O_RDONLY"));
        assert!(!raw.contains("O_WRONLY"));
        assert!(!raw.contains("libc::write"));
    }

    #[test]
    fn the_empty_state_of_a_keyboard_says_press_a_key() {
        let mut page = KeyTestPage::default();
        page.page.panel.scanned = true;
        page.page.panel.nodes.push(crate::rawinput::InputNode {
            path: PathBuf::from("/dev/input/event3"),
            name: "HE65".into(),
            vendor: 0x3151,
            product: 0x5030,
            kind: InputKind::Keyboard,
        });
        let reason = page.page.panel.empty_reason(true, false).unwrap();
        assert!(reason.contains("Pressione e solte uma tecla"));
    }

    #[test]
    fn the_counter_label_names_the_tested_keys() {
        assert_eq!(names_of(&[30, 31]), "A, S");
        assert_eq!(names_of(&[999]), "0x3e7");
        let many: Vec<u16> = (30..40).collect();
        assert!(names_of(&many).ends_with('…'));
    }
}
