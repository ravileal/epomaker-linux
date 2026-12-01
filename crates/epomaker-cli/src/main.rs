//! `epomaker` — CLI over the extracted registry and the HID transport.
//!
//! Leitura por padrão: `catalog`, `scan`, `identify`, `status` e `snapshot`
//! emitem GET. Os comandos de escrita (`backup`, `diff`, `restore`, `apply`)
//! montam o plano primeiro e **só** tocam no teclado com `--yes`; sem a flag,
//! imprimem o dry-run e saem com sucesso.

use std::process::ExitCode;

use epomaker_cli::{identify as ident, probe};
use epomaker_hid::{op, Relay, Transport, REPORT_LEN};
use epomaker_ops::BoardFamily;
use epomaker_registry::{Family, Registry};

use crate::board::Board;
use crate::error::CliError;
use crate::region_path as rp;
use crate::write_path as wp;

mod board;
mod error;
mod region_path;
mod snapshot;
mod write_path;

const USAGE: &str = "\
epomaker — EPOMAKER / ROYUAN keyboard tooling

USAGE:
    epomaker catalog [family]     list the embedded device registry
    epomaker families             count devices per OEM protocol stack
    epomaker discover             enumerate HID and resolve every known model
    epomaker protocol             show the named command tables
    epomaker scan                 enumerate HID devices and resolve them
    epomaker identify [VID PID]   identify a board (relay flow if wireless)
    epomaker raw VID PID OPCODE [HEX] [--session] [--report-id N] [--settle MS]
                                  send one frame and show the reply verbatim,
                                  flagging a frame that is just our own echo
    epomaker probe-sweep VID PID [--opcodes 8f,80,87] [--settle-ms N] [--gap-ms N]
                        [--wait-ms N] [--stop-on-deaf] [--out PATH] [--report-id N]
                                  read-only opcode sweep: waits for 0x8F to answer,
                                  then probes one GET at a time and writes a JSON
                                  map of what answered. Refuses write opcodes.
    epomaker status [VID PID]     read 2.4G receiver status frame

    epomaker backup VID PID --out PATH [--note TEXT] [--family F] [--plan]
                                  capture every region, write a backup
    epomaker diff PATH_A PATH_B   semantic changes between two backups
    epomaker restore PATH [--plan|--yes] [VID PID] [--family F]
                                  print the restore plan; --yes applies it
    epomaker apply --keymap LAYER:INDEX:VALUE [--profile N] [--backup PATH]
                   [--plan|--yes] [VID PID] [--family F]
                                  remap one key; dry-run without --yes
    epomaker regions              region-by-family matrix (supported/why not)

--plan always wins over --yes: it names each region and each opcode and writes
nothing. --family F overrides the family when the catalogue is ambiguous:
  yc500 | gen2 | via | ruilianwei. Without it, a board that resolves to more
than one family is refused before anything is read or written.

probe-sweep never sends a write: only the hardcoded read allowlist is accepted,
everything else is refused before the device is opened (exit 2). It waits up to
--wait-ms for 0x8F to answer before the first probe, sleeps --gap-ms between
frames, and --out writes the JSON map even when the sweep aborts. A timeout
aborts at once; --stop-on-deaf also aborts on the echo signature (our own frame
back), which is what the HE65 V2 does after a GET burst.

Writes NEVER happen without --yes. Every write path requires a backup file on
disk for the connected board and prints the exact opcodes it will send.
--keymap VALUE forms: hid:04, consumer:00E9, macro:1,3, raw:0A010000.
For VIA and 睿联威 boards the same commands use the region model; the exact
regions and opcodes appear in the --plan output.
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
        "raw" => raw_cmd(&args[1..]),
        "probe-sweep" => probe_sweep_cmd(&args[1..]),
        "status" => with_ids(&args[1..], status),
        "backup" => backup_cmd(&args[1..]),
        "diff" => diff_cmd(&args[1..]),
        "restore" => restore_cmd(&args[1..]),
        "apply" => apply_cmd(&args[1..]),
        "regions" => {
            print!("{}", epomaker_ops::region_matrix());
            ExitCode::SUCCESS
        }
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
        let collection =
            epomaker_hid::discovery::pick_config_collection(&interfaces, *vid, *pid, &candidates);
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
                if feats.is_empty() {
                    "none".into()
                } else {
                    feats.join("+")
                },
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
        println!(
            "\n{} ({} entries, {}:{})",
            t.object,
            t.entries.len(),
            t.source,
            t.line
        );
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
                println!("  {:<22} {:>3} commands  {}", v.id, v.table.len(), v.family);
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

/// `raw VID PID OPCODE [HEX]` — send one frame and show the reply verbatim.
///
/// `--session` wraps the exchange in `COMMUNICATION_START` (0x01) and
/// `COMMUNICATION_END` (0x02), which is what the vendor app does around every
/// vendor batch. `--report-id N` and `--settle MS` expose the two knobs that
/// decide whether a board answers at all. The verdict line exists because a
/// feature-report read after a write the device ignored returns our own frame.
fn raw_cmd(args: &[String]) -> ExitCode {
    let vid = args.first().and_then(|s| parse_id(s));
    let pid = args.get(1).and_then(|s| parse_id(s));
    let opcode = args.get(2).and_then(|s| parse_id(s)).map(|v| v as u8);
    let (Some(vid), Some(pid), Some(opcode)) = (vid, pid, opcode) else {
        eprintln!("usage: epomaker raw VID PID OPCODE [HEX] [--session] [--report-id N] [--settle MS]");
        return ExitCode::FAILURE;
    };
    let session = args.iter().any(|a| a == "--session");
    let report_id = flag_value(args, "--report-id")
        .and_then(|v| parse_id(&v))
        .unwrap_or(0) as u8;
    let settle = flag_value(args, "--settle")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(20);
    // Every non-flag argument after VID PID OPCODE is payload, whether it was
    // written as separate bytes (0x00 0xff 0x00) or as one blob (00ff0038).
    let payload: Vec<u8> = args
        .iter()
        .skip(3)
        .filter(|a| !a.starts_with("--"))
        .filter_map(|h| hex_bytes(h))
        .flatten()
        .collect();

    let mut transport = match Transport::open(vid, pid) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("open: {e}");
            return ExitCode::FAILURE;
        }
    };
    transport.set_report_id(report_id);

    if session {
        let start = epomaker_hid::packet(op::COMMUNICATION_START, &[]);
        match transport.exchange_raw(start, settle) {
            Ok(r) => println!("session start (0x01) -> {}", hex(&r[..8])),
            Err(e) => println!("session start (0x01) sem resposta: {e}"),
        }
    }

    let request = epomaker_hid::packet(opcode, &payload);
    let code = match transport.exchange_raw(request, settle) {
        Ok(reply) => {
            println!("pedido  : {}", hex(&request));
            println!("resposta: {}", hex(&reply));
            if reply == request {
                println!("veredito: ECO do próprio pedido — o aparelho não respondeu");
                ExitCode::FAILURE
            } else {
                println!("veredito: resposta do aparelho");
                println!("payload : {}", hex(&reply[1..9]));
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            println!("erro: {e}");
            ExitCode::FAILURE
        }
    };

    if session {
        let end = epomaker_hid::packet(op::COMMUNICATION_END, &[]);
        match transport.exchange_raw(end, settle) {
            Ok(r) => println!("session end (0x02) -> {}", hex(&r[..8])),
            Err(e) => println!("session end (0x02) sem resposta: {e}"),
        }
    }
    code
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
    if clean.len() % 2 != 0 {
        return None;
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).ok())
        .collect()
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
    let request = ident::request();
    if let Ok(transport) = Transport::open(vid, pid) {
        match transport.exchange_raw(request, 20) {
            // Our own frame back: the board did not refresh the report. Asking
            // the receiver would get the same silence, so stop here.
            Ok(reply) if reply == request => {
                eprintln!("identify: eco do próprio pedido — a placa não respondeu 0x8F");
                return ExitCode::FAILURE;
            }
            Ok(reply) => return report_identify(&reply, &request),
            Err(e) => eprintln!("direct identify failed ({e}), trying relay flow"),
        }
    } else {
        eprintln!("no vendor collection, trying relay flow");
    }

    match Relay::open(vid, pid) {
        Ok(relay) => match relay.get(op::IDENTIFY, &[]) {
            Ok(reply) => report_identify(&reply, &request),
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

/// Decode what can be justified and say plainly what cannot.
///
/// A reply that does not start with the opcode is accepted: the HE65 V2
/// answers `0x8F` starting `0x59`. The echo of our own frame stays fatal.
fn report_identify(reply: &[u8; REPORT_LEN], request: &[u8; REPORT_LEN]) -> ExitCode {
    let decoded = match ident::decode(reply, request) {
        Ok(decoded) => decoded,
        Err(ident::Refusal::Echo) => {
            eprintln!("identify: resposta é o eco do pedido — não é identidade");
            return ExitCode::FAILURE;
        }
    };
    for line in decoded.render() {
        println!("{line}");
    }
    println!("payload         : {}", hex(&reply[..12]));
    if decoded.layout == ident::Layout::Foreign {
        println!(
            "nota            : layout não documentado; só os campos marcados acima são \
             justificados, o resto fica como desconhecido"
        );
    }
    ExitCode::SUCCESS
}

/// `probe-sweep VID PID [--opcodes ...]` — read-only sweep of GET opcodes.
///
/// Write opcodes are rejected here, before the device is opened, so an
/// accidental `0x07` can never reach the keyboard.
fn probe_sweep_cmd(args: &[String]) -> ExitCode {
    let vid = args.first().and_then(|s| parse_id(s));
    let pid = args.get(1).and_then(|s| parse_id(s));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!(
            "usage: epomaker probe-sweep VID PID [--opcodes 8f,80,87] [--settle-ms N] \
             [--gap-ms N] [--wait-ms N] [--stop-on-deaf] [--out PATH]"
        );
        return ExitCode::FAILURE;
    };

    let opcodes = match flag(args, "--opcodes") {
        Some(text) => match probe::parse_opcodes(text) {
            Ok(opcodes) => opcodes,
            Err(e) => {
                eprintln!("opcodes: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => probe::default_opcodes(),
    };

    // Hard stop before any HID access: only reads are allowed.
    let writes = probe::refused_writes(&opcodes);
    if !writes.is_empty() {
        let listed: Vec<String> = writes.iter().map(|code| format!("0x{code:02x}")).collect();
        eprintln!(
            "recusado(s): {} — fora da allowlist de leitura; nada foi enviado à placa",
            listed.join(", ")
        );
        eprintln!("leitura permitida: {}", allowed_list());
        return ExitCode::from(2);
    }

    let options = probe::Options {
        opcodes,
        settle_ms: number_flag(args, "--settle-ms").unwrap_or(40),
        gap_ms: number_flag(args, "--gap-ms").unwrap_or(120),
        wait_ms: number_flag(args, "--wait-ms").unwrap_or(30_000),
        stop_on_deaf: has_flag(args, "--stop-on-deaf"),
    };
    let report_id = flag(args, "--report-id")
        .and_then(|v| parse_id(&v))
        .unwrap_or(0) as u8;

    let mut channel = match probe::TransportChannel::open(vid, pid) {
        Ok(channel) => channel,
        Err(e) => {
            eprintln!("open: {e}");
            return ExitCode::FAILURE;
        }
    };
    channel.set_report_id(report_id);

    eprintln!(
        "probe-sweep: aguardando 0x8F por até {} ms antes de sondar {} opcode(s)",
        options.wait_ms,
        options.opcodes.len()
    );
    let sweep = probe::sweep(&mut channel, &options);
    let json = probe::to_json(vid, pid, &sweep, &options);

    match flag(args, "--out") {
        Some(path) => {
            if let Err(e) = std::fs::write(path, &json) {
                eprintln!("não consegui gravar {path}: {e}");
                return ExitCode::FAILURE;
            }
            println!("json gravado em {path}");
        }
        None => println!("{json}"),
    }

    println!(
        "resumo: {} sonda(s), {} resposta(s), {} eco(s), {} timeout(s), {} recusada(s)",
        sweep.frames.len(),
        sweep.answered(),
        sweep.echoes(),
        sweep.timeouts(),
        sweep.refused()
    );
    for frame in &sweep.frames {
        println!(
            "  {:<6} {:02x} {:<16} {}",
            frame.opcode.to_string() + "h",
            frame.opcode,
            frame.name.unwrap_or("-"),
            frame.outcome.label()
        );
    }
    if let Some(reason) = &sweep.aborted {
        eprintln!("INTERROMPIDO: {reason}");
        return ExitCode::FAILURE;
    }
    if sweep.answered() == 0 {
        eprintln!("nenhum opcode respondeu de verdade");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn number_flag(args: &[String], name: &str) -> Option<u64> {
    flag(args, name).and_then(|value| value.parse::<u64>().ok())
}

fn allowed_list() -> String {
    probe::READ_OPCODES
        .iter()
        .map(|(code, _)| format!("{code:02x}"))
        .collect::<Vec<_>>()
        .join(",")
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
                println!(
                    "target  : {}",
                    match st[6] {
                        1 => "keyboard",
                        2 => "mouse",
                        3 => "both",
                        _ => "none",
                    }
                );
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

/// `backup VID PID --out PATH [--note TEXT] [--plan]`: captura e grava.
fn backup_cmd(args: &[String]) -> ExitCode {
    let ids = positional_ids(args);
    let (vid, pid) = match ids {
        Some(ids) => ids,
        None => {
            eprintln!("usage: epomaker backup VID PID --out PATH [--note TEXT] [--plan]");
            return ExitCode::FAILURE;
        }
    };
    let note = flag(args, "--note").unwrap_or("captura via epomaker backup");
    let family = match family_flag(args) {
        Ok(family) => family,
        Err(e) => return fail(e),
    };
    if has_flag(args, "--plan") {
        return match run_backup_plan(vid, pid, family) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(e),
        };
    }
    let out = match flag(args, "--out") {
        Some(path) => path,
        None => {
            eprintln!("backup exige --out PATH");
            return ExitCode::FAILURE;
        }
    };
    match run_backup(vid, pid, std::path::Path::new(out), note, family) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

/// Plano de captura: as regiões e os opcodes de leitura, sem abrir dispositivo
/// nem gravar arquivo. Funciona para as quatro famílias.
fn run_backup_plan(vid: u16, pid: u16, family: Option<BoardFamily>) -> Result<(), CliError> {
    let board = Board::from_registry_with_family(vid, pid, family)?;
    let prov = epomaker_ops::provider(board.family()?);
    for line in epomaker_ops::render_capture_plan(prov.as_ref(), &board.model) {
        println!("{line}");
    }
    println!(
        "dry-run: nada foi lido nem gravado; sem --plan o backup desta placa vai para {}",
        board.backup_path().display()
    );
    Ok(())
}

fn run_backup(
    vid: u16,
    pid: u16,
    out: &std::path::Path,
    note: &str,
    family: Option<BoardFamily>,
) -> Result<(), CliError> {
    let board = Board::from_registry_with_family(vid, pid, family)?;
    let fam = board.family()?;
    if fam.royuan().is_some() {
        let mut keyboard = epomaker_hw::HidKeyboard::open(vid, pid)?;
        let report = wp::capture(&mut keyboard, &board, out, note)?;
        println!("backup gravado em {}", report.path.display());
        if let Some(archived) = &report.archived {
            println!("cópia para o apply em {}", archived.display());
        }
        println!(
            "resumo: {} páginas, {} slots, {} perfis, iluminação {:02x}{:02x}{:02x}",
            report.pages,
            report.slots,
            report.profiles,
            report.lighting[0],
            report.lighting[1],
            report.lighting[2]
        );
        println!(
            "identidade: {} {} [{}]",
            board.usb(),
            board.model,
            board.variant
        );
        return Ok(());
    }

    let mut backend = open_region_backend(&board)?;
    let report = rp::capture_region(&mut *backend, &board, out, note)?;
    println!(
        "backup por região gravado em {} ({}: {} regiões, {} suportadas)",
        report.path.display(),
        report.family.label(),
        report.regions,
        report.supported
    );
    if let Some(archived) = &report.archived {
        println!("cópia para o apply em {}", archived.display());
    }
    for reason in &report.unsupported {
        println!("  não suportada nesta família: {reason}");
    }
    println!(
        "identidade: {} {} [{}]",
        board.usb(),
        board.model,
        board.family()?.label()
    );
    Ok(())
}

/// `diff PATH_A PATH_B`: mudanças semânticas e contagens.
fn diff_cmd(args: &[String]) -> ExitCode {
    let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if paths.len() != 2 {
        eprintln!("usage: epomaker diff PATH_A PATH_B");
        return ExitCode::FAILURE;
    }
    match rp::diff_any(
        std::path::Path::new(paths[0]),
        std::path::Path::new(paths[1]),
    ) {
        Ok(report) => {
            println!("{}", report.render());
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

/// `restore PATH [--plan|--yes] [VID PID]`: plano por padrão, escrita só com
/// `--yes`.
fn restore_cmd(args: &[String]) -> ExitCode {
    let path = match args.first() {
        Some(path) if !path.starts_with("--") => path,
        _ => {
            eprintln!("usage: epomaker restore PATH [--plan|--yes] [VID PID]");
            return ExitCode::FAILURE;
        }
    };
    let ids = positional_ids(&args[1..]);
    let plan_only = has_flag(args, "--plan");
    let yes = has_flag(args, "--yes") && !plan_only;
    let family = match family_flag(args) {
        Ok(family) => family,
        Err(e) => return fail(e),
    };
    match run_restore_cli(std::path::Path::new(path), ids, yes, family) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

fn run_restore_cli(
    path: &std::path::Path,
    ids: Option<(u16, u16)>,
    yes: bool,
    family: Option<BoardFamily>,
) -> Result<(), CliError> {
    let board = match ids {
        Some((vid, pid)) => Board::from_registry_with_family(vid, pid, family)?,
        None => match detect_board_with_family(family) {
            Ok(board) => board,
            Err(no_device) => match rp::load_region(path) {
                // Dry-run a partir do arquivo: a identidade do próprio backup
                // basta para achar a família e o conjunto de regiões.
                Ok(backup) => Board::for_family(
                    backup.identity.vendor_id,
                    backup.identity.product_id,
                    backup.identity.model,
                    backup.family,
                ),
                Err(_) => return Err(no_device),
            },
        },
    };
    if board.family()?.royuan().is_some() {
        let mut keyboard = epomaker_hw::HidKeyboard::open(board.vendor_id, board.product_id)?;
        let outcome = wp::run_restore(&mut keyboard, &board, path, yes)?;
        let rendered = if outcome.applied.is_some() {
            outcome.report.render_applied()
        } else {
            outcome.report.render()
        };
        println!("{rendered}");
        match &outcome.applied {
            Some(applied) => println!(
                "restore aplicado: {} escrita(s), {} página(s) conferidas{}",
                applied.writes,
                applied.pages_verified,
                if applied.lighting {
                    ", iluminação incluída"
                } else {
                    ""
                }
            ),
            None => println!(
                "dry-run: nada foi escrito; use --yes para aplicar em {}",
                board.usb()
            ),
        }
        println!("alvo: {}", outcome.target.display());
        return Ok(());
    }

    // Caminho por região. Sem --yes não abre dispositivo: o plano sai do
    // arquivo + provedor, e o conjunto de regiões é conferido antes.
    if !yes {
        let report = rp::plan_only(path, &board)?;
        println!("{}", report.render());
        println!(
            "dry-run: nada foi escrito; use --yes para aplicar em {}",
            board.usb()
        );
        println!("alvo: {}", path.display());
        return Ok(());
    }
    let mut backend = open_region_backend(&board)?;
    let outcome = rp::run_region_restore(&mut *backend, &board, path, yes)?;
    println!("{}", outcome.report.render_applied());
    if let Some(applied) = &outcome.applied {
        println!(
            "restore por região aplicado ({}): {} escrita(s), {} região(ões) conferidas{}",
            outcome.family.label(),
            applied.writes,
            applied.regions_verified,
            if applied.unsupported.is_empty() {
                String::new()
            } else {
                format!(
                    ", não suportadas registradas: {}",
                    applied.unsupported.join(", ")
                )
            }
        );
    }
    println!("alvo: {}", outcome.target.display());
    Ok(())
}

/// `apply --keymap LAYER:INDEX:VALUE [--profile N] [--backup PATH] [--yes]`.
fn apply_cmd(args: &[String]) -> ExitCode {
    let keymap = match flag(args, "--keymap") {
        Some(value) => value,
        None => {
            eprintln!("apply exige --keymap CAMADA:INDICE:VALOR (ex.: base:12:hid:04)");
            return ExitCode::FAILURE;
        }
    };
    let profile = match flag(args, "--profile") {
        Some(text) => match text.parse::<u8>() {
            Ok(value) => value,
            Err(_) => {
                eprintln!("--profile inválido: {text}");
                return ExitCode::FAILURE;
            }
        },
        None => 0,
    };
    let ids = positional_ids(args);
    let plan_only = has_flag(args, "--plan");
    let yes = has_flag(args, "--yes") && !plan_only;
    let family = match family_flag(args) {
        Ok(family) => family,
        Err(e) => return fail(e),
    };
    let backup = flag(args, "--backup").map(std::path::PathBuf::from);
    let board = match ids {
        Some((vid, pid)) => match Board::from_registry_with_family(vid, pid, family) {
            Ok(board) => board,
            Err(e) => return fail(e),
        },
        None => match detect_board_with_family(family) {
            Ok(board) => board,
            Err(e) => return fail(e),
        },
    };
    match board.family() {
        Ok(fam) if fam.royuan().is_some() => {
            let spec = match wp::parse_spec(keymap, profile) {
                Ok(spec) => spec,
                Err(e) => return fail(e),
            };
            match run_apply_cli(&spec, board, backup, yes) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(e),
            }
        }
        Ok(fam) => {
            let edit = match rp::parse_region_keymap(keymap, fam) {
                Ok(edit) => edit,
                Err(e) => return fail(e),
            };
            let backup_path = backup.unwrap_or_else(|| board.backup_path());
            if !yes {
                let state = if backup_path.exists() {
                    "presente"
                } else {
                    "ausente"
                };
                println!("backup da placa: {} ({state})", backup_path.display());
            }
            let mut backend = match open_region_backend(&board) {
                Ok(backend) => backend,
                Err(e) => return fail(e),
            };
            match rp::run_region_apply(&mut *backend, &board, &edit, &backup_path, yes) {
                Ok(outcome) => {
                    let rendered = if outcome.applied.is_some() {
                        outcome.report.render_applied()
                    } else {
                        outcome.report.render()
                    };
                    println!("{rendered}");
                    match &outcome.applied {
                        Some(applied) => println!(
                            "apply por região aplicado: {} escrita(s), {} região conferida(s)",
                            applied.writes, applied.regions_verified
                        ),
                        None => println!(
                            "dry-run: nada foi escrito; use --yes para aplicar em {}",
                            board.usb()
                        ),
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        Err(e) => fail(e),
    }
}

fn run_apply_cli(
    spec: &wp::KeymapSpec,
    board: Board,
    backup: Option<std::path::PathBuf>,
    yes: bool,
) -> Result<(), CliError> {
    let backup_path = backup.unwrap_or_else(|| board.backup_path());
    if !yes {
        let state = if backup_path.exists() {
            "presente"
        } else {
            "ausente"
        };
        println!("backup da placa: {} ({state})", backup_path.display());
    }
    let mut keyboard = epomaker_hw::HidKeyboard::open(board.vendor_id, board.product_id)?;
    let outcome = wp::run_keymap_apply(&mut keyboard, &board, spec, &backup_path, yes)?;
    let rendered = if outcome.applied.is_some() {
        outcome.report.render_applied()
    } else {
        outcome.report.render()
    };
    println!("{rendered}");
    match &outcome.applied {
        Some(applied) => println!(
            "apply aplicado: {} escrita(s), {} página(s) conferidas, {} slot(s)",
            applied.writes, applied.pages_verified, applied.slots
        ),
        None => println!(
            "dry-run: nada foi escrito; use --yes para aplicar em {}",
            board.usb()
        ),
    }
    Ok(())
}

fn detect_board_with_family(family: Option<BoardFamily>) -> Result<Board, CliError> {
    let registry = Registry::embedded();
    let interfaces = epomaker_hid::discovery::enumerate()
        .map_err(|e| CliError::Usage(format!("não consigo enumerar HID: {e}")))?;
    let mut boards: Vec<Board> = Vec::new();
    for interface in &interfaces {
        if registry
            .by_usb_ids(interface.vendor_id, interface.product_id)
            .is_empty()
        {
            continue;
        }
        if let Ok(board) = Board::from_registry_with_family(
            interface.vendor_id,
            interface.product_id,
            family,
        ) {
            if !boards
                .iter()
                .any(|b| b.vendor_id == board.vendor_id && b.product_id == board.product_id)
            {
                boards.push(board);
            }
        }
    }
    match boards.len() {
        1 => Ok(boards.remove(0)),
        0 => Err(CliError::Usage(
            "nenhuma placa conhecida conectada; passe VID PID explicitamente".to_string(),
        )),
        _ => Err(CliError::Usage(format!(
            "mais de uma placa conectada ({}); passe VID PID explicitamente",
            boards.iter().map(Board::usb).collect::<Vec<_>>().join(", ")
        ))),
    }
}

/// `--family` como `BoardFamily`, recusando valor desconhecido.
fn family_flag(args: &[String]) -> Result<Option<BoardFamily>, CliError> {
    match flag(args, "--family") {
        None => Ok(None),
        Some(text) => BoardFamily::parse(text).map(Some).ok_or_else(|| {
            CliError::Usage(format!(
                "--family desconhecida: `{text}`; use yc500, gen2, via ou ruilianwei"
            ))
        }),
    }
}

/// Backend por região da placa.
///
/// O transporte HID dedicado de VIA e 睿联威 não vive nesta crate; até ele
/// existir, o caminho real é recusado com uma mensagem explícita e o backend
/// simulado pode ser pedido por `EPOMAKER_SIM=1` (ou `EPOMAKER_SIM_FAMILY`),
/// que é o que os testes de aceitação usam.
fn open_region_backend(
    board: &Board,
) -> Result<Box<dyn epomaker_ops::RegionBackend>, CliError> {
    let family = board.family()?;
    let sim = std::env::var_os("EPOMAKER_SIM").is_some()
        || std::env::var_os("EPOMAKER_SIM_FAMILY").is_some();
    if !sim {
        return Err(CliError::Usage(format!(
            "transporte HID da família {} ainda não está implementado nesta crate; \
             rode com EPOMAKER_SIM=1 para exercitar o caminho no backend simulado",
            family.label()
        )));
    }
    if let Some(want) = std::env::var_os("EPOMAKER_SIM_FAMILY") {
        let want = want.to_string_lossy();
        if BoardFamily::parse(&want) != Some(family) {
            return Err(CliError::Usage(format!(
                "EPOMAKER_SIM_FAMILY={want} não confere com a família da placa ({})",
                family.name()
            )));
        }
    }
    Ok(Box::new(epomaker_ops::RegionSim::new(family)))
}

fn fail(error: CliError) -> ExitCode {
    eprintln!("erro: {error}");
    ExitCode::FAILURE
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

/// Os dois primeiros tokens que não são flag nem valor de flag.
fn positional_ids(args: &[String]) -> Option<(u16, u16)> {
    const WITH_VALUE: [&str; 6] = [
        "--out",
        "--note",
        "--keymap",
        "--profile",
        "--backup",
        "--family",
    ];
    let mut ids = Vec::new();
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
        if let Some(id) = parse_id(arg) {
            ids.push(id);
        }
        index += 1;
    }
    match ids.as_slice() {
        [vid, pid, ..] => Some((*vid, *pid)),
        _ => None,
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
