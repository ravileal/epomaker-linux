//! Perfil, settings, camada Fn e macros: os frames avulsos do teclado ROYUAN.
//!
//! Todos os frames vêm do `royuan-codec`; nada aqui inventa layout. A
//! disciplina é a mesma dos comandos da CLI e a mesma do `lighting`:
//!
//! * o **plano** mostra cada frame em hex e não envia nada;
//! * a escrita é um frame (ou uma página) por mudança, com 10 ms antes e
//!   100 ms depois;
//! * o valor é relido e comparado; divergência é erro, não aviso.
//!
//! O token de confirmação e o mutex de escrita ficam no serviço, não aqui.

use epomaker_hid::packet;
use royuan_codec::config;
use royuan_codec::fn_layer::{encode_fn_page, fn_read_frames, FnLayer, FnPage, FN_PAGES};
use royuan_codec::keymap::{KeySlot, LayerKind, SlotMeaning};
use royuan_codec::macro_blob::{
    encode_macro_read, join_macro_pages, macro_page_is_terminal, MACRO_READ_PAGES,
};
use royuan_codec::macro_edit::{key_name, Macro, MacroBlock, MACRO_SLOTS};
use royuan_codec::opcodes::{Family, Os};
use royuan_codec::read::{decode_debounce, Framing, KbOption, SleepTime};
use serde_json::{json, Value};

use crate::rpc::RpcError;
use crate::wire::{head_hex, hex, read_checked, sleep_ms, Report, Wire};

pub const READ_SETTLE_MS: u64 = 30;
pub const WRITE_GAP_BEFORE_MS: u64 = 10;
pub const WRITE_GAP_AFTER_MS: u64 = 100;
pub const FN_GAP_MS: u64 = 40;

fn codec(message: impl std::fmt::Display) -> RpcError {
    RpcError::invalid_params(format!("codec: {message}"))
}

fn is_unsupported(error: &RpcError) -> bool {
    error.code == -32009
}

// ===================================================================== perfil

pub fn profile_read(wire: &mut dyn Wire, family: Family) -> Result<Value, RpcError> {
    let request = packet(family.profile_get(), &[]);
    let reply = read_checked(wire, &request, "GET_PROFILE")?;
    let profile = parse_profile_reply(family, &reply)?;
    Ok(json!({
        "family": family.name(),
        "profile": profile,
        "frames": { "get": head_hex(&request), "reply": head_hex(&reply) },
    }))
}

/// O perfil é o byte 1 nas duas famílias; `royuan_codec::read::decode_profile`
/// só conhece o opcode `0x84` do gen2, então o yc500 (`0x85`) é lido aqui.
fn parse_profile_reply(family: Family, reply: &Report) -> Result<u8, RpcError> {
    if reply[0] != family.profile_get() {
        return Err(RpcError::device(format!(
            "GET_PROFILE respondeu 0x{:02x}, esperava 0x{:02x}",
            reply[0],
            family.profile_get()
        )));
    }
    let profile = reply[1];
    if profile > 7 {
        return Err(RpcError::device(format!(
            "GET_PROFILE devolveu perfil {profile}, fora de 0..7"
        )));
    }
    Ok(profile)
}

pub fn profile_plan(family: Family, target: u8) -> Result<Value, RpcError> {
    if target > 7 {
        return Err(RpcError::invalid_params("perfil fora de 0..7"));
    }
    let get = packet(family.profile_get(), &[]);
    let set = config::encode_set_profile(family, target).map_err(codec)?;
    Ok(json!({
        "kind": "profile",
        "family": family.name(),
        "target": target,
        "writes": 1,
        "reads": 2,
        "frames": {
            "before": head_hex(&get),
            "write": head_hex(&set),
            "verify": head_hex(&get),
        },
        "opcodes": {
            "get": format!("{:#04x}", family.profile_get()),
            "set": format!("{:#04x}", family.profile_set()),
        },
        "steps": [
            { "kind": "read", "command": "GET_PROFILE", "frame": head_hex(&get) },
            { "kind": "write", "command": "SET_PROFILE", "frame": head_hex(&set) },
            { "kind": "read", "command": "GET_PROFILE", "frame": head_hex(&get) },
        ],
    }))
}

pub fn profile_apply(wire: &mut dyn Wire, family: Family, target: u8) -> Result<Value, RpcError> {
    if target > 7 {
        return Err(RpcError::invalid_params("perfil fora de 0..7"));
    }
    let get = packet(family.profile_get(), &[]);
    let before = match read_checked(wire, &get, "GET_PROFILE") {
        Ok(reply) => parse_profile_reply(family, &reply).ok(),
        // O eco do "antes" é tolerado: perfil 0 é byte-idêntico ao pedido.
        Err(error) if is_unsupported(&error) => None,
        Err(error) => return Err(error),
    };
    let set = config::encode_set_profile(family, target).map_err(codec)?;
    wire.send(&set, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
    let reply = read_checked(wire, &get, "GET_PROFILE")?;
    let after = parse_profile_reply(family, &reply)?;
    if after != target {
        return Err(RpcError::verification_failed(
            "profile.apply",
            format!("perfil {target}"),
            format!("perfil {after}"),
            json!({ "frame": head_hex(&set), "read_back": head_hex(&reply) }),
        ));
    }
    Ok(json!({
        "applied": true,
        "family": family.name(),
        "before": before,
        "profile": after,
        "writes": 1,
        "verified": true,
        "frame": head_hex(&set),
        "read_back": head_hex(&reply),
    }))
}

// =================================================================== settings

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingChange {
    Debounce(u8),
    Sleep(SleepTime),
    AutoOs(bool),
    KbOption([u8; 5]),
}

impl SettingChange {
    pub fn label(&self) -> String {
        match self {
            SettingChange::Debounce(value) => format!("debounce={value}"),
            SettingChange::Sleep(sleep) => format!(
                "sleeptime={},{},{},{}",
                sleep.time_bt, sleep.time_24, sleep.deep_bt, sleep.deep_24
            ),
            SettingChange::AutoOs(value) => format!("autoos={}", u8::from(*value)),
            SettingChange::KbOption(raw) => format!("kboption={}", hex(raw)),
        }
    }

    pub fn get_command(&self) -> &'static str {
        match self {
            SettingChange::Debounce(_) => "GET_DEBOUNCE",
            SettingChange::Sleep(_) => "GET_SLEEPTIME",
            SettingChange::AutoOs(_) => "GET_AUTOOS",
            SettingChange::KbOption(_) => "GET_KBOPTION",
        }
    }

    pub fn set_command(&self) -> &'static str {
        match self {
            SettingChange::Debounce(_) => "SET_DEBOUNCE",
            SettingChange::Sleep(_) => "SET_SLEEPTIME",
            SettingChange::AutoOs(_) => "SET_AUTOOS",
            SettingChange::KbOption(_) => "SET_KBOPTION",
        }
    }

    pub fn get_frame(&self, family: Family) -> Report {
        match self {
            SettingChange::Debounce(_) => packet(family.debounce_get(), &[]),
            SettingChange::Sleep(_) => packet(family.sleep_get(), &[]),
            SettingChange::AutoOs(_) => packet(family.auto_os_get(), &[]),
            SettingChange::KbOption(_) => packet(family.options_get(), &[]),
        }
    }

    pub fn set_frame(&self, family: Family) -> Result<Report, RpcError> {
        match self {
            SettingChange::Debounce(value) => {
                config::encode_set_debounce(family, *value).map_err(codec)
            }
            SettingChange::Sleep(sleep) => {
                config::encode_set_sleeptime(family, sleep).map_err(codec)
            }
            SettingChange::AutoOs(value) => config::encode_set_auto_os(*value).map_err(codec),
            SettingChange::KbOption(raw) => {
                let option = KbOption {
                    system: Os::from_vendor_byte(raw[0]).unwrap_or(Os::Win),
                    fn_index: raw[1],
                    anti_mistouch: raw[2] != 0,
                    rt_stab: raw[3].min(5) * 25,
                    wasd_swap: raw[4] != 0,
                };
                config::encode_set_kboption(family, &option)
                    .map_err(|error| RpcError::unsupported(format!("SET_KBOPTION: {error}")))
            }
        }
    }

    /// Bytes com significado no frame; o resto é padding do report de 64.
    pub fn used(&self) -> usize {
        match self {
            SettingChange::Sleep(_) => 16,
            _ => 8,
        }
    }

    /// Lê o valor e devolve o JSON do protocolo.
    pub fn read(&self, wire: &mut dyn Wire, family: Family) -> Result<Value, RpcError> {
        let request = self.get_frame(family);
        let reply = read_checked(wire, &request, self.get_command())?;
        match self {
            SettingChange::Debounce(_) => {
                let value = decode_debounce(family, &reply).map_err(codec)?;
                Ok(json!(value))
            }
            SettingChange::Sleep(_) => {
                if reply[0] != family.sleep_get() {
                    return Err(RpcError::device(format!(
                        "GET_SLEEPTIME respondeu 0x{:02x}, esperava 0x{:02x}",
                        reply[0],
                        family.sleep_get()
                    )));
                }
                let word = |at: usize| u16::from_le_bytes([reply[at], reply[at + 1]]);
                Ok(json!([word(8), word(10), word(12), word(14)]))
            }
            SettingChange::AutoOs(_) => Ok(json!(config::decode_auto_os(&reply).map_err(codec)?)),
            SettingChange::KbOption(_) => {
                if reply[0] != family.options_get() {
                    return Err(RpcError::device(format!(
                        "GET_KBOPTION respondeu 0x{:02x}, esperava 0x{:02x}",
                        reply[0],
                        family.options_get()
                    )));
                }
                // Mesmo mapeamento do `KbOption::decode`, que só conhece o
                // opcode 0x89 do gen2.
                let rt = if reply[4] > 5 { 0 } else { reply[4] };
                Ok(json!([
                    reply[1],
                    reply[2],
                    u8::from(reply[3] != 0),
                    rt,
                    u8::from(reply[5] == 1),
                ]))
            }
        }
    }

    pub fn matches(&self, value: &Value) -> bool {
        match self {
            SettingChange::Debounce(target) => value.as_u64() == Some(u64::from(*target)),
            SettingChange::Sleep(target) => {
                let want = [
                    target.time_bt,
                    target.time_24,
                    target.deep_bt,
                    target.deep_24,
                ];
                value.as_array().is_some_and(|values| {
                    values.len() == 4
                        && values
                            .iter()
                            .zip(want)
                            .all(|(seen, want)| seen.as_u64() == Some(u64::from(want)))
                })
            }
            SettingChange::AutoOs(target) => value.as_bool() == Some(*target),
            SettingChange::KbOption(target) => {
                let want: Vec<u64> = target.iter().map(|byte| u64::from(*byte)).collect();
                value
                    .as_array()
                    .is_some_and(|values| values.iter().filter_map(Value::as_u64).eq(want))
            }
        }
    }

    pub fn target_json(&self) -> Value {
        match self {
            SettingChange::Debounce(value) => json!(value),
            SettingChange::Sleep(sleep) => {
                json!([sleep.time_bt, sleep.time_24, sleep.deep_bt, sleep.deep_24])
            }
            SettingChange::AutoOs(value) => json!(value),
            SettingChange::KbOption(raw) => json!(raw.to_vec()),
        }
    }
}

pub fn settings_parse(set: &Value) -> Result<Vec<SettingChange>, RpcError> {
    let object = set
        .as_object()
        .ok_or_else(|| RpcError::invalid_params("`set` tem de ser um objeto"))?;
    let mut changes = Vec::new();
    for (key, value) in object {
        let change = match key.as_str() {
            "debounce" => SettingChange::Debounce(
                value
                    .as_u64()
                    .filter(|value| *value <= 255)
                    .ok_or_else(|| RpcError::invalid_params("debounce espera 0..255"))?
                    as u8,
            ),
            "sleeptime" => SettingChange::Sleep(parse_sleep(value)?),
            "autoos" => SettingChange::AutoOs(match value {
                Value::Bool(flag) => *flag,
                Value::Number(number) => number.as_u64().is_some_and(|v| v != 0),
                _ => return Err(RpcError::invalid_params("autoos espera 0|1 ou booleano")),
            }),
            "kboption" => SettingChange::KbOption(parse_kboption(value)?),
            other => {
                return Err(RpcError::invalid_params(format!(
                    "setting desconhecido `{other}`; use debounce, sleeptime, autoos ou kboption"
                )))
            }
        };
        changes.push(change);
    }
    if changes.is_empty() {
        return Err(RpcError::invalid_params("`set` vazio: nada a escrever"));
    }
    Ok(changes)
}

fn parse_sleep(value: &Value) -> Result<SleepTime, RpcError> {
    let words: Vec<u16> = match value {
        Value::Number(number) => {
            let value = number
                .as_u64()
                .filter(|value| *value <= u16::MAX as u64)
                .ok_or_else(|| RpcError::invalid_params("sleeptime fora de 0..65535"))?
                as u16;
            vec![value; 4]
        }
        Value::String(text) => text
            .split(',')
            .map(|part| {
                part.trim()
                    .parse::<u16>()
                    .map_err(|_| RpcError::invalid_params(format!("sleeptime inválido: {text}")))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Value::Array(values) => values
            .iter()
            .map(|value| {
                value
                    .as_u64()
                    .filter(|value| *value <= u16::MAX as u64)
                    .map(|value| value as u16)
                    .ok_or_else(|| RpcError::invalid_params("sleeptime: valor fora de 0..65535"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => {
            return Err(RpcError::invalid_params(
                "sleeptime espera N, \"a,b,c,d\" ou [a,b,c,d]",
            ))
        }
    };
    if words.len() != 4 {
        return Err(RpcError::invalid_params(format!(
            "sleeptime espera 4 temporizadores (BT, 2.4G, repouso BT, repouso 2.4G); vieram {}",
            words.len()
        )));
    }
    Ok(SleepTime {
        time_bt: words[0],
        time_24: words[1],
        deep_bt: words[2],
        deep_24: words[3],
    })
}

fn parse_kboption(value: &Value) -> Result<[u8; 5], RpcError> {
    let bytes: Vec<u8> = match value {
        Value::String(text) => {
            let cleaned: String = text
                .chars()
                .filter(|c| !matches!(c, ' ' | ',' | '-' | ':'))
                .collect();
            if cleaned.len() != 10 || !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(RpcError::invalid_params(
                    "kboption espera exatamente cinco bytes em hex",
                ));
            }
            (0..5)
                .map(|index| {
                    u8::from_str_radix(&cleaned[index * 2..index * 2 + 2], 16)
                        .map_err(|_| RpcError::invalid_params("kboption inválido"))
                })
                .collect::<Result<Vec<_>, _>>()?
        }
        Value::Array(values) if values.len() == 5 => values
            .iter()
            .map(|value| {
                value
                    .as_u64()
                    .filter(|value| *value <= 255)
                    .map(|value| value as u8)
                    .ok_or_else(|| RpcError::invalid_params("kboption: byte fora de 0..255"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => {
            return Err(RpcError::invalid_params(
                "kboption espera cinco bytes em hex ou [os,fn,anti,rt,wasd]",
            ))
        }
    };
    let mut raw = [0u8; 5];
    raw.copy_from_slice(&bytes);
    Ok(raw)
}

/// Leitura de todos os settings; um opcode em eco vira uma entrada em
/// `unsupported`, não derruba as outras leituras.
pub fn settings_read(wire: &mut dyn Wire, family: Family) -> Result<Value, RpcError> {
    let probes = [
        SettingChange::Debounce(0),
        SettingChange::Sleep(SleepTime::vendor_default()),
        SettingChange::AutoOs(false),
        SettingChange::KbOption([0; 5]),
    ];
    let mut values = serde_json::Map::new();
    let mut frames = serde_json::Map::new();
    let mut unsupported = serde_json::Map::new();
    for probe in &probes {
        let key = probe
            .get_command()
            .trim_start_matches("GET_")
            .to_ascii_lowercase();
        frames.insert(key.clone(), json!(head_hex(&probe.get_frame(family))));
        match probe.read(wire, family) {
            Ok(value) => {
                values.insert(key, value);
            }
            Err(error) if is_unsupported(&error) => {
                unsupported.insert(key, json!(error.message));
            }
            Err(error) => return Err(error),
        }
        sleep_ms(READ_SETTLE_MS.min(10));
    }
    Ok(json!({
        "family": family.name(),
        "values": values,
        "frames": frames,
        "unsupported": unsupported,
    }))
}

pub fn settings_plan(family: Family, changes: &[SettingChange]) -> Result<Value, RpcError> {
    let mut steps = Vec::new();
    for change in changes {
        let get = change.get_frame(family);
        let set = change.set_frame(family)?;
        steps.push(json!({
            "setting": change.label(),
            "command": change.set_command(),
            "get_command": change.get_command(),
            "get_frame": head_hex(&get),
            "frame": hex(&set[..change.used()]),
            "write_opcode": format!("{:#04x}", set[0]),
        }));
    }
    Ok(json!({
        "kind": "settings",
        "family": family.name(),
        "writes": changes.len(),
        "steps": steps,
        "opcodes": {
            "write": changes.iter().map(|change| format!("{:#04x}", change.set_frame(family).map(|f| f[0]).unwrap_or(0))).collect::<Vec<_>>(),
            "verify": changes.iter().map(|change| format!("{:#04x}", change.get_frame(family)[0])).collect::<Vec<_>>(),
        },
    }))
}

/// Executa cada mudança: antes (tolerante), escrita, leitura de volta estrita.
pub fn settings_apply(
    wire: &mut dyn Wire,
    family: Family,
    changes: &[SettingChange],
) -> Result<Value, RpcError> {
    let mut results = Vec::new();
    for change in changes {
        let before = match change.read(wire, family) {
            Ok(value) => Some(value),
            Err(error) if is_unsupported(&error) => None,
            Err(error) => return Err(error),
        };
        let frame = change.set_frame(family)?;
        let frame_hex = hex(&frame[..change.used()]);
        wire.send(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
        let after = change.read(wire, family)?;
        if !change.matches(&after) {
            return Err(RpcError::verification_failed(
                "settings.apply",
                format!("{} = {}", change.label(), change.target_json()),
                format!("{} = {after}", change.label()),
                json!({ "frame": frame_hex, "before": before, "read_back": after }),
            ));
        }
        results.push(json!({
            "setting": change.label(),
            "command": change.set_command(),
            "before": before,
            "after": after,
            "frame": frame_hex,
            "verified": true,
        }));
        sleep_ms(READ_SETTLE_MS);
    }
    Ok(json!({
        "applied": true,
        "family": family.name(),
        "writes": changes.len(),
        "results": results,
    }))
}

// ========================================================================= Fn

pub fn parse_os(text: &str) -> Result<Os, RpcError> {
    match text.to_ascii_lowercase().as_str() {
        "win" | "windows" => Ok(Os::Win),
        "mac" | "macos" => Ok(Os::Mac),
        "ios" => Ok(Os::Ios),
        "android" => Ok(Os::Android),
        other => Err(RpcError::invalid_params(format!(
            "os `{other}` desconhecido; use win, mac, ios ou android"
        ))),
    }
}

fn os_label(os: Os) -> &'static str {
    match os {
        Os::Win => "win",
        Os::Mac => "mac",
        Os::Ios => "ios",
        Os::Android => "android",
    }
}

fn describe_slot(bytes: [u8; 4]) -> (String, String, bool) {
    let key = KeySlot::decode(bytes);
    let (kind, text, bound) = match key {
        KeySlot::None => {
            let meaning = key.meaning(LayerKind::Fn);
            match meaning {
                SlotMeaning::Transparent => (
                    "transparent".to_string(),
                    "transparente (cai para a base)".to_string(),
                    false,
                ),
                SlotMeaning::Dead => ("dead".to_string(), "sem função".to_string(), false),
                SlotMeaning::Bound => ("bound".to_string(), "ligado".to_string(), true),
            }
        }
        KeySlot::Hid { usage } => ("hid".to_string(), format!("HID {}", key_name(usage)), true),
        KeySlot::Consumer { usage } => (
            "consumer".to_string(),
            format!("consumer 0x{usage:04x}"),
            true,
        ),
        KeySlot::Macro { mode, index } => (
            "macro".to_string(),
            format!("macro {index} (modo {mode:?})"),
            true,
        ),
        KeySlot::Combo { first, second } => (
            "combo".to_string(),
            format!("combo {} + {}", key_name(first), key_name(second)),
            true,
        ),
        KeySlot::MouseButton { button } => (
            "mouse-button".to_string(),
            format!("botão de mouse {button}"),
            true,
        ),
        KeySlot::Special(special) => ("special".to_string(), format!("especial {special:?}"), true),
        KeySlot::SnapKey { number, keycode } => (
            "snapkey".to_string(),
            format!("snapkey grupo {number} tecla {}", key_name(keycode)),
            true,
        ),
        KeySlot::Mds { number, keycode } => (
            "mds".to_string(),
            format!("mds grupo {number} tecla {}", key_name(keycode)),
            true,
        ),
        KeySlot::Raw(raw) => ("raw".to_string(), format!("cru {}", hex(&raw)), true),
    };
    (kind, text, bound)
}

fn page_json(family: Family, profile: u8, os: Os, page: u8, reply: &Report) -> Value {
    let decoded = FnPage::decode(family, page, reply).expect("page < 8 e reply de 64 bytes");
    let mut slots = Vec::new();
    for index in 0..(64 / 4) {
        let mut raw = [0u8; 4];
        raw.copy_from_slice(&reply[index * 4..index * 4 + 4]);
        let (kind, text, bound) = describe_slot(raw);
        slots.push(json!({
            "slot": page as usize * 16 + index,
            "bytes": hex(&raw),
            "kind": kind,
            "text": text,
            "bound": bound,
        }));
    }
    json!({
        "page": page,
        "profile": profile,
        "os": os_label(os),
        "echoed": decoded.echoed,
        "bytes": hex(reply),
        "slots": slots,
    })
}

/// `fn.read`: sem `page`, lê as oito páginas e concatena; com `page`, só ela.
pub fn fn_read(
    wire: &mut dyn Wire,
    family: Family,
    profile: u8,
    os: Os,
    page: Option<u8>,
    gap_ms: u64,
) -> Result<Value, RpcError> {
    if profile > 7 {
        return Err(RpcError::invalid_params("perfil fora de 0..7"));
    }
    if let Some(page) = page {
        let request = encode_fn_page(family, profile, os, page, Framing::Classic).map_err(codec)?;
        let reply = read_checked(wire, &request, "GET_FN")?;
        let entry = page_json(family, profile, os, page, &reply);
        return Ok(json!({
            "family": family.name(),
            "profile": profile,
            "os": os_label(os),
            "mode": "page",
            "answered": true,
            "echoed_pages": 0,
            "bound": entry["slots"].as_array().map(|slots| slots.iter().filter(|slot| slot["bound"] == json!(true)).count()).unwrap_or(0),
            "pages": [entry],
        }));
    }

    let frames = fn_read_frames(family, profile, os).map_err(codec)?;
    let mut replies: Vec<Report> = Vec::with_capacity(FN_PAGES as usize);
    for (index, frame) in frames.iter().enumerate() {
        if index > 0 {
            sleep_ms(gap_ms);
        }
        replies.push(wire.exchange(frame, READ_SETTLE_MS)?);
    }
    let refs: Vec<&[u8]> = replies.iter().map(|reply| &reply[..]).collect();
    let layer = FnLayer::decode(family, profile, os, &refs).map_err(codec)?;
    if !layer.answered() {
        return Err(RpcError::unsupported(format!(
            "0x90 GET_FN: as {FN_PAGES} páginas voltaram como o próprio pedido; \
             a placa não tem camada Fn atrás de 0x90"
        )));
    }
    let pages: Vec<Value> = replies
        .iter()
        .enumerate()
        .map(|(page, reply)| page_json(family, profile, os, page as u8, reply))
        .collect();
    let bound = pages
        .iter()
        .flat_map(|page| page["slots"].as_array().into_iter().flatten())
        .filter(|slot| slot["bound"] == json!(true))
        .count();
    Ok(json!({
        "family": family.name(),
        "profile": profile,
        "os": os_label(os),
        "mode": "layer",
        "answered": layer.answered(),
        "echoed_pages": layer.echoed_pages,
        "bound": bound,
        "bytes": hex(&layer.image),
        "pages": pages,
    }))
}

// ===================================================================== macros

pub struct SlotRead {
    pub pages: Vec<Report>,
    pub bytes: Vec<u8>,
    pub echoed_pages: u8,
}

pub fn slot_is_blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == 0x00 || *byte == 0xFF)
}

fn echo_error() -> RpcError {
    RpcError::unsupported(
        "0x8b GET_MACRO: a placa devolveu o próprio pedido (eco) — não respondeu; \
         nada foi lido nem escrito",
    )
}

pub fn read_slot(
    wire: &mut dyn Wire,
    family: Family,
    slot: u8,
    gap_ms: u64,
    stop_at_terminal: bool,
) -> Result<SlotRead, RpcError> {
    let mut replies = Vec::new();
    for page in 0..MACRO_READ_PAGES {
        let request = encode_macro_read(family, slot, page, Framing::Classic).map_err(codec)?;
        if page > 0 {
            sleep_ms(gap_ms);
        }
        let reply = wire.exchange(&request, READ_SETTLE_MS)?;
        if reply == request {
            return Err(echo_error());
        }
        replies.push(reply);
        if stop_at_terminal && macro_page_is_terminal(&reply) {
            break;
        }
    }
    let refs: Vec<&[u8]> = replies.iter().map(|reply| &reply[..]).collect();
    let read = join_macro_pages(slot, &refs).map_err(codec)?;
    Ok(SlotRead {
        pages: replies,
        bytes: read.bytes,
        echoed_pages: read.echoed_pages,
    })
}

fn decoded(slot: u8, bytes: &[u8]) -> Option<Macro> {
    if slot_is_blank(bytes) {
        return None;
    }
    Macro::decode(bytes, format!("Macro {}", slot as usize + 1)).ok()
}

pub fn macro_read(
    wire: &mut dyn Wire,
    family: Family,
    slot: u8,
    gap_ms: u64,
) -> Result<Value, RpcError> {
    if slot as usize >= MACRO_SLOTS {
        return Err(RpcError::invalid_params(format!(
            "slot {slot} fora de 0..{}",
            MACRO_SLOTS - 1
        )));
    }
    let read = read_slot(wire, family, slot, gap_ms, true)?;
    let blank = slot_is_blank(&read.bytes);
    let mac = decoded(slot, &read.bytes);
    let pages: Vec<Value> = read
        .pages
        .iter()
        .enumerate()
        .map(|(page, reply)| json!({ "page": page, "bytes": hex(reply) }))
        .collect();
    Ok(json!({
        "family": family.name(),
        "slot": slot,
        "blank": blank,
        "text": mac.as_ref().map(|mac| mac.to_text(slot as usize)),
        "repeat": mac.as_ref().map(|mac| mac.repeat),
        "events": mac.as_ref().map(|mac| mac.events.len()),
        "bytes": hex(&read.bytes[..read.bytes.len().min(if blank { 0 } else { read.bytes.len() })]),
        "pages": pages,
        "echoed_pages": read.echoed_pages,
    }))
}

pub fn macro_list(wire: &mut dyn Wire, family: Family, gap_ms: u64) -> Result<Value, RpcError> {
    let mut slots = Vec::new();
    for slot in 0..MACRO_SLOTS as u8 {
        if slot > 0 {
            sleep_ms(gap_ms);
        }
        let request = encode_macro_read(family, slot, 0, Framing::Classic).map_err(codec)?;
        let reply = wire.exchange(&request, READ_SETTLE_MS)?;
        if reply == request {
            return Err(echo_error());
        }
        if reply.iter().all(|byte| *byte == 0x00 || *byte == 0xFF) {
            continue;
        }
        let read = read_slot(wire, family, slot, gap_ms, true)?;
        if let Some(mac) = decoded(slot, &read.bytes) {
            if !mac.is_empty() {
                slots.push(json!({
                    "slot": slot,
                    "name": mac.name,
                    "repeat": mac.repeat,
                    "events": mac.events.len(),
                    "bytes": mac.wire_len().unwrap_or(0),
                    "text": mac.to_text(slot as usize),
                }));
            }
        }
    }
    Ok(json!({
        "family": family.name(),
        "slots": slots,
        "count": slots.len(),
        "total": MACRO_SLOTS,
    }))
}

pub struct MacroPlan {
    pub frames: Vec<Report>,
    pub slot_bytes: [u8; royuan_codec::macro_edit::SLOT_BYTES],
    pub needed: usize,
    pub text: String,
    pub repeat: u16,
    pub events: usize,
}

pub fn macro_plan(
    family: Family,
    profile: u8,
    slot: u8,
    text: &str,
) -> Result<(Value, MacroPlan), RpcError> {
    let (index, mac) = Macro::parse_text(text)
        .map_err(|error| RpcError::invalid_params(format!("text: {error}")))?;
    if index != slot as usize {
        return Err(RpcError::invalid_params(format!(
            "o texto nomeia o slot {index}, mas o pedido é o slot {slot}"
        )));
    }
    if profile > 7 {
        return Err(RpcError::invalid_params("perfil fora de 0..7"));
    }
    let mut block = MacroBlock::new();
    block
        .replace(slot as usize, mac.clone())
        .map_err(|error| RpcError::invalid_params(error.to_string()))?;
    let frames = block
        .page_frames(family, profile, slot as usize)
        .map_err(|error| RpcError::invalid_params(error.to_string()))?;
    let slot_bytes = block
        .slot_bytes(slot as usize)
        .map_err(|error| RpcError::invalid_params(error.to_string()))?;
    let needed = mac
        .wire_len()
        .map_err(|error| RpcError::invalid_params(error.to_string()))?;
    let plan = json!({
        "kind": "macro",
        "family": family.name(),
        "profile": profile,
        "slot": slot,
        "text": mac.to_text(slot as usize),
        "repeat": mac.repeat,
        "events": mac.events.len(),
        "needed": needed,
        "writes": frames.len(),
        "frames": frames.iter().enumerate().map(|(page, frame)| json!({
            "page": page,
            "opcode": format!("{:#04x}", frame[0]),
            "frame": hex(frame),
            "header": head_hex(frame),
        })).collect::<Vec<_>>(),
        "verify": (0..MACRO_READ_PAGES).map(|page| {
            encode_macro_read(family, slot, page, Framing::Classic)
                .map(|frame| head_hex(&frame))
                .unwrap_or_default()
        }).collect::<Vec<_>>(),
        "steps": frames.iter().enumerate().map(|(page, frame)| json!({
            "kind": "write", "page": page, "frame": hex(frame),
        })).collect::<Vec<_>>(),
    });
    Ok((
        plan,
        MacroPlan {
            frames,
            slot_bytes,
            needed,
            text: mac.to_text(slot as usize),
            repeat: mac.repeat,
            events: mac.events.len(),
        },
    ))
}

pub fn macro_apply(
    wire: &mut dyn Wire,
    family: Family,
    slot: u8,
    plan: &MacroPlan,
    gap_ms: u64,
) -> Result<Value, RpcError> {
    // Sem ler o "antes" não há como conferir o "depois": um eco aqui para a
    // gravação, não vira escrita às cegas.
    let before = read_slot(wire, family, slot, gap_ms, true)?;
    let before_text = decoded(slot, &before.bytes).map(|mac| mac.to_text(slot as usize));
    for (page, frame) in plan.frames.iter().enumerate() {
        let lead = if page == 0 { WRITE_GAP_BEFORE_MS } else { 0 };
        wire.send(frame, lead, WRITE_GAP_AFTER_MS)?;
    }
    let after = read_slot(wire, family, slot, gap_ms, true)?;
    if after.bytes.len() < plan.needed
        || after.bytes[..plan.needed] != plan.slot_bytes[..plan.needed]
    {
        return Err(RpcError::verification_failed(
            "macro.apply",
            format!("slot {slot} com {} byte(s) de fio", plan.needed),
            format!(
                "slot {slot} com {} byte(s) — {}",
                after.bytes.len(),
                hex(&after.bytes[..after.bytes.len().min(plan.needed)])
            ),
            json!({ "slot": slot }),
        ));
    }
    let after_text = decoded(slot, &after.bytes).map(|mac| mac.to_text(slot as usize));
    Ok(json!({
        "applied": true,
        "family": family.name(),
        "slot": slot,
        "text": after_text,
        "before": before_text,
        "pages_written": plan.frames.len(),
        "bytes": plan.needed,
        "writes": plan.frames.len(),
        "verified": true,
        "read_back": {
            "slot": slot,
            "repeat": plan.repeat,
            "events": plan.events,
            "bytes": hex(&after.bytes[..after.bytes.len().min(plan.needed)]),
        },
    }))
}

/// `macro.delete`: não existe frame de apagar nesta família.
pub fn macro_delete(
    wire: &mut dyn Wire,
    family: Family,
    slot: u8,
    gap_ms: u64,
) -> Result<Value, RpcError> {
    if slot as usize >= MACRO_SLOTS {
        return Err(RpcError::invalid_params(format!(
            "slot {slot} fora de 0..{}",
            MACRO_SLOTS - 1
        )));
    }
    let read = read_slot(wire, family, slot, gap_ms, true)?;
    let existed = !slot_is_blank(&read.bytes);
    Ok(json!({
        "deleted": false,
        "local_only": true,
        "erased": false,
        "wire_frames": 0,
        "slot": slot,
        "existed": existed,
        "note": "o vendor não tem frame de apagar macro: o slot continua na placa até \
                 uma escrita posterior sobrescrever as páginas; nada foi enviado",
    }))
}
