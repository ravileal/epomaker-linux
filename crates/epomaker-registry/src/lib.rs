//! Device registry extracted from the EPOMAKER HUB web bundle.
//!
//! The registry is not documentation: it is parsed out of the vendor's own
//! JavaScript bundle (`hub.epomaker.com/assets/index-*.js`) by
//! `re/tools/parse_registry.py`. Every record carries the USB IDs, the HID
//! collection the configurator binds to, and a Chinese-language description
//! that names the OEM protocol stack.

use serde::{Deserialize, Serialize};

const REGISTRY_JSON: &str = include_str!("../data/inventory.json");

/// OEM protocol stack behind a device record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Family {
    /// ROYUAN yc500 (a.k.a. "容园 v1"): light table, 128-slot keymap.
    RoyuanYc500,
    /// ROYUAN gen2: colliding opcodes, different keymap shape.
    RoyuanGen2,
    /// ROYUAN CH585 8 kHz lineage (mice, "真 v2").
    RoyuanCh585,
    /// Huafenda ("华奋达") OEM stack.
    Huafenda,
    /// Ruilianwei ("睿联威") hall-effect stack.
    Ruilianwei,
    /// QMK/VIA: the only stack that needs no protocol RE.
    QmkVia,
    /// Vendor SDK transport (Nex / YXT mice).
    OemSdk,
    /// Sonix SN32F2xx (AK820 Pro/F108 lineage), not present in the HUB registry.
    Sonix,
    /// Record exists but the description names no stack.
    Unknown,
}

impl Family {
    /// Classify from the Chinese description the vendor ships for each record.
    pub fn classify(vendor_id: u16, description: &str) -> Family {
        let d = description;
        if d.contains("QMK") || d.contains("VIA") {
            return Family::QmkVia;
        }
        if d.contains("华奋达") {
            return Family::Huafenda;
        }
        if d.contains("睿联威") {
            return Family::Ruilianwei;
        }
        if d.contains("CH585") {
            return Family::RoyuanCh585;
        }
        if d.contains("YC500 V2") || d.contains("YC500 磁轴 V2") {
            return Family::RoyuanGen2;
        }
        if d.contains("容园 v2") || d.contains("真 v2") {
            return Family::RoyuanCh585;
        }
        if d.contains("容园 v1") || d.contains("容园") {
            return Family::RoyuanYc500;
        }
        if d.contains("SDK") || d.contains("YXT") {
            return Family::OemSdk;
        }
        if vendor_id == 0x0C45 {
            return Family::Sonix;
        }
        Family::Unknown
    }
}

/// One device record as published by the vendor configurator.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Device {
    #[serde(rename = "vendorId")]
    pub vendor_id: u16,
    #[serde(rename = "productId")]
    pub product_id: u16,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub vendor: Option<String>,
    #[serde(default, rename = "usagePage")]
    pub usage_page: Option<u16>,
    #[serde(default)]
    pub usage: Option<u16>,
    #[serde(default, rename = "reportId")]
    pub report_id: Option<u8>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "configClass")]
    pub config_class: Option<String>,
    #[serde(default, rename = "wirelessVid")]
    pub wireless_vendor_id: Option<u16>,
    #[serde(default, rename = "wirelessPid")]
    pub wireless_product_id: Option<u16>,
}

impl Device {
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or("<unnamed>")
    }

    pub fn family(&self) -> Family {
        Family::classify(self.vendor_id, self.description.as_deref().unwrap_or(""))
    }
}

/// The whole registry, parsed once.
pub struct Registry {
    devices: Vec<Device>,
}

impl Registry {
    pub fn embedded() -> Self {
        let devices: Vec<Device> =
            serde_json::from_str(REGISTRY_JSON).expect("embedded registry must parse");
        Self { devices }
    }

    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    pub fn len(&self) -> usize {
        self.devices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    /// Every record whose wired or wireless USB ID matches, so a plugged-in
    /// device can be resolved even when it answers through a receiver.
    pub fn by_usb_ids(&self, vendor_id: u16, product_id: u16) -> Vec<&Device> {
        self.devices
            .iter()
            .filter(|d| {
                (d.vendor_id == vendor_id && d.product_id == product_id)
                    || (d.wireless_vendor_id == Some(vendor_id)
                        && d.wireless_product_id == Some(product_id))
            })
            .collect()
    }

    pub fn count_by_family(&self) -> Vec<(Family, usize)> {
        let mut out: Vec<(Family, usize)> = Vec::new();
        for d in &self.devices {
            let f = d.family();
            match out.iter_mut().find(|(k, _)| *k == f) {
                Some(entry) => entry.1 += 1,
                None => out.push((f, 1)),
            }
        }
        out.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_registry_parses_and_is_not_empty() {
        let reg = Registry::embedded();
        assert!(reg.len() >= 60, "registry too small: {}", reg.len());
    }

    #[test]
    fn every_record_has_a_usb_id() {
        for d in Registry::embedded().devices() {
            assert!(d.vendor_id != 0, "record without vendor id: {d:?}");
        }
    }

    #[test]
    fn royuan_v1_description_classifies_as_yc500() {
        let f = Family::classify(0x3151, "EPOMAKER HE108，108 键 full-size 磁轴键盘（容园 v1 协议）");
        assert_eq!(f, Family::RoyuanYc500);
    }

    #[test]
    fn qmk_description_classifies_as_via() {
        let f = Family::classify(13357, "Epomaker Luma84 84 键 75% QMK/VIA 键盘");
        assert_eq!(f, Family::QmkVia);
    }
}
