//! A casca de linha de comando do `magnetic`.
//!
//! A lógica (decodificar, planejar, enviar, conferir) está em
//! [`epomaker_cli::magnetic_cmd`]; aqui ficam a resolução da placa no catálogo,
//! a checagem de capability, o canal HID (ou o dublê de `EPOMAKER_SIM=1`) e a
//! impressão. As regras são as mesmas das outras escritas da CLI:
//!
//! * `plan` nunca abre dispositivo;
//! * `set` sem `--yes` imprime o plano e sai **2**;
//! * `set` captura o bloco e grava o backup **antes** do primeiro frame, e
//!   aborta se a captura falhar;
//! * depois da escrita, relê e compara tecla a tecla;
//! * placa sem eixo magnético é recusada antes de qualquer frame;
//! * `restore` reusa a máquina de restore por região, restrita à região
//!   `magnetic`.

use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use epomaker_cli::magnetic_cmd::{
    self, parse_mm, plan_from_capture, render_plan, render_read, render_verdict, verify,
    BaseSource, Change, MagneticBase, MagneticIo, MagneticSession, SimMagnetic, Verdict,
};
use epomaker_hid::Transport;
use epomaker_ops::{BoardFamily, RegionKind};
use epomaker_registry::Registry;
use royuan_codec::frame::checksum_bit7;
use royuan_codec::{MagneticField, MagneticModel, Precision, Report};

use crate::board::Board;
use crate::error::CliError;
use crate::region_path as rp;

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.magnetic")
}

/// `magnetic <sub> ...`.
pub fn cli(args: &[String]) -> ExitCode {
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "read" => read_cmd(&args[1..]),
        "plan" => plan_cmd(&args[1..]),
        "set" => set_cmd(&args[1..]),
        "restore" => restore_cmd(&args[1..]),
        "" | "-h" | "--help" | "help" => {
            print!("{}", help());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.magnetic.unknown_magnetic_subcommand",
                    a0 = other,
                    a1 = help()
                )
            );
            ExitCode::from(2)
        }
    }
}

// ------------------------------------------------------------------ helpers

fn flag_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
}

fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

/// Os dois primeiros tokens que não são flag nem valor de flag.
fn ids(args: &[String]) -> Option<(u16, u16)> {
    const WITH_VALUE: [&str; 10] = [
        "--key",
        "--travel",
        "--lift",
        "--rt-press",
        "--rt-lift",
        "--dynamic",
        "--dead-zone",
        "--precision",
        "--backup",
        "--family",
    ];
    let mut found = Vec::new();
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
        if let Some(id) = crate::parse_id(arg) {
            found.push(id);
        }
        index += 1;
    }
    match found.as_slice() {
        [vid, pid, ..] => Some((*vid, *pid)),
        _ => None,
    }
}

fn key_arg(args: &[String]) -> Result<Option<u16>, CliError> {
    match flag_value(args, "--key") {
        None => Ok(None),
        Some(text) => text.parse::<u16>().map(Some).map_err(|_| {
            CliError::Usage(
                rust_i18n::t!("cli.magnetic.key_expects_a_key_index_got", a0 = text).to_string(),
            )
        }),
    }
}

fn required_key(args: &[String]) -> Result<u16, CliError> {
    key_arg(args)?.ok_or_else(|| {
        CliError::Usage(rust_i18n::t!("cli.magnetic.key_n_is_required_the_block").to_string())
    })
}

fn precision_arg(args: &[String]) -> Result<Option<Precision>, CliError> {
    match flag_value(args, "--precision") {
        None => Ok(None),
        Some(text) => match text.trim().trim_end_matches("mm") {
            "0.01" => Ok(Some(Precision::Mm0_01)),
            "0.005" => Ok(Some(Precision::Mm0_005)),
            "0.001" => Ok(Some(Precision::Mm0_001)),
            other => Err(CliError::Usage(
                rust_i18n::t!("cli.magnetic.precision_unknown_use_0_01_0", a0 = other).to_string(),
            )),
        },
    }
}

fn model_for(args: &[String]) -> Result<MagneticModel, CliError> {
    let mut model = MagneticModel::HE65_V2;
    if let Some(precision) = precision_arg(args)? {
        model.precision = precision;
    }
    Ok(model)
}

fn board_from_args(args: &[String]) -> Result<Board, CliError> {
    let family = crate::family_flag(args)?;
    match ids(args) {
        Some((vid, pid)) => Board::from_registry_with_family(vid, pid, family),
        None => crate::detect_board_with_family(family),
    }
}

fn cmd_error(error: magnetic_cmd::MagneticCmdError) -> CliError {
    match error {
        magnetic_cmd::MagneticCmdError::Backup(reason) => {
            CliError::Usage(rust_i18n::t!("cli.magnetic.backup", a0 = reason).to_string())
        }
        other => CliError::Usage(other.to_string()),
    }
}

/// Recusa de placa: família errada ou sem eixo magnético no catálogo.
///
/// Roda antes de abrir o HID, então uma placa não magnética nunca recebe frame —
/// nem no modo simulado.
fn assert_magnetic(board: &Board) -> Result<(), CliError> {
    let family = board.family()?;
    if family != BoardFamily::RoyuanGen2 {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.magnetic.the_measured_magnetic_block_is_gen2",
                a0 = board.usb(),
                a1 = family.label()
            )
            .to_string(),
        ));
    }
    let registry = Registry::embedded();
    let by_model = registry
        .model_configs(board.vendor_id, board.product_id)
        .iter()
        .any(|config| config.magnetic_axis);
    let by_caps = registry
        .capabilities_for_usb(board.vendor_id, board.product_id)
        .iter()
        .any(|caps| {
            caps.rapid_trigger
                .value
                .as_ref()
                .is_some_and(|rt| rt.supported)
        });
    if !(by_model || by_caps) {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.magnetic.this_board_declares_no_magnetic_axis",
                a0 = board.usb(),
                a1 = board.model
            )
            .to_string(),
        ));
    }
    Ok(())
}

/// `0xE5` por cima do transporte HID real.
struct HidMagnetic {
    transport: Transport,
}

impl MagneticIo for HidMagnetic {
    fn read_page(&mut self, sub: u8, page: u8) -> Result<Report, String> {
        let mut request: Report = [0u8; 64];
        request[0] = magnetic_cmd::MAGNETIC_GET;
        request[1] = sub;
        request[2] = 1;
        request[3] = page;
        request[7] = checksum_bit7(&request);
        self.transport
            .send(&request)
            .map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_millis(magnetic_cmd::READ_GAP_MS));
        let reply = self.transport.recv().map_err(|error| error.to_string())?;
        if reply == request {
            return Err(rust_i18n::t!("cli.magnetic.0xe5_came_back_echo_the_board").to_string());
        }
        Ok(reply)
    }

    fn write_frame(&mut self, frame: &Report) -> Result<(), String> {
        self.transport
            .send(frame)
            .map_err(|error| error.to_string())
    }
}

/// Canal da placa: firmware falso com `EPOMAKER_SIM`, HID real sem ele.
fn open_channel(board: &Board, model: MagneticModel) -> Result<Box<dyn MagneticIo>, CliError> {
    if std::env::var_os("EPOMAKER_SIM").is_some()
        || std::env::var_os("EPOMAKER_SIM_FAMILY").is_some()
    {
        // Firmware de mentira: bloco normal, vazio (todas as teclas sem valor) ou
        // surdo, para o caminho do binário exercitar as três recusas de base.
        let mut sim = if std::env::var_os("EPOMAKER_SIM_MAGNETIC_EMPTY").is_some() {
            SimMagnetic::empty(model)
        } else {
            SimMagnetic::new(model)
        };
        // Firmware que aceita os frames e não os aplica: existe para exercitar
        // o veredito de divergência no caminho do binário.
        if std::env::var_os("EPOMAKER_SIM_MAGNETIC_STUCK").is_some() {
            sim = sim.ignoring_writes();
        }
        if std::env::var_os("EPOMAKER_SIM_MAGNETIC_FAIL").is_some() {
            sim = sim.failing_reads();
        }
        return Ok(Box::new(sim));
    }
    let transport = Transport::open(board.vendor_id, board.product_id).map_err(|error| {
        CliError::Usage(
            rust_i18n::t!(
                "cli.magnetic.cannot_open_the_hid_of_run",
                a0 = board.usb(),
                a1 = error
            )
            .to_string(),
        )
    })?;
    Ok(Box::new(HidMagnetic { transport }))
}

fn parse_changes(args: &[String]) -> Result<Vec<Change>, CliError> {
    const FIELDS: [(&str, MagneticField); 6] = [
        ("--travel", MagneticField::Travel),
        ("--lift", MagneticField::Lift),
        ("--rt-press", MagneticField::RtPress),
        ("--rt-lift", MagneticField::RtLift),
        ("--dynamic", MagneticField::Dynamic),
        ("--dead-zone", MagneticField::DeadZone),
    ];
    let mut changes = Vec::new();
    for (flag, field) in FIELDS {
        if let Some(text) = flag_value(args, flag) {
            changes.push(Change {
                field,
                mm: parse_mm(text).map_err(cmd_error)?,
            });
        }
    }
    if changes.is_empty() {
        return Err(CliError::Usage(
            rust_i18n::t!("cli.magnetic.pass_at_least_one_field_travel").to_string(),
        ));
    }
    Ok(changes)
}

/// O caminho de base que o operador apontou à mão (`--backup PATH`).
fn explicit_backup(args: &[String]) -> Option<std::path::PathBuf> {
    flag_value(args, "--backup").map(std::path::PathBuf::from)
}

/// Base vinda de um arquivo escolhido explicitamente: o blob da região
/// `magnetic`, como foi capturado. Nunca é misturada com a leitura ao vivo.
fn base_from_file(path: &Path, model: MagneticModel) -> Result<MagneticBase, CliError> {
    if !path.exists() {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.magnetic.refused_the_baseline_file_does_not",
                a0 = path.display()
            )
            .to_string(),
        ));
    }
    let (_backup, blob) = magnetic_cmd::load_magnetic_backup(path).map_err(cmd_error)?;
    let capture = magnetic_cmd::Capture::from_blob(blob, model).map_err(cmd_error)?;
    magnetic_cmd::ensure_base_usable(&capture).map_err(cmd_error)?;
    Ok(MagneticBase::new(
        capture,
        BaseSource::File(path.to_path_buf()),
    ))
}

/// Base vinda do `0xE5` desta sessão — read-only e obrigatória quando nenhum
/// arquivo foi apontado. Leitura falha ou vazia é recusa, não plano.
fn base_from_board(board: &Board, model: MagneticModel) -> Result<MagneticBase, CliError> {
    let channel = open_channel(board, model)?;
    let mut session = MagneticSession::new(channel, model);
    let capture = session.capture().map_err(|error| {
        CliError::Usage(
            rust_i18n::t!(
                "cli.magnetic.refused_the_baseline_0xe5_read_failed",
                a0 = error
            )
            .to_string(),
        )
    })?;
    magnetic_cmd::ensure_base_usable(&capture).map_err(cmd_error)?;
    Ok(MagneticBase::new(capture, BaseSource::Board))
}

// ------------------------------------------------------------------- read

fn read_cmd(args: &[String]) -> ExitCode {
    let key = match key_arg(args) {
        Ok(key) => key,
        Err(error) => return crate::fail(error),
    };
    let model = match model_for(args) {
        Ok(model) => model,
        Err(error) => return crate::fail(error),
    };
    let board = match board_from_args(args) {
        Ok(board) => board,
        Err(error) => return crate::fail(error),
    };
    if let Err(error) = assert_magnetic(&board) {
        return crate::fail(error);
    }
    let channel = match open_channel(&board, model) {
        Ok(channel) => channel,
        Err(error) => return crate::fail(error),
    };
    let mut session = MagneticSession::new(channel, model);
    let reading = match session.read_block() {
        Ok(reading) => reading,
        Err(error) => return crate::fail(cmd_error(error)),
    };

    if has(args, "--json") {
        let fields: Vec<MagneticField> = reading.fields_read.clone();
        let keys: Vec<serde_json::Value> = reading
            .block
            .keys
            .iter()
            .filter(|slot| key.map_or(true, |wanted| slot.index == wanted))
            .map(|slot| {
                let mut object = serde_json::Map::new();
                object.insert("index".into(), serde_json::json!(slot.index));
                object.insert(
                    "unread".into(),
                    serde_json::json!(reading.block.is_unread(slot.index)),
                );
                for field in &fields {
                    object.insert(
                        magnetic_cmd::field_label(*field).into(),
                        match slot.get(*field) {
                            Some(mm) => serde_json::json!(mm),
                            None => serde_json::Value::Null,
                        },
                    );
                }
                serde_json::Value::Object(object)
            })
            .collect();
        let with_value = reading
            .block
            .keys
            .iter()
            .filter(|slot| !slot.is_empty())
            .count();
        let unread = reading
            .block
            .keys
            .iter()
            .filter(|slot| reading.block.is_unread(slot.index))
            .count();
        let payload = serde_json::json!({
            "board": {
                "vendor_id": board.vendor_id,
                "product_id": board.product_id,
                "model": board.model,
            },
            "precision": model.precision.vendor_name(),
            "step": model.precision.step(),
            "keys": model.keys,
            "key_count": with_value,
            "keys_without_value": model.keys as usize - with_value,
            "keys_unread": unread,
            "pages_read": reading.pages_read,
            "fields": fields.iter().map(|field| magnetic_cmd::field_label(*field)).collect::<Vec<_>>(),
            "key": key,
            "keys_read": keys,
        });
        println!("{}", serde_json::to_string_pretty(&payload).expect("json"));
        return ExitCode::SUCCESS;
    }

    println!(
        "{}",
        rust_i18n::t!("cli.magnetic.board", a0 = board.usb(), a1 = board.model)
    );
    for line in render_read(&reading, model, key) {
        println!("{line}");
    }
    ExitCode::SUCCESS
}

// ------------------------------------------------------------------- plan

fn plan_cmd(args: &[String]) -> ExitCode {
    let model = match model_for(args) {
        Ok(model) => model,
        Err(error) => return crate::fail(error),
    };
    let board = match board_from_args(args) {
        Ok(board) => board,
        Err(error) => return crate::fail(error),
    };
    if let Err(error) = assert_magnetic(&board) {
        return crate::fail(error);
    }
    let key = match required_key(args) {
        Ok(key) => key,
        Err(error) => return crate::fail(error),
    };
    let changes = match parse_changes(args) {
        Ok(changes) => changes,
        Err(error) => return crate::fail(error),
    };
    // Base: o arquivo que o operador apontou, ou a leitura 0xE5 desta sessão.
    // Nunca um bloco vazio.

    let base = match explicit_backup(args) {
        Some(path) => match base_from_file(&path, model) {
            Ok(base) => base,
            Err(error) => return crate::fail(error),
        },
        None => match base_from_board(&board, model) {
            Ok(base) => base,
            Err(error) => return crate::fail(error),
        },
    };
    let plan = match plan_from_capture(&base.capture, key, &changes) {
        Ok(plan) => plan,
        Err(error) => return crate::fail(cmd_error(error)),
    };
    println!(
        "{}",
        rust_i18n::t!("cli.magnetic.board", a0 = board.usb(), a1 = board.model)
    );
    for line in render_plan(&plan, &base.label()) {
        println!("{line}");
    }
    println!(
        "{}",
        rust_i18n::t!("cli.magnetic.dry_run_nothing_was_sent_use")
    );
    ExitCode::SUCCESS
}

// -------------------------------------------------------------------- set

fn set_cmd(args: &[String]) -> ExitCode {
    let model = match model_for(args) {
        Ok(model) => model,
        Err(error) => return crate::fail(error),
    };
    let board = match board_from_args(args) {
        Ok(board) => board,
        Err(error) => return crate::fail(error),
    };
    if let Err(error) = assert_magnetic(&board) {
        return crate::fail(error);
    }
    let key = match required_key(args) {
        Ok(key) => key,
        Err(error) => return crate::fail(error),
    };
    let changes = match parse_changes(args) {
        Ok(changes) => changes,
        Err(error) => return crate::fail(error),
    };
    let backup_path = flag_value(args, "--backup")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| board.magnetic_backup_path());

    if !has(args, "--yes") {
        // Sem --yes: a base é a leitura 0xE5 (read-only), o mesmo plano que o
        // --yes mandaria; nada é gravado e a saída é 2.
        let base = match base_from_board(&board, model) {
            Ok(base) => base,
            Err(error) => return crate::fail(error),
        };
        let plan = match plan_from_capture(&base.capture, key, &changes) {
            Ok(plan) => plan,
            Err(error) => return crate::fail(cmd_error(error)),
        };
        println!(
            "{}",
            rust_i18n::t!("cli.magnetic.board", a0 = board.usb(), a1 = board.model)
        );
        for line in render_plan(&plan, &base.label()) {
            println!("{line}");
        }
        println!(
            "{}",
            rust_i18n::t!(
                "cli.magnetic.dry_run_read_done_nothing_written",
                a0 = backup_path.display()
            )
        );
        return ExitCode::from(2);
    }

    let channel = match open_channel(&board, model) {
        Ok(channel) => channel,
        Err(error) => return crate::fail(error),
    };
    let family = match board.family() {
        Ok(family) => family,
        Err(error) => return crate::fail(error),
    };
    let mut session = MagneticSession::new(channel, model);

    // Captura → backup → plano (impresso) → escrita: a ordem inteira mora em
    // `write_with_backup`, e o backup é relido do disco antes do primeiro frame.
    let path_for_show = backup_path.clone();
    let usb = board.usb();
    let model_name = board.model.clone();
    let mut show = |plan: &epomaker_cli::magnetic_cmd::MagneticPlan, backup_bytes: usize| {
        println!(
            "{}",
            rust_i18n::t!(
                "cli.magnetic.backup_bytes_magnetic_region",
                a0 = path_for_show.display(),
                a1 = backup_bytes
            )
        );
        println!(
            "{}",
            rust_i18n::t!("cli.magnetic.board", a0 = usb, a1 = model_name)
        );
        for line in render_plan(plan, &BaseSource::Board.label()) {
            println!("{line}");
        }
    };
    let outcome = match magnetic_cmd::write_with_backup(
        &mut session,
        key,
        &changes,
        family,
        board.region_identity(),
        &backup_path,
        &mut show,
    ) {
        Ok(outcome) => outcome,
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.magnetic.error_the_write_was_not_completed",
                    a0 = error,
                    a1 = board.usb()
                )
            );
            return ExitCode::FAILURE;
        }
    };
    let plan = outcome.plan;
    if outcome.frames_sent == 0 {
        println!(
            "{}",
            rust_i18n::t!("cli.magnetic.nothing_to_change_key_already_has", a0 = key)
        );
        return ExitCode::SUCCESS;
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.magnetic.sent_frame_s_0x65_across_page",
            a0 = outcome.frames_sent,
            a1 = plan.pages_per_sub().len()
        )
    );

    // Releitura e comparação tecla a tecla.
    match session.read_block() {
        Ok(reading) => {
            let verdict = verify(&plan, &outcome.capture, &reading.block);
            println!("{}", render_verdict(&plan, &verdict, outcome.frames_sent));
            match verdict {
                Verdict::Applied => ExitCode::SUCCESS,
                _ => ExitCode::FAILURE,
            }
        }
        Err(error) => {
            println!(
                "{}",
                render_verdict(
                    &plan,
                    &Verdict::Timeout(error.to_string()),
                    outcome.frames_sent
                )
            );
            ExitCode::from(3)
        }
    }
}

// ---------------------------------------------------------------- restore

fn restore_cmd(args: &[String]) -> ExitCode {
    let path = match flag_value(args, "--backup") {
        Some(path) => std::path::PathBuf::from(path),
        None => {
            eprintln!(
                "{}",
                rust_i18n::t!("cli.usage.usage_epomaker_magnetic_restore_backup_path")
            );
            return ExitCode::FAILURE;
        }
    };
    let yes = has(args, "--yes");
    let family = match crate::family_flag(args) {
        Ok(family) => family,
        Err(error) => return crate::fail(error),
    };
    let board = match ids(args) {
        Some((vid, pid)) => match Board::from_registry_with_family(vid, pid, family) {
            Ok(board) => board,
            Err(error) => return crate::fail(error),
        },
        None => match rp::load_region(&path) {
            Ok(backup) => {
                let family = family.unwrap_or(backup.family);
                Board::for_family(
                    backup.identity.vendor_id,
                    backup.identity.product_id,
                    backup.identity.model.clone(),
                    family,
                )
            }
            Err(error) => return crate::fail(error),
        },
    };
    // O arquivo tem de carregar a região magnetic: recusa antes de abrir HID.
    if let Err(error) = magnetic_cmd::load_magnetic_backup(&path) {
        return crate::fail(cmd_error(error));
    }

    let only = [RegionKind::Magnetic];
    if !yes {
        let backup = match rp::load_region(&path) {
            Ok(backup) => backup,
            Err(error) => return crate::fail(error),
        };
        let family = match board.family() {
            Ok(family) => family,
            Err(error) => return crate::fail(error),
        };
        let prov = epomaker_ops::provider(family);
        if let Err(error) = rp::verify_region_identity(&backup, &board) {
            return crate::fail(error);
        }
        // Só a região magnetic é exigida do arquivo — ele não é um backup da
        // placa inteira, é a captura do bloco magnético.
        let view = rp::selected_provider(prov.as_ref(), &only);
        if let Err(error) = backup.verify_matches(view.as_ref()) {
            return crate::fail(CliError::Ops(error));
        }
        let report = match rp::plan_region_report_selected(view.as_ref(), &backup, &only) {
            Ok(report) => report,
            Err(error) => return crate::fail(error),
        };
        for line in &report.lines {
            println!("{line}");
        }
        println!(
            "{}",
            rust_i18n::t!(
                "cli.magnetic.dry_run_nothing_written_use_yes",
                a0 = board.usb()
            )
        );
        println!(
            "{}",
            rust_i18n::t!("cli.common.target", a0 = path.display())
        );
        return ExitCode::SUCCESS;
    }

    let mut backend = match crate::open_region_backend(&board) {
        Ok(backend) => backend,
        Err(error) => return crate::fail(error),
    };
    let outcome = match rp::run_region_restore_selected(&mut *backend, &board, &path, true, &only) {
        Ok(outcome) => outcome,
        Err(error) => return crate::fail(error),
    };
    println!(
        "{}",
        rust_i18n::t!("cli.common.path_region", a0 = outcome.family.label())
    );
    if outcome.applied.is_none() {
        println!("{}", outcome.report.render());
    }
    if let Some(applied) = &outcome.applied {
        for line in applied.report.render() {
            println!("{line}");
        }
        let report = &applied.report;
        println!(
            "{}",
            rust_i18n::t!(
                "cli.magnetic.restored_fillernormalized_unverifiable_skipped",
                a0 = report.restored(),
                a1 = report.filler_normalized().len(),
                a2 = report.unverifiable().len(),
                a3 = report.skipped()
            )
        );
        println!("{}", report.verdict());
        println!(
            "{}",
            rust_i18n::t!(
                "cli.magnetic.magnetic_region_write_s_verified",
                a0 = applied.writes,
                a1 = report.verified()
            )
        );
        if !report.is_complete() {
            return ExitCode::from(3);
        }
    }
    println!(
        "{}",
        rust_i18n::t!("cli.common.target", a0 = path.display())
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A capability é checada no catálogo, antes de qualquer HID: um gen2 que
    /// não declara `magnetic_axis` nem `rapid_trigger` é recusado sem frame.
    #[test]
    fn a_gen2_board_without_the_magnetic_capability_is_refused_before_any_frame() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let board = Board::for_family(0x0bad, 0x0bad, "gen2 sem eixo", BoardFamily::RoyuanGen2);
        let error = assert_magnetic(&board).expect_err("sem capability magnética");
        let text = error.to_string();
        assert!(text.contains("não declara eixo magnético"), "{text}");
        assert!(text.contains("nenhum frame foi enviado"), "{text}");
    }

    #[test]
    fn a_non_gen2_board_is_refused_with_the_family_message() {
        let board = Board::for_family(0x342d, 0xe489, "VIA", BoardFamily::Via);
        let error = assert_magnetic(&board).expect_err("família sem 0xE5");
        assert!(error.to_string().contains("0xE5/0x65"), "{error}");
    }
}
