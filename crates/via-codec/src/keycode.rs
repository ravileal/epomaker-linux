//! Keycodes as they appear in the dynamic keymap buffer.
//!
//! The buffer stores little-endian `u16` values but the wire carries them
//! big-endian inside a report; both conversions happen here so no caller has to
//! remember which way round it is.
//!
//! Only the two structural keycodes are named: the full QMK keycode space is
//! thousands of entries and belongs to a keycode table, not to a protocol
//! codec. Everything else is a plain number the caller passes through.

use serde::{Deserialize, Serialize};

/// One 16-bit keycode slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Keycode(pub u16);

impl Keycode {
    /// `KC_NO` — the key does nothing.
    pub const NO: Keycode = Keycode(0x0000);
    /// `KC_TRNS` — fall through to the next lower layer.
    pub const TRANSPARENT: Keycode = Keycode(0x0001);

    /// Wrap a raw value.
    pub const fn new(raw: u16) -> Self {
        Self(raw)
    }

    /// Raw value.
    pub const fn raw(self) -> u16 {
        self.0
    }

    /// `KC_NO`.
    pub const fn is_no(self) -> bool {
        self.0 == Self::NO.0
    }

    /// `KC_TRNS`.
    pub const fn is_transparent(self) -> bool {
        self.0 == Self::TRANSPARENT.0
    }

    /// Neither `KC_NO` nor `KC_TRNS`, i.e. a slot that does something.
    pub const fn is_bound(self) -> bool {
        !self.is_no() && !self.is_transparent()
    }

    /// Read from a dynamic-keymap buffer: two bytes, little-endian.
    pub fn from_buffer(bytes: [u8; 2]) -> Self {
        Self(u16::from_le_bytes(bytes))
    }

    /// Write into a dynamic-keymap buffer: two bytes, little-endian.
    pub fn to_buffer(self) -> [u8; 2] {
        self.0.to_le_bytes()
    }
}

impl From<u16> for Keycode {
    fn from(raw: u16) -> Self {
        Self(raw)
    }
}

impl From<Keycode> for u16 {
    fn from(keycode: Keycode) -> u16 {
        keycode.0
    }
}

impl std::fmt::Display for Keycode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_no() {
            write!(f, "KC_NO")
        } else if self.is_transparent() {
            write!(f, "KC_TRNS")
        } else {
            write!(f, "{:#06x}", self.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structural_keycodes_are_recognised() {
        assert!(Keycode(0x0000).is_no());
        assert!(Keycode(0x0001).is_transparent());
        assert!(!Keycode(0x0004).is_no());
        assert!(!Keycode(0x0004).is_transparent());
        assert!(Keycode(0x0004).is_bound());
        assert!(!Keycode::TRANSPARENT.is_bound());
    }

    #[test]
    fn buffer_bytes_are_little_endian() {
        // KC_A is 0x04, so the buffer holds 04 00.
        assert_eq!(Keycode(0x0004).to_buffer(), [0x04, 0x00]);
        assert_eq!(Keycode::from_buffer([0x04, 0x00]), Keycode(0x0004));
        // Media keys live above 0xFF and exercise the high byte.
        assert_eq!(Keycode(0x00E9).to_buffer(), [0xE9, 0x00]);
        assert_eq!(Keycode::from_buffer([0xE9, 0x00]).raw(), 0x00E9);
        // Round-trip over the whole range.
        for raw in [0x0000u16, 0x0001, 0x00FF, 0x0100, 0x7FFF, 0xFFFF] {
            assert_eq!(Keycode::from_buffer(Keycode(raw).to_buffer()), Keycode(raw));
        }
    }

    #[test]
    fn display_names_structural_slots() {
        assert_eq!(Keycode::NO.to_string(), "KC_NO");
        assert_eq!(Keycode::TRANSPARENT.to_string(), "KC_TRNS");
        assert_eq!(Keycode(0x0004).to_string(), "0x0004");
    }
}
