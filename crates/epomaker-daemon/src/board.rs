//! Identidade de uma placa: o par USB, o modelo, a variante e o escopo.
//!
//! A variante nunca é deduzida do VID/PID na hora de escrever — ela vem do
//! catálogo embutido do fornecedor e, quando o catálogo não classifica o
//! registro, a placa simplesmente não é dirigível. Um `0x09` sem sentido é
//! corrupção silenciosa; um erro nomeado não é.

use std::path::{Path, PathBuf};

use epomaker_backup::{DeviceIdentity, ProtocolVariant};
use epomaker_ops::BoardProfile;
use epomaker_registry::{Family as RegistryFamily, Registry};
use royuan_codec::Family;

use crate::rpc::RpcError;

/// Uma placa que o serviço sabe endereçar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub variant: ProtocolVariant,
    /// Escopo de `protocol-variants` que fixa os seis opcodes.
    pub scope: String,
}

impl Board {
    pub fn new(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        variant: ProtocolVariant,
    ) -> Self {
        let scope = scope_of(variant).to_string();
        Self {
            vendor_id,
            product_id,
            model: model.into(),
            variant,
            scope,
        }
    }

    /// Resolve uma placa no catálogo, sem abrir HID. `None` quando o par USB
    /// não existe no catálogo ou o stack não é ROYUAN yc500/gen2.
    pub fn from_registry(vendor_id: u16, product_id: u16) -> Option<Self> {
        let registry = Registry::embedded();
        let record = registry.by_usb_ids(vendor_id, product_id).into_iter().next()?;
        variant_of(record.family()).map(|variant| {
            Self::new(vendor_id, product_id, record.label().to_string(), variant)
        })
    }

    /// Família de opcodes, quando a variante é ROYUAN.
    pub fn family(&self) -> Option<Family> {
        self.variant.royuan_family()
    }

    /// Nome estável da família (`yc500` / `gen2`), como o wire a chama.
    pub fn family_name(&self) -> &'static str {
        match self.family() {
            Some(family) => family.name(),
            None => "other",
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

    pub fn usb(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor_id, self.product_id)
    }

    /// Abre o perfil de opcodes. Recusa quando a tabela do escopo não fecha
    /// com nenhuma família — antes de qualquer frame.
    pub fn profile(&self) -> Result<BoardProfile, RpcError> {
        BoardProfile::open(&self.scope).map_err(|err| RpcError::device(err.to_string()))
    }

    /// Arquivo convencional do backup desta placa dentro de `dir`.
    pub fn backup_path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{:04x}-{:04x}.epbk", self.vendor_id, self.product_id))
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "vendor_id": self.vendor_id,
            "product_id": self.product_id,
            "usb": self.usb(),
            "model": self.model,
            "family": self.family_name(),
            "variant": self.variant.as_str(),
            "scope": self.scope,
        })
    }
}

/// Escopo de protocolo de uma variante.
pub fn scope_of(variant: ProtocolVariant) -> &'static str {
    match variant {
        ProtocolVariant::RoyuanYc500 => "yc500",
        ProtocolVariant::RoyuanGen2 => "rongyuan-v1",
        ProtocolVariant::Via => "via",
        ProtocolVariant::Sonix => "sonix",
        // Famílias sem codec neste workspace: o escopo fica vazio e o perfil
        // recusa antes de abrir o dispositivo.
        ProtocolVariant::Ruilianwei => "ruilianwei",
    }
}

/// Variante que o serviço sabe dirigir, a partir da família do catálogo.
pub fn variant_of(family: RegistryFamily) -> Option<ProtocolVariant> {
    match family {
        RegistryFamily::RoyuanYc500 => Some(ProtocolVariant::RoyuanYc500),
        RegistryFamily::RoyuanGen2 => Some(ProtocolVariant::RoyuanGen2),
        RegistryFamily::QmkVia => Some(ProtocolVariant::Via),
        RegistryFamily::Sonix => Some(ProtocolVariant::Sonix),
        _ => None,
    }
}

/// Nome de família do catálogo, para o relatório de `devices.list`.
pub fn registry_family_name(family: RegistryFamily) -> &'static str {
    match family {
        RegistryFamily::RoyuanYc500 => "royuan-yc500",
        RegistryFamily::RoyuanGen2 => "royuan-gen2",
        RegistryFamily::RoyuanCh585 => "royuan-ch585",
        RegistryFamily::Pan1080 => "pan1080",
        RegistryFamily::Huafenda => "huafenda",
        RegistryFamily::Ruilianwei => "ruilianwei",
        RegistryFamily::QmkVia => "qmk-via",
        RegistryFamily::OemSdk => "oem-sdk",
        RegistryFamily::Sonix => "sonix",
        RegistryFamily::Unknown => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_board_resolves_its_scope_and_family() {
        let board = Board::new(0x3151, 0x5041, "EPOMAKER HE108", ProtocolVariant::RoyuanYc500);
        assert_eq!(board.family_name(), "yc500");
        assert_eq!(board.scope, "yc500");
        assert_eq!(board.usb(), "3151:5041");
        assert!(board.profile().is_ok());
    }

    #[test]
    fn gen2_uses_the_rongyuan_scope() {
        let board = Board::new(0x3151, 0x5042, "EPOMAKER x", ProtocolVariant::RoyuanGen2);
        assert_eq!(board.scope, "rongyuan-v1");
        assert_eq!(board.family_name(), "gen2");
    }

    #[test]
    fn backup_path_is_per_usb_id() {
        let board = Board::new(0x3151, 0x5041, "m", ProtocolVariant::RoyuanYc500);
        assert_eq!(
            board.backup_path(Path::new("/tmp")),
            PathBuf::from("/tmp/3151-5041.epbk")
        );
    }
}
