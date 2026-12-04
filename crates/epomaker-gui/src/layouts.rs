//! The keyboard layouts the vendor app draws — one table per model.
//!
//! The vendor ships a separate SVG per keyboard component
//! (`Keyboard_68_ROYALAXE`, `Keyboard_86_KF110`, `Keyboard_108_X113C`, …) and
//! draws every cap from the `<rect>` the SVG puts inside its key group. Those
//! rectangles were extracted from the bundle into [`layout_builtin`]; this
//! module is the typed face of that table.
//!
//! Nothing here is invented: a layout that was not extracted is simply not in
//! [`LAYOUTS`], and a key the SVG does not draw is either in [`Layout::absent`]
//! (declared by the keymap table, no cap) or not present at all. The canvas
//! only paints what a table gives it, so a missing cap stays missing instead of
//! being placed at a guessed coordinate.

use crate::layout_builtin;

/// One key cap, exactly as the vendor SVG places it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cap {
    /// Keycode name used by the vendor (`Escape`, `Digit1`, `KeyQ`, …).
    pub name: &'static str,
    /// Legend the SVG prints on the cap (`Esc`, `1!`, `Q`, …).
    pub legend: &'static str,
    /// Left edge, in SVG pixels.
    pub x: f32,
    /// Top edge, in SVG pixels.
    pub y: f32,
    /// Width, in SVG pixels.
    pub w: f32,
    /// Height, in SVG pixels.
    pub h: f32,
    /// Rotation in degrees around the cap centre; 0 for every extracted table.
    pub rot: f32,
}

impl Cap {
    /// Right edge, in SVG pixels.
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    /// Bottom edge, in SVG pixels.
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    /// Centre, in SVG pixels.
    pub fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// A rotary control the SVG draws next to the keys. It owns no keymap slot.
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

/// One extracted keyboard layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Model slug, e.g. `Keyboard_68_ROYALAXE`.
    pub model: &'static str,
    /// Exported vendor component that draws it, e.g.
    /// `Keyboard_68_ROYALAXE_KeyMappings_RT` — the symbol the coverage
    /// extractor matches.
    pub component: &'static str,
    /// Device-config layout id, e.g. `Common68_K80X68`.
    pub key_layout: &'static str,
    /// SVG module the geometry came from.
    pub source: &'static str,
    /// Canvas width, in SVG pixels.
    pub width: f32,
    /// Canvas height, in SVG pixels.
    pub height: f32,
    /// The caps the SVG draws, in vendor order.
    pub keys: &'static [Cap],
    /// Knobs the SVG draws (empty when the model has none).
    pub knobs: &'static [Knob],
    /// Keys the keymap table declares but the SVG does not draw as a cap
    /// (the knob zones of the 65% boards). They are never given a position.
    pub absent: &'static [&'static str],
}

impl Layout {
    /// How many caps the table really carries.
    pub fn key_count(&self) -> usize {
        self.keys.len()
    }

    /// Number of rows — distinct top edges in the vendor table.
    pub fn rows(&self) -> usize {
        self.row_lengths().len()
    }

    /// Caps per row, top to bottom.
    pub fn row_lengths(&self) -> Vec<usize> {
        let mut ys: Vec<i32> = self
            .keys
            .iter()
            .map(|key| (key.y * 10.0).round() as i32)
            .collect();
        ys.sort_unstable();
        ys.dedup();
        ys.into_iter()
            .map(|y| {
                self.keys
                    .iter()
                    .filter(|key| (key.y * 10.0).round() as i32 == y)
                    .count()
            })
            .collect()
    }

    /// Number of columns — the widest row of the table. A keyboard row can hold
    /// split keys, so the left edges alone would overcount; the widest row is
    /// the honest cap count across.
    pub fn columns(&self) -> usize {
        self.row_lengths().into_iter().max().unwrap_or(0)
    }

    /// Whether the layout draws a knob at all.
    pub fn has_knob(&self) -> bool {
        !self.knobs.is_empty()
    }

    /// The cap for a keycode name, if this layout draws one. A key outside the
    /// table is `None` — callers must show it as absent, never place it.
    pub fn key(&self, name: &str) -> Option<&'static Cap> {
        self.keys.iter().find(|key| key.name == name)
    }

    /// One-line label for the selector.
    pub fn label(&self) -> String {
        let knob = match self.knobs.len() {
            0 => String::new(),
            1 => " · knob".to_string(),
            count => format!(" · {count} knobs"),
        };
        format!(
            "{} · {} teclas · {}×{}{knob}",
            self.model,
            self.key_count(),
            self.columns(),
            self.rows()
        )
    }
}

/// Every extracted layout. A model that is not here was not extracted, and the
/// selector never lists it.
pub use layout_builtin::LAYOUTS;

/// The layout the keymap screen opens on: the HE65 V2's `Common67_beat65`.
pub fn default_layout() -> &'static Layout {
    find("Keyboard_67_beat65").unwrap_or(&LAYOUTS[0])
}

/// Look up by model slug.
pub fn find(model: &str) -> Option<&'static Layout> {
    LAYOUTS.iter().find(|layout| layout.model == model)
}

/// Look up by the vendor component symbol the coverage extractor names.
pub fn by_component(component: &str) -> Option<&'static Layout> {
    LAYOUTS
        .iter()
        .find(|layout| layout.component == component || layout.model == component)
}

/// Look up by the device-config layout id (`Common67_beat65`, …).
pub fn by_key_layout(key_layout: &str) -> Option<&'static Layout> {
    LAYOUTS
        .iter()
        .find(|layout| layout.key_layout == key_layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seventeen_layouts_were_extracted() {
        assert_eq!(LAYOUTS.len(), 17);
        let mut models: Vec<&str> = LAYOUTS.iter().map(|l| l.model).collect();
        models.sort_unstable();
        models.dedup();
        assert_eq!(models.len(), 17, "modelo repetido na tabela");
    }

    #[test]
    fn every_layout_carries_the_key_count_of_its_table() {
        let expected = [
            ("Keyboard_68_ROYALAXE", 68),
            ("Keyboard_86_KF110", 87),
            ("Keyboard_108_X113C", 108),
            ("Keyboard_67_epomaker65", 67),
            ("Keyboard_61_gk06", 61),
            ("Keyboard_84_SN001", 82),
            ("Keyboard_29_MMDKM29C_Knob", 29),
            ("Keyboard_93_KF107", 83),
            ("Keyboard_68_kiiboom68c", 68),
            ("Keyboard_61_sg9040", 61),
            ("Keyboard_85_KF850", 85),
            ("Keyboard_87_EPOMAKER_X87A_HE75Mag", 83),
            ("Keyboard_84_X110B_Deep80", 84),
            ("Keyboard_67_beat65", 66),
            ("Keyboard_29_MMDKM29C", 29),
            ("Keyboard_102_KF111", 110),
            ("Keyboard_68_ZAP68", 67),
        ];
        for (model, count) in expected {
            let layout = find(model).unwrap_or_else(|| panic!("{model} não entrou"));
            assert_eq!(layout.key_count(), count, "{model}");
            // The keys are the table, not a guess: every cap has real geometry.
            for cap in layout.keys {
                assert!(cap.w > 0.0 && cap.h > 0.0, "{model}: {} sem tamanho", cap.name);
            }
        }
    }

    #[test]
    fn only_the_three_knob_models_draw_a_knob() {
        let with_knob: Vec<&str> = LAYOUTS
            .iter()
            .filter(|layout| layout.has_knob())
            .map(|layout| layout.model)
            .collect();
        assert_eq!(
            with_knob,
            [
                "Keyboard_29_MMDKM29C_Knob",
                "Keyboard_93_KF107",
                "Keyboard_87_EPOMAKER_X87A_HE75Mag",
                "Keyboard_67_beat65",
                "Keyboard_102_KF111"
            ]
        );
        // A knob-less model has an empty list — the canvas draws no knob.
        assert!(!find("Keyboard_68_ROYALAXE").unwrap().has_knob());
        assert!(!find("Keyboard_61_gk06").unwrap().has_knob());
    }

    #[test]
    fn the_three_knob_macropad_draws_three() {
        let pad = find("Keyboard_29_MMDKM29C_Knob").unwrap();
        assert_eq!(pad.knobs.len(), 3);
        assert_eq!(pad.key_count(), 29);
    }

    #[test]
    fn a_key_outside_the_table_is_absent() {
        let beat = find("Keyboard_67_beat65").unwrap();
        assert!(beat.key("Escape").is_some());
        assert!(beat.key("Numpad0").is_none());
        // The volume zones are declared by the keymap but drawn as the knob.
        assert!(beat.absent.contains(&"AudioVolumeUp"));
        assert!(beat.key("AudioVolumeUp").is_none());
    }

    #[test]
    fn the_beat65_table_matches_the_measured_he65_json() {
        // `keygrid::KEYS` was measured from the same SVG and verified against a
        // real capture; the extracted table must agree cap by cap.
        let layout = find("Keyboard_67_beat65").unwrap();
        assert_eq!(layout.key_count(), crate::keygrid::KEYS.len());
        for key in crate::keygrid::KEYS {
            let cap = layout.key(key.name).unwrap_or_else(|| panic!("{}", key.name));
            assert!((cap.x - key.x).abs() < 0.001, "{} x", key.name);
            assert!((cap.y - key.y).abs() < 0.001, "{} y", key.name);
            assert!((cap.w - key.w).abs() < 0.001, "{} w", key.name);
            assert!((cap.h - key.h).abs() < 0.001, "{} h", key.name);
        }
    }

    #[test]
    fn components_and_key_layouts_resolve() {
        assert_eq!(
            by_component("Keyboard_86_KF110_KeyMappings_RT").unwrap().model,
            "Keyboard_86_KF110"
        );
        assert_eq!(
            by_key_layout("Common67_beat65").unwrap().model,
            "Keyboard_67_beat65"
        );
        assert!(find("Keyboard_99_nao_extraido").is_none());
        assert_eq!(default_layout().model, "Keyboard_67_beat65");
    }

    #[test]
    fn columns_and_rows_come_from_the_table() {
        let beat = find("Keyboard_67_beat65").unwrap();
        assert_eq!(beat.rows(), 5);
        assert_eq!(beat.row_lengths(), [14, 15, 14, 14, 9]);
        assert_eq!(beat.columns(), 15, "a fileira mais larga tem 15 caps");
        let roy = find("Keyboard_68_ROYALAXE").unwrap();
        assert_eq!(roy.rows(), 5);
        assert!(roy.columns() >= 15);
    }
}
