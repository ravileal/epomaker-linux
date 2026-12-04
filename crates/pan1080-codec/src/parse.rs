//! Leitura das respostas dos GET cujo significado o vendor fixa.
//!
//! Só entram aqui os leiautes que o próprio chunk declara: versão (`0x80`/
//! `0xAD`), boot (`0xF7`) e a tabela de DPI (`0xD4`). O bloco `0xD3` tem o
//! mesmo leiaute do `0x53`, mas o decoder do vendor é uma sequência de
//! defaults — quem precisa dos campos usa o struct de [`crate::options`] como
//! referência de escrita, não um parser inventado.

use crate::error::Error;
use crate::frame::Report;
use crate::options::{DpiSlot, DPI_SLOTS};

fn check_len(report: &[u8]) -> Result<(), Error> {
    if report.len() != crate::frame::REPORT_LEN {
        return Err(Error::Malformed("resposta não tem 64 bytes"));
    }
    Ok(())
}

fn check_opcode(opcode: u8, report: &Report) -> Result<(), Error> {
    check_len(report)?;
    if report[0] != opcode {
        return Err(Error::UnexpectedOpcode {
            expected: opcode,
            found: report[0],
        });
    }
    Ok(())
}

/// Versão de `0x80` (base: USB; 8K: RF) ou `0xAD` (8K: USB).
///
/// `t[2] << 8 | t[1]` — u16 little-endian (`getUSBVersion`,
/// `fde61d29.js:1@11446`). Zero significa "não informado": o vendor só devolve
/// a versão `if (e !== 0)`, então [`None`] é a resposta correta para zero.
pub fn parse_version(opcode: u8, report: &Report) -> Result<Option<u16>, Error> {
    if opcode != 0x80 && opcode != 0xAD {
        return Err(Error::Malformed(
            "opcode de versão só pode ser 0x80 ou 0xAD",
        ));
    }
    check_opcode(opcode, report)?;
    let version = u16::from_le_bytes([report[1], report[2]]);
    Ok((version != 0).then_some(version))
}

/// `GET_DEVICE_IS_BOOT`: resposta com os bytes 7 e 8 iguais a 1
/// (`getDeviceIsBoot`, `fde61d29.js:1@12152`).
pub fn parse_device_is_boot(report: &Report) -> Result<bool, Error> {
    check_opcode(0xF7, report)?;
    Ok(report[7] == 1 && report[8] == 1)
}

/// Tabela de DPI da resposta de `0xD4`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DpiTable {
    /// Slot atual, `e[2] > 8 ? 0 : e[2]` no vendor.
    pub current: u8,
    /// Estágios lidos, na ordem de `e[8 + 2i]` / `e[24 + 2i]` / `e[40 + 3i]`.
    pub slots: Vec<DpiSlot>,
}

/// Lê a tabela de DPI (`getMouseOption1`, `fde61d29.js:1@6821`).
///
/// A contagem vem de `e[3]`; mais de oito slots não cabe no bloco e é
/// [`Error::Malformed`] em vez de leitura para fora do frame.
pub fn parse_dpi_table(report: &Report) -> Result<DpiTable, Error> {
    check_opcode(0xD4, report)?;
    let raw_current = report[2];
    let count = report[3] as usize;
    if count > DPI_SLOTS {
        return Err(Error::Malformed("contagem de DPI maior que 8"));
    }
    let current = if raw_current > 8 { 0 } else { raw_current };
    let mut slots = Vec::with_capacity(count);
    for index in 0..count {
        let x = u16::from_le_bytes([report[8 + index * 2], report[9 + index * 2]]);
        let y = u16::from_le_bytes([report[24 + index * 2], report[25 + index * 2]]);
        let rgb = [
            report[40 + index * 3],
            report[41 + index * 3],
            report[42 + index * 3],
        ];
        slots.push(DpiSlot { x, y, rgb });
    }
    Ok(DpiTable { current, slots })
}
