//! De onde vêm os teclados.
//!
//! O serviço inteiro conversa com [`KeyboardSource`], nunca com `hidapi`. Duas
//! implementações: [`RealSource`] abre a coleção de configuração do catálogo a
//! cada requisição (nunca guarda o handle entre pedidos) e [`SimSource`] serve
//! um teclado em memória para os testes rodarem sem `/dev/hidraw`.
//!
//! A injeção é por trait, não por `cfg`: o binário escolhe a fonte no arranque,
//! e o modo simulado é anunciado na resposta de `version`.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use epomaker_ops::{Keyboard, Page, SimulatedKeyboard, Slot};
use epomaker_registry::{Family as RegistryFamily, Registry};
use royuan_codec::{Family, KeySlot, LayerKind, LedFlags, LedParam, Rgb, Speed};
use serde_json::Value;

use crate::board::{registry_family_name, variant_of, Board};
use crate::rpc::RpcError;
use crate::simwire::SimWire;
use crate::wire::{HidWire, Wire};

/// Opcode de identificação que toda placa ROYUAN responde.
pub const IDENTIFY: u8 = 0x8F;

/// Uma entrada de `devices.list`: o catálogo inteiro, com o que está anexado.
#[derive(Clone, Debug)]
pub struct DeviceEntry {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub family: &'static str,
    pub variant: Option<epomaker_backup::ProtocolVariant>,
    pub scope: Option<String>,
    pub confidence: String,
    pub attached: bool,
}

impl DeviceEntry {
    pub fn board(&self) -> Option<Board> {
        let variant = self.variant?;
        variant.royuan_family()?;
        Some(Board::new(
            self.vendor_id,
            self.product_id,
            self.model.clone(),
            variant,
        ))
    }

    pub fn to_json(&self, backup_dir: &std::path::Path) -> Value {
        let backup = self
            .board()
            .map(|board| board.backup_path(backup_dir))
            .filter(|path| path.exists());
        serde_json::json!({
            "vendor_id": self.vendor_id,
            "product_id": self.product_id,
            "usb": format!("{:04x}:{:04x}", self.vendor_id, self.product_id),
            "model": self.model,
            "family": self.family,
            "variant": self.variant.map(|v| v.as_str()),
            "scope": self.scope,
            "confidence": self.confidence,
            "addressable": self.board().is_some(),
            "attached": self.attached,
            "backup": backup.as_ref().map(|path| path.display().to_string()),
            "backup_exists": backup.is_some(),
        })
    }
}

/// Resposta de `devices.probe`.
#[derive(Clone, Debug)]
pub struct ProbeReport {
    pub vendor_id: u16,
    pub product_id: u16,
    /// `direct` (feature report) ou `relay` (receptor 2.4 GHz).
    pub transport: &'static str,
    pub opcode: u8,
    pub ok: bool,
    pub reply: Option<Vec<u8>>,
    pub detail: Option<String>,
}

impl ProbeReport {
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "vendor_id": self.vendor_id,
            "product_id": self.product_id,
            "usb": format!("{:04x}:{:04x}", self.vendor_id, self.product_id),
            "opcode": format!("{:#04x}", self.opcode),
            "transport": self.transport,
            "ok": self.ok,
            "reply": self.reply.as_ref().map(|bytes| hex(bytes)),
            "detail": self.detail,
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A fonte de teclados, como enum e não `dyn`: `with_keyboard` é genérico no
/// tipo devolvido, e um trait object perderia isso. As duas variantes são as
/// únicas que existem — hardware real e o dublê de teste.
pub enum Source {
    Real(RealSource),
    Sim(SimSource),
}

impl Source {
    /// `real` ou `simulated`, anunciado em `version`.
    pub fn mode(&self) -> &'static str {
        match self {
            Source::Real(_) => "real",
            Source::Sim(_) => "simulated",
        }
    }

    pub fn devices(&self) -> Vec<DeviceEntry> {
        match self {
            Source::Real(source) => source.devices(),
            Source::Sim(source) => source.devices(),
        }
    }

    pub fn probe(&self, vendor_id: u16, product_id: u16) -> Result<ProbeReport, RpcError> {
        match self {
            Source::Real(source) => source.probe(vendor_id, product_id),
            Source::Sim(source) => source.probe(vendor_id, product_id),
        }
    }

    /// Executa `f` com um teclado já aberto. `f` roda **uma** vez; o handle é
    /// descartado ao voltar, então nenhum dispositivo fica aberto em repouso.
    pub fn with_keyboard<T>(
        &self,
        board: &Board,
        f: &mut dyn FnMut(&mut dyn Keyboard) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        match self {
            Source::Real(source) => source.with_keyboard(board, f),
            Source::Sim(source) => source.with_keyboard(board, f),
        }
    }

    /// Executa `f` com o canal cru de 64 bytes do par USB.
    ///
    /// É o caminho de perfil, settings, Fn, macro e mouse: frames avulsos que o
    /// trait `Keyboard` não representa.
    pub fn with_wire<T>(
        &self,
        vendor_id: u16,
        product_id: u16,
        f: &mut dyn FnMut(&mut dyn Wire) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        match self {
            Source::Real(source) => source.with_wire(vendor_id, product_id, f),
            Source::Sim(source) => source.with_wire(vendor_id, product_id, f),
        }
    }
}

// ------------------------------------------------------------------ hardware

/// Teclados reais, resolvidos pelo catálogo e pela enumeração HID.
pub struct RealSource {
    registry: Registry,
    /// Intervalo máximo que um handle de dispositivo pode viver. Nunca é
    /// atingido em repouso porque o handle é aberto e fechado por requisição;
    /// fica exposto em `version` e documentado.
    pub idle_timeout: Duration,
}

impl RealSource {
    pub fn new(idle_timeout: Duration) -> Self {
        Self {
            registry: Registry::embedded(),
            idle_timeout,
        }
    }

    fn attached_ids() -> Vec<(u16, u16)> {
        match epomaker_hid::discovery::enumerate() {
            Ok(interfaces) => {
                let mut ids: Vec<(u16, u16)> = interfaces
                    .iter()
                    .map(|i| (i.vendor_id, i.product_id))
                    .collect();
                ids.sort_unstable();
                ids.dedup();
                ids
            }
            // Sem enumeração o catálogo ainda responde; só não se sabe o que
            // está plugado. Escrever continua exigindo `backup.create`, que
            // falha ao abrir — nenhuma escrita cega.
            Err(_) => Vec::new(),
        }
    }
}

impl RealSource {
    pub fn devices(&self) -> Vec<DeviceEntry> {
        let attached = Self::attached_ids();
        let mut out: Vec<DeviceEntry> = Vec::new();
        for record in self.registry.devices() {
            let key = (record.vendor_id, record.product_id);
            if out
                .iter()
                .any(|entry| (entry.vendor_id, entry.product_id) == key)
            {
                continue;
            }
            let family = record.family();
            let confidence = match record.family_confidence.as_deref() {
                Some(value) => value.to_string(),
                None if family == RegistryFamily::Unknown => "unknown".to_string(),
                None => "high".to_string(),
            };
            let variant = variant_of(family);
            out.push(DeviceEntry {
                vendor_id: record.vendor_id,
                product_id: record.product_id,
                model: record.label().to_string(),
                family: registry_family_name(family),
                variant,
                scope: variant.map(|v| crate::board::scope_of(v).to_string()),
                confidence,
                attached: attached.contains(&key),
            });
        }
        out
    }

    pub fn probe(&self, vendor_id: u16, product_id: u16) -> Result<ProbeReport, RpcError> {
        let packet = epomaker_hid::packet(IDENTIFY, &[]);
        let direct = epomaker_hid::Transport::open(vendor_id, product_id);
        if let Ok(transport) = direct {
            return match transport.command(packet, true, 50) {
                Ok(Some(reply)) if reply[0] == IDENTIFY => Ok(ProbeReport {
                    vendor_id,
                    product_id,
                    transport: "direct",
                    opcode: IDENTIFY,
                    ok: true,
                    reply: Some(reply.to_vec()),
                    detail: Some("identify respondido pela coleção de feature reports".into()),
                }),
                Ok(Some(reply)) => Err(RpcError::device(format!(
                    "o dispositivo respondeu {:#04x} ao invés de {IDENTIFY:#04x}",
                    reply[0]
                ))),
                Ok(None) => Err(RpcError::device("o dispositivo não respondeu ao identify")),
                Err(err) => Err(RpcError::device(format!("identify direto: {err}"))),
            };
        }
        // Sem coleção direta: o teclado pode estar atrás do receptor 2.4 GHz.
        let relay = epomaker_hid::Relay::open(vendor_id, product_id)
            .map_err(|err| RpcError::device(format!("nem direto nem relay: {err}")))?;
        match relay.exchange(packet, IDENTIFY) {
            Ok(reply) => Ok(ProbeReport {
                vendor_id,
                product_id,
                transport: "relay",
                opcode: IDENTIFY,
                ok: true,
                reply: Some(reply.to_vec()),
                detail: Some("identify respondido pelo receptor 2.4 GHz".into()),
            }),
            Err(err) => Err(RpcError::device(format!("identify via relay: {err}"))),
        }
    }

    pub fn with_keyboard<T>(
        &self,
        board: &Board,
        f: &mut dyn FnMut(&mut dyn Keyboard) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        if board.family().is_none() {
            return Err(RpcError::unsupported(format!(
                "{} é {}, que este serviço não dirige",
                board.usb(),
                board.variant
            )));
        }
        let mut keyboard = epomaker_hw::HidKeyboard::open(board.vendor_id, board.product_id)
            .map_err(|err| RpcError::device(err.to_string()))?;
        f(&mut keyboard)
    }

    pub fn with_wire<T>(
        &self,
        vendor_id: u16,
        product_id: u16,
        f: &mut dyn FnMut(&mut dyn Wire) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        let mut wire = HidWire::open(vendor_id, product_id)?;
        f(&mut wire)
    }
}

// ------------------------------------------------------------------ simulado

struct SimState {
    keyboards: BTreeMap<(u16, u16), SimulatedKeyboard>,
    wires: BTreeMap<(u16, u16), SimWire>,
}

/// Um mouse simulado: só identidade (o estado mora no [`SimWire`]).
#[derive(Clone, Debug)]
pub struct SimMouseEntry {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
}

/// Fonte de teste: um teclado em memória por placa, com estado persistente
/// entre requisições (senão um `apply` não poderia ser lido de volta).
pub struct SimSource {
    boards: Vec<Board>,
    mice: Vec<SimMouseEntry>,
    state: Mutex<SimState>,
    /// Atraso artificial por escrita, para o teste de concorrência conseguir
    /// duas sessões de escrita disputando o mutex.
    write_delay: Duration,
}

impl SimSource {
    pub fn new(boards: Vec<Board>, write_delay: Duration) -> Self {
        let mut keyboards = BTreeMap::new();
        let mut wires = BTreeMap::new();
        for board in &boards {
            keyboards.insert((board.vendor_id, board.product_id), seed_keyboard(board));
            if let Some(family) = board.family() {
                wires.insert(
                    (board.vendor_id, board.product_id),
                    SimWire::keyboard(family),
                );
            }
        }
        Self {
            boards,
            mice: Vec::new(),
            state: Mutex::new(SimState { keyboards, wires }),
            write_delay,
        }
    }

    pub fn single(board: Board, write_delay: Duration) -> Self {
        Self::new(vec![board], write_delay)
    }

    /// Acrescenta um mouse CH585 simulado (frames de DPI/perfil/sensor).
    pub fn with_mouse(mut self, vendor_id: u16, product_id: u16, model: impl Into<String>) -> Self {
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state
                .wires
                .insert((vendor_id, product_id), SimWire::mouse());
        }
        self.mice.push(SimMouseEntry {
            vendor_id,
            product_id,
            model: model.into(),
        });
        self
    }
}

/// Teclado em memória com conteúdo determinístico: cada camada tem usages
/// distintos por perfil, para um diff entre perfis não vir vazio.
fn seed_keyboard(board: &Board) -> SimulatedKeyboard {
    let family = board.family().unwrap_or(Family::Yc500);
    let mut keyboard = SimulatedKeyboard::new(family);
    let max_slot = match family {
        Family::Yc500 => 126,
        Family::Gen2 => 128,
    };
    for profile in 0..8u8 {
        for layer in [LayerKind::Base, LayerKind::Fn] {
            for slot in 0..max_slot {
                let value = match layer {
                    LayerKind::Base => KeySlot::Hid {
                        usage: 0x04u8
                            .wrapping_add(slot)
                            .wrapping_add(profile.wrapping_mul(3)),
                    },
                    LayerKind::Fn => KeySlot::Consumer {
                        usage: 0x00E9u16.wrapping_add(slot as u16),
                    },
                };
                keyboard.set_slot(Slot::new(layer, profile, slot), value);
            }
        }
    }
    keyboard.set_lighting(LedParam::new(
        2,
        Speed::from_host(1).expect("speed 1"),
        180,
        0,
        LedFlags::Fixed,
        Rgb::new(0x20, 0x40, 0x80),
    ));
    keyboard
}

/// Encaminha tudo e dorme nas escritas; só o teste de concorrência usa.
struct Delayed<'a> {
    inner: &'a mut SimulatedKeyboard,
    delay: Duration,
}

impl Keyboard for Delayed<'_> {
    fn family(&self) -> Family {
        self.inner.family()
    }

    fn read_keymap_page(&mut self, at: Page) -> Result<Vec<u8>, epomaker_ops::OpError> {
        self.inner.read_keymap_page(at)
    }

    fn write_keymap_slot(&mut self, at: Slot, value: KeySlot) -> Result<(), epomaker_ops::OpError> {
        std::thread::sleep(self.delay);
        self.inner.write_keymap_slot(at, value)
    }

    fn read_fn_page(&mut self, at: Page) -> Result<Vec<u8>, epomaker_ops::OpError> {
        self.inner.read_fn_page(at)
    }

    fn write_fn_page(&mut self, at: Page, payload: &[u8]) -> Result<(), epomaker_ops::OpError> {
        std::thread::sleep(self.delay);
        self.inner.write_fn_page(at, payload)
    }

    fn read_ledparam(&mut self) -> Result<LedParam, epomaker_ops::OpError> {
        self.inner.read_ledparam()
    }

    fn write_ledparam(&mut self, value: LedParam) -> Result<(), epomaker_ops::OpError> {
        std::thread::sleep(self.delay);
        self.inner.write_ledparam(value)
    }
}

impl SimSource {
    pub fn devices(&self) -> Vec<DeviceEntry> {
        let mut entries: Vec<DeviceEntry> = self
            .boards
            .iter()
            .map(|board| DeviceEntry {
                vendor_id: board.vendor_id,
                product_id: board.product_id,
                model: board.model.clone(),
                family: board.family_name(),
                variant: Some(board.variant),
                scope: Some(board.scope.clone()),
                confidence: "simulated".to_string(),
                attached: true,
            })
            .collect();
        for mouse in &self.mice {
            entries.push(DeviceEntry {
                vendor_id: mouse.vendor_id,
                product_id: mouse.product_id,
                model: mouse.model.clone(),
                family: "royuan-ch585",
                variant: None,
                scope: Some("ch585".to_string()),
                confidence: "simulated".to_string(),
                attached: true,
            });
        }
        entries
    }

    pub fn probe(&self, vendor_id: u16, product_id: u16) -> Result<ProbeReport, RpcError> {
        if !self
            .boards
            .iter()
            .any(|board| board.vendor_id == vendor_id && board.product_id == product_id)
        {
            return Err(RpcError::no_device(format!(
                "{vendor_id:04x}:{product_id:04x} não está anexado (simulador)"
            )));
        }
        let mut reply = vec![0u8; 64];
        reply[0] = IDENTIFY;
        reply[1] = 0x01;
        Ok(ProbeReport {
            vendor_id,
            product_id,
            transport: "direct",
            opcode: IDENTIFY,
            ok: true,
            reply: Some(reply),
            detail: Some("identify respondido pelo simulador".into()),
        })
    }

    pub fn with_keyboard<T>(
        &self,
        board: &Board,
        f: &mut dyn FnMut(&mut dyn Keyboard) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let keyboard = state
            .keyboards
            .get_mut(&(board.vendor_id, board.product_id))
            .ok_or_else(|| {
                RpcError::no_device(format!("{} não está anexado (simulador)", board.usb()))
            })?;
        if self.write_delay.is_zero() {
            f(keyboard)
        } else {
            let mut delayed = Delayed {
                inner: keyboard,
                delay: self.write_delay,
            };
            f(&mut delayed)
        }
    }

    pub fn with_wire<T>(
        &self,
        vendor_id: u16,
        product_id: u16,
        f: &mut dyn FnMut(&mut dyn Wire) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let wire = state
            .wires
            .get_mut(&(vendor_id, product_id))
            .ok_or_else(|| {
                RpcError::no_device(format!(
                    "{vendor_id:04x}:{product_id:04x} não está anexado (simulador)"
                ))
            })?;
        f(wire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_backup::ProtocolVariant;
    use std::path::Path;

    #[test]
    fn simulated_source_lists_its_board_as_attached() {
        let board = Board::new(0x3151, 0x5041, "sim", ProtocolVariant::RoyuanYc500);
        let source = SimSource::single(board, Duration::ZERO);
        let devices = source.devices();
        assert_eq!(devices.len(), 1);
        assert!(devices[0].attached);
        assert!(devices[0].board().is_some());
        let json = devices[0].to_json(Path::new("/nonexistent"));
        assert_eq!(json["backup_exists"], Value::Bool(false));
        assert_eq!(json["family"], Value::String("yc500".into()));
    }

    #[test]
    fn simulated_writes_are_visible_to_later_reads() {
        let board = Board::new(0x3151, 0x5041, "sim", ProtocolVariant::RoyuanYc500);
        let source = SimSource::single(board.clone(), Duration::ZERO);
        let at = Slot::new(LayerKind::Base, 0, 3);
        let value = KeySlot::Hid { usage: 0x66 };
        source
            .with_keyboard(&board, &mut |keyboard| {
                keyboard.write_keymap_slot(at, value)?;
                assert_eq!(keyboard.family(), Family::Yc500);
                Ok(Value::Null)
            })
            .unwrap();
        source
            .with_keyboard(&board, &mut |keyboard| {
                let (page, offset) = at.locate(Family::Yc500).unwrap();
                let bytes = keyboard.read_keymap_page(page)?;
                let slot = KeySlot::decode([
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ]);
                assert_eq!(slot, value);
                Ok(Value::Null)
            })
            .unwrap();
    }

    #[test]
    fn probing_an_unknown_board_is_a_typed_refusal() {
        let board = Board::new(0x3151, 0x5041, "sim", ProtocolVariant::RoyuanYc500);
        let source = SimSource::single(board, Duration::ZERO);
        let err = source.probe(0x1234, 0x5678).unwrap_err();
        assert_eq!(err.code, -32007);
    }
}
