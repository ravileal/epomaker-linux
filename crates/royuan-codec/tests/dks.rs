//! DKS four levels per course: the 16-byte magnetic-axis entry and its refusals.
//!
//! Golden: the packer is `re/vendor/bundle.pretty.js:102582`
//! (`SET_MAGNETIC_AXIS_DKS_DATA`, 64 entries × 16 bytes); the reader is
//! `:102520`; travel counts are `Math.round(mm * 200)` with the `0..=800`
//! check at `:70556`; the four actions are written to sub-layers 0..3 at
//! `:70530`; the supplier default thresholds are `1.6 / 3.0 / 3.0 / 1.6`
//! (`:23228`).

use royuan_codec::dks::{
    DksError, DksLevel, DksProfile, DKS_ENTRY_LEN, DKS_LEVELS, DKS_MAX_ENTRIES,
};
use royuan_codec::keycodes::Target;

fn level(action: u8, states: [u8; 4]) -> DksLevel {
    DksLevel::new(Target::new(action).unwrap(), states).unwrap()
}

#[test]
fn four_levels_are_four_functions_not_a_single_target() {
    assert_eq!(DKS_LEVELS, 4);
    assert_eq!(DKS_MAX_ENTRIES, 64);
    assert_eq!(DKS_ENTRY_LEN, 16);
    let profile = DksProfile::new(
        0,
        1.6,
        3.0,
        3.0,
        1.6,
        [
            level(0x04, [1, 0, 0, 0]),
            level(0x05, [0, 1, 0, 0]),
            level(0x06, [0, 0, 1, 0]),
            level(0x07, [0, 0, 0, 1]),
        ],
    )
    .unwrap();
    assert_eq!(profile.levels.len(), 4);
    assert_eq!(profile.thresholds(), [1.6, 3.0, 3.0, 1.6]);
}

#[test]
fn entry_bytes_are_the_vendor_packer() {
    let profile = DksProfile::new(
        0,
        1.6,
        3.0,
        3.0,
        1.6,
        [
            level(0x04, [1, 0, 0, 0]),
            level(0x05, [0, 2, 0, 0]),
            level(0x06, [0, 0, 1, 0]),
            level(0x07, [0, 0, 0, 0]),
        ],
    )
    .unwrap();
    let entry = profile.encode();
    assert_eq!(entry[0], 16); // 1.6 mm × 10
    assert_eq!(entry[1], 30); // 3.0 mm
    assert_eq!(entry[2], 30); // break1
    assert_eq!(entry[3], 16); // break2
    assert_eq!(&entry[4..12], &[0, 0x04, 0, 0x05, 0, 0x06, 0, 0x07]);
    // entry[12 + t]: bit i = level i is 1, high nibble bit i = level i is 2.
    assert_eq!(entry[12], 0b0000_0001, "level 1 make at column 0");
    assert_eq!(entry[13], 0b0010_0000, "level 2 break at column 1");
    assert_eq!(entry[14], 0b0000_0100, "level 3 make at column 2");
    assert_eq!(entry[15], 0);
}

#[test]
fn encode_decode_roundtrips() {
    let profile = DksProfile::new(
        0,
        1.0,
        2.0,
        2.5,
        1.0,
        [
            level(0x04, [1, 1, 0, 0]),
            level(0x05, [0, 2, 0, 0]),
            level(0x06, [0, 0, 1, 0]),
            level(0x07, [0, 0, 0, 2]),
        ],
    )
    .unwrap();
    let decoded = DksProfile::decode(profile.encode()).unwrap();
    assert_eq!(decoded, profile);
}

#[test]
fn the_vendor_default_is_accepted() {
    let profile = DksProfile::vendor_default(0).unwrap();
    assert_eq!((profile.make1_mm, profile.make2_mm), (1.6, 3.0));
    assert_eq!((profile.break1_mm, profile.break2_mm), (3.0, 1.6));
}

#[test]
fn inverted_press_pair_is_an_overlap() {
    match DksProfile::new(0, 2.0, 1.0, 3.0, 2.0, [DksLevel::empty(); 4]) {
        Err(DksError::Overlap { pair, .. }) => assert_eq!(pair, "press"),
        other => panic!("expected Overlap, got {other:?}"),
    }
}

#[test]
fn inverted_release_pair_is_an_overlap() {
    match DksProfile::new(0, 1.0, 2.0, 2.0, 2.5, [DksLevel::empty(); 4]) {
        Err(DksError::Overlap { pair, .. }) => assert_eq!(pair, "release"),
        other => panic!("expected Overlap, got {other:?}"),
    }
}

#[test]
fn a_gap_between_press_and_release_does_not_cover_the_course() {
    // make2 (2.5) sits above break1 (2.4): the stretch between them is skipped.
    match DksProfile::new(0, 1.0, 2.5, 2.4, 1.0, [DksLevel::empty(); 4]) {
        Err(DksError::NotCovering { .. }) => {}
        other => panic!("expected NotCovering, got {other:?}"),
    }
    // break2 (1.1) sits above make1 (1.0).
    match DksProfile::new(0, 1.0, 2.0, 2.0, 1.1, [DksLevel::empty(); 4]) {
        Err(DksError::NotCovering { .. }) => {}
        other => panic!("expected NotCovering, got {other:?}"),
    }
}

#[test]
fn a_threshold_outside_the_course_is_refused() {
    for value in [0.05f32, 3.4] {
        match DksProfile::new(0, value, 3.0, 3.0, 1.6, [DksLevel::empty(); 4]) {
            Err(DksError::OutOfCourse { field, .. }) => assert_eq!(field, "make1"),
            other => panic!("value {value}: expected OutOfCourse, got {other:?}"),
        }
    }
}

#[test]
fn a_threshold_off_the_01_grid_is_refused() {
    match DksProfile::new(0, 1.65, 3.0, 3.0, 1.6, [DksLevel::empty(); 4]) {
        Err(DksError::OffStep { field, .. }) => assert_eq!(field, "make1"),
        other => panic!("expected OffStep, got {other:?}"),
    }
}

#[test]
fn an_index_past_the_table_is_refused() {
    match DksProfile::new(64, 1.6, 3.0, 3.0, 1.6, [DksLevel::empty(); 4]) {
        Err(DksError::IndexOutOfRange { index }) => assert_eq!(index, 64),
        other => panic!("expected IndexOutOfRange, got {other:?}"),
    }
}

#[test]
fn a_state_byte_above_two_is_refused() {
    match DksLevel::new(Target::new(0x04).unwrap(), [3, 0, 0, 0]) {
        Err(DksError::BadState { value, .. }) => assert_eq!(value, 3),
        other => panic!("expected BadState, got {other:?}"),
    }
}
