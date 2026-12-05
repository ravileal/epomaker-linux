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
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("arquivo:");
            ui.add(
                egui::TextEdit::singleline(&mut self.pages.backup.backup_path)
                    .desired_width(ui.available_width() - 90.0),
            );
        });
        ui.horizontal(|ui| {
            let can = self.selection.is_some() && !self.is_demo() && self.job.is_none();
            if ui
                .add_enabled(can, egui::Button::new("Fazer backup"))
                .on_hover_text(
                    "Salvar configuração: lê as regiões e grava o arquivo de backup no disco.",
                )
                .clicked()
            {
                self.start_backup();
            }
            if self.is_demo() && debug {
                ui.label(
                    RichText::new("modo captura real: sem HID para ler")
                        .small()
                        .color(p.warn),
                );
            }
        });

        if let Some(backup) = &self.pages.backup.backup {
            ui.add_space(8.0);
            ui.label(RichText::new(format!("gravado em {}", backup.path.display())).monospace());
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
                            RichText::new(line.status())
                                .small()
                                .color(if line.supported { p.text_muted } else { p.warn }),
                        );
                        ui.end_row();
                    }
                });
        }

        ui.add_space(12.0);
        ui.separator();
        ui.heading("Restaurar");
        ui.horizontal(|ui| {
            ui.label("arquivo:");
            ui.add(
                egui::TextEdit::singleline(&mut self.pages.backup.restore_path)
                    .desired_width(ui.available_width() - 90.0),
            );
        });
        if ui
            .add_enabled(
                !self.pages.backup.restore_path.trim().is_empty() && self.job.is_none(),
                egui::Button::new("Ler plano"),
            )
            .clicked()
        {
            self.start_preview();
        }
        if let Some(preview) = &self.pages.backup.preview {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("arquivo: {}", preview.path.display())).monospace());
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
                            RichText::new(line.status())
                                .small()
                                .color(if line.supported { p.text_muted } else { p.warn }),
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
            if ui
                .add_enabled(
                    self.advanced && writable > 0 && !self.is_demo() && self.job.is_none(),
                    egui::Button::new(format!("Restaurar {writable} região(ões)…")),
                )
                .on_hover_text(
                    "Restaurar a placa: reescreve as regiões gravadas no arquivo e relê cada \
                     uma para conferir.",
                )
                .clicked()
            {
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
            ui.heading("Resultado do restore");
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
