//! The Settings screen: profile, debounce, sleep, auto-OS and KB option.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::model_limits::ModelLimits;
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

/// The fields whose name, range or note contain `filter`, case-insensitively.
/// An empty filter returns every field, never none.
pub(crate) fn setting_fields(filter: &str) -> Vec<&'static SettingFieldSpec> {
    let needle = filter.trim().to_lowercase();
    SETTING_FIELDS
        .iter()
        .filter(|spec| {
            needle.is_empty()
                || spec.field.to_lowercase().contains(&needle)
                || spec.range.to_lowercase().contains(&needle)
                || spec.note.to_lowercase().contains(&needle)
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
        format!("{short_title} · antes: {before}")
    } else {
        format!("{title}  ·  antes: {before}  ·  {tag}")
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
            "exemplo local"
        } else if view.before(knob).is_some() {
            "lido da placa"
        } else {
            "não lido"
        };
        let text = if self.debug {
            setting_row_label(title, &before, tag, self.short_label)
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
        let label = if dry { "Simular" } else { "Escrever" };
        let hover = if view.before(&knob).is_none() {
            "este bloco ainda não foi lido; use \"Ler ajustes\" antes"
        } else if dry {
            "abre o diálogo com o frame e não envia nada"
        } else {
            "leia os ajustes antes; a escrita mostra o frame e espera confirmação"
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
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        let Some(family) = self.effective_royuan_family(&board) else {
            self.note(
                false,
                "esta placa não fala gen2/yc500 (ou o catálogo é ambíguo); ajustes indisponíveis",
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
        let Some(family) = self.effective_royuan_family(&board) else {
            self.note(
                false,
                "esta placa não fala gen2/yc500 (ou o catálogo é ambíguo)",
            );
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
                format!("plano de {field} montado"),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_setting(&accepted).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::SettingWritten(result));
        });
        if let Err(error) = self.start("enviando um frame de ajuste", rx) {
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
                "preset já é o estado atual; nada a escrever",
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
                format!("preset de {frames} ajuste(s) montado"),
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
        if let Err(error) = self.start("enviando um preset (um frame por campo)", rx) {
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
            self.note(
                false,
                "nenhuma placa selecionada: o esquema fica só no disco",
            );
            return;
        };
        let (vendor_id, product_id) = (board.vendor_id, board.product_id);
        let model = board.model.clone();
        let family = self.effective_royuan_family(&board);
        let Some(family) = family else {
            self.note(
                false,
                "a família desta placa não está publicada no registro: nada foi montado",
            );
            return;
        };
        let allowed_rates = self.cached_rates(vendor_id, product_id);
        let Some(view) = self.pages.settings.settings_view.as_ref() else {
            self.note(
                false,
                "leia os ajustes na aba Ajustes antes de gravar um esquema (o plano precisa do antes)",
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
                format!("o esquema \"{name}\" já é o estado lido da placa; nenhum frame a montar"),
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
                format!(
                    "o esquema \"{name}\" pede campos que esta placa não aceita escrever agora; \
                     leia os ajustes e confira a família"
                ),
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
                format!(
                    "esquema \"{name}\": {} frame(s) simulados ({})",
                    plans.len(),
                    fields.join(", ")
                ),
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
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if !board.is_mouse() {
            self.note(false, "esta placa não é o mouse CH585");
            return;
        }
        if self.is_demo() {
            self.note(
                true,
                "demo: sem HID, então os sleeps do mouse continuam no exemplo local",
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
            let _ = tx.send(Msg::MouseSleep(session::read_mouse_sleep(vid, pid)));
        });
        if let Err(error) = self.start("lendo sleep 2.4G e sleep Bluetooth", rx) {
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
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if !board.is_mouse() {
            self.note(false, "esta placa não é o mouse CH585");
            return;
        }
        let page = &self.pages.settings;
        let Some(values) = page.sleep_values.as_ref() else {
            self.note(
                false,
                format!("{}: leia os sleeps antes de escrever", channel.label_pt()),
            );
            return;
        };
        let before = values.seconds(channel);
        if before == seconds {
            self.note(
                true,
                format!(
                    "{}: já está em {}",
                    channel.label_pt(),
                    crate::mouse_sleep::label_seconds(seconds)
                ),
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
                "plano de suspensão do mouse montado",
            ));
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::MouseSleepWritten(session::write_mouse_sleep(
                &accepted,
            )));
        });
        if let Err(error) = self.start("enviando um frame de sleep do mouse", rx) {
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
            widgets::pill(ui, &theme, "implementado não testado", PillTone::Warn);
            if self.dry_run {
                widgets::pill(ui, &theme, "dry-run padrão", PillTone::Info);
            }
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(format!(
                "{} — sleep/standby: os dois temporizadores que o app do fornecedor oferece \
                 (2.4G e Bluetooth). O fio leva segundos; a tela edita minutos. Faixa do \
                 registro do fornecedor: 0..=65535 s, com 0 = nunca dormir.",
                board.model
            ))
            .small()
            .color(p.text_muted),
        );
        ui.add_space(theme.spacing.md);

        if !self.advanced {
            ui.label(
                RichText::new(
                    "Esta escrita fica atrás do switch \"avançado\": nenhum frame 0x06/0x07 \
                     foi provado em hardware.",
                )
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
                "Temporizadores de sleep",
                Some("0x06/0x07 SET · 0x86/0x87 GET"),
                |ui| {
                    ui.horizontal(|ui| {
                        read_clicked = ui
                            .add_enabled(!job_busy && !demo, egui::Button::new("Ler sleeps"))
                            .on_disabled_hover_text("um GET por canal; não envia nada")
                            .clicked();
                        match &page.sleep_values {
                            Some(values) => {
                                ui.label(
                                    RichText::new(format!(
                                        "lido: 2.4G {} · BT {}",
                                        values.label(crate::mouse_sleep::SleepChannel::Wireless),
                                        values.label(crate::mouse_sleep::SleepChannel::Bluetooth)
                                    ))
                                    .small()
                                    .color(p.text_muted),
                                );
                            }
                            None => {
                                ui.label(RichText::new("nada lido ainda").small().color(p.warn));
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
                            let label = if dry_run { "Simular" } else { "Escrever" };
                            if ui
                                .add_enabled(ready, egui::Button::new(label))
                                .on_disabled_hover_text("leia os sleeps antes")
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
                        RichText::new(
                            "O frame leva segundos, sem conversão de minutos; 0 s = desligado. \
                             O outro canal não é tocado.",
                        )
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
                RichText::new(format!(
                    "último sleep · {} → {} · {}",
                    plan.channel.label_pt(),
                    plan.seconds,
                    match &outcome.verdict {
                        Verdict::Simulated => "simulado (nada enviado)".to_string(),
                        Verdict::Landed => "releitura confere".to_string(),
                        Verdict::Mismatch(mismatch) => format!(
                            "divergiu: esperado {}, lido {}",
                            mismatch.expected, mismatch.got
                        ),
                        Verdict::Canceled => "cancelado".to_string(),
                        Verdict::Failed(error) => format!("falhou: {error}"),
                    }
                ))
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
            "Upgrade",
            Some("as versões que esta janela conhece e o que ela recusa atualizar"),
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
                    "Versão do app",
                    RichText::new(env!("CARGO_PKG_VERSION"))
                        .family(FontFamily::Monospace)
                        .size(theme.type_scale.mono)
                        .color(p.text),
                    Some((
                        "somente leitura: versão compilada neste build".to_string(),
                        p.text_faint,
                    )),
                );
                ui.add_space(theme.spacing.xs);
                detail_row(
                    ui,
                    "Versão de firmware",
                    RichText::new(FIRMWARE_NOT_PUBLISHED)
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    Some((FIRMWARE_ABSENT_REASON.to_string(), p.text_faint)),
                );
                ui.add_space(theme.spacing.xs);
                // O motivo fica ao lado do botão, na mesma linha: um botão
                // cinza sem explicação é o que a auditoria apontou.
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled(false, egui::Button::new("Verificar atualizações"))
                        .on_disabled_hover_text(UPDATE_CHECK_DISABLED);
                    ui.add(
                        egui::Label::new(
                            RichText::new(UPDATE_CHECK_DISABLED)
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        )
                        .wrap(),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled(false, egui::Button::new("Atualizar firmware"))
                        .on_disabled_hover_text(FIRMWARE_UPGRADE_REFUSED);
                    ui.add(
                        egui::Label::new(
                            RichText::new(FIRMWARE_UPGRADE_REFUSED)
                                .size(theme.type_scale.micro)
                                .color(p.warn),
                        )
                        .wrap(),
                    );
                });
                if self.debug {
                    ui.add_space(theme.spacing.xs);
                    ui.label(
                        RichText::new(format!(
                            "modelo: {} · {} · perfis {} · debounce até {} ms",
                            board.model,
                            limits.map(|limits| limits.source).unwrap_or("bloco do modelo não tabelado"),
                            self.profile_count().count,
                            limits.map(|limits| limits.key_debounce_max).unwrap_or(255)
                        ))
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
            Some(path) => format!(
                "escreve/remove {} — um .desktop do usuário, nada mais",
                path.display()
            ),
            None => "sem XDG_CONFIG_HOME nem HOME: não há onde escrever".to_string(),
        };
        let mut autostart_changed = false;
        let mut minimize_changed = false;
        widgets::card(
            ui,
            &theme,
            "Opções de inicialização",
            Some("valem para esta instalação; nada aqui grava no teclado"),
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
                        switch_row(ui, &mut autostart, "Iniciar com o sistema", &auto_tip, 0)
                    })
                    .inner;
                ui.add_space(theme.spacing.sm);
                minimize_changed = ui
                    .push_id("startup-minimize", |ui| {
                        switch_row(
                            ui,
                            &mut minimize,
                            "Minimizar ao fechar, sem sair do programa",
                            crate::sysmenu::TRAY_ABSENT,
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
                RichText::new(format!("o switch não foi salvo: {error}"))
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
                RichText::new(
                    "Perfil ativo, debounce, os quatro temporizadores de sleep, auto-OS e o bloco \
                     KB option (OS, Fn, anti-mistouch, RT e WASD). Leitura antes, um frame por \
                     escrita, 10/100 ms, releitura e comparação.",
                )
                .small()
                .color(p.text_muted),
            );
            ui.add_space(4.0);
        }

        let Some(board) = self.board() else {
            ui.label(RichText::new("nenhuma placa selecionada").color(p.text_muted));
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
                RichText::new(format!(
                    "A aba Ajustes cobre gen2/yc500; esta placa não resolve para nenhuma delas. {}",
                    detected.reason
                ))
                .color(p.warn),
            );
            return;
        };
        if !self.advanced {
            // A tabela lê e edita o rascunho sem o switch; o que fica atrás dele
            // é a escrita, como no original, que abre a tela pronta.
            ui.horizontal(|ui| {
                widgets::pill(ui, &theme, "leitura apenas", PillTone::Muted)
                    .on_hover_text(
                        "a escrita de ajuste fica atrás do switch \"avançado\": nenhum frame \
                         foi provado em hardware",
                    );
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
                    egui::Button::new("Ler ajustes"),
                )
                .on_disabled_hover_text(if !debug {
                    "indisponível sem uma placa conectada"
                } else if self.is_demo() {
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
            if debug {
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
                widths.label_cell(ui, "perfil ativo", &view, &SettingKnob::Profile(0));
                widths.controls_cell(ui, |ui| {
                    let mut shown = i32::from(view.draft.profile) + 1;
                    if ui
                        .add(
                            egui::DragValue::new(&mut shown)
                                .range(1..=i32::from(profile_total))
                                .speed(1)
                                .prefix("perfil "),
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
                    "Key Response Time (debounce)",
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
                            RichText::new(format!("teto do modelo: {debounce_max} ms"))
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

                // --- sleep timers
                widths.label_cell(
                    ui,
                    "tempo de suspensão (sleeptime)",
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
                    pair(ui, "BT (normal)", &mut sleep.time_bt);
                    pair(ui, "2.4G (normal)", &mut sleep.time_24);
                    pair(ui, "BT (repouso)", &mut sleep.deep_bt);
                    pair(ui, "2.4G (repouso)", &mut sleep.deep_24);
                    ui.label(
                        RichText::new("0 = nunca dormir · faixa 0..=1092 min (65.535 s no fio)")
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
                widths.label_cell(ui, "auto-OS", &view, &SettingKnob::AutoOs(false));
                widths.controls_cell(ui, |ui| {
                    let mut auto_os = view.draft.auto_os;
                    if widgets::switch(ui, &theme, &mut auto_os, "ligado").changed() {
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
                    "Opções do teclado (KB option)",
                    &view,
                    &SettingKnob::KbOption(settings::default_kboption()),
                );
                widths.controls_cell(ui, |ui| {
                    // "System" é o nome do fornecedor; o nosso vai entre
                    // parênteses. A troca por software só existe se o bloco do
                    // modelo a declarar — o HE65 V2 troca pelo atalho Fn.
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("System (SO)").small().color(p.text_muted));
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
                            RichText::new(ModelLimits::SYSTEM_SWITCH_PHYSICAL_HINT)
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
                        "Polling Rate (report rate do teclado)",
                        &view,
                        &SettingKnob::ReportRate(
                            candidate.unwrap_or(royuan_codec::read::ReportRate::Hz1000),
                        ),
                    );
                    if allowed_rates.is_empty() {
                        widths.controls_cell(ui, |ui| {
                            ui.label(
                                RichText::new(
                                    "o registro não publica polling_hz para este par: nenhuma \
                                     faixa para oferecer",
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
                        "Polling Rate (report rate do teclado)",
                        &view,
                        &SettingKnob::ReportRate(royuan_codec::read::ReportRate::Hz1000),
                    );
                    widths.controls_cell(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "yc500 não tem comando de report rate (0x03/0x83 só existe no gen2): \
                                 nada a ler nem a escrever",
                            )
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
                RichText::new(format!(
                    "família em uso: {} · {} · {}",
                    family.name(),
                    if board.family_key.is_some() {
                        "varredura do dispositivo"
                    } else {
                        "auto-detectada no catálogo"
                    },
                    detected.reason
                ))
                .size(theme.type_scale.micro)
                .color(p.text_muted),
            );

            // --- auto-detecção: família, tipo de switch, travel e SO
            let detected_profile = self.cached_detected_profile(board.vendor_id, board.product_id);
            widgets::card(
                ui,
                &theme,
                "Detecção do modelo",
                Some("família, tipo de switch, curso e SO — só o que o catálogo publica"),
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
                                "família",
                                &detected_profile.family.reason,
                                detected_profile.family.slug.is_some(),
                            );
                            let switches = detected_profile.switches.describe();
                            row(
                                ui,
                                "tipo de switch",
                                &switches,
                                detected_profile.switches.is_declared(),
                            );
                            let travel = detected_profile.travel.describe();
                            row(
                                ui,
                                "curso (travel)",
                                &travel,
                                detected_profile.travel.is_declared(),
                            );
                            row(ui, "SO", &detected_profile.os.reason, true);
                        });
                    ui.label(
                    RichText::new(
                        "Sem dado no catálogo, a linha diz o motivo: tipo de switch e curso nunca \
                         são inferidos de outro modelo, e o SO é só a sugestão do host — o valor \
                         gravado continua vindo do GET KBOPTION.",
                    )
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
            "Presets de perfil",
            Some("preenchem o rascunho; nada sai sem confirmação"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for preset in profile_presets::PRESETS.iter() {
                        let selected = chosen_preset == Some(preset.name);
                        if ui
                            .selectable_label(selected, preset.name)
                            .on_hover_text(preset.description)
                            .clicked()
                        {
                            load_preset = Some(preset);
                        }
                    }
                });
                let Some(preset) = chosen_preset.and_then(profile_presets::preset) else {
                    ui.label(
                        RichText::new("escolha um preset para ver o plano campo a campo")
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                    return;
                };
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(preset.description)
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
                let knobs = profile_presets::preset_knobs(preset, &view.draft, &allowed_rates);
                if knobs.is_empty() {
                    ui.label(
                        RichText::new("o rascunho já está neste preset: nenhum frame a montar")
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
                        .button("Simular plano (dry-run)")
                        .on_hover_text("monta os frames e não envia nada")
                        .clicked()
                    {
                        simulate_preset = true;
                    }
                    let ready = self.job.is_none() && view.read_any();
                    let label = if dry {
                        "Simular na confirmação"
                    } else {
                        "Preparar escrita do preset"
                    };
                    if ui
                        .add_enabled(ready, egui::Button::new(label))
                        .on_disabled_hover_text(
                            "leia os ajustes antes; o plano só usa valores lidos",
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
                format!(
                    "preset \"{}\" selecionado; o plano compara com o que foi lido",
                    preset.name
                ),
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
                    self.note(true, "preset já é o estado atual; nada a escrever");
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
                "Plano do preset (simulado)",
                Some("nenhum frame enviado"),
                |ui| {
                    for (plan, outcome) in preview {
                        let verdict = match &outcome.verdict {
                            Verdict::Simulated => "simulado".to_string(),
                            Verdict::Landed => "conferido".to_string(),
                            Verdict::Mismatch(mismatch) => {
                                format!("divergiu: {}", mismatch.expected)
                            }
                            Verdict::Canceled => "cancelado".to_string(),
                            Verdict::Failed(error) => format!("falhou: {error}"),
                        };
                        ui.label(
                            RichText::new(format!(
                                "{} · {} → {} · {verdict}",
                                plan.knob.field_name(),
                                plan.before
                                    .as_ref()
                                    .map(SettingValue::label)
                                    .unwrap_or_else(|| "—".to_string()),
                                settings::expected_value(&plan.knob).label()
                            ))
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
            // The codec's refusal names the opcode it lacks; with the gate off
            // the row says the same thing without the wire name.
            ui.label(
                RichText::new(if debug {
                    format!("recusado · {reason}")
                } else {
                    "recusado · este modelo não expõe este ajuste".to_string()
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
            "Parâmetros genéricos",
            Some("campos que o modelo lê e escreve · filtro por nome, faixa ou nota"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("filtrar")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut view.field_filter)
                            .hint_text("ex.: debounce, ms, perfil")
                            .desired_width(220.0),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} de {} campo(s)",
                            setting_fields(&view.field_filter).len(),
                            SETTING_FIELDS.len()
                        ))
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                });
                ui.add_space(theme.spacing.xs);
                let rows = setting_fields(&view.field_filter);
                if rows.is_empty() {
                    ui.label(
                        RichText::new(
                            "nenhum campo corresponde ao filtro; a tabela só mostra os campos \
                             que o modelo já lê e escreve — nenhum é inventado",
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    return;
                }
                // GET/SET are the wire columns: with the gate off the table
                // lists the field, its range and whether it was read.
                let columns: &[&str] = if debug {
                    &["campo", "faixa/unidade", "GET", "SET", "estado"]
                } else {
                    &["campo", "faixa/unidade", "estado"]
                };
                egui::Grid::new("settings-parametros")
                    .num_columns(columns.len())
                    .striped(true)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        for header in columns {
                            ui.label(RichText::new(*header).small().strong());
                        }
                        ui.end_row();
                        for spec in rows {
                            let knob = sample_knob(spec.kind);
                            let code = |opcode: Option<u8>| {
                                opcode
                                    .map(|op| format!("0x{op:02X}"))
                                    .unwrap_or_else(|| "—".to_string())
                            };
                            ui.label(RichText::new(spec.field).size(theme.type_scale.small));
                            ui.label(
                                RichText::new(spec.range)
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
                                RichText::new(if read { "lido" } else { "não lido" })
                                    .size(theme.type_scale.micro)
                                    .color(if read { p.text } else { p.warn }),
                            );
                            ui.end_row();
                        }
                    });
                ui.label(
                    RichText::new(if debug {
                        "os seis campos são exatamente os do modelo (perfil, debounce, sleep, \
                         auto-OS, KB option e report rate); um GET/SET ausente na família aparece \
                         como —, nunca como um opcode inventado"
                    } else {
                        "os seis campos são exatamente os do modelo (perfil, debounce, sleep, \
                         auto-OS, opção de teclado e taxa de reporte); um campo ausente no \
                         modelo aparece como —"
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
        let source = include_str!("settings_page.rs");
        assert!(!source.contains("\"somente leitura: é a versão deste build\""));
        assert!(source.contains("\"somente leitura: versão compilada neste build\""));
    }
}
