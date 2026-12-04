//! Combo slots: two and three HID usages, and the refusals.
//!
//! Golden: the vendor's `configToMatrix` writes `[0, skey, key, key2]`
//! (`re/analysis/js/index.beauty.js:98870`, mirrored in the gen2 driver at
//! `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1357`) and
//! `changeArrToConfig` reads any non-single tag-0 slot as a combo
//! (`index.beauty.js:98948`). The hub's `buildKeyBindingData` is the same
//! `[0, ...keys, pad]` shape (`re/vendor/bundle.pretty.js:41011`).

use royuan_codec::keymap::{ComboError, KeyCombo, KeySlot};
use royuan_codec::keycodes;

#[test]
fn two_and_three_usage_wire_order_is_the_vendor_config_to_matrix_order() {
    // Ctrl (0xE0) + A (0x04): [0, skey, key, key2] with key2 absent.
    let two = KeyCombo::new(&[0xE0, 0x04]).unwrap();
    assert_eq!(two.encode(), [0x00, 0xE0, 0x04, 0x00]);
    assert_eq!(two.len(), 2);

    // Ctrl + Alt + Del: three usages, contiguous.
    let three = KeyCombo::new(&[0xE0, 0xE2, 0x4C]).unwrap();
    assert_eq!(three.encode(), [0x00, 0xE0, 0xE2, 0x4C]);
    assert_eq!(three.len(), 3);
    assert_eq!(three.keys(), &[0xE0, 0xE2, 0x4C]);
}

#[test]
fn decode_names_three_usage_and_hole_two_usage_slots() {
    let three = KeyCombo::decode([0x00, 0xE0, 0xE2, 0x4C])
        .expect("tag 0")
        .unwrap();
    assert_eq!(three.keys(), &[0xE0, 0xE2, 0x4C]);

    // The older two-usage shape keeps bytes 1 and 3.
    let hole = KeyCombo::decode([0x00, 0xE0, 0x00, 0x04])
        .expect("tag 0")
        .unwrap();
    assert_eq!(hole.keys(), &[0xE0, 0x04]);

    // A plain HID usage is not a combo.
    assert!(KeyCombo::decode([0x00, 0x00, 0x04, 0x00]).is_none());
    // Nor is a lone usage in byte 1 or 3.
    assert!(KeyCombo::decode([0x00, 0x04, 0x00, 0x00]).is_none());
    assert!(KeyCombo::decode([0x00, 0x00, 0x00, 0x04]).is_none());
    // A non-HID tag is not a combo either.
    assert!(KeyCombo::decode([0x03, 0x00, 0xE9, 0x00]).is_none());
}

#[test]
fn one_key_is_refused_because_it_is_a_plain_keycode() {
    match KeyCombo::new(&[0x04]) {
        Err(ComboError::TooFew { got }) => assert_eq!(got, 1),
        other => panic!("expected TooFew, got {other:?}"),
    }
    // The empty combo is refused the same way.
    assert_eq!(
        KeyCombo::new(&[]),
        Err(ComboError::TooFew { got: 0 })
    );
}

#[test]
fn four_keys_are_refused_the_slot_has_three_payload_bytes() {
    match KeyCombo::new(&[0x04, 0x05, 0x06, 0x07]) {
        Err(ComboError::TooMany { got }) => assert_eq!(got, 4),
        other => panic!("expected TooMany, got {other:?}"),
    }
}

#[test]
fn three_identical_keys_are_refused() {
    match KeyCombo::new(&[0x04, 0x04, 0x04]) {
        Err(ComboError::AllKeysIdentical { key }) => assert_eq!(key, 0x04),
        other => panic!("expected AllKeysIdentical, got {other:?}"),
    }
    // Two identical keys are equally degenerate.
    assert!(matches!(
        KeyCombo::new(&[0x04, 0x04]),
        Err(ComboError::AllKeysIdentical { .. })
    ));
}

#[test]
fn a_non_hid_member_is_refused() {
    // 0x03 (consumer) and 0xF0 (mouse button) are not HID usages.
    for key in [0x00u8, 0x03, 0xE8, 0xF0] {
        assert!(
            matches!(
                KeyCombo::new(&[0x04, key]),
                Err(ComboError::NotHidUsage { key: got }) if got == key
            ),
            "{key:#04x} should be refused"
        );
    }
}

#[test]
fn combo_slot_keeps_the_vendor_bytes() {
    let two = KeyCombo::new(&[0xE0, 0x04]).unwrap();
    assert_eq!(two.to_slot(), KeySlot::Raw([0x00, 0xE0, 0x04, 0x00]));

    // The typed two-usage slot keeps bytes 1 and 3 and is still available, but
    // it is a different wire shape and is not produced by the combo builder.
    assert_eq!(
        KeySlot::Combo {
            first: 0xE0,
            second: 0x04
        }
        .encode(),
        [0x00, 0xE0, 0x00, 0x04]
    );

    // Three usages have no KeySlot variant, so they ride as the exact bytes.
    let three = KeyCombo::new(&[0xE0, 0xE2, 0x4C]).unwrap();
    assert_eq!(three.to_slot(), KeySlot::Raw([0x00, 0xE0, 0xE2, 0x4C]));
}

#[test]
fn as_combo_reads_both_slot_shapes() {
    let typed = KeySlot::Combo {
        first: 0xE0,
        second: 0x04,
    };
    assert_eq!(
        typed.as_combo().unwrap().unwrap().keys(),
        &[0xE0, 0x04]
    );
    let raw = KeySlot::Raw([0x00, 0xE0, 0xE2, 0x4C]);
    assert_eq!(raw.as_combo().unwrap().unwrap().keys(), &[0xE0, 0xE2, 0x4C]);
    assert!(KeySlot::Hid { usage: 0x04 }.as_combo().is_none());
    assert!(KeySlot::Raw([0x03, 0x00, 0xE9, 0x00]).as_combo().is_none());
}

#[test]
fn keycode_validation_accepts_two_and_three_usage_combos() {
    assert!(keycodes::validate([0x00, 0x04, 0x05, 0x00]).is_ok(), "2 contiguous");
    assert!(keycodes::validate([0x00, 0x04, 0x05, 0x06]).is_ok(), "3 contiguous");
    assert!(keycodes::validate([0x00, 0x04, 0x00, 0x05]).is_ok(), "legacy hole");
    assert!(keycodes::validate([0x00, 0x04, 0x05, 0xE8]).is_err(), "bad third");
    assert!(keycodes::validate([0x00, 0x04, 0x00, 0x00]).is_err(), "lone b1");
}
