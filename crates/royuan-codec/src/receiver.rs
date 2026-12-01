//! The 2.4 GHz receiver: its own opcodes, and what its status frame means.
//!
//! The receiver answers `0xF7`/`0xF6`/`0xFC` itself and relays anything else to
//! the selected device. Its replies do **not** echo the opcode, so the only
//! thing a caller can assert about a status reply is its shape, which is this
//! module.
//!
//! | byte | meaning |
//! |---|---|
//! | 0 | `1` when a relayed reply is waiting |
//! | 1 | keyboard battery, percent |
//! | 2 | mouse battery (vendor JS only) |
//! | 3 | keyboard online when `0` |
//! | 4 | mouse online when `0` |
//! | 5 | `1` when the receiver accepts a command to relay |
//! | 6 | `1` keyboard, `2` mouse, `3` both |
//! | 7, 8 | RF boot flags, both `1` in boot, both `0` done |

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{checksum_bit7, frame_with, Report};
use crate::opcodes::RelayTarget;

/// Link status.
pub const STATUS: u8 = 0xF7;
/// Select a relay target.
pub const SELECT: u8 = 0xF6;
/// Release a relayed reply for reading.
pub const RELEASE: u8 = 0xFC;

/// Bytes a status reply needs before every field is meaningful.
pub const STATUS_LEN: usize = 9;

/// Decoded `0xF7` reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiverStatus {
    /// Byte 0: a relayed reply is waiting to be released and read.
    pub reply_pending: bool,
    /// Byte 1, percent.
    pub keyboard_battery: u8,
    /// Byte 2, percent. The vendor's JS decodes it; the public document only
    /// has this from JS, not from hardware.
    pub mouse_battery: u8,
    /// Byte 3: online when `0`.
    pub keyboard_online: bool,
    /// Byte 4: online when `0`.
    pub mouse_online: bool,
    /// Byte 5: `1` when the receiver will accept a command to relay.
    pub accepts_relay: bool,
    /// Byte 6, if it names one of the three targets.
    pub target: Option<RelayTarget>,
    /// Bytes 7 and 8 both `1`: the RF link is in boot mode.
    pub rf_boot: bool,
    /// The first nine bytes exactly as received.
    pub raw: [u8; STATUS_LEN],
}

impl ReceiverStatus {
    pub fn decode(reply: &[u8]) -> Result<Self, Error> {
        if reply.len() < STATUS_LEN {
            return Err(Error::ReportLength(reply.len()));
        }
        let mut raw = [0u8; STATUS_LEN];
        raw.copy_from_slice(&reply[..STATUS_LEN]);
        let target = match raw[6] {
            1 => Some(RelayTarget::Keyboard),
            2 => Some(RelayTarget::Mouse),
            3 => Some(RelayTarget::Both),
            _ => None,
        };
        Ok(Self {
            reply_pending: raw[0] == 1,
            keyboard_battery: raw[1],
            mouse_battery: raw[2],
            keyboard_online: raw[3] == 0,
            mouse_online: raw[4] == 0,
            accepts_relay: raw[5] == 1,
            target,
            rf_boot: raw[7] == 1 && raw[8] == 1,
            raw,
        })
    }

    /// Step 1 of a relayed exchange: poll until this is true.
    pub fn ready_to_send(&self) -> bool {
        self.accepts_relay
    }

    /// Step 4: poll until this is true, then release and read.
    pub fn reply_waiting(&self) -> bool {
        self.reply_pending
    }
}

/// `0xF7` status request, Bit7 checksummed like every receiver opcode.
pub fn status_request() -> Report {
    sealed(frame_with(STATUS, &[]))
}

/// `0xF6` plus the target byte: `10` keyboard, `5` mouse, `13` both.
pub fn select_target(target: RelayTarget) -> Report {
    sealed(frame_with(SELECT, &[target.code()]))
}

/// `0xFC`, bare opcode.
pub fn release() -> Report {
    sealed(frame_with(RELEASE, &[]))
}

fn sealed(mut report: Report) -> Report {
    report[7] = checksum_bit7(&report);
    report
}
