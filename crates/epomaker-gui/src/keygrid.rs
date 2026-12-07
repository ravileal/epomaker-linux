//! The keymap grid, drawn with the vendor's own key geometry.
//!
//! The vendor app draws one SVG per model. [`crate::layouts`] carries the 17
//! tables extracted from those SVGs; the keymap screen picks one and paints
//! exactly its caps, so a model that was not extracted is never listed and a
//! key the table does not draw gets no invented position.
//!
//! The HE65 V2 below is the default table (`Keyboard_67_beat65`), verified
//! against a real capture; its measured constants stay here for that board.
//!
//! The vendor app draws this board from one SVG per model, named
//! `Keyboard_67_beat65` for the HE65 V2 (device `ry5088_MLCY_EPOMAKERHE65Pro`,
//! `keyLayout: "Common67_beat65"` in the vendor bundle). The SVG lives at
//! `re/vendor/app_v4/resources/app/dist/js/2053aac9.js` and its 66 key
//! rectangles were measured into `assets/layout-he65v2.json`:
//!
//! * canvas 746 × 236 px, one 1u key is 40 px, the pitch is 46 px (6 px gap),
//! * rows sit at y = 11, 57, 103, 149, 195,
//! * the top row ends at x = 689; the Delete/PageUp/PageDown column starts at
//!   x = 695 and only exists from the second row down,
//! * the bottom row has a real 20 px break between Fn (ends at 583) and the
//!   left arrow (starts at 603),
//! * the 67th element of the SVG is not a key: a rotary knob, `<circle
//!   id="Knob" cx="720" cy="26" r="26">`, which fills the top-right corner
//!   (right edge exactly on the 746 px canvas). It is read from the `knob`
//!   object of the same JSON and drawn with the key-cap face, but it owns no
//!   keymap slot.
//!
//! Those breaks are physical: the case has them on the real board. Nothing
//! here smooths them into a uniform fake grid.
//!
//! # Slots
//!
//! The layout JSON names the keys the way the SVG does (`Escape`, `ShiftRight`,
//! `PageUp`, …). The firmware addresses 128 slots per layer in its own matrix
//! order, which is not reading order. [`KEYS`] pairs every SVG name with the
//! slot whose captured HID usage names it, decoded from the real capture in
//! [`crate::layout::REAL_READ_HEX`]. Two entries of the old hand-guessed table
//! were wrong and are fixed here: slot 76 is Right Shift (HID 0xE5), not RGui,
//! and slot 88 (Page Down) belongs on the Z row, below Page Up (slot 87).
//!
//! Everything is plain data plus one painter call per key, so the geometry can
//! be asserted in a test without opening a window.

use std::sync::OnceLock;

use eframe::egui;
use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
};

use rust_i18n::t;

use crate::switch_type::SwitchKind;
use crate::theme::Theme;

/// Width of the vendor SVG canvas, in its own pixels.
pub const SVG_WIDTH: f32 = 746.0;
/// Height of the vendor SVG canvas, in its own pixels.
pub const SVG_HEIGHT: f32 = 236.0;
/// Centre-to-centre distance of two neighbouring 1u keys, in SVG pixels.
pub const PITCH: f32 = 46.0;
/// Side of a 1u key cap, in SVG pixels (pitch minus the 6 px gap).
pub const KEY: f32 = 40.0;
/// `y` of the first row, in SVG pixels.
pub const ROW0_Y: f32 = 11.0;
/// Rows of the 65% block.
pub const ROWS: usize = 5;

/// The vendor's extracted geometry, embedded so the drawing has no runtime
/// parser and no I/O. Kept in sync with `assets/layout-he65v2.json` by a test.
pub const LAYOUT_JSON: &str = include_str!("../assets/layout-he65v2.json");

/// One physical key: where the SVG puts it and which keymap slot it owns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridKey {
    /// Keymap slot, 0..128. This is the byte range the editor writes.
    pub slot: u8,
    /// Name used by the vendor SVG. Unique across the grid.
    pub name: &'static str,
    /// Left edge, in SVG pixels.
    pub x: f32,
    /// Top edge, in SVG pixels.
    pub y: f32,
    /// Width, in SVG pixels.
    pub w: f32,
    /// Height, in SVG pixels.
    pub h: f32,
    /// HID usage the real capture holds at `slot`; `0x0A` is the Fn special.
    pub usage: u8,
}

impl GridKey {
    /// Right edge, in SVG pixels.
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    /// Bottom edge, in SVG pixels.
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    /// Visual row, 0 = the number row.
    pub fn row(&self) -> u8 {
        (((self.y - ROW0_Y) / PITCH).round()).clamp(0.0, 4.0) as u8
    }
}

/// Slots a keymap layer addresses (`0x80`): every board this crate models
/// publishes 128 four-byte slots per layer.
pub const SLOT_COUNT: usize = 128;

/// The 66 keys of the HE65 V2, in the vendor SVG's order: rows top to bottom,
/// left to right. The three volume zones above the navigation column are the
/// knob, not keys, and stay out of the grid.
pub const KEYS: &[GridKey] = &[
    GridKey { slot:  1, name: "Escape", x: 1.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x29 },
    GridKey { slot:  7, name: "Digit1", x: 47.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x1E },
    GridKey { slot: 13, name: "Digit2", x: 93.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x1F },
    GridKey { slot: 19, name: "Digit3", x: 139.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x20 },
    GridKey { slot: 25, name: "Digit4", x: 185.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x21 },
    GridKey { slot: 31, name: "Digit5", x: 231.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x22 },
    GridKey { slot: 37, name: "Digit6", x: 277.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x23 },
    GridKey { slot: 43, name: "Digit7", x: 323.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x24 },
    GridKey { slot: 49, name: "Digit8", x: 369.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x25 },
    GridKey { slot: 55, name: "Digit9", x: 415.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x26 },
    GridKey { slot: 61, name: "Digit0", x: 461.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x27 },
    GridKey { slot: 67, name: "Minus", x: 507.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x2D },
    GridKey { slot: 73, name: "Equal", x: 553.0, y: 11.0, w: 40.0, h: 40.0, usage: 0x2E },
    GridKey { slot: 79, name: "Backspace", x: 599.0, y: 11.0, w: 90.0, h: 40.0, usage: 0x2A },
    GridKey { slot:  2, name: "Tab", x: 1.0, y: 57.0, w: 66.0, h: 40.0, usage: 0x2B },
    GridKey { slot:  8, name: "KeyQ", x: 73.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x14 },
    GridKey { slot: 14, name: "KeyW", x: 119.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x1A },
    GridKey { slot: 20, name: "KeyE", x: 165.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x08 },
    GridKey { slot: 26, name: "KeyR", x: 211.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x15 },
    GridKey { slot: 32, name: "KeyT", x: 257.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x17 },
    GridKey { slot: 38, name: "KeyY", x: 303.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x1C },
    GridKey { slot: 44, name: "KeyU", x: 349.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x18 },
    GridKey { slot: 50, name: "KeyI", x: 395.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x0C },
    GridKey { slot: 56, name: "KeyO", x: 441.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x12 },
    GridKey { slot: 62, name: "KeyP", x: 487.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x13 },
    GridKey { slot: 68, name: "BracketLeft", x: 533.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x2F },
    GridKey { slot: 74, name: "BracketRight", x: 579.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x30 },
    GridKey { slot: 80, name: "Backslash", x: 625.0, y: 57.0, w: 64.0, h: 40.0, usage: 0x31 },
    GridKey { slot: 86, name: "Delete", x: 695.0, y: 57.0, w: 40.0, h: 40.0, usage: 0x4C },
    GridKey { slot:  3, name: "CapsLock", x: 1.0, y: 103.0, w: 72.0, h: 40.0, usage: 0x39 },
    GridKey { slot:  9, name: "KeyA", x: 79.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x04 },
    GridKey { slot: 15, name: "KeyS", x: 125.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x16 },
    GridKey { slot: 21, name: "KeyD", x: 171.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x07 },
    GridKey { slot: 27, name: "KeyF", x: 217.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x09 },
    GridKey { slot: 33, name: "KeyG", x: 263.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x0A },
    GridKey { slot: 39, name: "KeyH", x: 309.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x0B },
    GridKey { slot: 45, name: "KeyJ", x: 355.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x0D },
    GridKey { slot: 51, name: "KeyK", x: 401.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x0E },
    GridKey { slot: 57, name: "KeyL", x: 447.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x0F },
    GridKey { slot: 63, name: "Semicolon", x: 493.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x33 },
    GridKey { slot: 69, name: "Quote", x: 539.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x34 },
    GridKey { slot: 81, name: "Enter", x: 585.0, y: 103.0, w: 104.0, h: 40.0, usage: 0x28 },
    GridKey { slot: 87, name: "PageUp", x: 695.0, y: 103.0, w: 40.0, h: 40.0, usage: 0x4B },
    GridKey { slot:  4, name: "ShiftLeft", x: 1.0, y: 149.0, w: 93.0, h: 40.0, usage: 0xE1 },
    GridKey { slot: 16, name: "KeyZ", x: 100.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x1D },
    GridKey { slot: 22, name: "KeyX", x: 146.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x1B },
    GridKey { slot: 28, name: "KeyC", x: 192.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x06 },
    GridKey { slot: 34, name: "KeyV", x: 238.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x19 },
    GridKey { slot: 40, name: "KeyB", x: 284.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x05 },
    GridKey { slot: 46, name: "KeyN", x: 330.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x11 },
    GridKey { slot: 52, name: "KeyM", x: 376.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x10 },
    GridKey { slot: 58, name: "Comma", x: 422.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x36 },
    GridKey { slot: 64, name: "Period", x: 468.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x37 },
    GridKey { slot: 70, name: "Slash", x: 514.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x38 },
    GridKey { slot: 76, name: "ShiftRight", x: 560.0, y: 149.0, w: 83.0, h: 40.0, usage: 0xE5 },
    GridKey { slot: 82, name: "ArrowUp", x: 649.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x52 },
    GridKey { slot: 88, name: "PageDown", x: 695.0, y: 149.0, w: 40.0, h: 40.0, usage: 0x4E },
    GridKey { slot:  5, name: "ControlLeft", x: 1.0, y: 195.0, w: 48.0, h: 40.0, usage: 0xE0 },
    GridKey { slot: 11, name: "MetaLeft", x: 55.0, y: 195.0, w: 48.0, h: 40.0, usage: 0xE3 },
    GridKey { slot: 17, name: "AltLeft", x: 109.0, y: 195.0, w: 48.0, h: 40.0, usage: 0xE2 },
    GridKey { slot: 41, name: "Space", x: 163.0, y: 195.0, w: 312.0, h: 40.0, usage: 0x2C },
    GridKey { slot: 65, name: "AltRight", x: 481.0, y: 195.0, w: 48.0, h: 40.0, usage: 0xE6 },
    GridKey { slot: 71, name: "Fn", x: 535.0, y: 195.0, w: 48.0, h: 40.0, usage: 0x0A },
    GridKey { slot: 77, name: "ArrowLeft", x: 603.0, y: 195.0, w: 40.0, h: 40.0, usage: 0x50 },
    GridKey { slot: 83, name: "ArrowDown", x: 649.0, y: 195.0, w: 40.0, h: 40.0, usage: 0x51 },
    GridKey { slot: 89, name: "ArrowRight", x: 695.0, y: 195.0, w: 40.0, h: 40.0, usage: 0x4F },
];

/// The 67th element of the vendor SVG: the rotary knob at the top-right of the
/// number row. It is hardware the firmware drives (volume / profile), so it
/// has no keymap slot and never enters the key selection; it is drawn only so
/// the measured canvas is complete and the corner is not blank.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knob {
    /// Centre `x`, in SVG pixels.
    pub cx: f32,
    /// Centre `y`, in SVG pixels.
    pub cy: f32,
    /// Radius, in SVG pixels.
    pub r: f32,
}

impl Knob {
    /// Id in the vendor SVG.
    pub const ID: &'static str = "Knob";
    /// Short, discreet legend drawn on the cap.
    pub const LABEL: &'static str = "botão";

    /// Left edge, in SVG pixels.
    pub fn left(&self) -> f32 {
        self.cx - self.r
    }
    /// Right edge, in SVG pixels.
    pub fn right(&self) -> f32 {
        self.cx + self.r
    }
    /// Top edge, in SVG pixels.
    pub fn top(&self) -> f32 {
        self.cy - self.r
    }
    /// Bottom edge, in SVG pixels.
    pub fn bottom(&self) -> f32 {
        self.cy + self.r
    }
    /// Diameter, in SVG pixels.
    pub fn diameter(&self) -> f32 {
        self.r * 2.0
    }
}

/// The measured `knob` of `assets/layout-he65v2.json`, kept as a fallback for
/// the (tested-against) case where the embedded JSON cannot be parsed.
pub const KNOB_FALLBACK: Knob = Knob {
    cx: 720.0,
    cy: 26.0,
    r: 26.0,
};

/// Keys that own a keymap slot: the 66 caps of the block.
pub const KEYMAP_KEYS: usize = KEYS.len();
/// Everything the SVG draws: the 66 caps plus the knob.
pub const ELEMENTS: usize = KEYMAP_KEYS + 1;

/// One of the three functions the vendor's knob record publishes.
///
/// The knob is hardware: none of the three owns a keymap slot. The vendor
/// record names them with consumer usages (`knobKeyCodes`), so the grid shows
/// the three zones and a click only fills the page's draft with that usage —
/// the write still goes through the one confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnobZone {
    /// Rotate counter-clockwise (volume down in the vendor record).
    CounterClockwise,
    /// The press in the middle (mute).
    Press,
    /// Rotate clockwise (volume up).
    Clockwise,
}

impl KnobZone {
    pub const ALL: [KnobZone; 3] = [
        KnobZone::CounterClockwise,
        KnobZone::Press,
        KnobZone::Clockwise,
    ];

    /// Screen-space angular sector, in degrees, y pointing down: the press is
    /// the top third, clockwise the right third, counter-clockwise the left.
    pub fn bounds(self) -> (f32, f32) {
        match self {
            KnobZone::Press => (-150.0, -30.0),
            KnobZone::Clockwise => (-30.0, 90.0),
            KnobZone::CounterClockwise => (90.0, 210.0),
        }
    }

    /// Which zone a point inside the knob falls in; `None` outside the circle.
    pub fn of(point: Pos2, center: Pos2, radius: f32) -> Option<KnobZone> {
        let delta = point - center;
        if delta.length() > radius || radius <= 0.0 {
            return None;
        }
        // 0..360, so every sector compares without a wrapping special case.
        let angle = delta.y.atan2(delta.x).to_degrees().rem_euclid(360.0);
        for zone in KnobZone::ALL {
            let (from, to) = zone.bounds();
            let from = from.rem_euclid(360.0);
            let to = to.rem_euclid(360.0);
            let inside = if from < to {
                angle >= from && angle < to
            } else {
                // The clockwise sector crosses 0°: it runs to 360 and 0..90.
                angle >= from || angle < to
            };
            if inside {
                return Some(zone);
            }
        }
        None
    }
}

/// One published knob function: which zone, its label and the consumer usage
/// the firmware emits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnobZoneSpec {
    pub zone: KnobZone,
    pub label: &'static str,
    /// Consumer-page usage, e.g. `0x00E9` Volume Increment.
    pub consumer: u16,
}

/// The three zones the HE65 V2 vendor record publishes, in its order:
/// `other.knobKeyCodes:[AudioVolumeDown, AudioVolumeMute, AudioVolumeUp]`
/// (`re/analysis/he65v2/js/he65v2_record.json`, app record id 3417).
///
/// The order is the vendor's; the mapping to a physical gesture (left third =
/// counter-clockwise, centre = press, right third = clockwise) is this grid's
/// presentation, stated here so it is not mistaken for firmware data.
pub const HE65_KNOB_ZONES: [KnobZoneSpec; 3] = [
    KnobZoneSpec {
        zone: KnobZone::CounterClockwise,
        label: "girar ← · volume −",
        consumer: 0x00EA,
    },
    KnobZoneSpec {
        zone: KnobZone::Press,
        label: "apertar · mudo",
        consumer: 0x00E2,
    },
    KnobZoneSpec {
        zone: KnobZone::Clockwise,
        label: "girar → · volume +",
        consumer: 0x00E9,
    },
];

/// Localized display label of one knob zone; the canonical `label`
/// stays the vendor record's pt-BR wording.
pub fn knob_zone_label_localized(zone: KnobZone) -> String {
    match zone {
        KnobZone::CounterClockwise => t!("keyboard.knob_zone.ccw").into_owned(),
        KnobZone::Press => t!("keyboard.knob_zone.press").into_owned(),
        KnobZone::Clockwise => t!("keyboard.knob_zone.cw").into_owned(),
    }
}

/// The spec of one zone, if the board's record publishes the three.
pub fn knob_zone_spec(zone: KnobZone) -> Option<&'static KnobZoneSpec> {
    HE65_KNOB_ZONES.iter().find(|spec| spec.zone == zone)
}


/// Parse one bare JSON number that follows `"key"` in `json` (no serde
/// dependency: the layout file is generated by us and holds only numbers).
fn number_after(json: &str, key: &str) -> Option<f32> {
    let at = json.find(key)? + key.len();
    let rest = &json[at..];
    let colon = rest.find(':')?;
    let text = rest[colon + 1..].trim_start();
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

/// Read the `knob` circle out of a layout JSON like `layout-he65v2.json`.
pub fn parse_knob(json: &str) -> Option<Knob> {
    let block = &json[json.find("\"knob\"")?..];
    Some(Knob {
        cx: number_after(block, "\"cx\"")?,
        cy: number_after(block, "\"cy\"")?,
        r: number_after(block, "\"r\"")?,
    })
}

/// The knob as measured in the embedded JSON, parsed once.
pub fn knob() -> Knob {
    static PARSED: OnceLock<Option<Knob>> = OnceLock::new();
    PARSED
        .get_or_init(|| parse_knob(LAYOUT_JSON))
        .unwrap_or(KNOB_FALLBACK)
}

/// Key lookup by physical slot.
pub fn key_for_slot(slot: u8) -> Option<&'static GridKey> {
    KEYS.iter().find(|key| key.slot == slot)
}

/// Keymap slot for a vendor key name, if the HE65 table draws it. A cap from
/// another model that the HE65 keymap does not address has no slot and must be
/// shown as read-only instead of being mapped by guesswork.
pub fn slot_for_name(name: &str) -> Option<u8> {
    KEYS.iter()
        .find(|key| key.name == name)
        .map(|key| key.slot)
}

/// Right edge of the main block of a row, in SVG pixels: the navigational
/// column and the arrow cluster start at 695 and are not part of it.
pub fn main_right(row: u8) -> f32 {
    let y = ROW0_Y + row as f32 * PITCH;
    KEYS.iter()
        .filter(|key| (key.y - y).abs() < 0.5 && key.x < 695.0)
        .map(GridKey::right)
        .fold(0.0, f32::max)
}

/// Left edge of a row, in SVG pixels.
pub fn row_left(row: u8) -> f32 {
    let y = ROW0_Y + row as f32 * PITCH;
    KEYS.iter()
        .filter(|key| (key.y - y).abs() < 0.5)
        .map(|key| key.x)
        .fold(f32::MAX, f32::min)
}

/// Span of a row (rightmost edge minus leftmost edge), in SVG pixels. This is
/// the measured axis the row has to recombine to, real gaps included.
pub fn row_span(row: u8) -> f32 {
    let y = ROW0_Y + row as f32 * PITCH;
    KEYS.iter()
        .filter(|key| (key.y - y).abs() < 0.5)
        .map(GridKey::right)
        .fold(f32::MIN, f32::max)
        - row_left(row)
}

/// Row span in key units, for display.
pub fn row_units() -> [f32; ROWS] {
    let mut out = [0.0; ROWS];
    for row in 0..ROWS {
        out[row] = row_span(row as u8) / PITCH;
    }
    out
}

/// Width of the whole canvas in key units (including the vendor's 5 px side
/// margins, so 746 / 46).
pub fn grid_width() -> f32 {
    SVG_WIDTH / PITCH
}

/// Pixel metrics of one drawn grid: `scale` turns one SVG pixel into points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// Points per SVG pixel.
    pub scale: f32,
}

impl Metrics {
    /// Fit the 746 px canvas into `width` points.
    pub fn for_width(width: f32) -> Metrics {
        Metrics {
            scale: (width / SVG_WIDTH).max(0.25),
        }
    }

    /// Side of a 1u cap in points.
    pub fn unit(&self) -> f32 {
        KEY * self.scale
    }

    /// Height of one key row in points.
    pub fn row_height(&self) -> f32 {
        KEY * self.scale
    }

    /// Height of the whole canvas in points.
    pub fn height(&self) -> f32 {
        SVG_HEIGHT * self.scale
    }

    /// Rect of one key, measured from the top-left of the canvas.
    pub fn rect(&self, origin: Pos2, key: &GridKey) -> Rect {
        let min = origin + Vec2::new(key.x * self.scale, key.y * self.scale);
        Rect::from_min_size(min, Vec2::new(key.w * self.scale, key.h * self.scale))
    }

    /// Bounding square of the knob, measured from the top-left of the canvas.
    pub fn knob_rect(&self, origin: Pos2, knob: &Knob) -> Rect {
        let center = origin + Vec2::new(knob.cx * self.scale, knob.cy * self.scale);
        Rect::from_center_size(center, Vec2::splat(knob.diameter() * self.scale))
    }

    /// Pixel metrics for any extracted layout: `canvas_w` is the vendor SVG
    /// width of that layout, so a table with a wider canvas simply scales by a
    /// smaller factor instead of being cropped.
    pub fn for_canvas(width: f32, canvas_w: f32) -> Metrics {
        Metrics {
            scale: (width / canvas_w.max(1.0)).max(0.25),
        }
    }

    /// Height of a layout canvas in points.
    pub fn canvas_height(&self, canvas_h: f32) -> f32 {
        canvas_h * self.scale
    }

    /// Rect of one cap from an extracted layout.
    pub fn cap_rect(&self, origin: Pos2, cap: &crate::layouts::Cap) -> Rect {
        let min = origin + Vec2::new(cap.x * self.scale, cap.y * self.scale);
        Rect::from_min_size(min, Vec2::new(cap.w * self.scale, cap.h * self.scale))
    }

    /// Bounding square of one knob from an extracted layout.
    pub fn layout_knob_rect(&self, origin: Pos2, knob: &crate::layouts::Knob) -> Rect {
        let center = origin + Vec2::new(knob.cx * self.scale, knob.cy * self.scale);
        Rect::from_center_size(center, Vec2::splat(knob.diameter() * self.scale))
    }

    /// Font for a key's main legend, clamped to a legible band.
    pub fn legend(&self) -> FontId {
        FontId::proportional((self.row_height() * 0.30).clamp(8.0, 12.0))
    }

    /// Font for the small legends (slot id, Fn value).
    pub fn small_legend(&self) -> FontId {
        FontId::monospace((self.row_height() * 0.20).clamp(6.0, 8.0))
    }
}

/// What the pointer and the edit state say about a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyLook {
    /// Nothing special.
    Rest,
    /// Under the pointer.
    Hover,
    /// The slot the editor is showing.
    Selected,
    /// The value differs from what was read.
    Dirty,
    /// The slot is dead (all-zero on the base layer): drawn yellow.
    Disabled,
    /// The Fn layer has a value for this key and the Fn overlay is on.
    FnLayer,
    /// The key is held right now, according to the raw event stream.
    Pressed,
    /// The key was already pressed in this test session.
    Tested,
}

/// One key as the painter sees it.
pub struct KeyVisual<'a> {
    /// Main legend (the usage label).
    pub label: &'a str,
    /// Small legend bottom-left (slot id).
    pub sub: Option<String>,
    /// Shift legend top-right of the cap (`!` for `1`, `@` for `2`). Drawn
    /// from the physical legend of the key, not from its assigned function.
    pub shift: Option<&'a str>,
    /// Secondary legend top-left, in the accent: the Fn value.
    pub fn_label: Option<&'a str>,
    pub look: KeyLook,
    /// Draw the legends dimmer (a key outside the current profile).
    pub dim: bool,
    /// Tipo de switch do registro do modelo, quando há um escolhido. `None`
    /// deixa a tecla neutra — nunca se inventa um tipo por tecla.
    pub switch: Option<SwitchKind>,
    /// Travel do acionamento em mm, quando uma leitura magnética existe. O
    /// número é da placa, não uma estimativa de desenho.
    pub travel: Option<String>,
    /// RT (ponto de disparo rápido) em mm, da mesma leitura.
    pub rt: Option<String>,
}

/// The two small numbers a cap shows when a magnetic reading exists: travel at
/// the bottom-left, RT at the top-right. Both use the wire's 0.005 mm step, so
/// three decimals are shown without rounding a real value.
pub fn cap_settings_labels(
    travel_mm: Option<f32>,
    rt_mm: Option<f32>,
) -> (Option<String>, Option<String>) {
    let fmt = |value: f32| format!("{value:.3}");
    (travel_mm.map(fmt), rt_mm.map(fmt))
}

/// A cap number as the screen prints it: two decimals, decimal comma. Three
/// decimals do not fit a 1u cap at the 10 px floor; the precise value remains
/// in the magnetic table and the CSV.
pub fn cap_number_text(value: &str, decimals: usize) -> String {
    match value.parse::<f32>() {
        Ok(mm) => format!("{mm:.decimals$}").replace('.', ","),
        Err(_) => value.to_string(),
    }
}

/// A faixa de cor do tipo de switch, dentro da tecla. `None` quando a tecla
/// não tem tipo: o desenho não pinta nada além do cap normal.
pub fn switch_strip(rect: Rect, switch: Option<SwitchKind>) -> Option<(Rect, Color32)> {
    let kind = switch.filter(|kind| kind.known())?;
    let strip = Rect::from_min_max(
        egui::pos2(rect.left() + 3.0, rect.bottom() - 9.0),
        egui::pos2(rect.right() - 3.0, rect.bottom() - 2.0),
    );
    Some((strip, kind.color()))
}

/// The fill and ink of one key state. Every pair clears 4.5:1 (see the tests):
/// the ink is the body text on every light cap, white only on the dark Fn red.
pub fn key_colors(theme: &Theme, look: KeyLook) -> (Color32, Color32) {
    let p = theme.palette;
    match look {
        KeyLook::Rest => (p.key_bg, p.text),
        KeyLook::Hover => (p.key_bg_hover, p.text),
        KeyLook::Selected => (p.key_bg_selected, p.text),
        KeyLook::Dirty => (p.key_bg_dirty, p.text),
        KeyLook::Disabled => (p.key_bg_forbidden, p.text),
        KeyLook::FnLayer => (p.key_bg_fn, p.key_text),
        // Teste de teclado: aceso enquanto está pressionada, e um tom suave
        // depois de solta para a tecla já testada continuar visível.
        KeyLook::Pressed => (p.accent, p.text),
        KeyLook::Tested => (p.accent_soft, p.text),
    }
}

/// The border colour and width of one key state.
fn key_stroke(theme: &Theme, look: KeyLook) -> (Color32, f32) {
    let p = theme.palette;
    match look {
        KeyLook::Rest => (p.key_border_idle, 1.0),
        KeyLook::Hover => (p.accent_hover, 1.0),
        KeyLook::Selected => (p.text, 2.0),
        KeyLook::Dirty => (p.key_bg_dirty, 1.0),
        KeyLook::Disabled => (p.key_border_forbidden, 1.0),
        KeyLook::FnLayer => (p.key_bg_fn, 1.0),
        KeyLook::Pressed => (p.accent_text, 1.0),
        KeyLook::Tested => (p.accent, 1.0),
    }
}

/// The secondary legend on a cap: `#5F5F5F` on the light caps (4.7:1 on the
/// resting grey), the body ink on the altered mint (4.6:1) and white on Fn.
pub fn key_sub_ink(theme: &Theme, look: KeyLook) -> Color32 {
    let p = theme.palette;
    match look {
        KeyLook::Dirty | KeyLook::Selected | KeyLook::Pressed => p.text,
        KeyLook::FnLayer => p.key_text,
        _ => Color32::from_rgb(0x5F, 0x5F, 0x5F),
    }
}

/// Paint one key cap. The look is unchanged from the rest of the app; only the
/// rect it receives now comes from the vendor geometry.
pub fn draw_key(painter: &Painter, theme: &Theme, metrics: &Metrics, rect: Rect, visual: &KeyVisual) {
    let (fill, ink) = key_colors(theme, visual.look);
    let (stroke, stroke_width) = key_stroke(theme, visual.look);
    let bevel = if matches!(
        visual.look,
        KeyLook::Rest | KeyLook::Hover | KeyLook::Selected | KeyLook::Disabled
    ) {
        Color32::from_black_alpha(16)
    } else {
        Color32::from_white_alpha(24)
    };
    let radius = theme.radius.sm as f32;
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(rect, radius, Stroke::new(stroke_width, stroke), StrokeKind::Inside);

    // A one-pixel lighter line under the top edge: the cheapest way to read a
    // cap as a physical object at 1x instead of a flat swatch.
    let inset = rect.shrink(1.5);
    painter.line_segment(
        [
            egui::pos2(inset.left() + radius * 0.5, inset.top()),
            egui::pos2(inset.right() - radius * 0.5, inset.top()),
        ],
        Stroke::new(1.0_f32, bevel),
    );

    // Switch type: a low-alpha wash over the whole cap (readable at a glance)
    // plus the thin strip below, so the colour survives the cap's state colour.
    if let Some(kind) = visual.switch.filter(|kind| kind.known()) {
        painter.rect_filled(
            rect.shrink(1.5),
            radius,
            kind.color().gamma_multiply(0.18),
        );
    }
    // Switch-type strip: one thin line along the inside of the bottom edge, so
    // the colour is readable without fighting the cap states or the legends.
    if let Some((strip, color)) = switch_strip(rect, visual.switch) {
        painter.rect_filled(strip, CornerRadius::same(1), color);
    }

    let text_color = if visual.dim {
        key_sub_ink(theme, visual.look)
    } else {
        ink
    };
    let sub_color = key_sub_ink(theme, visual.look);

    let numbers = visual.travel.is_some() || visual.rt.is_some();
    // The numbers are a hover/selection read-out: printing them on all 66 caps
    // turned every legend into three overlapping lines. This is the option the
    // spec allows ("só na tecla selecionada/hover").
    let show_numbers = numbers && matches!(visual.look, KeyLook::Selected | KeyLook::Hover);
    // A 1u cap is ~35 px tall: the two 10 px lines leave no room for the main
    // legend, so that cap shows the values alone instead of stacking three.
    let hide_legends = show_numbers && rect.width() < 70.0;
    let label = fit(visual.label, rect.width() - 6.0, &metrics.legend());
    if !hide_legends {
        if visual.fn_label.is_some() {
            // Two legends: the Fn value on top, the base value under it.
            painter.text(
                egui::pos2(
                    rect.center().x,
                    rect.center().y + rect.height() * 0.16 - if show_numbers { 10.0 } else { 0.0 },
                ),
                Align2::CENTER_CENTER,
                label,
                metrics.legend(),
                text_color,
            );
            painter.text(
                egui::pos2(rect.left() + 4.0, rect.top() + 3.0),
                Align2::LEFT_TOP,
                fit(
                    visual.fn_label.unwrap_or(""),
                    rect.width() - 8.0,
                    &metrics.small_legend(),
                ),
                metrics.small_legend(),
                ink,
            );
        } else {
            painter.text(
                egui::pos2(
                    rect.center().x,
                    rect.center().y - if show_numbers { 10.0 } else { 0.0 },
                ),
                Align2::CENTER_CENTER,
                label,
                metrics.legend(),
                text_color,
            );
        }

        // The shift legend of the physical key, top-right, in the small font:
        // the original keycap prints `2@`, `3#` on the cap itself.
        if let Some(shift) = visual.shift {
            painter.text(
                egui::pos2(rect.right() - 3.0, rect.top() + 3.0),
                Align2::RIGHT_TOP,
                shift,
                metrics.small_legend(),
                text_color,
            );
        }

        if let Some(sub) = &visual.sub {
            // The switch strip owns the bottom edge; the slot id sits above it
            // so neither the colour nor the number is hidden.
            let bottom = if visual.switch.map(|kind| kind.known()).unwrap_or(false) {
                rect.bottom() - 10.0
            } else {
                rect.bottom() - 2.0
            };
            painter.text(
                egui::pos2(rect.right() - 3.0, bottom),
                Align2::RIGHT_BOTTOM,
                sub,
                metrics.small_legend(),
                sub_color,
            );
        }
    }

    // Travel and RT straight from the magnetic reading, stacked in the cap: T on
    // the first line, RT on the second. Only the hovered/selected cap shows them
    // (the spec's alternative), always at 10 px and clipped to the cap, so no
    // number spills into the neighbour or onto the shift symbol.
    if show_numbers {
        let painter = painter.with_clip_rect(rect);
        let font = FontId::proportional(10.0_f32.max(metrics.small_legend().size));
        let decimals = if rect.width() < 48.0 { 1 } else { 2 };
        if let Some(travel) = &visual.travel {
            painter.text(
                egui::pos2(rect.center().x, rect.bottom() - 18.0),
                Align2::CENTER_CENTER,
                format!("T {}", cap_number_text(travel, decimals)),
                font.clone(),
                ink,
            );
        }
        if let Some(rt) = &visual.rt {
            painter.text(
                egui::pos2(rect.center().x, rect.bottom() - 6.0),
                Align2::CENTER_CENTER,
                format!("RT {}", cap_number_text(rt, decimals)),
                font,
                ink,
            );
        }
    }
}

/// Paint the three published knob zones over the knob face: left third
/// counter-clockwise, top third press, right third clockwise. The hovered zone
/// is filled; the rest stay as thin dividers so the knob still reads as one
/// control. Each zone carries a two-glyph legend, because the cap is small.
pub fn draw_knob_zones(painter: &Painter, theme: &Theme, metrics: &Metrics, rect: Rect, hovered: Option<KnobZone>) {
    let p = theme.palette;
    let radius = rect.width().min(rect.height()) * 0.5;
    if radius <= 1.0 {
        return;
    }
    let center = rect.center();
    for spec in HE65_KNOB_ZONES {
        let (from, to) = spec.zone.bounds();
        let steps = 10;
        let mut points = Vec::with_capacity(steps + 2);
        points.push(center);
        for step in 0..=steps {
            let angle = (from + (to - from) * step as f32 / steps as f32).to_radians();
            points.push(center + Vec2::new(angle.cos(), angle.sin()) * (radius * 0.92));
        }
        let is_hovered = hovered == Some(spec.zone);
        painter.add(egui::Shape::convex_polygon(
            points,
            if is_hovered {
                p.accent.gamma_multiply(0.28)
            } else {
                Color32::from_white_alpha(8)
            },
            Stroke::new(1.0_f32, p.border_strong),
        ));
        let middle = ((from + to) * 0.5).to_radians();
        let glyph = match spec.zone {
            KnobZone::CounterClockwise => "−",
            KnobZone::Press => "M",
            KnobZone::Clockwise => "+",
        };
        painter.text(
            center + Vec2::new(middle.cos(), middle.sin()) * (radius * 0.58),
            Align2::CENTER_CENTER,
            glyph,
            metrics.small_legend(),
            if is_hovered { p.text } else { p.text_muted },
        );
    }
}

/// Paint the knob with the same face as the caps: fill, border and the lighter
/// top bevel, plus a ring of grip ticks and its short legend. It is one
/// element, not a key: no slot id, no selection state.
pub fn draw_knob(painter: &Painter, theme: &Theme, metrics: &Metrics, rect: Rect, hovered: bool) {
    let p = theme.palette;
    let radius = rect.width().min(rect.height()) * 0.5;
    if radius <= 0.5 {
        return;
    }
    let center = rect.center();
    let (fill, rim, bevel) = if hovered {
        (p.key_bg_hover, p.accent_hover, Color32::from_white_alpha(24))
    } else {
        (p.key_bg, p.key_border_idle, Color32::from_white_alpha(48))
    };

    // The same one-pixel drop the caps imply, curved to the circle.
    painter.circle_filled(
        center + Vec2::new(0.0, 1.0),
        radius,
        Color32::from_black_alpha(16),
    );
    painter.circle_filled(center, radius, fill);

    // Bevel: the lighter upper rim of a cap, traced along the circle.
    let steps = 18;
    let mut rim_points = Vec::with_capacity(steps + 1);
    for step in 0..=steps {
        let angle =
            std::f32::consts::PI * (1.04 + 0.92 * (step as f32 / steps as f32));
        rim_points.push(center + Vec2::new(angle.cos(), angle.sin()) * (radius - 1.2));
    }
    painter.add(Shape::line(rim_points, Stroke::new(1.0_f32, bevel)));
    painter.circle_stroke(center, radius - 0.5, Stroke::new(1.0_f32, rim));

    // Knurled grip: short radial ticks, so it reads as a rotary control and
    // not as one more key cap.
    let ticks = 14;
    for tick in 0..ticks {
        let angle = std::f32::consts::TAU * tick as f32 / ticks as f32;
        let dir = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment(
            [
                center + dir * (radius * 0.70),
                center + dir * (radius * 0.84),
            ],
            Stroke::new(1.0_f32, p.border_strong),
        );
    }

    painter.text(
        center,
        Align2::CENTER_CENTER,
        t!("keyboard.knob_label").into_owned(),
        metrics.small_legend(),
        p.text_muted,
    );
}

/// Truncate a legend that would overflow the cap. Uses the same per-character
/// budget as the app's table labels: ~0.62 em per glyph, plus the dot.
pub fn fit(text: &str, width: f32, font: &FontId) -> String {
    let per_glyph = font.size * 0.62;
    let max_chars = ((width / per_glyph).floor() as usize).max(2);
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let keep: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{keep}.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::keymap::{KeySlot, Special};

    fn rows() -> Vec<Vec<&'static GridKey>> {
        (0..ROWS as u8)
            .map(|row| {
                let y = ROW0_Y + row as f32 * PITCH;
                let mut keys: Vec<&GridKey> = KEYS
                    .iter()
                    .filter(|key| (key.y - y).abs() < 0.5)
                    .collect();
                keys.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
                keys
            })
            .collect()
    }

    #[test]
    fn the_grid_is_the_sixty_six_keys_of_the_vendor_svg() {
        assert_eq!(KEYS.len(), 66, "o SVG Keyboard_67_beat65 tem 66 teclas");
        let mut names: Vec<&str> = KEYS.iter().map(|key| key.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 66, "nome repetido na grade");
        let per_row: Vec<usize> = rows().iter().map(|keys| keys.len()).collect();
        assert_eq!(per_row, [14, 15, 14, 14, 9]);
    }

    #[test]
    fn every_row_recombines_to_its_measured_span() {
        // width + the real gaps (6 px, plus the 20 px break on the bottom row)
        // must equal the rightmost edge minus the leftmost edge.
        let measured = [688.0, 734.0, 734.0, 734.0, 734.0];
        for (row, keys) in rows().iter().enumerate() {
            let span = keys.last().unwrap().right() - keys[0].x;
            let widths: f32 = keys.iter().map(|key| key.w).sum();
            let gaps: f32 = keys
                .windows(2)
                .map(|pair| pair[1].x - pair[0].right())
                .sum();
            assert!(
                (widths + gaps - span).abs() < 0.001,
                "linha {row}: larguras {widths} + vãos {gaps} != span {span}"
            );
            assert!(
                (span - measured[row]).abs() < 0.001,
                "linha {row}: span {span}, medido {}",
                measured[row]
            );
            assert!((row_span(row as u8) - measured[row]).abs() < 0.001);
            assert!(
                (row_left(row as u8) - 1.0).abs() < 0.001,
                "linha {row} fora do eixo"
            );
        }
        // The top row stops at Backspace; only rows 1..4 reach the nav column.
        assert!((main_right(0) - 689.0).abs() < 0.001);
        for row in 1..ROWS as u8 {
            let right = KEYS
                .iter()
                .filter(|key| key.row() == row)
                .map(GridKey::right)
                .fold(f32::MIN, f32::max);
            assert!((right - 735.0).abs() < 0.001, "linha {row} termina em {right}");
        }
    }

    #[test]
    fn the_bottom_row_keeps_the_real_twenty_pixel_break() {
        let bottom = &rows()[4];
        let fn_key = bottom.iter().find(|key| key.name == "Fn").unwrap();
        let left = bottom.iter().find(|key| key.name == "ArrowLeft").unwrap();
        assert!((left.x - fn_key.right() - 20.0).abs() < 0.001);
        // Every other gap in the grid is the vendor's 6 px.
        for keys in rows() {
            for pair in keys.windows(2) {
                let gap = pair[1].x - pair[0].right();
                assert!(
                    (gap - 6.0).abs() < 0.001 || (gap - 20.0).abs() < 0.001,
                    "vão inesperado de {gap} px entre {} e {}",
                    pair[0].name,
                    pair[1].name
                );
            }
        }
    }

    #[test]
    fn the_measured_widths_are_the_vendor_ones() {
        let width = |name: &str| KEYS.iter().find(|key| key.name == name).unwrap().w;
        assert_eq!(width("Backspace"), 90.0);
        assert_eq!(width("Tab"), 66.0);
        assert_eq!(width("CapsLock"), 72.0);
        assert_eq!(width("Enter"), 104.0);
        assert_eq!(width("ShiftLeft"), 93.0);
        assert_eq!(width("ShiftRight"), 83.0);
        assert_eq!(width("ControlLeft"), 48.0);
        assert_eq!(width("MetaLeft"), 48.0);
        assert_eq!(width("AltLeft"), 48.0);
        assert_eq!(width("Space"), 312.0);
        assert_eq!(width("Backslash"), 64.0);
        assert_eq!(width("KeyA"), 40.0);
    }

    #[test]
    fn no_two_rectangles_overlap() {
        for (index, a) in KEYS.iter().enumerate() {
            for b in &KEYS[index + 1..] {
                let overlap_x = a.x < b.right() - 0.001 && b.x < a.right() - 0.001;
                let overlap_y = a.y < b.bottom() - 0.001 && b.y < a.bottom() - 0.001;
                assert!(
                    !(overlap_x && overlap_y),
                    "{} e {} se sobrepõem",
                    a.name,
                    b.name
                );
            }
        }
        // And none leaves the canvas.
        for key in KEYS {
            assert!(key.x >= 0.0 && key.right() <= SVG_WIDTH);
            assert!(key.y >= 0.0 && key.bottom() <= SVG_HEIGHT);
        }
    }

    #[test]
    fn every_key_points_at_the_slot_the_capture_names() {
        let slots = crate::layout::real_read_slots();
        let mut seen = std::collections::BTreeSet::new();
        for key in KEYS {
            assert!(seen.insert(key.slot), "slot {} repetido", key.slot);
            let got = slots[key.slot as usize];
            if let KeySlot::Hid { usage } = got {
                assert_eq!(usage, key.usage, "{} no slot {}", key.name, key.slot);
            } else {
                assert_eq!(key.name, "Fn");
                assert_eq!(got, KeySlot::Special(Special::Fn));
            }
        }
        assert_eq!(seen.len(), 66);
        // Exactly the slots the firmware table draws, no media slots.
        let firmware: std::collections::BTreeSet<u8> = crate::layout::HE65_KEYS
            .iter()
            .map(|key| key.slot)
            .collect();
        assert_eq!(seen, firmware);
    }

    #[test]
    fn the_embedded_table_still_matches_the_extracted_json() {
        assert_eq!(LAYOUT_JSON.matches("\"_name\"").count(), KEYS.len());
        for key in KEYS {
            assert!(
                LAYOUT_JSON.contains(&format!("\"_name\": \"{}\"", key.name)),
                "{} não está no layout-he65v2.json",
                key.name
            );
        }
    }

    #[test]
    fn the_old_holes_are_gone() {
        // The old drawing had a 1.25u hole on the Z row (between Slash and the
        // up arrow) and a fake dashed cap there. Now Slash is followed by the
        // 83 px Right Shift and then the 40 px Up arrow, with 6 px gaps.
        let z = rows()[3].clone();
        let slash = z.iter().find(|key| key.name == "Slash").unwrap();
        let shift = z.iter().find(|key| key.name == "ShiftRight").unwrap();
        let up = z.iter().find(|key| key.name == "ArrowUp").unwrap();
        assert!((shift.x - slash.right() - 6.0).abs() < 0.001);
        assert!((up.x - shift.right() - 6.0).abs() < 0.001);
        // And the old RGui label on slot 76 was a misread: it is Right Shift.
        assert_eq!(key_for_slot(76).unwrap().name, "ShiftRight");
        assert_eq!(key_for_slot(76).unwrap().usage, 0xE5);
    }

    #[test]
    fn metrics_scale_the_canvas_without_moving_a_key() {
        let metrics = Metrics::for_width(SVG_WIDTH);
        assert!((metrics.scale - 1.0).abs() < 0.001);
        assert!((metrics.height() - SVG_HEIGHT).abs() < 0.001);
        let origin = egui::pos2(10.0, 20.0);
        let space = KEYS.iter().find(|key| key.name == "Space").unwrap();
        let rect = metrics.rect(origin, space);
        assert!((rect.width() - 312.0).abs() < 0.001);
        assert!((rect.left() - 173.0).abs() < 0.001);
        assert!((rect.top() - 215.0).abs() < 0.001);
        let small = Metrics::for_width(373.0);
        assert!(small.legend().size >= 8.0);
        assert!((small.height() - SVG_HEIGHT / 2.0).abs() < 0.001);
    }

    #[test]
    fn legends_are_cut_to_fit_instead_of_spilling() {
        let font = FontId::proportional(12.0);
        assert_eq!(fit("A", 40.0, &font), "A");
        let cut = fit("Volume +", 40.0, &font);
        assert!(cut.ends_with('.'), "{cut}");
        assert!(cut.len() < "Volume +".len() + 1);
    }

    #[test]
    fn the_knob_is_read_from_the_layout_json_and_keeps_the_67_count() {
        let parsed = parse_knob(LAYOUT_JSON).expect("`knob` ausente no layout-he65v2.json");
        assert_eq!(
            parsed,
            Knob {
                cx: 720.0,
                cy: 26.0,
                r: 26.0
            },
            "o knob do JSON não é o círculo medido no SVG"
        );
        assert_eq!(parsed, KNOB_FALLBACK);
        assert_eq!(knob(), parsed);
        assert!(LAYOUT_JSON.contains("\"id\": \"Knob\""));

        // `_count` in the same JSON: 66 keymap keys + 1 knob = 67 elements.
        let count = &LAYOUT_JSON[LAYOUT_JSON.find("\"_count\"").expect("_count")..];
        assert_eq!(number_after(count, "\"keys\""), Some(66.0));
        assert_eq!(number_after(count, "\"knob\""), Some(1.0));
        assert_eq!(number_after(count, "\"total\""), Some(67.0));
        assert_eq!(KEYMAP_KEYS, 66);
        assert_eq!(ELEMENTS, 67);
    }

    #[test]
    fn the_three_knob_zones_cover_the_circle_once_and_name_the_vendor_usages() {
        let center = Pos2::new(720.0, 26.0);
        let radius = 26.0;
        // Right = clockwise (+), top = press (M), left = counter-clockwise (−).
        assert_eq!(
            KnobZone::of(center + Vec2::new(radius * 0.6, 0.0), center, radius),
            Some(KnobZone::Clockwise)
        );
        assert_eq!(
            KnobZone::of(center + Vec2::new(0.0, -radius * 0.6), center, radius),
            Some(KnobZone::Press)
        );
        assert_eq!(
            KnobZone::of(center + Vec2::new(-radius * 0.6, 0.0), center, radius),
            Some(KnobZone::CounterClockwise)
        );
        // The centre itself belongs to a zone (it is inside the circle), and a
        // point outside returns none: no invisible hit area past the knob.
        assert!(KnobZone::of(center, center, radius).is_some());
        assert_eq!(
            KnobZone::of(center + Vec2::new(radius + 1.0, 0.0), center, radius),
            None
        );
        // Every point inside the circle falls in exactly one zone.
        for step in 0..360 {
            let angle = (step as f32).to_radians();
            let point = center + Vec2::new(angle.cos(), angle.sin()) * (radius * 0.5);
            assert!(
                KnobZone::of(point, center, radius).is_some(),
                "ângulo {step} sem zona"
            );
        }
        // The three usages are the vendor record's, in its order: Down, Mute, Up.
        assert_eq!(
            HE65_KNOB_ZONES.map(|spec| spec.consumer),
            [0x00EA, 0x00E2, 0x00E9]
        );
        assert_eq!(HE65_KNOB_ZONES.len(), KnobZone::ALL.len());
        for zone in KnobZone::ALL {
            let spec = knob_zone_spec(zone).expect("cada zona publica uma função");
            assert_eq!(spec.zone, zone);
            assert!(!spec.label.is_empty());
        }
    }

    #[test]
    fn the_knob_closes_the_svg_width_without_overflow() {
        let knob = knob();
        // Right edge lands exactly on the 746 px canvas: no white strip left.
        assert!((knob.right() - SVG_WIDTH).abs() < 0.001, "right {}", knob.right());
        assert!((knob.left() - 694.0).abs() < 0.001);
        assert!((knob.top() - 0.0).abs() < 0.001);
        assert!((knob.bottom() - 52.0).abs() < 0.001);
        // Contained in the grid box (the vendor canvas).
        assert!(knob.left() >= 0.0 && knob.right() <= SVG_WIDTH);
        assert!(knob.top() >= 0.0 && knob.bottom() <= SVG_HEIGHT);
        // Its centre sits on the number row, beside Backspace.
        assert!(knob.cy >= ROW0_Y && knob.cy <= ROW0_Y + KEY);
        let backspace = KEYS.iter().find(|key| key.name == "Backspace").unwrap();
        assert!((knob.left() - backspace.right() - 5.0).abs() < 0.001);

        // Nothing the grid draws leaves the canvas, and the rightmost edge of
        // the whole drawing is the knob's, exactly at 746.
        let mut rightmost = knob.right();
        for key in KEYS {
            assert!(key.x >= 0.0 && key.right() <= SVG_WIDTH, "{} passa do canvas", key.name);
            assert!(key.y >= 0.0 && key.bottom() <= SVG_HEIGHT);
            rightmost = rightmost.max(key.right());
            // No cap overlaps the knob's bounding square either.
            let overlap = key.x < knob.right()
                && knob.left() < key.right()
                && key.y < knob.bottom()
                && knob.top() < key.bottom();
            assert!(!overlap, "{} invade o knob", key.name);
        }
        assert!(
            (rightmost - SVG_WIDTH).abs() < 0.001,
            "sobra à direita: borda em {rightmost}"
        );
    }

    #[test]
    fn the_knob_is_not_a_keymap_slot() {
        assert_eq!(KEYS.len(), 66, "a contagem de teclas de keymap mudou");
        assert!(KEYS.iter().all(|key| key.name != Knob::ID));
        assert!(KEYS.iter().all(|key| key.name != Knob::LABEL));
        assert_eq!(ELEMENTS, KEYS.len() + 1);
        // Every slot still belongs to one of the 66 caps; the knob owns none.
        let slots: std::collections::BTreeSet<u8> = KEYS.iter().map(|key| key.slot).collect();
        assert_eq!(slots.len(), 66);
        assert!(key_for_slot(0).is_none());
    }

    #[test]
    fn metrics_place_the_knob_at_its_measured_centre() {
        let metrics = Metrics::for_width(SVG_WIDTH);
        let origin = egui::pos2(10.0, 20.0);
        let rect = metrics.knob_rect(origin, &knob());
        assert!((rect.center().x - 730.0).abs() < 0.001);
        assert!((rect.center().y - 46.0).abs() < 0.001);
        assert!((rect.width() - 52.0).abs() < 0.001);
        assert!((rect.height() - 52.0).abs() < 0.001);
        assert!((rect.right() - 756.0).abs() < 0.001);
        let half = Metrics::for_width(SVG_WIDTH / 2.0);
        let small = half.knob_rect(egui::pos2(0.0, 0.0), &knob());
        assert!((small.right() - SVG_WIDTH / 2.0).abs() < 0.001);
    }

    #[test]
    fn the_switch_strip_stays_inside_the_cap_and_vanishes_without_data() {
        let rect = Rect::from_min_size(egui::pos2(10.0, 20.0), Vec2::new(40.0, 40.0));
        assert!(switch_strip(rect, None).is_none(), "sem tipo = tecla neutra");
        assert!(
            switch_strip(rect, Some(SwitchKind::Unknown)).is_none(),
            "tipo não classificado não pinta"
        );
        let (strip, color) = switch_strip(rect, Some(SwitchKind::Magnetic)).expect("faixa");
        assert_eq!(color, SwitchKind::Magnetic.color());
        assert!(rect.contains_rect(strip), "faixa dentro do cap");
        assert!(strip.height() > 0.0 && strip.width() > 0.0);
        assert!((strip.bottom() - rect.bottom() + 2.0).abs() < 0.01);
        assert!(strip.height() >= 5.0, "faixa visível no cap de 40 px");
        let optical = switch_strip(rect, Some(SwitchKind::Optical)).expect("faixa");
        assert_ne!(optical.1, color, "tipos diferentes, cores diferentes");
    }

    // ------------------------------------------------- extracted layout tables
    #[test]
    fn a_layout_without_knob_draws_no_knob() {
        let roy = crate::layouts::find("Keyboard_68_ROYALAXE").expect("tabela");
        assert!(roy.knobs.is_empty());
        let metrics = Metrics::for_canvas(roy.width, roy.width);
        let origin = egui::pos2(0.0, 0.0);
        let knob_rects: Vec<Rect> = roy
            .knobs
            .iter()
            .map(|knob| metrics.layout_knob_rect(origin, knob))
            .collect();
        assert!(knob_rects.is_empty(), "nada de knob num layout sem knob");
        // The three-knob macropad is the counter-example: three squares.
        let pad = crate::layouts::find("Keyboard_29_MMDKM29C_Knob").expect("tabela");
        let knobs: Vec<Rect> = pad
            .knobs
            .iter()
            .map(|knob| metrics.layout_knob_rect(origin, knob))
            .collect();
        assert_eq!(knobs.len(), 3);
        assert!(knobs.iter().all(|rect| rect.width() > 0.0));
    }

    #[test]
    fn every_extracted_cap_stays_inside_its_own_canvas() {
        // The vendor's own tables are exact; four of them start a cap at -0.85
        // because its 2 px stroke is inset, so the half-stroke may sit at most
        // 1 px outside the canvas. Nothing more than that is accepted.
        for layout in crate::layouts::LAYOUTS {
            let metrics = Metrics::for_canvas(layout.width, layout.width);
            let origin = egui::pos2(0.0, 0.0);
            for cap in layout.keys {
                let rect = metrics.cap_rect(origin, cap);
                assert!(
                    rect.left() >= -1.0
                        && rect.top() >= -1.0
                        && rect.right() <= layout.width + 1.0
                        && rect.bottom() <= layout.height + 1.0,
                    "{}: {} fora do canvas",
                    layout.model,
                    cap.name
                );
            }
            for knob in layout.knobs {
                let rect = metrics.layout_knob_rect(origin, knob);
                assert!(
                    rect.left() >= -1.0 && rect.right() <= layout.width + 1.0,
                    "{}: knob fora do canvas",
                    layout.model
                );
            }
        }
    }

    #[test]
    fn the_selector_lists_only_extracted_tables() {
        for layout in crate::layouts::LAYOUTS {
            assert!(!layout.model.is_empty());
            assert!(layout.component.ends_with("KeyMappings_RT"), "{}", layout.model);
            assert!(!layout.key_layout.is_empty());
            assert!(layout.key_count() > 0);
            assert!(crate::layouts::find(layout.model).is_some());
        }
        assert!(crate::layouts::find("Keyboard_99_inexistente").is_none());
    }

    #[test]
    fn every_key_look_clears_four_point_five_to_one_for_its_ink_and_sublegend() {
        use crate::theme::{contrast_ratio, MIN_TEXT_CONTRAST};
        let theme = Theme::official();
        for look in [
            KeyLook::Rest,
            KeyLook::Hover,
            KeyLook::Selected,
            KeyLook::Dirty,
            KeyLook::Disabled,
            KeyLook::FnLayer,
            KeyLook::Pressed,
            KeyLook::Tested,
        ] {
            let (fill, ink) = key_colors(&theme, look);
            let ratio = contrast_ratio(ink, fill);
            assert!(
                ratio >= MIN_TEXT_CONTRAST,
                "{look:?}: tinta {ink:?} sobre {fill:?} mede {ratio:.2}:1"
            );
            let sub = key_sub_ink(&theme, look);
            let sub_ratio = contrast_ratio(sub, fill);
            assert!(
                sub_ratio >= MIN_TEXT_CONTRAST,
                "{look:?}: sublegenda {sub:?} sobre {fill:?} mede {sub_ratio:.2}:1"
            );
        }
        // The old pairs this fix replaces: white on the altered mint (2.5:1),
        // white on the selected mint (1.4:1), white on the light Fn red (3.4:1).
        let p = theme.palette;
        assert!(contrast_ratio(Color32::WHITE, p.key_bg_dirty) < MIN_TEXT_CONTRAST);
        assert!(contrast_ratio(Color32::WHITE, p.key_bg_selected) < MIN_TEXT_CONTRAST);
        assert!(contrast_ratio(Color32::WHITE, p.key_bg) < MIN_TEXT_CONTRAST);
    }

    fn painted_text(visual: &KeyVisual, rect: Rect) -> Vec<(String, Rect)> {
        let ctx = egui::Context::default();
        let theme = Theme::official();
        let metrics = Metrics::for_width(SVG_WIDTH);
        let mut out = Vec::new();
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput::default());
            egui::CentralPanel::default().show(&ctx, |ui| {
                let painter = ui.painter().clone();
                draw_key(&painter, &theme, &metrics, rect, visual);
            });
            let output = ctx.end_pass();
            out.clear();
            for clipped in &output.shapes {
                collect_text_rects(&clipped.shape, &mut out);
            }
        }
        out
    }

    fn collect_text_rects(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(text) => out.push((
                text.galley.text().to_string(),
                Rect::from_min_size(text.pos, text.galley.size()),
            )),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_text_rects(shape, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn travel_and_rt_only_paint_when_the_caller_passes_them_and_stay_inside_the_cap() {
        let rect = Rect::from_min_size(egui::pos2(20.0, 20.0), Vec2::new(80.0, 60.0));
        let (travel, rt) = cap_settings_labels(Some(1.2), Some(0.04));
        let base = KeyVisual {
            label: "Esc",
            sub: None,
            shift: Some("!"),
            fn_label: None,
            look: KeyLook::Selected,
            dim: false,
            switch: None,
            travel: None,
            rt: None,
        };
        let off = painted_text(&base, rect);
        assert!(
            !off.iter().any(|(text, _)| text.starts_with("T ") || text.starts_with("RT ")),
            "sem números ligados, nada de T/RT: {off:?}"
        );
        let on = KeyVisual {
            travel,
            rt,
            ..base
        };
        let painted = painted_text(&on, rect);
        let mut number_rects = Vec::new();
        for prefix in ["T ", "RT "] {
            let (text, text_rect) = painted
                .iter()
                .find(|(text, _)| text.starts_with(prefix))
                .unwrap_or_else(|| panic!("{prefix} não pintado: {painted:?}"));
            assert!(rect.contains_rect(*text_rect), "{text} vaza do cap: {text_rect:?}");
            assert!(
                text.contains(','),
                "{text} não usa a vírgula decimal do resto da tela"
            );
            assert!(
                text_rect.height() >= 10.0,
                "{text} saiu abaixo dos 10 px: {text_rect:?}"
            );
            assert!(
                text_rect.top() >= rect.bottom() - 30.0,
                "{text} não está na faixa inferior: {text_rect:?}"
            );
            number_rects.push(*text_rect);
        }
        // The two values are stacked, never printed over each other, and the
        // shift symbol keeps its own corner.
        assert!(
            !number_rects[0].intersects(number_rects[1]),
            "T e RT se sobrepõem: {number_rects:?}"
        );
        for (text, text_rect) in &painted {
            if text.starts_with("T ") || text.starts_with("RT ") {
                assert!(
                    text_rect.top() > rect.top() + 12.0,
                    "{text} invadiu o canto do shift"
                );
            }
        }
    }

    #[test]
    fn a_narrow_selected_cap_shows_only_the_two_legible_numbers() {
        let rect = Rect::from_min_size(egui::pos2(20.0, 20.0), Vec2::new(40.0, 40.0));
        let (travel, rt) = cap_settings_labels(Some(1.2), Some(0.04));
        let visual = KeyVisual {
            label: "1",
            sub: None,
            shift: Some("!"),
            fn_label: None,
            look: KeyLook::Selected,
            dim: false,
            switch: None,
            travel,
            rt,
        };
        let painted = painted_text(&visual, rect);
        assert!(
            !painted.iter().any(|(text, _)| text == "1"),
            "num cap de 40 px a legenda principal não cabe junto de T/RT"
        );
        for prefix in ["T ", "RT "] {
            let (text, text_rect) = painted
                .iter()
                .find(|(text, _)| text.starts_with(prefix))
                .unwrap_or_else(|| panic!("{prefix} não pintado: {painted:?}"));
            assert!(rect.contains_rect(*text_rect), "{text} vaza: {text_rect:?}");
            assert!(text_rect.height() >= 10.0, "{text} abaixo de 10 px");
        }
        assert_eq!(painted.len(), 2, "só as duas linhas de valores: {painted:?}");
    }

    #[test]
    fn the_cap_shows_travel_and_rt_with_the_wire_step() {
        let (travel, rt) = cap_settings_labels(Some(1.2), Some(0.04));
        assert_eq!(travel.as_deref(), Some("1.200"));
        assert_eq!(rt.as_deref(), Some("0.040"));
        assert_eq!(cap_number_text("1.200", 2), "1,20");
        assert_eq!(cap_number_text("0.040", 2), "0,04");
        assert_eq!(cap_number_text("1.605", 1), "1,6");
        let (none_travel, none_rt) = cap_settings_labels(None, None);
        assert!(none_travel.is_none());
        assert!(none_rt.is_none());
        let (step, _) = cap_settings_labels(Some(2.005), None);
        assert_eq!(step.as_deref(), Some("2.005"), "0,005 mm não é arredondado");
    }
}
