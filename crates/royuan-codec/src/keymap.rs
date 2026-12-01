//! The keymap slot model and both families' bulk page writes.
//!
//! A layer is 128 slots of 4 bytes (512 bytes). Byte 0 of a slot is the type
//! tag; the meaning of bytes 1..3 depends on it. Which physical key owns which
//! slot is per board and is deliberately out of scope here — this module models
//! the *wire* value only.
//!
//! | tag | meaning | bytes 1..3 |
//! |---|---|---|
//! | `0x00` | HID usage | `[0, usage, 0]`; a combo puts usages in bytes 1 and 3 |
//! | `0x01` | mouse button | button index |
//! | `0x03` | consumer usage | `[0, lo, hi]` |
//! | `0x09` | macro | `[mode, index, 0]` |
//! | `0x0A` | special | `[Fn 1, power save 12, Caps LED swap 17, 0]` |
//! | all zero | Fn layer: fall through to base; base layer: the key is dead |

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
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroMode {
    Repeat,
    Toggle,
    Hold,
    Other(u8),
}

impl MacroMode {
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
    Combo { first: u8, second: u8 },
    /// `[0x01, button, 0x00, 0x00]`.
    MouseButton { button: u8 },
    /// `[0x03, 0x00, lo, hi]` — a 16-bit consumer usage, e.g. `0x00E9` Vol+.
    Consumer { usage: u16 },
    /// `[0x09, mode, index, 0x00]`.
    Macro { mode: MacroMode, index: u8 },
    /// `[0x0A, code, 0x00, 0x00]`.
    Special(Special),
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
                    // A byte the typed variants cannot carry (byte 2 of a
                    // `[0, x, y, z]` slot with z != 0) must survive as `Raw`,
                    // otherwise decoding reports a value it cannot re-encode.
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

    pub fn is_none(self) -> bool {
        matches!(self, KeySlot::None)
    }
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
                let mut page_struct =
                    KeymapPage::gen2(profile, page, os, last, &bytes[start..end]);
                page_struct.layer = layer;
                reports.push(page_struct.encode()?);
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

/// gen2 single-slot write: `[profile, slot, 0, 0, apply, os]`, value at 8..12.
///
/// `apply` is byte 5; the vendor always sets it for a one-shot write.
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

/// The gen2 Fn-layer page as the vendor's `vendor-a-fnmapping-v2` module
/// actually builds it: `[0x10, profile, 0, 0xFF, page, len, last, ck]`.
///
/// The published document lists `[profile, 0xFF, page, len, last, os]` for a
/// gen2 page and [`KeymapPage`] follows that shape for both 0x0A and 0x10. The
/// vendor's Fn module shifts the sentinel to byte 3 and drops `os`, so both
/// shapes exist in the wild and this function names the second one instead of
/// hiding the divergence inside a flag.
pub fn encode_gen2_fn_page_vendor(
    profile: u8,
    page: u8,
    last: bool,
    payload: &[u8],
) -> Result<Report, Error> {
    if payload.len() > BULK_PAYLOAD {
        return Err(Error::Payload(payload.len()));
    }
    let fields = [
        profile,
        0x00,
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
