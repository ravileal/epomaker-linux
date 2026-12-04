//! As 18 linhas Pan1080 do mapa, num só lugar, com o que cada uma tem.
//!
//! Dezesseis têm builder de envio ([`Kind::Send`]); duas são recusadas por
//! política e não têm caminho de envio nenhum ([`Kind::Refused`]) — os bytes
//! existem no vendor, o crate se recusa a montá-los.

use crate::commands;
use crate::frame::Frame;

/// Direção do comando.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Direction {
    /// O app escreve no aparelho.
    Set,
    /// O app lê do aparelho.
    Get,
}

/// O que o crate faz com a linha.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Tem builder puro; o nome da função está em [`Command::builder`].
    Send,
    /// Recusado por política (reset); nenhum builder existe.
    Refused,
}

/// Uma linha do mapa Pan1080.
#[derive(Copy, Clone, Debug)]
pub struct Command {
    /// Opcode no byte 0.
    pub opcode: u8,
    /// Nome da constante no vendor (`FEA_CMD_*`).
    pub name: &'static str,
    /// Direção.
    pub direction: Direction,
    /// Envio ou recusa.
    pub kind: Kind,
    /// Função que monta o frame, quando há.
    pub builder: Option<&'static str>,
    /// Prova: arquivo, linha 1 (chunk minificado) e byte offset.
    pub source: &'static str,
}

/// As 18 linhas, na ordem do mapa.
pub const COMMANDS: &[Command] = &[
    Command {
        opcode: 0x02,
        name: "FEA_CMD_SET_RESERT",
        direction: Direction::Set,
        kind: Kind::Refused,
        builder: None,
        source: "fde61d29.js:1@11838 (reset, reinicia a MCU)",
    },
    Command {
        opcode: 0x04,
        name: "FEA_CMD_SET_REPORT",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_report_rate"),
        source: "fde61d29.js:1@7563",
    },
    Command {
        opcode: 0x05,
        name: "FEA_CMD_SET_PROFILE",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_profile"),
        source: "fde61d29.js:1@7844",
    },
    Command {
        opcode: 0x09,
        name: "FEA_CMD_SET_KEYMATRIX",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_keymap_page"),
        source: "fde61d29.js:1@8910",
    },
    Command {
        opcode: 0x16,
        name: "FEA_CMD_SET_MACRO_SIMPLE",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_macro_page"),
        source: "fde61d29.js:1@9461",
    },
    Command {
        opcode: 0x50,
        name: "FEA_CMD_MOUSE_SET_KEYMATRIX",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_key_simple"),
        source: "fde61d29.js:1@8368",
    },
    Command {
        opcode: 0x53,
        name: "FEA_CMD_MOUSE_SET_OPTIONPARAM0",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_mouse_option0"),
        source: "fde61d29.js:1@5045 (bf925499.js:1@279 dobra o debounce)",
    },
    Command {
        opcode: 0x54,
        name: "FEA_CMD_MOUSE_SET_OPTIONPARAM1",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_dpi_table"),
        source: "fde61d29.js:1@7159",
    },
    Command {
        opcode: 0x55,
        name: "FEA_CMD_SET_DOWNCOUNT",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_downcount"),
        source: "fde61d29.js:1@11988 (semântica não determinada)",
    },
    Command {
        opcode: 0x60,
        name: "FEA_CMD_SET_CONTROLRECOIL",
        direction: Direction::Set,
        kind: Kind::Send,
        builder: Some("set_recoil_page"),
        source: "fde61d29.js:1@10420",
    },
    Command {
        opcode: 0x80,
        name: "FEA_CMD_GET_REV",
        direction: Direction::Get,
        kind: Kind::Send,
        builder: Some("get_version"),
        source: "fde61d29.js:1@11446",
    },
    Command {
        opcode: 0xAD,
        name: "FEA_CMD_GETOLED_VERSION",
        direction: Direction::Get,
        kind: Kind::Send,
        builder: Some("get_oled_version"),
        source: "700c063d.js:1@184 (173; base declara vazio)",
    },
    Command {
        opcode: 0xD0,
        name: "FEA_CMD_MOUSE_GET_KEYMATRIX",
        direction: Direction::Get,
        kind: Kind::Send,
        builder: Some("get_keymap"),
        source: "fde61d29.js:1@9175",
    },
    Command {
        opcode: 0xD3,
        name: "FEA_CMD_MOUSE_GET_OPTIONPARAM0",
        direction: Direction::Get,
        kind: Kind::Send,
        builder: Some("get_mouse_option0"),
        source: "fde61d29.js:1@6006",
    },
    Command {
        opcode: 0xD4,
        name: "FEA_CMD_MOUSE_GET_OPTIONPARAM1",
        direction: Direction::Get,
        kind: Kind::Send,
        builder: Some("get_mouse_option1"),
        source: "fde61d29.js:1@6821",
    },
    Command {
        opcode: 0xD6,
        name: "FEA_CMD_SET_WANGBA_RESET",
        direction: Direction::Get,
        kind: Kind::Refused,
        builder: None,
        source: "210f50c8.js:1@169 (reset de fábrica)",
    },
    Command {
        opcode: 0xE0,
        name: "FEA_CMD_GET_CONTROLRECOIL",
        direction: Direction::Get,
        kind: Kind::Send,
        builder: Some("get_recoil"),
        source: "fde61d29.js:1@11186",
    },
    Command {
        opcode: 0xF7,
        name: "GET_DEVICE_IS_BOOT",
        direction: Direction::Get,
        kind: Kind::Send,
        builder: Some("get_device_is_boot"),
        source: "fde61d29.js:1@12152",
    },
];

/// Opcodes recusados por política (nunca ganham builder).
pub const REFUSED_OPCODES: &[u8] = &[0x02, 0xD6];

/// `true` quando o opcode está na blocklist.
pub fn is_refused(opcode: u8) -> bool {
    REFUSED_OPCODES.contains(&opcode)
}

/// Um passo do plano de leitura do CLI, com o frame já montado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadStep {
    /// Opcode.
    pub opcode: u8,
    /// Nome do comando no vendor.
    pub command: &'static str,
    /// Frame do pedido.
    pub frame: Frame,
}

/// Plano de leitura da família: os sete GETs, sem enviar nada.
///
/// A ordem é a de sondagem do CLI: identidade/boot primeiro, depois as
/// configurações. Perfil 0, página 0 e índice 0 são os valores neutros; quem
/// lê outro perfil monta o frame com o builder correspondente.
pub fn read_plan() -> Vec<ReadStep> {
    let build = |opcode: u8,
                 command: &'static str,
                 frame: Result<Frame, crate::error::Error>|
     -> ReadStep {
        ReadStep {
            opcode,
            command,
            frame: frame.expect("frame de leitura com parâmetros neutros é válido"),
        }
    };
    vec![
        build(0xF7, "GET_DEVICE_IS_BOOT", commands::get_device_is_boot()),
        build(0x80, "FEA_CMD_GET_REV", commands::get_version()),
        build(
            0xAD,
            "FEA_CMD_GETOLED_VERSION",
            commands::get_oled_version(),
        ),
        build(
            0xD3,
            "FEA_CMD_MOUSE_GET_OPTIONPARAM0",
            commands::get_mouse_option0(),
        ),
        build(0xD0, "FEA_CMD_MOUSE_GET_KEYMATRIX", commands::get_keymap(0)),
        build(
            0xD4,
            "FEA_CMD_MOUSE_GET_OPTIONPARAM1",
            commands::get_mouse_option1(0),
        ),
        build(
            0xE0,
            "FEA_CMD_GET_CONTROLRECOIL",
            commands::get_recoil(0, 0),
        ),
    ]
}
