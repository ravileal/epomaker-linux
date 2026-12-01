//! The gen2 read surface: vendor fixtures, both framings, the measured `0x8F`
//! reply, and the probe order.
//!
//! Every expected request below is the vendor's own array with this crate's
//! `0xFF - sum(0..=6)` seal at byte 7; the shape of each is cited in
//! `src/read.rs` against `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js`.

use royuan_codec::read::DeviceInfo;
use royuan_codec::read::{
    self, build, classify, classify_echo, decode_debounce, decode_feature_list,
    decode_magnetism_pairs, decode_profile, decode_report_rate, decode_sku, encode_debounce,
    encode_device_info, encode_feature_list, encode_kboption, encode_keymatrix,
    encode_multi_magnetism, encode_profile, encode_report_rate, encode_sku, encode_sleeptime,
    is_echo, join_matrix, keymatrix_pages, magnetism_pages, MatrixPage, ReadCommand, ReplyLayout,
    Shape, Target, MATRIX_BYTES, MAX_FIELDS, PREFIX, REPLY_PREFIX,
};
use royuan_codec::read::{KbOption, ReportRate, SleepTime};
use royuan_codec::{Confidence, Family, Framing, Os, REPORT_LEN};

/// Assert the first nine bytes of a report and that bytes 9.. are zero.
fn head(frame: [u8; REPORT_LEN], expected: [u8; 9]) {
    assert_eq!(frame[..9], expected, "first nine bytes");
    assert!(
        frame[9..].iter().all(|b| *b == 0),
        "the vendor pads 9..63 with zeros"
    );
}

#[test]
fn bare_gets_match_the_vendor_one_byte_arrays() {
    // 0x8F `getUSBVersion` 128-135, 0x84 `getCurrentProfile` 171-176,
    // 0x86 `getDeBounce` 181-186, 0x89 `getKBOption` 1234-1237,
    // 0x91 `getSleepTime` 199-202, 0x83 `getReportRate` 1410-1413,
    // 0xD0 `getSku` 1446-1451, 0xE6 `getFeatureList` 1517-1531.
    head(
        encode_device_info(Framing::Classic).unwrap(),
        [0x8F, 0, 0, 0, 0, 0, 0, 0x70, 0],
    );
    head(
        encode_profile(Framing::Classic).unwrap(),
        [0x84, 0, 0, 0, 0, 0, 0, 0x7B, 0],
    );
    head(
        encode_debounce(Framing::Classic).unwrap(),
        [0x86, 0, 0, 0, 0, 0, 0, 0x79, 0],
    );
    head(
        encode_kboption(Framing::Classic).unwrap(),
        [0x89, 0, 0, 0, 0, 0, 0, 0x76, 0],
    );
    head(
        encode_sleeptime(Framing::Classic).unwrap(),
        [0x91, 0, 0, 0, 0, 0, 0, 0x6E, 0],
    );
    head(
        encode_report_rate(Framing::Classic).unwrap(),
        [0x83, 0, 0, 0, 0, 0, 0, 0x7C, 0],
    );
    head(
        encode_sku(Framing::Classic).unwrap(),
        [0xD0, 0, 0, 0, 0, 0, 0, 0x2F, 0],
    );
    head(
        encode_feature_list(Framing::Classic).unwrap(),
        [0xE6, 0, 0, 0, 0, 0, 0, 0x19, 0],
    );
}

#[test]
fn keymatrix_page_zero_is_profile_zero_and_selector_zero() {
    // 645: `i[0] = 0x8A, i[1] = profile, i[2] = 255, i[3] = page, i[4] = selector`.
    let frame = encode_keymatrix(Target::default(), 0, Framing::Classic).unwrap();
    head(frame, [0x8A, 0x00, 0xFF, 0x00, 0x00, 0, 0, 0x76, 0]);
}

#[test]
fn keymatrix_page_two_of_profile_one_selector_one() {
    // 138 + 1 + 255 + 2 + 1 = 397, 397 & 0xFF = 141, 255 - 141 = 114.
    let frame = encode_keymatrix(Target::new(1, 1), 2, Framing::Classic).unwrap();
    head(frame, [0x8A, 0x01, 0xFF, 0x02, 0x01, 0, 0, 0x72, 0]);
}

#[test]
fn keymatrix_has_eight_pages_and_refuses_the_ninth() {
    let pages = keymatrix_pages(Target::default(), Framing::Classic, Shape::Vendor).unwrap();
    assert_eq!(pages.frames.len(), read::MATRIX_PAGES as usize);
    for (i, frame) in pages.frames.iter().enumerate() {
        assert_eq!(frame[3], i as u8, "page index in byte 3");
    }
    assert!(encode_keymatrix(Target::default(), 8, Framing::Classic).is_err());
}

#[test]
fn multi_magnetism_matches_the_sub_index_page_pair() {
    // 833: `n[1] = sub, n[2] = 1`; 836: `n[3] = page`.
    head(
        encode_multi_magnetism(7, 0, Framing::Classic).unwrap(),
        [0xE5, 0x07, 0x01, 0x00, 0, 0, 0, 0x12, 0],
    );
    head(
        encode_multi_magnetism(0, 1, Framing::Classic).unwrap(),
        [0xE5, 0x00, 0x01, 0x01, 0, 0, 0, 0x18, 0],
    );
}

#[test]
fn prefixed_frames_shift_everything_and_carry_no_checksum() {
    // `SF` 101317: `c[0] = 170, c[1] = cmd`, no `0xFF - sum`.
    head(
        encode_device_info(Framing::Prefixed).unwrap(),
        [0xAA, 0x8F, 0, 0, 0, 0, 0, 0, 0],
    );
    head(
        encode_multi_magnetism(7, 0, Framing::Prefixed).unwrap(),
        [0xAA, 0xE5, 0x07, 0x01, 0x00, 0, 0, 0, 0],
    );
    let m = encode_keymatrix(Target::new(1, 1), 2, Framing::Prefixed).unwrap();
    head(m, [0xAA, 0x8A, 0x01, 0xFF, 0x02, 0x01, 0, 0, 0]);
}

#[test]
fn the_same_command_builds_under_either_framing() {
    for framing in [Framing::Classic, Framing::Prefixed] {
        let a = build(0x84, &[], framing).unwrap();
        let b = encode_profile(framing).unwrap();
        assert_eq!(a, b);
        match framing {
            Framing::Classic => assert_eq!(a[0], 0x84),
            Framing::Prefixed => {
                assert_eq!(a[0], PREFIX);
                assert_eq!(a[1], 0x84);
                assert_eq!(a[7], 0, "no checksum in the 0xAA form");
            }
        }
    }
}

#[test]
fn a_seventh_field_is_refused_by_both_framings() {
    assert!(build(0x84, &[0; 7], Framing::Classic).is_err());
    assert!(build(0x84, &[0; 7], Framing::Prefixed).is_err());
    assert!(build(0x84, &[0; MAX_FIELDS], Framing::Classic).is_ok());
}

#[test]
fn the_measured_device_info_reply_decodes_to_the_he65_v2() {
    // Desk capture, 2026-11-30: 8f 59 0d 00 00 00 00 09 04.
    let reply = [0x8F, 0x59, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x09, 0x04];
    let info = DeviceInfo::decode(&reply).unwrap();
    assert_eq!(info.device_id, 0x0D59);
    assert_eq!(info.device_id, 3417, "HE65 V2 productNum");
    assert_eq!(info.connection_mode, 0);
    assert_eq!(info.device_type, 0);
    assert_eq!(info.firmware_major, 4);
    assert_eq!(info.firmware_minor, 9);
    assert_eq!(info.firmware_code(), 0x0409);
    assert_eq!(info.firmware_string(), "409");
    assert_eq!(info.raw, [0x59, 0x0D, 0, 0, 0, 0, 0x09, 0x04]);
}

#[test]
fn the_device_info_decoder_accepts_a_padded_or_prefixed_reply() {
    let mut padded = [0u8; REPORT_LEN];
    padded[..9].copy_from_slice(&[0x8F, 0x59, 0x0D, 0, 0, 0, 0, 0x09, 0x04]);
    assert_eq!(DeviceInfo::decode(&padded).unwrap().device_id, 0x0D59);

    let mut prefixed = [0u8; REPORT_LEN];
    prefixed[..10].copy_from_slice(&[0xAA, 0x8F, 0x59, 0x0D, 0, 0, 0, 0, 0x09, 0x04]);
    assert_eq!(DeviceInfo::decode(&prefixed).unwrap().device_id, 0x0D59);
}

#[test]
fn device_info_rejects_a_reply_to_another_command() {
    let mut wrong = [0u8; REPORT_LEN];
    wrong[0] = 0x84;
    assert!(DeviceInfo::decode(&wrong).is_err());
}

#[test]
fn scalar_round_trips_in_both_framings() {
    let mut classic = [0u8; REPORT_LEN];
    classic[0] = 0x84;
    classic[1] = 3;
    assert_eq!(decode_profile(&classic).unwrap(), 3);

    let mut prefixed = [0u8; REPORT_LEN];
    prefixed[0] = 0xAA;
    prefixed[1] = 0x84;
    prefixed[2] = 3;
    assert_eq!(decode_profile(&prefixed).unwrap(), 3);

    let mut deb = [0u8; REPORT_LEN];
    deb[0] = 0x86;
    deb[1] = 12;
    assert_eq!(decode_debounce(Family::Gen2, &deb).unwrap(), 12);

    let mut sku = [0u8; REPORT_LEN];
    sku[0] = 0xD0;
    sku[1] = 5;
    assert_eq!(decode_sku(&sku).unwrap(), 5);
}

#[test]
fn kboption_decodes_the_five_fields_of_the_vendor_getter() {
    // 1238-1263: [system, fnIndex, 防误触, RTStab/25, WASDSwap] at 1..6.
    let mut reply = [0u8; REPORT_LEN];
    reply[..6].copy_from_slice(&[0x89, 1, 2, 1, 3, 1]);
    let opt = KbOption::decode(&reply).unwrap();
    assert_eq!(opt.system, Os::Mac);
    assert_eq!(opt.fn_index, 2);
    assert!(opt.anti_mistouch);
    assert_eq!(opt.rt_stab, 75);
    assert!(opt.wasd_swap);

    // Byte 4 above 5 reads as zero (1239).
    reply[4] = 6;
    assert_eq!(KbOption::decode(&reply).unwrap().rt_stab, 0);
}

#[test]
fn sleeptime_decodes_four_little_endian_words_at_eight() {
    let mut reply = [0u8; REPORT_LEN];
    reply[0] = 0x91;
    reply[8..10].copy_from_slice(&120u16.to_le_bytes());
    reply[10..12].copy_from_slice(&60u16.to_le_bytes());
    reply[12..14].copy_from_slice(&1680u16.to_le_bytes());
    reply[14..16].copy_from_slice(&1680u16.to_le_bytes());
    let sleep = SleepTime::decode(&reply).unwrap();
    assert_eq!(sleep.time_bt, 120);
    assert_eq!(sleep.time_24, 60);
    assert_eq!(sleep.deep_bt, 1680);
    assert_eq!(sleep.deep_24, 1680);

    let d = SleepTime::vendor_default();
    assert_eq!(
        (d.time_bt, d.time_24, d.deep_bt, d.deep_24),
        (120, 120, 1680, 1680)
    );
}

#[test]
fn report_rate_maps_the_index_table() {
    let mut reply = [0u8; REPORT_LEN];
    reply[0] = 0x83;
    for (index, hz) in [
        (0u8, 8000u32),
        (1, 4000),
        (2, 2000),
        (3, 1000),
        (4, 500),
        (5, 250),
        (6, 125),
    ] {
        reply[2] = index;
        let rate = decode_report_rate(&reply).unwrap().unwrap();
        assert_eq!(rate.hz(), hz);
        assert_eq!(rate.index(), index);
        assert_eq!(ReportRate::from_index(index), Some(rate));
    }
    reply[2] = 7;
    assert_eq!(decode_report_rate(&reply).unwrap(), None);
}

#[test]
fn feature_list_needs_the_aa_marker() {
    let mut reply = [0u8; REPORT_LEN];
    reply[0] = 0xE6;
    reply[1] = 0xAA;
    reply[2] = 1;
    let list = decode_feature_list(&reply).unwrap();
    assert_eq!(list[0], 0xAA);
    assert_eq!(list.len(), REPORT_LEN - 1);

    reply[1] = 0x00;
    assert!(decode_feature_list(&reply).is_err());
}

#[test]
fn a_bare_reply_is_read_as_data_not_as_a_missing_echo() {
    // 0xE5 answers without an echo (838 detects an echo by comparison), so the
    // pairs start at byte 0.
    let reply = [0x07u8, 0x00, 0x01, 0x00, 0xFF, 0x00];
    let (layout, base) = classify(&reply, 0xE5).unwrap();
    assert_eq!(layout, ReplyLayout::Bare);
    assert_eq!(base, 0);
    let pairs = decode_magnetism_pairs(&reply).unwrap();
    assert_eq!(pairs, vec![7, 1, 255]);
}

#[test]
fn classify_echo_refuses_a_reply_that_is_all_data() {
    let reply = [0x01u8, 0x02];
    assert!(classify(&reply, 0x84).is_ok());
    assert!(classify_echo(&reply, 0x84).is_err());
}

#[test]
fn a_55_prefixed_reply_is_accepted_as_the_vendor_reply_header() {
    let mut reply = [0u8; REPORT_LEN];
    reply[0] = REPLY_PREFIX;
    reply[1] = 0x84;
    reply[2] = 2;
    assert_eq!(decode_profile(&reply).unwrap(), 2);
    assert_eq!(classify(&reply, 0x84).unwrap().0, ReplyLayout::Prefixed);
}

#[test]
fn the_matrix_joins_eight_pages_into_512_bytes() {
    let mut pages = Vec::new();
    for page in 0..8u8 {
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = page;
        reply[1] = 0xA0 + page;
        pages.push(MatrixPage::decode(page, &reply).unwrap());
    }
    let image = join_matrix(&pages).unwrap();
    assert_eq!(image.len(), MATRIX_BYTES);
    assert_eq!(image[0], 0);
    assert_eq!(image[1], 0xA0);
    assert_eq!(image[7 * 64], 7);
    assert_eq!(image[7 * 64 + 1], 0xA7);
    // A page that echoes is flagged, not silently trusted.
    let mut echoing = [0u8; REPORT_LEN];
    echoing[0] = 0x8A;
    assert!(MatrixPage::decode(0, &echoing).unwrap().echoed);
    assert!(join_matrix(&pages[..7]).is_err());
}

#[test]
fn is_echo_recognises_the_he65_v2_answer() {
    let frame = encode_profile(Framing::Classic).unwrap();
    assert!(is_echo(&frame, &frame));
    let mut different = frame;
    different[1] = 2;
    assert!(!is_echo(&frame, &different));
}

#[test]
fn magnetism_pages_walk_the_vendor_page_counts() {
    let pages = magnetism_pages(7, 2, Framing::Classic).unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0][3], 0);
    assert_eq!(pages[1][3], 1);
    assert_eq!(read::MAGNETISM_SUBS.len(), 11);
}

#[test]
fn the_read_plan_puts_the_vendor_shape_first_and_the_prefix_second() {
    let plan = read::read_plan(Target::default());
    assert_eq!(plan.len(), ReadCommand::all().len());

    // Identity first: it is the only opcode the board is known to answer.
    assert_eq!(plan[0].command, ReadCommand::DeviceInfo);

    let info = &plan[0];
    assert_eq!(info.variants.len(), 4, "vendor/mirror × classic/prefixed");
    assert_eq!(info.variants[0].framing, Framing::Classic);
    assert_eq!(info.variants[0].shape, Shape::Vendor);
    assert_eq!(info.variants[0].confidence, Confidence::Vendor);
    assert_eq!(info.variants[0].frames[0][0], 0x8F);

    assert_eq!(info.variants[1].shape, Shape::Mirror);
    assert_eq!(info.variants[1].frames[0][1], 0x00);
    assert_eq!(info.variants[1].frames[0][2], 0xFF, "write header sentinel");
    assert_eq!(info.variants[1].confidence, Confidence::Guess);

    assert_eq!(info.variants[2].framing, Framing::Prefixed);
    assert_eq!(info.variants[2].frames[0][0], PREFIX);
    assert_eq!(info.variants[2].frames[0][1], 0x8F);

    // Every scalar step whose opcode the vendor actually sends starts with the
    // vendor's own bare frame; the magnetic trio is deliberately first-guess.
    for step in &plan {
        if step.command == ReadCommand::KeyMatrix || step.command.vendor_write_opcode().is_some() {
            continue;
        }
        assert_eq!(step.variants[0].framing, Framing::Classic);
        assert_eq!(step.variants[0].frames[0][0], step.command.opcode());
        assert_eq!(step.variants[0].confidence, Confidence::Vendor);
    }
}

#[test]
fn the_matrix_step_is_the_vendor_read_and_nothing_else() {
    // Eight pages, one variant: on this board an echo is a definitive "not
    // understood", so the plan offers no 0xAA and no write-mirror alternative
    // after the vendor's own eight frames.
    let plan = read::read_plan(Target::default());
    let step = plan
        .iter()
        .find(|s| s.command == ReadCommand::KeyMatrix)
        .unwrap();
    assert_eq!(step.variants.len(), 1);
    let variant = &step.variants[0];
    assert_eq!(variant.frames.len(), 8);
    assert_eq!(variant.pages[7], Some(7));
    assert_eq!(variant.framing, Framing::Classic);
    assert_eq!(variant.shape, Shape::Vendor);
    assert_eq!(variant.confidence, Confidence::Vendor);
    assert!(variant
        .frames
        .iter()
        .all(|frame| frame[0] == 0x8A && frame[2] == 0xFF));
}

#[test]
fn the_magnetic_trio_keeps_the_vendor_write_frame_last() {
    let plan = read::read_plan(Target::default());
    for (command, write) in [
        (ReadCommand::MagnetismCal, 0x1C),
        (ReadCommand::MagnetismCalMax, 0x1E),
        (ReadCommand::MagnetismReport, 0x1B),
    ] {
        let step = plan.iter().find(|s| s.command == command).unwrap();
        assert_eq!(step.variants.len(), 3);
        assert_eq!(step.variants[0].confidence, Confidence::Guess);
        assert_eq!(step.variants[0].frames[0][0], command.opcode());
        assert_eq!(step.variants[1].framing, Framing::Prefixed);
        assert_eq!(step.variants[2].frames[0][0], write);
        assert_eq!(step.variants[2].confidence, Confidence::Vendor);
    }
}

#[test]
fn duplicate_candidates_are_collapsed() {
    // 0xE5's vendor shape already carries the envelope, and its mirror form is
    // the same bytes; the plan must not list it twice.
    let step = read::read_plan(Target::default())
        .into_iter()
        .find(|s| s.command == ReadCommand::MultiMagnetism)
        .unwrap();
    let mut seen: Vec<[u8; REPORT_LEN]> = Vec::new();
    for variant in &step.variants {
        for frame in &variant.frames {
            assert!(!seen.contains(frame), "duplicate frame in the plan");
            seen.push(*frame);
        }
    }
}
