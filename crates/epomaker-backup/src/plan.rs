//! Plano de restauração: só o necessário, na ordem que não deixa o teclado
//! num estado intermediário errado.
//!
//! A ordem não é estética. Ela existe porque cada família tem uma granularidade
//! de escrita diferente e um commit que fecha a transação:
//!
//! 1. **Slot a slot** ([`Op::SetSlot`]) — ROYUAN yc500 tem escrita de slot
//!    único (`0x13`/`0x15`), VIA tem `SET_KEYCODE`, Sonix tem `SET_KEY`. É a
//!    menor escrita possível e a que menos reescreve.
//! 2. **Camada inteira** ([`Op::WriteLayer`]) — quando a camada mudou tanto que
//!    N escritas de slot seriam piores que um bloco de páginas; o limiar é a
//!    política, com default de 32 slots.
//! 3. **Macros** — blobs opacos, página a página.
//! 4. **Iluminação** — parâmetros por efeito e, por último dentro da fase, o
//!    efeito que deve ficar aceso (para ele não piscar com parâmetro velho).
//! 5. **Commit** — sempre o último. No ROYUAN é o bit de commit da última
//!    página / o `SET_PROFILE`; no VIA é o `CUSTOM_SAVE` (sem ele o estado vive
//!    só na RAM e some no reboot); no Sonix é o `SAVE` do perfil.
//!
//! Regras que os testes travam:
//!
//! * **Idempotência**: planejar contra o estado desejado de novo devolve zero
//!   operações. Não é "quase zero": `plan_restore(d, d)` é vazio e, aplicando o
//!   plano sobre `current`, `plan_restore(resultado, d)` também é vazio.
//! * **Sem commit vazio**: nada a escrever e mesmo perfil ativo ⇒ plano vazio,
//!   sem um `Commit` solto que faria o teclado gravar flash à toa.
//! * **Per-key antes de camada inteira**, nunca as duas para a mesma camada.
//! * **Identidade**: restaurar backup de outro modelo é recusado, a menos que a
//!   política autorize explicitamente.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::diff::{diff, Change};
use crate::error::{Error, Result};
use crate::model::{
    BackupFile, LayerKind, LightingEntry, LightingState, ProtocolVariant, SLOTS_PER_LAYER,
};
use crate::slot::Slot;

/// Quantas escritas de slot ainda valem mais que reescrever a camada toda.
pub const DEFAULT_PER_KEY_LIMIT: usize = 32;

/// Como tratar divergências que impedem uma restauração segura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestorePolicy {
    /// Autoriza gravar um backup de outro modelo/família. Default: `false`.
    pub allow_identity_mismatch: bool,
    /// Acima deste número de slots alterados numa camada, o plano emite uma
    /// escrita de camada inteira em vez de N escritas de slot.
    pub per_key_limit: usize,
}

impl Default for RestorePolicy {
    fn default() -> Self {
        Self {
            allow_identity_mismatch: false,
            per_key_limit: DEFAULT_PER_KEY_LIMIT,
        }
    }
}

impl RestorePolicy {
    /// Política padrão: recusa outro modelo, limiar de 32 slots.
    pub fn strict() -> Self {
        Self::default()
    }

    /// Autoriza explicitamente o cruzamento de modelo (o "eu sei o que estou
    /// fazendo" do README).
    pub fn allowing_identity_mismatch() -> Self {
        Self {
            allow_identity_mismatch: true,
            ..Self::default()
        }
    }

    /// Troca o limiar de reescrita de camada.
    pub fn with_per_key_limit(mut self, limit: usize) -> Self {
        self.per_key_limit = limit;
        self
    }
}

/// Fase de uma operação: a ordem segura é a ordem crescente.
pub mod phase {
    /// Escrita de slot individual.
    pub const SLOT: u8 = 0;
    /// Reescrita de camada inteira.
    pub const LAYER: u8 = 1;
    /// Macro.
    pub const MACRO: u8 = 2;
    /// Iluminação.
    pub const LIGHTING: u8 = 3;
    /// Commit — sempre por último.
    pub const COMMIT: u8 = 4;
}

/// Uma operação de restauração, no vocabulário do modelo (não do protocolo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Grava um slot.
    SetSlot {
        /// Perfil.
        profile: u8,
        /// Camada.
        layer: LayerKind,
        /// Índice 0..127.
        index: u8,
        /// Valor desejado.
        slot: Slot,
    },
    /// Reescreve uma camada inteira (128 slots).
    WriteLayer {
        /// Perfil.
        profile: u8,
        /// Camada.
        layer: LayerKind,
        /// Conteúdo desejado.
        slots: Vec<Slot>,
    },
    /// Grava um blob de macro.
    SetMacro {
        /// Índice do slot.
        index: u8,
        /// Blob em hexadecimal.
        blob: String,
    },
    /// Esvazia um slot de macro que existe no teclado e não no backup.
    RemoveMacro {
        /// Índice do slot.
        index: u8,
    },
    /// Grava os parâmetros de um efeito e, se `active`, o acende.
    SetLighting {
        /// Perfil.
        profile: u8,
        /// Efeito.
        effect: u8,
        /// Acender este efeito neste perfil.
        active: bool,
        /// Parâmetros.
        state: LightingState,
    },
    /// Remove um efeito que não existe no backup desejado.
    RemoveLighting {
        /// Perfil.
        profile: u8,
        /// Efeito.
        effect: u8,
    },
    /// Seleciona o perfil e grava o que foi escrito em flash. Última operação.
    Commit {
        /// Perfil que deve ficar ativo.
        profile: u8,
    },
}

impl Op {
    /// Fase da operação (ver [`phase`]).
    pub fn phase(&self) -> u8 {
        match self {
            Op::SetSlot { .. } => phase::SLOT,
            Op::WriteLayer { .. } => phase::LAYER,
            Op::SetMacro { .. } | Op::RemoveMacro { .. } => phase::MACRO,
            Op::SetLighting { .. } | Op::RemoveLighting { .. } => phase::LIGHTING,
            Op::Commit { .. } => phase::COMMIT,
        }
    }

    /// Linha de relatório para o usuário.
    pub fn describe(&self, variant: ProtocolVariant) -> String {
        match self {
            Op::SetSlot {
                profile,
                layer,
                index,
                slot,
            } => format!(
                "perfil {profile} {layer} slot {index} := {} ({})",
                slot.to_hex(),
                slot.describe(variant)
            ),
            Op::WriteLayer {
                profile,
                layer,
                slots,
            } => format!(
                "perfil {profile} camada {layer}: reescrever {} slots",
                slots.len()
            ),
            Op::SetMacro { index, blob } => {
                format!("macro {index} := {} bytes", blob.len() / 2)
            }
            Op::RemoveMacro { index } => format!("macro {index} := vazia"),
            Op::SetLighting {
                profile,
                effect,
                active,
                state,
            } => format!(
                "iluminação perfil {profile} efeito {effect}: modo {} brilho {}{}",
                state.mode,
                state.brightness,
                if *active { " (acender)" } else { "" }
            ),
            Op::RemoveLighting { profile, effect } => {
                format!("iluminação perfil {profile} efeito {effect}: remover")
            }
            Op::Commit { profile } => format!("commit (perfil ativo {profile})"),
        }
    }

    /// Aplica a operação ao backup em memória.
    ///
    /// Existe para o teste de idempotência poder fechar o ciclo "planejar,
    /// aplicar, planejar de novo" sem hardware — e para um backend futuro poder
    /// usar o mesmo modelo como estado simulado. Não toca em
    /// `integrity`: os hashes são recalculados na gravação.
    pub fn apply(&self, target: &mut BackupFile) -> Result<()> {
        match self {
            Op::SetSlot {
                profile,
                layer,
                index,
                slot,
            } => target.set_slot(*profile, *layer, *index as usize, *slot),
            Op::WriteLayer {
                profile,
                layer,
                slots,
            } => {
                if slots.len() != SLOTS_PER_LAYER {
                    return Err(Error::SlotCount {
                        profile: *profile,
                        layer: layer.as_str(),
                        found: slots.len(),
                        expected: SLOTS_PER_LAYER,
                    });
                }
                let entry = target.ensure_profile(*profile).ensure_layer(*layer);
                entry.slots = slots.clone();
                Ok(())
            }
            Op::SetMacro { index, blob } => {
                let slot = crate::model::MacroSlot {
                    index: *index,
                    blob: blob.to_ascii_uppercase(),
                };
                target.macros.retain(|existing| existing.index != *index);
                target.macros.push(slot);
                target.macros.sort_by_key(|slot| slot.index);
                Ok(())
            }
            Op::RemoveMacro { index } => {
                target.macros.retain(|slot| slot.index != *index);
                Ok(())
            }
            Op::SetLighting {
                profile,
                effect,
                active,
                state,
            } => {
                if *active {
                    for entry in target.lighting.iter_mut() {
                        if entry.profile == *profile {
                            entry.active = false;
                        }
                    }
                }
                target
                    .lighting
                    .retain(|entry| !(entry.profile == *profile && entry.effect == *effect));
                target.lighting.push(LightingEntry {
                    profile: *profile,
                    effect: *effect,
                    active: *active,
                    state: *state,
                });
                target
                    .lighting
                    .sort_by_key(|entry| (entry.profile, entry.effect));
                Ok(())
            }
            Op::RemoveLighting { profile, effect } => {
                target
                    .lighting
                    .retain(|entry| !(entry.profile == *profile && entry.effect == *effect));
                Ok(())
            }
            Op::Commit { profile } => {
                target.active_profile = *profile;
                Ok(())
            }
        }
    }
}

/// `true` quando a sequência respeita a ordem segura: fases não decrescentes e
/// no máximo um `Commit`, no fim.
pub fn is_safe_order(ops: &[Op]) -> bool {
    let mut last_phase = 0;
    let mut commits = 0;
    for (position, op) in ops.iter().enumerate() {
        let op_phase = op.phase();
        if op_phase < last_phase {
            return false;
        }
        if matches!(op, Op::Commit { .. }) {
            commits += 1;
            if position + 1 != ops.len() {
                return false;
            }
        }
        last_phase = op_phase;
    }
    commits <= 1
}

/// Planeja a restauração de `desired` sobre `current`.
///
/// Devolve **somente** o que difere, na ordem segura de [`is_safe_order`]. Um
/// plano vazio significa "o teclado já está no estado desejado" — inclusive
/// quando o backup desejado foi capturado noutro instante.
pub fn plan_restore(
    current: &BackupFile,
    desired: &BackupFile,
    policy: &RestorePolicy,
) -> Result<Vec<Op>> {
    if !desired.scope.is_full() {
        return Err(Error::PartialExport {
            scope: desired.scope.describe(),
        });
    }
    if !current.device.same_model(&desired.device) && !policy.allow_identity_mismatch {
        return Err(Error::IdentityMismatch {
            current: current.device.clone(),
            desired: desired.device.clone(),
        });
    }

    let changes = diff(current, desired);

    let mut slot_ops = Vec::new();
    let mut layer_ops = Vec::new();
    let mut macro_ops = Vec::new();
    let mut lighting_ops = Vec::new();

    let mut per_layer: BTreeMap<(u8, LayerKind), Vec<(u8, Slot)>> = BTreeMap::new();
    for change in &changes {
        match change {
            Change::Slot {
                profile,
                layer,
                index,
                to,
                ..
            } => per_layer
                .entry((*profile, *layer))
                .or_default()
                .push((*index, *to)),
            Change::Macro { index, to, .. } => match to {
                Some(blob) => macro_ops.push(Op::SetMacro {
                    index: *index,
                    blob: blob.clone(),
                }),
                None => macro_ops.push(Op::RemoveMacro { index: *index }),
            },
            Change::Lighting {
                profile,
                effect,
                to,
                ..
            } => match to {
                Some(entry) => lighting_ops.push(Op::SetLighting {
                    profile: *profile,
                    effect: *effect,
                    active: entry.active,
                    state: entry.state,
                }),
                None => lighting_ops.push(Op::RemoveLighting {
                    profile: *profile,
                    effect: *effect,
                }),
            },
            Change::Identity { .. } | Change::Firmware { .. } => {}
        }
    }

    for ((profile, layer), slots) in per_layer {
        if slots.len() > policy.per_key_limit {
            layer_ops.push(Op::WriteLayer {
                profile,
                layer,
                slots: desired.slots(profile, layer),
            });
        } else {
            for (index, slot) in slots {
                slot_ops.push(Op::SetSlot {
                    profile,
                    layer,
                    index,
                    slot,
                });
            }
        }
    }

    // Dentro da iluminação, o efeito que acende vai por último: os parâmetros
    // dos outros efeitos já foram gravados quando ele for selecionado.
    lighting_ops.sort_by_key(|op| match op {
        Op::SetLighting {
            profile,
            effect,
            active,
            ..
        } => (*profile, u8::from(*active), *effect),
        Op::RemoveLighting { profile, effect } => (*profile, 0, *effect),
        _ => (0, 0, 0),
    });

    let mut ops = Vec::with_capacity(
        slot_ops.len() + layer_ops.len() + macro_ops.len() + lighting_ops.len() + 1,
    );
    ops.extend(slot_ops);
    ops.extend(layer_ops);
    ops.extend(macro_ops);
    ops.extend(lighting_ops);

    if !ops.is_empty() || current.active_profile != desired.active_profile {
        ops.push(Op::Commit {
            profile: desired.active_profile,
        });
    }
    debug_assert!(is_safe_order(&ops));
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DeviceIdentity, ProtocolVariant};

    fn board() -> BackupFile {
        BackupFile::new(DeviceIdentity::new(
            0x3151,
            0x5038,
            "EPOMAKER HE108",
            ProtocolVariant::RoyuanYc500,
        ))
    }

    fn filled() -> BackupFile {
        let mut file = board();
        for index in 0..4 {
            file.set_slot(
                0,
                LayerKind::Base,
                index,
                Slot::from_hid(0x04 + index as u8),
            )
            .unwrap();
        }
        file.set_slot(0, LayerKind::Fn, 0, Slot::from_hid(0x29))
            .unwrap();
        file.macros
            .push(crate::model::MacroSlot::from_bytes(1, &[1, 0, 4, 129]).unwrap());
        file.lighting
            .push(LightingEntry::new(0, 1, LightingState::new(1, 2, 3, [255, 0, 0])).active());
        file
    }

    #[test]
    fn planning_against_the_same_state_is_empty() {
        let file = filled();
        assert_eq!(
            plan_restore(&file, &file, &RestorePolicy::strict()).unwrap(),
            Vec::new()
        );
        // Outro instante de captura não gera operação.
        let mut later = file.clone();
        later.captured_at = file.captured_at + 3600;
        assert!(plan_restore(&file, &later, &RestorePolicy::strict())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn only_differences_are_planned() {
        let current = filled();
        let mut desired = filled();
        desired
            .set_slot(0, LayerKind::Base, 2, Slot::from_hid(0x1E))
            .unwrap();
        let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
        assert_eq!(ops.len(), 2, "{ops:?}");
        assert!(matches!(
            ops[0],
            Op::SetSlot {
                profile: 0,
                layer: LayerKind::Base,
                index: 2,
                ..
            }
        ));
        assert!(matches!(ops[1], Op::Commit { profile: 0 }));
    }

    #[test]
    fn per_key_writes_come_before_whole_layer_and_commit_is_last() {
        let current = board();
        let mut desired = board();
        // Camada base muda muito (vira WriteLayer), fn muda pouco (SetSlot).
        for index in 0..40 {
            desired
                .set_slot(0, LayerKind::Base, index, Slot::from_hid(0x04))
                .unwrap();
        }
        desired
            .set_slot(0, LayerKind::Fn, 3, Slot::from_hid(0x29))
            .unwrap();
        desired
            .macros
            .push(crate::model::MacroSlot::from_bytes(0, &[1, 2]).unwrap());
        desired.lighting.push(LightingEntry::new(
            0,
            2,
            LightingState::new(2, 1, 5, [0, 0, 255]),
        ));

        let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
        assert!(is_safe_order(&ops));
        let phases: Vec<u8> = ops.iter().map(Op::phase).collect();
        assert_eq!(phases, {
            let mut sorted = phases.clone();
            sorted.sort_unstable();
            sorted
        });
        assert_eq!(ops.last(), Some(&Op::Commit { profile: 0 }));
        assert_eq!(
            ops.iter()
                .filter(|op| matches!(op, Op::SetSlot { .. }))
                .count(),
            1,
            "a camada com 40 mudanças não deve gerar 40 escritas de slot"
        );
        assert_eq!(
            ops.iter()
                .filter(|op| matches!(op, Op::WriteLayer { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn threshold_is_configurable() {
        let current = board();
        let mut desired = board();
        for index in 0..5 {
            desired
                .set_slot(0, LayerKind::Base, index, Slot::from_hid(0x04))
                .unwrap();
        }
        let ops = plan_restore(
            &current,
            &desired,
            &RestorePolicy::strict().with_per_key_limit(3),
        )
        .unwrap();
        assert!(matches!(ops[0], Op::WriteLayer { .. }));
        assert_eq!(
            plan_restore(&current, &desired, &RestorePolicy::strict())
                .unwrap()
                .iter()
                .filter(|op| matches!(op, Op::SetSlot { .. }))
                .count(),
            5
        );
    }

    #[test]
    fn apply_then_plan_again_is_empty_and_apply_is_idempotent() {
        let current = board();
        let desired = filled();
        let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();

        let mut restored = current.clone();
        for op in &ops {
            op.apply(&mut restored).unwrap();
        }
        assert!(
            plan_restore(&restored, &desired, &RestorePolicy::strict())
                .unwrap()
                .is_empty(),
            "depois de aplicar o plano, o teclado está no estado desejado"
        );
        for op in &ops {
            op.apply(&mut restored).unwrap();
        }
        assert!(restored.same_content(&desired));
    }

    #[test]
    fn removing_a_macro_and_switching_the_active_effect_are_planned() {
        let current = filled();
        let mut desired = filled();
        desired.macros.clear();
        desired.lighting.clear();
        // Efeito 1 continua configurado, mas apagado; o 4 passa a ser o aceso.
        desired.lighting.push(LightingEntry::new(
            0,
            1,
            LightingState::new(1, 2, 3, [255, 0, 0]),
        ));
        desired
            .lighting
            .push(LightingEntry::new(0, 4, LightingState::new(4, 1, 5, [0, 255, 0])).active());
        let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
        assert!(ops
            .iter()
            .any(|op| matches!(op, Op::RemoveMacro { index: 1 })));
        assert!(ops.iter().any(|op| matches!(
            op,
            Op::SetLighting {
                effect: 4,
                active: true,
                ..
            }
        )));
        // O efeito que acende é a última operação da fase de iluminação.
        let last_lighting = ops
            .iter()
            .rev()
            .find(|op| op.phase() == phase::LIGHTING)
            .expect("há operações de iluminação");
        assert_eq!(
            last_lighting,
            &Op::SetLighting {
                profile: 0,
                effect: 4,
                active: true,
                state: LightingState::new(4, 1, 5, [0, 255, 0]),
            }
        );
        let mut restored = current.clone();
        for op in &ops {
            op.apply(&mut restored).unwrap();
        }
        assert!(plan_restore(&restored, &desired, &RestorePolicy::strict())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn identity_mismatch_is_refused_unless_overridden() {
        let current = board();
        let mut desired = filled();
        desired.device =
            DeviceIdentity::new(0x342d, 0x5038, "EPOMAKER Luma84", ProtocolVariant::Via);
        match plan_restore(&current, &desired, &RestorePolicy::strict()) {
            Err(Error::IdentityMismatch { current, desired }) => {
                assert_eq!(current.variant, ProtocolVariant::RoyuanYc500);
                assert_eq!(desired.variant, ProtocolVariant::Via);
            }
            other => panic!("esperava recusa, veio {other:?}"),
        }
        let ops = plan_restore(
            &current,
            &desired,
            &RestorePolicy::allowing_identity_mismatch(),
        )
        .unwrap();
        assert!(!ops.is_empty());
        assert_eq!(ops.last(), Some(&Op::Commit { profile: 0 }));
    }
}
