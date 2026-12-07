//! The About screen: what the catalogue claims and what was measured.

#[allow(unused_imports)]
use rust_i18n::t;

use crate::prelude::*;

/// The three absences the About page states as decisions, not as pending work.
///
/// A test reads this table, so the reasons cannot quietly disappear from the
/// screen.
pub(crate) const OUT_OF_SCOPE: [(&str, &str); 3] = [
    (
        "Conta e galeria",
        "não existe nuvem: o app oficial guarda perfis e imagens numa conta do fornecedor; aqui \
         não há login, servidor, upload nem download. Tudo fica em arquivo local, no seu disco.",
    ),
    (
        "Modo de recuperação",
        "seria entrar no bootloader da placa (0x7F, 0xF8, 0x30 e 0xBA de OTA); um erro nesse \
         caminho deixa a placa sem firmware — risco de brick. Não oferecemos esse modo, nem \
         escondido atrás do switch avançado.",
    ),
    (
        "Aparência clara/escura",
        "não há seletor de tema: o app oficial tem só o tema claro (não existe tema escuro), \
         e esta janela implementa exatamente essa paleta. Um seletor aqui seria um botão que \
         não muda nada, então ele não aparece.",
    ),
];



pub(crate) struct AboutPage {
    _private: (),
}

impl Default for AboutPage {
    fn default() -> Self {
        Self { _private: () }
    }
}

/// Localized form of [`OUT_OF_SCOPE`] for the screen: the same three
/// decisions, with the recovery entry shortened when the diagnostic gate is
/// off, exactly as the page rendered it before.
pub(crate) fn out_of_scope_localized(debug: bool) -> Vec<(String, String)> {
    OUT_OF_SCOPE
        .iter()
        .map(|(name, _reason)| match *name {
            "Conta e galeria" => (
                t!("about.scope.account_name").into_owned(),
                t!("about.scope.account_reason").into_owned(),
            ),
            "Modo de recuperação" => (
                t!("about.scope.recovery_name").into_owned(),
                if debug {
                    t!("about.scope.recovery_reason_debug").into_owned()
                } else {
                    t!("about.scope.recovery_reason_clean").into_owned()
                },
            ),
            _ => (
                t!("about.scope.appearance_name").into_owned(),
                t!("about.scope.appearance_reason").into_owned(),
            ),
        })
        .collect()
}

/// A paragraph of prose capped at ~760 px (≈ 75 characters at the body size),
/// so the About page does not run a 1000+ px line across the card.
pub(crate) fn prose(ui: &mut egui::Ui, text: impl Into<String>, size: f32, color: Color32) {
    let width = ui.available_width().min(760.0);
    ui.allocate_ui_with_layout(
        Vec2::new(width.max(1.0), 0.0),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_max_width(760.0);
            ui.add(
                egui::Label::new(RichText::new(text.into()).size(size).color(color)).wrap(),
            );
        },
    );
}

impl GuiApp {
    /// Sobre: version, stack, the fonts, what is proven and what is not.
    pub(crate) fn about_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        ui.label(
            RichText::new(t!("about.tagline").into_owned())
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(theme.spacing.sm);
        widgets::card(
            ui,
            &theme,
            &t!("about.card.title").into_owned(),
            Some(
                &t!(
                    "about.card.version_subtitle",
                    version = env!("CARGO_PKG_VERSION")
                )
                .into_owned(),
            ),
            |ui| {
                prose(
                    ui,
                    t!("about.card.intro").into_owned(),
                    theme.type_scale.body,
                    p.text,
                );
                ui.add_space(theme.spacing.md);
                egui::Grid::new("sobre-stack")
                    .num_columns(2)
                    .spacing([24.0, 8.0])
                    .show(ui, |ui| {
                        let mut rows: Vec<(String, String)> = vec![
                            (
                                t!("about.row.app_version").into_owned(),
                                env!("CARGO_PKG_VERSION").to_string(),
                            ),
                            (
                                t!("about.row.firmware_version").into_owned(),
                                crate::settings_page::firmware_not_published(),
                            ),
                        ];
                        if debug {
                            rows.push((
                                t!("about.row.interface").into_owned(),
                                "egui 0.31 + eframe (glow)".to_string(),
                            ));
                            rows.push((
                                t!("about.row.ui_font").into_owned(),
                                theme.fonts.ui.to_string(),
                            ));
                            rows.push((
                                t!("about.row.palette").into_owned(),
                                t!("about.row.palette_value_debug").into_owned(),
                            ));
                        }
                        rows.push((
                            t!("about.row.verified_path").into_owned(),
                            t!("about.row.verified_path_value").into_owned(),
                        ));
                        for (key, value) in rows {
                            ui.label(
                                RichText::new(key)
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.label(
                                RichText::new(value)
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.end_row();
                        }
                    });
                prose(
                    ui,
                    crate::settings_page::firmware_absent_reason(),
                    theme.type_scale.micro,
                    p.text_muted,
                );
            },
        );
        ui.add_space(theme.spacing.xl);
        // Scope first, before the device details: the two absences are a
        // decision, and the operator should not have to scroll to find them.
        widgets::card(
            ui,
            &theme,
            &t!("about.scope_card.title").into_owned(),
            Some(&t!("about.scope_card.subtitle").into_owned()),
            |ui| {
                for (name, reason) in out_of_scope_localized(debug) {
                    ui.horizontal(|ui| {
                        widgets::pill(
                            ui,
                            &theme,
                            &t!("about.scope_pill").into_owned(),
                            PillTone::Muted,
                        );
                        ui.label(
                            RichText::new(name)
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                    });
                    prose(ui, reason, theme.type_scale.small, p.text_muted);
                    ui.add_space(theme.spacing.sm);
                }
            },
        );
        ui.add_space(theme.spacing.xl);
        // A integração com a sessão vem logo depois do escopo: é onde o
        // operador procura os switches do sistema, e onde as ausências que
        // não são esquecimento (bandeja, estados do preview, reset) aparecem
        // com o motivo, no mesmo lugar.
        self.system_settings_card(ui);
        ui.add_space(theme.spacing.xl);
        let board = self.board();
        if debug {
            widgets::card(
                ui,
                &theme,
                &t!("about.device_card.title").into_owned(),
                Some(&t!("about.device_card.subtitle").into_owned()),
                |ui| {
                egui::Grid::new("sobre-dispositivo")
                    .num_columns(2)
                    .spacing([24.0, 6.0])
                    .show(ui, |ui| {
                        let mut rows: Vec<(String, String)> = Vec::new();
                        // A linha dedicada que o fornecedor mostra
                        // ("Current device VID/PID:"). O par vem da seleção da
                        // sessão, não de uma constante do catálogo.
                        rows.push((
                            t!("about.device.vid_pid_label").into_owned(),
                            match self.selected_vid_pid() {
                                Some((vendor, product)) => {
                                    format!("{vendor:04x}:{product:04x}")
                                }
                                None => t!("about.device.no_pair").into_owned(),
                            },
                        ));
                        match &board {
                            Some(board) => {
                                rows.push((
                                    t!("about.device.model_label").into_owned(),
                                    board.model.clone(),
                                ));
                                rows.push((
                                    t!("light.row.family").into_owned(),
                                    board.family.clone(),
                                ));
                                rows.push((
                                    t!("about.device.interfaces_label").into_owned(),
                                    if board.interfaces == 0 {
                                        "—".to_string()
                                    } else {
                                        board.interfaces.to_string()
                                    },
                                ));
                                rows.push((
                                    t!("about.device.collection_label").into_owned(),
                                    if board.config_collection {
                                        t!("about.device.present").into_owned()
                                    } else {
                                        t!("about.device.absent").into_owned()
                                    },
                                ));
                                rows.push((
                                    t!("about.device.records_label").into_owned(),
                                    if board.is_unique() {
                                        board.records.to_string()
                                    } else {
                                        t!(
                                            "about.device.records_ambiguous",
                                            records = board.records
                                        )
                                        .into_owned()
                                    },
                                ));
                            }
                            None => rows.push((
                                t!("about.device.state_label").into_owned(),
                                t!("common.no_board_selected").into_owned(),
                            )),
                        }
                        if let Some(layer) = &self.pages.keyboard.layer {
                            rows.push((
                                t!("about.device.grid_origin_label").into_owned(),
                                match layer.source {
                                    Source::Device => {
                                        t!("about.device.grid_origin_hid").into_owned()
                                    }
                                    Source::Capture => {
                                        t!("keyboard.other.source_capture_debug").into_owned()
                                    }
                                },
                            ));
                        }
                        for (key, value) in rows {
                            ui.label(
                                RichText::new(key)
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.label(
                                RichText::new(value)
                                    .size(theme.type_scale.small)
                                    .color(p.text),
                            );
                            ui.end_row();
                        }
                    });
                },
            );
            ui.add_space(theme.spacing.xl);
        }
        let (proven_title, proven_subtitle) = match &board {
            Some(board) => {
                proven_card_header_gated(board.vendor_id, board.product_id, debug)
            }
            None => proven_card_header_gated(0, 0, debug),
        };
        let proven_here = board
            .as_ref()
            .map(|board| proven_pair(board.vendor_id, board.product_id))
            .unwrap_or(false);
        widgets::card(ui, &theme, &proven_title, Some(&proven_subtitle), |ui| {
            let proven = if debug {
                [
                    t!("about.proven.debug_1").into_owned(),
                    t!("about.proven.debug_2").into_owned(),
                    t!("about.proven.debug_3").into_owned(),
                    t!("about.proven.debug_4").into_owned(),
                ]
            } else {
                [
                    t!("about.proven.clean_1").into_owned(),
                    t!("about.proven.clean_2").into_owned(),
                    t!("about.proven.clean_3").into_owned(),
                    t!("about.proven.clean_4").into_owned(),
                ]
            };
            for line in proven {
                ui.horizontal(|ui| {
                    widgets::pill(
                        ui,
                        &theme,
                        &if proven_here {
                            "ok".to_string()
                        } else {
                            t!("about.proven.pill_bench").into_owned()
                        },
                        if proven_here {
                            PillTone::Ok
                        } else {
                            PillTone::Warn
                        },
                    );
                    ui.label(
                        RichText::new(line)
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                });
                ui.add_space(theme.spacing.xs);
            }
        });
        ui.add_space(theme.spacing.xl);
        widgets::card(
            ui,
            &theme,
            &t!("about.unproven_card.title").into_owned(),
            Some(&t!("about.unproven_card.subtitle").into_owned()),
            |ui| {
                self.advanced_inventory(ui);
            },
        );
    }
}

impl GuiApp {
    /// A sessão do desktop e os limites declarados: os três switches que a
    /// pilha consegue cumprir sem crate nova e as três ausências com motivo.
    ///
    /// Nada aqui grava no mapa ou na iluminação; o botão do reset só abre a
    /// recusa, e os switches escrevem, no máximo, o `prefs.json` e um
    /// `.desktop` de autostart.
    pub(crate) fn system_settings_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        let system = &mut self.system;
        let mut open_factory_reset = false;
        widgets::card(
            ui,
            &theme,
            &t!("about.system_card.title").into_owned(),
            Some(&t!("about.system_card.subtitle").into_owned()),
            |ui| {
                // Os dois switches de inicialização mudaram para Ajustes
                // ("Opções de inicialização"), onde o original os põe; aqui
                // fica só o que é desta página.
                ui.label(
                    RichText::new(t!("about.system.startup_note").into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
                ui.add_space(theme.spacing.xs);
                let notify_ready = system.notifications_available();
                let mut notifications = system.notifications;
                let response = ui.add_enabled(
                    notify_ready,
                    egui::Checkbox::new(
                        &mut notifications,
                        t!("about.system.notifications_label").into_owned(),
                    ),
                );
                if response.changed() {
                    let _ = system.set_notifications(notifications);
                }
                if notify_ready {
                    response.on_hover_text(t!("about.system.notify_send_hover").into_owned());
                } else {
                    response.on_disabled_hover_text(crate::sysmenu::notify_absent());
                    ui.label(
                        RichText::new(crate::sysmenu::notify_absent())
                            .size(theme.type_scale.micro)
                            .color(p.warn),
                    );
                }
                if let Some(error) = &system.save_error {
                    ui.label(
                        RichText::new(
                            t!("about.system.switch_not_saved", error = error).into_owned(),
                        )
                            .size(theme.type_scale.micro)
                            .color(p.danger),
                    );
                }
                if let Some((ok, text)) = &system.last {
                    ui.label(
                        RichText::new(text)
                            .size(theme.type_scale.micro)
                            .color(if *ok { p.text_muted } else { p.danger }),
                    );
                }
                ui.add_space(theme.spacing.sm);
                if debug {
                    for line in [
                        crate::sysmenu::tray_absent(),
                        crate::sysmenu::preview_states_absent(),
                    ] {
                        ui.label(
                            RichText::new(line)
                                .size(theme.type_scale.micro)
                                .color(p.warn),
                        );
                        ui.add_space(4.0);
                    }
                }
                prose(
                    ui,
                    crate::sysmenu::factory_reset_refused(debug),
                    theme.type_scale.micro,
                    p.warn,
                );
                ui.add_space(4.0);
                prose(
                    ui,
                    crate::sysmenu::safe_reset_path(debug),
                    theme.type_scale.micro,
                    p.text_muted,
                );
                ui.add_space(theme.spacing.sm);
                if ui
                    .button(t!("about.system.factory_reset_button").into_owned())
                    .clicked()
                {
                    open_factory_reset = true;
                }
                // A contagem regressiva já é declarada ausente na aba Tela; a
                // evidência fica citada aqui porque a pergunta volta.
                if let Some(absent) = crate::screen::absent_countdown() {
                    if crate::debug::enabled() {
                        ui.add_space(theme.spacing.xs);
                        ui.label(
                            RichText::new(
                                t!(
                                    "about.system.countdown_line",
                                    reason = absent.reason
                                )
                                .into_owned(),
                            )
                                .size(theme.type_scale.micro)
                                .color(p.text_faint),
                        );
                    }
                }
            },
        );
        if open_factory_reset {
            self.factory_reset_open = true;
        }
    }
}

impl AboutPage {
    /// The page's one entry point. The shell hands over the frame, the page
    /// draws from its own state, and the shell gets back an optional action.
    ///
    /// The state is swapped into the shell for the duration so the existing
    /// `impl GuiApp` body sees `self.pages.about` without a second borrow;
    /// it is swapped back before returning, so the page ends up owning the
    /// state again.
    pub(crate) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut GuiApp,
    ) -> Option<Action> {
        std::mem::swap(&mut app.pages.about, self);
        app.about_tab(ui);
        std::mem::swap(&mut app.pages.about, self);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clean_about_text_cites_no_document_and_no_workspace() {
        // A versão limpa é texto de produto: sem caminho de documento interno e
        // sem "workspace", que só existe para quem constrói o app.
        for (name, reason) in OUT_OF_SCOPE {
            for text in [name, reason] {
                assert!(!text.contains("DESIGN.md"), "{text}");
                assert!(!text.to_lowercase().contains("workspace"), "{text}");
            }
        }
        assert!(OUT_OF_SCOPE
            .iter()
            .all(|(_, reason)| reason.contains("não") || reason.contains("sem")));
    }

    #[test]
    fn the_firmware_line_states_the_absence_instead_of_a_number() {
        assert_eq!(
            crate::settings_page::FIRMWARE_NOT_PUBLISHED,
            "não publicado pelo modelo"
        );
        assert!(crate::settings_page::FIRMWARE_ABSENT_REASON.contains("nenhuma foi provada"));
    }
}

/// The About paragraphs are prose, not headlines: the test measures the painted
/// galley and fails if a line runs wider than the 760 px measure.
#[cfg(test)]
mod measure_tests {
    use super::*;

    fn collect(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(text) => out.push((
                text.galley.text().to_string(),
                Rect::from_min_size(text.pos, text.galley.size()),
            )),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, out);
                }
            }
            _ => {}
        }
    }

    fn painted(app: &mut GuiApp, width: f32) -> Vec<(String, Rect)> {
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut texts = Vec::new();
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 960.0),
                )),
                ..Default::default()
            });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(&ctx, |ui| app.about_tab(ui));
            let output = ctx.end_pass();
            texts.clear();
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut texts);
            }
        }
        texts
    }

    #[test]
    fn the_about_paragraphs_keep_a_760_px_measure() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut app = GuiApp::for_test();
        app.debug = false;
        let texts = painted(&mut app, 1136.0);
        let (text, rect) = texts
            .iter()
            .find(|(text, _)| text.starts_with("Configurador desktop para as placas"))
            .expect("o parágrafo de abertura não foi pintado");
        assert!(
            text.contains("nunca escondido"),
            "o parágrafo saiu incompleto: {text:?}"
        );
        assert!(
            rect.width() <= 760.5,
            "o parágrafo mede {:.1} px, acima do limite de 760",
            rect.width()
        );
    }
}
