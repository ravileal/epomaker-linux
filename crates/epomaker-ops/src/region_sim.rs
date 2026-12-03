//! Dublês de teste para o caminho por região.
//!
//! Dois backends:
//!
//! * [`RegionSim`] — estado opaco por região, para VIA e 睿联威 (e para qualquer
//!   família): guarda os bytes exatamente como o backup os vê e injeta falhas
//!   de leitura/escrita por região.
//! * [`SimulatedKeyboard`] — o dublê ROYUAN já existente ganha o mesmo trait,
//!   então o keymap realmente passa por páginas e slots, não por um blob.

use std::collections::{BTreeMap, VecDeque};

use royuan_codec::{Family, LayerKind, LedFlags, LedParam, Rgb, Speed};

use crate::error::OpError;
use crate::keyboard::{page_count, page_len, Keyboard, Page, Slot};
use crate::region::{
    BoardFamily, RegionBackend, RegionBackup, RegionDump, RegionKind, RegionStatus, IDENTITY_BYTES,
};
use crate::sim::SimulatedKeyboard;

/// Falha injetada no backend de regiões.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RegionFault {
    /// A próxima leitura desta região volta um byte menor.
    ShortRead(RegionKind),
    /// A próxima leitura desta região falha.
    ReadError(RegionKind),
    /// A próxima escrita desta região é aceita e não muda nada.
    DropWrite(RegionKind),
    /// A próxima escrita grava um bit trocado no último byte.
    CorruptWrite(RegionKind),
    /// O firmware recusa o opcode da região.
    OpcodeRejected(RegionKind),
}

impl RegionFault {
    pub fn kind(self) -> RegionKind {
        match self {
            RegionFault::ShortRead(k)
            | RegionFault::ReadError(k)
            | RegionFault::DropWrite(k)
            | RegionFault::CorruptWrite(k)
            | RegionFault::OpcodeRejected(k) => k,
        }
    }

    fn is_write(self) -> bool {
        matches!(
            self,
            RegionFault::DropWrite(_) | RegionFault::CorruptWrite(_) | RegionFault::OpcodeRejected(_)
        )
    }
}

/// Backend em memória, uma região por blob.
#[derive(Clone, Debug)]
pub struct RegionSim {
    family: BoardFamily,
    data: BTreeMap<RegionKind, Vec<u8>>,
    faults: VecDeque<RegionFault>,
    writes: usize,
    reads: usize,
    write_order: Vec<RegionKind>,
}

impl RegionSim {
    /// Estado inicial determinístico para a família.
    pub fn new(family: BoardFamily) -> Self {
        let mut data = BTreeMap::new();
        for spec in crate::region::specs_for(family) {
            // Região de tamanho medido não é semeada: o dublê não tem o bloco, e
            // semear um blob de pad seria devolver bytes que a placa nunca deu.
            // Ela fica ausente do backup, que é o estado de uma placa sem o
            // bloco.
            if spec.is_supported() && !spec.is_measured() {
                data.insert(spec.kind, seed_region(family, spec.kind, spec.len));
            }
        }
        Self {
            family,
            data,
            faults: VecDeque::new(),
            writes: 0,
            reads: 0,
            write_order: Vec::new(),
        }
    }

    /// Estado a partir de um backup (útil para simular "o teclado já está no
    /// alvo" antes de um double restore).
    pub fn from_backup(backup: &RegionBackup) -> Self {
        let mut sim = RegionSim::new(backup.family);
        for dump in &backup.regions {
            // Região não suportada não existe no dispositivo: entrar no mapa
            // criaria um blob vazio endereçável que a placa não tem.
            if dump.status.is_supported() {
                sim.data.insert(dump.kind, dump.bytes.clone());
            }
        }
        sim
    }

    pub fn family(&self) -> BoardFamily {
        self.family
    }

    pub fn writes(&self) -> usize {
        self.writes
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    /// Regiões na ordem exata em que as escritas chegaram ao fio.
    pub fn write_order(&self) -> &[RegionKind] {
        &self.write_order
    }

    pub fn inject(&mut self, fault: RegionFault) {
        self.faults.push_back(fault);
    }

    pub fn pending_faults(&self) -> usize {
        self.faults.len()
    }

    /// Bytes atuais de uma região.
    pub fn region(&self, kind: RegionKind) -> Option<&[u8]> {
        self.data.get(&kind).map(Vec::as_slice)
    }

    /// Troca os bytes de uma região suportada (mesmo tamanho).
    pub fn set_region(&mut self, kind: RegionKind, bytes: Vec<u8>) -> Result<(), OpError> {
        let current = self.data.get(&kind).ok_or_else(|| OpError::UnsupportedRegion {
            region: kind.name().to_string(),
            reason: "região não existe neste backend".to_string(),
        })?;
        if current.len() != bytes.len() {
            return Err(OpError::ShortRead {
                region: kind.name().to_string(),
                got: bytes.len(),
                expected: current.len(),
            });
        }
        self.data.insert(kind, bytes);
        Ok(())
    }

    /// Inverte um bit no primeiro byte da região (mudança de estado real).
    pub fn poke(&mut self, kind: RegionKind) -> Result<(), OpError> {
        let bytes = self.data.get_mut(&kind).ok_or_else(|| OpError::UnsupportedRegion {
            region: kind.name().to_string(),
            reason: "região não existe neste backend".to_string(),
        })?;
        if let Some(first) = bytes.first_mut() {
            *first ^= 0x01;
        }
        Ok(())
    }

    fn take_fault(&mut self, kind: RegionKind, write: bool) -> Option<RegionFault> {
        let front = self.faults.front().copied()?;
        if front.kind() == kind && front.is_write() == write {
            self.faults.pop_front()
        } else {
            None
        }
    }
}

impl RegionBackend for RegionSim {
    fn family(&self) -> BoardFamily {
        self.family
    }

    /// A placa simulada tem exatamente as regiões semeadas: o que não está no
    /// mapa não existe nela, e uma região medida sem estado é pulada.
    fn supports_region(&self, kind: RegionKind) -> bool {
        self.data.contains_key(&kind)
    }

    fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, OpError> {
        self.reads += 1;
        match self.take_fault(kind, false) {
            Some(RegionFault::ShortRead(_)) => {
                let mut bytes = self
                    .data
                    .get(&kind)
                    .cloned()
                    .ok_or_else(|| OpError::UnsupportedRegion {
                        region: kind.name().to_string(),
                        reason: "região não existe neste backend".to_string(),
                    })?;
                bytes.pop();
                return Ok(bytes);
            }
            Some(RegionFault::ReadError(_)) => {
                return Err(OpError::Transport(format!(
                    "falha injetada: leitura de {}",
                    kind.name()
                )))
            }
            _ => {}
        }
        self.data
            .get(&kind)
            .cloned()
            .ok_or_else(|| OpError::UnsupportedRegion {
                region: kind.name().to_string(),
                reason: "região não existe neste backend".to_string(),
            })
    }

    fn write_region(&mut self, kind: RegionKind, bytes: &[u8]) -> Result<(), OpError> {
        self.writes += 1;
        let expected = self
            .data
            .get(&kind)
            .map(Vec::len)
            .ok_or_else(|| OpError::UnsupportedRegion {
                region: kind.name().to_string(),
                reason: "região não existe neste backend".to_string(),
            })?;
        if bytes.len() != expected {
            return Err(OpError::WriteFailed {
                region: kind.name().to_string(),
                reason: format!("{expected} bytes esperados, {} recebidos", bytes.len()),
            });
        }
        self.write_order.push(kind);
        match self.take_fault(kind, true) {
            Some(RegionFault::OpcodeRejected(_)) => {
                return Err(OpError::Transport(format!(
                    "opcode de escrita recusado em {}",
                    kind.name()
                )))
            }
            Some(RegionFault::DropWrite(_)) => return Ok(()),
            Some(RegionFault::CorruptWrite(_)) => {
                let mut corrupted = bytes.to_vec();
                if let Some(last) = corrupted.last_mut() {
                    *last ^= 0x01;
                }
                self.data.insert(kind, corrupted);
                return Ok(());
            }
            _ => {}
        }
        self.data.insert(kind, bytes.to_vec());
        Ok(())
    }

    fn writes(&self) -> usize {
        self.writes
    }
}

fn seed_region(family: BoardFamily, kind: RegionKind, len: usize) -> Vec<u8> {
    if kind == RegionKind::Identity {
        let (vid, pid) = match family {
            BoardFamily::RoyuanYc500 => (0x3151u16, 0x5038u16),
            BoardFamily::RoyuanGen2 => (0x3151, 0x5041),
            BoardFamily::Via => (0x342d, 0xe489),
            BoardFamily::Ruilianwei => (0x2e3c, 0xc365),
        };
        let mut bytes = vec![0u8; IDENTITY_BYTES];
        bytes[..2].copy_from_slice(&vid.to_le_bytes());
        bytes[2..4].copy_from_slice(&pid.to_le_bytes());
        return bytes;
    }
    let base = kind.index();
    (0..len)
        .map(|index| (index as u8).wrapping_mul(37).wrapping_add(base.wrapping_mul(11)))
        .collect()
}

// ------------------------------------------------ ROYUAN: teclado simulado

impl RegionBackend for SimulatedKeyboard {
    fn family(&self) -> BoardFamily {
        BoardFamily::from_royuan(Keyboard::family(self))
    }

    fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, OpError> {
        let family = Keyboard::family(self);
        match kind {
            RegionKind::Identity => Ok(identity_for(BoardFamily::from_royuan(family))),
            RegionKind::KeymapLayers => {
                let mut out = Vec::new();
                // Geometria real da família: 8 perfis × 2 camadas no yc500,
                // 4 perfis × camada base no gen2 (a Fn não tem leitura medida).
                let layers = royuan_layers_for(family);
                for profile in 0..crate::region::royuan_profiles(family) as u8 {
                    for &layer in layers {
                        for index in 0..page_count(family) {
                            let at = Page::new(layer, profile, index);
                            let bytes = match layer {
                                LayerKind::Base => self.read_keymap_page(at)?,
                                LayerKind::Fn => self.read_fn_page(at)?,
                            };
                            let expected = page_len(family, index);
                            if bytes.len() != expected {
                                return Err(OpError::ShortRead {
                                    region: at.to_string(),
                                    got: bytes.len(),
                                    expected,
                                });
                            }
                            out.extend_from_slice(&bytes);
                        }
                    }
                }
                Ok(out)
            }
            RegionKind::Lighting => Ok(crate::keyboard::lighting_bytes(
                Keyboard::read_ledparam(self)?,
                family,
            )
            .to_vec()),
            RegionKind::Macros => Ok(self.macro_blob().to_vec()),
            RegionKind::PerKeyLighting => Ok(self.per_key_block().to_vec()),
            RegionKind::Settings => Ok(self.settings().to_vec()),
            RegionKind::Magnetic => Err(OpError::UnsupportedRegion {
                region: kind.name().to_string(),
                reason: "o dublê de teclado não modela o bloco magnético (sem hardware \
                         magnético simulado); a região fica ausente do backup"
                    .to_string(),
            }),
        }
    }

    fn write_region(&mut self, kind: RegionKind, bytes: &[u8]) -> Result<(), OpError> {
        let family = Keyboard::family(self);
        match kind {
            RegionKind::Identity => Ok(()), // somente leitura; conferida depois
            RegionKind::KeymapLayers => {
                let expected = crate::region::royuan_keymap_bytes(family);
                if bytes.len() != expected {
                    return Err(OpError::WriteFailed {
                        region: kind.name().to_string(),
                        reason: format!("{expected} bytes esperados, {} recebidos", bytes.len()),
                    });
                }
                let layers = royuan_layers_for(family);
                let mut offset = 0usize;
                for profile in 0..crate::region::royuan_profiles(family) as u8 {
                    for &layer in layers {
                        for index in 0..page_count(family) {
                            let len = page_len(family, index);
                            let page_bytes = &bytes[offset..offset + len];
                            let at = Page::new(layer, profile, index);
                            match layer {
                                LayerKind::Base => {
                                    for (slot, chunk) in page_bytes.chunks_exact(4).enumerate() {
                                        let slot_index = index as usize * (56 / 4) + slot;
                                        if slot_index >= royuan_codec::keymap::SLOTS_PER_LAYER {
                                            break;
                                        }
                                        let mut raw = [0u8; 4];
                                        raw.copy_from_slice(chunk);
                                        self.write_keymap_slot(
                                            Slot::new(layer, profile, slot_index as u8),
                                            royuan_codec::KeySlot::decode(raw),
                                        )?;
                                    }
                                }
                                LayerKind::Fn => self.write_fn_page(at, page_bytes)?,
                            }
                            offset += len;
                        }
                    }
                }
                Ok(())
            }
            RegionKind::Lighting => {
                if bytes.len() != 7 {
                    return Err(OpError::WriteFailed {
                        region: kind.name().to_string(),
                        reason: format!("7 bytes esperados, {} recebidos", bytes.len()),
                    });
                }
                let speed = Speed::from_wire(family, bytes[1]).map_err(|e| OpError::WriteFailed {
                    region: kind.name().to_string(),
                    reason: e.to_string(),
                })?;
                let value = LedParam::new(
                    bytes[0],
                    speed,
                    bytes[2],
                    bytes[3] >> 4,
                    LedFlags::from_code(bytes[3]),
                    Rgb::from_wire(bytes[4], bytes[5], bytes[6]),
                );
                self.write_ledparam(value)
            }
            RegionKind::Macros => {
                if bytes.len() != self.macro_blob().len() {
                    return Err(OpError::WriteFailed {
                        region: kind.name().to_string(),
                        reason: "tamanho de macros diferente".to_string(),
                    });
                }
                self.set_macro_blob(bytes.to_vec());
                Ok(())
            }
            RegionKind::PerKeyLighting => {
                if bytes.len() != crate::region::ROYUAN_PER_KEY {
                    return Err(OpError::WriteFailed {
                        region: kind.name().to_string(),
                        reason: format!(
                            "{} bytes esperados, {} recebidos",
                            crate::region::ROYUAN_PER_KEY,
                            bytes.len()
                        ),
                    });
                }
                self.set_per_key_block(bytes.to_vec());
                Ok(())
            }
            RegionKind::Settings => {
                if bytes.len() != self.settings().len() {
                    return Err(OpError::WriteFailed {
                        region: kind.name().to_string(),
                        reason: "tamanho do bloco de opções diferente".to_string(),
                    });
                }
                self.set_settings(bytes.to_vec());
                Ok(())
            }
            RegionKind::Magnetic => Err(OpError::UnsupportedRegion {
                region: kind.name().to_string(),
                reason: "o dublê de teclado não modela o bloco magnético".to_string(),
            }),
        }
    }

    /// O dublê não tem eixo magnético: a região é pulada, nunca inventada.
    fn supports_region(&self, kind: RegionKind) -> bool {
        kind != RegionKind::Magnetic
    }

    fn writes(&self) -> usize {
        // O contador do próprio dublê conta frames de slot/página/luz.
        SimulatedKeyboard::writes(self)
    }
}

/// Camadas que o dublê percorre: a Fn só existe onde há leitura para ela.
fn royuan_layers_for(family: royuan_codec::Family) -> &'static [LayerKind] {
    match crate::region::royuan_layers(family) {
        1 => &[LayerKind::Base],
        _ => &[LayerKind::Base, LayerKind::Fn],
    }
}

fn identity_for(family: BoardFamily) -> Vec<u8> {
    let (vid, pid) = match family {
        BoardFamily::RoyuanYc500 => (0x3151u16, 0x5038u16),
        BoardFamily::RoyuanGen2 => (0x3151, 0x5041),
        BoardFamily::Via => (0x342d, 0xe489),
        BoardFamily::Ruilianwei => (0x2e3c, 0xc365),
    };
    let mut bytes = vec![0u8; IDENTITY_BYTES];
    bytes[..2].copy_from_slice(&vid.to_le_bytes());
    bytes[2..4].copy_from_slice(&pid.to_le_bytes());
    bytes
}

/// Regiões que o backup marca como suportadas, na ordem.
pub fn supported_regions(backup: &RegionBackup) -> Vec<RegionKind> {
    backup
        .regions
        .iter()
        .filter(|dump: &&RegionDump| matches!(dump.status, RegionStatus::Supported))
        .map(|dump| dump.kind)
        .collect()
}

/// Família ROYUAN de um dublê.
pub fn royuan_family(keyboard: &SimulatedKeyboard) -> Family {
    Keyboard::family(keyboard)
}
