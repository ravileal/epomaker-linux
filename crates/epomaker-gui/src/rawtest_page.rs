//! Shared body for the two raw-input test screens.
//!
//! The keyboard and mouse tests differ only in the copy and in which kind of
//! node they read; both draw the same read-only panel. Keeping the drawing here
//! means the "no write route" property is one file, not two copies that can
//! drift apart.

#[allow(unused_imports)]
use crate::clicksound::ClickSound;
use rust_i18n::t;

use crate::prelude::*;
use crate::rawinput::{InputKind, InputNode, RawPanel};
use crate::simulation;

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
    /// Polling rate the mouse configuration carries, when it was read.
    pub polling_hz: Option<u32>,
    /// `(dpi, slot 1-based, slot count)`: the stage the configuration keeps.
    pub dpi: Option<(u16, u8, u8)>,
    /// `true` when the DPI/polling came from the board, `false` when the page
    /// only has the local draft.
    pub pointer_read: bool,
}

pub(crate) struct RawTestPage {
    pub panel: RawPanel,
    /// Switch and system player of the optional click sound.
    pub sound: ClickSound,
    /// The simulation mode: synthetic rows instead of evdev. Off by default.
    pub simulate: bool,
    /// `true` when the owning page already drew [`Self::badges`] at the top;
    /// the shared body then skips the row instead of painting it twice.
    pub(crate) badges_hoisted: bool,
}

impl RawTestPage {
    pub fn new(kind: InputKind) -> Self {
        Self {
            panel: RawPanel::new(kind),
            sound: ClickSound::load(),
            simulate: false,
            badges_hoisted: false,
        }
    }

    /// The read-only badge row. The mouse page draws it inside the shared
    /// header and the keyboard page draws it above its own keyboard card; both
    /// use this function so the words and the order can never drift apart.
    pub(crate) fn badges(&self, ui: &mut egui::Ui, theme: &Theme) {
        ui.horizontal(|ui| {
            widgets::pill(
                ui,
                theme,
                &t!("fn.read_only").into_owned(),
                PillTone::Info,
            );
            widgets::pill(
                ui,
                theme,
                &t!("rawtest.badge.no_write_route").into_owned(),
                PillTone::Muted,
            );
            if self.panel.is_listening() {
                widgets::pill(
                    ui,
                    theme,
                    &t!("mouse.mag_live_listening").into_owned(),
                    PillTone::Ok,
                );
            }
            if self.simulate {
                widgets::pill(
                    ui,
                    theme,
                    &t!("rawtest.badge.simulation").into_owned(),
                    PillTone::Warn,
                );
            }
            if self.sound.enabled && self.sound.available() {
                widgets::pill(
                    ui,
                    theme,
                    &t!("rawtest.badge.click_sound").into_owned(),
                    PillTone::Info,
                );
            }
        });
    }

    /// `title`/`intro`/`action` are the page's own words; everything else is
    /// the same instrument.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &RawTestContext,
        intro: &str,
        action_label: &str,
    ) {
        let theme = ctx.theme;
        let p = theme.palette;
        self.panel.set_layer(ctx.profile + 1);
        let presses_before = press_count(&self.panel.events);
        let received = self.panel.drain();
        if received {
            // One beep per batch: a held key is many presses in a few frames.
            let presses = press_count(&self.panel.events).saturating_sub(presses_before);
            self.sound.play(presses);
        }
        if received || self.panel.is_listening() {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        // First visit with a real board: list the nodes without opening one.
        if ctx.has_board && !ctx.demo && !self.panel.scanned && self.panel.error.is_none() {
            self.panel.scan(ctx.vendor, ctx.product);
        }

        if !self.badges_hoisted {
            self.badges(ui, &theme);
        }
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(intro)
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(theme.spacing.md);

        self.controls(ui, &theme, ctx, action_label);

        ui.add_space(theme.spacing.md);
        let empty = if self.simulate && !self.panel.events.is_empty() {
            None
        } else {
            self.panel.empty_reason(ctx.has_board, ctx.demo)
        };
        match empty {
            Some(_) if self.simulate => {
                widgets::card(
                    ui,
                    &theme,
                    &t!("rawtest.simulation_card.title").into_owned(),
                    None,
                    |ui| {
                    ui.label(
                        RichText::new(simulation::description(self.panel.kind))
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add_space(theme.spacing.xs);
                    ui.label(
                        RichText::new(t!("rawtest.simulation_card.note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                });
            }
            Some(reason) => {
                widgets::card(
                    ui,
                    &theme,
                    &t!("rawtest.empty_card.title").into_owned(),
                    None,
                    |ui| {
                    ui.label(
                        RichText::new(reason)
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(t!("rawtest.empty_card.note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                });
            }
            None => self.table(ui, &theme),
        }

        ui.add_space(theme.spacing.md);
        ui.label(
            RichText::new(if crate::debug::enabled() {
                t!("rawtest.footer_debug").into_owned()
            } else {
                t!("rawtest.footer_clean").into_owned()
            })
            .size(theme.type_scale.micro)
            .color(p.text_faint),
        );
    }

    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        ctx: &RawTestContext,
        action_label: &str,
    ) {
        let p = theme.palette;
        // O título do cartão não repete o título da página: a página é "Teste
        // de teclado"/"Teste de mouse" e o cartão agrupa os controles.
        widgets::card(
            ui,
            theme,
            &t!("rawtest.controls.title").into_owned(),
            None,
            |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t!("rawtest.controls.evdev_node").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                let current = self
                    .panel
                    .selected
                    .as_ref()
                    .and_then(|path| self.panel.nodes.iter().find(|node| &node.path == path))
                    .map(node_label)
                    .unwrap_or_else(|| t!("rawtest.controls.no_node_selected").into_owned());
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
                            ui.label(
                                RichText::new(t!("rawtest.controls.no_board_node").into_owned())
                                    .small(),
                            );
                        }
                    });
                let can_scan = ctx.has_board && !ctx.demo;
                if ui
                    .add_enabled(
                        can_scan,
                        egui::Button::new(t!("rawtest.controls.scan_button").into_owned()),
                    )
                    .on_hover_text(t!("rawtest.controls.scan_hover").into_owned())
                    .clicked()
                {
                    self.panel.scan(ctx.vendor, ctx.product);
                }
                let can_start = !self.panel.nodes.is_empty();
                if self.panel.is_listening() {
                    if ui.button(t!("mouse.mag_live_stop").into_owned()).clicked() {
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
                if !self.panel.events.is_empty()
                    && ui
                        .button(t!("macro.clear_confirm_button").into_owned())
                        .clicked()
                {
                    self.panel.clear();
                }
            });
            ui.add_space(theme.spacing.xs);
            ui.horizontal_wrapped(|ui| {
                let mut simulate = self.simulate;
                if widgets::switch(
                    ui,
                    theme,
                    &mut simulate,
                    &t!("rawtest.controls.simulation_switch").into_owned(),
                )
                .changed()
                {
                    self.simulate = simulate;
                    if simulate {
                        // A real listener next to synthetic rows would mix two
                        // sources with no way to tell them apart: stop it.
                        self.panel.stop();
                    }
                }
                if self.simulate
                    && ui
                        .button(t!("rawtest.controls.inject_button").into_owned())
                        .clicked()
                {
                    simulation::inject(&mut self.panel);
                    self.sound.play(simulation::presses(self.panel.kind));
                    ui.ctx().request_repaint();
                }
            });
            if self.simulate {
                // A descrição ocupa a linha inteira do cartão; antes ela
                // começava no meio da linha do switch e a continuação caía
                // órfã na margem.
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(simulation::description(self.panel.kind))
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
            }
            ui.add_space(theme.spacing.xs);
            self.sound
                .controls(ui, theme, self.simulate || !self.panel.events.is_empty());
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
            &t!("rawtest.table.title").into_owned(),
            Some(&t!("rawtest.table.subtitle").into_owned()),
            |ui| {
            egui::Grid::new(format!("raw-grid-{}", self.panel.kind.label_pt()))
                .num_columns(6)
                .striped(true)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    for column in [
                        t!("rawtest.table.col_key_axis").into_owned(),
                        t!("rawtest.table.col_code").into_owned(),
                        t!("rawtest.table.col_action").into_owned(),
                        t!("rawtest.table.col_layer").into_owned(),
                        t!("rawtest.table.col_instant").into_owned(),
                        t!("rawtest.table.col_origin").into_owned(),
                    ] {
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
                            RichText::new(
                                crate::rawinput::evdev_symbol(event.code, event.relative)
                                    .map(|symbol| format!("{symbol} · 0x{:03x}", event.code))
                                    .unwrap_or_else(|| {
                                        format!("0x{:03x} ({})", event.code, event.code)
                                    }),
                            )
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
                        // A última coluna preenche o resto do cartão: a
                        // faixa zebrada vai até a borda, não para na largura
                        // do conteúdo.
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if event.synthetic {
                                    t!("rawtest.table.origin_synthetic").into_owned()
                                } else {
                                    "evdev".to_string()
                                })
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            );
                            crate::mouse_page::fill_last_cell(ui);
                        });
                        ui.end_row();
                    }
                });
            ui.add_space(theme.spacing.xs);
            ui.label(
                RichText::new(
                    t!(
                        "rawtest.table.footer_line",
                        count = self.panel.events.len()
                    )
                    .into_owned(),
                )
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        });
    }
}

/// Key/button presses (value 1, not repeats) in a log. Relative axes and
/// releases are not clicks.
fn press_count(events: &[crate::rawinput::RawEvent]) -> usize {
    events
        .iter()
        .filter(|event| !event.relative && event.value == 1)
        .count()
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

    #[test]
    fn a_press_counts_once_and_motion_or_release_does_not() {
        let mut panel = RawPanel::new(InputKind::Mouse);
        simulation::inject(&mut panel);
        assert_eq!(press_count(&panel.events), 1, "só o BTN_LEFT down conta");
        let keys = simulation::events(InputKind::Keyboard, 1, 0);
        assert_eq!(press_count(&keys), 3);
    }

    #[test]
    fn the_shared_panel_carries_the_simulation_and_the_sound() {
        let source = include_str!("rawtest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(source.contains("simulation::inject"));
        assert!(source.contains("sound.play"));
        assert!(source.contains("sound\n                .controls") || source.contains("sound.controls"));
        // The simulation stops the real reader instead of mixing sources.
        assert!(source.contains("self.panel.stop()"));
        // Rows say where they came from.
        assert!(source.contains("rawtest.table.origin_synthetic")
            && source.contains("\"evdev\""));
        // The synthetic-origin answer resolves to "sim" in pt-BR.
        let origin = rust_i18n::t!("rawtest.table.origin_synthetic", locale = "pt-BR");
        assert_eq!(origin.as_ref(), "sim");
    }
}
