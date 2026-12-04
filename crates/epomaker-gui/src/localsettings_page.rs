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
    /// The schema file has been read once (a missing file is an empty library).
    pub(crate) schemas_loaded: bool,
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
            schemas_loaded: false,
        }
    }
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
                    self.detail = Some(format!(
                        "schema {} · {} · {}:{:04x} {} · {} região(ões), {} suportada(s)",
                        backup.schema,
                        backup.family.label(),
                        backup.identity.vendor_id,
                        backup.identity.product_id,
                        backup.identity.model,
                        backup.regions.len(),
                        supported
                    ));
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
                    self.detail = Some(format!(
                        "schema {} · {} · {} perfil(is), {} macro(s) · hash do arquivo e das \
                         seções conferem",
                        backup.schema_version,
                        backup.device.variant.as_str(),
                        backup.profiles.len(),
                        backup.macros.len()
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
                        "exportado para {} ({} bytes, cópia create-only)",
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
    pub(crate) fn select_schema(&mut self, id: u32) {
        self.schema_selected = Some(id);
        if let Some(schema) = self.schemas.schema(id) {
            self.schema_name = schema.name.clone();
            self.schema_description = schema.description.clone();
        }
    }

    /// Save and report; a failure is shown, never swallowed.
    pub(crate) fn autosave_schemas(&mut self) -> bool {
        match self.schemas.autosave() {
            Ok(true) => {
                self.schema_status = Some((true, "salvo automaticamente".to_string()));
                true
            }
            Ok(false) => true,
            Err(error) => {
                self.schema_status = Some((false, error));
                false
            }
        }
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
        let mut remove: Option<u32> = None;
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
                        if ui.small_button("remover").clicked() {
                            remove = Some(schema.id);
                        }
                    });
                }
            },
        );
        if create {
            let name = format!("Esquema {}", self.schemas.schemas.len() + 1);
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
        if let Some(id) = remove {
            let was_selected = self.schema_selected == Some(id);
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
                if let Err(error) = self.schemas.rename(id, &self.schema_name) {
                    self.schema_status = Some((false, error));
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
            ui.label(
                RichText::new("um frame por campo, na ordem do esquema")
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
            );
        });
        if write {
            return self
                .schemas
                .schema(id)
                .map(|schema| (schema.name.clone(), schema.draft.clone()));
        }
        None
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
        let schema_write: Option<(String, crate::localschemas::SchemaDraft)>;
        {
        let page = &mut self.pages.localsettings;

        ui.horizontal(|ui| {
            widgets::pill(ui, &theme, "local, sem nuvem", PillTone::Info);
            widgets::pill(ui, &theme, "exportar = create-only", PillTone::Muted);
            if dry_run {
                widgets::pill(ui, &theme, "dry-run padrão", PillTone::Info);
            }
        });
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
                RichText::new(
                    "O padrão é ~/epomaker-backups (ou EPOMAKER_BACKUP_DIR). Só nomes .json e \
                     .epbak entram na lista; o formato é lido do conteúdo, não da extensão.",
                )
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
                egui::Grid::new("locais-lista")
                    .num_columns(4)
                    .striped(true)
                    .spacing([20.0, 6.0])
                    .show(ui, |ui| {
                        for column in ["Arquivo", "Formato", "Tamanho", "Modificado"] {
                            ui.label(
                                RichText::new(column)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            );
                        }
                        ui.end_row();
                        for file in &page.files {
                            let selected = page.selected.as_ref() == Some(&file.path);
                            if ui
                                .selectable_label(selected, RichText::new(file.name()).monospace())
                                .clicked()
                            {
                                pick = Some(file.path.clone());
                            }
                            ui.label(
                                RichText::new(file.format.short_pt())
                                    .size(theme.type_scale.small)
                                    .color(if file.format == BackupFormat::Unknown {
                                        p.warn
                                    } else {
                                        p.text_muted
                                    }),
                            );
                            ui.label(
                                RichText::new(format!("{} KB", (file.bytes + 1023) / 1024))
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.label(
                                RichText::new(localstore::modified_label(file.modified))
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.end_row();
                        }
                    });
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
                "Arquivo selecionado",
                Some(&file.path.display().to_string()),
                |ui| {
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
                },
            );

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
                        .on_hover_text("copia os bytes do nosso formato; nenhum HID é aberto")
                        .clicked()
                    {
                        page.export_selected();
                    }
                },
            );

            ui.add_space(theme.spacing.md);
            let availability =
                localstore::import_availability(file.format, board.is_some(), demo);
            widgets::card(
                ui,
                &theme,
                "Importar para a placa",
                Some("mesmo motor de escrita da aba Backup, com confirmação e dry-run padrão"),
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
        if let Some((ok, text)) = &page.last {
            ui.label(
                RichText::new(text)
                    .size(theme.type_scale.small)
                    .color(if *ok { p.text_muted } else { p.danger }),
            );
        }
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

    #[test]
    fn the_page_starts_on_the_backup_directory_and_empty() {
        let page = LocalSettingsPage::default();
        assert_eq!(page.dir, session::backup_dir().display().to_string());
        assert!(page.files.is_empty());
        assert!(page.selected.is_none());
        assert!(!page.overwrite, "sobrescrever nunca vem ligado");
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
}
