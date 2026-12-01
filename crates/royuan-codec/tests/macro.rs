//! Macro blob and macro page fixtures.
//!
//! Blob rules are the protocol document's ("Macros") and the vendor's
//! `convertActionsToRawData` in `bundle.pretty.js`; the page header is
//! `buildMacroCommand` there and `_setMacro` in `a44a7b2b.js`:
//! `[op, slot, page, len, last, 0, 0, ck]` + 56 bytes.

use royuan_codec::macro_blob::{
    macro_pages, pages_for_macro, Macro, MacroPage, MACRO_BYTES, MACRO_PAGE_PAYLOAD, MACRO_PAGES,
};
use royuan_codec::opcodes::Family;
use royuan_codec::{Error, MacroStep};

fn tap(code: u8, down_ms: u16, up_ms: u16) -> Vec<MacroStep> {
    vec![
        MacroStep::Key {
            code,
            down: true,
            delay_ms: down_ms,
        },
        MacroStep::Key {
            code,
            down: false,
            delay_ms: up_ms,
        },
    ]
}

#[test]
fn short_delays_are_packed_into_the_event_byte() {
    // repeat 1, A pressed for 10 ms, released for 10 ms
    let mac = Macro::new(1, tap(0x04, 10, 10));
    assert_eq!(mac.encode(), vec![0x01, 0x00, 0x04, 0x8A, 0x04, 0x0A, 0x00, 0x00]);
}

#[test]
fn a_delay_above_127_uses_the_four_byte_form() {
    // repeat 2, A held 200 ms
    let mac = Macro::new(
        2,
        vec![MacroStep::Key {
            code: 0x04,
            down: true,
            delay_ms: 200,
        }],
    );
    assert_eq!(mac.encode(), vec![0x02, 0x00, 0x04, 0x80, 0xC8, 0x00, 0x00, 0x00]);
}

#[test]
fn a_zero_delay_also_uses_the_four_byte_form() {
    let mac = Macro::new(
        1,
        vec![MacroStep::Key {
            code: 0x29,
            down: true,
            delay_ms: 0,
        }],
    );
    assert_eq!(mac.encode(), vec![0x01, 0x00, 0x29, 0x80, 0x00, 0x00, 0x00, 0x00]);
}

#[test]
fn mouse_moves_carry_signed_deltas() {
    let mac = Macro::new(
        1,
        vec![MacroStep::Move {
            x: -3,
            y: 7,
            delay_ms: 5,
        }],
    );
    assert_eq!(mac.encode(), vec![0x01, 0x00, 0xF9, 0x05, 0xFD, 0x07, 0x00, 0x00]);
}

#[test]
fn mouse_buttons_are_ordinary_key_steps() {
    for code in [0xF0u8, 0xF4] {
        assert!(MacroStep::is_mouse_button(code));
    }
    assert!(!MacroStep::is_mouse_button(0x04));

    let mac = Macro::new(
        1,
        vec![MacroStep::Key {
            code: 0xF0,
            down: true,
            delay_ms: 3,
        }],
    );
    assert_eq!(mac.encode()[2..4], [0xF0, 0x83]);
}

#[test]
fn blobs_roundtrip_through_decode() {
    let mac = Macro::new(
        3,
        vec![
            MacroStep::Key {
                code: 0x04,
                down: true,
                delay_ms: 1,
            },
            MacroStep::Key {
                code: 0x04,
                down: false,
                delay_ms: 300,
            },
            MacroStep::Move {
                x: 120,
                y: -120,
                delay_ms: 40,
            },
            MacroStep::Key {
                code: 0xF1,
                down: true,
                delay_ms: 127,
            },
        ],
    );
    let blob = mac.encode();
    assert_eq!(Macro::decode(&blob).unwrap(), mac);
    let padded = mac.encode_padded().unwrap();
    assert_eq!(Macro::decode(&padded).unwrap(), mac);
}

#[test]
fn the_padded_slot_is_256_bytes_and_ends_in_zeros() {
    let mac = Macro::new(1, tap(0x04, 10, 10));
    let padded = mac.encode_padded().unwrap();
    assert_eq!(padded.len(), MACRO_BYTES);
    assert_eq!(&padded[..6], &[0x01, 0x00, 0x04, 0x8A, 0x04, 0x0A]);
    assert!(padded[6..].iter().all(|b| *b == 0));
}

#[test]
fn an_oversized_blob_is_refused() {
    let steps = (0..100)
        .map(|i| MacroStep::Key {
            code: 0x04 + (i % 20) as u8,
            down: i % 2 == 0,
            delay_ms: 0,
        })
        .collect();
    let mac = Macro::new(1, steps);
    assert!(matches!(mac.encode_padded(), Err(Error::MacroLength(_))));
}

#[test]
fn a_truncated_blob_is_refused() {
    assert!(Macro::decode(&[0x01]).is_err());
    // event byte says "delay follows", but the blob ends
    assert!(matches!(
        Macro::decode(&[0x01, 0x00, 0x04, 0x80]),
        Err(Error::MacroTruncated(_))
    ));
}

#[test]
fn yc500_macro_page_matches_the_vendor_header() {
    let payload = [0x11u8; MACRO_PAGE_PAYLOAD];
    let page = MacroPage {
        family: Family::Yc500,
        slot: 3,
        page: 0,
        last: false,
        payload: payload.to_vec(),
    };
    let report = page.encode().unwrap();
    assert_eq!(&report[..8], &[0x16, 0x03, 0x00, 0x38, 0x00, 0x00, 0x00, 0xAE]);
    assert_eq!(&report[8..64], &payload);
}

#[test]
fn gen2_macro_page_uses_opcode_0x0b() {
    let payload = [0x22u8; MACRO_PAGE_PAYLOAD];
    let page = MacroPage {
        family: Family::Gen2,
        slot: 0,
        page: 1,
        last: false,
        payload: payload.to_vec(),
    };
    let report = page.encode().unwrap();
    assert_eq!(&report[..8], &[0x0B, 0x00, 0x01, 0x38, 0x00, 0x00, 0x00, 0xBB]);
    assert_eq!(MacroPage::decode(Family::Gen2, &report).unwrap(), page);
}

#[test]
fn a_full_slot_is_five_pages_with_a_short_last_page() {
    let blob = [0x33u8; MACRO_BYTES];
    for family in [Family::Yc500, Family::Gen2] {
        let pages = macro_pages(family, 7, &blob).unwrap();
        assert_eq!(pages.len(), MACRO_PAGES as usize);
        let decoded: Vec<MacroPage> = pages
            .iter()
            .map(|report| MacroPage::decode(family, report).unwrap())
            .collect();
        assert_eq!(decoded[4].payload.len(), 32);
        assert!(decoded[4].last);
        assert!(decoded[..4].iter().all(|p| !p.last));
        let rebuilt: Vec<u8> = decoded.iter().flat_map(|p| p.payload.clone()).collect();
        assert_eq!(rebuilt, blob);
    }
}

#[test]
fn only_the_pages_that_carry_data_are_sent() {
    let mac = Macro::new(1, tap(0x04, 10, 10));
    let pages = pages_for_macro(Family::Yc500, 9, &mac).unwrap();
    assert_eq!(pages.len(), 1);
    let page = MacroPage::decode(Family::Yc500, &pages[0]).unwrap();
    assert_eq!(page.slot, 9);
    assert_eq!(page.payload.len(), 56);
    assert!(page.last);
    assert_eq!(&page.payload[..8], &mac.encode()[..]);
    assert_eq!(royuan_codec::Macro::decode(&page.payload).unwrap(), mac);
}

#[test]
fn a_page_with_an_unknown_macro_slot_is_refused() {
    let page = MacroPage {
        family: Family::Yc500,
        slot: 50,
        page: 0,
        last: true,
        payload: vec![0; 8],
    };
    assert!(matches!(page.encode(), Err(Error::Slot(50))));
}
