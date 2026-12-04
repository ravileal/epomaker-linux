//! Importação de imagem de tela: PNG, JPEG, BMP e GIF — com decodificação
//! real dos quatro.
//!
//! O caminho do fornecedor aceita um arquivo, recusa pelo tamanho antes de
//! decodificar (`file.size > availableFirmwareMemory`) e entrega à tela os
//! quadros já em RGB. A nossa CLI hoje lista `.gif` e `.bmp` entre as
//! extensões, mas a build do `image` no workspace só habilita PNG (CLI) e
//! JPEG (GUI): a extensão aparece no `--help` e a decodificação falha. Este
//! módulo fecha a lacuna na camada de formato, com três decisões:
//!
//! * **PNG, JPEG e BMP** usam o decoder do `image` (feature ligada neste
//!   crate). BMP é o que faltava de fato: sem a feature, `.bmp` nem abre.
//! * **GIF** usa [`crate::gif_decode`], escrito aqui porque o decoder de GIF
//!   do `image` depende do crate `gif`, que não está no cache offline deste
//!   repo. Ele entrega **todos** os quadros da animação, não o primeiro.
//! * **Recusa explícita**, nunca silenciosa: formato desconhecido, arquivo
//!   vazio, arquivo acima do teto do painel, geometria diferente do painel ou
//!   quadros acima do que cabe são erros tipados, antes de qualquer pixel.
//!
//! O nome do arquivo entra na conta por causa da mesma regra do fornecedor que
//! limita o nome a 20 caracteres (`名称不能超过20个字符`,
//! `index.e985458e.js:845`), e o índice de camada é o `layer: ["1".."5"]` do
//! app — 1-based, como no bundle.

use std::fmt;

use crate::gif_decode::{self, GifError};
use crate::screen_image::{
    check_file_bytes, check_frame_delay, check_frames, check_geometry, check_layers,
    ImageLimitError, Panel,
};

/// Caracteres que o nome de uma imagem aceita (`value.length > 20` no vendor).
pub const MAX_NAME_CHARS: usize = 20;

/// Formatos que este módulo decodifica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenFormat {
    /// PNG (decoder do `image`).
    Png,
    /// JPEG (decoder do `image`).
    Jpeg,
    /// BMP (decoder do `image`, feature `bmp`).
    Bmp,
    /// GIF87a/GIF89a, com animação (decoder próprio).
    Gif,
}

impl ScreenFormat {
    /// Nome curto para mensagem e para o registro de cobertura.
    pub fn as_str(self) -> &'static str {
        match self {
            ScreenFormat::Png => "png",
            ScreenFormat::Jpeg => "jpeg",
            ScreenFormat::Bmp => "bmp",
            ScreenFormat::Gif => "gif",
        }
    }

    /// Formato pela assinatura dos bytes, não pela extensão do arquivo.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
            return Some(ScreenFormat::Png);
        }
        if bytes.len() >= 3 && bytes[..3] == [0xFF, 0xD8, 0xFF] {
            return Some(ScreenFormat::Jpeg);
        }
        if bytes.len() >= 2 && &bytes[..2] == b"BM" {
            return Some(ScreenFormat::Bmp);
        }
        if gif_decode::looks_like_gif(bytes) {
            return Some(ScreenFormat::Gif);
        }
        None
    }

    /// Formato pela extensão do caminho, para mensagem e para a CLI.
    pub fn from_extension(path: &std::path::Path) -> Option<Self> {
        match path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref()
        {
            Some("png") => Some(ScreenFormat::Png),
            Some("jpg") | Some("jpeg") => Some(ScreenFormat::Jpeg),
            Some("bmp") => Some(ScreenFormat::Bmp),
            Some("gif") => Some(ScreenFormat::Gif),
            _ => None,
        }
    }
}

/// Um quadro decodificado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenFrame {
    /// RGBA, `width × height × 4` bytes.
    pub rgba: Vec<u8>,
    /// Delay em centésimos de segundo (`1..=255`).
    pub delay_cs: u16,
}

/// Uma arte de tela pronta para gravar: nome, camada, geometria e quadros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenArt {
    /// Nome do arquivo, até [`MAX_NAME_CHARS`] caracteres.
    pub name: String,
    /// Camada 1-based (`1..=5`), como o `layer` do vendor.
    pub layer: u8,
    /// Largura do painel.
    pub width: u32,
    /// Altura do painel.
    pub height: u32,
    /// Formato de origem.
    pub format: ScreenFormat,
    /// Quadros na ordem do arquivo; estático tem um.
    pub frames: Vec<ScreenFrame>,
}

/// Por que uma imagem não foi importada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenDecodeError {
    /// Arquivo vazio: não existe imagem de 0 byte.
    Empty,
    /// Assinatura que não é PNG/JPEG/BMP/GIF.
    UnknownFormat { head: String },
    /// Nome vazio ou acima de [`MAX_NAME_CHARS`] caracteres.
    Name { chars: usize, max: usize },
    /// Índice de camada fora de `1..=5`.
    Layer(u8),
    /// Um limite medido do painel (`screen_image`).
    Limit(ImageLimitError),
    /// A imagem não tem a geometria do painel informado.
    PanelMismatch {
        image_width: u32,
        image_height: u32,
        panel_width: u32,
        panel_height: u32,
    },
    /// O `image` recusou o arquivo (PNG/JPEG/BMP corrompido).
    BadImage {
        format: &'static str,
        detail: String,
    },
    /// O GIF é estruturalmente inválido.
    BadGif(GifError),
}

impl fmt::Display for ScreenDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScreenDecodeError::Empty => f.write_str("imagem vazia: 0 byte"),
            ScreenDecodeError::UnknownFormat { head } => write!(
                f,
                "formato de imagem não reconhecido (primeiros bytes: {head}); aceito: png, jpeg, bmp, gif"
            ),
            ScreenDecodeError::Name { chars, max } => {
                write!(f, "nome com {chars} caracteres > limite de {max}")
            }
            ScreenDecodeError::Layer(layer) => {
                write!(f, "camada {layer}; a tela tem camadas 1 a 5")
            }
            ScreenDecodeError::Limit(error) => write!(f, "{error}"),
            ScreenDecodeError::PanelMismatch {
                image_width,
                image_height,
                panel_width,
                panel_height,
            } => write!(
                f,
                "imagem de {image_width}x{image_height} não é o painel {panel_width}x{panel_height}; redimensione antes de importar"
            ),
            ScreenDecodeError::BadImage { format, detail } => {
                write!(f, "{format} inválido: {detail}")
            }
            ScreenDecodeError::BadGif(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ScreenDecodeError {}

impl From<ImageLimitError> for ScreenDecodeError {
    fn from(error: ImageLimitError) -> Self {
        ScreenDecodeError::Limit(error)
    }
}

impl From<GifError> for ScreenDecodeError {
    fn from(error: GifError) -> Self {
        ScreenDecodeError::BadGif(error)
    }
}

/// Confere o nome do arquivo com a regra do fornecedor (`> 20` recusado).
///
/// A contagem é por `char` (o que o usuário vê), não por byte: um nome com
/// acento não pode valer dois caracteres.
pub fn check_name(name: &str) -> Result<(), ScreenDecodeError> {
    let chars = name.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS {
        return Err(ScreenDecodeError::Name {
            chars,
            max: MAX_NAME_CHARS,
        });
    }
    Ok(())
}

/// Índice de camada 1-based, como o `layer` do app.
pub fn check_layer(layer: u8) -> Result<(), ScreenDecodeError> {
    check_layers(layer).map_err(|error| match error {
        ImageLimitError::Empty { .. } | ImageLimitError::Layers { .. } => {
            ScreenDecodeError::Layer(layer)
        }
        other => ScreenDecodeError::Limit(other),
    })
}

/// Decodifica o arquivo em quadros, sem painel: geometria só contra os tetos
/// medidos globais e o tamanho só contra `max_bytes`.
pub fn decode_frames(
    bytes: &[u8],
    max_bytes: u64,
) -> Result<(ScreenFormat, u32, u32, Vec<ScreenFrame>), ScreenDecodeError> {
    if bytes.is_empty() {
        return Err(ScreenDecodeError::Empty);
    }
    check_file_bytes(bytes.len() as u64, max_bytes)?;
    let format = ScreenFormat::sniff(bytes).ok_or_else(|| ScreenDecodeError::UnknownFormat {
        head: head_hex(bytes),
    })?;

    let (width, height, frames) = match format {
        ScreenFormat::Gif => {
            let image = gif_decode::decode(bytes)?;
            let width = u32::from(image.width);
            let height = u32::from(image.height);
            check_geometry(width, height)?;
            let mut frames = Vec::with_capacity(image.frames.len());
            for frame in image.frames {
                check_frame_delay(frame.delay_cs)?;
                frames.push(ScreenFrame {
                    rgba: frame.rgba,
                    delay_cs: frame.delay_cs,
                });
            }
            (width, height, frames)
        }
        other => {
            let decoded = decode_raster(other, bytes)?;
            let (width, height) = (decoded.width(), decoded.height());
            check_geometry(width, height)?;
            (
                width,
                height,
                vec![ScreenFrame {
                    rgba: decoded.into_raw(),
                    delay_cs: gif_decode::DEFAULT_DELAY_CS,
                }],
            )
        }
    };
    Ok((format, width, height, frames))
}

/// Importa uma arte de tela para um painel concreto: nome, camada, geometria,
/// bytes e contagem de quadros contra as fórmulas medidas do painel.
pub fn load_for_panel(
    name: &str,
    layer: u8,
    bytes: &[u8],
    panel: Panel,
) -> Result<ScreenArt, ScreenDecodeError> {
    check_name(name)?;
    check_layer(layer)?;
    panel.check()?;
    let (format, width, height, frames) = decode_frames(bytes, panel.max_file_bytes())?;
    if width != panel.width || height != panel.height {
        return Err(ScreenDecodeError::PanelMismatch {
            image_width: width,
            image_height: height,
            panel_width: panel.width,
            panel_height: panel.height,
        });
    }
    check_frames(frames.len() as u64, panel.max_frames())?;
    Ok(ScreenArt {
        name: name.to_string(),
        layer,
        width,
        height,
        format,
        frames,
    })
}

fn head_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn decode_raster(
    format: ScreenFormat,
    bytes: &[u8],
) -> Result<image::RgbaImage, ScreenDecodeError> {
    let image_format = match format {
        ScreenFormat::Png => image::ImageFormat::Png,
        ScreenFormat::Jpeg => image::ImageFormat::Jpeg,
        ScreenFormat::Bmp => image::ImageFormat::Bmp,
        ScreenFormat::Gif => unreachable!("GIF tem decoder próprio"),
    };
    let decoded = image::load_from_memory_with_format(bytes, image_format).map_err(|error| {
        ScreenDecodeError::BadImage {
            format: format.as_str(),
            detail: error.to_string(),
        }
    })?;
    Ok(decoded.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signature_wins_over_the_extension() {
        assert_eq!(
            ScreenFormat::sniff(b"\x89PNG\r\n\x1a\nrest"),
            Some(ScreenFormat::Png)
        );
        assert_eq!(
            ScreenFormat::sniff(b"\xFF\xD8\xFF\xE0"),
            Some(ScreenFormat::Jpeg)
        );
        assert_eq!(ScreenFormat::sniff(b"BM\x36\x00"), Some(ScreenFormat::Bmp));
        assert_eq!(ScreenFormat::sniff(b"GIF89a"), Some(ScreenFormat::Gif));
        assert_eq!(ScreenFormat::sniff(b"<svg>"), None);
    }

    #[test]
    fn names_are_counted_in_characters() {
        check_name("tela").unwrap();
        check_name(&"a".repeat(MAX_NAME_CHARS)).unwrap();
        assert_eq!(
            check_name(&"a".repeat(MAX_NAME_CHARS + 1)).unwrap_err(),
            ScreenDecodeError::Name { chars: 21, max: 20 }
        );
        // Quatro caracteres, seis bytes: o limite é do que o usuário vê.
        check_name("ação").unwrap();
        assert_eq!(
            check_name("").unwrap_err(),
            ScreenDecodeError::Name { chars: 0, max: 20 }
        );
    }

    #[test]
    fn an_empty_file_is_refused_before_sniffing() {
        assert_eq!(
            decode_frames(&[], 1024).unwrap_err(),
            ScreenDecodeError::Empty
        );
    }
}
