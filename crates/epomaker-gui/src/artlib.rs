//! Biblioteca de obras do editor por tecla: quadros e camadas em disco.
//!
//! Uma "obra" é o que o editor desenhou — os quadros, as camadas de cada
//! quadro, o atraso e a geometria do painel — guardada num `.json` legível na
//! pasta de dados do usuário (`$XDG_DATA_HOME/epomaker/screen-works`, ou
//! `~/.local/share/epomaker/screen-works`).
//!
//! Duas regras, as mesmas do export de backup:
//!
//! * **create-only**: a gravação abre o arquivo com `create_new`; uma obra com
//!   o mesmo nome nunca é sobrescrita, e o erro diz isso em vez de truncar;
//! * **com hash**: o arquivo carrega o FNV-1a de 64 bits do seu próprio
//!   conteúdo canônico; carregar recomputa e recusa um arquivo editado à mão.
//!
//! Nada aqui abre HID nem serializa `egui`: a obra vira plano de tela pelo
//! mesmo [`crate::perkey::PerKeyArt::plan`] do editor.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use rust_i18n::t;
use serde_json::{json, Map, Value};

use crate::keygrid::KEYS;
use crate::perkey::{
    ArtSnapshot, FrameSnapshot, LayerSnapshot, MAX_FRAMES, MAX_LAYERS, MAX_DELAY_MS,
    MIN_DELAY_MS,
};
use crate::screen::{PixelFormat, ScreenPanel};

/// Versão do documento. Um arquivo com outro número não é lido.
pub const ART_SCHEMA: u64 = 1;

/// Extensão das obras (`.json`, para o humano abrir e ler).
pub const ART_EXTENSION: &str = "json";

/// Uma obra no disco, já validada e com o hash conferido.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtDoc {
    pub name: String,
    pub description: String,
    pub width: u16,
    pub height: u16,
    pub format: PixelFormat,
    pub snapshot: ArtSnapshot,
    /// FNV-1a do conteúdo canônico (sem o próprio campo do hash).
    pub hash: u64,
}

/// Uma linha da lista de obras, sem carregar os pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtEntry {
    pub path: PathBuf,
    pub name: String,
    pub description: String,
    pub frames: usize,
    pub width: u16,
    pub height: u16,
    pub hash: u64,
    pub bytes: u64,
}

impl ArtEntry {
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

/// Pasta padrão das obras. `None` quando nem `XDG_DATA_HOME` nem `HOME`
/// existem — a tela mostra o motivo em vez de gravar num caminho inventado.
pub fn art_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or_else(|| t!("artlib.error.no_dir").into_owned())?;
    Ok(base.join("epomaker").join("screen-works"))
}

/// Nome de arquivo seguro a partir do nome da obra.
///
/// Só ASCII alfanumérico sobrevive; o resto vira `-`. Um nome só de símbolos
/// (ou vazio) cai em `obra`, e o corte em 48 bytes deixa espaço para o hash de
/// desempate quando dois nomes diferentes colidem.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for byte in name.chars() {
        if byte.is_ascii_alphanumeric() {
            out.push(byte.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    let out: String = out.chars().take(48).collect();
    if out.is_empty() {
        "obra".to_string()
    } else {
        out
    }
}

/// FNV-1a de 64 bits: a mesma impressão digital do editor, aqui como hash de
/// integridade do arquivo (detecta edição acidental, não é assinatura).
pub fn hash_text(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

impl ArtDoc {
    /// Monta a obra a partir do que o editor tem em tela.
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        panel: ScreenPanel,
        format: PixelFormat,
        snapshot: ArtSnapshot,
    ) -> Self {
        let name = name.into();
        let description = description.into();
        let payload = Self::payload(
            &name,
            &description,
            panel.width,
            panel.height,
            format,
            &snapshot,
        );
        let hash = hash_text(&payload.to_string());
        Self {
            name,
            description,
            width: panel.width,
            height: panel.height,
            format,
            snapshot,
            hash,
        }
    }

    fn payload(
        name: &str,
        description: &str,
        width: u16,
        height: u16,
        format: PixelFormat,
        snapshot: &ArtSnapshot,
    ) -> Value {
        let frames: Vec<Value> = snapshot
            .frames
            .iter()
            .map(|frame| {
                let layers: Vec<Value> = frame
                    .layers
                    .iter()
                    .map(|layer| {
                        let cells: Vec<Value> = layer
                            .cells
                            .iter()
                            .map(|cell| match cell {
                                None => Value::Null,
                                Some([r, g, b]) => json!([r, g, b]),
                            })
                            .collect();
                        json!({ "visible": layer.visible, "cells": cells })
                    })
                    .collect();
                json!({
                    "delay_ms": frame.delay_ms,
                    "active": frame.active,
                    "layers": layers,
                })
            })
            .collect();
        json!({
            "schema": ART_SCHEMA,
            "name": name,
            "description": description,
            "panel": { "width": width, "height": height },
            "format": format_label(format),
            "frames": frames,
        })
    }

    /// O arquivo inteiro: o conteúdo canônico mais o campo `hash`.
    pub fn to_json(&self) -> String {
        let mut payload = Self::payload(
            &self.name,
            &self.description,
            self.width,
            self.height,
            self.format,
            &self.snapshot,
        );
        if let Value::Object(map) = &mut payload {
            map.insert("hash".to_string(), json!(format!("{:016x}", self.hash)));
        }
        serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string())
    }

    /// Grava a obra em `dir`, create-only.
    ///
    /// `create_dir_all` cria a pasta; `create_new` garante que uma obra com o
    /// mesmo nome nunca é sobrescrita. A colisão devolve o caminho ocupado no
    /// erro, para a tela pedir outro nome.
    pub fn save(&self, dir: &Path) -> Result<PathBuf, String> {
        fs::create_dir_all(dir).map_err(|error| {
            t!("artlib.error.create_dir", path = dir.display().to_string(), error = error.to_string())
                .into_owned()
        })?;
        let path = dir.join(format!("{}.{}", slug(&self.name), ART_EXTENSION));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    t!(
                        "artlib.error.already_exists",
                        path = path.display().to_string()
                    )
                    .into_owned()
                } else {
                    t!(
                        "artlib.error.create_dir",
                        path = path.display().to_string(),
                        error = error.to_string()
                    )
                    .into_owned()
                }
            })?;
        let text = self.to_json();
        file.write_all(text.as_bytes())
            .and_then(|_| file.write_all(b"\n"))
            .and_then(|_| file.flush())
            .map_err(|error| {
                t!(
                    "artlib.error.write_failed",
                    path = path.display().to_string(),
                    error = error.to_string()
                )
                .into_owned()
            })?;
        Ok(path)
    }
}

fn format_label(format: PixelFormat) -> &'static str {
    match format {
        PixelFormat::Rgb565 => "rgb565",
        PixelFormat::Rgb888 => "rgb888",
    }
}

fn parse_format(text: &str) -> Result<PixelFormat, String> {
    match text {
        "rgb565" => Ok(PixelFormat::Rgb565),
        "rgb888" => Ok(PixelFormat::Rgb888),
        other => Err(t!(
            "artlib.error.format_unknown",
            other = format!("{other:?}")
        )
        .into_owned()),
    }
}

fn u64_of(value: &Value, what: &str) -> Result<u64, String> {
    value.as_u64().ok_or_else(|| {
        t!(
            "artlib.error.field_missing_or_not_number",
            what = what.to_string()
        )
        .into_owned()
    })
}

fn color_of(value: &Value) -> Result<Option<[u8; 3]>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let array = value
        .as_array()
        .ok_or_else(|| t!("artlib.error.cell_not_rgb").into_owned())?;
    if array.len() != 3 {
        return Err(
            t!("artlib.error.cell_channels", count = array.len()).into_owned(),
        );
    }
    let mut rgb = [0u8; 3];
    for (index, channel) in array.iter().enumerate() {
        rgb[index] = u8::try_from(u64_of(
            channel,
            &t!("artlib.field.channel").into_owned(),
        )?)
        .map_err(|_| t!("artlib.error.channel_above_255").into_owned())?;
    }
    Ok(Some(rgb))
}

fn snapshot_of(value: &Value) -> Result<ArtSnapshot, String> {
    let frames = value
        .as_array()
        .ok_or_else(|| t!("artlib.error.frames_not_list").into_owned())?;
    if frames.is_empty() || frames.len() > MAX_FRAMES {
        return Err(t!(
            "artlib.error.frames_out_of_contract",
            count = frames.len(),
            max = MAX_FRAMES
        )
        .into_owned());
    }
    let mut out = Vec::with_capacity(frames.len());
    for (index, frame) in frames.iter().enumerate() {
        let delay = u64_of(&frame["delay_ms"], "delay_ms")?;
        if delay < u64::from(MIN_DELAY_MS) || delay > u64::from(MAX_DELAY_MS) {
            return Err(t!(
                "artlib.error.frame_delay_out_of_range",
                index = index,
                delay = delay,
                min = MIN_DELAY_MS,
                max = MAX_DELAY_MS
            )
            .into_owned());
        }
        let layers = frame["layers"].as_array().ok_or_else(|| {
            t!("artlib.error.frame_layers_not_list", index = index).into_owned()
        })?;
        if layers.is_empty() || layers.len() > MAX_LAYERS {
            return Err(t!(
                "artlib.error.frame_layers_out_of_contract",
                index = index,
                count = layers.len(),
                max = MAX_LAYERS
            )
            .into_owned());
        }
        let mut built = Vec::with_capacity(layers.len());
        for (layer_index, layer) in layers.iter().enumerate() {
            let cells = layer["cells"].as_array().ok_or_else(|| {
                t!(
                    "artlib.error.frame_cells_not_list",
                    index = index,
                    layer = layer_index
                )
                .into_owned()
            })?;
            if cells.len() != KEYS.len() {
                return Err(t!(
                    "artlib.error.frame_cells_count",
                    index = index,
                    layer = layer_index,
                    count = cells.len(),
                    total = KEYS.len()
                )
                .into_owned());
            }
            let mut colors = Vec::with_capacity(cells.len());
            for cell in cells {
                colors.push(color_of(cell)?);
            }
            built.push(LayerSnapshot {
                cells: colors,
                visible: layer["visible"].as_bool().unwrap_or(true),
            });
        }
        out.push(FrameSnapshot {
            layers: built,
            active: u64_of(&frame["active"], "active").unwrap_or(0) as usize,
            delay_ms: delay as u8,
        });
    }
    Ok(ArtSnapshot { frames: out })
}

/// Lê e valida uma obra: schema, geometria, formato, quadros e hash. Um
/// arquivo editado fora do app é recusado com o motivo, sem tentar adivinhar.
pub fn load(path: &Path) -> Result<ArtDoc, String> {
    let text = fs::read_to_string(path).map_err(|error| {
        t!(
            "artlib.error.read_failed",
            path = path.display().to_string(),
            error = error.to_string()
        )
        .into_owned()
    })?;
    let value: Value = serde_json::from_str(&text).map_err(|error| {
        t!(
            "artlib.error.not_work_json",
            path = path.display().to_string(),
            error = error.to_string()
        )
        .into_owned()
    })?;
    let object = value.as_object().ok_or_else(|| {
        t!(
            "artlib.error.root_not_object",
            path = path.display().to_string()
        )
        .into_owned()
    })?;
    let schema = u64_of(&value["schema"], "schema")?;
    if schema != ART_SCHEMA {
        return Err(t!(
            "artlib.error.schema_mismatch",
            path = path.display().to_string(),
            schema = schema,
            expected = ART_SCHEMA
        )
        .into_owned());
    }
    let stored = value["hash"]
        .as_str()
        .and_then(|text| u64::from_str_radix(text, 16).ok())
        .ok_or_else(|| {
            t!(
                "artlib.error.hash_missing",
                path = path.display().to_string()
            )
            .into_owned()
        })?;
    // O hash cobre o documento sem o próprio campo: reconstruir o objeto sem
    // ele e serializar canonicamente (as chaves saem ordenadas).
    let mut payload = Map::new();
    for (key, entry) in object {
        if key != "hash" {
            payload.insert(key.clone(), entry.clone());
        }
    }
    let canonical = Value::Object(payload).to_string();
    let recomputed = hash_text(&canonical);
    if recomputed != stored {
        return Err(t!(
            "artlib.error.hash_mismatch",
            path = path.display().to_string(),
            stored = format!("{stored:016x}"),
            recomputed = format!("{recomputed:016x}")
        )
        .into_owned());
    }
    let name = value["name"]
        .as_str()
        .map(|name| name.to_string())
        .unwrap_or_else(|| t!("artlib.default_name").into_owned());
    let description = value["description"].as_str().unwrap_or("").to_string();
    let width = u16::try_from(u64_of(&value["panel"]["width"], "panel.width")?)
        .map_err(|_| t!("artlib.error.panel_width_too_large").into_owned())?;
    let height = u16::try_from(u64_of(&value["panel"]["height"], "panel.height")?)
        .map_err(|_| t!("artlib.error.panel_height_too_large").into_owned())?;
    let format = parse_format(value["format"].as_str().unwrap_or_default())?;
    let snapshot = snapshot_of(&value["frames"])?;
    Ok(ArtDoc {
        name,
        description,
        width,
        height,
        format,
        snapshot,
        hash: stored,
    })
}

/// Lista as obras de uma pasta, em ordem de nome. Pasta inexistente é lista
/// vazia (a primeira gravação a cria); arquivo inválido fica de fora com o
/// nome, em vez de derrubar a lista.
pub fn list(dir: &Path) -> Result<Vec<ArtEntry>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(dir).map_err(|error| {
        t!(
            "artlib.error.list_failed",
            path = dir.display().to_string(),
            error = error.to_string()
        )
        .into_owned()
    })?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file()
            || path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case(ART_EXTENSION))
                != Some(true)
        {
            continue;
        }
        let Ok(doc) = load(&path) else {
            continue;
        };
        let bytes = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        out.push(ArtEntry {
            path,
            name: doc.name,
            description: doc.description,
            frames: doc.snapshot.frames.len(),
            width: doc.width,
            height: doc.height,
            hash: doc.hash,
            bytes,
        });
    }
    out.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| left.path.cmp(&right.path)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perkey::PerKeyArt;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-artlib-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn art_with_paint() -> PerKeyArt {
        let mut art = PerKeyArt::new();
        art.paint(KEYS[0].slot, [0x11, 0x22, 0x33]);
        art.add_layer().expect("camada");
        art.paint(KEYS[1].slot, [0x44, 0x55, 0x66]);
        art.toggle_layer(0);
        art.add_frame().expect("quadro");
        art.set_delay(1, 120).expect("atraso");
        art
    }

    fn doc(name: &str, art: &PerKeyArt) -> ArtDoc {
        ArtDoc::new(
            name,
            "primeira obra",
            ScreenPanel::KEYBOARD_320X172,
            PixelFormat::Rgb565,
            art.snapshot(),
        )
    }

    #[test]
    fn a_work_round_trips_with_layers_delays_and_the_hash() {
        let art = art_with_paint();
        let doc = doc("Minha Obra", &art);
        let dir = scratch("roundtrip");
        let path = doc.save(&dir).expect("grava");
        assert_eq!(path.file_name().unwrap(), "minha-obra.json");
        let loaded = load(&path).expect("lê");
        assert_eq!(loaded.name, "Minha Obra");
        assert_eq!(loaded.description, "primeira obra");
        assert_eq!(loaded.width, 320);
        assert_eq!(loaded.format, PixelFormat::Rgb565);
        assert_eq!(loaded.hash, doc.hash);
        assert_eq!(loaded.snapshot, art.snapshot());
        assert_eq!(loaded.snapshot.frames[0].layers.len(), 2);
        assert!(!loaded.snapshot.frames[0].layers[0].visible);
        assert_eq!(loaded.snapshot.frames[1].delay_ms, 120);

        let mut restored = PerKeyArt::new();
        restored.restore(&loaded.snapshot).expect("restaura");
        assert_eq!(restored.current().color(KEYS[1].slot), Some([0x44, 0x55, 0x66]));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_twice_is_refused_and_the_first_file_stays_untouched() {
        let art = art_with_paint();
        let dir = scratch("create-only");
        let first = doc("Obra", &art);
        let path = first.save(&dir).expect("primeira gravação");
        let before = fs::read_to_string(&path).unwrap();
        let second = doc("Obra", &art);
        let error = second.save(&dir).expect_err("create-only");
        assert!(error.contains("já existe"), "{error}");
        assert!(error.contains("create-only"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        // Um segundo nome grava ao lado, sem tocar no primeiro.
        let other = doc("Outra Obra", &art).save(&dir).expect("outro nome");
        assert_ne!(other, path);
        assert_eq!(list(&dir).unwrap().len(), 2);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_hand_edited_file_fails_the_hash_and_is_not_loaded() {
        let art = art_with_paint();
        let dir = scratch("hash");
        let path = doc("Obra", &art).save(&dir).expect("grava");
        let text = fs::read_to_string(&path).unwrap();
        let edited = text.replace("primeira obra", "obra adulterada");
        assert_ne!(text, edited);
        fs::write(&path, &edited).unwrap();
        let error = load(&path).expect_err("hash não confere");
        assert!(error.contains("não confere"), "{error}");
        assert!(error.contains("editado fora do app"), "{error}");
        assert!(list(&dir).unwrap().is_empty(), "lista ignora a obra quebrada");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_directory_lists_empty_and_a_name_without_letters_has_a_slug() {
        let dir = std::env::temp_dir().join("epomaker-gui-artlib-nao-existe-xyz");
        let _ = fs::remove_dir_all(&dir);
        assert!(list(&dir).unwrap().is_empty());
        assert_eq!(slug("Minha Obra 2"), "minha-obra-2");
        assert_eq!(slug(""), "obra");
        assert_eq!(slug("!!!"), "obra");
        assert_eq!(slug("ação"), "a-o");
    }

    #[test]
    fn the_document_carries_its_schema_and_the_entries_summarize_it() {
        let art = art_with_paint();
        let dir = scratch("entry");
        doc("Resumo", &art).save(&dir).expect("grava");
        let manifest = fs::read_to_string(dir.join("resumo.json")).unwrap();
        assert!(manifest.contains("\"schema\": 1"), "{manifest}");
        let entries = list(&dir).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Resumo");
        assert_eq!(entries[0].frames, 2);
        assert_eq!((entries[0].width, entries[0].height), (320, 172));
        assert!(entries[0].hash != 0);
        assert!(entries[0].bytes > 0);
        assert_eq!(entries[0].file_name(), "resumo.json");
        let _ = fs::remove_dir_all(dir);
    }
}
