//! The visual language of the window: palette, spacing scale, radii, shadows,
//! type scale and the widget styles built from them.
//!
//! # Where the values come from
//!
//! Every value below is taken from `re/analysis/ui/DESIGN.md`, the extraction
//! of the official Electron configurator (EPOMAKER Driver v4, 3.2.31). The
//! citations name the section and the token so a reader can check the number
//! against the app's own CSS (`re/vendor/app_v4/resources/app/dist/assets/css/
//! index.55e17ae4.css:1`):
//!
//! * palette — §1.1 (`:root` tokens), §1.2 (structural colours from the
//!   styled-components: `navigationBar1Color = #3E3E34`, device card `#464646`)
//!   and §8.6 (the same values mapped field by field onto this [`Palette`]);
//! * type ramp 12/14/16/18/20 px — §2.2 (`--font-size-small|medium|large|
//!   xlarge|xxlarge`), plus the 8 px sub-legend and 24 px device name the DOM
//!   histogram measured;
//! * sidebar 265 px, menu row 50 px, button 35 px, padding `6px 24px`, content
//!   padding 24 px — §3; base spacing 4 px with the odd steps 2/5/6/14/15/17/23/25
//!   the app actually uses;
//! * radii 12 px cards/tabs, 6 px buttons, 16 px pill — §4 (`--border-radius`,
//!   measured buttons);
//! * the two shadows `0 3px 4px rgba(0,0,0,.10)` and `0 -2px 4px rgba(0,0,0,.10)`
//!   — §4 and §8.5;
//! * `Visuals`, `Style` and the text styles — §8.1 and §8.2.
//!
//! There is **no dark theme** in the official app (§9), so none is offered
//! here: the shell is `#F9F9F9`, panels are white, the rail is `#3E3E34` and
//! the accent is mint `#74EBD5`.
//!
//! Two values are marked as derived in §8.6 and are derived here the same way:
//! `accent_soft` (the mint at ~20 % over white, `#EAFBF7`, the hover of a
//! button, because the app has no mint hover token) and the key hover face
//! (`#4E4E4E`, one step lighter than the `#3E3E3E` key, because the app has no
//! hover rule for a key cap).
//!
//! # Fonts
//!
//! `Source Han Sans SC` is the app's own face (§2.1) and ships inside the
//! vendor bundle. Both files are **subset to Latin + punctuation** with
//! `pyftsubset` (Latin-1, Latin Extended-A, general punctuation, arrows,
//! geometric shapes) and embedded with `include_bytes!`: 79 KB and 80 KB
//! instead of 16 MB each, with the same outlines. `DejaVu Sans Mono` (already
//! installed at `/usr/share/fonts/TTF`) carries the hex frames, where a fixed
//! advance keeps byte columns aligned.

use eframe::egui;
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, Style, TextStyle, Vec2, Visuals,
};

/// One colour of the shell, the cards, the text ramp and the key face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Window background, behind every panel (`--color-background-white`).
    pub app_bg: Color32,
    /// Navigation rail (`navigationBar1Color`).
    pub sidebar_bg: Color32,
    /// Top bar background (measured `#F9F9F9`).
    pub topbar_bg: Color32,
    /// Card / panel surface (white).
    pub surface: Color32,
    /// Raised surface: buttons, inputs.
    pub surface_raised: Color32,
    /// Sunken surface: fields, selects, tracks (`#F5F5F5`).
    pub surface_sunken: Color32,
    /// Hairline between surfaces (`--border-color`).
    pub border: Color32,
    /// Border on hover / cell border (`--color-cell-border-default`).
    pub border_strong: Color32,
    /// Primary text (`--color-text-dark`).
    pub text: Color32,
    /// Secondary text. The vendor token `#989898` measured only 2.9:1 on
    /// white, so the value is darkened to `#6B6B6B` (5.3:1) — still quiet, but
    /// legible at 12 px.
    pub text_muted: Color32,
    /// Tertiary text (`--不重要字`).
    pub text_faint: Color32,
    /// Brand accent (`--color-highlight-2`).
    pub accent: Color32,
    /// Accent on hover / pressed (`--color-highlight-2-hover`).
    pub accent_hover: Color32,
    /// Accent at ~20 % over white — derived, see the module docs.
    pub accent_soft: Color32,
    /// Accent used as *ink* on a light surface (`#2F7F72`, 4.8:1 on white).
    /// [`accent`](Self::accent) and [`accent_hover`](Self::accent_hover) stay
    /// fills: at 2.3:1 the mint cannot carry 12 px text.
    pub accent_text: Color32,
    /// Secondary accent (`--color-highlight-3`).
    pub info: Color32,
    /// Success / key changed (`--color-key-changed`).
    pub ok: Color32,
    /// Inline warning text (`#FF5555`, the app's "please select a key" notice).
    pub warn: Color32,
    /// Error / system key (`--color-key-system`).
    pub danger: Color32,
    /// Key face at rest (the unmodified key in the official remap screen: a
    /// light cap with dark ink, not the dark face the token set suggests).
    pub key_bg: Color32,
    /// Key face under the pointer — derived, the app has no such rule.
    pub key_bg_hover: Color32,
    /// Border of an unmodified key.
    pub key_border_idle: Color32,
    /// Key face of a disabled slot (`--color-key-background-forbidden`).
    pub key_bg_forbidden: Color32,
    /// Border of a disabled slot (`--color-key-forbidden`).
    pub key_border_forbidden: Color32,
    /// Key face when selected (`--color-background-selected`).
    pub key_bg_selected: Color32,
    /// Key face when the slot differs from what was read.
    pub key_bg_dirty: Color32,
    /// Key face when the Fn layer overrides the slot (system red).
    pub key_bg_fn: Color32,
    /// Key border.
    pub key_border: Color32,
    /// Legend on the key.
    pub key_text: Color32,
    /// Secondary legend on the key.
    pub key_text_muted: Color32,
    /// Device card inside the rail (measured `#464646`).
    pub surface_inverse: Color32,
    /// Divider inside the device card (`rgba(255,255,255,.5)`).
    pub inverse_border: Color32,
    /// Badge background for the "não verificado" pill.
    pub badge_danger_bg: Color32,
    /// Badge background for the "medido" pill.
    pub badge_ok_bg: Color32,
}

/// The 4-pt spacing scale (the app's base, §3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    /// 4 px — inside a pill, between a legend and its value.
    pub xs: f32,
    /// 8 px — between related controls.
    pub sm: f32,
    /// 12 px — card padding on the short side, window margin.
    pub md: f32,
    /// 16 px — card padding (measured 12–15).
    pub lg: f32,
    /// 24 px — between cards, content gutter (`padding: 24px`).
    pub xl: f32,
}

/// Corner radii (§4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius {
    /// 6 px — buttons, key caps.
    pub sm: u8,
    /// 12 px — cards, panels, tabs, selects.
    pub md: u8,
    /// 12 px — the `--border-radius` token.
    pub lg: u8,
    /// 16 px — the login pill; also used for status pills.
    pub pill: u8,
}

impl Radius {
    pub fn sm(self) -> CornerRadius {
        CornerRadius::same(self.sm)
    }
    pub fn md(self) -> CornerRadius {
        CornerRadius::same(self.md)
    }
    pub fn lg(self) -> CornerRadius {
        CornerRadius::same(self.lg)
    }
    pub fn pill(self) -> CornerRadius {
        CornerRadius::same(self.pill)
    }
}

/// A drop shadow, kept as plain numbers so it can be snapshotted in tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoftShadow {
    pub offset: [i8; 2],
    pub blur: u8,
    pub spread: u8,
    pub color: Color32,
}

impl SoftShadow {
    pub fn to_egui(self) -> Shadow {
        Shadow {
            offset: self.offset,
            blur: self.blur,
            spread: self.spread,
            color: self.color,
        }
    }
}

/// The two shadows the chrome uses (§4: the app has exactly two).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shadows {
    /// `0 3px 4px rgba(0,0,0,.10)` — cards and floating panels.
    pub card: SoftShadow,
    /// `0 -2px 4px rgba(0,0,0,.10)` — the bottom bar.
    pub bottom: SoftShadow,
}

/// The type ramp, in points (§2.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeScale {
    /// Page title (20, `--font-size-xxlarge`).
    pub display: f32,
    /// Device name in the rail card (24, measured outside the ramp).
    pub device: f32,
    /// Panel title (18, `--font-size-xlarge`).
    pub title: f32,
    /// Card title (16, `--font-size-large`).
    pub heading: f32,
    /// Body (12: `--font-size-small` is the app's body size).
    pub body: f32,
    /// Buttons and menu (14, `--font-size-medium`).
    pub button: f32,
    /// Small print (12).
    pub small: f32,
    /// Badges, slot ids and key sub-legends (8 measured; 11 keeps it legible).
    pub micro: f32,
    /// Hex frames (12).
    pub mono: f32,
}

impl TypeScale {
    pub fn display_id(self) -> FontId {
        FontId::proportional(self.display)
    }
    pub fn title_id(self) -> FontId {
        FontId::proportional(self.title)
    }
    pub fn heading_id(self) -> FontId {
        FontId::proportional(self.heading)
    }
    pub fn body_id(self) -> FontId {
        FontId::proportional(self.body)
    }
    pub fn small_id(self) -> FontId {
        FontId::proportional(self.small)
    }
    pub fn micro_id(self) -> FontId {
        FontId::proportional(self.micro)
    }
    pub fn mono_id(self) -> FontId {
        FontId::monospace(self.mono)
    }
}

/// Names registered in [`FontDefinitions`], so widgets can ask for the wordmark
/// face without knowing the file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontNames {
    /// Proportional family name shown in the About card.
    pub ui: &'static str,
    /// Monospace family name.
    pub mono: &'static str,
    /// Medium family, for titles.
    pub strong: &'static str,
}

const FONT_UI: &str = "Source Han Sans SC";
const FONT_STRONG: &str = "Source Han Sans SC Medium";
const FONT_MONO: &str = "DejaVu Sans Mono";

const FONT_UI_BYTES: &[u8] = include_bytes!("../assets/SourceHanSansSC-Regular.otf");
const FONT_STRONG_BYTES: &[u8] = include_bytes!("../assets/SourceHanSansSC-Medium.otf");
const FONT_MONO_BYTES: &[u8] = include_bytes!("../assets/DejaVuSansMono.ttf");

/// Everything the window's look is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub palette: Palette,
    pub spacing: Spacing,
    pub radius: Radius,
    pub shadows: Shadows,
    pub type_scale: TypeScale,
    pub fonts: FontNames,
}

impl Default for Theme {
    fn default() -> Self {
        Self::official()
    }
}

impl Theme {
    /// The official light theme, field by field from `DESIGN.md` §8.6.
    pub fn official() -> Theme {
        Theme {
            palette: Palette {
                app_bg: Color32::from_rgb(0xF9, 0xF9, 0xF9),
                sidebar_bg: Color32::from_rgb(0x3E, 0x3E, 0x34),
                topbar_bg: Color32::from_rgb(0xF9, 0xF9, 0xF9),
                surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface_raised: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface_sunken: Color32::from_rgb(0xF5, 0xF5, 0xF5),
                border: Color32::from_rgb(0xE5, 0xE5, 0xE5),
                border_strong: Color32::from_rgb(0x98, 0x98, 0x98),
                text: Color32::from_rgb(0x3E, 0x3E, 0x3E),
                text_muted: Color32::from_rgb(0x6B, 0x6B, 0x6B),
                text_faint: Color32::from_rgb(0x72, 0x72, 0x72),
                accent: Color32::from_rgb(0x74, 0xEB, 0xD5),
                accent_hover: Color32::from_rgb(0x58, 0xBA, 0xA8),
                accent_soft: Color32::from_rgb(0xEA, 0xFB, 0xF7),
                accent_text: Color32::from_rgb(0x2F, 0x7F, 0x72),
                info: Color32::from_rgb(0x3F, 0x6F, 0xB5),
                ok: Color32::from_rgb(0x58, 0xBA, 0xA8),
                warn: Color32::from_rgb(0xC6, 0x28, 0x28),
                danger: Color32::from_rgb(0xB3, 0x26, 0x1E),
                key_bg: Color32::from_rgb(0xDE, 0xDE, 0xDE),
                key_bg_hover: Color32::from_rgb(0xEA, 0xEA, 0xEA),
                key_border_idle: Color32::from_rgb(0xBD, 0xBD, 0xBD),
                key_bg_forbidden: Color32::from_rgb(0xE8, 0xE3, 0x4A),
                key_border_forbidden: Color32::from_rgb(0xB5, 0xB0, 0x20),
                key_bg_selected: Color32::from_rgb(0x74, 0xEB, 0xD5),
                key_bg_dirty: Color32::from_rgb(0x58, 0xBA, 0xA8),
                key_bg_fn: Color32::from_rgb(0xB3, 0x26, 0x1E),
                key_border: Color32::from_rgb(0x98, 0x98, 0x98),
                key_text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                key_text_muted: Color32::from_rgb(0xD5, 0xD5, 0xD5),
                surface_inverse: Color32::from_rgb(0x46, 0x46, 0x46),
                inverse_border: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 128),
                badge_danger_bg: Color32::from_rgb(0xB3, 0x26, 0x1E),
                badge_ok_bg: Color32::from_rgb(0x58, 0xBA, 0xA8),
            },
            spacing: Spacing {
                xs: 4.0,
                sm: 8.0,
                md: 12.0,
                lg: 16.0,
                xl: 24.0,
            },
            radius: Radius {
                sm: 6,
                md: 12,
                lg: 12,
                pill: 16,
            },
            shadows: Shadows {
                card: SoftShadow {
                    offset: [0, 3],
                    blur: 4,
                    spread: 0,
                    color: Color32::from_black_alpha(25),
                },
                bottom: SoftShadow {
                    offset: [0, -2],
                    blur: 4,
                    spread: 0,
                    color: Color32::from_black_alpha(25),
                },
            },
            type_scale: TypeScale {
                display: 20.0,
                device: 24.0,
                title: 18.0,
                heading: 16.0,
                body: 12.0,
                button: 14.0,
                small: 12.0,
                micro: 11.0,
                mono: 12.0,
            },
            fonts: FontNames {
                ui: "Source Han Sans SC",
                mono: "DejaVu Sans Mono",
                strong: "Source Han Sans SC Medium",
            },
        }
    }

    /// Install the fonts, [`Visuals`], [`Style`], [`Spacing`], [`TextStyle`]s
    /// and [`CornerRadius`]s this theme declares.
    pub fn install(&self, ctx: &Context) {
        ctx.set_fonts(self.font_definitions());
        ctx.set_style(self.style());
    }

    /// The font families, with the embedded files registered under stable names.
    pub fn font_definitions(&self) -> FontDefinitions {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert(
            FONT_UI.to_owned(),
            FontData::from_static(FONT_UI_BYTES).into(),
        );
        fonts.font_data.insert(
            FONT_STRONG.to_owned(),
            FontData::from_static(FONT_STRONG_BYTES).into(),
        );
        fonts.font_data.insert(
            FONT_MONO.to_owned(),
            FontData::from_static(FONT_MONO_BYTES).into(),
        );

        // The app's face leads; egui's own fonts stay behind it so a glyph the
        // subset dropped (box drawing, symbols) still renders instead of tofu.
        let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
        proportional.insert(0, FONT_UI.to_owned());

        let monospace = fonts.families.entry(FontFamily::Monospace).or_default();
        monospace.insert(0, FONT_MONO.to_owned());
        monospace.push(FONT_UI.to_owned());

        fonts.families.insert(
            FontFamily::Name(FONT_STRONG.into()),
            vec![FONT_STRONG.to_owned(), FONT_UI.to_owned()],
        );

        // The embedded face is a Latin subset: without a CJK face behind it the
        // vendor's Chinese (switch names, presets) draws as boxes. A face read
        // from the machine goes last in every family — Latin stays ours, Han
        // comes from the fallback — and when the machine has none the drawing
        // code falls back to the PT/EN name through `cjk::text`.
        crate::cjk::install_fallback(&mut fonts);
        fonts
    }

    /// The full [`Style`]: visuals, spacing, type scale and widget geometry.
    pub fn style(&self) -> Style {
        let mut style = Style::default();
        style.visuals = self.visuals();
        style.spacing = self.egui_spacing();
        style.text_styles = self.text_styles();
        style.animation_time = 0.10;
        style.interaction.selectable_labels = true;
        style.interaction.show_tooltips_only_when_still = false;
        style
    }

    fn text_styles(&self) -> std::collections::BTreeMap<TextStyle, FontId> {
        let mut map = std::collections::BTreeMap::new();
        let t = self.type_scale;
        map.insert(TextStyle::Heading, t.display_id());
        map.insert(TextStyle::Body, t.body_id());
        map.insert(TextStyle::Monospace, t.mono_id());
        map.insert(TextStyle::Button, FontId::proportional(t.button));
        map.insert(TextStyle::Small, t.small_id());
        map
    }

    /// §8.2: item spacing 8, button padding `6px 24px`, margin 12,
    /// interact size 40×24, combo 130, scrollbar 8.
    fn egui_spacing(&self) -> egui::Spacing {
        let mut spacing = egui::Spacing::default();
        spacing.item_spacing = Vec2::new(self.spacing.sm, self.spacing.sm);
        spacing.button_padding = Vec2::new(self.spacing.xl, 6.0);
        spacing.window_margin = Margin::same(self.spacing.md as i8);
        spacing.menu_margin = Margin::same(self.spacing.md as i8);
        spacing.indent = self.spacing.lg;
        spacing.interact_size = Vec2::new(40.0, 24.0);
        spacing.slider_width = 100.0;
        spacing.combo_width = 130.0;
        spacing.icon_width = 16.0;
        spacing.icon_spacing = self.spacing.xs;
        spacing.menu_width = 220.0;
        spacing.scroll.floating = false;
        spacing.scroll.foreground_color = true;
        spacing.scroll.bar_width = 8.0;
        spacing.scroll.handle_min_length = 24.0;
        spacing.scroll.bar_inner_margin = 2.0;
        spacing.scroll.bar_outer_margin = 2.0;
        spacing
    }

    /// §8.1: the light `Visuals` with the measured token values.
    fn visuals(&self) -> Visuals {
        let p = self.palette;
        let mut visuals = Visuals::light();
        visuals.dark_mode = false;
        visuals.override_text_color = Some(p.text);
        visuals.panel_fill = p.app_bg;
        visuals.window_fill = p.surface;
        visuals.window_stroke = Stroke::new(1.0_f32, p.border);
        visuals.window_corner_radius = self.radius.lg();
        visuals.window_shadow = self.shadows.card.to_egui();
        visuals.popup_shadow = self.shadows.card.to_egui();
        visuals.menu_corner_radius = self.radius.lg();
        // Scrollbar track. egui paints the solid track from `extreme_bg_color`,
        // so the three surfaces that used to share this token get the measured
        // `#F1F1F1` rail instead of the field grey.
        visuals.extreme_bg_color = Color32::from_rgb(0xF1, 0xF1, 0xF1);
        visuals.faint_bg_color = p.surface_sunken;
        visuals.code_bg_color = p.surface_sunken;
        visuals.hyperlink_color = p.info;
        visuals.warn_fg_color = p.warn;
        visuals.error_fg_color = p.danger;
        visuals.selection.bg_fill = p.accent;
        // Selected text: the body ink on the mint band (7.4:1). The mint stroke
        // it used to carry measured 1.6:1 against its own fill.
        visuals.selection.stroke = Stroke::new(1.0_f32, p.text);
        visuals.indent_has_left_vline = false;
        visuals.striped = false;
        visuals.button_frame = true;

        let rest = egui::style::WidgetVisuals {
            bg_fill: p.surface_sunken,
            weak_bg_fill: p.surface_sunken,
            bg_stroke: Stroke::new(1.0_f32, p.border),
            corner_radius: self.radius.sm(),
            fg_stroke: Stroke::new(1.0_f32, p.text),
            expansion: 0.0,
        };
        let mut hovered = rest;
        hovered.bg_fill = p.accent_soft;
        hovered.weak_bg_fill = p.accent_soft;
        hovered.bg_stroke = Stroke::new(1.0_f32, p.accent_hover);
        let mut active = rest;
        active.bg_fill = p.accent_hover;
        active.weak_bg_fill = p.accent_hover;
        active.bg_stroke = Stroke::new(0.0_f32, p.accent_hover);
        // The pressed ink is the body text, not white: `.strong()` resolves to
        // `visuals.strong_text_color()` = this colour, and white on a mint or
        // white card erases the label. White ink belongs to the widget that
        // paints its own mint fill (see `widgets::pill`), never to the style.
        active.fg_stroke = Stroke::new(1.0_f32, p.text);
        // Scrollbar handle. egui's solid bar paints the track from
        // `extreme_bg_color` and, with `foreground_color`, the handle from the
        // widget's `fg_stroke`; buttons read their label from
        // `override_text_color`, so only the bar picks up this grey. Without it
        // the resting handle was the mint hover tint (invisible) and the
        // hovered one white.
        let mut inactive = rest;
        inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x98, 0x98, 0x98));
        hovered.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x80, 0x80, 0x80));
        let mut open = rest;
        open.bg_fill = p.surface;
        open.weak_bg_fill = p.surface;
        open.bg_stroke = Stroke::new(1.0_f32, p.border);
        open.corner_radius = self.radius.lg();

        visuals.widgets.noninteractive = egui::style::WidgetVisuals {
            bg_fill: p.app_bg,
            weak_bg_fill: p.app_bg,
            bg_stroke: Stroke::new(1.0_f32, p.border),
            corner_radius: self.radius.lg(),
            fg_stroke: Stroke::new(1.0_f32, p.text),
            expansion: 0.0,
        };
        visuals.widgets.inactive = inactive;
        visuals.widgets.hovered = hovered;
        visuals.widgets.active = active;
        visuals.widgets.open = open;
        visuals
    }

    pub fn accent(&self) -> Color32 {
        self.palette.accent
    }

    /// The face used for titles (Source Han Sans SC Medium).
    pub fn strong_font(&self) -> FontId {
        FontId::new(
            self.type_scale.heading,
            FontFamily::Name(FONT_STRONG.into()),
        )
    }
}

/// Install the official theme into a context.
pub fn apply(ctx: &Context) {
    Theme::official().install(ctx);
}

/// WCAG 2.2 AA for body text (12 px): 4.5:1.
pub const MIN_TEXT_CONTRAST: f32 = 4.5;

/// WCAG 2.x relative luminance of an opaque sRGB colour, 0.0 (black) to 1.0.
pub fn relative_luminance(color: Color32) -> f32 {
    fn channel(value: u8) -> f32 {
        let c = value as f32 / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

/// WCAG 2.x contrast ratio between two colours: 1.0 (identical) to 21.0
/// (black on white). The order of the arguments does not matter.
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    (lighter + 0.05) / (darker + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The palette is the contract with the screenshots: if a colour moves,
    /// the reviewer needs to see it in a diff, not in a pixel.
    #[test]
    fn the_palette_snapshot_is_stable() {
        let theme = Theme::official();
        let p = theme.palette;
        assert_eq!(p.app_bg, Color32::from_rgb(0xF9, 0xF9, 0xF9));
        assert_eq!(p.surface, Color32::from_rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(p.sidebar_bg, Color32::from_rgb(0x3E, 0x3E, 0x34));
        assert_eq!(p.surface_inverse, Color32::from_rgb(0x46, 0x46, 0x46));
        assert_eq!(p.text, Color32::from_rgb(0x3E, 0x3E, 0x3E));
        assert_eq!(p.text_muted, Color32::from_rgb(0x6B, 0x6B, 0x6B));
        assert_eq!(p.text_faint, Color32::from_rgb(0x72, 0x72, 0x72));
        assert_eq!(p.accent, Color32::from_rgb(0x74, 0xEB, 0xD5));
        assert_eq!(p.accent_hover, Color32::from_rgb(0x58, 0xBA, 0xA8));
        assert_eq!(p.accent_text, Color32::from_rgb(0x2F, 0x7F, 0x72));
        assert_eq!(p.info, Color32::from_rgb(0x3F, 0x6F, 0xB5));
        assert_eq!(p.ok, Color32::from_rgb(0x58, 0xBA, 0xA8));
        assert_eq!(p.warn, Color32::from_rgb(0xC6, 0x28, 0x28));
        assert_eq!(p.danger, Color32::from_rgb(0xB3, 0x26, 0x1E));
        assert_eq!(p.badge_danger_bg, Color32::from_rgb(0xB3, 0x26, 0x1E));
        assert_eq!(p.key_bg, Color32::from_rgb(0xDE, 0xDE, 0xDE));
        assert_eq!(p.key_bg_forbidden, Color32::from_rgb(0xE8, 0xE3, 0x4A));
        assert_eq!(p.key_bg_selected, p.accent);
        assert_eq!(p.key_bg_dirty, Color32::from_rgb(0x58, 0xBA, 0xA8));
        assert_eq!(p.key_bg_fn, Color32::from_rgb(0xB3, 0x26, 0x1E));
        assert_eq!(theme.type_scale.device, 24.0);
        assert_eq!(theme, Theme::default(), "default is the official theme");
    }

    #[test]
    fn the_spacing_scale_is_the_four_point_grid() {
        let s = Theme::official().spacing;
        assert_eq!([s.xs, s.sm, s.md, s.lg, s.xl], [4.0, 8.0, 12.0, 16.0, 24.0]);
    }

    #[test]
    fn the_radii_and_shadows_are_the_declared_ones() {
        let theme = Theme::official();
        assert_eq!(
            [
                theme.radius.sm,
                theme.radius.md,
                theme.radius.lg,
                theme.radius.pill
            ],
            [6, 12, 12, 16]
        );
        assert_eq!(theme.shadows.card.offset, [0, 3]);
        assert_eq!(theme.shadows.card.blur, 4);
        assert_eq!(theme.shadows.bottom.offset, [0, -2]);
    }

    #[test]
    fn the_type_scale_is_the_measured_ramp() {
        let t = Theme::official().type_scale;
        assert_eq!(
            [t.body, t.button, t.heading, t.title, t.display],
            [12.0, 14.0, 16.0, 18.0, 20.0]
        );
        assert!(t.micro <= t.body);
    }

    #[test]
    fn the_scrollbar_uses_one_grey_handle_and_one_track_on_every_screen() {
        let theme = Theme::official();
        let style = theme.style();
        let inactive = style.visuals.widgets.inactive;
        assert_eq!(style.spacing.scroll.bar_width, 8.0);
        assert_eq!(style.spacing.scroll.bar_outer_margin, 2.0);
        assert_eq!(style.spacing.scroll.bar_inner_margin, 2.0);
        assert!(!style.spacing.scroll.floating, "a barra sólida não flutua");
        assert!(style.spacing.scroll.foreground_color, "a alça lê o fg_stroke");
        assert_eq!(inactive.fg_stroke.color, Color32::from_rgb(0x98, 0x98, 0x98));
        assert_eq!(style.visuals.extreme_bg_color, Color32::from_rgb(0xF1, 0xF1, 0xF1));
        // The old handle was the near-black text ink and the old track the field
        // grey: the pair this fix replaces.
        assert_ne!(inactive.fg_stroke.color, Color32::from_rgb(0x3E, 0x3E, 0x3E));
        assert_ne!(inactive.fg_stroke.color, Color32::from_rgb(0x2E, 0x2E, 0x2E));
        assert!(
            contrast_ratio(inactive.fg_stroke.color, style.visuals.extreme_bg_color) >= 2.0,
            "alça e trilho se confundem"
        );
    }

    #[test]
    fn the_installed_style_carries_the_theme_not_eguis_defaults() {
        let theme = Theme::official();
        let style = theme.style();
        assert!(!style.visuals.dark_mode, "o app oficial é claro");
        assert_eq!(style.visuals.panel_fill, theme.palette.app_bg);
        assert_eq!(style.visuals.window_fill, theme.palette.surface);
        assert_eq!(style.visuals.widgets.inactive.corner_radius.nw, 6);
        assert_eq!(style.spacing.item_spacing, Vec2::new(8.0, 8.0));
        assert_eq!(style.spacing.button_padding, Vec2::new(24.0, 6.0));
        assert_eq!(style.text_styles[&TextStyle::Body], FontId::proportional(12.0));
        assert_eq!(style.text_styles[&TextStyle::Button], FontId::proportional(14.0));
        assert_eq!(
            style.text_styles[&TextStyle::Monospace],
            FontId::monospace(12.0)
        );
    }

    #[test]
    fn the_contrast_helper_matches_the_wcag_reference() {
        let ratio = contrast_ratio(Color32::BLACK, Color32::WHITE);
        assert!((ratio - 21.0).abs() < 0.05, "preto/branco: {ratio}");
        assert!((contrast_ratio(Color32::WHITE, Color32::WHITE) - 1.0).abs() < 0.001);
        // The order of the arguments cannot change the result.
        assert!((ratio - contrast_ratio(Color32::WHITE, Color32::BLACK)).abs() < 0.001);
        // The vendor's muted grey, the value this fix replaces: 2.9:1.
        let old = contrast_ratio(Color32::from_rgb(0x98, 0x98, 0x98), Color32::WHITE);
        assert!((old - 2.885).abs() < 0.01, "o token antigo media {old}");
    }

    /// Every ink the window paints must clear 4.5:1 on the surface it lands on.
    #[test]
    fn every_text_token_clears_four_point_five_to_one() {
        let p = Theme::official().palette;
        let pairs = [
            ("texto principal / cartão", p.text, p.surface),
            ("texto principal / fundo", p.text, p.app_bg),
            ("texto muted / cartão", p.text_muted, p.surface),
            ("texto muted / fundo", p.text_muted, p.app_bg),
            ("texto muted / campo", p.text_muted, p.surface_sunken),
            ("texto faint / cartão", p.text_faint, p.surface),
            ("texto faint / fundo", p.text_faint, p.app_bg),
            ("warn / cartão", p.warn, p.surface),
            ("danger / cartão", p.danger, p.surface),
            ("info / cartão", p.info, p.surface),
            ("branco / info (pill)", Color32::WHITE, p.info),
            ("branco / badge de perigo", Color32::WHITE, p.badge_danger_bg),
            ("accent_text / cartão", p.accent_text, p.surface),
            ("accent_text / fundo", p.accent_text, p.app_bg),
            ("tinta do botão pressionado / preenchimento", p.text, p.accent_hover),
            ("texto selecionado / faixa de seleção", p.text, p.accent),
        ];
        for (pair, ink, bg) in pairs {
            let ratio = contrast_ratio(ink, bg);
            assert!(
                ratio >= MIN_TEXT_CONTRAST,
                "{pair} mede {ratio:.2}:1, abaixo de {MIN_TEXT_CONTRAST}"
            );
        }
    }

    /// The mint is a fill. If it ever becomes an ink again, this still holds
    /// the bar and the test fails instead of shipping 2.3:1 body text.
    #[test]
    fn the_mint_stays_a_fill_and_the_dark_accent_carries_the_ink() {
        let p = Theme::official().palette;
        assert_eq!(p.accent, Color32::from_rgb(0x74, 0xEB, 0xD5));
        assert_eq!(p.accent_hover, Color32::from_rgb(0x58, 0xBA, 0xA8));
        assert_eq!(p.ok, Color32::from_rgb(0x58, 0xBA, 0xA8));
        assert!(
            contrast_ratio(p.accent, p.surface) < MIN_TEXT_CONTRAST,
            "se o mint voltar a passar em 4,5:1 ele não é mais o mint da marca"
        );
        assert!(contrast_ratio(p.accent_text, p.surface) >= MIN_TEXT_CONTRAST);
    }

    /// The defect: `.strong()` resolves to `visuals.strong_text_color()`, which
    /// is `widgets.active.fg_stroke`. White there erased every uncoloured
    /// strong label on the white cards.
    #[test]
    fn the_applied_stylesheet_paints_strong_text_in_the_palette_ink() {
        let theme = Theme::official();
        let visuals = theme.style().visuals;
        assert_ne!(
            visuals.widgets.active.fg_stroke.color,
            Color32::WHITE,
            "active.fg_stroke não pode voltar a ser branco"
        );
        assert_eq!(visuals.widgets.active.fg_stroke.color, theme.palette.text);
        assert_eq!(visuals.strong_text_color(), theme.palette.text);
        let ratio = contrast_ratio(visuals.strong_text_color(), visuals.window_fill);
        assert!(ratio >= MIN_TEXT_CONTRAST, "rótulo forte a {ratio:.2}:1");
    }

    #[test]
    fn the_embedded_fonts_are_registered() {
        let fonts = Theme::official().font_definitions();
        assert!(fonts.font_data.contains_key(FONT_UI));
        assert!(fonts.font_data.contains_key(FONT_STRONG));
        assert!(fonts.font_data.contains_key(FONT_MONO));
        // A CFF-flavoured OpenType file starts with 'OTTO'; a truncated include
        // would still compile, so check the bytes and the size.
        assert_eq!(&FONT_UI_BYTES[..4], b"OTTO");
        assert_eq!(&FONT_STRONG_BYTES[..4], b"OTTO");
        assert!(FONT_UI_BYTES.len() > 50_000);
        assert!(
            FONT_UI_BYTES.len() < 500_000,
            "o subset não pode voltar aos 16 MB"
        );
        let proportional = &fonts.families[&FontFamily::Proportional];
        assert_eq!(proportional.first().map(String::as_str), Some(FONT_UI));
    }
}
