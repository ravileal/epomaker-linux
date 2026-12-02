//! Ajustes de sensor e de desempenho: debounce, sleep, always-fire, LOD,
//! motion sync, ripple, correção de ângulo, 20 kfps, modo LP/HP e angle tune.
//!
//! Cada um é 1 byte (com espelho na escrita) no registrador correspondente de
//! [`crate::regs`], lido e gravado pelos protocolos `nex-performance-v1`
//! (`:78238`), `nex-sensor-v1` (`:78380`) e `nex-pointer-v1` (`:77990`).
//!
//! A unidade de tempo é 10 s (`var Vj = 10` — `:78235`): o vendor divide os
//! segundos por 10 antes de gravar (`Math.floor(e / Vj)`, `:78344`).

use crate::dpi::SensorCapabilities;
use crate::error::Error;

/// Segundos por unidade do byte de sleep / always-fire (`Vj = 10`, `:78235`).
pub const TIME_UNIT: u32 = 10;

/// Maior valor de tempo representável: 255 × 10 s
/// (`alwaysFire seconds ${e} exceeds max (2550s)`, `:78333`).
pub const TIME_MAX_SECONDS: u32 = 255 * TIME_UNIT;

/// Modo do sensor (`SensorMode must be 0 (LP) or 1 (HP)` — `:78489`).
///
/// Só existem dois bytes. O terceiro rótulo da UI, **Corded**, não é um valor
/// gravado: o texto do fornecedor diz que ele é forçado quando o cabo está
/// ligado, quando o 20K FPS está ligado ou quando o polling wireless é ≥ 2000 Hz
/// (`sensorModeHelp`, `re/vendor/bundle.pretty.js:4890-4894`) — é estado
/// derivado, não comando.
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

/// LOD é o **índice** na tabela `liftCutoffLevels` do sensor — não o mm e não
/// um valor de 1..=3.
///
/// O `setLiftCutoff` do Nex valida só `0..=255` (`:78404`), e quem monta as
/// opções é a UI, a partir do sensor: `liftCutoffLevels.map((mm, value) =>
/// ({mm, value}))` (`re/vendor/bundle.pretty.js:48784-48790`). No PAW3395 a
/// tabela é `[1, 2]` (`:48654`), então índice 0 = 1 mm e 1 = 2 mm; no PAW3950,
/// `[0.7, 1, 2]` (`:48686`), índice 0 = 0,7 mm. Sensor sem LOD
/// (`liftCutoffLevels: null` — PAW3311 `:48638`, S205 `:48702`) não aceita
/// índice nenhum.
///
/// A faixa é 0..=2 porque é o maior `liftCutoffLevels` que o vendor declara
/// (PAW3399, `:48670`).
pub fn lod_byte(index: u8) -> Result<u8, Error> {
    if index > 2 {
        return Err(Error::Level {
            field: "lod",
            value: index,
            min: 0,
            max: 2,
        });
    }
    Ok(index)
}

/// Índice do LOD a partir do mm, usando a tabela do sensor.
pub fn lod_index(capabilities: &SensorCapabilities, mm: f32) -> Result<u8, Error> {
    if capabilities.lift_levels.is_empty() {
        return Err(Error::NotSupported(
            "sensor sem LOD: liftCutoffLevels é null em nC (bundle.pretty.js:48638, :48702)",
        ));
    }
    capabilities
        .lift_levels
        .iter()
        .position(|level| (*level - mm).abs() < f32::EPSILON)
        .map(|i| i as u8)
        .ok_or(Error::Level {
            field: "lod",
            value: mm.round() as u8,
            min: capabilities.lift_levels[0] as u8,
            max: capabilities.lift_levels[capabilities.lift_levels.len() - 1] as u8,
        })
}

/// mm de um índice de LOD do sensor.
pub fn lod_mm(capabilities: &SensorCapabilities, index: u8) -> Result<f32, Error> {
    capabilities
        .lift_levels
        .get(index as usize)
        .copied()
        .ok_or(Error::Level {
            field: "lod",
            value: index,
            min: 0,
            max: capabilities.lift_levels.len().saturating_sub(1) as u8,
        })
}

/// Maior ângulo aceito pelo `setAngleTune` das duas famílias.
///
/// O Nex grava o byte e a UI limita por `angleTuneRange` (−90..=90 no EM5 PRO,
/// `:73761-73764`); a camada CH585 converte para assinado e recusa
/// `|ângulo| > 90` (`:76217`).
pub const ANGLE_MAX_DEGREES: i8 = 90;

/// Ângulo → byte validado. O byte é complemento de dois (`Wj`, `:78530`).
pub fn angle_to_byte_checked(angle: i8) -> Result<u8, Error> {
    if angle < -ANGLE_MAX_DEGREES || angle > ANGLE_MAX_DEGREES {
        return Err(Error::Level {
            field: "angle",
            value: angle as u8,
            min: 0,
            max: ANGLE_MAX_DEGREES as u8,
        });
    }
    Ok(angle as u8)
}

/// Debounce em ms, limitado ao byte do registrador
/// (`debounceMs must be 0..255` — `:78255`). A UI do Nex Pro oferece 0..=15
/// (`debounceRange`, `:77463`).
pub fn debounce_byte(ms: u8) -> u8 {
    ms
}
