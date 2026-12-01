//! Fixtures for the keymap page model.
//!
//! Every expected byte string below is taken either from the published protocol
//! document (`docs/PROTOCOL.md`, section "Keymap") or from the vendor's own page
//! builder in `app_v4/resources/app/dist/js/a44a7b2b.js` (`_setKeyConfig`) and
//! `1ce4de03.js` (`_setKeyConfig`), which build
//! `[op, profile, 0xF8, 1, page] + 56` and
//! `[op, profile, 0xFF, page, len, last, os] + 56` respectively.

use royuan_codec::keymap::{
    decode_layer, encode_layer, encode_single_slot_gen2, encode_single_slot_yc500,
    decode_single_slot_gen2, KeymapPage, LayerKind, BULK_PAYLOAD, GEN2_BULK_PAGES, SLOTS_PER_LAYER,
    YC500_BULK_PAGES,
};
use royuan_codec::opcodes::{Family, Os};
use royuan_codec::{Error, KeySlot, Layer};

/// The first four slots of a plausible layer, padded to one 56-byte page.
fn payload_56() -> Vec<u8> {
    let mut bytes = Vec::new();
    for slot in [
        KeySlot::Hid { usage: 0x04 },
        KeySlot::Combo {
            first: 0xE0,
            second: 0x04,
        },
        KeySlot::None,
        KeySlot::Consumer { usage: 0x00E9 },
    ] {
        bytes.extend_from_slice(&slot.encode());
    }
    assert_eq!(bytes.len(), 16);
    bytes.resize(BULK_PAYLOAD, 0);
    bytes
}

fn layer_with(overrides: &[(usize, KeySlot)]) -> Layer {
    let mut layer = Layer::empty();
    for (index, slot) in overrides {
        layer.set_slot(*index, *slot).unwrap();
    }
    layer
}

#[test]
fn yc500_bulk_page_matches_vendor_shape() {
    let page = KeymapPage::yc500(LayerKind::Base, 2, 0, &payload_56());
    let report = page.encode().unwrap();
    assert_eq!(
        &report[..8],
        &[0x09, 0x02, 0xF8, 0x01, 0x00, 0x00, 0x00, 0xFB]
    );
    assert_eq!(&report[8..64], &payload_56()[..]);
}

#[test]
fn yc500_last_page_is_page_eight_and_commits() {
    let page = KeymapPage::yc500(LayerKind::Base, 2, YC500_BULK_PAGES - 1, &payload_56());
    assert!(page.last);
    let report = page.encode().unwrap();
    assert_eq!(
        &report[..8],
        &[0x09, 0x02, 0xF8, 0x01, 0x08, 0x00, 0x00, 0xF3]
    );
}

#[test]
fn yc500_fn_layer_uses_opcode_0x10_with_the_same_header() {
    let page = KeymapPage::yc500(LayerKind::Fn, 2, 3, &payload_56());
    let report = page.encode().unwrap();
    assert_eq!(
        &report[..8],
        &[0x10, 0x02, 0xF8, 0x01, 0x03, 0x00, 0x00, 0xF1]
    );
}

#[test]
fn yc500_refuses_a_commit_flag_that_disagrees_with_the_page_index() {
    let mut page = KeymapPage::yc500(LayerKind::Base, 0, 4, &payload_56());
    page.last = true;
    assert!(page.encode().is_err());
    assert!(matches!(page.encode(), Err(Error::Range { .. })));
}

#[test]
fn gen2_bulk_page_matches_vendor_shape() {
    let page = KeymapPage::gen2(2, 3, Os::Win, false, &payload_56());
    let report = page.encode().unwrap();
    assert_eq!(
        &report[..8],
        &[0x0A, 0x02, 0xFF, 0x03, 0x38, 0x00, 0x00, 0xB9]
    );
    assert_eq!(&report[8..64], &payload_56()[..]);
}

#[test]
fn gen2_last_page_carries_len_last_and_os() {
    let tail = [0x11u8; 8];
    let page = KeymapPage::gen2(2, 9, Os::Mac, true, &tail);
    let report = page.encode().unwrap();
    assert_eq!(
        &report[..8],
        &[0x0A, 0x02, 0xFF, 0x09, 0x08, 0x01, 0x01, 0xE1]
    );
    assert_eq!(&report[8..16], &tail);
    // everything after the payload stays zero
    assert!(report[16..].iter().all(|b| *b == 0));
}

#[test]
fn page_roundtrip_preserves_every_field() {
    for (family, layer, profile, page_no, os, last) in [
        (Family::Yc500, LayerKind::Base, 1, 0, Os::Win, false),
        (Family::Yc500, LayerKind::Fn, 5, 8, Os::Win, true),
        (Family::Gen2, LayerKind::Base, 3, 4, Os::Android, false),
        (Family::Gen2, LayerKind::Fn, 0, 9, Os::Ios, true),
    ] {
        let mut page = KeymapPage::gen2(profile, page_no, os, last, &payload_56());
        page.family = family;
        page.layer = layer;
        if family == Family::Yc500 {
            page.os = Os::Win;
            page.last = page_no == YC500_BULK_PAGES - 1;
        }
        let report = page.encode().unwrap();
        let back = KeymapPage::decode(family, &report).unwrap();
        assert_eq!(back, page, "{family:?} page {page_no}");
    }
}

#[test]
fn yc500_layer_is_nine_pages_and_drops_slots_126_and_127() {
    let layer = layer_with(&[
        (0, KeySlot::Hid { usage: 0x04 }),
        (125, KeySlot::Hid { usage: 0x05 }),
        (126, KeySlot::Hid { usage: 0x06 }),
        (127, KeySlot::Hid { usage: 0x07 }),
    ]);
    let bytes = layer.to_bytes();
    assert_eq!(bytes.len(), 512);

    let pages = encode_layer(Family::Yc500, LayerKind::Base, 0, Os::Win, &bytes).unwrap();
    assert_eq!(pages.len(), YC500_BULK_PAGES as usize);

    let decoded: Vec<KeymapPage> = pages
        .iter()
        .map(|report| KeymapPage::decode(Family::Yc500, report).unwrap())
        .collect();
    assert!(decoded[8].last);
    let rebuilt = decode_layer(Family::Yc500, LayerKind::Base, &decoded).unwrap();
    assert_eq!(rebuilt.len(), 504);
    assert_eq!(rebuilt, bytes[..504]);
    assert_ne!(&rebuilt[504..], &bytes[504..]);
}

#[test]
fn gen2_layer_is_ten_pages_and_covers_all_512_bytes() {
    let layer = layer_with(&[
        (0, KeySlot::Hid { usage: 0x04 }),
        (126, KeySlot::Macro {
            mode: royuan_codec::MacroMode::Toggle,
            index: 7,
        }),
        (127, KeySlot::Special(royuan_codec::Special::Fn)),
    ]);
    let bytes = layer.to_bytes();
    let pages = encode_layer(Family::Gen2, LayerKind::Base, 4, Os::Win, &bytes).unwrap();
    assert_eq!(pages.len(), GEN2_BULK_PAGES as usize);

    let decoded: Vec<KeymapPage> = pages
        .iter()
        .map(|report| KeymapPage::decode(Family::Gen2, report).unwrap())
        .collect();
    assert_eq!(decoded[9].payload.len(), 8);
    assert!(decoded[9].last);
    assert!(decoded[..9].iter().all(|p| !p.last));
    assert_eq!(decoded[0].os, Os::Win);

    let rebuilt = decode_layer(Family::Gen2, LayerKind::Base, &decoded).unwrap();
    assert_eq!(rebuilt, bytes);
}

#[test]
fn single_slot_write_yc500_matches_the_documented_frame() {
    let value = KeySlot::Combo {
        first: 0xE0,
        second: 0x04,
    };
    let report = encode_single_slot_yc500(LayerKind::Base, 1, 10, value).unwrap();
    assert_eq!(
        &report[..8],
        &[0x13, 0x01, 0x0A, 0x00, 0x00, 0x00, 0x00, 0xE1]
    );
    assert_eq!(&report[8..12], &[0x00, 0xE0, 0x00, 0x04]);

    let fn_report = encode_single_slot_yc500(LayerKind::Fn, 1, 10, value).unwrap();
    assert_eq!(fn_report[0], 0x15);
}

#[test]
fn single_slot_write_gen2_carries_apply_and_os() {
    let value = KeySlot::Combo {
        first: 0xE0,
        second: 0x04,
    };
    let report = encode_single_slot_gen2(1, 10, Os::Win, true, value).unwrap();
    assert_eq!(
        &report[..8],
        &[0x0A, 0x01, 0x0A, 0x00, 0x00, 0x01, 0x00, 0xE9]
    );
    assert_eq!(&report[8..12], &[0x00, 0xE0, 0x00, 0x04]);

    let (profile, slot, os, apply, decoded) = decode_single_slot_gen2(&report).unwrap();
    assert_eq!((profile, slot, os, apply), (1, 10, Os::Win, true));
    assert_eq!(decoded, value);
}

#[test]
fn gen2_bulk_and_single_slot_share_an_opcode_and_are_told_apart_by_the_sentinel() {
    let bulk = KeymapPage::gen2(1, 0, Os::Win, false, &payload_56())
        .encode()
        .unwrap();
    assert_eq!(bulk[2], 0xFF);
    assert!(decode_single_slot_gen2(&bulk).is_err());

    let single = encode_single_slot_gen2(1, 10, Os::Win, true, KeySlot::None).unwrap();
    assert_ne!(single[2], 0xFF);
    assert!(KeymapPage::decode(Family::Gen2, &single).is_err());
}

#[test]
fn the_vendor_gen2_fn_page_puts_fnsys_in_byte_one() {
    use royuan_codec::keymap::encode_gen2_fn_page_vendor;

    // `_setFnKeyConfig` (`base_1ce4de03.pretty.js:1360-1378`):
    // `s[1] = _解码fnSys(i)` (win = 0), `s[2] = profile`, `s[3] = 0xFF`.
    // Bytes 1 and 2 are the pair this fixture guards: the Fn header is not the
    // base header with another opcode, and byte 7 cannot tell them apart because
    // the checksum is a plain sum (`0x10+0x02+0x00+0xFF+0x03+0x38+0x00` equals
    // `0x10+0x00+0x02+0xFF+0x03+0x38+0x00`).
    let report = encode_gen2_fn_page_vendor(2, 3, false, &payload_56()).unwrap();
    assert_eq!(
        &report[..8],
        &[0x10, 0x00, 0x02, 0xFF, 0x03, 0x38, 0x00, 0xB3]
    );
    assert_eq!(report[1], 0x00, "byte 1 is fnSys, not the profile");
    assert_eq!(report[2], 0x02, "byte 2 is the profile");
    assert_eq!(&report[8..64], &payload_56()[..]);
}

#[test]
fn slot_table_has_128_entries() {
    assert_eq!(SLOTS_PER_LAYER, 128);
}
