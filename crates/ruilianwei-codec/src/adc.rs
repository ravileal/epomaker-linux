//! Amostras de ADC — comando `0x23`.
//!
//! Evidência: `bundle.pretty.js` 106589-106634. A abertura/fechamento usa
//! `[5]=1` / `[5]=0`; as amostras chegam por notificação (`adcData`), com o
//! índice de linha da matriz no byte 3 e 22 canais de 16 bits big-endian a
//! partir do byte 5.

use crate::frame::{Command, Packet};
use crate::trigger::MATRIX_COLS;

/// Quantidade de canais por bloco (uma linha inteira da matriz).
pub const CHANNELS: usize = MATRIX_COLS;
/// Byte da notificação que carrega a linha.
pub const ROW_INDEX: usize = 3;
/// Primeiro byte de dados da notificação.
pub const DATA_OFFSET: usize = 5;

/// Pacote que liga o stream de ADC (`rlw_open_adc`).
pub fn open_request() -> Packet {
    let mut p = Packet::new(Command::Adc, 0);
    p.bytes_mut()[5] = 1;
    p
}

/// Pacote que desliga o stream de ADC (`rlw_close_adc`).
pub fn close_request() -> Packet {
    let mut p = Packet::new(Command::Adc, 0);
    p.bytes_mut()[5] = 0;
    p
}

/// Um bloco de 22 leituras de uma linha da matriz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdcBlock {
    /// Linha da matriz (0..5).
    pub row: u8,
    /// 22 valores crus, em ordem de coluna.
    pub values: [u16; CHANNELS],
    /// `true` quando o bloco veio de um pacote de notificação (0x23).
    pub notification: bool,
}

impl AdcBlock {
    /// Interpreta o pacote de notificação inteiro (63 bytes), não o payload.
    ///
    /// Reproduz 106603-106613: `row = a[3]`, canais em `a[5 + 2i] << 8 | a[6 + 2i]`.
    pub fn from_notification(packet: &[u8]) -> Option<Self> {
        if packet.len() < DATA_OFFSET + CHANNELS * 2 || packet[0] != Command::Adc as u8 {
            return None;
        }
        let mut values = [0u16; CHANNELS];
        for (i, value) in values.iter_mut().enumerate() {
            let base = DATA_OFFSET + i * 2;
            *value = u16::from_be_bytes([packet[base], packet[base + 1]]);
        }
        Some(AdcBlock {
            row: packet[ROW_INDEX],
            values,
            notification: true,
        })
    }

    /// Valor de uma coluna.
    pub fn channel(&self, column: usize) -> Option<u16> {
        self.values.get(column).copied()
    }

    /// Maior valor do bloco.
    pub fn peak(&self) -> u16 {
        self.values.iter().copied().max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abrir_e_fechar_batem_com_o_vendor() {
        assert_eq!(open_request().as_slice()[..6], [0x23, 0, 0, 0, 0, 1]);
        assert_eq!(close_request().as_slice()[..6], [0x23, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn notificacao_decodifica_22_canais() {
        let mut buf = [0u8; 63];
        buf[0] = 0x23;
        buf[3] = 2; // linha 2
        for i in 0..CHANNELS {
            let v = (100 + i) as u16;
            let be = v.to_be_bytes();
            buf[5 + i * 2] = be[0];
            buf[6 + i * 2] = be[1];
        }
        let block = AdcBlock::from_notification(&buf).unwrap();
        assert_eq!(block.row, 2);
        assert_eq!(block.channel(0), Some(100));
        assert_eq!(block.channel(21), Some(121));
        assert_eq!(block.peak(), 121);
        assert!(block.notification);
    }

    #[test]
    fn pacote_de_outro_comando_e_ignorado() {
        let mut buf = [0u8; 63];
        buf[0] = 0x21;
        assert!(AdcBlock::from_notification(&buf).is_none());
    }

    #[test]
    fn pacote_curto_e_ignorado() {
        let mut buf = [0u8; 10];
        buf[0] = 0x23;
        assert!(AdcBlock::from_notification(&buf).is_none());
    }
}
