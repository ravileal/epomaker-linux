//! Family-B fixtures: whole packets and whole sessions for the `04 11`/`04 27`
//! key map, the `04 19`/`04 15` macro path, the `04 17` sleep timer and the
//! `04 28` clock.
//!
//! Every byte string below is copied from one of the two upstream documents
//! (file and line named at the assertion), so a refactor that moves a field
//! fails here instead of on somebody's keyboard.

use sonix_codec::feature_keymap::{
    decode_remap_table, encode_remap_table, remap_blocks, FeatureKeyAction, RemapLayer,
    FEATURE_REMAP_BYTES, KEY_CAPS,
};
use sonix_codec::feature_macro::{
    decode_macros, encode_macros, macro_data_header, macro_init_packet, macro_packets, Macro,
    MacroStep, MouseButton,
};
use sonix_codec::feature_settings::{
    clock_data_packet, clock_preamble, parse_commit_state, sleep_data_packet, sleep_preamble,
    Clock, CommitState, FEATURE_DEVICE_INFO_SUPPORTED,
};
use sonix_codec::frame::{ControlFrame, PACKET_LEN};
use sonix_codec::session::{FeatureSession, FLAG_SETTINGS};
use sonix_codec::transport::{HidTransport, Pacing};
use sonix_codec::Result;

/// Parse a whitespace-separated hex string into a 64-byte report.
fn hex64(s: &str) -> [u8; PACKET_LEN] {
    let bytes: Vec<u8> = s
        .split_whitespace()
        .map(|t| u8::from_str_radix(t, 16).expect("hex byte"))
        .collect();
    assert_eq!(bytes.len(), PACKET_LEN, "fixture must be one report");
    bytes.try_into().unwrap()
}

/// Render bytes the way these fixtures are written.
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

    fn sleep_ms(&mut self, ms: u32) {
        self.delays.push(ms);
    }
}

#[test]
fn remap_init_packets_are_the_documented_64_bytes() {
    // "Step 2: 04 11 00 00 00 00 00 00 09 00 ... (init, 64 bytes)"
    // (ai-docs/key-remap-protocol.md:261)
    assert_eq!(
        to_hex(&RemapLayer::Base.init_packet()),
        "04 11 00 00 00 00 00 00 09 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00"
    );
    // Same shape, Fn-layer command byte 0x27 (key-remap-protocol.md:42).
    assert_eq!(
        to_hex(&RemapLayer::Fn.init_packet()),
        "04 27 00 00 00 00 00 00 09 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00"
    );
}

#[test]
fn caps_lock_to_left_ctrl_reproduces_the_documented_window() {
    // "Remapping CapsLock (key_index=55) to Left Ctrl on the normal layer …
    //  At offset 220 (55*4): 02 01 00 00
    //  Last 2 bytes (574-575): AA 55"
    // (ai-docs/key-remap-protocol.md:256-274)
    let table = encode_remap_table(&[(55, FeatureKeyAction::modifier(0xE0).unwrap())]).unwrap();
    assert_eq!(table.len(), FEATURE_REMAP_BYTES);
    assert_eq!(
        to_hex(&table[216..232]),
        "00 00 00 00 02 01 00 00 00 00 00 00 00 00 00 00"
    );
    assert_eq!(to_hex(&table[574..]), "AA 55");

    // "Packet 1: bytes 0-63 (slots 0-15) … Packet 4 covers slots 48-63",
    // so the slot lands 28 bytes into packet index 3.
    let blocks = remap_blocks(&table);
    assert_eq!(blocks.len(), 9);
    assert_eq!(to_hex(&blocks[3][28..32]), "02 01 00 00");
    assert!(blocks[..3].iter().all(|b| b.iter().all(|x| *x == 0)));
    assert_eq!(to_hex(&blocks[8][62..]), "AA 55");
}

#[test]
fn caps_lock_to_a_is_02_00_04_00() {
    // "CapsLock -> A: 02 00 04 00" (ai-docs/key-remap-protocol.md:148)
    let table = encode_remap_table(&[(55, FeatureKeyAction::key(0x04))]).unwrap();
    assert_eq!(to_hex(&table[220..224]), "02 00 04 00");
}

#[test]
fn a_full_key_map_session_sends_init_nine_blocks_commit_finish() {
    // Sequence: 04 18, 04 11, 576 bytes (9 packets), 04 02, 04 F0
    // (ai-docs/key-remap-protocol.md:28-36).
    let entries: Vec<(u8, FeatureKeyAction)> = KEY_CAPS
        .iter()
        .filter(|k| matches!(k.name, "CapsLock" | "W" | "A" | "S" | "D"))
        .map(|k| (k.key_index, FeatureKeyAction::key(k.usage)))
        .collect();
    let table = encode_remap_table(&entries).unwrap();
    let blocks = remap_blocks(&table);

    let mut rec = Recorder::default();
    let mut session = FeatureSession::new(&mut rec, Pacing::FEATURE_VENDOR);
    session
        .transaction(FLAG_SETTINGS, &RemapLayer::Base.init_packet(), &blocks)
        .unwrap();

    let cmds: Vec<u8> = rec.feature.iter().map(|p| p[1]).collect();
    assert_eq!(
        cmds,
        vec![0x18, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xF0],
        "START, remap init, nine raw reports, COMMIT, FINISH"
    );
    // The nine raw reports carry no header: byte 0 of block 0 is slot 0.
    assert_eq!(rec.feature[2][0], 0x00);
    // Every exchange is paced 35 ms before and 50 ms after.
    assert_eq!(rec.delays.len(), 13 * 2);
    assert!(rec.delays.chunks(2).all(|w| w == [35, 50]));

    // W (39), A (56), S (57), D (58) are in the table at index × 4.
    let decoded = decode_remap_table(&table).unwrap();
    assert!(decoded.contains(&(39, FeatureKeyAction::key(0x1A))));
    assert!(decoded.contains(&(56, FeatureKeyAction::key(0x04))));
}

#[test]
fn fn_layer_session_only_differs_by_the_command_byte() {
    let entries = [(55, FeatureKeyAction::Consumer { usage: 0xE9 })];
    let table = encode_remap_table(&entries).unwrap();
    let blocks = remap_blocks(&table);

    let mut rec = Recorder::default();
    let mut session = FeatureSession::new(&mut rec, Pacing::FEATURE_VENDOR);
    session
        .transaction(FLAG_SETTINGS, &RemapLayer::Fn.init_packet(), &blocks)
        .unwrap();
    let cmds: Vec<u8> = rec.feature.iter().map(|p| p[1]).collect();
    assert_eq!(cmds[1], 0x27);
    assert_eq!(rec.feature[1][8], 0x09);
    assert_eq!(to_hex(&rec.feature[5][28..32]), "03 E9 00 00");
}

#[test]
fn macro_session_matches_the_documented_packet_order() {
    // 04 19, 04 15 (byte 8 = packet count), N × 64, 04 02
    // (ai-docs/macro-protocol.md:150-163).
    let macros = [
        Macro::new(vec![MacroStep::KeyDown(0x04), MacroStep::KeyUp(0x04)]),
        Macro::default(),
    ];
    let buf = encode_macros(&macros).unwrap();
    let packets = macro_packets(&buf).unwrap();
    assert_eq!(packets.len(), 7);

    assert_eq!(
        to_hex(&macro_init_packet()[..9]),
        "04 19 00 00 00 00 00 00 00"
    );
    assert_eq!(
        to_hex(&macro_data_header(packets.len() as u8)[..9]),
        "04 15 00 00 00 00 00 00 07",
        "packet count at byte 8"
    );

    let mut rec = Recorder::default();
    let mut session = FeatureSession::new(&mut rec, Pacing::FEATURE_VENDOR);
    let mut data = vec![macro_data_header(packets.len() as u8)];
    data.extend_from_slice(&packets);
    session
        .transaction(
            FLAG_SETTINGS,
            &ControlFrame::new(0x19, 0, 0).into_bytes(),
            &data,
        )
        .unwrap();

    let cmds: Vec<u8> = rec.feature.iter().map(|p| p[1]).collect();
    assert_eq!(
        cmds.len(),
        1 + 1 + 1 + 7 + 2,
        "START, init, header, 7 data, COMMIT, FINISH"
    );
    assert_eq!(cmds[..3], [0x18, 0x19, 0x15]);
    assert_eq!(cmds[10], 0x02);
    assert_eq!(cmds[11], 0xF0);
}

#[test]
fn macro_buffer_reproduces_the_documented_bytes() {
    // (ai-docs/macro-protocol.md:284-298)
    let macros = [
        Macro::new(vec![MacroStep::KeyDown(0x04), MacroStep::KeyUp(0x04)]),
        Macro::default(),
    ];
    let buf = encode_macros(&macros).unwrap();
    assert_eq!(to_hex(&buf[..8]), "90 01 00 00 FF FF FF FF");
    assert_eq!(
        to_hex(&buf[400..416]),
        "02 00 00 00 00 00 00 00 00 00 04 B0 00 00 04 30"
    );
    assert_eq!(to_hex(&buf[446..]), "55 AA");
    assert_eq!(decode_macros(&buf).unwrap()[0], macros[0]);
}

#[test]
fn mouse_macro_uses_the_wire_codes_not_the_database_order() {
    // Left 01, right 04, middle 02 (ai-docs/macro-protocol.md:246-253).
    let macros = [Macro::new(vec![
        MacroStep::MouseDown(MouseButton::Right),
        MacroStep::MouseUp(MouseButton::Right),
        MacroStep::Delay(120),
    ])];
    let buf = encode_macros(&macros).unwrap();
    assert_eq!(to_hex(&buf[408..416]), "00 00 04 90 00 00 04 10");
    assert_eq!(to_hex(&buf[416..420]), "78 00 00 50");
}

#[test]
fn sleep_session_is_start_function_step_commit_finish() {
    // "Sleep uses 18, 17(sub=1,value=1), then data with its step at 8 and
    //  AA 55 at 62-63." (docs/MACOS-800A.md:64-67)
    assert_eq!(
        to_hex(&sleep_preamble()[..10]),
        "04 17 01 00 00 00 00 00 01 00"
    );
    let data = sleep_data_packet(5).unwrap();
    assert_eq!(data[8], 2);
    assert_eq!(to_hex(&data[62..]), "AA 55");
    assert!(data[..8].iter().all(|b| *b == 0));
    assert!(data[9..62].iter().all(|b| *b == 0));

    let mut rec = Recorder::default();
    let mut session = FeatureSession::new(&mut rec, Pacing::FEATURE_VENDOR);
    session
        .transaction(FLAG_SETTINGS, &sleep_preamble(), &[data])
        .unwrap();
    let cmds: Vec<u8> = rec.feature.iter().map(|p| p[1]).collect();
    assert_eq!(cmds, vec![0x18, 0x17, 0x00, 0x02, 0xF0]);
    assert_eq!(rec.feature[1][2], 0x01, "subcommand 1");
    assert_eq!(&rec.feature[1][8..10], &[0x01, 0x00], "value 1");
}

#[test]
fn clock_packet_is_00_01_5a_followed_by_binary_date_and_time() {
    // "Offset 0 (zero) 0x00 | 1 profile 1 | 2 magic 0x5A | 3 year % 2000 |
    //  4 month | 5 day | 6 hour | 7 minute | 8 second | 9 unused |
    //  10 day_of_week | 62-63 trailer" (ai-docs/hid-protocol.md:604-621)
    let clock = Clock::new(2026, 11, 30, 14, 5, 9).unwrap();
    let packet = clock_data_packet(&clock).unwrap();
    assert_eq!(
        to_hex(&packet[..12]),
        "00 01 5A 1A 0B 1E 0E 05 09 00 01 00",
        "1A = 26 for 2026, Monday = 1"
    );
    assert_eq!(to_hex(&packet[62..]), "AA 55");
    assert!(packet[12..62].iter().all(|b| *b == 0));

    assert_eq!(
        to_hex(&clock_preamble()[..10]),
        "04 28 00 00 00 00 00 00 01 00"
    );
}

#[test]
fn clock_session_has_no_finish_step_in_the_reference_implementation() {
    // "Sequence (all steps use readback, no finalize 04 F0)"
    // (ai-docs/hid-protocol.md:593-600).
    let clock = Clock::new(2026, 1, 2, 3, 4, 5).unwrap();
    let data = clock_data_packet(&clock).unwrap();
    let mut rec = Recorder::default();
    let mut session = FeatureSession::new(&mut rec, Pacing::FEATURE_VENDOR);
    session.start(FLAG_SETTINGS).unwrap();
    session.preamble(&clock_preamble()).unwrap();
    session.data(&data).unwrap();
    session.commit().unwrap();

    let cmds: Vec<u8> = rec.feature.iter().map(|p| p[1]).collect();
    // The third packet is the clock data, whose byte 1 is the profile number,
    // not a command byte.
    assert_eq!(cmds, vec![0x18, 0x28, 0x01, 0x02]);
}

#[test]
fn commit_reply_parses_to_the_documented_mode_and_state() {
    // "Response: 04 02 00 01 07 02 ... (byte[4..5] = current mode/state)"
    // (ai-docs/hid-protocol.md:139)
    let reply = hex64(
        "04 02 00 01 07 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
         00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    );
    assert_eq!(
        parse_commit_state(&reply),
        Some(CommitState { mode: 7, state: 2 })
    );
}

#[test]
fn family_b_still_has_no_device_info_query() {
    // ai-docs/hid-protocol.md:142-155 — the protocol is write-only, so the
    // flag must stay false: battery (20 01) is the only readable value.
    let info_flag = FEATURE_DEVICE_INFO_SUPPORTED;
    assert!(!info_flag);
    assert!(
        sonix_codec::device_info::decode_feature_battery(&[0, 0x20, 0x01, 0, 85])
            == sonix_codec::Battery::Percent(85)
    );
}
