//! The click sound of the two raw-input test screens.
//!
//! The workspace has no audio crate and this crate must not grow one for a
//! test beep, so the sound is the **system** sound theme, played only when a
//! player is actually installed: `canberra-gtk-play --id=bell`, or `paplay` /
//! `pw-play` over the freedesktop `bell.oga`. Nothing is bundled and nothing
//! is synthesised here.
//!
//! The switch is persisted (`$XDG_CONFIG_HOME/epomaker-gui/prefs.json`, default
//! off) and the page prints the reason when no player exists, instead of
//! pretending a click was heard. Playback is throttled: a held key sends many
//! presses and the beep must not turn into a machine gun.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rust_i18n::t;

/// Minimum gap between two beeps, in milliseconds.
pub const MIN_GAP_MS: u64 = 40;

/// Which installed player the probe found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Player {
    /// `canberra-gtk-play --id=bell` — a theme id, no file needed.
    Canberra,
    /// A file the freedesktop sound theme ships.
    SoundFile { program: PathBuf, file: PathBuf },
}

impl Player {
    /// The command line, as `(program, args)`.
    pub fn command(&self) -> (PathBuf, Vec<String>) {
        match self {
            Self::Canberra => (
                PathBuf::from("canberra-gtk-play"),
                vec!["--id=bell".to_string()],
            ),
            Self::SoundFile { program, file } => {
                (program.clone(), vec![file.display().to_string()])
            }
        }
    }

    /// Short name for the UI: what will actually beep.
    pub fn label(&self) -> String {
        match self {
            Self::Canberra => "canberra-gtk-play (tema \"bell\")".to_string(),
            Self::SoundFile { program, .. } => {
                format!("{} (bell.oga do tema freedesktop)", program.display())
            }
        }
    }

    /// [`Player::label`] in the current locale.
    pub fn label_localized(&self) -> String {
        match self {
            Self::Canberra => t!("clicksound.player.canberra").into_owned(),
            Self::SoundFile { program, .. } => t!(
                "clicksound.player.sound_file",
                program = program.display()
            )
            .into_owned(),
        }
    }
}

/// The state of the switch plus what the probe found.
pub struct ClickSound {
    pub enabled: bool,
    player: Option<Player>,
    /// Where `enabled` is persisted.
    pub path: PathBuf,
    last: Option<Instant>,
    /// Why the last save failed, shown instead of silently losing the choice.
    pub save_error: Option<String>,
}

/// The freedesktop sound file the fallback players use.
pub const SYSTEM_BELL: &str = "/usr/share/sounds/freedesktop/stereo/bell.oga";

/// First executable named `name` inside `dirs`.
pub fn find_in(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    dirs.iter().map(|dir| dir.join(name)).find(|path| {
        std::fs::metadata(path)
            .map(|meta| meta.is_file())
            .unwrap_or(false)
    })
}

/// Look for a player on `PATH`, then for a theme file the fallback can play.
pub fn probe(dirs: &[PathBuf], bell: &Path) -> Option<Player> {
    if find_in(dirs, "canberra-gtk-play").is_some() {
        return Some(Player::Canberra);
    }
    let file = bell.to_path_buf();
    if !file.is_file() {
        return None;
    }
    for program in ["paplay", "pw-play"] {
        if let Some(path) = find_in(dirs, program) {
            return Some(Player::SoundFile { program: path, file });
        }
    }
    None
}

/// Why there is no sound, in the page's own words.
pub const ABSENT: &str = "nenhum reprodutor de som do sistema encontrado (canberra-gtk-play, ou \
                          paplay/pw-play com bell.oga do tema freedesktop); o clique fica sem som";

/// `$XDG_CONFIG_HOME/epomaker-gui/prefs.json`, else `~/.config/…`.
pub fn prefs_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("epomaker-gui").join("prefs.json")
}


impl ClickSound {
    /// Load the switch and probe the machine.
    pub fn load() -> Self {
        Self::load_from(&prefs_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let enabled = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|prefs| prefs.get("click_sound")?.as_bool())
            .unwrap_or(false);
        let dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|value| std::env::split_paths(&value).collect())
            .unwrap_or_default();
        Self {
            enabled,
            player: probe(&dirs, Path::new(SYSTEM_BELL)),
            path: path.to_path_buf(),
            last: None,
            save_error: None,
        }
    }

    /// A switch with no persistence and no probe, for tests.
    pub fn with_player(player: Option<Player>, enabled: bool) -> Self {
        Self {
            enabled,
            player,
            path: PathBuf::new(),
            last: None,
            save_error: None,
        }
    }

    pub fn available(&self) -> bool {
        self.player.is_some()
    }

    pub fn unavailable_reason(&self) -> Option<&'static str> {
        match self.player {
            Some(_) => None,
            None => Some(ABSENT),
        }
    }

    /// [`ClickSound::unavailable_reason`] in the current locale.
    pub fn unavailable_reason_localized(&self) -> Option<String> {
        match self.player {
            Some(_) => None,
            None => Some(t!("clicksound.absent").into_owned()),
        }
    }

    /// What the beep will use, for the tooltip.
    pub fn player_label(&self) -> Option<String> {
        self.player.as_ref().map(Player::label)
    }

    /// [`ClickSound::player_label`] in the current locale.
    pub fn player_label_localized(&self) -> Option<String> {
        self.player.as_ref().map(Player::label_localized)
    }

    /// Persist the switch. A failed write is not fatal — the in-memory choice
    /// stays — so the error is returned for the caller to show, not swallowed.
    ///
    /// The file is shared with the system menu (minimizar/autostart/
    /// notificações), so the write merges this one key instead of replacing the
    /// whole object: toggling the beep must not forget the other switches.
    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        self.enabled = enabled;
        if self.path.as_os_str().is_empty() {
            return Ok(());
        }
        let saved = crate::sysmenu::update_prefs(&self.path, "click_sound", enabled);
        self.save_error = saved.as_ref().err().cloned();
        saved
    }

    /// Whether a press may beep now (enabled, a player exists, throttle clear).
    pub fn due(&self, now: Instant) -> bool {
        if !self.enabled || self.player.is_none() {
            return false;
        }
        match self.last {
            Some(last) => now.duration_since(last) >= Duration::from_millis(MIN_GAP_MS),
            None => true,
        }
    }

    /// One beep for `presses` presses; returns whether a process was spawned.
    /// Throttled by [`MIN_GAP_MS`], and silent when the probe found nothing.
    pub fn play(&mut self, presses: usize) -> bool {
        if presses == 0 {
            return false;
        }
        let now = Instant::now();
        if !self.due(now) {
            return false;
        }
        let Some(player) = self.player.clone() else {
            return false;
        };
        self.last = Some(now);
        let (program, args) = player.command();
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(mut child) => {
                // Reap off the UI thread: the page must not wait on a sound.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                true
            }
            Err(_) => false,
        }
    }

    /// The switch as a row of the test page's controls card.
    pub fn controls(&mut self, ui: &mut egui::Ui, theme: &crate::theme::Theme, connected: bool) {
        let p = theme.palette;
        let mut enabled = self.enabled;
        let response = ui.add_enabled(
            self.available(),
            egui::Checkbox::new(&mut enabled, t!("clicksound.checkbox").into_owned()),
        );
        if response.changed() {
            let _ = self.set_enabled(enabled);
        }
        if let Some(player) = self.player_label_localized() {
            response.on_hover_text(
                t!("clicksound.player_hover", player = player).into_owned(),
            );
        }
        if let Some(error) = &self.save_error {
            ui.label(
                egui::RichText::new(t!("clicksound.save_error", error = error).into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.warn),
            );
        }
        if let Some(reason) = self.unavailable_reason_localized() {
            ui.label(
                egui::RichText::new(
                    t!("clicksound.absent_line", reason = reason).into_owned(),
                )
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
            );
        } else if !connected {
            ui.label(
                egui::RichText::new(t!("clicksound.not_connected_note").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-clicksound-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn fake_bin(dir: &Path, name: &str) {
        let path = dir.join(name);
        fs::write(&path, b"#!/bin/sh\nexit 0\n").expect("binario falso");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&path).expect("meta").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&path, perms).expect("chmod");
        }
    }

    #[test]
    fn the_probe_prefers_canberra_and_falls_back_to_a_sound_file() {
        let dir = scratch("probe");
        let bell = dir.join("bell.oga");
        fs::write(&bell, b"OggS").expect("bell");
        assert!(probe(&[dir.clone()], &bell).is_none(), "sem player");
        fake_bin(&dir, "paplay");
        let player = probe(&[dir.clone()], &bell).expect("paplay");
        assert!(matches!(player, Player::SoundFile { .. }));
        assert!(player.command().1[0].ends_with("bell.oga"));
        fake_bin(&dir, "canberra-gtk-play");
        let player = probe(&[dir.clone()], &bell).expect("canberra");
        assert_eq!(player, Player::Canberra);
        assert_eq!(player.command().1, vec!["--id=bell".to_string()]);
        assert!(player.label().contains("bell"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_machine_without_a_player_says_the_sound_is_absent() {
        let sound = ClickSound::with_player(None, true);
        assert!(!sound.available());
        assert!(!sound.due(Instant::now()));
        let reason = sound.unavailable_reason().expect("motivo");
        assert!(reason.contains("nenhum reprodutor"));
        assert!(reason.contains("sem som"));
        assert!(sound.player_label().is_none());
    }

    #[test]
    fn the_switch_persists_and_reloads() {
        let dir = scratch("prefs");
        let path = dir.join("epomaker-gui").join("prefs.json");
        let mut sound = ClickSound::with_player(None, false);
        sound.path = path.clone();
        sound.set_enabled(true).expect("grava");
        let text = fs::read_to_string(&path).expect("arquivo");
        assert!(text.contains("\"click_sound\": true"));
        let reloaded = ClickSound::load_from(&path);
        assert!(reloaded.enabled);
        assert_eq!(reloaded.path, path);
        assert!(reloaded.save_error.is_none());
        // An unwritable location keeps the in-memory choice and reports it.
        let mut broken = ClickSound::with_player(None, false);
        broken.path = PathBuf::from("/proc/sem-escrita/epomaker-gui/prefs.json");
        assert!(broken.set_enabled(true).is_err());
        assert!(broken.enabled);
        assert!(broken.save_error.is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_throttle_keeps_a_held_key_from_beeping_on_every_event() {
        let dir = scratch("throttle");
        fake_bin(&dir, "canberra-gtk-play");
        let mut sound = ClickSound::with_player(
            Some(Player::Canberra),
            true,
        );
        let start = Instant::now();
        assert!(sound.due(start));
        sound.last = Some(start);
        assert!(!sound.due(start + Duration::from_millis(10)));
        assert!(sound.due(start + Duration::from_millis(MIN_GAP_MS)));
        assert!(!sound.play(0));
        sound.enabled = false;
        assert!(!sound.play(1));
        let _ = fs::remove_dir_all(dir);
    }
}
