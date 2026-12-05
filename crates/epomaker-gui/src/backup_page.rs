//! The Backup screen: capture, preview and restore by region.

#[allow(unused_imports)]
use crate::prelude::*;

/// The restore warning never disappears: the switch changes what the operator
/// can do, never whether the path is unverified.
pub(crate) fn restore_warning_text(advanced: bool) -> &'static str {
    if advanced {
        "restaurar reescreve regiões inteiras; este caminho não foi verificado em \
         hardware. O switch está ligado, mas a escrita continua não medida."
    } else {
        "restaurar reescreve regiões inteiras, caminho não verificado em hardware. \
         Ligue \"avançado\" para liberar."
    }
}


/// The header seal that keeps the same warning visible while the body is
/// scrolled away.
pub(crate) fn restore_header_pill(advanced: bool) -> bool {
    advanced
}

pub(crate) struct BackupPage {
    pub(crate) backup_path: String,
    pub(crate) backup: Option<BackupSummary>,
    pub(crate) restore_path: String,
    pub(crate) preview: Option<RestorePreview>,
    pub(crate) restore_report: Option<RestoreReport>,
}

impl Default for BackupPage {
    fn default() -> Self {
        Self {
            backup_path: String::new(),
            backup: None,
            restore_path: String::new(),
            preview: None,
            restore_report: None,
        }
    }
}

impl GuiApp {
    pub(crate) fn start_backup(&mut self) {
        let Some(board) = self.board() else {
            return;
        };
        if self.is_demo() {
            self.publish(crate::notice::Notice::refused(
                crate::notice::Domain::Backup,
                crate::notice::NoticeCode::Unsupported,
                if self.debug {
                    "modo captura real não tem HID para ler o backup"
                } else {
                    "nenhuma placa conectada nesta sessão: não há de onde ler o backup"
                },
            ));
            return;
        }
        let Some(family_key) = board.family_key.and_then(royuan_family) else {
            self.publish(crate::notice::Notice::refused(
                crate::notice::Domain::Backup,
                crate::notice::NoticeCode::Unsupported,
                "família sem backend de regiões nesta placa",
            ));
            return;
        };
        if self.pages.backup.backup_path.trim().is_empty() {
            self.pages.backup.backup_path = session::default_backup_path(board.vendor_id, board.product_id)
                .display()
                .to_string();
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.publish_refusal(crate::notice::Domain::Backup, &refusal);
            return;
        }
        let out = PathBuf::from(self.pages.backup.backup_path.clone());
        let (tx, rx) = channel();
        let model = board.model.clone();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::backup(vid, pid, family_key, &model, &out);
            let _ = tx.send(Msg::BackedUp(result));
        });
        if let Err(error) = self.start("capturando regiões", rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Backup,
                error,
            ));
        }
    }
    pub(crate) fn start_preview(&mut self) {
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.publish_refusal(crate::notice::Domain::Backup, &refusal);
            return;
        }
        let path = PathBuf::from(self.pages.backup.restore_path.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Previewed(session::preview_restore(&path)));
        });
        if let Err(error) = self.start("lendo o arquivo de backup", rx) {
            self.publish(crate::notice::Notice::file_failed(
                crate::notice::Domain::Backup,
                error,
            ));
        }
    }
    pub(crate) fn start_restore(&mut self, preview: RestorePreview, keymap_only: bool) {
        let selected = self.board();
        if let Err(refusal) = gates::can_send(
            selected.as_ref(),
            gates::PlanKind::Restore,
            false,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Backup, &refusal);
            return;
        }
        let Some(board) = selected else {
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.publish(crate::notice::Notice::refused(
                crate::notice::Domain::Backup,
                crate::notice::NoticeCode::Unsupported,
                "família sem backend de regiões",
            ));
            return;
        };
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.publish_refusal(crate::notice::Domain::Backup, &refusal);
            return;
        }
        let (tx, rx) = channel();
        let path = preview.path.clone();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = if keymap_only {
                session::restore_keymap_only(vid, pid, family, &path)
            } else {
                session::restore(vid, pid, family, &path)
            };
            let _ = tx.send(Msg::Restored(result));
        });
        if let Err(error) = self.start("replicando o backup", rx) {
            self.publish(crate::notice::Notice::file_failed(
                crate::notice::Domain::Backup,
                error,
            ));
        }
    }
    pub(crate) fn backup_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        let demo = self.is_demo();
        let mut open_local = false;
        ui.label(
            RichText::new(if debug {
                "API de regiões (schema 2): captura identity, keymap_layers, lighting, macros, \
                 per_key_lighting e settings; o que a placa recusa entra no arquivo com o motivo."
            } else {
                "Guarda a configuração do teclado num arquivo: o que a placa recusa ler entra \
                 no backup com o motivo."
            })
            .small()
            .color(p.text_muted),
        );
        // O original não tem aba Backup: backup e restauração moram em
        // "Local Configuration". A separação foi avaliada e mantida porque este
        // arquivo é um backup de regiões e a outra página guarda esquemas
        // nomeados — dois formatos, dois botões, um atalho entre eles.
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(
                    "os esquemas nomeados e a exportação ficam em Configurações locais",
                )
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
            if ui.small_button("Abrir Configurações locais").clicked() {
                open_local = true;
            }
        });
        ui.add_space(theme.spacing.md);

        // O motivo fica ao lado do botão desabilitado, não só no tooltip: um
        // botão cinza sem explicação é a divergência que o original não tem.
        let backup_block = if demo {
            Some("modo demonstração: não há HID aberto para ler as regiões")
        } else if self.selection.is_none() {
            Some("nenhuma placa selecionada")
        } else if self.job.is_some() {
            Some("espere o trabalho atual terminar")
        } else {
            None
        };

        widgets::card(
            ui,
            &theme,
            "Backup",
            Some("lê as regiões da placa e grava um arquivo local"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("arquivo:")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.backup.backup_path)
                            .hint_text(
                                egui::RichText::new("ex.: caminho do .json ou .epbak")
                                    .italics()
                                    .color(p.text_faint),
                            )
                            .desired_width((ui.available_width() - 90.0).max(120.0)),
                    );
                });
                ui.add_space(theme.spacing.sm);
                ui.horizontal(|ui| {
                    let can = backup_block.is_none();
                    if ui
                        .add_enabled(can, egui::Button::new("Fazer backup"))
                        .on_hover_text(
                            "Salvar configuração: lê as regiões e grava o arquivo de backup no \
                             disco.",
                        )
                        .clicked()
                    {
                        self.start_backup();
                    }
                    if let Some(reason) = backup_block {
                        ui.add(
                            egui::Label::new(
                                RichText::new(reason)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            )
                            .wrap(),
                        );
                    }
                });
                // Estado vazio com CTA: em demo (ou sem placa) o backup não
                // pode rodar, então a página diz o que fazer em seguida em
                // vez de terminar num botão cinza.
                if demo || self.selection.is_none() {
                    ui.add_space(theme.spacing.md);
                    ui.separator();
                    ui.add_space(theme.spacing.sm);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Nenhum backup nesta sessão. Continue em Configurações \
                                 locais: lá ficam o diretório, os arquivos já gravados e a \
                                 exportação em cópia nova.",
                            )
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(theme.spacing.sm);
                    if ui.button("Abrir Configurações locais").clicked() {
                        open_local = true;
                    }
                }

                if let Some(backup) = &self.pages.backup.backup {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("gravado em {}", backup.path.display())).monospace(),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {} de {} regiões suportadas",
                            backup.family,
                            backup.supported,
                            backup.total()
                        ))
                        .small()
                        .color(p.text_muted),
                    );
                    egui::Grid::new("regioes-backup")
                        .num_columns(2)
                        .striped(true)
                        .show(ui, |ui| {
                            for line in &backup.regions {
                                ui.label(RichText::new(&line.kind).monospace());
                                ui.label(
                                    RichText::new(line.status()).small().color(if line.supported {
                                        p.text_muted
                                    } else {
                                        p.warn
                                    }),
                                );
                                ui.end_row();
                            }
                        });
                }
            },
        );

        ui.add_space(theme.spacing.md);

        widgets::card(
            ui,
            &theme,
            "Restaurar",
            Some("lê um backup do disco e mostra o plano antes de tocar a placa"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("arquivo:")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.backup.restore_path)
                            .hint_text(
                                egui::RichText::new("ex.: caminho do .json ou .epbak")
                                    .italics()
                                    .color(p.text_faint),
                            )
                            .desired_width((ui.available_width() - 90.0).max(120.0)),
                    );
                });
                ui.add_space(theme.spacing.sm);
                let preview_block = if self.pages.backup.restore_path.trim().is_empty() {
                    Some("informe o caminho de um backup para ler o plano")
                } else if self.job.is_some() {
                    Some("espere o trabalho atual terminar")
                } else {
                    None
                };
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(preview_block.is_none(), egui::Button::new("Ler plano"))
                        .clicked()
                    {
                        self.start_preview();
                    }
                    if let Some(reason) = preview_block {
                        ui.add(
                            egui::Label::new(
                                RichText::new(reason)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            )
                            .wrap(),
                        );
                    }
                });
                if let Some(preview) = &self.pages.backup.preview {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("arquivo: {}", preview.path.display())).monospace(),
                    );
                    ui.label(
                        RichText::new(format!("{} · {} · {}", preview.family, preview.model, {
                            format!("{} região(ões)", preview.regions.len())
                        }))
                        .small()
                        .color(p.text_muted),
                    );
                    egui::Grid::new("regioes-restore")
                        .num_columns(2)
                        .striped(true)
                        .show(ui, |ui| {
                            for line in &preview.regions {
                                ui.label(RichText::new(&line.kind).monospace());
                                ui.label(
                                    RichText::new(line.status()).small().color(if line.supported {
                                        p.text_muted
                                    } else {
                                        p.warn
                                    }),
                                );
                                ui.end_row();
                            }
                        });
                    if let Some(frame_hex) = &preview.first_frame {
                        ui.label(
                            RichText::new(format!(
                                "primeira página do bloco de keymap ({} páginas):",
                                preview.keymap_pages
                            ))
                            .small()
                            .color(p.text_muted),
                        );
                        ui.label(RichText::new(frame_hex).monospace().small());
                    }
                    ui.add_space(4.0);
                    let writable = preview.writable_regions().len();
                    ui.label(
                        RichText::new(restore_warning_text(self.advanced))
                            .small()
                            .color(p.warn),
                    );
                    let restore_block = if !self.advanced {
                        Some("o switch \"avançado\" é o que libera a escrita na placa")
                    } else if writable == 0 {
                        Some("o arquivo não tem região que esta placa aceite escrever")
                    } else if self.is_demo() {
                        Some("modo demonstração: a escrita só simula, não restaura")
                    } else if self.job.is_some() {
                        Some("espere o trabalho atual terminar")
                    } else {
                        None
                    };
                    let clicked = ui
                        .add_enabled(
                            restore_block.is_none(),
                            egui::Button::new(format!("Restaurar {writable} região(ões)…")),
                        )
                        .on_hover_text(
                            "Restaurar a placa: reescreve as regiões gravadas no arquivo e relê \
                             cada uma para conferir.",
                        )
                        .clicked();
                    if let Some(reason) = restore_block {
                        ui.add(
                            egui::Label::new(
                                RichText::new(reason)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            )
                            .wrap(),
                        );
                    }
                    if clicked {
                        let preview = preview.clone();
                        self.confirm = Some(Confirmed::new(
                            ConfirmAction::Restore {
                                preview: preview.clone(),
                                keymap_only: false,
                            },
                            confirm_view_restore(&preview, false),
                        ));
                    }
                }
                if let Some(report) = &self.pages.backup.restore_report {
                    ui.add_space(12.0);
                    ui.separator();
                    ui.label(widgets::strong_body(&theme, "Resultado do restore"));
                    ui.add_space(4.0);
                    egui::Grid::new("resultado-restore")
                        .num_columns(2)
                        .striped(true)
                        .show(ui, |ui| {
                            for line in &report.lines {
                                ui.label(RichText::new(line.kind.name()).monospace());
                                let ok = matches!(
                                    line.outcome,
                                    RegionRestore::Restored
                                        | RegionRestore::Verified
                                        | RegionRestore::FillerNormalized { .. }
                                );
                                ui.label(RichText::new(line.outcome.label()).small().color(if ok {
                                    p.text_muted
                                } else {
                                    p.danger
                                }));
                                ui.end_row();
                            }
                        });
                    ui.label(
                        RichText::new(report.verdict())
                            .small()
                            .color(if report.is_complete() { p.ok } else { p.danger }),
                    );
                }
            },
        );
        if open_local {
            self.tab = Tab::LocalSettings;
            self.dismiss_welcome();
        }
    }
}

impl BackupPage {
    /// The page's one entry point. The shell hands over the frame, the page
    /// draws from its own state, and the shell gets back an optional action.
    ///
    /// The state is swapped into the shell for the duration so the existing
    /// `impl GuiApp` body sees `self.pages.backup` without a second borrow;
    /// it is swapped back before returning, so the page ends up owning the
    /// state again.
    pub(crate) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut GuiApp,
    ) -> Option<Action> {
        std::mem::swap(&mut app.pages.backup, self);
        app.backup_tab(ui);
        std::mem::swap(&mut app.pages.backup, self);
        None
    }
}

/// Layout proofs for the Backup page: two cards, a painted placeholder in the
/// empty restore field and the empty-state CTA when the session is demo.
#[cfg(test)]
mod layout_tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct PaintedRect {
        rect: Rect,
        fill: Color32,
        stroke: Color32,
        stroke_width: f32,
        radius: u8,
    }

    fn collect(
        shape: &egui::Shape,
        texts: &mut Vec<(String, Rect)>,
        rects: &mut Vec<PaintedRect>,
    ) {
        match shape {
            egui::Shape::Text(text) => texts.push((
                text.galley.text().to_string(),
                Rect::from_min_size(text.pos, text.galley.size()),
            )),
            egui::Shape::Rect(rect) => rects.push(PaintedRect {
                rect: rect.rect,
                fill: rect.fill,
                stroke: rect.stroke.color,
                stroke_width: rect.stroke.width,
                radius: rect.corner_radius.nw,
            }),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, texts, rects);
                }
            }
            _ => {}
        }
    }

    fn paint(
        app: &mut GuiApp,
        width: f32,
        mut build: impl FnMut(&mut GuiApp, &mut egui::Ui),
    ) -> (Vec<(String, Rect)>, Vec<PaintedRect>) {
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut texts = Vec::new();
        let mut rects = Vec::new();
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
                .show(&ctx, |ui| build(app, ui));
            let output = ctx.end_pass();
            texts.clear();
            rects.clear();
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut texts, &mut rects);
            }
        }
        (texts, rects)
    }

    #[test]
    fn the_page_has_cards_a_placeholder_and_the_demo_empty_state_cta() {
        let mut app = GuiApp::for_test();
        app.debug = false;
        assert!(app.is_demo(), "o teste monta o estado vazio de demo");
        let content_width = 1136.0;
        let (texts, rects) = paint(&mut app, content_width, |app, ui| app.backup_tab(ui));
        let p = app.theme.palette;

        // --- both sections are cards now (white fill, 12 px radius, border).
        let cards = rects
            .iter()
            .filter(|r| {
                r.fill == p.surface
                    && r.stroke_width > 0.0
                    && r.stroke == p.border
                    && r.radius >= 8
                    && r.rect.width() > content_width * 0.5
            })
            .count();
        assert!(cards >= 2, "esperava os cards Backup e Restaurar, achei {cards}");

        // --- the restore field paints its placeholder while empty.
        assert!(
            app.pages.backup.restore_path.trim().is_empty(),
            "o teste começa com o campo de restaurar vazio"
        );
        assert!(
            texts.iter().any(|(text, _)| {
                text.starts_with("ex.:") && text.ends_with("caminho do .json ou .epbak")
            }),
            "o placeholder do campo de restaurar não foi pintado"
        );

        // --- o atalho do topo (qualquer estado) continua, além do CTA do vazio.
        let card_top = rects
            .iter()
            .filter(|r| {
                r.fill == p.surface
                    && r.stroke_width > 0.0
                    && r.stroke == p.border
                    && r.radius >= 8
                    && r.rect.width() > content_width * 0.5
            })
            .map(|r| r.rect.top())
            .fold(f32::MAX, f32::min);
        let open_local_links: Vec<_> = texts
            .iter()
            .filter(|(text, _)| text == "Abrir Configurações locais")
            .collect();
        assert!(
            open_local_links.len() >= 2,
            "esperava o atalho do topo e o CTA do estado vazio, achei {}",
            open_local_links.len()
        );
        assert!(
            open_local_links
                .iter()
                .any(|(_, rect)| rect.top() < card_top),
            "o atalho do topo sumiu: nada acima do card em y={card_top:.1}"
        );

        // --- the demo empty state keeps the disabled action and adds a CTA.
        assert!(texts.iter().any(|(text, _)| text == "Fazer backup"));
        assert!(
            texts
                .iter()
                .any(|(text, _)| text == "Abrir Configurações locais"),
            "o CTA do estado vazio não foi pintado"
        );
    }
}
