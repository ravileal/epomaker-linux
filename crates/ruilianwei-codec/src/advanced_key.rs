//! Teclas avançadas — comando `0x22`, 40 slots de 50 bytes.
//!
//! Evidência: `bundle.pretty.js` 106912-107047 (leitura/decodificação/escrita),
//! 106854-106886 (tabelas de tipo) e 107385-107387 (códigos `code1` que ligam
//! uma tecla física a um slot: 23 = avançada, 16 = macro, 19 = combinação).

use crate::frame::{Command, Error, Packet};

/// Bit de leitura do sub-comando (`n[1] = 128`).
pub const SUB_READ: u8 = 128;
/// Quantidade de slots (`Array.from({length: 40})`).
pub const SLOTS: u8 = 40;
/// Comprimento declarado no campo `[4]` (`$L = 50`).
pub const SLOT_LEN: u8 = 50;

/// `code1` que marca uma tecla física como "tecla avançada".
pub const CODE1_ADVANCED_KEY: u8 = 23;
/// `code1` que marca uma tecla física como macro.
pub const CODE1_MACRO: u8 = 16;
/// `code1` que marca uma tecla física como combinação de até 3 teclas.
pub const CODE1_COMBINATION: u8 = 19;

/// Tipo do slot (`cR` em 106854-106861).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotType {
    /// Slot vazio.
    Empty = 0,
    /// Dynamic Key Stroke.
    Dks = 1,
    /// Mod-Tap.
    Mt = 2,
    /// Toggle.
    Tgl = 3,
    /// Rapid Strike / SOCD-style pareamento de duas teclas.
    Rs = 4,
    /// RKRT — existe no enum mas o vendor não implementa (`uR` só mapeia 1..4).
    Rkrt = 5,
}

impl SlotType {
    /// Converte o byte `[5]`/`payload[0]` no enum.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(SlotType::Empty),
            1 => Some(SlotType::Dks),
            2 => Some(SlotType::Mt),
            3 => Some(SlotType::Tgl),
            4 => Some(SlotType::Rs),
            5 => Some(SlotType::Rkrt),
            _ => None,
        }
    }
}

/// Um slot de tecla avançada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvancedSlot {
    /// Índice do slot (0..39).
    pub index: u8,
    /// Tipo do slot.
    pub type_code: u8,
    /// Até 4 "ações" de 4 bytes `[code1, code2, code3, code4]`.
    pub keys: [[u8; 4]; 4],
    /// DKS: 4 pontos de curso (décimos de mm).
    pub travel_points: [u8; 4],
    /// DKS: 16 bytes de estado dos 4 estágios.
    pub steps: [u8; 16],
    /// MT: tempo de hold em décimos (default 20).
    pub duration: u8,
    /// RS: posições `[linha, coluna]` das duas teclas pareadas.
    pub positions: [[u8; 2]; 2],
}

impl AdvancedSlot {
    /// Slot vazio com o índice pedido.
    pub const fn empty(index: u8) -> Self {
        AdvancedSlot {
            index,
            type_code: SlotType::Empty as u8,
            keys: [[0; 4]; 4],
            travel_points: [0; 4],
            steps: [0; 16],
            duration: 20,
            positions: [[0; 2]; 2],
        }
    }

    /// Tipo do slot.
    pub fn slot_type(&self) -> Option<SlotType> {
        SlotType::from_u8(self.type_code)
    }

    /// `true` quando o slot está vazio.
    pub fn is_empty(&self) -> bool {
        self.type_code == 0
    }

    /// Pacote de leitura da tabela inteira (`[0]=0x22, [1]=128`).
    pub fn read_request() -> Packet {
        Packet::new(Command::AdvancedKey, SUB_READ)
    }

    /// Decodifica um slot a partir do payload da resposta.
    ///
    /// O payload começa em `[5]`, então `payload[0]` = tipo, e os campos
    /// seguem o mesmo deslocamento absoluto usado em `decodeSlot`
    /// (106963-106994) menos 5.
    pub fn decode(payload: &[u8]) -> Result<Self, Error> {
        if payload.len() < 13 {
            return Err(Error::BufferTooShort {
                need: 13,
                got: payload.len(),
            });
        }
        let type_code = payload[0];
        let mut slot = AdvancedSlot::empty(0);
        slot.type_code = type_code;
        // Troca os bytes 1 e 2 quando o primeiro byte é 18 (mouse).
        let read_key = |base: usize, buf: &[u8]| -> [u8; 4] {
            let a = buf[base];
            let b = buf[base + 1];
            let c = buf[base + 2];
            let d = buf[base + 3];
            if a == 18 {
                [a, c, b, d]
            } else {
                [a, b, c, d]
            }
        };
        match SlotType::from_u8(type_code) {
            Some(SlotType::Dks) => {
                if payload.len() < 37 {
                    return Err(Error::BufferTooShort {
                        need: 37,
                        got: payload.len(),
                    });
                }
                slot.travel_points.copy_from_slice(&payload[1..5]);
                for t in 0..4 {
                    slot.keys[t] = read_key(5 + t * 8, payload);
                    slot.steps[t * 4..t * 4 + 4]
                        .copy_from_slice(&payload[9 + t * 8..9 + t * 8 + 4]);
                }
            }
            Some(SlotType::Mt) => {
                slot.keys[1] = read_key(1, payload);
                slot.keys[0] = read_key(5, payload);
                slot.duration = payload[9];
            }
            Some(SlotType::Tgl) => {
                slot.keys[0] = read_key(1, payload);
            }
            Some(SlotType::Rs) => {
                if payload.len() < 13 {
                    return Err(Error::BufferTooShort {
                        need: 13,
                        got: payload.len(),
                    });
                }
                slot.keys[0] = read_key(1, payload);
                slot.positions[0] = [payload[5], payload[6]];
                slot.keys[1] = read_key(7, payload);
                slot.positions[1] = [payload[11], payload[12]];
            }
            Some(SlotType::Empty) | Some(SlotType::Rkrt) => {}
            None => return Err(Error::UnknownKeyType(type_code)),
        }
        Ok(slot)
    }

    /// Monta o pacote de escrita deste slot (`buildSlotTask`, 107008-107046).
    pub fn encode(&self) -> Result<Packet, Error> {
        let index = self.index;
        if index >= SLOTS {
            return Err(Error::SlotOutOfRange {
                got: index,
                max: SLOTS - 1,
            });
        }
        let mut p = Packet::new(Command::AdvancedKey, index);
        p.set_page(0);
        p.bytes_mut()[4] = SLOT_LEN;
        p.bytes_mut()[5] = self.type_code;

        let write_key = |packet: &mut Packet, base: usize, key: [u8; 4]| {
            let out = if key[0] == 18 {
                [key[0], key[2], key[1], key[3]]
            } else {
                key
            };
            packet.bytes_mut()[base..base + 4].copy_from_slice(&out);
        };

        match SlotType::from_u8(self.type_code) {
            Some(SlotType::Dks) => {
                p.bytes_mut()[6..10].copy_from_slice(&self.travel_points);
                for t in 0..4 {
                    write_key(&mut p, 10 + t * 8, self.keys[t]);
                    p.bytes_mut()[14 + t * 8..14 + t * 8 + 4]
                        .copy_from_slice(&self.steps[t * 4..t * 4 + 4]);
                }
            }
            Some(SlotType::Mt) => {
                write_key(&mut p, 6, self.keys[1]);
                write_key(&mut p, 10, self.keys[0]);
                p.bytes_mut()[14] = if self.duration == 0 { 20 } else { self.duration };
            }
            Some(SlotType::Tgl) => {
                write_key(&mut p, 6, self.keys[0]);
            }
            Some(SlotType::Rs) => {
                write_key(&mut p, 6, self.keys[0]);
                p.bytes_mut()[10] = self.positions[0][0];
                p.bytes_mut()[11] = self.positions[0][1];
                write_key(&mut p, 12, self.keys[1]);
                p.bytes_mut()[16] = self.positions[1][0];
                p.bytes_mut()[17] = self.positions[1][1];
            }
            Some(SlotType::Empty) | Some(SlotType::Rkrt) => {}
            None => return Err(Error::UnknownKeyType(self.type_code)),
        }
        Ok(p)
    }

    /// Converte um índice na matriz em posição `[linha, coluna]` (RS).
    pub const fn position_of(matrix_index: u16) -> [u8; 2] {
        [
            (matrix_index as usize / crate::trigger::MATRIX_COLS) as u8,
            (matrix_index as usize % crate::trigger::MATRIX_COLS) as u8,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leitura_e_0x22_0x80() {
        let p = AdvancedSlot::read_request();
        assert_eq!(p.as_slice()[..3], [0x22, 0x80, 0x00]);
    }

    #[test]
    fn dks_escreve_pontos_acoes_e_estados() {
        let mut slot = AdvancedSlot::empty(3);
        slot.type_code = SlotType::Dks as u8;
        slot.travel_points = [5, 12, 20, 30];
        slot.keys = [
            [4, 0, 0, 0],
            [5, 1, 0, 0],
            [55, 0, 0, 0],
            [0, 0, 0, 0],
        ];
        slot.steps = [1, 0, 1, 0, 0, 1, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0];
        let p = slot.encode().unwrap();
        let b = p.as_slice();
        assert_eq!(b[..6], [0x22, 3, 0, 0, 50, 1]);
        assert_eq!(b[6..10], [5, 12, 20, 30]);
        assert_eq!(b[10..14], [4, 0, 0, 0]);
        assert_eq!(b[14..18], [1, 0, 1, 0]);
        assert_eq!(b[18..22], [5, 1, 0, 0]);
        assert_eq!(b[22..26], [0, 1, 0, 1]);
    }

    #[test]
    fn mt_escreve_hold_em_6_e_click_em_10() {
        let mut slot = AdvancedSlot::empty(1);
        slot.type_code = SlotType::Mt as u8;
        slot.keys[1] = [4, 0, 0, 0]; // hold
        slot.keys[0] = [5, 0, 0, 0]; // click
        slot.duration = 25;
        let p = slot.encode().unwrap();
        assert_eq!(p.as_slice()[6..10], [4, 0, 0, 0]);
        assert_eq!(p.as_slice()[10..14], [5, 0, 0, 0]);
        assert_eq!(p.as_slice()[14], 25);
    }

    #[test]
    fn rs_escreve_posicoes_e_as_duas_teclas() {
        let mut slot = AdvancedSlot::empty(2);
        slot.type_code = SlotType::Rs as u8;
        slot.keys[0] = [4, 0, 0, 0];
        slot.keys[1] = [5, 0, 0, 0];
        slot.positions = [[0, 5], [1, 22 % 22]];
        let p = slot.encode().unwrap();
        assert_eq!(p.as_slice()[6..10], [4, 0, 0, 0]);
        assert_eq!(p.as_slice()[10], 0);
        assert_eq!(p.as_slice()[11], 5);
        assert_eq!(p.as_slice()[12..16], [5, 0, 0, 0]);
        assert_eq!(p.as_slice()[16], 1);
        assert_eq!(p.as_slice()[17], 0);
    }

    #[test]
    fn decode_round_trip_dks() {
        let mut slot = AdvancedSlot::empty(4);
        slot.type_code = SlotType::Dks as u8;
        slot.travel_points = [3, 9, 18, 32];
        slot.keys = [
            [4, 0, 0, 0],
            [5, 2, 0, 0],
            [55, 0, 0, 0],
            [0, 0, 0, 0],
        ];
        slot.steps = [1, 1, 0, 0, 0, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0, 0];
        let packet = slot.encode().unwrap();
        let payload: Vec<u8> = packet.as_slice()[5..].to_vec();
        let decoded = AdvancedSlot::decode(&payload).unwrap();
        assert_eq!(decoded.type_code, slot.type_code);
        assert_eq!(decoded.travel_points, slot.travel_points);
        assert_eq!(decoded.keys, slot.keys);
        assert_eq!(decoded.steps, slot.steps);
    }

    #[test]
    fn decode_round_trip_mt_tgl_rs() {
        for type_code in [SlotType::Mt as u8, SlotType::Tgl as u8, SlotType::Rs as u8] {
            let mut slot = AdvancedSlot::empty(7);
            slot.type_code = type_code;
            slot.keys[0] = [4, 1, 2, 3];
            slot.keys[1] = [5, 4, 5, 6];
            slot.duration = 30;
            slot.positions = [[0, 1], [2, 3]];
            let packet = slot.encode().unwrap();
            let payload: Vec<u8> = packet.as_slice()[5..].to_vec();
            let decoded = AdvancedSlot::decode(&payload).unwrap();
            assert_eq!(decoded.type_code, type_code);
            if type_code == SlotType::Rs as u8 {
                assert_eq!(decoded.keys[0], slot.keys[0]);
                assert_eq!(decoded.keys[1], slot.keys[1]);
                assert_eq!(decoded.positions, slot.positions);
            }
            if type_code == SlotType::Mt as u8 {
                assert_eq!(decoded.keys[0], slot.keys[0]);
                assert_eq!(decoded.keys[1], slot.keys[1]);
                assert_eq!(decoded.duration, 30);
            }
        }
    }

    #[test]
    fn cauda_de_mouse_troca_os_bytes_1_e_2() {
        // key[0] == 18 → o vendor grava [18, key[2], key[1], key[3]]
        let mut slot = AdvancedSlot::empty(0);
        slot.type_code = SlotType::Tgl as u8;
        slot.keys[0] = [18, 0x11, 0x22, 0x33];
        let p = slot.encode().unwrap();
        assert_eq!(p.as_slice()[6..10], [18, 0x22, 0x11, 0x33]);
        let payload: Vec<u8> = p.as_slice()[5..].to_vec();
        let decoded = AdvancedSlot::decode(&payload).unwrap();
        assert_eq!(decoded.keys[0], [18, 0x11, 0x22, 0x33]);
    }

    #[test]
    fn slot_vazio_so_marca_tipo() {
        let slot = AdvancedSlot::empty(9);
        let p = slot.encode().unwrap();
        assert_eq!(p.as_slice()[..6], [0x22, 9, 0, 0, 50, 0]);
        assert!(p.as_slice()[6..].iter().all(|&b| b == 0));
    }

    #[test]
    fn indice_acima_de_39_e_rejeitado() {
        let mut slot = AdvancedSlot::empty(39);
        assert!(slot.encode().is_ok());
        slot.index = 40;
        assert!(matches!(slot.encode(), Err(Error::SlotOutOfRange { .. })));
    }

    #[test]
    fn posicao_usa_estride_22() {
        assert_eq!(AdvancedSlot::position_of(0), [0, 0]);
        assert_eq!(AdvancedSlot::position_of(25), [1, 3]);
        assert_eq!(AdvancedSlot::position_of(124), [5, 14]);
    }
}
