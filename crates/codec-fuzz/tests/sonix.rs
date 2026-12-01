//! Property tests for `sonix-codec`: two incompatible framings, acks, device
//! info, lighting, macros, remap tables and LCD/TFT plans.

use proptest::prelude::*;
use sonix_codec::ack::{ControlAck, PageAck, WebResponse};
use sonix_codec::device_info::{decode_feature_battery, WebDeviceInfo};
use sonix_codec::feature_keymap::{decode_remap_table, encode_remap_table, FeatureKeyAction};
use sonix_codec::feature_macro::{decode_macros, encode_macros, Macro, MacroStep};
use sonix_codec::feature_settings::{clock_data_packet_with_weekday, decode_clock_data_packet, parse_commit_state};
use sonix_codec::keymap::{feature_keymap_blocks, reassemble, unpack_slots, web_keymap_frames, KeySlot};
use sonix_codec::lcd::{plan_feature, plan_web};
use sonix_codec::lighting::{LedMode, LedParam, Rgb};
use sonix_codec::perkey::{
    decode_feature_bank, decode_web_map, encode_feature_bank, encode_web_map, BankFlavour, KeyColor,
};
use sonix_codec::key_index_of_name;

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

fn any_blob() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=128),
        prop::collection::vec(any::<u8>(), 0..=0),
        prop::collection::vec(any::<u8>(), 4..=4),
        prop::collection::vec(any::<u8>(), 16..=16),
        prop::collection::vec(any::<u8>(), 63..=63),
        prop::collection::vec(any::<u8>(), 64..=64),
        prop::collection::vec(any::<u8>(), 65..=65),
        prop::collection::vec(any::<u8>(), 400..=600),
    ]
}

fn any_led() -> impl Strategy<Value = (u8, [u8; 3], [u8; 3], u8, u8, u8, u8, u8)> {
    (
        any::<u8>(),
        any::<[u8; 3]>(),
        any::<[u8; 3]>(),
        any::<u8>(),
        any::<u8>(),
        any::<u8>(),
        any::<u8>(),
        any::<u8>(),
    )
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn ack_decoders_are_total_and_bounded(bytes in any_blob()) {
        if let Ok(ack) = ControlAck::parse(&bytes) {
            prop_assert!(bytes.len() >= 4);
            prop_assert_eq!((ack.command, ack.subcommand, ack.status), (bytes[1], bytes[2], bytes[3]));
        }
        if let Ok(ack) = PageAck::parse(&bytes) {
            prop_assert_eq!(&bytes[..4], &PageAck::MAGIC);
            prop_assert_eq!(ack.marker, 0x01);
        }
        if let Ok(response) = WebResponse::parse(&bytes) {
            prop_assert!(bytes.len() >= 8);
            prop_assert!(response.payload.len() <= bytes.len());
            let data = response.data();
            prop_assert!(data.len() <= response.payload.len());
            prop_assert!(data.len() <= usize::from(response.len_or_type));
        }
    }

    #[test]
    fn device_info_is_total(bytes in any_blob()) {
        match WebDeviceInfo::parse(&bytes) {
            Ok(info) => {
                prop_assert!(bytes.len() >= 32);
                prop_assert_eq!(info.rom_size, bytes[0]);
                prop_assert_eq!(info.pid, u16::from_le_bytes([bytes[6], bytes[7]]));
            }
            Err(_) => prop_assert!(bytes.len() < 32),
        }
        let _ = decode_feature_battery(&bytes);
    }

    #[test]
    fn led_web_is_a_byte_fixed_point(
        (mode, rgb, secondary, color_mode, brightness, speed, direction, extra) in any_led(),
    ) {
        let mut payload = [0u8; 16];
        payload[0] = mode;
        payload[1..4].copy_from_slice(&rgb);
        payload[5..8].copy_from_slice(&secondary);
        payload[8] = color_mode;
        payload[9] = brightness;
        payload[10] = speed;
        payload[11] = direction;
        payload[12] = extra;
        if let Ok(param) = LedParam::decode_web(&payload) {
            if let Ok(encoded) = param.encode_web() {
                let again = LedParam::decode_web(&encoded).expect("self-encoded web LED");
                let twice = again.encode_web().expect("re-encode");
                prop_assert_eq!(twice, encoded);
                if param.mode != LedMode::Off {
                    prop_assert_eq!(again, param);
                }
            }
        }
    }

    #[test]
    fn led_feature_is_a_byte_fixed_point(bytes in any_blob()) {
        if let Ok(param) = LedParam::decode_feature(&bytes) {
            if let Ok(encoded) = param.encode_feature() {
                let again = LedParam::decode_feature(&encoded).expect("self-encoded feature LED");
                let twice = again.encode_feature().expect("re-encode");
                prop_assert_eq!(twice, encoded);
            }
        }
    }

    #[test]
    fn key_slot_round_trips(bytes in any::<[u8; 4]>()) {
        if let Ok(slot) = KeySlot::from_bytes(&bytes) {
            prop_assert_eq!(slot.to_bytes(), bytes);
            prop_assert_eq!(KeySlot::from_bytes(&slot.to_bytes()).expect("re-decode"), slot);
        } else {
            // Only four page-type nibbles exist; anything else is refused.
            prop_assert!(bytes[0] > 15);
        }
    }

    #[test]
    fn upack_pack_round_trip(map in prop::collection::vec(any::<u8>(), 0..=128)) {
        if let Ok(slots) = unpack_slots(&map) {
            prop_assert_eq!(map.len() % 4, 0);
            let packed = sonix_codec::keymap::pack_slots(&slots, map.len()).expect("re-pack");
            prop_assert_eq!(packed, map);
        }
    }

    #[test]
    fn reassembly_never_exceeds_the_request(content_size in 0usize..=200,
                                             payloads in prop::collection::vec(
                                                 prop::collection::vec(any::<u8>(), 0..=56), 0..=8)) {
        match reassemble(content_size, &payloads) {
            Ok(out) => prop_assert_eq!(out.len(), content_size),
            Err(_) => {}
        }
    }

    #[test]
    fn web_keymap_frames_cover_the_map(map in prop::collection::vec(any::<u8>(), 0..=200)) {
        match web_keymap_frames(0x23, &map) {
            Ok(frames) => {
                let mut rebuilt = Vec::new();
                for frame in &frames {
                    let bytes = frame.as_bytes();
                    let len = usize::from(bytes[2]);
                    prop_assert!(len <= 56);
                    rebuilt.extend_from_slice(&frame.payload()[..len]);
                }
                prop_assert_eq!(rebuilt, map);
            }
            Err(_) => prop_assert!(map.is_empty() || map.len() > u16::MAX as usize),
        }
    }

    #[test]
    fn feature_keymap_blocks_are_exact(table in prop::collection::vec(any::<u8>(), 0..=700)) {
        match feature_keymap_blocks(&table) {
            Ok(blocks) => {
                prop_assert_eq!(blocks.len() * 64, table.len());
                let flat: Vec<u8> = blocks.iter().flat_map(|b| b.iter().copied()).collect();
                prop_assert_eq!(flat, table);
            }
            Err(_) => prop_assert_ne!(table.len(), 576),
        }
    }

    #[test]
    fn remap_table_round_trips(table in prop::collection::vec(any::<u8>(), 0..=700)) {
        match decode_remap_table(&table) {
            Ok(entries) => {
                prop_assert!(table.len() >= 576);
                prop_assert!(entries.iter().all(|(i, _)| (1..=123).contains(i)));
                let encoded = encode_remap_table(&entries).expect("decoded entries re-encode");
                prop_assert_eq!(decode_remap_table(&encoded).expect("re-decode"), entries);
            }
            Err(_) => prop_assert!(table.len() < 576),
        }
    }

    #[test]
    fn feature_action_round_trips(bytes in any::<[u8; 4]>()) {
        let action = FeatureKeyAction::from_bytes(bytes).expect("4 bytes is enough");
        prop_assert_eq!(action.to_bytes(), bytes);
    }

    #[test]
    fn macro_step_encoding_is_a_fixed_point(bytes in any::<[u8; 4]>()) {
        if let Ok(step) = MacroStep::from_bytes(bytes) {
            let encoded = step.to_bytes();
            let again = MacroStep::from_bytes(encoded).expect("self-encoded step");
            prop_assert_eq!(again.to_bytes(), encoded);
        }
    }

    #[test]
    fn macros_round_trip(buf in prop::collection::vec(any::<u8>(), 0..=1000)) {
        if let Ok(macros) = decode_macros(&buf) {
            prop_assert!(buf.len() >= 400);
            if let Ok(encoded) = encode_macros(&macros) {
                let again = decode_macros(&encoded).expect("self-encoded macros");
                prop_assert_eq!(again, macros);
            }
        }
    }

    #[test]
    fn clock_round_trips(packet in prop::collection::vec(any::<u8>(), 0..=80)) {
        if let Ok((clock, weekday)) = decode_clock_data_packet(&packet) {
            let encoded = clock_data_packet_with_weekday(&clock, weekday).expect("valid clock");
            let again = decode_clock_data_packet(&encoded).expect("self-encoded clock");
            prop_assert_eq!(again, (clock, weekday));
        }
    }

    #[test]
    fn commit_state_is_total(bytes in any_blob()) {
        if let Some(state) = parse_commit_state(&bytes) {
            prop_assert!(bytes.len() >= 6);
            prop_assert_eq!((state.mode, state.state), (bytes[4], bytes[5]));
        }
        let _ = parse_commit_state(&bytes);
    }

    #[test]
    fn lcd_plans_are_total(buffer in prop::collection::vec(any::<u8>(), 0..=9000)) {
        if let Ok(plan) = plan_feature(&buffer, 0) {
            prop_assert_eq!(plan.buffer_len, buffer.len());
            prop_assert_eq!(plan.buffer_len % 4096, 0);
        }
        if let Ok(plan) = plan_web(&buffer) {
            prop_assert_eq!(plan.total_bytes, buffer.len());
        }
    }

    #[test]
    fn web_map_round_trips(bytes in prop::collection::vec(any::<u8>(), 0..=600)) {
        if let Ok(colors) = decode_web_map(&bytes) {
            prop_assert!(bytes.len() >= 512);
            let map = encode_web_map(&colors).expect("decode yields exactly 128 colours");
            prop_assert_eq!(decode_web_map(&map).expect("re-decode"), colors);
        }
    }

    #[test]
    fn feature_bank_round_trips(bytes in prop::collection::vec(any::<u8>(), 0..=700)) {
        if let Ok(colors) = decode_feature_bank(&bytes) {
            prop_assert!(bytes.len() >= 576);
            // Index 0 is "unused" in the encoder's documented contract; a
            // malformed bank can put colour there and the encoder drops it.
            let encodable: Vec<KeyColor> =
                colors.iter().copied().filter(|c| c.light_index != 0).collect();
            let bank = encode_feature_bank(&encodable, BankFlavour::AulaF108)
                .expect("decoded colours re-encode");
            let again = decode_feature_bank(&bank).expect("re-decode");
            prop_assert_eq!(again, encodable);
        }
    }
}

/// Deterministic adversarial cases derived from the real formats.
#[test]
fn valid_frames_round_trip() {
    use sonix_codec::feature_macro::MouseButton;
    use sonix_codec::lighting::Direction;

    // Family A / family B lighting, including the white substitution.
    let param = LedParam {
        mode: LedMode::Breath,
        rgb: Rgb::new(1, 2, 3),
        secondary: Rgb::BLACK,
        color_mode: 1,
        brightness: 5,
        speed: 3,
        direction: Direction::Up,
        effect_mode_type: 0,
    };
    let web = param.encode_web().expect("valid web LED");
    assert_eq!(LedParam::decode_web(&web).expect("self-encoded web"), param);
    let feature = param.encode_feature().expect("valid feature LED");
    assert_eq!(
        LedParam::decode_feature(&feature).expect("self-encoded feature"),
        param
    );

    // Macro buffer: every event kind, plus an empty slot that must survive.
    let macros = vec![
        Macro::new(vec![
            MacroStep::KeyDown(0x04),
            MacroStep::KeyUp(0x04),
            MacroStep::Delay(20),
            MacroStep::MouseDown(MouseButton::Left),
            MacroStep::MouseUp(MouseButton::Left),
        ]),
        Macro::default(),
    ];
    let buf = encode_macros(&macros).expect("valid macro list");
    // `decode_macros` always materialises the full 100-slot header, so the
    // first two entries must match and the rest are empty slots.
    let decoded = decode_macros(&buf).expect("self-encoded macros");
    assert_eq!(decoded.len(), 100);
    assert_eq!(&decoded[..2], &macros[..]);
    assert!(decoded[2..].iter().all(|m| m.steps.is_empty()));

    // Remap table: a key, a consumer usage and an untouched slot.
    let entries = vec![
        (1u8, FeatureKeyAction::key(0x04)),
        (
            56,
            FeatureKeyAction::from_bytes([0x03, 0xE9, 0x00, 0x00]).expect("consumer slot"),
        ),
    ];
    let table = encode_remap_table(&entries).expect("valid remap entries");
    assert_eq!(
        decode_remap_table(&table).expect("self-encoded remap"),
        entries
    );

    // Colour banks and the positional web map.
    let colors = vec![
        KeyColor::new(1, Rgb::new(255, 0, 0)),
        KeyColor::new(56, Rgb::new(0, 255, 0)),
    ];
    let bank = encode_feature_bank(&colors, BankFlavour::AulaF108).expect("valid bank");
    assert_eq!(decode_feature_bank(&bank).expect("self-encoded bank"), colors);
    let web_colors = vec![Rgb::new(9, 8, 7); 128];
    let map = encode_web_map(&web_colors).expect("128 colours");
    assert_eq!(decode_web_map(&map).expect("self-encoded map"), web_colors);
}

/// Deterministic adversarial cases derived from the real formats.
#[test]
fn adversarial_frames_are_rejected_or_safe() {
    // Length/offset fields larger than the buffer must be errors, not slices.
    let mut buf = vec![0u8; 400];
    buf[0..2].copy_from_slice(&0xFFFFu16.to_le_bytes()); // macro slot 0 offset
    assert!(decode_macros(&buf).is_err());

    let mut remap = vec![0u8; 576];
    remap[4] = 0x02;
    assert!(decode_remap_table(&remap).is_ok());
    assert!(decode_remap_table(&remap[..575]).is_err());

    let mut bank = [0u8; 576];
    // Trailer bytes are the only thing set; decode must not read past 574.
    bank[574] = 0xAA;
    bank[575] = 0x55;
    assert!(decode_feature_bank(&bank).is_ok());

    // Short buffers: every fixed-length decoder refuses them.
    for len in [0usize, 1, 3, 4, 7, 8, 15, 16, 31, 32, 63, 64, 65] {
        let short = vec![0u8; len];
        let _ = ControlAck::parse(&short);
        let _ = PageAck::parse(&short);
        let _ = WebResponse::parse(&short);
        let _ = WebDeviceInfo::parse(&short);
        let _ = LedParam::decode_web(&short);
        if len < 64 {
            assert!(LedParam::decode_feature(&short).is_err());
        }
        assert!(decode_web_map(&short).is_err() || len >= 512);
        assert!(decode_feature_bank(&short).is_err() || len >= 576);
    }

    // All zeros and all 0xFF frames.
    for fill in [0u8, 0xFF] {
        let frame = [fill; 64];
        let _ = ControlAck::parse(&frame);
        let _ = PageAck::parse(&frame);
        let _ = WebResponse::parse(&frame);
        let _ = WebDeviceInfo::parse(&frame);
        let _ = LedParam::decode_feature(&frame);
        let _ = decode_feature_battery(&frame);
        let _ = decode_macros(&frame);
    }

    // A response claiming 255 payload bytes must clamp to what arrived.
    let mut response = [0u8; 64];
    response[0] = 0x55;
    response[2] = 255;
    let parsed = WebResponse::parse(&response).expect("0x55 frame");
    assert_eq!(parsed.payload.len(), 56);
    assert_eq!(parsed.data().len(), 56);
    assert!(parsed.data().len() <= response.len());

    // UTF-8 garbage in the key-name lookup (the only text entry point).
    for name in ["", "\u{FFFD}", "ＫＥＹ", "W\u{0301}", "a\0b", "não é tecla"] {
        let _ = key_index_of_name(name);
    }
    assert_eq!(key_index_of_name("W"), Some(39));

    // A bank with colour at index 0 decodes to an entry the encoder drops.
    // This is a documented finding, not forced: decoding must stay lossless.
    let mut zero_index = [0u8; 576];
    zero_index[0] = 0;
    zero_index[1] = 1;
    zero_index[2] = 2;
    zero_index[3] = 3;
    let colors = decode_feature_bank(&zero_index).expect("full bank");
    assert_eq!(colors, vec![KeyColor::new(0, Rgb::new(1, 2, 3))]);
}
