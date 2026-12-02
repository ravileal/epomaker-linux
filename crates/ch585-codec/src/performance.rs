//! Desempenho do mouse: debounce, atraso de liberação da roda, resposta do
//! botão e Always Fire (downcount).
//!
//! Todos os quatro são **um byte no cabeçalho** e usam o mesmo construtor
//! `sendByte` do vendor, isto é `[opcode, valor]` com o checksum em `[7]`
//! (`re/vendor/bundle.pretty.js:75781-75801`). O leitor `queryByte` devolve o
//! byte 1 da resposta (`:75803-75820`).
//!
//! | comando | SET | GET | campo | faixa no vendor |
//! |---|---|---|---|---|
//! | debounce | 4 (`0x04`) | 132 (`0x84`) | ms | 1..=255 (`Math.max(1, Math.min(255, …))`, `:75696-75698`) |
//! | atraso da roda | 5 (`0x05`) | 133 (`0x85`) | ms | 1..=255 (`:75705-75707`) |
//! | Always Fire | 11 (`0x0B`) | 139 (`0x8B`) | segundos | 1..=255 (`:75768-75770`) |
//! | resposta do botão | 12 (`0x0C`) | 140 (`0x8C`) | 0/1 | 1 = Extreme, 0 = Stable (`:75777-75779`) |
//!
//! O vendor **satura** em vez de recusar; aqui o valor entra como byte e o
//! clamp é reproduzido no encoder, com a conta citada, para que o frame seja o
//! mesmo que o app envia.

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};
use crate::opcodes::Opcode;

/// Resposta do botão (`keyResponseStable` / `keyResponseExtreme`,
/// `re/vendor/bundle.pretty.js:4928-4929`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyResponse {
    /// 0 — estável.
    Stable,
    /// 1 — extremo: `t = e === 1 ? 1 : 0` (`:75777`).
    Extreme,
}

impl KeyResponse {
    /// Byte do frame.
    pub fn byte(self) -> u8 {
        match self {
            KeyResponse::Stable => 0,
            KeyResponse::Extreme => 1,
        }
    }

    /// Byte → modo; qualquer coisa diferente de 1 é `Stable`, como no vendor.
    pub fn from_byte(byte: u8) -> KeyResponse {
        if byte == 1 {
            KeyResponse::Extreme
        } else {
            KeyResponse::Stable
        }
    }
}

fn byte_command(op: Opcode, value: u8) -> Result<Frame, Error> {
    Frame::command(op, &[value])
}

/// `SET_DEBOUNCE`: `[0x04, ms]`.
///
/// O vendor aplica `Math.max(1, Math.min(255, Math.round(e)))`
/// (`:75696-75698`); `ms == 0` sai como 1.
pub fn set_debounce(ms: u8) -> Result<Frame, Error> {
    byte_command(Opcode::SetDebounce, ms.max(1))
}

/// `SET_WHEEL_RELEASE_TIME`: `[0x05, ms]`, com o mesmo clamp 1..=255
/// (`:75705-75707`).
pub fn set_wheel_release(ms: u8) -> Result<Frame, Error> {
    byte_command(Opcode::SetWheelReleaseTime, ms.max(1))
}

/// `SET_DOWNCOUNT`: `[0x0B, segundos]` — o Always Fire do EM5 PRO.
///
/// O vendor limita a 1..=255 (`:75768-75770`) e a UI lê o mesmo byte como
/// `seconds` (`getDownCount`, `:75763`).
pub fn set_always_fire_seconds(seconds: u8) -> Result<Frame, Error> {
    byte_command(Opcode::SetDowncount, seconds.max(1))
}

/// `SET_KEY_RESPONSE`: `[0x0C, 1|0]`.
pub fn set_key_response(mode: KeyResponse) -> Result<Frame, Error> {
    byte_command(Opcode::SetKeyResponse, mode.byte())
}

/// Pedido de leitura de um desses quatro bytes.
///
/// `[opcode]` sem argumento, como `Y.buildPacket([t])` no `queryByte`
/// (`:75803-75805`).
pub fn query_byte(op: Opcode) -> Result<Frame, Error> {
    match op {
        Opcode::GetDebounce
        | Opcode::GetWheelReleaseTime
        | Opcode::GetDowncount
        | Opcode::GetKeyResponse => Frame::command(op, &[]),
        other => Err(Error::Unsupported(match other {
            Opcode::GetLiftCutoff => "GET_LIFT_CUTOFF não é byte de desempenho: use sensor::query",
            _ => "comando não é uma leitura de byte de desempenho",
        })),
    }
}

/// Lê o byte 1 da resposta, exigindo o eco do opcode.
pub fn parse_byte(op: Opcode, report: &Report) -> Result<u8, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode(op)?;
    Ok(report[1])
}

/// Debounce em ms a partir da resposta de `GET_DEBOUNCE`.
pub fn parse_debounce(report: &Report) -> Result<u8, Error> {
    parse_byte(Opcode::GetDebounce, report)
}

/// Atraso de liberação da roda a partir da resposta de
/// `GET_WHEEL_RELEASE_TIME`.
pub fn parse_wheel_release(report: &Report) -> Result<u8, Error> {
    parse_byte(Opcode::GetWheelReleaseTime, report)
}

/// Always Fire em segundos a partir da resposta de `GET_DOWNCOUNT`.
pub fn parse_always_fire_seconds(report: &Report) -> Result<u8, Error> {
    parse_byte(Opcode::GetDowncount, report)
}

/// Modo de resposta a partir da resposta de `GET_KEY_RESPONSE`.
pub fn parse_key_response(report: &Report) -> Result<KeyResponse, Error> {
    parse_byte(Opcode::GetKeyResponse, report).map(KeyResponse::from_byte)
}
