//! A área L do Nex Pro: teclas, bloco de atalho, reset de botões e de DPI,
//! LOD como índice e as capacidades do sensor.

use oemsdk_codec::buttons::{self, Action, Button};
use oemsdk_codec::dpi::{self, Sensor, Slot};
use oemsdk_codec::shortcut::{self, Event};
use oemsdk_codec::tuning;

#[test]
fn button_action_matches_the_vendor_decoder() {
    let fire = Button::fire_key(10, 2);
    assert_eq!(fire.encode(), [4, 10, 2, 69]);
    assert_eq!(
        Action::decode(&fire.encode()[..3]).expect("decode"),
        Action::FireKey {
            delay_ms: 10,
            repeat: 2
        }
    );

    let macro_button = Button::macro_slot(3, 4);
    assert_eq!(
        Action::decode(&macro_button.encode()[..3]).expect("decode"),
        Action::Macro {
            id: 3,
            loop_count: 4
        }
    );

    // Tipo 5 é atalho; o conteúdo não está nos quatro bytes.
    assert_eq!(
        Action::decode(&Button::shortcut().encode()[..3]).expect("decode"),
        Action::Shortcut
    );

    // Tipo que o vendor não decodifica vira Raw, com os bytes intactos.
    assert_eq!(
        Action::decode(&[7, 1, 2]).expect("decode"),
        Action::Raw {
            kind: 7,
            param_hi: 1,
            param_lo: 2
        }
    );
}

#[test]
fn shortcut_block_is_thirty_two_bytes_with_the_vendor_checksum() {
    let block = shortcut::combination(
        &[(shortcut::kind::KEYBOARD, 0x04)],
        shortcut::modifier::LCTRL,
    )
    .expect("block");
    // modificador down, tecla down, tecla up, modificador up.
    assert_eq!(block[0], 4);
    assert_eq!(&block[1..4], &[0x80, 0x01, 0x00]);
    assert_eq!(&block[4..7], &[0x81, 0x04, 0x00]);
    assert_eq!(&block[7..10], &[0x41, 0x04, 0x00]);
    assert_eq!(&block[10..13], &[0x40, 0x01, 0x00]);
    assert_eq!(block[13], 0xC5);
    assert!(block[14..].iter().all(|b| *b == 0));

    let events = shortcut::decode_block(&block).expect("decode");
    assert_eq!(events.len(), 4);
    assert_eq!(events[0], Event::down(shortcut::kind::MODIFIER, 1));
    assert!(events[1].down, "a tecla desce depois do modificador");
    assert!(!events[2].down, "e sobe na ordem inversa");

    // Checksum trocado é recusado, não aceito em silêncio.
    let mut broken = block;
    broken[13] ^= 0xFF;
    assert!(shortcut::decode_block(&broken).is_err());
}

#[test]
fn shortcut_block_refuses_more_than_ten_events() {
    let events: Vec<Event> = (0..11)
        .map(|i| Event::down(shortcut::kind::KEYBOARD, i))
        .collect();
    assert!(shortcut::encode_block(&events).is_err());
    // Cinco teclas com down e up cabem exatamente nos 30 bytes.
    let five: Vec<Event> = (0..5)
        .flat_map(|i| {
            [
                Event::down(shortcut::kind::KEYBOARD, i),
                Event::up(shortcut::kind::KEYBOARD, i),
            ]
        })
        .collect();
    assert!(shortcut::encode_block(&five).is_ok());
}

#[test]
fn button_reset_plan_walks_the_twelve_registers() {
    let mut defaults = [Button::DISABLED; 12];
    defaults[0] = Button {
        kind: 1,
        param_hi: 1,
        param_lo: 0,
    };
    let plan = buttons::reset_plan(&defaults);
    assert_eq!(plan.len(), 12);
    assert_eq!(plan[0], (96, [1, 1, 0, 83]));
    assert_eq!(plan[1].0, 100);
    assert_eq!(plan[11], (140, [0, 0, 0, 85]));
}

#[test]
fn dpi_reset_follows_reset_values_and_keeps_empty_slots() {
    let slots = vec![Slot { x: 1_200, y: 1_200 }; 8];
    let (current, after) = dpi::reset_slots(
        &slots,
        6,
        2,
        &[800, 1_600, 3_200, 6_400, 12_000, 400],
        Some(1),
        Sensor::Paw3395,
    )
    .expect("reset");
    assert_eq!(current, 1);
    assert_eq!(after[0], Slot { x: 800, y: 800 });
    assert_eq!(after[5], Slot { x: 400, y: 400 });
    assert_eq!(after[6].x, 1_200, "fora de dpiMax não é tocado");

    let (_, with_empty) = dpi::reset_slots(
        &[
            Slot { x: 1_200, y: 1_200 },
            Slot { x: 0, y: 0 },
            Slot { x: 800, y: 800 },
        ],
        3,
        0,
        &[800, 1_600, 3_200],
        None,
        Sensor::Paw3395,
    )
    .expect("reset");
    assert_eq!(with_empty[1].x, 0);

    // Tabela de valores com tamanho errado e valor fora da faixa são recusados.
    assert!(dpi::reset_slots(&slots, 6, 2, &[800], None, Sensor::Paw3395).is_err());
    assert!(dpi::reset_slots(&slots, 6, 2, &[60_000; 6], None, Sensor::Paw3395).is_err());
}

#[test]
fn lod_is_an_index_not_millimetres() {
    let paw3395 = Sensor::Paw3395.capabilities().expect("3395");
    assert_eq!(tuning::lod_index(&paw3395, 1.0).ok(), Some(0));
    assert_eq!(tuning::lod_index(&paw3395, 2.0).ok(), Some(1));
    assert_eq!(tuning::lod_mm(&paw3395, 1).ok(), Some(2.0));
    // 0,7 mm não existe no PAW3395.
    assert!(tuning::lod_index(&paw3395, 0.7).is_err());

    let paw3950 = Sensor::Paw3950.capabilities().expect("3950");
    assert_eq!(tuning::lod_index(&paw3950, 0.7).ok(), Some(0));

    // A faixa do byte: 0..=2 aceito, 3 recusado (a versão anterior recusava 0).
    assert!(tuning::lod_byte(0).is_ok());
    assert!(tuning::lod_byte(2).is_ok());
    assert!(tuning::lod_byte(3).is_err());
}

#[test]
fn sensor_capabilities_come_from_the_vendor_table() {
    let paw3395 = Sensor::Paw3395.capabilities().expect("3395");
    assert!(paw3395.motion_sync && paw3395.fps_20000 && paw3395.angle_tune);
    assert_eq!(paw3395.lift_levels, &[1.0, 2.0]);
    // O PAW3370 não está em `nC`: nada de inventar capacidades.
    assert!(Sensor::Paw3370.capabilities().is_none());
}

#[test]
fn angle_range_is_plus_minus_ninety() {
    assert_eq!(tuning::angle_to_byte_checked(-90).ok(), Some(0xA6));
    assert_eq!(tuning::angle_to_byte_checked(90).ok(), Some(0x5A));
    assert_eq!(tuning::angle_from_byte(0xA6), -90);
    assert!(tuning::angle_to_byte_checked(91).is_err());
    assert!(tuning::angle_to_byte_checked(-91).is_err());
}

#[test]
fn sensor_mode_only_has_lp_and_hp() {
    assert_eq!(tuning::SensorMode::from_u8(0).map(|m| m.label()), Ok("LP"));
    assert_eq!(tuning::SensorMode::from_u8(1).map(|m| m.label()), Ok("HP"));
    // "Corded" é derivado (cabo, 20K ou ≥ 2000 Hz), não um byte.
    assert!(tuning::SensorMode::from_u8(2).is_err());
}
