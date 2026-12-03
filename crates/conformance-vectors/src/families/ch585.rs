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
    // Área L — mouse (opcodes de `Gk`/`Kk`, 0x00..0x18 e 0x80..0x98).
    "SET_BUTTON",
    "GET_ALL_BUTTONS",
    "RESET_ALL_KEYS",
    "SET_DEBOUNCE",
    "GET_DEBOUNCE",
    "SET_WHEEL_RELEASE_TIME",
    "GET_WHEEL_RELEASE_TIME",
    "SET_DOWNCOUNT",
    "GET_DOWNCOUNT",
    "SET_KEY_RESPONSE",
    "GET_KEY_RESPONSE",
    "SET_LIFT_CUTOFF",
    "GET_LIFT_CUTOFF",
    "SET_LINE_CORRECTION",
    "GET_LINE_CORRECTION",
    "SET_RIPPLE_CONTROL",
    "GET_RIPPLE_CONTROL",
    "SET_MOTION_SYNC",
    "GET_MOTION_SYNC",
    "SET_FPS_20000",
    "GET_FPS_20000",
    "SET_ANGLE_TUNE",
    "GET_ANGLE_TUNE",
    "RESET_DPI",
    "SET_SENSOR_MODE (recusa)",
    "POINTER_SENSITIVITY (recusa)",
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
    mouse_buttons(&mut h);
    mouse_performance(&mut h);
    mouse_sensor(&mut h);
    reset_dpi(&mut h);
    mouse_refusals(&mut h);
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
        &[
            0x19, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xE6, 0x00, 0x03, 0x02, 0x04, 0x07, 0xFF,
            0x80, 0x00,
        ],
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

/// Conjunto **fechado** de opcodes que a família conhece hoje: nome do vendor e
/// byte 0. É o oráculo do vetor `header 4..6 reserved-zero`.
///
/// Deliberadamente explícito: um número (`known == N`) aprova qualquer troca que
/// preserve a contagem e não diz o que mudou. Comparando conjunto a conjunto, um
/// opcode novo aparece pelo nome na falha e um removido idem. Ao registrar um
/// opcode novo em `ch585-codec`, acrescente a linha aqui — é o ponto onde o
/// catálogo do vetor é revisado à mão.
const EXPECTED_OPCODES: &[(&str, u8)] = &[
    ("SET_BUTTON", 0x00),
    ("SET_ALL_BUTTONS", 0x01),
    ("SET_PROFILE", 0x02),
    ("SET_MACRO", 0x03),
    ("SET_DEBOUNCE", 0x04),
    ("SET_WHEEL_RELEASE_TIME", 0x05),
    ("SET_POLLING_RATE", 0x08),
    ("SET_DOWNCOUNT", 0x0B),
    ("SET_KEY_RESPONSE", 0x0C),
    ("SET_24G_TRUE_8K", 0x0D),
    ("RESET_MOUSE", 0x0E),
    ("SET_SENSOR_DPI", 0x10),
    ("SET_LIFT_CUTOFF", 0x11),
    ("SET_LINE_CORRECTION", 0x12),
    ("SET_RIPPLE_CONTROL", 0x13),
    ("SET_MOTION_SYNC", 0x14),
    ("SET_FPS_20000", 0x15),
    ("SET_LED_PARAM", 0x17),
    ("SET_ANGLE_TUNE", 0x18),
    ("SET_RECEIVER_LED", 0x19),
    ("RESET_RECEIVER_LED", 0x1A),
    ("ENTER_BOOTLOADER", 0x7F),
    ("GET_BUTTON", 0x80),
    ("GET_ALL_BUTTONS", 0x81),
    ("GET_PROFILE", 0x82),
    ("GET_MACRO", 0x83),
    ("GET_DEBOUNCE", 0x84),
    ("GET_WHEEL_RELEASE_TIME", 0x85),
    ("GET_POLLING_RATE", 0x88),
    ("GET_BATTERY", 0x8A),
    ("GET_DOWNCOUNT", 0x8B),
    ("GET_KEY_RESPONSE", 0x8C),
    ("GET_24G_TRUE_8K", 0x8D),
    ("GET_VERSION_ID", 0x8F),
    ("GET_SENSOR_DPI", 0x90),
    ("GET_LIFT_CUTOFF", 0x91),
    ("GET_LINE_CORRECTION", 0x92),
    ("GET_RIPPLE_CONTROL", 0x93),
    ("GET_MOTION_SYNC", 0x94),
    ("GET_FPS_20000", 0x95),
    ("GET_LED_PARAM", 0x97),
    ("GET_ANGLE_TUNE", 0x98),
    ("GET_RECEIVER_LED", 0x99),
    ("F6 (target lock)", 0xF6),
    ("F7 (status poll)", 0xF7),
    ("FC (fetch response)", 0xFC),
];

/// Bytes 4..=6 do cabeçalho: reservados, zero em **todo** comando da família.
///
/// O vendor monta com `buildPacket`, que preenche até 64 com zeros
/// (`re/vendor/bundle.pretty.js:38535-38537`), e nenhuma chamada CH585 escreve
/// esses índices. O vetor percorre os 256 valores de byte 0 e, para cada opcode
/// conhecido, separa três checagens independentes — o conjunto do catálogo, os
/// bytes 4..=6 e o checksum — para que a falha diga **qual** das três quebrou.
fn reserved_header(h: &mut Harness) {
    // Conjunto observado em `Opcode::from_wire`, e violações por categoria.
    let mut seen: Vec<(&'static str, u8)> = Vec::new();
    let mut bad_header: Vec<String> = Vec::new();
    let mut bad_checksum: Vec<String> = Vec::new();
    for wire in 0u8..=255 {
        if let Some(op) = Opcode::from_wire(wire) {
            let name = op.vendor_name();
            seen.push((name, wire));
            let frame = Frame::command(op, &[]).expect("envelope");
            let report = frame.report();
            if !frame.has_zero_reserved_header() {
                bad_header.push(format!(
                    "{name}=0x{wire:02X} com 4..=6 = {:02X?}",
                    &report[4..=6]
                ));
            }
            if frame.verify_checksum().is_err() {
                bad_checksum.push(format!("{name}=0x{wire:02X}"));
            }
        }
    }

    // (a) conjunto: o que sumiu e o que apareceu, cada um pelo nome.
    let missing: Vec<String> = EXPECTED_OPCODES
        .iter()
        .filter(|(_, wire)| !seen.iter().any(|(_, w)| w == wire))
        .map(|(name, wire)| format!("{name}=0x{wire:02X}"))
        .collect();
    let unexpected: Vec<String> = seen
        .iter()
        .filter(|(_, wire)| !EXPECTED_OPCODES.iter().any(|(_, w)| w == wire))
        .map(|(name, wire)| format!("{name}=0x{wire:02X}"))
        .collect();
    let set_ok = missing.is_empty() && unexpected.is_empty();

    let mut problems: Vec<String> = Vec::new();
    if !missing.is_empty() {
        problems.push(format!(
            "(a) opcode(s) do catálogo ausente(s) em `Opcode::from_wire`: {}",
            missing.join(", ")
        ));
    }
    if !unexpected.is_empty() {
        problems.push(format!(
            "(a) opcode(s) novo(s) em `Opcode::from_wire` fora do catálogo do vetor: {}",
            unexpected.join(", ")
        ));
    }
    if !bad_header.is_empty() {
        problems.push(format!(
            "(b) byte 4..=6 não zerado: {}",
            bad_header.join(", ")
        ));
    }
    if !bad_checksum.is_empty() {
        problems.push(format!("(c) checksum inválido: {}", bad_checksum.join(", ")));
    }

    let detail = if problems.is_empty() {
        format!(
            "conjunto confere: {} opcodes, nenhum novo nem removido; 4..=6 zerados e checksum válido em todos",
            seen.len()
        )
    } else {
        format!("{} opcode(s) conhecidos; {}", seen.len(), problems.join("; "))
    };

    h.record(
        "header 4..6 reserved-zero",
        &[
            "re/vendor/bundle.pretty.js:38531-38542 (buildPacket preenche com zero)",
            "re/vendor/bundle.pretty.js:75940 (DPI usa 1..=3)",
        ],
        // Fio: bytes 4..=6 e checksum do frame emitido.
        bad_header.is_empty() && bad_checksum.is_empty(),
        // Semântica: o catálogo de nomes que a família declara conhecer.
        set_ok,
        detail,
    );
}

/// Teclas: `SET_BUTTON` (0x00), `GET_ALL_BUTTONS` (0x81) e o reset, que o
/// vendor faz tecla a tecla.
///
/// `setButton` monta `[0x00, keyNo, 0×6, k0, k1, k2, k3]`
/// (`re/vendor/bundle.pretty.js:75460-75473`) e o código de 4 bytes vem de
/// `$k` (`:74110-74131`).
fn mouse_buttons(h: &mut Harness) {
    use ch585_codec::buttons::{self, Action, DEFAULT_LEFT, KEY_COUNT};

    let fire = Action::FireKey {
        target: 0xF1,
        delay_ms: 20,
        repeat: 2,
    };
    let frame = buttons::set_key(0, 3, &fire).expect("set button");
    h.exact(
        "SET_BUTTON",
        &[
            "re/vendor/bundle.pretty.js:75313 (setButton)",
            "re/vendor/bundle.pretty.js:74125-74127 ($k.fireKey)",
        ],
        &sealed(&[0x00, 0x03, 0, 0, 0, 0, 0, 0, 0x0B, 0xF1, 0x14, 0x02]),
        frame.report(),
        Action::decode(&frame.report()[8..12]).expect("decode") == fire,
        "[1]=tecla 3, [7]=checksum, [8..12]=0B F1 14 02 (tipo, alvo, ms, repeat)",
    );

    let combo = Action::Combination([0x05, 0x06, 0x00]);
    let frame = buttons::set_key(0, 0, &combo).expect("set combination");
    h.exact(
        "SET_BUTTON.combination",
        &["re/vendor/bundle.pretty.js:74114-74118 ($k.combination, até 3)"],
        &sealed(&[0x00, 0x00, 0, 0, 0, 0, 0, 0, 0x00, 0x05, 0x06, 0x00]),
        frame.report(),
        Action::decode(&frame.report()[8..12]).expect("decode") == combo,
        "tipo 0 com até três códigos em [9..12]",
    );

    let macro_action = Action::Macro {
        id: 0x0102,
        mode: ch585_codec::buttons::macro_mode::REPEAT,
    };
    let frame = buttons::set_key(0, 1, &macro_action).expect("set macro");
    h.exact(
        "SET_BUTTON.macro",
        &["re/vendor/bundle.pretty.js:74122-74124 ($k.macro)"],
        &sealed(&[0x00, 0x01, 0, 0, 0, 0, 0, 0, 0x09, 0x00, 0x02, 0x01]),
        frame.report(),
        Action::decode(&frame.report()[8..12]).expect("decode") == macro_action,
        "tipo 9: modo em [9], id little-endian em [10..12]",
    );

    let query = buttons::query_all(2).expect("get all");
    h.exact(
        "GET_ALL_BUTTONS",
        &["re/vendor/bundle.pretty.js:75447-75449 (getAllButtonsRaw)"],
        &sealed(&[0x81, 0x02, 0x01]),
        query.report(),
        buttons::query_all(0).expect("q").report()[1] == 0,
        "[1]=perfil, [2]=1; resposta com 16 teclas de 4 bytes a partir de 0",
    );

    let mut defaults = [[0u8; 4]; KEY_COUNT];
    for slot in defaults.iter_mut() {
        *slot = DEFAULT_LEFT;
    }
    defaults[2] = [0x00, 0x00, 0x00, 0x00];
    let plan = buttons::reset_all(0, &defaults).expect("reset all");
    let expected_first = buttons::set_key(0, 0, &Action::decode(&DEFAULT_LEFT).expect("decode"))
        .expect("set")
        .report()
        .to_owned();
    h.record(
        "RESET_ALL_KEYS",
        &[
            "re/vendor/bundle.pretty.js:75487-75506 (resetAllButtons percorre as 16)",
            "re/vendor/bundle.pretty.js:75268 (DA = [1, 0, 240, 0], o padrão do botão esquerdo)",
        ],
        plan.len() == KEY_COUNT && plan[0].report() == &expected_first,
        plan[2].report()[8..12] == [0, 0, 0, 0],
        "16 frames SET_BUTTON, um por tecla; a tecla 2 do plano fica desligada",
    );
}

/// Desempenho: debounce, atraso da roda, Always Fire e resposta do botão.
///
/// Todos são `[opcode, valor]` com checksum em 7 (`sendByte`,
/// `re/vendor/bundle.pretty.js:75784-75799`).
fn mouse_performance(h: &mut Harness) {
    use ch585_codec::performance::{self, KeyResponse};

    let debounce = performance::set_debounce(8).expect("debounce");
    h.exact(
        "SET_DEBOUNCE",
        &["re/vendor/bundle.pretty.js:75696-75699 (sendByte SET_DEBOUNCE)"],
        &sealed(&[0x04, 0x08]),
        debounce.report(),
        performance::parse_debounce(&sealed(&[0x84, 0x08])).expect("parse") == 8,
        "[0x04, ms]; resposta [0x84, ms]",
    );

    let get = performance::query_byte(Opcode::GetDebounce).expect("get debounce");
    h.exact(
        "GET_DEBOUNCE",
        &["re/vendor/bundle.pretty.js:75803-75820 (queryByte)"],
        &sealed(&[0x84]),
        get.report(),
        get.report()[7] == 0x7B,
        "só o opcode; valor no byte 1 da resposta",
    );

    let wheel = performance::set_wheel_release(50).expect("wheel");
    h.exact(
        "SET_WHEEL_RELEASE_TIME",
        &["re/vendor/bundle.pretty.js:75705-75707"],
        &sealed(&[0x05, 0x32]),
        wheel.report(),
        performance::parse_wheel_release(&sealed(&[0x85, 0x32])).expect("parse") == 50,
        "[0x05, 50] — a UI chama de Wheel Release Delay",
    );

    let get = performance::query_byte(Opcode::GetWheelReleaseTime).expect("get wheel");
    h.exact(
        "GET_WHEEL_RELEASE_TIME",
        &["re/vendor/bundle.pretty.js:75700 (queryByte 133)"],
        &sealed(&[0x85]),
        get.report(),
        get.report()[7] == 0x7A,
        "0x85 sem payload",
    );

    let always = performance::set_always_fire_seconds(120).expect("downcount");
    h.exact(
        "SET_DOWNCOUNT",
        &[
            "re/vendor/bundle.pretty.js:75768-75770 (setDownCount, 1..=255)",
            "re/vendor/bundle.pretty.js:4951-4954 (Always Fire na UI)",
        ],
        &sealed(&[0x0B, 0x78]),
        always.report(),
        performance::parse_always_fire_seconds(&sealed(&[0x8B, 0x78])).expect("parse") == 120,
        "[0x0B, segundos] — o byte é o tempo, não um booleano",
    );

    let get = performance::query_byte(Opcode::GetDowncount).expect("get downcount");
    h.exact(
        "GET_DOWNCOUNT",
        &["re/vendor/bundle.pretty.js:75763 (getDownCount)"],
        &sealed(&[0x8B]),
        get.report(),
        get.report()[7] == 0x74,
        "0x8B sem payload",
    );

    let response = performance::set_key_response(KeyResponse::Extreme).expect("key response");
    h.exact(
        "SET_KEY_RESPONSE",
        &["re/vendor/bundle.pretty.js:75777-75779 (1 = Extreme, 0 = Stable)"],
        &sealed(&[0x0C, 0x01]),
        response.report(),
        performance::parse_key_response(&sealed(&[0x8C, 0x01])).expect("parse")
            == KeyResponse::Extreme
            && performance::parse_key_response(&sealed(&[0x8C, 0x00])).expect("parse")
                == KeyResponse::Stable,
        "[0x0C, 1|0]; 1 = Extreme, 0 = Stable",
    );

    let get = performance::query_byte(Opcode::GetKeyResponse).expect("get response");
    h.exact(
        "GET_KEY_RESPONSE",
        &["re/vendor/bundle.pretty.js:75772-75774"],
        &sealed(&[0x8C]),
        get.report(),
        get.report()[7] == 0x73,
        "0x8C sem payload",
    );
}

/// Sensor: lift-off, correção de linha, ripple, motion sync, 20K FPS/Kill Mode
/// e angle tune.
///
/// Frames de `UA` (`re/vendor/bundle.pretty.js:76155-76230`) e `LA`
/// (`:75818-75870`), com os mesmos números de `Gk`/`Kk`.
fn mouse_sensor(h: &mut Harness) {
    use ch585_codec::sensor::{self, SensorProfile};

    let lod = sensor::set_lift_cutoff(&SensorProfile::PAW3395, 0).expect("lod");
    h.exact(
        "SET_LIFT_CUTOFF",
        &[
            "re/vendor/bundle.pretty.js:76178-76184 (set(17, e), [0,1,2])",
            "re/vendor/bundle.pretty.js:48784-48790 (índice de liftCutoffLevels, não mm)",
        ],
        &sealed(&[0x11, 0x00]),
        lod.report(),
        sensor::parse_lift_cutoff(&sealed(&[0x91, 0x00])).expect("parse") == 0
            && SensorProfile::PAW3950.lift_cutoff_mm(0) == Some(0.7),
        "[0x11, índice]: 0 no PAW3395 = 1 mm e no PAW3950 = 0,7 mm",
    );

    let get = sensor::query(Opcode::GetLiftCutoff).expect("get lod");
    h.exact(
        "GET_LIFT_CUTOFF",
        &["re/vendor/bundle.pretty.js:76175-76177 (query(145, 'level'))"],
        &sealed(&[0x91]),
        get.report(),
        get.report()[7] == 0x6E,
        "0x91 sem payload",
    );

    let line = sensor::set_line_correction(Some(&SensorProfile::PAW3395), true).expect("line");
    h.exact(
        "SET_LINE_CORRECTION",
        &["re/vendor/bundle.pretty.js:75834-75835 (sendBool)"],
        &sealed(&[0x12, 0x01]),
        line.report(),
        sensor::parse_bool(Opcode::GetLineCorrection, &sealed(&[0x92, 0x01])).expect("parse"),
        "[0x12, 1|0]",
    );

    let get = sensor::query(Opcode::GetLineCorrection).expect("get line");
    h.exact(
        "GET_LINE_CORRECTION",
        &["re/vendor/bundle.pretty.js:75865-75870 (queryBool)"],
        &sealed(&[0x92]),
        get.report(),
        !sensor::parse_bool(Opcode::GetLineCorrection, &sealed(&[0x92, 0x00])).expect("parse"),
        "0x92; resposta [1] ≠ 0 = ligado",
    );

    let ripple = sensor::set_ripple_control(Some(&SensorProfile::PAW3395), true).expect("ripple");
    h.exact(
        "SET_RIPPLE_CONTROL",
        &["re/vendor/bundle.pretty.js:75840-75841"],
        &sealed(&[0x13, 0x01]),
        ripple.report(),
        sensor::parse_bool(Opcode::GetRippleControl, &sealed(&[0x93, 0x01])).expect("parse"),
        "[0x13, 1|0]",
    );

    let get = sensor::query(Opcode::GetRippleControl).expect("get ripple");
    h.exact(
        "GET_RIPPLE_CONTROL",
        &["re/vendor/bundle.pretty.js:75822-75831"],
        &sealed(&[0x93]),
        get.report(),
        get.report()[7] == 0x6C,
        "0x93 sem payload",
    );

    let sync_off = sensor::set_motion_sync(Some(&SensorProfile::PAW3395), false).expect("sync");
    h.exact(
        "SET_MOTION_SYNC",
        &["re/vendor/bundle.pretty.js:76188-76190 (set(20, e?1:0))"],
        &sealed(&[0x14, 0x00]),
        sync_off.report(),
        !sensor::parse_bool(Opcode::GetMotionSync, &sealed(&[0x94, 0x00])).expect("parse"),
        "[0x14, 1|0]",
    );

    let get = sensor::query(Opcode::GetMotionSync).expect("get sync");
    h.exact(
        "GET_MOTION_SYNC",
        &["re/vendor/bundle.pretty.js:76185-76187"],
        &sealed(&[0x94]),
        get.report(),
        get.report()[7] == 0x6B,
        "0x94 sem payload",
    );

    let fps = sensor::set_fps_20000(Some(&SensorProfile::PAW3395), true).expect("fps");
    let kill = sensor::set_kill_mode(true).expect("kill");
    h.exact(
        "SET_FPS_20000",
        &[
            "re/vendor/bundle.pretty.js:76194-76196 (set(21, e?1:0))",
            "re/vendor/bundle.pretty.js:73750-73757 (fps20K.labelKey = mouse.em5Pro.killMode)",
        ],
        &sealed(&[0x15, 0x01]),
        fps.report(),
        kill.report() == fps.report()
            && sensor::parse_bool(Opcode::GetFps20000, &sealed(&[0x95, 0x01])).expect("parse"),
        "[0x15, 1|0]; Kill Mode do EM5 PRO é o mesmo frame, sem opcode próprio",
    );

    let get = sensor::query(Opcode::GetFps20000).expect("get fps");
    h.exact(
        "GET_FPS_20000",
        &["re/vendor/bundle.pretty.js:76191-76193"],
        &sealed(&[0x95]),
        get.report(),
        get.report()[7] == 0x6A,
        "0x95 sem payload",
    );

    let angle = sensor::set_angle_tune(-15).expect("angle");
    h.exact(
        "SET_ANGLE_TUNE",
        &["re/vendor/bundle.pretty.js:76215-76223 (complemento de dois, ±90)"],
        &sealed(&[0x18, 0xF1]),
        angle.report(),
        sensor::parse_angle(&sealed(&[0x98, 0xF1])).expect("parse") == -15,
        "[0x18, 0xF1] = −15°; a resposta repete o byte assinado",
    );

    let get = sensor::query(Opcode::GetAngleTune).expect("get angle");
    h.exact(
        "GET_ANGLE_TUNE",
        &["re/vendor/bundle.pretty.js:76197-76202 (query(152, 'encoded'))"],
        &sealed(&[0x98]),
        get.report(),
        get.report()[7] == 0x67,
        "0x98 sem payload",
    );
}

/// Reset DPI: o bloco reescrito com `resetValues`, não um opcode novo.
///
/// O algoritmo está na tela de ponteiro
/// (`re/vendor/bundle.pretty.js:149812-149870`) e é o mesmo para as duas
/// famílias; aqui o vetor fixa os 64 bytes do `SET_SENSOR_DPI` resultante.
fn reset_dpi(h: &mut Harness) {
    let mut before = DpiBlock {
        current: 2,
        count: 6,
        ..DpiBlock::default()
    };
    for (i, slot) in before.slots.iter_mut().take(6).enumerate() {
        *slot = DpiSlot::symmetric(1_000 + i as u16 * 100, [0, 0, 0]);
    }
    let reset_values = [800u16, 1_600, 3_200, 6_400, 12_000, 400];
    let after = DpiBlock::reset(&before, &reset_values, Some(1), &DpiRange::CH585_CLICK)
        .expect("reset dpi");
    let frame = dpi::set(0, &after, Some(&DpiRange::CH585_CLICK)).expect("set");
    #[rustfmt::skip]
    let expected: [u8; REPORT_LEN] = [
        0x10, 0x00, 0x01, 0x06, 0x00, 0x00, 0x00, 0xE8,
        0x20, 0x03, 0x40, 0x06, 0x80, 0x0C, 0x00, 0x19,
        0xE0, 0x2E, 0x90, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x20, 0x03, 0x40, 0x06, 0x80, 0x0C, 0x00, 0x19,
        0xE0, 0x2E, 0x90, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    h.exact(
        "RESET_DPI",
        &[
            "re/vendor/bundle.pretty.js:149812-149870 (reset: resetValues, slot vazio preservado, resetCurrentDpi)",
            "re/vendor/bundle.pretty.js:73778-73784 (resetValues do EM5 PRO e resetCurrentDpi = 1)",
        ],
        &expected,
        frame.report(),
        after.current == 1 && after.slots[0].x == 800 && after.slots[5].x == 400,
        "slots 0..6 reescritos com os valores de reset, current = 1, RGB preservado",
    );
}

/// As duas recusas da área L no CH585: modo do sensor e sensibilidade.
fn mouse_refusals(h: &mut Harness) {
    use ch585_codec::sensor;

    let mode = sensor::set_sensor_mode(1);
    let refused = matches!(mode, Err(ch585_codec::Error::Unsupported(_)));
    h.closed(
        "SET_SENSOR_MODE (recusa)",
        "Gk/Kk não têm SET_SENSOR_MODE e IA/LA/UA não definem setSensorMode \
         (re/vendor/bundle.pretty.js:73819-73822, :75690-76230); o LP/HP só é gravado no Nex de \
         16 bytes, em QA.SensorMode = 185 (:78486-78500)",
    );
    h.record(
        "SET_SENSOR_MODE (recusa)",
        &[
            "re/vendor/bundle.pretty.js:73819-73822 (Gk/Kk sem SET_SENSOR_MODE)",
            "re/vendor/bundle.pretty.js:78486-78500 (setSensorMode do Nex, QA.SensorMode = 185)",
        ],
        refused,
        matches!(mode, Err(ch585_codec::Error::Unsupported(_))),
        "recusa tipada: a família não tem o comando",
    );

    let sensitivity = sensor::set_sensitivity(50, 50);
    h.closed(
        "POINTER_SENSITIVITY (recusa)",
        "a camada v2-real devolve 'Sensitivity not supported on Click v2 protocol' \
         (re/vendor/bundle.pretty.js:75672-75681): é velocidade de cursor do sistema operacional, \
         não um byte do mouse",
    );
    h.record(
        "POINTER_SENSITIVITY (recusa)",
        &[
            "re/vendor/bundle.pretty.js:75660-75668 (getSensitivity/setSensitivity recusam)",
            "re/vendor/bundle.pretty.js:4899-4900 (texto da UI: multiplicador do sistema)",
        ],
        matches!(sensitivity, Err(ch585_codec::Error::Unsupported(_))),
        matches!(sensitivity, Err(ch585_codec::Error::Unsupported(_))),
        "recusa tipada: não existe comando de dispositivo",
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
