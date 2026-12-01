//! Property tests for `ch585-codec`: a 64-byte feature report, checksum at
//! byte 7, and the dongle's status frame.

use proptest::prelude::*;
use ch585_codec::dongle::DongleStatus;
use ch585_codec::dpi::{self, DpiBlock};
use ch585_codec::frame::{self, Frame, Report, CHECKSUM_INDEX};
use ch585_codec::info::{parse_battery, parse_device_info, parse_profile};
use ch585_codec::macro_slots;
use ch585_codec::report_rate;
use ch585_codec::Opcode;

fn cfg() -> ProptestConfig {
    // 96 keeps the workspace suite short; CODEC_FUZZ_CASES raises it for a
    // longer local sweep without changing the default.
    let cases = std::env::var("CODEC_FUZZ_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(96);
    ProptestConfig {
        cases,
        ..ProptestConfig::default()
    }
}

fn any_report() -> impl Strategy<Value = Report> {
    prop::collection::vec(any::<u8>(), 64)
        .prop_map(|v| <[u8; 64]>::try_from(v).expect("64 bytes"))
}

fn any_blob() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=128),
        prop::collection::vec(any::<u8>(), 0..=0),
        prop::collection::vec(any::<u8>(), 6..=6),
        prop::collection::vec(any::<u8>(), 55..=55),
        prop::collection::vec(any::<u8>(), 56..=56),
        prop::collection::vec(any::<u8>(), 63..=63),
        prop::collection::vec(any::<u8>(), 64..=64),
        prop::collection::vec(any::<u8>(), 65..=65),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn frame_adopts_and_returns_the_same_bytes(bytes in any_report()) {
        let frame = Frame::from_report(bytes);
        prop_assert_eq!(frame.into_report(), bytes);
    }

    #[test]
    fn every_report_parser_is_total(bytes in any_report()) {
        let _ = parse_battery(&bytes);
        let _ = parse_device_info(&bytes);
        let _ = parse_profile(&bytes);
        let _ = dpi::parse(&bytes);
        let _ = report_rate::parse(&bytes);
        let _ = frame::verify(&bytes);
        let _ = frame::checksum(&bytes);
        let _ = Frame::from_report(bytes).verify_checksum();

        if let Ok(battery) = parse_battery(&bytes) {
            prop_assert_eq!(bytes[0], Opcode::GetBattery.wire());
            prop_assert_eq!(battery, bytes[1]);
        }
        if let Ok(info) = parse_device_info(&bytes) {
            prop_assert_eq!(bytes[0], Opcode::GetVersionId.wire());
            prop_assert_eq!(info.mode, bytes[5]);
            prop_assert_eq!(info.id_bytes, [bytes[1], bytes[2], bytes[3], bytes[4]]);
        }
        if let Ok(profile) = parse_profile(&bytes) {
            prop_assert_eq!(bytes[0], Opcode::GetProfile.wire());
            prop_assert!(profile <= 7);
            prop_assert_eq!(profile, bytes[1]);
        }
    }

    #[test]
    fn dpi_body_round_trips(body in prop::collection::vec(any::<u8>(), 0..=100)) {
        match DpiBlock::from_body(&body) {
            Ok(block) => {
                prop_assert!(body.len() >= 56);
                let encoded = block.body();
                let again = DpiBlock::from_body(&encoded).expect("self-encoded body");
                prop_assert_eq!(again.slots, block.slots);
                prop_assert_eq!(again.body(), encoded);
            }
            Err(_) => prop_assert!(body.len() < 56),
        }
    }

    #[test]
    fn dpi_parse_only_reads_the_body(bytes in any_report()) {
        if let Ok(block) = dpi::parse(&bytes) {
            prop_assert_eq!(bytes[0], Opcode::GetSensorDpi.wire());
            prop_assert_eq!(block.current, bytes[2]);
            prop_assert_eq!(block.count, bytes[3]);
            // Every slot must be reconstructive from the same 56 bytes.
            let again = DpiBlock::from_body(&bytes[8..]).expect("body is 56 bytes");
            prop_assert_eq!(again.slots, block.slots);
        }
    }

    #[test]
    fn dongle_status_is_bounded(bytes in any_blob()) {
        match DongleStatus::parse(&bytes) {
            Ok(status) => {
                prop_assert!(bytes.len() >= 6);
                prop_assert!(bytes.iter().any(|b| *b != 0), "all-zero frame must be refused");
                prop_assert!(bytes[3] <= 1 && bytes[4] <= 1 && bytes[5] <= 1);
                prop_assert!(bytes[1] <= 100 && bytes[2] <= 100);
                prop_assert_eq!(status.keyboard_battery, bytes[1]);
                prop_assert_eq!(status.mouse_battery, bytes[2]);
                prop_assert_eq!(status.keyboard_offline, bytes[3] != 0);
                prop_assert_eq!(status.mouse_offline, bytes[4] != 0);
                prop_assert_eq!(status.send_done, bytes[5] != 0);
            }
            Err(_) => {
                prop_assert!(bytes.len() < 6
                    || bytes.iter().all(|b| *b == 0)
                    || bytes[3] > 1
                    || bytes[4] > 1
                    || bytes[5] > 1
                    || bytes[1] > 100
                    || bytes[2] > 100);
            }
        }
    }
}

/// Deterministic adversarial cases derived from the real format.
#[test]
fn adversarial_frames_are_rejected_or_safe() {
    // Checksum off by one: a sealed frame is accepted, its neighbour is not.
    let frame = Frame::command(Opcode::GetVersionId, &[]).expect("empty payload");
    assert!(frame.verify_checksum().is_ok());
    let mut off = frame.into_report();
    off[CHECKSUM_INDEX] = off[CHECKSUM_INDEX].wrapping_add(1);
    assert!(frame::verify(&off).is_err());

    // Report ID/length: 63 bytes is not a report, 64 is.
    assert!(frame::verify(&[0u8; 63]).is_err());
    assert!(frame::verify(&[0u8; 65]).is_err());

    // Length field larger than the buffer: a DPI body missing one byte.
    assert!(DpiBlock::from_body(&[0u8; 55]).is_err());
    assert!(DpiBlock::from_body(&[0u8; 56]).is_ok());

    // Page index out of range on the macro writer (5 pages only).
    for page in [5u8, 6, 255] {
        assert!(macro_slots::set_page(0, page, &[0u8; 8], false).is_err());
    }
    assert!(macro_slots::set_page(0, 4, &[0u8; 8], true).is_ok());

    // All zeros and all 0xFF reports.
    for fill in [0u8, 0xFF] {
        let report = [fill; 64];
        let _ = parse_battery(&report);
        let _ = parse_device_info(&report);
        let _ = parse_profile(&report);
        let _ = dpi::parse(&report);
        let _ = report_rate::parse(&report);
        let _ = DongleStatus::parse(&report);
    }

    // Dongle status: too short, all zero, out-of-range flags/batteries.
    assert!(DongleStatus::parse(&[0u8; 5]).is_err());
    assert!(DongleStatus::parse(&[0u8; 6]).is_err());
    let mut bad = [0u8; 11];
    bad[0] = 1;
    bad[3] = 2;
    assert!(DongleStatus::parse(&bad).is_err());
    let mut bad = [0u8; 11];
    bad[0] = 1;
    bad[1] = 101;
    assert!(DongleStatus::parse(&bad).is_err());
    let mut good = [0u8; 11];
    good[0] = 1;
    good[1] = 100;
    good[3] = 0;
    good[5] = 1;
    assert!(DongleStatus::parse(&good).is_ok());
}
