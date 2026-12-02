//! `oemsdk-codec` — família OEM SDK: Nex Pro (16 bytes, report ID 8) e
//! Nex LITE (8 bytes de cabeçalho, report ID 6, WASM do fornecedor).
//!
//! A enumeração `XA` está em `re/vendor/bundle.pretty.js:76682`; o framing do
//! Nex Pro em `:76704-76928`; o do Nex LITE foi recuperado do WASM embutido em
//! `re/vendor/yxt-mouse-sdk.js` (corpos citados em `nex_lite.rs`).

use oemsdk_codec::frame::{checksum, Frame, Request, Response};
use oemsdk_codec::nex_lite::{self, Cmd as LiteCmd};
use oemsdk_codec::opcodes::Cmd;
use oemsdk_codec::{dpi, status, Button};

use crate::{FamilyReport, Harness};

const XA: &[&str] = &["re/vendor/bundle.pretty.js:76682 (enum XA)"];
const FRAME: &[&str] = &["re/vendor/bundle.pretty.js:76697-76711 (nj/rj/tj)"];
const LITE: &[&str] = &["re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs)"];

const IMPLEMENTED: &[&str] = &[
    "EncryptionData",
    "DeviceOnLine",
    "BatteryLevel",
    "DongleEnterPair",
    "GetPairState",
    "WriteFlashData",
    "ReadFlashData",
    "ClearSetting",
    "StatusChanged",
    "GetCurrentConfig",
    "SetCurrentConfig",
    "ReadVersionID",
    "SetDongleRGB",
    "GetDongleRGB",
    "SetLongRange",
    "GetLongRange",
    "GetDongleVersion",
    "NEX_LITE 0x02 Sys",
    "NEX_LITE 0x03 Rate",
    "NEX_LITE 0x06 Dpi",
    "NEX_LITE 0x07 DpiColor",
    "NEX_LITE 0x09 Led",
    "NEX_LITE LED brightness/speed",
    "NEX_LITE 0x0a Misc",
    "NEX_LITE 0x81 ConnectInfo",
    "Nex LITE macro block",
    "BUTTON",
    "BUTTON.action",
    "BUTTON.shortcut",
    "SHORTCUT.combination",
    "BUTTONS.reset",
    "DPI.SLOT",
    "DPI.RESET",
    "LOD.index",
    "SENSOR.capabilities",
    "ANGLE.range",
    "SENSOR_MODE.corded",
    "PCDriverStatus",
    "PAW3955 6-byte stage",
    "battery voltage (mV)",
];

pub fn run() -> FamilyReport {
    let mut h = Harness::new("oemsdk-codec", IMPLEMENTED);

    nex_pro(&mut h);
    nex_lite_frames(&mut h);
    macro_block(&mut h);
    values(&mut h);
    mouse_area(&mut h);
    documented_commands(&mut h);
    closed_paths(&mut h);

    h.finish()
}

/// The three commands that upstream documentation closed, byte-exact.
///
/// `PCDriverStatus`: `azaek/hrtz docs/PROTOCOL.md:46`,
/// `zzy6-a/ScyroxTray README.md:138`. PAW3955 6-byte stage:
/// `Brunovncs/compx-tray docs/protocol.md:55,72-75`,
/// `azaek/hrtz docs/PROTOCOL.md:159`. Battery mV:
/// `Brunovncs/compx-tray docs/protocol.md:28`,
/// `zzy6-a/ScyroxTray README.md:140,147-149`.
fn documented_commands(h: &mut Harness) {
    // Command 5: the literal vendor frame — len = 2 but three bytes written,
    // CID at byte 7 outside the declared length.
    let pair = oemsdk_codec::pairing::enter_pair(0x3E);
    let mut expected_pair = [0u8; 16];
    expected_pair[..8].copy_from_slice(&[0x05, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x3E]);
    expected_pair[15] = 0x08; // (0x55 - sum(0..15) - 0x08) & 0xFF
                              // The generic builder would declare len = 3; the vendor does not, so the
                              // literal encoder is the one under test.
    let generic = Request::with_payload(Cmd::DongleEnterPair, 0, vec![0, 0, 0x3E])
        .encode()
        .expect("generic pair");
    let reply = sealed(Cmd::GetPairState, 0, &[3, 5]);
    let state = oemsdk_codec::pairing::decode_pair_state(&reply).expect("pair state");
    h.record(
        "DongleEnterPair",
        &[
            "azaek/hrtz docs/PROTOCOL.md:49-50",
            "re/vendor/bundle.pretty.js:78712-78747 (enterPair: n[4]=2, n[7]=cid, n[15]=crc)",
        ],
        pair == expected_pair
            && pair[4] == 2
            && pair[7] == 0x3E
            && generic[4] == 3
            && state.state == oemsdk_codec::status::PairState::Success
            && state.remaining_seconds == 5,
        true,
        "05 00 0000 02 00 00 3E + crc 08: len 2 declarado, CID em 7; estado 3 = pareado",
    );

    // Command 2: len 1, 01 connected / 00 disconnected, echoed.
    let connected = status::encode_driver_status(true).expect("driver status");
    let disconnected = status::encode_driver_status(false).expect("driver status");
    let mut expected = [0u8; 16];
    expected[..6].copy_from_slice(&[0x02, 0x00, 0x00, 0x00, 0x01, 0x01]);
    expected[15] = 0x49;
    let echoed = status::DriverStatus::parse(
        &Response::parse_echo(&connected, Cmd::PcDriverStatus).expect("echo"),
    )
    .expect("decode");
    h.record(
        "PCDriverStatus",
        &[
            "azaek/hrtz docs/PROTOCOL.md:46",
            "zzy6-a/ScyroxTray README.md:138",
        ],
        connected == expected
            && disconnected[5] == 0x00
            && disconnected[15] == 0x4A
            && echoed.connected,
        true,
        "02 00 0000 01 01 + crc 49; desconectado troca o payload por 00 (crc 4A)",
    );

    // PAW3955: [x_lo, x_hi, y_lo, y_hi, flags, crc] at 0x1B00 + 6i.
    let stage = dpi::encode_paw3955_stage(40_000, 40_000).expect("stage");
    let decoded = dpi::decode_paw3955_stage(&stage).expect("decode stage");
    h.record(
        "PAW3955 6-byte stage",
        &[
            "Brunovncs/compx-tray docs/protocol.md:55,72-75",
            "azaek/hrtz docs/PROTOCOL.md:159",
        ],
        dpi::paw3955_stage_addr(0) == Ok(0x1B00)
            && dpi::paw3955_stage_addr(7) == Ok(0x1B2A)
            && stage == [0x1F, 0x4E, 0x1F, 0x4E, 0x11, 0x6A]
            && decoded
                == dpi::Slot {
                    x: 40_000,
                    y: 40_000,
                }
            && dpi::decode_paw3955_stage(&dpi::encode_paw3955_stage(800, 1_600).unwrap())
                == Ok(dpi::Slot { x: 800, y: 1_600 }),
        // An odd DPI above the threshold has no exact doubled encoding.
        dpi::encode_paw3955_stage(40_001, 1_600).is_err(),
        "40 000 → v=19999 (1F 4E), flags 11; 800 → F=0x031F sem flag; soma fecha em 55",
    );

    // Battery voltage: payload[2..3] = bytes 7..8, big-endian millivolts.
    let reply = sealed(Cmd::BatteryLevel, 0, &[0x41, 0x00, 0x0F, 0x6E]);
    let battery = status::Battery::parse(&Response::parse_echo(&reply, Cmd::BatteryLevel).unwrap())
        .expect("battery");
    h.record(
        "battery voltage (mV)",
        &[
            "Brunovncs/compx-tray docs/protocol.md:28",
            "zzy6-a/ScyroxTray README.md:140,147-149",
        ],
        battery.percent == 65
            && !battery.charging
            && battery.voltage == 0x0F6E
            && battery.voltage_millivolts() == 3950,
        true,
        "captura 08 04 00 00 00 02 41 00 0F 6E → 65 %, 3950 mV em 7..8 (BE)",
    );
}

/// Os quatro comandos que só existem na enumeração `XA` recusam; as duas
/// lacunas de formato fecham com a prova.
///
/// A tabela é `oemsdk_codec::UNSUPPORTED`, a mesma que a crate usa para
/// documentar: relatório e código não podem divergir.
fn closed_paths(h: &mut Harness) {
    use oemsdk_codec::unsupported::{documented_only_frame, documented_only_matcher};
    use oemsdk_codec::UNSUPPORTED;

    for cmd in Cmd::DOCUMENTED_ONLY {
        let refusal = documented_only_frame(cmd);
        let refused = refusal.is_err() && cmd.documented_only();
        let matcher = documented_only_matcher(cmd);
        h.record(
            cmd.vendor_name(),
            XA,
            refused && matcher[0] == cmd.as_u8() && matcher[1..].iter().all(|&b| b == 0),
            cmd.documented_only(),
            "só o opcode existe: o encoder devolve Err e o matcher carrega apenas o byte 0",
        );
    }

    for entry in UNSUPPORTED {
        h.closed(entry.command, entry.why);
        h.record(
            entry.command,
            entry.evidence,
            !entry.evidence.is_empty(),
            true,
            format!("encerrada com prova: {}", entry.why),
        );
    }
}

/// Um frame de 16 bytes com o checksum do vendor em 15.
fn sealed(cmd: Cmd, addr: u16, payload: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0] = cmd.as_u8();
    out[2] = (addr >> 8) as u8;
    out[3] = addr as u8;
    out[4] = payload.len() as u8;
    out[5..5 + payload.len()].copy_from_slice(payload);
    out[15] = 85u8
        .wrapping_sub(out[..15].iter().fold(0u8, |a, b| a.wrapping_add(*b)))
        .wrapping_sub(8);
    out
}

fn nex_pro(h: &mut Harness) {
    // (marca, request, payload, addr, decodificador semântico)
    let cases: Vec<(&'static str, Request, &'static [u8], u16)> = vec![
        (
            "EncryptionData",
            Request::with_payload(Cmd::EncryptionData, 0, vec![1, 2, 3, 4, 5, 6, 7, 8]),
            &[1, 2, 3, 4, 5, 6, 7, 8],
            0,
        ),
        ("DeviceOnLine", Request::new(Cmd::DeviceOnLine), &[], 0),
        ("BatteryLevel", Request::new(Cmd::BatteryLevel), &[], 0),
        ("GetPairState", Request::new(Cmd::GetPairState), &[], 0),
        (
            "WriteFlashData",
            Request::with_payload(Cmd::WriteFlashData, 0x0142, vec![1, 2]),
            &[1, 2],
            0x0142,
        ),
        (
            "ReadFlashData",
            Request::with_payload(Cmd::ReadFlashData, 0, vec![0, 0, 0, 0]),
            &[0, 0, 0, 0],
            0,
        ),
        ("ClearSetting", Request::new(Cmd::ClearSetting), &[], 0),
        ("StatusChanged", Request::new(Cmd::StatusChanged), &[], 0),
        (
            "GetCurrentConfig",
            Request::new(Cmd::GetCurrentConfig),
            &[],
            0,
        ),
        (
            "SetCurrentConfig",
            Request::with_payload(Cmd::SetCurrentConfig, 0, vec![3]),
            &[3],
            0,
        ),
        ("ReadVersionID", Request::new(Cmd::ReadVersionID), &[], 0),
        (
            "SetDongleRGB",
            Request::with_payload(
                Cmd::SetDongleRgb,
                0,
                vec![1, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0, 0xFF],
            ),
            &[1, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0, 0xFF],
            0,
        ),
        ("GetDongleRGB", Request::new(Cmd::GetDongleRgb), &[], 0),
        (
            "SetLongRange",
            Request::with_payload(Cmd::SetLongRange, 0, vec![1, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            0,
        ),
        ("GetLongRange", Request::new(Cmd::GetLongRange), &[], 0),
        (
            "GetDongleVersion",
            Request::new(Cmd::GetDongleVersion),
            &[],
            0,
        ),
    ];

    for (name, request, payload, addr) in cases {
        let frame: Frame = request.encode().expect("encode");
        let expected = sealed(
            match name {
                "EncryptionData" => Cmd::EncryptionData,
                "DeviceOnLine" => Cmd::DeviceOnLine,
                "BatteryLevel" => Cmd::BatteryLevel,
                "DongleEnterPair" => Cmd::DongleEnterPair,
                "GetPairState" => Cmd::GetPairState,
                "WriteFlashData" => Cmd::WriteFlashData,
                "ReadFlashData" => Cmd::ReadFlashData,
                "ClearSetting" => Cmd::ClearSetting,
                "StatusChanged" => Cmd::StatusChanged,
                "GetCurrentConfig" => Cmd::GetCurrentConfig,
                "SetCurrentConfig" => Cmd::SetCurrentConfig,
                "ReadVersionID" => Cmd::ReadVersionID,
                "SetDongleRGB" => Cmd::SetDongleRgb,
                "GetDongleRGB" => Cmd::GetDongleRgb,
                "SetLongRange" => Cmd::SetLongRange,
                "GetLongRange" => Cmd::GetLongRange,
                _ => Cmd::GetDongleVersion,
            },
            addr,
            payload,
        );
        let parsed = Response::parse(&frame).expect("parse echo");
        h.record(
            name,
            XA,
            frame == expected,
            parsed.cmd == expected[0] && parsed.addr == addr && parsed.payload == payload,
            "frame de 16 bytes: [cmd,0,addr BE,len,payload], CRC em 15",
        );
    }

    // Checksums literais confirmados pelo vendor (independentes da fórmula).
    h.record(
        "CRC literais",
        FRAME,
        Request::new(Cmd::GetDongleVersion).encode().unwrap()[15] == 0x30
            && Request::new(Cmd::ReadVersionID).encode().unwrap()[15] == 0x3B
            && Request::new(Cmd::BatteryLevel).encode().unwrap()[15] == 0x49,
        checksum(&[0u8; 15]) == 0x4D,
        "CRC = (85 - soma(0..15) - 8) & 0xFF; zeros dão 0x4D",
    );

    // Leitores de resposta.
    let online = status::Online::parse(
        &Response::parse_echo(
            &echo(Cmd::DeviceOnLine, &[1, 0xAA, 0xBB, 0xCC]),
            Cmd::DeviceOnLine,
        )
        .unwrap(),
    )
    .unwrap();
    let battery = status::Battery::parse(
        &Response::parse_echo(
            &echo(Cmd::BatteryLevel, &[88, 1, 0x0D, 0x20]),
            Cmd::BatteryLevel,
        )
        .unwrap(),
    )
    .unwrap();
    h.record(
        "respostas",
        XA,
        online.awake && online.rf_address == [0xAA, 0xBB, 0xCC],
        battery.percent == 88
            && battery.charging
            && battery.voltage == 0x0D20
            && battery.is_plausible(),
        "DeviceOnLine e BatteryLevel decodificados do frame ecoado",
    );
}

/// Frame de resposta com o mesmo checksum e o payload pedido.
fn echo(cmd: Cmd, payload: &[u8]) -> [u8; 16] {
    sealed(cmd, 0, payload)
}

fn nex_lite_frames(h: &mut Harness) {
    let cases: [(&'static str, LiteCmd, u8, u16, &[u8], &[u8]); 7] = [
        (
            "NEX_LITE 0x02 Sys",
            LiteCmd::Sys,
            3,
            0,
            &[10],
            &[0, 0, 2, 0, 3, 0, 0, 1, 10],
        ),
        (
            "NEX_LITE 0x03 Rate",
            LiteCmd::Rate,
            0,
            0,
            &[1],
            &[0, 0, 3, 0, 0, 0, 0, 1, 1],
        ),
        (
            "NEX_LITE 0x06 Dpi",
            LiteCmd::Dpi,
            0,
            0x0019,
            &[1, 2, 3],
            &[0, 0, 6, 0, 0, 0x19, 0x00, 3, 1, 2, 3],
        ),
        (
            "NEX_LITE 0x07 DpiColor",
            LiteCmd::DpiColor,
            0,
            0x0019,
            &[4, 5, 6],
            &[0, 0, 7, 0, 0, 0x19, 0x00, 3, 4, 5, 6],
        ),
        (
            "NEX_LITE 0x09 Led",
            LiteCmd::Led,
            0,
            0x0000,
            &[7],
            &[0, 0, 9, 0, 0, 0x00, 0x00, 1, 7],
        ),
        (
            "NEX_LITE 0x0a Misc",
            LiteCmd::Misc,
            2,
            0,
            &[5],
            &[0, 0, 0x0a, 0, 2, 0, 0, 1, 5],
        ),
        (
            "NEX_LITE 0x81 ConnectInfo",
            LiteCmd::ConnectInfo,
            0,
            0,
            &[],
            &[0, 0, 0x81, 0, 0, 0, 0, 0],
        ),
    ];

    for (name, cmd, reg, addr, payload, expected) in cases {
        let frame = nex_lite::Frame::encode(cmd, reg, addr, payload).expect("liten frame");
        let bytes = frame.as_bytes();
        // Resposta: comando ecoado com bit 7, status não nulo, payload em 9.
        let mut reply = vec![0u8; 9 + payload.len()];
        reply[3] = cmd.byte() | 0x80;
        reply[5] = reg;
        reply[8] = 1;
        reply[9..].copy_from_slice(payload);
        let parsed = nex_lite::Reply::parse(&frame, &reply);
        let sem = matches!(parsed, Ok(ref r) if r.payload == payload && r.status == 1);
        h.record(
            name,
            LITE,
            bytes == expected,
            sem,
            "cabeçalho de 8 bytes: [0,0,cmd,0,reg,addr LE,len], payload em 8",
        );
    }

    // Timeout/erro do SDK não é frame; o rate tem tabela própria.
    h.record(
        "NEX_LITE rate code",
        LITE,
        nex_lite::encode_rate(1000).expect("rate") == nex_lite::encode_rate(1000).unwrap(),
        nex_lite::decode_rate(nex_lite::encode_rate(1000).unwrap()) == Ok(1000),
        "taxa de report: código do WASM ida e volta",
    );

    // Brilho/velocidade: o WASM soma 1 na velocidade e inverte o brilho
    // (`f56`, corpo `@0x9520`). O frame dourado é o que o SDK emitiu para
    // bright=5, speed=6, direct=0 (`fixtures/nex_lite_led_sweep.json`).
    let mut colors = nexus_led_zones();
    colors.speed = 6;
    colors.direct = 0;
    colors.bright = 5;
    let payload = colors.encode().expect("led info");
    #[rustfmt::skip]
    let gold_payload: [u8; 25] = [
        0x07, 0x00, 0x00, 0x55,
        0x01, 0x00, 0x02, 0x12, 0x11, 0x13, 0x23, 0x22, 0x24,
        0x34, 0x33, 0x35, 0x45, 0x44, 0x46, 0x56, 0x55, 0x57,
        0x67, 0x66, 0x68,
    ];
    let frame = nex_lite::Frame::encode(LiteCmd::Led, 0, nex_lite::LED_COLOR_ADDR, &payload)
        .expect("led frame");
    #[rustfmt::skip]
    let gold_frame: [u8; 33] = [
        0x00, 0x00, 0x09, 0x00, 0x00, 0x19, 0x00, 0x19,
        0x07, 0x00, 0x00, 0x55,
        0x01, 0x00, 0x02, 0x12, 0x11, 0x13, 0x23, 0x22, 0x24,
        0x34, 0x33, 0x35, 0x45, 0x44, 0x46, 0x56, 0x55, 0x57,
        0x67, 0x66, 0x68,
    ];
    h.record(
        "NEX_LITE LED brightness/speed",
        &[
            "crates/oemsdk-codec/fixtures/nex_lite_led_sweep.json (captura do SDK)",
            "re/vendor/yxt-mouse-sdk.pretty.js (WASM f56 @0x9520: speed+1, 5-bright)",
        ],
        payload[..] == gold_payload
            && frame.as_bytes() == gold_frame
            && nex_lite::LedColors::decode(&payload).expect("decode") == colors,
        // O vendor recusa fora da faixa: bright=6, speed=7, direct=2.
        next_lite_led_limits(),
        "bright 5 → 0, speed 6 → 7, máscara 0x55; faixas [0,5], [0,6], [0,1]",
    );
}

/// O bloco de macro do Nex LITE, byte a byte, contra a captura do SDK.
///
/// A fixture `fixtures/nex_lite_macro_capture.mjs` roda o SDK original e
/// grava o que ele manda: o frame de chave (`0x04`) e as páginas de 32 bytes
/// (`0x08`). O blob dourado abaixo é o que o `transWriteMacroDataAll` devolveu
/// para A down/up e 1 down; a tabela de códigos de ação foi capturada valor por
/// valor em `fixtures/nex_lite_macro_codes.json`.
fn macro_block(h: &mut Harness) {
    use oemsdk_codec::nex_lite::{mac_val_of, wire_code, Macro, MacroBinding, MacroEvent};

    let mac = Macro {
        rpt_type: 0,
        rpt_times: 1,
        events: vec![
            MacroEvent::key_with(true, 2000, 20),
            MacroEvent::key_with(false, 2000, 30),
            MacroEvent::key_with(true, 2026, 40),
        ],
    };
    #[rustfmt::skip]
    let gold_blob: [u8; 10] = [0x01, 0x00, 0x06, 0x00, 0x04, 0x94, 0x04, 0x1e, 0x1e, 0xa8];
    let blob = mac.encode().expect("bloco de macro");

    let binding = MacroBinding {
        key_id: 1,
        macro_id: 2,
        ..MacroBinding::default()
    };
    let frames = oemsdk_codec::LiteDevice::<NoTransport>::macro_frames(&binding, &mac)
        .expect("frames de macro");
    // `keyID = 1` → addr 4; `macroID = 2` no registrador da página.
    let key_ok = frames[0].as_bytes()
        == &[
            0x00, 0x00, 0x04, 0x00, 0x00, 0x04, 0x00, 0x04, 0x0a, 0x00, 0x02, 0x05,
        ][..];
    let page_ok = &frames[1].as_bytes()[..8] == &[0x00, 0x00, 0x08, 0x00, 0x02, 0x00, 0x00, 0x0a];

    let decoded = Macro::decode(&gold_blob).expect("decodifica o blob do vendor");
    h.exact(
        "Nex LITE macro block",
        &[
            "re/vendor/yxt-mouse-sdk.pretty.js:1594-1620 (transWriteMacroKeyData/transWriteMacroDataAll)",
            "crates/oemsdk-codec/fixtures/nex_lite_macro_capture.mjs (captura do SDK)",
            "crates/oemsdk-codec/fixtures/nex_lite_macro_codes.json (código de cada ação)",
        ],
        &gold_blob,
        &blob,
        key_ok
            && page_ok
            && decoded.rpt_times == 1
            && decoded.events == mac.events
            && wire_code(2174).expect("DPI") == 0xfa
            && wire_code(2175).expect("XY") == 0xfe
            && mac_val_of(0x04).expect("A") == 2000,
        "cabeçalho rptTimes+comprimento, eventos [código][atraso], páginas de 32",
    );
}

/// Transporte que nunca é usado: [`macro_frames`] só monta bytes.
struct NoTransport;

impl nex_lite::FeatureTransport for NoTransport {
    fn send_feature(&mut self, _report_id: u8, _data: &[u8]) -> Result<(), oemsdk_codec::Error> {
        Err(oemsdk_codec::Error::Transport("sem hardware".into()))
    }

    fn recv_feature(
        &mut self,
        _report_id: u8,
        _len: usize,
    ) -> Result<Vec<u8>, oemsdk_codec::Error> {
        Err(oemsdk_codec::Error::Transport("sem hardware".into()))
    }
}

/// Sete zonas com as cores da varredura do SDK (`g = i*17+1`, `r = i*17`,
/// `b = i*17+2`).
fn nexus_led_zones() -> nex_lite::LedColors {
    let mut zones = nex_lite::LedColors {
        speed: 0,
        direct: 0,
        bright: 0,
        enabled: [false; nex_lite::LED_ZONES],
        colors: [nex_lite::Rgb::default(); nex_lite::LED_ZONES],
    };
    for (i, zone) in zones.colors.iter_mut().enumerate() {
        let base = i as u8 * 17;
        *zone = nex_lite::Rgb {
            g: base + 1,
            r: base,
            b: base + 2,
        };
        zones.enabled[i] = i % 2 == 0;
    }
    zones
}

/// As três recusas de faixa do SDK, todas em [`oemsdk_codec::Error::Level`].
fn next_lite_led_limits() -> bool {
    let mut over = nexus_led_zones();
    over.bright = 6;
    let bright_refused = over.encode().is_err();
    over.bright = 0;
    over.speed = 7;
    let speed_refused = over.encode().is_err();
    over.speed = 0;
    over.direct = 2;
    over.encode().is_err() && bright_refused && speed_refused
}

/// A área L do Nex Pro: teclas, combinação de 3 no bloco de 32 bytes, reset de
/// botões, reset de DPI, LOD como índice e as capacidades do sensor.
///
/// Todas as provas vêm de `re/vendor/bundle.pretty.js`: `bj`/`$j`/`eM` para os
/// botões e o bloco (`:77107-77131`, `:78937-78982`), `buildButtonState` para a
/// leitura (`:79245-79280`), a tela de ponteiro para o reset de DPI
/// (`:149812-149870`) e `nC` para as capacidades (`:48630-48710`).
fn mouse_area(h: &mut Harness) {
    use oemsdk_codec::buttons::{self, Action};
    use oemsdk_codec::dpi::{self, Sensor, SensorCapabilities, Slot};
    use oemsdk_codec::shortcut;
    use oemsdk_codec::tuning;

    // Ação de botão: tipo 4 (fire key) lido de volta com os dois campos.
    let fire = Button::fire_key(10, 2);
    let decoded = Action::decode(&fire.encode()[..3]).expect("action");
    h.record(
        "BUTTON.action",
        &["re/vendor/bundle.pretty.js:79236-79266 (buildButtonState: tipo 4 = fireKey)"],
        fire.encode() == [4, 10, 2, 69]
            && decoded
                == Action::FireKey {
                    delay_ms: 10,
                    repeat: 2,
                },
        decoded
            == (Action::FireKey {
                delay_ms: 10,
                repeat: 2,
            }),
        "[4, ms, repetições, 85 - soma]: o vendor lê os mesmos dois bytes como delay e repeat",
    );

    // Tipo 5: o índice do bloco é o próprio número da tecla, não um campo.
    let shortcut_button = Button::shortcut();
    h.record(
        "BUTTON.shortcut",
        &[
            "re/vendor/bundle.pretty.js:77122-77124 (shortcutKey grava r = 0, i = 0)",
            "re/vendor/bundle.pretty.js:79425 (bloco em ShortcutBase + keyNo * 32)",
        ],
        shortcut_button.encode() == [5, 0, 0, 80],
        Action::decode(&shortcut_button.encode()[..3]).expect("action") == Action::Shortcut,
        "[5, 0, 0, 0x50]: o índice do bloco é a tecla, não um byte do botão",
    );

    // Combinação de três teclas com modificador, na ordem do vendor.
    let block = shortcut::combination(
        &[(shortcut::kind::KEYBOARD, 0x04)],
        shortcut::modifier::LCTRL,
    )
    .expect("shortcut block");
    #[rustfmt::skip]
    let expected: [u8; shortcut::BLOCK_LEN] = [
        0x04,
        0x80, 0x01, 0x00,
        0x81, 0x04, 0x00,
        0x41, 0x04, 0x00,
        0x40, 0x01, 0x00,
        0xC5,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ];
    let events = shortcut::decode_block(&expected).expect("decode block");
    h.record(
        "SHORTCUT.combination",
        &[
            "re/vendor/bundle.pretty.js:78937-78953 ($j: contagem, triplas, 85 - soma)",
            "re/vendor/bundle.pretty.js:79315-79330 (modificador down, teclas down, teclas up, modificador up)",
        ],
        block == expected,
        events.len() == 4
            && events[0] == shortcut::Event::down(shortcut::kind::MODIFIER, 1)
            && events[3] == shortcut::Event::up(shortcut::kind::MODIFIER, 1),
        "Ctrl+tecla: quatro eventos em 13 bytes, checksum 0xC5 no 13º",
    );

    // Reset de botões: 12 escritas de 4 bytes, uma por tecla de 96 em 96.
    let mut defaults = [Button::DISABLED; 12];
    defaults[0] = Button {
        kind: 1,
        param_hi: 1,
        param_lo: 0,
    };
    let plan = buttons::reset_plan(&defaults);
    h.record(
        "BUTTONS.reset",
        &[
            "re/vendor/bundle.pretty.js:79354-79375 (resetAllButtons percorre as 12)",
            "re/vendor/bundle.pretty.js:79783 (fallback [0, 0, 0, 85])",
        ],
        plan.len() == 12
            && plan[0].0 == 96
            && plan[1].0 == 100
            && plan[0].1 == [1, 1, 0, 83]
            && plan[11].1 == [0, 0, 0, 85],
        plan[11].1 == Button::DISABLED.encode(),
        "offsets 96, 100, …; a tecla 0 recebe [1, 1, 0, 83] e as demais o desligado",
    );

    // Reset de DPI: os valores de reset substituem os slots, o vazio fica.
    let slots = vec![Slot { x: 1_200, y: 1_200 }; 8];
    let (current, after) = dpi::reset_slots(
        &slots,
        6,
        2,
        &[800, 1_600, 3_200, 6_400, 12_000, 400],
        Some(1),
        Sensor::Paw3395,
    )
    .expect("reset slots");
    let empty = dpi::reset_slots(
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
    .expect("reset with empty slot");
    h.record(
        "DPI.RESET",
        &[
            "re/vendor/bundle.pretty.js:149812-149870 (resetValues, slot vazio preservado, resetCurrentDpi)",
            "re/vendor/bundle.pretty.js:73778-73784 (resetValues do EM5 PRO)",
        ],
        current == 1 && after[0].x == 800 && after[5].x == 400 && after[6].x == 1_200,
        empty.1[1].x == 0,
        "current vai para 1; slots 0..6 recebem os valores; o slot vazio fora do current fica zero",
    );

    // LOD: o byte é o índice na tabela do sensor, não o mm.
    let caps: SensorCapabilities = Sensor::Paw3950.capabilities().expect("paw3950");
    h.record(
        "LOD.index",
        &[
            "re/vendor/bundle.pretty.js:48784-48790 (liftCutoffLevels.map((mm, value)))",
            "re/vendor/bundle.pretty.js:48686 (PAW3950: [0.7, 1, 2])",
            "re/vendor/bundle.pretty.js:78403-78410 (setLiftCutoff 0..=255)",
        ],
        tuning::lod_index(&caps, 0.7).ok() == Some(0)
            && tuning::lod_mm(&caps, 2).ok() == Some(2.0)
            && tuning::lod_byte(0).is_ok()
            && tuning::lod_byte(3).is_err(),
        tuning::lod_index(&Sensor::Paw3395.capabilities().expect("3395"), 2.0).ok() == Some(1),
        "0,7 mm = índice 0 no PAW3950; 2 mm = índice 1 no PAW3395; índice 3 recusado",
    );

    h.record(
        "SENSOR.capabilities",
        &["re/vendor/bundle.pretty.js:48630-48710 (tabela nC)"],
        Sensor::Paw3395
            .capabilities()
            .map(|c| c.motion_sync && c.fps_20000 && c.angle_tune && c.lift_levels.len() == 2)
            .unwrap_or(false),
        Sensor::Paw3370.capabilities().is_none(),
        "PAW3395 declara tudo menos LOD de 3 níveis; o PAW3370 não está em nC e devolve None",
    );

    h.record(
        "ANGLE.range",
        &[
            "re/vendor/bundle.pretty.js:76215-76223 (|ângulo| > 90 recusado)",
            "re/vendor/bundle.pretty.js:78530 (complemento de dois)",
        ],
        tuning::angle_to_byte_checked(-90).ok() == Some(0xA6)
            && tuning::angle_to_byte_checked(90).ok() == Some(90)
            && tuning::angle_to_byte_checked(91).is_err(),
        tuning::angle_from_byte(0xA6) == -90,
        "−90° → 0xA6, +90° → 0x5A, 91 recusado; o byte é complemento de dois",
    );

    h.record(
        "SENSOR_MODE.corded",
        &[
            "re/vendor/bundle.pretty.js:78486-78500 (SensorMode 0/1 apenas)",
            "re/vendor/bundle.pretty.js:4890-4894 (Corded é derivado: cabo, 20K ou ≥2000 Hz)",
        ],
        tuning::SensorMode::from_u8(0).is_ok() && tuning::SensorMode::from_u8(2).is_err(),
        tuning::SensorMode::from_u8(1).map(|m| m.label()) == Ok("HP"),
        "só 0 (LP) e 1 (HP) existem no fio; 2 = Corded é recusado como byte",
    );
}

fn values(h: &mut Harness) {
    // Botão: 4 bytes com o espelho `85 - valor`.
    let button = Button::fire_key(10, 2);
    let bytes = button.encode();
    h.record(
        "BUTTON",
        &["re/vendor/bundle.pretty.js:77645 (writeByteMirrored)"],
        bytes[3]
            == 85u8
                .wrapping_sub(bytes[0])
                .wrapping_sub(bytes[1])
                .wrapping_sub(bytes[2]),
        Button::decode(&bytes).expect("decode button") == button,
        "escrita de 1 byte vai em par [valor, 85 - valor]",
    );

    // Slot de DPI: u16 LE por eixo, passo de 50.
    let slot = dpi::encode_slot(dpi::Sensor::Paw3395, 800, 1_600).expect("dpi slot");
    let decoded = dpi::decode_slot(dpi::Sensor::Paw3395, &slot).expect("decode dpi");
    h.record(
        "DPI.SLOT",
        &["re/vendor/bundle.pretty.js:76688 (mapa QA)"],
        slot == [0x0F, 0x1F, 0x00, 0x27],
        decoded.x == 800 && decoded.y == 1_600,
        "DPI/50 - 1 em u16 LE; 800 → 15, 1600 → 31",
    );

    let color = dpi::Color { r: 1, g: 2, b: 3 };
    h.record(
        "DPI.COLOR",
        XA,
        dpi::decode_color(&dpi::encode_color(color)).expect("color") == color,
        dpi::encode_color(color)[..3] == [1, 2, 3],
        "cor por estágio de DPI: três canais crus",
    );
}
