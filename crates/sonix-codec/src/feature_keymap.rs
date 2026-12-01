//! Family-B onboard key map: the 576-byte table behind `04 11` / `04 27`.
//!
//! Until now this table was the declared blind spot of the crate: upstream
//! `wsclx/ak820pro-modder` found the 576-byte path in the vendor driver and
//! refused to touch it because the GUI's logical indices were not
//! reconstructed (`docs/MACOS-800A.md:233-238`). A second upstream project,
//! `parsiya/f108-pro`, decompiled the same driver and *did* publish the index
//! table and the slot encoding (`ai-docs/key-remap-protocol.md`,
//! `ai-docs/key-map.md`). This module is built from that evidence.
//!
//! ## Wire shape
//!
//! Two layers, identical layout, different command byte
//! (`ai-docs/key-remap-protocol.md:9-16,47-50`):
//!
//! | Layer | Init | Data |
//! |---|---|---|
//! | base | `04 11` | 576 bytes as 9 × 64-byte feature reports |
//! | Fn | `04 27` | same |
//!
//! The init packet is `04 <cmd> 00 00 00 00 00 00 09 00 …`: byte 8 carries
//! `0x09` (`ai-docs/key-remap-protocol.md:38-45`). The data buffer has **no**
//! per-packet header, no address and no length byte — the same "raw reports"
//! shape as the colour bank (`docs/PER-KEY-RGB.md:63-64`).
//!
//! ## Byte layout of the 576-byte table
//!
//! ```text
//! offset      contents                                  source
//! 0x000..004  slot 0 — unused, always zero              key-remap-protocol.md:58
//! 0x004..1F0  slots 1..=123, one key each               key-remap-protocol.md:58-62
//! 0x1F0..23C  padding, zero (slots 124..=142)           key-remap-protocol.md:64
//! 0x23C..23E  last half of slot 143, zero               (derived: 144×4 = 576)
//! 0x23E..240  trailer AA 55 (u16 0x55AA little-endian)  key-remap-protocol.md:65
//! ```
//!
//! Slot position is `key_index × 4` bytes into the buffer
//! (`ai-docs/key-remap-protocol.md:73`). Every slot is four bytes:
//! `[action, param1, param2, param3]` (`:78-86`), and `00 00 00 00` means
//! "no remap, keep the default" (`:86`).
//!
//! ### The document contradicts itself, and the contradiction is resolved
//! here
//!
//! `ai-docs/key-remap-protocol.md:55` says the buffer is "144 four-byte slots +
//! 2-byte trailer", which cannot be: 144 × 4 = 576 already, so a two-byte
//! trailer must land *inside* the last slot. Lines 58-65 are self-consistent
//! and are what this module follows: the highest slot the vendor driver fills
//! is slot 123 (offset 0x1EC), bytes 0x1F0..0x23E stay zero, and 0x23E..0x240
//! holds `AA 55`. `FEATURE_REMAP_SLOTS` still reports 144 because that is the
//! buffer divided by four; `FEATURE_REMAP_LAST_SLOT` is 123 and is what the
//! encoder enforces.
//!
//! ## Slot index mapping
//!
//! `key_index` is not a HID usage code and not a matrix position: it is an
//! index from the vendor XML, one-based, with gaps
//! (`ai-docs/key-map.md:4-15,155-156`). [`KEY_CAPS`] reproduces the published
//! table (usage → name → key_index), and [`key_index_of_usage`] /
//! [`key_index_of_name`] are the two lookups a caller needs. Cross-check: the
//! AK820 ANSI per-key RGB document independently lists W = 39, A = 56, S = 57,
//! D = 58, Enter = 85, Space = 94, Backspace = 103 (`docs/PER-KEY-RGB.md:71-72`),
//! and every one of those matches the F108 Pro table — the numbering is the
//! same scheme on both family-B boards.
//!
//! ## What is *not* here
//!
//! ISO. See [`ISO_LAYOUT_SUPPORTED`].

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::frame::{ControlFrame, Trailer, PACKET_LEN};

/// Size of the family-B key map in bytes.
///
/// `ai-docs/key-remap-protocol.md:15-16` — "Each layer sends a complete
/// 576-byte (0x240) remap table covering all key slots".
pub const FEATURE_REMAP_BYTES: usize = 576;

/// Bytes per slot.
pub const FEATURE_REMAP_SLOT_BYTES: usize = 4;

/// Slots in the buffer: 576 / 4.
///
/// This is the buffer divided by four, not the number of used slots — the
/// trailer occupies the top half of the last one. See the module docs.
pub const FEATURE_REMAP_SLOTS: usize = FEATURE_REMAP_BYTES / FEATURE_REMAP_SLOT_BYTES;

/// Highest slot the vendor driver fills.
///
/// `ai-docs/key-remap-protocol.md:62,75` — "Offset 0x1EC: Slot 123 (key_index
/// 123 = Num+)", "Valid key indices range from 1 to 123 (with gaps)".
pub const FEATURE_REMAP_LAST_SLOT: u8 = 123;

/// Lowest usable slot. Slot 0 is unused and always zero.
///
/// `ai-docs/key-remap-protocol.md:58,75` — "Slot 0 is unused".
pub const FEATURE_REMAP_FIRST_SLOT: u8 = 1;

/// First byte after the last usable slot: 124 × 4 = 496 = 0x1F0.
pub const FEATURE_REMAP_PADDING_START: usize =
    (FEATURE_REMAP_LAST_SLOT as usize + 1) * FEATURE_REMAP_SLOT_BYTES;

/// Offset of the two-byte trailer: 574 = 0x23E.
///
/// `ai-docs/key-remap-protocol.md:65,269` — "Last 2 bytes (574-575): AA 55
/// (trailer, uint16 0x55AA little-endian)".
pub const FEATURE_REMAP_TRAILER_OFFSET: usize = FEATURE_REMAP_BYTES - 2;

/// Number of raw 64-byte reports the table travels in.
///
/// `ai-docs/key-remap-protocol.md:15-16` — "split into nine 64-byte feature
/// reports for transmission".
pub const FEATURE_REMAP_BLOCKS: usize = FEATURE_REMAP_BYTES / PACKET_LEN;

/// Trailer bytes this table ends with, in wire order.
///
/// `ai-docs/key-remap-protocol.md:269` — `AA 55`. Note that vendor builds
/// disagree on this order for the *colour* bank
/// ([`BankFlavour`](crate::perkey::BankFlavour)); the remap document is
/// unambiguous, so it is a constant here rather than a caller choice.
pub const FEATURE_REMAP_TRAILER: Trailer = Trailer::Aa55;

/// Subcommand byte the remap preamble carries at byte 8.
///
/// `ai-docs/key-remap-protocol.md:38-45` — `Byte 8: 0x09`.
pub const FEATURE_REMAP_INIT_SUBCOMMAND: u8 = 0x09;

/// The remap init command for the base layer.
///
/// `ai-docs/key-remap-protocol.md:49` — `param_1 = 0` → command byte `0x11`;
/// `ai-docs/hid-protocol.md:284` — "`04 11` | Key remap data (normal) | Byte 2
/// = `0x09`" (the "byte 2" there is the *payload* byte 8 once the report ID is
/// dropped, which is what `ControlFrame` writes).
pub const FEATURE_CMD_REMAP: u8 = 0x11;

/// The remap init command for the Fn layer.
///
/// `ai-docs/key-remap-protocol.md:50` — `param_1 = 1` → command byte `0x27`;
/// `ai-docs/hid-protocol.md:285`.
pub const FEATURE_CMD_REMAP_FN: u8 = 0x27;

/// Which remap layer a session targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RemapLayer {
    /// Base layer, active while typing (`04 11`).
    Base,
    /// Fn layer, active while Fn is held (`04 27`).
    Fn,
}

impl RemapLayer {
    /// Command byte for this layer's init packet.
    pub const fn command(self) -> u8 {
        match self {
            RemapLayer::Base => FEATURE_CMD_REMAP,
            RemapLayer::Fn => FEATURE_CMD_REMAP_FN,
        }
    }

    /// The 64-byte init packet: `04 <cmd> 00 00 00 00 00 00 09 00 …`.
    ///
    /// `ai-docs/key-remap-protocol.md:38-45,260-261`.
    pub fn init_packet(self) -> [u8; PACKET_LEN] {
        // Byte 8 carries the 0x09 subcommand, not the usual LE value field.
        let mut packet = ControlFrame::new(self.command(), 0, 0).into_bytes();
        packet[8] = FEATURE_REMAP_INIT_SUBCOMMAND;
        packet
    }
}

/// Byte offset of one slot, refusing indices the vendor driver never writes.
pub fn slot_offset(index: u8) -> Result<usize> {
    if !(FEATURE_REMAP_FIRST_SLOT..=FEATURE_REMAP_LAST_SLOT).contains(&index) {
        return Err(Error::OutOfRange {
            field: "family-B key_index",
            value: u32::from(index),
            max: u32::from(FEATURE_REMAP_LAST_SLOT),
        });
    }
    Ok(usize::from(index) * FEATURE_REMAP_SLOT_BYTES)
}

/// A physical key on the vendor layout: HID usage, printed name, key index.
///
/// `ai-docs/key-map.md:7-15` — each key carries `code` (HID usage), `name`,
/// `key_index`, and a `light_index` that "is same as key_index on this board".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCap {
    /// USB HID keyboard usage code (Usage Page 0x07).
    pub usage: u8,
    /// Name used by the vendor's layout file, as `ai-docs/key-map.md` prints it.
    pub name: &'static str,
    /// Vendor `key_index`, one-based with gaps; also the LED index.
    pub key_index: u8,
}

impl KeyCap {
    /// Slot offset of this key inside the 576-byte table.
    pub const fn slot_offset(&self) -> usize {
        self.key_index as usize * FEATURE_REMAP_SLOT_BYTES
    }
}

/// The published key-index table, transcribed from `ai-docs/key-map.md`.
///
/// Rows keep the document's order (function row, number row, QWERTY, home,
/// shift, bottom). The document prints 108 as the physical key count at
/// `ai-docs/key-map.md:159` but its own tables list fewer distinct
/// `key_index` values; the discrepancy is inventoried in `REPORT.md` and is
/// not papered over here.
pub const KEY_CAPS: &[KeyCap] = &[
    // Row 0 — function row (`ai-docs/key-map.md:19-38`).
    KeyCap {
        usage: 0x29,
        name: "Esc",
        key_index: 1,
    },
    KeyCap {
        usage: 0x3A,
        name: "F1",
        key_index: 2,
    },
    KeyCap {
        usage: 0x3B,
        name: "F2",
        key_index: 3,
    },
    KeyCap {
        usage: 0x3C,
        name: "F3",
        key_index: 4,
    },
    KeyCap {
        usage: 0x3D,
        name: "F4",
        key_index: 5,
    },
    KeyCap {
        usage: 0x3E,
        name: "F5",
        key_index: 6,
    },
    KeyCap {
        usage: 0x3F,
        name: "F6",
        key_index: 7,
    },
    KeyCap {
        usage: 0x40,
        name: "F7",
        key_index: 8,
    },
    KeyCap {
        usage: 0x41,
        name: "F8",
        key_index: 9,
    },
    KeyCap {
        usage: 0x42,
        name: "F9",
        key_index: 10,
    },
    KeyCap {
        usage: 0x43,
        name: "F10",
        key_index: 11,
    },
    KeyCap {
        usage: 0x44,
        name: "F11",
        key_index: 12,
    },
    KeyCap {
        usage: 0x45,
        name: "F12",
        key_index: 13,
    },
    KeyCap {
        usage: 0x46,
        name: "PrintScreen",
        key_index: 112,
    },
    KeyCap {
        usage: 0x47,
        name: "ScrollLock",
        key_index: 113,
    },
    KeyCap {
        usage: 0x48,
        name: "Pause",
        key_index: 115,
    },
    // Row 1 — number row (`ai-docs/key-map.md:40-64`).
    KeyCap {
        usage: 0x35,
        name: "Backquote",
        key_index: 19,
    },
    KeyCap {
        usage: 0x1E,
        name: "1",
        key_index: 20,
    },
    KeyCap {
        usage: 0x1F,
        name: "2",
        key_index: 21,
    },
    KeyCap {
        usage: 0x20,
        name: "3",
        key_index: 22,
    },
    KeyCap {
        usage: 0x21,
        name: "4",
        key_index: 23,
    },
    KeyCap {
        usage: 0x22,
        name: "5",
        key_index: 24,
    },
    KeyCap {
        usage: 0x23,
        name: "6",
        key_index: 25,
    },
    KeyCap {
        usage: 0x24,
        name: "7",
        key_index: 26,
    },
    KeyCap {
        usage: 0x25,
        name: "8",
        key_index: 27,
    },
    KeyCap {
        usage: 0x26,
        name: "9",
        key_index: 28,
    },
    KeyCap {
        usage: 0x27,
        name: "0",
        key_index: 29,
    },
    KeyCap {
        usage: 0x2D,
        name: "Minus",
        key_index: 30,
    },
    KeyCap {
        usage: 0x2E,
        name: "Equal",
        key_index: 31,
    },
    KeyCap {
        usage: 0x2A,
        name: "Backspace",
        key_index: 103,
    },
    KeyCap {
        usage: 0x49,
        name: "Insert",
        key_index: 116,
    },
    KeyCap {
        usage: 0x4A,
        name: "Home",
        key_index: 117,
    },
    KeyCap {
        usage: 0x4B,
        name: "PageUp",
        key_index: 118,
    },
    KeyCap {
        usage: 0x53,
        name: "NumLock",
        key_index: 32,
    },
    KeyCap {
        usage: 0x54,
        name: "NumpadDivide",
        key_index: 33,
    },
    KeyCap {
        usage: 0x55,
        name: "NumpadMultiply",
        key_index: 34,
    },
    KeyCap {
        usage: 0x56,
        name: "NumpadSubtract",
        key_index: 122,
    },
    // Row 2 — QWERTY (`ai-docs/key-map.md:66-90`).
    KeyCap {
        usage: 0x2B,
        name: "Tab",
        key_index: 37,
    },
    KeyCap {
        usage: 0x14,
        name: "Q",
        key_index: 38,
    },
    KeyCap {
        usage: 0x1A,
        name: "W",
        key_index: 39,
    },
    KeyCap {
        usage: 0x08,
        name: "E",
        key_index: 40,
    },
    KeyCap {
        usage: 0x15,
        name: "R",
        key_index: 41,
    },
    KeyCap {
        usage: 0x17,
        name: "T",
        key_index: 42,
    },
    KeyCap {
        usage: 0x1C,
        name: "Y",
        key_index: 43,
    },
    KeyCap {
        usage: 0x18,
        name: "U",
        key_index: 44,
    },
    KeyCap {
        usage: 0x0C,
        name: "I",
        key_index: 45,
    },
    KeyCap {
        usage: 0x12,
        name: "O",
        key_index: 46,
    },
    KeyCap {
        usage: 0x13,
        name: "P",
        key_index: 47,
    },
    KeyCap {
        usage: 0x2F,
        name: "BracketLeft",
        key_index: 48,
    },
    KeyCap {
        usage: 0x30,
        name: "BracketRight",
        key_index: 49,
    },
    KeyCap {
        usage: 0x31,
        name: "Backslash",
        key_index: 67,
    },
    KeyCap {
        usage: 0x4C,
        name: "Delete",
        key_index: 119,
    },
    KeyCap {
        usage: 0x4D,
        name: "End",
        key_index: 120,
    },
    KeyCap {
        usage: 0x4E,
        name: "PageDown",
        key_index: 121,
    },
    KeyCap {
        usage: 0x5F,
        name: "Numpad7",
        key_index: 50,
    },
    KeyCap {
        usage: 0x60,
        name: "Numpad8",
        key_index: 51,
    },
    KeyCap {
        usage: 0x61,
        name: "Numpad9",
        key_index: 52,
    },
    KeyCap {
        usage: 0x57,
        name: "NumpadAdd",
        key_index: 123,
    },
    // Row 3 — home row (`ai-docs/key-map.md:92-111`).
    KeyCap {
        usage: 0x39,
        name: "CapsLock",
        key_index: 55,
    },
    KeyCap {
        usage: 0x04,
        name: "A",
        key_index: 56,
    },
    KeyCap {
        usage: 0x16,
        name: "S",
        key_index: 57,
    },
    KeyCap {
        usage: 0x07,
        name: "D",
        key_index: 58,
    },
    KeyCap {
        usage: 0x09,
        name: "F",
        key_index: 59,
    },
    KeyCap {
        usage: 0x0A,
        name: "G",
        key_index: 60,
    },
    KeyCap {
        usage: 0x0B,
        name: "H",
        key_index: 61,
    },
    KeyCap {
        usage: 0x0D,
        name: "J",
        key_index: 62,
    },
    KeyCap {
        usage: 0x0E,
        name: "K",
        key_index: 63,
    },
    KeyCap {
        usage: 0x0F,
        name: "L",
        key_index: 64,
    },
    KeyCap {
        usage: 0x33,
        name: "Semicolon",
        key_index: 65,
    },
    KeyCap {
        usage: 0x34,
        name: "Quote",
        key_index: 66,
    },
    KeyCap {
        usage: 0x28,
        name: "Enter",
        key_index: 85,
    },
    KeyCap {
        usage: 0x5C,
        name: "Numpad4",
        key_index: 68,
    },
    KeyCap {
        usage: 0x5D,
        name: "Numpad5",
        key_index: 69,
    },
    KeyCap {
        usage: 0x5E,
        name: "Numpad6",
        key_index: 70,
    },
    // Row 4 — shift row (`ai-docs/key-map.md:113-133`).
    KeyCap {
        usage: 0xE1,
        name: "ShiftLeft",
        key_index: 73,
    },
    KeyCap {
        usage: 0x1D,
        name: "Z",
        key_index: 74,
    },
    KeyCap {
        usage: 0x1B,
        name: "X",
        key_index: 75,
    },
    KeyCap {
        usage: 0x06,
        name: "C",
        key_index: 76,
    },
    KeyCap {
        usage: 0x19,
        name: "V",
        key_index: 77,
    },
    KeyCap {
        usage: 0x05,
        name: "B",
        key_index: 78,
    },
    KeyCap {
        usage: 0x11,
        name: "N",
        key_index: 79,
    },
    KeyCap {
        usage: 0x10,
        name: "M",
        key_index: 80,
    },
    KeyCap {
        usage: 0x36,
        name: "Comma",
        key_index: 81,
    },
    KeyCap {
        usage: 0x37,
        name: "Period",
        key_index: 82,
    },
    KeyCap {
        usage: 0x38,
        name: "Slash",
        key_index: 83,
    },
    KeyCap {
        usage: 0xE5,
        name: "ShiftRight",
        key_index: 84,
    },
    KeyCap {
        usage: 0x52,
        name: "ArrowUp",
        key_index: 101,
    },
    KeyCap {
        usage: 0x59,
        name: "Numpad1",
        key_index: 86,
    },
    KeyCap {
        usage: 0x5A,
        name: "Numpad2",
        key_index: 87,
    },
    KeyCap {
        usage: 0x5B,
        name: "Numpad3",
        key_index: 88,
    },
    KeyCap {
        usage: 0x58,
        name: "NumpadEnter",
        key_index: 106,
    },
    // Row 5 — bottom row (`ai-docs/key-map.md:135-151`).
    KeyCap {
        usage: 0xE0,
        name: "ControlLeft",
        key_index: 91,
    },
    KeyCap {
        usage: 0xE3,
        name: "MetaLeft",
        key_index: 92,
    },
    KeyCap {
        usage: 0xE2,
        name: "AltLeft",
        key_index: 93,
    },
    KeyCap {
        usage: 0x2C,
        name: "Space",
        key_index: 94,
    },
    KeyCap {
        usage: 0xE6,
        name: "AltRight",
        key_index: 95,
    },
    KeyCap {
        usage: 0xAF,
        name: "Fn",
        key_index: 96,
    },
    KeyCap {
        usage: 0x65,
        name: "Menu",
        key_index: 97,
    },
    KeyCap {
        usage: 0xE4,
        name: "ControlRight",
        key_index: 98,
    },
    KeyCap {
        usage: 0x50,
        name: "ArrowLeft",
        key_index: 99,
    },
    KeyCap {
        usage: 0x51,
        name: "ArrowDown",
        key_index: 100,
    },
    KeyCap {
        usage: 0x4F,
        name: "ArrowRight",
        key_index: 102,
    },
    KeyCap {
        usage: 0x62,
        name: "Numpad0",
        key_index: 104,
    },
    KeyCap {
        usage: 0x63,
        name: "NumpadDecimal",
        key_index: 105,
    },
];

/// **ISO has no published LED/key index table.** This constant is the
/// machine-checkable form of that statement.
///
/// `docs/MACOS-800A.md:139` — "The slot table is ANSI only and was verified
/// there with WASD and E; the ISO key left of Z (slot 98) has no LED index."
/// `ai-docs/key-map.md:159` — the only published table is "108 (full-size
/// layout including numpad)", i.e. ANSI. No upstream document, fork or issue
/// referenced by either project publishes an ISO `key_index`, so none is
/// invented here: [`key_index_of_name`] returns `None` for ISO-only keys and a
/// caller must treat an ISO board as unsupported for onboard remap/LED work.
pub const ISO_LAYOUT_SUPPORTED: bool = false;

/// Look up a key by HID usage code.
pub fn key_index_of_usage(usage: u8) -> Option<u8> {
    KEY_CAPS
        .iter()
        .find(|k| k.usage == usage)
        .map(|k| k.key_index)
}

/// Look up a key by the vendor's printed name (case sensitive, as in
/// `ai-docs/key-map.md`).
///
/// Returns `None` for ISO-only keys such as `IntlBackslash`, because no
/// published index exists for them — see [`ISO_LAYOUT_SUPPORTED`].
pub fn key_index_of_name(name: &str) -> Option<u8> {
    KEY_CAPS
        .iter()
        .find(|k| k.name == name)
        .map(|k| k.key_index)
}

/// Encode the 576-byte FeatureFf13 key table from **key names**.
///
/// This is the documented order: the slot is `key_index × 4` and
/// `key_index == light_index` on this board, with the full ANSI table
/// published by `gha-projects/ak820-mac docs/PROTOCOL.md:78-96` (Esc 1, F1 2 …
/// Backspace 103, Numpad 0 104 …) and by `parsiya/f108-pro
/// ai-docs/key-map.md:5-16,20-160` ("Light index matches key index 1:1",
/// 108 keys, gaps at 14–18, 35–36, 53–54, 71–72, 89–90). Slot bytes are
/// `[type, p1, p2, 0]` with `00 00 00 00` = factory
/// (`docs/PROTOCOL.md:98-113`).
///
/// **ANSI only.** The published table has no ISO column: `docs/MACOS-800A.md:139`
/// says the slot table "is ANSI only … the ISO key left of Z (slot 98) has no
/// LED index", and in ANSI slot 98 is right Ctrl (`ai-docs/key-map.md:146`), so
/// shifting the ANSI indices would rename every key after Z. A name outside the
/// published table — including ISO-only keys such as `IntlBackslash` — is
/// refused with [`Error::AnsiOnly`] rather than guessed. The ISO path stays
/// closed; see [`ISO_LAYOUT_SUPPORTED`].
///
/// The trailer `AA 55` is written at 574 by [`encode_remap_table`], as in
/// `docs/PROTOCOL.md:94-96`.
pub fn encode_ansi_keymap(
    entries: &[(&str, FeatureKeyAction)],
) -> Result<[u8; FEATURE_REMAP_BYTES]> {
    let mut resolved: Vec<(u8, FeatureKeyAction)> = Vec::with_capacity(entries.len());
    for (name, action) in entries {
        let index = key_index_of_name(name).ok_or_else(|| Error::AnsiOnly((*name).to_string()))?;
        resolved.push((index, *action));
    }
    encode_remap_table(&resolved)
}

/// Decode a 576-byte FeatureFf13 table into `(key_index, action)` pairs.
///
/// The key index is the slot number; map it to a name through [`KEY_CAPS`].
/// Decoding accepts any index 1..=123 because a read-back from a board may use
/// an index this crate does not name, and dropping it would hide data.
///
/// `gha-projects/ak820-mac docs/PROTOCOL.md:78-113`;
/// `parsiya/f108-pro ai-docs/key-map.md:5-16,20-160`.
pub fn decode_ansi_keymap(
    table: &[u8; FEATURE_REMAP_BYTES],
) -> Result<Vec<(u8, FeatureKeyAction)>> {
    decode_remap_table(table)
}

/// HID modifier usage (0xE0–0xE7) → the bitmask the remap slot carries.
///
/// `ai-docs/key-remap-protocol.md:141-144` — `0xE0`→`0x01` … `0xE7`→`0x80`.
pub const fn modifier_bit(hid_usage: u8) -> Option<u8> {
    if hid_usage >= 0xE0 && hid_usage <= 0xE7 {
        Some(1u8 << (hid_usage - 0xE0))
    } else {
        None
    }
}

/// Named special functions, action type `0x01`.
///
/// `ai-docs/key-remap-protocol.md:93-105`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpecialFunction {
    /// `01 01`.
    NumLock,
    /// `01 04`.
    ScrollLock,
    /// `01 02`.
    CapsLock,
    /// `01 03` — "Insert toggle".
    InsertToggle,
    /// `03 01`.
    Calculator,
    /// `03 FF` — "Lock PC".
    LockPc,
    /// `01 08` — "App switch (Alt+Tab)".
    AppSwitch,
    /// `01 10` — upstream calls it "System function 8" and gives no meaning.
    SystemFunction8,
    /// A pair the document does not name, preserved verbatim.
    Other {
        /// First parameter.
        param1: u8,
        /// Second parameter.
        param2: u8,
    },
}

impl SpecialFunction {
    /// The two parameter bytes.
    pub const fn params(self) -> (u8, u8) {
        match self {
            SpecialFunction::NumLock => (0x01, 0x01),
            SpecialFunction::ScrollLock => (0x01, 0x04),
            SpecialFunction::CapsLock => (0x01, 0x02),
            SpecialFunction::InsertToggle => (0x01, 0x03),
            SpecialFunction::Calculator => (0x03, 0x01),
            SpecialFunction::LockPc => (0x03, 0xFF),
            SpecialFunction::AppSwitch => (0x01, 0x08),
            SpecialFunction::SystemFunction8 => (0x01, 0x10),
            SpecialFunction::Other { param1, param2 } => (param1, param2),
        }
    }

    /// Decode a parameter pair.
    pub const fn from_params(param1: u8, param2: u8) -> Self {
        match (param1, param2) {
            (0x01, 0x01) => SpecialFunction::NumLock,
            (0x01, 0x04) => SpecialFunction::ScrollLock,
            (0x01, 0x02) => SpecialFunction::CapsLock,
            (0x01, 0x03) => SpecialFunction::InsertToggle,
            (0x03, 0x01) => SpecialFunction::Calculator,
            (0x03, 0xFF) => SpecialFunction::LockPc,
            (0x01, 0x08) => SpecialFunction::AppSwitch,
            (0x01, 0x10) => SpecialFunction::SystemFunction8,
            other => SpecialFunction::Other {
                param1: other.0,
                param2: other.1,
            },
        }
    }
}

/// One key's binding inside the family-B table.
///
/// Action type values are the document's, not the family-A `PageType` enum:
/// `04 11`/`04 27` slots use a *different* numbering (`07` is mouse, `02` is
/// key+modifier, there is no consumer-page 3/4 confusion because consumer is
/// `03`). Confusing the two was already a documented foot-gun on family A
/// (`docs/PROTOCOL.md:302-311`), so the types are kept separate on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeatureKeyAction {
    /// `00 00 00 00`: keep the default binding.
    Default,
    /// `01 p1 p2 00`: lock / system function.
    Special {
        /// Which special function.
        function: SpecialFunction,
    },
    /// `02 mods usage 00`: a key, optionally with modifiers.
    KeyCombo {
        /// Modifier bitmask, see [`modifier_bit`].
        modifiers: u8,
        /// HID usage of the target key; `0` when only a modifier is remapped.
        usage: u8,
    },
    /// `03 usage 00 00`: consumer-page (multimedia) usage.
    Consumer {
        /// USB HID Consumer Page usage code.
        usage: u8,
    },
    /// `05 02 sub 00`: profile switch / lock family.
    ProfileSwitch {
        /// Sub-value from the source data; semantics not established.
        sub: u8,
    },
    /// `06 index loops extra`: run macro `index`.
    Macro {
        /// 0-based position in the device macro list.
        index: u8,
        /// Loop-count parameter.
        loops: u8,
        /// Additional parameter.
        extra: u8,
    },
    /// `07 p1 p2 p3`: mouse button / scroll.
    Mouse {
        /// First mouse parameter.
        param1: u8,
        /// Second mouse parameter.
        param2: u8,
        /// Third mouse parameter.
        param3: u8,
    },
    /// An action the typed variants cannot express, preserved byte for byte.
    ///
    /// Types `0x04` and `0x08..=0xFF` always land here, and so does a
    /// documented type whose reserved bytes are not zero — decoding never
    /// discards a byte it does not understand. The encoder writes the four
    /// bytes as given and claims no meaning for them.
    Raw {
        /// Wire byte 0.
        kind: u8,
        /// Wire byte 1.
        param1: u8,
        /// Wire byte 2.
        param2: u8,
        /// Wire byte 3.
        param3: u8,
    },
}

impl FeatureKeyAction {
    /// Wire bytes, `[action, param1, param2, param3]`.
    ///
    /// `ai-docs/key-remap-protocol.md:78-86,110-118,168-176,192-220`.
    pub fn to_bytes(self) -> [u8; FEATURE_REMAP_SLOT_BYTES] {
        match self {
            FeatureKeyAction::Default => [0, 0, 0, 0],
            FeatureKeyAction::Special { function } => {
                let (p1, p2) = function.params();
                [0x01, p1, p2, 0x00]
            }
            FeatureKeyAction::KeyCombo { modifiers, usage } => [0x02, modifiers, usage, 0x00],
            FeatureKeyAction::Consumer { usage } => [0x03, usage, 0x00, 0x00],
            FeatureKeyAction::ProfileSwitch { sub } => [0x05, 0x02, sub, 0x00],
            FeatureKeyAction::Macro {
                index,
                loops,
                extra,
            } => [0x06, index, loops, extra],
            FeatureKeyAction::Mouse {
                param1,
                param2,
                param3,
            } => [0x07, param1, param2, param3],
            FeatureKeyAction::Raw {
                kind,
                param1,
                param2,
                param3,
            } => [kind, param1, param2, param3],
        }
    }

    /// Parse four wire bytes.
    ///
    /// A documented type decodes to its typed variant **only when the bytes
    /// the document leaves unused are zero**. Anything else becomes
    /// [`FeatureKeyAction::Raw`], so a capture with junk in a reserved byte is
    /// preserved rather than silently zeroed on the way back out.
    pub fn from_bytes(bytes: [u8; FEATURE_REMAP_SLOT_BYTES]) -> Result<Self> {
        let [kind, p1, p2, p3] = bytes;
        Ok(match kind {
            0x00 if bytes == [0, 0, 0, 0] => FeatureKeyAction::Default,
            0x01 if p3 == 0 => FeatureKeyAction::Special {
                function: SpecialFunction::from_params(p1, p2),
            },
            0x02 if p3 == 0 => FeatureKeyAction::KeyCombo {
                modifiers: p1,
                usage: p2,
            },
            0x03 if p2 == 0 && p3 == 0 => FeatureKeyAction::Consumer { usage: p1 },
            0x05 if p1 == 0x02 && p3 == 0 => FeatureKeyAction::ProfileSwitch { sub: p2 },
            0x06 => FeatureKeyAction::Macro {
                index: p1,
                loops: p2,
                extra: p3,
            },
            0x07 => FeatureKeyAction::Mouse {
                param1: p1,
                param2: p2,
                param3: p3,
            },
            kind => FeatureKeyAction::Raw {
                kind,
                param1: p1,
                param2: p2,
                param3: p3,
            },
        })
    }

    /// Convenience: a plain key remap with no modifiers.
    pub const fn key(usage: u8) -> Self {
        FeatureKeyAction::KeyCombo {
            modifiers: 0,
            usage,
        }
    }

    /// Convenience: a modifier-only remap, e.g. CapsLock → Left Ctrl as
    /// `02 01 00 00` (`ai-docs/key-remap-protocol.md:133-139,148-149`).
    pub const fn modifier(hid_usage: u8) -> Option<Self> {
        match modifier_bit(hid_usage) {
            Some(modifiers) => Some(FeatureKeyAction::KeyCombo {
                modifiers,
                usage: 0,
            }),
            None => None,
        }
    }
}

/// Encode a table from `(key_index, action)` pairs.
///
/// Unmentioned slots stay zero, the reserved tail is zero, and the trailer is
/// written at 574. Indices outside 1..=123 are refused rather than silently
/// dropped: a caller that asks to remap the trailer region has a bug, and the
/// firmware would accept the write and then misbehave.
pub fn encode_remap_table(entries: &[(u8, FeatureKeyAction)]) -> Result<[u8; FEATURE_REMAP_BYTES]> {
    let mut out = [0u8; FEATURE_REMAP_BYTES];
    FEATURE_REMAP_TRAILER.write_at(&mut out, FEATURE_REMAP_TRAILER_OFFSET)?;
    for (index, action) in entries {
        let off = slot_offset(*index)?;
        out[off..off + FEATURE_REMAP_SLOT_BYTES].copy_from_slice(&action.to_bytes());
    }
    Ok(out)
}

/// Decode the used slots of a table.
///
/// Slots 1..=123 that are all zero are skipped, because zero means "no
/// remap". The trailer is not validated: vendor builds disagree about its byte
/// order elsewhere in the protocol
/// ([`BankFlavour`](crate::perkey::BankFlavour)) and a read-back from a board
/// that writes it the other way should still decode.
pub fn decode_remap_table(table: &[u8]) -> Result<Vec<(u8, FeatureKeyAction)>> {
    if table.len() < FEATURE_REMAP_BYTES {
        return Err(Error::ShortBuffer {
            needed: FEATURE_REMAP_BYTES,
            got: table.len(),
        });
    }
    let mut out = Vec::new();
    for index in FEATURE_REMAP_FIRST_SLOT..=FEATURE_REMAP_LAST_SLOT {
        let off = usize::from(index) * FEATURE_REMAP_SLOT_BYTES;
        let slot: [u8; 4] = table[off..off + 4].try_into().expect("4-byte slot");
        if slot == [0, 0, 0, 0] {
            continue;
        }
        out.push((index, FeatureKeyAction::from_bytes(slot)?));
    }
    Ok(out)
}

/// Split a table into the nine raw 64-byte reports the session sends.
///
/// `ai-docs/key-remap-protocol.md:15-16` — "split into nine 64-byte feature
/// reports"; `:263-265` — "Packet 1: bytes 0-63 (slots 0-15), Packet 2:
/// bytes 64-127 (slots 16-31)".
pub fn remap_blocks(table: &[u8; FEATURE_REMAP_BYTES]) -> [[u8; PACKET_LEN]; FEATURE_REMAP_BLOCKS] {
    let mut blocks = [[0u8; PACKET_LEN]; FEATURE_REMAP_BLOCKS];
    for (i, block) in blocks.iter_mut().enumerate() {
        let start = i * PACKET_LEN;
        block.copy_from_slice(&table[start..start + PACKET_LEN]);
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_constants_match_the_document() {
        assert_eq!(FEATURE_REMAP_BYTES, 576, "0x240");
        assert_eq!(FEATURE_REMAP_SLOTS, 144);
        assert_eq!(FEATURE_REMAP_BLOCKS, 9);
        assert_eq!(FEATURE_REMAP_LAST_SLOT, 123, "offset 0x1EC is slot 123");
        assert_eq!(FEATURE_REMAP_PADDING_START, 0x1F0);
        assert_eq!(FEATURE_REMAP_TRAILER_OFFSET, 0x23E);
        assert_eq!(FEATURE_REMAP_LAST_SLOT as usize * 4, 0x1EC);
    }

    #[test]
    fn slot_zero_is_unused_and_out_of_range_indices_are_refused() {
        assert!(slot_offset(0).is_err());
        assert_eq!(slot_offset(1).unwrap(), 4);
        assert_eq!(slot_offset(123).unwrap(), 0x1EC);
        assert!(slot_offset(124).is_err());
        assert!(matches!(
            slot_offset(200),
            Err(Error::OutOfRange {
                field: "family-B key_index",
                ..
            })
        ));
    }

    #[test]
    fn init_packet_carries_0x09_at_byte_eight() {
        for (layer, cmd) in [(RemapLayer::Base, 0x11u8), (RemapLayer::Fn, 0x27)] {
            let p = layer.init_packet();
            assert_eq!(&p[..3], &[0x04, cmd, 0x00]);
            assert_eq!(p[8], 0x09);
            assert_eq!(p[9], 0x00);
            assert_eq!(&p[2..8], &[0u8; 6]);
            assert_eq!(&p[10..], &[0u8; 54][..]);
        }
        assert_eq!(RemapLayer::Base.command(), FEATURE_CMD_REMAP);
        assert_eq!(RemapLayer::Fn.command(), FEATURE_CMD_REMAP_FN);
    }

    #[test]
    fn documented_slot_examples_encode_exactly() {
        // "CapsLock -> A: 02 00 04 00" (key-remap-protocol.md:148)
        assert_eq!(
            FeatureKeyAction::key(0x04).to_bytes(),
            [0x02, 0x00, 0x04, 0x00]
        );
        // "CapsLock -> Left Ctrl: 02 01 00 00" (:149)
        assert_eq!(
            FeatureKeyAction::modifier(0xE0).unwrap().to_bytes(),
            [0x02, 0x01, 0x00, 0x00]
        );
        // "Key -> Ctrl+C: 02 01 06 00" (:150)
        assert_eq!(
            FeatureKeyAction::KeyCombo {
                modifiers: 0x01,
                usage: 0x06
            }
            .to_bytes(),
            [0x02, 0x01, 0x06, 0x00]
        );
        // "Win+D: 02 08 07", "Ctrl+W: 02 01 1A" (:157,160)
        assert_eq!(
            FeatureKeyAction::KeyCombo {
                modifiers: 0x08,
                usage: 0x07
            }
            .to_bytes()[..3],
            [0x02, 0x08, 0x07]
        );
        // "Sub-ID 5: 02 04 2B | Alt+Tab" (:161)
        assert_eq!(
            FeatureKeyAction::KeyCombo {
                modifiers: 0x04,
                usage: 0x2B
            }
            .to_bytes()[..3],
            [0x02, 0x04, 0x2B]
        );
        // Special function table (:96-105).
        assert_eq!(
            FeatureKeyAction::Special {
                function: SpecialFunction::LockPc
            }
            .to_bytes(),
            [0x01, 0x03, 0xFF, 0x00]
        );
        assert_eq!(
            FeatureKeyAction::Special {
                function: SpecialFunction::NumLock
            }
            .to_bytes(),
            [0x01, 0x01, 0x01, 0x00]
        );
        // Consumer table (:180-188).
        assert_eq!(
            FeatureKeyAction::Consumer { usage: 0xCD }.to_bytes(),
            [0x03, 0xCD, 0x00, 0x00]
        );
        // Macro slot (:203-209).
        assert_eq!(
            FeatureKeyAction::Macro {
                index: 3,
                loops: 1,
                extra: 0
            }
            .to_bytes(),
            [0x06, 0x03, 0x01, 0x00]
        );
        // Profile switch (:192-198).
        assert_eq!(
            FeatureKeyAction::ProfileSwitch { sub: 9 }.to_bytes(),
            [0x05, 0x02, 0x09, 0x00]
        );
        // Mouse (type 0x07, :214-220).
        assert_eq!(
            FeatureKeyAction::Mouse {
                param1: 1,
                param2: 2,
                param3: 3
            }
            .to_bytes(),
            [0x07, 0x01, 0x02, 0x03]
        );
    }

    #[test]
    fn caps_lock_to_left_ctrl_lands_at_the_documented_offset() {
        // "At offset 220 (55*4): 02 01 00 00" (key-remap-protocol.md:267)
        let table = encode_remap_table(&[(55, FeatureKeyAction::modifier(0xE0).unwrap())]).unwrap();
        assert_eq!(&table[220..224], &[0x02, 0x01, 0x00, 0x00]);
        // Everything else except the trailer stays zero.
        assert!(table[..220].iter().all(|b| *b == 0));
        assert!(table[224..574].iter().all(|b| *b == 0));
        assert_eq!(&table[574..], &[0xAA, 0x55]);
    }

    #[test]
    fn trailer_sits_at_574_and_the_reserved_tail_stays_zero() {
        let table = encode_remap_table(&[(1, FeatureKeyAction::key(0x29))]).unwrap();
        assert_eq!(&table[4..8], &[0x02, 0x00, 0x29, 0x00]);
        assert_eq!(
            &table[FEATURE_REMAP_PADDING_START..FEATURE_REMAP_TRAILER_OFFSET],
            &[0u8; 78]
        );
        assert_eq!(&table[FEATURE_REMAP_TRAILER_OFFSET..], &[0xAA, 0x55]);
    }

    #[test]
    fn every_documented_action_type_round_trips() {
        // `Default` is all-zero, and zero means "no remap", so it is not a
        // decodable entry — it is only ever the absence of one.
        let table = encode_remap_table(&[(1, FeatureKeyAction::Default)]).unwrap();
        assert_eq!(&table[4..8], &[0, 0, 0, 0]);
        assert!(decode_remap_table(&table).unwrap().is_empty());

        let actions = [
            FeatureKeyAction::Special {
                function: SpecialFunction::AppSwitch,
            },
            FeatureKeyAction::Special {
                function: SpecialFunction::Other {
                    param1: 0x09,
                    param2: 0x42,
                },
            },
            FeatureKeyAction::KeyCombo {
                modifiers: 0x81,
                usage: 0x1A,
            },
            FeatureKeyAction::Consumer { usage: 0xE9 },
            FeatureKeyAction::ProfileSwitch { sub: 2 },
            FeatureKeyAction::Macro {
                index: 12,
                loops: 3,
                extra: 1,
            },
            FeatureKeyAction::Mouse {
                param1: 0xFF,
                param2: 0,
                param3: 7,
            },
            FeatureKeyAction::Raw {
                kind: 0x04,
                param1: 1,
                param2: 2,
                param3: 3,
            },
            FeatureKeyAction::Raw {
                kind: 0x2A,
                param1: 0,
                param2: 0,
                param3: 0,
            },
        ];
        for (i, action) in actions.iter().enumerate() {
            let index = i as u8 + 1;
            let table = encode_remap_table(&[(index, *action)]).unwrap();
            let decoded = decode_remap_table(&table).unwrap();
            assert_eq!(decoded.len(), 1, "{action:?}");
            assert_eq!(decoded[0], (index, *action), "{action:?}");
        }
    }

    #[test]
    fn decoding_is_total_and_reencoding_is_identity() {
        // Every byte pattern of a slot must survive decode -> encode: either
        // it is a documented type with its reserved bytes zero, or it decodes
        // as Raw and comes back verbatim.
        for kind in [0x00u8, 0x01, 0x02, 0x03, 0x05, 0x06, 0x07, 0x04, 0x09, 0xFF] {
            for p1 in [0u8, 0x01, 0x02, 0xFF] {
                for p2 in [0u8, 0x03] {
                    for p3 in [0u8, 0x05] {
                        let bytes = [kind, p1, p2, p3];
                        let action = FeatureKeyAction::from_bytes(bytes).unwrap();
                        assert_eq!(action.to_bytes(), bytes, "{bytes:02X?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_dirty_reserved_byte_decodes_as_raw_instead_of_being_zeroed() {
        // Type 0x02 has byte 3 unused; a capture with 0x03 there is not a
        // KeyCombo the encoder could reproduce, so it stays Raw.
        assert_eq!(
            FeatureKeyAction::from_bytes([0x02, 0x00, 0x04, 0x03]).unwrap(),
            FeatureKeyAction::Raw {
                kind: 0x02,
                param1: 0x00,
                param2: 0x04,
                param3: 0x03
            }
        );
        // Clean bytes still take the typed path.
        assert_eq!(
            FeatureKeyAction::from_bytes([0x02, 0x00, 0x04, 0x00]).unwrap(),
            FeatureKeyAction::KeyCombo {
                modifiers: 0,
                usage: 4
            }
        );
        // Type 0x05 must carry 0x02 at byte 1 to be a profile switch.
        assert!(matches!(
            FeatureKeyAction::from_bytes([0x05, 0x03, 0x01, 0x00]).unwrap(),
            FeatureKeyAction::Raw { kind: 0x05, .. }
        ));
    }

    #[test]
    fn nine_blocks_cover_the_table_in_order() {
        let mut table = [0u8; FEATURE_REMAP_BYTES];
        for (i, b) in table.iter_mut().enumerate() {
            *b = (i % 251) as u8;
        }
        let blocks = remap_blocks(&table);
        assert_eq!(blocks.len(), 9);
        assert_eq!(blocks[0][0], table[0]);
        assert_eq!(blocks[3][28], table[220], "slot 55 lives in block 3");
        assert_eq!(blocks[8][63], table[575]);
        // Reassembly is the inverse.
        let mut rebuilt = [0u8; FEATURE_REMAP_BYTES];
        for (i, block) in blocks.iter().enumerate() {
            rebuilt[i * 64..(i + 1) * 64].copy_from_slice(block);
        }
        assert_eq!(rebuilt, table);
    }

    #[test]
    fn decode_rejects_short_input() {
        assert_eq!(
            decode_remap_table(&[0u8; 575]),
            Err(Error::ShortBuffer {
                needed: 576,
                got: 575
            })
        );
    }

    #[test]
    fn key_index_table_is_unique_and_inside_the_used_range() {
        let mut indices: Vec<u8> = KEY_CAPS.iter().map(|k| k.key_index).collect();
        let count = indices.len();
        indices.sort_unstable();
        indices.dedup();
        assert_eq!(indices.len(), count, "duplicate key_index in KEY_CAPS");
        assert!(*indices.first().unwrap() >= FEATURE_REMAP_FIRST_SLOT);
        assert!(*indices.last().unwrap() <= FEATURE_REMAP_LAST_SLOT);

        let mut usages: Vec<u8> = KEY_CAPS.iter().map(|k| k.usage).collect();
        let n = usages.len();
        usages.sort_unstable();
        usages.dedup();
        assert_eq!(usages.len(), n, "duplicate HID usage in KEY_CAPS");
    }

    #[test]
    fn documented_gaps_are_absent_from_the_table() {
        // "no indices 14-18, 35-36, 53-54, 71-72, 89-90" (key-map.md:155-156)
        for gap in [14u8, 15, 16, 17, 18, 35, 36, 53, 54, 71, 72, 89, 90] {
            assert!(
                !KEY_CAPS.iter().any(|k| k.key_index == gap),
                "index {gap} is documented as unused"
            );
        }
    }

    #[test]
    fn published_key_indices_match_the_document() {
        assert_eq!(key_index_of_usage(0x29), Some(1), "Esc");
        assert_eq!(key_index_of_name("Esc"), Some(1));
        assert_eq!(key_index_of_name("CapsLock"), Some(55));
        assert_eq!(key_index_of_name("W"), Some(39));
        assert_eq!(key_index_of_name("A"), Some(56));
        assert_eq!(key_index_of_name("S"), Some(57));
        assert_eq!(key_index_of_name("D"), Some(58));
        assert_eq!(key_index_of_name("Enter"), Some(85));
        assert_eq!(key_index_of_name("Space"), Some(94));
        assert_eq!(key_index_of_name("Backspace"), Some(103));
        assert_eq!(key_index_of_name("NumpadAdd"), Some(123));
        assert_eq!(key_index_of_name("Fn"), Some(96), "vendor code 0xAF");
        assert_eq!(key_index_of_name("PrintScreen"), Some(112));
        // Unknown names never invent an index.
        assert_eq!(key_index_of_name("NoSuchKey"), None);
        assert_eq!(key_index_of_usage(0x00), None);
    }

    #[test]
    fn iso_keys_have_no_published_index() {
        // MACOS-800A.md:139 — the ISO key left of Z has no LED index, so the
        // "ISO is supported" flag and "an ISO key has an index" agree.
        let iso_flag = ISO_LAYOUT_SUPPORTED;
        let iso_lookup = key_index_of_name("IntlBackslash").is_some();
        assert_eq!(iso_flag, iso_lookup);
        assert!(!iso_lookup, "no upstream source publishes an ISO index");
        assert_eq!(key_index_of_usage(0x64), None, "Keyboard Intl'\\ usage");
    }

    #[test]
    fn modifier_bits_follow_the_hid_order() {
        let bits: Vec<Option<u8>> = (0xE0u8..=0xE7).map(modifier_bit).collect();
        assert_eq!(
            bits,
            vec![
                Some(0x01),
                Some(0x02),
                Some(0x04),
                Some(0x08),
                Some(0x10),
                Some(0x20),
                Some(0x40),
                Some(0x80)
            ]
        );
        assert_eq!(modifier_bit(0x04), None);
        assert_eq!(modifier_bit(0xE8), None);
    }

    #[test]
    fn a_full_table_of_every_key_round_trips() {
        let entries: Vec<(u8, FeatureKeyAction)> = KEY_CAPS
            .iter()
            .map(|k| (k.key_index, FeatureKeyAction::key(k.usage)))
            .collect();
        let table = encode_remap_table(&entries).unwrap();
        let mut decoded = decode_remap_table(&table).unwrap();
        decoded.sort_unstable_by_key(|(i, _)| *i);
        let mut expected = entries.clone();
        expected.sort_unstable_by_key(|(i, _)| *i);
        assert_eq!(decoded, expected);
    }
}
