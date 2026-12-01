//! Identidade da placa para o caminho de escrita.
//!
//! Reúne o que os três crates precisam sem que nenhum deles dependa do outro: o
//! par USB e o nome vêm do catálogo, a família decide o codec e a variante de
//! protocolo fixa os opcodes.

use std::path::PathBuf;

use epomaker_backup::{DeviceIdentity, ProtocolVariant};
use epomaker_ops::BoardProfile;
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
}

impl Board {
    pub fn new(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        variant: ProtocolVariant,
    ) -> Self {
        let scope = match variant {
            ProtocolVariant::RoyuanYc500 => "yc500",
            ProtocolVariant::RoyuanGen2 => "rongyuan-v1",
            _ => "",
        };
        Self {
            vendor_id,
            product_id,
            model: model.into(),
            variant,
            scope: scope.to_string(),
        }
    }

    /// Resolve a placa no catálogo embutido, sem abrir HID.
    pub fn from_registry(vendor_id: u16, product_id: u16) -> Result<Self, CliError> {
        let registry = Registry::embedded();
        let records = registry.by_usb_ids(vendor_id, product_id);
        let record = records.first().ok_or_else(|| {
            CliError::Usage(format!(
                "{vendor_id:04x}:{product_id:04x} não está no catálogo; nada foi aberto"
            ))
        })?;
        let variant = match record.family() {
            RegistryFamily::RoyuanYc500 => ProtocolVariant::RoyuanYc500,
            RegistryFamily::RoyuanGen2 => ProtocolVariant::RoyuanGen2,
            other => {
                return Err(CliError::NotRoyuan(format!(
                    "{vendor_id:04x}:{product_id:04x} ({other:?})"
                )))
            }
        };
        Ok(Self::new(
            vendor_id,
            product_id,
            record.label().to_string(),
            variant,
        ))
    }

    pub fn profile(&self) -> Result<BoardProfile, CliError> {
        Ok(BoardProfile::open(&self.scope)?)
    }

    pub fn identity(&self) -> DeviceIdentity {
        DeviceIdentity::new(
            self.vendor_id,
            self.product_id,
            self.model.clone(),
            self.variant,
        )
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
