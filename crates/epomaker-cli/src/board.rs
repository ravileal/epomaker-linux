//! Identidade da placa para o caminho de escrita.
//!
//! Reúne o que os três crates precisam sem que nenhum deles dependa do outro: o
//! par USB e o nome vêm do catálogo, a família decide o codec e a variante de
//! protocolo fixa os opcodes.

use std::path::PathBuf;

use epomaker_backup::{DeviceIdentity, ProtocolVariant};
use epomaker_ops::{BoardFamily, BoardProfile, RegionIdentity};
use epomaker_registry::{Family as RegistryFamily, Registry};

use crate::error::CliError;

/// Variável de ambiente que redireciona o diretório de backups.
pub const BACKUP_DIR_ENV: &str = "EPOMAKER_BACKUP_DIR";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub variant: ProtocolVariant,
    /// Escopo de `protocol-variants` que fixa os opcodes desta placa.
    pub scope: String,
    /// Família de região (as quatro que o caminho reversível cobre).
    pub family: Option<BoardFamily>,
}

impl Board {
    pub fn new(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        variant: ProtocolVariant,
    ) -> Self {
        let family = family_of_variant(variant);
        let scope = match family {
            Some(family) => family.scope(),
            None => match variant {
                ProtocolVariant::RoyuanYc500 => "yc500",
                ProtocolVariant::RoyuanGen2 => "rongyuan-v1",
                _ => "",
            },
        };
        Self {
            vendor_id,
            product_id,
            model: model.into(),
            variant,
            scope: scope.to_string(),
            family,
        }
    }

    /// Placa resolvida no catálogo, exigindo uma única família.
    #[allow(dead_code)]
    pub fn from_registry(vendor_id: u16, product_id: u16) -> Result<Self, CliError> {
        Self::from_registry_with_family(vendor_id, product_id, None)
    }

    /// Placa resolvida no catálogo, com `--family` opcional.
    ///
    /// Quando os registros do par USB apontam para mais de uma família, o
    /// product USB desambigua; `--family` explícito continua com prioridade.
    pub fn from_registry_with_family(
        vendor_id: u16,
        product_id: u16,
        requested: Option<BoardFamily>,
    ) -> Result<Self, CliError> {
        // Com `--family` o product não participa da decisão; evitar a
        // enumeração mantém o caminho explícito intacto.
        let product = if requested.is_some() {
            None
        } else {
            usb_product(vendor_id, product_id)
        };
        Self::from_registry_with_family_and_product(
            vendor_id,
            product_id,
            requested,
            product.as_deref(),
        )
    }

    /// Placa resolvida no catálogo, com `--family` e product USB opcionais.
    ///
    /// O product é a única evidência por placa quando vários modelos compartilham
    /// o mesmo par VID/PID; a família vem do registro casado, nunca de uma
    /// heurística de ordem.
    pub fn from_registry_with_family_and_product(
        vendor_id: u16,
        product_id: u16,
        requested: Option<BoardFamily>,
        product: Option<&str>,
    ) -> Result<Self, CliError> {
        let registry = Registry::embedded();
        let records = registry.by_usb_ids(vendor_id, product_id);
        if records.is_empty() {
            return Err(CliError::Usage(
                rust_i18n::t!(
                    "cli.board.is_not_in_the_catalogue_nothing",
                    a0 = format!("{:04x}", vendor_id),
                    a1 = format!("{:04x}", product_id)
                )
                .to_string(),
            ));
        }

        let mut candidates: Vec<BoardFamily> = Vec::new();
        for record in &records {
            if let Some(family) = family_of_registry(record.family()) {
                if !candidates.contains(&family) {
                    candidates.push(family);
                }
            }
        }

        // Só desambigua quando há mais de uma família e nenhum `--family`.
        let by_product = if requested.is_none() && candidates.len() > 1 {
            product
                .and_then(|product| {
                    records
                        .iter()
                        .position(|record| product_matches(product, record.label()))
                })
                .and_then(|index| {
                    let family = family_of_registry(records[index].family())?;
                    if candidates.contains(&family) {
                        Some((index, family))
                    } else {
                        None
                    }
                })
        } else {
            None
        };

        let (family, selected) = match by_product {
            Some((index, family)) => (family, index),
            None => {
                let family = resolve_family(&candidates, requested)?;
                let index = records
                    .iter()
                    .position(|record| family_of_registry(record.family()) == Some(family))
                    .unwrap_or(0);
                (family, index)
            }
        };
        let variant = variant_of_family(family);
        Ok(Self::new(
            vendor_id,
            product_id,
            records[selected].label().to_string(),
            variant,
        ))
    }

    /// Placa sintética para testes e para o caminho simulado.
    pub fn for_family(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        family: BoardFamily,
    ) -> Self {
        Self::new(vendor_id, product_id, model, variant_of_family(family))
    }

    /// Família de região; `None` para protocolos fora do caminho reversível.
    pub fn family(&self) -> Result<BoardFamily, CliError> {
        self.family.ok_or_else(|| {
            CliError::NotRoyuan(format!(
                "{:04x}:{:04x} ({})",
                self.vendor_id, self.product_id, self.variant
            ))
        })
    }

    /// Perfil de opcodes ROYUAN (só as duas famílias ROYUAN têm tabela).
    pub fn profile(&self) -> Result<BoardProfile, CliError> {
        match self.family()? {
            BoardFamily::RoyuanYc500 | BoardFamily::RoyuanGen2 => {
                Ok(BoardProfile::open(&self.scope)?)
            }
            other => Err(CliError::NotRoyuan(
                rust_i18n::t!("cli.board.uses_the_per_region_path_not", a0 = other.label())
                    .to_string(),
            )),
        }
    }

    pub fn identity(&self) -> DeviceIdentity {
        DeviceIdentity::new(
            self.vendor_id,
            self.product_id,
            self.model.clone(),
            self.variant,
        )
    }

    /// Identidade do formato de backup por região.
    pub fn region_identity(&self) -> RegionIdentity {
        RegionIdentity::new(self.vendor_id, self.product_id, self.model.clone())
    }

    pub fn usb(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor_id, self.product_id)
    }

    /// Caminho convencional do backup desta placa: o arquivo que `apply`
    /// procura e que `restore` confere antes de tocar em qualquer byte.
    pub fn backup_path(&self) -> PathBuf {
        backup_dir().join(format!(
            "{:04x}-{:04x}.epbk",
            self.vendor_id, self.product_id
        ))
    }

    /// Backup do estado imediatamente anterior a uma escrita.
    pub fn safety_path(&self) -> PathBuf {
        backup_dir().join(format!(
            "{:04x}-{:04x}.pre-write.ops.json",
            self.vendor_id, self.product_id
        ))
    }

    /// Backup do bloco magnético (`magnetic set`): região `Magnetic` somente.
    ///
    /// Arquivo próprio de propósito — o `.epbk` convencional é o backup
    /// completo da placa, e substituí-lo por um recorte magnético quebraria
    /// `apply`/`restore`.
    pub fn magnetic_backup_path(&self) -> PathBuf {
        backup_dir().join(format!(
            "{:04x}-{:04x}.magnetic.epbk",
            self.vendor_id, self.product_id
        ))
    }
}

/// Resolve a família de uma placa a partir dos candidatos do catálogo.
///
/// * zero candidatos → recusa (protocolo fora do caminho reversível);
/// * um candidato e sem override → esse;
/// * mais de um e sem override → [`CliError::FamilyAmbiguous`];
/// * override presente → tem de estar entre os candidatos.
pub fn resolve_family(
    candidates: &[BoardFamily],
    requested: Option<BoardFamily>,
) -> Result<BoardFamily, CliError> {
    match (candidates, requested) {
        ([], None) => Err(CliError::NotRoyuan(
            rust_i18n::t!("cli.board.no_reversible_family_in_the_catalogue").to_string(),
        )),
        ([], Some(_)) => Err(CliError::NotRoyuan(
            rust_i18n::t!("cli.board.no_reversible_family_in_the_catalogue").to_string(),
        )),
        ([one], None) => Ok(*one),
        (many, None) => Err(CliError::FamilyAmbiguous {
            candidates: many
                .iter()
                .map(|family| family.name())
                .collect::<Vec<_>>()
                .join(", "),
        }),
        (many, Some(wanted)) => {
            if many.contains(&wanted) {
                Ok(wanted)
            } else {
                Err(CliError::FamilyMismatch {
                    requested: wanted.name().to_string(),
                    detected: many
                        .iter()
                        .map(|family| family.name())
                        .collect::<Vec<_>>()
                        .join(", "),
                })
            }
        }
    }
}

pub(crate) fn family_of_registry(family: RegistryFamily) -> Option<BoardFamily> {
    match family {
        RegistryFamily::RoyuanYc500 => Some(BoardFamily::RoyuanYc500),
        RegistryFamily::RoyuanGen2 => Some(BoardFamily::RoyuanGen2),
        RegistryFamily::QmkVia => Some(BoardFamily::Via),
        RegistryFamily::Ruilianwei => Some(BoardFamily::Ruilianwei),
        _ => None,
    }
}

pub fn family_of_variant(variant: ProtocolVariant) -> Option<BoardFamily> {
    match variant {
        ProtocolVariant::RoyuanYc500 => Some(BoardFamily::RoyuanYc500),
        ProtocolVariant::RoyuanGen2 => Some(BoardFamily::RoyuanGen2),
        ProtocolVariant::Via => Some(BoardFamily::Via),
        ProtocolVariant::Ruilianwei => Some(BoardFamily::Ruilianwei),
        ProtocolVariant::Sonix => None,
    }
}

pub fn variant_of_family(family: BoardFamily) -> ProtocolVariant {
    match family {
        BoardFamily::RoyuanYc500 => ProtocolVariant::RoyuanYc500,
        BoardFamily::RoyuanGen2 => ProtocolVariant::RoyuanGen2,
        BoardFamily::Via => ProtocolVariant::Via,
        BoardFamily::Ruilianwei => ProtocolVariant::Ruilianwei,
    }
}

/// `$EPOMAKER_BACKUP_DIR`, senão `$XDG_DATA_HOME/epomaker/backups`, senão
/// `~/.local/share/epomaker/backups`.
pub fn backup_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(BACKUP_DIR_ENV) {
        return PathBuf::from(dir);
    }
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(data).join("epomaker").join("backups");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".local")
        .join("share")
        .join("epomaker")
        .join("backups")
}

/// Product USB da primeira interface HID do par VID/PID.
///
/// `None` quando o HID não está disponível: a resolução volta à ambiguidade
/// original em vez de inventar uma família.
fn usb_product(vendor_id: u16, product_id: u16) -> Option<String> {
    epomaker_hid::discovery::enumerate()
        .ok()?
        .into_iter()
        .find(|interface| {
            interface.vendor_id == vendor_id
                && interface.product_id == product_id
                && matches!(interface.product.as_deref(), Some(product) if !product.trim().is_empty())
        })
        .and_then(|interface| interface.product)
}

/// Tokens normalizados de product USB ou label do catálogo, sem prefixo de
/// fabricante. Adaptado de `epomaker-gui/src/device.rs` (`product_tokens`).
fn product_tokens(value: &str) -> Vec<String> {
    value
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty() && *token != "epomaker")
        .map(str::to_string)
        .collect()
}

/// Casamento por tokens normalizados, com a forma concatenada para products
/// sem espaços. Adaptado de `epomaker-gui/src/device.rs` (`product_matches`).
fn product_matches(product: &str, label: &str) -> bool {
    let wanted = product_tokens(product);
    if wanted.is_empty() {
        return false;
    }
    let offered = product_tokens(label);
    wanted.iter().all(|token| offered.contains(token))
        || offered.concat().contains(&wanted.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VID: u16 = 0x3151;
    const PID: u16 = 0x5030;

    #[test]
    fn product_he65_v2_resolves_gen2_without_family_flag() {
        let board = Board::from_registry_with_family_and_product(
            VID,
            PID,
            None,
            Some("HE65 V2"),
        )
        .unwrap_or_else(|err| panic!("HE65 V2 deve resolver sem --family: {err:?}"));
        assert_eq!(board.family, Some(BoardFamily::RoyuanGen2));
        assert_eq!(board.variant, ProtocolVariant::RoyuanGen2);
        assert!(board.model.contains("HE65 V2"), "model={}", board.model);
    }

    #[test]
    fn product_g84_he_resolves_its_own_catalogue_family() {
        // O catálogo embutido classifica "EPOMAKER G84 HE" como gen2 hoje; o
        // contrato é seguir a família do registro casado, não uma suposição.
        let expected = Registry::embedded()
            .by_usb_ids(VID, PID)
            .into_iter()
            .find(|record| record.label() == "EPOMAKER G84 HE")
            .and_then(|record| family_of_registry(record.family()))
            .expect("G84 HE deve estar no catálogo");
        let board = Board::from_registry_with_family_and_product(VID, PID, None, Some("G84 HE"))
            .unwrap_or_else(|err| panic!("G84 HE deve resolver sem --family: {err:?}"));
        assert_eq!(board.family, Some(expected));
        assert_eq!(board.variant, variant_of_family(expected));
        assert!(board.model.contains("G84 HE"), "model={}", board.model);
    }

    #[test]
    fn absent_or_unknown_product_stays_ambiguous() {
        for product in [None, Some(""), Some("desconhecido")] {
            let result = Board::from_registry_with_family_and_product(VID, PID, None, product);
            assert!(
                matches!(result, Err(CliError::FamilyAmbiguous { .. })),
                "product {product:?} não deve desambiguar: {result:?}"
            );
        }
    }

    #[test]
    fn explicit_family_wins_over_conflicting_product() {
        let board = Board::from_registry_with_family_and_product(
            VID,
            PID,
            Some(BoardFamily::RoyuanGen2),
            Some("G84 HE"),
        )
        .unwrap_or_else(|err| panic!("--family explícito deve vencer: {err:?}"));
        assert_eq!(board.family, Some(BoardFamily::RoyuanGen2));
    }

    #[test]
    fn family_validation_still_rejects_a_family_not_in_the_catalogue() {
        let result = Board::from_registry_with_family_and_product(
            VID,
            PID,
            Some(BoardFamily::Via),
            Some("HE65 V2"),
        );
        assert!(
            matches!(result, Err(CliError::FamilyMismatch { .. })),
            "family fora dos candidatos deve ser recusada: {result:?}"
        );
    }

    #[test]
    fn product_tokens_are_case_insensitive_and_ignore_vendor_and_spaces() {
        for product in ["he65 v2", "HE65V2", "EPOMAKER HE65 V2"] {
            let board = Board::from_registry_with_family_and_product(
                VID,
                PID,
                None,
                Some(product),
            )
            .unwrap_or_else(|err| panic!("product {product:?} deve resolver: {err:?}"));
            assert_eq!(board.family, Some(BoardFamily::RoyuanGen2), "{product}");
            assert!(board.model.contains("HE65 V2"), "{}", board.model);
        }
    }
}
