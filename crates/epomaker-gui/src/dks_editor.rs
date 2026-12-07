//! Editor do **DKS de quatro funções** — as quatro ações e os quatro limiares
//! (make/break) da tabela magnética de 16 bytes.
//!
//! O motor é [`royuan_codec::dks::DksProfile`]: 16 bytes por entrada, quatro
//! limiares em passos de `0,1 mm` (`make1 / make2 / break1 / break2`), quatro
//! ações de um byte e as máscaras de estado. A validação é a do codec:
//!
//! * `make1 <= make2` e `break2 <= break1`, senão **sobreposição**;
//! * `break2 <= make1` e `make2 <= break1`, senão **cobertura** (uma faixa do
//!   curso ficaria sem nível);
//! * todo limiar em `0,1..=3,3 mm`, no passo de `0,1 mm`;
//! * toda ação em `0x01..=0xE7` (`0` = sem ação).
//!
//! O default do fornecedor é `1,6 / 3,0 / 3,0 / 1,6`
//! (`re/vendor/bundle.pretty.js:23228`), com as quatro ações vazias.

#[allow(unused_imports)]
use crate::prelude::*;
use rust_i18n::t;
use royuan_codec::dks::{
    DksError, DksLevel, DksProfile, DKS_LEVELS, DKS_MAX_ENTRIES, DKS_MAX_MM, DKS_MIN_MM,
    DKS_STEP_MM,
};
use royuan_codec::keycodes::Target;

/// Um dos quatro limiares, na ordem do fio (make1, make2, break1, break2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DksThreshold {
    Make1,
    Make2,
    Break1,
    Break2,
}

impl DksThreshold {
    /// Os quatro, na ordem em que a tabela os grava.
    pub const ALL: [DksThreshold; 4] = [
        DksThreshold::Make1,
        DksThreshold::Make2,
        DksThreshold::Break1,
        DksThreshold::Break2,
    ];

    /// Nome curto, o mesmo do doc do codec.
    pub fn label(self) -> &'static str {
        match self {
            DksThreshold::Make1 => "make 1",
            DksThreshold::Make2 => "make 2",
            DksThreshold::Break1 => "break 1",
            DksThreshold::Break2 => "break 2",
        }
    }

    /// O campo do erro do codec, para a mensagem citar o mesmo nome.
    pub fn field(self) -> &'static str {
        match self {
            DksThreshold::Make1 => "make1",
            DksThreshold::Make2 => "make2",
            DksThreshold::Break1 => "break1",
            DksThreshold::Break2 => "break2",
        }
    }
}

/// Rascunho de uma entrada DKS de quatro funções.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DksDraft {
    /// Índice da entrada na tabela (0..=63).
    pub index: u8,
    pub make1_mm: f32,
    pub make2_mm: f32,
    pub break1_mm: f32,
    pub break2_mm: f32,
    /// Quatro ações; `0` = sem ação.
    pub actions: [u8; DKS_LEVELS],
}

impl Default for DksDraft {
    fn default() -> Self {
        Self::vendor_default(0)
    }
}

impl DksDraft {
    /// O default do fornecedor: `1,6 / 3,0 / 3,0 / 1,6`, ações vazias.
    pub fn vendor_default(index: u8) -> Self {
        Self {
            index,
            make1_mm: 1.6,
            make2_mm: 3.0,
            break1_mm: 3.0,
            break2_mm: 1.6,
            actions: [0; DKS_LEVELS],
        }
    }

    /// Reconstrói o rascunho de um perfil do codec.
    pub fn from_profile(profile: DksProfile) -> Self {
        let mut actions = [0u8; DKS_LEVELS];
        for (slot, level) in actions.iter_mut().zip(profile.levels.iter()) {
            *slot = level.action.code();
        }
        Self {
            index: profile.index,
            make1_mm: profile.make1_mm,
            make2_mm: profile.make2_mm,
            break1_mm: profile.break1_mm,
            break2_mm: profile.break2_mm,
            actions,
        }
    }

    /// Lê/grava um limiar pelo nome curto.
    pub fn threshold(&self, which: DksThreshold) -> f32 {
        match which {
            DksThreshold::Make1 => self.make1_mm,
            DksThreshold::Make2 => self.make2_mm,
            DksThreshold::Break1 => self.break1_mm,
            DksThreshold::Break2 => self.break2_mm,
        }
    }

    /// Ajusta um limiar no rascunho (a validação fica para [`DksDraft::build`]).
    pub fn set_threshold(&mut self, which: DksThreshold, mm: f32) {
        match which {
            DksThreshold::Make1 => self.make1_mm = mm,
            DksThreshold::Make2 => self.make2_mm = mm,
            DksThreshold::Break1 => self.break1_mm = mm,
            DksThreshold::Break2 => self.break2_mm = mm,
        }
    }

    /// Ajusta a ação de um nível (`0` = sem ação). O byte é validado no build.
    pub fn set_action(&mut self, level: usize, code: u8) {
        if level < DKS_LEVELS {
            self.actions[level] = code;
        }
    }

    /// Constrói o perfil validado — sobreposição, cobertura, faixa, passo e ação.
    pub fn build(&self) -> Result<DksProfile, DksError> {
        let mut levels = [DksLevel::empty(); DKS_LEVELS];
        for (level, code) in levels.iter_mut().zip(self.actions.iter()) {
            let action = if *code == 0 {
                Target::NONE
            } else {
                Target::new(*code).map_err(|cause| DksError::BadAction {
                    level: 0,
                    cause,
                })?
            };
            *level = DksLevel {
                action,
                states: [0; 4],
            };
        }
        DksProfile::new(
            self.index,
            self.make1_mm,
            self.make2_mm,
            self.break1_mm,
            self.break2_mm,
            levels,
        )
    }

    /// O `Result` do build, com o erro já pronto para a tela.
    pub fn check(&self) -> Result<(), DksError> {
        self.build().map(|_| ())
    }

    /// A entrada de 16 bytes, quando o rascunho é válido.
    pub fn entry(&self) -> Result<[u8; 16], DksError> {
        self.build().map(|profile| profile.encode())
    }

    /// Os quatro limiares em wire order (make1, make2, break1, break2).
    pub fn thresholds(&self) -> [f32; 4] {
        [self.make1_mm, self.make2_mm, self.break1_mm, self.break2_mm]
    }
}

/// As ações que o DKS pode disparar: os usos HID de um byte do catálogo do
/// editor.
///
/// Um DKS guarda **um byte** por nível; mídia, mouse e códigos de firmware com
/// sub-código não cabem. A lista é o catálogo do editor filtrado por
/// [`UsageCode::Hid`] (`0x04..=0xE7`), sem inventar nome.
pub fn dks_actions() -> Vec<(u8, &'static str)> {
    let mut actions: Vec<(u8, &'static str)> = crate::usage::CATALOG
        .iter()
        .filter_map(|option| match option.code {
            UsageCode::Hid(usage) => Some((usage, option.label)),
            _ => None,
        })
        .collect();
    actions.sort_by_key(|(usage, _)| *usage);
    actions.dedup_by_key(|(usage, _)| *usage);
    actions
}

/// Localized display name of an action; see [`action_label`].
pub fn action_label_localized(code: u8) -> Option<String> {
    if code == 0 {
        return Some(t!("editor.dks.no_action").into_owned());
    }
    dks_actions()
        .into_iter()
        .find(|(candidate, _)| *candidate == code)
        .map(|(_, name)| crate::usage::label_localized(name))
}

/// Nome de uma ação para a tela; `None` quando o byte não é uma ação do DKS.
pub fn action_label(code: u8) -> Option<&'static str> {
    if code == 0 {
        return Some("sem ação");
    }
    dks_actions()
        .into_iter()
        .find(|(candidate, _)| *candidate == code)
        .map(|(_, name)| name)
}

/// A faixa e o passo que a tela mostra e aplica.
pub fn dks_range() -> (f32, f32, f32) {
    (DKS_MIN_MM, DKS_MAX_MM, DKS_STEP_MM)
}

/// Cartão do editor DKS. Devolve `true` quando o rascunho mudou.
pub fn dks_card(ui: &mut egui::Ui, theme: &Theme, draft: &mut DksDraft) -> bool {
    let p = theme.palette;
    let debug = crate::debug::enabled();
    let mut changed = false;
    let mut error = None;
    let card_title = t!("editor.dks.title").into_owned();
    let card_subtitle = if debug {
        t!("editor.dks.subtitle_debug").into_owned()
    } else {
        t!("editor.dks.subtitle").into_owned()
    };
    widgets::card(
        ui,
        theme,
        &card_title,
        Some(&card_subtitle),
        |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t!("editor.dks.entry_label").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                let mut index = i32::from(draft.index);
                if ui
                    .add(
                        egui::DragValue::new(&mut index)
                            .range(0..=i32::from(DKS_MAX_ENTRIES - 1))
                            .speed(1)
                            .prefix("#"),
                    )
                    .changed()
                {
                    draft.index = index.clamp(0, i32::from(DKS_MAX_ENTRIES - 1)) as u8;
                    changed = true;
                }
                if ui.button(t!("editor.dks.vendor_default_button").into_owned()).clicked() {
                    let index = draft.index;
                    *draft = DksDraft::vendor_default(index);
                    changed = true;
                }
            });
            let (min, max, step) = dks_range();
            ui.horizontal_wrapped(|ui| {
                for which in DksThreshold::ALL {
                    let mut value = draft.threshold(which);
                    if ui
                        .add(
                            egui::DragValue::new(&mut value)
                                .range(min..=max)
                                .speed(f64::from(step))
                                .fixed_decimals(1)
                                .prefix(format!("{} ", which.label()))
                                .suffix(" mm"),
                        )
                        .changed()
                    {
                        draft.set_threshold(which, value);
                        changed = true;
                    }
                }
            });
            ui.label(
                RichText::new(t!(
                    "editor.dks.range_note",
                    min = format!("{min:.1}"),
                    max = format!("{max:.1}"),
                    step = format!("{step:.1}")
                ))
                .size(theme.type_scale.micro)
                .color(p.text_muted),
            );
            for level in 0..DKS_LEVELS {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!("editor.dks.action_label", level = level + 1).into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let current = draft.actions[level];
                    let selected = action_label_localized(current)
                        .unwrap_or_else(|| t!("editor.dks.unknown_code").into_owned());
                    egui::ComboBox::from_id_salt(format!("dks-acao-{level}"))
                        .width(220.0)
                        .selected_text(RichText::new(selected))
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    current == 0,
                                    t!("editor.dks.no_action").into_owned()
                                )
                                .clicked()
                            {
                                draft.set_action(level, 0);
                                changed = true;
                            }
                            for (code, name) in dks_actions() {
                                let label = if debug {
                                    format!("{name} ({code:#04x})")
                                } else {
                                    crate::usage::label_localized(name)
                                };
                                if ui.selectable_label(current == code, label).clicked() {
                                    draft.set_action(level, code);
                                    changed = true;
                                }
                            }
                        });
                });
            }
            match draft.build() {
                Ok(profile) => {
                    if debug {
                        let entry = profile.encode();
                        let hex: Vec<String> =
                            entry.iter().map(|byte| format!("{byte:02x}")).collect();
                        ui.label(
                            RichText::new(format!("entrada de 16 bytes: {}", hex.join(" ")))
                                .monospace()
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                    }
                }
                Err(refusal) => {
                    error = Some(refusal);
                }
            }
        },
    );
    if let Some(error) = error {
        ui.label(
            RichText::new(t!("editor.dks.refused", error = error).into_owned())
                .size(theme.type_scale.small)
                .color(p.danger),
        );
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::dks::DKS_ENTRY_LEN;

    #[test]
    fn o_default_do_fornecedor_e_1_6_3_0_3_0_1_6_e_valida() {
        let draft = DksDraft::vendor_default(7);
        assert_eq!(draft.thresholds(), [1.6, 3.0, 3.0, 1.6]);
        assert_eq!(draft.index, 7);
        let profile = draft.build().expect("default do fornecedor");
        assert_eq!(profile.index, 7);
        assert_eq!(profile.thresholds(), [1.6, 3.0, 3.0, 1.6]);
        assert!(profile.levels.iter().all(|level| level.action.is_none()));
    }

    #[test]
    fn sobreposicao_no_par_de_pressao_e_recusada() {
        let mut draft = DksDraft::vendor_default(0);
        draft.make1_mm = 3.0;
        draft.make2_mm = 2.4;
        assert!(matches!(draft.build(), Err(DksError::Overlap { pair: "press", .. })));
        // O par de release invertido também é sobreposição.
        let mut release = DksDraft::vendor_default(0);
        release.break1_mm = 1.2;
        release.break2_mm = 2.0;
        assert!(matches!(
            release.build(),
            Err(DksError::Overlap { pair: "release", .. })
        ));
    }

    #[test]
    fn falta_de_cobertura_entre_pressao_e_release_e_recusada() {
        // break2 acima de make1: o primeiro trecho do curso fica sem nível.
        let mut draft = DksDraft::vendor_default(0);
        draft.make1_mm = 1.0;
        draft.break2_mm = 1.6;
        assert!(matches!(draft.build(), Err(DksError::NotCovering { .. })));
        // make2 acima de break1: o trecho entre eles fica sem nível.
        let mut other = DksDraft::vendor_default(0);
        other.make2_mm = 3.0;
        other.break1_mm = 2.6;
        assert!(matches!(other.build(), Err(DksError::NotCovering { .. })));
    }

    #[test]
    fn faixa_e_passo_sao_os_do_codec() {
        // 0,1 e 3,3 entram; 0,0 e 3,4 saem; 1,65 não está no passo de 0,1.
        let mut draft = DksDraft::vendor_default(0);
        draft.make1_mm = 0.1;
        draft.break2_mm = 0.1;
        assert!(draft.check().is_ok());
        draft.make1_mm = 3.4;
        assert!(matches!(draft.check(), Err(DksError::OutOfCourse { .. })));
        draft.make1_mm = 1.65;
        assert!(matches!(draft.check(), Err(DksError::OffStep { .. })));
        draft.make1_mm = 3.3;
        draft.make2_mm = 3.3;
        draft.break1_mm = 3.3;
        draft.break2_mm = 3.3;
        assert!(draft.check().is_ok());
    }

    #[test]
    fn as_quatro_acoes_entram_na_entrada_e_byte_fora_da_faixa_e_recusado() {
        let mut draft = DksDraft::vendor_default(0);
        draft.set_action(0, 0x04);
        draft.set_action(1, 0x05);
        draft.set_action(2, 0x06);
        draft.set_action(3, 0x07);
        let entry = draft.entry().expect("ações válidas");
        assert_eq!([entry[5], entry[7], entry[9], entry[11]], [0x04, 0x05, 0x06, 0x07]);
        assert_eq!(entry.len(), DKS_ENTRY_LEN);
        // Índice fora da tabela.
        let mut out = DksDraft::vendor_default(64);
        assert!(matches!(out.build(), Err(DksError::IndexOutOfRange { .. })));
        // Byte 0xE8 não é alvo de um byte.
        out = DksDraft::vendor_default(0);
        out.set_action(0, 0xE8);
        assert!(matches!(out.build(), Err(DksError::BadAction { .. })));
    }

    #[test]
    fn o_rascunho_volta_de_um_perfil_e_o_byte_de_acao_se_preserva() {
        let mut draft = DksDraft::vendor_default(3);
        draft.set_action(0, 0x1D);
        let profile = draft.build().unwrap();
        let back = DksDraft::from_profile(profile);
        assert_eq!(back.thresholds(), draft.thresholds());
        assert_eq!(back.actions[0], 0x1D);
        assert_eq!(back.index, 3);
        assert_eq!(back.entry().unwrap(), draft.entry().unwrap());
    }

    #[test]
    fn a_lista_de_acoes_so_tem_teclas_de_um_byte() {
        let actions = dks_actions();
        assert!(!actions.is_empty());
        for (code, name) in &actions {
            assert!((0x04..=0xE7).contains(code), "{name} {code:#04x}");
            assert!(Target::new(*code).is_ok());
        }
        assert_eq!(action_label(0), Some("sem ação"));
        assert!(action_label(0x04).is_some());
        assert_eq!(action_label(0xE8), None);
    }
}
