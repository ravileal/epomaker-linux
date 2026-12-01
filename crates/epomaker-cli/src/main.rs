//! `epomaker` — CLI over the extracted registry and the HID transport.
//!
//! Read-only by design: every command in this binary issues GET opcodes or
//! receiver status polls. Write paths (keymap, lighting, macro, firmware) are
//! gated behind `--allow-write` in a later phase and are not implemented yet.

use std::process::ExitCode;

use epomaker_hid::{op, Relay, Transport, REPORT_LEN};
use epomaker_registry::{Family, Registry};

mod snapshot;

const USAGE: &str = "\
epomaker — EPOMAKER / ROYUAN keyboard tooling (read-only)

USAGE:
    epomaker catalog [family]     list the embedded device registry
    epomaker families             count devices per OEM protocol stack
    epomaker discover             enumerate HID and resolve every known model
    epomaker protocol             show the named command tables
    epomaker scan                 enumerate HID devices and resolve them
    epomaker identify [VID PID]   identify a board (relay flow if wireless)
    epomaker status [VID PID]     read 2.4G receiver status frame

VID/PID accept hex (3151) or 0x-prefixed form.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");

    match cmd {
        "catalog" | "list" => list(args.get(1).map(String::as_str)),
        "families" => families(),
        "discover" => discover(),
        "protocol" => protocol(),
        "variants" => variants_cmd(&args[1..]),
        "snapshot" => with_ids(&args[1..], snapshot_cmd),
        "scan" => scan(),
        "identify" => with_ids(&args[1..], identify),
        "status" => with_ids(&args[1..], status),
        "" | "-h" | "--help" | "help" => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown command: {other}\n\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn list(filter: Option<&str>) -> ExitCode {
    let reg = Registry::embedded();
    let wanted = filter.and_then(parse_family);
    let mut shown = 0;
    for d in reg.devices() {
        if let Some(w) = wanted {
            if d.family() != w {
                continue;
            }
        }
        shown += 1;
        println!(
            "{:04x}:{:04x}  {:<26} {:<10} {:?}",
            d.vendor_id,
            d.product_id,
            d.label(),
            d.vendor.as_deref().unwrap_or("-"),
            d.family()
        );
    }
    println!("\n{shown} of {} records", reg.len());
    ExitCode::SUCCESS
}

fn families() -> ExitCode {
    let reg = Registry::embedded();
    println!("{} records in the vendor registry", reg.len());
    for (family, count) in reg.count_by_family() {
        println!("  {:<16} {count}", format!("{family:?}"));
    }
    ExitCode::SUCCESS
}

/// Resolve every attached HID interface against the registry and report, for
/// each device, the candidate models, its protocol family and capabilities.
/// Nothing here is model-specific: the candidate collections come from the
/// registry itself.
fn discover() -> ExitCode {
    let reg = Registry::embedded();

    // Candidate config collections, in the order the vendor registry declares
    // them: (usage_page, usage) pairs seen across every model.
    let mut candidates: Vec<(u16, u16)> = Vec::new();
    for d in reg.devices() {
        if let (Some(page), Some(usage)) = (d.usage_page, d.usage) {
            if !candidates.contains(&(page, usage)) {
                candidates.push((page, usage));
            }
        }
    }

    let interfaces = match epomaker_hid::discovery::enumerate() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("cannot enumerate HID: {e}");
            return ExitCode::FAILURE;
        }
    };

    let mut devices: Vec<(u16, u16)> = Vec::new();
    for i in &interfaces {
        if !reg.by_usb_ids(i.vendor_id, i.product_id).is_empty()
            && !devices.contains(&(i.vendor_id, i.product_id))
        {
            devices.push((i.vendor_id, i.product_id));
        }
    }

    for (vid, pid) in &devices {
        let product = interfaces
            .iter()
            .find(|i| i.vendor_id == *vid && i.product_id == *pid)
            .and_then(|i| i.product.clone())
            .unwrap_or_else(|| "-".into());
        println!("\n{vid:04x}:{pid:04x}  {product}");
        let collection = epomaker_hid::discovery::pick_config_collection(
            &interfaces, *vid, *pid, &candidates,
        );
        match &collection {
            Some(c) => println!(
                "  config collection : iface {} usage {:04x}/{:02x}",
                c.interface_number, c.usage_page, c.usage
            ),
            None => println!("  config collection : not advertised by this device"),
        }
        for d in reg.by_usb_ids(*vid, *pid) {
            println!("  candidate         : {} [{:?}]", d.label(), d.family());
        }
        for m in reg.model_configs(*vid, *pid) {
            let mut feats = Vec::new();
            if m.magnetic_axis {
                feats.push("magnetic");
            }
            if m.oled {
                feats.push("oled");
            }
            if m.sled {
                feats.push("sled");
            }
            if m.knob {
                feats.push("knob");
            }
            let profiles = m
                .profile_count
                .map(|n| format!(", {n} profiles"))
                .unwrap_or_default();
            println!(
                "  capabilities      : {}{}{}",
                if feats.is_empty() { "none".into() } else { feats.join("+") },
                profiles,
                m.protocol_id
                    .as_deref()
                    .map(|p| format!(", {p}"))
                    .unwrap_or_default()
            );
        }
    }
    println!("\n{} known device(s) attached", devices.len());
    ExitCode::SUCCESS
}

/// The command vocabulary recovered from the vendor bundles, by name.
fn protocol() -> ExitCode {
    let reg = Registry::embedded();
    let tables = reg.command_tables();
    let total: usize = tables.iter().map(|t| t.entries.len()).sum();
    println!("{} named command table(s), {total} entries", tables.len());
    for t in &tables {
        println!("\n{} ({} entries, {}:{})", t.object, t.entries.len(), t.source, t.line);
        let mut line = String::new();
        for (name, value) in &t.entries {
            let item = format!("{name}={value}  ");
            if line.len() + item.len() > 96 {
                println!("  {line}");
                line.clear();
            }
            line.push_str(&item);
        }
        if !line.is_empty() {
            println!("  {line}");
        }
    }
    ExitCode::SUCCESS
}

/// The vendor's protocol variants and the command-name collisions between them.
fn variants_cmd(args: &[String]) -> ExitCode {
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "" => {
            let all = protocol_variants::variants();
            println!("{} protocol variants", all.len());
            for v in all {
                println!(
                    "  {:<22} {:>3} commands  {}",
                    v.id,
                    v.table.len(),
                    v.family
                );
            }
            println!("\nuse `epomaker variants collisions` for the name collisions");
            ExitCode::SUCCESS
        }
        "collisions" => {
            let cols = protocol_variants::collisions();
            println!("{} command name(s) with more than one opcode", cols.len());
            for c in cols {
                print!("  {:<28}", c.command);
                for cand in &c.candidates {
                    print!(" {}={} ", cand.opcode, cand.variant);
                }
                println!();
            }
            ExitCode::SUCCESS
        }
        "resolve" => {
            let (variant, name) = match (args.get(1), args.get(2)) {
                (Some(v), Some(n)) => (v, n),
                _ => {
                    eprintln!("usage: epomaker variants resolve <variant> <COMMAND_NAME>");
                    return ExitCode::FAILURE;
                }
            };
            match protocol_variants::resolve(variant, name) {
                Ok(r) => {
                    println!("{name} in {variant} = {:#04x} ({})", r.opcode, r.opcode);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("refused: {e:?}");
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!("unknown subcommand: {other}\n\nuse: variants | variants collisions | variants resolve <variant> <NAME>");
            ExitCode::FAILURE
        }
    }
}

fn scan() -> ExitCode {
    let reg = Registry::embedded();
    let api = match hidapi::HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("hidapi init failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut found = 0;
    for info in api.device_list() {
        let vid = info.vendor_id();
        let pid = info.product_id();
        let hits = reg.by_usb_ids(vid, pid);
        if hits.is_empty() {
            continue;
        }
        found += 1;
        println!(
            "{vid:04x}:{pid:04x}  iface {:<2} usage {:04x}/{:02x}  {}",
            info.interface_number(),
            info.usage_page(),
            info.usage(),
            info.product_string().unwrap_or("-")
        );
        for h in hits {
            println!("    -> {} [{:?}]", h.label(), h.family());
        }
    }
    println!("\n{found} HID interface(s) matched the registry");
    ExitCode::SUCCESS
}

fn with_ids(args: &[String], f: fn(u16, u16) -> ExitCode) -> ExitCode {
    let vid = args.first().and_then(|s| parse_id(s));
    let pid = args.get(1).and_then(|s| parse_id(s));
    match (vid, pid) {
        (Some(v), Some(p)) => f(v, p),
        _ => {
            eprintln!("need VID and PID, e.g. `epomaker identify 3151 5038`");
            ExitCode::FAILURE
        }
    }
}

fn identify(vid: u16, pid: u16) -> ExitCode {
    match Transport::open(vid, pid) {
        Ok(t) => match t.get(op::IDENTIFY, &[]) {
            Ok(reply) => return report_identify(&reply),
            Err(e) => eprintln!("direct identify failed ({e}), trying relay flow"),
        },
        Err(e) => eprintln!("no vendor collection ({e}), trying relay flow"),
    }

    match Relay::open(vid, pid) {
        Ok(relay) => match relay.get(op::IDENTIFY, &[]) {
            Ok(reply) => report_identify(&reply),
            Err(e) => {
                eprintln!("relay identify failed: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("cannot open device: {e}");
            ExitCode::FAILURE
        }
    }
}

fn report_identify(reply: &[u8; REPORT_LEN]) -> ExitCode {
    let id = u32::from_le_bytes([reply[1], reply[2], reply[3], reply[4]]);
    println!("identify opcode : {:02x}", reply[0]);
    println!("device id       : {id} (0x{id:08x})");
    println!("payload         : {}", hex(&reply[1..10]));
    if reply[7] == 0 && reply[8] == 0 && reply[9] == 0 {
        println!("note            : gen2 boards return zeros here; use bytes 7..9 of identify");
    }
    ExitCode::SUCCESS
}

/// Read every documented GET command and print a JSON dossier of the board.
fn snapshot_cmd(vid: u16, pid: u16) -> ExitCode {
    let reg = Registry::embedded();
    let mut candidates: Vec<(String, u8)> = Vec::new();
    for table in reg.command_tables() {
        for (name, value) in &table.entries {
            // Receiver opcodes live at 0xF0..=0xFF and are not keyboard commands.
            if name.starts_with("GET_") && *value > 0 && *value < 0xF0 {
                candidates.push((name.clone(), *value as u8));
            }
        }
    }
    if candidates.is_empty() {
        eprintln!("no GET commands in the embedded command tables");
        return ExitCode::FAILURE;
    }
    let probes = snapshot::run(vid, pid, &candidates);
    print!("{}", snapshot::to_json(vid, pid, &probes));
    ExitCode::SUCCESS
}

fn status(vid: u16, pid: u16) -> ExitCode {
    match Relay::open(vid, pid) {
        Ok(relay) => match relay.status() {
            Ok(st) => {
                println!("status  : {}", hex(&st[..9]));
                println!("battery : {}%", st[1]);
                println!("accept  : {}", st[5]);
                println!("target  : {}", match st[6] {
                    1 => "keyboard",
                    2 => "mouse",
                    3 => "both",
                    _ => "none",
                });
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("status failed: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("cannot open device: {e}");
            ExitCode::FAILURE
        }
    }
}

fn parse_id(s: &str) -> Option<u16> {
    let s = s.trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(s, 16).ok()
}

fn parse_family(s: &str) -> Option<Family> {
    match s.to_ascii_lowercase().as_str() {
        "yc500" | "royuan-yc500" => Some(Family::RoyuanYc500),
        "gen2" | "royuan-gen2" => Some(Family::RoyuanGen2),
        "ch585" => Some(Family::RoyuanCh585),
        "huafenda" => Some(Family::Huafenda),
        "ruilianwei" => Some(Family::Ruilianwei),
        "qmk" | "via" | "qmk-via" => Some(Family::QmkVia),
        "oem" | "oem-sdk" => Some(Family::OemSdk),
        "sonix" => Some(Family::Sonix),
        "unknown" => Some(Family::Unknown),
        _ => None,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
