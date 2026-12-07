//! Editor do **combo de 3 teclas** — a grade do layout com destaque do que já
//! está no combo, limite visual de três e recusa tipada do codec.
//!
//! O motor é [`royuan_codec::keymap::KeyCombo`]: um slot `0x00` com dois ou
//! três usos HID contíguos (`[0, k1, k2, k3]`). Este módulo é só a camada de
//! rascunho e de pintura:
//!
//! * [`ComboDraft`] guarda até [`COMBO_MAX_KEYS`] usos e delega toda recusa a
//!   [`royuan_codec::keymap::check_combo`] — menos de duas teclas, mais de três,
//!   teclas todas iguais ou um código fora da faixa HID nunca viram combo;
//! * [`combo_cells`] decide, por tecla do layout, se ela está **no combo**
//!   (destaque) ou se está **bloqueada** porque o combo já tem três;
//! * [`combo_picker`] desenha a grade 5×N do layout com essa decisão.
//!
//! A grade usa a geometria e o keymap de fábrica já capturados
//! ([`crate::layout::HE65_KEYS`] + [`crate::layout::real_read_slots`]): cada
//! tecla mostra o uso HID que a placa realmente carrega, não um palpite.

use royuan_codec::keymap::{
    check_combo, is_hid_usage, ComboError, KeyCombo, KeySlot, COMBO_MAX_KEYS, COMBO_MIN_KEYS,
};

#[allow(unused_imports)]
use crate::prelude::*;
use rust_i18n::t;

/// Quantas teclas um combo pode ter — o limite visual da grade.
pub const COMBO_LIMIT: usize = COMBO_MAX_KEYS;
/// Quantas teclas um combo precisa ter para ser gravável.
pub const COMBO_FLOOR: usize = COMBO_MIN_KEYS;

/// Rascunho de um combo de 2–3 usos HID.
///
/// `Copy` de propósito: a tela guarda o rascunho no estado da página e o
/// devolve sem alocação. A ordem é a ordem de clique, que é a ordem do fio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ComboDraft {
    keys: [u8; COMBO_MAX_KEYS],
    len: u8,
}

/// O que o rascunho grava no slot.
///
/// O fornecedor só monta combo com dois ou três usos HID; **uma** tecla
/// escolhida na grade vira a tecla simples que ela é, não um combo de um. Por
/// isso a escolha é um enum: quem grava decide pelo tamanho, sem passar pela
/// validação de combo que recusaria uma tecla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComboChoice {
    /// Uma tecla: o slot `Hid` comum.
    Single(u8),
    /// Duas ou três teclas: o slot `[00, k1, k2, k3]`.
    Combo(KeyCombo),
}

impl ComboChoice {
    /// O slot de quatro bytes que a gravação carrega.
    pub fn slot(&self) -> KeySlot {
        match self {
            ComboChoice::Single(usage) => KeySlot::Hid { usage: *usage },
            ComboChoice::Combo(combo) => combo.to_slot(),
        }
    }

    /// Localized preview label; see [`ComboChoice::label_pt`] for the
    /// canonical pt-BR form the tests pin.
    pub fn label(&self) -> String {
        match self {
            ComboChoice::Single(usage) => t!(
                "editor.combo_choice.single",
                usage = format!("{usage:#04x}")
            )
            .into_owned(),
            ComboChoice::Combo(combo) => {
                let bytes = combo.encode();
                t!(
                    "editor.combo_choice.combo",
                    count = combo.keys().len(),
                    b1 = bytes[1],
                    b2 = bytes[2],
                    b3 = bytes[3]
                )
                .into_owned()
            }
        }
    }

    /// O rótulo da prévia: uma tecla não é chamada de combo.
    pub fn label_pt(&self) -> String {
        match self {
            ComboChoice::Single(usage) => {
                format!("tecla simples: uso {usage:#04x} (o fornecedor não monta combo de 1)")
            }
            ComboChoice::Combo(combo) => {
                let bytes = combo.encode();
                format!(
                    "combo de {} teclas: [00, {}, {}, {}]",
                    combo.keys().len(),
                    bytes[1],
                    bytes[2],
                    bytes[3]
                )
            }
        }
    }
}

impl ComboDraft {
    /// Um combo vazio (nenhuma tecla escolhida).
    pub fn new() -> Self {
        Self::default()
    }

    /// O que este rascunho grava: uma tecla vira tecla simples; duas ou três,
    /// combo validado pelo codec. Zero teclas continua sendo `TooFew`.
    pub fn choice(&self) -> Result<ComboChoice, ComboError> {
        match self.len() {
            0 => Err(ComboError::TooFew { got: 0 }),
            1 => Ok(ComboChoice::Single(self.keys[0])),
            _ => self.build().map(ComboChoice::Combo),
        }
    }

    /// O slot que a gravação carrega, aceitando a tecla única como tecla
    /// simples. É o caminho que a UI usa; [`Self::to_slot`] continua sendo o
    /// do combo estrito.
    pub fn slot_choice(&self) -> Result<KeySlot, ComboError> {
        self.choice().map(|choice| choice.slot())
    }

    /// Os usos escolhidos, na ordem do clique.
    pub fn keys(&self) -> &[u8] {
        &self.keys[..usize::from(self.len)]
    }

    /// Quantas teclas já estão no combo.
    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    /// `true` com zero teclas (o rascunho nasce vazio).
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// `true` quando o combo já tem três teclas: a grade bloqueia o resto.
    pub fn is_full(&self) -> bool {
        self.len() >= COMBO_LIMIT
    }

    /// `true` quando `usage` já está no combo (a tecla aparece em destaque).
    pub fn contains(&self, usage: u8) -> bool {
        self.keys().contains(&usage)
    }

    /// Acrescenta uma tecla.
    ///
    /// Recusa, com o erro **do codec**:
    ///
    /// * uma tecla repetida — o combo não faz sentido com o mesmo uso duas
    ///   vezes e o firmware não deduplica ([`ComboError::AllKeysIdentical`],
    ///   o rótulo que o codec usa para "tecla repetida");
    /// * a quarta tecla — o slot só tem três bytes
    ///   ([`ComboError::TooMany`]);
    /// * um código fora de `0x04..=0xE7` ([`ComboError::NotHidUsage`]).
    pub fn push(&mut self, usage: u8) -> Result<(), ComboError> {
        if !is_hid_usage(usage) {
            return Err(ComboError::NotHidUsage { key: usage });
        }
        if self.contains(usage) {
            return Err(ComboError::AllKeysIdentical { key: usage });
        }
        if self.is_full() {
            return Err(ComboError::TooMany {
                got: self.len() + 1,
            });
        }
        self.keys[self.len()] = usage;
        self.len += 1;
        Ok(())
    }

    /// Remove a última tecla; devolve o uso removido, se havia algum.
    pub fn pop(&mut self) -> Option<u8> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        let usage = self.keys[usize::from(self.len)];
        self.keys[usize::from(self.len)] = 0;
        Some(usage)
    }

    /// Remove um uso específico, preservando a ordem dos demais.
    pub fn remove(&mut self, usage: u8) -> bool {
        let Some(_index) = self.keys().iter().position(|key| *key == usage) else {
            return false;
        };
        let mut kept = [0u8; COMBO_MAX_KEYS];
        let mut out = 0usize;
        for key in self.keys() {
            if *key != usage {
                kept[out] = *key;
                out += 1;
            }
        }
        self.keys = kept;
        self.len = out as u8;
        true
    }

    /// Esvazia o rascunho.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// O combo validado pelo codec.
    ///
    /// Com menos de duas teclas devolve [`ComboError::TooFew`] — uma tecla é
    /// um [`KeySlot::Hid`] comum, nunca um combo.
    pub fn build(&self) -> Result<KeyCombo, ComboError> {
        check_combo(self.keys())?;
        KeyCombo::new(self.keys())
    }

    /// O slot de quatro bytes que a gravação carrega.
    pub fn to_slot(&self) -> Result<KeySlot, ComboError> {
        self.build().map(|combo| combo.to_slot())
    }

    /// Reconstrói o rascunho a partir de um combo do codec.
    pub fn from_combo(combo: KeyCombo) -> Self {
        let mut draft = Self::new();
        for usage in combo.keys() {
            let _ = draft.push(*usage);
        }
        draft
    }
}

/// Estado de uma tecla da grade para o combo atual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComboCellState {
    /// Já está no combo: pinta em destaque.
    Selected,
    /// Pode entrar: o combo ainda tem espaço.
    Available,
    /// O combo já tem três teclas: a tecla aparece, mas bloqueada.
    Full,
    /// A tecla não carrega um uso HID (mídia, mouse, Fn, morta); não entra.
    NotHid,
}

/// Uma tecla da grade do layout, com o uso que a placa carrega.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComboCell {
    /// Slot do keymap (0..128), como a leitura o endereça.
    pub slot: u8,
    /// Nome da tecla na geometria de fábrica.
    pub name: &'static str,
    /// Uso HID que o keymap de fábrica guarda, quando há um.
    pub usage: Option<u8>,
    /// Linha visual (0 = fileira de números).
    pub row: u8,
}

impl ComboCell {
    /// O estado desta tecla no combo `draft`.
    pub fn state(&self, draft: &ComboDraft) -> ComboCellState {
        let Some(usage) = self.usage else {
            return ComboCellState::NotHid;
        };
        if draft.contains(usage) {
            ComboCellState::Selected
        } else if draft.is_full() {
            ComboCellState::Full
        } else {
            ComboCellState::Available
        }
    }

    /// Rótulo do botão: o nome da tecla e, quando há, o uso em hexa.
    pub fn label(&self) -> String {
        match self.usage {
            Some(usage) => format!("{}\n{usage:#04x}", self.name),
            None => self.name.to_string(),
        }
    }
}

/// A grade do layout com o uso HID de cada tecla.
///
/// Usa a geometria medida ([`crate::layout::HE65_KEYS`]) e o keymap de fábrica
/// ([`crate::layout::real_read_slots`]): uma tecla cujo slot guarda `Hid` entra
/// com esse uso; mídia, mouse, macro e Fn entram como [`ComboCellState::NotHid`]
/// (aparecem, mas não são oferecidas).
pub fn layout_cells() -> Vec<ComboCell> {
    let slots = crate::layout::real_read_slots();
    crate::layout::HE65_KEYS
        .iter()
        .map(|geo| ComboCell {
            slot: geo.slot,
            name: geo.name,
            usage: match slots.get(usize::from(geo.slot)) {
                Some(KeySlot::Hid { usage }) => Some(*usage),
                _ => None,
            },
            row: geo.row,
        })
        .collect()
}

/// Decide a grade inteira para um rascunho (destaque + limite).
pub fn combo_cells(draft: &ComboDraft) -> Vec<(ComboCell, ComboCellState)> {
    layout_cells()
        .into_iter()
        .map(|cell| {
            let state = cell.state(draft);
            (cell, state)
        })
        .collect()
}

/// Desenha o picker do combo numa grade por fila do layout.
///
/// Devolve o uso clicado quando a tecla está disponível. Teclas já escolhidas
/// aparecem em destaque e clicá-las as remove; teclas bloqueadas (combo cheio)
/// ficam desabilitadas com o motivo no hover, e as não-HID explicam por que não
/// entram.
pub fn combo_picker(
    ui: &mut egui::Ui,
    theme: &Theme,
    draft: &mut ComboDraft,
) -> Option<u8> {
    let p = theme.palette;
    let mut clicked = None;
    let cells = combo_cells(draft);
    let max_row = cells.iter().map(|(cell, _)| cell.row).max().unwrap_or(0);
    for row in 0..=max_row {
        ui.horizontal_wrapped(|ui| {
            for (cell, state) in cells.iter().filter(|(cell, _)| cell.row == row) {
                let selected = *state == ComboCellState::Selected;
                let enabled = matches!(
                    state,
                    ComboCellState::Selected | ComboCellState::Available
                );
                let text = RichText::new(cell.label())
                    .size(theme.type_scale.micro)
                    .color(if selected { p.text } else { p.text_muted });
                let button = egui::Button::new(text)
                    .min_size(Vec2::new(46.0, 34.0))
                    .fill(if selected { p.accent_soft } else { p.surface_raised });
                let response = ui.add_enabled(enabled, button);
                let response = match state {
                    ComboCellState::Full => response.on_disabled_hover_text(
                        t!("editor.combo.picker_full").into_owned(),
                    ),
                    ComboCellState::NotHid => response.on_disabled_hover_text(
                        t!("editor.combo.picker_not_hid").into_owned(),
                    ),
                    _ => response.on_hover_text(if selected {
                        t!("editor.combo.picker_remove").into_owned()
                    } else {
                        t!("editor.combo.picker_add").into_owned()
                    }),
                };
                if response.clicked() {
                    if let Some(usage) = cell.usage {
                        clicked = Some(usage);
                    }
                }
            }
        });
    }
    if let Some(usage) = clicked {
        if draft.contains(usage) {
            draft.remove(usage);
        } else {
            let _ = draft.push(usage);
        }
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(keys: &[u8]) -> Result<KeyCombo, ComboError> {
        KeyCombo::new(keys)
    }

    #[test]
    fn um_combo_vazio_e_um_combo_de_uma_tecla_sao_recusados_com_too_few() {
        let draft = ComboDraft::new();
        assert_eq!(draft.len(), 0);
        assert_eq!(draft.build(), Err(ComboError::TooFew { got: 0 }));
        let mut one = ComboDraft::new();
        one.push(0x04).unwrap();
        assert_eq!(one.build(), Err(ComboError::TooFew { got: 1 }));
        assert_eq!(draft, ComboDraft::default());
    }

    #[test]
    fn duas_e_tres_teclas_entram_na_ordem_e_viram_o_slot_do_fio() {
        let mut draft = ComboDraft::new();
        draft.push(0x06).unwrap();
        draft.push(0x04).unwrap();
        assert_eq!(draft.keys(), &[0x06, 0x04]);
        assert_eq!(draft.to_slot().unwrap(), KeySlot::Raw([0x00, 0x06, 0x04, 0x00]));
        draft.push(0x05).unwrap();
        assert_eq!(draft.keys(), &[0x06, 0x04, 0x05]);
        assert_eq!(draft.to_slot().unwrap(), KeySlot::Raw([0x00, 0x06, 0x04, 0x05]));
        assert!(draft.is_full());
        assert_eq!(combo(&[0x06, 0x04, 0x05]), draft.build());
    }

    #[test]
    fn a_quarta_tecla_e_recusada_com_too_many_e_o_rascunho_nao_muda() {
        let mut draft = ComboDraft::new();
        for usage in [0x04, 0x05, 0x06] {
            draft.push(usage).unwrap();
        }
        assert_eq!(
            draft.push(0x07),
            Err(ComboError::TooMany { got: 4 })
        );
        assert_eq!(draft.keys(), &[0x04, 0x05, 0x06]);
        assert_eq!(draft.len(), COMBO_LIMIT);
    }

    #[test]
    fn tecla_repetida_e_recusada_com_o_erro_tipado() {
        let mut draft = ComboDraft::new();
        draft.push(0x04).unwrap();
        assert_eq!(
            draft.push(0x04),
            Err(ComboError::AllKeysIdentical { key: 0x04 })
        );
        // A recusa do codec para "tudo igual" continua valendo no build.
        let mut same = ComboDraft::new();
        for usage in [0x04, 0x04, 0x04] {
            let _ = same.push(usage);
        }
        assert_eq!(same.len(), 1);
        assert_eq!(same.build(), Err(ComboError::TooFew { got: 1 }));
    }

    #[test]
    fn tecla_fora_da_faixa_hid_e_recusada_sem_entrar_no_rascunho() {
        for usage in [0x00, 0x03, 0xE8, 0xFF] {
            let mut draft = ComboDraft::new();
            assert_eq!(
                draft.push(usage),
                Err(ComboError::NotHidUsage { key: usage }),
                "{usage:#04x}"
            );
            assert!(draft.is_empty());
        }
        for usage in [0x04, 0xE7] {
            let mut draft = ComboDraft::new();
            assert!(draft.push(usage).is_ok(), "limite {usage:#04x}");
        }
    }

    #[test]
    fn one_key_in_the_grid_is_a_plain_key_not_a_one_key_combo() {
        let mut draft = ComboDraft::new();
        draft.push(0x04).unwrap();
        // O combo estrito continua recusando uma tecla...
        assert_eq!(draft.build(), Err(ComboError::TooFew { got: 1 }));
        // ...mas a escolha que a UI grava trata a tecla única como tecla simples.
        assert_eq!(draft.choice(), Ok(ComboChoice::Single(0x04)));
        assert_eq!(draft.slot_choice().unwrap(), KeySlot::Hid { usage: 0x04 });
        // Que é exatamente o `[00 00 uso 00]` que o fornecedor grava.
        assert_eq!(draft.slot_choice().unwrap().encode(), [0x00, 0x00, 0x04, 0x00]);
        assert!(draft.choice().unwrap().label_pt().contains("tecla simples"));

        draft.push(0x05).unwrap();
        assert!(matches!(draft.choice(), Ok(ComboChoice::Combo(_))));
        assert_eq!(
            draft.slot_choice().unwrap().encode(),
            [0x00, 0x04, 0x05, 0x00]
        );
        assert!(draft.choice().unwrap().label_pt().contains("combo de 2"));

        let empty = ComboDraft::new();
        assert_eq!(empty.choice(), Err(ComboError::TooFew { got: 0 }));
    }

    #[test]
    fn a_grade_do_layout_mostra_uso_hid_e_bloqueia_o_resto() {
        let cells = layout_cells();
        assert_eq!(cells.len(), crate::layout::HE65_KEYS.len());
        assert!(cells.iter().any(|cell| cell.usage == Some(0x04)));
        // O uso de cada tecla é o que o keymap de fábrica guarda no slot.
        let slots = crate::layout::real_read_slots();
        for cell in &cells {
            match slots.get(usize::from(cell.slot)) {
                Some(KeySlot::Hid { usage }) => assert_eq!(cell.usage, Some(*usage)),
                _ => assert_eq!(cell.usage, None),
            }
        }
    }

    #[test]
    fn destaque_e_limite_de_tres_saem_do_estado_da_grade() {
        let cells = layout_cells();
        let a = cells.iter().find(|cell| cell.usage == Some(0x04)).unwrap();
        let b = cells.iter().find(|cell| cell.usage == Some(0x05)).unwrap();
        let c = cells.iter().find(|cell| cell.usage == Some(0x06)).unwrap();
        let d = cells.iter().find(|cell| cell.usage == Some(0x07)).unwrap();

        let mut draft = ComboDraft::new();
        assert_eq!(a.state(&draft), ComboCellState::Available);
        draft.push(a.usage.unwrap()).unwrap();
        assert_eq!(a.state(&draft), ComboCellState::Selected);
        draft.push(b.usage.unwrap()).unwrap();
        draft.push(c.usage.unwrap()).unwrap();
        assert!(draft.is_full());
        assert_eq!(a.state(&draft), ComboCellState::Selected);
        assert_eq!(d.state(&draft), ComboCellState::Full);
        // Tecla sem uso HID nunca fica disponível.
        let non_hid = cells.iter().find(|cell| cell.usage.is_none()).unwrap();
        assert_eq!(non_hid.state(&draft), ComboCellState::NotHid);
    }

    #[test]
    fn remover_e_desenfileirar_preservam_a_ordem() {
        let mut draft = ComboDraft::new();
        for usage in [0x04, 0x05, 0x06] {
            draft.push(usage).unwrap();
        }
        assert_eq!(draft.pop(), Some(0x06));
        assert_eq!(draft.keys(), &[0x04, 0x05]);
        draft.push(0x06).unwrap();
        assert!(draft.remove(0x05));
        assert_eq!(draft.keys(), &[0x04, 0x06]);
        assert!(!draft.remove(0x05));
        draft.clear();
        assert!(draft.is_empty());
    }

    #[test]
    fn o_rascunho_volta_de_um_combo_e_o_slot_redondo() {
        let combo = KeyCombo::new(&[0x06, 0x04, 0x05]).unwrap();
        let draft = ComboDraft::from_combo(combo);
        assert_eq!(draft.build().unwrap(), combo);
        let two = KeyCombo::new(&[0x04, 0x05]).unwrap();
        let mut back = ComboDraft::from_combo(two);
        assert_eq!(back.keys(), &[0x04, 0x05]);
        back.push(0x06).unwrap();
        assert_eq!(
            back.to_slot().unwrap().encode(),
            [0x00, 0x04, 0x05, 0x06]
        );
    }
}
