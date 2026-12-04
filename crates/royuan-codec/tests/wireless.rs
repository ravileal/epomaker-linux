//! Connexion functions (`tag 0x0E`) and the wireless refusals.
//!
//! The golden file is a literal copy of the vendor's `s0` rows
//! (`re/analysis/js/index.beauty.js:9196-9205`): no test here opens HID.

use royuan_codec::{
    channel_function, decode_status, encode_channel_switch, encode_true_8k, pairing_function,
    wireless_channels, wireless_from_parts, wireless_table, ConnectionFunction, ConnectionStatus,
    Link, Pairing, WirelessError, CHANNEL_MAX, CHANNEL_MIN, CONNECTION_TAG,
};
use royuan_codec::opcodes::Family;

#[derive(serde::Deserialize)]
struct Golden {
    rows: Vec<GoldenRow>,
}

#[derive(serde::Deserialize)]
struct GoldenRow {
    name: String,
    slot: [u8; 4],
    label: String,
}

fn golden() -> Golden {
    let text = include_str!("golden/wireless.json");
    serde_json::from_str(text).expect("golden/wireless.json is valid")
}

#[test]
fn channel_one_is_valid() {
    assert_eq!(channel_function(1).unwrap(), [0x0E, 0x00, 0x00, 0x00]);
    assert_eq!(
        ConnectionFunction::Link(Link::Bluetooth { channel: 1 })
            .encode()
            .unwrap(),
        [CONNECTION_TAG, 0, 0, 0]
    );
}

#[test]
fn channel_five_is_valid() {
    assert_eq!(channel_function(5).unwrap(), [0x0E, 0x00, 0x04, 0x00]);
    assert_eq!(
        ConnectionFunction::Link(Link::Bluetooth { channel: 5 })
            .encode()
            .unwrap(),
        [CONNECTION_TAG, 0, 4, 0]
    );
}

#[test]
fn channel_zero_is_refused() {
    assert_eq!(
        channel_function(0),
        Err(WirelessError::ChannelOutOfRange { got: 0 })
    );
}

#[test]
fn channel_six_is_refused() {
    assert_eq!(
        channel_function(6),
        Err(WirelessError::ChannelOutOfRange { got: 6 })
    );
    // The ceiling is 5, not "any byte": 255 is not a Bluetooth channel either.
    assert_eq!(
        channel_function(255),
        Err(WirelessError::ChannelOutOfRange { got: 255 })
    );
}

#[test]
fn the_five_channels_are_the_five_vendor_rows() {
    let listed: Vec<u8> = wireless_channels().collect();
    assert_eq!(listed, vec![CHANNEL_MIN, 2, 3, 4, CHANNEL_MAX]);
    assert_eq!(listed.len(), 5);
}

#[test]
fn invalid_mode_is_refused() {
    assert_eq!(
        wireless_from_parts(2, 0),
        Err(WirelessError::ModeOutOfRange { got: 2 })
    );
    assert_eq!(
        wireless_from_parts(0xFF, 0),
        Err(WirelessError::ModeOutOfRange { got: 0xFF })
    );
}

#[test]
fn target_outside_the_mode_is_refused() {
    // Link mode stops at 6; 7 is not a target.
    assert_eq!(
        wireless_from_parts(0, 7),
        Err(WirelessError::TargetOutOfRange { mode: 0, got: 7 })
    );
    // Pair mode has only 0 and 1.
    assert_eq!(
        wireless_from_parts(1, 2),
        Err(WirelessError::TargetOutOfRange { mode: 1, got: 2 })
    );
}

#[test]
fn pairing_rows_are_the_two_vendor_rows() {
    assert_eq!(pairing_function(Pairing::Wireless24G), [0x0E, 1, 0, 0]);
    assert_eq!(pairing_function(Pairing::Bluetooth), [0x0E, 1, 1, 0]);
}

#[test]
fn golden_is_the_bundle_table() {
    let golden = golden();
    assert_eq!(golden.rows.len(), 10, "the vendor table has ten rows");

    let table = wireless_table();
    assert_eq!(table.len(), golden.rows.len());

    for (row, (function, slot)) in golden.rows.iter().zip(table.iter()) {
        assert_eq!(*slot, row.slot, "{}: slot bytes", row.name);
        assert_eq!(function.label(), row.label, "{}: label", row.name);
        assert_eq!(
            ConnectionFunction::decode(row.slot),
            Some(*function),
            "{}: decode round-trip",
            row.name
        );
        assert_eq!(
            function.encode().unwrap(),
            row.slot,
            "{}: encode round-trip",
            row.name
        );
    }
}

#[test]
fn decode_names_only_the_ten_rows() {
    for row in golden().rows {
        assert!(ConnectionFunction::decode(row.slot).is_some(), "{}", row.name);
    }
    // Same tag, unlisted target: preserved as unknown, never guessed.
    assert_eq!(ConnectionFunction::decode([0x0E, 0, 7, 0]), None);
    // Same tag, reserved byte non-zero.
    assert_eq!(ConnectionFunction::decode([0x0E, 0, 0, 1]), None);
    // Another tag is not a connection function.
    assert_eq!(ConnectionFunction::decode([0x0A, 1, 0, 0]), None);
}

#[test]
fn no_channel_frame_exists_on_either_family() {
    for family in [Family::Gen2, Family::Yc500] {
        let refused = encode_channel_switch(family, 3);
        assert!(matches!(
            refused,
            Err(WirelessError::NoCommand {
                command: "SET_CONNECTION_CHANNEL",
                ..
            })
        ));
        // A bad channel is still a usage error before the board refusal.
        assert_eq!(
            encode_channel_switch(family, 6),
            Err(WirelessError::ChannelOutOfRange { got: 6 })
        );
    }
}

#[test]
fn true_8k_is_mouse_only() {
    for family in [Family::Gen2, Family::Yc500] {
        let refused = encode_true_8k(family, true);
        assert!(matches!(
            refused,
            Err(WirelessError::NoCommand {
                command: "SET_24G_TRUE_8K",
                ..
            })
        ));
    }
}

#[test]
fn status_request_is_the_checksummed_identify_frame() {
    let request = royuan_codec::wireless_status_request();
    assert_eq!(request[0], 0x8F);
    assert_eq!(request[7], 0xFF - 0x8F);
}

#[test]
fn status_keeps_the_code_raw() {
    // Measured HE65 V2 reply: echo 0x8F, id 0x0D59, mode byte 0x00.
    let reply = [0x8F, 0x59, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x09, 0x04];
    let status = decode_status(&reply).unwrap();
    assert_eq!(status, ConnectionStatus { code: 0 });
    assert_eq!(status.mode_code(), 0);
    // The vendor parses this byte and never reads it again: no name is claimed.
    assert_eq!(status.label(), None);
}

#[test]
fn wireless_error_becomes_a_typed_refusal() {
    let error: royuan_codec::Error = WirelessError::ChannelOutOfRange { got: 9 }.into();
    assert!(matches!(error, royuan_codec::Error::Refused(_)));
    assert!(error.to_string().contains("1..=5"));
}
