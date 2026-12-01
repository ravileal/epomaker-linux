//! Property tests for `royuan-codec`: 64-byte feature reports, bulk pages,
//! macros, lighting and receiver status.

use proptest::prelude::*;
use royuan_codec::frame::{self, ChecksumSlot};
use royuan_codec::json::{layer_from_json, layer_to_json};
use royuan_codec::keymap::{
    decode_layer, decode_single_slot_gen2, encode_single_slot_gen2, KeySlot, KeymapPage, Layer,
    LayerKind, BULK_PAYLOAD, LAYER_BYTES,
};
use royuan_codec::led::{decode_sledparam, encode_sledparam, LedParam};
use royuan_codec::macro_blob::{verify_page, Macro, MacroPage};
use royuan_codec::receiver::ReceiverStatus;
use royuan_codec::{Family, Os};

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

fn any_frame() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=128),
        prop::collection::vec(any::<u8>(), 0..=0),
        prop::collection::vec(any::<u8>(), 9..=9),
        prop::collection::vec(any::<u8>(), 63..=63),
        prop::collection::vec(any::<u8>(), 64..=64),
        prop::collection::vec(any::<u8>(), 65..=65),
        prop::collection::vec(any::<u8>(), 256..=256),
    ]
}

fn family() -> impl Strategy<Value = Family> {
    prop_oneof![Just(Family::Yc500), Just(Family::Gen2)]
}

fn layer_kind() -> impl Strategy<Value = LayerKind> {
    prop_oneof![Just(LayerKind::Base), Just(LayerKind::Fn)]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn key_slot_round_trips(bytes in any::<[u8; 4]>()) {
        let slot = KeySlot::decode(bytes);
        prop_assert_eq!(slot.encode(), bytes);
        prop_assert_eq!(KeySlot::decode(slot.encode()), slot);
    }

    #[test]
    fn layer_from_bytes_is_exact(bytes in prop::collection::vec(any::<u8>(), 0..=600)) {
        match Layer::from_bytes(&bytes) {
            Ok(layer) => {
                prop_assert_eq!(bytes.len(), LAYER_BYTES);
                prop_assert_eq!(layer.to_bytes(), bytes);
            }
            Err(_) => prop_assert_ne!(bytes.len(), LAYER_BYTES),
        }
    }

    #[test]
    fn keymap_page_decode_encode_is_a_fixed_point(
        family in family(),
        report in any_frame(),
    ) {
        if let Ok(page) = KeymapPage::decode(family, &report) {
            prop_assert!(page.payload.len() <= BULK_PAYLOAD);
            prop_assert!(page.payload.len() <= report.len());
            if let Ok(encoded) = page.encode() {
                let again = KeymapPage::decode(family, &encoded).expect("self-encoded page");
                prop_assert_eq!(again, page);
            }
        }
    }

    #[test]
    fn macro_decode_encode_is_a_fixed_point(bytes in any_frame()) {
        if let Ok(parsed) = Macro::decode(&bytes) {
            let encoded = parsed.encode();
            let again = Macro::decode(&encoded).expect("self-encoded macro");
            prop_assert_eq!(again, parsed);
        }
    }

    #[test]
    fn macro_page_decode_encode_is_a_fixed_point(
        family in family(),
        report in any_frame(),
    ) {
        if let Ok(page) = MacroPage::decode(family, &report) {
            prop_assert!(page.payload.len() <= 56);
            if let Ok(encoded) = page.encode() {
                let again = MacroPage::decode(family, &encoded).expect("self-encoded macro page");
                prop_assert_eq!(again, page);
            }
        }
    }

    #[test]
    fn ledparam_decode_encode_is_a_fixed_point(
        family in family(),
        report in any_frame(),
    ) {
        if let Ok(param) = LedParam::decode(family, &report) {
            let encoded = param.encode_set(family).expect("decoded param re-encodes");
            let again = LedParam::decode(family, &encoded).expect("self-encoded LED");
            prop_assert_eq!(again, param);
        }
    }

    #[test]
    fn sledparam_decode_encode_is_a_fixed_point(
        family in family(),
        report in any_frame(),
    ) {
        if let Ok((mode, speed, brightness, option, flags, rgb)) =
            decode_sledparam(family, &report)
        {
            let mut encoded = encode_sledparam(family, mode, speed, brightness, option, flags, rgb);
            // `encode_sledparam` builds the SET frame; the decoder reads the
            // GET reply, which carries the same bytes under `sledparam_get`.
            encoded[0] = family.sledparam_get();
            let again = decode_sledparam(family, &encoded).expect("self-encoded SLED");
            prop_assert_eq!(again, (mode, speed, brightness, option, flags, rgb));
        }
    }

    #[test]
    fn receiver_status_never_reads_past_input(reply in any_frame()) {
        match ReceiverStatus::decode(&reply) {
            Ok(status) => {
                prop_assert!(reply.len() >= 9);
                prop_assert_eq!(&status.raw[..], &reply[..9]);
            }
            Err(_) => prop_assert!(reply.len() < 9),
        }
    }

    #[test]
    fn checksum_verify_is_total(report in any_frame(), byte8 in any::<bool>()) {
        let slot = if byte8 { ChecksumSlot::Byte8 } else { ChecksumSlot::Byte7 };
        if frame::verify(&report, slot).is_ok() {
            prop_assert!(report.len() >= 64);
        }
        let _ = frame::verify(&report, slot);
        let _ = verify_page(&report);
    }

    #[test]
    fn single_slot_gen2_round_trips(report in any_frame()) {
        if let Ok((profile, slot, os, apply, value)) = decode_single_slot_gen2(&report) {
            if slot < 128 {
                let encoded =
                    encode_single_slot_gen2(profile, slot, os, apply, value).expect("re-encode");
                let again = decode_single_slot_gen2(&encoded).expect("self-encoded slot");
                prop_assert_eq!(again, (profile, slot, os, apply, value));
            }
        }
    }

    #[test]
    fn layer_reassembly_is_bounded(
        family in family(),
        layer in layer_kind(),
        pages in prop::collection::vec(any_frame(), 0..=12),
    ) {
        let decoded: Vec<KeymapPage> = pages
            .iter()
            .filter_map(|r| KeymapPage::decode(family, r).ok())
            .collect();
        match decode_layer(family, layer, &decoded) {
            Ok(bytes) => {
                prop_assert!(bytes.len() <= decoded.len() * BULK_PAYLOAD);
                prop_assert_eq!(bytes.len(), decoded.iter().map(|p| p.payload.len()).sum::<usize>());
            }
            Err(_) => {}
        }
    }

    #[test]
    fn json_layer_round_trips(text in ".*") {
        if let Ok(layer) = layer_from_json(&text) {
            let encoded = layer_to_json(&layer).expect("decoded layer re-encodes");
            let again = layer_from_json(&encoded).expect("self-encoded layer");
            prop_assert_eq!(again, layer);
        }
    }
}

/// Deterministic adversarial frames from the real formats.
#[test]
fn valid_frames_round_trip() {
    use royuan_codec::keymap::{encode_layer, KeySlot};
    use royuan_codec::led::{encode_sledparam, LedFlags, Rgb, Speed};
    use royuan_codec::macro_blob::{macro_pages, MacroStep, MACRO_PAGE_PAYLOAD};

    // Lighting, both families, including the 0xFAFAFA white substitution.
    for family in [Family::Yc500, Family::Gen2] {
        let param = LedParam::new(
            3,
            Speed::from_host(2).expect("host speed 2"),
            100,
            5,
            LedFlags::Fixed,
            Rgb::new(10, 20, 30),
        );
        let report = param.encode_set(family).expect("valid LED");
        assert_eq!(LedParam::decode(family, &report).expect("self-encoded"), param);

        let white = LedParam::new(
            1,
            Speed::from_host(0).expect("host speed 0"),
            5,
            0,
            LedFlags::Rainbow,
            Rgb::WHITE,
        );
        let report = white.encode_set(family).expect("valid white LED");
        assert_eq!(LedParam::decode(family, &report).expect("self-encoded"), white);

        // `GET_SLEDPARAM` replies carry the same bytes under the read opcode.
        let mut sled = encode_sledparam(family, 2, 3, 4, 1, LedFlags::Fixed, Rgb::new(1, 2, 3));
        sled[0] = family.sledparam_get();
        assert_eq!(
            decode_sledparam(family, &sled).expect("self-encoded SLED"),
            (2, 3, 4, 1, LedFlags::Fixed, Rgb::new(1, 2, 3))
        );
    }

    // Bulk pages, both header shapes.
    let yc_page = KeymapPage::yc500(LayerKind::Base, 3, 2, &[7u8; 56]);
    let report = yc_page.encode().expect("valid yc500 page");
    assert_eq!(
        KeymapPage::decode(Family::Yc500, &report).expect("self-encoded page"),
        yc_page
    );
    let gen2_page = KeymapPage::gen2(1, 9, Os::Win, true, &[9u8; 8]);
    let report = gen2_page.encode().expect("valid gen2 last page");
    assert_eq!(
        KeymapPage::decode(Family::Gen2, &report).expect("self-encoded page"),
        gen2_page
    );

    // Whole layers: yc500 transmits 9×56 = 504 of the 512 bytes.
    let mut layer = [0u8; LAYER_BYTES];
    let slots = [
        KeySlot::Hid { usage: 0x04 },
        KeySlot::MouseButton { button: 1 },
        KeySlot::Consumer { usage: 0x00E9 },
        KeySlot::Macro {
            mode: royuan_codec::keymap::MacroMode::Hold,
            index: 3,
        },
        KeySlot::Special(royuan_codec::keymap::Special::Fn),
        KeySlot::Combo {
            first: 0x04,
            second: 0x05,
        },
    ];
    for (i, slot) in slots.iter().enumerate() {
        layer[i * 4..i * 4 + 4].copy_from_slice(&slot.encode());
    }
    for (family, expected) in [(Family::Yc500, 504usize), (Family::Gen2, 512)] {
        let reports = encode_layer(family, LayerKind::Base, 2, Os::Win, &layer)
            .expect("valid layer");
        let pages: Vec<KeymapPage> = reports
            .iter()
            .map(|r| KeymapPage::decode(family, r).expect("self-encoded page"))
            .collect();
        let rebuilt =
            decode_layer(family, LayerKind::Base, &pages).expect("reassemble layer");
        assert_eq!(rebuilt.len(), expected);
        assert_eq!(&rebuilt[..], &layer[..expected]);
    }

    // Macro content and its page packets.
    let macro_ = Macro::new(
        2,
        vec![
            MacroStep::Key {
                code: 0x04,
                down: true,
                delay_ms: 20,
            },
            MacroStep::Key {
                code: 0x04,
                down: false,
                delay_ms: 200,
            },
            MacroStep::Move {
                x: -3,
                y: 4,
                delay_ms: 0,
            },
        ],
    );
    let blob = macro_.encode();
    assert_eq!(Macro::decode(&blob).expect("self-encoded macro"), macro_);
    for (slot, page) in [(0u8, 0u8), (49, 4)] {
        let mut payload = vec![0u8; MACRO_PAGE_PAYLOAD];
        payload[0] = 0xA5;
        let page_struct = MacroPage {
            family: Family::Gen2,
            slot,
            page,
            last: page == 4,
            payload,
        };
        let report = page_struct.encode().expect("valid macro page");
        assert_eq!(
            MacroPage::decode(Family::Gen2, &report).expect("self-encoded page"),
            page_struct
        );
    }
    let reports = macro_pages(Family::Yc500, 3, &blob).expect("macro pages");
    assert!(!reports.is_empty());
}

#[test]
fn adversarial_frames_are_rejected_or_safe() {
    use royuan_codec::frame::{place_payload, seal, verify};

    let mut valid = [0u8; 64];
    valid[0] = Family::Gen2.keymap_set();
    valid[1] = 0;
    valid[2] = 0xFF;
    valid[3] = 0;
    valid[4] = 8;
    valid[5] = 1;
    valid[6] = Os::Win.code();
    valid = seal(valid, ChecksumSlot::Byte7);

    // Checksum off by one: the frame that was valid must now be refused.
    assert!(verify(&valid, ChecksumSlot::Byte7).is_ok());
    let mut off = valid;
    off[7] = off[7].wrapping_add(1);
    assert!(verify(&off, ChecksumSlot::Byte7).is_err());

    // Page index out of range: gen2 allows 0..=9, yc500 0..=8.
    for (family, page) in [(Family::Gen2, 10u8), (Family::Yc500, 9)] {
        let mut report = [0u8; 64];
        report[0] = family.keymap_set();
        report[1] = 0;
        report[2] = if family == Family::Gen2 { 0xFF } else { 0xF8 };
        report[3] = if family == Family::Gen2 { page } else { 1 };
        report[4] = if family == Family::Gen2 { 0 } else { page };
        if family == Family::Gen2 {
            report[6] = Os::Win.code();
        }
        let decoded = KeymapPage::decode(family, &report).expect("frame shape is valid");
        assert!(decoded.encode().is_err(), "page {page} must not encode");
    }

    // Length field larger than the buffer: a gen2 page claiming 57 bytes of
    // the 56-byte window must be refused, not sliced past the report.
    let mut report = [0u8; 64];
    report[0] = Family::Gen2.keymap_set();
    report[2] = 0xFF;
    report[4] = 57;
    report[6] = Os::Win.code();
    assert!(KeymapPage::decode(Family::Gen2, &report).is_err());

    // Truncated reports: every fixed-64 entry point must refuse them.
    for len in [0usize, 1, 8, 9, 63, 65] {
        let short = vec![0xFFu8; len];
        assert!(KeymapPage::decode(Family::Gen2, &short).is_err());
        assert!(MacroPage::decode(Family::Yc500, &short).is_err());
        assert!(LedParam::decode(Family::Yc500, &short).is_err());
        assert!(decode_sledparam(Family::Yc500, &short).is_err());
    }
    assert!(decode_single_slot_gen2(&[0u8; 63]).is_err());
    assert!(ReceiverStatus::decode(&[0u8; 8]).is_err());

    // All zeros and all 0xFF never panic, whatever they answer.
    for fill in [0u8, 0xFF] {
        let frame_bytes = [fill; 64];
        let _ = KeymapPage::decode(Family::Yc500, &frame_bytes);
        let _ = KeymapPage::decode(Family::Gen2, &frame_bytes);
        let _ = MacroPage::decode(Family::Gen2, &frame_bytes);
        let _ = LedParam::decode(Family::Gen2, &frame_bytes);
        let _ = Macro::decode(&frame_bytes);
        let _ = ReceiverStatus::decode(&frame_bytes);
    }

    // UTF-8 garbage in the JSON layer loader (the only text entry point).
    for text in ["", "{", "\u{FFFD}\u{FFFD}", "{\"slots\":[\"não é slot\"]}", "null"] {
        let _ = layer_from_json(text);
    }

    // A payload that cannot fit in the report is refused by the writer.
    let mut frame_bytes = [0u8; 64];
    assert!(place_payload(&mut frame_bytes, 60, &[1, 2, 3, 4, 5, 6]).is_err());
}
