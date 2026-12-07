//! The Fn tab's pure half: turn the 512 bytes `0x90` returns into 128 slots
//! and pair each key with the base layer, side by side.
//!
//! The Fn image is the same size as a base layer (eight 64-byte pages, 128
//! four-byte slots) and uses the same slot order, so a key's Fn slot is the
//! slot the base grid already draws. When no image was read, the cell says so
//! instead of borrowing the base value: an Fn column filled with base labels
//! would look like a read that never happened.

use royuan_codec::keymap::{KeySlot, LAYER_BYTES, SLOTS_PER_LAYER};

use rust_i18n::t;

use crate::{layout, usage};

/// One key of the side-by-side grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FnCell {
    pub slot: u8,
    /// Key name on a stock board (`A`, `Space`, `F1`…).
    pub key: String,
    /// Base-layer label.
    pub base: String,
    /// Fn-layer label; `None` when no Fn image was read.
    pub func: Option<String>,
    /// `true` when the Fn slot differs from the base slot.
    pub changed: bool,
}

impl FnCell {
    /// What the Fn column shows: a value, `—` for a slot that falls through to
    /// the base layer, or the explicit "not read" marker.
    pub fn func_text(&self) -> String {
        match &self.func {
            Some(text) => text.clone(),
            None => t!("common.not_read").into_owned(),
        }
    }
}

/// Decode a 512-byte Fn image into 128 slots, refusing a wrong length.
pub fn decode_image(bytes: &[u8]) -> Result<Vec<KeySlot>, String> {
    if bytes.len() != LAYER_BYTES {
        return Err(t!(
            "fnpage.error.image_size",
            count = bytes.len(),
            layer_bytes = LAYER_BYTES
        )
        .into_owned());
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|chunk| KeySlot::decode([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect())
}

/// Label for one Fn slot: zero means "falls through", shown as `—`.
pub fn func_label(slot: KeySlot) -> String {
    match slot {
        KeySlot::None => "—".to_string(),
        other => usage::slot_label(other),
    }
}

fn cell(slot: u8, key: &str, base: &[KeySlot], func: Option<&[KeySlot]>) -> FnCell {
    let base_slot = base
        .get(slot as usize)
        .copied()
        .unwrap_or(KeySlot::None);
    let func_slot = func.and_then(|slots| slots.get(slot as usize).copied());
    // A zero Fn slot is the protocol's "fall through to base", not an
    // override: it must not be counted (or painted) as a different value.
    let changed = matches!(
        func_slot,
        Some(value) if value != KeySlot::None && value != base_slot
    );
    FnCell {
        slot,
        key: key.to_string(),
        base: usage::slot_label(base_slot),
        func: func_slot.map(func_label),
        changed,
    }
}

/// The 65% block, in the same order the keymap grid draws it.
pub fn grid(base: &[KeySlot], func: Option<&[KeySlot]>) -> Vec<FnCell> {
    layout::HE65_KEYS
        .iter()
        .map(|geo| cell(geo.slot, geo.name, base, func))
        .collect()
}

/// The three media keys that sit outside the block.
pub fn extras(base: &[KeySlot], func: Option<&[KeySlot]>) -> Vec<FnCell> {
    layout::EXTRA_SLOTS
        .iter()
        .map(|slot| {
            let name = layout::key_for_slot(*slot)
                .map(|geo| geo.name.to_string())
                .unwrap_or_else(|| t!("fnpage.key.outside_block").into_owned());
            cell(*slot, &name, base, func)
        })
        .collect()
}

/// How many drawn keys the Fn layer overrides.
pub fn changed_keys(base: &[KeySlot], func: &[KeySlot]) -> usize {
    grid(base, Some(func))
        .iter()
        .chain(extras(base, Some(func)).iter())
        .filter(|cell| cell.changed)
        .count()
}

/// True when the whole 512-byte image is zero, i.e. an Fn layer that reads as
/// empty rather than as data.
pub fn is_blank(image: &[u8]) -> bool {
    image.iter().all(|byte| *byte == 0)
}

/// Slots the image fills that the 65% block does not draw.
pub fn unbound_slots() -> usize {
    SLOTS_PER_LAYER - layout::HE65_KEYS.len() - layout::EXTRA_SLOTS.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer_with(slot: u8, value: KeySlot) -> Vec<KeySlot> {
        let mut slots = vec![KeySlot::None; SLOTS_PER_LAYER];
        slots[slot as usize] = value;
        slots
    }

    #[test]
    fn the_fn_image_is_128_four_byte_slots_and_a_short_one_is_refused() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert_eq!(decode_image(&[0u8; 512]).unwrap().len(), SLOTS_PER_LAYER);
        let error = decode_image(&[0u8; 511]).unwrap_err();
        assert!(error.contains("512"), "{error}");
    }

    #[test]
    fn every_drawn_key_maps_to_the_same_slot_on_both_layers() {
        let base = vec![KeySlot::Hid { usage: 0x04 }; SLOTS_PER_LAYER];
        let cells = grid(&base, None);
        assert_eq!(cells.len(), layout::HE65_KEYS.len());
        for (cell, geo) in cells.iter().zip(layout::HE65_KEYS) {
            assert_eq!(cell.slot, geo.slot, "o slot da grade é o slot da base");
            assert_eq!(cell.key, geo.name);
            assert_eq!(cell.func, None);
            assert_eq!(cell.func_text(), "não lido");
            assert!(!cell.changed, "sem leitura nada pode parecer alterado");
        }
        let slots: Vec<u8> = cells.iter().map(|cell| cell.slot).collect();
        let mut unique = slots.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), slots.len(), "uma tecla, um slot");
    }

    #[test]
    fn a_read_fn_image_lands_on_the_key_whose_slot_it_names() {
        // Slot 7 is the "1" key; slot 41 is Space.
        let mut bytes = vec![0u8; LAYER_BYTES];
        let f1 = KeySlot::Hid { usage: 0x3A }.encode();
        bytes[7 * 4..7 * 4 + 4].copy_from_slice(&f1);
        let media = KeySlot::Consumer { usage: 0x00E9 }.encode();
        bytes[41 * 4..41 * 4 + 4].copy_from_slice(&media);
        let base = vec![KeySlot::Hid { usage: 0x1E }; SLOTS_PER_LAYER];
        let func = decode_image(&bytes).unwrap();
        let cells = grid(&base, Some(&func));

        let one = cells.iter().find(|cell| cell.slot == 7).unwrap();
        assert_eq!(one.key, "1");
        assert_eq!(one.func, Some(usage::slot_label(KeySlot::Hid { usage: 0x3A })));
        assert!(one.changed);

        let space = cells.iter().find(|cell| cell.slot == 41).unwrap();
        assert_eq!(space.key, "Space");
        assert_eq!(
            space.func,
            Some(usage::slot_label(KeySlot::Consumer { usage: 0x00E9 }))
        );

        // A slot the image leaves zero falls through, drawn as an em dash and
        // NOT counted as a different value: zero is the protocol's "use base".
        let esc = cells.iter().find(|cell| cell.slot == 1).unwrap();
        assert_eq!(esc.func, Some("—".to_string()));
        assert!(
            !esc.changed,
            "a Fn zera o Esc, o que significa cair para a base, não alterar"
        );
        assert_eq!(usage::slot_label(KeySlot::None), "transparente");
    }

    #[test]
    fn the_media_keys_outside_the_block_are_paired_too() {
        let base = layer_with(90, KeySlot::Hid { usage: 0xE9 });
        let cells = extras(&base, None);
        assert_eq!(cells.len(), layout::EXTRA_SLOTS.len());
        assert_eq!(cells[0].slot, 90);
        assert_eq!(cells[0].func_text(), "não lido");
    }

    #[test]
    fn changed_keys_counts_only_slots_that_differ_and_ignores_undrawn_ones() {
        let base = vec![KeySlot::Hid { usage: 0x04 }; SLOTS_PER_LAYER];
        let mut func = base.clone();
        func[7] = KeySlot::Hid { usage: 0x3A };
        func[100] = KeySlot::Hid { usage: 0x3B }; // slot sem tecla desenhada
        assert_eq!(changed_keys(&base, &func), 1);
        assert!(is_blank(&vec![0u8; LAYER_BYTES]));
        assert!(!is_blank(&func[7].encode()));
        assert_eq!(
            unbound_slots(),
            SLOTS_PER_LAYER - layout::HE65_KEYS.len() - layout::EXTRA_SLOTS.len()
        );
    }

    #[test]
    fn a_zero_fn_slot_falls_through_and_does_not_count_as_changed() {
        let base = vec![KeySlot::Hid { usage: 0x04 }; SLOTS_PER_LAYER];
        let func = vec![KeySlot::None; SLOTS_PER_LAYER];
        assert_eq!(
            changed_keys(&base, &func),
            0,
            "slot Fn zero é fall-through, não valor diferente da base"
        );
        let cells = grid(&base, Some(&func));
        assert!(cells.iter().all(|cell| !cell.changed));
        assert!(cells.iter().all(|cell| cell.func_text() == "—"));
    }

    #[test]
    fn a_blank_read_is_still_a_read_not_an_absence() {
        let func = decode_image(&[0u8; LAYER_BYTES]).unwrap();
        assert!(is_blank(&func.iter().flat_map(|slot| slot.encode()).collect::<Vec<u8>>()));
        let cells = grid(&vec![KeySlot::Hid { usage: 0x04 }; SLOTS_PER_LAYER], Some(&func));
        assert!(cells.iter().all(|cell| cell.func.is_some()));
        assert!(cells.iter().all(|cell| cell.func_text() == "—"));
    }
}
