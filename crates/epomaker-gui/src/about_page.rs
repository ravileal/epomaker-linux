//! The About screen: what the catalogue claims and what was measured.

#[allow(unused_imports)]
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
        "não há seletor de tema: o app oficial tem só o tema claro (DESIGN.md §9 diz que não \
         existe tema escuro), e esta janela implementa exatamente essa paleta. Um seletor aqui \
         seria um botão que não muda nada, então ele não aparece.",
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

impl GuiApp {
    /// Sobre: version, stack, the fonts, what is proven and what is not.
    pub(crate) fn about_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new("configurador Linux")
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(theme.spacing.sm);
        widgets::card(
            ui,
            &theme,
            "EPOMAKER para Linux",
            Some(&format!("versão {}", env!("CARGO_PKG_VERSION"))),
            |ui| {
                ui.label(
                    RichText::new(
                        "Configurador desktop para as placas que este workspace já sabe \
                         endereçar, construído só sobre os caminhos provados no hardware. \
                         O que não foi provado aparece marcado e atrás do switch \"avançado\", \
                         nunca escondido.",
                    )
                    .size(theme.type_scale.body)
                    .color(p.text),
                );
                ui.add_space(theme.spacing.md);
                egui::Grid::new("sobre-stack")
                    .num_columns(2)
                    .spacing([24.0, 8.0])
                    .show(ui, |ui| {
                        let rows = [
                            ("versão do app", env!("CARGO_PKG_VERSION")),
                            ("interface", "egui 0.31 + eframe (glow)"),
                            ("fonte de UI", theme.fonts.ui),
                            ("fonte de hex", theme.fonts.mono),
                            (
                                "paleta",
                                "tema claro do app oficial (re/analysis/ui/DESIGN.md)",
                            ),
                            (
                                "caminho verificado",
                                "um slot por vez, com releitura comparada",
                            ),
                        ];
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
            },
        );
        ui.add_space(theme.spacing.xl);
        // Scope first, before the device details: the two absences are a
        // decision, and the operator should not have to scroll to find them.
        widgets::card(
            ui,
            &theme,
            "Fora de escopo (por decisão)",
            Some("três ausências que não são esquecimento"),
            |ui| {
                for (name, reason) in OUT_OF_SCOPE {
                    ui.horizontal(|ui| {
                        widgets::pill(ui, &theme, "fora de escopo", PillTone::Muted);
                        ui.label(
                            RichText::new(name)
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                    });
                    ui.label(
                        RichText::new(reason)
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add_space(theme.spacing.sm);
                }
            },
        );
        ui.add_space(theme.spacing.xl);
        let board = self.board();
        widgets::card(
            ui,
            &theme,
            "Dispositivo",
            Some("os detalhes técnicos que a sidebar não mostra"),
            |ui| {
                egui::Grid::new("sobre-dispositivo")
                    .num_columns(2)
                    .spacing([24.0, 6.0])
                    .show(ui, |ui| {
                        let mut rows: Vec<(&str, String)> = Vec::new();
                        match &board {
                            Some(board) => {
                                rows.push(("VID/PID (USB)", board.usb()));
                                rows.push(("modelo", board.model.clone()));
                                rows.push(("família", board.family.clone()));
                                rows.push((
                                    "interfaces",
                                    if board.interfaces == 0 {
                                        "—".to_string()
                                    } else {
                                        board.interfaces.to_string()
                                    },
                                ));
                                rows.push((
                                    "coleção 0xFFFF/2",
                                    if board.config_collection {
                                        "presente".to_string()
                                    } else {
                                        "ausente".to_string()
                                    },
                                ));
                                rows.push((
                                    "registros no catálogo",
                                    format!(
                                        "{}{}",
                                        board.records,
                                        if board.is_unique() {
                                            ""
                                        } else {
                                            " (par ambíguo)"
                                        }
                                    ),
                                ));
                            }
                            None => rows.push(("estado", "nenhuma placa selecionada".into())),
                        }
                        if let Some(layer) = &self.pages.keyboard.layer {
                            rows.push((
                                "origem da grade",
                                match layer.source {
                                    Source::Device => "leitura HID".to_string(),
                                    Source::Capture => "captura real embutida".to_string(),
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
        let (proven_title, proven_subtitle) = match &board {
            Some(board) => proven_card_header(board.vendor_id, board.product_id),
            None => proven_card_header(0, 0),
        };
        let proven_here = board
            .as_ref()
            .map(|board| proven_pair(board.vendor_id, board.product_id))
            .unwrap_or(false);
        widgets::card(ui, &theme, proven_title, Some(proven_subtitle), |ui| {
            let proven = [
                "leitura do keymap (8 páginas de 64 bytes) e decodificação dos 128 slots",
                "escrita de um slot com o frame 0a perfil slot 00 00 01 00 ck",
                "backup por regiões (schema 2), com a recusa anotada no arquivo",
                "leitura de Ajustes por 0x84 / 0x86 / 0x89 / 0x91",
            ];
            for line in proven {
                ui.horizontal(|ui| {
                    widgets::pill(
                        ui,
                        &theme,
                        if proven_here { "ok" } else { "na bancada" },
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
            "Ainda não provado",
            Some("o switch \"avançado\" da barra do topo é o que libera"),
            |ui| {
                self.advanced_inventory(ui);
            },
        );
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
