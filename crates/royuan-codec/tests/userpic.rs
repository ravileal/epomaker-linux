//! Byte-exact fixtures for `SET_USERPIC` / `GET_USERPIC` (`0x0C` / `0x8C`).
//!
//! Every expected array is the vendor's own pre-seal array handed to
//! `sendMsg(…, Bit7)`, i.e. `0xFF - sum(0..=6)` at byte 7. Sources:
//! `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:216-225` (gen2 write),
//! `:238-248` (gen2 read), `re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:
//! 177-188` (yc500 write) and `:202-211` (yc500 read). The C++ twin is
//! `OpenRGB …/RoyuanKeyboardController.cpp:445-490` (`SetUserPic`).

use royuan_codec::userpic::{
    encode_userpic_read, image_bytes, image_slots, join_userpic_pages, join_userpic_read,
    userpic_pages, userpic_read_frames, validate_image, yc500_declared_len, UserPic, UserPicPage,
    USERPIC_GEN2_BYTES, USERPIC_LAST_PAGE_BYTES, USERPIC_PAGES, USERPIC_READ_PAGES,
    USERPIC_SLOTS_GEN2, USERPIC_SLOTS_YC500, USERPIC_YC500_BYTES,
};
use royuan_codec::{Error, Family, Rgb, REPORT_LEN};

/// Assert the first `n` bytes and that everything after them is zero.
fn head(frame: [u8; REPORT_LEN], expected: &[u8]) {
    assert_eq!(&frame[..expected.len()], expected, "expected prefix");
    assert!(
        frame[expected.len()..].iter().all(|b| *b == 0),
        "bytes {}..63 stay zero",
        expected.len()
    );
}

#[test]
fn picture_sizes_are_the_vendor_constants() {
    // gen2: `i[4] = s == 6 ? 378 - 56 * 6 : 56` (base_1ce4de03.pretty.js:220).
    assert_eq!(USERPIC_GEN2_BYTES, 378);
    assert_eq!(USERPIC_LAST_PAGE_BYTES, 42);
    assert_eq!(USERPIC_SLOTS_GEN2, 126);
    // yc500: `64 * Math.floor(len / 64)` over a 128-slot matrix
    // (ycbase_f756a515.pretty.js:180-181; PROTOCOL.md:580).
    assert_eq!(USERPIC_YC500_BYTES, 384);
    assert_eq!(USERPIC_SLOTS_YC500, 128);
    assert_eq!(yc500_declared_len(USERPIC_YC500_BYTES), 384);
    // 378 would declare only 320 bytes: the vendor's formula rounds down.
    assert_eq!(yc500_declared_len(USERPIC_GEN2_BYTES), 320);

    assert_eq!(image_bytes(Family::Gen2), 378);
    assert_eq!(image_bytes(Family::Yc500), 384);
    assert_eq!(image_slots(Family::Gen2), 126);
    assert_eq!(image_slots(Family::Yc500), 128);
}

#[test]
fn page_zero_of_gen2_is_slot_sentinel_page_length() {
    // `[0x0C, slot, 0xFF, page, 56, 0]` (base_1ce4de03.pretty.js:218-220).
    let frame = UserPicPage {
        family: Family::Gen2,
        slot: 0,
        page: 0,
        payload: vec![0xAA; 56],
    }
    .encode()
    .unwrap();
    let mut expected = vec![0x0C, 0x00, 0xFF, 0x00, 0x38, 0x00, 0x00, 0xBC];
    expected.extend_from_slice(&[0xAA; 56]);
    head(frame, &expected);

    let decoded = UserPicPage::decode(Family::Gen2, &frame).unwrap();
    assert_eq!(decoded.slot, 0);
    assert_eq!(decoded.page, 0);
    assert!(!decoded.is_last());
    assert_eq!(decoded.payload, vec![0xAA; 56]);

    // A slot other than zero lands in byte 1 and nowhere else.
    let slot_seven = UserPicPage {
        family: Family::Gen2,
        slot: 7,
        page: 0,
        payload: vec![0; 56],
    }
    .encode()
    .unwrap();
    assert_eq!(&slot_seven[..8], &[0x0C, 0x07, 0xFF, 0x00, 0x38, 0x00, 0x00, 0xB5]);
}

#[test]
fn page_six_carries_42_in_the_low_byte_and_1_in_the_high_one() {
    // `i[4] = 378 - 56 * 6 = 42`, `i[5] = 1` — a LE16 of 298 on the final page,
    // the same value OpenRGB writes (`frame_length_hi = {…, 1}`).
    let frame = UserPicPage {
        family: Family::Gen2,
        slot: 0,
        page: 6,
        payload: vec![0xAA; 42],
    }
    .encode()
    .unwrap();
    let mut expected = vec![0x0C, 0x00, 0xFF, 0x06, 0x2A, 0x01, 0x00, 0xC3];
    expected.extend_from_slice(&[0xAA; 42]);
    head(frame, &expected);

    let decoded = UserPicPage::decode(Family::Gen2, &frame).unwrap();
    assert!(decoded.is_last());
    assert_eq!(decoded.payload.len(), 42);
}

#[test]
fn yc500_uses_a_different_header_for_the_same_picture() {
    // `s[1] = 0`, `s[2] = len & 255`, `s[3] = len >> 8`, `s[4] = page`
    // (ycbase_f756a515.pretty.js:179-184). 384 = 0x0180.
    let frame = UserPicPage {
        family: Family::Yc500,
        slot: 0,
        page: 0,
        payload: vec![0xAA; 56],
    }
    .encode()
    .unwrap();
    let mut expected = vec![0x0C, 0x00, 0x80, 0x01, 0x00, 0x00, 0x00, 0x72];
    expected.extend_from_slice(&[0xAA; 56]);
    head(frame, &expected);

    let last = UserPicPage {
        family: Family::Yc500,
        slot: 0,
        page: 6,
        payload: vec![0xAA; 48],
    }
    .encode()
    .unwrap();
    let mut expected = vec![0x0C, 0x00, 0x80, 0x01, 0x06, 0x00, 0x00, 0x6C];
    expected.extend_from_slice(&[0xAA; 48]);
    head(last, &expected);

    // yc500 has no slot byte: claiming one is refused instead of being dropped.
    let carried_slot = UserPicPage {
        family: Family::Yc500,
        slot: 1,
        page: 0,
        payload: vec![0; 56],
    };
    assert!(matches!(carried_slot.encode(), Err(Error::Layout(_))));
}

#[test]
fn a_picture_is_seven_pages_and_joins_back_to_itself() {
    let image: Vec<u8> = (0..USERPIC_GEN2_BYTES).map(|i| (i % 251) as u8).collect();
    let pages = userpic_pages(Family::Gen2, 3, &image).unwrap();
    assert_eq!(pages.len(), USERPIC_PAGES as usize);
    for (page, frame) in pages.iter().enumerate() {
        assert_eq!(frame[0], 0x0C);
        assert_eq!(frame[1], 3);
        assert_eq!(frame[2], 0xFF);
        assert_eq!(frame[3], page as u8);
    }
    assert_eq!(pages[6][4], 0x2A);
    assert_eq!(pages[6][5], 0x01);

    let frames: Vec<&[u8]> = pages.iter().map(|f| &f[..]).collect();
    assert_eq!(join_userpic_pages(Family::Gen2, &frames).unwrap(), image);

    // yc500: same 7 pages, 384 bytes, page 6 holding 48.
    let image500: Vec<u8> = (0..USERPIC_YC500_BYTES).map(|i| (i % 253) as u8).collect();
    let pages500 = userpic_pages(Family::Yc500, 0, &image500).unwrap();
    assert_eq!(pages500.len(), 7);
    let frames: Vec<&[u8]> = pages500.iter().map(|f| &f[..]).collect();
    assert_eq!(join_userpic_pages(Family::Yc500, &frames).unwrap(), image500);
}

#[test]
fn any_other_picture_size_is_a_typed_refusal() {
    // gen2 takes 378 exactly: 392 (7 full pages) and 336 (6) are both refused.
    for wrong in [0usize, 336, 377, 379, 392, 384] {
        let image = vec![0u8; wrong];
        assert!(
            matches!(
                validate_image(Family::Gen2, &image),
                Err(Error::UserPicLength { got, expected: 378, .. }) if got == wrong
            ),
            "gen2 must refuse {wrong} bytes"
        );
        assert!(userpic_pages(Family::Gen2, 0, &image).is_err());
    }
    // yc500 takes 384: the gen2 size is not silently accepted.
    assert!(matches!(
        validate_image(Family::Yc500, &vec![0u8; 378]),
        Err(Error::UserPicLength { expected: 384, .. })
    ));
    assert!(userpic_pages(Family::Yc500, 0, &vec![0u8; 392]).is_err());
}

#[test]
fn colours_round_trip_without_the_ledparam_white_substitution() {
    let mut pic = UserPic::solid(Family::Gen2, Rgb::new(0x11, 0x22, 0x33));
    pic.slots[0] = Rgb::WHITE; // the wire keeps FFFFFF here, unlike 0x07
    pic.slots[125] = Rgb::new(0x01, 0x02, 0x03);
    let image = pic.to_image();
    assert_eq!(image.len(), USERPIC_GEN2_BYTES);
    assert_eq!(&image[..3], &[0xFF, 0xFF, 0xFF]);
    assert_eq!(&image[375..], &[0x01, 0x02, 0x03]);
    assert_eq!(UserPic::from_image(Family::Gen2, &image).unwrap(), pic);
}

#[test]
fn get_requests_are_six_pages_of_slot_sentinel_page() {
    // `for (let s = 0; s < 6; s++) { e[3] = s }` (base_1ce4de03.pretty.js:242-243).
    head(
        encode_userpic_read(Family::Gen2, 2, 3).unwrap(),
        &[0x8C, 0x02, 0xFF, 0x03, 0, 0, 0, 0x6F],
    );
    head(
        encode_userpic_read(Family::Gen2, 0, 0).unwrap(),
        &[0x8C, 0x00, 0xFF, 0x00, 0, 0, 0, 0x74],
    );
    // yc500: page in byte 2 (`e[2] = i`, ycbase_f756a515.pretty.js:207).
    head(
        encode_userpic_read(Family::Yc500, 0, 0).unwrap(),
        &[0x8C, 0x00, 0x00, 0, 0, 0, 0, 0x73],
    );
    head(
        encode_userpic_read(Family::Yc500, 0, 5).unwrap(),
        &[0x8C, 0x00, 0x05, 0, 0, 0, 0, 0x6E],
    );

    let frames = userpic_read_frames(Family::Gen2, 1).unwrap();
    assert_eq!(frames.len(), USERPIC_READ_PAGES as usize);
    assert_eq!(frames[5][3], 5);
    // Page 6 is never requested: the read side stops at six.
    assert!(encode_userpic_read(Family::Gen2, 0, 6).is_err());

    // yc500 has no slot byte on the read either.
    assert!(encode_userpic_read(Family::Yc500, 1, 0).is_err());
}

#[test]
fn a_six_page_read_yields_336_bytes_when_the_board_echoes_the_header() {
    let image: Vec<u8> = (0..USERPIC_GEN2_BYTES).map(|i| (i % 241) as u8).collect();

    // Echoed replies: `[0x8C, slot, 0xFF, page, …]` then 56 colour bytes at 8.
    let mut replies: Vec<[u8; REPORT_LEN]> = Vec::new();
    for page in 0..USERPIC_READ_PAGES {
        let mut reply = [0u8; REPORT_LEN];
        reply[..4].copy_from_slice(&[0x8C, 0, 0xFF, page]);
        let start = page as usize * 56;
        reply[8..].copy_from_slice(&image[start..start + 56]);
        replies.push(reply);
    }
    let refs: Vec<&[u8]> = replies.iter().map(|r| &r[..]).collect();
    let read = join_userpic_read(0, &refs).unwrap();
    assert_eq!(read.pages.len(), 6);
    assert_eq!(read.echoed_pages, 6);
    assert!(!read.answered());
    assert_eq!(read.bytes.len(), 336);
    assert_eq!(read.bytes, image[..336]);
    // 336 is not a whole picture, so asking for one is refused, not padded.
    assert!(matches!(
        read.picture(Family::Gen2),
        Err(Error::UserPicLength { got: 336, .. })
    ));

    // Bare replies: the whole 64 bytes are colour, so six of them are 384.
    let bare: Vec<[u8; REPORT_LEN]> = (0..6)
        .map(|page| {
            let mut reply = [0u8; REPORT_LEN];
            reply[..64].copy_from_slice(&image[page * 56..page * 56 + 64]);
            reply
        })
        .collect();
    let refs: Vec<&[u8]> = bare.iter().map(|r| &r[..]).collect();
    let read = join_userpic_read(0, &refs).unwrap();
    assert_eq!(read.echoed_pages, 0);
    assert!(read.answered());
    assert_eq!(read.bytes.len(), 384);
}
