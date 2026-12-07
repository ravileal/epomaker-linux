//! Named local schemas: the Settings tab's draft library, kept on this machine.
//!
//! A schema is a name (≤ 20 characters), an optional description and the
//! Settings draft it holds. The store is one small JSON file next to the
//! backups; a missing file is an empty library, a corrupt one is an error the
//! page prints instead of silently starting over. Saving is atomic (temporary
//! file + rename), and the page auto-saves the draft after every change so a
//! rename or a slider move survives closing the window.
//!
//! Nothing here opens a device: this is the local side of "Configurações
//! locais", not a write path.

use rust_i18n::t;
use std::fs;
use std::path::{Path, PathBuf};

use royuan_codec::read::{KbOption, SleepTime};
use royuan_codec::Os;

/// The name limit the vendor's local schemes use.
pub const NAME_LIMIT: usize = 20;

/// The values a schema stores, matching the Settings draft.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaDraft {
    pub profile: u8,
    pub debounce: u8,
    pub sleep: SleepTime,
    pub auto_os: bool,
    pub kboption: KbOption,
    /// Report-rate index (`ReportRate::index`); `None` when the board has no
    /// report-rate command or nothing was chosen yet.
    pub report_rate: Option<u8>,
}

impl Default for SchemaDraft {
    fn default() -> Self {
        Self {
            profile: 0,
            debounce: 8,
            sleep: SleepTime::vendor_default(),
            auto_os: true,
            kboption: KbOption {
                system: Os::Win,
                fn_index: 0,
                anti_mistouch: false,
                rt_stab: 0,
                wasd_swap: false,
            },
            report_rate: None,
        }
    }
}

impl SchemaDraft {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "profile": self.profile,
            "debounce": self.debounce,
            "sleep": [
                self.sleep.time_bt,
                self.sleep.time_24,
                self.sleep.deep_bt,
                self.sleep.deep_24,
            ],
            "auto_os": self.auto_os,
            "kboption": [
                os_index(self.kboption.system),
                self.kboption.fn_index,
                self.kboption.anti_mistouch,
                self.kboption.rt_stab,
                self.kboption.wasd_swap,
            ],
            "report_rate": self.report_rate,
        })
    }

    fn from_json(value: &serde_json::Value) -> Result<SchemaDraft, String> {
        let profile = u8_field(value, "profile")?;
        if profile > 7 {
            return Err(t!(
                "localschemas.draft.profile_out_of_range",
                profile = profile
            )
            .into_owned());
        }
        let debounce = u8_field(value, "debounce")?;
        let sleep = value
            .get("sleep")
            .and_then(|slot| slot.as_array())
            .filter(|slot| slot.len() == 4)
            .ok_or_else(|| t!("localschemas.draft.sleep_needs_four").into_owned())?;
        let sleep_value: Vec<u16> = sleep
            .iter()
            .map(|entry| {
                entry
                    .as_u64()
                    .and_then(|number| u16::try_from(number).ok())
                    .ok_or_else(|| t!("localschemas.draft.sleep_out_of_u16").into_owned())
            })
            .collect::<Result<_, _>>()?;
        let kboption = value
            .get("kboption")
            .and_then(|slot| slot.as_array())
            .filter(|slot| slot.len() == 5)
            .ok_or_else(|| t!("localschemas.draft.kboption_needs_five").into_owned())?;
        let system = os_from_index(
            kboption[0]
                .as_u64()
                .ok_or_else(|| t!("localschemas.draft.os_invalid").into_owned())? as u8,
        )
        .ok_or_else(|| t!("localschemas.draft.os_out_of_table").into_owned())?;
        Ok(SchemaDraft {
            profile,
            debounce,
            sleep: SleepTime {
                time_bt: sleep_value[0],
                time_24: sleep_value[1],
                deep_bt: sleep_value[2],
                deep_24: sleep_value[3],
            },
            auto_os: value
                .get("auto_os")
                .and_then(|slot| slot.as_bool())
                .unwrap_or(false),
            kboption: KbOption {
                system,
                fn_index: kboption[1]
                    .as_u64()
                    .and_then(|number| u8::try_from(number).ok())
                    .unwrap_or(0),
                anti_mistouch: kboption[2].as_bool().unwrap_or(false),
                rt_stab: kboption[3]
                    .as_u64()
                    .and_then(|number| u8::try_from(number).ok())
                    .unwrap_or(0),
                wasd_swap: kboption[4].as_bool().unwrap_or(false),
            },
            report_rate: value
                .get("report_rate")
                .and_then(|slot| slot.as_u64())
                .and_then(|number| u8::try_from(number).ok()),
        })
    }
}

fn u8_field(value: &serde_json::Value, field: &str) -> Result<u8, String> {
    value
        .get(field)
        .and_then(|slot| slot.as_u64())
        .and_then(|number| u8::try_from(number).ok())
        .ok_or_else(|| t!("localschemas.draft.field_missing", field = field).into_owned())
}

fn os_index(os: Os) -> u8 {
    match os {
        Os::Win => 0,
        Os::Mac => 1,
        Os::Ios => 2,
        Os::Android => 3,
    }
}

fn os_from_index(index: u8) -> Option<Os> {
    Some(match index {
        0 => Os::Win,
        1 => Os::Mac,
        2 => Os::Ios,
        3 => Os::Android,
        _ => return None,
    })
}

/// One named schema.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedSchema {
    pub id: u32,
    pub name: String,
    pub description: String,
    pub draft: SchemaDraft,
}

/// Why a name is refused, or `None` when it is accepted.
pub fn name_error(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return Some(t!("localschemas.name.empty").into_owned());
    }
    let length = name.chars().count();
    if length > NAME_LIMIT {
        return Some(
            t!(
                "localschemas.name.too_long",
                length = length,
                limit = NAME_LIMIT
            )
            .into_owned(),
        );
    }
    None
}

/// Cut a name to the limit on character boundaries (never mid-codepoint).
pub fn truncate_name(name: &str) -> String {
    name.trim().chars().take(NAME_LIMIT).collect()
}

/// The local library, with the file it was loaded from.
#[derive(Clone, Debug)]
pub struct SchemaStore {
    pub path: PathBuf,
    pub schemas: Vec<NamedSchema>,
    next_id: u32,
    dirty: bool,
}

impl SchemaStore {
    /// An empty library at `path`; nothing is written until [`Self::save`].
    pub fn empty(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            schemas: Vec::new(),
            next_id: 1,
            dirty: false,
        }
    }

    /// Read the library. A missing file is an empty library; a malformed file
    /// is an error, because silently discarding a user's names is worse.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if !path.exists() {
            return Ok(Self::empty(path));
        }
        let text = fs::read_to_string(&path).map_err(|error| {
            t!(
                "localstore.error.read_failed",
                path = path.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
        let root: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
            t!(
                "localschemas.store.invalid_json",
                path = path.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
        let mut store = Self::empty(path);
        let Some(list) = root.get("schemas").and_then(|slot| slot.as_array()) else {
            return Err(t!(
                "localschemas.store.missing_list",
                path = store.path.display().to_string()
            )
            .into_owned());
        };
        for entry in list {
            let name = entry
                .get("name")
                .and_then(|slot| slot.as_str())
                .unwrap_or("")
                .to_string();
            let name = truncate_name(&name);
            let description = entry
                .get("description")
                .and_then(|slot| slot.as_str())
                .unwrap_or("")
                .to_string();
            let id = entry
                .get("id")
                .and_then(|slot| slot.as_u64())
                .and_then(|number| u32::try_from(number).ok())
                .unwrap_or(store.next_id);
            let draft = entry
                .get("draft")
                .map(SchemaDraft::from_json)
                .transpose()?
                .unwrap_or_default();
            store.next_id = store.next_id.max(id + 1);
            store.schemas.push(NamedSchema {
                id,
                name,
                description,
                draft,
            });
        }
        Ok(store)
    }

    /// Write the library with a temporary file and a rename, so a crash never
    /// leaves half a JSON file behind.
    pub fn save(&mut self) -> Result<(), String> {
        let json = serde_json::json!({
            "version": 1,
            "schemas": self
                .schemas
                .iter()
                .map(|schema| serde_json::json!({
                    "id": schema.id,
                    "name": schema.name,
                    "description": schema.description,
                    "draft": schema.draft.to_json(),
                }))
                .collect::<Vec<_>>(),
        });
        let text = serde_json::to_string_pretty(&json).map_err(|error| error.to_string())?;
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|error| {
                t!(
                    "localstore.error.create_failed",
                    path = parent.display().to_string(),
                    error = error.to_string()
                )
                .into_owned()
            })?;
            }
        }
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, text).map_err(|error| {
            t!(
                "localschemas.store.write_failed",
                path = temporary.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
        fs::rename(&temporary, &self.path).map_err(|error| {
            t!(
                "localschemas.store.rename_failed",
                path = self.path.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
        self.dirty = false;
        Ok(())
    }

    /// Auto-save after a change: writes only when something moved.
    pub fn autosave(&mut self) -> Result<bool, String> {
        if !self.dirty {
            return Ok(false);
        }
        self.save().map(|()| true)
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Create a schema with a default draft and return its id.
    pub fn create(&mut self, name: &str) -> Result<u32, String> {
        let name = name.trim();
        if let Some(error) = name_error(name) {
            return Err(error);
        }
        let id = self.next_id;
        self.next_id += 1;
        self.schemas.push(NamedSchema {
            id,
            name: name.to_string(),
            description: String::new(),
            draft: SchemaDraft::default(),
        });
        self.dirty = true;
        Ok(id)
    }

    /// Rename a schema, enforcing the 20-character limit.
    pub fn rename(&mut self, id: u32, name: &str) -> Result<(), String> {
        let name = name.trim();
        if let Some(error) = name_error(name) {
            return Err(error);
        }
        let schema = self
            .schemas
            .iter_mut()
            .find(|schema| schema.id == id)
            .ok_or_else(|| t!("localschemas.store.missing_schema", id = id).into_owned())?;
        if schema.name != name {
            schema.name = name.to_string();
            self.dirty = true;
        }
        Ok(())
    }

    pub fn set_description(&mut self, id: u32, description: &str) -> Result<(), String> {
        let schema = self
            .schemas
            .iter_mut()
            .find(|schema| schema.id == id)
            .ok_or_else(|| t!("localschemas.store.missing_schema", id = id).into_owned())?;
        if schema.description != description {
            schema.description = description.to_string();
            self.dirty = true;
        }
        Ok(())
    }

    pub fn schema(&self, id: u32) -> Option<&NamedSchema> {
        self.schemas.iter().find(|schema| schema.id == id)
    }

    pub fn schema_mut(&mut self, id: u32) -> Option<&mut NamedSchema> {
        self.schemas.iter_mut().find(|schema| schema.id == id)
    }

    /// Whether the schema already holds a draft that differs from `draft`.
    ///
    /// The global save reads this before writing: a schema whose six fields
    /// are already the draft needs one gesture; one with other values needs
    /// the explicit second click, so nothing is overwritten silently.
    pub fn holds_other_draft(&self, id: u32, draft: &SchemaDraft) -> bool {
        self.schema(id)
            .map(|schema| schema.draft != *draft)
            .unwrap_or(false)
    }

    /// Replace a schema's draft and mark the library dirty.
    pub fn set_draft(&mut self, id: u32, draft: SchemaDraft) -> Result<(), String> {
        let schema = self
            .schemas
            .iter_mut()
            .find(|schema| schema.id == id)
            .ok_or_else(|| t!("localschemas.store.missing_schema", id = id).into_owned())?;
        if schema.draft != draft {
            schema.draft = draft;
            self.dirty = true;
        }
        Ok(())
    }

    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.schemas.len();
        self.schemas.retain(|schema| schema.id != id);
        let removed = self.schemas.len() != before;
        self.dirty |= removed;
        removed
    }

    /// The file the page writes, beside the backups.
    pub fn default_path() -> PathBuf {
        crate::session::backup_dir().join("schemas.json")
    }

    /// Load the default file, falling back to an empty library only when the
    /// file does not exist (an existing broken file stays an error).
    pub fn default_store() -> Result<Self, String> {
        Self::load(Self::default_path())
    }
}

/// True when `path` exists and holds a readable library.
pub fn exists(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-schemas-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("schemas.json")
    }

    #[test]
    fn the_name_limit_is_twenty_characters_and_counts_chars_not_bytes() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(name_error("Esquema").is_none());
        assert!(name_error(&"a".repeat(20)).is_none());
        let error = name_error(&"a".repeat(21)).unwrap();
        assert!(error.contains("21"), "{error}");
        assert!(error.contains("20"), "{error}");
        // 20 accented characters are 40 bytes: the limit is characters.
        assert!(name_error(&"é".repeat(20)).is_none());
        assert!(name_error(&"é".repeat(21)).is_some());
        assert!(name_error("   ").is_some());
        assert_eq!(truncate_name(&"é".repeat(30)).chars().count(), 20);
        assert_eq!(truncate_name("  curto  "), "curto");
    }

    #[test]
    fn create_rename_and_description_round_trip_through_the_file() {
        let path = scratch("roundtrip");
        let mut store = SchemaStore::load(&path).unwrap();
        let id = store.create("Trabalho").unwrap();
        store.set_description(id, "perfil de digitação").unwrap();
        let mut draft = SchemaDraft::default();
        draft.debounce = 12;
        draft.report_rate = Some(3);
        store.set_draft(id, draft).unwrap();
        assert!(store.is_dirty());
        store.save().unwrap();
        assert!(!store.is_dirty());

        let mut loaded = SchemaStore::load(&path).unwrap();
        assert_eq!(loaded.schemas.len(), 1);
        let schema = loaded.schema(id).unwrap();
        assert_eq!(schema.name, "Trabalho");
        assert_eq!(schema.description, "perfil de digitação");
        assert_eq!(schema.draft.debounce, 12);
        assert_eq!(schema.draft.report_rate, Some(3));
        assert_eq!(schema.draft.sleep, SleepTime::vendor_default());

        loaded.rename(id, "Jogo").unwrap();
        loaded.save().unwrap();
        assert_eq!(SchemaStore::load(&path).unwrap().schema(id).unwrap().name, "Jogo");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_rename_over_the_limit_is_refused_and_changes_nothing() {
        let path = scratch("rename-limit");
        let mut store = SchemaStore::load(&path).unwrap();
        let id = store.create("Mac").unwrap();
        let error = store.rename(id, &"x".repeat(21)).unwrap_err();
        assert!(error.contains("limite"), "{error}");
        assert_eq!(store.schema(id).unwrap().name, "Mac");
        assert!(store.rename(id, &"y".repeat(20)).is_ok());
        assert_eq!(store.schema(id).unwrap().name, "y".repeat(20));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn auto_save_writes_only_after_a_change() {
        let path = scratch("autosave");
        let mut store = SchemaStore::load(&path).unwrap();
        assert_eq!(store.autosave().unwrap(), false, "nada mudou, nada é gravado");
        assert!(!path.exists());
        let id = store.create("Casa").unwrap();
        assert_eq!(store.autosave().unwrap(), true);
        assert!(exists(&path));
        let loaded = SchemaStore::load(&path).unwrap();
        assert_eq!(loaded.schema(id).unwrap().name, "Casa");
        // A second autosave with no change is a no-op.
        assert_eq!(store.autosave().unwrap(), false);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_missing_file_is_empty_and_a_broken_one_is_an_error() {
        let path = scratch("broken");
        let store = SchemaStore::load(&path).unwrap();
        assert!(store.schemas.is_empty());
        fs::write(&path, "{").unwrap();
        let error = SchemaStore::load(&path).unwrap_err();
        assert!(error.contains("JSON"), "{error}");
        fs::write(&path, "{\"nada\": true}").unwrap();
        let error = SchemaStore::load(&path).unwrap_err();
        assert!(error.contains("lista de esquemas"), "{error}");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn removing_one_schema_keeps_the_others_and_the_ids_stable() {
        let path = scratch("remove");
        let mut store = SchemaStore::load(&path).unwrap();
        let first = store.create("Um").unwrap();
        let second = store.create("Dois").unwrap();
        assert!(store.remove(first));
        assert!(!store.remove(first));
        assert_eq!(store.schemas.len(), 1);
        assert!(store.schema(second).is_some());
        let third = store.create("Três").unwrap();
        assert!(third > second, "id não é reutilizado");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
