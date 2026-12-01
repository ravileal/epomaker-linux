//! Parsing and structural validation of one VIA keyboard definition.
//!
//! A VIA definition is the JSON the VIA app loads with "Load Draft Definition":
//!
//! ```json
//! {
//!   "name": "Epomaker Luma84",
//!   "vendorId": "0x342d",
//!   "productId": "0xe4d2",
//!   "matrix": { "rows": 6, "cols": 16 },
//!   "layouts": { "keymap": [ [ "0,0", { "x": 1 }, "0,2", ... ], ... ] }
//! }
//! ```
//!
//! The format carries no layer count: the number of dynamic layers is a
//! firmware property, answered by `GET_LAYER_COUNT` (`0x11`) and used by
//! `via-codec` to size the flat keymap. Some third-party definitions declare a
//! `layers` field anyway, so it is parsed when present and checked against the
//! matrix; a definition that omits it is not incomplete, it is a normal VIA
//! definition.
//!
//! The structures here are deliberately the same numbers `via-codec` needs:
//! rows and columns must fit QMK's `MATRIX_ROWS`/`MATRIX_COLS` ceilings, and
//! every key the layout names must be a real slot in the matrix.

use core::fmt;

use serde_json::{Map, Value};
use via_codec::{MAX_COLS, MAX_LAYERS, MAX_ROWS};

/// USB identity a definition declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct UsbId {
    pub vendor_id: u16,
    pub product_id: u16,
}

impl fmt::Display for UsbId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04x}:{:04x}", self.vendor_id, self.product_id)
    }
}

/// Keyboard matrix as declared by the definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Matrix {
    pub rows: u8,
    pub cols: u8,
}

impl Matrix {
    /// Keycode slots in one layer: `rows × cols`.
    pub fn slots(&self) -> usize {
        self.rows as usize * self.cols as usize
    }

    pub fn contains(&self, row: u8, col: u8) -> bool {
        row < self.rows && col < self.cols
    }
}

/// Which application understands the file.
///
/// VIA and Vial share the matrix/layout half of the format; Vial adds a `vial`
/// object (its own per-key and per-layer extras). The distinction matters for
/// export, not for the raw-HID protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Kind {
    Via,
    Vial,
}

impl Kind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::Via => "via",
            Kind::Vial => "vial",
        }
    }
}

/// One matrix slot a key occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct Position {
    pub row: u8,
    pub col: u8,
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.row, self.col)
    }
}

/// One element of a KLE row: either a key (its label) or layout properties.
#[derive(Debug, Clone, PartialEq)]
pub enum KleItem {
    /// A key. The first line of the label is its `"row,col"` matrix position,
    /// the remaining lines are legends.
    Key(String),
    /// KLE properties attached to the following keys (`x`, `y`, `w`, `c`, ...).
    Props(Map<String, Value>),
}

/// Why a definition cannot drive `via-codec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    Json(String),
    MissingField(&'static str),
    BadUsbId {
        field: &'static str,
    },
    Matrix {
        rows: u32,
        cols: u32,
        reason: &'static str,
    },
    NoLayout,
    NotAPosition(String),
    PositionOutOfBounds {
        position: Position,
        matrix: Matrix,
    },
    DuplicatePosition(Position),
    UsbIdMismatch {
        declared: UsbId,
        expected: UsbId,
    },
    LayerCount {
        layers: u32,
        reason: &'static str,
    },
    KeymapTooLarge {
        keys: usize,
        slots: usize,
    },
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Json(message) => write!(f, "not valid JSON: {message}"),
            Problem::MissingField(field) => write!(f, "missing field `{field}`"),
            Problem::BadUsbId { field } => {
                write!(f, "field `{field}` is not a 16-bit USB id")
            }
            Problem::Matrix { rows, cols, reason } => {
                write!(f, "matrix {rows}x{cols} is unusable: {reason}")
            }
            Problem::NoLayout => write!(
                f,
                "no `layouts.keymap`: a definition needs at least one layout"
            ),
            Problem::NotAPosition(label) => write!(
                f,
                "key label {:?} does not start with a `row,col` matrix position",
                label
            ),
            Problem::PositionOutOfBounds { position, matrix } => write!(
                f,
                "key {} is outside the {}x{} matrix",
                position, matrix.rows, matrix.cols
            ),
            Problem::DuplicatePosition(position) => {
                write!(f, "matrix position {position} is named twice")
            }
            Problem::UsbIdMismatch { declared, expected } => {
                write!(
                    f,
                    "definition declares {declared}, registry record is {expected}"
                )
            }
            Problem::LayerCount { layers, reason } => {
                write!(f, "layer count {layers} is unusable: {reason}")
            }
            Problem::KeymapTooLarge { keys, slots } => write!(
                f,
                "{keys} keys do not fit one layer of {slots} matrix slots"
            ),
        }
    }
}

impl std::error::Error for Problem {}

/// A parsed VIA/Vial definition.
#[derive(Debug, Clone)]
pub struct Definition {
    name: Option<String>,
    usb: UsbId,
    matrix: Matrix,
    kind: Kind,
    layout_names: Vec<String>,
    keymap: Vec<Vec<KleItem>>,
    declared_layers: Option<u8>,
    positions: Vec<Position>,
}

impl Definition {
    /// Parse and structurally check one definition document.
    pub fn parse(text: &str) -> Result<Self, Problem> {
        let value: Value =
            serde_json::from_str(text).map_err(|error| Problem::Json(error.to_string()))?;
        let root = value
            .as_object()
            .ok_or_else(|| Problem::Json("the document root is not an object".to_string()))?;

        let usb = UsbId {
            vendor_id: usb_field(root, "vendorId")?,
            product_id: usb_field(root, "productId")?,
        };

        let matrix_value = root
            .get("matrix")
            .and_then(Value::as_object)
            .ok_or(Problem::MissingField("matrix"))?;
        let rows = u16_field(matrix_value, "rows")?;
        let cols = u16_field(matrix_value, "cols")?;
        if rows == 0 || cols == 0 {
            return Err(Problem::Matrix {
                rows: rows as u32,
                cols: cols as u32,
                reason: "a matrix needs at least one row and one column",
            });
        }
        if rows > u8::MAX as u32 || cols > u8::MAX as u32 {
            return Err(Problem::Matrix {
                rows,
                cols,
                reason: "rows and columns must fit in a byte",
            });
        }
        let matrix = Matrix {
            rows: rows as u8,
            cols: cols as u8,
        };

        let layouts = root
            .get("layouts")
            .and_then(Value::as_object)
            .ok_or(Problem::NoLayout)?;
        let keymap_value = layouts.get("keymap").ok_or(Problem::NoLayout)?;
        let keymap_rows = keymap_value.as_array().ok_or(Problem::NoLayout)?;
        if keymap_rows.is_empty() {
            return Err(Problem::NoLayout);
        }

        let mut keymap = Vec::with_capacity(keymap_rows.len());
        let mut positions = Vec::new();
        for row in keymap_rows {
            let items = row
                .as_array()
                .ok_or_else(|| Problem::Json("a keymap row is not an array".to_string()))?;
            let mut parsed = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(label) => {
                        if let Some(position) = position_of(label) {
                            positions.push(position);
                        } else if is_matrix_label(label) {
                            return Err(Problem::NotAPosition(label.clone()));
                        }
                        parsed.push(KleItem::Key(label.clone()));
                    }
                    Value::Object(props) => parsed.push(KleItem::Props(props.clone())),
                    _ => {
                        return Err(Problem::Json(
                            "a keymap entry is neither a label nor a properties object".to_string(),
                        ))
                    }
                }
            }
            keymap.push(parsed);
        }

        if positions.is_empty() {
            return Err(Problem::NoLayout);
        }

        let kind = if root.contains_key("vial") {
            Kind::Vial
        } else {
            Kind::Via
        };

        let declared_layers = match root.get("layers").or_else(|| root.get("layer_count")) {
            None | Some(Value::Null) => None,
            Some(value) => {
                let layers = value.as_u64().ok_or(Problem::LayerCount {
                    layers: 0,
                    reason: "`layers` is not a number",
                })?;
                Some(u8::try_from(layers).map_err(|_| Problem::LayerCount {
                    layers: layers as u32,
                    reason: "layer count must fit in a byte",
                })?)
            }
        };

        Ok(Self {
            name: root.get("name").and_then(Value::as_str).map(str::to_string),
            usb,
            matrix,
            kind,
            layout_names: layouts.keys().cloned().collect(),
            keymap,
            declared_layers,
            positions,
        })
    }

    /// Structural check against `via-codec`, plus the USB id the registry says
    /// this board enumerates with.
    pub fn check(&self, expected: UsbId) -> Result<(), Problem> {
        if self.usb != expected {
            return Err(Problem::UsbIdMismatch {
                declared: self.usb,
                expected,
            });
        }
        if self.matrix.rows > MAX_ROWS || self.matrix.cols > MAX_COLS {
            return Err(Problem::Matrix {
                rows: self.matrix.rows as u32,
                cols: self.matrix.cols as u32,
                reason: "larger than QMK's MATRIX_ROWS=16 / MATRIX_COLS=32 ceiling",
            });
        }
        for position in &self.positions {
            if !self.matrix.contains(position.row, position.col) {
                return Err(Problem::PositionOutOfBounds {
                    position: *position,
                    matrix: self.matrix,
                });
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for position in &self.positions {
            if !seen.insert(*position) {
                return Err(Problem::DuplicatePosition(*position));
            }
        }
        if self.positions.len() > self.matrix.slots() {
            return Err(Problem::KeymapTooLarge {
                keys: self.positions.len(),
                slots: self.matrix.slots(),
            });
        }
        if let Some(layers) = self.declared_layers {
            if layers == 0 || layers > MAX_LAYERS {
                return Err(Problem::LayerCount {
                    layers: layers as u32,
                    reason: "QMK allows 1..=32 dynamic layers",
                });
            }
            // A declared layer count must cover the flat keymap the app will
            // transfer: `layers × rows × cols` keycodes.
            let capacity = layers as usize * self.matrix.slots();
            if self.positions.len() > capacity {
                return Err(Problem::KeymapTooLarge {
                    keys: self.positions.len(),
                    slots: capacity,
                });
            }
        }
        Ok(())
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub const fn usb(&self) -> UsbId {
        self.usb
    }

    pub const fn matrix(&self) -> Matrix {
        self.matrix
    }

    pub const fn kind(&self) -> Kind {
        self.kind
    }

    /// Layout channels present (`keymap`, and for Vial boards `vial` extras).
    pub fn layout_names(&self) -> &[String] {
        &self.layout_names
    }

    /// KLE rows exactly as published.
    pub fn keymap(&self) -> &[Vec<KleItem>] {
        &self.keymap
    }

    /// Every matrix slot the layout names, in KLE order.
    pub fn positions(&self) -> &[Position] {
        &self.positions
    }

    /// Physical keys the layout places.
    pub fn key_count(&self) -> usize {
        self.positions.len()
    }

    /// Keycode slots in one layer.
    pub fn keymap_slots(&self) -> usize {
        self.matrix.slots()
    }

    /// Layer count declared by the file, if it declares one. `None` is the
    /// normal VIA answer: the firmware reports it with `GET_LAYER_COUNT`.
    pub const fn declared_layers(&self) -> Option<u8> {
        self.declared_layers
    }

    /// Geometry `via-codec` needs, given the layer count the keyboard reports.
    pub fn geometry(&self, device_layers: u8) -> Result<via_codec::Geometry, via_codec::Error> {
        via_codec::Geometry::new(device_layers, self.matrix.rows, self.matrix.cols)
    }
}

fn is_matrix_label(label: &str) -> bool {
    let first = label.split('\n').next().unwrap_or("").trim();
    first.split_once(',').is_some_and(|(row, col)| {
        row.trim().parse::<u32>().is_ok() && col.trim().parse::<u32>().is_ok()
    })
}

/// First line of a KLE label is `"row,col"`; the rest are legends.
fn position_of(label: &str) -> Option<Position> {
    let first = label.split('\n').next()?.trim();
    let (row, col) = first.split_once(',')?;
    let row = row.trim().parse::<u8>().ok()?;
    let col = col.trim().parse::<u8>().ok()?;
    Some(Position { row, col })
}

fn usb_field(root: &Map<String, Value>, field: &'static str) -> Result<u16, Problem> {
    match root.get(field) {
        None | Some(Value::Null) => Err(Problem::MissingField(field)),
        Some(Value::Number(number)) => u16::try_from(number.as_u64().unwrap_or(u64::MAX))
            .map_err(|_| Problem::BadUsbId { field }),
        Some(Value::String(text)) => {
            let text = text.trim();
            let parsed = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
                Some(hex) => u16::from_str_radix(hex, 16),
                None => text.parse::<u16>(),
            };
            parsed.map_err(|_| Problem::BadUsbId { field })
        }
        Some(_) => Err(Problem::BadUsbId { field }),
    }
}

fn u16_field(root: &Map<String, Value>, field: &'static str) -> Result<u32, Problem> {
    match root.get(field) {
        None | Some(Value::Null) => Err(Problem::MissingField(field)),
        Some(Value::Number(number)) => {
            number
                .as_u64()
                .map(|value| value as u32)
                .ok_or(Problem::Matrix {
                    rows: 0,
                    cols: 0,
                    reason: "the matrix fields must be non-negative integers",
                })
        }
        // Some definitions ship the dimensions as strings.
        Some(Value::String(text)) => text.trim().parse::<u32>().map_err(|_| Problem::Matrix {
            rows: 0,
            cols: 0,
            reason: "the matrix fields must be non-negative integers",
        }),
        Some(_) => Err(Problem::Matrix {
            rows: 0,
            cols: 0,
            reason: "the matrix fields must be non-negative integers",
        }),
    }
}
