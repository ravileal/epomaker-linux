//! Teste de sessão: bytes exatos de cada requisição e volta pelo decoder.
//!
//! Usa [`LoopbackTransport`] para provar que o codec monta exatamente os bytes
//! que o vendor monta e que os decoders aceitam as respostas no formato que o
//! vendor lê. Nenhum dispositivo é aberto.

use ruilianwei_codec::advanced_key::{AdvancedSlot, SlotType};
use ruilianwei_codec::device::{DeviceId, HE30_PRO_50022, HE60_LITE, MODELS};
use ruilianwei_codec::fn_lock::FnLockBitmap;
use ruilianwei_codec::frame::{Command, Packet, Response};
use ruilianwei_codec::macro_slot::{MacroSlot, MacroStep, SlotAssembler};
use ruilianwei_codec::report_rate::{self, ReportRate};
use ruilianwei_codec::settings::{self, WinLock};
use ruilianwei_codec::shaft;
use ruilianwei_codec::socd::{self, SocdSlot};
use ruilianwei_codec::transport::{LoopbackTransport, Transport};
use ruilianwei_codec::trigger::{self, SetTrigger, TriggerConfig, TriggerKey};

fn blank_response(command: u8, len: u8) -> Vec<u8> {
    let mut buf = vec![0u8; 63];
    buf[0] = command;
    buf[4] = len;
    buf
}

#[test]
fn identificacao_declarada_pelo_vendor() {
    assert_eq!(MODELS.len(), 4);
    let he60 = DeviceId::find(0x2E3C, 50021).unwrap();
    assert_eq!(he60.name, "HE60 Lite");
    assert_eq!(he60.matches_hid_filter(), (0x2E3C, 50021, 0xFF1B, 145, 1));
    assert_eq!(HE30_PRO_50022.name, "EPOMAKER HE30 PRO");
    assert_eq!(HE60_LITE.product_id + 3, 50024);
}

#[test]
fn sessao_completa_pela_transport() {
    let mut transport = LoopbackTransport::new();

    // 1. Fn lock
    let mut fnlock = blank_response(0x0E, 22);
    fnlock[5] = 0b0000_0001; // coluna 0, linha 0 → índice 0
    transport.push_response(fnlock);
    let response = transport.query(&ruilianwei_codec::fn_lock::read_request()).unwrap();
    let bitmap = FnLockBitmap::decode(&response).unwrap();
    assert_eq!(bitmap.locked, vec![0]);
    assert_eq!(transport.last_sent().unwrap()[..2], [1, 0x0E]);

    // 2. Macro slot 0, páginas 0 e 4
    let slot = MacroSlot {
        macro_index: 0,
        play_mode: 1,
        loop_count: 2,
        steps: vec![
            MacroStep {
                code: 4,
                step_type: 0,
                state: 1,
                interval: 10,
            },
            MacroStep {
                code: 5,
                step_type: 0,
                state: 0,
                interval: 0,
            },
        ],
    };
    let data = slot.encode().unwrap();
    let packets = ruilianwei_codec::macro_slot::write_packets_raw(0, &data);
    let mut page0 = blank_response(0x19, packets[0].len());
    page0[5..5 + packets[0].len() as usize]
        .copy_from_slice(&packets[0].payload()[..packets[0].len() as usize]);
    let mut page4 = blank_response(0x19, packets[4].len());
    page4[3] = 4;
    page4[5..5 + packets[4].len() as usize]
        .copy_from_slice(&packets[4].payload()[..packets[4].len() as usize]);
    transport.push_response(page0);
    transport.push_response(page4);
    let mut assembler = SlotAssembler::new();
    assembler.push(&transport.query(&MacroSlot::read_request(0).unwrap()).unwrap());
    assembler.push(&transport.query(&MacroSlot::read_request(0).unwrap()).unwrap());
    let read_back = assembler.finish().unwrap();
    assert_eq!(read_back.macro_index, 0);
    assert_eq!(read_back.steps.len(), 2);
    assert_eq!(read_back.steps[0].interval, 10);

    // 3. Config de trigger
    let mut cfg = blank_response(0x21, 8);
    cfg[5] = 4; // eco do seletor
    cfg[6] = 0x2C; // máximo baixo
    cfg[7] = 1; // unidade 0,01 mm
    cfg[9] = 0x01; // máximo alto
    cfg[10] = 10; // mínimo
    transport.push_response(cfg);
    let response = transport.query(&trigger::config_request()).unwrap();
    let config = TriggerConfig::decode(Response::parse(&response).unwrap().payload()).unwrap();
    assert_eq!(config.max_travel_raw, 300);
    assert_eq!(config.min_travel_raw, 10);
    assert!((config.unit_mm() - 0.01).abs() < f32::EPSILON);

    // 4. Escrita de trigger: 2 teclas na mesma coluna
    let task = SetTrigger {
        mode: 12,
        indexes: vec![0, 22],
        travel: 200,
        interval1: 5,
        interval2: 5,
    };
    transport.send(&task.packet()).unwrap();
    let sent = transport.last_sent().unwrap();
    assert_eq!(&sent[1..6], &[0x21, 0, 0, 0, 0x18]);
    assert_eq!(sent[6], 12);
    assert_eq!(sent[7], 0b0000_0011);

    // 5. Report rate
    let mut rate = blank_response(0x21, 2);
    rate[5] = 9;
    rate[6] = 2;
    transport.push_response(rate);
    let response = transport.query(&report_rate::read_request()).unwrap();
    let payload = Response::parse(&response).unwrap().payload().to_vec();
    assert_eq!(report_rate::decode(&payload).unwrap(), ReportRate::Hz500);

    // 6. Lista de eixos
    let mut list = blank_response(0x25, 5);
    list[5] = 0;
    list[6] = 3;
    list[7] = 1;
    list[8] = 0;
    list[9] = 5;
    transport.push_response(list);
    let response = transport.query(&shaft::list_request()).unwrap();
    let payload = Response::parse(&response).unwrap().payload().to_vec();
    assert_eq!(shaft::decode_list(&payload).unwrap(), vec![1, 5]);

    // 7. SOCD: leitura de página 0
    let mut socd_page = blank_response(0x24, 40);
    socd_page[5..9].copy_from_slice(&[1, 2, 80, 79]);
    transport.push_response(socd_page);
    let response = transport.query(&socd::read_request()).unwrap();
    let payload = Response::parse(&response).unwrap().payload().to_vec();
    let slots = socd::decode_page(0, &payload).unwrap();
    assert_eq!(
        slots[0],
        SocdSlot {
            index: 0,
            state: 1,
            model: 2,
            key_code1: 80,
            key_code2: 79
        }
    );

    // 8. Win lock
    transport
        .send(&settings::win_lock_request(&WinLock {
            lock_win: true,
            ..WinLock::default()
        }))
        .unwrap();
    let sent = transport.last_sent().unwrap();
    assert_eq!(sent[1], 0x14);
    assert_eq!(sent[5], 0x01);
    assert_eq!(sent[13], 1);

    // 9. Reset de fábrica
    transport.send(&settings::factory_reset_request()).unwrap();
    assert_eq!(&transport.last_sent().unwrap()[1..7], &[0x14, 0, 0, 0, 1, 1]);
}

#[test]
fn tecla_avancada_dks_pela_transport() {
    let mut transport = LoopbackTransport::new();
    let mut slot = AdvancedSlot::empty(5);
    slot.type_code = SlotType::Dks as u8;
    slot.travel_points = [10, 20, 30, 32];
    slot.keys[0] = [4, 0, 0, 0];
    slot.keys[1] = [5, 0, 0, 0];
    transport.send(&slot.encode().unwrap()).unwrap();
    let sent = transport.last_sent().unwrap();
    assert_eq!(&sent[1..7], &[0x22, 5, 0, 0, 50, 1]);
    assert_eq!(&sent[7..11], &[10, 20, 30, 32]);
}

#[test]
fn resposta_de_trigger_por_chave_pela_transport() {
    let mut transport = LoopbackTransport::new();
    let mut buf = blank_response(0x21, 10);
    buf[5] = 5; // eco
    buf[6] = 12; // modo
    buf[7] = 0x2C; // travel baixo
    buf[9] = 0x01; // interval1 baixo
    buf[10] = 0x02; // interval2 baixo
    buf[11] = 0x01; // travel alto
    buf[13] = 0x00; // interval1 alto
    buf[14] = 0x00; // interval2 alto
    transport.push_response(buf);
    let response = transport.query(&TriggerKey::read_request(3).unwrap()).unwrap();
    let parsed = Response::parse(&response).unwrap();
    let key = TriggerKey::decode(3, parsed.payload()).unwrap();
    assert_eq!(key.mode, 12);
    assert_eq!(key.travel, 300);
    assert_eq!(key.interval1, 1);
    assert_eq!(key.interval2, 2);
}

#[test]
fn todos_os_comandos_tem_byte_estavel() {
    assert_eq!(Command::FnLock as u8, 0x0E);
    assert_eq!(Command::Settings as u8, 0x14);
    assert_eq!(Command::Macro as u8, 0x19);
    assert_eq!(Command::RgbAndTrigger as u8, 0x21);
    assert_eq!(Command::AdvancedKey as u8, 0x22);
    assert_eq!(Command::Adc as u8, 0x23);
    assert_eq!(Command::Socd as u8, 0x24);
    assert_eq!(Command::Shaft as u8, 0x25);
    for raw in [0x0E, 0x14, 0x19, 0x21, 0x22, 0x23, 0x24, 0x25] {
        assert_eq!(Command::from_u8(raw).map(|c| c as u8), Some(raw));
    }
}

#[test]
fn pacote_de_requisicao_nunca_passa_de_63_bytes() {
    let packets: Vec<Packet> = vec![
        ruilianwei_codec::fn_lock::read_request(),
        trigger::config_request(),
        trigger::reset_request(),
        trigger::calibration_request(true),
        trigger::save_calibration_request(),
        trigger::travel_test_request(true, &[]),
        report_rate::read_request(),
        report_rate::write_request(ReportRate::Hz1000),
        AdvancedSlot::read_request(),
        socd::read_request(),
        socd::power_read_request(),
        socd::power_write_request(true),
        shaft::list_request(),
        shaft::read_request(0),
        settings::factory_reset_request(),
        settings::win_lock_request(&WinLock::default()),
        ruilianwei_codec::adc::open_request(),
        ruilianwei_codec::adc::close_request(),
        MacroSlot::read_request(0).unwrap(),
    ];
    for packet in packets {
        assert_eq!(packet.as_slice().len(), 63);
        assert_eq!(packet.to_feature_report().len(), 64);
    }
}
