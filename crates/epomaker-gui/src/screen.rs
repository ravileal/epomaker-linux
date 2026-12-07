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
//!
//! Hardening, all additive: [`load_image`] refuses a file by size and header
//! ([`MAX_BYTES`], [`MAX_PIXELS`], [`MAX_SIDE`]) before the decoder allocates
//! a pixel buffer; the long loops take an optional [`CancelToken`] plus a
//! progress callback ([`Control`]), and a cancelled send comes back as
//! [`SendStatus::Canceled`], not as an error. Every `plan_for_*` function is
//! pure std (no `egui`, no `Context`), so it can run on a worker thread.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rust_i18n::t;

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

/// The clear-ack success marker: the acknowledgement bytes themselves, in
/// the hex shape the panel replies with. It is the language-independent
/// prefix every localized success line starts with, so the consumer in
/// `app.rs` never has to match on a word of any locale (spec 23).
pub const CLEAR_ACK_OK_PREFIX: &str = "AC AA AA 55 55";

/// Whether an ack line is the panel's positive clear acknowledgement: it
/// starts with [`CLEAR_ACK_OK_PREFIX`], whatever language the rest of the
/// line is in. Failure lines quote the expected bytes mid-sentence and
/// never start with them.
pub fn clear_ack_confirmed(text: &str) -> bool {
    text.starts_with(CLEAR_ACK_OK_PREFIX)
}

/// Hard ceiling on decoded pixels. The biggest published panel is 394×142
/// (≈56 k pixels), so 4 M pixels already leaves 70× of headroom; a file that
/// announces more is refused from its header alone, before the decoder
/// allocates anything.
pub const MAX_PIXELS: u64 = 4_000_000;

/// Compressed bytes we are willing to read: a real screen artifact is a few
/// kilobytes, so 16 MiB is already absurdly generous. The check runs on the
/// file metadata, before the header is even parsed.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// No single side may exceed this, so a 1×4 000 000 strip cannot slip under
/// [`MAX_PIXELS`] while asking the decoder for a gigantic row buffer.
pub const MAX_SIDE: u32 = 8_192;

/// Budget handed to `image::Limits::max_alloc`: the RGBA buffer stays under
/// `MAX_PIXELS × 4 B` = 16 MiB, plus room for the RGB copy.
const DECODE_ALLOC_BUDGET: u64 = 64 * 1024 * 1024;

/// Why a file was refused before decoding. Typed instead of a formatted
/// string so callers can tell "too large" from "corrupt" without matching
/// Portuguese prose; [`Display`](std::fmt::Display) renders the operator line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageLimitError {
    /// `width × height` is above [`MAX_PIXELS`].
    Pixels {
        width: u32,
        height: u32,
        pixels: u64,
        max_pixels: u64,
    },
    /// One side is above [`MAX_SIDE`].
    Side {
        width: u32,
        height: u32,
        max_side: u32,
    },
    /// The file on disk is above [`MAX_BYTES`].
    Bytes { bytes: u64, max_bytes: u64 },
    /// `width × height × bytes_per_pixel` does not fit in `usize` here, so the
    /// buffer length would wrap; refused instead of truncated.
    Overflow {
        width: u32,
        height: u32,
        bytes_per_pixel: u64,
    },
}

impl std::fmt::Display for ImageLimitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageLimitError::Pixels {
                width,
                height,
                pixels,
                max_pixels,
            } => write!(
                formatter,
                "{}",
                t!(
                    "screen.image_error.pixels_too_many",
                    width = width,
                    height = height,
                    pixels = pixels,
                    max_pixels = max_pixels
                )
            ),
            ImageLimitError::Side {
                width,
                height,
                max_side,
            } => write!(
                formatter,
                "{}",
                t!(
                    "screen.image_error.side_too_large",
                    width = width,
                    height = height,
                    max_side = max_side
                )
            ),
            ImageLimitError::Bytes { bytes, max_bytes } => write!(
                formatter,
                "{}",
                t!("prancheta.refusal.too_big", bytes = bytes, max = max_bytes)
            ),
            ImageLimitError::Overflow {
                width,
                height,
                bytes_per_pixel,
            } => write!(
                formatter,
                "{}",
                t!(
                    "screen.image_error.overflow",
                    width = width,
                    height = height,
                    bytes_per_pixel = bytes_per_pixel
                )
            ),
        }
    }
}

impl std::error::Error for ImageLimitError {}

/// `width × height` with [`checked_mul`], then the pixel and side ceilings.
/// Returns the pixel count so callers do not multiply again.
pub fn check_image_limits(width: u32, height: u32) -> Result<u64, ImageLimitError> {
    let pixels =
        u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or(ImageLimitError::Overflow {
                width,
                height,
                bytes_per_pixel: 1,
            })?;
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(ImageLimitError::Side {
            width,
            height,
            max_side: MAX_SIDE,
        });
    }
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

/// Refuse a file by its on-disk size, before any read.
pub fn check_file_size(bytes: u64) -> Result<(), ImageLimitError> {
    if bytes > MAX_BYTES {
        return Err(ImageLimitError::Bytes {
            bytes,
            max_bytes: MAX_BYTES,
        });
    }
    Ok(())
}

/// Length of the RGB buffer for a geometry, with the same ceilings and no
/// wrapping: `usize::try_from` instead of `as`.
pub fn rgb_buffer_len(width: u32, height: u32) -> Result<usize, ImageLimitError> {
    let pixels = check_image_limits(width, height)?;
    let bytes = pixels.checked_mul(3).ok_or(ImageLimitError::Overflow {
        width,
        height,
        bytes_per_pixel: 3,
    })?;
    usize::try_from(bytes).map_err(|_| ImageLimitError::Overflow {
        width,
        height,
        bytes_per_pixel: 3,
    })
}

/// Cooperative stop flag, cloneable and `Send + Sync`: the UI cancels, the
/// worker's page loop notices between pages.
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Idempotent; safe from any thread.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Optional cancellation + progress for the long operations (frame decode,
/// page send). Borrowed and `Copy`, so a worker can be handed one directly.
#[derive(Clone, Copy, Default)]
pub struct Control<'a> {
    pub cancel: Option<&'a CancelToken>,
    pub progress: Option<&'a (dyn Fn(usize, usize) + 'a)>,
}

impl<'a> Control<'a> {
    pub const fn none() -> Self {
        Self {
            cancel: None,
            progress: None,
        }
    }

    pub const fn cancelling(token: &'a CancelToken) -> Self {
        Self {
            cancel: Some(token),
            progress: None,
        }
    }

    #[must_use]
    pub const fn reporting(self, progress: &'a (dyn Fn(usize, usize) + 'a)) -> Self {
        Self {
            cancel: self.cancel,
            progress: Some(progress),
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.is_some_and(CancelToken::is_cancelled)
    }

    fn report(&self, done: usize, total: usize) {
        if let Some(progress) = self.progress {
            progress(done, total);
        }
    }
}

/// How a send ended: finished every page, or stopped by the token. Distinct
/// from `Err`, which is a transport failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendStatus {
    Completed,
    Canceled,
}

/// What a send actually put on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendReport {
    pub sent: usize,
    pub total: usize,
    pub status: SendStatus,
}

impl SendReport {
    pub fn canceled(&self) -> bool {
        self.status == SendStatus::Canceled
    }
}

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

    /// [`ScreenKind::name`] in the current locale.
    pub fn name_localized(self) -> String {
        match self {
            ScreenKind::Image => t!("screen.kind.image").into_owned(),
            ScreenKind::Animation => t!("screen.kind.animation").into_owned(),
            ScreenKind::Clock => t!("screen.kind.clock").into_owned(),
            ScreenKind::Clear => t!("screen.kind.clear").into_owned(),
            ScreenKind::Language => t!("screen.kind.language").into_owned(),
            ScreenKind::Brightness => t!("screen.kind.brightness").into_owned(),
            ScreenKind::Effect => t!("screen.kind.effect").into_owned(),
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

    /// [`ScreenPlan::format_label`] in the current locale.
    pub fn format_label_localized(&self) -> String {
        format_label_localized(self.format)
    }
}

/// The result line the tab shows after a send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenOutcome {
    pub sent: usize,
    pub elapsed_ms: u128,
    pub simulated: bool,
    pub ack: Option<String>,
    /// `Canceled` when the token stopped the loop between pages: not an error,
    /// the pages before the stop really went out.
    pub status: SendStatus,
}

impl ScreenOutcome {
    pub fn canceled(&self) -> bool {
        self.status == SendStatus::Canceled
    }
}

/// The formats the panel takes. `Rgb888` is the same payload with 3-byte
/// pixels and opcode `0x29`; the artifact does not establish channel order.
pub fn format_label(format: PixelFormat) -> &'static str {
    match format {
        PixelFormat::Rgb565 => "rgb565 (0x25, 2 B/pixel, big-endian)",
        PixelFormat::Rgb888 => "rgb888 (0x29, 3 B/pixel, ordem de canal não estabelecida)",
    }
}

/// Localized form of [`format_label`] for the screen.
pub fn format_label_localized(format: PixelFormat) -> String {
    match format {
        PixelFormat::Rgb565 => t!("screen.format.rgb565_label").into_owned(),
        PixelFormat::Rgb888 => t!("screen.format.rgb888_label").into_owned(),
    }
}

/// A screen feature the vendor app has a label for but the codec has no
/// command for.
///
/// These are the honest absences: the Tela tab shows the name and the measured
/// reason instead of a control that would have nothing to send. The list is
/// what the tab renders, so the absence is testable rather than prose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbsentFeature {
    /// The vendor's label, the one the i18n layer measures.
    pub vendor_label: &'static str,
    /// Portuguese line the tab shows.
    pub reason: &'static str,
    /// The localized key [`AbsentFeature::reason_localized`] resolves.
    pub reason_key: &'static str,
}

/// Features the screen path does **not** have a command for.
///
/// * play mode and loop: the `0x25`/`0x29` header carries `frame`, `frame
///   count` and `delay` only; the vendor's "播放方式" is a client-side label
///   (`index.beauty.js:82290`) and the animation loops on the firmware. There
///   is no SET/GET opcode for a mode or a loop flag in either family's table.
/// * countdown: the vendor's `倒计时` is a **keycode** (`10 24 00 00`,
///   `index.beauty.js:10464`), not a screen command; no screen opcode starts a
///   timer.
pub const ABSENT_FEATURES: [AbsentFeature; 3] = [
    AbsentFeature {
        vendor_label: "屏幕播放方式 (Screen Playback Mode)",
        reason_key: "screen.absent.play_mode_reason",
        reason: "ausente: o cabeçalho da imagem só carrega quadro, total de quadros e atraso; \
                 nenhuma família tem opcode de modo de reprodução, então a aba explica o ciclo \
                 do firmware em vez de mostrar um seletor sem byte para enviar",
    },
    AbsentFeature {
        vendor_label: "循环播放 (Loop)",
        reason_key: "screen.absent.loop_reason",
        reason: "ausente: nenhum opcode liga ou desliga o laço; o comando da imagem carrega só \
                 os quadros e o atraso, então não há como pedir 'tocar uma vez' nem 'parar' — \
                 a contagem de quadros é o único controle",
    },
    AbsentFeature {
        vendor_label: "倒计时 (Countdown)",
        reason_key: "screen.absent.countdown_reason",
        reason: "ausente: a contagem regressiva do fornecedor é um keycode de tecla \
                 (10 24 00 00), não um comando de tela; não existe opcode de contagem \
                 regressiva no mapa",
    },
];

impl AbsentFeature {
    /// Localized form of [`AbsentFeature::reason`] for the screen; the
    /// canonical `reason` field stays the pt-BR text the tests pin, and
    /// `reason_key` selects the localized text (the vendor label never
    /// reaches the screen through here).
    pub fn reason_localized(&self) -> std::borrow::Cow<'_, str> {
        t!(self.reason_key)
    }
}

/// The three lookup keys, by name: the screens ask for the gap they mean instead
/// of repeating the vendor's Chinese literal. They are keys, never drawn text —
/// what reaches the screen is `reason`.
pub fn absent_play_mode() -> Option<&'static AbsentFeature> {
    ABSENT_FEATURES.first()
}

/// The `循环播放` gap: no opcode starts or stops the loop.
pub fn absent_loop() -> Option<&'static AbsentFeature> {
    ABSENT_FEATURES.get(1)
}

/// The `倒计时` gap: the vendor's countdown is a keycode, not a screen command.
pub fn absent_countdown() -> Option<&'static AbsentFeature> {
    ABSENT_FEATURES.get(2)
}

/// The absence record for a vendor label, if the label is one of the measured
/// gaps. Used by the tab and by the refusal test.
pub fn absent_feature(vendor_label: &str) -> Option<&'static AbsentFeature> {
    ABSENT_FEATURES
        .iter()
        .find(|feature| feature.vendor_label.contains(vendor_label))
}

/// Frame rate the delay byte implies: `1000 / delay_ms`. `0` means a static
/// image on the wire, so it has no rate (`0.0`).
///
/// The codec has no fps field — the delay *is* the frame rate — so this
/// conversion is the only honest way to show a rate, and it is labelled as
/// derived in the tab.
pub fn fps_from_delay(delay_ms: u8) -> f32 {
    if delay_ms == 0 {
        0.0
    } else {
        1_000.0 / f32::from(delay_ms)
    }
}

/// Smallest/largest rate the delay byte can express: `1000/255` ≈ 3.9 fps to
/// `1000/1` = 1000 fps.
pub fn fps_range() -> (f32, f32) {
    (fps_from_delay(MAX_DELAY_BYTE), fps_from_delay(1))
}

/// The delay byte that best matches an fps value, refusing what the byte
/// cannot express. The byte is `1..=255`; a rate outside [`fps_range`] is an
/// error, never a clamp that would silently send a different animation.
pub fn delay_from_fps(fps: f32) -> Result<u8, String> {
    if !fps.is_finite() || fps <= 0.0 {
        return Err(t!(
            "screen.fps.not_a_rate",
            fps = fps.to_string(),
            min = format!("{:.1}", fps_range().0),
            max = format!("{:.0}", fps_range().1)
        )
        .into_owned());
    }
    let (min, max) = fps_range();
    if fps < min - 0.05 || fps > max + 0.05 {
        return Err(t!(
            "screen.fps.out_of_range",
            fps = format!("{fps:.1}"),
            min = format!("{min:.1}"),
            max = format!("{max:.0}")
        )
        .into_owned());
    }
    let delay = (1_000.0 / fps).round().clamp(1.0, f32::from(MAX_DELAY_BYTE)) as u8;
    Ok(delay)
}

/// The largest delay byte the animation header carries.
const MAX_DELAY_BYTE: u8 = 255;

/// One byte of the image/animation header, exactly as the codec builds it:
/// `[cmd, frame, frame_count, delay, page LE16, len, ck]`.
///
/// The tab prints this table, so the absence of a mode or a loop byte is a
/// measured fact on screen instead of prose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderField {
    /// Byte offset inside the 64-byte report.
    pub index: usize,
    /// Field name in the header's order.
    pub name: &'static str,
    /// What the byte carries.
    pub meaning: &'static str,
}

/// The seven fields the `0x25`/`0x29` header carries. Seven, not nine: there
/// is no mode byte and no loop byte (`sonix-codec/src/screen.rs`,
/// [`decode_image_chunk`]).
pub const IMAGE_HEADER: [HeaderField; 7] = [
    HeaderField {
        index: 0,
        name: "cmd",
        meaning: "0x25 (RGB565) ou 0x29 (RGB888)",
    },
    HeaderField {
        index: 1,
        name: "quadro",
        meaning: "índice do quadro, a partir de 0",
    },
    HeaderField {
        index: 2,
        name: "total",
        meaning: "quantidade de quadros do conjunto",
    },
    HeaderField {
        index: 3,
        name: "atraso",
        meaning: "delay por quadro em ms; 0 numa imagem estática",
    },
    HeaderField {
        index: 4,
        name: "página LE16",
        meaning: "índice da página dentro do quadro (bytes 4 e 5)",
    },
    HeaderField {
        index: 6,
        name: "len",
        meaning: "bytes de pixel nesta página (1..=56)",
    },
    HeaderField {
        index: 7,
        name: "ck",
        meaning: "sum_complement dos bytes 0..=6",
    },
];

impl HeaderField {
    /// Localized field name for the header table; `name` stays canonical.
    pub fn name_localized(&self) -> std::borrow::Cow<'_, str> {
        match self.index {
            1 => t!("screen.header_field.frame_name"),
            3 => t!("screen.header_field.delay_name"),
            4 => t!("screen.header_field.page_name"),
            _ => std::borrow::Cow::Borrowed(self.name),
        }
    }

    /// Localized meaning for the header table; `meaning` stays canonical.
    pub fn meaning_localized(&self) -> std::borrow::Cow<'_, str> {
        match self.index {
            0 => t!("screen.header_field.cmd_meaning"),
            1 => t!("screen.header_field.frame_meaning"),
            2 => t!("screen.header_field.total_meaning"),
            3 => t!("screen.header_field.delay_meaning"),
            4 => t!("screen.header_field.page_meaning"),
            6 => t!("screen.header_field.len_meaning"),
            _ => t!("screen.header_field.ck_meaning"),
        }
    }
}

/// Whether the image header can carry a playback mode or a loop flag.
///
/// It cannot: the answer is a constant so the tab and the test read the same
/// fact instead of one of them trusting prose.
pub const fn header_has_mode_byte() -> bool {
    false
}

/// Timing of a whole frame set. The delay is stored per frame; the set's rate
/// and the length of one cycle are derived from it, never invented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetTiming {
    /// Frames in the set.
    pub frames: usize,
    /// Delay byte every frame carries.
    pub delay_ms: u8,
}

impl SetTiming {
    /// Derived rate of the set: `1000 / delay`, `0.0` for a static image.
    pub fn fps(&self) -> f32 {
        fps_from_delay(self.delay_ms)
    }

    /// One full cycle through the set, in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.frames as u64 * u64::from(self.delay_ms)
    }

    /// The one line the animation card prints under the delay field.
    pub fn line(&self) -> String {
        t!(
            "screen.set_timing.line",
            frames = self.frames,
            delay = self.delay_ms,
            fps = format!("{:.1}", self.fps()),
            duration = self.duration_ms()
        )
        .into_owned()
    }
}

/// Build the set timing from the two values the header really carries.
pub fn set_timing(frames: usize, delay_ms: u8) -> SetTiming {
    SetTiming { frames, delay_ms }
}

/// One published panel: the geometry the catalogue publishes plus the limits
/// the vendor config attaches to that class.
///
/// Sources: `re/vendor/index-DOA6YhL7.js:73` (geometries and frame caps) and
/// `:81` (the LCD class: `minFrameDelay:20`, `maxFrameDelay:1000`,
/// `isSupportPerFrameDelay:false`). The limits are per class, never inferred
/// from the image size: a 240×135 board is LCD-limited even if the file is
/// smaller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelProfile {
    pub panel: ScreenPanel,
    /// Smallest delay the class accepts, in ms (`minFrameDelay`).
    pub min_delay_ms: u16,
    /// Largest delay the class publishes, in ms (`maxFrameDelay`).
    pub max_delay_ms: u16,
    /// Delay a new frame is born with (`oledDefaultFrameDelay`, 50 default).
    pub default_delay_ms: u8,
    /// `isSupportPerFrameDelay`: when false, the whole set shares one delay.
    pub per_frame_delay: bool,
    /// What the vendor calls this class ("OLED" / "LCD").
    pub class: &'static str,
}

/// The published panels, in the order the vendor lists them.
pub const PANEL_PROFILES: [PanelProfile; 10] = [
    PanelProfile {
        panel: ScreenPanel::KEYBOARD_320X172,
        min_delay_ms: 1,
        max_delay_ms: 255,
        default_delay_ms: 50,
        per_frame_delay: true,
        class: "OLED",
    },
    PanelProfile {
        panel: ScreenPanel::HIT_320X172,
        min_delay_ms: 1,
        max_delay_ms: 255,
        default_delay_ms: 50,
        per_frame_delay: true,
        class: "OLED",
    },
    PanelProfile {
        panel: ScreenPanel::PANEL_320X170,
        min_delay_ms: 1,
        max_delay_ms: 255,
        default_delay_ms: 50,
        per_frame_delay: true,
        class: "OLED",
    },
    PanelProfile {
        panel: ScreenPanel::PANEL_160X96,
        min_delay_ms: 1,
        max_delay_ms: 255,
        default_delay_ms: 50,
        per_frame_delay: true,
        class: "OLED",
    },
    PanelProfile {
        panel: ScreenPanel::PANEL_96X160,
        min_delay_ms: 1,
        max_delay_ms: 255,
        default_delay_ms: 50,
        per_frame_delay: true,
        class: "OLED",
    },
    PanelProfile {
        panel: ScreenPanel::PANEL_240X135,
        min_delay_ms: 20,
        max_delay_ms: 1000,
        default_delay_ms: 100,
        per_frame_delay: false,
        class: "LCD",
    },
    PanelProfile {
        panel: ScreenPanel::PANEL_240X136,
        min_delay_ms: 20,
        max_delay_ms: 1000,
        default_delay_ms: 100,
        per_frame_delay: false,
        class: "LCD",
    },
    PanelProfile {
        panel: ScreenPanel::PANEL_320X240,
        min_delay_ms: 20,
        max_delay_ms: 1000,
        default_delay_ms: 100,
        per_frame_delay: false,
        class: "LCD",
    },
    PanelProfile {
        panel: ScreenPanel::KEYBOARD_394X142,
        min_delay_ms: 1,
        max_delay_ms: 255,
        default_delay_ms: 50,
        per_frame_delay: true,
        class: "OLED",
    },
    PanelProfile {
        panel: ScreenPanel::KEYBOARD_240X240,
        min_delay_ms: 1,
        max_delay_ms: 255,
        default_delay_ms: 50,
        per_frame_delay: true,
        class: "OLED",
    },
];

/// Highest delay the `0x25` header byte can carry.
///
/// The vendor validates `delay` against `maxFrameDelay` (up to 1000 ms on the
/// LCD class) and then writes it into `n[3]` of the chunk header
/// (`re/vendor/bundle.pretty.js:43592`), which truncates above 255. Until the
/// 16-bit field is proven, the wire ceiling is this byte and the tab says so.
pub const WIRE_DELAY_MAX_MS: u16 = 255;

/// The profile for a geometry, refusing anything the catalogue does not publish.
pub fn profile_for(width: u32, height: u32) -> Result<PanelProfile, String> {
    let (Ok(width), Ok(height)) = (u16::try_from(width), u16::try_from(height)) else {
        return Err(t!(
            "screen.profile.dimensions_out_of_contract",
            width = width,
            height = height
        )
        .into_owned());
    };
    PANEL_PROFILES
        .iter()
        .find(|profile| profile.panel.width == width && profile.panel.height == height)
        .copied()
        .ok_or_else(|| {
            t!(
                "screen.profile.geometry_not_published",
                width = width,
                height = height
            )
            .into_owned()
        })
}

/// Pages one frame occupies: `ceil(width * height * bpp / 56)`.
pub fn pages_for(panel: ScreenPanel, format: PixelFormat) -> usize {
    panel.frame_bytes(format).div_ceil(SCREEN_CHUNK_BYTES)
}

/// Resolve a panel from an image's pixel size. Anything outside the published
/// geometries is refused before a single HID byte exists.
pub fn panel_for(width: u32, height: u32) -> Result<ScreenPanel, String> {
    profile_for(width, height).map(|profile| profile.panel)
}

/// The profile of a panel already resolved (used by the cards to show the
/// class limits without re-reading the catalogue).
pub fn profile_of(panel: ScreenPanel) -> Option<PanelProfile> {
    PANEL_PROFILES
        .iter()
        .find(|profile| {
            profile.panel.width == panel.width
                && profile.panel.height == panel.height
                && profile.panel.max_frames == panel.max_frames
        })
        .copied()
        .or_else(|| {
            // 320×172 has two presets; the keyboard one is what `panel_for`
            // resolves, so the class limits of that geometry are the same.
            PANEL_PROFILES
                .iter()
                .find(|profile| {
                    profile.panel.width == panel.width && profile.panel.height == panel.height
                })
                .copied()
        })
}

/// The delay bounds a frame of this panel may carry on the wire, already
/// clamped to the byte: `(max(min, 1), min(max, 255))`.
pub fn delay_bounds(profile: PanelProfile) -> (u8, u8) {
    let min = profile.min_delay_ms.clamp(1, u16::from(u8::MAX)) as u8;
    let max = profile.max_delay_ms.min(WIRE_DELAY_MAX_MS).max(u16::from(min)) as u8;
    (min, max)
}

/// Why a published maximum cannot be written, for the line under the field.
///
/// `None` on classes whose max fits the byte. The text names the panel range,
/// the byte ceiling and that the 16-bit field is pending proof — the tab must
/// not imply a 1000 ms frame will be sent.
pub fn delay_ceiling_note(profile: PanelProfile) -> Option<String> {
    if profile.max_delay_ms <= WIRE_DELAY_MAX_MS {
        return None;
    }
    Some(
        t!(
            "screen.delay_ceiling_note.text",
            min = profile.min_delay_ms,
            max = profile.max_delay_ms,
            wire = WIRE_DELAY_MAX_MS
        )
        .into_owned(),
    )
}

/// The truncation line: how many frames the published cap keeps and how many
/// are dropped, in the operator's language.
pub fn truncate_note(total: usize, cap: u16) -> String {
    let kept = total.min(usize::from(cap));
    let dropped = total.saturating_sub(kept);
    if dropped == 0 {
        t!("screen.truncate_note.within_cap", total = total, cap = cap).into_owned()
    } else {
        t!(
            "screen.truncate_note.over_cap",
            total = total,
            cap = cap,
            kept = kept,
            dropped = dropped
        )
        .into_owned()
    }
}

/// Why the layer selector exists but the layer does not travel yet.
///
/// The `0x25` chunk header has no layer byte: the vendor sends `layerIndex - 1`
/// as the last byte of the `0xA5` partial-update request
/// (`re/vendor/index-DOA6YhL7.js`, `f.push(c-1)`), which this app does not send.
/// The selector therefore records the choice and the card prints this reason
/// instead of implying a write to layer N.
pub const LAYER_WIRE_NOTE: &str = "A camada escolhida fica no plano, mas ainda não viaja no \
     fio: os blocos de imagem não carregam a camada. O fornecedor manda o índice junto da \
     atualização por região, que esta versão não envia — então o envio não escolhe camada e \
     fica limitado à camada ativa até a prova desse caminho.";

/// The same limit with the opcodes, for the debug gate only.
pub const LAYER_WIRE_NOTE_DEBUG: &str = "A camada escolhida fica no plano, mas ainda não viaja \
     no fio: os blocos 0x25 não têm byte de camada. O fornecedor manda layerIndex-1 no frame \
     0xA5 de atualização por região, que esta versão não envia.";

/// The layer limit, with opcodes only when the gate is on.
pub fn layer_wire_note(debug: bool) -> &'static str {
    if debug {
        LAYER_WIRE_NOTE_DEBUG
    } else {
        LAYER_WIRE_NOTE
    }
}

/// Localized form of [`layer_wire_note`] for the screen; the constants stay
/// the canonical pt-BR text the tests pin.
pub fn layer_wire_note_localized(debug: bool) -> String {
    if debug {
        t!("screen.layer_wire_note.text_debug").into_owned()
    } else {
        t!("screen.layer_wire_note.text").into_owned()
    }
}

/// Whether the resolution is one the codec publishes (the selector/card tests
/// use it; the plan functions enforce it again before writing).
pub fn frame_delay_supported(panel: ScreenPanel, delay_ms: u8) -> bool {
    profile_of(panel).is_none_or(|profile| {
        let (min, max) = delay_bounds(profile);
        (min..=max).contains(&delay_ms)
    })
}

/// Refuse a delay outside the panel's published class range. `animated` allows
/// 0 for a single static frame, as `static_image` does.
pub fn check_frame_delay(
    panel: ScreenPanel,
    delay_ms: u8,
    animated: bool,
) -> Result<(), String> {
    if !animated && delay_ms == 0 {
        return Ok(());
    }
    let Some(profile) = profile_of(panel) else {
        return Ok(());
    };
    let (min, max) = delay_bounds(profile);
    if delay_ms < min || delay_ms > max {
        return Err(t!(
            "screen.frame_delay.out_of_range",
            delay = delay_ms,
            width = panel.width,
            height = panel.height,
            class = profile.class,
            min = min,
            max = max
        )
        .into_owned());
    }
    Ok(())
}


/// Check a packed pixel buffer against the panel contract.
pub fn validate_payload(
    panel: ScreenPanel,
    format: PixelFormat,
    payload_len: usize,
) -> Result<(), String> {
    let expected = panel.frame_bytes(format);
    if payload_len != expected {
        return Err(t!(
            "screen.payload.mismatch",
            payload_len = payload_len,
            width = panel.width,
            height = panel.height,
            format = format_label_localized(format),
            expected = expected
        )
        .into_owned());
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

/// A reader with the format guessed from the content, not only the path.
fn image_reader(
    path: &Path,
) -> Result<image::ImageReader<std::io::BufReader<std::fs::File>>, String> {
    image::ImageReader::open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .with_guessed_format()
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Decoder limits: the header checks above already refuse anything large, and
/// these make the decoder itself enforce the same ceilings if a format lies
/// about its dimensions.
fn decode_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(DECODE_ALLOC_BUDGET);
    limits
}

/// Dimensions only, for listing an animation without decoding every frame.
/// Reads the header and applies the same [`MAX_PIXELS`]/[`MAX_SIDE`] ceilings,
/// so a directory listing cannot be flooded with an 8k PNG.
pub fn image_dimensions(path: &Path) -> Result<(u32, u32), String> {
    if is_gif(path) {
        return gif_dimensions(path);
    }
    let (width, height) = image_reader(path)?
        .into_dimensions()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    check_image_limits(width, height).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((width, height))
}

/// Decode a PNG/JPEG/BMP once; dimensions come from the same decode that
/// produces the pixels, so the header can never disagree with the preview.
///
/// Order matters: file size first (no read at all), then the header through
/// [`image_dimensions`] (a few bytes, no pixel buffer), and only then the
/// decode — with [`decode_limits`] set. An 8000×8000 PNG is refused with
/// [`ImageLimitError::Pixels`] and never allocates its ~192 MB buffer.
///
/// GIF is the exception: the `image` build has no GIF feature (the crate is
/// not in the offline cache), so a GIF goes through
/// [`epomaker_backup::screen_import`], which has its own decoder. For a still
/// image the first frame is what the panel receives; the whole animation is
/// [`decode_gif_frames`].
pub fn load_image(path: &Path) -> Result<LoadedImage, String> {
    let bytes = std::fs::metadata(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .len();
    check_file_size(bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    if is_gif(path) {
        let (width, height, frames) = decode_gif_frames(path)?;
        let (rgb, _) = frames
            .into_iter()
            .next()
            .ok_or_else(|| {
            t!(
                "screen.load.gif_no_frame",
                path = path.display().to_string()
            )
            .into_owned()
        })?;
        return Ok(LoadedImage { width, height, rgb });
    }
    let dimension = image_dimensions(path)?;
    let mut reader = image_reader(path)?;
    reader.limits(decode_limits());
    let opened = reader
        .decode()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let rgb = opened.to_rgb8();
    if rgb.dimensions() != dimension {
        return Err(t!(
            "screen.load.header_mismatch",
            path = path.display().to_string(),
            header_width = dimension.0,
            header_height = dimension.1,
            width = rgb.width(),
            height = rgb.height()
        )
        .into_owned());
    }
    Ok(LoadedImage {
        width: dimension.0,
        height: dimension.1,
        rgb: rgb.into_raw(),
    })
}

/// Extension filter shared by the animation directory and the file picker.
///
/// The four formats are the ones the vendor screen path accepts; PNG/JPEG/BMP
/// decode through `image`, GIF through [`epomaker_backup::screen_import`].
pub const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "bmp", "gif"];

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

/// `true` quando os primeiros seis bytes são `GIF87a`/`GIF89a`.
///
/// A assinatura decide, não a extensão: um `.png` que na verdade é GIF segue
/// pelo decoder de GIF em vez de falhar no `image`.
pub fn is_gif(path: &Path) -> bool {
    let mut head = [0u8; 6];
    match std::fs::File::open(path).and_then(|mut file| {
        use std::io::Read;
        file.read_exact(&mut head)
    }) {
        Ok(()) => &head == b"GIF87a" || &head == b"GIF89a",
        Err(_) => false,
    }
}

/// Largura/altura lógicas do GIF, do Logical Screen Descriptor (bytes 6..10,
/// little-endian), sem decodificar quadro nenhum.
pub fn gif_dimensions(path: &Path) -> Result<(u32, u32), String> {
    use std::io::Read;
    let mut head = [0u8; 10];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if &head[..6] != b"GIF87a" && &head[..6] != b"GIF89a" {
        return Err(t!(
            "screen.gif.not_gif",
            path = path.display().to_string()
        )
        .into_owned());
    }
    let width = u32::from(u16::from_le_bytes([head[6], head[7]]));
    let height = u32::from(u16::from_le_bytes([head[8], head[9]]));
    check_image_limits(width, height).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((width, height))
}

/// Converte um atraso de GIF (centésimos) no byte do frame, `1..=255 ms`.
///
/// O decoder devolve `10` cs quando o arquivo declara 0 ("o quanto antes");
/// mesmo assim o clamp aqui garante que 0 nunca chega ao fio, onde significa
/// imagem estática.
pub fn gif_delay_ms(delay_cs: u16) -> u8 {
    let ms = u32::from(delay_cs) * 10;
    let ms = if ms == 0 { 100 } else { ms };
    ms.min(u32::from(MAX_DELAY_MS_VALUE)) as u8
}

/// O teto do byte de atraso, repetido aqui para a conversão do GIF.
const MAX_DELAY_MS_VALUE: u8 = 255;

/// Todos os quadros de um GIF (ou de um BMP/PNG, que rende um quadro), em RGB
/// e com o atraso já convertido para ms.
///
/// O trabalho é o mesmo do importador de tela do `epomaker-backup`: ele
/// aplica os limites medidos, devolve RGBA e o atraso em centésimos; aqui só
/// sobra o que o encoder de tela precisa (3 B/pixel e ms).
pub fn decode_gif_frames(path: &Path) -> Result<(u32, u32, Vec<(Vec<u8>, u8)>), String> {
    if !is_gif(path) {
        return Err(t!(
            "screen.gif.not_gif",
            path = path.display().to_string()
        )
        .into_owned());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    check_file_size(bytes.len() as u64).map_err(|error| format!("{}: {error}", path.display()))?;
    let (format, width, height, frames) = epomaker_backup::screen_import::decode_frames(
        &bytes,
        MAX_BYTES,
    )
    .map_err(|error| format!("{}: {error}", path.display()))?;
    if format != epomaker_backup::screen_import::ScreenFormat::Gif {
        return Err(t!(
            "screen.gif.decoder_read_other",
            path = path.display().to_string(),
            format = format!("{format:?}")
        )
        .into_owned());
    }
    check_image_limits(width, height).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut out = Vec::with_capacity(frames.len());
    for frame in frames {
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for pixel in frame.rgba.chunks_exact(4) {
            rgb.extend_from_slice(&pixel[..3]);
        }
        out.push((rgb, gif_delay_ms(frame.delay_cs)));
    }
    Ok((width, height, out))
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
        return Err(t!(
            "screen.animation.no_image_files",
            path = dir.display().to_string()
        )
        .into_owned());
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
    plan_for_pixels_on_layer(
        vendor_id, product_id, model, width, height, rgb, format, 1, origin, dry_run,
    )
}

/// [`plan_for_pixels`] writing to an explicit 1-based layer.
///
/// The layer is validated against the panel (`1..=layers`) and stored on the
/// [`ScreenImage`], so the confirmation dialog names it. The `0x25` chunk header
/// carries no layer byte — the vendor sends `layerIndex - 1` inside the `0xA5`
/// partial-update frame, which this app does not send yet, so
/// [`layer_wire_note`] states that limit next to the selector.
#[allow(clippy::too_many_arguments)]
pub fn plan_for_pixels_on_layer(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    width: u32,
    height: u32,
    rgb: &[u8],
    format: PixelFormat,
    layer: u8,
    origin: String,
    dry_run: bool,
) -> Result<ScreenPlan, String> {
    let panel = panel_for(width, height)?;
    let expected_rgb = rgb_buffer_len(width, height).map_err(|error| error.to_string())?;
    if rgb.len() != expected_rgb {
        return Err(t!(
            "screen.plan.rgb_size_mismatch",
            width = width,
            height = height,
            bytes = rgb.len()
        )
        .into_owned());
    }
    let payload = pack(rgb, format);
    validate_payload(panel, format, payload.len())?;
    let image = ScreenImage::static_image(panel, format, layer, payload).map_err(|error| {
        t!(
            "screen.plan.codec_refused_image",
            error = error.to_string()
        )
        .into_owned()
    })?;
    let packets = image.encode().map_err(|error| error.to_string())?;
    Ok(assemble(
        ScreenKind::Image,
        t!(
            "screen.plan.static_headline_layered",
            width = width,
            height = height,
            layer = layer,
            layers = panel.layers
        )
        .into_owned(),
        vendor_id,
        product_id,
        model,
        &image,
        packets,
        origin,
        dry_run,
    ))
}

/// Build a plan from in-memory RGB frames (the per-key editor and GIF
/// animations both land here).
///
/// One `(rgb, delay_ms)` per frame: `delay` is the byte the codec writes, so
/// `1..=255`; a single frame with a delay is still an animation on the wire,
/// exactly what the vendor sends for a one-shot effect. Every frame must share
/// the panel geometry and the buffer size, or the plan is refused before a
/// packet exists.
pub fn plan_for_frames(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    width: u32,
    height: u32,
    frames: &[(Vec<u8>, u8)],
    format: PixelFormat,
    origin: String,
    dry_run: bool,
) -> Result<ScreenPlan, String> {
    plan_for_frames_on_layer(
        vendor_id, product_id, model, width, height, frames, format, 1, origin, dry_run,
    )
}

/// [`plan_for_frames`] writing to an explicit 1-based layer, with the panel's
/// own delay floor enforced.
#[allow(clippy::too_many_arguments)]
pub fn plan_for_frames_on_layer(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    width: u32,
    height: u32,
    frames: &[(Vec<u8>, u8)],
    format: PixelFormat,
    layer: u8,
    origin: String,
    dry_run: bool,
) -> Result<ScreenPlan, String> {
    let panel = panel_for(width, height)?;
    if frames.is_empty() {
        return Err(t!("screen.plan.no_frames").into_owned());
    }
    if frames.len() > usize::from(panel.max_frames) {
        return Err(t!(
            "screen.plan.too_many_frames",
            count = frames.len(),
            width = panel.width,
            height = panel.height,
            max = panel.max_frames
        )
        .into_owned());
    }
    let expected_rgb = rgb_buffer_len(width, height).map_err(|error| error.to_string())?;
    let mut built = Vec::with_capacity(frames.len());
    for (index, (rgb, delay_ms)) in frames.iter().enumerate() {
        if rgb.len() != expected_rgb {
            return Err(t!(
                "screen.plan.frame_rgb_size",
                index = index,
                bytes = rgb.len(),
                width = width,
                height = height
            )
            .into_owned());
        }
        if *delay_ms == 0 && frames.len() > 1 {
            return Err(t!(
                "screen.plan.frame_delay_zero",
                index = index
            )
            .into_owned());
        }
        check_frame_delay(panel, *delay_ms, frames.len() > 1)?;
        let payload = pack(rgb, format);
        validate_payload(panel, format, payload.len())?;
        built.push(ScreenFrame {
            pixels: payload,
            delay_ms: *delay_ms,
        });
    }
    // O codec só aceita uma imagem de um quadro com atraso 0 (`static_image`):
    // um único quadro é uma imagem, não uma animação de 1 passo. O editor pode
    // guardar o atraso para quando houver um segundo quadro, mas no fio ele
    // não existe — e o plano diz isso em vez de mandar um delay inventado.
    let image = if built.len() == 1 {
        let frame = built.pop().expect("um quadro");
        ScreenImage::static_image(panel, format, layer, frame.pixels).map_err(|error| {
            t!(
                "screen.plan.codec_refused_image",
                error = error.to_string()
            )
            .into_owned()
        })?
    } else {
        ScreenImage::animation(panel, format, layer, built).map_err(|error| {
            t!(
                "screen.plan.codec_refused_animation",
                error = error.to_string()
            )
            .into_owned()
        })?
    };
    let packets = image.encode().map_err(|error| error.to_string())?;
    Ok(assemble(
        if image.frames.len() == 1 {
            ScreenKind::Image
        } else {
            ScreenKind::Animation
        },
        if image.frames.len() == 1 {
            t!(
                "screen.plan.static_headline",
                width = width,
                height = height
            )
            .into_owned()
        } else {
            t!(
                "screen.plan.animation_headline",
                count = image.frames.len()
            )
            .into_owned()
        },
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

/// Why a plan was not built. `Canceled` is not a failure: the operator (or the
/// app closing) asked to stop between frames, and nothing was left half-sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    Canceled,
    Refused(String),
}

impl PlanError {
    /// The one-line message the tab shows; cancellation reads as a stop, not
    /// as a refusal.
    pub fn into_message(self) -> String {
        match self {
            PlanError::Canceled => t!("screen.plan_error.canceled_message").into_owned(),
            PlanError::Refused(message) => message,
        }
    }
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanError::Canceled => {
                formatter.write_str(&t!("screen.plan_error.canceled_display"))
            }
            PlanError::Refused(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for PlanError {}

impl From<String> for PlanError {
    fn from(message: String) -> Self {
        PlanError::Refused(message)
    }
}

/// Build an animation plan from a directory; returns the file list in the
/// order the frames are numbered.
///
/// Pure std: no `egui`, no `Context`, no HID — every `plan_for_*` function can
/// run on a `std::thread` worker. The UI thread should prefer
/// [`plan_for_animation_with`] so it can show progress and stop early.
pub fn plan_for_animation(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    dir: &Path,
    format: PixelFormat,
    delay_ms: u8,
    dry_run: bool,
) -> Result<(ScreenPlan, Vec<PathBuf>), String> {
    plan_for_animation_with(
        vendor_id,
        product_id,
        model,
        dir,
        format,
        delay_ms,
        dry_run,
        Control::none(),
    )
    .map_err(PlanError::into_message)
}

/// [`plan_for_animation`] with a cancellation token and a progress callback
/// `Fn(frames_done, frames_total)`, both optional. Decoding and encoding all
/// frames is seconds of work on a big animation, so the caller runs this on a
/// worker thread and cancels from the UI.
pub fn plan_for_animation_with(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    dir: &Path,
    format: PixelFormat,
    delay_ms: u8,
    dry_run: bool,
    control: Control<'_>,
) -> Result<(ScreenPlan, Vec<PathBuf>), PlanError> {
    plan_for_animation_with_on_layer(
        vendor_id, product_id, model, dir, format, delay_ms, 1, None, dry_run, control,
    )
}

/// [`plan_for_animation_with`] with an explicit layer and an optional frame
/// cap: `limit` keeps the first N files and the plan headline says so, which is
/// the truncation the operator asked for after the "passa do teto" warning.
#[allow(clippy::too_many_arguments)]
pub fn plan_for_animation_with_on_layer(
    vendor_id: u16,
    product_id: u16,
    model: &str,
    dir: &Path,
    format: PixelFormat,
    delay_ms: u8,
    layer: u8,
    limit: Option<usize>,
    dry_run: bool,
    control: Control<'_>,
) -> Result<(ScreenPlan, Vec<PathBuf>), PlanError> {
    if delay_ms == 0 {
        return Err(PlanError::Refused(
            t!("screen.animation.delay_zero").into_owned(),
        ));
    }
    let mut files = animation_files(dir)?;
    let listed = files.len();
    if let Some(limit) = limit {
        files.truncate(limit);
    }
    if files.is_empty() {
        return Err(PlanError::Refused(
            t!("screen.animation.cap_would_empty").into_owned(),
        ));
    }
    let total = files.len();
    let mut frames = Vec::with_capacity(total);
    let mut panel: Option<ScreenPanel> = None;
    let mut geometry: Option<(u32, u32)> = None;
    for path in &files {
        if control.cancelled() {
            return Err(PlanError::Canceled);
        }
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
                return Err(PlanError::Refused(t!(
                    "screen.animation.geometry_mismatch",
                    path = path.display().to_string(),
                    width = loaded.width,
                    height = loaded.height,
                    first_width = width,
                    first_height = height
                )
                .into_owned()));
            }
            Some(_) => {}
        }
        let payload = pack(&loaded.rgb, format);
        validate_payload(frame_panel, format, payload.len()).map_err(PlanError::Refused)?;
        check_frame_delay(frame_panel, delay_ms, true).map_err(PlanError::Refused)?;
        frames.push(ScreenFrame {
            pixels: payload,
            delay_ms,
        });
        control.report(frames.len(), total);
    }
    let panel = panel.expect("lista não vazia");
    if frames.len() > usize::from(panel.max_frames) {
        return Err(PlanError::Refused(t!(
            "screen.plan.too_many_frames",
            count = frames.len(),
            width = panel.width,
            height = panel.height,
            max = panel.max_frames
        )
        .into_owned()));
    }
    if control.cancelled() {
        return Err(PlanError::Canceled);
    }
    let image = ScreenImage::animation(panel, format, layer, frames).map_err(|error| {
        PlanError::Refused(
            t!(
                "screen.plan.codec_refused_animation",
                error = error.to_string()
            )
            .into_owned(),
        )
    })?;
    let packets = image
        .encode()
        .map_err(|error| PlanError::Refused(error.to_string()))?;
    let headline = if listed > image.frames.len() {
        t!(
            "screen.animation.headline_truncated",
            count = image.frames.len(),
            listed = listed,
            max = panel.max_frames,
            layer = layer,
            layers = panel.layers
        )
        .into_owned()
    } else {
        t!(
            "screen.animation.headline_layered",
            count = image.frames.len(),
            layer = layer,
            layers = panel.layers
        )
        .into_owned()
    };
    let plan = assemble(
        ScreenKind::Animation,
        headline,
        vendor_id,
        product_id,
        model,
        &image,
        packets,
        t!(
            "screen.animation.origin_files",
            dir = dir.display().to_string(),
            count = files.len()
        )
        .into_owned(),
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
            SimpleCommand::Clock => t!("screen.simple.clock_headline").into_owned(),
            SimpleCommand::Clear => t!("screen.simple.clear_headline").into_owned(),
            SimpleCommand::Language(language) => t!(
                "screen.simple.language_headline",
                language = language_label_localized(*language)
            )
            .into_owned(),
            SimpleCommand::Brightness(level) => t!(
                "screen.simple.brightness_headline",
                level = level
            )
            .into_owned(),
            SimpleCommand::Effect(effect) => t!(
                "screen.simple.effect_headline",
                effect = effect
            )
            .into_owned(),
        }
    }
}

/// The language of the panel's own text, named in PT-BR: the interface is
/// Portuguese and the embedded face has no Han/kana glyphs, so the endonym
/// (`中文`, `日本語`) would draw as boxes. The tag is what the `0x2C` frame
/// carries, so it stays visible.
pub fn language_label(language: ScreenLanguage) -> &'static str {
    match language {
        ScreenLanguage::Chinese => "Chinês (zh)",
        ScreenLanguage::English => "Inglês (en)",
        ScreenLanguage::Japanese => "Japonês (ja)",
    }
}

/// Localized form of [`language_label`] for the screen.
pub fn language_label_localized(language: ScreenLanguage) -> String {
    match language {
        ScreenLanguage::Chinese => t!("screen.language.chinese").into_owned(),
        ScreenLanguage::English => t!("screen.language.english").into_owned(),
        ScreenLanguage::Japanese => t!("screen.language.japanese").into_owned(),
    }
}

/// Local wall clock, `localtime_r` over the system clock. The `0x28` frame
/// carries year/month/day/hour/minute/second directly.
pub fn local_clock() -> Result<sonix_codec::feature_settings::Clock, String> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| {
            t!(
                "screen.clock.before_1970",
                error = error.to_string()
            )
            .into_owned()
        })?
        .as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::localtime_r(&seconds, &mut tm) };
    if ok.is_null() {
        return Err(t!("screen.clock.local_convert_failed").into_owned());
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
                return Err(t!(
                    "screen.simple.brightness_out_of_range",
                    level = level,
                    max = MAX_BRIGHTNESS
                )
                .into_owned());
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
        origin: t!("screen.simple.origin_one_frame").into_owned(),
        packets: Arc::new(vec![packet]),
        first: vec![Sample {
            label: t!("screen.simple.sample_one_frame").into_owned(),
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
            t!("screen.sample.page_label", index = index).into_owned()
        } else {
            t!(
                "screen.sample.frame_page_label",
                frame = index / pages_per_frame,
                page = index % pages_per_frame
            )
            .into_owned()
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
///
/// Kept as the plain entry point: no cancellation, no progress. Long sends
/// should use [`send_packets_with`], which reports how far it got.
pub fn send_packets(
    sink: &mut dyn PacketSink,
    packets: &[[u8; REPORT_LEN]],
    gap_ms: u64,
) -> Result<usize, String> {
    send_packets_with(sink, packets, gap_ms, Control::none()).map(|report| report.sent)
}

/// [`send_packets`] with an optional stop token and progress callback
/// `Fn(pages_done, pages_total)`.
///
/// The token is checked *before* each page, so `sent` is exactly the pages
/// that reached the sink and the stop never lands mid-packet. A cancelled send
/// is `Ok(SendReport { status: Canceled, .. })`, distinct from a transport
/// error: the bytes already on the wire are real, and the caller must say so.
pub fn send_packets_with(
    sink: &mut dyn PacketSink,
    packets: &[[u8; REPORT_LEN]],
    gap_ms: u64,
    control: Control<'_>,
) -> Result<SendReport, String> {
    let total = packets.len();
    let mut sent = 0;
    for (index, packet) in packets.iter().enumerate() {
        if control.cancelled() {
            return Ok(SendReport {
                sent,
                total,
                status: SendStatus::Canceled,
            });
        }
        sink.send(packet)?;
        sent = index + 1;
        control.report(sent, total);
        if sent < total && gap_ms > 0 {
            std::thread::sleep(Duration::from_millis(gap_ms));
        }
    }
    Ok(SendReport {
        sent,
        total,
        status: SendStatus::Completed,
    })
}

/// The one function that opens the device. A dry-run plan returns before the
/// transport exists, which is what keeps "o plano não envia nada" true.
pub fn run_plan(plan: &ScreenPlan) -> Result<ScreenOutcome, String> {
    let gap_ms = if plan.total_pages > 1 {
        plan.page_gap_ms
    } else {
        0
    };
    run_plan_with(plan, gap_ms, Control::none())
}

/// [`run_plan`] with a per-page gap of the caller's choosing plus an optional
/// cancellation token and progress callback. A stop between pages returns
/// `status: Canceled` with the count of pages that really went out; the clear
/// acknowledgement is only read when every page was sent.
pub fn run_plan_with(
    plan: &ScreenPlan,
    gap_ms: u64,
    control: Control<'_>,
) -> Result<ScreenOutcome, String> {
    let started = Instant::now();
    if plan.dry_run {
        return Ok(ScreenOutcome {
            sent: 0,
            elapsed_ms: 0,
            simulated: true,
            ack: None,
            status: SendStatus::Completed,
        });
    }
    let mut sink = HidSink::open(plan.vendor_id, plan.product_id)?;
    let report = send_packets_with(&mut sink, &plan.packets, gap_ms, control)?;
    if report.status == SendStatus::Canceled {
        return Ok(ScreenOutcome {
            sent: report.sent,
            elapsed_ms: started.elapsed().as_millis(),
            simulated: false,
            ack: None,
            status: SendStatus::Canceled,
        });
    }
    let ack = if plan.kind == ScreenKind::Clear {
        match sink.recv() {
            Ok(reply) => match ClearAck::parse(&reply) {
                Ok(()) => Some(t!("screen.ack.clear_ok").into_owned()),
                Err(_) => Some(
                    t!(
                        "screen.ack.clear_bad_reply",
                        reply = hex(&reply[..5.min(reply.len())])
                    )
                    .into_owned(),
                ),
            },
            Err(error) => Some(
                t!(
                    "screen.ack.clear_no_reply",
                    error = error.to_string()
                )
                .into_owned(),
            ),
        }
    } else {
        None
    };
    Ok(ScreenOutcome {
        sent: report.sent,
        elapsed_ms: started.elapsed().as_millis(),
        simulated: false,
        ack,
        status: SendStatus::Completed,
    })
}

/// One read of the panel's own byte, the vendor's `readScreenByte`: one
/// request, one reply, no write. The reply must echo the opcode and must not be
/// the request played back (see [`sonix_codec::screen::decode_screen_reply`]).
fn read_screen_byte(
    vendor_id: u16,
    product_id: u16,
    packet: [u8; REPORT_LEN],
) -> Result<u8, String> {
    let mut sink = HidSink::open(vendor_id, product_id)?;
    sink.send(&packet)?;
    let reply = sink.recv()?;
    sonix_codec::screen::decode_screen_reply(&reply, &packet)
        .map_err(|error| {
            t!(
                "screen.read.byte_failed",
                opcode = format!("{:02X}", packet[0]),
                error = error.to_string()
            )
            .into_owned()
        })
}

/// Read the panel language (`0xA7`). Read-only.
pub fn read_screen_language(vendor_id: u16, product_id: u16) -> Result<ScreenLanguage, String> {
    let reply = read_screen_byte(
        vendor_id,
        product_id,
        sonix_codec::screen::language_query_packet(),
    )?;
    ScreenLanguage::from_code(reply)
        .map_err(|error| {
            t!(
                "screen.read.language_failed",
                error = error.to_string()
            )
            .into_owned()
        })
}

/// Read the panel brightness (`0xAE`), 0..=100. Read-only.
pub fn read_screen_brightness(vendor_id: u16, product_id: u16) -> Result<u8, String> {
    let level = read_screen_byte(
        vendor_id,
        product_id,
        sonix_codec::screen::brightness_query_packet(),
    )?;
    if level > MAX_BRIGHTNESS {
        return Err(t!(
            "screen.read.brightness_failed",
            level = level,
            max = MAX_BRIGHTNESS
        )
        .into_owned());
    }
    Ok(level)
}

/// The `--plan` text the CLI would print, rebuilt from the same packets. The
/// tab shows it in a scroll area so the operator can compare with
/// `epomaker screen … --plan`.
pub fn plan_lines(plan: &ScreenPlan) -> Vec<String> {
    let mut out = vec![
        t!("screen.plan_line.headline", headline = plan.headline.clone()).into_owned(),
        t!(
            "screen.plan_line.panel",
            width = plan.panel.width,
            height = plan.panel.height
        )
        .into_owned(),
        t!(
            "screen.plan_line.format",
            format = format_label_localized(plan.format)
        )
        .into_owned(),
        t!("screen.plan_line.origin", origin = plan.origin.clone()).into_owned(),
        t!(
            "screen.plan_line.frames",
            frames = plan.frames,
            pages_per_frame = plan.pages_per_frame,
            delay = plan.delay_ms
        )
        .into_owned(),
        t!("screen.plan_line.pages", total = plan.total_pages).into_owned(),
    ];
    for sample in &plan.first {
        out.push(format!("  {:<22}: {}", sample.label, sample.hex));
    }
    if plan.total_pages > plan.first.len() + plan.last.len() {
        out.push(
            t!(
                "screen.plan_line.middle_pages",
                count = plan.total_pages - plan.first.len() - plan.last.len()
            )
            .into_owned(),
        );
    }
    for sample in &plan.last {
        out.push(format!("  {:<22}: {}", sample.label, sample.hex));
    }
    out.push(
        t!("screen.plan_line.cadence", gap = plan.page_gap_ms).into_owned(),
    );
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

    /// Anything outside the published geometries is refused with a message
    /// that says nothing was sent; the newly published LCD/OLED sizes resolve.
    #[test]
    fn tamanho_fora_do_contrato_e_recusado_antes_de_qualquer_byte() {
        for (width, height) in [(300u32, 200u32), (0, 0), (500, 500)] {
            let error = panel_for(width, height).expect_err("deveria recusar");
            assert!(error.contains("nada foi enviado"), "{error}");
        }
        for (width, height) in [(320u32, 170u32), (240, 135), (320, 240), (160, 96)] {
            assert!(panel_for(width, height).is_ok(), "{width}x{height} publicado");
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

    // ---- endurecimento: limites de decode, cancelamento e progresso ----

    /// A fresh directory under the process TMPDIR, empty even if a previous
    /// run left files there.
    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("epomaker-screen-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("diretório temporário");
        dir
    }

    fn write_png(path: &Path, width: u32, height: u32, color: [u8; 3]) {
        image::RgbImage::from_pixel(width, height, image::Rgb(color))
            .save(path)
            .expect("PNG de teste");
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    /// A PNG signature + IHDR that *announces* a huge geometry, followed by an
    /// empty IDAT and IEND. The decoder can read the dimensions from it (the
    /// header ends at the first IDAT); decoding the pixels would fail with a
    /// truncation error — so if `load_image` reports the pixel limit instead,
    /// it never reached the decoder.
    fn png_header_only(path: &Path, width: u32, height: u32) {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut chunk = |kind: &[u8; 4], data: &[u8]| {
            bytes.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut crc_input = kind.to_vec();
            crc_input.extend_from_slice(data);
            bytes.extend_from_slice(&crc_input);
            bytes.extend_from_slice(&crc32(&crc_input).to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB, deflate, filter 0, sem interlace
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &[]);
        chunk(b"IEND", &[]);
        std::fs::write(path, bytes).expect("cabeçalho PNG");
    }

    /// 8000×8000 = 64 M pixels would be ~192 MB of RGB: refused from the
    /// header, with the size in the message, before any decode.
    #[test]
    fn imagem_acima_do_limite_e_recusada_sem_decodificar() {
        let dir = scratch("limite");
        let huge = dir.join("grande.png");
        png_header_only(&huge, 8_000, 8_000);
        let error = load_image(&huge).expect_err("8000x8000 deveria ser recusada");
        assert!(error.contains("imagem grande demais"), "{error}");
        assert!(error.contains("8000x8000"), "{error}");
        assert!(error.contains("> limite"), "{error}");
        // Nenhum sinal de decodificação: sem IDAT, um decode reclamaria de
        // truncamento, não do limite de pixels.
        assert!(!error.to_lowercase().contains("eof"), "{error}");
        assert!(!error.to_lowercase().contains("truncat"), "{error}");

        // O tamanho em disco é barrado antes até do cabeçalho: arquivo
        // esparso de MAX_BYTES + 1 B, sem custo de escrita.
        let heavy = dir.join("pesado.png");
        let file = std::fs::File::create(&heavy).expect("arquivo");
        file.set_len(MAX_BYTES + 1).expect("set_len");
        let error = load_image(&heavy).expect_err("acima de MAX_BYTES");
        assert!(error.contains("arquivo grande demais"), "{error}");

        // A mesma imagem no limite, mas com lado absurdo, também é recusada.
        let strip = dir.join("tira.png");
        png_header_only(&strip, 100_000, 1);
        let error = load_image(&strip).expect_err("lado acima de MAX_SIDE");
        assert!(error.contains("lado >"), "{error}");
    }

    /// Multiplications are checked: u32::MAX on both sides neither wraps nor
    /// panics, and the plan path refuses the geometry before touching pixels.
    #[test]
    fn dimensao_que_estoura_nao_entra_em_panico() {
        let error = check_image_limits(u32::MAX, u32::MAX).expect_err("deveria recusar");
        assert!(
            matches!(error, ImageLimitError::Side { max_side, .. } if max_side == MAX_SIDE),
            "{error:?}"
        );
        assert!(rgb_buffer_len(u32::MAX, u32::MAX).is_err());
        // 8192×8192 = 67 M pixels passa do teto de pixels mesmo com cada lado
        // dentro de MAX_SIDE.
        assert!(matches!(
            check_image_limits(MAX_SIDE, MAX_SIDE),
            Err(ImageLimitError::Pixels { .. })
        ));
        let plan = plan_for_pixels(
            0x3151,
            0x5002,
            "RT85",
            u32::MAX,
            u32::MAX,
            &[],
            PixelFormat::Rgb565,
            "teste".to_string(),
            true,
        );
        assert!(plan.is_err());
        // Um plano dry-run válido continua aceito: o teto não corta o painel.
        assert!(check_image_limits(394, 142).is_ok());
    }

    /// Cancelling between pages is `Canceled`, not `Err`, and `sent` is the
    /// real page count that reached the sink.
    #[test]
    fn o_token_de_cancelamento_interrompe_o_envio_no_meio() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CancelToken>();

        struct Canceling {
            token: CancelToken,
            cancel_at: usize,
            pages: usize,
        }
        impl PacketSink for Canceling {
            fn send(&mut self, _packet: &[u8; REPORT_LEN]) -> Result<(), String> {
                self.pages += 1;
                if self.pages == self.cancel_at {
                    self.token.cancel();
                }
                Ok(())
            }
        }

        let plan = plan_320(PixelFormat::Rgb565, true);
        let token = CancelToken::new();
        let mut sink = Canceling {
            token: token.clone(),
            cancel_at: 100,
            pages: 0,
        };
        let report = send_packets_with(&mut sink, &plan.packets, 0, Control::cancelling(&token))
            .expect("cancelar não é erro de transporte");
        assert_eq!(report.status, SendStatus::Canceled);
        assert!(report.canceled());
        assert_eq!(report.sent, 100);
        assert_eq!(report.total, 1_966);
        assert_eq!(sink.pages, 100);

        // Já cancelado antes da primeira página: nada sai.
        let early = CancelToken::new();
        early.cancel();
        let mut sink = Canceling {
            token: early.clone(),
            cancel_at: 0,
            pages: 0,
        };
        let report = send_packets_with(&mut sink, &plan.packets, 0, Control::cancelling(&early))
            .expect("cancelado antes");
        assert_eq!(report.sent, 0);
        assert_eq!(report.status, SendStatus::Canceled);
        assert_eq!(sink.pages, 0);

        // `run_plan` continua recusando o plano antes de abrir HID; o token
        // não transforma dry-run em erro.
        let outcome = run_plan_with(&plan, 0, Control::cancelling(&early)).expect("dry-run");
        assert!(outcome.simulated);
        assert!(!outcome.canceled());
        assert_eq!(outcome.status, SendStatus::Completed);
    }

    /// Progress is reported once per page, with the correct total, and never
    /// goes backwards.
    #[test]
    fn o_progresso_reporta_total_correto_e_e_monotonico() {
        struct Counting;
        impl PacketSink for Counting {
            fn send(&mut self, _packet: &[u8; REPORT_LEN]) -> Result<(), String> {
                Ok(())
            }
        }
        let plan = plan_320(PixelFormat::Rgb565, true);
        let seen = std::cell::RefCell::new(Vec::new());
        let progress = |done: usize, total: usize| seen.borrow_mut().push((done, total));
        let mut sink = Counting;
        let report = send_packets_with(
            &mut sink,
            &plan.packets,
            0,
            Control::none().reporting(&progress),
        )
        .expect("envio");
        assert_eq!(report.status, SendStatus::Completed);
        assert_eq!(report.sent, 1_966);
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 1_966);
        assert_eq!(seen.first(), Some(&(1, 1_966)));
        assert_eq!(seen.last(), Some(&(1_966, 1_966)));
        assert!(
            seen.windows(2)
                .all(|pair| pair[1].0 == pair[0].0 + 1 && pair[1].1 == 1_966),
            "progresso fora de ordem"
        );
    }

    /// Time sync is the `0x28` frame with the local wall clock; the packet
    /// round-trips through the codec's decoder.
    #[test]
    fn a_sincronizacao_de_tempo_e_o_frame_0x28_com_a_hora_local() {
        let plan = plan_for_simple(
            0x3151,
            0x5002,
            "RT85",
            ScreenPanel::KEYBOARD_320X172,
            PixelFormat::Rgb565,
            SimpleCommand::Clock,
            true,
        )
        .expect("relógio");
        assert_eq!(plan.packets[0][0], 0x28, "SET_OLEDCLOCK");
        assert_eq!(plan.total_pages, 1);
        let clock = sonix_codec::screen::decode_clock_packet(&plan.packets[0])
            .expect("o frame decodifica");
        assert!(clock.year >= 2024, "ano {}", clock.year);
        assert!((1..=12).contains(&clock.month));
        assert!((1..=31).contains(&clock.day));
        assert!(clock.hour <= 23 && clock.minute <= 59 && clock.second <= 59);
        let now = local_clock().expect("hora local");
        if (now.year, now.month, now.day) == (clock.year, clock.month, clock.day) {
            let seconds = |c: &sonix_codec::feature_settings::Clock| {
                i32::from(c.hour) * 3_600 + i32::from(c.minute) * 60 + i32::from(c.second)
            };
            // A leitura e o plano podem cruzar um segundo; dois é tolerância.
            assert!((seconds(&now) - seconds(&clock)).abs() <= 2);
        }
    }

    /// The rate is derived from the delay byte, and the byte cannot express a
    /// rate outside 3.9..=1000 fps: that is refused, never clamped.
    #[test]
    fn a_taxa_de_quadros_vem_do_atraso_e_recusa_fora_de_faixa() {
        assert_eq!(fps_from_delay(40), 25.0);
        assert_eq!(fps_from_delay(1), 1_000.0);
        assert!((fps_from_delay(255) - 3.921_568_7).abs() < 1e-4);
        assert_eq!(fps_from_delay(0), 0.0, "0 no fio é imagem estática");

        assert_eq!(delay_from_fps(25.0), Ok(40));
        assert_eq!(delay_from_fps(1000.0), Ok(1));
        assert_eq!(delay_from_fps(3.9), Ok(255));

        // Fora da faixa: recusa com o motivo, sem inventar um atraso.
        for fps in [0.0, -1.0, f32::NAN, f32::INFINITY, 2.0, 2_000.0] {
            let error = delay_from_fps(fps).expect_err("fora de faixa");
            assert!(error.contains("fps"), "{error}");
        }
        let error = delay_from_fps(2_000.0).unwrap_err();
        assert!(error.contains("nada foi alterado"), "{error}");
    }

    /// The header table is the seven fields the codec really writes, and both
    /// the mode and the loop byte are measurably absent.
    #[test]
    fn o_cabecalho_da_imagem_tem_sete_bytes_sem_modo_nem_laco() {
        assert_eq!(IMAGE_HEADER.len(), 7);
        let names: Vec<&str> = IMAGE_HEADER.iter().map(|field| field.name).collect();
        assert_eq!(
            names,
            ["cmd", "quadro", "total", "atraso", "página LE16", "len", "ck"]
        );
        assert_eq!(IMAGE_HEADER[3].index, 3, "o atraso é o byte 3");
        assert!(IMAGE_HEADER.iter().all(|field| field.index <= 7));
        assert!(!header_has_mode_byte());
        assert!(
            !names
                .iter()
                .any(|name| name.contains("modo") || name.contains("laço")),
            "a tabela não inventa coluna de modo/laço"
        );
    }

    /// The set timing is derived from the two header values: delay per frame
    /// and the frame count. No loop count is invented on the line.
    #[test]
    fn o_tempo_do_conjunto_vem_do_atraso_e_da_contagem() {
        let timing = set_timing(10, 40);
        assert_eq!(timing.fps(), 25.0);
        assert_eq!(timing.duration_ms(), 400);
        let line = timing.line();
        assert!(line.contains("10 quadro"), "{line}");
        assert!(line.contains("25.0 fps"), "{line}");
        assert!(line.contains("400 ms por ciclo"), "{line}");

        // Um quadro só, imagem estática: 0 no fio, nenhuma taxa inventada.
        let still = set_timing(1, 0);
        assert_eq!(still.fps(), 0.0);
        assert_eq!(still.duration_ms(), 0);
    }

    /// The features with no opcode are declared, with the measured reason, and
    /// a countdown request is refused instead of opening a screen.
    #[test]
    fn o_que_nao_tem_comando_e_declarado_com_o_motivo() {
        let mode = absent_feature("屏幕播放方式").expect("modo de reprodução");
        assert!(mode.reason.contains("opcode"));
        let looping = absent_feature("循环播放").expect("loop");
        assert!(looping.reason.contains("laço"));
        let countdown = absent_feature("倒计时").expect("contagem regressiva");
        assert!(countdown.reason.contains("keycode"), "{}", countdown.reason);
        assert!(countdown.reason.contains("10 24 00 00"));
        assert!(absent_feature("亮度").is_none(), "o que existe não é ausência");
        assert_eq!(ABSENT_FEATURES.len(), 3);
    }

    /// `max_image_width/height` must not turn a legitimate 320×172 frame into
    /// a refusal.
    #[test]
    fn um_jpeg_de_tela_decodifica_abaixo_do_limite() {
        let dir = scratch("jpeg");
        let path = dir.join("tela.jpg");
        let pixels = image::RgbImage::from_pixel(320, 172, image::Rgb([0x20, 0x40, 0x60]));
        let file = std::fs::File::create(&path).expect("arquivo");
        let mut writer = std::io::BufWriter::new(file);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 90)
            .encode(pixels.as_raw(), 320, 172, image::ExtendedColorType::Rgb8)
            .expect("JPEG de teste");
        drop(writer);
        let loaded = load_image(&path).expect("JPEG dentro do limite");
        assert_eq!((loaded.width, loaded.height), (320, 172));
        assert_eq!(loaded.rgb.len(), 320 * 172 * 3);
    }

    /// Planning is pure std, so it runs on a worker thread; the token stops it
    /// between frames and the progress counts frames, not pages.
    #[test]
    fn o_planejamento_da_animacao_roda_fora_da_ui_e_respeita_o_token() {
        let dir = scratch("anim-thread");
        write_png(&dir.join("frame1.png"), 320, 172, [0x10, 0x20, 0x30]);
        write_png(&dir.join("frame2.png"), 320, 172, [0x90, 0x40, 0x00]);

        let token = CancelToken::new();
        token.cancel();
        let canceled = plan_for_animation_with(
            0x3151,
            0x5002,
            "RT85",
            &dir,
            PixelFormat::Rgb565,
            40,
            true,
            Control::cancelling(&token),
        )
        .expect_err("token cancelado");
        assert_eq!(canceled, PlanError::Canceled);
        assert!(PlanError::Canceled
            .into_message()
            .contains("nenhum byte foi enviado"));

        // Sem `egui` no caminho: a mesma chamada roda numa thread comum.
        let dir_for_thread = dir.clone();
        let handle = std::thread::spawn(move || {
            plan_for_animation(
                0x3151,
                0x5002,
                "RT85",
                &dir_for_thread,
                PixelFormat::Rgb565,
                40,
                true,
            )
        });
        let (plan, files) = handle.join().expect("thread sem pânico").expect("plano");
        assert_eq!(plan.frames, 2);
        assert_eq!(files.len(), 2);
        assert_eq!(plan.total_pages, plan.pages_per_frame * 2);
        assert!(plan.dry_run);

        let seen = std::cell::RefCell::new(Vec::new());
        let progress = |done: usize, total: usize| seen.borrow_mut().push((done, total));
        plan_for_animation_with(
            0x3151,
            0x5002,
            "RT85",
            &dir,
            PixelFormat::Rgb565,
            40,
            true,
            Control::none().reporting(&progress),
        )
        .expect("plano com progresso");
        assert_eq!(seen.into_inner(), vec![(1, 2), (2, 2)]);

        // O `load_image` dentro do planejamento recusa o quadro grande antes
        // de decodificar: o erro sai tipado, com o caminho do arquivo.
        let bad = scratch("anim-limite");
        png_header_only(&bad.join("frame1.png"), 8_000, 8_000);
        let error = plan_for_animation_with(
            0x3151,
            0x5002,
            "RT85",
            &bad,
            PixelFormat::Rgb565,
            40,
            true,
            Control::none(),
        )
        .expect_err("quadro grande demais");
        match error {
            PlanError::Refused(message) => {
                assert!(message.contains("imagem grande demais"), "{message}")
            }
            PlanError::Canceled => panic!("não foi cancelado"),
        }
    }
}


#[cfg(test)]
mod gif_and_frame_tests {
    use super::*;

    /// O GIF de dois quadros usado pelo importador do `epomaker-backup`:
    /// 160×80, 20 cs por quadro. Serve para provar o caminho de decodificação
    /// e a recusa de geometria que não é de painel.
    const GIF: &[u8] = include_bytes!("../../epomaker-backup/tests/data/two-frames-160x80.gif");

    fn gif_path() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "epomaker-gui-gif-{}-{}.gif",
            std::process::id(),
            line!()
        ));
        std::fs::write(&path, GIF).expect("grava o GIF de teste");
        path
    }

    #[test]
    fn a_gif_delay_never_reaches_zero_and_is_clamped_to_the_byte() {
        assert_eq!(gif_delay_ms(0), 100, "0 cs vira o padrão de 100 ms");
        assert_eq!(gif_delay_ms(20), 200);
        assert_eq!(gif_delay_ms(25), 250);
        assert_eq!(gif_delay_ms(26), 255, "acima do byte, prende em 255");
        assert_eq!(gif_delay_ms(40), 255);
    }

    #[test]
    fn a_gif_decodes_every_frame_and_its_own_delay() {
        let path = gif_path();
        assert!(is_gif(&path), "a assinatura decide, não a extensão");
        let (width, height, frames) = decode_gif_frames(&path).expect("GIF válido");
        assert_eq!((width, height), (160, 80));
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].1, 200, "20 cs → 200 ms");
        assert_eq!(frames[1].1, 200);
        assert_eq!(frames[0].0.len(), 160 * 80 * 3, "RGB de 3 bytes");
        // 160×80 não é nenhum painel publicado: o plano recusa em vez de
        // esticar a arte para caber.
        let error = plan_for_frames(
            0x3151,
            0x5030,
            "HE65 V2",
            width,
            height,
            &frames,
            PixelFormat::Rgb565,
            path.display().to_string(),
            true,
        )
        .expect_err("geometria fora do painel");
        assert!(error.contains("320x172"), "{error}");
        // E a imagem estática de um GIF usa o primeiro quadro.
        let loaded = load_image(&path).expect("primeiro quadro");
        assert_eq!((loaded.width, loaded.height), (160, 80));
        assert_eq!(loaded.rgb.len(), 160 * 80 * 3);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_in_memory_frame_plan_is_static_for_one_and_animated_for_many() {
        let one = vec![(vec![0u8; 320 * 172 * 3], 40u8)];
        let plan = plan_for_frames(
            0x3151,
            0x5002,
            "RT85",
            320,
            172,
            &one,
            PixelFormat::Rgb565,
            "um quadro".to_string(),
            true,
        )
        .expect("um quadro é imagem");
        assert_eq!(plan.kind, ScreenKind::Image);
        assert_eq!(plan.frames, 1);
        assert_eq!(plan.packets[0][3], 0, "estático no fio leva delay 0");

        let many = vec![
            (vec![0u8; 320 * 172 * 3], 40u8),
            (vec![0u8; 320 * 172 * 3], 120u8),
        ];
        let plan = plan_for_frames(
            0x3151,
            0x5002,
            "RT85",
            320,
            172,
            &many,
            PixelFormat::Rgb565,
            "dois quadros".to_string(),
            true,
        )
        .expect("dois quadros é animação");
        assert_eq!(plan.kind, ScreenKind::Animation);
        assert_eq!(plan.frames, 2);
        let pages = pages_for(ScreenPanel::KEYBOARD_320X172, PixelFormat::Rgb565);
        assert_eq!(plan.packets[pages][3], 120, "cada quadro com seu atraso");

        // Nenhum quadro, atraso 0 num meio de animação e buffer torto são
        // recusados antes de existir packet.
        assert!(plan_for_frames(0x3151, 0x5002, "RT85", 320, 172, &[], PixelFormat::Rgb565, "x".into(), true).is_err());
        let zero = vec![
            (vec![0u8; 320 * 172 * 3], 0u8),
            (vec![0u8; 320 * 172 * 3], 40u8),
        ];
        assert!(plan_for_frames(0x3151, 0x5002, "RT85", 320, 172, &zero, PixelFormat::Rgb565, "x".into(), true).is_err());
        let short = vec![(vec![0u8; 10], 40u8)];
        assert!(plan_for_frames(0x3151, 0x5002, "RT85", 320, 172, &short, PixelFormat::Rgb565, "x".into(), true).is_err());
    }

    #[test]
    fn every_published_panel_resolves_with_its_class_limits() {
        for (width, height, frames, layers, per_frame, max_delay) in [
            (320u32, 172u32, 50u16, 5u8, true, 255u16),
            (320, 170, 250, 1, true, 255),
            (240, 135, 40, 3, false, 1000),
            (240, 136, 40, 3, false, 1000),
            (320, 240, 40, 3, false, 1000),
            (160, 96, 250, 1, true, 255),
            (96, 160, 80, 1, true, 255),
            (240, 240, 50, 5, true, 255),
            (394, 142, 50, 5, true, 255),
        ] {
            let profile = profile_for(width, height).unwrap_or_else(|error| panic!("{width}x{height}: {error}"));
            assert_eq!(profile.panel.max_frames, frames, "{width}x{height}");
            assert_eq!(profile.panel.layers, layers, "{width}x{height}");
            assert_eq!(profile.per_frame_delay, per_frame, "{width}x{height}");
            assert_eq!(profile.max_delay_ms, max_delay, "{width}x{height}");
        }
        // Um tamanho fora do contrato continua sendo recusado, com o nome.
        let error = profile_for(300, 200).unwrap_err();
        assert!(error.contains("300x200"), "{error}");
        assert!(error.contains("nada foi enviado"), "{error}");
    }

    #[test]
    fn the_lcd_class_publishes_1000_ms_but_the_wire_byte_caps_at_255() {
        let lcd = profile_for(240, 135).expect("painel LCD");
        assert_eq!(delay_bounds(lcd), (20, 255));
        let note = delay_ceiling_note(lcd).expect("nota do teto");
        assert!(note.contains("20..=1000"), "{note}");
        assert!(note.contains("1..=255"), "{note}");
        assert!(note.contains("pendente de prova"), "{note}");
        // A classe OLED cabe no byte: sem nota.
        assert!(delay_ceiling_note(profile_for(320, 172).unwrap()).is_none());
        // A faixa prende o mínimo do painel e recusa abaixo dele.
        let panel = panel_for(240, 135).unwrap();
        assert!(check_frame_delay(panel, 10, true).is_err());
        assert!(check_frame_delay(panel, 20, true).is_ok());
        assert!(check_frame_delay(panel, 0, false).is_ok());
    }

    #[test]
    fn the_truncation_line_says_how_many_frames_go_out() {
        let note = truncate_note(300, 250);
        assert!(note.contains("300 quadros"), "{note}");
        assert!(note.contains("250 primeiros"), "{note}");
        assert!(note.contains("50 quadro"), "{note}");
        let inside = truncate_note(10, 50);
        assert!(inside.contains("dentro do teto"), "{inside}");
    }

    #[test]
    fn the_plan_carries_the_chosen_layer_and_refuses_it_above_the_panel() {
        let rgb = vec![0u8; 320 * 172 * 3];
        let plan = plan_for_pixels_on_layer(0x3151, 0x5030, "HE65 V2", 320, 172, &rgb, PixelFormat::Rgb565, 3, "teste".into(), true).expect("plano");
        assert!(plan.headline.contains("camada 3 de 5"), "{}", plan.headline);
        assert!(plan_for_pixels_on_layer(0x3151, 0x5030, "HE65 V2", 320, 172, &rgb, PixelFormat::Rgb565, 6, "teste".into(), true).is_err());
        assert!(!LAYER_WIRE_NOTE.contains("0x"), "{}", LAYER_WIRE_NOTE);
        assert!(LAYER_WIRE_NOTE_DEBUG.contains("0xA5"));
    }
}
