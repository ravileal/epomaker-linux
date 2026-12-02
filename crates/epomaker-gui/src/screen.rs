//! Tela — the app-channel screen/OLED path (`0x25`/`0x29` image chunks plus
//! the `0x27`/`0x28`/`0x2B`/`0x2E`/`0xAC` single-frame commands).
//!
//! This is the other screen path from the keyboard image upload that
//! `screen-sync` drives: the bytes come from `sonix-codec::screen`, the same
//! header `[cmd, frame, frameCount, delay, page LE16, len, ck]` with 56-byte
//! pages and `sum_complement` at byte 7. Nothing was confirmed on a board yet,
//! so every plan here is built behind the "avançado" switch and the window
//! says "não verificado em hardware" next to it.
//!
//! The library is used directly (requirement: prefer it when it exposes the
//! functions); no subprocess is involved. [`plan_for_image`] and friends only
//! *build* packets — [`run_plan`] is the single function that opens the HID,
//! and it refuses a dry-run plan before touching anything. That split is what
//! the "o plano não envia nada" test exercises.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use epomaker_hid::{Transport, REPORT_LEN};
use sonix_codec::screen::{
    brightness_packet, clear_screen_packet, clock_packet, effect_packet, language_packet, ClearAck,
    ScreenFrame, ScreenImage, MAX_BRIGHTNESS, SCREEN_CHUNK_BYTES,
};
pub use sonix_codec::screen::{PixelFormat, ScreenLanguage, ScreenPanel};

/// Factory pause between two pages: the vendor app sleeps 5 ms after each
/// chunk (`sonix-codec/src/screen.rs`, cited from the bundle).
pub const PAGE_GAP_MS: u64 = 5;

/// How many pages the confirmation dialog shows at each end.
const SAMPLE_PAGES: usize = 2;

/// Round-trip wait for the `AC AA AA 55 55` clear acknowledgement.
const ACK_SETTLE_MS: u64 = 100;

/// A page shown in the confirmation dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub label: String,
    pub hex: String,
}

/// What the tab was asked to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenKind {
    Image,
    Animation,
    Clock,
    Clear,
    Language,
    Brightness,
    Effect,
}

impl ScreenKind {
    pub const fn name(self) -> &'static str {
        match self {
            ScreenKind::Image => "imagem",
            ScreenKind::Animation => "animação",
            ScreenKind::Clock => "relógio",
            ScreenKind::Clear => "limpar",
            ScreenKind::Language => "idioma",
            ScreenKind::Brightness => "brilho",
            ScreenKind::Effect => "efeito",
        }
    }
}

/// A built plan: every byte that would go on the wire, plus what the dialog
/// shows. `packets` is shared (`Arc`) so cloning the pending confirmation once
/// per frame does not copy a megabyte of pages.
#[derive(Clone, Debug)]
pub struct ScreenPlan {
    pub kind: ScreenKind,
    pub headline: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub panel: ScreenPanel,
    pub format: PixelFormat,
    pub frames: usize,
    pub pages_per_frame: usize,
    /// `packets.len()`: pages of the image, or 1 for a single-frame command.
    pub total_pages: usize,
    pub delay_ms: u8,
    pub page_gap_ms: u64,
    pub origin: String,
    pub packets: Arc<Vec<[u8; REPORT_LEN]>>,
    pub first: Vec<Sample>,
    pub last: Vec<Sample>,
    pub dry_run: bool,
}

impl ScreenPlan {
    /// The exact frame of a one-page command, for the dialog.
    pub fn single_frame(&self) -> Option<[u8; REPORT_LEN]> {
        self.packets.as_ref().first().copied()
    }

    pub fn format_label(&self) -> &'static str {
        format_label(self.format)
    }
}

/// The result line the tab shows after a send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenOutcome {
    pub sent: usize,
    pub elapsed_ms: u128,
    pub simulated: bool,
    pub ack: Option<String>,
}

/// The formats the panel takes. `Rgb888` is the same payload with 3-byte
/// pixels and opcode `0x29`; the artifact does not establish channel order.
pub fn format_label(format: PixelFormat) -> &'static str {
    match format {
        PixelFormat::Rgb565 => "rgb565 (0x25, 2 B/pixel, big-endian)",
        PixelFormat::Rgb888 => "rgb888 (0x29, 3 B/pixel, ordem de canal não estabelecida)",
    }
}

/// Published geometries, exactly the codec presets. 320×172 appears twice;
/// the keyboard preset (50 frames) wins, like the CLI does.
pub const PANELS: [ScreenPanel; 4] = [
    ScreenPanel::KEYBOARD_320X172,
    ScreenPanel::KEYBOARD_240X240,
    ScreenPanel::KEYBOARD_394X142,
    ScreenPanel::HIT_320X172,
];

/// Pages one frame occupies: `ceil(width * height * bpp / 56)`.
pub fn pages_for(panel: ScreenPanel, format: PixelFormat) -> usize {
    panel.frame_bytes(format).div_ceil(SCREEN_CHUNK_BYTES)
}

/// Resolve a panel from an image's pixel size. Anything outside the published
/// geometries is refused before a single HID byte exists.
pub fn panel_for(width: u32, height: u32) -> Result<ScreenPanel, String> {
    let (Ok(width), Ok(height)) = (u16::try_from(width), u16::try_from(height)) else {
        return Err(format!(
            "{width}x{height}: dimensões fora do contrato de tela \
             (320x172, 240x240 ou 394x142); nada foi enviado"
        ));
    };
    PANELS
        .iter()
        .find(|panel| panel.width == width && panel.height == height)
        .copied()
        .map(|panel| {
            if panel.width == 320 && panel.height == 172 {
                ScreenPanel::KEYBOARD_320X172
            } else {
                panel
            }
        })
        .ok_or_else(|| {
            format!(
                "{width}x{height}: o contrato do codec só aceita 320x172, 240x240 ou \
                 394x142; nada foi enviado"
            )
        })
}

/// Check a packed pixel buffer against the panel contract.
pub fn validate_payload(
    panel: ScreenPanel,
    format: PixelFormat,
    payload_len: usize,
) -> Result<(), String> {
    let expected = panel.frame_bytes(format);
    if payload_len != expected {
        return Err(format!(
            "payload de {payload_len} B não cabe no painel {}x{} {}: o contrato pede \
             {expected} B; nada foi enviado",
            panel.width,
            panel.height,
            format_label(format)
        ));
    }
    Ok(())
}

/// RGB565 big-endian, exactly like the vendor app (`p >> 8`, then `p & 255`).
pub fn pack_rgb565(pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() / 3 * 2);
    for chunk in pixels.chunks_exact(3) {
        let [r, g, b] = [chunk[0], chunk[1], chunk[2]];
        let value = (u16::from(r & 0xF8) << 8) | (u16::from(g & 0xFC) << 3) | (u16::from(b) >> 3);
        out.push((value >> 8) as u8);
        out.push((value & 0xFF) as u8);
    }
    out
}

/// RGB888: channels pass through unchanged.
pub fn pack_rgb888(pixels: &[u8]) -> Vec<u8> {
    pixels.to_vec()
}

/// Pack an RGB buffer for the chosen format.
pub fn pack(pixels: &[u8], format: PixelFormat) -> Vec<u8> {
    match format {
        PixelFormat::Rgb565 => pack_rgb565(pixels),
        PixelFormat::Rgb888 => pack_rgb888(pixels),
    }
}

/// A decoded image, kept for the preview and for the dimensions line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Dimensions only, for listing an animation without decoding every frame.
pub fn image_dimensions(path: &Path) -> Result<(u32, u32), String> {
    image::image_dimensions(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// Decode a PNG/JPEG once; dimensions come from the same decode that produces
/// the pixels, so the header can never disagree with the preview.
pub fn load_image(path: &Path) -> Result<LoadedImage, String> {
    let dimension =
        image::image_dimensions(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let opened = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let rgb = opened.to_rgb8();
    if rgb.dimensions() != dimension {
        return Err(format!(
            "{}: o cabeçalho diz {}x{} e a decodificação deu {}x{}",
            path.display(),
            dimension.0,
            dimension.1,
            rgb.width(),
            rgb.height()
        ));
    }
    Ok(LoadedImage {
        width: dimension.0,
        height: dimension.1,
        rgb: rgb.into_raw(),
    })
}

/// Extension filter shared by the animation directory and the file picker.
pub const IMAGE_EXTENSIONS: [&str; 2] = ["png", "jpg"];

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
        .unwrap_or(false)
}

/// Split a name into digit and non-digit runs.
fn split_runs(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut digit: Option<bool> = None;
    for (index, byte) in text.bytes().enumerate() {
        let is_digit = byte.is_ascii_digit();
        match digit {
            None => digit = Some(is_digit),
            Some(previous) if previous != is_digit => {
                out.push(&text[start..index]);
                start = index;
                digit = Some(is_digit);
            }
            Some(_) => {}
        }
    }
    out.push(&text[start..]);
    out
}

/// Natural name order: `frame2` before `frame10`, `001` before `010`.
pub fn natural_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    let left_runs = split_runs(left);
    let right_runs = split_runs(right);
    for (left_run, right_run) in left_runs.iter().zip(&right_runs) {
        let order = match (left_run.parse::<u64>(), right_run.parse::<u64>()) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            _ => left_run.cmp(right_run),
        };
        if order != std::cmp::Ordering::Equal {
            return order;
        }
    }
    left_runs.len().cmp(&right_runs.len())
}

/// Sort frame paths by file name with [`natural_cmp`]. Pure, so the order the
/// header numbers can be tested without a directory.
pub fn sort_frames(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.sort_by(|left, right| {
        let left = left.file_name().unwrap_or_default().to_string_lossy();
        let right = right.file_name().unwrap_or_default().to_string_lossy();
        natural_cmp(&left, &right)
    });
    files
}

/// The image files of a directory, in natural order.
pub fn animation_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| is_image(path))
        .collect();
    let files = sort_frames(files);
    if files.is_empty() {
        return Err(format!("{}: nenhum PNG/JPEG no diretório", dir.display()));
    }
    Ok(files)
}

/// Build a static-image plan from raw RGB pixels.
pub fn plan_for_pixels(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    width: u32,
    height: u32,
    rgb: &[u8],
    format: PixelFormat,
    origin: String,
    dry_run: bool,
) -> Result<ScreenPlan, String> {
    let panel = panel_for(width, height)?;
    let expected_rgb = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(3));
    if Some(rgb.len()) != expected_rgb {
        return Err(format!(
            "{width}x{height}: {} B de RGB não batem com 3 B/pixel; nada foi enviado",
            rgb.len()
        ));
    }
    let payload = pack(rgb, format);
    validate_payload(panel, format, payload.len())?;
    let image = ScreenImage::static_image(panel, format, 1, payload)
        .map_err(|error| format!("codec recusou a imagem: {error}"))?;
    let packets = image.encode().map_err(|error| error.to_string())?;
    Ok(assemble(
        ScreenKind::Image,
        format!("imagem estática {width}x{height}"),
        vendor_id,
        product_id,
        model,
        &image,
        packets,
        origin,
        dry_run,
    ))
}

/// Build a static-image plan from a file.
pub fn plan_for_image(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    path: &Path,
    format: PixelFormat,
    dry_run: bool,
) -> Result<(ScreenPlan, LoadedImage), String> {
    let loaded = load_image(path)?;
    let plan = plan_for_pixels(
        vendor_id,
        product_id,
        model,
        loaded.width,
        loaded.height,
        &loaded.rgb,
        format,
        path.display().to_string(),
        dry_run,
    )?;
    Ok((plan, loaded))
}

/// Build an animation plan from a directory; returns the file list in the
/// order the frames are numbered.
pub fn plan_for_animation(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    dir: &Path,
    format: PixelFormat,
    delay_ms: u8,
    dry_run: bool,
) -> Result<(ScreenPlan, Vec<PathBuf>), String> {
    if delay_ms == 0 {
        return Err(
            "delay 0 ms: o byte 3 usa 0 para imagem estática; use 1..=255 na animação".to_string(),
        );
    }
    let files = animation_files(dir)?;
    let mut frames = Vec::with_capacity(files.len());
    let mut panel: Option<ScreenPanel> = None;
    let mut geometry: Option<(u32, u32)> = None;
    for path in &files {
        let loaded = load_image(path)?;
        let frame_panel = panel_for(loaded.width, loaded.height)?;
        match panel {
            None => {
                panel = Some(frame_panel);
                geometry = Some((loaded.width, loaded.height));
            }
            Some(first)
                if first.width != frame_panel.width || first.height != frame_panel.height =>
            {
                let (width, height) = geometry.unwrap_or((0, 0));
                return Err(format!(
                    "{}: {}x{} e o primeiro quadro é {width}x{height}; todos os quadros \
                     precisam da mesma geometria",
                    path.display(),
                    loaded.width,
                    loaded.height
                ));
            }
            Some(_) => {}
        }
        let payload = pack(&loaded.rgb, format);
        validate_payload(frame_panel, format, payload.len())?;
        frames.push(ScreenFrame {
            pixels: payload,
            delay_ms,
        });
    }
    let panel = panel.expect("lista não vazia");
    if frames.len() > usize::from(panel.max_frames) {
        return Err(format!(
            "{} quadros: o painel {}x{} aceita no máximo {}; nada foi enviado",
            frames.len(),
            panel.width,
            panel.height,
            panel.max_frames
        ));
    }
    let image = ScreenImage::animation(panel, format, 1, frames)
        .map_err(|error| format!("codec recusou a animação: {error}"))?;
    let packets = image.encode().map_err(|error| error.to_string())?;
    let plan = assemble(
        ScreenKind::Animation,
        format!("animação de {} quadros", image.frames.len()),
        vendor_id,
        product_id,
        model,
        &image,
        packets,
        format!("{} ({} arquivos)", dir.display(), files.len()),
        dry_run,
    );
    Ok((plan, files))
}

/// One of the single-frame commands of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SimpleCommand {
    Clock,
    Clear,
    Language(ScreenLanguage),
    Brightness(u8),
    Effect(u8),
}

impl SimpleCommand {
    fn kind(&self) -> ScreenKind {
        match self {
            SimpleCommand::Clock => ScreenKind::Clock,
            SimpleCommand::Clear => ScreenKind::Clear,
            SimpleCommand::Language(_) => ScreenKind::Language,
            SimpleCommand::Brightness(_) => ScreenKind::Brightness,
            SimpleCommand::Effect(_) => ScreenKind::Effect,
        }
    }

    fn headline(&self) -> String {
        match self {
            SimpleCommand::Clock => "relógio do sistema".to_string(),
            SimpleCommand::Clear => "limpar a tela".to_string(),
            SimpleCommand::Language(language) => {
                format!("idioma do painel: {}", language_label(*language))
            }
            SimpleCommand::Brightness(level) => format!("brilho: {level}/100"),
            SimpleCommand::Effect(effect) => {
                format!("efeito: {effect} (byte cru, sem vocabulário publicado)")
            }
        }
    }
}

pub fn language_label(language: ScreenLanguage) -> &'static str {
    match language {
        ScreenLanguage::Chinese => "中文 (zh)",
        ScreenLanguage::English => "English (en)",
        ScreenLanguage::Japanese => "日本語 (ja)",
    }
}

/// Local wall clock, `localtime_r` over the system clock. The `0x28` frame
/// carries year/month/day/hour/minute/second directly.
pub fn local_clock() -> Result<sonix_codec::feature_settings::Clock, String> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("relógio do sistema antes de 1970: {error}"))?
        .as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::localtime_r(&seconds, &mut tm) };
    if ok.is_null() {
        return Err("não consegui converter o relógio do sistema para hora local".to_string());
    }
    sonix_codec::feature_settings::Clock::new(
        (tm.tm_year + 1900) as u16,
        (tm.tm_mon + 1) as u8,
        tm.tm_mday as u8,
        tm.tm_hour as u8,
        tm.tm_min as u8,
        tm.tm_sec as u8,
    )
    .map_err(|error| error.to_string())
}

/// Build a one-frame plan for a simple command. `panel` only feeds the dialog;
/// these frames are 64 bytes regardless of geometry.
pub fn plan_for_simple(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    panel: ScreenPanel,
    format: PixelFormat,
    command: SimpleCommand,
    dry_run: bool,
) -> Result<ScreenPlan, String> {
    let packet = match &command {
        SimpleCommand::Clock => {
            let clock = local_clock()?;
            clock_packet(&clock).map_err(|error| error.to_string())?
        }
        SimpleCommand::Clear => clear_screen_packet(),
        SimpleCommand::Language(language) => language_packet(*language),
        SimpleCommand::Brightness(level) => {
            if *level > MAX_BRIGHTNESS {
                return Err(format!(
                    "brilho {level} fora de 0..={MAX_BRIGHTNESS}; nada foi enviado"
                ));
            }
            brightness_packet(*level).map_err(|error| error.to_string())?
        }
        SimpleCommand::Effect(effect) => effect_packet(*effect),
    };
    let hex = hex(&packet);
    Ok(ScreenPlan {
        kind: command.kind(),
        headline: command.headline(),
        vendor_id,
        product_id,
        model: model.to_string(),
        panel,
        format,
        frames: 1,
        pages_per_frame: 1,
        total_pages: 1,
        delay_ms: 0,
        page_gap_ms: PAGE_GAP_MS,
        origin: "comando de um frame".to_string(),
        packets: Arc::new(vec![packet]),
        first: vec![Sample {
            label: "frame único".to_string(),
            hex: hex.clone(),
        }],
        // Um único frame já aparece em `first`; repeti-lo em `last` só
        // duplicaria a mesma linha no diálogo.
        last: Vec::new(),
        dry_run,
    })
}

fn assemble(
    kind: ScreenKind,
    headline: String,
    vendor_id: u16,
    product_id: u16,
    model: &str,
    image: &ScreenImage,
    packets: Vec<[u8; REPORT_LEN]>,
    origin: String,
    dry_run: bool,
) -> ScreenPlan {
    let pages_per_frame = usize::from(image.page_count().unwrap_or(1));
    let total_pages = packets.len();
    let (first, last) = samples(&packets, pages_per_frame);
    ScreenPlan {
        kind,
        headline,
        vendor_id,
        product_id,
        model: model.to_string(),
        panel: image.panel,
        format: image.format,
        frames: image.frames.len(),
        pages_per_frame,
        total_pages,
        delay_ms: image
            .frames
            .first()
            .map(|frame| frame.delay_ms)
            .unwrap_or(0),
        page_gap_ms: PAGE_GAP_MS,
        origin,
        packets: Arc::new(packets),
        first,
        last,
        dry_run,
    }
}

/// The first and last pages, with frame/page labels, for the dialog.
fn samples(packets: &[[u8; REPORT_LEN]], pages_per_frame: usize) -> (Vec<Sample>, Vec<Sample>) {
    let label = |index: usize| {
        if pages_per_frame <= 1 {
            format!("página {index}")
        } else {
            format!(
                "quadro {} · página {}",
                index / pages_per_frame,
                index % pages_per_frame
            )
        }
    };
    let mut first = Vec::new();
    for (index, packet) in packets.iter().take(SAMPLE_PAGES).enumerate() {
        first.push(Sample {
            label: label(index),
            hex: hex(packet),
        });
    }
    let mut last = Vec::new();
    let start = packets.len().saturating_sub(SAMPLE_PAGES);
    for (offset, packet) in packets.iter().enumerate().skip(start) {
        // The last page may also be one of the first two; label it once.
        if offset < first.len() {
            continue;
        }
        last.push(Sample {
            label: label(offset),
            hex: hex(packet),
        });
    }
    (first, last)
}

/// `00 11 …` — same shape the rest of the window prints.
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The minimum of the wire a send needs; tests use a counter that never
/// opens HID.
pub trait PacketSink {
    fn send(&mut self, packet: &[u8; REPORT_LEN]) -> Result<(), String>;
}

/// Real HID transport over the vendor collection (`0xFFFF/2`).
pub struct HidSink {
    vendor_id: u16,
    product_id: u16,
    transport: Transport,
}

impl HidSink {
    pub fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        Transport::open(vendor_id, product_id)
            .map(|transport| Self {
                vendor_id,
                product_id,
                transport,
            })
            .map_err(|error| format!("HID {vendor_id:04x}:{product_id:04x}: {error}"))
    }

    fn recv(&self) -> Result<[u8; REPORT_LEN], String> {
        std::thread::sleep(Duration::from_millis(ACK_SETTLE_MS));
        self.transport.recv().map_err(|error| {
            format!(
                "HID {:04x}:{:04x}: {error}",
                self.vendor_id, self.product_id
            )
        })
    }
}

impl PacketSink for HidSink {
    fn send(&mut self, packet: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.transport.send(packet).map_err(|error| {
            format!(
                "HID {:04x}:{:04x}: {error}",
                self.vendor_id, self.product_id
            )
        })
    }
}

/// Send the plan's pages in order, sleeping between them and never after the
/// last one. Pure over the sink, so a test can count without HID.
pub fn send_packets(
    sink: &mut dyn PacketSink,
    packets: &[[u8; REPORT_LEN]],
    gap_ms: u64,
) -> Result<usize, String> {
    for (index, packet) in packets.iter().enumerate() {
        sink.send(packet)?;
        if index + 1 < packets.len() && gap_ms > 0 {
            std::thread::sleep(Duration::from_millis(gap_ms));
        }
    }
    Ok(packets.len())
}

/// The one function that opens the device. A dry-run plan returns before the
/// transport exists, which is what keeps "o plano não envia nada" true.
pub fn run_plan(plan: &ScreenPlan) -> Result<ScreenOutcome, String> {
    let started = Instant::now();
    if plan.dry_run {
        return Ok(ScreenOutcome {
            sent: 0,
            elapsed_ms: 0,
            simulated: true,
            ack: None,
        });
    }
    let mut sink = HidSink::open(plan.vendor_id, plan.product_id)?;
    let sent = send_packets(
        &mut sink,
        &plan.packets,
        if plan.total_pages > 1 {
            plan.page_gap_ms
        } else {
            0
        },
    )?;
    let ack = if plan.kind == ScreenKind::Clear {
        match sink.recv() {
            Ok(reply) => match ClearAck::parse(&reply) {
                Ok(()) => Some("AC AA AA 55 55 — limpeza confirmada pelo painel".to_string()),
                Err(_) => Some(format!(
                    "resposta {} em vez de AC AA AA 55 55 — limpeza não confirmada",
                    hex(&reply[..5.min(reply.len())])
                )),
            },
            Err(error) => Some(format!("sem resposta ({error}) — limpeza não confirmada")),
        }
    } else {
        None
    };
    Ok(ScreenOutcome {
        sent,
        elapsed_ms: started.elapsed().as_millis(),
        simulated: false,
        ack,
    })
}

/// The `--plan` text the CLI would print, rebuilt from the same packets. The
/// tab shows it in a scroll area so the operator can compare with
/// `epomaker screen … --plan`.
pub fn plan_lines(plan: &ScreenPlan) -> Vec<String> {
    let mut out = vec![
        format!("plano: {}", plan.headline),
        format!(
            "  painel          : {}x{}",
            plan.panel.width, plan.panel.height
        ),
        format!("  formato         : {}", plan.format_label()),
        format!("  origem          : {}", plan.origin),
        format!(
            "  quadros         : {} ({} páginas por quadro, delay {} ms)",
            plan.frames, plan.pages_per_frame, plan.delay_ms
        ),
        format!("  páginas         : {}", plan.total_pages),
    ];
    for sample in &plan.first {
        out.push(format!("  {:<22}: {}", sample.label, sample.hex));
    }
    if plan.total_pages > plan.first.len() + plan.last.len() {
        out.push(format!(
            "  … {} páginas no meio …",
            plan.total_pages - plan.first.len() - plan.last.len()
        ));
    }
    for sample in &plan.last {
        out.push(format!("  {:<22}: {}", sample.label, sample.hex));
    }
    out.push(format!(
        "  cadência        : {} ms entre páginas, sem leitura antes da escrita",
        plan.page_gap_ms
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank(width: u32, height: u32) -> Vec<u8> {
        vec![0x33u8; width as usize * height as usize * 3]
    }

    fn plan_320(format: PixelFormat, dry_run: bool) -> ScreenPlan {
        plan_for_pixels(
            0x3151,
            0x5002,
            "EPOMAKER RT85",
            320,
            172,
            &blank(320, 172),
            format,
            "teste".to_string(),
            dry_run,
        )
        .expect("plano válido")
    }

    /// 320x172 RGB565 = 110_080 B = 1966 pages of 56 B (last one 40 B).
    #[test]
    fn a_320x172_rgb565_tem_1966_paginas() {
        let panel = ScreenPanel::KEYBOARD_320X172;
        assert_eq!(panel.frame_bytes(PixelFormat::Rgb565), 110_080);
        assert_eq!(pages_for(panel, PixelFormat::Rgb565), 1_966);
        let plan = plan_320(PixelFormat::Rgb565, true);
        assert_eq!(plan.total_pages, 1_966);
        assert_eq!(plan.pages_per_frame, 1_966);
        assert_eq!(plan.packets.len(), 1_966);
        assert_eq!(plan.packets[0][6], 56);
        assert_eq!(plan.packets[1_965][6], 40);
        // page 1965 = 0x07AD, little-endian.
        assert_eq!(plan.packets[1_965][4], 0xAD);
        assert_eq!(plan.packets[1_965][5], 0x07);
    }

    /// 320x172 RGB888 = 165_120 B = 2949 pages and opcode 0x29.
    #[test]
    fn a_320x172_rgb888_tem_2949_paginas_e_o_opcode_29() {
        let panel = ScreenPanel::KEYBOARD_320X172;
        assert_eq!(pages_for(panel, PixelFormat::Rgb888), 2_949);
        let plan = plan_320(PixelFormat::Rgb888, true);
        assert_eq!(plan.total_pages, 2_949);
        assert_eq!(plan.packets[0][0], 0x29);
        assert_eq!(plan.packets[0][6], 56);
        assert_eq!(plan.packets[2_948][6], (165_120usize - 2_948 * 56) as u8);
    }

    /// Anything outside the three published geometries is refused with a
    /// message that says nothing was sent.
    #[test]
    fn tamanho_fora_do_contrato_e_recusado_antes_de_qualquer_byte() {
        for (width, height) in [(300u32, 200u32), (320, 240), (0, 0), (500, 500)] {
            let error = panel_for(width, height).expect_err("deveria recusar");
            assert!(error.contains("nada foi enviado"), "{error}");
        }
        let panel = panel_for(320, 172).expect("preset");
        let short = validate_payload(panel, PixelFormat::Rgb565, 100).expect_err("curto demais");
        assert!(short.contains("110080"), "{short}");
        let wrong = plan_for_pixels(
            0x3151,
            0x5002,
            "RT85",
            320,
            172,
            &[0u8; 100],
            PixelFormat::Rgb565,
            "teste".to_string(),
            true,
        );
        assert!(wrong.is_err());
    }

    /// The animation frames are numbered in natural order, not lexicographic.
    #[test]
    fn a_ordem_dos_quadros_e_natural() {
        let files: Vec<PathBuf> = ["frame10.png", "frame2.png", "frame1.png"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let sorted: Vec<String> = sort_frames(files)
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(sorted, vec!["frame1.png", "frame2.png", "frame10.png"]);

        let padded: Vec<PathBuf> = ["100.png", "010.png", "001.png"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let sorted: Vec<String> = sort_frames(padded)
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(sorted, vec!["001.png", "010.png", "100.png"]);
    }

    /// Building a plan draws no HID traffic: a dry-run plan returns before the
    /// transport is opened, and `send_packets` sends exactly what it is given.
    #[test]
    fn o_plano_nao_envia_nada() {
        let plan = plan_320(PixelFormat::Rgb565, true);
        let outcome = run_plan(&plan).expect("dry-run");
        assert!(outcome.simulated);
        assert_eq!(outcome.sent, 0);

        #[derive(Default)]
        struct Counting {
            pages: Vec<[u8; REPORT_LEN]>,
        }
        impl PacketSink for Counting {
            fn send(&mut self, packet: &[u8; REPORT_LEN]) -> Result<(), String> {
                self.pages.push(*packet);
                Ok(())
            }
        }
        let mut sink = Counting::default();
        assert_eq!(send_packets(&mut sink, &[], 0).expect("vazio"), 0);
        assert!(sink.pages.is_empty());
        // E o plano continua sem tocar no sink: nada em `plan` é um envio.
        assert_eq!(plan.total_pages, 1_966);
        assert!(sink.pages.is_empty());
    }

    /// An animation plan numbers frames 0..n and carries the delay in every
    /// page header; the dialog samples both ends.
    #[test]
    fn a_animacao_numera_os_quadros_e_leva_o_delay() {
        // 64x64 is not a published panel; the file path refuses it, so build
        // the frames through the codec-facing helper with a custom panel.
        let panel = ScreenPanel::new(64, 64, 50, 5).expect("painel");
        let frame = pack(&blank(64, 64), PixelFormat::Rgb565);
        let frames: Vec<ScreenFrame> = (0..3)
            .map(|_| ScreenFrame {
                pixels: frame.clone(),
                delay_ms: 20,
            })
            .collect();
        let image =
            ScreenImage::animation(panel, PixelFormat::Rgb565, 1, frames).expect("animação");
        let packets = image.encode().expect("encode");
        let plan = assemble(
            ScreenKind::Animation,
            "animação de 3 quadros".to_string(),
            0x3151,
            0x5002,
            "RT85",
            &image,
            packets,
            "teste".to_string(),
            true,
        );
        assert_eq!(plan.frames, 3);
        assert_eq!(plan.delay_ms, 20);
        assert_eq!(plan.total_pages, plan.pages_per_frame * 3);
        assert_eq!(plan.first.len(), 2);
        assert_eq!(plan.last.len(), 2);
        assert_eq!(plan.first[0].label, "quadro 0 · página 0");
        let last = plan.last.last().expect("última");
        assert!(last.label.starts_with("quadro 2"), "{}", last.label);
        let decoded = sonix_codec::screen::decode_image_chunk(&plan.packets[0]).expect("página");
        assert_eq!(
            (decoded.frame_index, decoded.frame_count, decoded.delay_ms),
            (0, 3, 20)
        );
    }

    /// The simple commands are one 64-byte frame with the codec checksum.
    #[test]
    fn os_comandos_simples_montam_um_frame_com_checksum() {
        let panel = ScreenPanel::KEYBOARD_320X172;
        let brightness = plan_for_simple(
            0x3151,
            0x5002,
            "RT85",
            panel,
            PixelFormat::Rgb565,
            SimpleCommand::Brightness(80),
            true,
        )
        .expect("brilho");
        assert_eq!(brightness.total_pages, 1);
        let frame = brightness.single_frame().expect("frame");
        assert_eq!(&frame[..2], &[0x2E, 80]);
        assert_eq!(frame[7], sonix_codec::screen::checksum(&frame[..7]));

        let language = plan_for_simple(
            0x3151,
            0x5002,
            "RT85",
            panel,
            PixelFormat::Rgb565,
            SimpleCommand::Language(ScreenLanguage::Japanese),
            true,
        )
        .expect("idioma");
        assert_eq!(
            sonix_codec::screen::decode_language_packet(&language.packets[0]).expect("idioma"),
            ScreenLanguage::Japanese
        );

        let effect = plan_for_simple(
            0x3151,
            0x5002,
            "RT85",
            panel,
            PixelFormat::Rgb565,
            SimpleCommand::Effect(9),
            true,
        )
        .expect("efeito");
        assert_eq!(&effect.packets[0][..2], &[0x2B, 9]);

        let clear = plan_for_simple(
            0x3151,
            0x5002,
            "RT85",
            panel,
            PixelFormat::Rgb565,
            SimpleCommand::Clear,
            true,
        )
        .expect("limpar");
        assert_eq!(clear.packets[0][0], 0xAC);

        let too_bright = plan_for_simple(
            0x3151,
            0x5002,
            "RT85",
            panel,
            PixelFormat::Rgb565,
            SimpleCommand::Brightness(101),
            true,
        );
        assert!(too_bright.is_err());
    }

    /// RGB565 packs big-endian: red F800, green 07E0, white FFFF.
    #[test]
    fn rgb565_e_big_endian() {
        assert_eq!(pack_rgb565(&[0xFF, 0x00, 0x00]), vec![0xF8, 0x00]);
        assert_eq!(pack_rgb565(&[0x00, 0xFF, 0x00]), vec![0x07, 0xE0]);
        assert_eq!(pack_rgb565(&[0xFF, 0xFF, 0xFF]), vec![0xFF, 0xFF]);
    }

    /// The plan text prints the total and the sampled pages, never the middle.
    #[test]
    fn o_texto_do_plano_mostra_o_total_e_as_pontas() {
        let plan = plan_320(PixelFormat::Rgb565, true);
        let lines = plan_lines(&plan);
        assert!(lines
            .iter()
            .any(|line| line.contains("páginas         : 1966")));
        assert!(lines
            .iter()
            .any(|line| line.contains("1962 páginas no meio")));
        // Só as pontas: bem menos linhas do que páginas.
        assert!(lines.len() < 16, "{} linhas", lines.len());
    }
}
