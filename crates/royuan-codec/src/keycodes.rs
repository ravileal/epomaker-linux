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
//! Three tables in the vendor bundle, all transcribed without renaming values:
//!
//! * `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:45` — the
//!   rongyuan keyboard driver's `s0` map, 118 entries of `name: [tag, b1, b2,
//!   b3]`. This is the table the gen2 writer (`_setKeyConfig`, opcode `0x0A`)
//!   puts in a keymap slot, so its byte order is the wire order.
//! * `re/vendor/bundle.pretty.js:39173` — the hub's `Ib` catalog, 177 entries
//!   with `tableCode`/`keyType`/`bytes`. It supplies the mouse-button codes
//!   (`0xF0..0xF5`) and the microphone toggle that `s0` omits, plus the keys
//!   only this catalog names: `AI` (`:40044`), `Player` (`:39876`), `Zoom +` /
//!   `Zoom -` (`:39948`, `:39954`) and `LED Effect` (`:40152`).
//! * `re/vendor/bundle.pretty.js:72328` — the hub's `mk` mouse catalog (the
//!   `Click Plus` keymap table at `:72880` uses the same codes): `DPI Loop`,
//!   `DPI +` and `DPI -` are the `0x14` group (`:72329`, `:72335`, `:72341`).
//!   `ch585_codec::buttons::ButtonFunction::{DpiCycle,DpiUp,DpiDown}` is the
//!   owner of that group on the mouse `SET_BUTTON` path; this table only names
//!   the same four bytes so a dump can be read back by name.
//! * The same `Ib` catalog's `keyType: H.EXTENDED` rows
//!   (`re/vendor/bundle.pretty.js:39461-39809`), 57 keys that `s0` does not
//!   name: Enter, Esc, Backspace, Tab, Space, Caps Lock, F1-F12, Print,
//!   Scroll Lock, Pause, Insert/Home/PgUp/Del/End/PgDn, the four arrows, the
//!   numeric keypad block, Menu and the eight modifier keys. Each entry below
//!   carries its own `bundle.pretty.js:<line>` comment.
//!
//! Every `bytes` value below is the literal from one of those tables. The
//! table code (`tableCode` in the hub) is `tag << 24 | b1 << 16 | b2 << 8 | b3`
//! and is exposed as [`Keycode::value`].
//!
//! # Type tags and their ranges
//!
//! | tag | category | payload | range accepted here |
//! |---|---|---|---|
//! | `0x00` | [`Category::Hid`] | HID usage, or a 2–3 usage combo | usage `0x04..=0xE7` |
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
//! | `0x14` | [`Category::Mouse`] | mouse DPI (loop / + / −) | `0x00..=0x02` |
//!
//! A tag outside that set, or a payload outside its row, is refused with
//! [`KeycodeError`]; nothing is rounded or clamped. `[0, 0, 0, 0]` is the dead
//! key and is accepted by [`validate`] but is not a named entry.
//!
//! # What the table deliberately does not contain
//!
//! `枪械切换加` / `枪械切换减` / `枪械切换(循环)` — "switch to the next, previous
//! or cycled weapon" — are **not** keycodes and are not in [`KEYCODES`]. They
//! live in the vendor's *function* table (`Bk`, `re/analysis/js/index.beauty.js`
//! `:10404-:10406`), which the keymapper writes through its `ConfigFunction`
//! branch (`:98870`, `const a = gK(!1)`), and their first byte is `22` (`0x16`):
//!
//! | vendor name | slot | evidence |
//! |---|---|---|
//! | `枪械切换加` | `[0x16, 0x01, 0x00, 0x00]` | `index.beauty.js:10404` |
//! | `枪械切换减` | `[0x16, 0x02, 0x00, 0x00]` | `index.beauty.js:10405` |
//! | `枪械切换(循环)` | `[0x16, 0x03, 0x00, 0x00]` | `index.beauty.js:10406` |
//!
//! `0x16` is the keymapper's button-function group: byte 1 is the method and
//! byte 2 the gun slot. Recoil uses methods 4/6/7 with a gun in 0..=15
//! (`:98927`), the three entries above use 1/2/3 with a zero payload, and
//! SnapKey shares the tag with a real keycode in byte 2 (`:98830`). They are
//! offered by the mouse remap page only when the model declares
//! `other.hasRecoilControl` (`index.beauty.js:19051`, `:20132`, `:20520`,
//! `:22225`), so the owner of the wire model is the mouse codec
//! (`ch585_codec::buttons::ButtonFunction::GunSwitch`), not this table.
//! [`FUNCTION_ONLY`] names them here so a name lookup can say "this is a button
//! function, not a keycode" instead of "unknown keycode", and the bytes survive
//! unchanged as [`KeySlot::Raw`] because [`KeySlot::decode`] only types `0x16`
//! when byte 2 holds a real keycode.
//!
//! # Vocabularies this table refuses on purpose
//!
//! Four groups of vendor names are real but do not belong in a 4-byte keymap
//! slot of *this* family; each is refused with the file:line that proves it.
//!
//! * **Layer switches** — `Switch to layer 1..4` = `[8, 0, 4, 0..=3]`
//!   (`bundle.pretty.js:40218-40236`). They validate, but they are the TGL
//!   descriptor's own bytes, so they live in [`AdvancedKey::Tgl`] and are not
//!   duplicated here.
//! * **The hub's `FUNC` tag (`13`)** — `Matrix Screen Effect`, `Ctrl/Caps Swap`,
//!   `Driver Lock`, `Arrow Swap`, `Enter/Arrow Swap`, `Lock All Keys`,
//!   `PageUp/PageDown Lock`, `CMD Lock`, `Numpad/Fn Toggle` and the other ~230
//!   rows of `bundle.pretty.js:85106-86486` are `[13, 0, 0, n]`. In the hub's
//!   own type enum `13` is `FUNC` (`bundle.pretty.js:84009`), but in this
//!   crate's byte-0 space `0x0D` is lighting: writing `[13, 0, 0, 40]` into a
//!   gen2 slot sets lighting code 0, not "matrix screen effect". They are a
//!   hub-family vocabulary (`X = FUNC`), not gen2 keycodes, so they stay out.
//! * **The mouse `keyFunc` space (`0xFF`)** — the CH585 remap screen encodes a
//!   shortcut as `[255, 0, code_lo, code_hi]` (`bundle.pretty.js:81578`,
//!   `AN(...)`); that is a `SET_BUTTON` body with a 16-bit function number, not
//!   a keycode. `ch585_codec::buttons::ButtonFunction` owns it.
//! * **`homeFolder` / `Folder`** — `huafenda.fnDefaults.displayText.homeFolder`
//!   (`bundle.pretty.js:87024`) is the *label* the vendor prints on F1 in one
//!   model's Fn-default preset; the preset carries no byte value of its own, so
//!   there is nothing to name. The nearest wire codes are already here
//!   (`My computer`, `WWW Home`).
//!
//! The `0x0E` connection codes are the one place where the two vendor tables
//! disagree: `Ib` says `24G Device = [14, 0, 0, 0]` (`:40092`) while the gen2
//! driver's `s0` says the same bytes are `BLUETOOTH1` and puts 2.4G at
//! `[14, 0, 5, 0]`. The gen2 writer is the one that goes to this crate's wire,
//! so `s0` wins and the `Ib` numbering is not transcribed.
//!
//! # Advanced key vocabulary
//!
//! The vendor's "Advanced Key Settings" page is a second, *parameterised*
//! vocabulary: DKS, MT and TGL carry a layer, a time window and/or a target
//! keycode, so they are not table entries — they are descriptors that fill one
//! 4-byte slot. They live in [`AdvancedKey`], next to (not inside) [`KEYCODES`].
//!
//! Where each piece comes from:
//!
//! * The page numbers are the hub's unified keymap encoder: `_F` gives
//!   `DKS: 8, MT: 9, TGL: 10` (`re/vendor/bundle.pretty.js:101200-101202`) and
//!   `vF` writes `[page, param1, param2, param3]` into the slot
//!   (`re/vendor/bundle.pretty.js:101208-101240`; DKS at `:101232`, TGL at
//!   `:101236`, MT/CB/MPT at `:101230`).
//! * MT's third parameter is the hold time in **10 ms units**:
//!   `params: [holdAction, clickAction, max(1, round(holdTime / 10))]`
//!   (`re/vendor/bundle.pretty.js:98578`) and read back as `param3 * 10`
//!   (`:97818`). The vendor's UI range is 10..=1000 ms
//!   (`holdTimeMin: 10, holdTimeMax: 1e3`, `:23263-23264`), default 400 ms
//!   (`:23238`).
//! * The layer field is the hub's four layer-switch keycodes
//!   `Switch to layer 1..4` = `[8, 0, 4, 0..=3]`
//!   (`re/vendor/bundle.pretty.js:40216-40240`), i.e. a 0-based layer index
//!   0..=3. TGL is that keycode verbatim.
//! * `Fn Lock` is `[10, 13, 0, 0]` and `Restore Key` is the vendor's `Reset`
//!   keycode `[10, 2, 0, 0]` (`re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:45`,
//!   the driver's `s0` map; `re/vendor/bundle.pretty.js:39973` for `Reset`;
//!   the `restoreKey` label is `re/vendor/bundle.pretty.js:6159`).
//! * `System Key` is the `0x02` family `[0x02, 0x81..=0x83]`
//!   (`systemKey` label `re/vendor/bundle.pretty.js:6168`) and an *extended*
//!   key is a HID usage the 191-entry table does not name: `[0x00, 0, usage, 0]`.
//!
//! ## Tag-space note
//!
//! The page numbers 8/9/10 are the vendor's, but in *this* crate's byte-0 tag
//! space they are already taken (`0x08` profile/layer switch, `0x09` macro
//! slot, `0x0A` special code — see `KeySlot::encode` in `keymap.rs`). The hub
//! resolves the clash per family (`resolveKeyType` falls back to `ZL[tag]`,
//! `re/vendor/bundle.pretty.js:106793`); this crate cannot, so DKS and MT are
//! written here under the two tags the gen2 table never assigns — `0x0B` and
//! `0x0C` — and the vendor page each one corresponds to is exposed in
//! [`ADVANCED_PAGES`]. TGL needs no alias: its vendor bytes `[8, 0, 4, layer]`
//! are already distinct from every `0x08` entry in [`KEYCODES`] (those carry a
//! non-zero byte 2 in 1..=4 and byte 3 == 0).
//!
//! Every [`AdvancedKey::frame`] is a **dry run**, like [`Keycode::frame`];
//! no transport lives in this crate.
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
    /// `0x01` mouse buttons, `0x04` wheel emulation and `0x14` the DPI group.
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
            Category::Hid => "tag 0x00, usage 0x04-0xE7 (combos: 2-3 usages in b1-b3)",
            Category::System => "tag 0x02, code 0x81-0x83",
            Category::Consumer => "tag 0x03, usage 0x0001-0x03FF",
            Category::Mouse => {
                "tag 0x01 buttons 0xF0-0xF5 (arg 0/1/0xFF); tag 0x04 wheel 0x01-0x04; \
                 tag 0x14 DPI 0x00-0x02"
            }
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
            Category::Mouse => &[0x01, 0x04, 0x14],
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

    /// Where these four bytes travel, when byte 0 alone does not say it.
    ///
    /// The `0x14` mouse DPI group is a `SET_BUTTON` body (`ch585_codec::
    /// buttons::ButtonFunction`), not a keymap slot: a keyboard has no DPI
    /// stage to cycle. The CLI prints this line so a dry-run frame is not read
    /// as a claim that a keyboard accepts the code.
    pub fn wire_note(&self) -> Option<&'static str> {
        match self.tag() {
            // One line on purpose: the string is the whole answer.
            0x14 => Some("mouse DPI group: SET_BUTTON (opcode 0x00) body, not a keyboard keymap slot"),
            _ => None,
        }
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
pub static KEYCODES: [Keycode; 191] = [
    // Category::Hid — 60 entries (tag 0x00): the 57 `H.EXTENDED` text keys of
    // the hub's `Ib` catalog (bundle.pretty.js:39461-39809, one source line per
    // entry below), the two-usage Mac combo and the `Zoom ±` modifier combos
    // (`Ib:39948`, `:39954`).
    Keycode { name: "Enter", aliases: &["Return"], category: Category::Hid, bytes: [0x00, 0x00, 0x28, 0x00] }, // bundle.pretty.js:39479
    Keycode { name: "Esc", aliases: &["Escape"], category: Category::Hid, bytes: [0x00, 0x00, 0x29, 0x00] }, // bundle.pretty.js:39467
    Keycode { name: "⌫", aliases: &["Backspace", "Bksp"], category: Category::Hid, bytes: [0x00, 0x00, 0x2A, 0x00] }, // bundle.pretty.js:39485
    Keycode { name: "Tab", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x2B, 0x00] }, // bundle.pretty.js:39473
    Keycode { name: "Space", aliases: &["Spacebar"], category: Category::Hid, bytes: [0x00, 0x00, 0x2C, 0x00] }, // bundle.pretty.js:39491
    Keycode { name: "Caps Lock", aliases: &["CapsLock"], category: Category::Hid, bytes: [0x00, 0x00, 0x39, 0x00] }, // bundle.pretty.js:39497
    Keycode { name: "F1", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x3A, 0x00] }, // bundle.pretty.js:39611
    Keycode { name: "F2", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x3B, 0x00] }, // bundle.pretty.js:39617
    Keycode { name: "F3", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x3C, 0x00] }, // bundle.pretty.js:39623
    Keycode { name: "F4", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x3D, 0x00] }, // bundle.pretty.js:39629
    Keycode { name: "F5", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x3E, 0x00] }, // bundle.pretty.js:39635
    Keycode { name: "F6", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x3F, 0x00] }, // bundle.pretty.js:39641
    Keycode { name: "F7", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x40, 0x00] }, // bundle.pretty.js:39647
    Keycode { name: "F8", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x41, 0x00] }, // bundle.pretty.js:39653
    Keycode { name: "F9", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x42, 0x00] }, // bundle.pretty.js:39659
    Keycode { name: "F10", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x43, 0x00] }, // bundle.pretty.js:39665
    Keycode { name: "F11", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x44, 0x00] }, // bundle.pretty.js:39671
    Keycode { name: "F12", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x45, 0x00] }, // bundle.pretty.js:39677
    Keycode { name: "Print", aliases: &["Print Screen", "PrtSc"], category: Category::Hid, bytes: [0x00, 0x00, 0x46, 0x00] }, // bundle.pretty.js:39509
    Keycode { name: "Scroll Lock", aliases: &["ScrollLock", "ScrLk"], category: Category::Hid, bytes: [0x00, 0x00, 0x47, 0x00] }, // bundle.pretty.js:39551
    Keycode { name: "Pause", aliases: &["Break"], category: Category::Hid, bytes: [0x00, 0x00, 0x48, 0x00] }, // bundle.pretty.js:39545
    Keycode { name: "Insert", aliases: &["Ins"], category: Category::Hid, bytes: [0x00, 0x00, 0x49, 0x00] }, // bundle.pretty.js:39539
    Keycode { name: "Home", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x4A, 0x00] }, // bundle.pretty.js:39503
    Keycode { name: "PgUp", aliases: &["Page Up", "PageUp"], category: Category::Hid, bytes: [0x00, 0x00, 0x4B, 0x00] }, // bundle.pretty.js:39515
    Keycode { name: "Del", aliases: &["Delete"], category: Category::Hid, bytes: [0x00, 0x00, 0x4C, 0x00] }, // bundle.pretty.js:39533
    Keycode { name: "End", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0x4D, 0x00] }, // bundle.pretty.js:39527
    Keycode { name: "PgDn", aliases: &["Page Down", "PageDown"], category: Category::Hid, bytes: [0x00, 0x00, 0x4E, 0x00] }, // bundle.pretty.js:39521
    Keycode { name: "→", aliases: &["Arrow Right", "Right"], category: Category::Hid, bytes: [0x00, 0x00, 0x4F, 0x00] }, // bundle.pretty.js:39701
    Keycode { name: "←", aliases: &["Arrow Left", "Left"], category: Category::Hid, bytes: [0x00, 0x00, 0x50, 0x00] }, // bundle.pretty.js:39683
    Keycode { name: "↓", aliases: &["Arrow Down", "Down"], category: Category::Hid, bytes: [0x00, 0x00, 0x51, 0x00] }, // bundle.pretty.js:39689
    Keycode { name: "↑", aliases: &["Arrow Up", "Up"], category: Category::Hid, bytes: [0x00, 0x00, 0x52, 0x00] }, // bundle.pretty.js:39695
    Keycode { name: "Num Lock", aliases: &["NumLock"], category: Category::Hid, bytes: [0x00, 0x00, 0x53, 0x00] }, // bundle.pretty.js:39803
    Keycode { name: "/", aliases: &["Numpad /"], category: Category::Hid, bytes: [0x00, 0x00, 0x54, 0x00] }, // bundle.pretty.js:39773
    Keycode { name: "*", aliases: &["Numpad *"], category: Category::Hid, bytes: [0x00, 0x00, 0x55, 0x00] }, // bundle.pretty.js:39779
    Keycode { name: "-", aliases: &["Numpad -"], category: Category::Hid, bytes: [0x00, 0x00, 0x56, 0x00] }, // bundle.pretty.js:39785
    Keycode { name: "+", aliases: &["Numpad +"], category: Category::Hid, bytes: [0x00, 0x00, 0x57, 0x00] }, // bundle.pretty.js:39791
    Keycode { name: "Num Enter", aliases: &["Numpad Enter", "NumEnter"], category: Category::Hid, bytes: [0x00, 0x00, 0x58, 0x00] }, // bundle.pretty.js:39797
    Keycode { name: "1", aliases: &["Numpad 1"], category: Category::Hid, bytes: [0x00, 0x00, 0x59, 0x00] }, // bundle.pretty.js:39713
    Keycode { name: "2", aliases: &["Numpad 2"], category: Category::Hid, bytes: [0x00, 0x00, 0x5A, 0x00] }, // bundle.pretty.js:39719
    Keycode { name: "3", aliases: &["Numpad 3"], category: Category::Hid, bytes: [0x00, 0x00, 0x5B, 0x00] }, // bundle.pretty.js:39725
    Keycode { name: "4", aliases: &["Numpad 4"], category: Category::Hid, bytes: [0x00, 0x00, 0x5C, 0x00] }, // bundle.pretty.js:39731
    Keycode { name: "5", aliases: &["Numpad 5"], category: Category::Hid, bytes: [0x00, 0x00, 0x5D, 0x00] }, // bundle.pretty.js:39737
    Keycode { name: "6", aliases: &["Numpad 6"], category: Category::Hid, bytes: [0x00, 0x00, 0x5E, 0x00] }, // bundle.pretty.js:39743
    Keycode { name: "7", aliases: &["Numpad 7"], category: Category::Hid, bytes: [0x00, 0x00, 0x5F, 0x00] }, // bundle.pretty.js:39749
    Keycode { name: "8", aliases: &["Numpad 8"], category: Category::Hid, bytes: [0x00, 0x00, 0x60, 0x00] }, // bundle.pretty.js:39755
    Keycode { name: "9", aliases: &["Numpad 9"], category: Category::Hid, bytes: [0x00, 0x00, 0x61, 0x00] }, // bundle.pretty.js:39761
    Keycode { name: "0", aliases: &["Numpad 0"], category: Category::Hid, bytes: [0x00, 0x00, 0x62, 0x00] }, // bundle.pretty.js:39707
    Keycode { name: ".", aliases: &["Numpad ."], category: Category::Hid, bytes: [0x00, 0x00, 0x63, 0x00] }, // bundle.pretty.js:39767
    Keycode { name: "Menu", aliases: &["Application", "Context Menu"], category: Category::Hid, bytes: [0x00, 0x00, 0x65, 0x00] }, // bundle.pretty.js:39557
    Keycode { name: "L-Ctrl", aliases: &["Left Ctrl", "LCtrl"], category: Category::Hid, bytes: [0x00, 0x00, 0xE0, 0x00] }, // bundle.pretty.js:39563
    Keycode { name: "L-Shift", aliases: &["Left Shift", "LShift"], category: Category::Hid, bytes: [0x00, 0x00, 0xE1, 0x00] }, // bundle.pretty.js:39569
    Keycode { name: "L-Alt", aliases: &["Left Alt", "LAlt"], category: Category::Hid, bytes: [0x00, 0x00, 0xE2, 0x00] }, // bundle.pretty.js:39575
    Keycode { name: "Win", aliases: &["LGui", "Left Win"], category: Category::Hid, bytes: [0x00, 0x00, 0xE3, 0x00] }, // bundle.pretty.js:39581
    Keycode { name: "R-Ctrl", aliases: &["Right Ctrl", "RCtrl"], category: Category::Hid, bytes: [0x00, 0x00, 0xE4, 0x00] }, // bundle.pretty.js:39587
    Keycode { name: "R-Shift", aliases: &["Right Shift", "RShift"], category: Category::Hid, bytes: [0x00, 0x00, 0xE5, 0x00] }, // bundle.pretty.js:39593
    Keycode { name: "R-Alt", aliases: &["Right Alt", "RAlt"], category: Category::Hid, bytes: [0x00, 0x00, 0xE6, 0x00] }, // bundle.pretty.js:39599
    Keycode { name: "R-Win", aliases: &["RGui", "Right Win"], category: Category::Hid, bytes: [0x00, 0x00, 0xE7, 0x00] }, // bundle.pretty.js:39605
    Keycode { name: "Mission Control (Mac)", aliases: &[], category: Category::Hid, bytes: [0x00, 0x00, 0xE0, 0x52] },
    // `Ib:39948` `Zoom +` = 放大, `Ib:39954` `Zoom -` = 缩小: L-Win (0xE3) in
    // byte 2 and the usage in byte 3, the same shape as Mission Control.
    Keycode { name: "Zoom +", aliases: &["Zoom In", "放大"], category: Category::Hid, bytes: [0x00, 0x00, 0xE3, 0x2E] }, // bundle.pretty.js:39948
    Keycode { name: "Zoom -", aliases: &["Zoom Out", "缩小"], category: Category::Hid, bytes: [0x00, 0x00, 0xE3, 0x2D] }, // bundle.pretty.js:39954
    // Category::System — 3 entries (tag 0x02)
    Keycode { name: "System Power", aliases: &["System power"], category: Category::System, bytes: [0x02, 0x81, 0x00, 0x00] },
    Keycode { name: "System Sleep", aliases: &["System sleep"], category: Category::System, bytes: [0x02, 0x82, 0x00, 0x00] },
    Keycode { name: "System Wake", aliases: &["System wake"], category: Category::System, bytes: [0x02, 0x83, 0x00, 0x00] },
    // Category::Consumer — 23 entries (tag 0x03)
    Keycode { name: "Calculator", aliases: &["计算器"], category: Category::Consumer, bytes: [0x03, 0x00, 0x92, 0x01] },
    Keycode { name: "Launchpad", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0xA0, 0x02] },
    Keycode { name: "Mail", aliases: &["Email", "邮件"], category: Category::Consumer, bytes: [0x03, 0x00, 0x8A, 0x01] },
    // Two distinct consumer usages behind two distinct names: `Player` is
    // `0x0183` (Ib:39876, the CH585 `Media Player` row too), `Media Select` is
    // `0x0283` (s0). The old `Media Player`/`Player` aliases on `Media Select`
    // pointed 0x0183 names at the 0x0283 bytes and are gone.
    Keycode { name: "Media Player", aliases: &["Player", "播放器"], category: Category::Consumer, bytes: [0x03, 0x00, 0x83, 0x01] }, // bundle.pretty.js:39876
    Keycode { name: "Media Select", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0x83, 0x02] },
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
    Keycode { name: "WWW Home", aliases: &["Browser Home", "主页"], category: Category::Consumer, bytes: [0x03, 0x00, 0x23, 0x02] },
    Keycode { name: "WWW Refresh", aliases: &["Refresh", "刷新"], category: Category::Consumer, bytes: [0x03, 0x00, 0x27, 0x02] },
    Keycode { name: "WWW Search", aliases: &["Search", "搜索"], category: Category::Consumer, bytes: [0x03, 0x00, 0x21, 0x02] },
    Keycode { name: "WWW Stop", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0x26, 0x02] },
    Keycode { name: "Lightness Dec", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0x70, 0x00] },
    Keycode { name: "Lightness Inc", aliases: &[], category: Category::Consumer, bytes: [0x03, 0x00, 0x6F, 0x00] },
    Keycode { name: "TasksWindows", aliases: &["Task View"], category: Category::Consumer, bytes: [0x03, 0x00, 0x9F, 0x02] },
    // Category::Mouse — 14 entries (tags 0x01, 0x04 and 0x14)
    // The `0x14` DPI group (`bundle.pretty.js:72329`, `:72335`, `:72341`): the
    // Click Plus keymap table uses these tableCodes (`:73001`, `:73010`) and
    // `ch585_codec::buttons::ButtonFunction` writes the same bytes in
    // `SET_BUTTON`. `鼠标Dpi` is that switch's Chinese label (`Mouse Dpi` in
    // 5789724e.js) and is the cycle, not a fourth code.
    Keycode { name: "DPI Loop", aliases: &["DPI cycle", "Mouse Dpi", "鼠标Dpi", "DPI 循环"], category: Category::Mouse, bytes: [0x14, 0x00, 0x00, 0x00] }, // bundle.pretty.js:72329
    Keycode { name: "DPI +", aliases: &["DPI 加"], category: Category::Mouse, bytes: [0x14, 0x00, 0x01, 0x00] }, // bundle.pretty.js:72335
    Keycode { name: "DPI -", aliases: &["DPI 减"], category: Category::Mouse, bytes: [0x14, 0x00, 0x02, 0x00] }, // bundle.pretty.js:72341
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
    // Category::Firmware — 91 entries (tags 0x05, 0x06, 0x08, 0x0A, 0x0D, 0x0E, 0x12, 0x13)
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
    // `Ib:40044` — the official `KEYCODE_AI` (`AI 键`). It sits at 0x18, the top
    // of the 0x0A range `validate` already accepted, so this only names it.
    Keycode { name: "AI", aliases: &["AI key", "AI 键"], category: Category::Firmware, bytes: [0x0A, 0x18, 0x00, 0x00] }, // bundle.pretty.js:40044
    Keycode { name: "LED Toggle (lighting)", aliases: &[], category: Category::Firmware, bytes: [0x0D, 0x00, 0x00, 0x00] },
    // `Ib:40152` `LED Effect` = 效果灯 (lighting code 9); `s0` stops at 8, so
    // this one comes from the hub catalog only.
    Keycode { name: "LED Effect", aliases: &["灯效"], category: Category::Firmware, bytes: [0x0D, 0x09, 0x00, 0x00] }, // bundle.pretty.js:40152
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

    /// The name exists in the vendor's *function* table, not in [`KEYCODES`]:
    /// it is the method byte of a `0x16` button function. Carries the slot so
    /// the caller can print the wire value instead of guessing.
    #[error(
        "`{name}` is not a keycode: it is a button function (type 22), slot [{b1:#04x}, {b2:#04x}, \
         {b3:#04x}, {b4:#04x}] from {origin}; bind it with the remap path, not the keymap table"
    )]
    NotAKeycode {
        name: String,
        b1: u8,
        b2: u8,
        b3: u8,
        b4: u8,
        origin: &'static str,
    },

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

    /// A parameter of an [`AdvancedKey`] fell outside the vendor's range.
    #[error("advanced key field `{field}` = {value} is outside {range}")]
    AdvancedOutOfRange {
        field: &'static str,
        value: u32,
        range: &'static str,
    },

    /// A keycode whose 4-byte value cannot fit in a one-byte target field.
    #[error(
        "keycode `{0}` cannot be an advanced-key target: it needs one byte (HID usage, \
         system code 0x81-0x83 or special code 0x01-0x18)"
    )]
    UnrepresentableTarget(&'static str),

    /// Bytes that are not any [`AdvancedKey`] layout.
    #[error(
        "slot [{tag:#04x}, {b1:#04x}, {b2:#04x}, {b3:#04x}] is not an advanced key"
    )]
    UnknownAdvancedSlot { tag: u8, b1: u8, b2: u8, b3: u8 },

    /// A `kind:params` text spec the CLI could not parse.
    #[error(
        "invalid advanced key spec `{0}`: expected dks:L:T:M, mt:L:T:M, tgl:L, \
         fn-lock, restore-key, system-key:CODE or extended:USAGE"
    )]
    BadAdvancedSpec(String),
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
    if let Some(keycode) = KEYCODES.iter().find(|keycode| {
        normalize(keycode.name) == wanted
            || keycode.aliases.iter().any(|alias| normalize(alias) == wanted)
    }) {
        return Ok(keycode);
    }
    // A name that only exists in the vendor's function table is not "unknown":
    // it is a `0x16` button function and the error says so with its bytes.
    if let Some(function) = function_only(name) {
        let [b1, b2, b3, b4] = function.bytes;
        return Err(KeycodeError::NotAKeycode {
            name: function.name.to_string(),
            b1,
            b2,
            b3,
            b4,
            origin: function.source,
        });
    }
    Err(KeycodeError::UnknownName(name.to_string()))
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

/// A vendor name that is a *button function*, never a keycode.
///
/// The four bytes are the whole slot: `[0x16, method, gun, 0x00]`. The vendor's
/// remap page writes them through `ConfigFunction` (`index.beauty.js:98870`,
/// `gK(!1)`), the same table [`KEYCODES`] comes from but a different branch:
/// these names never appear among the 191 keycodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FunctionOnly {
    /// Vendor spelling, parentheses included (`枪械切换(循环)`).
    pub name: &'static str,
    /// Extra spellings the vendor UI or our CLI accepts for the same slot.
    pub aliases: &'static [&'static str],
    /// The complete 4-byte slot value, byte for byte from the bundle.
    pub bytes: [u8; 4],
    /// The token `epomaker mouse remap --set N=…` accepts for it.
    pub remap: &'static str,
    /// bundle file and line the bytes come from.
    pub source: &'static str,
}

impl FunctionOnly {
    /// The keymapper group every entry here belongs to: `22` (`0x16`).
    pub const GENERAL_TAG: u8 = 0x16;

    /// What the value is, for a report: "button function type 22".
    pub fn family(&self) -> &'static str {
        "button function type 22 (0x16)"
    }

    /// The method byte the vendor keys on (byte 1).
    pub fn method(&self) -> u8 {
        self.bytes[1]
    }
}

/// Function-table names that are not keycodes — only as many as the bundle
/// proves, each with its own file:line.
///
/// Source: `Bk` in `re/analysis/js/index.beauty.js:10404-10406`. Recoil
/// (`压枪`, methods 4/6/7 with a gun slot) is *not* listed here: it is modelled
/// with its gun index by `ch585_codec::buttons::ButtonFunction::Recoil`, and
/// copying it into a 4-entry table would lose the payload.
pub const FUNCTION_ONLY: [FunctionOnly; 3] = [
    FunctionOnly {
        name: "枪械切换加",
        aliases: &[
            "枪械切换+",
            "gun+",
            "gun-plus",
            "gun-switch+",
            "arma+",
            "arma-mais",
        ],
        bytes: [0x16, 0x01, 0x00, 0x00],
        remap: "gun+",
        source: "index.beauty.js:10404",
    },
    FunctionOnly {
        name: "枪械切换减",
        aliases: &[
            "枪械切换-",
            "gun-",
            "gun-minus",
            "gun-switch-",
            "arma-",
            "arma-menos",
        ],
        bytes: [0x16, 0x02, 0x00, 0x00],
        remap: "gun-",
        source: "index.beauty.js:10405",
    },
    FunctionOnly {
        name: "枪械切换(循环)",
        aliases: &[
            "枪械切换循环",
            "枪械切换（循环）",
            "gun-loop",
            "gun-cycle",
            "gun-switch-loop",
            "arma-ciclo",
        ],
        bytes: [0x16, 0x03, 0x00, 0x00],
        remap: "gun-loop",
        source: "index.beauty.js:10406",
    },
];

/// Resolve a name that is a button function instead of a keycode.
///
/// Matching is the same as [`lookup`]: case, spaces and underscores are
/// ignored; signs and parentheses are not.
pub fn function_only(name: &str) -> Option<&'static FunctionOnly> {
    let wanted = normalize(name);
    if wanted.is_empty() {
        return None;
    }
    FUNCTION_ONLY.iter().find(|function| {
        normalize(function.name) == wanted
            || function.aliases.iter().any(|alias| normalize(alias) == wanted)
    })
}

/// Resolve a button-function slot value by its four bytes.
pub fn function_only_by_bytes(bytes: [u8; 4]) -> Option<&'static FunctionOnly> {
    FUNCTION_ONLY.iter().find(|function| function.bytes == bytes)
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
        // Plain HID usage, a 2–3 usage combo with contiguous payload bytes
        // (`[0, k1, k2, k3]`, the vendor's `configToMatrix` order), the legacy
        // two-usage slot `[0, k1, 0, k3]`, or a modifier byte in b2 plus the
        // usage in b3 (Ctrl+Up: 00 00 E0 52).
        0x00 => {
            let usage = |value: u8| (0x04..=0xE7).contains(&value);
            let single = b1 == 0 && b2 != 0 && b3 == 0 && usage(b2);
            let combo_contiguous =
                b1 != 0 && b2 != 0 && usage(b1) && usage(b2) && (b3 == 0 || usage(b3));
            let combo_legacy = b1 != 0 && b2 == 0 && b3 != 0 && usage(b1) && usage(b3);
            let modified = b1 == 0 && (0xE0..=0xE7).contains(&b2) && usage(b3);
            if single || combo_contiguous || combo_legacy || modified {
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
        // Mouse DPI group: `[0x14, 0x00, 0x00|0x01|0x02, 0x00]` — loop, +, −
        // (`bundle.pretty.js:72329-72341`).
        0x14 => {
            if b1 == 0 && b2 <= 0x02 && b3 == 0 {
                Ok(())
            } else {
                Err(out(bytes, "mouse DPI code 0x00-0x02"))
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

/// Byte-0 tag used for the DKS slot (vendor page `0x08`).
pub const ADVANCED_TAG_DKS: u8 = 0x0B;
/// Byte-0 tag used for the MT slot (vendor page `0x09`).
pub const ADVANCED_TAG_MT: u8 = 0x0C;
/// Byte-0 tag used for the TGL slot — the layer-switch keycode's own tag.
pub const ADVANCED_TAG_TGL: u8 = 0x08;

/// `(kind, byte-0 tag this crate writes, vendor page in the hub encoder)`.
///
/// The two numbers agree for TGL only; see the tag-space note in the module
/// docs. A writer that speaks the hub's page space translates with this table.
pub const ADVANCED_PAGES: [(&str, u8, u8); 3] = [
    ("dks", ADVANCED_TAG_DKS, 0x08),
    ("mt", ADVANCED_TAG_MT, 0x09),
    ("tgl", ADVANCED_TAG_TGL, 0x0A),
];

/// Lowest layer index an advanced key may name (the hub's `Switch to layer 1`).
pub const ADVANCED_LAYER_MIN: u8 = 0;
/// Highest layer index (the hub's `Switch to layer 4`).
pub const ADVANCED_LAYER_MAX: u8 = 3;

/// Shortest hold/tap window the vendor offers (`holdTimeMin: 10`).
pub const ADVANCED_TIME_MIN_MS: u16 = 10;
/// Longest hold/tap window (`holdTimeMax: 1e3`).
pub const ADVANCED_TIME_MAX_MS: u16 = 1000;
/// The wire unit of the time parameter: `max(1, round(ms / 10))`.
pub const ADVANCED_TIME_STEP_MS: u16 = 10;

const LAYER_RANGE: &str = "0-3";
const TIME_RANGE: &str = "10-1000 ms in steps of 10";
const TARGET_RANGE: &str = "0x01-0xE7 (special 0x01-0x18, HID usage 0x04-0xE7, system 0x81-0x83)";

/// The one-byte target of a DKS/MT action.
///
/// The vendor addresses an advanced key's action with a single byte
/// (`encodeAction`, `re/vendor/bundle.pretty.js:71367`; the layer keycode is
/// `LT(layer, basicKey)` with `basicKey` in the low byte, `:29890`). A target
/// is therefore accepted only when it collapses to one byte: a HID usage, a
/// system code or a special code.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Target(u8);

impl Target {
    /// No action bound.
    pub const NONE: Target = Target(0x00);

    /// The raw byte.
    pub fn code(self) -> u8 {
        self.0
    }

    pub fn is_none(self) -> bool {
        self.0 == 0
    }

    /// Accept any byte that can address one of the three one-byte spaces.
    ///
    /// Special codes run `0x01..=0x18` and HID usages `0x04..=0xE7`, so the
    /// union is the single range `0x01..=0xE7`; `0x00` is "no action" and
    /// `0xE8..=0xFF` addresses nothing.
    pub fn new(code: u8) -> Result<Target, KeycodeError> {
        if (0x01..=0xE7).contains(&code) {
            Ok(Target(code))
        } else {
            Err(KeycodeError::AdvancedOutOfRange {
                field: "target",
                value: u32::from(code),
                range: TARGET_RANGE,
            })
        }
    }

    /// A HID usage (`0x04..=0xE7`).
    pub fn hid(usage: u8) -> Result<Target, KeycodeError> {
        if (0x04..=0xE7).contains(&usage) {
            Ok(Target(usage))
        } else {
            Err(KeycodeError::AdvancedOutOfRange {
                field: "target",
                value: u32::from(usage),
                range: "HID usage 0x04-0xE7",
            })
        }
    }

    /// A system code (`0x81..=0x83`).
    pub fn system(code: u8) -> Result<Target, KeycodeError> {
        if (0x81..=0x83).contains(&code) {
            Ok(Target(code))
        } else {
            Err(KeycodeError::AdvancedOutOfRange {
                field: "target",
                value: u32::from(code),
                range: "system code 0x81-0x83",
            })
        }
    }

    /// A special code from the `0x0A` family (`0x01..=0x18`).
    pub fn special(code: u8) -> Result<Target, KeycodeError> {
        if (0x01..=0x18).contains(&code) {
            Ok(Target(code))
        } else {
            Err(KeycodeError::AdvancedOutOfRange {
                field: "target",
                value: u32::from(code),
                range: "special code 0x01-0x18",
            })
        }
    }

    /// The one-byte target of a named keycode, or a typed refusal.
    ///
    /// Only `[0x00, 0, usage, 0]`, `[0x02, code, 0, 0]` and `[0x0A, code, 0, 0]`
    /// collapse to a byte; a combo, a 16-bit consumer usage, a mouse button or
    /// an OLED class does not and is refused instead of being truncated.
    pub fn from_keycode(keycode: &Keycode) -> Result<Target, KeycodeError> {
        match keycode.bytes {
            [0x00, 0x00, usage, 0x00] => Target::hid(usage),
            [0x02, code, 0x00, 0x00] => Target::system(code),
            [0x0A, code, 0x00, 0x00] => Target::special(code),
            _ => Err(KeycodeError::UnrepresentableTarget(keycode.name)),
        }
    }

    /// The named keycode this byte addresses, if the table has one.
    pub fn keycode(self) -> Option<&'static Keycode> {
        KEYCODES.iter().find(|keycode| match keycode.bytes {
            [0x00, 0x00, usage, 0x00] => usage == self.0,
            [0x02, code, 0x00, 0x00] | [0x0A, code, 0x00, 0x00] => code == self.0,
            _ => false,
        })
    }
}

/// A parameterised key from the vendor's Advanced Key Settings page.
///
/// Each variant fills one 4-byte slot; [`AdvancedKey::encode`] is total for
/// in-range values and refuses everything else with [`KeycodeError`].
///
/// | variant | bytes | fields |
/// |---|---|---|
/// | [`AdvancedKey::Dks`] | `[0x0B, layer, target, ms/10]` | layer 0-3, target byte, 10-1000 ms |
/// | [`AdvancedKey::Mt`] | `[0x0C, layer, target, ms/10]` | layer 0-3, target byte, 10-1000 ms |
/// | [`AdvancedKey::Tgl`] | `[0x08, 0x00, 0x04, layer]` | layer 0-3 |
/// | [`AdvancedKey::FnLock`] | `[0x0A, 0x0D, 0x00, 0x00]` | — |
/// | [`AdvancedKey::RestoreKey`] | `[0x0A, 0x02, 0x00, 0x00]` | — |
/// | [`AdvancedKey::SystemKey`] | `[0x02, code, 0x00, 0x00]` | code 0x81-0x83 |
/// | [`AdvancedKey::Extended`] | `[0x00, 0x00, usage, 0x00]` | HID usage 0x04-0xE7 |
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub enum AdvancedKey {
    /// Dynamic Key Stroke, tap/hold double action: `target` fires on a tap and
    /// keeps firing on a hold longer than `window_ms`.
    Dks {
        layer: u8,
        target: Target,
        window_ms: u16,
    },
    /// Hold/tap: `target` fires on tap, the hold branch acts on `layer` after
    /// `hold_ms`.
    Mt {
        layer: u8,
        target: Target,
        hold_ms: u16,
    },
    /// Toggle layer `layer` — the vendor's `Switch to layer {layer+1}` keycode.
    Tgl { layer: u8 },
    /// `[0x0A, 0x0D, 0, 0]` — keep the Fn layer latched.
    FnLock,
    /// `[0x0A, 0x02, 0, 0]` — the vendor's `Reset` keycode, written by its
    /// Restore Key button.
    RestoreKey,
    /// `[0x02, 0x81..=0x83, 0, 0]` — power, sleep, wake.
    SystemKey { code: u8 },
    /// `[0x00, 0, usage, 0]` — a HID usage the 191-entry table does not name.
    Extended { usage: u8 },
}

impl AdvancedKey {
    pub fn kind(&self) -> &'static str {
        match self {
            AdvancedKey::Dks { .. } => "dks",
            AdvancedKey::Mt { .. } => "mt",
            AdvancedKey::Tgl { .. } => "tgl",
            AdvancedKey::FnLock => "fn-lock",
            AdvancedKey::RestoreKey => "restore-key",
            AdvancedKey::SystemKey { .. } => "system-key",
            AdvancedKey::Extended { .. } => "extended",
        }
    }

    /// The vendor page this slot belongs to (`0x08` DKS, `0x09` MT, `0x0A` TGL),
    /// or `None` for the four variants that are plain keycodes.
    pub fn vendor_page(&self) -> Option<u8> {
        match self {
            AdvancedKey::Dks { .. } => Some(0x08),
            AdvancedKey::Mt { .. } => Some(0x09),
            AdvancedKey::Tgl { .. } => Some(0x0A),
            _ => None,
        }
    }

    /// The four bytes of the keymap slot, refusing anything out of range.
    pub fn encode(&self) -> Result<[u8; 4], KeycodeError> {
        match *self {
            AdvancedKey::Dks {
                layer,
                target,
                window_ms,
            } => Ok([
                ADVANCED_TAG_DKS,
                check_layer(layer)?,
                check_target(target)?,
                check_time(window_ms, "window_ms")?,
            ]),
            AdvancedKey::Mt {
                layer,
                target,
                hold_ms,
            } => Ok([
                ADVANCED_TAG_MT,
                check_layer(layer)?,
                check_target(target)?,
                check_time(hold_ms, "hold_ms")?,
            ]),
            AdvancedKey::Tgl { layer } => {
                Ok([ADVANCED_TAG_TGL, 0x00, 0x04, check_layer(layer)?])
            }
            AdvancedKey::FnLock => Ok([0x0A, 0x0D, 0x00, 0x00]),
            AdvancedKey::RestoreKey => Ok([0x0A, 0x02, 0x00, 0x00]),
            AdvancedKey::SystemKey { code } => {
                Target::system(code)?;
                Ok([0x02, code, 0x00, 0x00])
            }
            AdvancedKey::Extended { usage } => {
                Target::hid(usage)?;
                Ok([0x00, 0x00, usage, 0x00])
            }
        }
    }

    /// Rebuild the descriptor from its slot bytes.
    pub fn decode(bytes: [u8; 4]) -> Result<AdvancedKey, KeycodeError> {
        let [tag, b1, b2, b3] = bytes;
        match (tag, b1, b2, b3) {
            (ADVANCED_TAG_DKS, layer, target, units) => Ok(AdvancedKey::Dks {
                layer: check_layer(layer)?,
                target: Target::new(target)?,
                window_ms: check_units(units, "window_ms")?,
            }),
            (ADVANCED_TAG_MT, layer, target, units) => Ok(AdvancedKey::Mt {
                layer: check_layer(layer)?,
                target: Target::new(target)?,
                hold_ms: check_units(units, "hold_ms")?,
            }),
            // The layer-switch keycode, and nothing else, uses byte 2 == 0x04
            // with byte 1 == 0 under tag 0x08.
            (0x08, 0x00, 0x04, layer) => Ok(AdvancedKey::Tgl {
                layer: check_layer(layer)?,
            }),
            (0x0A, 0x0D, 0x00, 0x00) => Ok(AdvancedKey::FnLock),
            (0x0A, 0x02, 0x00, 0x00) => Ok(AdvancedKey::RestoreKey),
            (0x02, code, 0x00, 0x00) => {
                Target::system(code)?;
                Ok(AdvancedKey::SystemKey { code })
            }
            (0x00, 0x00, usage, 0x00) => {
                Target::hid(usage)?;
                Ok(AdvancedKey::Extended { usage })
            }
            _ => Err(KeycodeError::UnknownAdvancedSlot { tag, b1, b2, b3 }),
        }
    }

    /// Human-readable parameter line for the CLI.
    pub fn detail(&self) -> String {
        match *self {
            AdvancedKey::Dks {
                layer,
                target,
                window_ms,
            } => format!("layer {layer}, target {:#04x}, window {window_ms} ms", target.code()),
            AdvancedKey::Mt {
                layer,
                target,
                hold_ms,
            } => format!("layer {layer}, target {:#04x}, hold {hold_ms} ms", target.code()),
            AdvancedKey::Tgl { layer } => format!("layer {layer}"),
            AdvancedKey::FnLock => "no parameters".to_string(),
            AdvancedKey::RestoreKey => "no parameters".to_string(),
            AdvancedKey::SystemKey { code } => format!("system code {code:#04x}"),
            AdvancedKey::Extended { usage } => format!("HID usage {usage:#04x}"),
        }
    }

    /// Build the single-slot write frame — dry-run only, no transport.
    ///
    /// Same header shape as [`Keycode::frame`]: `0x0A` on gen2, `0x13` on
    /// yc500, with the four slot bytes at offset 8.
    pub fn frame(
        &self,
        family: Family,
        profile: u8,
        slot: u8,
        os: Os,
        apply: bool,
    ) -> Result<Report, Error> {
        let bytes = self.encode().map_err(|error| Error::Refused(error.to_string()))?;
        match family {
            Family::Gen2 => encode_single_slot_gen2(profile, slot, os, apply, KeySlot::Raw(bytes)),
            Family::Yc500 => {
                encode_single_slot_yc500(crate::keymap::LayerKind::Base, profile, slot, KeySlot::Raw(bytes))
            }
        }
    }
}

fn check_layer(layer: u8) -> Result<u8, KeycodeError> {
    if (ADVANCED_LAYER_MIN..=ADVANCED_LAYER_MAX).contains(&layer) {
        Ok(layer)
    } else {
        Err(KeycodeError::AdvancedOutOfRange {
            field: "layer",
            value: u32::from(layer),
            range: LAYER_RANGE,
        })
    }
}

fn check_target(target: Target) -> Result<u8, KeycodeError> {
    if target.is_none() {
        return Err(KeycodeError::AdvancedOutOfRange {
            field: "target",
            value: 0,
            range: TARGET_RANGE,
        });
    }
    Target::new(target.code())?;
    Ok(target.code())
}

fn check_time(ms: u16, field: &'static str) -> Result<u8, KeycodeError> {
    if !(ADVANCED_TIME_MIN_MS..=ADVANCED_TIME_MAX_MS).contains(&ms)
        || ms % ADVANCED_TIME_STEP_MS != 0
    {
        return Err(KeycodeError::AdvancedOutOfRange {
            field,
            value: u32::from(ms),
            range: TIME_RANGE,
        });
    }
    Ok((ms / ADVANCED_TIME_STEP_MS) as u8)
}

fn check_units(units: u8, field: &'static str) -> Result<u16, KeycodeError> {
    let ms = u16::from(units) * ADVANCED_TIME_STEP_MS;
    check_time(ms, field)?;
    Ok(ms)
}

fn parse_number<T: std::str::FromStr>(text: &str) -> Option<T> {
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16)
            .ok()
            .and_then(|value| T::from_str(&value.to_string()).ok()),
        None => text.parse::<T>().ok(),
    }
}

impl std::str::FromStr for AdvancedKey {
    type Err = KeycodeError;

    /// `dks:LAYER:TARGET:MS`, `mt:LAYER:TARGET:MS`, `tgl:LAYER`,
    /// `fn-lock`, `restore-key`, `system-key:CODE`, `extended:USAGE`.
    /// Numbers accept `0x` prefixed hex.
    fn from_str(spec: &str) -> Result<Self, Self::Err> {
        let spec = spec.trim();
        let mut parts = spec.split(':');
        let head = parts.next().unwrap_or("").to_ascii_lowercase();
        let bad = || KeycodeError::BadAdvancedSpec(spec.to_string());
        let mut number = |what: &str| -> Result<u32, KeycodeError> {
            parts
                .next()
                .and_then(parse_number::<u32>)
                .ok_or_else(|| KeycodeError::BadAdvancedSpec(format!("{spec} (bad {what})")))
        };
        let key = match head.replace('_', "-").as_str() {
            "dks" => {
                let layer = u8::try_from(number("layer")?).map_err(|_| bad())?;
                let target = u8::try_from(number("target")?).map_err(|_| bad())?;
                let ms = u16::try_from(number("window_ms")?).map_err(|_| bad())?;
                AdvancedKey::Dks {
                    layer,
                    target: Target::new(target)?,
                    window_ms: ms,
                }
            }
            "mt" => {
                let layer = u8::try_from(number("layer")?).map_err(|_| bad())?;
                let target = u8::try_from(number("target")?).map_err(|_| bad())?;
                let ms = u16::try_from(number("hold_ms")?).map_err(|_| bad())?;
                AdvancedKey::Mt {
                    layer,
                    target: Target::new(target)?,
                    hold_ms: ms,
                }
            }
            "tgl" | "toggle" => {
                let layer = u8::try_from(number("layer")?).map_err(|_| bad())?;
                AdvancedKey::Tgl { layer }
            }
            "fn-lock" | "fnlock" => AdvancedKey::FnLock,
            "restore-key" | "restore" => AdvancedKey::RestoreKey,
            "system-key" | "system" => {
                let code = u8::try_from(number("code")?).map_err(|_| bad())?;
                AdvancedKey::SystemKey { code }
            }
            "extended" | "ext" => {
                let usage = u8::try_from(number("usage")?).map_err(|_| bad())?;
                AdvancedKey::Extended { usage }
            }
            _ => return Err(bad()),
        };
        if parts.next().is_some() {
            return Err(bad());
        }
        // Validate up front so `parse` and `encode` agree on what is accepted.
        key.encode()?;
        Ok(key)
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
        assert_eq!(KEYCODES.len(), 191);
        assert_eq!(by_category(Category::Hid).count(), 60);
        assert_eq!(by_category(Category::System).count(), 3);
        assert_eq!(by_category(Category::Consumer).count(), 23);
        assert_eq!(by_category(Category::Mouse).count(), 14);
        assert_eq!(by_category(Category::Firmware).count(), 91);
    }

    /// The eight entries added on top of the 183: the `0x14` DPI group, the
    /// official `AI` code, the `0x0183` media player, the two `Zoom ±` combos
    /// and lighting code 9. Each one round-trips by name, table code and bytes,
    /// validates, and builds a dry-run slot frame carrying the same four bytes.
    #[test]
    fn the_new_entries_round_trip_and_carry_their_bundle_bytes() {
        let cases: [(&str, [u8; 4], Category, &str); 8] = [
            ("DPI Loop", [0x14, 0x00, 0x00, 0x00], Category::Mouse, "bundle.pretty.js:72329"),
            ("DPI +", [0x14, 0x00, 0x01, 0x00], Category::Mouse, "bundle.pretty.js:72335"),
            ("DPI -", [0x14, 0x00, 0x02, 0x00], Category::Mouse, "bundle.pretty.js:72341"),
            ("AI", [0x0A, 0x18, 0x00, 0x00], Category::Firmware, "bundle.pretty.js:40044"),
            ("Media Player", [0x03, 0x00, 0x83, 0x01], Category::Consumer, "bundle.pretty.js:39876"),
            ("Zoom +", [0x00, 0x00, 0xE3, 0x2E], Category::Hid, "bundle.pretty.js:39948"),
            ("Zoom -", [0x00, 0x00, 0xE3, 0x2D], Category::Hid, "bundle.pretty.js:39954"),
            ("LED Effect", [0x0D, 0x09, 0x00, 0x00], Category::Firmware, "bundle.pretty.js:40152"),
        ];
        for (name, bytes, category, source) in cases {
            let keycode = lookup(name).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(keycode.bytes, bytes, "{name} ({source})");
            assert_eq!(keycode.category, category, "{name}");
            assert_eq!(keycode.encode(), bytes, "{name}");
            assert_eq!(keycode.slot(), KeySlot::Raw(bytes), "{name}");
            validate(bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(
                from_value(keycode.value()).expect("value resolves").name,
                keycode.name,
                "{name}"
            );
            assert_eq!(by_bytes(bytes).map(|k| k.name), Some(keycode.name), "{name}");
            for alias in keycode.aliases {
                assert_eq!(
                    lookup(alias).expect("alias resolves").name,
                    keycode.name,
                    "{name} alias {alias}"
                );
            }
            let frame = keycode
                .frame(Family::Gen2, 0, 21, Os::Win, true)
                .expect("frame");
            assert_eq!(&frame[8..12], &bytes, "{name} frame payload");
        }
    }

    /// `DPI Loop` is the cycle (`PM.DPI` subcode 0) and the Chinese `鼠标Dpi`
    /// label is that same function, not a fourth code — the CH585 remap list
    /// names 鼠标Dpi, DPI加 and DPI减 for exactly these three bytes.
    #[test]
    fn dpi_names_resolve_to_the_three_codes_and_nothing_else() {
        for name in ["DPI Loop", "DPI cycle", "Mouse Dpi", "鼠标Dpi", "dpi loop"] {
            assert_eq!(lookup(name).unwrap().bytes, [0x14, 0x00, 0x00, 0x00], "{name}");
        }
        assert_eq!(lookup("DPI +").unwrap().bytes, [0x14, 0x00, 0x01, 0x00]);
        assert_eq!(lookup("DPI加").unwrap().bytes, [0x14, 0x00, 0x01, 0x00]);
        assert_eq!(lookup("DPI -").unwrap().bytes, [0x14, 0x00, 0x02, 0x00]);
        assert_eq!(lookup("DPI减").unwrap().bytes, [0x14, 0x00, 0x02, 0x00]);
        // Three distinct slots, so no name shadows another.
        let unique: std::collections::HashSet<[u8; 4]> = by_category(Category::Mouse)
            .filter(|keycode| keycode.tag() == 0x14)
            .map(|keycode| keycode.bytes)
            .collect();
        assert_eq!(unique.len(), 3);
        // The 0x14 group is the one non-keymap slot the table names.
        for name in ["DPI Loop", "DPI +", "DPI -"] {
            assert!(lookup(name).unwrap().wire_note().is_some(), "{name}");
        }
        assert!(lookup("Fn").unwrap().wire_note().is_none());
    }

    /// The `0x14` DPI group: only `b2` 0..=2 with a zero `b1`/`b3`.
    #[test]
    fn dpi_range_boundaries() {
        for code in [0x00u8, 0x01, 0x02] {
            assert!(validate([0x14, 0x00, code, 0x00]).is_ok(), "{code:#04x}");
        }
        assert!(validate([0x14, 0x00, 0x03, 0x00]).is_err(), "max+1");
        assert!(validate([0x14, 0x01, 0x00, 0x00]).is_err(), "byte 1 must be zero");
        assert!(validate([0x14, 0x00, 0x00, 0x01]).is_err(), "byte 3 must be zero");
        match validate([0x14, 0x00, 0x03, 0x00]).unwrap_err() {
            KeycodeError::OutOfRange { tag: 0x14, reason, .. } => {
                assert_eq!(reason, "mouse DPI code 0x00-0x02")
            }
            other => panic!("{other:?}"),
        }
    }

    /// `Media Player` (0x0183) and `Media Select` (0x0283) are two values: the
    /// old `Media Player`/`Player` aliases on `Media Select` pointed a 0x0183
    /// name at 0x0283 bytes and had to go for the lookup to stay injective.
    #[test]
    fn media_player_and_media_select_are_not_aliases_of_each_other() {
        assert_eq!(lookup("Media Player").unwrap().bytes, [0x03, 0x00, 0x83, 0x01]);
        assert_eq!(lookup("Player").unwrap().bytes, [0x03, 0x00, 0x83, 0x01]);
        assert_eq!(lookup("Media Select").unwrap().bytes, [0x03, 0x00, 0x83, 0x02]);
        assert!(lookup("Media Select").unwrap().aliases.is_empty());
        assert_ne!(
            lookup("Media Player").unwrap().bytes,
            lookup("Media Select").unwrap().bytes
        );
    }

    /// The vendor i18n strings the coverage report matches on resolve without
    /// extra aliases, because [`lookup`] already ignores case and spaces.
    #[test]
    fn the_vendor_display_strings_of_the_fn_keys_resolve() {
        for (display, expected) in [
            ("Fn key matrix", "Fn KeyMatrix change"),
            ("Fn key swap", "Fn Key Swap"),
            ("Fn lock", "Fn Lock"),
            ("WASD swap", "WASD Change"),
        ] {
            assert_eq!(lookup(display).unwrap().name, expected, "{display}");
        }
        // The vendor's Fn-lock messages are UI text, not codes: no entry, and
        // the lookup must not invent one.
        for message in [
            "Fn key cannot be modified",
            "At least one key with Fn functionality must be retained",
        ] {
            assert!(
                matches!(lookup(message), Err(KeycodeError::UnknownName(_))),
                "{message}"
            );
        }
    }

    /// `枪械切换加/减/(循环)` are button functions, not keycodes: the 191-entry
    /// table keeps its size, the name lookup says *why*, and the slot survives
    /// as `Raw` so a keymap read never loses the bytes.
    #[test]
    fn weapon_switch_is_a_button_function_and_not_a_table_entry() {
        assert_eq!(FUNCTION_ONLY.len(), 3);
        for (index, function) in FUNCTION_ONLY.iter().enumerate() {
            // The table stays untouched: `0x16` is the button-function group.
            assert!(
                by_category(Category::Hid)
                    .chain(by_category(Category::System))
                    .chain(by_category(Category::Consumer))
                    .chain(by_category(Category::Mouse))
                    .chain(by_category(Category::Firmware))
                    .all(|keycode| keycode.bytes[0] != FunctionOnly::GENERAL_TAG),
                "no keycode may carry tag 0x16"
            );
            assert_eq!(by_bytes(function.bytes), None, "{}", function.name);
            assert_eq!(
                function.bytes[1],
                index as u8 + 1,
                "{}: method byte 1/2/3",
                function.name
            );
            assert_eq!(&function.bytes[2..], &[0x00, 0x00], "{}", function.name);
            assert_eq!(function.family(), "button function type 22 (0x16)");
            assert_eq!(function.method(), function.bytes[1]);

            // name -> error that names the function and carries the slot.
            let error = lookup(function.name).expect_err("not a keycode");
            match error {
                KeycodeError::NotAKeycode {
                    name,
                    b1,
                    b2,
                    b3,
                    b4,
                    origin,
                } => {
                    assert_eq!(name, function.name);
                    assert_eq!([b1, b2, b3, b4], function.bytes);
                    assert_eq!(origin, function.source);
                }
                other => panic!("{}: expected NotAKeycode, got {other:?}", function.name),
            }
            // bytes -> entry, and the keymap slot keeps them byte for byte.
            assert_eq!(function_only_by_bytes(function.bytes), Some(function));
            assert_eq!(KeySlot::decode(function.bytes), KeySlot::Raw(function.bytes));
            assert_eq!(KeySlot::Raw(function.bytes).encode(), function.bytes);
        }

        // The spellings the vendor UI and our CLI use must all resolve.
        for (name, expected) in [
            ("枪械切换加", "枪械切换加"),
            ("枪械切换加 ", "枪械切换加"),
            ("gun+", "枪械切换加"),
            ("gun-switch+", "枪械切换加"),
            ("枪械切换减", "枪械切换减"),
            ("gun-", "枪械切换减"),
            ("枪械切换(循环)", "枪械切换(循环)"),
            ("枪械切换（循环）", "枪械切换(循环)"),
            ("枪械切换循环", "枪械切换(循环)"),
            ("gun-loop", "枪械切换(循环)"),
        ] {
            let function = function_only(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(function.name, expected, "{name}");
        }
        // A name nobody documented stays a plain unknown name.
        assert_eq!(function_only("Hyper Key"), None);
        assert!(matches!(
            lookup("Hyper Key"),
            Err(KeycodeError::UnknownName(_))
        ));
    }

    /// The 57 `H.EXTENDED` keys added from `Ib` (bundle.pretty.js:39461-39809).
    /// Each one must resolve by name, by table code and by its four bytes, and
    /// every byte value must sit inside the HID usage range.
    #[test]
    fn extended_text_keys_round_trip_and_stay_in_range() {
        let names: [&str; 57] = [
            "Enter", "Esc", "⌫", "Tab", "Space", "Caps Lock", "F1", "F2", "F3", "F4",
            "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "Print", "Scroll Lock",
            "Pause", "Insert", "Home", "PgUp", "Del", "End", "PgDn", "→", "←", "↓", "↑",
            "Num Lock", "/", "*", "-", "+", "Num Enter", "1", "2", "3", "4", "5", "6",
            "7", "8", "9", "0", ".", "Menu", "L-Ctrl", "L-Shift", "L-Alt", "Win",
            "R-Ctrl", "R-Shift", "R-Alt", "R-Win",
        ];
        assert_eq!(names.len(), 57);
        for name in names {
            let keycode = lookup(name).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(keycode.category, Category::Hid, "{name}");
            assert_eq!(keycode.bytes[0], 0x00, "{name} tag");
            assert_eq!(keycode.bytes[1], 0x00, "{name} b1");
            assert_eq!(keycode.bytes[3], 0x00, "{name} b3");
            assert!(
                (0x04..=0xE7).contains(&keycode.bytes[2]),
                "{name} usage {:#04x}",
                keycode.bytes[2]
            );
            validate(keycode.bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(from_value(keycode.value()).expect("value").name, keycode.name);
            assert_eq!(by_bytes(keycode.encode()).map(|k| k.name), Some(keycode.name));
            assert_eq!(keycode.slot(), KeySlot::Raw(keycode.bytes));
        }
    }

    /// Boundary rows for the new text keys: the lowest usage in the batch
    /// (Enter, 0x28) and the highest (R-Win, 0xE7), plus the two usage values
    /// that are outside any HID keycode.
    #[test]
    fn extended_text_key_bounds_are_the_hid_usage_edges() {
        assert_eq!(lookup("Enter").unwrap().bytes, [0x00, 0x00, 0x28, 0x00]);
        assert_eq!(lookup("R-Win").unwrap().bytes, [0x00, 0x00, 0xE7, 0x00]);
        assert!(validate([0x00, 0x00, 0x04, 0x00]).is_ok(), "HID minimum");
        assert!(validate([0x00, 0x00, 0x03, 0x00]).is_err(), "below HID minimum");
        assert!(validate([0x00, 0x00, 0xE8, 0x00]).is_err(), "above HID maximum");
        // A usage with no named entry still validates but is not in the table.
        assert!(validate([0x00, 0x00, 0x64, 0x00]).is_ok(), "non-US backslash");
        assert!(by_bytes([0x00, 0x00, 0x64, 0x00]).is_none());
    }

    #[test]
    fn nonexistent_text_key_name_is_refused() {
        match lookup("Hyper Key") {
            Err(KeycodeError::UnknownName(name)) => assert_eq!(name, "Hyper Key"),
            other => panic!("expected UnknownName, got {other:?}"),
        }
        assert!(matches!(
            from_value(0x0000_0064),
            Err(KeycodeError::UnknownValue(0x0000_0064))
        ));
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
        // `0x14` left this list when the mouse DPI group moved in.
        for tag in [0x07u8, 0x0B, 0x0C, 0x0F, 0x10, 0x11, 0x15, 0x1F, 0xFF] {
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

    // ---- advanced key vocabulary ----

    fn out_of_range(error: KeycodeError) -> (&'static str, u32) {
        match error {
            KeycodeError::AdvancedOutOfRange { field, value, .. } => (field, value),
            other => panic!("expected AdvancedOutOfRange, got {other:?}"),
        }
    }

    #[test]
    fn advanced_layouts_are_exact() {
        let cases: [(AdvancedKey, [u8; 4]); 7] = [
            (
                AdvancedKey::Dks {
                    layer: 1,
                    target: Target::hid(0x52).unwrap(),
                    window_ms: 300,
                },
                [0x0B, 0x01, 0x52, 30],
            ),
            (
                AdvancedKey::Mt {
                    layer: 2,
                    target: Target::special(0x0D).unwrap(),
                    hold_ms: 400,
                },
                [0x0C, 0x02, 0x0D, 40],
            ),
            (AdvancedKey::Tgl { layer: 3 }, [0x08, 0x00, 0x04, 0x03]),
            (AdvancedKey::FnLock, [0x0A, 0x0D, 0x00, 0x00]),
            (AdvancedKey::RestoreKey, [0x0A, 0x02, 0x00, 0x00]),
            (AdvancedKey::SystemKey { code: 0x81 }, [0x02, 0x81, 0x00, 0x00]),
            (AdvancedKey::Extended { usage: 0x52 }, [0x00, 0x00, 0x52, 0x00]),
        ];
        for (key, bytes) in cases {
            assert_eq!(key.encode().expect("encode"), bytes, "{:?}", key.kind());
            assert_eq!(AdvancedKey::decode(bytes).expect("decode"), key);
        }
    }

    #[test]
    fn advanced_round_trips_on_the_boundaries() {
        for layer in [ADVANCED_LAYER_MIN, 1, 2, ADVANCED_LAYER_MAX] {
            let dks = AdvancedKey::Dks {
                layer,
                target: Target::hid(0x04).unwrap(),
                window_ms: ADVANCED_TIME_MIN_MS,
            };
            assert_eq!(AdvancedKey::decode(dks.encode().unwrap()).unwrap(), dks);

            let slow = AdvancedKey::Mt {
                layer,
                target: Target::hid(0xE7).unwrap(),
                hold_ms: ADVANCED_TIME_MAX_MS,
            };
            assert_eq!(AdvancedKey::decode(slow.encode().unwrap()).unwrap(), slow);

            let tgl = AdvancedKey::Tgl { layer };
            assert_eq!(AdvancedKey::decode(tgl.encode().unwrap()).unwrap(), tgl);
        }
        for usage in [0x04u8, 0x45, 0xE7] {
            let ext = AdvancedKey::Extended { usage };
            assert_eq!(AdvancedKey::decode(ext.encode().unwrap()).unwrap(), ext);
        }
        for code in [0x81u8, 0x82, 0x83] {
            let key = AdvancedKey::SystemKey { code };
            assert_eq!(AdvancedKey::decode(key.encode().unwrap()).unwrap(), key);
        }
    }

    #[test]
    fn advanced_layer_accepts_0_and_3_and_refuses_4() {
        let target = Target::hid(0x04).unwrap();
        for layer in [0u8, 3] {
            assert!(AdvancedKey::Dks {
                layer,
                target,
                window_ms: 100
            }
            .encode()
            .is_ok());
            assert!(AdvancedKey::Mt {
                layer,
                target,
                hold_ms: 100
            }
            .encode()
            .is_ok());
            assert!(AdvancedKey::Tgl { layer }.encode().is_ok());
        }
        let error = AdvancedKey::Tgl { layer: 4 }.encode().unwrap_err();
        assert_eq!(out_of_range(error), ("layer", 4));
        let error = AdvancedKey::Dks {
            layer: 4,
            target,
            window_ms: 100,
        }
        .encode()
        .unwrap_err();
        assert_eq!(out_of_range(error), ("layer", 4));
    }

    #[test]
    fn advanced_time_accepts_the_vendor_window_and_refuses_the_edges() {
        let target = Target::hid(0x04).unwrap();
        for ms in [10u16, 20, 500, 1000] {
            assert!(AdvancedKey::Mt {
                layer: 0,
                target,
                hold_ms: ms
            }
            .encode()
            .is_ok());
        }
        for (ms, field) in [(9u16, "hold_ms"), (1001, "hold_ms"), (0, "hold_ms"), (405, "hold_ms")] {
            let error = AdvancedKey::Mt {
                layer: 0,
                target,
                hold_ms: ms,
            }
            .encode()
            .unwrap_err();
            assert_eq!(out_of_range(error), (field, u32::from(ms)));
        }
        // DKS uses the same window and reports its own field name.
        let error = AdvancedKey::Dks {
            layer: 0,
            target,
            window_ms: 1001,
        }
        .encode()
        .unwrap_err();
        assert_eq!(out_of_range(error), ("window_ms", 1001));
        // The slot stores 10 ms units, so 1000 ms is the largest value that fits.
        assert_eq!(
            AdvancedKey::Mt {
                layer: 0,
                target,
                hold_ms: 1000
            }
            .encode()
            .unwrap()[3],
            100
        );
    }

    #[test]
    fn advanced_target_accepts_one_byte_spaces_and_refuses_the_gaps() {
        for bad in [0x00u8, 0xE8, 0xFF] {
            let error = Target::new(bad).unwrap_err();
            assert_eq!(out_of_range(error), ("target", u32::from(bad)));
        }
        for good in [0x01u8, 0x18, 0x19, 0x52, 0x80, 0x81, 0x83, 0xE7] {
            assert_eq!(Target::new(good).unwrap().code(), good);
        }
        // The space-specific constructors keep their own bounds.
        assert!(Target::hid(0x03).is_err());
        assert!(Target::system(0x80).is_err());
        assert!(Target::special(0x19).is_err());
        // `Target::NONE` is never a legal DKS/MT action.
        assert!(matches!(
            AdvancedKey::Dks {
                layer: 0,
                target: Target::NONE,
                window_ms: 100
            }
            .encode(),
            Err(KeycodeError::AdvancedOutOfRange { field: "target", .. })
        ));
        assert!(matches!(
            AdvancedKey::Mt {
                layer: 0,
                target: Target::NONE,
                hold_ms: 100
            }
            .encode(),
            Err(KeycodeError::AdvancedOutOfRange { field: "target", .. })
        ));
    }

    #[test]
    fn target_from_keycode_only_collapses_one_byte_keycodes() {
        assert_eq!(
            Target::from_keycode(lookup("Fn").unwrap()).unwrap().code(),
            0x01
        );
        assert_eq!(
            Target::from_keycode(lookup("System Wake").unwrap())
                .unwrap()
                .code(),
            0x83
        );
        assert_eq!(
            Target::from_keycode(lookup("Fn Lock").unwrap())
                .unwrap()
                .code(),
            0x0D
        );
        // A combo, a 16-bit consumer usage and a mouse button do not fit in one
        // byte and must be refused, not truncated.
        for name in ["Mission Control (Mac)", "Volume Up", "Mouse Left", "OLED_WHEEL"] {
            let keycode = lookup(name).unwrap();
            match Target::from_keycode(keycode) {
                Err(KeycodeError::UnrepresentableTarget(got)) => assert_eq!(got, name),
                other => panic!("{name} should not collapse: {other:?}"),
            }
        }
        assert_eq!(
            Target::special(0x0D).unwrap().keycode().map(|k| k.name),
            Some("Fn Lock")
        );
        assert_eq!(
            Target::system(0x82).unwrap().keycode().map(|k| k.name),
            Some("System Sleep")
        );
    }

    #[test]
    fn advanced_frame_is_the_single_slot_shape() {
        let key = AdvancedKey::Mt {
            layer: 1,
            target: Target::hid(0x52).unwrap(),
            hold_ms: 400,
        };
        let frame = key.frame(Family::Gen2, 0, 5, Os::Win, true).expect("frame");
        assert_eq!(frame[0], 0x0A, "SET_KEYMATRIX");
        assert_eq!(frame[1], 0, "profile");
        assert_eq!(frame[2], 5, "slot");
        assert_eq!(frame[5], 1, "apply");
        assert_eq!(&frame[8..12], &[0x0C, 0x01, 0x52, 40]);
        assert_eq!(hex(&frame[..8]), "0a 00 05 00 00 01 00 ef");

        let yc = key.frame(Family::Yc500, 0, 0, Os::Win, false).expect("frame");
        assert_eq!(yc[0], 0x13, "yc500 single-slot opcode");
        assert_eq!(&yc[8..12], &[0x0C, 0x01, 0x52, 40]);

        // A refused parameter never reaches the frame builder.
        let bad = AdvancedKey::Tgl { layer: 9 };
        assert!(bad.frame(Family::Gen2, 0, 0, Os::Win, true).is_err());
    }

    #[test]
    fn advanced_decode_refuses_foreign_slots() {
        for bytes in [
            [0x03, 0x00, 0xE9, 0x00], // consumer
            [0x0A, 0x01, 0x00, 0x00], // Fn, not Fn Lock
            [0x08, 0x00, 0x01, 0x00], // Profile+
            [0x0D, 0x00, 0x00, 0x00], // lighting
            [0x0B, 0x04, 0x52, 0x1E], // DKS with layer 4
            [0x02, 0x05, 0x00, 0x00], // tag 0x02 but not a system code
        ] {
            match AdvancedKey::decode(bytes) {
                Err(KeycodeError::UnknownAdvancedSlot { .. })
                | Err(KeycodeError::AdvancedOutOfRange { .. }) => {}
                other => panic!("{bytes:?} should not decode: {other:?}"),
            }
        }
    }

    #[test]
    fn advanced_spec_parses_the_cli_syntax() {
        use std::str::FromStr;
        assert_eq!(
            AdvancedKey::from_str("dks:1:0x52:300").unwrap(),
            AdvancedKey::Dks {
                layer: 1,
                target: Target::hid(0x52).unwrap(),
                window_ms: 300
            }
        );
        assert_eq!(
            AdvancedKey::from_str("mt:3:13:1000").unwrap(),
            AdvancedKey::Mt {
                layer: 3,
                target: Target::special(0x0D).unwrap(),
                hold_ms: 1000
            }
        );
        assert_eq!(
            AdvancedKey::from_str("TGL:2").unwrap(),
            AdvancedKey::Tgl { layer: 2 }
        );
        assert_eq!(
            AdvancedKey::from_str("fn_lock").unwrap(),
            AdvancedKey::FnLock
        );
        assert_eq!(
            AdvancedKey::from_str("restore-key").unwrap(),
            AdvancedKey::RestoreKey
        );
        assert_eq!(
            AdvancedKey::from_str("system:0x81").unwrap(),
            AdvancedKey::SystemKey { code: 0x81 }
        );
        assert_eq!(
            AdvancedKey::from_str("ext:0x52").unwrap(),
            AdvancedKey::Extended { usage: 0x52 }
        );

        for bad in [
            "",
            "dks:1:0x52",
            "dks:4:0x52:300",
            "mt:1:0x52:1001",
            "tgl:4",
            "system:0x80",
            "nope:1",
            "tgl:1:2",
        ] {
            assert!(
                AdvancedKey::from_str(bad).is_err(),
                "`{bad}` should not parse"
            );
        }
    }

    #[test]
    fn advanced_pages_match_the_vendor_encoder() {
        // `_F` / `vF`: DKS page 8, MT page 9, TGL page 10.
        assert_eq!(ADVANCED_PAGES, [("dks", 0x0B, 8), ("mt", 0x0C, 9), ("tgl", 0x08, 10)]);
        assert_eq!(AdvancedKey::FnLock.vendor_page(), None);
    }
}
