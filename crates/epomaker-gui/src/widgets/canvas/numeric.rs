//! A numeric field that answers to the arrow keys and to the wheel.
//!
//! `egui::DragValue` covers dragging and typing, but not the two interactions the
//! vendor's own inputs have: `↑`/`↓` stepping and the wheel over the box. This
//! widget keeps the arithmetic in a plain struct so the bounds and the step can
//! be asserted without a window: `↑` never passes `max`, `↓` never passes `min`,
//! and `Shift` takes ten steps at once.

use eframe::egui;
use egui::{Align2, CornerRadius, FontId, Key, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::theme::Theme;

use rust_i18n::t;

/// An integer with a floor, a ceiling and a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberField {
    /// Current value, always kept inside `min..=max`.
    pub value: i64,
    /// Lowest value the field accepts.
    pub min: i64,
    /// Highest value the field accepts.
    pub max: i64,
    /// One arrow press.
    pub step: i64,
}

impl NumberField {
    /// A field at `value`, clamped into `min..=max`, stepping by one.
    pub fn new(value: i64, min: i64, max: i64) -> Self {
        Self {
            value: value.clamp(min, max),
            min,
            max,
            step: 1,
        }
    }

    /// Use a coarser step (the wheel still moves one step).
    pub fn with_step(mut self, step: i64) -> Self {
        self.step = step.max(1);
        self
    }

    /// Set the value, clamped; returns whether it moved.
    pub fn set(&mut self, value: i64) -> bool {
        let next = value.clamp(self.min, self.max);
        if next == self.value {
            return false;
        }
        self.value = next;
        true
    }

    /// `↑` (or `↓`) with an optional `Shift` for ten steps.
    pub fn arrow(&mut self, up: bool, shift: bool) -> bool {
        let delta = self.step * if shift { 10 } else { 1 };
        self.set(self.value + if up { delta } else { -delta })
    }

    /// One wheel notch over the box; `delta_y` follows `egui`'s sign, positive
    /// when the wheel turns up (content scrolls up).
    pub fn wheel(&mut self, delta_y: f32, shift: bool) -> bool {
        if delta_y > 0.5 {
            self.arrow(true, shift)
        } else if delta_y < -0.5 {
            self.arrow(false, shift)
        } else {
            false
        }
    }

    /// Typed text: digits only, clamped; junk is refused, not coerced to zero.
    pub fn typed(&mut self, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        match trimmed.parse::<i64>() {
            Ok(value) => self.set(value),
            Err(_) => false,
        }
    }
}

/// Draw the field: a sunken box with the value, a stepper column and the suffix.
///
/// Clicking the box focuses it, so the arrow keys work after one click; the
/// wheel works while the pointer is over it, without stealing focus.
pub fn number_field(
    ui: &mut Ui,
    theme: &Theme,
    id: &str,
    field: &mut NumberField,
    suffix: &str,
) -> Response {
    let p = theme.palette;
    let height = 26.0;
    let width = 96.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let id = ui.id().with(("campos-numericos", id));
    let mut response = response.union(ui.interact(rect, id, Sense::click()));

    ui.painter()
        .rect_filled(rect, CornerRadius::same(theme.radius.sm), p.surface_raised);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(theme.radius.sm),
        Stroke::new(
            1.0_f32,
            if response.has_focus() {
                p.accent_hover
            } else {
                p.border
            },
        ),
        StrokeKind::Inside,
    );
    let stepper = stepper_rect(rect);
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!("{}{}", field.value, suffix),
        FontId::new(theme.type_scale.small, egui::FontFamily::Proportional),
        if response.has_focus() {
            p.text
        } else {
            p.text_muted
        },
    );
    // Two small chevrons, drawn (not glyphs): the embedded font has no table.
    let up = egui::pos2(stepper.center().x, rect.top() + height * 0.30);
    let down = egui::pos2(stepper.center().x, rect.top() + height * 0.72);
    for (centre, dir) in [(up, -1.0_f32), (down, 1.0_f32)] {
        ui.painter().line_segment(
            [
                egui::pos2(centre.x - 3.5, centre.y + dir * 2.0),
                egui::pos2(centre.x, centre.y - dir * 2.0),
            ],
            Stroke::new(1.2_f32, p.text_muted),
        );
        ui.painter().line_segment(
            [
                egui::pos2(centre.x, centre.y - dir * 2.0),
                egui::pos2(centre.x + 3.5, centre.y + dir * 2.0),
            ],
            Stroke::new(1.2_f32, p.text_muted),
        );
    }

    let mut changed = false;
    let hits = ui.input(|i| i.pointer.interact_pos());
    if response.clicked() {
        response.request_focus();
    }
    // A click on the upper or lower half of the stepper column walks one step,
    // which is the touch path when there is no wheel and no keyboard.
    if response.clicked() {
        if let Some(pos) = hits {
            if stepper.contains(pos) {
                changed |= field.arrow(pos.y < rect.center().y, false);
            }
        }
    }
    if response.hovered() {
        let (wheel, shift) = ui.input(|i| (i.raw_scroll_delta.y, i.modifiers.shift));
        if wheel.abs() > 0.5 {
            changed |= field.wheel(wheel, shift);
        }
    }
    if response.has_focus() {
        let (up, down, shift) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.modifiers.shift,
            )
        });
        if up {
            changed |= field.arrow(true, shift);
        }
        if down {
            changed |= field.arrow(false, shift);
        }
    }
    if changed {
        response.mark_changed();
    }
    response
        .on_hover_text(t!("canvas.numeric.hover", min = field.min, max = field.max).into_owned())
}

/// The stepper column, 14 px wide on the right edge of the box.
fn stepper_rect(rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(rect.right() - 14.0, rect.top()), rect.max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_steps_and_stops_at_the_ceiling() {
        let mut field = NumberField::new(3, 0, 5);
        assert!(field.arrow(true, false));
        assert_eq!(field.value, 4);
        assert!(field.arrow(true, false));
        assert_eq!(field.value, 5);
        assert!(!field.arrow(true, false), "não passa do máximo");
        assert_eq!(field.value, 5);
        assert!(field.arrow(false, false));
        assert_eq!(field.value, 4);
    }

    #[test]
    fn shift_takes_ten_steps_and_still_clamps() {
        let mut field = NumberField::new(0, 0, 200);
        assert!(field.arrow(true, true));
        assert_eq!(field.value, 10);
        field.set(199);
        assert!(field.arrow(true, true));
        assert_eq!(field.value, 200, "o passo grande também respeita o teto");
        field.set(4);
        assert!(field.arrow(false, true));
        assert_eq!(field.value, 0, "e o piso");
    }

    #[test]
    fn the_wheel_follows_its_sign_and_ignores_noise() {
        let mut field = NumberField::new(10, 0, 100);
        assert!(field.wheel(20.0, false));
        assert_eq!(field.value, 11);
        assert!(field.wheel(-20.0, false));
        assert_eq!(field.value, 10);
        assert!(!field.wheel(0.1, false), "ruído não anda um passo");
        assert_eq!(field.value, 10);
        assert!(!field.wheel(-0.1, false));
    }

    #[test]
    fn a_coarse_step_moves_by_that_step() {
        let mut field = NumberField::new(0, 0, 255).with_step(16);
        assert!(field.arrow(true, false));
        assert_eq!(field.value, 16);
        assert!(field.wheel(-20.0, false));
        assert_eq!(field.value, 0);
        assert!(!field.wheel(-20.0, false));
    }

    #[test]
    fn typed_text_is_parsed_or_refused_never_coerced_to_zero() {
        let mut field = NumberField::new(7, 0, 9);
        assert!(!field.typed("9x"), "lixo não vira 0");
        assert_eq!(field.value, 7);
        assert!(field.typed("9"));
        assert_eq!(field.value, 9);
        assert!(
            !field.typed("99") && field.value == 9,
            "clampa em vez de recusar o número"
        );
        assert!(field.typed(" 3 "));
        assert_eq!(field.value, 3);
    }

    #[test]
    fn the_constructor_clamps_an_out_of_range_start() {
        assert_eq!(NumberField::new(50, 0, 10).value, 10);
        assert_eq!(NumberField::new(-5, 0, 10).value, 0);
        assert_eq!(NumberField::new(4, 0, 10).with_step(0).step, 1);
    }
}
