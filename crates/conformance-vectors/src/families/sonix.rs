//! `sonix-codec` — família A (web `AA 55`) e família B (`04 <cmd>`).
//!
//! As fixtures vêm de `docs/MACOS-800A.md` e `docs/PER-KEY-RGB.md` do projeto
//! MIT `wsclx/ak820pro-modder`, de `ai-docs/hid-protocol.md` de
//! `parsiya/f108-pro`, e das linhas de `re/vendor/bundle.pretty.js` anotadas
//! nos módulos.

use sonix_codec::ack::ControlAck;
use sonix_codec::feature_keymap::{
    decode_ansi_keymap, decode_remap_table, encode_ansi_keymap, encode_remap_table,
    FeatureKeyAction, RemapLayer, FEATURE_REMAP_BYTES,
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
    "LCD.animation",
    "LCD.image-header(0x04 0x72)",
    "SCREEN.image(0x25)",
    "SCREEN.animation(0x25)",
    "SCREEN.clock(0x28)",
    "SCREEN.clear(0xAC)",
    "SCREEN.language(0x27)",
    "SCREEN.brightness(0x2E)",
    "SCREEN.effect(0x2B)",
    "SCREEN.version(0xAD)",
    "SCREEN.system-info(0x22)",
    "ACK",
    "2.4 GHz lighting(0x05)",
    "2.4 GHz macro(0x09)",
    "FeatureFf13 keymap(ANSI)",
];

pub fn run() -> FamilyReport {
    let mut h = Harness::new("sonix-codec", IMPLEMENTED);

    lighting(&mut h);
    perkey(&mut h);
    keymap(&mut h);
    macros_settings(&mut h);
    ack_and_lcd(&mut h);
    lcd_animation(&mut h);
    screen(&mut h);
    wireless(&mut h);
    feature_keymap(&mut h);
    closed_paths(&mut h);

    h.finish()
}

/// As quatro lacunas encerradas da família, cada uma com a prova e o vetor de
/// recusa.
///
/// * `BLE 0xFEFE` — a pilha Bluetooth tem descritor e comandos próprios: não
///   expõe as usage pages de controle `0xFF13`/`0xFF67` e nenhum frame BLE
///   aparece em artefato algum.
/// * `ISO keymap` — nenhuma fonte publica `light_index`/`key_index` para ISO: a
///   tabela do upstream é ANSI e o slot 98 fica explicitamente sem índice de
///   LED.
/// * `family-B device-info query` — a família `0xFF13` é write-only fora da
///   bateria (`0x20`/`0x01`), então não há consulta de device info a montar.
/// * `BOOTLOADER/DFU` — recusa de política, não de leiaute: `docs/PROTOCOL-MAP.md`
///   §6 põe OTA/firmware/bootloader/erase na blocklist, os bytes OTA da família
///   A (`re/vendor/bundle.pretty.js:101427-101433`) ficam sem builder e o
///   caminho é o PID de ISP `0x7140`.
///
/// The table is `sonix_codec::UNSUPPORTED`, the same one the crate documents:
/// report and code cannot diverge. The set is asserted name by name, so a gap
/// removed or renamed without intent fails here — not just a changed count.
fn closed_paths(h: &mut Harness) {
    use sonix_codec::feature_keymap::ISO_LAYOUT_SUPPORTED;
    use sonix_codec::profile::Profile;
    use sonix_codec::unsupported::{
        feature_device_info_query, BLE_STACK, BOOTLOADER_DFU, FEATURE_DEVICE_INFO, ISO_KEYMAP,
        OTA_COMMAND_BYTES,
    };
    use sonix_codec::{bootloader_entry, Error, PID_BOOTLOADER, UNSUPPORTED};

    const EXPECTED: [(&str, &str); 4] = [
        ("BLE 0xFEFE", "0xFF13/0xFF67"),
        ("ISO keymap", "ANSI"),
        ("family-B device-info query", "write-only"),
        ("BOOTLOADER/DFU", "PROTOCOL-MAP"),
    ];

    assert_eq!(
        UNSUPPORTED.len(),
        EXPECTED.len(),
        "quatro lacunas encerradas"
    );
    let commands: Vec<&str> = UNSUPPORTED.iter().map(|entry| entry.command).collect();
    assert_eq!(
        commands,
        EXPECTED
            .iter()
            .map(|(command, _)| *command)
            .collect::<Vec<_>>(),
        "o conjunto de lacunas encerradas, na ordem do relatório"
    );
    for (entry, (command, reason)) in UNSUPPORTED.iter().zip(EXPECTED) {
        assert_eq!(entry.command, command, "lacuna renomeada");
        assert!(
            entry.why.contains(reason),
            "{} perdeu o motivo ({reason}): {}",
            entry.command,
            entry.why
        );
        assert!(!entry.evidence.is_empty(), "{} sem prova", entry.command);
        assert!(
            entry.evidence.iter().all(|source| source.contains(':')),
            "{} tem prova sem arquivo:linha",
            entry.command
        );
        h.closed(entry.command, entry.why);
    }

    // BOOTLOADER/DFU: a lacuna nova também precisa do vetor que prova a recusa,
    // senão vira uma linha de relatório sem teste. Os bytes OTA existem na
    // tabela da família A; o que não existe é um caminho que os envie.
    let refused = bootloader_entry();
    h.record(
        "BOOTLOADER/DFU",
        BOOTLOADER_DFU.evidence,
        matches!(
            &refused,
            Err(Error::Unsupported(why)) if why.contains("PROTOCOL-MAP")
        ),
        OTA_COMMAND_BYTES == [128, 129, 130, 131, 132, 133, 134]
            && PID_BOOTLOADER == 0x7140
            && !Profile::FeatureFf13.capabilities().bootloader
            && !Profile::WebAa55.capabilities().bootloader,
        "sem builder: bootloader_entry devolve Error::Unsupported citando PROTOCOL-MAP §6",
    );

    // ISO: a flag e a busca concordam — não há índice inventado.
    h.record(
        "ISO keymap",
        ISO_KEYMAP.evidence,
        !ISO_LAYOUT_SUPPORTED
            && sonix_codec::key_index_of_name("IntlBackslash").is_none()
            && encode_ansi_keymap(&[(
                "IntlBackslash",
                FeatureKeyAction::modifier(0xE0).expect("modifier"),
            )])
            .is_err(),
        true,
        "ISO_LAYOUT_SUPPORTED = false; key_index_of_name(IntlBackslash) = None; \
         encode_ansi_keymap devolve Error::AnsiOnly",
    );

    // BLE 0xFEFE: o PID existe, mas não é uma página de controle.
    let ble = [sonix_codec::InterfaceDescriptor::new(
        0,
        0x0001,
        Some(8),
        None,
        false,
    )];
    h.record(
        "BLE 0xFEFE",
        BLE_STACK.evidence,
        sonix_codec::PIDS_OBSERVED.contains(&0xFEFE) && sonix_codec::resolve(&ble).is_err(),
        true,
        "0xFEFE está em PIDS_OBSERVED e um descritor só-BLE não resolve para nenhum perfil",
    );

    // Família B não tem consulta de device info: o construtor recusa.
    h.record(
        "family-B device-info query",
        FEATURE_DEVICE_INFO.evidence,
        feature_device_info_query().is_err()
            && !Profile::FeatureFf13.capabilities().device_info
            && Profile::WebAa55.capabilities().device_info,
        true,
        "a consulta da 0xFF13 devolve Err; device_info é true só no perfil web",
    );
}

/// 2.4 GHz: order `05` (lighting) and `09` (macro), byte-exact against the
/// two documented receivers.
///
/// Layout: `parsiya/f108-pro ai-docs/hid-protocol.md:399-419` and
/// `ai-docs/macro-protocol.md:165-188`; 32-byte receiver with the byte-31 sum:
/// `gha-projects/ak820-mac docs/receptor-24g.md:29-40`.
fn wireless(h: &mut Harness) {
    use sonix_codec::lighting::{Direction, LedMode, Rgb};
    use sonix_codec::wireless::{decode_lighting, decode_macro_packet, encode_macro, Receiver};

    let param = LedParam {
        mode: LedMode::Static,
        rgb: Rgb::new(0x11, 0x22, 0x33),
        brightness: 5,
        speed: 3,
        direction: Direction::Left,
        ..LedParam::default()
    };

    // Body = the wireless table's 16 bytes (f108 hid-protocol.md:405-420);
    // bytes 4..8 and 12..14 are reserved zero, trailer AA 55 at 14.
    #[rustfmt::skip]
    let body: [u8; 16] = [
        0x01, 0x11, 0x22, 0x33, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x05, 0x03, 0x00, 0x00, 0x00, 0xAA, 0x55,
    ];
    let mut expected32 = [0u8; 32];
    expected32[..4].copy_from_slice(&[0x00, 0x05, 0x10, 0x00]);
    expected32[4..20].copy_from_slice(&body);
    expected32[31] = expected32[..31].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    let frame32 = sonix_codec::encode_lighting(&param, Receiver::R32).expect("lighting 32");
    let mut expected64 = [0u8; 64];
    expected64[..4].copy_from_slice(&[0x00, 0x05, 0x10, 0x00]);
    expected64[4..20].copy_from_slice(&body);
    let frame64 = sonix_codec::encode_lighting(&param, Receiver::R64).expect("lighting 64");

    h.record(
        "2.4 GHz lighting(0x05)",
        &[
            "parsiya/f108-pro ai-docs/hid-protocol.md:399-419",
            "gha-projects/ak820-mac docs/receptor-24g.md:29-40",
        ],
        frame32 == expected32
            && frame64 == expected64
            && decode_lighting(&frame32).expect("decode 32") == param
            && decode_lighting(&frame64).expect("decode 64") == param,
        frame32[31] == 0x83,
        "00 05 10 00 + 16-byte body + AA 55 em 18; soma em 31 (0x83) só no receptor de 32 B",
    );

    // Macro: 28-byte chunks, 2 chunks; the buffer is passed terminated because
    // the sources disagree on the trailer order (55 AA vs AA 55).
    let data = [0x04u8; 30];
    let frames = encode_macro(Receiver::R64, &data).expect("macro");
    let mut first = [0u8; 64];
    first[..4].copy_from_slice(&[0x00, 0x09, 0x1C, 0x00]);
    first[4..32].copy_from_slice(&data[..28]);
    let mut second = [0u8; 64];
    second[..4].copy_from_slice(&[0x00, 0x09, 0x02, 0x01]);
    second[4..6].copy_from_slice(&data[28..]);
    h.record(
        "2.4 GHz macro(0x09)",
        &[
            "parsiya/f108-pro ai-docs/macro-protocol.md:165-188",
            "gha-projects/ak820-mac docs/receptor-24g.md:29-40",
        ],
        frames.len() == 2
            && frames[0] == first
            && frames[1] == second
            && decode_macro_packet(&frames[0]).expect("chunk 0") == data[..28]
            && decode_macro_packet(&frames[1]).expect("chunk 1") == data[28..],
        // The ambiguous part is refused, not truncated: 28 data + sum at 31
        // cannot both fit the 32-byte receiver.
        encode_macro(Receiver::R32, &data).is_err(),
        "00 09 1C 00 + 28 bytes, depois 00 09 02 01 + 2; receptor de 32 B recusa o bloco de 28",
    );
}

/// FeatureFf13 keymap: the published ANSI order, and the refused ISO path.
///
/// `gha-projects/ak820-mac docs/PROTOCOL.md:78-113` publishes the whole
/// `key_index` table; `parsiya/f108-pro ai-docs/key-map.md:5-16,20-160`
/// publishes the same numbering with `light_index == key_index`. ISO has no
/// table (`docs/MACOS-800A.md:139`), so the typed refusal is the vector.
fn feature_keymap(h: &mut Harness) {
    use sonix_codec::Error;

    let action = FeatureKeyAction::modifier(0xE0).expect("Left Ctrl");
    let table = encode_ansi_keymap(&[("CapsLock", action)]).expect("ANSI keymap");
    let decoded = decode_ansi_keymap(&table).expect("decode ANSI keymap");
    let iso = encode_ansi_keymap(&[("IntlBackslash", action)]);

    h.exact(
        "FeatureFf13 keymap(ANSI)",
        &[
            "gha-projects/ak820-mac docs/PROTOCOL.md:78-113",
            "parsiya/f108-pro ai-docs/key-map.md:5-16,20-160",
            "wsclx/ak820pro-modder docs/MACOS-800A.md:139 (tabela ANSI; ISO sem índice)",
        ],
        &[0x02, 0x01, 0x00, 0x00],
        &table[220..224],
        decoded == vec![(55, action)]
            && table.len() == FEATURE_REMAP_BYTES
            && table[574..] == [0xAA, 0x55]
            && matches!(iso, Err(Error::AnsiOnly(ref name)) if name == "IntlBackslash"),
        "CapsLock (55) → slot 220; trailer em 574; IntlBackslash recusa com Error::AnsiOnly",
    );
}

/// LCD: o stream de animação das duas famílias, byte a byte.
///
/// Cabeçalho de 256 bytes (`docs/MACOS-800A.md:109-110` na família B,
/// `docs/PROTOCOL.md:170-182` na A), atrasos em unidades de 2 ms e 5 ms,
/// pixels RGB565 LE e padding `FF` até 4096 bytes.
fn lcd_animation(h: &mut Harness) {
    use sonix_codec::lcd::{
        image_header_packet, LcdAnimation, LcdFrame, FEATURE_FRAME_BYTES, LCD_HEADER_BYTES,
        LCD_PAGE_BYTES, WEB_TFT_FRAME_BYTES,
    };

    let frame = |len: usize, fill: u8| LcdFrame::new(vec![fill; len], 40);
    let feature = LcdAnimation::new(vec![
        frame(FEATURE_FRAME_BYTES, 0x12),
        frame(FEATURE_FRAME_BYTES, 0x34),
    ])
    .expect("animação feature");
    let stream = feature.encode_feature().expect("stream feature");
    let header_ok = stream[0] == 2 && stream[1] == 20 && stream[2] == 20 && stream[3] == 0xFF;
    let pixels_ok =
        stream[LCD_HEADER_BYTES] == 0x12 && stream[LCD_HEADER_BYTES + FEATURE_FRAME_BYTES] == 0x34;
    h.record(
        "LCD.animation",
        &[
            "wsclx/ak820pro-modder docs/MACOS-800A.md:109-110 (cabeçalho de 256, atraso /2)",
            "wsclx/ak820pro-modder docs/PROTOCOL.md:170-182 (atraso /5, terminador 00)",
        ],
        header_ok && pixels_ok && stream.len().is_multiple_of(LCD_PAGE_BYTES),
        // Família A: atraso em unidades de 5 ms e terminador 0x00.
        LcdAnimation::new(vec![
            frame(WEB_TFT_FRAME_BYTES, 0x56),
            frame(WEB_TFT_FRAME_BYTES, 0x78),
        ])
        .expect("animação web")
        .encode_web()
        .map(|s| s[0] == 2 && s[1] == 8 && s[2] == 0x00 && s[LCD_HEADER_BYTES] == 0x56)
        .unwrap_or(false),
        "256 bytes de cabeçalho, atrasos em unidades de tempo, pixels e padding FF a 4096",
    );

    // Cabeçalho de upload (`04 72 <slot>`, páginas LE em 8..10).
    let packet = image_header_packet(1, 16).expect("cabeçalho");
    let bytes = packet.as_bytes();
    h.record(
        "LCD.image-header(0x04 0x72)",
        &["wsclx/ak820pro-modder docs/MACOS-800A.md:124-127 (slot 1..3)"],
        bytes[..5] == [0x04, 0x72, 0x01, 0x00, 0x00],
        image_header_packet(0, 16).is_err() && image_header_packet(4, 16).is_err(),
        "0x04 0x72 + slot; páginas em 8..10; slot fora de 1..3 recusa",
    );
}

/// The vendor screen service: image/animation chunks, clock, clear, language,
/// brightness, effect, version and the `0x22` system-info panel.
fn screen(h: &mut Harness) {
    use sonix_codec::feature_settings::Clock;
    use sonix_codec::frame::PACKET_LEN;
    use sonix_codec::screen::{
        brightness_packet, clear_screen_packet, clock_packet, decode_clock_packet,
        decode_image_chunk, decode_language_packet, decode_version, effect_packet,
        effect_query_packet, language_packet, ClearAck, PixelFormat, ScreenFrame, ScreenImage,
        ScreenLanguage, ScreenPanel, SystemInfo,
    };

    const PANEL: ScreenPanel = ScreenPanel::HIT_320X172;
    const FRAME_BYTES: usize = 320 * 172 * 2;
    const PAGES: usize = 1966;

    let image = ScreenImage::static_image(PANEL, PixelFormat::Rgb565, 1, vec![0x5A; FRAME_BYTES])
        .expect("imagem");
    let packets = image.encode().expect("chunks");
    let first = &packets[0];
    let last = &packets[PAGES - 1];
    let decoded = decode_image_chunk(first).expect("chunk");
    h.record(
        "SCREEN.image(0x25)",
        &[
            "re/analysis/js/c1ce4de03.js:279-293 (0x25 + frame/frameCount/delay + página LE + len; chunks de 56)",
            "re/vendor/bundle.pretty.js:43494-43495 (RGB565 big-endian), :43515,43525-43528 (páginas de 56), :38522-38530 (checksum no byte 7)",
        ],
        packets.len() == PAGES
            && first[..8] == [0x25, 0x00, 0x01, 0x00, 0x00, 0x00, 56, 0xA1]
            && last[..8] == [0x25, 0x00, 0x01, 0x00, 0xAD, 0x07, 40, 0xFD]
            && last[48..].iter().all(|b| *b == 0),
        decoded.frame_count == 1 && decoded.delay_ms == 0 && decoded.page_index == 0,
        "320x172 RGB565 = 110080 bytes = 1966 páginas de 56; cabeçalho 0x25 frame/frameCount/delay/página/len/checksum",
    );

    let frames = vec![
        ScreenFrame {
            pixels: vec![0x11; FRAME_BYTES],
            delay_ms: 120,
        },
        ScreenFrame {
            pixels: vec![0x22; FRAME_BYTES],
            delay_ms: 40,
        },
    ];
    let animation =
        ScreenImage::animation(PANEL, PixelFormat::Rgb565, 1, frames).expect("animação");
    let animated = animation.encode().expect("chunks da animação");
    let frame_one = decode_image_chunk(&animated[PAGES]).expect("chunk do frame 1");
    h.record(
        "SCREEN.animation(0x25)",
        &[
            "re/vendor/bundle.pretty.js:43443-43447 (writeStaticImage/writeAnimation)",
            "re/vendor/bundle.pretty.js:43524 (atraso do frame no byte 3; estático = 0)",
            "re/vendor/bundle.pretty.js:68129-68134 (atraso padrão 50 ms, faixa 1..255)",
        ],
        animated.len() == PAGES * 2
            && animated[0][..8] == [0x25, 0x00, 0x02, 0x78, 0x00, 0x00, 56, 0x28]
            && animated[PAGES][..8] == [0x25, 0x01, 0x02, 0x28, 0x00, 0x00, 56, 0x77]
            && animated[2 * PAGES - 1][7] == 0xD3,
        frame_one.frame_index == 1 && frame_one.frame_count == 2 && frame_one.delay_ms == 40,
        "dois frames, atraso em ms no byte 3 (120 e 40), índice/contagem de frame no cabeçalho",
    );

    let clock = Clock::new(2026, 12, 2, 9, 8, 7).expect("relógio");
    let clock_bytes = clock_packet(&clock).expect("pacote de relógio");
    h.exact(
        "SCREEN.clock(0x28)",
        &[
            "re/vendor/bundle.pretty.js:43346-43356 (0x28; ano big-endian em 8-9, mês..segundo em 10-14)",
            "re/analysis/js/c1ce4de03.js:294-313 (mesma ordem)",
        ],
        &[0x28, 0, 0, 0, 0, 0, 0, 0xD7, 0x07, 0xEA, 12, 2, 9, 8, 7],
        &clock_bytes,
        decode_clock_packet(&clock_bytes) == Ok(clock),
        "2026-12-02 09:08:07 → ano 07EA, mês 12, dia 2, 09:08:07; sem o prefixo 5A do relógio da família B",
    );

    let clear = clear_screen_packet();
    h.exact(
        "SCREEN.clear(0xAC)",
        &[
            "re/vendor/bundle.pretty.js:43386-43389 (0xAC dispara o erase)",
            "re/vendor/bundle.pretty.js:43398 (resposta AC AA AA 55 55)",
        ],
        &[0xAC, 0, 0, 0, 0, 0, 0, 0x53],
        &clear,
        ClearAck::parse(&[0xAC, 0xAA, 0xAA, 0x55, 0x55]).is_ok()
            && ClearAck::parse(&[0xAC, 0xAA, 0xAA, 0x55, 0x54]).is_err(),
        "0xAC + checksum; ack positivo AC AA AA 55 55, qualquer outro byte recusado",
    );

    let language = language_packet(ScreenLanguage::English);
    h.exact(
        "SCREEN.language(0x27)",
        &[
            "re/vendor/bundle.pretty.js:43277 (CHINESE=0, ENGLISH=1, JAPANESE=2)",
            "re/vendor/bundle.pretty.js:43291 (0x27 + código)",
        ],
        &[0x27, 0x01, 0, 0, 0, 0, 0, 0xD7],
        &language,
        decode_language_packet(&language) == Ok(ScreenLanguage::English)
            && ScreenLanguage::from_code(3).is_err(),
        "0x27 + código (0 zh, 1 en, 2 ja); código 3 recusado",
    );

    let brightness = brightness_packet(80).expect("brilho");
    h.exact(
        "SCREEN.brightness(0x2E)",
        &[
            "re/vendor/bundle.pretty.js:43328 ([46, nível, 0…])",
            "re/vendor/bundle.pretty.js:70159-70163 (0..100, passo 1)",
        ],
        &[0x2E, 80, 0, 0, 0, 0, 0, 0x81],
        &brightness,
        brightness_packet(101).is_err(),
        "0x2E + nível; 101 recusado antes de virar byte",
    );

    let effect = effect_packet(3);
    h.exact(
        "SCREEN.effect(0x2B)",
        &[
            "re/vendor/bundle.pretty.js:43701-43704 (0x2B + efeito)",
            "re/vendor/bundle.pretty.js:43734-43737 (leitura 0xAB)",
        ],
        &[0x2B, 3, 0, 0, 0, 0, 0, 0xD1],
        &effect,
        effect_query_packet()[0] == 0xAB && effect_query_packet()[7] == 0x54,
        "0x2B + efeito cru (o artefato não publica tabela); leitura 0xAB",
    );

    let mut version_reply = [0u8; PACKET_LEN];
    version_reply[0] = 0xAD;
    version_reply[1] = 5;
    version_reply[3] = 9;
    version_reply[5] = 1;
    version_reply[8..12].copy_from_slice(&3918u32.to_le_bytes());
    version_reply[12] = 2;
    version_reply[13..16].copy_from_slice(b"HIT");
    let version = decode_version(&version_reply).expect("versão");
    h.record(
        "SCREEN.version(0xAD)",
        &[
            "re/vendor/bundle.pretty.js:41600-41627 (versões LE16, flash externo, product number LE32, modelo ASCII)",
            "re/vendor/bundle.pretty.js:43663-43665 (produto 3918 no HIT)",
            "re/analysis/js/c1ce4de03.js:153-160 (versões LE16)",
        ],
        version.screen == 5
            && version.flash == 9
            && version.external_flash
            && version.product_number == 3918
            && version.mode == 2
            && version.model == "HIT",
        version.model == "HIT",
        "0xAD: tela 5, flash 9, flash externo, produto 3918, modo 2, modelo HIT",
    );

    let info = SystemInfo {
        disk_available_gb: 100,
        disk_total_gb: 500,
        mem_used_gb: 8,
        mem_total_gb: 32,
        cpu_usage_percent: 37,
        cpu_temperature_c: 65,
        net_up_gb: 12,
        net_down_gb: 34,
    };
    let info_bytes = info.encode();
    h.exact(
        "SCREEN.system-info(0x22)",
        &["re/analysis/js/c1ce4de03.js:315-326 (0x22; GiB LE16 em 8-15 e 18-21, % e °C em 16-17)"],
        &[
            0x22, 0, 0, 0, 0, 0, 0, 0xDD, 0x64, 0x00, 0xF4, 0x01, 0x08, 0x00, 0x20, 0x00, 0x25,
            0x41, 0x0C, 0x00, 0x22, 0x00,
        ],
        &info_bytes,
        SystemInfo::decode(&info_bytes) == Ok(info),
        "disco 100/500 GiB, memória 8/32 GiB, CPU 37 %, 65 °C, rede 12/34 GiB",
    );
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
        0x07, 0x00, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x55,
        0xAA,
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
        0xAA, 0x23, 0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00,
        0x00, 0x00, 0x05,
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
        expected[off..off + 4].copy_from_slice(&[kc.light_index, kc.rgb.r, kc.rgb.g, kc.rgb.b]);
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
        &[
            0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00,
            0x55, 0xAA,
        ],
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
        decoded.len() == 100
            && decoded[0] == macros[0]
            && decoded[1] == macros[1]
            && macro_init_packet()[..9] == [0x04, 0x19, 0, 0, 0, 0, 0, 0, 0],
        "buffer de macro: contagem 90 01, slots vazios FF, init 04 19",
    );

    let data = sleep_data_packet(5).expect("sleep");
    h.exact(
        "SLEEP(0x17)",
        &["wsclx/ak820pro-modder docs/MACOS-800A.md:64-67"],
        &[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02],
        &data[..9],
        data[62..] == [0xAA, 0x55]
            && sleep_preamble()[..10] == [0x04, 0x17, 0x01, 0, 0, 0, 0, 0, 1, 0],
        "passo 2 = 5 minutos, AA 55 em 62; preâmbulo 04 17 01",
    );

    let clock = Clock::new(2026, 11, 30, 14, 5, 9).expect("clock");
    let packet = clock_data_packet(&clock).expect("clock packet");
    let (back, weekday) = decode_clock_data_packet(&packet).expect("decode clock");
    h.exact(
        "CLOCK(0x28)",
        HID_DOC,
        &[
            0x00, 0x01, 0x5A, 0x1A, 0x0B, 0x1E, 0x0E, 0x05, 0x09, 0x00, 0x01,
        ],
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The sonix catalogue on its own: another family's in-progress vector must
    /// not hide a sonix failure, so this asserts the block independently.
    ///
    /// Besides the totals, it checks the report is internally consistent: every
    /// closed gap has exactly one vector proving the refusal, no closed gap is
    /// also listed as implemented, and every implemented command has exactly one
    /// vector. A gap cannot hide as coverage, nor the other way around.
    #[test]
    fn sonix_family_has_no_failures_and_no_uncovered_command() {
        let report = run();
        assert!(report.failures().is_empty(), "{:?}", report.failures());
        assert!(report.uncovered().is_empty(), "{:?}", report.uncovered());
        assert_eq!(
            report.vectors.len(),
            35,
            "34 vetores + a recusa do bootloader"
        );
        assert_eq!(report.implemented.len(), 29);
        assert!(
            report.gaps.is_empty(),
            "lacuna aberta nova: {:?}",
            report.gaps
        );
        assert_eq!(
            report.declared_gaps(),
            4,
            "quatro lacunas encerradas, nenhuma aberta"
        );
        assert_eq!(report.closed.len(), 4);

        for gap in &report.closed {
            assert!(
                !report.implemented.contains(&gap.command),
                "lacuna listada como implementada: {}",
                gap.command
            );
            assert_eq!(
                report
                    .vectors
                    .iter()
                    .filter(|v| v.command == gap.command)
                    .count(),
                1,
                "lacuna sem vetor único de recusa: {}",
                gap.command
            );
        }
        for command in &report.implemented {
            assert_eq!(
                report
                    .vectors
                    .iter()
                    .filter(|v| v.command == *command)
                    .count(),
                1,
                "comando coberto com vetor ausente ou duplicado: {command}"
            );
            assert!(
                !report.closed.iter().any(|gap| gap.command == *command),
                "comando coberto também listado como lacuna: {command}"
            );
        }
    }
}
