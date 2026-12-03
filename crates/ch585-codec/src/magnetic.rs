//! O bloco magnético/háptico do mouse CH585 — a área que o app v4 chama de
//! `CommonMsNRF54L` (`re/vendor/app_v4/resources/app/dist/js/82819faf.js`).
//!
//! São dois grupos no mesmo arquivo de 64 bytes:
//!
//! | opcode | direção | frame | evidência |
//! |---|---|---|---|
//! | `0x40` | SET | `[0x40, valor]` | `82819faf.js@1815` (`set磁轴顶部校准`) |
//! | `0x41` | SET | `[0x41, valor]` | `82819faf.js@2150` (`set磁轴底部校准`) |
//! | `0x42` | SET | `[0x42, 1, v]` / `[0x42, 3, v]` / ambos | `82819faf.js@2598` |
//! | `0x43` | SET | mesmo leiaute do `0x42` | `82819faf.js@2848` |
//! | `0x44` | SET | mesmo leiaute, intervalo do rapid trigger | `82819faf.js@3370` |
//! | `0x45` | SET | mesmo leiaute, liga/desliga | `82819faf.js@3769` |
//! | `0x46` | SET | `[0x46]` e corpo zerado | `82819faf.js@4025` |
//! | `0x47` | SET | `[0x47, 1|0]` | `82819faf.js@4168` |
//! | `0x48` | SET | mesmo leiaute, motor háptico | `82819faf.js@4418` |
//! | `0x6E` | SET | `[0x6E, 0xAA, 0x55, bt, 24g]` (!) | `82819faf.js@1678` |
//! | `0xC0` | GET | `[0xC0]` | `82819faf.js@1910` |
//! | `0xC1` | GET | `[0xC1]` | `82819faf.js@2245` |
//! | `0xC2` | GET | `[0xC2]` | `82819faf.js@2943` |
//! | `0xC3` | GET | `[0xC3]` | `82819faf.js@3066` |
//! | `0xC4` | GET | `[0xC4]` | `82819faf.js@3467` |
//! | `0xC5` | GET | `[0xC5]` | `82819faf.js@3864` |
//! | `0xC8` | GET | `[0xC8]` | `82819faf.js@4513` |
//!
//! (!) O `0x6E` é o único frame desta crate que **não** começa com opcode +
//! argumento: são quatro bytes fixos (`0x6E 0xAA 0x55`) e mais dois flags. O
//! nome do vendor é `Set_设置清除绑定信息` = "limpar informação de vinculação",
//! mas o mesmo método (`setENABLE`) só **liga/desliga** BT e 24G; o chunk não
//! mostra um comando separado de apagar vínculo. O builder reproduz o frame
//! real e não inventa a semântica que falta — ver [`clear_binding`].
//!
//! Os bytes 5/6 do `0xC0`/`0xC1` são `0xAA` quando o lado está calibrado
//! (`t[5]===170`, `t[6]===170`). O ADC é lido como `t[2]<<8|t[1]`, isto é
//! **u16 little-endian**.
//!
//! Nenhum destes frames foi enviado a uma placa: o status de todos é
//! `IMPLEMENTADO NÃO TESTADO`.

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};

/// Lado do mouse que o comando endereça.
///
/// O vendor usa 1 para a esquerda e 3 para a direita (`case "left"`,
/// `case "right"`, `case "alt"` em `82819faf.js@2598`). `Both` não é um
/// seletor: são os dois pares `[1, v, 3, v]` no mesmo frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// Botão esquerdo — seletor `1`, valor no byte 2.
    Left,
    /// Botão direito — seletor `3`, valor no byte 4.
    Right,
    /// Os dois lados no mesmo frame (`case "alt"`).
    Both,
}

impl Side {
    /// Pares `(índice do seletor, índice do valor)` no frame, contando o
    /// opcode como índice 0. Os dois lados usam seletor **1**; muda só a
    /// posição: esquerda em 1/2, direita em 3/4 (`82819faf.js@2598`).
    pub fn pairs(self) -> &'static [(u8, u8)] {
        match self {
            Side::Left => &[(1, 2)],
            Side::Right => &[(3, 4)],
            Side::Both => &[(1, 2), (3, 4)],
        }
    }
}

fn side_frame(op: u8, side: Side, value: u8) -> Result<Frame, Error> {
    let mut header = [0u8; 4];
    let mut len = 0;
    for (selector_at, value_at) in side.pairs() {
        header[*selector_at as usize - 1] = 1;
        header[*value_at as usize - 1] = value;
        len = *value_at as usize;
    }
    Frame::with_raw_opcode(op, &header[..len], &[])
}

/// `SET_MAG_AXIS_TOP_CAL` (`0x40`): `[0x40, valor]` — `82819faf.js@1815`.
///
/// O valor é o byte que a UI manda; o chunk não documenta a unidade. O tipo é
/// `u8` porque o fio é um byte — qualquer "faixa" além disso seria invenção.
pub fn set_top_calibration(value: u8) -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x40, &[value], &[])
}

/// `SET_MAG_AXIS_BOTTOM_CAL` (`0x41`): `[0x41, valor]` — `82819faf.js@2150`.
pub fn set_bottom_calibration(value: u8) -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x41, &[value], &[])
}

/// `SET_RELEASE_TRAVEL` (`0x42`): nível de liberação por lado —
/// `82819faf.js@2598` (`set释放行程档位`).
pub fn set_release_travel(side: Side, level: u8) -> Result<Frame, Error> {
    side_frame(0x42, side, level)
}

/// `SET_PRESS_TRAVEL` (`0x43`): nível de pressionamento por lado —
/// `82819faf.js@2848` (`set按下行程档位`).
pub fn set_press_travel(side: Side, level: u8) -> Result<Frame, Error> {
    side_frame(0x43, side, level)
}

/// `SET_RT_INTERVAL` (`0x44`): intervalo do rapid trigger por lado —
/// `82819faf.js@3370` (`set快速触发行程间隔`).
pub fn set_rt_interval(side: Side, interval: u8) -> Result<Frame, Error> {
    side_frame(0x44, side, interval)
}

/// `SET_RT_ENABLE` (`0x45`): liga/desliga o rapid trigger por lado —
/// `82819faf.js@3769` (`set快速触发使能`). O valor é 1 ou 0.
pub fn set_rt_enable(side: Side, enabled: bool) -> Result<Frame, Error> {
    side_frame(0x45, side, u8::from(enabled))
}

/// `SET_KEY_TRAVEL` (`0x46`): frame de 64 bytes só com o opcode.
///
/// O vendor chama o método de `set获取按键行程` ("obter curso da tecla") mas ele
/// **escreve** `e[0]=70` e não põe nenhum argumento (`82819faf.js@4025`); os
/// dois parâmetros da assinatura são ignorados. O propósito do frame (pedido de
/// stream? gatilho de leitura?) não está estabelecido, por isso o builder só
/// reproduz os bytes e não promete uma resposta.
pub fn set_key_travel() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x46, &[], &[])
}

/// `SET_LEVEL_AUTO_REPORT` (`0x47`): `[0x47, 1|0]` — `82819faf.js@4168`
/// (`set档位变化自动上传`).
pub fn set_level_auto_report(enabled: bool) -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x47, &[u8::from(enabled)], &[])
}

/// `SET_HAPTIC_STRENGTH` (`0x48`): intensidade do motor por lado —
/// `82819faf.js@4418` (`set马达震动强度`).
pub fn set_haptic_strength(side: Side, strength: u8) -> Result<Frame, Error> {
    side_frame(0x48, side, strength)
}

/// `SET_CLEAR_BINDING` (`0x6E`): `[0x6E, 0xAA, 0x55, bt, 24g]` —
/// `82819faf.js@1678` (`setENABLE`, `Set_设置清除绑定信息 = 110`).
///
/// O vendor põe `t.ENABLE_BT ?? 0` e `t.ENABLE_24G ?? 0`: os dois bytes são
/// presença (1/0) dos modos, não "apagar". O builder exige os dois bools
/// explicitamente para não repetir o erro de mandar zero por omissão.
///
/// **Exceção ao cabeçalho reservado**: o `0x6E` escreve o byte 4
/// (`ENABLE_24G`), então `Frame::has_zero_reserved_header()` é `false` neste
/// frame. É o único comando desta onda que toca 4..=6; os outros mantêm zero.
pub fn clear_binding(enable_bt: bool, enable_24g: bool) -> Result<Frame, Error> {
    Frame::with_raw_opcode(
        0x6E,
        &[0xAA, 0x55, u8::from(enable_bt), u8::from(enable_24g)],
        &[],
    )
}

/// `GET_MAG_AXIS_TOP_CAL` (`0xC0`): `[0xC0]` — `82819faf.js@1910`.
pub fn get_top_calibration() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC0, &[], &[])
}

/// `GET_MAG_AXIS_BOTTOM_CAL` (`0xC1`): `[0xC1]` — `82819faf.js@2245`.
pub fn get_bottom_calibration() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC1, &[], &[])
}

/// `GET_RELEASE_TRAVEL` (`0xC2`): `[0xC2]` — `82819faf.js@2943`.
pub fn get_release_travel() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC2, &[], &[])
}

/// `GET_PRESS_TRAVEL` (`0xC3`): `[0xC3]` — `82819faf.js@3066`.
pub fn get_press_travel() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC3, &[], &[])
}

/// `GET_RT_INTERVAL` (`0xC4`): `[0xC4]` — `82819faf.js@3467`.
pub fn get_rt_interval() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC4, &[], &[])
}

/// `GET_RT_ENABLE` (`0xC5`): `[0xC5]` — `82819faf.js@3864`.
pub fn get_rt_enable() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC5, &[], &[])
}

/// `GET_HAPTIC_STRENGTH` (`0xC8`): `[0xC8]` — `82819faf.js@4513`.
pub fn get_haptic_strength() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC8, &[], &[])
}

/// Leitura do ADC de topo/base (`0xC0`/`0xC1`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AxisCalibration {
    /// ADC do lado esquerdo, u16 little-endian (`t[2]<<8|t[1]`).
    pub left_adc: u16,
    /// ADC do lado direito, u16 little-endian (`t[4]<<8|t[3]`).
    pub right_adc: u16,
    /// `t[5] == 0xAA` — o vendor chama de "calibrado".
    pub left_calibrated: bool,
    /// `t[6] == 0xAA`.
    pub right_calibrated: bool,
}

/// Decodifica a resposta de `0xC0`/`0xC1`.
///
/// `opcode` é 0xC0 ou 0xC1; o eco é exigido (o vendor não confere, mas um
/// frame de outra origem com os mesmos bytes seria aceito como calibração).
pub fn parse_axis_calibration(opcode: u8, report: &Report) -> Result<AxisCalibration, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode_raw(opcode)?;
    Ok(AxisCalibration {
        left_adc: u16::from_le_bytes([report[1], report[2]]),
        right_adc: u16::from_le_bytes([report[3], report[4]]),
        left_calibrated: report[5] == 0xAA,
        right_calibrated: report[6] == 0xAA,
    })
}

/// Os dois lados de uma leitura de curso/intervalo/intensidade.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    /// Byte 1 da resposta.
    pub left: u8,
    /// Byte 2 da resposta.
    pub right: u8,
}

/// Decodifica `0xC2`/`0xC3`/`0xC4`/`0xC5`/`0xC8`.
///
/// `floor` reproduz o `Math.max(t[n], 1)` que o vendor aplica em `0xC3`
/// (pressionamento) e `0xC4` (intervalo do rapid trigger); passe `0` nos
/// outros três, onde o chunk lê o byte cru (`82819faf.js@2943`, `@3066`,
/// `@3467`, `@3864`, `@4513`).
pub fn parse_sides(opcode: u8, report: &Report, floor: u8) -> Result<Sides, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode_raw(opcode)?;
    Ok(Sides {
        left: report[1].max(floor),
        right: report[2].max(floor),
    })
}
