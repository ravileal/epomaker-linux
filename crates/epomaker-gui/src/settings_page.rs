//! The Settings screen: profile, debounce, sleep, auto-OS and KB option.

#[allow(unused_imports)]
use rust_i18n::t;

use crate::prelude::*;
use crate::profile_presets;
use crate::qualitative;

/// Teto do temporizador em minutos: o fio carrega segundos num u16 (65.535 s),
/// então 1092 min é o maior valor que ainda cabe — e 0 significa "nunca".
pub const SLEEP_MINUTES_MAX: u16 = u16::MAX / 60;

/// O que o cartão `Upgrade` diz sobre o firmware: o modelo não publica uma
/// leitura de versão, e nenhuma foi provada na bancada. A frase é a resposta,
/// não um placeholder.
pub const FIRMWARE_NOT_PUBLISHED: &str = "não publicado pelo modelo";
/// Por que a linha de firmware não traz um número.
pub const FIRMWARE_ABSENT_REASON: &str = "o modelo não publica uma leitura de versão de firmware e \
     nenhuma foi provada na bancada; a linha não inventa um número";
/// Por que `Verificar atualizações` está desabilitado.
pub const UPDATE_CHECK_DISABLED: &str = "indisponível: este app não tem canal de atualização \
     publicado — a versão é a que foi compilada";
/// Por que `Atualizar firmware` está desabilitado.
pub const FIRMWARE_UPGRADE_REFUSED: &str = "desabilitado por risco: um erro na gravação deixa a \
     placa sem firmware (brick); nenhuma atualização foi provada";

/// Localized form of [`FIRMWARE_NOT_PUBLISHED`] for the screen.
pub fn firmware_not_published() -> String {
    t!("settings.firmware.not_published").into_owned()
}

/// Localized form of [`FIRMWARE_ABSENT_REASON`] for the screen.
pub fn firmware_absent_reason() -> String {
    t!("settings.firmware.absent_reason").into_owned()
}

/// Localized form of [`UPDATE_CHECK_DISABLED`] for the screen.
pub fn update_check_disabled() -> String {
    t!("settings.firmware.update_check_disabled").into_owned()
}

/// Localized form of [`FIRMWARE_UPGRADE_REFUSED`] for the screen.
pub fn firmware_upgrade_refused() -> String {
    t!("settings.firmware.upgrade_refused").into_owned()
}

/// Layout measurements the module's own tests read back from the last painted
/// frame: the two opening cards, the table's right edge, the action cell and
/// the two startup-switch tracks. Thread-local so a page painted on one test
/// thread never sees another test's numbers.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SettingsLayoutProbe {
    pub(crate) left_card: Option<Rect>,
    pub(crate) right_card: Option<Rect>,
    pub(crate) table_right: f32,
    pub(crate) action_right: f32,
    pub(crate) switch_right: [f32; 2],
}

#[cfg(test)]
thread_local! {
    pub(crate) static SETTINGS_LAYOUT: std::cell::RefCell<SettingsLayoutProbe> =
        std::cell::RefCell::new(SettingsLayoutProbe::default());
}

#[cfg(test)]
pub(crate) fn reset_layout_probe() {
    SETTINGS_LAYOUT.with(|probe| *probe.borrow_mut() = SettingsLayoutProbe::default());
}

#[cfg(test)]
pub(crate) fn layout_probe() -> SettingsLayoutProbe {
    SETTINGS_LAYOUT.with(|probe| *probe.borrow())
}

/// The four keyboard settings, loaded and drafted the same way as the mouse.
#[derive(Clone, Debug)]
pub(crate) struct SettingValues {
    pub(crate) profile: u8,
    pub(crate) debounce: u8,
    pub(crate) sleep: SleepTime,
    pub(crate) auto_os: bool,
    pub(crate) kboption: KbOption,
    /// Report rate, gen2 only; `None` = not read yet.
    pub(crate) rate: Option<royuan_codec::read::ReportRate>,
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
            rate: Some(royuan_codec::read::ReportRate::Hz1000),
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
            rate: None,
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
            report_rate: self.rate,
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
        if let Some(value) = snapshot.report_rate {
            self.rate = Some(value);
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
            (SettingKnob::ReportRate(_), SettingValue::Rate(rate)) => self.rate = Some(*rate),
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
    /// Filtro da tabela de parâmetros genéricos (vazio = todos).
    pub(crate) field_filter: String,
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
        SettingKind::ReportRate => snapshot.report_rate.map(SettingValue::Rate),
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
        (SettingKind::ReportRate, SettingValue::Rate(rate)) => snapshot.report_rate = Some(*rate),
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
            field_filter: String::new(),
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
            field_filter: String::new(),
        }
    }

    pub(crate) fn before(&self, knob: &SettingKnob) -> Option<SettingValue> {
        setting_snapshot_value(&self.loaded, knob.kind())
    }

    /// The draft as a named schema: **every** field the model reads and writes.
    ///
    /// This is what the global save stores — nothing is left out because the
    /// per-area card did not expose it (sleep and KB option in particular).
    pub(crate) fn schema_draft(&self) -> crate::localschemas::SchemaDraft {
        crate::localschemas::SchemaDraft {
            profile: self.draft.profile,
            debounce: self.draft.debounce,
            sleep: self.draft.sleep.clone(),
            auto_os: self.draft.auto_os,
            kboption: self.draft.kboption.clone(),
            report_rate: self.draft.rate.map(|rate| rate.index()),
        }
    }

    pub(crate) fn read_any(&self) -> bool {
        use settings::SettingKind;
        [
            SettingKind::Profile,
            SettingKind::Debounce,
            SettingKind::Sleep,
            SettingKind::AutoOs,
            SettingKind::KbOption,
            SettingKind::ReportRate,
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
pub(crate) fn setting_write_allowed(
    view: &SettingsView,
    knob: &SettingKnob,
    base_enabled: bool,
) -> bool {
    base_enabled && view.before(knob).is_some() && !view.refused.contains(&knob.kind())
}

/// A representative knob for one kind: only to ask the codec for the family's
/// GET/SET opcodes, never to build a write.
fn sample_knob(kind: settings::SettingKind) -> SettingKnob {
    use settings::SettingKind;
    match kind {
        SettingKind::Profile => SettingKnob::Profile(0),
        SettingKind::Debounce => SettingKnob::Debounce(8),
        SettingKind::Sleep => SettingKnob::SleepTime(SleepTime::vendor_default()),
        SettingKind::AutoOs => SettingKnob::AutoOs(true),
        SettingKind::KbOption => SettingKnob::KbOption(settings::default_kboption()),
        SettingKind::ReportRate => SettingKnob::ReportRate(royuan_codec::read::ReportRate::Hz1000),
    }
}

/// One row of the generic parameter table: a field the model **already** reads
/// and writes, its unit/range and the codec's frame names.
///
/// The six rows are exactly [`settings::SettingKind`]; the table cannot grow a
/// field the model does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SettingFieldSpec {
    pub(crate) kind: settings::SettingKind,
    pub(crate) field: &'static str,
    pub(crate) range: &'static str,
    pub(crate) note: &'static str,
}

/// Every field the Settings model carries, in the order the tab shows them.
pub(crate) const SETTING_FIELDS: [SettingFieldSpec; 6] = [
    SettingFieldSpec {
        kind: settings::SettingKind::Profile,
        field: "perfil ativo",
        range: "0..=7 (exibido 1..=perfis do modelo)",
        note: "perfil do keymap",
    },
    SettingFieldSpec {
        kind: settings::SettingKind::Debounce,
        field: "debounce",
        range: "1..=255 ms · teto do modelo quando publicado",
        note: "tempo de debounce",
    },
    SettingFieldSpec {
        kind: settings::SettingKind::Sleep,
        field: "sleeptime",
        range: "quatro temporizadores em min",
        note: "BT/2.4G, normal e repouso",
    },
    SettingFieldSpec {
        kind: settings::SettingKind::AutoOs,
        field: "auto-OS",
        range: "ligado/desligado",
        note: "troca de SO automática",
    },
    SettingFieldSpec {
        kind: settings::SettingKind::KbOption,
        field: "KB option",
        range: "OS · Fn 0..=3 · anti · RT · WASD",
        note: "bloco de opções",
    },
    SettingFieldSpec {
        kind: settings::SettingKind::ReportRate,
        field: "report rate",
        range: "índices 0..=6 (Hz da família)",
        note: "gen2 apenas",
    },
];

/// Localized (field, range, note) for one canonical spec, for the screen.
pub(crate) fn setting_field_localized(spec: &SettingFieldSpec) -> (String, String, String) {
    use settings::SettingKind;
    match spec.kind {
        SettingKind::Profile => (
            t!("settings.field.profile_active").into_owned(),
            t!("settings.fields.profile_range").into_owned(),
            t!("settings.fields.profile_note").into_owned(),
        ),
        SettingKind::Debounce => (
            t!("mouse.field.debounce").into_owned(),
            t!("settings.fields.debounce_range").into_owned(),
            t!("settings.fields.debounce_note").into_owned(),
        ),
        SettingKind::Sleep => (
            t!("settings.field.sleeptime").into_owned(),
            t!("settings.fields.sleep_range").into_owned(),
            t!("settings.fields.sleep_note").into_owned(),
        ),
        SettingKind::AutoOs => (
            t!("settings.field.auto_os").into_owned(),
            t!("settings.fields.auto_os_range").into_owned(),
            t!("settings.fields.auto_os_note").into_owned(),
        ),
        SettingKind::KbOption => (
            t!("settings.field.kb_option").into_owned(),
            t!("settings.fields.kb_range").into_owned(),
            t!("settings.fields.kb_note").into_owned(),
        ),
        SettingKind::ReportRate => (
            t!("settings.field.report_rate").into_owned(),
            t!("settings.fields.rate_range").into_owned(),
            t!("settings.fields.rate_note").into_owned(),
        ),
    }
}

/// The fields whose name, range or note contain `filter`, case-insensitively.
/// An empty filter returns every field, never none. The filter also matches
/// the localized texts, so an English search finds the same rows.
pub(crate) fn setting_fields(filter: &str) -> Vec<&'static SettingFieldSpec> {
    let needle = filter.trim().to_lowercase();
    SETTING_FIELDS
        .iter()
        .filter(|spec| {
            if needle.is_empty() {
                return true;
            }
            let (field, range, note) = setting_field_localized(spec);
            spec.field.to_lowercase().contains(&needle)
                || spec.range.to_lowercase().contains(&needle)
                || spec.note.to_lowercase().contains(&needle)
                || field.to_lowercase().contains(&needle)
                || range.to_lowercase().contains(&needle)
                || note.to_lowercase().contains(&needle)
        })
        .collect()
}

/// Widths the settings rows reserve per column, in one place.
///
/// The vendor table has four cells: the name, the controls, the protocol
/// opcode and the action button. egui's `Grid` gives every cell the whole row
/// width unless the cell caps itself, so the long label ("report rate do
/// teclado (Keyboard report rate) · antes: … · exemplo local") used to push the
/// opcode and the `Simular` button past the right edge, where they were
/// clipped to `0x03 SE…` and `Sim…`. The caps live here and every row is built
/// from them, so the sum can never exceed the usable width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SettingsRowWidths {
    pub label: f32,
    pub controls: f32,
    pub opcode: f32,
    pub action: f32,
    /// True when the label cell has no room for the source tag and the long
    /// title, and the row prints the short form instead.
    pub short_label: bool,
    /// The diagnostic gate: the opcode column and the "antes/tag" suffix are
    /// drawn only when this is on.
    pub debug: bool,
}

/// Width reserved for the action cell: the `Simular`/`Escrever` button plus
/// its padding, with room for the word itself at the button size.
pub(crate) const SETTING_ACTION_WIDTH: f32 = 112.0;
/// Width reserved for the opcode cell: the longest code the rows print
/// (`0x11 SET_SLEEPTIME`) in monospace at the small size, plus a hair.
pub(crate) const SETTING_OPCODE_WIDTH: f32 = 150.0;
/// The longest opcode text the settings table prints.
pub(crate) const LONGEST_SETTING_OPCODE: &str = "0x11 SET_SLEEPTIME";
/// The grid's horizontal spacing between two cells.
pub(crate) const SETTING_COLUMN_GAP: f32 = 16.0;
/// Monospace glyphs advance ~0.62 em against the proportional 0.58.
const MONO_ADVANCE: f32 = 0.62;
/// The small size the opcode and label cells use.
const SETTING_TEXT_SIZE: f32 = 12.0;

/// Width the opcode cell needs for `code`, with the same estimator the rest of
/// the widgets use.
pub(crate) fn opcode_width(code: &str) -> f32 {
    code.chars().count() as f32 * SETTING_TEXT_SIZE * MONO_ADVANCE + 4.0
}

/// Split the row's usable width into the four cells, never past `available`.
///
/// The action and opcode cells are fixed: a button that is not fully painted
/// is the bug, so it gets its width first and the label and controls share the
/// rest. When the rest is narrow the label goes short (no source tag, no
/// parenthetical) instead of overflowing.
pub(crate) fn settings_row_widths(available: f32, debug: bool) -> SettingsRowWidths {
    let available = if available.is_finite() {
        available.max(0.0)
    } else {
        0.0
    };
    let opcode = if debug {
        SETTING_OPCODE_WIDTH.max(opcode_width(LONGEST_SETTING_OPCODE).ceil())
    } else {
        0.0
    };
    let columns = if debug { 4 } else { 3 };
    let gaps = (columns - 1) as f32;
    let rest = (available - SETTING_ACTION_WIDTH - opcode - SETTING_COLUMN_GAP * gaps).max(0.0);
    let short_label = rest < 520.0;
    let label_floor = if short_label { 150.0 } else { 220.0 };
    let label = (rest * 0.38).clamp(label_floor, 360.0).min(rest);
    SettingsRowWidths {
        label,
        controls: (rest - label).max(0.0),
        opcode,
        action: SETTING_ACTION_WIDTH,
        short_label,
        debug,
    }
}

/// The label cell's text: the full form carries the source tag, the short one
/// drops the tag and the parenthetical title so the row keeps its height.
pub(crate) fn setting_row_label(title: &str, before: &str, tag: &str, short: bool) -> String {
    if short {
        let short_title = title.split(" (").next().unwrap_or(title).trim();
        t!(
            "settings.row_label.short",
            short = short_title,
            before = before
        )
        .into_owned()
    } else {
        t!(
            "settings.row_label.full",
            title = title,
            before = before,
            tag = tag
        )
        .into_owned()
    }
}

impl SettingsRowWidths {
    /// A grid cell pinned to `width`, whatever it holds: the minimum widens a
    /// short label back to the full column, so the striped row and the action
    /// reach the card edge instead of collapsing to the text width.
    fn cell(
        &self,
        ui: &mut egui::Ui,
        width: f32,
        align: Align,
        add: impl FnOnce(&mut egui::Ui),
    ) -> Rect {
        let width = width.max(1.0);
        ui.vertical(|ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            if align == Align::Max {
                ui.with_layout(Layout::top_down(Align::Max), add);
            } else {
                add(ui);
            }
        })
        .response
        .rect
    }

    /// A settings row's name plus the value it had when read.
    pub(crate) fn label_cell(
        &self,
        ui: &mut egui::Ui,
        title: &str,
        view: &SettingsView,
        knob: &SettingKnob,
    ) {
        let before = setting_before_text(view, knob);
        let tag = if view.source == Source::Capture {
            t!("magnetic.pill.fixture").into_owned()
        } else if view.before(knob).is_some() {
            t!("common.read_from_board").into_owned()
        } else {
            t!("common.not_read").into_owned()
        };
        let text = if self.debug {
            setting_row_label(title, &before, &tag, self.short_label)
        } else {
            // Clean product row: the control's own name, without the read
            // state and the local-example tag.
            title.split(" (").next().unwrap_or(title).trim().to_string()
        };
        self.cell(ui, self.label, Align::Min, |ui| {
            ui.add(egui::Label::new(RichText::new(text).small().strong()).wrap());
        });
    }

    /// The editable controls of the row, wrapped inside their column.
    pub(crate) fn controls_cell(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
        self.cell(ui, self.controls, Align::Min, add);
    }

    /// The protocol opcode of the row, never wider than its column. In the
    /// clean UI the column is zero-width and nothing is painted.
    pub(crate) fn opcode(&self, ui: &mut egui::Ui, color: Color32, code: &str) {
        if !self.debug {
            return;
        }
        self.cell(ui, self.opcode, Align::Min, |ui| {
            ui.label(RichText::new(code).monospace().small().color(color));
        });
    }

    pub(crate) fn write_cell(
        &self,
        ui: &mut egui::Ui,
        view: &SettingsView,
        knob: SettingKnob,
        enabled: bool,
        dry: bool,
        action: &mut Option<SettingKnob>,
    ) {
        let enabled = setting_write_allowed(view, &knob, enabled);
        let label = if dry {
            t!("mouse.write_simulate").into_owned()
        } else {
            t!("mouse.write_write").into_owned()
        };
        let hover = if view.before(&knob).is_none() {
            t!("settings.write_cell.unread_hover").into_owned()
        } else if dry {
            t!("mouse.write_hover_dry").into_owned()
        } else {
            t!("settings.write_cell.write_hover").into_owned()
        };
        let mut clicked = false;
        let _cell = self.cell(ui, self.action, Align::Max, |ui| {
            // The label never wraps: a two-line "Simula/r" is the same defect
            // as a clipped "Sim…", only harder to notice.
            clicked = ui
                .add_enabled(
                    enabled,
                    egui::Button::new(label)
                        .min_size(Vec2::new((self.action - 8.0).max(72.0), 24.0))
                        .wrap_mode(egui::TextWrapMode::Extend),
                )
                .on_disabled_hover_text(hover)
                .clicked();
        });
        #[cfg(test)]
        SETTINGS_LAYOUT.with(|probe| {
            let mut probe = probe.borrow_mut();
            probe.action_right = probe.action_right.max(_cell.right());
        });
        if clicked {
            *action = Some(knob);
        }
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
        RichText::new(
            t!(
                "settings.outcome.last_write_line",
                field = plan.knob.field_name()
            )
            .into_owned(),
        )
        .small()
        .color(p.text_muted),
    );
    ui.label(RichText::new(plan.knob.label()).small());
    match &outcome.verdict {
        Verdict::Simulated => {
            ui.label(
                RichText::new(t!("keyboard.write.simulated").into_owned())
                    .color(p.accent_text),
            );
            ui.label(RichText::new(plan.header_hex()).monospace().small());
        }
        Verdict::Landed => {
            ui.label(
                RichText::new(
                    t!(
                        "settings.outcome.read_back_line",
                        value = outcome
                            .read_back
                            .as_ref()
                            .map(SettingValue::label)
                            .unwrap_or_default()
                    )
                    .into_owned(),
                )
                .color(p.ok),
            );
        }
        Verdict::Mismatch(mismatch) => {
            let (expected, got) = (&mismatch.expected, &mismatch.got);
            ui.label(
                RichText::new(t!("keyboard.write.mismatch_title").into_owned())
                    .strong()
                    .color(p.danger),
            );
            ui.label(
                RichText::new(
                    t!(
                        "settings.outcome.mismatch_line",
                        expected = expected,
                        got = got
                    )
                    .into_owned(),
                )
                    .monospace()
                    .small(),
            );
        }
        Verdict::Canceled => {
            ui.label(
                RichText::new(t!("common.canceled_nothing_confirmed").into_owned())
                    .color(p.warn),
            );
        }
        Verdict::Failed(error) => {
            ui.label(
                RichText::new(t!("common.failed", error = error).into_owned())
                    .color(p.danger),
            );
        }
    }
}

pub(crate) struct SettingsPage {
    pub(crate) settings_view: Option<SettingsView>,
    pub(crate) last_setting: Option<(SettingPlan, SettingOutcome)>,
    /// Last read of the two CH585 sleep timers.
    pub(crate) sleep_values: Option<crate::mouse_sleep::MouseSleepValues>,
    /// Last sleep write (or dry-run) and its plan.
    pub(crate) last_sleep: Option<(
        crate::mouse_sleep::SleepOutcome,
        crate::mouse_sleep::MouseSleepPlan,
    )>,
    /// Draft minutes for each channel, edited locally until written.
    pub(crate) sleep_24_seconds: u16,
    pub(crate) sleep_bt_seconds: u16,
    /// Which named preset the operator last picked.
    pub(crate) preset_choice: Option<&'static str>,
    /// Last simulated preset plan (dry-run), for the frames card.
    pub(crate) preset_preview: Option<Vec<(SettingPlan, SettingOutcome)>>,
    /// Cached catalogue family guess for the selected pair (the registry
    /// reparse is expensive, so it is not done every frame).
    pub(crate) family_guess: Option<((u16, u16), profile_presets::FamilyGuess)>,
    /// Cached switch/travel/OS guess for the selected pair, same reason.
    pub(crate) profile_guess: Option<((u16, u16), profile_presets::DetectedProfile)>,
    /// Cached `polling_hz` range for the selected pair.
    pub(crate) rates_cache: Option<((u16, u16), Vec<royuan_codec::read::ReportRate>)>,
    /// O painel de conexão (função 0x0E) dentro da aba.
    pub(crate) wireless: crate::wireless_page::WirelessPanel,
}

impl Default for SettingsPage {
    fn default() -> Self {
        Self {
            settings_view: None,
            last_setting: None,
            sleep_values: None,
            last_sleep: None,
            sleep_24_seconds: 0,
            sleep_bt_seconds: 0,
            preset_choice: None,
            preset_preview: None,
            family_guess: None,
            profile_guess: None,
            rates_cache: None,
            wireless: crate::wireless_page::WirelessPanel::default(),
        }
    }
}

impl GuiApp {
    /// The family the Settings tab uses: the device scan's answer, else the
    /// catalogue's auto-detection. `None` when the pair is ambiguous or unknown.
    pub(crate) fn effective_royuan_family(
        &self,
        board: &BoardInfo,
    ) -> Option<royuan_codec::Family> {
        board.family_key.and_then(royuan_family).or_else(|| {
            self.cached_family_guess(board.vendor_id, board.product_id)
                .royuan()
        })
    }

    /// The catalogue's family guess for a pair, computed once per pair. The
    /// embedded registry reparse is not something to do every repaint.
    pub(crate) fn cached_family_guess(
        &self,
        vendor_id: u16,
        product_id: u16,
    ) -> profile_presets::FamilyGuess {
        if let Some((pair, guess)) = &self.pages.settings.family_guess {
            if *pair == (vendor_id, product_id) {
                return guess.clone();
            }
        }
        profile_presets::auto_detect_family(vendor_id, product_id)
    }

    /// Cache the guess after a render that computed it.
    pub(crate) fn remember_family_guess(
        &mut self,
        vendor_id: u16,
        product_id: u16,
        guess: profile_presets::FamilyGuess,
    ) {
        self.pages.settings.family_guess = Some(((vendor_id, product_id), guess));
    }

    /// The catalogue's switch/travel/OS guess for a pair, computed once per
    /// pair (same registry reparse cost as the family guess).
    pub(crate) fn cached_detected_profile(
        &mut self,
        vendor_id: u16,
        product_id: u16,
    ) -> profile_presets::DetectedProfile {
        if let Some((pair, profile)) = &self.pages.settings.profile_guess {
            if *pair == (vendor_id, product_id) {
                return profile.clone();
            }
        }
        let profile = profile_presets::auto_detect_profile(vendor_id, product_id);
        self.pages.settings.profile_guess = Some(((vendor_id, product_id), profile.clone()));
        profile
    }

    /// The catalogue's `polling_hz` range for a pair, computed once per pair.
    pub(crate) fn cached_rates(
        &mut self,
        vendor_id: u16,
        product_id: u16,
    ) -> Vec<royuan_codec::read::ReportRate> {
        if let Some((pair, rates)) = &self.pages.settings.rates_cache {
            if *pair == (vendor_id, product_id) {
                return rates.clone();
            }
        }
        let rates = settings::rates_for_pair(vendor_id, product_id);
        self.pages.settings.rates_cache = Some(((vendor_id, product_id), rates.clone()));
        rates
    }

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
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let Some(family) = self.effective_royuan_family(&board) else {
            self.note(
                false,
                t!("settings.read.family_unavailable").into_owned(),
            );
            return;
        };
        self.ensure_settings_view();
        if self.is_demo() {
            self.note(true, t!("settings.read.demo_note").into_owned());
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Settings(session::read_settings(vid, pid, family)));
        });
        if let Err(error) =
            self.start(t!("settings.read.status").into_owned(), rx)
        {
            self.note(false, error);
        }
    }
    pub(crate) fn open_confirm_for_setting(&mut self, knob: SettingKnob) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let Some(family) = self.effective_royuan_family(&board) else {
            self.note(
                false,
                t!("settings.read.family_unavailable_short").into_owned(),
            );
            return;
        };
        let Some(view) = self.pages.settings.settings_view.as_ref() else {
            self.note(false, t!("settings.open.open_tab_first_note").into_owned());
            return;
        };
        let Some(before) = view.before(&knob) else {
            self.note(
                false,
                t!(
                    "settings.open.unread_block_note",
                    field = knob.field_name()
                )
                .into_owned(),
            );
            return;
        };
        if view.refused.contains(&knob.kind()) {
            self.note(
                false,
                t!(
                    "settings.open.echo_block_note",
                    field = knob.field_name()
                )
                .into_owned(),
            );
            return;
        }
        if before == settings::expected_value(&knob) {
            self.note(
                true,
                t!(
                    "settings.open.already_value_note",
                    field = knob.field_name()
                )
                .into_owned(),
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
                // `立即应用到键盘`: o modo imediato só envia depois que o plano
                // validou E os portões (dry-run/avançado/job) responderam; o
                // portão continua sendo o mesmo `execute_setting_write`.
                let decision = crate::local_save::apply_decision(
                    self.pages.localsettings.apply_mode,
                    plan.dry_run,
                    self.advanced,
                    self.job.is_some(),
                );
                if decision == crate::local_save::ApplyDecision::SendAfterValidation {
                    self.note(true, decision.line());
                    self.execute_setting_write(plan);
                    return;
                }
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Setting(plan.clone()),
                    confirm_view_setting(&plan),
                ));
            }
            Err(error) => self.note(
                false,
                t!("wireless.plan.cannot_write", error = error).into_owned(),
            ),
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
            self.publish_refusal(crate::notice::Domain::Settings, &refusal);
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = settings::execute(&mut writeflow::NullIo, &accepted);
            let field = plan.knob.field_name();
            self.pages.settings.last_setting = Some((plan, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Settings,
                0,
                t!("settings.write.plan_built_notice", field = field).into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_setting(&accepted).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::SettingWritten(result));
        });
        if let Err(error) =
            self.start(t!("settings.write.sending_status").into_owned(), rx)
        {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Settings,
                error,
            ));
        }
    }

    /// Execute a profile preset: every changed field, one frame each, in order.
    pub(crate) fn execute_setting_batch(&mut self, plans: Vec<SettingPlan>) {
        if plans.is_empty() {
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Settings,
                0,
                t!("settings.preset.already_current").into_owned(),
            ));
            return;
        }
        let board = self.board();
        let dry_run = plans.iter().any(|plan| plan.dry_run);
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Setting,
            dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Settings, &refusal);
            return;
        }
        if dry_run {
            let results: Vec<(SettingPlan, SettingOutcome)> = plans
                .iter()
                .map(|plan| {
                    let outcome =
                        settings::execute(&mut writeflow::NullIo, &plan.clone().confirm());
                    (plan.clone(), outcome)
                })
                .collect();
            let frames = results.len();
            self.pages.settings.preset_preview = Some(results);
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Settings,
                frames,
                t!(
                    "settings.preset.mounted_notice",
                    frames = frames
                )
                .into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut results = Vec::new();
            for plan in plans {
                match session::write_setting(&plan.clone().confirm()) {
                    Ok(outcome) => results.push((plan, outcome)),
                    Err(error) => {
                        let _ = tx.send(Msg::SettingBatchWritten(Err(error)));
                        return;
                    }
                }
            }
            let _ = tx.send(Msg::SettingBatchWritten(Ok(results)));
        });
        if let Err(error) =
            self.start(t!("settings.preset.sending_status").into_owned(), rx)
        {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Settings,
                error,
            ));
        }
    }

    /// The one button of the named schemas: the whole schema as one
    /// `SettingBatch` through the same dialog and the same
    /// [`Self::execute_setting_batch`] a preset uses.
    ///
    /// Only fields whose value differs from what the tab read become plans, and
    /// each plan carries the read-back `before` — a field the board refused to
    /// read stays locked, exactly like a single-field write.
    pub(crate) fn apply_named_schema_to_board(
        &mut self,
        name: &str,
        schema: &crate::localschemas::SchemaDraft,
    ) {
        let Some(board) = self.board() else {
            self.note(false, t!("settings.schema.no_board_note").into_owned());
            return;
        };
        let (vendor_id, product_id) = (board.vendor_id, board.product_id);
        let model = board.model.clone();
        let family = self.effective_royuan_family(&board);
        let Some(family) = family else {
            self.note(
                false,
                t!("settings.schema.family_unpublished_note").into_owned(),
            );
            return;
        };
        let allowed_rates = self.cached_rates(vendor_id, product_id);
        let Some(view) = self.pages.settings.settings_view.as_ref() else {
            self.note(
                false,
                t!("settings.schema.read_first_note").into_owned(),
            );
            return;
        };
        let current = &view.draft;
        let mut knobs = Vec::new();
        if current.profile != schema.profile {
            knobs.push(SettingKnob::Profile(schema.profile));
        }
        if current.debounce != schema.debounce {
            knobs.push(SettingKnob::Debounce(schema.debounce));
        }
        if current.sleep != schema.sleep {
            knobs.push(SettingKnob::SleepTime(schema.sleep.clone()));
        }
        if current.auto_os != schema.auto_os {
            knobs.push(SettingKnob::AutoOs(schema.auto_os));
        }
        if current.kboption != schema.kboption {
            knobs.push(SettingKnob::KbOption(schema.kboption.clone()));
        }
        if let Some(index) = schema.report_rate {
            if let Some(rate) = royuan_codec::read::ReportRate::from_index(index) {
                if allowed_rates.contains(&rate) && current.rate != Some(rate) {
                    knobs.push(SettingKnob::ReportRate(rate));
                }
            }
        }
        if knobs.is_empty() {
            self.note(
                true,
                t!(
                    "settings.schema.already_read_note",
                    name = name
                )
                .into_owned(),
            );
            return;
        }
        let dry = self.dry_run || self.is_demo();
        let plans: Vec<SettingPlan> = knobs
            .iter()
            .filter_map(|knob| {
                SettingPlan::prepare(
                    vendor_id,
                    product_id,
                    model.clone(),
                    family,
                    knob.clone(),
                    view.before(knob),
                    dry,
                )
                .ok()
            })
            .collect();
        if plans.is_empty() {
            self.note(
                false,
                t!(
                    "settings.schema.refused_fields_note",
                    name = name
                )
                .into_owned(),
            );
            return;
        }
        let fields: Vec<String> = plans
            .iter()
            .map(|plan| plan.knob.field_name().to_string())
            .collect();
        if dry {
            self.note(
                true,
                t!(
                    "settings.schema.simulated_note",
                    name = name,
                    frames = plans.len(),
                    fields = fields.join(", ")
                )
                .into_owned(),
            );
            self.execute_setting_batch(plans);
        } else {
            self.confirm = Some(Confirmed::new(
                ConfirmAction::SettingBatch(plans.clone()),
                confirm_view_setting_batch(&plans),
            ));
        }
    }

    // -----------------------------------------------------------------------
    // Mouse sleep / standby (CH585)
    // -----------------------------------------------------------------------

    /// Read both sleep timers on a worker.
    pub(crate) fn read_mouse_sleep_board(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        if !board.is_mouse() {
            self.note(false, t!("settings.mouse_sleep.not_a_mouse_note").into_owned());
            return;
        }
        if self.is_demo() {
            self.note(true, t!("settings.mouse_sleep.demo_note").into_owned());
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::MouseSleep(session::read_mouse_sleep(vid, pid)));
        });
        if let Err(error) =
            self.start(t!("settings.mouse_sleep.read_status").into_owned(), rx)
        {
            self.note(false, error);
        }
    }

    /// Open the one confirmation for a sleep timer.
    pub(crate) fn open_confirm_for_sleep(
        &mut self,
        channel: crate::mouse_sleep::SleepChannel,
        seconds: u16,
    ) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        if !board.is_mouse() {
            self.note(
                false,
                t!("settings.mouse_sleep.not_a_mouse_note").into_owned(),
            );
            return;
        }
        let page = &self.pages.settings;
        let Some(values) = page.sleep_values.as_ref() else {
            self.note(
                false,
                t!(
                    "settings.mouse_sleep.read_first_note",
                    channel = channel.label_pt()
                )
                .into_owned(),
            );
            return;
        };
        let before = values.seconds(channel);
        if before == seconds {
            self.note(
                true,
                t!(
                    "settings.mouse_sleep.already_note",
                    channel = channel.label_pt(),
                    value = crate::mouse_sleep::label_seconds(seconds)
                )
                .into_owned(),
            );
            return;
        }
        let dry_run = self.dry_run || self.is_demo();
        match crate::mouse_sleep::MouseSleepPlan::prepare(
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            channel,
            seconds,
            Some(before),
            dry_run,
        ) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::MouseSleep(plan.clone()),
                    plan.confirm().view().clone(),
                ));
            }
            Err(error) => self.note(false, error),
        }
    }

    /// Run a confirmed sleep plan.
    pub(crate) fn execute_mouse_sleep_write(&mut self, plan: crate::mouse_sleep::MouseSleepPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Setting,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Settings, &refusal);
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = crate::mouse_sleep::execute(&mut writeflow::NullIo, &accepted);
            self.pages.settings.last_sleep = Some((outcome, plan));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Settings,
                0,
                t!("settings.mouse_sleep.plan_built_notice").into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::MouseSleepWritten(session::write_mouse_sleep(
                &accepted,
            )));
        });
        if let Err(error) =
            self.start(t!("settings.mouse_sleep.sending_status").into_owned(), rx)
        {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Settings,
                error,
            ));
        }
    }

    /// The Settings body for a CH585 mouse: two timer rows, dry-run by default.
    pub(crate) fn mouse_sleep_section(&mut self, ui: &mut egui::Ui, board: &BoardInfo) {
        let theme = self.theme;
        let p = theme.palette;
        ui.horizontal(|ui| {
            widgets::pill(ui, &theme, "CH585", PillTone::Info);
            widgets::pill(
                ui,
                &theme,
                &t!("settings.mouse_sleep.unproven_pill").into_owned(),
                PillTone::Warn,
            );
            if self.dry_run {
                widgets::pill(
                    ui,
                    &theme,
                    &t!("localsettings.pill_dry_run_default").into_owned(),
                    PillTone::Info,
                );
            }
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(
                t!(
                    "settings.mouse_sleep.intro_line",
                    model = board.model.clone()
                )
                .into_owned(),
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(theme.spacing.md);

        if !self.advanced {
            ui.label(
                RichText::new(t!("settings.mouse_sleep.gated_note").into_owned())
                .small()
                .color(p.warn),
            );
            return;
        }

        let job_busy = self.job.is_some();
        let demo = self.is_demo();
        let dry_run = self.dry_run;
        let sleep_bounds = self
            .board()
            .and_then(|board| board.mouse)
            .and_then(|info| info.sleep);
        let mut read_clicked = false;
        let mut write: Option<(crate::mouse_sleep::SleepChannel, u16)> = None;
        {
            let page = &mut self.pages.settings;
            widgets::card(
                ui,
                &theme,
                &t!("settings.mouse_sleep.card_title").into_owned(),
                Some("0x06/0x07 SET · 0x86/0x87 GET"),
                |ui| {
                    ui.horizontal(|ui| {
                        read_clicked = ui
                            .add_enabled(
                                !job_busy && !demo,
                                egui::Button::new(
                                    t!("settings.mouse_sleep.read_button").into_owned(),
                                ),
                            )
                            .on_disabled_hover_text(
                                t!("settings.mouse_sleep.read_hover").into_owned(),
                            )
                            .clicked();
                        match &page.sleep_values {
                            Some(values) => {
                                ui.label(
                                    RichText::new(
                                        t!(
                                            "settings.mouse_sleep.read_line",
                                            wireless = values.label(
                                                crate::mouse_sleep::SleepChannel::Wireless
                                            ),
                                            bt = values.label(
                                                crate::mouse_sleep::SleepChannel::Bluetooth
                                            )
                                        )
                                        .into_owned(),
                                    )
                                    .small()
                                    .color(p.text_muted),
                                );
                            }
                            None => {
                                ui.label(
                                    RichText::new(
                                        t!("settings.mouse_sleep.nothing_read_yet").into_owned(),
                                    )
                                    .small()
                                    .color(p.warn),
                                );
                            }
                        }
                    });
                    ui.add_space(theme.spacing.sm);
                    for channel in [
                        crate::mouse_sleep::SleepChannel::Wireless,
                        crate::mouse_sleep::SleepChannel::Bluetooth,
                    ] {
                        let bounds = match channel {
                            crate::mouse_sleep::SleepChannel::Wireless => {
                                sleep_bounds.and_then(|bounds| bounds.wireless)
                            }
                            crate::mouse_sleep::SleepChannel::Bluetooth => {
                                sleep_bounds.and_then(|bounds| bounds.bluetooth)
                            }
                        };
                        let editor = crate::mouse_sleep::SleepEditor::for_model(bounds);
                        let seconds = match channel {
                            crate::mouse_sleep::SleepChannel::Wireless => {
                                &mut page.sleep_24_seconds
                            }
                            crate::mouse_sleep::SleepChannel::Bluetooth => {
                                &mut page.sleep_bt_seconds
                            }
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(channel.label_pt())
                                    .small()
                                    .color(p.text_muted),
                            );
                            let response = ui.add(
                                egui::DragValue::new(seconds)
                                    .range(editor.min..=editor.max)
                                    .speed(1)
                                    .suffix(" s"),
                            );
                            if response.changed() {
                                *seconds = editor.clamp(*seconds);
                            }
                            ui.label(
                                RichText::new(crate::mouse_sleep::label_seconds(*seconds))
                                    .monospace()
                                    .small()
                                    .color(p.text_faint),
                            );
                            let ready = page.sleep_values.is_some() && !job_busy;
                            let label = if dry_run {
                                t!("mouse.write_simulate").into_owned()
                            } else {
                                t!("mouse.write_write").into_owned()
                            };
                            if ui
                                .add_enabled(ready, egui::Button::new(label))
                                .on_disabled_hover_text(
                                    t!("settings.mouse_sleep.read_first_hover").into_owned(),
                                )
                                .clicked()
                            {
                                write = Some((channel, editor.clamp(*seconds)));
                            }
                        });
                        ui.label(
                            RichText::new(editor.range_line())
                                .size(theme.type_scale.micro)
                                .color(p.text_faint),
                        );
                    }
                    ui.add_space(theme.spacing.xs);
                    ui.label(
                        RichText::new(t!("settings.mouse_sleep.frame_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                },
            );
        }
        if read_clicked {
            self.read_mouse_sleep_board();
        }
        if let Some((channel, seconds)) = write {
            self.open_confirm_for_sleep(channel, seconds);
        }
        if let Some((outcome, plan)) = &self.pages.settings.last_sleep {
            ui.add_space(theme.spacing.sm);
            ui.label(
                RichText::new(
                    t!(
                        "settings.mouse_sleep.last_line",
                        channel = plan.channel.label_pt(),
                        seconds = plan.seconds,
                        verdict = match &outcome.verdict {
                            Verdict::Simulated => {
                                t!("settings.mouse_sleep.verdict_simulated").into_owned()
                            }
                            Verdict::Landed => {
                                t!("settings.mouse_sleep.verdict_landed").into_owned()
                            }
                            Verdict::Mismatch(mismatch) => t!(
                                "settings.mouse_sleep.verdict_mismatch",
                                expected = mismatch.expected.clone(),
                                got = mismatch.got.clone()
                            )
                            .into_owned(),
                            Verdict::Canceled => {
                                t!("settings.mouse_sleep.verdict_canceled").into_owned()
                            }
                            Verdict::Failed(error) => {
                                t!("common.failed", error = error).into_owned()
                            }
                        }
                    )
                    .into_owned(),
                )
                .small()
                .color(p.text_muted),
            );
        }
    }

    /// O cartão `Upgrade`: a versão deste build, a versão de firmware que a
    /// placa publica (ou a ausência declarada) e os dois botões do original.
    ///
    /// Nenhum dos dois botões atualiza de verdade: o app não tem canal de
    /// atualização, e um caminho de gravação de firmware errado deixa a placa
    /// sem firmware. Os dois ficam desabilitados com o motivo à vista, ao lado
    /// do botão, não só no tooltip.
    pub(crate) fn upgrade_card(&mut self, ui: &mut egui::Ui, board: &BoardInfo) {
        let theme = self.theme;
        let p = theme.palette;
        let limits = crate::model_limits::for_pair(board.vendor_id, board.product_id);
        widgets::card(
            ui,
            &theme,
            &t!("settings.upgrade.title").into_owned(),
            Some(&t!("settings.upgrade.subtitle").into_owned()),
            |ui| {
                // Two label/value rows, each pinned to the card's inner
                // width: the note under the firmware line wraps inside its
                // own column instead of widening the card into its neighbour.
                let inner = ui.available_width();
                let label_w = (inner * 0.34).clamp(96.0, 150.0);
                let gap = 12.0;
                let value_w = (inner - label_w - gap).max(80.0);
                let detail_row = |ui: &mut egui::Ui,
                                      label: &str,
                                      value: RichText,
                                      note: Option<(String, Color32)>| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.vertical(|ui| {
                            ui.set_min_width(label_w);
                            ui.set_max_width(label_w);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(label)
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                )
                                .wrap(),
                            );
                        });
                        ui.add_space(gap);
                        ui.vertical(|ui| {
                            ui.set_min_width(value_w);
                            ui.set_max_width(value_w);
                            ui.add(egui::Label::new(value).wrap());
                            if let Some((text, color)) = note {
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(text)
                                            .size(theme.type_scale.micro)
                                            .color(color),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    });
                };
                detail_row(
                    ui,
                    &t!("about.row.app_version").into_owned(),
                    RichText::new(env!("CARGO_PKG_VERSION"))
                        .family(FontFamily::Monospace)
                        .size(theme.type_scale.mono)
                        .color(p.text),
                    Some((
                        t!("settings.upgrade.app_note").into_owned(),
                        p.text_faint,
                    )),
                );
                ui.add_space(theme.spacing.xs);
                detail_row(
                    ui,
                    &t!("about.row.firmware_version").into_owned(),
                    RichText::new(firmware_not_published())
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    Some((firmware_absent_reason(), p.text_faint)),
                );
                ui.add_space(theme.spacing.xs);
                // O motivo fica ao lado do botão, na mesma linha: um botão
                // cinza sem explicação é o que a auditoria apontou.
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled(
                        false,
                        egui::Button::new(t!("settings.upgrade.check_button").into_owned()),
                    )
                    .on_disabled_hover_text(update_check_disabled());
                    ui.add(
                        egui::Label::new(
                            RichText::new(update_check_disabled())
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        )
                        .wrap(),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled(
                        false,
                        egui::Button::new(t!("settings.upgrade.firmware_button").into_owned()),
                    )
                    .on_disabled_hover_text(firmware_upgrade_refused());
                    ui.add(
                        egui::Label::new(
                            RichText::new(firmware_upgrade_refused())
                                .size(theme.type_scale.micro)
                                .color(p.warn),
                        )
                        .wrap(),
                    );
                });
                if self.debug {
                    ui.add_space(theme.spacing.xs);
                    ui.label(
                        RichText::new(
                            t!(
                                "settings.upgrade.debug_line",
                                model = board.model.clone(),
                                source = limits
                                    .map(|limits| limits.source_localized())
                                    .unwrap_or_else(|| {
                                        t!(
                                            "settings.upgrade.model_unlisted_block"
                                        )
                                        .into_owned()
                                    }),
                                profiles = self.profile_count().count,
                                debounce_max = limits
                                    .map(|limits| limits.key_debounce_max)
                                    .unwrap_or(255)
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                }
            },
        );
    }

    /// O cartão `Opções de inicialização`, movido do Sobre: os dois switches do
    /// original, com rótulo curto à esquerda e o estado no próprio controle.
    pub(crate) fn startup_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let system = &mut self.system;
        let mut autostart = system.autostart;
        let mut minimize = system.minimize_on_close;
        let auto_tip = match &system.autostart_path {
            Some(path) => t!(
                "settings.startup.autostart_path_tip",
                path = path.display().to_string()
            )
            .into_owned(),
            None => t!("settings.startup.no_config_dir_tip").into_owned(),
        };
        let mut autostart_changed = false;
        let mut minimize_changed = false;
        widgets::card(
            ui,
            &theme,
            &t!("settings.startup.title").into_owned(),
            Some(&t!("settings.startup.subtitle").into_owned()),
            |ui| {
                // Duas linhas de largura total: rótulo à esquerda (com wrap) e
                // o trilho do switch encostado à direita, para as duas bordas
                // direitas caírem no mesmo x.
                let row_width = ui.available_width();
                let switch_w = widgets::estimate_width("", theme.type_scale.small)
                    + 4.0
                    + theme.spacing.sm
                    + 34.0;
                let gap = 12.0;
                let label_w = (row_width - switch_w - gap).max(80.0);
                let switch_row = |ui: &mut egui::Ui,
                                      value: &mut bool,
                                      label: &str,
                                      tip: &str,
                                      _index: usize|
                 -> bool {
                    let before = *value;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.vertical(|ui| {
                            ui.set_min_width(label_w);
                            ui.set_max_width(label_w);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(label)
                                        .size(theme.type_scale.small)
                                        .family(FontFamily::Name(theme.fonts.strong.into())),
                                )
                                .wrap(),
                            );
                        });
                        ui.add_space(gap);
                        let used = label_w + gap;
                        ui.add_space((row_width - used - switch_w).max(0.0));
                        let response = widgets::switch(ui, &theme, value, "").on_hover_text(tip);
                        #[cfg(not(test))]
                        let _ = &response;
                        #[cfg(test)]
                        SETTINGS_LAYOUT.with(|probe| {
                            probe.borrow_mut().switch_right[_index] = response.rect.right();
                        });
                    });
                    *value != before
                };
                autostart_changed = ui
                    .push_id("startup-autostart", |ui| {
                        switch_row(
                            ui,
                            &mut autostart,
                            &t!("settings.startup.autostart_label").into_owned(),
                            &auto_tip,
                            0,
                        )
                    })
                    .inner;
                ui.add_space(theme.spacing.sm);
                minimize_changed = ui
                    .push_id("startup-minimize", |ui| {
                        switch_row(
                            ui,
                            &mut minimize,
                            &t!("settings.startup.minimize_label").into_owned(),
                            &crate::sysmenu::tray_absent(),
                            1,
                        )
                    })
                    .inner;
                if self.system.save_error.is_some() || self.system.last.is_some() {
                    ui.add_space(theme.spacing.xs);
                }
            },
        );
        if autostart_changed {
            let _ = self.system.set_autostart(autostart);
        }
        if minimize_changed {
            let _ = self.system.set_minimize_on_close(minimize);
        }
        if let Some(error) = &self.system.save_error {
            ui.label(
                RichText::new(
                    t!("about.system.switch_not_saved", error = error).into_owned(),
                )
                    .size(theme.type_scale.micro)
                    .color(p.danger),
            );
        }
        if let Some((ok, text)) = &self.system.last {
            ui.label(
                RichText::new(text)
                    .size(theme.type_scale.micro)
                    .color(if *ok { p.text_muted } else { p.danger }),
            );
        }
    }

    pub(crate) fn settings_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = self.debug;
        if debug {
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
                RichText::new(t!("settings.tab.debug_intro").into_owned())
                .small()
                .color(p.text_muted),
            );
            ui.add_space(4.0);
        }

        let Some(board) = self.board() else {
            ui.label(
                RichText::new(t!("common.no_board_selected").into_owned())
                    .color(p.text_muted),
            );
            return;
        };
        // O cartão Upgrade e os dois switches da sessão abrem a aba, como no
        // original: são leitura e preferência local, não escrita na placa, então
        // não ficam atrás do switch "avançado".
        // Como no original: Upgrade à esquerda, opções de inicialização à
        // direita, na mesma faixa — a tabela de ajustes começa mais acima.
        // Cada coluna tem a própria largura e um gutter de 24 px: o cartão
        // esquerdo não mede mais que a coluna, então não invade o direito.
        let total_width = ui.available_width();
        let gutter = 24.0;
        let column_width = ((total_width - gutter) / 2.0).max(1.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let _left = ui
                .vertical(|ui| {
                    ui.set_min_width(column_width);
                    ui.set_max_width(column_width);
                    self.upgrade_card(ui, &board);
                })
                .response
                .rect;
            ui.add_space(gutter);
            let _right = ui
                .vertical(|ui| {
                    ui.set_min_width(column_width);
                    ui.set_max_width(column_width);
                    self.startup_card(ui);
                })
                .response
                .rect;
            #[cfg(test)]
            SETTINGS_LAYOUT.with(|probe| {
                let mut probe = probe.borrow_mut();
                probe.left_card = Some(_left);
                probe.right_card = Some(_right);
            });
        });
        ui.add_space(theme.spacing.md);
        if board.is_mouse() {
            self.mouse_sleep_section(ui, &board);
            return;
        }
        let detected = self.cached_family_guess(board.vendor_id, board.product_id);
        self.remember_family_guess(board.vendor_id, board.product_id, detected.clone());
        let family = board
            .family_key
            .and_then(royuan_family)
            .or_else(|| detected.royuan());
        let Some(family) = family else {
            ui.label(
                RichText::new(
                    t!(
                        "settings.tab.unsupported_family_line",
                        reason = detected.reason.clone()
                    )
                    .into_owned(),
                )
                .color(p.warn),
            );
            return;
        };
        if !self.advanced {
            // A tabela lê e edita o rascunho sem o switch; o que fica atrás dele
            // é a escrita, como no original, que abre a tela pronta.
            ui.horizontal(|ui| {
                widgets::pill(
                    ui,
                    &theme,
                    &t!("mouse.read_only_pill").into_owned(),
                    PillTone::Muted,
                )
                .on_hover_text(t!("settings.tab.read_only_hover").into_owned());
            });
            ui.add_space(6.0);
        }

        self.ensure_settings_view();
        let Some(mut view) = self.pages.settings.settings_view.take() else {
            return;
        };
        let mut read_clicked = false;
        let mut action: Option<SettingKnob> = None;
        let dry = self.dry_run || self.is_demo();
        // A leitura é livre; a escrita é o que fica atrás do switch.
        let can_write = self.advanced && view.read_any() && self.job.is_none();

        ui.horizontal(|ui| {
            read_clicked = ui
                .add_enabled(
                    self.job.is_none() && !self.is_demo(),
                    egui::Button::new(t!("settings.tab.read_button").into_owned()),
                )
                .on_disabled_hover_text(if !debug {
                    t!("settings.tab.read_disabled_clean").into_owned()
                } else if self.is_demo() {
                    t!("settings.tab.read_disabled_demo_debug").into_owned()
                } else {
                    t!("settings.tab.read_disabled_debug").into_owned()
                })
                .clicked();
            let (source, loaded) = match (&view.source, view.read_any()) {
                (Source::Device, true) => {
                    (t!("settings.tab.source_board").into_owned(), true)
                }
                (Source::Device, false) => ("—".to_string(), false),
                (Source::Capture, _) => {
                    (t!("settings.tab.source_fixture").into_owned(), true)
                }
            };
            if debug {
                ui.label(
                    RichText::new(
                        t!("settings.tab.source_line", source = source).into_owned(),
                    )
                        .small()
                        .color(if loaded { p.text_muted } else { p.warn }),
                );
                if self.is_demo() {
                    ui.label(
                        RichText::new(t!("settings.tab.demo_note").into_owned())
                            .small()
                            .color(p.warn),
                    );
                }
            }
        });

        ui.add_space(4.0);
        let allowed_rates = self.cached_rates(board.vendor_id, board.product_id);
        let rate_supported = family == royuan_codec::Family::Gen2;
        let profile_total = self.profile_count().count;
        // Os três limites que o bloco do modelo publica; sem bloco, a faixa
        // larga do fornecedor continua valendo.
        let limits = crate::model_limits::for_pair(board.vendor_id, board.product_id);
        let debounce_max = limits.map(|limits| limits.key_debounce_max).unwrap_or(255);
        let debounce_range = 1..=debounce_max.max(1);
        let system_switch = limits.map(|limits| limits.system_switch).unwrap_or(true);
        // One row width map for the whole table: every cell caps itself, so the
        // opcode and the action button keep their column at 1440 and at 1024.
        // O fundo zebrado e a coluna de ação vão até 24 px da borda direita do
        // card: a largura da tabela é a útil menos essa margem, não a largura
        // que o conteúdo curto pediria.
        let table_width = (ui.available_width() - 24.0).max(1.0);
        let widths = settings_row_widths(table_width, self.debug);
        #[cfg(test)]
        SETTINGS_LAYOUT.with(|probe| {
            probe.borrow_mut().table_right = ui.cursor().left() + table_width;
        });
        egui::Grid::new("settings-ajustes")
            .num_columns(if self.debug { 4 } else { 3 })
            .striped(true)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                // --- profile
                widths.label_cell(
                    ui,
                    &t!("settings.field.profile_active").into_owned(),
                    &view,
                    &SettingKnob::Profile(0),
                );
                widths.controls_cell(ui, |ui| {
                    let mut shown = i32::from(view.draft.profile) + 1;
                    if ui
                        .add(
                            egui::DragValue::new(&mut shown)
                                .range(1..=i32::from(profile_total))
                                .speed(1)
                                .prefix(t!("mouse.profile_prefix").into_owned()),
                        )
                        .changed()
                    {
                        view.draft.profile =
                            (shown - 1).clamp(0, i32::from(profile_total) - 1) as u8;
                    }
                    if profile_total >= 3 {
                        if let Some(picked) = qualitative::buttons(
                            ui,
                            &qualitative::profile_scale_for(profile_total),
                            view.draft.profile,
                        ) {
                            view.draft.profile = picked.min(profile_total - 1);
                        }
                    }
                });
                widths.opcode(ui, p.text_muted, "0x04 SET_PROFILE");
                widths.write_cell(
                    ui,
                    &view,
                    SettingKnob::Profile(view.draft.profile),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- Key Response Time (debounce)
                widths.label_cell(
                    ui,
                    &t!("settings.row.debounce_title").into_owned(),
                    &view,
                    &SettingKnob::Debounce(0),
                );
                widths.controls_cell(ui, |ui| {
                    ui.add(
                        egui::DragValue::new(&mut view.draft.debounce)
                            .range(debounce_range.clone())
                            .speed(1)
                            .suffix(" ms"),
                    );
                    if let Some(picked) = qualitative::buttons(
                        ui,
                        &qualitative::debounce_scale_for(debounce_max),
                        view.draft.debounce,
                    ) {
                        view.draft.debounce = picked;
                    }
                    if debounce_max < 255 {
                        ui.label(
                            RichText::new(
                                t!(
                                    "settings.row.debounce_ceiling_line",
                                    max = debounce_max
                                )
                                .into_owned(),
                            )
                                .size(theme.type_scale.micro)
                                .color(p.text_faint),
                        );
                    }
                });
                widths.opcode(ui, p.text_muted, "0x06 SET_DEBOUNCE");
                widths.write_cell(
                    ui,
                    &view,
                    SettingKnob::Debounce(view.draft.debounce),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- tempo de suspensão (sleeptime)
                widths.label_cell(
                    ui,
                    &t!("settings.row.sleep_title").into_owned(),
                    &view,
                    &SettingKnob::SleepTime(SleepTime::vendor_default()),
                );
                widths.controls_cell(ui, |ui| {
                    // Dois pares por linha, cada rótulo colado ao seu campo:
                    // o quarto par não cai sozinho na linha de baixo sem nome.
                    let sleep = &mut view.draft.sleep;
                    let pair = |ui: &mut egui::Ui, label: &str, field: &mut u16| {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [92.0, 18.0],
                                egui::Label::new(
                                    RichText::new(label).small().color(p.text_muted),
                                )
                                .truncate(),
                            );
                            ui.add_sized(
                                [86.0, 20.0],
                                egui::DragValue::new(field)
                                    .range(0..=SLEEP_MINUTES_MAX)
                                    .speed(1)
                                    .suffix(" min"),
                            );
                        });
                    };
                    pair(
                        ui,
                        &t!("settings.sleep_pair.bt_normal").into_owned(),
                        &mut sleep.time_bt,
                    );
                    pair(
                        ui,
                        &t!("settings.sleep_pair.wireless_normal").into_owned(),
                        &mut sleep.time_24,
                    );
                    pair(
                        ui,
                        &t!("settings.sleep_pair.bt_rest").into_owned(),
                        &mut sleep.deep_bt,
                    );
                    pair(
                        ui,
                        &t!("settings.sleep_pair.wireless_rest").into_owned(),
                        &mut sleep.deep_24,
                    );
                    ui.label(
                        RichText::new(t!("settings.row.sleep_note").into_owned())
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                });
                widths.opcode(ui, p.text_muted, "0x11 SET_SLEEPTIME");
                widths.write_cell(
                    ui,
                    &view,
                    SettingKnob::SleepTime(view.draft.sleep.clone()),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- auto OS
                widths.label_cell(
                    ui,
                    &t!("settings.field.auto_os").into_owned(),
                    &view,
                    &SettingKnob::AutoOs(false),
                );
                widths.controls_cell(ui, |ui| {
                    let mut auto_os = view.draft.auto_os;
                    if widgets::switch(
                        ui,
                        &theme,
                        &mut auto_os,
                        &t!("common.on").into_owned(),
                    )
                    .changed()
                    {
                        view.draft.auto_os = auto_os;
                    }
                });
                widths.opcode(ui, p.text_muted, "0x17 SET_AUTOOS");
                widths.write_cell(
                    ui,
                    &view,
                    SettingKnob::AutoOs(view.draft.auto_os),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- KB option
                widths.label_cell(
                    ui,
                    &t!("settings.row.kb_title").into_owned(),
                    &view,
                    &SettingKnob::KbOption(settings::default_kboption()),
                );
                widths.controls_cell(ui, |ui| {
                    // "System" é o nome do fornecedor; o nosso vai entre
                    // parênteses. A troca por software só existe se o bloco do
                    // modelo a declarar — o HE65 V2 troca pelo atalho Fn.
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(t!("settings.row.system_label").into_owned())
                                .small()
                                .color(p.text_muted),
                        );
                        ui.add_enabled_ui(system_switch, |ui| {
                            for (os, text) in [
                                (Os::Win, "Win"),
                                (Os::Mac, "Mac"),
                                (Os::Ios, "iOS"),
                                (Os::Android, "Android"),
                            ] {
                                ui.selectable_value(&mut view.draft.kboption.system, os, text);
                            }
                        });
                    });
                    if !system_switch {
                        ui.label(
                            RichText::new(
                                t!("settings.system_switch_physical_hint").into_owned(),
                            )
                                .size(theme.type_scale.micro)
                                .color(p.warn),
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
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
                widths.opcode(ui, p.text_muted, "0x09 SET_KBOPTION");
                widths.write_cell(
                    ui,
                    &view,
                    SettingKnob::KbOption(view.draft.kboption.clone()),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- report rate (gen2 only; range from the registry)
                if rate_supported {
                    let candidate = view.draft.rate.or_else(|| allowed_rates.first().copied());
                    widths.label_cell(
                        ui,
                        &t!("settings.row.polling_title").into_owned(),
                        &view,
                        &SettingKnob::ReportRate(
                            candidate.unwrap_or(royuan_codec::read::ReportRate::Hz1000),
                        ),
                    );
                    if allowed_rates.is_empty() {
                        widths.controls_cell(ui, |ui| {
                            ui.label(
                                RichText::new(
                                    t!("settings.row.no_polling_range").into_owned(),
                                )
                                .small()
                                .color(p.warn),
                            );
                        });
                        widths.opcode(ui, p.text_muted, "0x03 SET_REPORT");
                        ui.label("");
                    } else {
                        let current = candidate.unwrap_or(allowed_rates[0]);
                        let mut chosen = current;
                        widths.controls_cell(ui, |ui| {
                        egui::ComboBox::from_id_salt("settings-report-rate")
                            .selected_text(format!("{} Hz", chosen.hz()))
                            .show_ui(ui, |ui| {
                                for rate in &allowed_rates {
                                    if ui
                                        .selectable_value(
                                            &mut chosen,
                                            *rate,
                                            format!("{} Hz", rate.hz()),
                                        )
                                        .clicked()
                                    {
                                        view.draft.rate = Some(*rate);
                                    }
                                }
                            });
                        // Atalho qualitativo sobre as taxas que o registro
                        // publica para o par: Baixa/Média/Alta mostram o Hz.
                        if let Some(scale) = qualitative::report_rate_scale(&allowed_rates) {
                            if let Some(picked) = qualitative::buttons(ui, &scale, chosen) {
                                chosen = picked;
                                view.draft.rate = Some(picked);
                            }
                        }
                        });
                        widths.opcode(ui, p.text_muted, "0x03 SET_REPORT");
                        let knob = SettingKnob::ReportRate(chosen);
                        widths.write_cell(ui, &view, knob, can_write, dry, &mut action);
                    }
                    ui.end_row();
                } else {
                    // yc500 has no report-rate command in its base class; the
                    // row says so instead of hiding the field.
                    widths.label_cell(
                        ui,
                        &t!("settings.row.polling_title").into_owned(),
                        &view,
                        &SettingKnob::ReportRate(royuan_codec::read::ReportRate::Hz1000),
                    );
                    widths.controls_cell(ui, |ui| {
                        ui.label(
                            RichText::new(t!("settings.row.yc500_no_report").into_owned())
                            .small()
                            .color(p.warn),
                        );
                    });
                    ui.label("");
                    ui.end_row();
                }
            });

        qualitative::note(ui, &theme);
        if debug {
            ui.add_space(theme.spacing.md);
            ui.label(
                RichText::new(
                    t!(
                        "settings.debug.family_line",
                        family = family.name(),
                        origin = if board.family_key.is_some() {
                            t!("settings.debug.family_from_scan").into_owned()
                        } else {
                            t!("settings.debug.family_from_catalogue").into_owned()
                        },
                        reason = detected.reason.clone()
                    )
                    .into_owned(),
                )
                .size(theme.type_scale.micro)
                .color(p.text_muted),
            );

            // --- auto-detecção: família, tipo de switch, travel e SO
            let detected_profile = self.cached_detected_profile(board.vendor_id, board.product_id);
            widgets::card(
                ui,
                &theme,
                &t!("settings.detect.title").into_owned(),
                Some(&t!("settings.detect.subtitle").into_owned()),
                |ui| {
                    egui::Grid::new("settings-detectados")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            let row = |ui: &mut egui::Ui, field: &str, value: &str, ok: bool| {
                                ui.label(
                                    RichText::new(field)
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                );
                                ui.label(
                                    RichText::new(value)
                                        .size(theme.type_scale.small)
                                        .color(if ok { p.text } else { p.warn }),
                                );
                                ui.end_row();
                            };
                            row(
                                ui,
                                &t!("light.row.family").into_owned(),
                                &detected_profile.family.reason,
                                detected_profile.family.slug.is_some(),
                            );
                            let switches = detected_profile.switches.describe();
                            row(
                                ui,
                                &t!("settings.detect.switch_type_label").into_owned(),
                                &switches,
                                detected_profile.switches.is_declared(),
                            );
                            let travel = detected_profile.travel.describe();
                            row(
                                ui,
                                &t!("settings.detect.travel_label").into_owned(),
                                &travel,
                                detected_profile.travel.is_declared(),
                            );
                            row(
                                ui,
                                &t!("settings.detect.os_label").into_owned(),
                                &detected_profile.os.reason,
                                true,
                            );
                        });
                    ui.label(
                    RichText::new(t!("settings.detect.note").into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
                },
            );
        }
        ui.add_space(theme.spacing.sm);

        // --- named presets: fill the draft, then plan/dry-run/write
        let mut load_preset: Option<&'static profile_presets::ProfilePreset> = None;
        let mut simulate_preset = false;
        let mut prepare_preset = false;
        let chosen_preset = self.pages.settings.preset_choice;
        widgets::card(
            ui,
            &theme,
            &t!("settings.presets.title").into_owned(),
            Some(&t!("settings.presets.subtitle").into_owned()),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for preset in profile_presets::PRESETS.iter() {
                        let selected = chosen_preset == Some(preset.name);
                        if ui
                            .selectable_label(selected, preset.name_localized())
                            .on_hover_text(preset.description_localized())
                            .clicked()
                        {
                            load_preset = Some(preset);
                        }
                    }
                });
                let Some(preset) = chosen_preset.and_then(profile_presets::preset) else {
                    ui.label(
                        RichText::new(t!("settings.presets.choose_note").into_owned())
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                    return;
                };
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(preset.description_localized())
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
                let knobs = profile_presets::preset_knobs(preset, &view.draft, &allowed_rates);
                if knobs.is_empty() {
                    ui.label(
                        RichText::new(t!("settings.presets.draft_already_note").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                    return;
                }
                egui::Grid::new("settings-preset-plan")
                    .num_columns(3)
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        for knob in &knobs {
                            ui.label(RichText::new(knob.field_name()).small());
                            ui.label(
                                RichText::new(
                                    view.before(knob)
                                        .map(|value| value.label())
                                        .unwrap_or_else(|| "—".to_string()),
                                )
                                .small()
                                .color(p.text_muted),
                            );
                            ui.label(
                                RichText::new(settings::expected_value(knob).label())
                                    .small()
                                    .color(p.accent_text),
                            );
                            ui.end_row();
                        }
                    });
                ui.add_space(theme.spacing.xs);
                ui.horizontal(|ui| {
                    if ui
                        .button(t!("settings.presets.simulate_button").into_owned())
                        .on_hover_text(t!("settings.presets.simulate_hover").into_owned())
                        .clicked()
                    {
                        simulate_preset = true;
                    }
                    let ready = self.job.is_none() && view.read_any();
                    let label = if dry {
                        t!("settings.presets.prepare_simulate_label").into_owned()
                    } else {
                        t!("settings.presets.prepare_label").into_owned()
                    };
                    if ui
                        .add_enabled(ready, egui::Button::new(label))
                        .on_disabled_hover_text(
                            t!("settings.presets.prepare_disabled_hover").into_owned(),
                        )
                        .clicked()
                    {
                        prepare_preset = true;
                    }
                });
            },
        );

        if let Some(preset) = load_preset {
            // Only the choice moves: the draft keeps the values read from the
            // board, so the plan below always compares real before → preset.
            self.pages.settings.preset_choice = Some(preset.name);
            self.pages.settings.preset_preview = None;
            self.note(
                true,
                t!(
                    "settings.presets.selected_note",
                    name = preset.name_localized()
                )
                .into_owned(),
            );
        }
        if simulate_preset || prepare_preset {
            if let Some(preset) = self
                .pages
                .settings
                .preset_choice
                .and_then(profile_presets::preset)
            {
                let knobs = profile_presets::preset_knobs(preset, &view.draft, &allowed_rates);
                let plans: Vec<SettingPlan> = knobs
                    .iter()
                    .filter_map(|knob| {
                        SettingPlan::prepare(
                            board.vendor_id,
                            board.product_id,
                            board.model.clone(),
                            family,
                            knob.clone(),
                            view.before(knob),
                            simulate_preset || dry,
                        )
                        .ok()
                    })
                    .collect();
                if simulate_preset {
                    self.execute_setting_batch(plans);
                } else if plans.is_empty() {
                    self.note(
                        true,
                        t!("settings.preset.already_current").into_owned(),
                    );
                } else {
                    self.confirm = Some(Confirmed::new(
                        ConfirmAction::SettingBatch(plans.clone()),
                        confirm_view_setting_batch(&plans),
                    ));
                }
            }
        }

        if let Some(preview) = &self.pages.settings.preset_preview {
            ui.add_space(theme.spacing.sm);
            widgets::card(
                ui,
                &theme,
                &t!("settings.preset_preview.title").into_owned(),
                Some(&t!("settings.preset_preview.subtitle").into_owned()),
                |ui| {
                    for (plan, outcome) in preview {
                        let verdict = match &outcome.verdict {
                            Verdict::Simulated => {
                                t!("settings.preset_preview.verdict_simulated").into_owned()
                            }
                            Verdict::Landed => {
                                t!("settings.preset_preview.verdict_landed").into_owned()
                            }
                            Verdict::Mismatch(mismatch) => t!(
                                "settings.preset_preview.verdict_mismatch",
                                expected = mismatch.expected.clone()
                            )
                            .into_owned(),
                            Verdict::Canceled => {
                                t!("settings.mouse_sleep.verdict_canceled").into_owned()
                            }
                            Verdict::Failed(error) => {
                                t!("common.failed", error = error).into_owned()
                            }
                        };
                        ui.label(
                            RichText::new(
                                t!(
                                    "settings.preset_preview.line",
                                    field = plan.knob.field_name(),
                                    before = plan
                                        .before
                                        .as_ref()
                                        .map(SettingValue::label)
                                        .unwrap_or_else(|| "—".to_string()),
                                    expected = settings::expected_value(&plan.knob).label(),
                                    verdict = verdict
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                },
            );
        }

        ui.add_space(6.0);
        self.wireless_card(ui, &board, family);

        if debug && view.source == Source::Capture {
            ui.label(
                RichText::new(t!("settings.tab.fixture_note").into_owned())
                .small()
                .color(p.warn),
            );
        }
        if !view.read_any() {
            ui.label(
                RichText::new(t!("settings.tab.unread_note").into_owned())
                    .small()
                    .color(p.warn),
            );
        }
        for reason in &view.unsupported {
            // The codec's refusal names the opcode it lacks; with the gate off
            // the row says the same thing without the wire name.
            ui.label(
                RichText::new(if debug {
                    t!("settings.tab.refused_debug_line", reason = reason).into_owned()
                } else {
                    t!("settings.tab.refused_clean_line").into_owned()
                })
                .small()
                .color(p.warn),
            );
        }

        // -------------------------- parâmetros genéricos (campos do modelo)
        // Reference table of the model's wire fields: diagnostic only.
        if debug {
        widgets::card(
            ui,
            &theme,
            &t!("settings.params.title").into_owned(),
            Some(&t!("settings.params.subtitle").into_owned()),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!("settings.params.filter_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut view.field_filter)
                            .hint_text(t!("settings.params.filter_hint").into_owned())
                            .desired_width(220.0),
                    );
                    ui.label(
                        RichText::new(
                            t!(
                                "settings.params.count_line",
                                shown = setting_fields(&view.field_filter).len(),
                                total = SETTING_FIELDS.len()
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                });
                ui.add_space(theme.spacing.xs);
                let rows = setting_fields(&view.field_filter);
                if rows.is_empty() {
                    ui.label(
                        RichText::new(t!("settings.params.empty_filter_note").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    return;
                }
                // GET/SET are the wire columns: with the gate off the table
                // lists the field, its range and whether it was read.
                let columns: Vec<String> = if debug {
                    vec![
                        t!("settings.params.col_field").into_owned(),
                        t!("settings.params.col_range").into_owned(),
                        "GET".to_string(),
                        "SET".to_string(),
                        t!("settings.params.col_state").into_owned(),
                    ]
                } else {
                    vec![
                        t!("settings.params.col_field").into_owned(),
                        t!("settings.params.col_range").into_owned(),
                        t!("settings.params.col_state").into_owned(),
                    ]
                };
                egui::Grid::new("settings-parametros")
                    .num_columns(columns.len())
                    .striped(true)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        for header in &columns {
                            ui.label(RichText::new(header).small().strong());
                        }
                        ui.end_row();
                        for spec in rows {
                            let knob = sample_knob(spec.kind);
                            let code = |opcode: Option<u8>| {
                                opcode
                                    .map(|op| format!("0x{op:02X}"))
                                    .unwrap_or_else(|| "—".to_string())
                            };
                            let (field_name, field_range, _) =
                                setting_field_localized(spec);
                            ui.label(
                                RichText::new(field_name).size(theme.type_scale.small),
                            );
                            ui.label(
                                RichText::new(field_range)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            );
                            if debug {
                                ui.label(
                                    RichText::new(code(knob.get_opcode(family)))
                                        .monospace()
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                );
                                ui.label(
                                    RichText::new(code(knob.set_opcode(family)))
                                        .monospace()
                                        .size(theme.type_scale.micro)
                                        .color(p.info),
                                );
                            }
                            let read = setting_snapshot_value(&view.loaded, spec.kind).is_some();
                            ui.label(
                                RichText::new(if read {
                                    t!("magnetic.table.read").into_owned()
                                } else {
                                    t!("common.not_read").into_owned()
                                })
                                    .size(theme.type_scale.micro)
                                    .color(if read { p.text } else { p.warn }),
                            );
                            ui.end_row();
                        }
                    });
                ui.label(
                    RichText::new(if debug {
                        t!("settings.params.footer_debug").into_owned()
                    } else {
                        t!("settings.params.footer_clean").into_owned()
                    })
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
            },
        );
        }
        ui.add_space(6.0);

        setting_outcome_ui(ui, &theme, self.pages.settings.last_setting.as_ref());

        self.pages.settings.settings_view = Some(view);
        if read_clicked {
            self.read_settings_board();
        }
        if let Some(knob) = action {
            if self.job.is_some() {
                self.note(false, t!("mouse.note_wait_reading").into_owned());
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
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, app: &mut GuiApp) -> Option<Action> {
        std::mem::swap(&mut app.pages.settings, self);
        app.settings_tab(ui);
        std::mem::swap(&mut app.pages.settings, self);
        None
    }
}

/// The settings table's widths, as numbers: no screenshot needed to know that
/// the opcode and the `Simular` button have their column.
#[cfg(test)]
mod row_width_tests {
    use super::*;

    /// Usable width of the Ajustes card: the 1440 window minus the sidebar and
    /// the card padding, and the 1024 window likewise.
    const WIDE: f32 = 1160.0;
    const NARROW: f32 = 740.0;

    /// Every opcode the table prints.
    const OPCODES: [&str; 6] = [
        "0x04 SET_PROFILE",
        "0x06 SET_DEBOUNCE",
        "0x11 SET_SLEEPTIME",
        "0x17 SET_AUTOOS",
        "0x09 SET_KBOPTION",
        "0x03 SET_REPORT",
    ];

    #[test]
    fn every_row_fits_its_cells_at_1440_and_at_1024() {
        for available in [WIDE, NARROW] {
            let widths = settings_row_widths(available, true);
            let total = widths.label
                + widths.controls
                + widths.opcode
                + widths.action
                + SETTING_COLUMN_GAP * 3.0;
            assert!(
                total <= available + 0.01,
                "{available}: células somam {total} ({widths:?})"
            );
            // The action cell paints an 88 px button; anything less cuts the
            // label to "Sim…".
            assert!(
                widths.action - 8.0 >= 88.0,
                "botão em {:.1} px: {widths:?}",
                widths.action - 8.0
            );
            // And the opcode text fits the column reserved for it.
            for code in OPCODES {
                assert!(
                    opcode_width(code) <= widths.opcode,
                    "{code} precisa de {:.1} px, coluna tem {:.1}",
                    opcode_width(code),
                    widths.opcode
                );
            }
            // Enough for a label and a control, or the row is a stub.
            assert!(widths.label >= 140.0, "{widths:?}");
            assert!(widths.controls >= 200.0, "{widths:?}");
        }
        assert!(!settings_row_widths(WIDE, true).short_label);
        assert!(settings_row_widths(NARROW, true).short_label);
    }

    #[test]
    fn the_short_label_keeps_the_value_and_drops_the_noise() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let title = "report rate do teclado (Keyboard report rate)";
        let full = setting_row_label(title, "1000 Hz", "exemplo local", false);
        assert!(full.contains("Keyboard report rate") && full.contains("exemplo local"));
        let short = setting_row_label(title, "1000 Hz", "exemplo local", true);
        assert!(!short.contains("Keyboard report rate"), "{short}");
        assert!(!short.contains("exemplo local"), "{short}");
        assert!(short.contains("1000 Hz"), "{short}");
        // Nothing in the short form is wider than the narrow label cell or
        // wider than one word, so it wraps instead of being clipped.
        let widths = settings_row_widths(NARROW, true);
        assert!(
            crate::widgets::estimate_width(&short, 12.0) <= widths.label * 2.0,
            "rótulo curto não cabe em duas linhas: {short}"
        );
        for word in short.split_whitespace() {
            assert!(
                crate::widgets::estimate_width(word, 12.0) <= widths.label,
                "palavra {word} não cabe em {:.1} px",
                widths.label
            );
        }
    }

    /// O cartão Upgrade nomeia a ausência do firmware e o risco do OTA; nada
    /// aqui promete uma atualização que não existe.
    #[test]
    fn the_upgrade_card_declares_the_absent_firmware_and_the_brick_risk() {
        assert_eq!(FIRMWARE_NOT_PUBLISHED, "não publicado pelo modelo");
        assert!(FIRMWARE_ABSENT_REASON.contains("não publica"));
        assert!(UPDATE_CHECK_DISABLED.contains("canal de atualização"));
        assert!(FIRMWARE_UPGRADE_REFUSED.contains("brick"));
        // Texto de produto: nem opcode, nem vocabulário de protocolo.
        for text in [
            FIRMWARE_NOT_PUBLISHED,
            FIRMWARE_ABSENT_REASON,
            UPDATE_CHECK_DISABLED,
            FIRMWARE_UPGRADE_REFUSED,
        ] {
            assert!(!text.contains("0x"), "{text}");
            assert!(!text.to_lowercase().contains("frame"), "{text}");
            assert!(!text.contains("workspace"), "{text}");
            assert!(!text.contains("DESIGN.md"), "{text}");
        }
    }

    /// O teto do sleep em minutos cabe nos 65.535 s que o fio carrega, e o 0
    /// continua significando "nunca dormir".
    #[test]
    fn the_sleep_row_caps_at_the_seconds_the_wire_can_carry() {
        assert_eq!(SLEEP_MINUTES_MAX, 1092);
        assert!(u32::from(SLEEP_MINUTES_MAX) * 60 <= u32::from(u16::MAX));
        assert!(
            (u32::from(SLEEP_MINUTES_MAX) + 1) * 60 > u32::from(u16::MAX),
            "1092 é o maior minuto que ainda cabe"
        );
    }

    /// O debounce usa o teto do bloco do modelo, e os atalhos ficam dentro
    /// dele: "Alta" nunca pede 20 ms num modelo que aceita 10.
    #[test]
    fn the_debounce_ceiling_comes_from_the_model_block() {
        let limits = crate::model_limits::for_pair(0x3151, 0x5030).expect("HE65 V2");
        assert_eq!(limits.debounce_range(), 1..=10);
        let scale = crate::qualitative::debounce_scale_for(limits.key_debounce_max);
        for point in &scale.points {
            assert!(
                limits.debounce_range().contains(&point.value),
                "atalho {} fora de 1..=10",
                point.value
            );
        }
        assert_eq!(scale.pick(crate::qualitative::Level::High), 10);
    }

    /// A collapsed or absurd width must not produce negative cells.
    #[test]
    fn a_width_that_is_not_a_width_still_yields_no_negative_cell() {
        for available in [f32::NEG_INFINITY, -10.0, 0.0, 100.0, f32::NAN] {
            let widths = settings_row_widths(available, true);
            for value in [widths.label, widths.controls, widths.opcode, widths.action] {
                assert!(value >= 0.0 && value.is_finite(), "{available}: {widths:?}");
            }
        }
    }
}

/// Layout proofs for the Ajustes opening band and the settings table: the
/// module paints itself inside a real egui context and reads back the rects it
/// drew, so a card that invades its neighbour or a table that stops short is a
/// failing assertion, not a screenshot someone has to squint at.
#[cfg(test)]
mod layout_tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct PaintedRect {
        rect: Rect,
        fill: Color32,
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
    fn the_cards_do_not_overlap_the_note_is_inside_and_the_table_reaches_the_edge() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut app = GuiApp::for_test();
        app.debug = false;
        let content_width = 1136.0;
        reset_layout_probe();
        let (texts, rects) = paint(&mut app, content_width, |app, ui| app.settings_tab(ui));
        let probe = layout_probe();

        // --- the two opening cards: no overlap, real gutter.
        let left = probe.left_card.expect("cartão Upgrade não foi desenhado");
        let right = probe
            .right_card
            .expect("cartão Opções de inicialização não foi desenhado");
        assert!(
            !left.intersects(right),
            "os cartões se sobrepõem: esquerdo {left:?}, direito {right:?}"
        );
        assert!(
            (right.left() - (left.right() + 24.0)).abs() <= 1.0,
            "gutter entre os cartões não é 24 px: {} -> {}",
            left.right(),
            right.left()
        );
        assert!(
            left.width() > content_width * 0.4 && right.width() > content_width * 0.4,
            "uma coluna ficou estreita demais: {} / {}",
            left.width(),
            right.width()
        );

        // --- the firmware note, whole, inside the left card.
        let (note_text, note_rect) = texts
            .iter()
            .find(|(text, _)| text.starts_with("o modelo não publica uma leitura de versão"))
            .expect("a nota do firmware não foi pintada");
        assert!(
            note_text.contains("nenhuma foi provada na bancada"),
            "a nota saiu truncada: {note_text:?}"
        );
        assert!(
            left.contains_rect(*note_rect),
            "a nota {note_rect:?} escapa do cartão esquerdo {left:?}"
        );

        // --- the zebra band and the action column reach the card's right edge.
        let p = app.theme.palette;
        let stripe_right = rects
            .iter()
            .filter(|r| {
                r.fill == p.surface_sunken && r.radius == 2 && r.rect.width() > content_width * 0.3
            })
            .map(|r| r.rect.right())
            .fold(f32::MIN, f32::max);
        assert!(
            stripe_right.is_finite(),
            "o fundo zebrado da tabela não foi pintado"
        );
        assert!(
            (content_width - stripe_right - 22.0).abs() <= 2.0,
            "a faixa zebrada termina em {stripe_right:.1}, a {:.1} px da borda",
            content_width - stripe_right
        );
        assert!(
            (probe.action_right - stripe_right).abs() <= 2.5,
            "a coluna de ação termina em {:.1} e a faixa em {stripe_right:.1}",
            probe.action_right
        );
        assert!(
            texts.iter().any(|(text, _)| text == "Simular"),
            "o botão Simular não foi pintado"
        );

        // --- the two startup switches end at the same x.
        assert!(
            probe.switch_right[0] > content_width * 0.5 && probe.switch_right[1] > content_width / 2.0,
            "os switches do cartão direito não foram medidos: {:?}",
            probe.switch_right
        );
        assert!(
            (probe.switch_right[0] - probe.switch_right[1]).abs() <= 0.5,
            "as bordas direitas dos switches diferem: {:.1} vs {:.1}",
            probe.switch_right[0],
            probe.switch_right[1]
        );
    }
}

#[cfg(test)]
mod copy_tests {
    /// A versão do app é a do build, não uma leitura da placa (essa tem a
    /// linha própria de firmware). A frase antiga não pode voltar.
    #[test]
    fn a_versao_do_app_e_a_compilada_neste_build() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use rust_i18n::t;
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let source = include_str!("settings_page.rs");
        assert!(!source.contains(&format!("somente leitura: é a {}", "versão deste build")));
        assert!(source.contains("settings.upgrade.app_note"));
        let resolved = t!("settings.upgrade.app_note");
        assert!(
            resolved.contains("somente leitura: versão compilada neste build"),
            "{resolved}"
        );
    }
}

#[cfg(test)]
mod pages_i18n_parity_tests {
    use rust_i18n::t;

    /// Every key this batch adds in `locales/pages.*.yml`: parity is pinned
    /// here because the batch's main file is the Settings page.
    const PAGES_KEYS: &[&str] = &[
        "about.card.intro",
        "about.card.title",
        "about.card.version_subtitle",
        "about.device.absent",
        "about.device.collection_label",
        "about.device.grid_origin_hid",
        "about.device.grid_origin_label",
        "about.device.interfaces_label",
        "about.device.model_label",
        "about.device.no_pair",
        "about.device.present",
        "about.device.records_ambiguous",
        "about.device.records_label",
        "about.device.state_label",
        "about.device.vid_pid_label",
        "about.device_card.subtitle",
        "about.device_card.title",
        "about.proven.bench_title",
        "about.proven.clean_1",
        "about.proven.clean_2",
        "about.proven.clean_3",
        "about.proven.clean_4",
        "about.proven.debug_1",
        "about.proven.debug_2",
        "about.proven.debug_3",
        "about.proven.debug_4",
        "about.proven.elsewhere_subtitle",
        "about.proven.elsewhere_title",
        "about.proven.pill_bench",
        "about.proven.this_board_subtitle",
        "about.proven.this_board_subtitle_debug",
        "about.proven.this_board_title",
        "about.row.app_version",
        "about.row.firmware_version",
        "about.row.interface",
        "about.row.palette",
        "about.row.palette_value_debug",
        "about.row.ui_font",
        "about.row.verified_path",
        "about.row.verified_path_value",
        "about.scope.account_name",
        "about.scope.account_reason",
        "about.scope.appearance_name",
        "about.scope.appearance_reason",
        "about.scope.recovery_name",
        "about.scope.recovery_reason_clean",
        "about.scope.recovery_reason_debug",
        "about.scope_card.subtitle",
        "about.scope_card.title",
        "about.scope_pill",
        "about.system.countdown_line",
        "about.system.factory_reset_button",
        "about.system.notifications_label",
        "about.system.notify_send_hover",
        "about.system.startup_note",
        "about.system.switch_not_saved",
        "about.system_card.subtitle",
        "about.system_card.title",
        "about.tagline",
        "about.unproven_card.subtitle",
        "about.unproven_card.title",
        "backup.block.demo",
        "backup.card.subtitle",
        "backup.card.title",
        "backup.empty_state",
        "backup.file_hint",
        "backup.file_label",
        "backup.first_frame_line",
        "backup.intro_clean",
        "backup.intro_debug",
        "backup.local_note",
        "backup.make_button",
        "backup.make_hover",
        "backup.open_local_button",
        "backup.preview_block.no_path",
        "backup.preview_file_line",
        "backup.preview_line",
        "backup.read_plan_button",
        "backup.refused.demo_clean",
        "backup.refused.demo_debug",
        "backup.refused.no_backend",
        "backup.refused.no_backend_board",
        "backup.restore_block.advanced",
        "backup.restore_block.demo",
        "backup.restore_block.no_writable",
        "backup.restore_button",
        "backup.restore_card.subtitle",
        "backup.restore_card.title",
        "backup.restore_hover",
        "backup.restore_result_heading",
        "backup.status.capturing",
        "backup.status.reading_file",
        "backup.status.restoring",
        "backup.summary_line",
        "backup.warning.advanced",
        "backup.warning.clean",
        "backup.written_line",
        "calibration.action.bad_values_hover",
        "calibration.action.button",
        "calibration.action.demo_clean_hover",
        "calibration.action.demo_debug_hover",
        "calibration.action.fixture_locked_note",
        "calibration.action.heading",
        "calibration.action.last_line",
        "calibration.action.last_sent",
        "calibration.action.last_simulated",
        "calibration.action.note_clean",
        "calibration.action.note_debug",
        "calibration.assistant_card.debug_note",
        "calibration.assistant_card.done_note",
        "calibration.assistant_card.fixture_locked_hover",
        "calibration.assistant_card.mark_fixture_hover",
        "calibration.assistant_card.mark_max_button",
        "calibration.assistant_card.mark_min_button",
        "calibration.assistant_card.max_sweep_button",
        "calibration.assistant_card.max_sweep_clean",
        "calibration.assistant_card.max_sweep_debug",
        "calibration.assistant_card.min_sweep_button",
        "calibration.assistant_card.pressed_button",
        "calibration.assistant_card.pressing_line",
        "calibration.assistant_card.release_clean",
        "calibration.assistant_card.release_debug",
        "calibration.assistant_card.restart_button",
        "calibration.assistant_card.subtitle_debug",
        "calibration.assistant_card.title",
        "calibration.confirm.command_label",
        "calibration.confirm.command_value",
        "calibration.confirm.cycle_label",
        "calibration.confirm.cycle_value",
        "calibration.confirm.fixture_note",
        "calibration.confirm.frame_caption",
        "calibration.confirm.frame_line",
        "calibration.confirm.frame_off",
        "calibration.confirm.frame_on",
        "calibration.confirm.hint",
        "calibration.confirm.send_frames_one",
        "calibration.confirm.send_frames_other",
        "calibration.confirm.title",
        "calibration.confirm.warning",
        "calibration.custom.family_clean",
        "calibration.custom.family_debug",
        "calibration.custom.non_yc500_error",
        "calibration.error.codec",
        "calibration.error.codec_opcode",
        "calibration.error.family_without_sweep",
        "calibration.error.no_mode_get",
        "calibration.kboption_read.demo_note",
        "calibration.kboption_read.family_clean",
        "calibration.kboption_read.family_debug",
        "calibration.kboption_read.status",
        "calibration.kind.max",
        "calibration.kind.min",
        "calibration.magnet.mode_label",
        "calibration.magnet.sending_status",
        "calibration.magnet.simulated_note",
        "calibration.magnet.stream_off_label",
        "calibration.magnet.stream_on_label",
        "calibration.magnet_confirm.gen2_note",
        "calibration.magnet_confirm.hint_readback",
        "calibration.magnet_confirm.hint_stream",
        "calibration.magnet_confirm.title",
        "calibration.magnet_confirm.warning",
        "calibration.outcome.sent_note",
        "calibration.outcome.simulated_note",
        "calibration.phase.done",
        "calibration.phase.idle",
        "calibration.phase.max_sweep",
        "calibration.phase.pressing",
        "calibration.phase.release",
        "calibration.plan.no_fields_error",
        "calibration.plan.not_started_note",
        "calibration.plan.out_of_range_error",
        "calibration.plan.read_first_note",
        "calibration.plan.sending_status",
        "calibration.preset.action_refused",
        "calibration.preset.family_clean",
        "calibration.preset.family_debug",
        "calibration.preset.hint_comfort",
        "calibration.preset.hint_gaming",
        "calibration.preset.hint_ultimate",
        "calibration.preset.rt_off",
        "calibration.preset.rt_on_unpublished",
        "calibration.preset.rt_value",
        "calibration.preset.scope_all",
        "calibration.preset.scope_wasd",
        "calibration.preset.summary_line",
        "calibration.presets_card.apply_button",
        "calibration.presets_card.custom_button",
        "calibration.presets_card.kb_block_line",
        "calibration.presets_card.mode_custom_line",
        "calibration.presets_card.no_kb_clean",
        "calibration.presets_card.no_kb_debug",
        "calibration.presets_card.origin_debug_note",
        "calibration.presets_card.read_rt_button",
        "calibration.presets_card.read_rt_hover",
        "calibration.presets_card.subtitle_debug",
        "calibration.presets_card.title",
        "calibration.progress.header_line",
        "calibration.progress.note",
        "calibration.progress.sending",
        "calibration.read.demo_note",
        "calibration.read.not_keyboard_clean",
        "calibration.read.not_keyboard_debug",
        "calibration.read.status",
        "calibration.read_course_button",
        "calibration.rt.family_clean",
        "calibration.rt.family_debug",
        "calibration.rt.flag_save_failed",
        "calibration.rt.invalid_error",
        "calibration.rt.non_gen2_clean",
        "calibration.rt.non_gen2_debug",
        "calibration.rt.read_first_error",
        "calibration.rt_card.anti_touch_hover",
        "calibration.rt_card.anti_touch_label",
        "calibration.rt_card.debug_note",
        "calibration.rt_card.rt_stab_label",
        "calibration.rt_card.send_button",
        "calibration.rt_card.send_hover",
        "calibration.rt_card.stream_debug_note",
        "calibration.rt_card.stream_label",
        "calibration.rt_card.stream_off_button",
        "calibration.rt_card.stream_off_hover_clean",
        "calibration.rt_card.stream_off_hover_debug",
        "calibration.rt_card.stream_on_button",
        "calibration.rt_card.stream_on_hover_clean",
        "calibration.rt_card.stream_on_hover_debug",
        "calibration.rt_card.subtitle_debug",
        "calibration.rt_card.title",
        "calibration.stage.done",
        "calibration.stage.idle",
        "calibration.stage.lit",
        "calibration.stage.settling",
        "calibration.tab.fixture_base_clean",
        "calibration.tab.fixture_debug_label",
        "calibration.tab.intro_clean",
        "calibration.tab.intro_debug",
        "calibration.tab.no_reading",
        "calibration.tab.no_values",
        "calibration.tab.not_keyboard",
        "calibration.tab.out_of_range_banner",
        "calibration.tab.read_demo_hover",
        "calibration.tab.reading_clean_line",
        "calibration.tab.reading_debug_line",
        "calibration.table.debug_ranges_line",
        "calibration.table.lift_header",
        "calibration.table.out_of_range_pill",
        "calibration.table.range_header",
        "calibration.table.travel_header",
        "calibration.trigger_lock_notice",
        "click_assist.bind.click",
        "click_assist.error.bind_refused",
        "click_assist.error.button_out_of_range",
        "click_assist.error.macro_id_out_of_range",
        "click_assist.error.macro_mode_out_of_range",
        "click_assist.error.macro_refused",
        "click_assist.recoil_pointer_clean",
        "click_assist.recoil_pointer_debug",
        "click_assist.side.left",
        "click_assist.side.right",
        "fn.empty.bench_note",
        "fn.empty.clean",
        "fn.empty.demo_measured_reason",
        "fn.empty.none_clean",
        "fn.empty.none_debug",
        "fn.empty.why_no_grid",
        "fn.error.hex_invalid",
        "fn.error.hex_odd_digits",
        "fn.error.image_size",
        "fn.error.missing_image",
        "fn.error.missing_name",
        "fn.error.missing_profile",
        "fn.error.name_refused",
        "fn.error.os_out_of_table",
        "fn.fixture_note",
        "fn.fixture_pill",
        "fn.gate.explanation_clean",
        "fn.gate.explanation_debug",
        "fn.gate.title",
        "fn.grid.header",
        "fn.grid.not_read_purpose_note",
        "fn.grid.position_header",
        "fn.grid.stats_line",
        "fn.intro_clean",
        "fn.intro_debug",
        "fn.measured_line",
        "fn.open_wakeup_button",
        "fn.read.demo_note_clean",
        "fn.read.demo_note_debug",
        "fn.read.demo_reason_clean",
        "fn.read.demo_reason_debug",
        "fn.read.no_board_note",
        "fn.read.no_family_reason",
        "fn.read.status",
        "fn.read.unsupported_note",
        "fn.read.unsupported_reason",
        "fn.read_button_clean",
        "fn.read_button_debug",
        "fn.read_disabled.demo_clean",
        "fn.read_disabled.demo_debug",
        "fn.read_disabled.needs_clean",
        "fn.read_disabled.needs_debug",
        "fn.read_only",
        "fn.save.fixture_refused",
        "fn.scheme.line",
        "fn.scheme.no_read_error",
        "fn.scheme.save_button",
        "fn.scheme.saved_notice",
        "fn.schemes_heading",
        "fn.store.create_failed",
        "fn.store.not_json",
        "fn.store.open_failed",
        "fn.store.rename_failed",
        "fn.store.root_not_list",
        "fn.store.serialize_failed",
        "fn.store.write_failed",
        "fn.wakeup_note",
        "fnpage.error.image_size",
        "fnpage.key.outside_block",
        "inputstats.button.unknown_label",
        "inputstats.jitter.needs_two_events",
        "inputstats.jitter.per_event",
        "keytest.card.subtitle",
        "keytest.card.title",
        "keytest.counters.apm_note",
        "keytest.counters.mode_line",
        "keytest.counters.subtitle",
        "keytest.counters.tested_keys",
        "keytest.counters.tested_line",
        "keytest.counters.title",
        "keytest.counters.total_actions",
        "keytest.intro",
        "keytest.listen_button",
        "keytest.lit_line",
        "keytest.pill_lit_now",
        "keytest.pill_tested",
        "keytest.reset_button",
        "keytest.reset_disabled_hover",
        "localsave.apply_mode.confirm",
        "localsave.apply_mode.immediate",
        "localsave.decision.busy",
        "localsave.decision.gated",
        "localsave.decision.needs_confirm",
        "localsave.decision.send_after_validation",
        "localsave.decision.simulated",
        "localsave.default_scheme_name",
        "localsave.save_failed_line",
        "localsave.save_method.auto",
        "localsave.save_method.manual",
        "localsave.saved_line",
        "localsave.unsaved_prompt",
        "localschemas.draft.field_missing",
        "localschemas.draft.kboption_needs_five",
        "localschemas.draft.os_invalid",
        "localschemas.draft.os_out_of_table",
        "localschemas.draft.profile_out_of_range",
        "localschemas.draft.sleep_needs_four",
        "localschemas.draft.sleep_out_of_u16",
        "localschemas.name.empty",
        "localschemas.name.too_long",
        "localschemas.store.invalid_json",
        "localschemas.store.missing_list",
        "localschemas.store.missing_schema",
        "localschemas.store.rename_failed",
        "localschemas.store.write_failed",
        "localsettings.debug_line",
        "localsettings.debug_line.advanced_off",
        "localsettings.debug_line.advanced_on",
        "localsettings.delete.failed_detail",
        "localsettings.delete.left_library",
        "localsettings.directory.note_clean",
        "localsettings.directory.note_debug",
        "localsettings.directory.title",
        "localsettings.draft_line",
        "localsettings.edit.description_hint",
        "localsettings.edit.description_label",
        "localsettings.edit.draft_note",
        "localsettings.edit.subtitle",
        "localsettings.edit.title",
        "localsettings.edit.write_button",
        "localsettings.edit.write_debug_note",
        "localsettings.edit.write_hover",
        "localsettings.export.no_destination",
        "localsettings.export.no_file",
        "localsettings.export_card.create_button",
        "localsettings.export_card.destination_exists",
        "localsettings.export_card.destination_free",
        "localsettings.export_card.destination_label",
        "localsettings.export_card.hover",
        "localsettings.export_card.overwrite_button",
        "localsettings.export_card.overwrite_label",
        "localsettings.export_card.subtitle",
        "localsettings.export_card.title",
        "localsettings.exported_line",
        "localsettings.files.col_file",
        "localsettings.files.col_format",
        "localsettings.files.col_modified",
        "localsettings.files.col_size",
        "localsettings.files.count_subtitle",
        "localsettings.files.empty",
        "localsettings.files.title",
        "localsettings.focus_note",
        "localsettings.focus_pill",
        "localsettings.global_save.armed_status",
        "localsettings.global_save.confirm_button",
        "localsettings.global_save.done_changed",
        "localsettings.global_save.done_unchanged",
        "localsettings.global_save.hover",
        "localsettings.global_save.no_draft",
        "localsettings.global_save.no_schema_selected",
        "localsettings.global_save.not_read",
        "localsettings.global_save.other_draft",
        "localsettings.global_save.replace_button",
        "localsettings.global_save.same_draft",
        "localsettings.global_save.save_button",
        "localsettings.global_save.schema_missing",
        "localsettings.global_save.subtitle",
        "localsettings.global_save.title",
        "localsettings.import.dry_run_note",
        "localsettings.import.no_file",
        "localsettings.import.prepared_note",
        "localsettings.import.read_failed",
        "localsettings.import_card.button",
        "localsettings.import_card.preview_line",
        "localsettings.import_card.region_note",
        "localsettings.import_card.sealed_note",
        "localsettings.import_card.subtitle_debug",
        "localsettings.import_card.title",
        "localsettings.import_card.unknown_note",
        "localsettings.inspect.load_failed",
        "localsettings.inspect.open_failed",
        "localsettings.inspect.region_clean",
        "localsettings.inspect.region_debug",
        "localsettings.inspect.sealed_ok",
        "localsettings.inspect.unknown_format",
        "localsettings.intro",
        "localsettings.library_name",
        "localsettings.notice_scheme_noun",
        "localsettings.notice_see_local",
        "localsettings.pill_dry_run_default",
        "localsettings.pill_export_new_copy",
        "localsettings.pill_local_no_cloud",
        "localsettings.refresh_button",
        "localsettings.schemas.apply_hover",
        "localsettings.schemas.confirm_delete_button",
        "localsettings.schemas.count_line",
        "localsettings.schemas.default_name_numbered",
        "localsettings.schemas.deletion_canceled",
        "localsettings.schemas.empty",
        "localsettings.schemas.fallback_name",
        "localsettings.schemas.pending_pill",
        "localsettings.schemas.remove_button",
        "localsettings.schemas.remove_prompt",
        "localsettings.schemas.save_method_hover",
        "localsettings.schemas.save_method_label",
        "localsettings.schemas.save_now_button",
        "localsettings.schemas.subtitle",
        "localsettings.schemas.sync_button",
        "localsettings.schemas.title",
        "localsettings.schemas.unsaved_pill",
        "localstore.error.already_exists",
        "localstore.error.appeared",
        "localstore.error.create_failed",
        "localstore.error.list_failed",
        "localstore.error.not_a_container",
        "localstore.error.open_failed",
        "localstore.error.read_failed",
        "localstore.error.same_file",
        "localstore.error.write_failed",
        "localstore.format.region",
        "localstore.format.sealed",
        "localstore.format.unknown",
        "localstore.format_short.region",
        "localstore.format_short.sealed",
        "localstore.import.demo_clean",
        "localstore.import.demo_debug",
        "localstore.import.pick_board",
        "localstore.import.sealed_not_executed",
        "localstore.import.unknown",
        "mousetest.anomalies.empty",
        "mousetest.anomalies.heading",
        "mousetest.anomalies.line",
        "mousetest.card.subtitle",
        "mousetest.card.title",
        "mousetest.clicks.col_anomalies",
        "mousetest.clicks.col_button",
        "mousetest.clicks.col_min_gap",
        "mousetest.clicks.col_presses",
        "mousetest.clicks.col_releases",
        "mousetest.clicks.heading",
        "mousetest.clicks.none_pressed",
        "mousetest.coords.heading",
        "mousetest.coords.line",
        "mousetest.header.configured_mouse",
        "mousetest.header.dpi_line",
        "mousetest.header.dpi_none",
        "mousetest.header.draft_note",
        "mousetest.header.polling_line",
        "mousetest.intro",
        "mousetest.listen_button",
        "mousetest.note",
        "mousetest.perf.apm_label",
        "mousetest.perf.jitter_label",
        "mousetest.perf.note",
        "mousetest.perf.wheel_label",
        "mousetest.perf.wheel_value",
        "mousetest.rate.measured_line",
        "mousetest.rate.no_configured",
        "mousetest.rate.note",
        "mousetest.rate.progress_line",
        "mousetest.rate.restart_button",
        "mousetest.rate.stop_button",
        "mousetest.rate.test_button",
        "mousetest.rate.test_hover",
        "mousetest.verdict.below",
        "mousetest.verdict.insufficient",
        "mousetest.verdict.within",
        "mousetest.window.hint",
        "mousetest.window.label",
        "presets.detect.host_os_reason",
        "presets.detect.switches_declaring_reason",
        "presets.detect.switches_none_reason",
        "presets.family.ambiguous_reason",
        "presets.family.none_reason",
        "presets.family.single_reason",
        "presets.game.description",
        "presets.game.name",
        "presets.mac.description",
        "presets.mac.name",
        "presets.manual.description",
        "presets.manual.name",
        "presets.office.description",
        "presets.office.name",
        "presets.profile_count.ambiguous_reason",
        "presets.profile_count.fallback_reason",
        "presets.profile_count.single_reason",
        "presets.travel.lift_suffix",
        "presets.travel.multiple_reason",
        "presets.travel.none_reason",
        "presets.travel.range",
        "presets.travel.single_reason",
        "presets.travel.step_suffix",
        "rawtest.badge.click_sound",
        "rawtest.badge.no_write_route",
        "rawtest.badge.simulation",
        "rawtest.controls.evdev_node",
        "rawtest.controls.inject_button",
        "rawtest.controls.no_board_node",
        "rawtest.controls.no_node_selected",
        "rawtest.controls.scan_button",
        "rawtest.controls.scan_hover",
        "rawtest.controls.simulation_switch",
        "rawtest.controls.title",
        "rawtest.empty_card.note",
        "rawtest.empty_card.title",
        "rawtest.footer_clean",
        "rawtest.footer_debug",
        "rawtest.simulation_card.note",
        "rawtest.simulation_card.title",
        "rawtest.table.col_action",
        "rawtest.table.col_code",
        "rawtest.table.col_instant",
        "rawtest.table.col_key_axis",
        "rawtest.table.col_layer",
        "rawtest.table.col_origin",
        "rawtest.table.footer_line",
        "rawtest.table.origin_synthetic",
        "rawtest.table.subtitle",
        "rawtest.table.title",
        "settings.debug.family_from_catalogue",
        "settings.debug.family_from_scan",
        "settings.debug.family_line",
        "settings.detect.note",
        "settings.detect.os_label",
        "settings.detect.subtitle",
        "settings.detect.switch_type_label",
        "settings.detect.title",
        "settings.detect.travel_label",
        "settings.error.echo_reply",
        "settings.error.fn_index_out_of_range",
        "settings.error.no_report_rate_command",
        "settings.error.rate_index_not_in_table",
        "settings.field.auto_os",
        "settings.field.kb_option",
        "settings.field.profile_active",
        "settings.field.report_rate",
        "settings.field.sleeptime",
        "settings.fields.auto_os_note",
        "settings.fields.auto_os_range",
        "settings.fields.debounce_note",
        "settings.fields.debounce_range",
        "settings.fields.kb_note",
        "settings.fields.kb_range",
        "settings.fields.profile_note",
        "settings.fields.profile_range",
        "settings.fields.rate_note",
        "settings.fields.rate_range",
        "settings.fields.sleep_note",
        "settings.fields.sleep_range",
        "settings.firmware.absent_reason",
        "settings.firmware.not_published",
        "settings.firmware.update_check_disabled",
        "settings.firmware.upgrade_refused",
        "settings.knob_label.auto_os",
        "settings.knob_label.debounce",
        "settings.knob_label.kboption",
        "settings.knob_label.profile",
        "settings.knob_label.report_rate",
        "settings.knob_label.sleeptime",
        "settings.mouse_sleep.already_note",
        "settings.mouse_sleep.card_title",
        "settings.mouse_sleep.demo_note",
        "settings.mouse_sleep.frame_note",
        "settings.mouse_sleep.gated_note",
        "settings.mouse_sleep.intro_line",
        "settings.mouse_sleep.last_line",
        "settings.mouse_sleep.not_a_mouse_note",
        "settings.mouse_sleep.nothing_read_yet",
        "settings.mouse_sleep.plan_built_notice",
        "settings.mouse_sleep.read_button",
        "settings.mouse_sleep.read_first_hover",
        "settings.mouse_sleep.read_first_note",
        "settings.mouse_sleep.read_hover",
        "settings.mouse_sleep.read_line",
        "settings.mouse_sleep.read_status",
        "settings.mouse_sleep.sending_status",
        "settings.mouse_sleep.unproven_pill",
        "settings.mouse_sleep.verdict_canceled",
        "settings.mouse_sleep.verdict_landed",
        "settings.mouse_sleep.verdict_mismatch",
        "settings.mouse_sleep.verdict_simulated",
        "settings.open.already_value_note",
        "settings.open.echo_block_note",
        "settings.open.open_tab_first_note",
        "settings.open.unread_block_note",
        "settings.outcome.last_write_line",
        "settings.outcome.mismatch_line",
        "settings.outcome.read_back_line",
        "settings.params.col_field",
        "settings.params.col_range",
        "settings.params.col_state",
        "settings.params.count_line",
        "settings.params.empty_filter_note",
        "settings.params.filter_hint",
        "settings.params.filter_label",
        "settings.params.footer_clean",
        "settings.params.footer_debug",
        "settings.params.subtitle",
        "settings.params.title",
        "settings.preset.already_current",
        "settings.preset.mounted_notice",
        "settings.preset.sending_status",
        "settings.preset_preview.line",
        "settings.preset_preview.subtitle",
        "settings.preset_preview.title",
        "settings.preset_preview.verdict_landed",
        "settings.preset_preview.verdict_mismatch",
        "settings.preset_preview.verdict_simulated",
        "settings.presets.choose_note",
        "settings.presets.draft_already_note",
        "settings.presets.prepare_disabled_hover",
        "settings.presets.prepare_label",
        "settings.presets.prepare_simulate_label",
        "settings.presets.selected_note",
        "settings.presets.simulate_button",
        "settings.presets.simulate_hover",
        "settings.presets.subtitle",
        "settings.presets.title",
        "settings.read.demo_note",
        "settings.read.family_unavailable",
        "settings.read.family_unavailable_short",
        "settings.read.status",
        "settings.row.debounce_ceiling_line",
        "settings.row.debounce_title",
        "settings.row.kb_title",
        "settings.row.no_polling_range",
        "settings.row.polling_title",
        "settings.row.sleep_note",
        "settings.row.sleep_title",
        "settings.row.system_label",
        "settings.row.yc500_no_report",
        "settings.row_label.full",
        "settings.row_label.short",
        "settings.schema.already_read_note",
        "settings.schema.family_unpublished_note",
        "settings.schema.no_board_note",
        "settings.schema.read_first_note",
        "settings.schema.refused_fields_note",
        "settings.schema.simulated_note",
        "settings.sleep_pair.bt_normal",
        "settings.sleep_pair.bt_rest",
        "settings.sleep_pair.wireless_normal",
        "settings.sleep_pair.wireless_rest",
        "settings.startup.autostart_label",
        "settings.startup.autostart_path_tip",
        "settings.startup.minimize_label",
        "settings.startup.no_config_dir_tip",
        "settings.startup.subtitle",
        "settings.startup.title",
        "settings.system_switch_physical_hint",
        "settings.tab.debug_intro",
        "settings.tab.demo_note",
        "settings.tab.fixture_note",
        "settings.tab.read_button",
        "settings.tab.read_disabled_clean",
        "settings.tab.read_disabled_debug",
        "settings.tab.read_disabled_demo_debug",
        "settings.tab.read_only_hover",
        "settings.tab.refused_clean_line",
        "settings.tab.refused_debug_line",
        "settings.tab.source_board",
        "settings.tab.source_fixture",
        "settings.tab.source_line",
        "settings.tab.unread_note",
        "settings.tab.unsupported_family_line",
        "settings.upgrade.app_note",
        "settings.upgrade.check_button",
        "settings.upgrade.debug_line",
        "settings.upgrade.firmware_button",
        "settings.upgrade.model_unlisted_block",
        "settings.upgrade.subtitle",
        "settings.upgrade.title",
        "settings.value.kboption",
        "settings.value.profile",
        "settings.value.sleep",
        "settings.write.plan_built_notice",
        "settings.write.sending_status",
        "settings.write_cell.unread_hover",
        "settings.write_cell.write_hover",
        "wakeup.board_line",
        "wakeup.heading",
        "wakeup.how_to_wake_heading",
        "wakeup.instruction",
        "wakeup.label.rest_24g",
        "wakeup.label.rest_bt",
        "wakeup.quiet.none_line",
        "wakeup.quiet.since_line",
        "wakeup.sleep_timers_heading",
        "wakeup.timers.never_line",
        "wakeup.timers.value_line",
        "wakeup.window_title",
        "wireless.card.before_bytes",
        "wireless.card.before_unread",
        "wireless.card.byte_unnamed",
        "wireless.card.bytes_line",
        "wireless.card.channel_clean_note",
        "wireless.card.current_connection_line",
        "wireless.card.debug_intro",
        "wireless.card.demo_disabled_hover",
        "wireless.card.device_status_line",
        "wireless.card.init_failure_line",
        "wireless.card.last_change_line",
        "wireless.card.prepare_disabled_clean",
        "wireless.card.prepare_disabled_debug",
        "wireless.card.prepare_simulate",
        "wireless.card.prepare_write",
        "wireless.card.read_slot_button",
        "wireless.card.read_status_clean",
        "wireless.card.read_status_debug",
        "wireless.card.refused_line",
        "wireless.card.status_failed_clean",
        "wireless.card.status_unread",
        "wireless.card.subtitle_debug",
        "wireless.card.title",
        "wireless.card.true_8k_clean_note",
        "wireless.card.true_8k_label",
        "wireless.card.verdict_canceled",
        "wireless.card.verdict_landed",
        "wireless.card.verdict_mismatch",
        "wireless.card.verdict_simulated",
        "wireless.confirm.dry_run_note",
        "wireless.confirm.frame_caption",
        "wireless.confirm.function_label",
        "wireless.confirm.hint",
        "wireless.confirm.send_one_slot",
        "wireless.confirm.slot_line",
        "wireless.confirm.title",
        "wireless.confirm.warning",
        "wireless.error.channel_switch_built",
        "wireless.error.profile_out_of_range",
        "wireless.error.slot_out_of_layer",
        "wireless.error.true_8k_built",
        "wireless.pairing.24g_headline",
        "wireless.pairing.24g_what",
        "wireless.pairing.bt_headline",
        "wireless.pairing.bt_what",
        "wireless.pairing.held_as",
        "wireless.pairing.held_other",
        "wireless.pairing.in_slot_detail",
        "wireless.pairing.in_slot_headline",
        "wireless.pairing.missing_detail",
        "wireless.pairing.unverified_detail",
        "wireless.pairing.unverified_headline",
        "wireless.plan.cannot_write",
        "wireless.plan.noop_note",
        "wireless.plan.other_function",
        "wireless.plan.read_before_note",
        "wireless.plan.sending_status",
        "wireless.plan.simulated_notice",
        "wireless.read.demo_note",
        "wireless.read.slot_status",
        "wireless.status.byte_line",
        "wireless.status.demo_note",
        "wireless.status.error_line",
        "wireless.status.read_status",
        "wireless.status.unread_line",
    ];

    #[test]
    fn every_pages_batch_key_resolves_in_all_three_locales() {
        crate::i18n::prime_backend();
        use rust_i18n::Backend as _;
        let mut missing: Vec<String> = Vec::new();
        for locale in crate::i18n::Locale::ALL {
            for key in PAGES_KEYS {
                let value = t!(key.to_string(), locale = locale.as_str());
                // The compile-time fallback (pt-BR) would mask a key missing
                // from any locale, so parity also asks the backend directly.
                let direct = crate::_RUST_I18N_BACKEND.translate(locale.as_str(), key);
                if value.is_empty() || value.as_ref() == *key || direct.map_or(true, str::is_empty) {
                    missing.push(format!("{}:{key}", locale.as_str()));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "chaves do lote pages sem tradução em todos os locales: {missing:?}"
        );
    }
}
