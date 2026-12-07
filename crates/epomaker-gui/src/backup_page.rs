//! The Backup screen: capture, preview and restore by region.

#[allow(unused_imports)]
use rust_i18n::t;

use crate::prelude::*;

/// The restore warning never disappears: the switch changes what the operator
/// can do, never whether the path is unverified.
pub(crate) fn restore_warning_text(advanced: bool) -> String {
    if advanced {
        t!("backup.warning.advanced").into_owned()
    } else {
        t!("backup.warning.clean").into_owned()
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
                    t!("backup.refused.demo_debug").into_owned()
                } else {
                    t!("backup.refused.demo_clean").into_owned()
                },
            ));
            return;
        }
        let Some(family_key) = board.family_key.and_then(royuan_family) else {
            self.publish(crate::notice::Notice::refused(
                crate::notice::Domain::Backup,
                crate::notice::NoticeCode::Unsupported,
                t!("backup.refused.no_backend_board").into_owned(),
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
        if let Err(error) = self.start(t!("backup.status.capturing").into_owned(), rx) {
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
        if let Err(error) = self.start(t!("backup.status.reading_file").into_owned(), rx) {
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
                t!("backup.refused.no_backend").into_owned(),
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
        if let Err(error) = self.start(t!("backup.status.restoring").into_owned(), rx) {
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
                t!("backup.intro_debug").into_owned()
            } else {
                t!("backup.intro_clean").into_owned()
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
                RichText::new(t!("backup.local_note").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
            if ui.small_button(t!("backup.open_local_button").into_owned()).clicked() {
                open_local = true;
            }
        });
        ui.add_space(theme.spacing.md);

        // O motivo fica ao lado do botão desabilitado, não só no tooltip: um
        // botão cinza sem explicação é a divergência que o original não tem.
        let backup_block = if demo {
            Some(t!("backup.block.demo").into_owned())
        } else if self.selection.is_none() {
            Some(t!("common.no_board_selected").into_owned())
        } else if self.job.is_some() {
            Some(t!("magnetic.gate.busy").into_owned())
        } else {
            None
        };

        widgets::card(
            ui,
            &theme,
            &t!("backup.card.title").into_owned(),
            Some(&t!("backup.card.subtitle").into_owned()),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!("backup.file_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.backup.backup_path)
                            .hint_text(
                                egui::RichText::new(t!("backup.file_hint").into_owned())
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
                        .add_enabled(can, egui::Button::new(t!("backup.make_button").into_owned()))
                        .on_hover_text(t!("backup.make_hover").into_owned())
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
                            RichText::new(t!("backup.empty_state").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(theme.spacing.sm);
                    if ui.button(t!("backup.open_local_button").into_owned()).clicked() {
                        open_local = true;
                    }
                }

                if let Some(backup) = &self.pages.backup.backup {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            t!(
                                "backup.written_line",
                                path = backup.path.display().to_string()
                            )
                            .into_owned(),
                        )
                        .monospace(),
                    );
                    ui.label(
                        RichText::new(
                            t!(
                                "backup.summary_line",
                                family = backup.family.clone(),
                                supported = backup.supported,
                                total = backup.total()
                            )
                            .into_owned(),
                        )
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
            &t!("backup.restore_card.title").into_owned(),
            Some(&t!("backup.restore_card.subtitle").into_owned()),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!("backup.file_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.backup.restore_path)
                            .hint_text(
                                egui::RichText::new(t!("backup.file_hint").into_owned())
                                    .italics()
                                    .color(p.text_faint),
                            )
                            .desired_width((ui.available_width() - 90.0).max(120.0)),
                    );
                });
                ui.add_space(theme.spacing.sm);
                let preview_block = if self.pages.backup.restore_path.trim().is_empty() {
                    Some(t!("backup.preview_block.no_path").into_owned())
                } else if self.job.is_some() {
                    Some(t!("magnetic.gate.busy").into_owned())
                } else {
                    None
                };
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            preview_block.is_none(),
                            egui::Button::new(t!("backup.read_plan_button").into_owned()),
                        )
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
                        RichText::new(
                            t!(
                                "backup.preview_file_line",
                                path = preview.path.display().to_string()
                            )
                            .into_owned(),
                        )
                        .monospace(),
                    );
                    ui.label(
                        RichText::new(
                            t!(
                                "backup.preview_line",
                                family = preview.family.clone(),
                                model = preview.model.clone(),
                                regions = preview.regions.len()
                            )
                            .into_owned(),
                        )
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
                            RichText::new(
                                t!(
                                    "backup.first_frame_line",
                                    pages = preview.keymap_pages
                                )
                                .into_owned(),
                            )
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
                        Some(t!("backup.restore_block.advanced").into_owned())
                    } else if writable == 0 {
                        Some(t!("backup.restore_block.no_writable").into_owned())
                    } else if self.is_demo() {
                        Some(t!("backup.restore_block.demo").into_owned())
                    } else if self.job.is_some() {
                        Some(t!("magnetic.gate.busy").into_owned())
                    } else {
                        None
                    };
                    let clicked = ui
                        .add_enabled(
                            restore_block.is_none(),
                            egui::Button::new(
                                t!("backup.restore_button", count = writable).into_owned(),
                            ),
                        )
                        .on_hover_text(t!("backup.restore_hover").into_owned())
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
                    ui.label(widgets::strong_body(
                        &theme,
                        &t!("backup.restore_result_heading").into_owned(),
                    ));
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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
