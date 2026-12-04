//! The physical grid of the HE65 V2 and the slot order that fills it.
//!
//! The firmware does not number slots in reading order: `keymap-read` returns
//! the keys in the board's own key-table order, which walks the matrix column by
//! column (Esc, Tab, Caps, LShift, LCtrl, then 1, Q, A, LGui, then 2, W, S, Z,
//! LAlt, ...). The slot numbers below are that measured order; the geometry is
//! the 67-key 65% layout the board reports as `Common67_beat65` / `KT`.
//!
//! The pairing is verified against a real read: `REAL_READ_HEX` is the second
//! 512-byte block of `proofs/gen2-he65v2-slot12-accept.keymap.bin` (an actual
//! capture of this board), and the `layout_matches_the_real_read` test asserts
//! that every key sits on the slot whose captured usage names it.
//!
//! Keys the capture leaves empty (the Fn-layer slots, the unused tail of the
//! 128-slot table) have no geometry on purpose: the UI draws them in the
//! matrix strip, not on the keyboard, because inventing a position would make
//! a wrong write look right.

use royuan_codec::keymap::{KeySlot, SLOTS_PER_LAYER};

/// Rows in the 65% grid.
pub const ROWS: usize = 5;
/// Width of the grid in key units (1u = one 1u key).
pub const GRID_WIDTH: f32 = 17.0;

/// Where one slot sits on the physical keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyGeo {
    /// Keymap slot index, 0..128.
    pub slot: u8,
    /// Visual row, 0 = number row.
    pub row: u8,
    /// Left edge in key units.
    pub x: f32,
    /// Width in key units.
    pub w: f32,
    /// The key's name on a stock board (from the captured default keymap).
    pub name: &'static str,
}

/// Slots that are bound on the board but sit outside the 65% block (the three
/// media keys), drawn as a side cluster.
pub const EXTRA_SLOTS: &[u8] = &[90, 91, 92];

/// The 66 keys of the block, in slot order that came off the wire.
pub const HE65_KEYS: &[KeyGeo] = &[
    KeyGeo { slot:   1, row: 0, x: 0.0, w:  1.0, name: "Esc" },
    KeyGeo { slot:   7, row: 0, x: 1.0, w:  1.0, name: "1" },
    KeyGeo { slot:  13, row: 0, x: 2.0, w:  1.0, name: "2" },
    KeyGeo { slot:  19, row: 0, x: 3.0, w:  1.0, name: "3" },
    KeyGeo { slot:  25, row: 0, x: 4.0, w:  1.0, name: "4" },
    KeyGeo { slot:  31, row: 0, x: 5.0, w:  1.0, name: "5" },
    KeyGeo { slot:  37, row: 0, x: 6.0, w:  1.0, name: "6" },
    KeyGeo { slot:  43, row: 0, x: 7.0, w:  1.0, name: "7" },
    KeyGeo { slot:  49, row: 0, x: 8.0, w:  1.0, name: "8" },
    KeyGeo { slot:  55, row: 0, x: 9.0, w:  1.0, name: "9" },
    KeyGeo { slot:  61, row: 0, x: 10.0, w:  1.0, name: "0" },
    KeyGeo { slot:  67, row: 0, x: 11.0, w:  1.0, name: "-" },
    KeyGeo { slot:  73, row: 0, x: 12.0, w:  1.0, name: "=" },
    KeyGeo { slot:  79, row: 0, x: 13.0, w:  1.5, name: "Backspace" },
    KeyGeo { slot:   2, row: 1, x: 0.0, w:  1.5, name: "Tab" },
    KeyGeo { slot:   8, row: 1, x:   1.5, w:  1.0, name: "Q" },
    KeyGeo { slot:  14, row: 1, x:   2.5, w:  1.0, name: "W" },
    KeyGeo { slot:  20, row: 1, x:   3.5, w:  1.0, name: "E" },
    KeyGeo { slot:  26, row: 1, x:   4.5, w:  1.0, name: "R" },
    KeyGeo { slot:  32, row: 1, x:   5.5, w:  1.0, name: "T" },
    KeyGeo { slot:  38, row: 1, x:   6.5, w:  1.0, name: "Y" },
    KeyGeo { slot:  44, row: 1, x:   7.5, w:  1.0, name: "U" },
    KeyGeo { slot:  50, row: 1, x:   8.5, w:  1.0, name: "I" },
    KeyGeo { slot:  56, row: 1, x:   9.5, w:  1.0, name: "O" },
    KeyGeo { slot:  62, row: 1, x:  10.5, w:  1.0, name: "P" },
    KeyGeo { slot:  68, row: 1, x:  11.5, w:  1.0, name: "[" },
    KeyGeo { slot:  74, row: 1, x:  12.5, w:  1.0, name: "]" },
    KeyGeo { slot:  80, row: 1, x:  13.5, w:  1.0, name: "\\" },
    KeyGeo { slot:  86, row: 1, x:  14.5, w:  1.0, name: "Delete" },
    KeyGeo { slot:   3, row: 2, x: 0.0, w: 1.75, name: "Caps Lock" },
    KeyGeo { slot:   9, row: 2, x:  1.75, w:  1.0, name: "A" },
    KeyGeo { slot:  15, row: 2, x:  2.75, w:  1.0, name: "S" },
    KeyGeo { slot:  21, row: 2, x:  3.75, w:  1.0, name: "D" },
    KeyGeo { slot:  27, row: 2, x:  4.75, w:  1.0, name: "F" },
    KeyGeo { slot:  33, row: 2, x:  5.75, w:  1.0, name: "G" },
    KeyGeo { slot:  39, row: 2, x:  6.75, w:  1.0, name: "H" },
    KeyGeo { slot:  45, row: 2, x:  7.75, w:  1.0, name: "J" },
    KeyGeo { slot:  51, row: 2, x:  8.75, w:  1.0, name: "K" },
    KeyGeo { slot:  57, row: 2, x:  9.75, w:  1.0, name: "L" },
    KeyGeo { slot:  63, row: 2, x: 10.75, w:  1.0, name: ";" },
    KeyGeo { slot:  69, row: 2, x: 11.75, w:  1.0, name: "'" },
    KeyGeo { slot:  81, row: 2, x: 12.75, w: 1.75, name: "Enter" },
    KeyGeo { slot:  88, row: 2, x:  14.5, w:  1.0, name: "PgDn" },
    KeyGeo { slot:   4, row: 3, x: 0.0, w: 2.25, name: "LShift" },
    KeyGeo { slot:  16, row: 3, x:  2.25, w:  1.0, name: "Z" },
    KeyGeo { slot:  22, row: 3, x:  3.25, w:  1.0, name: "X" },
    KeyGeo { slot:  28, row: 3, x:  4.25, w:  1.0, name: "C" },
    KeyGeo { slot:  34, row: 3, x:  5.25, w:  1.0, name: "V" },
    KeyGeo { slot:  40, row: 3, x:  6.25, w:  1.0, name: "B" },
    KeyGeo { slot:  46, row: 3, x:  7.25, w:  1.0, name: "N" },
    KeyGeo { slot:  52, row: 3, x:  8.25, w:  1.0, name: "M" },
    KeyGeo { slot:  58, row: 3, x:  9.25, w:  1.0, name: "," },
    KeyGeo { slot:  64, row: 3, x: 10.25, w:  1.0, name: "." },
    KeyGeo { slot:  70, row: 3, x: 11.25, w:  1.0, name: "/" },
    KeyGeo { slot:  82, row: 3, x:  13.5, w:  1.0, name: "Cima" },
    KeyGeo { slot:  87, row: 3, x:  14.5, w:  1.0, name: "PgUp" },
    KeyGeo { slot:   5, row: 4, x: 0.0, w: 1.25, name: "LCtrl" },
    KeyGeo { slot:  11, row: 4, x:  1.25, w: 1.25, name: "LGui" },
    KeyGeo { slot:  17, row: 4, x:   2.5, w: 1.25, name: "LAlt" },
    KeyGeo { slot:  41, row: 4, x:  3.75, w: 6.25, name: "Space" },
    KeyGeo { slot:  65, row: 4, x: 10.0, w: 1.25, name: "RAlt" },
    KeyGeo { slot:  71, row: 4, x: 11.25, w: 1.25, name: "Fn" },
    KeyGeo { slot:  76, row: 4, x:  12.5, w: 1.25, name: "RShift" },
    KeyGeo { slot:  77, row: 4, x: 13.75, w:  1.0, name: "Esquerda" },
    KeyGeo { slot:  83, row: 4, x: 14.75, w:  1.0, name: "Baixo" },
    KeyGeo { slot:  89, row: 4, x: 15.75, w:  1.0, name: "Direita" },
];

impl KeyGeo {
    /// Right edge in key units.
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
}

/// Geometry for a slot, if the slot belongs to the keyboard block.
pub fn key_for_slot(slot: u8) -> Option<&'static KeyGeo> {
    HE65_KEYS.iter().find(|key| key.slot == slot)
}

/// True when the slot is drawn on the keyboard (block or media cluster).
pub fn is_drawn(slot: u8) -> bool {
    key_for_slot(slot).is_some() || EXTRA_SLOTS.contains(&slot)
}

/// Slots with no physical key in the 65% block: shown in the matrix strip so
/// the operator can still see and edit them.
pub fn unmapped_slots() -> Vec<u8> {
    (0..SLOTS_PER_LAYER as u8)
        .filter(|slot| !is_drawn(*slot))
        .collect()
}

/// The real capture this table is verified against: 128 slots, 512 bytes.
pub const REAL_READ_HEX: &str = concat!(
    "000000000000290000002b00000039000000e1000000e0000000000000001e000000140000000400000000000000e300",
    "0000000000001f0000001a000000160000001d000000e2000000000000002000000008000000070000001b0000000000",
    "00000000000021000000150000000900000006000000000000000000000022000000170000000a000000190000000000",
    "000000000000230000001c0000000b000000050000002c0000000000000024000000180000000d000000110000000000",
    "000000000000250000000c0000000e00000010000000000000000000000026000000120000000f000000360000000000",
    "00000000000027000000130000003300000037000000e6000000000000002d0000002f0000003400000038000a010000",
    "0000000000002e0000003000000000000000e500000050000000000000002a0000003100000028000000520000005100",
    "000000000000000000004c0000004b0000004e0000004f000300e9000300ea000300e200000000000000000000000000",
    "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
    "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
    "0000000000000000000000000000000000000000000000000000000000000000"
);

/// Decode [`REAL_READ_HEX`] into the 128 slots of the captured layer.
pub fn real_read() -> [u8; 512] {
    let mut out = [0u8; 512];
    let bytes = REAL_READ_HEX.as_bytes();
    assert_eq!(bytes.len(), 1024, "captura embutida deve ter 1024 dígitos");
    for (index, pair) in bytes.chunks_exact(2).enumerate() {
        let text = std::str::from_utf8(pair).expect("hex ascii");
        out[index] = u8::from_str_radix(text, 16).expect("hex digito");
    }
    out
}

/// The captured layer as slots.
pub fn real_read_slots() -> Vec<KeySlot> {
    real_read()
        .chunks_exact(4)
        .map(|chunk| KeySlot::decode([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slot_appears_at_most_once_and_none_past_the_layer() {
        let mut seen = vec![0usize; SLOTS_PER_LAYER];
        for key in HE65_KEYS {
            assert!((key.slot as usize) < SLOTS_PER_LAYER, "slot fora da camada: {}", key.slot);
            seen[key.slot as usize] += 1;
        }
        for (slot, hits) in seen.iter().enumerate() {
            assert!(*hits <= 1, "slot {slot} aparece {hits} vezes");
        }
        assert_eq!(HE65_KEYS.len(), 66, "a tabela mudou de tamanho");
    }

    #[test]
    fn no_two_keys_share_a_position() {
        for (index, a) in HE65_KEYS.iter().enumerate() {
            for b in &HE65_KEYS[index + 1..] {
                if a.row != b.row {
                    continue;
                }
                let overlap = a.x < b.right() - 0.001 && b.x < a.right() - 0.001;
                assert!(!overlap, "{} e {} se sobrepõem na linha {}", a.name, b.name, a.row);
            }
        }
    }

    #[test]
    fn the_grid_is_a_five_row_65_percent_and_every_row_fits() {
        let mut per_row = [0usize; ROWS];
        for key in HE65_KEYS {
            assert!((key.row as usize) < ROWS, "linha inválida em {}", key.name);
            assert!(key.w >= 1.0 && key.w <= 6.5, "largura estranha em {}", key.name);
            assert!(key.right() <= GRID_WIDTH + 0.001, "{} passa da largura", key.name);
            per_row[key.row as usize] += 1;
        }
        assert_eq!(per_row, [14, 15, 14, 13, 10], "linhas do 65% mudaram");
    }

    #[test]
    fn layout_matches_the_real_read() {
        let slots = real_read_slots();
        let mut checked = 0;
        for key in HE65_KEYS {
            let slot = slots[key.slot as usize];
            match slot {
                KeySlot::Hid { .. } | KeySlot::Consumer { .. } => {
                    let label = crate::usage::slot_label(slot);
                    assert_eq!(
                        label, key.name,
                        "slot {} deveria ser {} mas a captura diz {}",
                        key.slot, key.name, label
                    );
                    checked += 1;
                }
                KeySlot::Special(_) => {
                    assert_eq!(key.name, "Fn", "slot {} especial inesperado", key.slot);
                    checked += 1;
                }
                other => panic!("slot {} ({}) não é uma tecla simples: {other:?}", key.slot, key.name),
            }
        }
        assert_eq!(checked, HE65_KEYS.len());
    }

    #[test]
    fn the_capture_holds_the_three_media_keys_outside_the_block() {
        let slots = real_read_slots();
        let names: Vec<String> = EXTRA_SLOTS
            .iter()
            .map(|slot| crate::usage::slot_label(slots[*slot as usize]))
            .collect();
        assert_eq!(names, ["Volume +", "Volume -", "Mudo"]);
        for slot in EXTRA_SLOTS {
            assert!(!unmapped_slots().contains(slot), "slot extra caiu no balde");
        }
    }

    #[test]
    fn lookup_is_consistent_with_the_drawn_set() {
        assert_eq!(key_for_slot(1).map(|key| key.name), Some("Esc"));
        assert!(key_for_slot(0).is_none());
        assert!(is_drawn(90));
        assert!(!is_drawn(0));
        assert_eq!(unmapped_slots().len(), SLOTS_PER_LAYER - HE65_KEYS.len() - EXTRA_SLOTS.len());
    }
}

/// The hand table here and the vendor SVG table in `keygrid.rs` describe the
/// same board. Slot 76 said "RGui" here while `keygrid.rs` said Right Shift
/// (HID `0xE5`), so the operator selected the key they were told was one thing
/// and edited another. These tests pin the HID truth and sweep every slot.
#[cfg(test)]
mod cross_map_tests {
    use super::*;

    /// HID 1.11 §B.1: 0xE1 LeftShift, 0xE5 RightShift, 0xE7 RightGui.
    #[test]
    fn slot_76_is_right_shift_in_both_maps() {
        assert_eq!(key_for_slot(76).map(|key| key.name), Some("RShift"));
        let grid = crate::keygrid::KEYS
            .iter()
            .find(|key| key.slot == 76)
            .expect("slot 76 no mapa do SVG");
        assert_eq!(grid.name, "ShiftRight");
        assert_eq!(grid.usage, 0xE5, "o uso do Shift direito é 0xE5");
        assert_eq!(
            crate::usage::slot_label(KeySlot::Hid { usage: 0xE5 }),
            "RShift"
        );
        assert_eq!(
            crate::usage::slot_label(KeySlot::Hid { usage: 0xE7 }),
            "RGui"
        );
    }

    /// Every slot both maps draw must read the same: the name in this table
    /// against the HID usage the SVG key carries, decoded by `usage.rs`. Two
    /// maps that disagree on one pixel fail here.
    #[test]
    fn the_hand_table_and_the_svg_table_agree_on_every_drawn_slot() {
        let mut checked = 0;
        for key in HE65_KEYS {
            let Some(grid) = crate::keygrid::KEYS
                .iter()
                .find(|grid| grid.slot == key.slot)
            else {
                continue;
            };
            // Slot 71 is the Fn key: the capture stores it as `Special`, so it
            // has no HID usage to compare against.
            if key.name == "Fn" {
                assert_eq!(grid.name, "Fn");
                continue;
            }
            let label = crate::usage::slot_label(KeySlot::Hid { usage: grid.usage });
            assert_eq!(
                label, key.name,
                "slot {}: layout.rs diz \"{}\" mas keygrid.rs diz \"{}\" (0x{:02X})",
                key.slot, key.name, grid.name, grid.usage
            );
            checked += 1;
        }
        assert!(checked >= 60, "a varredura cobriu só {checked} teclas");
    }
}
