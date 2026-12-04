//! The keymap slot model and both families' bulk page writes.
//!
//! A layer is 128 slots of 4 bytes (512 bytes). Byte 0 of a slot is the type
//! tag; the meaning of bytes 1..3 depends on it. Which physical key owns which
//! slot is per board and is deliberately out of scope here — this module models
//! the *wire* value only.
//!
//! | tag | meaning | bytes 1..3 |
//! |---|---|---|
//! | `0x00` | HID usage | `[0, usage, 0]`; a combo stores 2–3 usages contiguously: `[0, k1, k2, k3]` |
//! | `0x01` | mouse button | button index |
//! | `0x03` | consumer usage | `[0, lo, hi]` |
//! | `0x09` | macro | `[mode, index, 0]` |
//! | `0x0A` | special | `[Fn 1, power save 12, Caps LED swap 17, 0]` |
//! | `0x16` | SnapKey member | `[group, keycode, 0]`; the two keys share `group` |
//! | `0x17` | MDS member | `[group, keycode, 0]`; same grouping as `0x16` |
//! | all zero | Fn layer: fall through to base; base layer: the key is dead |
//!
//! Tags `0x16`/`0x17` are the vendor's `ConfigSnap`/`ConfigMDS` slot values
//! (`index.e985458e.js`, beautified `re/analysis/js/index.beauty.js:98918` and
//! `:98921`). A binding is two slots sharing the group number — see
//! [`crate::snap_key`].
//!
//! # The write side, as the vendor builds it
//!
//! Every byte below comes from the app's own rongyuan-v1 driver
//! (`re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js`, the beautified mirror
//! of `app_v4/.../1ce4de03.js`); the full derivation is in
//! `re/analysis/keymap-write/REPORT.md`.
//!
//! * **Whole page** — `_setKeyConfig` (`:747-757`):
//!   `[0x0A, profile, 0xFF, page, len, last, os, ck]`, payload from byte 8,
//!   `ceil(512/56) = 10` pages, `last = 1` only on page 9.
//! * **One slot** — `setKeyConfigSimple` (`:654-662`): the *same* opcode
//!   `0x0A`, distinguished by byte 2 holding the slot instead of `0xFF`:
//!   `[0x0A, profile, slot, 0, 0, last, os, ck]`, value from byte 8.
//!   There is no `0x13` on this family: `0x13` is the single-slot opcode of the
//!   *other* variant, `vendor-a-keymapping-v2` (`bundle.pretty.js:44126`), whose
//!   read opcode is `0x89` — and `0x89` echoes on the HE65 V2.
//! * **Commit** — there is no commit frame. Byte 5 *is* the commit flag
//!   (`s[5] = r === n - 1 ? 1 : 0`, `:752`); after the last page the driver
//!   only sleeps (`vendorSleep()`, 100 ms, `index.e985458e.js` char 1714718).
//! * **Checksum** — byte 7, `0xFF - (sum of bytes 0..6)`, applied by
//!   `___encodeCmd` in `Bit7` mode (same slot as every read).
//! * **No `0xAA` prefix** — `___encodeCmd` prepends `0x55` only on Bluetooth
//!   (`this.CONNECT === "bt"`), never on USB.
//! * **Nothing before** — no `0x04` profile set, no session open: the profile
//!   is byte 1 of the frame. (`bundle.pretty.js:44895`'s profile transaction
//!   would send `0x84 → 0x04 → 0x84`, but `0x84` echoes on this board.)

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{frame_with, place_payload, Report, REPORT_LEN};
use crate::opcodes::{Family, Os};

/// Slots in one layer.
pub const SLOTS_PER_LAYER: usize = 128;
/// Bytes per slot.
pub const SLOT_LEN: usize = 4;
/// Bytes in a whole layer.
pub const LAYER_BYTES: usize = SLOTS_PER_LAYER * SLOT_LEN;
/// Bulk page payloads start at byte 8 of the report.
pub const BULK_OFFSET: usize = 8;
/// Payload bytes per bulk page.
pub const BULK_PAYLOAD: usize = REPORT_LEN - BULK_OFFSET;
/// yc500 sends 9 pages of 56 bytes = 504; slots 126..127 never transmit.
pub const YC500_BULK_PAGES: u8 = 9;
/// gen2 sends 10 pages; the last one carries the remaining 8 bytes.
pub const GEN2_BULK_PAGES: u8 = 10;
/// gen2 *reads* the same 512 bytes with a different page count: 8 whole
/// 64-byte reports (`GET_KEYMATRIX`, `for (let n = 0; n < 8; n++)`,
/// `read.rs`/`1ce4de03.js:647`), not the 10×56 of the write. A page here is a
/// report; a page there is a header plus payload.
pub const GEN2_READ_PAGES: u8 = 8;

/// Which of the two tables a page belongs to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayerKind {
    Base,
    Fn,
}

impl LayerKind {
    pub fn is_fn(self) -> bool {
        matches!(self, LayerKind::Fn)
    }
}

/// Macro slot trigger mode, byte 1 of a `0x09` slot.
///
/// Vendor labels (`index.beauty.js:17882-17891` `uiMacroTypeToMacroType` and
/// `:98758` `configToMatrix`):
///
/// | wire | vendor label | internal name |
/// |---|---|---|
/// | `0` | `循环` / `循环次数` | `repeat_times` — play the loop `loopTime` times |
/// | `1` | `自动` / `使用指派按键切换开/关播放` | `on_off` — an assigned key toggles playback |
/// | `2` | `按下` / `按下播放` | `touch_repeat` — play while pressed |
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroMode {
    Repeat,
    Toggle,
    Hold,
    Other(u8),
}

impl MacroMode {
    /// `2` under its vendor name: “press to play” / `touch_repeat`.
    ///
    /// The historical variant name [`MacroMode::Hold`] is kept so existing
    /// callers keep compiling; the wire meaning is press-to-play, not a plain
    /// hold-to-repeat.
    pub const PRESS_TO_PLAY: MacroMode = MacroMode::Hold;

    pub fn code(self) -> u8 {
        match self {
            MacroMode::Repeat => 0,
            MacroMode::Toggle => 1,
            MacroMode::Hold => 2,
            MacroMode::Other(v) => v,
        }
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            0 => MacroMode::Repeat,
            1 => MacroMode::Toggle,
            2 => MacroMode::Hold,
            other => MacroMode::Other(other),
        }
    }
}

/// The macro playback byte as a *validated* field: exactly the three values the
/// vendor's 播放方式 selector can produce.
///
/// `循环 / 自动 / 按下` is not an LED setting — the selector lives on the macro
/// page (`re/vendor/.../40295a83.js:1` char 7188) and writes
/// `currentSelectedMacro.type`, which `configToMatrix` turns into byte 1 of the
/// `0x09` slot (`index.beauty.js:98758`). `固定间隔` is a *recording* toggle
/// (`isFixed`, `681ec3d3.js:2` char 34669) with no wire byte; `按下播放` is the
/// internal name of the `按下` value (`touch_repeat`). Anything above `2` has no
/// meaning and is refused instead of being clamped.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlaybackMode(u8);

impl PlaybackMode {
    /// `0` — `循环` / `repeat_times`.
    pub const LOOP: PlaybackMode = PlaybackMode(0);
    /// `1` — `自动` / `on_off` (assigned key toggles playback).
    pub const AUTO: PlaybackMode = PlaybackMode(1);
    /// `2` — `按下` / `按下播放` / `touch_repeat`.
    pub const PRESS: PlaybackMode = PlaybackMode(2);

    pub fn try_from_wire(code: u8) -> Result<Self, Error> {
        if code > 2 {
            return Err(Error::Range {
                what: "macro playback mode",
                value: code as u16,
                max: 2,
            });
        }
        Ok(Self(code))
    }

    pub fn wire(self) -> u8 {
        self.0
    }

    pub fn macro_mode(self) -> MacroMode {
        MacroMode::from_code(self.0)
    }

    pub fn label(self) -> &'static str {
        match self.0 {
            0 => "loop count",
            1 => "auto (assigned key toggles)",
            _ => "press to play",
        }
    }
}

/// Special key codes carried in a `0x0A` slot.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Special {
    /// `[0x0A, 1, 0, 0]` — the Fn key itself.
    Fn,
    /// `[0x0A, 12, 0, 0]`.
    PowerSave,
    /// `[0x0A, 17, 0, 0]` — lights the key white while Caps Lock is active.
    CapsLedSwap,
    Other(u8),
}

impl Special {
    pub fn code(self) -> u8 {
        match self {
            Special::Fn => 1,
            Special::PowerSave => 12,
            Special::CapsLedSwap => 17,
            Special::Other(v) => v,
        }
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Special::Fn,
            12 => Special::PowerSave,
            17 => Special::CapsLedSwap,
            other => Special::Other(other),
        }
    }
}

/// One 4-byte keymap slot.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeySlot {
    /// All zero. On the Fn layer this falls through to the base layer; on the
    /// base layer the key is dead.
    None,
    /// `[0x00, 0x00, usage, 0x00]`.
    Hid { usage: u8 },
    /// `[0x00, first, 0x00, second]` — the two usage codes of a combo.
    ///
    /// The typed slot only carries two usages. The vendor's three-usage combo
    /// `[0, k1, k2, k3]` is modelled by [`crate::keymap::KeyCombo`] and rides
    /// in [`KeySlot::Raw`] when it has to become a slot.
    Combo { first: u8, second: u8 },
    /// `[0x01, button, 0x00, 0x00]`.
    MouseButton { button: u8 },
    /// `[0x03, 0x00, lo, hi]` — a 16-bit consumer usage, e.g. `0x00E9` Vol+.
    Consumer { usage: u16 },
    /// `[0x09, mode, index, 0x00]`.
    Macro { mode: MacroMode, index: u8 },
    /// `[0x0A, code, 0x00, 0x00]`.
    Special(Special),
    /// `[0x16, group, keycode, 0x00]` — one member of a SnapKey pair.
    /// The two keys of the pair share `number`; see [`crate::snap_key`].
    SnapKey { number: u8, keycode: u8 },
    /// `[0x17, group, keycode, 0x00]` — one member of an MDS pair (last key
    /// pressed wins). Same grouping rule as [`KeySlot::SnapKey`].
    Mds { number: u8, keycode: u8 },
    /// Anything this model does not name, preserved byte for byte.
    Raw([u8; 4]),
}

impl KeySlot {
    pub fn encode(self) -> [u8; SLOT_LEN] {
        match self {
            KeySlot::None => [0x00, 0x00, 0x00, 0x00],
            KeySlot::Hid { usage } => [0x00, 0x00, usage, 0x00],
            KeySlot::Combo { first, second } => [0x00, first, 0x00, second],
            KeySlot::MouseButton { button } => [0x01, button, 0x00, 0x00],
            KeySlot::Consumer { usage } => [0x03, 0x00, usage as u8, (usage >> 8) as u8],
            KeySlot::Macro { mode, index } => [0x09, mode.code(), index, 0x00],
            KeySlot::Special(special) => [0x0A, special.code(), 0x00, 0x00],
            KeySlot::SnapKey { number, keycode } => [0x16, number, keycode, 0x00],
            KeySlot::Mds { number, keycode } => [0x17, number, keycode, 0x00],
            KeySlot::Raw(bytes) => bytes,
        }
    }

    pub fn decode(bytes: [u8; SLOT_LEN]) -> Self {
        let [tag, b1, b2, b3] = bytes;
        match tag {
            0x00 => {
                if b1 == 0 && b2 == 0 && b3 == 0 {
                    KeySlot::None
                } else if b3 != 0 && b2 == 0 {
                    KeySlot::Combo {
                        first: b1,
                        second: b3,
                    }
                } else if b3 == 0 && b1 == 0 && b2 != 0 {
                    KeySlot::Hid { usage: b2 }
                } else if b3 == 0 && b2 == 0 && b1 != 0 {
                    KeySlot::Combo {
                        first: b1,
                        second: 0,
                    }
                } else {
                    // A byte the typed variant cannot carry (three usages, or
                    // the contiguous two-usage `[0, k1, k2, 0]`) survives as
                    // `Raw`; [`KeyCombo::decode`] names it without inventing a
                    // slot shape the older variants do not have.
                    KeySlot::Raw(bytes)
                }
            }
            0x01 if b2 == 0 && b3 == 0 => KeySlot::MouseButton { button: b1 },
            0x03 if b1 == 0 => KeySlot::Consumer {
                usage: u16::from_le_bytes([b2, b3]),
            },
            0x09 if b3 == 0 => KeySlot::Macro {
                mode: MacroMode::from_code(b1),
                index: b2,
            },
            0x0A if b2 == 0 && b3 == 0 => KeySlot::Special(Special::from_code(b1)),
            // A group member must name a real key: keycode 0 is the no-key
            // sentinel, so `[0x16, n, 0, 0]` stays `Raw` instead of decoding to
            // a member that can never be written back.
            0x16 if b2 != 0 && b3 == 0 => KeySlot::SnapKey {
                number: b1,
                keycode: b2,
            },
            0x17 if b2 != 0 && b3 == 0 => KeySlot::Mds {
                number: b1,
                keycode: b2,
            },
            _ => KeySlot::Raw(bytes),
        }
    }

    /// What the slot does on the given layer.
    pub fn meaning(self, layer: LayerKind) -> SlotMeaning {
        match (self, layer) {
            (KeySlot::None, LayerKind::Fn) => SlotMeaning::Transparent,
            (KeySlot::None, LayerKind::Base) => SlotMeaning::Dead,
            _ => SlotMeaning::Bound,
        }
    }

    /// Is this slot the Fn key itself (`[0x0A, 0x01, 0, 0]`)?
    ///
    /// The vendor app refuses to remap that key ("Fn按键无法修改",
    /// `index.e985458e.js:487`). The firmware itself accepts the write
    /// (`re/analysis/he65v2/web/_src/PROTOCOL.md`, "Overwriting a slot holding
    /// Fn is permitted"), so the refusal is the tool's, not the board's.
    pub fn is_fn(self) -> bool {
        matches!(self, KeySlot::Special(Special::Fn))
    }

    pub fn is_none(self) -> bool {
        matches!(self, KeySlot::None)
    }

    /// Encode with the typed fields checked against their wire range.
    ///
    /// [`KeySlot::encode`] stays total: it also has to re-emit `Raw` bytes read
    /// from a board. A caller *building* a slot uses this instead:
    ///
    /// * macro byte 1 must be `0..=2` ([`PlaybackMode`]);
    /// * a SnapKey/MDS member must carry a non-zero keycode;
    /// * a combo must carry 2–3 HID usages that are not all identical
    ///   ([`KeySlot::combo`]).
    ///
    /// A SnapKey/MDS *pair* additionally needs two different keys and one shared
    /// group number — that check lives in [`crate::snap_key::KeyGroupBinding`].
    pub fn encode_checked(self) -> Result<[u8; SLOT_LEN], Error> {
        match self {
            KeySlot::Macro { mode, .. } => {
                PlaybackMode::try_from_wire(mode.code())?;
            }
            KeySlot::SnapKey { keycode, .. } | KeySlot::Mds { keycode, .. } if keycode == 0 => {
                return Err(Error::Refused(
                    "SnapKey/MDS member has keycode 0 (the no-key sentinel)".to_string(),
                ));
            }
            KeySlot::Combo { first, second } if second != 0 => {
                check_combo(&[first, second]).map_err(|error| Error::Refused(error.to_string()))?;
            }
            _ => {}
        }
        Ok(self.encode())
    }

    /// Read this slot as a combo, when it is one.
    ///
    /// Typed two-usage slots and raw contiguous/three-usage slots both decode;
    /// a single HID usage, a macro or a mouse button returns `None`.
    pub fn as_combo(&self) -> Option<Result<KeyCombo, ComboError>> {
        match self {
            KeySlot::Combo { first, second } => Some(KeyCombo::new(&[*first, *second])),
            KeySlot::Raw(bytes) => KeyCombo::decode(*bytes),
            _ => None,
        }
    }
}

/// A Combo key: two or three HID usages one key emits together.
///
/// Wire form is the vendor's `configToMatrix` output: `[0, skey, key, key2]`
/// with the usages contiguous and zero-padded (`re/analysis/js/index.beauty.js:98870`;
/// the same `[0, ...keys, pad]` shape at `re/vendor/bundle.pretty.js:41011`).
/// Decoding is the vendor's `changeArrToConfig` rule: a tag-0 slot that is not
/// the single-usage `[0, 0, usage, 0]` is a combo (`index.beauty.js:98948`).
///
/// Unlike [`KeySlot::Combo`], which is the older two-usage variant and keeps
/// bytes 1 and 3, this type holds the actual wire bytes and supports three
/// usages. It is deliberately *not* a `KeySlot` variant: adding one would break
/// every exhaustive `match` on `KeySlot` outside this crate.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCombo {
    /// The non-zero usages, in wire order (`2..=3`).
    present: [u8; COMBO_MAX_KEYS],
    /// How many entries of `present` are live.
    len: u8,
}

impl KeyCombo {
    /// Build a combo from 2–3 HID usages.
    ///
    /// Refused, with a typed [`ComboError`]:
    ///
    /// * fewer than two keys — one key is a plain [`KeySlot::Hid`], never a
    ///   combo (the vendor writes `[0, 0, usage, 0]` for it);
    /// * more than three keys — the slot has three payload bytes;
    /// * all keys identical — a combo that repeats itself emits nothing useful,
    ///   and the firmware has no dedup step;
    /// * a key outside the HID usage range `0x04..=0xE7` — the vendor's
    ///   `configToMatrix` only builds a combo while `key <= 255`, otherwise it
    ///   falls back to the single keycode; a consumer/mouse/macro code cannot
    ///   ride in a HID combo.
    pub fn new(keys: &[u8]) -> Result<KeyCombo, ComboError> {
        check_combo(keys)?;
        let mut present = [0u8; COMBO_MAX_KEYS];
        present[..keys.len()].copy_from_slice(keys);
        Ok(KeyCombo {
            present,
            len: keys.len() as u8,
        })
    }

    /// A typed slot that carries this combo's exact bytes.
    ///
    /// A combo is always contiguous (`[0, k1, k2, k3]`), so it rides as
    /// [`KeySlot::Raw`]. The older [`KeySlot::Combo`] variant keeps bytes 1 and
    /// 3 and therefore cannot represent this wire shape without moving bytes;
    /// callers that need that variant build it explicitly.
    pub fn to_slot(&self) -> KeySlot {
        KeySlot::Raw(self.encode())
    }

    /// The four wire bytes: `[0x00, k1, k2, k3]`, zero-padded.
    pub fn encode(&self) -> [u8; SLOT_LEN] {
        [
            0x00,
            self.present[0],
            self.present[1],
            if self.len >= 3 { self.present[2] } else { 0 },
        ]
    }

    /// Decode a tag-0 combo slot, or `None` when the slot is not one.
    ///
    /// A single usage in byte 2 is a plain key, not a combo. A lone usage in
    /// byte 1 or byte 3 is not a combo either.
    pub fn decode(bytes: [u8; SLOT_LEN]) -> Option<Result<KeyCombo, ComboError>> {
        if bytes[0] != 0x00 {
            return None;
        }
        let [b1, b2, b3] = [bytes[1], bytes[2], bytes[3]];
        let nonzero: Vec<u8> = [b1, b2, b3].into_iter().filter(|k| *k != 0).collect();
        if nonzero.len() < COMBO_MIN_KEYS {
            return None;
        }
        // Preserve the byte order the board sent: the contiguous three-usage
        // form and the older two-usage hole form both round-trip.
        let ordered: Vec<u8> = if b1 != 0 && b2 != 0 {
            [b1, b2, b3].into_iter().filter(|k| *k != 0).collect()
        } else {
            [b1, b3].into_iter().filter(|k| *k != 0).collect()
        };
        Some(KeyCombo::new(&ordered))
    }

    /// The non-zero usages, in wire order.
    pub fn keys(&self) -> &[u8] {
        &self.present[..self.len as usize]
    }

    /// How many keys the combo carries.
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// Always false: [`KeyCombo::new`] refuses an empty combo.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Fewest keys a combo slot can carry.
pub const COMBO_MIN_KEYS: usize = 2;
/// Most keys a combo slot can carry: bytes 1..3.
pub const COMBO_MAX_KEYS: usize = 3;

/// Why a combo could not be built.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ComboError {
    /// Fewer than two keys: that is a plain keycode, not a combo.
    TooFew { got: usize },
    /// More than three keys: the slot has only bytes 1..3.
    TooMany { got: usize },
    /// Every key is the same usage.
    AllKeysIdentical { key: u8 },
    /// A key that is not a HID usage (`0x04..=0xE7`).
    NotHidUsage { key: u8 },
}

impl ComboError {
    /// Machine-friendly name for the CLI / JSON.
    pub fn kind(&self) -> &'static str {
        match self {
            ComboError::TooFew { .. } => "combo-too-few",
            ComboError::TooMany { .. } => "combo-too-many",
            ComboError::AllKeysIdentical { .. } => "combo-all-identical",
            ComboError::NotHidUsage { .. } => "combo-not-hid",
        }
    }
}

impl std::fmt::Display for ComboError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ComboError::TooFew { got } => write!(
                out,
                "combo needs 2 to 3 keys, got {got}: a single key is a plain HID usage, not a combo"
            ),
            ComboError::TooMany { got } => {
                write!(out, "combo holds at most 3 keys, got {got}")
            }
            ComboError::AllKeysIdentical { key } => write!(
                out,
                "combo repeats the same key {key:#04x}; the firmware emits it once, so the combo is refused"
            ),
            ComboError::NotHidUsage { key } => write!(
                out,
                "combo member {key:#04x} is not a HID usage (0x04-0xE7); \
                 consumer, mouse and firmware codes cannot ride in a combo"
            ),
        }
    }
}

impl std::error::Error for ComboError {}

/// A HID usage the vendor accepts as a combo member.
pub fn is_hid_usage(key: u8) -> bool {
    (0x04..=0xE7).contains(&key)
}

/// Validate 2–3 combo keys: HID usages, not all identical.
pub fn check_combo(keys: &[u8]) -> Result<(), ComboError> {
    if keys.len() < COMBO_MIN_KEYS {
        return Err(ComboError::TooFew { got: keys.len() });
    }
    if keys.len() > COMBO_MAX_KEYS {
        return Err(ComboError::TooMany { got: keys.len() });
    }
    for key in keys {
        if !is_hid_usage(*key) {
            return Err(ComboError::NotHidUsage { key: *key });
        }
    }
    if keys.iter().all(|key| *key == keys[0]) {
        return Err(ComboError::AllKeysIdentical { key: keys[0] });
    }
    Ok(())
}

/// The all-zero slot's meaning depends on the layer it sits in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SlotMeaning {
    /// A bound key (anything with a non-zero tag).
    Bound,
    /// Fn layer, all zero: fall through to the base layer.
    Transparent,
    /// Base layer, all zero: the key does nothing.
    Dead,
}

/// A whole 512-byte layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub slots: Vec<KeySlot>,
}

impl Layer {
    /// 128 slots of `None`.
    pub fn empty() -> Self {
        Self {
            slots: vec![KeySlot::None; SLOTS_PER_LAYER],
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() != LAYER_BYTES {
            return Err(Error::LayerLength(bytes.len()));
        }
        let mut slots = Vec::with_capacity(SLOTS_PER_LAYER);
        for chunk in bytes.chunks_exact(SLOT_LEN) {
            slots.push(KeySlot::decode([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        Ok(Self { slots })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(LAYER_BYTES);
        for slot in &self.slots {
            out.extend_from_slice(&slot.encode());
        }
        out
    }

    pub fn slot(&self, index: usize) -> Option<KeySlot> {
        self.slots.get(index).copied()
    }

    pub fn set_slot(&mut self, index: usize, slot: KeySlot) -> Result<(), Error> {
        let entry = self
            .slots
            .get_mut(index)
            .ok_or(Error::Slot(index.min(u8::MAX as usize) as u8))?;
        *entry = slot;
        Ok(())
    }
}

/// One bulk keymap page packet.
///
/// yc500 header: `[0x09|0x10, profile, 0xF8, 1, page, 0, 0, ck]`.
/// gen2 header:  `[0x0A|0x10, profile, 0xFF, page, len, last, os, ck]`.
/// Both put 56 payload bytes at offset 8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeymapPage {
    pub family: Family,
    pub layer: LayerKind,
    pub profile: u8,
    pub page: u8,
    /// Meaningful for gen2 only; yc500 commits when `page == 8` and the field
    /// is derived from the page index.
    pub last: bool,
    pub os: Os,
    pub payload: Vec<u8>,
}

impl KeymapPage {
    /// yc500 page constructor. `last` is `page == 8`.
    pub fn yc500(layer: LayerKind, profile: u8, page: u8, payload: &[u8]) -> Self {
        Self {
            family: Family::Yc500,
            layer,
            profile,
            page,
            last: page == YC500_BULK_PAGES - 1,
            os: Os::Win,
            payload: payload.to_vec(),
        }
    }

    /// gen2 page constructor; `last` sets the commit-to-flash bit.
    pub fn gen2(profile: u8, page: u8, os: Os, last: bool, payload: &[u8]) -> Self {
        Self {
            family: Family::Gen2,
            layer: LayerKind::Base,
            profile,
            page,
            last,
            os,
            payload: payload.to_vec(),
        }
    }

    pub fn opcode(&self) -> u8 {
        match self.layer {
            LayerKind::Base => self.family.keymap_set(),
            LayerKind::Fn => self.family.fn_set(),
        }
    }

    /// Encode to a 64-byte feature report.
    pub fn encode(&self) -> Result<Report, Error> {
        if self.profile > 7 {
            return Err(Error::Range {
                what: "profile",
                value: self.profile as u16,
                max: 7,
            });
        }
        if self.payload.len() > BULK_PAYLOAD {
            return Err(Error::Payload(self.payload.len()));
        }
        match self.family {
            Family::Yc500 => {
                if self.page > YC500_BULK_PAGES - 1 {
                    return Err(Error::Range {
                        what: "page",
                        value: self.page as u16,
                        max: (YC500_BULK_PAGES - 1) as u16,
                    });
                }
                if self.payload.len() != BULK_PAYLOAD {
                    return Err(Error::Payload(self.payload.len()));
                }
                if self.last != (self.page == YC500_BULK_PAGES - 1) {
                    return Err(Error::Range {
                        what: "commit flag on page",
                        value: self.page as u16,
                        max: (YC500_BULK_PAGES - 1) as u16,
                    });
                }
                let fields = [self.profile, 0xF8, 1, self.page];
                let mut report = frame_with(self.opcode(), &fields);
                place_payload(&mut report, BULK_OFFSET, &self.payload)?;
                Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
            }
            Family::Gen2 => {
                if self.page > GEN2_BULK_PAGES - 1 {
                    return Err(Error::Range {
                        what: "page",
                        value: self.page as u16,
                        max: (GEN2_BULK_PAGES - 1) as u16,
                    });
                }
                if self.payload.len() != BULK_PAYLOAD && !self.last {
                    return Err(Error::Payload(self.payload.len()));
                }
                let fields = [
                    self.profile,
                    0xFF,
                    self.page,
                    self.payload.len() as u8,
                    u8::from(self.last),
                    self.os.code(),
                ];
                let mut report = frame_with(self.opcode(), &fields);
                place_payload(&mut report, BULK_OFFSET, &self.payload)?;
                Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
            }
        }
    }

    /// Parse a page packet back. The opcode decides the table (base vs Fn) and
    /// the family.
    pub fn decode(family: Family, report: &[u8]) -> Result<Self, Error> {
        if report.len() != REPORT_LEN {
            return Err(Error::ReportLength(report.len()));
        }
        let layer = if report[0] == family.keymap_set() {
            LayerKind::Base
        } else if report[0] == family.fn_set() {
            LayerKind::Fn
        } else {
            return Err(Error::Opcode {
                got: report[0],
                expected: family.keymap_set(),
            });
        };
        match family {
            Family::Yc500 => {
                if report[2] != 0xF8 {
                    return Err(Error::Header {
                        index: 2,
                        got: report[2],
                        expected: 0xF8,
                    });
                }
                if report[3] != 1 {
                    return Err(Error::Header {
                        index: 3,
                        got: report[3],
                        expected: 1,
                    });
                }
                Ok(Self {
                    family,
                    layer,
                    profile: report[1],
                    page: report[4],
                    last: report[4] == YC500_BULK_PAGES - 1,
                    os: Os::Win,
                    payload: report[BULK_OFFSET..].to_vec(),
                })
            }
            Family::Gen2 => {
                if report[2] != 0xFF {
                    return Err(Error::Header {
                        index: 2,
                        got: report[2],
                        expected: 0xFF,
                    });
                }
                let len = report[4] as usize;
                if len > BULK_PAYLOAD {
                    return Err(Error::Payload(len));
                }
                let os = Os::from_code(report[6]).ok_or(Error::Range {
                    what: "os",
                    value: report[6] as u16,
                    max: 3,
                })?;
                Ok(Self {
                    family,
                    layer,
                    profile: report[1],
                    page: report[3],
                    last: report[5] != 0,
                    os,
                    payload: report[BULK_OFFSET..BULK_OFFSET + len].to_vec(),
                })
            }
        }
    }
}

/// Whole-layer bulk upload: one packet per page, commit on the last page.
///
/// yc500 emits 9 pages (504 of 512 bytes, slots 126..127 never transmit); gen2
/// emits 10 pages, the tenth carrying the last 8 bytes with `last` set.
pub fn encode_layer(
    family: Family,
    layer: LayerKind,
    profile: u8,
    os: Os,
    bytes: &[u8],
) -> Result<Vec<Report>, Error> {
    if bytes.len() != LAYER_BYTES {
        return Err(Error::LayerLength(bytes.len()));
    }
    let mut reports = Vec::new();
    match family {
        Family::Yc500 => {
            for page in 0..YC500_BULK_PAGES {
                let start = page as usize * BULK_PAYLOAD;
                let chunk = &bytes[start..start + BULK_PAYLOAD];
                reports.push(KeymapPage::yc500(layer, profile, page, chunk).encode()?);
            }
        }
        Family::Gen2 => {
            for page in 0..GEN2_BULK_PAGES {
                let start = page as usize * BULK_PAYLOAD;
                let end = (start + BULK_PAYLOAD).min(bytes.len());
                let last = page == GEN2_BULK_PAGES - 1;
                match layer {
                    LayerKind::Base => {
                        let mut page_struct =
                            KeymapPage::gen2(profile, page, os, last, &bytes[start..end]);
                        page_struct.layer = layer;
                        reports.push(page_struct.encode()?);
                    }
                    // The Fn header is not the base header with another opcode:
                    // byte 1 is the system and byte 2 the profile
                    // (`_setFnKeyConfig`, `base_1ce4de03.pretty.js:1360-1378`).
                    LayerKind::Fn => reports.push(encode_gen2_fn_page(
                        profile,
                        os.vendor_byte(),
                        page,
                        last,
                        &bytes[start..end],
                    )?),
                }
            }
        }
    }
    Ok(reports)
}

/// Reassemble a layer from decoded pages (504 bytes for yc500, 512 for gen2).
pub fn decode_layer(family: Family, layer: LayerKind, pages: &[KeymapPage]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(LAYER_BYTES);
    let expected = match family {
        Family::Yc500 => YC500_BULK_PAGES,
        Family::Gen2 => GEN2_BULK_PAGES,
    };
    if pages.len() as u8 != expected {
        return Err(Error::LayerLength(pages.len() * BULK_PAYLOAD));
    }
    for page in pages {
        if page.family != family || page.layer != layer {
            return Err(Error::Opcode {
                got: page.opcode(),
                expected: family.keymap_set(),
            });
        }
        out.extend_from_slice(&page.payload);
    }
    Ok(out)
}

/// yc500 single-slot write (0x13 base, 0x15 Fn): value at bytes 8..12.
pub fn encode_single_slot_yc500(
    layer: LayerKind,
    profile: u8,
    slot: u8,
    value: KeySlot,
) -> Result<Report, Error> {
    if slot >= SLOTS_PER_LAYER as u8 {
        return Err(Error::Slot(slot));
    }
    let opcode = Family::Yc500
        .single_slot_set(layer.is_fn())
        .expect("yc500 has single-slot writes");
    let fields = [profile, slot, 0, 0, 0, 0, 0];
    let mut report = frame_with(opcode, &fields);
    place_payload(&mut report, BULK_OFFSET, &value.encode())?;
    Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
}

/// gen2 single-slot write: `[profile, slot, 0, 0, last, os]`, value at 8..12.
///
/// `apply` is byte 5 and it is the vendor's **commit flag**, not an extra
/// confirm: `setKeyConfigSimple` (`base_1ce4de03.pretty.js:660`) writes
/// `a[5] = Number(s ?? !0)`, and the batch callers pass `false` for every
/// frame except the last (`index.e985458e.js` char 1892513, `setKeyConfigSimple(g[k], a, k, k === g.length-1)`),
/// so a multi-key edit stages frames and commits on the final one.
///
/// Byte 6 is the host layer as the driver passes it (`a[6] = i ?? 0`), which on
/// a magnetic board is the keymap **sub-layer**: the same byte selects the
/// `sublayer * 512` block the bulk writer reads back at byte 4 of `0x8A`.
///
/// Byte 4 is left at `00` by the app (`Uint8Array(64)` is pre-zeroed and
/// `a[4]` is never assigned) and by the firmware table
/// (`[profile, slot, 0, 0, last, sublayer]`, `re/analysis/he65v2/web/_src/PROTOCOL.md:688`).
/// The hub's generic builder writes the payload length there instead
/// (`bundle.pretty.js:41081-41084`, `[SET_KEYMATRIX, profile, type, page, len, isEnd, 0, 0]`
/// reused for 4-byte slot writes); this crate follows the driver, which is the
/// module whose read frame was verified on the board.
pub fn encode_single_slot_gen2(
    profile: u8,
    slot: u8,
    os: Os,
    apply: bool,
    value: KeySlot,
) -> Result<Report, Error> {
    if slot >= SLOTS_PER_LAYER as u8 {
        return Err(Error::Slot(slot));
    }
    let fields = [profile, slot, 0, 0, u8::from(apply), os.code(), 0];
    let mut report = frame_with(Family::Gen2.keymap_set(), &fields);
    place_payload(&mut report, BULK_OFFSET, &value.encode())?;
    Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
}

/// The gen2 Fn-layer page exactly as the driver builds it: `[0x10, fnSys,
/// profile, 0xFF, page, len, last, ck]`.
///
/// Source: `_setFnKeyConfig` (`base_1ce4de03.pretty.js:1360-1378`), whose header
/// is `s[1] = this._解码fnSys(i)`, `s[2] = e` (profile), `s[3] = 255`, then
/// `s[4] = page`, `s[5] = len`, `s[6] = last`. The single-slot twin,
/// `setFnKeyConfigSimple` (`:1351-1359`), agrees: `n[1] = fnSys`, `n[2] =
/// profile`, `n[3] = slot`, value at 8..12.
///
/// `fnSys` is the **system**, not the profile: `win 0, mac 1, android 3, ios 2`
/// (`_解码fnSys`, `:1322-1335`) — the same mapping as [`Os::vendor_byte`].
///
/// This is the Fn header, and it is *not* the base one with the opcode swapped:
/// byte 1 is `fnSys` and byte 2 is the profile, so the sentinel `0xFF` sits one
/// byte later than in `[0x0A, profile, 0xFF, …]`. Any Fn frame that reuses the
/// base header sends `profile` where the firmware reads `fnSys`.
pub fn encode_gen2_fn_page(
    profile: u8,
    fn_sys: u8,
    page: u8,
    last: bool,
    payload: &[u8],
) -> Result<Report, Error> {
    if payload.len() > BULK_PAYLOAD {
        return Err(Error::Payload(payload.len()));
    }
    let fields = [
        fn_sys,
        profile,
        0xFF,
        page,
        payload.len() as u8,
        u8::from(last),
        0x00,
    ];
    let mut report = frame_with(Family::Gen2.fn_set(), &fields);
    place_payload(&mut report, BULK_OFFSET, payload)?;
    Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
}

/// [`encode_gen2_fn_page`] for the Windows system (`fnSys = 0`), the Fn layer a
/// `win` keymap is written to.
///
/// Kept under its old name for the callers that already build Fn pages with it;
/// the old implementation shifted the header one byte left (it put the profile
/// in byte 1 and `0x00` in byte 2), which is the byte pair this function no
/// longer emits.
pub fn encode_gen2_fn_page_vendor(
    profile: u8,
    page: u8,
    last: bool,
    payload: &[u8],
) -> Result<Report, Error> {
    encode_gen2_fn_page(profile, 0, page, last, payload)
}

/// The slot value carried by a gen2 single-slot write, if the frame is one.
///
/// A bulk page also uses `SET_KEYMATRIX`; it is recognised by `0xFF` in byte 2.
pub fn decode_single_slot_gen2(report: &[u8]) -> Result<(u8, u8, Os, bool, KeySlot), Error> {
    crate::frame::expect(report, Family::Gen2.keymap_set())?;
    if report[2] == 0xFF {
        return Err(Error::Header {
            index: 2,
            got: report[2],
            expected: 0x00,
        });
    }
    let os = Os::from_code(report[6]).ok_or(Error::Range {
        what: "os",
        value: report[6] as u16,
        max: 3,
    })?;
    let value = KeySlot::decode([
        report[BULK_OFFSET],
        report[BULK_OFFSET + 1],
        report[BULK_OFFSET + 2],
        report[BULK_OFFSET + 3],
    ]);
    Ok((report[1], report[2], os, report[5] != 0, value))
}

#[cfg(test)]
mod write_fixtures {
    //! Byte-exact pins for the vendor's write frames, taken from
    //! `re/analysis/keymap-write/REPORT.md`. Every literal here is the wire, not
    //! a round trip: a shape change has to break one of these.

    use super::*;
    use crate::frame::checksum_bit7;

    fn hex(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// `setKeyConfigSimple` (`base_1ce4de03.pretty.js:654-662`) for slot 12,
    /// profile 0, base layer, HID usage `0x0A`:
    /// `a[0]=0x0A a[1]=profile a[2]=slot a[5]=1 a[6]=os a[8..12]=value`,
    /// checksum `0xFF - sum(0..6) = 0xFF - 0x17 = 0xE8`.
    const SLOT12: &str = "0a 00 0c 00 00 01 00 e8 00 00 0a 00";

    #[test]
    fn single_slot_slot_12_profile_0_is_byte_exact() {
        let frame = encode_single_slot_gen2(0, 12, Os::Win, true, KeySlot::Hid { usage: 0x0A })
            .expect("slot 12");
        let mut want = SLOT12.to_string();
        for _ in 12..64 {
            want.push_str(" 00");
        }
        assert_eq!(hex(&frame), want, "single-slot frame drifted");
    }

    /// `_setKeyConfig` (`base_1ce4de03.pretty.js:747-757`) page 0, profile 0,
    /// `os` 0, not the last page: `[0x0A, 0, 0xFF, 0, 56, 0, 0, ck]` with the 56
    /// payload bytes at offset 8. Checksum `0xFF - (10+255+56) = 0xBE`.
    #[test]
    fn page_zero_is_byte_exact() {
        let payload = [0u8; BULK_PAYLOAD];
        let frame = KeymapPage::gen2(0, 0, Os::Win, false, &payload)
            .encode()
            .expect("page 0");
        assert_eq!(&hex(&frame[..8]), "0a 00 ff 00 38 00 00 be");
        assert_eq!(&frame[BULK_OFFSET..], &payload[..]);
        assert_eq!(frame[7], checksum_bit7(&frame));
    }

    /// The byte pair that changed against the previous guess.
    ///
    /// The old `encode_gen2_fn_page_vendor` emitted
    ///     `10 02 00 ff 03 38 00 b3`
    /// i.e. it treated the Fn header as the base header with opcode `0x10`:
    /// profile in byte 1. `_setFnKeyConfig`
    /// (`base_1ce4de03.pretty.js:1360-1378`) builds `s[1] = _解码fnSys(i)`,
    /// `s[2] = profile`, `s[3] = 0xFF` — **byte 1 is the system, byte 2 is the
    /// profile** — so the frame is
    ///     `10 00 02 ff 03 38 00 b3`.
    /// Bytes 1 and 2 differ (`02 00` → `00 02`); byte 7 does **not**, because
    /// the checksum is a plain sum and a swap preserves it. A decoder that only
    /// verifies byte 7 cannot tell the two shapes apart, which is why this test
    /// names byte 1 and byte 2 instead of leaning on the checksum.
    #[test]
    fn fn_page_moves_fnsys_to_byte_1_and_profile_to_byte_2() {
        let payload = [0xAAu8; BULK_PAYLOAD];
        let frame = encode_gen2_fn_page(2, 0, 3, false, &payload).expect("fn page");
        assert_eq!(&hex(&frame[..8]), "10 00 02 ff 03 38 00 b3");

        let old_guess = [0x10, 0x02, 0x00, 0xFF, 0x03, 0x38, 0x00, 0xB3];
        assert_ne!(&frame[..8], &old_guess[..], "fixture must differ from the guess");
        assert_eq!(frame[1], 0x00, "byte 1 is fnSys (win = 0), not the profile");
        assert_eq!(frame[2], 0x02, "byte 2 is the profile, not a zero filler");
        assert_eq!(frame[7], old_guess[7], "the sum checksum hides the swap");

        // The `win` alias must agree with an explicit `fnSys = 0`.
        let alias = encode_gen2_fn_page_vendor(2, 3, false, &payload).expect("alias");
        assert_eq!(hex(&alias), hex(&frame));
    }

    /// `encode_layer` must not send the base header on the Fn layer, and the
    /// last page must be the only one carrying the commit bit.
    #[test]
    fn fn_layer_pages_use_the_fn_header_and_commit_only_on_page_9() {
        let bytes = vec![0x11u8; LAYER_BYTES];
        let pages = encode_layer(Family::Gen2, LayerKind::Fn, 2, Os::Win, &bytes).expect("layer");
        assert_eq!(pages.len(), GEN2_BULK_PAGES as usize);
        for (page, frame) in pages.iter().enumerate() {
            assert_eq!(frame[0], 0x10, "page {page} opcode");
            assert_eq!(frame[1], 0x00, "page {page} fnSys");
            assert_eq!(frame[2], 0x02, "page {page} profile");
            assert_eq!(frame[3], 0xFF, "page {page} sentinel");
            assert_eq!(frame[4] as usize, page, "page {page} index");
            assert_eq!(u8::from(page == 9), frame[6], "page {page} commit bit");
        }
        assert_eq!(pages[9][5], 8, "page 9 carries the 8 tail bytes");
        assert_eq!(pages[0][5], 56);
    }

    /// No frame is `0xAA`-prefixed: `___encodeCmd` adds `0x55` only on
    /// Bluetooth, and the `0xAA` pager belongs to another transport.
    #[test]
    fn no_write_frame_is_aa_prefixed() {
        let slot = encode_single_slot_gen2(0, 12, Os::Win, true, KeySlot::None).expect("slot");
        let page = KeymapPage::gen2(0, 0, Os::Win, false, &[0u8; BULK_PAYLOAD])
            .encode()
            .expect("page");
        let fn_page = encode_gen2_fn_page(0, 0, 0, false, &[0u8; BULK_PAYLOAD]).expect("fn");
        for frame in [slot, page, fn_page] {
            assert_ne!(frame[0], 0xAA, "byte 0 is an opcode, never the 0xAA pager");
            assert!(
                frame[0] == 0x0A || frame[0] == 0x10,
                "byte 0 must be SET_KEYMATRIX/SET_FN, got {:#04x}",
                frame[0]
            );
            assert_eq!(frame[7], checksum_bit7(&frame), "byte 7 is the Bit7 checksum");
        }
    }

    /// A slot write is a slot write only when byte 2 is not `0xFF`; the `0x13`
    /// shape belongs to the v2 variant, whose read opcode `0x89` echoes here.
    #[test]
    fn the_v2_single_slot_opcode_0x13_is_not_this_family() {
        let frame = encode_single_slot_gen2(0, 12, Os::Win, true, KeySlot::None).expect("slot");
        assert_eq!(frame[0], 0x0A, "byte 0: SET_KEYMATRIX of rongyuan-v1");
        assert_ne!(frame[0], 0x13, "byte 0: 0x13 is vendor-a-keymapping-v2");
        assert_eq!(frame[2], 12, "byte 2: the slot, where a page carries 0xFF");
    }

    #[test]
    fn playback_mode_is_the_three_vendor_values() {
        // 循环 / 自动 / 按下 → repeat_times / on_off / touch_repeat → 0 / 1 / 2.
        for (mode, byte) in [
            (PlaybackMode::LOOP, 0u8),
            (PlaybackMode::AUTO, 1),
            (PlaybackMode::PRESS, 2),
        ] {
            let slot = KeySlot::Macro {
                mode: mode.macro_mode(),
                index: 5,
            };
            assert_eq!(slot.encode(), [0x09, byte, 5, 0x00]);
            assert_eq!(PlaybackMode::try_from_wire(byte).unwrap(), mode);
        }
    }

    #[test]
    fn a_playback_mode_above_two_is_refused() {
        let err = PlaybackMode::try_from_wire(3).expect_err("mode 3 has no vendor meaning");
        assert!(err.to_string().contains("macro playback mode"), "{err}");
        let slot = KeySlot::Macro {
            mode: MacroMode::Other(3),
            index: 0,
        };
        assert!(slot.encode_checked().is_err());
        // Decoding stays permissive: a board's byte is data, not a build request.
        assert_eq!(KeySlot::decode([0x09, 3, 0, 0]), slot);
    }

    #[test]
    fn snap_and_mds_slots_roundtrip_and_keep_the_group() {
        let snap = KeySlot::SnapKey {
            number: 4,
            keycode: 0x04,
        };
        let mds = KeySlot::Mds {
            number: 4,
            keycode: 0x05,
        };
        assert_eq!(snap.encode(), [0x16, 4, 0x04, 0x00]);
        assert_eq!(mds.encode(), [0x17, 4, 0x05, 0x00]);
        assert_eq!(KeySlot::decode(snap.encode()), snap);
        assert_eq!(KeySlot::decode(mds.encode()), mds);
        assert_eq!(snap.encode_checked().unwrap(), snap.encode());
    }

    #[test]
    fn a_group_member_without_a_keycode_stays_raw() {
        // keycode 0 is the no-key sentinel; `[0x16, n, 0, 0]` must not decode to
        // a member that cannot be written back.
        assert_eq!(KeySlot::decode([0x16, 4, 0, 0]), KeySlot::Raw([0x16, 4, 0, 0]));
        let err = KeySlot::SnapKey {
            number: 4,
            keycode: 0,
        }
        .encode_checked()
        .expect_err("keycode 0 is refused on the build side");
        assert!(err.to_string().contains("no-key sentinel"), "{err}");
    }
}
