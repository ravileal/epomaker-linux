//! The named key-scheme library and the two vendor rules that depend on it.
//!
//! A *scheme* here is the vendor's saved macro playback preset (`键方案`): a
//! name, the playback mode (`循环 / 自动 / 按下`) and the macro slot it plays.
//! The vendor calls the saved macro set its "scheme" (`macro_page` uses the
//! same word), and the only write this library offers is the proven single
//! `0x09` slot — there is no frame that applies a whole 66-key layout in one
//! pass, so the library never pretends to own one.
//!
//! Two supplier sentences are rules about *what a scheme may be assigned to*:
//!
//! * `旋钮不允许设置 “按下播放” 类型的方案` — a knob cannot take a
//!   press-to-play scheme.
//! * `鼠标滚轮向上滚轮向下禁止设置按下播放方式的方案` — mouse-wheel up/down
//!   cannot take the same `touch_repeat` mode.
//!
//! Both name the same wire value (`PlaybackMode::PRESS` / `touch_repeat`), so
//! the rule lives in one function, [`assign_rule`], and every assignment path
//! calls it before a slot is built.

use std::fs;
use std::path::{Path, PathBuf};

use royuan_codec::keymap::PlaybackMode;

use rust_i18n::t;

use crate::macro_page::playback_slot;

/// The name limit the vendor's local schemes use.
pub const NAME_LIMIT: usize = crate::localschemas::NAME_LIMIT;

/// Where a scheme would be assigned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemeTarget {
    /// A keymap slot (the proven single-slot write).
    Key(u8),
    /// The rotary knob; it owns no keymap slot.
    Knob,
    /// Mouse wheel up.
    WheelUp,
    /// Mouse wheel down.
    WheelDown,
}

impl SchemeTarget {
    pub fn label(self) -> String {
        match self {
            SchemeTarget::Key(slot) => t!("keyboard.key_at", slot = slot).into_owned(),
            SchemeTarget::Knob => "knob".to_string(),
            SchemeTarget::WheelUp => t!("keyboard.scheme.wheel_up").into_owned(),
            SchemeTarget::WheelDown => t!("keyboard.scheme.wheel_down").into_owned(),
        }
    }
}

/// One saved scheme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyScheme {
    pub name: String,
    pub playback: PlaybackMode,
    pub macro_index: u8,
}

impl KeyScheme {
    /// The exact 4-byte `0x09` slot this scheme writes.
    pub fn slot(&self) -> Result<[u8; 4], String> {
        playback_slot(self.playback, self.macro_index)
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "playback": self.playback.wire(),
            "macro_index": self.macro_index,
        })
    }

    fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        let name = value
            .get("name")
            .and_then(|slot| slot.as_str())
            .ok_or_else(|| t!("keyboard.scheme.err_name_missing").into_owned())?;
        if let Some(error) = crate::localschemas::name_error(name) {
            return Err(t!("keyboard.scheme.err_name", error = error).into_owned());
        }
        let wire = value
            .get("playback")
            .and_then(|slot| slot.as_u64())
            .and_then(|number| u8::try_from(number).ok())
            .ok_or_else(|| t!("keyboard.scheme.err_playback_missing").into_owned())?;
        let playback = PlaybackMode::try_from_wire(wire)
            .map_err(|error| t!("keyboard.scheme.err_playback", error = error).into_owned())?;
        let macro_index = value
            .get("macro_index")
            .and_then(|slot| slot.as_u64())
            .and_then(|number| u8::try_from(number).ok())
            .ok_or_else(|| t!("keyboard.scheme.err_macro_missing").into_owned())?;
        Ok(Self {
            name: name.to_string(),
            playback,
            macro_index,
        })
    }
}

/// The two vendor rules, applied before a scheme becomes a slot.
pub fn assign_rule(target: SchemeTarget, playback: PlaybackMode) -> Result<(), String> {
    if playback != PlaybackMode::PRESS {
        return Ok(());
    }
    match target {
        SchemeTarget::Knob => {
            Err(t!("keyboard.scheme.rule_knob").into_owned())
        }
        SchemeTarget::WheelUp | SchemeTarget::WheelDown => {
            Err(t!("keyboard.scheme.rule_wheel").into_owned())
        }
        SchemeTarget::Key(_) => Ok(()),
    }
}

/// The library: one JSON file next to the backups.
#[derive(Clone, Debug)]
pub struct KeySchemeStore {
    path: PathBuf,
    schemes: Vec<KeyScheme>,
    dirty: bool,
}

impl Default for KeySchemeStore {
    fn default() -> Self {
        Self::empty(Self::default_path())
    }
}

impl KeySchemeStore {
    pub fn empty(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            schemes: Vec::new(),
            dirty: false,
        }
    }

    /// Load the file; a missing file is an empty library, a broken one is an
    /// error the page prints instead of silently starting over.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if !path.is_file() {
            return Ok(Self::empty(path));
        }
        let text = fs::read_to_string(&path)
            .map_err(|error| {
            t!(
                "keyboard.scheme.store_open_failed",
                path = path.display(),
                error = error
            )
            .into_owned()
        })?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| {
            t!(
                "keyboard.scheme.store_not_json",
                path = path.display(),
                error = error
            )
            .into_owned()
        })?;
        let entries = value
            .as_array()
            .ok_or_else(|| t!("keyboard.scheme.store_root_not_list").into_owned())?;
        let mut schemes = Vec::with_capacity(entries.len());
        for entry in entries {
            schemes.push(KeyScheme::from_json(entry)?);
        }
        Ok(Self {
            path,
            schemes,
            dirty: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn schemes(&self) -> &[KeyScheme] {
        &self.schemes
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Add a scheme, refusing a duplicate or invalid name.
    pub fn create(
        &mut self,
        name: &str,
        playback: PlaybackMode,
        macro_index: u8,
    ) -> Result<usize, String> {
        if let Some(error) = crate::localschemas::name_error(name) {
            return Err(error);
        }
        if self.schemes.iter().any(|scheme| scheme.name == name) {
            return Err(t!("keyboard.scheme.store_duplicate", name = name).into_owned());
        }
        self.schemes.push(KeyScheme {
            name: name.to_string(),
            playback,
            macro_index,
        });
        self.dirty = true;
        Ok(self.schemes.len() - 1)
    }

    pub fn rename(&mut self, index: usize, name: &str) -> Result<(), String> {
        if let Some(error) = crate::localschemas::name_error(name) {
            return Err(error);
        }
        if self
            .schemes
            .iter()
            .enumerate()
            .any(|(other, scheme)| other != index && scheme.name == name)
        {
            return Err(t!("keyboard.scheme.store_duplicate", name = name).into_owned());
        }
        let scheme = self
            .schemes
            .get_mut(index)
            .ok_or_else(|| t!("keyboard.scheme.store_missing_index", index = index).into_owned())?;
        scheme.name = name.to_string();
        self.dirty = true;
        Ok(())
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.schemes.len() {
            return false;
        }
        self.schemes.remove(index);
        self.dirty = true;
        true
    }

    /// Atomic save (temporary file + rename).
    pub fn save(&mut self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                t!(
                    "keyboard.scheme.store_create_dir",
                    path = parent.display(),
                    error = error
                )
                .into_owned()
            })?;
        }
        let list: Vec<serde_json::Value> =
            self.schemes.iter().map(KeyScheme::to_json).collect();
        let text = serde_json::to_string_pretty(&list)
            .map_err(|error| {
            t!("keyboard.scheme.store_json_failed", error = error).into_owned()
        })?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, text)
            .map_err(|error| {
            t!(
                "keyboard.scheme.store_write_failed",
                path = tmp.display(),
                error = error
            )
            .into_owned()
        })?;
        fs::rename(&tmp, &self.path).map_err(|error| {
            t!(
                "keyboard.scheme.store_replace_failed",
                tmp = tmp.display(),
                path = self.path.display(),
                error = error
            )
            .into_owned()
        })?;
        self.dirty = false;
        Ok(())
    }

    pub fn default_path() -> PathBuf {
        crate::session::backup_dir().join("key-schemes.json")
    }

    pub fn default_store() -> Result<Self, String> {
        Self::load(Self::default_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "epomaker-keyscheme-{name}-{}.json",
            std::process::id()
        ))
    }

    #[test]
    fn a_knob_refuses_press_to_play_and_accepts_loop() {
        let error = assign_rule(SchemeTarget::Knob, PlaybackMode::PRESS).unwrap_err();
        assert!(error.contains("Knobs cannot be set"));
        assert!(error.contains("touch_repeat"));
        assert!(assign_rule(SchemeTarget::Knob, PlaybackMode::LOOP).is_ok());
        assert!(assign_rule(SchemeTarget::Knob, PlaybackMode::AUTO).is_ok());
    }

    #[test]
    fn both_wheel_directions_refuse_touch_repeat() {
        for target in [SchemeTarget::WheelUp, SchemeTarget::WheelDown] {
            let error = assign_rule(target, PlaybackMode::PRESS).unwrap_err();
            assert!(error.contains("Mouse wheel up down forbidden"), "{error}");
            assert!(assign_rule(target, PlaybackMode::LOOP).is_ok());
        }
        assert!(assign_rule(SchemeTarget::Key(7), PlaybackMode::PRESS).is_ok());
    }

    #[test]
    fn the_library_creates_saves_and_loads_named_schemes() {
        let path = temp("roundtrip");
        let _ = fs::remove_file(&path);
        let mut store = KeySchemeStore::empty(path.clone());
        assert_eq!(store.create("Jogo", PlaybackMode::LOOP, 3), Ok(0));
        assert_eq!(store.create("Fogo", PlaybackMode::PRESS, 4), Ok(1));
        assert!(store.create("Jogo", PlaybackMode::AUTO, 1).is_err());
        assert!(store.create("", PlaybackMode::LOOP, 1).is_err());
        store.save().unwrap();
        assert!(!store.is_dirty());

        let mut loaded = KeySchemeStore::load(path.clone()).unwrap();
        assert_eq!(loaded.schemes().len(), 2);
        assert_eq!(loaded.schemes()[1].name, "Fogo");
        assert_eq!(loaded.schemes()[1].slot().unwrap(), [0x09, 0x02, 0x04, 0x00]);
        loaded.rename(1, "Neve").unwrap();
        assert!(loaded.remove(0));
        loaded.save().unwrap();
        assert_eq!(KeySchemeStore::load(path.clone()).unwrap().schemes()[0].name, "Neve");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_broken_file_is_an_error_not_an_empty_library() {
        let path = temp("broken");
        fs::write(&path, "{nope").unwrap();
        assert!(KeySchemeStore::load(path.clone()).is_err());
        let _ = fs::remove_file(path);
    }
}
