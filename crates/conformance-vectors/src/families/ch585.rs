//! `ch585-codec` — família ROYUAN CH585 8 kHz (mouses + dongle).
//!
//! Opcodes de `Gk`/`Kk` (`re/vendor/bundle.pretty.js:73818-73823`); framing,
//! checksum e DPI das linhas `:38522`, `:75940`, `:74844`. Cada fixture abaixo
//! é literal, copiada dos testes de fio da crate (que citam a linha do bundle).

use ch585_codec::dongle::{self, DongleStatus};
use ch585_codec::dpi::{self, DpiBlock, DpiRange, DpiSlot};
use ch585_codec::frame::{Frame, REPORT_LEN};
use ch585_codec::report_rate::{self, PollingRate, RatePolicy};
use ch585_codec::{info, macro_slots, Opcode};

use crate::{FamilyReport, Harness};

const OPCODES: &[&str] = &["re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk)"];
const DPI: &[&str] = &["re/vendor/bundle.pretty.js:75940 (SET_SENSOR_DPI)"];
const RATE: &[&str] = &["re/vendor/bundle.pretty.js:75597-75625 (report rate)"];
const DONGLE: &[&str] = &["re/vendor/bundle.pretty.js:45078-45408 (canal do dongle)"];

const IMPLEMENTED: &[&str] = &[
    "SET_PROFILE",
    "SET_MACRO",
    "SET_POLLING_RATE",
    "RESET_MOUSE",
    "SET_SENSOR_DPI",
    "SET_LED_PARAM",
    "SET_RECEIVER_LED",
    "RESET_RECEIVER_LED",
    "ENTER_BOOTLOADER",
    "GET_PROFILE",
    "GET_MACRO",
    "GET_POLLING_RATE",
    "GET_BATTERY",
    "GET_VERSION_ID",
    "GET_VERSION_ID.firmware",
    "GET_SENSOR_DPI",
    "GET_LED_PARAM",
    "GET_RECEIVER_LED",
    "F6 target lock",
    "F7 status poll",
    "FC fetch response",
    "header 4..6 reserved-zero",
];

pub fn run() -> FamilyReport {
    let mut h = Harness::new("ch585-codec", IMPLEMENTED);

    identity(&mut h);
    receiver_led(&mut h);
    dpi(&mut h);
    rate(&mut h);
    macros(&mut h);
    dongle_frames(&mut h);
    envelope_only(&mut h);
    reserved_header(&mut h);
    closed_paths(&mut h);

    h.finish()
}

/// Um frame com o checksum do vendor em 7, resto zero.
fn sealed(prefix: &[u8]) -> [u8; REPORT_LEN] {
    let mut out = [0u8; REPORT_LEN];
    out[..prefix.len()].copy_from_slice(prefix);
    let sum = out[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    out[7] = 0xFFu8.wrapping_sub(sum);
    out
}

fn identity(h: &mut Harness) {
    let battery = info::battery_query();
    h.exact(
        "GET_BATTERY",
        &["re/vendor/bundle.pretty.js:75207"],
        &sealed(&[0x8A]),
        battery.report(),
        info::parse_battery(&sealed(&[0x8A, 0x4B])).expect("battery") == 75,
        "0x8A, checksum 0x75; resposta [1] = percentual",
    );

    let info = info::device_info_query();
    let mut reply = [0u8; REPORT_LEN];
    reply[..8].copy_from_slice(&[0x8F, 0x45, 0x23, 0x01, 0x00, 0x02, 0x01, 0x03]);
    let parsed = info::parse_device_info(&reply).expect("device info");
    h.exact(
        "GET_VERSION_ID",
        OPCODES,
        &sealed(&[0x8F]),
        info.report(),
        parsed.device_id == 0x0001_2345
            && parsed.mode == 2
            && parsed.device_type == 1
            && parsed.num_field == 3,
        "0x8F: device id LE, modo, tipo e contagem de campos",
    );

    // Os mesmos bytes 5 e 6, lidos como firmware: o vendor tem dois sítios
    // que discordam (`getMouseInfo`, `:75096`, chama de mode/deviceType;
    // `getFirmwareVersion`, `:75155`, chama de minor/major). O codec expõe as
    // duas leituras, e o vetor fixa que elas descrevem o mesmo par de bytes.
    h.record(
        "GET_VERSION_ID.firmware",
        &[
            "re/vendor/bundle.pretty.js:75096-75120 (getMouseInfo: mode/deviceType)",
            "re/vendor/bundle.pretty.js:75155-75175 (getFirmwareVersion: minor/major)",
        ],
        parsed.firmware_bcd() == 0x0102
            && parsed.firmware_string() == "V102"
            && parsed.mode == 0x02
            && parsed.device_type == 0x01,
        true,
        "bytes 5/6: leitura de modo/tipo e leitura de firmware coexistem, sem escolher uma",
    );

    let query = info::profile_query();
    let set = info::set_profile(5).expect("set profile");
    h.exact(
        "GET_PROFILE",
        OPCODES,
        &sealed(&[0x82]),
        query.report(),
        info::parse_profile(&sealed(&[0x82, 0x07])).expect("profile") == 7,
        "0x82, resposta [1] = perfil 0..7",
    );
    h.exact(
        "SET_PROFILE",
        OPCODES,
        &sealed(&[0x02, 0x05]),
        set.report(),
        set.opcode() == 0x02,
        "0x02 com o índice do perfil em [1]",
    );

    let reset = info::reset();
    h.exact(
        "RESET_MOUSE",
        &["re/vendor/bundle.pretty.js:73819"],
        &sealed(&[0x0E]),
        reset.report(),
        reset.opcode() == 0x0E,
        "0x0E sem payload, checksum 0xF1",
    );

    let boot = info::enter_bootloader();
    h.exact(
        "ENTER_BOOTLOADER",
        &["re/vendor/bundle.pretty.js:75241 (mágica 55 AA 55 AA)"],
        &sealed(&[0x7F, 0x55, 0xAA, 0x55, 0xAA]),
        boot.report(),
        info::BOOTLOADER_MAGIC == [0x55, 0xAA, 0x55, 0xAA],
        "0x7F seguido da mágica de 4 bytes",
    );
}

/// LED do receptor: `SET_RECEIVER_LED` (0x19), `GET_RECEIVER_LED` (0x99) e
/// `RESET_RECEIVER_LED` (0x1A).
///
/// O leiaute não vem da enumeração `Gk`/`Kk`: vem do construtor de frame do
/// próprio vendor, `Fk(op, cabeçalho, corpo)`, e dos dois caminhos que o usam —
/// a classe do receptor EM5 PRO no hub (`getLighting`/`setLighting`,
/// `re/vendor/bundle.pretty.js:76309-76370`) e o dongle CH585 do app v4
/// (`setMouseLightParam`/`getMouseLightParam`/`reset`,
/// `80abe9f8.js`).
fn receiver_led(h: &mut Harness) {
    use ch585_codec::receiver_led::{get_request, reset_request, ReceiverLed};

    let led = ReceiverLed {
        enabled: true,
        mode: 3,
        speed: 2,
        brightness: 4,
        option: 7,
        rgb: [0xFF, 0x80, 0x00],
    };
    let frame = led.encode().expect("SET_RECEIVER_LED");
    h.exact(
        "SET_RECEIVER_LED",
        &[
            "re/vendor/bundle.pretty.js:73658-73685 (Fk/Ik/Lk do receptor)",
            "re/vendor/bundle.pretty.js:76309-76370 (ReceiverProtocol do EM5 PRO)",
        ],
        &[0x19, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xE6, 0x00, 0x03, 0x02, 0x04, 0x07, 0xFF, 0x80, 0x00],
        frame.report(),
        ReceiverLed::decode(&{
            let mut reply = [0u8; REPORT_LEN];
            reply[..9].copy_from_slice(&[0x99, 0, 3, 2, 4, 7, 0xFF, 0x80, 0x00]);
            reply
        })
        .map(|back| back == led)
        .unwrap_or(false),
        "[8]=!enabled, [9]=modo, [10]=speed, [11]=brilho, [12]=option, [13..15]=RGB",
    );

    let request = get_request();
    h.exact(
        "GET_RECEIVER_LED",
        &[
            "re/vendor/bundle.pretty.js:73667-73676 (Ik: leitura e faixas)",
            "re/vendor/bundle.pretty.js:76354-76358 (getLighting → Fk(153))",
        ],
        &[0x99, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66],
        request.report(),
        request.report()[8..].iter().all(|b| *b == 0)
            && request.report()[0] == 0x99
            && request.report()[7] == 0x66,
        "pedido só com opcode e checksum 0x66; resposta lida em [1..=8]",
    );

    // O único frame da família com o byte 7 zerado: o vendor manda
    // `new Uint8Array([26])` e o codificador dele não calcula soma.
    let reset = reset_request();
    h.exact(
        "RESET_RECEIVER_LED",
        &[
            "re/vendor/app_v4/resources/app/dist/js/80abe9f8.js (FEA_CMD_SET_RESERT = 26; reset → sendMsg([26]))",
            "re/vendor/app_v4/resources/app/dist/js/index.e985458e.js (___encodeCmd só preenche, não soma)",
        ],
        &[0x1A],
        reset.report(),
        reset.report()[7] == 0 && reset.report()[1..].iter().all(|b| *b == 0),
        "0x1A e mais nada: byte 7 fica zero, diferente de todo outro comando",
    );
}

fn dpi(h: &mut Harness) {
    let query = dpi::query(0).expect("dpi query");
    h.exact(
        "GET_SENSOR_DPI",
        &["re/vendor/bundle.pretty.js:75910"],
        &sealed(&[0x90, 0x00]),
        query.report(),
        dpi::query(3).expect("query 3").report()[1] == 3,
        "0x90 com o perfil em [1]; [7] = checksum",
    );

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
    #[rustfmt::skip]
    let expected: [u8; REPORT_LEN] = [
        0x10, 0x00, 0x02, 0x06, 0x00, 0x00, 0x00, 0xE7,
        0x20, 0x03, 0x40, 0x06, 0x80, 0x0C, 0x00, 0x19,
        0xE0, 0x2E, 0x90, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x20, 0x03, 0x40, 0x06, 0x80, 0x0C, 0x00, 0x19,
        0xE0, 0x2E, 0x90, 0x01, 0x00, 0x00, 0x00, 0x00,
        0xFF, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00,
        0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x80, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    let frame = dpi::set(0, &block, Some(&DpiRange::CH585_CLICK)).expect("dpi set");
    let mut reply = [0u8; REPORT_LEN];
    reply[..4].copy_from_slice(&[0x90, 0x00, 0x02, 0x06]);
    reply[8..].copy_from_slice(frame.body());
    h.exact(
        "SET_SENSOR_DPI",
        DPI,
        &expected,
        frame.report(),
        dpi::parse(&reply).expect("parse dpi") == block,
        "X em 8+2i, Y em 24+2i, RGB em 40+3i; [7]=0xE7",
    );
}

fn rate(h: &mut Harness) {
    let query = report_rate::query();
    let set = report_rate::set(PollingRate::Hz1000, RatePolicy::Standard).expect("rate");
    let eight = report_rate::set(PollingRate::Hz8000, RatePolicy::EightK).expect("rate 8k");
    h.exact(
        "GET_POLLING_RATE",
        RATE,
        &sealed(&[0x88]),
        query.report(),
        report_rate::parse(&sealed(&[0x88, 0x81])).expect("parse") == PollingRate::Hz8000,
        "0x88; resposta [1] = código qk",
    );
    h.exact(
        "SET_POLLING_RATE",
        RATE,
        &sealed(&[0x08, 0x01]),
        set.report(),
        set.report()[1] == 1 && eight.report()[1] == 0x81,
        "0x08, código em [1]: 1 = 1000 Hz, 0x81 = 8000 Hz",
    );
}

fn macros(h: &mut Harness) {
    let chunk = [0xAAu8; 56];
    let frame = macro_slots::set_page(2, 0, &chunk, false).expect("macro page");
    let mut expected = sealed(&[0x03, 0x02, 0x00, 0x38]);
    expected[8..].copy_from_slice(&chunk);
    h.exact(
        "SET_MACRO",
        &["re/vendor/bundle.pretty.js:42198"],
        &expected,
        frame.report(),
        frame.report()[7] == 0xC2 && frame.body() == chunk,
        "0x03: id, página, len, last; 56 bytes em 8",
    );

    let get = macro_slots::get_page(2, 0).expect("get macro");
    h.exact(
        "GET_MACRO",
        &["re/vendor/bundle.pretty.js:42476"],
        &sealed(&[0x83, 0x02, 0x00]),
        get.report(),
        get.opcode() == 0x83 && get.report()[7] == 0x7A,
        "0x83 com id e página; leitura de 5 páginas de 56",
    );
}

fn dongle_frames(h: &mut Harness) {
    let lock = dongle::lock_target(5);
    let poll = dongle::poll_status();
    let fetch = dongle::fetch_response();
    h.exact(
        "F6 target lock",
        DONGLE,
        &sealed(&[0xF6, 0x05]),
        lock.report(),
        lock.report()[1] == 5,
        "F6 + alvo; trava o canal antes de um comando",
    );
    h.exact(
        "F7 status poll",
        DONGLE,
        &sealed(&[0xF7]),
        poll.report(),
        poll.report()[7] == 0x08,
        "F7 sem payload, checksum 0x08",
    );
    h.exact(
        "FC fetch response",
        DONGLE,
        &sealed(&[0xFC]),
        fetch.report(),
        fetch.report()[7] == 0x03,
        "FC libera a resposta pendente",
    );

    let mut status = [0u8; REPORT_LEN];
    status[..11].copy_from_slice(&[1, 85, 60, 0, 0, 1, 0, 0, 0, 1, 88]);
    let parsed = DongleStatus::parse(&status).expect("status");
    h.record(
        "dongle status",
        DONGLE,
        parsed.data_ready && parsed.keyboard_battery == 85 && parsed.mouse_battery == 60,
        parsed.channel_ready() && parsed.dongle_battery == 88 && !parsed.mouse_offline,
        "status do dongle: baterias, online, canal livre",
    );
}

fn envelope_only(h: &mut Harness) {
    // Os dois LED do **mouse** têm opcode provado e payload não estabelecido; o
    // vetor cobre só o envelope (opcode + checksum), que é o que o vendor fixa.
    // O LED do **receptor** tem leiaute e está em `receiver_led`.
    for (name, op) in [
        ("SET_LED_PARAM", Opcode::SetLedParam),
        ("GET_LED_PARAM", Opcode::GetLedParam),
    ] {
        let frame = Frame::command(op, &[]).expect("envelope");
        h.exact(
            name,
            OPCODES,
            &sealed(&[op.wire()]),
            frame.report(),
            frame.known_opcode() == Some(op) && frame.verify_checksum().is_ok(),
            "envelope apenas: opcode e checksum; payload não estabelecido",
        );
    }
}

/// Bytes 4..=6 do cabeçalho: reservados, zero em **todo** comando da família.
///
/// O vendor monta com `buildPacket`, que preenche até 64 com zeros
/// (`re/vendor/bundle.pretty.js:38535-38537`), e nenhuma chamada CH585 escreve
/// esses índices. O vetor percorre os 256 valores de byte 0 e confere os 20
/// opcodes conhecidos.
fn reserved_header(h: &mut Harness) {
    let mut known = 0usize;
    let mut all_zero = true;
    let mut checksum_ok = true;
    for wire in 0u8..=255 {
        if let Some(op) = Opcode::from_wire(wire) {
            known += 1;
            let frame = Frame::command(op, &[]).expect("envelope");
            all_zero &= frame.has_zero_reserved_header();
            checksum_ok &= frame.verify_checksum().is_ok();
        }
    }
    h.record(
        "header 4..6 reserved-zero",
        &[
            "re/vendor/bundle.pretty.js:38531-38542 (buildPacket preenche com zero)",
            "re/vendor/bundle.pretty.js:75940 (DPI usa 1..=3)",
        ],
        all_zero && known == 20 && checksum_ok,
        true,
        "20 opcodes conhecidos, todos com 4..=6 zerados e checksum válido",
    );
}

/// As lacunas que a evidência não fecha: cada uma vira uma declaração no
/// relatório **e** um vetor que prova a recusa tipada.
///
/// A tabela vem de `ch585_codec::UNSUPPORTED`, a mesma que a crate usa para
/// documentar o fato — o relatório e o código não podem divergir.
fn closed_paths(h: &mut Harness) {
    use ch585_codec::unsupported::{dongle_validates_checksum, led_param_frame, pairing_frame};
    use ch585_codec::UNSUPPORTED;

    assert_eq!(UNSUPPORTED.len(), 3, "três lacunas encerradas");
    for entry in UNSUPPORTED {
        h.closed(entry.command, entry.why);
    }

    // Os dois caminhos que ainda não têm leiaute recusam com erro tipado.
    for (entry, result) in UNSUPPORTED[..2]
        .iter()
        .zip([led_param_frame(), pairing_frame()])
    {
        let refused =
            matches!(result, Err(ch585_codec::Error::Unsupported(why)) if why == entry.why);
        h.record(
            entry.command,
            entry.evidence,
            refused,
            !entry.evidence.is_empty(),
            format!(
                "recusa tipada (Error::Unsupported) com a prova: {}",
                entry.why
            ),
        );
    }

    // Checksum no dongle: o valor honesto é "não estabelecido".
    let checksum = &UNSUPPORTED[2];
    h.record(
        checksum.command,
        checksum.evidence,
        dongle_validates_checksum().is_none(),
        true,
        "dongle_validates_checksum() == None; o vendor não confere soma em nenhum caminho",
    );
}
