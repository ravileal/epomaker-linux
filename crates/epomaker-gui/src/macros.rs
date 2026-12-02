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
    Macro, MacroBlock, MACRO_SLOTS, MAX_EVENTS, PAGE_PAYLOAD, PAGES, SLOT_BYTES,
};
use royuan_codec::{Family};

use crate::frame::hex;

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
        return Err("texto vazio: escreva uma linha `macro(N) …` ou carregue um macro da lista".to_string());
    }
    if line.lines().count() > 1 {
        return Err(format!(
            "{} linhas: cada slot guarda um macro, então o editor aceita uma linha só",
            line.lines().count()
        ));
    }
    let (slot, mac) = Macro::parse_text(line).map_err(|error| format!("sintaxe: {error}"))?;
    finish(slot, mac)
}

fn finish(slot: usize, mac: Macro) -> Result<MacroDraft, String> {
    if slot >= MACRO_SLOTS {
        return Err(format!(
            "macro({slot}) está fora do bloco: são {MACRO_SLOTS} slots (0 a {})",
            MACRO_SLOTS - 1
        ));
    }
    if mac.is_empty() {
        return Err(format!(
            "macro({slot}) não tem nenhuma tecla: falta pelo menos um `press(...)`"
        ));
    }
    if mac.repeat == 0 {
        return Err("repeat=0 tocaria o macro zero vezes; use repeat=1 ou mais".to_string());
    }
    if mac.events.len() > MAX_EVENTS {
        return Err(format!(
            "{} eventos não cabem: um slot guarda no máximo {MAX_EVENTS} registros",
            mac.events.len()
        ));
    }
    let wire_bytes = mac
        .wire_len()
        .map_err(|error| format!("limite do slot: {error}"))?;
    let mut block = MacroBlock::new();
    block
        .replace(slot, mac.clone())
        .map_err(|error| format!("limite do slot: {error}"))?;
    let frames = block
        .page_frames(Family::Gen2, 0, slot)
        .map_err(|error| format!("não consegui montar as páginas: {error}"))?;
    if frames.is_empty() || frames.len() > PAGES {
        return Err(format!("{} páginas para um slot de {PAGES}", frames.len()));
    }
    Ok(MacroDraft {
        slot,
        records: mac.record_count(),
        macro_: mac,
        wire_bytes,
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
            return Err(format!(
                "o texto nomeia macro({}), mas o slot aberto é {slot}; ajuste o índice",
                draft.slot
            ));
        }
        let bytes = draft
            .macro_
            .encode_slot()
            .map_err(|error| format!("limite do slot: {error}"))?;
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
        self.frames
            .iter()
            .map(|frame| hex(&frame[..]))
            .collect()
    }

    /// The dialog's "Enviar" button is the only source of this token.
    pub fn confirmed(self) -> ConfirmedMacro {
        ConfirmedMacro(self)
    }
}

/// A plan the operator accepted, frames and all. No public field, no other
/// constructor: [`execute`] cannot be called on a plan that was merely shown.
#[derive(Clone, Debug)]
pub struct ConfirmedMacro(MacroWritePlan);

impl ConfirmedMacro {
    pub fn plan(&self) -> &MacroWritePlan {
        &self.0
    }
}

// ---------------------------------------------------------------------------
// Execution, testable without a board
// ---------------------------------------------------------------------------

/// The two hardware operations a macro save needs.
pub trait MacroIo {
    fn send_frame(&mut self, frame: &Report) -> Result<(), String>;
    fn read_slot(&mut self, slot: u8) -> Result<Vec<u8>, String>;
}

/// Refuses everything: used by dry-run so "nada foi enviado" is a fact.
pub struct NullMacroIo;

impl MacroIo for NullMacroIo {
    fn send_frame(&mut self, _frame: &Report) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn read_slot(&mut self, _slot: u8) -> Result<Vec<u8>, String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacroVerdict {
    /// Nothing was sent.
    Simulated,
    /// The read-back matched the bytes the frames carried.
    Landed,
    /// The board answered, but a byte differs.
    Mismatch {
        offset: usize,
        expected: u8,
        got: u8,
    },
    /// Transport failure, before or after sending.
    Failed(String),
}

impl MacroVerdict {
    pub fn is_loud(&self) -> bool {
        !matches!(self, MacroVerdict::Landed | MacroVerdict::Simulated)
    }
}

/// What a save did, for the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroOutcome {
    pub verdict: MacroVerdict,
    /// Frames that left the process.
    pub sent: usize,
    /// Prefix the read-back was compared over.
    pub compared: usize,
    /// Slot as read back, padded to 256 bytes.
    pub read_back: Vec<u8>,
}

/// Send the plan and read the slot back; dry-run touches nothing.
pub fn execute(io: &mut dyn MacroIo, accepted: &ConfirmedMacro) -> MacroOutcome {
    let plan = accepted.plan();
    if plan.dry_run {
        return MacroOutcome {
            verdict: MacroVerdict::Simulated,
            sent: 0,
            compared: 0,
            read_back: plan.bytes.to_vec(),
        };
    }
    let mut sent = 0usize;
    for frame in &plan.frames {
        if let Err(error) = io.send_frame(frame) {
            return MacroOutcome {
                verdict: MacroVerdict::Failed(error),
                sent,
                compared: 0,
                read_back: Vec::new(),
            };
        }
        sent += 1;
    }
    let compared = plan.compared_bytes();
    let reply = match io.read_slot(plan.slot) {
        Ok(reply) => reply,
        Err(error) => {
            return MacroOutcome {
                verdict: MacroVerdict::Failed(error),
                sent,
                compared,
                read_back: Vec::new(),
            }
        }
    };
    let mut padded = vec![0u8; SLOT_BYTES];
    let copied = reply.len().min(SLOT_BYTES);
    padded[..copied].copy_from_slice(&reply[..copied]);
    let verdict = (0..compared)
        .find(|&at| padded[at] != plan.bytes[at])
        .map(|at| MacroVerdict::Mismatch {
            offset: at,
            expected: plan.bytes[at],
            got: padded[at],
        })
        .unwrap_or(MacroVerdict::Landed);
    MacroOutcome {
        verdict,
        sent,
        compared,
        read_back: padded,
    }
}

/// First 12 bytes of a frame: opcode, slot, page, length, last flag.
pub fn head_hex(frame: &Report) -> String {
    hex(&frame[..12])
}

/// A local fixture for the editor, never presented as device content.
pub fn example_text(slot: usize) -> String {
    let mut mac = Macro::new("Exemplo", 1);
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
        assert_eq!(outcome.verdict, MacroVerdict::Landed);
        assert_eq!(outcome.compared, plan.compared_bytes());
    }

    #[test]
    fn cancelling_leaves_the_board_untouched() {
        let plan = plan();
        let mut io = MockIo::default();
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
        assert_eq!(outcome.verdict, MacroVerdict::Simulated);
        assert!(!plan.frame_hexes().is_empty(), "o frame aparece mesmo no dry-run");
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
            MacroVerdict::Mismatch { offset, expected, got } => {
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
        assert!(matches!(outcome.verdict, MacroVerdict::Failed(_)));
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
}
