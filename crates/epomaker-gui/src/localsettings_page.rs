//! Configurações locais: the containers on this machine, and only them.
//!
//! The page is the disk-side counterpart of Backup: it lists the `.json` region
//! backups and the sealed `.epbak` containers under the user's directory,
//! verifies the selected file, exports a copy with `create_new` (never
//! overwriting without an explicit checkbox) and imports a region backup into
//! the board through the same confirmation and the same gates as the Backup
//! page. Dry-run is the default, and the import button does not exist for the
//! sealed container: the GUI's restore engine speaks the region schema, and
//! pretending otherwise would be a new write path.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::localstore::{self, BackupFormat, LocalFile};
use crate::session;
use std::path::Path;

pub(crate) struct LocalSettingsPage {
    /// Directory being listed; defaults to the same one Backup writes into.
    pub(crate) dir: String,
    pub(crate) files: Vec<LocalFile>,
    pub(crate) selected: Option<PathBuf>,
    pub(crate) export_path: String,
    pub(crate) overwrite: bool,
    /// Verification line for the selected file.
    pub(crate) detail: Option<String>,
    pub(crate) detail_ok: bool,
    pub(crate) error: Option<String>,
    pub(crate) preview: Option<RestorePreview>,
    pub(crate) last: Option<(bool, String)>,
    /// Named local schemas (name, description, draft), auto-saved.
    pub(crate) schemas: crate::localschemas::SchemaStore,
    pub(crate) schema_selected: Option<u32>,
    pub(crate) schema_name: String,
    pub(crate) schema_description: String,
    pub(crate) schema_status: Option<(bool, String)>,
    /// The schema the "salvar esquema completo" button is armed for: the first
    /// click arms, the second writes. `None` = nothing armed.
    pub(crate) global_arm: Option<u32>,
    /// The schema file has been read once (a missing file is an empty library).
    pub(crate) schemas_loaded: bool,
    /// Chegou pelo menu "Mais" → "Salvar esquema completo": a página mostra o
    /// atalho no topo e aponta o cartão certo. Consumido no primeiro quadro.
    pub(crate) focus_global_save: bool,
    /// Exclusão pendente: o "remover" arma e o gesto só acontece na
    /// confirmação, como todo "apagar" desta janela.
    pub(crate) schema_remove_armed: Option<u32>,
    /// `保存方式`: automático grava a cada mudança; manual espera o botão.
    pub(crate) save_method: crate::local_save::SaveMethod,
    /// `立即应用到键盘`: o modo imediato só envia com dry-run/avançado/job livres.
    pub(crate) apply_mode: crate::local_save::ApplyMode,
    /// Avisos de sucesso/falha do esquema (TTL de 4 s, sem duplicar).
    pub(crate) toasts: crate::local_save::Toasts,
    /// Troca de esquema presa no aviso "sincronizar ou cancelar".
    pub(crate) unsaved_switch: Option<u32>,
}

impl Default for LocalSettingsPage {
    fn default() -> Self {
        Self {
            dir: session::backup_dir().display().to_string(),
            files: Vec::new(),
            selected: None,
            export_path: String::new(),
            overwrite: false,
            detail: None,
            detail_ok: false,
            error: None,
            preview: None,
            last: None,
            schemas: crate::localschemas::SchemaStore::empty(
                crate::localschemas::SchemaStore::default_path(),
            ),
            schema_selected: None,
            schema_name: String::new(),
            schema_description: String::new(),
            schema_status: None,
            global_arm: None,
            schemas_loaded: false,
            focus_global_save: false,
            schema_remove_armed: None,
            save_method: crate::local_save::SaveMethod::default(),
            apply_mode: crate::local_save::ApplyMode::default(),
            toasts: crate::local_save::Toasts::default(),
            unsaved_switch: None,
        }
    }
}

/// O gesto de apagar só acontece para o esquema armado.
///
/// "remover" arma um id; qualquer clique que não seja o "Confirmar exclusão"
/// daquele mesmo esquema não apaga nada. Puro, para o teste fixar a regra que a
/// UI desenha.
pub(crate) fn delete_confirmed(armed: Option<u32>, id: u32) -> bool {
    armed == Some(id)
}

/// One cell of the local-file list pinned to `width`: the zebra stripe then
/// reaches the card's inner edge even when the row's text is short.
fn table_cell(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let width = width.max(1.0);
    ui.vertical(|ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        add(ui);
    });
}

impl LocalSettingsPage {
    /// The page's one entry point, same swap as the other page modules: the
    /// existing `impl GuiApp` body sees `self.pages.localsettings`, and the
    /// state goes back to the page before returning.
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, app: &mut GuiApp) -> Option<Action> {
        std::mem::swap(&mut app.pages.localsettings, self);
        app.localsettings_tab(ui);
        std::mem::swap(&mut app.pages.localsettings, self);
        None
    }

    pub(crate) fn selected_file(&self) -> Option<&LocalFile> {
        let selected = self.selected.as_ref()?;
        self.files.iter().find(|file| &file.path == selected)
    }

    /// Re-read the directory, keeping the selection when the file is still
    /// there.
    pub(crate) fn refresh(&mut self) {
        match localstore::list_dir(Path::new(&self.dir)) {
            Ok(files) => {
                self.error = None;
                self.files = files;
                let still_there = self
                    .selected
                    .as_ref()
                    .map(|path| self.files.iter().any(|file| &file.path == path))
                    .unwrap_or(false);
                if !still_there {
                    self.selected = self.files.first().map(|file| file.path.clone());
                    self.export_path = self
                        .selected
                        .as_ref()
                        .map(|path| {
                            localstore::export_destination(Path::new(&self.dir), path)
                                .display()
                                .to_string()
                        })
                        .unwrap_or_default();
                }
                self.inspect();
            }
            Err(error) => {
                self.files.clear();
                self.selected = None;
                self.detail = None;
                self.error = Some(error);
            }
        }
    }

    /// Select one file and derive the export name next to it.
    pub(crate) fn select(&mut self, path: PathBuf) {
        self.export_path = localstore::export_destination(Path::new(&self.dir), &path)
            .display()
            .to_string();
        self.selected = Some(path);
        self.preview = None;
        self.inspect();
    }

    /// Verify the selected container with its own reader: the region schema for
    /// the JSON, the hash for the sealed text.
    pub(crate) fn inspect(&mut self) {
        self.preview = None;
        let Some(file) = self.selected_file().cloned() else {
            self.detail = None;
            self.detail_ok = false;
            return;
        };
        match file.format {
            BackupFormat::Region => match epomaker_ops::RegionBackup::load(&file.path) {
                Ok(backup) => {
                    let supported = backup
                        .regions
                        .iter()
                        .filter(|region| region.status.is_supported())
                        .count();
                    self.detail = Some(if crate::debug::enabled() {
                        format!(
                            "schema {} · {} · {}:{:04x} {} · {} região(ões), {} suportada(s)",
                            backup.schema,
                            backup.family.label(),
                            backup.identity.vendor_id,
                            backup.identity.product_id,
                            backup.identity.model,
                            backup.regions.len(),
                            supported
                        )
                    } else {
                        format!(
                            "{} · {} de {} região(ões) suportada(s)",
                            backup.identity.model,
                            supported,
                            backup.regions.len()
                        )
                    });
                    self.detail_ok = true;
                }
                Err(error) => {
                    self.detail = Some(format!("o arquivo não carrega: {error}"));
                    self.detail_ok = false;
                }
            },
            BackupFormat::Sealed => match std::fs::read_to_string(&file.path)
                .map_err(|error| error.to_string())
                .and_then(|text| epomaker_backup::decode(&text).map_err(|error| error.to_string()))
            {
                Ok(backup) => {
                    let readable: Vec<String> = backup
                        .macros
                        .iter()
                        .filter_map(|slot| crate::macro_read::read_slot(slot).ok())
                        .filter(|mac| !mac.is_empty())
                        .map(|mac| mac.line())
                        .collect();
                    self.detail = Some(format!(
                        "schema {} · {} · {} perfil(is), {} macro(s) · hash do arquivo e das \
                         seções conferem{}",
                        backup.schema_version,
                        backup.device.variant.as_str(),
                        backup.profiles.len(),
                        backup.macros.len(),
                        if readable.is_empty() {
                            String::new()
                        } else {
                            format!("\n{}", readable.join("\n"))
                        }
                    ));
                    self.detail_ok = true;
                }
                Err(error) => {
                    self.detail = Some(format!("o container não abre: {error}"));
                    self.detail_ok = false;
                }
            },
            BackupFormat::Unknown => {
                self.detail = Some(
                    "formato não reconhecido: não é o JSON por região nem o .epbak selado"
                        .to_string(),
                );
                self.detail_ok = false;
            }
        }
    }

    fn note(&mut self, ok: bool, text: impl Into<String>) {
        self.last = Some((ok, text.into()));
    }

    /// Export the selected file as a create-only copy.
    pub(crate) fn export_selected(&mut self) {
        let Some(source) = self.selected.clone() else {
            self.note(false, "nenhum arquivo selecionado; nada foi gravado");
            return;
        };
        let target = PathBuf::from(self.export_path.trim());
        if target.as_os_str().is_empty() {
            self.note(false, "informe o caminho de destino; nada foi gravado");
            return;
        }
        match localstore::export_copy(&source, &target, self.overwrite) {
            Ok(report) => {
                self.note(
                    true,
                    format!(
                        "exportado para {} ({} bytes, cópia nova)",
                        report.path.display(),
                        report.bytes
                    ),
                );
                self.refresh();
            }
            Err(error) => self.note(false, error),
        }
    }

    /// Read the schema library once.
    pub(crate) fn ensure_schemas_loaded(&mut self) {
        if self.schemas_loaded {
            return;
        }
        self.schemas_loaded = true;
        let path = self.schemas.path.clone();
        match crate::localschemas::SchemaStore::load(path) {
            Ok(store) => {
                self.schemas = store;
                if self.schema_selected.is_none() {
                    if let Some(first) = self.schemas.schemas.first() {
                        self.select_schema(first.id);
                    }
                }
            }
            Err(error) => self.schema_status = Some((false, error)),
        }
    }

    /// Select a schema and copy its name/description into the edit buffers.
    ///
    /// With a dirty library the switch is held behind the vendor's prompt
    /// ("o esquema atual tem mudanças não salvas: sincronize ou cancele");
    /// [`Self::resolve_unsaved_switch`] applies the answer.
    pub(crate) fn select_schema(&mut self, id: u32) {
        if self.schemas.is_dirty()
            && self.save_method == crate::local_save::SaveMethod::Manual
            && self.schema_selected != Some(id)
        {
            self.unsaved_switch = Some(id);
            return;
        }
        self.select_schema_now(id);
    }

    fn select_schema_now(&mut self, id: u32) {
        self.schema_selected = Some(id);
        if let Some(schema) = self.schemas.schema(id) {
            self.schema_name = schema.name.clone();
            self.schema_description = schema.description.clone();
        }
    }

    /// Save and report; a failure is shown, never swallowed.
    ///
    /// In manual mode this is a no-op: the change stays in memory until
    /// [`Self::save_schemas_now`], exactly like the vendor's 保存方式 switch.
    pub(crate) fn autosave_schemas(&mut self) -> bool {
        if !self.save_method.autosaves() {
            return true;
        }
        self.save_schemas_now()
    }

    /// Write the library now — used by the explicit save and by auto mode.
    pub(crate) fn save_schemas_now(&mut self) -> bool {
        let now = crate::rawinput::wall_clock_ms();
        match self.schemas.save() {
            Ok(()) => {
                // "Saved successfully. You can view it in local configurations",
                // no vocabulário de uma linha da barra.
                let line = crate::local_save::saved_line("biblioteca");
                self.schema_status = Some(
                    crate::notice::Notice::saved(
                        crate::notice::Domain::Settings,
                        1,
                        "esquema",
                        "veja em Configurações locais",
                    )
                    .line(),
                );
                self.toasts.push(true, line, now);
                true
            }
            Err(error) => {
                // "save scheme failed" com o motivo do arquivo e o código.
                self.schema_status = Some(
                    crate::notice::Notice::file_failed(
                        crate::notice::Domain::Settings,
                        error.clone(),
                    )
                    .line(),
                );
                self.toasts.push(false, crate::local_save::save_failed_line(&error), now);
                false
            }
        }
    }

    /// Apply the answer to the unsaved-scheme prompt. `Sync` writes the
    /// library and then switches; `Cancel` keeps the dirty draft where it is.
    pub(crate) fn resolve_unsaved_switch(
        &mut self,
        choice: Option<crate::local_save::UnsavedChoice>,
    ) -> crate::local_save::UnsavedResult {
        let target = self.unsaved_switch;
        let result = crate::local_save::resolve_unsaved(
            self.schemas.is_dirty()
                && self.save_method == crate::local_save::SaveMethod::Manual,
            choice,
        );
        match result {
            crate::local_save::UnsavedResult::Synced => {
                if !self.save_schemas_now() {
                    return crate::local_save::UnsavedResult::Canceled;
                }
                if let Some(id) = target {
                    self.select_schema_now(id);
                }
                self.unsaved_switch = None;
            }
            crate::local_save::UnsavedResult::Canceled => {
                self.unsaved_switch = None;
            }
            crate::local_save::UnsavedResult::Clean => {
                if let Some(id) = target {
                    self.select_schema_now(id);
                }
                self.unsaved_switch = None;
            }
        }
        result
    }

    /// The named-schema library card: create, select, rename (≤ 20), describe
    /// and edit the draft; every change auto-saves.
    ///
    /// Returns `Some((name, draft))` when the operator pressed the one button
    /// that asks for the schema to be written to the board; the page then opens
    /// the same SettingBatch confirmation every other settings write uses.
    pub(crate) fn schemas_card(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
    ) -> Option<(String, crate::localschemas::SchemaDraft)> {
        self.ensure_schemas_loaded();
        let p = theme.palette;
        let mut create = false;
        let mut pick: Option<u32> = None;
        let mut arm_remove: Option<u32> = None;
        let mut cancel_remove = false;
        let mut remove: Option<u32> = None;
        let mut toggle_save_method = false;
        let mut toggle_apply_mode = false;
        let mut save_now = false;
        let mut unsaved_sync = false;
        let mut unsaved_cancel = false;
        widgets::card(
            ui,
            theme,
            "Esquemas nomeados",
            Some("Rename e nome até 20 caracteres · nome + descrição + rascunho · auto-save"),
            |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Novo esquema").clicked() {
                        create = true;
                    }
                    ui.label(
                        RichText::new(format!(
                            "{} esquema(s) · {}",
                            self.schemas.schemas.len(),
                            self.schemas.path.display()
                        ))
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("método de salvamento:")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    if ui
                        .button(RichText::new(self.save_method.label_pt()).small())
                        .on_hover_text(
                            "Salvamento automático: ligado grava a cada mudança; desligado \
                             espera o botão \"Salvar agora\"",
                        )
                        .clicked()
                    {
                        toggle_save_method = true;
                    }
                    if ui
                        .button(RichText::new(self.apply_mode.label_pt()).small())
                        .on_hover_text(
                            "Aplicação imediata: o modo imediato envia o plano validado sem o \
                             clique extra — nunca com dry-run, avançado desligado ou job em \
                             andamento",
                        )
                        .clicked()
                    {
                        toggle_apply_mode = true;
                    }
                    if !self.save_method.autosaves() && self.schemas.is_dirty() {
                        widgets::pill(ui, theme, "mudanças pendentes", PillTone::Warn);
                        if ui.small_button("Salvar agora").clicked() {
                            save_now = true;
                        }
                    }
                });
                if self.unsaved_switch.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        widgets::pill(ui, theme, "não salvo", PillTone::Warn);
                        ui.label(
                            RichText::new(crate::local_save::UNSAVED_PROMPT)
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                        if ui.small_button("Sincronizar").clicked() {
                            unsaved_sync = true;
                        }
                        if ui.small_button("Cancelar").clicked() {
                            unsaved_cancel = true;
                        }
                    });
                }
                let now_ms = crate::rawinput::wall_clock_ms();
                self.toasts.expire(now_ms);
                for toast in self.toasts.items() {
                    ui.label(
                        RichText::new(&toast.text)
                            .size(theme.type_scale.micro)
                            .color(if toast.ok { p.info } else { p.danger }),
                    );
                }
                ui.add_space(theme.spacing.xs);
                if self.schemas.schemas.is_empty() {
                    ui.label(
                        RichText::new(
                            "Nenhum esquema ainda. \"Novo esquema\" cria um com nome provisório; \
                             renomeie até 20 caracteres e o rascunho é salvo sozinho.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    return;
                }
                for schema in &self.schemas.schemas {
                    let selected = self.schema_selected == Some(schema.id);
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(selected, RichText::new(&schema.name).strong())
                            .clicked()
                        {
                            pick = Some(schema.id);
                        }
                        if !schema.description.is_empty() {
                            ui.label(
                                RichText::new(&schema.description)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            );
                        }
                        if delete_confirmed(self.schema_remove_armed, schema.id) {
                            ui.label(
                                RichText::new("apagar este esquema? não há desfazer")
                                    .size(theme.type_scale.micro)
                                    .color(p.danger),
                            );
                            if ui.small_button("Confirmar exclusão").clicked() {
                                remove = Some(schema.id);
                            }
                            if ui.small_button("Cancelar").clicked() {
                                cancel_remove = true;
                            }
                        } else if ui.small_button("remover").clicked() {
                            arm_remove = Some(schema.id);
                        }
                    });
                }
            },
        );
        if toggle_save_method {
            self.save_method = self.save_method.toggled();
        }
        if toggle_apply_mode {
            self.apply_mode = self.apply_mode.toggled();
        }
        if save_now {
            self.save_schemas_now();
        }
        if unsaved_sync {
            self.resolve_unsaved_switch(Some(crate::local_save::UnsavedChoice::Sync));
        }
        if unsaved_cancel {
            self.resolve_unsaved_switch(Some(crate::local_save::UnsavedChoice::Cancel));
        }
        if create {
            let base = format!("Esquema {}", self.schemas.schemas.len() + 1);
            let existing: Vec<String> = self
                .schemas
                .schemas
                .iter()
                .map(|schema| schema.name.clone())
                .collect();
            let name = crate::local_save::unique_name(&base, &existing);
            match self.schemas.create(&name) {
                Ok(id) => {
                    self.select_schema(id);
                    self.autosave_schemas();
                }
                Err(error) => self.schema_status = Some((false, error)),
            }
        }
        if let Some(id) = pick {
            self.select_schema(id);
        }
        if let Some(id) = arm_remove {
            self.schema_remove_armed = Some(id);
        }
        if cancel_remove {
            self.schema_remove_armed = None;
            self.schema_status = Some((true, "exclusão cancelada: nada foi apagado".to_string()));
        }
        if let Some(id) = remove {
            self.schema_remove_armed = None;
            let was_selected = self.schema_selected == Some(id);
            let name = self
                .schemas
                .schema(id)
                .map(|schema| schema.name.clone())
                .unwrap_or_else(|| format!("esquema {id}"));
            if self.schemas.remove(id) {
                self.autosave_schemas();
                if was_selected {
                    self.schema_selected = None;
                    self.schema_name.clear();
                    self.schema_description.clear();
                    if let Some(first) = self.schemas.schemas.first() {
                        self.select_schema(first.id);
                    }
                }
                // "Delete Success" do fornecedor, no vocabulário da barra.
                let (ok, text) = crate::notice::Notice::deleted(
                    crate::notice::Domain::Settings,
                    1,
                    "esquema",
                    format!("\"{name}\" saiu da biblioteca local {}", self.schemas.path.display()),
                )
                .line();
                self.schema_status = Some((ok, text));
            } else {
                let (ok, text) = crate::notice::Notice::file_failed(
                    crate::notice::Domain::Settings,
                    format!("não foi possível apagar \"{name}\" da biblioteca local"),
                )
                .line();
                self.schema_status = Some((ok, text));
            }
        }

        let Some(id) = self.schema_selected else {
            return None;
        };
        let Some(schema) = self.schemas.schema(id).cloned() else {
            self.schema_selected = None;
            return None;
        };
        ui.add_space(theme.spacing.md);
        let mut name_buf = std::mem::take(&mut self.schema_name);
        let mut description_buf = std::mem::take(&mut self.schema_description);
        let mut draft = schema.draft.clone();
        let mut changed = false;
        widgets::card(
            ui,
            theme,
            &format!("Editar \"{}\"", schema.name),
            Some("o nome é gravado ao sair do campo; o rascunho, a cada mudança"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("nome")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut name_buf)
                            .desired_width(220.0)
                            .char_limit(crate::localschemas::NAME_LIMIT),
                    );
                    if response.changed() {
                        changed = true;
                    }
                    let length = name_buf.chars().count();
                    ui.label(
                        RichText::new(format!(
                            "{length}/{}",
                            crate::localschemas::NAME_LIMIT
                        ))
                        .monospace()
                        .size(theme.type_scale.micro)
                        .color(if length >= crate::localschemas::NAME_LIMIT {
                            p.warn
                        } else {
                            p.text_faint
                        }),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("descrição")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut description_buf)
                                .desired_width(ui.available_width() - 8.0)
                                .hint_text("para que serve este esquema"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
                ui.add_space(theme.spacing.xs);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("perfil")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let mut shown = i32::from(draft.profile) + 1;
                    if ui
                        .add(egui::DragValue::new(&mut shown).range(1..=8).prefix("perfil "))
                        .changed()
                    {
                        draft.profile = (shown - 1).clamp(0, 7) as u8;
                        changed = true;
                    }
                    ui.label(
                        RichText::new("debounce")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut draft.debounce)
                                .range(1..=255)
                                .suffix(" ms"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .checkbox(&mut draft.auto_os, "auto-OS")
                        .changed()
                    {
                        changed = true;
                    }
                    let mut rate_index = draft.report_rate.unwrap_or(3);
                    let label = royuan_codec::read::ReportRate::from_index(rate_index)
                        .map(|rate| format!("{} Hz", rate.hz()))
                        .unwrap_or_else(|| "—".to_string());
                    egui::ComboBox::from_id_salt("schema-rate")
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            for index in 0u8..=6 {
                                if let Some(rate) = royuan_codec::read::ReportRate::from_index(index)
                                {
                                    if ui
                                        .selectable_value(
                                            &mut rate_index,
                                            index,
                                            format!("{} Hz", rate.hz()),
                                        )
                                        .clicked()
                                    {
                                        draft.report_rate = Some(index);
                                        changed = true;
                                    }
                                }
                            }
                        });
                });
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(
                        "O rascunho é local: nada aqui é enviado à placa. O limite de 20 \
                         caracteres vale no campo e na gravação.",
                    )
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
            },
        );
        self.schema_name = name_buf;
        self.schema_description = description_buf;
        if changed {
            if self.schemas.schema(id).map(|schema| schema.name.as_str())
                != Some(self.schema_name.trim())
            {
                // Colisão de nome ganha sufixo " (2)" dentro dos 20 caracteres,
                // em vez de recusar a renomeação ou duplicar o nome.
                let existing: Vec<String> = self
                    .schemas
                    .schemas
                    .iter()
                    .filter(|schema| schema.id != id)
                    .map(|schema| schema.name.clone())
                    .collect();
                let unique = crate::local_save::unique_name(&self.schema_name, &existing);
                match self.schemas.rename(id, &unique) {
                    Ok(()) => self.schema_name = unique,
                    Err(error) => self.schema_status = Some((false, error)),
                }
            }
            if let Err(error) = self
                .schemas
                .set_description(id, self.schema_description.trim())
            {
                self.schema_status = Some((false, error));
            }
            if let Err(error) = self.schemas.set_draft(id, draft) {
                self.schema_status = Some((false, error));
            }
            self.autosave_schemas();
        }
        if let Some((ok, text)) = &self.schema_status {
            ui.add_space(theme.spacing.xs);
            ui.label(
                RichText::new(text)
                    .size(theme.type_scale.micro)
                    .color(if *ok { p.text_muted } else { p.danger }),
            );
        }
        // O botão único: o esquema nomeado inteiro na placa, por um
        // SettingBatch com o mesmo diálogo de qualquer escrita de ajuste.
        let mut write = false;
        ui.add_space(theme.spacing.sm);
        ui.horizontal(|ui| {
            if ui
                .button("Gravar este esquema na placa…")
                .on_hover_text(
                    "monta um plano por campo que o esquema muda, relê o antes e abre a \
                     confirmação única; nada sai antes do diálogo",
                )
                .clicked()
            {
                write = true;
            }
            if crate::debug::enabled() {
                ui.label(
                    RichText::new("um frame por campo, na ordem do esquema")
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                );
            }
        });
        if write {
            return self
                .schemas
                .schema(id)
                .map(|schema| (schema.name.clone(), schema.draft.clone()));
        }
        None
    }

    /// One line with the six areas the complete save stores, so the operator
    /// sees exactly what leaves the per-area cards behind.
    pub(crate) fn schema_draft_line(&self, draft: &crate::localschemas::SchemaDraft) -> String {
        format!(
            "perfil {} · debounce {} ms · sleep BT {}/2.4G {}/repouso BT {}/repouso 2.4G {} min · \
             auto-OS {} · KB option {:?} · report rate {}",
            draft.profile + 1,
            draft.debounce,
            draft.sleep.time_bt,
            draft.sleep.time_24,
            draft.sleep.deep_bt,
            draft.sleep.deep_24,
            if draft.auto_os { "ligado" } else { "desligado" },
            draft.kboption.system,
            draft
                .report_rate
                .map(|index| index.to_string())
                .unwrap_or_else(|| "—".to_string()),
        )
    }

    /// The one button that saves the **complete** schema — all six areas the
    /// model reads and writes — into the same [`SchemaStore`].
    ///
    /// It takes two gestures: the first arms, the second writes. A schema that
    /// already holds another draft says so before arming, so nothing is
    /// overwritten without the explicit second click. Returns `true` when the
    /// file was actually rewritten.
    pub(crate) fn global_save_card(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        draft: Option<&crate::localschemas::SchemaDraft>,
        read_ready: bool,
    ) -> bool {
        let p = theme.palette;
        self.ensure_schemas_loaded();
        let mut wrote = false;
        widgets::card(
            ui,
            theme,
            "Salvar esquema completo",
            Some("as seis áreas do modelo no mesmo SchemaStore · confirmação em dois gestos"),
            |ui| {
                let Some(draft) = draft else {
                    ui.label(
                        RichText::new(
                            "sem rascunho de ajustes: abra a aba Ajustes e leia os campos antes \
                             de salvar o esquema completo",
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    return;
                };
                if !read_ready {
                    ui.label(
                        RichText::new(
                            "nada lido da placa: o esquema completo só grava valores que vieram \
                             de uma leitura; use \"Ler ajustes\" antes",
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    return;
                }
                let Some(id) = self.schema_selected else {
                    ui.label(
                        RichText::new(
                            "crie ou selecione um esquema nomeado acima: o esquema completo é \
                             gravado no mesmo arquivo da biblioteca",
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    return;
                };
                let Some(schema_name) = self.schemas.schema(id).map(|schema| schema.name.clone())
                else {
                    ui.label(
                        RichText::new("o esquema selecionado não existe mais; selecione outro")
                            .size(theme.type_scale.small)
                            .color(p.warn),
                    );
                    return;
                };
                let others = self.schemas.holds_other_draft(id, draft);
                ui.label(
                    RichText::new(self.schema_draft_line(draft))
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
                if others {
                    ui.label(
                        RichText::new(format!(
                            "\"{schema_name}\" já tem outro rascunho: o segundo gesto o substitui",
                        ))
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                } else {
                    ui.label(
                        RichText::new(format!(
                            "\"{schema_name}\" já tem exatamente este rascunho: o segundo gesto \
                             regrava o arquivo",
                        ))
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                }
                let armed = self.global_arm == Some(id);
                let label = if armed {
                    "Confirmar: gravar o esquema completo (2/2)…".to_string()
                } else if others {
                    "Salvar esquema completo… (1/2, substitui o rascunho atual)".to_string()
                } else {
                    "Salvar esquema completo… (1/2)".to_string()
                };
                if ui
                    .button(label)
                    .on_hover_text(
                        "grava perfil, debounce, sleep, auto-OS, KB option e report rate no \
                         mesmo esquema nomeado; nada é enviado à placa",
                    )
                    .clicked()
                {
                    wrote = self.global_save_step(id, draft);
                }
                if let Some((ok, text)) = &self.schema_status {
                    ui.add_space(theme.spacing.xs);
                    ui.label(
                        RichText::new(text)
                            .size(theme.type_scale.micro)
                            .color(if *ok { p.text_muted } else { p.danger }),
                    );
                }
            },
        );
        wrote
    }

    /// One gesture of the two-step global save: the first call arms the
    /// selected schema and returns `false`; the second writes the complete
    /// draft and returns `true` only when the file changed.
    ///
    /// Extracted from the card so the guard is testable without a Ui: nothing
    /// is written on the arming click.
    pub(crate) fn global_save_step(
        &mut self,
        id: u32,
        draft: &crate::localschemas::SchemaDraft,
    ) -> bool {
        let Some(schema_name) = self.schemas.schema(id).map(|schema| schema.name.clone()) else {
            self.global_arm = None;
            self.schema_status = Some((
                false,
                "o esquema selecionado não existe mais; selecione outro".to_string(),
            ));
            return false;
        };
        if self.global_arm != Some(id) {
            self.global_arm = Some(id);
            self.schema_status = Some((
                true,
                format!(
                    "primeiro gesto: clique de novo para gravar as seis áreas em \"{schema_name}\""
                ),
            ));
            return false;
        }
        self.global_arm = None;
        let pending = self.schemas.schema(id).map(|schema| schema.draft != *draft).unwrap_or(false)
            || self.schemas.is_dirty();
        match self.schemas.set_draft(id, draft.clone()) {
            Ok(()) => match if self.save_method.autosaves() {
                self.schemas.autosave()
            } else if pending {
                self.schemas.save().map(|()| true)
            } else {
                Ok(false)
            } {
                Ok(changed) => {
                    self.schema_status = Some(if changed {
                        (
                            true,
                            format!(
                                "esquema completo gravado em \"{schema_name}\": seis áreas no \
                                 mesmo arquivo"
                            ),
                        )
                    } else {
                        (
                            true,
                            "o esquema já tinha exatamente este rascunho; nada mudou no arquivo"
                                .to_string(),
                        )
                    });
                    changed
                }
                Err(error) => {
                    self.schema_status = Some((false, error));
                    false
                }
            },
            Err(error) => {
                self.schema_status = Some((false, error));
                false
            }
        }
    }
}

impl GuiApp {
    pub(crate) fn localsettings_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let board = self.board();
        let demo = self.is_demo();
        let dry_run = self.dry_run;
        let advanced = self.advanced;
        let job_busy = self.job.is_some();
        let mut do_import = false;
        // O rascunho completo vem dos Ajustes; o botão global só grava o que
        // veio de uma leitura (a fixture de demo conta como fonte declarada).
        self.ensure_settings_view();
        let settings_draft = self
            .pages
            .settings
            .settings_view
            .as_ref()
            .map(|view| view.schema_draft());
        let settings_ready = self
            .pages
            .settings
            .settings_view
            .as_ref()
            .map(|view| view.read_any())
            .unwrap_or(false);
        let schema_write: Option<(String, crate::localschemas::SchemaDraft)>;
        {
        let page = &mut self.pages.localsettings;

        ui.horizontal(|ui| {
            widgets::pill(ui, &theme, "local, sem nuvem", PillTone::Info);
            widgets::pill(ui, &theme, "exportar = cópia nova", PillTone::Muted);
            if dry_run && crate::debug::enabled() {
                widgets::pill(ui, &theme, "dry-run padrão", PillTone::Info);
            }
        });
        // O menu "Mais" manda para cá já sabendo o que o operador quer: uma
        // faixa diz qual cartão olhar e some no quadro seguinte, sem armar
        // nenhum gesto de gravação.
        if std::mem::take(&mut page.focus_global_save) {
            ui.add_space(theme.spacing.sm);
            ui.horizontal(|ui| {
                widgets::pill(ui, &theme, "vindo do menu Mais", PillTone::Info);
                ui.label(
                    RichText::new(
                        "o cartão \"Salvar esquema completo\" está abaixo: ele grava as seis \
                         áreas num esquema nomeado, em dois gestos",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
            });
        }
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(
                "Os containers deste computador: o JSON por região que a aba Backup grava e o \
                 .epbak selado do nosso formato. Nada sai da máquina — não há conta, login, \
                 upload nem galeria.",
            )
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(theme.spacing.md);

        widgets::card(ui, &theme, "Diretório", None, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut page.dir)
                        .desired_width(ui.available_width() - 120.0),
                );
                if ui.button("Atualizar").clicked() {
                    page.refresh();
                }
            });
            ui.add_space(theme.spacing.xs);
            ui.label(
                RichText::new(if crate::debug::enabled() {
                    "O padrão é ~/epomaker-backups (ou EPOMAKER_BACKUP_DIR). Só nomes .json e \
                     .epbak entram na lista; o formato é lido do conteúdo, não da extensão."
                } else {
                    "O padrão é ~/epomaker-backups. Só nomes .json e .epbak entram na lista; o \
                     formato é lido do conteúdo, não da extensão."
                })
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        });

        ui.add_space(theme.spacing.md);
        if let Some(error) = &page.error {
            ui.label(RichText::new(error).size(theme.type_scale.small).color(p.danger));
        }

        // Table: one row per file; the click is applied after the grid so the
        // page borrow ends before inspect() runs.
        let mut pick: Option<PathBuf> = None;
        widgets::card(
            ui,
            &theme,
            "Arquivos encontrados",
            Some(&format!("{} arquivo(s)", page.files.len())),
            |ui| {
                if page.files.is_empty() {
                    ui.label(
                        RichText::new(
                            "Nenhum container ainda. A primeira captura da aba Backup cria o \
                             diretório e o primeiro .json; copie um .epbak para cá para vê-lo \
                             listado.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    return;
                }
                let avail = ui.available_width();
                let spacing = 20.0;
                // 24 px até a borda do card: a tabela para 12 px antes da área
                // interna (que já tem 12 px de padding), a mesma margem útil da
                // tabela de Ajustes.
                let table_width = (avail - 12.0).max(160.0 + spacing * 3.0);
                let inner = (table_width - spacing * 3.0).max(160.0);
                let name_w = inner * 0.42;
                let format_w = inner * 0.18;
                let size_w = inner * 0.14;
                let modified_w = (inner - name_w - format_w - size_w).max(60.0);
                egui::Grid::new("locais-lista")
                    .num_columns(4)
                    .striped(true)
                    .spacing([spacing, 6.0])
                    .show(ui, |ui| {
                        for (column, width) in [
                            ("Arquivo", name_w),
                            ("Formato", format_w),
                            ("Tamanho", size_w),
                            ("Modificado", modified_w),
                        ] {
                            table_cell(ui, width, |ui| {
                                ui.label(
                                    RichText::new(column)
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                );
                            });
                        }
                        ui.end_row();
                        for file in &page.files {
                            let selected = page.selected.as_ref() == Some(&file.path);
                            table_cell(ui, name_w, |ui| {
                                if ui
                                    .selectable_label(
                                        selected,
                                        RichText::new(file.name()).monospace(),
                                    )
                                    .clicked()
                                {
                                    pick = Some(file.path.clone());
                                }
                            });
                            table_cell(ui, format_w, |ui| {
                                ui.label(
                                    RichText::new(file.format.short_pt())
                                        .size(theme.type_scale.small)
                                        .color(if file.format == BackupFormat::Unknown {
                                            p.warn
                                        } else {
                                            p.text_muted
                                        }),
                                );
                            });
                            table_cell(ui, size_w, |ui| {
                                ui.label(
                                    RichText::new(format!("{} KB", (file.bytes + 1023) / 1024))
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                );
                            });
                            table_cell(ui, modified_w, |ui| {
                                ui.label(
                                    RichText::new(localstore::modified_label(file.modified))
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                );
                            });
                            ui.end_row();
                        }
                    });
                // O detalhe do arquivo selecionado fica no mesmo card da
                // lista: o card separado empurrava a ação de exportar para
                // baixo do rodapé.
                if let Some(file) = page.selected_file() {
                    ui.add_space(theme.spacing.sm);
                    ui.separator();
                    ui.add_space(theme.spacing.xs);
                    ui.label(
                        RichText::new(file.path.display().to_string())
                            .monospace()
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(file.format.label_pt())
                            .size(theme.type_scale.small)
                            .color(p.text),
                    );
                    if let Some(detail) = &page.detail {
                        ui.label(
                            RichText::new(detail)
                                .size(theme.type_scale.small)
                                .color(if page.detail_ok { p.text_muted } else { p.danger }),
                        );
                    }
                }
            },
        );
        if let Some(path) = pick {
            page.select(path);
        }

        if let Some(file) = page.selected_file().cloned() {
            ui.add_space(theme.spacing.md);
            widgets::card(
                ui,
                &theme,
                "Exportar cópia",
                Some("grava um arquivo novo; nunca sobrescreve sem confirmação"),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("destino")
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut page.export_path)
                                .desired_width(ui.available_width() - 120.0),
                        );
                    });
                    let state = localstore::export_state(Path::new(page.export_path.trim()));
                    ui.horizontal(|ui| {
                        if state == localstore::ExportState::Exists {
                            widgets::pill(ui, &theme, "destino já existe", PillTone::Warn);
                        } else {
                            widgets::pill(ui, &theme, "destino livre", PillTone::Ok);
                        }
                        ui.checkbox(
                            &mut page.overwrite,
                            "sobrescrever se o destino já existir (confirmação explícita)",
                        );
                    });
                    ui.add_space(theme.spacing.xs);
                    let free = page.selected.is_some() && file.format != BackupFormat::Unknown;
                    let label = if page.overwrite {
                        "Exportar e sobrescrever"
                    } else {
                        "Exportar (cria arquivo novo)"
                    };
                    if ui
                        .add_enabled(free, egui::Button::new(label))
                        .on_hover_text(
                        "cria uma cópia do arquivo no destino escolhido; nada é enviado à placa",
                    )
                        .clicked()
                    {
                        page.export_selected();
                    }
                    // A linha de ação inteira fica acima do rodapé do card:
                    // o botão não é o último pixel antes da borda.
                    ui.add_space(theme.spacing.sm);
                },
            );

            ui.add_space(theme.spacing.md);
            let availability =
                localstore::import_availability(file.format, board.is_some(), demo);
            widgets::card(
                ui,
                &theme,
                "Importar para a placa",
                crate::debug::only(
                    crate::debug::enabled(),
                    "mesmo motor de escrita da aba Backup, com confirmação e dry-run padrão",
                ),
                |ui| {
                    ui.label(
                        RichText::new(match file.format {
                            BackupFormat::Region => {
                                "O arquivo entra como plano de restauração: releitura das regiões, \
                                 confirmação com o número de regiões e, sem dry-run, o motor de \
                                 escrita com backup pré-restore."
                            }
                            BackupFormat::Sealed => {
                                "O container selado é conferido pelo hash, mas a execução fica no \
                                 caminho por região: esta página não converte nem inventa um \
                                 executor novo."
                            }
                            BackupFormat::Unknown => {
                                "Formato não reconhecido: nada pode ser importado."
                            }
                        })
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    ui.add_space(theme.spacing.xs);
                    match &availability {
                        Ok(()) => {
                            if ui
                                .add_enabled(!job_busy, egui::Button::new("Importar para a placa…"))
                                .clicked()
                            {
                                do_import = true;
                            }
                        }
                        Err(reason) => {
                            ui.add_enabled(false, egui::Button::new("Importar para a placa…"));
                            ui.label(
                                RichText::new(reason)
                                    .size(theme.type_scale.small)
                                    .color(p.warn),
                            );
                        }
                    }
                    if let Some(preview) = &page.preview {
                        ui.add_space(theme.spacing.xs);
                        ui.label(
                            RichText::new(format!(
                                "plano: {} região(ões) gravável(is) de {} presente(s) · {}",
                                preview.writable_regions().len(),
                                preview.regions.len(),
                                preview.path.display()
                            ))
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                    }
                },
            );
        }

        ui.add_space(theme.spacing.md);
        schema_write = page.schemas_card(ui, &theme);

        ui.add_space(theme.spacing.md);
        page.global_save_card(ui, &theme, settings_draft.as_ref(), settings_ready);

        ui.add_space(theme.spacing.md);
        if let Some((ok, text)) = &page.last {
            ui.label(
                RichText::new(text)
                    .size(theme.type_scale.small)
                    .color(if *ok { p.text_muted } else { p.danger }),
            );
        }
        if crate::debug::enabled() {
            ui.label(
                RichText::new(format!(
                    "dry-run {} · {}",
                    crate::app::sim(dry_run),
                    if advanced {
                        "avançado ligado: a importação real ainda exige a confirmação"
                    } else {
                        "a importação real também exige o switch avançado"
                    }
                ))
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        }
        }
        if do_import {
            self.import_local_backup();
        }
        if let Some((name, draft)) = schema_write {
            self.apply_named_schema_to_board(&name, &draft);
        }
    }

    /// Read the selected region backup and either simulate it (dry-run) or open
    /// the one confirmation that leads to the write engine.
    pub(crate) fn import_local_backup(&mut self) {
        let Some(file) = self.pages.localsettings.selected_file().cloned() else {
            self.note(false, "nenhum arquivo selecionado; nada foi enviado");
            return;
        };
        if let Err(reason) = localstore::import_availability(
            file.format,
            self.board().is_some(),
            self.is_demo(),
        ) {
            self.note(false, reason);
            return;
        }
        let preview = match session::preview_restore(&file.path) {
            Ok(preview) => preview,
            Err(error) => {
                self.note(false, format!("não consigo ler o backup: {error}"));
                return;
            }
        };
        let writable = preview.writable_regions().len();
        self.pages.localsettings.preview = Some(preview.clone());
        if self.dry_run {
            self.note(
                true,
                format!(
                    "dry-run: importação simulada ({writable} região(ões) gravável(is)); nada foi \
                     enviado"
                ),
            );
            return;
        }
        if let Err(refusal) = gates::can_send(
            self.board().as_ref(),
            gates::PlanKind::Restore,
            false,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.note(false, refusal.message());
            return;
        }
        self.confirm = Some(Confirmed::new(
            ConfirmAction::Restore {
                preview: preview.clone(),
                keymap_only: false,
            },
            confirm_view_restore(&preview, false),
        ));
        self.note(
            true,
            format!(
                "importação preparada: {writable} região(ões); a confirmação ainda pode ser \
                 cancelada"
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-localsettings-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A cópia exportada é descrita em linguagem de operador, não pelo termo
    /// técnico do gravador: a frase antiga não pode voltar ao texto visível.
    #[test]
    fn a_copia_exportada_nao_usa_o_termo_create_only() {
        let source = include_str!("localsettings_page.rs");
        assert!(!source.contains("\"cópia create-only\""));
        assert!(!source.contains("\"exportar = create-only\""));
        assert!(source.contains("\"exportado para {} ({} bytes, cópia nova)\""));
        assert!(source.contains("\"exportar = cópia nova\""));
    }

    #[test]
    fn the_page_starts_on_the_backup_directory_and_empty() {
        let page = LocalSettingsPage::default();
        assert_eq!(page.dir, session::backup_dir().display().to_string());
        assert!(page.files.is_empty());
        assert!(page.selected.is_none());
        assert!(!page.overwrite, "sobrescrever nunca vem ligado");
    }

    /// O salvar global exige dois gestos: o primeiro arma e não toca no disco;
    /// o segundo grava as seis áreas no mesmo SchemaStore.
    #[test]
    fn the_save_method_holds_the_file_and_the_unsaved_prompt_guards_the_switch() {
        let dir = scratch("save-method");
        let path = dir.join("schemas.json");
        let mut page = LocalSettingsPage::default();
        page.schemas = crate::localschemas::SchemaStore::empty(path.clone());
        page.schemas_loaded = true;
        let first = page.schemas.create("Primeiro").expect("cria");
        let second = page.schemas.create("Segundo").expect("cria");
        page.save_schemas_now();
        let _ = std::fs::remove_file(&path);
        page.save_method = crate::local_save::SaveMethod::Manual;
        page.select_schema(first);
        page.schema_description = "mexido".to_string();
        page.schemas.set_description(first, "mexido").unwrap();
        assert!(page.autosave_schemas(), "manual não falha, só não grava");
        assert!(!path.exists(), "método manual não toca no disco");

        // Trocar de esquema com rascunho sujo fica preso no aviso.
        page.select_schema(second);
        assert_eq!(page.unsaved_switch, Some(second));
        assert_eq!(page.schema_selected, Some(first));
        assert_eq!(
            page.resolve_unsaved_switch(Some(crate::local_save::UnsavedChoice::Cancel)),
            crate::local_save::UnsavedResult::Canceled
        );
        assert_eq!(page.schema_selected, Some(first));
        assert!(!path.exists());

        page.select_schema(second);
        assert_eq!(
            page.resolve_unsaved_switch(Some(crate::local_save::UnsavedChoice::Sync)),
            crate::local_save::UnsavedResult::Synced
        );
        assert!(path.exists(), "sincronizar grava");
        assert_eq!(page.schema_selected, Some(second));
        assert!(page
            .toasts
            .items()
            .iter()
            .any(|toast| toast.ok && toast.text.contains("salvo")));
    }

    #[test]
    fn the_global_save_needs_two_gestures_and_writes_every_area() {
        let dir = scratch("global-save");
        let path = dir.join("schemas.json");
        let mut page = LocalSettingsPage::default();
        page.schemas = crate::localschemas::SchemaStore::empty(path.clone());
        page.schemas_loaded = true;
        let id = page.schemas.create("Completo").expect("cria");
        page.select_schema(id);

        let mut draft = crate::localschemas::SchemaDraft::default();
        draft.profile = 3;
        draft.debounce = 21;
        draft.sleep.time_bt = 15;
        draft.auto_os = false;
        draft.kboption.wasd_swap = true;
        draft.report_rate = Some(2);

        // Primeiro gesto: arma, status pede o segundo, arquivo intacto.
        assert!(!page.global_save_step(id, &draft));
        assert_eq!(page.global_arm, Some(id));
        assert!(!path.exists(), "o primeiro gesto não toca no disco");
        assert_ne!(page.schemas.schema(id).unwrap().draft, draft);
        assert!(page
            .schema_status
            .as_ref()
            .map(|(_, text)| text.contains("clique de novo"))
            .unwrap_or(false));

        // Segundo gesto: grava o esquema completo no mesmo arquivo.
        assert!(page.global_save_step(id, &draft));
        assert_eq!(page.global_arm, None);
        assert!(path.exists());
        let loaded = crate::localschemas::SchemaStore::load(path.clone()).unwrap();
        let stored = &loaded.schema(id).unwrap().draft;
        assert_eq!(*stored, draft);
        assert_eq!(stored.profile, 3);
        assert_eq!(stored.debounce, 21);
        assert_eq!(stored.sleep.time_bt, 15, "sleep vai junto");
        assert!(stored.kboption.wasd_swap, "KB option vai junto");
        assert_eq!(stored.report_rate, Some(2), "report rate vai junto");

        // O rótulo de uma linha mostra as seis áreas.
        let line = page.schema_draft_line(&draft);
        for token in ["perfil", "debounce", "sleep", "auto-OS", "KB option", "report rate"] {
            assert!(line.contains(token), "{line}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn selecting_a_file_derives_an_export_name_beside_it() {
        let dir = scratch("select");
        let path = dir.join("3151-5030-1.json");
        std::fs::write(&path, "{}").unwrap();
        let mut page = LocalSettingsPage::default();
        page.dir = dir.display().to_string();
        page.refresh();
        assert_eq!(page.selected.as_ref(), Some(&path));
        assert_eq!(
            page.export_path,
            dir.join("3151-5030-1-export.json").display().to_string()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_export_target_that_exists_is_reported_before_the_click() {
        let dir = scratch("exists");
        let dst = dir.join("copia.epbak");
        std::fs::write(&dst, "x").unwrap();
        assert_eq!(
            localstore::export_state(&dst),
            localstore::ExportState::Exists
        );
        assert_eq!(
            localstore::export_state(&dir.join("livre.epbak")),
            localstore::ExportState::New
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_empty_directory_refreshes_to_an_honest_empty_list() {
        let dir = scratch("empty");
        let mut page = LocalSettingsPage::default();
        page.dir = dir.display().to_string();
        page.refresh();
        assert!(page.files.is_empty());
        assert!(page.selected.is_none());
        assert!(page.error.is_none(), "diretório vazio não é erro");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn deleting_a_schema_needs_the_second_gesture_on_that_same_schema() {
        // Nada armado: nenhum esquema pode ser apagado.
        assert!(!delete_confirmed(None, 7));
        // Armado para o 7: só o 7 passa; outro id não.
        assert!(delete_confirmed(Some(7), 7));
        assert!(!delete_confirmed(Some(7), 8));
    }
}

/// Layout proofs for the local-file band: the page paints itself in a real egui
/// context and the test reads the stripe and the export card back.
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
    fn the_file_band_reaches_the_card_edge_and_the_export_button_keeps_bottom_padding() {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-local-layout-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("3151-5030-1.json"), "{}").unwrap();

        let mut app = GuiApp::for_test();
        app.debug = false;
        app.pages.localsettings.dir = dir.display().to_string();
        app.pages.localsettings.schemas_loaded = true;
        app.pages.localsettings.refresh();
        assert!(app.pages.localsettings.selected.is_some());

        let content_width = 1136.0;
        let (texts, rects) = paint(&mut app, content_width, |app, ui| app.localsettings_tab(ui));
        let p = app.theme.palette;

        // --- the zebra band reaches the card's inner edge (12 px padding).
        let stripe_right = rects
            .iter()
            .filter(|r| {
                r.fill == p.surface_sunken && r.radius == 2 && r.rect.width() > content_width * 0.2
            })
            .map(|r| r.rect.right())
            .fold(f32::MIN, f32::max);
        assert!(
            stripe_right.is_finite(),
            "a faixa zebrada da lista não foi pintada"
        );
        assert!(
            (content_width - stripe_right - 22.0).abs() <= 3.0,
            "a faixa termina em {stripe_right:.1}, a {:.1} px da borda útil",
            content_width - stripe_right
        );

        // --- the export action row sits above the card's bottom border.
        let (_, button_rect) = texts
            .iter()
            .find(|(text, _)| text == "Exportar (cria arquivo novo)")
            .expect("o botão de exportar não foi pintado");
        let export_card = rects
            .iter()
            .filter(|r| {
                r.fill == p.surface
                    && r.stroke_width > 0.0
                    && r.stroke == p.border
                    && r.radius >= 8
                    && r.rect.width() > content_width * 0.5
                    && r.rect.contains(button_rect.center())
            })
            .max_by(|a, b| {
                a.rect
                    .height()
                    .partial_cmp(&b.rect.height())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("o card Exportar cópia não foi pintado");
        assert!(
            export_card.rect.bottom() - button_rect.bottom() >= 20.0,
            "o botão de exportar fica a {:.1} px da borda inferior do card",
            export_card.rect.bottom() - button_rect.bottom()
        );

        let _ = std::fs::remove_dir_all(dir);
    }
}
