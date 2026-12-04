//! The vendor effect tables: id <-> name round trips, per-family refusals, and
//! the side-light / power-save frames built the way the bundle builds them.

use royuan_codec::effects::{mode_range, sled_range, Effect, SledEffect};
use royuan_codec::frame::checksum_bit7;
use royuan_codec::kboption::{
    decode_gen2_power_save, encode_power_save, gen2_power_save_request,
};
use royuan_codec::{
    Error, Family, LedFlags, LedParam, Rgb, SledParam, Speed, Yc500KbOption,
};

fn param(mode: u8) -> LedParam {
    LedParam::new(
        mode,
        Speed::from_host(2).expect("velocidade"),
        4,
        0,
        LedFlags::Fixed,
        Rgb::WHITE,
    )
}

#[test]
fn every_main_effect_round_trips_id_to_name_and_back() {
    for family in [Family::Gen2, Family::Yc500] {
        for (id, effect) in Effect::table(family) {
            assert_eq!(Effect::from_id(family, id).expect("id volta"), effect);
            assert_eq!(effect.id(family), id);
            assert!(!effect.en().is_empty() && !effect.zh().is_empty());
            // The label lookup accepts the vendor key, EN and ZH.
            assert_eq!(Effect::from_label(effect.key()), Some(effect));
            assert_eq!(Effect::from_label(effect.en()), Some(effect));
            assert_eq!(Effect::from_label(effect.zh()), Some(effect));
        }
    }
    assert_eq!(Effect::table(Family::Gen2).len(), 26);
    assert_eq!(Effect::table(Family::Yc500).len(), 26);
}

#[test]
fn the_user_colour_id_is_family_specific() {
    assert_eq!(Effect::UserColor.id(Family::Gen2), 25);
    assert_eq!(Effect::UserColor.id(Family::Yc500), 66);
    assert_eq!(
        Effect::from_id(Family::Yc500, 66).expect("66"),
        Effect::UserColor
    );
    assert_eq!(mode_range(Family::Gen2), "0..=25");
    assert_eq!(mode_range(Family::Yc500), "0..=24 plus 66");
}

#[test]
fn an_id_outside_the_family_table_is_refused_with_a_typed_error() {
    for (family, id) in [
        (Family::Gen2, 26u8),
        (Family::Gen2, 66),
        (Family::Yc500, 25),
        (Family::Yc500, 67),
        (Family::Yc500, 0xFF),
    ] {
        match Effect::from_id(family, id) {
            Err(Error::EffectOutOfRange {
                id: got,
                family: got_family,
                allowed,
            }) => {
                assert_eq!(got, id);
                assert_eq!(got_family, family.name());
                assert_eq!(allowed, mode_range(family));
            }
            other => panic!("esperava EffectOutOfRange para {family:?} {id}, veio {other:?}"),
        }
    }
}

#[test]
fn the_checked_writer_refuses_before_touching_the_wire() {
    // gen2 mode 66 is not a mode slot; yc500 mode 25 is not one either.
    assert!(matches!(
        param(66).encode_set_checked(Family::Gen2),
        Err(Error::EffectOutOfRange { .. })
    ));
    assert!(matches!(
        param(25).encode_set_checked(Family::Yc500),
        Err(Error::EffectOutOfRange { .. })
    ));
    // The permissive encoder still emits the bytes and the permissive decoder
    // still reads them: an unknown mode read back is data, not an error.
    let frame = param(66).encode_set(Family::Yc500).expect("frame cru");
    assert_eq!(frame[1], 66);
    assert_eq!(LedParam::decode(Family::Yc500, &frame).expect("decode").mode, 66);
    // And the checked writer accepts what the table does carry.
    let frame = param(66).encode_set_checked(Family::Yc500).expect("66 yc500");
    assert_eq!(frame[1], 66);
    let frame = param(25).encode_set_checked(Family::Gen2).expect("25 gen2");
    assert_eq!(frame[1], 25);
}

#[test]
fn side_light_effect_ids_match_the_two_vendor_tables() {
    let gen2: Vec<u8> = SledEffect::table(Family::Gen2).iter().map(|(id, _)| *id).collect();
    let yc500: Vec<u8> = SledEffect::table(Family::Yc500).iter().map(|(id, _)| *id).collect();
    assert_eq!(gen2, vec![0, 1, 2, 3, 4, 5, 6, 14, 15], "gen2 1ce4de03.js");
    assert_eq!(yc500, vec![0, 1, 2, 3, 4, 5, 22, 20, 21], "yc500 SIDELIGHTLIST");

    assert_eq!(
        SledEffect::from_id(Family::Gen2, 14).expect("14"),
        SledEffect::Raindrop
    );
    assert_eq!(
        SledEffect::from_id(Family::Yc500, 20).expect("20"),
        SledEffect::MusicFollow3
    );
    assert_eq!(
        SledEffect::from_id(Family::Yc500, 21).expect("21"),
        SledEffect::ScreenColor
    );
    assert_eq!(SledEffect::MusicFollow2.id(Family::Gen2).expect("gen2"), 6);
    assert_eq!(SledEffect::MusicFollow2.id(Family::Yc500).expect("yc500"), 22);

    // Effects that exist on one side only fail with their own variant.
    assert!(matches!(
        SledEffect::ScreenColor.id(Family::Gen2),
        Err(Error::EffectUnavailable { .. })
    ));
    assert!(matches!(
        SledEffect::Flowers.id(Family::Yc500),
        Err(Error::EffectUnavailable { .. })
    ));
    assert_eq!(sled_range(Family::Gen2), "{0,1,2,3,4,5,6,14,15}");
    assert_eq!(sled_range(Family::Yc500), "{0,1,2,3,4,5,20,21,22}");
}

#[test]
fn the_side_light_frame_is_the_vendor_golden() {
    // Vendor: e[0]=0x08, e[1]=effect, e[2]=speed, e[3]=bright,
    // e[4]=(option<<4)|(dazzle?8:7), e[5..8]=rgb (white -> fafafa), Bit8 sum.
    let frame = SledParam::new(
        SledEffect::Breathing,
        2,
        3,
        0,
        false,
        Rgb::WHITE,
    )
    .encode_set(Family::Yc500)
    .expect("sled yc500");
    assert_eq!(
        &frame[..9],
        &[0x08, 0x02, 0x02, 0x03, 0x07, 0xFA, 0xFA, 0xFA, 0xFB]
    );
    let decoded = SledParam::decode(Family::Yc500, &frame).expect("decode");
    assert_eq!(decoded.effect, SledEffect::Breathing);
    assert_eq!(decoded.speed, 2);
    assert_eq!(decoded.brightness, 3);
    assert!(!decoded.dazzle);
    assert_eq!(decoded.rgb, Rgb::WHITE);
}

#[test]
fn the_four_special_option_bytes_are_the_vendor_rules() {
    let white = Rgb::WHITE;

    // Neon: mode nibble is 8 and the option is dropped on write.
    let neon = SledParam::new(SledEffect::Neon, 1, 4, 5, true, white);
    let frame = neon.encode_set(Family::Gen2).expect("neon");
    assert_eq!(frame[1], 3);
    assert_eq!(frame[4], 0x08, "Neon escreve exatamente 8");

    // Screen Color exists only on yc500 and writes 0.
    let screen = SledParam::new(SledEffect::ScreenColor, 1, 4, 5, true, white);
    let frame = screen.encode_set(Family::Yc500).expect("screen colour");
    assert_eq!(frame[1], 21);
    assert_eq!(frame[4], 0x00);

    // Music Follow: 0 with dazzle, 4 without, option in the high nibble.
    let music = SledParam::new(SledEffect::MusicFollow2, 1, 4, 2, false, white);
    let frame = music.encode_set(Family::Yc500).expect("music yc500");
    assert_eq!(frame[1], 22);
    assert_eq!(frame[4], 0x24);
    let frame = music.encode_set(Family::Gen2).expect("music gen2");
    assert_eq!(frame[1], 6);
    assert_eq!(frame[4], 0x24);

    let music_on = SledParam::new(SledEffect::MusicFollow2, 1, 4, 2, true, white);
    assert_eq!(music_on.option_byte(), 0x20);

    // A plain effect: 7 fixed, 8 dazzle.
    assert_eq!(
        SledParam::new(SledEffect::Wave, 1, 4, 3, true, white).option_byte(),
        0x38
    );
}

#[test]
fn side_light_round_trips_every_family_id() {
    for family in [Family::Gen2, Family::Yc500] {
        for (id, effect) in SledEffect::table(family) {
            let source = SledParam::new(effect, 2, 3, 1, false, Rgb::new(1, 2, 3));
            let frame = source.encode_set(family).expect("frame");
            assert_eq!(frame[1], id);
            let decoded = SledParam::decode(family, &frame).expect("decode");
            assert_eq!(decoded.effect, effect);
            // Effects whose write drops the option read it back as zero.
            if !matches!(effect, SledEffect::Neon | SledEffect::ScreenColor) {
                assert_eq!(decoded.option, 1, "{effect:?}");
            }
            assert_eq!(decoded.rgb, Rgb::new(1, 2, 3));
        }
    }
    assert!(SledParam::new(SledEffect::Wave, 5, 1, 0, false, Rgb::WHITE)
        .encode_set(Family::Gen2)
        .is_err());
}

#[test]
fn power_save_is_a_byte_of_the_yc500_option_block() {
    let base = Yc500KbOption::default();
    let frame = encode_power_save(Family::Yc500, &base, true).expect("power save");
    assert_eq!(&frame[..9], &[0x06, 0x00, 0x00, 0x00, 0x01, 0, 0, 0xF8, 0]);
    assert_eq!(frame[7], checksum_bit7(&frame));

    // Turning it off keeps every other bit of the block.
    let mut base = Yc500KbOption::default();
    base.sled_off = true;
    base.power_save = true;
    let frame = encode_power_save(Family::Yc500, &base, false).expect("off");
    assert_eq!(frame[2], 0x20, "sLedOff preservado");
    assert_eq!(frame[4], 0, "power save desligado");

    // gen2 has no power-save byte: refuse instead of sending the wrong shape.
    assert!(matches!(
        encode_power_save(Family::Gen2, &base, true),
        Err(Error::Refused(_))
    ));
}

#[test]
fn gen2_power_save_is_a_read_not_a_write() {
    // 1ce4de03.js: getKbPowerSaveMode sends GET_LEDONOFF 0x85 and reads byte 1;
    // setKbPowerSaveMode is `async () => false`, so no write frame exists.
    let request = gen2_power_save_request();
    assert_eq!(request[0], 0x85);
    assert_eq!(request[1..7], [0; 6], "pedido GET é só o opcode");
    assert_eq!(request[7], checksum_bit7(&request));

    let mut on = request;
    on[0] = 0x85;
    on[1] = 1;
    assert!(decode_gen2_power_save(&on).expect("on"));
    on[1] = 0;
    assert!(!decode_gen2_power_save(&on).expect("off"));

    let base = Yc500KbOption::default();
    let message = encode_power_save(Family::Gen2, &base, true)
        .expect_err("gen2 não escreve power save")
        .to_string();
    assert!(message.contains("0x85"), "{message}");
}
