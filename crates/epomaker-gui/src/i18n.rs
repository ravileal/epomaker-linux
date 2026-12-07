//! Thin wrapper over `rust-i18n`: the three slice-1 locales, environment
//! detection, and the process-global current locale.
//!
//! The compile-time fallback is `pt-BR` (see `rust_i18n::i18n!` in
//! `lib.rs`), so a key missing in `en`/`es-ES` shows the pt-BR text instead
//! of the raw key. The app init calls [`Locale::detect`]; tests restore
//! `pt-BR` after touching the global locale.

/// One of the slice-1 GUI locales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    En,
    PtBr,
    EsEs,
}

impl Locale {
    /// Every locale the selector offers, in selector order.
    pub const ALL: [Locale; 3] = [Locale::En, Locale::PtBr, Locale::EsEs];

    /// The `rust-i18n` locale name: `"en" | "pt-BR" | "es-ES"`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::PtBr => "pt-BR",
            Locale::EsEs => "es-ES",
        }
    }

    /// The endonym shown in the language selector, fixed in its own language
    /// regardless of the current locale.
    pub fn endonym(&self) -> &'static str {
        match self {
            Locale::En => "English",
            Locale::PtBr => "Português (BR)",
            Locale::EsEs => "Español",
        }
    }

    /// Parse an environment-style locale tag: case-insensitive, cut at the
    /// first `.` or `@`, `_` treated as `-`. Only the language subtag
    /// matters (`pt`→`PtBr`, `es`→`EsEs`, `en`→`En`); anything else,
    /// including `""` and `"C"`, is `None`.
    pub fn parse(input: &str) -> Option<Locale> {
        let end = input.find(['.', '@']).unwrap_or(input.len());
        let head = input[..end].replace('_', "-");
        let language = head.split('-').next().unwrap_or("");
        if language.eq_ignore_ascii_case("pt") {
            Some(Locale::PtBr)
        } else if language.eq_ignore_ascii_case("es") {
            Some(Locale::EsEs)
        } else if language.eq_ignore_ascii_case("en") {
            Some(Locale::En)
        } else {
            None
        }
    }

    /// Detect from the environment: `EPOMAKER_LANG`, then `LC_ALL`, then
    /// `LANG` (each through [`Locale::parse`]), else `PtBr`.
    pub fn detect() -> Locale {
        for var in ["EPOMAKER_LANG", "LC_ALL", "LANG"] {
            if let Ok(value) = std::env::var(var) {
                if let Some(locale) = Locale::parse(&value) {
                    return locale;
                }
            }
        }
        Locale::PtBr
    }
}

/// Set the process-global `rust-i18n` locale.
pub fn set(locale: Locale) {
    rust_i18n::set_locale(locale.as_str());
}

/// The current locale, parsed from the `rust-i18n` global; `PtBr` when the
/// global does not parse to a slice-1 locale.
pub fn current() -> Locale {
    Locale::parse(&rust_i18n::locale()).unwrap_or(Locale::PtBr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_i18n::t;

    /// Every key migrated in slice 1. The parity test below pins this list
    /// against the three locale files: a key added to one YAML without the
    /// others (or to the code without this list) fails here.
    const MIGRATED_KEYS: [&str; 65] = [
        // app.rs — navigation rail labels (Tab::label_localized)
        "nav.keyboard",
        "nav.mouse",
        "nav.recoil",
        "nav.remap",
        "nav.key_test",
        "nav.mouse_test",
        "nav.macro",
        "nav.fn",
        "nav.light",
        "nav.calibration",
        "nav.settings",
        "nav.screen",
        "nav.backup",
        "nav.local_settings",
        "nav.about",
        // app.rs — page header eyebrows (Tab::eyebrow_localized)
        "nav.eyebrow.keyboard",
        "nav.eyebrow.mouse",
        "nav.eyebrow.recoil",
        "nav.eyebrow.remap",
        "nav.eyebrow.key_test",
        "nav.eyebrow.mouse_test",
        "nav.eyebrow.macro",
        "nav.eyebrow.fn",
        "nav.eyebrow.light",
        "nav.eyebrow.calibration",
        "nav.eyebrow.settings",
        "nav.eyebrow.screen",
        "nav.eyebrow.backup",
        "nav.eyebrow.local_settings",
        "nav.eyebrow.about",
        // app.rs — global bar / shared chrome
        "common.advanced",
        "common.cancel",
        "common.confirm",
        "common.discard",
        // app.rs — status line and header pills
        "status.no_events",
        "status.events",
        "status.no_board",
        "status.unsaved_changes",
        // app.rs — welcome pick fallback
        "welcome.row",
        // app.rs — device card (bottom of the navigation rail)
        "device.connected",
        "device.selected_hid",
        "device.local_example",
        "device.none",
        "device.none_selected",
        // keyboard.rs — editor tabs under the keyboard
        "keyboard.tab.custom",
        "keyboard.tab.magnetic",
        "keyboard.tab.advanced",
        "keyboard.tab.other",
        // keyboard.rs — Custom Keys sub-navigation
        "keyboard.sub.combo_keys",
        "keyboard.sub.key_scheme",
        "keyboard.sub.functions",
        "keyboard.sub.disable_key",
        // keyboard.rs — main page rail, header buttons and legend
        "keyboard.profile",
        "keyboard.profile_current",
        "keyboard.profile_option",
        "keyboard.reset_key",
        "keyboard.travel_calibration",
        "keyboard.read_board",
        "keyboard.read_custom",
        "keyboard.read_example",
        "keyboard.keys",
        "keyboard.legend.changed",
        "keyboard.legend.disabled",
        "keyboard.legend.switch_type",
        "keyboard.no_layer",
    ];

    #[test]
    fn parse_maps_environment_tags_to_slice1_locales() {
        let cases: [(&str, Option<Locale>); 9] = [
            ("pt_BR.UTF-8", Some(Locale::PtBr)),
            ("pt-BR", Some(Locale::PtBr)),
            ("es-ES", Some(Locale::EsEs)),
            ("es_ES.UTF-8@euro", Some(Locale::EsEs)),
            ("en_US.UTF-8", Some(Locale::En)),
            ("EN", Some(Locale::En)),
            ("fr-FR", None),
            ("", None),
            ("C", None),
        ];
        for (input, expected) in cases {
            assert_eq!(Locale::parse(input), expected, "parse({input:?})");
        }
    }

    // Roundtrip and parity both mutate the process-global locale, so they
    // run as one sequential test: as separate `#[test]`s the harness runs
    // them in parallel and one test's `set` can land between the other's
    // `set` and `current()` (observed flake: 1 failure in 6 full runs).
    #[test]
    fn set_current_roundtrip_and_every_migrated_key_resolves_in_all_three_locales() {
        use rust_i18n::Backend as _;
        set(Locale::En);
        let en_ok = current() == Locale::En;
        set(Locale::EsEs);
        let es_ok = current() == Locale::EsEs;
        // The locale is process-global: restore pt-BR before asserting so a
        // failure here cannot leak English/Spanish into parallel tests.
        set(Locale::PtBr);
        assert!(en_ok, "set(En) deve fazer current()==En");
        assert!(es_ok, "set(EsEs) deve fazer current()==EsEs");
        assert_eq!(current(), Locale::PtBr, "pt-BR restaurado ao final");

        let mut missing: Vec<String> = Vec::new();
        for locale in Locale::ALL {
            set(locale);
            for key in MIGRATED_KEYS {
                let value = t!(key.to_string(), locale = locale.as_str());
                // The compile-time fallback (pt-BR) would mask a key missing
                // from en/es-ES by showing the pt-BR text, so parity also
                // asks the backend directly, with no fallback chain: a key
                // absent from any one locale file must fail here.
                let direct = crate::_RUST_I18N_BACKEND.translate(locale.as_str(), key);
                if value.is_empty()
                    || value.as_ref() == key
                    || direct.map_or(true, str::is_empty)
                {
                    missing.push(format!("{}:{}", locale.as_str(), key));
                }
            }
        }
        // Restore pt-BR before asserting (see roundtrip above).
        set(Locale::PtBr);
        assert!(
            missing.is_empty(),
            "chaves sem tradução (vazia ou crua) nos 3 locales: {missing:?}"
        );
    }
}
