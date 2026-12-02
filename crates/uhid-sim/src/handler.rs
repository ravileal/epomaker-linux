//! The pluggable feature-report handler behind [`crate::uhid::Server`].
//!
//! A [`Handler`] is whatever answers the 64-byte feature frames a host writes
//! to the virtual node. Two implementations ship here:
//!
//! * [`crate::firmware::FakeFirmware`] — a full ROYUAN state machine with an
//!   in-memory keymap, used by the acceptance harness;
//! * [`crate::he65::He65Firmware`] — a thin impersonator that answers exactly
//!   the frames a real 3151:5030 HE65 V2 answers and logs everything else, used
//!   to capture what a vendor app sends without touching the board.
//!
//! The trait is deliberately tiny: a `SET_REPORT` carries the request, a
//! `GET_REPORT` carries no payload on this kernel and returns whatever the
//! handler staged. Keeping the staging inside the handler lets a device order
//! request/answer however its real firmware does (the ROYUAN board answers one
//! report late; a plain status-echo device answers the next read).

pub use royuan_codec::frame::{Report, REPORT_LEN};

/// What the handler did with one frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handled {
    /// Opcode as it arrived.
    pub opcode: u8,
    /// Short verb for the JSON log (`identify`, `get-page`, `set-slot`, …).
    pub action: &'static str,
    pub ok: bool,
    /// The 64-byte feature frame to answer the next `GET_REPORT` with.
    pub reply: Option<Report>,
    /// Human-readable detail for the log.
    pub detail: String,
}

impl Handled {
    pub fn reply(opcode: u8, action: &'static str, reply: Report, detail: impl Into<String>) -> Self {
        Self {
            opcode,
            action,
            ok: true,
            reply: Some(reply),
            detail: detail.into(),
        }
    }

    pub fn applied(opcode: u8, action: &'static str, detail: impl Into<String>) -> Self {
        Self {
            opcode,
            action,
            ok: true,
            reply: None,
            detail: detail.into(),
        }
    }

    pub fn refused(opcode: u8, action: &'static str, detail: impl Into<String>) -> Self {
        Self {
            opcode,
            action,
            ok: false,
            reply: None,
            detail: detail.into(),
        }
    }
}

/// The device side of the UHID conversation.
pub trait Handler: Send {
    /// Handle one 64-byte feature frame written by the host.
    fn handle(&mut self, frame: &[u8]) -> Handled;

    /// The 65 bytes (`report id` + 64) answering a feature `GET_REPORT`.
    fn answer_get(&mut self, report_number: u8, report_type: u8) -> [u8; REPORT_LEN + 1];
}
