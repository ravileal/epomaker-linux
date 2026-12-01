//! LEDPARAM fixtures.
//!
//! Expected frames come from the packet layout in the protocol document
//! ("Lighting") and from the vendor's `setLightSetting` in
//! `app_v4/resources/app/dist/js/a44a7b2b.js` (yc500) and `1ce4de03.js` (gen2):
//! `e[2] = MAXSPEED - speed`, `h === 0xFFFFFF && (h = 0xFAFAFA)`, checksum at
//! byte 8.

use royuan_codec::led::{self, LedFlags, LedParam, Rgb, Speed};
use royuan_codec::opcodes::Family;
use royuan_codec::{checksum_bit8, Error};

fn white_static(host_speed: u8) -> LedParam {
    LedParam::new(
        1,
        Speed::from_host(host_speed).unwrap(),
        4,
        0,
        LedFlags::Fixed,
        Rgb::WHITE,
    )
}

#[test]
fn yc500_white_static_frame_matches_the_documented_bytes() {
    let frame = white_static(0).encode_set(Family::Yc500).unwrap();
    assert_eq!(&frame[..9], &[0x07, 0x01, 0x05, 0x04, 0x07, 0xFA, 0xFA, 0xFA, 0xF9]);
    assert_eq!(frame[9..], [0u8; 55]);
}

#[test]
fn gen2_white_static_frame_matches_the_documented_bytes() {
    let frame = white_static(0).encode_set(Family::Gen2).unwrap();
    assert_eq!(&frame[..9], &[0x07, 0x01, 0x04, 0x04, 0x07, 0xFA, 0xFA, 0xFA, 0xFA]);
}

#[test]
fn the_checksum_lives_at_byte_eight() {
    let frame = white_static(0).encode_set(Family::Yc500).unwrap();
    assert_eq!(frame[8], checksum_bit8(&frame));
    assert!(royuan_codec::frame::verify(&frame, royuan_codec::ChecksumSlot::Byte8).is_ok());

    let mut tampered = frame;
    tampered[8] ^= 0xFF;
    assert!(matches!(
        royuan_codec::frame::verify(&tampered, royuan_codec::ChecksumSlot::Byte8),
        Err(Error::Checksum { .. })
    ));
}

#[test]
fn speed_inversion_is_family_specific() {
    let yc500: Vec<u8> = (0..=4)
        .map(|host| Speed::from_host(host).unwrap().wire(Family::Yc500))
        .collect();
    assert_eq!(yc500, vec![5, 4, 3, 2, 1]);

    let gen2: Vec<u8> = (0..=4)
        .map(|host| Speed::from_host(host).unwrap().wire(Family::Gen2))
        .collect();
    assert_eq!(gen2, vec![4, 3, 2, 1, 0]);

    for host in 0..=4u8 {
        let speed = Speed::from_host(host).unwrap();
        for family in [Family::Yc500, Family::Gen2] {
            assert_eq!(
                Speed::from_wire(family, speed.wire(family)).unwrap(),
                speed
            );
        }
    }
}

#[test]
fn yc500_slowest_host_speed_is_five_and_gen2_fastest_is_zero() {
    let frame = white_static(4).encode_set(Family::Yc500).unwrap();
    assert_eq!(frame[2], 1);

    let led = LedParam::new(
        1,
        Speed::from_host(4).unwrap(),
        4,
        0,
        LedFlags::Fixed,
        Rgb::new(0xFF, 0x00, 0x00),
    );
    let frame = led.encode_set(Family::Yc500).unwrap();
    assert_eq!(&frame[..9], &[0x07, 0x01, 0x01, 0x04, 0x07, 0xFF, 0x00, 0x00, 0xEC]);

    let frame = led.encode_set(Family::Gen2).unwrap();
    assert_eq!(frame[2], 0);
}

#[test]
fn white_is_sent_as_fafafa_and_read_back_as_ffffff() {
    let frame = white_static(2).encode_set(Family::Gen2).unwrap();
    assert_eq!(&frame[5..8], &[0xFA, 0xFA, 0xFA]);

    let decoded = LedParam::decode(Family::Gen2, &frame).unwrap();
    assert_eq!(decoded.rgb, Rgb::WHITE);

    // A read-back of FA FA FA is white, not #fafafa.
    assert_eq!(Rgb::from_wire(0xFA, 0xFA, 0xFA), Rgb::WHITE);
    // Other colours are untranslated.
    assert_eq!(Rgb::from_wire(0xFA, 0xFA, 0xFB), Rgb::new(0xFA, 0xFA, 0xFB));
}

#[test]
fn option_nibble_and_flags_share_byte_four() {
    let led = LedParam::new(
        13,
        Speed::from_host(0).unwrap(),
        3,
        5,
        LedFlags::Rainbow,
        Rgb::new(0, 200, 200),
    );
    let frame = led.encode_set(Family::Gen2).unwrap();
    assert_eq!(frame[4], 0x58);
    let decoded = LedParam::decode(Family::Gen2, &frame).unwrap();
    assert_eq!(decoded.option, 5);
    assert_eq!(decoded.flags, LedFlags::Rainbow);
    assert_eq!(decoded.mode, 13);
    assert_eq!(decoded.brightness, 3);
}

#[test]
fn decode_rejects_a_foreign_opcode() {
    let mut frame = white_static(0).encode_set(Family::Yc500).unwrap();
    frame[0] = 0x88;
    assert!(matches!(
        LedParam::decode(Family::Yc500, &frame),
        Err(Error::Opcode { .. })
    ));
}

#[test]
fn get_request_is_a_bare_opcode() {
    let request = LedParam::request(Family::Gen2);
    assert_eq!(request[0], 0x87);
    assert!(request[1..].iter().all(|b| *b == 0));
}

#[test]
fn every_documented_wire_mode_has_a_name() {
    for mode in 0..=25u8 {
        assert!(led::mode_name(mode).is_some(), "mode {mode}");
    }
    assert!(led::mode_name(26).is_none());
}

#[test]
fn sledparam_does_not_invert_speed() {
    let frame = led::encode_sledparam(
        Family::Yc500,
        1,
        4,
        4,
        0,
        LedFlags::Fixed,
        Rgb::new(0xFF, 0x00, 0x00),
    );
    assert_eq!(frame[0], 0x08);
    assert_eq!(frame[2], 4, "edge light sends the host speed verbatim");
    assert_eq!(&frame[..8], &[0x08, 0x01, 0x04, 0x04, 0x07, 0xFF, 0x00, 0x00]);

    let mut reply = frame;
    reply[0] = 0x88;
    reply[8] = checksum_bit8(&reply);
    let (mode, speed, brightness, option, flags, rgb) =
        led::decode_sledparam(Family::Yc500, &reply).unwrap();
    assert_eq!((mode, speed, brightness, option), (1, 4, 4, 0));
    assert_eq!(flags, LedFlags::Fixed);
    assert_eq!(rgb, Rgb::new(0xFF, 0x00, 0x00));
}

#[test]
fn rgb_helpers_agree() {
    let rgb = Rgb::new(0x12, 0x34, 0x56);
    assert_eq!(rgb.to_u32(), 0x0012_3456);
    assert_eq!(Rgb::from_u32(0x0012_3456), rgb);
    assert_eq!(Rgb::new(0, 0, 100).is_unlit(), false);
    assert_eq!(Rgb::new(7, 7, 7).is_unlit(), true);
}

#[test]
fn the_measured_0x87_reply_of_the_he65_v2_decodes() {
    // Captura de bancada, 2026-11-30, HE65 V2 gen2 (3151:5030):
    // `0x87` responde `87 04 02 04 08 ff ff ff` — sete bytes de payload, sem
    // checksum no byte 8. Modo 4 (onda), velocidade de fio 2, brilho 4,
    // option 0, nibble de flags 8 (arco-íris), RGB `ff ff ff` = branco.
    // Um feature report sempre chega com 64 bytes; a captura mostra os oito
    // primeiros e o resto é padding zero.
    let mut reply = [0u8; 64];
    reply[..8].copy_from_slice(&[0x87, 0x04, 0x02, 0x04, 0x08, 0xFF, 0xFF, 0xFF]);
    let param = LedParam::decode(Family::Gen2, &reply).expect("resposta medida");
    assert_eq!(param.mode, 4);
    assert_eq!(param.speed.host(), 2, "gen2: 4 - 2 = 2 na escala do host");
    assert_eq!(param.brightness, 4);
    assert_eq!(param.option, 0);
    assert_eq!(param.flags, LedFlags::Rainbow);
    assert_eq!(param.rgb, Rgb::WHITE);
    assert_eq!(led::mode_name(param.mode), Some("wave"));

    // O pedido que produziu essa resposta é o opcode nu, selado em 7.
    assert_eq!(LedParam::request(Family::Gen2)[0], 0x87);
}
