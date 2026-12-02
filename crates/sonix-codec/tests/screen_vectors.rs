//! Byte-exact fixtures for the vendor screen command set (`0x22`, `0x25`,
//! `0x27`, `0x28`, `0x29`, `0x2B`, `0x2E`, `0xAC`, `0xAD`).
//!
//! Every expected byte below is derived from the app artifacts cited in
//! `src/screen.rs`; the checksum is the `sum_complement` the app writes at
//! byte 7 (`re/vendor/bundle.pretty.js:38522-38530`,
//! `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:1`).

use sonix_codec::feature_settings::Clock;
use sonix_codec::screen::{
    brightness_packet, checksum, clear_screen_packet, clock_packet, decode_clock_packet,
    decode_image_chunk, decode_language_packet, decode_version, effect_packet, effect_query_packet,
    language_packet, ClearAck, PixelFormat, ScreenFrame, ScreenImage, ScreenLanguage, ScreenPanel,
    SystemInfo,
};
use sonix_codec::Error;

const PANEL: ScreenPanel = ScreenPanel::HIT_320X172;
const FRAME_BYTES: usize = 320 * 172 * 2;
const PAGES: usize = 1966; // ceil(110080 / 56)

fn patterned(len: usize, salt: u8) -> Vec<u8> {
    (0..len)
        .map(|i| ((i as u32 * 7 + u32::from(salt)) % 251) as u8)
        .collect()
}

#[test]
fn static_image_is_1966_chunks_with_the_documented_header() {
    let pixels = patterned(FRAME_BYTES, 0);
    let image = ScreenImage::static_image(PANEL, PixelFormat::Rgb565, 1, pixels.clone()).unwrap();
    let packets = image.encode().unwrap();
    assert_eq!(packets.len(), PAGES);

    // Header: 0x25, frame 0 of 1, delay 0, page 0, length 56, checksum 0xA1.
    assert_eq!(
        &packets[0][..8],
        &[0x25, 0x00, 0x01, 0x00, 0x00, 0x00, 56, 0xA1]
    );
    assert_eq!(&packets[0][8..64], &pixels[..56]);

    // Last page: index 1965 = 0x07AD, 40 bytes, zero padding after the payload.
    let last = &packets[PAGES - 1];
    assert_eq!(&last[..8], &[0x25, 0x00, 0x01, 0x00, 0xAD, 0x07, 40, 0xFD]);
    assert_eq!(&last[8..48], &pixels[FRAME_BYTES - 40..]);
    assert!(last[48..].iter().all(|b| *b == 0));

    // Decoder returns the same page.
    let chunk = decode_image_chunk(last).unwrap();
    assert_eq!(chunk.command, 0x25);
    assert_eq!(chunk.frame_index, 0);
    assert_eq!(chunk.frame_count, 1);
    assert_eq!(chunk.delay_ms, 0);
    assert_eq!(chunk.page_index, 1965);
    assert_eq!(chunk.payload_len, 40);
    assert_eq!(chunk.pixels.len(), 40);
}

#[test]
fn two_frame_animation_carries_per_frame_delay_in_milliseconds() {
    let frames = vec![
        ScreenFrame {
            pixels: patterned(FRAME_BYTES, 1),
            delay_ms: 120,
        },
        ScreenFrame {
            pixels: patterned(FRAME_BYTES, 2),
            delay_ms: 40,
        },
    ];
    let image = ScreenImage::animation(PANEL, PixelFormat::Rgb565, 1, frames).unwrap();
    let packets = image.encode().unwrap();
    assert_eq!(packets.len(), PAGES * 2);

    // Frame 0, page 0: delay 120 (0x78), checksum 0x28.
    assert_eq!(
        &packets[0][..8],
        &[0x25, 0x00, 0x02, 0x78, 0x00, 0x00, 56, 0x28]
    );
    // Frame 0 last page.
    assert_eq!(
        &packets[PAGES - 1][..8],
        &[0x25, 0x00, 0x02, 0x78, 0xAD, 0x07, 40, 0x84]
    );
    // Frame 1, page 0: delay 40 (0x28), checksum 0x77.
    assert_eq!(
        &packets[PAGES][..8],
        &[0x25, 0x01, 0x02, 0x28, 0x00, 0x00, 56, 0x77]
    );
    // Frame 1 last page.
    assert_eq!(
        &packets[2 * PAGES - 1][..8],
        &[0x25, 0x01, 0x02, 0x28, 0xAD, 0x07, 40, 0xD3]
    );

    let chunk = decode_image_chunk(&packets[PAGES]).unwrap();
    assert_eq!(chunk.frame_index, 1);
    assert_eq!(chunk.frame_count, 2);
    assert_eq!(chunk.delay_ms, 40);
    assert_eq!(chunk.pixels.len(), 56);
}

#[test]
fn rgb888_uses_the_other_command_and_three_bytes_per_pixel() {
    let panel = ScreenPanel::KEYBOARD_240X240;
    let bytes = 240 * 240 * 3;
    let pixels = vec![0x7F; bytes];
    let image = ScreenImage::static_image(panel, PixelFormat::Rgb888, 1, pixels).unwrap();
    let packets = image.encode().unwrap();
    assert_eq!(packets.len(), bytes.div_ceil(56));
    assert_eq!(packets[0][0], 0x29);
    assert_eq!(
        decode_image_chunk(&packets[0]).unwrap().format(),
        Some(PixelFormat::Rgb888)
    );
}

#[test]
fn frame_and_layer_outside_the_panel_contract_are_refused() {
    let good = patterned(FRAME_BYTES, 3);
    // One byte short / long.
    assert!(matches!(
        ScreenImage::static_image(
            PANEL,
            PixelFormat::Rgb565,
            1,
            good[..FRAME_BYTES - 1].to_vec()
        ),
        Err(Error::OutOfRange {
            field: "screen frame pixel bytes",
            ..
        })
    ));
    let mut long = good.clone();
    long.push(0);
    assert!(ScreenImage::static_image(PANEL, PixelFormat::Rgb565, 1, long).is_err());
    // Wrong format for the payload length.
    assert!(ScreenImage::static_image(PANEL, PixelFormat::Rgb888, 1, good.clone()).is_err());
    // Layer 0 and layer 6 on a 5-layer panel.
    assert!(ScreenImage::static_image(PANEL, PixelFormat::Rgb565, 0, good.clone()).is_err());
    assert!(ScreenImage::static_image(PANEL, PixelFormat::Rgb565, 6, good.clone()).is_err());
    // Static image with a non-zero delay is ambiguous and refused.
    let bad = ScreenImage {
        panel: PANEL,
        format: PixelFormat::Rgb565,
        layer: 1,
        frames: vec![ScreenFrame {
            pixels: good.clone(),
            delay_ms: 7,
        }],
    };
    assert!(matches!(bad.validate(), Err(Error::ScreenContract(_))));
}

#[test]
fn animation_needs_two_frames_and_a_non_zero_delay() {
    let frame = |delay| ScreenFrame {
        pixels: patterned(FRAME_BYTES, 4),
        delay_ms: delay,
    };
    assert!(ScreenImage::animation(PANEL, PixelFormat::Rgb565, 1, vec![frame(10)]).is_err());
    assert!(
        ScreenImage::animation(PANEL, PixelFormat::Rgb565, 1, vec![frame(0), frame(10)]).is_err()
    );
    let too_many = (0..28).map(|_| frame(10)).collect();
    assert!(matches!(
        ScreenImage::animation(PANEL, PixelFormat::Rgb565, 1, too_many),
        Err(Error::OutOfRange {
            field: "screen frame count",
            value: 28,
            ..
        })
    ));
    // The HIT limit is 27, so 27 frames still pass the count check.
    let max = (0..27).map(|_| frame(10)).collect();
    assert!(ScreenImage::animation(PANEL, PixelFormat::Rgb565, 1, max).is_ok());
}

#[test]
fn image_chunk_checksum_and_padding_are_verified() {
    let image =
        ScreenImage::static_image(PANEL, PixelFormat::Rgb565, 1, vec![0x11; FRAME_BYTES]).unwrap();
    let mut packet = image.encode().unwrap()[0];
    packet[7] ^= 0x01;
    assert!(matches!(
        decode_image_chunk(&packet),
        Err(Error::ScreenChecksum { .. })
    ));

    let mut packet = image.encode().unwrap().pop().unwrap();
    packet[48] = 0x01; // first padding byte after the 40-byte last page
    assert!(matches!(
        decode_image_chunk(&packet),
        Err(Error::ScreenContract(_))
    ));

    let mut packet = image.encode().unwrap()[0];
    packet[0] = 0x2A; // not an image command
    packet[7] = checksum(&packet[..7]);
    assert!(matches!(
        decode_image_chunk(&packet),
        Err(Error::ScreenContract(_))
    ));
}

#[test]
fn language_packets_are_three_codes_with_a_checksum() {
    assert_eq!(
        &language_packet(ScreenLanguage::Chinese)[..9],
        &[0x27, 0x00, 0, 0, 0, 0, 0, 0xD8, 0]
    );
    assert_eq!(
        &language_packet(ScreenLanguage::English)[..9],
        &[0x27, 0x01, 0, 0, 0, 0, 0, 0xD7, 0]
    );
    assert_eq!(
        &language_packet(ScreenLanguage::Japanese)[..9],
        &[0x27, 0x02, 0, 0, 0, 0, 0, 0xD6, 0]
    );
    assert_eq!(
        decode_language_packet(&language_packet(ScreenLanguage::Japanese)),
        Ok(ScreenLanguage::Japanese)
    );
    assert!(ScreenLanguage::from_code(3).is_err());
    let mut bad = language_packet(ScreenLanguage::English);
    bad[7] = 0;
    assert!(decode_language_packet(&bad).is_err());
}

#[test]
fn screen_clock_is_big_endian_year_at_8_and_round_trips() {
    let clock = Clock::new(2026, 12, 2, 9, 8, 7).unwrap();
    let packet = clock_packet(&clock).unwrap();
    assert_eq!(
        &packet[..15],
        &[0x28, 0, 0, 0, 0, 0, 0, 0xD7, 0x07, 0xEA, 12, 2, 9, 8, 7]
    );
    assert_eq!(decode_clock_packet(&packet), Ok(clock));
    // Same core as the family-B clock: 2026-11-30 14:05:09 from
    // hid-protocol.md:604-621, but here the year is not prefixed with 5A.
    let other = Clock::new(2026, 11, 30, 14, 5, 9).unwrap();
    let bytes = clock_packet(&other).unwrap();
    assert_eq!(&bytes[8..15], &[0x07, 0xEA, 11, 30, 14, 5, 9]);
    assert!(decode_clock_packet(&bytes).is_ok());
    let mut bad = packet;
    bad[10] = 13; // month 13
    bad[7] = checksum(&bad[..7]);
    assert!(decode_clock_packet(&bad).is_err());
}

#[test]
fn system_info_panel_uses_le16_gib_and_single_byte_percent_and_celsius() {
    let info = SystemInfo {
        disk_available_gb: 100,
        disk_total_gb: 500,
        mem_used_gb: 8,
        mem_total_gb: 32,
        cpu_usage_percent: 37,
        cpu_temperature_c: 65,
        net_up_gb: 12,
        net_down_gb: 34,
    };
    let packet = info.encode();
    assert_eq!(
        &packet[..22],
        &[
            0x22, 0, 0, 0, 0, 0, 0, 0xDD, // command + checksum
            0x64, 0x00, // disk available 100 LE
            0xF4, 0x01, // disk total 500 LE
            0x08, 0x00, // mem used 8 LE
            0x20, 0x00, // mem total 32 LE
            0x25, // CPU 37 %
            0x41, // CPU 65 °C
            0x0C, 0x00, // net up 12 LE
            0x22, 0x00, // net down 34 LE
        ]
    );
    assert_eq!(SystemInfo::decode(&packet), Ok(info));
    let mut bad = packet;
    bad[7] ^= 0xFF;
    assert!(matches!(
        SystemInfo::decode(&bad),
        Err(Error::ScreenChecksum { .. })
    ));
}

#[test]
fn gib_conversion_matches_the_vendor_math_round() {
    assert_eq!(
        sonix_codec::screen::gb_from_bytes(100 * 1024 * 1024 * 1024),
        100
    );
    assert_eq!(sonix_codec::screen::gb_from_bytes(0), 0);
    assert_eq!(
        sonix_codec::screen::gb_from_bytes(1024 * 1024 * 1024 * 2 - 1),
        2
    );
    assert_eq!(
        sonix_codec::screen::gb_from_bytes(1024 * 1024 * 1024 / 2),
        1
    );
    assert_eq!(sonix_codec::screen::gb_from_bytes(u64::MAX), u16::MAX);
}

#[test]
fn clear_screen_trigger_and_ack_are_exact() {
    let packet = clear_screen_packet();
    assert_eq!(&packet[..8], &[0xAC, 0, 0, 0, 0, 0, 0, 0x53]);
    ClearAck::parse(&[0xAC, 0xAA, 0xAA, 0x55, 0x55]).unwrap();
    assert!(matches!(
        ClearAck::parse(&[0xAC, 0xAA, 0xAA, 0x55, 0x54]),
        Err(Error::BadAck(_))
    ));
    assert!(matches!(
        ClearAck::parse(&[0xAC]),
        Err(Error::ShortBuffer { .. })
    ));
}

#[test]
fn brightness_and_effect_packets_are_single_byte_payloads() {
    assert_eq!(
        &brightness_packet(80).unwrap()[..8],
        &[0x2E, 80, 0, 0, 0, 0, 0, 0x81]
    );
    assert_eq!(
        &brightness_packet(0).unwrap()[..8],
        &[0x2E, 0, 0, 0, 0, 0, 0, 0xD1]
    );
    assert_eq!(
        &brightness_packet(100).unwrap()[..8],
        &[0x2E, 100, 0, 0, 0, 0, 0, 0x6D]
    );
    assert!(matches!(
        brightness_packet(101),
        Err(Error::OutOfRange { .. })
    ));
    assert_eq!(&effect_packet(3)[..8], &[0x2B, 3, 0, 0, 0, 0, 0, 0xD1]);
    assert_eq!(&effect_query_packet()[..8], &[0xAB, 0, 0, 0, 0, 0, 0, 0x54]);
}

#[test]
fn version_reply_decodes_screen_flash_product_and_model() {
    let mut reply = [0u8; 64];
    reply[0] = 0xAD;
    reply[1] = 5;
    reply[2] = 0;
    reply[3] = 9;
    reply[4] = 0;
    reply[5] = 1;
    reply[8..12].copy_from_slice(&3918u32.to_le_bytes());
    reply[12] = 2;
    reply[13..16].copy_from_slice(b"HIT");
    let version = decode_version(&reply).unwrap();
    assert_eq!(version.screen, 5);
    assert_eq!(version.flash, 9);
    assert!(version.external_flash);
    assert_eq!(version.product_number, 3918);
    assert_eq!(version.mode, 2);
    assert_eq!(version.model, "HIT");

    reply[0] = 0x22;
    assert!(matches!(
        decode_version(&reply),
        Err(Error::ScreenContract(_))
    ));
    assert!(matches!(
        decode_version(&reply[..20]),
        Err(Error::ShortBuffer { .. })
    ));
}

#[test]
fn checksum_helper_matches_the_vendor_formula() {
    // 0x27 + 0x01 = 0x28; 0xFF - 0x28 = 0xD7.
    assert_eq!(checksum(&[0x27, 0x01, 0, 0, 0, 0, 0]), 0xD7);
    assert_eq!(checksum(&[0x25, 0, 1, 0, 0, 0, 56]), 0xA1);
    assert_eq!(checksum(&[0xFF, 0, 0, 0, 0, 0, 0]), 0x00);
}
