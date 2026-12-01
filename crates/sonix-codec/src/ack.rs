//! Acknowledgement and response decoders.
//!
//! Three different "acks" exist in this family and they are not
//! interchangeable:
//!
//! 1. **Family-B control ack** — the reply echoes `04 <command>` and sets
//!    byte 3 to `01`. (`docs/MACOS-800A.md:151-153`, `legacy.rs:142-151`;
//!    `ai-docs/hid-protocol.md:132-140`.)
//! 2. **LCD page ack** — 64 bytes on interrupt EP IN beginning
//!    `01 5a 02 00`. (`ai-docs/hid-protocol.md:571`,
//!    `ai-docs/lcd-upload-investigation.md:315`.)
//! 3. **Family-A response** — `0x55` magic, command echo, length, address.
//!    (`docs/PROTOCOL.md:78-89`.)

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::frame::{HEADER_LEN, MAGIC_INCOMING, PACKET_LEN};

/// Status byte value meaning "accepted".
///
/// `legacy.rs:147` — `reply[0] != 4 || reply[1] != command || reply[3] != 1`.
pub const ACK_STATUS_OK: u8 = 0x01;

/// Status byte value meaning "busy / refused for now".
///
/// `legacy.rs:163-165` — "START answers status FF or an empty report" for up to
/// ~2 s after a session that ended without COMMIT.
pub const ACK_STATUS_BUSY: u8 = 0xFF;

/// Family-B control reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlAck {
    /// Command byte echoed from the request.
    pub command: u8,
    /// Subcommand byte echoed from the request.
    pub subcommand: u8,
    /// Status at offset 3: `01` accepted, `FF` busy/refused.
    pub status: u8,
}

impl ControlAck {
    /// Parse a reply payload (64 bytes on the wire, report ID already
    /// stripped). Short slices are accepted as long as the four header bytes
    /// are present, because some transports hand back only the populated
    /// prefix.
    pub fn parse(reply: &[u8]) -> Result<Self> {
        if reply.len() < 4 {
            return Err(Error::ShortBuffer {
                needed: 4,
                got: reply.len(),
            });
        }
        Ok(Self {
            command: reply[1],
            subcommand: reply[2],
            status: reply[3],
        })
    }

    /// True when the device accepted the command.
    pub const fn is_ok(&self) -> bool {
        self.status == ACK_STATUS_OK
    }

    /// True when the device is busy rather than rejecting the command.
    pub const fn is_busy(&self) -> bool {
        self.status == ACK_STATUS_BUSY
    }

    /// Fail unless this ack echoes `command` with status [`ACK_STATUS_OK`].
    pub fn require(&self, command: u8) -> Result<()> {
        if self.command != command || !self.is_ok() {
            return Err(Error::Rejected {
                command,
                status: self.status,
            });
        }
        Ok(())
    }

    /// An all-zero report, which the firmware also uses to mean "not now".
    pub fn is_empty_report(reply: &[u8]) -> bool {
        !reply.is_empty() && reply.iter().all(|&b| b == 0)
    }

    /// The busy test used for START: all-zero, or `04 18 00 FF`.
    ///
    /// `legacy.rs:174` — `reply.iter().all(|&b| b == 0) || reply[..4] == [4,
    /// START, 0, 0xff]`.
    pub fn looks_busy(reply: &[u8]) -> bool {
        Self::is_empty_report(reply)
            || (reply.len() >= 4 && reply[..4] == [0x04, crate::lcd::CMD_START, 0x00, 0xFF])
    }
}

/// LCD data-page acknowledgement, 64 bytes on interrupt EP IN.
///
/// `ai-docs/hid-protocol.md:571` — "The ACK for each page is `01 5a 02 00 ...`
/// (64 bytes)"; `ai-docs/lcd-upload-investigation.md:327` — "Every page ACK is
/// `01 5a 02 00 ...` — the `5a` matches the magic byte used in the clock sync
/// protocol."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageAck {
    /// Marker byte, always `0x01`.
    pub marker: u8,
    /// Magic byte, always `0x5A`.
    pub magic: u8,
    /// Opcode, `0x02` for a data-page ack.
    pub opcode: u8,
    /// Status byte at offset 3; `0x00` on success.
    pub status: u8,
}

impl PageAck {
    /// First four bytes of every accepted page ack.
    pub const MAGIC: [u8; 4] = [0x01, 0x5A, 0x02, 0x00];

    /// Parse and validate the four-byte prefix.
    pub fn parse(buf: &[u8]) -> Result<Self> {
        if buf.len() < 4 {
            return Err(Error::ShortBuffer {
                needed: 4,
                got: buf.len(),
            });
        }
        let ack = Self {
            marker: buf[0],
            magic: buf[1],
            opcode: buf[2],
            status: buf[3],
        };
        if ack.marker != 0x01 || ack.magic != 0x5A || ack.opcode != 0x02 {
            return Err(Error::BadAck(format!(
                "expected 01 5a 02 00, got {:02x} {:02x} {:02x} {:02x}",
                buf[0], buf[1], buf[2], buf[3]
            )));
        }
        Ok(ack)
    }

    /// True when the page was accepted.
    pub const fn is_ok(&self) -> bool {
        self.status == 0x00
    }
}

/// Family-A response frame (`0x55` magic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebResponse<'a> {
    /// Command byte echoed by the device.
    pub command: u8,
    /// Length or type byte.
    pub len_or_type: u8,
    /// Little-endian address at bytes 3–4.
    pub address: u16,
    /// Bytes from offset 8 to the end of what the transport returned.
    pub payload: &'a [u8],
}

impl<'a> WebResponse<'a> {
    /// Parse a response frame. Rejects anything whose first byte is not
    /// [`MAGIC_INCOMING`], which is how the driver filters out keyboard input
    /// reports arriving on the same handle.
    pub fn parse(buf: &'a [u8]) -> Result<Self> {
        if buf.len() < HEADER_LEN {
            return Err(Error::ShortBuffer {
                needed: HEADER_LEN,
                got: buf.len(),
            });
        }
        if buf[0] != MAGIC_INCOMING {
            return Err(Error::BadAck(format!(
                "not a response frame: magic 0x{:02x}",
                buf[0]
            )));
        }
        Ok(Self {
            command: buf[1],
            len_or_type: buf[2],
            address: u16::from_le_bytes([buf[3], buf[4]]),
            payload: &buf[HEADER_LEN..buf.len().min(PACKET_LEN)],
        })
    }

    /// Payload truncated to the declared length.
    pub fn data(&self) -> &'a [u8] {
        let n = usize::from(self.len_or_type).min(self.payload.len());
        &self.payload[..n]
    }

    /// Command this response belongs to.
    pub const fn is_command(&self, command: u8) -> bool {
        self.command == command
    }
}

/// Command byte the firmware uses when acknowledging a TFT chunk.
///
/// `docs/PROTOCOL.md:205` — "The firmware acks each chunk with cmd 65
/// (`SET_LED_USER_ANIMATION`), not 80."
pub const TFT_CHUNK_ACK_CMD: u8 = 65;

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(command: u8, status: u8) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[0] = 0x04;
        r[1] = command;
        r[3] = status;
        r
    }

    #[test]
    fn control_ack_accepts_the_documented_begin_reply() {
        // ai-docs/hid-protocol.md:136 — "Response: 04 18 00 01 00 00 ..."
        let raw = [
            0x04, 0x18, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ];
        let ack = ControlAck::parse(&raw).unwrap();
        assert_eq!(ack.command, 0x18);
        assert_eq!(ack.subcommand, 0);
        assert_eq!(ack.status, ACK_STATUS_OK);
        assert!(ack.is_ok() && !ack.is_busy());
        ack.require(0x18).unwrap();
    }

    #[test]
    fn control_ack_carries_the_apply_state_bytes() {
        // "Sent: 04 02 ... Response: 04 02 00 01 07 02 ... (byte[4..5] =
        // current mode/state)" — ai-docs/hid-protocol.md:138-139.
        let raw = [0x04, 0x02, 0x00, 0x01, 0x07, 0x02];
        let ack = ControlAck::parse(&raw).unwrap();
        assert!(ack.is_ok());
        assert_eq!(&raw[4..6], &[0x07, 0x02]);
    }

    #[test]
    fn rejected_and_busy_statuses_are_distinguished() {
        let ack = ControlAck::parse(&reply(0x23, 0xFF)).unwrap();
        assert!(ack.is_busy());
        assert_eq!(
            ack.require(0x23),
            Err(Error::Rejected {
                command: 0x23,
                status: 0xFF
            })
        );
        let wrong = ControlAck::parse(&reply(0x13, 0x01)).unwrap();
        assert!(wrong.require(0x23).is_err());
    }

    #[test]
    fn busy_detection_covers_empty_and_ff_start_replies() {
        assert!(ControlAck::looks_busy(&[0u8; 64]));
        let mut ff = [0u8; 64];
        ff[0] = 0x04;
        ff[1] = 0x18;
        ff[3] = 0xFF;
        assert!(ControlAck::looks_busy(&ff));
        assert!(!ControlAck::looks_busy(&reply(0x18, 0x01)));
    }

    #[test]
    fn short_reply_is_a_short_buffer_error() {
        assert_eq!(
            ControlAck::parse(&[0x04, 0x18, 0x00]),
            Err(Error::ShortBuffer { needed: 4, got: 3 })
        );
    }

    #[test]
    fn page_ack_matches_the_captured_bytes() {
        // ai-docs/lcd-upload-investigation.md:315 — "ACK (64 bytes):
        // 015a0200...".
        let mut raw = [0u8; 64];
        raw[..4].copy_from_slice(&PageAck::MAGIC);
        let ack = PageAck::parse(&raw).unwrap();
        assert!(ack.is_ok());
        assert_eq!(ack.magic, 0x5A);
        assert_eq!(ack.opcode, 0x02);
    }

    #[test]
    fn page_ack_rejects_a_wrong_opcode() {
        let raw = [0x01, 0x5A, 0x03, 0x00];
        assert!(matches!(PageAck::parse(&raw), Err(Error::BadAck(_))));
        assert!(matches!(PageAck::parse(&[0x00]), Err(Error::ShortBuffer { .. })));
    }

    #[test]
    fn web_response_parses_header_and_payload() {
        let mut raw = [0u8; 64];
        raw[0] = 0x55;
        raw[1] = 16;
        raw[2] = 1;
        raw[3] = 0x02;
        raw[4] = 0x00;
        raw[8] = 0xAA;
        let r = WebResponse::parse(&raw).unwrap();
        assert_eq!(r.command, 16);
        assert_eq!(r.len_or_type, 1);
        assert_eq!(r.address, 2);
        assert_eq!(r.data(), &[0xAA]);
        assert!(r.is_command(16));
    }

    #[test]
    fn web_response_rejects_outgoing_magic_and_short_buffers() {
        let mut raw = [0u8; 64];
        raw[0] = 0xAA;
        assert!(matches!(WebResponse::parse(&raw), Err(Error::BadAck(_))));
        assert!(matches!(
            WebResponse::parse(&[0x55, 1]),
            Err(Error::ShortBuffer { needed: 8, got: 2 })
        ));
    }

    #[test]
    fn tft_chunk_ack_is_command_65() {
        let mut raw = [0u8; 64];
        raw[0] = 0x55;
        raw[1] = TFT_CHUNK_ACK_CMD;
        let r = WebResponse::parse(&raw).unwrap();
        assert!(r.is_command(TFT_CHUNK_ACK_CMD));
        assert_eq!(TFT_CHUNK_ACK_CMD, 65);
    }
}
