//! DPI: tabela de sensores do vendor e o slot de 4 bytes.
//!
//! ## Tabela de sensores
//!
//! `const Nj = {…}` — `re/vendor/bundle.pretty.js:77736`. O Nex Pro usa
//! `sensorType: 'PAW3395'` (`:77453`), resolvido por `Pj`
//! (`:77861`), que aceita o nome com ou sem o prefixo `PAW`/`PMW`.
//!
//! ## Slot de DPI
//!
//! Quatro bytes por slot em `QA.DpiValueBase + i * 4` (`:76688`), no formato de
//! `Fj.encodeSlotXY` / `Fj.decodeSlot` (`:77864`):
//!
//! ```text
//! byte 0: xLo      (valor codificado de X, 8 bits baixos)
//! byte 1: yLo      (valor codificado de Y, 8 bits baixos)
//! byte 2: ex       [xEx:2][xHi:2][yEx:2][yHi:2]
//! byte 3: crc      85 - xLo - yLo - ex
//! ```
//!
//! O valor codificado vira DPI por `(val + 1) * passo_da_primeira_faixa`, com
//! fator 2 para cada bit de escala ligado em `ex` — `eepromValueToDpi`
//! (`:77922`). `ex` é o `DPIex` da faixa do sensor (`:77933`).
//!
//! ## Cor do slot
//!
//! Quatro bytes em `QA.DpiColorBase + i * 4`: `[r, g, b, 85 - r - g - b]`
//! (`writeSlot`, `:78214`).

use crate::error::Error;
use crate::frame::struct_crc;

/// Bytes of one PAW3955 DPI stage.
///
/// `compx-tray docs/protocol.md:75` — "`[x_lo, x_hi, y_lo, y_hi, flags, crc]`";
/// `azaek/hrtz docs/PROTOCOL.md:159` — "6-byte stages at 0x1B00 + 6i".
pub const PAW3955_STAGE_BYTES: usize = 6;

/// EEPROM address of stage 0.
///
/// `compx-tray docs/protocol.md:55` — "0x1B00 + 6·i"; the same `QA` map the
/// vendor bundle uses for the classic slot (`re/vendor/bundle.pretty.js:76688`).
pub const PAW3955_STAGE_BASE: u16 = 0x1B00;

/// Number of PAW3955 stages, one per DPI slot.
///
/// `azaek/hrtz docs/PROTOCOL.md:159` — "8 of them".
pub const PAW3955_STAGES: u8 = 8;

/// Flags bit 0: the X value is stored halved.
///
/// `compx-tray docs/protocol.md:75` — "with flag `0x01` (X) / `0x10` (Y)".
pub const PAW3955_FLAG_X_DOUBLE: u8 = 0x01;

/// Flags bit 4: the Y value is stored halved.
pub const PAW3955_FLAG_Y_DOUBLE: u8 = 0x10;

/// From this DPI the doubled form is used (`dpi / 2 - 1` with the flag set).
///
/// `azaek/hrtz docs/PROTOCOL.md:159` — "`dpi / 2 - 1` with the flag from
/// 40,000"; `compx-tray docs/protocol.md:75` — "values ≥ 40000 use the doubled
/// form".
pub const PAW3955_DOUBLE_FROM: u16 = 40_000;

/// EEPROM address of PAW3955 stage `index` (0..8).
///
/// `compx-tray docs/protocol.md:55` — "0x1B00 + 6·i"; `azaek/hrtz
/// docs/PROTOCOL.md:159`.
pub fn paw3955_stage_addr(index: u8) -> Result<u16, Error> {
    if index >= PAW3955_STAGES {
        return Err(Error::SlotOutOfRange(index));
    }
    Ok(PAW3955_STAGE_BASE + u16::from(index) * PAW3955_STAGE_BYTES as u16)
}

/// Encode one axis: `v = dpi - 1`, or `dpi / 2 - 1` with the doubled flag from
/// 40 000 DPI.
///
/// `compx-tray docs/protocol.md:75` — "`dpi = (v + 1) × (flag ? 2 : 1)`";
/// `azaek/hrtz docs/PROTOCOL.md:159` — "X and Y as `dpi - 1` in 16 bits …
/// `dpi / 2 - 1` with the flag from 40,000".
fn encode_paw3955_axis(dpi: u16) -> Result<(u16, bool), Error> {
    if dpi == 0 {
        return Err(Error::DpiOutOfRange {
            value: dpi,
            min: 1,
            max: u16::MAX,
        });
    }
    if dpi >= PAW3955_DOUBLE_FROM {
        if dpi % 2 != 0 {
            // (v + 1) * 2 is always even, so an odd DPI above the threshold has
            // no exact encoding; refuse instead of writing the neighbour.
            return Err(Error::DpiOutOfRange {
                value: dpi,
                min: PAW3955_DOUBLE_FROM,
                max: u16::MAX,
            });
        }
        Ok((dpi / 2 - 1, true))
    } else {
        Ok((dpi - 1, false))
    }
}

/// Encode a PAW3955 6-byte stage: `[x_lo, x_hi, y_lo, y_hi, flags, crc]`.
///
/// `compx-tray docs/protocol.md:72-75` — the slot layout, `dpi = (v + 1) ×
/// (flag ? 2 : 1)` and flags `0x01` X / `0x10` Y; `azaek/hrtz
/// docs/PROTOCOL.md:159` — the same slot with the halved form from 40 000 DPI.
/// The sixth byte closes the group at `0x55`, the family rule for EEPROM groups
/// (`compx-tray docs/protocol.md:33` — "`[v, 0x55 - v]` pairs").
pub fn encode_paw3955_stage(x: u16, y: u16) -> Result<[u8; PAW3955_STAGE_BYTES], Error> {
    let (x_val, x_double) = encode_paw3955_axis(x)?;
    let (y_val, y_double) = encode_paw3955_axis(y)?;
    let xb = x_val.to_le_bytes();
    let yb = y_val.to_le_bytes();
    let mut flags = 0u8;
    if x_double {
        flags |= PAW3955_FLAG_X_DOUBLE;
    }
    if y_double {
        flags |= PAW3955_FLAG_Y_DOUBLE;
    }
    let head = [xb[0], xb[1], yb[0], yb[1], flags];
    let crc = 0x55u8.wrapping_sub(head.iter().fold(0u8, |a, b| a.wrapping_add(*b)));
    Ok([xb[0], xb[1], yb[0], yb[1], flags, crc])
}

/// Decode a PAW3955 6-byte stage, verifying the group checksum.
///
/// `compx-tray docs/protocol.md:72-75`; `azaek/hrtz docs/PROTOCOL.md:159`.
/// `crc` must close the five preceding bytes at `0x55`.
pub fn decode_paw3955_stage(bytes: &[u8]) -> Result<Slot, Error> {
    if bytes.len() < PAW3955_STAGE_BYTES {
        return Err(Error::ShortResponse {
            got: bytes.len(),
            need: PAW3955_STAGE_BYTES,
        });
    }
    let expected = 0x55u8.wrapping_sub(bytes[..5].iter().fold(0u8, |acc, b| acc.wrapping_add(*b)));
    if bytes[5] != expected {
        return Err(Error::Checksum {
            expected,
            found: bytes[5],
        });
    }
    let flags = bytes[4];
    let x_val = u16::from_le_bytes([bytes[0], bytes[1]]);
    let y_val = u16::from_le_bytes([bytes[2], bytes[3]]);
    let x = (u32::from(x_val) + 1)
        * if flags & PAW3955_FLAG_X_DOUBLE != 0 {
            2
        } else {
            1
        };
    let y = (u32::from(y_val) + 1)
        * if flags & PAW3955_FLAG_Y_DOUBLE != 0 {
            2
        } else {
            1
        };
    Ok(Slot {
        x: x.min(u32::from(u16::MAX)) as u16,
        y: y.min(u32::from(u16::MAX)) as u16,
    })
}

/// Uma faixa de DPI de um sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// Menor DPI da faixa.
    pub min: u16,
    /// Maior DPI da faixa.
    pub max: u16,
    /// Passo nominal (o passo efetivo do código é sempre o da primeira faixa —
    /// `o = a / t.ranges[0].step - 1`, `:77933`).
    pub step: u16,
    /// `DPIex` da faixa, que entra nos dois bits de escala do byte `ex`.
    pub ex: u8,
}

/// Sensor cujo formato de slot este codec implementa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensor {
    /// PixArt PAW3395, o sensor do Nex Pro (`sensorType: 'PAW3395'`).
    Paw3395,
    /// PixArt PAW3370.
    Paw3370,
    /// PixArt PAW3950.
    Paw3950,
}

impl Sensor {
    /// Faixas, em ordem crescente, como em `Nj` (`:77736`).
    pub fn ranges(self) -> &'static [Range] {
        match self {
            Sensor::Paw3395 => &[
                Range {
                    min: 50,
                    max: 26_000,
                    step: 50,
                    ex: 0,
                },
                Range {
                    min: 26_100,
                    max: 52_000,
                    step: 100,
                    ex: 17,
                },
            ],
            Sensor::Paw3370 => &[
                Range {
                    min: 50,
                    max: 10_000,
                    step: 50,
                    ex: 0,
                },
                Range {
                    min: 10_100,
                    max: 19_000,
                    step: 100,
                    ex: 34,
                },
                Range {
                    min: 19_100,
                    max: 20_000,
                    step: 100,
                    ex: 17,
                },
                Range {
                    min: 20_200,
                    max: 38_000,
                    step: 200,
                    ex: 51,
                },
            ],
            Sensor::Paw3950 => &[
                Range {
                    min: 50,
                    max: 30_000,
                    step: 50,
                    ex: 0,
                },
                Range {
                    min: 30_100,
                    max: 60_000,
                    step: 100,
                    ex: 17,
                },
            ],
        }
    }

    /// Nome como o vendor escreve em `sensorType`.
    pub fn vendor_name(self) -> &'static str {
        match self {
            Sensor::Paw3395 => "PAW3395",
            Sensor::Paw3370 => "PAW3370",
            Sensor::Paw3950 => "PAW3950",
        }
    }

    /// Resolve pelo nome aceitando o prefixo `PAW`/`PMW`, como `Pj`
    /// (`:77861`).
    pub fn from_name(name: &str) -> Option<Sensor> {
        let upper = name.to_ascii_uppercase();
        let short = upper
            .strip_prefix("PAW")
            .or_else(|| upper.strip_prefix("PMW"))
            .unwrap_or(&upper);
        match short {
            "3395" => Some(Sensor::Paw3395),
            "3370" => Some(Sensor::Paw3370),
            "3950" => Some(Sensor::Paw3950),
            _ => None,
        }
    }

    /// Menor DPI aceito.
    pub fn min_dpi(self) -> u16 {
        self.ranges()[0].min
    }

    /// Maior DPI aceito.
    pub fn max_dpi(self) -> u16 {
        self.ranges().last().expect("todo sensor tem faixa").max
    }

    /// Capacidades do sensor como o vendor as declara em `nC`
    /// (`re/vendor/bundle.pretty.js:48630-48710`).
    ///
    /// Devolve `None` para o PAW3370: a tabela `nC` lista PAW3311, PAW3395,
    /// PAW3399, PAW3950 e S205, e **não** o 3370 — então os níveis de LOD e os
    /// bits de motion sync/20K/angle tune desse sensor não estão estabelecidos.
    pub fn capabilities(self) -> Option<SensorCapabilities> {
        match self {
            Sensor::Paw3395 => Some(SensorCapabilities {
                name: "PAW3395",
                lift_levels: &[1.0, 2.0],
                line_correction: true,
                ripple_control: true,
                motion_sync: true,
                fps_20000: true,
                angle_tune: true,
            }),
            Sensor::Paw3950 => Some(SensorCapabilities {
                name: "PAW3950",
                lift_levels: &[0.7, 1.0, 2.0],
                line_correction: true,
                ripple_control: true,
                motion_sync: true,
                fps_20000: true,
                angle_tune: true,
            }),
            Sensor::Paw3370 => None,
        }
    }
}

/// O que o sensor declara em `nC` — as mesmas colunas do vendor.
///
/// Cada `false` é o que a UI do fornecedor usa para esconder o controle
/// (`supportMotionSync`, `supportFps20K`, `supportLineCorrection`,
/// `supportRippleControl`, `supportAngleTune` — `:150520-150545`), não uma
/// limitação nossa.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SensorCapabilities {
    /// `displayName` sem o prefixo PixArt.
    pub name: &'static str,
    /// `liftCutoffLevels` em mm; vazio = sensor sem LOD (`null` no vendor).
    pub lift_levels: &'static [f32],
    /// `lineCorrection`.
    pub line_correction: bool,
    /// `rippleControl`.
    pub ripple_control: bool,
    /// `motionSync`.
    pub motion_sync: bool,
    /// `fps20000`.
    pub fps_20000: bool,
    /// `angleTune`.
    pub angle_tune: bool,
}

/// Um slot de DPI (X e Y independentes; o vendor grava sempre X = Y pela
/// interface, mas o formato é por eixo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// DPI do eixo X.
    pub x: u16,
    /// DPI do eixo Y.
    pub y: u16,
}

/// "Reset DPI" como o fornecedor o aplica: os valores de
/// `mouseConfig.dpiConfig.resetValues`, preservando slot desligado.
///
/// A tela de ponteiro (`re/vendor/bundle.pretty.js:149812-149870`) é a mesma
/// para as duas famílias de mouse:
///
/// 1. `resetValues` só vale quando tem exatamente `dpiMax` entradas e todas
///    cabem na faixa do modelo (`:149812-149820`).
/// 2. Para cada slot `i < dpiMax`: mantém o slot quando ele está vazio e não é
///    o slot atual (`:149843-149851`); senão `x = y = resetValues[i]`.
/// 3. `currentDpi = resetCurrentDpi` quando é índice válido (`:149853-149856`).
///
/// Os valores do EM5 PRO são `[800, 1600, 3600, 8000, 12000, 40000]` com
/// `resetCurrentDpi: 1` (`:73778-73784`).
pub fn reset_slots(
    slots: &[Slot],
    count: u8,
    current: u8,
    reset_values: &[u16],
    reset_current: Option<u8>,
    sensor: Sensor,
) -> Result<(u8, Vec<Slot>), Error> {
    let visible = usize::from(count);
    if visible == 0 || visible > slots.len() || reset_values.len() != visible {
        return Err(Error::SlotOutOfRange(count));
    }
    if current as usize >= visible {
        return Err(Error::SlotOutOfRange(current));
    }
    for value in reset_values {
        if *value < sensor.min_dpi() || *value > sensor.max_dpi() {
            return Err(Error::DpiOutOfRange {
                value: *value,
                min: sensor.min_dpi(),
                max: sensor.max_dpi(),
            });
        }
    }
    let kept_current = reset_current
        .filter(|c| (*c as usize) < visible)
        .unwrap_or(current);
    let mut out = slots.to_vec();
    for (i, value) in reset_values.iter().enumerate() {
        let slot = slots[i];
        if slot.x == 0 && i != usize::from(kept_current) {
            continue;
        }
        out[i] = Slot {
            x: *value,
            y: *value,
        };
    }
    Ok((kept_current, out))
}

/// Cor de um slot, 0..=255 por canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Vermelho.
    pub r: u8,
    /// Verde.
    pub g: u8,
    /// Azul.
    pub b: u8,
}

/// Valor codificado de um eixo mais a classe de escala.
#[derive(Debug, Clone, Copy)]
struct Encoded {
    val: u16,
    ex: u8,
}

/// `dpiToEepromValue` (`:77933`).
fn encode_dpi(sensor: Sensor, dpi: u16) -> Result<Encoded, Error> {
    let ranges = sensor.ranges();
    if dpi < ranges[0].min || dpi > ranges[ranges.len() - 1].max {
        return Err(Error::DpiOutOfRange {
            value: dpi,
            min: sensor.min_dpi(),
            max: sensor.max_dpi(),
        });
    }
    let mut index = ranges.len() - 1;
    while index > 0 && dpi < ranges[index].min {
        index -= 1;
    }
    let ex = ranges[index].ex;
    // `n === 3 ? i = 4 : (n === 1 || n === 2) && (i = 2)`
    let divisor = match ranges.len() {
        _ if index == 3 => 4,
        _ if index == 1 || index == 2 => 2,
        _ => 1,
    };
    let scaled = dpi as f32 / divisor as f32;
    let step = ranges[0].step as f32;
    let raw = (scaled / step - 1.0).round();
    if raw < 0.0 || raw > 1023.0 {
        // O vendor truncaria para 10 bits com `& 255` / `>> 8 & 3`; recusar é
        // mais honesto que gravar um valor diferente do pedido.
        return Err(Error::DpiOutOfRange {
            value: dpi,
            min: sensor.min_dpi(),
            max: sensor.max_dpi(),
        });
    }
    Ok(Encoded {
        val: raw as u16,
        ex,
    })
}

/// `eepromValueToDpi` para os sensores sem tabela `values` (`:77922`).
fn decode_dpi(sensor: Sensor, val: u16, ex: u8) -> u16 {
    let base = (val as u32 + 1) * sensor.ranges()[0].step as u32;
    let mut dpi = base;
    if ex & 1 == 1 {
        dpi *= 2;
    }
    if ex & 2 == 2 {
        dpi *= 2;
    }
    dpi.min(u16::MAX as u32) as u16
}

/// `Fj.encodeSlotXY` (`:77887`): quatro bytes, com o checksum de estrutura.
pub fn encode_slot(sensor: Sensor, x: u16, y: u16) -> Result<[u8; 4], Error> {
    let xe = encode_dpi(sensor, x)?;
    let ye = encode_dpi(sensor, y)?;
    if xe.ex != ye.ex {
        return Err(Error::DpiAxesDiffer);
    }
    let x_lo = (xe.val & 255) as u8;
    let y_lo = (ye.val & 255) as u8;
    let x_hi = ((xe.val >> 8) & 3) as u8;
    let y_hi = ((ye.val >> 8) & 3) as u8;
    let x_ex = xe.ex & 3;
    let y_ex = (ye.ex >> 4) & 3;
    let ex = x_ex | (x_hi << 2) | (y_ex << 4) | (y_hi << 6);
    Ok([x_lo, y_lo, ex, struct_crc(&[x_lo, y_lo, ex])])
}

/// `Fj.decodeSlot` (`:77864`). Confere o byte de checksum, que o vendor ignora
/// na leitura.
pub fn decode_slot(sensor: Sensor, bytes: &[u8]) -> Result<Slot, Error> {
    if bytes.len() < 3 {
        return Err(Error::ShortResponse {
            got: bytes.len(),
            need: 3,
        });
    }
    let x_lo = bytes[0];
    let y_lo = bytes[1];
    let ex = bytes[2];
    if bytes.len() >= 4 {
        let expected = struct_crc(&[x_lo, y_lo, ex]);
        if bytes[3] != expected {
            return Err(Error::Checksum {
                expected,
                found: bytes[3],
            });
        }
    }
    let x_ex = ex & 3;
    let x_hi = (ex >> 2) & 3;
    let y_ex = (ex >> 4) & 3;
    let y_hi = (ex >> 6) & 3;
    let x = decode_dpi(sensor, x_lo as u16 | ((x_hi as u16) << 8), x_ex);
    let y = decode_dpi(sensor, y_lo as u16 | ((y_hi as u16) << 8), y_ex);
    Ok(Slot { x, y })
}

/// Cor do slot, 4 bytes com checksum (`writeSlot`, `:78227`).
pub fn encode_color(color: Color) -> [u8; 4] {
    let bytes = [color.r, color.g, color.b];
    [color.r, color.g, color.b, struct_crc(&bytes)]
}

/// Lê a cor do slot conferindo o checksum.
pub fn decode_color(bytes: &[u8]) -> Result<Color, Error> {
    if bytes.len() < 4 {
        return Err(Error::ShortResponse {
            got: bytes.len(),
            need: 4,
        });
    }
    let expected = struct_crc(&bytes[0..3]);
    if bytes[3] != expected {
        return Err(Error::Checksum {
            expected,
            found: bytes[3],
        });
    }
    Ok(Color {
        r: bytes[0],
        g: bytes[1],
        b: bytes[2],
    })
}

#[cfg(test)]
mod paw3955_tests {
    use super::*;

    #[test]
    fn stage_zero_and_seven_have_the_documented_addresses() {
        assert_eq!(paw3955_stage_addr(0).unwrap(), 0x1B00);
        assert_eq!(paw3955_stage_addr(7).unwrap(), 0x1B2A);
        assert!(matches!(
            paw3955_stage_addr(8),
            Err(Error::SlotOutOfRange(8))
        ));
    }

    #[test]
    fn below_40000_uses_dpi_minus_one() {
        let stage = encode_paw3955_stage(800, 800).unwrap();
        assert_eq!(stage, [0x1F, 0x03, 0x1F, 0x03, 0x00, 0x11]);
        assert_eq!(
            decode_paw3955_stage(&stage).unwrap(),
            Slot { x: 800, y: 800 }
        );
    }

    #[test]
    fn from_40000_uses_the_doubled_form_and_both_flags() {
        let stage = encode_paw3955_stage(40_000, 40_000).unwrap();
        assert_eq!(stage, [0x1F, 0x4E, 0x1F, 0x4E, 0x11, 0x6A]);
        assert_eq!(
            decode_paw3955_stage(&stage).unwrap(),
            Slot {
                x: 40_000,
                y: 40_000
            }
        );
        // One axis doubled, the other not: only bit 0.
        let mixed = encode_paw3955_stage(50_000, 1_600).unwrap();
        assert_eq!(mixed[4], PAW3955_FLAG_X_DOUBLE);
        assert_eq!(
            decode_paw3955_stage(&mixed).unwrap(),
            Slot {
                x: 50_000,
                y: 1_600
            }
        );
    }

    #[test]
    fn odd_dpi_above_the_threshold_is_refused() {
        assert!(matches!(
            encode_paw3955_stage(40_001, 1_600),
            Err(Error::DpiOutOfRange { .. })
        ));
    }

    #[test]
    fn checksum_must_close_the_group_at_55() {
        let mut stage = encode_paw3955_stage(800, 1_600).unwrap();
        stage[5] ^= 0x01;
        assert!(matches!(
            decode_paw3955_stage(&stage),
            Err(Error::Checksum { .. })
        ));
    }
}
