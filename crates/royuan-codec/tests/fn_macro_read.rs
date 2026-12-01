//! Byte-exact fixtures for the two paged readers this crate used to lack:
//! `GET_FN` (`0x90`) and `GET_MACRO` (`0x8B`).
//!
//! Shapes are the vendor's own arrays, cited per test against
//! `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js` (gen2) and
//! `re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js` (yc500); the seal is
//! `0xFF - sum(0..=6)` at byte 7, as `sendMsg(t, Bit7)` applies it.

use royuan_codec::fn_layer::{
    encode_fn_page, fn_read_frames, join_fn_pages, FnLayer, FnPage, FN_BYTES, FN_PAGES,
};
use royuan_codec::macro_blob::{
    encode_macro_read, join_macro_pages, macro_page_is_terminal, macro_read_frames, Macro,
    MacroStep, MACRO_BYTES, MACRO_READ_PAGES, MACRO_SLOTS,
};
use royuan_codec::{Family, Framing, Os, REPORT_LEN};

fn head(frame: [u8; REPORT_LEN], expected: &[u8]) {
    assert_eq!(&frame[..expected.len()], expected, "expected prefix");
    assert!(
        frame[expected.len()..].iter().all(|b| *b == 0),
        "bytes {}..63 stay zero",
        expected.len()
    );
}

#[test]
fn gen2_fn_page_carries_the_os_byte_profile_and_ff_sentinel() {
    // base_1ce4de03.pretty.js:1338: `i[1] = fnSys, i[2] = profile, i[3] = 255,
    // i[4] = page`.
    head(
        encode_fn_page(Family::Gen2, 0, Os::Win, 0, Framing::Classic).unwrap(),
        &[0x90, 0x00, 0x00, 0xFF, 0x00, 0, 0, 0x70],
    );
    head(
        encode_fn_page(Family::Gen2, 0, Os::Win, 1, Framing::Classic).unwrap(),
        &[0x90, 0x00, 0x00, 0xFF, 0x01, 0, 0, 0x6F],
    );
    // mac → 1 (1322-1335).
    head(
        encode_fn_page(Family::Gen2, 0, Os::Mac, 0, Framing::Classic).unwrap(),
        &[0x90, 0x01, 0x00, 0xFF, 0x00, 0, 0, 0x6F],
    );
}

#[test]
fn the_vendor_os_byte_swaps_ios_and_android() {
    // `_解码fnSys`: mac 1, ios 2, android 3 (base_1ce4de03.pretty.js:1322-1335).
    assert_eq!(Os::Win.vendor_byte(), 0);
    assert_eq!(Os::Mac.vendor_byte(), 1);
    assert_eq!(Os::Ios.vendor_byte(), 2);
    assert_eq!(Os::Android.vendor_byte(), 3);
    assert_eq!(Os::from_vendor_byte(3), Some(Os::Android));
    // ...while the sibling code enum keeps Android = 2, Ios = 3.
    assert_eq!(Os::Android.code(), 2);
    assert_eq!(Os::Ios.code(), 3);
}

#[test]
fn yc500_fn_page_has_no_os_byte() {
    // ycbase_f756a515.pretty.js:305-308: `s[1] = t, s[2] = n`.
    head(
        encode_fn_page(Family::Yc500, 0, Os::Mac, 0, Framing::Classic).unwrap(),
        &[0x90, 0x00, 0x00, 0, 0, 0, 0, 0x6F],
    );
    head(
        encode_fn_page(Family::Yc500, 0, Os::Mac, 1, Framing::Classic).unwrap(),
        &[0x90, 0x00, 0x01, 0, 0, 0, 0, 0x6E],
    );
}

#[test]
fn a_fn_read_is_eight_pages_and_refuses_the_ninth() {
    let frames = fn_read_frames(Family::Gen2, 0, Os::Win).unwrap();
    assert_eq!(frames.len(), FN_PAGES as usize);
    for (page, frame) in frames.iter().enumerate() {
        assert_eq!(frame[4], page as u8, "gen2 page index in byte 4");
    }
    assert!(encode_fn_page(Family::Gen2, 0, Os::Win, 8, Framing::Classic).is_err());
}

#[test]
fn eight_fn_pages_join_into_five_hundred_and_twelve_bytes() {
    let replies: Vec<[u8; REPORT_LEN]> = (0..8u8)
        .map(|page| {
            let mut reply = [0u8; REPORT_LEN];
            reply[0] = page;
            reply[1] = 0xA0 + page;
            reply
        })
        .collect();
    let refs: Vec<&[u8]> = replies.iter().map(|r| &r[..]).collect();
    let layer = FnLayer::decode(Family::Gen2, 0, Os::Win, &refs).unwrap();
    assert_eq!(layer.image.len(), FN_BYTES);
    assert_eq!(layer.image[0], 0);
    assert_eq!(layer.image[7 * REPORT_LEN], 7);
    assert_eq!(layer.echoed_pages, 0);
    assert!(layer.answered());
}

#[test]
fn a_fn_page_that_echoes_is_flagged_and_counted() {
    let query = encode_fn_page(Family::Gen2, 0, Os::Win, 3, Framing::Classic).unwrap();
    let page = FnPage::decode(Family::Gen2, 3, &query).unwrap();
    assert!(page.echoed);

    let replies = vec![query; 8];
    let refs: Vec<&[u8]> = replies.iter().map(|r| &r[..]).collect();
    let layer = FnLayer::decode(Family::Gen2, 0, Os::Win, &refs).unwrap();
    assert_eq!(layer.echoed_pages, 8);
    assert!(!layer.answered(), "eight echoes are 'no Fn layer', not data");

    let seven: Vec<FnPage> = (0..7u8).map(|p| FnPage::decode(Family::Gen2, p, &[0u8; 64]).unwrap()).collect();
    assert!(join_fn_pages(&seven).is_err());
}

#[test]
fn macro_read_is_slot_then_page_and_four_pages() {
    // base_1ce4de03.pretty.js:566-567: `i[1] = slot, i[2] = page`.
    head(
        encode_macro_read(Family::Gen2, 2, 0, Framing::Classic).unwrap(),
        &[0x8B, 0x02, 0x00, 0, 0, 0, 0, 0x72],
    );
    head(
        encode_macro_read(Family::Gen2, 2, 1, Framing::Classic).unwrap(),
        &[0x8B, 0x02, 0x01, 0, 0, 0, 0, 0x71],
    );
    // Same request in yc500: only the *write* opcode differs.
    head(
        encode_macro_read(Family::Yc500, 2, 0, Framing::Classic).unwrap(),
        &[0x8B, 0x02, 0x00, 0, 0, 0, 0, 0x72],
    );

    let frames = macro_read_frames(Family::Gen2, 2).unwrap();
    assert_eq!(frames.len(), MACRO_READ_PAGES as usize);
    assert_eq!(frames[3][2], 3);
    assert!(encode_macro_read(Family::Gen2, MACRO_SLOTS, 0, Framing::Classic).is_err());
    assert!(encode_macro_read(Family::Gen2, 0, MACRO_READ_PAGES, Framing::Classic).is_err());
}

#[test]
fn the_terminal_page_is_four_zero_bytes() {
    // `nt` (base_1ce4de03.pretty.js:1579-1584).
    let mut page = [1u8; REPORT_LEN];
    assert!(!macro_page_is_terminal(&page));
    page[10..14].copy_from_slice(&[0, 0, 0, 0]);
    assert!(macro_page_is_terminal(&page));
}

#[test]
fn four_macro_pages_join_into_the_256_byte_slot() {
    let macro_blob = Macro::new(
        3,
        vec![
            MacroStep::Key {
                code: 0x04,
                down: true,
                delay_ms: 0,
            },
            MacroStep::Key {
                code: 0x04,
                down: false,
                delay_ms: 10,
            },
        ],
    );
    let padded = macro_blob.encode_padded().unwrap();
    assert_eq!(padded.len(), MACRO_BYTES);

    let pages: Vec<&[u8]> = padded.chunks(REPORT_LEN).collect();
    assert_eq!(pages.len(), 4);
    let read = join_macro_pages(7, &pages).unwrap();
    assert_eq!(read.slot, 7);
    assert_eq!(read.bytes.len(), MACRO_BYTES);
    assert!(read.answered());
    assert_eq!(read.macro_blob().unwrap(), macro_blob);
}

#[test]
fn an_echoed_macro_page_is_not_joined_into_the_blob() {
    let query = encode_macro_read(Family::Gen2, 0, 0, Framing::Classic).unwrap();
    let read = join_macro_pages(0, &[&query[..], &[0u8; REPORT_LEN][..]]).unwrap();
    assert_eq!(read.echoed_pages, 1);
    assert_eq!(read.bytes.len(), REPORT_LEN, "only the answered page joined");
    // Repeat count of the answered page is zero, so the blob has no steps.
    assert!(read.macro_blob().unwrap().steps.is_empty());
}
