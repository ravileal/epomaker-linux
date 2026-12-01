//! The two ROYUAN command families and their opcode tables.
//!
//! The families collide: yc500 `SET_KEYMATRIX` (0x09) is gen2 `SET_KBOPTION`,
//! yc500 `SET_KBOPTION` (0x06) is gen2 `SET_DEBOUNCE`, yc500 `SET_DEBOUNCE`
//! (0x11) is gen2 `SET_SLEEPTIME`. Nothing in this module takes a default:
//! every accessor goes through the [`Family`] value.

use serde::{Deserialize, Serialize};

/// Which command set a board speaks. Resolve it from the device record, never
/// from the USB product ID.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Family {
    /// ROYUAN "v1", the yc500/ycc500 lineage.
    Yc500,
    /// ROYUAN gen2 (Phantom, Breeze, Cybrix, ry5088 …).
    Gen2,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Yc500 => "yc500",
            Family::Gen2 => "gen2",
        }
    }

    /// `SET_KEYMATRIX`: 0x09 (yc500) / 0x0A (gen2).
    pub fn keymap_set(self) -> u8 {
        match self {
            Family::Yc500 => 0x09,
            Family::Gen2 => 0x0A,
        }
    }

    /// `GET_KEYMATRIX`: 0x89 (yc500) / 0x8A (gen2).
    pub fn keymap_get(self) -> u8 {
        match self {
            Family::Yc500 => 0x89,
            Family::Gen2 => 0x8A,
        }
    }

    /// `SET_FN`, the same 0x10 in both families with a different header shape.
    pub fn fn_set(self) -> u8 {
        0x10
    }

    /// `GET_FN`, 0x90 in both families.
    pub fn fn_get(self) -> u8 {
        0x90
    }

    /// `SET_MACRO`: 0x16 (yc500) / 0x0B (gen2).
    pub fn macro_set(self) -> u8 {
        match self {
            Family::Yc500 => 0x16,
            Family::Gen2 => 0x0B,
        }
    }

    /// `GET_MACRO`, 0x8B in both families.
    pub fn macro_get(self) -> u8 {
        0x8B
    }

    /// `SET_LEDPARAM`, 0x07 in both families.
    pub fn ledparam_set(self) -> u8 {
        0x07
    }

    /// `GET_LEDPARAM`, 0x87 in both families.
    pub fn ledparam_get(self) -> u8 {
        0x87
    }

    /// `SET_SLEDPARAM`, 0x08 in both families.
    pub fn sledparam_set(self) -> u8 {
        0x08
    }

    /// `GET_SLEDPARAM`, 0x88 in both families.
    pub fn sledparam_get(self) -> u8 {
        0x88
    }

    /// `SET_PROFILE`: 0x05 (yc500) / 0x04 (gen2).
    pub fn profile_set(self) -> u8 {
        match self {
            Family::Yc500 => 0x05,
            Family::Gen2 => 0x04,
        }
    }

    /// `GET_PROFILE`: 0x85 (yc500) / 0x84 (gen2).
    pub fn profile_get(self) -> u8 {
        match self {
            Family::Yc500 => 0x85,
            Family::Gen2 => 0x84,
        }
    }

    /// `SET_DEBOUNCE`: 0x11 (yc500, value at byte 2) / 0x06 (gen2, byte 1).
    pub fn debounce_set(self) -> u8 {
        match self {
            Family::Yc500 => 0x11,
            Family::Gen2 => 0x06,
        }
    }

    /// `GET_DEBOUNCE`: 0x91 (yc500) / 0x86 (gen2).
    pub fn debounce_get(self) -> u8 {
        match self {
            Family::Yc500 => 0x91,
            Family::Gen2 => 0x86,
        }
    }

    /// `SET_SLEEPTIME`: 0x12 (yc500) / 0x11 (gen2).
    pub fn sleep_set(self) -> u8 {
        match self {
            Family::Yc500 => 0x12,
            Family::Gen2 => 0x11,
        }
    }

    /// `GET_SLEEPTIME`: 0x92 (yc500) / 0x91 (gen2).
    pub fn sleep_get(self) -> u8 {
        match self {
            Family::Yc500 => 0x92,
            Family::Gen2 => 0x91,
        }
    }

    /// `SET_KBOPTION`: 0x06 (yc500 bitfield) / 0x09 (gen2 decoded fields).
    pub fn options_set(self) -> u8 {
        match self {
            Family::Yc500 => 0x06,
            Family::Gen2 => 0x09,
        }
    }

    /// `GET_KBOPTION`: 0x86 (yc500) / 0x89 (gen2).
    pub fn options_get(self) -> u8 {
        match self {
            Family::Yc500 => 0x86,
            Family::Gen2 => 0x89,
        }
    }

    /// Single-slot key write: 0x13 base / 0x15 Fn on yc500; gen2 has none and
    /// uses [`Family::keymap_set`] with a slot byte instead.
    pub fn single_slot_set(self, fn_layer: bool) -> Option<u8> {
        match self {
            Family::Yc500 => Some(if fn_layer { 0x15 } else { 0x13 }),
            Family::Gen2 => None,
        }
    }

    /// `SET_USERPIC`, 0x0C in both families with a different header.
    pub fn userpic_set(self) -> u8 {
        0x0C
    }

    /// `GET_USERPIC`, 0x8C in both families. Write-only in practice.
    pub fn userpic_get(self) -> u8 {
        0x8C
    }

    /// `SET_AUTOOS`: 0x17 in both families.
    pub fn auto_os_set(self) -> u8 {
        0x17
    }

    /// `GET_AUTOOS`: 0x97 in both families.
    pub fn auto_os_get(self) -> u8 {
        0x97
    }

    /// `IDENTIFY`, 0x8F in both families.
    pub fn identify(self) -> u8 {
        0x8F
    }

    /// `GET_REVISION`, 0x80 in both families (gen2 answers zeros over cable).
    pub fn revision(self) -> u8 {
        0x80
    }

    /// Factory reset: 0x02 (yc500) / 0x01 (gen2).
    pub fn reset(self) -> u8 {
        match self {
            Family::Yc500 => 0x02,
            Family::Gen2 => 0x01,
        }
    }

    /// Report-rate SET/GET: absent on yc500, 0x03/0x83 on gen2.
    pub fn report_rate(self) -> Option<(u8, u8)> {
        match self {
            Family::Yc500 => None,
            Family::Gen2 => Some((0x03, 0x83)),
        }
    }

    /// Header bytes 1..4 of a bulk keymap page, before the page index.
    ///
    /// yc500: `[profile, 0xF8, 1, page]`; gen2: `[profile, 0xFF, page, len]`
    /// followed by `[last, os]`.
    pub fn bulk_sentinel(self) -> u8 {
        match self {
            Family::Yc500 => 0xF8,
            Family::Gen2 => 0xFF,
        }
    }
}

/// Host layer selector used by gen2 writes (byte 6 of a gen2 bulk page).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Os {
    Win = 0,
    Mac = 1,
    Android = 2,
    Ios = 3,
}

impl Os {
    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Os::Win),
            1 => Some(Os::Mac),
            2 => Some(Os::Android),
            3 => Some(Os::Ios),
            _ => None,
        }
    }
}

/// The 2.4 GHz receiver's relay target: the byte sent after `0xF6`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayTarget {
    Keyboard,
    Mouse,
    Both,
}

impl RelayTarget {
    /// `10` keyboard, `5` mouse, `13` both.
    pub fn code(self) -> u8 {
        match self {
            RelayTarget::Keyboard => 10,
            RelayTarget::Mouse => 5,
            RelayTarget::Both => 13,
        }
    }
}
