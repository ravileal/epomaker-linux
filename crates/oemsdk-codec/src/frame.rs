//! Framing: report de 16 bytes, report ID 8, checksum no byte 15.
//!
//! Tudo aqui foi lido do código do vendor, não de um documento:
//!
//! * `function tj(e)` — `re/vendor/bundle.pretty.js:76697`: exige 16 bytes e
//!   devolve `(85 - soma(e[0..15]) - 8) & 0xFF`.
//! * `function nj(e, t, n)` — `:76704`: monta
//!   `[cmd, 0, addrHI, addrLO, len, payload…, 0…, crc]` com payload máximo de
//!   10 bytes (`Nex payload max 10 bytes`).
//! * `function rj(e)` — `:76711`: lê de volta
//!   `{cmd, status, addr, len, payload, crc}`, com `addr` big-endian.
//! * Saída por *output report* com report ID 8: `sendReport(8, new
//!   Uint8Array(e))` — `:76827` e `:76901`; entrada pelo mesmo report ID:
//!   `if (e.reportId !== 8 …) return` — `:76928`.
//!
//! O report ID fica **fora** do frame: o vendor passa 16 bytes para
//! `sendReport` e o navegador prefixa o ID. Por isso [`Frame`] tem 16 bytes e
//! [`REPORT_ID`] é uma constante separada.

use crate::error::Error;
use crate::opcodes::Cmd;

/// Report ID de saída e de entrada (`sendReport(8, …)` — `:76827`;
/// `reportId !== 8` — `:76928`).
pub const REPORT_ID: u8 = 8;

/// O frame é sempre de 16 bytes (`Nex frame must be 16 bytes` — `:76697`).
pub const FRAME_LEN: usize = 16;

/// Índice do checksum (`i[15] = tj(i)` — `:76704`).
pub const CRC_INDEX: usize = 15;

/// Primeiro byte do payload (`i.set(r, 5)` — `:76704`).
pub const PAYLOAD_OFFSET: usize = 5;

/// Payload máximo (`if (r.length > 10) throw` — `:76704`).
pub const MAX_PAYLOAD: usize = 10;

/// Um frame de 16 bytes, sem o report ID.
pub type Frame = [u8; FRAME_LEN];

/// `(85 - soma(bytes 0..15) - 8) & 0xFF`, byte a byte, exatamente como
/// `tj` (`:76697`) — que escreve `(85 - t & 255) - 8 & 255`.
pub fn checksum(frame: &[u8]) -> u8 {
    let sum = frame
        .iter()
        .take(CRC_INDEX)
        .fold(0u8, |acc, b| acc.wrapping_add(*b));
    85u8.wrapping_sub(sum).wrapping_sub(8)
}

/// Grava o checksum no byte 15 de um frame já montado.
pub fn seal(mut frame: Frame) -> Frame {
    frame[CRC_INDEX] = checksum(&frame);
    frame
}

/// Confere o checksum do byte 15.
pub fn verify(frame: &Frame) -> Result<(), Error> {
    let expected = checksum(frame);
    if frame[CRC_INDEX] == expected {
        Ok(())
    } else {
        Err(Error::Checksum {
            expected,
            found: frame[CRC_INDEX],
        })
    }
}

/// Pedido para o dispositivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Byte 0.
    pub cmd: Cmd,
    /// Bytes 2 e 3, big-endian. Zero em todo comando que não é de flash.
    pub addr: u16,
    /// Bytes 5.. `payload.len()`.
    pub payload: Vec<u8>,
}

impl Request {
    /// Pedido sem payload e com `addr` zero, como o vendor monta
    /// `nj(cmd, 0, [])` (`:79883`).
    pub fn new(cmd: Cmd) -> Request {
        Request {
            cmd,
            addr: 0,
            payload: Vec::new(),
        }
    }

    /// Pedido com payload.
    pub fn with_payload(cmd: Cmd, addr: u16, payload: impl Into<Vec<u8>>) -> Request {
        Request {
            cmd,
            addr,
            payload: payload.into(),
        }
    }

    /// Monta os 16 bytes. Payload acima de 10 bytes é recusado, como no vendor.
    pub fn encode(&self) -> Result<Frame, Error> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(Error::PayloadTooLong {
                got: self.payload.len(),
                max: MAX_PAYLOAD,
            });
        }
        let mut frame = [0u8; FRAME_LEN];
        frame[0] = self.cmd.as_u8();
        // frame[1] = status: o vendor manda 0 (`i[1] = 0`, `:76704`).
        frame[2] = (self.addr >> 8) as u8;
        frame[3] = self.addr as u8;
        frame[4] = self.payload.len() as u8;
        frame[PAYLOAD_OFFSET..PAYLOAD_OFFSET + self.payload.len()]
            .copy_from_slice(&self.payload);
        Ok(seal(frame))
    }
}

/// Resposta do dispositivo, no mesmo layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// Byte 0: eco do comando.
    pub cmd: u8,
    /// Byte 1: o vendor só usa o valor 1, que lê como "não suportado"
    /// (`t.data[1] === 1` — `:78781`, `:79849`).
    pub status: u8,
    /// Bytes 2 e 3, big-endian.
    pub addr: u16,
    /// Byte 4.
    pub len: u8,
    /// Bytes 5..5+len.
    pub payload: Vec<u8>,
    /// Byte 15, já conferido.
    pub crc: u8,
}

impl Response {
    /// Interpreta um frame de entrada conferindo o checksum, como `rj`
    /// (`:76711`) mais a checagem de comprimento que o vendor faz em cada
    /// leitor (`a.length < 5` — `:77622`).
    pub fn parse(frame: &Frame) -> Result<Response, Error> {
        verify(frame)?;
        let len = frame[4] as usize;
        if len > MAX_PAYLOAD {
            return Err(Error::PayloadTooLong {
                got: len,
                max: MAX_PAYLOAD,
            });
        }
        if PAYLOAD_OFFSET + len > FRAME_LEN {
            return Err(Error::ShortResponse {
                got: FRAME_LEN,
                need: PAYLOAD_OFFSET + len,
            });
        }
        Ok(Response {
            cmd: frame[0],
            status: frame[1],
            addr: u16::from_be_bytes([frame[2], frame[3]]),
            len: frame[4],
            payload: frame[PAYLOAD_OFFSET..PAYLOAD_OFFSET + len].to_vec(),
            crc: frame[CRC_INDEX],
        })
    }

    /// Interpreta e exige que o byte 0 seja o eco de `expected`, como todo
    /// leitor do vendor (`if (o.cmd !== XA.ReadFlashData) …` — `:77618`).
    pub fn parse_echo(frame: &Frame, expected: Cmd) -> Result<Response, Error> {
        let response = Response::parse(frame)?;
        if response.cmd != expected.as_u8() {
            return Err(Error::UnexpectedCmd {
                expected: expected.as_u8(),
                found: response.cmd,
            });
        }
        Ok(response)
    }

    /// O firmware marcou o comando como não suportado (byte 1 = 1).
    pub fn unsupported(&self) -> bool {
        self.status == 1
    }

    /// Byte do frame pelo índice absoluto, que é como o vendor lê
    /// (`t.data[5]`, `t.data[9]`, …). O índice 5 é `payload[0]`.
    pub fn data(&self, index: usize) -> Result<u8, Error> {
        if index < PAYLOAD_OFFSET {
            return Err(Error::ShortResponse {
                got: index,
                need: PAYLOAD_OFFSET,
            });
        }
        self.payload
            .get(index - PAYLOAD_OFFSET)
            .copied()
            .ok_or(Error::ShortResponse {
                got: PAYLOAD_OFFSET + self.payload.len(),
                need: index + 1,
            })
    }
}

/// Checksum de estrutura de 3 ou 4 bytes (`Mj.structCrc` — `:77727`):
/// `(85 - soma) & 0xFF`. É o mesmo `85` do frame, sem o `- 8`.
pub fn struct_crc(bytes: &[u8]) -> u8 {
    let sum = bytes.iter().fold(0u8, |acc, b| acc.wrapping_add(*b));
    85u8.wrapping_sub(sum)
}
