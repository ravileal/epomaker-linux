//! Desempenho do mouse: debounce, atraso de liberação da roda, resposta do
//! botão e Always Fire (downcount).
//!
//! Todos os comandos abaixo são **um byte no cabeçalho** e usam o mesmo
//! construtor `sendByte` do vendor, isto é `[opcode, valor]` com o checksum em
//! `[7]` (`re/vendor/bundle.pretty.js:75781-75801`). O leitor `queryByte`
//! devolve o byte 1 da resposta (`:75803-75820`).
//!
//! | comando | SET | GET | campo | faixa no vendor |
//! |---|---|---|---|---|
//! | debounce | 4 (`0x04`) | 132 (`0x84`) | ms | 1..=255 (`Math.max(1, Math.min(255, …))`, `:75696-75698`) |
//! | atraso da roda | 5 (`0x05`) | 133 (`0x85`) | ms | 1..=255 (`:75705-75707`) |
//! | Always Fire | 11 (`0x0B`) | 139 (`0x8B`) | segundos | 1..=255 (`:75768-75770`) |
//! | resposta do botão | 12 (`0x0C`) | 140 (`0x8C`) | 0/1 | 1 = Extreme, 0 = Stable (`:75777-75779`) |
//! | 8K real no 2.4 GHz | 13 (`0x0D`) | 141 (`0x8D`) | 0/1 | `Set_24G真8K` / `Get_24G真8K` (`960b540a.js:1@883`, `:1@485`) |
//!
//! O vendor **satura** em vez de recusar; aqui o valor entra como byte e o
//! clamp é reproduzido no encoder, com a conta citada, para que o frame seja o
//! mesmo que o app envia.
//!
//! ## A "emulação de roda" (`0x05`) é config, não leitura de evento
//!
//! O campo do opcode `0x05` aparece com três nomes no vendor, todos o mesmo
//! byte:
//!
//! * `wheelSimulateMs` na camada v2-real —
//!   `getWheelButtonReleaseTime`/`setWheelButtonReleaseTime`,
//!   `re/vendor/bundle.pretty.js:75700-75707`;
//! * `scrollUpTime` no decoder de `0x9F` (`mouse_basic::AllParams0`, campo
//!   `report[10]` — `960b540a.js:1@10243`);
//! * "滚轮模拟" (Scroll Emulation) no rótulo da UI, que é o mesmo slider de
//!   1..255 ms de [`set_wheel_release`] (`f9dee4f5.js:19`).
//!
//! Não existe comando de "distância" ou "passos" da roda: a única métrica é o
//! tempo em milissegundos que o botão da roda fica pressionado na emulação
//! (`wheelSimulateMs`). [`set_wheel_simulate`] é o builder que **recusa** fora
//! de 1..=255 em vez de saturar.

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

/// Menor tempo aceito para a emulação de roda: `Math.max(1, …)`
/// (`re/vendor/bundle.pretty.js:75706`).
pub const WHEEL_SIMULATE_MIN_MS: u8 = 1;

/// Maior tempo aceito: o campo é um byte (`Math.min(255, …)`,
/// `re/vendor/bundle.pretty.js:75706`).
pub const WHEEL_SIMULATE_MAX_MS: u8 = 255;

/// `SET_WHEEL_RELEASE_TIME` (`0x05`) — o `wheelSimulateMs` da "emulação de
/// roda".
///
/// Mesmo frame de [`set_wheel_release`], mas com validação em vez de saturação:
/// `0` devolve [`Error::ValueOutOfRange`] em vez de virar 1 em silêncio. O
/// valor em 1..=255 produz exatamente os bytes que o vendor manda
/// (`setScrollUpTime`, `960b540a.js:1@5280`: `[0x05, t]`).
pub fn set_wheel_simulate(ms: u8) -> Result<Frame, Error> {
    if !(WHEEL_SIMULATE_MIN_MS..=WHEEL_SIMULATE_MAX_MS).contains(&ms) {
        return Err(Error::ValueOutOfRange {
            field: "wheel simulate (ms)",
            value: i32::from(ms),
            min: i32::from(WHEEL_SIMULATE_MIN_MS),
            max: i32::from(WHEEL_SIMULATE_MAX_MS),
        });
    }
    byte_command(Opcode::SetWheelReleaseTime, ms)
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

/// `SET_24G_TRUE_8K` (`0x0D`): `[0x0D, 1|0]`.
///
/// `set24G真8K=async t=>sendMsg(new Uint8Array([this.Set_24G真8K, t?1:0]))`
/// (`960b540a.js:1@11054`); o opcode vem da tabela `Set_24G真8K=13`
/// (`960b540a.js:1@883`). Este é o único comando que carrega o bit de 8K
/// **real** no 2.4 GHz — `SET_ALL_PARAMS_0` (`0x1F`) não tem esse campo (o
/// builder dele escreve só os offsets 8..27 e 40, ver [`crate::mouse_basic`]).
pub fn set_true_8k(enabled: bool) -> Result<Frame, Error> {
    byte_command(Opcode::Set24gTrue8k, u8::from(enabled))
}

/// `GET_24G_TRUE_8K` (`0x8D`): `[0x8D]` — `get24G真8K`
/// (`960b540a.js:1@11443`).
pub fn get_true_8k() -> Result<Frame, Error> {
    Frame::command(Opcode::Get24gTrue8k, &[])
}

/// Lê o byte 1 da resposta de `GET_24G_TRUE_8K`.
///
/// O vendor compara com **igualdade** a 1 — `if(t!==void 0)return t[1]===1`
/// (`960b540a.js:1@11443`) —, então 2 ou qualquer outro valor é `false`, não
/// `true`. O eco do opcode é exigido aqui para não aceitar frame de outra
/// família.
pub fn parse_true_8k(report: &Report) -> Result<bool, Error> {
    parse_byte(Opcode::Get24gTrue8k, report).map(|byte| byte == 1)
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
/// `GET_WHEEL_RELEASE_TIME` (`0x85`): o `wheelSimulateMs` em milissegundos
/// (`:75706`). É a única métrica da emulação de roda — não há leitura de
/// distância ou de passos.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::CHECKSUM_INDEX;

    /// Frames do bundle: `setScrollUpTime` manda `[0x05, t]` e o checksum é
    /// `0xFF - soma(0..7)` (`re/vendor/bundle.pretty.js:38528`).
    #[test]
    fn wheel_simulate_golden_matches_the_bundle() {
        let one = set_wheel_simulate(1).expect("1 ms");
        assert_eq!(&one.report()[..2], &[0x05, 0x01]);
        assert_eq!(one.report()[CHECKSUM_INDEX], 0xF9);
        assert!(one.verify_checksum().is_ok());

        let max = set_wheel_simulate(255).expect("255 ms");
        assert_eq!(&max.report()[..2], &[0x05, 0xFF]);
        assert_eq!(max.report()[CHECKSUM_INDEX], 0xFB);
        assert!(max.verify_checksum().is_ok());

        // Mesmos bytes do builder que reproduz o clamp do vendor.
        assert_eq!(one, set_wheel_release(1).expect("clamp"));
    }

    #[test]
    fn wheel_simulate_rejects_zero_and_is_the_only_invalid_byte() {
        assert_eq!(
            set_wheel_simulate(0),
            Err(Error::ValueOutOfRange {
                field: "wheel simulate (ms)",
                value: 0,
                min: 1,
                max: 255,
            })
        );
        // 1..=255 cobre todo o byte útil: nada acima de 255 é representável.
        for ms in 1..=u8::MAX {
            assert!(set_wheel_simulate(ms).is_ok(), "{ms}");
        }
    }

    #[test]
    fn parse_wheel_simulate_reads_byte_one_and_checks_the_echo() {
        let mut report = [0u8; REPORT_LEN];
        report[0] = 0x85;
        report[1] = 200;
        assert_eq!(parse_wheel_release(&report), Ok(200));

        report[0] = 0x84;
        assert!(matches!(
            parse_wheel_release(&report),
            Err(Error::UnexpectedOpcode {
                expected: 0x85,
                found: 0x84
            })
        ));
    }
}
