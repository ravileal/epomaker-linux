//! `epomaker` — CLI over the extracted registry and the HID transport.
//!
//! Leitura por padrão: `catalog`, `scan`, `identify`, `status` e `snapshot`
//! emitem GET. Os comandos de escrita (`backup`, `diff`, `restore`, `apply`)
//! montam o plano primeiro e **só** tocam no teclado com `--yes`; sem a flag,
//! imprimem o dry-run e saem com sucesso.

use std::process::ExitCode;

use epomaker_cli::{
    identify as ident, perkey_cmd, probe, read_plan as rplan, royuan_region, watch as watch_client,
};
use epomaker_hid::{op, Relay, Transport, REPORT_LEN};
use epomaker_ops::BoardFamily;
use epomaker_registry::{Family, Registry};

use crate::board::Board;
use crate::error::CliError;
use crate::region_path as rp;
use crate::write_path as wp;

mod board;
mod advanced_cmd;
mod effects_cmd;
mod error;
mod extras_cmd;
mod fields_cmd;
mod fnread;
mod keycode_cmd;
mod kmread;
mod lighting_cmd;
mod macro_cmd;
mod magnetic_cli;
mod mouse_cmd;
mod pan1080_cmd;
mod profile_cmd;
mod profile_ops;
mod settings_cmd;
mod slotwrite;
mod stream_cmd;
mod screen_cmd;
mod region_path;
mod snapshot;
mod wireless_cmd;
mod write_path;

const USAGE: &str = "\
epomaker — EPOMAKER / ROYUAN keyboard tooling

USAGE:
    epomaker catalog [family]     list the embedded device registry
    epomaker families             count devices per OEM protocol stack
    epomaker fields [MODEL] [--json] [--check]
                                  the 34 vendor record fields for one model:
                                  value, origin and the dry-run command that
                                  writes it; null prints as null, never zero
    epomaker discover             enumerate HID and resolve every known model
    epomaker protocol             show the named command tables
    epomaker scan                 enumerate HID devices and resolve them
    epomaker identify [VID PID]   identify a board (relay flow if wireless)
    epomaker raw VID PID OPCODE [HEX] [--session] [--report-id N] [--settle MS]
                                  send one frame and show the reply verbatim,
                                  flagging a frame that is just our own echo
    epomaker probe-sweep VID PID [--opcodes 8f,80,87] [--settle-ms N] [--gap-ms N]
                        [--wait-ms N] [--stop-on-deaf] [--out PATH] [--report-id N]
                        [--family F|--catalogue] [--plan-only] [--candidate N]
                        [--frame HEX] [--list-candidates] [--resume-after-timeout]
                        [--resume-wait-ms N]
                                  read-only frame sweep. The opcode list comes
                                  from royuan-codec's read_plan when the board is
                                  gen2, from the region model otherwise, and
                                  from the fixed catalogue list when --family is
                                  absent and the USB pair is unknown; --opcodes
                                  overrides all three and --catalogue forces the
                                  fixed list. --plan-only prints the plan and
                                  exits without touching HID, --list-candidates
                                  numbers every codec frame, --candidate N probes
                                  one of them and --frame HEX probes arbitrary
                                  read bytes. --resume-after-timeout waits for
                                  0x8F again after a timeout instead of stopping
                                  the plan.
    epomaker watch [--socket PATH] [--json] [--count N]
                                  subscribe to epomakerd's watch.subscribe and
                                  print the snapshot and every event until
                                  Ctrl-C (or N events)
    epomaker status [VID PID]     read 2.4G receiver status frame
    epomaker keycode list [--category C] [--json]
    epomaker keycode show NAME [--family gen2|yc500] [--profile N] [--slot N]
                               [--os win|mac|android|ios] [--json]
                                  tabela de keycodes de firmware do vendor e o
                                  frame de um slot em dry-run (sem HID); recusa
                                  nome desconhecido e valor fora de faixa

    epomaker backup VID PID --out PATH [--note TEXT] [--family F] [--plan]
                                  capture every region, write a backup
    epomaker diff PATH_A PATH_B   semantic changes between two backups
    epomaker restore PATH [--plan|--yes] [VID PID] [--family F]
                                  print the restore plan; --yes applies it
    epomaker apply --keymap LAYER:INDEX:VALUE [--profile N] [--backup PATH]
                   [--plan|--yes] [VID PID] [--family F]
                                  remap one key; dry-run without --yes
    epomaker profile VID PID [--set N] [--plan|--yes] [--family F]
                                  read the active profile (GET_PROFILE) or switch
                                  it with one frame (SET_PROFILE)
    epomaker profile-copy VID PID --from N --to M [--plan|--yes] [--family F]
                                  copy the base keymap of one profile into another
                                  (8 reads, 10 writes, verify byte by byte)
    epomaker via-export VID PID --out FILE.json [--family via]
                                  read the dynamic keymap of a QMK/VIA board and
                                  write a VIA-loadable JSON, definition included
    epomaker settings VID PID [--get] [--set debounce=N] [--sleeptime=N]
                    [--autoos=N] [--kboption=HEX] [--plan|--yes] [--family F]
                                  read and write debounce, sleep timers, auto-OS
                                  and the KBOPTION block, one setting at a time
    epomaker lighting VID PID [--get]
                    [--set mode=N,speed=N,brightness=N,r=H,g=H,b=H[,flags=N]]
                    [--plan|--yes] [--family F]
                                  read and write SET_LEDPARAM (mode, speed,
                                  brightness, colour) with one frame
    epomaker light perkey VID PID --get [--out FILE] [--json] [--family F]
    epomaker light perkey VID PID --set SLOT|KEY=RRGGBB [--verify] [--yes] [--family F]
    epomaker light perkey VID PID --restore FILE [--verify] [--yes] [--family F]
    epomaker light perkey VID PID --one-key-probe SLOT|KEY=RRGGBB --yes [--family F]
                                  the per-key colour layer: LOAD_CUSTOM_LAYER
                                  (0x8C) reads exactly seven pages (126 × 3
                                  bytes) and names every slot the HE65 V2 table
                                  knows; --set plans the SAVE_CUSTOM_LAYER
                                  (0x0C) frames with opcode, pages, checksum and
                                  a byte diff against the layer just read, and
                                  only writes with --yes; --verify re-reads the
                                  seven pages and restores the in-memory
                                  snapshot on divergence (ok/restaurado/falhou);
                                  --restore rewrites from a --out file;
                                  --one-key-probe does read/write/re-read/restore
                                  in one run. Every write is preceded by a full
                                  read; no write without --yes.
    epomaker effects [gen2|yc500|all]
                                  the vendor's mode and side-light tables: wire
                                  id, vendor key, EN and ZH label per family
    epomaker sled VID PID [--get]
                    [--set effect=NAME|ID,speed=N,brightness=N[,option=N]
                          [,dazzle=0|1][,color=RRGGBB]]
                    [--plan|--yes] [--family F]
                                  read and write SET_SLEDPARAM (side light) with
                                  the family's own effect table; one frame
    epomaker extras VID PID <info|magnetism|kboption|report-rate|gif|weather|sku|
                        sync-color|screen-read|macro-legacy> [--plan|--yes]
                                  Onda B: o bloco magnético (0x1B/0x1C/0x1E/0x1D),
                                  as versões de painel (0xAD/0xAE), o bitfield do
                                  yc500 (0x06/0x86), a taxa (0x03/0x83, 0x04/0x84),
                                  o GIF por tecla, a previsão do OLED, o SKU, a cor
                                  sincronizada e a leitura de quadro. Plano e hex
                                  sem --yes; a blocklist é checada antes de tudo.
    epomaker wireless channels [--json]
                                  os cinco canais Bluetooth e os destinos 2.4G,
                                  wired, ciclo e pareamento, com os bytes 0x0E
    epomaker wireless status VID PID [--json]
                                  lê 0x8F (só GET) e mostra o byte de conexão
                                  cru: o fornecedor o lê e não o interpreta
    epomaker wireless plan --channel 1..5 | --pair 24g|bt
                           | --target 24g|wired|cycle|bt1..bt5
                           [--slot N] [--profile N] [--layer base|fn]
                           [--os win|mac|ios|android] [--family gen2|yc500]
                                  não há frame de troca de canal: imprime o
                                  slot 0x0E e o frame de slot write (dry-run)
    epomaker magnetic read [VID PID] [--key N] [--json]
                          [--precision 0.01|0.005|0.001]
                                  read the 0xE5 magnetic block per key: travel and
                                  every millimetre field the model carries, in mm,
                                  with the precision and the key count
    epomaker magnetic plan [VID PID] --key N --travel MM [--lift MM]
                          [--rt-press MM] [--rt-lift MM] [--dynamic MM]
                          [--backup PATH] [--precision P]
                                  print the plan without writing: before and after
                                  in mm, the raw wire count, the 0x65 frames in
                                  hex of the pages that change, and the page
                                  total. The baseline is always a read - the live
                                  0xE5 block, or the blob of an explicit --backup
                                  file - and the plan prints which one. A failed or
                                  empty read is refused: no plan, no frame
    epomaker magnetic set [VID PID] --key N --travel MM ... --yes
                                  capture the block, save a Magnetic-region backup
                                  before the first frame, then write only the
                                  pages that change (10 ms before, 5 ms between
                                  pages, 100 ms after), read back and compare per
                                  key. Without --yes: plan only, exit 2
    epomaker magnetic restore --backup PATH [VID PID] [--yes]
                                  restore the magnetic region through the region
                                  restore path (Restored/FillerNormalized/
                                  Unverifiable/Skipped)
    epomaker advanced combo K1 K2 [K3] | dks ... | travel MM | dpi N
                                  combo/DKS/travel/DPI dry-runs: build the bytes
                                  and print them, never open HID
    epomaker pan1080 VID PID [--device-id N]
                                  resolve a Pan1080 mouse in the catalogue and
                                  print the read plan from pan1080-codec; opens
                                  nothing and sends nothing (no write path)
    epomaker mouse VID PID [--get] [--set CHAVE=VALOR ...] [--plan|--yes]
                           [--profile N] [--family F] [--dpi-min N] [--dpi-max N]
                           [--dpi-step N] [--sensor NOME] [--gap-ms N]
                                  read and write DPI stages, polling rate, key
                                  response, motion sync, angle tune, always fire,
                                  lift-off, debounce, wheel release, line
                                  correction, ripple, kill mode, receiver LED and
                                  the onboard profile — one frame per change
    epomaker macro VID PID [--list] [--show N] [--set N --text 'LINHA']
                           [--delete N] [--plan|--yes] [--profile N] [--family F]
                                  list, show, write and delete macros through the
                                  codec's text model; --delete is local-only
                                  (the vendor has no erase frame)
    epomaker fn-read VID PID [--profile N] [--page N] [--os win|mac|ios|android]
                             [--family F] [--plan]
                                  read the Fn layer with the sealed 0x90 frame and
                                  print the decoded slots
    epomaker music VID PID [--family F] [--duration S] [--device SINK] [--fps N]
                           [--gain N] [--tilt N] [--contrast N] [--release N]
                           [--min-db N] [--max-db N] [--attack-frames N]
                           [--plan|--yes] [--json]
    epomaker music --list-devices [--json]
                                  capture the sink monitor and send rhythm frames
                                  (52 59 0D, 64 B) until --duration; --list-devices
                                  lists the Pulse/PipeWire sources; without --yes
                                  shows the first frame and writes nothing
    epomaker screen-sync VID PID [--monitor N] [--fps N] [--duration S]
                                 [--plan|--yes]
                                  capture the screen, reduce it to the average
                                  colour and send the 14 01 frame; reports the
                                  portal/X11 backend and the effective rate
    epomaker oled-panel VID PID [--family F] [--mount /] [--once|--interval S]
                                [--plan|--yes] [--json]
                                  sample CPU/RAM/disk/net/temperature into the
                                  0x22 panel frame; --once measures and exits
    epomaker screen VID PID --image PATH [--format rgb565|rgb888] [--page-ms N]
                          [--plan|--yes]
    epomaker screen VID PID --animation DIR --delay-ms N [--plan|--yes]
    epomaker screen VID PID --clock|--clear|--language zh|en|ja
                          |--brightness N|--effect N [--plan|--yes]
                                  upload an image or animation to the 0x25/0x29
                                  panel channel, or send one panel command;
                                  --plan prints the first and last pages in hex
    epomaker regions              region-by-family matrix (supported/why not)

--plan always wins over --yes: it names each region and each opcode and writes
nothing. --family F overrides the family when the catalogue is ambiguous:
  yc500 | gen2 | via | ruilianwei. Without it, a board that resolves to more
than one family is refused before anything is read or written.

probe-sweep never sends a write: only the read allowlist is accepted, and the
plan is built from royuan-codec's read_plan (gen2) or the region model, filtered
by that same allowlist before anything is sent (exit 2 otherwise). It waits up to
--wait-ms for 0x8F to answer before the first probe, sleeps --gap-ms between
frames, and --out writes the JSON map even when the sweep aborts. A timeout
stops the plan, says the board is deaf and tells you to replug, and records the
state in the JSON (deaf, deafAt, deafMessage) — exit 3. --resume-after-timeout
waits --resume-wait-ms (default: --wait-ms) and only continues if 0x8F answers
again. --stop-on-deaf also aborts on the echo signature (our own frame back,
what the HE65 V2 does after a GET burst); it and --resume-after-timeout are
mutually exclusive. One frame can be picked instead of the plan: --candidate N
(list them all with --list-candidates) or --frame e5 07 00, a raw read frame
judged by the opcode behind an optional 0xAA transport prefix.

Writes NEVER happen without --yes. Every write path requires a backup file on
disk for the connected board and prints the exact opcodes it will send.
--keymap VALUE forms: hid:04, consumer:00E9, macro:1,3, raw:0A010000.
backup, diff, restore and apply use the region model for all four families,
including ROYUAN: the captured set has six regions and per_key_lighting is one
of them. The old ROYUAN page path stays available behind --legacy-pages (or
EPOMAKER_LEGACY_PAGES=1) and never captures per-key colour; the command prints
which path it used.
VID/PID accept hex (3151) or 0x-prefixed form.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");

    match cmd {
        "catalog" | "list" => list(args.get(1).map(String::as_str)),
        "families" => families(),
        "fields" => fields_cmd::cli(&args[1..]),
        "discover" => discover(),
        "protocol" => protocol(),
        "variants" => variants_cmd(&args[1..]),
        "snapshot" => with_ids(&args[1..], snapshot_cmd),
        "scan" => scan(),
        "identify" => with_ids(&args[1..], identify),
        "raw" => raw_cmd(&args[1..]),
        "keymap-read" => keymap_read_cmd(&args[1..]),
        "slot-write" => slot_write_cmd(&args[1..]),
        "probe-sweep" => probe_sweep_cmd(&args[1..]),
        "watch" => watch_cmd(&args[1..]),
        "status" => with_ids(&args[1..], status),
        "backup" => backup_cmd(&args[1..]),
        "diff" => diff_cmd(&args[1..]),
        "restore" => restore_cmd(&args[1..]),
        "apply" => apply_cmd(&args[1..]),
        "profile" => profile_cmd_cli(&args[1..]),
        "profile-copy" => profile_copy_cli(&args[1..]),
        "via-export" => profile_ops::export_cli(&args[1..]),
        "settings" => settings_cmd_cli(&args[1..]),
        "lighting" => lighting_cmd_cli(&args[1..]),
        "light" => light_cli(&args[1..]),
        "effects" => effects_cmd::effects_cli(&args[1..]),
        "sled" => royuan_cmd(&args[1..], effects_cmd::sled_cli),
        "magnetic" => magnetic_cli::cli(&args[1..]),
        "advanced" => advanced_cmd::cli(&args[1..]),
        "extras" => royuan_cmd(&args[1..], extras_cmd::cli),
        "wireless" => wireless_cmd::cli(&args[1..]),
        "mouse" => mouse_cmd::cli(&args[1..]),
        "pan1080" => pan1080_cmd::cli(&args[1..]),
        "keycode" => keycode_cmd::cli(&args[1..]),
        "macro" => royuan_cmd(&args[1..], macro_cmd::cli),
        "fn-read" => royuan_cmd(&args[1..], fnread::cli),
        "music" => stream_cmd::music_cmd(&args[1..]),
        "screen-sync" => stream_cmd::screen_cmd(&args[1..]),
        "oled-panel" => stream_cmd::oled_cmd(&args[1..]),
        "screen" => screen_cmd::cli(&args[1..]),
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
        eprintln!(
            "usage: epomaker raw VID PID OPCODE [HEX] [--session] [--report-id N] [--settle MS]"
        );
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

/// `keymap-read VID PID [--profile N] [--son N] [--gap-ms N]` — the whole
/// keymap in one session, because the board stops answering between sessions.
fn keymap_read_cmd(args: &[String]) -> ExitCode {
    let vid = args.first().and_then(|s| parse_id(s));
    let pid = args.get(1).and_then(|s| parse_id(s));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!("usage: epomaker keymap-read VID PID [--profile N] [--son N] [--gap-ms N]");
        return ExitCode::FAILURE;
    };
    let profile = flag_value(args, "--profile")
        .and_then(|v| parse_id(&v))
        .unwrap_or(0) as u8;
    let son = flag_value(args, "--son")
        .and_then(|v| parse_id(&v))
        .unwrap_or(0) as u8;
    let gap = flag_value(args, "--gap-ms")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(20);
    match kmread::run(vid, pid, profile, son, gap) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `slot-write VID PID --slot N [--profile N] [--value HEX] [--restore HEX] [--yes]`
fn slot_write_cmd(args: &[String]) -> ExitCode {
    let vid = args.first().and_then(|s| parse_id(s));
    let pid = args.get(1).and_then(|s| parse_id(s));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!("usage: epomaker slot-write VID PID --slot N [--profile N] [--value HEX4] [--restore HEX4] [--yes]");
        return ExitCode::FAILURE;
    };
    let parse_value = |t: &str| -> Option<[u8; 4]> {
        let clean: String = t.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        let bytes: Vec<u8> = (0..clean.len() / 2)
            .filter_map(|i| u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16).ok())
            .collect();
        if bytes.len() == 4 {
            Some([bytes[0], bytes[1], bytes[2], bytes[3]])
        } else {
            None
        }
    };
    let slot = flag_value(args, "--slot")
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(12);
    let profile = flag_value(args, "--profile")
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(0);
    let Some(value) = flag_value(args, "--value").and_then(|v| parse_value(&v)) else {
        eprintln!("--value HEX é obrigatório (ex.: 00000a00)");
        return ExitCode::FAILURE;
    };
    let restore = flag_value(args, "--restore").and_then(|v| parse_value(&v));
    match slotwrite::run(vid, pid, slot, profile, value, restore, has_flag(args, "--yes")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

/// `profile`, `settings` e `lighting`: os três comandos de configuração
/// compartilham a mesma disciplina (plano primeiro, `--yes` para escrever) e o
/// mesmo resolvedor de família.
fn profile_cmd_cli(args: &[String]) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        print!("{}", profile_cmd::HELP);
        return ExitCode::SUCCESS;
    }
    let parsed = match profile_cmd::parse(args) {
        Ok(parsed) => parsed,
        Err(error) => return cfg_fail(error),
    };
    let family = match royuan_family(parsed.vid, parsed.pid, args) {
        Ok(family) => family,
        Err(error) => return fail(error),
    };
    match profile_cmd::run(
        parsed.vid,
        parsed.pid,
        family,
        parsed.set,
        parsed.plan_only,
        parsed.yes,
    ) {
        Ok(outcome) => cfg_exit(outcome),
        Err(error) => cfg_fail(error),
    }
}

/// `profile-copy`: a keymap de um perfil no outro, plano primeiro.
fn profile_copy_cli(args: &[String]) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        print!("{}", profile_ops::COPY_HELP);
        return ExitCode::SUCCESS;
    }
    let parsed = match profile_ops::parse_copy(args) {
        Ok(parsed) => parsed,
        Err(error) => return cfg_fail(error),
    };
    let family = match royuan_family(parsed.vid, parsed.pid, args) {
        Ok(family) => family,
        Err(error) => return fail(error),
    };
    match profile_ops::run_copy(parsed.vid, parsed.pid, family, &parsed) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => cfg_fail(error),
    }
}

fn settings_cmd_cli(args: &[String]) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        print!("{}", settings_cmd::HELP);
        return ExitCode::SUCCESS;
    }
    let parsed = match settings_cmd::parse(args) {
        Ok(parsed) => parsed,
        Err(error) => return cfg_fail(error),
    };
    let family = match royuan_family(parsed.vid, parsed.pid, args) {
        Ok(family) => family,
        Err(error) => return fail(error),
    };
    match settings_cmd::run(parsed.vid, parsed.pid, family, &parsed) {
        Ok(outcome) => cfg_exit(outcome),
        Err(error) => cfg_fail(error),
    }
}

fn lighting_cmd_cli(args: &[String]) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        print!("{}", lighting_cmd::HELP);
        return ExitCode::SUCCESS;
    }
    let parsed = match lighting_cmd::parse(args) {
        Ok(parsed) => parsed,
        Err(error) => return cfg_fail(error),
    };
    let family = match royuan_family(parsed.vid, parsed.pid, args) {
        Ok(family) => family,
        Err(error) => return fail(error),
    };
    match lighting_cmd::run(parsed.vid, parsed.pid, family, &parsed) {
        Ok(outcome) => cfg_exit(outcome),
        Err(error) => cfg_fail(error),
    }
}

/// Saída 3 quando alguma leitura respondeu com eco: "não suportada nesta
/// placa" não é falha de transporte, e o relatório já disse qual opcode.
fn cfg_exit(outcome: profile_cmd::Outcome) -> ExitCode {
    if outcome.unsupported.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    }
}

/// `light perkey`: a camada de cor por tecla, com leitura mínima e prova de
/// volta. O subcomando é obrigatório — `light` sozinho imprime o help.
fn light_cli(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("perkey") => perkey_cli(&args[1..]),
        _ => {
            eprintln!(
                "usage: epomaker light perkey VID PID [--get|--set|--restore|--one-key-probe] \
                 [...]\n\n{}",
                perkey_cmd::HELP
            );
            ExitCode::FAILURE
        }
    }
}

fn perkey_cli(args: &[String]) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        print!("{}", perkey_cmd::HELP);
        return ExitCode::SUCCESS;
    }
    let parsed = match perkey_cmd::parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("erro: {error}");
            return ExitCode::FAILURE;
        }
    };
    let family = match royuan_family(parsed.vid, parsed.pid, args) {
        Ok(family) => family,
        Err(error) => return fail(error),
    };
    match perkey_cmd::run_device(&parsed, family) {
        Ok(outcome) => perkey_exit(outcome),
        Err(error) => {
            eprintln!("erro: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Plano sai 0 (nada foi enviado); escrita conferida sai 0 só com veredito
/// `ok`; `restaurado` e `falhou` saem 1, e o probe idem.
fn perkey_exit(outcome: perkey_cmd::Outcome) -> ExitCode {
    if outcome.planned {
        return ExitCode::SUCCESS;
    }
    if let Some(ok) = outcome.probe_ok {
        return if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    match outcome.verdict {
        None | Some(perkey_cmd::Verdict::Ok) => ExitCode::SUCCESS,
        Some(perkey_cmd::Verdict::Restored) | Some(perkey_cmd::Verdict::Failed) => {
            ExitCode::FAILURE
        }
    }
}

fn cfg_fail(error: profile_cmd::CfgError) -> ExitCode {
    eprintln!("erro: {error}");
    ExitCode::FAILURE
}

/// A família ROYUAN da placa, do catálogo (nunca do PID).
fn royuan_family(
    vid: u16,
    pid: u16,
    args: &[String],
) -> Result<royuan_codec::Family, CliError> {
    let board = Board::from_registry_with_family(vid, pid, family_flag(args)?)?;
    let family = board.family()?;
    family.royuan().ok_or_else(|| {
        CliError::NotRoyuan(format!(
            "{} é {}: não fala nem yc500 nem gen2",
            board.usb(),
            family.label()
        ))
    })
}

/// `macro` e `fn-read` falam o ROYUAN gen2/yc500: resolvem a família pelo
/// catálogo (nunca pelo PID) antes de abrir o dispositivo.
fn royuan_cmd(
    args: &[String],
    f: fn(&[String], royuan_codec::Family) -> ExitCode,
) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        return f(args, royuan_codec::Family::Gen2);
    }
    let vid = args.first().and_then(|text| parse_id(text));
    let pid = args.get(1).and_then(|text| parse_id(text));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!("usage: epomaker {} VID PID [...]", args.first().map(String::as_str).unwrap_or(""));
        return ExitCode::FAILURE;
    };
    match royuan_family(vid, pid, args) {
        Ok(family) => f(args, family),
        Err(error) => fail(error),
    }
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let clean: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect();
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
    if has_flag(args, "--list-candidates") {
        let list = rplan::candidates();
        for item in &list {
            println!("{}", item.describe());
        }
        eprintln!(
            "{} frame(s) candidato(s); sonda um com --candidate N",
            list.len()
        );
        return ExitCode::SUCCESS;
    }

    let vid = args.first().and_then(|s| parse_id(s));
    let pid = args.get(1).and_then(|s| parse_id(s));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!(
            "usage: epomaker probe-sweep VID PID [--opcodes 8f,80,87] [--settle-ms N] \
             [--gap-ms N] [--wait-ms N] [--stop-on-deaf] [--out PATH] [--family F] \
             [--catalogue] [--plan-only] [--candidate N] [--frame HEX] \
             [--list-candidates] [--resume-after-timeout] [--resume-wait-ms N]"
        );
        return ExitCode::FAILURE;
    };

    let explicit: Option<Vec<u8>> = match flag(args, "--opcodes") {
        Some(text) => match probe::parse_opcodes(text) {
            Ok(opcodes) => Some(opcodes),
            Err(e) => {
                eprintln!("opcodes: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };

    // One frame at a time: the three selectors are exclusive.
    let frame_flag = flag(args, "--frame");
    let candidate_flag = flag(args, "--candidate");
    let chosen = [
        explicit.is_some(),
        frame_flag.is_some(),
        candidate_flag.is_some(),
    ]
    .iter()
    .filter(|used| **used)
    .count();
    if chosen > 1 {
        eprintln!("--opcodes, --frame e --candidate são exclusivos; escolha um só");
        return ExitCode::from(2);
    }

    let single: Option<probe::Request> = if let Some(text) = frame_flag {
        match probe::parse_frame(text) {
            Ok(request) => Some(request),
            Err(e) => {
                eprintln!("frame: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else if let Some(text) = candidate_flag {
        let index = match text.parse::<usize>() {
            Ok(index) if index > 0 => index,
            _ => {
                eprintln!("candidate: {text:?} não é um número (a numeração começa em 1)");
                return ExitCode::FAILURE;
            }
        };
        match rplan::candidate(index) {
            Some(item) => {
                eprintln!("candidato: {}", item.describe());
                Some(item.request())
            }
            None => {
                eprintln!(
                    "candidate {index} não existe: o plano do codec tem {} frame(s); \
                     veja --list-candidates",
                    rplan::candidates().len()
                );
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };

    let plan = match probe_plan(args, vid, pid, &explicit) {
        Ok(plan) => plan,
        Err(e) => return fail(e),
    };

    if has_flag(args, "--plan-only") {
        println!("{}", plan.render());
        return ExitCode::SUCCESS;
    }

    let requests: Vec<probe::Request> = match &single {
        Some(request) => {
            if !request.is_sealed() {
                eprintln!(
                    "aviso: byte 7 do frame é 0x{:02x}, mas o checksum de bytes 0..=6 é 0x{:02x}: \
                     a placa devolve o próprio eco e o resultado parece \"não suportado\"",
                    request.frame[7],
                    request.expected_checksum()
                );
            }
            eprintln!("frame avulso: 0x{:02x} {}", request.opcode, request.hex());
            vec![request.clone()]
        }
        None => {
            eprintln!("{}", plan.describe());
            probe::requests_from_opcodes(&plan.opcodes())
        }
    };

    // Hard stop before any HID access: only reads are allowed. With --opcodes
    // the check is on what was asked for, not on the filtered plan; a frame is
    // judged by the opcode behind its 0xAA prefix.
    let requested: Vec<u8> = match (&single, &explicit) {
        (Some(request), _) => vec![request.opcode],
        (None, Some(opcodes)) => opcodes.clone(),
        (None, None) => plan.opcodes(),
    };
    let writes = probe::refused_writes(&requested);
    if !writes.is_empty() {
        let listed: Vec<String> = writes.iter().map(|code| format!("0x{code:02x}")).collect();
        eprintln!(
            "recusado(s): {} — fora da allowlist de leitura; nada foi enviado à placa",
            listed.join(", ")
        );
        eprintln!("leitura permitida: {}", allowed_list());
        return ExitCode::from(2);
    }

    if has_flag(args, "--stop-on-deaf") && has_flag(args, "--resume-after-timeout") {
        eprintln!(
            "--stop-on-deaf e --resume-after-timeout se contradizem: um para na surdez, \
             o outro espera a placa voltar; escolha um"
        );
        return ExitCode::from(2);
    }

    let wait_ms = number_flag(args, "--wait-ms").unwrap_or(30_000);
    let options = probe::Options {
        requests,
        settle_ms: number_flag(args, "--settle-ms").unwrap_or(40),
        gap_ms: number_flag(args, "--gap-ms").unwrap_or(120),
        wait_ms,
        stop_on_deaf: has_flag(args, "--stop-on-deaf"),
        resume_after_timeout: has_flag(args, "--resume-after-timeout"),
        resume_wait_ms: number_flag(args, "--resume-wait-ms").unwrap_or(wait_ms),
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
        "probe-sweep: aguardando 0x8F por até {} ms antes de sondar {} frame(s)",
        options.wait_ms,
        options.requests.len()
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
        "resumo: {} sonda(s), {} resposta(s), {} eco(s), {} timeout(s), {} recusada(s), {} retomada(s)",
        sweep.frames.len(),
        sweep.answered(),
        sweep.echoes(),
        sweep.timeouts(),
        sweep.refused(),
        sweep.resumes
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
    if sweep.deaf {
        // Exit 3 is the replug signal: the plan stopped, nothing else was sent,
        // and the JSON carries the same state.
        eprintln!("SURDA: {}", probe::DEAF_MESSAGE);
        if let Some(opcode) = sweep.deaf_at {
            eprintln!(
                "  parou em 0x{opcode:02x}; grave o JSON, recoloque o cabo e sonda de novo \
                 (ou use --resume-after-timeout)"
            );
        }
        return ExitCode::from(3);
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

/// O plano de leitura de uma varredura, com as três origens do `probe-sweep`.
fn probe_plan(
    args: &[String],
    vid: u16,
    pid: u16,
    explicit: &Option<Vec<u8>>,
) -> Result<rplan::ReadPlan, CliError> {
    if let Some(opcodes) = explicit {
        let mut plan = rplan::ReadPlan::catalogue();
        plan.steps = opcodes
            .iter()
            .filter_map(|code| {
                probe::read_name(*code).map(|name| rplan::PlanStep {
                    opcode: *code,
                    name,
                    region: "manual",
                })
            })
            .collect();
        plan.dropped = opcodes
            .iter()
            .copied()
            .filter(|code| !probe::is_read_opcode(*code))
            .collect();
        return Ok(plan);
    }
    if has_flag(args, "--catalogue") {
        return Ok(rplan::ReadPlan::catalogue());
    }
    Ok(match family_flag(args)?.or_else(|| auto_family(vid, pid)) {
        Some(family) => rplan::ReadPlan::for_family(family),
        None => rplan::ReadPlan::catalogue(),
    })
}

/// Família de região de um par USB **só quando o catálogo é unânime**.
///
/// Serve para escolher o plano de leitura do probe-sweep sem `--family`: um par
/// que resolve para duas famílias (o 3151:5038 é yc500 e gen2) devolve `None` e
/// o sweep cai na lista fixa, em vez de sondar com os opcodes da família errada.
fn auto_family(vid: u16, pid: u16) -> Option<BoardFamily> {
    let registry = Registry::embedded();
    let mut found: Vec<BoardFamily> = Vec::new();
    for record in registry.by_usb_ids(vid, pid) {
        if let Some(family) = board::family_of_registry(record.family()) {
            if !found.contains(&family) {
                found.push(family);
            }
        }
    }
    match found.as_slice() {
        [family] => Some(*family),
        _ => None,
    }
}

/// `watch [--socket PATH] [--json] [--count N]` — assina `watch.subscribe` no
/// epomakerd e imprime o snapshot e cada evento até Ctrl-C.
fn watch_cmd(args: &[String]) -> ExitCode {
    use std::io::{BufReader, Write as _};
    use std::os::unix::net::UnixStream;

    let path = match flag(args, "--socket") {
        Some(path) => std::path::PathBuf::from(path),
        None => match std::env::var_os("EPOMAKERD_SOCKET") {
            Some(path) => std::path::PathBuf::from(path),
            None => match std::env::var_os("XDG_RUNTIME_DIR") {
                Some(runtime) => std::path::PathBuf::from(runtime)
                    .join("epomaker")
                    .join("epomakerd.sock"),
                None => {
                    eprintln!("watch: XDG_RUNTIME_DIR não está definido; passe --socket PATH");
                    return ExitCode::FAILURE;
                }
            },
        },
    };
    let json = has_flag(args, "--json");
    let count = number_flag(args, "--count").map(|n| n as usize);

    let stream = match UnixStream::connect(&path) {
        Ok(stream) => stream,
        Err(error) => {
            eprintln!("watch: não consigo conectar em {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let mut writer = match stream.try_clone() {
        Ok(writer) => writer,
        Err(error) => {
            eprintln!("watch: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = writeln!(writer, "{}", watch_client::subscribe_request(1)) {
        eprintln!("watch: não consegui enviar watch.subscribe: {error}");
        return ExitCode::FAILURE;
    }
    if let Err(error) = writer.flush() {
        eprintln!("watch: {error}");
        return ExitCode::FAILURE;
    }

    let mut reader = BufReader::new(stream);
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    match watch_client::follow(&mut reader, &mut out, json, count) {
        Ok(events) => {
            if count.is_some() {
                eprintln!("watch: {events} evento(s); encerrando por --count");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("watch: fluxo interrompido: {error}");
            ExitCode::FAILURE
        }
    }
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
            eprintln!("usage: epomaker backup VID PID --out PATH [--note TEXT] [--plan] [--allow-partial]");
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
    match run_backup(
        vid,
        pid,
        std::path::Path::new(out),
        note,
        family,
        legacy_requested(args),
        has_flag(args, "--allow-partial") || std::env::var("EPOMAKER_ALLOW_PARTIAL").is_ok(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

/// `--legacy-pages` (ou `EPOMAKER_LEGACY_PAGES=1`): força o caminho de páginas
/// ROYUAN antigo, que não conhece `per_key_lighting`.
fn legacy_requested(args: &[String]) -> bool {
    has_flag(args, "--legacy-pages")
        || matches!(
            std::env::var("EPOMAKER_LEGACY_PAGES").as_deref(),
            Ok("1") | Ok("yes") | Ok("true")
        )
}

/// Teclado do caminho de páginas: HID real, ou o dublê quando `EPOMAKER_SIM`
/// está ligado (é o que deixa o caminho legado testável sem hardware).
enum PageKeyboard {
    Sim(epomaker_ops::SimulatedKeyboard),
    Real(epomaker_hw::HidKeyboard<epomaker_hid::Transport>),
}

impl PageKeyboard {
    fn open(board: &Board, royuan: royuan_codec::Family) -> Result<Self, CliError> {
        let sim = std::env::var_os("EPOMAKER_SIM").is_some()
            || std::env::var_os("EPOMAKER_SIM_FAMILY").is_some();
        if sim {
            return Ok(PageKeyboard::Sim(epomaker_ops::SimulatedKeyboard::new(
                royuan,
            )));
        }
        Ok(PageKeyboard::Real(epomaker_hw::HidKeyboard::open(
            board.vendor_id,
            board.product_id,
        )?))
    }
}

impl epomaker_ops::Keyboard for PageKeyboard {
    fn family(&self) -> royuan_codec::Family {
        match self {
            PageKeyboard::Sim(keyboard) => epomaker_ops::Keyboard::family(keyboard),
            PageKeyboard::Real(keyboard) => epomaker_ops::Keyboard::family(keyboard),
        }
    }

    fn read_keymap_page(
        &mut self,
        at: epomaker_ops::Page,
    ) -> Result<Vec<u8>, epomaker_ops::OpError> {
        match self {
            PageKeyboard::Sim(keyboard) => keyboard.read_keymap_page(at),
            PageKeyboard::Real(keyboard) => keyboard.read_keymap_page(at),
        }
    }

    fn write_keymap_slot(
        &mut self,
        at: epomaker_ops::Slot,
        value: royuan_codec::KeySlot,
    ) -> Result<(), epomaker_ops::OpError> {
        match self {
            PageKeyboard::Sim(keyboard) => keyboard.write_keymap_slot(at, value),
            PageKeyboard::Real(keyboard) => keyboard.write_keymap_slot(at, value),
        }
    }

    fn read_fn_page(&mut self, at: epomaker_ops::Page) -> Result<Vec<u8>, epomaker_ops::OpError> {
        match self {
            PageKeyboard::Sim(keyboard) => keyboard.read_fn_page(at),
            PageKeyboard::Real(keyboard) => keyboard.read_fn_page(at),
        }
    }

    fn write_fn_page(
        &mut self,
        at: epomaker_ops::Page,
        payload: &[u8],
    ) -> Result<(), epomaker_ops::OpError> {
        match self {
            PageKeyboard::Sim(keyboard) => keyboard.write_fn_page(at, payload),
            PageKeyboard::Real(keyboard) => keyboard.write_fn_page(at, payload),
        }
    }

    fn read_ledparam(&mut self) -> Result<royuan_codec::LedParam, epomaker_ops::OpError> {
        match self {
            PageKeyboard::Sim(keyboard) => keyboard.read_ledparam(),
            PageKeyboard::Real(keyboard) => keyboard.read_ledparam(),
        }
    }

    fn write_ledparam(
        &mut self,
        value: royuan_codec::LedParam,
    ) -> Result<(), epomaker_ops::OpError> {
        match self {
            PageKeyboard::Sim(keyboard) => keyboard.write_ledparam(value),
            PageKeyboard::Real(keyboard) => keyboard.write_ledparam(value),
        }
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
    legacy: bool,
    allow_partial: bool,
) -> Result<(), CliError> {
    let board = Board::from_registry_with_family(vid, pid, family)?;
    let fam = board.family()?;
    if fam.royuan().is_some() && legacy {
        let royuan = fam.royuan().expect("família ROYUAN tem codec");
        let mut keyboard = PageKeyboard::open(&board, royuan)?;
        let report = wp::capture(&mut keyboard, &board, out, note)?;
        println!("caminho: página ROYUAN (legado — sem per_key_lighting)");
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
    let report = rp::capture_region(&mut *backend, &board, out, note, allow_partial)?;
    println!(
        "caminho: região ({} — per_key_lighting {} no arquivo)",
        report.family.label(),
        if report
            .unsupported
            .iter()
            .any(|line| line.starts_with("per_key_lighting"))
        {
            "não suportada"
        } else {
            "incluída"
        }
    );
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
    match run_restore_cli(
        std::path::Path::new(path),
        ids,
        yes,
        family,
        legacy_requested(args),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

fn run_restore_cli(
    path: &std::path::Path,
    ids: Option<(u16, u16)>,
    yes: bool,
    family: Option<BoardFamily>,
    legacy: bool,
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
    if board.family()?.royuan().is_some() && legacy {
        let royuan = board.family()?.royuan().expect("família ROYUAN tem codec");
        let mut keyboard = PageKeyboard::open(&board, royuan)?;
        let outcome = wp::run_restore(&mut keyboard, &board, path, yes)?;
        println!("caminho: página ROYUAN (legado — sem per_key_lighting)");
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
    println!("caminho: região ({})", outcome.family.label());
    println!("{}", outcome.report.render_applied());
    if let Some(applied) = &outcome.applied {
        for line in applied.report.render() {
            println!("{line}");
        }
        println!(
            "restore por região ({}): {} escrita(s), {} região(ões) com prova{}",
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
        println!("{}", applied.report.verdict());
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
    let legacy = legacy_requested(args);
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
        Ok(fam) if fam.royuan().is_some() && legacy => {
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
            let edit = match region_edit(keymap, fam, profile) {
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
                    println!("caminho: região ({})", fam.label());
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

/// `--keymap` no modelo por região: o ROYUAN codifica quatro bytes por slot e
/// indexa perfil → camada → slot; VIA e 睿联威 têm seu próprio parse.
fn region_edit(
    keymap: &str,
    family: BoardFamily,
    profile: u8,
) -> Result<rp::RegionKeymapEdit, CliError> {
    if family.royuan().is_some() {
        let spec = wp::parse_spec(keymap, profile)?;
        return Ok(rp::RegionKeymapEdit {
            layer: match spec.layer {
                royuan_codec::LayerKind::Base => 0,
                royuan_codec::LayerKind::Fn => 1,
            },
            profile: spec.profile,
            index: spec.index as u16,
            bytes: spec.value.encode().to_vec(),
        });
    }
    rp::parse_region_keymap(keymap, family)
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
    let mut keyboard = PageKeyboard::open(
        &board,
        board
            .family()?
            .royuan()
            .expect("run_apply_cli só é chamado no ROYUAN"),
    )?;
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
        if let Ok(board) =
            Board::from_registry_with_family(interface.vendor_id, interface.product_id, family)
        {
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
/// ROYUAN tem backend próprio sobre o HID real ([`royuan_region`]) e, nos
/// testes, o [`epomaker_ops::RegionSim`] pedido por `EPOMAKER_SIM=1`. VIA e
/// 睿联威 ainda não têm transporte HID nesta crate: o caminho real é recusado
/// com mensagem explícita e o simulado continua disponível.
fn open_region_backend(board: &Board) -> Result<Box<dyn epomaker_ops::RegionBackend>, CliError> {
    let family = board.family()?;
    let sim = std::env::var_os("EPOMAKER_SIM").is_some()
        || std::env::var_os("EPOMAKER_SIM_FAMILY").is_some();
    if sim {
        if let Some(want) = std::env::var_os("EPOMAKER_SIM_FAMILY") {
            let want = want.to_string_lossy();
            if BoardFamily::parse(&want) != Some(family) {
                return Err(CliError::Usage(format!(
                    "EPOMAKER_SIM_FAMILY={want} não confere com a família da placa ({})",
                    family.name()
                )));
            }
        }
        return Ok(Box::new(epomaker_ops::RegionSim::new(family)));
    }
    if let Some(royuan) = family.royuan() {
        let backend = royuan_region::RoyuanRegion::open(board.vendor_id, board.product_id, royuan)
            .map_err(|error| {
                CliError::Usage(format!(
                    "não consigo abrir o HID de {}: {error}; rode com EPOMAKER_SIM=1 para \
                         exercitar o caminho no backend simulado",
                    board.usb()
                ))
            })?;
        return Ok(Box::new(backend));
    }
    Err(CliError::Usage(format!(
        "transporte HID da família {} ainda não está implementado nesta crate; \
         rode com EPOMAKER_SIM=1 para exercitar o caminho no backend simulado",
        family.label()
    )))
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
        "pan1080" | "pan-1080" => Some(Family::Pan1080),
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
