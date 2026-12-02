//! Byte-exact frame tests. No audio involved: the 64-byte report is the whole
//! contract with the keyboard.

use epomaker_music::frame::{
    build_frame, build_frame_from_values, Frame, COMMAND, FRAME_LEN, LEVEL_COUNT, LEVEL_MAX,
};

/// Known level vector: every level value appears at least once, including the
/// ends of the scale (0 and 6) and a repeat in the middle.
const KNOWN_LEVELS: [u8; LEVEL_COUNT] = [
    0, 1, 2, 3, 4, 5, 6, 5, 4, 3, 2, 1, 0, 6, 0, 6, 3, 3, 0, 1, 6,
];

/// Hand-written expectation for `KNOWN_LEVELS`, independent of the builder.
const KNOWN_FRAME_HEX: &str = "\
52 59 0d 00 00 00 00 00 00 01 02 03 04 05 06 05 04 03 02 01 00 06 00 06 03 03 00 01 06 \
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
00 00 00 00 00 00 00";

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).expect("valid hex literal"))
        .collect()
}

#[test]
fn known_level_vector_is_byte_exact() {
    let expected = hex_to_bytes(KNOWN_FRAME_HEX);
    assert_eq!(
        expected.len(),
        FRAME_LEN,
        "reference literal must be 64 bytes"
    );

    let produced = Frame::from_levels(&KNOWN_LEVELS);
    assert_eq!(produced.to_vec(), expected);
}

#[test]
fn frame_has_no_sequence_header_and_no_checksum() {
    let bytes = build_frame(&KNOWN_LEVELS);
    assert_eq!(&bytes[0..2], b"RY");
    assert_eq!(u16::from_le_bytes([bytes[2], bytes[3]]), COMMAND);
    assert_eq!(COMMAND, 0x000d);
    assert_eq!(&bytes[4..8], &[0u8; 4]);
    // The vendor's 22-byte normalisation writes 0x00 right after the levels.
    assert_eq!(bytes[8 + LEVEL_COUNT], 0x00);
    // Everything after the terminator is zero padding, including byte 63:
    // there is no trailing checksum in this frame.
    assert!(bytes[8 + LEVEL_COUNT + 1..].iter().all(|&b| b == 0));
}

#[test]
fn levels_are_placed_at_offset_eight() {
    let mut levels = [0u8; LEVEL_COUNT];
    levels[0] = LEVEL_MAX;
    levels[20] = 3;
    let bytes = build_frame(&levels);
    assert_eq!(bytes[8], 6);
    assert_eq!(bytes[28], 3);
    assert_eq!(&bytes[9..28], &[0u8; 19]);
}

#[test]
fn out_of_range_levels_are_clamped() {
    let bytes = build_frame(&[200u8; LEVEL_COUNT]);
    for i in 0..LEVEL_COUNT {
        assert_eq!(bytes[8 + i], LEVEL_MAX);
    }
}

#[test]
fn values_are_quantised_with_roundf_semantics() {
    let values = [
        0.0, 0.07, 0.09, 0.25, 0.5, 0.75, 0.99, 1.0, 2.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0,
    ];
    let bytes = build_frame_from_values(&values);
    assert_eq!(
        &bytes[8..29],
        &[0, 0, 1, 2, 3, 5, 6, 6, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
}

#[test]
fn typed_frame_round_trips_levels_and_command() {
    let frame = Frame::new(&KNOWN_LEVELS);
    assert_eq!(frame.levels(), KNOWN_LEVELS);
    assert_eq!(frame.command(), 0x000d);
    assert_eq!(frame.as_bytes().len(), 64);
    assert_eq!(Frame::from_bytes(frame.into_bytes()), frame);
    assert_eq!(frame.to_hex().split(' ').count(), 64);
}

#[test]
fn silent_frame_is_all_zero_after_the_header() {
    let frame = Frame::new(&[0u8; LEVEL_COUNT]);
    assert_eq!(&frame.as_bytes()[0..4], &[0x52, 0x59, 0x0d, 0x00]);
    assert!(frame.as_bytes()[4..].iter().all(|&b| b == 0));
}
