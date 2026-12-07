//! Biblioteca de obras da **prancheta da tela**: bitmap em disco, no padrão do
//! [`crate::artlib`].
//!
//! Uma obra é o que a prancheta de pixels desenhou — os quadros em RGB e o
//! atraso de cada um — guardada num `.json` legível em
//! `$XDG_DATA_HOME/epomaker/screen-paint-works` (ou
//! `~/.local/share/epomaker/screen-paint-works`). Pasta separada da biblioteca
//! por tecla: são duas artes diferentes e misturá-las confundiria o operador.
//!
//! As regras são as mesmas do [`crate::artlib`]:
//!
//! * **create-only**: gravar usa `create_new`; uma obra com o mesmo nome nunca
//!   é sobrescrita e o erro diz isso;
//! * **com hash**: o arquivo carrega o FNV-1a de 64 bits do próprio conteúdo
//!   canônico; carregar recomputa e recusa um arquivo editado à mão;
//! * **renomear** grava o documento com o nome novo (o hash cobre o nome) e só
//!   então remove o antigo; se a gravação falhar, o antigo fica intacto;
//! * **apagar** remove o arquivo — a tela pede confirmação antes de chamar.
//!
//! Nada aqui abre HID nem serializa `egui`: a obra vira plano pela própria
//! [`ScreenCanvas::plan`].

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use rust_i18n::t;
use serde_json::{json, Map, Value};

use crate::artlib::{hash_text, slug};
use crate::screen::PixelFormat;
use crate::screen_canvas::{
    CanvasFrameSnapshot, CanvasSnapshot, ScreenCanvas, MAX_DELAY_MS, MAX_FRAMES, MIN_DELAY_MS,
};

/// Versão do documento; outro número não é lido.
pub const SCREEN_ART_SCHEMA: u64 = 1;

/// Extensão das obras (`.json`, para o humano abrir e ler).
pub const SCREEN_ART_EXTENSION: &str = "json";

/// Maior nome aceito, em caracteres. O slug corta em 48 bytes; o limite de
/// exibição acompanha para o arquivo nunca precisar de sufixo por tamanho.
pub const MAX_NAME_CHARS: usize = 48;

/// Largura da miniatura da lista.
pub const THUMBNAIL_WIDTH: usize = 64;

/// Uma obra da prancheta, já validada e com o hash conferido.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenArtDoc {
    pub name: String,
    pub description: String,
    pub width: u16,
    pub height: u16,
    pub format: PixelFormat,
    pub snapshot: CanvasSnapshot,
    /// FNV-1a do conteúdo canônico (sem o próprio campo do hash).
    pub hash: u64,
}

/// Uma linha da lista, com a miniatura do primeiro quadro.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenArtEntry {
    pub path: PathBuf,
    pub name: String,
    pub description: String,
    pub frames: usize,
    pub width: u16,
    pub height: u16,
    pub hash: u64,
    pub bytes: u64,
    /// RGB da miniatura (largura × altura abaixo).
    pub thumbnail: Vec<u8>,
    pub thumb_width: usize,
    pub thumb_height: usize,
}

impl ScreenArtEntry {
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

/// Pasta padrão das obras da prancheta.
pub fn screen_art_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or_else(|| t!("artlib.error.no_dir").into_owned())?;
    Ok(base.join("epomaker").join("screen-paint-works"))
}

/// Valida o nome de uma obra: não vazio, até [`MAX_NAME_CHARS`] caracteres, sem
/// controle. O motivo volta pronto para a tela.
pub fn validate_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(t!("artlib.name_empty").into_owned());
    }
    let count = trimmed.chars().count();
    if count > MAX_NAME_CHARS {
        return Err(t!(
            "artlib.name_too_long",
            count = count,
            max = MAX_NAME_CHARS
        )
        .into_owned());
    }
    if trimmed.chars().any(char::is_control) {
        return Err(t!("artlib.name_control_chars").into_owned());
    }
    Ok(())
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

fn hex_of(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

fn bytes_of_hex(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 {
        return Err(t!("artlib.hex.odd_digits").into_owned());
    }
    let raw = text.as_bytes();
    let mut out = Vec::with_capacity(raw.len() / 2);
    let value = |byte: u8| -> Result<u8, String> {
        match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            b'A'..=b'F' => Ok(byte - b'A' + 10),
            other => Err(t!(
                "artlib.hex.invalid_digit",
                char = format!("{:?}", other as char)
            )
            .into_owned()),
        }
    };
    for pair in raw.chunks_exact(2) {
        out.push((value(pair[0])? << 4) | value(pair[1])?);
    }
    Ok(out)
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

impl ScreenArtDoc {
    /// Monta a obra a partir do que a prancheta tem em tela.
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        width: u16,
        height: u16,
        format: PixelFormat,
        snapshot: CanvasSnapshot,
    ) -> Result<Self, String> {
        let name = name.into();
        let description = description.into();
        validate_name(&name)?;
        if snapshot.frames.is_empty() {
            return Err(t!("artlib.work.no_frames").into_owned());
        }
        if snapshot.frames.len() > MAX_FRAMES {
            return Err(t!(
                "artlib.work.too_many_frames",
                count = snapshot.frames.len(),
                max = MAX_FRAMES
            )
            .into_owned());
        }
        let expected = usize::from(width) * usize::from(height) * 3;
        for (index, frame) in snapshot.frames.iter().enumerate() {
            if frame.pixels.len() != expected {
                return Err(t!(
                    "artlib.work.frame_rgb_size",
                    index = index,
                    bytes = frame.pixels.len(),
                    expected = expected,
                    width = width,
                    height = height
                )
                .into_owned());
            }
            if frame.delay_ms < MIN_DELAY_MS || frame.delay_ms > MAX_DELAY_MS {
                return Err(t!(
                    "artlib.error.frame_delay_out_of_range",
                    index = index,
                    delay = frame.delay_ms,
                    min = MIN_DELAY_MS,
                    max = MAX_DELAY_MS
                )
                .into_owned());
            }
        }
        let payload = Self::payload(
            &name,
            &description,
            width,
            height,
            format,
            &snapshot,
        );
        let hash = hash_text(&payload.to_string());
        Ok(Self {
            name,
            description,
            width,
            height,
            format,
            snapshot,
            hash,
        })
    }

    fn payload(
        name: &str,
        description: &str,
        width: u16,
        height: u16,
        format: PixelFormat,
        snapshot: &CanvasSnapshot,
    ) -> Value {
        let frames: Vec<Value> = snapshot
            .frames
            .iter()
            .map(|frame| {
                json!({
                    "delay_ms": frame.delay_ms,
                    "pixels": hex_of(&frame.pixels),
                })
            })
            .collect();
        json!({
            "schema": SCREEN_ART_SCHEMA,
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

    /// Grava em `dir`, create-only.
    pub fn save(&self, dir: &Path) -> Result<PathBuf, String> {
        fs::create_dir_all(dir).map_err(|error| {
            t!("artlib.error.create_dir", path = dir.display().to_string(), error = error.to_string())
                .into_owned()
        })?;
        let path = dir.join(format!("{}.{}", slug(&self.name), SCREEN_ART_EXTENSION));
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

    /// Miniatura do primeiro quadro, `THUMBNAIL_WIDTH` de largura (ou menos se
    /// a tela for mais estreita), com a proporção do painel.
    pub fn thumbnail(&self) -> (usize, usize, Vec<u8>) {
        let width = usize::from(self.width).max(1);
        let height = usize::from(self.height).max(1);
        let target_w = THUMBNAIL_WIDTH.min(width);
        let target_h = ((target_w * height) / width).max(1);
        let Some(frame) = self.snapshot.frames.first() else {
            return (target_w, target_h, vec![0; target_w * target_h * 3]);
        };
        (target_w, target_h, scale_nearest(&frame.pixels, width, height, target_w, target_h))
    }
}

fn scale_nearest(
    source: &[u8],
    source_w: usize,
    source_h: usize,
    target_w: usize,
    target_h: usize,
) -> Vec<u8> {
    let mut out = vec![0u8; target_w * target_h * 3];
    if source_w == 0 || source_h == 0 || source.len() < source_w * source_h * 3 {
        return out;
    }
    for y in 0..target_h {
        let sy = (y * source_h / target_h).min(source_h - 1);
        for x in 0..target_w {
            let sx = (x * source_w / target_w).min(source_w - 1);
            let from = (sy * source_w + sx) * 3;
            let to = (y * target_w + x) * 3;
            out[to..to + 3].copy_from_slice(&source[from..from + 3]);
        }
    }
    out
}

/// Lê e valida a obra: schema, geometria, formato, quadros e hash.
pub fn load(path: &Path) -> Result<ScreenArtDoc, String> {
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
    if schema != SCREEN_ART_SCHEMA {
        return Err(t!(
            "artlib.error.schema_mismatch",
            path = path.display().to_string(),
            schema = schema,
            expected = SCREEN_ART_SCHEMA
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
    validate_name(&name)?;
    let description = value["description"].as_str().unwrap_or("").to_string();
    let width = u16::try_from(u64_of(&value["panel"]["width"], "panel.width")?)
        .map_err(|_| t!("artlib.error.panel_width_too_large").into_owned())?;
    let height = u16::try_from(u64_of(&value["panel"]["height"], "panel.height")?)
        .map_err(|_| t!("artlib.error.panel_height_too_large").into_owned())?;
    let format = parse_format(value["format"].as_str().unwrap_or_default())?;
    let frames = value["frames"]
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
    let expected = usize::from(width) * usize::from(height) * 3;
    let mut snapshot = CanvasSnapshot { frames: Vec::new() };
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
        let hex = frame["pixels"].as_str().ok_or_else(|| {
            t!("artlib.work.pixels_missing", index = index).into_owned()
        })?;
        let pixels = bytes_of_hex(hex).map_err(|error| {
            t!(
                "artlib.work.pixels_unreadable",
                index = index,
                error = error.to_string()
            )
            .into_owned()
        })?;
        if pixels.len() != expected {
            return Err(t!(
                "artlib.work.frame_rgb_size",
                index = index,
                bytes = pixels.len(),
                expected = expected,
                width = width,
                height = height
            )
            .into_owned());
        }
        snapshot.frames.push(CanvasFrameSnapshot {
            pixels,
            delay_ms: delay as u8,
        });
    }
    Ok(ScreenArtDoc {
        name,
        description,
        width,
        height,
        format,
        snapshot,
        hash: stored,
    })
}

/// Lista as obras de uma pasta, em ordem de nome, com miniatura. Pasta
/// inexistente é lista vazia; arquivo inválido fica de fora em vez de derrubar
/// a lista.
pub fn list(dir: &Path) -> Result<Vec<ScreenArtEntry>, String> {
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
                .map(|ext| ext.eq_ignore_ascii_case(SCREEN_ART_EXTENSION))
                != Some(true)
        {
            continue;
        }
        let Ok(doc) = load(&path) else {
            continue;
        };
        let bytes = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        let (thumb_width, thumb_height, thumbnail) = doc.thumbnail();
        out.push(ScreenArtEntry {
            path,
            name: doc.name,
            description: doc.description,
            frames: doc.snapshot.frames.len(),
            width: doc.width,
            height: doc.height,
            hash: doc.hash,
            bytes,
            thumbnail,
            thumb_width,
            thumb_height,
        });
    }
    out.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| left.path.cmp(&right.path)));
    Ok(out)
}

/// Renomeia uma obra: grava o documento com o nome novo (create-only) e só
/// então remove o antigo. Se a gravação falhar, o antigo fica intacto.
pub fn rename(dir: &Path, path: &Path, new_name: &str) -> Result<PathBuf, String> {
    validate_name(new_name)?;
    let doc = load(path)?;
    if doc.name.trim() == new_name.trim() {
        return Err(t!("artlib.work.rename_same_name").into_owned());
    }
    let renamed = ScreenArtDoc::new(
        new_name.trim(),
        doc.description.clone(),
        doc.width,
        doc.height,
        doc.format,
        doc.snapshot.clone(),
    )?;
    let target = renamed.save(dir)?;
    if target == path {
        // Mesmo slug: o create-only não sobrescreve o próprio arquivo; desfaz
        // a gravação e explica, em vez de deixar duas obras iguais.
        let _ = fs::remove_file(&target);
        return Err(t!("artlib.work.rename_same_file").into_owned());
    }
    if let Err(error) = fs::remove_file(path) {
        let _ = fs::remove_file(&target);
        return Err(t!(
            "artlib.work.rename_remove_failed",
            path = path.display().to_string(),
            error = error.to_string()
        )
        .into_owned());
    }
    Ok(target)
}

/// Apaga uma obra. A confirmação é da tela; aqui só o efeito.
pub fn delete(path: &Path) -> Result<(), String> {
    fs::remove_file(path).map_err(|error| {
        t!(
            "artlib.work.delete_failed",
            path = path.display().to_string(),
            error = error.to_string()
        )
        .into_owned()
    })
}

/// Conveniência para a tela: o documento de uma prancheta viva.
pub fn doc_from_canvas(
    name: &str,
    description: &str,
    canvas: &ScreenCanvas,
    format: PixelFormat,
) -> Result<ScreenArtDoc, String> {
    ScreenArtDoc::new(
        name,
        description,
        canvas.width(),
        canvas.height(),
        format,
        canvas.snapshot(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::ScreenPanel;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-screen-artlib-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn canvas() -> ScreenCanvas {
        let mut canvas =
            ScreenCanvas::from_panel(Some(ScreenPanel::KEYBOARD_320X172)).expect("painel");
        canvas.paint(0, 0, [1, 2, 3]);
        canvas.add_frame().expect("quadro");
        canvas.paint(4, 4, [4, 5, 6]);
        canvas
    }

    fn doc(name: &str) -> ScreenArtDoc {
        doc_from_canvas(name, "obra da tela", &canvas(), PixelFormat::Rgb565).expect("monta")
    }

    #[test]
    fn a_screen_work_round_trips_with_pixels_delays_hash_and_thumbnail() {
        let dir = scratch("roundtrip");
        let doc = doc("Minha Prancheta");
        let path = doc.save(&dir).expect("grava");
        assert_eq!(path.file_name().unwrap(), "minha-prancheta.json");
        let loaded = load(&path).expect("lê");
        assert_eq!(loaded.name, "Minha Prancheta");
        assert_eq!(loaded.width, 320);
        assert_eq!(loaded.format, PixelFormat::Rgb565);
        assert_eq!(loaded.hash, doc.hash);
        assert_eq!(loaded.snapshot, doc.snapshot);
        assert_eq!(loaded.snapshot.frames.len(), 2);
        assert_eq!(&loaded.snapshot.frames[0].pixels[..3], &[1, 2, 3]);

        let entries = list(&dir).expect("lista");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].frames, 2);
        assert_eq!(entries[0].thumb_width, THUMBNAIL_WIDTH);
        assert_eq!(entries[0].thumb_height, 34, "320×172 vira 64×34");
        assert_eq!(entries[0].thumbnail.len(), THUMBNAIL_WIDTH * 34 * 3);
        assert!(entries[0].bytes > 0);
        assert_ne!(entries[0].hash, 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_twice_is_create_only_and_the_first_file_stays_untouched() {
        let dir = scratch("create-only");
        let first = doc("Obra");
        let path = first.save(&dir).expect("primeira");
        let before = fs::read_to_string(&path).unwrap();
        let error = doc("Obra").save(&dir).expect_err("create-only");
        assert!(error.contains("já existe"), "{error}");
        assert!(error.contains("create-only"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        let other = doc("Outra Obra").save(&dir).expect("outro nome");
        assert_ne!(other, path);
        assert_eq!(list(&dir).unwrap().len(), 2);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rename_rewrites_the_name_and_hash_then_removes_the_old_file() {
        let dir = scratch("rename");
        let old = doc("Antiga").save(&dir).expect("grava");
        let old_text = fs::read_to_string(&old).unwrap();
        let new = rename(&dir, &old, "Nova Obra").expect("renomeia");
        assert_eq!(new.file_name().unwrap(), "nova-obra.json");
        assert!(!old.exists(), "a antiga saiu depois da gravação");
        let loaded = load(&new).expect("lê a nova");
        assert_eq!(loaded.name, "Nova Obra");
        assert_eq!(loaded.snapshot.frames.len(), 2);
        // O hash cobre o nome: o arquivo novo não é o antigo com outro path.
        assert_ne!(fs::read_to_string(&new).unwrap(), old_text);
        assert!(loaded.hash != 0);
        // Renomear para um nome ocupado não toca em nada.
        let other = doc("Ocupada").save(&dir).expect("outra");
        let other_before = fs::read_to_string(&other).unwrap();
        let error = rename(&dir, &new, "Ocupada").expect_err("create-only no rename");
        assert!(error.contains("já existe"), "{error}");
        assert!(new.exists() && other.exists());
        assert_eq!(fs::read_to_string(&other).unwrap(), other_before);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn delete_removes_the_file_and_a_missing_dir_lists_empty() {
        let dir = scratch("delete");
        let path = doc("Some").save(&dir).expect("grava");
        assert_eq!(list(&dir).unwrap().len(), 1);
        delete(&path).expect("apaga");
        assert!(!path.exists());
        assert!(list(&dir).unwrap().is_empty());
        let missing = std::env::temp_dir().join("epomaker-gui-screen-artlib-nao-existe-xyz");
        let _ = fs::remove_dir_all(&missing);
        assert!(list(&missing).unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn names_are_validated_and_a_hand_edited_file_fails_the_hash() {
        assert!(validate_name("Obra").is_ok());
        assert!(validate_name("   ").is_err());
        let long = "a".repeat(MAX_NAME_CHARS + 1);
        let error = validate_name(&long).expect_err("limite");
        assert!(error.contains("limite"), "{error}");
        assert!(validate_name("a\nb").is_err());

        let dir = scratch("hash");
        let path = doc("Obra").save(&dir).expect("grava");
        let text = fs::read_to_string(&path).unwrap();
        let edited = text.replace("obra da tela", "adulterada");
        assert_ne!(text, edited);
        fs::write(&path, &edited).unwrap();
        let error = load(&path).expect_err("hash não confere");
        assert!(error.contains("não confere"), "{error}");
        assert!(error.contains("editado fora do app"), "{error}");
        assert!(list(&dir).unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_doc_refuses_frames_that_do_not_match_the_panel() {
        let mut canvas = canvas();
        let mut snapshot = canvas.snapshot();
        snapshot.frames[0].pixels.pop();
        let error = ScreenArtDoc::new(
            "Torta",
            "",
            canvas.width(),
            canvas.height(),
            PixelFormat::Rgb565,
            snapshot,
        )
        .expect_err("quadro torto");
        assert!(error.contains("RGB"), "{error}");
        // Um atraso fora do byte também não entra.
        let mut snapshot = canvas.snapshot();
        snapshot.frames[0].delay_ms = 0;
        assert!(ScreenArtDoc::new(
            "Zero",
            "",
            canvas.width(),
            canvas.height(),
            PixelFormat::Rgb565,
            snapshot
        )
        .is_err());
        canvas.select(0);
        assert_eq!(canvas.current().delay_ms, crate::screen_canvas::DEFAULT_DELAY_MS);
    }
}
