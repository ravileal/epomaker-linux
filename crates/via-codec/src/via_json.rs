//! VIA/QMK keyboard-definition JSON: parse, validate and re-serialise.
//!
//! VIA loads a board from a JSON definition published by the vendor: `name`,
//! `vendorId`, `productId`, `matrix`, `layouts.keymap`, plus optional
//! `keycodes`, `customKeycodes` and `menus`. The ten QMK EPOMAKER boards in
//! this repo ship one each (`crates/via-registry/assets/*.json`, e.g.
//! `cybrix16.json`) and every one of them uses the same shape.
//!
//! Three things this module does that a plain `serde_json::from_str` does not:
//!
//! * **Required fields are named.** A definition missing `matrix` fails with
//!   [`Error::MissingField`], not with serde's "missing field `matrix` at line
//!   7 column 3" wrapped in a string.
//! * **The matrix is checked against the layout.** Every `"r,c"` entry of
//!   `layouts.keymap` has to name a key inside `matrix`, so a definition that
//!   would make the host read the wrong slot is refused at load time.
//! * **A format version is written.** The vendor files carry none, so we add
//!   `"version": 1` (unknown top-level keys are ignored by VIA); a file that
//!   declares a newer generation is refused instead of half-understood.
//!
//! [`Keymap`] is the other direction: our own lossless export of a keymap read
//! over the wire. It is tagged (`"format": "epomaker-via-keymap"`), versioned,
//! and round-trips through [`Keymap::to_blob`] so a file can be compared with
//! the exact bytes `DYNAMIC_KEYMAP_GET_BUFFER` returned.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Error;
use crate::keycode::Keycode;
use crate::plan::{Geometry, MAX_COLS, MAX_ROWS};

/// Version written into every file this module produces.
pub const FORMAT_VERSION: u32 = 1;

/// Tag of our keymap export (the definition file keeps VIA's own shape).
pub const KEYMAP_FORMAT_TAG: &str = "epomaker-via-keymap";

/// Largest matrix this crate can transfer, re-exported for the checks.
pub const MATRIX_LIMITS: (u8, u8) = (MAX_ROWS, MAX_COLS);

/// `matrix: {rows, cols}` as VIA writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matrix {
    pub rows: u8,
    pub cols: u8,
}

impl Matrix {
    /// A matrix with both sides in `1..=MAX`.
    pub fn new(rows: u8, cols: u8) -> Result<Self, Error> {
        if rows == 0 || cols == 0 || rows > MAX_ROWS || cols > MAX_COLS {
            return Err(Error::InvalidMatrix {
                rows,
                cols,
                max_rows: MAX_ROWS,
                max_cols: MAX_COLS,
            });
        }
        Ok(Self { rows, cols })
    }

    /// Keycodes in one layer: `rows × cols`.
    pub fn keycodes(self) -> usize {
        usize::from(self.rows) * usize::from(self.cols)
    }
}

/// One entry of `layouts.keymap`.
///
/// VIA mixes key labels (`"0,3"`, `"4,1\n\n…\ne0"` for an encoder) with
/// decorators (`{"x": 0.5}`) in the same array. A key label is validated
/// against the matrix; a decorator is carried through untouched, because it
/// only matters to VIA's renderer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LayoutEntry {
    /// `"row,col"`, optionally followed by `\n`-separated labels and `eN`.
    Key(String),
    /// Layout decorator (`{"x": …}`, `{"w": …}`): opaque to the codec.
    Decorator(Value),
}

impl LayoutEntry {
    /// `(row, col)` when this entry names a key.
    pub fn position(&self) -> Option<(u8, u8)> {
        match self {
            LayoutEntry::Key(text) => parse_position(text),
            LayoutEntry::Decorator(_) => None,
        }
    }

    /// Encoder index when the label ends in `eN`.
    pub fn encoder(&self) -> Option<u8> {
        let LayoutEntry::Key(text) = self else {
            return None;
        };
        let last = text.rsplit('\n').next()?.trim();
        last.strip_prefix('e')?.parse().ok()
    }

    fn validate(&self, matrix: Matrix) -> Result<(), Error> {
        match self {
            LayoutEntry::Decorator(_) => Ok(()),
            LayoutEntry::Key(text) => {
                let Some((row, col)) = parse_position(text) else {
                    return Err(Error::InvalidField {
                        field: "layouts.keymap",
                        value: text.clone(),
                        reason: "entry does not start with `row,col`",
                    });
                };
                if row >= matrix.rows || col >= matrix.cols {
                    return Err(Error::InvalidField {
                        field: "layouts.keymap",
                        value: text.clone(),
                        reason: "position falls outside the declared matrix",
                    });
                }
                Ok(())
            }
        }
    }
}

fn parse_position(text: &str) -> Option<(u8, u8)> {
    let first = text.split('\n').next()?.trim();
    let (row, col) = first.split_once(',')?;
    Some((row.trim().parse().ok()?, col.trim().parse().ok()?))
}

/// `customKeycodes[]` as VIA writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomKeycode {
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(rename = "shortName", default)]
    pub short_name: String,
}

/// A VIA keyboard definition, validated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    /// Format generation; the vendor files omit it and are read as [`FORMAT_VERSION`].
    pub version: u32,
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub matrix: Matrix,
    /// `layouts.keymap`, row by row, entries in their original text form.
    pub keymap: Vec<Vec<LayoutEntry>>,
    /// `keycodes[]`, e.g. `["qmk_lighting"]`.
    pub keycodes: Vec<String>,
    /// `customKeycodes[]`.
    pub custom_keycodes: Vec<CustomKeycode>,
    /// `menus[]`, kept as JSON: a UI tree, not protocol data.
    pub menus: Vec<Value>,
}

impl Definition {
    /// Parse and validate a definition file.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let raw: RawDefinition =
            serde_json::from_str(text).map_err(|error| Error::Json(error.to_string()))?;

        let version = match raw.version {
            None | Some(Value::Null) => FORMAT_VERSION,
            Some(value) => {
                let found = value.as_u64().ok_or_else(|| Error::InvalidField {
                    field: "version",
                    value: value.to_string(),
                    reason: "not a non-negative integer",
                })?;
                let found = u32::try_from(found).map_err(|_| Error::InvalidField {
                    field: "version",
                    value: value.to_string(),
                    reason: "does not fit in 32 bits",
                })?;
                if found > FORMAT_VERSION {
                    return Err(Error::UnsupportedFormatVersion {
                        found,
                        current: FORMAT_VERSION,
                    });
                }
                found
            }
        };

        let name = required_string(raw.name, "name")?.trim().to_string();
        if name.is_empty() {
            return Err(Error::InvalidField {
                field: "name",
                value: String::new(),
                reason: "blank",
            });
        }

        let vendor_id = usb_id(raw.vendor_id, "vendorId")?;
        let product_id = usb_id(raw.product_id, "productId")?;

        let raw_matrix = raw.matrix.ok_or(Error::MissingField { field: "matrix" })?;
        let matrix = Matrix::new(raw_matrix.rows, raw_matrix.cols)?;

        let raw_layouts = raw.layouts.ok_or(Error::MissingField { field: "layouts" })?;
        let keymap = raw_layouts
            .keymap
            .ok_or(Error::MissingField {
                field: "layouts.keymap",
            })?;
        if keymap.is_empty() {
            return Err(Error::InvalidField {
                field: "layouts.keymap",
                value: "[]".to_string(),
                reason: "no rows",
            });
        }
        for row in &keymap {
            if row.is_empty() {
                return Err(Error::InvalidField {
                    field: "layouts.keymap",
                    value: "[]".to_string(),
                    reason: "empty row",
                });
            }
            for entry in row {
                entry.validate(matrix)?;
            }
        }

        Ok(Self {
            version,
            name,
            vendor_id,
            product_id,
            matrix,
            keymap,
            keycodes: raw.keycodes.unwrap_or_default(),
            custom_keycodes: raw
                .custom_keycodes
                .unwrap_or_default()
                .into_iter()
                .map(serde_json::from_value)
                .collect::<Result<Vec<CustomKeycode>, _>>()
                .map_err(|error| Error::InvalidField {
                    field: "customKeycodes",
                    value: error.to_string(),
                    reason: "not an object with `name`/`title`/`shortName`",
                })?,
            menus: raw.menus.unwrap_or_default(),
        })
    }

    /// Serialise back to the vendor's shape, adding `version`.
    pub fn to_json(&self) -> Result<String, Error> {
        let wire = WireDefinition {
            version: self.version,
            name: &self.name,
            vendor_id: format_usb_id(self.vendor_id),
            product_id: format_usb_id(self.product_id),
            matrix: self.matrix,
            layouts: WireLayouts {
                keymap: &self.keymap,
            },
            keycodes: &self.keycodes,
            custom_keycodes: &self.custom_keycodes,
            menus: &self.menus,
        };
        serde_json::to_string_pretty(&wire).map_err(|error| Error::Json(error.to_string()))
    }

    /// `(rows, cols)` of the matrix.
    pub fn matrix_size(&self) -> (u8, u8) {
        (self.matrix.rows, self.matrix.cols)
    }

    /// Geometry for a transfer of `layers` layers over this matrix.
    pub fn geometry(&self, layers: u8) -> Result<Geometry, Error> {
        Geometry::new(layers, self.matrix.rows, self.matrix.cols)
    }

    /// Key positions in layout order, for a `rows × cols` flat buffer.
    ///
    /// Decorators are skipped; encoder entries are positioned by their `r,c`
    /// part, which is how VIA maps them onto the same matrix.
    pub fn positions(&self) -> Vec<(u8, u8)> {
        self.keymap
            .iter()
            .flatten()
            .filter_map(LayoutEntry::position)
            .collect()
    }
}

#[derive(Deserialize)]
struct RawDefinition {
    #[serde(default)]
    version: Option<Value>,
    #[serde(default)]
    name: Option<Value>,
    #[serde(rename = "vendorId", default)]
    vendor_id: Option<Value>,
    #[serde(rename = "productId", default)]
    product_id: Option<Value>,
    #[serde(default)]
    matrix: Option<RawMatrix>,
    #[serde(default)]
    layouts: Option<RawLayouts>,
    #[serde(default)]
    keycodes: Option<Vec<String>>,
    #[serde(rename = "customKeycodes", default)]
    custom_keycodes: Option<Vec<Value>>,
    #[serde(default)]
    menus: Option<Vec<Value>>,
}

#[derive(Deserialize)]
struct RawMatrix {
    rows: u8,
    cols: u8,
}

#[derive(Deserialize)]
struct RawLayouts {
    keymap: Option<Vec<Vec<LayoutEntry>>>,
}

#[derive(Serialize)]
struct WireDefinition<'a> {
    version: u32,
    name: &'a str,
    #[serde(rename = "vendorId")]
    vendor_id: String,
    #[serde(rename = "productId")]
    product_id: String,
    matrix: Matrix,
    layouts: WireLayouts<'a>,
    keycodes: &'a [String],
    #[serde(rename = "customKeycodes")]
    custom_keycodes: &'a [CustomKeycode],
    menus: &'a [Value],
}

#[derive(Serialize)]
struct WireLayouts<'a> {
    keymap: &'a [Vec<LayoutEntry>],
}

fn required_string(value: Option<Value>, field: &'static str) -> Result<String, Error> {
    match value {
        None | Some(Value::Null) => Err(Error::MissingField { field }),
        Some(Value::String(text)) => Ok(text),
        Some(other) => Err(Error::InvalidField {
            field,
            value: other.to_string(),
            reason: "not a string",
        }),
    }
}

/// `"0x5343"`, `"0X5343"` or a decimal number.
fn usb_id(value: Option<Value>, field: &'static str) -> Result<u16, Error> {
    let Some(value) = value else {
        return Err(Error::MissingField { field });
    };
    let (text, parsed): (String, Option<u32>) = match &value {
        Value::String(text) => {
            let trimmed = text.trim();
            let parsed = match trimmed
                .strip_prefix("0x")
                .or_else(|| trimmed.strip_prefix("0X"))
            {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => trimmed.parse::<u32>().ok(),
            };
            (trimmed.to_string(), parsed)
        }
        Value::Number(number) => (
            number.to_string(),
            number.as_u64().and_then(|raw| u32::try_from(raw).ok()),
        ),
        other => (other.to_string(), None),
    };
    match parsed.and_then(|raw| u16::try_from(raw).ok()) {
        Some(id) => Ok(id),
        None => Err(Error::InvalidField {
            field,
            value: text,
            reason: "not a 16-bit USB id (use `0x` hex or decimal)",
        }),
    }
}

fn format_usb_id(id: u16) -> String {
    format!("0x{id:04x}")
}

/// Our own lossless export of one keymap read over the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keymap {
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub matrix: Matrix,
    /// One vector per layer, each of exactly `matrix.keycodes()` keycodes.
    pub layers: Vec<Vec<Keycode>>,
}

impl Keymap {
    /// A keymap with `layers` empty (all `KC_NO`) layers.
    pub fn blank(
        name: impl Into<String>,
        vendor_id: u16,
        product_id: u16,
        matrix: Matrix,
        layers: u8,
    ) -> Result<Self, Error> {
        Geometry::new(layers, matrix.rows, matrix.cols)?;
        Ok(Self {
            name: name.into(),
            vendor_id,
            product_id,
            matrix,
            layers: vec![vec![Keycode::NO; matrix.keycodes()]; usize::from(layers)],
        })
    }

    /// Read back a flattened `DYNAMIC_KEYMAP` blob (`layers × rows × cols × 2`).
    pub fn from_blob(
        name: impl Into<String>,
        vendor_id: u16,
        product_id: u16,
        matrix: Matrix,
        layers: u8,
        blob: &[u8],
    ) -> Result<Self, Error> {
        let geometry = Geometry::new(layers, matrix.rows, matrix.cols)?;
        let flat = geometry.decode_keymap(blob)?;
        let per_layer = matrix.keycodes();
        Ok(Self {
            name: name.into(),
            vendor_id,
            product_id,
            matrix,
            layers: flat.chunks(per_layer).map(<[Keycode]>::to_vec).collect(),
        })
    }

    /// The flat blob this keymap would write, byte for byte.
    pub fn to_blob(&self) -> Result<Vec<u8>, Error> {
        let geometry = self.geometry()?;
        let flat: Vec<Keycode> = self.layers.iter().flatten().copied().collect();
        geometry.encode_keymap(&flat)
    }

    /// Geometry of this keymap (`layers × rows × cols`).
    pub fn geometry(&self) -> Result<Geometry, Error> {
        let layers = u8::try_from(self.layers.len()).map_err(|_| Error::InvalidMatrix {
            rows: self.matrix.rows,
            cols: self.matrix.cols,
            max_rows: MAX_ROWS,
            max_cols: MAX_COLS,
        })?;
        Geometry::new(layers, self.matrix.rows, self.matrix.cols)
    }

    /// Parse our tagged keymap file.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let raw: RawKeymap =
            serde_json::from_str(text).map_err(|error| Error::Json(error.to_string()))?;

        match raw.format.as_deref() {
            Some(KEYMAP_FORMAT_TAG) => {}
            Some(other) => {
                return Err(Error::UnknownFormat {
                    found: other.to_string(),
                    expected: KEYMAP_FORMAT_TAG,
                })
            }
            None => {
                return Err(Error::MissingField {
                    field: "format",
                })
            }
        }

        let version = raw.version.ok_or(Error::MissingField { field: "version" })?;
        if version != FORMAT_VERSION {
            return Err(Error::UnsupportedFormatVersion {
                found: version,
                current: FORMAT_VERSION,
            });
        }

        let name = raw.name.unwrap_or_default();
        if name.trim().is_empty() {
            return Err(Error::InvalidField {
                field: "name",
                value: name,
                reason: "blank",
            });
        }

        let vendor_id = usb_id(raw.vendor_id, "vendor_id")?;
        let product_id = usb_id(raw.product_id, "product_id")?;
        let matrix = raw.matrix.ok_or(Error::MissingField { field: "matrix" })?;
        let matrix = Matrix::new(matrix.rows, matrix.cols)?;

        let raw_layers = raw.layers.ok_or(Error::MissingField { field: "layers" })?;
        if raw_layers.is_empty() {
            return Err(Error::InvalidField {
                field: "layers",
                value: "[]".to_string(),
                reason: "no layers",
            });
        }
        let mut layers = Vec::with_capacity(raw_layers.len());
        for (index, raw_layer) in raw_layers.into_iter().enumerate() {
            if raw_layer.len() != matrix.keycodes() {
                return Err(Error::KeymapShape {
                    layer: index,
                    found: raw_layer.len(),
                    expected: matrix.keycodes(),
                });
            }
            let mut layer = Vec::with_capacity(raw_layer.len());
            for raw in raw_layer {
                let raw = u16::try_from(raw).map_err(|_| Error::InvalidField {
                    field: "layers",
                    value: raw.to_string(),
                    reason: "not a 16-bit keycode",
                })?;
                layer.push(Keycode(raw));
            }
            layers.push(layer);
        }
        let layers_count = u8::try_from(layers.len()).map_err(|_| Error::InvalidField {
            field: "layers",
            value: layers.len().to_string(),
            reason: "more layers than the protocol can address",
        })?;
        Geometry::new(layers_count, matrix.rows, matrix.cols)?;

        Ok(Self {
            name,
            vendor_id,
            product_id,
            matrix,
            layers,
        })
    }

    /// Serialise to the tagged format.
    pub fn to_json(&self) -> Result<String, Error> {
        let wire = WireKeymap {
            format: KEYMAP_FORMAT_TAG,
            version: FORMAT_VERSION,
            name: &self.name,
            vendor_id: format_usb_id(self.vendor_id),
            product_id: format_usb_id(self.product_id),
            matrix: self.matrix,
            layers: self
                .layers
                .iter()
                .map(|layer| layer.iter().map(|key| key.raw()).collect())
                .collect(),
        };
        serde_json::to_string_pretty(&wire).map_err(|error| Error::Json(error.to_string()))
    }
}

#[derive(Deserialize)]
struct RawKeymap {
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    vendor_id: Option<Value>,
    #[serde(default)]
    product_id: Option<Value>,
    #[serde(default)]
    matrix: Option<RawMatrix>,
    #[serde(default)]
    layers: Option<Vec<Vec<i64>>>,
}

#[derive(Serialize)]
struct WireKeymap<'a> {
    format: &'static str,
    version: u32,
    name: &'a str,
    vendor_id: String,
    product_id: String,
    matrix: Matrix,
    layers: Vec<Vec<u16>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_outside_the_matrix_is_refused() {
        let text = r#"{
            "name": "test",
            "vendorId": "0x342d",
            "productId": "0x0001",
            "matrix": {"rows": 2, "cols": 2},
            "layouts": {"keymap": [["0,0", "0,1"], ["1,0", "1,2"]]}
        }"#;
        let error = Definition::parse(text).unwrap_err();
        assert!(matches!(error, Error::InvalidField { field: "layouts.keymap", .. }));
    }

    #[test]
    fn a_missing_matrix_is_named() {
        let text = r#"{"name":"x","vendorId":"0x1","productId":"0x2","layouts":{"keymap":[["0,0"]]}}"#;
        assert_eq!(
            Definition::parse(text).unwrap_err(),
            Error::MissingField { field: "matrix" }
        );
    }

    #[test]
    fn a_future_version_is_refused_instead_of_ignored() {
        let text = r#"{"version":2,"name":"x","vendorId":"0x1","productId":"0x2",
            "matrix":{"rows":1,"cols":1},"layouts":{"keymap":[["0,0"]]}}"#;
        assert!(matches!(
            Definition::parse(text).unwrap_err(),
            Error::UnsupportedFormatVersion { found: 2, current: 1 }
        ));
    }

    #[test]
    fn encoder_entries_keep_their_position_and_index() {
        let entry = LayoutEntry::Key("4,2\n\n\n\n\n\n\n\n\ne0".to_string());
        assert_eq!(entry.position(), Some((4, 2)));
        assert_eq!(entry.encoder(), Some(0));
        assert_eq!(entry.validate(Matrix::new(5, 4).unwrap()), Ok(()));
    }
}
