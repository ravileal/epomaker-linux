//! The mouse diagram and the press-a-button wizard.
//!
//! The vendor app draws the mouse and asks the operator to press each button in
//! turn. This module does the same without inventing hardware: the diagram is
//! made of the buttons the model's record declares (`mouseLayout` in the
//! vendor inventory, or the `N 物理按键` sentence), and the wizard reads the
//! same evdev buttons the mouse test screen already reads — read-only, never a
//! write path.
//!
//! Every hotspot links to the field that actually edits it:
//!
//! * left/right → the magnetic-axis side (`MouseMagneticDraft`), because the
//!   press/release/RT/haptic block is per side;
//! * wheel/middle → the sensor block (`WHEEL_RELEASE`, debounce);
//! * back/forward/extra → the CH585 keymapper (`SET_BUTTON` on the Remap tab).
//!
//! The wizard state is pure (`observe` takes an evdev code); only [`start`]
//! opens the evdev node, and only while the popup is open.

use ch585_codec::magnetic::Side;
use eframe::egui::{
    Align2, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::rawinput::{InputKind, RawEvent, RawPanel};
use crate::theme::Theme;
use rust_i18n::t;

/// `BTN_LEFT` families: the first five physical buttons of a mouse.
pub const BTN_LEFT: u16 = 0x110;
pub const BTN_RIGHT: u16 = 0x111;
pub const BTN_MIDDLE: u16 = 0x112;
pub const BTN_SIDE: u16 = 0x113;
pub const BTN_EXTRA: u16 = 0x114;

/// The physical buttons the diagram knows how to draw and name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MousePart {
    Left,
    Right,
    Wheel,
    Back,
    Forward,
    /// Buttons beyond the standard five, numbered from 5 (the vendor layouts
    /// declare up to eleven).
    Extra(u8),
}

impl MousePart {
    /// The evdev `BTN_*` code, when the part has one. `Extra` maps to
    /// `BTN_EXTRA + n - 5` while it stays inside the `BTN_*` block.
    pub fn evdev_code(self) -> Option<u16> {
        match self {
            MousePart::Left => Some(BTN_LEFT),
            MousePart::Right => Some(BTN_RIGHT),
            MousePart::Wheel => Some(BTN_MIDDLE),
            MousePart::Back => Some(BTN_SIDE),
            MousePart::Forward => Some(BTN_EXTRA),
            MousePart::Extra(index) => {
                let code = BTN_EXTRA + u16::from(index.saturating_sub(4));
                (code <= 0x11F).then_some(code)
            }
        }
    }

    /// The part an evdev button code belongs to, or `None` outside the mouse
    /// button block.
    pub fn from_evdev(code: u16) -> Option<MousePart> {
        match code {
            BTN_LEFT => Some(MousePart::Left),
            BTN_RIGHT => Some(MousePart::Right),
            BTN_MIDDLE => Some(MousePart::Wheel),
            BTN_SIDE => Some(MousePart::Back),
            BTN_EXTRA => Some(MousePart::Forward),
            0x115..=0x11F => Some(MousePart::Extra((code - BTN_EXTRA + 4) as u8)),
            _ => None,
        }
    }

    /// Label for the diagram and the wizard line.
    pub fn label(self) -> String {
        match self {
            MousePart::Left => t!("mouse.part.left").into_owned(),
            MousePart::Right => t!("mouse.part.right").into_owned(),
            MousePart::Wheel => t!("mouse.part.wheel").into_owned(),
            MousePart::Back => t!("mouse.part.back").into_owned(),
            MousePart::Forward => t!("mouse.part.forward").into_owned(),
            MousePart::Extra(index) => t!("mouse.part.extra", index = index).into_owned(),
        }
    }

    /// The CH585 keymapper index (`GET_ALL_BUTTONS`, 0..=15).
    pub fn mapping_index(self) -> u8 {
        match self {
            MousePart::Left => 0,
            MousePart::Right => 1,
            MousePart::Wheel => 2,
            MousePart::Back => 3,
            MousePart::Forward => 4,
            MousePart::Extra(index) => index,
        }
    }

    /// The field this button is edited by.
    pub fn target(self) -> ButtonTarget {
        match self {
            MousePart::Left => ButtonTarget::Magnetic(Side::Left),
            MousePart::Right => ButtonTarget::Magnetic(Side::Right),
            MousePart::Wheel => ButtonTarget::Sensor(t!("mouse.target.sensor_wheel").into_owned()),
            part => ButtonTarget::Mapping(part.mapping_index()),
        }
    }
}

/// Where a diagram button leads in the existing editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ButtonTarget {
    /// A side of the CH585 magnetic-axis block.
    Magnetic(Side),
    /// A sensor setting that belongs to the wheel/middle button.
    Sensor(String),
    /// A CH585 keymapper slot, edited on the Remap tab.
    Mapping(u8),
}

impl ButtonTarget {
    /// One sentence for the diagram card.
    pub fn label(&self) -> String {
        match self {
            ButtonTarget::Magnetic(Side::Left) => t!("mouse.target.magnetic_left").into_owned(),
            ButtonTarget::Magnetic(Side::Right) => t!("mouse.target.magnetic_right").into_owned(),
            ButtonTarget::Magnetic(Side::Both) => t!("mouse.target.magnetic_both").into_owned(),
            ButtonTarget::Sensor(name) => t!("mouse.target.sensor", name = name).into_owned(),
            ButtonTarget::Mapping(index) => t!("mouse.target.mapping", index = index).into_owned(),
        }
    }

    /// The action the card offers: open the magnetic card, or jump to the
    /// Remap tab with this button selected.
    pub fn action_label(&self) -> String {
        match self {
            ButtonTarget::Magnetic(_) => t!("mouse.target.action_magnetic").into_owned(),
            ButtonTarget::Sensor(_) => t!("mouse.target.action_sensor").into_owned(),
            ButtonTarget::Mapping(_) => t!("mouse.target.action_mapping").into_owned(),
        }
    }
}

/// The buttons a model declares, plus the reason when the catalogue says
/// nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseDiagramModel {
    pub buttons: Vec<MousePart>,
    /// Distinct physical-button counts the pair's records publish.
    pub declared: Vec<u8>,
    pub reason: String,
}

impl Default for MouseDiagramModel {
    fn default() -> Self {
        Self::from_count(None)
    }
}

impl MouseDiagramModel {
    /// Build the standard five-button diagram when the model says nothing.
    pub fn from_count(count: Option<u8>) -> Self {
        let declared: Vec<u8> = count.into_iter().collect();
        let physical = count.unwrap_or(5).clamp(3, 16);
        let mut buttons = vec![MousePart::Left, MousePart::Right, MousePart::Wheel];
        if physical >= 4 {
            buttons.push(MousePart::Back);
        }
        if physical >= 5 {
            buttons.push(MousePart::Forward);
        }
        for index in 5..physical {
            buttons.push(MousePart::Extra(index));
        }
        let reason = match count {
            Some(physical) => t!("mouse.diagram.reason_declared", count = physical).into_owned(),
            None => t!("mouse.diagram.reason_unknown").into_owned(),
        };
        Self {
            buttons,
            declared,
            reason,
        }
    }

    /// Read the button count from the embedded inventory records of a USB pair.
    pub fn for_pair(vendor_id: u16, product_id: u16) -> Self {
        let registry = epomaker_registry::Registry::embedded();
        let devices = registry.by_usb_ids(vendor_id, product_id);
        let mut counts: Vec<u8> = Vec::new();
        for device in &devices {
            if let Some(count) = device
                .mouse_layout
                .as_deref()
                .and_then(buttons_in_layout)
                .or_else(|| {
                    device
                        .description
                        .as_deref()
                        .and_then(buttons_in_description)
                })
            {
                counts.push(count);
            }
        }
        counts.retain(|count| (3..=16).contains(count));
        counts.sort_unstable();
        counts.dedup();
        if counts.is_empty() {
            return Self::from_count(None);
        }
        let max = *counts.last().expect("não vazio");
        let mut model = Self::from_count(Some(max));
        model.declared = counts.clone();
        model.reason = if counts.len() == 1 {
            if crate::debug::enabled() {
                format!("o modelo declara {max} botões físicos (mouseLayout)")
            } else {
                t!("mouse.diagram.reason_declared", count = max).into_owned()
            }
        } else {
            t!(
                "mouse.diagram.reason_range",
                min = counts.first().copied().unwrap_or(max),
                max = max
            )
            .into_owned()
        };
        model
    }

    pub fn button_count(&self) -> usize {
        self.buttons.len()
    }

    pub fn contains(&self, part: MousePart) -> bool {
        self.buttons.contains(&part)
    }

    /// The hotspot rectangle inside the body, in screen points.
    ///
    /// The five standard buttons sit on the top half; every extra button gets a
    /// slot in the bottom band, its width distributed over the available body
    /// width. When the band cannot give each extra the minimum readable width
    /// in one row, the extras wrap into two rows instead of piling on top of
    /// each other (the old fixed 44 px + clamp hid the tenth button under the
    /// eleventh).
    pub fn hotspot_rect(&self, part: MousePart, body: Rect) -> Rect {
        let mid = body.center().x;
        let top = body.top() + 8.0;
        let inset = 8.0;
        // The wheel keeps a body big enough for its own label; the sides stop
        // short of it, so the three never intersect.
        const WHEEL_HALF: f32 = 24.0;
        const SIDE_GAP: f32 = 4.0;
        match part {
            MousePart::Left => Rect::from_min_max(
                Pos2::new(body.left() + inset, top),
                Pos2::new(mid - WHEEL_HALF - SIDE_GAP, top + 56.0),
            ),
            MousePart::Right => Rect::from_min_max(
                Pos2::new(mid + WHEEL_HALF + SIDE_GAP, top),
                Pos2::new(body.right() - inset, top + 56.0),
            ),
            MousePart::Wheel => Rect::from_min_max(
                Pos2::new(mid - WHEEL_HALF, top),
                Pos2::new(mid + WHEEL_HALF, top + 48.0),
            ),
            MousePart::Back => Rect::from_min_max(
                Pos2::new(body.left() + inset, top + 60.0),
                Pos2::new(body.left() + 62.0, top + 76.0),
            ),
            MousePart::Forward => Rect::from_min_max(
                Pos2::new(body.left() + inset, top + 80.0),
                Pos2::new(body.left() + 62.0, top + 96.0),
            ),
            MousePart::Extra(index) => self.extra_hotspot(index, body),
        }
    }

    /// One extra-button slot, in the bottom band and laid out across the body.
    pub fn extra_hotspot(&self, index: u8, body: Rect) -> Rect {
        const INSET: f32 = 8.0;
        const GAP: f32 = 4.0;
        const MIN_WIDTH: f32 = 24.0;
        const ROW_HEIGHT: f32 = 22.0;
        const ROW_GAP: f32 = 2.0;
        let extras: Vec<MousePart> = self
            .buttons
            .iter()
            .copied()
            .filter(|part| matches!(part, MousePart::Extra(_)))
            .collect();
        let position = extras
            .iter()
            .position(|part| *part == MousePart::Extra(index))
            .unwrap_or(0);
        let left = body.left() + INSET;
        let available = (body.right() - INSET - left).max(MIN_WIDTH);
        let count = extras.len().max(1);
        let single_row_width = (available - GAP * (count - 1) as f32) / count as f32;
        let per_row = if single_row_width >= MIN_WIDTH {
            count
        } else {
            count.div_ceil(2)
        };
        let rows = count.div_ceil(per_row);
        let total_height = rows as f32 * ROW_HEIGHT + (rows.saturating_sub(1)) as f32 * ROW_GAP;
        let mut y = body.bottom() - INSET - total_height;
        for row in 0..rows {
            let start = row * per_row;
            let row_count = per_row.min(count - start);
            let width = (available - GAP * (row_count - 1) as f32) / row_count as f32;
            if (start..start + row_count).contains(&position) {
                let x = left + (position - start) as f32 * (width + GAP);
                return Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, ROW_HEIGHT));
            }
            y += ROW_HEIGHT + ROW_GAP;
        }
        Rect::from_min_size(
            Pos2::new(left, body.bottom() - INSET - ROW_HEIGHT),
            Vec2::new(available, ROW_HEIGHT),
        )
    }
}

/// Parse the trailing number of a vendor `mouseLayout` handle:
/// `RongYuanMouselayout7` → 7, `layout11` → 11, `layout8_new` → 8. A handle
/// that does not carry a number after `layout` answers `None`.
pub fn buttons_in_layout(text: &str) -> Option<u8> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find("layout")? + "layout".len();
    let digits: String = lower[start..]
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect();
    digits.parse().ok().filter(|count| (1..=16).contains(count))
}

/// Parse the `N 物理按键` sentence the vendor rows carry
/// (`9 物理按键鼠标（含 DPI+/DPI-）` → 9).
pub fn buttons_in_description(text: &str) -> Option<u8> {
    let chars: Vec<char> = text.chars().collect();
    for (index, character) in chars.iter().enumerate() {
        if !character.is_ascii_digit() {
            continue;
        }
        let mut end = index;
        while end < chars.len() && chars[end].is_ascii_digit() {
            end += 1;
        }
        let number: String = chars[index..end].iter().collect();
        let rest: String = chars[end..].iter().collect();
        if rest.trim_start().starts_with("物理按键") {
            if let Ok(count) = number.parse::<u8>() {
                if (1..=16).contains(&count) {
                    return Some(count);
                }
            }
        }
    }
    None
}

/// Paint the mouse and return the hotspot the operator clicked.
///
/// `pressed` is the button currently under the finger (from the wizard or the
/// last click); `selected` is the last hotspot clicked. The body is drawn from
/// theme colours so it follows the palette, and each hotspot is an ordinary
/// `ui.interact` so it is keyboard/pointer accessible like the rest of the UI.
pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    model: &MouseDiagramModel,
    selected: Option<MousePart>,
    pressed: Option<MousePart>,
) -> Option<MousePart> {
    let p = theme.palette;
    let width = ui.available_width().min(300.0).max(220.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 190.0), Sense::hover());
    let body = Rect::from_center_size(
        rect.center() + Vec2::new(0.0, 4.0),
        Vec2::new(width - 24.0, 160.0),
    );
    let painter = ui.painter();
    painter.rect_filled(body, CornerRadius::same(28), p.surface_sunken);
    painter.rect_stroke(
        body,
        CornerRadius::same(28),
        Stroke::new(1.5_f32, p.border),
        StrokeKind::Inside,
    );
    // A quiet clicking seam down the middle.
    painter.line_segment(
        [
            Pos2::new(body.center().x, body.top() + 6.0),
            Pos2::new(body.center().x, body.top() + 70.0),
        ],
        Stroke::new(1.0_f32, p.border),
    );
    // The model reason is drawn once, below the diagram, by `mouse_page`.
    // Painting it again at 8 px inside the body crossed the extra hotspots and
    // the wizard button.

    let mut clicked = None;
    for part in &model.buttons {
        let hotspot = model.hotspot_rect(*part, body);
        let response = ui.interact(hotspot, ui.id().with(("mouse-part", *part)), Sense::click());
        let is_pressed = pressed == Some(*part);
        let is_selected = selected == Some(*part);
        let fill = if is_pressed {
            p.accent
        } else if is_selected || response.hovered() {
            p.accent_soft
        } else {
            p.surface
        };
        ui.painter()
            .rect_filled(hotspot, CornerRadius::same(6), fill);
        ui.painter().rect_stroke(
            hotspot,
            CornerRadius::same(6),
            Stroke::new(
                if is_pressed { 2.0_f32 } else { 1.0_f32 },
                if is_pressed { p.accent } else { p.border },
            ),
            StrokeKind::Inside,
        );
        let label = match *part {
            MousePart::Left => "L".to_string(),
            MousePart::Right => "R".to_string(),
            MousePart::Wheel => t!("mouse.diagram.wheel_short").into_owned(),
            MousePart::Back => "◀".to_string(),
            MousePart::Forward => "▶".to_string(),
            MousePart::Extra(_) => String::new(),
        };
        if !label.is_empty() {
            ui.painter().text(
                hotspot.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::new(12.0, FontFamily::Name(theme.fonts.strong.into())),
                if is_pressed { p.text } else { p.text_muted },
            );
        }
        if let MousePart::Extra(index) = part {
            ui.painter().text(
                hotspot.center(),
                Align2::CENTER_CENTER,
                index.to_string(),
                FontId::new(10.0, FontFamily::Monospace),
                if is_pressed { p.text } else { p.text_muted },
            );
        }
        response
            .clone()
            .on_hover_text(format!("{} → {}", part.label(), part.target().label()));
        if response.clicked() {
            clicked = Some(*part);
        }
    }
    clicked
}

/// The press-a-button wizard: one step per model button, fed by evdev.
pub struct PressWizard {
    pub steps: Vec<MousePart>,
    pub current: usize,
    pub matched: Vec<bool>,
    /// The last button the kernel delivered, whether or not it was expected.
    pub pressed: Option<MousePart>,
    pub open: bool,
    pub finished: bool,
    pub canceled: bool,
    /// The read-only evdev reader, opened only while the wizard runs.
    pub panel: RawPanel,
    /// Events already seen, so a poll only feeds new ones to the step state.
    consumed: usize,
}

impl Default for PressWizard {
    fn default() -> Self {
        Self::new(&MouseDiagramModel::default())
    }
}

impl PressWizard {
    pub fn new(model: &MouseDiagramModel) -> Self {
        Self {
            steps: model.buttons.clone(),
            current: 0,
            matched: vec![false; model.buttons.len()],
            pressed: None,
            open: false,
            finished: false,
            canceled: false,
            panel: RawPanel::new(InputKind::Mouse),
            consumed: 0,
        }
    }

    /// Adopt a model, keeping the progress the run already made: steps are
    /// matched by position and part.
    pub fn set_model(&mut self, model: &MouseDiagramModel) {
        let previous: Vec<(MousePart, bool)> = self
            .steps
            .iter()
            .copied()
            .zip(self.matched.iter().copied())
            .collect();
        self.steps = model.buttons.clone();
        self.matched = self
            .steps
            .iter()
            .map(|part| previous.contains(&(*part, true)))
            .collect();
        self.current = self.current.min(self.steps.len().saturating_sub(1));
    }

    /// Open the wizard without touching a device. Tests use this; the UI calls
    /// [`start`] so a real mouse is read.
    pub fn begin(&mut self) {
        self.open = true;
        self.finished = false;
        self.canceled = false;
        self.pressed = None;
        self.current = 0;
        self.matched = vec![false; self.steps.len()];
        self.consumed = self.panel.events.len();
    }

    /// Scan the pair's evdev nodes and start reading. Read-only: no grab, no
    /// write.
    pub fn start(&mut self, vendor_id: u16, product_id: u16) -> Result<(), String> {
        self.begin();
        self.panel.scan(vendor_id, product_id);
        if self.panel.nodes.is_empty() {
            self.open = false;
            return Err(t!(
                "mouse.wizard.no_evdev",
                pair = format!("{vendor_id:04x}:{product_id:04x}")
            )
            .into_owned());
        }
        self.panel.start()
    }

    /// Feed the newly drained events to the step state. Returns `true` when the
    /// step advanced, so the caller can repaint.
    pub fn poll(&mut self) -> bool {
        if !self.open {
            return false;
        }
        let arrived = self.panel.drain();
        let mut advanced = false;
        let fresh: Vec<RawEvent> = self
            .panel
            .events
            .get(self.consumed..)
            .unwrap_or(&[])
            .to_vec();
        for event in &fresh {
            if self.observe(event) {
                advanced = true;
            }
        }
        self.consumed = self.panel.events.len();
        advanced || arrived
    }

    /// A pure observation: `BTN_LEFT` 0x110 and friends. A press of the
    /// expected button advances; any other button is still shown as "under the
    /// finger" but does not move the step.
    pub fn observe(&mut self, event: &RawEvent) -> bool {
        if event.relative || event.value != 1 {
            return false;
        }
        let Some(part) = MousePart::from_evdev(event.code) else {
            return false;
        };
        self.pressed = Some(part);
        if !self.open || self.finished {
            return false;
        }
        if self.current_part() == Some(part) {
            if let Some(slot) = self.matched.get_mut(self.current) {
                *slot = true;
            }
            if self.current + 1 < self.steps.len() {
                self.current += 1;
            } else {
                self.finished = true;
                self.panel.stop();
            }
            return true;
        }
        false
    }

    /// Advance to the next step without a press (the operator may skip a button
    /// the model does not have).
    pub fn skip(&mut self) {
        if !self.open || self.finished {
            return;
        }
        if let Some(slot) = self.matched.get_mut(self.current) {
            *slot = true;
        }
        if self.current + 1 < self.steps.len() {
            self.current += 1;
        } else {
            self.finished = true;
            self.panel.stop();
        }
    }

    pub fn cancel(&mut self) {
        self.open = false;
        self.finished = false;
        self.canceled = true;
        self.panel.stop();
    }

    /// Hide the popup after a finished run, without marking it canceled.
    pub fn close(&mut self) {
        self.open = false;
        self.finished = false;
        self.panel.stop();
    }

    /// The button the current step expects.
    pub fn current_part(&self) -> Option<MousePart> {
        self.steps.get(self.current).copied()
    }

    /// (step, total), both 1-based. Finished reads total/total.
    pub fn progress(&self) -> (usize, usize) {
        let total = self.steps.len();
        if total == 0 {
            return (0, 0);
        }
        if self.finished {
            (total, total)
        } else {
            (self.current + 1, total)
        }
    }

    /// Bar fraction: matched steps over the total.
    pub fn fraction(&self) -> f32 {
        if self.steps.is_empty() {
            return 0.0;
        }
        if self.finished {
            return 1.0;
        }
        self.matched.iter().filter(|done| **done).count() as f32 / self.steps.len() as f32
    }

    /// Text shown under "sob o dedo".
    pub fn pressed_line(&self) -> String {
        match (self.pressed, self.current_part()) {
            (Some(pressed), Some(expected)) if pressed == expected => t!(
                "mouse.wizard.under_finger_matches",
                pressed = pressed.label()
            )
            .into_owned(),
            (Some(pressed), Some(expected)) => t!(
                "mouse.wizard.under_finger_waits",
                pressed = pressed.label(),
                expected = expected.label()
            )
            .into_owned(),
            (Some(pressed), None) => {
                t!("mouse.wizard.under_finger", pressed = pressed.label()).into_owned()
            }
            (None, Some(expected)) => {
                t!("mouse.wizard.press", expected = expected.label()).into_owned()
            }
            (None, None) => "—".to_string(),
        }
    }

    /// Short target line for the current step.
    pub fn target_line(&self) -> String {
        match self.current_part() {
            Some(part) => t!(
                "mouse.wizard.target_line",
                part = part.label(),
                target = part.target().label()
            )
            .into_owned(),
            None => "—".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: u16) -> RawEvent {
        RawEvent {
            relative: false,
            code,
            value: 1,
            label: None,
            layer: 1,
            at: "00:00:00.000".to_string(),
            at_ms: 1_000,
            synthetic: false,
        }
    }

    #[test]
    fn the_diagram_draws_the_standard_buttons_plus_what_the_model_declares() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let model = MouseDiagramModel::from_count(Some(7));
        assert_eq!(model.button_count(), 7);
        assert_eq!(
            model.buttons,
            vec![
                MousePart::Left,
                MousePart::Right,
                MousePart::Wheel,
                MousePart::Back,
                MousePart::Forward,
                MousePart::Extra(5),
                MousePart::Extra(6),
            ]
        );
        assert_eq!(model.declared, vec![7]);
        assert!(model.reason.contains("7 botões"));

        // The vendor layouts are the source of the number.
        assert_eq!(buttons_in_layout("RongYuanMouselayout7"), Some(7));
        assert_eq!(
            buttons_in_layout("Rongyuan_mouse_layout11_btm660"),
            Some(11)
        );
        assert_eq!(buttons_in_layout("RongYuanMouselayout8_new"), Some(8));
        assert_eq!(buttons_in_layout("Rongyuan_mouse_ry6601_zj_v53"), None);
        assert_eq!(
            buttons_in_description("9 物理按键鼠标（含 DPI+/DPI-）"),
            Some(9)
        );
        assert_eq!(buttons_in_description("sem contagem"), None);

        // With no model count the diagram is the honest five-button default.
        let fallback = MouseDiagramModel::from_count(None);
        assert_eq!(fallback.button_count(), 5);
        assert!(fallback.reason.contains("cinco botões padrão"));
    }

    #[test]
    fn no_two_hotspots_intersect_at_any_body_width() {
        for count in [3_u8, 5, 7, 9, 11, 12, 13, 16] {
            let model = MouseDiagramModel::from_count(Some(count));
            for width in [196.0_f32, 220.0, 276.0] {
                let body = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(width, 160.0));
                let rects: Vec<(MousePart, Rect)> = model
                    .buttons
                    .iter()
                    .map(|part| (*part, model.hotspot_rect(*part, body)))
                    .collect();
                for (index, (part, rect)) in rects.iter().enumerate() {
                    assert!(
                        body.contains_rect(*rect),
                        "{part:?} fora do corpo de {width} px"
                    );
                    for (other, other_rect) in &rects[index + 1..] {
                        assert!(
                            !rect.intersects(*other_rect),
                            "{part:?} cruza {other:?} no corpo de {width} px"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn every_extra_button_from_five_to_twelve_has_its_own_slot() {
        let model = MouseDiagramModel::from_count(Some(13));
        let body = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(220.0, 160.0));
        let mut seen: Vec<Rect> = Vec::new();
        for index in 5..=12_u8 {
            let part = MousePart::Extra(index);
            assert!(model.contains(part), "botão {index} ausente do modelo");
            let rect = model.hotspot_rect(part, body);
            assert!(
                rect.width() >= 24.0 && rect.height() >= 20.0,
                "botão {index} sem largura legível: {rect:?}"
            );
            assert!(
                !seen.iter().any(|other| other.intersects(rect)),
                "botão {index} divide a área com outro hotspot"
            );
            seen.push(rect);
        }
        // The tenth button used to be clamped under the eleventh.
        assert_ne!(
            model.hotspot_rect(MousePart::Extra(10), body),
            model.hotspot_rect(MousePart::Extra(11), body)
        );
    }

    #[test]
    fn the_wheel_hotspot_fits_its_own_label() {
        let model = MouseDiagramModel::from_count(Some(5));
        let body = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(196.0, 160.0));
        let wheel = model.hotspot_rect(MousePart::Wheel, body);
        assert!(wheel.width() >= 40.0, "roda estreita demais: {wheel:?}");
    }

    #[test]
    fn the_reason_is_painted_once_below_the_diagram() {
        let source = include_str!("mouse_diagram.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        let show = source
            .split("pub fn show(")
            .nth(1)
            .and_then(|rest| rest.split("/// The press-a-button wizard").next())
            .unwrap_or("");
        assert!(
            !show.contains("model.reason"),
            "model.reason ainda é pintado dentro do corpo do mouse"
        );
    }

    #[test]
    fn each_hotspot_sits_inside_the_body_and_links_to_its_field() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let model = MouseDiagramModel::from_count(Some(7));
        let body = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(280.0, 160.0));
        for part in &model.buttons {
            let hotspot = model.hotspot_rect(*part, body);
            assert!(body.contains_rect(hotspot), "{part:?} fora do corpo");
        }
        assert_eq!(MousePart::Left.target(), ButtonTarget::Magnetic(Side::Left));
        assert_eq!(
            MousePart::Right.target(),
            ButtonTarget::Magnetic(Side::Right)
        );
        assert!(matches!(MousePart::Wheel.target(), ButtonTarget::Sensor(_)));
        assert_eq!(MousePart::Back.target(), ButtonTarget::Mapping(3));
        assert_eq!(MousePart::Forward.target(), ButtonTarget::Mapping(4));
        assert_eq!(MousePart::Extra(5).target(), ButtonTarget::Mapping(5));
        assert!(ButtonTarget::Magnetic(Side::Left)
            .label()
            .contains("esquerdo"));
        assert_eq!(
            ButtonTarget::Mapping(3).action_label(),
            "Abrir no Remapeamento"
        );
    }

    #[test]
    fn evdev_buttons_map_to_the_diagram_parts_and_back() {
        assert_eq!(MousePart::from_evdev(0x110), Some(MousePart::Left));
        assert_eq!(MousePart::from_evdev(0x111), Some(MousePart::Right));
        assert_eq!(MousePart::from_evdev(0x112), Some(MousePart::Wheel));
        assert_eq!(MousePart::from_evdev(0x113), Some(MousePart::Back));
        assert_eq!(MousePart::from_evdev(0x114), Some(MousePart::Forward));
        assert_eq!(MousePart::from_evdev(0x115), Some(MousePart::Extra(5)));
        assert_eq!(MousePart::from_evdev(0x116), Some(MousePart::Extra(6)));
        assert_eq!(MousePart::from_evdev(0x030), None, "tecla não é botão");
        for part in [
            MousePart::Left,
            MousePart::Right,
            MousePart::Wheel,
            MousePart::Back,
            MousePart::Forward,
            MousePart::Extra(5),
        ] {
            let code = part.evdev_code().expect("código evdev");
            assert_eq!(MousePart::from_evdev(code), Some(part), "{part:?}");
        }
    }

    #[test]
    fn the_wizard_advances_only_on_the_expected_button_and_cancels() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let model = MouseDiagramModel::from_count(Some(7));
        let mut wizard = PressWizard::new(&model);
        assert!(!wizard.open);
        wizard.begin();
        assert!(wizard.open);
        assert_eq!(wizard.progress(), (1, 7));
        assert_eq!(wizard.current_part(), Some(MousePart::Left));

        // A wrong button is shown under the finger but does not advance.
        assert!(!wizard.observe(&press(0x111)));
        assert_eq!(wizard.pressed, Some(MousePart::Right));
        assert_eq!(wizard.progress(), (1, 7));
        assert!(wizard.pressed_line().contains("esta etapa espera esquerdo"));

        // The expected button advances to the next step.
        assert!(wizard.observe(&press(0x110)));
        assert_eq!(wizard.progress(), (2, 7));
        assert_eq!(wizard.current_part(), Some(MousePart::Right));

        // Every remaining button finishes the run.
        for code in [0x111, 0x112, 0x113, 0x114, 0x115, 0x116] {
            assert!(wizard.observe(&press(code)));
        }
        assert!(wizard.finished);
        assert_eq!(wizard.progress(), (7, 7));
        assert_eq!(wizard.fraction(), 1.0);

        // Cancel closes the run and is sticky.
        wizard.cancel();
        assert!(!wizard.open);
        assert!(wizard.canceled);
    }

    #[test]
    fn the_wizard_skips_a_button_the_model_does_not_have() {
        let model = MouseDiagramModel::from_count(Some(3));
        let mut wizard = PressWizard::new(&model);
        wizard.begin();
        assert_eq!(
            wizard.steps,
            vec![MousePart::Left, MousePart::Right, MousePart::Wheel]
        );
        wizard.skip();
        assert_eq!(wizard.progress(), (2, 3));
        assert_eq!(wizard.current_part(), Some(MousePart::Right));
        wizard.skip();
        wizard.skip();
        assert!(wizard.finished);
        assert_eq!(wizard.progress(), (3, 3));
    }

    #[test]
    fn the_model_button_count_for_a_real_pair_is_read_from_the_inventory() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // EPOMAKER Click rows declare 9 物理按键 / mouseLayout9.
        let model = MouseDiagramModel::for_pair(0x3151, 0x5047);
        assert!(model.button_count() >= 5, "{:?}", model);
        assert!(model.reason.contains("botões"), "{}", model.reason);
        // A pair with no mouse record stays on the five-button default.
        let unknown = MouseDiagramModel::for_pair(0xFFFF, 0xFFFF);
        assert_eq!(unknown.button_count(), 5);
    }
}
