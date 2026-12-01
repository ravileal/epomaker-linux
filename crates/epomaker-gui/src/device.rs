//! Which boards are attached, and what the catalogue says about them.
//!
//! Discovery is the vendor registry's own filter (`usage page 0xFFFF`, `usage
//! 2`), the collection the Windows configurator binds to. A USB pair is not a
//! model — five vendor models share `3151:5030` — so the panel shows the pair,
//! the catalogue label and the protocol family, and never pretends a single
//! row is "the" board when the catalogue lists several.

use epomaker_hid::discovery::Interface;
use epomaker_hid::{VENDOR_USAGE, VENDOR_USAGE_PAGE};
use epomaker_registry::{Family, Registry};

/// One board as the device panel shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardInfo {
    pub vendor_id: u16,
    pub product_id: u16,
    /// `product_string` the kernel reports for the configuration collection.
    pub product: Option<String>,
    /// Catalogue label of the record that matches the pair.
    pub model: String,
    /// Human family name ("ROYUAN gen2").
    pub family: String,
    /// Family slug the region API expects (`gen2`), empty when unsupported.
    pub family_key: Option<&'static str>,
    /// How many catalogue records share this USB pair.
    pub records: usize,
    /// Every distinct model name the pair resolves to.
    pub candidates: Vec<String>,
    /// The configuration collection (0xFFFF/2) is present.
    pub config_collection: bool,
    /// Number of HID interfaces the board exposes.
    pub interfaces: usize,
}

impl BoardInfo {
    pub fn usb(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor_id, self.product_id)
    }

    /// True when the pair is unambiguous in the catalogue.
    pub fn is_unique(&self) -> bool {
        self.records <= 1
    }

    /// The board can be addressed by the proven gen2 slot flow.
    pub fn supports_slot_write(&self) -> bool {
        self.family_key == Some("gen2") && self.config_collection
    }

    pub fn summary(&self) -> String {
        format!(
            "{} — {} ({}) — {} interface(s)",
            self.usb(),
            self.model,
            self.family,
            self.interfaces
        )
    }
}

/// Family slug understood by the region API, or `None`.
pub fn family_key(family: Family) -> Option<&'static str> {
    match family {
        Family::RoyuanGen2 => Some("gen2"),
        Family::RoyuanYc500 => Some("yc500"),
        Family::QmkVia => Some("via"),
        Family::Ruilianwei => Some("ruilianwei"),
        _ => None,
    }
}

/// Family name for display.
pub fn family_label(family: Family) -> &'static str {
    match family {
        Family::RoyuanGen2 => "ROYUAN gen2",
        Family::RoyuanYc500 => "ROYUAN yc500",
        Family::QmkVia => "QMK/VIA",
        Family::Ruilianwei => "Ruilianwei",
        Family::RoyuanCh585 => "ROYUAN CH585",
        Family::Huafenda => "Huafenda",
        Family::OemSdk => "OEM SDK",
        Family::Sonix => "Sonix",
        Family::Unknown => "desconhecida",
    }
}

/// Resolve a list of HID interfaces into the boards the catalogue knows.
///
/// Pure: the caller passes what `discovery::enumerate()` returned, so this can
/// be tested without a keyboard plugged in.
pub fn resolve(interfaces: &[Interface]) -> Vec<BoardInfo> {
    let registry = Registry::embedded();
    let mut pairs: Vec<(u16, u16)> = Vec::new();
    for interface in interfaces {
        let pair = (interface.vendor_id, interface.product_id);
        if !pairs.contains(&pair) {
            pairs.push(pair);
        }
    }

    let mut out = Vec::new();
    for (vendor_id, product_id) in pairs {
        let records = registry.by_usb_ids(vendor_id, product_id);
        if records.is_empty() {
            continue;
        }
        let family = records[0].family();
        let mut candidates: Vec<String> = Vec::new();
        for record in &records {
            let label = record.label().to_string();
            if !candidates.contains(&label) {
                candidates.push(label);
            }
        }
        let model = candidates.first().cloned().unwrap_or_else(|| "<sem nome>".to_string());
        let own: Vec<&Interface> = interfaces
            .iter()
            .filter(|i| i.vendor_id == vendor_id && i.product_id == product_id)
            .collect();
        let config_collection = own
            .iter()
            .any(|i| i.is(VENDOR_USAGE_PAGE, VENDOR_USAGE));
        let product = own.iter().find_map(|i| i.product.clone());
        out.push(BoardInfo {
            vendor_id,
            product_id,
            product,
            model,
            family: family_label(family).to_string(),
            family_key: family_key(family),
            records: records.len(),
            candidates,
            config_collection,
            interfaces: own.len(),
        });
    }
    out.sort_by(|a, b| a.usb().cmp(&b.usb()));
    out
}

/// Enumerate the live HID tree and resolve it.
pub fn scan() -> Result<Vec<BoardInfo>, String> {
    let interfaces = epomaker_hid::discovery::enumerate().map_err(|error| error.to_string())?;
    Ok(resolve(&interfaces))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(vid: u16, pid: u16, page: u16, usage: u16, product: Option<&str>) -> Interface {
        Interface {
            vendor_id: vid,
            product_id: pid,
            interface_number: 2,
            usage_page: page,
            usage,
            product: product.map(str::to_string),
        }
    }

    #[test]
    fn the_he65_pair_resolves_to_gen2_and_reports_its_shared_catalogue_rows() {
        let interfaces = vec![
            iface(0x3151, 0x5030, 0x0001, 0x06, Some("HE65 V2")),
            iface(0x3151, 0x5030, 0xFFFF, 0x02, Some("HE65 V2")),
        ];
        let boards = resolve(&interfaces);
        assert_eq!(boards.len(), 1);
        let board = &boards[0];
        assert_eq!(board.usb(), "3151:5030");
        assert_eq!(board.family, "ROYUAN gen2");
        assert_eq!(board.family_key, Some("gen2"));
        assert!(board.config_collection, "0xFFFF/2 está na lista");
        assert_eq!(board.interfaces, 2);
        assert!(board.records >= 2, "o par é compartilhado no catálogo");
        assert!(!board.is_unique());
        assert!(board.supports_slot_write());
        assert!(board.summary().contains("3151:5030"));
    }

    #[test]
    fn a_board_without_the_config_collection_cannot_take_a_slot_write() {
        let interfaces = vec![iface(0x3151, 0x5030, 0x0001, 0x06, None)];
        let board = &resolve(&interfaces)[0];
        assert!(!board.config_collection);
        assert!(!board.supports_slot_write());
    }

    #[test]
    fn unknown_vendors_are_dropped_instead_of_guessed() {
        let interfaces = vec![
            iface(0x046D, 0xC52B, 0xFFFF, 0x02, Some("Logitech receiver")),
            iface(0x3151, 0x5030, 0xFFFF, 0x02, None),
        ];
        let boards = resolve(&interfaces);
        assert_eq!(boards.len(), 1, "só a placa do catálogo entra");
        assert_eq!(boards[0].vendor_id, 0x3151);
    }

    #[test]
    fn every_catalogue_family_maps_to_a_region_slug_or_to_none() {
        for family in [
            Family::RoyuanGen2,
            Family::RoyuanYc500,
            Family::QmkVia,
            Family::Ruilianwei,
        ] {
            assert!(family_key(family).is_some(), "{family:?} sem slug");
            assert!(!family_label(family).is_empty());
        }
        assert_eq!(family_key(Family::Sonix), None);
    }
}
