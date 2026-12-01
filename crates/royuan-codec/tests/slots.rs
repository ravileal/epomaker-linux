//! The 4-byte slot model: encodings straight out of the protocol document's
//! "Slot values" table, plus the all-zero slot's layer-dependent meaning.

use royuan_codec::keymap::{LayerKind, SlotMeaning, LAYER_BYTES};
use royuan_codec::{json, KeySlot, Layer, MacroMode, Special};

#[test]
fn hid_usage_is_tag_zero_with_the_usage_in_byte_two() {
    let slot = KeySlot::Hid { usage: 0x04 };
    assert_eq!(slot.encode(), [0x00, 0x00, 0x04, 0x00]);
    assert_eq!(KeySlot::decode([0x00, 0x00, 0x04, 0x00]), slot);
}

#[test]
fn combo_uses_bytes_one_and_three() {
    let slot = KeySlot::Combo {
        first: 0xE0,
        second: 0x04,
    };
    assert_eq!(slot.encode(), [0x00, 0xE0, 0x00, 0x04]);
    assert_eq!(KeySlot::decode([0x00, 0xE0, 0x00, 0x04]), slot);
}

#[test]
fn consumer_volume_up_is_documented_as_03_00_e9_00() {
    let slot = KeySlot::Consumer { usage: 0x00E9 };
    assert_eq!(slot.encode(), [0x03, 0x00, 0xE9, 0x00]);
    assert_eq!(KeySlot::decode([0x03, 0x00, 0xE9, 0x00]), slot);
}

#[test]
fn macro_slot_carries_mode_and_index() {
    let slot = KeySlot::Macro {
        mode: MacroMode::Toggle,
        index: 3,
    };
    assert_eq!(slot.encode(), [0x09, 0x01, 0x03, 0x00]);
    assert_eq!(KeySlot::decode([0x09, 0x01, 0x03, 0x00]), slot);
}

#[test]
fn special_slot_codes_are_fn_one_power_save_twelve_caps_swap_seventeen() {
    for (special, byte) in [
        (Special::Fn, 0x01),
        (Special::PowerSave, 0x0C),
        (Special::CapsLedSwap, 0x11),
    ] {
        let slot = KeySlot::Special(special);
        assert_eq!(slot.encode(), [0x0A, byte, 0x00, 0x00]);
        assert_eq!(KeySlot::decode([0x0A, byte, 0x00, 0x00]), slot);
    }
}

#[test]
fn all_zero_is_transparent_on_fn_and_dead_on_base() {
    let slot = KeySlot::decode([0, 0, 0, 0]);
    assert_eq!(slot, KeySlot::None);
    assert_eq!(slot.meaning(LayerKind::Fn), SlotMeaning::Transparent);
    assert_eq!(slot.meaning(LayerKind::Base), SlotMeaning::Dead);
    assert_eq!(
        KeySlot::Hid { usage: 0x04 }.meaning(LayerKind::Fn),
        SlotMeaning::Bound
    );
}

#[test]
fn every_modelled_slot_roundtrips_through_its_bytes() {
    let slots = [
        KeySlot::None,
        KeySlot::Hid { usage: 0x29 },
        KeySlot::Combo {
            first: 0x01,
            second: 0x00,
        },
        KeySlot::Combo {
            first: 0xE0,
            second: 0x04,
        },
        KeySlot::MouseButton { button: 0xF0 },
        KeySlot::Consumer { usage: 0x00E9 },
        KeySlot::Consumer { usage: 0x01B3 },
        KeySlot::Macro {
            mode: MacroMode::Repeat,
            index: 0,
        },
        KeySlot::Macro {
            mode: MacroMode::Hold,
            index: 49,
        },
        KeySlot::Special(Special::Fn),
        KeySlot::Special(Special::PowerSave),
        KeySlot::Special(Special::CapsLedSwap),
        KeySlot::Special(Special::Other(200)),
        KeySlot::Raw([0x16, 0, 0, 0]),
    ];
    for slot in slots {
        let bytes = slot.encode();
        assert_eq!(KeySlot::decode(bytes), slot, "{slot:?} -> {bytes:?}");
    }
}

#[test]
fn a_hid_usage_of_zero_is_indistinguishable_from_a_dead_slot() {
    // `00 00 00 00` is the dead/transparent value; there is no way to carry a
    // literal "usage 0" through the wire format.
    assert_eq!(
        KeySlot::Hid { usage: 0x00 }.encode(),
        KeySlot::None.encode()
    );
    assert_eq!(KeySlot::decode([0, 0, 0, 0]), KeySlot::None);
}

#[test]
fn an_unmodelled_value_is_preserved_byte_for_byte() {
    let bytes = [0x22, 0x11, 0x22, 0x33];
    assert_eq!(KeySlot::decode(bytes), KeySlot::Raw(bytes));
    assert_eq!(KeySlot::decode(bytes).encode(), bytes);
}

#[test]
fn a_layer_is_128_slots_and_roundtrips() {
    let mut layer = Layer::empty();
    layer.set_slot(0, KeySlot::Hid { usage: 0x04 }).unwrap();
    layer
        .set_slot(
            127,
            KeySlot::Macro {
                mode: MacroMode::Hold,
                index: 12,
            },
        )
        .unwrap();
    let bytes = layer.to_bytes();
    assert_eq!(bytes.len(), LAYER_BYTES);
    assert_eq!(bytes.len(), 512);
    assert_eq!(&bytes[..4], &[0x00, 0x00, 0x04, 0x00]);
    assert_eq!(&bytes[508..], &[0x09, 0x02, 0x0C, 0x00]);
    assert_eq!(Layer::from_bytes(&bytes).unwrap(), layer);
}

#[test]
fn a_layer_needs_exactly_512_bytes() {
    assert!(Layer::from_bytes(&[0u8; 508]).is_err());
    assert!(Layer::from_bytes(&[0u8; 516]).is_err());
}

#[test]
fn layer_json_roundtrips() {
    let mut layer = Layer::empty();
    layer
        .set_slot(
            1,
            KeySlot::Combo {
                first: 0xE0,
                second: 0x04,
            },
        )
        .unwrap();
    layer
        .set_slot(
            2,
            KeySlot::Special(Special::CapsLedSwap),
        )
        .unwrap();
    let text = json::layer_to_json(&layer).unwrap();
    assert!(text.contains("Combo"));
    assert!(text.contains("CapsLedSwap"));
    assert_eq!(json::layer_from_json(&text).unwrap(), layer);
}
