//! The vendor's firmware keycode table, with range validation and the 4-byte
//! keymap slot it encodes to.
//!
//! The editor in this workspace writes two kinds of keymap value: HID usages
//! (`0x00`) and consumer usages (`0x03`). The vendor app also writes a large
//! set of *firmware* codes — lighting, profiles, device switching, OLED class,
//! mouse buttons — that occupy their own type tags in byte 0 of a slot. Those
//! are the codes this module names.
//!
//! # Source of the table
//!
//! Two tables in the vendor bundle, both transcribed without renaming values:
//!
//! * `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:45` — the
//!   rongyuan keyboard driver's `s0` map, 118 entries of `name: [tag, b1, b2,
//!   b3]`. This is the table the gen2 writer (`_setKeyConfig`, opcode `0x0A`)
//!   puts in a keymap slot, so its byte order is the wire order.
//! * `re/vendor/bundle.pretty.js:39173` — the hub's `Ib` catalog, 177 entries
//!   with `tableCode`/`keyType`/`bytes`. It supplies the mouse-button codes
//!   (`0xF0..0xF5`) and the microphone toggle that `s0` omits.
//!
//! Every `bytes` value below is the literal from one of those tables. The
//! table code (`tableCode` in the hub) is `tag << 24 | b1 << 16 | b2 << 8 | b3`
//! and is exposed as [`Keycode::value`].
//!
//! # Type tags and their ranges
//!
//! | tag | category | payload | range accepted here |
//! |---|---|---|---|
//! | `0x00` | [`Category::Hid`] | HID usage, or a 2-usage combo | usage `0x04..=0xE7` |
//! | `0x01` | [`Category::Mouse`] | button + direction | button `0xF0..=0xF5`, arg `0, 1, 0xFF` |
//! | `0x02` | [`Category::System`] | system power/sleep/wake | `0x81..=0x83` |
//! | `0x03` | [`Category::Consumer`] | 16-bit consumer usage | `0x0001..=0x03FF` |
//! | `0x04` | [`Category::Mouse`] | wheel emulation | `0x01..=0x04` |
//! | `0x05` | [`Category::Firmware`] | report rate | `0x01..=0x03` |
//! | `0x06` | [`Category::Firmware`] | microphone | `0x80` |
//! | `0x08` | [`Category::Firmware`] | profile / layer switch | `0x01..=0x04`, arg `0..=3` |
//! | `0x0A` | [`Category::Firmware`] | special key (Fn, reset, LED, sleep) | `0x01..=0x18`, arg `0..=1` |
//! | `0x0D` | [`Category::Firmware`] | lighting control | `0x00..=0x09` |
//! | `0x0E` | [`Category::Firmware`] | connection switch | `0x00..=0x01`, arg `0..=6\|0xFF` |
//! | `0x12` | [`Category::Firmware`] | Siri (Mac) | `0x00, 0xE3, 0x2C` |
//! | `0x13` | [`Category::Firmware`] | OLED class | `0x00..=0x03`, arg `0..=3` |
//!
//! A tag outside that set, or a payload outside its row, is refused with
//! [`KeycodeError`]; nothing is rounded or clamped. `[0, 0, 0, 0]` is the dead
//! key and is accepted by [`validate`] but is not a named entry.
//!
//! # What this module does *not* do
//!
//! It does not touch HID. [`Keycode::frame`] builds the dry-run frame the CLI
//! prints; the transport lives in `epomaker-hid`.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::Report;
use crate::keymap::{encode_single_slot_gen2, encode_single_slot_yc500, KeySlot};
use crate::opcodes::{Family, Os};

/// Which family of firmware codes a keycode belongs to.
///
/// The split follows the type tag in byte 0, not the vendor's UI grouping: the
/// vendor puts `Fn` and `Check Battery` on different pages but both are `0x0A`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Category {
    /// `0x00`: a plain HID usage, or a two-usage combo.
    Hid,
    /// `0x02`: system power, sleep and wake.
    System,
    /// `0x03`: consumer page usages (media, browser, brightness).
    Consumer,
    /// `0x01` mouse buttons and `0x04` wheel emulation.
    Mouse,
    /// The codes only the firmware understands: `0x05`, `0x06`, `0x08`,
    /// `0x0A`, `0x0D`, `0x0E`, `0x12`, `0x13`.
    Firmware,
}

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Category::Hid => "hid",
            Category::System => "system",
            Category::Consumer => "consumer",
            Category::Mouse => "mouse",
            Category::Firmware => "firmware",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match normalize(text).as_str() {
            "hid" => Some(Category::Hid),
            "system" => Some(Category::System),
            "consumer" => Some(Category::Consumer),
            "mouse" => Some(Category::Mouse),
            "firmware" => Some(Category::Firmware),
            _ => None,
        }
    }

    /// The byte-0 tags this category owns, and the payload range each accepts,
    /// as printed by the CLI.
    pub fn range(self) -> &'static str {
        match self {
            Category::Hid => "tag 0x00, usage 0x04-0xE7 (combos: b1 and b3)",
            Category::System => "tag 0x02, code 0x81-0x83",
            Category::Consumer => "tag 0x03, usage 0x0001-0x03FF",
            Category::Mouse => "tag 0x01 buttons 0xF0-0xF5 (arg 0/1/0xFF); tag 0x04 wheel 0x01-0x04",
            Category::Firmware => {
                "tags 0x05:01-03, 0x06:80, 0x08:01-04/00-03, 0x0A:01-18/00-03, \
                 0x0D:00-09, 0x0E:00-01/00-06|FF, 0x12:00/E3/2C, 0x13:00-03/00-03"
            }
        }
    }

    /// Every tag that maps to this category.
    pub fn tags(self) -> &'static [u8] {
        match self {
            Category::Hid => &[0x00],
            Category::System => &[0x02],
            Category::Consumer => &[0x03],
            Category::Mouse => &[0x01, 0x04],
            Category::Firmware => &[0x05, 0x06, 0x08, 0x0A, 0x0D, 0x0E, 0x12, 0x13],
        }
    }
}

/// One named firmware keycode.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Keycode {
    /// The vendor's canonical label.
    pub name: &'static str,
    /// Other labels the vendor UI uses for the same value.
    pub aliases: &'static [&'static str],
    pub category: Category,
    /// The four bytes the slot carries, in wire order.
    pub bytes: [u8; 4],
}

impl Keycode {
    /// The 4-byte slot value, byte for byte.
    pub fn encode(&self) -> [u8; 4] {
        self.bytes
    }

    /// The keymap slot. Firmware codes with a sub-code in byte 2 (a sleep
    /// variant, a layer switch) are not one of the typed `KeySlot` variants,
    /// so they travel as [`KeySlot::Raw`] unchanged.
    pub fn slot(&self) -> KeySlot {
        KeySlot::Raw(self.bytes)
    }

    /// The vendor's numeric table code: `tag << 24 | b1 << 16 | b2 << 8 | b3`.
    ///
    /// The hub stores this in `tableCode` (`re/vendor/bundle.pretty.js:39173`),
    /// e.g. `Profile +` is `134217984` = `0x08000001`.
    pub fn value(&self) -> u32 {
        u32::from_be_bytes(self.bytes)
    }

    /// The type tag in byte 0.
    pub fn tag(&self) -> u8 {
        self.bytes[0]
    }

    /// Build the single-slot write frame for this keycode — dry-run only, no
    /// transport.
    ///
    /// `family` selects the opcode and header shape: gen2 uses `0x0A`
    /// (`[0x0A, profile, slot, 0, 0, apply, os, ck]`, the shape of
    /// `setKeyConfigSimple`) and yc500 uses `0x13`/`0x15`.
    pub fn frame(
        &self,
        family: Family,
        profile: u8,
        slot: u8,
        os: Os,
        apply: bool,
    ) -> Result<Report, Error> {
        validate(self.bytes).map_err(|error| Error::Refused(error.to_string()))?;
        match family {
            Family::Gen2 => encode_single_slot_gen2(profile, slot, os, apply, self.slot()),
            Family::Yc500 => {
                encode_single_slot_yc500(crate::keymap::LayerKind::Base, profile, slot, self.slot())
            }
        }
    }
}

/// The whole table, sorted by category and then name.
pub static KEYCODES: [Keycode; 126] = [
    // Category::Hid — 1 entry (tag 0x00)
    Keycode { name: "Mission Control (Mac)", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0xE0, 0x52] },
    // Category::System — 3 entries (tag 0x02)
    Keycode { name: "System Power", aliases: &["System power"], category: Category::System, bytes: [0x02, 0x81, 0x00, 0x00] },
    Keycode { name: "System Sleep", aliases: &["System sleep"], category: Category::System, bytes: [0x02, 0x82, 0x00, 0x00] },
    Keycode { name: "System Wake", aliases: &["System wake"], category: Category::System, bytes: [0x02, 0x83, 0x00, 0x00] },
    // Category::Consumer — 22 entries (tag 0x03)
    Keycode { name: "Calculator", aliases: &["计算器"], category: Category::Consumer, bytes: [0x03, 0x00, 0x92, 0x01] },
    Keycode { name: "Launchpad", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xA0, 0x02] },
    Keycode { name: "Mail", aliases: &["Email", "邮件"], category: Category::Consumer, bytes: [0x03, 0x00, 0x8A, 0x01] },
    Keycode { name: "Media Select", aliases: &["Media Player", "Media player", "Player"], category: Category::Consumer, bytes: [0x03, 0x00, 0x83, 0x02] },
    Keycode { name: "Mute", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xE2, 0x00] },
    Keycode { name: "My computer", aliases: &["My Computer", "Computer", "我的电脑"], category: Category::Consumer, bytes: [0x03, 0x00, 0x94, 0x01] },
    Keycode { name: "Play/ Pause", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xCD, 0x00] },
    Keycode { name: "Scan Next Track", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xB5, 0x00] },
    Keycode { name: "Scan Previous Track", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xB6, 0x00] },
    Keycode { name: "Stop", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xB7, 0x00] },
    Keycode { name: "Volume Down", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xEA, 0x00] },
    Keycode { name: "Volume Up", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xE9, 0x00] },
    Keycode { name: "WWW Back", aliases: &["Back", "后退"], category: Category::Consumer, bytes: [0x03, 0x00, 0x24, 0x02] },
    Keycode { name: "WWW Favorites", aliases: &["Favorites", "收藏"], category: Category::Consumer, bytes: [0x03, 0x00, 0x2A, 0x02] },
    Keycode { name: "WWW Forward", aliases: &["Forward", "前进"], category: Category::Consumer, bytes: [0x03, 0x00, 0x25, 0x02] },
    Keycode { name: "WWW Home", aliases: &["Home", "Browser Home", "主页"], category: Category::Consumer, bytes: [0x03, 0x00, 0x23, 0x02] },
    Keycode { name: "WWW Refresh", aliases: &["Refresh", "刷新"], category: Category::Consumer, bytes: [0x03, 0x00, 0x27, 0x02] },
    Keycode { name: "WWW Search", aliases: &["Search", "搜索"], category: Category::Consumer, bytes: [0x03, 0x00, 0x21, 0x02] },
    Keycode { name: "WWW Stop", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0x26, 0x02] },
    Keycode { name: "Lightness Dec", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0x70, 0x00] },
    Keycode { name: "Lightness Inc", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0x6F, 0x00] },
    Keycode { name: "TasksWindows", aliases: &["Task View"], category: Category::Consumer, bytes: [0x03, 0x00, 0x9F, 0x02] },
    // Category::Mouse — 11 entries (tags 0x01 and 0x04)
    Keycode { name: "Mouse Back", aliases: &["Wheel Backward", "鼠标后退"], category: Category::Mouse, bytes: [0x01, 0x00, 0xF3, 0x00] },
    Keycode { name: "Mouse Forward", aliases: &["Wheel Forward", "鼠标前进"], category: Category::Mouse, bytes: [0x01, 0x00, 0xF4, 0x00] },
    Keycode { name: "Mouse Left", aliases: &["Left Click", "鼠标左键"], category: Category::Mouse, bytes: [0x01, 0x00, 0xF0, 0x00] },
    Keycode { name: "Mouse Middle", aliases: &["Wheel Click", "鼠标滚轮点击"], category: Category::Mouse, bytes: [0x01, 0x00, 0xF2, 0x00] },
    Keycode { name: "Mouse Right", aliases: &["Right Click", "鼠标右键"], category: Category::Mouse, bytes: [0x01, 0x00, 0xF1, 0x00] },
    Keycode { name: "Mouse Scroll Down", aliases: &["Wheel Down", "鼠标滚轮向下"], category: Category::Mouse, bytes: [0x01, 0x00, 0xF5, 0xFF] },
    Keycode { name: "Mouse Scroll Up", aliases: &["Wheel Up", "鼠标滚轮向上"], category: Category::Mouse, bytes: [0x01, 0x00, 0xF5, 0x01] },
    Keycode { name: "L-Tilt Scroll", aliases: &["Left tilt scroll"], category: Category::Mouse, bytes: [0x04, 0x03, 0x00, 0x00] },
    Keycode { name: "R-Tilt Scroll", aliases: &["Right tilt scroll"], category: Category::Mouse, bytes: [0x04, 0x04, 0x00, 0x00] },
    Keycode { name: "Scroll Down", aliases: &["Scroll down", "滚轮向下"], category: Category::Mouse, bytes: [0x04, 0x02, 0x00, 0x00] },
    Keycode { name: "Scroll Up", aliases: &["Scroll up", "滚轮向上"], category: Category::Mouse, bytes: [0x04, 0x01, 0x00, 0x00] },
    // Category::Firmware — 89 entries (tags 0x05, 0x06, 0x08, 0x0A, 0x0D, 0x0E, 0x12, 0x13)
    Keycode { name: "Report rate +", aliases: &[], category: Category::Firmware, bytes: [0x05, 0x00, 0x01, 0x00] },
    Keycode { name: "Report rate -", aliases: &[], category: Category::Firmware, bytes: [0x05, 0x00, 0x02, 0x00] },
    Keycode { name: "Report rate + loop", aliases: &["Report rate + (cycle)"], category: Category::Firmware, bytes: [0x05, 0x00, 0x03, 0x00] },
    Keycode { name: "Mic", aliases: &["Mic Switch", "麦克风开关"], category: Category::Firmware, bytes: [0x06, 0x80, 0x00, 0x00] },
    Keycode { name: "Profile+", aliases: &["Profile +", "Profile+"], category: Category::Firmware, bytes: [0x08, 0x00, 0x01, 0x00] },
    Keycode { name: "Profile-", aliases: &["Profile -", "Profile-"], category: Category::Firmware, bytes: [0x08, 0x00, 0x02, 0x00] },
    Keycode { name: "Profile+ loop", aliases: &["Profile Loop", "Profile + (cycle)"], category: Category::Firmware, bytes: [0x08, 0x00, 0x03, 0x00] },
    Keycode { name: "Fn", aliases: &["Fn Key"], category: Category::Firmware, bytes: [0x0A, 0x01, 0x00, 0x00] },
    Keycode { name: "Reset", aliases: &[], category: Category::Firmware, bytes: [0x0A, 0x02, 0x00, 0x00] },
    Keycode { name: "WINLOCK", aliases: &["Win lock", "Winlock"], category: Category::Firmware, bytes: [0x0A, 0x03, 0x00, 0x00] },
    Keycode { name: "Switch to Windows", aliases: &["Windows"], category: Category::Firmware, bytes: [0x0A, 0x05, 0x00, 0x00] },
    Keycode { name: "Switch to macOS", aliases: &["Mac", "SMac"], category: Category::Firmware, bytes: [0x0A, 0x05, 0x01, 0x00] },
    Keycode { name: "Switch to Android", aliases: &["Android"], category: Category::Firmware, bytes: [0x0A, 0x05, 0x02, 0x00] },
    Keycode { name: "System switch", aliases: &["System Switch"], category: Category::Firmware, bytes: [0x0A, 0x05, 0x03, 0x00] },
    Keycode { name: "Office/Gaming", aliases: &["Office / Gaming", "Office Gaming"], category: Category::Firmware, bytes: [0x0A, 0x06, 0x00, 0x00] },
    Keycode { name: "KB Lock", aliases: &["Keyboard lock"], category: Category::Firmware, bytes: [0x0A, 0x07, 0x00, 0x00] },
    Keycode { name: "Check Battery", aliases: &["Check battery"], category: Category::Firmware, bytes: [0x0A, 0x08, 0x00, 0x00] },
    Keycode { name: "LED ON/OFF", aliases: &["LED on/off", "LED On/Off"], category: Category::Firmware, bytes: [0x0A, 0x09, 0x00, 0x00] },
    Keycode { name: "WASD Change", aliases: &["WASD swap"], category: Category::Firmware, bytes: [0x0A, 0x0A, 0x00, 0x00] },
    Keycode { name: "Fn KeyMatrix change", aliases: &["Fn key matrix"], category: Category::Firmware, bytes: [0x0A, 0x0B, 0x00, 0x00] },
    Keycode { name: "Power saves", aliases: &["Power saving", "Power saves"], category: Category::Firmware, bytes: [0x0A, 0x0C, 0x00, 0x00] },
    Keycode { name: "Fn Lock", aliases: &["Fn lock"], category: Category::Firmware, bytes: [0x0A, 0x0D, 0x00, 0x00] },
    Keycode { name: "Wheel Swap", aliases: &["Wheel swap"], category: Category::Firmware, bytes: [0x0A, 0x0E, 0x00, 0x00] },
    Keycode { name: "Caps Swap", aliases: &["Caps swap"], category: Category::Firmware, bytes: [0x0A, 0x0F, 0x00, 0x00] },
    Keycode { name: "Sleep toggle", aliases: &["睡眠开关"], category: Category::Firmware, bytes: [0x0A, 0x10, 0x00, 0x00] },
    Keycode { name: "Sleep timer", aliases: &["睡眠时间切换"], category: Category::Firmware, bytes: [0x0A, 0x10, 0x01, 0x00] },
    Keycode { name: "Caps LED Swap", aliases: &["Caps LED", "Caps LED Swap"], category: Category::Firmware, bytes: [0x0A, 0x11, 0x00, 0x00] },
    Keycode { name: "Power Down", aliases: &["Power down"], category: Category::Firmware, bytes: [0x0A, 0x12, 0x00, 0x00] },
    Keycode { name: "Fn Key Swap", aliases: &[], category: Category::Firmware, bytes: [0x0A, 0x13, 0x00, 0x00] },
    Keycode { name: "ALT TAB", aliases: &["Alt+Tab"], category: Category::Firmware, bytes: [0x0A, 0x14, 0x00, 0x00] },
    Keycode { name: "Language Switch", aliases: &["Input language"], category: Category::Firmware, bytes: [0x0A, 0x15, 0x00, 0x00] },
    Keycode { name: "Charge LED On OFF", aliases: &["Charge LED"], category: Category::Firmware, bytes: [0x0A, 0x16, 0x00, 0x00] },
    Keycode { name: "APP CTRL Change", aliases: &["App Ctrl"], category: Category::Firmware, bytes: [0x0A, 0x17, 0x00, 0x00] },
    Keycode { name: "LED Toggle (lighting)", aliases: &[], category: Category::Firmware, bytes: [0x0D, 0x00, 0x00, 0x00] },
    Keycode { name: "Effect Loop", aliases: &["Effect mode"], category: Category::Firmware, bytes: [0x0D, 0x01, 0x00, 0x00] },
    Keycode { name: "Effect Inc", aliases: &["Next effect"], category: Category::Firmware, bytes: [0x0D, 0x01, 0x01, 0x00] },
    Keycode { name: "Effect Dec", aliases: &["Previous effect"], category: Category::Firmware, bytes: [0x0D, 0x01, 0x02, 0x00] },
    Keycode { name: "Brightness Loop", aliases: &["Brightness"], category: Category::Firmware, bytes: [0x0D, 0x02, 0x00, 0x00] },
    Keycode { name: "Brightness Inc", aliases: &["Brightness +"], category: Category::Firmware, bytes: [0x0D, 0x02, 0x01, 0x00] },
    Keycode { name: "Brightness Dec", aliases: &["Brightness -"], category: Category::Firmware, bytes: [0x0D, 0x02, 0x02, 0x00] },
    Keycode { name: "Speed Loop", aliases: &["Speed"], category: Category::Firmware, bytes: [0x0D, 0x03, 0x00, 0x00] },
    Keycode { name: "Speed Inc", aliases: &["Speed +"], category: Category::Firmware, bytes: [0x0D, 0x03, 0x01, 0x00] },
    Keycode { name: "Speed Dec", aliases: &["Speed -"], category: Category::Firmware, bytes: [0x0D, 0x03, 0x02, 0x00] },
    Keycode { name: "Direction Loop", aliases: &["Direction"], category: Category::Firmware, bytes: [0x0D, 0x05, 0x00, 0x00] },
    Keycode { name: "Direction Right", aliases: &["Next effect mode"], category: Category::Firmware, bytes: [0x0D, 0x05, 0x00, 0x01] },
    Keycode { name: "Direction Left", aliases: &["Previous effect mode"], category: Category::Firmware, bytes: [0x0D, 0x05, 0x00, 0x02] },
    Keycode { name: "Color Loop", aliases: &["Color"], category: Category::Firmware, bytes: [0x0D, 0x05, 0x01, 0x00] },
    Keycode { name: "Color white", aliases: &["One-click white light"], category: Category::Firmware, bytes: [0x0D, 0x05, 0x01, 0x02] },
    Keycode { name: "Color Inc", aliases: &["Next color"], category: Category::Firmware, bytes: [0x0D, 0x05, 0x01, 0x03] },
    Keycode { name: "Color Dec", aliases: &["Previous color"], category: Category::Firmware, bytes: [0x0D, 0x05, 0x01, 0x04] },
    Keycode { name: "User Pic", aliases: &["User image"], category: Category::Firmware, bytes: [0x0D, 0x06, 0x80, 0x00] },
    Keycode { name: "Effect Loop0", aliases: &[], category: Category::Firmware, bytes: [0x0D, 0x07, 0x04, 0x00] },
    Keycode { name: "Effect Loop1", aliases: &[], category: Category::Firmware, bytes: [0x0D, 0x07, 0x05, 0x00] },
    Keycode { name: "Effect Loop2", aliases: &[], category: Category::Firmware, bytes: [0x0D, 0x07, 0x06, 0x00] },
    Keycode { name: "Effect Loop3", aliases: &[], category: Category::Firmware, bytes: [0x0D, 0x07, 0x07, 0x00] },
    Keycode { name: "Effect Loop4", aliases: &[], category: Category::Firmware, bytes: [0x0D, 0x07, 0x08, 0x00] },
    Keycode { name: "Effect Loop5", aliases: &[], category: Category::Firmware, bytes: [0x0D, 0x07, 0x09, 0x00] },
    Keycode { name: "SLED Effect", aliases: &["SLED effect", "Set Light Type"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x00, 0x00] },
    Keycode { name: "SLED Brightness Loop", aliases: &["SLED brightness"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x01, 0x00] },
    Keycode { name: "SLED Speed", aliases: &["SLED speed"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x02, 0x00] },
    Keycode { name: "SLED Speed +", aliases: &["SLED speed +"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x02, 0x01] },
    Keycode { name: "SLED Speed -", aliases: &["SLED speed -"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x02, 0x02] },
    Keycode { name: "SLED Color", aliases: &["SLED color", "Set Light Color"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x03, 0x00] },
    Keycode { name: "SLED Color +", aliases: &["SLED color +"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x03, 0x01] },
    Keycode { name: "SLED Color -", aliases: &["SLED color -"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x03, 0x02] },
    Keycode { name: "SLED Option", aliases: &["SLED option", "Set Light Option"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x04, 0x00] },
    Keycode { name: "SLED Option +", aliases: &["SLED option +"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x04, 0x01] },
    Keycode { name: "SLED Option -", aliases: &["SLED option -"], category: Category::Firmware, bytes: [0x0D, 0x08, 0x04, 0x02] },
    Keycode { name: "24G device", aliases: &["2.4G", "24G Device"], category: Category::Firmware, bytes: [0x0E, 0x00, 0x05, 0x00] },
    Keycode { name: "BLUETOOTH1", aliases: &["Bluetooth 1"], category: Category::Firmware, bytes: [0x0E, 0x00, 0x00, 0x00] },
    Keycode { name: "BLUETOOTH2", aliases: &["Bluetooth 2"], category: Category::Firmware, bytes: [0x0E, 0x00, 0x01, 0x00] },
    Keycode { name: "BLUETOOTH3", aliases: &["Bluetooth 3"], category: Category::Firmware, bytes: [0x0E, 0x00, 0x02, 0x00] },
    Keycode { name: "BLUETOOTH4", aliases: &["Bluetooth 4"], category: Category::Firmware, bytes: [0x0E, 0x00, 0x03, 0x00] },
    Keycode { name: "BLUETOOTH5", aliases: &["Bluetooth 5"], category: Category::Firmware, bytes: [0x0E, 0x00, 0x04, 0x00] },
    Keycode { name: "WIRED", aliases: &["Wired"], category: Category::Firmware, bytes: [0x0E, 0x00, 0x06, 0x00] },
    Keycode { name: "DeviceLoop (wired-BT-24G)", aliases: &["Device (wired / BT / 2.4G)", "Device Loop"], category: Category::Firmware, bytes: [0x0E, 0x00, 0xFF, 0x00] },
    Keycode { name: "24G Match", aliases: &["2.4G pairing"], category: Category::Firmware, bytes: [0x0E, 0x01, 0x00, 0x00] },
    Keycode { name: "BT Match", aliases: &["Bluetooth pairing"], category: Category::Firmware, bytes: [0x0E, 0x01, 0x01, 0x00] },
    Keycode { name: "Siri (Mac)", aliases: &[], category: Category::Firmware, bytes: [0x12, 0x00, 0xE3, 0x2C] },
    Keycode { name: "Main Class Loop +", aliases: &["Main class loop +"], category: Category::Firmware, bytes: [0x13, 0x00, 0x00, 0x00] },
    Keycode { name: "Main Class Loop -", aliases: &["Main class loop -"], category: Category::Firmware, bytes: [0x13, 0x00, 0x01, 0x00] },
    Keycode { name: "Main Class Inc", aliases: &["Main class +"], category: Category::Firmware, bytes: [0x13, 0x00, 0x02, 0x00] },
    Keycode { name: "Main Class Dec", aliases: &["Main class -"], category: Category::Firmware, bytes: [0x13, 0x00, 0x03, 0x00] },
    Keycode { name: "Loop Class Loop +", aliases: &["Loop class loop +"], category: Category::Firmware, bytes: [0x13, 0x01, 0x00, 0x00] },
    Keycode { name: "Loop Class Loop -", aliases: &["Loop class loop -"], category: Category::Firmware, bytes: [0x13, 0x01, 0x01, 0x00] },
    Keycode { name: "Loop Class Inc", aliases: &["Loop class +"], category: Category::Firmware, bytes: [0x13, 0x01, 0x02, 0x00] },
    Keycode { name: "Loop Class Dec", aliases: &["Loop class -"], category: Category::Firmware, bytes: [0x13, 0x01, 0x03, 0x00] },
    Keycode { name: "OLED_SWITCH", aliases: &["OLED switch"], category: Category::Firmware, bytes: [0x13, 0x02, 0x00, 0x00] },
    Keycode { name: "OLED_WHEEL", aliases: &["OLED wheel"], category: Category::Firmware, bytes: [0x13, 0x03, 0x00, 0x00] },
];

/// Case- and space-insensitive form used by [`lookup`]. Hyphens and signs are
/// kept, so `Profile+` and `Profile-` stay distinct.
fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// A keycode table failure. Typed, not a string: callers can tell "this name
/// does not exist" from "this value would be written out of range".
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeycodeError {
    #[error("unknown keycode name `{0}`")]
    UnknownName(String),

    #[error("table code {0:#010x} is not a known keycode")]
    UnknownValue(u32),

    #[error(
        "keycode bytes [{tag:#04x}, {b1:#04x}, {b2:#04x}, {b3:#04x}] are out of range: {reason}"
    )]
    OutOfRange {
        tag: u8,
        b1: u8,
        b2: u8,
        b3: u8,
        reason: &'static str,
    },
}

fn out(bytes: [u8; 4], reason: &'static str) -> KeycodeError {
    KeycodeError::OutOfRange {
        tag: bytes[0],
        b1: bytes[1],
        b2: bytes[2],
        b3: bytes[3],
        reason,
    }
}

/// Every named keycode, in table order.
pub fn all() -> &'static [Keycode] {
    &KEYCODES
}

/// Look a keycode up by canonical name or by any alias.
///
/// Matching ignores case, spaces and underscores; it does not ignore signs, so
/// `Brightness +` and `Brightness -` cannot be confused.
pub fn lookup(name: &str) -> Result<&'static Keycode, KeycodeError> {
    let wanted = normalize(name);
    if wanted.is_empty() {
        return Err(KeycodeError::UnknownName(name.to_string()));
    }
    KEYCODES
        .iter()
        .find(|keycode| {
            normalize(keycode.name) == wanted
                || keycode.aliases.iter().any(|alias| normalize(alias) == wanted)
        })
        .ok_or_else(|| KeycodeError::UnknownName(name.to_string()))
}

/// Look a keycode up by its four wire bytes.
pub fn by_bytes(bytes: [u8; 4]) -> Option<&'static Keycode> {
    KEYCODES.iter().find(|keycode| keycode.bytes == bytes)
}

/// Look a keycode up by the vendor's numeric table code
/// (`tag << 24 | b1 << 16 | b2 << 8 | b3`).
pub fn from_value(value: u32) -> Result<&'static Keycode, KeycodeError> {
    let bytes = value.to_be_bytes();
    by_bytes(bytes).ok_or(KeycodeError::UnknownValue(value))
}

/// All keycodes of one category.
pub fn by_category(category: Category) -> impl Iterator<Item = &'static Keycode> {
    KEYCODES.iter().filter(move |keycode| keycode.category == category)
}

/// Validate a raw 4-byte slot value against the firmware ranges.
///
/// `[0, 0, 0, 0]` is the dead key and is accepted. Everything else must sit in
/// the range its byte-0 tag owns; the reason string names the bound that was
/// broken.
pub fn validate(bytes: [u8; 4]) -> Result<(), KeycodeError> {
    let [tag, b1, b2, b3] = bytes;
    if bytes == [0, 0, 0, 0] {
        return Ok(());
    }
    match tag {
        // Plain HID usage, a combo with one usage in b1 and one in b3, or a
        // modifier byte in b2 plus the usage in b3 (Ctrl+Up: 00 00 E0 52).
        0x00 => {
            let usage = |value: u8| (0x04..=0xE7).contains(&value);
            let single = b1 == 0 && b2 != 0 && b3 == 0 && usage(b2);
            let combo = b1 != 0 && b2 == 0 && b3 != 0 && usage(b1) && usage(b3);
            let modified = b1 == 0 && (0xE0..=0xE7).contains(&b2) && usage(b3);
            if single || combo || modified {
                Ok(())
            } else {
                Err(out(bytes, "HID usage must be 0x04-0xE7"))
            }
        }
        // Mouse button: byte 2 is 0xF0-0xF5, byte 3 is press/release/scroll.
        0x01 => {
            if b1 == 0 && (0xF0..=0xF5).contains(&b2) && matches!(b3, 0x00 | 0x01 | 0xFF) {
                Ok(())
            } else {
                Err(out(bytes, "mouse button 0xF0-0xF5 with arg 0x00/0x01/0xFF"))
            }
        }
        0x02 => {
            if (0x81..=0x83).contains(&b1) && b2 == 0 && b3 == 0 {
                Ok(())
            } else {
                Err(out(bytes, "system code 0x81-0x83"))
            }
        }
        0x03 => {
            let usage = u16::from_le_bytes([b2, b3]);
            if b1 == 0 && (0x0001..=0x03FF).contains(&usage) {
                Ok(())
            } else {
                Err(out(bytes, "consumer usage 0x0001-0x03FF"))
            }
        }
        0x04 => {
            if (0x01..=0x04).contains(&b1) && b2 == 0 && b3 == 0 {
                Ok(())
            } else {
                Err(out(bytes, "wheel direction 0x01-0x04"))
            }
        }
        0x05 => {
            if b1 == 0 && (0x01..=0x03).contains(&b2) && b3 == 0 {
                Ok(())
            } else {
                Err(out(bytes, "report-rate code 0x01-0x03"))
            }
        }
        0x06 => {
            if b1 == 0x80 && b2 == 0 && b3 == 0 {
                Ok(())
            } else {
                Err(out(bytes, "microphone code 0x80"))
            }
        }
        0x08 => {
            if b1 == 0 && (0x01..=0x04).contains(&b2) && b3 <= 0x03 {
                Ok(())
            } else {
                Err(out(bytes, "profile/layer 0x01-0x04 with arg 0x00-0x03"))
            }
        }
        0x0A => {
            if (0x01..=0x18).contains(&b1) && b2 <= 0x03 && b3 == 0 {
                Ok(())
            } else {
                Err(out(bytes, "special code 0x01-0x18 with arg 0x00-0x03"))
            }
        }
        0x0D => {
            if b1 <= 0x09 {
                Ok(())
            } else {
                Err(out(bytes, "lighting code 0x00-0x09"))
            }
        }
        0x0E => {
            let arg_ok = b2 <= 0x06 || b2 == 0xFF;
            if b1 <= 0x01 && arg_ok && b3 == 0 {
                Ok(())
            } else {
                Err(out(bytes, "connection 0x00-0x01 with arg 0x00-0x06 or 0xFF"))
            }
        }
        0x12 => {
            if b1 == 0 && b2 == 0xE3 && b3 == 0x2C {
                Ok(())
            } else {
                Err(out(bytes, "Siri code 0x00/0xE3/0x2C"))
            }
        }
        0x13 => {
            if b1 <= 0x03 && b2 <= 0x03 && b3 == 0 {
                Ok(())
            } else {
                Err(out(bytes, "OLED class 0x00-0x03 with arg 0x00-0x03"))
            }
        }
        other => Err(KeycodeError::OutOfRange {
            tag: other,
            b1,
            b2,
            b3,
            reason: "tag is not a firmware keycode tag",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn table_has_the_vendor_size_and_categories() {
        assert_eq!(KEYCODES.len(), 126);
        assert_eq!(by_category(Category::Hid).count(), 1);
        assert_eq!(by_category(Category::System).count(), 3);
        assert_eq!(by_category(Category::Consumer).count(), 22);
        assert_eq!(by_category(Category::Mouse).count(), 11);
        assert_eq!(by_category(Category::Firmware).count(), 89);
    }

    #[test]
    fn zero_is_the_dead_key_and_one_is_out_of_range_below_the_minimum() {
        // 0: accepted as the dead slot, in every category's tag space.
        assert!(validate([0x00, 0x00, 0x00, 0x00]).is_ok(), "dead key");
        // 1: most tags do not accept the bare value 1. Two exceptions: wheel
        // directions (0x04) and special code (0x0A) start at exactly 1.
        for tag in [0x00u8, 0x01, 0x02, 0x03, 0x05, 0x06, 0x08, 0x12] {
            let bytes = [tag, 0x01, 0x00, 0x00];
            assert!(
                validate(bytes).is_err(),
                "tag {tag:#04x} accepted payload 1: {bytes:?}"
            );
        }
        assert!(validate([0x04, 0x01, 0x00, 0x00]).is_ok(), "wheel min is 1");
        assert!(validate([0x0A, 0x01, 0x00, 0x00]).is_ok(), "Fn is special code 1");
        assert!(validate([0x0D, 0x01, 0x00, 0x00]).is_ok(), "effect loop is code 1");
        assert!(validate([0x0E, 0x01, 0x00, 0x00]).is_ok(), "BT Match is code 1");
        assert!(validate([0x13, 0x01, 0x00, 0x00]).is_ok(), "Loop Class Loop + is 1");
    }

    #[test]
    fn hid_usage_boundaries() {
        assert!(validate([0x00, 0x00, 0x04, 0x00]).is_ok(), "min 0x04");
        assert!(validate([0x00, 0x00, 0x03, 0x00]).is_err(), "below min");
        assert!(validate([0x00, 0x00, 0xE7, 0x00]).is_ok(), "max 0xE7");
        assert!(validate([0x00, 0x00, 0xE8, 0x00]).is_err(), "above max");
        assert!(validate([0x00, 0x04, 0x00, 0x05]).is_ok(), "combo in b1/b3");
    }

    #[test]
    fn system_boundaries() {
        assert!(validate([0x02, 0x81, 0x00, 0x00]).is_ok());
        assert!(validate([0x02, 0x83, 0x00, 0x00]).is_ok(), "max 0x83");
        assert!(validate([0x02, 0x80, 0x00, 0x00]).is_err(), "below min");
        assert!(validate([0x02, 0x84, 0x00, 0x00]).is_err(), "max+1");
    }

    #[test]
    fn consumer_boundaries() {
        assert!(validate([0x03, 0x00, 0x01, 0x00]).is_ok(), "min 0x0001");
        assert!(validate([0x03, 0x00, 0xFF, 0x03]).is_ok(), "max 0x03FF");
        assert!(validate([0x03, 0x00, 0x00, 0x04]).is_err(), "max+1");
        assert!(validate([0x03, 0x00, 0x00, 0x00]).is_err(), "zero usage");
        assert!(validate([0x03, 0x01, 0x01, 0x00]).is_err(), "byte 1 must be zero");
    }

    #[test]
    fn mouse_boundaries() {
        assert!(validate([0x01, 0x00, 0xF0, 0x00]).is_ok(), "first button");
        assert!(validate([0x01, 0x00, 0xF5, 0xFF]).is_ok(), "last button, scroll down");
        assert!(validate([0x01, 0x00, 0xEF, 0x00]).is_err(), "below min");
        assert!(validate([0x01, 0x00, 0xF6, 0x00]).is_err(), "max+1");
        assert!(validate([0x01, 0x00, 0xF0, 0x02]).is_err(), "bad arg");
        assert!(validate([0x04, 0x01, 0x00, 0x00]).is_ok());
        assert!(validate([0x04, 0x04, 0x00, 0x00]).is_ok(), "max 4");
        assert!(validate([0x04, 0x00, 0x00, 0x00]).is_err(), "below min");
        assert!(validate([0x04, 0x05, 0x00, 0x00]).is_err(), "max+1");
    }

    #[test]
    fn firmware_boundaries() {
        // 0x0A: Fn (1) .. APP CTRL (0x17); AI (0x18) accepted, 0x19 refused.
        assert!(validate([0x0A, 0x01, 0x00, 0x00]).is_ok());
        assert!(validate([0x0A, 0x18, 0x00, 0x00]).is_ok(), "max 0x18");
        assert!(validate([0x0A, 0x00, 0x00, 0x00]).is_err(), "below min");
        assert!(validate([0x0A, 0x19, 0x00, 0x00]).is_err(), "max+1");
        // 0x0D: lighting codes 0..9.
        assert!(validate([0x0D, 0x00, 0x00, 0x00]).is_ok());
        assert!(validate([0x0D, 0x09, 0x00, 0x00]).is_ok(), "max 9");
        assert!(validate([0x0D, 0x0A, 0x00, 0x00]).is_err(), "max+1");
        // 0x0E: connection arg 0..6 or 0xFF.
        assert!(validate([0x0E, 0x00, 0x06, 0x00]).is_ok());
        assert!(validate([0x0E, 0x00, 0x07, 0x00]).is_err(), "gap 7");
        assert!(validate([0x0E, 0x00, 0xFF, 0x00]).is_ok(), "device loop");
        // 0x13: OLED class 0..3.
        assert!(validate([0x13, 0x03, 0x00, 0x00]).is_ok());
        assert!(validate([0x13, 0x04, 0x00, 0x00]).is_err(), "max+1");
        // 0x05/0x08.
        assert!(validate([0x05, 0x00, 0x03, 0x00]).is_ok());
        assert!(validate([0x05, 0x00, 0x04, 0x00]).is_err(), "max+1");
        assert!(validate([0x08, 0x00, 0x04, 0x03]).is_ok());
        assert!(validate([0x08, 0x00, 0x05, 0x00]).is_err(), "max+1");
    }

    #[test]
    fn unknown_tag_is_refused() {
        for tag in [0x07u8, 0x0B, 0x0C, 0x0F, 0x10, 0x11, 0x14, 0x1F, 0xFF] {
            let error = validate([tag, 0x00, 0x00, 0x00]).unwrap_err();
            match error {
                KeycodeError::OutOfRange { tag: got, .. } => assert_eq!(got, tag),
                other => panic!("tag {tag:#04x}: {other:?}"),
            }
        }
    }

    #[test]
    fn every_entry_passes_its_own_range() {
        for keycode in KEYCODES.iter() {
            validate(keycode.bytes).unwrap_or_else(|error| {
                panic!("{} [{:?}] rejected: {error}", keycode.name, keycode.bytes)
            });
        }
    }

    #[test]
    fn name_to_value_to_name_round_trips_for_every_entry() {
        for keycode in KEYCODES.iter() {
            let by_name = lookup(keycode.name).expect("canonical name resolves");
            assert_eq!(by_name.bytes, keycode.bytes, "{}", keycode.name);
            let by_value = from_value(keycode.value()).expect("value resolves");
            assert_eq!(by_value.name, keycode.name);
            let bytes = keycode.encode();
            assert_eq!(bytes, keycode.bytes);
            assert_eq!(by_bytes(bytes).map(|k| k.name), Some(keycode.name));
            for alias in keycode.aliases {
                let hit = lookup(alias).expect("alias resolves");
                assert_eq!(hit.name, keycode.name, "alias {alias}");
            }
        }
    }

    #[test]
    fn lookup_is_case_and_space_insensitive_but_keeps_signs() {
        assert_eq!(lookup("fn lock").unwrap().name, "Fn Lock");
        assert_eq!(lookup("  Fn   Lock ").unwrap().name, "Fn Lock");
        assert_eq!(lookup("profile +").unwrap().bytes, [0x08, 0x00, 0x01, 0x00]);
        assert_eq!(lookup("profile -").unwrap().bytes, [0x08, 0x00, 0x02, 0x00]);
        assert_ne!(lookup("Profile+").unwrap(), lookup("Profile-").unwrap());
    }

    #[test]
    fn unknown_name_and_unknown_value_fail_typed() {
        match lookup("no such key") {
            Err(KeycodeError::UnknownName(name)) => assert_eq!(name, "no such key"),
            other => panic!("expected UnknownName, got {other:?}"),
        }
        match from_value(0xDEAD_BEEF) {
            Err(KeycodeError::UnknownValue(value)) => assert_eq!(value, 0xDEAD_BEEF),
            other => panic!("expected UnknownValue, got {other:?}"),
        }
    }

    #[test]
    fn gen2_frame_is_the_single_slot_shape_with_the_table_bytes() {
        let fn_key = lookup("Fn").unwrap();
        let frame = fn_key.frame(Family::Gen2, 0, 5, Os::Win, true).expect("frame");
        assert_eq!(frame[0], 0x0A, "SET_KEYMATRIX");
        assert_eq!(frame[1], 0, "profile");
        assert_eq!(frame[2], 5, "slot");
        assert_eq!(frame[5], 1, "apply");
        assert_eq!(&frame[8..12], &[0x0A, 0x01, 0x00, 0x00]);
        assert_eq!(
            hex(&frame[..8]),
            "0a 00 05 00 00 01 00 ef",
            "header + checksum"
        );
    }

    #[test]
    fn yc500_frame_uses_the_other_single_slot_opcode() {
        let sleep = lookup("Sleep timer").unwrap();
        let frame = sleep.frame(Family::Yc500, 1, 9, Os::Win, false).expect("frame");
        assert_eq!(frame[0], 0x13, "yc500 single-slot base opcode");
        assert_eq!(&frame[8..12], &[0x0A, 0x10, 0x01, 0x00]);
    }
}
