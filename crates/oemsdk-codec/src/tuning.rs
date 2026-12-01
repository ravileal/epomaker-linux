//! Ajustes de sensor e de desempenho: debounce, sleep, always-fire, LOD,
//! motion sync, ripple, correção de ângulo, 20 kfps, modo LP/HP e angle tune.
//!
//! Cada um é 1 byte (com espelho na escrita) no registrador correspondente de
//! [`crate::regs`], lido e gravado pelos protocolos `nex-performance-v1`
//! (`:78238`), `nex-sensor-v1` (`:78380`) e `nex-pointer-v1` (`:77990`).
//!
//! A unidade de tempo é 10 s (`var Vj = 10` — `:78235`): o vendor divide os
//! segundos por 10 antes de gravar (`Math.floor(e / Vj)`, `:78344`).

use crate::error::Error;

/// Segundos por unidade do byte de sleep / always-fire (`Vj = 10`, `:78235`).
pub const TIME_UNIT: u32 = 10;

/// Maior valor de tempo representável: 255 × 10 s
/// (`alwaysFire seconds ${e} exceeds max (2550s)`, `:78333`).
pub const TIME_MAX_SECONDS: u32 = 255 * TIME_UNIT;

/// Modo do sensor (`SensorMode must be 0 (LP) or 1 (HP)` — `:78489`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorMode {
    /// 0 — low power.
    Lp,
    /// 1 — high performance.
    Hp,
}

impl SensorMode {
    /// Byte do registrador.
    pub fn as_u8(self) -> u8 {
        match self {
            SensorMode::Lp => 0,
            SensorMode::Hp => 1,
        }
    }

    /// Byte → modo, recusando qualquer coisa fora de 0/1.
    pub fn from_u8(byte: u8) -> Result<SensorMode, Error> {
        match byte {
            0 => Ok(SensorMode::Lp),
            1 => Ok(SensorMode::Hp),
            other => Err(Error::SensorMode(other)),
        }
    }

    /// Rótulo que o vendor mostra (`e === 1 ? 'HP' : 'LP'`).
    pub fn label(self) -> &'static str {
        match self {
            SensorMode::Lp => "LP",
            SensorMode::Hp => "HP",
        }
    }
}

/// Segundos → byte de sleep/always-fire, arredondando para baixo como o vendor.
pub fn seconds_to_byte(seconds: u32) -> Result<u8, Error> {
    let units = seconds / TIME_UNIT;
    if units > 255 {
        return Err(Error::Level {
            field: "seconds",
            value: 255,
            min: 0,
            max: 255,
        });
    }
    Ok(units as u8)
}

/// Byte → segundos.
pub fn byte_to_seconds(byte: u8) -> u32 {
    byte as u32 * TIME_UNIT
}

/// Byte booleano: 1 ligado, 0 desligado.
pub fn bool_byte(enabled: bool) -> u8 {
    if enabled {
        1
    } else {
        0
    }
}

/// O vendor trata qualquer byte diferente de 1 como "desligado"
/// (`enabled: e === 1` / `t !== 0` nos leitores de `nex-sensor-v1`).
pub fn byte_to_bool(byte: u8) -> bool {
    byte == 1
}

/// Ângulo assinado do angle tune: o byte é complemento de dois
/// (`function Wj(e) { return e >= 128 ? e - 256 : e }` — `:78530`).
pub fn angle_from_byte(byte: u8) -> i8 {
    byte as i8
}

/// Ângulo → byte (mesma faixa −128..=127).
pub fn angle_to_byte(angle: i8) -> u8 {
    angle as u8
}

/// LOD só é validado como byte (`0..255`) — `setLiftCutoff`, `:78404`. A UI
/// oferece três valores (0,7 mm = 3, 1 mm = 1, 2 mm = 2) em
/// `liftCutoffOptions` (`:77489`).
pub fn lod_byte(mm_value: u8) -> Result<u8, Error> {
    match mm_value {
        1..=3 => Ok(mm_value),
        other => Err(Error::Level {
            field: "lod",
            value: other,
            min: 1,
            max: 3,
        }),
    }
}

/// Debounce em ms, limitado ao byte do registrador
/// (`debounceMs must be 0..255` — `:78255`). A UI do Nex Pro oferece 0..=15
/// (`debounceRange`, `:77463`).
pub fn debounce_byte(ms: u8) -> u8 {
    ms
}
