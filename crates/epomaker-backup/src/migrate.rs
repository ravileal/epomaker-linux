//! Migração de schema — só para a frente, um degrau por vez.
//!
//! A v0 é a geração anterior à integridade por seção: guardava **um** perfil,
//! slots como inteiros de 32 bits, macros como arrays de bytes e a iluminação
//! como um único estado (o efeito aceso), sem firmware e sem hash nenhum.
//!
//! A v0 → v1 é a única migração que existe, e ela é uma **reconstrução**, não
//! uma reinterpretação: os slots são reescritos byte a byte, o perfil único
//! vira `profiles[0]`, cada macro recebe seu índice, e o estado de iluminação
//! vira a entrada do efeito `mode` marcada como ativa. Nada é adivinhado — o
//! que não existia na v0 (firmware, outros perfis) entra como ausente e o
//! README diz isso.
//!
//! Não existe caminho de volta. Um arquivo v1 "rebaixado" para v0 perderia a
//! integridade por seção; em vez de escrever um downgrade que mente, o crate
//! recusa com [`Error::DowngradeUnsupported`].
//!
//! # Seções opcionais (磁轴, arte de tela, nome do macro)
//!
//! Elas nasceram depois da v1 e por isso **não** mudam o `schema_version`: um
//! arquivo v1 antigo simplesmente não tem os campos, o `serde` os lê como
//! `None` e os hashes das quatro seções obrigatórias continuam exatamente onde
//! estavam. A regra de migração é a ausência declarada, não a invenção de
//! valor: `None` significa "esta geração não capturava o dado" e
//! [`crate::container::decode_with_report`] lista as seções que faltam. Gravar
//! o arquivo antigo de novo devolve o mesmo corpo e o mesmo hash — nenhuma
//! seção vazia é criada no caminho.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::{
    BackupFile, DeviceIdentity, LayerKind, LightingEntry, LightingState, MacroSlot, Profile,
    ProtocolVariant, SCHEMA_VERSION, SLOTS_PER_LAYER,
};
use crate::slot::Slot;

/// Relatório do que uma leitura migrou, para o chamador poder avisar o usuário.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Migration {
    /// Schema de origem.
    pub from: u16,
    /// Schema de destino.
    pub to: u16,
    /// O que foi transformado, em uma linha por item.
    pub notes: Vec<&'static str>,
}

impl Migration {
    /// Migração vazia (o arquivo já estava na versão corrente).
    pub fn none(version: u16) -> Self {
        Self {
            from: version,
            to: version,
            notes: Vec::new(),
        }
    }

    /// `true` quando houve trabalho.
    pub fn changed(&self) -> bool {
        self.from != self.to
    }
}

/// O que a v0 → v1 fez, em texto para log/README.
pub const V0_TO_V1_NOTES: [&str; 5] = [
    "um perfil único da v0 vira profiles[0] (base e fn), active_profile = 0",
    "slot u32 little-endian vira 8 dígitos hexadecimais (os mesmos 4 bytes)",
    "macros como arrays de bytes viram {index, blob} com o índice posicional",
    "iluminação única vira uma entrada por efeito, com effect = mode e active = true",
    "a v0 não guardava firmware nem hash: firmware fica ausente e os hashes por seção são calculados agora",
];

/// Estrutura da v0, lida apenas para migrar.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct V0File {
    schema_version: u16,
    captured_at: u64,
    device: V0Device,
    layers: Vec<V0Layer>,
    #[serde(default)]
    macros: Vec<Vec<u8>>,
    lighting: Option<V0Lighting>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct V0Device {
    vendor_id: u16,
    product_id: u16,
    model: String,
    variant: ProtocolVariant,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct V0Layer {
    kind: LayerKind,
    slots: Vec<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct V0Lighting {
    mode: u8,
    speed: u8,
    brightness: u8,
    #[serde(default)]
    option: u8,
    #[serde(default = "default_flags")]
    flags: u8,
    color: [u8; 3],
}

fn default_flags() -> u8 {
    7
}

/// Lê o corpo de um arquivo v0 e devolve o equivalente v1 já selado.
///
/// Chamado por [`crate::container::decode`]; público para quem tem um corpo v0
/// em mãos (export antigo, log de suporte) e quer migrar sem inventar o
/// enquadramento.
pub fn decode_v0(body: &str) -> Result<(BackupFile, Migration)> {
    let raw: V0File = serde_json::from_str(body)?;
    if raw.schema_version != 0 {
        return Err(Error::Corrupt {
            what: "schema_version",
            detail: format!("corpo v0 declara schema {}", raw.schema_version),
        });
    }

    let device = DeviceIdentity::new(
        raw.device.vendor_id,
        raw.device.product_id,
        raw.device.model,
        raw.device.variant,
    );
    let mut profile = Profile::empty(0);
    for layer in &raw.layers {
        if layer.slots.len() != SLOTS_PER_LAYER {
            return Err(Error::SlotCount {
                profile: 0,
                layer: layer.kind.as_str(),
                found: layer.slots.len(),
                expected: SLOTS_PER_LAYER,
            });
        }
        let slots: Vec<Slot> = layer
            .slots
            .iter()
            .map(|word| Slot::from_bytes(word.to_le_bytes()))
            .collect();
        let target = profile.ensure_layer(layer.kind);
        target.slots = slots;
    }

    let mut macros = Vec::with_capacity(raw.macros.len());
    for (index, blob) in raw.macros.iter().enumerate() {
        let index = u8::try_from(index).map_err(|_| Error::Corrupt {
            what: "macros",
            detail: "mais de 255 slots de macro".to_string(),
        })?;
        macros.push(MacroSlot::from_bytes(index, blob)?);
    }

    let lighting = match raw.lighting {
        Some(state) => vec![LightingEntry::new(
            0,
            state.mode,
            LightingState {
                mode: state.mode,
                speed: state.speed,
                brightness: state.brightness,
                option: state.option,
                flags: state.flags,
                color: state.color,
            },
        )
        .active()],
        None => Vec::new(),
    };

    let file = BackupFile {
        schema_version: SCHEMA_VERSION,
        captured_at: raw.captured_at,
        device,
        active_profile: 0,
        scope: crate::model::ExportScope::Full,
        profiles: vec![profile],
        macros,
        lighting,
        magnetic: None,
        macro_names: None,
        screen: None,
        integrity: crate::model::Integrity::empty(),
    }
    .normalized()
    .sealed()?;

    Ok((
        file,
        Migration {
            from: 0,
            to: SCHEMA_VERSION,
            notes: V0_TO_V1_NOTES.to_vec(),
        },
    ))
}

/// Ponto único de "esta versão não volta atrás".
///
/// Um [`BackupFile`] em memória já está sempre em [`SCHEMA_VERSION`], então na
/// prática esta função existe para o chamador poder declarar a intenção
/// (`migrate_to(0)`) e receber a recusa em vez de um arquivo meio convertido.
pub fn migrate_to(file: &mut BackupFile, target: u16) -> Result<Migration> {
    if target > SCHEMA_VERSION {
        return Err(Error::UnsupportedSchema {
            found: target,
            current: SCHEMA_VERSION,
        });
    }
    if target < file.schema_version {
        return Err(Error::DowngradeUnsupported {
            from: file.schema_version,
            to: target,
        });
    }
    Ok(Migration::none(file.schema_version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container;

    fn v0_body() -> String {
        serde_json::json!({
            "schema_version": 0,
            "captured_at": 1_650_000_000u64,
            "device": {
                "vendor_id": 0x3151,
                "product_id": 0x5038,
                "model": "EPOMAKER HE108",
                "variant": "royuan-yc500",
            },
            "layers": [
                { "kind": "base", "slots": vec![0u32; SLOTS_PER_LAYER] },
                { "kind": "fn", "slots": vec![0u32; SLOTS_PER_LAYER] },
            ],
            "macros": [[1u8, 0, 4, 129, 4, 40, 0, 0]],
            "lighting": { "mode": 1, "speed": 2, "brightness": 4, "color": [255, 0, 0] },
        })
        .to_string()
    }

    #[test]
    fn v0_slot_words_become_the_same_four_bytes() {
        let word = u32::from_le_bytes([0x00, 0x00, 0x04, 0x00]);
        assert_eq!(Slot::from_bytes(word.to_le_bytes()), Slot::from_hid(0x04));
    }

    #[test]
    fn migration_produces_a_sealed_v1_file() {
        let text = container::frame(0, &v0_body());
        let file = container::decode(&text).unwrap();
        assert_eq!(file.schema_version, 1);
        assert_eq!(file.active_profile, 0);
        assert_eq!(file.profiles.len(), 1);
        assert_eq!(file.macros.len(), 1);
        assert_eq!(
            file.macros[0].bytes().unwrap(),
            vec![1, 0, 4, 129, 4, 40, 0, 0]
        );
        file.verify_integrity().unwrap();
        let entry = file.lighting[0];
        assert_eq!(entry.effect, 1);
        assert!(entry.active);
        assert_eq!(entry.state.flags, 7, "flags default da v0");
    }

    #[test]
    fn migrate_to_a_previous_version_is_refused() {
        let original = BackupFile::new(DeviceIdentity::new(1, 2, "x", ProtocolVariant::Via));
        let mut file = container::decode(&container::encode(&original).unwrap()).unwrap();
        assert!(matches!(
            migrate_to(&mut file, 0),
            Err(Error::DowngradeUnsupported { from: 1, to: 0 })
        ));
        assert!(matches!(
            migrate_to(&mut file, 99),
            Err(Error::UnsupportedSchema { found: 99, .. })
        ));
        assert!(!migrate_to(&mut file, 1).unwrap().changed());
    }
}
