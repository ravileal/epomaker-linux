//! Macro editing as pure logic: text -> validated draft -> page frames -> a
//! plan that only becomes executable once the dialog accepted it.
//!
//! The model itself lives in `royuan_codec::macro_edit`; this module adds what
//! the window needs and nothing the codec does not already know:
//!
//! * [`draft_from_text`] parses the one-line `macro(N) …` format, then checks
//!   the two limits the slot imposes (256 bytes, [50] slots) before the UI is
//!   allowed to offer a save;
//! * [`MacroWritePlan`] carries the exact 256-byte slot and the gen2 page
//!   frames `[0x0B, slot, page, 56, last, 0, 0, ck]`, built by
//!   [`MacroBlock::page_frames`] so the header is the vendor's;
//! * [`execute`] takes a [`ConfirmedMacro`] and nothing else. A prepared plan
//!   cannot send: the only constructor of the token is
//!   [`MacroWritePlan::confirmed`], and the window calls it from the dialog's
//!   "Enviar" button after showing every frame.
//!
//! Deletion is deliberately not a wire operation: [`MacroBlock::delete`]
//! returns no frames, and the UI says so instead of pretending it erased flash.

use royuan_codec::frame::Report;
use royuan_codec::macro_edit::{
    Macro, MacroBlock, MACRO_SLOTS, MAX_EVENTS, PAGES, PAGE_PAYLOAD, SLOT_BYTES,
};
use royuan_codec::Family;

use rust_i18n::t;

use crate::confirm::{ConfirmView, Confirmed};
use crate::frame::hex;
use crate::writeflow::{self, ByteMismatch, Verdict, WriteFlow};

/// One row of the device macro list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroRow {
    /// Slot index, 0-based.
    pub index: usize,
    /// Name as decoded (the wire has none, so `Macro N`).
    pub name: String,
    /// Authored events, delays included.
    pub events: usize,
    /// Bytes the slot occupies on the wire.
    pub wire_bytes: usize,
    /// Editable one-line form.
    pub text: String,
    /// Raw slot, so a save can compare what was there.
    pub bytes: [u8; SLOT_BYTES],
}

/// A parsed, validated macro ready to be shown and saved.
#[derive(Clone, Debug)]
pub struct MacroDraft {
    /// Slot the text names.
    pub slot: usize,
    /// The decoded model.
    pub macro_: Macro,
    /// Bytes the slot will carry (header + records + terminator).
    pub wire_bytes: usize,
    /// Records after modifier expansion.
    pub records: usize,
    /// Vendor unit cost of the whole macro (limit 248) and the record count.
    pub budget: MacroBudget,
    /// Page frames the save would send.
    pub frames: Vec<Report>,
}

impl MacroDraft {
    /// Bytes the frames actually carry: whole pages, at most one slot.
    pub fn sent_bytes(&self) -> usize {
        (self.frames.len() * PAGE_PAYLOAD).min(SLOT_BYTES)
    }

    pub fn head_hexes(&self) -> Vec<String> {
        self.frames.iter().map(head_hex).collect()
    }
}

/// Parse and validate one `macro(N) …` line.
///
/// The text format is `royuan_codec::macro_edit`'s, so a line the board's own
/// decoder produces is always accepted back.
pub fn draft_from_text(text: &str) -> Result<MacroDraft, String> {
    let line = text.trim();
    if line.is_empty() {
        return Err(t!("macro.error_empty_text").into_owned());
    }
    if line.lines().count() > 1 {
        return Err(t!("macro.error_many_lines", count = line.lines().count()).into_owned());
    }
    let (slot, mac) = Macro::parse_text(line)
        .map_err(|error| t!("macro.syntax_error", error = error.to_string()).into_owned())?;
    finish(slot, mac)
}

fn finish(slot: usize, mac: Macro) -> Result<MacroDraft, String> {
    if slot >= MACRO_SLOTS {
        return Err(t!(
            "macro.error_outside_block",
            slot = slot,
            slots = MACRO_SLOTS,
            last = MACRO_SLOTS - 1
        )
        .into_owned());
    }
    if mac.is_empty() {
        return Err(t!("macro.error_no_keys", slot = slot).into_owned());
    }
    if mac.repeat == 0 {
        return Err(t!("macro.error_repeat_zero").into_owned());
    }
    if mac.record_count() > MAX_EVENTS {
        return Err(t!(
            "macro.error_too_many_records",
            count = mac.record_count(),
            max = MAX_EVENTS
        )
        .into_owned());
    }
    let wire_bytes = mac
        .wire_len()
        .map_err(|error| t!("macro.slot_limit", error = error.to_string()).into_owned())?;
    let budget = check_budget(&mac).map_err(|error| error.message())?;
    let mut block = MacroBlock::new();
    block
        .replace(slot, mac.clone())
        .map_err(|error| t!("macro.slot_limit", error = error.to_string()).into_owned())?;
    let frames = block
        .page_frames(Family::Gen2, 0, slot)
        .map_err(|error| t!("macro.error_pages", error = error.to_string()).into_owned())?;
    if frames.is_empty() || frames.len() > PAGES {
        return Err(t!(
            "macro.error_page_count",
            count = frames.len(),
            pages = PAGES
        )
        .into_owned());
    }
    Ok(MacroDraft {
        slot,
        records: mac.record_count(),
        macro_: mac,
        wire_bytes,
        budget,
        frames,
    })
}

/// What a prepared write carries; every field is what the dialog shows.
#[derive(Clone, Debug)]
pub struct MacroWritePlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub slot: u8,
    /// Editable text as it was on the board (empty when the slot was free).
    pub before_text: String,
    /// Editable text the operator confirmed.
    pub text: String,
    /// The exact 256-byte slot.
    pub bytes: [u8; SLOT_BYTES],
    /// Gen2 page frames, in send order.
    pub frames: Vec<Report>,
    pub dry_run: bool,
}

impl MacroWritePlan {
    /// Build a plan without touching hardware; `before_text` is the text the
    /// slot held when it was read (empty for a free slot).
    pub fn prepare(
        vendor_id: u16,
        product_id: u16,
        model: &str,
        slot: usize,
        before_text: &str,
        text: &str,
        dry_run: bool,
    ) -> Result<Self, String> {
        let draft = draft_from_text(text)?;
        if draft.slot != slot {
            return Err(
                t!("macro.error_slot_mismatch", named = draft.slot, slot = slot).into_owned(),
            );
        }
        let bytes = draft
            .macro_
            .encode_slot()
            .map_err(|error| t!("macro.slot_limit", error = error.to_string()).into_owned())?;
        Ok(Self {
            vendor_id,
            product_id,
            model: model.to_string(),
            slot: slot as u8,
            before_text: before_text.to_string(),
            text: text.trim().to_string(),
            bytes,
            frames: draft.frames,
            dry_run,
        })
    }

    /// Bytes the frames carry; the read-back compares only this prefix.
    pub fn compared_bytes(&self) -> usize {
        (self.frames.len() * PAGE_PAYLOAD).min(SLOT_BYTES)
    }

    pub fn head_hexes(&self) -> Vec<String> {
        self.frames.iter().map(head_hex).collect()
    }

    pub fn frame_hexes(&self) -> Vec<String> {
        self.frames.iter().map(|frame| hex(&frame[..])).collect()
    }

    /// The dialog's "Enviar" button is the only source of this token.
    pub fn confirmed(self) -> Confirmed<MacroWritePlan> {
        Confirmed::new(self, ConfirmView::default())
    }
}

/// A prepared macro the operator accepted. The shared token carries it; there
/// is no macro-local confirmation type.
pub type ConfirmedMacro = Confirmed<MacroWritePlan>;

// ---------------------------------------------------------------------------
// Execution, testable without a board
// ---------------------------------------------------------------------------

/// The two hardware operations a macro save needs.
pub trait MacroIo {
    fn send_frame(&mut self, frame: &Report) -> Result<(), String>;
    fn read_slot(&mut self, slot: u8) -> Result<Vec<u8>, String>;
}

/// What one save did: the shared verdict plus the prefix it compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroOutcome {
    pub verdict: Verdict<ByteMismatch>,
    /// Frames that left the process.
    pub sent: usize,
    /// Prefix the read-back was compared over.
    pub compared: usize,
    /// Slot as read back, padded to 256 bytes.
    pub read_back: Vec<u8>,
}

impl<'io> WriteFlow<dyn MacroIo + 'io> for MacroWritePlan {
    type Before = ();
    type ReadBack = Vec<u8>;
    type Mismatch = ByteMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    fn read_before(&self, _io: &mut (dyn MacroIo + 'io)) -> Result<(), String> {
        Ok(())
    }

    fn send_all(&self, io: &mut (dyn MacroIo + 'io)) -> Result<usize, (usize, String)> {
        let mut sent = 0usize;
        for frame in &self.frames {
            if let Err(error) = io.send_frame(frame) {
                return Err((sent, error));
            }
            sent += 1;
        }
        Ok(sent)
    }

    fn reread(&self, io: &mut (dyn MacroIo + 'io)) -> Result<Vec<u8>, String> {
        let reply = io.read_slot(self.slot)?;
        let mut padded = vec![0u8; SLOT_BYTES];
        let copied = reply.len().min(SLOT_BYTES);
        padded[..copied].copy_from_slice(&reply[..copied]);
        Ok(padded)
    }

    fn compare(&self, got: &Vec<u8>) -> Verdict<ByteMismatch> {
        (0..self.compared_bytes())
            .find(|&at| got[at] != self.bytes[at])
            .map(|at| {
                Verdict::Mismatch(ByteMismatch {
                    offset: at,
                    expected: self.bytes[at],
                    got: got[at],
                })
            })
            .unwrap_or(Verdict::Landed)
    }

    fn simulated(&self) -> (Option<()>, Option<Vec<u8>>) {
        (None, Some(self.bytes.to_vec()))
    }
}

/// Send the plan and read the slot back; dry-run touches nothing.
pub fn execute(io: &mut dyn MacroIo, accepted: &ConfirmedMacro) -> MacroOutcome {
    let plan = accepted.plan();
    let flow = writeflow::run(plan, io);
    let compared = if plan.dry_run {
        0
    } else {
        plan.compared_bytes()
    };
    MacroOutcome {
        verdict: flow.verdict,
        sent: flow.sent,
        compared,
        read_back: flow.read_back.unwrap_or_default(),
    }
}

/// First 12 bytes of a frame: opcode, slot, page, length, last flag.
pub fn head_hex(frame: &Report) -> String {
    hex(&frame[..12])
}

// ---------------------------------------------------------------------------
// Budget of 248 units, and the text step
// ---------------------------------------------------------------------------

/// Unit ceiling the vendor app enforces for one macro: `checkUiMacroListIsFull`
/// refuses above `a>248` (`index.e985458e.js:365`). The wire slot is our own
/// limit (63 long records in 256 bytes); both are checked and the tighter one
/// wins, so a macro that fits the vendor cannot overflow the slot and a macro
/// that fills the slot can still be refused by the vendor budget.
pub const MACRO_BUDGET_UNITS: usize = 248;

/// Most characters a single text step carries. The vendor's text macro allows
/// three (`组合键` allows one); the event itself is an addition of this editor
/// because the wire has no text opcode — it expands to press/release records.
pub const TEXT_STEP_MAX_CHARS: usize = 3;

/// A typed refusal: the macro is over the vendor's unit budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacroBudgetError {
    Over {
        used: usize,
        limit: usize,
        over: usize,
    },
}

impl MacroBudgetError {
    pub fn message(self) -> String {
        match self {
            MacroBudgetError::Over { used, limit, over } => {
                t!("macro.budget_over", used = used, limit = limit, over = over).into_owned()
            }
        }
    }
}

impl std::fmt::Display for MacroBudgetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// What a macro costs in the vendor's units and records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacroBudget {
    /// Key/mouse record = 1 unit, appended delay = 1 (≤127 ms) or 3.
    pub units: usize,
    /// The vendor's ceiling.
    pub limit: usize,
    /// Records the slot will carry (the codec's own 63 limit).
    pub records: usize,
}

impl MacroBudget {
    pub fn remaining(self) -> usize {
        self.limit.saturating_sub(self.units)
    }

    pub fn is_over(self) -> bool {
        self.units > self.limit
    }
}

/// Units one delay costs, per the vendor's accounting.
pub fn delay_units(ms: u16) -> usize {
    match ms {
        0 => 0,
        1..=127 => 1,
        _ => 3,
    }
}

/// Mirror of the codec's record expansion, counting each record's unit and the
/// delay attached to it. Kept next to the budget so the two cannot drift.
fn record_delays(mac: &Macro) -> Vec<u16> {
    let mut delays: Vec<u16> = Vec::new();
    let mut last_key: Option<usize> = None;
    for event in &mac.events {
        match *event {
            royuan_codec::macro_edit::MacroEvent::Key {
                mods,
                down,
                delay_ms,
                ..
            } => {
                if mods != 0 {
                    let modifiers = mods.count_ones() as usize;
                    if down {
                        delays.resize(delays.len() + modifiers, 0);
                        delays.push(delay_ms);
                    } else {
                        delays.push(delay_ms);
                        last_key = Some(delays.len() - 1);
                        delays.resize(delays.len() + modifiers, 0);
                        continue;
                    }
                } else {
                    delays.push(delay_ms);
                }
                last_key = Some(delays.len() - 1);
            }
            royuan_codec::macro_edit::MacroEvent::Delay { ms } => {
                if let Some(at) = last_key {
                    delays[at] = delays[at].saturating_add(ms);
                }
            }
        }
    }
    delays
}

/// The vendor's unit cost of `mac`.
pub fn macro_budget(mac: &Macro) -> MacroBudget {
    let delays = record_delays(mac);
    let units = delays.len() + delays.iter().map(|ms| delay_units(*ms)).sum::<usize>();
    MacroBudget {
        units,
        limit: MACRO_BUDGET_UNITS,
        records: delays.len(),
    }
}

/// Check the budget, with the typed refusal the page prints.
pub fn check_budget(mac: &Macro) -> Result<MacroBudget, MacroBudgetError> {
    let budget = macro_budget(mac);
    if budget.units > budget.limit {
        return Err(MacroBudgetError::Over {
            used: budget.units,
            limit: budget.limit,
            over: budget.units - budget.limit,
        });
    }
    Ok(budget)
}

/// Why a text step was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStepError {
    /// No character to type.
    Empty,
    /// More characters than the vendor's text macro accepts.
    TooLong { chars: usize, limit: usize },
    /// A character this editor cannot express as a HID usage (no input method).
    Unsupported(char),
    /// The step fits, but the macro would cross the vendor budget.
    Budget(MacroBudgetError),
    /// The macro line itself does not parse, so there is nothing to append to.
    InvalidMacro,
}

impl TextStepError {
    pub fn message(self) -> String {
        match self {
            TextStepError::Empty => t!("macro.text_step_empty").into_owned(),
            TextStepError::TooLong { chars, limit } => {
                t!("macro.text_step_too_long", chars = chars, limit = limit).into_owned()
            }
            TextStepError::Unsupported(ch) => {
                t!("macro.text_step_unsupported", ch = ch).into_owned()
            }
            TextStepError::Budget(error) => error.message(),
            TextStepError::InvalidMacro => t!("macro.text_step_invalid").into_owned(),
        }
    }
}

impl std::fmt::Display for TextStepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// A text step: 1..=3 characters typed as one authored event.
///
/// The wire has no text opcode, so the step expands at save time into press and
/// release records (Shift included for uppercase and shifted symbols). The step
/// stays the editor's unit: the page shows it as one row and the budget counts
/// the records it will become.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextStep {
    pub text: String,
    /// Delay after the last character, milliseconds.
    pub delay_ms: u16,
}

impl TextStep {
    pub fn new(text: impl Into<String>, delay_ms: u16) -> Result<TextStep, TextStepError> {
        let step = TextStep {
            text: text.into(),
            delay_ms,
        };
        step.validate()?;
        Ok(step)
    }

    pub fn validate(&self) -> Result<(), TextStepError> {
        if self.text.is_empty() {
            return Err(TextStepError::Empty);
        }
        let chars = self.text.chars().count();
        if chars > TEXT_STEP_MAX_CHARS {
            return Err(TextStepError::TooLong {
                chars,
                limit: TEXT_STEP_MAX_CHARS,
            });
        }
        for ch in self.text.chars() {
            if text_key(ch).is_none() {
                return Err(TextStepError::Unsupported(ch));
            }
        }
        Ok(())
    }

    /// The records this step becomes, in typing order.
    pub fn events(&self) -> Vec<royuan_codec::macro_edit::MacroEvent> {
        let mut events = Vec::new();
        for ch in self.text.chars() {
            let Some((usage, mods)) = text_key(ch) else {
                continue;
            };
            events.push(royuan_codec::macro_edit::MacroEvent::Key {
                usage,
                mods,
                down: true,
                delay_ms: 0,
            });
            events.push(royuan_codec::macro_edit::MacroEvent::Key {
                usage,
                mods,
                down: false,
                delay_ms: 0,
            });
        }
        if self.delay_ms != 0 {
            events.push(royuan_codec::macro_edit::MacroEvent::delay(self.delay_ms));
        }
        events
    }
}

/// HID usage and modifier mask for one printable ASCII character, US layout.
///
/// Only ASCII is mapped: a non-ASCII character needs an input method the
/// firmware does not document, so it is refused instead of guessed.
pub fn text_key(ch: char) -> Option<(u8, u8)> {
    use royuan_codec::macro_edit::MOD_LSHIFT;
    const PLAIN: [(char, u8); 11] = [
        (' ', 0x2C),
        ('-', 0x2D),
        ('=', 0x2E),
        ('[', 0x2F),
        (']', 0x30),
        ('\\', 0x31),
        (';', 0x33),
        ('\'', 0x34),
        ('`', 0x35),
        (',', 0x36),
        ('.', 0x37),
    ];
    const SHIFTED: [(char, u8); 12] = [
        ('!', 0x1E),
        ('@', 0x1F),
        ('#', 0x20),
        ('$', 0x21),
        ('%', 0x22),
        ('^', 0x23),
        ('&', 0x24),
        ('*', 0x25),
        ('(', 0x26),
        (')', 0x27),
        ('_', 0x2D),
        ('+', 0x2E),
    ];
    match ch {
        'a'..='z' => Some((0x04 + (ch as u8 - b'a'), 0)),
        'A'..='Z' => Some((0x04 + (ch as u8 - b'A'), MOD_LSHIFT)),
        '1'..='9' => Some((0x1E + (ch as u8 - b'1'), 0)),
        '0' => Some((0x27, 0)),
        '/' => Some((0x38, 0)),
        '?' => Some((0x38, MOD_LSHIFT)),
        '{' => Some((0x2F, MOD_LSHIFT)),
        '}' => Some((0x30, MOD_LSHIFT)),
        '|' => Some((0x31, MOD_LSHIFT)),
        ':' => Some((0x33, MOD_LSHIFT)),
        '"' => Some((0x34, MOD_LSHIFT)),
        '~' => Some((0x35, MOD_LSHIFT)),
        '<' => Some((0x36, MOD_LSHIFT)),
        '>' => Some((0x37, MOD_LSHIFT)),
        _ => PLAIN
            .iter()
            .chain(SHIFTED.iter())
            .find(|(candidate, _)| *candidate == ch)
            .map(|(_, usage)| {
                (
                    *usage,
                    if PLAIN.iter().any(|(c, _)| *c == ch) {
                        0
                    } else {
                        MOD_LSHIFT
                    },
                )
            }),
    }
}

/// Append a text step to the macro line, as the last step before the terminator.
///
/// Returns the new one-line text. The budget is checked against the whole
/// macro, so a text that fits the 3-character limit but not the 248 units is
/// refused with the typed error instead of producing a plan.
pub fn append_text(line: &str, step: &TextStep) -> Result<String, TextStepError> {
    step.validate()?;
    let (slot, mut mac) =
        Macro::parse_text(line.trim()).map_err(|_| TextStepError::InvalidMacro)?;
    mac.events.extend(step.events());
    check_budget(&mac).map_err(TextStepError::Budget)?;
    Ok(mac.to_text(slot))
}

/// A local fixture for the editor, never presented as device content.
pub fn example_text(slot: usize) -> String {
    let mut mac = Macro::new(&t!("macro.example_name").into_owned(), 1);
    mac.events = vec![
        royuan_codec::macro_edit::MacroEvent::Key {
            usage: 0x06,
            mods: royuan_codec::macro_edit::MOD_LCTRL,
            down: true,
            delay_ms: 0,
        },
        royuan_codec::macro_edit::MacroEvent::delay(40),
        royuan_codec::macro_edit::MacroEvent::Key {
            usage: 0x06,
            mods: royuan_codec::macro_edit::MOD_LCTRL,
            down: false,
            delay_ms: 0,
        },
    ];
    mac.to_text(slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str =
        "macro(3) name=\"Copiar\" repeat=2: press(C, mods=lctrl) delay(30) release(C)";

    #[test]
    fn a_valid_line_becomes_a_draft_with_the_vendors_gen2_pages() {
        let draft = draft_from_text(GOOD).expect("linha válida");
        assert_eq!(draft.slot, 3);
        assert_eq!(draft.macro_.name, "Copiar");
        assert_eq!(draft.macro_.repeat, 2);
        assert_eq!(draft.wire_bytes, draft.macro_.wire_len().unwrap());
        assert!(draft.wire_bytes <= SLOT_BYTES);
        // Modifier prefix expands: LCtrl down, C down, C up, LCtrl up... plus delay.
        assert_eq!(draft.frames.len(), draft.frames.len().min(PAGES));
        for (page, frame) in draft.frames.iter().enumerate() {
            assert_eq!(frame[0], 0x0B, "SET_MACRO do gen2");
            assert_eq!(frame[1], 3, "slot");
            assert_eq!(frame[2], page as u8, "página, em ordem");
            assert_eq!(frame[3], 56, "o vendor sempre declara 56 bytes");
            assert_eq!(
                frame[4],
                u8::from(page + 1 == draft.frames.len()),
                "última página marcada"
            );
            assert_eq!(frame[5], 0);
            assert_eq!(frame[6], 0);
            let sum: u8 = frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
            assert_eq!(sum.wrapping_add(frame[7]), 0xFF, "checksum byte 7");
            assert_eq!(frame[8..64].len(), PAGE_PAYLOAD);
        }
        assert_eq!(draft.head_hexes().len(), draft.frames.len());
    }

    #[test]
    fn text_the_codec_renders_parses_back_to_the_same_bytes() {
        let draft = draft_from_text(GOOD).unwrap();
        let rendered = draft.macro_.to_text(3);
        let again = draft_from_text(&rendered).unwrap();
        assert_eq!(again.macro_, draft.macro_);
        assert_eq!(again.frames, draft.frames);
    }

    #[test]
    fn a_typo_names_line_and_column_and_never_becomes_a_plan() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let error = draft_from_text("macro(1) name=\"x\": press(NaoExiste)").unwrap_err();
        assert!(error.contains("sintaxe"), "{error}");
        assert!(error.contains("lin"), "{error}");
        assert!(error.contains("unknown key name"), "{error}");
    }

    #[test]
    fn a_slot_outside_the_block_is_refused_by_the_parser() {
        let error = draft_from_text("macro(50) name=\"x\": press(A)").unwrap_err();
        assert!(error.contains("50-slot block"), "{error}");
    }

    #[test]
    fn the_256_byte_limit_is_checked_before_a_save_can_be_offered() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // 63 records of a 4-byte (long delay) form already fill a slot.
        let mut line = String::from("macro(2) repeat=1:");
        for _ in 0..70 {
            line.push_str(" press(A) delay(200) release(A) delay(200)");
        }
        let error = draft_from_text(&line).unwrap_err();
        assert!(
            error.contains("limite do slot") || error.contains("não cabem"),
            "{error}"
        );
    }

    #[test]
    fn an_empty_macro_and_repeat_zero_are_refused_with_a_reason() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(draft_from_text("macro(1) name=\"x\": empty")
            .unwrap_err()
            .contains("nenhuma tecla"));
        assert!(draft_from_text("macro(1) repeat=0: press(A)")
            .unwrap_err()
            .contains("repeat=0"));
        assert!(draft_from_text("   ").unwrap_err().contains("vazio"));
        assert!(draft_from_text("macro(1): press(A)\nmacro(2): press(B)")
            .unwrap_err()
            .contains("linhas"));
    }

    fn plan() -> MacroWritePlan {
        MacroWritePlan::prepare(
            0x3151,
            0x5030,
            "EPOMAKER HE65 V2",
            3,
            "macro(3) name=\"Antigo\" repeat=1: press(B)",
            GOOD,
            false,
        )
        .expect("plano válido")
    }

    #[derive(Default)]
    struct MockIo {
        sent: Vec<Report>,
        reads: usize,
        slot: Vec<u8>,
        fail_send: bool,
    }

    impl MacroIo for MockIo {
        fn send_frame(&mut self, frame: &Report) -> Result<(), String> {
            if self.fail_send {
                return Err("endpoint estolado".to_string());
            }
            // The board applies the page at 8..64, page by page.
            let start = frame[2] as usize * PAGE_PAYLOAD;
            let len = frame[3] as usize;
            if self.slot.len() < SLOT_BYTES {
                self.slot.resize(SLOT_BYTES, 0);
            }
            self.slot[start..start + len].copy_from_slice(&frame[8..8 + len]);
            self.sent.push(*frame);
            Ok(())
        }
        fn read_slot(&mut self, _slot: u8) -> Result<Vec<u8>, String> {
            self.reads += 1;
            Ok(self.slot.clone())
        }
    }

    #[test]
    fn a_prepared_macro_sends_nothing_until_the_dialog_accepts_it() {
        let plan = plan();
        assert_eq!(plan.frames.len(), 1, "o exemplo cabe numa página");
        assert_eq!(plan.frames[0][4], 1, "página única marcada como última");
        let mut io = MockIo::default();
        assert_eq!(io.sent.len(), 0, "preparar não envia");
        assert_eq!(io.reads, 0, "preparar não lê");

        let accepted = plan.clone().confirmed();
        let outcome = execute(&mut io, &accepted);
        assert_eq!(io.sent.len(), plan.frames.len(), "só o token envia");
        assert_eq!(io.reads, 1, "uma releitura do slot");
        assert_eq!(outcome.sent, plan.frames.len());
        assert_eq!(outcome.verdict, Verdict::Landed);
        assert_eq!(outcome.compared, plan.compared_bytes());
    }

    #[test]
    fn cancelling_leaves_the_board_untouched() {
        let plan = plan();
        let io = MockIo::default();
        // What "Cancelar" does: drop the plan, never call confirmed().
        drop(plan);
        assert_eq!(io.sent.len(), 0);
        assert_eq!(io.reads, 0);
    }

    #[test]
    fn dry_run_macro_sends_nothing_and_still_has_the_frames() {
        let mut plan = plan();
        plan.dry_run = true;
        let mut io = MockIo::default();
        let outcome = execute(&mut io, &plan.clone().confirmed());
        assert_eq!(outcome.sent, 0);
        assert_eq!(io.sent.len(), 0);
        assert_eq!(io.reads, 0);
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert!(
            !plan.frame_hexes().is_empty(),
            "o frame aparece mesmo no dry-run"
        );
    }

    #[test]
    fn a_stubborn_slot_is_a_loud_mismatch_with_the_byte_that_differed() {
        struct Stubborn(MockIo);
        impl MacroIo for Stubborn {
            fn send_frame(&mut self, frame: &Report) -> Result<(), String> {
                // Accepts the send but never stores it.
                self.0.sent.push(*frame);
                Ok(())
            }
            fn read_slot(&mut self, _slot: u8) -> Result<Vec<u8>, String> {
                self.0.reads += 1;
                let mut slot = vec![0u8; SLOT_BYTES];
                slot[0] = 0xFF;
                Ok(slot)
            }
        }
        let mut io = Stubborn(MockIo::default());
        let outcome = execute(&mut io, &plan().confirmed());
        match outcome.verdict {
            Verdict::Mismatch(ByteMismatch {
                offset,
                expected,
                got,
            }) => {
                assert_eq!(offset, 0);
                assert_eq!(expected, 2, "repeat=2 em LE");
                assert_eq!(got, 0xFF);
            }
            other => panic!("veredito inesperado: {other:?}"),
        }
        assert!(outcome.verdict.is_loud());
    }

    #[test]
    fn a_failed_send_stops_at_the_page_it_failed_on() {
        let mut io = MockIo {
            fail_send: true,
            ..MockIo::default()
        };
        let outcome = execute(&mut io, &plan().confirmed());
        assert_eq!(outcome.sent, 0);
        assert!(matches!(outcome.verdict, Verdict::Failed(_)));
        assert_eq!(io.reads, 0, "sem escrita não há releitura");
    }

    #[test]
    fn the_example_text_parses_with_the_slot_it_names() {
        for slot in [0usize, 7, 49] {
            let draft = draft_from_text(&example_text(slot)).expect("exemplo válido");
            assert_eq!(draft.slot, slot);
            assert!(draft.frames.iter().all(|frame| frame[0] == 0x0B));
        }
    }

    // ------------------------------------------------ budget of 248 units
    #[test]
    fn a_simple_press_costs_two_units_and_a_delay_its_own_band() {
        let mut mac = Macro::new("x", 1);
        mac.events = vec![
            royuan_codec::macro_edit::MacroEvent::press(0x04),
            royuan_codec::macro_edit::MacroEvent::release(0x04),
        ];
        let budget = check_budget(&mac).expect("dentro do orçamento");
        assert_eq!(budget.units, 2, "press + release");
        assert_eq!(budget.records, 2);
        assert_eq!(budget.limit, MACRO_BUDGET_UNITS);
        // The delay bands are the vendor's: ≤127 costs 1, above costs 3.
        assert_eq!(delay_units(0), 0);
        assert_eq!(delay_units(127), 1);
        assert_eq!(delay_units(128), 3);
        mac.events
            .push(royuan_codec::macro_edit::MacroEvent::delay(200));
        assert_eq!(macro_budget(&mac).units, 5);
    }

    #[test]
    fn a_macro_one_unit_over_the_budget_is_refused_with_a_typed_error() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // 63 keys with a long delay each: 63 keys + 63×3 = 252 units. The slot
        // itself holds 63 long records, so this is exactly the case where the
        // vendor budget is the tighter of the two limits.
        let mut mac = Macro::new("cheio", 1);
        for _ in 0..62 {
            mac.events.push(royuan_codec::macro_edit::MacroEvent::Key {
                usage: 0x04,
                mods: 0,
                down: true,
                delay_ms: 200,
            });
        }
        mac.events.push(royuan_codec::macro_edit::MacroEvent::Key {
            usage: 0x04,
            mods: 0,
            down: false,
            delay_ms: 200,
        });
        let error = check_budget(&mac).expect_err("63 quadros de 200 ms estouram");
        let MacroBudgetError::Over { used, limit, over } = error;
        assert_eq!(limit, 248);
        assert_eq!((used, over), (252, 4));
        let line = mac.to_text(0);
        let text_error = draft_from_text(&line).expect_err("o texto é recusado antes do plano");
        assert!(
            text_error.contains("orçamento do fornecedor"),
            "{text_error}"
        );
        assert!(text_error.contains("248"));
    }

    // ------------------------------------------------ text step (1..=3 chars)
    #[test]
    fn a_text_step_carries_one_to_three_characters_and_expands_to_keys() {
        let step = TextStep::new("aB1", 40).expect("três caracteres");
        let events = step.events();
        // 3 characters × press + release, plus the trailing delay.
        assert_eq!(events.len(), 7);
        assert_eq!(text_key('a'), Some((0x04, 0)));
        assert_eq!(
            text_key('B'),
            Some((0x05, royuan_codec::macro_edit::MOD_LSHIFT))
        );
        assert_eq!(text_key('1'), Some((0x1E, 0)));
        assert!(matches!(
            events[2],
            royuan_codec::macro_edit::MacroEvent::Key {
                usage: 0x05,
                mods,
                down: true,
                ..
            } if mods == royuan_codec::macro_edit::MOD_LSHIFT
        ));
    }

    #[test]
    fn a_text_step_is_refused_typed_when_empty_long_or_not_ascii() {
        assert_eq!(TextStep::new("", 0).unwrap_err(), TextStepError::Empty);
        assert_eq!(
            TextStep::new("abcd", 0).unwrap_err(),
            TextStepError::TooLong { chars: 4, limit: 3 }
        );
        assert_eq!(
            TextStep::new("ç", 0).unwrap_err(),
            TextStepError::Unsupported('ç')
        );
        // Every refusal has a sentence the page can print and none of them
        // invents a byte.
        for text in ["", "abcd"] {
            let error = TextStep::new(text, 0).unwrap_err();
            assert!(!error.message().is_empty());
        }
        assert_eq!(
            append_text("not a macro line", &TextStep::new("a", 0).unwrap()),
            Err(TextStepError::InvalidMacro)
        );
    }

    #[test]
    fn inserting_a_text_step_appends_it_and_the_budget_still_rules() {
        let base = "macro(3) name=\"x\" repeat=1: press(A) release(A)";
        let step = TextStep::new("Hi", 0).expect("dois caracteres");
        let line = append_text(base, &step).expect("cabe");
        let draft = draft_from_text(&line).expect("linha válida");
        assert_eq!(draft.slot, 3);
        // A, A, H (shift + key), H, i, i: the uppercase letter costs 4 records.
        assert_eq!(draft.records, 8);
        // refazer a volta: o texto rende o mesmo slot e o mesmo custo
        let again = append_text(&draft.macro_.to_text(3), &step).expect("cabe");
        let twice = draft_from_text(&again).expect("linha válida");
        assert_eq!(twice.records, 14);
        assert!(twice.budget.units > draft.budget.units);
    }

    #[test]
    fn the_text_step_cannot_push_the_macro_past_the_248_units() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // 55 long-delay presses: 55 + 55×3 = 220 units; a 3-char step adds 6
        // records/units (226, 61 records) — fits both limits.
        let mut mac = Macro::new("quase", 1);
        for _ in 0..55 {
            mac.events.push(royuan_codec::macro_edit::MacroEvent::Key {
                usage: 0x04,
                mods: 0,
                down: true,
                delay_ms: 200,
            });
        }
        let line = mac.to_text(0);
        let step = TextStep::new("abc", 0).expect("três");
        let after = append_text(&line, &step).expect("ainda cabe");
        let draft = draft_from_text(&after).expect("válido");
        assert_eq!(draft.budget.units, 226);
        // 61 long-delay presses: 61 + 61×3 = 244 units, 61 records. Adding a
        // 3-character step costs 6 more records/units, which crosses the 248
        // budget before any page is built.
        let mut mac = Macro::new("cheio", 1);
        for _ in 0..61 {
            mac.events.push(royuan_codec::macro_edit::MacroEvent::Key {
                usage: 0x04,
                mods: 0,
                down: true,
                delay_ms: 200,
            });
        }
        let full = mac.to_text(0);
        assert_eq!(
            draft_from_text(&full)
                .expect("244 unidades cabem")
                .budget
                .units,
            244
        );
        let error = append_text(&full, &step).expect_err("estoura");
        assert!(matches!(error, TextStepError::Budget(_)), "{error:?}");
        assert!(error.message().contains("orçamento"));
    }
}
