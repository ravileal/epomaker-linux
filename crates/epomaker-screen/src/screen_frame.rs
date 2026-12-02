//! Frame de tela cru e as reduções (cor média e mosaico 21×6).
//!
//! O frame fica em memória como RGBA/BGRA/BGRx/RGBx de 32 bits por pixel com
//! `stride` arbitrário (o que o backend entregar). Nenhuma conversão acontece
//! na captura: quem consome pede [`ScreenFrame::average_color`] ou
//! [`ScreenFrame::mosaic_21x6`].

use crate::color::Rgb;
use crate::error::ScreenError;

/// Ordem de canais de um pixel de 4 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// `B G R X`
    Bgrx,
    /// `R G B X`
    Rgbx,
    /// `R G B A`
    Rgba,
    /// `B G R A`
    Bgra,
}

impl PixelFormat {
    /// Índices de R, G e B dentro do pixel.
    const fn rgb_indices(self) -> [usize; 3] {
        match self {
            PixelFormat::Bgrx | PixelFormat::Bgra => [2, 1, 0],
            PixelFormat::Rgbx | PixelFormat::Rgba => [0, 1, 2],
        }
    }

    /// Índice do alpha, quando o formato carrega um.
    const fn alpha_index(self) -> Option<usize> {
        match self {
            PixelFormat::Bgra | PixelFormat::Rgba => Some(3),
            PixelFormat::Bgrx | PixelFormat::Rgbx => None,
        }
    }

    /// Nome curto para log.
    pub const fn as_str(self) -> &'static str {
        match self {
            PixelFormat::Bgrx => "BGRx",
            PixelFormat::Rgbx => "RGBx",
            PixelFormat::Rgba => "RGBA",
            PixelFormat::Bgra => "BGRA",
        }
    }
}

/// Imagem capturada de um monitor.
#[derive(Clone, Debug)]
pub struct ScreenFrame {
    width: u32,
    height: u32,
    stride: usize,
    format: PixelFormat,
    data: Vec<u8>,
}

impl ScreenFrame {
    /// Monta um frame a partir de um buffer já no layout informado.
    pub fn new(
        width: u32,
        height: u32,
        stride: usize,
        format: PixelFormat,
        data: Vec<u8>,
    ) -> Result<Self, ScreenError> {
        if width == 0 || height == 0 {
            return Err(ScreenError::InvalidFrame("dimensões zeradas".into()));
        }
        if stride < width as usize * 4 {
            return Err(ScreenError::InvalidFrame(format!(
                "stride {stride} menor que {} bytes por linha",
                width * 4
            )));
        }
        if data.len() < stride * height as usize {
            return Err(ScreenError::InvalidFrame(format!(
                "buffer de {} bytes não cobre {}x{} com stride {stride}",
                data.len(),
                width,
                height
            )));
        }
        Ok(ScreenFrame { width, height, stride, format, data })
    }

    /// Frame RGBA8888 compacto (stride = largura × 4).
    pub fn from_rgba(width: u32, height: u32, data: Vec<u8>) -> Result<Self, ScreenError> {
        Self::new(width, height, width as usize * 4, PixelFormat::Rgba, data)
    }

    /// Largura em pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Altura em pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Bytes por linha.
    pub const fn stride(&self) -> usize {
        self.stride
    }

    /// Ordem de canais.
    pub const fn format(&self) -> PixelFormat {
        self.format
    }

    /// Bytes crus (incluindo padding de linha).
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Pixel `(x, y)` normalizado para RGBA (X vira alpha opaco).
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let off = y as usize * self.stride + x as usize * 4;
        let p = &self.data[off..off + 4];
        let [r, g, b] = self.format.rgb_indices();
        let a = self.format.alpha_index().map(|i| p[i]).unwrap_or(0xFF);
        [p[r], p[g], p[b], a]
    }

    /// Média dos canais com peso de alpha — exatamente a cor que o serviço do
    /// fornecedor entrega depois de premultiplicar cada pixel.
    ///
    /// Para uma tela opaca é a média aritmética simples; para pixels
    /// translúcidos o canal perde peso proporcionalmente (`Σ c·a / Σ a`).
    /// Sem nenhum alpha não nulo devolve preto.
    pub fn average_color(&self) -> Rgb {
        self.average_rect(0, 0, self.width, self.height)
    }

    /// Média de um retângulo `[x0, x1) × [y0, y1)`.
    ///
    /// Retângulo vazio devolve preto.
    pub fn average_rect(&self, x0: u32, y0: u32, x1: u32, y1: u32) -> Rgb {
        let x1 = x1.min(self.width);
        let y1 = y1.min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return Rgb::BLACK;
        }

        let [ri, gi, bi] = self.format.rgb_indices();
        let ai = self.format.alpha_index();
        let mut sum = [0u64; 3];
        let mut alpha_sum = 0u64;

        for y in y0..y1 {
            let row = &self.data[y as usize * self.stride..];
            for x in x0..x1 {
                let p = &row[x as usize * 4..x as usize * 4 + 4];
                let a = ai.map(|i| p[i]).unwrap_or(0xFF) as u64;
                if a == 0 {
                    continue;
                }
                sum[0] += p[ri] as u64 * a;
                sum[1] += p[gi] as u64 * a;
                sum[2] += p[bi] as u64 * a;
                alpha_sum += a;
            }
        }

        if alpha_sum == 0 {
            return Rgb::BLACK;
        }
        let mean = |s: u64| ((s + alpha_sum / 2) / alpha_sum).min(255) as u8;
        Rgb::new(mean(sum[0]), mean(sum[1]), mean(sum[2]))
    }

    /// Mosaico 21 colunas × 6 linhas, cada célula com a cor média da sua área.
    ///
    /// **Não é usado pelo frame atual.** A build do fornecedor manda *uma* cor
    /// por resposta (`features/screen_light.rs` guarda um triplo só); a matriz
    /// fica aqui como API separada para quando um firmware a aceitar.
    pub fn mosaic_21x6(&self) -> Mosaic {
        let mut cells = [[Rgb::BLACK; Mosaic::ROWS]; Mosaic::COLS];
        for (col, column) in cells.iter_mut().enumerate() {
            let x0 = (col as u32 * self.width) / Mosaic::COLS as u32;
            let x1 = ((col as u32 + 1) * self.width) / Mosaic::COLS as u32;
            for (row, cell) in column.iter_mut().enumerate() {
                let y0 = (row as u32 * self.height) / Mosaic::ROWS as u32;
                let y1 = ((row as u32 + 1) * self.height) / Mosaic::ROWS as u32;
                *cell = self.average_rect(x0, y0, x1, y1);
            }
        }
        Mosaic { cells }
    }
}

/// Matriz 21×6 de cores médias.
///
/// Não participa do frame de cor de tela desta build: o serviço do fornecedor
/// colapsa tudo em um triplo antes de escrever o report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mosaic {
    cells: [[Rgb; Mosaic::ROWS]; Mosaic::COLS],
}

impl Mosaic {
    /// Colunas (teclas na horizontal).
    pub const COLS: usize = 21;
    /// Linhas.
    pub const ROWS: usize = 6;
    /// O frame de cor atual usa uma cor só, não o mosaico.
    pub const USED_BY_CURRENT_FRAME: bool = false;

    /// Célula `(coluna, linha)`.
    pub fn cell(&self, col: usize, row: usize) -> Rgb {
        self.cells[col][row]
    }

    /// Todas as células, coluna a coluna.
    pub fn cells(&self) -> &[[Rgb; Self::ROWS]; Self::COLS] {
        &self.cells
    }

    /// Média de todas as células (o que o frame atual usaria se fosse o caso).
    pub fn average(&self) -> Rgb {
        let mut sum = [0u32; 3];
        for col in &self.cells {
            for c in col {
                sum[0] += c.r as u32;
                sum[1] += c.g as u32;
                sum[2] += c.b as u32;
            }
        }
        let n = (Self::COLS * Self::ROWS) as u32;
        Rgb::new(
            ((sum[0] + n / 2) / n) as u8,
            ((sum[1] + n / 2) / n) as u8,
            ((sum[2] + n / 2) / n) as u8,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_frame_gives_its_colour() {
        let frame = ScreenFrame::from_rgba(4, 3, [10, 20, 30, 255].repeat(12)).unwrap();
        assert_eq!(frame.average_color(), Rgb::new(10, 20, 30));
    }

    #[test]
    fn black_and_white_extremes() {
        let black = ScreenFrame::from_rgba(2, 2, [0, 0, 0, 255].repeat(4)).unwrap();
        assert_eq!(black.average_color(), Rgb::BLACK);
        let white = ScreenFrame::from_rgba(2, 2, [255, 255, 255, 255].repeat(4)).unwrap();
        assert_eq!(white.average_color(), Rgb::WHITE);
    }

    #[test]
    fn translucent_white_is_weighted_down() {
        // Metade branco opaco, metade branco alpha 0 -> cinza 128.
        let mut data = Vec::new();
        data.extend_from_slice(&[255, 255, 255, 255]);
        data.extend_from_slice(&[255, 255, 255, 0]);
        let frame = ScreenFrame::from_rgba(2, 1, data).unwrap();
        assert_eq!(frame.average_color(), Rgb::new(255, 255, 255));

        // Agora alpha 128 nas duas: continua branco, mas o peso cai.
        let frame = ScreenFrame::from_rgba(1, 1, vec![255, 255, 255, 128]).unwrap();
        assert_eq!(frame.average_color(), Rgb::WHITE);
    }

    #[test]
    fn bgr_order_is_respected() {
        let frame = ScreenFrame::new(1, 1, 4, PixelFormat::Bgrx, vec![0x30, 0x20, 0x10, 0]).unwrap();
        assert_eq!(frame.average_color(), Rgb::new(0x10, 0x20, 0x30));
    }

    #[test]
    fn mosaic_splits_into_cells() {
        // 210x60: célula = 10x10; metade esquerda vermelha, direita azul.
        let w = 210u32;
        let h = 60u32;
        let mut data = Vec::with_capacity((w * h * 4) as usize);
        for _y in 0..h {
            for x in 0..w {
                if x < w / 2 {
                    data.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    data.extend_from_slice(&[0, 0, 255, 255]);
                }
            }
        }
        let frame = ScreenFrame::from_rgba(w, h, data).unwrap();
        let mosaic = frame.mosaic_21x6();
        for row in 0..Mosaic::ROWS {
            assert_eq!(mosaic.cell(0, row), Rgb::new(255, 0, 0));
            assert_eq!(mosaic.cell(Mosaic::COLS - 1, row), Rgb::new(0, 0, 255));
        }
    }

    #[test]
    fn stride_padding_is_not_mixed_into_pixels() {
        // 2x1 úteis, stride 12 (4 bytes de padding).
        let data = vec![1, 2, 3, 255, 1, 2, 3, 255, 9, 9, 9, 9];
        let frame = ScreenFrame::new(2, 1, 12, PixelFormat::Rgba, data).unwrap();
        assert_eq!(frame.average_color(), Rgb::new(1, 2, 3));
    }
}
