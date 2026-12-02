//! O protocolo sobre um transporte de mentira: cada teste confere os bytes que
//! saíram e o que o decodificador tirou da resposta.
//!
//! O `Mock` não tem regra nenhuma: ele guarda o que foi enviado e devolve o que
//! foi enfileirado. Quem valida é o codec.

use std::collections::VecDeque;

use oemsdk_codec::buttons::Button;
use oemsdk_codec::dpi::{self, Color, Sensor, Slot};
use oemsdk_codec::lighting::DpiLight;
use oemsdk_codec::rate::Rate;
use oemsdk_codec::tuning::SensorMode;
use oemsdk_codec::{
    regs, Cmd, Device, Error, Frame, Pairing, Profile, Request, Response, Transport,
};

/// Transporte de mentira: guarda enviados, devolve respostas enfileiradas.
struct Mock {
    sent: Vec<Frame>,
    replies: VecDeque<Frame>,
}

impl Mock {
    fn new() -> Mock {
        Mock {
            sent: Vec::new(),
            replies: VecDeque::new(),
        }
    }

    /// Resposta com `cmd`, `status`, `addr` e payload, com checksum válido.
    fn reply(&mut self, cmd: Cmd, status: u8, addr: u16, payload: &[u8]) {
        let mut frame = [0u8; 16];
        frame[0] = cmd.as_u8();
        frame[1] = status;
        frame[2] = (addr >> 8) as u8;
        frame[3] = addr as u8;
        frame[4] = payload.len() as u8;
        frame[5..5 + payload.len()].copy_from_slice(payload);
        let sum = frame[..15].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        frame[15] = 85u8.wrapping_sub(sum).wrapping_sub(8);
        self.replies.push_back(frame);
    }

    fn last(&self) -> &Frame {
        self.sent.last().expect("nada foi enviado")
    }
}

impl Transport for Mock {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        self.sent.push(*frame);
        Ok(())
    }

    fn recv(&mut self) -> Result<Frame, Error> {
        self.replies
            .pop_front()
            .ok_or_else(|| Error::Transport("sem resposta enfileirada".into()))
    }
}

// ---- estado -------------------------------------------------------------

#[test]
fn battery_decodes_percent_charging_and_voltage() {
    let mut mock = Mock::new();
    // level 88, charging 1, tensão 0x0D20 — `getBattery`, :78691
    mock.reply(Cmd::BatteryLevel, 0, 0, &[88, 1, 0x0D, 0x20]);
    let mut device = Device::new(mock);

    let battery = device.battery().unwrap();
    assert_eq!(battery.percent, 88);
    assert!(battery.charging);
    assert_eq!(battery.voltage, 0x0D20);
    assert!(battery.is_plausible());

    let sent = device.transport().last();
    assert_eq!(sent[0], 0x04);
    assert_eq!(sent[15], 0x49);
}

#[test]
fn twelve_volt_battery_level_is_flagged_as_implausible() {
    let mut mock = Mock::new();
    mock.reply(Cmd::BatteryLevel, 0, 0, &[200, 0, 0, 0]);
    let mut device = Device::new(mock);
    assert!(!device.battery().unwrap().is_plausible());
}

#[test]
fn online_reads_awake_flag_and_rf_address() {
    let mut mock = Mock::new();
    // `rfAddress: [data[6], data[7], data[8]]` — :79885
    mock.reply(Cmd::DeviceOnLine, 0, 0, &[1, 0xAA, 0xBB, 0xCC]);
    let mut device = Device::new(mock);

    let online = device.online().unwrap();
    assert!(online.awake);
    assert_eq!(online.rf_address, [0xAA, 0xBB, 0xCC]);
}

#[test]
fn identity_comes_from_bytes_nine_ten_eleven() {
    let mut mock = Mock::new();
    // `cid: data[9], mid: data[10], type: data[11]` — :79842
    mock.reply(Cmd::EncryptionData, 0, 0, &[0, 0, 0, 0, 0x12, 0x34, 0x02]);
    let mut device = Device::new(mock);

    let identity = device.identity([1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    assert_eq!(identity.cid, 0x12);
    assert_eq!(identity.mid, 0x34);
    assert_eq!(identity.kind, 0x02);

    // o nonce do chamador ocupa os 8 bytes de payload
    let sent = *device.transport().last();
    assert_eq!(&sent[5..13], &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(sent[4], 8);
}

#[test]
fn firmware_version_formats_like_the_vendor() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadVersionID, 0, 0, &[1, 0x0C]);
    let mut device = Device::new(mock);

    let version = device.firmware().unwrap();
    assert_eq!((version.major, version.minor), (1, 0x0C));
    assert_eq!(version.display(), "v1.0c");
}

#[test]
fn dongle_version_one_zero_shortcut() {
    let mut mock = Mock::new();
    // `if (t.data[1] === 1) return {major:1, minor:0}` — :79848
    mock.reply(Cmd::GetDongleVersion, 1, 0, &[]);
    let mut device = Device::new(mock);
    assert_eq!(device.dongle_version().unwrap().display(), "v1.00");
}

#[test]
fn profile_read_and_the_no_multi_profile_case() {
    let mut mock = Mock::new();
    mock.reply(Cmd::GetCurrentConfig, 0, 0, &[2]);
    let mut device = Device::new(mock);
    assert_eq!(
        device.profile().unwrap(),
        Profile {
            index: 2,
            multi_profile: true
        }
    );

    let mut mock = Mock::new();
    mock.reply(Cmd::GetCurrentConfig, 1, 0, &[]);
    let mut device = Device::new(mock);
    assert_eq!(
        device.profile().unwrap(),
        Profile {
            index: 0,
            multi_profile: false
        }
    );
}

#[test]
fn profile_out_of_range_is_refused_before_any_bytes_leave() {
    let mut device = Device::new(Mock::new());
    assert_eq!(device.set_profile(4), Err(Error::ProfileOutOfRange(4)));
    assert!(device.transport().sent.is_empty());
}

#[test]
fn set_profile_writes_one_payload_byte() {
    let mut mock = Mock::new();
    mock.reply(Cmd::SetCurrentConfig, 0, 0, &[3]);
    let mut device = Device::new(mock);
    device.set_profile(3).unwrap();

    let sent = device.transport().last();
    assert_eq!(sent[0], 0x0F);
    assert_eq!(sent[4], 1);
    assert_eq!(sent[5], 3);
}

#[test]
fn pairing_state_maps_the_vendor_switch() {
    for (byte, expected) in [
        (1u8, "pairing"),
        (2u8, "fail"),
        (3u8, "success"),
        (9u8, "fail"),
    ] {
        let mut mock = Mock::new();
        mock.reply(Cmd::GetPairState, 0, 0, &[byte, 20]);
        let mut device = Device::new(mock);
        let pairing = device.pair_state().unwrap();
        let label = match pairing.state {
            oemsdk_codec::status::PairState::Pairing => "pairing",
            oemsdk_codec::status::PairState::Success => "success",
            oemsdk_codec::status::PairState::Fail => "fail",
        };
        assert_eq!(label, expected);
        assert_eq!(pairing.remaining_seconds, 20);
    }
    // o construtor de Pairing também aceita a resposta crua
    let mut frame = [0u8; 16];
    frame[0] = 6;
    frame[4] = 2;
    frame[5] = 3;
    frame[6] = 5;
    let sum = frame[..15].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    frame[15] = 85u8.wrapping_sub(sum).wrapping_sub(8);
    let pairing = Pairing::parse(&Response::parse(&frame).unwrap()).unwrap();
    assert_eq!(pairing.state, oemsdk_codec::status::PairState::Success);
    assert_eq!(pairing.remaining_seconds, 5);
}

#[test]
fn status_push_decodes_every_flag() {
    // `handleStatusChanged`, :77009 — bit 1 DPI, 2 rate, 4 config, 8 dpiLight,
    // 32 decorLight, 64 battery
    let mut mock = Mock::new();
    mock.reply(Cmd::StatusChanged, 0, 0, &[1 | 2 | 4 | 8 | 32 | 64]);
    let response = device_response(&mut mock);
    let push = Device::<Mock>::status_push(&response).unwrap();
    assert!(push.dpi_changed && push.report_rate_changed && push.config_changed);
    assert!(push.dpi_light_changed && push.decor_light_changed && push.battery_changed);

    let mut mock = Mock::new();
    mock.reply(Cmd::StatusChanged, 0, 0, &[8]);
    let response = device_response(&mut mock);
    let push = Device::<Mock>::status_push(&response).unwrap();
    assert!(push.dpi_light_changed);
    assert!(!push.dpi_changed);
}

/// Pega a resposta enfileirada sem passar por um método do `Device`.
fn device_response(mock: &mut Mock) -> Response {
    Response::parse(&mock.replies.pop_front().expect("fila vazia")).unwrap()
}

#[test]
fn long_range_unsupported_is_an_error() {
    let mut mock = Mock::new();
    // `t.data[1] === 1` → "Device does not support long-range mode" — :78785
    mock.reply(Cmd::GetLongRange, 1, 0, &[]);
    let mut device = Device::new(mock);
    assert_eq!(device.long_range(), Err(Error::Unsupported));

    let mut mock = Mock::new();
    mock.reply(Cmd::GetLongRange, 0, 0, &[1]);
    let mut device = Device::new(mock);
    assert!(device.long_range().unwrap());
}

#[test]
fn set_long_range_sends_ten_payload_bytes() {
    let mut mock = Mock::new();
    mock.reply(Cmd::SetLongRange, 0, 0, &[]);
    let mut device = Device::new(mock);
    device.set_long_range(true).unwrap();

    let sent = device.transport().last();
    assert_eq!(sent[0], 22);
    assert_eq!(sent[4], 10);
    assert_eq!(sent[5], 1);
    assert_eq!(&sent[6..15], &[0u8; 9]);
}

#[test]
fn dongle_led_mode_reads_byte_five_and_writes_three_red_leds() {
    let mut mock = Mock::new();
    mock.reply(Cmd::GetDongleRgb, 0, 0, &[4]);
    let mut device = Device::new(mock);
    assert_eq!(device.dongle_led_mode().unwrap(), 4);

    let mut mock = Mock::new();
    mock.reply(Cmd::SetDongleRgb, 0, 0, &[]);
    let mut device = Device::new(mock);
    device.set_dongle_led_mode(2).unwrap();

    let sent = device.transport().last();
    assert_eq!(sent[0], 20);
    assert_eq!(sent[4], 10);
    // modo 2 e três triplas 255,0,0 — `setDongleLEDMode`, :78837
    assert_eq!(&sent[5..15], &[2, 255, 0, 0, 255, 0, 0, 255, 0, 0]);
}

#[test]
fn enter_pair_reproduces_the_vendor_frame() {
    let mut mock = Mock::new();
    mock.reply(Cmd::DongleEnterPair, 0, 0, &[]);
    let mut device = Device::new(mock);
    device.enter_pair(0x21).unwrap();

    let sent = *device.transport().last();
    assert_eq!(
        sent,
        [
            0x05, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x21, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x25
        ]
    );
}

// ---- report rate --------------------------------------------------------

#[test]
fn every_rate_round_trips_through_its_code() {
    for rate in Rate::ALL {
        assert_eq!(Rate::from_code(rate.code()).unwrap(), rate);
        assert_eq!(Rate::from_hz(rate.hz()).unwrap(), rate);
    }
    let table: Vec<(u8, u32)> = Rate::ALL.iter().map(|r| (r.code(), r.hz())).collect();
    // `Lj` — :77965
    assert_eq!(
        table,
        vec![
            (8, 125),
            (4, 250),
            (2, 500),
            (1, 1000),
            (16, 2000),
            (32, 4000),
            (64, 8000)
        ]
    );
}

#[test]
fn unknown_report_rate_is_refused() {
    assert_eq!(
        Rate::from_hz(3000),
        Err(Error::UnsupportedRate { hz: 3000 })
    );
    assert_eq!(Rate::from_hz(750), Err(Error::UnsupportedRate { hz: 750 }));
    assert_eq!(Rate::from_code(3), Err(Error::UnknownRateCode(3)));
    assert_eq!(Rate::from_code(0x80), Err(Error::UnknownRateCode(0x80)));
}

#[test]
fn set_polling_rate_writes_the_mirrored_pair() {
    let mut mock = Mock::new();
    mock.reply(Cmd::WriteFlashData, 0, 0, &[1, 84]);
    let mut device = Device::new(mock);
    device.set_polling_rate(Rate::Hz1000).unwrap();

    let sent = device.transport().last();
    assert_eq!(&sent[0..7], &[0x07, 0x00, 0x00, 0x00, 0x02, 0x01, 0x54]);
    assert_eq!(sent[15], 0xEF);
}

#[test]
fn polling_rate_reads_the_first_config_byte() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, regs::REPORT_RATE, &[64]);
    let mut device = Device::new(mock);
    assert_eq!(device.polling_rate().unwrap(), Rate::Hz8000);

    let sent = device.transport().last();
    assert_eq!(&sent[0..5], &[0x08, 0x00, 0x00, 0x00, 0x01]);
}

// ---- DPI ----------------------------------------------------------------

#[test]
fn dpi_slots_are_byte_exact_from_the_vendor_formula() {
    // `Fj.encodeSlotXY` — :77885
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3395, 400, 400).unwrap(),
        [0x07, 0x07, 0x00, 0x47]
    );
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3395, 800, 800).unwrap(),
        [0x0F, 0x0F, 0x00, 0x37]
    );
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3395, 1600, 1600).unwrap(),
        [0x1F, 0x1F, 0x00, 0x17]
    );
    // 26 000 é o fim da primeira faixa (passo 50, DPIex 0)
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3395, 26_000, 26_000).unwrap(),
        [0x07, 0x07, 0x88, 0xBF]
    );
    // 26 100 abre a segunda faixa (DPIex 17 → dois bits de escala)
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3395, 26_100, 26_100).unwrap(),
        [0x04, 0x04, 0x55, 0xF8]
    );
    // e o topo do sensor
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3395, 52_000, 52_000).unwrap(),
        [0x07, 0x07, 0x99, 0xAE]
    );
}

#[test]
fn dpi_slots_round_trip_across_the_range_boundaries() {
    for sensor in [Sensor::Paw3395, Sensor::Paw3370, Sensor::Paw3950] {
        let ranges = sensor.ranges();
        let mut probes: Vec<u16> = Vec::new();
        for range in ranges {
            probes.push(range.min);
            probes.push(range.max);
        }
        probes.push(800);
        for probe in probes {
            if probe < sensor.min_dpi() || probe > sensor.max_dpi() {
                continue;
            }
            let bytes = dpi::encode_slot(sensor, probe, probe).unwrap();
            let slot = dpi::decode_slot(sensor, &bytes).unwrap();
            // nas bordas de faixa o valor pode cair no passo vizinho; o que não
            // pode é perder mais que o passo da primeira faixa
            let step = ranges[0].step as i32;
            assert!(
                (slot.x as i32 - probe as i32).abs() < step,
                "{sensor:?} {probe} → {}",
                slot.x
            );
            assert_eq!(slot.x, slot.y);
        }
    }
}

#[test]
fn dpi_inside_the_first_range_round_trips_exactly() {
    for probe in [400u16, 800, 1200, 1600, 3200, 6400, 12_800, 25_600] {
        let bytes = dpi::encode_slot(Sensor::Paw3395, probe, probe).unwrap();
        let slot = dpi::decode_slot(Sensor::Paw3395, &bytes).unwrap();
        assert_eq!(slot, Slot { x: probe, y: probe });
    }
}

#[test]
fn dpi_out_of_range_is_refused_at_both_ends() {
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3395, 49, 800),
        Err(Error::DpiOutOfRange {
            value: 49,
            min: 50,
            max: 52_000
        })
    );
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3395, 800, 52_001),
        Err(Error::DpiOutOfRange {
            value: 52_001,
            min: 50,
            max: 52_000
        })
    );
    // o mesmo topo em outro sensor é outra faixa: 3950 vai até 60 000
    assert!(dpi::encode_slot(Sensor::Paw3950, 52_001, 52_001).is_ok());
    assert_eq!(
        dpi::encode_slot(Sensor::Paw3370, 40_000, 40_000),
        Err(Error::DpiOutOfRange {
            value: 40_000,
            min: 50,
            max: 38_000
        })
    );
}

#[test]
fn dpi_off_grid_rounds_like_the_vendor() {
    // `dpiToEepromValue` não confere passo: arredonda (`Math.round`) — :77931
    let bytes = dpi::encode_slot(Sensor::Paw3395, 26_005, 26_005).unwrap();
    assert_eq!(dpi::decode_slot(Sensor::Paw3395, &bytes).unwrap().x, 26_000);
    let bytes = dpi::encode_slot(Sensor::Paw3395, 805, 805).unwrap();
    assert_eq!(dpi::decode_slot(Sensor::Paw3395, &bytes).unwrap().x, 800);
}

#[test]
fn dpi_color_is_three_channels_plus_checksum() {
    let red = Color { r: 255, g: 0, b: 0 };
    assert_eq!(dpi::encode_color(red), [0xFF, 0x00, 0x00, 0x56]);
    assert_eq!(dpi::decode_color(&[0xFF, 0x00, 0x00, 0x56]).unwrap(), red);
    let black = Color { r: 0, g: 0, b: 0 };
    assert_eq!(dpi::encode_color(black), [0, 0, 0, 85]);
    assert!(matches!(
        dpi::decode_color(&[0xFF, 0x00, 0x00, 0x00]),
        Err(Error::Checksum { .. })
    ));
}

#[test]
fn dpi_slot_read_and_write_use_the_right_offsets() {
    let mut mock = Mock::new();
    // slot 0 → offset 12 (0x0C)
    mock.reply(Cmd::ReadFlashData, 0, 12, &[0x0F, 0x0F, 0x00, 0x37]);
    let mut device = Device::new(mock);
    assert_eq!(device.dpi_slot(0).unwrap(), Slot { x: 800, y: 800 });
    let sent = device.transport().last();
    assert_eq!(&sent[0..5], &[0x08, 0x00, 0x00, 0x0C, 0x04]);

    let mut mock = Mock::new();
    mock.reply(Cmd::WriteFlashData, 0, 0x18, &[]);
    let mut device = Device::new(mock);
    device
        .set_dpi_slot(
            3,
            Slot {
                x: 26_100,
                y: 26_100,
            },
        )
        .unwrap();
    let sent = device.transport().last();
    // 12 + 3 * 4 = 24 = 0x18
    assert_eq!(&sent[0..5], &[0x07, 0x00, 0x00, 0x18, 0x04]);
    assert_eq!(&sent[5..9], &[0x04, 0x04, 0x55, 0xF8]);
}

#[test]
fn dpi_slot_index_out_of_range_is_refused() {
    let mut device = Device::new(Mock::new());
    assert_eq!(device.dpi_slot(8), Err(Error::SlotOutOfRange(8)));
    assert_eq!(
        device.set_dpi_slot(8, Slot { x: 800, y: 800 }),
        Err(Error::SlotOutOfRange(8))
    );
    assert!(device.transport().sent.is_empty());
}

#[test]
fn current_and_max_dpi_are_slot_indexes() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, regs::CURRENT_DPI, &[3]);
    mock.reply(Cmd::ReadFlashData, 0, regs::MAX_DPI, &[6]);
    let mut device = Device::new(mock);
    assert_eq!(device.current_dpi().unwrap(), 3);
    assert_eq!(device.max_dpi().unwrap(), 6);

    assert_eq!(
        device.set_current_dpi(8),
        Err(Error::SlotIndex {
            field: "currentDpi",
            value: 8,
            min: 0,
            max: 7
        })
    );
    assert_eq!(
        device.set_max_dpi(0),
        Err(Error::SlotIndex {
            field: "dpiMax",
            value: 0,
            min: 1,
            max: 8
        })
    );
    assert_eq!(
        device.set_max_dpi(9),
        Err(Error::SlotIndex {
            field: "dpiMax",
            value: 9,
            min: 1,
            max: 8
        })
    );
}

// ---- iluminação ---------------------------------------------------------

#[test]
fn dpi_light_writes_four_registers_in_vendor_order() {
    let mut mock = Mock::new();
    for _ in 0..4 {
        mock.reply(Cmd::WriteFlashData, 0, 0, &[]);
    }
    let mut device = Device::new(mock);
    device
        .set_dpi_light(DpiLight {
            mode: 1,
            brightness_level: 8,
            speed_level: 3,
            enabled: true,
        })
        .unwrap();

    let sent = &device.transport().sent;
    assert_eq!(sent.len(), 4);
    // modo 1
    assert_eq!(&sent[0][2..6], &[0x00, 76, 0x02, 1]);
    // brilho 8 * 25 = 200, espelho 85 - 200 = 141
    assert_eq!(&sent[1][2..6], &[0x00, 78, 0x02, 200]);
    assert_eq!(sent[1][6], 141);
    // velocidade 3
    assert_eq!(&sent[2][2..6], &[0x00, 80, 0x02, 3]);
    // chave 1
    assert_eq!(&sent[3][2..6], &[0x00, 82, 0x02, 1]);
}

#[test]
fn dpi_light_reads_levels_back_with_the_vendor_saturation() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, regs::DPI_LIGHT_MODE, &[2]);
    mock.reply(Cmd::ReadFlashData, 0, regs::DPI_LIGHT_BRIGHTNESS, &[250]);
    mock.reply(Cmd::ReadFlashData, 0, regs::DPI_LIGHT_SPEED, &[0]);
    mock.reply(Cmd::ReadFlashData, 0, regs::DPI_LIGHT_SWITCH, &[1]);
    let mut device = Device::new(mock);

    let light = device.dpi_light().unwrap();
    assert_eq!(light.mode, 2);
    assert_eq!(light.brightness_level, 10); // 250 / 25
    assert_eq!(light.speed_level, 1); // `n || 1`
    assert!(light.enabled);
}

#[test]
fn dpi_light_refuses_invalid_mode_and_levels() {
    let mut device = Device::new(Mock::new());
    assert_eq!(
        device.set_dpi_light(DpiLight {
            mode: 3,
            brightness_level: 5,
            speed_level: 2,
            enabled: true
        }),
        Err(Error::LightMode(3))
    );
    assert_eq!(
        device.set_dpi_light(DpiLight {
            mode: 1,
            brightness_level: 11,
            speed_level: 2,
            enabled: true
        }),
        Err(Error::Level {
            field: "brightness_level",
            value: 11,
            min: 1,
            max: 10
        })
    );
    assert_eq!(
        device.set_dpi_light(DpiLight {
            mode: 1,
            brightness_level: 5,
            speed_level: 6,
            enabled: true
        }),
        Err(Error::Level {
            field: "speed_level",
            value: 6,
            min: 1,
            max: 5
        })
    );
    assert!(device.transport().sent.is_empty());
}

// ---- flash --------------------------------------------------------------

#[test]
fn read_page_refuses_beyond_the_configuration_space() {
    let mut device = Device::new(Mock::new());
    assert_eq!(
        device.read_page(250, 10),
        Err(Error::AddrOutOfRange { addr: 250, len: 10 })
    );
    assert_eq!(
        device.read_page(0, 0),
        Err(Error::PayloadTooLong { got: 0, max: 10 })
    );
    assert_eq!(
        device.write_page(0, &[]),
        Err(Error::PayloadTooLong { got: 0, max: 10 })
    );
    assert!(device.transport().sent.is_empty());
}

#[test]
fn read_page_rejects_a_reply_from_another_address() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, 4, &[0, 0, 0, 0]);
    let mut device = Device::new(mock);
    assert_eq!(
        device.read_page(12, 4),
        Err(Error::AddrMismatch {
            expected: 12,
            found: 4
        })
    );
}

#[test]
fn read_range_chunks_by_ten_and_ignores_the_256_limit() {
    let mut mock = Mock::new();
    // bloco de atalho começa em 256 (`$A.ShortcutBase`) — :76690
    mock.reply(Cmd::ReadFlashData, 0, 256, &[0u8; 10]);
    mock.reply(Cmd::ReadFlashData, 0, 266, &[1u8; 10]);
    let mut device = Device::new(mock);
    let bytes = device.read_range(256, 20).unwrap();
    assert_eq!(bytes.len(), 20);
    assert_eq!(&bytes[0..10], &[0u8; 10]);
    assert_eq!(&bytes[10..20], &[1u8; 10]);

    let sent = &device.transport().sent;
    assert_eq!(sent.len(), 2);
    assert_eq!(&sent[0][2..5], &[0x01, 0x00, 10]);
    assert_eq!(&sent[1][2..5], &[0x01, 0x0A, 10]);
}

// ---- desempenho e sensor ------------------------------------------------

#[test]
fn sleep_time_is_stored_in_ten_second_units() {
    let mut mock = Mock::new();
    mock.reply(Cmd::WriteFlashData, 0, 0, &[]);
    let mut device = Device::new(mock);
    device.set_sleep_seconds(75).unwrap();
    let sent = device.transport().last();
    assert_eq!(sent[5], 7); // floor(75 / 10)
    assert_eq!(sent[6], 78); // 85 - 7

    // 2560 s estoura o byte (255 * 10 s)
    assert_eq!(
        device.set_sleep_seconds(2560),
        Err(Error::Level {
            field: "seconds",
            value: 255,
            min: 0,
            max: 255
        })
    );
}

#[test]
fn always_fire_time_caps_at_2550_seconds() {
    let mut mock = Mock::new();
    mock.reply(Cmd::WriteFlashData, 0, 0, &[]);
    mock.reply(Cmd::ReadFlashData, 0, regs::PERFORMANCE_TIME, &[90]);
    let mut device = Device::new(mock);
    device.set_always_fire_seconds(900).unwrap();
    assert_eq!(device.transport().last()[5], 90);
    assert_eq!(device.always_fire_seconds().unwrap(), 900);
    assert!(device.set_always_fire_seconds(2551).is_err());
}

#[test]
fn sensor_mode_only_accepts_lp_and_hp() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, regs::SENSOR_MODE, &[2]);
    let mut device = Device::new(mock);
    assert_eq!(device.sensor_mode(), Err(Error::SensorMode(2)));

    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, regs::SENSOR_MODE, &[1]);
    let mut device = Device::new(mock);
    assert_eq!(device.sensor_mode().unwrap(), SensorMode::Hp);
    assert_eq!(SensorMode::Hp.label(), "HP");
}

#[test]
fn angle_tune_reads_a_signed_byte_and_enables_the_state() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, regs::ANGLE_TUNE, &[246]); // -10
    mock.reply(Cmd::ReadFlashData, 0, regs::ANGLE_TUNE_STATE, &[0]);
    let mut device = Device::new(mock);
    assert_eq!(device.angle_tune().unwrap(), (-10, false));

    // gravar o ângulo lê o estado e liga quando está desligado — :78456
    let mut mock = Mock::new();
    mock.reply(Cmd::WriteFlashData, 0, 0, &[]);
    mock.reply(Cmd::ReadFlashData, 0, regs::ANGLE_TUNE_STATE, &[0]);
    mock.reply(Cmd::WriteFlashData, 0, 0, &[]);
    let mut device = Device::new(mock);
    device.set_angle_tune(-10).unwrap();
    let sent = &device.transport().sent;
    assert_eq!(sent.len(), 3);
    assert_eq!(&sent[0][2..6], &[0x00, 189, 0x02, 246]);
    assert_eq!(&sent[2][2..6], &[0x00, 191, 0x02, 1]);
}

#[test]
fn lod_is_a_level_index_not_a_millimetre_count() {
    // `liftCutoffOptions` vem de `liftCutoffLevels.map((mm, value) => ({mm, value}))`
    // (`re/vendor/bundle.pretty.js:48784-48790`): o byte é o índice 0, 1 ou 2.
    // PAW3950 `[0.7, 1, 2]` → 0 = 0,7 mm (`:48686`); PAW3395 `[1, 2]` → 0 = 1 mm.
    for value in [0u8, 1, 2] {
        let mut mock = Mock::new();
        mock.reply(Cmd::WriteFlashData, 0, 0, &[]);
        let mut device = Device::new(mock);
        device.set_lod(value).unwrap();
        assert_eq!(device.transport().last()[5], value);
    }

    let mut device = Device::new(Mock::new());
    assert_eq!(
        device.set_lod(3),
        Err(Error::Level {
            field: "lod",
            value: 3,
            min: 0,
            max: 2
        })
    );
    assert!(device.transport().sent.is_empty());
}

// ---- teclas -------------------------------------------------------------

#[test]
fn buttons_read_and_write_four_byte_records() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, 96, &[0, 0, 0, 85]);
    let mut device = Device::new(mock);
    assert!(device.button(0).unwrap().is_disabled());

    let mut mock = Mock::new();
    mock.reply(Cmd::WriteFlashData, 0, 0, &[]);
    let mut device = Device::new(mock);
    device.set_button(11, Button::fire_key(50, 10)).unwrap();
    let sent = device.transport().last();
    // 96 + 11 * 4 = 140 = 0x8C
    assert_eq!(&sent[0..5], &[0x07, 0x00, 0x00, 0x8C, 0x04]);
    assert_eq!(&sent[5..9], &[4, 50, 10, 85 - 4 - 50 - 10]);
}

#[test]
fn button_index_out_of_range_is_refused() {
    let mut device = Device::new(Mock::new());
    assert_eq!(device.button(12), Err(Error::ButtonOutOfRange(12)));
    assert_eq!(
        device.set_button(12, Button::DISABLED),
        Err(Error::ButtonOutOfRange(12))
    );
}

#[test]
fn button_record_with_bad_checksum_is_refused() {
    assert!(matches!(
        Button::decode(&[4, 50, 10, 0]),
        Err(Error::Checksum { .. })
    ));
}

// ---- fronteira do transporte -------------------------------------------

#[test]
fn a_missing_reply_is_a_transport_error() {
    let mut device = Device::new(Mock::new());
    assert!(matches!(device.battery(), Err(Error::Transport(_))));
}

#[test]
fn query_rejects_a_reply_with_the_wrong_echo() {
    let mut mock = Mock::new();
    mock.reply(Cmd::BatteryLevel, 0, 0, &[50, 0, 0, 0]);
    let mut device = Device::new(mock);
    assert!(matches!(
        device.online(),
        Err(Error::UnexpectedCmd {
            expected: 3,
            found: 4
        })
    ));
}

#[test]
fn request_builder_and_query_agree() {
    let mut mock = Mock::new();
    mock.reply(Cmd::ReadFlashData, 0, 0, &[7]);
    let mut device = Device::new(mock);
    let response = device
        .query(Request::with_payload(Cmd::ReadFlashData, 0, [0u8]))
        .unwrap();
    assert_eq!(response.payload, vec![7]);
    assert_eq!(device.transport().sent.len(), 1);
}
