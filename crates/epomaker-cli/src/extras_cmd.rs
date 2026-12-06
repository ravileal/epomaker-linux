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
    self, hex, option_value, parse_id, read_checked, Board, CfgError, HidBoard,
    WRITE_GAP_AFTER_MS, WRITE_GAP_BEFORE_MS,
};

pub const HELP: &str = "\
epomaker extras — comandos ROYUAN da Onda B (gen2 e yc500)

USO:
    epomaker extras VID PID [--family F] <subcomando> [flags]

Leituras (mandam GET, sem --yes):
    info
        GETOLED_VERSION 0xAD, GETMLED_VERSION 0xAE; no yc500 também
        GET_KEY_MAGNETISM_MODE 0x9D (gen2 não tem 0x1D/0x9D).
    report-rate [--get]
        GET_REPORT 0x83 (gen2) / 0x84 (yc500), índice no byte 2.
    kboption [--get]
        GET_KBOPTION 0x86 do yc500 (bitfield, 3 bytes). No gen2 use `settings`.
    screen-read --kind 16|24 --frame N --total N --delay N --width W --height H
                [--channel N] [--yes]
        Monta e envia GETTFTLCDDATA 0xA5 / GET_SCREEN_24BITDATA 0xA9 e mostra o
        ack e o buffer cru. O layout do payload da resposta NÃO está no bundle:
        só o ack (byte 1 == 1) é decodificado.

Escritas (plano em hex; --yes para enviar; --plan vence --yes):
    magnetism [--stream on|off] [--cal-min on|off] [--cal-max on|off]
              [--mode comfort|sensitive|gaming|custom]
        SET_MAGNETISM_REPOR 0x1B, SET_MAGNETISM_CAL 0x1C,
        SET_MAGNETISM_MAXIMUM_CALIBRATION 0x1E (todas as duas famílias) e
        SET_KEY_MAGNETISM_MODE 0x1D (yc500). 0x1C/0x1E calibram de verdade:
        o firmware varre o curso por 2 s.
    kboption --set BITFIELD,FN,PS [--channel N]
        SET_KBOPTION 0x06 do yc500, bitfield de 8 flags em hex.
    report-rate --set HZ [--channel N]
        SET_REPORT 0x03 (gen2) / 0x04 (yc500). 250 Hz não existe no yc500.
    gif --frame N --frames N --delay MS [--colours PATH]
        SET_USERGIF 0x12 + start (gen2) ou 0x18 + 0x19 (yc500). --colours é um
        arquivo binário de triplas RGB; o teto é 384 bytes (128 teclas).
    weather --forecast T,STATUS [--forecast ...] [--night]
        SET_OLEDWEATHER 0x2A, yc500, até três previsões.
    sku --set N --company NOME
        SET_SKU 0x50, gen2, e só com --company TITANHUB (o gate do vendor).
    sync-color --colours PATH
        sendSyncColor 0x0F, gen2, páginas de 56 bytes.
    macro-legacy --slot N --blob HEX
        SET_MACRO 0x0B da classe base do yc500 (a concreta usa 0x16).

Nenhum comando novo envia reset, erase, bootloader ou flash: esses opcodes estão
na blocklist e o comando imprime o motivo em vez de montar um frame.
";

/// Ponto de entrada: `args` começa em VID (o `extras` já foi consumido).
pub fn cli(args: &[String], family: Family) -> ExitCode {
    if profile_cmd::has(args, "--help") || profile_cmd::has(args, "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let vid = args.first().and_then(|text| parse_id(text));
    let pid = args.get(1).and_then(|text| parse_id(text));
    let (Some(_vid), Some(_pid)) = (vid, pid) else {
        eprintln!("usage: epomaker extras VID PID <info|magnetism|kboption|report-rate|gif|weather|sku|sync-color|screen-read|macro-legacy> [--yes]");
        return ExitCode::FAILURE;
    };
    let sub_index = first_positional(args, 2);
    let Some(sub_index) = sub_index else {
        eprintln!("usage: epomaker extras VID PID <info|magnetism|kboption|report-rate|gif|weather|sku|sync-color|screen-read|macro-legacy> [--yes]");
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
        other => Err(CfgError::Usage(format!(
            "subcomando desconhecido: {other:?}\n{HELP}"
        ))),
    };
    match outcome {
        Ok(unsupported) if unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("erro: {error}");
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
        other => Err(CfgError::Usage(format!(
            "{name}: esperava on/off (ou 1/0), veio {other:?}"
        ))),
    }
}

fn yes(args: &[String]) -> bool {
    profile_cmd::has(args, "--yes") && !profile_cmd::has(args, "--plan")
}

fn number(text: &str, max: u64, what: &str) -> Result<u64, CfgError> {
    let value = text
        .trim()
        .parse::<u64>()
        .map_err(|_| CfgError::Usage(format!("{what}: {text:?} não é um número")))?;
    if value > max {
        return Err(CfgError::Usage(format!(
            "{what}: {value} acima do máximo {max}"
        )));
    }
    Ok(value)
}

/// Imprime o plano: comando, quantidade de frames e os bytes de cada um.
fn print_plan(label: &str, frames: &[Report]) {
    println!("{label}: {} frame(s), nada foi enviado", frames.len());
    for (index, frame) in frames.iter().enumerate() {
        println!("  [{index}] {}", hex(&frame[..20]));
    }
    println!("  (bytes 20..64 são padding; --yes envia)");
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
        Some(entry) => Err(CfgError::Usage(format!(
            "0x{:02x} {} está na blocklist: {}",
            entry.opcode, entry.name, entry.reason
        ))),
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
    println!("{label}: {} frame(s) enviados (NÃO VERIFICADO EM HARDWARE)", frames.len());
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
                "oled : {} (flash {})",
                version
                    .oled
                    .map(|value| format!("0x{value:04x}"))
                    .unwrap_or_else(|| "não reportado".to_string()),
                version
                    .flash
                    .map(|value| format!("0x{value:04x}"))
                    .unwrap_or_else(|| "não reportado".to_string()),
            ),
            Err(error) => println!("oled : resposta fora do layout: {error}"),
        },
        Err(error @ CfgError::Unsupported { .. }) => {
            println!("oled : {error}");
            unsupported.push(0xAD);
        }
        Err(error) => return Err(error),
    }

    let request = one(screen_data::encode_mled_version(family))?;
    match read_checked(&mut board, &request, "GETMLED_VERSION") {
        Ok(reply) => match screen_data::decode_mled_version(&reply) {
            Ok(version) => println!(
                "mled : {}",
                version
                    .map(|value| format!("0x{value:04x}"))
                    .unwrap_or_else(|| "não reportado".to_string())
            ),
            Err(error) => println!("mled : resposta fora do layout: {error}"),
        },
        Err(error @ CfgError::Unsupported { .. }) => {
            println!("mled : {error}");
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
                Ok(mode) => println!("mode : {}", mode.name()),
                Err(error) => println!("mode : resposta fora do layout: {error}"),
            },
            Err(error @ CfgError::Unsupported { .. }) => {
                println!("mode : {error}");
                unsupported.push(0x9D);
            }
            Err(error) => return Err(error),
        }

        let request = one(kboption::encode_get(family, 0))?;
        match read_checked(&mut board, &request, "GET_KBOPTION") {
            Ok(reply) => match kboption::decode_get(&reply, 0) {
                Ok(option) => println!("kbopt: bitfield {:#04x}", option.bitfield()),
                Err(error) => println!("kbopt: resposta fora do layout: {error}"),
            },
            Err(error @ CfgError::Unsupported { .. }) => {
                println!("kbopt: {error}");
                unsupported.push(0x86);
            }
            Err(error) => return Err(error),
        }
    }

    let request = one(report_rate::encode_get(family, 0))?;
    match read_checked(&mut board, &request, "GET_REPORT") {
        Ok(reply) => match report_rate::decode(family, &reply) {
            Ok(Some(rate)) => println!("rate : {rate}"),
            Ok(None) => println!("rate : índice desconhecido"),
            Err(error) => println!("rate : resposta fora do layout: {error}"),
        },
        Err(error @ CfgError::Unsupported { .. }) => {
            println!("rate : {error}");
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
        labels.push(format!("SET_MAGNETISM_REPOR 0x1B = {}", u8::from(stream)));
    }
    if let Some(cal) = on_off(args, "--cal-min")? {
        frames.push(one(magnetism_ctl::encode_calibrate_min(family, cal))?);
        labels.push(format!("SET_MAGNETISM_CAL 0x1C = {}", u8::from(cal)));
    }
    if let Some(cal) = on_off(args, "--cal-max")? {
        frames.push(one(magnetism_ctl::encode_calibrate_max(family, cal))?);
        labels.push(format!(
            "SET_MAGNETISM_MAXIMUM_CALIBRATION 0x1E = {}",
            u8::from(cal)
        ));
    }
    if let Some(text) = option_value(args, "--mode") {
        let mode = magnetism_ctl::KeyMagnetismMode::parse(text).ok_or_else(|| {
            CfgError::Usage(format!(
                "--mode: {text:?} não é comfort, sensitive, gaming ou custom"
            ))
        })?;
        frames.push(one(magnetism_ctl::encode_key_mode(family, mode))?);
        labels.push(format!("SET_KEY_MAGNETISM_MODE 0x1D = {}", mode.name()));
    }
    if frames.is_empty() {
        return Err(CfgError::Usage(
            "magnetism: escolha ao menos uma de --stream, --cal-min, --cal-max, --mode"
                .to_string(),
        ));
    }
    if option_value(args, "--cal-min").is_some() || option_value(args, "--cal-max").is_some() {
        println!(
            "aviso: 0x1C/0x1E iniciam a varredura de calibração (2 s no vendor); \
             a tecla fica sem curso utilizável durante a varredura"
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
            "kboption 0x06/0x86 é o bitfield do yc500; no gen2 as opções estão em `settings`"
                .to_string(),
        ));
    }
    match option_value(args, "--set") {
        Some(text) => {
            let parts: Vec<&str> = text.split(',').map(str::trim).collect();
            if parts.len() != 3 {
                return Err(CfgError::Usage(
                    "kboption --set espera BITFIELD,FNMATRIX,POWERSAVE (ex.: C4,1,1)".to_string(),
                ));
            }
            let bitfield = u8::from_str_radix(parts[0].trim_start_matches("0x"), 16)
                .map_err(|_| CfgError::Usage(format!("bitfield {parts:?} não é hex")))?;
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
            let option = kboption::decode_get(&reply, channel)
                .map_err(|error| CfgError::Hw(format!("GET_KBOPTION fora do layout: {error}")))?;
            println!(
                "kboption : canal {} bitfield {:#04x} mac {} win-lock {} wasd {} led-off {} \
                 sled-off {} kbd-mode {} kbd-lock {} fn-matrix {} power-save {}",
                option.channel,
                option.bitfield(),
                option.mac,
                option.win_key_lock,
                option.wasd_swap,
                option.led_off,
                option.sled_off,
                option.keyboard_mode,
                option.keyboard_lock,
                option.fn_matrix,
                option.power_save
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
            CfgError::Usage(format!(
                "report-rate: {text:?} não é uma taxa conhecida (8000/4000/2000/1000/500/250/125)"
            ))
        })?;
        let frame = one(report_rate::encode_set(family, rate, channel))?;
        let unsupported = Vec::new();
        execute("report-rate", &[frame], args, family)?;
        return Ok(unsupported);
    }
    let request = one(report_rate::encode_get(family, channel))?;
    let mut board = open(args)?;
    let reply = read_checked(&mut board, &request, "GET_REPORT")?;
    let rate = report_rate::decode(family, &reply)
        .map_err(|error| CfgError::Hw(format!("GET_REPORT fora do layout: {error}")))?;
    match rate {
        Some(rate) => println!("report-rate: {rate} (índice {})", rate.index()),
        None => println!("report-rate: índice desconhecido para esta família (o vendor devolve vazio)"),
    }
    Ok(Vec::new())
}

// ---------------------------------------------------------------------------
// gif
// ---------------------------------------------------------------------------

fn read_colours(args: &[String]) -> Result<Vec<u8>, CfgError> {
    match option_value(args, "--colours") {
        Some(path) => std::fs::read(path)
            .map_err(|error| CfgError::Usage(format!("--colours {path:?}: {error}"))),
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
            "SET_OLEDWEATHER 0x2A é do yc500; o gen2 não tem o comando".to_string(),
        ));
    }
    let mut forecasts: Vec<(u8, u8)> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--forecast" {
            let text = args.get(index + 1).ok_or_else(|| {
                CfgError::Usage("--forecast espera TEMP,STATUS (ex.: 22,1)".to_string())
            })?;
            let (temp, status) = text.split_once(',').ok_or_else(|| {
                CfgError::Usage(format!("--forecast {text:?}: esperava TEMP,STATUS"))
            })?;
            forecasts.push((
                number(temp, 255, "--forecast temp")? as u8,
                number(status, 255, "--forecast status")? as u8,
            ));
            index += 2;
            continue;
        }
        index += 1;
    }
    if forecasts.is_empty() {
        return Err(CfgError::Usage(
            "weather: informe ao menos um --forecast TEMP,STATUS".to_string(),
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
    let text = option_value(args, "--set")
        .ok_or_else(|| CfgError::Usage("sku --set N --company TITANHUB".to_string()))?;
    let value = number(text, 255, "--set")? as u8;
    let company = option_value(args, "--company").unwrap_or("");
    let frame = one(sku::encode_set_sku(family, company, value)).map_err(|error| {
        CfgError::Usage(format!(
            "{error} (o vendor só envia SET_SKU quando company == \"{}\"; passe --company {})",
            sku::SKU_COMPANY,
            sku::SKU_COMPANY
        ))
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
            "sync-color: --colours PATH é obrigatório (triplas RGB, até 384 bytes)".to_string(),
        ));
    }
    let frames = sync_color::pages(family, &colours)
        .map_err(|error| CfgError::Usage(error.to_string()))?;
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
        CfgError::Usage(format!("--kind: {kind_text:?} não é 16 nem 24"))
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
    let (width, height) = match (option_value(args, "--width"), option_value(args, "--height")) {
        (Some(w), Some(h)) => (
            number(w, 65535, "--width")? as u16,
            number(h, 65535, "--height")? as u16,
        ),
        _ => {
            return Err(CfgError::Usage(
                "screen-read: --width e --height são obrigatórios".to_string(),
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
    let ack = screen_data::decode_ack(&reply, report[0])
        .map_err(|error| CfgError::Hw(format!("ack fora do layout: {error}")))?;
    println!(
        "screen-read 0x{:02x}: ack {} — payload da resposta não decodificado (layout ausente do bundle)",
        report[0],
        if ack { "pronto" } else { "aguardando" }
    );
    println!("  resposta (20 primeiros bytes): {}", hex(&reply[..20]));
    Ok(Vec::new())
}

// ---------------------------------------------------------------------------
// macro-legacy
// ---------------------------------------------------------------------------

fn macro_legacy(family: Family, args: &[String]) -> Result<Vec<u8>, CfgError> {
    if family != Family::Yc500 {
        return Err(CfgError::Usage(
            "macro-legacy é o 0x0B da classe base do yc500; no gen2 o SET_MACRO já é 0x0B \
             por `epomaker macro`"
                .to_string(),
        ));
    }
    let slot_text = option_value(args, "--slot")
        .ok_or_else(|| CfgError::Usage("macro-legacy --slot N --blob HEX".to_string()))?;
    let slot = number(slot_text, 255, "--slot")? as u8;
    let blob_text = option_value(args, "--blob")
        .ok_or_else(|| CfgError::Usage("macro-legacy --slot N --blob HEX".to_string()))?;
    let blob = decode_hex(blob_text)?;
    if blob.is_empty() {
        return Err(CfgError::Usage("macro-legacy: --blob vazio".to_string()));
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
        return Err(CfgError::Usage(format!("{text:?}: hex com número ímpar de dígitos")));
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&clean[i..i + 2], 16)
                .map_err(|_| CfgError::Usage(format!("{text:?} não é hexadecimal")))
        })
        .collect()
}

/// Abre o HID para uma leitura. `args[0]`/`args[1]` são VID/PID já validados.
fn open(args: &[String]) -> Result<HidBoard, CfgError> {
    let vid = parse_id(&args[0]).ok_or_else(|| CfgError::Usage("VID inválido".to_string()))?;
    let pid = parse_id(&args[1]).ok_or_else(|| CfgError::Usage("PID inválido".to_string()))?;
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
