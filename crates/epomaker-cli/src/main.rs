//! `epomaker` — CLI over the extracted registry and the HID transport.
//!
//! Read-only by design: every command in this binary issues GET opcodes or
//! receiver status polls. Write paths (keymap, lighting, macro, firmware) are
//! gated behind `--allow-write` in a later phase and are not implemented yet.

use std::process::ExitCode;

use epomaker_hid::{op, Relay, Transport, REPORT_LEN};
use epomaker_registry::{Family, Registry};

const USAGE: &str = "\
epomaker — EPOMAKER / ROYUAN keyboard tooling (read-only)

USAGE:
    epomaker list [family]        list the embedded device registry
    epomaker families             count devices per OEM protocol stack
    epomaker scan                 enumerate HID devices and resolve them
    epomaker identify [VID PID]   identify a board (relay flow if wireless)
    epomaker status [VID PID]     read 2.4G receiver status frame

VID/PID accept hex (3151) or 0x-prefixed form.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");

    match cmd {
        "list" => list(args.get(1).map(String::as_str)),
        "families" => families(),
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
