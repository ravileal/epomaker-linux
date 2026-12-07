//! Biblioteca de efeitos salvos (`我的作品` / *My Works*): o formulário de luz
//! guardado em disco.
//!
//! Uma "obra" aqui é o que a sub-aba Light tem em tela — a identidade do efeito
//! (pelo nome estável do codec, nunca por um byte solto), velocidade, nível de
//! brilho, opção, cor e o flag Shining — num `.json` legível em
//! `$XDG_DATA_HOME/epomaker/light-works`, ou
//! `~/.local/share/epomaker/light-works`.
//!
//! As duas regras são as mesmas de [`crate::artlib`], de propósito:
//!
//! * **create-only**: a gravação abre o arquivo com `create_new`; um efeito com
//!   o mesmo nome nunca é sobrescrito, e o erro diz isso em vez de truncar;
//! * **com hash**: o arquivo carrega o FNV-1a de 64 bits do seu próprio
//!   conteúdo canônico; carregar recomputa e recusa um arquivo editado à mão.
//!
//! Renomear é criar o arquivo novo (create-only) e só então apagar o antigo;
//! apagar é um `remove_file`. Nada aqui abre HID: aplicar uma obra só copia os
//! campos para o formulário, que continua passando pelo plano e pela confirmação.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use royuan_codec::effects::Effect;
use royuan_codec::Family;
use serde_json::{json, Map, Value};

use crate::artlib::{hash_text, slug};
use rust_i18n::t;

/// Versão do documento. Um arquivo com outro número não é lido.
pub const WORK_SCHEMA: u64 = 1;

/// Extensão das obras (`.json`, para o humano abrir e ler).
pub const WORK_EXTENSION: &str = "json";

/// Teto da velocidade no host (0 lento .. 4 rápido).
pub const MAX_SPEED: u8 = 4;
/// Teto do nível de brilho (0 escuro .. 4 brilho); o byte do fio é o nível.
pub const MAX_BRIGHTNESS_LEVEL: u8 = 4;
/// Teto do nibble de opção (`option << 4` do byte 4).
pub const MAX_OPTION: u8 = 15;

/// Uma obra no disco, já validada e com o hash conferido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectDoc {
    pub name: String,
    pub note: String,
    /// A identidade do codec, não um id de família: o id é resolvido de novo
    /// quando a obra é aplicada à placa atual.
    pub effect: Effect,
    pub speed: u8,
    pub brightness: u8,
    pub option: u8,
    pub rgb: [u8; 3],
    pub random_color: bool,
    /// FNV-1a do conteúdo canônico (sem o próprio campo do hash).
    pub hash: u64,
}

/// Uma linha da lista de obras.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectEntry {
    pub path: PathBuf,
    pub name: String,
    pub note: String,
    pub effect: Effect,
    pub speed: u8,
    pub brightness: u8,
    pub option: u8,
    pub rgb: [u8; 3],
    pub random_color: bool,
    pub hash: u64,
    pub bytes: u64,
}

impl EffectEntry {
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.display().to_string())
    }

    /// The literal pairing a saved work's name does not carry: the vendor's
    /// English label, the codec key and the wire id in `family`.
    ///
    /// `"Wave · LightWave · id 3 (Gen2)"`. A bare `id N` never appears alone,
    /// and without a family the id is omitted instead of guessed — the identity
    /// is resolved again when the work is applied.
    pub fn identity_label(&self, family: Option<Family>) -> String {
        match family {
            Some(family) => t!(
                "effect.identity.with_id",
                en = self.effect.en(),
                key = self.effect.key(),
                id = self.effect.id(family),
                family = family.name()
            )
            .into_owned(),
            None => t!(
                "effect.identity.without_id",
                en = self.effect.en(),
                key = self.effect.key()
            )
            .into_owned(),
        }
    }
}

/// Pasta padrão das obras. `None` quando nem `XDG_DATA_HOME` nem `HOME`
/// existem — a tela mostra o motivo em vez de gravar num caminho inventado.
pub fn work_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or_else(|| {
            t!("effect.error.no_home").into_owned()
        })?;
    Ok(base.join("epomaker").join("light-works"))
}

impl EffectDoc {
    /// Monta a obra a partir do que a sub-aba Light tem em tela.
    pub fn new(
        name: impl Into<String>,
        note: impl Into<String>,
        effect: Effect,
        speed: u8,
        brightness: u8,
        option: u8,
        rgb: [u8; 3],
        random_color: bool,
    ) -> Self {
        let mut doc = Self {
            name: name.into(),
            note: note.into(),
            effect,
            speed,
            brightness,
            option,
            rgb,
            random_color,
            hash: 0,
        };
        doc.hash = doc.recomputed_hash();
        doc
    }

    /// O conteúdo canônico, sem o campo `hash`.
    fn payload(&self) -> Value {
        json!({
            "schema": WORK_SCHEMA,
            "name": self.name,
            "note": self.note,
            "effect": self.effect.key(),
            "speed": self.speed,
            "brightness": self.brightness,
            "option": self.option,
            "rgb": [self.rgb[0], self.rgb[1], self.rgb[2]],
            "random_color": self.random_color,
        })
    }

    /// O hash do conteúdo como ele está agora (sem o campo do hash).
    pub fn recomputed_hash(&self) -> u64 {
        hash_text(&self.payload().to_string())
    }

    /// O arquivo inteiro: o conteúdo canônico mais o campo `hash`.
    pub fn to_json(&self) -> String {
        let mut payload = self.payload();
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
        fs::create_dir_all(dir)
            .map_err(|error| t!("effect.error.create_dir", path = dir.display(), error = error).into_owned())?;
        let path = dir.join(format!("{}.{}", slug(&self.name), WORK_EXTENSION));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    t!("effect.error.already_exists", path = path.display()).into_owned()
                } else {
                    t!("effect.error.create_dir", path = path.display(), error = error).into_owned()
                }
            })?;
        let text = self.to_json();
        file.write_all(text.as_bytes())
            .and_then(|_| file.write_all(b"\n"))
            .and_then(|_| file.flush())
            .map_err(|error| t!("effect.error.write_failed", path = path.display(), error = error).into_owned())?;
        Ok(path)
    }
}

fn u64_of(value: &Value, what: &str) -> Result<u64, String> {
    value
        .as_u64()
        .ok_or_else(|| t!("effect.error.field_missing_or_not_number", field = what).into_owned())
}

fn byte_of(value: &Value, what: &str) -> Result<u8, String> {
    u8::try_from(u64_of(value, what)?).map_err(|_| t!("effect.error.above_255", field = what).into_owned())
}

fn level_of(value: &Value, what: &str, max: u8) -> Result<u8, String> {
    let byte = byte_of(value, what)?;
    if byte > max {
        return Err(t!(
            "effect.error.above_max",
            field = what,
            value = byte,
            max = max
        )
        .into_owned());
    }
    Ok(byte)
}

fn rgb_of(value: &Value) -> Result<[u8; 3], String> {
    let array = value
        .as_array()
        .ok_or_else(|| t!("effect.error.rgb_not_list").into_owned())?;
    if array.len() != 3 {
        return Err(t!("effect.error.rgb_channels", count = array.len()).into_owned());
    }
    let mut rgb = [0u8; 3];
    for (index, channel) in array.iter().enumerate() {
        rgb[index] = byte_of(channel, &t!("light.field.channel").into_owned())?;
    }
    Ok(rgb)
}

/// Lê e valida uma obra: schema, efeito, faixas, cor e hash. Um arquivo editado
/// fora do app é recusado com o motivo, sem tentar adivinhar.
pub fn load(path: &Path) -> Result<EffectDoc, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| t!("effect.error.read_failed", path = path.display(), error = error).into_owned())?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| t!("effect.error.not_work_json", path = path.display(), error = error).into_owned())?;
    let object = value
        .as_object()
        .ok_or_else(|| t!("effect.error.root_not_object", path = path.display()).into_owned())?;
    let schema = u64_of(&value["schema"], "schema")?;
    if schema != WORK_SCHEMA {
        return Err(t!(
                "effect.error.schema_mismatch",
                path = path.display(),
                schema = schema,
                expected = WORK_SCHEMA
            )
            .into_owned());
    }
    let stored = value["hash"]
        .as_str()
        .and_then(|text| u64::from_str_radix(text, 16).ok())
        .ok_or_else(|| t!("effect.error.hash_missing", path = path.display()).into_owned())?;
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
                "effect.error.hash_mismatch",
                path = path.display(),
                stored = format!("{stored:016x}"),
                computed = format!("{recomputed:016x}")
            )
            .into_owned());
    }
    let effect_name = value["effect"]
        .as_str()
        .ok_or_else(|| t!("effect.error.effect_missing", path = path.display()).into_owned())?;
    let effect = Effect::from_label(effect_name).ok_or_else(|| {
        t!(
                "effect.error.effect_unknown",
                path = path.display(),
                effect = format!("{effect_name:?}")
            )
            .into_owned()
    })?;
    Ok(EffectDoc {
        name: value["name"].as_str().map(|name| name.to_string())
            .unwrap_or_else(|| t!("effect.default_name").into_owned()),
        note: value["note"].as_str().unwrap_or("").to_string(),
        effect,
        speed: level_of(&value["speed"], "speed", MAX_SPEED)?,
        brightness: level_of(&value["brightness"], "brightness", MAX_BRIGHTNESS_LEVEL)?,
        option: level_of(&value["option"], "option", MAX_OPTION)?,
        rgb: rgb_of(&value["rgb"])?,
        random_color: value["random_color"].as_bool().unwrap_or(false),
        hash: stored,
    })
}

/// Lista as obras de uma pasta, em ordem de nome. Pasta inexistente é lista
/// vazia (a primeira gravação a cria); arquivo inválido fica de fora em vez de
/// derrubar a lista.
pub fn list(dir: &Path) -> Result<Vec<EffectEntry>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(dir)
        .map_err(|error| t!("effect.error.list_failed", path = dir.display(), error = error).into_owned())?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file()
            || path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case(WORK_EXTENSION))
                != Some(true)
        {
            continue;
        }
        let Ok(doc) = load(&path) else {
            continue;
        };
        let bytes = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        out.push(EffectEntry {
            path,
            name: doc.name,
            note: doc.note,
            effect: doc.effect,
            speed: doc.speed,
            brightness: doc.brightness,
            option: doc.option,
            rgb: doc.rgb,
            random_color: doc.random_color,
            hash: doc.hash,
            bytes,
        });
    }
    out.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| left.path.cmp(&right.path)));
    Ok(out)
}

/// Renomeia uma obra: grava o documento novo (create-only) e só então remove o
/// antigo. O nome vazio é recusado e um alvo já ocupado não é sobrescrito.
pub fn rename(dir: &Path, path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err(t!("effect.error.empty_name").into_owned());
    }
    let mut doc = load(path)?;
    doc.name = new_name.to_string();
    doc.hash = doc.recomputed_hash();
    let target = dir.join(format!("{}.{}", slug(&doc.name), WORK_EXTENSION));
    if target == path {
        // Mesmo slug (por exemplo, só mudou a caixa): reescrever o próprio
        // arquivo é a única gravação que não é create-only, e é o rename pedido.
        let text = doc.to_json();
        fs::write(path, format!("{text}\n"))
            .map_err(|error| t!("effect.error.rename_failed", path = path.display(), error = error).into_owned())?;
        return Ok(path.to_path_buf());
    }
    let saved = doc.save(dir)?;
    fs::remove_file(path)
        .map_err(|error| t!("effect.error.old_file_left", path = saved.display(), error = error).into_owned())?;
    Ok(saved)
}

/// Apaga uma obra do disco. O caminho inexistente é um erro explícito.
pub fn delete(path: &Path) -> Result<(), String> {
    fs::remove_file(path).map_err(|error| t!("effect.error.delete_failed", path = path.display(), error = error).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-effectlib-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn doc(name: &str) -> EffectDoc {
        EffectDoc::new(
            name,
            "primeira obra",
            Effect::Wave,
            2,
            4,
            1,
            [0x12, 0x34, 0x56],
            true,
        )
    }

    /// A work's generated name never replaces the literal pair: the label
    /// carries the vendor's English name, the codec key and the wire id, and
    /// no family means no invented id.
    #[test]
    fn a_saved_work_labels_the_pair_and_never_a_bare_id() {
        let entry = EffectEntry {
            path: PathBuf::from("obra.json"),
            name: "Obra 3".to_string(),
            note: String::new(),
            effect: Effect::Wave,
            speed: 2,
            brightness: 4,
            option: 1,
            rgb: [0x12, 0x34, 0x56],
            random_color: true,
            hash: 7,
            bytes: 10,
        };
        let gen2 = entry.identity_label(Some(Family::Gen2));
        assert_eq!(gen2, "Wave · LightWave · id 4 (gen2)");
        assert!(gen2.starts_with("Wave · LightWave"), "nome do fornecedor e do codec antes do id");
        // Sem família, a identidade continua; o id não é adivinhado.
        let unknown = entry.identity_label(None);
        assert_eq!(unknown, "Wave · LightWave");
        assert!(!unknown.contains("id "));
    }

    #[test]
    fn a_work_round_trips_with_the_hash_and_the_effect_identity() {
        let dir = scratch("roundtrip");
        let saved = doc("Minha Obra").save(&dir).expect("grava");
        assert_eq!(saved.file_name().unwrap(), "minha-obra.json");
        let loaded = load(&saved).expect("lê");
        assert_eq!(loaded.name, "Minha Obra");
        assert_eq!(loaded.note, "primeira obra");
        assert_eq!(loaded.effect, Effect::Wave);
        assert_eq!((loaded.speed, loaded.brightness, loaded.option), (2, 4, 1));
        assert_eq!(loaded.rgb, [0x12, 0x34, 0x56]);
        assert!(loaded.random_color);
        assert_eq!(loaded.hash, doc("Minha Obra").hash);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_twice_is_refused_and_the_first_file_stays_untouched() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let dir = scratch("create-only");
        let path = doc("Obra").save(&dir).expect("primeira gravação");
        let before = fs::read_to_string(&path).unwrap();
        let error = doc("Obra").save(&dir).expect_err("create-only");
        assert!(error.contains("já existe"), "{error}");
        assert!(error.contains("create-only"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_hand_edited_file_fails_the_hash_and_is_not_loaded() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let dir = scratch("hash");
        let path = doc("Obra").save(&dir).expect("grava");
        let text = fs::read_to_string(&path).unwrap();
        let edited = text.replace("primeira obra", "obra adulterada");
        assert_ne!(text, edited);
        fs::write(&path, &edited).unwrap();
        let error = load(&path).expect_err("hash não confere");
        assert!(error.contains("não confere"), "{error}");
        assert!(list(&dir).unwrap().is_empty(), "lista ignora a obra quebrada");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rename_moves_the_only_file_and_delete_empties_the_list() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let dir = scratch("rename-delete");
        let old = doc("Antiga").save(&dir).expect("grava");
        let new = rename(&dir, &old, "Nova Obra").expect("renomeia");
        assert_eq!(new.file_name().unwrap(), "nova-obra.json");
        assert!(!old.exists(), "o arquivo antigo sumiu");
        assert_eq!(load(&new).unwrap().name, "Nova Obra");
        assert_eq!(list(&dir).unwrap().len(), 1);

        let other = doc("Outra").save(&dir).expect("grava outra");
        let error = rename(&dir, &other, "Nova Obra").expect_err("alvo ocupado");
        assert!(error.contains("já existe"), "{error}");
        assert!(other.exists(), "o alvo ocupado não apaga a outra obra");

        delete(&new).expect("apaga");
        assert!(!new.exists());
        assert_eq!(list(&dir).unwrap().len(), 1, "só a outra ficou");
        delete(&new).expect_err("apagar de novo é erro explícito");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_document_out_of_range_or_with_an_unknown_effect_is_refused() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let dir = scratch("ranges");
        let path = doc("Faixa").save(&dir).expect("grava");
        let text = fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();

        // Assinatura válida para o conteúdo adulterado: trocar o brilho e
        // recomputar o hash como se o app tivesse gravado 7.
        let mut object = value.as_object().unwrap().clone();
        object.remove("hash");
        object.insert("brightness".to_string(), json!(7));
        let canonical = Value::Object(object.clone()).to_string();
        let hash = hash_text(&canonical);
        object.insert("hash".to_string(), json!(format!("{hash:016x}")));
        fs::write(&path, serde_json::to_string(&object).unwrap()).unwrap();
        let error = load(&path).expect_err("brilho 7 fora de 0..=4");
        assert!(error.contains("brightness 7"), "{error}");

        // Um efeito que o codec não conhece também é recusado, mesmo com o
        // hash coerente com o texto.
        let mut object = value.as_object().unwrap().clone();
        object.remove("hash");
        object.insert("effect".to_string(), json!("Waterfall"));
        let canonical = Value::Object(object.clone()).to_string();
        let hash = hash_text(&canonical);
        object.insert("hash".to_string(), json!(format!("{hash:016x}")));
        fs::write(&path, serde_json::to_string(&object).unwrap()).unwrap();
        let error = load(&path).expect_err("efeito fora do codec");
        assert!(error.contains("não é uma identidade do codec"), "{error}");
        let _ = fs::remove_dir_all(dir);
    }
}
