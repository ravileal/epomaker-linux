//! Report framing: the 64-byte feature report and the two checksum positions.

use crate::error::Error;

/// Feature report payload size on the wire, report ID excluded.
pub const REPORT_LEN: usize = 64;
/// App-mode command frames are 9 bytes before being padded into the report.
pub const COMMAND_LEN: usize = 9;

/// One 64-byte feature report payload (report ID 0 excluded).
pub type Report = [u8; REPORT_LEN];

/// Where the checksum lives in the frame.
///
/// `Bit7` covers bytes 0..=6 and is used by every app-mode command except the
/// two lighting ones; `Bit8` covers bytes 0..=7 and is used by
/// `SET_LEDPARAM`/`SET_SLEDPARAM`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChecksumSlot {
    Byte7,
    Byte8,
}

impl ChecksumSlot {
    pub fn index(self) -> usize {
        match self {
            ChecksumSlot::Byte7 => 7,
            ChecksumSlot::Byte8 => 8,
        }
    }
}

/// `0xFF - (sum of bytes 0..=6)`.
pub fn checksum_bit7(frame: &[u8]) -> u8 {
    let sum = frame.iter().take(7).fold(0u8, |a, b| a.wrapping_add(*b));
    0xFFu8.wrapping_sub(sum)
}

/// `0xFF - (sum of bytes 0..=7)`, the `SET_LEDPARAM` / `SET_SLEDPARAM` checksum.
pub fn checksum_bit8(frame: &[u8]) -> u8 {
    let sum = frame.iter().take(8).fold(0u8, |a, b| a.wrapping_add(*b));
    0xFFu8.wrapping_sub(sum)
}

/// Store the checksum of `frame` at its own position.
pub fn seal(mut frame: Report, slot: ChecksumSlot) -> Report {
    let value = match slot {
        ChecksumSlot::Byte7 => checksum_bit7(&frame),
        ChecksumSlot::Byte8 => checksum_bit8(&frame),
    };
    frame[slot.index()] = value;
    frame
}

/// Check the checksum already carried by `frame`.
pub fn verify(frame: &[u8], slot: ChecksumSlot) -> Result<(), Error> {
    if frame.len() < REPORT_LEN {
        return Err(Error::ReportLength(frame.len()));
    }
    let expected = match slot {
        ChecksumSlot::Byte7 => checksum_bit7(frame),
        ChecksumSlot::Byte8 => checksum_bit8(frame),
    };
    let found = frame[slot.index()];
    if found != expected {
        return Err(Error::Checksum { found, expected });
    }
    Ok(())
}

/// Start a report with `opcode` in byte 0 and `fields` from byte 1. Bytes 9..63
/// stay zero until a payload is written.
pub fn frame_with(opcode: u8, fields: &[u8]) -> Report {
    let mut frame = [0u8; REPORT_LEN];
    frame[0] = opcode;
    let n = fields.len().min(REPORT_LEN - 1);
    frame[1..1 + n].copy_from_slice(&fields[..n]);
    frame
}

/// Copy `payload` into a report at `offset`, refusing to overflow the report.
pub fn place_payload(frame: &mut Report, offset: usize, payload: &[u8]) -> Result<(), Error> {
    if offset + payload.len() > REPORT_LEN {
        return Err(Error::Payload(payload.len()));
    }
    frame[offset..offset + payload.len()].copy_from_slice(payload);
    Ok(())
}

/// Convenience for decoders: assert the report length and the echoed opcode.
pub fn expect(report: &[u8], opcode: u8) -> Result<(), Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    if report[0] != opcode {
        return Err(Error::Opcode {
            got: report[0],
            expected: opcode,
        });
    }
    Ok(())
}

/// Convenience for decoders: assert the report length and one of two opcodes.
pub fn expect_either(report: &[u8], a: u8, b: u8) -> Result<(), Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    if report[0] != a && report[0] != b {
        return Err(Error::Opcode {
            got: report[0],
            expected: a,
        });
    }
    Ok(())
}
