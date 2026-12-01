//! `sonix-codec` — família A (web `AA 55`) e família B (`04 <cmd>`).
//!
//! As fixtures vêm de `docs/MACOS-800A.md` e `docs/PER-KEY-RGB.md` do projeto
//! MIT `wsclx/ak820pro-modder`, de `ai-docs/hid-protocol.md` de
//! `parsiya/f108-pro`, e das linhas de `re/vendor/bundle.pretty.js` anotadas
//! nos módulos.

use sonix_codec::ack::ControlAck;
use sonix_codec::feature_keymap::{
    decode_remap_table, encode_remap_table, FeatureKeyAction, RemapLayer, FEATURE_REMAP_BYTES,
};
use sonix_codec::feature_macro::{
    decode_macros, encode_macros, macro_init_packet, Macro, MacroStep,
};
use sonix_codec::feature_settings::{
    clock_data_packet, decode_clock_data_packet, parse_commit_state, sleep_data_packet,
    sleep_preamble, Clock, CommitState,
};
use sonix_codec::keymap::{web_keymap_frames, CMD_SET_KEY};
use sonix_codec::lcd::web_chunk_header;
use sonix_codec::lighting::{web_lighting_frame, Direction, LedMode, LedParam, Rgb};
use sonix_codec::perkey::{
    custom_mode_packet, decode_feature_bank, decode_web_map, encode_96_map, encode_feature_bank,
    encode_web_map, BankFlavour, KeyColor, FEATURE_BANK_BYTES, WEB_LED_COUNT,
};

use crate::{FamilyReport, Harness};

const PERKEY: &[&str] = &[
    "wsclx/ak820pro-modder docs/PER-KEY-RGB.md:59-69",
    "parsiya/f108-pro pkg/aula/perkey.go:212-225",
];
const PROTOCOL_MACOS: &[&str] = &["wsclx/ak820pro-modder docs/MACOS-800A.md:61-67"];
const PROTOCOL_WEB: &[&str] = &["wsclx/ak820pro-modder docs/PROTOCOL.md:62-76,110-140"];
const HID_DOC: &[&str] = &["parsiya/f108-pro ai-docs/hid-protocol.md:604-621"];

const IMPLEMENTED: &[&str] = &[
    "LIGHTING.feature(0x13)",
    "LIGHTING.web(0x23)",
    "PERKEY.bank(0x23)",
    "PERKEY.bank-slot0",
    "PERKEY.web-map(36)",
    "PERKEY.96-map",
    "PERKEY.custom-mode(0x80)",
    "KEYMAP.remap(0x11/0x27)",
    "KEYMAP.web(0x22)",
    "MACRO(0x19/0x15)",
    "SLEEP(0x17)",
    "CLOCK(0x28)",
    "BATTERY(0x20/0x01)",
    "LCD.web-chunk-header",
    "ACK",
];

pub fn run() -> FamilyReport {
    let mut h = Harness::new("sonix-codec", IMPLEMENTED);

    lighting(&mut h);
    perkey(&mut h);
    keymap(&mut h);
    macros_settings(&mut h);
    ack_and_lcd(&mut h);

    for (cmd, why) in [
        ("BLE 0xFEFE", "a pilha Bluetooth tem descritor e comandos próprios; nenhum frame foi modelado"),
        ("ISO keymap", "nenhuma fonte publica light_index/key_index para ISO (REPORT.md §7.1)"),
        ("family-B device-info query", "o protocolo é write-only; só a bateria 0x20/0x01 é legível (hid-protocol.md:142-155)"),
        ("2.4 GHz macro/lighting", "os caminhos 05 10 e de macro wireless não foram implementados (REPORT.md §7.11)"),
        ("LCD animation content", "o cabeçalho e o chunking existem; a codificação do stream de imagem não foi validada em hardware"),
        ("FeatureFf13 capabilities", "Profile::FeatureFf13 devolve keymap/macros/device_info=false por fidelidade ao upstream; consultar o módulo, não a flag"),
    ] {
        h.gap(cmd, why);
    }

    h.finish()
}

fn lighting(h: &mut Harness) {
    let param = LedParam {
        mode: LedMode::Static,
        rgb: Rgb::new(0, 255, 255),
        brightness: 5,
        ..LedParam::default()
    };
    let packet = param.encode_feature().expect("feature lighting");
    let expected = [
        0x07, 0x00, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00,
        0x55, 0xAA,
    ];
    let decoded = LedParam::decode_feature(&packet).expect("decode feature lighting");
    h.exact(
        "LIGHTING.feature(0x13)",
        PROTOCOL_MACOS,
        &expected,
        &packet,
        decoded.mode == LedMode::Breath && decoded.brightness == 5 && decoded.rgb == param.rgb,
        "estático vira Breath (7) no perfil 0xFF13; RGB em 2..4",
    );

    let param = LedParam {
        mode: LedMode::Static,
        rgb: Rgb::new(255, 0, 0),
        brightness: 5,
        speed: 0,
        direction: Direction::Left,
        ..LedParam::default()
    };
    let frame = web_lighting_frame(&param).expect("web lighting");
    let expected = [
        0xAA, 0x23, 0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0xFF, 0x00, 0x00, 0xFF, 0x00,
        0x00, 0x00, 0x00, 0x05,
    ];
    let bytes = frame.as_bytes();
    let ok = bytes[..18] == expected && bytes[22..24] == [0xAA, 0x55] && bytes[24] == 0;
    h.record(
        "LIGHTING.web(0x23)",
        PROTOCOL_WEB,
        ok,
        bytes[1] == 0x23 && bytes[2] == 0x10,
        "família A: AA 23, 16 bytes de payload, trailer AA 55 em 22",
    );
}

fn perkey(h: &mut Harness) {
    // Family-B bank: four one-based LEDs.
    let colors = [
        KeyColor::new(39, Rgb::new(255, 0, 0)),
        KeyColor::new(56, Rgb::new(0, 255, 0)),
        KeyColor::new(57, Rgb::new(0, 0, 255)),
        KeyColor::new(58, Rgb::new(255, 255, 0)),
    ];
    let bank = encode_feature_bank(&colors, BankFlavour::Ak820Ansi).expect("bank");
    let decoded = decode_feature_bank(&bank).expect("decode bank");
    let mut expected = [0u8; FEATURE_BANK_BYTES];
    for kc in &colors {
        let off = usize::from(kc.light_index) * 4;
        expected[off..off + 4].copy_from_slice(&[
            kc.light_index,
            kc.rgb.r,
            kc.rgb.g,
            kc.rgb.b,
        ]);
    }
    expected[574..].copy_from_slice(&[0xAA, 0x55]);
    let wire_ok = bank == expected;
    h.exact(
        "PERKEY.bank(0x23)",
        PERKEY,
        &expected[..8],
        &bank[..8],
        wire_ok && decoded == colors.to_vec() && bank[574..] == [0xAA, 0x55],
        "quatro LEDs em index*4; trailer AA 55 em 574",
    );

    // Defect (a) regression: slot 0 is not a vendor LED (indices are one-based
    // with row gaps), so a bank with data in slot 0 must not decode to LED 0
    // and must not survive a decode→encode round-trip as a new key.
    let mut mapper = [0u8; FEATURE_BANK_BYTES];
    mapper[0..4].copy_from_slice(&[0x00, 0x10, 0x20, 0x30]); // bogus slot 0
    mapper[4..8].copy_from_slice(&[0x01, 0x04, 0x05, 0x06]); // LED 1
    mapper[574..].copy_from_slice(&[0xAA, 0x55]);
    let decoded = decode_feature_bank(&mapper).expect("decode slot0 bank");
    let no_zero = decoded.iter().all(|kc| kc.light_index != 0);
    let reencoded = encode_feature_bank(&decoded, BankFlavour::Ak820Ansi).expect("reencode");
    let stable = reencoded[4..8] == mapper[4..8] && reencoded[0..4] == [0, 0, 0, 0];
    h.record(
        "PERKEY.bank-slot0",
        PERKEY,
        decoded.len() == 1 && stable,
        no_zero,
        "slot 0 é reservado (índices 1-based): decode ignora e encode não o recria",
    );

    // Family-A 512-byte positional map.
    let colors = [Rgb::new(1, 2, 3); WEB_LED_COUNT];
    let map = encode_web_map(&colors).expect("web map");
    let decoded = decode_web_map(&map).expect("decode web map");
    h.exact(
        "PERKEY.web-map(36)",
        &[
            "re/vendor/bundle.pretty.js:102020-102033",
            "wsclx/ak820pro-modder docs/PROTOCOL.md:110",
        ],
        &[0x00, 0x01, 0x02, 0x03, 0x01, 0x01, 0x02, 0x03],
        &map[..8],
        decoded.len() == WEB_LED_COUNT && decoded[0] == Rgb::new(1, 2, 3),
        "mapa posicional de 128 LEDs: [índice, R, G, B] a cada 4",
    );

    // 96-key map: index 1 lands at 4, index 0 and 96 are skipped.
    let colors = [
        KeyColor::new(0, Rgb::new(9, 9, 9)),
        KeyColor::new(1, Rgb::new(4, 5, 6)),
        KeyColor::new(96, Rgb::new(9, 9, 9)),
    ];
    let map = encode_96_map(&colors).expect("96 map");
    h.exact(
        "PERKEY.96-map",
        PERKEY,
        &[0x00, 0x00, 0x00, 0x00, 0x01, 0x04, 0x05, 0x06],
        &map[..8],
        map[..4] == [0, 0, 0, 0] && map[4..8] == [1, 4, 5, 6],
        "mapa de 96 LEDs: mesmos limites 1..=95 do encoder do vendor",
    );

    let packet = custom_mode_packet(5).expect("custom mode");
    h.exact(
        "PERKEY.custom-mode(0x80)",
        PERKEY,
        &[0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x55, 0xAA],
        &packet,
        packet[0] == 0x80 && packet[9] == 5,
        "pacote de modo cru: 0x80, brilho em 9, 55 AA em 14",
    );
}

fn keymap(h: &mut Harness) {
    let table = encode_remap_table(&[(55, FeatureKeyAction::modifier(0xE0).unwrap())])
        .expect("remap table");
    let decoded = decode_remap_table(&table).expect("decode remap");
    let sem = decoded == vec![(55, FeatureKeyAction::modifier(0xE0).unwrap())];
    h.exact(
        "KEYMAP.remap(0x11/0x27)",
        &["parsiya/f108-pro ai-docs/key-remap-protocol.md:256-274"],
        &[0x02, 0x01, 0x00, 0x00],
        &table[220..224],
        sem && table.len() == FEATURE_REMAP_BYTES && table[574..] == [0xAA, 0x55],
        "CapsLock (55) → Left Ctrl: slot em 55*4=220, trailer em 574",
    );

    let laptop = vec![0x11u8; 512];
    let frames = web_keymap_frames(CMD_SET_KEY, &laptop).expect("web keymap");
    let first = frames[0].as_bytes();
    let sem = frames.len() == 10 && frames[9].as_bytes()[6] == 1;
    h.exact(
        "KEYMAP.web(0x22)",
        &["wsclx/ak820pro-modder docs/PROTOCOL.md:117-140"],
        &[0xAA, CMD_SET_KEY, 56, 0x00, 0x00, 0x00, 0x00],
        &first[..7],
        sem,
        "512 bytes em 10 frames de 56; last_packet só no décimo",
    );

    // Remap init packets differ only in command byte.
    let base = RemapLayer::Base.init_packet();
    let fnn = RemapLayer::Fn.init_packet();
    h.record(
        "KEYMAP.init",
        &["parsiya/f108-pro ai-docs/key-remap-protocol.md:38-45"],
        base[..9] == [0x04, 0x11, 0, 0, 0, 0, 0, 0, 9]
            && fnn[..9] == [0x04, 0x27, 0, 0, 0, 0, 0, 0, 9],
        base[10..].iter().all(|b| *b == 0),
        "04 11 (base) e 04 27 (Fn), subcomando 9 em 8",
    );
}

fn macros_settings(h: &mut Harness) {
    let macros = [
        Macro::new(vec![MacroStep::KeyDown(0x04), MacroStep::KeyUp(0x04)]),
        Macro::default(),
    ];
    let buf = encode_macros(&macros).expect("macros");
    let decoded = decode_macros(&buf).expect("decode macros");
    h.exact(
        "MACRO(0x19/0x15)",
        &["parsiya/f108-pro ai-docs/macro-protocol.md:284-298"],
        &[0x90, 0x01, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF],
        &buf[..8],
        decoded.len() == 100 && decoded[0] == macros[0] && decoded[1] == macros[1] && macro_init_packet()[..9] == [0x04, 0x19, 0, 0, 0, 0, 0, 0, 0],
        "buffer de macro: contagem 90 01, slots vazios FF, init 04 19",
    );

    let data = sleep_data_packet(5).expect("sleep");
    h.exact(
        "SLEEP(0x17)",
        &["wsclx/ak820pro-modder docs/MACOS-800A.md:64-67"],
        &[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02],
        &data[..9],
        data[62..] == [0xAA, 0x55] && sleep_preamble()[..10] == [0x04, 0x17, 0x01, 0, 0, 0, 0, 0, 1, 0],
        "passo 2 = 5 minutos, AA 55 em 62; preâmbulo 04 17 01",
    );

    let clock = Clock::new(2026, 11, 30, 14, 5, 9).expect("clock");
    let packet = clock_data_packet(&clock).expect("clock packet");
    let (back, weekday) = decode_clock_data_packet(&packet).expect("decode clock");
    h.exact(
        "CLOCK(0x28)",
        HID_DOC,
        &[0x00, 0x01, 0x5A, 0x1A, 0x0B, 0x1E, 0x0E, 0x05, 0x09, 0x00, 0x01],
        &packet[..11],
        back == clock && weekday == 1 && packet[62..] == [0xAA, 0x55],
        "00 01 5A, ano%2000, data/hora, dia da semana em 10",
    );

    let battery = sonix_codec::device_info::decode_feature_battery(&[0, 0x20, 0x01, 0, 85]);
    h.record(
        "BATTERY(0x20/0x01)",
        &["wsclx/ak820pro-modder docs/MACOS-800A.md:41-42"],
        battery == sonix_codec::Battery::Percent(85),
        battery == sonix_codec::Battery::Percent(85),
        "única leitura da família B: 20 01 devolve o percentual",
    );

    let reply = [0x04, 0x02, 0x00, 0x01, 0x07, 0x02];
    h.record(
        "COMMIT_STATE",
        &["parsiya/f108-pro ai-docs/hid-protocol.md:134-140"],
        parse_commit_state(&reply) == Some(CommitState { mode: 7, state: 2 }),
        true,
        "resposta 04 02 00 01 07 02 → modo 7, estado 2",
    );
}

fn ack_and_lcd(h: &mut Harness) {
    let ack = ControlAck::parse(&[0x04, 0x18, 0x00, 0x01]).expect("ack");
    h.record(
        "ACK",
        &["wsclx/ak820pro-modder docs/HANDOFF.md:171-172"],
        ack.command == 0x18 && ack.subcommand == 0 && ack.status == 0x01,
        ack.is_ok() && !ack.is_busy(),
        "ack de controle: comando ecoado, status 1 aceito",
    );

    let header = web_chunk_header(0, 1);
    h.exact(
        "LCD.web-chunk-header",
        &["wsclx/ak820pro-modder docs/PROTOCOL.md:187-200"],
        &[0xAA, 0x50, 0x00, 0x00, 0x01, 0x00, 0x50, 0x06],
        &header,
        header[0] == 0xAA && header[7] == 0x06,
        "cabeçalho de 8 bytes: índice/total LE, magia 50 06",
    );
}
