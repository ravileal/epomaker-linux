//! The Fn screen: the one read the vendor exposes, plus the colour
//! picker it drives.

#[allow(unused_imports)]
use rust_i18n::t;

use crate::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};

/// Bytes in one Fn image (8 pages × 64).
pub const FN_IMAGE_BYTES: usize = royuan_codec::keymap::LAYER_BYTES;

/// A named Fn configuration saved on this machine.
///
/// The image is stored as hex so the JSON stays readable and a length error is
/// caught on load, not on apply. A fixture image is never saved: it is not a
/// board read, and the dialog says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FnScheme {
    pub name: String,
    pub profile: u8,
    pub os: Os,
    pub image: Vec<u8>,
}

impl FnScheme {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "profile": self.profile,
            "os": match self.os {
                Os::Win => "win",
                Os::Mac => "mac",
                _ => "win",
            },
            "image": hex(&self.image),
        })
    }

    fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        let name = value
            .get("name")
            .and_then(|slot| slot.as_str())
            .ok_or_else(|| t!("fn.error.missing_name").into_owned())?;
        if let Some(error) = crate::localschemas::name_error(name) {
            return Err(t!("fn.error.name_refused", error = error).into_owned());
        }
        let profile = value
            .get("profile")
            .and_then(|slot| slot.as_u64())
            .and_then(|number| u8::try_from(number).ok())
            .ok_or_else(|| t!("fn.error.missing_profile").into_owned())?;
        let os = match value.get("os").and_then(|slot| slot.as_str()) {
            Some("win") => Os::Win,
            Some("mac") => Os::Mac,
            _ => return Err(t!("fn.error.os_out_of_table").into_owned()),
        };
        let text = value
            .get("image")
            .and_then(|slot| slot.as_str())
            .ok_or_else(|| t!("fn.error.missing_image").into_owned())?;
        let image = unhex(text)?;
        if image.len() != FN_IMAGE_BYTES {
            return Err(t!(
                "fn.error.image_size",
                count = image.len(),
                layer_bytes = FN_IMAGE_BYTES
            )
            .into_owned());
        }
        Ok(Self {
            name: name.to_string(),
            profile,
            os,
            image,
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 {
        return Err(t!("fn.error.hex_odd_digits").into_owned());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let chars: Vec<char> = text.chars().collect();
    for pair in chars.chunks(2) {
        let text: String = pair.iter().collect();
        out.push(
            u8::from_str_radix(&text, 16)
                .map_err(|_| t!("fn.error.hex_invalid", text = text).into_owned())?,
        );
    }
    Ok(out)
}

/// The on-disk Fn scheme library.
#[derive(Clone, Debug)]
pub struct FnSchemeStore {
    path: PathBuf,
    schemes: Vec<FnScheme>,
    dirty: bool,
}

impl Default for FnSchemeStore {
    fn default() -> Self {
        Self::empty(Self::default_path())
    }
}

impl FnSchemeStore {
    pub fn empty(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            schemes: Vec::new(),
            dirty: false,
        }
    }

    pub fn load(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if !path.is_file() {
            return Ok(Self::empty(path));
        }
        let text = fs::read_to_string(&path).map_err(|error| {
            t!(
                "fn.store.open_failed",
                path = path.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
            t!(
                "fn.store.not_json",
                path = path.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
        let entries = value
            .as_array()
            .ok_or_else(|| t!("fn.store.root_not_list").into_owned())?;
        let mut schemes = Vec::with_capacity(entries.len());
        for entry in entries {
            schemes.push(FnScheme::from_json(entry)?);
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

    pub fn schemes(&self) -> &[FnScheme] {
        &self.schemes
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Save a named configuration from a real read. A fixture is refused: it
    /// is a sample, not this board's layer.
    pub(crate) fn save_read(
        &mut self,
        name: &str,
        view: &FnLayerView,
    ) -> Result<usize, String> {
        if view.fixture {
            return Err(t!("fn.save.fixture_refused").into_owned());
        }
        if let Some(error) = crate::localschemas::name_error(name) {
            return Err(error);
        }
        if view.image.len() != FN_IMAGE_BYTES {
            return Err(t!(
                "fn.error.image_size",
                count = view.image.len(),
                layer_bytes = FN_IMAGE_BYTES
            )
            .into_owned());
        }
        if let Some(existing) = self.schemes.iter_mut().find(|scheme| scheme.name == name) {
            existing.profile = view.profile;
            existing.os = view.os;
            existing.image = view.image.clone();
            self.dirty = true;
            return Ok(self
                .schemes
                .iter()
                .position(|scheme| scheme.name == name)
                .unwrap_or(0));
        }
        self.schemes.push(FnScheme {
            name: name.to_string(),
            profile: view.profile,
            os: view.os,
            image: view.image.clone(),
        });
        self.dirty = true;
        Ok(self.schemes.len() - 1)
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.schemes.len() {
            return false;
        }
        self.schemes.remove(index);
        self.dirty = true;
        true
    }

    pub fn save(&mut self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                t!(
                    "fn.store.create_failed",
                    path = parent.display().to_string(),
                    error = error.to_string()
                )
                .into_owned()
            })?;
        }
        let list: Vec<serde_json::Value> = self.schemes.iter().map(FnScheme::to_json).collect();
        let text = serde_json::to_string_pretty(&list).map_err(|error| {
            t!(
                "fn.store.serialize_failed",
                error = error.to_string()
            )
            .into_owned()
        })?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, text).map_err(|error| {
            t!(
                "fn.store.write_failed",
                path = tmp.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
        fs::rename(&tmp, &self.path).map_err(|error| {
            t!(
                "fn.store.rename_failed",
                tmp = tmp.display().to_string(),
                path = self.path.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
        self.dirty = false;
        Ok(())
    }

    pub fn default_path() -> PathBuf {
        crate::session::backup_dir().join("fn-schemes.json")
    }
}

/// A Fn layer read in this session.
#[derive(Clone, Debug)]
pub(crate) struct FnLayerView {
    pub(crate) image: Vec<u8>,
    pub(crate) echoed_pages: u8,
    pub(crate) pages: u8,
    pub(crate) profile: u8,
    pub(crate) os: Os,
    /// `true` for the local sample image, never for a board read.
    pub(crate) fixture: bool,
}

pub(crate) struct FnPage {
    pub(crate) fn_layer: Option<FnLayerView>,
    pub(crate) fn_reason: Option<String>,
    pub(crate) fn_attempted: bool,
    /// Named Fn configurations saved on this machine.
    pub(crate) schemes: FnSchemeStore,
    pub(crate) schemes_loaded: bool,
    /// Name typed for the next saved configuration.
    pub(crate) scheme_name: String,
    /// Typed refusal from the store (fixture, duplicate, length).
    pub(crate) scheme_error: Option<String>,
    /// The last saved/loaded scheme line, for the card.
    pub(crate) scheme_notice: Option<String>,
    /// Dedicated Wakeup window is open (state lives on the shell, mirrored
    /// here so the Fn page can offer the button).
    pub(crate) wakeup_requested: bool,
}

impl Default for FnPage {
    fn default() -> Self {
        Self {
            fn_layer: None,
            fn_reason: None,
            fn_attempted: false,
            schemes: FnSchemeStore::default(),
            schemes_loaded: false,
            scheme_name: String::new(),
            scheme_error: None,
            scheme_notice: None,
            wakeup_requested: false,
        }
    }
}

impl GuiApp {
    pub(crate) fn read_fn(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("fn.read.no_board_note").into_owned());
            return;
        };
        if self.is_demo() {
            self.pages.fn_page.fn_attempted = true;
            self.pages.fn_page.fn_reason = Some(if self.debug {
                t!("fn.read.demo_reason_debug").into_owned()
            } else {
                t!("fn.read.demo_reason_clean").into_owned()
            });
            self.note(
                false,
                if self.debug {
                    t!("fn.read.demo_note_debug").into_owned()
                } else {
                    t!("fn.read.demo_note_clean").into_owned()
                },
            );
            return;
        }
        if !board.supports_slot_write() {
            self.pages.fn_page.fn_attempted = true;
            self.pages.fn_page.fn_reason =
                Some(t!("fn.read.unsupported_reason").into_owned());
            self.note(false, t!("fn.read.unsupported_note").into_owned());
            return;
        }
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.pages.fn_page.fn_attempted = true;
            self.pages.fn_page.fn_reason =
                Some(t!("fn.read.no_family_reason").into_owned());
            return;
        };
        let profile = self.profile;
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        self.pages.fn_page.fn_attempted = true;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Fn(session::read_fn(
                vid,
                pid,
                family,
                profile,
                Os::Win,
            )));
        });
        if let Err(error) = self.start(t!("fn.read.status").into_owned(), rx) {
            self.note(false, error);
        }
    }
    pub(crate) fn fn_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        // Estado vazio: cartão com título, explicação e CTA; nada de badge e
        // parágrafo soltos no topo de uma página vazia.
        if !self.advanced {
            if crate::macro_page::advanced_gate_card(
                ui,
                &theme,
                &t!("fn.gate.title").into_owned(),
                &if debug {
                    t!("fn.gate.explanation_debug").into_owned()
                } else {
                    t!("fn.gate.explanation_clean").into_owned()
                },
            ) {
                self.enable_advanced();
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t!("fn.read_only").into_owned())
                    .size(theme.type_scale.small)
                    .color(theme.palette.text_muted),
            );
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(if debug {
                t!("fn.intro_debug").into_owned()
            } else {
                t!("fn.intro_clean").into_owned()
            })
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);

        let can_read = self.advanced
            && self.job.is_none()
            && !self.is_demo()
            && self
                .board()
                .map(|board| board.supports_slot_write())
                .unwrap_or(false);
        let mut want_read = false;
        let fixture = self
            .pages.fn_page.fn_layer
            .as_ref()
            .map(|view| view.fixture)
            .unwrap_or(false);
        ui.horizontal(|ui| {
            if widgets::primary_button_enabled(
                ui,
                &theme,
                can_read,
                &if debug {
                    t!("fn.read_button_debug").into_owned()
                } else {
                    t!("fn.read_button_clean").into_owned()
                },
                &if self.is_demo() {
                    if debug {
                        t!("fn.read_disabled.demo_debug").into_owned()
                    } else {
                        t!("fn.read_disabled.demo_clean").into_owned()
                    }
                } else if debug {
                    t!("fn.read_disabled.needs_debug").into_owned()
                } else {
                    t!("fn.read_disabled.needs_clean").into_owned()
                },
            )
            .clicked()
            {
                want_read = true;
            }
            if let Some(view) = &self.pages.fn_page.fn_layer {
                if view.fixture {
                    if debug {
                        widgets::pill(
                            ui,
                            &theme,
                            &t!("fn.fixture_pill").into_owned(),
                            PillTone::Warn,
                        );
                        ui.label(
                            RichText::new(t!("fn.fixture_note").into_owned())
                            .size(theme.type_scale.small)
                            .color(theme.palette.text_muted),
                        );
                    }
                } else {
                    if debug {
                        ui.label(
                            RichText::new(
                                t!(
                                    "fn.measured_line",
                                    responded = view
                                        .pages
                                        .saturating_sub(view.echoed_pages),
                                    pages = view.pages,
                                    echoed = view.echoed_pages,
                                    profile = view.profile + 1,
                                    os = format!("{:?}", view.os)
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(if view.echoed_pages == 0 { p.ok } else { p.warn }),
                        );
                    }
                }
            }
        });
        if fixture {
            ui.add_space(theme.spacing.sm);
        }
        if want_read {
            self.read_fn();
        }

        if !self.pages.fn_page.schemes_loaded {
            self.pages.fn_page.schemes_loaded = true;
            match FnSchemeStore::load(FnSchemeStore::default_path()) {
                Ok(store) => self.pages.fn_page.schemes = store,
                Err(error) => self.pages.fn_page.scheme_error = Some(error),
            }
        }
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(t!("fn.schemes_heading").into_owned())
                .size(theme.type_scale.button)
                .color(p.text)
                .strong(),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t!("macro.header.name").into_owned())
                    .small()
                    .color(p.text_muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.pages.fn_page.scheme_name)
                    .desired_width(180.0)
                    .hint_text(t!("keyboard.scheme.name_hint").into_owned()),
            );
            if ui.button(t!("fn.scheme.save_button").into_owned()).clicked() {
                match self.pages.fn_page.fn_layer.clone() {
                    Some(view) => {
                        match self
                            .pages
                            .fn_page
                            .schemes
                            .save_read(&self.pages.fn_page.scheme_name, &view)
                        {
                            Ok(_) => match self.pages.fn_page.schemes.save() {
                                Ok(()) => {
                                    self.pages.fn_page.scheme_error = None;
                                    self.pages.fn_page.scheme_notice = Some(
                                        t!(
                                            "fn.scheme.saved_notice",
                                            name = self.pages.fn_page.scheme_name.clone(),
                                            path = self
                                                .pages
                                                .fn_page
                                                .schemes
                                                .path()
                                                .display()
                                                .to_string()
                                        )
                                        .into_owned(),
                                    );
                                }
                                Err(error) => {
                                    self.pages.fn_page.scheme_error = Some(error.to_string())
                                }
                            },
                            Err(error) => {
                                self.pages.fn_page.scheme_error = Some(error.to_string())
                            }
                        }
                    }
                    None => {
                        self.pages.fn_page.scheme_error =
                            Some(t!("fn.scheme.no_read_error").into_owned())
                    }
                }
            }
        });
        if let Some(error) = &self.pages.fn_page.scheme_error {
            ui.label(RichText::new(error).small().color(p.danger));
        }
        if let Some(note) = &self.pages.fn_page.scheme_notice {
            ui.label(RichText::new(note).small().color(p.ok));
        }
        let schemes = self.pages.fn_page.schemes.schemes().to_vec();
        for (index, scheme) in schemes.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(
                            t!(
                                "fn.scheme.line",
                                name = scheme.name.clone(),
                                profile = scheme.profile + 1,
                                os = format!("{:?}", scheme.os),
                                detail = if debug {
                                    crate::confirm::bytes_summary(&scheme.image)
                                } else {
                                    format!("{} KB", (scheme.image.len() + 1023) / 1024)
                                }
                            )
                            .into_owned(),
                        )
                        .small()
                        .color(p.text),
                    );
                if ui.small_button(t!("keyboard.scheme.delete").into_owned()).clicked() {
                    self.pages.fn_page.schemes.remove(index);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("fn.open_wakeup_button").into_owned()).clicked() {
                self.pages.fn_page.wakeup_requested = true;
            }
            ui.label(
                RichText::new(t!("fn.wakeup_note").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        });
        ui.add_space(theme.spacing.sm);

        if self.pages.fn_page.fn_layer.is_none() {
            if debug {
                if self.is_demo() {
                    ui.label(
                        RichText::new(t!("fn.empty.demo_measured_reason").into_owned())
                        .small()
                        .color(p.text_muted),
                    );
                }
                match &self.pages.fn_page.fn_reason {
                    Some(reason) => {
                        ui.label(
                            RichText::new(
                                t!("fn.empty.why_no_grid", reason = reason).into_owned(),
                            )
                                .small()
                                .color(p.text_muted),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new(if crate::debug::enabled() {
                                t!("fn.empty.none_debug").into_owned()
                            } else {
                                t!("fn.empty.none_clean").into_owned()
                            })
                            .small()
                            .color(p.text_muted),
                        );
                    }
                }
                ui.label(
                    RichText::new(t!("fn.empty.bench_note").into_owned())
                    .small()
                    .color(p.text_muted),
                );
            } else {
                ui.label(
                    RichText::new(t!("fn.empty.clean").into_owned())
                    .small()
                    .color(p.text_muted),
                );
            }
        }

        let base_slots: Vec<KeySlot> = self
            .pages.keyboard.layer
            .as_ref()
            .map(|layer| layer.slots.clone())
            .unwrap_or_else(|| vec![KeySlot::None; 128]);
        let func_slots = self
            .pages.fn_page.fn_layer
            .as_ref()
            .and_then(|view| fnpage::decode_image(&view.image).ok());
        let cells = fnpage::grid(&base_slots, func_slots.as_deref());
        let extras = fnpage::extras(&base_slots, func_slots.as_deref());
        let changed = func_slots
            .as_deref()
            .map(|func| fnpage::changed_keys(&base_slots, func))
            .unwrap_or(0);
        let read = func_slots.is_some();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if debug {
                ui.label(
                    RichText::new(
                        t!(
                            "fn.grid.stats_line",
                            drawn = cells.len() + extras.len(),
                            changed = changed,
                            unbound = fnpage::unbound_slots()
                        )
                        .into_owned(),
                    )
                    .small()
                    .color(p.text_muted),
                );
            }
            if !read && debug {
                ui.label(
                    RichText::new(t!("fn.grid.not_read_purpose_note").into_owned())
                        .small()
                        .color(p.warn),
                );
            }
        });
        ui.add_space(4.0);
        if read {
            // The same caps as the keymap grid, with the Fn value as the
            // second legend; keys the Fn layer overrides get the fn tint.
            self.keyboard(ui, func_slots.as_deref(), 980.0);
            ui.add_space(theme.spacing.sm);
        }
        egui::CollapsingHeader::new(t!("fn.grid.header").into_owned())
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("fn-grade")
                    .num_columns(4)
                    .striped(true)
                    .spacing([18.0, 3.0])
                    .show(ui, |ui| {
                        for header in [
                            t!("magnetic.table.key").into_owned(),
                            t!("magnetic.confirm.row_base").into_owned(),
                            "Fn".to_string(),
                            t!("fn.grid.position_header").into_owned(),
                        ] {
                            ui.label(RichText::new(header).small().color(p.text_muted));
                        }
                        ui.end_row();
                        for cell in cells.iter().chain(extras.iter()) {
                            ui.label(RichText::new(cell.key.as_str()).small());
                            ui.label(RichText::new(&cell.base).small().color(p.text_muted));
                            let color = match (&cell.func, cell.changed) {
                                (None, _) => p.text_muted,
                                (Some(_), true) => p.ok,
                                (Some(_), false) => p.text_muted,
                            };
                            ui.label(RichText::new(cell.func_text()).small().color(color));
                            ui.label(RichText::new(format!("{}", cell.slot)).small().monospace());
                            ui.end_row();
                        }
                    });
            });
    }
}

impl FnPage {
    /// The page's one entry point. The shell hands over the frame, the page
    /// draws from its own state, and the shell gets back an optional action.
    ///
    /// The state is swapped into the shell for the duration so the existing
    /// `impl GuiApp` body sees `self.pages.fn_page` without a second borrow;
    /// it is swapped back before returning, so the page ends up owning the
    /// state again.
    pub(crate) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut GuiApp,
    ) -> Option<Action> {
        std::mem::swap(&mut app.pages.fn_page, self);
        app.fn_tab(ui);
        std::mem::swap(&mut app.pages.fn_page, self);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(fixture: bool) -> FnLayerView {
        FnLayerView {
            image: vec![0u8; FN_IMAGE_BYTES],
            echoed_pages: 0,
            pages: 8,
            profile: 2,
            os: Os::Mac,
            fixture,
        }
    }

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "epomaker-fnscheme-{name}-{}.json",
            std::process::id()
        ))
    }

    #[test]
    fn a_named_fn_scheme_saves_and_reloads_the_512_byte_read() {
        let path = temp("roundtrip");
        let _ = fs::remove_file(&path);
        let mut store = FnSchemeStore::empty(path.clone());
        assert!(store.save_read("Jogo", &view(false)).is_ok());
        assert_eq!(store.schemes()[0].profile, 2);
        assert_eq!(store.schemes()[0].image.len(), FN_IMAGE_BYTES);
        store.save().unwrap();

        let loaded = FnSchemeStore::load(path.clone()).unwrap();
        assert_eq!(loaded.schemes()[0].name, "Jogo");
        assert_eq!(loaded.schemes()[0].os, Os::Mac);
        assert_eq!(loaded.schemes()[0].image, vec![0u8; FN_IMAGE_BYTES]);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_fixture_is_refused_as_a_named_board_configuration() {
        let mut store = FnSchemeStore::empty(temp("fixture"));
        let error = store.save_read("Amostra", &view(true)).unwrap_err();
        assert!(error.contains("fixture local"), "{error}");
        assert!(store.schemes().is_empty());
    }

    #[test]
    fn saving_the_same_name_updates_instead_of_duplicating() {
        let mut store = FnSchemeStore::empty(temp("update"));
        store.save_read("Perfil", &view(false)).unwrap();
        let mut second = view(false);
        second.profile = 5;
        store.save_read("Perfil", &second).unwrap();
        assert_eq!(store.schemes().len(), 1);
        assert_eq!(store.schemes()[0].profile, 5);
    }

    #[test]
    fn a_broken_fn_library_is_an_error_not_an_empty_list() {
        let path = temp("broken");
        fs::write(&path, "[] nope").unwrap();
        assert!(FnSchemeStore::load(path.clone()).is_err());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn the_fn_empty_state_cta_turns_the_advanced_switch_on() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        assert!(!app.advanced);
        app.enable_advanced();
        assert!(app.advanced, "o CTA da Fn não ligou o switch");
    }

    #[test]
    fn the_fn_gate_is_a_card_with_the_cta() {
        let source = include_str!("fn_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        let tab = source
            .split("pub(crate) fn fn_tab(")
            .nth(1)
            .and_then(|rest| rest.split("let can_read = self.advanced").next())
            .unwrap_or("");
        assert!(tab.contains("advanced_gate_card("), "cartão do CTA ausente");
        assert!(
            !tab.contains("Leitura e grade ficam atrás do switch") || tab.contains("advanced_gate_card(")
        );
    }
}
