//! The interactions a drawn plate owns: zoom, pan, freehand strokes, the
//! draggable DKS point and the suppression of the browser-style context menu.
//!
//! Every interaction is a small state machine plus one **pure** mapping from a
//! pointer position to a value. The mapping is what the tests drive: no window,
//! no GPU, no HID. The `egui` adapters at the bottom only feed the state
//! machine and paint, so a regression in the arithmetic fails `cargo test`
//! instead of waiting for someone to drag a mouse.
//!
//! The canvas never writes to the board. A drag ends on the page's own draft,
//! and the draft still has to go through the one confirmation dialog and the
//! one write engine — [`crate::wire`] stays the only route.

use eframe::egui;
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

use crate::keygrid::{Metrics, KEYS};
use crate::theme::Theme;

use rust_i18n::t;

pub mod history;
pub mod numeric;
pub mod pager;
pub mod picker;
pub mod recorder;

pub use history::History;
pub use numeric::{number_field, NumberField};
pub use pager::{pager_row, Pager};
pub use picker::{color_picker, Hs};
pub use recorder::{key_to_usage, mods_mask, Recorder};

/// The five zoom steps of the key canvas. `level()` is 1..=5, the same scale
/// the vendor app exposes in its bottom-left control.
pub const ZOOM_STEPS: [f32; 5] = [1.0, 1.25, 1.75, 2.5, 4.0];

/// Zoom state of a canvas: one discrete level, never a free float.
///
/// A free factor would let two drivers produce 1.837× and the hit-testing would
/// drift from the drawing. Five steps are what the vendor's own control offers
/// (escala 1..5), and a test pins each step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zoom {
    step: usize,
}

impl Default for Zoom {
    fn default() -> Self {
        Self { step: 0 }
    }
}

impl Zoom {
    /// Highest level the control reaches.
    pub const MAX_LEVEL: usize = ZOOM_STEPS.len();

    /// A canvas at a given level, clamped to 1..=5.
    pub fn at_level(level: usize) -> Self {
        Self {
            step: level.clamp(1, Self::MAX_LEVEL) - 1,
        }
    }

    /// The level shown to the operator: 1..=5.
    pub fn level(self) -> usize {
        self.step + 1
    }

    /// Points per base pixel.
    pub fn scale(self) -> f32 {
        ZOOM_STEPS[self.step]
    }

    /// Jump to a level; `true` when it changed.
    pub fn set_level(&mut self, level: usize) -> bool {
        let next = level.clamp(1, Self::MAX_LEVEL);
        if next == self.level() {
            return false;
        }
        self.step = next - 1;
        true
    }

    /// One step up; `false` at the ceiling.
    pub fn zoom_in(&mut self) -> bool {
        self.set_level(self.level() + 1)
    }

    /// One step down; `false` at the floor.
    pub fn zoom_out(&mut self) -> bool {
        self.set_level(self.level().saturating_sub(1))
    }

    /// One wheel notch. A positive `delta` zooms in, a negative one out.
    ///
    /// The magnitude is deliberately ignored: a trackpad sends a stream of small
    /// deltas and a mouse wheel one large one, and stepping per event keeps both
    /// feeling the same instead of flying to 4× on one flick.
    pub fn wheel(&mut self, delta: f32) -> bool {
        if delta > 0.5 {
            self.zoom_in()
        } else if delta < -0.5 {
            self.zoom_out()
        } else {
            false
        }
    }
}

/// Pan offset of a canvas, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pan {
    /// How far the drawing moved inside its viewport.
    pub offset: Vec2,
}

impl Pan {
    /// Hold Space and drag: the only gesture that moves the plate.
    ///
    /// Without Space the drag belongs to the content (a stroke, a key click),
    /// so this returns `false` and leaves the offset alone.
    pub fn drag(&mut self, space_held: bool, delta: Vec2) -> bool {
        if !space_held {
            return false;
        }
        self.offset += delta;
        delta != Vec2::ZERO
    }

    /// Back to centre.
    pub fn reset(&mut self) {
        self.offset = Vec2::ZERO;
    }

    /// Keep the drawing from being dragged out of reach: at most the overflow
    /// on each axis, never less than zero when the content fits.
    pub fn clamp(&mut self, viewport: Vec2, content: Vec2) {
        let limit = ((content - viewport) * 0.5).max(Vec2::ZERO);
        self.offset.x = self.offset.x.clamp(-limit.x, limit.x);
        self.offset.y = self.offset.y.clamp(-limit.y, limit.y);
    }
}

/// Points one arrow-key press moves the drawing by.
pub const PAN_STEP: f32 = 48.0;

/// A canvas command the keyboard can fire, so the plate is navigable without a
/// mouse: `+`/`−` zoom, arrows pan, `Ctrl+0` recentres.
///
/// The mapping is pure and pinned by tests; the page only feeds it the keys the
/// frame carried. Space + drag and the wheel stay as they were.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasCommand {
    ZoomIn,
    ZoomOut,
    Recenter,
    PanLeft,
    PanRight,
    PanUp,
    PanDown,
}

impl CanvasCommand {
    pub const ALL: [CanvasCommand; 7] = [
        CanvasCommand::ZoomIn,
        CanvasCommand::ZoomOut,
        CanvasCommand::Recenter,
        CanvasCommand::PanLeft,
        CanvasCommand::PanRight,
        CanvasCommand::PanUp,
        CanvasCommand::PanDown,
    ];

    /// The command a key carries, or `None` for a key the canvas ignores.
    ///
    /// The zoom pair is accepted with or without Ctrl so both the labelled
    /// shortcut (`Ctrl+=`) and a bare `+` work; `0` only recentres with Ctrl so
    /// it cannot be swallowed while typing a number elsewhere.
    pub fn for_key(key: egui::Key, mods: egui::Modifiers) -> Option<CanvasCommand> {
        match key {
            egui::Key::Plus | egui::Key::Equals => Some(CanvasCommand::ZoomIn),
            egui::Key::Minus => Some(CanvasCommand::ZoomOut),
            egui::Key::Num0 if mods.ctrl => Some(CanvasCommand::Recenter),
            egui::Key::ArrowLeft => Some(CanvasCommand::PanLeft),
            egui::Key::ArrowRight => Some(CanvasCommand::PanRight),
            egui::Key::ArrowUp => Some(CanvasCommand::PanUp),
            egui::Key::ArrowDown => Some(CanvasCommand::PanDown),
            _ => None,
        }
    }

    /// The shortcut as the status line prints it.
    pub fn label(self) -> &'static str {
        match self {
            CanvasCommand::ZoomIn => "zoom +",
            CanvasCommand::ZoomOut => "zoom −",
            CanvasCommand::Recenter => "recentrar",
            CanvasCommand::PanLeft => "mover para a esquerda",
            CanvasCommand::PanRight => "mover para a direita",
            CanvasCommand::PanUp => "mover para cima",
            CanvasCommand::PanDown => "mover para baixo",
        }
    }

    /// The shortcut in the current locale; [`CanvasCommand::label`] stays
    /// canonical for the callers that still print it.
    pub fn label_localized(self) -> String {
        match self {
            CanvasCommand::ZoomIn => t!("canvas.command.zoom_in").into_owned(),
            CanvasCommand::ZoomOut => t!("canvas.command.zoom_out").into_owned(),
            CanvasCommand::Recenter => t!("canvas.command.recenter").into_owned(),
            CanvasCommand::PanLeft => t!("canvas.command.pan_left").into_owned(),
            CanvasCommand::PanRight => t!("canvas.command.pan_right").into_owned(),
            CanvasCommand::PanUp => t!("canvas.command.pan_up").into_owned(),
            CanvasCommand::PanDown => t!("canvas.command.pan_down").into_owned(),
        }
    }

    /// Apply to the plate state. `true` when anything moved.
    pub fn apply(self, zoom: &mut Zoom, pan: &mut Pan) -> bool {
        match self {
            CanvasCommand::ZoomIn => zoom.zoom_in(),
            CanvasCommand::ZoomOut => zoom.zoom_out(),
            CanvasCommand::Recenter => {
                let moved = pan.offset != Vec2::ZERO;
                pan.reset();
                moved
            }
            CanvasCommand::PanLeft => {
                pan.offset.x -= PAN_STEP;
                true
            }
            CanvasCommand::PanRight => {
                pan.offset.x += PAN_STEP;
                true
            }
            CanvasCommand::PanUp => {
                pan.offset.y -= PAN_STEP;
                true
            }
            CanvasCommand::PanDown => {
                pan.offset.y += PAN_STEP;
                true
            }
        }
    }
}

/// Drop the secondary-button presses of this frame, so no context menu can open
/// over the canvas.
///
/// `egui` opens nothing by itself, but a [`egui::TextEdit`] under the pointer or
/// an embedder's own menu reads the same event queue. Removing the press before
/// any widget sees it is the one place that guarantee can be made; the return
/// value is how many events were swallowed, which is what the test asserts.
pub fn suppress_context_menu(ctx: &egui::Context) -> usize {
    let mut swallowed = 0;
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            let secondary_press = matches!(
                event,
                egui::Event::PointerButton {
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    ..
                }
            );
            if secondary_press {
                swallowed += 1;
            }
            !secondary_press
        });
    });
    swallowed
}

/// Slots whose caps a straight stroke from `from` to `to` crosses.
///
/// The segment is sampled at a quarter of a key, so a fast drag cannot hop over
/// a cap between two frames — the bug that makes freehand drawing feel like it
/// drops keys. Samples are deduplicated in stroke order.
pub fn stroke_slots(from: Pos2, to: Pos2, origin: Pos2, metrics: &Metrics) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let length = from.distance(to);
    let sample = (metrics.unit() * 0.25).max(1.5);
    let steps = ((length / sample).ceil() as usize).max(1);
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let point = from + (to - from) * t;
        for key in KEYS {
            if metrics.rect(origin, key).contains(point) && !out.contains(&key.slot) {
                out.push(key.slot);
            }
        }
    }
    out
}

/// A freehand stroke over the key grid: from the press to the release.
#[derive(Clone, Debug, Default)]
pub struct Freehand {
    last: Option<Pos2>,
    painted: Vec<u8>,
}

impl Freehand {
    /// Start a stroke at `at`; returns the slots already under the pointer.
    pub fn begin(&mut self, at: Pos2, origin: Pos2, metrics: &Metrics) -> Vec<u8> {
        self.last = Some(at);
        self.painted.clear();
        let slots = stroke_slots(at, at, origin, metrics);
        self.painted = slots.clone();
        slots
    }

    /// Continue the stroke; returns only the slots this segment adds.
    pub fn extend(&mut self, at: Pos2, origin: Pos2, metrics: &Metrics) -> Vec<u8> {
        let Some(from) = self.last.replace(at) else {
            return self.begin(at, origin, metrics);
        };
        let mut fresh = Vec::new();
        for slot in stroke_slots(from, at, origin, metrics) {
            if !self.painted.contains(&slot) {
                self.painted.push(slot);
                fresh.push(slot);
            }
        }
        fresh
    }

    /// End the stroke; the next one starts clean.
    pub fn end(&mut self) {
        self.last = None;
        self.painted.clear();
    }

    /// True while a stroke is in progress.
    pub fn active(&self) -> bool {
        self.last.is_some()
    }

    /// Slots painted so far in this stroke.
    pub fn painted(&self) -> &[u8] {
        &self.painted
    }
}

/// Snap a millimetre value to the count the block actually stores.
///
/// The wire keeps integer counts (`0.005 mm` → ×200 on the HE65 V2), so a float
/// from a drag has to land on that grid before it becomes a plan; otherwise the
/// read-back would differ by one count and the write would report a mismatch
/// the operator never caused.
pub fn snap_mm(mm: f32, precision: royuan_codec::magnetic::Precision) -> f32 {
    // Only the count grid lives here: the field's `MmRange` is applied by the
    // caller, because the dead zone starts at 0.0 and the travel at 0.1.
    match royuan_codec::magnetic::mm_to_counts(mm, precision) {
        Ok(counts) => royuan_codec::magnetic::counts_to_mm(counts, precision),
        Err(_) => mm,
    }
}

/// Map a pointer position on a horizontal travel track to a snapped stage value.
///
/// The track runs left = `range.min`, right = `range.max`; the value is snapped
/// to the wire counts and clamped to the field's own range.
pub fn stage_from_pointer(
    pos: Pos2,
    track: Rect,
    range: royuan_codec::magnetic::MmRange,
    precision: royuan_codec::magnetic::Precision,
) -> f32 {
    let t = if track.width() <= 0.0 {
        0.0
    } else {
        ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0)
    };
    let raw = range.min + t * (range.max - range.min);
    snap_mm(raw, precision).clamp(range.min, range.max)
}

/// Two DKS stages on one track: the press point is dragged, the release point
/// follows, and they may never cross.
///
/// Returns `(press, release)` with `release <= press - gap`, `gap` in mm (one
/// wire count on the HE65 V2). The press is the actuation point and keeps its
/// value; the release is clamped below it, so dragging the release past the
/// press can never invert the rule.
pub fn order_stages(press: f32, release: f32, gap: f32) -> (f32, f32) {
    let floor = press - gap.max(0.0);
    (press, release.min(floor))
}

/// Draw one horizontal stage track and let the operator drag its point.
///
/// The strip is the DKS editor: a ruler from `range.min` to `range.max`, the
/// wire's own tick marks, and a draggable dot. It returns the response; the
/// value is written in place, already snapped.
pub fn dks_strip(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    range: royuan_codec::magnetic::MmRange,
    precision: royuan_codec::magnetic::Precision,
    value: &mut f32,
) -> Response {
    let p = theme.palette;
    ui.label(
        egui::RichText::new(label)
            .size(theme.type_scale.micro)
            .color(p.text_muted),
    );
    let height = 34.0;
    let (rect, mut response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().min(420.0).max(160.0), height),
        Sense::click_and_drag(),
    );
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + 8.0, rect.center().y - 3.0),
        egui::pos2(rect.right() - 8.0, rect.center().y + 3.0),
    );
    ui.painter()
        .rect_filled(track, CornerRadius::same(3), p.surface_sunken);
    ui.painter().rect_stroke(
        track,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, p.border),
        StrokeKind::Inside,
    );
    // One tick per 0.5 mm of the field's range: enough to read the scale, few
    // enough not to become a hatched bar.
    let ticks = ((range.max - range.min) / 0.5).round().max(1.0) as usize;
    for tick in 0..=ticks {
        let x = egui::lerp(track.left()..=track.right(), tick as f32 / ticks as f32);
        ui.painter().line_segment(
            [
                egui::pos2(x, track.bottom()),
                egui::pos2(x, track.bottom() + 3.0),
            ],
            Stroke::new(1.0_f32, p.border_strong),
        );
    }
    let t = ((*value - range.min) / (range.max - range.min)).clamp(0.0, 1.0);
    let knob = egui::pos2(
        egui::lerp(track.left()..=track.right(), t),
        track.center().y,
    );
    ui.painter().circle_filled(
        knob,
        7.0,
        if response.hovered() || response.dragged() {
            p.accent_hover
        } else {
            p.accent
        },
    );
    ui.painter()
        .circle_stroke(knob, 7.0, Stroke::new(1.5_f32, p.surface));
    ui.painter().text(
        egui::pos2(rect.right() - 8.0, rect.top() + 2.0),
        Align2::RIGHT_TOP,
        t!(
            "canvas.dks_strip.value_step",
            value = format!("{value:.3}"),
            step = format!("{:.3}", precision.mm_per_count())
        )
        .into_owned(),
        FontId::monospace(theme.type_scale.micro),
        p.text_muted,
    );

    if (response.dragged() || response.clicked())
        && !response.dragged_by(egui::PointerButton::Secondary)
    {
        if let Some(pos) = response.interact_pointer_pos() {
            let next = stage_from_pointer(pos, track, range, precision);
            if (next - *value).abs() > f32::EPSILON {
                *value = next;
                response.mark_changed();
            }
        }
    }
    response
}

/// The zoom strip under a plate: `−  2/5  +  ·  Espaço + arrastar move`.
///
/// Returns `true` when the level changed, so the page can keep the pan inside
/// the new content size in the same frame.
pub fn zoom_bar(ui: &mut Ui, theme: &Theme, zoom: &mut Zoom) -> bool {
    let p = theme.palette;
    let mut changed = false;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                zoom.level() > 1,
                egui::Button::new("−").min_size(Vec2::splat(22.0)),
            )
            .on_hover_text(t!("canvas.zoom_bar.zoom_out_hover").into_owned())
            .clicked()
        {
            changed |= zoom.zoom_out();
        }
        ui.label(
            egui::RichText::new(format!("{}/{}", zoom.level(), Zoom::MAX_LEVEL))
                .size(theme.type_scale.micro)
                .color(p.text_muted),
        );
        if ui
            .add_enabled(
                zoom.level() < Zoom::MAX_LEVEL,
                egui::Button::new("+").min_size(Vec2::splat(22.0)),
            )
            .on_hover_text(t!("canvas.zoom_bar.zoom_in_hover").into_owned())
            .clicked()
        {
            changed |= zoom.zoom_in();
        }
        ui.label(
            egui::RichText::new(t!("canvas.zoom_bar.hint").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_muted),
        );
    });
    changed
}

/// A viewport for a zoomed, panned plate: content size, the visible rect and
/// where the drawing starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// The visible box, in screen points.
    pub rect: Rect,
    /// Where the drawing's own origin (0,0) sits, in screen points.
    pub origin: Pos2,
}

impl Viewport {
    /// Fit `content` into `rect` at `zoom` and offset it by `pan`.
    ///
    /// The pan is clamped here so the caller cannot scroll the drawing into
    /// blankness: at most half the overflow on each axis stays reachable.
    pub fn new(rect: Rect, content: Vec2, zoom: Zoom, pan: &mut Pan) -> Self {
        let scaled = content * zoom.scale();
        pan.clamp(rect.size(), scaled);
        // Centre the drawing when it is smaller than the viewport, and keep its
        // top-left when it is larger and unscrolled.
        let extra = ((rect.size() - scaled) * 0.5).max(Vec2::ZERO);
        let origin = rect.min + extra + pan.offset;
        Self { rect, origin }
    }

    /// A key rect is only interactive while its centre is on screen: a key
    /// clipped by the zoom must not steal clicks from the plate.
    pub fn key_visible(&self, key_rect: Rect) -> bool {
        self.rect.contains(key_rect.center())
    }
}

/// Fill the background of a plate and its hairline.
pub fn plate(ui: &Ui, theme: &Theme, rect: Rect) {
    let p = theme.palette;
    ui.painter()
        .rect_filled(rect, theme.radius.lg(), p.surface_sunken);
    ui.painter().rect_stroke(
        rect,
        theme.radius.lg(),
        Stroke::new(1.0_f32, p.border),
        StrokeKind::Inside,
    );
}

/// Ink that stays readable on a filled swatch of `fill`.
pub fn ink_on(fill: Color32) -> Color32 {
    let luma =
        0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if luma > 150.0 {
        Color32::from_black_alpha(200)
    } else {
        Color32::from_white_alpha(230)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, RawInput};

    fn metrics() -> Metrics {
        Metrics::for_width(crate::keygrid::SVG_WIDTH)
    }

    // ------------------------------------------------------- keyboard canvas
    #[test]
    fn the_keyboard_maps_to_the_zoom_pan_and_recentre_commands() {
        use egui::{Key, Modifiers};
        assert_eq!(
            CanvasCommand::for_key(Key::Plus, Modifiers::NONE),
            Some(CanvasCommand::ZoomIn)
        );
        assert_eq!(
            CanvasCommand::for_key(Key::Equals, Modifiers::CTRL),
            Some(CanvasCommand::ZoomIn)
        );
        assert_eq!(
            CanvasCommand::for_key(Key::Minus, Modifiers::NONE),
            Some(CanvasCommand::ZoomOut)
        );
        assert_eq!(
            CanvasCommand::for_key(Key::ArrowLeft, Modifiers::NONE),
            Some(CanvasCommand::PanLeft)
        );
        assert_eq!(
            CanvasCommand::for_key(Key::ArrowDown, Modifiers::NONE),
            Some(CanvasCommand::PanDown)
        );
        // `0` only recentres with Ctrl: a bare zero has to stay typeable.
        assert_eq!(CanvasCommand::for_key(Key::Num0, Modifiers::NONE), None);
        assert_eq!(
            CanvasCommand::for_key(Key::Num0, Modifiers::CTRL),
            Some(CanvasCommand::Recenter)
        );
        assert_eq!(CanvasCommand::for_key(Key::A, Modifiers::NONE), None);
    }

    #[test]
    fn each_command_moves_exactly_what_its_name_says() {
        let mut zoom = Zoom::default();
        let mut pan = Pan::default();
        assert!(CanvasCommand::ZoomIn.apply(&mut zoom, &mut pan));
        assert_eq!(zoom.level(), 2);
        assert!(CanvasCommand::ZoomOut.apply(&mut zoom, &mut pan));
        assert_eq!(zoom.level(), 1);
        assert!(!CanvasCommand::ZoomOut.apply(&mut zoom, &mut pan), "no 1× there is nothing below");
        CanvasCommand::ZoomOut.apply(&mut zoom, &mut pan);
        assert_eq!(zoom.level(), 1);
        CanvasCommand::PanRight.apply(&mut zoom, &mut pan);
        assert_eq!(pan.offset, vec2(PAN_STEP, 0.0));
        CanvasCommand::PanDown.apply(&mut zoom, &mut pan);
        assert_eq!(pan.offset, vec2(PAN_STEP, PAN_STEP));
        CanvasCommand::PanLeft.apply(&mut zoom, &mut pan);
        CanvasCommand::PanUp.apply(&mut zoom, &mut pan);
        assert_eq!(pan.offset, Vec2::ZERO);
        CanvasCommand::PanUp.apply(&mut zoom, &mut pan);
        assert!(CanvasCommand::Recenter.apply(&mut zoom, &mut pan));
        assert_eq!(pan.offset, Vec2::ZERO);
        assert!(!CanvasCommand::Recenter.apply(&mut zoom, &mut pan));
        // Every command the page can fire has a label; the strip prints it.
        for command in CanvasCommand::ALL {
            assert!(!command.label().is_empty());
        }
    }

    // ------------------------------------------------------------------ zoom
    #[test]
    fn the_zoom_has_exactly_five_steps_and_stops_at_both_ends() {
        let mut zoom = Zoom::default();
        assert_eq!(zoom.level(), 1);
        assert!((zoom.scale() - ZOOM_STEPS[0]).abs() < f32::EPSILON);
        for level in 2..=Zoom::MAX_LEVEL {
            assert!(zoom.zoom_in(), "degrau {level} tem de existir");
            assert_eq!(zoom.level(), level);
            assert!((zoom.scale() - ZOOM_STEPS[level - 1]).abs() < f32::EPSILON);
        }
        assert!(!zoom.zoom_in(), "o sexto degrau não existe");
        assert_eq!(zoom.level(), 5);
        for _ in 0..4 {
            assert!(zoom.zoom_out());
        }
        assert_eq!(zoom.level(), 1);
        assert!(!zoom.zoom_out(), "não desce abaixo de 1×");
        assert!((zoom.scale() - 1.0).abs() < f32::EPSILON);
        // The scale only grows with the level.
        for pair in ZOOM_STEPS.windows(2) {
            assert!(pair[1] > pair[0]);
        }
        assert_eq!(Zoom::at_level(0).level(), 1);
        assert_eq!(Zoom::at_level(9).level(), 5);
    }

    #[test]
    fn the_wheel_moves_one_step_per_event_and_ignores_noise() {
        let mut zoom = Zoom::default();
        assert!(zoom.wheel(50.0), "uma volta para cima aumenta");
        assert_eq!(zoom.level(), 2);
        assert!(!zoom.wheel(0.2), "ruído de trackpad não muda o degrau");
        assert_eq!(zoom.level(), 2);
        assert!(zoom.wheel(-50.0));
        assert_eq!(zoom.level(), 1);
        assert!(!zoom.wheel(-50.0), "sem degrau abaixo de 1×");
        assert_eq!(zoom.level(), 1);
    }

    // ------------------------------------------------------------------- pan
    #[test]
    fn space_is_what_turns_a_drag_into_a_pan() {
        let mut pan = Pan::default();
        assert!(
            !pan.drag(false, vec2(30.0, 12.0)),
            "sem Espaço, o arrasto é do conteúdo"
        );
        assert_eq!(pan.offset, Vec2::ZERO);
        assert!(pan.drag(true, vec2(30.0, 12.0)));
        assert_eq!(pan.offset, vec2(30.0, 12.0));
        pan.reset();
        assert_eq!(pan.offset, Vec2::ZERO);
    }

    #[test]
    fn the_pan_cannot_leave_the_content_off_screen() {
        let mut pan = Pan {
            offset: vec2(900.0, -900.0),
        };
        // Content smaller than the viewport: no room to pan at all.
        pan.clamp(vec2(800.0, 300.0), vec2(600.0, 200.0));
        assert_eq!(pan.offset, Vec2::ZERO);

        // Content 400 px wider and 100 px taller: 200 and 50 px of reach.
        pan.offset = vec2(900.0, -900.0);
        pan.clamp(vec2(800.0, 300.0), vec2(1200.0, 400.0));
        assert_eq!(pan.offset, vec2(200.0, -50.0));
    }

    #[test]
    fn the_viewport_centres_a_small_drawing_and_offsets_a_large_one() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 100.0));
        let mut pan = Pan::default();
        let small = Viewport::new(rect, vec2(200.0, 100.0), Zoom::default(), &mut pan);
        assert_eq!(small.origin, pos2(110.0, 20.0));
        assert_eq!(pan.offset, Vec2::ZERO);

        pan.offset = vec2(-60.0, 0.0);
        let large = Viewport::new(rect, vec2(600.0, 300.0), Zoom::at_level(2), &mut pan);
        // At 1.25× the content is 750 × 375, wider and taller than the plate.
        assert_eq!(large.origin.x, 10.0 - 60.0);
        assert!(large.rect.contains(pos2(200.0, 60.0)));
    }

    // --------------------------------------------------------- context menu
    #[test]
    fn the_secondary_press_is_swallowed_before_any_widget_sees_it() {
        let ctx = egui::Context::default();
        let secondary = egui::Event::PointerButton {
            pos: pos2(10.0, 10.0),
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        let primary = egui::Event::PointerButton {
            pos: pos2(10.0, 10.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        let input = RawInput {
            events: vec![primary.clone(), secondary.clone()],
            ..Default::default()
        };
        ctx.begin_pass(input);
        assert_eq!(
            suppress_context_menu(&ctx),
            1,
            "um clique direito, um evento"
        );
        let left = ctx.input(|i| i.events.clone());
        assert_eq!(left, vec![primary], "o clique esquerdo continua vivo");
        assert_eq!(suppress_context_menu(&ctx), 0, "nada mais a suprimir");
        let _ = ctx.end_pass();
    }

    // --------------------------------------------------------------- freehand
    #[test]
    fn a_horizontal_stroke_paints_every_cap_it_crosses() {
        let m = metrics();
        let origin = pos2(0.0, 0.0);
        let start = m.rect(origin, &KEYS[0]).center();
        let end = m.rect(origin, &KEYS[2]).center();
        let slots = stroke_slots(start, end, origin, &m);
        assert_eq!(slots, vec![KEYS[0].slot, KEYS[1].slot, KEYS[2].slot]);
    }

    #[test]
    fn a_stroke_never_hopped_over_a_cap_and_paints_it_once() {
        let m = metrics();
        let origin = pos2(0.0, 0.0);
        // A jump from Escape to Digit4 in one frame would skip three caps if the
        // stroke were only sampled at its ends.
        let from = m.rect(origin, &KEYS[0]).center();
        let to = m.rect(origin, &KEYS[4]).center();
        let slots = stroke_slots(from, to, origin, &m);
        assert_eq!(slots.len(), 5);
        let mut unique = slots.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 5, "nenhum slot repetido na amostragem");
    }

    #[test]
    fn a_freehand_stroke_only_reports_the_new_caps() {
        let m = metrics();
        let origin = pos2(0.0, 0.0);
        let mut ink = Freehand::default();
        let first = ink.begin(m.rect(origin, &KEYS[0]).center(), origin, &m);
        assert_eq!(first, vec![KEYS[0].slot]);
        assert!(ink.active());
        let more = ink.extend(m.rect(origin, &KEYS[2]).center(), origin, &m);
        assert_eq!(more, vec![KEYS[1].slot, KEYS[2].slot]);
        let again = ink.extend(m.rect(origin, &KEYS[1]).center(), origin, &m);
        assert!(again.is_empty(), "voltar sobre o já pintado não repinta");
        ink.end();
        assert!(!ink.active());
        assert!(ink.painted().is_empty());
    }

    #[test]
    fn a_stroke_outside_the_plate_paints_nothing() {
        let m = metrics();
        let slots = stroke_slots(pos2(-50.0, -50.0), pos2(-10.0, -10.0), pos2(0.0, 0.0), &m);
        assert!(slots.is_empty());
    }

    // ------------------------------------------------------------------- DKS
    #[test]
    fn the_dks_point_snaps_to_the_wire_counts() {
        use royuan_codec::magnetic::Precision;
        let p = Precision::Mm0_005;
        // 1.2345 mm is not a count on a ×200 grid; 1.235 is (247 counts).
        let snapped = snap_mm(1.2345, p);
        assert!((snapped - 1.235).abs() < 1e-4, "veio {snapped}");
        assert!(royuan_codec::magnetic::is_on_step(
            snapped,
            p.mm_per_count()
        ));
        // Every snap is idempotent: a second drag over the same point does not
        // drift by a count.
        assert!((snap_mm(snapped, p) - snapped).abs() < 1e-6);
        // The snap does not clamp: the field's own range does, so the dead zone
        // can reach 0.0 while the travel stops at 0.1.
        assert!((snap_mm(0.05, p) - 0.05).abs() < 1e-6);
        assert!(
            snap_mm(f32::NAN, p).is_nan(),
            "um valor inválido não vira número"
        );
    }

    #[test]
    fn dragging_the_dks_point_maps_position_to_travel() {
        use royuan_codec::magnetic::{MmRange, Precision};
        let track = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 10.0));
        let p = Precision::Mm0_005;
        let left = stage_from_pointer(pos2(0.0, 5.0), track, MmRange::TRAVEL, p);
        let right = stage_from_pointer(pos2(200.0, 5.0), track, MmRange::TRAVEL, p);
        let middle = stage_from_pointer(pos2(100.0, 5.0), track, MmRange::TRAVEL, p);
        assert!((left - MmRange::TRAVEL.min).abs() < 1e-3);
        assert!((right - MmRange::TRAVEL.max).abs() < 1e-3);
        assert!((middle - 2.05).abs() < 0.02, "meio da régua veio {middle}");
        // Off the track still clamps instead of wrapping.
        assert!(
            (stage_from_pointer(pos2(-40.0, 5.0), track, MmRange::TRAVEL, p) - MmRange::TRAVEL.min)
                .abs()
                < 1e-3
        );
        assert!(
            (stage_from_pointer(pos2(900.0, 5.0), track, MmRange::TRAVEL, p) - MmRange::TRAVEL.max)
                .abs()
                < 1e-3
        );
    }

    #[test]
    fn two_dks_stages_never_cross() {
        assert_eq!(
            order_stages(2.0, 1.0, 0.005),
            (2.0, 1.0),
            "ordem válida fica igual"
        );
        let (press, release) = order_stages(1.0, 1.0, 0.005);
        assert!((press - 1.0).abs() < 1e-6, "o acionamento não se move");
        assert!((release - 0.995).abs() < 1e-6, "a liberação desce um passo");
        assert!(release <= press - 0.005 + 1e-6);
        // Clamping the release also holds when it is dragged way past.
        let (_, clamped) = order_stages(1.0, 3.0, 0.005);
        assert!((clamped - 0.995).abs() < 1e-6);
    }

    #[test]
    fn the_same_stage_widget_covers_the_dead_zone_from_zero() {
        use royuan_codec::magnetic::{MmRange, Precision};
        // O mesmo mapeamento do travel serve à zona morta: 0.0 no extremo
        // esquerdo, 1.0 no direito, preso ao passo do fio (0.005 mm).
        let track = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 10.0));
        let p = Precision::Mm0_005;
        let left = stage_from_pointer(pos2(0.0, 5.0), track, MmRange::DEAD_ZONE, p);
        let right = stage_from_pointer(pos2(100.0, 5.0), track, MmRange::DEAD_ZONE, p);
        let quarter = stage_from_pointer(pos2(25.0, 5.0), track, MmRange::DEAD_ZONE, p);
        assert!((left - 0.0).abs() < 1e-6, "a zona morta começa em zero");
        assert!((right - 1.0).abs() < 1e-6);
        assert!((quarter - 0.25).abs() < 1e-3, "veio {quarter}");
        assert!(royuan_codec::magnetic::is_on_step(quarter, p.mm_per_count()));
        assert!(
            (stage_from_pointer(pos2(-9.0, 5.0), track, MmRange::DEAD_ZONE, p) - 0.0).abs()
                < 1e-6
        );
    }

    // ------------------------------------------------------------ draw pass
    /// Every widget in this module has to survive a frame with no window: a
    /// backend is not needed to catch a panic in the painting code, and a click
    /// that was never simulated must not fake `.changed()`.
    #[test]
    fn every_widget_paints_a_frame_without_a_backend() {
        use crate::widgets::canvas::numeric::NumberField;
        use egui::CentralPanel;
        use royuan_codec::magnetic::{MmRange, Precision};

        let ctx = egui::Context::default();
        let theme = crate::theme::Theme::official();
        theme.install(&ctx);
        let mut zoom = Zoom::default();
        let mut hs = picker::Hs::from_rgb([0x6C, 0xE7, 0xB0]);
        let mut field = NumberField::new(3, 0, 15);
        let mut pager = pager::Pager::new(4);
        pager.set_total(30);
        let mut stage = 1.2_f32;
        let mut any_changed = false;

        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput::default());
            CentralPanel::default().show(&ctx, |ui| {
                zoom_bar(ui, &theme, &mut zoom);
                any_changed |= picker::color_picker(ui, &theme, "cor", &mut hs).changed();
                any_changed |= numeric::number_field(ui, &theme, "n", &mut field, " mm").changed();
                any_changed |= pager::pager_row(ui, &theme, "p", &mut pager);
                any_changed |= dks_strip(
                    ui,
                    &theme,
                    "DKS",
                    MmRange::TRAVEL,
                    Precision::Mm0_005,
                    &mut stage,
                )
                .changed();
                let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(120.0, 40.0));
                plate(ui, &theme, rect);
            });
            let _ = ctx.end_pass();
        }
        assert!(
            !any_changed,
            "sem ponteiro nem roda, nenhum widget muda sozinho"
        );
        assert_eq!(zoom.level(), 1);
        assert_eq!(pager.human_page(), 1);
    }

    /// The wheel over a numeric field, driven through a real event queue: the
    /// widget only answers when the pointer is on it, and it steps once per
    /// notch.
    #[test]
    fn the_wheel_over_the_numeric_field_steps_its_value() {
        use crate::widgets::canvas::numeric::NumberField;
        use egui::{CentralPanel, Event, MouseWheelUnit, RawInput};

        let ctx = egui::Context::default();
        let theme = crate::theme::Theme::official();
        theme.install(&ctx);
        let mut field = NumberField::new(10, 0, 100);
        let mut rect = Rect::NOTHING;

        // Frame 1 lays the widget out; egui hit-tests against the previous
        // frame's rects, so the pointer can only land after this pass.
        ctx.begin_pass(RawInput::default());
        CentralPanel::default().show(&ctx, |ui| {
            rect = numeric::number_field(ui, &theme, "n", &mut field, "").rect;
        });
        let _ = ctx.end_pass();

        // Frame 2: pointer on the box, one notch up.
        let pointer = egui::pos2(rect.center().x, rect.center().y);
        let input = RawInput {
            events: vec![
                Event::PointerMoved(pointer),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, 12.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        ctx.begin_pass(input);
        CentralPanel::default().show(&ctx, |ui| {
            numeric::number_field(ui, &theme, "n", &mut field, "");
        });
        let _ = ctx.end_pass();
        assert_eq!(field.value, 11, "uma volta para cima, um passo");

        // Frame 3: the same notch with the pointer far away changes nothing.
        let input = RawInput {
            events: vec![
                Event::PointerMoved(egui::pos2(rect.right() + 400.0, rect.bottom() + 400.0)),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, 12.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        ctx.begin_pass(input);
        CentralPanel::default().show(&ctx, |ui| {
            numeric::number_field(ui, &theme, "n", &mut field, "");
        });
        let _ = ctx.end_pass();
        assert_eq!(field.value, 11, "fora do campo, a roda é do próximo widget");
    }

    // ------------------------------------------------------------------ ink
    #[test]
    fn the_ink_flips_with_the_swatch_luma() {
        assert_eq!(ink_on(Color32::WHITE).r(), 0);
        assert!(ink_on(Color32::BLACK).a() > 200);
    }
}
