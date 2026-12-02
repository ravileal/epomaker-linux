//! Editable macro model: byte-exact slot encoding, the text round trip, the
//! 50 × 256 limits, and idempotent block edits.
//!
//! The expected bytes come from the vendor's `convertActionsToRawData`
//! (`re/vendor/bundle.pretty.js:42174-42197`): u16 LE repeat count, then
//! `[usage, press<<7 | delay]`, widened to `[usage, press<<7, delay lo, delay
//! hi]` when the delay is 0 or above 127, then `00 00`.

use royuan_codec::macro_edit::{
    key_name, parse_key, Macro, MacroBlock, MacroError, MacroEvent, TextErrorKind, BLOCK_BYTES,
    EVENT_LONG_BYTES, MAX_EVENTS, MOD_LCTRL, MOD_LSHIFT, PAGES, SLOT_BYTES, WRITE_GAP_MS,
    WRITE_LEAD_MS,
};
use royuan_codec::opcodes::Family;

const A: u8 = 0x04;
const B: u8 = 0x05;
const C: u8 = 0x06;

fn tap(usage: u8) -> Vec<MacroEvent> {
    vec![MacroEvent::press(usage), MacroEvent::release(usage)]
}

#[test]
fn a_two_key_tap_matches_the_vendor_bytes() {
    let mac = Macro::new("tap A", 1);
    let mac = Macro {
        events: tap(A),
        ..mac
    };
    // repeat 1 | press A, delay 0 (wide form) | release A, delay 0 | terminator
    assert_eq!(
        mac.encode().unwrap(),
        vec![0x01, 0x00, 0x04, 0x80, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00]
    );
    assert_eq!(mac.wire_len().unwrap(), 12);
}

#[test]
fn a_delay_lands_in_the_previous_records_flag_byte() {
    // press(A) delay(50) release(A): 50 fits in seven bits.
    let mac = Macro {
        name: "hold A".into(),
        repeat: 1,
        events: vec![MacroEvent::press(A), MacroEvent::delay(50), MacroEvent::release(A)],
    };
    let blob = mac.encode().unwrap();
    assert_eq!(
        blob,
        vec![0x01, 0x00, 0x04, 0x80 | 50, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00]
    );
    // Decoding attaches the delay to the record that carried it.
    let back = Macro::decode(&blob, "hold A").unwrap();
    assert_eq!(
        back.events,
        vec![
            MacroEvent::Key {
                usage: A,
                mods: 0,
                down: true,
                delay_ms: 50,
            },
            MacroEvent::Key {
                usage: A,
                mods: 0,
                down: false,
                delay_ms: 0,
            },
        ]
    );
}

#[test]
fn a_delay_above_127_takes_the_four_byte_form() {
    let mac = Macro {
        name: "slow A".into(),
        repeat: 2,
        events: vec![MacroEvent::press(A), MacroEvent::delay(200)],
    };
    assert_eq!(
        mac.encode().unwrap(),
        vec![0x02, 0x00, 0x04, 0x80, 0xC8, 0x00, 0x00, 0x00]
    );
}

#[test]
fn three_real_looking_macros_decode_byte_for_byte() {
    // 1. Ctrl+C: modifier press, key press, key release, modifier release.
    let combo = Macro {
        name: "copy".into(),
        repeat: 1,
        events: vec![
            MacroEvent::Key {
                usage: C,
                mods: MOD_LCTRL,
                down: true,
                delay_ms: 30,
            },
            MacroEvent::Key {
                usage: C,
                mods: MOD_LCTRL,
                down: false,
                delay_ms: 0,
            },
        ],
    };
    let blob = combo.encode().unwrap();
    assert_eq!(
        blob,
        vec![
            0x01, 0x00, // repeat
            0xE0, 0x80, 0x00, 0x00, // LCTRL down
            0x06, 0x80 | 30, // C down, 30 ms
            0x06, 0x00, 0x00, 0x00, // C up
            0xE0, 0x00, 0x00, 0x00, // LCTRL up
            0x00, 0x00,
        ]
    );
    // The wire cannot carry the mask, so the modifier presses come back as keys.
    let back = Macro::decode(&blob, "copy").unwrap();
    assert_eq!(back.repeat, 1);
    assert_eq!(
        back.events.iter().map(|e| e.usage()).collect::<Vec<_>>(),
        vec![Some(0xE0), Some(C), Some(C), Some(0xE0)]
    );

    // 2. Shift+B typed after a 10 ms pause, looped three times.
    let typed = Macro {
        name: "bang".into(),
        repeat: 3,
        events: vec![
            MacroEvent::press(A),
            MacroEvent::delay(10),
            MacroEvent::Key {
                usage: B,
                mods: MOD_LSHIFT,
                down: true,
                delay_ms: 0,
            },
            MacroEvent::Key {
                usage: B,
                mods: MOD_LSHIFT,
                down: false,
                delay_ms: 0,
            },
        ],
    };
    let blob = typed.encode().unwrap();
    assert_eq!(
        blob,
        vec![
            0x03, 0x00, //
            0x04, 0x80 | 10, //
            0xE1, 0x80, 0x00, 0x00, //
            0x05, 0x80, 0x00, 0x00, //
            0x05, 0x00, 0x00, 0x00, //
            0xE1, 0x00, 0x00, 0x00, //
            0x00, 0x00,
        ]
    );

    // 3. 63 events with no delay: exactly 256 bytes, the slot limit.
    let full = Macro {
        name: "full".into(),
        repeat: 1,
        events: (0..MAX_EVENTS).map(|_| MacroEvent::press(A)).collect(),
    };
    assert_eq!(MAX_EVENTS, 63);
    let slot = full.encode_slot().unwrap();
    assert_eq!(slot.len(), SLOT_BYTES);
    assert_eq!(full.wire_len().unwrap(), SLOT_BYTES);
    assert_eq!(&slot[..2], &[0x01, 0x00]);
    assert_eq!(&slot[254..], &[0x00, 0x00]);
    assert_eq!(Macro::decode(&slot, "full").unwrap().events.len(), 63);
}

#[test]
fn a_macro_one_record_past_the_limit_is_refused_and_says_by_how_much() {
    let too_big = Macro {
        name: "too big".into(),
        repeat: 1,
        events: (0..MAX_EVENTS + 1).map(|_| MacroEvent::press(A)).collect(),
    };
    match too_big.encode() {
        Err(MacroError::TooLarge { needed, limit, over }) => {
            assert_eq!(needed, 2 + 64 * EVENT_LONG_BYTES + 2);
            assert_eq!(limit, SLOT_BYTES);
            assert_eq!(over, over_bytes());
        }
        other => panic!("expected TooLarge, got {other:?}"),
    }
    assert!(too_big.encode_slot().is_err());
}

fn over_bytes() -> usize {
    2 + (MAX_EVENTS + 1) * EVENT_LONG_BYTES + 2 - SLOT_BYTES
}

#[test]
fn text_round_trips_through_the_model() {
    let line = r#"macro(3) name="Copy" repeat=2: press(A) delay(50) press(C, mods=lctrl+shift) delay(300) release(C) release(A)"#;
    // The canonical rendering spells each modifier by its side: `shift` is the
    // left shift, so it comes back as `lshift`.
    let canonical = r#"macro(3) name="Copy" repeat=2: press(A) delay(50) press(C, mods=lctrl+lshift) delay(300) release(C) release(A)"#;
    let (index, mac) = Macro::parse_text(line).unwrap();
    assert_eq!(index, 3);
    assert_eq!(mac.name, "Copy");
    assert_eq!(mac.repeat, 2);
    assert_eq!(mac.events.len(), 6);
    assert_eq!(mac.to_text(3), canonical);

    // And the same line survives a document round trip.
    let doc = "# macros\n\n".to_string() + line + "\n";
    let block = MacroBlock::from_text(&doc).unwrap();
    assert_eq!(block.to_text(), canonical.to_string() + "\n");
}

#[test]
fn text_of_a_decoded_macro_reads_back_the_same() {
    let mac = Macro {
        name: "hold A".into(),
        repeat: 1,
        events: vec![MacroEvent::press(A), MacroEvent::delay(50), MacroEvent::release(A)],
    };
    let slot = mac.encode_slot().unwrap();
    let decoded = Macro::decode(&slot, "hold A").unwrap();
    let text = decoded.to_text(0);
    assert_eq!(text, r#"macro(0) name="hold A": press(A) delay(50) release(A)"#);
    let (index, again) = Macro::parse_text(&text).unwrap();
    assert_eq!(index, 0);
    assert_eq!(again.to_text(0), text);
}

#[test]
fn malformed_text_names_the_token_and_the_column() {
    // Unknown key: the token is the name, the column is where it starts.
    let err = Macro::parse_text("macro(1): press(NotAKey)").unwrap_err();
    assert_eq!(err.kind, TextErrorKind::UnknownKey);
    assert_eq!(err.token, "NotAKey");
    assert_eq!(err.column, "macro(1): press(".len() + 1);
    assert_eq!(err.line, 1);

    // Missing `)`: reported at the key, not at the end of the line.
    let err = Macro::parse_text("macro(1): press(A").unwrap_err();
    assert_eq!(err.kind, TextErrorKind::UnexpectedToken);
    assert_eq!(err.token, "A");
    assert_eq!(err.column, "macro(1): press(".len() + 1);

    // A word where an event should be.
    let err = Macro::parse_text("macro(1): press(A) frip(B)").unwrap_err();
    assert_eq!(err.kind, TextErrorKind::UnexpectedToken);
    assert_eq!(err.token, "frip(B)");
    assert_eq!(err.column, "macro(1): press(A) ".len() + 1);

    // A slot index the block does not have.
    let err = Macro::parse_text("macro(50): press(A)").unwrap_err();
    assert_eq!(err.kind, TextErrorKind::SlotOutOfRange);
    assert_eq!(err.token, "50");
    assert_eq!(err.column, "macro(".len() + 1);

    // An unknown modifier.
    let err = Macro::parse_text("macro(1): press(A, mods=hyper)").unwrap_err();
    assert_eq!(err.kind, TextErrorKind::UnknownModifier);
    assert_eq!(err.token, "hyper");
}

#[test]
fn a_failed_parse_carries_the_line_number() {
    let doc = "macro(0): press(A)\nmacro(1): nope(A)\n";
    let err = MacroBlock::from_text(doc).unwrap_err();
    match err {
        MacroError::Text(text) => {
            assert_eq!(text.line, 2);
            assert_eq!(text.token, "nope(A)");
        }
        other => panic!("expected a text error, got {other:?}"),
    }
}

#[test]
fn block_limits_are_enforced_with_the_size_they_overshoot() {
    let mut block = MacroBlock::new();
    let mac = Macro {
        name: "A".into(),
        repeat: 1,
        events: tap(A),
    };
    block.replace(49, mac.clone()).unwrap();

    match block.replace(50, mac.clone()) {
        Err(MacroError::Slot { index, limit, over }) => {
            assert_eq!(index, 50);
            assert_eq!(limit, 50);
            assert_eq!(over, 1);
        }
        other => panic!("expected a slot error, got {other:?}"),
    }
    assert!(matches!(block.clear(50), Err(MacroError::Slot { .. })));

    let too_big = Macro {
        name: "big".into(),
        repeat: 1,
        events: (0..MAX_EVENTS + 2).map(|_| MacroEvent::press(A)).collect(),
    };
    assert!(matches!(
        block.replace(1, too_big),
        Err(MacroError::TooLarge { .. })
    ));
}

#[test]
fn a_refused_macro_leaves_the_block_untouched() {
    let mut block = MacroBlock::new();
    let keep = Macro {
        name: "keep".into(),
        repeat: 1,
        events: tap(A),
    };
    block.replace(7, keep).unwrap();
    let before = block.to_block();

    let too_big = Macro {
        name: "big".into(),
        repeat: 1,
        events: (0..MAX_EVENTS + 5).map(|_| MacroEvent::press(B)).collect(),
    };
    assert!(block.replace(7, too_big).is_err());
    assert_eq!(block.to_block(), before);
    assert_eq!(block.get(7).unwrap().name, "keep");
}

#[test]
fn editing_a_slot_twice_lands_on_the_same_bytes_as_editing_it_once() {
    let final_value = Macro {
        name: "final".into(),
        repeat: 2,
        events: vec![
            MacroEvent::press(B),
            MacroEvent::delay(75),
            MacroEvent::release(B),
        ],
    };

    let mut twice = MacroBlock::new();
    let first = Macro {
        name: "first".into(),
        repeat: 9,
        events: tap(A),
    };
    twice.replace(3, first).unwrap();
    twice.replace(3, final_value.clone()).unwrap();

    let mut once = MacroBlock::new();
    once.replace(3, final_value).unwrap();

    assert_eq!(twice.to_block(), once.to_block());
    assert_eq!(twice.to_text(), once.to_text());
}

#[test]
fn clearing_a_slot_zeroes_its_256_bytes() {
    let mut block = MacroBlock::new();
    let mac = Macro {
        name: "temp".into(),
        repeat: 1,
        events: tap(A),
    };
    block.replace(2, mac).unwrap();
    assert!(block.to_block()[2 * SLOT_BYTES..3 * SLOT_BYTES].iter().any(|b| *b != 0));
    assert!(block.clear(2).unwrap());
    assert!(!block.clear(2).unwrap());
    assert!(block.to_block()[2 * SLOT_BYTES..3 * SLOT_BYTES]
        .iter()
        .all(|b| *b == 0));
    assert!(block.is_empty());
    assert!(matches!(block.slot_bytes(2), Err(MacroError::Empty { slot: 2 })));
}

#[test]
fn list_reports_index_name_and_event_count() {
    let mut block = MacroBlock::new();
    block
        .replace(
            0,
            Macro {
                name: "one".into(),
                repeat: 1,
                events: tap(A),
            },
        )
        .unwrap();
    block
        .replace(
            44,
            Macro {
                name: "forty-four".into(),
                repeat: 4,
                events: vec![
                    MacroEvent::press(A),
                    MacroEvent::delay(20),
                    MacroEvent::release(A),
                ],
            },
        )
        .unwrap();
    let list = block.list();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].index, 0);
    assert_eq!(list[0].name, "one");
    assert_eq!(list[0].events, 2);
    assert_eq!(list[1].index, 44);
    assert_eq!(list[1].name, "forty-four");
    assert_eq!(list[1].events, 3);
    assert_eq!(block.len(), 2);
}

#[test]
fn the_block_is_12800_bytes_with_slot_n_at_n_times_256() {
    let mut block = MacroBlock::new();
    let mac = Macro {
        name: "at 44".into(),
        repeat: 1,
        events: tap(A),
    };
    block.replace(44, mac).unwrap();
    let bytes = block.to_block();
    assert_eq!(bytes.len(), BLOCK_BYTES);
    assert_eq!(BLOCK_BYTES, 12_800);
    let at = 44 * SLOT_BYTES;
    assert_eq!(&bytes[at..at + 2], &[0x01, 0x00]);
    assert_eq!(&bytes[at + 2..at + 4], &[A, 0x80]);
    assert!(bytes[..at].iter().all(|b| *b == 0));
    assert!(bytes[at + SLOT_BYTES..].iter().all(|b| *b == 0));

    // Names are synthesised on read, so compare what the wire carries.
    let back = MacroBlock::from_block(&bytes).unwrap();
    assert_eq!(back.to_block(), bytes);
    assert_eq!(back.list()[0].index, 44);
    assert_eq!(back.list()[0].name, "Macro 45");
    assert_eq!(back.list()[0].events, 2);
    assert!(MacroBlock::from_block(&bytes[..100]).is_err());
}

#[test]
fn gen2_pages_carry_the_board_header_and_five_pages_cover_a_slot() {
    let mut block = MacroBlock::new();
    // 57 records in the wide form: 2 + 228 + 2 = 232 bytes, five pages.
    let events: Vec<MacroEvent> = (0..57u8)
        .map(|n| MacroEvent::press(0x04 + n % 20))
        .collect();
    block
        .replace(
            0,
            Macro {
                name: "pages".into(),
                repeat: 1,
                events,
            },
        )
        .unwrap();

    let frames = block.page_frames(Family::Gen2, 0x02, 0).unwrap();
    assert_eq!(frames.len(), PAGES);
    for (page, frame) in frames.iter().enumerate() {
        // base_1ce4de03.pretty.js:718-731 — [0x0B, slot, page, 56, last, 0, 0, ck]
        assert_eq!(frame[0], 0x0B, "SET_MACRO on gen2");
        assert_eq!(frame[1], 0x00, "slot primeiro, sem perfil no header");
        assert_eq!(frame[2], page as u8, "página");
        assert_eq!(frame[3], if page + 1 == PAGES { 32 } else { 56 }, "len");
        assert_eq!(frame[4], u8::from(page + 1 == PAGES), "last");
        assert_eq!(&frame[5..7], &[0, 0]);
        // Checksum covers bytes 0..=6.
        let sum = frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(frame[7], 0xFFu8.wrapping_sub(sum));
    }
    // 56-byte pages are contiguous: page 0 starts with the repeat count.
    assert_eq!(&frames[0][8..10], &[0x01, 0x00]);
    assert_eq!(&frames[1][8..], &block.slot_bytes(0).unwrap()[56..112]);

    block
        .replace(
            3,
            Macro {
                name: "elsewhere".into(),
                repeat: 1,
                events: (0..57u8)
                    .map(|n| MacroEvent::press(0x04 + n % 20))
                    .collect(),
            },
        )
        .unwrap();
    let yc = block.page_frames(Family::Yc500, 0x00, 3).unwrap();
    // ycbase_f756a515.pretty.js:44-55 — [0x0B, slot, 0, 1, page, 0, 0, ck],
    // sempre cinco páginas, sem flag de última.
    assert_eq!(yc.len(), PAGES);
    for (page, frame) in yc.iter().enumerate() {
        assert_eq!(frame[0], Family::Yc500.macro_set());
        assert_eq!(frame[1], 3, "slot");
        assert_eq!(frame[2], 0);
        assert_eq!(frame[3], 1);
        assert_eq!(frame[4], page as u8, "página no byte 4");
    }
    assert_eq!((WRITE_LEAD_MS, WRITE_GAP_MS), (10, 100));
}

#[test]
fn deleting_a_macro_sends_no_bytes_at_all() {
    // O vendor não apaga no fio: deleteMacro só mexe no armazenamento local
    // (index.e985458e.js:1591525) e _setMacro manda zero páginas para um slot
    // todo zero (base_1ce4de03.pretty.js:718-731).
    let mut block = MacroBlock::new();
    block
        .replace(
            1,
            Macro {
                name: "some".into(),
                repeat: 2,
                events: vec![MacroEvent::press(0x04)],
            },
        )
        .unwrap();
    let frames = block.delete(1).unwrap();
    assert!(frames.is_empty(), "apagar macro não vai ao fio");
    assert!(block.get(1).is_none(), "some do modelo editável");
    assert!(block.delete(999).is_err(), "slot fora do bloco é erro");
}

#[test]
fn key_names_and_usages_are_inverses() {
    for (usage, name) in [
        (A, "A"),
        (0x27, "0"),
        (0x28, "Enter"),
        (0x2C, "Space"),
        (0x4F, "Right"),
        (0xE0, "LCtrl"),
    ] {
        assert_eq!(key_name(usage), name);
        assert_eq!(parse_key(name), Some(usage));
    }
    assert_eq!(parse_key("0x5f"), Some(0x5F));
    assert_eq!(key_name(0x5F), "0x5F");
    assert_eq!(parse_key("hyper"), None);
}

#[test]
fn a_delay_before_any_key_is_refused() {
    let mac = Macro {
        name: "dangling".into(),
        repeat: 1,
        events: vec![MacroEvent::delay(10), MacroEvent::press(A)],
    };
    assert_eq!(mac.encode(), Err(MacroError::DanglingDelay { index: 0 }));
}

#[test]
fn a_trailing_delay_rides_on_the_last_key() {
    let mac = Macro {
        name: "tail".into(),
        repeat: 1,
        events: vec![MacroEvent::press(A), MacroEvent::release(A), MacroEvent::delay(250)],
    };
    let blob = mac.encode().unwrap();
    assert_eq!(
        blob,
        vec![0x01, 0x00, 0x04, 0x80, 0x00, 0x00, 0x04, 0x00, 0xFA, 0x00, 0x00, 0x00]
    );
}

#[test]
fn a_mouse_move_record_is_reported_rather_than_guessed() {
    let mut slot = [0u8; SLOT_BYTES];
    slot[..6].copy_from_slice(&[0x01, 0x00, 0xF9, 0x05, 0xFD, 0x07]);
    match Macro::decode(&slot, "move") {
        Err(MacroError::UnmodelledEvent { offset, usage, .. }) => {
            assert_eq!(offset, 2);
            assert_eq!(usage, 0xF9);
        }
        other => panic!("expected UnmodelledEvent, got {other:?}"),
    }
}
