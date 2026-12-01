//! Comando `0x19` — macros (10 slots de 256 bytes, 5 páginas de 58 bytes).
//!
//! Evidência: `bundle.pretty.js` linhas 105856-105898 (layout do slot),
//! 105937-105981 (leitura/escrita), 106214-106223 (apagar).

use crate::frame::{Command, Error, Packet, MAX_PAYLOAD};

/// Bit de leitura do sub-comando (`n[1] = 128 | slot`).
pub const SUB_READ: u8 = 0x80;
/// Sub-comando de exclusão (`n[1] = 3`, id da macro em `n[4]`).
pub const SUB_DELETE: u8 = 3;

/// Tamanho do slot de macro na memória do teclado.
pub const SLOT_LEN: usize = 256;
/// Bytes por página de leitura/escrita (fixo no vendor).
pub const PAGE_BYTES: usize = 58;
/// Número de páginas por slot (`Math.ceil(256/58)`, vendor usa 5 fixo).
pub const PAGES: usize = 5;
/// Máximo de passos por macro (`if (t.length > 20) throw`).
pub const MAX_STEPS: usize = 20;
/// Slots de macro endereçáveis (`r < 10` no vendor).
pub const MAX_SLOTS: u8 = 10;

/// Byte 1 = 0 — `REPEAT` (toca uma vez).
pub const PLAY_MODE_ONCE: u8 = 0;
/// Byte 1 = 1 — `REPEAT` com contagem (usa `loopCount`).
pub const PLAY_MODE_COUNT: u8 = 1;
/// Byte 1 = 2 — `ALWAYS`.
pub const PLAY_MODE_ALWAYS: u8 = 2;
/// Byte 1 = 3 — `RELEASE` (solta para tocar).
pub const PLAY_MODE_RELEASE: u8 = 3;

/// Um passo de macro (4 bytes no slot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroStep {
    /// Código da tecla/botão (byte 0 do passo).
    pub code: u8,
    /// Tipo de ação: 0 = teclado, 1 = mouse (nibble baixo do byte 1).
    pub step_type: u8,
    /// 1 = press, 0 = release (nibble alto do byte 1).
    pub state: u8,
    /// Intervalo em ms (10 bits, big-endian nos bytes 2..4 do passo).
    pub interval: u16,
}

/// Slot de macro completo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroSlot {
    /// Identificador lógico da macro (0..=127), byte 0.
    pub macro_index: u8,
    /// Byte 1: modo de reprodução.
    pub play_mode: u8,
    /// Bytes 4..6: contagem de repetições (big-endian, 0 vira 1).
    pub loop_count: u16,
    /// Passos (máx. 20).
    pub steps: Vec<MacroStep>,
}

impl MacroSlot {
    /// Decodifica um slot de 256 bytes.
    ///
    /// Reproduz a função `VL` do vendor (105856-105879): retorna `None` quando
    /// o slot está vazio (`byte3 == 0`), marcado como inválido (`255`) ou com
    /// contagem de bytes que não é múltiplo de 4 / acima de 248.
    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < SLOT_LEN {
            return None;
        }
        let byte3 = buf[3];
        if byte3 == 0 || byte3 == 255 {
            return None;
        }
        if !byte3.is_multiple_of(4) || byte3 > 248 {
            return None;
        }
        let count = (byte3 / 4) as usize;
        let mut steps = Vec::with_capacity(count);
        for index in 0..count {
            let base = 8 + index * 4;
            let packed = buf[base + 1];
            steps.push(MacroStep {
                code: buf[base],
                step_type: packed & 0x0F,
                state: (packed >> 4) & 0x0F,
                interval: u16::from_be_bytes([buf[base + 2], buf[base + 3]]),
            });
        }
        Some(MacroSlot {
            macro_index: buf[0] & 0x7F,
            play_mode: buf[1],
            loop_count: u16::from_be_bytes([buf[4], buf[5]]),
            steps,
        })
    }

    /// Codifica o slot nos 256 bytes de memória.
    ///
    /// Reproduz a função `HL` do vendor (105881-105898): `byte3 = passos * 4`,
    /// `loopCount` mínimo 1, e o intervalo do último passo é gravado como 0.
    pub fn encode(&self) -> Result<[u8; SLOT_LEN], Error> {
        if self.steps.len() > MAX_STEPS {
            return Err(Error::TooManySteps {
                max: MAX_STEPS,
                got: self.steps.len(),
            });
        }
        let mut out = [0u8; SLOT_LEN];
        if self.steps.is_empty() {
            return Ok(out);
        }
        out[0] = self.macro_index & 0x7F;
        out[1] = self.play_mode;
        out[3] = (self.steps.len() * 4) as u8;
        let loop_count = if self.loop_count == 0 {
            1
        } else {
            self.loop_count
        };
        let be = loop_count.to_be_bytes();
        out[4] = be[0];
        out[5] = be[1];
        for (index, step) in self.steps.iter().enumerate() {
            let base = 8 + index * 4;
            let interval = if index == self.steps.len() - 1 {
                0
            } else {
                step.interval
            };
            out[base] = step.code;
            out[base + 1] = ((step.state & 0x0F) << 4) | (step.step_type & 0x0F);
            let ib = interval.to_be_bytes();
            out[base + 2] = ib[0];
            out[base + 3] = ib[1];
        }
        Ok(out)
    }

    /// Pacote de leitura de um slot (`n[0]=25, n[1]=128|slot`).
    pub fn read_request(slot: u8) -> Result<Packet, Error> {
        if slot >= MAX_SLOTS {
            return Err(Error::SlotOutOfRange {
                got: slot,
                max: MAX_SLOTS - 1,
            });
        }
        Ok(Packet::new(Command::Macro, SUB_READ | slot))
    }

    /// Pacotes de escrita do slot inteiro (5 páginas de 58 bytes).
    pub fn write_packets(&self, slot: u8) -> Result<Vec<Packet>, Error> {
        if slot >= MAX_SLOTS {
            return Err(Error::SlotOutOfRange {
                got: slot,
                max: MAX_SLOTS - 1,
            });
        }
        let data = self.encode()?;
        Ok(write_packets_raw(slot, &data))
    }

    /// Pacote de exclusão (`n[1]=3`, `n[4]=macro_id`) — sem payload.
    pub fn delete_request(macro_id: u8) -> Packet {
        let mut p = Packet::new(Command::Macro, SUB_DELETE);
        p.bytes_mut()[4] = macro_id;
        p
    }
}

/// Monta os 5 pacotes de escrita a partir dos 256 bytes crus.
///
/// Reproduz 105967-105979: página em `[2..4]`, comprimento em `[4]` e dados em
/// `[5..]`, com a última página truncada em 256 bytes.
pub fn write_packets_raw(slot: u8, data: &[u8; SLOT_LEN]) -> Vec<Packet> {
    let mut packets = Vec::with_capacity(PAGES);
    for page in 0..PAGES {
        let mut p = Packet::new(Command::Macro, slot);
        p.set_page(page as u16);
        let start = page * PAGE_BYTES;
        let end = core::cmp::min(start + PAGE_BYTES, SLOT_LEN);
        let chunk = &data[start..end];
        let mut len = chunk.len();
        if len > MAX_PAYLOAD {
            len = MAX_PAYLOAD;
        }
        p.write_payload(&chunk[..len]).expect("chunk cabe em 58 bytes");
        packets.push(p);
    }
    packets
}

/// Junta as páginas lidas de volta nos 256 bytes do slot.
///
/// Reproduz 105954-105961: `offset = página * 58`, `len = [4]`, dados em `[5..]`.
#[derive(Debug, Clone)]
pub struct SlotAssembler {
    data: [u8; SLOT_LEN],
    any: bool,
}

impl Default for SlotAssembler {
    fn default() -> Self {
        SlotAssembler {
            data: [0u8; SLOT_LEN],
            any: false,
        }
    }
}

impl SlotAssembler {
    /// Cria um acumulador vazio.
    pub fn new() -> Self {
        Self::default()
    }

    /// Absorve uma resposta de leitura. Retorna `false` para página fora de 0..=4.
    pub fn push(&mut self, packet: &[u8]) -> bool {
        if packet.len() < 5 {
            return false;
        }
        let page = u16::from_be_bytes([packet[2], packet[3]]) as usize;
        if page >= PAGES {
            return false;
        }
        let len = packet[4] as usize;
        if len == 0 {
            return true;
        }
        let offset = page * PAGE_BYTES;
        for i in 0..len {
            let src = 5 + i;
            if src >= packet.len() {
                break;
            }
            if offset + i < SLOT_LEN {
                self.data[offset + i] = packet[src];
                self.any = true;
            }
        }
        true
    }

    /// `true` quando alguma página trouxe dados.
    pub fn has_data(&self) -> bool {
        self.any
    }

    /// Slot decodificado, se houver dados.
    pub fn finish(&self) -> Option<MacroSlot> {
        if !self.any {
            return None;
        }
        MacroSlot::decode(&self.data)
    }

    /// Bytes crus acumulados.
    pub fn raw(&self) -> &[u8; SLOT_LEN] {
        &self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture derivada de `HL` (105881-105898) com 2 passos.
    fn fixture_slot() -> [u8; SLOT_LEN] {
        let mut buf = [0u8; SLOT_LEN];
        buf[0] = 5; // macroIndex
        buf[1] = 2; // playMode ALWAYS
        buf[3] = 8; // 2 passos * 4
        buf[4] = 0;
        buf[5] = 3; // loopCount
        // passo 0: code=4 (A), type=0, state=1, interval=100
        buf[8] = 4;
        buf[9] = 1 << 4;
        buf[10] = 0;
        buf[11] = 100;
        // passo 1: code=5 (B), type=0, state=0, interval=0 (último)
        buf[12] = 5;
        buf[13] = 0;
        buf[14] = 0;
        buf[15] = 0;
        buf
    }

    #[test]
    fn decodifica_slot_do_vendor() {
        let slot = MacroSlot::decode(&fixture_slot()).unwrap();
        assert_eq!(slot.macro_index, 5);
        assert_eq!(slot.play_mode, PLAY_MODE_ALWAYS);
        assert_eq!(slot.loop_count, 3);
        assert_eq!(slot.steps.len(), 2);
        assert_eq!(
            slot.steps[0],
            MacroStep {
                code: 4,
                step_type: 0,
                state: 1,
                interval: 100
            }
        );
        assert_eq!(slot.steps[1].code, 5);
        assert_eq!(slot.steps[1].state, 0);
    }

    #[test]
    fn slot_vazio_e_invalido() {
        assert!(MacroSlot::decode(&[0u8; SLOT_LEN]).is_none());
        let mut marcado = [0u8; SLOT_LEN];
        marcado[3] = 255;
        assert!(MacroSlot::decode(&marcado).is_none());
        let mut torto = [0u8; SLOT_LEN];
        torto[3] = 6; // não múltiplo de 4
        assert!(MacroSlot::decode(&torto).is_none());
    }

    #[test]
    fn encode_reproduz_os_bytes_do_vendor() {
        let slot = MacroSlot {
            macro_index: 5,
            play_mode: PLAY_MODE_ALWAYS,
            loop_count: 3,
            steps: vec![
                MacroStep {
                    code: 4,
                    step_type: 0,
                    state: 1,
                    interval: 100,
                },
                MacroStep {
                    code: 5,
                    step_type: 0,
                    state: 0,
                    interval: 0,
                },
            ],
        };
        assert_eq!(slot.encode().unwrap(), fixture_slot());
    }

    #[test]
    fn round_trip_encode_decode() {
        let slot = MacroSlot {
            macro_index: 9,
            play_mode: PLAY_MODE_COUNT,
            loop_count: 300,
            steps: vec![MacroStep {
                code: 0x04,
                step_type: 0,
                state: 1,
                interval: 0,
            }],
        };
        let bytes = slot.encode().unwrap();
        assert_eq!(MacroSlot::decode(&bytes).unwrap(), slot);
    }

    #[test]
    fn leitura_pede_slot_com_bit7() {
        let p = MacroSlot::read_request(3).unwrap();
        assert_eq!(p.as_slice()[..2], [0x19, 0x83]);
        assert!(MacroSlot::read_request(10).is_err());
    }

    #[test]
    fn escrita_gera_cinco_paginas_com_a_ultima_curta() {
        let slot = MacroSlot {
            macro_index: 1,
            play_mode: PLAY_MODE_ONCE,
            loop_count: 1,
            steps: vec![MacroStep {
                code: 4,
                step_type: 0,
                state: 1,
                interval: 0,
            }],
        };
        let packets = slot.write_packets(2).unwrap();
        assert_eq!(packets.len(), 5);
        assert_eq!(packets[0].as_slice()[0], 0x19);
        assert_eq!(packets[0].as_slice()[1], 2);
        assert_eq!(packets[0].page(), 0);
        assert_eq!(packets[0].len(), 58);
        assert_eq!(packets[4].page(), 4);
        assert_eq!(packets[4].len(), 24); // 256 - 232
        assert_eq!(packets[4].as_slice()[2..4], [0, 4]);
    }

    #[test]
    fn assembleia_de_paginas_bate_com_o_slot_original() {
        let original = fixture_slot();
        let packets = write_packets_raw(0, &original);
        let mut assembler = SlotAssembler::new();
        for p in &packets {
            assert!(assembler.push(p.as_slice()));
        }
        assert_eq!(assembler.raw(), &original);
        assert!(assembler.has_data());
        let slot = assembler.finish().unwrap();
        assert_eq!(slot.steps.len(), 2);
    }

    #[test]
    fn delete_usa_byte4_como_id() {
        let p = MacroSlot::delete_request(7);
        assert_eq!(p.as_slice()[..2], [0x19, 0x03]);
        assert_eq!(p.as_slice()[4], 7);
    }

    #[test]
    fn passos_demais_e_rejeitado() {
        let slot = MacroSlot {
            macro_index: 0,
            play_mode: 0,
            loop_count: 1,
            steps: vec![
                MacroStep {
                    code: 0,
                    step_type: 0,
                    state: 0,
                    interval: 0
                };
                MAX_STEPS + 1
            ],
        };
        assert!(matches!(slot.encode(), Err(Error::TooManySteps { .. })));
    }
}
