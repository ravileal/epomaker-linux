//! Decoder de GIF87a/GIF89a próprio, sem dependência de rede.
//!
//! O `image` 0.25 cacheado nesta máquina traz os decoders de PNG, JPEG e BMP,
//! mas o de GIF depende do crate `gif`, que **não** está no cache — e o crate
//! é `--offline` por decisão do repo. Em vez de aceitar `.gif` e falhar na
//! decodificação (o que a CLI faz hoje: lista a extensão e o decoder não
//! existe na build), este módulo implementa o formato:
//!
//! * cabeçalho e Logical Screen Descriptor, Global Color Table;
//! * blocos `0x21` (extensões: Graphic Control para delay/transparência,
//!   comentário, texto, aplicação);
//! * blocos `0x2C` (Image Descriptor, Local Color Table, LZW, entrelace);
//! * `0x3B` (trailer).
//!
//! O resultado é o que a tela precisa: **todos** os quadros da animação, cada
//! um como RGBA do tamanho lógico, com o delay em centésimos de segundo e o
//! descarte (disposal) aplicado entre quadros. Não é um decoder de imagem
//! genérico: não faz composição com quadros anteriores além do descarte, não
//! expande texto e não interpreta aplicações (NETSCAPE de loop fica de fora —
//! o loop é decisão de quem toca a animação).
//!
//! Limites de tamanho e de quadros ficam **fora** daqui: quem chama é
//! [`crate::screen_import`], que aplica as fórmulas medidas do painel antes e
//! depois de decodificar.

use std::fmt;

/// Quadros que um GIF pode declarar antes de o decoder desistir: o teto do
/// formato em si não existe, o teto do nosso uso é o de efeito (255) e este
/// número é a trava de memória do parser.
pub const MAX_DECODED_FRAMES: usize = 1024;

/// Maior lado aceito pelo parser (o painel medido tem 428).
pub const MAX_GIF_SIDE: u16 = 4096;

/// Delay usado quando o quadro não declara um (GIF diz 0 = "o quanto antes",
/// e navegadores usam 100 ms). Centésimos de segundo.
pub const DEFAULT_DELAY_CS: u16 = 10;

/// Um quadro decodificado: RGBA do tamanho lógico da tela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifFrame {
    /// RGBA, `width × height × 4` bytes, já com transparência e descarte.
    pub rgba: Vec<u8>,
    /// Delay em centésimos de segundo.
    pub delay_cs: u16,
}

/// O que saiu do arquivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifImage {
    /// Largura lógica declarada.
    pub width: u16,
    /// Altura lógica declarada.
    pub height: u16,
    /// Quadros, na ordem do arquivo.
    pub frames: Vec<GifFrame>,
}

/// Por que o arquivo não decodificou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GifError {
    /// Sem `GIF87a`/`GIF89a` nos seis primeiros bytes.
    NotGif,
    /// O arquivo acaba antes do bloco que o parser precisa.
    Truncated { offset: usize },
    /// Byte de bloco que o formato não define.
    UnknownBlock { offset: usize, byte: u8 },
    /// Código LZW inválido (fluxo sem clear/end, código fora da tabela).
    Lzw { detail: String },
    /// Cabeçalho coerente mas dimensões fora do que o parser aceita.
    Geometry { width: u16, height: u16, limit: u16 },
    /// Mais quadros do que o parser aceita.
    TooManyFrames { frames: usize, limit: usize },
}

impl fmt::Display for GifError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GifError::NotGif => f.write_str("não é GIF: faltam os bytes `GIF87a`/`GIF89a`"),
            GifError::Truncated { offset } => {
                write!(f, "GIF truncado no byte {offset}")
            }
            GifError::UnknownBlock { offset, byte } => {
                write!(f, "GIF: bloco 0x{byte:02X} desconhecido no byte {offset}")
            }
            GifError::Lzw { detail } => write!(f, "GIF: LZW inválido ({detail})"),
            GifError::Geometry {
                width,
                height,
                limit,
            } => write!(
                f,
                "GIF de {width}x{height}: lado acima do limite de {limit}"
            ),
            GifError::TooManyFrames { frames, limit } => {
                write!(f, "GIF com {frames} quadros > limite de {limit}")
            }
        }
    }
}

impl std::error::Error for GifError {}

/// `true` quando os bytes começam com a assinatura de GIF.
pub fn looks_like_gif(bytes: &[u8]) -> bool {
    bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a")
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn byte(&mut self) -> Result<u8, GifError> {
        let value = *self
            .bytes
            .get(self.pos)
            .ok_or(GifError::Truncated { offset: self.pos })?;
        self.pos += 1;
        Ok(value)
    }

    fn le16(&mut self) -> Result<u16, GifError> {
        let low = self.byte()?;
        let high = self.byte()?;
        Ok(u16::from(low) | u16::from(high) << 8)
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], GifError> {
        let end = self
            .pos
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(GifError::Truncated { offset: self.pos })?;
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    /// Concatena os sub-blocos até o terminador `00` (bloco vazio).
    fn sub_blocks(&mut self) -> Result<Vec<u8>, GifError> {
        let mut out = Vec::new();
        loop {
            let len = self.byte()? as usize;
            if len == 0 {
                return Ok(out);
            }
            out.extend_from_slice(self.take(len)?);
        }
    }

    /// Pula sub-blocos (extensões que não interessam).
    fn skip_sub_blocks(&mut self) -> Result<(), GifError> {
        loop {
            let len = self.byte()? as usize;
            if len == 0 {
                return Ok(());
            }
            self.take(len)?;
        }
    }
}

fn palette(bytes: &[u8]) -> Vec<[u8; 3]> {
    bytes
        .chunks_exact(3)
        .map(|chunk| [chunk[0], chunk[1], chunk[2]])
        .collect()
}

/// Decodifica o arquivo inteiro, com todos os quadros já compostos.
pub fn decode(bytes: &[u8]) -> Result<GifImage, GifError> {
    if !looks_like_gif(bytes) {
        return Err(GifError::NotGif);
    }
    let mut reader = Reader::new(bytes);
    reader.pos = 6;

    let width = reader.le16()?;
    let height = reader.le16()?;
    if width == 0 || height == 0 {
        return Err(GifError::Truncated { offset: 6 });
    }
    if width > MAX_GIF_SIDE || height > MAX_GIF_SIDE {
        return Err(GifError::Geometry {
            width,
            height,
            limit: MAX_GIF_SIDE,
        });
    }
    let packed = reader.byte()?;
    reader.byte()?; // background colour index
    reader.byte()?; // pixel aspect ratio

    let global = if packed & 0x80 != 0 {
        let entries = 1usize << ((packed & 0x07) as usize + 1);
        Some(palette(reader.take(entries * 3)?))
    } else {
        None
    };

    let mut canvas = vec![0u8; usize::from(width) * usize::from(height) * 4];
    let mut frames: Vec<GifFrame> = Vec::new();
    // Estado do quadro anterior, para o descarte (disposal).
    let mut pending_delay = 0u16;
    let mut pending_transparent: Option<u8> = None;
    let mut pending_disposal = 0u8;
    let mut previous: Option<(u16, u16, u16, u16, u8, Vec<u8>)> = None;

    loop {
        let marker = reader.byte()?;
        match marker {
            0x3B => break,
            0x21 => {
                let label = reader.byte()?;
                if label == 0xF9 {
                    let size = reader.byte()? as usize;
                    if size < 4 {
                        return Err(GifError::Truncated { offset: reader.pos });
                    }
                    let block = reader.take(size)?;
                    let flags = block[0];
                    pending_disposal = (flags >> 2) & 0x07;
                    let delay = u16::from(block[1]) | u16::from(block[2]) << 8;
                    pending_delay = if delay == 0 { DEFAULT_DELAY_CS } else { delay };
                    pending_transparent = if flags & 0x01 != 0 {
                        Some(block[3])
                    } else {
                        None
                    };
                    reader.skip_sub_blocks()?;
                } else {
                    // Comentário, texto, aplicação: não muda pixel.
                    reader.skip_sub_blocks()?;
                }
            }
            0x2C => {
                let left = reader.le16()?;
                let top = reader.le16()?;
                let frame_width = reader.le16()?;
                let frame_height = reader.le16()?;
                let flags = reader.byte()?;
                let local = if flags & 0x80 != 0 {
                    let entries = 1usize << ((flags & 0x07) as usize + 1);
                    Some(palette(reader.take(entries * 3)?))
                } else {
                    None
                };
                let min_code_size = reader.byte()?;
                let data = reader.sub_blocks()?;
                let indices = lzw_decode(min_code_size, &data)?;
                let needed = usize::from(frame_width) * usize::from(frame_height);
                if indices.len() < needed {
                    return Err(GifError::Lzw {
                        detail: format!("{} índices para {needed} pixels", indices.len()),
                    });
                }

                // Descarte do quadro anterior, antes de desenhar este.
                if let Some((pleft, ptop, pwidth, pheight, disposal, snapshot)) = previous.take() {
                    match disposal {
                        2 => clear_rect(&mut canvas, width, pleft, ptop, pwidth, pheight),
                        3 => restore_rect(
                            &mut canvas,
                            width,
                            pleft,
                            ptop,
                            pwidth,
                            pheight,
                            &snapshot,
                        ),
                        _ => {}
                    }
                }
                let snapshot = rect_bytes(&canvas, width, left, top, frame_width, frame_height);

                let table = local.as_deref().or(global.as_deref());
                draw_frame(
                    &mut canvas,
                    width,
                    height,
                    left,
                    top,
                    frame_width,
                    frame_height,
                    flags & 0x40 != 0,
                    &indices,
                    table,
                    pending_transparent,
                );

                frames.push(GifFrame {
                    rgba: canvas.clone(),
                    delay_cs: pending_delay,
                });
                if frames.len() > MAX_DECODED_FRAMES {
                    return Err(GifError::TooManyFrames {
                        frames: frames.len(),
                        limit: MAX_DECODED_FRAMES,
                    });
                }
                previous = Some((
                    left,
                    top,
                    frame_width,
                    frame_height,
                    pending_disposal,
                    snapshot,
                ));
                pending_delay = DEFAULT_DELAY_CS;
                pending_transparent = None;
                pending_disposal = 0;
            }
            other => {
                return Err(GifError::UnknownBlock {
                    offset: reader.pos - 1,
                    byte: other,
                })
            }
        }
    }

    if frames.is_empty() {
        return Err(GifError::Truncated { offset: reader.pos });
    }
    Ok(GifImage {
        width,
        height,
        frames,
    })
}

fn pixel_offset(width: u16, x: u16, y: u16) -> usize {
    (usize::from(y) * usize::from(width) + usize::from(x)) * 4
}

fn rect_bytes(
    canvas: &[u8],
    width: u16,
    left: u16,
    top: u16,
    rect_width: u16,
    rect_height: u16,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(usize::from(rect_width) * usize::from(rect_height) * 4);
    for row in 0..rect_height {
        let start = pixel_offset(width, left, top + row);
        let end = start + usize::from(rect_width) * 4;
        out.extend_from_slice(&canvas[start..end]);
    }
    out
}

fn clear_rect(
    canvas: &mut [u8],
    width: u16,
    left: u16,
    top: u16,
    rect_width: u16,
    rect_height: u16,
) {
    for row in 0..rect_height {
        let start = pixel_offset(width, left, top + row);
        let end = start + usize::from(rect_width) * 4;
        canvas[start..end].fill(0);
    }
}

fn restore_rect(
    canvas: &mut [u8],
    width: u16,
    left: u16,
    top: u16,
    rect_width: u16,
    rect_height: u16,
    snapshot: &[u8],
) {
    for row in 0..rect_height {
        let start = pixel_offset(width, left, top + row);
        let source = usize::from(row) * usize::from(rect_width) * 4;
        let end = start + usize::from(rect_width) * 4;
        canvas[start..end].copy_from_slice(&snapshot[source..source + usize::from(rect_width) * 4]);
    }
}

/// Ordem de linhas de um quadro entrelaçado (GIF 89a, 4 passes).
const INTERLACE_PASSES: [(u16, u16); 4] = [(0, 8), (4, 8), (2, 4), (1, 2)];

#[allow(clippy::too_many_arguments)]
fn draw_frame(
    canvas: &mut [u8],
    canvas_width: u16,
    canvas_height: u16,
    left: u16,
    top: u16,
    frame_width: u16,
    frame_height: u16,
    interlaced: bool,
    indices: &[u8],
    table: Option<&[[u8; 3]]>,
    transparent: Option<u8>,
) {
    let mut row = 0u16;
    // O quadro entrelaçado guarda as linhas **na ordem dos passes**; o índice
    // de leitura avança de 1 em 1, enquanto o destino salta (0, 8, 16…, 4, 12…).
    let mut source_row = 0u16;
    let emit = |canvas: &mut [u8], row: u16, source_row: u16| {
        for column in 0..frame_width {
            let x = left + column;
            let y = top + row;
            if x >= canvas_width || y >= canvas_height {
                continue;
            }
            let index =
                indices[usize::from(source_row) * usize::from(frame_width) + usize::from(column)];
            if Some(index) == transparent {
                // Pixel transparente deixa o que já estava no canvas.
                continue;
            }
            let rgb = match table {
                Some(colors) => colors.get(usize::from(index)).copied().unwrap_or([0, 0, 0]),
                None => [index, index, index],
            };
            let offset = pixel_offset(canvas_width, x, y);
            canvas[offset] = rgb[0];
            canvas[offset + 1] = rgb[1];
            canvas[offset + 2] = rgb[2];
            canvas[offset + 3] = 0xFF;
        }
    };

    if interlaced {
        for (start, step) in INTERLACE_PASSES {
            let mut y = start;
            while y < frame_height {
                emit(canvas, y, source_row);
                source_row += 1;
                y += step;
            }
        }
    } else {
        while row < frame_height {
            emit(canvas, row, source_row);
            source_row += 1;
            row += 1;
        }
    }
}

/// LZW do GIF: códigos de tamanho variável, clear/end, tabela até 4096.
fn lzw_decode(min_code_size: u8, data: &[u8]) -> Result<Vec<u8>, GifError> {
    if !(2..=8).contains(&min_code_size) {
        return Err(GifError::Lzw {
            detail: format!("tamanho mínimo de código {min_code_size} fora de 2..=8"),
        });
    }
    let clear_code = 1u16 << min_code_size;
    let end_code = clear_code + 1;
    let mut code_size = u32::from(min_code_size) + 1;
    let mut dictionary: Vec<Vec<u8>> = Vec::with_capacity(4096);
    let reset = |dictionary: &mut Vec<Vec<u8>>, code_size: &mut u32| {
        dictionary.clear();
        for index in 0..clear_code {
            dictionary.push(vec![index as u8]);
        }
        dictionary.push(Vec::new()); // clear
        dictionary.push(Vec::new()); // end
        *code_size = u32::from(min_code_size) + 1;
    };
    reset(&mut dictionary, &mut code_size);

    let mut out: Vec<u8> = Vec::new();
    let mut previous: Option<Vec<u8>> = None;
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    let mut cursor = 0usize;

    loop {
        while bits < code_size {
            let byte = *data.get(cursor).ok_or_else(|| GifError::Lzw {
                detail: "fluxo termina antes do código de fim".to_string(),
            })?;
            cursor += 1;
            buffer |= u32::from(byte) << bits;
            bits += 8;
        }
        let mask = (1u32 << code_size) - 1;
        let code = (buffer & mask) as u16;
        buffer >>= code_size;
        bits -= code_size;

        if code == clear_code {
            reset(&mut dictionary, &mut code_size);
            previous = None;
            continue;
        }
        if code == end_code {
            break;
        }

        let entry = if usize::from(code) < dictionary.len() {
            let entry = dictionary[usize::from(code)].clone();
            if let Some(prev) = &previous {
                let mut next = prev.clone();
                next.push(entry[0]);
                if dictionary.len() < 4096 {
                    dictionary.push(next);
                }
            }
            entry
        } else {
            // Caso KwKwK: o código é o próximo a ser criado.
            let prev = previous.clone().ok_or_else(|| GifError::Lzw {
                detail: format!("código {code} sem dicionário anterior"),
            })?;
            let mut entry = prev.clone();
            entry.push(prev[0]);
            if dictionary.len() < 4096 {
                dictionary.push(entry.clone());
            }
            entry
        };
        out.extend_from_slice(&entry);
        previous = Some(entry);

        if dictionary.len() == 1 << code_size && code_size < 12 {
            code_size += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_gif_signatures_are_accepted() {
        assert!(looks_like_gif(b"GIF89a\x01\x00"));
        assert!(looks_like_gif(b"GIF87a"));
        assert!(!looks_like_gif(b"BM\x00\x00"));
        assert!(!looks_like_gif(b"GIF"));
        assert_eq!(decode(b"nope"), Err(GifError::NotGif));
    }

    #[test]
    fn an_empty_stream_is_truncated_not_a_panic() {
        assert_eq!(decode(b"GIF89a"), Err(GifError::Truncated { offset: 6 }));
    }
}
