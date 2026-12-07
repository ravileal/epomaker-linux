//! The `cli.data.*`/`cli.table.*` keys of spec 27 item 7 exist in all three
//! locale fragments. The call sites themselves are exercised under
//! `EPOMAKER_LANG=pt-BR` by the spawn helpers of the sibling integration
//! suites and by the bin unit tests (the pt-BR fallback), so this file pins
//! fragment parity for the new keys.

use epomaker_cli::i18n::{Locale, set};

const NEW_KEYS: &[&str] = &[
    "cli.data.unknown",
    "cli.table.field",
    "cli.table.value",
    "cli.table.origin",
    "cli.table.write",
    "cli.table.key",
    "cli.table.before",
    "cli.table.after",
];

#[test]
fn every_new_data_and_table_key_exists_in_all_three_locales() {
    set(Locale::PtBr);
    for (name, text) in [
        ("pt-BR", include_str!("../locales/cli.pt-BR.yml")),
        ("en", include_str!("../locales/cli.en.yml")),
        ("es-ES", include_str!("../locales/cli.es-ES.yml")),
    ] {
        for key in NEW_KEYS {
            assert!(
                text.lines().any(|line| line.starts_with(&format!("{key}:"))),
                "{key} ausente em cli.{name}.yml"
            );
        }
    }
}
