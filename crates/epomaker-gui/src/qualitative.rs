//! A qualitative shortcut — Baixa / Média / Alta — over levels that already
//! exist.
//!
//! The vendor app has no three-step table for profile, debounce, report rate,
//! RT or haptics: each of those is a numeric field with the range the codec and
//! the catalogue publish. So this module does not invent a scale. Each point is
//! a *shortcut* to one real value of the same control, the numeric value is
//! always shown next to the word, and [`NOTE`] is printed beside the buttons so
//! nobody mistakes "Alta" for a new firmware level.
//!
//! Two rules the tests pin:
//!
//! * every point is inside the control's published range;
//! * the report-rate scale is built from the rates the catalogue publishes for
//!   the pair — when the pair publishes fewer than two rates there is no scale
//!   to show, instead of a fabricated one.

use crate::theme::Theme;

use rust_i18n::t;

/// One of the three words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Low,
    Medium,
    High,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Low, Level::Medium, Level::High];

    pub fn label(self) -> &'static str {
        match self {
            Level::Low => "Baixa",
            Level::Medium => "Média",
            Level::High => "Alta",
        }
    }

    /// [`Level::label`] in the current locale.
    pub fn label_localized(self) -> String {
        match self {
            Level::Low => t!("qualitative.level.low").into_owned(),
            Level::Medium => t!("qualitative.level.medium").into_owned(),
            Level::High => t!("qualitative.level.high").into_owned(),
        }
    }
}

/// The line that always accompanies the buttons. It says what the words are
/// (and are not), so the shortcut never reads as a vendor table.
pub const NOTE: &str =
    "atalho para os mesmos níveis numéricos do controle ao lado; não é uma tabela do fornecedor \
     nem cria valor novo";

/// [`NOTE`] in the current locale; the constant stays canonical for the tests.
pub fn note_localized() -> String {
    t!("qualitative.note").into_owned()
}

/// The control name in the current locale, for the shortcut hover. The
/// canonical [`Scale::knob`] text stays in the scale; units that are symbols
/// (`ms`, `Hz`) pass through untouched.
fn knob_localized(knob: &str) -> String {
    match knob {
        "perfil" => t!("qualitative.knob.profile").into_owned(),
        "debounce" => t!("qualitative.knob.debounce").into_owned(),
        "report rate" => t!("qualitative.knob.report_rate").into_owned(),
        "RT" => t!("qualitative.knob.rt").into_owned(),
        "háptico" => t!("qualitative.knob.haptic").into_owned(),
        "brilho" => t!("qualitative.knob.brightness").into_owned(),
        "velocidade" => t!("qualitative.knob.speed").into_owned(),
        other => other.to_string(),
    }
}

/// The unit in the current locale, for the shortcut hover.
fn unit_localized(unit: &str) -> String {
    match unit {
        "perfil" => t!("qualitative.unit.profile").into_owned(),
        "nível" => t!("qualitative.unit.level").into_owned(),
        other => other.to_string(),
    }
}

/// One word plus the real value it selects.
#[derive(Clone, Debug, PartialEq)]
pub struct Point<V> {
    pub level: Level,
    pub value: V,
    /// What the button prints next to the word (`8 ms`, `1000 Hz`, `perfil 4`).
    pub text: String,
}

/// A three-point shortcut over one control.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale<V> {
    /// The control the shortcut edits (`debounce`, `report rate`, …).
    pub knob: &'static str,
    /// Unit the numeric text carries.
    pub unit: &'static str,
    pub points: [Point<V>; 3],
    pub note: &'static str,
}

impl<V: Copy> Scale<V> {
    /// The value a word selects.
    pub fn pick(&self, level: Level) -> V {
        self.points
            .iter()
            .find(|point| point.level == level)
            .map(|point| point.value)
            .unwrap_or(self.points[0].value)
    }

    /// The point whose value is exactly `value`, for marking the current one.
    pub fn level_of(&self, value: V) -> Option<Level>
    where
        V: PartialEq,
    {
        self.points
            .iter()
            .find(|point| point.value == value)
            .map(|point| point.level)
    }
}

/// The keyboard profile slots, 1..=8: the shortcut picks the first, middle and
/// last profile the board already holds; it creates no profile.
pub fn profile_scale() -> Scale<u8> {
    profile_scale_for(8)
}

/// The same three points over the model's declared profile count, so a board
/// with 4 or 8 profiles never gets a shortcut to a slot it does not have.
pub fn profile_scale_for(total: u8) -> Scale<u8> {
    let last = total.saturating_sub(1);
    let middle = last / 2;
    scale(
        "perfil",
        "perfil",
        [
            (Level::Low, 0u8),
            (Level::Medium, middle),
            (Level::High, last),
        ],
        |value| t!("qualitative.point.profile", value = value + 1).into_owned(),
    )
}

/// Debounce, `1..=255 ms` (the frame's byte range): low latency, middle and a
/// deliberately heavy debounce, all inside the published range.
pub fn debounce_scale() -> Scale<u8> {
    scale(
        "debounce",
        "ms",
        [(Level::Low, 2u8), (Level::Medium, 8), (Level::High, 20)],
        |value| format!("{value} ms"),
    )
}

/// Debounce inside the ceiling the model block publishes (`keyDebounceMax`):
/// the three points are spread over `1..=max`, so "Alta" never asks for a value
/// the model does not take. The 255 ms supplier-wide range is not used when the
/// model narrows it.
pub fn debounce_scale_for(max: u8) -> Scale<u8> {
    let max = max.max(3);
    let middle = (max / 2).clamp(2, max - 1);
    scale(
        "debounce",
        "ms",
        [(Level::Low, 1u8), (Level::Medium, middle), (Level::High, max)],
        |value| format!("{value} ms"),
    )
}

/// Report rate from the rates the catalogue publishes for the pair, ascending:
/// low = the slowest published rate, high = the fastest. `None` when the pair
/// publishes fewer than two distinct rates — there is no scale to offer.
pub fn report_rate_scale(
    rates: &[royuan_codec::read::ReportRate],
) -> Option<Scale<royuan_codec::read::ReportRate>> {
    let mut sorted = rates.to_vec();
    sorted.sort_by_key(|rate| rate.hz());
    sorted.dedup();
    if sorted.len() < 2 {
        return None;
    }
    let low = sorted[0];
    let high = sorted[sorted.len() - 1];
    let middle = sorted[sorted.len() / 2];
    Some(scale(
        "report rate",
        "Hz",
        [
            (Level::Low, low),
            (Level::Medium, middle),
            (Level::High, high),
        ],
        |rate| format!("{} Hz", rate.hz()),
    ))
}

/// RT stabilisation on the keyboard (`SET_KBOPTION 0x09`, `0..=125 ms` step 25).
pub fn rt_stab_scale() -> Scale<u8> {
    scale(
        "RT",
        "ms",
        [(Level::Low, 0u8), (Level::Medium, 50), (Level::High, 100)],
        |value| format!("{value} ms"),
    )
}

/// The mouse RT level (`1..=5`, the CH585 block): level 0 is not a level of
/// travel, so the shortcut starts at 1.
pub fn rt_level_scale() -> Scale<u8> {
    scale(
        "RT",
        "nível",
        [(Level::Low, 1u8), (Level::Medium, 3), (Level::High, 5)],
        |value| t!("qualitative.point.level", value = value).into_owned(),
    )
}

/// The mouse haptics level (`0..=5`): zero is "off", so the shortcut starts at
/// 1 and no point silently disables the feature.
pub fn haptic_scale() -> Scale<u8> {
    scale(
        "háptico",
        "nível",
        [(Level::Low, 1u8), (Level::Medium, 3), (Level::High, 5)],
        |value| t!("qualitative.point.level", value = value).into_owned(),
    )
}

/// Keyboard lighting brightness: the vendor's five wire levels `0..=4`
/// (`light_page::BRIGHTNESS_LEVELS`). The words pick three of those five real
/// levels; the byte sent is still the level, never a percentage.
pub fn brightness_scale() -> Scale<u8> {
    scale(
        "brilho",
        "nível",
        [(Level::Low, 0u8), (Level::Medium, 2), (Level::High, 4)],
        |value| t!("qualitative.point.level", value = value).into_owned(),
    )
}

/// Effect speed, the same `0..=4` range: 0 is the slowest the firmware has and
/// 4 the fastest, so the shortcut adds no speed the board lacks.
pub fn speed_scale() -> Scale<u8> {
    scale(
        "velocidade",
        "nível",
        [(Level::Low, 0u8), (Level::Medium, 2), (Level::High, 4)],
        |value| t!("qualitative.point.level", value = value).into_owned(),
    )
}

fn scale<V: Copy>(
    knob: &'static str,
    unit: &'static str,
    points: [(Level, V); 3],
    text: impl Fn(V) -> String,
) -> Scale<V> {
    let [low, medium, high] = points;
    Scale {
        knob,
        unit,
        points: [
            Point {
                level: low.0,
                value: low.1,
                text: text(low.1),
            },
            Point {
                level: medium.0,
                value: medium.1,
                text: text(medium.1),
            },
            Point {
                level: high.0,
                value: high.1,
                text: text(high.1),
            },
        ],
        note: NOTE,
    }
}

/// Draw the three shortcut buttons. Returns the value of the one clicked.
///
/// The numeric value is part of the button text, and the current point is
/// marked — the word never appears alone.
pub fn buttons<V: Copy + PartialEq>(ui: &mut egui::Ui, scale: &Scale<V>, current: V) -> Option<V> {
    let mut picked = None;
    let active = scale.level_of(current);
    ui.horizontal_wrapped(|ui| {
        for point in &scale.points {
            let selected = active == Some(point.level);
            let label = format!("{} · {}", point.level.label_localized(), point.text);
            if ui
                .selectable_label(selected, egui::RichText::new(label).small())
                .on_hover_text(
                    t!(
                        "qualitative.hover",
                        knob = knob_localized(scale.knob),
                        text = point.text.as_str(),
                        unit = unit_localized(scale.unit)
                    )
                    .into_owned(),
                )
                .clicked()
            {
                picked = Some(point.value);
            }
        }
    });
    picked
}

/// The shortcut explanation, printed once under the group of buttons.
pub fn note(ui: &mut egui::Ui, theme: &Theme) {
    ui.label(
        egui::RichText::new(note_localized())
            .size(theme.type_scale.micro)
            .color(theme.palette.text_muted),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::read::ReportRate;

    #[test]
    fn every_point_is_a_real_value_inside_the_published_range() {
        let profile = profile_scale();
        for point in &profile.points {
            assert!(
                (1..=8).contains(&(point.value + 1)),
                "perfil {}",
                point.value
            );
        }
        let debounce = debounce_scale();
        for point in &debounce.points {
            assert!((1..=255).contains(&point.value), "debounce {}", point.value);
        }
        let rt = rt_stab_scale();
        for point in &rt.points {
            assert!(point.value <= crate::calibration_page::MAX_RT_STAB_MS);
            assert_eq!(point.value % 25, 0, "RT stab usa passo de 25 ms");
        }
        for scale in [rt_level_scale(), haptic_scale()] {
            for point in &scale.points {
                assert!(
                    (1..=5).contains(&point.value),
                    "{} {}",
                    scale.knob,
                    point.value
                );
            }
        }
        // The haptic scale never offers 0: that level turns the feature off.
        assert!(haptic_scale().points.iter().all(|point| point.value != 0));
        // Lighting brightness and speed use the vendor's own 0..=4 range.
        for scale in [brightness_scale(), speed_scale()] {
            for point in &scale.points {
                assert!(
                    (0..=crate::light_page::BRIGHTNESS_LEVEL_MAX).contains(&point.value),
                    "{} {} fora de 0..=4",
                    scale.knob,
                    point.value
                );
            }
        }
        assert_eq!(brightness_scale().pick(Level::Medium), 2);
        assert_eq!(speed_scale().pick(Level::High), 4);
    }

    #[test]
    fn the_scale_is_a_shortcut_and_says_so() {
        let scale = debounce_scale();
        assert_eq!(scale.note, NOTE);
        assert!(NOTE.contains("não é uma tabela do fornecedor"));
        assert!(NOTE.contains("mesmos níveis"));
        // The numeric value is always part of the button text.
        for point in &scale.points {
            assert!(point.text.contains("ms"));
        }
        assert_eq!(scale.level_of(8), Some(Level::Medium));
        assert_eq!(scale.pick(Level::High), 20);
        assert_eq!(scale.level_of(9), None);
    }

    #[test]
    fn the_report_rate_scale_uses_only_the_rates_the_pair_publishes() {
        let rates = [ReportRate::Hz1000, ReportRate::Hz8000, ReportRate::Hz250];
        let scale = report_rate_scale(&rates).expect("três taxas publicadas");
        assert_eq!(scale.pick(Level::Low).hz(), 250);
        assert_eq!(scale.pick(Level::High).hz(), 8000);
        assert_eq!(scale.pick(Level::Medium).hz(), 1000);
        // A pair with one rate has no shortcut to offer.
        assert!(report_rate_scale(&[ReportRate::Hz1000]).is_none());
        assert!(report_rate_scale(&[]).is_none());
    }
}
