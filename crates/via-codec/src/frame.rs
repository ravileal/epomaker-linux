//! The 32-byte report: construction, field access, and translation to the
//! 33-byte buffer that hidapi wants.
//!
//! ## Framing
//!
//! VIA raw HID is a single IN/OUT report pair on usage page `0xFF60`,
//! usage `0x61`, report ID **0**, 32 bytes total **including** the command
//! byte:
//!
//! ```text
//! byte  0      command ID
//! byte  1..    command-specific payload, zero padded
//! bytes 1..31  31 bytes usable for payload
//! bytes 1..28  28 bytes usable by the "buffer" commands (12, 13, 14, 15, 0E, 0F)
//! ```
//!
//! hidapi (and Linux `HIDIOCSFEATURE`) prepends the report ID to the buffer it
//! is handed, so the wire buffer is 33 bytes with a leading `0x00`. That
//! translation lives here and nowhere else.

use std::fmt;

use crate::command::CommandId;
use crate::error::Error;

/// Report ID on the VIA raw collection.
pub const REPORT_ID: u8 = 0;
/// Payload bytes per report, command byte included.
pub const REPORT_LEN: usize = 32;
/// Length of the buffer handed to hidapi: report ID prefix + payload.
pub const WIRE_LEN: usize = REPORT_LEN + 1;
/// Bytes available after the command byte.
pub const MAX_PAYLOAD: usize = REPORT_LEN - 1;
/// Largest data window any VIA command uses (the chunked buffer commands).
///
/// 32 total − 1 command − 2 offset − 1 size = 28.
pub const MAX_DATA: usize = 28;
/// Data window of `CUSTOM_SET` / `CUSTOM_GET`: 32 − command − channel − value id.
pub const MAX_CUSTOM_DATA: usize = 29;
/// Usage page of the QMK/VIA raw collection (`0xFF60`).
pub const RAW_USAGE_PAGE: u16 = 0xFF60;
/// Usage of the QMK/VIA raw collection (`0x61`).
pub const RAW_USAGE: u16 = 0x61;
/// USB vendor ID the ten QMK/VIA EPOMAKER models enumerate with.
pub const EPOMAKER_VID: u16 = 0x342d;

/// One 32-byte VIA report, report ID excluded.
///
/// The type is a plain copyable array wrapper: encoding never allocates and a
/// reply can be inspected byte-by-byte without a decoder if a firmware quirk
/// shows up.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Report([u8; REPORT_LEN]);

impl Report {
    /// All-zero report.
    pub const fn empty() -> Self {
        Self([0u8; REPORT_LEN])
    }

    /// Report whose first byte is `cmd` and whose payload is zero.
    pub fn for_command(cmd: CommandId) -> Self {
        let mut report = Self::empty();
        report.0[0] = cmd.as_u8();
        report
    }

    /// Borrow the 32 raw bytes.
    pub const fn as_array(&self) -> &[u8; REPORT_LEN] {
        &self.0
    }

    /// Mutably borrow the 32 raw bytes (for a simulator or a test fixture).
    pub fn as_mut_array(&mut self) -> &mut [u8; REPORT_LEN] {
        &mut self.0
    }

    /// Command byte, without validating it.
    pub const fn command_byte(&self) -> u8 {
        self.0[0]
    }

    /// Command byte, validated.
    pub fn command(&self) -> Result<CommandId, Error> {
        CommandId::try_from(self.0[0])
    }

    /// Bytes after the command byte, all 31 of them, padding included.
    pub const fn payload(&self) -> &[u8] {
        let (_, tail) = self.0.split_at(1);
        tail
    }

    /// First `len` bytes after the command byte, clamped to 31.
    pub fn data_window(&self, len: usize) -> &[u8] {
        let len = len.min(MAX_PAYLOAD);
        &self.0[1..1 + len]
    }

    /// Byte at an absolute index, `0` when past the end.
    pub fn byte(&self, index: usize) -> u8 {
        self.0.get(index).copied().unwrap_or(0)
    }

    /// Big-endian `u16` at an absolute index.
    pub fn u16_be(&self, index: usize) -> u16 {
        u16::from_be_bytes([self.byte(index), self.byte(index + 1)])
    }

    /// Big-endian `u32` at an absolute index.
    pub fn u32_be(&self, index: usize) -> u32 {
        u32::from_be_bytes([
            self.byte(index),
            self.byte(index + 1),
            self.byte(index + 2),
            self.byte(index + 3),
        ])
    }

    /// Write the payload starting at byte 1 and zero the remainder.
    ///
    /// Returns [`Error::PayloadTooLong`] past 31 bytes rather than truncating:
    /// silently losing bytes is how a keymap write corrupts a row.
    pub fn set_payload(&mut self, data: &[u8]) -> Result<(), Error> {
        if data.len() > MAX_PAYLOAD {
            return Err(Error::PayloadTooLong {
                len: data.len(),
                max: MAX_PAYLOAD,
            });
        }
        let end = 1 + data.len();
        self.0[1..end].copy_from_slice(data);
        self.0[end..].fill(0);
        Ok(())
    }

    /// Write `data` at an absolute byte index.
    pub fn write_at(&mut self, index: usize, data: &[u8]) -> Result<(), Error> {
        let end = index + data.len();
        if index > REPORT_LEN || end > REPORT_LEN {
            return Err(Error::OutOfRange { index, end });
        }
        self.0[index..end].copy_from_slice(data);
        Ok(())
    }

    /// Set one absolute byte.
    pub fn set_byte(&mut self, index: usize, value: u8) {
        self.0[index] = value;
    }

    /// Write a big-endian `u16` at an absolute index.
    pub fn set_u16_be(&mut self, index: usize, value: u16) {
        self.0[index..index + 2].copy_from_slice(&value.to_be_bytes());
    }

    /// Write a big-endian `u32` at an absolute index.
    pub fn put_u32_be(&mut self, index: usize, value: u32) {
        self.0[index..index + 4].copy_from_slice(&value.to_be_bytes());
    }

    /// Buffer for `send_feature_report` / `HIDIOCSFEATURE`: report ID then payload.
    pub fn to_wire(&self) -> [u8; WIRE_LEN] {
        let mut wire = [0u8; WIRE_LEN];
        wire[0] = REPORT_ID;
        wire[1..].copy_from_slice(&self.0);
        wire
    }

    /// Parse a buffer as read from the device.
    ///
    /// Accepts the 32-byte payload (`hidapi` drops the report ID when it
    /// returns the count) and the 33-byte form with a leading ID. Any other
    /// length, or a non-zero ID, is rejected: a wrong interface would otherwise
    /// be decoded as garbage keycodes.
    pub fn from_wire(buf: &[u8]) -> Result<Self, Error> {
        match buf.len() {
            REPORT_LEN => {
                let mut bytes = [0u8; REPORT_LEN];
                bytes.copy_from_slice(buf);
                Ok(Self(bytes))
            }
            WIRE_LEN => {
                if buf[0] != REPORT_ID {
                    return Err(Error::WrongReportId(buf[0]));
                }
                let mut bytes = [0u8; REPORT_LEN];
                bytes.copy_from_slice(&buf[1..]);
                Ok(Self(bytes))
            }
            other => Err(Error::WrongLength(other)),
        }
    }

    /// Firmware's "I do not know this" marker.
    pub const fn is_unhandled(&self) -> bool {
        self.0[0] == crate::command::UNHANDLED_ID
    }

    /// Hex dump, space separated, for logs.
    pub fn hex(&self) -> String {
        use fmt::Write as _;
        let mut out = String::with_capacity(REPORT_LEN * 3);
        for (i, byte) in self.0.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            let _ = write!(out, "{byte:02x}");
        }
        out
    }
}

impl fmt::Debug for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Report<{}>", self.hex())
    }
}

impl From<[u8; REPORT_LEN]> for Report {
    fn from(bytes: [u8; REPORT_LEN]) -> Self {
        Self(bytes)
    }
}

impl From<Report> for [u8; REPORT_LEN] {
    fn from(report: Report) -> Self {
        report.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_report_is_all_zero() {
        assert_eq!(Report::empty().as_array(), &[0u8; 32]);
        assert!(!Report::empty().is_unhandled());
    }

    #[test]
    fn command_sets_first_byte_only() {
        let report = Report::for_command(CommandId::GetProtocolVersion);
        assert_eq!(report.command_byte(), 0x01);
        assert!(report.as_array()[1..].iter().all(|b| *b == 0));
        assert_eq!(report.command().unwrap(), CommandId::GetProtocolVersion);
    }

    #[test]
    fn wire_buffer_has_report_id_prefix() {
        let mut report = Report::for_command(CommandId::GetLayerCount);
        report.set_byte(1, 0xAA);
        let wire = report.to_wire();
        assert_eq!(wire.len(), 33);
        assert_eq!(wire[0], REPORT_ID);
        assert_eq!(&wire[1..], report.as_array());
    }

    #[test]
    fn from_wire_accepts_both_lengths() {
        let mut report = Report::for_command(CommandId::GetKeycode);
        report.set_byte(1, 0x07);
        let wire = report.to_wire();

        assert_eq!(Report::from_wire(&wire).unwrap(), report);
        assert_eq!(Report::from_wire(&wire[1..]).unwrap(), report);
    }

    #[test]
    fn from_wire_rejects_bad_length_and_id() {
        assert_eq!(Report::from_wire(&[0u8; 31]), Err(Error::WrongLength(31)));
        assert_eq!(Report::from_wire(&[0u8; 34]), Err(Error::WrongLength(34)));
        let mut wire = [0u8; 33];
        wire[0] = 3;
        assert_eq!(Report::from_wire(&wire), Err(Error::WrongReportId(3)));
        assert_eq!(Report::from_wire(&[]), Err(Error::WrongLength(0)));
    }

    #[test]
    fn payload_is_padded_with_zeros() {
        let mut report = Report::for_command(CommandId::CustomGet);
        report.set_payload(&[0x00, 0x01, 0x02]).unwrap();
        assert_eq!(&report.payload()[..3], &[0x00, 0x01, 0x02]);
        assert!(report.payload()[3..].iter().all(|b| *b == 0));

        // Re-writing a shorter payload must clear the old tail.
        report.set_payload(&[0xFF]).unwrap();
        assert_eq!(report.payload()[0], 0xFF);
        assert!(report.payload()[1..].iter().all(|b| *b == 0));
    }

    #[test]
    fn payload_limit_is_31_bytes() {
        let mut report = Report::empty();
        report.set_payload(&[0x11; 31]).unwrap();
        assert_eq!(report.payload()[30], 0x11);
        assert_eq!(
            report.set_payload(&[0u8; 32]),
            Err(Error::PayloadTooLong { len: 32, max: 31 })
        );
    }

    #[test]
    fn write_at_bounds_are_checked() {
        let mut report = Report::empty();
        report.write_at(30, &[1, 2]).unwrap();
        assert_eq!(report.byte(31), 2);
        assert_eq!(
            report.write_at(31, &[1, 2]),
            Err(Error::OutOfRange { index: 31, end: 33 })
        );
    }

    #[test]
    fn integer_helpers_are_big_endian() {
        let mut report = Report::empty();
        report.set_u16_be(1, 0x1234);
        report.put_u32_be(3, 0xDEAD_BEEF);
        assert_eq!(report.byte(1), 0x12);
        assert_eq!(report.byte(2), 0x34);
        assert_eq!(report.u16_be(1), 0x1234);
        assert_eq!(report.u32_be(3), 0xDEAD_BEEF);
        // Past the end reads as zero instead of panicking.
        assert_eq!(report.byte(99), 0);
        assert_eq!(report.u16_be(31), 0);
    }

    #[test]
    fn hex_debug_is_readable() {
        let mut report = Report::empty();
        report.set_byte(0, 0x01);
        report.set_byte(1, 0x0C);
        assert!(report.hex().starts_with("01 0c 00"));
        assert_eq!(report.hex().split(' ').count(), 32);
        assert!(format!("{report:?}").contains("01 0c"));
    }

    #[test]
    fn unhandled_is_detected() {
        let mut report = Report::for_command(CommandId::GetLayerCount);
        assert!(!report.is_unhandled());
        report.set_byte(0, 0xFF);
        assert!(report.is_unhandled());
        assert_eq!(report.command(), Err(Error::UnknownCommand(0xFF)));
    }
}
