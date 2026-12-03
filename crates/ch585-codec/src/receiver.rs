//! O receptor/dongle CH585: leitura de quadro da tela, menu, versão USB e RF.
//!
//! Fonte: `re/vendor/app_v4/resources/app/dist/js/cfb90a2fd.js` (classe base
//! `CommonDongle`, espelho indentado em `re/analysis/js/cfb90a2fd.js`) e
//! `80abe9f8.js` (`CommonDgCh585`, que sobrescreve `getUSBVersion`).
//!
//! | opcode | direção | frame | evidência |
//! |---|---|---|---|
//! | `0xA5` | GET | `[0xA5, frame, total, delay, len…, rect…]` | `cfb90a2fd.js:63-67` |
//! | `0xA9` | GET | mesmo header, pixels RGB888 | `cfb90a2fd.js:63-67` |
//! | `0x2F` | SET | `[0x2F, menu 1|0, time]` | `cfb90a2fd.js:123-127` |
//! | `0xF0` | GET | `[0xF0]` → versão USB no byte 1/2 | `80abe9f8.js` (`getUSBVersion`) |
//! | `0xFB` | GET | `[0xFB]` → byte 3 em decimal | `cfb90a2fd.js:33-38` |
//!
//! ## O que este módulo **não** tem
//!
//! O bloco de boot/flash da tela é recusado por política, sem nenhum caminho
//! de envio. Os opcodes `0x30`/`0x31`/`0x32` (entrar no bootloader, iniciar e
//! gravar flash) e `0xB0`/`0xB1`/`0xB2` (confirmar boot, conferir checksum,
//! preparar flash) existem em `c020f657e.js:10-56`, mas uma imagem errada deixa
//! o receptor sem resposta e sem recuperação verificada. A lista está em
//! [`REFUSED`]; nenhuma função monta esses bytes.
//!
//! Status de tudo que existe aqui: `IMPLEMENTADO NÃO TESTADO`.

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};

/// `GETTFTLCDDATA` (`0xA5`) — quadro RGB565.
pub const GET_TFT_LCD_DATA: u8 = 0xA5;
/// `GET_SCREEN_24BITDATA` (`0xA9`) — quadro RGB888.
pub const GET_SCREEN_24BIT_DATA: u8 = 0xA9;

/// Retângulo do quadro, em pixels. Os quatro campos são u16 no fio.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    /// Coluna esquerda.
    pub left: u16,
    /// Linha superior.
    pub top: u16,
    /// Coluna direita.
    pub right: u16,
    /// Linha inferior.
    pub bottom: u16,
}

/// Pedido de leitura de quadro (`0xA5`/`0xA9`).
///
/// Os nomes seguem `getTFTLCDDataRGBImg(e, t, i)` (`cfb90a2fd.js:63`):
/// `t.currentFrame`, `t.frameNum`, `t.frameDelay`, `t.data.length`,
/// `t.left/top/right/bottom` e o último argumento em `n[18]`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ImageRequest {
    /// Quadro atual (`n[1]`).
    pub current_frame: u8,
    /// Total de quadros (`n[2]`).
    pub frame_num: u8,
    /// Atraso entre quadros em ms (`n[3]`).
    pub frame_delay: u8,
    /// Tamanho do bloco de pixels em bytes (u32 no fio).
    pub data_len: u32,
    /// Retângulo do quadro.
    pub rect: Rect,
    /// Último argumento do vendor (`n[18] = i ?? 0`).
    pub extra: u8,
}

fn image_request(op: u8, req: &ImageRequest) -> Result<Frame, Error> {
    let len = req.data_len;
    let header = [
        req.current_frame,
        req.frame_num,
        req.frame_delay,
        (len & 0xFF) as u8,
        ((len >> 8) & 0xFF) as u8,
        0,
    ];
    let mut body = [0u8; 11];
    body[0] = (req.rect.left & 0xFF) as u8;
    body[1] = (req.rect.top & 0xFF) as u8;
    body[2] = (req.rect.right & 0xFF) as u8;
    body[3] = (req.rect.bottom & 0xFF) as u8;
    body[4] = (req.rect.left >> 8) as u8;
    body[5] = (req.rect.top >> 8) as u8;
    body[6] = (req.rect.right >> 8) as u8;
    body[7] = (req.rect.bottom >> 8) as u8;
    body[8] = ((len >> 16) & 0xFF) as u8;
    body[9] = ((len >> 24) & 0xFF) as u8;
    body[10] = req.extra;
    Frame::with_raw_opcode(op, &header, &body)
}

/// `GETTFTLCDDATA` (`0xA5`): pede um quadro RGB565.
///
/// O vendor repete o pedido até 10 vezes, 100 ms entre elas, e considera pronto
/// quando `c[1] === 1` (`cfb90a2fd.js:68-75`). O builder só monta o pedido; o
/// retry é política de quem tem o transporte.
pub fn get_tft_lcd_data(req: &ImageRequest) -> Result<Frame, Error> {
    image_request(GET_TFT_LCD_DATA, req)
}

/// `GET_SCREEN_24BITDATA` (`0xA9`): pede um quadro RGB888.
pub fn get_screen_24bit_data(req: &ImageRequest) -> Result<Frame, Error> {
    image_request(GET_SCREEN_24BIT_DATA, req)
}

/// `SET_MENU` (`0x2F`): `[0x2F, menu ? 1 : 0, time]` — `cfb90a2fd.js:123-127`.
///
/// O vendor chama `sendMsg(t, Bit7, 0)` (sem espera). `time` é o byte 2, sem
/// unidade documentada.
pub fn set_screen_menu(menu: bool, time: u8) -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x2F, &[u8::from(menu), time], &[])
}

/// `GET_REV` (`0xF0`): `[0xF0]` — versão USB do receptor.
pub fn get_usb_version() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xF0, &[], &[])
}

/// `GET_RF_VERSION` (`0xFB`): `[0xFB]` — versão de RF do receptor.
pub fn get_rf_version() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xFB, &[], &[])
}

fn check(opcode: u8, report: &Report) -> Result<(), Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode_raw(opcode)
}

/// Versão USB da resposta de `0xF0`.
///
/// `80abe9f8.js` (`CommonDgCh585`) lê `i[1] << 8 | i[0]`, isto é u16
/// little-endian. A classe base `cfb90a2fd.js:22-32` tem uma leitura
/// diferente (byte 2 zero → `parseInt` do byte 1, senão `bytes[2] << 8`); o
/// caminho CH585 é o primeiro. `None` reproduz o `t === 0 ? void 0 : t`.
pub fn parse_usb_version(report: &Report) -> Result<Option<u16>, Error> {
    check(0xF0, report)?;
    let version = u16::from_le_bytes([report[1], report[2]]);
    Ok((version != 0).then_some(version))
}

/// Versão de RF da resposta de `0xFB`.
///
/// `cfb90a2fd.js:33-38`: `parseInt(e[3].toString(10))`, zero vira `undefined`.
pub fn parse_rf_version(report: &Report) -> Result<Option<u8>, Error> {
    check(0xFB, report)?;
    Ok((report[3] != 0).then_some(report[3]))
}

/// Um opcode de boot/flash da tela que esta crate recusa implementar.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// Opcode no byte 0.
    pub opcode: u8,
    /// Nome do vendor.
    pub command: &'static str,
    /// Por que não há caminho de envio.
    pub reason: &'static str,
}

/// Boot/flash da tela do receptor: **nenhum** builder, por política.
///
/// A decisão está em `docs/PROTOCOL-MAP.md` §6: entrar no bootloader ou gravar
/// a flash da tela pode deixar o receptor sem recuperação. Os bytes existem no
/// bundle (`c020f657e.js`), mas não aqui.
pub const REFUSED: &[Refusal] = &[
    Refusal {
        opcode: 0x30,
        command: "SET_OLEDBOOTLOADER",
        reason: "entra no bootloader da tela (c020f657e.js:10) — risco de brick",
    },
    Refusal {
        opcode: 0x31,
        command: "SET_OLEDBOOTSTART",
        reason: "inicia a gravação do firmware da tela (c020f657e.js:12) — risco de brick",
    },
    Refusal {
        opcode: 0x32,
        command: "SETTFTFLASHDATA",
        reason: "grava a flash da tela (c020f657e.js:55) — risco de brick",
    },
    Refusal {
        opcode: 0xB0,
        command: "GET_OLEDBOOTLOADER",
        reason: "confirma entrada no bootloader da tela (c020f657e.js:11)",
    },
    Refusal {
        opcode: 0xB1,
        command: "GET_OLEDBOOTCHECKSUM",
        reason: "confere o checksum do firmware gravado (c020f657e.js:13)",
    },
    Refusal {
        opcode: 0xB2,
        command: "GETTFTFLASHDATA",
        reason: "prepara a gravação da flash da tela (c020f657e.js:56)",
    },
];

/// `true` se `opcode` está na lista recusada de boot/flash.
pub fn is_refused(opcode: u8) -> bool {
    REFUSED.iter().any(|entry| entry.opcode == opcode)
}
