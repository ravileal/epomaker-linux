//! `advanced` — combo, DKS, travel and DPI in dry-run (no HID).
//!
//! Every subcommand builds bytes with `royuan-codec` and prints them. Nothing
//! opens a device, no `--yes` exists.
//!
//! ```text
//! epomaker advanced combo K1 K2 [K3] [--family gen2|yc500] [--profile N]
//!                             [--slot N] [--os win|mac|android|ios] [--json]
//! epomaker advanced dks [--make1 MM] [--make2 MM] [--break1 MM] [--break2 MM]
//!                       [--a1 KEY] [--a2 KEY] [--a3 KEY] [--a4 KEY]
//!                       [--states1 a,b,c,d] ... [--entry N] [--json]
//! epomaker advanced travel MM [--model-min MM] [--model-max MM] [--model-step MM]
//!                             [--json]
//! epomaker advanced dpi N [--sensor NAME] [--min N] [--max N] [--base-step N]
//!                         [--range MIN-MAX:STEP]... [--json]
//! ```
//!
//! Golden lines are the same ones the codec tests quote: combo
//! `re/analysis/js/index.beauty.js:98870`, DKS
//! `re/vendor/bundle.pretty.js:102582`, travel `index.beauty.js:25239`,
//! DPI `index.beauty.js:97813`.

use std::process::ExitCode;

use royuan_codec::dks::{DksLevel, DksProfile, DKS_ENTRY_LEN};
use royuan_codec::dpi::{DpiSetting, DpiStepRange, Sensor};
use royuan_codec::keycodes::Target;
use royuan_codec::keymap::{encode_single_slot_gen2, encode_single_slot_yc500, KeyCombo};
use royuan_codec::travel_setting::TravelSetting;
use royuan_codec::{Family, Os};

use crate::profile_cmd::{has, hex, option_value};

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.advanced")
}

fn parse_u8(text: &str) -> Result<u8, String> {
    let trimmed = text.trim();
    let (digits, radix) = match trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        Some(hex) => (hex, 16),
        None => (trimmed, 10),
    };
    u8::from_str_radix(digits, radix)
        .map_err(|_| rust_i18n::t!("cli.advanced.expected_a_byte_got", a0 = text).to_string())
}

fn parse_mm(text: &str) -> Result<f32, String> {
    let trimmed = text.trim().trim_end_matches("mm");
    trimmed
        .parse::<f32>()
        .map_err(|_| rust_i18n::t!("cli.advanced.expected_millimetres_got", a0 = text).to_string())
}

fn parse_u32(text: &str) -> Result<u32, String> {
    text.trim()
        .parse::<u32>()
        .map_err(|_| rust_i18n::t!("cli.advanced.expected_an_integer_got", a0 = text).to_string())
}

fn parse_os(text: &str) -> Result<Os, String> {
    match text.to_ascii_lowercase().as_str() {
        "win" | "windows" => Ok(Os::Win),
        "mac" | "macos" => Ok(Os::Mac),
        "android" => Ok(Os::Android),
        "ios" => Ok(Os::Ios),
        other => Err(rust_i18n::t!("cli.advanced.os_unknown", a0 = other).to_string()),
    }
}

fn parse_family(text: &str) -> Result<Family, String> {
    match text.to_ascii_lowercase().as_str() {
        "gen2" => Ok(Family::Gen2),
        "yc500" => Ok(Family::Yc500),
        other => {
            Err(rust_i18n::t!("cli.cli.family_unknown_use_gen2_or_yc500", a0 = other).to_string())
        }
    }
}

/// Tokens that are neither a flag nor a flag value.
fn positionals(args: &[String]) -> Vec<String> {
    const WITH_VALUE: [&str; 25] = [
        "--family",
        "--profile",
        "--slot",
        "--os",
        "--make1",
        "--make2",
        "--break1",
        "--break2",
        "--a1",
        "--a2",
        "--a3",
        "--a4",
        "--states1",
        "--states2",
        "--states3",
        "--states4",
        "--entry",
        "--model-min",
        "--model-max",
        "--model-step",
        "--sensor",
        "--min",
        "--max",
        "--base-step",
        "--range",
    ];
    let mut out = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if WITH_VALUE.contains(&arg.as_str()) {
            index += 2;
            continue;
        }
        if arg.starts_with("--") {
            index += 1;
            continue;
        }
        out.push(arg.clone());
        index += 1;
    }
    out
}

pub fn cli(args: &[String]) -> ExitCode {
    if has(args, "--help") || args.iter().any(|arg| arg == "-h") || args.is_empty() {
        print!("{}", help());
        return ExitCode::SUCCESS;
    }
    let json = has(args, "--json");
    let result = match args[0].as_str() {
        "combo" => combo(&args[1..], json),
        "dks" => dks(&args[1..], json),
        "travel" => travel(&args[1..], json),
        "dpi" => dpi(&args[1..], json),
        other => {
            Err(rust_i18n::t!("cli.advanced.unknown_advanced_subcommand", a0 = other).to_string())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            ExitCode::FAILURE
        }
    }
}

fn combo(args: &[String], json: bool) -> Result<(), String> {
    let keys: Vec<u8> = positionals(args)
        .iter()
        .map(|text| parse_u8(text))
        .collect::<Result<_, _>>()?;
    let family = match option_value(args, "--family") {
        Some(text) => parse_family(text)?,
        None => Family::Gen2,
    };
    let profile = option_value(args, "--profile")
        .map(parse_u8)
        .transpose()?
        .unwrap_or(0);
    let slot = option_value(args, "--slot")
        .map(parse_u8)
        .transpose()?
        .unwrap_or(0);
    let os = match option_value(args, "--os") {
        Some(text) => parse_os(text)?,
        None => Os::Win,
    };
    let combo = KeyCombo::new(&keys).map_err(|error| error.to_string())?;
    let bytes = combo.encode();
    let report = match family {
        Family::Gen2 => encode_single_slot_gen2(profile, slot, os, true, combo.to_slot()),
        Family::Yc500 => encode_single_slot_yc500(
            royuan_codec::keymap::LayerKind::Base,
            profile,
            slot,
            combo.to_slot(),
        ),
    }
    .map_err(|error| error.to_string())?;

    if json {
        let payload = serde_json::json!({
            "kind": "combo",
            "keys": combo.keys(),
            "slot": hex(&bytes),
            "family": match family { Family::Gen2 => "gen2", Family::Yc500 => "yc500" },
            "frame": hex(&report[..12]),
            "dry_run": true,
        });
        println!("{payload}");
    } else {
        let shown: Vec<String> = combo.keys().iter().map(|k| format!("{k:#04x}")).collect();
        println!(
            "{}",
            rust_i18n::t!("cli.advanced.combo", a0 = shown.join(" + "))
        );
        println!("{}", rust_i18n::t!("cli.advanced.slot", a0 = hex(&bytes)));
        println!(
            "{}",
            rust_i18n::t!("cli.common.frame", a0 = hex(&report[..12]))
        );
        println!("{}", rust_i18n::t!("cli.common.dry_run_nothing_was_sent"));
    }
    Ok(())
}

fn states(args: &[String], name: &str) -> Result<[u8; 4], String> {
    match option_value(args, name) {
        None => Ok([0; 4]),
        Some(text) => {
            let parts: Vec<&str> = text.split(',').collect();
            if parts.len() != 4 {
                return Err(
                    rust_i18n::t!("cli.advanced.expects_four_bytes_a_b_c", a0 = name).to_string(),
                );
            }
            let mut out = [0u8; 4];
            for (slot, part) in out.iter_mut().zip(parts) {
                *slot = parse_u8(part)?;
            }
            Ok(out)
        }
    }
}

fn action(args: &[String], name: &str) -> Result<Target, String> {
    match option_value(args, name) {
        None => Ok(Target::NONE),
        Some(text) => {
            let code = parse_u8(text)?;
            if code == 0 {
                Ok(Target::NONE)
            } else {
                Target::new(code).map_err(|error| error.to_string())
            }
        }
    }
}

fn dks(args: &[String], json: bool) -> Result<(), String> {
    let mm = |name: &str, default: f32| -> Result<f32, String> {
        match option_value(args, name) {
            Some(text) => parse_mm(text),
            None => Ok(default),
        }
    };
    let make1 = mm("--make1", 1.6)?;
    let make2 = mm("--make2", 3.0)?;
    let break1 = mm("--break1", 3.0)?;
    let break2 = mm("--break2", 1.6)?;
    let entry = option_value(args, "--entry")
        .map(parse_u8)
        .transpose()?
        .unwrap_or(0);
    let levels = [
        DksLevel::new(action(args, "--a1")?, states(args, "--states1")?)
            .map_err(|e| e.to_string())?,
        DksLevel::new(action(args, "--a2")?, states(args, "--states2")?)
            .map_err(|e| e.to_string())?,
        DksLevel::new(action(args, "--a3")?, states(args, "--states3")?)
            .map_err(|e| e.to_string())?,
        DksLevel::new(action(args, "--a4")?, states(args, "--states4")?)
            .map_err(|e| e.to_string())?,
    ];
    let profile =
        DksProfile::new(entry, make1, make2, break1, break2, levels).map_err(|e| e.to_string())?;
    let bytes = profile.encode();

    if json {
        let payload = serde_json::json!({
            "kind": "dks",
            "entry": profile.index,
            "make1": profile.make1_mm,
            "make2": profile.make2_mm,
            "break1": profile.break1_mm,
            "break2": profile.break2_mm,
            "actions": profile.levels.iter().map(|l| l.action.code()).collect::<Vec<_>>(),
            "bytes": hex(&bytes),
            "length": DKS_ENTRY_LEN,
            "dry_run": true,
        });
        println!("{payload}");
    } else {
        println!(
            "{}",
            rust_i18n::t!(
                "cli.advanced.dks_make_break_mm",
                a0 = profile.make1_mm,
                a1 = profile.make2_mm,
                a2 = profile.break1_mm,
                a3 = profile.break2_mm
            )
        );
        let actions: Vec<String> = profile
            .levels
            .iter()
            .map(|level| format!("{:#04x}", level.action.code()))
            .collect();
        println!(
            "{}",
            rust_i18n::t!("cli.advanced.levels", a0 = actions.join(", "))
        );
        println!(
            "{}",
            rust_i18n::t!(
                "cli.advanced.entry_bytes",
                a0 = hex(&bytes),
                a1 = DKS_ENTRY_LEN
            )
        );
        println!("{}", rust_i18n::t!("cli.common.dry_run_nothing_was_sent"));
    }
    Ok(())
}

fn travel(args: &[String], json: bool) -> Result<(), String> {
    let mm = positionals(args)
        .first()
        .ok_or_else(|| rust_i18n::t!("cli.advanced.travel_expects_an_mm_value").to_string())
        .and_then(|text| parse_mm(text))?;
    let setting = if args
        .iter()
        .any(|arg| arg == "--model-min" || arg == "--model-max" || arg == "--model-step")
    {
        let min = option_value(args, "--model-min")
            .map(parse_mm)
            .transpose()?
            .unwrap_or(0.1);
        let max = option_value(args, "--model-max")
            .map(parse_mm)
            .transpose()?
            .unwrap_or(3.3);
        let step = option_value(args, "--model-step")
            .map(parse_mm)
            .transpose()?;
        TravelSetting::from_model(min, max, step, None, None).map_err(|e| e.to_string())?
    } else {
        TravelSetting::vendor_default()
    };
    let counts = setting.check(mm).map_err(|error| error.to_string())?;

    if json {
        let payload = serde_json::json!({
            "kind": "travel",
            "mm": mm,
            "counts": counts,
            "min": setting.min,
            "max": setting.max,
            "step": setting.step,
            "global_max": royuan_codec::travel_setting::TRAVEL_MAX_MM,
            "dry_run": true,
        });
        println!("{payload}");
    } else {
        println!(
            "{}",
            rust_i18n::t!("cli.advanced.travel_mm", a0 = format!("{:.3}", mm))
        );
        println!(
            "{}",
            rust_i18n::t!(
                "cli.advanced.range_mm_step",
                a0 = format!("{:.3}", setting.min),
                a1 = format!("{:.3}", setting.max),
                a2 = format!("{:.3}", setting.step)
            )
        );
        println!("{}", rust_i18n::t!("cli.advanced.counts", a0 = counts));
        println!("{}", rust_i18n::t!("cli.common.dry_run_nothing_was_sent"));
    }
    Ok(())
}

fn dpi(args: &[String], json: bool) -> Result<(), String> {
    let value = positionals(args)
        .first()
        .ok_or_else(|| rust_i18n::t!("cli.advanced.dpi_expects_an_integer_value").to_string())
        .and_then(|text| parse_u32(text))?;
    let sensor = match option_value(args, "--sensor") {
        Some(text) => Sensor::parse(text)
            .ok_or_else(|| rust_i18n::t!("cli.advanced.unknown_sensor", a0 = text).to_string())?,
        None => Sensor::Other,
    };
    let min = option_value(args, "--min")
        .map(parse_u32)
        .transpose()?
        .unwrap_or(50);
    let max = option_value(args, "--max")
        .map(parse_u32)
        .transpose()?
        .unwrap_or(52_000);
    let base_step = option_value(args, "--base-step")
        .map(parse_u32)
        .transpose()?
        .unwrap_or(50);
    let mut setting = DpiSetting::new(sensor, min, max, base_step).map_err(|e| e.to_string())?;

    // `--range MIN-MAX:STEP` may repeat; collect every occurrence.
    let mut ranges = Vec::new();
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--range" {
            let text = args.get(index + 1).ok_or_else(|| {
                rust_i18n::t!("cli.advanced.range_expects_min_max_step").to_string()
            })?;
            ranges.push(parse_range(text)?);
            index += 2;
        } else {
            index += 1;
        }
    }
    if !ranges.is_empty() {
        setting = setting.with_ranges(ranges).map_err(|e| e.to_string())?;
    }
    let step = setting.validate(value).map_err(|error| error.to_string())?;

    if json {
        let payload = serde_json::json!({
            "kind": "dpi",
            "dpi": value,
            "step": step,
            "min": setting.min,
            "max": setting.max,
            "sensor": match sensor {
                Sensor::Paw3955 => "PAW3955",
                Sensor::Paw3950 => "PAW3950",
                Sensor::Paw3395 => "PAW3395",
                Sensor::Paw3399 => "PAW3399",
                Sensor::Paw3311 => "PAW3311",
                Sensor::Paw3315 => "PAW3315",
                Sensor::Paws205 => "S205",
                Sensor::Paws203 => "S203",
                Sensor::Sg8960 => "SG8960",
                Sensor::Sg8980 => "SG8980",
                Sensor::Sg8993 => "SG8993",
                Sensor::Paw3341 => "PAW3341",
                Sensor::S312 => "S312",
                Sensor::Other => "other",
            },
            "overrides": setting.ranges.len(),
            "dry_run": true,
        });
        println!("{payload}");
    } else {
        println!("{}", rust_i18n::t!("cli.advanced.dpi", a0 = value));
        println!(
            "{}",
            rust_i18n::t!("cli.advanced.range", a0 = setting.min, a1 = setting.max)
        );
        println!(
            "{}",
            rust_i18n::t!(
                "cli.advanced.step_override",
                a0 = step,
                a1 = setting.ranges.len()
            )
        );
        println!("{}", rust_i18n::t!("cli.common.dry_run_nothing_was_sent"));
    }
    Ok(())
}

fn parse_range(text: &str) -> Result<DpiStepRange, String> {
    let (bounds, step) = text.split_once(':').ok_or_else(|| {
        rust_i18n::t!("cli.advanced.range_expects_min_max_step_got", a0 = text).to_string()
    })?;
    let (min, max) = bounds.split_once('-').ok_or_else(|| {
        rust_i18n::t!("cli.advanced.range_expects_min_max_got", a0 = bounds).to_string()
    })?;
    Ok(DpiStepRange {
        min: parse_u32(min)?,
        max: parse_u32(max)?,
        step: parse_u32(step)?,
    })
}
