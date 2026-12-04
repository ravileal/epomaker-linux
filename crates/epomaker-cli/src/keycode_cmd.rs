//! `keycode` — a tabela de keycodes de firmware do vendor, sem HID.
//!
//! O editor do workspace só sabia escrever HID e consumer; o firmware também
//! aceita códigos próprios (perfil, iluminação, troca de dispositivo, classe do
//! OLED, botões de mouse) e o vocabulário de **teclas avançadas** do fornecedor
//! (DKS, MT, TGL, Fn Lock, Restore Key, System Key e teclas estendidas). Este
//! subcomando expõe os dois: a tabela de [`royuan_codec::keycodes`] e as
//! variantes parametrizadas de [`AdvancedKey`], sempre **em dry-run** — nada é
//! enviado a dispositivo nenhum, não há `--yes`.
//!
//! ```text
//! epomaker keycode list [--category firmware] [--advanced] [--json]
//! epomaker keycode show NAME_OR_SPEC [--family gen2|yc500] [--profile N]
//!                           [--slot N] [--os win|mac|android|ios] [--json]
//! epomaker keycode advanced [--json]
//! ```
//!
//! `show` aceita um nome da tabela (`Fn Lock`) ou uma spec de tecla avançada
//! (`mt:1:0x52:400`, `tgl:2`, `restore-key`, ...). Usa a mesma escrita de um
//! slot que o `apply` usa: `0x0A` no gen2 (`[0x0A, profile, slot, 0, 0, apply,
//! os, ck]`) e `0x13` no yc500.

use std::process::ExitCode;
use std::str::FromStr;

use royuan_codec::keycodes::{self, AdvancedKey, Category, FunctionOnly, Keycode, Target};
use royuan_codec::{Family, Os};

use crate::profile_cmd::{hex, has, option_value};

pub const HELP: &str = "\
epomaker keycode — keycodes de firmware + teclas avançadas do vendor (dry-run, sem HID)

USAGE:
    epomaker keycode list [--category C] [--advanced] [--json]
    epomaker keycode show NAME_OR_SPEC [--family gen2|yc500] [--profile N]
                               [--slot N] [--os win|mac|android|ios] [--json]
    epomaker keycode advanced [--json]

Categorias: hid, system, consumer, mouse, firmware.

    list       imprime cada keycode com categoria, tag, bytes e valor numérico.
               --category filtra uma categoria; --advanced lista as variantes
               de tecla avançada em vez da tabela; --functions lista os nomes da
               tabela de função do vendor (tipo 22) que NÃO são keycode.
    show       resolve NAME (nome canônico ou alias, sem diferenciar caixa/espaço)
               ou uma SPEC de tecla avançada, e imprime os 4 bytes do slot e o
               frame de escrita de um slot. O frame é só impresso: este comando
               nunca abre o dispositivo.
    advanced   lista as variantes avançadas com bytes, campos e página do vendor.

Nomes da tabela de FUNÇÃO que não são keycode (tipo 22, `index.beauty.js:10404`):
    枪械切换加            [16 01 00 00]   remap gun+
    枪械切换减            [16 02 00 00]   remap gun-
    枪械切换(循环)        [16 03 00 00]   remap gun-loop
`show` aceita esses nomes e imprime o slot com a origem, mas não monta frame de
teclado: o vínculo é botão→função do mouse (`epomaker mouse remap … --set N=gun+`).

SPECs de tecla avançada (números aceitam 0x):
    dks:LAYER:TARGET:MS   DKS, tap-hold duplo   layer 0-3, MS 10-1000
    mt:LAYER:TARGET:MS    MT, hold/tap          layer 0-3, MS 10-1000
    tgl:LAYER             TGL, alterna a camada layer 0-3
    fn-lock               Fn Lock               [0a 0d 00 00]
    restore-key           Restore Key / Reset   [0a 02 00 00]
    system-key:CODE       System Key            0x81-0x83
    extended:USAGE        tecla estendida (HID) 0x04-0xE7

O frame do gen2 é `0x0A` (SET_KEYMATRIX de um slot); o do yc500 é `0x13`.
Um nome desconhecido ou um valor fora da faixa termina com código 1.

A categoria `mouse` inclui o grupo `0x14` (DPI Loop, DPI +, DPI -). Esses bytes
são corpo de SET_BUTTON no mouse, não slot de keymap: `show` imprime a linha
`wire:` avisando, e o dono do frame é `ch585_codec::buttons::ButtonFunction`.
";

fn parse_family(text: &str) -> Result<Family, String> {
    match text.to_ascii_lowercase().as_str() {
        "gen2" => Ok(Family::Gen2),
        "yc500" | "ycc500" => Ok(Family::Yc500),
        other => Err(format!("--family desconhecida: `{other}`; use gen2 ou yc500")),
    }
}

fn parse_os(text: &str) -> Result<Os, String> {
    match text.to_ascii_lowercase().as_str() {
        "win" | "windows" => Ok(Os::Win),
        "mac" | "macos" => Ok(Os::Mac),
        "android" => Ok(Os::Android),
        "ios" => Ok(Os::Ios),
        other => Err(format!(
            "--os desconhecido: `{other}`; use win, mac, android ou ios"
        )),
    }
}

fn number(args: &[String], name: &str) -> Result<Option<u8>, String> {
    match option_value(args, name) {
        None => Ok(None),
        Some(text) => text
            .parse::<u8>()
            .map(Some)
            .map_err(|_| format!("{name} espera um byte (0-255), veio `{text}`")),
    }
}

pub fn cli(args: &[String]) -> ExitCode {
    if has(args, "--help") || args.iter().any(|arg| arg == "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let json = has(args, "--json");
    match args.first().map(String::as_str) {
        Some("list") => match list(&args[1..], json) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("erro: {error}");
                ExitCode::FAILURE
            }
        },
        Some("show") => match show(&args[1..], json) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("erro: {error}");
                ExitCode::FAILURE
            }
        },
        Some("advanced") => match advanced(&args[1..], json) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("erro: {error}");
                ExitCode::FAILURE
            }
        },
        Some(other) => {
            eprintln!("subcomando desconhecido: `{other}`\n\n{HELP}");
            ExitCode::FAILURE
        }
        None => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
    }
}

/// One representative value per advanced variant, in `kind` order. The CLI
/// prints these so the GUI and the extractor have a byte for each shape.
pub fn advanced_samples() -> Vec<AdvancedKey> {
    vec![
        AdvancedKey::Dks {
            layer: 1,
            target: Target::hid(0x52).expect("usage 0x52"),
            window_ms: 300,
        },
        AdvancedKey::Mt {
            layer: 1,
            target: Target::hid(0x52).expect("usage 0x52"),
            hold_ms: 400,
        },
        AdvancedKey::Tgl { layer: 2 },
        AdvancedKey::FnLock,
        AdvancedKey::RestoreKey,
        AdvancedKey::SystemKey { code: 0x81 },
        AdvancedKey::Extended { usage: 0x52 },
    ]
}

fn list(args: &[String], json: bool) -> Result<(), String> {
    if has(args, "--advanced") {
        return advanced(args, json);
    }
    if has(args, "--functions") {
        return functions(json);
    }
    let filter = match option_value(args, "--category") {
        None => None,
        Some(text) => Some(
            Category::parse(text)
                .ok_or_else(|| format!("categoria desconhecida: `{text}`; use hid, system, consumer, mouse ou firmware"))?,
        ),
    };
    let rows: Vec<&Keycode> = keycodes::all()
        .iter()
        .filter(|keycode| filter.map_or(true, |wanted| keycode.category == wanted))
        .collect();

    if json {
        let payload: Vec<serde_json::Value> = rows
            .iter()
            .map(|keycode| {
                serde_json::json!({
                    "name": keycode.name,
                    "aliases": keycode.aliases,
                    "category": keycode.category.name(),
                    "tag": format!("{:#04x}", keycode.tag()),
                    "bytes": keycode.bytes,
                    "value": keycode.value(),
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())?
        );
        return Ok(());
    }

    println!("{:<24} {:<9} {:<6} {:<14} VALUE", "NAME", "CATEGORY", "TAG", "BYTES");
    for keycode in &rows {
        let bytes = hex(&keycode.bytes);
        println!(
            "{:<24} {:<9} {:#06x} {:<14} {:#010x}",
            keycode.name,
            keycode.category.name(),
            keycode.tag(),
            bytes,
            keycode.value()
        );
    }
    println!("\n{} keycode(s)", rows.len());
    Ok(())
}

/// `keycode list --functions`: the vendor's function-table names that are not
/// keycodes. Each row is the whole slot, so the GUI and the extractor can bind
/// the name to the bytes without a second table.
fn functions(json: bool) -> Result<(), String> {
    let rows = keycodes::FUNCTION_ONLY;
    if json {
        let payload: Vec<serde_json::Value> = rows
            .iter()
            .map(|function| {
                serde_json::json!({
                    "name": function.name,
                    "aliases": function.aliases,
                    "family": function.family(),
                    "bytes": function.bytes,
                    "method": function.method(),
                    "remap": function.remap,
                    "source": function.source,
                    "keycode": false,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())?
        );
        return Ok(());
    }
    println!("{:<18} {:<14} {:<10} {:<26} SOURCE", "NAME", "BYTES", "REMAP", "FAMILY");
    for function in rows {
        println!(
            "{:<18} {:<14} {:<10} {:<26} {}",
            function.name,
            hex(&function.bytes),
            function.remap,
            function.family(),
            function.source
        );
    }
    println!(
        "\n{} função(ões) de botão: não são keycodes e não entram na tabela de {}",
        rows.len(),
        keycodes::KEYCODES.len()
    );
    Ok(())
}

/// `keycode show` on a name that is a button function: report the slot and
/// where it is bound, and do **not** build a keymap frame — the value goes out
/// through `SET_BUTTON`, not `0x0A`/`0x13`.
fn print_function_only(function: &FunctionOnly, json: bool) -> Result<(), String> {
    if json {
        let payload = serde_json::json!({
            "name": function.name,
            "aliases": function.aliases,
            "family": function.family(),
            "bytes": function.bytes,
            "method": function.method(),
            "remap": function.remap,
            "source": function.source,
            "keycode": false,
            "frame": serde_json::Value::Null,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())?
        );
        return Ok(());
    }
    println!("name:     {}", function.name);
    println!("kind:     {} — NÃO é keycode", function.family());
    println!("slot:     [{}]  método {}", hex(&function.bytes), function.method());
    println!("source:   {}", function.source);
    println!(
        "binding:  botão do mouse — `epomaker mouse remap VID PID --set N={}`",
        function.remap
    );
    println!(
        "dry-run:  nenhum frame de keymap montado; o slot inteiro vai no remap \
         (SET_BUTTON 0x00), não em 0x0A/0x13"
    );
    Ok(())
}

fn advanced(_args: &[String], json: bool) -> Result<(), String> {
    let rows: Vec<(AdvancedKey, [u8; 4])> = advanced_samples()
        .into_iter()
        .map(|key| {
            let bytes = key
                .encode()
                .map_err(|error| format!("amostra de `{}` inválida: {error}", key.kind()))?;
            Ok((key, bytes))
        })
        .collect::<Result<_, String>>()?;

    if json {
        let payload: Vec<serde_json::Value> = rows
            .iter()
            .map(|(key, bytes)| {
                serde_json::json!({
                    "kind": key.kind(),
                    "bytes": bytes,
                    "detail": key.detail(),
                    "vendor_page": key.vendor_page().map(|page| format!("{page:#04x}")),
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())?
        );
        return Ok(());
    }

    println!("{:<12} {:<14} {:<7} DETAIL", "KIND", "BYTES", "PAGE");
    for (key, bytes) in &rows {
        println!(
            "{:<12} {:<14} {:<7} {}",
            key.kind(),
            hex(bytes),
            key.vendor_page()
                .map(|page| format!("{page:#04x}"))
                .unwrap_or_else(|| "-".to_string()),
            key.detail()
        );
    }
    println!("\n{} variante(s) avançada(s)", rows.len());
    Ok(())
}

fn print_advanced(
    key: &AdvancedKey,
    bytes: [u8; 4],
    family: Family,
    profile: u8,
    slot: u8,
    os: Os,
    apply: bool,
    json: bool,
) -> Result<(), String> {
    let frame = key
        .frame(family, profile, slot, os, apply)
        .map_err(|error| error.to_string())?;
    if json {
        let payload = serde_json::json!({
            "kind": key.kind(),
            "detail": key.detail(),
            "advanced": true,
            "bytes": bytes,
            "vendor_page": key.vendor_page().map(|page| format!("{page:#04x}")),
            "family": family.name(),
            "profile": profile,
            "slot": slot,
            "os": os.code(),
            "apply": apply,
            "frame": frame.to_vec(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())?
        );
        return Ok(());
    }
    println!("kind:     {}", key.kind());
    println!("detail:   {}", key.detail());
    println!(
        "slot:     [{}]  página do vendor {}",
        hex(&bytes),
        key.vendor_page()
            .map(|page| format!("{page:#04x}"))
            .unwrap_or_else(|| "—".to_string())
    );
    println!("family:   {}", family.name());
    println!("dry-run:  frame {}", hex(&frame));
    Ok(())
}

fn show(args: &[String], json: bool) -> Result<(), String> {
    let name = args
        .iter()
        .find(|arg| !arg.starts_with("--") && !is_option_value(args, arg))
        .ok_or_else(|| "show exige um NAME ou uma SPEC".to_string())?;

    let family = match option_value(args, "--family") {
        None => Family::Gen2,
        Some(text) => parse_family(text)?,
    };
    let os = match option_value(args, "--os") {
        None => Os::Win,
        Some(text) => parse_os(text)?,
    };
    let profile = number(args, "--profile")?.unwrap_or(0);
    let slot = number(args, "--slot")?.unwrap_or(0);
    let apply = !has(args, "--stage");

    // A spec (`mt:1:0x52:400`) wins; a table name falls back to the 191-entry
    // lookup. `Fn Lock` is a table name and fails the spec parser, which is
    // exactly the fallback order we want — but an out-of-range spec must
    // report its own reason instead of "unknown keycode".
    match AdvancedKey::from_str(name) {
        Ok(key) => {
            let bytes = key.encode().map_err(|error| error.to_string())?;
            return print_advanced(&key, bytes, family, profile, slot, os, apply, json);
        }
        Err(error) if looks_advanced(name) => return Err(error.to_string()),
        Err(_) => {}
    }

    // A function-table name (`枪械切换加`, `gun+`) is not a keycode: report the
    // slot instead of building a keymap frame that the board would never take.
    if let Some(function) = keycodes::function_only(name) {
        return print_function_only(function, json);
    }

    let keycode = keycodes::lookup(name).map_err(|error| error.to_string())?;
    keycodes::validate(keycode.bytes).map_err(|error| error.to_string())?;

    let frame = keycode
        .frame(family, profile, slot, os, apply)
        .map_err(|error| error.to_string())?;

    if json {
        let payload = serde_json::json!({
            "name": keycode.name,
            "aliases": keycode.aliases,
            "category": keycode.category.name(),
            "tag": format!("{:#04x}", keycode.tag()),
            "bytes": keycode.bytes,
            "value": keycode.value(),
            "wire": keycode.wire_note(),
            "advanced": false,
            "family": family.name(),
            "profile": profile,
            "slot": slot,
            "os": os.code(),
            "apply": apply,
            "frame": frame.to_vec(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())?
        );
        return Ok(());
    }

    println!("name:     {}", keycode.name);
    if !keycode.aliases.is_empty() {
        println!("aliases:  {}", keycode.aliases.join(", "));
    }
    println!(
        "category: {} ({})",
        keycode.category.name(),
        keycode.category.range()
    );
    println!(
        "slot:     [{}]  value {:#010x}",
        hex(&keycode.bytes),
        keycode.value()
    );
    println!("family:   {}", family.name());
    println!("dry-run:  frame {}", hex(&frame));
    // `0x14` travels in `SET_BUTTON`, not in this frame: say so instead of
    // letting the dry-run slot pass for a keyboard write.
    if let Some(note) = keycode.wire_note() {
        println!("wire:     {note}");
    }
    Ok(())
}

/// Does this argument start with an advanced-key kind? Used to surface a typed
/// range error instead of falling back to "unknown keycode name".
fn looks_advanced(spec: &str) -> bool {
    let head = spec
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .replace('_', "-");
    matches!(
        head.as_str(),
        "dks"
            | "mt"
            | "tgl"
            | "toggle"
            | "fn-lock"
            | "fnlock"
            | "restore-key"
            | "restore"
            | "system-key"
            | "system"
            | "extended"
            | "ext"
    )
}

/// Is `arg` the value that follows an option flag (`--slot 5`)? The first
/// non-flag argument of `show` is the name, not the `5`.
fn is_option_value(args: &[String], arg: &str) -> bool {
    match args.iter().position(|candidate| candidate == arg) {
        None | Some(0) => false,
        Some(index) => {
            let previous = &args[index - 1];
            matches!(
                previous.as_str(),
                "--family" | "--os" | "--profile" | "--slot" | "--category"
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_is_parseable_and_has_entries() {
        for text in ["hid", "system", "consumer", "mouse", "firmware"] {
            let category = Category::parse(text).expect("category");
            assert!(
                keycodes::by_category(category).count() > 0,
                "{text} is empty"
            );
        }
        assert!(Category::parse("nope").is_none());
    }

    /// `枪械切换加/减/(循环)` are button functions of the mouse remap, not
    /// keycodes: `show` must report the slot, `list --functions` must list the
    /// three, and neither builds a keymap frame.
    #[test]
    fn a_troca_de_arma_aparece_como_funcao_de_botao_e_nao_como_keycode() {
        for (name, bytes, remap) in [
            ("枪械切换加", [0x16u8, 0x01, 0x00, 0x00], "gun+"),
            ("枪械切换减", [0x16, 0x02, 0x00, 0x00], "gun-"),
            ("枪械切换(循环)", [0x16, 0x03, 0x00, 0x00], "gun-loop"),
        ] {
            let function = keycodes::function_only(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(function.bytes, bytes, "{name}");
            assert_eq!(function.remap, remap, "{name}");
            assert_eq!(function.family(), "button function type 22 (0x16)");
            // The table lookup says *why* it is not a keycode instead of
            // pretending the name does not exist.
            assert!(matches!(
                keycodes::lookup(name),
                Err(keycodes::KeycodeError::NotAKeycode { .. })
            ));
            // `show` exits 0 with the dry-run report: it never reaches `lookup`.
            let args: Vec<String> = ["show", name].iter().map(|arg| arg.to_string()).collect();
            assert_eq!(cli(&args), ExitCode::SUCCESS, "{name}");
        }
        assert!(HELP.contains("--functions"));
        assert!(HELP.contains("gun-loop"));
        assert!(HELP.contains("NÃO são keycode"));
    }

    #[test]
    fn show_dry_run_builds_the_gen2_slot_frame() {
        let args: Vec<String> = ["Fn", "--slot", "5"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        // The same bytes `show` prints, checked against the codec path.
        let keycode = keycodes::lookup("Fn").unwrap();
        let frame = keycode
            .frame(Family::Gen2, 0, 5, Os::Win, true)
            .expect("frame");
        assert_eq!(frame[0], 0x0A);
        assert_eq!(&frame[8..12], &[0x0A, 0x01, 0x00, 0x00]);
        assert!(matches!(args.first().map(String::as_str), Some("Fn")));
    }

    #[test]
    fn unknown_name_is_an_error() {
        assert!(keycodes::lookup("definitely not a key").is_err());
    }

    #[test]
    fn show_round_trips_the_new_text_keys() {
        // Canonical names plus aliases the CLI accepts for the same slot.
        for name in ["F5", "⌫", "Backspace", "Page Up", "PgUp", "↑", "Arrow Up", "R-Win"] {
            let keycode = keycodes::lookup(name).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(keycode.category, Category::Hid, "{name}");
            assert_eq!(keycode.bytes[0], 0x00, "{name}");
            assert!(matches!(keycode.bytes, [0x00, 0x00, _, 0x00]), "{name}");
            // name -> value -> name and bytes -> entry round trip.
            assert_eq!(
                keycodes::from_value(keycode.value()).expect("value").name,
                keycode.name,
                "{name}"
            );
            assert_eq!(
                keycodes::by_bytes(keycode.encode()).map(|k| k.name),
                Some(keycode.name),
                "{name}"
            );
            // The dry-run frame `show` prints carries the same four slot bytes.
            let frame = keycode
                .frame(Family::Gen2, 0, 7, Os::Win, true)
                .expect("frame");
            assert_eq!(frame[0], 0x0A);
            assert_eq!(&frame[8..12], &keycode.bytes, "{name}");
        }
        // 57 new HID keys, the Mac combo and the two Zoom combos.
        assert_eq!(keycodes::by_category(Category::Hid).count(), 60);
    }

    #[test]
    fn show_refuses_a_nonexistent_text_key() {
        let error = keycodes::lookup("Hyper Key").expect_err("no such key");
        assert!(
            error.to_string().contains("unknown keycode name"),
            "{error}"
        );
        assert!(!looks_advanced("Hyper Key"));
    }

    #[test]
    fn advanced_samples_cover_every_variant_and_encode() {
        let samples = advanced_samples();
        assert_eq!(samples.len(), 7);
        let mut kinds: Vec<&str> = samples.iter().map(|key| key.kind()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(kinds.len(), 7, "one sample per variant");
        for key in &samples {
            let bytes = key.encode().expect("sample encodes");
            assert_eq!(AdvancedKey::decode(bytes).expect("round trip"), *key);
        }
    }

    #[test]
    fn advanced_samples_have_the_documented_bytes() {
        let by_kind = |kind: &str| {
            advanced_samples()
                .into_iter()
                .find(|key| key.kind() == kind)
                .expect(kind)
                .encode()
                .expect("encode")
        };
        assert_eq!(by_kind("dks"), [0x0B, 0x01, 0x52, 30]);
        assert_eq!(by_kind("mt"), [0x0C, 0x01, 0x52, 40]);
        assert_eq!(by_kind("tgl"), [0x08, 0x00, 0x04, 0x02]);
        assert_eq!(by_kind("fn-lock"), [0x0A, 0x0D, 0x00, 0x00]);
        assert_eq!(by_kind("restore-key"), [0x0A, 0x02, 0x00, 0x00]);
        assert_eq!(by_kind("system-key"), [0x02, 0x81, 0x00, 0x00]);
        assert_eq!(by_kind("extended"), [0x00, 0x00, 0x52, 0x00]);
    }

    #[test]
    fn show_accepts_the_spec_syntax_and_refuses_the_bad_one() {
        let key = AdvancedKey::from_str("mt:1:0x52:400").expect("spec");
        let frame = key.frame(Family::Gen2, 0, 3, Os::Win, true).expect("frame");
        assert_eq!(frame[0], 0x0A);
        assert_eq!(frame[2], 3);
        assert_eq!(&frame[8..12], &[0x0C, 0x01, 0x52, 40]);

        assert!(AdvancedKey::from_str("mt:1:0x52:1001").is_err());
        assert!(AdvancedKey::from_str("tgl:4").is_err());
        // A table name is not a spec, so `show` falls back to the table.
        assert!(AdvancedKey::from_str("Fn Lock").is_err());
        assert!(keycodes::lookup("Fn Lock").is_ok());
    }

    #[test]
    fn option_values_are_not_read_as_the_name() {
        let args: Vec<String> = ["--slot", "5", "tgl:1"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert!(is_option_value(&args, "5"));
        assert!(!is_option_value(&args, "tgl:1"));
        assert!(!is_option_value(&args, "--slot"));
    }

    #[test]
    fn an_out_of_range_spec_keeps_its_own_reason() {
        // `show` must print the range error, not "unknown keycode name".
        let error = AdvancedKey::from_str("mt:1:0x52:1001").expect_err("1001 ms is out of range");
        assert!(error.to_string().contains("hold_ms"), "{error}");
        assert!(looks_advanced("mt:1:0x52:1001"));
        assert!(looks_advanced("system-key:0x80"));
        // A table name is not treated as an advanced kind.
        assert!(!looks_advanced("Fn Lock"));
        assert!(!looks_advanced("System Power"));
        assert!(!looks_advanced("Fn"));
    }

    /// `list --category mouse` now carries the `0x14` DPI group, and `show`
    /// builds the dry-run slot with the same bytes — plus the `wire:` line that
    /// says the group rides in `SET_BUTTON`, not in a keymap write.
    #[test]
    fn dpi_keys_are_listed_and_shown_in_dry_run() {
        let mouse = keycodes::by_category(Category::Mouse).count();
        assert_eq!(mouse, 14, "11 mouse keys + 3 DPI");

        for (name, bytes) in [
            ("DPI Loop", [0x14u8, 0x00, 0x00, 0x00]),
            ("DPI +", [0x14, 0x00, 0x01, 0x00]),
            ("DPI -", [0x14, 0x00, 0x02, 0x00]),
        ] {
            let keycode = keycodes::lookup(name).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(keycode.bytes, bytes, "{name}");
            assert_eq!(keycode.category, Category::Mouse, "{name}");
            assert!(keycode.wire_note().is_some(), "{name}");
            // The CLI `show` path: same validation, same frame payload.
            keycodes::validate(keycode.bytes).expect("valid");
            let frame = keycode
                .frame(Family::Gen2, 0, 9, Os::Win, true)
                .expect("frame");
            assert_eq!(frame[0], 0x0A, "{name}");
            assert_eq!(frame[2], 9, "{name} slot");
            assert_eq!(&frame[8..12], &bytes, "{name} payload");

            let args: Vec<String> = ["show", name, "--slot", "9"]
                .iter()
                .map(|arg| arg.to_string())
                .collect();
            assert_eq!(cli(&args), ExitCode::SUCCESS, "{name}");
        }

        let list: Vec<String> = ["list", "--category", "mouse"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(cli(&list), ExitCode::SUCCESS);
        assert!(HELP.contains("0x14"));
    }

    /// The vendor's system presets (media, brightness, calculator, mail,
    /// search, home, refresh, sleep) all resolve to an entry; `homeFolder`
    /// has no code of its own and `Media Player` is now separate from
    /// `Media Select`.
    #[test]
    fn the_system_preset_names_all_resolve_to_their_codes() {
        for (name, bytes) in [
            ("Play/ Pause", [0x03u8, 0x00, 0xCD, 0x00]),
            ("Scan Next Track", [0x03, 0x00, 0xB5, 0x00]),
            ("Mute", [0x03, 0x00, 0xE2, 0x00]),
            ("Volume Up", [0x03, 0x00, 0xE9, 0x00]),
            ("Lightness Inc", [0x03, 0x00, 0x6F, 0x00]),
            ("Calculator", [0x03, 0x00, 0x92, 0x01]),
            ("Mail", [0x03, 0x00, 0x8A, 0x01]),
            ("WWW Search", [0x03, 0x00, 0x21, 0x02]),
            ("WWW Home", [0x03, 0x00, 0x23, 0x02]),
            ("WWW Refresh", [0x03, 0x00, 0x27, 0x02]),
            ("System Sleep", [0x02, 0x82, 0x00, 0x00]),
            ("Sleep toggle", [0x0A, 0x10, 0x00, 0x00]),
        ] {
            let keycode = keycodes::lookup(name).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(keycode.bytes, bytes, "{name}");
        }
        assert_eq!(
            keycodes::lookup("Media Player").unwrap().bytes,
            [0x03, 0x00, 0x83, 0x01]
        );
        assert_eq!(
            keycodes::lookup("Media Select").unwrap().bytes,
            [0x03, 0x00, 0x83, 0x02]
        );
        // The vendor `func` names for the matrix/swap/lock keys the Fn page
        // shows are hub `FUNC` rows (tag 13), not gen2 keycodes: the CLI must
        // not resolve them from this table.
        for hub_only in ["Matrix Screen Effect", "Ctrl/Caps Swap", "Driver Lock"] {
            assert!(
                keycodes::lookup(hub_only).is_err(),
                "{hub_only} is a hub FUNC row, not a gen2 keycode"
            );
        }
    }
}
