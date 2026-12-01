//! `via-export` — write one embedded VIA definition so VIA or Vial can load it.
//!
//! ```text
//! via-export --list
//! via-export Luma84
//! via-export 0x342d:0xe4d2 --out luma84.json
//! ```
//!
//! With no `--out`, the definition goes to stdout and nothing else does, so it
//! can be piped into a file. The bytes are the vendor's own JSON, unmodified.

use std::process::ExitCode;

use via_registry::{definitions, entry, for_usb_id, DefinitionEntry};

const USAGE: &str = "\
usage: via-export [--list] [<model> | <vid:pid>] [--out <path>]

  --list             print the ten models with their USB ids and matrix
  <model>            model name, case and separators ignored (LOOP 65, loop65)
  <vid:pid>          USB id pair, decimal or 0x-prefixed hex (0x342d:0xe4d2)
  --out <path>       write the file instead of stdout
  -h, --help         print this help

examples:
  via-export --list
  via-export Luma84 --out ~/luma84.json
  via-export 0x342d:0xe4d2 > luma84.json
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("via-export: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut target: Option<String> = None;
    let mut out: Option<String> = None;
    let mut list = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            "--list" => list = true,
            "--out" | "-o" => {
                out = Some(
                    args.next()
                        .ok_or_else(|| "--out needs a path".to_string())?,
                );
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other:?}\n\n{USAGE}"));
            }
            other => {
                if target.replace(other.to_string()).is_some() {
                    return Err(format!("give one model or USB id, not both\n\n{USAGE}"));
                }
            }
        }
    }

    if list {
        for board in definitions() {
            let definition = board.parse().map_err(|problem| {
                format!("embedded definition {} is broken: {problem}", board.asset)
            })?;
            println!(
                "{:<14} {:04x}:{:04x}  {:>2}x{:<2} {:>3} keys  {}",
                board.model,
                board.vendor_id,
                board.product_id,
                definition.matrix().rows,
                definition.matrix().cols,
                definition.key_count(),
                board.asset
            );
        }
        return Ok(());
    }

    let target = target.ok_or_else(|| format!("no model given\n\n{USAGE}"))?;
    let board = resolve(&target).ok_or_else(|| {
        format!(
            "no definition for {target:?}; known models: {}",
            definitions()
                .iter()
                .map(|board| board.model)
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;

    // Parse once before writing: never hand VIA a file this crate cannot read.
    board
        .parse()
        .map_err(|problem| format!("{}: {problem}", board.asset))?;

    match out {
        Some(path) => {
            std::fs::write(&path, board.json)
                .map_err(|error| format!("cannot write {path}: {error}"))?;
            eprintln!("wrote {} ({}) to {path}", board.model, board.asset);
        }
        None => {
            print!("{}", board.json);
            if !board.json.ends_with('\n') {
                println!();
            }
        }
    }
    Ok(())
}

fn resolve(target: &str) -> Option<&'static DefinitionEntry> {
    if let Some((vendor, product)) = target.split_once(':') {
        if let (Ok(vendor), Ok(product)) = (parse_usb(vendor), parse_usb(product)) {
            return for_usb_id(vendor, product);
        }
    }
    entry(target)
}

fn parse_usb(text: &str) -> Result<u16, std::num::ParseIntError> {
    let text = text.trim();
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u16::from_str_radix(hex, 16),
        None => text.parse(),
    }
}
