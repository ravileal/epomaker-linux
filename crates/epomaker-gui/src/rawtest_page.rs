//! Shared body for the two raw-input test screens.
//!
//! The keyboard and mouse tests differ only in the copy and in which kind of
//! node they read; both draw the same read-only panel. Keeping the drawing here
//! means the "no write route" property is one file, not two copies that can
//! drift apart.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::rawinput::{InputKind, RawPanel, InputNode};

/// What the shell knows and the panel needs; read before the page borrows
/// itself out of `Pages`, so the page never touches `GuiApp`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RawTestContext {
    pub has_board: bool,
    pub demo: bool,
    pub vendor: u16,
    pub product: u16,
    /// Profile selected in the strip, 0-based.
    pub profile: u8,
    /// The installed theme, so the panel draws with the window's own values.
    pub theme: Theme,
}

pub(crate) struct RawTestPage {
    pub panel: RawPanel,
}

impl RawTestPage {
    pub fn new(kind: InputKind) -> Self {
        Self {
            panel: RawPanel::new(kind),
        }
    }

    /// `title`/`intro`/`action` are the page's own words; everything else is
    /// the same instrument.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &RawTestContext,
        title: &str,
        intro: &str,
        action_label: &str,
    ) {
        let theme = ctx.theme;
        let p = theme.palette;
        self.panel.set_layer(ctx.profile + 1);
        if self.panel.drain() || self.panel.is_listening() {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        // First visit with a real board: list the nodes without opening one.
        if ctx.has_board && !ctx.demo && !self.panel.scanned && self.panel.error.is_none() {
            self.panel.scan(ctx.vendor, ctx.product);
        }

        ui.horizontal(|ui| {
            widgets::pill(ui, &theme, "somente leitura", PillTone::Info);
            widgets::pill(ui, &theme, "sem rota de escrita", PillTone::Muted);
            if self.panel.is_listening() {
                widgets::pill(ui, &theme, "escutando", PillTone::Ok);
            }
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(intro)
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(theme.spacing.md);

        self.controls(ui, &theme, ctx, title, action_label);

        ui.add_space(theme.spacing.md);
        let empty = self.panel.empty_reason(ctx.has_board, ctx.demo);
        match empty {
            Some(reason) => {
                widgets::card(ui, &theme, "Nada para mostrar ainda", None, |ui| {
                    ui.label(
                        RichText::new(reason)
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(
                            "O estado vazio é a resposta honesta: nenhum evento é inventado para \
                             preencher a tabela.",
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                });
            }
            None => self.table(ui, &theme),
        }

        ui.add_space(theme.spacing.md);
        ui.label(
            RichText::new(
                "Somente leitura: o nó evdev é aberto O_RDONLY e nunca é agarrado, então o \
                 teclado continua servindo ao sistema. A camada mostrada é o perfil selecionado \
                 na barra do topo — o evento cru do kernel não carrega camada. Ao sair da \
                 página, a escuta para.",
            )
            .size(theme.type_scale.micro)
            .color(p.text_faint),
        );
    }

    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        ctx: &RawTestContext,
        title: &str,
        action_label: &str,
    ) {
        let p = theme.palette;
        widgets::card(ui, theme, title, None, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("nó evdev")
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                let current = self
                    .panel
                    .selected
                    .as_ref()
                    .and_then(|path| self.panel.nodes.iter().find(|node| &node.path == path))
                    .map(node_label)
                    .unwrap_or_else(|| "nenhum nó selecionado".to_string());
                egui::ComboBox::from_id_salt(format!("raw-node-{}", self.panel.kind.label_pt()))
                    .selected_text(RichText::new(current).size(theme.type_scale.small))
                    .width(360.0)
                    .show_ui(ui, |ui| {
                        for node in &self.panel.nodes {
                            let selected = self.panel.selected.as_ref() == Some(&node.path);
                            if ui.selectable_label(selected, node_label(node)).clicked() {
                                self.panel.selected = Some(node.path.clone());
                            }
                        }
                        if self.panel.nodes.is_empty() {
                            ui.label(RichText::new("nenhum nó desta placa").small());
                        }
                    });
                let can_scan = ctx.has_board && !ctx.demo;
                if ui
                    .add_enabled(can_scan, egui::Button::new("Procurar"))
                    .on_hover_text("lê /sys/class/input; não abre dispositivo")
                    .clicked()
                {
                    self.panel.scan(ctx.vendor, ctx.product);
                }
                let can_start = !self.panel.nodes.is_empty();
                if self.panel.is_listening() {
                    if ui.button("Parar").clicked() {
                        self.panel.stop();
                    }
                } else if ui
                    .add_enabled(can_start, egui::Button::new(action_label))
                    .clicked()
                {
                    if let Err(error) = self.panel.start() {
                        self.panel.error = Some(error);
                    }
                }
                if !self.panel.events.is_empty() && ui.button("Limpar").clicked() {
                    self.panel.clear();
                }
            });
            if let Some(node) = self
                .panel
                .selected
                .as_ref()
                .and_then(|path| self.panel.nodes.iter().find(|node| &node.path == path))
            {
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(format!("{} · {}", node.name, node.path.display()))
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
            }
        });
    }

    fn table(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        widgets::card(
            ui,
            theme,
            "Eventos crus",
            Some("fluxo de eventos ao vivo · mais recente primeiro"),
            |ui| {
            egui::Grid::new(format!("raw-grid-{}", self.panel.kind.label_pt()))
                .num_columns(5)
                .striped(true)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    for column in ["Tecla / eixo", "Código", "Ação", "Camada", "Instante"] {
                        ui.label(
                            RichText::new(column)
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                    }
                    ui.end_row();
                    for event in self.panel.events.iter().rev().take(60) {
                        ui.label(
                            RichText::new(event.name_pt())
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(format!("0x{:03x} ({})", event.code, event.code))
                                .family(FontFamily::Monospace)
                                .size(theme.type_scale.mono)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(event.action_pt())
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(format!("P{}", event.layer))
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(&event.at)
                                .family(FontFamily::Monospace)
                                .size(theme.type_scale.mono)
                                .color(p.text_muted),
                        );
                        ui.end_row();
                    }
                });
            ui.add_space(theme.spacing.xs);
            ui.label(
                RichText::new(format!(
                    "{} evento(s) nesta sessão · nomes pela posição física (layout US)",
                    self.panel.events.len()
                ))
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        });
    }
}

fn node_label(node: &InputNode) -> String {
    format!("{} — {} ({})", node.usb(), node.name, node.path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_panel_never_proves_a_write() {
        let source = include_str!("rawtest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(!source.contains("can_send"), "a página não pode pedir gate de escrita");
        assert!(!source.contains("ConfirmAction"), "não há confirmação de envio aqui");
        assert!(!source.contains("send_frame"), "não há frame nesta página");
    }

    #[test]
    fn a_node_label_carries_usb_name_and_path() {
        let node = InputNode {
            path: PathBuf::from("/dev/input/event3"),
            name: "HE65".into(),
            vendor: 0x3151,
            product: 0x5030,
            kind: InputKind::Keyboard,
        };
        assert_eq!(node_label(&node), "3151:5030 — HE65 (/dev/input/event3)");
    }
}
