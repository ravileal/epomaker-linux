//! The magnetic block, checked against the vendor's own shapes.
//!
//! Every fixture here is built from `base_1ce4de03.pretty.js` constants (see the
//! module docs of `royuan_codec::magnetic`): 128 key slots per sub, two bytes
//! per key, 56 payload bytes per `0x65` frame.

use royuan_codec::frame::{checksum_bit7, Report, REPORT_LEN};
use royuan_codec::magnetic::{
    counts_to_mm, decode_page, is_unset_count, mm_to_counts, MagneticBlock, MagneticError,
    MagneticField, MagneticKey, MagneticModel, MmRange, Precision, HE65_V2_BLOCK_BYTES,
    HE65_V2_KEYS, MAGNETIC_HEADER_LEN, MAGNETIC_PAGE_PAYLOAD, MAGNETIC_SET_OPCODE,
};

/// The HE65 V2 block with one field filled by `value`.
fn he65_block(field: MagneticField, value: impl Fn(u16) -> f32) -> MagneticBlock {
    let keys: Vec<MagneticKey> = (0..HE65_V2_KEYS)
        .map(|index| {
            MagneticKey::new(index)
                .with(field, value(index))
                .expect("fixture value inside range")
        })
        .collect();
    MagneticBlock::new(MagneticModel::HE65_V2, keys).expect("128 keys is the model")
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn the_he65_v2_block_is_256_bytes_over_five_frames() {
    assert_eq!(HE65_V2_KEYS, 128);
    assert_eq!(HE65_V2_BLOCK_BYTES, 256);
    assert_eq!(MagneticModel::HE65_V2.block_bytes(), 256);
    // 256 bytes at 56 per frame: 56 * 4 + 32.
    assert_eq!(MagneticModel::HE65_V2.write_pages(), 5);

    let frames = he65_block(MagneticField::Travel, |i| 0.1 + (i % 39) as f32 * 0.1)
        .encode()
        .unwrap();
    assert_eq!(frames.len(), 5);
    let payload: usize = frames.iter().map(|_| MAGNETIC_PAGE_PAYLOAD).sum();
    assert_eq!(payload, 5 * 56);
    // The last frame carries only the remaining 32 bytes; the rest is padding.
    let last = frames.last().unwrap();
    assert_eq!(&last[8 + 32..], &[0u8; 24][..]);
}

#[test]
fn a_single_page_frame_is_byte_exact() {
    // 16 slots = 32 wire bytes = one page. Travel 1.00 ..= 2.50 mm in 0.10 steps
    // at 0.01 mm precision, so counts 100 (0x64) ..= 250 (0xfa), little-endian.
    let model = MagneticModel {
        keys: 16,
        precision: Precision::Mm0_01,
        top_dead_zone: false,
    };
    let keys: Vec<MagneticKey> = (0..16u16)
        .map(|index| {
            let travel = 1.0 + index as f32 * 0.1;
            MagneticKey::new(index)
                .with(MagneticField::Travel, travel)
                .unwrap()
        })
        .collect();
    let block = MagneticBlock::new(model, keys).unwrap();
    let frames = block.encode().unwrap();
    assert_eq!(frames.len(), 1);

    let expected = "65 00 01 00 01 00 00 98 \
                    64 00 6e 00 78 00 82 00 8c 00 96 00 a0 00 aa 00 \
                    b4 00 be 00 c8 00 d2 00 dc 00 e6 00 f0 00 fa 00 \
                    00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
                    00 00 00 00 00 00 00 00";
    assert_eq!(hex(&frames[0]), expected);
    // Byte 0 opcode, 1 sub, 2 mode, 3 page, 4 last, 7 checksum = 0x65 + 1 + 1.
    assert_eq!(frames[0][0], 0x65);
    assert_eq!(frames[0][1], 0);
    assert_eq!(frames[0][2], 1);
    assert_eq!(frames[0][3], 0);
    assert_eq!(frames[0][4], 1);
    assert_eq!(frames[0][7], 0x98);
}

#[test]
fn every_frame_carries_the_bit7_checksum() {
    let frames = he65_block(MagneticField::Travel, |i| 0.5 + (i % 10) as f32 * 0.1)
        .encode()
        .unwrap();
    for frame in &frames {
        assert_eq!(frame.len(), REPORT_LEN);
        assert_eq!(
            frame[7],
            0xFFu8.wrapping_sub(frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b)))
        );
        assert_eq!(frame[7], checksum_bit7(frame));
    }
}

#[test]
fn the_last_flag_is_only_on_the_last_page() {
    let frames = he65_block(MagneticField::Travel, |_| 2.0).encode().unwrap();
    let flags: Vec<u8> = frames.iter().map(|frame| frame[4]).collect();
    assert_eq!(flags, vec![0, 0, 0, 0, 1]);
    let pages: Vec<u8> = frames.iter().map(|frame| frame[3]).collect();
    assert_eq!(pages, vec![0, 1, 2, 3, 4]);
    assert!(frames.iter().all(|frame| frame[1] == 0));
}

#[test]
fn every_precision_round_trips_from_point_one_to_four_millimetres() {
    // Values in 0.005 steps so all three precisions are exact.
    let values = [
        0.1f32, 0.15, 0.5, 0.8, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 3.3, 3.6, 4.0,
    ];
    let zones = [0.1f32, 0.3, 0.5, 1.0];

    for precision in [Precision::Mm0_01, Precision::Mm0_005, Precision::Mm0_001] {
        let model = MagneticModel {
            keys: HE65_V2_KEYS,
            precision,
            top_dead_zone: false,
        };
        let keys: Vec<MagneticKey> = (0..HE65_V2_KEYS)
            .map(|index| {
                let i = index as usize;
                let mut key = MagneticKey::new(index);
                key.set(MagneticField::Travel, Some(values[i % values.len()]))
                    .unwrap();
                key.set(MagneticField::Lift, Some(values[(i + 3) % values.len()]))
                    .unwrap();
                key.set(MagneticField::RtPress, Some(values[(i + 5) % values.len()]))
                    .unwrap();
                key.set(MagneticField::RtLift, Some(values[(i + 7) % values.len()]))
                    .unwrap();
                key.set(MagneticField::Dynamic, Some(values[(i + 9) % values.len()]))
                    .unwrap();
                key.set(MagneticField::DeadZone, Some(zones[i % zones.len()]))
                    .unwrap();
                key
            })
            .collect();
        let block = MagneticBlock::new(model, keys).unwrap();
        let frames = block.encode().unwrap();
        // Six fields, each five frames of the 256-byte block.
        assert_eq!(frames.len(), 6 * 5, "{precision:?}");
        let decoded = MagneticBlock::decode(model, &frames).unwrap();
        assert_eq!(decoded, block, "{precision:?}");
    }
}

#[test]
fn a_field_nobody_uses_is_not_sent() {
    let frames = he65_block(MagneticField::Travel, |_| 1.0).encode().unwrap();
    assert!(frames
        .iter()
        .all(|frame| frame[1] == MagneticField::Travel.sub()));

    let block = MagneticBlock::empty(MagneticModel::HE65_V2);
    assert!(block.encode().unwrap().is_empty());
}

#[test]
fn the_exact_limit_is_accepted_and_point_zero_one_above_is_refused() {
    let mut key = MagneticKey::new(0);
    assert!(key.set(MagneticField::Travel, Some(4.0)).is_ok());
    assert_eq!(key.travel_mm, Some(4.0));
    assert!(key.set(MagneticField::Travel, Some(0.1)).is_ok());

    let above = key.set(MagneticField::Travel, Some(4.01)).unwrap_err();
    assert_eq!(
        above.to_string(),
        "magnetic travel is 4.01 mm, outside 0.10..=4.00 mm"
    );
    let below = key.set(MagneticField::Travel, Some(0.09)).unwrap_err();
    assert_eq!(
        below.to_string(),
        "magnetic travel is 0.09 mm, outside 0.10..=4.00 mm"
    );
    // The refused write left the old value in place.
    assert_eq!(key.travel_mm, Some(0.1));
}

#[test]
fn a_block_with_an_out_of_range_value_is_refused_on_construction() {
    let mut keys: Vec<MagneticKey> = (0..HE65_V2_KEYS).map(MagneticKey::new).collect();
    keys[7].travel_mm = Some(4.01); // bypasses `set`, as a deserialised block would
    let err = MagneticBlock::new(MagneticModel::HE65_V2, keys).unwrap_err();
    assert_eq!(
        err,
        MagneticError::Range {
            field: "travel",
            value: 4.01,
            min: 0.1,
            max: 4.0,
        }
    );
    assert_eq!(
        err.to_string(),
        "magnetic travel is 4.01 mm, outside 0.10..=4.00 mm"
    );
}

#[test]
fn a_dead_zone_may_start_at_zero_and_stops_at_one() {
    assert!(MmRange::DEAD_ZONE.contains(0.0));
    let mut key = MagneticKey::new(0);
    assert!(key.set(MagneticField::DeadZone, Some(0.0)).is_ok());
    assert!(key.set(MagneticField::DeadZone, Some(1.0)).is_ok());
    let err = key.set(MagneticField::DeadZone, Some(1.01)).unwrap_err();
    assert_eq!(
        err.to_string(),
        "magnetic deadZoneTravel is 1.01 mm, outside 0.00..=1.00 mm"
    );
}

#[test]
fn a_block_with_the_wrong_key_count_is_refused() {
    let keys: Vec<MagneticKey> = (0..HE65_V2_KEYS - 1).map(MagneticKey::new).collect();
    let err = MagneticBlock::new(MagneticModel::HE65_V2, keys).unwrap_err();
    assert_eq!(
        err,
        MagneticError::KeyCount {
            got: 127,
            expected: 128
        }
    );
    assert_eq!(
        err.to_string(),
        "magnetic block has 127 keys, the model has 128"
    );
}

#[test]
fn a_duplicate_key_index_is_refused() {
    let mut keys: Vec<MagneticKey> = (0..HE65_V2_KEYS).map(MagneticKey::new).collect();
    keys[3].index = 2;
    let err = MagneticBlock::new(MagneticModel::HE65_V2, keys).unwrap_err();
    assert_eq!(err, MagneticError::Duplicate { index: 2 });
}

#[test]
fn keys_out_of_order_are_normalised_into_key_order() {
    let sorted = he65_block(MagneticField::Travel, |i| 0.1 + (i % 20) as f32 * 0.1);
    let shuffled_keys: Vec<MagneticKey> = {
        let mut keys = sorted.keys.clone();
        keys.reverse();
        keys.swap(5, 60);
        keys
    };
    let shuffled = MagneticBlock::new(MagneticModel::HE65_V2, shuffled_keys).unwrap();
    assert_eq!(shuffled.keys, sorted.keys);
    assert_eq!(shuffled.encode().unwrap(), sorted.encode().unwrap());
}

#[test]
fn the_top_dead_zone_needs_a_model_that_has_it() {
    let mut keys: Vec<MagneticKey> = (0..HE65_V2_KEYS).map(MagneticKey::new).collect();
    keys[0].top_dead_zone_mm = Some(0.3);
    let err = MagneticBlock::new(MagneticModel::HE65_V2, keys.clone()).unwrap_err();
    assert_eq!(
        err,
        MagneticError::Unsupported {
            field: "topDeadZoneTravel"
        }
    );

    let model = MagneticModel::HE65_V2.with_top_dead_zone(true);
    let block = MagneticBlock::new(model, keys).unwrap();
    let frames = block.encode().unwrap();
    assert_eq!(frames.len(), 5);
    assert!(frames.iter().all(|frame| frame[1] == 251));
    assert_eq!(MagneticBlock::decode(model, &frames).unwrap(), block);
}

#[test]
fn a_page_decodes_without_a_header() {
    // Two non-zero slots at 0.01 mm: travel 1.40 and 1.41, zeros after that.
    let mut payload = [0u8; MAGNETIC_PAGE_PAYLOAD];
    payload[0] = 140;
    payload[1] = 0;
    payload[2] = 141;
    payload[3] = 0;
    let (field, values) = decode_page(0, &payload, Precision::Mm0_01).unwrap();
    assert_eq!(field, Some(MagneticField::Travel));
    assert_eq!(values.len(), 28);
    assert_eq!(values[0], Some(1.4));
    assert_eq!(values[1], Some(1.41));
    assert!(values[2..].iter().all(Option::is_none));

    // The same bytes read as a dead zone are 0.30 mm, inside its 0..=1 range.
    let mut zone = [0u8; MAGNETIC_PAGE_PAYLOAD];
    zone[0] = 30;
    let (field, values) = decode_page(6, &zone, Precision::Mm0_01).unwrap();
    assert_eq!(field, Some(MagneticField::DeadZone));
    assert_eq!(values[0], Some(0.3));

    let (field, _) = decode_page(7, &payload, Precision::Mm0_01).unwrap();
    assert_eq!(
        field, None,
        "sub 7 is a key-mode byte list, not millimetres"
    );

    // An odd payload cannot be split into 16-bit counts.
    assert!(decode_page(0, &[1, 2, 3], Precision::Mm0_01).is_err());
}

#[test]
fn subseven_frames_are_ignored_by_the_block_decoder() {
    let model = MagneticModel {
        keys: 16,
        precision: Precision::Mm0_01,
        top_dead_zone: false,
    };
    let keys: Vec<MagneticKey> = (0..16u16)
        .map(|index| {
            let travel = (10 + index) as f32 / 10.0; // 1.0 ..= 2.5 exactly
            MagneticKey::new(index)
                .with(MagneticField::Travel, travel)
                .unwrap()
        })
        .collect();
    let block = MagneticBlock::new(model, keys).unwrap();
    let mut frames = block.encode().unwrap();

    // A key-mode frame (sub 7) the vendor also sends; it must not be mistaken
    // for a travel page.
    let mut mode_frame: Report = [0u8; REPORT_LEN];
    mode_frame[0] = MAGNETIC_SET_OPCODE;
    mode_frame[1] = 7;
    mode_frame[2] = 1;
    mode_frame[4] = 1;
    mode_frame[8] = 0x82; // normal + fire
    mode_frame[7] = checksum_bit7(&mode_frame);
    frames.push(mode_frame);

    assert_eq!(MagneticBlock::decode(model, &frames).unwrap(), block);
}

#[test]
fn a_gap_in_the_pages_is_refused() {
    let frames = he65_block(MagneticField::Travel, |_| 2.0).encode().unwrap();
    let mut holed = frames.clone();
    holed.remove(1);
    let err = MagneticBlock::decode(MagneticModel::HE65_V2, &holed).unwrap_err();
    assert_eq!(err, MagneticError::PageOrder { sub: 0 });
}

#[test]
fn a_block_without_a_last_page_is_refused() {
    let frames = he65_block(MagneticField::Travel, |_| 2.0).encode().unwrap();
    let mut rewritten = frames.clone();
    let last = rewritten.len() - 1;
    rewritten[last][4] = 0;
    rewritten[last][7] = checksum_bit7(&rewritten[last]);
    let err = MagneticBlock::decode(MagneticModel::HE65_V2, &rewritten).unwrap_err();
    assert_eq!(err, MagneticError::MissingLast { sub: 0 });
}

#[test]
fn a_corrupted_header_is_refused() {
    let mut frames = he65_block(MagneticField::Travel, |_| 2.0).encode().unwrap();
    frames[0][1] = 1; // sub changed after sealing
    let err = MagneticBlock::decode(MagneticModel::HE65_V2, &frames).unwrap_err();
    assert!(matches!(err, MagneticError::Checksum { .. }));

    let mut wrong_opcode = frames.clone();
    wrong_opcode[0][0] = 0x66;
    let err = MagneticBlock::decode(MagneticModel::HE65_V2, &wrong_opcode).unwrap_err();
    assert_eq!(
        err,
        MagneticError::Opcode {
            got: 0x66,
            expected: 0x65
        }
    );
}

#[test]
fn a_count_beyond_the_envelope_is_refused_on_decode() {
    // Travel 5.00 mm at 0.01 mm: 500 counts, outside 0.1..=4.0.
    let mut frame: Report = [0u8; REPORT_LEN];
    frame[0] = MAGNETIC_SET_OPCODE;
    frame[1] = MagneticField::Travel.sub();
    frame[2] = 1;
    frame[4] = 1;
    frame[8] = 0xf4;
    frame[9] = 0x01;
    frame[7] = checksum_bit7(&frame);
    let model = MagneticModel {
        keys: 8,
        precision: Precision::Mm0_01,
        top_dead_zone: false,
    };
    let err = MagneticBlock::decode(model, &[frame]).unwrap_err();
    assert!(matches!(err, MagneticError::DecodedRange { value, .. } if value == 5.0));
    assert!(err.to_string().contains("outside 0.10..=4.00 mm"));
}

#[test]
fn counts_and_millimetres_agree_with_the_vendor_multipliers() {
    assert_eq!(Precision::Mm0_01.step(), 100);
    assert_eq!(Precision::Mm0_005.step(), 200);
    assert_eq!(Precision::Mm0_001.step(), 1000);
    assert_eq!(Precision::Mm0_01.vendor_name(), "0.01mm");
    assert_eq!(Precision::from_step(200), Some(Precision::Mm0_005));
    assert_eq!(Precision::from_step(50), None);

    for (mm, precision, counts) in [
        (4.0f32, Precision::Mm0_01, 400u16),
        (4.0, Precision::Mm0_005, 800),
        (4.0, Precision::Mm0_001, 4000),
        (0.1, Precision::Mm0_01, 10),
        (0.1, Precision::Mm0_005, 20),
        (0.1, Precision::Mm0_001, 100),
        (2.8, Precision::Mm0_01, 280),
    ] {
        assert_eq!(mm_to_counts(mm, precision).unwrap(), counts);
        assert_eq!(counts_to_mm(counts, precision), mm);
    }

    // Rounding is half away from zero, and nothing wraps into a u16 silently.
    assert_eq!(mm_to_counts(0.0049, Precision::Mm0_01).unwrap(), 0);
    assert_eq!(mm_to_counts(0.0051, Precision::Mm0_01).unwrap(), 1);
    assert!(matches!(
        mm_to_counts(70.0, Precision::Mm0_001),
        Err(MagneticError::Overflow { counts: 70_000 })
    ));
    assert!(matches!(
        mm_to_counts(-1.0, Precision::Mm0_01),
        Err(MagneticError::Range { .. })
    ));
    assert!(matches!(
        mm_to_counts(f32::NAN, Precision::Mm0_01),
        Err(MagneticError::NotFinite { .. })
    ));
}

#[test]
fn a_zero_on_the_wire_reads_back_as_unset() {
    // The vendor encodes "no value" as 0 (`base_1ce4de03.pretty.js:1043-1051`),
    // so a decoded zero is `None`, and a dead zone of exactly 0.0 cannot survive
    // the trip. Documented in `MagneticBlock::decode`.
    let mut frame: Report = [0u8; REPORT_LEN];
    frame[0] = MAGNETIC_SET_OPCODE;
    frame[1] = MagneticField::DeadZone.sub();
    frame[2] = 1;
    frame[4] = 1;
    frame[7] = checksum_bit7(&frame);
    let block = MagneticBlock::decode(
        MagneticModel {
            keys: 8,
            precision: Precision::Mm0_01,
            top_dead_zone: false,
        },
        &[frame],
    )
    .unwrap();
    assert_eq!(block.keys.len(), 8);
    assert!(block.keys.iter().all(MagneticKey::is_empty));
}

#[test]
fn a_value_between_grid_points_comes_back_quantised() {
    // The wire only holds multiples of the step, so a value off the grid is
    // rounded to the nearest count and decodes to that count's millimetres.
    let model = MagneticModel {
        keys: 4,
        precision: Precision::Mm0_01,
        top_dead_zone: false,
    };
    let keys: Vec<MagneticKey> = (0..4u16)
        .map(|index| {
            MagneticKey::new(index)
                .with(MagneticField::Travel, 1.0 + index as f32 * 0.004)
                .unwrap()
        })
        .collect();
    let block = MagneticBlock::new(model, keys).unwrap();
    let decoded = MagneticBlock::decode(model, &block.encode().unwrap()).unwrap();
    // 1.004 -> 100 counts -> 1.00; 1.008 -> 101 -> 1.01.
    assert_eq!(decoded.key(0).unwrap().travel_mm, Some(1.0));
    assert_eq!(decoded.key(1).unwrap().travel_mm, Some(1.0));
    assert_eq!(decoded.key(2).unwrap().travel_mm, Some(1.01));
    assert_eq!(decoded.key(3).unwrap().travel_mm, Some(1.01));
}

#[test]
fn the_measured_ffff_sentinel_at_key_126_reads_as_unset() {
    // MEDIDO na HE65 V2 (3151:5030, gen2): `magnetic read --key 12` rebentava
    // porque o sub 0 devolvia 0xFFFF (65535 → 655.35 mm) na tecla 126. Esse
    // valor é sentinela de tecla não populada, não um curso.
    let mut payload = vec![0u8; HE65_V2_BLOCK_BYTES];
    payload[0..2].copy_from_slice(&140u16.to_le_bytes()); // tecla 0: 1.40 mm
    payload[126 * 2..126 * 2 + 2].copy_from_slice(&u16::MAX.to_le_bytes());

    let block = MagneticBlock::decode(MagneticModel::HE65_V2, &travel_frames(&payload))
        .expect("0xFFFF não pode derrubar a leitura");

    assert_eq!(block.key(0).unwrap().travel_mm, Some(1.40));
    assert_eq!(block.key(126).unwrap().travel_mm, None, "0xFFFF é 'sem valor'");
    assert_eq!(block.raw_count(126, MagneticField::Travel), Some(0xFFFF));
    assert!(block.is_unread(126));
    assert!(!block.is_unread(0));
}

#[test]
fn a_page_of_only_sentinels_decodes_without_failing() {
    let payload = vec![0xFFu8; HE65_V2_BLOCK_BYTES];
    let block = MagneticBlock::decode(MagneticModel::HE65_V2, &travel_frames(&payload))
        .expect("página só com sentinelas decodifica");
    assert!(block.keys.iter().all(|key| key.travel_mm.is_none()));
    assert!(block.keys.iter().all(|key| key.is_empty()));
}

#[test]
fn the_sentinel_round_trips_byte_for_byte() {
    let mut payload = vec![0u8; HE65_V2_BLOCK_BYTES];
    payload[0..2].copy_from_slice(&140u16.to_le_bytes());
    payload[126 * 2..126 * 2 + 2].copy_from_slice(&u16::MAX.to_le_bytes());
    payload[127 * 2..127 * 2 + 2].copy_from_slice(&250u16.to_le_bytes());

    let frames = travel_frames(&payload);
    let block = MagneticBlock::decode(MagneticModel::HE65_V2, &frames).unwrap();
    let again = block.encode().expect("encode preserva o sentinela");

    assert_eq!(again.len(), frames.len());
    for (before, after) in frames.iter().zip(again.iter()) {
        assert_eq!(before[..8], after[..8], "cabeçalho idêntico");
        assert_eq!(
            &before[MAGNETIC_HEADER_LEN..],
            &after[MAGNETIC_HEADER_LEN..],
            "payload byte a byte, 0xFFFF inclusive"
        );
    }
    assert_eq!(&again[4][8 + 14 * 2..8 + 14 * 2 + 2], &[0xFF, 0xFF]);
}

#[test]
fn a_count_of_65534_is_still_refused() {
    // 0xFFFE is not a sentinel: it is 655.34 mm at 0.01 mm and must stay an
    // out-of-range error, exactly as before.
    let mut payload = vec![0u8; 8 * 2];
    payload[0..2].copy_from_slice(&u16::MAX.to_le_bytes()); // keep the rest unset
    payload[2..4].copy_from_slice(&(u16::MAX - 1).to_le_bytes());
    let mut frame: Report = [0u8; REPORT_LEN];
    frame[0] = MAGNETIC_SET_OPCODE;
    frame[1] = MagneticField::Travel.sub();
    frame[2] = 1;
    frame[4] = 1;
    frame[8..8 + payload.len()].copy_from_slice(&payload);
    frame[7] = checksum_bit7(&frame);
    let model = MagneticModel {
        keys: 8,
        precision: Precision::Mm0_01,
        top_dead_zone: false,
    };
    let err = MagneticBlock::decode(model, &[frame]).unwrap_err();
    assert!(matches!(err, MagneticError::DecodedRange { value, .. } if value == 655.34));
    assert!(err.to_string().contains("outside 0.10..=4.00 mm"), "{err}");
}

#[test]
fn encode_refuses_an_unset_key_without_raw_when_the_block_has_raw() {
    // A decoded block carries raw bytes. If one key then loses both its value
    // and its raw count, encoding must refuse instead of writing 0 over it.
    let mut payload = vec![0u8; HE65_V2_BLOCK_BYTES];
    for key in 0..HE65_V2_KEYS as usize {
        payload[key * 2..key * 2 + 2].copy_from_slice(&140u16.to_le_bytes());
    }
    payload[126 * 2..126 * 2 + 2].copy_from_slice(&u16::MAX.to_le_bytes());
    let mut block = MagneticBlock::decode(MagneticModel::HE65_V2, &travel_frames(&payload)).unwrap();
    block.key_mut(1).unwrap().travel_mm = None;

    let err = block.encode().unwrap_err();
    assert_eq!(
        err,
        MagneticError::UnsetKey {
            field: "travel",
            index: 1
        }
    );
    assert!(err.to_string().contains("no raw reading to preserve"), "{err}");
}

#[test]
fn a_synthetic_block_pads_unset_keys_with_zero() {
    // No raw reading at all (an empty/backup-less base): zero is the vendor's
    // "not set" padding and encoding stays allowed.
    let model = MagneticModel {
        keys: 8,
        precision: Precision::Mm0_01,
        top_dead_zone: false,
    };
    let mut keys: Vec<MagneticKey> = (0..8u16).map(MagneticKey::new).collect();
    keys[0].set(MagneticField::Travel, Some(1.0)).unwrap();
    let block = MagneticBlock::new(model, keys).unwrap();
    assert!(!block.has_raw_data());
    let frames = block.encode().unwrap();
    assert_eq!(&frames[0][8 + 2..8 + 4], &[0, 0]);
}

#[test]
fn the_sentinel_helper_only_flags_zero_and_ffff() {
    assert!(is_unset_count(0));
    assert!(is_unset_count(u16::MAX));
    assert!(!is_unset_count(1));
    assert!(!is_unset_count(10));
    assert!(!is_unset_count(u16::MAX - 1));
}

/// Cut a travel payload into the codec's five `0x65` pages, for the sentinel
/// tests above.
fn travel_frames(payload: &[u8]) -> Vec<Report> {
    let pages = payload.len().div_ceil(MAGNETIC_PAGE_PAYLOAD);
    let mut frames = Vec::with_capacity(pages);
    for page in 0..pages {
        let start = page * MAGNETIC_PAGE_PAYLOAD;
        let end = (start + MAGNETIC_PAGE_PAYLOAD).min(payload.len());
        let mut frame: Report = [0u8; REPORT_LEN];
        frame[0] = MAGNETIC_SET_OPCODE;
        frame[1] = MagneticField::Travel.sub();
        frame[2] = 1;
        frame[3] = page as u8;
        frame[4] = u8::from(page + 1 == pages);
        frame[8..8 + (end - start)].copy_from_slice(&payload[start..end]);
        frame[7] = checksum_bit7(&frame);
        frames.push(frame);
    }
    frames
}

#[test]
fn the_header_is_eight_bytes_and_the_page_fifty_six() {
    assert_eq!(MAGNETIC_HEADER_LEN, 8);
    assert_eq!(MAGNETIC_PAGE_PAYLOAD, 56);
    assert_eq!(MAGNETIC_SET_OPCODE, 0x65);
    // 28 counts per full page, 16 on the fifth.
    assert_eq!(MAGNETIC_PAGE_PAYLOAD / 2, 28);
    assert_eq!(HE65_V2_BLOCK_BYTES / 2, 128);
}
