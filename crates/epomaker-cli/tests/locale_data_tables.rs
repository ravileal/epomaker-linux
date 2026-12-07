//! Parity of the `cli.<loc>.yml` fragments across all 17 locales (spec 30):
//! for every `Locale::ALL`, the flattened key set equals pt-BR's, values are
//! non-empty, and the `%{...}` placeholders per key match pt-BR's.
//!
//! The fragments are read from disk through `Locale::as_str` (one code path,
//! no parallel `include_str!` per locale) and cross-checked against the
//! compiled backend's locale listing, so a fragment the `rust-i18n` loader
//! drops at compile time fails here too. The parser below handles the three
//! shapes present in the fragments: bare `key: value`, quoted `"key": value`
//! (cs/fi/ro) and block scalars (`|`, `|2`, ...).

use epomaker_cli::i18n::Locale;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The `cli.data.*`/`cli.table.*` keys of spec 27 item 7, kept pinned
/// explicitly (they are also covered by the full flattened-set parity).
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

/// Parse one flat `cli.<loc>.yml` fragment into key -> raw value text.
fn parse_fragment(text: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut in_block = false;
    for line in text.lines() {
        let is_top_level = !line.is_empty() && !line.starts_with([' ', '\t']);
        if is_top_level {
            if let Some((raw_key, raw_value)) = split_top_level(line) {
                let key = unquote(raw_key);
                let value = raw_value.trim();
                in_block = value.starts_with('|') || value.starts_with('>');
                out.insert(key.clone(), value.to_string());
                current = Some(key);
                continue;
            }
        }
        if let Some(key) = &current {
            if in_block {
                // Block scalar content: indented or empty lines belong to it.
                if line.is_empty() || line.starts_with([' ', '\t']) {
                    out.get_mut(key)
                        .expect("current key inserted")
                        .push('\n');
                    out.get_mut(key)
                        .expect("current key inserted")
                        .push_str(line.trim());
                }
            } else if !line.trim().is_empty() {
                // Continuation of a multi-line plain/quoted scalar.
                out.get_mut(key)
                    .expect("current key inserted")
                    .push(' ');
                out.get_mut(key)
                    .expect("current key inserted")
                    .push_str(line.trim());
            }
        }
    }
    out.remove("_version");
    out
}

/// Split a top-level `key: value` line at its key colon, honouring a quoted
/// key (`"cli.foo": value`).
fn split_top_level(line: &str) -> Option<(&str, &str)> {
    if let Some(rest) = line.strip_prefix('"') {
        let end = rest.find('"')?;
        let after = &rest[end + 1..];
        let value = after.strip_prefix(':')?;
        return Some((&line[..end + 2], value));
    }
    let colon = line.find(':')?;
    Some((&line[..colon], &line[colon + 1..]))
}

fn unquote(key: &str) -> String {
    key.trim()
        .strip_prefix('"')
        .and_then(|k| k.strip_suffix('"'))
        .unwrap_or_else(|| key.trim())
        .to_string()
}

/// Sorted `%{name}` placeholders of a value (multiset: repeats count).
fn placeholders(value: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = value;
    while let Some(open) = rest.find("%{") {
        let after = &rest[open + 2..];
        match after.find('}') {
            Some(close) => {
                found.push(&after[..close]);
                rest = &after[close + 1..];
            }
            None => break,
        }
    }
    found.sort_unstable();
    found
}

fn fragment_path(locale: Locale) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("locales")
        .join(format!("cli.{}.yml", locale.as_str()))
}

fn read_fragment(locale: Locale) -> BTreeMap<String, String> {
    let path = fragment_path(locale);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("lendo {}: {e}", path.display()));
    parse_fragment(&text)
}

#[test]
fn backend_lists_all_seventeen_locales() {
    // Prime on a large-stack thread first (see `i18n::prime_backend`): the
    // backend initializer frame overflows this test thread's default stack.
    epomaker_cli::i18n::prime_backend();
    let mut listed = epomaker_cli::_rust_i18n_available_locales();
    listed.sort_unstable();
    let mut expected: Vec<&str> = Locale::ALL.iter().map(|l| l.as_str()).collect();
    expected.sort_unstable();
    assert_eq!(listed, expected, "locales que o backend compilou");
}

#[test]
fn every_locale_fragment_matches_pt_br_keys_and_placeholders() {
    let pt_br = read_fragment(Locale::PtBr);
    assert!(!pt_br.is_empty(), "fragmento pt-BR vazio");
    for key in NEW_KEYS {
        assert!(pt_br.contains_key(*key), "{key} ausente em cli.pt-BR.yml");
    }
    for locale in Locale::ALL {
        let fragment = read_fragment(locale);
        let missing: Vec<&String> = pt_br.keys().filter(|k| !fragment.contains_key(*k)).collect();
        let extra: Vec<&String> = fragment.keys().filter(|k| !pt_br.contains_key(*k)).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "cli.{}.yml: faltando {missing:?}, sobrando {extra:?}",
            locale.as_str()
        );
        let mut problems: Vec<String> = Vec::new();
        for (key, pt_value) in &pt_br {
            let value = &fragment[key];
            if value.trim().is_empty() || value == "|" || value.starts_with('|') {
                // The block marker itself is stripped by the parser's joins;
                // a value that is only the marker means an empty block.
                if value.trim().trim_start_matches('|').trim().is_empty()
                    && placeholders(value).is_empty()
                {
                    problems.push(format!("{key}: valor vazio"));
                    continue;
                }
            }
            if placeholders(pt_value) != placeholders(value) {
                problems.push(format!(
                    "{key}: placeholders pt-BR {:?} != {:?}",
                    placeholders(pt_value),
                    placeholders(value)
                ));
            }
        }
        assert!(
            problems.is_empty(),
            "cli.{}.yml: {} problema(s): {problems:?}",
            locale.as_str(),
            problems.len()
        );
    }
}
