//! The `0x22` system-info panel: byte-exact packing of eight fields.
//!
//! Layout (64-byte feature report, command at byte 0, checksum at byte 7):
//!
//! | bytes | field | type |
//! |---|---|---|
//! | 0 | `0x22` (`SET_OLEDOPTION`) | u8 |
//! | 7 | `0xFF - (sum of bytes 0..=6)` | u8 |
//! | 8..10 | disk available | LE u16, GiB |
//! | 10..12 | disk total | LE u16, GiB |
//! | 12..14 | RAM used | LE u16, GiB |
//! | 14..16 | RAM total | LE u16, GiB |
//! | 16 | CPU usage | u8, percent |
//! | 17 | CPU temperature | u8, °C |
//! | 18..20 | network transmitted | LE u16, GiB |
//! | 20..22 | network received | LE u16, GiB |
//!
//! Evidence: `re/analysis/feature-audit/vendor-services.md` and
//! `crates/sonix-codec/src/screen.rs` (`SystemInfo`), which decode the same
//! frame from `re/analysis/js/c1ce4de03.js:315-327`. The layout is repeated
//! here rather than imported so this crate stays free of the keyboard codecs;
//! `tests/snapshot.rs` pins the exact 64 bytes.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Command byte for the system-info panel (`SET_OLEDOPTION`).
pub const CMD_SET_OLED_OPTION: u8 = 0x22;

/// Feature-report length used by the vendor protocol.
pub const PACKET_LEN: usize = 64;

/// Index of the `sum_complement` checksum byte.
pub const CHECKSUM_INDEX: usize = 7;

/// First and last+1 payload byte (the eight fields live in `8..22`).
pub const PAYLOAD_RANGE: core::ops::Range<usize> = 8..22;

/// `0xFF - sum(bytes)` in wrapping arithmetic.
pub fn checksum(bytes: &[u8]) -> u8 {
    let sum = bytes.iter().fold(0u8, |acc, b| acc.wrapping_add(*b));
    0xFFu8.wrapping_sub(sum)
}

/// Round a byte count to whole GiB, half up, saturating at `u16::MAX`.
///
/// The vendor divides by `1024^3` and calls `Math.round`
/// (`re/analysis/js/c1ce4de03.js:317-324`); this is the same rounding without
/// floating point, so a 0.5 GiB boundary never lands on the wrong side.
pub fn gib(bytes: u64) -> u16 {
    let rounded = (u128::from(bytes) + (1u128 << 29)) >> 30;
    rounded.min(u128::from(u16::MAX)) as u16
}

/// Percent as the panel stores it: rounded, clamped to `0..=100`.
pub fn percent(value: f32) -> u8 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().min(100.0) as u8
}

/// Celsius as the panel stores it: rounded, clamped to `0..=255`.
pub fn celsius(value: f32) -> u8 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().min(255.0) as u8
}

/// The eight panel fields, already reduced to the wire integer types.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Panel {
    /// Free disk space, GiB.
    pub disk_available_gb: u16,
    /// Total disk space, GiB.
    pub disk_total_gb: u16,
    /// Used memory, GiB.
    pub mem_used_gb: u16,
    /// Total memory, GiB.
    pub mem_total_gb: u16,
    /// CPU usage, percent.
    pub cpu_usage_percent: u8,
    /// CPU temperature, °C.
    pub cpu_temperature_c: u8,
    /// Network transmitted, GiB (cumulative since boot).
    pub net_up_gb: u16,
    /// Network received, GiB (cumulative since boot).
    pub net_down_gb: u16,
}

impl Panel {
    /// Encode the 64-byte `0x22` feature report.
    pub fn encode(&self) -> [u8; PACKET_LEN] {
        let mut packet = [0u8; PACKET_LEN];
        packet[0] = CMD_SET_OLED_OPTION;
        packet[8..10].copy_from_slice(&self.disk_available_gb.to_le_bytes());
        packet[10..12].copy_from_slice(&self.disk_total_gb.to_le_bytes());
        packet[12..14].copy_from_slice(&self.mem_used_gb.to_le_bytes());
        packet[14..16].copy_from_slice(&self.mem_total_gb.to_le_bytes());
        packet[16] = self.cpu_usage_percent;
        packet[17] = self.cpu_temperature_c;
        packet[18..20].copy_from_slice(&self.net_up_gb.to_le_bytes());
        packet[20..22].copy_from_slice(&self.net_down_gb.to_le_bytes());
        packet[CHECKSUM_INDEX] = checksum(&packet[..CHECKSUM_INDEX]);
        packet
    }

    /// Encode as a lowercase hex string, two characters per byte.
    pub fn encode_hex(&self) -> String {
        let packet = self.encode();
        let mut out = String::with_capacity(PACKET_LEN * 2);
        for byte in packet {
            use core::fmt::Write as _;
            let _ = write!(out, "{byte:02x}");
        }
        out
    }

    /// Decode a `0x22` packet, checking length, command and checksum.
    pub fn decode(report: &[u8]) -> Result<Self, FrameError> {
        if report.len() < PACKET_LEN {
            return Err(FrameError::Short {
                needed: PACKET_LEN,
                got: report.len(),
            });
        }
        if report[0] != CMD_SET_OLED_OPTION {
            return Err(FrameError::WrongCommand { found: report[0] });
        }
        let expected = checksum(&report[..CHECKSUM_INDEX]);
        if expected != report[CHECKSUM_INDEX] {
            return Err(FrameError::Checksum {
                expected,
                found: report[CHECKSUM_INDEX],
            });
        }
        Ok(Self {
            disk_available_gb: u16::from_le_bytes([report[8], report[9]]),
            disk_total_gb: u16::from_le_bytes([report[10], report[11]]),
            mem_used_gb: u16::from_le_bytes([report[12], report[13]]),
            mem_total_gb: u16::from_le_bytes([report[14], report[15]]),
            cpu_usage_percent: report[16],
            cpu_temperature_c: report[17],
            net_up_gb: u16::from_le_bytes([report[18], report[19]]),
            net_down_gb: u16::from_le_bytes([report[20], report[21]]),
        })
    }
}

/// Decode failures. Every variant means "these bytes are not a panel frame".
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FrameError {
    /// Fewer than 64 bytes were supplied.
    #[error("short buffer: need {needed} bytes, got {got}")]
    Short {
        /// Required length.
        needed: usize,
        /// Supplied length.
        got: usize,
    },
    /// Byte 0 is not `0x22`.
    #[error("expected command 0x22, found 0x{found:02X}")]
    WrongCommand {
        /// The command byte actually present.
        found: u8,
    },
    /// Byte 7 does not match the sum-complement of bytes 0..=6.
    #[error("checksum mismatch: expected 0x{expected:02X}, found 0x{found:02X}")]
    Checksum {
        /// Recomputed checksum.
        expected: u8,
        /// Byte found in the frame.
        found: u8,
    },
}
