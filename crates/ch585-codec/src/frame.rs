//! Framing: relatório de feature de 64 bytes, report ID 0, checksum no byte 7.
//!
//! Tudo aqui foi lido do código do vendor, não de um documento:
//!
//! * `Y.buildPacket(e, t = 64, n = null)` — `re/vendor/bundle.pretty.js:38531`.
//!   Preenche o comando com zeros até 64 bytes e grava o checksum no índice 7.
//! * Configuração padrão de checksum: `{ startIndex: 0, endIndex: 7,
//!   checksumIndex: 7 }` — `re/vendor/bundle.pretty.js:38522`.
//! * `calculateChecksum` = `~soma & 255`, que é idêntico a
//!   `255 - (soma & 255)` — `re/vendor/bundle.pretty.js:38528`.
//! * Report ID 0 nos modelos CH585 (`reportId: 0` em cada registro de modelo,
//!   p.ex. `re/vendor/bundle.pretty.js:76494`, `76509`, `76539`, `76569`).
//! * `sendFeatureReport(this.reportId, new Uint8Array(e))` e
//!   `receiveFeatureReport(this.reportId)` — feature report nos dois sentidos,
//!   `re/vendor/bundle.pretty.js:3549` e `:3569`.
//!
//! Nada aqui abre HID: [`Frame`] é só um array de 64 bytes com invariantes.

use crate::error::Error;
use crate::opcodes::Opcode;

/// Report ID do family CH585 nos registros de modelo do vendor.
pub const REPORT_ID: u8 = 0;

/// Tamanho do payload do feature report (o report ID fica fora).
pub const REPORT_LEN: usize = 64;

/// Índice do checksum no frame. O mesmo byte 7 em todos os comandos desta
/// família (`checksumIndex: 7`, `re/vendor/bundle.pretty.js:38522`).
pub const CHECKSUM_INDEX: usize = 7;

/// Bytes de cabeçalho disponíveis para o opcode + argumentos (1..=6).
pub const MAX_HEADER_PAYLOAD: usize = CHECKSUM_INDEX - 1;

/// Primeiro índice do corpo "longo" (bloco de DPI, página de macro). O vendor
/// monta `[op, ...cabeçalho, 0, 0, 0, 0, ...corpo]` — o slice começa em 8
/// (`re/vendor/bundle.pretty.js:75940` para DPI, `:42199` para macro).
pub const BODY_OFFSET: usize = 8;

/// Bytes de corpo disponíveis: 8..64.
pub const MAX_BODY_LEN: usize = REPORT_LEN - BODY_OFFSET;

/// Índices do cabeçalho que o vendor **sempre** manda zerados: 4, 5 e 6.
///
/// A prova é `Y.buildPacket(e, t = 64)` (`re/vendor/bundle.pretty.js:38531`):
/// o array é `[...bytes, ...Array(64 - len).fill(0)]` e só os índices 0..=6 são
/// eventualmente escritos pelo comando, com 7 reservado ao checksum. Nenhuma
/// chamada do caminho CH585 escreve 4, 5 ou 6 — DPI usa 1..=3 (`:75940`), macro
/// usa 1 e 2 (`:42199`), perfil/rate usam 1. O leiaute é, portanto, "reservado,
/// zero", e [`Frame::command`] garante isso.
pub const RESERVED_HEADER: [usize; 3] = [4, 5, 6];

/// Um payload de feature report de 64 bytes.
pub type Report = [u8; REPORT_LEN];

/// `0xFF - (soma dos bytes 0..=6)`, o checksum de todo comando desta família.
pub fn checksum(frame: &[u8]) -> u8 {
    let sum = frame
        .iter()
        .take(CHECKSUM_INDEX)
        .fold(0u8, |acc, b| acc.wrapping_add(*b));
    0xFFu8.wrapping_sub(sum)
}

/// Grava o checksum no byte 7 de um frame já montado.
pub fn seal(mut frame: Report) -> Report {
    frame[CHECKSUM_INDEX] = checksum(&frame);
    frame
}

/// Confere o checksum já presente no byte 7.
///
/// O vendor nunca valida o checksum das *respostas* (só monta o das
/// requisições), então [`crate::Device`] só chama isto em frames de comando.
pub fn verify(frame: &[u8]) -> Result<(), Error> {
    if frame.len() != REPORT_LEN {
        return Err(Error::ReportLength(frame.len()));
    }
    let expected = checksum(frame);
    let found = frame[CHECKSUM_INDEX];
    if expected != found {
        return Err(Error::Checksum { expected, found });
    }
    Ok(())
}

/// Um frame de 64 bytes já selado.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    bytes: Report,
}

impl core::fmt::Debug for Frame {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Frame({})", hex(&self.bytes))
    }
}

impl Frame {
    /// Comando com apenas cabeçalho (até 6 bytes de argumentos).
    pub fn command(op: Opcode, payload: &[u8]) -> Result<Frame, Error> {
        Frame::with_body(op, payload, &[])
    }

    /// Comando com cabeçalho (índices 1..=6) e corpo (índices 8..=63).
    ///
    /// Os bytes 4..=6 ficam zerados quando o cabeçalho é curto, e o byte 7 vira
    /// checksum — exatamente o que o vendor faz ao repassar `[op, profile,
    /// cur, max, 0, 0, 0, 0, ...corpo]` para `buildPacket`
    /// (`re/vendor/bundle.pretty.js:75940`).
    pub fn with_body(op: Opcode, header: &[u8], body: &[u8]) -> Result<Frame, Error> {
        Frame::with_raw_opcode(op.wire(), header, body)
    }

    /// Igual a [`Frame::with_body`], mas com o opcode como número cru.
    ///
    /// Existe porque nem toda família do app v4 usa o enum [`Opcode`] do
    /// CH585: Pan1080 (`fde61d29.js@130`), o receptor (`cfb90a2fd.js`) e o
    /// bloco magnético (`82819faf.js`) têm tabelas próprias dentro da mesma
    /// casca de 64 bytes com checksum `Bit7` (`index.e985458e.js`
    /// `___encodeCmd`). O leiaute do frame é o mesmo; só o número muda.
    pub fn with_raw_opcode(op: u8, header: &[u8], body: &[u8]) -> Result<Frame, Error> {
        if header.len() > MAX_HEADER_PAYLOAD {
            return Err(Error::PayloadTooLong {
                got: header.len(),
                max: MAX_HEADER_PAYLOAD,
            });
        }
        if body.len() > MAX_BODY_LEN {
            return Err(Error::BodyTooLong { got: body.len() });
        }
        let mut bytes = [0u8; REPORT_LEN];
        bytes[0] = op;
        bytes[1..1 + header.len()].copy_from_slice(header);
        bytes[BODY_OFFSET..BODY_OFFSET + body.len()].copy_from_slice(body);
        bytes[CHECKSUM_INDEX] = checksum(&bytes);
        Ok(Frame { bytes })
    }

    /// Adota um buffer cru de 64 bytes (ex.: o que veio do transporte).
    pub fn from_report(bytes: Report) -> Frame {
        Frame { bytes }
    }

    /// Opcode (byte 0).
    pub fn opcode(&self) -> u8 {
        self.bytes[0]
    }

    /// Byte 0 interpretado como opcode conhecido, se for um.
    pub fn known_opcode(&self) -> Option<Opcode> {
        Opcode::from_wire(self.bytes[0])
    }

    /// Argumentos do cabeçalho (bytes 1..=6), incluindo os zeros de padding.
    pub fn header(&self) -> &[u8] {
        &self.bytes[1..CHECKSUM_INDEX]
    }

    /// Os três bytes reservados do cabeçalho ([`RESERVED_HEADER`]).
    ///
    /// O vendor manda zero nos três em todo comando; um valor diferente de
    /// zero aqui significa frame de outra origem, não um campo deste
    /// protocolo.
    pub fn reserved_header(&self) -> [u8; 3] {
        [
            self.bytes[RESERVED_HEADER[0]],
            self.bytes[RESERVED_HEADER[1]],
            self.bytes[RESERVED_HEADER[2]],
        ]
    }

    /// `true` quando os bytes reservados 4..=6 valem zero.
    pub fn has_zero_reserved_header(&self) -> bool {
        self.reserved_header() == [0, 0, 0]
    }

    /// Corpo (bytes 8..64).
    pub fn body(&self) -> &[u8] {
        &self.bytes[BODY_OFFSET..]
    }

    /// Byte em `index`, ou `None` se fora dos 64.
    pub fn get(&self, index: usize) -> Option<u8> {
        self.bytes.get(index).copied()
    }

    /// O array de 64 bytes.
    pub fn report(&self) -> &Report {
        &self.bytes
    }

    /// Consome o frame devolvendo o array.
    pub fn into_report(self) -> Report {
        self.bytes
    }

    /// Confere o checksum do próprio frame.
    pub fn verify_checksum(&self) -> Result<(), Error> {
        verify(&self.bytes)
    }

    /// Exige que o byte 0 seja o eco de `op` (o vendor decodifica sempre a
    /// partir do índice 1, assumindo o eco — p.ex. `t?.[1]` em
    /// `re/vendor/bundle.pretty.js:75594`).
    pub fn expect_opcode(&self, op: Opcode) -> Result<(), Error> {
        self.expect_opcode_raw(op.wire())
    }

    /// Igual a [`Frame::expect_opcode`], com o número cru.
    pub fn expect_opcode_raw(&self, op: u8) -> Result<(), Error> {
        if self.bytes[0] != op {
            return Err(Error::UnexpectedOpcode {
                expected: op,
                found: self.bytes[0],
            });
        }
        Ok(())
    }
}

/// `aa bb cc ...` — usado em `Debug` e nas mensagens de teste.
pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{b:02x}"));
    }
    out
}
