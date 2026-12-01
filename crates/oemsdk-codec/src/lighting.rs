//! Iluminação: o LED de DPI do mouse e o RGB do dongle.
//!
//! ## LED de DPI
//!
//! Quatro registradores de 1 byte: modo (76), brilho (78), velocidade (80) e
//! chave (82) — `QA` (`re/vendor/bundle.pretty.js:76688`). O brilho é gravado
//! como nível × 25 e a velocidade como o próprio nível; a leitura satura em
//! 1..=10 e 1..=5 (`getDpiLight` / `setDpiLight`, `:78149` e `:78168`).
//!
//! ## RGB do dongle
//!
//! Comando próprio, não registrador: `SetDongleRGB` (20) leva 10 bytes — modo
//! mais três triplas RGB — e `GetDongleRGB` (21) devolve só o modo, no byte 5
//! (`setDongleLEDMode` / `getDongleLEDMode`, `:78833` e `:78814`).

use crate::error::Error;

/// Nível mínimo de brilho (o vendor satura em 1).
pub const BRIGHTNESS_MIN: u8 = 1;
/// Nível máximo de brilho (o vendor satura em 10; o byte é nível × 25).
pub const BRIGHTNESS_MAX: u8 = 10;
/// Nível mínimo de velocidade.
pub const SPEED_MIN: u8 = 1;
/// Nível máximo de velocidade.
pub const SPEED_MAX: u8 = 5;
/// Fator do byte de brilho (`Math.round(brightnessLevel) * 25`).
pub const BRIGHTNESS_UNIT: u8 = 25;

/// Estado do LED de DPI, em níveis de UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiLight {
    /// Modo, 0..=2 (`mode must be 0..2`).
    pub mode: u8,
    /// Brilho em nível 1..=10.
    pub brightness_level: u8,
    /// Velocidade em nível 1..=5.
    pub speed_level: u8,
    /// Ligado.
    pub enabled: bool,
}

impl DpiLight {
    /// Byte a gravar em `DPI_LIGHT_BRIGHTNESS`.
    pub fn brightness_byte(&self) -> Result<u8, Error> {
        if !(BRIGHTNESS_MIN..=BRIGHTNESS_MAX).contains(&self.brightness_level) {
            return Err(Error::Level {
                field: "brightness_level",
                value: self.brightness_level,
                min: BRIGHTNESS_MIN,
                max: BRIGHTNESS_MAX,
            });
        }
        Ok(self.brightness_level * BRIGHTNESS_UNIT)
    }

    /// Byte a gravar em `DPI_LIGHT_SPEED`.
    pub fn speed_byte(&self) -> Result<u8, Error> {
        if !(SPEED_MIN..=SPEED_MAX).contains(&self.speed_level) {
            return Err(Error::Level {
                field: "speed_level",
                value: self.speed_level,
                min: SPEED_MIN,
                max: SPEED_MAX,
            });
        }
        Ok(self.speed_level)
    }

    /// Valida o modo (`mode must be 0..2, got …`).
    pub fn mode_byte(&self) -> Result<u8, Error> {
        if self.mode > 2 {
            return Err(Error::LightMode(self.mode));
        }
        Ok(self.mode)
    }

    /// Nível de brilho a partir do byte lido, com a saturação do vendor
    /// (`Math.max(1, Math.min(10, Math.round(t / 25)))`).
    pub fn level_from_brightness_byte(byte: u8) -> u8 {
        let level = ((byte as f32) / (BRIGHTNESS_UNIT as f32)).round() as i16;
        level.clamp(BRIGHTNESS_MIN as i16, BRIGHTNESS_MAX as i16) as u8
    }

    /// Nível de velocidade a partir do byte lido
    /// (`Math.max(1, Math.min(5, n || 1))`).
    pub fn level_from_speed_byte(byte: u8) -> u8 {
        let level = if byte == 0 { 1 } else { byte as i16 };
        level.clamp(SPEED_MIN as i16, SPEED_MAX as i16) as u8
    }
}

/// RGB do dongle: modo mais três LEDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DongleRgb {
    /// Modo (byte 0 do payload; a UI do Nex Pro só tem um valor por vez).
    pub mode: u8,
    /// Três LEDs, RGB cada.
    pub colors: [[u8; 3]; 3],
}

impl DongleRgb {
    /// Payload de 10 bytes de `SetDongleRGB`: `[modo, R, G, B, R, G, B, R, G, B]`
    /// (`setDongleLEDMode`, `:78833`, que preenche as três triplas).
    pub fn payload(&self) -> [u8; 10] {
        let mut out = [0u8; 10];
        out[0] = self.mode;
        for (led, rgb) in self.colors.iter().enumerate() {
            out[1 + led * 3] = rgb[0];
            out[2 + led * 3] = rgb[1];
            out[3 + led * 3] = rgb[2];
        }
        out
    }

    /// O que o vendor manda: modo escolhido e as três triplas em vermelho
    /// (`t[1 + e * 3] = 255, t[2 + e * 3] = 0, t[3 + e * 3] = 0`).
    pub fn vendor_default(mode: u8) -> DongleRgb {
        DongleRgb {
            mode,
            colors: [[255, 0, 0]; 3],
        }
    }
}
