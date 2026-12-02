//! The panel layout is pinned to a fixed snapshot of known values.
//!
//! The expected 64 bytes are written out literally, derived from the layout in
//! `re/analysis/feature-audit/vendor-services.md` and
//! `crates/sonix-codec/src/screen.rs`, not from this crate's encoder. If the
//! encoder and the snapshot ever disagree, one of them has drifted; the test
//! names the first differing byte instead of printing two hex blobs.
//!
//! The values are one real capture from this machine (see
//! `tests/data/capture-2026-12-02.json`), so the same frame is asserted twice
//! from two directions: literal bytes here, replayed metrics there.

use epomaker_sensors::frame::{checksum, gib, Panel, CMD_SET_OLED_OPTION, PACKET_LEN};

/// bytes 0..=21 of the reference frame, everything after is zero padding.
const REFERENCE_HEAD: [u8; 22] = [
    0x22, // command
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // reserved
    0xDD, // 0xFF - 0x22
    0x2B, 0x00, // disk available = 43 GiB
    0x2B, 0x01, // disk total = 299 GiB
    0x09, 0x00, // RAM used = 9 GiB
    0x1F, 0x00, // RAM total = 31 GiB
    0x0F, // CPU 15 %
    0x35, // CPU 53 °C
    0x09, 0x00, // network out = 9 GiB
    0x1D, 0x00, // network in = 29 GiB
];

fn reference_panel() -> Panel {
    Panel {
        disk_available_gb: 43,
        disk_total_gb: 299,
        mem_used_gb: 9,
        mem_total_gb: 31,
        cpu_usage_percent: 15,
        cpu_temperature_c: 53,
        net_up_gb: 9,
        net_down_gb: 29,
    }
}

#[test]
fn snapshot_frame_is_byte_exact() {
    let packet = reference_panel().encode();
    assert_eq!(packet.len(), PACKET_LEN);
    assert_eq!(packet[0], CMD_SET_OLED_OPTION);
    for (index, expected) in REFERENCE_HEAD.iter().enumerate() {
        assert_eq!(
            packet[index], *expected,
            "byte {index}: expected 0x{expected:02X}, got 0x{:02X}",
            packet[index]
        );
    }
    assert!(
        packet[22..].iter().all(|b| *b == 0),
        "payload padding must be zero: {:?}",
        &packet[22..]
    );
}

#[test]
fn snapshot_hex_round_trips_through_the_public_api() {
    let panel = reference_panel();
    let mut expected = String::from("22000000000000dd2b002b0109001f000f3509001d00");
    expected.push_str(&"00".repeat(PACKET_LEN - REFERENCE_HEAD.len()));
    assert_eq!(panel.encode_hex(), expected);
    assert_eq!(Panel::decode(&panel.encode()).unwrap(), panel);
}

#[test]
fn checksum_covers_the_seven_header_bytes_only() {
    let mut frame = reference_panel().encode();
    assert_eq!(frame[7], checksum(&frame[..7]));
    assert_eq!(frame[7], 0xFFu8.wrapping_sub(0x22));
    // The vendor checksum stops at byte 6, so a payload byte survives decode
    // unchanged: that asymmetry is theirs, and the test pins it.
    frame[16] = 16;
    assert_eq!(Panel::decode(&frame).unwrap().cpu_usage_percent, 16);
    // A header byte is caught.
    frame[16] = 15;
    frame[1] = 1;
    assert!(matches!(
        Panel::decode(&frame),
        Err(epomaker_sensors::frame::FrameError::Checksum { .. })
    ));
}

#[test]
fn all_zero_payload_still_has_the_command_checksum() {
    let frame = Panel::default().encode();
    assert_eq!(frame[0], 0x22);
    assert_eq!(frame[7], 0xDD);
    assert_eq!(Panel::decode(&frame).unwrap(), Panel::default());
}

#[test]
fn command_and_length_are_validated() {
    let frame = reference_panel().encode();
    assert!(Panel::decode(&[0u8; 63]).is_err());
    let mut wrong = frame;
    wrong[0] = 0x25;
    assert!(Panel::decode(&wrong).is_err());
}

#[test]
fn gib_rounds_half_up_like_the_vendor() {
    assert_eq!(gib(0), 0);
    // Just under one GiB still rounds up to 1: `Math.round(0.9999…)` is 1.
    assert_eq!(gib(1024 * 1024 * 1024 - 1), 1);
    // Exactly half rounds up; one byte below half rounds down.
    assert_eq!(gib(1024 * 1024 * 1024 / 2), 1);
    assert_eq!(gib(1024 * 1024 * 1024 / 2 - 1), 0);
    assert_eq!(gib(299 * 1024 * 1024 * 1024), 299);
    // 64 TiB stays inside u16 and saturates beyond it.
    assert_eq!(gib(u64::MAX), u16::MAX);
}

#[test]
fn bytes_above_the_field_width_saturate_instead_of_wrapping() {
    let panel = Panel {
        disk_total_gb: u16::MAX,
        ..Panel::default()
    };
    let decoded = Panel::decode(&panel.encode()).unwrap();
    assert_eq!(decoded.disk_total_gb, u16::MAX);
}
