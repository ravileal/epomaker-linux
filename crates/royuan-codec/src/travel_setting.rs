//! Actuation travel: the supplier's `0.1..=3.3 mm`, step `0.005`, global cap 3.3.
//!
//! The engine used to accept `0.1..=4.0 mm` (the widest the wire can hold). The
//! supplier's own device records are stricter: every keyboard that declares
//! `other.travelSetting.travel` publishes `max: 3.3`, and the UI hard-caps the
//! constant at `Vd = 3.3` (`re/analysis/js/index.beauty.js:92696`). Examples:
//!
//! * `travel: {min: .1, max: 3.3, step: .005, downDefault: 2, default: 2}`
//!   (`re/analysis/js/index.beauty.js:25239`);
//! * `travel: {min: .1, max: 3.3, step: .01}` (`:25547`) — the per-model step
//!   really does vary, which is why it is a field and not a constant;
//! * `travel: {min: 0, max: 3.3, default: 2}` (`:30993`) — no step declared.
//!
//! The global rules this module enforces, irrespective of the record:
//!
//! * floor `0.1 mm`, ceiling `3.3 mm` — a model cannot raise either;
//! * default step `0.005 mm`, replaced by the model's `step` when it declares
//!   one;
//! * a value is accepted only when it is on the grid (`counts = round(mm/step)`)
//!   and inside the interval.
//!
//! The wire unit is the model's `strokeScale * step`; the caller passes the
//! precision it will encode with. Nothing here touches a device.

/// Supplier floor for actuation travel.
pub const TRAVEL_MIN_MM: f32 = 0.1;
/// Supplier ceiling for actuation travel — global, not per model.
pub const TRAVEL_MAX_MM: f32 = 3.3;
/// Default step when a model declares no `travelSetting.travel.step`.
pub const TRAVEL_STEP_MM: f32 = 0.005;

/// Why a travel setting or value was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum TravelError {
    /// The setting's interval is outside the supplier's global envelope.
    SettingOutsideCap { min: f32, max: f32 },
    /// The step is not positive and finite.
    BadStep { step: f32 },
    /// The default is outside the setting's own interval.
    DefaultOutside { value: f32, min: f32, max: f32 },
    /// A value is outside the setting's interval.
    OutOfRange { value: f32, min: f32, max: f32 },
    /// A value is inside the interval but not on the step grid.
    OffStep { value: f32, step: f32 },
    /// A value is not a finite number.
    NotFinite { value: f32 },
}

impl std::fmt::Display for TravelError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TravelError::SettingOutsideCap { min, max } => write!(
                out,
                "travel setting {min:.3}..={max:.3} mm is outside the global \
                 {TRAVEL_MIN_MM:.3}..={TRAVEL_MAX_MM:.3} mm cap"
            ),
            TravelError::BadStep { step } => {
                write!(out, "travel step {step:.4} mm is not a positive step")
            }
            TravelError::DefaultOutside { value, min, max } => write!(
                out,
                "travel default {value:.3} mm is outside {min:.3}..={max:.3} mm"
            ),
            TravelError::OutOfRange { value, min, max } => {
                write!(out, "travel {value:.3} mm is outside {min:.3}..={max:.3} mm")
            }
            TravelError::OffStep { value, step } => {
                write!(out, "travel {value:.3} mm is not a multiple of {step:.4} mm")
            }
            TravelError::NotFinite { value } => {
                write!(out, "travel {value} is not a finite number of millimetres")
            }
        }
    }
}

impl std::error::Error for TravelError {}

/// A model's actuation-travel limits (`travelSetting.travel`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TravelSetting {
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub down_default: Option<f32>,
    pub default: Option<f32>,
}

impl TravelSetting {
    /// The supplier default: `0.1..=3.3`, step `0.005`, default 2.0.
    pub fn vendor_default() -> Self {
        TravelSetting {
            min: TRAVEL_MIN_MM,
            max: TRAVEL_MAX_MM,
            step: TRAVEL_STEP_MM,
            down_default: Some(2.0),
            default: Some(2.0),
        }
    }

    /// Build from a record's `travelSetting.travel`.
    ///
    /// The record may widen `min` below 0.1 or declare `max > 3.3`; the global
    /// cap wins, so the interval is clamped into `0.1..=3.3`. A record with no
    /// `step` keeps the `0.005` default. A model *step* is honoured because the
    /// supplier's own records use both `0.005` and `0.01`.
    pub fn from_model(
        min: f32,
        max: f32,
        step: Option<f32>,
        down_default: Option<f32>,
        default: Option<f32>,
    ) -> Result<Self, TravelError> {
        if !min.is_finite() || !max.is_finite() {
            return Err(TravelError::NotFinite {
                value: if min.is_finite() { max } else { min },
            });
        }
        if min > max {
            return Err(TravelError::SettingOutsideCap { min, max });
        }
        let step = step.unwrap_or(TRAVEL_STEP_MM);
        if !step.is_finite() || step <= 0.0 {
            return Err(TravelError::BadStep { step });
        }
        let setting = TravelSetting {
            min: min.max(TRAVEL_MIN_MM).min(TRAVEL_MAX_MM),
            max: max.min(TRAVEL_MAX_MM).max(TRAVEL_MIN_MM),
            step,
            down_default,
            default,
        };
        setting.validate()?;
        Ok(setting)
    }

    /// Check the setting itself: cap, positive step, defaults in range.
    pub fn validate(&self) -> Result<(), TravelError> {
        if !self.step.is_finite() || self.step <= 0.0 {
            return Err(TravelError::BadStep { step: self.step });
        }
        if self.min < TRAVEL_MIN_MM - 1e-6 || self.max > TRAVEL_MAX_MM + 1e-6 {
            return Err(TravelError::SettingOutsideCap {
                min: self.min,
                max: self.max,
            });
        }
        if self.min > self.max {
            return Err(TravelError::SettingOutsideCap {
                min: self.min,
                max: self.max,
            });
        }
        for value in [self.down_default, self.default].into_iter().flatten() {
            if !(self.min - 1e-6..=self.max + 1e-6).contains(&value) {
                return Err(TravelError::DefaultOutside {
                    value,
                    min: self.min,
                    max: self.max,
                });
            }
        }
        Ok(())
    }

    /// Is `mm` on the setting's grid (up to float noise)?
    pub fn is_on_step(&self, mm: f32) -> bool {
        if !mm.is_finite() || !(self.step > 0.0) {
            return false;
        }
        let k = mm / self.step;
        (k - k.round()).abs() < 1e-3
    }

    /// Accept `mm` and return the wire count `round(mm / step)`.
    pub fn check(&self, mm: f32) -> Result<u32, TravelError> {
        if !mm.is_finite() {
            return Err(TravelError::NotFinite { value: mm });
        }
        if mm < self.min - 1e-6 || mm > self.max + 1e-6 {
            return Err(TravelError::OutOfRange {
                value: mm,
                min: self.min,
                max: self.max,
            });
        }
        if !self.is_on_step(mm) {
            return Err(TravelError::OffStep {
                value: mm,
                step: self.step,
            });
        }
        Ok((mm / self.step).round() as u32)
    }

    /// The value the dialog opens on (`default`, else `downDefault`, else 2.0).
    pub fn opening_default(&self) -> f32 {
        self.default
            .or(self.down_default)
            .unwrap_or(2.0)
            .clamp(self.min, self.max)
    }
}
