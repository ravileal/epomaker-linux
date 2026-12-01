//! The family tables, including the collisions that make a misaddressed write
//! land on a live register.

use royuan_codec::opcodes::{Family, Os, RelayTarget};

#[test]
fn the_documented_opcode_tables_are_reproduced() {
    // (yc500, gen2) per command, from the "Families" table.
    assert_eq!(Family::Yc500.identify(), 0x8F);
    assert_eq!(Family::Gen2.identify(), 0x8F);
    assert_eq!(Family::Yc500.revision(), 0x80);
    assert_eq!(Family::Gen2.revision(), 0x80);
    assert_eq!(Family::Yc500.ledparam_set(), 0x07);
    assert_eq!(Family::Gen2.ledparam_set(), 0x07);
    assert_eq!(Family::Yc500.ledparam_get(), 0x87);
    assert_eq!(Family::Yc500.sledparam_set(), 0x08);
    assert_eq!(Family::Gen2.sledparam_get(), 0x88);
    assert_eq!(Family::Yc500.userpic_set(), 0x0C);
    assert_eq!(Family::Gen2.userpic_get(), 0x8C);
    assert_eq!(Family::Yc500.fn_set(), 0x10);
    assert_eq!(Family::Gen2.fn_set(), 0x10);
    assert_eq!(Family::Yc500.fn_get(), 0x90);
    assert_eq!(Family::Yc500.macro_get(), 0x8B);
    assert_eq!(Family::Yc500.macro_set(), 0x16);
    assert_eq!(Family::Gen2.macro_set(), 0x0B);
    assert_eq!(Family::Yc500.auto_os_set(), 0x17);
    assert_eq!(Family::Yc500.auto_os_get(), 0x97);
    assert_eq!(Family::Yc500.reset(), 0x02);
    assert_eq!(Family::Gen2.reset(), 0x01);
    assert_eq!(Family::Yc500.profile_set(), 0x05);
    assert_eq!(Family::Yc500.profile_get(), 0x85);
    assert_eq!(Family::Gen2.profile_set(), 0x04);
    assert_eq!(Family::Gen2.profile_get(), 0x84);
    assert_eq!(Family::Yc500.keymap_set(), 0x09);
    assert_eq!(Family::Yc500.keymap_get(), 0x89);
    assert_eq!(Family::Gen2.keymap_set(), 0x0A);
    assert_eq!(Family::Gen2.keymap_get(), 0x8A);
    assert_eq!(Family::Yc500.options_set(), 0x06);
    assert_eq!(Family::Yc500.options_get(), 0x86);
    assert_eq!(Family::Gen2.options_set(), 0x09);
    assert_eq!(Family::Gen2.options_get(), 0x89);
}

#[test]
fn three_names_collide_across_the_families() {
    // yc500 SET_KEYMATRIX is gen2 SET_KBOPTION
    assert_eq!(Family::Yc500.keymap_set(), Family::Gen2.options_set());
    // yc500 SET_KBOPTION is gen2 SET_DEBOUNCE
    assert_eq!(Family::Yc500.options_set(), Family::Gen2.debounce_set());
    // yc500 SET_DEBOUNCE is gen2 SET_SLEEPTIME
    assert_eq!(Family::Yc500.debounce_set(), Family::Gen2.sleep_set());
    // and the GET side collides the same way
    assert_eq!(Family::Yc500.keymap_get(), Family::Gen2.options_get());
    assert_eq!(Family::Yc500.options_get(), Family::Gen2.debounce_get());
    assert_eq!(Family::Yc500.debounce_get(), Family::Gen2.sleep_get());
}

#[test]
fn sleep_and_debounce_differ_per_family() {
    assert_eq!(Family::Yc500.sleep_set(), 0x12);
    assert_eq!(Family::Yc500.sleep_get(), 0x92);
    assert_eq!(Family::Gen2.sleep_set(), 0x11);
    assert_eq!(Family::Gen2.sleep_get(), 0x91);
    assert_eq!(Family::Yc500.debounce_set(), 0x11);
    assert_eq!(Family::Yc500.debounce_get(), 0x91);
    assert_eq!(Family::Gen2.debounce_set(), 0x06);
    assert_eq!(Family::Gen2.debounce_get(), 0x86);
}

#[test]
fn single_slot_writes_exist_only_on_yc500() {
    assert_eq!(Family::Yc500.single_slot_set(false), Some(0x13));
    assert_eq!(Family::Yc500.single_slot_set(true), Some(0x15));
    assert_eq!(Family::Gen2.single_slot_set(false), None);
    assert_eq!(Family::Gen2.single_slot_set(true), None);
}

#[test]
fn report_rate_exists_only_on_gen2() {
    assert_eq!(Family::Yc500.report_rate(), None);
    assert_eq!(Family::Gen2.report_rate(), Some((0x03, 0x83)));
}

#[test]
fn bulk_sentinels_are_f8_and_ff() {
    assert_eq!(Family::Yc500.bulk_sentinel(), 0xF8);
    assert_eq!(Family::Gen2.bulk_sentinel(), 0xFF);
}

#[test]
fn os_codes_are_the_host_layer_indices() {
    assert_eq!(Os::Win.code(), 0);
    assert_eq!(Os::Mac.code(), 1);
    assert_eq!(Os::Android.code(), 2);
    assert_eq!(Os::Ios.code(), 3);
    assert_eq!(Os::from_code(2), Some(Os::Android));
    assert_eq!(Os::from_code(4), None);
}

#[test]
fn relay_target_codes_are_ten_five_thirteen() {
    assert_eq!(RelayTarget::Keyboard.code(), 10);
    assert_eq!(RelayTarget::Mouse.code(), 5);
    assert_eq!(RelayTarget::Both.code(), 13);
}
