//! Os 14 ajustes do mouse CH585, um frame por leitura e um por escrita.
//!
//! O codec (`ch585-codec`) já monta e interpreta cada frame; este módulo só
//! escolhe o pedido, lê o valor antes, envia **um** frame, relê e compara. A
//! mesma cadência da CLI: 10 ms antes, 100 ms depois.
//!
//! Nada aqui abre HID: o [`crate::wire::Wire`] é quem fala com o dispositivo.

use ch585_codec::dpi::{self, DpiBlock, DpiRange, DpiSlot};
use ch585_codec::info;
use ch585_codec::performance::{self, KeyResponse};
use ch585_codec::receiver_led::{self, ReceiverLed};
use ch585_codec::report_rate::{self, PollingRate, RatePolicy};
use ch585_codec::sensor::{self, SensorProfile};
use ch585_codec::Opcode;
use serde_json::{json, Value};

use crate::royuan_api::{READ_SETTLE_MS, WRITE_GAP_AFTER_MS, WRITE_GAP_BEFORE_MS};
use crate::rpc::RpcError;
use crate::wire::{head_hex, hex, read_checked, Report, Wire};

fn codec(message: impl std::fmt::Display) -> RpcError {
    RpcError::invalid_params(format!("codec CH585: {message}"))
}

fn is_unsupported(error: &RpcError) -> bool {
    error.code == -32009
}

// ================================================================== leituras

fn get_profile(wire: &mut dyn Wire) -> Result<u8, RpcError> {
    let request = *info::profile_query().report();
    let reply = read_checked(wire, &request, "GET_PROFILE")?;
    info::parse_profile(&reply).map_err(codec)
}

fn get_dpi(wire: &mut dyn Wire, profile: u8) -> Result<DpiBlock, RpcError> {
    let request = *dpi::query(profile).map_err(codec)?.report();
    let reply = read_checked(wire, &request, "GET_SENSOR_DPI")?;
    dpi::parse(&reply).map_err(codec)
}

fn get_polling(wire: &mut dyn Wire) -> Result<PollingRate, RpcError> {
    let request = *report_rate::query().report();
    let reply = read_checked(wire, &request, "GET_POLLING_RATE")?;
    report_rate::parse(&reply).map_err(codec)
}

fn get_byte(wire: &mut dyn Wire, op: Opcode, command: &'static str) -> Result<u8, RpcError> {
    let request = *performance::query_byte(op).map_err(codec)?.report();
    let reply = read_checked(wire, &request, command)?;
    performance::parse_byte(op, &reply).map_err(codec)
}

fn get_bool(wire: &mut dyn Wire, op: Opcode, command: &'static str) -> Result<bool, RpcError> {
    let request = *sensor::query(op).map_err(codec)?.report();
    let reply = read_checked(wire, &request, command)?;
    sensor::parse_bool(op, &reply).map_err(codec)
}

fn get_lift(wire: &mut dyn Wire) -> Result<u8, RpcError> {
    let request = *sensor::query(Opcode::GetLiftCutoff)
        .map_err(codec)?
        .report();
    let reply = read_checked(wire, &request, "GET_LIFT_CUTOFF")?;
    sensor::parse_lift_cutoff(&reply).map_err(codec)
}

fn get_angle(wire: &mut dyn Wire) -> Result<i8, RpcError> {
    let request = *sensor::query(Opcode::GetAngleTune).map_err(codec)?.report();
    let reply = read_checked(wire, &request, "GET_ANGLE_TUNE")?;
    sensor::parse_angle(&reply).map_err(codec)
}

fn get_led(wire: &mut dyn Wire) -> Result<ReceiverLed, RpcError> {
    let request = *receiver_led::get_request().report();
    let reply = read_checked(wire, &request, "GET_RECEIVER_LED")?;
    ReceiverLed::decode(&reply).map_err(codec)
}

fn dpi_json(block: &DpiBlock) -> Value {
    let stages: Vec<Value> = block
        .slots
        .iter()
        .take(usize::from(block.count))
        .enumerate()
        .map(|(index, slot)| {
            json!({
                "index": index,
                "dpi": slot.x,
                "x": slot.x,
                "y": slot.y,
                "rgb": hex(&slot.rgb),
                "current": index as u8 == block.current,
            })
        })
        .collect();
    json!({ "current": block.current, "count": block.count, "stages": stages })
}

fn led_json(led: &ReceiverLed) -> Value {
    json!({
        "enabled": led.enabled,
        "mode": led.mode,
        "speed": led.speed,
        "brightness": led.brightness,
        "option": led.option,
        "rgb": hex(&led.rgb),
    })
}

/// `mouse.read`: um GET por ajuste, com o valor e o frame de cada um.
pub fn mouse_read(wire: &mut dyn Wire, profile: Option<u8>) -> Result<Value, RpcError> {
    if let Some(profile) = profile {
        if profile > 7 {
            return Err(RpcError::invalid_params("perfil fora de 0..7"));
        }
    }
    let mut values = serde_json::Map::new();
    let mut frames = serde_json::Map::new();
    let mut unsupported = serde_json::Map::new();

    macro_rules! read_field {
        ($key:literal, $frames_key:literal, $request:expr, $expr:expr) => {{
            frames.insert($frames_key.to_string(), json!(head_hex(&$request)));
            match $expr {
                Ok(value) => {
                    values.insert($key.to_string(), value);
                }
                Err(error) if is_unsupported(&error) => {
                    unsupported.insert($key.to_string(), json!(error.message));
                }
                Err(error) => return Err(error),
            }
        }};
    }

    let active = match get_profile(wire) {
        Ok(profile) => profile,
        Err(error) if is_unsupported(&error) => profile.unwrap_or(0),
        Err(error) => return Err(error),
    };
    let dpi_profile = profile.unwrap_or(active);
    values.insert("profile".to_string(), json!(active));

    read_field!(
        "dpi",
        "GET_SENSOR_DPI",
        *dpi::query(dpi_profile).map_err(codec)?.report(),
        get_dpi(wire, dpi_profile).map(|block| dpi_json(&block))
    );
    read_field!(
        "polling_hz",
        "GET_POLLING_RATE",
        *report_rate::query().report(),
        get_polling(wire).map(|rate| json!(rate.hz()))
    );
    read_field!(
        "key_response",
        "GET_KEY_RESPONSE",
        *performance::query_byte(Opcode::GetKeyResponse)
            .map_err(codec)?
            .report(),
        get_byte(wire, Opcode::GetKeyResponse, "GET_KEY_RESPONSE").map(|byte| json!(
            match KeyResponse::from_byte(byte) {
                KeyResponse::Extreme => "extreme",
                KeyResponse::Stable => "stable",
            }
        ))
    );
    read_field!(
        "motion_sync",
        "GET_MOTION_SYNC",
        *sensor::query(Opcode::GetMotionSync)
            .map_err(codec)?
            .report(),
        get_bool(wire, Opcode::GetMotionSync, "GET_MOTION_SYNC").map(|value| json!(value))
    );
    read_field!(
        "angle_tune",
        "GET_ANGLE_TUNE",
        *sensor::query(Opcode::GetAngleTune).map_err(codec)?.report(),
        get_angle(wire).map(|value| json!(value))
    );
    read_field!(
        "always_fire_s",
        "GET_DOWNCOUNT",
        *performance::query_byte(Opcode::GetDowncount)
            .map_err(codec)?
            .report(),
        get_byte(wire, Opcode::GetDowncount, "GET_DOWNCOUNT").map(|value| json!(value))
    );
    read_field!(
        "lift_off",
        "GET_LIFT_CUTOFF",
        *sensor::query(Opcode::GetLiftCutoff)
            .map_err(codec)?
            .report(),
        get_lift(wire).map(|value| json!(value))
    );
    read_field!(
        "debounce_ms",
        "GET_DEBOUNCE",
        *performance::query_byte(Opcode::GetDebounce)
            .map_err(codec)?
            .report(),
        get_byte(wire, Opcode::GetDebounce, "GET_DEBOUNCE").map(|value| json!(value))
    );
    read_field!(
        "wheel_release_ms",
        "GET_WHEEL_RELEASE_TIME",
        *performance::query_byte(Opcode::GetWheelReleaseTime)
            .map_err(codec)?
            .report(),
        get_byte(wire, Opcode::GetWheelReleaseTime, "GET_WHEEL_RELEASE_TIME")
            .map(|value| json!(value))
    );
    read_field!(
        "line_correction",
        "GET_LINE_CORRECTION",
        *sensor::query(Opcode::GetLineCorrection)
            .map_err(codec)?
            .report(),
        get_bool(wire, Opcode::GetLineCorrection, "GET_LINE_CORRECTION").map(|value| json!(value))
    );
    read_field!(
        "ripple",
        "GET_RIPPLE_CONTROL",
        *sensor::query(Opcode::GetRippleControl)
            .map_err(codec)?
            .report(),
        get_bool(wire, Opcode::GetRippleControl, "GET_RIPPLE_CONTROL").map(|value| json!(value))
    );
    read_field!(
        "kill_mode",
        "GET_FPS_20000",
        *sensor::query(Opcode::GetFps20000).map_err(codec)?.report(),
        get_bool(wire, Opcode::GetFps20000, "GET_FPS_20000").map(|value| json!(value))
    );
    read_field!(
        "receiver_led",
        "GET_RECEIVER_LED",
        *receiver_led::get_request().report(),
        get_led(wire).map(|led| led_json(&led))
    );

    Ok(json!({
        "profile": active,
        "values": values,
        "frames": frames,
        "unsupported": unsupported,
    }))
}

// ================================================================== mudanças

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MouseChange {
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
                "dpi={}",
                values
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            MouseChange::Polling(rate) => format!("polling={}", rate.hz()),
            MouseChange::KeyResponse(mode) => format!(
                "key-response={}",
                match mode {
                    KeyResponse::Stable => "stable",
                    KeyResponse::Extreme => "extreme",
                }
            ),
            MouseChange::MotionSync(on) => on_off("motion-sync", *on),
            MouseChange::AngleTune(angle) => format!("angle-tune={angle}"),
            MouseChange::AlwaysFire(seconds) => format!("always-fire={seconds}"),
            MouseChange::LiftCutoff(index) => format!("lift-off={index}"),
            MouseChange::Debounce(ms) => format!("debounce={ms}"),
            MouseChange::WheelRelease(ms) => format!("wheel-release={ms}"),
            MouseChange::LineCorrection(on) => on_off("line-correction", *on),
            MouseChange::Ripple(on) => on_off("ripple", *on),
            MouseChange::KillMode(on) => on_off("kill-mode", *on),
            MouseChange::ReceiverLed { enabled, .. } => on_off("receiver-led", *enabled),
            MouseChange::Profile(profile) => format!("profile={profile}"),
        }
    }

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

    pub fn get_frame(&self, profile: u8) -> Report {
        match self {
            MouseChange::Dpi(_) => *dpi::query(profile).expect("perfil 0..7").report(),
            MouseChange::Polling(_) => *report_rate::query().report(),
            MouseChange::KeyResponse(_) => *performance::query_byte(Opcode::GetKeyResponse)
                .expect("opcode")
                .report(),
            MouseChange::MotionSync(_) => *sensor::query(Opcode::GetMotionSync)
                .expect("opcode")
                .report(),
            MouseChange::AngleTune(_) => *sensor::query(Opcode::GetAngleTune)
                .expect("opcode")
                .report(),
            MouseChange::AlwaysFire(_) => *performance::query_byte(Opcode::GetDowncount)
                .expect("opcode")
                .report(),
            MouseChange::LiftCutoff(_) => *sensor::query(Opcode::GetLiftCutoff)
                .expect("opcode")
                .report(),
            MouseChange::Debounce(_) => *performance::query_byte(Opcode::GetDebounce)
                .expect("opcode")
                .report(),
            MouseChange::WheelRelease(_) => *performance::query_byte(Opcode::GetWheelReleaseTime)
                .expect("opcode")
                .report(),
            MouseChange::LineCorrection(_) => *sensor::query(Opcode::GetLineCorrection)
                .expect("opcode")
                .report(),
            MouseChange::Ripple(_) => *sensor::query(Opcode::GetRippleControl)
                .expect("opcode")
                .report(),
            MouseChange::KillMode(_) => {
                *sensor::query(Opcode::GetFps20000).expect("opcode").report()
            }
            MouseChange::ReceiverLed { .. } => *receiver_led::get_request().report(),
            MouseChange::Profile(_) => *info::profile_query().report(),
        }
    }

    /// Bytes com significado no frame; o resto é padding do report de 64.
    pub fn used(&self) -> usize {
        match self {
            MouseChange::Dpi(_) => 64,
            MouseChange::ReceiverLed { .. } => 16,
            _ => 8,
        }
    }
}

fn on_off(what: &str, on: bool) -> String {
    format!("{what}={}", if on { "on" } else { "off" })
}

fn number(value: &Value, min: i64, max: i64, what: &str) -> Result<i64, RpcError> {
    let number = match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
    .ok_or_else(|| RpcError::invalid_params(format!("{what} espera um número")))?;
    if number < min || number > max {
        return Err(RpcError::invalid_params(format!(
            "{what} fora de {min}..={max}: {number}"
        )));
    }
    Ok(number)
}

fn boolean(value: &Value, what: &str) -> Result<bool, RpcError> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::Number(number) => Ok(number.as_u64().is_some_and(|value| value != 0)),
        Value::String(text) => match text.to_ascii_lowercase().as_str() {
            "on" | "true" | "1" | "yes" => Ok(true),
            "off" | "false" | "0" | "no" => Ok(false),
            other => Err(RpcError::invalid_params(format!(
                "{what} espera on/off; veio `{other}`"
            ))),
        },
        _ => Err(RpcError::invalid_params(format!(
            "{what} espera booleano ou on/off"
        ))),
    }
}

fn parse_dpi(value: &Value) -> Result<Vec<u16>, RpcError> {
    let values: Vec<u16> = match value {
        Value::String(text) => text
            .split(',')
            .map(|part| {
                part.trim()
                    .parse::<u16>()
                    .map_err(|_| RpcError::invalid_params(format!("dpi inválido: {text}")))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Value::Array(values) => values
            .iter()
            .map(|value| {
                value
                    .as_u64()
                    .filter(|value| *value <= u16::MAX as u64)
                    .map(|value| value as u16)
                    .ok_or_else(|| RpcError::invalid_params("dpi: estágio fora de 0..65535"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(RpcError::invalid_params("dpi espera lista ou \"800,1600\"")),
    };
    if values.is_empty() || values.len() > 8 {
        return Err(RpcError::invalid_params("dpi espera de 1 a 8 estágios"));
    }
    Ok(values)
}

fn parse_rgb(text: &str) -> Result<[u8; 3], RpcError> {
    let cleaned = text.trim().trim_start_matches('#');
    if cleaned.len() != 6 || !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(RpcError::invalid_params(format!(
            "cor RGB inválida: {text}"
        )));
    }
    Ok([
        u8::from_str_radix(&cleaned[0..2], 16).map_err(|_| RpcError::invalid_params("cor"))?,
        u8::from_str_radix(&cleaned[2..4], 16).map_err(|_| RpcError::invalid_params("cor"))?,
        u8::from_str_radix(&cleaned[4..6], 16).map_err(|_| RpcError::invalid_params("cor"))?,
    ])
}

fn parse_receiver_led(value: &Value) -> Result<MouseChange, RpcError> {
    if let Value::Object(object) = value {
        let enabled = object
            .get("enabled")
            .map(|value| boolean(value, "receiver-led.enabled"))
            .transpose()?
            .unwrap_or(true);
        let mode = object
            .get("mode")
            .map(|value| number(value, 0, 5, "receiver-led.mode").map(|v| v as u8))
            .transpose()?;
        let speed = object
            .get("speed")
            .map(|value| number(value, 0, 4, "receiver-led.speed").map(|v| v as u8))
            .transpose()?;
        let brightness = object
            .get("brightness")
            .map(|value| number(value, 0, 4, "receiver-led.brightness").map(|v| v as u8))
            .transpose()?;
        let rgb = object
            .get("rgb")
            .or_else(|| object.get("color"))
            .map(|value| match value {
                Value::String(text) => parse_rgb(text),
                Value::Array(values) if values.len() == 3 => Ok([
                    values[0].as_u64().unwrap_or(0) as u8,
                    values[1].as_u64().unwrap_or(0) as u8,
                    values[2].as_u64().unwrap_or(0) as u8,
                ]),
                _ => Err(RpcError::invalid_params("receiver-led.rgb espera RRGGBB")),
            })
            .transpose()?;
        return Ok(MouseChange::ReceiverLed {
            enabled,
            mode,
            speed,
            brightness,
            rgb,
        });
    }
    let text = value.as_str().ok_or_else(|| {
        RpcError::invalid_params("receiver-led espera off, \"m,s,b,RGB\" ou objeto")
    })?;
    let text = text.trim();
    if text.eq_ignore_ascii_case("off") || text.eq_ignore_ascii_case("desligado") {
        return Ok(MouseChange::ReceiverLed {
            enabled: false,
            mode: None,
            speed: None,
            brightness: None,
            rgb: None,
        });
    }
    if text.eq_ignore_ascii_case("on") || text.eq_ignore_ascii_case("ligado") {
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
        return Err(RpcError::invalid_params(
            "receiver-led espera \"modo,velocidade,brilho,RGB\"",
        ));
    }
    Ok(MouseChange::ReceiverLed {
        enabled: true,
        mode: Some(number(&json!(parts[0]), 0, 5, "receiver-led.mode")? as u8),
        speed: Some(number(&json!(parts[1]), 0, 4, "receiver-led.speed")? as u8),
        brightness: Some(number(&json!(parts[2]), 0, 4, "receiver-led.brightness")? as u8),
        rgb: Some(parse_rgb(parts[3])?),
    })
}

pub fn mouse_parse(set: &Value) -> Result<Vec<MouseChange>, RpcError> {
    let object = set
        .as_object()
        .ok_or_else(|| RpcError::invalid_params("`set` tem de ser um objeto"))?;
    let mut changes = Vec::new();
    for (key, value) in object {
        let normalized = key.replace('_', "-").to_ascii_lowercase();
        let change = match normalized.as_str() {
            "dpi" => MouseChange::Dpi(parse_dpi(value)?),
            "polling" | "polling-rate" => {
                let hz = number(value, 125, 8000, "polling")? as u32;
                MouseChange::Polling(
                    PollingRate::from_hz(hz).ok_or_else(|| {
                        RpcError::invalid_params("polling fora da tabela 125..8000")
                    })?,
                )
            }
            "key-response" | "keyresp" => {
                let text = value
                    .as_str()
                    .map(str::to_ascii_lowercase)
                    .or_else(|| value.as_u64().map(|v| v.to_string()))
                    .ok_or_else(|| {
                        RpcError::invalid_params("key-response espera extreme|stable")
                    })?;
                MouseChange::KeyResponse(match text.as_str() {
                    "extreme" | "1" | "estavel-extremo" => KeyResponse::Extreme,
                    "stable" | "0" | "estavel" => KeyResponse::Stable,
                    other => {
                        return Err(RpcError::invalid_params(format!(
                            "key-response desconhecido: {other}"
                        )))
                    }
                })
            }
            "motion-sync" | "motion" => MouseChange::MotionSync(boolean(value, "motion-sync")?),
            "angle-tune" | "angle" => {
                MouseChange::AngleTune(number(value, -90, 90, "angle-tune")? as i8)
            }
            "always-fire" | "alwaysfire" => {
                MouseChange::AlwaysFire(number(value, 1, 255, "always-fire")? as u8)
            }
            "lift-off" | "lift" => MouseChange::LiftCutoff(number(value, 0, 2, "lift-off")? as u8),
            "debounce" => MouseChange::Debounce(number(value, 1, 255, "debounce")? as u8),
            "wheel-release" | "wheel" => {
                MouseChange::WheelRelease(number(value, 1, 255, "wheel-release")? as u8)
            }
            "line-correction" | "line" => {
                MouseChange::LineCorrection(boolean(value, "line-correction")?)
            }
            "ripple" => MouseChange::Ripple(boolean(value, "ripple")?),
            "kill-mode" | "killmode" => MouseChange::KillMode(boolean(value, "kill-mode")?),
            "receiver-led" | "led" => parse_receiver_led(value)?,
            "profile" => MouseChange::Profile(number(value, 0, 7, "profile")? as u8),
            other => {
                return Err(RpcError::invalid_params(format!(
                    "ajuste de mouse desconhecido `{other}`"
                )))
            }
        };
        changes.push(change);
    }
    if changes.is_empty() {
        return Err(RpcError::invalid_params("`set` vazio: nada a escrever"));
    }
    Ok(changes)
}

// ===================================================================== plano

fn dpi_block(values: &[u16], before: &DpiBlock) -> DpiBlock {
    let mut block = *before;
    let count = values.len() as u8;
    let mut slots = [DpiSlot::default(); 8];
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

pub struct MousePlan {
    pub profile: u8,
    pub range: DpiRange,
    pub changes: Vec<MouseChange>,
    pub frames: Vec<Report>,
}

pub fn mouse_plan(
    profile: u8,
    range: DpiRange,
    set: &Value,
) -> Result<(Value, MousePlan), RpcError> {
    if profile > 7 {
        return Err(RpcError::invalid_params("perfil fora de 0..7"));
    }
    let changes = mouse_parse(set)?;
    let mut frames = Vec::new();
    let mut steps = Vec::new();
    for change in &changes {
        let get = change.get_frame(profile);
        let frame = build_frame(change, profile, range, None)?;
        frames.push(frame);
        steps.push(json!({
            "setting": change.label(),
            "command": change.set_command(),
            "get_command": change.get_command(),
            "get_frame": head_hex(&get),
            "frame": hex(&frame[..change.used()]),
            "write_opcode": format!("{:#04x}", frame[0]),
        }));
    }
    let plan = json!({
        "kind": "mouse",
        "dpi_profile": profile,
        "writes": changes.len(),
        "steps": steps,
        "opcodes": {
            "write": changes.iter().map(|change| format!("{:#04x}", change.set_command_opcode())).collect::<Vec<_>>(),
            "verify": changes.iter().map(|change| format!("{:#04x}", change.get_frame(profile)[0])).collect::<Vec<_>>(),
        },
        "dpi_range": { "min": range.min, "max": range.max, "step": range.step },
    });
    Ok((
        plan,
        MousePlan {
            profile,
            range,
            changes,
            frames,
        },
    ))
}

impl MouseChange {
    fn set_command_opcode(&self) -> u8 {
        match self {
            MouseChange::Dpi(_) => Opcode::SetSensorDpi.wire(),
            MouseChange::Polling(_) => Opcode::SetPollingRate.wire(),
            MouseChange::KeyResponse(_) => Opcode::SetKeyResponse.wire(),
            MouseChange::MotionSync(_) => Opcode::SetMotionSync.wire(),
            MouseChange::AngleTune(_) => Opcode::SetAngleTune.wire(),
            MouseChange::AlwaysFire(_) => Opcode::SetDowncount.wire(),
            MouseChange::LiftCutoff(_) => Opcode::SetLiftCutoff.wire(),
            MouseChange::Debounce(_) => Opcode::SetDebounce.wire(),
            MouseChange::WheelRelease(_) => Opcode::SetWheelReleaseTime.wire(),
            MouseChange::LineCorrection(_) => Opcode::SetLineCorrection.wire(),
            MouseChange::Ripple(_) => Opcode::SetRippleControl.wire(),
            MouseChange::KillMode(_) => Opcode::SetFps20000.wire(),
            MouseChange::ReceiverLed { .. } => Opcode::SetReceiverLed.wire(),
            MouseChange::Profile(_) => Opcode::SetProfile.wire(),
        }
    }
}

/// O frame de escrita. `before` é usado pelo DPI (preserva a cor) e pelo LED
/// do receptor (preserva os campos omitidos); no plano, sem placa, ele é `None`
/// e o corpo sai com zero — o plano diz isso.
fn build_frame(
    change: &MouseChange,
    profile: u8,
    range: DpiRange,
    before: Option<&DpiBlock>,
) -> Result<Report, RpcError> {
    let frame = match change {
        MouseChange::Dpi(values) => {
            let fallback = DpiBlock::default();
            let before_block = before.copied().unwrap_or(fallback);
            dpi::set(profile, &dpi_block(values, &before_block), Some(&range)).map_err(codec)?
        }
        MouseChange::Polling(rate) => report_rate::set(*rate, RatePolicy::EightK).map_err(codec)?,
        MouseChange::KeyResponse(mode) => performance::set_key_response(*mode).map_err(codec)?,
        MouseChange::MotionSync(on) => {
            sensor::set_motion_sync(Some(&SensorProfile::DEFAULT), *on).map_err(codec)?
        }
        MouseChange::AngleTune(angle) => sensor::set_angle_tune(*angle).map_err(codec)?,
        MouseChange::AlwaysFire(seconds) => {
            performance::set_always_fire_seconds(*seconds).map_err(codec)?
        }
        MouseChange::LiftCutoff(index) => {
            sensor::set_lift_cutoff(&SensorProfile::DEFAULT, *index).map_err(codec)?
        }
        MouseChange::Debounce(ms) => performance::set_debounce(*ms).map_err(codec)?,
        MouseChange::WheelRelease(ms) => performance::set_wheel_release(*ms).map_err(codec)?,
        MouseChange::LineCorrection(on) => {
            sensor::set_line_correction(Some(&SensorProfile::DEFAULT), *on).map_err(codec)?
        }
        MouseChange::Ripple(on) => {
            sensor::set_ripple_control(Some(&SensorProfile::DEFAULT), *on).map_err(codec)?
        }
        MouseChange::KillMode(on) => sensor::set_kill_mode(*on).map_err(codec)?,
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
        .encode()
        .map_err(codec)?,
        MouseChange::Profile(profile) => info::set_profile(*profile).map_err(codec)?,
    };
    Ok(*frame.report())
}

// ================================================================ execução

/// Uma mudança por vez: antes (tolerante), escrita, leitura estrita + comparação.
pub fn mouse_apply(wire: &mut dyn Wire, plan: &MousePlan) -> Result<Value, RpcError> {
    let mut results = Vec::new();
    let mut dpi_before: Option<DpiBlock> = None;
    let mut led_before: Option<ReceiverLed> = None;

    for (change, planned) in plan.changes.iter().zip(&plan.frames) {
        let (before, frame) = match change {
            MouseChange::Dpi(_) => {
                let before = match get_dpi(wire, plan.profile) {
                    Ok(block) => Some(block),
                    Err(error) if is_unsupported(&error) => None,
                    Err(error) => return Err(error),
                };
                let frame = build_frame(change, plan.profile, plan.range, before.as_ref())?;
                (before.map(|block| dpi_json(&block)), frame)
            }
            MouseChange::ReceiverLed {
                enabled,
                mode,
                speed,
                brightness,
                rgb,
            } => {
                let before = match get_led(wire) {
                    Ok(led) => Some(led),
                    Err(error) if is_unsupported(&error) => None,
                    Err(error) => return Err(error),
                };
                let (frame, before_json) = match before {
                    Some(led) => {
                        let frame = ReceiverLed {
                            enabled: *enabled,
                            mode: mode.unwrap_or(led.mode),
                            speed: speed.unwrap_or(led.speed),
                            brightness: brightness.unwrap_or(led.brightness),
                            option: led.option,
                            rgb: rgb.unwrap_or(led.rgb),
                        }
                        .encode()
                        .map_err(codec)?
                        .into_report();
                        (frame, Some(led_json(&led)))
                    }
                    None => (*planned, None),
                };
                (before_json, frame)
            }
            _ => {
                let before = read_change(wire, change, plan.profile).ok();
                (before, *planned)
            }
        };

        let frame_hex = hex(&frame[..change.used()]);
        wire.send(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
        if matches!(change, MouseChange::Dpi(_)) {
            dpi_before = get_dpi(wire, plan.profile).ok();
        }
        if matches!(change, MouseChange::ReceiverLed { .. }) {
            led_before = get_led(wire).ok();
        }
        let after = read_change(wire, change, plan.profile)?;
        if !after_matches(change, &after, dpi_before, led_before) {
            return Err(RpcError::verification_failed(
                "mouse.apply",
                format!("{} = {}", change.label(), target_json(change)),
                format!("{} = {after}", change.label()),
                json!({ "frame": frame_hex, "before": before, "read_back": after }),
            ));
        }
        results.push(json!({
            "setting": change.label(),
            "command": change.set_command(),
            "before": before,
            "after": after,
            "frame": frame_hex,
            "verified": true,
        }));
        crate::wire::sleep_ms(READ_SETTLE_MS);
    }

    Ok(json!({
        "applied": true,
        "dpi_profile": plan.profile,
        "writes": plan.changes.len(),
        "results": results,
        // A leitura de volta completa, como o `lighting.apply` devolve o estado.
        "state": mouse_read(wire, Some(plan.profile))?,
    }))
}

fn read_change(wire: &mut dyn Wire, change: &MouseChange, profile: u8) -> Result<Value, RpcError> {
    Ok(match change {
        MouseChange::Dpi(_) => dpi_json(&get_dpi(wire, profile)?),
        MouseChange::Polling(_) => json!(get_polling(wire)?.hz()),
        MouseChange::KeyResponse(_) => json!(match KeyResponse::from_byte(get_byte(
            wire,
            Opcode::GetKeyResponse,
            "GET_KEY_RESPONSE"
        )?) {
            KeyResponse::Extreme => "extreme",
            KeyResponse::Stable => "stable",
        }),
        MouseChange::MotionSync(_) => {
            json!(get_bool(wire, Opcode::GetMotionSync, "GET_MOTION_SYNC")?)
        }
        MouseChange::AngleTune(_) => json!(get_angle(wire)?),
        MouseChange::AlwaysFire(_) => {
            json!(get_byte(wire, Opcode::GetDowncount, "GET_DOWNCOUNT")?)
        }
        MouseChange::LiftCutoff(_) => json!(get_lift(wire)?),
        MouseChange::Debounce(_) => json!(get_byte(wire, Opcode::GetDebounce, "GET_DEBOUNCE")?),
        MouseChange::WheelRelease(_) => json!(get_byte(
            wire,
            Opcode::GetWheelReleaseTime,
            "GET_WHEEL_RELEASE_TIME"
        )?),
        MouseChange::LineCorrection(_) => {
            json!(get_bool(
                wire,
                Opcode::GetLineCorrection,
                "GET_LINE_CORRECTION"
            )?)
        }
        MouseChange::Ripple(_) => {
            json!(get_bool(
                wire,
                Opcode::GetRippleControl,
                "GET_RIPPLE_CONTROL"
            )?)
        }
        MouseChange::KillMode(_) => {
            json!(get_bool(wire, Opcode::GetFps20000, "GET_FPS_20000")?)
        }
        MouseChange::ReceiverLed { .. } => led_json(&get_led(wire)?),
        MouseChange::Profile(_) => json!(get_profile(wire)?),
    })
}

fn target_json(change: &MouseChange) -> Value {
    match change {
        MouseChange::Dpi(values) => json!(values),
        MouseChange::Polling(rate) => json!(rate.hz()),
        MouseChange::KeyResponse(mode) => json!(match mode {
            KeyResponse::Extreme => "extreme",
            KeyResponse::Stable => "stable",
        }),
        MouseChange::MotionSync(on) => json!(on),
        MouseChange::AngleTune(angle) => json!(angle),
        MouseChange::AlwaysFire(seconds) => json!(seconds),
        MouseChange::LiftCutoff(index) => json!(index),
        MouseChange::Debounce(ms) => json!(ms),
        MouseChange::WheelRelease(ms) => json!(ms),
        MouseChange::LineCorrection(on) => json!(on),
        MouseChange::Ripple(on) => json!(on),
        MouseChange::KillMode(on) => json!(on),
        MouseChange::ReceiverLed { enabled, .. } => json!(enabled),
        MouseChange::Profile(profile) => json!(profile),
    }
}

fn after_matches(
    change: &MouseChange,
    after: &Value,
    dpi_before: Option<DpiBlock>,
    led_before: Option<ReceiverLed>,
) -> bool {
    match change {
        MouseChange::Dpi(values) => {
            let Some(block) = dpi_before else {
                return false;
            };
            block.count as usize == values.len()
                && values.iter().enumerate().all(|(index, value)| {
                    block.slots[index].x == *value && block.slots[index].y == *value
                })
        }
        MouseChange::Polling(rate) => after.as_u64() == Some(u64::from(rate.hz())),
        MouseChange::KeyResponse(mode) => {
            after.as_str()
                == Some(match mode {
                    KeyResponse::Extreme => "extreme",
                    KeyResponse::Stable => "stable",
                })
        }
        MouseChange::MotionSync(on) => after.as_bool() == Some(*on),
        MouseChange::AngleTune(angle) => after.as_i64() == Some(i64::from(*angle)),
        MouseChange::AlwaysFire(seconds) => after.as_u64() == Some(u64::from(*seconds)),
        MouseChange::LiftCutoff(index) => after.as_u64() == Some(u64::from(*index)),
        MouseChange::Debounce(ms) => after.as_u64() == Some(u64::from(*ms)),
        MouseChange::WheelRelease(ms) => after.as_u64() == Some(u64::from(*ms)),
        MouseChange::LineCorrection(on) => after.as_bool() == Some(*on),
        MouseChange::Ripple(on) => after.as_bool() == Some(*on),
        MouseChange::KillMode(on) => after.as_bool() == Some(*on),
        MouseChange::ReceiverLed {
            enabled,
            mode,
            speed,
            brightness,
            rgb,
        } => {
            let Some(led) = led_before else { return false };
            after["enabled"].as_bool() == Some(*enabled)
                && mode.is_none_or(|value| led.mode == value)
                && speed.is_none_or(|value| led.speed == value)
                && brightness.is_none_or(|value| led.brightness == value)
                && rgb.is_none_or(|value| led.rgb == value)
        }
        MouseChange::Profile(profile) => after.as_u64() == Some(u64::from(*profile)),
    }
}

/// `dpi_max`/`dpi_step` do modelo (Click 12000/50 é o padrão).
pub fn dpi_range(params: &Value) -> Result<DpiRange, RpcError> {
    let max = params
        .get("dpi_max")
        .or_else(|| params.get("dpi-max"))
        .and_then(Value::as_u64)
        .map(|value| value.min(u16::MAX as u64) as u16)
        .unwrap_or(DpiRange::CH585_CLICK.max);
    let step = params
        .get("dpi_step")
        .or_else(|| params.get("dpi-step"))
        .and_then(Value::as_u64)
        .map(|value| value.min(u16::MAX as u64) as u16)
        .unwrap_or(DpiRange::CH585_CLICK.step);
    Ok(DpiRange {
        min: DpiRange::CH585_CLICK.min,
        max,
        step,
    })
}
