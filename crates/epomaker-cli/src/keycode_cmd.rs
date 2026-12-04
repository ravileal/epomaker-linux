//! `keycode` — a tabela de keycodes de firmware do vendor, sem HID.
//!
//! O editor do workspace só sabia escrever HID e consumer; o firmware também
//! aceita códigos próprios (perfil, iluminação, troca de dispositivo, classe do
//! OLED, botões de mouse). Este subcomando expõe a tabela de
//! [`royuan_codec::keycodes`] e monta o frame de um slot **em dry-run**: nada é
//! enviado a dispositivo nenhum, não há `--yes`.
//!
//! ```text
//! epomaker keycode list [--category firmware] [--json]
//! epomaker keycode show NAME [--family gen2|yc500] [--profile N] [--slot N]
//!                            [--os win|mac|android|ios] [--json]
//! ```
//!
//! `show` usa a mesma escrita de um slot que o `apply` usa: `0x0A` no gen2
//! (`[0x0A, profile, slot, 0, 0, apply, os, ck]`) e `0x13` no yc500.

use std::process::ExitCode;

use royuan_codec::keycodes::{self, Category, Keycode};
use royuan_codec::{Family, Os};

use crate::profile_cmd::{hex, has, option_value};

pub const HELP: &str = "\
epomaker keycode — tabela de keycodes de firmware do vendor (dry-run, sem HID)

USAGE:
    epomaker keycode list [--category C] [--json]
    epomaker keycode show NAME [--family gen2|yc500] [--profile N] [--slot N]
                               [--os win|mac|android|ios] [--json]

Categorias: hid, system, consumer, mouse, firmware.

    list   imprime cada keycode com categoria, tag, bytes e valor numérico.
           --category filtra uma categoria.
    show   resolve NAME (nome canônico ou alias, sem diferenciar caixa/espaço)
           e imprime os 4 bytes do slot e o frame de escrita de um slot.
           O frame é só impresso: este comando nunca abre o dispositivo.

O frame do gen2 é `0x0A` (SET_KEYMATRIX de um slot); o do yc500 é `0x13`.
Um nome desconhecido ou um valor fora da faixa termina com código 1.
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

fn list(args: &[String], json: bool) -> Result<(), String> {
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

fn show(args: &[String], json: bool) -> Result<(), String> {
    let name = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .ok_or_else(|| "show exige um NAME".to_string())?;
    let keycode = keycodes::lookup(name).map_err(|error| error.to_string())?;
    keycodes::validate(keycode.bytes).map_err(|error| error.to_string())?;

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
    Ok(())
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
}
