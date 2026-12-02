//! Cores e a aritmética de alpha que o firmware espera.
//!
//! O serviço do fornecedor converte cada pixel RGBA em RGB **premultiplicado**
//! (`r*a/255`, truncado, clampado em 255) antes de reduzir a tela a uma cor só
//! (`features/screen_light.rs`, `0x1400a8b5b..0x1400a8bd9`). Este módulo
//! reproduz explicitamente essa operação para que o chamador possa aplicá-la
//! antes de montar o frame.

use std::fmt;

/// Cor RGB de 8 bits por canal, já no espaço do report (sem alpha).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Canal vermelho.
    pub r: u8,
    /// Canal verde.
    pub g: u8,
    /// Canal azul.
    pub b: u8,
}

impl Rgb {
    /// Preto (`00 00 00`).
    pub const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };
    /// Branco (`FF FF FF`).
    pub const WHITE: Rgb = Rgb { r: 255, g: 255, b: 255 };

    /// Constrói uma cor a partir dos três canais.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Rgb { r, g, b }
    }

    /// Premultiplica a cor por `alpha` exatamente como o binário do fornecedor:
    /// `min((c as f32) * (a as f32 / 255.0), 255.0)` truncado para inteiro.
    ///
    /// `alpha == 255` devolve a cor intacta; `alpha == 0` devolve preto.
    pub fn premultiplied(self, alpha: u8) -> Rgb {
        if alpha == 255 {
            return self;
        }
        let a = alpha as f32 / 255.0;
        let scale = |c: u8| (c as f32 * a).min(255.0) as u8;
        Rgb::new(scale(self.r), scale(self.g), scale(self.b))
    }

    /// `#RRGGBB`.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Os três bytes na ordem em que vão no corpo do report.
    pub const fn to_bytes(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl From<[u8; 3]> for Rgb {
    fn from(v: [u8; 3]) -> Self {
        Rgb::new(v[0], v[1], v[2])
    }
}

impl From<Rgb> for [u8; 3] {
    fn from(c: Rgb) -> Self {
        c.to_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_alpha_keeps_colour() {
        let c = Rgb::new(200, 100, 50);
        assert_eq!(c.premultiplied(255), c);
    }

    #[test]
    fn half_alpha_halves_and_truncates() {
        // 200*128/255 = 100.39 -> 100 ; 100*128/255 = 50.19 -> 50 ; 50*128/255 = 25.09 -> 25
        assert_eq!(Rgb::new(200, 100, 50).premultiplied(128), Rgb::new(100, 50, 25));
    }

    #[test]
    fn zero_alpha_is_black() {
        assert_eq!(Rgb::WHITE.premultiplied(0), Rgb::BLACK);
    }

    #[test]
    fn extremes_survive_round_trip() {
        assert_eq!(Rgb::BLACK.premultiplied(255), Rgb::BLACK);
        assert_eq!(Rgb::WHITE.premultiplied(255), Rgb::WHITE);
        assert_eq!(Rgb::WHITE.premultiplied(254), Rgb::new(254, 254, 254));
    }
}
