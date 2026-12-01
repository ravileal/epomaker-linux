//! Dublê de teste: um teclado em memória, com injeção de falha.
//!
//! Existe para provar a invariante sem hardware. As falhas modeladas são as que
//! o protocolo realmente produz:
//!
//! * [`Fault::DropWrite`] — o frame sai, o firmware não grava (raro, mas
//!   silencioso sem read-back);
//! * [`Fault::CorruptWrite`] — grava um valor com um bit trocado (flash velha);
//! * [`Fault::ShortPage`] — a leitura volta com um byte a menos;
//! * [`Fault::StaleReadBack`] — a primeira leitura depois da escrita devolve o
//!   conteúdo anterior (cache do firmware);
//! * [`Fault::ForeignOpcode`] — o transporte manda um opcode que esta família
//!   não conhece (`0x09` de yc500 num gen2, onde `0x09` é `SET_KBOPTION`);
//! * [`Fault::ReadError`] — a leitura falha.

use std::collections::{BTreeMap, VecDeque};

use royuan_codec::keymap::SLOT_LEN;
use royuan_codec::{Family, KeySlot, LayerKind, LedFlags, LedParam, Rgb, Speed};

use crate::error::OpError;
use crate::keyboard::{
    layer_tag, lighting_bytes, page_len, wire_shape, Keyboard, Op, Opcodes, Page, Shape, Slot,
    PROFILES,
};

/// Falha injetada, consumida uma vez, na próxima operação compatível.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A escrita é aceita e não muda nada.
    DropWrite,
    /// A escrita grava o valor com o último byte invertido em um bit.
    CorruptWrite,
    /// A próxima leitura devolve um byte a menos.
    ShortPage,
    /// A leitura seguinte à escrita devolve a página anterior.
    StaleReadBack,
    /// O próximo frame leva opcode de outra família e o firmware o recusa.
    ForeignOpcode,
    /// A próxima leitura falha.
    ReadError,
}

impl Fault {
    pub fn name(self) -> &'static str {
        match self {
            Fault::DropWrite => "DropWrite",
            Fault::CorruptWrite => "CorruptWrite",
            Fault::ShortPage => "ShortPage",
            Fault::StaleReadBack => "StaleReadBack",
            Fault::ForeignOpcode => "ForeignOpcode",
            Fault::ReadError => "ReadError",
        }
    }

    fn is_write(self) -> bool {
        matches!(
            self,
            Fault::DropWrite | Fault::CorruptWrite | Fault::StaleReadBack | Fault::ForeignOpcode
        )
    }

    fn is_read(self) -> bool {
        matches!(self, Fault::ShortPage | Fault::ReadError)
    }
}

/// Teclado em memória: 8 perfis × 2 camadas × 128 slots + iluminação.
#[derive(Clone, Debug)]
pub struct SimulatedKeyboard {
    family: Family,
    slots: BTreeMap<(u8, u8), Vec<KeySlot>>,
    lighting: LedParam,
    /// Blob de macros opaco (50 slots de 256 bytes), para a região `macros`.
    macro_blob: Vec<u8>,
    /// Bloco de opções opaco, para a região `settings`.
    settings: Vec<u8>,
    /// Bloco de cor por tecla (128 registros de `[id, r, g, b]`), para a região
    /// `per_key_lighting`.
    per_key: Vec<u8>,
    faults: VecDeque<Fault>,
    stale: Option<(u8, u8, u8, Vec<u8>)>,
    stale_lighting: Option<LedParam>,
    writes: usize,
    reads: usize,
    log: Vec<String>,
}

impl SimulatedKeyboard {
    pub fn new(family: Family) -> Self {
        Self {
            family,
            slots: BTreeMap::new(),
            lighting: LedParam::new(
                1,
                Speed::SLOWEST,
                128,
                0,
                LedFlags::Fixed,
                Rgb::new(0, 0, 0),
            ),
            macro_blob: vec![0u8; crate::region::ROYUAN_MACROS],
            settings: vec![0u8; crate::region::ROYUAN_SETTINGS],
            per_key: vec![0u8; crate::region::ROYUAN_PER_KEY],
            faults: VecDeque::new(),
            stale: None,
            stale_lighting: None,
            writes: 0,
            reads: 0,
            log: Vec::new(),
        }
    }

    pub fn family(&self) -> Family {
        self.family
    }

    /// Quantas escritas chegaram ao "fio" (inclusive as que a falha descartou).
    pub fn writes(&self) -> usize {
        self.writes
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    pub fn log(&self) -> &[String] {
        &self.log
    }

    pub fn inject(&mut self, fault: Fault) {
        self.faults.push_back(fault);
    }

    pub fn pending_faults(&self) -> usize {
        self.faults.len()
    }

    pub fn set_slot(&mut self, at: Slot, value: KeySlot) {
        if at.profile >= PROFILES || at.slot as usize >= royuan_codec::keymap::SLOTS_PER_LAYER {
            return;
        }
        let layer = self
            .slots
            .entry((at.profile, layer_tag(at.layer)))
            .or_insert_with(|| vec![KeySlot::None; royuan_codec::keymap::SLOTS_PER_LAYER]);
        layer[at.slot as usize] = value;
    }

    pub fn slot(&self, at: Slot) -> KeySlot {
        self.slots
            .get(&(at.profile, layer_tag(at.layer)))
            .and_then(|layer| layer.get(at.slot as usize))
            .copied()
            .unwrap_or(KeySlot::None)
    }

    pub fn set_lighting(&mut self, value: LedParam) {
        self.lighting = value;
    }

    pub fn lighting(&self) -> LedParam {
        self.lighting
    }

    /// Blob de macros como a região `macros` o vê.
    pub fn macro_blob(&self) -> &[u8] {
        &self.macro_blob
    }

    /// Troca o blob de macros inteiro.
    pub fn set_macro_blob(&mut self, bytes: Vec<u8>) {
        if bytes.len() == self.macro_blob.len() {
            self.macro_blob = bytes;
        }
    }

    /// Bloco de opções como a região `settings` o vê.
    pub fn settings(&self) -> &[u8] {
        &self.settings
    }

    /// Bloco de cor por tecla como a região `per_key_lighting` o vê: 128
    /// registros de `[id, r, g, b]`, 512 bytes.
    pub fn per_key_block(&self) -> &[u8] {
        &self.per_key
    }

    /// Troca o bloco por tecla inteiro, contando a escrita no fio como
    /// `SET_CUSTOM_LED_DATA` faria.
    pub fn set_per_key_block(&mut self, bytes: Vec<u8>) {
        if bytes.len() != self.per_key.len() {
            return;
        }
        self.writes += 1;
        self.log.push(format!(
            "WRITE SET_CUSTOM_LED_DATA ({} bytes)",
            bytes.len()
        ));
        self.per_key = bytes;
    }

    /// Troca o bloco de opções inteiro.
    pub fn set_settings(&mut self, bytes: Vec<u8>) {
        if bytes.len() == self.settings.len() {
            self.settings = bytes;
        }
    }

    /// Imagem completa do estado, lida pelo mesmo caminho que o backup usa.
    pub fn image(&mut self) -> Result<Vec<u8>, OpError> {
        crate::keyboard::read_image(self, self.family)
    }

    fn layer_mut(&mut self, profile: u8, layer: LayerKind) -> &mut Vec<KeySlot> {
        self.slots
            .entry((profile, layer_tag(layer)))
            .or_insert_with(|| vec![KeySlot::None; royuan_codec::keymap::SLOTS_PER_LAYER])
    }

    fn page_image(&self, at: Page) -> Vec<u8> {
        let len = page_len(self.family, at.page);
        let start = at.page as usize * 56;
        let layer = self.slots.get(&(at.profile, layer_tag(at.layer)));
        let mut out = Vec::with_capacity(len);
        for offset in start..start + len {
            let slot_index = offset / SLOT_LEN;
            let byte_index = offset % SLOT_LEN;
            let value = layer
                .and_then(|slots| slots.get(slot_index))
                .copied()
                .unwrap_or(KeySlot::None);
            out.push(value.encode()[byte_index]);
        }
        out
    }

    fn take_fault(&mut self, want_write: bool) -> Option<Fault> {
        let front = self.faults.front().copied()?;
        let matches = if want_write {
            front.is_write()
        } else {
            front.is_read()
        };
        if matches {
            self.faults.pop_front()
        } else {
            None
        }
    }

    fn read_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        self.reads += 1;
        self.log.push(format!("READ {at}"));
        match self.take_fault(false) {
            Some(Fault::ShortPage) => {
                let mut bytes = self.page_image(at);
                bytes.pop();
                return Ok(bytes);
            }
            Some(Fault::ReadError) => {
                return Err(OpError::Transport(format!("falha injetada: leitura de {at}")));
            }
            _ => {}
        }
        if let Some((profile, layer, page, bytes)) = self.stale.clone() {
            if profile == at.profile && layer == layer_tag(at.layer) && page == at.page {
                self.stale = None;
                self.log.push(format!("  (leitura obsoleta servida em {at})"));
                return Ok(bytes);
            }
        }
        Ok(self.page_image(at))
    }

    fn write_slot(&mut self, at: Slot, value: KeySlot) -> Result<(), OpError> {
        self.writes += 1;
        self.log.push(format!("WRITE {at} = {:?}", value.encode()));
        match self.take_fault(true) {
            Some(Fault::ForeignOpcode) => {
                let other = match self.family {
                    Family::Yc500 => Family::Gen2,
                    Family::Gen2 => Family::Yc500,
                };
                return Err(OpError::Transport(format!(
                    "opcode {} não existe nesta família ({}); o firmware recusou {}",
                    wire_shape(other, Op::KeymapSlot, at.layer).opcode,
                    self.family.name(),
                    at
                )));
            }
            Some(Fault::DropWrite) => {
                self.log.push("  (escrita descartada)".to_string());
                return Ok(());
            }
            Some(Fault::CorruptWrite) => {
                let mut bytes = value.encode();
                bytes[SLOT_LEN - 1] ^= 0x01;
                self.store(at, KeySlot::decode(bytes));
                self.log.push("  (escrita corrompida em um bit)".to_string());
                return Ok(());
            }
            Some(Fault::StaleReadBack) => {
                let (page, _) = at.locate(self.family)?;
                self.stale = Some((at.profile, layer_tag(at.layer), page.page, self.page_image(page)));
                self.log.push("  (leitura de volta vai vir obsoleta)".to_string());
            }
            _ => {}
        }
        self.store(at, value);
        Ok(())
    }

    fn store(&mut self, at: Slot, value: KeySlot) {
        let layer = self.layer_mut(at.profile, at.layer);
        if let Some(entry) = layer.get_mut(at.slot as usize) {
            *entry = value;
        }
    }

    fn write_page(&mut self, at: Page, payload: &[u8]) -> Result<(), OpError> {
        self.writes += 1;
        self.log.push(format!("WRITE {at} ({} bytes)", payload.len()));
        let expected = page_len(self.family, at.page);
        if payload.len() != expected {
            return Err(OpError::WriteFailed {
                region: at.to_string(),
                reason: format!("página de {} bytes recebeu {}", expected, payload.len()),
            });
        }
        match self.take_fault(true) {
            Some(Fault::ForeignOpcode) => {
                return Err(OpError::Transport(format!(
                    "opcode de página de outra família recusado em {at}"
                )));
            }
            Some(Fault::DropWrite) => {
                self.log.push("  (escrita descartada)".to_string());
                return Ok(());
            }
            Some(Fault::StaleReadBack) => {
                self.stale = Some((
                    at.profile,
                    layer_tag(at.layer),
                    at.page,
                    self.page_image(at),
                ));
            }
            _ => {}
        }
        for (index, chunk) in payload.chunks(SLOT_LEN).enumerate() {
            let slot = at.page as usize * (56 / SLOT_LEN) + index;
            if slot >= royuan_codec::keymap::SLOTS_PER_LAYER {
                break;
            }
            let mut bytes = [0u8; SLOT_LEN];
            bytes[..chunk.len()].copy_from_slice(chunk);
            let layer = self.layer_mut(at.profile, at.layer);
            if let Some(entry) = layer.get_mut(slot) {
                *entry = KeySlot::decode(bytes);
            }
        }
        Ok(())
    }
}

impl Opcodes for SimulatedKeyboard {
    fn family(&self) -> Family {
        self.family
    }

    fn shape(&self, op: Op, layer: LayerKind) -> Shape {
        wire_shape(self.family, op, layer)
    }
}

impl Keyboard for SimulatedKeyboard {
    fn family(&self) -> Family {
        self.family
    }

    fn read_keymap_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        self.read_page(at)
    }

    fn write_keymap_slot(&mut self, at: Slot, value: KeySlot) -> Result<(), OpError> {
        self.write_slot(at, value)
    }

    fn read_fn_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        self.read_page(at)
    }

    fn write_fn_page(&mut self, at: Page, payload: &[u8]) -> Result<(), OpError> {
        self.write_page(at, payload)
    }

    fn read_ledparam(&mut self) -> Result<LedParam, OpError> {
        self.reads += 1;
        self.log.push("READ LEDPARAM".to_string());
        if let Some(stale) = self.stale_lighting.take() {
            self.log.push("  (LEDPARAM obsoleto servido)".to_string());
            return Ok(stale);
        }
        Ok(self.lighting)
    }

    fn write_ledparam(&mut self, value: LedParam) -> Result<(), OpError> {
        self.writes += 1;
        self.log
            .push(format!("WRITE LEDPARAM {:?}", lighting_bytes(value, self.family)));
        match self.take_fault(true) {
            Some(Fault::ForeignOpcode) => {
                return Err(OpError::Transport(
                    "SET_LEDPARAM com opcode de outra família recusado".to_string(),
                ))
            }
            Some(Fault::DropWrite) => {
                self.log.push("  (escrita de luz descartada)".to_string());
                return Ok(());
            }
            Some(Fault::CorruptWrite) => {
                let mut corrupted = value;
                corrupted.brightness ^= 0x01;
                self.lighting = corrupted;
                self.log.push("  (luz corrompida em um bit)".to_string());
                return Ok(());
            }
            Some(Fault::StaleReadBack) => {
                self.stale_lighting = Some(self.lighting);
                self.log.push("  (luz vai ser lida obsoleta)".to_string());
            }
            _ => {}
        }
        self.lighting = value;
        Ok(())
    }
}
