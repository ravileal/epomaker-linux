//! The 64-byte rhythm report, byte for byte.
//!
//! Proven by disassembly of `iot_manager_rs.exe`
//! (`re/analysis/features-stream/REPORT.md`, §2): the vendor daemon builds a
//! 26-byte body (4 zero header bytes + 21 level bytes + one `0x00`
//! terminator) and wraps it in the RY transport header:
//!
//! ```text
//! offset  bytes                 meaning
//! 0       52 59                 ASCII "RY"
//! 2       0D 00                 command word 0x000D, little-endian
//! 4..8    00 00 00 00           header slot (idx, n, r, i — all zero here)
//! 8..29   21 level bytes        roundf(clamp(v,0,1)*6), each 0..=6
//! 29      00                    terminator of the 22-byte normalisation
//! 30..64  00 ...                zero padding to the 64-byte report
//! ```
//!
//! There is no start-of-frame sequence beyond `"RY"`, no per-frame counter,
//! and no checksum: one report per message.

/// Length of the HID output report.
pub const FRAME_LEN: usize = 64;
/// Number of LED level bytes carried by the report.
pub const LEVEL_COUNT: usize = 21;
/// Highest level value produced by the vendor quantiser.
pub const LEVEL_MAX: u8 = 6;
/// Command word stored at bytes 2..4 (little-endian).
pub const COMMAND: u16 = 0x000D;
/// Frame magic, ASCII `RY`.
pub const MAGIC: [u8; 2] = *b"RY";
/// Bytes before the first level: magic + command + four zero bytes.
pub const LEVEL_OFFSET: usize = 8;
/// Offset of the terminator byte the vendor writes after the 21 levels.
pub const TERMINATOR_OFFSET: usize = LEVEL_OFFSET + LEVEL_COUNT;

/// Quantise a normalised spectrum value to the vendor's 0..=6 LED level.
///
/// Reproduces `roundf(clamp(v, 0, 1) * 6.0)` (`0x1400789e8..0x140078a42`).
/// Rust's `f32::round` is half-away-from-zero, same as `roundf`.
#[inline]
pub fn quantise(value: f32) -> u8 {
    let scaled = (value.clamp(0.0, 1.0) * LEVEL_MAX as f32).round();
    // `as u8` saturates in Rust 1.45+, but the clamp above already bounds it.
    scaled as u8
}

/// Build the 64-byte report from 21 levels.
///
/// Levels above [`LEVEL_MAX`] are clamped, so a caller can never emit a byte
/// the device would read as something other than a brightness step.
pub fn build_frame(levels: &[u8; LEVEL_COUNT]) -> [u8; FRAME_LEN] {
    let mut out = [0u8; FRAME_LEN];
    out[0] = MAGIC[0];
    out[1] = MAGIC[1];
    out[2..4].copy_from_slice(&COMMAND.to_le_bytes());
    // bytes 4..8 stay zero: the vendor allocates them zeroed.
    for (i, &level) in levels.iter().enumerate() {
        out[LEVEL_OFFSET + i] = level.min(LEVEL_MAX);
    }
    // byte 29 (terminator) and bytes 30..64 are already zero.
    out
}

/// Build the report from 21 unquantised values, applying the vendor curve.
pub fn build_frame_from_values(values: &[f32; LEVEL_COUNT]) -> [u8; FRAME_LEN] {
    let mut levels = [0u8; LEVEL_COUNT];
    for (dst, &v) in levels.iter_mut().zip(values.iter()) {
        *dst = quantise(v);
    }
    build_frame(&levels)
}

/// A rhythm report as it goes on the wire.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Frame {
    bytes: [u8; FRAME_LEN],
}

impl Frame {
    /// Build a frame from 21 already-quantised levels (0..=6).
    ///
    /// This is the documented library entry point: `Frame::from_levels(&levels)`
    /// returns the exact 64 bytes to hand to the HID write.
    pub fn from_levels(levels: &[u8; LEVEL_COUNT]) -> [u8; FRAME_LEN] {
        build_frame(levels)
    }

    /// Same as [`Frame::from_levels`] but returns the typed frame.
    pub fn new(levels: &[u8; LEVEL_COUNT]) -> Self {
        Self {
            bytes: build_frame(levels),
        }
    }

    /// Build a frame from 21 raw spectrum values (0.0..=1.0), applying
    /// `roundf(clamp(v,0,1)*6)`.
    pub fn from_values(values: &[f32; LEVEL_COUNT]) -> [u8; FRAME_LEN] {
        build_frame_from_values(values)
    }

    /// Wrap raw bytes that came from a capture path.
    pub fn from_bytes(bytes: [u8; FRAME_LEN]) -> Self {
        Self { bytes }
    }

    /// The 64 bytes to write to the device.
    #[inline]
    pub fn as_bytes(&self) -> &[u8; FRAME_LEN] {
        &self.bytes
    }

    /// Consume the frame and return its bytes.
    #[inline]
    pub fn into_bytes(self) -> [u8; FRAME_LEN] {
        self.bytes
    }

    /// Read back the 21 level bytes (useful in tests and logs).
    pub fn levels(&self) -> [u8; LEVEL_COUNT] {
        let mut out = [0u8; LEVEL_COUNT];
        out.copy_from_slice(&self.bytes[LEVEL_OFFSET..TERMINATOR_OFFSET]);
        out
    }

    /// Command word carried by the frame (always `0x000D`).
    pub fn command(&self) -> u16 {
        u16::from_le_bytes([self.bytes[2], self.bytes[3]])
    }

    /// Hex dump, e.g. for logs.
    pub fn to_hex(&self) -> String {
        self.bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl core::fmt::Debug for Frame {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Frame({})", self.to_hex())
    }
}

impl AsRef<[u8]> for Frame {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_is_64_bytes_with_ry_header() {
        let levels = [0u8; LEVEL_COUNT];
        let bytes = build_frame(&levels);
        assert_eq!(bytes.len(), 64);
        assert_eq!(&bytes[0..4], &[0x52, 0x59, 0x0d, 0x00]);
        assert_eq!(&bytes[4..8], &[0, 0, 0, 0]);
        assert_eq!(bytes[29], 0x00);
        assert!(bytes[30..].iter().all(|&b| b == 0));
    }

    #[test]
    fn quantise_matches_roundf_semantics() {
        assert_eq!(quantise(-1.0), 0);
        assert_eq!(quantise(0.0), 0);
        assert_eq!(quantise(0.07), 0); // 0.42 -> 0
        assert_eq!(quantise(0.09), 1); // 0.54 -> 1
        assert_eq!(quantise(0.5), 3);
        assert_eq!(quantise(0.75), 5); // 4.5 -> 5 (half away from zero)
        assert_eq!(quantise(1.0), 6);
        assert_eq!(quantise(2.0), 6);
    }

    #[test]
    fn excess_levels_clamp_to_six() {
        let levels = [9u8; LEVEL_COUNT];
        let frame = Frame::new(&levels);
        assert!(frame.levels().iter().all(|&l| l == LEVEL_MAX));
    }
}
