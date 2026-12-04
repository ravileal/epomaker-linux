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
/// The fourteen capabilities the catalogue never carried, one record per
/// catalogue row, each value with its vendor source and a confidence.
const CAPABILITIES_JSON: &str = include_str!("../data/capabilities.json");
const OPCODES_JSON: &str = include_str!("../data/opcodes.json");
/// Every outermost device record the vendor bundle publishes, with its source
/// line — evidence that a catalogue row really exists in the vendor source.
#[cfg(test)]
const VENDOR_RECORDS_JSON: &str = include_str!("../data/vendor-records.json");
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
    /// LED layout handle the vendor app ships next to the key layout
    /// (`lightLayout` in the app record, e.g. `b` for the HE65 V2).
    #[serde(rename = "ledLayoutSymbol", default)]
    pub led_layout_symbol: Option<String>,
    /// Class name the desktop app (v4) uses when it differs from the short
    /// symbol the HUB bundle publishes, e.g. `Ry5088_MLCY_EPOMAKERHE65Pro`.
    #[serde(rename = "vendorConfigClass", default)]
    pub vendor_config_class: Option<String>,
    /// Named command table the record's class chain resolves to, when known.
    #[serde(rename = "opcodeTable", default)]
    pub opcode_table: Option<String>,
}

/// How much a capability value can be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// A per-model record the vendor ships (HUB record, desktop-app DB row or
    /// the catalogue prose for that exact model).
    VendorRecord,
    /// Only the config class the record instantiates says so; every model of
    /// that class inherits the value.
    ClassInference,
    /// Nothing on disk answers it.
    Unknown,
}

/// One capability value together with the vendor source it came from.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Capability<T> {
    pub value: T,
    pub source: String,
    pub confidence: Confidence,
}

impl<T> Capability<T> {
    /// Whether the value is backed by a source at all.
    pub fn is_known(&self) -> bool {
        self.confidence != Confidence::Unknown
    }
}

/// Panel the board carries (OLED or TFT), with its pixel size when the vendor
/// publishes one.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Screen {
    /// `oled` / `tft`, or `declared` when only the prose names a screen.
    pub kind: String,
    #[serde(default)]
    pub width: Option<u16>,
    #[serde(default)]
    pub height: Option<u16>,
    #[serde(default)]
    pub switch_language: Option<bool>,
}

/// Bluetooth radio. `profiles` is the number of host slots the prose states
/// (e.g. 5 for `BT ×5`), not something the class flags.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Bluetooth {
    #[serde(default)]
    pub band: Option<String>,
    #[serde(default)]
    pub profiles: Option<u8>,
}

/// Rapid-trigger surface of a magnetic board. `sublift` is true only when the
/// vendor record carries separate fire-press and fire-lift ranges.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RapidTrigger {
    pub supported: bool,
    #[serde(default)]
    pub sublift: Option<bool>,
    #[serde(default)]
    pub press_range_mm: Option<[f32; 2]>,
    #[serde(default)]
    pub lift_range_mm: Option<[f32; 2]>,
    #[serde(default)]
    pub step_mm: Option<f32>,
}

/// Mouse sensor and the DPI ceiling the config class declares.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Sensor {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub max_dpi: Option<u32>,
}

/// Hot-swap socket and the switch types the vendor lists for the board.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HotSwap {
    pub replaceable: bool,
    #[serde(default)]
    pub switch_types: Vec<String>,
}

/// The fourteen capabilities the catalogue did not model, per catalogue row.
///
/// Serialised from `data/capabilities.json`; every field is a
/// [`Capability`] so a consumer can tell a vendor fact from a class inference
/// from a hole, and cite the source it came from.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelCapabilities {
    #[serde(rename = "vendorId")]
    pub vendor_id: u16,
    #[serde(rename = "productId")]
    pub product_id: u16,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(rename = "configClass", default)]
    pub config_class: Option<String>,
    #[serde(default)]
    pub family: Option<String>,
    /// Keymap layer count (distinct from `profileCount`, the onboard profiles).
    pub layers: Capability<Option<u8>>,
    pub screen: Capability<Option<Screen>>,
    /// Per-key RGB matrix size in LEDs. Always unknown: the vendor stores a
    /// layout symbol, never a count.
    #[serde(rename = "rgb_matrix_size")]
    pub rgb_matrix_size: Capability<Option<u16>>,
    /// Whether the lighting is per-key (`true`) or single-zone (`false`).
    #[serde(rename = "rgb_per_key")]
    pub rgb_per_key: Capability<Option<bool>>,
    pub knob: Capability<Option<bool>>,
    pub bluetooth: Capability<Option<Bluetooth>>,
    pub battery: Capability<Option<bool>>,
    pub dongle: Capability<Option<bool>>,
    #[serde(rename = "rapid_trigger")]
    pub rapid_trigger: Capability<Option<RapidTrigger>>,
    #[serde(rename = "macro_count")]
    pub macro_count: Capability<Option<u16>>,
    /// `6kro_toggle` on the Ruilianwei boards, which expose the only NKRO
    /// control in the bundle.
    pub nkro: Capability<Option<String>>,
    #[serde(rename = "polling_hz")]
    pub polling_hz: Capability<Option<Vec<u16>>>,
    pub sensor: Capability<Option<Sensor>>,
    #[serde(rename = "display_language")]
    pub display_language: Capability<Option<bool>>,
    #[serde(rename = "hot_swap")]
    pub hot_swap: Capability<Option<HotSwap>>,
}

impl ModelCapabilities {
    /// The fourteen capability names in a stable order, with whether each one
    /// has a value with a source behind it.
    pub fn field_status(&self) -> Vec<(&'static str, bool)> {
        vec![
            ("layers", self.layers.is_known()),
            ("screen", self.screen.is_known()),
            ("rgb_matrix_size", self.rgb_matrix_size.is_known()),
            ("knob", self.knob.is_known()),
            ("bluetooth", self.bluetooth.is_known()),
            ("battery", self.battery.is_known()),
            ("dongle", self.dongle.is_known()),
            ("rapid_trigger", self.rapid_trigger.is_known()),
            ("macro_count", self.macro_count.is_known()),
            ("nkro", self.nkro.is_known()),
            ("polling_hz", self.polling_hz.is_known()),
            ("sensor", self.sensor.is_known()),
            ("display_language", self.display_language.is_known()),
            ("hot_swap", self.hot_swap.is_known()),
        ]
    }
}

/// Shape of `data/capabilities.json`: provenance header plus the records.
#[derive(Debug, Clone, Deserialize)]
struct CapabilityFile {
    records: Vec<ModelCapabilities>,
}

/// One named command table recovered from the vendor bundle.
#[derive(Debug, Clone, Deserialize)]
pub struct CommandTable {
    pub object: String,
    pub source: String,
    pub line: usize,
    /// Protocol family this table belongs to (`yc500` / `gen2`). `None` for the
    /// named tables recovered from the HUB bundle, which are not family-scoped.
    #[serde(default)]
    pub family: Option<String>,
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
    /// Pan1080 mouse stack (`CommonMsPan1080`): 71 catalogue rows across
    /// `pan1080`/`pan1076` and four unnamed mice. Codec:
    /// `crates/pan1080-codec`. Not a keyboard family and not on the
    /// reversible write path.
    Pan1080,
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
    /// Config classes whose vendor class chain ships the gen2/`rongyuan-v1`
    /// opcode table, so a record carrying one is gen2 regardless of its prose
    /// description.
    ///
    /// * `ZE` — the HUB class of the HE65 V2 (`ZE -> NE -> DE`), whose settings
    ///   module (`yx`) carries the same `FEA_CMD_*` numbers as the app's `ct`.
    /// * `Ry5088_MLCY_EPOMAKERHE65Pro` — the app v4 class, which extends `ct`
    ///   directly and only supplies key matrices.
    pub const GEN2_CONFIG_CLASSES: &'static [&'static str] = &["ZE", "Ry5088_MLCY_EPOMAKERHE65Pro"];

    /// Device ids (`productNum`, the value the board returns in the `0x8F`
    /// identity reply) whose vendor record is gen2: the G84 HE answers 2959
    /// and the HE65 V2 answers `0x0D59` = 3417. The G84 HE rides the same
    /// `kD -> NE -> DE` chain as the HE65 V2's `ZE` and therefore the same
    /// `FEA_CMD_*` numbers, so its vendor record — not its prose description —
    /// decides the family.
    pub const GEN2_DEVICE_IDS: &'static [u32] = &[2959, 3417];

    /// Classify from the whole vendor record: an explicit device id or a
    /// config class whose opcode table is the gen2 one is the authority; only
    /// records without either fall back to the Chinese description.
    pub fn classify_record(
        vendor_id: u16,
        description: &str,
        config_class: Option<&str>,
        product_num: Option<u32>,
    ) -> Family {
        if let Some(class) = config_class {
            if Self::GEN2_CONFIG_CLASSES
                .iter()
                .any(|known| known.eq_ignore_ascii_case(class))
            {
                return Family::RoyuanGen2;
            }
        }
        if let Some(id) = product_num {
            if Self::GEN2_DEVICE_IDS.contains(&id) {
                return Family::RoyuanGen2;
            }
        }
        Self::classify(vendor_id, description)
    }

    /// Family named by the vendor's `protoFamily` field, when it names one.
    ///
    /// A classe que fala o protocolo, não o nome do modelo: existem teclados
    /// `ry5088_*_pan1080_*` cuja `protoFamily` é ROYUAN. Só a classe
    /// `pan1080.mouse (...)` vira [`Family::Pan1080`].
    pub fn classify_proto_family(proto_family: &str) -> Option<Family> {
        let proto = proto_family.trim().to_ascii_lowercase();
        if proto.starts_with("pan1080.mouse") {
            return Some(Family::Pan1080);
        }
        None
    }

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

/// Keymap layer targets the vendor publishes per operating system (`fn_sys_layer`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct FnSysLayer {
    #[serde(default)]
    pub win: Option<u8>,
    #[serde(default)]
    pub mac: Option<u8>,
    #[serde(default)]
    pub ios: Option<u8>,
}

/// Deadzone range a magnetic board declares, in millimetres.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Deadzone {
    #[serde(default)]
    pub min: Option<f32>,
    #[serde(default)]
    pub max: Option<f32>,
    #[serde(default)]
    pub step: Option<f32>,
    #[serde(default, rename = "default")]
    pub default_mm: Option<f32>,
}

/// Screen mode and the switchable layers the vendor lists for it.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ScreenModes {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub layers: Option<Vec<String>>,
}

/// Factory brightness and speed of the main and side lighting.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct DefaultLightValues {
    #[serde(default, rename = "lightSpeed")]
    pub light_speed: Option<u8>,
    #[serde(default, rename = "lightBright")]
    pub light_bright: Option<u8>,
    #[serde(default, rename = "sideLightSpeed")]
    pub side_light_speed: Option<u8>,
    #[serde(default, rename = "sideLightBright")]
    pub side_light_bright: Option<u8>,
}

/// DPI stage count and range a mouse declares (`delt` is the step).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Dpi {
    #[serde(default)]
    pub count: Option<u16>,
    #[serde(default)]
    pub max: Option<f32>,
    #[serde(default)]
    pub min: Option<f32>,
    #[serde(default, rename = "delt")]
    pub step: Option<f32>,
}

/// One sleep threshold, in seconds.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SleepRange {
    #[serde(default)]
    pub min: Option<u32>,
    #[serde(default)]
    pub max: Option<u32>,
    #[serde(default, rename = "default")]
    pub default_seconds: Option<u32>,
}

/// Light-sleep and deep-sleep thresholds for one radio.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SleepProfile {
    #[serde(default)]
    pub sleep: Option<SleepRange>,
    #[serde(default)]
    pub deep: Option<SleepRange>,
}

/// Sleep thresholds for the 2.4G and Bluetooth radios.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SleepTimers {
    #[serde(default, rename = "sleep24")]
    pub sleep_24: Option<SleepProfile>,
    #[serde(default, rename = "sleepBT")]
    pub sleep_bt: Option<SleepProfile>,
}

/// Where one vendor row came from in the vendor bundle.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct VendorSource {
    /// Bundle file the row was read from, with its byte offset.
    #[serde(default)]
    pub src: Option<String>,
    #[serde(default)]
    pub line: Option<usize>,
    #[serde(default)]
    pub byte: Option<u64>,
    /// Vendor array (`x5`, `N7`, ...) the row belongs to.
    #[serde(default)]
    pub array: Option<String>,
    /// Protocol chunk the vendor router loads for the model.
    #[serde(default, rename = "protoChunk")]
    pub proto_chunk: Option<String>,
    /// Family chunk the vendor router loads for the model.
    #[serde(default, rename = "familyChunk")]
    pub family_chunk: Option<String>,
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
    /// `protoFamily` from the vendor table: the class that actually speaks the
    /// wire protocol (`pan1080.mouse (CommonMsPan1080)`). The description is
    /// empty for 1.285 of the 1.342 rows, so this field is the family signal
    /// the vendor rows carry even when their prose says nothing.
    #[serde(default, rename = "protoFamily")]
    pub proto_family: Option<String>,
    #[serde(default, rename = "configClass")]
    pub config_class: Option<String>,
    #[serde(default, rename = "wirelessVid")]
    pub wireless_vendor_id: Option<u16>,
    #[serde(default, rename = "wirelessPid")]
    pub wireless_product_id: Option<u16>,
    /// `productNum` in the HUB record: the vendor device id the configurator
    /// matches against the `0x8F` identity reply. The USB pair alone is not
    /// unique — five vendor models share `0x3151:0x5030`.
    #[serde(default, rename = "productNum")]
    pub product_num: Option<u32>,
    /// Vendor device class: `keyboard`, `mouse` or `dongle`.
    #[serde(default, rename = "deviceType")]
    pub device_type: Option<String>,
    /// FN layer index the vendor assigns to the board.
    #[serde(default, rename = "fnLayer")]
    pub fn_layer: Option<u8>,
    /// FN layer each OS uses (`fn_sys_layer` in the vendor table).
    #[serde(default, rename = "fnSysLayer")]
    pub fn_sys_layer: Option<FnSysLayer>,
    /// Deadzone range the vendor declares for a magnetic board.
    #[serde(default)]
    pub deadzone: Option<Deadzone>,
    /// Keys the knob drives, as the vendor lists them.
    #[serde(default, rename = "knobKeys")]
    pub knob_keys: Option<Vec<String>>,
    /// Screen mode and switchable layers (`screen.mod` in the vendor table).
    #[serde(default, rename = "screenModes")]
    pub screen_modes: Option<ScreenModes>,
    /// Lighting layout handle the vendor app loads for the board.
    #[serde(default, rename = "rgbLayout")]
    pub rgb_layout: Option<String>,
    /// Factory brightness and speed of the main and side lighting.
    #[serde(default, rename = "defaultLightValues")]
    pub default_light_values: Option<DefaultLightValues>,
    /// DPI stages and range a mouse declares.
    #[serde(default)]
    pub dpi: Option<Dpi>,
    /// Mouse layout class the vendor app binds to the model.
    #[serde(default, rename = "mouseLayout")]
    pub mouse_layout: Option<String>,
    /// 2.4G and Bluetooth sleep thresholds.
    #[serde(default, rename = "sleepTimers")]
    pub sleep_timers: Option<SleepTimers>,
    /// Debounce time in milliseconds the vendor declares.
    #[serde(default)]
    pub debounce: Option<u16>,
    /// Keyboard language code the vendor ships for the board.
    #[serde(default, rename = "keyboardLanguage")]
    pub keyboard_language: Option<String>,
    /// Chip feature flags (`isYC3123`, `isRY6602`, ...) the vendor sets.
    #[serde(default, rename = "chipFlags")]
    pub chip_flags: Option<Vec<String>>,
    /// Whether the vendor links this board's lighting to the system.
    #[serde(default, rename = "lightSync")]
    pub light_sync: Option<bool>,
    /// Provenance of a vendor-table row; `None` for the curated catalogue rows.
    #[serde(default, rename = "vendorSource")]
    pub vendor_source: Option<VendorSource>,
    /// `displayName` from the desktop app record, when it differs from `name`.
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
    /// Config class as named by the desktop app, when it differs from the
    /// short symbol in `configClass`.
    #[serde(default, rename = "vendorConfigClass")]
    pub vendor_config_class: Option<String>,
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
        let resolved = Family::classify_record(
            self.vendor_id,
            self.description.as_deref().unwrap_or(""),
            self.config_class.as_deref(),
            self.product_num,
        );
        if resolved == Family::Unknown {
            if let Some(family) = self
                .proto_family
                .as_deref()
                .and_then(Family::classify_proto_family)
            {
                return family;
            }
        }
        // The factory-chain hint only fills records the description could not
        // resolve; it never overrides a device id or a gen2 config class.
        if resolved == Family::Unknown {
            self.family_hint.unwrap_or(Family::Unknown)
        } else {
            resolved
        }
    }
}

/// Read the factory-chain mapping produced by `re/tools`/`unknown-mapping`:
/// `(vendorId, productId, name, family, confidence)` for every record whose
/// description names no stack. The identity is the key; `registryIndex` may
/// exist in the file but is deliberately ignored, because array positions move
/// whenever the extractor gains or loses a row.
fn unknown_family_overrides() -> Vec<(u16, u16, Option<String>, Family, Option<String>)> {
    let raw: serde_json::Value =
        serde_json::from_str(UNKNOWN_FAMILY_JSON).expect("embedded mapping must parse");
    let mut out = Vec::new();
    let Some(records) = raw.get("records").and_then(|r| r.as_array()) else {
        return out;
    };
    for rec in records {
        let (Some(vendor_id), Some(product_id)) = (
            rec.get("vendorId").and_then(|v| v.as_u64()),
            rec.get("productId").and_then(|v| v.as_u64()),
        ) else {
            continue;
        };
        let rec_name = rec.get("name").and_then(|v| v.as_str()).map(str::to_string);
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
        out.push((
            vendor_id as u16,
            product_id as u16,
            rec_name,
            family,
            confidence,
        ));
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
        for (vendor_id, product_id, name, family, confidence) in unknown_family_overrides() {
            if let Some(device) = devices.iter_mut().find(|d| {
                d.vendor_id == vendor_id
                    && d.product_id == product_id
                    && d.name.as_deref() == name.as_deref()
            }) {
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

    /// The record that matches the USB pair *and* the device id the board
    /// reports in the `0x8F` identity reply.
    ///
    /// The vendor configurator identifies a board by `productNum` alone
    /// (`a.find(e => e.productNum === deviceID)`) because a 2.4G dongle
    /// enumerates under a receiver PID shared by several models. So when the
    /// pair has no exact match, fall back to the device id anywhere in the
    /// same vendor's catalogue.
    pub fn by_device_id(&self, vendor_id: u16, product_id: u16, device_id: u32) -> Option<&Device> {
        self.by_usb_ids(vendor_id, product_id)
            .into_iter()
            .find(|d| d.product_num == Some(device_id))
            .or_else(|| {
                self.devices
                    .iter()
                    .find(|d| d.vendor_id == vendor_id && d.product_num == Some(device_id))
            })
    }

    /// Resolve a plugged-in board to one record.
    ///
    /// With a `device_id` the match is exact (see [`Self::by_device_id`]).
    /// Without one, the USB pair is accepted only when every candidate agrees
    /// on the family — otherwise the answer is `None`, because guessing between
    /// e.g. the HE65 V2 (gen2) and the G84 HE (yc500) would pick the wrong
    /// opcode table.
    pub fn resolve(
        &self,
        vendor_id: u16,
        product_id: u16,
        device_id: Option<u32>,
    ) -> Option<&Device> {
        if let Some(id) = device_id {
            return self.by_device_id(vendor_id, product_id, id);
        }
        let candidates = self.by_usb_ids(vendor_id, product_id);
        let first = *candidates.first()?;
        let family = first.family();
        if candidates.iter().all(|d| d.family() == family) {
            Some(first)
        } else {
            None
        }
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

    /// The fourteen per-model capabilities, one record per catalogue row and in
    /// the same order as [`Self::devices`].
    pub fn capabilities(&self) -> Vec<ModelCapabilities> {
        serde_json::from_str::<CapabilityFile>(CAPABILITIES_JSON)
            .expect("embedded capabilities must parse")
            .records
    }

    /// Capabilities for one exact catalogue row. The identity is
    /// `(vendorId, productId, name)` because a USB pair alone is shared by
    /// several models (five boards answer `3151:5030`).
    pub fn capabilities_for(
        &self,
        vendor_id: u16,
        product_id: u16,
        name: Option<&str>,
    ) -> Option<ModelCapabilities> {
        self.capabilities().into_iter().find(|c| {
            c.vendor_id == vendor_id && c.product_id == product_id && c.name.as_deref() == name
        })
    }

    /// Capabilities for one USB ID pair, direct or through a receiver.
    pub fn capabilities_for_usb(&self, vendor_id: u16, product_id: u16) -> Vec<ModelCapabilities> {
        self.capabilities()
            .into_iter()
            .filter(|c| c.vendor_id == vendor_id && c.product_id == product_id)
            .collect()
    }

    /// One row's capabilities, resolved the same way [`Self::resolve`] resolves
    /// the device itself: by device id when given, then by USB pair.
    pub fn capabilities_of(&self, device: &Device) -> Option<ModelCapabilities> {
        self.capabilities_for(device.vendor_id, device.product_id, device.name.as_deref())
    }

    /// How many of the 59 rows have each capability backed by a source.
    /// Returns `(field name, rows with a value, rows still unknown)`.
    pub fn capability_counts(&self) -> Vec<(&'static str, usize, usize)> {
        let caps = self.capabilities();
        let mut out: Vec<(&'static str, usize, usize)> = caps
            .first()
            .map(|c| {
                c.field_status()
                    .into_iter()
                    .map(|(name, _)| (name, 0usize, 0usize))
                    .collect()
            })
            .unwrap_or_default();
        for c in &caps {
            for (slot, (_, known)) in out.iter_mut().zip(c.field_status()) {
                if known {
                    slot.1 += 1;
                } else {
                    slot.2 += 1;
                }
            }
        }
        out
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

    /// The family-scoped command table (`yc500` / `gen2`), the one that tells
    /// the driver which number means what on this board.
    pub fn command_table_for(&self, family: Family) -> Option<CommandTable> {
        let name = match family {
            Family::RoyuanYc500 => "yc500",
            Family::RoyuanGen2 => "gen2",
            _ => return None,
        };
        self.command_tables()
            .into_iter()
            .find(|t| t.family.as_deref() == Some(name))
    }

    /// Command name → opcode for one family, empty when the family has no
    /// table (only the two ROYUAN keyboard stacks do).
    pub fn opcodes_for(&self, family: Family) -> std::collections::BTreeMap<String, u16> {
        self.command_table_for(family)
            .map(|t| t.entries)
            .unwrap_or_default()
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

    /// The curated catalogue rows, i.e. everything that is not a raw vendor row.
    fn legacy_devices(reg: &Registry) -> Vec<&Device> {
        reg.devices()
            .iter()
            .filter(|d| d.vendor_source.is_none())
            .collect()
    }

    #[test]
    fn embedded_registry_parses_and_is_not_empty() {
        let reg = Registry::embedded();
        // The curated catalogue keeps its 59 rows; the vendor table adds the
        // 1283 models the official app knows, one row each.
        assert_eq!(legacy_devices(&reg).len(), 59);
        assert_eq!(
            reg.devices()
                .iter()
                .filter(|d| d.vendor_source.is_some())
                .count(),
            1283
        );
        assert_eq!(reg.len(), 1342);
    }

    #[test]
    fn every_record_has_a_usb_id() {
        for d in Registry::embedded().devices() {
            assert!(d.vendor_id != 0, "record without vendor id: {d:?}");
        }
    }

    #[test]
    fn royuan_v1_description_classifies_as_yc500() {
        let f = Family::classify(
            0x3151,
            "EPOMAKER HE108，108 键 full-size 磁轴键盘（容园 v1 协议）",
        );
        assert_eq!(f, Family::RoyuanYc500);
    }

    #[test]
    fn qmk_description_classifies_as_via() {
        let f = Family::classify(13357, "Epomaker Luma84 84 键 75% QMK/VIA 键盘");
        assert_eq!(f, Family::QmkVia);
    }

    /// The vendor record is the authority: a gen2 config class wins over prose
    /// that would otherwise name the yc500 stack, and so does the device id.
    #[test]
    fn a_gen2_config_class_or_device_id_beats_the_description() {
        assert_eq!(
            Family::classify_record(
                0x3151,
                "EPOMAKER HE108，108 键 full-size 磁轴键盘（容园 v1 协议）",
                Some("ZE"),
                None,
            ),
            Family::RoyuanGen2
        );
        assert_eq!(
            Family::classify_record(0x3151, "容园 v1 协议", None, Some(3417)),
            Family::RoyuanGen2
        );
        assert_eq!(
            Family::classify_record(0x3151, "容园 v1 协议", Some("ME"), Some(3223)),
            Family::RoyuanYc500
        );
    }

    /// 3151:5030 is shared by five vendor models, so the USB pair alone is not
    /// an identity. The device id from the 0x8F reply (3417) picks the HE65 V2
    /// on both the wired and the wireless id, and it must come out gen2.
    #[test]
    fn he65_v2_resolves_to_gen2_on_the_wired_and_wireless_ids() {
        let reg = Registry::embedded();
        for (vid, pid) in [(0x3151u16, 0x5030u16), (0x3151, 0x5038)] {
            let device = reg
                .resolve(vid, pid, Some(3417))
                .unwrap_or_else(|| panic!("HE65 V2 ausente em {vid:04x}:{pid:04x}"));
            assert_eq!(device.label(), "EPOMAKER HE65 V2 TMR");
            assert_eq!(device.family(), Family::RoyuanGen2);
            assert_eq!(device.config_class.as_deref(), Some("ZE"));
            assert_eq!(
                device.vendor_config_class.as_deref(),
                Some("Ry5088_MLCY_EPOMAKERHE65Pro")
            );
            assert_eq!(device.product_num, Some(3417));
        }
        // Without the identity reply the PID is ambiguous (five models, two
        // families) and the registry refuses to guess.
        assert!(reg.resolve(0x3151, 0x5030, None).is_none());
    }

    /// The numbers the driver sends, straight from the registry, per family.
    #[test]
    fn he65_v2_reports_the_gen2_side_of_the_opcode_split() {
        let reg = Registry::embedded();
        let gen2 = reg.opcodes_for(Family::RoyuanGen2);
        let yc500 = reg.opcodes_for(Family::RoyuanYc500);
        let split = [
            ("FEA_CMD_SET_KEYMATRIX", 0x09u16, 0x0Au16),
            ("FEA_CMD_SET_KBOPTION", 0x06, 0x09),
            ("FEA_CMD_SET_DEBOUNCE", 0x11, 0x06),
            ("FEA_CMD_SET_SLEEPTIME", 0x12, 0x11),
            ("FEA_CMD_SET_PROFILE", 0x05, 0x04),
            ("FEA_CMD_SET_MACRO", 0x16, 0x0B),
            ("FEA_CMD_SET_RESERT", 0x02, 0x01),
        ];
        for (name, on_yc500, on_gen2) in split {
            assert_eq!(yc500.get(name).copied(), Some(on_yc500), "{name} no yc500");
            assert_eq!(gen2.get(name).copied(), Some(on_gen2), "{name} no gen2");
        }
        let device = reg.resolve(0x3151, 0x5030, Some(3417)).expect("HE65 V2");
        assert_eq!(device.family(), Family::RoyuanGen2);
        assert_eq!(
            reg.opcodes_for(device.family())
                .get("FEA_CMD_SET_KEYMATRIX")
                .copied(),
            Some(0x0A)
        );
    }

    /// The HE65 V2 record carries the capabilities the vendor class chain
    /// declares, not the ones the old class-symbol confusion produced.
    #[test]
    fn he65_v2_model_config_matches_the_class_chain() {
        let reg = Registry::embedded();
        let configs = reg.model_configs(0x3151, 0x5030);
        let he65 = configs
            .iter()
            .find(|m| m.name.as_deref() == Some("EPOMAKER HE65 V2 TMR"))
            .expect("HE65 V2 no model-config");
        assert!(he65.magnetic_axis);
        assert_eq!(he65.profile_count, Some(4));
        assert!(!he65.sled, "ZE desliga o SLED");
        assert!(!he65.oled, "DE desliga o OLED");
        assert!(he65.knob);
        assert_eq!(he65.layout_symbol.as_deref(), Some("KT"));
        assert_eq!(he65.led_layout_symbol.as_deref(), Some("b"));
        assert_eq!(
            he65.vendor_config_class.as_deref(),
            Some("Ry5088_MLCY_EPOMAKERHE65Pro")
        );
        assert_eq!(he65.opcode_table.as_deref(), Some("gen2"));
    }

    /// G84 HE was the record that exposed the extractor bug (`config: kD`
    /// without `new`, so the parser read `ZE` from the next record).
    #[test]
    fn g84_he_config_class_matches_the_vendor_bundle() {
        let reg = Registry::embedded();
        let device = reg
            .by_device_id(0x3151, 0x5030, 2959)
            .expect("G84 HE no catálogo");
        assert_eq!(device.label(), "EPOMAKER G84 HE");
        assert_eq!(device.config_class.as_deref(), Some("kD"));
        // kD sits on the same NE -> DE chain as ZE, so it speaks the same
        // FEA_CMD table as the HE65 V2 (the app's `ct`, i.e. our gen2).
        assert_eq!(device.family(), Family::RoyuanGen2);
    }

    /// One vendor record as `parse_registry.py --vendor-index` dumps it: the
    /// outermost object the bundle publishes, with its source line.
    #[derive(Debug, serde::Deserialize)]
    struct VendorRecord {
        #[serde(rename = "vendorId")]
        vendor_id: u16,
        #[serde(rename = "productId")]
        product_id: u16,
        #[serde(default)]
        name: Option<String>,
        #[serde(rename = "configClass", default)]
        config_class: Option<String>,
        #[serde(rename = "productNum", default)]
        product_num: Option<u32>,
        #[serde(default)]
        line: usize,
    }

    fn vendor_records() -> Vec<VendorRecord> {
        serde_json::from_str(VENDOR_RECORDS_JSON).expect("vendor record index must parse")
    }

    /// Every catalogue row must be a record the vendor bundle really publishes,
    /// with the same config class and device id. A row whose `productId` was
    /// read from a neighbour's `wirelessForm` has no such record.
    #[test]
    fn every_catalogue_row_comes_from_a_vendor_record() {
        let vendor = vendor_records();
        let reg = Registry::embedded();
        for d in legacy_devices(&reg) {
            let matches: Vec<&VendorRecord> = vendor
                .iter()
                .filter(|v| {
                    v.vendor_id == d.vendor_id
                        && v.product_id == d.product_id
                        && v.name.as_deref() == d.name.as_deref()
                })
                .collect();
            assert!(
                !matches.is_empty(),
                "{} {:04x}:{:04x} não existe no bundle",
                d.label(),
                d.vendor_id,
                d.product_id
            );
            if let Some(class) = d.config_class.as_deref() {
                assert!(
                    matches
                        .iter()
                        .any(|v| v.config_class.as_deref() == Some(class)),
                    "{} {:04x}:{:04x} classe {class} não bate com o bundle",
                    d.label(),
                    d.vendor_id,
                    d.product_id
                );
            }
            if let Some(product_num) = d.product_num {
                assert!(
                    matches.iter().any(|v| v.product_num == Some(product_num)),
                    "{} {:04x}:{:04x} productNum {product_num} não bate com o bundle",
                    d.label(),
                    d.vendor_id,
                    d.product_id
                );
            }
        }
    }

    /// Two model names may share a `(vendorId, productId)` only when the vendor
    /// source repeats the pair itself (a 2.4G receiver PID shared by several
    /// boards). The check is direct: for every ambiguous pair the catalogue
    /// produces, the vendor index must carry each of those names at that pair.
    /// A parser-window duplicate fails here, because it names the next record
    /// while carrying the previous record's `wirelessForm` PID.
    #[test]
    fn duplicate_usb_pairs_are_repeated_by_the_vendor_source() {
        use std::collections::{BTreeMap, BTreeSet};
        let vendor = vendor_records();
        let reg = Registry::embedded();
        let mut names_by_pair: BTreeMap<(u16, u16), BTreeSet<String>> = BTreeMap::new();
        for d in legacy_devices(&reg) {
            names_by_pair
                .entry((d.vendor_id, d.product_id))
                .or_default()
                .insert(d.name.clone().unwrap_or_default());
        }
        let mut checked = 0;
        for ((vendor_id, product_id), names) in &names_by_pair {
            if names.len() < 2 {
                continue;
            }
            for name in names {
                let source = vendor.iter().find(|v| {
                    v.vendor_id == *vendor_id
                        && v.product_id == *product_id
                        && v.name.as_deref() == Some(name.as_str())
                });
                match source {
                    Some(record) => assert!(
                        record.line > 0,
                        "{name} {:04x}:{:04x} sem linha de origem no índice",
                        vendor_id,
                        product_id
                    ),
                    None => panic!(
                        "duplicata sem fonte: {name} {vendor_id:04x}:{product_id:04x} \
                         não existe no bundle"
                    ),
                }
            }
            checked += 1;
        }
        assert!(checked >= 1, "nenhum par compartilhado para conferir");
    }

    /// The capability table must cover every catalogue row exactly once — the
    /// whole point is that the 59 rows gain fields without moving or splitting.
    #[test]
    fn capabilities_cover_every_catalogue_row_exactly_once() {
        use std::collections::BTreeSet;
        let reg = Registry::embedded();
        let legacy = legacy_devices(&reg);
        let caps = reg.capabilities();
        assert_eq!(
            caps.len(),
            legacy.len(),
            "capabilities: {} linhas, catálogo curado: {}",
            caps.len(),
            legacy.len()
        );
        let mut seen = BTreeSet::new();
        for c in &caps {
            assert!(
                seen.insert((
                    c.vendor_id,
                    c.product_id,
                    c.name.clone().unwrap_or_default()
                )),
                "linha de capacidade duplicada: {:?}",
                c.name
            );
        }
        for d in legacy {
            let c = reg
                .capabilities_of(d)
                .unwrap_or_else(|| panic!("{} sem ficha de capacidades", d.label()));
            assert_eq!(c.config_class.as_deref(), d.config_class.as_deref());
        }
    }

    /// Every row that carries a device id still resolves through it, so adding
    /// the capability table did not disturb device resolution.
    #[test]
    fn every_row_with_a_device_id_still_resolves() {
        let reg = Registry::embedded();
        let mut checked = 0;
        for d in legacy_devices(&reg) {
            // Every row stays reachable through its USB pair.
            assert!(
                reg.by_usb_ids(d.vendor_id, d.product_id)
                    .iter()
                    .any(|c| c.name == d.name && c.product_num == d.product_num),
                "{} sumiu do par USB",
                d.label()
            );
            let Some(id) = d.product_num else { continue };
            let resolved = reg
                .resolve(d.vendor_id, d.product_id, Some(id))
                .unwrap_or_else(|| panic!("{} ({id}) não resolve", d.label()));
            assert_eq!(resolved.name, d.name);
            checked += 1;
        }
        // 39 of the 59 rows carry a productNum; the rest are identified by USB
        // pair only and are covered by the check above.
        assert!(
            checked >= 39,
            "só {checked} linhas resolvidas por device id"
        );
    }

    /// The new fields must actually reach a caller: the HE65 V2 is the row whose
    /// vendor surface is verified end to end.
    #[test]
    fn he65_v2_exposes_the_new_capability_fields() {
        let reg = Registry::embedded();
        let c = reg
            .capabilities_for(0x3151, 0x5030, Some("EPOMAKER HE65 V2 TMR"))
            .expect("HE65 V2 sem ficha de capacidades");
        assert_eq!(c.layers.value, Some(4));
        assert_eq!(c.layers.confidence, Confidence::VendorRecord);
        assert_eq!(c.knob.value, Some(true));
        assert_eq!(c.knob.confidence, Confidence::VendorRecord);
        assert_eq!(c.macro_count.value, Some(15));
        assert_eq!(c.dongle.value, Some(true));
        let polling = c.polling_hz.value.clone().expect("polling da ZE");
        assert!(polling.contains(&8000) && polling.contains(&125));
        let rt = c.rapid_trigger.value.clone().expect("RT da ZE");
        assert!(rt.supported);
        assert_eq!(rt.press_range_mm, Some([0.1, 3.3]));
        let swap = c.hot_swap.value.clone().expect("hot-swap do app DB");
        assert!(swap.replaceable);
        assert!(swap.switch_types.iter().any(|s| s == "磁玉"));
        assert!(c.screen.value.is_none());
        assert_eq!(c.screen.confidence, Confidence::Unknown);
    }

    /// A class-level value must be marked as such, not passed off as a per-model
    /// vendor record: the G84 HE inherits the NE chain (its `kD` class body is
    /// not in the HUB chunk) but has its own app record for layers.
    #[test]
    fn g84_he_mixes_vendor_record_and_class_inference() {
        let reg = Registry::embedded();
        let c = reg
            .capabilities_for(0x3151, 0x5030, Some("EPOMAKER G84 HE"))
            .expect("G84 HE sem ficha");
        assert_eq!(c.layers.value, Some(4));
        assert_eq!(c.layers.confidence, Confidence::VendorRecord);
        assert_eq!(c.macro_count.confidence, Confidence::ClassInference);
        assert!(c
            .polling_hz
            .value
            .as_ref()
            .is_some_and(|p| p.contains(&8000)));
        assert!(c.rapid_trigger.value.as_ref().is_some_and(|r| r.supported));
    }

    /// The holes must stay holes. Per-key RGB matrix size has no source on disk
    /// and layer count only exists for the 12 app-DB rows.
    #[test]
    fn unknown_capabilities_are_marked_unknown() {
        let reg = Registry::embedded();
        let caps = reg.capabilities();
        assert!(caps.iter().all(|c| !c.rgb_matrix_size.is_known()));
        let counts = reg.capability_counts();
        let count = |f: &str| {
            counts
                .iter()
                .find(|(name, _, _)| *name == f)
                .map(|(_, known, unknown)| (*known, *unknown))
                .unwrap_or_else(|| panic!("campo {f} ausente"))
        };
        assert_eq!(count("layers"), (12, 47));
        assert_eq!(count("rgb_matrix_size"), (0, 59));
        assert_eq!(count("knob"), (15, 44));
        assert_eq!(count("bluetooth"), (3, 56));
        assert_eq!(count("nkro"), (4, 55));
        assert_eq!(count("polling_hz"), (26, 33));
        assert_eq!(count("sensor"), (16, 43));
        assert_eq!(counts.len(), 14, "as 14 capacidades");
    }

    /// Spot checks across the four stacks: a CH585 mouse sensor, a QMK board's
    /// macro count and a Ruilianwei NKRO toggle.
    #[test]
    fn capability_values_match_their_stacks() {
        let reg = Registry::embedded();
        let caps = reg.capabilities();
        let click = caps
            .iter()
            .find(|c| {
                c.name.as_deref() == Some("EPOMAKER Click")
                    && c.config_class.as_deref() == Some("Ek")
            })
            .expect("Click 8K");
        assert_eq!(
            click.sensor.value.as_ref().and_then(|s| s.model.as_deref()),
            Some("PAW3950")
        );
        let luma = caps
            .iter()
            .find(|c| c.name.as_deref() == Some("Epomaker Luma84"))
            .expect("Luma84");
        assert_eq!(luma.macro_count.value, Some(16));
        assert_eq!(luma.family.as_deref(), Some("QmkVia"));
        let he30 = caps
            .iter()
            .find(|c| c.name.as_deref() == Some("EPOMAKER HE30 PRO"))
            .expect("HE30 PRO");
        assert_eq!(he30.nkro.value.as_deref(), Some("6kro_toggle"));
        let luma100 = caps
            .iter()
            .find(|c| c.name.as_deref() == Some("Epomaker Luma100"))
            .expect("Luma100");
        assert_eq!(
            luma100.bluetooth.value.as_ref().and_then(|b| b.profiles),
            Some(5)
        );
    }
}
