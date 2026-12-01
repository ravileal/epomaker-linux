//! Byte-exact fixtures for the gen2 keymap **read** (`GET_KEYMATRIX`, `0x8A`).
//!
//! Every expected byte below is the vendor's own array:
//! `1ce4de03.js` › `_getKeyMatrix` (`base_1ce4de03.pretty.js:643-653`), sealed
//! by `___encodeCmd` (`index.e985458e.js:1`, char 1712200) because the call is
//! `commonMsg(frame, Bit7)` and `Bit7 === 0`. See
//! `re/analysis/keymap-read/REPORT.md` for the full trace, and run
//! `python3 re/analysis/keymap-read/trace.py` to recompute these numbers
//! independently of this crate.

use royuan_codec::keymap::{GEN2_READ_PAGES, LAYER_BYTES};
use royuan_codec::read::{
    self, is_echo, keymap_page_frame, keymap_read_frames, keymap_read_sequence,
    keymatrix_probe_candidates, ReadCommand, Target, KEYMAP_ECHO_RETRIES, KEYMAP_PROFILE_LAYERS,
    KEYMAP_SETTLE_MS, KEYMAP_SON_PROFILES, MATRIX_PAGES,
};
use royuan_codec::{Framing, Shape, REPORT_LEN};

/// The first bytes of a frame, and the promise that the vendor leaves 9..63 at
/// zero (`new Uint8Array(64)`, `:644`; only 0..7 are ever written).
fn head(frame: [u8; REPORT_LEN], expected: [u8; 8]) {
    assert_eq!(frame[..8], expected, "first eight bytes");
    assert!(
        frame[8..].iter().all(|b| *b == 0),
        "bytes 8..63 stay zero: a read page is 8 header bytes, not a padded payload"
    );
}

#[test]
fn page_zero_of_profile_zero_son_zero_is_the_vendor_frame() {
    // i[0]=0x8A, i[1]=0, i[2]=0xFF, i[3]=0, i[4]=0, then 0xFF - (0x8A+0+0xFF) = 0x76.
    head(
        keymap_page_frame(Target::default(), 0).unwrap(),
        [0x8A, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x76],
    );
}

#[test]
fn the_eight_pages_move_byte_three_and_the_check_byte_only() {
    let frames = keymap_read_frames(Target::default()).unwrap();
    let expected = [
        [0x8A, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x76],
        [0x8A, 0x00, 0xFF, 0x01, 0x00, 0x00, 0x00, 0x75],
        [0x8A, 0x00, 0xFF, 0x02, 0x00, 0x00, 0x00, 0x74],
        [0x8A, 0x00, 0xFF, 0x03, 0x00, 0x00, 0x00, 0x73],
        [0x8A, 0x00, 0xFF, 0x04, 0x00, 0x00, 0x00, 0x72],
        [0x8A, 0x00, 0xFF, 0x05, 0x00, 0x00, 0x00, 0x71],
        [0x8A, 0x00, 0xFF, 0x06, 0x00, 0x00, 0x00, 0x70],
        [0x8A, 0x00, 0xFF, 0x07, 0x00, 0x00, 0x00, 0x6F],
    ];
    assert_eq!(frames.len(), MATRIX_PAGES as usize);
    for (page, (frame, want)) in frames.iter().zip(expected.iter()).enumerate() {
        head(*frame, *want);
        assert_eq!(frame[3], page as u8, "byte 3 is the page");
    }
}

#[test]
fn eight_read_pages_are_the_same_512_bytes_the_write_needs_ten_for() {
    // 8 × 64 = 512 = 128 slots × 4; the write gets there with 10 × 56.
    assert_eq!(GEN2_READ_PAGES, MATRIX_PAGES);
    assert_eq!(
        MATRIX_PAGES as usize * REPORT_LEN,
        LAYER_BYTES,
        "the read reassembles exactly one layer"
    );
}

#[test]
fn the_read_has_no_length_fields_the_write_header_uses() {
    // The write header is [0x0A, profile, 0xFF, page, len, last, os] (:669);
    // the read is [0x8A, profile, 0xFF, page, son, 0, 0] (:645/:648).
    // The `[00 ff 00 38 01 00]` attempt put `len=0x38` and `last=1` in bytes 4
    // and 5 of a read; that is the shape that came back all-zero.
    for frame in keymap_read_frames(Target::default()).unwrap() {
        assert_eq!(frame[5], 0, "byte 5 is not `len` on a read");
        assert_eq!(frame[6], 0, "byte 6 is not `last` on a read");
        assert_ne!(frame[4], 0x38, "byte 4 is the son profile, never 56");
    }
}

#[test]
fn the_read_is_not_aa_prefixed() {
    for target in [Target::default(), Target::for_son_profile(3, 3)] {
        for frame in keymap_read_frames(target).unwrap() {
            assert_eq!(frame[0], 0x8A, "opcode in byte 0, no 0xAA envelope");
            assert!(
                !frame[..8].contains(&0xAA),
                "no 0xAA anywhere in the header: {:02x?}",
                &frame[..8]
            );
        }
    }
}

#[test]
fn profile_is_byte_one_and_son_is_byte_four() {
    // getKeyConfig(t, e) -> i[1] = t, i[4] = e; 0x8A + 3 + 0xFF + 7 + 3 = 406,
    // 406 & 0xFF = 0x96, 0xFF - 0x96 = 0x69.
    head(
        keymap_page_frame(Target::for_son_profile(3, 3), 7).unwrap(),
        [0x8A, 0x03, 0xFF, 0x07, 0x03, 0x00, 0x00, 0x69],
    );
    // The app walks layer 0..4 and son 0..4 on this board.
    assert_eq!(KEYMAP_PROFILE_LAYERS, 4);
    assert_eq!(KEYMAP_SON_PROFILES, 4);
    let son = Target::for_son_profile(1, 2);
    assert_eq!(son.profile, 1);
    assert_eq!(son.son_profile(), 2);
    assert_eq!(
        son.selector, 2,
        "historical field name still reads the same"
    );
}

#[test]
fn the_sequence_carries_the_frames_the_settle_and_no_session_frame() {
    let sequence = keymap_read_sequence(Target::for_son_profile(2, 1)).unwrap();
    assert_eq!(sequence.profile, 2);
    assert_eq!(sequence.son_profile, 1);
    assert_eq!(
        sequence.frames,
        keymap_read_frames(Target::new(2, 1)).unwrap()
    );
    assert_eq!(sequence.settle_ms, KEYMAP_SETTLE_MS);
    assert_eq!(sequence.echo_retries, KEYMAP_ECHO_RETRIES);
    // The vendor sends nothing before the first page: no handshake, no reset,
    // no 0xAA open. This assertion exists to keep an invented one out.
    assert!(
        sequence.session.is_none(),
        "gen2 has no session/open frame; the only pre-read frame is 0x8F identify"
    );
}

#[test]
fn the_plan_ranks_the_vendor_frame_first_and_offers_nothing_after_it() {
    let plan = read::read_plan(Target::default());
    let step = plan
        .iter()
        .find(|s| s.command == ReadCommand::KeyMatrix)
        .expect("the plan covers GET_KEYMATRIX");
    assert_eq!(
        step.variants.len(),
        1,
        "no derived matrix shapes in the plan"
    );
    assert_eq!(
        step.variants[0].frames,
        keymap_read_frames(Target::default()).unwrap().to_vec()
    );
    assert_eq!(step.variants[0].framing, Framing::Classic);
    assert_eq!(step.variants[0].shape, Shape::Vendor);
}

#[test]
fn the_derived_matrix_shapes_are_probe_only_and_distinct() {
    let target = Target::for_son_profile(2, 1);
    let vendor = keymap_read_frames(target).unwrap();
    let probes = keymatrix_probe_candidates(target);
    assert_eq!(probes.len(), 3, "0xAA vendor, classic mirror, 0xAA mirror");

    // 0xAA-prefixed vendor shape: the envelope moves the opcode to byte 1 and
    // leaves no checksum, so every page differs from the vendor read.
    assert_eq!(probes[0].frames[0][0], 0xAA);
    assert_eq!(probes[0].frames[0][1], 0x8A);
    for (page, frame) in probes[0].frames.iter().enumerate() {
        assert_ne!(*frame, vendor[page]);
    }

    // The mirror shape is the write header with the write-only bytes zeroed: it
    // does not encode the page at all, so its eight frames are one frame, and
    // that frame differs from the vendor's read in byte 1's payload (the mirror
    // puts the sentinel at byte 2 and a zero where the page goes).
    assert_eq!(
        probes[1].frames[0][2], 0xFF,
        "mirror keeps the 0xFF sentinel"
    );
    assert_eq!(probes[1].frames[0][4], 0x00, "mirror zeroes the son byte");
    assert!(
        probes[1].frames.iter().all(|f| *f == probes[1].frames[0]),
        "the mirror cannot address a page: one frame repeated eight times"
    );
    assert_ne!(probes[1].frames[0], vendor[0]);
    assert_ne!(probes[2].frames[0][0], 0x8A);
}

#[test]
fn every_layer_and_son_pair_reproduces_the_vendor_formula() {
    // Independent of the crate's builder: opcode, profile, 0xFF, page, son, 0, 0
    // and byte 7 = 0xFF - (sum of 0..=6). Mirrors trace.py's `frame()`.
    for profile in 0..KEYMAP_PROFILE_LAYERS {
        for son in 0..KEYMAP_SON_PROFILES {
            for page in 0..MATRIX_PAGES {
                let mut want = [0u8; REPORT_LEN];
                want[..5].copy_from_slice(&[0x8A, profile, 0xFF, page, son]);
                want[7] =
                    0xFFu8.wrapping_sub(want[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b)));
                assert_eq!(
                    keymap_page_frame(Target::for_son_profile(profile, son), page).unwrap(),
                    want,
                    "profile {profile} son {son} page {page}"
                );
            }
        }
    }
}

#[test]
fn the_ninth_page_does_not_exist() {
    assert!(keymap_page_frame(Target::default(), MATRIX_PAGES).is_err());
    assert!(keymap_page_frame(Target::default(), 255).is_err());
}

#[test]
fn an_echo_is_the_request_and_a_zero_page_is_data() {
    // The board echoes what it cannot parse; that is the deafness signature the
    // hub treats as "this model does not know the command"
    // (bundle.pretty.js:69263), so a probe must never count it as an answer.
    let frame = keymap_page_frame(Target::default(), 0).unwrap();
    assert!(is_echo(&frame, &frame));
    let zeros = [0u8; REPORT_LEN];
    assert!(!is_echo(&frame, &zeros), "an all-zero page is not an echo");
}
