//! `via-registry` — the vendor-published VIA definitions for the ten
//! QMK/VIA EPOMAKER / KiiBOOM boards.
//!
//! The ten boards need no protocol reverse engineering: they are stock QMK
//! with VIA enabled, and `via-codec` already speaks all 21 commands. What the
//! driver cannot guess is the board's own geometry — how many rows and columns
//! its matrix has, and which matrix slot every physical key sits on. That is
//! published by the vendor as a VIA JSON file, one per model, and this crate
//! embeds them.
//!
//! # Provenance
//!
//! Every file in `assets/` is byte-for-byte the JSON from the vendor's own zip,
//! linked from the model's VIA JSON article. `data/sources.json` records the
//! article, the archive URL and the HTTP status observed for each, including
//! the one candidate that was rejected (the post-October-2025 Galaxy100, whose
//! USB id `0x36b0:0x30d4` is not a catalog record).
//!
//! # The layer count is not in the file
//!
//! A VIA definition describes the matrix and the layout; it does not describe
//! how many dynamic layers the firmware has. VIA asks the keyboard with
//! `GET_LAYER_COUNT` (`0x11`) and sizes every transfer from the answer, which
//! is exactly what [`Definition::geometry`] sets up. [`layers`] therefore
//! returns `None` for all ten boards: the numbers come from the device, not
//! from a guess baked into the registry.
//!
//! # Example
//!
//! ```
//! use via_registry::{for_usb_id, layers};
//!
//! let board = for_usb_id(0x342d, 0xe4d2).expect("Luma84 is in the catalog");
//! let definition = board.parse().unwrap();
//! assert_eq!(definition.matrix().rows, 6);
//! assert_eq!(definition.matrix().cols, 16);
//! assert_eq!(layers("Luma84"), None); // read from the device with 0x11
//!
//! let geometry = definition.geometry(4).unwrap(); // 4 layers reported by the board
//! assert_eq!(geometry.bytes(), 4 * 6 * 16 * 2);
//! ```

#![forbid(unsafe_code)]

mod definition;

use std::sync::OnceLock;

use epomaker_registry::{Family, Registry};
use serde::Deserialize;

pub use definition::{Definition, Kind, KleItem, Matrix, Position, Problem, UsbId};

/// Every embedded definition, in catalog order.
pub struct DefinitionEntry {
    /// The model as the catalog names it.
    pub model: &'static str,
    /// The board's own name inside the JSON.
    pub definition_name: &'static str,
    pub vendor_id: u16,
    pub product_id: u16,
    /// Article that links the archive.
    pub article: &'static str,
    /// The archive the vendor publishes.
    pub archive: &'static str,
    /// File under `assets/`.
    pub asset: &'static str,
    /// The definition itself, embedded at compile time.
    pub json: &'static str,
}

impl DefinitionEntry {
    pub fn usb(&self) -> UsbId {
        UsbId {
            vendor_id: self.vendor_id,
            product_id: self.product_id,
        }
    }

    /// Parse this entry's JSON.
    pub fn parse(&self) -> Result<Definition, Problem> {
        Definition::parse(self.json)
    }
}

macro_rules! entry {
    ($model:literal, $definition_name:literal, $vid:literal, $pid:literal, $article:literal, $archive:literal, $asset:literal) => {
        DefinitionEntry {
            model: $model,
            definition_name: $definition_name,
            vendor_id: $vid,
            product_id: $pid,
            article: $article,
            archive: $archive,
            asset: $asset,
            json: include_str!(concat!("../assets/", $asset)),
        }
    };
}

static DEFINITIONS: &[DefinitionEntry] = &[
    entry!(
        "Galaxy100",
        "galaxy 100",
        0x342d,
        0xe489,
        "https://epomaker.com/blogs/via-json/epomaker-galaxy100-json",
        "https://epomaker.com/cdn/shop/files/epomaker_galaxy100_usb_json.zip",
        "galaxy100.json"
    ),
    entry!(
        "Split70",
        "Epomaker_Split70",
        0x342d,
        0xe491,
        "https://epomaker.com/blogs/via-json/epomaker-split70-json",
        "https://epomaker.com/cdn/shop/files/Epomaker_Split70.zip",
        "split70.json"
    ),
    entry!(
        "Split65",
        "EPOMAKER Split65",
        0x342d,
        0xe4c6,
        "https://epomaker.com/blogs/via-json/epomaker-split65-via-json-file",
        "https://epomaker.com/cdn/shop/files/EPOMAKER_Split65_json.zip",
        "split65.json"
    ),
    entry!(
        "Luma84",
        "Epomaker Luma84",
        0x342d,
        0xe4d2,
        "https://epomaker.com/blogs/via-json/epomaker-luma84-via-json",
        "https://epomaker.com/cdn/shop/files/Epomaker_Luma84_json.zip",
        "luma84.json"
    ),
    entry!(
        "Luma100",
        "Epomaker Luma100",
        0x342d,
        0xe506,
        "https://epomaker.com/blogs/via-json/epomaker-luma100-json",
        "https://epomaker.com/cdn/shop/files/Epomaker_Luma100_json.zip",
        "luma100.json"
    ),
    entry!(
        "Jade75",
        "KiiBOOM Jade75",
        0x342d,
        0xe4fe,
        "https://www.kiiboom.com/blogs/support-qmk-via/kiiboom-jade75-json-file",
        "https://cdn.shopify.com/s/files/1/0653/3985/0996/files/KiiBOOM_Jade75.zip?v=1750127000",
        "jade75.json"
    ),
    entry!(
        "LOOP 65",
        "KiiBOOM LOOP 65",
        0x342d,
        0xe473,
        "https://www.kiiboom.com/blogs/support-qmk-via/kiiboom-loop65-json-file",
        "https://cdn.shopify.com/s/files/1/0653/3985/0996/files/KiiBOOM_LOOP_65.zip?v=1722827139",
        "loop65.json"
    ),
    entry!(
        "LOOP 75",
        "KiiBOOM LOOP 75",
        0x342d,
        0xe472,
        "https://www.kiiboom.com/blogs/support-qmk-via/kiiboom-loop75-json-file",
        "https://cdn.shopify.com/s/files/1/0653/3985/0996/files/KiiBOOM_LOOP_75.zip?v=1722827108",
        "loop75.json"
    ),
    entry!(
        "Moonshadow V2",
        "Moonshadow V2",
        0x28e9,
        0x3021,
        "https://www.kiiboom.com/blogs/support-qmk-via/kiiboom-moonshadow-v2-json",
        "https://cdn.shopify.com/s/files/1/0653/3985/0996/files/KiiBOOM_Moonshadowv2.zip?v=1735892274",
        "moonshadow_v2.json"
    ),
    entry!(
        "Cybrix 16",
        "Kiiboom Cybrix 16",
        0x5343,
        0x0080,
        "https://www.kiiboom.com/blogs/support-qmk-via/kiiboom-cybrix-16-json-file",
        "https://cdn.shopify.com/s/files/1/0653/3985/0996/files/Kiiboom-Cybrix16.zip?v=1739851002",
        "cybrix16.json"
    ),
];

/// Every definition shipped in the crate.
pub fn definitions() -> &'static [DefinitionEntry] {
    DEFINITIONS
}

/// The definition for a USB id pair, or `None` when the board is not one of
/// the ten.
pub fn for_usb_id(vendor_id: u16, product_id: u16) -> Option<&'static DefinitionEntry> {
    DEFINITIONS
        .iter()
        .find(|entry| entry.vendor_id == vendor_id && entry.product_id == product_id)
}

/// The definition for a model name, matched case-insensitively and ignoring
/// spaces, hyphens and underscores (`"LOOP 65"`, `"loop65"` and `"Loop-65"`
/// all match).
pub fn entry(model: &str) -> Option<&'static DefinitionEntry> {
    let wanted = normalize(model);
    DEFINITIONS
        .iter()
        .find(|entry| normalize(entry.model) == wanted)
}

/// Layer count the definition declares, if it declares one.
///
/// `None` is the normal answer for a VIA definition: the keyboard reports its
/// dynamic layer count over `GET_LAYER_COUNT` (`0x11`), and that value — not a
/// number baked into a file — sizes every keymap transfer. `None` also means
/// the model is not in this registry; use [`entry`] to tell the two apart.
pub fn layers(model: &str) -> Option<u8> {
    entry(model)
        .and_then(|entry| entry.parse().ok())
        .and_then(|definition| definition.declared_layers())
}

/// Outcome of re-checking one board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// Parses and drives `via-codec` as published.
    Usable,
    /// Present but cannot drive the codec.
    Incomplete,
    /// Catalog model with no definition at all.
    Missing,
}

impl Verdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            Verdict::Usable => "usable",
            Verdict::Incomplete => "incomplete",
            Verdict::Missing => "missing",
        }
    }
}

/// One board's validation outcome.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Report {
    pub model: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub verdict: Verdict,
    pub reason: String,
}

/// One recorded source: the article, the archive, and what came back.
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct Source {
    pub model: String,
    pub vendor_id: String,
    pub product_id: String,
    pub article: String,
    pub article_status: u16,
    pub download: String,
    pub download_status: u16,
    pub asset: Option<String>,
    pub verdict: String,
    pub reason: String,
}

const SOURCES_JSON: &str = include_str!("../data/sources.json");

#[derive(Deserialize)]
struct SourceFile {
    sources: Vec<Source>,
}

/// The discovery record: every URL found while crawling the vendor's VIA JSON
/// index, with its HTTP status and verdict.
pub fn sources() -> &'static [Source] {
    static SOURCES: OnceLock<Vec<Source>> = OnceLock::new();
    SOURCES.get_or_init(|| {
        serde_json::from_str::<SourceFile>(SOURCES_JSON)
            .expect("embedded source record must parse")
            .sources
    })
}

/// Re-check every embedded definition against `via-codec` and the catalog.
///
/// The catalog is the source of truth for which boards exist and which USB ids
/// they own, so a definition that declares an id the catalog does not carry is
/// reported instead of trusted.
pub fn validate() -> Vec<Report> {
    let catalog = Registry::embedded();
    let mut reports = Vec::new();

    for device in catalog.devices() {
        if device.family() != Family::QmkVia {
            continue;
        }
        let label = device.label().to_string();
        match for_usb_id(device.vendor_id, device.product_id) {
            None => reports.push(Report {
                model: label,
                vendor_id: device.vendor_id,
                product_id: device.product_id,
                verdict: Verdict::Missing,
                reason: "catalog has this QMK/VIA board but no definition is embedded".to_string(),
            }),
            Some(entry) => reports.push(check_entry(entry, &label)),
        }
    }

    // An embedded definition whose USB id the catalog does not know is a
    // provenance bug: surface it rather than silently accept it.
    for entry in DEFINITIONS {
        let known = catalog
            .by_usb_ids(entry.vendor_id, entry.product_id)
            .iter()
            .any(|device| device.family() == Family::QmkVia);
        if !known {
            let mut report = check_entry(entry, entry.model);
            report.verdict = Verdict::Incomplete;
            report.reason = format!(
                "USB id {:04x}:{:04x} is not a QMK/VIA record in the catalog",
                entry.vendor_id, entry.product_id
            );
            reports.push(report);
        }
    }

    reports
}

fn check_entry(entry: &DefinitionEntry, model: &str) -> Report {
    match entry
        .parse()
        .and_then(|definition| definition.check(entry.usb()).map(|_| definition))
    {
        Ok(definition) => Report {
            model: model.to_string(),
            vendor_id: entry.vendor_id,
            product_id: entry.product_id,
            verdict: Verdict::Usable,
            reason: format!(
                "{}x{} matrix, {} keys, {} layout, {}",
                definition.matrix().rows,
                definition.matrix().cols,
                definition.key_count(),
                definition.kind().as_str(),
                match definition.declared_layers() {
                    Some(layers) => format!("{layers} declared layers"),
                    None => "layer count read from the device".to_string(),
                }
            ),
        },
        Err(problem) => Report {
            model: model.to_string(),
            vendor_id: entry.vendor_id,
            product_id: entry.product_id,
            verdict: Verdict::Incomplete,
            reason: problem.to_string(),
        },
    }
}

fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}
