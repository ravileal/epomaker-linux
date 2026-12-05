//! The Fn screen: the one read the vendor exposes, plus the colour
//! picker it drives.

#[allow(unused_imports)]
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
            .ok_or_else(|| "esquema Fn: nome ausente".to_string())?;
        if let Some(error) = crate::localschemas::name_error(name) {
            return Err(format!("esquema Fn: {error}"));
        }
        let profile = value
            .get("profile")
            .and_then(|slot| slot.as_u64())
            .and_then(|number| u8::try_from(number).ok())
            .ok_or_else(|| "esquema Fn: perfil ausente".to_string())?;
        let os = match value.get("os").and_then(|slot| slot.as_str()) {
            Some("win") => Os::Win,
            Some("mac") => Os::Mac,
            _ => return Err("esquema Fn: SO fora de win/mac".to_string()),
        };
        let text = value
            .get("image")
            .and_then(|slot| slot.as_str())
            .ok_or_else(|| "esquema Fn: imagem ausente".to_string())?;
        let image = unhex(text)?;
        if image.len() != FN_IMAGE_BYTES {
            return Err(format!(
                "esquema Fn: imagem com {} bytes; uma camada tem {FN_IMAGE_BYTES}",
                image.len()
            ));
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
        return Err("esquema Fn: hex com número ímpar de dígitos".to_string());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let chars: Vec<char> = text.chars().collect();
    for pair in chars.chunks(2) {
        let text: String = pair.iter().collect();
        out.push(
            u8::from_str_radix(&text, 16)
                .map_err(|_| format!("esquema Fn: hex inválido em \"{text}\""))?,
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
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("esquemas Fn: {} não abriu: {error}", path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| format!("esquemas Fn: {} não é JSON: {error}", path.display()))?;
        let entries = value
            .as_array()
            .ok_or_else(|| "esquemas Fn: a raiz precisa ser uma lista".to_string())?;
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
            return Err(
                "a imagem na tela é um fixture local; salvar como configuração da placa \
                 exigiria uma leitura 0x90 desta sessão"
                    .to_string(),
            );
        }
        if let Some(error) = crate::localschemas::name_error(name) {
            return Err(error);
        }
        if view.image.len() != FN_IMAGE_BYTES {
            return Err(format!(
                "esquema Fn: imagem com {} bytes; uma camada tem {FN_IMAGE_BYTES}",
                view.image.len()
            ));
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
            fs::create_dir_all(parent)
                .map_err(|error| format!("esquemas Fn: {} não criou: {error}", parent.display()))?;
        }
        let list: Vec<serde_json::Value> = self.schemes.iter().map(FnScheme::to_json).collect();
        let text = serde_json::to_string_pretty(&list)
            .map_err(|error| format!("esquemas Fn: JSON falhou: {error}"))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, text)
            .map_err(|error| format!("esquemas Fn: {} não gravou: {error}", tmp.display()))?;
        fs::rename(&tmp, &self.path).map_err(|error| {
            format!(
                "esquemas Fn: {} não substituiu {}: {error}",
                tmp.display(),
                self.path.display()
            )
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
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if self.is_demo() {
            self.pages.fn_page.fn_attempted = true;
            self.pages.fn_page.fn_reason = Some(if self.debug {
                "modo captura real: nenhum HID aberto, então 0x90 não foi enviado; a grade \
                 mostra a base com a coluna Fn marcada \"não lido\""
                    .to_string()
            } else {
                "nenhuma placa conectada, então a camada Fn não foi lida; a grade mostra \
                 a base com a coluna Fn marcada \"não lido\""
                    .to_string()
            });
            self.note(
                false,
                if self.debug {
                    "0x90 não foi enviado: modo captura real"
                } else {
                    "a camada Fn não foi lida: nenhuma placa conectada"
                },
            );
            return;
        }
        if !board.supports_slot_write() {
            self.pages.fn_page.fn_attempted = true;
            self.pages.fn_page.fn_reason = Some(
                "esta placa não expõe a coleção 0xFFFF/2; o pedido 0x90 não tem por onde sair"
                    .to_string(),
            );
            self.note(false, "leitura Fn recusada: sem coleção de configuração");
            return;
        }
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.pages.fn_page.fn_attempted = true;
            self.pages.fn_page.fn_reason = Some("família sem leitura Fn nesta GUI".to_string());
            return;
        };
        let profile = self.profile;
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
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
        if let Err(error) = self.start("lendo a camada Fn (0x90, 8 páginas)", rx) {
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
                "Camada Fn",
                if debug {
                    "GET_FN 0x90, oito páginas de 64 bytes: o pedido gen2 é \
                     [0x90, os, perfil, 0xFF, página]. A grade põe a Fn ao lado da base; um slot \
                     zerado na Fn cai para a tecla da base e aparece como —. Leitura e grade \
                     ficam atrás do switch \"avançado\" enquanto 0x90 não estiver provado nesta GUI."
                } else {
                    "A camada Fn é lida do teclado; a grade põe a Fn ao lado da base, e uma tecla \
                     vazia na Fn cai para a tecla da base e aparece como —. Leitura e grade ficam \
                     atrás do switch \"avançado\"."
                },
            ) {
                self.enable_advanced();
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("somente leitura")
                    .size(theme.type_scale.small)
                    .color(theme.palette.text_muted),
            );
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(if debug {
                "GET_FN 0x90, oito páginas de 64 bytes: o pedido gen2 é \
                 [0x90, os, perfil, 0xFF, página]. A grade põe a Fn ao lado da base; \
                 um slot zerado na Fn cai para a tecla da base e aparece como —."
            } else {
                "A camada Fn é lida do teclado; a grade põe a Fn ao lado da base, e uma tecla \
                 vazia na Fn cai para a tecla da base e aparece como —."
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
                if debug {
                    "Ler camada Fn (0x90)"
                } else {
                    "Ler camada Fn"
                },
                if self.is_demo() {
                    if debug {
                        "modo captura real: nenhum HID aberto, 0x90 não sai"
                    } else {
                        "modo demonstração: não há HID aberto para ler"
                    }
                } else {
                    if debug {
                        "precisa de avançado ligado e de uma placa gen2 com a coleção 0xFFFF/2"
                    } else {
                        "precisa de avançado ligado e de uma placa compatível"
                    }
                },
            )
            .clicked()
            {
                want_read = true;
            }
            if let Some(view) = &self.pages.fn_page.fn_layer {
                if view.fixture {
                    if debug {
                        widgets::pill(ui, &theme, "fixture local", PillTone::Warn);
                        ui.label(
                            RichText::new(
                                "8 páginas de exemplo; não é leitura desta placa, nada é escrito",
                            )
                            .size(theme.type_scale.small)
                            .color(theme.palette.text_muted),
                        );
                    }
                } else {
                    if debug {
                        ui.label(
                            RichText::new(format!(
                                "medido agora: {}/{} páginas responderam · {} em eco · perfil {} · os {:?}",
                                view.pages.saturating_sub(view.echoed_pages),
                                view.pages,
                                view.echoed_pages,
                                view.profile + 1,
                                view.os
                            ))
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
            RichText::new("Esquemas Fn nomeados")
                .size(theme.type_scale.button)
                .color(p.text)
                .strong(),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("nome").small().color(p.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut self.pages.fn_page.scheme_name)
                    .desired_width(180.0)
                    .hint_text("até 20 caracteres"),
            );
            if ui.button("Novo e salvar esquema Fn").clicked() {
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
                                    self.pages.fn_page.scheme_notice = Some(format!(
                                        "\"{}\" salvo em {}",
                                        self.pages.fn_page.scheme_name,
                                        self.pages.fn_page.schemes.path().display()
                                    ));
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
                        self.pages.fn_page.scheme_error = Some(
                            "nenhuma leitura 0x90 nesta sessão: um esquema Fn nomeado só \
                             nasce de uma camada lida"
                                .to_string(),
                        )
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
                        RichText::new(format!(
                            "{} · perfil {} · {:?} · {}",
                            scheme.name,
                            scheme.profile + 1,
                            scheme.os,
                            if debug {
                                crate::confirm::bytes_summary(&scheme.image)
                            } else {
                                format!("{} KB", (scheme.image.len() + 1023) / 1024)
                            }
                        ))
                        .small()
                        .color(p.text),
                    );
                if ui.small_button("apagar").clicked() {
                    self.pages.fn_page.schemes.remove(index);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Abrir tela de Wakeup").clicked() {
                self.pages.fn_page.wakeup_requested = true;
            }
            ui.label(
                RichText::new(
                    "os temporizadores de sono e o gesto físico de acordar ficam numa \
                     tela dedicada",
                )
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        });
        ui.add_space(theme.spacing.sm);

        if self.pages.fn_page.fn_layer.is_none() {
            if debug {
                if self.is_demo() {
                    ui.label(
                        RichText::new(
                            "motivo medido: modo captura real — nenhum HID aberto, então o pedido \
                             0x90 nunca saiu; os valores da coluna Fn não existem nesta sessão",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                }
                match &self.pages.fn_page.fn_reason {
                    Some(reason) => {
                        ui.label(
                            RichText::new(format!("por que não há grade Fn: {reason}"))
                                .small()
                                .color(p.text_muted),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new(if crate::debug::enabled() {
                                "nenhuma leitura de 0x90 nesta sessão"
                            } else {
                                "nenhuma camada Fn lida nesta sessão"
                            })
                            .small()
                            .color(p.text_muted),
                        );
                    }
                }
                ui.label(
                    RichText::new(
                        "medido em bancada, fora desta sessão: 90 00 00 ff 00 00 00 70 respondeu \
                         com 00 00 00 00 0a 02 00 00 …, e as páginas 6 e 7 vieram zeradas \
                         (royuan-codec fn_layer). Não é leitura desta janela e não preenche a grade.",
                    )
                    .small()
                    .color(p.text_muted),
                );
            } else {
                ui.label(
                    RichText::new(
                        "Nenhuma camada Fn lida nesta sessão: conecte o teclado e use \"Ler \
                         camada Fn\" para preencher a coluna.",
                    )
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
                    RichText::new(format!(
                        "{} teclas desenhadas · {} com valor Fn diferente da base · \
                         {} posição(ões) fora do bloco de layout 65%",
                        cells.len() + extras.len(),
                        changed,
                        fnpage::unbound_slots()
                    ))
                    .small()
                    .color(p.text_muted),
                );
            }
            if !read && debug {
                ui.label(
                    RichText::new("coluna Fn marcada \"não lido\" de propósito")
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
        egui::CollapsingHeader::new("grade lado a lado (tecla · base · Fn · posição)")
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("fn-grade")
                    .num_columns(4)
                    .striped(true)
                    .spacing([18.0, 3.0])
                    .show(ui, |ui| {
                        for header in ["tecla", "base", "Fn", "posição"] {
                            ui.label(RichText::new(header).small().color(p.text_muted));
                        }
                        ui.end_row();
                        for cell in cells.iter().chain(extras.iter()) {
                            ui.label(RichText::new(cell.key).small());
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
