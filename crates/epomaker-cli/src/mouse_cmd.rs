//! `mouse` — os 14 ajustes do mouse CH585 pela linha de comando.
//!
//! O codec (`ch585-codec`) já montava e interpretava cada frame; o que faltava
//! era o caminho até a placa com a mesma disciplina do `apply`: ler o valor
//! antes, mostrar o frame em hex, escrever **um** frame por mudança, dormir
//! 10 ms antes e 100 ms depois, reler e comparar.
//!
//! # O que este comando cobre
//!
//! | ajuste | SET | GET | frame |
//! |---|---|---|---|
//! | DPI (até 8 estágios) | `0x10` | `0x90 [perfil]` | bloco de 56 bytes |
//! | polling rate | `0x08` | `0x88` | `[op, código]` |
//! | resposta da tecla | `0x0C` | `0x8C` | `[op, 1\|0]` |
//! | motion sync | `0x14` | `0x94` | `[op, 1\|0]` |
//! | angle tune | `0x18` | `0x98` | `[op, i8]` |
//! | always fire | `0x0B` | `0x8B` | `[op, segundos]` |
//! | lift-off | `0x11` | `0x91` | `[op, índice]` |
//! | debounce | `0x04` | `0x84` | `[op, ms]` |
//! | liberação da roda | `0x05` | `0x85` | `[op, ms]` |
//! | correção de linha | `0x12` | `0x92` | `[op, 1\|0]` |
//! | ripple control | `0x13` | `0x93` | `[op, 1\|0]` |
//! | kill mode (20K FPS) | `0x15` | `0x95` | `[op, 1\|0]` |
//! | LED do receptor | `0x19` | `0x99` | corpo a partir do índice 8 |
//! | perfil onboard | `0x02` | `0x82` | `[op, perfil]` |
//!
//! # Regras (as mesmas do `profile`/`settings`)
//!
//! 1. Sem `--yes` nada é enviado: o plano sai em hex e o comando termina 0.
//! 2. `--plan` vence `--yes`.
//! 3. Um GET que volta como eco vira [`CfgError::Unsupported`] e **não** é
//!    reenviado; a escrita que dependeria dele não acontece.
//! 4. Toda escrita é um frame só, com a cadência do vendor (10 ms / 100 ms).
//! 5. A leitura de volta é comparada; divergência aborta com
//!    [`CfgError::Mismatch`].
//!
//! O checksum é o da família CH585: `frame[7] = 0xFF - (soma(0..7) & 0xFF)`
//! (`ch585-codec::frame`), e é o que os testes conferem byte a byte.

use epomaker_hid::REPORT_LEN;

use ch585_codec::{
    buttons::{self, ButtonFunction},
    dpi::{self, DpiBlock, DpiSlot},
    info,
    performance::{self, KeyResponse},
    receiver_led::ReceiverLed,
    report_rate::{self, PollingRate, RatePolicy},
    sensor::{self, SensorProfile},
    Opcode,
};

use crate::profile_cmd::{
    hex, unverified, Board, CfgError, ClosedBoard, HidBoard, Outcome, READ_SETTLE_MS,
    WRITE_GAP_AFTER_MS, WRITE_GAP_BEFORE_MS,
};

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.mouse")
}

/// Maior perfil que o fio endereça.
pub const PROFILE_MAX: u8 = 7;
/// Estágios de DPI no bloco.
pub const DPI_SLOTS: usize = 8;

/// Um ajuste pedido em `--set`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MouseChange {
    /// Os estágios de DPI, em ordem; 1..=8 valores.
    Dpi(Vec<u16>),
    Polling(PollingRate),
    KeyResponse(KeyResponse),
    MotionSync(bool),
    AngleTune(i8),
    AlwaysFire(u8),
    LiftCutoff(u8),
    Debounce(u8),
    WheelRelease(u8),
    LineCorrection(bool),
    Ripple(bool),
    KillMode(bool),
    /// LED do receptor: `enabled` e os campos a trocar; `None` preserva o que a
    /// placa respondeu (por isso a leitura do antes é obrigatória aqui).
    ReceiverLed {
        enabled: bool,
        mode: Option<u8>,
        speed: Option<u8>,
        brightness: Option<u8>,
        rgb: Option<[u8; 3]>,
    },
    Profile(u8),
}

impl MouseChange {
    pub fn label(&self) -> String {
        match self {
            MouseChange::Dpi(values) => rust_i18n::t!(
                "cli.mouse.dpi",
                a0 = values
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            )
            .to_string(),
            MouseChange::Polling(rate) => {
                rust_i18n::t!("cli.mouse.polling_hz", a0 = rate.hz()).to_string()
            }
            MouseChange::KeyResponse(mode) => rust_i18n::t!(
                "cli.mouse.key_response",
                a0 = match mode {
                    KeyResponse::Stable => "stable",
                    KeyResponse::Extreme => "extreme",
                }
            )
            .to_string(),
            MouseChange::MotionSync(on) => on_off("motion-sync", *on),
            MouseChange::AngleTune(angle) => {
                rust_i18n::t!("cli.mouse.angle_tune", a0 = angle).to_string()
            }
            MouseChange::AlwaysFire(seconds) => {
                rust_i18n::t!("cli.mouse.always_fire_s", a0 = seconds).to_string()
            }
            MouseChange::LiftCutoff(index) => {
                rust_i18n::t!("cli.mouse.lift_off_index", a0 = index).to_string()
            }
            MouseChange::Debounce(ms) => {
                rust_i18n::t!("cli.mouse.debounce_ms", a0 = ms).to_string()
            }
            MouseChange::WheelRelease(ms) => {
                rust_i18n::t!("cli.mouse.wheel_release_ms", a0 = ms).to_string()
            }
            MouseChange::LineCorrection(on) => on_off("line-correction", *on),
            MouseChange::Ripple(on) => on_off("ripple", *on),
            MouseChange::KillMode(on) => on_off("kill-mode", *on),
            MouseChange::ReceiverLed { enabled, .. } => on_off("receiver-led", *enabled),
            MouseChange::Profile(profile) => {
                rust_i18n::t!("cli.mouse.profile", a0 = profile).to_string()
            }
        }
    }

    /// O nome do comando `SET_*`, para a mensagem de conferência.
    pub fn set_command(&self) -> &'static str {
        match self {
            MouseChange::Dpi(_) => "SET_SENSOR_DPI",
            MouseChange::Polling(_) => "SET_POLLING_RATE",
            MouseChange::KeyResponse(_) => "SET_KEY_RESPONSE",
            MouseChange::MotionSync(_) => "SET_MOTION_SYNC",
            MouseChange::AngleTune(_) => "SET_ANGLE_TUNE",
            MouseChange::AlwaysFire(_) => "SET_DOWNCOUNT",
            MouseChange::LiftCutoff(_) => "SET_LIFT_CUTOFF",
            MouseChange::Debounce(_) => "SET_DEBOUNCE",
            MouseChange::WheelRelease(_) => "SET_WHEEL_RELEASE_TIME",
            MouseChange::LineCorrection(_) => "SET_LINE_CORRECTION",
            MouseChange::Ripple(_) => "SET_RIPPLE_CONTROL",
            MouseChange::KillMode(_) => "SET_FPS_20000",
            MouseChange::ReceiverLed { .. } => "SET_RECEIVER_LED",
            MouseChange::Profile(_) => "SET_PROFILE",
        }
    }

    /// O nome do comando `GET_*` que serve de antes e de conferência.
    pub fn get_command(&self) -> &'static str {
        match self {
            MouseChange::Dpi(_) => "GET_SENSOR_DPI",
            MouseChange::Polling(_) => "GET_POLLING_RATE",
            MouseChange::KeyResponse(_) => "GET_KEY_RESPONSE",
            MouseChange::MotionSync(_) => "GET_MOTION_SYNC",
            MouseChange::AngleTune(_) => "GET_ANGLE_TUNE",
            MouseChange::AlwaysFire(_) => "GET_DOWNCOUNT",
            MouseChange::LiftCutoff(_) => "GET_LIFT_CUTOFF",
            MouseChange::Debounce(_) => "GET_DEBOUNCE",
            MouseChange::WheelRelease(_) => "GET_WHEEL_RELEASE_TIME",
            MouseChange::LineCorrection(_) => "GET_LINE_CORRECTION",
            MouseChange::Ripple(_) => "GET_RIPPLE_CONTROL",
            MouseChange::KillMode(_) => "GET_FPS_20000",
            MouseChange::ReceiverLed { .. } => "GET_RECEIVER_LED",
            MouseChange::Profile(_) => "GET_PROFILE",
        }
    }
}

fn on_off(what: &str, on: bool) -> String {
    rust_i18n::t!(
        "cli.mouse.text",
        a0 = what,
        a1 = if on {
            rust_i18n::t!("cli.common.on")
        } else {
            rust_i18n::t!("cli.common.off")
        }
    )
    .to_string()
}

/// A faixa de DPI do comando, como `--dpi-min`/`--dpi-max`/`--dpi-step` a
/// declaram. O modelo não entra aqui: o comando não consulta o catálogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiSpec {
    pub min: u16,
    pub max: u16,
    pub step: u16,
}

/// Por que a faixa declarada na linha de comando não serve.
///
/// Erro **tipado** (não uma string solta): os testes casam a variante, e o
/// `parse` só o converte em `CfgError::Usage` na borda, porque `CfgError` vive
/// no módulo compartilhado dos outros comandos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DpiSpecError {
    /// Valor que não cabe nos 16 bits do fio (o `as u16` antigo truncava).
    AboveWire { flag: &'static str, value: u64 },
    /// `--dpi-min` igual a zero.
    MinZero,
    /// `--dpi-min` maior que `--dpi-max`.
    MinAboveMax { min: u16, max: u16 },
    /// `--dpi-step` igual a zero (não divide nada).
    StepZero,
    /// Estágio pedido abaixo do mínimo declarado.
    ValueBelowMin { value: u16, min: u16 },
    /// Estágio pedido acima do máximo declarado.
    ValueAboveMax { value: u16, max: u16 },
    /// Estágio que não é múltiplo do passo.
    ValueOffStep { value: u16, step: u16 },
}

impl std::fmt::Display for DpiSpecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DpiSpecError::AboveWire { flag, value } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.mouse.does_not_fit_in_the_wire",
                    a0 = flag,
                    a1 = value,
                    a2 = u16::MAX
                )
            ),
            DpiSpecError::MinZero => {
                write!(
                    f,
                    "{}",
                    rust_i18n::t!("cli.mouse.dpi_min_0_the_sensor_minimum")
                )
            }
            DpiSpecError::MinAboveMax { min, max } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.mouse.dpi_min_greater_than_dpi_max", a0 = min, a1 = max)
            ),
            DpiSpecError::StepZero => {
                write!(
                    f,
                    "{}",
                    rust_i18n::t!("cli.mouse.dpi_step_0_divides_nothing")
                )
            }
            DpiSpecError::ValueBelowMin { value, min } => {
                write!(
                    f,
                    "{}",
                    rust_i18n::t!("cli.mouse.dpi_below_dpi_min", a0 = value, a1 = min)
                )
            }
            DpiSpecError::ValueAboveMax { value, max } => {
                write!(
                    f,
                    "{}",
                    rust_i18n::t!("cli.mouse.dpi_above_dpi_max", a0 = value, a1 = max)
                )
            }
            DpiSpecError::ValueOffStep { value, step } => {
                write!(
                    f,
                    "{}",
                    rust_i18n::t!("cli.mouse.dpi_is_not_a_multiple_of", a0 = value, a1 = step)
                )
            }
        }
    }
}

impl std::error::Error for DpiSpecError {}

impl DpiSpec {
    pub fn range(self) -> dpi::DpiRange {
        dpi::DpiRange {
            min: self.min,
            max: self.max,
            step: self.step,
        }
    }

    /// Valida a faixa contra o que o comando conhece: os 16 bits do fio e a
    /// coerência min ≤ max / passo > 0.
    pub fn validate(self) -> Result<(), DpiSpecError> {
        if self.min == 0 {
            return Err(DpiSpecError::MinZero);
        }
        if self.step == 0 {
            return Err(DpiSpecError::StepZero);
        }
        if self.min > self.max {
            return Err(DpiSpecError::MinAboveMax {
                min: self.min,
                max: self.max,
            });
        }
        Ok(())
    }

    /// Valida um estágio contra a faixa e o passo declarados.
    pub fn check_value(self, value: u16) -> Result<(), DpiSpecError> {
        if value < self.min {
            return Err(DpiSpecError::ValueBelowMin {
                value,
                min: self.min,
            });
        }
        if value > self.max {
            return Err(DpiSpecError::ValueAboveMax {
                value,
                max: self.max,
            });
        }
        if self.step != 0 && !value.is_multiple_of(self.step) {
            return Err(DpiSpecError::ValueOffStep {
                value,
                step: self.step,
            });
        }
        Ok(())
    }

    /// Valida todos os estágios de DPI pedidos em `--set`.
    pub fn check_changes(self, changes: &[MouseChange]) -> Result<(), DpiSpecError> {
        for change in changes {
            if let MouseChange::Dpi(values) = change {
                for value in values {
                    self.check_value(*value)?;
                }
            }
        }
        Ok(())
    }
}

fn spec_error(error: DpiSpecError) -> CfgError {
    CfgError::Usage(error.to_string())
}

#[derive(Debug, Clone)]
pub struct Args {
    pub vid: u16,
    pub pid: u16,
    pub get: bool,
    pub plan_only: bool,
    pub yes: bool,
    pub profile: u8,
    pub changes: Vec<MouseChange>,
    pub dpi: DpiSpec,
    pub sensor: SensorProfile,
    pub gap_ms: u64,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            vid: 0,
            pid: 0,
            get: false,
            plan_only: false,
            yes: false,
            profile: 0,
            changes: Vec::new(),
            dpi: DpiSpec {
                min: 50,
                max: 12_000,
                step: 50,
            },
            sensor: SensorProfile::PAW3395,
            gap_ms: 40,
        }
    }
}

pub fn parse(args: &[String]) -> Result<Args, CfgError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.mouse");
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(CfgError::Usage(USAGE.to_string()));
    };
    let mut parsed = Args {
        vid,
        pid,
        ..Args::default()
    };
    let mut index = 2;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "--get" => parsed.get = true,
            "--plan" => parsed.plan_only = true,
            "--yes" => parsed.yes = true,
            "--family" => index += 1, // consumido pelo main
            "--profile" => {
                let text = args.get(index + 1).ok_or_else(|| {
                    CfgError::Usage(
                        rust_i18n::t!("cli.mouse.profile_requires_a_number_0_7").to_string(),
                    )
                })?;
                parsed.profile = profile_number(text)?;
                index += 1;
            }
            "--dpi-min" => {
                parsed.dpi.min = dpi_flag(args, &mut index, "--dpi-min")?;
            }
            "--dpi-max" => {
                parsed.dpi.max = dpi_flag(args, &mut index, "--dpi-max")?;
            }
            "--dpi-step" => {
                parsed.dpi.step = dpi_flag(args, &mut index, "--dpi-step")?;
            }
            "--gap-ms" => {
                parsed.gap_ms = number_flag(args, &mut index, "--gap-ms")?;
            }
            "--sensor" => {
                let text = args.get(index + 1).ok_or_else(|| {
                    CfgError::Usage(rust_i18n::t!("cli.mouse.sensor_requires_a_name").to_string())
                })?;
                parsed.sensor = sensor_named(text)?;
                index += 1;
            }
            "--set" => {
                let pair = args.get(index + 1).ok_or_else(|| {
                    CfgError::Usage(
                        rust_i18n::t!("cli.mouse.set_requires_key_value_e_g").to_string(),
                    )
                })?;
                parsed.changes.push(parse_pair(pair)?);
                index += 1;
            }
            other if other.starts_with("--") && other.contains('=') => {
                let pair = other.trim_start_matches("--");
                parsed.changes.push(parse_pair(pair)?);
            }
            other => {
                return Err(CfgError::Usage(
                    rust_i18n::t!(
                        "cli.cli.unknown_argument",
                        a0 = format!("{:?}", other),
                        a1 = USAGE
                    )
                    .to_string(),
                ))
            }
        }
        index += 1;
    }
    parsed.dpi.validate().map_err(spec_error)?;
    parsed
        .dpi
        .check_changes(&parsed.changes)
        .map_err(spec_error)?;
    Ok(parsed)
}

fn number_flag(args: &[String], index: &mut usize, flag: &str) -> Result<u64, CfgError> {
    let text = args.get(*index + 1).ok_or_else(|| {
        CfgError::Usage(rust_i18n::t!("cli.mouse.requires_a_number", a0 = flag).to_string())
    })?;
    *index += 1;
    text.parse::<u64>().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.error.is_not_a_number",
                a0 = flag,
                a1 = format!("{:?}", text)
            )
            .to_string(),
        )
    })
}

/// Lê uma flag de DPI e recusa o que não cabe no u16 do fio, com erro tipado —
/// o `as u16` antigo truncava 70 000 para 4 464 em silêncio.
fn dpi_flag(args: &[String], index: &mut usize, flag: &'static str) -> Result<u16, CfgError> {
    let text = args.get(*index + 1).ok_or_else(|| {
        CfgError::Usage(rust_i18n::t!("cli.mouse.requires_a_number_0_65535", a0 = flag).to_string())
    })?;
    *index += 1;
    let value = text.parse::<u64>().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.error.is_not_a_number",
                a0 = flag,
                a1 = format!("{:?}", text)
            )
            .to_string(),
        )
    })?;
    u16::try_from(value).map_err(|_| spec_error(DpiSpecError::AboveWire { flag, value }))
}

fn profile_number(text: &str) -> Result<u8, CfgError> {
    let value = text.parse::<u8>().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.profile_is_not_a_number",
                a0 = format!("{:?}", text)
            )
            .to_string(),
        )
    })?;
    if value > PROFILE_MAX {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.profile_outside_0_frame_byte_1",
                a0 = value,
                a1 = PROFILE_MAX
            )
            .to_string(),
        ));
    }
    Ok(value)
}

fn sensor_named(text: &str) -> Result<SensorProfile, CfgError> {
    match text.to_ascii_lowercase().as_str() {
        "paw3395" => Ok(SensorProfile::PAW3395),
        "paw3399" => Ok(SensorProfile::PAW3399),
        "paw3950" => Ok(SensorProfile::PAW3950),
        "paw3311" => Ok(SensorProfile::PAW3311),
        "s205" => Ok(SensorProfile::S205),
        other => Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.unknown_sensor_use_paw3395_paw3399_paw3950",
                a0 = other
            )
            .to_string(),
        )),
    }
}

fn parse_pair(pair: &str) -> Result<MouseChange, CfgError> {
    let (key, value) = pair.split_once('=').ok_or_else(|| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.expected_key_value_got_use_debounce",
                a0 = format!("{:?}", pair)
            )
            .to_string(),
        )
    })?;
    match key.trim().to_ascii_lowercase().as_str() {
        "dpi" => Ok(MouseChange::Dpi(parse_dpi_list(value)?)),
        "dpi-slot" | "slot" => Ok(MouseChange::Dpi(parse_dpi_list(value)?)),
        "polling" | "rate" => Ok(MouseChange::Polling(parse_polling(value)?)),
        "key-response" | "keyresp" => Ok(MouseChange::KeyResponse(parse_key_response(value)?)),
        "motion-sync" | "motion" => Ok(MouseChange::MotionSync(parse_bool(value, "motion-sync")?)),
        "angle-tune" | "angle" => Ok(MouseChange::AngleTune(parse_angle(value)?)),
        "always-fire" | "alwaysfire" | "downcount" => {
            Ok(MouseChange::AlwaysFire(byte(value, 1, "always-fire")?))
        }
        "lift-off" | "lift" => Ok(MouseChange::LiftCutoff(lift_index(value)?)),
        "debounce" => Ok(MouseChange::Debounce(byte(value, 1, "debounce")?)),
        "wheel-release" | "wheel" => {
            Ok(MouseChange::WheelRelease(byte(value, 1, "wheel-release")?))
        }
        "line-correction" | "line" => Ok(MouseChange::LineCorrection(parse_bool(
            value,
            "line-correction",
        )?)),
        "ripple" | "ripple-control" => Ok(MouseChange::Ripple(parse_bool(value, "ripple")?)),
        "kill-mode" | "killmode" | "fps20000" => {
            Ok(MouseChange::KillMode(parse_bool(value, "kill-mode")?))
        }
        "receiver-led" | "led" => parse_receiver_led(value),
        "profile" => Ok(MouseChange::Profile(profile_number(value)?)),
        other => Err(CfgError::Usage(
            rust_i18n::t!("cli.mouse.unknown_setting_see_the_mouse_help", a0 = other).to_string(),
        )),
    }
}

fn parse_dpi_list(text: &str) -> Result<Vec<u16>, CfgError> {
    let parts: Vec<&str> = text
        .split([',', '/'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() || parts.len() > DPI_SLOTS {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.dpi_expects_1_comma_separated_values",
                a0 = DPI_SLOTS,
                a1 = parts.len()
            )
            .to_string(),
        ));
    }
    parts
        .iter()
        .map(|part| {
            part.parse::<u16>().map_err(|_| {
                CfgError::Usage(
                    rust_i18n::t!("cli.mouse.dpi_is_not_a_number", a0 = format!("{:?}", part))
                        .to_string(),
                )
            })
        })
        .collect()
}

fn parse_polling(text: &str) -> Result<PollingRate, CfgError> {
    let hz = text.trim().parse::<u32>().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.polling_is_not_a_hz_number",
                a0 = format!("{:?}", text)
            )
            .to_string(),
        )
    })?;
    PollingRate::from_hz(hz).ok_or_else(|| {
        CfgError::Usage(rust_i18n::t!("cli.mouse.polling_hz_is_not_in_the", a0 = hz).to_string())
    })
}

fn parse_key_response(text: &str) -> Result<KeyResponse, CfgError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "extreme" | "1" => Ok(KeyResponse::Extreme),
        "stable" | "0" => Ok(KeyResponse::Stable),
        other => Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.key_response_is_neither_stable_nor",
                a0 = format!("{:?}", other)
            )
            .to_string(),
        )),
    }
}

fn parse_bool(text: &str, what: &str) -> Result<bool, CfgError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "ligado" | "true" | "sim" => Ok(true),
        "0" | "off" | "desligado" | "false" | "nao" | "não" => Ok(false),
        other => Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.is_neither_on_nor_off",
                a0 = what,
                a1 = format!("{:?}", other)
            )
            .to_string(),
        )),
    }
}

fn parse_angle(text: &str) -> Result<i8, CfgError> {
    let value: i32 = text.trim().parse().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.angle_tune_is_not_a_number",
                a0 = format!("{:?}", text)
            )
            .to_string(),
        )
    })?;
    if !(-90..=90).contains(&value) {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.mouse.angle_tune_outside_90_90_degrees", a0 = value).to_string(),
        ));
    }
    Ok(value as i8)
}

fn lift_index(text: &str) -> Result<u8, CfgError> {
    let text = text.trim();
    // Aceita `1` (índice) ou `1mm`/`1.0mm` (o mm do sensor).
    if let Some(mm_text) = text.strip_suffix("mm") {
        let mm: f32 = mm_text.trim().parse().map_err(|_| {
            CfgError::Usage(
                rust_i18n::t!(
                    "cli.mouse.lift_off_is_not_a_number",
                    a0 = format!("{:?}", text)
                )
                .to_string(),
            )
        })?;
        return SensorProfile::PAW3395
            .lift_cutoff_index(mm)
            .or_else(|| SensorProfile::PAW3399.lift_cutoff_index(mm))
            .or_else(|| SensorProfile::PAW3950.lift_cutoff_index(mm))
            .ok_or_else(|| {
                CfgError::Usage(
                    rust_i18n::t!("cli.mouse.lift_off_mm_exists_in_no", a0 = mm).to_string(),
                )
            });
    }
    let index: u8 = text.parse().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.lift_off_is_not_an_index",
                a0 = format!("{:?}", text)
            )
            .to_string(),
        )
    })?;
    if index > 2 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.mouse.lift_off_index_outside_0_2", a0 = index).to_string(),
        ));
    }
    Ok(index)
}

fn parse_receiver_led(text: &str) -> Result<MouseChange, CfgError> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("off") {
        return Ok(MouseChange::ReceiverLed {
            enabled: false,
            mode: None,
            speed: None,
            brightness: None,
            rgb: None,
        });
    }
    if text.eq_ignore_ascii_case("on") {
        return Ok(MouseChange::ReceiverLed {
            enabled: true,
            mode: None,
            speed: None,
            brightness: None,
            rgb: None,
        });
    }
    let parts: Vec<&str> = text.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.mouse.receiver_led_expects_mode_speed_brightness").to_string(),
        ));
    }
    let mode = byte(parts[0], 0, &rust_i18n::t!("cli.mouse.receiver_led_mode"))?;
    let speed = byte(parts[1], 0, &rust_i18n::t!("cli.mouse.receiver_led_speed"))?;
    let brightness = byte(
        parts[2],
        0,
        &rust_i18n::t!("cli.mouse.receiver_led_brightness"),
    )?;
    let rgb = parse_rgb(parts[3])?;
    Ok(MouseChange::ReceiverLed {
        enabled: true,
        mode: Some(mode),
        speed: Some(speed),
        brightness: Some(brightness),
        rgb: Some(rgb),
    })
}

fn parse_rgb(text: &str) -> Result<[u8; 3], CfgError> {
    let clean = text.trim_start_matches('#').trim_start_matches("0x");
    if clean.len() != 6 {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.receiver_led_colour_is_not_rrggbb",
                a0 = format!("{:?}", text)
            )
            .to_string(),
        ));
    }
    let mut rgb = [0u8; 3];
    for (index, slot) in rgb.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&clean[index * 2..index * 2 + 2], 16).map_err(|_| {
            CfgError::Usage(
                rust_i18n::t!(
                    "cli.mouse.receiver_led_colour_is_not_hexadecimal",
                    a0 = format!("{:?}", text)
                )
                .to_string(),
            )
        })?;
    }
    Ok(rgb)
}

fn byte(text: &str, min: u8, what: &str) -> Result<u8, CfgError> {
    let text = text.trim();
    let value: u16 = text.parse().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.error.is_not_a_number",
                a0 = what,
                a1 = format!("{:?}", text)
            )
            .to_string(),
        )
    })?;
    if value < u16::from(min) || value > 255 {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.mouse.outside_255", a0 = what, a1 = value, a2 = min).to_string(),
        ));
    }
    Ok(value as u8)
}

fn parse_id(text: &str) -> Option<u16> {
    let text = text.trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(text, 16).ok()
}

// ---------------------------------------------------------------------------
// Execução
// ---------------------------------------------------------------------------

/// `epomaker mouse VID PID [--get] [--set ...] [--plan|--yes]`.
pub fn run(args: &Args) -> Result<Outcome, CfgError> {
    if args.get && !args.changes.is_empty() {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.mouse.get_reads_and_set_writes_pick").to_string(),
        ));
    }
    // O plano nunca abre o HID: uma placa fechada que recusaria qualquer frame.
    if args.plan_only || (!args.changes.is_empty() && !args.yes) {
        let mut closed = ClosedBoard;
        return run_with_board(&mut closed, args);
    }
    let mut board = HidBoard::open(args.vid, args.pid)?;
    run_with_board(&mut board, args)
}

fn run_with_board(board: &mut dyn Board, args: &Args) -> Result<Outcome, CfgError> {
    let mut outcome = Outcome::default();
    if args.changes.is_empty() {
        if args.plan_only {
            print_read_plan(args);
            return Ok(outcome);
        }
        read_all(board, args, &mut outcome)?;
        return Ok(outcome);
    }
    if args.plan_only || !args.yes {
        print_plan(args)?;
        return Ok(outcome);
    }
    for change in &args.changes {
        apply(board, args, change, &mut outcome)?;
    }
    Ok(outcome)
}

fn pause(ms: u64) {
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// Um GET que trata o eco como "não suportado" tipado, sem retry.
fn read_checked(
    board: &mut dyn Board,
    request: &[u8; REPORT_LEN],
    command: &'static str,
) -> Result<[u8; REPORT_LEN], CfgError> {
    let reply = board.read(request, READ_SETTLE_MS)?;
    if reply == *request {
        return Err(CfgError::Unsupported {
            opcode: request[0],
            command,
            message: rust_i18n::t!(
                "cli.mouse.0x_the_board_returned_the_request",
                a0 = format!("{:02x}", request[0]),
                a1 = command
            )
            .to_string(),
        });
    }
    Ok(reply)
}

fn hw_error(error: ch585_codec::Error) -> CfgError {
    CfgError::Hw(rust_i18n::t!("cli.mouse.codec_ch585", a0 = error).to_string())
}

// -- leituras ---------------------------------------------------------------

fn read_profile(board: &mut dyn Board) -> Result<u8, CfgError> {
    let request = *info::profile_query().report();
    let reply = read_checked(board, &request, "GET_PROFILE")?;
    info::parse_profile(&reply).map_err(hw_error)
}

fn read_dpi(board: &mut dyn Board, profile: u8) -> Result<DpiBlock, CfgError> {
    let request = *dpi::query(profile).map_err(hw_error)?.report();
    let reply = read_checked(board, &request, "GET_SENSOR_DPI")?;
    dpi::parse(&reply).map_err(hw_error)
}

fn read_polling(board: &mut dyn Board) -> Result<PollingRate, CfgError> {
    let request = *report_rate::query().report();
    let reply = read_checked(board, &request, "GET_POLLING_RATE")?;
    report_rate::parse(&reply).map_err(hw_error)
}

fn read_byte(board: &mut dyn Board, op: Opcode, command: &'static str) -> Result<u8, CfgError> {
    let request = *performance::query_byte(op).map_err(hw_error)?.report();
    let reply = read_checked(board, &request, command)?;
    performance::parse_byte(op, &reply).map_err(hw_error)
}

fn read_bool(board: &mut dyn Board, op: Opcode, command: &'static str) -> Result<bool, CfgError> {
    let request = *sensor::query(op).map_err(hw_error)?.report();
    let reply = read_checked(board, &request, command)?;
    sensor::parse_bool(op, &reply).map_err(hw_error)
}

/// Byte de um comando de sensor (`0x91` lift-off): o construtor vem de
/// `sensor::query`, não do `query_byte` de desempenho.
fn read_sensor_byte(
    board: &mut dyn Board,
    op: Opcode,
    command: &'static str,
) -> Result<u8, CfgError> {
    let request = *sensor::query(op).map_err(hw_error)?.report();
    let reply = read_checked(board, &request, command)?;
    match op {
        Opcode::GetLiftCutoff => sensor::parse_lift_cutoff(&reply).map_err(hw_error),
        _other => Err(CfgError::Hw(
            rust_i18n::t!("cli.mouse.sensor_read_with_no_byte_decoder").to_string(),
        )),
    }
}

fn read_angle(board: &mut dyn Board) -> Result<i8, CfgError> {
    let request = *sensor::query(Opcode::GetAngleTune)
        .map_err(hw_error)?
        .report();
    let reply = read_checked(board, &request, "GET_ANGLE_TUNE")?;
    sensor::parse_angle(&reply).map_err(hw_error)
}

fn read_receiver_led(board: &mut dyn Board) -> Result<ReceiverLed, CfgError> {
    let request = *ch585_codec::receiver_led::get_request().report();
    let reply = read_checked(board, &request, "GET_RECEIVER_LED")?;
    ReceiverLed::decode(&reply).map_err(hw_error)
}

/// `--get`: um GET por ajuste, com `--gap-ms` entre eles; um eco é anunciado e
/// a leitura seguinte segue.
#[allow(unused_assignments)] // o `first` da última linha do macro não é lido
fn read_all(board: &mut dyn Board, args: &Args, outcome: &mut Outcome) -> Result<(), CfgError> {
    let mut first = true;
    // Uma leitura fora do layout não impede as outras: o relatório sai inteiro
    // e o comando termina com o primeiro erro, para o operador ver tudo.
    let mut first_error: Option<CfgError> = None;
    macro_rules! read_line {
        ($label:literal, $expr:expr) => {{
            if !first {
                pause(args.gap_ms);
            }
            first = false;
            match $expr {
                Ok(value) => println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.common.text",
                        a0 = format!("{:<11}", $label),
                        a1 = value
                    )
                ),
                Err(CfgError::Unsupported {
                    opcode, message, ..
                }) => {
                    println!(
                        "{}",
                        rust_i18n::t!(
                            "cli.common.text",
                            a0 = format!("{:<11}", $label),
                            a1 = message
                        )
                    );
                    outcome.unsupported.push(opcode);
                }
                Err(other) => {
                    println!(
                        "{}",
                        rust_i18n::t!(
                            "cli.mouse.refused",
                            a0 = format!("{:<11}", $label),
                            a1 = other
                        )
                    );
                    if first_error.is_none() {
                        first_error = Some(other);
                    }
                }
            }
        }};
    }

    read_line!("profile", read_profile(board).map(|p| format!("{p}")));
    read_line!(
        "dpi",
        read_dpi(board, args.profile).map(|block| describe_dpi(&block))
    );
    read_line!(
        "polling",
        read_polling(board).map(|rate| rust_i18n::t!("cli.mouse.hz", a0 = rate.hz()).to_string())
    );
    read_line!(
        "keyresp",
        read_byte(board, Opcode::GetKeyResponse, "GET_KEY_RESPONSE").map(|byte| {
            match KeyResponse::from_byte(byte) {
                KeyResponse::Extreme => "extreme".to_string(),
                KeyResponse::Stable => "stable".to_string(),
            }
        })
    );
    read_line!(
        "motion",
        read_bool(board, Opcode::GetMotionSync, "GET_MOTION_SYNC").map(describe_bool)
    );
    read_line!("angle", read_angle(board).map(|angle| format!("{angle}°")));
    read_line!(
        "alwaysfire",
        read_byte(board, Opcode::GetDowncount, "GET_DOWNCOUNT").map(|seconds| rust_i18n::t!(
            "cli.mouse.s",
            a0 = seconds
        )
        .to_string())
    );
    read_line!(
        "lift",
        read_sensor_byte(board, Opcode::GetLiftCutoff, "GET_LIFT_CUTOFF")
            .map(|index| describe_lift(&args.sensor, index))
    );
    read_line!(
        "debounce",
        read_byte(board, Opcode::GetDebounce, "GET_DEBOUNCE").map(|ms| rust_i18n::t!(
            "cli.mouse.ms",
            a0 = ms
        )
        .to_string())
    );
    read_line!(
        "wheel",
        read_byte(board, Opcode::GetWheelReleaseTime, "GET_WHEEL_RELEASE_TIME")
            .map(|ms| rust_i18n::t!("cli.mouse.ms", a0 = ms).to_string())
    );
    read_line!(
        "line",
        read_bool(board, Opcode::GetLineCorrection, "GET_LINE_CORRECTION").map(describe_bool)
    );
    read_line!(
        "ripple",
        read_bool(board, Opcode::GetRippleControl, "GET_RIPPLE_CONTROL").map(describe_bool)
    );
    read_line!(
        "killmode",
        read_bool(board, Opcode::GetFps20000, "GET_FPS_20000").map(describe_bool)
    );
    read_line!(
        "led",
        read_receiver_led(board).map(|led| describe_receiver_led(&led))
    );
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn describe_bool(on: bool) -> String {
    if on {
        rust_i18n::t!("cli.common.on").to_string()
    } else {
        rust_i18n::t!("cli.common.off").to_string()
    }
}

fn describe_dpi(block: &DpiBlock) -> String {
    let mut parts = Vec::new();
    for (index, slot) in block
        .slots
        .iter()
        .take(usize::from(block.count))
        .enumerate()
    {
        let mark = if index as u8 == block.current {
            "*"
        } else {
            ""
        };
        parts.push(format!("{index}:{}x{}{mark}", slot.x, slot.y));
    }
    rust_i18n::t!(
        "cli.mouse.stage_s_current",
        a0 = block.count,
        a1 = block.current,
        a2 = parts.join(" ")
    )
    .to_string()
}

fn describe_lift(sensor: &SensorProfile, index: u8) -> String {
    match sensor.lift_cutoff_mm(index) {
        Some(mm) => rust_i18n::t!("cli.mouse.index_mm", a0 = index, a1 = mm).to_string(),
        None => rust_i18n::t!(
            "cli.mouse.index_outside_the_table",
            a0 = index,
            a1 = sensor.name
        )
        .to_string(),
    }
}

fn describe_receiver_led(led: &ReceiverLed) -> String {
    rust_i18n::t!(
        "cli.mouse.mode_speed_brightness_colour_option",
        a0 = if led.enabled {
            rust_i18n::t!("cli.common.on")
        } else {
            rust_i18n::t!("cli.common.off")
        },
        a1 = led.mode,
        a2 = led.speed,
        a3 = led.brightness,
        a4 = hex(&led.rgb),
        a5 = led.option
    )
    .to_string()
}

// -- plano ------------------------------------------------------------------

fn print_read_plan(args: &Args) {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.plan_read_only_gets_one_frame",
            a0 = 14,
            a1 = args.gap_ms
        )
    );
    for (command, frame) in read_frames(args) {
        println!("  {command:<24} {}", hex(&frame[..8]));
    }
    println!(
        "{}",
        rust_i18n::t!("cli.mouse.dry_run_plan_sends_nothing_without")
    );
}

/// Os 14 frames de leitura, na ordem em que `--get` os envia.
fn read_frames(args: &Args) -> Vec<(&'static str, [u8; REPORT_LEN])> {
    fn push(
        out: &mut Vec<(&'static str, [u8; REPORT_LEN])>,
        command: &'static str,
        frame: Result<ch585_codec::Frame, ch585_codec::Error>,
    ) {
        if let Ok(frame) = frame {
            out.push((command, *frame.report()));
        }
    }
    let mut out: Vec<(&'static str, [u8; REPORT_LEN])> = Vec::new();
    push(&mut out, "GET_PROFILE", Ok(info::profile_query()));
    push(&mut out, "GET_SENSOR_DPI", dpi::query(args.profile));
    push(&mut out, "GET_POLLING_RATE", Ok(report_rate::query()));
    push(
        &mut out,
        "GET_KEY_RESPONSE",
        performance::query_byte(Opcode::GetKeyResponse),
    );
    push(
        &mut out,
        "GET_MOTION_SYNC",
        sensor::query(Opcode::GetMotionSync),
    );
    push(
        &mut out,
        "GET_ANGLE_TUNE",
        sensor::query(Opcode::GetAngleTune),
    );
    push(
        &mut out,
        "GET_DOWNCOUNT",
        performance::query_byte(Opcode::GetDowncount),
    );
    push(
        &mut out,
        "GET_LIFT_CUTOFF",
        sensor::query(Opcode::GetLiftCutoff),
    );
    push(
        &mut out,
        "GET_DEBOUNCE",
        performance::query_byte(Opcode::GetDebounce),
    );
    push(
        &mut out,
        "GET_WHEEL_RELEASE_TIME",
        performance::query_byte(Opcode::GetWheelReleaseTime),
    );
    push(
        &mut out,
        "GET_LINE_CORRECTION",
        sensor::query(Opcode::GetLineCorrection),
    );
    push(
        &mut out,
        "GET_RIPPLE_CONTROL",
        sensor::query(Opcode::GetRippleControl),
    );
    push(
        &mut out,
        "GET_FPS_20000",
        sensor::query(Opcode::GetFps20000),
    );
    push(
        &mut out,
        "GET_RECEIVER_LED",
        Ok(ch585_codec::receiver_led::get_request()),
    );
    out
}

fn print_plan(args: &Args) -> Result<(), CfgError> {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.plan_mouse_configuration_write_s_one",
            a0 = args.changes.len()
        )
    );
    for (index, change) in args.changes.iter().enumerate() {
        let frame = frame_for(args, change)?;
        println!(
            "{}",
            rust_i18n::t!(
                "cli.mouse.0x_1_frame",
                a0 = index + 1,
                a1 = change.label(),
                a2 = change.set_command(),
                a3 = format!("{:02x}", frame[0])
            )
        );
        println!(
            "{}",
            rust_i18n::t!("cli.common.frame_4", a0 = hex(&frame[..used(change)]))
        );
        println!(
            "{}",
            rust_i18n::t!(
                "cli.mouse.before_after_1_frame_each_the",
                a0 = change.get_command()
            )
        );
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.cadence_ms_before_1_frame_ms",
            a0 = WRITE_GAP_BEFORE_MS,
            a1 = WRITE_GAP_AFTER_MS
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.the_frames_come_from_the_codec",
            a0 = unverified()
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
    );
    Ok(())
}

/// Bytes com significado no frame (o resto é padding do report de 64).
fn used(change: &MouseChange) -> usize {
    match change {
        MouseChange::Dpi(_) => 64,
        MouseChange::ReceiverLed { .. } => 16,
        _ => 8,
    }
}

/// O frame de escrita de uma mudança, já selado pelo codec.
///
/// Para o LED do receptor os campos omitidos são preenchidos com o valor
/// lido — e é por isso que o plano, sem placa, usa zero neles e diz isso.
fn frame_for(args: &Args, change: &MouseChange) -> Result<[u8; REPORT_LEN], CfgError> {
    let frame = match change {
        MouseChange::Dpi(values) => dpi::set(
            args.profile,
            &dpi_block(values, &DpiBlock::new()),
            Some(&args.dpi.range()),
        ),
        MouseChange::Polling(rate) => report_rate::set(*rate, RatePolicy::EightK),
        MouseChange::KeyResponse(mode) => performance::set_key_response(*mode),
        MouseChange::MotionSync(on) => sensor::set_motion_sync(Some(&args.sensor), *on),
        MouseChange::AngleTune(angle) => sensor::set_angle_tune(*angle),
        MouseChange::AlwaysFire(seconds) => performance::set_always_fire_seconds(*seconds),
        MouseChange::LiftCutoff(index) => sensor::set_lift_cutoff(&args.sensor, *index),
        MouseChange::Debounce(ms) => performance::set_debounce(*ms),
        MouseChange::WheelRelease(ms) => performance::set_wheel_release(*ms),
        MouseChange::LineCorrection(on) => sensor::set_line_correction(Some(&args.sensor), *on),
        MouseChange::Ripple(on) => sensor::set_ripple_control(Some(&args.sensor), *on),
        MouseChange::KillMode(on) => sensor::set_kill_mode(*on),
        MouseChange::ReceiverLed {
            enabled,
            mode,
            speed,
            brightness,
            rgb,
        } => ReceiverLed {
            enabled: *enabled,
            mode: mode.unwrap_or(0),
            speed: speed.unwrap_or(0),
            brightness: brightness.unwrap_or(0),
            option: 0,
            rgb: rgb.unwrap_or([0, 0, 0]),
        }
        .encode(),
        MouseChange::Profile(profile) => info::set_profile(*profile),
    };
    frame.map(|frame| *frame.report()).map_err(hw_error)
}

/// Os estágios pedidos viram um bloco, preservando a cor que o slot já tinha.
fn dpi_block(values: &[u16], before: &DpiBlock) -> DpiBlock {
    let mut block = *before;
    let count = values.len() as u8;
    let mut slots = [DpiSlot::default(); DPI_SLOTS];
    for (index, value) in values.iter().enumerate() {
        slots[index] = DpiSlot::symmetric(*value, before.slots[index].rgb);
    }
    block.slots = slots;
    block.count = count;
    if block.current >= count {
        block.current = 0;
    }
    block
}

// -- escrita ----------------------------------------------------------------

fn apply(
    board: &mut dyn Board,
    args: &Args,
    change: &MouseChange,
    outcome: &mut Outcome,
) -> Result<(), CfgError> {
    let (expected, found, after) = match change {
        MouseChange::Dpi(values) => {
            let before = read_dpi(board, args.profile)?;
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.dpi_before", a0 = describe_dpi(&before))
            );
            let block = dpi_block(values, &before);
            let frame =
                dpi::set(args.profile, &block, Some(&args.dpi.range())).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = read_dpi(board, args.profile)?;
            println!(
                "{}",
                rust_i18n::t!("cli.common.read_back", a0 = describe_dpi(&after))
            );
            let equal = after.count == block.count
                && after.current == block.current
                && (0..usize::from(block.count)).all(|i| after.slots[i] == block.slots[i]);
            (describe_dpi(&block), describe_dpi(&after), equal)
        }
        MouseChange::Polling(rate) => {
            note_before(
                "polling",
                read_polling(board).map(|r| rust_i18n::t!("cli.mouse.hz", a0 = r.hz()).to_string()),
            );
            let frame = report_rate::set(*rate, RatePolicy::EightK).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = read_polling(board)?;
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.read_back_polling_hz", a0 = after.hz())
            );
            (
                rust_i18n::t!("cli.mouse.hz", a0 = rate.hz()).to_string(),
                rust_i18n::t!("cli.mouse.hz", a0 = after.hz()).to_string(),
                after == *rate,
            )
        }
        MouseChange::KeyResponse(mode) => {
            let (_before, after) = byte_change(
                board,
                Opcode::GetKeyResponse,
                "GET_KEY_RESPONSE",
                "keyresp",
                performance::set_key_response(*mode),
                change,
                mode.byte(),
            )?;
            let label = |byte: u8| match KeyResponse::from_byte(byte) {
                KeyResponse::Extreme => "extreme",
                KeyResponse::Stable => "stable",
            };
            (
                label(mode.byte()).to_string(),
                label(after).to_string(),
                after == mode.byte(),
            )
        }
        MouseChange::MotionSync(on) => {
            let _before = note_bool(board, Opcode::GetMotionSync, "GET_MOTION_SYNC", "motion");
            let frame = sensor::set_motion_sync(Some(&args.sensor), *on).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = zero_echo_bool(
                *on,
                read_bool(board, Opcode::GetMotionSync, "GET_MOTION_SYNC"),
                "motion-sync",
            )?;
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.read_back_motion_sync", a0 = describe_bool(after))
            );
            (describe_bool(*on), describe_bool(after), after == *on)
        }
        MouseChange::AngleTune(angle) => {
            let _before = note_before_angle(board);
            let frame = sensor::set_angle_tune(*angle).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = zero_echo_angle(*angle, read_angle(board))?;
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.read_back_angle_tune", a0 = after)
            );
            (format!("{angle}°"), format!("{after}°"), after == *angle)
        }
        MouseChange::AlwaysFire(seconds) => {
            let (_before, after) = byte_change(
                board,
                Opcode::GetDowncount,
                "GET_DOWNCOUNT",
                "always-fire",
                performance::set_always_fire_seconds(*seconds),
                change,
                *seconds,
            )?;
            (
                rust_i18n::t!("cli.mouse.s", a0 = seconds).to_string(),
                rust_i18n::t!("cli.mouse.s", a0 = after).to_string(),
                after == *seconds,
            )
        }
        MouseChange::LiftCutoff(index) => {
            let _before = note_before_lift(board, &args.sensor);
            let frame = sensor::set_lift_cutoff(&args.sensor, *index).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = zero_echo_byte(
                *index,
                read_sensor_byte(board, Opcode::GetLiftCutoff, "GET_LIFT_CUTOFF"),
                "lift-off",
            )?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.mouse.read_back_lift_off",
                    a0 = describe_lift(&args.sensor, after)
                )
            );
            (
                describe_lift(&args.sensor, *index),
                describe_lift(&args.sensor, after),
                after == *index,
            )
        }
        MouseChange::Debounce(ms) => {
            let (_before, after) = byte_change(
                board,
                Opcode::GetDebounce,
                "GET_DEBOUNCE",
                "debounce",
                performance::set_debounce(*ms),
                change,
                *ms,
            )?;
            (
                rust_i18n::t!("cli.mouse.ms", a0 = ms).to_string(),
                rust_i18n::t!("cli.mouse.ms", a0 = after).to_string(),
                after == *ms,
            )
        }
        MouseChange::WheelRelease(ms) => {
            let (_before, after) = byte_change(
                board,
                Opcode::GetWheelReleaseTime,
                "GET_WHEEL_RELEASE_TIME",
                "wheel-release",
                performance::set_wheel_release(*ms),
                change,
                *ms,
            )?;
            (
                rust_i18n::t!("cli.mouse.ms", a0 = ms).to_string(),
                rust_i18n::t!("cli.mouse.ms", a0 = after).to_string(),
                after == *ms,
            )
        }
        MouseChange::LineCorrection(on) => {
            let (_before, after) = bool_change(
                board,
                Opcode::GetLineCorrection,
                "GET_LINE_CORRECTION",
                "line",
                sensor::set_line_correction(Some(&args.sensor), *on),
                change,
                *on,
            )?;
            (describe_bool(*on), describe_bool(after), after == *on)
        }
        MouseChange::Ripple(on) => {
            let (_before, after) = bool_change(
                board,
                Opcode::GetRippleControl,
                "GET_RIPPLE_CONTROL",
                "ripple",
                sensor::set_ripple_control(Some(&args.sensor), *on),
                change,
                *on,
            )?;
            (describe_bool(*on), describe_bool(after), after == *on)
        }
        MouseChange::KillMode(on) => {
            let (_before, after) = bool_change(
                board,
                Opcode::GetFps20000,
                "GET_FPS_20000",
                "killmode",
                sensor::set_kill_mode(*on),
                change,
                *on,
            )?;
            (describe_bool(*on), describe_bool(after), after == *on)
        }
        MouseChange::ReceiverLed {
            enabled,
            mode,
            speed,
            brightness,
            rgb,
        } => {
            let before = match read_receiver_led(board) {
                Ok(led) => {
                    println!(
                        "{}",
                        rust_i18n::t!("cli.mouse.led_before", a0 = describe_receiver_led(&led))
                    );
                    led
                }
                Err(CfgError::Unsupported { message, .. }) => {
                    if mode.is_none() || speed.is_none() || brightness.is_none() || rgb.is_none() {
                        return Err(CfgError::Usage(
                            rust_i18n::t!(
                                "cli.mouse.led_before_undetermined_without_the_current",
                                a0 = message
                            )
                            .to_string(),
                        ));
                    }
                    println!(
                        "{}",
                        rust_i18n::t!("cli.mouse.led_before_undetermined", a0 = message)
                    );
                    ReceiverLed::default()
                }
                Err(other) => return Err(other),
            };
            let target = ReceiverLed {
                enabled: *enabled,
                mode: mode.unwrap_or(before.mode),
                speed: speed.unwrap_or(before.speed),
                brightness: brightness.unwrap_or(before.brightness),
                option: before.option,
                rgb: rgb.unwrap_or(before.rgb),
            };
            let frame = target.encode().map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = read_receiver_led(board)?;
            println!(
                "{}",
                rust_i18n::t!("cli.common.read_back", a0 = describe_receiver_led(&after))
            );
            (
                describe_receiver_led(&target),
                describe_receiver_led(&after),
                after == target,
            )
        }
        MouseChange::Profile(profile) => {
            let _before = note_before("profile", read_profile(board).map(|p| p.to_string()));
            let frame = info::set_profile(*profile).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = match read_profile(board) {
                Ok(value) => value,
                Err(CfgError::Unsupported { message, .. }) if *profile == 0 => {
                    println!(
                        "{}",
                        rust_i18n::t!(
                            "cli.mouse.read_back_undetermined_the_target_is",
                            a0 = message
                        )
                    );
                    0
                }
                Err(other) => return Err(other),
            };
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.read_back_profile", a0 = after)
            );
            (
                rust_i18n::t!("cli.mouse.profile_2", a0 = profile).to_string(),
                rust_i18n::t!("cli.mouse.profile_2", a0 = after).to_string(),
                after == *profile,
            )
        }
    };
    if !after {
        return Err(CfgError::Mismatch {
            command: change.set_command(),
            expected,
            found,
        });
    }
    outcome.writes += 1;
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.verdict_confirmed_by_read_back",
            a0 = change.label()
        )
    );
    Ok(())
}

fn note_before(label: &str, value: Result<String, CfgError>) -> Option<String> {
    match value {
        Ok(text) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.before", a0 = label, a1 = text)
            );
            Some(text)
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.before_undetermined", a0 = label, a1 = message)
            );
            None
        }
        Err(_) => None,
    }
}

fn note_bool(
    board: &mut dyn Board,
    op: Opcode,
    command: &'static str,
    label: &str,
) -> Option<String> {
    match read_bool(board, op, command) {
        Ok(on) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.before", a0 = label, a1 = describe_bool(on))
            );
            Some(describe_bool(on))
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.before_undetermined", a0 = label, a1 = message)
            );
            None
        }
        Err(_) => None,
    }
}

fn note_before_angle(board: &mut dyn Board) -> Option<String> {
    match read_angle(board) {
        Ok(angle) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.angle_tune_before", a0 = angle)
            );
            Some(format!("{angle}°"))
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.angle_tune_before_undetermined", a0 = message)
            );
            None
        }
        Err(_) => None,
    }
}

fn note_before_lift(board: &mut dyn Board, sensor: &SensorProfile) -> Option<String> {
    match read_sensor_byte(board, Opcode::GetLiftCutoff, "GET_LIFT_CUTOFF") {
        Ok(index) => {
            let text = describe_lift(sensor, index);
            println!("{}", rust_i18n::t!("cli.mouse.lift_off_before", a0 = text));
            Some(text)
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.lift_off_before_undetermined", a0 = message)
            );
            None
        }
        Err(_) => None,
    }
}

/// Um valor 0 tem exatamente os bytes do pedido, então o eco é
/// indistinguível dele. Quando o alvo **é** zero, o eco confirma o zero, mas o
/// relatório diz que a conferência é fraca; para qualquer outro alvo, o eco
/// aborta.
fn zero_echo_byte(target: u8, result: Result<u8, CfgError>, label: &str) -> Result<u8, CfgError> {
    match result {
        Ok(value) => Ok(value),
        Err(CfgError::Unsupported { message, .. }) if target == 0 => {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.mouse.read_back_undetermined_the_target_is_2",
                    a0 = label,
                    a1 = message
                )
            );
            Ok(0)
        }
        Err(other) => Err(other),
    }
}

fn zero_echo_bool(
    target: bool,
    result: Result<bool, CfgError>,
    label: &str,
) -> Result<bool, CfgError> {
    match result {
        Ok(value) => Ok(value),
        Err(CfgError::Unsupported { message, .. }) if !target => {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.mouse.read_back_undetermined_the_target_is_2",
                    a0 = label,
                    a1 = message
                )
            );
            Ok(false)
        }
        Err(other) => Err(other),
    }
}

fn zero_echo_angle(target: i8, result: Result<i8, CfgError>) -> Result<i8, CfgError> {
    match result {
        Ok(value) => Ok(value),
        Err(CfgError::Unsupported { message, .. }) if target == 0 => {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.mouse.read_back_angle_tune_undetermined_the",
                    a0 = message
                )
            );
            Ok(0)
        }
        Err(other) => Err(other),
    }
}

fn byte_change(
    board: &mut dyn Board,
    op: Opcode,
    command: &'static str,
    label: &str,
    frame: Result<ch585_codec::Frame, ch585_codec::Error>,
    change: &MouseChange,
    target: u8,
) -> Result<(Option<String>, u8), CfgError> {
    let before = match read_byte(board, op, command) {
        Ok(value) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.before", a0 = label, a1 = value)
            );
            Some(value.to_string())
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.before_undetermined", a0 = label, a1 = message)
            );
            None
        }
        Err(other) => return Err(other),
    };
    let frame = frame.map_err(hw_error)?;
    send(board, &*frame.report(), change)?;
    let after = zero_echo_byte(target, read_byte(board, op, command), label)?;
    println!(
        "{}",
        rust_i18n::t!("cli.mouse.read_back", a0 = label, a1 = after)
    );
    Ok((before, after))
}

fn bool_change(
    board: &mut dyn Board,
    op: Opcode,
    command: &'static str,
    label: &str,
    frame: Result<ch585_codec::Frame, ch585_codec::Error>,
    change: &MouseChange,
    target: bool,
) -> Result<(Option<String>, bool), CfgError> {
    let before = match read_bool(board, op, command) {
        Ok(on) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.before", a0 = label, a1 = describe_bool(on))
            );
            Some(describe_bool(on))
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!(
                "{}",
                rust_i18n::t!("cli.mouse.before_undetermined", a0 = label, a1 = message)
            );
            None
        }
        Err(other) => return Err(other),
    };
    let frame = frame.map_err(hw_error)?;
    send(board, &*frame.report(), change)?;
    let after = zero_echo_bool(target, read_bool(board, op, command), label)?;
    println!(
        "{}",
        rust_i18n::t!("cli.mouse.read_back", a0 = label, a1 = describe_bool(after))
    );
    Ok((before, after))
}

fn send(
    board: &mut dyn Board,
    frame: &[u8; REPORT_LEN],
    change: &MouseChange,
) -> Result<(), CfgError> {
    println!(
        "{}",
        rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame[..used(change)]))
    );
    board.write(frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)
}

/// `epomaker mouse ...` — parse + run, para o `main` e para os testes.
pub fn cli(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    if args.first().map(String::as_str) == Some("remap") {
        return remap_cli(&args[1..]);
    }
    if crate::profile_cmd::has(args, "--help") || args.iter().any(|arg| arg == "-h") {
        print!("{}", help());
        return ExitCode::SUCCESS;
    }
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            return ExitCode::FAILURE;
        }
    };
    // `--family` só é validado aqui: o comando não muda de frame por família.
    if let Some(text) = crate::profile_cmd::option_value(args, "--family") {
        if !matches!(text, "ch585" | "gen2" | "yc500") {
            eprintln!(
                "{}",
                rust_i18n::t!("cli.mouse.error_family_unknown_use_ch585_gen2", a0 = text)
            );
            return ExitCode::FAILURE;
        }
    }
    match run(&parsed) {
        Ok(outcome) if outcome.unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            ExitCode::FAILURE
        }
    }
}

// ---------------------------------------------------------------------------
// `epomaker mouse remap` — a tela 改键设置
// ---------------------------------------------------------------------------

pub fn remap_help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.mouse_remap")
}

/// `epomaker mouse remap VID PID ...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemapArgs {
    pub vid: u16,
    pub pid: u16,
    pub profile: u8,
    pub plan_only: bool,
    pub yes: bool,
    /// Pares `(índice do botão, função)`, na ordem da linha de comando.
    pub assignments: Vec<(u8, ButtonFunction)>,
}

impl Default for RemapArgs {
    fn default() -> Self {
        Self {
            vid: 0,
            pid: 0,
            profile: 0,
            plan_only: false,
            yes: false,
            assignments: Vec::new(),
        }
    }
}

pub fn parse_remap(args: &[String]) -> Result<RemapArgs, CfgError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.mouse_remap");
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(CfgError::Usage(USAGE.to_string()));
    };
    let mut parsed = RemapArgs {
        vid,
        pid,
        ..RemapArgs::default()
    };
    let mut want_get = false;
    let mut index = 2;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "--get" => want_get = true,
            "--plan" => parsed.plan_only = true,
            "--yes" => parsed.yes = true,
            "--profile" => {
                let text = args.get(index + 1).ok_or_else(|| {
                    CfgError::Usage(
                        rust_i18n::t!("cli.mouse.profile_requires_a_number_0_7").to_string(),
                    )
                })?;
                parsed.profile = profile_number(text)?;
                index += 1;
            }
            "--set" => {
                let pair = args.get(index + 1).ok_or_else(|| {
                    CfgError::Usage(
                        rust_i18n::t!("cli.mouse.set_requires_n_function_e_g").to_string(),
                    )
                })?;
                parsed.assignments.push(parse_assignment(pair)?);
                index += 1;
            }
            other if other.starts_with("--") && other.contains('=') => {
                parsed.assignments.push(parse_assignment(&other[2..])?);
            }
            other => {
                return Err(CfgError::Usage(
                    rust_i18n::t!(
                        "cli.cli.unknown_argument",
                        a0 = format!("{:?}", other),
                        a1 = USAGE
                    )
                    .to_string(),
                ))
            }
        }
        index += 1;
    }
    if want_get && !parsed.assignments.is_empty() {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.lighting.get_reads_and_set_writes_pick").to_string(),
        ));
    }
    for (position, (key, _)) in parsed.assignments.iter().enumerate() {
        if parsed.assignments[..position]
            .iter()
            .any(|(other, _)| other == key)
        {
            return Err(CfgError::Usage(
                rust_i18n::t!("cli.mouse.button_appears_more_than_once_use", a0 = key).to_string(),
            ));
        }
    }
    Ok(parsed)
}

fn parse_assignment(pair: &str) -> Result<(u8, ButtonFunction), CfgError> {
    let (key, function) = pair.split_once('=').ok_or_else(|| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.expected_n_function_got_e_g",
                a0 = format!("{:?}", pair)
            )
            .to_string(),
        )
    })?;
    let key: u8 = key.trim().parse().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.mouse.button_is_not_a_number",
                a0 = format!("{:?}", key)
            )
            .to_string(),
        )
    })?;
    if key as usize >= buttons::KEY_COUNT {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.mouse.button_outside_0_15_the_mouse", a0 = key).to_string(),
        ));
    }
    // The vendor's function-table names (`枪械切换加`) are not keycodes but they
    // are exactly what the remap page shows; map them to the token the button
    // codec knows instead of refusing a label the user can read on the screen.
    let function = match royuan_codec::keycodes::function_only(function) {
        Some(only) => buttons::parse_function(only.remap),
        None => buttons::parse_function(function),
    }
    .map_err(|error| CfgError::Usage(format!("{error}\n{}", remap_help())))?;
    Ok((key, function))
}

/// `epomaker mouse remap ...`: plano por padrão, HID só com `--yes`.
pub fn run_remap(args: &RemapArgs) -> Result<Outcome, CfgError> {
    // O plano nunca abre o HID: uma placa fechada que recusaria qualquer frame.
    if args.plan_only || (!args.assignments.is_empty() && !args.yes) {
        let mut closed = ClosedBoard;
        return run_remap_with_board(&mut closed, args);
    }
    let mut board = HidBoard::open(args.vid, args.pid)?;
    run_remap_with_board(&mut board, args)
}

fn run_remap_with_board(board: &mut dyn Board, args: &RemapArgs) -> Result<Outcome, CfgError> {
    let mut outcome = Outcome::default();
    if args.assignments.is_empty() {
        if args.plan_only {
            print_remap_read_plan(args)?;
            return Ok(outcome);
        }
        let map = read_button_map(board, args.profile)?;
        println!(
            "{}",
            rust_i18n::t!(
                "cli.mouse.button_map_of_profile_16_buttons",
                a0 = args.profile
            )
        );
        print_map(&map);
        return Ok(outcome);
    }
    if args.plan_only || !args.yes {
        print_remap_plan(args)?;
        return Ok(outcome);
    }
    apply_remap(board, args, &mut outcome)?;
    Ok(outcome)
}

fn remap_error(error: buttons::RemapError) -> CfgError {
    CfgError::Hw(rust_i18n::t!("cli.mouse.button_remapping", a0 = error).to_string())
}

fn read_button_map(
    board: &mut dyn Board,
    profile: u8,
) -> Result<[ButtonFunction; buttons::KEY_COUNT], CfgError> {
    let request = *buttons::query_all(profile).map_err(hw_error)?.report();
    let reply = read_checked(board, &request, "GET_ALL_BUTTONS")?;
    buttons::parse_map(&reply).map_err(remap_error)
}

fn print_map(map: &[ButtonFunction; buttons::KEY_COUNT]) {
    for (index, function) in map.iter().enumerate() {
        println!(
            "  {index:>2}  {:<28} {}",
            function.label(),
            hex(&function.encode())
        );
    }
}

fn print_remap_read_plan(args: &RemapArgs) -> Result<(), CfgError> {
    let frame = buttons::query_all(args.profile).map_err(hw_error)?;
    println!(
        "{}",
        rust_i18n::t!("cli.mouse.plan_1_get_all_buttons_0x81", a0 = READ_SETTLE_MS)
    );
    println!(
        "{}",
        rust_i18n::t!("cli.mouse.get_all_buttons", a0 = hex(&frame.report()[..8]))
    );
    println!(
        "{}",
        rust_i18n::t!("cli.mouse.dry_run_plan_sends_nothing_without_2")
    );
    Ok(())
}

fn print_remap_plan(args: &RemapArgs) -> Result<(), CfgError> {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.plan_mouse_button_s_1_frame",
            a0 = args.assignments.len()
        )
    );
    for (key, function) in &args.assignments {
        let frame = buttons::set_button(args.profile, *key, function).map_err(remap_error)?;
        println!(
            "{}",
            rust_i18n::t!(
                "cli.mouse.button_set_button_0x00_frame",
                a0 = format!("{:>2}", key),
                a1 = function.label(),
                a2 = hex(&frame.report()[..12])
            )
        );
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.cadence_ms_before_1_frame_ms_2",
            a0 = WRITE_GAP_BEFORE_MS,
            a1 = WRITE_GAP_AFTER_MS
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.the_bytes_come_from_the_vendor",
            a0 = unverified()
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
    );
    Ok(())
}

fn apply_remap(
    board: &mut dyn Board,
    args: &RemapArgs,
    outcome: &mut Outcome,
) -> Result<(), CfgError> {
    let before = read_button_map(board, args.profile)?;
    println!("{}", rust_i18n::t!("cli.mouse.map_before"));
    print_map(&before);
    for (key, function) in &args.assignments {
        let frame = buttons::set_button(args.profile, *key, function).map_err(remap_error)?;
        println!(
            "{}",
            rust_i18n::t!(
                "cli.mouse.button",
                a0 = key,
                a1 = before[*key as usize].label(),
                a2 = function.label()
            )
        );
        println!(
            "{}",
            rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame.report()[..12]))
        );
        board.write(frame.report(), WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
        outcome.writes += 1;
    }
    let after = read_button_map(board, args.profile)?;
    println!("{}", rust_i18n::t!("cli.mouse.map_after"));
    print_map(&after);
    for (key, function) in &args.assignments {
        let found = &after[*key as usize];
        if found != function {
            return Err(CfgError::Mismatch {
                command: "SET_BUTTON",
                expected: function.label(),
                found: found.label(),
            });
        }
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.mouse.verdict_button_s_confirmed_by_read",
            a0 = args.assignments.len()
        )
    );
    Ok(())
}

/// `epomaker mouse remap ...` — parse + run, para o `main` e para os testes.
pub fn remap_cli(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    if crate::profile_cmd::has(args, "--help") || args.iter().any(|arg| arg == "-h") {
        print!("{}", remap_help());
        return ExitCode::SUCCESS;
    }
    let parsed = match parse_remap(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            return ExitCode::FAILURE;
        }
    };
    match run_remap(&parsed) {
        Ok(outcome) if outcome.unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ch585_codec::checksum;
    use ch585_codec::frame::seal as ch585_seal;

    /// Um mouse CH585 em memória, com o estado de fábrica de um PAW3395.
    pub struct FakeMouse {
        pub profile: u8,
        pub dpi: DpiBlock,
        pub polling: PollingRate,
        pub key_response: KeyResponse,
        pub motion: bool,
        pub angle: i8,
        pub always_fire: u8,
        pub lift: u8,
        pub debounce: u8,
        pub wheel: u8,
        pub line: bool,
        pub ripple: bool,
        pub kill: bool,
        pub led: ReceiverLed,
        pub buttons: [ButtonFunction; buttons::KEY_COUNT],
        pub echoes: Vec<u8>,
        pub ignore_writes: bool,
        pub reads: Vec<[u8; REPORT_LEN]>,
        pub writes: Vec<([u8; REPORT_LEN], u64, u64)>,
    }

    impl FakeMouse {
        pub fn new() -> Self {
            let mut dpi = DpiBlock::new();
            dpi.slots[0] = DpiSlot::symmetric(800, [0xFF, 0x00, 0x00]);
            dpi.slots[1] = DpiSlot::symmetric(1600, [0x00, 0xFF, 0x00]);
            dpi.count = 2;
            Self {
                profile: 1,
                dpi,
                polling: PollingRate::Hz1000,
                key_response: KeyResponse::Stable,
                motion: true,
                angle: 0,
                always_fire: 10,
                lift: 1,
                debounce: 4,
                wheel: 120,
                line: true,
                ripple: false,
                kill: false,
                led: ReceiverLed {
                    enabled: true,
                    mode: 3,
                    speed: 2,
                    brightness: 4,
                    option: 0,
                    rgb: [0xFF, 0x80, 0x00],
                },
                buttons: {
                    let mut buttons = [ButtonFunction::Disabled; buttons::KEY_COUNT];
                    buttons[0] = ButtonFunction::Left;
                    buttons[1] = ButtonFunction::Right;
                    buttons[2] = ButtonFunction::Middle;
                    buttons[3] = ButtonFunction::Forward;
                    buttons[4] = ButtonFunction::Back;
                    buttons[5] = ButtonFunction::DpiCycle;
                    // Tipo 10 (SPECIAL), como na matriz de fábrica do vendor.
                    buttons[6] = ButtonFunction::Raw([0x0A, 0x05, 0x00, 0x00]);
                    buttons
                },
                echoes: Vec::new(),
                ignore_writes: false,
                reads: Vec::new(),
                writes: Vec::new(),
            }
        }

        pub fn echoing(mut self, opcode: u8) -> Self {
            self.echoes.push(opcode);
            self
        }

        pub fn write_count(&self) -> usize {
            self.writes.len()
        }

        pub fn written(&self) -> Vec<[u8; REPORT_LEN]> {
            self.writes.iter().map(|(frame, _, _)| *frame).collect()
        }

        fn reply_byte(&self, op: u8, value: u8) -> [u8; REPORT_LEN] {
            let mut frame = [0u8; REPORT_LEN];
            frame[0] = op;
            frame[1] = value;
            ch585_seal(frame)
        }

        fn reply_bool(&self, op: u8, on: bool) -> [u8; REPORT_LEN] {
            self.reply_byte(op, u8::from(on))
        }
    }

    impl Default for FakeMouse {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Board for FakeMouse {
        fn read(
            &mut self,
            request: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], CfgError> {
            self.reads.push(*request);
            let op = request[0];
            if self.echoes.contains(&op) {
                return Ok(*request);
            }
            let reply = match op {
                0x82 => self.reply_byte(0x82, self.profile),
                0x88 => self.reply_byte(0x88, self.polling.code()),
                0x8B => self.reply_byte(0x8B, self.always_fire),
                0x8C => self.reply_byte(0x8C, self.key_response.byte()),
                0x90 => {
                    let mut frame = [0u8; REPORT_LEN];
                    frame[0] = 0x90;
                    frame[2] = self.dpi.current;
                    frame[3] = self.dpi.count;
                    frame[8..64].copy_from_slice(&self.dpi.body());
                    ch585_seal(frame)
                }
                0x91 => self.reply_byte(0x91, self.lift),
                0x92 => self.reply_bool(0x92, self.line),
                0x93 => self.reply_bool(0x93, self.ripple),
                0x94 => self.reply_bool(0x94, self.motion),
                0x95 => self.reply_bool(0x95, self.kill),
                0x98 => self.reply_byte(0x98, self.angle as u8),
                0x99 => {
                    let led = self.led;
                    let mut frame = [0u8; REPORT_LEN];
                    frame[0] = 0x99;
                    frame[1] = u8::from(!led.enabled);
                    frame[2] = led.mode;
                    frame[3] = led.speed;
                    frame[4] = led.brightness;
                    frame[5] = led.option;
                    frame[6..9].copy_from_slice(&led.rgb);
                    // Sem selar: o RGB ocupa os bytes 6..=8 e o byte 7 é o do
                    // checksum — a resposta do vendor também não o carrega.
                    frame
                }
                0x84 => self.reply_byte(0x84, self.debounce),
                0x85 => self.reply_byte(0x85, self.wheel),
                0x81 => {
                    // O bloco de 16 botões ocupa o relatório inteiro; o byte 7
                    // é dado de tecla, então a resposta não leva checksum.
                    let mut frame = [0u8; REPORT_LEN];
                    for (index, function) in self.buttons.iter().enumerate() {
                        let at = index * ch585_codec::buttons::KEYCODE_LEN;
                        frame[at..at + ch585_codec::buttons::KEYCODE_LEN]
                            .copy_from_slice(&function.encode());
                    }
                    frame
                }
                other => {
                    return Err(CfgError::Hw(format!(
                        "o mouse falso não conhece a leitura 0x{other:02x}"
                    )))
                }
            };
            Ok(reply)
        }

        fn write(
            &mut self,
            frame: &[u8; REPORT_LEN],
            gap_before_ms: u64,
            gap_after_ms: u64,
        ) -> Result<(), CfgError> {
            self.writes.push((*frame, gap_before_ms, gap_after_ms));
            if self.ignore_writes {
                return Ok(());
            }
            match frame[0] {
                0x02 => self.profile = frame[1],
                0x04 => self.debounce = frame[1],
                0x05 => self.wheel = frame[1],
                0x08 => {
                    self.polling = PollingRate::from_code(frame[1]).ok_or_else(|| {
                        CfgError::Hw(format!("código de polling 0x{:02x} desconhecido", frame[1]))
                    })?
                }
                0x0B => self.always_fire = frame[1],
                0x0C => self.key_response = KeyResponse::from_byte(frame[1]),
                0x10 => {
                    let mut block = DpiBlock::from_body(&frame[8..64])
                        .map_err(|error| CfgError::Hw(error.to_string()))?;
                    block.current = frame[2];
                    block.count = frame[3];
                    self.dpi = block;
                }
                0x11 => self.lift = frame[1],
                0x12 => self.line = frame[1] != 0,
                0x13 => self.ripple = frame[1] != 0,
                0x14 => self.motion = frame[1] != 0,
                0x15 => self.kill = frame[1] != 0,
                0x18 => self.angle = frame[1] as i8,
                0x19 => {
                    self.led = ReceiverLed {
                        enabled: frame[8] == 0,
                        mode: frame[9],
                        speed: frame[10],
                        brightness: frame[11],
                        option: frame[12],
                        rgb: [frame[13], frame[14], frame[15]],
                    }
                }
                0x00 => {
                    let key = frame[1] as usize;
                    if key >= ch585_codec::buttons::KEY_COUNT {
                        return Err(CfgError::Hw(format!(
                            "SET_BUTTON com índice {key} fora de 0..=15"
                        )));
                    }
                    let mut code = [0u8; ch585_codec::buttons::KEYCODE_LEN];
                    code.copy_from_slice(&frame[8..12]);
                    self.buttons[key] = ButtonFunction::decode(&code);
                }
                other => {
                    return Err(CfgError::Hw(format!(
                        "o mouse falso não conhece a escrita 0x{other:02x}"
                    )))
                }
            }
            Ok(())
        }
    }

    fn args_with(changes: Vec<MouseChange>) -> Args {
        Args {
            vid: 0x3151,
            pid: 0x5030,
            changes,
            yes: true,
            ..Args::default()
        }
    }

    #[test]
    fn o_plano_do_mouse_nao_le_nem_escreve() {
        let mut board = FakeMouse::new();
        let mut args = args_with(vec![
            MouseChange::Debounce(9),
            MouseChange::MotionSync(false),
            MouseChange::Dpi(vec![800, 1600, 3200]),
        ]);
        args.yes = false;
        let outcome = run_with_board(&mut board, &args).expect("plano");
        assert_eq!(board.reads.len(), 0, "o plano não lê");
        assert_eq!(board.write_count(), 0, "o plano não escreve");
        assert_eq!(outcome.writes, 0);
    }

    #[test]
    fn o_plano_completa_com_uma_placa_fechada() {
        let mut closed = ClosedBoard;
        let mut args = args_with(vec![MouseChange::AlwaysFire(30)]);
        args.yes = false;
        assert!(run_with_board(&mut closed, &args).is_ok());
        args.plan_only = true;
        args.yes = true;
        assert!(run_with_board(&mut closed, &args).is_ok());
    }

    #[test]
    fn cada_mudanca_escreve_um_frame_com_o_checksum_certo() {
        let cases: Vec<(MouseChange, u8)> = vec![
            (MouseChange::Debounce(9), 0x04),
            (MouseChange::WheelRelease(200), 0x05),
            (MouseChange::AlwaysFire(30), 0x0B),
            (MouseChange::KeyResponse(KeyResponse::Extreme), 0x0C),
            (MouseChange::MotionSync(false), 0x14),
            (MouseChange::AngleTune(-12), 0x18),
            (MouseChange::LiftCutoff(0), 0x11),
            (MouseChange::LineCorrection(false), 0x12),
            (MouseChange::Ripple(true), 0x13),
            (MouseChange::KillMode(true), 0x15),
            (MouseChange::Polling(PollingRate::Hz8000), 0x08),
            (MouseChange::Profile(3), 0x02),
            (MouseChange::Dpi(vec![800, 1600]), 0x10),
        ];
        for (change, opcode) in cases {
            let mut board = FakeMouse::new();
            let args = args_with(vec![change.clone()]);
            run_with_board(&mut board, &args)
                .unwrap_or_else(|error| panic!("{} falhou: {error}", change.label()));
            assert_eq!(
                board.write_count(),
                1,
                "{}: um frame por mudança",
                change.label()
            );
            let frame = board.written()[0];
            assert_eq!(frame[0], opcode, "{}: opcode", change.label());
            assert_eq!(
                frame[7],
                checksum(&frame),
                "{}: checksum do byte 7",
                change.label()
            );
            let (_, before, after) = board.writes[0];
            assert_eq!(
                (before, after),
                (WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS),
                "{}: cadência",
                change.label()
            );
            assert_eq!(
                board.reads.len(),
                2,
                "{}: um antes e um depois, nada de rajada",
                change.label()
            );
        }
    }

    #[test]
    fn o_dpi_escreve_um_frame_com_o_bloco_inteiro() {
        let mut board = FakeMouse::new();
        let args = args_with(vec![MouseChange::Dpi(vec![400, 800, 3200])]);
        run_with_board(&mut board, &args).expect("dpi");
        assert_eq!(board.write_count(), 1);
        let frame = board.written()[0];
        assert_eq!(
            &frame[..4],
            &[0x10, 0x00, 0x00, 3],
            "opcode, perfil, atual, contagem"
        );
        assert_eq!(&frame[8..10], &400u16.to_le_bytes(), "slot 0 X");
        assert_eq!(&frame[10..12], &800u16.to_le_bytes(), "slot 1 X");
        assert_eq!(&frame[12..14], &3200u16.to_le_bytes(), "slot 2 X");
        assert_eq!(&frame[24..26], &400u16.to_le_bytes(), "slot 0 Y");
        assert_eq!(frame[7], checksum(&frame));
        assert_eq!(board.dpi.count, 3);
    }

    #[test]
    fn o_dpi_fora_da_faixa_do_comando_e_recusado_antes_do_fio() {
        let mut board = FakeMouse::new();
        let mut args = args_with(vec![MouseChange::Dpi(vec![12_050])]);
        args.yes = true;
        // 12 050 não é múltiplo de 50 e passa do máximo: o codec recusa.
        let error = run_with_board(&mut board, &args).expect_err("fora da faixa");
        assert!(error.to_string().contains("DPI"), "{error}");
        assert_eq!(board.write_count(), 0);
    }

    #[test]
    fn leitura_de_volta_divergente_aborta() {
        let mut board = FakeMouse::new();
        board.ignore_writes = true;
        let args = args_with(vec![MouseChange::Debounce(9)]);
        let error = run_with_board(&mut board, &args).expect_err("divergência aborta");
        match &error {
            CfgError::Mismatch {
                command,
                expected,
                found,
            } => {
                assert_eq!(*command, "SET_DEBOUNCE");
                assert_eq!(expected, "9 ms");
                assert_eq!(found, "4 ms");
            }
            other => panic!("esperava Mismatch, veio {other:?}"),
        }
        assert_eq!(board.write_count(), 1, "a escrita foi tentada uma vez");
    }

    #[test]
    fn o_dpi_divergente_aborta_com_o_bloco_na_mensagem() {
        let mut board = FakeMouse::new();
        board.ignore_writes = true;
        let args = args_with(vec![MouseChange::Dpi(vec![1600])]);
        let error = run_with_board(&mut board, &args).expect_err("divergência aborta");
        assert!(matches!(error, CfgError::Mismatch { .. }), "{error:?}");
    }

    #[test]
    fn o_eco_na_conferencia_aborta_sem_retry() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
                                                                   // Alvo não zero: um eco depois da escrita não confirma nada.
        let mut board = FakeMouse::new().echoing(0x94);
        let args = args_with(vec![MouseChange::MotionSync(true)]);
        let error = run_with_board(&mut board, &args).expect_err("eco é erro tipado");
        match &error {
            CfgError::Unsupported {
                opcode, message, ..
            } => {
                assert_eq!(*opcode, 0x94);
                assert!(
                    message.contains("eco") || message.contains("não suportada"),
                    "{message}"
                );
            }
            other => panic!("esperava Unsupported, veio {other:?}"),
        }
        assert_eq!(board.reads.len(), 2, "um antes e um depois, nenhum retry");
        assert_eq!(board.write_count(), 1, "a escrita foi tentada uma vez");
    }

    #[test]
    fn o_alvo_zero_aceita_o_eco_como_conferencia_fraca() {
        // Alvo 0 tem exatamente os bytes do pedido: o eco confirma o zero, e o
        // relatório diz que a conferência é fraca em vez de fingir precisão.
        let mut board = FakeMouse::new().echoing(0x94);
        let args = args_with(vec![MouseChange::MotionSync(false)]);
        let outcome = run_with_board(&mut board, &args).expect("zero confirmado");
        assert_eq!(outcome.writes, 1);
        assert_eq!(board.write_count(), 1);
        assert_eq!(board.reads.len(), 2);
    }

    #[test]
    fn o_get_le_todos_os_ajustes_sem_escrever() {
        let mut board = FakeMouse::new();
        let mut args = args_with(Vec::new());
        args.get = true;
        let outcome = run_with_board(&mut board, &args).expect("--get");
        assert_eq!(board.write_count(), 0);
        // keyresp 0, angle 0, ripple false e kill false têm os bytes do pedido:
        // a placa falsa reproduz a ambiguidade e o comando a anuncia.
        assert_eq!(outcome.unsupported, vec![0x8C, 0x98, 0x93, 0x95]);
        let opcodes: Vec<u8> = board.reads.iter().map(|frame| frame[0]).collect();
        assert_eq!(
            opcodes,
            vec![
                0x82, 0x90, 0x88, 0x8C, 0x94, 0x98, 0x8B, 0x91, 0x84, 0x85, 0x92, 0x93, 0x95, 0x99
            ],
            "os 14 GETs, um por ajuste"
        );
    }

    #[test]
    fn o_led_do_receptor_preserva_o_que_a_placa_respondeu() {
        let mut board = FakeMouse::new();
        let args = args_with(vec![MouseChange::ReceiverLed {
            enabled: true,
            mode: Some(5),
            speed: None,
            brightness: None,
            rgb: None,
        }]);
        run_with_board(&mut board, &args).expect("led");
        let frame = board.written()[0];
        assert_eq!(frame[0], 0x19);
        assert_eq!(frame[8], 0, "ligado");
        assert_eq!(frame[9], 5, "modo novo");
        assert_eq!(frame[10], 2, "velocidade veio da leitura");
        assert_eq!(frame[11], 4, "brilho veio da leitura");
        assert_eq!(&frame[13..16], &[0xFF, 0x80, 0x00], "cor veio da leitura");
        assert_eq!(board.led.mode, 5);
    }

    #[test]
    fn o_parse_aceita_as_duas_formas_de_set() {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let parsed = parse(&words(
            "3151 5030 --set dpi=800,1600 --debounce=4 --motion-sync=off --lift-off=2",
        ))
        .expect("parse");
        assert_eq!(parsed.vid, 0x3151);
        assert_eq!(parsed.changes.len(), 4);
        assert_eq!(parsed.changes[0], MouseChange::Dpi(vec![800, 1600]));
        assert_eq!(parsed.changes[1], MouseChange::Debounce(4));
        assert_eq!(parsed.changes[2], MouseChange::MotionSync(false));
        assert_eq!(parsed.changes[3], MouseChange::LiftCutoff(2));
    }

    #[test]
    fn o_parse_recusa_o_que_o_vendor_recusaria() {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert!(parse(&words("3151 5030 --set polling=3000")).is_err());
        assert!(parse(&words("3151 5030 --set angle-tune=91")).is_err());
        assert!(parse(&words("3151 5030 --set lift-off=3")).is_err());
        assert!(parse(&words("3151 5030 --set debounce=0")).is_err());
        assert!(parse(&words(
            "3151 5030 --set dpi=800,1600,3200,400,800,1600,3200,400,800"
        ))
        .is_err());
        assert!(parse(&words("3151 5030 --set profile=8")).is_err());
        assert!(parse(&words("3151 5030 --set receiver-led=3,2,4,zz0000")).is_err());
    }

    #[test]
    fn o_lift_aceita_milimetros_e_indice() {
        assert_eq!(lift_index("0").unwrap(), 0);
        assert_eq!(lift_index("2").unwrap(), 2);
        assert_eq!(lift_index("1mm").unwrap(), 0, "PAW3395: 1 mm é o índice 0");
        assert_eq!(lift_index("2mm").unwrap(), 1);
        assert!(lift_index("0.7mm").is_ok(), "PAW3950 tem 0,7 mm");
    }

    #[test]
    fn os_frames_de_leitura_tem_o_checksum_do_codec() {
        let args = Args::default();
        for (command, frame) in read_frames(&args) {
            assert_eq!(frame[7], checksum(&frame), "{command}");
        }
    }

    // -- remap (改键设置) -----------------------------------------------------

    fn remap_args(assignments: Vec<(u8, ButtonFunction)>) -> RemapArgs {
        RemapArgs {
            vid: 0x3151,
            pid: 0x5030,
            assignments,
            yes: true,
            ..RemapArgs::default()
        }
    }

    #[test]
    fn o_plano_do_remap_nao_abre_hid() {
        let mut args = remap_args(vec![
            (0, ButtonFunction::Left),
            (15, ButtonFunction::Macro { id: 2, mode: 0 }),
        ]);
        args.plan_only = true;
        args.yes = true; // --plan vence --yes
                         // `ClosedBoard` falha em qualquer leitura ou escrita: o plano só
                         // termina Ok se não tocar o canal — isto é, sem abrir HID.
        let outcome = run_remap(&args).expect("plano com placa fechada");
        assert_eq!(outcome.writes, 0, "o plano não escreve");
        let mut board = FakeMouse::new();
        run_remap_with_board(&mut board, &args).expect("plano");
        assert_eq!(board.reads.len(), 0, "o plano não lê");
        assert_eq!(board.write_count(), 0, "o plano não escreve");
    }

    #[test]
    fn a_troca_de_arma_vai_no_grupo_22_do_plano_do_remap() {
        use ch585_codec::buttons::GunStep;
        for (token, step, method) in [
            ("gun+", GunStep::Plus, 0x01u8),
            ("gun-", GunStep::Minus, 0x02),
            ("gun-loop", GunStep::Cycle, 0x03),
            ("arma+", GunStep::Plus, 0x01),
            ("枪械切换加", GunStep::Plus, 0x01),
            ("枪械切换减", GunStep::Minus, 0x02),
            ("枪械切换(循环)", GunStep::Cycle, 0x03),
            ("枪械切换循环", GunStep::Cycle, 0x03),
        ] {
            let (key, function) =
                parse_assignment(&format!("4={token}")).unwrap_or_else(|e| panic!("{token}: {e}"));
            assert_eq!(key, 4, "{token}");
            assert_eq!(function, ButtonFunction::GunSwitch { step }, "{token}");
            assert!(function.label().starts_with("troca de arma"), "{token}");
            // The plan prints this frame: SET_BUTTON with the whole slot.
            let frame = buttons::set_button(0, key, &function).expect("frame");
            assert_eq!(frame.report()[0], 0x00, "{token}: SET_BUTTON");
            assert_eq!(frame.report()[1], key, "{token}: índice do botão");
            assert_eq!(
                &frame.report()[8..12],
                &[0x16, method, 0x00, 0x00],
                "{token}: grupo 22"
            );
        }
    }

    #[test]
    fn o_ajuda_do_remap_mostra_as_funcoes_do_grupo_22() {
        for token in ["gun+", "gun-", "gun-loop", "recoil:", "16 01", "16 03"] {
            assert!(
                rust_i18n::t!("cli.help.mouse_remap", locale = "pt-BR").contains(token),
                "{token} ausente da ajuda"
            );
        }
    }

    #[test]
    fn o_remap_escreve_um_frame_por_botao_e_confirma_por_leitura() {
        let mut board = FakeMouse::new();
        let args = remap_args(vec![
            (3, ButtonFunction::DpiUp),
            (15, ButtonFunction::Macro { id: 2, mode: 1 }),
        ]);
        let outcome = run_remap_with_board(&mut board, &args).expect("remap");
        assert_eq!(outcome.writes, 2);
        assert_eq!(board.write_count(), 2, "um frame por botão");
        for (frame, before, after) in &board.writes {
            assert_eq!(frame[0], 0x00, "SET_BUTTON");
            assert_eq!(frame[7], checksum(frame), "checksum do byte 7");
            assert_eq!(
                (*before, *after),
                (WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS),
                "cadência"
            );
        }
        assert_eq!(board.writes[0].0[1], 3);
        assert_eq!(board.writes[1].0[1], 15);
        assert_eq!(board.buttons[3], ButtonFunction::DpiUp);
        assert_eq!(board.buttons[15], ButtonFunction::Macro { id: 2, mode: 1 });
        assert_eq!(board.reads.len(), 2, "um antes e um depois");
        assert_eq!(board.reads[0][0], 0x81, "a leitura é o bloco inteiro");
    }

    #[test]
    fn o_remap_aborta_se_a_leitura_de_volta_divergir() {
        let mut board = FakeMouse::new();
        board.ignore_writes = true;
        let args = remap_args(vec![(4, ButtonFunction::Forward)]);
        let error = run_remap_with_board(&mut board, &args).expect_err("divergência");
        match error {
            CfgError::Mismatch {
                command,
                expected,
                found,
            } => {
                assert_eq!(command, "SET_BUTTON");
                assert_eq!(expected, "avançar");
                assert_eq!(found, "voltar");
            }
            other => panic!("esperava Mismatch, veio {other:?}"),
        }
        assert_eq!(board.write_count(), 1, "escreveu uma vez e não repetiu");
    }

    #[test]
    fn a_leitura_do_remap_mostra_o_mapa_sem_escrever() {
        let mut board = FakeMouse::new();
        let args = RemapArgs {
            plan_only: false,
            yes: true,
            ..remap_args(Vec::new())
        };
        let outcome = run_remap_with_board(&mut board, &args).expect("leitura");
        assert_eq!(outcome.writes, 0);
        assert_eq!(board.write_count(), 0);
        assert_eq!(board.reads.len(), 1);
        assert_eq!(board.reads[0][0], 0x81);
    }

    #[test]
    fn o_parse_do_remap_aceita_set_e_recusa_indice_funcao_e_duplicata() {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let parsed = parse_remap(&words(
            "3151 5030 --set 3=forward --set 15=dpi+ --profile 2 --yes",
        ))
        .expect("parse");
        assert_eq!(parsed.profile, 2);
        assert!(parsed.yes);
        assert_eq!(
            parsed.assignments,
            vec![(3, ButtonFunction::Forward), (15, ButtonFunction::DpiUp),]
        );
        assert!(parse_remap(&words("3151 5030 --set 16=forward")).is_err());
        assert!(parse_remap(&words("3151 5030 --set 300=forward")).is_err());
        assert!(parse_remap(&words("3151 5030 --set 3=teleporte")).is_err());
        assert!(parse_remap(&words("3151 5030 --set 3=forward --set 3=back")).is_err());
        assert!(parse_remap(&words("3151 5030 --get --set 3=forward")).is_err());
    }

    #[test]
    fn a_faixa_do_dpi_vem_das_flags_e_recusa_antes_do_fio() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let parsed = parse(&words(
            "3151 5030 --dpi-min 400 --dpi-max 3200 --dpi-step 100 --set dpi=800,3200",
        ))
        .expect("faixa declarada nas flags");
        assert_eq!(
            parsed.dpi,
            DpiSpec {
                min: 400,
                max: 3200,
                step: 100
            }
        );

        let below = parse(&words(
            "3151 5030 --dpi-min 400 --dpi-max 3200 --set dpi=200",
        ))
        .expect_err("abaixo do mínimo");
        assert!(below.to_string().contains("abaixo"), "{below}");

        let above = parse(&words(
            "3151 5030 --dpi-min 400 --dpi-max 3200 --set dpi=6400",
        ))
        .expect_err("acima do máximo");
        assert!(above.to_string().contains("acima"), "{above}");

        let off_step = parse(&words(
            "3151 5030 --dpi-min 400 --dpi-max 3200 --dpi-step 100 --set dpi=450",
        ))
        .expect_err("fora do passo");
        assert!(off_step.to_string().contains("múltiplo"), "{off_step}");
    }

    #[test]
    fn a_faixa_do_dpi_tem_erro_tipado_para_valor_que_nao_cabe_no_u16() {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        // 70000 truncava para 4464 no `as u16` antigo.
        let error = parse(&words("3151 5030 --dpi-max 70000")).expect_err("não cabe no fio");
        assert!(error.to_string().contains("16 bits"), "{error}");

        assert_eq!(
            DpiSpec {
                min: 1600,
                max: 800,
                step: 50
            }
            .validate(),
            Err(DpiSpecError::MinAboveMax {
                min: 1600,
                max: 800
            })
        );
        assert_eq!(
            DpiSpec {
                min: 50,
                max: 12_000,
                step: 0
            }
            .validate(),
            Err(DpiSpecError::StepZero)
        );
        assert_eq!(
            DpiSpec {
                min: 400,
                max: 3200,
                step: 100
            }
            .check_value(450),
            Err(DpiSpecError::ValueOffStep {
                value: 450,
                step: 100
            })
        );
    }

    #[test]
    fn a_ajuda_do_mouse_documenta_a_faixa_por_flags() {
        for token in ["--dpi-min", "--dpi-max", "--dpi-step", "nunca do"] {
            assert!(
                rust_i18n::t!("cli.help.mouse", locale = "pt-BR").contains(token),
                "{token} ausente da ajuda"
            );
        }
    }
}
