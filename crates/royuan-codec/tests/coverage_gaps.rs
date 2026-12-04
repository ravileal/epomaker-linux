//! As regras que a cobertura de campo mede e que dependem só de software:
//! a Fn que não se remapeia, o GIF que exige dois quadros, o delay que para em
//! 255 ms, o nome de macro que para em 20 caracteres e o envelope de curso do
//! fornecedor.

use royuan_codec::error::Error;
use royuan_codec::keymap::{KeySlot, Special};
use royuan_codec::macro_edit::{Macro, TextErrorKind, MAX_NAME_CHARS};
use royuan_codec::magnetic::{is_on_step, MmRange, TRAVEL_STEP_MM};
use royuan_codec::user_gif::{self, GifFrame, MAX_FRAME_DELAY_MS, MIN_FRAMES};
use royuan_codec::Family;

fn frame(frame_num: u8, delay_ms: u16) -> GifFrame {
    GifFrame {
        current_frame: 0,
        frame_num,
        delay_ms,
    }
}

#[test]
fn the_fn_slot_is_recognised_and_a_normal_slot_is_not() {
    assert!(KeySlot::Special(Special::Fn).is_fn());
    assert!(!KeySlot::Hid { usage: 0x04 }.is_fn());
    assert!(!KeySlot::Raw([0x0A, 0x01, 0x00, 0x00]).is_fn());
    assert!(KeySlot::decode([0x0A, 0x01, 0x00, 0x00]).is_fn());
}

#[test]
fn a_gif_with_one_frame_is_refused() {
    let one = frame(MIN_FRAMES - 1, 40);
    let error = user_gif::encode_page(Family::Gen2, &one, 0, &[0u8; 8]).unwrap_err();
    assert!(
        matches!(
            error,
            Error::FrameCount {
                got: 1,
                min: MIN_FRAMES
            }
        ),
        "{error}"
    );
    let two = frame(MIN_FRAMES, 40);
    assert!(user_gif::encode_page(Family::Gen2, &two, 0, &[0u8; 8]).is_ok());
    assert!(user_gif::encode_page(Family::Yc500, &two, 0, &[0u8; 8]).is_ok());
}

#[test]
fn the_frame_delay_stops_at_255_ms_on_both_families() {
    let top = frame(MIN_FRAMES, MAX_FRAME_DELAY_MS);
    assert!(user_gif::encode_page(Family::Gen2, &top, 0, &[0u8; 8]).is_ok());
    assert!(user_gif::encode_page(Family::Yc500, &top, 0, &[0u8; 8]).is_ok());

    let over = frame(MIN_FRAMES, MAX_FRAME_DELAY_MS + 1);
    let error = user_gif::encode_page(Family::Gen2, &over, 0, &[0u8; 8]).unwrap_err();
    assert!(matches!(error, Error::Range { max: 255, .. }), "{error}");
    assert!(user_gif::encode_page(Family::Yc500, &over, 0, &[0u8; 8]).is_err());
}

#[test]
fn a_macro_name_stops_at_twenty_characters() {
    let twenty = "A".repeat(MAX_NAME_CHARS);
    let line = format!("macro(1) name=\"{twenty}\" repeat=1: press(A) release(A)");
    let (index, macro_line) = Macro::parse_text(&line).expect("20 caracteres passam");
    assert_eq!(index, 1);
    assert_eq!(macro_line.name, twenty);

    let twenty_one = "A".repeat(MAX_NAME_CHARS + 1);
    let line = format!("macro(1) name=\"{twenty_one}\" repeat=1: press(A) release(A)");
    let error = Macro::parse_text(&line).expect_err("21 caracteres não passam");
    assert_eq!(error.kind, TextErrorKind::NameTooLong);
}

#[test]
fn the_vendor_travel_envelope_is_stricter_than_the_wire() {
    assert_eq!(MmRange::VENDOR_TRAVEL.min, 0.1);
    assert_eq!(MmRange::VENDOR_TRAVEL.max, 3.3);
    assert!(MmRange::VENDOR_TRAVEL.contains(3.3));
    assert!(!MmRange::VENDOR_TRAVEL.contains(3.31));
    assert!(MmRange::TRAVEL.contains(3.9), "o fio continua aceitando 4.0");
    assert_eq!(TRAVEL_STEP_MM, 0.005);
}

#[test]
fn a_value_off_the_vendor_grid_is_detected() {
    assert!(is_on_step(1.2, TRAVEL_STEP_MM));
    assert!(is_on_step(3.3, TRAVEL_STEP_MM));
    assert!(!is_on_step(1.2001, TRAVEL_STEP_MM));
    assert!(!is_on_step(f32::NAN, TRAVEL_STEP_MM));
}
