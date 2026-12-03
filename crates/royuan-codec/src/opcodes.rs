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

    /// `SAVE_CUSTOM_LAYER`, 0x0C in both families: writes one custom colour
    /// layer, 7 pages of 56. The adapter table spells it `SAVE_CUSTOM_LAYER = 12`
    /// (`bundle.pretty.js:38554`), the same value this crate already uses for
    /// [`Family::userpic_set`] — the vendor reuses 0x0C for both payload shapes.
    pub fn custom_layer_set(self) -> u8 {
        0x0C
    }

    /// `LOAD_CUSTOM_LAYER`, 0x8C in both families: reads that layer back.
    /// Adapter table `LOAD_CUSTOM_LAYER = 140` (`bundle.pretty.js:38554`);
    /// alias of [`Family::userpic_get`].
    pub fn custom_layer_get(self) -> u8 {
        0x8C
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

    /// `GET_CUSTOM_LED_DATA`, 0x14 in both families: the stored per-key colour
    /// block (128 records of `[id, r, g, b]`). Vendor: `bundle.pretty.js:101379`.
    pub fn custom_led_get(self) -> u8 {
        0x14
    }

    /// `SET_CUSTOM_LED_DATA`, 0x24 in both families: writes that block.
    /// Vendor: `bundle.pretty.js:101392`.
    pub fn custom_led_set(self) -> u8 {
        0x24
    }

    /// `GET_ALL_LIGHTS_RGB`, 0x33: live per-key colours, read by LED id.
    /// Vendor: `bundle.pretty.js:101404`.
    pub fn all_lights_rgb(self) -> u8 {
        0x33
    }

    /// `GET_LED_DATA`, 0x32: addressed, paged LED bytes (the flash pager).
    /// Vendor: `bundle.pretty.js:101403`.
    pub fn led_data(self) -> u8 {
        0x32
    }

    /// `SET_LED_DATA`, 0x42: that pager's write side, header carries the page
    /// index and the page total. Vendor: `bundle.pretty.js:101414`.
    pub fn led_data_set(self) -> u8 {
        0x42
    }

    /// `CLEAR_LED_DATA`, 0x36: bare frame, erases the block.
    /// Vendor: `bundle.pretty.js:101407`.
    pub fn clear_led_data(self) -> u8 {
        0x36
    }

    /// `GET_ALL_LIGHTS_RGB_24G`, 0x37: 2.4 GHz read, one page per index.
    /// Vendor: `bundle.pretty.js:101408`.
    pub fn all_lights_rgb_24g(self) -> u8 {
        0x37
    }

    /// `GET_ALL_LIGHTS_RGB_24G_64_BYTE`, 0x3B: 2.4 GHz read that takes the LED
    /// id list in the request. Vendor: `bundle.pretty.js:101409`.
    pub fn all_lights_rgb_24g_64(self) -> u8 {
        0x3B
    }

    /// `SET_MAGNETISM_REPOR`, 0x1B in both families: `[0|1]` toggles the live
    /// travel stream (`base_1ce4de03.pretty.js:1270-1275`,
    /// `yc500_a44a7b2b.pretty.js:451-457`).
    pub fn magnetism_report_set(self) -> u8 {
        0x1B
    }

    /// `SET_MAGNETISM_CAL`, 0x1C in both families: `[0|1]` starts/stops the
    /// minimum-travel calibration (`base_1ce4de03.pretty.js:1276-1281`).
    pub fn magnetism_cal_set(self) -> u8 {
        0x1C
    }

    /// `SET_MAGNETISM_MAXIMUM_CALIBRATION`, 0x1E in both families
    /// (`base_1ce4de03.pretty.js:1282-1287`).
    pub fn magnetism_cal_max_set(self) -> u8 {
        0x1E
    }

    /// `SET_KEY_MAGNETISM_MODE`, yc500 only: 0x1D
    /// (`yc500_a44a7b2b.pretty.js:912-931`). gen2 has no such command.
    pub fn key_magnetism_mode_set(self) -> Option<u8> {
        match self {
            Family::Yc500 => Some(0x1D),
            Family::Gen2 => None,
        }
    }

    /// `GET_KEY_MAGNETISM_MODE`, yc500 only: 0x9D
    /// (`yc500_a44a7b2b.pretty.js:932-947`).
    pub fn key_magnetism_mode_get(self) -> Option<u8> {
        match self {
            Family::Yc500 => Some(0x9D),
            Family::Gen2 => None,
        }
    }

    /// `SET_USERGIF`: 0x19 (yc500) / 0x12 (gen2). yc500 uses 0x12 for
    /// `SET_SLEEPTIME`, so this must never be shared.
    pub fn user_gif_set(self) -> u8 {
        match self {
            Family::Yc500 => 0x19,
            Family::Gen2 => 0x12,
        }
    }

    /// `SET_USERGIFSTART`: 0x18 on yc500. gen2 has no separate start frame — it
    /// sends `SET_USERGIF` with byte 3 = 0 (`1ce4de03.js@36438`), so `None`
    /// here and the caller uses [`Family::user_gif_set`]. Note 0x18 is
    /// `SET_KEYMATRIX_SIMPLE`'s neighbour on gen2, never a GIF command.
    pub fn user_gif_start(self) -> Option<u8> {
        match self {
            Family::Yc500 => Some(0x18),
            Family::Gen2 => None,
        }
    }

    /// `GETTFTLCDDATA`, 0xA5 in both families
    /// (`1ce4de03.js@8026`, `a44a7b2b.js@12566`).
    pub fn screen_read_16(self) -> u8 {
        0xA5
    }

    /// `GET_SCREEN_24BITDATA`, 0xA9 in both families.
    pub fn screen_read_24(self) -> u8 {
        0xA9
    }

    /// `GETOLED_VERSION`, 0xAD in both families
    /// (`1ce4de03.js@5060`, `a44a7b2b.js@9415`).
    pub fn oled_version(self) -> u8 {
        0xAD
    }

    /// `GETMLED_VERSION`, 0xAE in both families
    /// (`1ce4de03.js@4825`, `a44a7b2b.js@9132`).
    pub fn mled_version(self) -> u8 {
        0xAE
    }

    /// `SET_SKU`, gen2 only: 0x50. The vendor gates it on
    /// `company === "TITANHUB"` (`1ce4de03.js@36276`).
    pub fn sku_set(self) -> Option<u8> {
        match self {
            Family::Gen2 => Some(0x50),
            Family::Yc500 => None,
        }
    }

    /// `sendSyncColor`, gen2 only: 0x0F, pages of 56 colour bytes
    /// (`1ce4de03.js@38965`). yc500 has no equivalent in either table.
    pub fn sync_color(self) -> Option<u8> {
        match self {
            Family::Gen2 => Some(0x0F),
            Family::Yc500 => None,
        }
    }

    /// `SET_REPORT` / `GET_REPORT`: gen2 0x03/0x83 (seven rates, index at byte
    /// 2), yc500 0x04/0x84 (`64cb1bcf.js@781`, six rates, index at byte 2).
    pub fn report_rate_pair(self) -> (u8, u8) {
        match self {
            Family::Gen2 => (0x03, 0x83),
            Family::Yc500 => (0x04, 0x84),
        }
    }

    /// `GET_REV` on the yc500 Yc3121 subclass: 0xF0, bare request, USB version
    /// `LE16` at bytes 1..3 (`64cb1bcf.js@179`). Different from 0x80, which
    /// the same subclass still declares as `GET_RF_VERSION`.
    pub fn legacy_revision(self) -> Option<u8> {
        match self {
            Family::Yc500 => Some(0xF0),
            Family::Gen2 => None,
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

    /// The byte the vendor's **settings** commands put on the wire: `win 0,
    /// mac 1, android 3, ios 2` — note the last two are swapped against
    /// [`Os::code`]. Source: `_解码fnSys`
    /// (`re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1322-1335`) and the
    /// `SET_KBOPTION` body (`base_1ce4de03.pretty.js:1230`, `1237-1263`).
    ///
    /// The bulk keymap writer does **not** use this mapping (its byte 6 is the
    /// raw `Os::code`), so the two must not be conflated.
    pub fn vendor_byte(self) -> u8 {
        match self {
            Os::Win => 0,
            Os::Mac => 1,
            Os::Android => 3,
            Os::Ios => 2,
        }
    }

    /// Inverse of [`Os::vendor_byte`].
    pub fn from_vendor_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Os::Win),
            1 => Some(Os::Mac),
            2 => Some(Os::Ios),
            3 => Some(Os::Android),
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
