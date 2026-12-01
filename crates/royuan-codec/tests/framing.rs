//! Framing: the two checksum positions and the padded report.

use royuan_codec::frame::{self, ChecksumSlot};
use royuan_codec::{checksum_bit7, checksum_bit8, Error, REPORT_LEN};

#[test]
fn bit7_covers_seven_bytes_and_bit8_eight() {
    let mut report = [0u8; REPORT_LEN];
    report[0] = 0x8F;
    report[1] = 0x11;
    report[7] = 0x01; // sits inside the Bit8 sum, outside the Bit7 sum

    assert_eq!(checksum_bit7(&report), 0xFF - ((0x8F + 0x11) & 0xFF));
    assert_eq!(
        checksum_bit8(&report),
        0xFF - ((0x8F + 0x11 + 0x01) & 0xFF)
    );
}

#[test]
fn sealing_writes_the_checksum_into_its_own_byte() {
    let report = frame::frame_with(0x8F, &[]);
    let sealed = frame::seal(report, ChecksumSlot::Byte7);
    assert_eq!(sealed[7], 0xFF - 0x8F);
    assert!(frame::verify(&sealed, ChecksumSlot::Byte7).is_ok());

    let sealed8 = frame::seal(report, ChecksumSlot::Byte8);
    assert_eq!(sealed8[8], 0xFF - 0x8F);
    assert!(frame::verify(&sealed8, ChecksumSlot::Byte8).is_ok());
}

#[test]
fn an_unsealed_frame_fails_verification_when_the_sum_is_nonzero() {
    let report = frame::frame_with(0x07, &[1, 2, 3]);
    assert!(matches!(
        frame::verify(&report, ChecksumSlot::Byte7),
        Err(Error::Checksum { .. })
    ));
}

#[test]
fn a_short_report_is_refused_by_name() {
    assert!(matches!(
        frame::verify(&[0u8; 10], ChecksumSlot::Byte7),
        Err(Error::ReportLength(10))
    ));
    assert!(matches!(
        frame::expect(&[0u8; 10], 0x8F),
        Err(Error::ReportLength(10))
    ));
}

#[test]
fn expect_reports_the_opcode_it_actually_saw() {
    let mut report = [0u8; REPORT_LEN];
    report[0] = 0x87;
    match frame::expect(&report, 0x8F) {
        Err(Error::Opcode { got, expected }) => {
            assert_eq!(got, 0x87);
            assert_eq!(expected, 0x8F);
        }
        other => panic!("expected an opcode error, got {other:?}"),
    }
}

#[test]
fn placing_a_payload_past_the_end_is_refused() {
    let mut report = [0u8; REPORT_LEN];
    assert!(frame::place_payload(&mut report, 60, &[0u8; 8]).is_err());
}
