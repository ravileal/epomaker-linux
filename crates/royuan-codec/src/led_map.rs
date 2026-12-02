//! key → LED: which slot of the per-key colour layer belongs to which key.
//!
//! # There is no separate LED table on this family
//!
//! The vendor builds the per-key colour image straight out of the **keymap
//! slot index**. `setLightPic` (`base_1ce4de03.pretty.js:226-238`) allocates
//! `ceil(defaultMatrix.length / 4) × 3` bytes (128 slots × 3 = 384), resolves
//! every edited key with `findIndexInDefaultMatrix(hid, index)` — i.e. its
//! position in the keymap — and writes the colour at `slot * 3`:
//!
//! ```text
//! s[a * 3] = o.r; s[a * 3 + 1] = o.g; s[a * 3 + 2] = o.b;   // a = slot
//! ```
//!
//! The wire frame is `_setLightPic` (`base_1ce4de03.pretty.js:215-225`):
//! `[0x0C, layer, 0xFF, page, len, last, 0, ck]` + 56 payload bytes at byte 8,
//! seven pages, the last one declaring 42 bytes (`378 - 56 * 6`). So the LED
//! index *is* the keymap slot: one byte offset per key, no lookup table in the
//! firmware to discover.
//!
//! The declared 378 bytes are 126 keys × 3 even though the host array is 384
//! (`128 × 3`), i.e. slots 126 and 127 sit past the last declared page. Every
//! slot in [`HE65_V2_SLOTS`] is ≤ 80, so the ambiguity never bites here; a
//! board that populates the top of the matrix would need the declaration
//! resolved first.
//!
//! That is what makes per-key colour possible without a "layout" file — all it
//! needs is the slot each physical key sits in, which is [`crate::keymap`]'s
//! own slot space and is measured, not guessed.
//!
//! # The measured slot table
//!
//! [`HE65_V2_SLOTS`] is the default layer of profile 0 as the board itself
//! reports it: eight `0x8A` pages, `[0x8A, profile, 0xFF, page, son]` with a
//! valid byte-7 checksum, `profile = 0`, `son = 0`, decoded as 128 four-byte
//! slots. Slots that read all zero carry no key and are absent from the table;
//! slot 61 holds a macro config (`[10, 1, 0, 0]`) and 78..80 hold mouse actions
//! (`[3, 0, 0xE9, 0]` and friends) — they are physical keys with an LED too, so
//! they stay in the table with their own [`SlotKind`].
//!
//! The measured default does **not** include the F row or `Esc`; on this board
//! those are not part of the remappable matrix (the Fn layer read with `0x90`
//! answers separately, see [`crate::fn_layer`]). The hub ships its own 65 %
//! layout (`bundle.pretty.js:1932541`, `Common67_beat65`) with a 1-based
//! `matrixIndex`, but its indices do not line up with this board's slots
//! (`1` sits at hub index 7 and at slot 5 here), so it is **not** used as a
//! source: only the bytes the board returned are modelled.
//!
//! # Status
//!
//! The slot table and the LED offset arithmetic are measured/modelled; the
//! colour *write* has not been exercised on this board yet, so
//! [`LedSlot::byte_range`] is the part to trust and a write path over it is
//! "não confirmado" until it is read back.

use serde::{Deserialize, Serialize};

/// Bytes of colour per key: `r`, `g`, `b`, contiguous.
pub const LED_BYTES_PER_KEY: usize = 3;
/// Keymap slots a colour layer can address (`defaultMatrix.length / 4`).
pub const LED_SLOTS: usize = 128;
/// Bytes of the whole colour layer, 384 — what `setLightPic` allocates.
pub const LED_LAYER_BYTES: usize = LED_SLOTS * LED_BYTES_PER_KEY;

/// What a slot does in the default layer.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotKind {
    /// A plain HID usage (`code` is the usage).
    Key,
    /// A mouse action (`code` is the vendor's mouse code).
    Mouse,
    /// A macro reference (`code` is the macro number, from the slot's byte 1).
    Macro,
}

/// One populated keymap slot, i.e. one key and its LED.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedSlot {
    /// Keymap slot, 0-based — also the LED index.
    pub slot: u8,
    pub kind: SlotKind,
    /// HID usage for [`SlotKind::Key`], the vendor code otherwise.
    pub code: u8,
    /// Human label; for keys this is the US-layout name of the usage.
    pub label: &'static str,
}

impl LedSlot {
    /// Byte range of this key inside the 384-byte colour layer.
    pub fn byte_range(&self) -> std::ops::Range<usize> {
        let start = self.slot as usize * LED_BYTES_PER_KEY;
        start..start + LED_BYTES_PER_KEY
    }

    /// The LED index, which is the slot.
    pub fn led_index(&self) -> usize {
        self.slot as usize
    }
}

/// The addressable range of a keymap slot inside the colour layer.
pub fn byte_range(slot: u8) -> Option<std::ops::Range<usize>> {
    if (slot as usize) >= LED_SLOTS {
        return None;
    }
    let start = slot as usize * LED_BYTES_PER_KEY;
    Some(start..start + LED_BYTES_PER_KEY)
}

/// HE65 V2 (3151:5030, gen2) — profile 0, layer 0, measured with `0x8A`.
pub const HE65_V2_SLOTS: &[LedSlot] = &[
    LedSlot { slot: 0, kind: SlotKind::Key, code: 43, label: "Tab" },
    LedSlot { slot: 1, kind: SlotKind::Key, code: 57, label: "CapsLock" },
    LedSlot { slot: 2, kind: SlotKind::Key, code: 225, label: "ShiftLeft" },
    LedSlot { slot: 3, kind: SlotKind::Key, code: 224, label: "ControlLeft" },
    LedSlot { slot: 5, kind: SlotKind::Key, code: 30, label: "1" },
    LedSlot { slot: 6, kind: SlotKind::Key, code: 20, label: "Q" },
    LedSlot { slot: 7, kind: SlotKind::Key, code: 4, label: "A" },
    LedSlot { slot: 9, kind: SlotKind::Key, code: 227, label: "MetaLeft" },
    LedSlot { slot: 11, kind: SlotKind::Key, code: 31, label: "2" },
    LedSlot { slot: 13, kind: SlotKind::Key, code: 22, label: "S" },
    LedSlot { slot: 15, kind: SlotKind::Key, code: 32, label: "3" },
    LedSlot { slot: 16, kind: SlotKind::Key, code: 8, label: "E" },
    LedSlot { slot: 17, kind: SlotKind::Key, code: 7, label: "D" },
    LedSlot { slot: 18, kind: SlotKind::Key, code: 27, label: "X" },
    LedSlot { slot: 21, kind: SlotKind::Key, code: 33, label: "4" },
    LedSlot { slot: 22, kind: SlotKind::Key, code: 21, label: "R" },
    LedSlot { slot: 23, kind: SlotKind::Key, code: 9, label: "F" },
    LedSlot { slot: 24, kind: SlotKind::Key, code: 6, label: "C" },
    LedSlot { slot: 27, kind: SlotKind::Key, code: 34, label: "5" },
    LedSlot { slot: 28, kind: SlotKind::Key, code: 25, label: "V" },
    LedSlot { slot: 31, kind: SlotKind::Key, code: 35, label: "6" },
    LedSlot { slot: 32, kind: SlotKind::Key, code: 28, label: "Y" },
    LedSlot { slot: 33, kind: SlotKind::Key, code: 11, label: "H" },
    LedSlot { slot: 34, kind: SlotKind::Key, code: 5, label: "B" },
    LedSlot { slot: 35, kind: SlotKind::Key, code: 44, label: "Space" },
    LedSlot { slot: 37, kind: SlotKind::Key, code: 36, label: "7" },
    LedSlot { slot: 38, kind: SlotKind::Key, code: 24, label: "U" },
    LedSlot { slot: 39, kind: SlotKind::Key, code: 13, label: "J" },
    LedSlot { slot: 40, kind: SlotKind::Key, code: 17, label: "N" },
    LedSlot { slot: 42, kind: SlotKind::Key, code: 12, label: "I" },
    LedSlot { slot: 43, kind: SlotKind::Key, code: 14, label: "K" },
    LedSlot { slot: 44, kind: SlotKind::Key, code: 16, label: "M" },
    LedSlot { slot: 47, kind: SlotKind::Key, code: 38, label: "9" },
    LedSlot { slot: 48, kind: SlotKind::Key, code: 18, label: "O" },
    LedSlot { slot: 49, kind: SlotKind::Key, code: 15, label: "L" },
    LedSlot { slot: 50, kind: SlotKind::Key, code: 54, label: "Comma" },
    LedSlot { slot: 53, kind: SlotKind::Key, code: 39, label: "0" },
    LedSlot { slot: 54, kind: SlotKind::Key, code: 19, label: "P" },
    LedSlot { slot: 55, kind: SlotKind::Key, code: 51, label: "Semicolon" },
    LedSlot { slot: 57, kind: SlotKind::Key, code: 45, label: "Minus" },
    LedSlot { slot: 58, kind: SlotKind::Key, code: 47, label: "BracketLeft" },
    LedSlot { slot: 59, kind: SlotKind::Key, code: 52, label: "Quote" },
    LedSlot { slot: 60, kind: SlotKind::Key, code: 56, label: "Slash" },
    LedSlot { slot: 61, kind: SlotKind::Macro, code: 1, label: "Macro1" },
    LedSlot { slot: 63, kind: SlotKind::Key, code: 46, label: "Equal" },
    LedSlot { slot: 64, kind: SlotKind::Key, code: 48, label: "BracketRight" },
    LedSlot { slot: 66, kind: SlotKind::Key, code: 229, label: "ShiftRight" },
    LedSlot { slot: 67, kind: SlotKind::Key, code: 80, label: "ArrowLeft" },
    LedSlot { slot: 69, kind: SlotKind::Key, code: 42, label: "Backspace" },
    LedSlot { slot: 70, kind: SlotKind::Key, code: 82, label: "ArrowUp" },
    LedSlot { slot: 71, kind: SlotKind::Key, code: 81, label: "ArrowDown" },
    LedSlot { slot: 74, kind: SlotKind::Key, code: 76, label: "Delete" },
    LedSlot { slot: 75, kind: SlotKind::Key, code: 75, label: "PageUp" },
    LedSlot { slot: 76, kind: SlotKind::Key, code: 78, label: "PageDown" },
    LedSlot { slot: 77, kind: SlotKind::Key, code: 79, label: "ArrowRight" },
    LedSlot { slot: 78, kind: SlotKind::Mouse, code: 233, label: "Mouse233" },
    LedSlot { slot: 79, kind: SlotKind::Mouse, code: 234, label: "Mouse234" },
    LedSlot { slot: 80, kind: SlotKind::Mouse, code: 226, label: "Mouse226" },
];

/// The slot a label names, case-insensitively; first match wins.
pub fn slot_for_label(label: &str) -> Option<&'static LedSlot> {
    HE65_V2_SLOTS
        .iter()
        .find(|slot| slot.label.eq_ignore_ascii_case(label))
}

/// The slot a HID usage sits in, first match wins.
pub fn slot_for_usage(usage: u8) -> Option<&'static LedSlot> {
    HE65_V2_SLOTS
        .iter()
        .find(|slot| slot.kind == SlotKind::Key && slot.code == usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_unique_and_inside_the_layer() {
        let slots: Vec<u8> = HE65_V2_SLOTS.iter().map(|slot| slot.slot).collect();
        let mut sorted = slots.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(slots, sorted, "slots em ordem e sem repetição");
        assert!(!slots.is_empty());
        for slot in HE65_V2_SLOTS {
            let range = slot.byte_range();
            assert!(range.end <= LED_LAYER_BYTES, "slot {slot:?} fora da camada");
            assert_eq!(range.len(), LED_BYTES_PER_KEY);
            assert_eq!(slot.led_index(), slot.slot as usize);
        }
    }

    #[test]
    fn the_led_index_is_the_keymap_slot() {
        // setLightPic grava em slot*3 (base_1ce4de03.pretty.js:226-238).
        assert_eq!(byte_range(0), Some(0..3));
        assert_eq!(byte_range(6), Some(18..21));
        assert_eq!(byte_range(127), Some(381..384));
        assert_eq!(byte_range(128), None);
        let q = slot_for_label("q").expect("Q está na tabela");
        assert_eq!(q.slot, 6);
        assert_eq!(q.byte_range(), 18..21);
        assert_eq!(slot_for_usage(20).map(|slot| slot.label), Some("Q"));
        assert!(slot_for_label("F5").is_none(), "a linha F não está na matriz");
    }

    #[test]
    fn macro_and_mouse_slots_keep_their_led() {
        let macro_slot = slot_for_label("Macro1").expect("slot 61 é macro");
        assert_eq!(macro_slot.kind, SlotKind::Macro);
        assert_eq!(macro_slot.slot, 61);
        assert_eq!(slot_for_label("Mouse233").map(|s| s.slot), Some(78));
    }
}
