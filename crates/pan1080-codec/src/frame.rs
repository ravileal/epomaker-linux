//! Casca do frame: feature report de 64 bytes, checksum `Bit7` no byte 7.
//!
//! A casca é a mesma do resto do app v4 — `___encodeCmd` em
//! `index.e985458e.js:1@1782402` (offset de byte; o chunk não é ASCII):
//!
//! ```text
//! a = t.length > 9 ? t : [...t, 0, 0, ...];   // piso de 9 bytes
//! if (bit7) a[7] = 255 - (soma(a[0..7]) & 255);
//! ```
//!
//! Duas consequências que o builder reproduz em vez de "consertar":
//!
//! * o frame **enviado** tem o tamanho que o vendor alocou (9 bytes nos
//!   comandos de cabeçalho, 24 no `SET_DOWNCOUNT`, 64 nos blocos). [`Frame::sent`]
//!   devolve exatamente esses bytes; [`Frame::report`] devolve os 64 bytes
//!   zerados além do fim, que é o que um feature report de 64 bytes carrega.
//! * o checksum cobre sempre os bytes 0..7, mesmo quando o frame é maior (o
//!   corpo de 56 bytes a partir do 8 não entra na soma).

use crate::error::Error;

/// Tamanho do feature report.
pub const REPORT_LEN: usize = 64;
/// Índice do checksum, fixo em todos os comandos desta família.
pub const CHECKSUM_INDEX: usize = 7;
/// Piso de `___encodeCmd`: o vendor completa qualquer frame curto até 9 bytes.
pub const MIN_SENT_LEN: usize = 9;
/// Primeiro byte do corpo (blocos de opções, páginas de keymap/macro/recuo).
pub const BODY_OFFSET: usize = 8;
/// Bytes de cabeçalho disponíveis (1..=6).
pub const MAX_HEADER_LEN: usize = CHECKSUM_INDEX - 1;
/// Bytes de corpo disponíveis (8..64).
pub const MAX_BODY_LEN: usize = REPORT_LEN - BODY_OFFSET;

/// Um feature report de 64 bytes.
pub type Report = [u8; REPORT_LEN];

/// `0xFF - (soma dos bytes 0..7)`, a regra `Bit7` do vendor.
pub fn checksum(bytes: &[u8]) -> u8 {
    let sum = bytes
        .iter()
        .take(CHECKSUM_INDEX)
        .fold(0u8, |acc, byte| acc.wrapping_add(*byte));
    0xFFu8.wrapping_sub(sum)
}

/// Um frame já selado.
///
/// `sent` é o comprimento real entregue ao transporte (`a.length` depois do
/// `___encodeCmd`); `bytes` é o buffer de 64 bytes com o resto zerado.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    bytes: Report,
    sent: usize,
}

impl core::fmt::Debug for Frame {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Frame({})", hex(self.sent()))
    }
}

impl Frame {
    /// Monta um frame com `opcode`, `header` (bytes 1..=6), `body` (a partir do
    /// 8) e o comprimento enviado `sent_len`.
    ///
    /// `sent_len` tem de comportar o que foi escrito e ficar em 9..=64. O
    /// checksum é gravado no byte 7 depois de copiar cabeçalho e corpo, como o
    /// `___encodeCmd` faz.
    pub fn new(opcode: u8, header: &[u8], body: &[u8], sent_len: usize) -> Result<Frame, Error> {
        if header.len() > MAX_HEADER_LEN {
            return Err(Error::HeaderTooLong {
                got: header.len(),
                max: MAX_HEADER_LEN,
            });
        }
        if body.len() > MAX_BODY_LEN {
            return Err(Error::BodyTooLong {
                got: body.len(),
                max: MAX_BODY_LEN,
            });
        }
        let needed = if body.is_empty() {
            1 + header.len()
        } else {
            BODY_OFFSET + body.len()
        };
        if !(MIN_SENT_LEN..=REPORT_LEN).contains(&sent_len) || sent_len < needed {
            return Err(Error::FrameLength(sent_len));
        }
        let mut bytes = [0u8; REPORT_LEN];
        bytes[0] = opcode;
        bytes[1..1 + header.len()].copy_from_slice(header);
        bytes[BODY_OFFSET..BODY_OFFSET + body.len()].copy_from_slice(body);
        bytes[CHECKSUM_INDEX] = checksum(&bytes);
        Ok(Frame {
            bytes,
            sent: sent_len,
        })
    }

    /// Comando de cabeçalho curto: enviado com o piso de 9 bytes.
    pub fn command(opcode: u8, header: &[u8]) -> Result<Frame, Error> {
        Frame::new(opcode, header, &[], MIN_SENT_LEN)
    }

    /// Bloco longo: cabeçalho em 1..=6, corpo a partir do 8, 64 bytes enviados.
    pub fn block(opcode: u8, header: &[u8], body: &[u8]) -> Result<Frame, Error> {
        Frame::new(opcode, header, body, REPORT_LEN)
    }

    /// Opcode (byte 0).
    pub fn opcode(&self) -> u8 {
        self.bytes[0]
    }

    /// Os bytes que o vendor entrega ao transporte (comprimento real).
    pub fn sent(&self) -> &[u8] {
        &self.bytes[..self.sent]
    }

    /// Os 64 bytes do feature report, zero à direita do fim enviado.
    pub fn report(&self) -> &Report {
        &self.bytes
    }

    /// Comprimento enviado.
    pub fn sent_len(&self) -> usize {
        self.sent
    }

    /// Confere o checksum do próprio frame.
    pub fn verify(&self) -> Result<(), Error> {
        let expected = checksum(&self.bytes);
        let found = self.bytes[CHECKSUM_INDEX];
        if expected != found {
            return Err(Error::Checksum { expected, found });
        }
        Ok(())
    }

    /// Exige o eco do opcode (o vendor decodifica a partir do byte 1 assumindo
    /// que o byte 0 voltou igual).
    pub fn expect_opcode(&self, opcode: u8) -> Result<(), Error> {
        if self.bytes[0] != opcode {
            return Err(Error::UnexpectedOpcode {
                expected: opcode,
                found: self.bytes[0],
            });
        }
        Ok(())
    }
}

/// `aa bb cc ...` dos bytes enviados.
pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{byte:02x}"));
    }
    out
}
