//! Report rate — `0x21`, `[4]=1` (leitura) / `[4]=0` (escrita), `[5]=9`.
//!
//! Evidência: `bundle.pretty.js` 108458-108493 (`rlw_get_report_rate`,
//! `rlw_set_report_rate`). Os valores do projeto (3..6) são o inverso do
//! divisor gravado no firmware (1, 2, 4, 8).

use crate::frame::{Command, Error, Packet};
use crate::trigger::{RATE_SELECTOR, SUB_RATE_READ, SUB_RATE_WRITE};

/// Report rate na numeração do app (usada na configuração do modelo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportRate {
    /// Enum 3, divisor 1.
    Hz1000 = 3,
    /// Enum 4, divisor 2.
    Hz500 = 4,
    /// Enum 5, divisor 4.
    Hz250 = 5,
    /// Enum 6, divisor 8.
    Hz125 = 6,
}

impl ReportRate {
    /// Divisor gravado no firmware (`OR` em 108424-108429).
    pub const fn divider(self) -> u8 {
        match self {
            ReportRate::Hz1000 => 1,
            ReportRate::Hz500 => 2,
            ReportRate::Hz250 => 4,
            ReportRate::Hz125 => 8,
        }
    }

    /// Converte divisor lido de volta para o enum (`kR` em 108430-108435).
    pub const fn from_divider(divider: u8) -> Option<Self> {
        match divider {
            1 => Some(ReportRate::Hz1000),
            2 => Some(ReportRate::Hz500),
            4 => Some(ReportRate::Hz250),
            8 => Some(ReportRate::Hz125),
            _ => None,
        }
    }

    /// Converte o valor do enum.
    pub const fn from_value(value: u8) -> Option<Self> {
        match value {
            3 => Some(ReportRate::Hz1000),
            4 => Some(ReportRate::Hz500),
            5 => Some(ReportRate::Hz250),
            6 => Some(ReportRate::Hz125),
            _ => None,
        }
    }

    /// Frequência em Hz.
    pub const fn hz(self) -> u32 {
        match self {
            ReportRate::Hz1000 => 1000,
            ReportRate::Hz500 => 500,
            ReportRate::Hz250 => 250,
            ReportRate::Hz125 => 125,
        }
    }
}

/// Pacote de leitura (`[4]=1`, `[5]=9`).
pub fn read_request() -> Packet {
    let mut p = Packet::new(Command::RgbAndTrigger, 0);
    p.bytes_mut()[4] = SUB_RATE_READ;
    p.bytes_mut()[5] = RATE_SELECTOR;
    p
}

/// Pacote de escrita (`[4]=0`, `[5]=9`, `[6]=1`, `[7]=divisor`).
pub fn write_request(rate: ReportRate) -> Packet {
    let mut p = Packet::new(Command::RgbAndTrigger, 0);
    p.bytes_mut()[4] = SUB_RATE_WRITE;
    p.bytes_mut()[5] = RATE_SELECTOR;
    p.bytes_mut()[6] = 1;
    p.bytes_mut()[7] = rate.divider();
    p
}

/// Decodifica o divisor da resposta (`[6]` → `payload[1]`).
pub fn decode(payload: &[u8]) -> Result<ReportRate, Error> {
    if payload.len() < 2 {
        return Err(Error::BufferTooShort {
            need: 2,
            got: payload.len(),
        });
    }
    let divider = payload[1];
    ReportRate::from_divider(divider).ok_or(Error::UnknownValue(divider))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leitura_e_exatamente_0x21_0x00_0x00_0x01_0x09() {
        let p = read_request();
        assert_eq!(p.as_slice()[..6], [0x21, 0x00, 0x00, 0x00, 0x01, 0x09]);
    }

    #[test]
    fn escrita_1000hz_grava_divisor_1() {
        let p = write_request(ReportRate::Hz1000);
        assert_eq!(
            p.as_slice()[..8],
            [0x21, 0x00, 0x00, 0x00, 0x00, 0x09, 0x01, 0x01]
        );
    }

    #[test]
    fn escrita_125hz_grava_divisor_8() {
        let p = write_request(ReportRate::Hz125);
        assert_eq!(p.as_slice()[7], 8);
    }

    #[test]
    fn decode_usa_o_segundo_byte_do_payload() {
        assert_eq!(decode(&[9, 4]).unwrap(), ReportRate::Hz250);
        assert_eq!(decode(&[9, 1]).unwrap(), ReportRate::Hz1000);
        assert_eq!(decode(&[9, 3]), Err(Error::UnknownValue(3)));
    }

    #[test]
    fn mapa_divisor_enum_e_bijetivo() {
        for rate in [
            ReportRate::Hz1000,
            ReportRate::Hz500,
            ReportRate::Hz250,
            ReportRate::Hz125,
        ] {
            assert_eq!(ReportRate::from_divider(rate.divider()), Some(rate));
            assert_eq!(ReportRate::from_value(rate as u8), Some(rate));
        }
    }
}
