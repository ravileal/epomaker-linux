//! A área L do mouse: teclas, desempenho, sensor e as duas recusas.
//!
//! Cada teste confere fio e semântica: o frame que sai é o que o vendor monta e
//! o decoder devolve o mesmo valor. Nada aqui abre HID.

use ch585_codec::buttons::{self, Action, DEFAULT_LEFT, KEYCODE_LEN, KEY_COUNT};
use ch585_codec::dpi::{self, DpiBlock, DpiRange, DpiSlot};
use ch585_codec::performance::{self, KeyResponse};
use ch585_codec::sensor::{self, SensorProfile};
use ch585_codec::{Error, Frame, Opcode, REPORT_LEN};

/// `[op, …]` com o checksum da família em 7.
fn sealed(prefix: &[u8]) -> [u8; REPORT_LEN] {
    let mut out = [0u8; REPORT_LEN];
    out[..prefix.len()].copy_from_slice(prefix);
    let sum = out[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    out[7] = 0xFFu8.wrapping_sub(sum);
    out
}

#[test]
fn button_frame_is_opcode_key_then_four_code_bytes() {
    let action = Action::FireKey {
        target: 0xF1,
        delay_ms: 20,
        repeat: 2,
    };
    let frame = buttons::set_key(0, 3, &action).expect("set_key");
    assert_eq!(
        frame.report(),
        &sealed(&[0x00, 0x03, 0, 0, 0, 0, 0, 0, 0x0B, 0xF1, 0x14, 0x02])
    );
    assert_eq!(frame.report()[8..12], [0x0B, 0xF1, 0x14, 0x02]);
    assert_eq!(
        Action::decode(&frame.report()[8..12]).expect("decode"),
        action
    );
}

#[test]
fn button_profile_is_validated_but_not_written() {
    // O perfil entra só na validação: `setButton` não o põe no frame.
    let a = buttons::set_key(0, 1, &Action::Disabled).expect("perfil 0");
    let b = buttons::set_key(7, 1, &Action::Disabled).expect("perfil 7");
    assert_eq!(a.report(), b.report());
    assert!(matches!(
        buttons::set_key(8, 1, &Action::Disabled),
        Err(Error::ProfileOutOfRange(8))
    ));
    assert!(matches!(
        buttons::set_key(0, KEY_COUNT as u8, &Action::Disabled),
        Err(Error::KeyOutOfRange(_))
    ));
}

#[test]
fn combination_carries_at_most_three_codes() {
    let action = Action::Combination([0x05, 0x06, 0x00]);
    assert_eq!(action.encode(), [0x00, 0x05, 0x06, 0x00]);
    assert_eq!(Action::decode(&action.encode()).expect("decode"), action);
    // Todo zero é o desligado, como `$k.disabled()`.
    assert_eq!(
        Action::decode(&[0, 0, 0, 0]).expect("decode"),
        Action::Disabled
    );
}

#[test]
fn unknown_keycode_kind_is_refused_with_the_number() {
    // Tipo 13 (LED) existe no enum `Zk` e não tem construtor em `$k`.
    match Action::decode(&[13, 1, 2, 0]) {
        Err(Error::Unsupported(why)) => assert!(why.contains("13") || why.contains("LED")),
        other => panic!("esperava recusa tipada, veio {other:?}"),
    }
}

#[test]
fn get_all_buttons_reads_sixteen_keys() {
    // Leitura do vendor: 16 grupos a partir do byte 0, sem descartar cabeçalho.
    let mut raw = [0u8; REPORT_LEN];
    for key in 0..KEY_COUNT {
        let at = key * KEYCODE_LEN;
        let code = if key == 1 { DEFAULT_LEFT } else { [0, 0, 0, 0] };
        raw[at..at + KEYCODE_LEN].copy_from_slice(&code);
    }
    let parsed = buttons::parse_all(&raw).expect("parse_all");
    assert_eq!(parsed[1], Action::MouseAction { code: 240 });
    assert_eq!(parsed[2], Action::Disabled);
    assert_eq!(parsed.len(), KEY_COUNT);

    // O eco do pedido é reconhecido e não é confundido com teclas.
    let mut echo = [0u8; REPORT_LEN];
    echo[0] = 0x81;
    echo[1] = 2;
    assert!(buttons::is_stale_echo(&echo, 2));
    assert!(!buttons::is_stale_echo(&echo, 0));
}

#[test]
fn reset_all_is_one_frame_per_key() {
    let mut defaults = [[0u8; KEYCODE_LEN]; KEY_COUNT];
    for (i, slot) in defaults.iter_mut().enumerate() {
        *slot = if i == 0 { DEFAULT_LEFT } else { [0, 0, 0, 0] };
    }
    let plan = buttons::reset_all(0, &defaults).expect("reset_all");
    assert_eq!(plan.len(), KEY_COUNT);
    assert_eq!(plan[0].report()[1], 0);
    assert_eq!(plan[1].report()[1], 1);
    assert_eq!(plan[1].report()[8..12], [0, 0, 0, 0]);
}

#[test]
fn performance_bytes_reproduce_the_vendor_clamp() {
    assert_eq!(
        performance::set_debounce(0).expect("debounce").report(),
        &sealed(&[0x04, 0x01])
    );
    assert_eq!(
        performance::set_wheel_release(0).expect("wheel").report(),
        &sealed(&[0x05, 0x01])
    );
    assert_eq!(
        performance::set_always_fire_seconds(0)
            .expect("downcount")
            .report(),
        &sealed(&[0x0B, 0x01])
    );
    assert_eq!(
        performance::set_key_response(KeyResponse::Extreme)
            .expect("response")
            .report(),
        &sealed(&[0x0C, 0x01])
    );
    assert_eq!(
        performance::parse_key_response(&sealed(&[0x8C, 0x02])).expect("parse"),
        KeyResponse::Stable
    );
}

#[test]
fn sensor_bytes_and_the_angle_sign() {
    assert_eq!(
        sensor::set_lift_cutoff(&SensorProfile::PAW3395, 1)
            .expect("lod")
            .report(),
        &sealed(&[0x11, 0x01])
    );
    assert!(matches!(
        sensor::set_lift_cutoff(&SensorProfile::PAW3395, 2),
        Err(Error::ValueOutOfRange { max: 1, .. })
    ));
    assert!(matches!(
        sensor::set_lift_cutoff(&SensorProfile::PAW3311, 0),
        Err(Error::Unsupported(_))
    ));
    assert_eq!(
        sensor::set_angle_tune(-15).expect("angle").report()[1],
        0xF1
    );
    assert_eq!(
        sensor::parse_angle(&sealed(&[0x98, 0xF1])).expect("parse"),
        -15
    );
    assert!(matches!(
        sensor::set_angle_tune(-91),
        Err(Error::ValueOutOfRange { .. })
    ));
    // Motion sync existe no PAW3395 e não no PAW3311 (`nC`).
    assert!(sensor::set_motion_sync(Some(&SensorProfile::PAW3395), true).is_ok());
    assert!(sensor::set_motion_sync(Some(&SensorProfile::PAW3311), true).is_err());
    assert!(sensor::set_line_correction(Some(&SensorProfile::S205), true).is_err());
}

#[test]
fn kill_mode_is_the_20k_frame() {
    assert_eq!(
        sensor::set_kill_mode(true).expect("kill").report(),
        sensor::set_fps_20000(None, true).expect("fps").report()
    );
}

#[test]
fn sensor_mode_and_sensitivity_refuse() {
    assert!(matches!(
        sensor::set_sensor_mode(1),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        sensor::set_sensitivity(50, 50),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn dpi_reset_keeps_empty_slots_and_sets_the_current_one() {
    let mut before = DpiBlock {
        current: 2,
        count: 4,
        ..DpiBlock::default()
    };
    before.slots[0] = DpiSlot::symmetric(1_200, [1, 2, 3]);
    before.slots[1] = DpiSlot::symmetric(2_000, [0, 0, 0]);
    before.slots[2] = DpiSlot::symmetric(3_200, [4, 5, 6]);
    before.slots[3] = DpiSlot::symmetric(0, [0, 0, 0]); // desligado, fora do current
    let after = DpiBlock::reset(
        &before,
        &[800, 1_600, 3_200, 6_400],
        Some(1),
        &DpiRange::CH585_CLICK,
    )
    .expect("reset");
    assert_eq!(after.current, 1);
    assert_eq!(after.slots[0].x, 800);
    assert_eq!(after.slots[0].rgb, [1, 2, 3], "a cor do slot é preservada");
    assert_eq!(after.slots[1].x, 1_600);
    assert_eq!(after.slots[2].x, 3_200);
    // Slot desligado que não é o current fica como está (`e.x === 0 && t !== p`).
    assert_eq!(after.slots[3].x, 0);
    // Tamanho errado de tabela é recusado, não truncado.
    assert!(DpiBlock::reset(&before, &[800], Some(0), &DpiRange::CH585_CLICK).is_err());
    let frame = dpi::set(0, &after, None).expect("set");
    assert_eq!(frame.opcode(), Opcode::SetSensorDpi.wire());
    assert_eq!(&frame.report()[2..4], &[1, 4]);
}

#[test]
fn every_new_opcode_round_trips_through_from_wire() {
    for op in [
        Opcode::SetButton,
        Opcode::GetAllButtons,
        Opcode::SetDebounce,
        Opcode::GetDebounce,
        Opcode::SetWheelReleaseTime,
        Opcode::GetWheelReleaseTime,
        Opcode::SetDowncount,
        Opcode::GetDowncount,
        Opcode::SetKeyResponse,
        Opcode::GetKeyResponse,
        Opcode::SetLiftCutoff,
        Opcode::GetLiftCutoff,
        Opcode::SetLineCorrection,
        Opcode::GetLineCorrection,
        Opcode::SetRippleControl,
        Opcode::GetRippleControl,
        Opcode::SetMotionSync,
        Opcode::GetMotionSync,
        Opcode::SetFps20000,
        Opcode::GetFps20000,
        Opcode::SetAngleTune,
        Opcode::GetAngleTune,
    ] {
        assert_eq!(Opcode::from_wire(op.wire()), Some(op));
        let frame = Frame::command(op, &[1]).expect("frame");
        frame.verify_checksum().expect("checksum");
    }
}
