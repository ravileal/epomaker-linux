//! `extras` — a Onda B pela CLI: os 28 comandos de gen2 e yc500 que o codec
//! ganhou, com a mesma disciplina das outras escritas.
//!
//! Regras (idênticas às de `settings`/`lighting`/`magnetic`):
//!
//! * sem `--yes` nada é enviado: o plano sai em hex e o comando termina 0;
//! * `--plan` vence `--yes`;
//! * leitura abre o HID e manda o `GET`; um eco vira "não suportada nesta placa"
//!   tipado, sem retry, e o relatório segue para a leitura seguinte;
//! * escrita faz um frame de cada vez, 10 ms antes e 100 ms depois;
//! * toda escrita é marcada NÃO VERIFICADO EM HARDWARE — os frames vêm do
//!   bundle do vendor, não de uma captura.
//!
//! O bloco magnético é o único caso com aviso extra: `0x1C`/`0x1E` iniciam uma
//! varredura de calibração de dois segundos e `0x1D` troca o modo de
//! sensibilidade global. Os dois exigem `--yes` explícito **e** a flag do
//! próprio comando (`--cal-min`, `--cal-max`, `--mode`), nunca um "sim" genérico.
//!
//! A blocklist é consultada antes de qualquer frame: um opcode recusado imprime
//! o motivo e o comando sai sem abrir dispositivo.

use std::process::ExitCode;

use royuan_codec::{
    blocklist, frame::Report, kboption, macro_blob, magnetism_ctl, opcodes::Family, report_rate,
    screen_data, sku, sync_color, user_gif,
};

use crate::profile_cmd::{
    self, hex, option_value, parse_id, read_checked, Board, CfgError, HidBoard, WRITE_GAP_AFTER_MS,
    WRITE_GAP_BEFORE_MS,
};

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.extras")
}

/// Ponto de entrada: `args` começa em VID (o `extras` já foi consumido).
pub fn cli(args: &[String], family: Family) -> ExitCode {
    if profile_cmd::has(args, "--help") || profile_cmd::has(args, "-h") {
        print!("{}", help());
        return ExitCode::SUCCESS;
    }
    let vid = args.first().and_then(|text| parse_id(text));
    let pid = args.get(1).and_then(|text| parse_id(text));
    let (Some(_vid), Some(_pid)) = (vid, pid) else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_extras_vid_pid_info")
        );
        return ExitCode::FAILURE;
    };
    let sub_index = first_positional(args, 2);
    let Some(sub_index) = sub_index else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_extras_vid_pid_info")
        );
        return ExitCode::FAILURE;
    };
    let sub = args[sub_index].as_str();
    // O subcomando pode vir antes ou depois de `--family`: as flags ficam todas
    // em `rest`, e o `--family` continua visível para o resolvedor do `main`.
    let rest = build_rest(args, sub_index);
    let outcome = match sub {
        "info" => info(family, &rest),
        "magnetism" => magnetism(family, &rest),
        "kboption" => kboption_cmd(family, &rest),
        "report-rate" => report_rate_cmd(family, &rest),
        "gif" => gif(family, &rest),
        "weather" => weather(family, &rest),
        "sku" => sku_cmd(family, &rest),
        "sync-color" => sync_color_cmd(family, &rest),
        "screen-read" => screen_read(family, &rest),
        "macro-legacy" => macro_legacy(family, &rest),
        other => Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.cli.unknown_subcommand",
                a0 = format!("{:?}", other),
                a1 = help()
            )
            .to_string(),
        )),
    };
    match outcome {
        Ok(unsupported) if unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            ExitCode::FAILURE
        }
    }
}

/// O primeiro token posicional a partir de `from`, pulando flags e os valores
/// de `--family`. É como o subcomando é achado em qualquer posição.
fn first_positional(args: &[String], from: usize) -> Option<usize> {
    let mut index = from;
    while index < args.len() {
        let arg = args[index].as_str();
        if arg == "--family" {
            index += 2;
            continue;
        }
        if arg.starts_with("--") || arg.starts_with('-') {
            index += 1;
            continue;
        }
        return Some(index);
    }
    None
}

/// O booleano de `--flag on|off|1|0|true|false`.
fn on_off(args: &[String], name: &str) -> Result<Option<bool>, CfgError> {
    let Some(text) = option_value(args, name) else {
        return Ok(None);
    };
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "ligado" => Ok(Some(true)),
        "0" | "off" | "false" | "desligado" => Ok(Some(false)),
        other => Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.extras.expected_on_off_or_1_0",
                a0 = name,
                a1 = format!("{:?}", other)
            )
            .to_string(),
        )),
    }
}

fn yes(args: &[String]) -> bool {
    profile_cmd::has(args, "--yes") && !profile_cmd::has(args, "--plan")
}

fn number(text: &str, max: u64, what: &str) -> Result<u64, CfgError> {
    let value = text.trim().parse::<u64>().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.error.is_not_a_number",
                a0 = what,
                a1 = format!("{:?}", text)
            )
            .to_string(),
        )
    })?;
    if value > max {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.error.above_the_maximum",
                a0 = what,
                a1 = value,
                a2 = max
            )
            .to_string(),
        ));
    }
    Ok(value)
}

/// Imprime o plano: comando, quantidade de frames e os bytes de cada um.
fn print_plan(label: &str, frames: &[Report]) {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.extras.frame_s_nothing_was_sent",
            a0 = label,
            a1 = frames.len()
        )
    );
    for (index, frame) in frames.iter().enumerate() {
        println!("  [{index}] {}", hex(&frame[..20]));
    }
    println!(
        "{}",
        rust_i18n::t!("cli.extras.bytes_20_64_are_padding_yes")
    );
}

/// Envia os frames em sequência, com a cadência do vendor.
fn send_frames(board: &mut dyn Board, frames: &[Report]) -> Result<(), CfgError> {
    for frame in frames {
        board.write(frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
    }
    Ok(())
}

/// A blocklist é consultada por qualquer comando antes de montar frame.
fn refuse(family: Family, opcode: u8) -> Result<(), CfgError> {
    match blocklist::refusal(family, opcode) {
        Some(entry) => Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.extras.0x_is_on_the_blocklist",
                a0 = format!("{:02x}", entry.opcode),
                a1 = entry.name,
                a2 = entry.reason
            )
            .to_string(),
        )),
        None => Ok(()),
    }
}

/// A disciplina comum: sem `--yes` imprime o plano e não abre dispositivo.
fn execute(
    label: &str,
    frames: &[Report],
    args: &[String],
    family: Family,
) -> Result<(), CfgError> {
    for frame in frames {
        refuse(family, frame[0])?;
    }
    if !yes(args) {
        print_plan(label, frames);
        return Ok(());
    }
    let mut board = open(args)?;
    send_frames(&mut board, frames)?;
    println!(
        "{}",
        rust_i18n::t!(
            "cli.extras.frame_s_sent_not_verified_on",
            a0 = label,
            a1 = frames.len()
        )
    );
    Ok(())
}

/// O frame de um `GET` que já é um builder do codec.
fn one(report: Result<Report, royuan_codec::Error>) -> Result<Report, CfgError> {
    report.map_err(|error| CfgError::Usage(error.to_string()))
}

// ---------------------------------------------------------------------------
// info
// ---------------------------------------------------------------------------

fn info(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    let mut board = open(args)?;
    let mut unsupported = Vec::new();

    let request = one(screen_data::encode_oled_version(family))?;
    match read_checked(&mut board, &request, "GETOLED_VERSION") {
        Ok(reply) => match screen_data::decode_oled_version(&reply) {
            Ok(version) => println!(
                "{}",
                rust_i18n::t!(
                    "cli.extras.oled_flash",
                    a0 = version
                        .oled
                        .map(|value| format!("0x{value:04x}"))
                        .unwrap_or_else(|| rust_i18n::t!("cli.extras.not_reported").to_string()),
                    a1 = version
                        .flash
                        .map(|value| format!("0x{value:04x}"))
                        .unwrap_or_else(|| rust_i18n::t!("cli.extras.not_reported").to_string())
                )
            ),
            Err(error) => println!(
                "{}",
                rust_i18n::t!("cli.extras.oled_reply_outside_the_layout", a0 = error)
            ),
        },
        Err(error @ CfgError::Unsupported { .. }) => {
            println!("{}", rust_i18n::t!("cli.extras.oled", a0 = error));
            unsupported.push(0xAD);
        }
        Err(error) => return Err(error),
    }

    let request = one(screen_data::encode_mled_version(family))?;
    match read_checked(&mut board, &request, "GETMLED_VERSION") {
        Ok(reply) => match screen_data::decode_mled_version(&reply) {
            Ok(version) => println!(
                "{}",
                rust_i18n::t!(
                    "cli.extras.mled",
                    a0 = version
                        .map(|value| format!("0x{value:04x}"))
                        .unwrap_or_else(|| rust_i18n::t!("cli.extras.not_reported").to_string())
                )
            ),
            Err(error) => println!(
                "{}",
                rust_i18n::t!("cli.extras.mled_reply_outside_the_layout", a0 = error)
            ),
        },
        Err(error @ CfgError::Unsupported { .. }) => {
            println!("{}", rust_i18n::t!("cli.extras.mled", a0 = error));
            unsupported.push(0xAE);
        }
        Err(error) => return Err(error),
    }

    if family == Family::Yc500 {
        let request = one(royuan_codec::read::build(
            0x9D,
            &[],
            royuan_codec::read::Framing::Classic,
        ))?;
        match read_checked(&mut board, &request, "GET_KEY_MAGNETISM_MODE") {
            Ok(reply) => match magnetism_ctl::decode_key_mode(family, &reply) {
                Ok(mode) => println!("{}", rust_i18n::t!("cli.extras.mode", a0 = mode.name())),
                Err(error) => println!(
                    "{}",
                    rust_i18n::t!("cli.extras.mode_reply_outside_the_layout", a0 = error)
                ),
            },
            Err(error @ CfgError::Unsupported { .. }) => {
                println!("{}", rust_i18n::t!("cli.extras.mode", a0 = error));
                unsupported.push(0x9D);
            }
            Err(error) => return Err(error),
        }

        let request = one(kboption::encode_get(family, 0))?;
        match read_checked(&mut board, &request, "GET_KBOPTION") {
            Ok(reply) => match kboption::decode_get(&reply, 0) {
                Ok(option) => println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.extras.kbopt_bitfield",
                        a0 = format!("{:#04x}", option.bitfield())
                    )
                ),
                Err(error) => println!(
                    "{}",
                    rust_i18n::t!("cli.extras.kbopt_reply_outside_the_layout", a0 = error)
                ),
            },
            Err(error @ CfgError::Unsupported { .. }) => {
                println!("{}", rust_i18n::t!("cli.extras.kbopt", a0 = error));
                unsupported.push(0x86);
            }
            Err(error) => return Err(error),
        }
    }

    let request = one(report_rate::encode_get(family, 0))?;
    match read_checked(&mut board, &request, "GET_REPORT") {
        Ok(reply) => match report_rate::decode(family, &reply) {
            Ok(Some(rate)) => println!("{}", rust_i18n::t!("cli.extras.rate", a0 = rate)),
            Ok(None) => println!("{}", rust_i18n::t!("cli.extras.rate_unknown_index")),
            Err(error) => println!(
                "{}",
                rust_i18n::t!("cli.extras.rate_reply_outside_the_layout", a0 = error)
            ),
        },
        Err(error @ CfgError::Unsupported { .. }) => {
            println!("{}", rust_i18n::t!("cli.extras.rate", a0 = error));
            unsupported.push(request[0]);
        }
        Err(error) => return Err(error),
    }
    Ok(unsupported)
}

// ---------------------------------------------------------------------------
// magnetism
// ---------------------------------------------------------------------------

fn magnetism(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    let mut frames = Vec::new();
    let mut labels = Vec::new();
    if let Some(stream) = on_off(args, "--stream")? {
        frames.push(one(magnetism_ctl::encode_report_stream(family, stream))?);
        labels.push(
            rust_i18n::t!("cli.extras.set_magnetism_repor_0x1b", a0 = u8::from(stream)).to_string(),
        );
    }
    if let Some(cal) = on_off(args, "--cal-min")? {
        frames.push(one(magnetism_ctl::encode_calibrate_min(family, cal))?);
        labels.push(
            rust_i18n::t!("cli.extras.set_magnetism_cal_0x1c", a0 = u8::from(cal)).to_string(),
        );
    }
    if let Some(cal) = on_off(args, "--cal-max")? {
        frames.push(one(magnetism_ctl::encode_calibrate_max(family, cal))?);
        labels.push(
            rust_i18n::t!(
                "cli.extras.set_magnetism_maximum_calibration_0x1e",
                a0 = u8::from(cal)
            )
            .to_string(),
        );
    }
    if let Some(text) = option_value(args, "--mode") {
        let mode = magnetism_ctl::KeyMagnetismMode::parse(text).ok_or_else(|| {
            CfgError::Usage(
                rust_i18n::t!(
                    "cli.extras.mode_is_not_comfort_sensitive_gaming",
                    a0 = format!("{:?}", text)
                )
                .to_string(),
            )
        })?;
        frames.push(one(magnetism_ctl::encode_key_mode(family, mode))?);
        labels.push(
            rust_i18n::t!("cli.extras.set_key_magnetism_mode_0x1d", a0 = mode.name()).to_string(),
        );
    }
    if frames.is_empty() {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.extras.magnetism_pick_at_least_one_of").to_string(),
        ));
    }
    if option_value(args, "--cal-min").is_some() || option_value(args, "--cal-max").is_some() {
        println!(
            "{}",
            rust_i18n::t!("cli.extras.warning_0x1c_0x1e_start_the_calibration")
        );
    }
    println!("{}", labels.join("; "));
    let unsupported = Vec::new();
    execute("magnetism", &frames, args, family)?;
    Ok(unsupported)
}

// ---------------------------------------------------------------------------
// kboption (yc500)
// ---------------------------------------------------------------------------

fn kboption_cmd(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    if family != Family::Yc500 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.extras.kboption_0x06_0x86_is_the_yc500").to_string(),
        ));
    }
    match option_value(args, "--set") {
        Some(text) => {
            let parts: Vec<&str> = text.split(',').map(str::trim).collect();
            if parts.len() != 3 {
                return Err(CfgError::Usage(
                    rust_i18n::t!("cli.extras.kboption_set_expects_bitfield_fnmatrix_powersave")
                        .to_string(),
                ));
            }
            let bitfield =
                u8::from_str_radix(parts[0].trim_start_matches("0x"), 16).map_err(|_| {
                    CfgError::Usage(
                        rust_i18n::t!(
                            "cli.extras.bitfield_is_not_hex",
                            a0 = format!("{:?}", parts)
                        )
                        .to_string(),
                    )
                })?;
            let fn_matrix = number(parts[1], 1, "fnmatrix")? != 0;
            let power_save = number(parts[2], 1, "powersave")? != 0;
            let channel = match option_value(args, "--channel") {
                Some(text) => number(text, 255, "channel")? as u8,
                None => 0,
            };
            let option = kboption::Yc500KbOption::from_bytes(
                channel,
                bitfield,
                u8::from(fn_matrix),
                u8::from(power_save),
            );
            let frame = one(kboption::encode_set(family, &option))?;
            let unsupported = Vec::new();
            execute("kboption", &[frame], args, family)?;
            Ok(unsupported)
        }
        None => {
            let channel = match option_value(args, "--channel") {
                Some(text) => number(text, 255, "channel")? as u8,
                None => 0,
            };
            let request = one(kboption::encode_get(family, channel))?;
            let mut board = open(args)?;
            let reply = read_checked(&mut board, &request, "GET_KBOPTION")?;
            let option = kboption::decode_get(&reply, channel).map_err(|error| {
                CfgError::Hw(
                    rust_i18n::t!("cli.extras.get_kboption_outside_the_layout", a0 = error)
                        .to_string(),
                )
            })?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.extras.kboption_channel_bitfield_mac_win_lock",
                    a0 = option.channel,
                    a1 = format!("{:#04x}", option.bitfield()),
                    a2 = option.mac,
                    a3 = option.win_key_lock,
                    a4 = option.wasd_swap,
                    a5 = option.led_off,
                    a6 = option.sled_off,
                    a7 = option.keyboard_mode,
                    a8 = option.keyboard_lock,
                    a9 = option.fn_matrix,
                    a10 = option.power_save
                )
            );
            Ok(Vec::new())
        }
    }
}

// ---------------------------------------------------------------------------
// report-rate
// ---------------------------------------------------------------------------

fn report_rate_cmd(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    let channel = match option_value(args, "--channel") {
        Some(text) => number(text, 255, "channel")? as u8,
        None => 0,
    };
    if let Some(text) = option_value(args, "--set") {
        let rate = report_rate::parse_rate(text).ok_or_else(|| {
            CfgError::Usage(
                rust_i18n::t!(
                    "cli.extras.report_rate_is_not_a_known",
                    a0 = format!("{:?}", text)
                )
                .to_string(),
            )
        })?;
        let frame = one(report_rate::encode_set(family, rate, channel))?;
        let unsupported = Vec::new();
        execute("report-rate", &[frame], args, family)?;
        return Ok(unsupported);
    }
    let request = one(report_rate::encode_get(family, channel))?;
    let mut board = open(args)?;
    let reply = read_checked(&mut board, &request, "GET_REPORT")?;
    let rate = report_rate::decode(family, &reply).map_err(|error| {
        CfgError::Hw(
            rust_i18n::t!("cli.extras.get_report_outside_the_layout", a0 = error).to_string(),
        )
    })?;
    match rate {
        Some(rate) => println!(
            "{}",
            rust_i18n::t!("cli.extras.report_rate_index", a0 = rate, a1 = rate.index())
        ),
        None => println!(
            "{}",
            rust_i18n::t!("cli.extras.report_rate_unknown_index_for_this")
        ),
    }
    Ok(Vec::new())
}

// ---------------------------------------------------------------------------
// gif
// ---------------------------------------------------------------------------

fn read_colours(args: &[String]) -> Result<Vec<u8>, CfgError> {
    match option_value(args, "--colours") {
        Some(path) => std::fs::read(path).map_err(|error| {
            CfgError::Usage(
                rust_i18n::t!("cli.extras.colours", a0 = format!("{:?}", path), a1 = error)
                    .to_string(),
            )
        }),
        None => Ok(Vec::new()),
    }
}

fn gif(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    let current = match option_value(args, "--frame") {
        Some(text) => number(text, 255, "--frame")? as u8,
        None => 0,
    };
    let total = match option_value(args, "--frames") {
        Some(text) => number(text, 255, "--frames")? as u8,
        None => user_gif::MIN_FRAMES,
    };
    let delay = match option_value(args, "--delay") {
        Some(text) => number(text, user_gif::MAX_FRAME_DELAY_MS as u64, "--delay")? as u16,
        None => 40,
    };
    let colours = read_colours(args)?;
    let frame = user_gif::GifFrame {
        current_frame: current,
        frame_num: total,
        delay_ms: delay,
    };
    let mut frames = vec![one(user_gif::encode_start(family))?];
    frames.extend(
        user_gif::pages(family, &frame, &colours)
            .map_err(|error| CfgError::Usage(error.to_string()))?,
    );
    let unsupported = Vec::new();
    execute("gif", &frames, args, family)?;
    Ok(unsupported)
}

// ---------------------------------------------------------------------------
// weather
// ---------------------------------------------------------------------------

fn weather(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    if family != Family::Yc500 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.extras.set_oledweather_0x2a_belongs_to_yc500").to_string(),
        ));
    }
    let mut forecasts: Vec<(u8, u8)> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--forecast" {
            let text = args.get(index + 1).ok_or_else(|| {
                CfgError::Usage(
                    rust_i18n::t!("cli.extras.forecast_expects_temp_status_e_g").to_string(),
                )
            })?;
            let (temp, status) = text.split_once(',').ok_or_else(|| {
                CfgError::Usage(
                    rust_i18n::t!(
                        "cli.extras.forecast_expected_temp_status",
                        a0 = format!("{:?}", text)
                    )
                    .to_string(),
                )
            })?;
            forecasts.push((
                number(temp, 255, &rust_i18n::t!("cli.extras.forecast_temp"))? as u8,
                number(status, 255, &rust_i18n::t!("cli.extras.forecast_status"))? as u8,
            ));
            index += 2;
            continue;
        }
        index += 1;
    }
    if forecasts.is_empty() {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.extras.weather_give_at_least_one_forecast").to_string(),
        ));
    }
    let night = profile_cmd::has(args, "--night");
    let mut frame = [0u8; 64];
    frame[0] = 0x2A;
    for (slot, (temp, status)) in forecasts.iter().take(3).enumerate() {
        frame[8 + 2 * slot] = *temp;
        frame[9 + 2 * slot] = *status;
    }
    frame[14] = u8::from(night);
    frame[7] = royuan_codec::frame::checksum_bit7(&frame);
    let unsupported = Vec::new();
    execute("weather", &[frame], args, family)?;
    Ok(unsupported)
}

// ---------------------------------------------------------------------------
// sku
// ---------------------------------------------------------------------------

fn sku_cmd(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    let text = option_value(args, "--set").ok_or_else(|| {
        CfgError::Usage(rust_i18n::t!("cli.extras.sku_set_n_company_titanhub").to_string())
    })?;
    let value = number(text, 255, "--set")? as u8;
    let company = option_value(args, "--company").unwrap_or("");
    let frame = one(sku::encode_set_sku(family, company, value)).map_err(|error| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.extras.the_vendor_only_sends_set_sku",
                a0 = error,
                a1 = sku::SKU_COMPANY,
                a2 = sku::SKU_COMPANY
            )
            .to_string(),
        )
    })?;
    let unsupported = Vec::new();
    execute("sku", &[frame], args, family)?;
    Ok(unsupported)
}

// ---------------------------------------------------------------------------
// sync-color
// ---------------------------------------------------------------------------

fn sync_color_cmd(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    let colours = read_colours(args)?;
    if colours.is_empty() {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.extras.sync_color_colours_path_is_required").to_string(),
        ));
    }
    let frames =
        sync_color::pages(family, &colours).map_err(|error| CfgError::Usage(error.to_string()))?;
    let unsupported = Vec::new();
    execute("sync-color", &frames, args, family)?;
    Ok(unsupported)
}

// ---------------------------------------------------------------------------
// screen-read
// ---------------------------------------------------------------------------

fn screen_read(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    let kind_text = option_value(args, "--kind").unwrap_or("16");
    let kind = screen_data::ScreenKind::parse(kind_text).ok_or_else(|| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.extras.kind_is_not_16_or_24",
                a0 = format!("{:?}", kind_text)
            )
            .to_string(),
        )
    })?;
    let frame = match option_value(args, "--frame") {
        Some(text) => number(text, 255, "--frame")? as u8,
        None => 0,
    };
    let total = match option_value(args, "--total") {
        Some(text) => number(text, 255, "--total")? as u8,
        None => 1,
    };
    let delay = match option_value(args, "--delay") {
        Some(text) => number(text, 255, "--delay")? as u8,
        None => 0,
    };
    let (width, height) = match (
        option_value(args, "--width"),
        option_value(args, "--height"),
    ) {
        (Some(w), Some(h)) => (
            number(w, 65535, "--width")? as u16,
            number(h, 65535, "--height")? as u16,
        ),
        _ => {
            return Err(CfgError::Usage(
                rust_i18n::t!("cli.extras.screen_read_width_and_height_are").to_string(),
            ))
        }
    };
    let channel = match option_value(args, "--channel") {
        Some(text) => number(text, 255, "--channel")? as u8,
        None => 0,
    };
    let request = screen_data::ScreenRequest {
        frame,
        total,
        delay_ms: delay,
        data_len: u32::from(width) * u32::from(height) * kind.bytes_per_pixel(),
        rect: [0, 0, width.saturating_sub(1), height.saturating_sub(1)],
        channel,
    };
    let report = one(screen_data::encode_read(family, kind, &request))?;
    if !yes(args) {
        print_plan("screen-read", &[report]);
        return Ok(Vec::new());
    }
    let mut board = open(args)?;
    let reply = board.read(&report, profile_cmd::READ_SETTLE_MS)?;
    if reply == report {
        return Err(CfgError::unsupported(report[0], "GETTFTLCDDATA"));
    }
    let ack = screen_data::decode_ack(&reply, report[0]).map_err(|error| {
        CfgError::Hw(rust_i18n::t!("cli.extras.ack_outside_the_layout", a0 = error).to_string())
    })?;
    println!(
        "{}",
        rust_i18n::t!(
            "cli.extras.screen_read_0x_ack_reply_payload",
            a0 = format!("{:02x}", report[0]),
            a1 = if ack { "pronto" } else { "aguardando" }
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.extras.reply_first_20_bytes", a0 = hex(&reply[..20]))
    );
    Ok(Vec::new())
}

// ---------------------------------------------------------------------------
// macro-legacy
// ---------------------------------------------------------------------------

fn macro_legacy(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    if family != Family::Yc500 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.extras.macro_legacy_is_yc500_base_class").to_string(),
        ));
    }
    let slot_text = option_value(args, "--slot").ok_or_else(|| {
        CfgError::Usage(rust_i18n::t!("cli.extras.macro_legacy_slot_n_blob_hex").to_string())
    })?;
    let slot = number(slot_text, 255, "--slot")? as u8;
    let blob_text = option_value(args, "--blob").ok_or_else(|| {
        CfgError::Usage(rust_i18n::t!("cli.extras.macro_legacy_slot_n_blob_hex").to_string())
    })?;
    let blob = decode_hex(blob_text)?;
    if blob.is_empty() {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.extras.macro_legacy_empty_blob").to_string(),
        ));
    }
    let mut frames = Vec::new();
    let pages = blob.len().div_ceil(macro_blob::MACRO_PAGE_PAYLOAD);
    for page in 0..pages {
        let start = page * macro_blob::MACRO_PAGE_PAYLOAD;
        let end = (start + macro_blob::MACRO_PAGE_PAYLOAD).min(blob.len());
        frames.push(one(macro_blob::encode_legacy_yc500_page(
            slot,
            page as u8,
            page + 1 == pages,
            &blob[start..end],
        ))?);
    }
    let unsupported = Vec::new();
    execute("macro-legacy", &frames, args, family)?;
    Ok(unsupported)
}

fn decode_hex(text: &str) -> Result<Vec<u8>, CfgError> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect();
    if clean.len() % 2 != 0 {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.extras.hex_with_odd_number_of_digits",
                a0 = format!("{:?}", text)
            )
            .to_string(),
        ));
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&clean[i..i + 2], 16).map_err(|_| {
                CfgError::Usage(
                    rust_i18n::t!("cli.extras.is_not_hexadecimal", a0 = format!("{:?}", text))
                        .to_string(),
                )
            })
        })
        .collect()
}

/// Abre o HID para uma leitura. `args[0]`/`args[1]` são VID/PID já validados.
fn open(args: &[String]) -> Result<HidBoard, CfgError> {
    let vid = parse_id(&args[0])
        .ok_or_else(|| CfgError::Usage(rust_i18n::t!("cli.extras.invalid_vid").to_string()))?;
    let pid = parse_id(&args[1])
        .ok_or_else(|| CfgError::Usage(rust_i18n::t!("cli.extras.invalid_pid").to_string()))?;
    HidBoard::open(vid, pid)
}

/// Monta os argumentos repassados aos handlers: preserva VID/PID (índices 0 e 1)
/// e remove apenas o token do subcomando.
fn build_rest(args: &[String], sub_index: usize) -> Vec<String> {
    let mut rest: Vec<String> = args[..2].to_vec();
    rest.extend(args[2..sub_index].iter().cloned());
    rest.extend(args[sub_index + 1..].iter().cloned());
    rest
}

#[cfg(test)]
mod tests {
    use super::{build_rest, first_positional};

    #[test]
    fn rest_preserves_vid_pid_when_family_comes_before_subcommand() {
        let args: Vec<String> = ["3151", "5030", "--family", "gen2", "info"]
            .into_iter()
            .map(String::from)
            .collect();
        let sub_index = first_positional(&args, 2).expect("subcommand index");
        let rest = build_rest(&args, sub_index);

        assert_eq!(rest[0], "3151");
        assert_eq!(rest[1], "5030");
        assert!(rest.contains(&"gen2".to_string()));
        assert!(rest.contains(&"--family".to_string()));
        assert!(!rest.contains(&"info".to_string()));
    }
}
