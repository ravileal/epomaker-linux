//! Device registry extracted from the EPOMAKER HUB web bundle.
//!
//! The registry is not documentation: it is parsed out of the vendor's own
//! JavaScript bundle (`hub.epomaker.com/assets/index-*.js`) by
//! `re/tools/parse_registry.py`. Every record carries the USB IDs, the HID
//! collection the configurator binds to, and a Chinese-language description
//! that names the OEM protocol stack.

use serde::{Deserialize, Serialize};

const REGISTRY_JSON: &str = include_str!("../data/inventory.json");
const MODELS_JSON: &str = include_str!("../data/model-config.json");
const OPCODES_JSON: &str = include_str!("../data/opcodes.json");
/// Factory-chain resolution for the records whose description names no stack.
const UNKNOWN_FAMILY_JSON: &str = include_str!("../../unknown-mapping/data/mapping.json");

/// Per-model capability data, extracted from the vendor's own config classes.
///
/// The vendor app carries no per-model code: a device record points at a config
/// object that only declares data (layout handle, feature flags, macro
/// strategy) while shared protocol modules implement the commands. This struct
/// mirrors that split so the Linux driver needs one codec per family.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelConfig {
    #[serde(rename = "vendorId")]
    pub vendor_id: u16,
    #[serde(rename = "productId")]
    pub product_id: u16,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(rename = "configClass", default)]
    pub config_class: Option<String>,
    #[serde(rename = "protocolId", default)]
    pub protocol_id: Option<String>,
    #[serde(rename = "magneticAxis", default)]
    pub magnetic_axis: bool,
    #[serde(default)]
    pub oled: bool,
    #[serde(default)]
    pub sled: bool,
    #[serde(default)]
    pub knob: bool,
    #[serde(rename = "profileCount", default)]
    pub profile_count: Option<u8>,
    #[serde(rename = "macroUpdateStrategy", default)]
    pub macro_update_strategy: Option<String>,
    #[serde(rename = "layoutSymbol", default)]
    pub layout_symbol: Option<String>,
}

/// One named command table recovered from the vendor bundle.
#[derive(Debug, Clone, Deserialize)]
pub struct CommandTable {
    pub object: String,
    pub source: String,
    pub line: usize,
    pub entries: std::collections::BTreeMap<String, u16>,
}

impl CommandTable {
    /// Resolve a command name (`GET_KEY`, `SET_MACRO`, ...) to its opcode.
    pub fn opcode(&self, name: &str) -> Option<u16> {
        self.entries.get(name).copied()
    }
}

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
    /// Family resolved from the vendor's factory chain when the description
    /// names no stack. Filled by [`Registry::embedded`], never by serde.
    #[serde(skip)]
    pub family_hint: Option<Family>,
    /// `high` when the resolution is a direct module match, `medium` when it
    /// came from the base-class chain.
    #[serde(skip)]
    pub family_confidence: Option<String>,
}

impl Device {
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or("<unnamed>")
    }

    pub fn family(&self) -> Family {
        self.family_hint
            .unwrap_or_else(|| Family::classify(self.vendor_id, self.description.as_deref().unwrap_or("")))
    }
}

/// Read the factory-chain mapping produced by `re/tools`/`unknown-mapping`:
/// `(registry index, family, confidence)` for every record whose description
/// names no stack. Indices are positional, exactly as published.
fn unknown_family_overrides() -> Vec<(usize, Family, Option<String>)> {
    let raw: serde_json::Value =
        serde_json::from_str(UNKNOWN_FAMILY_JSON).expect("embedded mapping must parse");
    let mut out = Vec::new();
    let Some(records) = raw.get("records").and_then(|r| r.as_array()) else {
        return out;
    };
    for rec in records {
        let index = rec.get("registryIndex").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let res = rec.get("resolution");
        let name = res
            .and_then(|r| r.get("family"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let family = match name {
            "yc500" => Family::RoyuanYc500,
            "gen2" => Family::RoyuanGen2,
            "ch585" => Family::RoyuanCh585,
            "qmk" => Family::QmkVia,
            "ruilianwei" => Family::Ruilianwei,
            "oem-sdk" => Family::OemSdk,
            _ => continue,
        };
        let confidence = res
            .and_then(|r| r.get("confidence"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        out.push((index, family, confidence));
    }
    out
}

/// The whole registry, parsed once.
pub struct Registry {
    devices: Vec<Device>,
}

impl Registry {
    pub fn embedded() -> Self {
        let mut devices: Vec<Device> =
            serde_json::from_str(REGISTRY_JSON).expect("embedded registry must parse");
        for (index, family, confidence) in unknown_family_overrides() {
            if let Some(device) = devices.get_mut(index) {
                if device.family() == Family::Unknown {
                    device.family_hint = Some(family);
                    device.family_confidence = confidence;
                }
            }
        }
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

    /// Per-model capability data, same order as the registry.
    pub fn models(&self) -> Vec<ModelConfig> {
        serde_json::from_str(MODELS_JSON).expect("embedded model config must parse")
    }

    /// Capabilities for one USB ID pair, if the vendor published them.
    pub fn model_configs(&self, vendor_id: u16, product_id: u16) -> Vec<ModelConfig> {
        self.models()
            .into_iter()
            .filter(|m| m.vendor_id == vendor_id && m.product_id == product_id)
            .collect()
    }

    /// Every named command table recovered from the vendor bundles.
    pub fn command_tables(&self) -> Vec<CommandTable> {
        serde_json::from_str(OPCODES_JSON).expect("embedded command tables must parse")
    }

    /// Look an opcode up by command name across all tables.
    pub fn opcode_of(&self, name: &str) -> Option<(String, u16)> {
        self.command_tables()
            .into_iter()
            .find_map(|t| t.opcode(name).map(|v| (t.object, v)))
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
