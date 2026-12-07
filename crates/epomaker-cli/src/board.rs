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
    /// Quando os registros do par USB apontam para mais de uma família, a
    /// resolução recusa em vez de escolher a primeira: escolher errado
    /// significa gravar com o opcode de outra família.
    pub fn from_registry_with_family(
        vendor_id: u16,
        product_id: u16,
        requested: Option<BoardFamily>,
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
        let family = resolve_family(&candidates, requested)?;

        let record = records
            .iter()
            .find(|record| family_of_registry(record.family()) == Some(family))
            .or_else(|| records.first())
            .expect("records não está vazio");
        let variant = variant_of_family(family);
        Ok(Self::new(
            vendor_id,
            product_id,
            record.label().to_string(),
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
