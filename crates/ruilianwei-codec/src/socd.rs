//! SOCD — comando `0x24`, 20 slots (2 páginas de 10 slots × 4 bytes).
//!
//! Evidência: `bundle.pretty.js` 107048-107155. Sub-comandos (variáveis
//! `rR`/`iR`/`aR`/`oR` em 106848-106852): 0 = escrita, 1 = leitura,
//! 2 = leitura do power, 3 = escrita do power.

use crate::frame::{Command, Error, Packet};

/// Sub-comando de escrita de página (`rR`).
pub const SUB_WRITE: u8 = 0;
/// Sub-comando de leitura (`iR`).
pub const SUB_READ: u8 = 1;
/// Sub-comando de leitura do power (`aR`).
pub const SUB_POWER_READ: u8 = 2;
/// Sub-comando de escrita do power (`oR`).
pub const SUB_POWER_WRITE: u8 = 3;

/// Slots por página (`eR = 10`).
pub const PAGE_SLOTS: usize = 10;
/// Bytes por página (`nR = 40`, 10 × 4).
pub const PAGE_BYTES: usize = 40;
/// Total de slots (`i >= 20` corta).
pub const SLOTS: usize = 20;
/// Bytes por slot.
pub const SLOT_BYTES: usize = 4;

/// Marca de slot vazio (`sR = [7, 255, 255, 255]`).
pub const EMPTY_SLOT: [u8; 4] = [7, 255, 255, 255];

/// Um slot de SOCD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SocdSlot {
    /// Índice global (0..19).
    pub index: u8,
    /// `1` = ativo; `0` ou a marca de vazio = livre.
    pub state: u8,
    /// Modelo do SOCD (0..3), traduzido por `dR`/`fR`.
    pub model: u8,
    /// Primeira tecla do par.
    pub key_code1: u8,
    /// Segunda tecla do par.
    pub key_code2: u8,
}

impl SocdSlot {
    /// Slot vazio com o índice pedido.
    pub const fn empty(index: u8) -> Self {
        SocdSlot {
            index,
            state: EMPTY_SLOT[0],
            model: EMPTY_SLOT[1],
            key_code1: EMPTY_SLOT[2],
            key_code2: EMPTY_SLOT[3],
        }
    }

    /// `true` quando o slot não representa um par utilizável.
    pub fn is_empty(&self) -> bool {
        (self.state == EMPTY_SLOT[0]
            && self.model == EMPTY_SLOT[1]
            && self.key_code1 == EMPTY_SLOT[2]
            && self.key_code2 == EMPTY_SLOT[3])
            || self.state == 0
            || (self.key_code1 == 0 || self.key_code1 == 255)
                && (self.key_code2 == 0 || self.key_code2 == 255)
    }

    /// Bytes gravados no firmware (o estado é forçado a 1 quando ativo).
    pub fn to_bytes(&self) -> [u8; SLOT_BYTES] {
        if self.is_empty() {
            EMPTY_SLOT
        } else {
            [1, self.model, self.key_code1, self.key_code2]
        }
    }
}

/// Pacote de leitura dos 20 slots (`[1]=1`).
pub fn read_request() -> Packet {
    Packet::new(Command::Socd, SUB_READ)
}

/// Pacote de escrita de uma página (`[1]=0, [2..4]=página, [4]=40`).
pub fn write_page(page: u16, slots: &[SocdSlot; PAGE_SLOTS]) -> Packet {
    let mut p = Packet::new(Command::Socd, SUB_WRITE);
    p.set_page(page);
    p.bytes_mut()[4] = PAGE_BYTES as u8;
    for (i, slot) in slots.iter().enumerate() {
        let offset = 5 + i * SLOT_BYTES;
        p.bytes_mut()[offset..offset + SLOT_BYTES].copy_from_slice(&slot.to_bytes());
    }
    p
}

/// Pacote de leitura do power do SOCD (`[1]=2`).
pub fn power_read_request() -> Packet {
    Packet::new(Command::Socd, SUB_POWER_READ)
}

/// Pacote de escrita do power do SOCD (`[1]=3, [2]=1, [3]=0/1`).
pub fn power_write_request(enabled: bool) -> Packet {
    let mut p = Packet::new(Command::Socd, SUB_POWER_WRITE);
    p.set_page(1);
    p.bytes_mut()[3] = if enabled { 1 } else { 0 };
    p
}

/// Decodifica o power a partir do payload (`[5] == 1`).
pub fn decode_power(payload: &[u8]) -> Result<bool, Error> {
    if payload.is_empty() {
        return Err(Error::BufferTooShort { need: 1, got: 0 });
    }
    Ok(payload[0] == 1)
}

/// Decodifica uma página de 40 bytes em 10 slots, começando em `first_index`.
///
/// O vendor só tem duas páginas: `writeSocdSlots` percorre
/// `Math.ceil(20 / eR)` = 2 páginas e `readSocdSlots` calcula
/// `i = n * eR + e` e **descarta** todo `i >= 20` (`bundle.pretty.js`
/// 107065-107075; `eR = 10`, `n = (e[2] << 8) | e[3]`). Uma página fora de
/// 0..=1 não existe no protocolo; aceitá-la e truncar `page * 10 + i` para
/// `u8` gerava índices duplicados (300 * 10 = 3000 → 184..193). Recusar é a
/// tradução fiel do descarte do vendor.
pub fn decode_page(page: u16, payload: &[u8]) -> Result<[SocdSlot; PAGE_SLOTS], Error> {
    let max_page = (SLOTS / PAGE_SLOTS - 1) as u16;
    if page > max_page {
        return Err(Error::PageOutOfRange {
            got: page,
            max: max_page,
        });
    }
    if payload.len() < PAGE_BYTES {
        return Err(Error::BufferTooShort {
            need: PAGE_BYTES,
            got: payload.len(),
        });
    }
    let mut out = [SocdSlot::empty(0); PAGE_SLOTS];
    for (i, slot) in out.iter_mut().enumerate() {
        let base = i * SLOT_BYTES;
        let index = page as usize * PAGE_SLOTS + i;
        *slot = SocdSlot {
            index: index as u8,
            state: payload[base],
            model: payload[base + 1],
            key_code1: payload[base + 2],
            key_code2: payload[base + 3],
        };
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leitura_e_0x24_0x01() {
        let p = read_request();
        assert_eq!(p.as_slice()[..2], [0x24, 0x01]);
    }

    #[test]
    fn escrita_de_pagina_usa_40_bytes_a_partir_de_5() {
        let mut slots = [SocdSlot::empty(0); PAGE_SLOTS];
        slots[0] = SocdSlot {
            index: 0,
            state: 1,
            model: 2,
            key_code1: 4,
            key_code2: 5,
        };
        let p = write_page(0, &slots);
        assert_eq!(p.as_slice()[..5], [0x24, 0x00, 0x00, 0x00, 40]);
        assert_eq!(p.as_slice()[5..9], [1, 2, 4, 5]);
        // slot 1 vazio → marca 7,255,255,255
        assert_eq!(p.as_slice()[9..13], [7, 255, 255, 255]);
        assert_eq!(p.as_slice()[44], 255);
    }

    #[test]
    fn segunda_pagina_vai_em_2_3() {
        let slots = [SocdSlot::empty(0); PAGE_SLOTS];
        let p = write_page(1, &slots);
        assert_eq!(p.as_slice()[2..4], [0, 1]);
    }

    #[test]
    fn power_le_e_escreve() {
        assert_eq!(power_read_request().as_slice()[..2], [0x24, 0x02]);
        let on = power_write_request(true);
        assert_eq!(on.as_slice()[..4], [0x24, 0x03, 0x00, 0x01]);
        let off = power_write_request(false);
        assert_eq!(off.as_slice()[..4], [0x24, 0x03, 0x00, 0x00]);
        assert!(decode_power(&[1]).unwrap());
        assert!(!decode_power(&[0]).unwrap());
    }

    #[test]
    fn pagina_fora_de_0_e_1_e_recusada() {
        // O vendor só escreve ceil(20/10) = 2 páginas e descarta i >= 20.
        // Página 300 antes truncava 3000 + i para u8 e duplicava índices.
        let payload = [0u8; PAGE_BYTES];
        assert_eq!(
            decode_page(2, &payload).unwrap_err(),
            Error::PageOutOfRange { got: 2, max: 1 }
        );
        assert_eq!(
            decode_page(300, &payload).unwrap_err(),
            Error::PageOutOfRange {
                got: 300,
                max: 1
            }
        );
        assert!(decode_page(0, &payload).is_ok());
        assert!(decode_page(1, &payload).is_ok());
        // Os 20 índices são únicos entre as duas páginas válidas.
        let mut seen = Vec::new();
        for page in 0..=1 {
            for slot in decode_page(page, &payload).unwrap() {
                seen.push(slot.index);
            }
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..20).collect::<Vec<u8>>());
    }

    #[test]
    fn decode_page_round_trip() {
        let mut slots = [SocdSlot::empty(0); PAGE_SLOTS];
        slots[3] = SocdSlot {
            index: 0,
            state: 1,
            model: 1,
            key_code1: 80,
            key_code2: 79,
        };
        let p = write_page(1, &slots);
        let payload = &p.as_slice()[5..5 + PAGE_BYTES];
        let decoded = decode_page(1, payload).unwrap();
        assert_eq!(decoded[3].index, 13);
        assert_eq!(decoded[3].state, 1);
        assert_eq!(decoded[3].model, 1);
        assert_eq!(decoded[3].key_code1, 80);
        assert_eq!(decoded[3].key_code2, 79);
        assert!(decoded[0].is_empty());
        assert!(decoded[9].is_empty());
    }

    #[test]
    fn estado_zero_conta_como_vazio() {
        let slot = SocdSlot {
            index: 0,
            state: 0,
            model: 1,
            key_code1: 4,
            key_code2: 5,
        };
        assert!(slot.is_empty());
        assert_eq!(slot.to_bytes(), EMPTY_SLOT);
    }
}
