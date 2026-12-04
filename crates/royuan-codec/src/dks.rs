//! DKS — Dynamic Key Stroke with four levels per course.
//!
//! The 4-byte key-code slot ([`crate::keycodes::AdvancedKey::Dks`]) carries one
//! target and one window; that is the *other* vendor DKS. The four-level DKS the
//! supplier describes ("up to 4 key actuation segments and 4 actions",
//! `re/vendor/bundle.pretty.js:5551`) lives on the magnetic-axis DKS table, a
//! 1024-byte block of 64 entries × 16 bytes:
//!
//! | offset | field |
//! |---|---|
//! | 0 | `makeValue1` (press threshold 1) |
//! | 1 | `makeValue2` (press threshold 2) |
//! | 2 | `breakValue1` (release threshold 1) |
//! | 3 | `breakValue2` (release threshold 2) |
//! | 4 | always 0 |
//! | 5, 7, 9, 11 | `action1..action4` |
//! | 6, 8, 10 | always 0 |
//! | 12..16 | packed action state masks |
//!
//! The packer is `re/vendor/bundle.pretty.js:102582`
//! (`SET_MAGNETIC_AXIS_DKS_DATA`, 64 × 16 bytes); the reader is `:102520`. Every
//! action rides as one byte (`DO(...)` writes `[0, action, 0, 0]` to sub-layer
//! 0..3, `:70530`).
//!
//! # Units
//!
//! This table stores a threshold as **one byte in 0.1 mm units**: the reader
//! keeps the raw byte (`re/vendor/bundle.pretty.js:102520`) and the caller
//! divides by 10 (`:97812`, `makeValue1 / 10`), while the writer multiplies by
//! 10 first (`:98557`, `Math.round(makeValue1 * 10)`). A byte therefore covers
//! `0..=25.5 mm`; the supplier's `0.1..=3.3 mm` cap is the binding one.
//!
//! (The *other* magnetic DKS protocol — four sub-layer actions and one
//! threshold — stores `Math.round(mm * 200)` in a 16-bit field, range `0..=800`
//! at 0.005 mm, `:70556`; that is a different layout and is not this table.)
//!
//! # Validation
//!
//! Four levels must cover the course without overlapping. The supplier's own
//! default is `make1 = break2 = 1.6`, `make2 = break1 = 3.0`
//! (`re/vendor/bundle.pretty.js:23228`); this module accepts exactly that:
//!
//! * press pair ordered: `make1 <= make2`, else [`DksError::Overlap`];
//! * release pair ordered: `break2 <= break1`, else [`DksError::Overlap`];
//! * interlaced so no stretch is skipped: `break2 <= make1` and
//!   `make2 <= break1`, else [`DksError::NotCovering`];
//! * every threshold inside the supplier's `0.1..=3.3 mm` cap and on the
//!   `0.005 mm` grid.
//!
//! Nothing here sends a frame.

use crate::keycodes::{KeycodeError, Target};

/// Entries in the magnetic-axis DKS table (`0..64`).
pub const DKS_MAX_ENTRIES: u8 = 64;
/// Bytes per entry.
pub const DKS_ENTRY_LEN: usize = 16;
/// Whole table size (`1024`).
pub const DKS_TABLE_LEN: usize = DKS_MAX_ENTRIES as usize * DKS_ENTRY_LEN;
/// Levels (functions) per key.
pub const DKS_LEVELS: usize = 4;

/// Supplier floor for a DKS threshold.
pub const DKS_MIN_MM: f32 = 0.1;
/// Supplier ceiling (global cap, same as travel).
pub const DKS_MAX_MM: f32 = 3.3;
/// Wire capacity of one threshold byte: `255 × 0.1 mm`.
pub const DKS_WIRE_MAX_MM: f32 = 25.5;
/// Travel unit: `mm × 10` on this table (`:97812`, `:98557`).
pub const DKS_STEP_MM: f32 = 0.1;
/// Counts per millimetre (`10`).
pub const DKS_SCALE: u32 = 10;

/// Why a DKS profile could not be built.
#[derive(Clone, Debug, PartialEq)]
pub enum DksError {
    /// Entry index outside `0..64`.
    IndexOutOfRange { index: u8 },
    /// A threshold outside the supplier cap.
    OutOfCourse { field: &'static str, value: f32 },
    /// A threshold that is not a finite number.
    NotFinite { field: &'static str, value: f32 },
    /// A threshold inside the range but not a `0.005 mm` multiple.
    OffStep { field: &'static str, value: f32 },
    /// The press pair or the release pair is inverted.
    Overlap {
        pair: &'static str,
        first: f32,
        second: f32,
    },
    /// The press and release windows do not interlace, leaving a gap.
    NotCovering { make: f32, break_mm: f32, reason: &'static str },
    /// An action byte outside `0x01..=0xE7`.
    BadAction { level: usize, cause: KeycodeError },
    /// A state byte other than 0, 1 or 2.
    BadState { level: usize, index: usize, value: u8 },
}

impl std::fmt::Display for DksError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DksError::IndexOutOfRange { index } => write!(
                out,
                "DKS entry index {index} is outside 0..{}",
                DKS_MAX_ENTRIES - 1
            ),
            DksError::OutOfCourse { field, value } => write!(
                out,
                "DKS {field} {value:.3} mm is outside {DKS_MIN_MM:.3}..={DKS_MAX_MM:.3} mm"
            ),
            DksError::NotFinite { field, value } => {
                write!(out, "DKS {field} {value} is not a finite number")
            }
            DksError::OffStep { field, value } => {
                write!(out, "DKS {field} {value:.3} mm is not a {DKS_STEP_MM:.1} mm multiple")
            }
            DksError::Overlap {
                pair,
                first,
                second,
            } => write!(
                out,
                "DKS {pair} levels overlap: {first:.3} mm and {second:.3} mm are out of order"
            ),
            DksError::NotCovering {
                make,
                break_mm,
                reason,
            } => write!(
                out,
                "DKS levels do not cover the course ({reason}): make {make:.3} mm, break {break_mm:.3} mm"
            ),
            DksError::BadAction { level, cause } => {
                write!(out, "DKS action {} is invalid: {cause}", level + 1)
            }
            DksError::BadState {
                level,
                index,
                value,
            } => write!(
                out,
                "DKS action{} state[{index}] is {value}, expected 0, 1 or 2",
                level + 1
            ),
        }
    }
}

impl std::error::Error for DksError {}

/// One level: the action it fires and its four state bytes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DksLevel {
    pub action: Target,
    /// `actionNStates`, four bytes each `0`, `1` or `2`.
    pub states: [u8; 4],
}

impl DksLevel {
    pub fn new(action: Target, states: [u8; 4]) -> Result<Self, DksError> {
        for (index, value) in states.iter().enumerate() {
            if *value > 2 {
                return Err(DksError::BadState {
                    level: 0,
                    index,
                    value: *value,
                });
            }
        }
        Ok(DksLevel { action, states })
    }

    /// A level with no masks and no action.
    pub fn empty() -> Self {
        DksLevel {
            action: Target::NONE,
            states: [0; 4],
        }
    }
}

/// A four-level DKS profile for one key.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DksProfile {
    /// Table entry index (`0..=63`).
    pub index: u8,
    pub make1_mm: f32,
    pub make2_mm: f32,
    pub break1_mm: f32,
    pub break2_mm: f32,
    /// Four functions, one per level.
    pub levels: [DksLevel; DKS_LEVELS],
}

impl DksProfile {
    /// Build and validate a profile.
    pub fn new(
        index: u8,
        make1_mm: f32,
        make2_mm: f32,
        break1_mm: f32,
        break2_mm: f32,
        levels: [DksLevel; DKS_LEVELS],
    ) -> Result<Self, DksError> {
        if index >= DKS_MAX_ENTRIES {
            return Err(DksError::IndexOutOfRange { index });
        }
        for (field, value) in [
            ("make1", make1_mm),
            ("make2", make2_mm),
            ("break1", break1_mm),
            ("break2", break2_mm),
        ] {
            check_threshold(field, value)?;
        }
        // Overlap: each pair must be ordered.
        if make1_mm > make2_mm {
            return Err(DksError::Overlap {
                pair: "press",
                first: make1_mm,
                second: make2_mm,
            });
        }
        if break2_mm > break1_mm {
            return Err(DksError::Overlap {
                pair: "release",
                first: break2_mm,
                second: break1_mm,
            });
        }
        // Coverage: the release window must bracket the press window.
        if break2_mm > make1_mm {
            return Err(DksError::NotCovering {
                make: make1_mm,
                break_mm: break2_mm,
                reason: "break2 sits above make1",
            });
        }
        if make2_mm > break1_mm {
            return Err(DksError::NotCovering {
                make: make2_mm,
                break_mm: break1_mm,
                reason: "make2 sits above break1",
            });
        }
        for (level_index, level) in levels.iter().enumerate() {
            for (state_index, value) in level.states.iter().enumerate() {
                if *value > 2 {
                    return Err(DksError::BadState {
                        level: level_index,
                        index: state_index,
                        value: *value,
                    });
                }
            }
            Target::new(level.action.code()).or_else(|cause| {
                if level.action.is_none() {
                    Ok(Target::NONE)
                } else {
                    Err(DksError::BadAction {
                        level: level_index,
                        cause,
                    })
                }
            })?;
        }
        Ok(DksProfile {
            index,
            make1_mm,
            make2_mm,
            break1_mm,
            break2_mm,
            levels,
        })
    }

    /// The supplier default: `1.6 / 3.0 / 3.0 / 1.6`
    /// (`re/vendor/bundle.pretty.js:23228`), with four empty levels.
    pub fn vendor_default(index: u8) -> Result<Self, DksError> {
        DksProfile::new(
            index,
            1.6,
            3.0,
            3.0,
            1.6,
            [DksLevel::empty(); DKS_LEVELS],
        )
    }

    /// The four thresholds in wire order: make1, make2, break1, break2.
    pub fn thresholds(&self) -> [f32; 4] {
        [
            self.make1_mm,
            self.make2_mm,
            self.break1_mm,
            self.break2_mm,
        ]
    }

    /// The 16-byte table entry, exactly as `SET_MAGNETIC_AXIS_DKS_DATA` packs it
    /// (`re/vendor/bundle.pretty.js:102582`).
    pub fn encode(&self) -> [u8; DKS_ENTRY_LEN] {
        let mut entry = [0u8; DKS_ENTRY_LEN];
        entry[0] = counts(self.make1_mm);
        entry[1] = counts(self.make2_mm);
        entry[2] = counts(self.break1_mm);
        entry[3] = counts(self.break2_mm);
        entry[5] = self.levels[0].action.code();
        entry[7] = self.levels[1].action.code();
        entry[9] = self.levels[2].action.code();
        entry[11] = self.levels[3].action.code();
        // entry[12 + t] packs the four levels' state[t]:
        // bit i set when level i is 1 (make), high nibble bit i when 2 (break).
        for t in 0..4 {
            let mut low = 0u8;
            let mut high = 0u8;
            for (i, level) in self.levels.iter().enumerate() {
                match level.states[t] {
                    1 => low |= 1 << i,
                    2 => high |= 1 << i,
                    _ => {}
                }
            }
            entry[12 + t] = low | (high << 4);
        }
        entry
    }

    /// Decode a 16-byte entry and validate it.
    pub fn decode(entry: [u8; DKS_ENTRY_LEN]) -> Result<Self, DksError> {
        let make1 = f32::from(entry[0]) / DKS_SCALE as f32;
        let make2 = f32::from(entry[1]) / DKS_SCALE as f32;
        let break1 = f32::from(entry[2]) / DKS_SCALE as f32;
        let break2 = f32::from(entry[3]) / DKS_SCALE as f32;
        let mut levels = [DksLevel::empty(); DKS_LEVELS];
        for (i, level) in levels.iter_mut().enumerate() {
            let code = entry[5 + i * 2];
            let action = if code == 0 {
                Target::NONE
            } else {
                Target::new(code).map_err(|cause| DksError::BadAction { level: i, cause })?
            };
            let mut states = [0u8; 4];
            for (t, slot) in states.iter_mut().enumerate() {
                let packed = entry[12 + t];
                *slot = if packed & (1 << i) != 0 {
                    1
                } else if packed & (1 << (i + 4)) != 0 {
                    2
                } else {
                    0
                };
            }
            *level = DksLevel { action, states };
        }
        DksProfile::new(0, make1, make2, break1, break2, levels)
    }
}

fn counts(mm: f32) -> u8 {
    (mm * DKS_SCALE as f32).round().clamp(0.0, 255.0) as u8
}

fn check_threshold(field: &'static str, value: f32) -> Result<(), DksError> {
    if !value.is_finite() {
        return Err(DksError::NotFinite { field, value });
    }
    if !(DKS_MIN_MM..=DKS_MAX_MM).contains(&value) {
        return Err(DksError::OutOfCourse { field, value });
    }
    let k = value / DKS_STEP_MM;
    if (k - k.round()).abs() > 1e-3 {
        return Err(DksError::OffStep { field, value });
    }
    Ok(())
}
