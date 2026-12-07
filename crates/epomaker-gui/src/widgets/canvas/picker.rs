//! An HS colour field with a value slider — the picker the vendor draws instead
//! of the OS dialog.
//!
//! Two drags live here, and they are different gestures on different rects:
//!
//! * the square: `x` walks the hue, `y` the saturation (`arrastar para escolher
//!   cor (matiz/saturação)`);
//! * the bar: `y` walks the value (`slider de cor por toque`) — the same code
//!   path a finger takes, because `egui` reports touch as the primary pointer.
//!
//! The conversion is plain arithmetic, so a test can pin the exact RGB the wire
//! would carry.

use eframe::egui;
use egui::{Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::theme::Theme;

use rust_i18n::t;

/// Hue in degrees `0..360`, saturation and value in `0..=1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hs {
    /// Hue, degrees.
    pub h: f32,
    /// Saturation, 0 = grey, 1 = full colour.
    pub s: f32,
    /// Value (brightness), 0 = black, 1 = full.
    pub v: f32,
}

impl Default for Hs {
    fn default() -> Self {
        Self {
            h: 160.0,
            s: 0.55,
            v: 1.0,
        }
    }
}

impl Hs {
    /// From an sRGB triple.
    pub fn from_rgb(rgb: [u8; 3]) -> Self {
        let r = f32::from(rgb[0]) / 255.0;
        let g = f32::from(rgb[1]) / 255.0;
        let b = f32::from(rgb[2]) / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let h = if delta.abs() < 1e-6 {
            0.0
        } else if (max - r).abs() < 1e-6 {
            60.0 * (((g - b) / delta) % 6.0)
        } else if (max - g).abs() < 1e-6 {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        Self {
            h: if h < 0.0 { h + 360.0 } else { h },
            s: if max <= 0.0 { 0.0 } else { delta / max },
            v: max,
        }
    }

    /// To an sRGB triple, clamped at both ends.
    pub fn to_rgb(self) -> [u8; 3] {
        let h = self.h.rem_euclid(360.0) / 60.0;
        let s = self.s.clamp(0.0, 1.0);
        let v = self.v.clamp(0.0, 1.0);
        let c = v * s;
        let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
        let m = v - c;
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let channel = |value: f32| ((value + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        [channel(r), channel(g), channel(b)]
    }

    /// Drag inside the square: `x` is the hue, `y` the saturation.
    pub fn area(&mut self, pos: Pos2, rect: Rect) -> bool {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return false;
        }
        let fx = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let fy = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let before = *self;
        self.h = fx * 360.0;
        self.s = 1.0 - fy;
        *self != before
    }

    /// Drag on the bar: `y` is the value.
    pub fn slider(&mut self, pos: Pos2, rect: Rect) -> bool {
        if rect.height() <= 0.0 {
            return false;
        }
        let fy = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let before = *self;
        self.v = 1.0 - fy;
        *self != before
    }

    /// The colour at full value, for painting the hue ramp.
    pub fn at(&self, h: f32, s: f32) -> Color32 {
        let [r, g, b] = Hs {
            h,
            s,
            v: self.v.max(0.35),
        }
        .to_rgb();
        Color32::from_rgb(r, g, b)
    }

    /// The picked colour.
    pub fn color(self) -> Color32 {
        let [r, g, b] = self.to_rgb();
        Color32::from_rgb(r, g, b)
    }
}

/// Draw the picker: saturation over hue square, value bar, swatch and the hex.
///
/// Returns the response of the square; the value is written in place. The
/// `.changed()` flag covers both drags, so the caller only has one thing to
/// check before it copies the colour into its draft.
pub fn color_picker(ui: &mut Ui, theme: &Theme, id: &str, hs: &mut Hs) -> Response {
    let p = theme.palette;
    let mut changed = false;
    let mut square_response: Option<Response> = None;
    ui.horizontal(|ui| {
        let square = Vec2::new(148.0, 96.0);
        let (rect, mut response) = ui.allocate_exact_size(square, Sense::click_and_drag());
        // Hue across, saturation down: a 24 × 4 mesh is cheap and smooth enough
        // at this size, and it needs no texture upload.
        let steps_x = 24;
        let steps_y = 4;
        let cell = Vec2::new(
            rect.width() / steps_x as f32,
            rect.height() / steps_y as f32,
        );
        for ix in 0..steps_x {
            for iy in 0..steps_y {
                let fill = hs.at(
                    360.0 * ix as f32 / steps_x as f32,
                    1.0 - iy as f32 / steps_y as f32,
                );
                let cell_rect = Rect::from_min_size(
                    egui::pos2(
                        rect.left() + ix as f32 * cell.x,
                        rect.top() + iy as f32 * cell.y,
                    ),
                    cell + Vec2::splat(0.5),
                );
                ui.painter()
                    .rect_filled(cell_rect, CornerRadius::ZERO, fill);
            }
        }
        ui.painter().rect_stroke(
            rect,
            theme.radius.sm(),
            Stroke::new(1.0_f32, p.border),
            StrokeKind::Inside,
        );
        // Crosshair at the picked hue/saturation.
        let handle = egui::pos2(
            rect.left() + rect.width() * (hs.h / 360.0),
            rect.top() + rect.height() * (1.0 - hs.s),
        );
        ui.painter()
            .circle_stroke(handle, 5.0, Stroke::new(1.6_f32, Color32::WHITE));
        ui.painter()
            .circle_stroke(handle, 6.5, Stroke::new(1.0_f32, Color32::BLACK));

        if (response.dragged() || response.clicked())
            && !response.dragged_by(egui::PointerButton::Secondary)
        {
            if let Some(pos) = response.interact_pointer_pos() {
                changed |= hs.area(pos, rect);
            }
        }

        ui.add_space(6.0);
        let (bar, bar_response) =
            ui.allocate_exact_size(Vec2::new(16.0, square.y), Sense::click_and_drag());
        let bands = 16;
        for band in 0..bands {
            let shade = 1.0 - band as f32 / (bands - 1) as f32;
            let [r, g, b] = Hs { v: shade, ..*hs }.to_rgb();
            let band_rect = Rect::from_min_size(
                egui::pos2(
                    bar.left(),
                    bar.top() + bar.height() * band as f32 / bands as f32,
                ),
                Vec2::new(bar.width(), bar.height() / bands as f32 + 0.5),
            );
            ui.painter()
                .rect_filled(band_rect, CornerRadius::ZERO, Color32::from_rgb(r, g, b));
        }
        ui.painter().rect_stroke(
            bar,
            CornerRadius::same(2),
            Stroke::new(1.0_f32, p.border),
            StrokeKind::Inside,
        );
        let knob_y = bar.top() + bar.height() * (1.0 - hs.v);
        ui.painter().line_segment(
            [
                egui::pos2(bar.left(), knob_y),
                egui::pos2(bar.right(), knob_y),
            ],
            Stroke::new(2.0_f32, Color32::WHITE),
        );
        if (bar_response.dragged() || bar_response.clicked())
            && !bar_response.dragged_by(egui::PointerButton::Secondary)
        {
            if let Some(pos) = bar_response.interact_pointer_pos() {
                changed |= hs.slider(pos, bar);
            }
        }
        bar_response.on_hover_text(t!("canvas.picker.value_hover").into_owned());

        ui.add_space(8.0);
        ui.vertical(|ui| {
            let (swatch, _) = ui.allocate_exact_size(Vec2::new(44.0, 24.0), Sense::hover());
            ui.painter()
                .rect_filled(swatch, CornerRadius::same(3), hs.color());
            ui.painter().rect_stroke(
                swatch,
                CornerRadius::same(3),
                Stroke::new(1.0_f32, p.border),
                StrokeKind::Inside,
            );
            let [r, g, b] = hs.to_rgb();
            ui.label(
                egui::RichText::new(format!("#{r:02x}{g:02x}{b:02x}"))
                    .monospace()
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
            ui.label(
                egui::RichText::new(
                    t!(
                        "canvas.picker.hue_sat",
                        hue = format!("{:.0}", hs.h),
                        sat = format!("{:.0}", hs.s * 100.0)
                    )
                    .into_owned(),
                )
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        });
        if changed {
            response.mark_changed();
        }
        square_response = Some(response);
    });
    let mut response = square_response.expect("o quadrado sempre é alocado");
    let _ = id;
    if changed {
        response.mark_changed();
    }
    response
}

/// Hue-only ramp, for the compact swatch strip some panels use.
pub fn hue_ramp(ui: &mut Ui, theme: &Theme, hs: &mut Hs) -> Response {
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(150.0, 14.0), Sense::click_and_drag());
    let bands = 30;
    for band in 0..bands {
        let h = 360.0 * band as f32 / bands as f32;
        let fill = hs.at(h, 0.85);
        let band_rect = Rect::from_min_size(
            egui::pos2(
                rect.left() + rect.width() * band as f32 / bands as f32,
                rect.top(),
            ),
            Vec2::new(rect.width() / bands as f32 + 0.5, rect.height()),
        );
        ui.painter()
            .rect_filled(band_rect, CornerRadius::ZERO, fill);
    }
    ui.painter().rect_stroke(
        rect,
        theme.radius.sm(),
        Stroke::new(1.0_f32, theme.palette.border),
        StrokeKind::Inside,
    );
    let x = rect.left() + rect.width() * (hs.h / 360.0);
    ui.painter().line_segment(
        [
            egui::pos2(x, rect.top() - 2.0),
            egui::pos2(x, rect.bottom() + 2.0),
        ],
        Stroke::new(2.0_f32, Color32::WHITE),
    );
    if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            hs.h = (((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0)) * 360.0;
            response.mark_changed();
        }
    }
    response
}

/// Text of the picked colour, `#rrggbb`.
pub fn hex(hs: Hs) -> String {
    let [r, g, b] = hs.to_rgb();
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Small helper for pages that want the swatch without the whole picker.
pub fn swatch(ui: &mut Ui, theme: &Theme, rgb: [u8; 3]) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(3),
        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, theme.palette.border),
        StrokeKind::Inside,
    );
    response
}
#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn rect() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), Vec2::new(180.0, 100.0))
    }

    #[test]
    fn hsv_to_rgb_hits_the_primaries() {
        let red = Hs {
            h: 0.0,
            s: 1.0,
            v: 1.0,
        };
        assert_eq!(red.to_rgb(), [255, 0, 0]);
        assert_eq!(
            Hs {
                h: 120.0,
                s: 1.0,
                v: 1.0
            }
            .to_rgb(),
            [0, 255, 0]
        );
        assert_eq!(
            Hs {
                h: 240.0,
                s: 1.0,
                v: 1.0
            }
            .to_rgb(),
            [0, 0, 255]
        );
        assert_eq!(
            Hs {
                h: 0.0,
                s: 0.0,
                v: 1.0
            }
            .to_rgb(),
            [255, 255, 255]
        );
        assert_eq!(
            Hs {
                h: 0.0,
                s: 0.0,
                v: 0.0
            }
            .to_rgb(),
            [0, 0, 0]
        );
    }

    #[test]
    fn rgb_round_trips_through_hs() {
        for rgb in [
            [0x6C, 0xE7, 0xB0],
            [0xFF, 0x00, 0x00],
            [0x12, 0x34, 0x56],
            [0xFF, 0xFF, 0xFF],
            [0x00, 0x00, 0x00],
        ] {
            let back = Hs::from_rgb(rgb).to_rgb();
            for channel in 0..3 {
                assert!(
                    (i16::from(back[channel]) - i16::from(rgb[channel])).abs() <= 1,
                    "{rgb:?} voltou como {back:?}"
                );
            }
        }
    }

    #[test]
    fn dragging_the_square_sets_hue_and_saturation() {
        let area = rect();
        let mut hs = Hs::default();
        // Top-left: hue 0, full saturation.
        assert!(hs.area(pos2(area.left(), area.top()), area));
        assert!(hs.h.abs() < 1e-3);
        assert!((hs.s - 1.0).abs() < 1e-3);
        // Middle: hue 180, saturation 0.5.
        assert!(hs.area(area.center(), area));
        assert!((hs.h - 180.0).abs() < 0.5);
        assert!((hs.s - 0.5).abs() < 0.01);
        // Outside the square clamps instead of wrapping the hue.
        assert!(hs.area(pos2(area.right() + 500.0, area.top() - 500.0), area));
        assert!((hs.h - 360.0).abs() < 0.01);
        assert!((hs.s - 1.0).abs() < 0.01);
        // No movement, no change reported.
        assert!(!hs.area(pos2(area.right() + 500.0, area.top() - 500.0), area));
    }

    #[test]
    fn dragging_the_bar_walks_the_value() {
        let mut hs = Hs {
            v: 0.4,
            ..Hs::default()
        };
        let bar = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(16.0, 100.0));
        assert!(hs.slider(pos2(8.0, 0.0), bar));
        assert!((hs.v - 1.0).abs() < 1e-3);
        assert!(hs.slider(pos2(8.0, 50.0), bar));
        assert!((hs.v - 0.5).abs() < 0.02);
        assert!(hs.slider(pos2(8.0, 100.0), bar));
        assert!(hs.v.abs() < 1e-3);
        assert!(
            !hs.slider(pos2(8.0, 100.0), bar),
            "sem movimento, sem mudança"
        );
    }

    #[test]
    fn the_hex_text_matches_the_picked_colour() {
        let hs = Hs::from_rgb([0x6C, 0xE7, 0xB0]);
        assert_eq!(hex(hs), "#6ce7b0");
        assert_eq!(hs.color(), Color32::from_rgb(0x6C, 0xE7, 0xB0));
    }

    #[test]
    fn a_degenerate_rect_cannot_panic() {
        let mut hs = Hs::default();
        let zero = Rect::from_min_size(pos2(0.0, 0.0), Vec2::ZERO);
        assert!(!hs.area(pos2(1.0, 1.0), zero));
        assert!(!hs.slider(pos2(1.0, 1.0), zero));
    }
}
