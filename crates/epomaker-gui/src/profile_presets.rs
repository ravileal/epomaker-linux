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

use rust_i18n::t;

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

impl ProfilePreset {
    /// Localized display name; `name` stays the stable lookup key.
    pub fn name_localized(&self) -> String {
        match self.name {
            "Escritório" => t!("presets.office.name").into_owned(),
            "Jogo" => t!("presets.game.name").into_owned(),
            "Mac" => t!("presets.mac.name").into_owned(),
            "Manual" => t!("presets.manual.name").into_owned(),
            other => other.to_string(),
        }
    }

    /// Localized display description; `description` stays the canonical text.
    pub fn description_localized(&self) -> String {
        match self.name {
            "Escritório" => t!("presets.office.description").into_owned(),
            "Jogo" => t!("presets.game.description").into_owned(),
            "Mac" => t!("presets.mac.description").into_owned(),
            "Manual" => t!("presets.manual.description").into_owned(),
            _ => self.description.to_string(),
        }
    }
}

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
            reason: t!(
                "presets.profile_count.fallback_reason",
                fallback = PROFILE_COUNT_FALLBACK
            )
            .into_owned(),
        };
    }
    let first = declared[0];
    let last = declared[count - 1];
    if count == 1 {
        return ProfileCount {
            declared,
            count: last,
            reason: t!("presets.profile_count.single_reason", count = last).into_owned(),
        };
    }
    ProfileCount {
        declared,
        count: last,
        reason: t!(
            "presets.profile_count.ambiguous_reason",
            first = first,
            last = last
        )
        .into_owned(),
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

/// O que o catálogo publica para um par além da família: tipo de switch,
/// curso (travel) e o SO sugerido.
///
/// Cada campo é independente: quando o par não publica um deles, o palpite diz
/// o motivo em vez de herdar o valor de outro modelo ou de inventar um default.
#[derive(Clone, Debug, PartialEq)]
pub struct DetectedProfile {
    pub family: FamilyGuess,
    pub switches: SwitchGuess,
    pub travel: TravelGuess,
    pub os: OsGuess,
}

/// Tipos de switch que as linhas do par listam (`hot_swap.switch_types`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchGuess {
    /// União ordenada dos tipos declarados.
    pub types: Vec<String>,
    pub reason: String,
}

impl SwitchGuess {
    pub fn is_declared(&self) -> bool {
        !self.types.is_empty()
    }

    /// `磁玉, 高特` ou o motivo de não haver lista.
    pub fn describe(&self) -> String {
        if self.types.is_empty() {
            self.reason.clone()
        } else {
            self.types.join(", ")
        }
    }
}

/// Curso que o `rapid_trigger` do modelo publica.
#[derive(Clone, Debug, PartialEq)]
pub struct TravelGuess {
    pub press_mm: Option<[f32; 2]>,
    pub lift_mm: Option<[f32; 2]>,
    pub step_mm: Option<f32>,
    pub reason: String,
}

impl TravelGuess {
    pub fn is_declared(&self) -> bool {
        self.press_mm.is_some()
    }

    /// `0,10–3,30 mm · passo 0,005 mm` ou o motivo.
    pub fn describe(&self) -> String {
        match self.press_mm {
            Some([min, max]) => {
                let mut text = t!(
                    "presets.travel.range",
                    min = format!("{min:.2}"),
                    max = format!("{max:.2}")
                )
                .into_owned();
                if let Some([lmin, lmax]) = self.lift_mm {
                    text.push_str(
                        &t!(
                            "presets.travel.lift_suffix",
                            min = format!("{lmin:.2}"),
                            max = format!("{lmax:.2}")
                        )
                        .into_owned(),
                    );
                }
                if let Some(step) = self.step_mm {
                    text.push_str(
                        &t!(
                            "presets.travel.step_suffix",
                            step = format!("{step:.3}")
                        )
                        .into_owned(),
                    );
                }
                text
            }
            None => self.reason.clone(),
        }
    }
}

/// SO sugerido para a placa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OsGuess {
    pub os: Os,
    /// De onde veio: `"host"` (sistema onde o app roda) ou `"catálogo"`.
    pub source: &'static str,
    pub reason: String,
}

/// Mapeia o `std::env::consts::OS` para o vocabulário do teclado.
///
/// O teclado só fala Win/Mac (`KbOption.system`); no Linux a sugestão é Win,
/// porque é o layout que a família usa por default — e a tela diz isso.
pub fn os_from_host(host: &str) -> Os {
    if host.eq_ignore_ascii_case("macos") || host.eq_ignore_ascii_case("darwin") {
        Os::Mac
    } else {
        Os::Win
    }
}

/// A sugestão de SO do host, com a ressalva de que o valor gravado é o do
/// `GET KBOPTION`, não esta sugestão.
pub fn host_os_guess() -> OsGuess {
    let host = std::env::consts::OS;
    OsGuess {
        os: os_from_host(host),
        source: "host",
        reason: t!(
            "presets.detect.host_os_reason",
            host = host,
            os = if os_from_host(host) == Os::Mac { "Mac" } else { "Win" }
        )
        .into_owned(),
    }
}

/// Resolve família, switch, travel e SO de um par a partir do catálogo.
pub fn auto_detect_profile(vendor_id: u16, product_id: u16) -> DetectedProfile {
    let registry = epomaker_registry::Registry::embedded();
    profile_from_rows(
        vendor_id,
        product_id,
        &registry.capabilities_for_usb(vendor_id, product_id),
    )
}

/// A parte pura de [`auto_detect_profile`].
pub fn profile_from_rows(
    vendor_id: u16,
    product_id: u16,
    rows: &[epomaker_registry::ModelCapabilities],
) -> DetectedProfile {
    DetectedProfile {
        family: family_from_rows(vendor_id, product_id, rows),
        switches: switches_from_rows(rows),
        travel: travel_from_rows(rows),
        os: host_os_guess(),
    }
}

fn switches_from_rows(rows: &[epomaker_registry::ModelCapabilities]) -> SwitchGuess {
    let mut types: Vec<String> = Vec::new();
    let mut declaring = 0usize;
    for row in rows {
        let Some(hot_swap) = row.hot_swap.value.as_ref() else {
            continue;
        };
        if hot_swap.switch_types.is_empty() {
            continue;
        }
        declaring += 1;
        for name in &hot_swap.switch_types {
            if !types.iter().any(|known| known == name) {
                types.push(name.clone());
            }
        }
    }
    types.sort();
    let reason = if types.is_empty() {
        t!("presets.detect.switches_none_reason").into_owned()
    } else {
        t!(
            "presets.detect.switches_declaring_reason",
            declaring = declaring,
            count = types.len()
        )
        .into_owned()
    };
    SwitchGuess { types, reason }
}

fn travel_from_rows(rows: &[epomaker_registry::ModelCapabilities]) -> TravelGuess {
    let mut presses: Vec<[f32; 2]> = Vec::new();
    let mut lifts: Vec<[f32; 2]> = Vec::new();
    let mut steps: Vec<f32> = Vec::new();
    for row in rows {
        let Some(rapid) = row.rapid_trigger.value.as_ref() else {
            continue;
        };
        if let Some(range) = rapid.press_range_mm {
            if !presses.iter().any(|known| *known == range) {
                presses.push(range);
            }
        }
        if let Some(range) = rapid.lift_range_mm {
            if !lifts.iter().any(|known| *known == range) {
                lifts.push(range);
            }
        }
        if let Some(step) = rapid.step_mm {
            if !steps.iter().any(|known| (*known - step).abs() < f32::EPSILON) {
                steps.push(step);
            }
        }
    }
    if presses.is_empty() {
        return TravelGuess {
            press_mm: None,
            lift_mm: None,
            step_mm: None,
            reason: t!("presets.travel.none_reason").into_owned(),
        };
    }
    let press_mm = presses.first().copied();
    let lift_mm = if lifts.len() == 1 { lifts.first().copied() } else { None };
    let step_mm = if steps.len() == 1 { steps.first().copied() } else { None };
    let reason = if presses.len() > 1 {
        t!(
            "presets.travel.multiple_reason",
            count = presses.len()
        )
        .into_owned()
    } else {
        t!("presets.travel.single_reason").into_owned()
    };
    TravelGuess {
        press_mm,
        lift_mm,
        step_mm,
        reason,
    }
}

/// A família string from `capabilities.family` mapped to the slug the rest of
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
            reason: t!(
                "presets.family.none_reason",
                pair = format!("{vendor_id:04x}:{product_id:04x}")
            )
            .into_owned(),
        },
        1 => {
            let slug = candidates[0];
            FamilyGuess {
                slug: Some(slug),
                candidates,
                reason: t!(
                    "presets.family.single_reason",
                    pair = format!("{vendor_id:04x}:{product_id:04x}"),
                    slug = slug
                )
                .into_owned(),
            }
        }
        _ => FamilyGuess {
            slug: None,
            reason: t!(
                "presets.family.ambiguous_reason",
                pair = format!("{vendor_id:04x}:{product_id:04x}"),
                candidates = candidates.join(", ")
            )
            .into_owned(),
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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

    #[test]
    fn the_auto_detect_card_reads_switch_travel_and_os_and_declares_the_holes() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // 3151:5030 = HE65 V2 TMR: publica switchTypes e faixa de curso.
        let rich = auto_detect_profile(0x3151, 0x5030);
        assert!(rich.switches.is_declared(), "{}", rich.switches.reason);
        assert!(rich.switches.types.iter().any(|name| name == "磁玉"));
        assert!(rich.switches.describe().contains(", "));
        assert_eq!(rich.travel.press_mm, Some([0.1, 3.3]));
        let travel = rich.travel.describe();
        assert!(travel.contains("3.30"), "{travel}");
        assert!(travel.contains("0.10"), "{travel}");
        // O SO é o do host, com a ressalva de que não é o valor gravado.
        assert_eq!(rich.os.source, "host");
        assert!(rich.os.reason.contains("GET KBOPTION"));
        // Um par sem linha nenhuma: cada campo declara a própria ausência.
        let empty = auto_detect_profile(0xFFFF, 0xFFFF);
        assert!(!empty.switches.is_declared());
        assert!(empty.switches.describe().contains("não lista"));
        assert!(!empty.travel.is_declared());
        assert!(empty.travel.describe().contains("não publica"));
        assert!(empty.family.slug.is_none());
        // Sem linhas, nada é herdado de outro modelo.
        let none = profile_from_rows(0x1111, 0x2222, &[]);
        assert!(!none.switches.is_declared());
        assert!(!none.travel.is_declared());
        assert_eq!(none.family.slug, None);
        // O mapeamento de SO cobre macOS/darwin e o resto vira Win.
        assert_eq!(os_from_host("macos"), Os::Mac);
        assert_eq!(os_from_host("darwin"), Os::Mac);
        assert_eq!(os_from_host("linux"), Os::Win);
        assert_eq!(os_from_host("windows"), Os::Win);
        assert_eq!(host_os_guess().os, os_from_host(std::env::consts::OS));
    }
}
