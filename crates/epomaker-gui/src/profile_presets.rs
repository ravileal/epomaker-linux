//! Named profile presets and family auto-detection for the Settings tab.
//!
//! A preset is a named bundle of values that fills the draft; it never writes
//! anything by itself. [`preset_knobs`] turns the difference between a preset
//! and the current draft into the exact [`SettingKnob`]s the write path already
//! understands, so a preset can be dry-run or confirmed through the same gate
//! as any single field.
//!
//! Auto-detection reads the embedded catalogue (`capabilities.family`), which
//! is the only place a family is published. When the USB pair is ambiguous —
//! `3151:5030` is both gen2 and yc500 — the answer is the list, never a guess.

use royuan_codec::read::{KbOption, ReportRate};
use royuan_codec::Os;

use crate::settings::SettingKnob;
use crate::settings_page::SettingValues;

/// One named preset the operator can apply to the draft.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfilePreset {
    pub name: &'static str,
    pub description: &'static str,
    /// Onboard profile index, 0..=7.
    pub profile: u8,
    pub debounce: u8,
    pub kboption: KbOption,
    /// Report rate the preset asks for; only offered when the catalogue lists
    /// it for this pair.
    pub rate: ReportRate,
}

/// The four presets, in the order the strip shows them.
pub const PRESETS: [ProfilePreset; 4] = [
    ProfilePreset {
        name: "Escritório",
        description: "perfil 1, debounce 8 ms, Windows, sem troca de WASD",
        profile: 0,
        debounce: 8,
        kboption: KbOption {
            system: Os::Win,
            fn_index: 0,
            anti_mistouch: false,
            rt_stab: 0,
            wasd_swap: false,
        },
        rate: ReportRate::Hz1000,
    },
    ProfilePreset {
        name: "Jogo",
        description: "perfil 2, debounce 4 ms, anti-mistouch e RT 25 ms, WASD trocado",
        profile: 1,
        debounce: 4,
        kboption: KbOption {
            system: Os::Win,
            fn_index: 0,
            anti_mistouch: true,
            rt_stab: 25,
            wasd_swap: true,
        },
        rate: ReportRate::Hz8000,
    },
    ProfilePreset {
        name: "Mac",
        description: "perfil 3, debounce 6 ms, layout Mac e camada Fn 2",
        profile: 2,
        debounce: 6,
        kboption: KbOption {
            system: Os::Mac,
            fn_index: 1,
            anti_mistouch: false,
            rt_stab: 0,
            wasd_swap: false,
        },
        rate: ReportRate::Hz1000,
    },
    ProfilePreset {
        name: "Manual",
        description: "perfil 8, debounce 12 ms e o resto neutro",
        profile: 7,
        debounce: 12,
        kboption: KbOption {
            system: Os::Win,
            fn_index: 0,
            anti_mistouch: false,
            rt_stab: 0,
            wasd_swap: false,
        },
        rate: ReportRate::Hz1000,
    },
];

/// Look up a preset by name.
pub fn preset(name: &str) -> Option<&'static ProfilePreset> {
    PRESETS.iter().find(|preset| preset.name == name)
}

/// Fallback when the model record publishes no `profileCount` at all: the four
/// slots the editor used before the count became data. It is a fallback with a
/// reason, never silently treated as the model's answer.
pub const PROFILE_COUNT_FALLBACK: u8 = 4;

/// The number of onboard profiles an editor should offer, read from the
/// model's `profileCount` records.
///
/// A USB pair can resolve to several catalogue rows; when they agree, the
/// answer is that number. When they disagree, the strip shows the largest one
/// so no profile the model declares is unreachable, and [`Self::reason`] says
/// the pair is ambiguous. No row: [`PROFILE_COUNT_FALLBACK`] with a reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileCount {
    /// Every distinct count the pair publishes, ascending.
    pub declared: Vec<u8>,
    /// Number of profile slots the strip offers (1..=8).
    pub count: u8,
    /// One honest sentence for the UI.
    pub reason: String,
}

impl ProfileCount {
    /// True when at least one catalogue row declared the count.
    pub fn is_declared(&self) -> bool {
        !self.declared.is_empty()
    }

    /// The 1-based labels the strip shows (`["1", "2", …]`), owned so the
    /// caller can hand `&` slices to the segmented widget.
    pub fn labels(&self) -> Vec<String> {
        (1..=self.count).map(|slot| slot.to_string()).collect()
    }
}

/// The pure part of [`profile_count_for_usb`]: fold the per-row counts.
pub fn profile_count_from_counts(counts: impl IntoIterator<Item = Option<u8>>) -> ProfileCount {
    let mut declared: Vec<u8> = counts
        .into_iter()
        .flatten()
        .filter(|count| (1..=8).contains(count))
        .collect();
    declared.sort_unstable();
    declared.dedup();
    let count = declared.len();
    if count == 0 {
        return ProfileCount {
            declared,
            count: PROFILE_COUNT_FALLBACK,
            reason: format!(
                "o modelo não publica profileCount; a régua usa o fallback de \
                 {PROFILE_COUNT_FALLBACK} perfis"
            ),
        };
    }
    let first = declared[0];
    let last = declared[count - 1];
    if count == 1 {
        return ProfileCount {
            declared,
            count: last,
            reason: format!("o modelo publica {last} perfis onboard"),
        };
    }
    ProfileCount {
        declared,
        count: last,
        reason: format!(
            "o par resolve para modelos com {first}..{last} perfis; a régua mostra {last} \
             para nenhum perfil declarado ficar inalcançável"
        ),
    }
}

/// Read the profile count for one USB pair from the embedded catalogue's
/// `ModelConfig` rows (`profileCount`).
pub fn profile_count_for_usb(vendor_id: u16, product_id: u16) -> ProfileCount {
    let registry = epomaker_registry::Registry::embedded();
    profile_count_from_counts(
        registry
            .model_configs(vendor_id, product_id)
            .into_iter()
            .map(|config| config.profile_count),
    )
}

/// The knobs that would change the draft, in write order.
///
/// `allowed_rates` is the catalogue's `polling_hz` for the pair; a rate the
/// board does not list is never proposed (`ReportRate` on a yc500 board has no
/// command at all, so the caller passes an empty slice).
pub(crate) fn preset_knobs(
    preset: &ProfilePreset,
    current: &SettingValues,
    allowed_rates: &[ReportRate],
) -> Vec<SettingKnob> {
    let mut knobs = Vec::new();
    if current.profile != preset.profile {
        knobs.push(SettingKnob::Profile(preset.profile));
    }
    if current.debounce != preset.debounce {
        knobs.push(SettingKnob::Debounce(preset.debounce));
    }
    if current.kboption != preset.kboption {
        knobs.push(SettingKnob::KbOption(preset.kboption.clone()));
    }
    if allowed_rates.contains(&preset.rate) && current.rate != Some(preset.rate) {
        knobs.push(SettingKnob::ReportRate(preset.rate));
    }
    knobs
}

/// A family string from `capabilities.family` mapped to the slug the rest of
/// the app uses.
pub fn capability_family_slug(text: &str) -> Option<&'static str> {
    match text.trim() {
        "RoyuanGen2" | "gen2" => Some("gen2"),
        "RoyuanYc500" | "yc500" => Some("yc500"),
        "RoyuanCh585" | "ch585" => Some("ch585"),
        "Ruilianwei" | "rlw" => Some("ruilianwei"),
        "QmkVia" | "via" => Some("via"),
        "OemSdk" | "oem" => Some("oem"),
        _ => None,
    }
}

/// What the catalogue says about a pair's family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilyGuess {
    /// The single family, when every row that answers agrees.
    pub slug: Option<&'static str>,
    /// Every distinct family the pair publishes, sorted.
    pub candidates: Vec<&'static str>,
    /// One honest sentence for the UI.
    pub reason: String,
}

impl FamilyGuess {
    /// The Royuan codec family, when the answer is unique and Royuan.
    pub fn royuan(&self) -> Option<royuan_codec::Family> {
        match self.slug {
            Some("gen2") => Some(royuan_codec::Family::Gen2),
            Some("yc500") => Some(royuan_codec::Family::Yc500),
            _ => None,
        }
    }

    /// Number of distinct families the catalogue publishes for the pair.
    pub fn distinct(&self) -> usize {
        self.candidates.len()
    }
}

/// Resolve the family of a USB pair from the embedded catalogue.
pub fn auto_detect_family(vendor_id: u16, product_id: u16) -> FamilyGuess {
    let registry = epomaker_registry::Registry::embedded();
    family_from_rows(
        vendor_id,
        product_id,
        &registry.capabilities_for_usb(vendor_id, product_id),
    )
}

/// The pure part of [`auto_detect_family`].
pub fn family_from_rows(
    vendor_id: u16,
    product_id: u16,
    rows: &[epomaker_registry::ModelCapabilities],
) -> FamilyGuess {
    let mut candidates: Vec<&'static str> = Vec::new();
    for row in rows {
        let Some(family) = row.family.as_deref() else {
            continue;
        };
        let Some(slug) = capability_family_slug(family) else {
            continue;
        };
        if !candidates.contains(&slug) {
            candidates.push(slug);
        }
    }
    candidates.sort_unstable();
    match candidates.len() {
        0 => FamilyGuess {
            slug: None,
            candidates,
            reason: format!("o catálogo não publica família para {vendor_id:04x}:{product_id:04x}"),
        },
        1 => {
            let slug = candidates[0];
            FamilyGuess {
                slug: Some(slug),
                candidates,
                reason: format!(
                    "o catálogo publica uma família para {vendor_id:04x}:{product_id:04x}: {slug}"
                ),
            }
        }
        _ => FamilyGuess {
            slug: None,
            reason: format!(
                "{vendor_id:04x}:{product_id:04x} é ambíguo no catálogo ({}): a família não é \
                 escolhida em silêncio",
                candidates.join(", ")
            ),
            candidates,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::read::SleepTime;

    fn draft() -> SettingValues {
        SettingValues {
            profile: 0,
            debounce: 8,
            sleep: SleepTime::vendor_default(),
            auto_os: true,
            kboption: KbOption {
                system: Os::Win,
                fn_index: 0,
                anti_mistouch: false,
                rt_stab: 0,
                wasd_swap: false,
            },
            rate: Some(ReportRate::Hz1000),
        }
    }

    #[test]
    fn the_profile_count_comes_from_the_model_and_handles_two_four_and_eight() {
        for (rows, expected) in [
            (vec![Some(2u8)], 2u8),
            (vec![Some(4), Some(4)], 4),
            (vec![Some(8), Some(8)], 8),
        ] {
            let count = profile_count_from_counts(rows);
            assert_eq!(count.count, expected);
            assert!(count.is_declared());
            assert_eq!(count.labels().len(), usize::from(expected));
            assert!(
                count.reason.contains(&expected.to_string()),
                "{}",
                count.reason
            );
        }
        // Rows with no declared count fall back to 4, with a reason.
        let fallback = profile_count_from_counts([None, None]);
        assert_eq!(fallback.count, PROFILE_COUNT_FALLBACK);
        assert!(!fallback.is_declared());
        assert!(fallback.reason.contains("fallback"));
        // An ambiguous pair shows the largest declared count, never a silent 4.
        let mixed = profile_count_from_counts([Some(2), Some(4), Some(8)]);
        assert_eq!(mixed.count, 8);
        assert_eq!(mixed.declared, vec![2, 4, 8]);
        assert!(mixed.reason.contains("2..8"), "{}", mixed.reason);
        // The embedded catalogue answers for a real pair, not just synthetic rows.
        let real = profile_count_for_usb(0x3151, 0x5030);
        assert!(real.is_declared(), "{}", real.reason);
        assert!(real.count >= 2);
    }

    #[test]
    fn the_four_presets_are_named_and_addressable() {
        assert_eq!(PRESETS.len(), 4);
        for entry in PRESETS {
            assert!(!entry.name.is_empty());
            assert!(entry.profile <= 7);
            assert!(entry.debounce >= 1);
            assert!(preset(entry.name).is_some());
        }
        assert!(preset("Jogo").unwrap().kboption.anti_mistouch);
        assert!(preset("Jogo").unwrap().kboption.rt_stab > 0);
        assert_eq!(preset("Mac").unwrap().kboption.system, Os::Mac);
        assert!(preset("nao-existe").is_none());
    }

    #[test]
    fn a_preset_only_proposes_the_knobs_that_actually_change() {
        let current = draft();
        // "Escritório" is exactly the draft except the rate, which is allowed.
        let office = preset("Escritório").unwrap();
        assert!(preset_knobs(office, &current, &[ReportRate::Hz1000]).is_empty());

        let game = preset("Jogo").unwrap();
        let knobs = preset_knobs(game, &current, &[ReportRate::Hz1000, ReportRate::Hz8000]);
        assert_eq!(
            knobs,
            vec![
                SettingKnob::Profile(1),
                SettingKnob::Debounce(4),
                SettingKnob::KbOption(game.kboption.clone()),
                SettingKnob::ReportRate(ReportRate::Hz8000),
            ]
        );
    }

    #[test]
    fn a_rate_the_catalogue_does_not_list_is_never_proposed() {
        let game = preset("Jogo").unwrap();
        // A standard-polling board lists 125..1000 only.
        let knobs = preset_knobs(game, &draft(), &[ReportRate::Hz125, ReportRate::Hz1000]);
        assert!(!knobs
            .iter()
            .any(|knob| matches!(knob, SettingKnob::ReportRate(_))));
        // A yc500 board has no report-rate command at all: empty slice.
        let knobs = preset_knobs(game, &draft(), &[]);
        assert!(!knobs
            .iter()
            .any(|knob| matches!(knob, SettingKnob::ReportRate(_))));
    }

    #[test]
    fn family_slugs_come_from_the_published_strings() {
        assert_eq!(capability_family_slug("RoyuanGen2"), Some("gen2"));
        assert_eq!(capability_family_slug("RoyuanYc500"), Some("yc500"));
        assert_eq!(capability_family_slug("RoyuanCh585"), Some("ch585"));
        assert_eq!(capability_family_slug("QmkVia"), Some("via"));
        assert_eq!(capability_family_slug("qualquer"), None);
    }

    #[test]
    fn a_unique_pair_is_detected_and_the_shared_pair_is_reported_as_ambiguous() {
        let unique = auto_detect_family(0x3151, 0x4015);
        assert_eq!(unique.slug, Some("gen2"));
        assert_eq!(unique.royuan(), Some(royuan_codec::Family::Gen2));
        assert!(unique.reason.contains("gen2"));

        let shared = auto_detect_family(0x3151, 0x5030);
        assert_eq!(shared.slug, None, "3151:5030 é gen2 e yc500");
        assert!(shared.distinct() >= 2);
        assert!(shared.reason.contains("ambíguo"));
        assert_eq!(shared.royuan(), None);

        let mouse = auto_detect_family(0x3151, 0x503a);
        assert_eq!(mouse.slug, Some("ch585"));
        assert_eq!(auto_detect_family(0xFFFF, 0xFFFF).slug, None);
    }

    #[test]
    fn rows_without_a_family_do_not_invent_one() {
        let guess = family_from_rows(0x1111, 0x2222, &[]);
        assert_eq!(guess.slug, None);
        assert!(guess.candidates.is_empty());
        assert!(guess.reason.contains("não publica família"));
    }
}
