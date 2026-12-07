//! The magnetic-switch page: the actuation point of every key, in millimetres.
//!
//! The block is the one `royuan-codec::magnetic` models: `GET_MULTI_MAGNETISM`
//! (`0xE5`) read four pages per field, `SET_MULTI_MAGNETISM` (`0x65`) written
//! five pages per field. This module owns everything between the bytes and the
//! window:
//!
//! * a **read** that turns the four bare reply pages of one field back into a
//!   [`MagneticBlock`] (the codec's own decoder, fed with reconstructed `0x65`
//!   headers — see [`wire_frames`]), recording each field the board refused
//!   with its measured reason instead of inventing a value;
//! * a **draft** the operator edits per key (0.01 mm steps, 0.1..=4.0 mm) or in
//!   bulk over a selection, always snapped to the wire grid before it can enter
//!   a plan;
//! * one [`MagneticPlan`], which is the codec's `encode()` plus the exact
//!   frames, the changed page indices and the backup path the write must
//!   capture **before its first frame**;
//! * the shared [`writeflow`] engine: dry-run sends nothing, a real write reads
//!   back and only a byte-for-byte decode is [`Verdict::Landed`].
//!
//! The page only exists for a keyboard of the gen2 family: that is the family
//! whose block this codec models. Every other board keeps the honest page with
//! the measured reason, and a board whose `0xE5` echoes keeps the reason the
//! read returned — never a button over an empty block.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use epomaker_hid::REPORT_LEN;
use royuan_codec::magnetic::{
    counts_to_mm, mm_to_counts, MagneticBlock, MagneticField, MagneticModel, MmRange, Precision,
    MAGNETIC_HEADER_LEN, MAGNETIC_PAGE_PAYLOAD, MAGNETIC_SET_OPCODE,
};
use royuan_codec::travel_setting::{
    TravelError, TravelSetting, TRAVEL_MAX_MM, TRAVEL_MIN_MM, TRAVEL_STEP_MM,
};
use royuan_codec::checksum_bit7;

use rust_i18n::t;

use crate::confirm::{confirm_send_label, ConfirmView, Confirmed};
use crate::frame::hex;
use crate::session::BackupSummary;
use crate::writeflow::{self, TextMismatch, Verdict, WriteFlow};

#[allow(unused_imports)]
use crate::prelude::*;
use crate::widgets::canvas;

/// Pages one `0xE5` read of a field needs: four whole 64-byte replies carry the
/// 256-byte field (the read side is asymmetric — see the codec's docs).
pub const MAGNETIC_READ_PAGES: u8 = 4;

/// The fields this page models, in the vendor's write order.
pub const MAGNETIC_FIELDS: [MagneticField; 7] = MagneticField::ALL;

/// Proof the operator accepted the dialog. Only [`MagneticPlan::confirm`]
/// produces one, and [`execute`] accepts nothing else.
pub type ConfirmedMagnetic = Confirmed<MagneticPlan>;

/// PT-BR name of one field, with the technical word once.
pub fn field_label(field: MagneticField) -> &'static str {
    match field {
        MagneticField::Travel => "ponto de acionamento (travel)",
        MagneticField::Lift => "ponto de retorno (lift)",
        MagneticField::RtPress => "RT press",
        MagneticField::RtLift => "RT lift",
        MagneticField::DeadZone => "zona morta (dead zone)",
        MagneticField::Dynamic => "início do curso dinâmico",
        MagneticField::TopDeadZone => "zona morta superior",
    }
}

/// Localized form of [`field_label`] for the screen.
pub fn field_label_localized(field: MagneticField) -> String {
    match field {
        MagneticField::Travel => t!("magnetic.field.travel").into_owned(),
        MagneticField::Lift => t!("magnetic.field.lift").into_owned(),
        MagneticField::RtPress => t!("magnetic.field.rt_press").into_owned(),
        MagneticField::RtLift => t!("magnetic.field.rt_lift").into_owned(),
        MagneticField::DeadZone => t!("magnetic.field.dead_zone").into_owned(),
        MagneticField::Dynamic => t!("magnetic.field.dynamic").into_owned(),
        MagneticField::TopDeadZone => t!("magnetic.field.top_dead_zone").into_owned(),
    }
}

/// Localized form of [`field_short`] for the screen; the canonical short
/// form stays for the CSV header and the codec-facing messages.
pub fn field_short_localized(field: MagneticField) -> String {
    match field {
        MagneticField::Travel => t!("magnetic.field_short.travel").into_owned(),
        MagneticField::Lift => t!("magnetic.field_short.lift").into_owned(),
        MagneticField::RtPress => t!("magnetic.field_short.rt_press").into_owned(),
        MagneticField::RtLift => t!("magnetic.field_short.rt_lift").into_owned(),
        MagneticField::DeadZone => t!("magnetic.field_short.dead_zone").into_owned(),
        MagneticField::Dynamic => t!("magnetic.field_short.dynamic").into_owned(),
        MagneticField::TopDeadZone => t!("magnetic.field_short.top_dead_zone").into_owned(),
    }
}

/// The short form the table's column headers use.
pub fn field_short(field: MagneticField) -> &'static str {
    match field {
        MagneticField::Travel => "acionamento",
        MagneticField::Lift => "retorno",
        MagneticField::RtPress => "RT press",
        MagneticField::RtLift => "RT lift",
        MagneticField::DeadZone => "zona morta",
        MagneticField::Dynamic => "dinâmico",
        MagneticField::TopDeadZone => "zona sup.",
    }
}

/// The value a fresh edit starts at, inside the field's own range.
pub fn field_default(field: MagneticField) -> f32 {
    match field {
        MagneticField::DeadZone | MagneticField::TopDeadZone => 0.1,
        _ => 2.0,
    }
}

/// Human key name: the measured 65% legend when the slot is drawn, `tecla N`
/// otherwise. The block always carries 128 slots, drawn or not.
pub fn key_name(index: u16) -> String {
    match layout::key_for_slot(index as u8) {
        Some(geo) => format!("{}", geo.name),
        None => t!("magnetic.key_at", index = index).into_owned(),
    }
}

/// `"2,50 mm"`, or `"—"` for a field the board left at zero. The decimal comma
/// is the screen's convention; the CSV keeps the dot because it is data.
pub fn mm_text(mm: Option<f32>) -> String {
    match mm {
        Some(mm) => format!("{} mm", mm_number(mm, 2)),
        None => "—".to_string(),
    }
}

fn decimal_sep() -> char {
    if crate::i18n::current() == crate::i18n::Locale::En {
        '.'
    } else {
        ','
    }
}

/// One number in the screen's decimal form, without the unit.
pub fn mm_number(mm: f32, decimals: usize) -> String {
    format!("{mm:.decimals$}").replace('.', &decimal_sep().to_string())
}

/// The two fixed columns of the magnetic table, in painting order. The header
/// and every row walk this same array, so a header can never drift over the
/// wrong cell again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableColumn {
    Select,
    Key,
}

pub const TABLE_COLUMNS: [TableColumn; 2] = [TableColumn::Select, TableColumn::Key];

/// Localized form of [`table_column_label`]; the canonical stays for tests.
pub fn table_column_label_localized(column: TableColumn) -> String {
    match column {
        TableColumn::Select => t!("magnetic.table.sel").into_owned(),
        TableColumn::Key => t!("magnetic.table.key").into_owned(),
    }
}

pub fn table_column_label(column: TableColumn) -> &'static str {
    match column {
        TableColumn::Select => "sel.",
        TableColumn::Key => "tecla",
    }
}

/// Header of the trailing, read-only column: the value read from the board for
/// the field under edit ("1,80 mm" or "sem valor"), next to the draft cells.
/// Short like the other headers, so it keeps the column from widening.
pub const READ_COLUMN_LABEL: &str = "lido";

/// Localized form of [`READ_COLUMN_LABEL`].
pub fn read_column_label_localized() -> String {
    t!("magnetic.table.read").into_owned()
}

/// The first cell of a row: `"1 · Esc"`, never a glued `"1Esc"`.
pub fn key_row_label(index: u16) -> String {
    format!("{index} · {}", key_name(index))
}

/// The spreadsheet's fixed column order: the four groups the vendor's 磁轴设置
/// screen edits (travel, lift, RT and dead zone), with the two RT points kept
/// apart so a press edit never overwrites a lift edit. Fields the read did not
/// return are filtered out by [`table_fields`]; any extra field that did come
/// back is appended after these so nothing measured is hidden.
pub const TABLE_FIELDS: [MagneticField; 5] = [
    MagneticField::Travel,
    MagneticField::Lift,
    MagneticField::RtPress,
    MagneticField::RtLift,
    MagneticField::DeadZone,
];

/// The sort in effect for one spreadsheet column.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TableSort {
    /// Column the rows are ordered by.
    pub field: MagneticField,
    /// `true` = smallest first.
    pub ascending: bool,
}

/// The columns to draw: the fixed order first, then whatever else the read
/// returned (`Dynamic`, `TopDeadZone`), never a column with no value.
pub fn table_fields(reading: &MagneticReading) -> Vec<MagneticField> {
    let mut out: Vec<MagneticField> = TABLE_FIELDS
        .into_iter()
        .filter(|field| reading.fields.contains(field))
        .collect();
    for field in &reading.fields {
        if !out.contains(field) {
            out.push(*field);
        }
    }
    out
}

/// Keys in display order for the spreadsheet.
///
/// A key with no value for the sort column always goes last, ascending or
/// descending: "unread" is not a small value and must never sort into the
/// measured range. Ties keep the slot order, so the table is deterministic.
pub fn sorted_keys(reading: &MagneticReading, sort: Option<TableSort>) -> Vec<u16> {
    let mut keys: Vec<u16> = (0..reading.model.keys).collect();
    if let Some(sort) = sort {
        keys.sort_by(|a, b| {
            let av = reading.value(*a, sort.field);
            let bv = reading.value(*b, sort.field);
            let order = match (av, bv) {
                (Some(x), Some(y)) => {
                    let order = x
                        .partial_cmp(&y)
                        .unwrap_or(std::cmp::Ordering::Equal);
                    if sort.ascending {
                        order
                    } else {
                        order.reverse()
                    }
                }
                // Unread keys stay last in both directions.
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            order.then_with(|| a.cmp(b))
        });
    }
    keys
}

/// RFC 4180 escaping for a CSV cell (quotes, comma, line break).
pub fn csv_escape(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// The CSV of **what was read**, not of the draft.
///
/// One row per key that has at least one measured value; unread keys are not
/// invented as zero. The header names the columns in the same order the table
/// draws them.
pub fn csv_document(reading: &MagneticReading, fields: &[MagneticField]) -> String {
    let mut out = String::from("tecla,nome");
    for field in fields {
        out.push(',');
        out.push_str(&csv_escape(field_short(*field)));
    }
    out.push('\n');
    for index in 0..reading.model.keys {
        let values: Vec<Option<f32>> = fields
            .iter()
            .map(|field| reading.value(index, *field))
            .collect();
        if values.iter().all(Option::is_none) {
            continue;
        }
        out.push_str(&format!("{index},{}", csv_escape(&key_name(index))));
        for value in values {
            out.push(',');
            if let Some(mm) = value {
                out.push_str(&format!("{mm:.2}"));
            }
        }
        out.push('\n');
    }
    out
}

/// Canonical pt-BR hint of the read-only CSV path field.
pub const CSV_PATH_HINT: &str = "arquivo .csv (cria arquivo novo)";

/// Localized form of [`CSV_PATH_HINT`].
pub fn csv_path_hint_localized() -> String {
    t!("magnetic.export.path_hint").into_owned()
}

/// Default export name, beside the working directory, with the board pair.
pub fn default_csv_path(vendor_id: u16, product_id: u16) -> PathBuf {
    PathBuf::from(format!("magnetic-{vendor_id:04x}-{product_id:04x}.csv"))
}

/// Write the read CSV with `create_new`: an existing file is never overwritten,
/// the same rule the local-settings export uses.
pub fn export_csv(
    path: &Path,
    reading: &MagneticReading,
    fields: &[MagneticField],
) -> Result<usize, String> {
    use std::io::Write;
    let document = csv_document(reading, fields);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.write_all(document.as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(document.len())
}


/// Suffix for a bulk-edit status line: how many selected keys had no reading
/// and were therefore left untouched.
fn skipped_note(skipped: usize) -> String {
    if skipped == 0 {
        String::new()
    } else {
        t!("magnetic.bulk.skipped_suffix", count = skipped).into_owned()
    }
}

/// Two millimetre values are the same wire value, or both absent.
pub fn same_mm(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => (a - b).abs() < 0.004,
        _ => false,
    }
}

/// The scientific interval a field's widgets show and [`range_gate`] accepts.
///
/// Travel is the supplier's **UI** envelope `0,1..=3,3 mm`, not the wire's
/// `4,0` ceiling: every device record publishes `travel.max: 3.3` and the
/// vendor's own dialog hard-caps at `Vd = 3.3`. The other fields keep the
/// codec's physical envelope.
pub fn ui_range(field: MagneticField) -> MmRange {
    match field {
        MagneticField::Travel => MmRange::VENDOR_TRAVEL,
        _ => field.range(),
    }
}

/// The travel editor's setting: `0,1..=3,3 mm`, step `0,005` by default, or the
/// model's own step when it declares one.
pub fn travel_setting(model_step: Option<f32>) -> Result<TravelSetting, TravelError> {
    TravelSetting::from_model(
        TRAVEL_MIN_MM,
        TRAVEL_MAX_MM,
        model_step,
        Some(2.0),
        Some(2.0),
    )
}

/// Gate a travel value through the supplier's setting: range **and** step.
///
/// `model_step` is the wire precision the block will encode with (`0.01 mm` on
/// the HE65 V2); passing it means a value the wire cannot hold is refused here
/// instead of being silently quantised later. With no model step the default
/// `0,005 mm` applies.
pub fn travel_gate(mm: f32, model_step: Option<f32>) -> Result<u32, TravelError> {
    travel_setting(model_step).and_then(|setting| setting.check(mm))
}

fn range_gate(field: MagneticField, mm: f32) -> Result<(), String> {
    let range = ui_range(field);
    if !mm.is_finite() {
        return Err(t!(
            "magnetic.range.not_number",
            field = field_short_localized(field),
            value = mm
        )
        .into_owned());
    }
    if field == MagneticField::Travel {
        // The supplier's setting is the authority: it carries both the range
        // and the 0.005 mm grid; the generic label below stays for the others.
        if let Err(error) = travel_gate(mm, None) {
            return Err(t!(
                "magnetic.range.travel_out",
                field = field_short_localized(field),
                value = mm_number(mm, 3),
                error = error
            )
            .into_owned());
        }
        return Ok(());
    }
    if !range.contains(mm) {
        return Err(t!(
            "magnetic.range.out",
            field = field_short_localized(field),
            value = mm_number(mm, 2),
            range = range.label()
        )
        .into_owned());
    }
    Ok(())
}

/// Gate the range, then snap to the wire grid of `precision` (0.01 mm by
/// default). A value off the grid is legal — the vendor's slider hands over
/// `f32` — but it is quantised before it can be shown as the plan's value.
pub fn snap_mm(field: MagneticField, mm: f32, precision: Precision) -> Result<f32, String> {
    range_gate(field, mm)?;
    if field == MagneticField::Travel {
        // The model's precision is the model step: a value off it would be
        // silently moved by `counts_to_mm`, so refuse it here instead.
        travel_gate(mm, Some(precision.mm_per_count()))
            .map_err(|error| format!("{}: {error}", field_short_localized(field)))?;
    }
    let counts = mm_to_counts(mm, precision).map_err(|error| error.to_string())?;
    Ok(counts_to_mm(counts, precision))
}

/// What one bulk edit did: keys that changed, and keys the board never gave a
/// value for (skipped, never written with an invented millimetre).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BulkApply {
    pub changed: usize,
    pub skipped: usize,
}

/// Set one field on every key of `keys`, snapping first.
///
/// Keys whose current value is `None` are **skipped and counted**: the board
/// did not read them (sentinel), and a bulk edit must not populate them by
/// accident. The cell itself shows "—" and has no editor, so the only way to
/// give such a key a value is the explicit per-key path.
pub fn apply_value(
    block: &mut MagneticBlock,
    field: MagneticField,
    keys: &[u16],
    mm: f32,
) -> Result<BulkApply, String> {
    let snapped = snap_mm(field, mm, block.model.precision)?;
    let mut changed = 0;
    let mut skipped = 0;
    for index in keys {
        let Some(key) = block.key_mut(*index) else {
            continue;
        };
        let before = key.get(field);
        if before.is_none() {
            skipped += 1;
            continue;
        }
        key.set(field, Some(snapped)).map_err(|error| error.to_string())?;
        if !same_mm(before, Some(snapped)) {
            changed += 1;
        }
    }
    Ok(BulkApply { changed, skipped })
}

/// Set one cell from the table's numeric field.
pub fn set_cell(
    block: &mut MagneticBlock,
    index: u16,
    field: MagneticField,
    mm: f32,
) -> Result<(), String> {
    let snapped = snap_mm(field, mm, block.model.precision)?;
    match block.key_mut(index) {
        Some(key) => key
            .set(field, Some(snapped))
            .map_err(|error| error.to_string()),
        None => Err(t!("magnetic.cell.outside_block", index = index).into_owned()),
    }
}

/// What one `0xE5` pass produced before the window sees it.
#[derive(Clone, Debug)]
pub struct MagneticRead {
    pub block: MagneticBlock,
    /// Fields the board refused, each with the reason the read measured.
    pub refused: Vec<String>,
}

impl MagneticRead {
    pub fn has_values(&self) -> bool {
        !self.fields().is_empty()
    }

    /// Fields that decoded to at least one value somewhere in the block. A
    /// field the board does not have stays out, so the table can hide it.
    pub fn fields(&self) -> Vec<MagneticField> {
        self.block
            .model
            .fields()
            .into_iter()
            .filter(|field| {
                self.block
                    .keys
                    .iter()
                    .any(|key| key.get(*field).is_some())
            })
            .collect()
    }
}

/// O modo Custom é pré-requisito da edição por tecla: um preset
/// (Comfort/Game/Sensitive) grava o bloco inteiro, então editar uma tecla sob
/// um preset seria sobrescrito na próxima aplicação.
pub const CUSTOM_MODE_REQUIRED: &str =
    "troque para o modo Custom antes de editar por tecla: os presets Comfort/Game/Sensitive      gravam o bloco inteiro e a edição seria perdida";

/// Localized form of [`CUSTOM_MODE_REQUIRED`] for the screen.
pub fn custom_mode_required_localized() -> String {
    t!("magnetic.custom_mode_required").into_owned()
}

/// Exige o modo Custom. `None` = modo ainda não lido; também recusa, porque
/// supor Custom escreveria por cima de um preset desconhecido.
pub fn custom_mode_gate(mode: Option<royuan_codec::magnetism_ctl::KeyMagnetismMode>) -> Result<(), String> {
    match mode {
        Some(royuan_codec::magnetism_ctl::KeyMagnetismMode::Custom) => Ok(()),
        Some(other) => Err(t!(
            "magnetic.mode.current_other",
            required = custom_mode_required_localized(),
            mode = other.name()
        )
        .into_owned()),
        None => Err(t!(
            "magnetic.mode.read_first",
            required = custom_mode_required_localized()
        )
        .into_owned()),
    }
}

/// Why the magnetic write is blocked, or `Ok` when the plan can be built.
/// Pure, so the button and the dialog share one rule.
///
/// Sem leitura nesta sessão não existe base — e sem base não existe plano.
pub fn write_gate(
    reading: Option<&MagneticReading>,
    same_board: bool,
    dirty: usize,
    busy: bool,
) -> Result<(), String> {
    let Some(reading) = reading else {
        return Err(t!("magnetic.gate.no_reading").into_owned());
    };
    if reading.fields.is_empty() {
        return Err(t!("magnetic.gate.no_fields").into_owned());
    }
    if !same_board {
        return Err(t!("magnetic.gate.other_board").into_owned());
    }
    if dirty == 0 {
        return Err(t!("magnetic.gate.no_edits").into_owned());
    }
    if busy {
        return Err(t!("magnetic.gate.busy").into_owned());
    }
    Ok(())
}

/// [`write_gate`] plus the Custom-mode requirement the per-key editor has.
pub fn write_gate_with_mode(
    reading: Option<&MagneticReading>,
    same_board: bool,
    dirty: usize,
    busy: bool,
    mode: Option<royuan_codec::magnetism_ctl::KeyMagnetismMode>,
) -> Result<(), String> {
    write_gate(reading, same_board, dirty, busy)?;
    custom_mode_gate(mode)
}

/// A reading the operator can edit: the block plus where it came from.
///
/// The profile is only the session's cursor — the `0xE5` request carries no
/// profile — but the draft is tied to it so changing the profile invalidates
/// what is on screen instead of writing a plan built from another screen.
#[derive(Clone, Debug)]
pub struct MagneticReading {
    pub vendor_id: u16,
    pub product_id: u16,
    pub profile: u8,
    pub model: MagneticModel,
    pub block: MagneticBlock,
    pub fields: Vec<MagneticField>,
    pub refused: Vec<String>,
    /// True only for the local example loaded in demo mode.
    pub fixture: bool,
}

impl MagneticReading {
    pub fn new(
        vendor_id: u16,
        product_id: u16,
        profile: u8,
        model: MagneticModel,
        read: MagneticRead,
    ) -> Self {
        let fields = read.fields();
        MagneticReading {
            vendor_id,
            product_id,
            profile,
            model,
            block: read.block,
            fields,
            refused: read.refused,
            fixture: false,
        }
    }

    /// A reading belongs to the exact board and profile it was taken from.
    pub fn valid_for(&self, vendor_id: u16, product_id: u16, profile: u8) -> bool {
        !self.fixture
            && self.vendor_id == vendor_id
            && self.product_id == product_id
            && self.profile == profile
    }

    pub fn value(&self, index: u16, field: MagneticField) -> Option<f32> {
        self.block.key(index).and_then(|key| key.get(field))
    }

    /// O rótulo que o plano e o diálogo mostram: a leitura foi da placa ou é o
    /// exemplo local.
    pub fn base_label(&self) -> &'static str {
        if self.fixture {
            "exemplo local (fixture) — nunca escreve"
        } else {
            "leitura da placa (0xE5, esta sessão)"
        }
    }

    /// Localized form of [`MagneticReading::base_label`].
    pub fn base_label_localized(&self) -> String {
        if self.fixture {
            t!("magnetic.base.fixture").into_owned()
        } else {
            t!("magnetic.base.board").into_owned()
        }
    }

    /// A local example, labelled as such wherever it is drawn. Every field the
    /// page can show except the two the HE65 V2 does not report is filled, so
    /// the table demonstrates the "hide what the model does not have" rule.
    pub fn fixture(model: MagneticModel) -> Self {
        let mut block = MagneticBlock::empty(model);
        for (index, key) in block.keys.iter_mut().enumerate() {
            if !layout::is_drawn(index as u8) {
                continue;
            }
            let base = [1.6f32, 1.8, 2.0, 2.2, 2.4, 2.6][index % 6];
            let _ = key.set(MagneticField::Travel, Some(base));
            let _ = key.set(MagneticField::Lift, Some((base + 0.6).min(4.0)));
            let _ = key.set(MagneticField::RtPress, Some((base - 0.2).max(0.1)));
            let _ = key.set(MagneticField::RtLift, Some((base - 0.5).max(0.1)));
            let _ = key.set(MagneticField::DeadZone, Some(0.1));
        }
        let fields = model
            .fields()
            .into_iter()
            .filter(|field| block.keys.iter().any(|key| key.get(*field).is_some()))
            .collect();
        MagneticReading {
            vendor_id: 0x3151,
            product_id: 0x5030,
            profile: 0,
            model,
            block,
            fields,
            refused: Vec::new(),
            fixture: true,
        }
    }
}

/// The provenance of a plan's base: a live/this-session reading, or the
/// labelled local example. A plan never exists without one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MagneticBaseSource {
    Board,
    Fixture,
}

impl MagneticBaseSource {
    pub fn from_reading(reading: &MagneticReading) -> Self {
        if reading.fixture {
            MagneticBaseSource::Fixture
        } else {
            MagneticBaseSource::Board
        }
    }

    pub fn label(&self) -> String {
        match self {
            MagneticBaseSource::Board => t!("magnetic.base.board").into_owned(),
            MagneticBaseSource::Fixture => t!("magnetic.base.fixture").into_owned(),
        }
    }
}

/// Rebuild the `0x65` frames a field's 256-byte image would have been sent in.
///
/// The decoder in the codec works on write frames; the read side hands over raw
/// 64-byte pages. Rebuilding the 56-byte page headers is the whole translation,
/// and it keeps a single tested decoder for both directions.
pub fn wire_frames(sub: u8, bytes: &[u8]) -> Vec<[u8; REPORT_LEN]> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let pages = bytes.len().div_ceil(MAGNETIC_PAGE_PAYLOAD);
    let mut frames = Vec::with_capacity(pages);
    for page in 0..pages {
        let start = page * MAGNETIC_PAGE_PAYLOAD;
        let end = (start + MAGNETIC_PAGE_PAYLOAD).min(bytes.len());
        let mut frame = [0u8; REPORT_LEN];
        frame[0] = MAGNETIC_SET_OPCODE;
        frame[1] = sub;
        frame[2] = 1;
        frame[3] = page as u8;
        frame[4] = u8::from(page + 1 == pages);
        frame[MAGNETIC_HEADER_LEN..MAGNETIC_HEADER_LEN + (end - start)]
            .copy_from_slice(&bytes[start..end]);
        frame[7] = checksum_bit7(&frame);
        frames.push(frame);
    }
    frames
}

/// The narrow hardware slice the magnetic read/write needs.
pub trait MagneticIo {
    /// One `0xE5` page of one field: a whole 64-byte bare reply.
    fn read_page(&mut self, field: MagneticField, page: u8)
        -> Result<[u8; REPORT_LEN], String>;

    /// One `0x65` frame, with the vendor cadence.
    fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;
}

/// Read `fields` (four bare pages each) and decode them.
///
/// A field that fails — the board echoes the request, a page is short, the
/// decoded value is outside its range — is refused with its reason and the
/// other fields still land. Nothing is ever filled in for a refused field.
pub fn read_fields(
    io: &mut dyn MagneticIo,
    model: MagneticModel,
    fields: &[MagneticField],
) -> MagneticRead {
    let mut block = MagneticBlock::empty(model);
    let mut refused = Vec::new();
    for &field in fields {
        let mut bytes = Vec::with_capacity(model.block_bytes());
        let mut failure = None;
        for page in 0..MAGNETIC_READ_PAGES {
            match io.read_page(field, page) {
                Ok(reply) => bytes.extend_from_slice(&reply),
                Err(reason) => {
                    failure = Some(reason);
                    break;
                }
            }
        }
        let Some(reason) = failure else {
            let frames = wire_frames(field.sub(), &bytes);
            match MagneticBlock::decode(model, &frames) {
                Ok(partial) => {
                    for key in &partial.keys {
                        if let Some(mm) = key.get(field) {
                            if let Some(target) = block.key_mut(key.index) {
                                let _ = target.set(field, Some(mm));
                            }
                        } else if let Some(raw) = partial.raw_count(key.index, field) {
                            // Keep the sentinel byte (`0xFFFF`/`0x0000`) so a
                            // later write resends the hole instead of zeroing
                            // a key the board never gave a value for.
                            block.set_raw_count(key.index, field, raw);
                        }
                    }
                }
                Err(error) => refused.push(format!("{}: {error}", field_short_localized(field))),
            }
            continue;
        };
        refused.push(format!("{}: {reason}", field_short_localized(field)));
    }
    MagneticRead { block, refused }
}

/// Read every field the model can carry.
pub fn read_block(io: &mut dyn MagneticIo, model: MagneticModel) -> MagneticRead {
    read_fields(io, model, &model.fields())
}

/// One field's 256-byte wire image (two little-endian bytes per key, absent =
/// zero), used to tell which pages of a plan really changed.
fn field_wire_bytes(block: &MagneticBlock, field: MagneticField) -> Vec<u8> {
    let mut out = Vec::with_capacity(block.model.block_bytes());
    for index in 0..block.model.keys {
        let mm = block.key(index).and_then(|key| key.get(field));
        let counts = match mm {
            Some(mm) => mm_to_counts(mm, block.model.precision).unwrap_or(0),
            // A hole keeps the byte the board sent (`0xFFFF` stays `0xFFFF`),
            // so the before/after comparison sees the real page.
            None => block.raw_count(index, field).unwrap_or(0),
        };
        out.extend_from_slice(&counts.to_le_bytes());
    }
    out
}

/// Indices into `frames` whose 56-byte payload differs from the same page of
/// `before`. A field that was entirely absent before has a zero image, so its
/// pages count as changed.
pub fn changed_pages(frames: &[[u8; REPORT_LEN]], before: &MagneticBlock) -> Vec<usize> {
    let mut out = Vec::new();
    for (index, frame) in frames.iter().enumerate() {
        let Some(field) = MagneticField::from_sub(frame[1]) else {
            out.push(index);
            continue;
        };
        let image = field_wire_bytes(before, field);
        let start = frame[3] as usize * MAGNETIC_PAGE_PAYLOAD;
        if start >= image.len() {
            out.push(index);
            continue;
        }
        let end = (start + MAGNETIC_PAGE_PAYLOAD).min(image.len());
        let len = end - start;
        if frame[MAGNETIC_HEADER_LEN..MAGNETIC_HEADER_LEN + len] != image[start..end] {
            out.push(index);
        }
    }
    out
}

/// Recusa um frame que difira da leitura fora das teclas editadas, no campo
/// dele. É a prova de "só a tecla alvo muda", byte a byte, aplicada ao plano.
fn ensure_frames_touch_only(
    frames: &[[u8; REPORT_LEN]],
    before: &MagneticBlock,
    changed: &BTreeMap<MagneticField, BTreeSet<u16>>,
) -> Result<(), String> {
    for frame in frames {
        let Some(field) = MagneticField::from_sub(frame[1]) else {
            return Err(t!(
                "magnetic.plan.frame_unknown_field",
                sub = frame[1]
            )
            .into_owned());
        };
        let Some(allowed) = changed.get(&field) else {
            return Err(t!(
                "magnetic.plan.frame_field_not_draft",
                field = field_short_localized(field)
            )
            .into_owned());
        };
        let image = field_wire_bytes(before, field);
        let start = frame[3] as usize * MAGNETIC_PAGE_PAYLOAD;
        if start >= image.len() {
            continue;
        }
        let end = (start + MAGNETIC_PAGE_PAYLOAD).min(image.len());
        for (offset, (got, want)) in frame[MAGNETIC_HEADER_LEN..MAGNETIC_HEADER_LEN + (end - start)]
            .iter()
            .zip(&image[start..end])
            .enumerate()
        {
            if got == want {
                continue;
            }
            let key = ((start + offset) / 2) as u16;
            if !allowed.contains(&key) {
                return Err(t!(
                    "magnetic.plan.collateral_refused",
                    key = key,
                    field = field_short_localized(field)
                )
                .into_owned());
            }
        }
    }
    Ok(())
}

/// Teclas fora do plano que não voltaram com o valor da leitura. Vazio é o
/// esperado: o plano mexe numa tecla só.
fn collateral_changes(plan: &MagneticPlan, got: &MagneticBlock) -> Vec<(u16, MagneticField)> {
    let mut out = Vec::new();
    for index in 0..plan.magnetic.keys {
        for field in plan.magnetic.fields() {
            if plan.keys.contains(&index) && plan.fields.contains(&field) {
                continue;
            }
            // Só se compara o que a leitura tinha: um campo que ela não trouxe
            // não tem base, e inventar uma comparação seria pior que ignorar.
            let Some(before) = wire_count(&plan.before, index, field) else {
                continue;
            };
            if wire_count(got, index, field) != Some(before) {
                out.push((index, field));
            }
        }
    }
    out
}

/// O count de fio de uma tecla: o valor em mm, ou a sentinela que a leitura
/// lembrou.
fn wire_count(block: &MagneticBlock, index: u16, field: MagneticField) -> Option<u16> {
    let key = block.key(index)?;
    match key.get(field) {
        Some(mm) => mm_to_counts(mm, block.model.precision).ok(),
        None => block.raw_count(index, field),
    }
}

/// One committed magnetic edit, with every frame the dialog shows.
#[derive(Clone, Debug)]
pub struct MagneticPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub profile: u8,
    pub magnetic: MagneticModel,
    /// De onde veio a base lida (placa ou fixture).
    pub base: MagneticBaseSource,
    /// Fields whose values changed, in vendor write order.
    pub fields: Vec<MagneticField>,
    /// Keys touched by at least one field, ascending.
    pub keys: Vec<u16>,
    pub before: MagneticBlock,
    /// The full block the read-back must show.
    pub after: MagneticBlock,
    /// Only the changed fields, each cut in the codec's five 56-byte pages.
    pub frames: Vec<[u8; REPORT_LEN]>,
    /// Indices into `frames` whose payload actually differs from `before`.
    pub changed_pages: Vec<usize>,
    pub dry_run: bool,
    /// Where the mandatory pre-write capture goes.
    pub backup_path: PathBuf,
}

impl MagneticPlan {
    pub fn pages(&self) -> usize {
        self.frames.len()
    }

    pub fn total_bytes(&self) -> usize {
        self.frames.len() * REPORT_LEN
    }

    pub fn frame_hexes(&self) -> Vec<String> {
        self.frames.iter().map(|frame| hex(frame)).collect()
    }

    /// The dialog's list: one line per changed page, with its sub and page.
    pub fn changed_frame_lines(&self) -> Vec<String> {
        self.changed_pages
            .iter()
            .filter_map(|index| self.frames.get(*index))
            .map(|frame| {
                t!(
                    "magnetic.plan.changed_line",
                    sub = format!("{:3}", frame[1]),
                    page = frame[3],
                    hex = hex(frame)
                )
                .into_owned()
            })
            .collect()
    }

    pub fn key_list(&self) -> String {
        const MAX: usize = 12;
        let mut list: Vec<String> = self
            .keys
            .iter()
            .take(MAX)
            .map(|index| key_name(*index))
            .collect();
        if self.keys.len() > MAX {
            list.push(format!("+{}", self.keys.len() - MAX));
        }
        list.join(", ")
    }

    /// The confirmation token. Only this method produces one, and [`execute`]
    /// accepts nothing else.
    pub fn confirm(self) -> ConfirmedMagnetic {
        Confirmed::new(self, ConfirmView::default())
    }

    pub fn backup_label(&self) -> String {
        self.backup_path.display().to_string()
    }

    /// De onde veio a base do plano; o diálogo mostra junto das teclas.
    pub fn base_label(&self) -> String {
        self.base.label()
    }
}

/// Build a plan from the read block and the operator's draft.
///
/// Every edit was already range-checked and snapped by [`set_cell`] /
/// [`apply_value`]; this function re-checks the block and refuses a plan that
/// would send nothing. Frames are the codec's `encode()` of the changed fields
/// only, so a lift value the operator did not touch is never written back.
pub fn build_plan(
    reading: &MagneticReading,
    draft: &MagneticBlock,
    profile: u8,
    dry_run: bool,
    backup_path: PathBuf,
) -> Result<MagneticPlan, String> {
    if reading.fields.is_empty() {
        return Err(t!("magnetic.plan.no_fields_board").into_owned());
    }
    if reading.fixture && !dry_run {
        return Err(t!("magnetic.plan.fixture_not_board").into_owned());
    }
    if !reading.fixture && reading.profile != profile {
        return Err(t!("magnetic.plan.other_profile").into_owned());
    }
    draft.validate().map_err(|error| error.to_string())?;
    let model = reading.model;
    let mut fields = Vec::new();
    let mut keys: BTreeSet<u16> = BTreeSet::new();
    let mut changed: BTreeMap<MagneticField, BTreeSet<u16>> = BTreeMap::new();
    for field in model.fields() {
        let mut field_keys: BTreeSet<u16> = BTreeSet::new();
        for index in 0..model.keys {
            let before = reading.block.key(index).and_then(|key| key.get(field));
            let after = draft.key(index).and_then(|key| key.get(field));
            if !same_mm(before, after) {
                field_keys.insert(index);
            }
        }
        if field_keys.is_empty() {
            continue;
        }
        // O campo tem de ter vindo na leitura: um campo todo sem valor não é
        // base, e gravar sobre ele apagaria as teclas.
        if reading
            .block
            .keys
            .iter()
            .all(|key| key.get(field).is_none())
        {
            return Err(t!(
                "magnetic.plan.field_missing_base",
                field = field_short_localized(field)
            )
            .into_owned());
        }
        keys.extend(field_keys.iter().copied());
        changed.insert(field, field_keys);
        fields.push(field);
    }
    if fields.is_empty() {
        return Err(t!("magnetic.plan.nothing_changed").into_owned());
    }

    // A field that did not change stays out of the frames entirely: the codec
    // writes a whole 256-byte array per field, so encoding the draft as-is
    // would rewrite untouched fields with values the operator never reviewed.
    let mut changed_block = draft.clone();
    for field in model.fields() {
        if fields.contains(&field) {
            continue;
        }
        changed_block.clear_field(field);
    }
    let frames = changed_block.encode().map_err(|error| match error {
        royuan_codec::magnetic::MagneticError::UnsetKey { index, .. } => t!(
            "magnetic.plan.unread_key",
            index = index
        )
        .into_owned(),
        other => other.to_string(),
    })?;
    if frames.is_empty() {
        return Err(t!("magnetic.plan.no_frames").into_owned());
    }
    // A trava do contrato: fora das teclas do rascunho, cada byte tem de ser o
    // da leitura. Se o encode mexeu em outra tecla, o plano é recusado aqui.
    ensure_frames_touch_only(&frames, &reading.block, &changed)?;
    let pages = changed_pages(&frames, &reading.block);

    Ok(MagneticPlan {
        vendor_id: reading.vendor_id,
        product_id: reading.product_id,
        model: t!("magnetic.plan.model_title", model = model_name(reading)).into_owned(),
        profile,
        magnetic: model,
        base: MagneticBaseSource::from_reading(reading),
        fields,
        keys: keys.into_iter().collect(),
        before: reading.block.clone(),
        after: draft.clone(),
        frames,
        changed_pages: pages,
        dry_run,
        backup_path,
    })
}

/// The model label the dialog shows: the USB pair plus the block shape.
fn model_name(reading: &MagneticReading) -> String {
    t!(
        "magnetic.plan.model_name",
        pair = format!("{:04x}:{:04x}", reading.vendor_id, reading.product_id),
        slots = reading.model.keys,
        step = mm_number(reading.model.precision.mm_per_count(), 2)
    )
    .into_owned()
}

/// Read-back comparison: the touched cells must land, and **no other key may
/// have moved**. A collateral change is a failure with the affected keys named.
fn compares(plan: &MagneticPlan, got: &MagneticBlock) -> Option<String> {
    let mut differences = Vec::new();
    for index in &plan.keys {
        for field in &plan.fields {
            let want = plan.after.key(*index).and_then(|key| key.get(*field));
            let have = got.key(*index).and_then(|key| key.get(*field));
            if !same_mm(want, have) {
                differences.push(
                    t!(
                        "magnetic.compare.cell_diff",
                        key = key_name(*index),
                        field = field_short_localized(*field),
                        want = mm_text(want),
                        have = mm_text(have)
                    )
                    .into_owned(),
                );
            }
        }
    }
    let collateral = collateral_changes(plan, got);
    if !collateral.is_empty() {
        const MAX: usize = 8;
        let mut keys: Vec<u16> = collateral.iter().map(|(key, _)| *key).collect();
        keys.sort_unstable();
        keys.dedup();
        let mut list: Vec<String> = keys
            .iter()
            .take(MAX)
            .map(|key| {
                let fields: Vec<String> = collateral
                    .iter()
                    .filter(|(index, _)| index == key)
                    .map(|(_, field)| field_short_localized(*field))
                    .collect();
                t!(
                    "magnetic.compare.collateral_key",
                    key = key,
                    fields = fields.join(", ")
                )
                .into_owned()
            })
            .collect();
        if keys.len() > MAX {
            list.push(t!("magnetic.compare.more_keys", count = keys.len() - MAX).into_owned());
        }
        differences.push(
            t!(
                "magnetic.compare.collateral_fail",
                count = keys.len(),
                list = list.join(", ")
            )
            .into_owned(),
        );
    }
    if differences.is_empty() {
        None
    } else {
        Some(differences.into_iter().take(5).collect::<Vec<_>>().join(" · "))
    }
}

impl<'io> WriteFlow<dyn MagneticIo + 'io> for MagneticPlan {
    type Before = MagneticBlock;
    type ReadBack = MagneticBlock;
    type Mismatch = TextMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    /// The plan already carries the block the operator reviewed.
    fn read_before(&self, _io: &mut (dyn MagneticIo + 'io)) -> Result<MagneticBlock, String> {
        Ok(self.before.clone())
    }

    fn send_all(
        &self,
        io: &mut (dyn MagneticIo + 'io),
    ) -> Result<usize, (usize, String)> {
        let mut sent = 0;
        for frame in &self.frames {
            if let Err(reason) = io.send(frame) {
                return Err((sent, reason));
            }
            sent += 1;
        }
        Ok(sent)
    }

    /// Reads **every** field the model carries, not just the changed ones: the
    /// read-back has to prove the other fields did not move.
    fn reread(&self, io: &mut (dyn MagneticIo + 'io)) -> Result<MagneticBlock, String> {
        let read = read_block(io, self.magnetic);
        if read.fields().is_empty() {
            return Err(t!(
                "magnetic.reread.no_fields",
                reasons = read.refused.join("; ")
            )
            .into_owned());
        }
        Ok(read.block)
    }

    fn compare(&self, got: &MagneticBlock) -> Verdict<TextMismatch> {
        match compares(self, got) {
            None => Verdict::Landed,
            Some(difference) => Verdict::Mismatch(TextMismatch {
                    expected: t!(
                    "magnetic.compare.expected_text",
                    count = self.keys.len(),
                    fields = self
                        .fields
                        .iter()
                        .map(|field| field_short_localized(*field))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
                .into_owned(),
                got: difference,
            }),
        }
    }

    fn simulated(&self) -> (Option<MagneticBlock>, Option<MagneticBlock>) {
        (Some(self.before.clone()), None)
    }
}

/// What one magnetic write did.
#[derive(Clone, Debug, PartialEq)]
pub struct MagneticOutcome {
    pub verdict: Verdict<TextMismatch>,
    pub sent: usize,
    pub before: Option<MagneticBlock>,
    pub read_back: Option<MagneticBlock>,
}

/// One write: (backup) then before, frames, read-back, comparison.
pub fn execute(io: &mut dyn MagneticIo, accepted: &ConfirmedMagnetic) -> MagneticOutcome {
    let plan = accepted.plan();
    let flow = writeflow::run(plan, io);
    MagneticOutcome {
        verdict: flow.verdict,
        sent: flow.sent,
        before: flow.before,
        read_back: flow.read_back,
    }
}

/// The gate the backup must pass: the region exists, was captured, and carries
/// at least the block's bytes. Pure, so "no backup, no send" is a test.
pub fn magnetic_backup_gate(summary: &BackupSummary, expected: usize) -> Result<PathBuf, String> {
    let Some(line) = summary.regions.iter().find(|line| line.kind == "magnetic") else {
        return Err(t!(
            "magnetic.backup.missing_region",
            path = summary.path.display()
        )
        .into_owned());
    };
    if !line.supported {
        return Err(t!(
            "magnetic.backup.capture_failed",
            reason = line
                .reason
                .clone()
                .unwrap_or_else(|| t!("magnetic.backup.reason_unknown").into_owned())
        )
        .into_owned());
    }
    if line.bytes < expected {
        return Err(t!(
            "magnetic.backup.too_small",
            bytes = line.bytes,
            expected = expected
        )
        .into_owned());
    }
    Ok(summary.path.clone())
}

/// Run a confirmed plan with the mandatory pre-write capture.
///
/// `backup` is the caller's existing capture path (the region API in
/// [`crate::session`]); it runs **before** the first frame and its failure
/// aborts the write with `io` untouched. Dry-run never calls it: nothing is
/// sent, so there is nothing to undo.
pub fn write_checked<F>(
    accepted: &ConfirmedMagnetic,
    io: &mut dyn MagneticIo,
    backup: F,
) -> Result<MagneticOutcome, String>
where
    F: FnOnce(&Path) -> Result<BackupSummary, String>,
{
    let plan = accepted.plan();
    if !plan.dry_run {
        let summary = backup(&plan.backup_path)?;
        magnetic_backup_gate(&summary, plan.magnetic.block_bytes())?;
    }
    Ok(execute(io, accepted))
}

/// The dialog for one magnetic plan.
pub fn confirm_view_magnetic(plan: &MagneticPlan) -> ConfirmView {
    let pages = plan.pages();
    let primary = if plan.dry_run {
        confirm_send_label(true).to_string()
    } else {
        t!("magnetic.confirm.send_frames", pages = pages).into_owned()
    };
    let fields = plan
        .fields
        .iter()
        .map(|field| field_short_localized(*field))
        .collect::<Vec<_>>()
        .join(", ");
    let mut view = ConfirmView::new(plan.model.clone(), primary)
        .row(
            &t!("magnetic.confirm.row_board").into_owned(),
            format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id)
        )
        .row(
            &t!("magnetic.confirm.row_profile").into_owned(),
            format!("{}", plan.profile + 1)
        )
        .row(&t!("magnetic.confirm.row_base").into_owned(), plan.base_label())
        .row(
            &t!("magnetic.confirm.row_keys").into_owned(),
            format!("{} · {}", plan.keys.len(), plan.key_list()),
        )
        .row(&t!("magnetic.confirm.row_fields").into_owned(), fields)
        .row(
            &t!("magnetic.confirm.row_total").into_owned(),
            t!(
                "magnetic.confirm.total_line",
                pages = pages,
                changed = plan.changed_pages.len()
            )
            .into_owned(),
        )
        .row(
            &t!("magnetic.confirm.row_backup_before").into_owned(),
            plan.backup_label(),
        )
        .frame_caption(t!("magnetic.confirm.frame_caption").into_owned());
    for line in plan.changed_frame_lines() {
        view = view.frame(line);
    }
    view.hint(t!("magnetic.confirm.hint").into_owned())
        .note(t!("magnetic.confirm.capture_note").into_owned())
        .warning(t!("magnetic.confirm.unverified").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("magnetic.confirm.dry_note").into_owned())
}

/// The page state: one reading, one editable draft, one selection.
pub(crate) struct MagneticPage {
    pub(crate) reading: Option<MagneticReading>,
    /// The operator's copy of the block; edits never touch `reading.block`.
    pub(crate) draft: Option<MagneticBlock>,
    pub(crate) field: Option<MagneticField>,
    pub(crate) selected: BTreeSet<u16>,
    pub(crate) apply_value: f32,
    pub(crate) last: Option<(MagneticPlan, MagneticOutcome)>,
    /// Column the spreadsheet is ordered by; `None` = slot order.
    pub(crate) sort: Option<TableSort>,
    /// Destination typed for the read-only CSV export.
    pub(crate) csv_path: String,
    /// Rascunho do DKS de quatro funções (tabela magnética de 16 bytes).
    pub(crate) dks: crate::dks_editor::DksDraft,
}

impl Default for MagneticPage {
    fn default() -> Self {
        Self {
            reading: None,
            draft: None,
            field: None,
            selected: BTreeSet::new(),
            apply_value: field_default(MagneticField::Travel),
            last: None,
            sort: None,
            csv_path: String::new(),
            dks: crate::dks_editor::DksDraft::default(),
        }
    }
}

impl MagneticPage {
    pub(crate) fn clear(&mut self) {
        self.reading = None;
        self.draft = None;
        self.field = None;
        self.selected.clear();
        self.apply_value = field_default(MagneticField::Travel);
    }

    pub(crate) fn load_fixture(&mut self, model: MagneticModel) {
        let reading = MagneticReading::fixture(model);
        self.field = reading.fields.first().copied();
        self.draft = Some(reading.block.clone());
        self.selected.clear();
        self.reading = Some(reading);
    }

    pub(crate) fn reset_draft(&mut self) {
        self.draft = self.reading.as_ref().map(|reading| reading.block.clone());
    }

    #[cfg(test)]
    pub(crate) fn dirty_keys(&self) -> Vec<u16> {
        let (Some(reading), Some(draft)) = (&self.reading, &self.draft) else {
            return Vec::new();
        };
        let mut keys = Vec::new();
        for index in 0..reading.model.keys {
            let changed = reading.model.fields().into_iter().any(|field| {
                let before = reading.block.key(index).and_then(|key| key.get(field));
                let after = draft.key(index).and_then(|key| key.get(field));
                !same_mm(before, after)
            });
            if changed {
                keys.push(index);
            }
        }
        keys
    }

    /// Deterministic edits for the screenshot modal: five keys spanning all
    /// five pages of the travel field, and two dead-zone cells.
    pub(crate) fn demo_edits(&mut self) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        for index in [1u16, 40, 70, 100, 127] {
            let _ = set_cell(draft, index, MagneticField::Travel, 1.2);
            self.selected.insert(index);
        }
        for index in [40u16, 100] {
            let _ = set_cell(draft, index, MagneticField::DeadZone, 0.2);
        }
        self.field = Some(MagneticField::Travel);
        self.apply_value = 1.2;
    }

    /// The page's one entry point, same swap the other pages use.
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, app: &mut GuiApp) -> Option<Action> {
        std::mem::swap(&mut app.pages.magnetic, self);
        app.magnetic_editor(ui);
        std::mem::swap(&mut app.pages.magnetic, self);
        None
    }
}

impl GuiApp {
    /// `Ler da placa` for the magnetic block. Demo answers with the labelled
    /// fixture and opens no HID; every other path is the worker.
    pub(crate) fn read_magnetic_board(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("device.none_selected").into_owned());
            return;
        };
        if !board.is_keyboard() {
            self.note(
                false,
                t!("magnetic.read.not_gen2_keyboard").into_owned(),
            );
            return;
        }
        let model = MagneticModel::HE65_V2;
        if self.is_demo() {
            self.pages.magnetic.load_fixture(model);
            self.note(
                true,
                t!("magnetic.read.demo_note").into_owned(),
            );
            return;
        }
        if board.family_key != Some("gen2") {
            self.note(
                false,
                t!("magnetic.read.other_family").into_owned(),
            );
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        let profile = self.profile;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::MagneticRead(session::read_magnetic(
                vid, pid, profile, model,
            )));
        });
        if let Err(error) = self.start(
            t!("magnetic.job.reading").into_owned(),
            rx,
        ) {
            self.note(false, error);
        }
    }

    /// Build the plan and open the one dialog. The write button only exists
    /// when the draft differs from the reading and the block answered.
    pub(crate) fn open_confirm_for_magnetic(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("device.none_selected").into_owned());
            return;
        };
        let Some(reading) = self.pages.magnetic.reading.clone() else {
            self.note(false, t!("magnetic.confirm.read_first").into_owned());
            return;
        };
        if !reading.fixture
            && !reading.valid_for(board.vendor_id, board.product_id, self.profile)
        {
            self.note(
                false,
                t!("magnetic.confirm.stale_reading").into_owned(),
            );
            return;
        }
        let Some(draft) = self.pages.magnetic.draft.clone() else {
            self.note(false, t!("magnetic.confirm.nothing_edited").into_owned());
            return;
        };
        let dry_run = self.dry_run || self.is_demo();
        if let Err(refusal) = gates::gate_write(self.advanced, dry_run) {
            self.note(false, refusal.message_localized());
            return;
        }
        let path = session::default_backup_path(board.vendor_id, board.product_id);
        match build_plan(&reading, &draft, self.profile, dry_run, path) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Magnetic(plan.clone()),
                    confirm_view_magnetic(&plan),
                ));
            }
            Err(error) => self.note(
                false,
                t!("magnetic.confirm.cannot_write", error = error).into_owned(),
            ),
        }
    }

    /// Marca a tecla avançada para restauração no rascunho do Teclado.
    ///
    /// O botão Restaurar da guarda chama isto: o slot recebe o valor `0x0A 0x02`
    /// do fornecedor no rascunho e o cursor vai para ele. Nada é enviado — o
    /// Confirmar da aba Teclado continua sendo o único caminho para a placa.
    pub(crate) fn restore_advanced_key(&mut self, slot: u8) -> bool {
        let Some(layer) = self.pages.keyboard.layer.as_mut() else {
            self.note(
                false,
                crate::keyguard::GuardRefusal::LayerMissing.message_localized(),
            );
            return false;
        };
        let index = usize::from(slot);
        if index >= layer.slots.len() {
            self.note(
                false,
                t!("magnetic.restore.outside_layer", slot = slot).into_owned(),
            );
            return false;
        }
        layer.slots[index] = crate::keyguard::restore_slot();
        self.select_slot(slot);
        self.note(
            true,
            t!("magnetic.restore.applied", slot = slot).into_owned(),
        );
        true
    }

    pub(crate) fn execute_magnetic_write(&mut self, plan: MagneticPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Magnetic,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::MagneticKeys, &refusal);
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = execute(&mut writeflow::NullIo, &accepted);
            self.pages.magnetic.last = Some((plan, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::MagneticKeys,
                0,
                t!("magnetic.simulated_notice").into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_magnetic(&accepted)
                .map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::MagneticWritten(result));
        });
        if let Err(error) = self.start(t!("magnetic.job.sending").into_owned(), rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::MagneticKeys,
                error,
            ));
        }
    }

    /// The page inside the keyboard's "Chaves Magnéticas" tab.
    pub(crate) fn magnetic_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;

        let Some(board) = self.board() else {
            ui.label(
                RichText::new(t!("device.none_selected").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            return;
        };
        if !board.is_keyboard() {
            self.honest_magnetic_page(
                ui,
                &t!(
                    "magnetic.board.not_gen2",
                    model = board.model,
                    family = board.family
                )
                .into_owned(),
            );
            return;
        }
        if board.family_key != Some("gen2") {
            self.honest_magnetic_page(
                ui,
                &t!(
                    "magnetic.board.other_family",
                    family = board.family
                )
                .into_owned(),
            );
            return;
        }
        if self.is_demo() && self.pages.magnetic.reading.is_none() {
            self.pages.magnetic.load_fixture(MagneticModel::HE65_V2);
        }
        if let Some(reading) = self.pages.magnetic.reading.as_ref() {
            if !reading.fixture
                && !reading.valid_for(board.vendor_id, board.product_id, self.profile)
            {
                self.pages.magnetic.clear();
                self.note(
                    false,
                    t!("magnetic.reading.discarded").into_owned(),
                );
            }
        }

        let reading = self.pages.magnetic.reading.clone();
        let mut read_clicked = false;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(t!("magnetic.title.actuation_per_key").into_owned())
                        .font(FontId::new(
                            theme.type_scale.heading,
                            FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.text),
                );
                ui.label(
                    RichText::new(if crate::debug::enabled() {
                        t!("magnetic.intro_debug").into_owned()
                    } else {
                        t!("magnetic.intro").into_owned()
                    })
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let can_read = !self.is_demo() && self.job.is_none();
                let read_button = t!("magnetic.read.button").into_owned();
                let read_hint = if self.is_demo() {
                    t!("magnetic.read.demo_tooltip").into_owned()
                } else {
                    t!("magnetic.read.busy_tooltip").into_owned()
                };
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    can_read,
                    &read_button,
                    &read_hint,
                )
                .clicked()
                {
                    read_clicked = true;
                }
                match &reading {
                    Some(reading) if reading.fixture => {
                        widgets::pill(ui, &theme, &t!("magnetic.pill.fixture").into_owned(), PillTone::Warn);
                    }
                    Some(_) => {
                        widgets::pill(ui, &theme, &t!("magnetic.pill.from_board").into_owned(), PillTone::Ok);
                    }
                    None => {
                        widgets::pill(ui, &theme, &t!("magnetic.pill.not_read").into_owned(), PillTone::Muted);
                    }
                }
                if !self.advanced {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("magnetic.pill.no_advanced").into_owned(),
                        PillTone::Warn,
                    );
                }
            });
        });
        if read_clicked {
            self.read_magnetic_board();
        }
        ui.add_space(6.0);

        let Some(reading) = self.pages.magnetic.reading.clone() else {
            ui.label(
                RichText::new(t!("magnetic.empty.note").into_owned())
                .size(theme.type_scale.small)
                .color(p.warn),
            );
            ui.add_space(6.0);
            let reason = write_gate(None, false, 0, self.job.is_some())
                .err()
                .unwrap_or_default();
            widgets::primary_button_enabled(
                ui,
                &theme,
                false,
                &t!("magnetic.review.button").into_owned(),
                &reason,
            );
            ui.label(
                RichText::new(t!("magnetic.reason_prefix", reason = reason).into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
            return;
        };

        for reason in &reading.refused {
            ui.label(
                RichText::new(t!("magnetic.refused_prefix", reason = reason).into_owned())
                    .size(theme.type_scale.small)
                    .color(p.warn),
            );
        }
        if reading.fields.is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(t!("magnetic.empty.no_fields_board").into_owned())
                .size(theme.type_scale.small)
                .color(p.danger),
            );
            return;
        }

        let Some(mut draft) = self.pages.magnetic.draft.clone() else {
            self.pages.magnetic.reset_draft();
            return;
        };
        let mut selected = std::mem::take(&mut self.pages.magnetic.selected);
        let mut field = self
            .pages
            .magnetic
            .field
            .filter(|field| reading.fields.contains(field))
            .unwrap_or(reading.fields[0]);
        let mut bulk_value = self.pages.magnetic.apply_value;
        let columns = table_fields(&reading);
        let mut sort = self.pages.magnetic.sort;
        let mut csv_path = std::mem::take(&mut self.pages.magnetic.csv_path);
        let mut csv_note: Option<(bool, String)> = None;
        let mut want_plan = false;
        let mut want_discard = false;
        let mut errors: Vec<String> = Vec::new();
        // A guarda de tecla avançada usa a camada do Teclado já lida: sem ela,
        // editar curso sobre DKS/MT/TGL/SnapKey/MDS fica recusado (não há como
        // saber o que a tecla guarda).
        let guard_slots: Option<Vec<KeySlot>> = self
            .pages
            .keyboard
            .layer
            .as_ref()
            .map(|layer| layer.slots.clone());
        let mut refused_advanced: Vec<u8> = Vec::new();
        let mut restore_request: Option<u8> = None;

        // ---- field selector, plus the bulk value
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t!("magnetic.selector.field_label").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            for candidate in &reading.fields {
                let active = *candidate == field;
                if ui
                    .selectable_label(active, field_short_localized(*candidate))
                    .on_hover_text(field_label_localized(*candidate))
                    .clicked()
                {
                    field = *candidate;
                    bulk_value = field_default(field);
                }
            }
        });
        let range = ui_range(field);
        let step = if field == MagneticField::Travel {
            reading
                .model
                .precision
                .mm_per_count()
                .max(TRAVEL_STEP_MM)
        } else {
            0.01
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t!("magnetic.bulk.value_label").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            ui.add(
                egui::Slider::new(&mut bulk_value, range.min..=range.max)
                    .step_by(f64::from(step))
                    .fixed_decimals(2)
                    .custom_formatter(|n, _| mm_number(n as f32, 2))
                    .custom_parser(|s| s.replace(',', ".").trim_end_matches(" mm").trim().parse().ok())
                    .suffix(" mm"),
            );
            let count = selected.len();
            let apply = ui
                .add_enabled(
                    count > 0,
                    egui::Button::new(t!("magnetic.bulk.apply_counted", count = count).into_owned()),
                )
                .on_disabled_hover_text(t!("magnetic.bulk.need_one").into_owned());
            if apply.clicked() {
                let keys: Vec<u16> = selected.iter().copied().collect();
                match crate::keyguard::guard_many(
                    guard_slots.as_deref(),
                    &keys,
                    crate::keyguard::EditTarget::Travel,
                ) {
                    Err(refusal @ crate::keyguard::GuardRefusal::LayerMissing) => {
                        errors.push(refusal.message_localized())
                    }
                    Err(crate::keyguard::GuardRefusal::OutOfLayer { slot }) => {
                        errors.push(t!("magnetic.bulk.outside_layer", slot = slot).into_owned())
                    }
                    Err(_) => {
                        for key in &keys {
                            if crate::keyguard::guard(
                                guard_slots.as_deref(),
                                *key,
                                crate::keyguard::EditTarget::Travel,
                            )
                            .is_err()
                            {
                                refused_advanced.push(*key as u8);
                            }
                        }
                    }
                    Ok(()) => match apply_value(&mut draft, field, &keys, bulk_value) {
                        Ok(outcome) => {
                            self.note(
                                true,
                                t!(
                                    "magnetic.bulk.applied_line",
                                    field = field_short_localized(field),
                                    count = outcome.changed,
                                    value = mm_text(Some(bulk_value)),
                                    skipped = skipped_note(outcome.skipped)
                                )
                                .into_owned(),
                            );
                        }
                        Err(error) => errors.push(error),
                    },
                }
            }
            let all = ui
                .button(t!("magnetic.bulk.all128").into_owned())
                .on_hover_text(t!("magnetic.bulk.all128_hover").into_owned());
            if all.clicked() {
                let keys: Vec<u16> = (0..reading.model.keys).collect();
                if let Err(refusal @ crate::keyguard::GuardRefusal::LayerMissing) =
                    crate::keyguard::guard_many(
                        guard_slots.as_deref(),
                        &keys,
                        crate::keyguard::EditTarget::Travel,
                    )
                {
                    errors.push(refusal.message_localized());
                } else {
                    // Teclas avançadas ficam de fora (e são listadas para
                    // restaurar); as demais recebem o valor.
                    let mut allowed: Vec<u16> = Vec::with_capacity(keys.len());
                    for key in keys {
                        match crate::keyguard::guard(
                            guard_slots.as_deref(),
                            key,
                            crate::keyguard::EditTarget::Travel,
                        ) {
                            Ok(()) => allowed.push(key),
                            Err(_) => refused_advanced.push(key as u8),
                        }
                    }
                    match apply_value(&mut draft, field, &allowed, bulk_value) {
                        Ok(outcome) => self.note(
                            true,
                            t!(
                                "magnetic.bulk.applied_line",
                                field = field_short_localized(field),
                                count = outcome.changed,
                                skipped = skipped_note(outcome.skipped),
                                value = mm_text(Some(bulk_value))
                            )
                            .into_owned(),
                        ),
                        Err(error) => errors.push(error),
                    }
                }
            }
            let clear = ui.button(t!("magnetic.bulk.none_button").into_owned());
            if clear.clicked() {
                selected.clear();
            }
            let with_value = ui.button(t!("magnetic.bulk.with_value_button").into_owned());
            if with_value.clicked() {
                selected = (0..reading.model.keys)
                    .filter(|index| reading.value(*index, field).is_some())
                    .collect();
            }
        });

        // A guarda precisa da camada do Teclado; sem ela a edição é recusada,
        // então a página diz como desbloquear em vez de só falhar no clique.
        if guard_slots.is_none() {
            ui.label(
                RichText::new(t!("magnetic.guard.note").into_owned())
                .size(theme.type_scale.micro)
                .color(p.warn),
            );
        }

        // The DKS point, dragged along the travel ruler. It writes the same
        // `bulk_value` the row above uses — the drag prepares the edit, and
        // "Aplicar" is still what puts it in the draft, so nothing here is a
        // second write route.
        // Um só widget para travel, lift, RT e as duas zonas mortas: o rótulo
        // nomeia o campo em edição e a faixa vem do próprio campo, então a
        // zona morta usa 0.0..=1.0 sem um segundo slider divergente.
        let mut stage = bulk_value;
        let strip_inner = if field == MagneticField::DeadZone {
            t!("magnetic.strip.dead_zone").into_owned()
        } else {
            t!(
                "magnetic.strip.range",
                field = field.name(),
                min = range.min,
                max = range.max
            )
            .into_owned()
        };
        let strip_label = t!("magnetic.strip.label", range = strip_inner).into_owned();
        let dragged = canvas::dks_strip(
            ui,
            &theme,
            &strip_label,
            field.range(),
            reading.model.precision,
            &mut stage,
        );
        if dragged.changed() {
            bulk_value = stage;
        }

        ui.add_space(4.0);
        let mut cols = 3 + columns.len() as usize;
        if cols < 5 {
            cols = 5;
        }
        egui::ScrollArea::vertical()
            .id_salt("magnetic-tabela")
            .max_height(380.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("magnetic-teclas")
                    .num_columns(cols)
                    .striped(true)
                    .spacing([12.0, 3.0])
                    .show(ui, |ui| {
                        for column in TABLE_COLUMNS {
                            ui.label(
                                RichText::new(table_column_label_localized(column))
                                    .small()
                                    .strong(),
                            );
                        }
                        for candidate in &columns {
                            let marker = match sort {
                                Some(sort) if sort.field == *candidate => {
                                    if sort.ascending {
                                        " ▲"
                                    } else {
                                        " ▼"
                                    }
                                }
                                _ => "",
                            };
                            let header = format!("{}{}", field_short_localized(*candidate), marker);
                            if ui
                                .button(RichText::new(header).small().strong())
                                .on_hover_text(t!("magnetic.table.sort_hover").into_owned())
                                .clicked()
                            {
                                sort = Some(match sort {
                                    Some(current) if current.field == *candidate => TableSort {
                                        field: *candidate,
                                        ascending: !current.ascending,
                                    },
                                    _ => TableSort {
                                        field: *candidate,
                                        ascending: true,
                                    },
                                });
                            }
                        }
                        ui.label(
                            RichText::new(read_column_label_localized())
                                .small()
                                .strong(),
                        )
                        .on_hover_text(t!("magnetic.table.read_hover").into_owned());
                        ui.end_row();
                        for index in sorted_keys(&reading, sort) {
                            let value = reading.value(index, field);
                            let dirty = reading.model.fields().into_iter().any(|candidate| {
                                let before = reading
                                    .block
                                    .key(index)
                                    .and_then(|key| key.get(candidate));
                                let after =
                                    draft.key(index).and_then(|key| key.get(candidate));
                                !same_mm(before, after)
                            });
                            for column in TABLE_COLUMNS {
                                match column {
                                    TableColumn::Select => {
                                        let mut check = selected.contains(&index);
                                        if ui.checkbox(&mut check, "").changed() {
                                            if check {
                                                selected.insert(index);
                                            } else {
                                                selected.remove(&index);
                                            }
                                        }
                                    }
                                    TableColumn::Key => {
                                        let label = RichText::new(key_row_label(index))
                                            .size(theme.type_scale.small)
                                            .color(if dirty { p.accent_text } else { p.text });
                                        ui.label(label);
                                    }
                                }
                            }
                            for candidate in &columns {
                                let current = draft
                                    .key(index)
                                    .and_then(|key| key.get(*candidate));
                                match current {
                                    None => {
                                        ui.label(
                                            RichText::new("—")
                                                .size(theme.type_scale.small)
                                                .color(p.text_faint),
                                        );
                                    }
                                    Some(mm) => {
                                        let mut shown = mm;
                                        let candidate_range = candidate.range();
                                        let response = ui.add(
                                            egui::DragValue::new(&mut shown)
                                                .range(candidate_range.min..=candidate_range.max)
                                                .speed(0.01)
                                                .custom_formatter(|n, _| mm_number(n as f32, 2))
                                                .custom_parser(|s| {
                                                    s.replace(',', ".")
                                                        .trim_end_matches(" mm")
                                                        .trim()
                                                        .parse()
                                                        .ok()
                                                })
                                                .suffix(" mm"),
                                        );
                                        if response.changed() {
                                            // Tecla avançada (DKS/MT/TGL/
                                            // SnapKey/MDS): o curso não pode
                                            // ser editado por cima; a recusa
                                            // pede restaurar.
                                            match crate::keyguard::guard(
                                                guard_slots.as_deref(),
                                                index,
                                                crate::keyguard::EditTarget::Travel,
                                            ) {
                                                Err(_) => {
                                                    let slot = index as u8;
                                                    if !refused_advanced.contains(&slot) {
                                                        refused_advanced.push(slot);
                                                    }
                                                }
                                                Ok(()) => {
                                                    if let Err(error) = set_cell(
                                                        &mut draft,
                                                        index,
                                                        *candidate,
                                                        shown,
                                                    ) {
                                                        errors.push(error);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if value.is_none() {
                                ui.label(
                                    RichText::new(t!("magnetic.table.no_value").into_owned())
                                        .size(theme.type_scale.micro)
                                        .color(p.text_faint),
                                );
                            } else {
                                ui.label(
                                    RichText::new(mm_text(value))
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                );
                            }
                            ui.end_row();
                        }
                    });
            });

        // Teclas avançadas que a guarda barrou: a recusa é nomeada e vem com
        // o botão Restaurar, que só mexe no rascunho do Teclado.
        refused_advanced.sort_unstable();
        refused_advanced.dedup();
        if !refused_advanced.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(t!("magnetic.guard.refused_title").into_owned())
                .size(theme.type_scale.small)
                .color(p.warn),
            );
            for slot in &refused_advanced {
                let detail = crate::keyguard::guard(
                    guard_slots.as_deref(),
                    u16::from(*slot),
                    crate::keyguard::EditTarget::Travel,
                )
                .err()
                .map(|refusal| refusal.message_localized())
                .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(detail)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                    if ui
                        .button(
                            t!(
                                "magnetic.guard.restore_button",
                                label = crate::keyguard::restore_label_localized(),
                                slot = slot
                            )
                            .into_owned()
                        )
                        .on_hover_text(t!("magnetic.guard.restore_hover").into_owned())
                        .clicked()
                    {
                        restore_request = Some(*slot);
                    }
                });
            }
        }

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t!("magnetic.export.label").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            if csv_path.trim().is_empty() {
                csv_path = default_csv_path(board.vendor_id, board.product_id)
                    .display()
                    .to_string();
            }
            ui.add(
                egui::TextEdit::singleline(&mut csv_path)
                    .desired_width(250.0)
                    .hint_text(csv_path_hint_localized()),
            );
            if ui
                .button(t!("magnetic.export.button").into_owned())
                .on_hover_text(t!("magnetic.export.hover").into_owned())
                .clicked()
            {
                match export_csv(Path::new(csv_path.trim()), &reading, &columns) {
                    Ok(bytes) => {
                        csv_note = Some((
                            true,
                            t!(
                                "magnetic.export.saved",
                                path = csv_path.trim(),
                                bytes = bytes
                            )
                            .into_owned(),
                        ))
                    }
                    Err(error) => {
                        csv_note = Some((
                                false,
                                t!("magnetic.export.refused", error = error).into_owned(),
                            ));
                    }
                }
            }
        });

        ui.add_space(6.0);
        let dirty_count = {
            let mut count = 0usize;
            for index in 0..reading.model.keys {
                if reading.model.fields().into_iter().any(|candidate| {
                    let before = reading
                        .block
                        .key(index)
                        .and_then(|key| key.get(candidate));
                    let after = draft.key(index).and_then(|key| key.get(candidate));
                    !same_mm(before, after)
                }) {
                    count += 1;
                }
            }
            count
        };
        ui.horizontal_wrapped(|ui| {
            if dirty_count == 0 {
                ui.label(
                    RichText::new(t!("magnetic.draft.clean").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            } else {
                ui.label(
                    RichText::new(
                        t!(
                            "magnetic.draft.dirty_line",
                            count = dirty_count,
                            fields = reading.fields.len()
                        )
                        .into_owned(),
                    )
                    .size(theme.type_scale.small)
                    .color(p.accent_text)
                    .strong(),
                );
                if ui.button(t!("magnetic.draft.discard_button").into_owned()).clicked() {
                    want_discard = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let same_board = reading.fixture
                    || reading.valid_for(board.vendor_id, board.product_id, self.profile);
                let gate = write_gate_with_mode(
                    Some(&reading),
                    same_board,
                    dirty_count,
                    self.job.is_some(),
                    self.pages.calibration.mode,
                );
                let enabled = gate.is_ok();
                let reason = gate.err().unwrap_or_default();
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    enabled,
                    &t!("magnetic.review.button").into_owned(),
                    &reason,
                )
                .clicked()
                {
                    want_plan = true;
                }
            });
        });

        self.pages.magnetic.draft = Some(draft);
        self.pages.magnetic.selected = selected;
        self.pages.magnetic.field = Some(field);
        self.pages.magnetic.apply_value = bulk_value;
        self.pages.magnetic.sort = sort;
        self.pages.magnetic.csv_path = csv_path;
        if let Some((ok, message)) = csv_note {
            self.note(ok, message);
        }
        for error in errors {
            self.note(false, error);
        }
        if want_discard {
            self.pages.magnetic.reset_draft();
            self.note(true, t!("magnetic.draft.discarded_note").into_owned());
        }
        if want_plan {
            self.open_confirm_for_magnetic();
        }
        if let Some(slot) = restore_request {
            self.restore_advanced_key(slot);
        }
        ui.add_space(6.0);
        {
            // DKS de quatro funções: rascunho validado pelo codec, sem frame —
            // o motor 16-bytes ainda não tem página de escrita nesta UI.
            let theme = self.theme;
            let mut dks = self.pages.magnetic.dks;
            if crate::dks_editor::dks_card(ui, &theme, &mut dks) {
                self.note(
                    true,
                    t!("magnetic.draft.dks_note").into_owned(),
                );
            }
            self.pages.magnetic.dks = dks;
        }
        let status_line = self
            .pages
            .magnetic
            .last
            .as_ref()
            .and_then(|(_, outcome)| crate::magnetic_status::line_for_verdict(&outcome.verdict));
        crate::magnetic_status::card(ui, &theme, status_line);
        magnetic_outcome_ui(ui, &theme, self.pages.magnetic.last.as_ref());
    }

    /// The honest page for a board this codec cannot address: the title and the
    /// measured reason, with no write control at all.
    fn honest_magnetic_page(&mut self, ui: &mut egui::Ui, reason: &str) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(t!("magnetic.honest.title").into_owned())
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(reason)
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(6.0);
        widgets::pill(ui, &theme, &t!("magnetic.honest.pill").into_owned(), PillTone::Warn);
        ui.add_space(6.0);
        ui.label(
            RichText::new(t!("magnetic.honest.note").into_owned())
            .size(theme.type_scale.micro)
            .color(p.text_muted),
        );
    }
}

/// The outcome block under the table: same four verdicts as every page.
pub(crate) fn magnetic_outcome_ui(
    ui: &mut egui::Ui,
    theme: &Theme,
    last: Option<&(MagneticPlan, MagneticOutcome)>,
) {
    let p = theme.palette;
    let Some((plan, outcome)) = last else {
        return;
    };
    ui.add_space(8.0);
    ui.separator();
    ui.label(
        RichText::new(
            t!(
                "magnetic.outcome.last_line",
                keys = plan.keys.len(),
                pages = plan.pages()
            )
            .into_owned(),
        )
        .small()
        .color(p.text_muted),
    );
    match &outcome.verdict {
        Verdict::Simulated => {
            ui.label(
                RichText::new(t!("magnetic.outcome.simulated").into_owned())
                    .color(p.accent_text),
            );
            for line in plan.changed_frame_lines().into_iter().take(2) {
                ui.label(RichText::new(line).monospace().small());
            }
        }
        Verdict::Landed => {
            ui.label(
                RichText::new(
                    t!(
                        "magnetic.outcome.landed",
                        sent = outcome.sent
                    )
                    .into_owned(),
                )
                .color(p.ok),
            );
        }
        Verdict::Mismatch(mismatch) => {
            ui.label(
                RichText::new(t!("magnetic.outcome.mismatch_title").into_owned())
                    .strong()
                    .color(p.danger),
            );
            ui.label(
                RichText::new(
                    t!(
                        "magnetic.outcome.expected_line",
                        expected = mismatch.expected,
                        got = mismatch.got
                    )
                    .into_owned(),
                )
                    .monospace()
                    .small(),
            );
        }
        Verdict::Canceled => {
            ui.label(RichText::new(t!("magnetic.outcome.cancelled").into_owned()).color(p.warn));
        }
        Verdict::Failed(error) => {
            ui.label(
                RichText::new(t!("magnetic.outcome.failed", error = error).into_owned())
                    .color(p.danger),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::magnetism_ctl::KeyMagnetismMode;

    #[test]
    fn per_key_edit_requires_the_custom_mode_and_an_unread_mode_too() {
        assert!(custom_mode_gate(Some(KeyMagnetismMode::Custom)).is_ok());
        let preset = custom_mode_gate(Some(KeyMagnetismMode::Gaming)).unwrap_err();
        assert!(preset.contains("modo Custom"), "{preset}");
        let unknown = custom_mode_gate(None).unwrap_err();
        assert!(unknown.contains("leia ou aplique"), "{unknown}");
        // O gate completo mantém as recusas antigas antes de olhar o modo.
        assert!(write_gate_with_mode(None, false, 1, false, Some(KeyMagnetismMode::Custom))
            .unwrap_err()
            .contains("leia o bloco"));
        assert!(CUSTOM_MODE_REQUIRED.contains("presets"));
    }
    use crate::session::RegionLine;
    use std::collections::BTreeMap;

    const VID: u16 = 0x3151;
    const PID: u16 = 0x5030;

    /// Every key with the same travel/lift/dead zone, on the wire grid.
    fn reading_with(fields: &[(MagneticField, f32)]) -> MagneticReading {
        let model = MagneticModel::HE65_V2;
        let mut block = MagneticBlock::empty(model);
        for key in block.keys.iter_mut() {
            for (field, value) in fields {
                key.set(*field, Some(*value)).expect("valor no fio");
            }
        }
        let mut reading = MagneticReading::new(
            VID,
            PID,
            0,
            model,
            MagneticRead {
                block,
                refused: Vec::new(),
            },
        );
        reading.fixture = false;
        reading
    }

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!(
            "epomaker-magnetic-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    fn plan_of(reading: &MagneticReading, key: &[u16], mm: f32) -> MagneticPlan {
        let mut draft = reading.block.clone();
        apply_value(&mut draft, MagneticField::Travel, key, mm).expect("edição válida");
        build_plan(reading, &draft, 0, false, scratch()).expect("plano")
    }

    /// Records every frame and answers `0xE5` from an in-memory block.
    struct FakeMagnetic {
        counts: BTreeMap<u8, Vec<u16>>,
        sent: Vec<[u8; REPORT_LEN]>,
        reads: usize,
        refuse: Option<MagneticField>,
    }

    impl FakeMagnetic {
        fn new(fields: &[(MagneticField, f32)]) -> Self {
            let model = MagneticModel::HE65_V2;
            let mut counts = BTreeMap::new();
            for (field, mm) in fields {
                let value = mm_to_counts(*mm, model.precision).unwrap();
                counts.insert(field.sub(), vec![value; model.keys as usize]);
            }
            Self {
                counts,
                sent: Vec::new(),
                reads: 0,
                refuse: None,
            }
        }

        /// Plant one raw count, e.g. the `0xFFFF` the HE65 V2 returned at key
        /// 126 on the bench.
        fn set_count(&mut self, field: MagneticField, index: usize, count: u16) {
            let counts = self
                .counts
                .entry(field.sub())
                .or_insert_with(|| vec![0u16; MagneticModel::HE65_V2.keys as usize]);
            counts[index] = count;
        }
    }

    impl MagneticIo for FakeMagnetic {
        fn read_page(
            &mut self,
            field: MagneticField,
            page: u8,
        ) -> Result<[u8; REPORT_LEN], String> {
            self.reads += 1;
            if self.refuse == Some(field) {
                return Err("0xE5 voltou como o próprio pedido (eco)".to_string());
            }
            let counts = self
                .counts
                .get(&field.sub())
                .cloned()
                .unwrap_or_else(|| vec![0; MagneticModel::HE65_V2.keys as usize]);
            let mut bytes = Vec::with_capacity(counts.len() * 2);
            for count in counts {
                bytes.extend_from_slice(&count.to_le_bytes());
            }
            let start = page as usize * REPORT_LEN;
            let mut reply = [0u8; REPORT_LEN];
            let end = (start + REPORT_LEN).min(bytes.len());
            if start < end {
                reply[..end - start].copy_from_slice(&bytes[start..end]);
            }
            Ok(reply)
        }

        fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            self.sent.push(*frame);
            // Decode the 56-byte page back into the in-memory counts.
            let sub = frame[1];
            let page = frame[3] as usize;
            let counts = self.counts.entry(sub).or_insert_with(|| {
                vec![0; MagneticModel::HE65_V2.keys as usize]
            });
            for (offset, pair) in frame[MAGNETIC_HEADER_LEN..]
                .chunks_exact(2)
                .enumerate()
            {
                let index = page * 28 + offset;
                if index < counts.len() {
                    counts[index] = u16::from_le_bytes([pair[0], pair[1]]);
                }
            }
            Ok(())
        }
    }

    fn backup_summary(path: &Path, supported: bool, bytes: usize) -> BackupSummary {
        BackupSummary {
            path: path.to_path_buf(),
            family: "ROYUAN gen2".to_string(),
            model: "EPOMAKER HE65 V2".to_string(),
            regions: vec![RegionLine {
                kind: "magnetic".to_string(),
                supported,
                bytes,
                reason: if supported {
                    None
                } else {
                    Some("a placa não respondeu ao bloco 0xE5".to_string())
                },
            }],
            supported: usize::from(supported),
        }
    }

    #[test]
    fn the_range_gate_refuses_009_and_the_old_400_ceiling_and_accepts_330() {
        assert!(range_gate(MagneticField::Travel, 0.09).is_err());
        assert!(range_gate(MagneticField::Travel, 0.1).is_ok());
        // O envelope antigo de 4,0 mm saiu da tela: 3,3 é o teto do fornecedor.
        assert!(range_gate(MagneticField::Travel, 3.3).is_ok());
        assert!(range_gate(MagneticField::Travel, 3.31).is_err());
        assert!(range_gate(MagneticField::Travel, 4.0).is_err());
        // The dead zone has its own envelope (0.0..=1.0).
        assert!(range_gate(MagneticField::DeadZone, 0.0).is_ok());
        assert!(range_gate(MagneticField::DeadZone, 1.0).is_ok());
        assert!(range_gate(MagneticField::DeadZone, 1.01).is_err());
        let error = range_gate(MagneticField::Travel, 0.09).unwrap_err();
        assert!(error.contains("fora da faixa"), "{error}");
        assert_eq!(ui_range(MagneticField::Travel), MmRange::VENDOR_TRAVEL);
        assert_eq!(
            ui_range(MagneticField::Lift),
            MagneticField::Lift.range(),
            "lift continua no envelope físico do codec"
        );
    }

    #[test]
    fn the_travel_step_is_0005_by_default_and_the_model_step_wins() {
        // Sem step do modelo, vale o 0,005 do fornecedor.
        assert_eq!(travel_gate(2.005, None), Ok(401));
        assert!(travel_gate(2.0025, None).is_err());
        assert!(travel_gate(2.005, Some(0.01)).is_err(), "0,005 não cabe em 0,01");
        assert_eq!(travel_gate(2.01, Some(0.01)), Ok(201));
        // O snap recusa em vez de mover em silêncio um valor fora do passo.
        let error = snap_mm(MagneticField::Travel, 2.005, Precision::Mm0_01).unwrap_err();
        assert!(error.contains("0.0100"), "{error}");
        assert_eq!(
            snap_mm(MagneticField::Travel, 2.01, Precision::Mm0_01).unwrap(),
            2.01
        );
        let setting = travel_setting(None).expect("default do fornecedor");
        assert_eq!(setting.step, TRAVEL_STEP_MM);
        assert_eq!(setting.min, TRAVEL_MIN_MM);
        assert_eq!(setting.max, TRAVEL_MAX_MM);
    }

    #[test]
    fn an_out_of_range_edit_never_becomes_a_draft_or_a_frame() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let mut draft = reading.block.clone();
        let error = apply_value(
            &mut draft,
            MagneticField::Travel,
            &[1, 2, 3],
            0.09,
        )
        .expect_err("0.09 mm recusado");
        assert!(error.contains("fora da faixa"), "{error}");
        // The refused edit leaves every cell untouched.
        for index in [1u16, 2, 3] {
            assert_eq!(
                draft.key(index).and_then(|key| key.get(MagneticField::Travel)),
                Some(2.0)
            );
        }
        assert!(build_plan(&reading, &draft, 0, false, scratch()).is_err());
    }

    #[test]
    fn a_plan_with_128_keys_is_five_frames_of_56_payload_bytes() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let keys: Vec<u16> = (0..128).collect();
        let plan = plan_of(&reading, &keys, 2.5);
        assert_eq!(plan.keys.len(), 128);
        assert_eq!(plan.fields, vec![MagneticField::Travel]);
        assert_eq!(plan.pages(), 5, "256 bytes em páginas de 56");
        assert_eq!(plan.total_bytes(), 5 * REPORT_LEN);
        assert_eq!(plan.changed_pages.len(), 5, "todos os slots mudaram");
        for (page, frame) in plan.frames.iter().enumerate() {
            assert_eq!(frame[0], MAGNETIC_SET_OPCODE);
            assert_eq!(frame[1], 0, "sub do travel");
            assert_eq!(frame[2], 1, "modo do bloco paginado");
            assert_eq!(frame[3] as usize, page);
            assert_eq!(frame[4], u8::from(page == 4), "last só na quinta página");
            let sum: u8 = frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
            assert_eq!(sum.wrapping_add(frame[7]), 0xFF);
        }
        // 28 keys per page: key 127 lives in the last page.
        let page4 = &plan.frames[4];
        assert_eq!(
            u16::from_le_bytes([page4[8 + (127 - 4 * 28) * 2], page4[9 + (127 - 4 * 28) * 2]]),
            250
        );
    }

    #[test]
    fn only_the_pages_that_changed_carry_a_new_payload() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        // Key 3 is on page 0; every other page keeps the original bytes.
        let plan = plan_of(&reading, &[3], 2.5);
        assert_eq!(plan.pages(), 5);
        assert_eq!(plan.changed_pages, vec![0], "só a página da tecla 3 mudou");
        let lines = plan.changed_frame_lines();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("página 0"), "{}", lines[0]);
        // A key in the last page lands in the fifth frame.
        let plan = plan_of(&reading, &[127], 2.5);
        assert_eq!(plan.changed_pages, vec![4]);
    }

    #[test]
    fn untouched_fields_stay_out_of_the_frames() {
        let reading = reading_with(&[
            (MagneticField::Travel, 2.0),
            (MagneticField::Lift, 2.8),
            (MagneticField::DeadZone, 0.1),
        ]);
        let mut draft = reading.block.clone();
        apply_value(&mut draft, MagneticField::DeadZone, &[7], 0.2).expect("edição válida");
        let plan = build_plan(&reading, &draft, 0, false, scratch()).expect("plano");
        assert_eq!(plan.fields, vec![MagneticField::DeadZone]);
        assert_eq!(plan.pages(), 5, "um campo alterado, cinco páginas");
        assert_eq!(plan.frames[0][1], MagneticField::DeadZone.sub());
    }

    #[test]
    fn a_dry_run_calls_no_io_and_reports_zero_sent() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let mut draft = reading.block.clone();
        apply_value(&mut draft, MagneticField::Travel, &[1], 2.5).unwrap();
        let plan = build_plan(&reading, &draft, 0, true, scratch()).expect("plano");
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 2.0)]);
        let outcome = write_checked(
            &plan.clone().confirm(),
            &mut io,
            |_| panic!("dry-run não pode pedir backup nem abrir a placa"),
        )
        .expect("dry-run não falha");
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert_eq!(outcome.sent, 0);
        assert!(io.sent.is_empty());
        assert_eq!(io.reads, 0);
    }

    #[test]
    fn a_real_write_sends_every_frame_and_lands_on_the_read_back() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let mut draft = reading.block.clone();
        apply_value(&mut draft, MagneticField::Travel, &[1, 40, 127], 2.5).unwrap();
        let plan = build_plan(&reading, &draft, 0, false, scratch()).expect("plano");
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 2.0)]);
        let outcome = write_checked(&plan.confirm(), &mut io, |path| {
            Ok(backup_summary(path, true, 256))
        })
        .expect("escrita");
        assert_eq!(io.sent.len(), 5);
        assert_eq!(outcome.sent, 5);
        assert_eq!(outcome.verdict, Verdict::Landed);
        assert_eq!(
            outcome.read_back.unwrap().key(40).unwrap().get(MagneticField::Travel),
            Some(2.5)
        );
    }

    #[test]
    fn a_board_that_keeps_the_old_value_is_a_loud_mismatch() {
        struct Stubborn(FakeMagnetic);
        impl MagneticIo for Stubborn {
            fn read_page(
                &mut self,
                field: MagneticField,
                page: u8,
            ) -> Result<[u8; REPORT_LEN], String> {
                self.0.read_page(field, page)
            }
            fn send(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
                Ok(())
            }
        }
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let plan = plan_of(&reading, &[1], 2.5);
        let mut io = Stubborn(FakeMagnetic::new(&[(MagneticField::Travel, 2.0)]));
        let outcome = write_checked(&plan.confirm(), &mut io, |path| {
            Ok(backup_summary(path, true, 256))
        })
        .expect("escrita");
        assert_eq!(outcome.sent, 5);
        assert!(matches!(outcome.verdict, Verdict::Mismatch(_)));
        assert!(outcome.verdict.is_loud());
    }

    #[test]
    fn without_a_backup_no_frame_leaves_the_process() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let plan = plan_of(&reading, &[1], 2.5);
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 2.0)]);
        let error = write_checked(&plan.confirm(), &mut io, |_| {
            Err("não consigo abrir o HID para o backup".to_string())
        })
        .expect_err("sem backup a escrita para");
        assert!(error.contains("backup"), "{error}");
        assert!(io.sent.is_empty(), "nenhum frame pode sair");
        assert_eq!(io.reads, 0);
    }

    #[test]
    fn a_backup_without_the_magnetic_region_refuses_before_the_first_frame() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let plan = plan_of(&reading, &[1], 2.5);
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 2.0)]);
        let error = write_checked(&plan.clone().confirm(), &mut io, |path| {
            Ok(backup_summary(path, false, 0))
        })
        .expect_err("região magnética não capturada");
        assert!(error.contains("captura do bloco magnético falhou"), "{error}");
        assert!(io.sent.is_empty());

        // A summary with no magnetic line at all is refused the same way.
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 2.0)]);
        let error = write_checked(&plan.confirm(), &mut io, |path| {
            let mut summary = backup_summary(path, true, 256);
            summary.regions.clear();
            Ok(summary)
        })
        .expect_err("backup sem região magnética");
        assert!(error.contains("não tem a região magnética"), "{error}");
        assert!(io.sent.is_empty());
    }

    #[test]
    fn a_reading_dies_when_the_board_or_the_profile_changes() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        assert!(reading.valid_for(VID, PID, 0));
        assert!(!reading.valid_for(0x1234, PID, 0), "outra placa invalida");
        assert!(!reading.valid_for(VID, 0x9999, 0), "outro produto invalida");
        assert!(!reading.valid_for(VID, PID, 1), "outro perfil invalida");
        // A fixture never claims to be a board reading.
        let fixture = MagneticReading::fixture(MagneticModel::HE65_V2);
        assert!(!fixture.valid_for(VID, PID, 0));
    }

    #[test]
    fn a_field_the_board_does_not_have_is_hidden_and_not_invented() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        assert_eq!(reading.fields, vec![MagneticField::Travel]);
        assert!(!reading.fields.contains(&MagneticField::Lift));
        assert_eq!(reading.value(0, MagneticField::Lift), None);
    }

    #[test]
    fn a_refused_field_keeps_its_reason_and_the_others_survive() {
        let mut io = FakeMagnetic::new(&[
            (MagneticField::Travel, 2.0),
            (MagneticField::Lift, 2.6),
        ]);
        io.refuse = Some(MagneticField::Lift);
        let read = read_block(&mut io, MagneticModel::HE65_V2);
        assert_eq!(read.fields(), vec![MagneticField::Travel]);
        assert_eq!(read.refused.len(), 1);
        assert!(read.refused[0].contains("eco"), "{}", read.refused[0]);
        assert_eq!(
            read.block.key(0).unwrap().get(MagneticField::Travel),
            Some(2.0)
        );
    }

    #[test]
    fn a_board_with_no_magnetic_axis_reads_empty_with_reasons() {
        let mut io = FakeMagnetic::new(&[]);
        io.refuse = Some(MagneticField::Travel);
        let read = read_block(&mut io, MagneticModel::HE65_V2);
        assert!(read.fields().is_empty());
        assert!(!read.refused.is_empty());
        let reading = MagneticReading::new(VID, PID, 0, MagneticModel::HE65_V2, read);
        assert!(reading.fields.is_empty());
        let mut draft = reading.block.clone();
        assert!(apply_value(&mut draft, MagneticField::Travel, &[1], 2.0).is_ok());
        let error = build_plan(&reading, &draft, 0, true, scratch()).expect_err("sem campos");
        assert!(error.contains("nenhum campo"), "{error}");
    }

    #[test]
    fn the_dialog_lists_the_changed_pages_and_the_total() {
        let reading = reading_with(&[
            (MagneticField::Travel, 2.0),
            (MagneticField::DeadZone, 0.1),
        ]);
        let mut draft = reading.block.clone();
        apply_value(&mut draft, MagneticField::Travel, &[1, 40, 127], 1.4).unwrap();
        apply_value(&mut draft, MagneticField::DeadZone, &[40], 0.2).unwrap();
        let plan = build_plan(&reading, &draft, 0, true, scratch()).expect("plano");
        let view = confirm_view_magnetic(&plan);
        assert!(view.dry_run);
        let total = view
            .rows
            .iter()
            .find(|(key, _)| key == "total")
            .map(|(_, value)| value.clone())
            .expect("linha total");
        assert!(total.contains(&format!("{} página", plan.pages())), "{total}");
        assert_eq!(view.frames.len(), plan.changed_pages.len());
        assert!(view.frames[0].contains("sub"));
        assert!(view.warning.as_deref().unwrap_or("").contains("Não verificado"));
        assert!(view.rows.iter().any(|(key, _)| key == "backup antes do envio"));
    }

    #[test]
    fn the_page_offers_no_write_when_the_reading_has_no_field() {
        let model = MagneticModel::HE65_V2;
        let reading = MagneticReading::new(
            VID,
            PID,
            0,
            model,
            MagneticRead {
                block: MagneticBlock::empty(model),
                refused: vec!["acionamento: eco".to_string()],
            },
        );
        assert!(reading.fields.is_empty());
        let mut page = MagneticPage::default();
        page.reading = Some(reading);
        assert!(page.dirty_keys().is_empty());
    }

    #[test]
    fn the_measured_sentinel_reads_as_a_cell_without_value() {
        // MEDIDO na HE65 V2: sub 0 devolve 0xFFFF (655.35 mm) na tecla 126.
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 1.0)]);
        io.set_count(MagneticField::Travel, 126, u16::MAX);
        let read = read_block(&mut io, MagneticModel::HE65_V2);
        assert!(read.fields().contains(&MagneticField::Travel));
        assert_eq!(
            read.block.key(126).unwrap().get(MagneticField::Travel),
            None
        );
        let reading = MagneticReading::new(VID, PID, 0, MagneticModel::HE65_V2, read);
        assert_eq!(reading.value(126, MagneticField::Travel), None);
        assert_eq!(mm_text(reading.value(126, MagneticField::Travel)), "—");
    }

    #[test]
    fn the_table_header_follows_the_cell_order_and_the_screen_uses_the_decimal_comma() {
        assert_eq!(TABLE_COLUMNS, [TableColumn::Select, TableColumn::Key]);
        assert_eq!(table_column_label(TABLE_COLUMNS[0]), "sel.");
        assert_eq!(table_column_label(TABLE_COLUMNS[1]), "tecla");
        // The header walks the same array the row does, so the checkbox sits
        // under "sel." and the index/name under "tecla" — never the reverse.
        let source = include_str!("magnetic_page.rs")
            .split("\n#[cfg(test)]\nmod tests")
            .next()
            .unwrap_or("");
        assert!(source.contains("for column in TABLE_COLUMNS"));
        assert_eq!(mm_text(Some(2.0)), "2,00 mm");
        assert_eq!(mm_text(Some(2.006)), "2,01 mm");
        assert_eq!(mm_number(2.005, 3), "2,005");
        assert_eq!(mm_text(None), "—");
        assert_eq!(key_row_label(1), format!("1 · {}", key_name(1)));
        assert!(!key_row_label(1).starts_with("1E"), "índice colado ao nome");
    }

    /// Every text the magnetic editor paints, with the rectangle it lands in.
    fn painted_magnetic_texts(app: &mut GuiApp) -> Vec<(String, egui::Rect)> {
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut out = Vec::new();
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1136.0, 960.0),
                )),
                ..Default::default()
            });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(&ctx, |ui| app.magnetic_editor(ui));
            let output = ctx.end_pass();
            out.clear();
            for clipped in &output.shapes {
                collect_magnetic_text(&clipped.shape, &mut out);
            }
        }
        out
    }

    fn collect_magnetic_text(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(text) => out.push((
                text.galley.text().to_string(),
                egui::Rect::from_min_size(text.pos, text.galley.size()),
            )),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_magnetic_text(shape, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn the_trailing_read_column_has_a_named_header_aligned_over_its_cells() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.pages.magnetic.load_fixture(MagneticModel::HE65_V2);

        let texts = painted_magnetic_texts(&mut app);
        assert_eq!(READ_COLUMN_LABEL, "lido");

        // ANTES: a coluna extra não tinha cabeçalho. DEPOIS: "lido" é pintado
        // na linha de cabeçalho, não um rótulo vazio por cima dos números.
        let header = texts
            .iter()
            .find(|(text, _)| text == READ_COLUMN_LABEL)
            .map(|(_, rect)| *rect)
            .expect("a coluna de leitura ficou sem cabeçalho");
        let header_band = |rect: &egui::Rect| (rect.center().y - header.center().y).abs() <= 2.0;

        // O cabeçalho extra é o último: fica à direita de "tecla" e de toda
        // coluna ordenável, então não pode cair sobre a coluna de dados errada.
        let key_header = texts
            .iter()
            .find(|(text, rect)| text == "tecla" && header_band(rect))
            .map(|(_, rect)| *rect)
            .expect("cabeçalho fixo \"tecla\" não pintado");
        assert!(
            header.left() > key_header.left(),
            "o cabeçalho de leitura está antes de \"tecla\""
        );
        for field in table_fields(
            app.pages
                .magnetic
                .reading
                .as_ref()
                .expect("fixture lida"),
        ) {
            let short = field_short(field);
            let field_header = texts
                .iter()
                .find(|(text, rect)| text.starts_with(short) && header_band(rect))
                .map(|(_, rect)| *rect)
                .expect("coluna ordenável sem cabeçalho");
            assert!(
                header.left() > field_header.left(),
                "o cabeçalho de leitura não é o último: {short} está à direita"
            );
        }

        // Alinhamento medido: a primeira célula da coluna extra começa no mesmo
        // x do cabeçalho e pinta o valor lido ("1,80 mm") ou "sem valor".
        let (cell_text, cell_rect) = texts
            .iter()
            .filter(|(text, rect)| {
                rect.top() > header.bottom()
                    && (rect.left() - header.left()).abs() <= 1.0
                    && (text.ends_with(" mm") || text == "sem valor")
            })
            .min_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap())
            .map(|(text, rect)| (text.clone(), *rect))
            .expect("a coluna de leitura não pintou nenhum valor sob o cabeçalho");
        assert!(
            (cell_rect.left() - header.left()).abs() <= 0.5,
            "cabeçalho em x={:.1} e célula {cell_text:?} em x={:.1}: fora de alinhamento",
            header.left(),
            cell_rect.left()
        );
    }

    #[test]
    fn a_bulk_edit_skips_and_counts_a_key_without_value() {
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 1.0)]);
        io.set_count(MagneticField::Travel, 126, u16::MAX);
        let reading = MagneticReading::new(
            VID,
            PID,
            0,
            MagneticModel::HE65_V2,
            read_block(&mut io, MagneticModel::HE65_V2),
        );
        let mut draft = reading.block.clone();
        let keys: Vec<u16> = (0..reading.model.keys).collect();
        let outcome =
            apply_value(&mut draft, MagneticField::Travel, &keys, 1.2).expect("edição válida");
        assert_eq!(outcome.changed, 127);
        assert_eq!(outcome.skipped, 1);
        assert_eq!(
            draft.key(126).unwrap().get(MagneticField::Travel),
            None,
            "a tecla sem valor não recebe escrita em lote"
        );
    }

    #[test]
    fn a_key_without_value_stays_out_of_the_plan_and_keeps_its_sentinel() {
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 1.0)]);
        io.set_count(MagneticField::Travel, 126, u16::MAX);
        let reading = MagneticReading::new(
            VID,
            PID,
            0,
            MagneticModel::HE65_V2,
            read_block(&mut io, MagneticModel::HE65_V2),
        );
        let plan = plan_of(&reading, &[1, 40, 127], 1.4);
        assert!(
            !plan.keys.contains(&126),
            "a tecla sem valor não entra no plano por padrão: {:?}",
            plan.keys
        );
        // A página 4 (onde mora a 126) é reenviada pela mudança da 127 e leva
        // o sentinela byte a byte.
        assert_eq!(plan.frames.len(), 5);
        let page4 = &plan.frames[4];
        assert_eq!(&page4[8 + 14 * 2..8 + 14 * 2 + 2], &[0xFF, 0xFF]);
    }

    #[test]
    fn switching_the_gate_to_a_real_write_uses_the_advanced_switch() {
        let board = crate::app::demo_board();
        assert_eq!(
            gates::can_send(
                Some(&board),
                gates::PlanKind::Magnetic,
                false,
                false,
                None
            ),
            Err(gates::Refusal::AdvancedOff)
        );
        assert!(gates::can_send(
            Some(&board),
            gates::PlanKind::Magnetic,
            true,
            false,
            None
        )
        .is_ok());
        assert!(gates::can_send(
            Some(&board),
            gates::PlanKind::Magnetic,
            false,
            true,
            None
        )
        .is_ok());
    }
    /// O estado medido: 126 teclas em 2.00 mm (200 counts) e 126/127 em 0xFFFF.
    fn measured_reading() -> MagneticReading {
        let mut io = FakeMagnetic::new(&[(MagneticField::Travel, 2.0)]);
        io.set_count(MagneticField::Travel, 126, u16::MAX);
        io.set_count(MagneticField::Travel, 127, u16::MAX);
        let read = read_block(&mut io, MagneticModel::HE65_V2);
        MagneticReading::new(VID, PID, 0, MagneticModel::HE65_V2, read)
    }

    #[test]
    fn the_measured_base_changes_key_12_and_keeps_125_keys_and_both_sentinels() {
        let reading = measured_reading();
        let plan = plan_of(&reading, &[12], 1.2);
        assert_eq!(plan.fields, vec![MagneticField::Travel]);
        assert_eq!(plan.pages(), 5, "o codec pagina o campo inteiro");
        assert_eq!(plan.changed_pages, vec![0], "só a página da tecla 12 muda");

        let before = field_wire_bytes(&reading.block, MagneticField::Travel);
        for frame in &plan.frames {
            let start = frame[3] as usize * MAGNETIC_PAGE_PAYLOAD;
            for offset in 0..(before.len() - start).min(MAGNETIC_PAGE_PAYLOAD) {
                let key = ((start + offset) / 2) as u16;
                if key == 12 {
                    continue;
                }
                assert_eq!(
                    frame[MAGNETIC_HEADER_LEN + offset],
                    before[start + offset],
                    "byte {offset} da página {} mudou fora da tecla 12",
                    frame[3]
                );
            }
        }
        // 125 teclas continuam em 200 counts, e as duas sentinelas continuam.
        for key in 0..126u16 {
            if key == 12 {
                continue;
            }
            let at = key as usize * 2;
            assert_eq!(&before[at..at + 2], &200u16.to_le_bytes(), "tecla {key}");
        }
        for key in [126u16, 127] {
            let at = key as usize * 2;
            assert_eq!(&before[at..at + 2], &[0xFF, 0xFF], "sentinela da {key}");
        }
        // Na página 4 (onde moram 126/127) o sentinela sai byte a byte.
        let page4 = &plan.frames[4];
        let at = MAGNETIC_HEADER_LEN + (126 - 4 * 28) * 2;
        assert_eq!(&page4[at..at + 2], &[0xFF, 0xFF]);
        let at = MAGNETIC_HEADER_LEN + (127 - 4 * 28) * 2;
        assert_eq!(&page4[at..at + 2], &[0xFF, 0xFF]);
    }

    #[test]
    fn no_reading_means_no_plan_and_the_button_says_why() {
        let error = write_gate(None, false, 5, false).expect_err("sem leitura");
        assert!(error.contains("leia o bloco magnético"), "{error}");
        assert!(error.contains("sem leitura não há base"), "{error}");

        // Uma leitura sem nenhum campo também não é base.
        let reading = MagneticReading::new(
            VID,
            PID,
            0,
            MagneticModel::HE65_V2,
            MagneticRead {
                block: MagneticBlock::empty(MagneticModel::HE65_V2),
                refused: vec!["acionamento: eco".to_string()],
            },
        );
        let error = write_gate(Some(&reading), true, 5, false).expect_err("sem campo");
        assert!(error.contains("nenhum campo"), "{error}");

        // Leitura de outro perfil/placa não monta plano.
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let error = write_gate(Some(&reading), false, 5, false).expect_err("outra placa");
        assert!(error.contains("outra placa ou de outro perfil"), "{error}");

        // E o caminho feliz.
        assert!(write_gate(Some(&reading), true, 1, false).is_ok());
    }

    #[test]
    fn a_read_back_that_changes_another_key_is_a_loud_failure_with_the_list() {
        struct Corrupting(FakeMagnetic);
        impl MagneticIo for Corrupting {
            fn read_page(
                &mut self,
                field: MagneticField,
                page: u8,
            ) -> Result<[u8; REPORT_LEN], String> {
                self.0.read_page(field, page)
            }
            fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
                self.0.send(frame)?;
                // A placa grava o frame e ainda estraga a tecla 5 (3.00 mm).
                self.0.set_count(MagneticField::Travel, 5, 300);
                Ok(())
            }
        }

        let reading = measured_reading();
        let plan = plan_of(&reading, &[12], 1.2);
        let mut io = Corrupting(FakeMagnetic::new(&[(MagneticField::Travel, 2.0)]));
        let outcome = write_checked(&plan.confirm(), &mut io, |path| {
            Ok(backup_summary(path, true, 256))
        })
        .expect("escrita");

        assert_eq!(outcome.sent, 5);
        match &outcome.verdict {
            Verdict::Mismatch(mismatch) => {
                assert!(mismatch.got.contains("FALHA"), "{mismatch:?}");
                assert!(mismatch.got.contains("tecla 5"), "{mismatch:?}");
                assert!(mismatch.expected.contains("as demais intactas"), "{mismatch:?}");
            }
            other => panic!("veredito devia ser falha, veio {other:?}"),
        }
        assert!(outcome.verdict.is_loud());
    }

    #[test]
    fn a_plan_carries_the_base_it_was_built_from() {
        let reading = reading_with(&[(MagneticField::Travel, 2.0)]);
        let plan = plan_of(&reading, &[1], 2.5);
        assert_eq!(plan.base, MagneticBaseSource::Board);
        assert!(plan.base_label().contains("leitura da placa"));
        let fixture = MagneticReading::fixture(MagneticModel::HE65_V2);
        assert_eq!(
            MagneticBaseSource::from_reading(&fixture),
            MagneticBaseSource::Fixture
        );
    }

    #[test]
    fn the_spreadsheet_keeps_the_four_groups_and_appends_extra_fields() {
        let reading = MagneticReading::fixture(MagneticModel::HE65_V2);
        let columns = table_fields(&reading);
        assert_eq!(&columns[..5], &TABLE_FIELDS, "travel/lift/RT press/RT lift/zona morta");
        for field in &columns {
            assert!(reading.fields.contains(field), "{field:?} não foi lido");
        }
        // Nenhuma coluna repetida e nenhuma inventada.
        let mut unique = columns.clone();
        unique.sort_by_key(|field| field.sub());
        unique.dedup();
        assert_eq!(unique.len(), columns.len());
    }

    #[test]
    fn sorting_puts_measured_values_first_and_unread_last_in_both_directions() {
        let reading = MagneticReading::fixture(MagneticModel::HE65_V2);
        for ascending in [true, false] {
            let keys = sorted_keys(
                &reading,
                Some(TableSort {
                    field: MagneticField::Travel,
                    ascending,
                }),
            );
            assert_eq!(keys.len(), reading.model.keys as usize);
            let mut missing_started = false;
            let mut previous: Option<f32> = None;
            for index in keys {
                match reading.value(index, MagneticField::Travel) {
                    Some(mm) => {
                        assert!(!missing_started, "valor medido depois de uma tecla sem valor");
                        if let Some(last) = previous {
                            if ascending {
                                assert!(mm >= last, "ascendente fora de ordem: {last} > {mm}");
                            } else {
                                assert!(mm <= last, "descendente fora de ordem: {last} < {mm}");
                            }
                        }
                        previous = Some(mm);
                    }
                    None => missing_started = true,
                }
            }
            assert!(previous.is_some(), "a fixture tem valores de travel");
            assert!(missing_started, "a fixture deixa teclas sem valor, que vão para o fim");
        }
    }

    #[test]
    fn the_csv_exports_what_was_read_and_not_the_draft() {
        let reading = MagneticReading::fixture(MagneticModel::HE65_V2);
        let columns = table_fields(&reading);
        let document = csv_document(&reading, &columns);
        let mut lines = document.lines();
        let header = lines.next().expect("cabeçalho");
        assert!(header.starts_with("tecla,nome,acionamento,retorno,RT press,RT lift,zona morta"));
        let measured = (0..reading.model.keys)
            .filter(|index| reading.value(*index, MagneticField::Travel).is_some())
            .count();
        assert_eq!(lines.clone().count(), measured, "uma linha por tecla lida");
        assert!(lines.clone().all(|line| !line.ends_with(',')), "sem célula fantasma no fim");

        // O rascunho pode mudar; o CSV continua sendo a leitura.
        let mut draft = reading.block.clone();
        set_cell(&mut draft, 1, MagneticField::Travel, 0.5).expect("edição válida");
        assert_eq!(csv_document(&reading, &columns), document);

        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");
        assert_eq!(csv_escape("tecla 1"), "tecla 1");
    }

    #[test]
    fn the_csv_export_is_create_only() {
        let reading = MagneticReading::fixture(MagneticModel::HE65_V2);
        let columns = table_fields(&reading);
        let path = scratch().with_extension("csv");
        let _ = std::fs::remove_file(&path);
        let bytes = export_csv(&path, &reading, &columns).expect("primeira exportação");
        assert!(bytes > 0);
        let written = std::fs::read_to_string(&path).expect("arquivo");
        assert_eq!(written, csv_document(&reading, &columns));
        let second = export_csv(&path, &reading, &columns).expect_err("não sobrescreve");
        assert!(second.contains("File exists") || second.contains("already exists"), "{second}");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            default_csv_path(0x3151, 0x5030),
            PathBuf::from("magnetic-3151-5030.csv")
        );
    }


}
