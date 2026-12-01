//! Teclas bloqueadas na camada Fn — comando `0x0E`.
//!
//! Evidência: `bundle.pretty.js` 108924-108951 (`rlw_fn_lock_diagnostic`).
//! É o único comando RLW cujos bytes de requisição e resposta são montados e
//! interpretados inteiramente no JS do vendor.

use crate::frame::{Command, Error, Packet};
use crate::trigger::MATRIX_COLS;

/// Bytes do bitmap de resposta (uma coluna por byte).
pub const BITMAP_LEN: usize = MATRIX_COLS; // 22
/// Linhas cobertas pelo bitmap (bits 0..5 de cada byte).
pub const BITMAP_ROWS: usize = 6;

/// Pacote de leitura: 63 bytes com apenas `[0] = 0x0E`.
pub fn read_request() -> Packet {
    Packet::new(Command::FnLock, 0)
}

/// Bitmap de teclas bloqueadas na camada Fn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnLockBitmap {
    /// Índices de matriz bloqueados, em ordem crescente.
    pub locked: Vec<u16>,
}

impl FnLockBitmap {
    /// Decodifica o payload da resposta.
    ///
    /// Reproduz 108940-108947: exige `[0]=0x0E`, `[1..4]=0`, `[4]=22` e pelo
    /// menos 27 bytes; cada byte é uma coluna e cada bit 0..5 uma linha, com
    /// `matrixIndex = linha * 22 + coluna`. Bits 6 e 7 precisam estar zerados.
    ///
    /// O campo `locked` sai ordenado, pronto para `binary_search`.
    pub fn decode(packet: &[u8]) -> Result<Self, Error> {
        if packet.len() < 5 {
            return Err(Error::BufferTooShort {
                need: 5,
                got: packet.len(),
            });
        }
        if packet[0] != Command::FnLock as u8 {
            return Err(Error::UnknownCommand(packet[0]));
        }
        if packet[1] != 0 || packet[2] != 0 || packet[3] != 0 {
            return Err(Error::UnknownValue(packet[1]));
        }
        let len = packet[4] as usize;
        if len != BITMAP_LEN {
            return Err(Error::InvalidLength {
                expected: BITMAP_LEN,
                got: len,
            });
        }
        if packet.len() < 5 + BITMAP_LEN {
            return Err(Error::BufferTooShort {
                need: 5 + BITMAP_LEN,
                got: packet.len(),
            });
        }
        let mut locked = Vec::new();
        for column in 0..BITMAP_LEN {
            let byte = packet[5 + column];
            if byte & 0xC0 != 0 {
                return Err(Error::UnknownValue(byte));
            }
            for row in 0..BITMAP_ROWS {
                if byte >> row & 1 == 1 {
                    locked.push((row * MATRIX_COLS + column) as u16);
                }
            }
        }
        locked.sort_unstable();
        Ok(FnLockBitmap { locked })
    }

    /// `true` quando nenhuma tecla está bloqueada.
    pub fn is_empty(&self) -> bool {
        self.locked.is_empty()
    }

    /// Testa um índice de matriz.
    pub fn is_locked(&self, matrix_index: u16) -> bool {
        self.locked.binary_search(&matrix_index).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requisicao_e_63_bytes_com_apenas_o_comando() {
        let p = read_request();
        assert_eq!(p.as_slice()[0], 0x0E);
        assert!(p.as_slice()[1..].iter().all(|&b| b == 0));
        assert_eq!(p.as_slice().len(), 63);
    }

    #[test]
    fn resposta_de_22_colunas_decodifica_bits() {
        let mut buf = [0u8; 63];
        buf[0] = 0x0E;
        buf[4] = 22;
        // coluna 0, linha 0 → índice 0
        buf[5] = 0b0000_0001;
        // coluna 5, linha 1 → índice 22 + 5 = 27
        buf[10] = 0b0000_0010;
        // coluna 21, linha 5 → índice 5 * 22 + 21 = 131
        buf[5 + 21] = 0b0010_0000;
        let bitmap = FnLockBitmap::decode(&buf).unwrap();
        assert_eq!(bitmap.locked, vec![0, 27, 131]);
        assert!(bitmap.is_locked(27));
        assert!(!bitmap.is_locked(28));
    }

    #[test]
    fn resposta_vazia_e_aceita() {
        let mut buf = [0u8; 63];
        buf[0] = 0x0E;
        buf[4] = 22;
        let bitmap = FnLockBitmap::decode(&buf).unwrap();
        assert!(bitmap.is_empty());
    }

    #[test]
    fn comprimento_diferente_de_22_e_rejeitado() {
        let mut buf = [0u8; 63];
        buf[0] = 0x0E;
        buf[4] = 20;
        assert!(FnLockBitmap::decode(&buf).is_err());
    }

    #[test]
    fn bit_fora_da_matriz_e_rejeitado() {
        let mut buf = [0u8; 63];
        buf[0] = 0x0E;
        buf[4] = 22;
        buf[5] = 0b0100_0000; // bit 6
        assert!(FnLockBitmap::decode(&buf).is_err());
    }

    #[test]
    fn eco_de_comando_errado_e_rejeitado() {
        let mut buf = [0u8; 63];
        buf[0] = 0x21;
        buf[4] = 22;
        assert_eq!(FnLockBitmap::decode(&buf), Err(Error::UnknownCommand(0x21)));
    }
}
