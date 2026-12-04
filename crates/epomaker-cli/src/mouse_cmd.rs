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
    hex, Board, CfgError, ClosedBoard, HidBoard, Outcome, READ_SETTLE_MS, UNVERIFIED,
    WRITE_GAP_AFTER_MS, WRITE_GAP_BEFORE_MS,
};

pub const HELP: &str = "\
epomaker mouse — lê e escreve cada ajuste do mouse CH585 separadamente

USAGE:
    epomaker mouse VID PID [--get] [--set CHAVE=VALOR ...] [--plan|--yes]
                           [--profile N] [--family F] [--dpi-min N] [--dpi-max N]
                           [--dpi-step N] [--sensor NOME] [--gap-ms N]

Leituras (--get, ou nada): um GET por ajuste, um frame cada, com --gap-ms entre
eles, e o valor lido:
    dpi        GET_SENSOR_DPI  0x90 [perfil]   (8 estágios)
    polling    GET_POLLING_RATE 0x88
    keyresp    GET_KEY_RESPONSE 0x8C
    motion     GET_MOTION_SYNC  0x94
    angle      GET_ANGLE_TUNE   0x98
    alwaysfire GET_DOWNCOUNT    0x8B
    lift       GET_LIFT_CUTOFF  0x91
    debounce   GET_DEBOUNCE     0x84
    wheel      GET_WHEEL_RELEASE_TIME 0x85
    line       GET_LINE_CORRECTION 0x92
    ripple     GET_RIPPLE_CONTROL  0x93
    killmode   GET_FPS_20000    0x95
    led        GET_RECEIVER_LED 0x99
    profile    GET_PROFILE      0x82

Escritas (--set, cada uma um frame):
    --set dpi=800,1600,3200     SET_SENSOR_DPI 0x10 — a lista vira os estágios
                                (1..=8); o slot atual continua se ainda existir
    --set polling=1000          SET_POLLING_RATE 0x08 (125..8000)
    --set key-response=extreme  SET_KEY_RESPONSE 0x0C (extreme|stable)
    --set motion-sync=on        SET_MOTION_SYNC 0x14 (on|off)
    --set angle-tune=-15        SET_ANGLE_TUNE 0x18 (-90..=90)
    --set always-fire=120       SET_DOWNCOUNT 0x0B (segundos, 1..=255)
    --set lift-off=1            SET_LIFT_CUTOFF 0x11 (índice 0..=2 do sensor)
    --set debounce=4            SET_DEBOUNCE 0x04 (1..=255 ms)
    --set wheel-release=120     SET_WHEEL_RELEASE_TIME 0x05 (1..=255 ms)
    --set line-correction=on    SET_LINE_CORRECTION 0x12 (on|off)
    --set ripple=on             SET_RIPPLE_CONTROL 0x13 (on|off)
    --set kill-mode=on          SET_FPS_20000 0x15 (on|off; é o mesmo frame)
    --set receiver-led=3,2,4,ff8000   SET_RECEIVER_LED 0x19 (modo,velocidade,
                                brilho,RGB; liga o LED)
    --set receiver-led=off      SET_RECEIVER_LED 0x19 com o byte 8 = 1
    --set profile=1             SET_PROFILE 0x02 (perfil onboard 0..=7)

Cada escrita: lê o valor antes (1 frame, o GET do mesmo bloco), imprime o frame
em hex, dorme 10 ms, envia, dorme 100 ms, relê o mesmo bloco e compara. Sem
--yes nada é enviado; --plan vence --yes.

--dpi-min N (padrão 50), --dpi-max N (padrão 12000) e --dpi-step N (padrão 50)
são a faixa usada por este comando: os três vêm da linha de comando, nunca do
modelo (o comando não consulta o catálogo), e o teto é o que o fio conhece —
16 bits. Cada estágio de `--set dpi=` é validado contra essa faixa e o passo
antes de qualquer frame; `--dpi-min` acima de `--dpi-max`, passo 0 ou valor que
não cabe no u16 são erro tipado de uso, com o comando encerrando sem tocar o HID.
--sensor NOME (paw3395 padrão, paw3399, paw3950, paw3311, s205) escolhe a tabela
de lift-off e recusa o que o sensor não declara.

--set polling aceita toda a tabela (125..8000 Hz); um modelo sem 8K devolve
outra taxa na releitura e o comando aborta — a conferência é quem decide.
--family F só valida o par USB ambíguo (ch585|gen2|yc500); o comando não muda
de frame por causa dela.

Escritas marcadas NÃO VERIFICADO EM HARDWARE: os frames vêm do codec
(re/vendor/bundle.pretty.js:73819-73822, 75700-76230), não de uma captura.
";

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
            MouseChange::Dpi(values) => format!(
                "dpi := {}",
                values
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            MouseChange::Polling(rate) => format!("polling := {} Hz", rate.hz()),
            MouseChange::KeyResponse(mode) => format!(
                "key-response := {}",
                match mode {
                    KeyResponse::Stable => "stable",
                    KeyResponse::Extreme => "extreme",
                }
            ),
            MouseChange::MotionSync(on) => on_off("motion-sync", *on),
            MouseChange::AngleTune(angle) => format!("angle-tune := {angle}°"),
            MouseChange::AlwaysFire(seconds) => format!("always-fire := {seconds} s"),
            MouseChange::LiftCutoff(index) => format!("lift-off := índice {index}"),
            MouseChange::Debounce(ms) => format!("debounce := {ms} ms"),
            MouseChange::WheelRelease(ms) => format!("wheel-release := {ms} ms"),
            MouseChange::LineCorrection(on) => on_off("line-correction", *on),
            MouseChange::Ripple(on) => on_off("ripple", *on),
            MouseChange::KillMode(on) => on_off("kill-mode", *on),
            MouseChange::ReceiverLed { enabled, .. } => on_off("receiver-led", *enabled),
            MouseChange::Profile(profile) => format!("profile := {profile}"),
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
    format!("{what} := {}", if on { "ligado" } else { "desligado" })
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
                "{flag}: {value} não cabe nos 16 bits do fio (máximo {})",
                u16::MAX
            ),
            DpiSpecError::MinZero => {
                f.write_str("--dpi-min 0: o mínimo do sensor é pelo menos 1 DPI")
            }
            DpiSpecError::MinAboveMax { min, max } => write!(
                f,
                "--dpi-min {min} maior que --dpi-max {max}: a faixa ficaria vazia"
            ),
            DpiSpecError::StepZero => f.write_str("--dpi-step 0 não divide nada"),
            DpiSpecError::ValueBelowMin { value, min } => {
                write!(f, "dpi {value} abaixo de --dpi-min {min}")
            }
            DpiSpecError::ValueAboveMax { value, max } => {
                write!(f, "dpi {value} acima de --dpi-max {max}")
            }
            DpiSpecError::ValueOffStep { value, step } => {
                write!(f, "dpi {value} não é múltiplo de --dpi-step {step}")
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
    const USAGE: &str = "usage: epomaker mouse VID PID [--get] [--set CHAVE=VALOR ...] \
                         [--plan|--yes] [--profile N] [--family F] [--dpi-min N] \
                         [--dpi-max N] [--dpi-step N] [--sensor NOME] [--gap-ms N]";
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
                    CfgError::Usage("--profile exige um número (0..=7)".to_string())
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
                let text = args
                    .get(index + 1)
                    .ok_or_else(|| CfgError::Usage("--sensor exige um nome".to_string()))?;
                parsed.sensor = sensor_named(text)?;
                index += 1;
            }
            "--set" => {
                let pair = args.get(index + 1).ok_or_else(|| {
                    CfgError::Usage("--set exige CHAVE=VALOR (ex.: --set debounce=4)".to_string())
                })?;
                parsed.changes.push(parse_pair(pair)?);
                index += 1;
            }
            other if other.starts_with("--") && other.contains('=') => {
                let pair = other.trim_start_matches("--");
                parsed.changes.push(parse_pair(pair)?);
            }
            other => {
                return Err(CfgError::Usage(format!(
                    "argumento desconhecido: {other:?}\n{USAGE}"
                )))
            }
        }
        index += 1;
    }
    parsed.dpi.validate().map_err(spec_error)?;
    parsed.dpi.check_changes(&parsed.changes).map_err(spec_error)?;
    Ok(parsed)
}

fn number_flag(args: &[String], index: &mut usize, flag: &str) -> Result<u64, CfgError> {
    let text = args
        .get(*index + 1)
        .ok_or_else(|| CfgError::Usage(format!("{flag} exige um número")))?;
    *index += 1;
    text.parse::<u64>()
        .map_err(|_| CfgError::Usage(format!("{flag}: {text:?} não é um número")))
}

/// Lê uma flag de DPI e recusa o que não cabe no u16 do fio, com erro tipado —
/// o `as u16` antigo truncava 70 000 para 4 464 em silêncio.
fn dpi_flag(args: &[String], index: &mut usize, flag: &'static str) -> Result<u16, CfgError> {
    let text = args
        .get(*index + 1)
        .ok_or_else(|| CfgError::Usage(format!("{flag} exige um número (0..=65535)")))?;
    *index += 1;
    let value = text
        .parse::<u64>()
        .map_err(|_| CfgError::Usage(format!("{flag}: {text:?} não é um número")))?;
    u16::try_from(value).map_err(|_| spec_error(DpiSpecError::AboveWire { flag, value }))
}

fn profile_number(text: &str) -> Result<u8, CfgError> {
    let value = text
        .parse::<u8>()
        .map_err(|_| CfgError::Usage(format!("perfil {text:?} não é um número")))?;
    if value > PROFILE_MAX {
        return Err(CfgError::Usage(format!(
            "perfil {value} fora de 0..={PROFILE_MAX}: o byte 1 do frame não endereça mais"
        )));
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
        other => Err(CfgError::Usage(format!(
            "sensor desconhecido: {other}; use paw3395, paw3399, paw3950, paw3311 ou s205"
        ))),
    }
}

fn parse_pair(pair: &str) -> Result<MouseChange, CfgError> {
    let (key, value) = pair.split_once('=').ok_or_else(|| {
        CfgError::Usage(format!(
            "esperava CHAVE=VALOR, veio {pair:?}; use debounce=4, dpi=800,1600, \
             polling=1000, lift-off=1, kid"
        ))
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
        other => Err(CfgError::Usage(format!(
            "ajuste desconhecido: {other}; veja o --help do mouse"
        ))),
    }
}

fn parse_dpi_list(text: &str) -> Result<Vec<u16>, CfgError> {
    let parts: Vec<&str> = text
        .split([',', '/'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() || parts.len() > DPI_SLOTS {
        return Err(CfgError::Usage(format!(
            "dpi espera 1..={DPI_SLOTS} valores separados por vírgula; veio {}",
            parts.len()
        )));
    }
    parts
        .iter()
        .map(|part| {
            part.parse::<u16>()
                .map_err(|_| CfgError::Usage(format!("dpi: {part:?} não é um número")))
        })
        .collect()
}

fn parse_polling(text: &str) -> Result<PollingRate, CfgError> {
    let hz = text
        .trim()
        .parse::<u32>()
        .map_err(|_| CfgError::Usage(format!("polling: {text:?} não é um número de Hz")))?;
    PollingRate::from_hz(hz).ok_or_else(|| {
        CfgError::Usage(format!(
            "polling: {hz} Hz não está na tabela do vendor (125, 250, 500, 1000, 2000, 4000, 8000)"
        ))
    })
}

fn parse_key_response(text: &str) -> Result<KeyResponse, CfgError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "extreme" | "1" => Ok(KeyResponse::Extreme),
        "stable" | "0" => Ok(KeyResponse::Stable),
        other => Err(CfgError::Usage(format!(
            "key-response: {other:?} não é stable nem extreme"
        ))),
    }
}

fn parse_bool(text: &str, what: &str) -> Result<bool, CfgError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "ligado" | "true" | "sim" => Ok(true),
        "0" | "off" | "desligado" | "false" | "nao" | "não" => Ok(false),
        other => Err(CfgError::Usage(format!(
            "{what}: {other:?} não é on nem off"
        ))),
    }
}

fn parse_angle(text: &str) -> Result<i8, CfgError> {
    let value: i32 = text
        .trim()
        .parse()
        .map_err(|_| CfgError::Usage(format!("angle-tune: {text:?} não é um número")))?;
    if !(-90..=90).contains(&value) {
        return Err(CfgError::Usage(format!(
            "angle-tune: {value} fora de -90..=90 graus"
        )));
    }
    Ok(value as i8)
}

fn lift_index(text: &str) -> Result<u8, CfgError> {
    let text = text.trim();
    // Aceita `1` (índice) ou `1mm`/`1.0mm` (o mm do sensor).
    if let Some(mm_text) = text.strip_suffix("mm") {
        let mm: f32 = mm_text
            .trim()
            .parse()
            .map_err(|_| CfgError::Usage(format!("lift-off: {text:?} não é um número")))?;
        return SensorProfile::PAW3395
            .lift_cutoff_index(mm)
            .or_else(|| SensorProfile::PAW3399.lift_cutoff_index(mm))
            .or_else(|| SensorProfile::PAW3950.lift_cutoff_index(mm))
            .ok_or_else(|| {
                CfgError::Usage(format!(
                    "lift-off: {mm} mm não existe em nenhuma tabela (1, 2, 3 e 0.7 mm)"
                ))
            });
    }
    let index: u8 = text
        .parse()
        .map_err(|_| CfgError::Usage(format!("lift-off: {text:?} não é um índice")))?;
    if index > 2 {
        return Err(CfgError::Usage(format!(
            "lift-off: índice {index} fora de 0..=2 (o vendor aceita [0,1,2])"
        )));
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
            "receiver-led espera MODO,VELOCIDADE,BRILHO,RGB (ex.: 3,2,4,ff8000), on ou off"
                .to_string(),
        ));
    }
    let mode = byte(parts[0], 0, "receiver-led modo")?;
    let speed = byte(parts[1], 0, "receiver-led velocidade")?;
    let brightness = byte(parts[2], 0, "receiver-led brilho")?;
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
        return Err(CfgError::Usage(format!(
            "receiver-led: cor {text:?} não é RRGGBB"
        )));
    }
    let mut rgb = [0u8; 3];
    for (index, slot) in rgb.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&clean[index * 2..index * 2 + 2], 16).map_err(|_| {
            CfgError::Usage(format!("receiver-led: cor {text:?} não é hexadecimal"))
        })?;
    }
    Ok(rgb)
}

fn byte(text: &str, min: u8, what: &str) -> Result<u8, CfgError> {
    let text = text.trim();
    let value: u16 = text
        .parse()
        .map_err(|_| CfgError::Usage(format!("{what}: {text:?} não é um número")))?;
    if value < u16::from(min) || value > 255 {
        return Err(CfgError::Usage(format!(
            "{what}: {value} fora de {min}..=255"
        )));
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
            "--get lê e --set escreve: escolha um por chamada, para o relatório não misturar"
                .to_string(),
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
            message: format!(
                "0x{:02x} {command}: a placa devolveu o próprio pedido (eco) — nesta família \
                 isso é \"comando não entendido\", e um valor 0 produz bytes idênticos ao pedido, \
                 o que a hidraw não distingue; nada foi reenviado",
                request[0]
            ),
        });
    }
    Ok(reply)
}

fn hw_error(error: ch585_codec::Error) -> CfgError {
    CfgError::Hw(format!("codec CH585: {error}"))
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
    let value = match op {
        Opcode::GetLiftCutoff => sensor::parse_lift_cutoff(&reply),
        other => Err(ch585_codec::Error::Unsupported(match other {
            _ => "leitura de sensor sem decodificador de byte",
        })),
    };
    value.map_err(hw_error)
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
                Ok(value) => println!("{:<11}: {}", $label, value),
                Err(CfgError::Unsupported {
                    opcode, message, ..
                }) => {
                    println!("{:<11}: {message}", $label);
                    outcome.unsupported.push(opcode);
                }
                Err(other) => {
                    println!("{:<11}: recusado — {other}", $label);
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
        read_polling(board).map(|rate| format!("{} Hz", rate.hz()))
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
        read_byte(board, Opcode::GetDowncount, "GET_DOWNCOUNT")
            .map(|seconds| format!("{seconds} s"))
    );
    read_line!(
        "lift",
        read_sensor_byte(board, Opcode::GetLiftCutoff, "GET_LIFT_CUTOFF")
            .map(|index| describe_lift(&args.sensor, index))
    );
    read_line!(
        "debounce",
        read_byte(board, Opcode::GetDebounce, "GET_DEBOUNCE").map(|ms| format!("{ms} ms"))
    );
    read_line!(
        "wheel",
        read_byte(board, Opcode::GetWheelReleaseTime, "GET_WHEEL_RELEASE_TIME")
            .map(|ms| format!("{ms} ms"))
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
        "ligado".to_string()
    } else {
        "desligado".to_string()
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
    format!(
        "{} estágio(s), atual {} — {}",
        block.count,
        block.current,
        parts.join(" ")
    )
}

fn describe_lift(sensor: &SensorProfile, index: u8) -> String {
    match sensor.lift_cutoff_mm(index) {
        Some(mm) => format!("índice {index} ({mm} mm)"),
        None => format!("índice {index} (fora da tabela do {})", sensor.name),
    }
}

fn describe_receiver_led(led: &ReceiverLed) -> String {
    format!(
        "{} modo {} velocidade {} brilho {} cor #{} opção {}",
        if led.enabled { "ligado" } else { "desligado" },
        led.mode,
        led.speed,
        led.brightness,
        hex(&led.rgb),
        led.option
    )
}

// -- plano ------------------------------------------------------------------

fn print_read_plan(args: &Args) {
    println!(
        "plano: só leitura ({} GET, um frame cada, {} ms entre eles)",
        14, args.gap_ms
    );
    for (command, frame) in read_frames(args) {
        println!("  {command:<24} {}", hex(&frame[..8]));
    }
    println!("dry-run: nada é enviado por --plan; sem --set o comando lê e imprime");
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
        "plano: {} escrita(s) de configuração do mouse, um frame cada",
        args.changes.len()
    );
    for (index, change) in args.changes.iter().enumerate() {
        let frame = frame_for(args, change)?;
        println!(
            "  {}. {} — {} 0x{:02x}, 1 frame",
            index + 1,
            change.label(),
            change.set_command(),
            frame[0]
        );
        println!("     frame: {}", hex(&frame[..used(change)]));
        println!(
            "     antes/depois: {} (1 frame cada, o bloco do ajuste)",
            change.get_command()
        );
    }
    println!(
        "  cadência : {WRITE_GAP_BEFORE_MS} ms antes, 1 frame, {WRITE_GAP_AFTER_MS} ms depois, \
         relê e compara"
    );
    println!(
        "  {UNVERIFIED}: os frames vêm do codec (re/vendor/bundle.pretty.js), não de uma \
         captura nesta placa"
    );
    println!("dry-run: nada foi enviado; use --yes para escrever");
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
            println!("dpi antes: {}", describe_dpi(&before));
            let block = dpi_block(values, &before);
            let frame =
                dpi::set(args.profile, &block, Some(&args.dpi.range())).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = read_dpi(board, args.profile)?;
            println!("leitura de volta: {}", describe_dpi(&after));
            let equal = after.count == block.count
                && after.current == block.current
                && (0..usize::from(block.count)).all(|i| after.slots[i] == block.slots[i]);
            (describe_dpi(&block), describe_dpi(&after), equal)
        }
        MouseChange::Polling(rate) => {
            note_before(
                "polling",
                read_polling(board).map(|r| format!("{} Hz", r.hz())),
            );
            let frame = report_rate::set(*rate, RatePolicy::EightK).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = read_polling(board)?;
            println!("leitura de volta: polling {} Hz", after.hz());
            (
                format!("{} Hz", rate.hz()),
                format!("{} Hz", after.hz()),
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
            println!("leitura de volta: motion-sync {}", describe_bool(after));
            (describe_bool(*on), describe_bool(after), after == *on)
        }
        MouseChange::AngleTune(angle) => {
            let _before = note_before_angle(board);
            let frame = sensor::set_angle_tune(*angle).map_err(hw_error)?;
            send(board, &*frame.report(), change)?;
            let after = zero_echo_angle(*angle, read_angle(board))?;
            println!("leitura de volta: angle-tune {after}°");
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
                format!("{seconds} s"),
                format!("{after} s"),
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
                "leitura de volta: lift-off {}",
                describe_lift(&args.sensor, after)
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
            (format!("{ms} ms"), format!("{after} ms"), after == *ms)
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
            (format!("{ms} ms"), format!("{after} ms"), after == *ms)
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
                    println!("led antes: {}", describe_receiver_led(&led));
                    led
                }
                Err(CfgError::Unsupported { message, .. }) => {
                    if mode.is_none() || speed.is_none() || brightness.is_none() || rgb.is_none() {
                        return Err(CfgError::Usage(format!(
                            "led antes: indeterminado — {message}; sem os campos atuais, um ajuste \
                             parcial não pode preservar o resto (informe MODO,VELOCIDADE,BRILHO,RGB)"
                        )));
                    }
                    println!("led antes: indeterminado — {message}");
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
            println!("leitura de volta: {}", describe_receiver_led(&after));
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
                        "leitura de volta: indeterminada — {message}; o alvo é 0, que tem os \
                         mesmos bytes do pedido, então a conferência fica fraca"
                    );
                    0
                }
                Err(other) => return Err(other),
            };
            println!("leitura de volta: profile {after}");
            (
                format!("profile {profile}"),
                format!("profile {after}"),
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
    println!("veredito: {} confirmado por leitura", change.label());
    Ok(())
}

fn note_before(label: &str, value: Result<String, CfgError>) -> Option<String> {
    match value {
        Ok(text) => {
            println!("{label} antes: {text}");
            Some(text)
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!("{label} antes: indeterminado — {message}");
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
            println!("{label} antes: {}", describe_bool(on));
            Some(describe_bool(on))
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!("{label} antes: indeterminado — {message}");
            None
        }
        Err(_) => None,
    }
}

fn note_before_angle(board: &mut dyn Board) -> Option<String> {
    match read_angle(board) {
        Ok(angle) => {
            println!("angle-tune antes: {angle}°");
            Some(format!("{angle}°"))
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!("angle-tune antes: indeterminado — {message}");
            None
        }
        Err(_) => None,
    }
}

fn note_before_lift(board: &mut dyn Board, sensor: &SensorProfile) -> Option<String> {
    match read_sensor_byte(board, Opcode::GetLiftCutoff, "GET_LIFT_CUTOFF") {
        Ok(index) => {
            let text = describe_lift(sensor, index);
            println!("lift-off antes: {text}");
            Some(text)
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!("lift-off antes: indeterminado — {message}");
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
                "leitura de volta: {label} indeterminada — {message}; o alvo é 0, que tem os \
                 mesmos bytes do pedido, então a conferência fica fraca"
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
                "leitura de volta: {label} indeterminada — {message}; o alvo é 0, que tem os \
                 mesmos bytes do pedido, então a conferência fica fraca"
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
                "leitura de volta: angle-tune indeterminado — {message}; o alvo é 0, que tem os \
                 mesmos bytes do pedido, então a conferência fica fraca"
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
            println!("{label} antes: {value}");
            Some(value.to_string())
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!("{label} antes: indeterminado — {message}");
            None
        }
        Err(other) => return Err(other),
    };
    let frame = frame.map_err(hw_error)?;
    send(board, &*frame.report(), change)?;
    let after = zero_echo_byte(target, read_byte(board, op, command), label)?;
    println!("leitura de volta: {label} {after}");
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
            println!("{label} antes: {}", describe_bool(on));
            Some(describe_bool(on))
        }
        Err(CfgError::Unsupported { message, .. }) => {
            println!("{label} antes: indeterminado — {message}");
            None
        }
        Err(other) => return Err(other),
    };
    let frame = frame.map_err(hw_error)?;
    send(board, &*frame.report(), change)?;
    let after = zero_echo_bool(target, read_bool(board, op, command), label)?;
    println!("leitura de volta: {label} {}", describe_bool(after));
    Ok((before, after))
}

fn send(
    board: &mut dyn Board,
    frame: &[u8; REPORT_LEN],
    change: &MouseChange,
) -> Result<(), CfgError> {
    println!("frame: {}", hex(&frame[..used(change)]));
    board.write(frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)
}

/// `epomaker mouse ...` — parse + run, para o `main` e para os testes.
pub fn cli(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    if args.first().map(String::as_str) == Some("remap") {
        return remap_cli(&args[1..]);
    }
    if crate::profile_cmd::has(args, "--help") || args.iter().any(|arg| arg == "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("erro: {error}");
            return ExitCode::FAILURE;
        }
    };
    // `--family` só é validado aqui: o comando não muda de frame por família.
    if let Some(text) = crate::profile_cmd::option_value(args, "--family") {
        if !matches!(text, "ch585" | "gen2" | "yc500") {
            eprintln!("erro: --family desconhecida: `{text}`; use ch585, gen2 ou yc500");
            return ExitCode::FAILURE;
        }
    }
    match run(&parsed) {
        Ok(outcome) if outcome.unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("erro: {error}");
            ExitCode::FAILURE
        }
    }
}

// ---------------------------------------------------------------------------
// `epomaker mouse remap` — a tela 改键设置
// ---------------------------------------------------------------------------

pub const REMAP_HELP: &str = "\
epomaker mouse remap — remapeia os 16 botões do mouse (tela 改键设置)

USAGE:
    epomaker mouse remap VID PID [--get] [--set N=FUNÇÃO ...] [--profile N] [--plan|--yes]

Sem --set o comando lê e imprime o mapa atual, um GET_ALL_BUTTONS 0x81 (1 frame).
Com --set o padrão é o plano: nenhum frame é enviado sem --yes. --plan vence
--yes. Cada botão mudado é um SET_BUTTON 0x00, com a cadência do vendor (10 ms
antes, 1 frame, 100 ms depois); no fim o bloco inteiro é relido e cada botão é
comparado — divergência aborta sem reenviar.

FUNÇÕES (as da tela 改键设置; bundle.pretty.js:80451-80575):
    left|esquerdo        botão esquerdo               01 00 F0 00
    right|direito        botão direito                01 00 F1 00
    middle|meio          botão do meio (clique)       01 00 F2 00
    back|voltar          voltar                       01 00 F3 00
    forward|avançar      avançar                      01 00 F4 00
    scroll-up            roda para cima               01 00 F5 01
    scroll-down          roda para baixo              01 00 F5 FF
    dpi                  ciclo de DPI                 14 00 00 00
    dpi+ | dpi-          DPI mais / DPI menos         14 00 01|02 00
    profile              ciclo de perfil              08 00 03 00
    profile+ | profile-  perfil mais / menos          08 00 01|02 00
    disabled             desabilita o botão           00 00 00 00
    key:COD             uma tecla (HID, 1..255)       00 00 COD 00
    shortcut:C1,C2      atalho de até 3 códigos       00 C1 C2 C3
    macro:ID[:MODO]     macro (MODO = repeat|always|release)
    media:COD           tecla de mídia (16 bits)
    system:COD          código de sistema cru (16 bits)
    fire:ALVO[:MS[:N]]  tecla de tiro (alvo 0x04..0xF2)
    recoil:ARMA[:MODO]  recuo na arma 0..=15         16 04|06|07 ARMA 00
                        (MODO = sensitive|hold|toggle; padrão sensitive)
    gun+ | gun-         troca de arma por tecla      16 01 | 16 02 00 00
    gun-loop            troca de arma em ciclo       16 03 00 00

As quatro linhas do grupo 22 (`recoil`, `gun+`, `gun-`, `gun-loop`) não são
keycodes: o fornecedor as grava como função de botão, byte 1 = método e byte 2 =
arma (`re/analysis/js/index.beauty.js:10401-10406` e `:98927`). Elas só aparecem
na tela 改键设置 de modelo com `other.hasRecoilControl`; numa placa sem recuo o
frame é montado, mas o firmware não tem a que responder.

Exemplos:
    epomaker mouse remap 3151 5030
    epomaker mouse remap 3151 5030 --set 3=forward --set 4=back
    epomaker mouse remap 3151 5030 --set 5=dpi+ --set 6=disabled --yes
";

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
    const USAGE: &str = "usage: epomaker mouse remap VID PID [--get] [--set N=FUNÇÃO ...] \
                         [--profile N] [--plan|--yes]";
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
                    CfgError::Usage("--profile exige um número (0..=7)".to_string())
                })?;
                parsed.profile = profile_number(text)?;
                index += 1;
            }
            "--set" => {
                let pair = args.get(index + 1).ok_or_else(|| {
                    CfgError::Usage("--set exige N=FUNÇÃO (ex.: --set 4=forward)".to_string())
                })?;
                parsed.assignments.push(parse_assignment(pair)?);
                index += 1;
            }
            other if other.starts_with("--") && other.contains('=') => {
                parsed.assignments.push(parse_assignment(&other[2..])?);
            }
            other => {
                return Err(CfgError::Usage(format!(
                    "argumento desconhecido: {other:?}\n{USAGE}"
                )))
            }
        }
        index += 1;
    }
    if want_get && !parsed.assignments.is_empty() {
        return Err(CfgError::Usage(
            "--get lê e --set escreve: escolha um por chamada".to_string(),
        ));
    }
    for (position, (key, _)) in parsed.assignments.iter().enumerate() {
        if parsed.assignments[..position]
            .iter()
            .any(|(other, _)| other == key)
        {
            return Err(CfgError::Usage(format!(
                "o botão {key} aparece mais de uma vez; use uma atribuição por botão"
            )));
        }
    }
    Ok(parsed)
}

fn parse_assignment(pair: &str) -> Result<(u8, ButtonFunction), CfgError> {
    let (key, function) = pair.split_once('=').ok_or_else(|| {
        CfgError::Usage(format!(
            "esperava N=FUNÇÃO, veio {pair:?}; ex.: 3=forward, 5=dpi+, 7=disabled"
        ))
    })?;
    let key: u8 = key
        .trim()
        .parse()
        .map_err(|_| CfgError::Usage(format!("botão {key:?} não é um número")))?;
    if key as usize >= buttons::KEY_COUNT {
        return Err(CfgError::Usage(format!(
            "botão {key} fora de 0..=15: o bloco do mouse tem 16 teclas"
        )));
    }
    // The vendor's function-table names (`枪械切换加`) are not keycodes but they
    // are exactly what the remap page shows; map them to the token the button
    // codec knows instead of refusing a label the user can read on the screen.
    let function = match royuan_codec::keycodes::function_only(function) {
        Some(only) => buttons::parse_function(only.remap),
        None => buttons::parse_function(function),
    }
    .map_err(|error| CfgError::Usage(format!("{error}\n{REMAP_HELP}")))?;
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
            "mapa de botões do perfil {} (16 botões, SET_BUTTON 0x00):",
            args.profile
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
    CfgError::Hw(format!("remapeamento de botão: {error}"))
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
        "plano: 1 GET_ALL_BUTTONS 0x81 (bloco de 16 botões, 1 frame, {READ_SETTLE_MS} ms de espera)"
    );
    println!("  GET_ALL_BUTTONS              {}", hex(&frame.report()[..8]));
    println!("dry-run: nada é enviado por --plan; sem --set o comando lê e imprime o mapa");
    Ok(())
}

fn print_remap_plan(args: &RemapArgs) -> Result<(), CfgError> {
    println!(
        "plano: {} botão(ões) do mouse, 1 frame SET_BUTTON 0x00 cada",
        args.assignments.len()
    );
    for (key, function) in &args.assignments {
        let frame = buttons::set_button(args.profile, *key, function).map_err(remap_error)?;
        println!(
            "  botão {key:>2}: {} — SET_BUTTON 0x00, frame {}",
            function.label(),
            hex(&frame.report()[..12])
        );
    }
    println!(
        "  cadência : {WRITE_GAP_BEFORE_MS} ms antes, 1 frame, {WRITE_GAP_AFTER_MS} ms depois, \
         relê o bloco e compara"
    );
    println!(
        "  {UNVERIFIED}: os bytes vêm do keymapper do vendor \
         (re/vendor/bundle.pretty.js:80451), não de uma captura nesta placa"
    );
    println!("dry-run: nada foi enviado; use --yes para escrever");
    Ok(())
}

fn apply_remap(
    board: &mut dyn Board,
    args: &RemapArgs,
    outcome: &mut Outcome,
) -> Result<(), CfgError> {
    let before = read_button_map(board, args.profile)?;
    println!("mapa antes:");
    print_map(&before);
    for (key, function) in &args.assignments {
        let frame = buttons::set_button(args.profile, *key, function).map_err(remap_error)?;
        println!(
            "botão {key}: {} → {}",
            before[*key as usize].label(),
            function.label()
        );
        println!("frame: {}", hex(&frame.report()[..12]));
        board.write(frame.report(), WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
        outcome.writes += 1;
    }
    let after = read_button_map(board, args.profile)?;
    println!("mapa depois:");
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
        "veredito: {} botão(ões) confirmados por leitura",
        args.assignments.len()
    );
    Ok(())
}

/// `epomaker mouse remap ...` — parse + run, para o `main` e para os testes.
pub fn remap_cli(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    if crate::profile_cmd::has(args, "--help") || args.iter().any(|arg| arg == "-h") {
        print!("{REMAP_HELP}");
        return ExitCode::SUCCESS;
    }
    let parsed = match parse_remap(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("erro: {error}");
            return ExitCode::FAILURE;
        }
    };
    match run_remap(&parsed) {
        Ok(outcome) if outcome.unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("erro: {error}");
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
            assert!(REMAP_HELP.contains(token), "{token} ausente da ajuda");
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
        assert_eq!(
            board.buttons[15],
            ButtonFunction::Macro { id: 2, mode: 1 }
        );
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
            vec![
                (3, ButtonFunction::Forward),
                (15, ButtonFunction::DpiUp),
            ]
        );
        assert!(parse_remap(&words("3151 5030 --set 16=forward")).is_err());
        assert!(parse_remap(&words("3151 5030 --set 300=forward")).is_err());
        assert!(parse_remap(&words("3151 5030 --set 3=teleporte")).is_err());
        assert!(parse_remap(&words("3151 5030 --set 3=forward --set 3=back")).is_err());
        assert!(parse_remap(&words("3151 5030 --get --set 3=forward")).is_err());
    }

    #[test]
    fn a_faixa_do_dpi_vem_das_flags_e_recusa_antes_do_fio() {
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
            assert!(HELP.contains(token), "{token} ausente da ajuda");
        }
    }
}
