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
use epomaker_registry::{Family as RegistryFamily, Registry};
use royuan_codec::{LayerKind, LedParam};
use serde_json::{json, Map, Value};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::backup_store;
use crate::board::Board;
use crate::royuan_api;
use crate::rpc::RpcError;
use crate::source::{DeviceEntry, ProbeReport, Source};

/// Métodos que o serviço responde. `watch.subscribe` é tratado pela conexão,
/// porque a resposta não termina: ela vira um fluxo de notificações.
pub const METHODS: [&str; 34] = [
    "ping",
    "version",
    "devices.list",
    "devices.probe",
    "device.state",
    "input.test",
    "screen.list",
    "screen.render",
    "system.info",
    "music.read",
    "music.configure",
    "backup.create",
    "backup.diff",
    "backup.restore",
    "keymap.apply",
    "keymap.read",
    "lighting.read",
    "lighting.apply",
    "lighting.apply.confirm",
    "mouse.read",
    "mouse.apply",
    "mouse.apply.confirm",
    "macro.list",
    "macro.read",
    "macro.apply",
    "macro.apply.confirm",
    "macro.delete",
    "fn.read",
    "settings.read",
    "settings.apply",
    "settings.apply.confirm",
    "profile.read",
    "profile.apply",
    "profile.apply.confirm",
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
    /// Configuração do ritmo de música: estado de processo, sem hardware.
    music: Mutex<crate::music::MusicState>,
    /// Sal do token de confirmação: muda a cada processo, então um token de
    /// uma execução anterior não confirma nada nesta.
    nonce: String,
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
            music: Mutex::new(crate::music::MusicState::default()),
            nonce: token_nonce(),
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
            "device.state" => self.device_state(params),
            "input.test" => self.input_test(params),
            "screen.list" => crate::screen::list_monitors(),
            "screen.render" => crate::screen::render(params),
            "system.info" => crate::system::info(params),
            "music.read" => self.music_read(),
            "music.configure" => self.music_configure(params),
            "backup.create" => self.backup_create(params),
            "backup.diff" => self.backup_diff(params),
            "backup.restore" => self.backup_restore(params),
            "keymap.apply" => self.keymap_apply(params, "keymap.apply"),
            "keymap.read" => self.keymap_read(params),
            "lighting.read" => self.lighting_read(params),
            "lighting.apply" | LIGHTING_APPLY_ALIAS => self.lighting_apply(params, method),
            "profile.read" => self.profile_read(params),
            "profile.apply" | "profile.apply.confirm" => self.profile_apply(params, method),
            "settings.read" => self.settings_read(params),
            "settings.apply" | "settings.apply.confirm" => self.settings_apply(params, method),
            "fn.read" => self.fn_read(params),
            "macro.list" => self.macro_list(params),
            "macro.read" => self.macro_read(params),
            "macro.apply" | "macro.apply.confirm" => self.macro_apply(params, method),
            "macro.delete" => self.macro_delete(params),
            "mouse.read" => self.mouse_read(params),
            "mouse.apply" | "mouse.apply.confirm" => self.mouse_apply(params, method),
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
            "methods": METHODS.as_slice(),
            "watch": WATCH_METHOD,
        })
    }

    // -------------------------------------------------------------- música

    /// `music.read`: configuração efetiva do ritmo, sem tocar em hardware.
    fn music_read(&self) -> Result<Value, RpcError> {
        let state = self.music.lock().unwrap_or_else(|e| e.into_inner());
        Ok(state.read())
    }

    /// `music.configure`: valida os oito campos do `Configure` do fornecedor
    /// e guarda a configuração no processo.
    ///
    /// Não é escrita no teclado: devolve `writes: 0`, não exige `confirm` e
    /// não passa pelo mutex de hardware. O daemon não captura áudio — quem
    /// aplica os valores na análise é o cliente.
    fn music_configure(&self, params: &Value) -> Result<Value, RpcError> {
        let mut state = self.music.lock().unwrap_or_else(|e| e.into_inner());
        state.configure(params)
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

    // ------------------------------------------------ estado e teste local

    /// Placa pedida explicitamente, ou a única anexada — inclusive um
    /// dispositivo sem caminho de escrita (o mouse), porque `device.state`
    /// descreve, não dirige.
    fn device_entry(&self, params: &Value) -> Result<DeviceEntry, RpcError> {
        let entries = self.source.devices();
        let explicit = params
            .get("vid")
            .and_then(Value::as_u64)
            .zip(params.get("pid").and_then(Value::as_u64));
        if let Some((vid, pid)) = explicit {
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
            return Ok(entry.clone());
        }
        let attached: Vec<&DeviceEntry> = entries.iter().filter(|entry| entry.attached).collect();
        match attached.len() {
            0 => Err(RpcError::no_device("nenhuma placa anexada; passe vid/pid")),
            1 => Ok(attached[0].clone()),
            _ => Err(RpcError::invalid_params(
                "mais de uma placa anexada; passe vid e pid",
            )),
        }
    }

    /// `device.state`: identidade, monitor, backup e o estado lido (perfil e
    /// iluminação) de um dispositivo. Leitura pura; um opcode em eco vira uma
    /// entrada em `errors` em vez de derrubar o retrato inteiro.
    fn device_state(&self, params: &Value) -> Result<Value, RpcError> {
        let entry = self.device_entry(params)?;
        let usb = format!("{:04x}:{:04x}", entry.vendor_id, entry.product_id);
        let board = entry.board();
        let backup = board
            .as_ref()
            .map(|board| board.backup_path(&self.cfg.backup_dir));
        let mut errors: Vec<Value> = Vec::new();
        let mut profile = Value::Null;
        let mut lighting = Value::Null;

        if let Some(board) = &board {
            if let Some(family) = board.family() {
                match self
                    .source
                    .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                        royuan_api::profile_read(wire, family)
                    }) {
                    Ok(value) => profile = value["profile"].clone(),
                    Err(error) => errors.push(json!({
                        "field": "profile", "code": error.code, "message": error.message,
                    })),
                }
            }
            match self.with_hardware(board, &format!("device.state {usb}"), |keyboard| {
                Ok(lighting_json(&keyboard.read_ledparam()?))
            }) {
                Ok(value) => lighting = value,
                Err(error) => errors.push(json!({
                    "field": "lighting", "code": error.code, "message": error.message,
                })),
            }
        }

        let capabilities: Vec<&str> = if board.is_some() {
            vec!["keymap", "lighting", "profile", "settings", "fn", "macro"]
        } else if entry.family == "royuan-ch585" {
            vec!["mouse"]
        } else {
            Vec::new()
        };
        Ok(json!({
            "usb": usb,
            "model": entry.model,
            "family": entry.family,
            "variant": entry.variant.map(|variant| variant.as_str()),
            "scope": entry.scope,
            "confidence": entry.confidence,
            "attached": entry.attached,
            "addressable": board.is_some(),
            "capabilities": capabilities,
            "backup": backup.map(|path| json!({
                "path": path.display().to_string(),
                "exists": path.exists(),
            })),
            "monitor": {
                "enabled": true,
                "interval_ms": self.cfg.watch_interval.as_millis() as u64,
                "source": "hid-enumeration",
                "subscribers": self.events.subscribers(),
            },
            "profile": profile,
            "lighting": lighting,
            "errors": errors,
            "written": false,
        }))
    }

    /// `input.test`: relatórios de entrada crus, com descritor aberto só para
    /// leitura. Nenhum frame sai daqui.
    fn input_test(&self, params: &Value) -> Result<Value, RpcError> {
        let (vendor_id, product_id) = self.ids_from(params)?;
        let request = crate::input::parse(params)?;
        let entries = self.source.devices();
        let entry = entries
            .iter()
            .find(|entry| entry.vendor_id == vendor_id && entry.product_id == product_id)
            .ok_or_else(|| {
                RpcError::no_device(format!(
                    "{vendor_id:04x}:{product_id:04x} não está no catálogo"
                ))
            })?;
        if !entry.attached {
            return Err(RpcError::no_device(format!(
                "{vendor_id:04x}:{product_id:04x} não está anexado"
            )));
        }
        match request.kind {
            crate::input::Kind::Mouse if entry.family != "royuan-ch585" => {
                return Err(RpcError::unsupported(format!(
                    "{vendor_id:04x}:{product_id:04x} é {} e não é o mouse CH585",
                    entry.family
                )))
            }
            crate::input::Kind::Keyboard if entry.family == "royuan-ch585" => {
                return Err(RpcError::unsupported(format!(
                    "{vendor_id:04x}:{product_id:04x} é o mouse CH585, não um teclado"
                )))
            }
            _ => {}
        }
        crate::input::run(
            vendor_id,
            product_id,
            entry.family,
            &request,
            self.source.mode() == "simulated",
        )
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
        let file = self.with_hardware(
            &board,
            &format!("backup.create {}", board.usb()),
            |keyboard| {
                let mut keyboard = backup_store::DynRef(keyboard);
                backup_store::capture(&mut keyboard, &board, note)
            },
        )?;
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
        let (plan, changes) = self.with_hardware(
            &board,
            &format!("backup.restore {} (planejamento)", board.usb()),
            |keyboard| {
                let current = Backup::capture(keyboard, &profile, "estado antes do restore")?;
                let current_file =
                    backup_store::file_from_ops(&current, &board, backup_store::now())?;
                let changes = epomaker_backup::diff(&current_file, &target);
                Ok((backup_store::plan_from_changes(&changes), changes))
            },
        )?;
        let plan_json = backup_store::plan_json(&plan, family);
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
            let mut error = RpcError::backup_required(&backup_path.display().to_string());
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

        let result = self.with_hardware(
            &board,
            &format!("keymap.read {}", board.usb()),
            |keyboard| {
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
            },
        )?;
        Ok(result)
    }

    // ------------------------------------------------------------ lighting

    fn lighting_read(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        self.with_hardware(
            &board,
            &format!("lighting.read {}", board.usb()),
            |keyboard| {
                let light = keyboard.read_ledparam()?;
                Ok(lighting_json(&light))
            },
        )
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

    // --------------------------------------------- perfil/settings/fn/macro

    fn family_of(&self, board: &Board) -> Result<royuan_codec::Family, RpcError> {
        board.family().ok_or_else(|| {
            RpcError::unsupported(format!(
                "{} é {} e não fala a família ROYUAN de keymap",
                board.usb(),
                board.variant
            ))
        })
    }

    fn profile_read(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let mut value = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::profile_read(wire, family)
            })?;
        value["usb"] = json!(board.usb());
        value["model"] = json!(board.model);
        Ok(value)
    }

    fn profile_apply(&self, params: &Value, method: &str) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let target = params
            .get("profile")
            .or_else(|| params.get("target"))
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::invalid_params("campo `profile` obrigatório (0..7)"))?;
        if target > 7 {
            return Err(RpcError::invalid_params("perfil fora de 0..7"));
        }
        let plan = royuan_api::profile_plan(family, target as u8)?;
        self.require_confirmation(method, &board.usb(), params, plan.clone())?;
        let _write = self.claim_write(&board.usb())?;
        let result = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::profile_apply(wire, family, target as u8)
            });
        match result {
            Ok(mut value) => {
                value["usb"] = json!(board.usb());
                value["plan"] = plan;
                self.publish_write(method, &board.usb(), 1);
                Ok(value)
            }
            Err(error) => {
                self.publish_error(method, &board.usb(), &error);
                Err(error)
            }
        }
    }

    fn settings_read(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let mut value = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::settings_read(wire, family)
            })?;
        value["usb"] = json!(board.usb());
        value["model"] = json!(board.model);
        Ok(value)
    }

    fn settings_apply(&self, params: &Value, method: &str) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let set = params
            .get("set")
            .ok_or_else(|| RpcError::invalid_params("campo `set` obrigatório"))?;
        let changes = royuan_api::settings_parse(set)?;
        let plan = royuan_api::settings_plan(family, &changes)?;
        self.require_confirmation(method, &board.usb(), params, plan.clone())?;
        let _write = self.claim_write(&board.usb())?;
        let result = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::settings_apply(wire, family, &changes)
            });
        match result {
            Ok(mut value) => {
                value["usb"] = json!(board.usb());
                value["plan"] = plan;
                self.publish_write(method, &board.usb(), changes.len());
                Ok(value)
            }
            Err(error) => {
                self.publish_error(method, &board.usb(), &error);
                Err(error)
            }
        }
    }

    fn fn_read(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let profile = self.optional_u8(params, "profile")?.unwrap_or(0);
        let os = match params.get("os").and_then(Value::as_str) {
            Some(text) => royuan_api::parse_os(text)?,
            None => royuan_codec::Os::Win,
        };
        let page = self.optional_u8(params, "page")?;
        let gap = params
            .get("gap_ms")
            .and_then(Value::as_u64)
            .unwrap_or(royuan_api::FN_GAP_MS);
        let mut value = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::fn_read(wire, family, profile, os, page, gap)
            })?;
        value["usb"] = json!(board.usb());
        value["model"] = json!(board.model);
        Ok(value)
    }

    fn macro_list(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let gap = params.get("gap_ms").and_then(Value::as_u64).unwrap_or(40);
        let mut value = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::macro_list(wire, family, gap)
            })?;
        value["usb"] = json!(board.usb());
        value["model"] = json!(board.model);
        Ok(value)
    }

    fn macro_read(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let slot = self.u8_param(params, "slot")?;
        let gap = params.get("gap_ms").and_then(Value::as_u64).unwrap_or(40);
        let mut value = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::macro_read(wire, family, slot, gap)
            })?;
        value["usb"] = json!(board.usb());
        value["model"] = json!(board.model);
        Ok(value)
    }

    fn macro_apply(&self, params: &Value, method: &str) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let slot = self.u8_param(params, "slot")?;
        let profile = self.optional_u8(params, "profile")?.unwrap_or(0);
        let text = params
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::invalid_params("campo `text` obrigatório"))?;
        let gap = params.get("gap_ms").and_then(Value::as_u64).unwrap_or(40);
        let (plan, macro_plan) = royuan_api::macro_plan(family, profile, slot, text)?;
        self.require_confirmation(method, &board.usb(), params, plan.clone())?;
        let _write = self.claim_write(&board.usb())?;
        let result = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::macro_apply(wire, family, slot, &macro_plan, gap)
            });
        match result {
            Ok(mut value) => {
                value["usb"] = json!(board.usb());
                value["plan"] = plan;
                self.publish_write(method, &board.usb(), macro_plan.frames.len());
                Ok(value)
            }
            Err(error) => {
                self.publish_error(method, &board.usb(), &error);
                Err(error)
            }
        }
    }

    fn macro_delete(&self, params: &Value) -> Result<Value, RpcError> {
        let board = self.board_from(params)?;
        let family = self.family_of(&board)?;
        let slot = self.u8_param(params, "slot")?;
        let gap = params.get("gap_ms").and_then(Value::as_u64).unwrap_or(40);
        let mut value = self
            .source
            .with_wire(board.vendor_id, board.product_id, &mut |wire| {
                royuan_api::macro_delete(wire, family, slot, gap)
            })?;
        value["usb"] = json!(board.usb());
        value["model"] = json!(board.model);
        Ok(value)
    }

    // ------------------------------------------------------------------ mouse

    /// O par USB do mouse, recusando cedo um teclado que não é CH585.
    fn mouse_ids(&self, params: &Value) -> Result<(u16, u16), RpcError> {
        let (vendor_id, product_id) = self.ids_from(params)?;
        if self.source.mode() != "simulated" {
            let registry = Registry::embedded();
            let records = registry.by_usb_ids(vendor_id, product_id);
            if !records.is_empty()
                && !records
                    .iter()
                    .any(|record| record.family() == RegistryFamily::RoyuanCh585)
            {
                return Err(RpcError::unsupported(format!(
                    "{vendor_id:04x}:{product_id:04x} não é da família CH585; \
                     os métodos mouse.* só dirigem esse codec"
                )));
            }
        }
        Ok((vendor_id, product_id))
    }

    fn mouse_read(&self, params: &Value) -> Result<Value, RpcError> {
        let (vendor_id, product_id) = self.mouse_ids(params)?;
        let profile = self.optional_u8(params, "profile")?;
        let mut value = self.source.with_wire(vendor_id, product_id, &mut |wire| {
            crate::mouse::mouse_read(wire, profile)
        })?;
        value["usb"] = json!(format!("{vendor_id:04x}:{product_id:04x}"));
        Ok(value)
    }

    fn mouse_apply(&self, params: &Value, method: &str) -> Result<Value, RpcError> {
        let (vendor_id, product_id) = self.mouse_ids(params)?;
        let usb = format!("{vendor_id:04x}:{product_id:04x}");
        let profile = self.optional_u8(params, "profile")?.unwrap_or(0);
        let range = crate::mouse::dpi_range(params)?;
        let set = params
            .get("set")
            .ok_or_else(|| RpcError::invalid_params("campo `set` obrigatório"))?;
        let (plan, mouse_plan) = crate::mouse::mouse_plan(profile, range, set)?;
        self.require_confirmation(method, &usb, params, plan.clone())?;
        let _write = self.claim_write(&usb)?;
        let result = self.source.with_wire(vendor_id, product_id, &mut |wire| {
            crate::mouse::mouse_apply(wire, &mouse_plan)
        });
        match result {
            Ok(mut value) => {
                value["usb"] = json!(usb);
                value["plan"] = plan;
                self.publish_write(method, &usb, mouse_plan.changes.len());
                Ok(value)
            }
            Err(error) => {
                self.publish_error(method, &usb, &error);
                Err(error)
            }
        }
    }

    /// Confere o token do plano contra os parâmetros atuais.
    ///
    /// O token amarra a confirmação ao pedido: qualquer campo diferente muda o
    /// hash e a confirmação é recusada. Ele muda a cada processo (sal do
    /// daemon), então não serve para confirmar depois de um restart.
    fn require_confirmation(
        &self,
        method: &str,
        usb: &str,
        params: &Value,
        plan: Value,
    ) -> Result<(), RpcError> {
        let token = self.confirmation_token(method, usb, params);
        match params.get("confirm").and_then(Value::as_str) {
            None => Err(RpcError::confirm_required_with_token(method, plan, token)),
            Some(text) if text.eq_ignore_ascii_case("yes") => {
                match params.get("token").and_then(Value::as_str) {
                    Some(given) if given == token => Ok(()),
                    _ => {
                        let error = RpcError::token_mismatch(method, plan);
                        self.publish_error(method, usb, &error);
                        Err(error)
                    }
                }
            }
            Some(text) if text == token => Ok(()),
            Some(_) => {
                let error = RpcError::token_mismatch(method, plan);
                self.publish_error(method, usb, &error);
                Err(error)
            }
        }
    }

    fn confirmation_token(&self, method: &str, usb: &str, params: &Value) -> String {
        let base = method.strip_suffix(".confirm").unwrap_or(method);
        let mut object: Map<String, Value> = params.as_object().cloned().unwrap_or_else(Map::new);
        object.remove("confirm");
        object.remove("token");
        let canonical = Value::Object(object).to_string();
        let seed = format!("{}|{base}|{usb}|{canonical}", self.nonce);
        epomaker_backup::hash::sha256_hex(seed.as_bytes())[..16].to_string()
    }

    fn publish_write(&self, method: &str, usb: &str, writes: usize) {
        self.events.publish(
            "write-applied",
            json!({ "method": method, "usb": usb, "writes": writes, "verified": true }),
        );
        self.publish_state();
    }

    fn publish_error(&self, method: &str, usb: &str, error: &RpcError) {
        let kind = error
            .data
            .as_ref()
            .and_then(|data| data.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("error");
        self.events.publish(
            "error",
            json!({
                "method": method,
                "usb": usb,
                "code": error.code,
                "kind": kind,
                "message": error.message,
            }),
        );
    }

    fn publish_state(&self) {
        let devices: Vec<Value> = self
            .device_snapshot()
            .into_iter()
            .map(|(_, data)| data)
            .collect();
        self.events.publish(
            "device-state",
            json!({ "count": devices.len(), "devices": devices }),
        );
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
        let _write = self.claim_write(&board.usb())?;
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
    fn claim_write(&self, holder: &str) -> Result<WriteGuard<'_>, RpcError> {
        let holder = holder.to_string();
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

    fn verify_identity(
        &self,
        file: &epomaker_backup::BackupFile,
        board: &Board,
    ) -> Result<(), RpcError> {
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
                    0 => Err(RpcError::no_device("nenhuma placa anexada; passe vid/pid")),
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
                    .ok_or_else(|| RpcError::invalid_params("vid não numérico"))?
                    as u16;
                let pid = array[1]
                    .as_u64()
                    .ok_or_else(|| RpcError::invalid_params("pid não numérico"))?
                    as u16;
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
            .ok_or_else(|| RpcError::invalid_params("campo `vid` obrigatório"))?
            as u16;
        let pid = params
            .get("pid")
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::invalid_params("campo `pid` obrigatório"))?
            as u16;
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

    fn optional_u8(&self, params: &Value, name: &str) -> Result<Option<u8>, RpcError> {
        params
            .get(name)
            .map(|value| {
                value
                    .as_u64()
                    .and_then(|value| u8::try_from(value).ok())
                    .ok_or_else(|| RpcError::invalid_params(format!("`{name}` fora de 0..255")))
            })
            .transpose()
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
            daemon.publish_state();
            loop {
                std::thread::sleep(interval);
                let current: BTreeSet<String> = daemon
                    .device_snapshot()
                    .into_iter()
                    .map(|(usb, _)| usb)
                    .collect();
                let mut changed = false;
                for usb in current.difference(&seen) {
                    changed = true;
                    daemon.events.publish("device-added", json!({ "usb": usb }));
                }
                for usb in seen.difference(&current) {
                    changed = true;
                    daemon
                        .events
                        .publish("device-removed", json!({ "usb": usb }));
                }
                if changed {
                    daemon.publish_state();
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

/// Sal do token: pid, instante e endereço do processo. Não precisa ser
/// criptográfico — o socket é `0600`; precisa só mudar entre execuções.
fn token_nonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let seed = format!("{}|{nanos}", std::process::id());
    epomaker_backup::hash::sha256_hex(seed.as_bytes())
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
    let speed = params.get("speed").and_then(Value::as_u64).unwrap_or(0) as u8;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::SimSource;

    fn daemon() -> Daemon {
        Daemon::new(
            Source::Sim(SimSource::new(Vec::new(), Duration::ZERO)),
            Config {
                socket_path: PathBuf::from("/tmp/epomakerd-test.sock"),
                backup_dir: PathBuf::from("/tmp/epomakerd-test-backups"),
                idle_timeout: Duration::ZERO,
                max_line: crate::rpc::MAX_LINE,
                watch_interval: Duration::from_secs(1),
            },
        )
    }

    #[test]
    fn music_methods_are_advertised() {
        assert!(METHODS.contains(&"music.read"));
        assert!(METHODS.contains(&"music.configure"));
    }

    #[test]
    fn dispatch_applies_vendor_defaults_and_reads_back() {
        let daemon = daemon();
        let first = daemon.dispatch("music.read", &json!({})).expect("read");
        assert_eq!(first["configured"], false);
        assert_eq!(first["config"]["gain"].as_f64(), Some(10.0));
        assert_eq!(first["config"]["attack_frames"].as_u64(), Some(5));

        let reply = daemon
            .dispatch("music.configure", &json!({ "gain": 12.5 }))
            .expect("configure");
        assert_eq!(reply["configured"], true);
        assert_eq!(reply["writes"], 0);
        assert_eq!(reply["config"]["gain"], 12.5);
        assert_eq!(reply["config"]["tilt_factor"], 0.5, "não enviado → padrão");

        let after = daemon.dispatch("music.read", &json!({})).expect("read");
        assert_eq!(after["configured"], true);
        assert_eq!(after["config"]["gain"], 12.5);
        assert_eq!(after["contract"]["fixed"]["num_bands"], 32);
    }

    #[test]
    fn dispatch_rejects_a_param_outside_the_vendor_range() {
        let daemon = daemon();
        let error = daemon
            .dispatch("music.configure", &json!({ "gain": 21 }))
            .expect_err("21 está fora de 1..=20");
        let data = error.data.expect("data tipado");
        assert_eq!(data["kind"], "music-param-out-of-range");
        assert_eq!(data["field"], "gain");
        // O estado não mudou.
        let read = daemon.dispatch("music.read", &json!({})).expect("read");
        assert_eq!(read["configured"], false);
    }
}
