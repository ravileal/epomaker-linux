//! The small vocabulary the window is built from: cards, section headers, the
//! navigation rows, the switch, pills and the segmented control.
//!
//! Every widget takes [`Theme`] and reads colours and measurements from it, so
//! a change in `theme.rs` moves the whole window. The widgets avoid emoji and
//! pictograms in favour of stroked shapes drawn with the painter: the embedded
//! Fira Sans has no icon table, and a missing glyph would show as a box.

use eframe::egui;
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme::Theme;

use rust_i18n::t;

/// Which stroked icon a nav row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Keyboard,
    Mouse,
    Macro,
    Fn,
    Settings,
    Screen,
    Backup,
    About,
    Plug,
    Search,
}

/// Strong text at an explicit `size`: the Medium face in the palette's text
/// ink.
///
/// Callers must **not** reach for [`RichText::strong`]: it resolves through
/// `visuals.strong_text_color()` (i.e. `widgets.active.fg_stroke`), so one
/// stylesheet slip turns every such label invisible. Here the family and the
/// colour are carried by the text itself.
pub fn strong(theme: &Theme, text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text)
        .font(FontId::new(
            size,
            FontFamily::Name(theme.fonts.strong.into()),
        ))
        .color(theme.palette.text)
}

/// [`strong`] at the body size — the common case (`strong(theme, text)`).
pub fn strong_body(theme: &Theme, text: impl Into<String>) -> RichText {
    strong(theme, text, theme.type_scale.body)
}

/// The semibold family at the heading size.
pub fn heading(theme: &Theme, text: impl Into<String>) -> RichText {
    strong(theme, text, theme.type_scale.heading)
}

/// Body text in the muted colour (`palette.text_muted`, ≥ 4.5:1 on white).
pub fn muted(theme: &Theme, text: impl Into<String>) -> RichText {
    RichText::new(text)
        .size(theme.type_scale.small)
        .color(theme.palette.text_muted)
}

/// Accent ink for a link-ish label: `palette.accent_text`, the darkened mint
/// that still clears 4.5:1 on white.
pub fn accent_label(theme: &Theme, text: impl Into<String>) -> RichText {
    RichText::new(text)
        .size(theme.type_scale.small)
        .color(theme.palette.accent_text)
}

/// Page header: section path, title, one-line description.
pub fn section_header(ui: &mut Ui, theme: &Theme, eyebrow: &str, title: &str, subtitle: &str) {
    if !eyebrow.is_empty() {
        ui.label(
            RichText::new(eyebrow)
                .size(theme.type_scale.small)
                .color(theme.palette.text_muted)
                .font(FontId::new(
                    theme.type_scale.small,
                    FontFamily::Name(theme.fonts.strong.into()),
                )),
        );
    }
    ui.add_space(2.0);
    ui.label(strong(theme, title, theme.type_scale.display));
    if !subtitle.is_empty() {
        ui.add_space(2.0);
        ui.label(
            RichText::new(subtitle)
                .size(theme.type_scale.body)
                .color(theme.palette.text_muted),
        );
    }
}

/// The card shell: surface fill, hairline, rounding and the card shadow.
///
/// Split from [`card_header`] because a card whose body needs `&mut self`
/// cannot hand two closures to one call; the caller opens the frame, writes
/// the header (with its actions) and then the body, all inside one closure.
pub fn card_frame(theme: &Theme) -> egui::Frame {
    egui::Frame::new()
        .fill(theme.palette.surface)
        .stroke(Stroke::new(1.0_f32, theme.palette.border))
        .corner_radius(theme.radius.lg())
        .shadow(theme.shadows.card.to_egui())
        .inner_margin(theme.spacing.md)
}

/// Title, optional subtitle, right-aligned actions, then a hairline.
pub fn card_header(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    subtitle: Option<&str>,
    actions: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(heading(theme, title).color(theme.palette.text));
            if let Some(subtitle) = subtitle {
                if !subtitle.is_empty() {
                    ui.label(
                        RichText::new(subtitle)
                            .size(theme.type_scale.small)
                            .color(theme.palette.text_muted),
                    );
                }
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            actions(ui);
        });
    });
    ui.add_space(theme.spacing.md);
    ui.separator();
    ui.add_space(theme.spacing.sm);
}

/// A card with no header actions: shell, header and body in one call.
pub fn card<R>(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    subtitle: Option<&str>,
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    card_frame(theme)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            card_header(ui, theme, title, subtitle, |_| {});
            body(ui)
        })
        .inner
}

/// Height of one rail row. 15 rows at this height fit the list strip at
/// 960 px; below that the rail scrolls rather than run under the card.
pub const NAV_ITEM_HEIGHT: f32 = 44.0;

/// A navigation row: icon and label, a full-width mint band when active.
pub fn nav_item(
    ui: &mut Ui,
    theme: &Theme,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
) -> Response {
    let height = NAV_ITEM_HEIGHT;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    // §7: the vendor rail has no rounded pill at rest — the active row is a
    // mint band that spans the whole sidebar, edge to edge.
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.palette.accent);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.palette.info);
    }

    let fg = if !enabled {
        Color32::from_white_alpha(90)
    } else if selected {
        theme.palette.text
    } else {
        Color32::WHITE
    };
    let icon_color = fg;
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 26.0, rect.center().y),
        Vec2::splat(18.0),
    );
    draw_icon(ui.painter(), icon, icon_rect, icon_color);

    let text_left = rect.left() + 46.0;
    ui.painter().text(
        egui::pos2(text_left, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(
            theme.type_scale.button,
            FontFamily::Name(theme.fonts.strong.into()),
        ),
        fg,
    );
    response
}

fn badge_width(theme: &Theme, text: &str) -> f32 {
    (text.chars().count() as f32 * theme.type_scale.micro * 0.56 + 12.0).max(24.0)
}

/// A switch: a label, then a pill track with a knob. Clicking either toggles.
///
/// The whole control (label plus track) is allocated up front, because a
/// zero-width allocation followed by painter calls is what made two switches
/// in a row overlap their labels.
pub fn switch(ui: &mut Ui, theme: &Theme, value: &mut bool, label: &str) -> Response {
    let id = ui.id().with(("switch", label));
    let text_width = estimate_width(label, theme.type_scale.small) + 4.0;
    let track = Vec2::new(34.0, 18.0);
    let gap = theme.spacing.sm;
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(text_width + gap + track.x, 22.0), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    let text_color = if *value {
        theme.palette.text
    } else {
        theme.palette.text_muted
    };
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(
            theme.type_scale.small,
            FontFamily::Name(theme.fonts.strong.into()),
        ),
        text_color,
    );
    let track_rect = Rect::from_min_size(
        egui::pos2(rect.right() - track.x, rect.center().y - track.y * 0.5),
        track,
    );
    let t = ui.ctx().animate_bool(id, *value);
    let fill = if *value {
        theme.palette.accent
    } else {
        theme.palette.surface_sunken
    };
    ui.painter()
        .rect_filled(track_rect, CornerRadius::same(9), fill);
    ui.painter().rect_stroke(
        track_rect,
        CornerRadius::same(9),
        Stroke::new(
            1.0_f32,
            if *value {
                theme.palette.accent
            } else {
                theme.palette.border
            },
        ),
        StrokeKind::Inside,
    );
    let knob_x = egui::lerp((track_rect.left() + 9.0)..=(track_rect.right() - 9.0), t);
    ui.painter().circle_filled(
        egui::pos2(knob_x, track_rect.center().y),
        6.5,
        if *value {
            Color32::WHITE
        } else {
            theme.palette.text_muted
        },
    );
    if response.clicked() {
        *value = !*value;
    }
    response
}

/// Rough advance width of `text` at `size`, used to size a painters-only
/// widget before it is drawn. Slightly generous, which only adds padding.
pub fn estimate_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.58
}

/// The one filled, accent button of a card. Everything else stays quiet.
pub fn primary_button(ui: &mut Ui, theme: &Theme, text: &str) -> Response {
    let button = egui::Button::new(
        RichText::new(text)
            .size(theme.type_scale.button)
            .color(Color32::BLACK)
            .font(FontId::new(
                theme.type_scale.button,
                FontFamily::Name(theme.fonts.strong.into()),
            )),
    )
    .fill(theme.palette.accent)
    .stroke(Stroke::new(1.0_f32, theme.palette.accent))
    .corner_radius(theme.radius.sm())
    .min_size(Vec2::new(0.0, 28.0));
    ui.add(button)
}

/// A filled accent button that is disabled until `enabled`.
pub fn primary_button_enabled(
    ui: &mut Ui,
    theme: &Theme,
    enabled: bool,
    text: &str,
    disabled_hint: &str,
) -> Response {
    let response = ui.add_enabled_ui(enabled, |ui| primary_button(ui, theme, text));
    if !enabled {
        response.response.on_disabled_hover_text(disabled_hint);
    }
    response.inner
}

/// One chip of the key-state legend: a small cap plus its meaning.
pub fn legend_chip(ui: &mut Ui, theme: &Theme, fill: Color32, stroke: Color32, label: &str) {
    let width = 24.0 + estimate_width(label, theme.type_scale.micro) + 8.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
    let swatch = Rect::from_min_size(rect.min, Vec2::new(18.0, 16.0));
    ui.painter()
        .rect_filled(swatch, CornerRadius::same(4), fill);
    ui.painter().rect_stroke(
        swatch,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, stroke),
        StrokeKind::Inside,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(theme.type_scale.micro),
        theme.palette.text_muted,
    );
}

/// A rounded badge. `tone` picks the colour family.
pub fn pill(ui: &mut Ui, theme: &Theme, text: &str, tone: PillTone) -> Response {
    let (bg, fg) = pill_colors(theme, tone);
    let width = badge_width(theme, text).max(28.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::new(
            theme.type_scale.micro,
            FontFamily::Name(theme.fonts.strong.into()),
        ),
        fg,
    );
    response
}

/// The fill/ink pair of a [`PillTone`], resolved once so tests can measure it.
fn pill_colors(theme: &Theme, tone: PillTone) -> (Color32, Color32) {
    match tone {
        PillTone::Danger => (theme.palette.badge_danger_bg, Color32::WHITE),
        PillTone::Warn => (theme.palette.surface_sunken, theme.palette.warn),
        // White ink on the mint fill measures 2.3:1. The dark body ink on the
        // same fill measures 4.6:1, and it is resolved here — the widget owns
        // the fill, so the widget owns the ink that sits on it.
        PillTone::Ok => (theme.palette.badge_ok_bg, theme.palette.text),
        // The info token was darkened to #3F6FB5 for the 5.06:1 of its white
        // ink; the body ink on it measures 2.1:1, so the pill keeps white.
        PillTone::Info => (theme.palette.info, Color32::WHITE),
        PillTone::Muted => (theme.palette.surface_sunken, theme.palette.text_muted),
    }
}

/// Colour families for [`pill`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillTone {
    Danger,
    Warn,
    Ok,
    Info,
    Muted,
}

/// A segmented control: a sunken track with one raised, accent-tinted segment.
/// Returns the index the operator clicked, if any.
pub fn segmented(
    ui: &mut Ui,
    theme: &Theme,
    id: &str,
    labels: &[&str],
    current: usize,
) -> Option<usize> {
    segmented_h(ui, theme, id, labels, current, 30.0)
}

/// [`segmented`] with an explicit height, for the dense control strip.
pub fn segmented_h(
    ui: &mut Ui,
    theme: &Theme,
    id: &str,
    labels: &[&str],
    current: usize,
    height: f32,
) -> Option<usize> {
    let mut clicked = None;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(
            ui.available_width().min(segment_width(theme, labels)),
            height,
        ),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, theme.radius.md(), theme.palette.surface_sunken);
    ui.painter().rect_stroke(
        rect,
        theme.radius.md(),
        Stroke::new(1.0_f32, theme.palette.border),
        StrokeKind::Inside,
    );
    let gap = 2.0;
    let width = (rect.width() - gap * 2.0) / labels.len() as f32;
    for (index, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            egui::pos2(rect.left() + gap + index as f32 * width, rect.top() + gap),
            Vec2::new(width, rect.height() - gap * 2.0),
        );
        let seg_id = ui.id().with((id, index));
        let seg_response = ui.interact(seg, seg_id, Sense::click());
        if index == current {
            // Mint pill with dark ink: the same "active" rule as the rail.
            ui.painter()
                .rect_filled(seg, theme.radius.sm(), theme.palette.accent);
        } else if seg_response.hovered() {
            ui.painter()
                .rect_filled(seg, theme.radius.sm(), theme.palette.accent_soft);
        }
        ui.painter().text(
            seg.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::new(
                theme.type_scale.button,
                FontFamily::Name(theme.fonts.strong.into()),
            ),
            if index == current {
                theme.palette.text
            } else {
                theme.palette.text_muted
            },
        );
        if seg_response.clicked() {
            clicked = Some(index);
        }
    }
    response.on_hover_text(t!("widgets.segmented_hover").into_owned());
    clicked
}

fn segment_width(theme: &Theme, labels: &[&str]) -> f32 {
    labels
        .iter()
        .map(|label| label.chars().count() as f32 * theme.type_scale.small * 0.7 + 28.0)
        .sum::<f32>()
        + 4.0
}

/// The editor tab row: white active tab with its top corners rounded, quiet
/// inactive labels, exactly the shape the vendor app uses over its panel.
pub fn tab_strip(ui: &mut Ui, theme: &Theme, labels: &[&str], current: usize) -> Option<usize> {
    let mut clicked = None;
    let height = 34.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (index, label) in labels.iter().enumerate() {
            let width = estimate_width(label, theme.type_scale.button) + 32.0;
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
            let active = index == current;
            if active {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius {
                        nw: theme.radius.md,
                        ne: theme.radius.md,
                        sw: 0,
                        se: 0,
                    },
                    theme.palette.surface,
                );
                // A 2 px mint rule marks the active tab without shouting.
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        egui::pos2(rect.left() + 12.0, rect.bottom() - 2.0),
                        Vec2::new(rect.width() - 24.0, 2.0),
                    ),
                    CornerRadius::same(1),
                    theme.palette.accent,
                );
            } else if response.hovered() {
                ui.painter().rect_filled(
                    rect.shrink2(Vec2::new(0.0, 6.0)),
                    CornerRadius {
                        nw: theme.radius.sm,
                        ne: theme.radius.sm,
                        sw: 0,
                        se: 0,
                    },
                    theme.palette.surface_sunken,
                );
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::new(
                    theme.type_scale.button,
                    if active {
                        FontFamily::Name(theme.fonts.strong.into())
                    } else {
                        FontFamily::Proportional
                    },
                ),
                if active {
                    theme.palette.text
                } else {
                    theme.palette.text_muted
                },
            );
            if response.clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}

/// One cap of the character grid: a small key the operator can assign.
pub fn keycap(ui: &mut Ui, theme: &Theme, label: &str, selected: bool) -> Response {
    keycap_dual(ui, theme, label, None, selected)
}

/// A character cap with the second legend of the key it stands for: `1` over
/// `!`, `2` over `@`. The shift legend sits in the top-right corner, small and
/// muted, exactly the way the vendor's own "Basic Characters" grid prints it.
pub fn keycap_dual(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    shift: Option<&str>,
    selected: bool,
) -> Response {
    keycap_dual_sized(ui, theme, label, shift, selected, 26.0)
}

/// [`keycap_dual`] at an explicit height: the character grid sizes its cells to
/// the room the editor card has left, so every row stays above the fold.
pub fn keycap_dual_sized(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    shift: Option<&str>,
    selected: bool,
    height: f32,
) -> Response {
    let height = height.max(12.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(44.0, height), Sense::click());
    let (fill, stroke, ink) = if selected {
        (
            theme.palette.accent,
            theme.palette.accent_hover,
            theme.palette.text,
        )
    } else if response.hovered() {
        (
            theme.palette.accent_soft,
            theme.palette.accent_hover,
            theme.palette.text,
        )
    } else {
        (
            theme.palette.surface_sunken,
            theme.palette.border,
            theme.palette.text,
        )
    };
    ui.painter().rect_filled(rect, theme.radius.sm(), fill);
    ui.painter().rect_stroke(
        rect,
        theme.radius.sm(),
        Stroke::new(1.0_f32, stroke),
        StrokeKind::Inside,
    );
    let main = if shift.is_some() {
        egui::pos2(rect.center().x - 3.0, rect.center().y + 2.0)
    } else {
        rect.center()
    };
    ui.painter().text(
        main,
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(theme.type_scale.small),
        ink,
    );
    if let Some(shift) = shift {
        ui.painter().text(
            egui::pos2(rect.right() - 4.0, rect.top() + 3.0),
            Align2::RIGHT_TOP,
            shift,
            FontId::proportional(theme.type_scale.micro),
            if selected {
                theme.palette.text
            } else {
                theme.palette.text_muted
            },
        );
    }
    response
}

/// A drawn icon, 18×18 by default: strokes only, so it scales with `rect`.
pub fn draw_icon(painter: &egui::Painter, icon: Icon, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new(1.4_f32, color);
    let r = rect;
    match icon {
        Icon::Keyboard => {
            painter.rect_stroke(r, CornerRadius::same(3), stroke, StrokeKind::Inside);
            for i in 0..3 {
                let x = r.left() + 3.0 + i as f32 * 4.0;
                painter.rect_filled(
                    Rect::from_min_size(egui::pos2(x, r.top() + 4.0), Vec2::splat(2.0)),
                    CornerRadius::ZERO,
                    color,
                );
            }
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(r.left() + 4.0, r.bottom() - 5.0),
                    Vec2::new(r.width() - 8.0, 2.0),
                ),
                CornerRadius::ZERO,
                color,
            );
        }
        Icon::Mouse => {
            let body = Rect::from_center_size(r.center(), Vec2::new(s * 0.56, s * 0.9));
            painter.rect_stroke(body, CornerRadius::same(5), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(body.center().x, body.top() + 1.0),
                    egui::pos2(body.center().x, body.center().y - 2.0),
                ],
                stroke,
            );
        }
        Icon::Macro => {
            for i in 0..3 {
                let y = r.top() + 3.0 + i as f32 * 6.0;
                painter.circle_filled(egui::pos2(r.left() + 4.0, y), 1.8, color);
                painter.line_segment(
                    [
                        egui::pos2(r.left() + 4.0, y),
                        egui::pos2(r.right() - 2.0, y),
                    ],
                    Stroke::new(1.0_f32, color),
                );
            }
        }
        Icon::Fn => {
            // Two offset sheets: a layer under a layer.
            let back = Rect::from_min_size(
                egui::pos2(r.left() + 4.0, r.top() + 2.0),
                Vec2::new(s * 0.62, s * 0.62),
            );
            let front = Rect::from_min_size(
                egui::pos2(r.left() + 6.5, r.top() + 6.5),
                Vec2::new(s * 0.62, s * 0.62),
            );
            let tint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 40);
            painter.rect_filled(back, CornerRadius::same(2), tint);
            painter.rect_stroke(back, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.rect_filled(front, CornerRadius::same(2), tint);
            painter.rect_stroke(front, CornerRadius::same(2), stroke, StrokeKind::Inside);
        }
        Icon::Settings => {
            let c = r.center();
            let radius = s * 0.32;
            painter.circle_stroke(c, radius, stroke);
            painter.circle_filled(c, 2.2, color);
            for k in 0..6 {
                let angle = std::f32::consts::TAU * k as f32 / 6.0;
                let inner = radius + 1.2;
                let outer = radius + 3.2;
                painter.line_segment(
                    [
                        egui::pos2(c.x + angle.cos() * inner, c.y + angle.sin() * inner),
                        egui::pos2(c.x + angle.cos() * outer, c.y + angle.sin() * outer),
                    ],
                    Stroke::new(1.6_f32, color),
                );
            }
        }
        Icon::Screen => {
            let screen = Rect::from_center_size(r.center(), Vec2::new(s * 0.9, s * 0.66));
            painter.rect_stroke(screen, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(screen.left() + 2.0, screen.bottom() - 4.0),
                    egui::pos2(screen.right() - 2.0, screen.bottom() - 4.0),
                ],
                Stroke::new(1.0_f32, color),
            );
        }
        Icon::Backup => {
            let box_rect = Rect::from_min_size(
                egui::pos2(r.left() + 2.0, r.top() + s * 0.5),
                Vec2::new(s - 4.0, s * 0.42),
            );
            painter.rect_stroke(box_rect, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(r.center().x, r.top() + 1.0),
                    egui::pos2(r.center().x, box_rect.top() - 1.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(r.center().x - 2.5, box_rect.top() - 3.5),
                    egui::pos2(r.center().x, box_rect.top() - 1.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(r.center().x + 2.5, box_rect.top() - 3.5),
                    egui::pos2(r.center().x, box_rect.top() - 1.0),
                ],
                stroke,
            );
        }
        Icon::About => {
            painter.circle_stroke(r.center(), s * 0.42, stroke);
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                "i",
                FontId::proportional(s * 0.62),
                color,
            );
        }
        Icon::Plug => {
            painter.circle_stroke(r.center(), s * 0.34, stroke);
            painter.line_segment(
                [
                    egui::pos2(r.center().x, r.bottom() - 1.0),
                    egui::pos2(r.center().x, r.center().y + s * 0.34),
                ],
                stroke,
            );
        }
        Icon::Search => {
            let c = egui::pos2(r.left() + s * 0.42, r.top() + s * 0.42);
            painter.circle_stroke(c, s * 0.3, stroke);
            painter.line_segment(
                [
                    egui::pos2(c.x + s * 0.22, c.y + s * 0.22),
                    egui::pos2(r.right() - 1.0, r.bottom() - 1.0),
                ],
                stroke,
            );
        }
    }
}

/// A "label ... value" row on a light surface.
pub fn key_value(ui: &mut Ui, theme: &Theme, key: &str, value: &str, tone: Option<Color32>) {
    row(
        ui,
        theme,
        key,
        value,
        tone,
        theme.palette.text_muted,
        theme.palette.text,
    );
}

/// A "label ... value" row on the dark device card.
pub fn key_value_on_dark(
    ui: &mut Ui,
    theme: &Theme,
    key: &str,
    value: &str,
    tone: Option<Color32>,
) {
    row(
        ui,
        theme,
        key,
        value,
        tone,
        theme.palette.key_text_muted,
        theme.palette.key_text,
    );
}

fn row(
    ui: &mut Ui,
    theme: &Theme,
    key: &str,
    value: &str,
    tone: Option<Color32>,
    key_ink: Color32,
    value_ink: Color32,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(key)
                .size(theme.type_scale.small)
                .color(key_ink),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .size(theme.type_scale.small)
                    .color(tone.unwrap_or(value_ink)),
            );
        });
    });
}

/// The status dot used by the top bar: filled when the transport is live.
pub fn dot(ui: &mut Ui, theme: &Theme, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
    ui.painter().circle_stroke(
        rect.center(),
        3.5,
        Stroke::new(1.0_f32, theme.palette.surface),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast_ratio, MIN_TEXT_CONTRAST};

    fn medium(theme: &Theme, text: &str, size: f32) -> RichText {
        RichText::new(text).font(FontId::new(
            size,
            FontFamily::Name(theme.fonts.strong.into()),
        ))
    }

    /// `strong` must hand `label` a colour of its own: with no colour egui
    /// falls back to `Visuals::strong_text_color()`.
    #[test]
    fn strong_carries_the_palette_ink_and_the_medium_face() {
        let theme = Theme::official();
        let size = 12.0_f32;
        assert_eq!(
            strong(&theme, "rótulo", size),
            medium(&theme, "rótulo", size).color(theme.palette.text)
        );
        assert_ne!(
            strong(&theme, "rótulo", size),
            medium(&theme, "rótulo", size),
            "sem a cor explícita o egui volta ao strong_text_color"
        );
        assert_ne!(
            strong(&theme, "rótulo", size),
            RichText::new("rótulo").strong(),
            "o helper não pode seguir o caminho do .strong()"
        );
    }

    #[test]
    fn strong_body_is_the_body_sized_strong() {
        let theme = Theme::official();
        assert_eq!(
            strong_body(&theme, "x"),
            strong(&theme, "x", theme.type_scale.body)
        );
    }

    #[test]
    fn every_pill_tone_keeps_its_ink_above_four_point_five_to_one() {
        let theme = Theme::official();
        let tones = [
            PillTone::Danger,
            PillTone::Warn,
            PillTone::Ok,
            PillTone::Info,
            PillTone::Muted,
        ];
        for tone in tones {
            let (bg, fg) = pill_colors(&theme, tone);
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= MIN_TEXT_CONTRAST,
                "{tone:?}: tinta {fg:?} sobre {bg:?} mede {ratio:.2}:1"
            );
        }
        // The old white-on-#71A4F1 pair measured 2.54:1; the darkened token is
        // the one that now carries the white ink.
        let (info_bg, info_fg) = pill_colors(&theme, PillTone::Info);
        assert_eq!(info_fg, Color32::WHITE);
        assert!(contrast_ratio(info_bg, Color32::WHITE) >= MIN_TEXT_CONTRAST);
    }

    #[test]
    fn muted_and_accent_labels_use_the_measured_tokens() {
        let theme = Theme::official();
        let p = theme.palette;
        assert_eq!(
            muted(&theme, "x"),
            RichText::new("x")
                .size(theme.type_scale.small)
                .color(p.text_muted)
        );
        assert_eq!(
            accent_label(&theme, "x"),
            RichText::new("x")
                .size(theme.type_scale.small)
                .color(p.accent_text)
        );
        for (name, ink) in [("muted", p.text_muted), ("accent_text", p.accent_text)] {
            let ratio = contrast_ratio(ink, p.surface);
            assert!(ratio >= MIN_TEXT_CONTRAST, "{name} mede {ratio:.2}:1");
        }
    }

    /// Every key owned by the modules batch (`locales/modules.*.yml`).
    const MODULES_BATCH_KEYS: [&str; 87] = [
        "widgets.segmented_hover",
        "canvas.command.zoom_in",
        "canvas.command.zoom_out",
        "canvas.command.recenter",
        "canvas.command.pan_left",
        "canvas.command.pan_right",
        "canvas.command.pan_up",
        "canvas.command.pan_down",
        "canvas.dks_strip.value_step",
        "canvas.zoom_bar.zoom_out_hover",
        "canvas.zoom_bar.zoom_in_hover",
        "canvas.zoom_bar.hint",
        "canvas.numeric.hover",
        "canvas.pager.prev_hover",
        "canvas.pager.gap_hover",
        "canvas.pager.next_hover",
        "canvas.pager.page_label",
        "canvas.pager.of_total",
        "canvas.picker.value_hover",
        "canvas.picker.hue_sat",
        "clicksound.player.canberra",
        "clicksound.player.sound_file",
        "clicksound.absent",
        "clicksound.player_hover",
        "clicksound.checkbox",
        "clicksound.save_error",
        "clicksound.absent_line",
        "clicksound.not_connected_note",
        "writeflow.dry_run_no_device",
        "device.no_name",
        "device.family_unknown",
        "device.screen_no_geometry",
        "device.screen_no_capabilities",
        "device.no_source_declared",
        "device.screen_none_reason",
        "device.summary",
        "simulation.description_keyboard",
        "simulation.description_mouse",
        "qualitative.level.low",
        "qualitative.level.medium",
        "qualitative.level.high",
        "qualitative.note",
        "qualitative.knob.profile",
        "qualitative.knob.debounce",
        "qualitative.knob.report_rate",
        "qualitative.knob.rt",
        "qualitative.knob.haptic",
        "qualitative.knob.brightness",
        "qualitative.knob.speed",
        "qualitative.unit.level",
        "qualitative.unit.profile",
        "qualitative.point.profile",
        "qualitative.point.level",
        "qualitative.hover",
        "model_limits.system_switch_hint",
        "model_limits.debounce_ceiling",
        "model_limits.source_oled",
        "keyguard.target.travel",
        "keyguard.message.layer_missing",
        "keyguard.message.advanced_key",
        "keyguard.message.out_of_layer",
        "keyguard.restore_label",
        "switch.kind.magnetic",
        "switch.kind.mechanical",
        "switch.kind.optical",
        "switch.kind.capacitive",
        "switch.kind.unknown",
        "switch.catalog.summary",
        "switch.catalog.summary_unknown_suffix",
        "switch.catalog.summary_neutral_suffix",
        "switch.legend.with_wire",
        "switch.legend.with_name",
        "switch.legend.with_drawn",
        "switch_catalog.no_manufacturer",
        "switch_catalog.declared.unnamed",
        "switch_catalog.declared.no_catalog_name",
        "switch_catalog.declared.catalog_origin",
        "switch_catalog.declared.catalog_no_maker",
        "switch_catalog.declared.outside_catalog",
        "gates.refusal.advanced_off",
        "gates.refusal.job_busy",
        "gates.refusal.no_board",
        "gates.refusal.macro_not_from_device",
        "gates.refusal.layer_missing",
        "gates.refusal.layer_other_profile",
        "gates.refusal.layer_not_from_device",
        "gates.refusal.slot_out_of_layer",
    ];

    fn modules_fragment_keys(text: &str) -> Vec<String> {
        text.lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(key, _)| key.trim().to_string())
            .filter(|key| !key.is_empty() && key != "_version")
            .collect()
    }

    #[test]
    fn every_modules_batch_key_resolves_in_all_three_locales_without_moving_the_global_locale() {
        crate::i18n::prime_backend();
        use rust_i18n::t;

        let pt = modules_fragment_keys(include_str!("../locales/modules.pt-BR.yml"));
        let en = modules_fragment_keys(include_str!("../locales/modules.en.yml"));
        let es = modules_fragment_keys(include_str!("../locales/modules.es-ES.yml"));
        assert_eq!(pt, en, "modules.en.yml diverge de modules.pt-BR.yml");
        assert_eq!(pt, es, "modules.es-ES.yml diverge de modules.pt-BR.yml");
        assert_eq!(
            pt, MODULES_BATCH_KEYS,
            "MODULES_BATCH_KEYS diverge dos fragmentos modules.*.yml"
        );

        let mut missing: Vec<String> = Vec::new();
        for locale in crate::i18n::Locale::ALL {
            for key in MODULES_BATCH_KEYS {
                let value = t!(key.to_string(), locale = locale.as_str());
                let direct = crate::_RUST_I18N_BACKEND.translate(locale.as_str(), key);
                if value.is_empty()
                    || value.as_ref() == key
                    || direct.map_or(true, str::is_empty)
                {
                    missing.push(format!("{}:{}", locale.as_str(), key));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "chaves do lote H sem tradução nos 3 locales: {missing:?}"
        );
    }
}

/// The canvas interactions: zoom, pan, freehand, DKS drag, colour picker,
/// numeric fields, pagination, undo/redo and the in-app macro recorder.
pub mod canvas;
