//! Report framing for both command sets.
//!
//! Two framings share the 64-byte report length and nothing else:
//!
//! * [`WebFrame`] — `0xAA` magic, command at byte 1, payload length at byte 2,
//!   little-endian address at bytes 3–4, last-packet flag at byte 6, then up to
//!   56 payload bytes. (`docs/PROTOCOL.md:62-76`, `protocol.rs:73-90`.)
//! * [`ControlFrame`] — `04 <command> <subcommand>`, little-endian u16 value at
//!   bytes 8–9, zero padding. (`docs/MACOS-800A.md:55-58`, `legacy.rs:50-57`.)

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// One HID report, payload only. The report ID lives in `wValue` for family B
/// and is `0` for family A; it is never part of these arrays.
///
/// `ai-docs/hid-protocol.md:157-170` — "Send 64 bytes directly via USB control
/// transfer. The report ID is part of the `wValue` field, not the data buffer."
pub const PACKET_LEN: usize = 64;

/// Family-A frame header length: magic, command, length, address lo/hi, two
/// option bytes, last-packet flag.
///
/// `protocol.rs:22` — `PAYLOAD_PER_PACKET = PACKET_LEN - HEADER_LEN`.
pub const HEADER_LEN: usize = 8;

/// Bytes of payload one family-A frame carries: 64 − 8 = 56.
///
/// `docs/HANDOFF.md:171` — "Per packet: 8-byte header + 56-byte payload chunk.
/// Number of chunks = `ceil(content_size / 56)`."
pub const PAYLOAD_PER_PACKET: usize = PACKET_LEN - HEADER_LEN;

/// Outgoing family-A magic byte.
///
/// `docs/PROTOCOL.md:60` — "Outgoing magic: byte 0 = `0xAA`. Incoming response
/// magic: byte 0 = `0x55`."
pub const MAGIC_OUTGOING: u8 = 0xAA;

/// Incoming family-A response magic byte.
pub const MAGIC_INCOMING: u8 = 0x55;

/// Report ID the family-A web driver passes to `sendReport`.
///
/// `protocol.rs:26` — `REPORT_ID: ReportId = 0`.
pub const REPORT_ID: u8 = 0;

/// Family-B control packets all start with the literal byte `0x04`, which is
/// data and not a report ID.
///
/// `docs/MACOS-800A.md:55` — "Every feature buffer is report ID 0 followed by
/// 64 payload bytes. Control payloads begin `04 command subcommand`".
pub const CONTROL_PREFIX: u8 = 0x04;

/// Two-byte validation trailer, in the byte order it appears on the wire.
///
/// The order is **not** constant across documents or across boards, so it is a
/// value here and not a hard-coded pair. `docs/PROTOCOL.md:136-137` (web
/// lighting) says `0xAA, 0x55` and calls it "high-byte FIRST, inverted vs
/// gohv"; `docs/MACOS-800A.md:63-64` (feature lighting) says `55 AA` at 14–15;
/// `pkg/aula/perkey.go:224-225` writes `55 AA` at 574–575 while
/// `legacy_rgb.rs:88` writes `AA 55` at the same offsets. See
/// [`BankFlavour`](crate::perkey::BankFlavour) for the per-board choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Trailer {
    /// Bytes `AA 55`.
    Aa55,
    /// Bytes `55 AA`.
    A55Aa,
}

impl Trailer {
    /// The two bytes, in wire order.
    pub const fn bytes(self) -> [u8; 2] {
        match self {
            Trailer::Aa55 => [0xAA, 0x55],
            Trailer::A55Aa => [0x55, 0xAA],
        }
    }

    /// Trailer the family-A web driver writes in the lighting payload at
    /// bytes 14–15 (`docs/PROTOCOL.md:136-137`).
    pub const fn web_lighting() -> Self {
        Trailer::Aa55
    }

    /// Trailer family B writes in the lighting data packet at bytes 14–15
    /// (`docs/MACOS-800A.md:63-64`, `legacy.rs:84`).
    pub const fn feature_lighting() -> Self {
        Trailer::A55Aa
    }

    /// Write this trailer at `offset`, bounds-checked.
    pub fn write_at(self, buf: &mut [u8], offset: usize) -> Result<()> {
        let bytes = self.bytes();
        let end = offset + 2;
        if buf.len() < end {
            return Err(Error::ShortBuffer {
                needed: end,
                got: buf.len(),
            });
        }
        buf[offset..end].copy_from_slice(&bytes);
        Ok(())
    }
}

/// A 64-byte family-A frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebFrame(pub [u8; PACKET_LEN]);

impl WebFrame {
    /// Build a frame the way the official driver's `P()` does.
    ///
    /// * `cmd` — command byte (see `docs/PROTOCOL.md:91-115`).
    /// * `len_or_type` — payload byte count for SET operations, echoed back by
    ///   the device for reads.
    /// * `addr` — 16-bit little-endian address at bytes 3–4.
    /// * `payload` — truncated to [`PAYLOAD_PER_PACKET`]; longer input is an
    ///   error so a caller cannot silently lose bytes.
    /// * `last_packet` — byte 6 = 1 on the final chunk, which commits a
    ///   multi-chunk write.
    pub fn new(
        cmd: u8,
        len_or_type: u8,
        addr: u16,
        payload: &[u8],
        last_packet: bool,
    ) -> Result<Self> {
        if payload.len() > PAYLOAD_PER_PACKET {
            return Err(Error::FrameTooLong {
                len: payload.len(),
                max: PAYLOAD_PER_PACKET,
            });
        }
        let mut pkt = [0u8; PACKET_LEN];
        pkt[0] = MAGIC_OUTGOING;
        pkt[1] = cmd;
        pkt[2] = len_or_type;
        pkt[3] = (addr & 0xFF) as u8;
        pkt[4] = ((addr >> 8) & 0xFF) as u8;
        pkt[6] = u8::from(last_packet);
        pkt[HEADER_LEN..HEADER_LEN + payload.len()].copy_from_slice(payload);
        Ok(Self(pkt))
    }

    /// The raw 64 bytes to hand to the transport.
    pub const fn as_bytes(&self) -> &[u8; PACKET_LEN] {
        &self.0
    }

    /// Payload region, bytes 8..64.
    pub fn payload(&self) -> &[u8] {
        &self.0[HEADER_LEN..]
    }
}

/// A 64-byte family-B control packet (`04 <cmd> <sub>`, value at 8–9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlFrame(pub [u8; PACKET_LEN]);

impl ControlFrame {
    /// Build a control packet.
    ///
    /// `legacy.rs:50-57`:
    /// ```text
    /// packet[0] = 4; packet[1] = command; packet[2] = subcommand;
    /// packet[8..10] = value.to_le_bytes();
    /// ```
    pub const fn new(command: u8, subcommand: u8, value: u16) -> Self {
        let mut pkt = [0u8; PACKET_LEN];
        pkt[0] = CONTROL_PREFIX;
        pkt[1] = command;
        pkt[2] = subcommand;
        let le = value.to_le_bytes();
        pkt[8] = le[0];
        pkt[9] = le[1];
        Self(pkt)
    }

    /// An all-zero packet, for callers that fill bytes by hand.
    pub const fn zeroed() -> Self {
        Self([0u8; PACKET_LEN])
    }

    /// Set one byte, bounds-checked at compile time by array indexing.
    pub fn set(&mut self, offset: usize, value: u8) -> Result<()> {
        if offset >= PACKET_LEN {
            return Err(Error::ShortBuffer {
                needed: offset + 1,
                got: PACKET_LEN,
            });
        }
        self.0[offset] = value;
        Ok(())
    }

    /// Copy a slice in at `offset`, refusing to overflow the report.
    pub fn copy_in(&mut self, offset: usize, bytes: &[u8]) -> Result<()> {
        let end = offset + bytes.len();
        if end > PACKET_LEN {
            return Err(Error::FrameTooLong {
                len: end,
                max: PACKET_LEN,
            });
        }
        self.0[offset..end].copy_from_slice(bytes);
        Ok(())
    }

    /// The raw 64 bytes.
    pub const fn as_bytes(&self) -> &[u8; PACKET_LEN] {
        &self.0
    }

    /// Consume into the raw array.
    pub const fn into_bytes(self) -> [u8; PACKET_LEN] {
        self.0
    }
}

/// Number of chunks a multi-chunk transfer needs.
///
/// `docs/HANDOFF.md:172` — `ceil(content_size / 56)`. Zero-length input still
/// needs one frame so the firmware gets a command with an empty payload.
pub const fn chunk_count(content_size: usize, chunk: usize) -> usize {
    if content_size == 0 {
        1
    } else {
        content_size.div_ceil(chunk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_frame_matches_the_documented_header_layout() {
        let f = WebFrame::new(34, 56, 0x1234, &[7u8; 56], true).unwrap();
        let b = f.as_bytes();
        assert_eq!(b[0], 0xAA);
        assert_eq!(b[1], 34);
        assert_eq!(b[2], 56);
        assert_eq!((b[3], b[4]), (0x34, 0x12), "address is little-endian");
        assert_eq!(b[5], 0);
        assert_eq!(b[6], 1, "last-packet flag");
        assert_eq!(b[7], 0);
        assert_eq!(&b[8..10], &[7, 7]);
        assert_eq!(b[63], 7);
    }

    #[test]
    fn web_frame_rejects_an_overlong_payload() {
        assert_eq!(
            WebFrame::new(1, 57, 0, &[0u8; 57], false),
            Err(Error::FrameTooLong { len: 57, max: 56 })
        );
    }

    #[test]
    fn control_frame_puts_the_value_little_endian_at_8() {
        let f = ControlFrame::new(0x18, 0, 1);
        let b = f.as_bytes();
        assert_eq!(&b[..3], &[0x04, 0x18, 0x00]);
        assert_eq!(&b[8..10], &[1, 0]);
        assert_eq!(&b[10..], &[0u8; 54][..]);
    }

    #[test]
    fn control_frame_value_high_byte_round_trips() {
        let f = ControlFrame::new(0x72, 1, 0x0102);
        assert_eq!(&f.as_bytes()[8..10], &[0x02, 0x01]);
    }

    #[test]
    fn control_frame_copy_refuses_overflow() {
        let mut f = ControlFrame::zeroed();
        assert!(f.copy_in(62, &[0xAA, 0x55]).is_ok());
        assert!(matches!(
            f.copy_in(63, &[1, 2]),
            Err(Error::FrameTooLong { .. })
        ));
        assert!(matches!(f.set(64, 1), Err(Error::ShortBuffer { .. })));
    }

    #[test]
    fn trailer_orders_are_distinct_and_documented() {
        assert_eq!(Trailer::Aa55.bytes(), [0xAA, 0x55]);
        assert_eq!(Trailer::A55Aa.bytes(), [0x55, 0xAA]);
        assert_eq!(Trailer::web_lighting(), Trailer::Aa55);
        assert_eq!(Trailer::feature_lighting(), Trailer::A55Aa);
    }

    #[test]
    fn trailer_write_at_is_bounds_checked() {
        let mut buf = [0u8; 16];
        Trailer::Aa55.write_at(&mut buf, 14).unwrap();
        assert_eq!(&buf[14..], &[0xAA, 0x55]);
        assert!(matches!(
            Trailer::Aa55.write_at(&mut buf, 15),
            Err(Error::ShortBuffer { needed: 17, got: 16 })
        ));
    }

    #[test]
    fn chunk_count_covers_the_documented_sizes() {
        assert_eq!(PAYLOAD_PER_PACKET, 56);
        assert_eq!(chunk_count(0, 56), 1);
        assert_eq!(chunk_count(56, 56), 1);
        assert_eq!(chunk_count(57, 56), 2);
        assert_eq!(chunk_count(384, 56), 7);
        assert_eq!(chunk_count(512, 56), 10);
        assert_eq!(chunk_count(576, 56), 11);
        assert_eq!(chunk_count(4097, 4096), 2);
    }
}
