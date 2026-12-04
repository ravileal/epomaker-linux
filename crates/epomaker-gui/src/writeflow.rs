//! One write engine for every screen that writes to the board.
//!
//! Every domain (slot value, macro block, mouse field, keyboard setting) walks
//! the same five steps: read what is there, build the plan, send it, read it
//! back, compare. This module owns that sequence so a new write path cannot
//! skip the read-back or invent a fourth verdict.
//!
//! The rules the engine enforces, not just documents:
//!
//! * dry-run returns [`Verdict::Simulated`] without calling the IO at all;
//! * a transport failure before the send leaves `sent == 0`;
//! * a write that lands but does not read back identical is
//!   [`Verdict::Mismatch`], never success;
//! * the single [`NullIo`] refuses every call, so a dry-run that touched the
//!   device would fail loudly instead of pretending.

use epomaker_hid::REPORT_LEN;

use crate::frame::SlotIo;
use crate::macros::MacroIo;
use crate::mouse::MouseIo;
use crate::settings::SettingIo;

/// A value that did not read back: the four bytes of a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotMismatch {
    pub expected: [u8; 4],
    pub got: [u8; 4],
}

/// A 256-byte block whose first differing byte is this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteMismatch {
    pub offset: usize,
    pub expected: u8,
    pub got: u8,
}

/// A decoded value that did not match, already rendered for the operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMismatch {
    pub expected: String,
    pub got: String,
}

/// The one verdict every write path reports.
///
/// `M` is the domain's mismatch payload, so the UI keeps the exact bytes it
/// needs without a separate verdict type per screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict<M = ()> {
    /// Nothing was sent: dry-run.
    Simulated,
    /// The read-back matched, byte for byte.
    Landed,
    /// The board answered, but what it holds differs from the plan.
    Mismatch(M),
    /// The transport failed before we could compare.
    Failed(String),
    /// The operator (or a cancel token) stopped the flow after it started.
    Canceled,
}

impl<M> Verdict<M> {
    /// A verdict that must be shown in the danger colour.
    pub fn is_loud(&self) -> bool {
        !matches!(self, Verdict::Landed | Verdict::Simulated)
    }

    /// Success: either nothing was sent (simulated) or it landed.
    pub fn ok(&self) -> bool {
        matches!(self, Verdict::Landed | Verdict::Simulated)
    }
}

/// What [`run`] produced, step by step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow<B, R, M> {
    pub verdict: Verdict<M>,
    /// Frames/pages that actually left the process.
    pub sent: usize,
    /// Value read before the write, when the domain has one.
    pub before: Option<B>,
    /// Value read back after the write, when the read-back happened.
    pub read_back: Option<R>,
}

/// One write flow: the steps, with the domain supplying the parts.
///
/// `Io` is the domain's narrow hardware slice; `run` never calls it in
/// dry-run, which is what makes "dry-run sends nothing" a test instead of a
/// promise.
pub trait WriteFlow<Io: ?Sized> {
    type Before;
    type ReadBack;
    type Mismatch;

    /// Dry-run plans are answered locally and touch no IO.
    fn dry_run(&self) -> bool;

    /// Step 1: read what the board holds now (or use the recorded `before`).
    fn read_before(&self, io: &mut Io) -> Result<Self::Before, String>;

    /// Step 3: send the plan. On failure, report how many frames left first.
    fn send_all(&self, io: &mut Io) -> Result<usize, (usize, String)>;

    /// Step 4: read the same thing back.
    fn reread(&self, io: &mut Io) -> Result<Self::ReadBack, String>;

    /// Step 5: compare, carrying the domain's own mismatch payload.
    fn compare(&self, got: &Self::ReadBack) -> Verdict<Self::Mismatch>;

    /// What the outcome shows when nothing was sent.
    fn simulated(&self) -> (Option<Self::Before>, Option<Self::ReadBack>);
}

/// Run the five steps in the only order that is honest.
pub fn run<Io: ?Sized, F: WriteFlow<Io>>(flow: &F, io: &mut Io) -> Flow<F::Before, F::ReadBack, F::Mismatch> {
    if flow.dry_run() {
        let (before, read_back) = flow.simulated();
        return Flow {
            verdict: Verdict::Simulated,
            sent: 0,
            before,
            read_back,
        };
    }
    let before = match flow.read_before(io) {
        Ok(before) => before,
        Err(reason) => {
            return Flow {
                verdict: Verdict::Failed(reason),
                sent: 0,
                before: None,
                read_back: None,
            }
        }
    };
    let sent = match flow.send_all(io) {
        Ok(sent) => sent,
        Err((sent, reason)) => {
            return Flow {
                verdict: Verdict::Failed(reason),
                sent,
                before: Some(before),
                read_back: None,
            }
        }
    };
    match flow.reread(io) {
        Ok(got) => Flow {
            verdict: flow.compare(&got),
            sent,
            before: Some(before),
            read_back: Some(got),
        },
        Err(reason) => Flow {
            verdict: Verdict::Failed(reason),
            sent,
            before: Some(before),
            read_back: None,
        },
    }
}

/// The only dry-run IO: every call is an error, so a second write path cannot
/// quietly open the device.
pub struct NullIo;

impl SlotIo for NullIo {
    fn send(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn read_back(&mut self, _profile: u8, _slot: u8) -> Result<[u8; 4], String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

impl MacroIo for NullIo {
    fn send_frame(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn read_slot(&mut self, _slot: u8) -> Result<Vec<u8>, String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

impl MouseIo for NullIo {
    fn read(&mut self, _request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn write(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

impl SettingIo for NullIo {
    fn read(&mut self, _request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn write(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

impl crate::magnetic_page::MagneticIo for NullIo {
    fn read_page(
        &mut self,
        _field: royuan_codec::magnetic::MagneticField,
        _page: u8,
    ) -> Result<[u8; REPORT_LEN], String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn send(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

impl crate::recoil_page::RecoilIo for NullIo {
    fn read_page(&mut self, _gun: u8, _page: u8) -> Result<[u8; REPORT_LEN], String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn write_page(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn read_buttons(
        &mut self,
        _profile: u8,
    ) -> Result<[ch585_codec::buttons::ButtonFunction; crate::remap_page::BUTTONS], String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn write_button(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flow that records the order of its steps.
    struct Probe {
        dry_run: bool,
        log: std::cell::RefCell<Vec<&'static str>>,
    }

    impl WriteFlow<()> for Probe {
        type Before = u8;
        type ReadBack = u8;
        type Mismatch = TextMismatch;

        fn dry_run(&self) -> bool {
            self.dry_run
        }
        fn read_before(&self, _io: &mut ()) -> Result<u8, String> {
            self.log.borrow_mut().push("before");
            Ok(1)
        }
        fn send_all(&self, _io: &mut ()) -> Result<usize, (usize, String)> {
            self.log.borrow_mut().push("send");
            Ok(1)
        }
        fn reread(&self, _io: &mut ()) -> Result<u8, String> {
            self.log.borrow_mut().push("reread");
            Ok(2)
        }
        fn compare(&self, got: &u8) -> Verdict<TextMismatch> {
            Verdict::Mismatch(TextMismatch {
                expected: "1".to_string(),
                got: got.to_string(),
            })
        }
        fn simulated(&self) -> (Option<u8>, Option<u8>) {
            (Some(1), None)
        }
    }

    #[test]
    fn the_steps_run_in_order_before_send_reread_compare() {
        let probe = Probe {
            dry_run: false,
            log: std::cell::RefCell::new(Vec::new()),
        };
        let flow = run(&probe, &mut ());
        assert_eq!(*probe.log.borrow(), vec!["before", "send", "reread"]);
        assert_eq!(flow.sent, 1);
        assert_eq!(
            flow.verdict,
            Verdict::Mismatch(TextMismatch {
                expected: "1".to_string(),
                got: "2".to_string(),
            })
        );
        assert!(flow.verdict.is_loud());
    }

    #[test]
    fn a_dry_run_calls_no_step_and_reports_zero_sent() {
        let probe = Probe {
            dry_run: true,
            log: std::cell::RefCell::new(Vec::new()),
        };
        let flow = run(&probe, &mut ());
        assert!(probe.log.borrow().is_empty(), "dry-run não executa passo nenhum");
        assert_eq!(flow.verdict, Verdict::Simulated);
        assert_eq!(flow.sent, 0);
        assert_eq!(flow.before, Some(1));
        assert_eq!(flow.read_back, None);
    }

    #[test]
    fn the_null_io_refuses_every_domain_operation() {
        let mut io = NullIo;
        assert!(SlotIo::send(&mut io, &[0u8; REPORT_LEN]).is_err());
        assert!(SlotIo::read_back(&mut io, 0, 0).is_err());
        assert!(MacroIo::send_frame(&mut io, &[0u8; REPORT_LEN]).is_err());
        assert!(MacroIo::read_slot(&mut io, 0).is_err());
        assert!(MouseIo::read(&mut io, &[0u8; REPORT_LEN]).is_err());
        assert!(MouseIo::write(&mut io, &[0u8; REPORT_LEN]).is_err());
        assert!(SettingIo::read(&mut io, &[0u8; REPORT_LEN]).is_err());
        assert!(SettingIo::write(&mut io, &[0u8; REPORT_LEN]).is_err());
    }
}
