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

use crate::frame::struct_crc;
use crate::error::Error;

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
                Range { min: 50, max: 26_000, step: 50, ex: 0 },
                Range { min: 26_100, max: 52_000, step: 100, ex: 17 },
            ],
            Sensor::Paw3370 => &[
                Range { min: 50, max: 10_000, step: 50, ex: 0 },
                Range { min: 10_100, max: 19_000, step: 100, ex: 34 },
                Range { min: 19_100, max: 20_000, step: 100, ex: 17 },
                Range { min: 20_200, max: 38_000, step: 200, ex: 51 },
            ],
            Sensor::Paw3950 => &[
                Range { min: 50, max: 30_000, step: 50, ex: 0 },
                Range { min: 30_100, max: 60_000, step: 100, ex: 17 },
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
