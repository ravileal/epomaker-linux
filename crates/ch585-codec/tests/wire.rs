//! Testes de fio: fixtures byte-a-byte derivadas do JavaScript do vendor,
//! round-trips e limites.
//!
//! Cada fixture traz no comentário o trecho do vendor que a origina. Os valores
//! de checksum são literais — se [`ch585_codec::checksum`] mudar, o teste
//! quebra em vez de acompanhar.

use std::collections::VecDeque;

use ch585_codec::dongle::{self, Dongle, DongleStatus};
use ch585_codec::dpi::{self, DpiBlock, DpiRange, DpiSlot, SLOT_COUNT};
use ch585_codec::frame::{self, Frame, Report, REPORT_LEN};
use ch585_codec::info;
use ch585_codec::macro_slots;
use ch585_codec::report_rate::{self, PollingRate, RatePolicy};
use ch585_codec::transport::{Device, Transport};
use ch585_codec::{Error, Opcode};

// ---------------------------------------------------------------------------
// infraestrutura: transporte roteirizado
// ---------------------------------------------------------------------------

/// Transporte de mentira: registra o que foi enviado e devolve respostas
/// pré-carregadas, na ordem.
struct Script {
    sent: Vec<[u8; REPORT_LEN]>,
    replies: VecDeque<[u8; REPORT_LEN]>,
}

impl Script {
    fn new(replies: Vec<[u8; REPORT_LEN]>) -> Script {
        Script {
            sent: Vec::new(),
            replies: replies.into(),
        }
    }

    fn sent_opcodes(&self) -> Vec<u8> {
        self.sent.iter().map(|f| f[0]).collect()
    }
}

impl Transport for Script {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        self.sent.push(*frame.report());
        Ok(())
    }

    fn recv(&mut self) -> Result<Report, Error> {
        self.replies
            .pop_front()
            .ok_or_else(|| Error::Transport("script sem resposta".into()))
    }
}

/// Preenche um frame de 64 bytes a partir de um prefixo literal.
fn pad(prefix: &[u8]) -> [u8; REPORT_LEN] {
    let mut out = [0u8; REPORT_LEN];
    out[..prefix.len()].copy_from_slice(prefix);
    out
}

/// Frame de status do dongle com canal livre e mouse acordado
/// (leiaute de `OS`, `re/vendor/bundle.pretty.js:45078`).
fn status_ready() -> [u8; REPORT_LEN] {
    pad(&[1, 85, 60, 0, 0, 1, 0, 0, 0, 1, 88])
}

/// Frame de status com `byte4 = 1` (mouse offline, `:72308`).
fn status_mouse_offline() -> [u8; REPORT_LEN] {
    pad(&[0, 85, 60, 0, 1, 1, 0, 0, 0, 1, 88])
}

// ---------------------------------------------------------------------------
// framing
// ---------------------------------------------------------------------------

#[test]
fn battery_query_is_byte_exact() {
    // `[Kk.GET_BATTERY]` → buildPacket → 138 no byte 0, checksum 255-138=117
    // (`re/vendor/bundle.pretty.js:75207` e `:38531`).
    let mut expected = [0u8; REPORT_LEN];
    expected[0] = 0x8A;
    expected[7] = 0x75;

    let frame = info::battery_query();
    assert_eq!(frame.report(), &expected);
    assert_eq!(frame.opcode(), 0x8A);
    frame.verify_checksum().expect("checksum da fixture");
}

#[test]
fn checksum_is_255_minus_sum_of_first_seven() {
    // `static calculateChecksum(e) { return ~e.reduce(...) & 255 }` com
    // `endIndex: 7` (`re/vendor/bundle.pretty.js:38528`).
    for op in [
        Opcode::GetBattery,
        Opcode::GetSensorDpi,
        Opcode::SetSensorDpi,
        Opcode::PollStatus,
        Opcode::FetchResponse,
    ] {
        let frame = Frame::command(op, &[]).unwrap();
        let sum: u8 = frame.report()[..7]
            .iter()
            .fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(frame.report()[7], 0xFFu8.wrapping_sub(sum), "op {op:?}");
        assert_eq!(frame.report()[7], ch585_codec::checksum(frame.report()));
    }
}

#[test]
fn frame_rejects_oversized_header_and_body() {
    assert_eq!(
        Frame::command(Opcode::SetProfile, &[0; 7]).unwrap_err(),
        Error::PayloadTooLong { got: 7, max: 6 }
    );
    assert_eq!(
        Frame::with_body(Opcode::SetMacro, &[0, 0, 0, 0], &[0; 57]).unwrap_err(),
        Error::BodyTooLong { got: 57 }
    );
}

#[test]
fn verify_catches_a_wrong_checksum() {
    let mut frame = *info::battery_query().report();
    frame[7] ^= 0xFF;
    assert_eq!(
        frame::verify(&frame).unwrap_err(),
        Error::Checksum {
            expected: 0x75,
            found: 0x8A
        }
    );
    assert_eq!(
        frame::verify(&frame[..63]).unwrap_err(),
        Error::ReportLength(63)
    );
}

#[test]
fn opcode_names_come_from_the_vendor_tables() {
    // `Gk`/`Kk` (`re/vendor/bundle.pretty.js:73818`/`:73821`).
    assert_eq!(Opcode::SetSensorDpi.vendor_name(), "SET_SENSOR_DPI");
    assert_eq!(Opcode::GetSensorDpi.vendor_name(), "GET_SENSOR_DPI");
    assert_eq!(Opcode::GetBattery.wire(), 138);
    assert_eq!(Opcode::GetBattery.vendor_table(), "Kk");
    assert_eq!(Opcode::SetPollingRate.wire(), 8);
    assert_eq!(Opcode::SetPollingRate.vendor_table(), "Gk");
    assert_eq!(Opcode::from_wire(0x90), Some(Opcode::GetSensorDpi));
    // 0x91 era "desconhecido" até a área L: é GET_LIFT_CUTOFF (`Kk`, `:73822`).
    assert_eq!(Opcode::from_wire(0x91), Some(Opcode::GetLiftCutoff));
    assert_eq!(Opcode::from_wire(0x9A), None);
}

// ---------------------------------------------------------------------------
// report rate
// ---------------------------------------------------------------------------

#[test]
fn polling_codes_match_the_vendor_qk_table() {
    // `qk` (`re/vendor/bundle.pretty.js:73823`).
    let table = [
        (PollingRate::Hz125, 8),
        (PollingRate::Hz250, 4),
        (PollingRate::Hz500, 2),
        (PollingRate::Hz1000, 1),
        (PollingRate::Hz2000, 132),
        (PollingRate::Hz4000, 130),
        (PollingRate::Hz8000, 129),
    ];
    for (rate, code) in table {
        assert_eq!(rate.code(), code, "{rate:?}");
        assert_eq!(PollingRate::from_code(code), Some(rate));
        assert_eq!(PollingRate::from_hz(rate.hz()), Some(rate));
        assert_eq!(rate.interval_ms(), 1000 / rate.hz());
    }
}

#[test]
fn polling_set_frames_are_byte_exact() {
    // `[Gk.SET_POLLING_RATE, t.value]` (`re/vendor/bundle.pretty.js:75625`).
    let set_1000 = report_rate::set(PollingRate::Hz1000, RatePolicy::Standard).unwrap();
    assert_eq!(set_1000.report(), &pad(&[0x08, 0x01, 0, 0, 0, 0, 0, 0xF6]));

    let set_8000 = report_rate::set(PollingRate::Hz8000, RatePolicy::EightK).unwrap();
    assert_eq!(set_8000.report(), &pad(&[0x08, 0x81, 0, 0, 0, 0, 0, 0x76]));

    let query = report_rate::query();
    assert_eq!(query.report(), &pad(&[0x88, 0, 0, 0, 0, 0, 0, 0x77]));
}

#[test]
fn polling_rate_outside_policy_is_refused() {
    // Sem `isSupport8KPolling` o vendor só oferece `PA` = 1000/500/250/125
    // (`re/vendor/bundle.pretty.js:75575`).
    assert_eq!(
        report_rate::set(PollingRate::Hz2000, RatePolicy::Standard).unwrap_err(),
        Error::UnsupportedRate { hz: 2_000 }
    );
    assert_eq!(
        report_rate::set(PollingRate::Hz8000, RatePolicy::Standard).unwrap_err(),
        Error::UnsupportedRate { hz: 8_000 }
    );
    assert_eq!(PollingRate::from_hz(3_000), None);
    assert!(RatePolicy::Standard.allows(PollingRate::Hz1000));
    assert!(RatePolicy::EightK.allows(PollingRate::Hz8000));
}

#[test]
fn polling_parse_uses_jk_and_rejects_unknown_codes() {
    // `let r = Jk[n] ?? 0` (`re/vendor/bundle.pretty.js:75597`).
    assert_eq!(
        report_rate::parse(&pad(&[0x88, 0x81])).unwrap(),
        PollingRate::Hz8000
    );
    assert_eq!(
        report_rate::parse(&pad(&[0x88, 0x01])).unwrap(),
        PollingRate::Hz1000
    );
    assert_eq!(
        report_rate::parse(&pad(&[0x88, 0x03])).unwrap_err(),
        Error::UnknownRateCode(3)
    );
    // eco do opcode errado: o frame de status do dongle começa com 0x01.
    assert_eq!(
        report_rate::parse(&status_ready()).unwrap_err(),
        Error::UnexpectedOpcode {
            expected: 0x88,
            found: 0x01
        }
    );
}

// ---------------------------------------------------------------------------
// DPI
// ---------------------------------------------------------------------------

fn fixture_block() -> DpiBlock {
    let mut block = DpiBlock {
        current: 2,
        count: 6,
        ..DpiBlock::default()
    };
    block.slots[0] = DpiSlot::symmetric(800, [0xFF, 0x00, 0x00]);
    block.slots[1] = DpiSlot::symmetric(1_600, [0x00, 0xFF, 0x00]);
    block.slots[2] = DpiSlot::symmetric(3_200, [0x00, 0x00, 0xFF]);
    block.slots[3] = DpiSlot::symmetric(6_400, [0xFF, 0xFF, 0xFF]);
    block.slots[4] = DpiSlot::symmetric(12_000, [0xFF, 0x80, 0x00]);
    block.slots[5] = DpiSlot::symmetric(400, [0x00, 0x00, 0x00]);
    block
}

#[test]
fn dpi_set_is_byte_exact() {
    // `[Gk.SET_SENSOR_DPI, t, r[2], r[3], 0, 0, 0, 0, ...r.slice(8, RA)]`
    // (`re/vendor/bundle.pretty.js:75940`); offsets de `xA` (`:74872`).
    #[rustfmt::skip]
    let expected: [u8; REPORT_LEN] = [
        0x10, 0x00, 0x02, 0x06, 0x00, 0x00, 0x00, 0xE7,
        // X de cada slot, u16 LE (8 + 2i)
        0x20, 0x03, 0x40, 0x06, 0x80, 0x0C, 0x00, 0x19,
        0xE0, 0x2E, 0x90, 0x01, 0x00, 0x00, 0x00, 0x00,
        // Y de cada slot (24 + 2i)
        0x20, 0x03, 0x40, 0x06, 0x80, 0x0C, 0x00, 0x19,
        0xE0, 0x2E, 0x90, 0x01, 0x00, 0x00, 0x00, 0x00,
        // RGB de cada slot (40 + 3i)
        0xFF, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00,
        0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x80, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    let frame = dpi::set(0, &fixture_block(), Some(&DpiRange::CH585_CLICK)).unwrap();
    assert_eq!(frame.report(), &expected);
    // 0x10 + 0 + 2 + 6 = 24; 255 - 24 = 231 = 0xE7.
    assert_eq!(frame.report()[7], 0xE7);
    assert_eq!(frame.body(), &expected[8..]);
}

#[test]
fn dpi_query_is_byte_exact() {
    // `[Kk.GET_SENSOR_DPI, e]` (`re/vendor/bundle.pretty.js:75910`).
    assert_eq!(
        dpi::query(0).unwrap().report(),
        &pad(&[0x90, 0x00, 0, 0, 0, 0, 0, 0x6F])
    );
    assert_eq!(
        dpi::query(3).unwrap().report(),
        &pad(&[0x90, 0x03, 0, 0, 0, 0, 0, 0x6C])
    );
    assert_eq!(dpi::query(8).unwrap_err(), Error::ProfileOutOfRange(8));
}

#[test]
fn dpi_roundtrip_through_the_wire() {
    let block = fixture_block();
    let frame = dpi::set(0, &block, Some(&DpiRange::CH585_CLICK)).unwrap();

    // resposta: byte0 = eco do opcode, byte1 = perfil, byte2/3 = slot/contagem,
    // corpo a partir do 8 (`bA`, `re/vendor/bundle.pretty.js:74848`).
    let mut reply = [0u8; REPORT_LEN];
    reply[..4].copy_from_slice(&[0x90, 0x00, 0x02, 0x06]);
    reply[8..].copy_from_slice(frame.body());

    assert_eq!(dpi::parse(&reply).unwrap(), block);
}

#[test]
fn dpi_slot_payload_matches_the_vendor_offsets() {
    // Slot 0 em 8 (X), 24 (Y), 40 (RGB) — `_A = 8, vA = 24, yA = 40`
    // (`re/vendor/bundle.pretty.js:74844`).
    let body = fixture_block().body();
    assert_eq!(&body[0..2], &[0x20, 0x03]); // 800
    assert_eq!(&body[16..18], &[0x20, 0x03]); // Y do slot 0
    assert_eq!(&body[32..35], &[0xFF, 0x00, 0x00]); // RGB do slot 0
    assert_eq!(body.len(), 56);
}

#[test]
fn dpi_rejects_bad_step_and_range() {
    let range = DpiRange::CH585_CLICK;
    assert_eq!(
        range.validate(1_601).unwrap_err(),
        Error::DpiStep {
            value: 1_601,
            step: 50
        }
    );
    assert_eq!(
        range.validate(25).unwrap_err(),
        Error::DpiOutOfRange {
            value: 25,
            min: 50,
            max: 12_000
        }
    );
    assert_eq!(
        range.validate(12_050).unwrap_err(),
        Error::DpiOutOfRange {
            value: 12_050,
            min: 50,
            max: 12_000
        }
    );

    let mut block = fixture_block();
    block.slots[0] = DpiSlot::symmetric(1_601, [0, 0, 0]);
    assert_eq!(
        dpi::set(0, &block, Some(&range)).unwrap_err(),
        Error::DpiStep {
            value: 1_601,
            step: 50
        }
    );
}

#[test]
fn dpi_rejects_slot_index_and_count_out_of_bounds() {
    let mut block = fixture_block();
    block.current = 8;
    assert_eq!(block.validate(None).unwrap_err(), Error::SlotOutOfRange(8));

    let mut block = fixture_block();
    block.count = 0;
    assert_eq!(
        block.validate(None).unwrap_err(),
        Error::SlotCountOutOfRange(0)
    );

    let mut block = fixture_block();
    block.count = 9;
    assert_eq!(
        block.validate(None).unwrap_err(),
        Error::SlotCountOutOfRange(9)
    );

    // O vendor satura em 0..7 / 1..8 com `SA` (`:74886`); o codec recusa.
    assert_eq!(SLOT_COUNT, 8);
}

#[test]
fn dpi_parse_rejects_a_status_frame() {
    assert_eq!(
        dpi::parse(&status_ready()).unwrap_err(),
        Error::UnexpectedOpcode {
            expected: 0x90,
            found: 0x01
        }
    );
}

// ---------------------------------------------------------------------------
// identidade, bateria, perfil
// ---------------------------------------------------------------------------

#[test]
fn battery_parse() {
    assert_eq!(info::parse_battery(&pad(&[0x8A, 0x4B])).unwrap(), 75);
    assert_eq!(
        info::parse_battery(&pad(&[0x8F, 0x4B])).unwrap_err(),
        Error::UnexpectedOpcode {
            expected: 0x8A,
            found: 0x8F
        }
    );
}

#[test]
fn device_info_decodes_le_id_and_fields() {
    // `deviceId = (b4<<24|b3<<16|b2<<8|b1)>>>0`, `mode = b5`, `deviceType = b6`,
    // `numField = b7` (`re/vendor/bundle.pretty.js:75099`).
    let reply = pad(&[0x8F, 0x45, 0x23, 0x01, 0x00, 0x02, 0x01, 0x03]);
    let info = info::parse_device_info(&reply).unwrap();
    assert_eq!(info.device_id, 0x0001_2345);
    assert_eq!(info.id_bytes, [0x45, 0x23, 0x01, 0x00]);
    assert_eq!(info.mode, 0x02);
    assert_eq!(info.device_type, 0x01);
    assert_eq!(info.num_field, 0x03);
    // leitura alternativa do mesmo frame (`EA.getFirmwareVersion`, `:75155`).
    assert_eq!(info.firmware_bcd(), 0x0102);
    assert_eq!(info.firmware_string(), "V102");
    assert_eq!(
        info::device_info_query().report(),
        &pad(&[0x8F, 0, 0, 0, 0, 0, 0, 0x70])
    );
}

#[test]
fn profile_frames_and_bounds() {
    assert_eq!(
        info::profile_query().report(),
        &pad(&[0x82, 0, 0, 0, 0, 0, 0, 0x7D])
    );
    assert_eq!(
        info::set_profile(5).unwrap().report(),
        &pad(&[0x02, 0x05, 0, 0, 0, 0, 0, 0xF8])
    );
    assert_eq!(info::parse_profile(&pad(&[0x82, 0x07])).unwrap(), 7);
    // "Profile must be 0-7" (`re/vendor/bundle.pretty.js:74997`).
    assert_eq!(
        info::set_profile(8).unwrap_err(),
        Error::ProfileOutOfRange(8)
    );
    assert_eq!(
        info::parse_profile(&pad(&[0x82, 0x09])).unwrap_err(),
        Error::ProfileOutOfRange(9)
    );
}

#[test]
fn reset_and_bootloader_frames() {
    assert_eq!(
        info::reset().report(),
        &pad(&[0x0E, 0, 0, 0, 0, 0, 0, 0xF1])
    );
    assert_eq!(
        info::enter_bootloader().report(),
        &pad(&[0x7F, 0x55, 0xAA, 0x55, 0xAA, 0, 0, 0x82])
    );
    assert_eq!(info::BOOTLOADER_MAGIC, [0x55, 0xAA, 0x55, 0xAA]);
}

// ---------------------------------------------------------------------------
// macros
// ---------------------------------------------------------------------------

#[test]
fn macro_page_is_byte_exact() {
    // `buildMacroCommand(e, t, n, r, i, a)` → `[cmd, id, page, len, last, 0, 0,
    // 0, ...a]` (`re/vendor/bundle.pretty.js:42198`); 0x03 é o `setMacro` do
    // family (`:76017`).
    let chunk = [0xAAu8; 56];
    let mut expected = [0u8; REPORT_LEN];
    expected[..8].copy_from_slice(&[0x03, 0x02, 0x00, 0x38, 0x00, 0x00, 0x00, 0xC2]);
    expected[8..].copy_from_slice(&chunk);

    let frame = macro_slots::set_page(2, 0, &chunk, false).unwrap();
    assert_eq!(frame.report(), &expected);
    // 3 + 2 + 0 + 56 = 61; 255 - 61 = 194 = 0xC2.
    assert_eq!(frame.report()[7], 0xC2);
}

#[test]
fn macro_get_page_is_byte_exact() {
    // `[getMacroCmd, n.id, n.page, 0, 0, 0, 0]` (`re/vendor/bundle.pretty.js:42476`).
    assert_eq!(
        macro_slots::get_page(2, 0).unwrap().report(),
        &pad(&[0x83, 0x02, 0x00, 0, 0, 0, 0, 0x7A])
    );
    assert_eq!(
        macro_slots::get_page(63, 4).unwrap().report(),
        // 131 + 63 + 4 = 198; 255 - 198 = 57 = 0x39.
        &pad(&[0x83, 0x3F, 0x04, 0, 0, 0, 0, 0x39])
    );
}

#[test]
fn macro_blob_splits_into_five_pages_with_last_marker() {
    // `Math.ceil(t.length / 56)` sobre 256 bytes = 5 páginas
    // (`re/vendor/bundle.pretty.js:42299`).
    let blob = [0x11u8; macro_slots::MACRO_BYTES];
    let pages = macro_slots::set_blob(1, &blob).unwrap();
    assert_eq!(pages.len(), 5);
    for (i, frame) in pages.iter().enumerate() {
        assert_eq!(frame.opcode(), 0x03);
        assert_eq!(frame.get(1), Some(1), "id");
        assert_eq!(frame.get(2), Some(i as u8), "page");
        // `o.length` real: 56 nas quatro primeiras, 32 na última.
        let len = if i == 4 { 32 } else { 56 };
        assert_eq!(frame.get(3), Some(len), "len da página {i}");
        let last = frame.get(4).unwrap();
        assert_eq!(last, if i == 4 { 1 } else { 0 }, "END_MARKER na página {i}");
    }
    // 256 = 4*56 + 32, então a última página carrega 32 bytes úteis.
    assert_eq!(&pages[4].body()[32..], &[0u8; 24][..]);
}

#[test]
fn macro_bounds() {
    assert_eq!(
        macro_slots::set_page(64, 0, &[], false).unwrap_err(),
        Error::MacroIdOutOfRange(64)
    );
    assert_eq!(
        macro_slots::get_page(0, 5).unwrap_err(),
        Error::MacroPageOutOfRange(5)
    );
    assert_eq!(
        macro_slots::set_page(0, 0, &[0u8; 57], false).unwrap_err(),
        Error::BodyTooLong { got: 57 }
    );
    assert_eq!(macro_slots::MACRO_ID_MAX, 63);
    assert_eq!(macro_slots::PAGE_COUNT, 5);
}

// ---------------------------------------------------------------------------
// dongle
// ---------------------------------------------------------------------------

#[test]
fn dongle_status_layout() {
    // rótulos do log do vendor (`re/vendor/bundle.pretty.js:45235`).
    let status = DongleStatus::parse(&status_ready()).unwrap();
    assert!(status.data_ready);
    assert_eq!(status.keyboard_battery, 85);
    assert_eq!(status.mouse_battery, 60);
    assert!(!status.keyboard_offline);
    assert!(!status.mouse_offline);
    assert!(status.send_done);
    assert!(status.voltage_valid);
    assert_eq!(status.dongle_battery, 88);
    assert!(status.channel_ready());
}

#[test]
fn dongle_status_rejects_everything_the_vendor_guard_rejects() {
    // `OS` (`re/vendor/bundle.pretty.js:45078`).
    let all_zero = [0u8; REPORT_LEN];
    assert!(DongleStatus::parse(&all_zero).is_err());

    let mut bad_state = status_ready();
    bad_state[5] = 2;
    assert!(DongleStatus::parse(&bad_state).is_err());

    let mut bad_battery = status_ready();
    bad_battery[2] = 101;
    assert!(DongleStatus::parse(&bad_battery).is_err());

    assert!(DongleStatus::parse(&[0u8; 5]).is_err());
}

#[test]
fn dongle_control_frames_are_byte_exact() {
    // `[0xF6, target]` (`:45408`), `[0xF7]` (`:45204`), `[0xFC]` (`:45328`).
    assert_eq!(
        dongle::lock_target(5).report(),
        &pad(&[0xF6, 0x05, 0, 0, 0, 0, 0, 0x04])
    );
    assert_eq!(
        dongle::poll_status().report(),
        &pad(&[0xF7, 0, 0, 0, 0, 0, 0, 0x08])
    );
    assert_eq!(
        dongle::fetch_response().report(),
        &pad(&[0xFC, 0, 0, 0, 0, 0, 0, 0x03])
    );
}

#[test]
fn dongle_write_sequence_is_lock_then_poll_then_command() {
    // `runLocked`: `ensureTargetLocked` → poll `byte5 == 1` → comando
    // (`re/vendor/bundle.pretty.js:45270`).
    let script = Script::new(vec![status_ready()]);
    let mut dongle = Dongle::new(script);
    dongle.send(&info::reset()).unwrap();
    assert_eq!(
        dongle.inner().sent_opcodes(),
        vec![0xF6, 0xF7, 0x0E],
        "F6 trava alvo, F7 espera canal livre, depois o comando"
    );
    assert_eq!(dongle.inner().sent[0][1], dongle::TARGET_MOUSE);
}

#[test]
fn dongle_read_sequence_adds_data_ready_and_fetch() {
    // poll `byte0 == 1 && byte5 == 1` → `[0xFC]` → leitura
    // (`re/vendor/bundle.pretty.js:45312`).
    let script = Script::new(vec![status_ready(), status_ready(), pad(&[0x8A, 0x4B])]);
    let mut dongle = Dongle::new(script);
    dongle.send(&info::battery_query()).unwrap();
    let reply = dongle.recv().unwrap();
    assert_eq!(info::parse_battery(&reply).unwrap(), 75);
    assert_eq!(
        dongle.inner().sent_opcodes(),
        vec![0xF6, 0xF7, 0x8A, 0xF7, 0xFC]
    );
}

#[test]
fn dongle_reports_a_sleeping_mouse_without_sending_the_command() {
    // `byte4 == 1` → `Mouse asleep, command skipped` (`:72308`).
    let script = Script::new(vec![status_mouse_offline()]);
    let mut dongle = Dongle::new(script);
    assert_eq!(
        dongle.send(&info::reset()).unwrap_err(),
        Error::MouseOffline
    );
    assert_eq!(dongle.inner().sent_opcodes(), vec![0xF6, 0xF7]);
}

#[test]
fn dongle_gives_up_after_the_poll_budget() {
    let stuck = pad(&[1, 85, 60, 0, 0, 0, 0, 0, 0, 1, 88]); // send_done = 0
    let script = Script::new(vec![stuck; 3]);
    let mut dongle = Dongle::new(script).with_max_polls(3);
    assert_eq!(
        dongle.send(&info::reset()).unwrap_err(),
        Error::ChannelNotReady(3)
    );
    assert_eq!(dongle.inner().sent_opcodes(), vec![0xF6, 0xF7, 0xF7, 0xF7]);
}

#[test]
fn device_over_dongle_reads_battery_end_to_end() {
    let script = Script::new(vec![status_ready(), status_ready(), pad(&[0x8A, 0x5A])]);
    let mut mouse = Device::new(Dongle::new(script));
    assert_eq!(mouse.battery().unwrap(), 90);
}

// ---------------------------------------------------------------------------
// integração com protocol-variants
// ---------------------------------------------------------------------------

#[test]
fn receiver_led_opcodes_agree_with_the_dongle_ch585_table() {
    // Tabela `dongle-ch585` (`crates/protocol-variants/src/data.rs:642`).
    assert_eq!(
        protocol_variants::opcode("dongle-ch585", "FEA_CMD_SET_LEDPARAM"),
        Some(Opcode::SetReceiverLed.wire() as u16)
    );
    assert_eq!(
        protocol_variants::opcode("dongle-ch585", "FEA_CMD_SET_RESERT"),
        Some(Opcode::ResetReceiverLed.wire() as u16)
    );
    assert_eq!(
        protocol_variants::opcode("dongle-ch585", "FEA_CMD_GET_LEDPARAM"),
        Some(Opcode::GetReceiverLed.wire() as u16)
    );
    // e o dongle não define DPI nem report rate: esses nomes não existem lá.
    assert_eq!(
        protocol_variants::opcode("dongle-ch585", "FEA_CMD_GET_SENSOR_DPI"),
        None
    );
}

#[test]
fn unknowns_are_documented_and_not_silently_implemented() {
    // Os opcodes de LED existem, mas nenhuma função monta payload para eles.
    assert!(ch585_codec::UNKNOWNS
        .iter()
        .any(|u| u.contains("SET_LED_PARAM")));
    assert_eq!(Opcode::SetLedParam.wire(), 0x17);
    assert_eq!(Opcode::GetLedParam.wire(), 0x97);
}
