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

mod advanced_cmd;
mod board;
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
mod region_path;
mod screen_cmd;
mod settings_cmd;
mod slotwrite;
mod snapshot;
mod stream_cmd;
mod wireless_cmd;
mod write_path;

rust_i18n::i18n!("locales", fallback = "pt-BR");

fn usage_text() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.main")
}

fn main() -> ExitCode {
    epomaker_cli::i18n::init();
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
            print!("{}", usage_text());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("{}\n\n{}", unknown_command_text(other), usage_text());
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
    println!(
        "{}",
        rust_i18n::t!("cli.main.of_records", a0 = shown, a1 = reg.len())
    );
    ExitCode::SUCCESS
}

fn families() -> ExitCode {
    let reg = Registry::embedded();
    println!(
        "{}",
        rust_i18n::t!("cli.main.records_in_the_vendor_registry", a0 = reg.len())
    );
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
            eprintln!("{}", rust_i18n::t!("cli.main.cannot_enumerate_hid", a0 = e));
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
                "{}",
                rust_i18n::t!(
                    "cli.main.config_collection_iface_usage",
                    a0 = c.interface_number,
                    a1 = format!("{:04x}", c.usage_page),
                    a2 = format!("{:02x}", c.usage)
                )
            ),
            None => println!(
                "{}",
                rust_i18n::t!("cli.main.config_collection_not_advertised_by_this")
            ),
        }
        for d in reg.by_usb_ids(*vid, *pid) {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.main.candidate",
                    a0 = d.label(),
                    a1 = format!("{:?}", d.family())
                )
            );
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
                .map(|n| rust_i18n::t!("cli.main.profiles", a0 = n).to_string())
                .unwrap_or_default();
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.main.capabilities",
                    a0 = if feats.is_empty() {
                        "none".into()
                    } else {
                        feats.join("+")
                    },
                    a1 = profiles,
                    a2 = m
                        .protocol_id
                        .as_deref()
                        .map(|p| format!(", {p}"))
                        .unwrap_or_default()
                )
            );
        }
    }
    println!(
        "{}",
        rust_i18n::t!("cli.main.known_device_s_attached", a0 = devices.len())
    );
    ExitCode::SUCCESS
}

/// The command vocabulary recovered from the vendor bundles, by name.
fn protocol() -> ExitCode {
    let reg = Registry::embedded();
    let tables = reg.command_tables();
    let total: usize = tables.iter().map(|t| t.entries.len()).sum();
    println!(
        "{}",
        rust_i18n::t!(
            "cli.main.named_command_table_s_entries",
            a0 = tables.len(),
            a1 = total
        )
    );
    for t in &tables {
        println!(
            "{}",
            rust_i18n::t!(
                "cli.main.entries",
                a0 = t.object,
                a1 = t.entries.len(),
                a2 = t.source,
                a3 = t.line
            )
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
            println!(
                "{}",
                rust_i18n::t!("cli.main.protocol_variants", a0 = all.len())
            );
            for v in all {
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.main.commands",
                        a0 = format!("{:<22}", v.id),
                        a1 = format!("{:>3}", v.table.len()),
                        a2 = v.family
                    )
                );
            }
            println!(
                "{}",
                rust_i18n::t!("cli.main.use_epomaker_variants_collisions_for_the")
            );
            ExitCode::SUCCESS
        }
        "collisions" => {
            let cols = protocol_variants::collisions();
            println!(
                "{}",
                rust_i18n::t!("cli.main.command_name_s_with_more_than", a0 = cols.len())
            );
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
                    eprintln!(
                        "{}",
                        rust_i18n::t!("cli.usage.usage_epomaker_variants_resolve_variant_command")
                    );
                    return ExitCode::FAILURE;
                }
            };
            match protocol_variants::resolve(variant, name) {
                Ok(r) => {
                    println!(
                        "{}",
                        rust_i18n::t!(
                            "cli.main.in",
                            a0 = name,
                            a1 = variant,
                            a2 = format!("{:#04x}", r.opcode),
                            a3 = r.opcode
                        )
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!(
                        "{}",
                        rust_i18n::t!("cli.main.refused", a0 = format!("{:?}", e))
                    );
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.main.unknown_subcommand_use_variants_variants_collisions",
                    a0 = other
                )
            );
            ExitCode::FAILURE
        }
    }
}

fn scan() -> ExitCode {
    let reg = Registry::embedded();
    let api = match hidapi::HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{}", rust_i18n::t!("cli.main.hidapi_init_failed", a0 = e));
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
    println!(
        "{}",
        rust_i18n::t!("cli.main.hid_interface_s_matched_the_registry", a0 = found)
    );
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
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_raw_vid_pid_opcode")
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
            eprintln!("{}", rust_i18n::t!("cli.main.open", a0 = e));
            return ExitCode::FAILURE;
        }
    };
    transport.set_report_id(report_id);

    if session {
        let start = epomaker_hid::packet(op::COMMUNICATION_START, &[]);
        match transport.exchange_raw(start, settle) {
            Ok(r) => println!(
                "{}",
                rust_i18n::t!("cli.main.session_start_0x01", a0 = hex(&r[..8]))
            ),
            Err(e) => println!(
                "{}",
                rust_i18n::t!("cli.main.session_start_0x01_no_reply", a0 = e)
            ),
        }
    }

    let request = epomaker_hid::packet(opcode, &payload);
    let code = match transport.exchange_raw(request, settle) {
        Ok(reply) => {
            println!("{}", rust_i18n::t!("cli.main.request", a0 = hex(&request)));
            println!("{}", rust_i18n::t!("cli.main.reply", a0 = hex(&reply)));
            if reply == request {
                println!(
                    "{}",
                    rust_i18n::t!("cli.main.verdict_echo_of_the_request_itself")
                );
                ExitCode::FAILURE
            } else {
                println!("{}", rust_i18n::t!("cli.main.verdict_device_reply"));
                println!(
                    "{}",
                    rust_i18n::t!("cli.main.payload", a0 = hex(&reply[1..9]))
                );
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            println!("{}", rust_i18n::t!("cli.error.error", a0 = e));
            ExitCode::FAILURE
        }
    };

    if session {
        let end = epomaker_hid::packet(op::COMMUNICATION_END, &[]);
        match transport.exchange_raw(end, settle) {
            Ok(r) => println!(
                "{}",
                rust_i18n::t!("cli.main.session_end_0x02", a0 = hex(&r[..8]))
            ),
            Err(e) => println!(
                "{}",
                rust_i18n::t!("cli.main.session_end_0x02_no_reply", a0 = e)
            ),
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
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_keymap_read_vid_pid")
        );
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
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = e));
            ExitCode::FAILURE
        }
    }
}

/// `slot-write VID PID --slot N [--profile N] [--value HEX] [--restore HEX] [--yes]`
fn slot_write_cmd(args: &[String]) -> ExitCode {
    let vid = args.first().and_then(|s| parse_id(s));
    let pid = args.get(1).and_then(|s| parse_id(s));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_slot_write_vid_pid")
        );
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
        eprintln!("{}", rust_i18n::t!("cli.main.value_hex_is_required_e_g"));
        return ExitCode::FAILURE;
    };
    let restore = flag_value(args, "--restore").and_then(|v| parse_value(&v));
    match slotwrite::run(
        vid,
        pid,
        slot,
        profile,
        value,
        restore,
        has_flag(args, "--yes"),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

/// `profile`, `settings` e `lighting`: os três comandos de configuração
/// compartilham a mesma disciplina (plano primeiro, `--yes` para escrever) e o
/// mesmo resolvedor de família.
fn profile_cmd_cli(args: &[String]) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        print!("{}", profile_cmd::help());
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
        print!("{}", profile_ops::copy_help());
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
        print!("{}", settings_cmd::help());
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
        print!("{}", lighting_cmd::help());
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
                "{}",
                rust_i18n::t!(
                    "cli.usage.usage_epomaker_light_perkey_vid_pid",
                    a0 = perkey_cmd::help()
                )
            );
            ExitCode::FAILURE
        }
    }
}

fn perkey_cli(args: &[String]) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        print!("{}", perkey_cmd::help());
        return ExitCode::SUCCESS;
    }
    let parsed = match perkey_cmd::parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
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
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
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
    eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
    ExitCode::FAILURE
}

/// A família ROYUAN da placa, do catálogo (nunca do PID).
fn royuan_family(vid: u16, pid: u16, args: &[String]) -> Result<royuan_codec::Family, CliError> {
    let board = Board::from_registry_with_family(vid, pid, family_flag(args)?)?;
    let family = board.family()?;
    family.royuan().ok_or_else(|| {
        CliError::NotRoyuan(
            rust_i18n::t!(
                "cli.main.is_it_speaks_neither_yc500_nor",
                a0 = board.usb(),
                a1 = family.label()
            )
            .to_string(),
        )
    })
}

/// `macro` e `fn-read` falam o ROYUAN gen2/yc500: resolvem a família pelo
/// catálogo (nunca pelo PID) antes de abrir o dispositivo.
fn royuan_cmd(args: &[String], f: fn(&[String], royuan_codec::Family) -> ExitCode) -> ExitCode {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        return f(args, royuan_codec::Family::Gen2);
    }
    let vid = args.first().and_then(|text| parse_id(text));
    let pid = args.get(1).and_then(|text| parse_id(text));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!(
            "{}",
            rust_i18n::t!(
                "cli.usage.usage_epomaker_vid_pid",
                a0 = args.first().map(String::as_str).unwrap_or("")
            )
        );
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
            eprintln!("{}", rust_i18n::t!("cli.main.need_vid_and_pid_e_g"));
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
                eprintln!(
                    "{}",
                    rust_i18n::t!("cli.main.identify_echo_of_the_request_itself")
                );
                return ExitCode::FAILURE;
            }
            Ok(reply) => return report_identify(&reply, &request),
            Err(e) => eprintln!(
                "{}",
                rust_i18n::t!("cli.main.direct_identify_failed_trying_relay_flow", a0 = e)
            ),
        }
    } else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.main.no_vendor_collection_trying_relay_flow")
        );
    }

    match Relay::open(vid, pid) {
        Ok(relay) => match relay.get(op::IDENTIFY, &[]) {
            Ok(reply) => report_identify(&reply, &request),
            Err(e) => {
                eprintln!(
                    "{}",
                    rust_i18n::t!("cli.main.relay_identify_failed", a0 = e)
                );
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("{}", rust_i18n::t!("cli.main.cannot_open_device", a0 = e));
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
            eprintln!(
                "{}",
                rust_i18n::t!("cli.main.identify_the_reply_is_the_echo")
            );
            return ExitCode::FAILURE;
        }
    };
    for line in decoded.render() {
        println!("{line}");
    }
    println!(
        "{}",
        rust_i18n::t!("cli.main.payload_2", a0 = hex(&reply[..12]))
    );
    if decoded.layout == ident::Layout::Foreign {
        println!(
            "{}",
            rust_i18n::t!("cli.main.note_undocumented_layout_only_the_fields")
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
            "{}",
            rust_i18n::t!("cli.main.candidate_frame_s_probe_one_with", a0 = list.len())
        );
        return ExitCode::SUCCESS;
    }

    let vid = args.first().and_then(|s| parse_id(s));
    let pid = args.get(1).and_then(|s| parse_id(s));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_probe_sweep_vid_pid")
        );
        return ExitCode::FAILURE;
    };

    let explicit: Option<Vec<u8>> = match flag(args, "--opcodes") {
        Some(text) => match probe::parse_opcodes(text) {
            Ok(opcodes) => Some(opcodes),
            Err(e) => {
                eprintln!("{}", rust_i18n::t!("cli.main.opcodes", a0 = e));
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
        eprintln!(
            "{}",
            rust_i18n::t!("cli.main.opcodes_frame_and_candidate_are_exclusive")
        );
        return ExitCode::from(2);
    }

    let single: Option<probe::Request> = if let Some(text) = frame_flag {
        match probe::parse_frame(text) {
            Ok(request) => Some(request),
            Err(e) => {
                eprintln!("{}", rust_i18n::t!("cli.common.frame_3", a0 = e));
                return ExitCode::FAILURE;
            }
        }
    } else if let Some(text) = candidate_flag {
        let index = match text.parse::<usize>() {
            Ok(index) if index > 0 => index,
            _ => {
                eprintln!(
                    "{}",
                    rust_i18n::t!(
                        "cli.main.candidate_is_not_a_number_numbering",
                        a0 = format!("{:?}", text)
                    )
                );
                return ExitCode::FAILURE;
            }
        };
        match rplan::candidate(index) {
            Some(item) => {
                eprintln!(
                    "{}",
                    rust_i18n::t!("cli.main.candidate_2", a0 = item.describe())
                );
                Some(item.request())
            }
            None => {
                eprintln!(
                    "{}",
                    rust_i18n::t!(
                        "cli.main.candidate_does_not_exist_the_codec",
                        a0 = index,
                        a1 = rplan::candidates().len()
                    )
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
                    "{}",
                    rust_i18n::t!(
                        "cli.main.warning_frame_byte_7_is_0x",
                        a0 = format!("{:02x}", request.frame[7]),
                        a1 = format!("{:02x}", request.expected_checksum())
                    )
                );
            }
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.main.loose_frame_0x",
                    a0 = format!("{:02x}", request.opcode),
                    a1 = request.hex()
                )
            );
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
            "{}",
            rust_i18n::t!(
                "cli.main.refused_outside_the_read_allowlist_nothing",
                a0 = listed.join(", ")
            )
        );
        eprintln!(
            "{}",
            rust_i18n::t!("cli.main.allowed_read", a0 = allowed_list())
        );
        return ExitCode::from(2);
    }

    if has_flag(args, "--stop-on-deaf") && has_flag(args, "--resume-after-timeout") {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.main.stop_on_deaf_and_resume_after")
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
            eprintln!("{}", rust_i18n::t!("cli.main.open", a0 = e));
            return ExitCode::FAILURE;
        }
    };
    channel.set_report_id(report_id);

    eprintln!(
        "{}",
        rust_i18n::t!(
            "cli.main.probe_sweep_waiting_up_to_ms",
            a0 = options.wait_ms,
            a1 = options.requests.len()
        )
    );
    let sweep = probe::sweep(&mut channel, &options);
    let json = probe::to_json(vid, pid, &sweep, &options);

    match flag(args, "--out") {
        Some(path) => {
            if let Err(e) = std::fs::write(path, &json) {
                eprintln!(
                    "{}",
                    rust_i18n::t!("cli.main.could_not_write", a0 = path, a1 = e)
                );
                return ExitCode::FAILURE;
            }
            println!("{}", rust_i18n::t!("cli.main.json_written_to", a0 = path));
        }
        None => println!("{json}"),
    }

    println!(
        "{}",
        rust_i18n::t!(
            "cli.main.summary_probe_s_answer_s_echo",
            a0 = sweep.frames.len(),
            a1 = sweep.answered(),
            a2 = sweep.echoes(),
            a3 = sweep.timeouts(),
            a4 = sweep.refused(),
            a5 = sweep.resumes
        )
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
        eprintln!(
            "{}",
            rust_i18n::t!("cli.main.deaf", a0 = probe::deaf_message())
        );
        if let Some(opcode) = sweep.deaf_at {
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.main.stopped_at_0x_save_the_json",
                    a0 = format!("{:02x}", opcode)
                )
            );
        }
        return ExitCode::from(3);
    }
    if let Some(reason) = &sweep.aborted {
        eprintln!("{}", rust_i18n::t!("cli.main.interrupted", a0 = reason));
        return ExitCode::FAILURE;
    }
    if sweep.answered() == 0 {
        eprintln!("{}", rust_i18n::t!("cli.main.no_opcode_really_answered"));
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
                    eprintln!("{}", rust_i18n::t!("cli.main.watch_xdg_runtime_dir_is_not"));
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
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.main.watch_cannot_connect_to",
                    a0 = path.display(),
                    a1 = error
                )
            );
            return ExitCode::FAILURE;
        }
    };
    let mut writer = match stream.try_clone() {
        Ok(writer) => writer,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.main.watch", a0 = error));
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = writeln!(writer, "{}", watch_client::subscribe_request(1)) {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.main.watch_could_not_send_watch_subscribe", a0 = error)
        );
        return ExitCode::FAILURE;
    }
    if let Err(error) = writer.flush() {
        eprintln!("{}", rust_i18n::t!("cli.main.watch", a0 = error));
        return ExitCode::FAILURE;
    }

    let mut reader = BufReader::new(stream);
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    match watch_client::follow(&mut reader, &mut out, json, count) {
        Ok(events) => {
            if count.is_some() {
                eprintln!(
                    "{}",
                    rust_i18n::t!("cli.main.watch_event_s_stopping_due_to", a0 = events)
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!("cli.main.watch_stream_interrupted", a0 = error)
            );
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
        eprintln!(
            "{}",
            rust_i18n::t!("cli.main.no_get_commands_in_the_embedded")
        );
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
                println!("{}", rust_i18n::t!("cli.main.status", a0 = hex(&st[..9])));
                println!("{}", rust_i18n::t!("cli.main.battery", a0 = st[1]));
                println!("{}", rust_i18n::t!("cli.main.accept", a0 = st[5]));
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.main.target",
                        a0 = match st[6] {
                            1 => "keyboard",
                            2 => "mouse",
                            3 => "both",
                            _ => "none",
                        }
                    )
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", rust_i18n::t!("cli.main.status_failed", a0 = e));
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("{}", rust_i18n::t!("cli.main.cannot_open_device", a0 = e));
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
            eprintln!(
                "{}",
                rust_i18n::t!("cli.usage.usage_epomaker_backup_vid_pid_out")
            );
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
            eprintln!("{}", rust_i18n::t!("cli.main.backup_requires_out_path"));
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
        "{}",
        rust_i18n::t!(
            "cli.main.dry_run_nothing_read_or_written",
            a0 = board.backup_path().display()
        )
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
        println!(
            "{}",
            rust_i18n::t!("cli.main.path_royuan_page_legacy_no_per")
        );
        println!(
            "{}",
            rust_i18n::t!("cli.main.backup_written_to", a0 = report.path.display())
        );
        if let Some(archived) = &report.archived {
            println!(
                "{}",
                rust_i18n::t!("cli.main.copy_for_apply_at", a0 = archived.display())
            );
        }
        println!(
            "{}",
            rust_i18n::t!(
                "cli.main.summary_pages_slots_profiles_lighting",
                a0 = report.pages,
                a1 = report.slots,
                a2 = report.profiles,
                a3 = format!("{:02x}", report.lighting[0]),
                a4 = format!("{:02x}", report.lighting[1]),
                a5 = format!("{:02x}", report.lighting[2])
            )
        );
        println!(
            "{}",
            rust_i18n::t!(
                "cli.main.identity",
                a0 = board.usb(),
                a1 = board.model,
                a2 = board.variant
            )
        );
        return Ok(());
    }

    let mut backend = open_region_backend(&board)?;
    let report = rp::capture_region(&mut *backend, &board, out, note, allow_partial)?;
    println!(
        "{}",
        rust_i18n::t!(
            "cli.main.path_region_per_key_lighting_in",
            a0 = report.family.label(),
            a1 = if report
                .unsupported
                .iter()
                .any(|line| line.starts_with("per_key_lighting"))
            {
                rust_i18n::t!("cli.main.not_supported")
            } else {
                rust_i18n::t!("cli.main.included")
            }
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.main.per_region_backup_written_to_regions",
            a0 = report.path.display(),
            a1 = report.family.label(),
            a2 = report.regions,
            a3 = report.supported
        )
    );
    if let Some(archived) = &report.archived {
        println!(
            "{}",
            rust_i18n::t!("cli.main.copy_for_apply_at", a0 = archived.display())
        );
    }
    for reason in &report.unsupported {
        println!(
            "{}",
            rust_i18n::t!("cli.main.unsupported_in_this_family", a0 = reason)
        );
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.main.identity",
            a0 = board.usb(),
            a1 = board.model,
            a2 = board.family()?.label()
        )
    );
    Ok(())
}

/// `diff PATH_A PATH_B`: mudanças semânticas e contagens.
fn diff_cmd(args: &[String]) -> ExitCode {
    let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if paths.len() != 2 {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_diff_path_a_path")
        );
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
            eprintln!(
                "{}",
                rust_i18n::t!("cli.usage.usage_epomaker_restore_path_plan_yes")
            );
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
        println!(
            "{}",
            rust_i18n::t!("cli.main.path_royuan_page_legacy_no_per")
        );
        let rendered = if outcome.applied.is_some() {
            outcome.report.render_applied()
        } else {
            outcome.report.render()
        };
        println!("{rendered}");
        match &outcome.applied {
            Some(applied) => println!(
                "{}",
                rust_i18n::t!(
                    "cli.main.restore_applied_write_s_page_s",
                    a0 = applied.writes,
                    a1 = applied.pages_verified,
                    a2 = if applied.lighting {
                        rust_i18n::t!("cli.main.lighting_included").into_owned()
                    } else {
                        String::new()
                    }
                )
            ),
            None => println!(
                "{}",
                rust_i18n::t!("cli.main.dry_run_nothing_written_use_yes", a0 = board.usb())
            ),
        }
        println!(
            "{}",
            rust_i18n::t!("cli.common.target", a0 = outcome.target.display())
        );
        return Ok(());
    }

    // Caminho por região. Sem --yes não abre dispositivo: o plano sai do
    // arquivo + provedor, e o conjunto de regiões é conferido antes.
    if !yes {
        let report = rp::plan_only(path, &board)?;
        println!("{}", report.render());
        println!(
            "{}",
            rust_i18n::t!("cli.main.dry_run_nothing_written_use_yes", a0 = board.usb())
        );
        println!(
            "{}",
            rust_i18n::t!("cli.common.target", a0 = path.display())
        );
        return Ok(());
    }
    let mut backend = open_region_backend(&board)?;
    let outcome = rp::run_region_restore(&mut *backend, &board, path, yes)?;
    println!(
        "{}",
        rust_i18n::t!("cli.common.path_region", a0 = outcome.family.label())
    );
    println!("{}", outcome.report.render_applied());
    if let Some(applied) = &outcome.applied {
        for line in applied.report.render() {
            println!("{line}");
        }
        println!(
            "{}",
            rust_i18n::t!(
                "cli.main.per_region_restore_write_s_region",
                a0 = outcome.family.label(),
                a1 = applied.writes,
                a2 = applied.regions_verified,
                a3 = if applied.unsupported.is_empty() {
                    String::new()
                } else {
                    rust_i18n::t!(
                        "cli.main.registered_unsupported",
                        a0 = applied.unsupported.join(", ")
                    )
                    .to_string()
                }
            )
        );
        println!("{}", applied.report.verdict());
    }
    println!(
        "{}",
        rust_i18n::t!("cli.common.target", a0 = outcome.target.display())
    );
    Ok(())
}

/// `apply --keymap LAYER:INDEX:VALUE [--profile N] [--backup PATH] [--yes]`.
fn apply_cmd(args: &[String]) -> ExitCode {
    let keymap = match flag(args, "--keymap") {
        Some(value) => value,
        None => {
            eprintln!(
                "{}",
                rust_i18n::t!("cli.main.apply_requires_keymap_layer_index_value")
            );
            return ExitCode::FAILURE;
        }
    };
    let profile = match flag(args, "--profile") {
        Some(text) => match text.parse::<u8>() {
            Ok(value) => value,
            Err(_) => {
                eprintln!("{}", rust_i18n::t!("cli.main.profile_invalid", a0 = text));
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
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.main.board_backup",
                        a0 = backup_path.display(),
                        a1 = state
                    )
                );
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
                    println!(
                        "{}",
                        rust_i18n::t!("cli.common.path_region", a0 = fam.label())
                    );
                    match &outcome.applied {
                        Some(applied) => println!(
                            "{}",
                            rust_i18n::t!(
                                "cli.main.per_region_apply_applied_write_s",
                                a0 = applied.writes,
                                a1 = applied.regions_verified
                            )
                        ),
                        None => println!(
                            "{}",
                            rust_i18n::t!(
                                "cli.main.dry_run_nothing_written_use_yes",
                                a0 = board.usb()
                            )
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
        println!(
            "{}",
            rust_i18n::t!(
                "cli.main.board_backup",
                a0 = backup_path.display(),
                a1 = state
            )
        );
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
            "{}",
            rust_i18n::t!(
                "cli.main.apply_applied_write_s_page_s",
                a0 = applied.writes,
                a1 = applied.pages_verified,
                a2 = applied.slots
            )
        ),
        None => println!(
            "{}",
            rust_i18n::t!("cli.main.dry_run_nothing_written_use_yes", a0 = board.usb())
        ),
    }
    Ok(())
}

fn detect_board_with_family(family: Option<BoardFamily>) -> Result<Board, CliError> {
    let registry = Registry::embedded();
    let interfaces = epomaker_hid::discovery::enumerate().map_err(|e| {
        CliError::Usage(rust_i18n::t!("cli.main.cannot_enumerate_hid_2", a0 = e).to_string())
    })?;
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
            rust_i18n::t!("cli.main.no_known_board_connected_pass_vid").to_string(),
        )),
        _ => Err(CliError::Usage(
            rust_i18n::t!(
                "cli.main.more_than_one_board_connected_pass",
                a0 = boards.iter().map(Board::usb).collect::<Vec<_>>().join(", ")
            )
            .to_string(),
        )),
    }
}

/// `--family` como `BoardFamily`, recusando valor desconhecido.
fn family_flag(args: &[String]) -> Result<Option<BoardFamily>, CliError> {
    match flag(args, "--family") {
        None => Ok(None),
        Some(text) => BoardFamily::parse(text).map(Some).ok_or_else(|| {
            CliError::Usage(
                rust_i18n::t!("cli.cli.family_unknown_use_yc500_gen2_via", a0 = text).to_string(),
            )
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
                return Err(CliError::Usage(
                    rust_i18n::t!(
                        "cli.main.epomaker_sim_family_does_not_match",
                        a0 = want,
                        a1 = family.name()
                    )
                    .to_string(),
                ));
            }
        }
        return Ok(Box::new(epomaker_ops::RegionSim::new(family)));
    }
    if let Some(royuan) = family.royuan() {
        let backend = royuan_region::RoyuanRegion::open(board.vendor_id, board.product_id, royuan)
            .map_err(|error| {
                CliError::Usage(
                    rust_i18n::t!(
                        "cli.magnetic.cannot_open_the_hid_of_run",
                        a0 = board.usb(),
                        a1 = error
                    )
                    .to_string(),
                )
            })?;
        return Ok(Box::new(backend));
    }
    Err(CliError::Usage(
        rust_i18n::t!(
            "cli.main.the_hid_transport_of_family_is",
            a0 = family.label()
        )
        .to_string(),
    ))
}

fn fail(error: CliError) -> ExitCode {
    eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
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

/// The unknown-command line, through the binary crate's own `rust-i18n`
/// backend (see `rust_i18n::i18n!` at the top of this file).
fn unknown_command_text(other: &str) -> String {
    rust_i18n::t!("cli.error.unknown_command", a0 = other).into_owned()
}

#[cfg(test)]
mod i18n_bin_tests {
    /// Cross-crate proof (spec 26, item 3): a module of the *binary* crate
    /// resolves the same key in `en` and `pt-BR`. `t!()` expands to
    /// `crate::_rust_i18n_try_translate`, so this only compiles — and only
    /// resolves — because the binary root invokes `i18n!()` on the same
    /// `crates/epomaker-cli/locales` folder as the library.
    #[test]
    fn bin_module_resolves_key_in_en_and_pt_br() {
        let en = rust_i18n::t!(
            "cli.error.unknown_command",
            a0 = "frobnicate",
            locale = "en"
        );
        let pt = rust_i18n::t!(
            "cli.error.unknown_command",
            a0 = "frobnicate",
            locale = "pt-BR"
        );
        assert!(en.contains("unknown command: frobnicate"), "{en}");
        assert!(pt.contains("comando desconhecido: frobnicate"), "{pt}");
        assert_ne!(en, pt);
    }
}
