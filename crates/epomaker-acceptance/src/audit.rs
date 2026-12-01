//! Auditoria de transporte: todo frame que sai do harness passa por aqui.
//!
//! O proof não pode ser uma narrativa do que o código *pretendia* fazer: ele
//! precisa nomear os opcodes que foram ao fio, quantos bytes cada um levou e
//! quanto tempo levou. [`Audited`] envolve qualquer [`Keyboard`] (o simulado ou o
//! HID real) e grava um evento por chamada, com sucesso ou falha. O snapshot, o
//! `apply`, o restore e a leitura de volta escrevem todos por este caminho, então
//! a lista de opcodes do proof é observada, não declarada.

use std::time::Instant;

use epomaker_ops::{wire_shape, Keyboard, Op, OpError, Page, Slot};
use royuan_codec::{Family, KeySlot, LayerKind, LedParam};

/// O que a chamada fazia no fio.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// GET de página de keymap (base ou Fn).
    ReadPage,
    /// GET_LEDPARAM.
    ReadLighting,
    /// SET de slot (ou de página Fn).
    WriteSlot,
    /// SET_LEDPARAM.
    WriteLighting,
}

impl EventKind {
    pub fn is_write(self) -> bool {
        matches!(self, EventKind::WriteSlot | EventKind::WriteLighting)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::ReadPage => "get-page",
            EventKind::ReadLighting => "get-lighting",
            EventKind::WriteSlot => "set-slot",
            EventKind::WriteLighting => "set-lighting",
        }
    }
}

/// Um frame observado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: EventKind,
    pub opcode: u8,
    pub region: String,
    pub bytes: usize,
    pub micros: u64,
    pub ok: bool,
    pub error: Option<String>,
}

/// Um teclado embrulhado: delega tudo e registra cada frame.
#[derive(Clone, Debug)]
pub struct Audited<K> {
    inner: K,
    events: Vec<Event>,
    writes: usize,
    reads: usize,
}

impl<K> Audited<K> {
    pub fn new(inner: K) -> Self {
        Self {
            inner,
            events: Vec::new(),
            writes: 0,
            reads: 0,
        }
    }

    pub fn inner(&self) -> &K {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut K {
        &mut self.inner
    }

    pub fn into_inner(self) -> K {
        self.inner
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn events_since(&self, mark: usize) -> &[Event] {
        &self.events[mark.min(self.events.len())..]
    }

    pub fn writes(&self) -> usize {
        self.writes
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    pub fn micros(&self) -> u64 {
        self.events.iter().map(|event| event.micros).sum()
    }

    fn record(&mut self, event: Event) {
        if event.kind.is_write() {
            self.writes += 1;
        } else {
            self.reads += 1;
        }
        self.events.push(event);
    }
}

impl<K: Keyboard> Audited<K> {
    /// Opcode de um SET.
    fn write_opcode(&self, op: Op, layer: LayerKind) -> u8 {
        wire_shape(self.inner.family(), op, layer).opcode
    }

    /// Opcode de um GET. Não vem de [`wire_shape`]: `Op::KeymapPage` descreve o
    /// SET da página, e o GET tem um número próprio (`0x89`/`0x8A` no keymap,
    /// `0x90` no Fn). Registrar o do SET aqui seria escrever no proof um frame
    /// que nunca foi enviado.
    fn read_opcode(&self, layer: LayerKind) -> u8 {
        match layer {
            LayerKind::Base => self.inner.family().keymap_get(),
            LayerKind::Fn => self.inner.family().fn_get(),
        }
    }
}

impl<K: Keyboard> Keyboard for Audited<K> {
    fn family(&self) -> Family {
        self.inner.family()
    }

    fn read_keymap_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        let opcode = self.read_opcode(at.layer);
        let started = Instant::now();
        let result = self.inner.read_keymap_page(at);
        let micros = started.elapsed().as_micros() as u64;
        self.record(Event {
            kind: EventKind::ReadPage,
            opcode,
            region: at.to_string(),
            bytes: result.as_ref().map(|bytes| bytes.len()).unwrap_or(0),
            micros,
            ok: result.is_ok(),
            error: result.as_ref().err().map(|error| error.to_string()),
        });
        result
    }

    fn write_keymap_slot(&mut self, at: Slot, value: KeySlot) -> Result<(), OpError> {
        let opcode = self.write_opcode(Op::KeymapSlot, at.layer);
        let started = Instant::now();
        let result = self.inner.write_keymap_slot(at, value);
        let micros = started.elapsed().as_micros() as u64;
        self.record(Event {
            kind: EventKind::WriteSlot,
            opcode,
            region: at.to_string(),
            bytes: 4,
            micros,
            ok: result.is_ok(),
            error: result.as_ref().err().map(|error| error.to_string()),
        });
        result
    }

    fn read_fn_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        let opcode = self.read_opcode(at.layer);
        let started = Instant::now();
        let result = self.inner.read_fn_page(at);
        let micros = started.elapsed().as_micros() as u64;
        self.record(Event {
            kind: EventKind::ReadPage,
            opcode,
            region: at.to_string(),
            bytes: result.as_ref().map(|bytes| bytes.len()).unwrap_or(0),
            micros,
            ok: result.is_ok(),
            error: result.as_ref().err().map(|error| error.to_string()),
        });
        result
    }

    fn write_fn_page(&mut self, at: Page, payload: &[u8]) -> Result<(), OpError> {
        let opcode = self.write_opcode(Op::FnPage, at.layer);
        let started = Instant::now();
        let result = self.inner.write_fn_page(at, payload);
        let micros = started.elapsed().as_micros() as u64;
        self.record(Event {
            kind: EventKind::WriteSlot,
            opcode,
            region: at.to_string(),
            bytes: payload.len(),
            micros,
            ok: result.is_ok(),
            error: result.as_ref().err().map(|error| error.to_string()),
        });
        result
    }

    fn read_ledparam(&mut self) -> Result<LedParam, OpError> {
        let opcode = self.inner.family().ledparam_get();
        let started = Instant::now();
        let result = self.inner.read_ledparam();
        let micros = started.elapsed().as_micros() as u64;
        self.record(Event {
            kind: EventKind::ReadLighting,
            opcode,
            region: "iluminação".to_string(),
            bytes: 7,
            micros,
            ok: result.is_ok(),
            error: result.as_ref().err().map(|error| error.to_string()),
        });
        result
    }

    fn write_ledparam(&mut self, value: LedParam) -> Result<(), OpError> {
        let opcode = self.write_opcode(Op::LedParam, LayerKind::Base);
        let started = Instant::now();
        let result = self.inner.write_ledparam(value);
        let micros = started.elapsed().as_micros() as u64;
        self.record(Event {
            kind: EventKind::WriteLighting,
            opcode,
            region: "iluminação".to_string(),
            bytes: 7,
            micros,
            ok: result.is_ok(),
            error: result.as_ref().err().map(|error| error.to_string()),
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_ops::SimulatedKeyboard;

    #[test]
    fn every_frame_is_recorded_with_its_opcode() {
        let mut keyboard = Audited::new(SimulatedKeyboard::new(Family::Yc500));
        let at = Page::new(LayerKind::Base, 0, 0);
        keyboard.read_keymap_page(at).expect("leitura");
        keyboard
            .write_keymap_slot(Slot::new(LayerKind::Base, 0, 1), KeySlot::Hid { usage: 0x04 })
            .expect("escrita");
        let events = keyboard.events();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].opcode, Family::Yc500.keymap_get());
        assert_eq!(events[0].opcode, 0x89);
        assert_eq!(events[1].opcode, Family::Yc500.single_slot_set(false).expect("slot"));
        assert_eq!(keyboard.reads(), 1);
        assert_eq!(keyboard.writes(), 1);
    }

    #[test]
    fn a_failed_read_is_recorded_as_a_failure() {
        let mut keyboard = Audited::new(SimulatedKeyboard::new(Family::Yc500));
        keyboard.inner_mut().inject(epomaker_ops::Fault::ReadError);
        let _ = keyboard.read_keymap_page(Page::new(LayerKind::Base, 0, 0));
        assert!(!keyboard.events()[0].ok);
        assert!(keyboard.events()[0].error.is_some());
    }
}
