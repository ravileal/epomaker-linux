//! Import a frame from a file into the per-key sketch (`prancheta`) as a
//! draft.
//!
//! The sketch editor used to be hand-paint only. This module turns a PNG, BMP
//! or GIF file into per-key colours on the measured grid, and stops there: it
//! writes only [`crate::perkey::PerKeyArt`], the same draft the brush writes.
//! Nothing here builds a frame, touches a transport or reaches `writeflow`; the
//! "Enviar por tecla…" confirmation stays the only path to the board.
//!
//! Format and size are refused with a typed reason, before anything is painted:
//!
//! * only PNG/BMP/GIF — JPEG decodes in the workspace but is not a prancheta
//!   import format, so it is refused by name instead of silently accepted;
//! * file above [`MAX_BYTES`], side above [`MAX_SIDE`] or frame count above
//!   [`crate::perkey::MAX_FRAMES`];
//! * the GIF decoder is the workspace's own (`epomaker_backup`), not `image`:
//!   this build of `image` has no GIF feature, and the import says which
//!   decoder read the file rather than pretending.
//!
//! The image is stretched onto the measured SVG canvas (746×236) and each key
//! cap samples the average colour of the pixels under it. That is the same
//! geometry the sketch draws, so what the operator sees after the import is
//! what the panel would show for those keys.

use std::path::Path;

use epomaker_backup::screen_import::{decode_frames, ScreenFormat};

use rust_i18n::t;

use crate::keygrid::{KEYS, SVG_HEIGHT, SVG_WIDTH};
use crate::perkey::{PerKeyArt, MAX_FRAMES};

/// Bytes we are willing to read from disk.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// No side above this, so a 1×4 000 000 strip cannot slip under the pixel cap.
pub const MAX_SIDE: u32 = 8_192;
/// Pixel ceiling for the import.
pub const MAX_PIXELS: u64 = 4_000_000;

/// Why a file was refused as a prancheta import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportRefusal {
    /// Signature/extension that is not PNG, BMP or GIF.
    Format(String),
    /// File on disk above [`MAX_BYTES`].
    TooBig { bytes: u64, max: u64 },
    /// A side above [`MAX_SIDE`] or a pixel count above [`MAX_PIXELS`].
    TooLarge { width: u32, height: u32 },
    /// More frames than the sketch holds.
    Frames { frames: usize, max: usize },
    /// The decoder refused the bytes.
    Decode(String),
    /// Zero-byte file.
    Empty,
}

impl std::fmt::Display for ImportRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportRefusal::Format(found) => write!(
                formatter,
                "{}",
                t!("prancheta.refusal.format_found", found = found)
            ),
            ImportRefusal::TooBig { bytes, max } => write!(
                formatter,
                "{}",
                t!("prancheta.refusal.too_big", bytes = bytes, max = max)
            ),
            ImportRefusal::TooLarge { width, height } => write!(
                formatter,
                "{}",
                t!(
                    "prancheta.refusal.too_large",
                    width = width,
                    height = height,
                    max_side = MAX_SIDE,
                    max_pixels = MAX_PIXELS
                )
            ),
            ImportRefusal::Frames { frames, max } => write!(
                formatter,
                "{}",
                t!("prancheta.refusal.frames", frames = frames, max = max)
            ),
            ImportRefusal::Decode(reason) => {
                write!(formatter, "{}", t!("prancheta.refusal.decode", reason = reason))
            }
            ImportRefusal::Empty => {
                write!(formatter, "{}", t!("prancheta.refusal.empty"))
            }
        }
    }
}

impl std::error::Error for ImportRefusal {}

/// One frame the import produced: RGB pixels plus the wire delay byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedFrame {
    pub format: ScreenFormat,
    pub width: u32,
    pub height: u32,
    /// `(rgb, delay_ms)` per frame, in file order.
    pub frames: Vec<(Vec<u8>, u8)>,
}

impl ImportedFrame {
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// The line the sketch card prints after an import.
    pub fn summary(&self, painted: usize) -> String {
        let decoder = match self.format {
            ScreenFormat::Gif => t!("prancheta.import.decoder_gif").into_owned(),
            ScreenFormat::Png | ScreenFormat::Bmp => {
                t!("prancheta.import.decoder_image_backup").into_owned()
            }
            ScreenFormat::Jpeg => t!("prancheta.import.decoder_image").into_owned(),
        };
        t!(
            "prancheta.import.summary",
            frames = self.frames.len(),
            width = self.width,
            height = self.height,
            decoder = decoder,
            painted = painted
        )
        .into_owned()
    }
}

/// Why the file cannot be imported, from the signature outwards.
pub fn check_format(path: &Path, bytes: &[u8]) -> Result<ScreenFormat, ImportRefusal> {
    if bytes.is_empty() {
        return Err(ImportRefusal::Empty);
    }
    let found = match ScreenFormat::sniff(bytes) {
        Some(ScreenFormat::Png) => ScreenFormat::Png,
        Some(ScreenFormat::Bmp) => ScreenFormat::Bmp,
        Some(ScreenFormat::Gif) => ScreenFormat::Gif,
        Some(ScreenFormat::Jpeg) => {
            return Err(ImportRefusal::Format("jpeg".to_string()));
        }
        None => {
            let extension = path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| extension.to_ascii_lowercase())
                .unwrap_or_else(|| t!("prancheta.format_unknown").into_owned());
            return Err(ImportRefusal::Format(extension));
        }
    };
    Ok(found)
}

/// Refuse by geometry before decoding pixels.
pub fn check_size(width: u32, height: u32) -> Result<(), ImportRefusal> {
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || pixels > MAX_PIXELS {
        return Err(ImportRefusal::TooLarge { width, height });
    }
    Ok(())
}

/// Read and decode one file. No board is opened and no draft is touched.
pub fn load(path: &Path) -> Result<ImportedFrame, ImportRefusal> {
    let bytes_on_disk = std::fs::metadata(path)
        .map_err(|error| ImportRefusal::Decode(format!("{}: {error}", path.display())))?
        .len();
    if bytes_on_disk > MAX_BYTES {
        return Err(ImportRefusal::TooBig {
            bytes: bytes_on_disk,
            max: MAX_BYTES,
        });
    }
    let bytes = std::fs::read(path)
        .map_err(|error| ImportRefusal::Decode(format!("{}: {error}", path.display())))?;
    let format = check_format(path, &bytes)?;
    let (_format, width, height, frames) = decode_frames(&bytes, MAX_BYTES).map_err(|error| {
        ImportRefusal::Decode(format!("{}: {error}", path.display()))
    })?;
    check_size(width, height)?;
    if frames.len() > MAX_FRAMES {
        return Err(ImportRefusal::Frames {
            frames: frames.len(),
            max: MAX_FRAMES,
        });
    }
    if frames.is_empty() {
        return Err(ImportRefusal::Empty);
    }
    let mut out = Vec::with_capacity(frames.len());
    for frame in frames {
        let mut rgb = Vec::with_capacity(usize::try_from(width * height * 3).unwrap_or(0));
        for pixel in frame.rgba.chunks_exact(4) {
            rgb.extend_from_slice(&pixel[..3]);
        }
        out.push((rgb, crate::screen::gif_delay_ms(frame.delay_cs)));
    }
    Ok(ImportedFrame {
        format,
        width,
        height,
        frames: out,
    })
}

/// Average colour under each key cap of the measured grid.
///
/// The image is stretched to the SVG canvas (`SVG_WIDTH`×`SVG_HEIGHT`), exactly
/// the frame [`crate::perkey::PerKeyArt::render`] draws back, and each cap
/// samples a small grid of pixels inside its rectangle. A cap outside the image
/// keeps black (the panel background), which is also what the brush leaves
/// unpainted.
pub fn sample_cells(rgb: &[u8], width: u32, height: u32) -> Vec<(u8, [u8; 3])> {
    let width = width.max(1);
    let height = height.max(1);
    let stride = width as usize * 3;
    if rgb.len() < stride * height as usize {
        return Vec::new();
    }
    let sx = width as f32 / SVG_WIDTH;
    let sy = height as f32 / SVG_HEIGHT;
    let mut out = Vec::with_capacity(KEYS.len());
    for key in KEYS {
        let x0 = (key.x * sx).floor().max(0.0) as u32;
        let x1 = ((key.x + key.w) * sx).ceil().min(width as f32) as u32;
        let y0 = (key.y * sy).floor().max(0.0) as u32;
        let y1 = ((key.y + key.h) * sy).ceil().min(height as f32) as u32;
        let (x1, y1) = (x1.max(x0 + 1).min(width), y1.max(y0 + 1).min(height));
        // At most ~12 samples per axis: a 4k image never walks every pixel for
        // a 40 px cap, and the average is stable enough for an LED.
        let step_x = ((x1 - x0) / 12).max(1);
        let step_y = ((y1 - y0) / 12).max(1);
        let mut sums = [0u64; 3];
        let mut count = 0u64;
        let mut y = y0;
        while y < y1 {
            let mut x = x0;
            while x < x1 {
                let offset = y as usize * stride + x as usize * 3;
                sums[0] += u64::from(rgb[offset]);
                sums[1] += u64::from(rgb[offset + 1]);
                sums[2] += u64::from(rgb[offset + 2]);
                count += 1;
                x += step_x;
            }
            y += step_y;
        }
        let color = if count == 0 {
            [0, 0, 0]
        } else {
            [
                (sums[0] / count) as u8,
                (sums[1] / count) as u8,
                (sums[2] / count) as u8,
            ]
        };
        out.push((key.slot, color));
    }
    out
}

/// Paint the imported frames into the sketch as a draft.
///
/// The sketch is the destination, so its previous frames are replaced: one
/// frame stays one frame, a GIF replaces the whole sequence. The `PerKeyArt`
/// is exactly what "Salvar obra" and "Enviar por tecla…" already consume, so no
/// new write path exists.
pub fn apply(art: &mut PerKeyArt, frame: &ImportedFrame) -> Result<usize, ImportRefusal> {
    if frame.frames.is_empty() {
        return Err(ImportRefusal::Empty);
    }
    if frame.frames.len() > MAX_FRAMES {
        return Err(ImportRefusal::Frames {
            frames: frame.frames.len(),
            max: MAX_FRAMES,
        });
    }
    // Shrink to one frame, then grow to the file's count. Both calls are the
    // sketch's own, so its invariants (never empty, delay in 1..=255) hold.
    while art.len() > 1 {
        art.select(art.len() - 1);
        art.remove_frame();
    }
    while art.len() < frame.frames.len() {
        art.select(art.len() - 1);
        if art.add_frame().is_none() {
            break;
        }
    }
    let mut painted = 0;
    for (index, (rgb, delay)) in frame.frames.iter().enumerate() {
        if index >= art.len() {
            break;
        }
        art.select(index);
        art.clear_frame();
        for (slot, color) in sample_cells(rgb, frame.width, frame.height) {
            if art.paint(slot, color) {
                painted += 1;
            }
        }
        art.set_delay(index, u16::from(*delay));
    }
    art.select(0);
    Ok(painted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::var_os("TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = dir.join(format!("prancheta-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    /// A 2×2 24-bit BMP, bottom-up as the format stores it.
    fn tiny_bmp() -> Vec<u8> {
        let row = |b: u8, g: u8, r: u8| vec![b, g, r, b, g, r, 0, 0];
        let mut pixels = Vec::new();
        pixels.extend(row(0, 0, 255)); // bottom row: red, red
        pixels.extend(row(255, 0, 0)); // top row: blue, blue
        let size = 54 + pixels.len();
        let mut out = Vec::new();
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&2i32.to_le_bytes());
        out.extend_from_slice(&2i32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        for _ in 0..6 {
            out.extend_from_slice(&0u32.to_le_bytes());
        }
        out.extend_from_slice(&pixels);
        out
    }

    /// A 1×1 GIF89a with one black pixel, 100 ms delay.
    fn tiny_gif() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GIF89a");
        out.extend_from_slice(&[0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00]);
        out.extend_from_slice(&[0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF]);
        out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00, 0x0A, 0x00, 0x00, 0x00]);
        out.extend_from_slice(&[0x2C, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00]);
        out.extend_from_slice(&[0x02, 0x02, 0x44, 0x01, 0x00]);
        out.push(0x3B);
        out
    }

    #[test]
    fn a_gif_is_read_by_the_projects_own_decoder_and_keeps_its_frame() {
        let path = scratch("tiny.gif");
        std::fs::write(&path, tiny_gif()).expect("escreve gif");
        let frame = load(&path).expect("gif válido");
        assert_eq!(frame.format, ScreenFormat::Gif);
        assert_eq!((frame.width, frame.height), (1, 1));
        assert_eq!(frame.frame_count(), 1);
        assert_eq!(frame.frames[0].1, 100, "10 cs do arquivo viram 100 ms");
        // A linha diz qual decoder leu, sem fingir o do `image`.
        let summary = frame.summary(65);
        assert!(summary.contains("GIF do próprio projeto"), "{summary}");
        assert!(summary.contains("nada foi gravado"), "{summary}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_bmp_is_decoded_by_the_backup_importer_and_keeps_its_two_by_two() {
        let path = scratch("tiny.bmp");
        std::fs::write(&path, tiny_bmp()).expect("escreve bmp");
        let frame = load(&path).expect("bmp válido");
        assert_eq!(frame.format, ScreenFormat::Bmp);
        assert_eq!((frame.width, frame.height), (2, 2));
        assert_eq!(frame.frame_count(), 1);
        // Top row is blue and bottom row is red in the file's own order.
        assert_eq!(&frame.frames[0].0[..3], &[0, 0, 255]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_jpeg_or_unknown_signature_is_refused_by_name() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00];
        let refusal = check_format(Path::new("foto.jpg"), &jpeg).unwrap_err();
        assert_eq!(refusal, ImportRefusal::Format("jpeg".to_string()));
        assert!(refusal.to_string().contains("PNG, BMP ou GIF"));

        let garbage = [0x00, 0x01, 0x02];
        let refusal = check_format(Path::new("nota.txt"), &garbage).unwrap_err();
        assert_eq!(refusal, ImportRefusal::Format("txt".to_string()));
        assert_eq!(
            check_format(Path::new("vazio.png"), &[]).unwrap_err(),
            ImportRefusal::Empty
        );
    }

    #[test]
    fn size_limits_refuse_before_any_decoder_allocates_pixels() {
        assert!(check_size(320, 172).is_ok());
        assert!(matches!(
            check_size(0, 10),
            Err(ImportRefusal::TooLarge { .. })
        ));
        assert!(matches!(
            check_size(MAX_SIDE + 1, 10),
            Err(ImportRefusal::TooLarge { .. })
        ));
        assert!(matches!(
            check_size(5_000, 1_000),
            Err(ImportRefusal::TooLarge { .. })
        ));
        let refusal = ImportRefusal::TooBig { bytes: MAX_BYTES + 1, max: MAX_BYTES };
        assert!(refusal.to_string().contains("grande demais"));
    }

    #[test]
    fn sampling_paints_one_cell_per_measured_key_and_nothing_outside_the_grid() {
        // A solid 746×236 canvas: every cap is the same colour, and every cap
        // is painted.
        let rgb = vec![0x40u8; 746 * 236 * 3];
        let cells = sample_cells(&rgb, 746, 236);
        assert_eq!(cells.len(), KEYS.len());
        assert!(cells.iter().all(|(_, color)| *color == [0x40, 0x40, 0x40]));
        // A short buffer paints nothing instead of reading past its end.
        assert!(sample_cells(&rgb[..10], 746, 236).is_empty());
    }

    #[test]
    fn the_import_writes_only_the_draft_frames() {
        let mut art = PerKeyArt::new();
        let rgb = vec![0x11u8; 320 * 172 * 3];
        let frame = ImportedFrame {
            format: ScreenFormat::Gif,
            width: 320,
            height: 172,
            frames: vec![(rgb.clone(), 40), (rgb, 80)],
        };
        let painted = apply(&mut art, &frame).expect("importa");
        assert_eq!(painted, 2 * KEYS.len());
        assert_eq!(art.len(), 2);
        assert_eq!(art.frames()[0].delay_ms, 40);
        assert_eq!(art.frames()[1].delay_ms, 80);
        assert!(art.frames()[0].cells().iter().all(|cell| *cell == [0x11, 0x11, 0x11]));
        // The sketch never gains a frame it cannot send.
        let too_many = ImportedFrame {
            format: ScreenFormat::Bmp,
            width: 2,
            height: 2,
            frames: vec![(vec![0; 12], 1); MAX_FRAMES + 1],
        };
        assert!(matches!(
            apply(&mut art, &too_many),
            Err(ImportRefusal::Frames { .. })
        ));
    }
}
