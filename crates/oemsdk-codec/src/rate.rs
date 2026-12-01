//! Report rate: sete valores, um byte invertido por complemento.
//!
//! A tabela é `Lj` (`re/vendor/bundle.pretty.js:77965`) e o decodificador é
//! `Bj` (`:78231`). O byte vai no offset 0 (`QA.ReportRate`) e é gravado em
//! par com o complemento (`writeByteMirrored`, `:77645`).

use crate::error::Error;

/// Taxa de polling suportada pela família.
///
/// Os valores não são a taxa em Hz: são um código (`value` em `Lj`,
/// `re/vendor/bundle.pretty.js:77965`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rate {
    /// 125 Hz, código 8.
    Hz125,
    /// 250 Hz, código 4.
    Hz250,
    /// 500 Hz, código 2.
    Hz500,
    /// 1000 Hz, código 1.
    Hz1000,
    /// 2000 Hz, código 16.
    Hz2000,
    /// 4000 Hz, código 32.
    Hz4000,
    /// 8000 Hz, código 64.
    Hz8000,
}

impl Rate {
    /// Tabela inteira, na ordem do vendor.
    pub const ALL: [Rate; 7] = [
        Rate::Hz125,
        Rate::Hz250,
        Rate::Hz500,
        Rate::Hz1000,
        Rate::Hz2000,
        Rate::Hz4000,
        Rate::Hz8000,
    ];

    /// Hz da taxa.
    pub fn hz(self) -> u32 {
        match self {
            Rate::Hz125 => 125,
            Rate::Hz250 => 250,
            Rate::Hz500 => 500,
            Rate::Hz1000 => 1000,
            Rate::Hz2000 => 2000,
            Rate::Hz4000 => 4000,
            Rate::Hz8000 => 8000,
        }
    }

    /// Byte gravado no registrador.
    pub fn code(self) -> u8 {
        match self {
            Rate::Hz125 => 8,
            Rate::Hz250 => 4,
            Rate::Hz500 => 2,
            Rate::Hz1000 => 1,
            Rate::Hz2000 => 16,
            Rate::Hz4000 => 32,
            Rate::Hz8000 => 64,
        }
    }

    /// Taxa a partir dos Hz; recusa qualquer valor fora da tabela.
    pub fn from_hz(hz: u32) -> Result<Rate, Error> {
        Rate::ALL
            .iter()
            .copied()
            .find(|r| r.hz() == hz)
            .ok_or(Error::UnsupportedRate { hz })
    }

    /// `Bj` (`:78231`): código → taxa.
    pub fn from_code(code: u8) -> Result<Rate, Error> {
        Rate::ALL
            .iter()
            .copied()
            .find(|r| r.code() == code)
            .ok_or(Error::UnknownRateCode(code))
    }
}

/// Par de bytes que o vendor grava: valor e complemento (`85 - valor`).
pub fn mirrored_bytes(value: u8) -> [u8; 2] {
    [value, 85u8.wrapping_sub(value)]
}
