//! Resolução da placa: do `vid:pid` do HID até um [`BoardProfile`] utilizável.
//!
//! Duas perguntas separadas, respondidas em ordem, porque cada uma pode falhar:
//!
//! 1. **Identidade** — o `vid:pid` está no catálogo do fornecedor
//!    (`epomaker-registry`)? Se não está, nenhum dos dois pode ser adivinhado, e
//!    o harness recusa antes de abrir o dispositivo.
//! 2. **Variante de protocolo** — a família catalogada mapeia para um escopo de
//!    `protocol-variants` que resolve os seis comandos de keymap/luz sem
//!    ambiguidade, e a família inferida pelos **números** tem de ser a mesma que
//!    o catálogo declara. Divergência entre as duas é recusa, não desempate.
//!
//! O escopo é uma escolha explícita e documentada por família, não um palpite
//! sobre o ID: `yc500` é a tabela do yc500, `rongyuan-v1` é a tabela gen2 (o
//! resolve confirma os opcodes e a família de cada uma).

use epomaker_ops::BoardProfile;
use epomaker_registry::{Device, Family as CatalogFamily, Registry};
use royuan_codec::Family;

/// Quem o catálogo diz que é, e o que o protocolo vai falar de fato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedBoard {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub catalog_family: CatalogFamily,
    pub family: Family,
    pub scope: &'static str,
    pub variant: String,
    pub confirmed_by: usize,
    pub usage_page: u16,
    pub usage: u16,
    pub interface_number: Option<i32>,
    pub wireless: bool,
    pub config_class: Option<String>,
    pub description: Option<String>,
}

impl ResolvedBoard {
    /// `3151:5038`, como o `lsusb` escreve.
    pub fn usb(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor_id, self.product_id)
    }

    /// A coleção de configuração que o harness vai abrir.
    pub fn collection(&self) -> String {
        format!("usage_page {:#06x} / usage {}", self.usage_page, self.usage)
    }

    /// Abre o perfil de opcodes. Pode falhar mesmo depois da resolução: a
    /// variante é reconferida aqui e no `apply`.
    pub fn profile(&self) -> Result<BoardProfile, ResolveError> {
        let profile = BoardProfile::open(self.scope).map_err(|error| ResolveError::VariantUnresolved {
            scope: self.scope.to_string(),
            detail: error.to_string(),
        })?;
        if profile.family() != self.family {
            return Err(ResolveError::FamilyMismatch {
                scope: self.scope.to_string(),
                catalog: self.catalog_family_label().to_string(),
                profile: profile.family().name().to_string(),
            });
        }
        Ok(profile)
    }

    pub fn catalog_family_label(&self) -> &'static str {
        family_label(self.catalog_family)
    }
}

/// Uma linha do catálogo para um `vid:pid` — o que o `probe` imprime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub model: String,
    pub family: &'static str,
    pub confidence: Option<String>,
    pub config_class: Option<String>,
    pub wireless: bool,
    pub supported: bool,
}

/// Um candidato do catálogo e a resolução que saiu dele.
#[derive(Clone, Debug)]
pub struct Resolution {
    pub board: ResolvedBoard,
    pub candidates: Vec<Candidate>,
}

/// Falhas de resolução. Todas significam "não escrever".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// O `vid:pid` não aparece no catálogo do fornecedor.
    NotInCatalog { vendor_id: u16, product_id: u16 },
    /// Está no catálogo, mas numa pilha que este binário não fala.
    UnsupportedFamily { model: String, family: &'static str },
    /// A variante de protocolo não resolve os seis comandos sem ambiguidade.
    VariantUnresolved { scope: String, detail: String },
    /// Os números resolvidos descrevem outra família que a catalogada.
    FamilyMismatch {
        scope: String,
        catalog: String,
        profile: String,
    },
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResolveError::NotInCatalog {
                vendor_id,
                product_id,
            } => write!(
                f,
                "a placa {vendor_id:04x}:{product_id:04x} não está no catálogo do fornecedor; identidade não resolvida, nada será escrito"
            ),
            ResolveError::UnsupportedFamily { model, family } => write!(
                f,
                "{model} está no catálogo na pilha {family}, que este harness não implementa (só royuan yc500 e gen2); nada será escrito"
            ),
            ResolveError::VariantUnresolved { scope, detail } => write!(
                f,
                "a variante de protocolo não resolve para o escopo {scope}: {detail}; nada será escrito"
            ),
            ResolveError::FamilyMismatch {
                scope,
                catalog,
                profile,
            } => write!(
                f,
                "o catálogo diz {catalog} e a tabela de {scope} resolve como {profile}: identidade e protocolo discordam; nada será escrito"
            ),
        }
    }
}

impl std::error::Error for ResolveError {}

/// Nome estável da família catalogada.
pub fn family_label(family: CatalogFamily) -> &'static str {
    match family {
        CatalogFamily::RoyuanYc500 => "royuan-yc500",
        CatalogFamily::RoyuanGen2 => "royuan-gen2",
        CatalogFamily::RoyuanCh585 => "royuan-ch585",
        CatalogFamily::Pan1080 => "pan1080",
        CatalogFamily::Huafenda => "huafenda",
        CatalogFamily::Ruilianwei => "ruilianwei",
        CatalogFamily::QmkVia => "qmk-via",
        CatalogFamily::OemSdk => "oem-sdk",
        CatalogFamily::Sonix => "sonix",
        CatalogFamily::Unknown => "unknown",
    }
}

/// O escopo de `protocol-variants` que descreve esta família, e a família de
/// opcodes que ele tem de resolver.
///
/// A escolha é por família, não por modelo: os dois escopos resolvem os seis
/// comandos sem ambiguidade e batem com as tabelas de `royuan-codec` — o
/// [`ResolvedBoard::profile`] confirma isso a cada uso.
pub fn protocol_scope(family: CatalogFamily) -> Option<(&'static str, Family)> {
    match family {
        CatalogFamily::RoyuanYc500 => Some(("yc500", Family::Yc500)),
        CatalogFamily::RoyuanGen2 => Some(("rongyuan-v1", Family::Gen2)),
        _ => None,
    }
}

fn candidate_of(device: &Device) -> Candidate {
    let family = device.family();
    Candidate {
        model: device.label().to_string(),
        family: family_label(family),
        confidence: device.family_confidence.clone(),
        config_class: device.config_class.clone(),
        wireless: device.wireless_vendor_id.is_some(),
        supported: protocol_scope(family).is_some(),
    }
}

/// Todas as linhas do catálogo para este `vid:pid`.
pub fn candidates(registry: &Registry, vendor_id: u16, product_id: u16) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for device in registry.by_usb_ids(vendor_id, product_id) {
        let candidate = candidate_of(device);
        if !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out
}

/// Resolve a placa, devolvendo também os candidatos que o catálogo oferece.
///
/// Quando vários registros compartilham o mesmo `vid:pid` (a linha Phantom toda
/// mora em `3151:4015`), a resolução escolhe o primeiro **suportado** e mantém a
/// lista inteira no proof: a identidade de modelo fica declarada como
/// "candidato", não como certeza inventada.
pub fn resolve(
    registry: &Registry,
    vendor_id: u16,
    product_id: u16,
    interface_number: Option<i32>,
) -> Result<Resolution, ResolveError> {
    let list = candidates(registry, vendor_id, product_id);
    if list.is_empty() {
        return Err(ResolveError::NotInCatalog {
            vendor_id,
            product_id,
        });
    }
    let devices = registry.by_usb_ids(vendor_id, product_id);
    let device = devices
        .iter()
        .find(|device| protocol_scope(device.family()).is_some());
    let Some(device) = device else {
        let first = &list[0];
        return Err(ResolveError::UnsupportedFamily {
            model: first.model.clone(),
            family: first.family,
        });
    };

    let catalog_family = device.family();
    let (scope, family) = protocol_scope(catalog_family).expect("filtrado acima");
    let usage_page = device.usage_page.unwrap_or(epomaker_hid::VENDOR_USAGE_PAGE);
    let usage = device.usage.unwrap_or(epomaker_hid::VENDOR_USAGE);

    let board = ResolvedBoard {
        vendor_id,
        product_id,
        model: device.label().to_string(),
        catalog_family,
        family,
        scope,
        variant: String::new(),
        confirmed_by: 0,
        usage_page,
        usage,
        interface_number,
        wireless: device.wireless_vendor_id == Some(vendor_id)
            && device.wireless_product_id == Some(product_id),
        config_class: device.config_class.clone(),
        description: device.description.clone(),
    };
    // A variante é resolvida agora: se não fecha, a recusa acontece antes de
    // qualquer acesso ao dispositivo.
    let profile = board.profile()?;
    Ok(Resolution {
        board: ResolvedBoard {
            variant: profile.variant().to_string(),
            confirmed_by: profile.confirmed_by(),
            ..board
        },
        candidates: list,
    })
}

/// Uma placa de mentira, tirada do próprio catálogo, para `--simulate`.
///
/// Nada é inventado: escolhe-se um registro real, de família suportada, e a
/// única ficção é a interface HID anexada.
pub fn simulate(prefer: Option<Family>) -> Result<Resolution, ResolveError> {
    let registry = Registry::embedded();
    let mut fallback: Option<(u16, u16)> = None;
    for device in registry.devices() {
        let Some((_, family)) = protocol_scope(device.family()) else {
            continue;
        };
        let ids = (device.vendor_id, device.product_id);
        if fallback.is_none() {
            fallback = Some(ids);
        }
        if prefer.map(|want| want == family).unwrap_or(false) {
            return resolve(&registry, ids.0, ids.1, Some(2));
        }
    }
    match fallback {
        Some((vendor_id, product_id)) => resolve(&registry, vendor_id, product_id, Some(2)),
        None => Err(ResolveError::UnsupportedFamily {
            model: "catálogo".to_string(),
            family: "unknown",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_catalogued_yc500_resolves_end_to_end() {
        let registry = Registry::embedded();
        // 0x3151:0x5038 is the HE65 V2 wireless row and resolves to gen2 since the
        // vendor record became authoritative; use a board whose family is unambiguous.
        let resolution = resolve(&registry, 0x39AB, 0x9016, Some(2)).expect("Cybrix30 no catálogo");
        assert_eq!(resolution.board.family, Family::Yc500);
        assert_eq!(resolution.board.scope, "yc500");
        assert!(!resolution.board.variant.is_empty());
        assert!(resolution.board.confirmed_by >= 1);
        assert!(resolution.candidates.iter().any(|c| c.model.contains("Cybrix30")));
    }

    #[test]
    fn a_catalogued_gen2_resolves_to_the_gen2_table() {
        let registry = Registry::embedded();
        let resolution = resolve(&registry, 0x3151, 0x4015, Some(2)).expect("Phantom no catálogo");
        assert_eq!(resolution.board.family, Family::Gen2);
        assert_eq!(resolution.board.scope, "rongyuan-v1");
        assert!(resolution.board.variant.starts_with("rongyuan"));
    }

    #[test]
    fn an_unknown_usb_id_is_not_in_the_catalog() {
        let registry = Registry::embedded();
        let error = resolve(&registry, 0x1234, 0x5678, None).expect_err("não catalogado");
        assert!(matches!(error, ResolveError::NotInCatalog { .. }));
    }

    #[test]
    fn simulate_walks_the_catalog_and_picks_a_supported_record() {
        let yc500 = simulate(Some(Family::Yc500)).expect("simulado yc500");
        assert_eq!(yc500.board.family, Family::Yc500);
        let gen2 = simulate(Some(Family::Gen2)).expect("simulado gen2");
        assert_eq!(gen2.board.family, Family::Gen2);
    }
}
