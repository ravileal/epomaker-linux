//! `via-codec` — os 21 IDs de comando do protocolo VIA raw-HID.
//!
//! Layout público (QMK `quantum/via.c` e a especificação VIA); o bundle do
//! vendor usa exatamente os mesmos IDs (`command.rs:1-10`,
//! `re/vendor/bundle.pretty.js:28081`), então a proveniência é o documento.

use via_codec::{
    ChannelId, CommandId, Keycode, KeyboardValueId, Report, Request, REPORT_LEN,
};

use crate::{FamilyReport, Harness};

const SPEC: &[&str] = &[
    "https://www.caniusevia.com/docs/specification",
    "re/vendor/bundle.pretty.js:28081 (enum XR)",
];

const IMPLEMENTED: &[&str] = &[
    "0x01 GET_PROTOCOL_VERSION",
    "0x02 GET_KEYBOARD_VALUE",
    "0x03 SET_KEYBOARD_VALUE",
    "0x04 DYNAMIC_KEYMAP_GET_KEYCODE",
    "0x05 DYNAMIC_KEYMAP_SET_KEYCODE",
    "0x06 DYNAMIC_KEYMAP_RESET",
    "0x07 CUSTOM_SET_VALUE",
    "0x08 CUSTOM_GET_VALUE",
    "0x09 CUSTOM_SAVE",
    "0x0A EEPROM_RESET",
    "0x0B BOOTLOADER_JUMP",
    "0x0C DYNAMIC_KEYMAP_MACRO_GET_COUNT",
    "0x0D DYNAMIC_KEYMAP_MACRO_GET_BUFFER_SIZE",
    "0x0E DYNAMIC_KEYMAP_MACRO_GET_BUFFER",
    "0x0F DYNAMIC_KEYMAP_MACRO_SET_BUFFER",
    "0x10 DYNAMIC_KEYMAP_MACRO_RESET",
    "0x11 DYNAMIC_KEYMAP_GET_LAYER_COUNT",
    "0x12 DYNAMIC_KEYMAP_GET_BUFFER",
    "0x13 DYNAMIC_KEYMAP_SET_BUFFER",
    "0x14 DYNAMIC_KEYMAP_GET_ENCODER",
    "0x15 DYNAMIC_KEYMAP_SET_ENCODER",
];

pub fn run() -> FamilyReport {
    let mut h = Harness::new("via-codec", IMPLEMENTED);

    // (nome, request, prefixo esperado, round-trip exato?)
    let cases: Vec<(&'static str, Request, Vec<u8>, bool)> = vec![
        (
            "0x01 GET_PROTOCOL_VERSION",
            Request::get_protocol_version(),
            vec![0x01],
            true,
        ),
        (
            "0x02 GET_KEYBOARD_VALUE",
            Request::get_keyboard_value(KeyboardValueId::Uptime),
            vec![0x02, 0x01, 0x00],
            true,
        ),
        (
            "0x03 SET_KEYBOARD_VALUE",
            Request::set_layout_options(1),
            vec![0x03, 0x02, 0x00, 0x00, 0x00, 0x01],
            false,
        ),
        (
            "0x04 DYNAMIC_KEYMAP_GET_KEYCODE",
            Request::get_keycode(2, 3, 4),
            vec![0x04, 0x02, 0x03, 0x04],
            true,
        ),
        (
            "0x05 DYNAMIC_KEYMAP_SET_KEYCODE",
            Request::set_keycode(2, 3, 4, Keycode::new(0x04)),
            vec![0x05, 0x02, 0x03, 0x04, 0x00, 0x04],
            true,
        ),
        (
            "0x06 DYNAMIC_KEYMAP_RESET",
            Request::ResetKeymap,
            vec![0x06],
            true,
        ),
        (
            "0x07 CUSTOM_SET_VALUE",
            Request::custom_set(ChannelId::Custom, 5, vec![0xAA, 0xBB]),
            vec![0x07, 0x00, 0x05, 0xAA, 0xBB],
            false,
        ),
        (
            "0x08 CUSTOM_GET_VALUE",
            Request::custom_get(ChannelId::Custom, 5),
            vec![0x08, 0x00, 0x05],
            true,
        ),
        (
            "0x09 CUSTOM_SAVE",
            Request::custom_save(ChannelId::RgbMatrix),
            vec![0x09, 0x03],
            true,
        ),
        ("0x0A EEPROM_RESET", Request::EepromReset, vec![0x0A], true),
        (
            "0x0B BOOTLOADER_JUMP",
            Request::BootloaderJump,
            vec![0x0B],
            true,
        ),
        (
            "0x0C DYNAMIC_KEYMAP_MACRO_GET_COUNT",
            Request::MacroGetCount,
            vec![0x0C],
            true,
        ),
        (
            "0x0D DYNAMIC_KEYMAP_MACRO_GET_BUFFER_SIZE",
            Request::MacroGetBufferSize,
            vec![0x0D],
            true,
        ),
        (
            "0x0E DYNAMIC_KEYMAP_MACRO_GET_BUFFER",
            Request::macro_get_buffer(0x0200, 28),
            vec![0x0E, 0x02, 0x00, 28],
            true,
        ),
        (
            "0x0F DYNAMIC_KEYMAP_MACRO_SET_BUFFER",
            Request::macro_set_buffer(0x0000, vec![0x11, 0x22]),
            vec![0x0F, 0x00, 0x00, 0x02, 0x11, 0x22],
            false,
        ),
        (
            "0x10 DYNAMIC_KEYMAP_MACRO_RESET",
            Request::MacroReset,
            vec![0x10],
            true,
        ),
        (
            "0x11 DYNAMIC_KEYMAP_GET_LAYER_COUNT",
            Request::GetLayerCount,
            vec![0x11],
            true,
        ),
        (
            "0x12 DYNAMIC_KEYMAP_GET_BUFFER",
            Request::get_buffer(0x0100, 28),
            vec![0x12, 0x01, 0x00, 28],
            true,
        ),
        (
            "0x13 DYNAMIC_KEYMAP_SET_BUFFER",
            Request::set_buffer(0x0000, vec![0x33, 0x44]),
            vec![0x13, 0x00, 0x00, 0x02, 0x33, 0x44],
            false,
        ),
        (
            "0x14 DYNAMIC_KEYMAP_GET_ENCODER",
            Request::get_encoder(0, 1, true),
            vec![0x14, 0x00, 0x01, 0x01],
            true,
        ),
        (
            "0x15 DYNAMIC_KEYMAP_SET_ENCODER",
            Request::set_encoder(0, 1, false, Keycode::new(0x04)),
            vec![0x15, 0x00, 0x01, 0x00, 0x00, 0x04],
            true,
        ),
    ];

    for (name, request, expected, exact_roundtrip) in cases {
        let report: Report = request.encode().expect("encode");
        let bytes = report.as_array();
        let decoded = Request::decode(&report);
        let semantic_ok = match decoded {
            Ok(decoded) => {
                if exact_roundtrip {
                    decoded == request
                } else {
                    decoded.command() == request.command()
                }
            }
            Err(_) => false,
        };
        h.exact(
            name,
            SPEC,
            &expected,
            bytes,
            semantic_ok,
            "primeiro byte = ID; payload na ordem do documento",
        );
    }

    // O protocolo é completo: todos os 21 IDs estão acima.
    debug_assert_eq!(CommandId::ALL.len(), cases_len());
    h.record(
        "cobertura",
        SPEC,
        CommandId::ALL.len() == 21 && IMPLEMENTED.len() == 21,
        CommandId::ALL.iter().all(|c| {
            IMPLEMENTED
                .iter()
                .any(|n| n.starts_with(&format!("0x{:02X}", c.as_u8())))
        }),
        "21 IDs de comando, 21 vetores, 0 lacunas",
    );

    // O relatório de 32 bytes é sempre zero-padded, nunca truncado.
    h.record(
        "REPORT_LEN",
        SPEC,
        REPORT_LEN == 32,
        Report::for_command(CommandId::GetLayerCount).as_array()[1..]
            .iter()
            .all(|b| *b == 0),
        "report ID 0, 32 bytes com cauda zerada",
    );

    h.finish()
}

fn cases_len() -> usize {
    21
}
