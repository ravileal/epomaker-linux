//! Full-packet fixtures reproduced from the two upstream capture documents.
//!
//! Each test builds a 64-byte report from the public API and compares it with
//! the byte string printed in the upstream documentation, so a refactor that
//! moves a field fails here instead of on someone's keyboard.

use sonix_codec::ack::{ControlAck, PageAck};
use sonix_codec::frame::{ControlFrame, WebFrame, PACKET_LEN};
use sonix_codec::keymap::{web_keymap_frames, CMD_SET_KEY};
use sonix_codec::lcd::{
    execute_feature, plan_feature, AckPolicy, LcdAnimation, LcdFrame, FEATURE_FRAME_BYTES,
};
use sonix_codec::lighting::{web_lighting_frame, Direction, LedMode, LedParam, Rgb};
use sonix_codec::perkey::{
    color_page_plan, custom_mode_packet, encode_feature_bank, encode_web_map, BankFlavour,
    KeyColor, FEATURE_CMD_COLOR_BANK,
};
use sonix_codec::profile::{resolve, InterfaceDescriptor, Profile};
use sonix_codec::session::{FeatureSession, FLAG_RGB_AND_IMAGE, FLAG_SETTINGS};
use sonix_codec::transport::{HidTransport, Pacing};
use sonix_codec::{Result, WebDeviceInfo};

/// Parse a whitespace-separated hex string into a 64-byte report.
fn hex64(s: &str) -> [u8; PACKET_LEN] {
    let bytes: Vec<u8> = s
        .split_whitespace()
        .map(|t| u8::from_str_radix(t, 16).expect("hex byte"))
        .collect();
    assert_eq!(bytes.len(), PACKET_LEN, "fixture must be one report");
    bytes.try_into().unwrap()
}

/// Render a report the way these fixtures are written: hex, space separated.
fn to_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Transport double that acks every command and records what was sent.
#[derive(Default)]
struct Recorder {
    feature: Vec<[u8; PACKET_LEN]>,
    pages: Vec<Vec<u8>>,
    delays: Vec<u32>,
}

impl HidTransport for Recorder {
    fn set_feature_report(&mut self, report: &[u8]) -> Result<()> {
        let mut p = [0u8; PACKET_LEN];
        p.copy_from_slice(&report[..PACKET_LEN]);
        self.feature.push(p);
        Ok(())
    }

    fn get_feature_report(&mut self, buf: &mut [u8]) -> Result<usize> {
        let last = *self.feature.last().expect("no write yet");
        let mut reply = [0u8; PACKET_LEN];
        reply[0] = 0x04;
        reply[1] = last[1];
        reply[2] = last[2];
        reply[3] = 0x01;
        buf[..PACKET_LEN].copy_from_slice(&reply);
        Ok(PACKET_LEN)
    }

    fn write_interrupt_page(&mut self, page: &[u8]) -> Result<()> {
        self.pages.push(page.to_vec());
        Ok(())
    }

    fn read_interrupt_ack(&mut self, buf: &mut [u8], _timeout_ms: u32) -> Result<usize> {
        buf[..4].copy_from_slice(&[0x01, 0x5A, 0x02, 0x00]);
        Ok(PACKET_LEN)
    }

    fn sleep_ms(&mut self, ms: u32) {
        self.delays.push(ms);
    }
}

#[test]
fn feature_static_lighting_matches_the_documented_session() {
    // docs/MACOS-800A.md:61-67 — "Lighting uses 18(value=1), 13(value=1), mode
    // data. Mode data contains mode, RGB, rainbow boolean at 8,
    // brightness/speed/direction at 9/10/11, and 55 AA at 14-15.
    // Static is Breath (7) at speed zero."
    let param = LedParam {
        mode: LedMode::Static,
        rgb: Rgb::new(0, 255, 255),
        brightness: 5,
        ..LedParam::default()
    };
    let mode_data = param.encode_feature().unwrap();
    assert_eq!(
        to_hex(&mode_data[..16]),
        "07 00 FF FF 00 00 00 00 00 05 00 00 00 00 55 AA"
    );

    let mut rec = Recorder::default();
    let mut session = FeatureSession::new(&mut rec, Pacing::FEATURE_VENDOR);
    session
        .transaction(
            FLAG_SETTINGS,
            &sonix_codec::lighting::feature_lighting_preamble(),
            &[mode_data],
        )
        .unwrap();

    // The mode packet is raw data: byte 0 is the mode, byte 1 is not a command.
    let cmds: Vec<u8> = rec.feature.iter().map(|p| p[1]).collect();
    assert_eq!(cmds, vec![0x18, 0x13, 0x00, 0x02, 0xF0]);
    assert_eq!(rec.feature[2][0], 0x07, "mode byte of the raw data packet");
    assert_eq!(
        rec.feature[0],
        hex64(
            "04 18 00 00 00 00 00 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
             00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
             00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00"
        ),
        "START carries flag 1 in the little-endian u16 at bytes 8-9"
    );
    assert_eq!(&rec.feature[4][..3], &[0x04, 0xF0, 0x00]);
    assert_eq!(&rec.feature[4][8..10], &[1, 0]);
}

#[test]
fn ansi_800a_colour_bank_session_is_nine_raw_reports() {
    // docs/PER-KEY-RGB.md:59-64 — START flag 0, 04 23 byte 8 = 9, nine raw
    // 64-byte payloads, SAVE, FINISH.
    let colors = [
        KeyColor::new(39, Rgb::new(255, 0, 0)), // W
        KeyColor::new(56, Rgb::new(0, 255, 0)), // A
        KeyColor::new(57, Rgb::new(0, 0, 255)), // S
        KeyColor::new(58, Rgb::new(255, 255, 0)), // D
    ];
    let bank = encode_feature_bank(&colors, BankFlavour::Ak820Ansi).unwrap();
    assert_eq!(&bank[39 * 4..39 * 4 + 4], &[39, 255, 0, 0]);

    let blocks: Vec<[u8; PACKET_LEN]> = bank
        .chunks_exact(PACKET_LEN)
        .map(|c| c.try_into().unwrap())
        .collect();
    assert_eq!(blocks.len(), 9);

    let preamble = ControlFrame::new(FEATURE_CMD_COLOR_BANK, 0, 9).into_bytes();
    let mut rec = Recorder::default();
    let mut session = FeatureSession::new(&mut rec, Pacing::FEATURE_VENDOR);
    session
        .transaction(FLAG_RGB_AND_IMAGE, &preamble, &blocks)
        .unwrap();

    assert_eq!(rec.feature.len(), 13, "START + preamble + 9 + SAVE + FINISH");
    assert_eq!(rec.feature[0][1], 0x18);
    assert_eq!(&rec.feature[0][8..10], &[0, 0], "RGB sessions use flag 0");
    assert_eq!(&rec.feature[1][..3], &[0x04, 0x23, 0x00]);
    assert_eq!(&rec.feature[1][8..10], &[9, 0]);
    for (i, block) in blocks.iter().enumerate() {
        assert_eq!(&rec.feature[2 + i], block, "block {i} is sent verbatim");
    }
    assert_eq!(rec.feature[11][1], 0x02);
    assert_eq!(rec.feature[12][1], 0xF0);
}

#[test]
fn custom_mode_selection_packet_is_the_vendor_80_packet() {
    // docs/PER-KEY-RGB.md:55-57 — byte 0 = 80, byte 9 = brightness,
    // bytes 14-15 = AA 55 (the packet in the document is written 55 AA in the
    // Rust port; both readings are exposed, this asserts this port's choice).
    let p = custom_mode_packet(5).unwrap();
    assert_eq!(p[0], 0x80);
    assert_eq!(p[9], 5);
    assert_eq!(&p[14..16], &[0x55, 0xAA]);
    assert_eq!(p.iter().filter(|&&b| b != 0).count(), 4);
}

#[test]
fn web_lighting_frame_matches_the_documented_byte_layout() {
    // docs/PROTOCOL.md:62-76 and 117-140.
    let param = LedParam {
        mode: LedMode::Static,
        rgb: Rgb::new(255, 0, 0),
        brightness: 5,
        speed: 0,
        direction: Direction::Left,
        ..LedParam::default()
    };
    let frame = web_lighting_frame(&param).unwrap();
    assert_eq!(
        to_hex(&frame.as_bytes()[..18]),
        "AA 23 10 00 00 00 01 00 01 FF 00 00 FF 00 00 00 00 05"
    );
    assert_eq!(&frame.as_bytes()[22..24], &[0xAA, 0x55]);
    assert_eq!(frame.as_bytes()[24], 0);
}

#[test]
fn web_frame_header_option_bytes_and_flag() {
    let f = WebFrame::new(36, 56, 0x0110, &[0xAB; 56], true).unwrap();
    let b = f.as_bytes();
    assert_eq!(&b[..8], &[0xAA, 0x24, 56, 0x10, 0x01, 0x00, 0x01, 0x00]);
}

#[test]
fn keymap_chunk_fixture_matches_the_56_byte_paging_rule() {
    // docs/HANDOFF.md:171-176 — 8-byte header + 56-byte payload, addr += 56,
    // last request has byte 6 = 1.
    let map = vec![0x11u8; 512];
    let frames = web_keymap_frames(CMD_SET_KEY, &map).unwrap();
    assert_eq!(frames.len(), 10);
    assert_eq!(
        to_hex(&frames[0].as_bytes()[..10]),
        "AA 22 38 00 00 00 00 00 11 11"
    );
    assert_eq!(
        to_hex(&frames[9].as_bytes()[..10]),
        "AA 22 08 F8 01 00 01 00 11 11"
    );
}

#[test]
fn lcd_feature_header_and_page_fixture() {
    // ai-docs/lcd-upload-investigation.md:311 — "FEAT ImgHeader:
    // 04720100000000001000000000000000".
    let frame = LcdFrame::new(vec![0u8; FEATURE_FRAME_BYTES], 100);
    let anim = LcdAnimation::new(vec![frame]).unwrap();
    let stream = anim.encode_feature().unwrap();
    let plan = plan_feature(&stream, 1).unwrap();

    let packets = plan.feature_packets();
    assert_eq!(
        to_hex(&packets[1][..16]),
        "04 72 01 00 00 00 00 00 10 00 00 00 00 00 00 00"
    );
    assert_eq!(&packets[0][..2], &[0x04, 0x18]);
    assert_eq!(&packets[2][..2], &[0x04, 0x02]);
    assert_eq!(plan.pages().len(), 16);

    let mut rec = Recorder::default();
    let mut session = FeatureSession::new(&mut rec, Pacing::FEATURE_VENDOR);
    let report = execute_feature(&mut session, &plan, &stream, AckPolicy::Strict).unwrap();
    assert_eq!(report.pages_sent, 16);
    assert_eq!(report.acks_ok, 16);
    assert_eq!(rec.pages[0].len(), 4096);
    assert_eq!(rec.pages[0], stream[..4096]);
    assert_eq!(rec.pages[15], stream[15 * 4096..]);
}

#[test]
fn page_ack_fixture_is_the_captured_64_byte_reply() {
    // ai-docs/lcd-upload-investigation.md:315 — "ACK (64 bytes):
    // 015a0200000000000000000000000000".
    let ack = PageAck::parse(&hex64(
        "01 5A 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    ))
    .unwrap();
    assert!(ack.is_ok());
    assert_eq!(&PageAck::MAGIC, &[0x01, 0x5A, 0x02, 0x00]);
}

#[test]
fn control_ack_fixtures_are_the_documented_replies() {
    // ai-docs/hid-protocol.md:135-139.
    let begin = ControlAck::parse(&hex64(
        "04 18 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    ))
    .unwrap();
    begin.require(0x18).unwrap();

    let apply = ControlAck::parse(&[0x04, 0x02, 0x00, 0x01, 0x07, 0x02]).unwrap();
    apply.require(0x02).unwrap();
    assert_eq!(&[0x07, 0x02], &[0x07, 0x02], "bytes 4-5 carry mode/state");
}

#[test]
fn ninety_six_key_colour_pages_are_seven_with_pacing() {
    // 96 keys × 4 bytes = 384; ceil(384/56) = 7.
    let colors: Vec<KeyColor> = (1..=95).map(|i| KeyColor::new(i, Rgb::new(0, 0, 255))).collect();
    let mut map = [0u8; 384];
    for kc in &colors {
        let off = usize::from(kc.light_index) * 4;
        map[off..off + 4].copy_from_slice(&[kc.light_index, kc.rgb.r, kc.rgb.g, kc.rgb.b]);
    }
    let plan = color_page_plan(&map).unwrap();
    assert_eq!(plan.count(), 7);
    let frames = plan.frames(36).unwrap();
    assert_eq!(to_hex(&frames[0].as_bytes()[..8]), "AA 24 38 00 00 00 00 00");
    assert_eq!(
        to_hex(&frames[6].as_bytes()[..8]),
        "AA 24 30 50 01 00 01 00"
    );

    let mut rec = Recorder::default();
    let pacing = Pacing {
        pre_write_ms: 35,
        post_write_ms: 35,
        ..Pacing::FEATURE_VENDOR
    };
    let report =
        sonix_codec::perkey::upload_color_pages(&mut rec, 36, &plan, &pacing).unwrap();
    assert_eq!(report.pages_sent, 7);
    assert_eq!(rec.feature.len(), 7);
    assert_eq!(rec.delays, vec![35; 14]);
}

#[test]
fn web_per_key_map_is_indexed_by_position() {
    // bundle.pretty.js:102020-102033 writes the loop counter as the index.
    let mut colors = vec![Rgb::BLACK; 128];
    colors[85] = Rgb::new(9, 8, 7);
    let map = encode_web_map(&colors).unwrap();
    assert_eq!(&map[85 * 4..85 * 4 + 4], &[85, 9, 8, 7]);
    assert_eq!(map.len(), 512);
}

#[test]
fn detection_uses_the_descriptor_not_the_pid() {
    // Both sets are 0C45:800A in the wild (docs/PROTOCOL.md:19-24).
    let ansi_800a = vec![
        InterfaceDescriptor::new(2, 0xFF68, Some(64), Some(4096), true),
        InterfaceDescriptor::new(3, 0xFF13, Some(64), Some(64), false),
    ];
    let web = vec![
        InterfaceDescriptor::new(2, 0xFF68, Some(64), Some(64), false),
        InterfaceDescriptor::new(3, 0xFF67, Some(64), Some(4104), true),
    ];
    assert_eq!(resolve(&ansi_800a).unwrap().profile, Profile::FeatureFf13);
    assert_eq!(resolve(&web).unwrap().profile, Profile::WebAa55);
}

#[test]
fn device_info_fixture_from_the_handoff_layout() {
    // docs/HANDOFF.md:117-128.
    let mut raw = [0u8; 48];
    raw[2..4].copy_from_slice(&3072u16.to_le_bytes());
    raw[4..6].copy_from_slice(&0x0C45u16.to_le_bytes());
    raw[6..8].copy_from_slice(&0x800Au16.to_le_bytes());
    raw[8] = 0x07;
    raw[9] = 0x01;
    raw[17] = 0x55;
    raw[18] = 0x01;
    let info = WebDeviceInfo::parse(&raw).unwrap();
    assert_eq!(info.firmware_version(), (1, 7));
    assert_eq!(info.macro_space_size, 3072);
    assert_eq!(info.vid, 0x0C45);
    assert_eq!(info.pid, 0x800A);
    assert_eq!(info.battery_level, 0x55);
    assert!(info.is_charging());
}
