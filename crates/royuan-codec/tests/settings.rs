//! Byte-exact fixtures for the small configuration commands.
//!
//! Every expected array is the vendor's own pre-seal array (`sendMsg(t, Bit7)` →
//! `0xFF - sum(0..=6)` at byte 7). Sources are cited per test against
//! `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js` (gen2) and
//! `re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js` (yc500).

use royuan_codec::config::{
    decode_auto_os, decode_revision, encode_reset, encode_revision, encode_set_auto_os,
    encode_set_debounce, encode_set_kboption, encode_set_profile, encode_set_report_rate,
    encode_set_sleeptime, Revision,
};
use royuan_codec::read::{
    decode_debounce, decode_profile, KbOption, ReportRate, SleepTime,
};
use royuan_codec::{Family, Os, REPORT_LEN};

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
fn set_profile_is_one_byte_in_both_families() {
    // gen2: `e[0] = 4, e[1] = t` (base_1ce4de03.pretty.js:167-171).
    head(
        encode_set_profile(Family::Gen2, 2).unwrap(),
        &[0x04, 0x02, 0, 0, 0, 0, 0, 0xF9],
    );
    // yc500: `new Uint8Array([5, t])` (ycbase_f756a515.pretty.js:286).
    head(
        encode_set_profile(Family::Yc500, 2).unwrap(),
        &[0x05, 0x02, 0, 0, 0, 0, 0, 0xF8],
    );

    let mut reply = [0u8; REPORT_LEN];
    reply[..2].copy_from_slice(&[0x84, 0x02]);
    assert_eq!(decode_profile(&reply).unwrap(), 2);
}

#[test]
fn debounce_value_sits_in_byte_one_on_gen2_and_byte_two_on_yc500() {
    // gen2: `e[1] = t` (base_1ce4de03.pretty.js:179-180).
    head(
        encode_set_debounce(Family::Gen2, 12).unwrap(),
        &[0x06, 0x0C, 0, 0, 0, 0, 0, 0xED],
    );
    // yc500: `new Uint8Array([17, 0, t])` (ycbase_f756a515.pretty.js:170).
    head(
        encode_set_debounce(Family::Yc500, 12).unwrap(),
        &[0x11, 0x00, 0x0C, 0, 0, 0, 0, 0xE2],
    );

    let mut gen2 = [0u8; REPORT_LEN];
    gen2[..2].copy_from_slice(&[0x86, 0x0C]);
    assert_eq!(decode_debounce(Family::Gen2, &gen2).unwrap(), 12);

    // yc500 answers 0x91 and puts the value in byte 2 (ycbase:171-174).
    let mut yc500 = [0u8; REPORT_LEN];
    yc500[..3].copy_from_slice(&[0x91, 0x00, 0x0C]);
    assert_eq!(decode_debounce(Family::Yc500, &yc500).unwrap(), 12);
}

#[test]
fn set_kboption_writes_the_five_vendor_fields_and_refuses_yc500() {
    // base_1ce4de03.pretty.js:1230-1233.
    let option = KbOption {
        system: Os::Win,
        fn_index: 2,
        anti_mistouch: true,
        rt_stab: 75,
        wasd_swap: true,
    };
    head(
        encode_set_kboption(Family::Gen2, &option).unwrap(),
        &[0x09, 0x00, 0x02, 0x01, 0x03, 0x01, 0x00, 0xEF],
    );

    // `setKBOption = async t => !1` (ycbase_f756a515.pretty.js:319).
    assert!(encode_set_kboption(Family::Yc500, &option).is_err());

    // RT stability is a multiple of 25 ms; 30 is not one.
    let odd = KbOption {
        rt_stab: 30,
        ..option
    };
    assert!(encode_set_kboption(Family::Gen2, &odd).is_err());
}

#[test]
fn set_sleeptime_writes_four_little_endian_minutes_at_eight() {
    let sleep = SleepTime {
        time_bt: 120,
        time_24: 60,
        deep_bt: 1680,
        deep_24: 1680,
    };
    // base_1ce4de03.pretty.js:187-196, opcode 0x11.
    let mut expected = vec![0x11, 0, 0, 0, 0, 0, 0, 0xEE];
    expected.extend_from_slice(&[0x78, 0x00, 0x3C, 0x00, 0x90, 0x06, 0x90, 0x06]);
    head(encode_set_sleeptime(Family::Gen2, &sleep).unwrap(), &expected);

    // yc500: same offsets, opcode 0x12 (yc500_a44a7b2b.pretty.js:37-47).
    let mut expected = vec![0x12, 0, 0, 0, 0, 0, 0, 0xED];
    expected.extend_from_slice(&[0x78, 0x00, 0x3C, 0x00, 0x90, 0x06, 0x90, 0x06]);
    head(encode_set_sleeptime(Family::Yc500, &sleep).unwrap(), &expected);
}

#[test]
fn set_report_rate_is_gen2_only_and_puts_the_index_in_byte_two() {
    // base_1ce4de03.pretty.js:1381-1411: `i[0] = 3, i[2] = e`.
    head(
        encode_set_report_rate(Family::Gen2, ReportRate::Hz1000).unwrap(),
        &[0x03, 0x00, 0x03, 0, 0, 0, 0, 0xF9],
    );
    // yc500 has no report-rate command in its base class.
    assert!(encode_set_report_rate(Family::Yc500, ReportRate::Hz1000).is_err());
}

#[test]
fn auto_os_is_one_byte_and_decodes_back() {
    // base_1ce4de03.pretty.js:1432-1437.
    head(
        encode_set_auto_os(true).unwrap(),
        &[0x17, 0x01, 0, 0, 0, 0, 0, 0xE7],
    );
    head(
        encode_set_auto_os(false).unwrap(),
        &[0x17, 0x00, 0, 0, 0, 0, 0, 0xE8],
    );

    let mut reply = [0u8; REPORT_LEN];
    reply[..2].copy_from_slice(&[0x97, 0x01]);
    assert!(decode_auto_os(&reply).unwrap());
    reply[1] = 0;
    assert!(!decode_auto_os(&reply).unwrap());
}

#[test]
fn revision_is_a_bare_0x80_and_answers_a_little_endian_word() {
    // `getRFVersion`: `e[2] << 8 | e[1]` (base_1ce4de03.pretty.js:137-144).
    head(
        encode_revision(Family::Gen2, royuan_codec::Framing::Classic).unwrap(),
        &[0x80, 0, 0, 0, 0, 0, 0, 0x7F],
    );
    let mut reply = [0u8; REPORT_LEN];
    reply[..3].copy_from_slice(&[0x80, 0x09, 0x04]);
    assert_eq!(decode_revision(&reply).unwrap(), 0x0409);
    assert!(Revision(0x0409).is_reported());

    // Zero is a real answer on this board, not a decode failure.
    let mut zero = [0u8; REPORT_LEN];
    zero[0] = 0x80;
    assert_eq!(decode_revision(&zero).unwrap(), 0);
    assert!(!Revision(0).is_reported());
}

#[test]
fn reset_is_the_opcode_plus_a_sealed_frame() {
    // gen2 `0x01` (base_1ce4de03.pretty.js:120-126), yc500 `0x02`
    // (ycbase_f756a515.pretty.js:416-419): both are `0xFF - opcode` at byte 7.
    head(encode_reset(Family::Gen2), &[0x01, 0, 0, 0, 0, 0, 0, 0xFE]);
    head(encode_reset(Family::Yc500), &[0x02, 0, 0, 0, 0, 0, 0, 0xFD]);
}
