//! O serviço: métodos, sessão de escrita e barramento de eventos.
//!
//! Três invariantes moram aqui, e todas são estruturais:
//!
//! * **Toda escrita exige `confirm: "yes"` e um backup em disco** desta placa.
//!   Sem os dois, o pedido para antes de o dispositivo ser aberto.
//! * **Uma sessão de escrita por vez.** A segunda recebe erro tipado `busy`
//!   (`-32004`) imediatamente, não uma fila silenciosa.
//! * **Um cliente que cai no meio não trava o dispositivo.** O mutex de
//!   escrita é liberado pelo `Drop` do guard, inclusive quando o `write` na
//!   conexão falha, porque nada segura o guard além do escopo do pedido.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use epomaker_ops::{apply, Backup, Keyboard, Plan, Slot};
use royuan_codec::{LayerKind, LedParam};
use serde_json::{json, Value};

use crate::backup_store;
use crate::board::Board;
use crate::rpc::RpcError;
use crate::source::{ProbeReport, Source};

/// Métodos que o serviço responde. `watch.subscribe` é tratado pela conexão,
/// porque a resposta não termina: ela vira um fluxo de notificações.
pub const METHODS: [&str; 11] = [
    "ping",
    "version",
    "devices.list",
    "devices.probe",
    "backup.create",
    "backup.diff",
    "backup.restore",
    "keymap.apply",
    "keymap.read",
    "lighting.read",
    "lighting.apply",
];

/// Alias aceito para `lighting.apply` (mesmo comportamento, mesma exigência
/// de confirmação).
pub const LIGHTING_APPLY_ALIAS: &str = "lighting.apply.confirm";

pub const WATCH_METHOD: &str = "watch.subscribe";

/// Configuração do processo, toda por variável de ambiente/flag.
#[derive(Clone, Debug)]
pub struct Config {
    pub socket_path: PathBuf,
    pub backup_dir: PathBuf,
    /// Orçamento máximo para esperar o dispositivo ficar livre. Em repouso o
    /// handle não existe: ele é aberto por requisição e fechado ao voltar.
    pub idle_timeout: Duration,
    pub max_line: usize,
    pub watch_interval: Duration,
}

impl Config {
    pub fn idle_timeout_ms(&self) -> u64 {
        self.idle_timeout.as_millis() as u64
    }
}

/// Barramento de eventos: cada assinante tem seu canal; quem fechou é podado
/// no próximo `publish` em vez de derrubar o serviço.
#[derive(Default)]
pub struct EventBus {
    subscribers: Mutex<Vec<(u64, Sender<Value>)>>,
    next: std::sync::atomic::AtomicU64,
}

impl EventBus {
    pub fn subscribe(&self) -> (u64, Receiver<Value>) {
        let (tx, rx) = channel();
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.subscribers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((id, tx));
        (id, rx)
    }

    pub fn unsubscribe(&self, id: u64) {
        self.subscribers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(other, _)| *other != id);
    }

    pub fn publish(&self, event: &str, data: Value) {
        let mut subscribers = self.subscribers.lock().unwrap_or_else(|e| e.into_inner());
        subscribers.retain(|(id, sender)| {
            sender
                .send(crate::rpc::event_notification(event, data.clone()))
                .inspect_err(|_| crate::log(&format!("assinante {id} caiu; removido")))
                .is_ok()
        });
    }

    pub fn subscribers(&self) -> usize {
        self.subscribers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }
}

pub struct Daemon {
    pub source: Source,
    pub cfg: Config,
    /// Serializa o acesso ao hardware: dois `backup.create` não podem
    /// entrelaçar páginas.
    hardware: Mutex<()>,
    /// Sessão de escrita (uma por vez), com o nome de quem segura.
    writing: AtomicBool,
    holder: Mutex<String>,
    pub events: EventBus,
    started: Instant,
}

impl Daemon {
    pub fn new(source: Source, cfg: Config) -> Self {
        Self {
            source,
            cfg,
            hardware: Mutex::new(()),
            writing: AtomicBool::new(false),
            holder: Mutex::new(String::new()),
            events: EventBus::default(),
            started: Instant::now(),
        }
    }

    pub fn uptime_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// Dispatcher dos métodos que terminam numa resposta só.
    pub fn dispatch(&self, method: &str, params: &Value) -> Result<Value, RpcError> {
        match method {
            "ping" => Ok(json!({ "pong": true, "uptime_ms": self.uptime_ms() })),
            "version" => Ok(self.version()),
            "devices.list" => self.devices_list(),
            "devices.probe" => self.devices_probe(params),
            "backup.create" => self.backup_create(params),
            "backup.diff" => self.backup_diff(params),
            "backup.restore" => self.backup_restore(params),
            "keymap.apply" => self.keymap_apply(params, "keymap.apply"),
            "keymap.read" => self.keymap_read(params),
            "lighting.read" => self.lighting_read(params),
            "lighting.apply" | LIGHTING_APPLY_ALIAS => self.lighting_apply(params, method),
            other => Err(RpcError::method_not_found(other)),
        }
    }

    pub fn version(&self) -> Value {
        json!({
            "name": "epomakerd",
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": "jsonrpc-2.0",
            "framing": "newline-delimited",
            "transport": "unix-socket",
            "socket": self.cfg.socket_path.display().to_string(),
            "backend": self.source.mode(),
            "backup_dir": self.cfg.backup_dir.display().to_string(),
            "idle_timeout_ms": self.cfg.idle_timeout_ms(),
            "max_line": self.cfg.max_line,
            "methods": METHODS,
            "watch": WATCH_METHOD,
        })
    }

    // ------------------------------------------------------------- devices

    fn devices_list(&self) -> Result<Value, RpcError> {
        let entries = self.source.devices();
        let attached = entries.iter().filter(|entry| entry.attached).count();
        let devices: Vec<Value> = entries
            .iter()
            .map(|entry| entry.to_json(&self.cfg.backup_dir))
            .collect();
        Ok(json!({
            "count": devices.len(),
            "attached": attached,
            "devices": devices,
        }))
    }

    fn devices_probe(&self, params: &Value) -> Result<Value, RpcError> {
        let (vid, pid) = self.ids_from(params)?;
        let report: ProbeReport = self.source.probe(vid, pid)?;
        Ok(report.to_json())
    }

    // -------------------------------------------------------------- backup

    fn backup_create(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let note = params
            .get("note")
            .and_then(Value::as_str)
            .unwrap_or("captura via epomakerd backup.create");
        let path = match params.get("path").and_then(Value::as_str) {
            Some(text) => PathBuf::from(text),
            None => board.backup_path(&self.cfg.backup_dir),
        };
        let file = self.with_hardware(&board, &format!("backup.create {}", board.usb()), |keyboard| {
            let mut keyboard = backup_store::DynRef(keyboard);
            backup_store::capture(&mut keyboard, &board, note)
        })?;
        let sha256 = backup_store::write_file(&file, &path)?;
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let counts = backup_store::section_counts(&file);
        let value = json!({
            "path": path.display().to_string(),
            "sha256": sha256,
            "bytes": bytes,
            "sections": counts,
            "identity": {
                "vendor_id": board.vendor_id,
                "product_id": board.product_id,
                "usb": board.usb(),
                "model": board.model,
                "variant": board.variant.as_str(),
                "family": board.family_name(),
            },
        });
        self.events.publish(
            "backup-created",
            json!({
                "path": path.display().to_string(),
                "sha256": value["sha256"],
                "usb": board.usb(),
            }),
        );
        Ok(value)
    }

    fn backup_diff(&self, params: &Value) -> Result<Value, RpcError> {
        let a = self.require_path(params, "a")?;
        let b = self.require_path(params, "b")?;
        backup_store::diff_files(&a, &b)
    }

    fn backup_restore(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let path = self.require_path(params, "path")?;
        let target = backup_store::load(&path)?;
        self.verify_identity(&target, &board)?;
        let profile = board.profile()?;
        let family = profile.family();

        // O plano é calculado lendo o estado atual — nenhuma escrita ainda.
        let (plan, changes) = self
            .with_hardware(&board, &format!("backup.restore {} (planejamento)", board.usb()), |keyboard| {
                let current = Backup::capture(keyboard, &profile, "estado antes do restore")?;
                let current_file = backup_store::file_from_ops(&current, &board, backup_store::now())?;
                let changes = epomaker_backup::diff(&current_file, &target);
                Ok((backup_store::plan_from_changes(&changes), changes))
            })?;
        let plan_json =
            backup_store::plan_json(&plan, family);
        if !self.confirmed(params) {
            return Err(RpcError::confirm_required("backup.restore", plan_json));
        }
        if plan.is_empty() {
            return Ok(json!({
                "restored": false,
                "already_at_target": true,
                "writes": 0,
                "path": path.display().to_string(),
                "plan": plan_json,
            }));
        }

        let applied = self.run_apply(&board, &profile, &plan)?;
        let summary = epomaker_backup::summarize(&changes);
        let value = json!({
            "restored": true,
            "path": path.display().to_string(),
            "sha256": backup_store::sha256_file(&path)?,
            "writes": applied.writes,
            "slots": applied.slots,
            "pages_verified": applied.pages_verified,
            "lighting": applied.lighting,
            "changes": {
                "total": summary.total,
                "slots": summary.slots,
                "lighting": summary.lighting,
            },
            "plan": plan_json,
        });
        self.events.publish(
            "write-applied",
            json!({ "method": "backup.restore", "usb": board.usb(), "writes": applied.writes }),
        );
        Ok(value)
    }

    // -------------------------------------------------------------- keymap

    fn keymap_apply(&self, params: &Value, method: &str) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let profile = board.profile()?;
        let family = profile.family();
        let layer = backup_store::parse_layer(params.get("layer"))?;
        let slot_index = self.u8_param(params, "slot")?;
        let value = backup_store::parse_value(
            params
                .get("value")
                .ok_or_else(|| RpcError::invalid_params("campo `value` obrigatório"))?,
        )?;
        let key_profile = params
            .get("profile")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .try_into()
            .map_err(|_| RpcError::invalid_params("perfil fora de 0..7"))?;
        let at = Slot::new(layer, key_profile, slot_index);
        at.locate(family)?;

        // Backup em disco desta placa: sem ele, a escrita nem é considerada.
        let backup_path = match params.get("backup").and_then(Value::as_str) {
            Some(text) => PathBuf::from(text),
            None => board.backup_path(&self.cfg.backup_dir),
        };
        let file = if backup_path.exists() {
            let loaded = backup_store::load(&backup_path)?;
            self.verify_identity(&loaded, &board)?;
            Some(loaded)
        } else {
            None
        };
        let plan = Plan::new().and_slot(at, value);
        let plan_json = backup_store::plan_json(&plan, family);
        if file.is_none() {
            let mut error =
                RpcError::backup_required(&backup_path.display().to_string());
            if let Some(data) = error.data.as_mut() {
                data["plan"] = plan_json;
            }
            return Err(error);
        }
        if !self.confirmed(params) {
            return Err(RpcError::confirm_required(method, plan_json));
        }

        let applied = self.run_apply(&board, &profile, &plan)?;
        let value = json!({
            "applied": true,
            "usb": board.usb(),
            "profile": key_profile,
            "layer": match layer { LayerKind::Base => "base", LayerKind::Fn => "fn" },
            "slot": slot_index,
            "value": backup_store::hex_bytes(&value.encode()),
            "backup": backup_path.display().to_string(),
            "writes": applied.writes,
            "pages_verified": applied.pages_verified,
            "opcodes": plan_json["opcodes"],
            "steps": plan_json["steps"],
        });
        self.events.publish(
            "write-applied",
            json!({ "method": method, "usb": board.usb(), "writes": applied.writes }),
        );
        Ok(value)
    }

    fn keymap_read(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let profile = board.profile()?;
        let family = profile.family();
        let layer = backup_store::parse_layer(params.get("layer"))?;
        let key_profile: u8 = params
            .get("profile")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .try_into()
            .map_err(|_| RpcError::invalid_params("perfil fora de 0..7"))?;
        let pages = epomaker_ops::page_count(family);
        let from = params.get("page_from").and_then(Value::as_u64).unwrap_or(0) as u8;
        let to = params
            .get("page_to")
            .and_then(Value::as_u64)
            .map(|v| v.min(u8::MAX as u64) as u8)
            .unwrap_or(pages.saturating_sub(1));
        if from > to || to >= pages {
            return Err(RpcError::invalid_params(format!(
                "faixa de páginas inválida: {from}..={to} (a família tem {pages})"
            )));
        }

        let result = self.with_hardware(&board, &format!("keymap.read {}", board.usb()), |keyboard| {
            let mut pages_json = Vec::new();
            for page in from..=to {
                let at = epomaker_ops::Page::new(layer, key_profile, page);
                let bytes = match layer {
                    LayerKind::Base => keyboard.read_keymap_page(at)?,
                    LayerKind::Fn => keyboard.read_fn_page(at)?,
                };
                let mut slots = Vec::new();
                let first_slot = page as usize * 14;
                for (index, chunk) in bytes.chunks_exact(4).enumerate() {
                    let slot_index = first_slot + index;
                    if slot_index >= epomaker_backup::SLOTS_PER_LAYER {
                        break;
                    }
                    let mut raw = [0u8; 4];
                    raw.copy_from_slice(chunk);
                    slots.push(json!({
                        "slot": slot_index,
                        "bytes": backup_store::hex_bytes(&raw),
                    }));
                }
                pages_json.push(json!({
                    "layer": match layer { LayerKind::Base => "base", LayerKind::Fn => "fn" },
                    "profile": key_profile,
                    "page": page,
                    "length": bytes.len(),
                    "bytes": backup_store::hex_bytes(&bytes),
                    "slots": slots,
                }));
            }
            Ok(json!({
                "usb": board.usb(),
                "family": board.family_name(),
                "layer": match layer { LayerKind::Base => "base", LayerKind::Fn => "fn" },
                "profile": key_profile,
                "page_from": from,
                "page_to": to,
                "pages": pages_json,
            }))
        })?;
        Ok(result)
    }

    // ------------------------------------------------------------ lighting

    fn lighting_read(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        self.with_hardware(&board, &format!("lighting.read {}", board.usb()), |keyboard| {
            let light = keyboard.read_ledparam()?;
            Ok(lighting_json(&light))
        })
    }

    fn lighting_apply(&self, params: &Value, method: &str) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let profile = board.profile()?;
        let family = profile.family();
        let light = lighting_from_params(params)?;
        let backup_path = match params.get("backup").and_then(Value::as_str) {
            Some(text) => PathBuf::from(text),
            None => board.backup_path(&self.cfg.backup_dir),
        };
        let plan = Plan::new().and_lighting(light);
        let plan_json = backup_store::plan_json(&plan, family);
        if !backup_path.exists() {
            let mut error = RpcError::backup_required(&backup_path.display().to_string());
            if let Some(data) = error.data.as_mut() {
                data["plan"] = plan_json;
            }
            return Err(error);
        }
        backup_store::load(&backup_path).and_then(|file| self.verify_identity(&file, &board))?;
        if !self.confirmed(params) {
            return Err(RpcError::confirm_required(method, plan_json));
        }
        let applied = self.run_apply(&board, &profile, &plan)?;
        self.events.publish(
            "write-applied",
            json!({ "method": method, "usb": board.usb(), "writes": applied.writes }),
        );
        Ok(json!({
            "applied": true,
            "usb": board.usb(),
            "lighting": lighting_json(&light),
            "backup": backup_path.display().to_string(),
            "writes": applied.writes,
            "pages_verified": applied.pages_verified,
            "opcodes": plan_json["opcodes"],
        }))
    }

    // ------------------------------------------------------ escrita/auxílio

    /// Captura o estado atual em disco e chama a invariante de `epomaker-ops`.
    fn run_apply(
        &self,
        board: &Board,
        profile: &epomaker_ops::BoardProfile,
        plan: &Plan,
    ) -> Result<AppliedOut, RpcError> {
        // Ordem fixa: sessão de escrita, depois o portão de hardware. Uma
        // leitura concorrente espera; uma segunda escrita recebe `busy` sem
        // esperar nada.
        let _write = self.claim_write(board)?;
        let _hardware = self.lock_with_deadline(
            &self.hardware,
            self.cfg.idle_timeout,
            &format!("hardware ({})", board.usb()),
        )?;
        let safety = self.cfg.backup_dir.join(format!(
            "{}.pre-write.ops.json",
            board.usb().replace(':', "-")
        ));
        if let Some(parent) = safety.parent() {
            std::fs::create_dir_all(parent).map_err(|err| {
                RpcError::io(format!("não consigo criar {}: {err}", parent.display()))
            })?;
        }
        let result = self
            .source
            .with_keyboard(board, &mut |keyboard: &mut dyn Keyboard| {
                let mut keyboard = backup_store::DynRef(keyboard);
                let current = Backup::capture(&mut keyboard, profile, "antes da escrita")?;
                current
                    .save(&safety)
                    .map_err(|err| RpcError::io(err.to_string()))?;
                let applied = apply(&mut keyboard, profile, plan, &current, &safety)?;
                Ok(json!({
                    "writes": applied.writes,
                    "slots": applied.slots,
                    "pages_verified": applied.pages_verified,
                    "lighting": applied.lighting,
                }))
            })?;
        Ok(AppliedOut {
            writes: result["writes"].as_u64().unwrap_or(0) as usize,
            slots: result["slots"].as_u64().unwrap_or(0) as usize,
            pages_verified: result["pages_verified"].as_u64().unwrap_or(0) as usize,
            lighting: result["lighting"].as_bool().unwrap_or(false),
        })
    }

    /// Reivindica a sessão de escrita. O guard libera no `Drop`, então nem um
    /// cliente que desconecta no meio deixa o dispositivo travado.
    fn claim_write(&self, board: &Board) -> Result<WriteGuard<'_>, RpcError> {
        let holder = format!("{}", board.usb());
        if self
            .writing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            let current = self
                .holder
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            return Err(RpcError::busy(if current.is_empty() {
                "outra conexão"
            } else {
                current.as_str()
            }));
        }
        *self.holder.lock().unwrap_or_else(|e| e.into_inner()) = holder;
        Ok(WriteGuard { daemon: self })
    }

    /// Espera o hardware ficar livre por até `idle_timeout`; um pedido que
    /// segura o dispositivo além disso recebe `busy` em vez de pendurar a
    /// conexão para sempre.
    fn with_hardware<T>(
        &self,
        board: &Board,
        what: &str,
        mut f: impl FnMut(&mut dyn Keyboard) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        let _guard = self.lock_with_deadline(&self.hardware, self.cfg.idle_timeout, what)?;
        self.source.with_keyboard(board, &mut f)
    }

    fn lock_with_deadline<'a, T>(
        &'a self,
        mutex: &'a Mutex<T>,
        budget: Duration,
        what: &str,
    ) -> Result<MutexGuard<'a, T>, RpcError> {
        let start = Instant::now();
        loop {
            match mutex.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                    return Ok(poisoned.into_inner())
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    if start.elapsed() >= budget {
                        return Err(RpcError::busy(what));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    fn confirmed(&self, params: &Value) -> bool {
        params
            .get("confirm")
            .and_then(Value::as_str)
            .map(|text| text.eq_ignore_ascii_case("yes"))
            .unwrap_or(false)
    }

    fn verify_identity(&self, file: &epomaker_backup::BackupFile, board: &Board) -> Result<(), RpcError> {
        let want = board.identity();
        if file.device.same_model(&want) {
            return Ok(());
        }
        let fields = want.differences(&file.device).join(", ");
        Err(RpcError::identity_mismatch(
            describe_identity(&want),
            describe_identity(&file.device),
            if fields.is_empty() {
                "modelo".to_string()
            } else {
                fields
            },
        ))
    }

    /// Placa pedida explicitamente, ou a única anexada.
    fn board_from(&self, params: &Value) -> Result<Board, RpcError> {
        let explicit = params
            .get("vid")
            .and_then(Value::as_u64)
            .zip(params.get("pid").and_then(Value::as_u64));
        let entries = self.source.devices();
        let addressable = || {
            entries
                .iter()
                .filter(|entry| entry.attached)
                .filter_map(|entry| entry.board())
        };
        match explicit {
            Some((vid, pid)) => {
                let vid = vid as u16;
                let pid = pid as u16;
                let entry = entries
                    .iter()
                    .find(|entry| entry.vendor_id == vid && entry.product_id == pid)
                    .ok_or_else(|| {
                        RpcError::no_device(format!("{vid:04x}:{pid:04x} não está no catálogo"))
                    })?;
                if !entry.attached {
                    return Err(RpcError::no_device(format!(
                        "{vid:04x}:{pid:04x} não está anexado"
                    )));
                }
                entry.board().ok_or_else(|| {
                    RpcError::unsupported(format!(
                        "{vid:04x}:{pid:04x} é {} e não tem caminho de escrita ROYUAN",
                        entry.family
                    ))
                })
            }
            None => {
                let boards: Vec<Board> = addressable().collect();
                match boards.len() {
                    0 => Err(RpcError::no_device(
                        "nenhuma placa anexada; passe vid/pid",
                    )),
                    1 => Ok(boards.into_iter().next().expect("uma placa")),
                    _ => Err(RpcError::invalid_params(
                        "mais de uma placa anexada; passe vid e pid",
                    )),
                }
            }
        }
    }

    fn ids_from(&self, params: &Value) -> Result<(u16, u16), RpcError> {
        if let Some(array) = params.as_array() {
            if array.len() == 2 {
                let vid = array[0]
                    .as_u64()
                    .ok_or_else(|| RpcError::invalid_params("vid não numérico"))? as u16;
                let pid = array[1]
                    .as_u64()
                    .ok_or_else(|| RpcError::invalid_params("pid não numérico"))? as u16;
                return Ok((vid, pid));
            }
        }
        if let Some(text) = params.get("usb").and_then(Value::as_str) {
            let (vid, pid) = text
                .split_once([':', '-'])
                .ok_or_else(|| RpcError::invalid_params("usb espera VID:PID"))?;
            return Ok((
                u16::from_str_radix(vid.trim_start_matches("0x"), 16)
                    .map_err(|_| RpcError::invalid_params("vid inválido"))?,
                u16::from_str_radix(pid.trim_start_matches("0x"), 16)
                    .map_err(|_| RpcError::invalid_params("pid inválido"))?,
            ));
        }
        let vid = params
            .get("vid")
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::invalid_params("campo `vid` obrigatório"))? as u16;
        let pid = params
            .get("pid")
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::invalid_params("campo `pid` obrigatório"))? as u16;
        Ok((vid, pid))
    }

    fn u8_param(&self, params: &Value, name: &str) -> Result<u8, RpcError> {
        params
            .get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::invalid_params(format!("campo `{name}` obrigatório")))
            .and_then(|value| {
                u8::try_from(value)
                    .map_err(|_| RpcError::invalid_params(format!("`{name}` fora de 0..255")))
            })
    }

    fn require_path(&self, params: &Value, name: &str) -> Result<PathBuf, RpcError> {
        params
            .get(name)
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .ok_or_else(|| RpcError::invalid_params(format!("campo `{name}` obrigatório")))
    }

    /// Snapshot de dispositivos para o primeiro evento de um assinante.
    pub fn device_snapshot(&self) -> Vec<(String, Value)> {
        self.source
            .devices()
            .into_iter()
            .filter(|entry| entry.attached)
            .map(|entry| {
                let usb = format!("{:04x}:{:04x}", entry.vendor_id, entry.product_id);
                (
                    usb.clone(),
                    json!({ "usb": usb, "model": entry.model, "family": entry.family }),
                )
            })
            .collect()
    }

    /// Sonda periódica de anexados: publica `device-added`/`device-removed`.
    pub fn spawn_watcher(self: &Arc<Self>) -> std::thread::JoinHandle<()> {
        let daemon = Arc::clone(self);
        let interval = daemon.cfg.watch_interval;
        std::thread::spawn(move || {
            let mut seen: BTreeSet<String> = daemon
                .device_snapshot()
                .into_iter()
                .map(|(usb, _)| usb)
                .collect();
            for (usb, data) in daemon.device_snapshot() {
                daemon.events.publish("device-added", data);
                crate::log(&format!("dispositivo anexado: {usb}"));
            }
            loop {
                std::thread::sleep(interval);
                let current: BTreeSet<String> = daemon
                    .device_snapshot()
                    .into_iter()
                    .map(|(usb, _)| usb)
                    .collect();
                for usb in current.difference(&seen) {
                    daemon
                        .events
                        .publish("device-added", json!({ "usb": usb }));
                }
                for usb in seen.difference(&current) {
                    daemon
                        .events
                        .publish("device-removed", json!({ "usb": usb }));
                }
                seen = current;
            }
        })
    }
}

/// Resultado resumido de uma escrita confirmada.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppliedOut {
    pub writes: usize,
    pub slots: usize,
    pub pages_verified: usize,
    pub lighting: bool,
}

/// Guard que libera a sessão de escrita no `Drop`, inclusive em panic ou
/// desconexão do cliente.
struct WriteGuard<'a> {
    daemon: &'a Daemon,
}

impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        *self.daemon.holder.lock().unwrap_or_else(|e| e.into_inner()) = String::new();
        self.daemon.writing.store(false, Ordering::Release);
    }
}

fn describe_identity(identity: &epomaker_backup::DeviceIdentity) -> String {
    format!(
        "{:04x}:{:04x} {} [{}]",
        identity.vendor_id, identity.product_id, identity.model, identity.variant
    )
}

pub fn lighting_json(light: &LedParam) -> Value {
    let rgb = light.rgb;
    json!({
        "mode": light.mode,
        "speed": light.speed.host(),
        "brightness": light.brightness,
        "option": light.option,
        "flags": light.flags.code(),
        "color": format!("{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b),
        "rgb": [rgb.r, rgb.g, rgb.b],
    })
}

fn lighting_from_params(params: &Value) -> Result<LedParam, RpcError> {
    let mode = params
        .get("mode")
        .and_then(Value::as_u64)
        .ok_or_else(|| RpcError::invalid_params("campo `mode` obrigatório"))? as u8;
    let speed = params
        .get("speed")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u8;
    let brightness = params
        .get("brightness")
        .and_then(Value::as_u64)
        .unwrap_or(128) as u8;
    let option = params.get("option").and_then(Value::as_u64).unwrap_or(0) as u8;
    let flags = params.get("flags").and_then(Value::as_u64).unwrap_or(7) as u8;
    let color = match params.get("color") {
        Some(Value::Array(values)) if values.len() == 3 => [
            values[0].as_u64().unwrap_or(0) as u8,
            values[1].as_u64().unwrap_or(0) as u8,
            values[2].as_u64().unwrap_or(0) as u8,
        ],
        Some(Value::String(text)) => {
            let cleaned = text.trim_start_matches('#');
            if cleaned.len() != 6 {
                return Err(RpcError::invalid_params("color espera RRGGBB ou [r,g,b]"));
            }
            [
                u8::from_str_radix(&cleaned[0..2], 16)
                    .map_err(|_| RpcError::invalid_params("cor inválida"))?,
                u8::from_str_radix(&cleaned[2..4], 16)
                    .map_err(|_| RpcError::invalid_params("cor inválida"))?,
                u8::from_str_radix(&cleaned[4..6], 16)
                    .map_err(|_| RpcError::invalid_params("cor inválida"))?,
            ]
        }
        _ => [0, 0, 0],
    };
    let speed = royuan_codec::Speed::from_host(speed)
        .map_err(|err| RpcError::invalid_params(format!("velocidade inválida: {err}")))?;
    Ok(LedParam::new(
        mode,
        speed,
        brightness,
        option,
        royuan_codec::LedFlags::from_code(flags),
        royuan_codec::Rgb::new(color[0], color[1], color[2]),
    ))
}
