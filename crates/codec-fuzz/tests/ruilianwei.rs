//! Property tests for `ruilianwei-codec`: a 63-byte proprietary packet with a
//! declared length, plus per-command payload decoders.

use proptest::prelude::*;
use ruilianwei_codec::adc::AdcBlock;
use ruilianwei_codec::advanced_key::AdvancedSlot;
use ruilianwei_codec::fn_lock::FnLockBitmap;
use ruilianwei_codec::frame::Response;
use ruilianwei_codec::keymap::{Layer, LayerAssembler};
use ruilianwei_codec::lighting::{
    decode_custom_number, CustomAssembler, CustomIndex, Effect, LightingList, Side,
};
use ruilianwei_codec::macro_slot::MacroSlot;
use ruilianwei_codec::profile;
use ruilianwei_codec::report_rate::{self, ReportRate};
use ruilianwei_codec::shaft::{self, TABLE_LEN};
use ruilianwei_codec::socd;
use ruilianwei_codec::transport::strip_report_id;
use ruilianwei_codec::trigger::{TriggerConfig, TriggerKey};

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
        prop::collection::vec(any::<u8>(), 5..=5),
        prop::collection::vec(any::<u8>(), 40..=40),
        prop::collection::vec(any::<u8>(), 62..=62),
        prop::collection::vec(any::<u8>(), 63..=63),
        prop::collection::vec(any::<u8>(), 64..=64),
        prop::collection::vec(any::<u8>(), 65..=65),
        prop::collection::vec(any::<u8>(), 256..=256),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn response_parse_is_bounded(bytes in any_blob()) {
        match Response::parse(&bytes) {
            Ok(response) => {
                let len = usize::from(bytes[4]);
                prop_assert!(bytes.len() >= 5 + len);
                prop_assert_eq!(response.payload().len(), len);
                prop_assert_eq!(response.payload(), &bytes[5..5 + len]);
                prop_assert_eq!(response.command, bytes[0]);
                prop_assert_eq!(response.page, u16::from_be_bytes([bytes[2], bytes[3]]));
            }
            Err(_) => {
                prop_assert!(bytes.len() < 5 || bytes.len() < 5 + usize::from(bytes[4]));
            }
        }
    }

    #[test]
    fn strip_report_id_never_grows(bytes in any_blob()) {
        let out = strip_report_id(&bytes);
        prop_assert!(out.len() <= bytes.len());
        prop_assert!(out.len() == 63 || out.len() == bytes.len());
    }

    #[test]
    fn layer_assembler_is_total(
        layer in prop_oneof![Just(Layer::Default), Just(Layer::Fn)],
        packets in prop::collection::vec(any_blob(), 0..=12),
    ) {
        let mut assembler = LayerAssembler::new(layer);
        for packet in &packets {
            let accepted = assembler.push(packet);
            if accepted {
                prop_assert!(packet.len() >= 5);
                prop_assert_eq!(packet[1], layer.read_sub());
                prop_assert!(u16::from_be_bytes([packet[2], packet[3]]) < 10);
            }
        }
    }

    #[test]
    fn macro_slot_encoding_is_a_fixed_point(buf in any_blob()) {
        if let Some(slot) = MacroSlot::decode(&buf) {
            prop_assert!(buf.len() >= 256);
            if let Ok(bytes) = slot.encode() {
                let again = MacroSlot::decode(&bytes).expect("self-encoded slot");
                let twice = again.encode().expect("re-encode");
                prop_assert_eq!(twice, bytes);
            }
        }
    }

    #[test]
    fn advanced_slot_encoding_is_a_fixed_point(payload in any_blob()) {
        if let Ok(slot) = AdvancedSlot::decode(&payload) {
            if let Ok(packet) = slot.encode() {
                let again_payload = &packet.as_slice()[5..];
                let again = AdvancedSlot::decode(again_payload).expect("self-encoded slot");
                let twice = again.encode().expect("re-encode");
                prop_assert_eq!(twice.as_slice(), packet.as_slice());
            }
        }
    }

    #[test]
    fn trigger_decoders_are_bounded(payload in any_blob()) {
        if let Ok(config) = TriggerConfig::decode(&payload) {
            prop_assert!(payload.len() >= 6);
            prop_assert_eq!(config.unit_raw, payload[2]);
            prop_assert_eq!(config.min_travel_raw, payload[5]);
        }
        if let Ok(key) = TriggerKey::decode(7, &payload) {
            prop_assert!(payload.len() >= 10);
            prop_assert_eq!(key.mode, payload[1]);
        }
    }

    #[test]
    fn socd_page_is_a_byte_fixed_point(page in 0u16..=2, payload in any_blob()) {
        if let Ok(slots) = socd::decode_page(page, &payload) {
            prop_assert!(payload.len() >= 40);
            let packet = socd::write_page(page, &slots);
            let encoded = &packet.as_slice()[5..45];
            let again = socd::decode_page(page, encoded).expect("self-encoded page");
            let twice = socd::write_page(page, &again);
            prop_assert_eq!(twice.as_slice(), packet.as_slice());
        }
    }

    #[test]
    fn socd_power_is_total(payload in any_blob()) {
        if let Ok(enabled) = socd::decode_power(&payload) {
            prop_assert!(!payload.is_empty());
            prop_assert_eq!(enabled, payload[0] == 1);
        }
    }

    #[test]
    fn shaft_list_is_bounded(payload in any_blob()) {
        if let Ok(ids) = shaft::decode_list(&payload) {
            prop_assert!(payload.len() >= 2);
            let count = usize::from(u16::from_be_bytes([payload[0], payload[1]]));
            prop_assert!(ids.len() <= count);
            prop_assert!(ids.len() <= payload.len() - 2);
            prop_assert!(ids.iter().all(|id| *id > 0));
        }
    }

    #[test]
    fn shaft_page_is_bounded(page in any::<u16>(), payload in any_blob()) {
        let mut out = [0u8; TABLE_LEN];
        let written = shaft::decode_page(page, &payload, &mut out);
        let expected = payload
            .len()
            .min(TABLE_LEN.saturating_sub(page as usize * shaft::PAGE_BYTES));
        prop_assert_eq!(written, expected);
        prop_assert!(written <= payload.len());
        prop_assert!(written <= TABLE_LEN);
    }

    #[test]
    fn fn_lock_is_sorted_and_bounded(packet in any_blob()) {
        if let Ok(bitmap) = FnLockBitmap::decode(&packet) {
            prop_assert!(packet.len() >= 27);
            prop_assert_eq!(packet[4], 22);
            prop_assert!(bitmap.locked.windows(2).all(|w| w[0] < w[1]));
            prop_assert!(bitmap.locked.iter().all(|i| *i < 6 * 22));
        }
    }

    #[test]
    fn profile_decode_is_bounded(packet in any_blob()) {
        if let Ok(parsed) = profile::decode(&packet) {
            prop_assert!(packet.len() >= 7);
            prop_assert_eq!(packet[0], 0x21);
            prop_assert_eq!(parsed.index, packet[6]);
        }
    }

    #[test]
    fn report_rate_round_trips(divider in any::<u8>()) {
        if let Some(rate) = ReportRate::from_divider(divider) {
            let payload = [0x09, rate.divider()];
            prop_assert_eq!(report_rate::decode(&payload).expect("self-encoded rate"), rate);
        } else {
            prop_assert!(report_rate::decode(&[0x09, divider]).is_err());
        }
    }

    #[test]
    fn effect_is_a_byte_fixed_point(payload in any_blob(), side in prop_oneof![Just(Side::Main), Just(Side::Side)]) {
        if let Ok(effect) = Effect::decode(&payload) {
            prop_assert!(payload.len() >= 12);
            let packet = effect.write_packet(side);
            let encoded = &packet.as_slice()[5..];
            let again = Effect::decode(encoded).expect("self-encoded effect");
            let twice = again.write_packet(side);
            prop_assert_eq!(twice.as_slice(), packet.as_slice());
        }
    }

    #[test]
    fn lighting_list_is_consistent(payload in any_blob(), side in prop_oneof![Just(Side::Main), Just(Side::Side)]) {
        if let Ok(list) = LightingList::decode(side, &payload) {
            prop_assert!(payload.len() >= 4);
            prop_assert_eq!(list.modes.len(), payload.len() - 4);
            prop_assert_eq!(list.max_speed, payload[payload.len() - 2]);
            prop_assert_eq!(list.max_brightness, payload[payload.len() - 1]);
            prop_assert!(list.modes.len() <= payload.len());
        }
    }

    #[test]
    fn custom_number_is_bounded(packet in any_blob()) {
        if let Ok(index) = decode_custom_number(&packet) {
            prop_assert!(packet.len() >= 2);
            prop_assert_eq!(packet[0], 0x09);
            prop_assert!(matches!(index, CustomIndex::First | CustomIndex::Second));
        }
    }

    #[test]
    fn custom_assembler_is_total(packet in any_blob()) {
        let mut assembler = CustomAssembler::new(CustomIndex::First);
        if assembler.push(&packet) {
            prop_assert!(packet.len() >= 5);
            prop_assert!(u16::from_be_bytes([packet[2], packet[3]]) < 8);
        }
        let _ = assembler.pages_seen();
    }

    #[test]
    fn adc_notification_is_bounded(packet in any_blob()) {
        if let Some(block) = AdcBlock::from_notification(&packet) {
            prop_assert!(packet.len() >= 49);
            prop_assert_eq!(packet[0], 0x23);
            prop_assert_eq!(block.row, packet[3]);
            for i in 0..22 {
                prop_assert_eq!(block.values[i], u16::from_be_bytes([packet[5 + i * 2], packet[6 + i * 2]]));
                prop_assert_eq!(block.channel(i), Some(block.values[i]));
            }
        }
    }
}

/// Deterministic adversarial cases derived from the real format.
#[test]
fn adversarial_frames_are_rejected_or_safe() {
    // Declared length larger than the buffer: must be an error.
    let mut packet = vec![0u8; 10];
    packet[4] = 58;
    assert!(Response::parse(&packet).is_err());
    let mut exact = vec![0u8; 63];
    exact[4] = 58;
    assert!(Response::parse(&exact).is_ok());

    // Truncated payloads: each decoder needs its own minimum.
    for len in [0usize, 1, 2, 4, 5, 6, 9, 10, 11, 12, 13, 26, 39, 40, 48, 49] {
        let short = vec![0u8; len];
        assert!(Response::parse(&short).is_err() || len >= 5);
        let _ = TriggerConfig::decode(&short);
        let _ = TriggerKey::decode(0, &short);
        let _ = AdvancedSlot::decode(&short);
        let _ = MacroSlot::decode(&short);
        let _ = FnLockBitmap::decode(&short);
        let _ = profile::decode(&short);
        let _ = Effect::decode(&short);
        let _ = decode_custom_number(&short);
        let _ = socd::decode_page(0, &short);
        let _ = shaft::decode_list(&short);
        let _ = AdcBlock::from_notification(&short);
    }

    // All zeros and all 0xFF frames.
    for fill in [0u8, 0xFF] {
        let frame = [fill; 63];
        let _ = Response::parse(&frame);
        let _ = MacroSlot::decode(&frame);
        let _ = AdvancedSlot::decode(&frame);
        let _ = FnLockBitmap::decode(&frame);
        let _ = profile::decode(&frame);
        let _ = socd::decode_page(0, &frame);
        let _ = shaft::decode_list(&frame);
        let _ = AdcBlock::from_notification(&frame);
    }

    // Page index out of range: `shaft::decode_page` must write nothing rather
    // than index past the 132-byte table.
    let mut out = [0u8; TABLE_LEN];
    assert_eq!(shaft::decode_page(65535, &[1; 58], &mut out), 0);
    assert_eq!(out, [0u8; TABLE_LEN]);

    // `socd::decode_page` only has two pages (ceil(20/10)); the vendor computes
    // `i = page * 10 + slot` and discards `i >= 20`, so page 300 is refused
    // instead of truncating 3000 + slot to u8 and duplicating indices.
    let payload = [1u8; 40];
    assert!(matches!(
        socd::decode_page(300, &payload),
        Err(ruilianwei_codec::Error::PageOutOfRange { got: 300, max: 1 })
    ));

    // A macro slot whose length byte is not a multiple of 4, or is 255, must
    // be refused (the vendor's `VL` contract).
    let mut slot = [0u8; 256];
    slot[3] = 255;
    assert!(MacroSlot::decode(&slot).is_none());
    slot[3] = 6;
    assert!(MacroSlot::decode(&slot).is_none());
    slot[3] = 8;
    assert!(MacroSlot::decode(&slot).is_some());
}
