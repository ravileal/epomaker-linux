//! The Fn screen: the one read the vendor exposes, plus the colour
//! picker it drives.

#[allow(unused_imports)]
use crate::prelude::*;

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
}

impl Default for FnPage {
    fn default() -> Self {
        Self {
            fn_layer: None,
            fn_reason: None,
            fn_attempted: false,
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
            self.pages.fn_page.fn_reason = Some(
                "modo captura real: nenhum HID aberto, então 0x90 não foi enviado; a grade \
                 mostra a base com a coluna Fn marcada \"não lido\""
                    .to_string(),
            );
            self.note(false, "0x90 não foi enviado: modo captura real");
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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("somente leitura")
                    .size(theme.type_scale.small)
                    .color(theme.palette.text_muted),
            );
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(
                "GET_FN 0x90, oito páginas de 64 bytes: o pedido gen2 é \
                 [0x90, os, perfil, 0xFF, página]. A grade põe a Fn ao lado da base; \
                 um slot zerado na Fn cai para a tecla da base e aparece como —.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);
        if !self.advanced {
            ui.label(
                RichText::new(
                    "Leitura e grade ficam atrás do switch \"avançado\" enquanto 0x90 não estiver \
                     provado nesta GUI.",
                )
                .small()
                .color(p.warn),
            );
            ui.add_space(4.0);
            return;
        }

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
                "Ler camada Fn (0x90)",
                if self.is_demo() {
                    "modo captura real: nenhum HID aberto, 0x90 não sai"
                } else {
                    "precisa de avançado ligado e de uma placa gen2 com a coleção 0xFFFF/2"
                },
            )
            .clicked()
            {
                want_read = true;
            }
            if let Some(view) = &self.pages.fn_page.fn_layer {
                if view.fixture {
                    widgets::pill(ui, &theme, "fixture local", PillTone::Warn);
                    ui.label(
                        RichText::new(
                            "8 páginas de exemplo; não é leitura desta placa, nada é escrito",
                        )
                        .size(theme.type_scale.small)
                        .color(theme.palette.warn),
                    );
                } else {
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
        });
        if fixture {
            ui.add_space(theme.spacing.sm);
        }
        if want_read {
            self.read_fn();
        }

        if self.pages.fn_page.fn_layer.is_none() {
            if self.is_demo() {
                ui.label(
                    RichText::new(
                        "motivo medido: modo captura real — nenhum HID aberto, então o pedido \
                         0x90 nunca saiu; os valores da coluna Fn não existem nesta sessão",
                    )
                    .small()
                    .color(p.warn),
                );
            }
            match &self.pages.fn_page.fn_reason {
                Some(reason) => {
                    ui.label(
                        RichText::new(format!("por que não há grade Fn: {reason}"))
                            .small()
                            .color(p.warn),
                    );
                }
                None => {
                    ui.label(
                        RichText::new("nenhuma leitura de 0x90 nesta sessão")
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
            if !read {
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
