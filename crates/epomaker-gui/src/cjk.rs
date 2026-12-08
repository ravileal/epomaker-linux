//! Vendor text with Chinese characters, and what the window is allowed to draw.
//!
//! The interface is PT-BR. The supplier's Chinese is reference material: it
//! names a switch, a preset or a menu route, and the catalogue keeps it as data.
//! What it can never do is reach the screen as a missing glyph — the embedded
//! face is a Latin subset of Source Han Sans (80 KB, no Han codepoints), so a
//! drawn `行程设置` is a row of `□`.
//!
//! Two outlets, and the second one is what makes the first safe:
//!
//! * [`install_fallback`] reads a CJK face from the machine (`fc-match`, then
//!   the usual font directories) and appends it as a *fallback* behind the
//!   embedded face. No crate is added: the bytes go straight into a
//!   [`FontData`], exactly like the embedded ones. When it finds a face, the
//!   reference text renders as Chinese.
//! * [`text`] is the sanitizer every drawn string goes through. When no
//!   fallback was installed it strips the CJK runs and repairs the punctuation
//!   left behind (`Loop (循环)` → `Loop`, `行程设置 · Travel` → `Travel`), so
//!   the screen shows the PT/EN name instead of a box. Empty is a legal result:
//!   the callers that show a name only in Chinese fall back to their own
//!   declaration.
//!
//! So a machine without Noto/WenQuanYi degrades to PT/EN — never to tofu — and
//! the regression test in this module pins that: it scans every `.rs` in this
//! crate for a CJK literal that can be drawn, and it renders every data table
//! that reaches a label through the sanitizer with the fallback OFF.

use egui::{FontData, FontDefinitions, FontFamily};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Name the fallback is registered under, when one is found.
pub const FALLBACK_FONT: &str = "cjk-fallback";

/// Set by [`install_fallback`]: `true` only when a CJK face was actually
/// registered in the [`FontDefinitions`]. Defaults to `false`, so a process that
/// never installed fonts (tests, CLI-style use) never draws CJK.
static FALLBACK_LOADED: AtomicBool = AtomicBool::new(false);

/// Was a CJK fallback face registered? False means drawn text is sanitized.
pub fn available() -> bool {
    FALLBACK_LOADED.load(Ordering::Relaxed)
}

/// Is this a character from a CJK block — Han, kana, hangul, CJK punctuation or
/// a fullwidth form? Those are the codepoints the embedded subset lacks.
pub fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x11FF        // hangul jamo
        | 0x2E80..=0x2FDF      // radicals
        | 0x3000..=0x303F      // CJK punctuation (。、「」、ideographic space)
        | 0x3040..=0x30FF      // hiragana + katakana
        | 0x3100..=0x312F      // bopomofo
        | 0x3130..=0x318F      // hangul compatibility jamo
        | 0x31C0..=0x31EF      // strokes
        | 0x3200..=0x4DBF      // enclosed CJK + extension A
        | 0x4E00..=0x9FFF      // unified ideographs
        | 0xA960..=0xA97F      // hangul jamo extended-A
        | 0xAC00..=0xD7AF      // hangul syllables
        | 0xF900..=0xFAFF      // compatibility ideographs
        | 0xFE30..=0xFE4F      // vertical forms
        | 0xFF00..=0xFFEF      // halfwidth and fullwidth forms
        | 0x1F200..=0x1F2FF    // enclosed ideographic supplement
        | 0x20000..=0x2FA1F    // extensions B–F
    )
}

/// Does the string carry any CJK codepoint?
pub fn has_cjk(text: &str) -> bool {
    text.chars().any(is_cjk)
}

/// The string as the window may draw it. With a fallback face installed the
/// text is returned untouched (the Han glyphs render); without one the CJK runs
/// are stripped, because a box is not a label.
pub fn text(text: &str) -> String {
    render(text, available())
}

/// The sanitizer without the process-wide flag, so a test states the machine
/// it is testing (`fallback = false` is the machine with no CJK face).
pub fn render(text: &str, fallback: bool) -> String {
    if fallback || !has_cjk(text) {
        return text.to_string();
    }
    strip(&text.to_string())
}

/// A parenthetical vendor reference: ` (循环)` when the fallback is installed,
/// empty otherwise. Callers write `format!("{} (en){}", row.en, cjk::vendor(cn))`,
/// so the Chinese appears only where it can be drawn.
pub fn vendor(vendor: &str) -> String {
    vendor_with(vendor, available())
}

/// [`vendor`] with the fallback stated, for the test that pins the machine
/// without a CJK face.
pub fn vendor_with(vendor: &str, fallback: bool) -> String {
    if fallback && has_cjk(vendor) {
        format!(" ({vendor})")
    } else {
        String::new()
    }
}

/// Strip every CJK run and repair what the removal leaves behind.
///
/// The repair list is what keeps the result readable instead of merely
/// CJK-free: empty brackets go, separators that lost a side go, a lone
/// parenthetical is unwrapped, and spaces left before punctuation are closed.
fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        // A space, not nothing: `磁玉pro` must not become `pro` glued to the
        // word before it, and the collapse below turns runs into one space.
        out.push(if is_cjk(c) { ' ' } else { c });
    }
    clean(&out)
}

fn clean(input: &str) -> String {
    // 1. One space per run, no leading/trailing space.
    let mut s = String::with_capacity(input.len());
    let mut last_space = false;
    for c in input.chars() {
        if c.is_whitespace() {
            if !last_space && !s.is_empty() {
                s.push(' ');
            }
            last_space = true;
        } else {
            s.push(c);
            last_space = false;
        }
    }
    while s.ends_with(' ') {
        s.pop();
    }

    // 2. Empty bracket pairs, and separators that lost their other side.
    loop {
        let before = s.clone();
        for pair in ["()", "[]", "{}", "( )", "[ ]"] {
            s = s.replace(pair, "");
        }
        // `( / ` and `/ )` — a slash whose partner was CJK.
        s = s.replace("( / ", "( ");
        s = s.replace(" / )", " )");
        s = s.replace("(, ", "(");
        // Parentheses close up: `Press ( Press to Play)` keeps a gap where the
        // Chinese was, and a gap inside brackets looks like a stutter.
        s = s.replace("( ", "(");
        s = s.replace(" )", ")");
        s = s.replace(" · ()", "");
        s = s.replace("()", "");
        s = s.replace("  ", " ");
        if s == before {
            break;
        }
    }

    // 3. Space before punctuation (the CJK chunk usually sat in front of it).
    let mut s2 = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' {
            let next = chars.get(i + 1).copied();
            if matches!(next, Some('.' | ',' | ';' | ':' | '!' | '?' | '…' | ')')) {
                continue;
            }
        }
        s2.push(c);
    }
    s = s2;

    // 4. Separators orphaned at the edges.
    let trim_set = ['·', '/', '-', '—', ',', ':', '(', ')', '[', ']'];
    loop {
        let t = s.trim();
        let start = t.chars().next();
        let mut next = t.to_string();
        if let Some(c) = start {
            if trim_set.contains(&c) && c != '(' {
                next = t[c.len_utf8()..].trim_start().to_string();
            }
        }
        if let Some(c) = next.chars().last() {
            if trim_set.contains(&c) && c != ')' {
                next.truncate(next.len() - c.len_utf8());
                next = next.trim_end().to_string();
            }
        }
        if next == s {
            break;
        }
        s = next;
        if s.is_empty() {
            break;
        }
    }

    // 5. A result that is only a parenthetical is just the inside.
    if s.starts_with('(') && s.ends_with(')') {
        let inner = &s[1..s.len() - 1];
        if !inner.contains('(') && !inner.contains(')') {
            s = inner.trim().to_string();
        }
    }

    s.trim().to_string()
}

/// Candidate faces, best first. The names are the ones Linux distributions ship
/// a Han-coverage face under; the first that exists is used.
fn candidate_paths() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();

    // fontconfig knows which face this machine considers the sans for CJK
    // languages; ask it per language so ja/ko/zh all get a chance.
    for lang in ["zh-cn", "ja", "ko", "zh-tw"] {
        if let Ok(output) = std::process::Command::new("fc-match")
            .args(["-f", "%{file}", &format!("sans-serif:lang={lang}")])
            .output()
        {
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path.is_empty() {
                    out.push(PathBuf::from(path));
                }
            }
        }
    }

    const NAMES: [&str; 15] = [
        "NotoSansCJK-Regular.ttc",
        "NotoSansCJKjp-Regular.otf",
        "NotoSansCJKkr-Regular.otf",
        "NotoSansCJKsc-Regular.otf",
        "NotoSansCJKtc-Regular.otf",
        "NotoSansJP-Regular.otf",
        "NotoSansKR-Regular.otf",
        "NotoSansSC-Regular.otf",
        "NotoSansTC-Regular.otf",
        "SourceHanSansSC-Regular.otf",
        "wqy-zenhei.ttc",
        "wqy-microhei.ttc",
        "DroidSansFallbackFull.ttf",
        "DroidSansFallback.ttf",
        "unifont.otf",
    ];
    const ROOTS: [&str; 5] = [
        "/usr/share/fonts",
        "/usr/local/share/fonts",
        "/run/current-system/sw/share/fonts",
        "/usr/share/fonts/opentype",
        "/usr/share/fonts/truetype",
    ];
    for root in ROOTS {
        for name in NAMES {
            let direct = Path::new(root).join(name);
            if direct.is_file() {
                out.push(direct);
            }
        }
    }
    // Anything else with a CJK-ish file name, at most two levels deep: mirrors
    // the directory layout without walking the whole tree.
    let needles = [
        "notosanscjk",
        "notosanssc",
        "sourcehansanssc",
        "wqy-zenhei",
        "wqy-microhei",
        "droidsansfallback",
    ];
    for root in ["/usr/share/fonts", "/usr/local/share/fonts"] {
        collect_named(Path::new(root), &needles, 2, &mut out);
    }
    out.dedup();
    out
}

fn collect_named(dir: &Path, needles: &[&str], depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_named(&path, needles, depth - 1, out);
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_font = name.ends_with(".ttf") || name.ends_with(".otf") || name.ends_with(".ttc");
        if is_font && needles.iter().any(|needle| name.contains(needle)) {
            out.push(path);
        }
    }
}

/// Append a CJK face behind the embedded ones, for every family the theme uses.
///
/// Returns `true` when a face was registered — the caller does not need the
/// answer, but the test does. Appending (never prepending) keeps the app's own
/// face in charge of Latin, punctuation and the symbols it carries; the
/// fallback only covers what would otherwise be a box.
pub fn install_fallback(fonts: &mut FontDefinitions) -> bool {
    // `EPOMAKER_GUI_NO_CJK_FONT=1` is the machine without a CJK face, on this
    // machine: it lets a screenshot show the degraded (PT/EN only) interface
    // without uninstalling anything.
    let loaded = if std::env::var_os("EPOMAKER_GUI_NO_CJK_FONT").is_some() {
        false
    } else {
        install_from(fonts, &candidate_paths())
    };
    FALLBACK_LOADED.store(loaded, Ordering::Relaxed);
    loaded
}

/// The path list is an argument so the test can state it: an empty list must
/// leave the families untouched and report `false`. Pure — the process-wide
/// flag is set by [`install_fallback`], so a test never changes what another
/// test's drawing code sees.
pub fn install_from(fonts: &mut FontDefinitions, paths: &[PathBuf]) -> bool {
    let mut loaded = false;
    let mut seen: Vec<PathBuf> = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        if seen.iter().any(|p| p == path) {
            continue;
        }
        seen.push(path.clone());
        // A bundled collection (.ttc) needs a face index; 0 is the documented
        // "when in doubt" and every Han face in the flavours we ship has the
        // same unified glyph set, so index 0 always has the ideographs.
        let bytes = match std::fs::read(path) {
            Ok(bytes) if bytes.len() > 1024 => bytes,
            _ => continue,
        };
        let index = if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("ttc"))
            .unwrap_or(false)
        {
            0
        } else {
            0
        };
        let name = if i == 0 { FALLBACK_FONT.to_owned() } else { format!("{FALLBACK_FONT}-{i}") };
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        fonts.font_data.insert(name.clone(), data.into());
        for family in [
            FontFamily::Proportional,
            FontFamily::Monospace,
            FontFamily::Name("Source Han Sans SC Medium".into()),
        ] {
            let list = fonts.families.entry(family).or_default();
            if !list.iter().any(|n| n == &name) {
                list.push(name.clone());
            }
        }
        loaded = true;
        // Keep at most 3 distinct fallback faces (e.g. one per CJK region).
        if seen.len() >= 3 {
            break;
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawable(s: &str) -> String {
        render(s, false)
    }

    #[test]
    fn mixed_text_keeps_the_latin_name_and_drops_the_chinese() {
        assert_eq!(drawable("Loop (循环)"), "Loop");
        assert_eq!(drawable("Auto (自动)"), "Auto");
        assert_eq!(drawable("行程设置 · Travel"), "Travel");
        assert_eq!(drawable("行程 (Travel)"), "Travel");
        assert_eq!(drawable("Press / touch_repeat (按下)"), "Press / touch_repeat");
        assert_eq!(drawable("Press (按下 / Press to Play)"), "Press (Press to Play)");
        assert_eq!(drawable("Macro por botão (键方案)"), "Macro por botão");
        assert_eq!(drawable("Ponteiro (指针设置)…"), "Ponteiro…");
        assert_eq!(drawable("16 slots (枪械1..16)"), "16 slots (1..16)");
        assert_eq!(
            drawable("新手配置 (Beginner Configuration)"),
            "Beginner Configuration"
        );
        assert_eq!(drawable("Níveis (档位), não milímetros"), "Níveis, não milímetros");
    }

    #[test]
    fn chinese_only_text_degrades_to_empty_not_to_boxes() {
        assert_eq!(drawable("执行失败"), "");
        assert_eq!(drawable("提示"), "");
        assert_eq!(drawable("  警告  "), "");
        assert!(!has_cjk(&drawable("灯光设置")));
    }

    #[test]
    fn plain_text_is_untouched() {
        for text in ["Travel", "Chaves Magnéticas", "0x07 SET_LEDPARAM", "ação", "—"] {
            assert_eq!(drawable(text), text);
            assert_eq!(render(text, true), text);
        }
    }

    #[test]
    fn with_the_fallback_the_original_is_kept() {
        assert_eq!(render("Loop (循环)", true), "Loop (循环)");
        assert_eq!(render("行程设置 · Travel", true), "行程设置 · Travel");
    }

    #[test]
    fn sanitizer_is_idempotent() {
        for text in ["Loop (循环)", "行程设置 · Travel", "执行失败", "a (b) 中 c"] {
            let once = drawable(text);
            assert_eq!(drawable(&once), once, "{text:?} -> {once:?}");
        }
    }

    #[test]
    fn an_empty_path_list_installs_nothing_and_reports_it() {
        let mut fonts = FontDefinitions::default();
        let before = fonts.families.clone();
        assert!(!install_from(&mut fonts, &[]));
        assert!(!fonts.font_data.keys().any(|k| k == FALLBACK_FONT));
        assert_eq!(fonts.families, before);
    }

    #[test]
    fn a_readable_font_file_is_registered_behind_the_embedded_faces() {
        // The machine's own CJK face, when it has one. Without one the path
        // list is empty and the assertion below documents the sane default:
        // nothing registered, so text is sanitized.
        let paths = candidate_paths();
        let mut fonts = FontDefinitions::default();
        let loaded = install_from(&mut fonts, &paths);
        if loaded {
            let proportional = &fonts.families[&FontFamily::Proportional];
            // Up to three faces are loaded, named `cjk-fallback`,
            // `cjk-fallback-1`, ... — the suffix is a count, not a different
            // family. They must form a tail behind the app's own face.
            let last = proportional.last().map(String::as_str);
            assert!(
                matches!(last, Some(name) if name.starts_with(FALLBACK_FONT)),
                "fallback goes behind the app face, never in front of it: {proportional:?}"
            );
            let first_fallback = proportional
                .iter()
                .position(|name| name.starts_with(FALLBACK_FONT))
                .expect("a loaded fallback is in the family list");
            assert!(first_fallback > 0, "the app face comes first: {proportional:?}");
            assert!(
                proportional[first_fallback..]
                    .iter()
                    .all(|name| name.starts_with(FALLBACK_FONT)),
                "fallbacks stay together behind the app face: {proportional:?}"
            );
            assert!(fonts.font_data.contains_key(FALLBACK_FONT));
        } else {
            assert!(!fonts.font_data.contains_key(FALLBACK_FONT));
        }
    }

    // ------------------------------------------------------------- data
    //
    // Literals are only half the surface: the catalogue, the registry and the
    // preset tables feed labels from data. Each test below renders the very
    // formatter the widget calls, with the fallback OFF, and refuses CJK — so a
    // machine without a CJK face cannot draw a box, whatever the data says.

    fn refuses(label: &str) {
        assert!(!has_cjk(label), "CJK would be drawn: {label:?}");
        assert!(!label.contains('\u{ff0b}'), "fullwidth plus: {label:?}");
    }

    #[test]
    fn the_switch_catalogue_browser_draws_no_cjk() {
        for entry in crate::switch_catalog::SWITCHES.iter() {
            refuses(&crate::switch_catalog::display_line_with(entry, false));
        }
    }

    #[test]
    fn every_legend_line_for_a_catalogue_name_draws_no_cjk() {
        for entry in crate::switch_catalog::SWITCHES.iter() {
            let Some(cn) = entry.name_cn else { continue };
            for kind in crate::switch_type::SwitchKind::ALL {
                refuses(&crate::switch_type::legend_label_for_with(Some(cn), kind, false));
            }
        }
    }

    #[test]
    fn every_switch_type_the_registry_publishes_draws_no_cjk() {
        let registry = epomaker_registry::Registry::embedded();
        let mut seen = 0;
        for record in registry.capabilities() {
            let Some(hot_swap) = record.hot_swap.value.as_ref() else {
                continue;
            };
            for name in &hot_swap.switch_types {
                seen += 1;
                let row = crate::switch_catalog::DeclaredSwitch {
                    declared: name.clone(),
                    catalog_name: crate::switch_catalog::catalog_name_for_cn(name),
                    manufacturer: None,
                    in_catalog: crate::switch_catalog::catalog_name_for_cn(name).is_some(),
                };
                refuses(&crate::switch_catalog::declared_line_with(&row, false));
                refuses(&crate::switch_type::legend_label_for_with(
                    Some(name),
                    crate::switch_type::classify(name),
                    false,
                ));
            }
        }
        assert!(seen > 0, "o registro não publica switchTypes");
    }

    #[test]
    fn the_calibration_presets_draw_no_cjk() {
        for preset in crate::calibration_page::SENSITIVITY_PRESETS {
            let line = preset.display_vendor_name(false);
            refuses(&line);
            assert!(!line.is_empty(), "sem fonte CJK o preset mostra o nome EN");
            assert!(
                preset.vendor_name.contains(line.as_str()),
                "o nome desenhado é o EN do próprio fornecedor: {line}"
            );
        }
    }

    #[test]
    fn the_magnetic_status_rows_draw_no_cjk() {
        for row in crate::magnetic_status::CATALOGUE {
            let line = format!("{}{}", row.vendor, vendor_with(row.vendor_cn, false));
            refuses(&line);
            assert_eq!(line, row.vendor, "a linha é o rótulo EN do fornecedor");
        }
    }

    #[test]
    fn the_absence_reasons_and_language_names_draw_no_cjk() {
        for absent in crate::screen::ABSENT_FEATURES {
            refuses(absent.reason);
        }
        for language in [
            crate::screen::ScreenLanguage::Chinese,
            crate::screen::ScreenLanguage::English,
            crate::screen::ScreenLanguage::Japanese,
        ] {
            refuses(crate::screen::language_label(language));
        }
    }

    #[test]
    fn the_macro_modes_and_editor_tabs_draw_no_cjk() {
        for mode in crate::macro_page::PLAYBACK_MODES {
            refuses(crate::macro_page::playback_label(mode));
        }
        for tab in crate::keyboard::EditorTab::ALL {
            refuses(tab.label());
        }
        for section in crate::remap_page::RemapSection::ALL {
            refuses(section.label());
        }
    }

    // ---------------------------------------------------------------- scan
    //
    // The scan refuses a CJK string literal that can be drawn: outside comments,
    // outside `#[cfg(test)]` modules, and not passed to `cjk::`. Files whose CJK
    // is data (the vendor's own name tables) are listed with the count the file
    // is allowed to carry, so adding a new literal to one of them fails here and
    // forces the decision: data, or drawn text?

    /// `(file, allowed literals)`: `None` means "data only, no count" — the file
    /// is a name table with no drawing code at all.
    const DATA_FILES: &[(&str, Option<usize>)] = &[
        ("switch_catalog.rs", None),
        ("switch_type.rs", Some(2)),
        ("magnetic_status.rs", Some(3)),
        ("remap_page.rs", Some(5)),
        ("screen.rs", Some(3)),
        ("screen_canvas.rs", Some(2)),
        ("calibration_page.rs", Some(3)),
        ("light_page.rs", Some(21)),
        // The three endonyms of the language selector (日本語/简体中文/한국어)
        // are data returned by Locale::endonym() and fed to the picker, never
        // text drawn directly by i18n.rs. Pin the count so a fourth literal
        // has to justify itself here.
        ("i18n.rs", Some(3)),
        // The vendor route names (指针设置/性能设置) live in the resolver the
        // route tests drive; the page itself navigates by `MouseCard`, so the
        // file draws no CJK of its own.
        ("mouse_guide.rs", Some(0)),
        ("mouse_diagram.rs", Some(1)),
    ];

    fn source_files() -> Vec<(String, String)> {
        fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let name = path.file_name().unwrap().to_string_lossy().to_string();
                    if name == "cjk.rs" {
                        continue;
                    }
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        out.push((name, text));
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut out);
        out
    }

    /// Every CJK string literal outside comments and test modules, with its
    /// line number and whether the line hands it to `cjk::`.
    fn literals(source: &str) -> Vec<(usize, String, bool)> {
        let chars: Vec<char> = source.chars().collect();
        let mut out = Vec::new();
        let mut i = 0usize;
        let mut line = 1usize;
        let mut depth = 0usize;
        let mut test_depth: Option<usize> = None;
        let mut pending_test = false;
        let line_text = |line: usize| -> String {
            source
                .lines()
                .nth(line.saturating_sub(1))
                .unwrap_or_default()
                .to_string()
        };
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            if c == '\n' {
                line += 1;
                i += 1;
                continue;
            }
            if c == '/' && next == Some('/') {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            if c == '/' && next == Some('*') {
                i += 2;
                let mut level = 1;
                while i < chars.len() && level > 0 {
                    if chars[i] == '\n' {
                        line += 1;
                    } else if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                        level += 1;
                        i += 1;
                    } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                        level -= 1;
                        i += 1;
                    }
                    i += 1;
                }
                continue;
            }
            if c == '#' && next == Some('[') {
                // Attribute: `#[cfg(test)]` marks the module that follows. The
                // scan skips to the closing bracket, counting the newlines it
                // walks over so line numbers stay true.
                let mut j = i + 2;
                let mut text = String::new();
                while j < chars.len() && chars[j] != ']' {
                    if chars[j] == '\n' {
                        line += 1;
                    }
                    text.push(chars[j]);
                    j += 1;
                }
                if text.replace([' ', '\n', '\t'], "") == "cfg(test)" {
                    pending_test = true;
                }
                i = j + 1;
                continue;
            }
            if c == '"' {
                let start_line = line;
                i += 1;
                let mut literal = String::new();
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\\' {
                        // A line continuation is backslash + newline: the
                        // escaped character may itself be the line break, so
                        // count it or every following line number drifts.
                        if let Some(escaped) = chars.get(i + 1) {
                            if *escaped == '\n' {
                                line += 1;
                            }
                            literal.push(*escaped);
                        }
                        i += 2;
                        continue;
                    }
                    if ch == '\n' {
                        line += 1;
                    }
                    if ch == '"' {
                        break;
                    }
                    literal.push(ch);
                    i += 1;
                }
                i += 1;
                let in_test = test_depth.is_some();
                if !in_test && has_cjk(&literal) {
                    let text = line_text(start_line);
                    out.push((start_line, literal, text.contains("cjk::")));
                }
                continue;
            }
            if c == '{' {
                depth += 1;
                if pending_test {
                    test_depth = Some(depth);
                    pending_test = false;
                }
                i += 1;
                continue;
            }
            if c == '}' {
                if let Some(d) = test_depth {
                    if depth <= d {
                        test_depth = None;
                    }
                }
                depth = depth.saturating_sub(1);
                i += 1;
                continue;
            }
            i += 1;
        }
        out
    }

    #[test]
    fn no_drawable_literal_carries_cjk() {
        let mut violations = Vec::new();
        for (file, source) in source_files() {
            let allowed = DATA_FILES.iter().find(|(name, _)| *name == file);
            if let Some((_, None)) = allowed {
                // A count-less entry vouches for a file that draws nothing:
                // its CJK can then only ever be data.
                assert!(
                    !source.contains("ui.label") && !source.contains("RichText::new"),
                    "{file}: allowlisted without a count, so it must not draw"
                );
            }
            let found = literals(&source);
            let (cjk_only, wrapped): (Vec<_>, Vec<_>) =
                found.iter().partition(|(_, _, cjk)| !*cjk);
            if let Some((_, Some(count))) = allowed {
                assert_eq!(
                    cjk_only.len(),
                    *count,
                    "{file}: vendor-name literals changed count — is the new one data or drawn?"
                );
            } else if allowed.is_none() {
                for (line, literal, _) in &cjk_only {
                    violations.push(format!("{file}:{line}: {literal:?}"));
                }
            }
            // Even allowlisted files must not glue CJK to a drawing call.
            for (line, literal, _) in cjk_only.iter().chain(wrapped.iter()) {
                let text = source
                    .lines()
                    .nth(line.saturating_sub(1))
                    .unwrap_or_default();
                for marker in ["ui.label", "RichText::new", "format!(", ".button("] {
                    assert!(
                        !text.contains(marker) || text.contains("cjk::"),
                        "{file}:{line}: {literal:?} is drawn through {marker} without cjk::"
                    );
                }
            }
        }
        assert!(violations.is_empty(), "drawn CJK without a fallback: {violations:#?}");
    }

    #[test]
    fn the_score_is_measured_and_not_declared() {
        // Files named in the allowlist must still carry their data, or the list
        // is stale and the scan above is guarding nothing.
        let files = source_files();
        for (name, _) in DATA_FILES {
            let source = files
                .iter()
                .find(|(file, _)| file == name)
                .map(|(_, source)| source)
                .unwrap_or_else(|| panic!("{name} disappeared from src/"));
            assert!(
                has_cjk(source),
                "{name} carries no CJK any more: drop it from DATA_FILES"
            );
        }
    }
}
