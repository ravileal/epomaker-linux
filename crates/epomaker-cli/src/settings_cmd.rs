//! `settings` — debounce, sleep timers, auto-OS e o bloco KBOPTION, um de cada
//! vez.
//!
//! O codec já tinha os quatro pares (`GET/SET_DEBOUNCE`, `GET/SET_SLEEPTIME`,
//! `GET/SET_KBOPTION`, `GET/SET_AUTOOS`); aqui eles ganham uma linha de comando
//! com a mesma disciplina do `apply`: plano primeiro, `--yes` para escrever, um
//! frame por mudança, leitura de volta comparada.
//!
//! # Por que o eco não é retentado
//!
//! Medido na HE65 V2 (`3151:5030`, gen2): `0x89` (`GET_KBOPTION`) devolve o
//! próprio pedido. Nesta família o eco significa "não conheço este comando", e
//! reenviar não muda a resposta — só gasta a paciência do control endpoint. Um
//! eco vira portanto [`CfgError::Unsupported`], com a razão medida, e a escrita
//! correspondente **não acontece**: sem conseguir ler o "antes", não há como
//! conferir o "depois".
//!
//! # Nunca uma rajada
//!
//! Cada ajuste faz exatamente três frames: um `GET` do próprio bloco (o valor
//! antes), um `SET` (a mudança) e um `GET` (a conferência). A keymap nunca é
//! lida — 80 leituras coladas antes do primeiro `0x0A` são o que ensurdece a
//! placa.

use epomaker_hid::packet;
use royuan_codec::{
    config,
    opcodes::{Family, Os},
    read::{KbOption, SleepTime},
};

use crate::profile_cmd::{
    self, hex, parse_id, read_checked, unverified, Board, CfgError, ClosedBoard, HidBoard, Outcome,
    WRITE_GAP_AFTER_MS, WRITE_GAP_BEFORE_MS,
};

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.settings")
}

/// Um ajuste pedido em `--set`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    Debounce(u8),
    SleepTime(SleepTime),
    /// `[os, fn, anti, rt/25, wasd]` — os cinco bytes do `SET_KBOPTION`.
    KbOption([u8; 5]),
    AutoOs(bool),
}

impl Setting {
    pub fn label(&self) -> String {
        match self {
            Setting::Debounce(value) => {
                rust_i18n::t!("cli.settings.debounce", a0 = value).to_string()
            }
            Setting::SleepTime(sleep) => rust_i18n::t!(
                "cli.settings.sleeptime_min",
                a0 = sleep.time_bt,
                a1 = sleep.time_24,
                a2 = sleep.deep_bt,
                a3 = sleep.deep_24
            )
            .to_string(),
            Setting::KbOption(raw) => {
                rust_i18n::t!("cli.settings.kboption", a0 = hex(raw)).to_string()
            }
            Setting::AutoOs(value) => rust_i18n::t!(
                "cli.settings.autoos",
                a0 = if *value {
                    rust_i18n::t!("cli.common.on")
                } else {
                    rust_i18n::t!("cli.common.off")
                }
            )
            .to_string(),
        }
    }

    /// O nome do comando `SET_*`, para a mensagem de conferência.
    pub fn set_command(&self) -> &'static str {
        match self {
            Setting::Debounce(_) => "SET_DEBOUNCE",
            Setting::SleepTime(_) => "SET_SLEEPTIME",
            Setting::KbOption(_) => "SET_KBOPTION",
            Setting::AutoOs(_) => "SET_AUTOOS",
        }
    }

    pub fn get_command(&self) -> &'static str {
        match self {
            Setting::Debounce(_) => "GET_DEBOUNCE",
            Setting::SleepTime(_) => "GET_SLEEPTIME",
            Setting::KbOption(_) => "GET_KBOPTION",
            Setting::AutoOs(_) => "GET_AUTOOS",
        }
    }

    /// Bytes com significado no frame (o resto é padding do report de 64).
    pub fn used(&self) -> usize {
        match self {
            Setting::SleepTime(_) => 16,
            _ => 8,
        }
    }

    /// O frame de escrita, vindo do codec.
    pub fn frame(&self, family: Family) -> Result<[u8; 64], CfgError> {
        let report = match self {
            Setting::Debounce(value) => config::encode_set_debounce(family, *value),
            Setting::SleepTime(sleep) => config::encode_set_sleeptime(family, sleep),
            Setting::KbOption(raw) => kboption_frame(family, *raw),
            Setting::AutoOs(value) => config::encode_set_auto_os(*value),
        };
        report.map_err(|error| CfgError::Usage(error.to_string()))
    }
}

/// O frame de `SET_KBOPTION` a partir dos cinco bytes crus.
///
/// Passa pelo `KbOption` do codec para não inventar layout, mas valida cada
/// campo antes: o decoder do vendor mapeia `rt/25 > 5` para `0`, e um round-trip
/// que perde o valor enviado tornaria a conferência uma mentira.
fn kboption_frame(family: Family, raw: [u8; 5]) -> Result<[u8; 64], royuan_codec::Error> {
    let option = KbOption {
        system: Os::from_vendor_byte(raw[0]).unwrap_or(Os::Win),
        fn_index: raw[1],
        anti_mistouch: raw[2] != 0,
        rt_stab: raw[3].min(5) * 25,
        wasd_swap: raw[4] != 0,
    };
    config::encode_set_kboption(family, &option)
}

#[derive(Debug, Clone, Default)]
pub struct Args {
    pub vid: u16,
    pub pid: u16,
    pub get: bool,
    pub plan_only: bool,
    pub yes: bool,
    pub changes: Vec<Setting>,
}

pub fn parse(args: &[String]) -> Result<Args, CfgError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.settings");
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(CfgError::Usage(USAGE.to_string()));
    };
    let mut parsed = Args {
        vid,
        pid,
        get: false,
        plan_only: false,
        yes: false,
        changes: Vec::new(),
    };
    let mut index = 2;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "--get" => parsed.get = true,
            "--plan" => parsed.plan_only = true,
            "--yes" => parsed.yes = true,
            "--family" => index += 1, // consumido pelo main, que resolve a família
            "--set" => {
                let pair = args.get(index + 1).ok_or_else(|| {
                    CfgError::Usage(
                        rust_i18n::t!("cli.settings.set_requires_key_value_e_g").to_string(),
                    )
                })?;
                parsed.changes.push(parse_pair(pair)?);
                index += 1;
            }
            other => {
                let mut matched = false;
                for key in ["debounce", "sleeptime", "autoos", "kboption"] {
                    let prefix = format!("--{key}=");
                    if let Some(value) = other.strip_prefix(&prefix) {
                        parsed.changes.push(parse_pair(&format!("{key}={value}"))?);
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    return Err(CfgError::Usage(
                        rust_i18n::t!(
                            "cli.cli.unknown_argument",
                            a0 = format!("{:?}", other),
                            a1 = USAGE
                        )
                        .to_string(),
                    ));
                }
            }
        }
        index += 1;
    }
    Ok(parsed)
}

fn parse_pair(pair: &str) -> Result<Setting, CfgError> {
    let (key, value) = pair.split_once('=').ok_or_else(|| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.settings.expected_key_value_got_use_debounce",
                a0 = format!("{:?}", pair)
            )
            .to_string(),
        )
    })?;
    match key.trim().to_ascii_lowercase().as_str() {
        "debounce" => Ok(Setting::Debounce(
            number(value, u8::MAX as u64, "debounce")? as u8,
        )),
        "sleeptime" | "sleep" => Ok(Setting::SleepTime(parse_sleep(value)?)),
        "autoos" | "auto-os" => match number(value, 1, "autoos")? {
            0 => Ok(Setting::AutoOs(false)),
            1 => Ok(Setting::AutoOs(true)),
            _ => unreachable!("number limita a 1"),
        },
        "kboption" => Ok(Setting::KbOption(parse_kboption(value)?)),
        other => Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.settings.unknown_setting_use_debounce_sleeptime_autoos",
                a0 = other
            )
            .to_string(),
        )),
    }
}

fn number(text: &str, max: u64, what: &str) -> Result<u64, CfgError> {
    let text = text.trim();
    let value = text.parse::<u64>().map_err(|_| {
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

/// `--sleeptime=120` (os quatro) ou `--sleeptime=120,120,1680,1680`.
fn parse_sleep(text: &str) -> Result<SleepTime, CfgError> {
    let parts: Vec<&str> = text
        .split([',', '/'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    let words: Vec<u16> = parts
        .iter()
        .map(|part| {
            part.parse::<u16>().map_err(|_| {
                CfgError::Usage(
                    rust_i18n::t!(
                        "cli.settings.sleeptime_is_not_a_number",
                        a0 = format!("{:?}", part)
                    )
                    .to_string(),
                )
            })
        })
        .collect::<Result<_, _>>()?;
    match words.as_slice() {
        [all] => Ok(SleepTime {
            time_bt: *all,
            time_24: *all,
            deep_bt: *all,
            deep_24: *all,
        }),
        [time_bt, time_24, deep_bt, deep_24] => Ok(SleepTime {
            time_bt: *time_bt,
            time_24: *time_24,
            deep_bt: *deep_bt,
            deep_24: *deep_24,
        }),
        other => Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.settings.sleeptime_expected_1_or_4_numbers",
                a0 = other.len()
            )
            .to_string(),
        )),
    }
}

fn parse_kboption(text: &str) -> Result<[u8; 5], CfgError> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect();
    if clean.len() != 10 {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.settings.kboption_expects_10_hex_digits_5",
                a0 = format!("{:?}", text)
            )
            .to_string(),
        ));
    }
    let mut raw = [0u8; 5];
    for (index, slot) in raw.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&clean[index * 2..index * 2 + 2], 16).map_err(|_| {
            CfgError::Usage(
                rust_i18n::t!(
                    "cli.settings.kboption_is_not_hexadecimal",
                    a0 = format!("{:?}", text)
                )
                .to_string(),
            )
        })?;
    }
    if raw[0] > 3 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.settings.kboption_system_byte_outside_0_3", a0 = raw[0]).to_string(),
        ));
    }
    if raw[2] > 1 || raw[4] > 1 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.settings.kboption_anti_mistouch_and_wasd_are").to_string(),
        ));
    }
    if raw[3] > 5 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.settings.kboption_rt_25_above_5_125", a0 = raw[3]).to_string(),
        ));
    }
    Ok(raw)
}

/// `epomaker settings VID PID [--get] [--set ...] [--plan|--yes]`.
pub fn run(vid: u16, pid: u16, family: Family, args: &Args) -> Result<Outcome, CfgError> {
    if args.get && !args.changes.is_empty() {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.mouse.get_reads_and_set_writes_pick").to_string(),
        ));
    }
    let writes = !args.changes.is_empty();
    if writes && (args.plan_only || !args.yes) {
        let mut closed = ClosedBoard;
        return run_with_board(&mut closed, family, args);
    }
    let mut board = HidBoard::open(vid, pid)?;
    run_with_board(&mut board, family, args)
}

fn run_with_board(board: &mut dyn Board, family: Family, args: &Args) -> Result<Outcome, CfgError> {
    let mut outcome = Outcome::default();
    if args.changes.is_empty() {
        read_all(board, family, &mut outcome)?;
        return Ok(outcome);
    }
    if args.plan_only || !args.yes {
        print_plan(family, &args.changes)?;
        return Ok(outcome);
    }
    for setting in &args.changes {
        apply(board, family, setting, &mut outcome)?;
    }
    Ok(outcome)
}

/// `--get`: um GET por ajuste; um eco é anunciado e a leitura seguinte segue.
fn read_all(board: &mut dyn Board, family: Family, outcome: &mut Outcome) -> Result<(), CfgError> {
    match profile_cmd::read_debounce(board, family) {
        Ok(value) => println!("{}", rust_i18n::t!("cli.settings.debounce_2", a0 = value)),
        Err(error) => note_unsupported(error, "debounce", outcome)?,
    }
    match profile_cmd::read_sleeptime(board, family) {
        Ok(sleep) => println!(
            "{}",
            rust_i18n::t!(
                "cli.settings.sleeptime_min_2",
                a0 = sleep.time_bt,
                a1 = sleep.time_24,
                a2 = sleep.deep_bt,
                a3 = sleep.deep_24
            )
        ),
        Err(error) => note_unsupported(error, "sleeptime", outcome)?,
    }
    match profile_cmd::read_auto_os(board, family) {
        Ok(value) => println!(
            "{}",
            rust_i18n::t!(
                "cli.settings.autoos_2",
                a0 = if value {
                    rust_i18n::t!("cli.common.on")
                } else {
                    rust_i18n::t!("cli.common.off")
                }
            )
        ),
        Err(error) => note_unsupported(error, "autoos", outcome)?,
    }
    match profile_cmd::read_kboption(board, family) {
        Ok(option) => println!(
            "{}",
            rust_i18n::t!(
                "cli.settings.kboption_fn_anti_rt_ms_wasd",
                a0 = format!("{:?}", option.system),
                a1 = option.fn_index,
                a2 = option.anti_mistouch,
                a3 = option.rt_stab,
                a4 = option.wasd_swap
            )
        ),
        Err(error) => note_unsupported(error, "kboption", outcome)?,
    }
    Ok(())
}

/// Um erro `Unsupported` vira uma linha do relatório; os outros sobem.
fn note_unsupported(error: CfgError, label: &str, outcome: &mut Outcome) -> Result<(), CfgError> {
    match error {
        CfgError::Unsupported {
            opcode, message, ..
        } => {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.common.text",
                    a0 = format!("{:<9}", label),
                    a1 = message
                )
            );
            outcome.unsupported.push(opcode);
            Ok(())
        }
        other => Err(other),
    }
}

fn read_kboption_raw(board: &mut dyn Board, family: Family) -> Result<[u8; 5], CfgError> {
    let request = packet(family.options_get(), &[]);
    let reply = read_checked(board, &request, "GET_KBOPTION")?;
    let mut raw = [0u8; 5];
    raw.copy_from_slice(&reply[1..6]);
    Ok(raw)
}

fn apply(
    board: &mut dyn Board,
    family: Family,
    setting: &Setting,
    outcome: &mut Outcome,
) -> Result<(), CfgError> {
    match setting {
        Setting::Debounce(target) => {
            // O "antes" tolera o eco do valor 0 (byte-idêntico ao pedido); a
            // conferência depois da escrita, não.
            match profile_cmd::read_debounce(board, family) {
                Ok(before) => println!(
                    "{}",
                    rust_i18n::t!("cli.settings.debounce_before", a0 = before)
                ),
                Err(CfgError::Unsupported { message, .. }) => {
                    println!(
                        "{}",
                        rust_i18n::t!("cli.settings.debounce_before_undetermined", a0 = message)
                    )
                }
                Err(other) => return Err(other),
            }
            let frame = setting.frame(family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame[..setting.used()]))
            );
            board.write(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
            outcome.writes += 1;
            let after = profile_cmd::read_debounce(board, family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.settings.read_back_debounce", a0 = after)
            );
            if after != *target {
                return Err(CfgError::Mismatch {
                    command: setting.set_command(),
                    expected: rust_i18n::t!("cli.settings.debounce_3", a0 = target).to_string(),
                    found: rust_i18n::t!("cli.settings.debounce_3", a0 = after).to_string(),
                });
            }
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.settings.verdict_debounce_confirmed_by_read_back",
                    a0 = after
                )
            );
        }
        Setting::SleepTime(target) => {
            match profile_cmd::read_sleeptime(board, family) {
                Ok(before) => println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.settings.sleeptime_before_min",
                        a0 = before.time_bt,
                        a1 = before.time_24,
                        a2 = before.deep_bt,
                        a3 = before.deep_24
                    )
                ),
                Err(CfgError::Unsupported { message, .. }) => {
                    println!(
                        "{}",
                        rust_i18n::t!("cli.settings.sleeptime_before_undetermined", a0 = message)
                    )
                }
                Err(other) => return Err(other),
            }
            let frame = setting.frame(family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame[..setting.used()]))
            );
            board.write(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
            outcome.writes += 1;
            let after = profile_cmd::read_sleeptime(board, family)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.settings.read_back_sleeptime_min",
                    a0 = after.time_bt,
                    a1 = after.time_24,
                    a2 = after.deep_bt,
                    a3 = after.deep_24
                )
            );
            if after != *target {
                return Err(CfgError::Mismatch {
                    command: setting.set_command(),
                    expected: format!(
                        "{}/{}/{}/{}",
                        target.time_bt, target.time_24, target.deep_bt, target.deep_24
                    ),
                    found: format!(
                        "{}/{}/{}/{}",
                        after.time_bt, after.time_24, after.deep_bt, after.deep_24
                    ),
                });
            }
            println!(
                "{}",
                rust_i18n::t!("cli.settings.verdict_sleeptime_confirmed_by_read_back")
            );
        }
        Setting::AutoOs(target) => {
            match profile_cmd::read_auto_os(board, family) {
                Ok(before) => {
                    println!(
                        "{}",
                        rust_i18n::t!(
                            "cli.settings.autoos_before",
                            a0 = if before {
                                rust_i18n::t!("cli.common.on")
                            } else {
                                rust_i18n::t!("cli.common.off")
                            }
                        )
                    )
                }
                Err(CfgError::Unsupported { message, .. }) => {
                    println!(
                        "{}",
                        rust_i18n::t!("cli.settings.autoos_before_undetermined", a0 = message)
                    )
                }
                Err(other) => return Err(other),
            }
            let frame = setting.frame(family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame[..setting.used()]))
            );
            board.write(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
            outcome.writes += 1;
            let after = profile_cmd::read_auto_os(board, family)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.settings.read_back_autoos",
                    a0 = if after {
                        rust_i18n::t!("cli.common.on")
                    } else {
                        rust_i18n::t!("cli.common.off")
                    }
                )
            );
            if after != *target {
                return Err(CfgError::Mismatch {
                    command: setting.set_command(),
                    expected: rust_i18n::t!("cli.settings.autoos_3", a0 = u8::from(*target))
                        .to_string(),
                    found: rust_i18n::t!("cli.settings.autoos_3", a0 = u8::from(after)).to_string(),
                });
            }
            println!(
                "{}",
                rust_i18n::t!("cli.settings.verdict_auto_os_confirmed_by_read")
            );
        }
        Setting::KbOption(target) => {
            let before = read_kboption_raw(board, family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.settings.kboption_before", a0 = hex(&before))
            );
            let frame = setting.frame(family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame[..setting.used()]))
            );
            board.write(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
            outcome.writes += 1;
            let after = read_kboption_raw(board, family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.settings.read_back_kboption", a0 = hex(&after))
            );
            if after != *target {
                return Err(CfgError::Mismatch {
                    command: setting.set_command(),
                    expected: hex(target),
                    found: hex(&after),
                });
            }
            println!(
                "{}",
                rust_i18n::t!("cli.settings.verdict_kboption_confirmed_by_read_back")
            );
        }
    }
    Ok(())
}

fn print_plan(family: Family, changes: &[Setting]) -> Result<(), CfgError> {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.settings.plan_configuration_write_s_one_frame",
            a0 = changes.len(),
            a1 = family.name()
        )
    );
    for (index, setting) in changes.iter().enumerate() {
        let frame = setting.frame(family)?;
        println!(
            "{}",
            rust_i18n::t!(
                "cli.mouse.0x_1_frame",
                a0 = index + 1,
                a1 = setting.label(),
                a2 = setting.set_command(),
                a3 = format!("{:02x}", frame[0])
            )
        );
        println!(
            "{}",
            rust_i18n::t!("cli.common.frame_4", a0 = hex(&frame[..setting.used()]))
        );
        println!(
            "{}",
            rust_i18n::t!(
                "cli.settings.before_after_1_frame_each_never",
                a0 = setting.get_command()
            )
        );
    }
    println!("  {}", profile_cmd::cadence_line());
    println!(
        "{}",
        rust_i18n::t!(
            "cli.settings.the_frames_come_from_the_codec",
            a0 = unverified()
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_cmd::fake::FakeBoard;

    fn args(changes: Vec<Setting>) -> Args {
        Args {
            vid: 0x3151,
            pid: 0x5030,
            get: false,
            plan_only: false,
            yes: true,
            changes,
        }
    }

    #[test]
    fn o_plano_nao_envia_nada() {
        let mut board = FakeBoard::he65_v2();
        let mut parsed = args(vec![Setting::Debounce(9), Setting::AutoOs(true)]);
        parsed.yes = false;
        let outcome = run_with_board(&mut board, Family::Gen2, &parsed).expect("plano");
        assert_eq!(board.reads.len(), 0);
        assert_eq!(board.write_count(), 0);
        assert_eq!(outcome.writes, 0);
    }

    #[test]
    fn cada_ajuste_escreve_exatamente_um_frame() {
        let mut board = FakeBoard::he65_v2();
        let outcome = run_with_board(&mut board, Family::Gen2, &args(vec![Setting::Debounce(9)]))
            .expect("um ajuste");
        assert_eq!(board.write_count(), 1);
        let frame = board.written()[0];
        assert_eq!(frame[0], 0x06);
        assert_eq!(frame[1], 9);
        assert_eq!(frame[7], 0xF0, "checksum de 0x06 com 9");
        assert_eq!(board.writes[0].1, WRITE_GAP_BEFORE_MS);
        assert_eq!(board.writes[0].2, WRITE_GAP_AFTER_MS);
        assert_eq!(board.debounce, 9);
        assert_eq!(outcome.writes, 1);
        assert_eq!(board.keymap_reads, 0, "nunca lê a keymap antes de escrever");
    }

    #[test]
    fn dois_ajustes_sao_dois_frames_distintos() {
        let mut board = FakeBoard::he65_v2();
        run_with_board(
            &mut board,
            Family::Gen2,
            &args(vec![Setting::Debounce(4), Setting::AutoOs(true)]),
        )
        .expect("dois ajustes");
        let opcodes: Vec<u8> = board.written().iter().map(|frame| frame[0]).collect();
        assert_eq!(opcodes, vec![0x06, 0x17]);
        assert!(board.autoos);
        assert_eq!(board.keymap_reads, 0);
    }

    #[test]
    fn o_sleeptime_ocupa_dezeseis_bytes() {
        let mut board = FakeBoard::he65_v2();
        run_with_board(
            &mut board,
            Family::Gen2,
            &args(vec![Setting::SleepTime(SleepTime {
                time_bt: 10,
                time_24: 20,
                deep_bt: 1680,
                deep_24: 1680,
            })]),
        )
        .expect("sleeptime");
        let frame = board.written()[0];
        assert_eq!(frame[0], 0x11);
        assert_eq!(&frame[8..16], &[10, 0, 20, 0, 0x90, 0x06, 0x90, 0x06]);
        assert_eq!(frame[7], 0xEE, "checksum só cobre 0..=6");
        assert_eq!(board.sleep.time_bt, 10);
    }

    #[test]
    fn o_kboption_numa_placa_que_entende_escreve_um_frame() {
        let mut board = FakeBoard::he65_v2().kboption_supported();
        run_with_board(
            &mut board,
            Family::Gen2,
            &args(vec![Setting::KbOption([0, 3, 0, 4, 0])]),
        )
        .expect("kboption suportada");
        assert_eq!(board.write_count(), 1);
        let frame = board.written()[0];
        assert_eq!(frame[0], 0x09);
        assert_eq!(&frame[1..6], &[0, 3, 0, 4, 0]);
        assert_eq!(board.kboption, [0, 3, 0, 4, 0]);
    }

    #[test]
    fn o_kboption_que_ecoa_vira_nao_suportada_sem_retry_e_sem_escrita() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut board = FakeBoard::he65_v2().echoing(0x89);
        let error = run_with_board(
            &mut board,
            Family::Gen2,
            &args(vec![Setting::KbOption([0, 0, 0, 0, 0])]),
        )
        .expect_err("eco é erro tipado");
        match &error {
            CfgError::Unsupported {
                opcode, message, ..
            } => {
                assert_eq!(*opcode, 0x89);
                assert!(message.contains("não suportada nesta placa"), "{message}");
            }
            other => panic!("esperava Unsupported, veio {other:?}"),
        }
        assert_eq!(board.reads.len(), 1, "um pedido, nenhum retry");
        assert_eq!(board.write_count(), 0, "sem ler o antes, não se escreve");
    }

    #[test]
    fn o_get_anuncia_o_eco_e_segue_para_os_outros() {
        let mut board = FakeBoard::he65_v2().echoing(0x89);
        let mut parsed = args(Vec::new());
        parsed.get = true;
        let outcome = run_with_board(&mut board, Family::Gen2, &parsed).expect("--get");
        assert_eq!(outcome.unsupported, vec![0x89], "só o KBOPTION ecoa");
        assert_eq!(board.write_count(), 0);
        assert_eq!(board.keymap_reads, 0);
    }

    #[test]
    fn leitura_de_volta_divergente_aborta() {
        let mut board = FakeBoard::he65_v2();
        board.ignore_writes = true;
        let error = run_with_board(&mut board, Family::Gen2, &args(vec![Setting::Debounce(9)]))
            .expect_err("divergência aborta");
        match &error {
            CfgError::Mismatch {
                command,
                expected,
                found,
            } => {
                assert_eq!(*command, "SET_DEBOUNCE");
                assert_eq!(expected, "debounce 9");
                assert_eq!(found, "debounce 5");
            }
            other => panic!("esperava Mismatch, veio {other:?}"),
        }
        assert_eq!(board.write_count(), 1);
    }

    #[test]
    fn o_plano_completa_com_uma_placa_fechada() {
        let mut closed = ClosedBoard;
        let mut parsed = args(vec![Setting::Debounce(9)]);
        parsed.yes = false;
        assert!(run_with_board(&mut closed, Family::Gen2, &parsed).is_ok());
    }

    #[test]
    fn o_parse_aceita_as_duas_formas() {
        let v = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let parsed = parse(&v("3151 5030 --set debounce=7 --autoos=1 --sleeptime=120")).unwrap();
        assert_eq!(parsed.vid, 0x3151);
        assert_eq!(parsed.changes.len(), 3);
        assert_eq!(parsed.changes[0], Setting::Debounce(7));
        assert_eq!(parsed.changes[1], Setting::AutoOs(true));
        assert_eq!(
            parsed.changes[2],
            Setting::SleepTime(SleepTime {
                time_bt: 120,
                time_24: 120,
                deep_bt: 120,
                deep_24: 120
            })
        );
    }

    #[test]
    fn o_kboption_exige_cinco_bytes_validos() {
        assert!(parse_kboption("0000000000").is_ok());
        assert!(parse_kboption("0000").is_err());
        assert!(
            parse_kboption("0700000000").is_err(),
            "sistema fora de 0..=3"
        );
        assert!(parse_kboption("0000060000").is_err(), "rt/25 acima de 5");
    }
}
