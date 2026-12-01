//! The write the GUI is allowed to perform: **one** slot, one frame.
//!
//! This is the same shape `epomaker slot-write` proved on the HE65 V2
//! (`crates/epomaker-cli/src/slotwrite.rs`): a single `0x0A` frame with the
//! commit bit in byte 5 and the value at bytes 8..12, no frame before it, a
//! 100 ms vendor sleep after it, then one page read to see whether the firmware
//! took the value. Nothing here talks to hardware: the caller supplies a
//! [`SlotIo`], which is what makes "dry-run sends nothing" a test instead of a
//! promise.

use epomaker_hid::{packet, REPORT_LEN};

/// One pending single-slot edit, with everything the confirmation dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WritePlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub profile: u8,
    pub slot: u8,
    /// Value read from the board (or from the sample capture in demo mode).
    pub before: [u8; 4],
    /// Value the operator picked.
    pub after: [u8; 4],
    pub dry_run: bool,
}

impl WritePlan {
    /// The exact 64-byte feature report this plan sends.
    pub fn frame(&self) -> [u8; REPORT_LEN] {
        slot_frame(self.profile, self.slot, self.after, true)
    }

    /// Bytes 0..12, the part that carries the command (the rest is zero pad).
    pub fn frame_head_hex(&self) -> String {
        hex(&self.frame()[..12])
    }

    pub fn frame_hex(&self) -> String {
        hex(&self.frame())
    }

    pub fn before_hex(&self) -> String {
        hex(&self.before)
    }

    pub fn after_hex(&self) -> String {
        hex(&self.after)
    }

    pub fn is_noop(&self) -> bool {
        self.before == self.after
    }

    /// The plan that puts the captured value back — the "Restaurar" button.
    pub fn reversed(&self) -> WritePlan {
        WritePlan {
            before: self.after,
            after: self.before,
            ..self.clone()
        }
    }
}

/// `0a perfil slot 00 00 commit 00 ck` with the 4-byte value at 8..12.
pub fn slot_frame(profile: u8, slot: u8, value: [u8; 4], commit: bool) -> [u8; REPORT_LEN] {
    let mut frame = packet(0x0A, &[profile, slot, 0, 0, u8::from(commit), 0]);
    frame[8..12].copy_from_slice(&value);
    frame
}

/// `8a perfil ff pagina 00 00 00 ck` — one 64-byte page of the keymap.
pub fn read_page_frame(profile: u8, page: u8) -> [u8; REPORT_LEN] {
    packet(0x8A, &[profile, 0xFF, page, 0, 0, 0])
}

pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a plan did, for the UI to render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing was sent: dry-run.
    Simulated,
    /// The value came back byte for byte.
    Landed,
    /// The board answered, but the slot did not change.
    Mismatch { expected: [u8; 4], got: [u8; 4] },
    /// The transport failed before we could compare.
    Failed(String),
}

impl Verdict {
    pub fn is_loud(&self) -> bool {
        !matches!(self, Verdict::Landed | Verdict::Simulated)
    }
}

/// Result of [`perform`]: how many frames left the process and what came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub verdict: Verdict,
    pub sent: usize,
    pub read_back: Option<[u8; 4]>,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        matches!(self.verdict, Verdict::Landed | Verdict::Simulated)
    }
}

/// The narrow slice of hardware the write path needs.
pub trait SlotIo {
    fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;
    fn read_back(&mut self, profile: u8, slot: u8) -> Result<[u8; 4], String>;
}

/// A [`SlotIo`] that refuses to touch anything: used by dry-run.
pub struct NullIo;

impl SlotIo for NullIo {
    fn send(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn read_back(&mut self, _profile: u8, _slot: u8) -> Result<[u8; 4], String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

/// Execute a plan: one frame, one read-back, one comparison.
///
/// In dry-run the [`SlotIo`] is never called — the plan has already been
/// rendered by the caller, and the outcome says nothing was sent.
pub fn perform(io: &mut dyn SlotIo, plan: &WritePlan) -> Outcome {
    if plan.dry_run {
        return Outcome {
            verdict: Verdict::Simulated,
            sent: 0,
            read_back: Some(plan.before),
        };
    }
    let frame = plan.frame();
    if let Err(error) = io.send(&frame) {
        return Outcome {
            verdict: Verdict::Failed(error),
            sent: 0,
            read_back: None,
        };
    }
    match io.read_back(plan.profile, plan.slot) {
        Ok(got) => {
            let verdict = if got == plan.after {
                Verdict::Landed
            } else {
                Verdict::Mismatch {
                    expected: plan.after,
                    got,
                }
            };
            Outcome {
                verdict,
                sent: 1,
                read_back: Some(got),
            }
        }
        Err(error) => Outcome {
            verdict: Verdict::Failed(error),
            sent: 1,
            read_back: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::keymap::KeySlot;

    /// Records every frame and answers the read-back with whatever it holds.
    struct MockIo {
        sent: Vec<[u8; REPORT_LEN]>,
        reads: usize,
        value: [u8; 4],
        fail_send: bool,
    }

    impl MockIo {
        fn new(value: [u8; 4]) -> Self {
            Self {
                sent: Vec::new(),
                reads: 0,
                value,
                fail_send: false,
            }
        }
    }

    impl SlotIo for MockIo {
        fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            if self.fail_send {
                return Err("control endpoint estolado".to_string());
            }
            // The board applies the value it was sent.
            self.value.copy_from_slice(&frame[8..12]);
            self.sent.push(*frame);
            Ok(())
        }
        fn read_back(&mut self, _profile: u8, _slot: u8) -> Result<[u8; 4], String> {
            self.reads += 1;
            Ok(self.value)
        }
    }

    fn plan(after: [u8; 4]) -> WritePlan {
        WritePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            slot: 12,
            before: [0x00, 0x00, 0x0A, 0x00],
            after,
            dry_run: false,
        }
    }

    #[test]
    fn the_frame_is_the_one_proven_on_the_board() {
        // `0a 00 0c 00 00 01 00 e8 00 00 0a 00` — slot 12, profile 0, usage 0x0A.
        let frame = slot_frame(0, 12, [0x00, 0x00, 0x0A, 0x00], true);
        assert_eq!(frame_head_str(&frame), "0a 00 0c 00 00 01 00 e8 00 00 0a 00");
        assert_eq!(frame[0], 0x0A);
        assert_eq!(frame[2], 12);
        assert_eq!(frame[5], 1, "byte 5 é o commit");
        let sum: u8 = frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(frame[7]), 0xFF);
        assert_eq!(frame[12..], [0u8; 52]);
    }

    fn frame_head_str(frame: &[u8; REPORT_LEN]) -> String {
        hex(&frame[..12])
    }

    #[test]
    fn a_plan_renders_the_same_frame_it_sends() {
        let plan = plan([0x00, 0x00, 0x29, 0x00]);
        let frame = plan.frame();
        assert_eq!(&frame[8..12], &[0x00, 0x00, 0x29, 0x00]);
        assert_eq!(plan.frame_hex().split(' ').count(), REPORT_LEN);
        assert_eq!(plan.frame_head_hex().split(' ').count(), 12);
        assert!(!plan.is_noop());
    }

    #[test]
    fn read_page_frame_carries_profile_page_and_checksum() {
        let frame = read_page_frame(2, 3);
        assert_eq!(&frame[..7], &[0x8A, 2, 0xFF, 3, 0, 0, 0]);
        let sum: u8 = frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(frame[7]), 0xFF);
    }

    #[test]
    fn dry_run_sends_nothing_and_still_shows_the_frame() {
        let mut io = MockIo::new([0xAA; 4]);
        let mut dry = plan([0x00, 0x00, 0x29, 0x00]);
        dry.dry_run = true;
        let outcome = perform(&mut io, &dry);
        assert_eq!(outcome.sent, 0, "dry-run não pode enviar");
        assert_eq!(io.sent.len(), 0);
        assert_eq!(io.reads, 0, "dry-run não pode ler");
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert!(!dry.frame_hex().is_empty(), "mesmo no dry-run o frame aparece");
    }

    #[test]
    fn a_real_write_is_one_frame_and_one_read_back() {
        let mut io = MockIo::new([0x00, 0x00, 0x0A, 0x00]);
        let outcome = perform(&mut io, &plan([0x00, 0x00, 0x29, 0x00]));
        assert_eq!(io.sent.len(), 1, "um frame só, nunca uma rajada");
        assert_eq!(io.reads, 1, "uma leitura de volta");
        assert_eq!(outcome.sent, 1);
        assert_eq!(outcome.verdict, Verdict::Landed);
        assert_eq!(outcome.read_back, Some([0x00, 0x00, 0x29, 0x00]));
    }

    #[test]
    fn a_stubborn_slot_is_a_loud_mismatch_and_the_plan_reverses() {
        struct Stubborn {
            value: [u8; 4],
        }
        impl SlotIo for Stubborn {
            fn send(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
                Ok(())
            }
            fn read_back(&mut self, _profile: u8, _slot: u8) -> Result<[u8; 4], String> {
                Ok(self.value)
            }
        }
        let mut io = Stubborn {
            value: [0x00, 0x00, 0x0A, 0x00],
        };
        let write = plan([0x00, 0x00, 0x29, 0x00]);
        let outcome = perform(&mut io, &write);
        assert_eq!(
            outcome.verdict,
            Verdict::Mismatch {
                expected: [0x00, 0x00, 0x29, 0x00],
                got: [0x00, 0x00, 0x0A, 0x00],
            }
        );
        assert!(outcome.verdict.is_loud());

        let restore = write.reversed();
        assert_eq!(restore.after, write.before);
        assert_eq!(restore.before, write.after);
        let back = perform(&mut io, &restore);
        assert!(back.ok(), "restaurar o valor lido tem de bater");
    }

    #[test]
    fn a_failed_send_never_reaches_the_read_back() {
        let mut io = MockIo::new([0x00; 4]);
        io.fail_send = true;
        let outcome = perform(&mut io, &plan([0x00, 0x00, 0x29, 0x00]));
        assert_eq!(outcome.sent, 0);
        assert!(matches!(outcome.verdict, Verdict::Failed(_)));
        assert!(outcome.verdict.is_loud());
    }

    #[test]
    fn slot_values_decode_back_to_what_the_operator_picked() {
        let plan = plan(KeySlot::Hid { usage: 0x29 }.encode());
        assert_eq!(
            KeySlot::decode(plan.after),
            KeySlot::Hid { usage: 0x29 },
            "o frame carrega [0,0,usage,0]"
        );
    }
}
