//! The Settings screen: profile, debounce, sleep, auto-OS and KB option.

#[allow(unused_imports)]
use crate::prelude::*;

/// The four keyboard settings, loaded and drafted the same way as the mouse.
#[derive(Clone, Debug)]
pub(crate) struct SettingValues {
    pub(crate) profile: u8,
    pub(crate) debounce: u8,
    pub(crate) sleep: SleepTime,
    pub(crate) auto_os: bool,
    pub(crate) kboption: KbOption,
}


impl SettingValues {
    pub(crate) fn fixture() -> SettingValues {
        SettingValues {
            profile: 0,
            debounce: 4,
            sleep: SleepTime {
                time_bt: 120,
                time_24: 120,
                deep_bt: 28 * 60,
                deep_24: 28 * 60,
            },
            auto_os: true,
            kboption: KbOption {
                system: Os::Win,
                fn_index: 0,
                anti_mistouch: false,
                rt_stab: 0,
                wasd_swap: false,
            },
        }
    }

    /// Neutral draft before any read. Not a fixture: the write stays locked
    /// until the matching block is read.
    pub(crate) fn unread() -> SettingValues {
        SettingValues {
            profile: 0,
            debounce: 0,
            sleep: SleepTime {
                time_bt: 0,
                time_24: 0,
                deep_bt: 0,
                deep_24: 0,
            },
            auto_os: false,
            kboption: settings::default_kboption(),
        }
    }

    /// The fixture as a snapshot for the demo path (every block `Some`).
    pub(crate) fn to_snapshot(&self) -> SettingsSnapshot {
        SettingsSnapshot {
            profile: Some(self.profile),
            debounce: Some(self.debounce),
            sleep: Some(self.sleep.clone()),
            auto_os: Some(self.auto_os),
            kboption: Some(self.kboption.clone()),
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    /// Merge only the blocks the board answered.
    pub(crate) fn apply_snapshot(&mut self, snapshot: &SettingsSnapshot) {
        if let Some(value) = snapshot.profile {
            self.profile = value;
        }
        if let Some(value) = snapshot.debounce {
            self.debounce = value;
        }
        if let Some(value) = snapshot.sleep.clone() {
            self.sleep = value;
        }
        if let Some(value) = snapshot.auto_os {
            self.auto_os = value;
        }
        if let Some(value) = snapshot.kboption.clone() {
            self.kboption = value;
        }
    }

    pub(crate) fn set_value(&mut self, knob: &SettingKnob, value: &SettingValue) {
        match (knob, value) {
            (SettingKnob::Profile(_), SettingValue::Profile(profile)) => self.profile = *profile,
            (SettingKnob::Debounce(_), SettingValue::Byte(ms)) => self.debounce = *ms,
            (SettingKnob::SleepTime(_), SettingValue::Sleep(sleep)) => self.sleep = sleep.clone(),
            (SettingKnob::AutoOs(_), SettingValue::Flag(on)) => self.auto_os = *on,
            (SettingKnob::KbOption(_), SettingValue::KbOption(option)) => {
                self.kboption = option.clone()
            }
            _ => {}
        }
    }
}


pub(crate) struct SettingsView {
    /// One option per block; a refused block stays `None` and cannot be
    /// written until it is read.
    pub(crate) loaded: SettingsSnapshot,
    pub(crate) draft: SettingValues,
    pub(crate) source: Source,
    /// Blocks the last read refused; their write stays locked.
    pub(crate) refused: Vec<settings::SettingKind>,
    pub(crate) unsupported: Vec<String>,
}


/// The value a settings snapshot holds for one block.
pub(crate) fn setting_snapshot_value(
    snapshot: &SettingsSnapshot,
    kind: settings::SettingKind,
) -> Option<SettingValue> {
    use settings::SettingKind;
    match kind {
        SettingKind::Profile => snapshot.profile.map(SettingValue::Profile),
        SettingKind::Debounce => snapshot.debounce.map(SettingValue::Byte),
        SettingKind::Sleep => snapshot.sleep.clone().map(SettingValue::Sleep),
        SettingKind::AutoOs => snapshot.auto_os.map(SettingValue::Flag),
        SettingKind::KbOption => snapshot.kboption.clone().map(SettingValue::KbOption),
    }
}


/// Write one confirmed read-back value into a settings snapshot.
pub(crate) fn set_settings_snapshot_value(
    snapshot: &mut SettingsSnapshot,
    kind: settings::SettingKind,
    value: &SettingValue,
) {
    use settings::SettingKind;
    match (kind, value) {
        (SettingKind::Profile, SettingValue::Profile(profile)) => snapshot.profile = Some(*profile),
        (SettingKind::Debounce, SettingValue::Byte(ms)) => snapshot.debounce = Some(*ms),
        (SettingKind::Sleep, SettingValue::Sleep(sleep)) => snapshot.sleep = Some(sleep.clone()),
        (SettingKind::AutoOs, SettingValue::Flag(on)) => snapshot.auto_os = Some(*on),
        (SettingKind::KbOption, SettingValue::KbOption(option)) => {
            snapshot.kboption = Some(option.clone())
        }
        _ => {}
    }
}


impl SettingsView {
    pub(crate) fn empty() -> SettingsView {
        SettingsView {
            loaded: SettingsSnapshot::default(),
            draft: SettingValues::unread(),
            source: Source::Device,
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    pub(crate) fn fixture() -> SettingsView {
        let values = SettingValues::fixture();
        SettingsView {
            loaded: values.to_snapshot(),
            draft: values,
            source: Source::Capture,
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    pub(crate) fn before(&self, knob: &SettingKnob) -> Option<SettingValue> {
        setting_snapshot_value(&self.loaded, knob.kind())
    }

    pub(crate) fn read_any(&self) -> bool {
        use settings::SettingKind;
        [
            SettingKind::Profile,
            SettingKind::Debounce,
            SettingKind::Sleep,
            SettingKind::AutoOs,
            SettingKind::KbOption,
        ]
        .iter()
        .any(|kind| setting_snapshot_value(&self.loaded, *kind).is_some())
    }
}


/// The "antes" text for a settings block.
pub(crate) fn setting_before_text(view: &SettingsView, knob: &SettingKnob) -> String {
    match view.before(knob) {
        Some(value) => value.label(),
        None => "—".to_string(),
    }
}


/// A settings block's write stays locked until that block was read.
pub(crate) fn setting_write_allowed(view: &SettingsView, knob: &SettingKnob, base_enabled: bool) -> bool {
    base_enabled && view.before(knob).is_some() && !view.refused.contains(&knob.kind())
}


/// A settings row's name plus the value it had when read, on one line.
pub(crate) fn setting_label(ui: &mut egui::Ui, title: &str, view: &SettingsView, knob: &SettingKnob) {
    let before = setting_before_text(view, knob);
    let tag = if view.source == Source::Capture {
        "exemplo local"
    } else if view.before(knob).is_some() {
        "lido da placa"
    } else {
        "não lido"
    };
    ui.label(
        RichText::new(format!("{title}  ·  antes: {before}  ·  {tag}"))
            .small()
            .strong(),
    );
}


pub(crate) fn setting_write_cell(
    ui: &mut egui::Ui,
    view: &SettingsView,
    knob: SettingKnob,
    enabled: bool,
    dry: bool,
    action: &mut Option<SettingKnob>,
) {
    let enabled = setting_write_allowed(view, &knob, enabled);
    let label = if dry { "Simular" } else { "Escrever" };
    let hover = if view.before(&knob).is_none() {
        "este bloco ainda não foi lido; use \"Ler ajustes\" antes"
    } else if dry {
        "abre o diálogo com o frame e não envia nada"
    } else {
        "leia os ajustes antes; a escrita mostra o frame e espera confirmação"
    };
    let response = ui
        .add_enabled(
            enabled,
            egui::Button::new(label).min_size(Vec2::new(88.0, 24.0)),
        )
        .on_disabled_hover_text(hover);
    if response.clicked() {
        *action = Some(knob);
    }
}


pub(crate) fn setting_outcome_ui(
    ui: &mut egui::Ui,
    theme: &Theme,
    outcome: Option<&(SettingPlan, SettingOutcome)>,
) {
    let p = theme.palette;
    let Some((plan, outcome)) = outcome else {
        return;
    };
    ui.add_space(8.0);
    ui.separator();
    ui.label(
        RichText::new(format!(
            "última escrita de ajuste · {}",
            plan.knob.field_name()
        ))
        .small()
        .color(p.text_muted),
    );
    ui.label(RichText::new(plan.knob.label()).small());
    match &outcome.verdict {
        Verdict::Simulated => {
            ui.label(
                RichText::new("dry-run: nada foi enviado; este é o frame que sairia")
                    .color(p.accent_text),
            );
            ui.label(RichText::new(plan.header_hex()).monospace().small());
        }
        Verdict::Landed => {
            ui.label(
                RichText::new(format!(
                    "read-back confere: {}",
                    outcome
                        .read_back
                        .as_ref()
                        .map(SettingValue::label)
                        .unwrap_or_default()
                ))
                .color(p.ok),
            );
        }
        Verdict::Mismatch(mismatch) => {
            let (expected, got) = (&mismatch.expected, &mismatch.got);
            ui.label(
                RichText::new("A leitura de volta não confere")
                    .strong()
                    .color(p.danger),
            );
            ui.label(
                RichText::new(format!("esperado {expected} · lido {got}"))
                    .monospace()
                    .small(),
            );
        }
        Verdict::Canceled => {
            ui.label(RichText::new("cancelado; nada foi confirmado").color(p.warn));
        }
        Verdict::Failed(error) => {
            ui.label(RichText::new(format!("falhou: {error}")).color(p.danger));
        }
    }
}

pub(crate) struct SettingsPage {
    pub(crate) settings_view: Option<SettingsView>,
    pub(crate) last_setting: Option<(SettingPlan, SettingOutcome)>,
}

impl Default for SettingsPage {
    fn default() -> Self {
        Self {
            settings_view: None,
            last_setting: None,
        }
    }
}

impl GuiApp {
    /// Create the settings panel state; a fixture starts loaded and labelled.
    pub(crate) fn ensure_settings_view(&mut self) {
        if self.pages.settings.settings_view.is_some() {
            return;
        }
        self.pages.settings.settings_view = Some(if self.is_demo() {
            SettingsView::fixture()
        } else {
            SettingsView::empty()
        });
    }
    pub(crate) fn read_settings_board(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(
                false,
                "esta placa não fala gen2/yc500; ajustes indisponíveis",
            );
            return;
        };
        self.ensure_settings_view();
        if self.is_demo() {
            self.note(
                true,
                "demonstração de ajustes: valores de exemplo locais (fixture); nenhum HID foi aberto",
            );
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Settings(session::read_settings(vid, pid, family)));
        });
        if let Err(error) = self.start("lendo perfil, debounce, sleep, auto-OS e KB option", rx) {
            self.note(false, error);
        }
    }
    pub(crate) fn open_confirm_for_setting(&mut self, knob: SettingKnob) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(false, "esta placa não fala gen2/yc500");
            return;
        };
        let Some(view) = self.pages.settings.settings_view.as_ref() else {
            self.note(false, "abra a aba Ajustes antes de escrever");
            return;
        };
        let Some(before) = view.before(&knob) else {
            self.note(
                false,
                format!(
                    "{}: este bloco ainda não foi lido; use \"Ler ajustes\" antes de escrever",
                    knob.field_name()
                ),
            );
            return;
        };
        if view.refused.contains(&knob.kind()) {
            self.note(
                false,
                format!(
                    "{}: a placa devolveu eco neste bloco; sem o antes lido a escrita fica \
                     travada",
                    knob.field_name()
                ),
            );
            return;
        }
        if before == settings::expected_value(&knob) {
            self.note(
                true,
                format!(
                    "{}: já está nesse valor; nada a escrever",
                    knob.field_name()
                ),
            );
            return;
        }
        let dry_run = self.dry_run || self.is_demo();
        match SettingPlan::prepare(
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            family,
            knob,
            Some(before),
            dry_run,
        ) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Setting(plan.clone()),
                    confirm_view_setting(&plan),
                ));
            }
            Err(error) => self.note(false, format!("não dá para escrever: {error}")),
        }
    }
    pub(crate) fn execute_setting_write(&mut self, plan: SettingPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Setting,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.note(false, refusal.message());
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = settings::execute(&mut writeflow::NullIo, &accepted);
            self.pages.settings.last_setting = Some((plan, outcome));
            self.note(true, "dry-run: nenhum frame de ajuste foi enviado");
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_setting(&accepted)
                .map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::SettingWritten(result));
        });
        if let Err(error) = self.start("enviando um frame de ajuste", rx) {
            self.note(false, error);
        }
    }
    pub(crate) fn settings_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(settings_proven_note(
                    self.board().map(|b| b.vendor_id).unwrap_or(0),
                    self.board().map(|b| b.product_id).unwrap_or(0),
                ))
                .size(theme.type_scale.small)
                .color(theme.palette.text_muted),
            );
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(
                "Perfil ativo, debounce, os quatro temporizadores de sleep, auto-OS e o bloco \
                 KB option (OS, Fn, anti-mistouch, RT e WASD). Leitura antes, um frame por \
                 escrita, 10/100 ms, releitura e comparação.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);

        let Some(board) = self.board() else {
            ui.label(RichText::new("nenhuma placa selecionada").color(p.text_muted));
            return;
        };
        if !board.is_keyboard() {
            ui.label(
                RichText::new("A aba Ajustes cobre gen2/yc500; esta placa fala outra família.")
                    .color(p.warn),
            );
            return;
        }
        if !self.advanced {
            ui.label(
                RichText::new(
                    "Esta tela está atrás do switch \"avançado\": nenhum frame de ajuste foi \
                     provado em hardware. Marque-o no topo para ler, editar e escrever.",
                )
                .small()
                .color(p.warn),
            );
            return;
        }

        self.ensure_settings_view();
        let Some(mut view) = self.pages.settings.settings_view.take() else {
            return;
        };
        let mut read_clicked = false;
        let mut action: Option<SettingKnob> = None;
        let dry = self.dry_run || self.is_demo();
        let can_write = view.read_any() && self.job.is_none();

        ui.horizontal(|ui| {
            read_clicked = ui
                .add_enabled(
                    self.job.is_none() && !self.is_demo(),
                    egui::Button::new("Ler ajustes"),
                )
                .on_disabled_hover_text(if self.is_demo() {
                    "modo demo: valores de fixture, sem HID"
                } else {
                    "um GET por bloco: perfil, debounce, sleep, auto-OS, KB option"
                })
                .clicked();
            let (source, loaded) = match (&view.source, view.read_any()) {
                (Source::Device, true) => ("placa (HID)", true),
                (Source::Device, false) => ("—", false),
                (Source::Capture, _) => ("fixture local (exemplo, não lido da placa)", true),
            };
            ui.label(
                RichText::new(format!("fonte: {source}"))
                    .small()
                    .color(if loaded { p.text_muted } else { p.warn }),
            );
            if self.is_demo() {
                ui.label(
                    RichText::new("demo: escrever abre o diálogo e simula; nada é enviado")
                        .small()
                        .color(p.warn),
                );
            }
        });

        ui.add_space(4.0);
        egui::Grid::new("settings-ajustes")
            .num_columns(4)
            .striped(true)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                // --- profile
                setting_label(ui, "perfil ativo", &view, &SettingKnob::Profile(0));
                ui.horizontal(|ui| {
                    let mut shown = i32::from(view.draft.profile) + 1;
                    if ui
                        .add(
                            egui::DragValue::new(&mut shown)
                                .range(1..=8)
                                .speed(1)
                                .prefix("perfil "),
                        )
                        .changed()
                    {
                        view.draft.profile = (shown - 1).clamp(0, 7) as u8;
                    }
                });
                ui.label(
                    RichText::new("0x04 SET_PROFILE")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::Profile(view.draft.profile),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- debounce
                setting_label(ui, "debounce", &view, &SettingKnob::Debounce(0));
                ui.add(
                    egui::DragValue::new(&mut view.draft.debounce)
                        .range(1..=255)
                        .speed(1)
                        .suffix(" ms"),
                );
                ui.label(
                    RichText::new("0x06 SET_DEBOUNCE")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::Debounce(view.draft.debounce),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- sleep timers
                setting_label(
                    ui,
                    "tempo de suspensão (sleeptime)",
                    &view,
                    &SettingKnob::SleepTime(SleepTime::vendor_default()),
                );
                ui.horizontal_wrapped(|ui| {
                    for (label, field) in [
                        ("BT", &mut view.draft.sleep.time_bt),
                        ("2.4G", &mut view.draft.sleep.time_24),
                        ("repouso BT", &mut view.draft.sleep.deep_bt),
                        ("repouso 2.4G", &mut view.draft.sleep.deep_24),
                    ] {
                        ui.label(RichText::new(label).small().color(p.text_muted));
                        ui.add(
                            egui::DragValue::new(field)
                                .range(1..=65_535)
                                .speed(1)
                                .suffix(" min"),
                        );
                    }
                });
                ui.label(
                    RichText::new("0x11 SET_SLEEPTIME")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::SleepTime(view.draft.sleep.clone()),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- auto OS
                setting_label(ui, "auto-OS", &view, &SettingKnob::AutoOs(false));
                ui.checkbox(&mut view.draft.auto_os, "ligado");
                ui.label(
                    RichText::new("0x17 SET_AUTOOS")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::AutoOs(view.draft.auto_os),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- KB option
                setting_label(
                    ui,
                    "KB option",
                    &view,
                    &SettingKnob::KbOption(settings::default_kboption()),
                );
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("SO").small().color(p.text_muted));
                        for (os, text) in [
                            (Os::Win, "Win"),
                            (Os::Mac, "Mac"),
                            (Os::Ios, "iOS"),
                            (Os::Android, "Android"),
                        ] {
                            ui.selectable_value(&mut view.draft.kboption.system, os, text);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Fn").small().color(p.text_muted));
                        ui.add(
                            egui::DragValue::new(&mut view.draft.kboption.fn_index).range(0..=3),
                        );
                        ui.checkbox(&mut view.draft.kboption.anti_mistouch, "anti-mistouch");
                        ui.checkbox(&mut view.draft.kboption.wasd_swap, "WASD swap");
                        ui.label(RichText::new("RT").small().color(p.text_muted));
                        let mut rt = view.draft.kboption.rt_stab;
                        egui::ComboBox::from_id_salt("settings-rt")
                            .selected_text(format!("{rt} ms"))
                            .show_ui(ui, |ui| {
                                for ms in [0u8, 25, 50, 75, 100, 125] {
                                    if ui
                                        .selectable_value(&mut rt, ms, format!("{ms} ms"))
                                        .clicked()
                                    {
                                        view.draft.kboption.rt_stab = ms;
                                    }
                                }
                            });
                    });
                });
                ui.label(
                    RichText::new("0x09 SET_KBOPTION")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::KbOption(view.draft.kboption.clone()),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();
            });

        ui.add_space(6.0);
        if view.source == Source::Capture {
            ui.label(
                RichText::new(
                    "os valores acima são um exemplo local (fixture), não uma leitura desta \
                     placa; a escrita em demo só simula.",
                )
                .small()
                .color(p.warn),
            );
        }
        if !view.read_any() {
            ui.label(
                RichText::new("nada lido ainda: use \"Ler ajustes\" antes de escrever.")
                    .small()
                    .color(p.warn),
            );
        }
        for reason in &view.unsupported {
            ui.label(
                RichText::new(format!("recusado · {reason}"))
                    .small()
                    .color(p.warn),
            );
        }
        setting_outcome_ui(ui, &theme, self.pages.settings.last_setting.as_ref());

        self.pages.settings.settings_view = Some(view);
        if read_clicked {
            self.read_settings_board();
        }
        if let Some(knob) = action {
            if self.job.is_some() {
                self.note(false, "espere a leitura atual terminar");
            } else {
                self.open_confirm_for_setting(knob);
            }
        }
    }
}

impl SettingsPage {
    /// The page's one entry point. The shell hands over the frame, the page
    /// draws from its own state, and the shell gets back an optional action.
    ///
    /// The state is swapped into the shell for the duration so the existing
    /// `impl GuiApp` body sees `self.pages.settings` without a second borrow;
    /// it is swapped back before returning, so the page ends up owning the
    /// state again.
    pub(crate) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut GuiApp,
    ) -> Option<Action> {
        std::mem::swap(&mut app.pages.settings, self);
        app.settings_tab(ui);
        std::mem::swap(&mut app.pages.settings, self);
        None
    }
}
