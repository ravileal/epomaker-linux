//! The keymap grid, drawn as a keyboard instead of a table of rectangles.
//!
//! [`crate::layout`] owns the *measured* data: which slot sits on which row at
//! which left edge, checked against a real 512-byte capture. This module owns
//! the *drawn* proportions on top of it: one pitch for every row, a constant
//! gap, and per-key widths expressed in `u` — `1u`, `1.25u`, `1.5u`, `1.75u`,
//! `2u`, `2.25u`, `6.25u`.
//!
//! The only width that overrides the table is Backspace: `layout` keeps the
//! capture's `1.5u` so the measured column order stays untouched, and the
//! drawing widens it to `2u` (the 65% render the vendor app shows), which makes
//! the number row add up to exactly 15u and gives the top row the same right
//! edge as the row under it. It is the last key of its row, so no other key
//! moves.
//!
//! Everything here is pure geometry plus one painter call per key, so the
//! widths can be asserted in a test without a window.

use eframe::egui;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::layout::{self, KeyGeo, GRID_WIDTH, ROWS};
use crate::theme::Theme;

/// Space between two key caps, in points. Constant across rows and columns.
pub const GAP: f32 = 3.0;
/// A key cap never gets thinner than this, so the grid stays legible when the
/// window is at its minimum width.
pub const MIN_KEY_HEIGHT: f32 = 26.0;

/// Drawn width in `u` for keys whose measured width is not the drawn one.
///
/// Slot 79 is Backspace (row 0, the last key of the row).
pub const WIDTH_OVERRIDES: &[(u8, f32)] = &[(79, 2.0)];

/// Drawn left edge for keys whose measured edge is a quarter unit off.
///
/// The capture puts the up-arrow (slot 82) at 13.5u while the row under it puts
/// the down-arrow (slot 83) at 13.75u. Drawing them 0.25u apart reads as a
/// sloppy arrow cluster, so the drawing aligns the column; the measured table
/// keeps the captured edge.
pub const X_OVERRIDES: &[(u8, f32)] = &[(82, 13.75), (87, 14.75)];

/// Width of a key in key units, with the drawn override applied.
pub fn key_width(key: &KeyGeo) -> f32 {
    for (slot, width) in WIDTH_OVERRIDES {
        if *slot == key.slot {
            return *width;
        }
    }
    key.w
}

/// Left edge of a key in key units, with the drawn override applied.
pub fn key_x(key: &KeyGeo) -> f32 {
    for (slot, x) in X_OVERRIDES {
        if *slot == key.slot {
            return *x;
        }
    }
    key.x
}

/// Caps the 65% render shows that this firmware table has no slot for: drawn
/// as a dashed outline, never selectable, so the row reads as a keyboard
/// without pretending the slot exists.
pub const UNMAPPED_CAPS: &[(u8, f32, f32, &str)] = &[(3, 12.25, 1.25, "—")];

/// Total width of one visual row, in key units.
pub fn row_units() -> [f32; ROWS] {
    let mut units = [0.0f32; ROWS];
    for key in layout::HE65_KEYS {
        units[key.row as usize] += key_width(key);
    }
    units
}

/// Right edge of the widest row, in key units. This is what the drawing scales
/// to, so the widest row (the bottom one, with the arrow cluster) is flush with
/// the card and the others end where their keys end.
pub fn grid_width() -> f32 {
    row_units().iter().copied().fold(GRID_WIDTH, f32::max)
}

/// Pixel metrics of one grid: the pitch between key origins and the gap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// Centre-to-centre distance between two neighbouring 1u keys.
    pub pitch: f32,
    /// Gap kept between two neighbouring caps.
    pub gap: f32,
}

impl Metrics {
    /// Fit the grid into `width` points.
    pub fn for_width(width: f32) -> Metrics {
        let pitch = (width / grid_width()).max(8.0);
        Metrics {
            pitch,
            gap: GAP.min(pitch * 0.25),
        }
    }

    /// Side of a 1u cap.
    pub fn unit(&self) -> f32 {
        (self.pitch - self.gap).max(1.0)
    }

    /// Height of a row. The vendor's caps are wider than tall; without the
    /// ceiling the grid grows with the window and eats the editor below it.
    pub fn row_height(&self) -> f32 {
        self.unit().clamp(MIN_KEY_HEIGHT, 46.0)
    }

    /// Height of the whole grid.
    pub fn height(&self) -> f32 {
        ROWS as f32 * (self.row_height() + self.gap) - self.gap
    }

    /// Rect of one key, measured from the top-left of the grid.
    pub fn rect(&self, origin: Pos2, key: &KeyGeo) -> Rect {
        self.rect_at(origin, key.row, key_x(key), key_width(key))
    }

    /// Rect of an arbitrary cell, in units. Used for the keys the measured
    /// table does not map and for the legend strip.
    pub fn rect_at(&self, origin: Pos2, row: u8, x: f32, w: f32) -> Rect {
        let left = origin.x + x * self.pitch;
        let top = origin.y + row as f32 * (self.row_height() + self.gap);
        let width = (w * self.pitch - self.gap).max(4.0);
        Rect::from_min_size(egui::pos2(left, top), Vec2::new(width, self.row_height()))
    }

    /// Font for a key's main legend: scales with the cap, clamped to a legible
    /// band so a 1u key and a 6.25u Space stay readable.
    pub fn legend(&self) -> FontId {
        FontId::proportional((self.unit() * 0.28).clamp(9.0, 13.0))
    }

    /// Font for the small legends (slot id, Fn value).
    pub fn small_legend(&self) -> FontId {
        FontId::monospace((self.unit() * 0.18).clamp(7.0, 10.0))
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
}

/// One key as the painter sees it.
pub struct KeyVisual<'a> {
    /// Main legend (the usage label).
    pub label: &'a str,
    /// Small legend bottom-left (slot id).
    pub sub: Option<String>,
    /// Secondary legend top-left, in the accent: the Fn value.
    pub fn_label: Option<&'a str>,
    pub look: KeyLook,
    /// Draw the legends dimmer (a key outside the current profile).
    pub dim: bool,
}

/// Paint one key cap.
pub fn draw_key(painter: &Painter, theme: &Theme, metrics: &Metrics, rect: Rect, visual: &KeyVisual) {
    let p = theme.palette;
    // The official remap screen colours a cap by what the slot is: light grey
    // with dark ink at rest, mint when the slot was modified, yellow when the
    // key is disabled, red on the Fn layer, and the bright mint for the slot
    // the editor is showing.
    let (fill, stroke, stroke_width, ink): (Color32, Color32, f32, Color32) = match visual.look {
        KeyLook::Rest => (p.key_bg, p.key_border_idle, 1.0, p.text),
        KeyLook::Hover => (p.key_bg_hover, p.accent_hover, 1.0, p.text),
        KeyLook::Selected => (p.key_bg_selected, p.text, 2.0, p.text),
        KeyLook::Dirty => (p.key_bg_dirty, p.key_bg_dirty, 1.0, p.key_text),
        KeyLook::Disabled => (
            p.key_bg_forbidden,
            p.key_border_forbidden,
            1.0,
            p.text,
        ),
        KeyLook::FnLayer => (p.key_bg_fn, p.key_bg_fn, 1.0, p.key_text),
    };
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

    let text_color = if visual.dim {
        p.text_muted
    } else {
        ink
    };
    let sub_color = if visual.dim {
        p.text_muted
    } else if matches!(
        visual.look,
        KeyLook::Rest | KeyLook::Hover | KeyLook::Selected | KeyLook::Disabled
    ) {
        p.text_muted
    } else {
        p.key_text_muted
    };

    let label = fit(visual.label, rect.width() - 6.0, &metrics.legend());
    if visual.fn_label.is_some() {
        // Two legends: the Fn value on top, the base value under it.
        painter.text(
            egui::pos2(rect.center().x, rect.center().y + rect.height() * 0.16),
            Align2::CENTER_CENTER,
            label,
            metrics.legend(),
            text_color,
        );
        painter.text(
            egui::pos2(rect.left() + 4.0, rect.top() + 3.0),
            Align2::LEFT_TOP,
            fit(visual.fn_label.unwrap_or(""), rect.width() - 8.0, &metrics.small_legend()),
            metrics.small_legend(),
            if matches!(visual.look, KeyLook::Selected) {
                p.accent_hover
            } else {
                p.accent
            },
        );
    } else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            metrics.legend(),
            text_color,
        );
    }

    if let Some(sub) = &visual.sub {
        painter.text(
            egui::pos2(rect.right() - 3.0, rect.bottom() - 2.0),
            Align2::RIGHT_BOTTOM,
            sub,
            metrics.small_legend(),
            sub_color,
        );
    }
}

/// Paint one of the caps in [`UNMAPPED_CAPS`]: a dashed outline with no fill,
/// so it reads as "a key is here, the firmware table does not name it".
pub fn draw_unmapped_cap(painter: &Painter, theme: &Theme, rect: Rect, label: &str) {
    let color = theme.palette.border;
    let radius = theme.radius.sm as f32;
    dashed_rect(painter, rect, radius, Stroke::new(1.0_f32, color));
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(theme.type_scale.micro),
        theme.palette.text_muted,
    );
}

fn dashed_rect(painter: &Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let dash = 4.0;
    let step = dash * 2.0;
    let r = rect.shrink(0.5);
    // Top and bottom
    let mut x = r.left() + radius;
    while x < r.right() - radius {
        let end = (x + dash).min(r.right() - radius);
        painter.line_segment([egui::pos2(x, r.top()), egui::pos2(end, r.top())], stroke);
        painter.line_segment(
            [egui::pos2(x, r.bottom()), egui::pos2(end, r.bottom())],
            stroke,
        );
        x += step;
    }
    // Left and right
    let mut y = r.top() + radius;
    while y < r.bottom() - radius {
        let end = (y + dash).min(r.bottom() - radius);
        painter.line_segment([egui::pos2(r.left(), y), egui::pos2(r.left(), end)], stroke);
        painter.line_segment(
            [egui::pos2(r.right(), y), egui::pos2(r.right(), end)],
            stroke,
        );
        y += step;
    }
    // Corners: a quarter arc each, in two short segments.
    for (center, start) in [
        (egui::pos2(r.left() + radius, r.top() + radius), 180.0_f32),
        (egui::pos2(r.right() - radius, r.top() + radius), 270.0),
        (egui::pos2(r.right() - radius, r.bottom() - radius), 0.0),
        (egui::pos2(r.left() + radius, r.bottom() - radius), 90.0),
    ] {
        for k in 0..3 {
            let a0 = (start + k as f32 * 30.0).to_radians();
            let a1 = a0 + 30.0_f32.to_radians();
            painter.line_segment(
                [
                    egui::pos2(center.x + a0.cos() * radius, center.y + a0.sin() * radius),
                    egui::pos2(center.x + a1.cos() * radius, center.y + a1.sin() * radius),
                ],
                stroke,
            );
        }
    }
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

    #[test]
    fn the_drawn_widths_cover_every_proportion_the_layout_uses() {
        let mut got: Vec<f32> = layout::HE65_KEYS.iter().map(key_width).collect();
        got.sort_by(|a, b| a.partial_cmp(b).unwrap());
        got.dedup_by(|a, b| (*a - *b).abs() < 0.001);
        for expected in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 6.25] {
            assert!(
                got.iter().any(|w| (w - expected).abs() < 0.001),
                "{expected}u não aparece na grade: {got:?}"
            );
        }
    }

    #[test]
    fn every_row_adds_up_to_its_keyboard_width() {
        let units = row_units();
        // Number row: Esc + 12 keys of 1u + a 2u Backspace = 15u, which is the
        // row the operator checks first against a real 65%.
        assert!((units[0] - 15.0).abs() < 0.001, "linha numérica = {units:?}");
        // Tab row, home row: 1.5u Tab + 14u, and 1.75u Caps + 13.75u.
        assert!((units[1] - 15.5).abs() < 0.001);
        assert!((units[2] - 15.5).abs() < 0.001);
        // Shift row: 2.25u LShift + 10u of letters + the 1.25u blank the
        // vendor render shows + the arrow cluster. The blank is not a slot,
        // so it does not count as a unit of the measured table.
        assert!((units[3] - 14.25).abs() < 0.001, "linha do shift = {units:?}");
        // Bottom row: 1.25u modifiers, 6.25u Space, and the three arrows.
        assert!((units[4] - 16.75).abs() < 0.001, "linha inferior = {units:?}");
        assert!((grid_width() - 17.0).abs() < 0.001);
    }

    #[test]
    fn the_space_bar_is_six_and_a_quarter_units() {
        let space = layout::HE65_KEYS
            .iter()
            .find(|key| key.name == "Space")
            .expect("Space tem geometria");
        assert_eq!(key_width(space), 6.25);
        assert_eq!(space.slot, 41);
    }

    #[test]
    fn the_backspace_is_drawn_two_units_wide_and_moves_nobody() {
        let backspace = layout::HE65_KEYS
            .iter()
            .find(|key| key.name == "Backspace")
            .unwrap();
        assert_eq!(backspace.w, 1.5, "a medida da captura não muda");
        assert_eq!(key_width(backspace), 2.0, "o desenho usa 2u");
        assert!(
            layout::HE65_KEYS
                .iter()
                .filter(|key| key.row == 0)
                .all(|key| key.slot == 79 || key.right() <= backspace.x + 0.001),
            "Backspace é a última tecla da linha 0"
        );
    }

    #[test]
    fn two_units_of_pitch_leave_one_constant_gap() {
        let metrics = Metrics::for_width(1050.0);
        assert!((metrics.pitch - 1050.0 / 17.0).abs() < 0.001);
        let a = layout::HE65_KEYS.iter().find(|key| key.name == "Q").unwrap();
        let b = layout::HE65_KEYS.iter().find(|key| key.name == "W").unwrap();
        let origin = egui::pos2(0.0, 0.0);
        let ra = metrics.rect(origin, a);
        let rb = metrics.rect(origin, b);
        assert!((rb.left() - ra.right() - metrics.gap).abs() < 0.001);
        assert!((ra.width() - (metrics.pitch - metrics.gap)).abs() < 0.001);
        // The Space bar keeps the same gap on both sides.
        let space = layout::HE65_KEYS.iter().find(|key| key.name == "Space").unwrap();
        let rs = metrics.rect(origin, space);
        assert!((rs.width() - (6.25 * metrics.pitch - metrics.gap)).abs() < 0.001);
    }

    #[test]
    fn no_two_caps_overlap_at_any_width() {
        for width in [320.0f32, 640.0, 900.0, 1200.0] {
            let metrics = Metrics::for_width(width);
            let origin = egui::pos2(10.0, 20.0);
            let rects: Vec<(&str, Rect)> = layout::HE65_KEYS
                .iter()
                .map(|key| (key.name, metrics.rect(origin, key)))
                .collect();
            for (index, (name, a)) in rects.iter().enumerate() {
                for (other, b) in &rects[index + 1..] {
                    if a.intersects(*b) {
                        panic!("{name} e {other} se sobrepõem a {width}px: {a:?} / {b:?}");
                    }
                }
            }
            let widest = rects
                .iter()
                .map(|(_, rect)| rect.right())
                .fold(f32::MIN, f32::max);
            assert!(
                widest <= origin.x + width + 0.5,
                "a grade passa da largura pedida em {width}px"
            );
        }
    }

    #[test]
    fn a_key_never_gets_shorter_than_the_legibility_floor() {
        let tiny = Metrics::for_width(240.0);
        assert!(tiny.row_height() >= MIN_KEY_HEIGHT);
        assert!(tiny.legend().size >= 9.0);
    }

    #[test]
    fn legends_are_cut_to_fit_instead_of_spilling() {
        let font = FontId::proportional(12.0);
        assert_eq!(fit("A", 40.0, &font), "A");
        let cut = fit("Volume +", 40.0, &font);
        assert!(cut.ends_with('.'), "{cut}");
        assert!(cut.len() < "Volume +".len() + 1);
    }
}
