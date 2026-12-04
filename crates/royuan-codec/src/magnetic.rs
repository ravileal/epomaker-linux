//! The magnetic-switch block: per-key travel (the actuation point), in millimetres.
//!
//! A HE-family board stores its magnetic settings as one flat block per *field*,
//! two bytes per key, addressed by `SET_MULTI_MAGNETISM` (`0x65`) /
//! `GET_MULTI_MAGNETISM` (`0xE5`). This module models that block end to end —
//! decode a 56-byte page, encode the whole block back into `0x65` frames — with
//! no I/O and no HID handle.
//!
//! # Where the facts come from
//!
//! Line numbers are `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js`, the
//! beautified `rongyuan-v1` base class. The HE65 V2's own class extends it
//! (`he65v2_class.pretty.js:7`: `class e extends t`, imported from
//! `./1ce4de03.js`), and its record lives in the device table
//! `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js`.
//!
//! * **Opcodes.** `FEA_CMD_SET_MULTI_MAGNETISM = 101` (`0x65`, `:65`) and
//!   `FEA_CMD_GET_MULTI_MAGNETISM = 229` (`0xE5`, `:82`). They are the
//!   `GET = SET | 0x80` pair the rest of the crate already relies on.
//! * **The `sub` byte is the vendor's own enum** (`st`, `:28`), and its values
//!   are *not* contiguous: the seven travel fields are `0, 1, 2, 3, 4, 6, 251`,
//!   wedged between bookkeeping fields (`5` MT hold time, `7` key mode, `8`/`9`/
//!   `10` DKS/Snap flags, `252` switch type, `254`/`255` single-key writes).
//!   The same numbers appear as literals in the dispatch of
//!   `setMagnetismInfoSimple` (`:1182-1215`) and `setMultiMagnetismInfo`
//!   (`:1042-1067`, `:1118-1134`), so there is no doubt about the mapping.
//! * **Keys per sub** is `Math.ceil(this.defaultMatrix.length / 4)` — one row of
//!   the 4-byte key matrix per key, exactly the expression used both when
//!   writing (`:1036`) and when reading (`:850-851`). For the HE65 V2
//!   (`record_3417` in `index.e985458e.js:365`: `vid:12625, pid:20528`,
//!   name `ry5088_MLCY_EPOMAKERHE65Pro`, `displayName:"HE65 V2"`) that class is
//!   `Ry5088_MLCY_EPOMAKERHE65Pro`, whose `defaultMatrix` has **512** numbers
//!   (`he65v2_class.pretty.js:8`), i.e. **128 keys per sub**. 68 of those rows
//!   carry a code in column 2, one is a layer marker (`[10,1,0,0]`) and 59 are
//!   all-zero padding — and the vendor still transmits all 128 slots, which is
//!   why
//!   `_decodeMagnetismKeyModes` slices DKS flags as `slice(g*128, (g+1)*128)`
//!   (`:899`) and why every per-field array in the writer has length 128.
//! * **Each key is two bytes, little-endian.** `_decodeMultiMagnetismTwoByteList`
//!   (`:842-848`) folds the reply in pairs with `t[i] | t[i+1] << 8`, and the
//!   writer (`:1103-1113`) stores `x & 255` then `x >> 8`. So the block is
//!   `2 × 128 = 256` bytes per field.
//! * **The write frame** is 8 header bytes then 56 payload bytes (`:1024-1034`):
//!   `[0x65, sub, 1, page, last, 0, 0, ck]`, the payload a `slice(page*56,
//!   (page+1)*56)` of the per-field byte array, `last` set only when
//!   `page === pageCount - 1`. 256 bytes therefore take **5 frames** (56×4 + 32),
//!   and the checksum is the crate's usual `0xFF - sum(bytes 0..=6)` at byte 7.
//! * **The read side is asymmetric.** `_getMulitMagnetismCMD` appends each
//!   reply *whole* (`:838`), so a read page is the full 64-byte report and four
//!   pages carry the 256-byte field. The same line proves the reply is
//!   `Bare`-framed: for `sub = 254` the vendor treats a reply whose first bytes
//!   echo `E5 FE 01 page` as a failed page, i.e. a real page starts with data at
//!   byte 0 — the [`crate::read::ReplyLayout::Bare`] convention this crate
//!   already documents for `GET_MULTI_MAGNETISM`.
//! * **Millimetre → wire.** `get磁轴行程步进倍数` (`:108-121`) maps
//!   `magneticSwitchPrecision` to `0.01mm → 100`, `0.005mm → 200`,
//!   `0.001mm → 1000`; the base class defaults to `"0.01mm"` (`:33`).
//! * **The empty-value convention.** Every field array is built as
//!   `"travel" in i ? i.travel * step : 0` (`:1043-1051`), and the writer pads a
//!   field it has no value for with a model default (`200` travel, `280` lift,
//!   `30` dead zone, `:1122-1131`). Zero on the wire therefore means "not set",
//!   and [`MagneticBlock::decode`] reads it back as `None`.
//!
//! # The unread-key sentinel (measured on hardware)
//!
//! On the real HE65 V2 (`3151:5030`, gen2) a `0xE5` read of `sub 0` (travel)
//! returned **`0xFFFF` at key 126**: 65535 raw counts, which the 0.01 mm
//! precision turns into 655.35 mm. That is not a travel — it is the board's
//! "this slot is not populated / could not be read" sentinel. The old decoder
//! range-checked it like any other value and refused the whole read
//! (`magnetic sub 0 has value 655.35 at key 126, outside 0.10..=4.00 mm`).
//! The fake-firmware backends never produced `0xFFFF`, which is why the tests
//! passed while the hardware failed.
//!
//! [`MagneticBlock::decode`] and [`decode_page`] now treat **both** `0xFFFF`
//! and `0x0000` as `None` ("not read / not populated"): zero is the vendor's
//! own "no value" and is already below the 0.1 mm floor. Every other count
//! (`1..=65534`) still goes through the normal `0.1..=4.0 mm` check and is
//! refused with the same message as before.
//!
//! Because `None` must never be written back as an invented zero, decode also
//! remembers the *raw* count behind every `None` (see
//! [`MagneticBlock::raw_count`]). [`MagneticBlock::encode`] re-emits that raw
//! count byte for byte, so re-sending a page that contains holes preserves
//! them. A `None` with no remembered raw count is only written as `0` when the
//! block carries no raw reading at all (a synthetic/empty base); once real
//! bytes are present, a missing raw count is refused with
//! [`MagneticError::UnsetKey`] instead of silently zeroing the key.
//!
//! # Ranges and quantisation
//!
//! The vendor's per-device `travelSetting` is a *UI* limit, not a wire limit.
//! The HE65 V2 record has none (`record_3417_minified.txt`), so the app falls
//! back to `Vd = 3.3` for the maximum and `.1` for the minimum
//! (`index.e985458e.js:487`, `选中按键行程最大值`), while the same function
//! returns `4` for boards whose reported version is below `768` and the axle
//! table can reach 4.0 mm (the HE65 Mag record next door, `index.e985458e.js:365`,
//! declares `travel:{min:.1,max:4,…}`). This module keeps the physical envelope
//! — **0.1 ..= 4.0 mm** for the five travel fields, **0.0 ..= 1.0 mm** for the
//! two dead zones — as [`MmRange`] values, so a caller with a tighter UI limit
//! can check against it without touching the codec.
//!
//! The wire only holds multiples of the step, so a millimetre value is
//! *quantised*: [`mm_to_counts`] rounds half away from zero and the round trip
//! returns the nearest grid point, not necessarily the exact input. Values off
//! the grid are legal (the vendor's own UI hands over `f32` from a slider); they
//! just come back snapped.
//!
//! # What this module does not do
//!
//! * It does not decide *which* keys exist: a block always carries exactly
//!   `model.keys` slots, like the vendor's own arrays.
//! * It does not touch `sub = 5/7/8/9/10/252` (MT time, key mode, DKS/Snap
//!   flags, switch type). Those are byte-per-key or nested blocks with their own
//!   shapes; only the seven millimetre fields are modelled here.
//! * It does not talk to a device. Everything below is bytes in, bytes out.

use crate::frame::{checksum_bit7, Report, REPORT_LEN};
use std::collections::BTreeMap;

/// Payload bytes a `0x65` frame carries after its 8-byte header
/// (`base_1ce4de03.pretty.js:1028-1031`, `slice(R*56, (R+1)*56)`).
pub const MAGNETIC_PAGE_PAYLOAD: usize = 56;

/// Header bytes in front of every `0x65` frame.
pub const MAGNETIC_HEADER_LEN: usize = 8;

/// `FEA_CMD_SET_MULTI_MAGNETISM` (`base_1ce4de03.pretty.js:65`).
pub const MAGNETIC_SET_OPCODE: u8 = 0x65;

/// `FEA_CMD_GET_MULTI_MAGNETISM` (`base_1ce4de03.pretty.js:82`).
pub const MAGNETIC_GET_OPCODE: u8 = 0xE5;

/// Keys per sub on the HE65 V2: `ceil(512 / 4)` (`base_1ce4de03.pretty.js:1036`).
pub const HE65_V2_KEYS: u16 = 128;

/// Bytes a field occupies on the wire: two per key.
pub const HE65_V2_BLOCK_BYTES: usize = 2 * HE65_V2_KEYS as usize;

/// How many millimetres one wire count is worth (`get磁轴行程步进倍数`,
/// `base_1ce4de03.pretty.js:108-121`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Precision {
    /// `magneticSwitchPrecision = "0.01mm"` → `× 100`. The base-class default
    /// (`base_1ce4de03.pretty.js:33`).
    Mm0_01,
    /// `"0.005mm"` → `× 200`.
    Mm0_005,
    /// `"0.001mm"` → `× 1000`.
    Mm0_001,
}

impl Precision {
    /// The multiplier the vendor applies to a millimetre value.
    pub fn step(self) -> u16 {
        match self {
            Precision::Mm0_01 => 100,
            Precision::Mm0_005 => 200,
            Precision::Mm0_001 => 1000,
        }
    }

    /// The vendor's own spelling of this precision.
    pub fn vendor_name(self) -> &'static str {
        match self {
            Precision::Mm0_01 => "0.01mm",
            Precision::Mm0_005 => "0.005mm",
            Precision::Mm0_001 => "0.001mm",
        }
    }

    /// How many millimetres a single count covers.
    pub fn mm_per_count(self) -> f32 {
        1.0 / self.step() as f32
    }

    /// Inverse of [`Precision::step`].
    pub fn from_step(step: u16) -> Option<Precision> {
        match step {
            100 => Some(Precision::Mm0_01),
            200 => Some(Precision::Mm0_005),
            1000 => Some(Precision::Mm0_001),
            _ => None,
        }
    }
}

/// A closed millimetre interval.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MmRange {
    pub min: f32,
    pub max: f32,
}

impl MmRange {
    /// Travel, lift and both RT points: the vendor's widest envelope
    /// (0.1 lower bound, 4.0 upper bound — see the module docs).
    pub const TRAVEL: MmRange = MmRange { min: 0.1, max: 4.0 };
    /// The vendor's *UI* envelope for the actuation travel
    /// (`travel:{min:.1,max:3.3,step:.005}`, `index.e985458e.js:365`, `Vd=3.3`
    /// at `:487`). It is stricter than [`MmRange::TRAVEL`] on purpose: the wire
    /// accepts 4.0, the supplier's dialog does not.
    pub const VENDOR_TRAVEL: MmRange = MmRange { min: 0.1, max: 3.3 };
    /// Dead zones start at zero (`deadzone:{min:0,max:1}` in the device
    /// records, e.g. `index.e985458e.js:365`).
    pub const DEAD_ZONE: MmRange = MmRange { min: 0.0, max: 1.0 };

    /// Is `mm` inside the interval? NaN is never inside.
    pub fn contains(self, mm: f32) -> bool {
        mm.is_finite() && mm >= self.min && mm <= self.max
    }

    /// `"0.10..=4.00"` — the spelling the error message uses.
    pub fn label(self) -> String {
        format!("{:.2}..={:.2}", self.min, self.max)
    }
}

/// Smallest millimetre increment the vendor's travel dialog accepts
/// (`step:.005`, `index.e985458e.js:365`).
pub const TRAVEL_STEP_MM: f32 = 0.005;

/// Is `mm` an exact multiple of `step` (up to float noise)?
///
/// The wire only holds multiples of the model's precision, so a value that is
/// not on the grid would be silently rounded by [`mm_to_counts`].
pub fn is_on_step(mm: f32, step: f32) -> bool {
    if !mm.is_finite() || !(step > 0.0) {
        return false;
    }
    let k = mm / step;
    (k - k.round()).abs() < 1e-4
}

/// One millimetre-valued field of the block, in the vendor's own numbering.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MagneticField {
    /// 触发行程 — the actuation point.
    Travel,
    /// 抬起行程 — the release point.
    Lift,
    /// RT触发行程 — rapid-trigger press point.
    RtPress,
    /// RT抬起行程 — rapid-trigger release point.
    RtLift,
    /// 动态键程的起始行程 — start of the dynamic travel.
    Dynamic,
    /// 死区 — dead zone.
    DeadZone,
    /// 顶部死区 — top dead zone (only on models the vendor gates, see
    /// `get支持顶部死区`, `base_1ce4de03.pretty.js:96`).
    TopDeadZone,
}

impl MagneticField {
    /// Every field this module models, in the order the vendor pushes them onto
    /// its write list (`base_1ce4de03.pretty.js:1042-1067`).
    pub const ALL: [MagneticField; 7] = [
        MagneticField::Travel,
        MagneticField::Lift,
        MagneticField::RtPress,
        MagneticField::RtLift,
        MagneticField::DeadZone,
        MagneticField::Dynamic,
        MagneticField::TopDeadZone,
    ];

    /// The `sub` byte of this field, verbatim from the vendor enum
    /// (`base_1ce4de03.pretty.js:28`).
    pub fn sub(self) -> u8 {
        match self {
            MagneticField::Travel => 0,
            MagneticField::Lift => 1,
            MagneticField::RtPress => 2,
            MagneticField::RtLift => 3,
            MagneticField::Dynamic => 4,
            MagneticField::DeadZone => 6,
            MagneticField::TopDeadZone => 251,
        }
    }

    /// Inverse of [`MagneticField::sub`]; `None` for the bookkeeping subs.
    pub fn from_sub(sub: u8) -> Option<MagneticField> {
        match sub {
            0 => Some(MagneticField::Travel),
            1 => Some(MagneticField::Lift),
            2 => Some(MagneticField::RtPress),
            3 => Some(MagneticField::RtLift),
            4 => Some(MagneticField::Dynamic),
            6 => Some(MagneticField::DeadZone),
            251 => Some(MagneticField::TopDeadZone),
            _ => None,
        }
    }

    /// The JSON key the vendor's device state uses (`travel`, `liftTravel`, …).
    pub fn name(self) -> &'static str {
        match self {
            MagneticField::Travel => "travel",
            MagneticField::Lift => "liftTravel",
            MagneticField::RtPress => "firePressTravel",
            MagneticField::RtLift => "fireLiftTravel",
            MagneticField::Dynamic => "dynamicTravel",
            MagneticField::DeadZone => "deadZoneTravel",
            MagneticField::TopDeadZone => "topDeadZoneTravel",
        }
    }

    /// The vendor's Chinese label, for logs that must match their UI.
    pub fn vendor_name(self) -> &'static str {
        match self {
            MagneticField::Travel => "触发行程",
            MagneticField::Lift => "抬起行程",
            MagneticField::RtPress => "RT触发行程",
            MagneticField::RtLift => "RT抬起行程",
            MagneticField::Dynamic => "动态键程的起始行程",
            MagneticField::DeadZone => "死区",
            MagneticField::TopDeadZone => "顶部死区",
        }
    }

    /// The millimetre interval this field must stay inside.
    pub fn range(self) -> MmRange {
        match self {
            MagneticField::DeadZone | MagneticField::TopDeadZone => MmRange::DEAD_ZONE,
            _ => MmRange::TRAVEL,
        }
    }
}

/// Why a magnetic block could not be built, encoded or decoded.
///
/// Kept local to this module (rather than added to [`crate::Error`]) because the
/// range variants carry the field and its interval, which the generic error
/// enum has no slot for.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum MagneticError {
    #[error("magnetic {field} is {value:.2} mm, outside {min:.2}..={max:.2} mm")]
    Range {
        field: &'static str,
        value: f32,
        min: f32,
        max: f32,
    },

    #[error("magnetic {field} is {value}, not a finite number of millimetres")]
    NotFinite { field: &'static str, value: f32 },

    #[error("magnetic block has {got} keys, the model has {expected}")]
    KeyCount { got: usize, expected: usize },

    #[error("magnetic key index {index} is outside the model's {keys} keys")]
    Index { index: u16, keys: u16 },

    #[error("magnetic key index {index} appears twice")]
    Duplicate { index: u16 },

    #[error("magnetic {field} is not supported by this model")]
    Unsupported { field: &'static str },

    #[error("magnetic value is {counts} counts, more than 16 bits hold")]
    Overflow { counts: u32 },

    #[error("magnetic frame starts with {got:#04x}, expected {expected:#04x}")]
    Opcode { got: u8, expected: u8 },

    #[error("magnetic frame mode is {got}, a paged block uses mode 1")]
    Mode { got: u8 },

    #[error("magnetic frame checksum is {found:#04x}, bytes give {expected:#04x}")]
    Checksum { found: u8, expected: u8 },

    #[error("magnetic sub {sub} pages are missing, repeated or out of order")]
    PageOrder { sub: u8 },

    #[error("magnetic sub {sub} has no page flagged last")]
    MissingLast { sub: u8 },

    #[error("magnetic sub {sub} carries {got} bytes, the model needs {expected}")]
    ShortPayload {
        sub: u8,
        got: usize,
        expected: usize,
    },

    #[error("magnetic sub {sub} has value {value} at key {index}, outside {range} mm")]
    DecodedRange {
        sub: u8,
        index: u16,
        value: f32,
        range: String,
    },

    /// A key that decoded as `None` (sentinel or zero) has no remembered raw
    /// count, while the block *does* carry raw bytes from a read. Writing `0`
    /// here would overwrite a slot whose real byte value was lost, so encode
    /// refuses instead of inventing one.
    #[error(
        "magnetic {field} at key {index} has no value and no raw reading to preserve; refusing to write 0"
    )]
    UnsetKey { field: &'static str, index: u16 },

    #[error("magnetic block has no page to encode")]
    Empty,
}

/// Turn a millimetre value into the wire count, rounding half away from zero.
///
/// Refuses a non-finite or negative value and a count that does not fit 16 bits,
/// so nothing silently truncates.
pub fn mm_to_counts(mm: f32, precision: Precision) -> Result<u16, MagneticError> {
    if !mm.is_finite() {
        return Err(MagneticError::NotFinite {
            field: "value",
            value: mm,
        });
    }
    let scaled = mm * precision.step() as f32;
    if scaled < 0.0 {
        return Err(MagneticError::Range {
            field: "value",
            value: mm,
            min: 0.0,
            max: u16::MAX as f32 / precision.step() as f32,
        });
    }
    // `+ 0.5` then truncate: half away from zero for non-negative values, and
    // immune to the `as u16` saturating cast hiding an overflow.
    let rounded = (scaled + 0.5).floor();
    if rounded > u16::MAX as f32 {
        return Err(MagneticError::Overflow {
            counts: rounded as u32,
        });
    }
    Ok(rounded as u16)
}

/// Turn a wire count back into millimetres. `0` stays `0.0`; callers that treat
/// zero as "unset" do so themselves (see [`MagneticBlock::decode`]).
pub fn counts_to_mm(counts: u16, precision: Precision) -> f32 {
    counts as f32 / precision.step() as f32
}

/// Is this wire count a "no value" sentinel rather than a millimetre reading?
///
/// `0x0000` is the vendor's "not set" padding, and `0xFFFF` is what the real
/// HE65 V2 returned at key 126 (65535 counts → 655.35 mm, far below the physical
/// floor of 0.1 mm). Both decode to `None`; `1..=65534` are real counts and are
/// range-checked.
pub fn is_unset_count(counts: u16) -> bool {
    matches!(counts, 0 | u16::MAX)
}

/// One key's millimetre settings. Every field is optional: no model fills all of
/// them, and a field the board leaves at zero comes back as `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MagneticKey {
    /// Position in the model's `defaultMatrix` (`0 .. model.keys`). The vendor's
    /// `findIndexInDefaultMatrix` is what produces this number
    /// (`base_1ce4de03.pretty.js:1037-1040`).
    pub index: u16,
    /// 触发行程, `sub 0`.
    pub travel_mm: Option<f32>,
    /// 抬起行程, `sub 1`.
    pub lift_mm: Option<f32>,
    /// RT触发行程, `sub 2`.
    pub rt_press_mm: Option<f32>,
    /// RT抬起行程, `sub 3`.
    pub rt_lift_mm: Option<f32>,
    /// 死区, `sub 6`.
    pub dead_zone_mm: Option<f32>,
    /// 动态键程的起始行程, `sub 4`.
    pub dynamic_mm: Option<f32>,
    /// 顶部死区, `sub 251`.
    pub top_dead_zone_mm: Option<f32>,
}

impl MagneticKey {
    /// An empty key at `index`.
    pub fn new(index: u16) -> Self {
        MagneticKey {
            index,
            ..MagneticKey::default()
        }
    }

    /// Read one field.
    pub fn get(&self, field: MagneticField) -> Option<f32> {
        match field {
            MagneticField::Travel => self.travel_mm,
            MagneticField::Lift => self.lift_mm,
            MagneticField::RtPress => self.rt_press_mm,
            MagneticField::RtLift => self.rt_lift_mm,
            MagneticField::DeadZone => self.dead_zone_mm,
            MagneticField::Dynamic => self.dynamic_mm,
            MagneticField::TopDeadZone => self.top_dead_zone_mm,
        }
    }

    /// Write one field, checking it against the field's [`MmRange`].
    pub fn set(&mut self, field: MagneticField, mm: Option<f32>) -> Result<(), MagneticError> {
        if let Some(value) = mm {
            let range = field.range();
            if !value.is_finite() {
                return Err(MagneticError::NotFinite {
                    field: field.name(),
                    value,
                });
            }
            if !range.contains(value) {
                return Err(MagneticError::Range {
                    field: field.name(),
                    value,
                    min: range.min,
                    max: range.max,
                });
            }
        }
        match field {
            MagneticField::Travel => self.travel_mm = mm,
            MagneticField::Lift => self.lift_mm = mm,
            MagneticField::RtPress => self.rt_press_mm = mm,
            MagneticField::RtLift => self.rt_lift_mm = mm,
            MagneticField::DeadZone => self.dead_zone_mm = mm,
            MagneticField::Dynamic => self.dynamic_mm = mm,
            MagneticField::TopDeadZone => self.top_dead_zone_mm = mm,
        }
        Ok(())
    }

    /// Builder form of [`MagneticKey::set`], for tests and fixtures.
    pub fn with(mut self, field: MagneticField, mm: f32) -> Result<Self, MagneticError> {
        self.set(field, Some(mm))?;
        Ok(self)
    }

    /// True when no field is set.
    pub fn is_empty(&self) -> bool {
        MagneticField::ALL.iter().all(|f| self.get(*f).is_none())
    }
}

/// What a given board supports: how many key slots its block has, its wire
/// precision, and whether it carries the 顶部死区 field.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MagneticModel {
    pub keys: u16,
    pub precision: Precision,
    /// `get支持顶部死区` (`base_1ce4de03.pretty.js:96`) gates `sub 251` on the
    /// reported version being at least 1024. The codec cannot know that without
    /// I/O, so the caller turns it on once the board says so.
    pub top_dead_zone: bool,
}

impl MagneticModel {
    /// The HE65 V2 (`3151:5030`): 128 slots, 0.01 mm steps, no top dead zone
    /// until the board's version says otherwise.
    pub const HE65_V2: MagneticModel = MagneticModel {
        keys: HE65_V2_KEYS,
        precision: Precision::Mm0_01,
        top_dead_zone: false,
    };

    /// Same board, with the optional field enabled.
    pub fn with_top_dead_zone(mut self, on: bool) -> Self {
        self.top_dead_zone = on;
        self
    }

    /// The fields this model writes, in vendor write order.
    pub fn fields(&self) -> Vec<MagneticField> {
        MagneticField::ALL
            .iter()
            .copied()
            .filter(|f| *f != MagneticField::TopDeadZone || self.top_dead_zone)
            .collect()
    }

    /// Bytes one field occupies: two per key.
    pub fn block_bytes(&self) -> usize {
        2 * self.keys as usize
    }

    /// `0x65` frames one field needs: 56 payload bytes each.
    pub fn write_pages(&self) -> usize {
        self.block_bytes().div_ceil(MAGNETIC_PAGE_PAYLOAD)
    }
}

/// The whole block: every key slot of a model, in key order.
///
/// Equality compares the model and the decoded values only: `raw` is the
/// transmission memory behind a `None` (see [`MagneticBlock::raw_count`]) and
/// two blocks that read the same millimetres are the same block even if one
/// remembers the sentinel bytes that produced them.
#[derive(Clone, Debug)]
pub struct MagneticBlock {
    pub model: MagneticModel,
    pub keys: Vec<MagneticKey>,
    /// Wire count behind every key that decoded as `None` (`0x0000` or
    /// `0xFFFF`), so [`MagneticBlock::encode`] can resend the exact byte.
    raw: BTreeMap<(u16, MagneticField), u16>,
}

impl PartialEq for MagneticBlock {
    fn eq(&self, other: &Self) -> bool {
        self.model == other.model && self.keys == other.keys
    }
}

impl MagneticBlock {
    /// Build a block, normalising key order and refusing anything the model
    /// cannot carry.
    ///
    /// # Ordering
    ///
    /// Keys are sorted by `index` here, once. A block is a set of key slots, not
    /// a sequence, and the vendor itself indexes by
    /// `findIndexInDefaultMatrix` rather than by position in the caller's list —
    /// so sorting is the faithful normalisation, and two blocks with the same
    /// keys in different orders encode to identical frames. A duplicate index is
    /// a refusal: the vendor's `s[_] = c` loop would silently keep the last one.
    pub fn new(model: MagneticModel, mut keys: Vec<MagneticKey>) -> Result<Self, MagneticError> {
        if keys.len() != model.keys as usize {
            return Err(MagneticError::KeyCount {
                got: keys.len(),
                expected: model.keys as usize,
            });
        }
        keys.sort_by_key(|key| key.index);
        for pair in keys.windows(2) {
            if pair[0].index == pair[1].index {
                return Err(MagneticError::Duplicate {
                    index: pair[0].index,
                });
            }
        }
        let block = MagneticBlock {
            model,
            keys,
            raw: BTreeMap::new(),
        };
        block.validate()?;
        Ok(block)
    }

    /// A block of `model.keys` empty slots.
    pub fn empty(model: MagneticModel) -> Self {
        MagneticBlock {
            model,
            keys: (0..model.keys).map(MagneticKey::new).collect(),
            raw: BTreeMap::new(),
        }
    }

    /// The key at `index`, if the slot exists in this block.
    pub fn key(&self, index: u16) -> Option<&MagneticKey> {
        self.keys.iter().find(|key| key.index == index)
    }

    /// The key at `index`, mutably.
    pub fn key_mut(&mut self, index: u16) -> Option<&mut MagneticKey> {
        self.keys.iter_mut().find(|key| key.index == index)
    }

    /// The raw wire count behind a key that decoded as `None` (`0x0000` or
    /// `0xFFFF`). `None` for keys with a real millimetre value and for keys
    /// that were never read from a board.
    pub fn raw_count(&self, index: u16, field: MagneticField) -> Option<u16> {
        self.raw.get(&(index, field)).copied()
    }

    /// Remember the raw count behind a `None`, so a later [`Self::encode`]
    /// resends the exact byte. [`Self::decode`] calls this for every zero and
    /// every `0xFFFF` it sees; callers merging a partial decode use it too.
    pub fn set_raw_count(&mut self, index: u16, field: MagneticField, counts: u16) {
        self.raw.insert((index, field), counts);
    }

    /// True when the block carries no raw sentinel memory at all: a synthetic
    /// block (empty base, hand-built fixture) rather than a board reading.
    pub fn has_raw_data(&self) -> bool {
        !self.raw.is_empty()
    }

    /// Drop every value and every raw count of one field, so encoding the
    /// block leaves that field out. Used when a plan edits only some fields
    /// and must not resend the others.
    pub fn clear_field(&mut self, field: MagneticField) {
        for key in &mut self.keys {
            let _ = key.set(field, None);
        }
        self.raw.retain(|(_, f), _| *f != field);
    }

    /// True when at least one field of `index` decoded from the *measured*
    /// `0xFFFF` sentinel: the board did not read that slot. Zero (`0x0000`) is
    /// the vendor's own "not set" and is `None` too, but is not flagged here.
    pub fn is_unread(&self, index: u16) -> bool {
        self.key(index)
            .map(|key| {
                MagneticField::ALL.iter().any(|field| {
                    key.get(*field).is_none()
                        && self.raw_count(index, *field) == Some(u16::MAX)
                })
            })
            .unwrap_or(false)
    }

    /// Bytes one field of this block occupies.
    pub fn block_bytes(&self) -> usize {
        self.model.block_bytes()
    }

    /// Re-check every slot and every field against the model.
    pub fn validate(&self) -> Result<(), MagneticError> {
        for key in &self.keys {
            if key.index >= self.model.keys {
                return Err(MagneticError::Index {
                    index: key.index,
                    keys: self.model.keys,
                });
            }
            for field in MagneticField::ALL {
                let Some(mm) = key.get(field) else { continue };
                if field == MagneticField::TopDeadZone && !self.model.top_dead_zone {
                    return Err(MagneticError::Unsupported {
                        field: field.name(),
                    });
                }
                let range = field.range();
                if !mm.is_finite() {
                    return Err(MagneticError::NotFinite {
                        field: field.name(),
                        value: mm,
                    });
                }
                if !range.contains(mm) {
                    return Err(MagneticError::Range {
                        field: field.name(),
                        value: mm,
                        min: range.min,
                        max: range.max,
                    });
                }
            }
        }
        Ok(())
    }

    /// Encode every field the block actually uses into `0x65` frames.
    ///
    /// One field at a time, in [`MagneticField::ALL`] order: the 128 counts are
    /// laid out little-endian (256 bytes) and cut into 56-byte pages, each page
    /// getting `[0x65, sub, 1, page, last, 0, 0, ck]` with `last` only on the
    /// final page — exactly the loop at `base_1ce4de03.pretty.js:1024-1034`.
    /// A field with no value anywhere in the block is skipped, mirroring the
    /// vendor's diff against `上一笔的磁轴数据`.
    ///
    /// # `None` is never invented as zero
    ///
    /// A key whose field is `None` but whose raw count was remembered by
    /// [`Self::decode`] is encoded with **that raw count** — `0xFFFF` stays
    /// `0xFFFF` byte for byte, so re-sending a page that contains unread slots
    /// does not populate them with an invented 0. A `None` with no remembered
    /// count is written as `0` only when the block carries no raw readings at
    /// all (an empty/synthetic base, where zero is the vendor's own "not set");
    /// on a block that does carry raw bytes it is refused with
    /// [`MagneticError::UnsetKey`].
    pub fn encode(&self) -> Result<Vec<Report>, MagneticError> {
        self.validate()?;
        let has_raw = self.has_raw_data();
        let mut frames = Vec::new();
        for field in self.model.fields() {
            let mut counts: Vec<u16> = vec![0; self.model.keys as usize];
            let mut used = false;
            for key in &self.keys {
                if let Some(mm) = key.get(field) {
                    counts[key.index as usize] = mm_to_counts(mm, self.model.precision)?;
                    used = true;
                } else if let Some(raw) = self.raw_count(key.index, field) {
                    counts[key.index as usize] = raw;
                    used = true;
                }
            }
            if !used {
                continue;
            }
            if has_raw {
                // The field is being sent and the block came from a board: every
                // hole must have a remembered raw byte. A hole without one was
                // never read, so writing 0 would overwrite an unknown slot.
                for key in &self.keys {
                    if key.get(field).is_none() && self.raw_count(key.index, field).is_none() {
                        return Err(MagneticError::UnsetKey {
                            field: field.name(),
                            index: key.index,
                        });
                    }
                }
            }
            let mut bytes = Vec::with_capacity(counts.len() * 2);
            for count in counts {
                bytes.extend_from_slice(&count.to_le_bytes());
            }
            frames.extend(encode_pages(field.sub(), &bytes)?);
        }
        Ok(frames)
    }

    /// Decode the `0x65` frames of a whole block.
    ///
    /// Frames for subs this model does not use (`5`, `7`, `8`, `9`, `10`, `252`)
    /// are ignored. A count of zero on the wire means "not set" — that is how the
    /// vendor writes an absent field (`base_1ce4de03.pretty.js:1043-1051`) — so
    /// it decodes to `None`. `0xFFFF` is the sentinel a real HE65 V2 returned
    /// for key 126 (see the module docs): it also decodes to `None`, not to
    /// 655.35 mm, and never fails the range check. Every other count is still
    /// validated against the field's interval and refused when outside it.
    ///
    /// Both sentinels are remembered via [`Self::set_raw_count`], so a later
    /// [`Self::encode`] resends the same bytes. The one visible consequence is
    /// that a dead zone of exactly `0.0` reads back as `None`; the wire cannot
    /// tell the two apart.
    pub fn decode(model: MagneticModel, frames: &[Report]) -> Result<Self, MagneticError> {
        let mut pages: BTreeMap<u8, Vec<(u8, bool, Vec<u8>)>> = BTreeMap::new();
        for frame in frames {
            if frame[0] != MAGNETIC_SET_OPCODE {
                return Err(MagneticError::Opcode {
                    got: frame[0],
                    expected: MAGNETIC_SET_OPCODE,
                });
            }
            if frame[2] != 1 {
                return Err(MagneticError::Mode { got: frame[2] });
            }
            let expected = checksum_bit7(frame);
            if frame[7] != expected {
                return Err(MagneticError::Checksum {
                    found: frame[7],
                    expected,
                });
            }
            pages.entry(frame[1]).or_default().push((
                frame[3],
                frame[4] != 0,
                frame[MAGNETIC_HEADER_LEN..REPORT_LEN].to_vec(),
            ));
        }

        let mut block = MagneticBlock::empty(model);
        for (sub, mut chunk) in pages {
            let Some(field) = MagneticField::from_sub(sub) else {
                continue;
            };
            if field == MagneticField::TopDeadZone && !model.top_dead_zone {
                continue;
            }
            chunk.sort_by_key(|(page, _, _)| *page);
            let mut payload = Vec::new();
            let mut last_seen = false;
            for (expected_page, (page, last, bytes)) in chunk.iter().enumerate() {
                if *page as usize != expected_page || last_seen {
                    return Err(MagneticError::PageOrder { sub });
                }
                last_seen = *last;
                payload.extend_from_slice(bytes);
            }
            if !last_seen {
                return Err(MagneticError::MissingLast { sub });
            }
            let expected_bytes = model.block_bytes();
            if payload.len() < expected_bytes {
                return Err(MagneticError::ShortPayload {
                    sub,
                    got: payload.len(),
                    expected: expected_bytes,
                });
            }
            for (index, pair) in payload[..expected_bytes].chunks_exact(2).enumerate() {
                let count = u16::from_le_bytes([pair[0], pair[1]]);
                if is_unset_count(count) {
                    // `0` is the vendor's "not set"; `0xFFFF` is what the real
                    // HE65 V2 returned at key 126. Both mean "no value", and
                    // both are remembered so encode can resend the exact byte.
                    block.set_raw_count(index as u16, field, count);
                    continue;
                }
                let mm = counts_to_mm(count, model.precision);
                let range = field.range();
                if !range.contains(mm) {
                    return Err(MagneticError::DecodedRange {
                        sub,
                        index: index as u16,
                        value: mm,
                        range: range.label(),
                    });
                }
                if let Some(key) = block.key_mut(index as u16) {
                    key.set(field, Some(mm))?;
                }
            }
        }
        Ok(block)
    }
}

/// Decode one page of one sub: the raw 56-byte (or shorter, for a last page)
/// payload, no header.
///
/// The value at position `n` belongs to key `page * 28 + n`; the page number is
/// not part of the payload, so a caller that wants absolute indices uses
/// [`MagneticBlock::decode`], which has the header.
///
/// `0x0000` and `0xFFFF` come back as `None` (unread/unpopulated — the sentinel
/// a real HE65 V2 returned at key 126). This helper drops the raw count, so use
/// [`MagneticBlock::decode`] when the bytes must survive a round trip.
pub fn decode_page(
    sub: u8,
    payload: &[u8],
    precision: Precision,
) -> Result<(Option<MagneticField>, Vec<Option<f32>>), MagneticError> {
    if payload.is_empty() {
        return Err(MagneticError::Empty);
    }
    if payload.len() > MAGNETIC_PAGE_PAYLOAD {
        return Err(MagneticError::ShortPayload {
            sub,
            got: payload.len(),
            expected: MAGNETIC_PAGE_PAYLOAD,
        });
    }
    if payload.len() % 2 != 0 {
        return Err(MagneticError::ShortPayload {
            sub,
            got: payload.len(),
            expected: payload.len() + 1,
        });
    }
    let field = MagneticField::from_sub(sub);
    let mut values = Vec::with_capacity(payload.len() / 2);
    for pair in payload.chunks_exact(2) {
        let count = u16::from_le_bytes([pair[0], pair[1]]);
        if is_unset_count(count) {
            values.push(None);
            continue;
        }
        let mm = counts_to_mm(count, precision);
        if let Some(field) = field {
            let range = field.range();
            if !range.contains(mm) {
                return Err(MagneticError::DecodedRange {
                    sub,
                    index: values.len() as u16,
                    value: mm,
                    range: range.label(),
                });
            }
        }
        values.push(Some(mm));
    }
    Ok((field, values))
}

/// Cut a field's bytes into `0x65` frames, 56 payload bytes each.
fn encode_pages(sub: u8, bytes: &[u8]) -> Result<Vec<Report>, MagneticError> {
    if bytes.is_empty() {
        return Err(MagneticError::Empty);
    }
    let pages = bytes.len().div_ceil(MAGNETIC_PAGE_PAYLOAD);
    let mut frames = Vec::with_capacity(pages);
    for page in 0..pages {
        let start = page * MAGNETIC_PAGE_PAYLOAD;
        let end = (start + MAGNETIC_PAGE_PAYLOAD).min(bytes.len());
        let mut frame: Report = [0u8; REPORT_LEN];
        frame[0] = MAGNETIC_SET_OPCODE;
        frame[1] = sub;
        frame[2] = 1;
        frame[3] = page as u8;
        frame[4] = u8::from(page + 1 == pages);
        frame[MAGNETIC_HEADER_LEN..MAGNETIC_HEADER_LEN + (end - start)]
            .copy_from_slice(&bytes[start..end]);
        frame[7] = checksum_bit7(&frame);
        frames.push(frame);
    }
    Ok(frames)
}
