//! `epomaker-sensors` — inspect what the panel would show, without a keyboard.
//!
//! Human output by default, `--json` for machines. No HID is opened, so this
//! runs anywhere the library builds.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use epomaker_sensors::{sample, Panel, PANEL_FIELDS};

const USAGE: &str = "\
epomaker-sensors — pack Linux system metrics into the 0x22 OLED panel frame

USAGE:
    epomaker-sensors [--json] [--mount <path>] [--interval-ms <n>]

OPTIONS:
    --json               print the full report as JSON
    --mount <path>       filesystem to measure for disk free/total (default: /)
    --interval-ms <n>    CPU usage window in milliseconds (default: 250)
    -h, --help           show this help
";

struct Args {
    json: bool,
    mount: PathBuf,
    interval: Duration,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        json: false,
        mount: PathBuf::from("/"),
        interval: Duration::from_millis(250),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => args.json = true,
            "--mount" => {
                let value = it.next().ok_or("--mount needs a path")?;
                args.mount = PathBuf::from(value);
            }
            "--interval-ms" => {
                let value = it.next().ok_or("--interval-ms needs a number")?;
                let ms: u64 = value
                    .parse()
                    .map_err(|_| format!("--interval-ms: `{value}` is not a number"))?;
                args.interval = Duration::from_millis(ms);
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument `{other}`\n\n{USAGE}")),
        }
    }
    Ok(args)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };

    let sampled = sample(&args.mount, args.interval);
    let panel = sampled.panel();

    if args.json {
        let captured = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut report = sampled.report();
        if let Some(obj) = report.as_object_mut() {
            obj.insert("captured_unix_s".to_owned(), captured.into());
            obj.insert("mount".to_owned(), args.mount.display().to_string().into());
        }
        match serde_json::to_string_pretty(&report) {
            Ok(text) => println!("{text}"),
            Err(err) => {
                eprintln!("json: {err}");
                return ExitCode::FAILURE;
            }
        }
        return ExitCode::SUCCESS;
    }

    let missing = sampled.unavailable();
    let show_u16 = |name: &str, value: u16| -> String {
        if missing.contains(&name) {
            "indisponível".to_owned()
        } else {
            format!("{value} GiB")
        }
    };

    println!(
        "painel 0x22 — {PACKET_LEN} bytes",
        PACKET_LEN = epomaker_sensors::PACKET_LEN
    );
    println!(
        "  disco   {} de {}",
        show_u16(PANEL_FIELDS[0], panel.disk_available_gb),
        show_u16(PANEL_FIELDS[1], panel.disk_total_gb)
    );
    println!(
        "  RAM     {} de {}",
        show_u16(PANEL_FIELDS[2], panel.mem_used_gb),
        show_u16(PANEL_FIELDS[3], panel.mem_total_gb)
    );
    println!(
        "  CPU     {}",
        if missing.contains(&PANEL_FIELDS[4]) {
            "uso indisponível".to_owned()
        } else {
            format!("{}% de uso", panel.cpu_usage_percent)
        }
    );
    println!(
        "  CPU     {}",
        if missing.contains(&PANEL_FIELDS[5]) {
            "temperatura indisponível".to_owned()
        } else {
            format!("{} °C", panel.cpu_temperature_c)
        }
    );
    println!(
        "  rede    {} enviados, {} recebidos",
        show_u16(PANEL_FIELDS[6], panel.net_up_gb),
        show_u16(PANEL_FIELDS[7], panel.net_down_gb)
    );
    if let Some(source) = &sampled.cpu_temperature_source {
        println!("  fonte térmica: {source}");
    }
    if !missing.is_empty() {
        println!("  indisponíveis: {}", missing.join(", "));
    }
    for problem in &sampled.problems {
        println!("  aviso: {problem}");
    }
    println!("frame: {}", panel.encode_hex());
    // A decode round-trip proves the frame on stdout is what a device would get.
    debug_assert_eq!(Panel::decode(&panel.encode()).ok(), Some(panel));
    ExitCode::SUCCESS
}
