//! Diff semântico entre dois backups.
//!
//! "Semântico" aqui é o oposto de "byte a byte": se o profile 0 mudou o slot 4
//! de `A` para `B`, o diff diz *qual* slot, em *qual* camada, e o valor de cada
//! lado — não que a linha 37 do JSON mudou. É o que permite responder "o que
//! exatamente eu perdi desde o backup de ontem".
//!
//! A ordem é estável e documentada: identidade, firmware, slots (perfil, base
//! antes de fn, índice crescente), macros (índice crescente), iluminação
//! (perfil, efeito). Dois diffs dos mesmos arquivos produzem a mesma sequência,
//! e a mesma sequência é o que [`crate::plan`] consome — o plano nunca depende
//! da ordem em que o JSON foi escrito.
//!
//! Três casos de borda são decididos de propósito:
//!
//! * Perfil presente só de um lado é comparado contra um perfil **vazio**;
//!   assim um perfil novo com duas teclas rende exatamente duas mudanças, não
//!   128.
//! * Macro removida aparece como `from: Some, to: None`, e não desaparece do
//!   diff — senão restaurar "nada a fazer" deixaria a macro velha no teclado.
//! * Firmware diferente **não** é mudança de identidade: o mesmo modelo com
//!   outra revisão continua compatível, mas o diff avisa.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::model::{
    BackupFile, DeviceIdentity, LayerKind, LightingEntry, LightingState, ProtocolVariant,
    SLOTS_PER_LAYER,
};
use crate::slot::Slot;

/// Uma diferença semântica entre dois backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    /// Modelo/família diferentes: restaurar isto no teclado conectado é
    /// justamente o que a política de override autoriza.
    Identity {
        /// Identidade do backup da esquerda.
        from: DeviceIdentity,
        /// Identidade do backup da direita.
        to: DeviceIdentity,
    },
    /// Mesmo modelo, revisão de firmware diferente.
    Firmware {
        /// Firmware da esquerda (ausente = não lido).
        from: Option<String>,
        /// Firmware da direita.
        to: Option<String>,
    },
    /// Um slot de 4 bytes mudou.
    Slot {
        /// Perfil dono do slot.
        profile: u8,
        /// `base` ou `fn`.
        layer: LayerKind,
        /// Índice 0..127.
        index: u8,
        /// Valor no backup da esquerda.
        from: Slot,
        /// Valor no backup da direita.
        to: Slot,
    },
    /// Um slot de macro mudou, apareceu ou sumiu.
    Macro {
        /// Índice do slot de macro.
        index: u8,
        /// Blob hexadecimal à esquerda (`None` = slot ausente).
        from: Option<String>,
        /// Blob hexadecimal à direita (`None` = slot ausente).
        to: Option<String>,
    },
    /// Os parâmetros de um efeito mudaram, ou o efeito ativo mudou.
    Lighting {
        /// Perfil dono do efeito.
        profile: u8,
        /// Id do efeito.
        effect: u8,
        /// Entrada à esquerda (`None` = efeito não configurado).
        from: Option<LightingEntry>,
        /// Entrada à direita.
        to: Option<LightingEntry>,
    },
}

/// Classe de uma mudança, para relatório e para a ordem canônica.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// Modelo/família.
    Identity,
    /// Revisão de firmware.
    Firmware,
    /// Slot de keymap.
    Slot,
    /// Blob de macro.
    Macro,
    /// Iluminação.
    Lighting,
}

impl Change {
    /// Classe da mudança.
    pub fn kind(&self) -> ChangeKind {
        match self {
            Change::Identity { .. } => ChangeKind::Identity,
            Change::Firmware { .. } => ChangeKind::Firmware,
            Change::Slot { .. } => ChangeKind::Slot,
            Change::Macro { .. } => ChangeKind::Macro,
            Change::Lighting { .. } => ChangeKind::Lighting,
        }
    }

    /// Linha de relatório, com o slot já traduzido pela família do backup da
    /// direita (a que se quer restaurar).
    pub fn describe(&self, variant: ProtocolVariant) -> String {
        match self {
            Change::Identity { from, to } => format!("modelo: {from} -> {to}"),
            Change::Firmware { from, to } => format!(
                "firmware: {} -> {}",
                from.as_deref().unwrap_or("<desconhecido>"),
                to.as_deref().unwrap_or("<desconhecido>")
            ),
            Change::Slot {
                profile,
                layer,
                index,
                from,
                to,
            } => format!(
                "perfil {profile} {layer} slot {index}: {} ({}) -> {} ({})",
                from.to_hex(),
                from.describe(variant),
                to.to_hex(),
                to.describe(variant)
            ),
            Change::Macro { index, from, to } => format!(
                "macro {index}: {} -> {}",
                describe_blob(from.as_deref()),
                describe_blob(to.as_deref())
            ),
            Change::Lighting {
                profile,
                effect,
                from,
                to,
            } => format!(
                "iluminação perfil {profile} efeito {effect}: {} -> {}",
                describe_lighting(*from),
                describe_lighting(*to)
            ),
        }
    }
}

fn describe_blob(blob: Option<&str>) -> String {
    match blob {
        None => "<ausente>".to_string(),
        Some("") => "<vazia>".to_string(),
        Some(text) => format!("{} bytes", text.len() / 2),
    }
}

fn describe_lighting(entry: Option<LightingEntry>) -> String {
    match entry {
        None => "<não configurado>".to_string(),
        Some(entry) => format!(
            "modo {} velocidade {} brilho {}{}",
            entry.state.mode,
            entry.state.speed,
            entry.state.brightness,
            if entry.active { " (ativo)" } else { "" }
        ),
    }
}

/// Contagem por classe, para o rodapé do relatório.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct DiffSummary {
    /// Total de mudanças.
    pub total: usize,
    /// Slots de keymap.
    pub slots: usize,
    /// Macro slots.
    pub macros: usize,
    /// Entradas de iluminação.
    pub lighting: usize,
    /// `true` quando o modelo/família difere.
    pub identity: bool,
    /// `true` quando só o firmware difere.
    pub firmware: bool,
}

impl DiffSummary {
    /// `true` quando não há nada a relatar.
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Resumo de uma lista de mudanças.
    pub fn of(changes: &[Change]) -> Self {
        summarize(changes)
    }
}

/// Resume uma lista de mudanças já ordenada.
pub fn summarize(changes: &[Change]) -> DiffSummary {
    let mut summary = DiffSummary::default();
    for change in changes {
        summary.total += 1;
        match change.kind() {
            ChangeKind::Identity => summary.identity = true,
            ChangeKind::Firmware => summary.firmware = true,
            ChangeKind::Slot => summary.slots += 1,
            ChangeKind::Macro => summary.macros += 1,
            ChangeKind::Lighting => summary.lighting += 1,
        }
    }
    summary
}

/// Toda diferença semântica entre `a` e `b`, em ordem estável.
pub fn diff(a: &BackupFile, b: &BackupFile) -> Vec<Change> {
    let mut changes = Vec::new();

    if !a.device.same_model(&b.device) {
        changes.push(Change::Identity {
            from: a.device.clone(),
            to: b.device.clone(),
        });
    }
    if a.device.firmware != b.device.firmware {
        changes.push(Change::Firmware {
            from: a.device.firmware.clone(),
            to: b.device.firmware.clone(),
        });
    }

    // Slots: união dos perfis, sempre as duas camadas, índice crescente.
    let mut profiles: BTreeSet<u8> = a.profile_indices().into_iter().collect();
    profiles.extend(b.profile_indices());
    for profile in profiles {
        for layer in LayerKind::ALL {
            let left = a.slots(profile, layer);
            let right = b.slots(profile, layer);
            for index in 0..SLOTS_PER_LAYER {
                if left[index] != right[index] {
                    changes.push(Change::Slot {
                        profile,
                        layer,
                        index: index as u8,
                        from: left[index],
                        to: right[index],
                    });
                }
            }
        }
    }

    // Macros: comparação por bytes, para `0a` e `0A` não virarem mudança.
    let mut macro_indices: BTreeSet<u8> = a.macros.iter().map(|slot| slot.index).collect();
    macro_indices.extend(b.macros.iter().map(|slot| slot.index));
    for index in macro_indices {
        let left = a.macro_slot(index);
        let right = b.macro_slot(index);
        let left_bytes = left.and_then(|slot| slot.bytes().ok());
        let right_bytes = right.and_then(|slot| slot.bytes().ok());
        if left_bytes != right_bytes {
            changes.push(Change::Macro {
                index,
                from: left.map(|slot| slot.blob.to_ascii_uppercase()),
                to: right.map(|slot| slot.blob.to_ascii_uppercase()),
            });
        }
    }

    // Iluminação: chave (perfil, efeito), compara estado e marca de ativo.
    let mut lighting_keys: BTreeSet<(u8, u8)> = a
        .lighting
        .iter()
        .map(|entry| (entry.profile, entry.effect))
        .collect();
    lighting_keys.extend(b.lighting.iter().map(|entry| (entry.profile, entry.effect)));
    for (profile, effect) in lighting_keys {
        let left = a
            .lighting
            .iter()
            .find(|entry| entry.profile == profile && entry.effect == effect)
            .copied();
        let right = b
            .lighting
            .iter()
            .find(|entry| entry.profile == profile && entry.effect == effect)
            .copied();
        let same = match (left, right) {
            (None, None) => true,
            (Some(x), Some(y)) => x.active == y.active && same_state(&x.state, &y.state),
            _ => false,
        };
        if !same {
            changes.push(Change::Lighting {
                profile,
                effect,
                from: left,
                to: right,
            });
        }
    }

    changes
}

fn same_state(a: &LightingState, b: &LightingState) -> bool {
    a.mode == b.mode
        && a.speed == b.speed
        && a.brightness == b.brightness
        && a.option == b.option
        && a.flags == b.flags
        && a.color == b.color
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DeviceIdentity, ProtocolVariant};

    fn base() -> BackupFile {
        BackupFile::new(DeviceIdentity::new(
            0x3151,
            0x5038,
            "EPOMAKER HE108",
            ProtocolVariant::RoyuanYc500,
        ))
        .with_timestamp(10)
    }

    #[test]
    fn identical_content_has_no_changes_even_with_other_timestamp() {
        let mut a = base();
        a.set_slot(0, LayerKind::Base, 3, Slot::from_hid(0x05))
            .unwrap();
        let mut b = a.clone();
        b.captured_at = 999;
        let changes = diff(&a, &b);
        assert!(changes.is_empty(), "{changes:?}");
        assert!(summarize(&changes).is_empty());
    }

    #[test]
    fn ordering_is_identity_firmware_slots_macros_lighting() {
        let mut a = base();
        let mut b = base();
        b.device = DeviceIdentity::new(0x3151, 0x9999, "outro", ProtocolVariant::RoyuanGen2);
        b.macros
            .push(crate::model::MacroSlot::from_bytes(2, &[1, 2]).unwrap());
        b.lighting.push(LightingEntry::new(
            0,
            1,
            LightingState::new(1, 2, 3, [1, 2, 3]),
        ));
        a.set_slot(0, LayerKind::Fn, 5, Slot::from_hid(0x04))
            .unwrap();

        let changes = diff(&a, &b);
        let kinds: Vec<ChangeKind> = changes.iter().map(Change::kind).collect();
        assert_eq!(
            kinds,
            vec![
                ChangeKind::Identity,
                ChangeKind::Slot,
                ChangeKind::Macro,
                ChangeKind::Lighting
            ]
        );
        let summary = summarize(&changes);
        assert_eq!(summary.total, 4);
        assert!(summary.identity);
        assert_eq!(summary.slots, 1);
        assert_eq!(summary.macros, 1);
        assert_eq!(summary.lighting, 1);
    }

    #[test]
    fn a_new_profile_yields_only_its_bound_keys_not_128_changes() {
        let a = base();
        let mut b = base();
        b.set_slot(1, LayerKind::Base, 0, Slot::from_hid(0x04))
            .unwrap();
        b.set_slot(1, LayerKind::Base, 1, Slot::from_hid(0x05))
            .unwrap();
        let changes = diff(&a, &b);
        assert_eq!(changes.len(), 2);
        assert!(changes.iter().all(|change| match change {
            Change::Slot { profile, .. } => *profile == 1,
            _ => false,
        }));
    }

    #[test]
    fn removed_macro_is_reported_as_some_to_none() {
        let mut a = base();
        a.macros
            .push(crate::model::MacroSlot::from_bytes(0, &[9, 9]).unwrap());
        let b = base();
        let changes = diff(&a, &b);
        assert_eq!(
            changes,
            vec![Change::Macro {
                index: 0,
                from: Some("0909".to_string()),
                to: None,
            }]
        );
    }

    #[test]
    fn describe_translates_slot_by_family() {
        let mut a = base();
        let mut b = base();
        a.set_slot(0, LayerKind::Base, 1, Slot::from_hid(0x04))
            .unwrap();
        b.set_slot(0, LayerKind::Base, 1, Slot::from_hid(0x05))
            .unwrap();
        let changes = diff(&a, &b);
        let line = changes[0].describe(ProtocolVariant::RoyuanYc500);
        assert!(line.contains("perfil 0 base slot 1"), "{line}");
        assert!(line.contains("hid 0x04"), "{line}");
        assert!(line.contains("hid 0x05"), "{line}");
    }
}
