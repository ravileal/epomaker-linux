//! DPI: the vendor's per-sensor step and the model's range, not a fixed 50..12000.
//!
//! The editor in this workspace used to validate DPI against a single hard range
//! (`50..=12000`). The supplier's own code does something narrower and more
//! specific:
//!
//! * the **range** comes from the device record (`dpi.min` / `dpi.max`); the
//!   UI falls back to `52000` when the record is silent
//!   (`re/analysis/js/index.beauty.js:97816`, `... ? 52e3 : ...`);
//! * the **base step** is `dpi.delt` (default `50`, `index.beauty.js:97824`);
//! * a model may publish `dpiStepRanges: [{min,max,step}...]` that wins for any
//!   DPI inside a bucket (`index.beauty.js:97817`, example at `:21298`);
//! * otherwise the step is `delt × s`, where `s` is 1/2/4 depending on the
//!   sensor and how far the DPI is along the range (`index.beauty.js:97826`).
//!
//! The sensor table itself is `nC` in `re/vendor/bundle.pretty.js:48629`
//! (PAW3311 `dpiRange {50, 12000, 50}`). PAW3955 has no entry there; its step
//! comes from the switch in `is_DPIStep` and its range from the device records
//! (`index.beauty.js:22256` publishes a PAW3955 mouse with `dpi.max: 40000`).
//!
//! This module reproduces `is_DPIStep` without any device I/O.

/// The highest DPI any model in the registry publishes (`52e3`).
pub const DPI_GLOBAL_MAX: u32 = 52_000;
/// The lowest DPI the vendor accepts (`dpi.min` in every record is 50).
pub const DPI_GLOBAL_MIN: u32 = 50;
/// Fallback base step when a record has no `dpi.delt` (`?? 50`).
pub const DPI_DEFAULT_STEP: u32 = 50;

/// A sensor the vendor's `is_DPIStep` special-cases.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Sensor {
    Paw3955,
    Paw3950,
    Paw3395,
    Paw3399,
    Paw3311,
    Paw3315,
    Paws205,
    Paws203,
    Sg8960,
    Sg8980,
    Sg8993,
    Paw3341,
    S312,
    /// Any other sensor: the vendor's `default` arm (`dpi < split ? 1 : 2`).
    Other,
}

impl Sensor {
    /// Parse the vendor's spelling (case-sensitive names, as in the records).
    pub fn parse(name: &str) -> Option<Sensor> {
        match name.trim() {
            "PAW3955" => Some(Sensor::Paw3955),
            "PAW3950" => Some(Sensor::Paw3950),
            "PAW3395" => Some(Sensor::Paw3395),
            "PAW3399" => Some(Sensor::Paw3399),
            "PAW3311" => Some(Sensor::Paw3311),
            "PAW3315" => Some(Sensor::Paw3315),
            "S205" => Some(Sensor::Paws205),
            "S203" => Some(Sensor::Paws203),
            "SG8960" => Some(Sensor::Sg8960),
            "SG8980" => Some(Sensor::Sg8980),
            "SG8993" => Some(Sensor::Sg8993),
            "PAW3341" => Some(Sensor::Paw3341),
            "S312" => Some(Sensor::S312),
            "" => None,
            _ => Some(Sensor::Other),
        }
    }

    /// The vendor's `s` multiplier for `dpi`.
    ///
    /// `split` is `dpiDoubleStartValue ?? dpi.max / 2`, only used by the
    /// `default` arm.
    pub fn multiplier(self, dpi: u32, split: u32) -> u32 {
        match self {
            // `s = e < 40000 ? 1 : 2`
            Sensor::Paw3955 => u32::from(dpi >= 40_000) + 1,
            // `s = e < 30000 ? 1 : 2`
            Sensor::Paw3950 => u32::from(dpi >= 30_000) + 1,
            // `s = e < 26000 ? 1 : 2`
            Sensor::Paw3395 | Sensor::Sg8980 | Sensor::Paw3341 => {
                u32::from(dpi >= 26_000) + 1
            }
            // `s = e < 20000 ? 1 : 2`
            Sensor::Paw3399 | Sensor::S312 => u32::from(dpi >= 20_000) + 1,
            // `s = e < 10000 ? 1 : e < 12000 ? 2 : 4`
            Sensor::Paw3311 => {
                if dpi < 10_000 {
                    1
                } else if dpi < 12_000 {
                    2
                } else {
                    4
                }
            }
            // `s = e < 10000 ? 1 : e < 16000 ? 2 : 4`
            Sensor::Paw3315 => {
                if dpi < 10_000 {
                    1
                } else if dpi < 16_000 {
                    2
                } else {
                    4
                }
            }
            // `s = e < 6400 ? 1 : 2`
            Sensor::Paws205 | Sensor::Paws203 => u32::from(dpi >= 6_400) + 1,
            // `s = e < 16000 ? 1 : 2`
            Sensor::Sg8960 => u32::from(dpi >= 16_000) + 1,
            // `s = 1`
            Sensor::Sg8993 => 1,
            // `s = e < a ? 1 : 2`
            Sensor::Other => u32::from(dpi >= split) + 1,
        }
    }
}

/// One `dpiStepRanges` bucket: `[min, max]` with a step that wins inside it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DpiStepRange {
    pub min: u32,
    pub max: u32,
    pub step: u32,
}

impl DpiStepRange {
    /// The vendor's bucket test for a non-final bucket: `min <= dpi < max`.
    pub fn contains(&self, dpi: u32) -> bool {
        dpi >= self.min && dpi < self.max
    }

    /// The final bucket is inclusive on both ends (`c && e <= l.max`,
    /// `re/analysis/js/index.beauty.js:97818`).
    pub fn contains_last(&self, dpi: u32) -> bool {
        dpi >= self.min && dpi <= self.max
    }
}

/// Why a DPI value or setting was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DpiError {
    /// DPI below the registry floor or above the registry ceiling.
    OutOfRange { dpi: u32, min: u32, max: u32 },
    /// DPI is inside the range but not on the step grid for that value.
    OffStep { dpi: u32, step: u32 },
    /// A step range is empty, inverted, or its step is zero.
    BadRange { min: u32, max: u32, step: u32 },
    /// Two step ranges intersect.
    OverlappingRanges { first: (u32, u32), second: (u32, u32) },
    /// The declared range is below `DPI_GLOBAL_MIN` or above `DPI_GLOBAL_MAX`.
    RangeOutsideWire { min: u32, max: u32 },
}

impl std::fmt::Display for DpiError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DpiError::OutOfRange { dpi, min, max } => {
                write!(out, "DPI {dpi} is outside the registry range {min}..={max}")
            }
            DpiError::OffStep { dpi, step } => {
                write!(out, "DPI {dpi} is not a multiple of the sensor step {step}")
            }
            DpiError::BadRange { min, max, step } => write!(
                out,
                "DPI step range {min}..={max} step {step} is not a usable bucket"
            ),
            DpiError::OverlappingRanges { first, second } => write!(
                out,
                "DPI step ranges {}..={} and {}..={} overlap",
                first.0, first.1, second.0, second.1
            ),
            DpiError::RangeOutsideWire { min, max } => write!(
                out,
                "DPI range {min}..={max} is outside the register's {DPI_GLOBAL_MIN}..={DPI_GLOBAL_MAX}"
            ),
        }
    }
}

impl std::error::Error for DpiError {}

/// A model's DPI configuration: registry range, sensor step, optional override.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DpiSetting {
    /// Lowest accepted DPI (registry `dpi.min`, default [`DPI_GLOBAL_MIN`]).
    pub min: u32,
    /// Highest accepted DPI (registry `dpi.max`, capped at [`DPI_GLOBAL_MAX`]).
    pub max: u32,
    /// `dpi.delt` — the base step, default [`DPI_DEFAULT_STEP`].
    pub base_step: u32,
    /// `other.dpiStepRanges`, sorted and non-overlapping, when declared.
    pub ranges: Vec<DpiStepRange>,
    pub sensor: Sensor,
    /// `other.dpiDoubleStartValue`, when declared.
    pub double_start: Option<u32>,
}

impl DpiSetting {
    /// Build from the record's fields.
    pub fn new(sensor: Sensor, min: u32, max: u32, base_step: u32) -> Result<Self, DpiError> {
        if min < DPI_GLOBAL_MIN || max > DPI_GLOBAL_MAX || max < min {
            return Err(DpiError::RangeOutsideWire { min, max });
        }
        if base_step == 0 {
            return Err(DpiError::BadRange {
                min,
                max,
                step: base_step,
            });
        }
        Ok(DpiSetting {
            min,
            max,
            base_step,
            ranges: Vec::new(),
            sensor,
            double_start: None,
        })
    }

    /// A setting with the vendor's fallback range (`50..=52000`) and step 50.
    pub fn vendor_default(sensor: Sensor) -> Self {
        DpiSetting {
            min: DPI_GLOBAL_MIN,
            max: DPI_GLOBAL_MAX,
            base_step: DPI_DEFAULT_STEP,
            ranges: Vec::new(),
            sensor,
            double_start: None,
        }
    }

    /// Attach the model's `dpiStepRanges` override, checked for sanity.
    pub fn with_ranges(mut self, mut ranges: Vec<DpiStepRange>) -> Result<Self, DpiError> {
        ranges.sort_by_key(|range| range.min);
        for range in &ranges {
            if range.min > range.max || range.step == 0 {
                return Err(DpiError::BadRange {
                    min: range.min,
                    max: range.max,
                    step: range.step,
                });
            }
        }
        for pair in ranges.windows(2) {
            // Half-open buckets may touch at an endpoint (the vendor's own
            // ranges do: `{50,10000}` then `{10000,16000}`); they may not
            // overlap by more.
            if pair[1].min < pair[0].max {
                return Err(DpiError::OverlappingRanges {
                    first: (pair[0].min, pair[0].max),
                    second: (pair[1].min, pair[1].max),
                });
            }
        }
        self.ranges = ranges;
        Ok(self)
    }

    /// The `dpiDoubleStartValue ?? max / 2` the vendor's default arm uses.
    pub fn split(&self) -> u32 {
        self.double_start.unwrap_or(self.max / 2)
    }

    /// The step `is_DPIStep(dpi)` returns.
    ///
    /// A matching `dpiStepRanges` bucket wins; otherwise
    /// `base_step × sensor.multiplier(dpi, split)`.
    pub fn step_for(&self, dpi: u32) -> u32 {
        let last = self.ranges.len().saturating_sub(1);
        for (index, range) in self.ranges.iter().enumerate() {
            let hit = if index == last {
                range.contains_last(dpi)
            } else {
                range.contains(dpi)
            };
            if hit {
                return range.step;
            }
        }
        self.base_step * self.sensor.multiplier(dpi, self.split())
    }

    /// Accept `dpi` only when it is in range and on the step grid.
    pub fn validate(&self, dpi: u32) -> Result<u32, DpiError> {
        if dpi < self.min || dpi > self.max {
            return Err(DpiError::OutOfRange {
                dpi,
                min: self.min,
                max: self.max,
            });
        }
        let step = self.step_for(dpi);
        if step == 0 || dpi % step != 0 {
            return Err(DpiError::OffStep { dpi, step });
        }
        Ok(step)
    }

    /// The vendor's `Math.round(dpi / step) * step` snap, used by the editor
    /// before it writes (`index.beauty.js:21270`, `R = l => ...`). It is
    /// explicit so callers never silently round: they ask for the snap.
    pub fn snap(&self, dpi: u32) -> u32 {
        let step = self.step_for(dpi);
        if step == 0 {
            return dpi;
        }
        ((dpi as f64 / step as f64).round() as u32) * step
    }
}
