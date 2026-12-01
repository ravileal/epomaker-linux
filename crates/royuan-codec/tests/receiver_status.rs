//! Receiver status and relay frame fixtures.
//!
//! `00 5c 00 01 01 01 01 00 00` is the byte string recorded in `docs/RE-MAP.md`
//! for `epomaker status 3151 5038` on this machine: battery 92, the receiver
//! accepting a command, target = keyboard, neither device linked.

use royuan_codec::opcodes::RelayTarget;
use royuan_codec::receiver::{self, ReceiverStatus};
use royuan_codec::Error;

#[test]
fn the_recorded_status_frame_decodes_to_battery_ninety_two() {
    let reply = [0x00, 0x5C, 0x00, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00];
    let status = ReceiverStatus::decode(&reply).unwrap();
    assert_eq!(status.keyboard_battery, 92);
    assert!(!status.reply_pending);
    assert_eq!(status.mouse_battery, 0);
    assert!(!status.keyboard_online, "byte 3 is 1, so the keyboard is offline");
    assert!(!status.mouse_online);
    assert!(status.accepts_relay);
    assert_eq!(status.target, Some(RelayTarget::Keyboard));
    assert!(!status.rf_boot);
    assert_eq!(status.raw, reply);
    assert!(status.ready_to_send());
    assert!(!status.reply_waiting());
}

#[test]
fn a_linked_board_flips_only_the_online_and_pending_bytes() {
    let reply = [0x01, 0x5C, 0x32, 0x00, 0x00, 0x01, 0x03, 0x01, 0x01];
    let status = ReceiverStatus::decode(&reply).unwrap();
    assert!(status.reply_pending);
    assert!(status.reply_waiting());
    assert_eq!(status.keyboard_battery, 92);
    assert_eq!(status.mouse_battery, 50);
    assert!(status.keyboard_online);
    assert!(status.mouse_online);
    assert_eq!(status.target, Some(RelayTarget::Both));
    assert!(status.rf_boot);
}

#[test]
fn a_target_byte_of_zero_names_no_device() {
    let status = ReceiverStatus::decode(&[0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(status.target, None);
    assert!(status.keyboard_online);
}

#[test]
fn a_short_status_frame_is_refused() {
    assert!(matches!(
        ReceiverStatus::decode(&[0x00, 0x5C, 0x00]),
        Err(Error::ReportLength(3))
    ));
}

#[test]
fn the_relay_request_frames_match_the_documented_bytes() {
    let status = receiver::status_request();
    assert_eq!(&status[..8], &[0xF7, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08]);
    assert!(status[8..].iter().all(|b| *b == 0));

    let select = receiver::select_target(RelayTarget::Keyboard);
    assert_eq!(&select[..8], &[0xF6, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF]);
    assert_eq!(receiver::select_target(RelayTarget::Mouse)[1], 5);
    assert_eq!(receiver::select_target(RelayTarget::Both)[1], 13);

    let release = receiver::release();
    assert_eq!(&release[..8], &[0xFC, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03]);
}
