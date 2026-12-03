//! Limites **medidos** de imagem de tela — pixels, bytes e quadros.
//!
//! Não são números escolhidos por nós: são as fórmulas que o app do fornecedor
//! executa antes de aceitar uma imagem (`dist/js/index.e985458e.js:489`, colunas
//! 21248–23000 do bundle 3.2.31, o mesmo arquivo citado em
//! `re/analysis/inventory/formats.json`):
//!
//! ```text
//! totalFirmwareMemory   = memorySize × 1024 × 1024      // memorySize vem do registro do modelo
//! usedFirmwareMemory    = 4 × 1024                      // reserva fixa do firmware
//! availableFirmwareMemory = total − used
//! pixelBits             = 2 se mode "16", 3 se "24"
//! memoryForEachFrame    = (⌊w × h × pixelBits / 4096⌋ + 1) × 4096
//! maxImageFrameCount    = ⌊available / memoryForEachFrame⌋ − 5   // 5 imagens estáticas
//! maxFrameCount         = min(255, maxImageFrameCount)           // 50 no modo `single`
//! ```
//!
//! O arquivo ainda é recusado pelo tamanho **antes** de decodificar: o vendor
//! compara `file.size > availableFirmwareMemory`. É a mesma ordem que a GUI já
//! usa (`epomaker-gui/src/screen.rs`, `check_file_size` antes do decoder), aqui
//! com os tetos do fornecedor em vez de um teto arbitrário.
//!
//! A tabela [`MEASURED_PANELS`] traz os seis tamanhos de painel distintos dos
//! 1.288 registros do catálogo, com o maior `memorySize` observado para cada
//! tamanho — inclui o painel 7×7 de 2.352 MiB, que é o teto de memória
//! declarado e por isso não pode ser ignorado numa validação "pior caso".
//!
//! O que **não** está aqui: decodificar PNG/GIF/JPG/BMP. Este módulo só diz se
//! o arquivo cabe; o decoder é da GUI e do crate de tela.

use std::fmt;

/// Maior área de painel medida no catálogo: 320 × 240 = 76.800 px.
pub const MAX_PIXELS: u64 = 320 * 240;

/// Maior lado medido: 428 (também aparece como 142 × 428 em retrato).
pub const MAX_SIDE: u32 = 428;

/// Camadas de imagem por tela que o fornecedor aceita (`layer: ["1".."5"]`).
pub const MAX_LAYERS: u8 = 5;

/// Teto de quadros de um efeito de luz (`MAX_FRAMES: 255`).
pub const MAX_FRAMES: u64 = 255;

/// Atraso de quadro em centésimos de segundo: `1..=255`.
pub const MIN_FRAME_DELAY_CS: u16 = 1;
/// Ver [`MIN_FRAME_DELAY_CS`].
pub const MAX_FRAME_DELAY_CS: u16 = 255;

/// Imagens estáticas que o firmware reserva (`maxStaticImageCount`).
pub const STATIC_IMAGE_SLOTS: u64 = 5;

/// Reserva fixa do firmware (`usedFirmwareMemory` / `maxFirmwareFlashMemory`).
pub const STATIC_IMAGE_RESERVE: u64 = 4 * 1024;

/// Granularidade de alocação de um quadro (`maxFirmwareFlashMemory`).
pub const FRAME_GRANULE: u64 = 4 * 1024;

/// Um painel como o registro do modelo o declara.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panel {
    /// Modelo de referência, só para a mensagem.
    pub name: &'static str,
    /// Largura em pixels.
    pub width: u32,
    /// Altura em pixels.
    pub height: u32,
    /// Bits por pixel: 16 no modo `"16"`, 24 no `"24"`.
    pub bits: u8,
    /// `memorySize` do registro, na unidade que o vendor multiplica por 1 MiB.
    pub memory_mib: u32,
}

/// Os seis tamanhos de painel distintos do catálogo, com o maior `memorySize`
/// que cada tamanho declara.
pub const MEASURED_PANELS: [Panel; 6] = [
    Panel { name: "428x142/12", width: 428, height: 142, bits: 16, memory_mib: 12 },
    Panel { name: "320x240/12", width: 320, height: 240, bits: 16, memory_mib: 12 },
    Panel { name: "320x172/13", width: 320, height: 172, bits: 16, memory_mib: 13 },
    Panel { name: "240x135/11", width: 240, height: 135, bits: 16, memory_mib: 11 },
    Panel { name: "160x80/16", width: 160, height: 80, bits: 16, memory_mib: 16 },
    Panel { name: "7x7/2352", width: 7, height: 7, bits: 24, memory_mib: 2352 },
];

impl Panel {
    /// Bytes por pixel na convenção do vendor.
    pub const fn pixel_bits(&self) -> u64 {
        if self.bits == 16 {
            2
        } else {
            3
        }
    }

    /// `w × h`.
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// Memória total declarada: `memorySize × 1 MiB`.
    pub fn total_bytes(&self) -> u64 {
        u64::from(self.memory_mib) * 1024 * 1024
    }

    /// O que sobra depois da reserva do firmware.
    pub fn available_bytes(&self) -> u64 {
        self.total_bytes().saturating_sub(STATIC_IMAGE_RESERVE)
    }

    /// Um quadro ocupa a área arredondada para cima em blocos de 4 KiB.
    pub fn frame_bytes(&self) -> u64 {
        (self.pixels() * self.pixel_bits() / FRAME_GRANULE + 1) * FRAME_GRANULE
    }

    /// Quadros que cabem, já descontadas as cinco imagens estáticas e o teto 255.
    pub fn max_frames(&self) -> u64 {
        let fit = self.available_bytes() / self.frame_bytes();
        fit.saturating_sub(STATIC_IMAGE_SLOTS).min(MAX_FRAMES)
    }

    /// Teto de bytes de arquivo para importar neste painel.
    pub fn max_file_bytes(&self) -> u64 {
        self.available_bytes()
    }

    /// Confere o painel contra os limites medidos.
    pub fn check(&self) -> Result<(), ImageLimitError> {
        check_geometry(self.width, self.height)?;
        if self.bits != 16 && self.bits != 24 {
            return Err(ImageLimitError::BitDepth { bits: self.bits });
        }
        Ok(())
    }
}

/// Por que uma imagem foi recusada. Tipado, como o `ImageLimitError` da GUI:
/// o chamador distingue "grande demais" de "vazio" sem comparar texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageLimitError {
    /// Uma dimensão, contagem ou arquivo com zero — não existe imagem de 0 px.
    Empty { axis: &'static str },
    /// `width × height` acima de [`MAX_PIXELS`].
    Pixels {
        width: u32,
        height: u32,
        pixels: u64,
        max_pixels: u64,
    },
    /// Um lado acima de [`MAX_SIDE`].
    Side {
        width: u32,
        height: u32,
        max_side: u32,
    },
    /// Bytes acima do que o painel oferece.
    Bytes { bytes: u64, max_bytes: u64 },
    /// Quadros acima do que cabem no painel (ou do teto 255).
    Frames { frames: u64, max_frames: u64 },
    /// Atraso fora de `1..=255` centésimos.
    Delay { delay: u16, min: u16, max: u16 },
    /// Camadas acima de [`MAX_LAYERS`].
    Layers { layers: u8, max_layers: u8 },
    /// Profundidade de cor que não é 16 nem 24.
    BitDepth { bits: u8 },
}

impl fmt::Display for ImageLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageLimitError::Empty { axis } => {
                write!(f, "imagem vazia: {axis} é zero")
            }
            ImageLimitError::Pixels {
                width,
                height,
                pixels,
                max_pixels,
            } => write!(
                f,
                "imagem grande demais: {width}x{height} = {pixels} pixels > limite de {max_pixels}"
            ),
            ImageLimitError::Side {
                width,
                height,
                max_side,
            } => write!(
                f,
                "imagem grande demais: {width}x{height} tem lado > {max_side}"
            ),
            ImageLimitError::Bytes { bytes, max_bytes } => write!(
                f,
                "arquivo grande demais: {bytes} B > limite de {max_bytes} B"
            ),
            ImageLimitError::Frames { frames, max_frames } => write!(
                f,
                "animação longa demais: {frames} quadros > limite de {max_frames}"
            ),
            ImageLimitError::Delay { delay, min, max } => {
                write!(f, "atraso de quadro {delay} cs fora de {min}..={max}")
            }
            ImageLimitError::Layers { layers, max_layers } => {
                write!(f, "{layers} camadas > limite de {max_layers}")
            }
            ImageLimitError::BitDepth { bits } => {
                write!(f, "profundidade de {bits} bits; a tela é 16 ou 24")
            }
        }
    }
}

impl std::error::Error for ImageLimitError {}

/// `width × height` com os tetos medidos, devolvendo o total de pixels.
pub fn check_geometry(width: u32, height: u32) -> Result<u64, ImageLimitError> {
    if width == 0 {
        return Err(ImageLimitError::Empty { axis: "largura" });
    }
    if height == 0 {
        return Err(ImageLimitError::Empty { axis: "altura" });
    }
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(ImageLimitError::Side {
            width,
            height,
            max_side: MAX_SIDE,
        });
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(ImageLimitError::Pixels {
            width,
            height,
            pixels,
            max_pixels: MAX_PIXELS,
        });
    }
    Ok(pixels)
}

/// Tamanho do arquivo: recusado em zero e acima do que o painel oferece.
pub fn check_file_bytes(bytes: u64, max_bytes: u64) -> Result<(), ImageLimitError> {
    if bytes == 0 {
        return Err(ImageLimitError::Empty { axis: "arquivo" });
    }
    if bytes > max_bytes {
        return Err(ImageLimitError::Bytes { bytes, max_bytes });
    }
    Ok(())
}

/// Quadros de uma animação ou efeito.
pub fn check_frames(frames: u64, max_frames: u64) -> Result<(), ImageLimitError> {
    if frames == 0 {
        return Err(ImageLimitError::Empty { axis: "quadros" });
    }
    if frames > max_frames {
        return Err(ImageLimitError::Frames {
            frames,
            max_frames,
        });
    }
    Ok(())
}

/// Atraso de quadro em centésimos de segundo.
pub fn check_frame_delay(delay: u16) -> Result<(), ImageLimitError> {
    if !(MIN_FRAME_DELAY_CS..=MAX_FRAME_DELAY_CS).contains(&delay) {
        return Err(ImageLimitError::Delay {
            delay,
            min: MIN_FRAME_DELAY_CS,
            max: MAX_FRAME_DELAY_CS,
        });
    }
    Ok(())
}

/// Camadas de imagem da tela.
pub fn check_layers(layers: u8) -> Result<(), ImageLimitError> {
    if layers == 0 {
        return Err(ImageLimitError::Empty { axis: "camadas" });
    }
    if layers > MAX_LAYERS {
        return Err(ImageLimitError::Layers {
            layers,
            max_layers: MAX_LAYERS,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widest_panel_is_the_measured_area_case() {
        let panel = MEASURED_PANELS[0];
        panel.check().unwrap();
        assert_eq!(panel.pixels(), 60_776);
        assert_eq!(panel.frame_bytes(), 30 * 4096);
        assert_eq!(panel.max_frames(), 97, "102 quadros cabem, 5 são estáticos");
        assert_eq!(panel.max_file_bytes(), 12 * 1024 * 1024 - 4096);
        assert!(panel.pixels() < MAX_PIXELS, "o maior lado não é a maior área");
        assert_eq!(MEASURED_PANELS[1].pixels(), MAX_PIXELS);
    }

    #[test]
    fn the_tiny_panel_declares_the_largest_memory() {
        let panel = MEASURED_PANELS[5];
        panel.check().unwrap();
        assert_eq!(panel.frame_bytes(), 4096);
        assert_eq!(panel.max_frames(), MAX_FRAMES, "cabe muito, o teto é 255");
    }
}
