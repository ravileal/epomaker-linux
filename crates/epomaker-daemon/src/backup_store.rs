//! O arquivo de backup: captura, gravação, leitura e plano de restauração.
//!
//! O formato em disco é o contêiner versionado do `epomaker-backup`
//! (`EPOMAKER-BACKUP 1` + corpo JSON + `SHA256`), selado por seção e com a
//! identidade USB de quem foi fotografado. A invariante de escrita continua
//! sendo a do `epomaker-ops`: toda gravação é `ops::apply` com um backup do
//! estado *anterior* já em disco, releitura de cada página tocada e volta ao
//! backup em divergência.
//!
//! Por isso há duas conversões explícitas, e só duas: o `Backup` do
//! orquestrador vira arquivo na captura; o arquivo nunca vira `Backup` — a
//! restauração calcula o diff contra o estado atual e escreve por plano.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use epomaker_backup::{
    self as store, BackupFile, Change, DiffSummary, LayerKind as BackupLayer, LightingEntry,
    LightingState, ProtocolVariant, Slot as BackupSlot,
};
use epomaker_ops::{Backup, Keyboard, Plan, Slot};
use royuan_codec::{Family, KeySlot, LayerKind, LedFlags, LedParam, Rgb, Speed};
use serde_json::{json, Value};

use crate::board::Board;
use crate::rpc::RpcError;

/// Instante da captura em segundos Unix (0 quando o relógio não coopera).
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Captura o estado inteiro e devolve o arquivo selado, ainda não gravado.
pub fn capture<K: Keyboard + ?Sized>(
    keyboard: &mut K,
    board: &Board,
    note: &str,
) -> Result<BackupFile, RpcError> {
    let profile = board.profile()?;
    let backup = Backup::capture(keyboard, &profile, note)?;
    file_from_ops(&backup, board, now())
}

/// Converte o backup do orquestrador no formato versionado com identidade.
pub fn file_from_ops(
    backup: &Backup,
    board: &Board,
    captured_at: u64,
) -> Result<BackupFile, RpcError> {
    let mut file = BackupFile::new(board.identity()).with_timestamp(captured_at);
    file.active_profile = 0;
    for dump in &backup.pages {
        let layer = match dump.layer {
            LayerKind::Base => BackupLayer::Base,
            LayerKind::Fn => BackupLayer::Fn,
        };
        for (index_in_page, chunk) in dump.bytes.chunks_exact(4).enumerate() {
            let index = dump.page as usize * 14 + index_in_page;
            if index >= epomaker_backup::SLOTS_PER_LAYER {
                break;
            }
            let mut bytes = [0u8; 4];
            bytes.copy_from_slice(chunk);
            file.set_slot(dump.profile, layer, index, BackupSlot::from_bytes(bytes))?;
        }
    }
    // O ROYUAN tem **um** estado de iluminação, não uma tabela por efeito: o
    // modo mora dentro do estado e a entrada fica no efeito 0.
    let light = backup.lighting;
    let rgb = light.rgb;
    file.lighting.push(LightingEntry {
        profile: 0,
        effect: 0,
        active: true,
        state: LightingState {
            mode: light.mode,
            speed: light.speed.host(),
            brightness: light.brightness,
            option: light.option,
            flags: light.flags.code(),
            color: [rgb.r, rgb.g, rgb.b],
        },
    });
    Ok(file)
}

/// Sela, grava e relê o arquivo para provar que o disco tem este conteúdo.
pub fn write_file(file: &BackupFile, path: &Path) -> Result<String, RpcError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|err| {
                RpcError::io(format!("não consigo criar {}: {err}", parent.display()))
            })?;
        }
    }
    let sealed = file.clone().sealed().map_err(|err| RpcError::io(err.to_string()))?;
    let text = store::encode(&sealed).map_err(|err| RpcError::io(err.to_string()))?;
    fs::write(path, text.as_bytes())
        .map_err(|err| RpcError::io(format!("não consigo gravar {}: {err}", path.display())))?;
    let digest = store::hash::sha256_hex(text.as_bytes());
    let read_back = load(path)?;
    if !read_back.same_content(&sealed) {
        return Err(RpcError::io(format!(
            "o arquivo relido {} não é o backup gravado",
            path.display()
        )));
    }
    Ok(digest)
}

/// Lê um arquivo de backup, conferindo enquadramento, SHA-256 e cada seção.
pub fn load(path: &Path) -> Result<BackupFile, RpcError> {
    let bytes = fs::read(path).map_err(|err| {
        RpcError::io(format!("não consigo ler {}: {err}", path.display()))
    })?;
    store::decode_bytes(&bytes).map_err(|err| {
        RpcError::io(format!("{} não é um backup válido: {err}", path.display()))
    })
}

/// SHA-256 do arquivo exato em disco.
pub fn sha256_file(path: &Path) -> Result<String, RpcError> {
    let bytes = fs::read(path)
        .map_err(|err| RpcError::io(format!("não consigo ler {}: {err}", path.display())))?;
    Ok(store::hash::sha256_hex(&bytes))
}

/// Contagens por seção, para a resposta de `backup.create`.
pub fn section_counts(file: &BackupFile) -> Value {
    let layers: usize = file
        .profiles
        .iter()
        .map(|profile| profile.layers.len())
        .sum();
    let slots_set: usize = file
        .profiles
        .iter()
        .flat_map(|profile| profile.layers.iter())
        .flat_map(|layer| layer.slots.iter())
        .filter(|slot| !slot.is_empty())
        .count();
    json!({
        "identity": 1,
        "keymap": layers,
        "macros": file.macros.len(),
        "lighting": file.lighting.len(),
        "profiles": file.profile_indices().len(),
        "slots_stored": layers * epomaker_backup::SLOTS_PER_LAYER,
        "slots_set": slots_set,
    })
}

/// Diff semântico entre dois arquivos, com contagem por classe.
pub fn diff_files(a: &Path, b: &Path) -> Result<Value, RpcError> {
    let left = load(a)?;
    let right = load(b)?;
    let changes = store::diff(&left, &right);
    let summary: DiffSummary = store::summarize(&changes);
    let variant = right.device.variant;
    let details: Vec<Value> = changes
        .iter()
        .map(|change| json!({ "change": change, "describe": change.describe(variant) }))
        .collect();
    Ok(json!({
        "a": a.display().to_string(),
        "b": b.display().to_string(),
        "variant": variant.as_str(),
        "counts": {
            "total": summary.total,
            "slots": summary.slots,
            "macros": summary.macros,
            "lighting": summary.lighting,
            "identity": summary.identity,
            "firmware": summary.firmware,
        },
        "changes": details,
    }))
}

/// Plano que leva o estado atual ao alvo, a partir das mudanças semânticas.
pub fn plan_from_changes(changes: &[Change]) -> Plan {
    let mut plan = Plan::new();
    let mut lighting: Option<LedParam> = None;
    for change in changes {
        match change {
            Change::Slot {
                profile,
                layer,
                index,
                to,
                ..
            } => {
                plan = plan.and_slot(
                    Slot::new(to_royuan_layer(*layer), *profile, *index),
                    to.to_royuan(),
                );
            }
            Change::Lighting {
                to: Some(entry), ..
            } if entry.active => {
                if let Ok(value) = led_from_state(entry.state) {
                    lighting = Some(value);
                }
            }
            _ => {}
        }
    }
    if let Some(light) = lighting {
        plan = plan.and_lighting(light);
    }
    plan
}

pub fn to_royuan_layer(layer: BackupLayer) -> LayerKind {
    match layer {
        BackupLayer::Base => LayerKind::Base,
        BackupLayer::Fn => LayerKind::Fn,
    }
}

pub fn from_royuan_layer(layer: LayerKind) -> BackupLayer {
    match layer {
        LayerKind::Base => BackupLayer::Base,
        LayerKind::Fn => BackupLayer::Fn,
    }
}

pub fn led_from_state(state: LightingState) -> Result<LedParam, RpcError> {
    let speed = Speed::from_host(state.speed)
        .map_err(|err| RpcError::invalid_params(format!("velocidade inválida: {err}")))?;
    Ok(LedParam::new(
        state.mode,
        speed,
        state.brightness,
        state.option,
        LedFlags::from_code(state.flags),
        Rgb::new(state.color[0], state.color[1], state.color[2]),
    ))
}

/// O que o plano vai pôr no fio: escrita e releitura, em hex, sem repetir.
pub fn plan_json(plan: &Plan, family: Family) -> Value {
    let scope = epomaker_hw::scope_for(family);
    let opcodes = epomaker_hw::HidOpcodes::resolve(scope).ok();
    let mut write: Vec<String> = Vec::new();
    let mut verify: Vec<String> = Vec::new();
    let mut lines: Vec<Value> = Vec::new();
    let mut slots = 0usize;

    for (at, value) in plan.slots() {
        let opcode = epomaker_hw::slot_write_opcode(family, at.layer);
        push_hex(&mut write, opcode);
        if let Some(opcodes) = opcodes {
            let read = match at.layer {
                LayerKind::Base => opcodes.get_keymap,
                LayerKind::Fn => opcodes.get_fn,
            };
            push_hex(&mut verify, read);
        }
        slots += 1;
        lines.push(json!({
            "kind": "slot",
            "profile": at.profile,
            "layer": match at.layer { LayerKind::Base => "base", LayerKind::Fn => "fn" },
            "slot": at.slot,
            "bytes": hex_bytes(&value.encode()),
            "write_opcode": format!("{opcode:#04x}"),
        }));
    }
    if let Some(light) = plan.lighting() {
        let opcode = family.ledparam_set();
        push_hex(&mut write, opcode);
        if let Some(opcodes) = opcodes {
            push_hex(&mut verify, opcodes.get_ledparam);
        }
        let rgb = light.rgb;
        lines.push(json!({
            "kind": "lighting",
            "mode": light.mode,
            "speed": light.speed.host(),
            "brightness": light.brightness,
            "color": format!("{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b),
            "write_opcode": format!("{opcode:#04x}"),
        }));
    }
    json!({
        "writes": plan.len(),
        "slots": slots,
        "lighting": plan.lighting().is_some(),
        "opcodes": { "write": write, "verify": verify },
        "steps": lines,
    })
}

fn push_hex(list: &mut Vec<String>, opcode: u8) {
    let text = format!("{opcode:#04x}");
    if !list.contains(&text) {
        list.push(text);
    }
}

pub fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

/// Valor de slot aceito no protocolo: forma textual documentada ou objeto.
///
/// `"hid:04"`, `"consumer:00E9"`, `"macro:0,3"`, `"raw:0A010000"`, oito dígitos
/// hexadecimais crus, ou `{"kind":"hid","usage":4}`.
pub fn parse_value(value: &Value) -> Result<KeySlot, RpcError> {
    if let Some(object) = value.as_object() {
        let kind = object
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::invalid_params("valor: objeto sem `kind`"))?;
        let usage = object.get("usage").and_then(Value::as_u64);
        return match kind {
            "hid" => Ok(KeySlot::Hid {
                usage: usage
                    .ok_or_else(|| RpcError::invalid_params("valor hid exige `usage`"))?
                    as u8,
            }),
            "consumer" => Ok(KeySlot::Consumer {
                usage: usage
                    .ok_or_else(|| RpcError::invalid_params("valor consumer exige `usage`"))?
                    as u16,
            }),
            "macro" => Ok(KeySlot::Macro {
                mode: royuan_codec::MacroMode::from_code(
                    object.get("mode").and_then(Value::as_u64).unwrap_or(0) as u8,
                ),
                index: object.get("index").and_then(Value::as_u64).unwrap_or(0) as u8,
            }),
            "raw" => {
                let text = object
                    .get("bytes")
                    .and_then(Value::as_str)
                    .ok_or_else(|| RpcError::invalid_params("valor raw exige `bytes`"))?;
                parse_raw(text)
            }
            other => Err(RpcError::invalid_params(format!(
                "tipo de valor desconhecido: {other}"
            ))),
        };
    }
    let text = value
        .as_str()
        .ok_or_else(|| RpcError::invalid_params("valor tem de ser texto ou objeto"))?;
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("hid:") {
        return Ok(KeySlot::Hid {
            usage: parse_u8(rest)?,
        });
    }
    if let Some(rest) = text.strip_prefix("consumer:") {
        return Ok(KeySlot::Consumer {
            usage: u16::from_str_radix(rest.trim_start_matches("0x"), 16)
                .map_err(|_| RpcError::invalid_params(format!("consumer inválido: {rest}")))?,
        });
    }
    if let Some(rest) = text.strip_prefix("macro:") {
        let (mode, index) = rest.split_once(',').ok_or_else(|| {
            RpcError::invalid_params("macro espera macro:MODO,INDICE")
        })?;
        return Ok(KeySlot::Macro {
            mode: royuan_codec::MacroMode::from_code(parse_u8(mode)?),
            index: parse_u8(index)?,
        });
    }
    if let Some(rest) = text.strip_prefix("raw:") {
        return parse_raw(rest);
    }
    if text.len() == 8 && text.chars().all(|c| c.is_ascii_hexdigit()) {
        return parse_raw(text);
    }
    Ok(KeySlot::Hid {
        usage: parse_u8(text)?,
    })
}

fn parse_raw(text: &str) -> Result<KeySlot, RpcError> {
    let cleaned: String = text
        .chars()
        .filter(|c| !matches!(c, ',' | ' ' | '.'))
        .collect();
    if cleaned.len() != 8 || !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(RpcError::invalid_params(format!(
            "raw espera exatamente 4 bytes em hex, veio `{text}`"
        )));
    }
    let mut bytes = [0u8; 4];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&cleaned[index * 2..index * 2 + 2], 16)
            .map_err(|_| RpcError::invalid_params(format!("raw inválido: {text}")))?;
    }
    Ok(KeySlot::Raw(bytes))
}

fn parse_u8(text: &str) -> Result<u8, RpcError> {
    u8::from_str_radix(text.trim().trim_start_matches("0x"), 16)
        .map_err(|_| RpcError::invalid_params(format!("byte hex inválido: {text}")))
}

/// `base` / `fn` (ou `0` / `1`).
pub fn parse_layer(value: Option<&Value>) -> Result<LayerKind, RpcError> {
    match value.and_then(Value::as_str).map(str::to_ascii_lowercase) {
        Some(text) if text == "base" || text == "0" => Ok(LayerKind::Base),
        Some(text) if text == "fn" || text == "1" => Ok(LayerKind::Fn),
        Some(text) => Err(RpcError::invalid_params(format!(
            "camada desconhecida `{text}`; use base ou fn"
        ))),
        None => Err(RpcError::invalid_params("campo `layer` obrigatório (base|fn)")),
    }
}

/// Ponto de entrada da variante a partir da família do codec.
pub fn protocol_variant(family: Family) -> ProtocolVariant {
    match family {
        Family::Yc500 => ProtocolVariant::RoyuanYc500,
        Family::Gen2 => ProtocolVariant::RoyuanGen2,
    }
}

/// Adapta `&mut dyn Keyboard` ao `K: Sized` que `epomaker_ops::apply` exige.
///
/// O trait object é a única forma de as duas fontes (real e simulada)
/// compartilharem o caminho de escrita; este encaminhador devolve o `Sized`
/// sem duplicar código nem abrir um segundo caminho de escrita.
pub struct DynRef<'a>(pub &'a mut dyn Keyboard);

impl Keyboard for DynRef<'_> {
    fn family(&self) -> Family {
        self.0.family()
    }

    fn read_keymap_page(&mut self, at: epomaker_ops::Page) -> Result<Vec<u8>, epomaker_ops::OpError> {
        self.0.read_keymap_page(at)
    }

    fn write_keymap_slot(
        &mut self,
        at: Slot,
        value: KeySlot,
    ) -> Result<(), epomaker_ops::OpError> {
        self.0.write_keymap_slot(at, value)
    }

    fn read_fn_page(&mut self, at: epomaker_ops::Page) -> Result<Vec<u8>, epomaker_ops::OpError> {
        self.0.read_fn_page(at)
    }

    fn write_fn_page(
        &mut self,
        at: epomaker_ops::Page,
        payload: &[u8],
    ) -> Result<(), epomaker_ops::OpError> {
        self.0.write_fn_page(at, payload)
    }

    fn read_ledparam(&mut self) -> Result<LedParam, epomaker_ops::OpError> {
        self.0.read_ledparam()
    }

    fn write_ledparam(&mut self, value: LedParam) -> Result<(), epomaker_ops::OpError> {
        self.0.write_ledparam(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_documented_value_forms() {
        assert_eq!(
            parse_value(&json!("hid:04")).unwrap(),
            KeySlot::Hid { usage: 0x04 }
        );
        assert_eq!(
            parse_value(&json!("consumer:00E9")).unwrap(),
            KeySlot::Consumer { usage: 0x00E9 }
        );
        assert_eq!(
            parse_value(&json!("raw:0A010000")).unwrap(),
            KeySlot::Raw([0x0A, 1, 0, 0])
        );
        assert_eq!(
            parse_value(&json!("0a010000")).unwrap(),
            KeySlot::Raw([0x0A, 1, 0, 0])
        );
        assert_eq!(
            parse_value(&json!({"kind": "hid", "usage": 4})).unwrap(),
            KeySlot::Hid { usage: 0x04 }
        );
        assert!(parse_value(&json!("hid:zz")).is_err());
        assert!(parse_value(&json!("raw:0011")).is_err());
    }

    #[test]
    fn layer_names_are_case_insensitive() {
        assert_eq!(parse_layer(Some(&json!("Base"))).unwrap(), LayerKind::Base);
        assert_eq!(parse_layer(Some(&json!("fn"))).unwrap(), LayerKind::Fn);
        assert!(parse_layer(Some(&json!("middle"))).is_err());
        assert!(parse_layer(None).is_err());
    }

    #[test]
    fn lighting_state_round_trips_through_the_codec_type() {
        let state = LightingState::new(3, 2, 200, [1, 2, 3]);
        let led = led_from_state(state).unwrap();
        assert_eq!(led.mode, 3);
        assert_eq!(led.speed.host(), 2);
        assert_eq!([led.rgb.r, led.rgb.g, led.rgb.b], [1, 2, 3]);
    }
}
