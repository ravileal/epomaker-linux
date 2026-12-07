//! `screen` — imagem, animação e os comandos simples do painel/OLED.
//!
//! O protocolo já existia em `sonix-codec::screen` (cabeçalho
//! `[cmd, quadro, total, delay, página LE16, len, ck]`, 56 B de payload,
//! `sum_complement` no byte 7) e nenhum subcomando da CLI o alcançava: o
//! `screen-sync` manda a cor média no frame `14 01` do teclado, que é outro
//! caminho. Este módulo é o canal do app (`0x25`/`0x29`), não o do firmware do
//! teclado.
//!
//! # Regras
//!
//! 1. A geometria é **contrato do codec**: o painel sai das dimensões do
//!    arquivo e precisa casar com um preset publicado (320×172, 240×240,
//!    394×142). Qualquer outro tamanho é recusado com erro tipado, antes de
//!    qualquer byte ir para o HID.
//! 2. Sem `--yes` nada é enviado; `--plan` vence `--yes` e imprime as duas
//!    primeiras e as duas últimas páginas em hex, com a contagem total.
//! 3. O caminho de imagem **não lê nada** antes de escrever: não há rajada de
//!    leitura para ensurdecer a placa. A única leitura do módulo é o ack do
//!    `--clear`, que vem **depois** do frame.
//! 4. Toda escrita leva a etiqueta [`UNVERIFIED`]: os frames vêm do codec
//!    (`re/vendor/bundle.pretty.js`, citado em `sonix-codec/src/screen.rs`),
//!    não de uma captura nesta bancada.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use epomaker_hid::{Transport, REPORT_LEN};
use sonix_codec::feature_settings::Clock;
use sonix_codec::screen::{
    brightness_packet, clear_screen_packet, clock_packet, effect_packet, language_packet, ClearAck,
    PixelFormat, ScreenFrame, ScreenImage, ScreenLanguage, ScreenPanel, MAX_BRIGHTNESS,
    SCREEN_CHUNK_BYTES,
};

use crate::profile_cmd::{has, hex, option_value, parse_id, unverified};

/// Pausa de fábrica entre duas páginas de imagem (`screen.rs`: o app dorme
/// 5 ms depois de cada chunk).
pub const PAGE_GAP_MS: u64 = 5;
/// Espera de uma leitura isolada (o ack do `--clear`).
pub const ACK_SETTLE_MS: u64 = 100;

/// Os presets de geometria que o codec publica.
///
/// 320×172 aparece duas vezes no vendor (HIT Screen, 27 quadros; teclado, 50);
/// aqui vale o limite maior da classe, porque é o mesmo painel e a CLI não tem
/// como distinguir o produto pelo VID/PID antes de falar com ele.
pub const PANELS: [ScreenPanel; 4] = [
    ScreenPanel::HIT_320X172,
    ScreenPanel::KEYBOARD_320X172,
    ScreenPanel::KEYBOARD_240X240,
    ScreenPanel::KEYBOARD_394X142,
];

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.screen")
}

/// Um erro que diz se algo foi enviado.
#[derive(Debug)]
pub enum ScreenError {
    Usage(String),
    Image {
        path: String,
        reason: String,
    },
    PanelSize {
        width: u32,
        height: u32,
        expected: String,
    },
    TooManyFrames {
        count: usize,
        max: u16,
        width: u16,
        height: u16,
    },
    DelayOutOfRange {
        delay: u32,
    },
    Hid {
        vid: u16,
        pid: u16,
        reason: String,
    },
    ClearAckMismatch {
        reply: String,
    },
    Codec(sonix_codec::Error),
}

impl std::fmt::Display for ScreenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScreenError::Usage(text) => write!(f, "{text}"),
            ScreenError::Image { path, reason } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.screen.image", a0 = path, a1 = reason)
            ),
            ScreenError::PanelSize {
                width,
                height,
                expected,
            } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.screen.the_image_is_x_the_codec",
                    a0 = width,
                    a1 = height,
                    a2 = expected
                )
            ),
            ScreenError::TooManyFrames {
                count,
                max,
                width,
                height,
            } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.screen.too_many_frames_the_x_panel",
                    a0 = count,
                    a1 = width,
                    a2 = height,
                    a3 = max
                )
            ),
            ScreenError::DelayOutOfRange { delay } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.screen.delay_ms_outside_1_255_byte", a0 = delay)
            ),
            ScreenError::Hid { vid, pid, reason } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.profile_ops.hid",
                    a0 = format!("{vid:04x}"),
                    a1 = format!("{pid:04x}"),
                    a2 = reason
                )
            ),
            ScreenError::ClearAckMismatch { reply } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.screen.the_panel_replied_instead_of_ac", a0 = reply)
            ),
            ScreenError::Codec(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ScreenError {}

impl From<sonix_codec::Error> for ScreenError {
    fn from(error: sonix_codec::Error) -> Self {
        ScreenError::Codec(error)
    }
}

/// O que o comando faz; exatamente um por chamada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Image {
        path: PathBuf,
        format: PixelFormat,
    },
    Animation {
        dir: PathBuf,
        format: PixelFormat,
        delay_ms: u8,
    },
    Clock,
    Clear,
    Language(ScreenLanguage),
    Brightness(u8),
    Effect(u8),
}

impl Action {
    fn name(&self) -> std::borrow::Cow<'static, str> {
        match self {
            Action::Image { .. } => rust_i18n::t!("cli.screen.action_image"),
            Action::Animation { .. } => rust_i18n::t!("cli.screen.animation"),
            Action::Clock => rust_i18n::t!("cli.screen.clock_2"),
            Action::Clear => rust_i18n::t!("cli.screen.clear"),
            Action::Language(_) => rust_i18n::t!("cli.screen.language"),
            Action::Brightness(_) => rust_i18n::t!("cli.screen.brightness"),
            Action::Effect(_) => rust_i18n::t!("cli.screen.effect"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Args {
    pub vid: u16,
    pub pid: u16,
    pub action: Action,
    pub page_ms: u64,
    pub plan: bool,
    pub yes: bool,
}

/// Resolve o painel publicado a partir das dimensões do arquivo.
pub fn panel_for(width: u32, height: u32) -> Result<ScreenPanel, ScreenError> {
    let width16 = u16::try_from(width).unwrap_or(u16::MAX);
    let height16 = u16::try_from(height).unwrap_or(u16::MAX);
    // 320×172 tem dois presets com a mesma geometria; fica o de limite maior.
    let found = PANELS
        .iter()
        .find(|panel| panel.width == width16 && panel.height == height16)
        .copied();
    match found {
        Some(ScreenPanel {
            width: 320,
            height: 172,
            ..
        }) => Ok(ScreenPanel::KEYBOARD_320X172),
        Some(panel) => Ok(panel),
        None => Err(ScreenError::PanelSize {
            width,
            height,
            expected: rust_i18n::t!("cli.screen.320x172_240x240_or_394x142").to_string(),
        }),
    }
}

fn parse_format(text: &str) -> Result<PixelFormat, ScreenError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "rgb565" | "565" => Ok(PixelFormat::Rgb565),
        "rgb888" | "888" => Ok(PixelFormat::Rgb888),
        other => Err(ScreenError::Usage(
            rust_i18n::t!(
                "cli.screen.format_unknown_use_rgb565_or_rgb888",
                a0 = format!("{:?}", other)
            )
            .to_string(),
        )),
    }
}

fn parse_language(text: &str) -> Result<ScreenLanguage, ScreenError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "zh" | "cn" | "chinese" => Ok(ScreenLanguage::Chinese),
        "en" | "english" => Ok(ScreenLanguage::English),
        "ja" | "jp" | "japanese" => Ok(ScreenLanguage::Japanese),
        other => Err(ScreenError::Usage(
            rust_i18n::t!(
                "cli.screen.language_unknown_use_zh_en_or",
                a0 = format!("{:?}", other)
            )
            .to_string(),
        )),
    }
}

pub fn parse(args: &[String]) -> Result<Args, ScreenError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.screen");
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(ScreenError::Usage(USAGE.to_string()));
    };

    let format = match option_value(args, "--format") {
        Some(text) => parse_format(text)?,
        None => PixelFormat::Rgb565,
    };
    let page_ms = match option_value(args, "--page-ms") {
        Some(text) => text.parse::<u64>().map_err(|_| {
            ScreenError::Usage(
                rust_i18n::t!(
                    "cli.screen.page_ms_is_not_a_millisecond",
                    a0 = format!("{:?}", text)
                )
                .to_string(),
            )
        })?,
        None => PAGE_GAP_MS,
    };
    if page_ms > 1_000 {
        return Err(ScreenError::Usage(
            rust_i18n::t!("cli.screen.page_ms_is_too_large_maximum", a0 = page_ms).to_string(),
        ));
    }

    let mut chosen: Vec<Action> = Vec::new();
    if let Some(text) = option_value(args, "--image") {
        chosen.push(Action::Image {
            path: PathBuf::from(text),
            format,
        });
    }
    if let Some(text) = option_value(args, "--animation") {
        let delay = option_value(args, "--delay-ms").ok_or_else(|| {
            ScreenError::Usage(
                rust_i18n::t!("cli.screen.animation_requires_delay_ms_n_1")
                    .into_owned()
                    .to_string(),
            )
        })?;
        let delay: u32 = delay.parse().map_err(|_| {
            ScreenError::Usage(
                rust_i18n::t!(
                    "cli.screen.delay_ms_is_not_a_millisecond",
                    a0 = format!("{:?}", delay)
                )
                .to_string(),
            )
        })?;
        let delay_ms = u8::try_from(delay).map_err(|_| ScreenError::DelayOutOfRange { delay })?;
        if delay_ms == 0 {
            return Err(ScreenError::DelayOutOfRange { delay });
        }
        chosen.push(Action::Animation {
            dir: PathBuf::from(text),
            format,
            delay_ms,
        });
    }
    if has(args, "--clock") {
        chosen.push(Action::Clock);
    }
    if has(args, "--clear") {
        chosen.push(Action::Clear);
    }
    if let Some(text) = option_value(args, "--language") {
        chosen.push(Action::Language(parse_language(text)?));
    }
    if let Some(text) = option_value(args, "--brightness") {
        let level: u32 = text.parse().map_err(|_| {
            ScreenError::Usage(
                rust_i18n::t!(
                    "cli.screen.brightness_is_not_a_number_0",
                    a0 = format!("{:?}", text)
                )
                .to_string(),
            )
        })?;
        if level > u32::from(MAX_BRIGHTNESS) {
            return Err(ScreenError::Usage(
                rust_i18n::t!(
                    "cli.screen.brightness_outside_0",
                    a0 = level,
                    a1 = MAX_BRIGHTNESS
                )
                .to_string(),
            ));
        }
        chosen.push(Action::Brightness(level as u8));
    }
    if let Some(text) = option_value(args, "--effect") {
        let effect: u8 = text.parse().map_err(|_| {
            ScreenError::Usage(
                rust_i18n::t!(
                    "cli.screen.effect_is_not_a_byte_0",
                    a0 = format!("{:?}", text)
                )
                .to_string(),
            )
        })?;
        chosen.push(Action::Effect(effect));
    }

    let action = match chosen.len() {
        1 => chosen.remove(0),
        0 => return Err(ScreenError::Usage(USAGE.to_string())),
        _ => {
            return Err(ScreenError::Usage(
                rust_i18n::t!("cli.screen.pick_one_action_per_call_image")
                    .into_owned()
                    .to_string(),
            ))
        }
    };

    if !matches!(action, Action::Image { .. } | Action::Animation { .. })
        && (option_value(args, "--format").is_some() || option_value(args, "--page-ms").is_some())
    {
        return Err(ScreenError::Usage(
            rust_i18n::t!("cli.screen.format_and_page_ms_only_work").to_string(),
        ));
    }

    Ok(Args {
        vid,
        pid,
        action,
        page_ms,
        plan: has(args, "--plan"),
        yes: has(args, "--yes"),
    })
}

// ---------------------------------------------------------------------------
// Conversão da imagem
// ---------------------------------------------------------------------------

/// RGB565 big-endian, como o app monta (`p >> 8`, depois `p & 255`).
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

/// RGB888: os canais passam sem reordenação; o artefato não estabelece a ordem.
pub fn pack_rgb888(pixels: &[u8]) -> Vec<u8> {
    pixels.to_vec()
}

fn pack(pixels: &[u8], format: PixelFormat) -> Vec<u8> {
    match format {
        PixelFormat::Rgb565 => pack_rgb565(pixels),
        PixelFormat::Rgb888 => pack_rgb888(pixels),
    }
}

fn load_rgb(path: &Path) -> Result<(u32, u32, Vec<u8>), ScreenError> {
    let dimensions = image::image_dimensions(path).map_err(|error| ScreenError::Image {
        path: path.display().to_string(),
        reason: error.to_string(),
    })?;
    let opened = image::open(path).map_err(|error| ScreenError::Image {
        path: path.display().to_string(),
        reason: error.to_string(),
    })?;
    let rgb = opened.to_rgb8();
    let (width, height) = (dimensions.0, dimensions.1);
    if rgb.dimensions() != (width, height) {
        return Err(ScreenError::Image {
            path: path.display().to_string(),
            reason: rust_i18n::t!(
                "cli.screen.the_header_says_x_but_decoding",
                a0 = width,
                a1 = height,
                a2 = rgb.width(),
                a3 = rgb.height()
            )
            .to_string(),
        });
    }
    Ok((width, height, rgb.into_raw()))
}

/// Uma imagem estática: geometria validada contra os presets do codec.
pub fn image_from_path(path: &Path, format: PixelFormat) -> Result<ScreenImage, ScreenError> {
    let (width, height, pixels) = load_rgb(path)?;
    let panel = panel_for(width, height)?;
    let payload = pack(&pixels, format);
    ScreenImage::static_image(panel, format, 1, payload).map_err(ScreenError::Codec)
}

fn image_files(dir: &Path) -> Result<Vec<PathBuf>, ScreenError> {
    let entries = std::fs::read_dir(dir).map_err(|error| ScreenError::Image {
        path: dir.display().to_string(),
        reason: error.to_string(),
    })?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| {
            path.extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "webp"
                    )
                })
                .unwrap_or(false)
        })
        .collect();
    // Ordem natural: `frame2` antes de `frame10`, não o contrário do sort de
    // string. É a numeração que o cabeçalho carrega.
    files.sort_by(|left, right| {
        let left = left.file_name().unwrap_or_default().to_string_lossy();
        let right = right.file_name().unwrap_or_default().to_string_lossy();
        natural_cmp(&left, &right)
    });
    if files.is_empty() {
        return Err(ScreenError::Image {
            path: dir.display().to_string(),
            reason: rust_i18n::t!("cli.screen.no_image_file_in_the_directory").to_string(),
        });
    }
    Ok(files)
}

/// Quebra um nome em sequências de dígitos e de não-dígitos.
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

/// Compara nomes tratando os números como números (`2 < 10`).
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

/// Uma animação: os quadros vêm do diretório em ordem de nome.
pub fn animation_from_dir(
    dir: &Path,
    format: PixelFormat,
    delay_ms: u8,
) -> Result<(ScreenImage, Vec<PathBuf>), ScreenError> {
    if delay_ms == 0 {
        return Err(ScreenError::DelayOutOfRange { delay: 0 });
    }
    let files = image_files(dir)?;
    let mut frames = Vec::with_capacity(files.len());
    let mut panel: Option<ScreenPanel> = None;
    for path in &files {
        let (width, height, pixels) = load_rgb(path)?;
        let frame_panel = panel_for(width, height)?;
        match panel {
            None => panel = Some(frame_panel),
            Some(first)
                if first.width != frame_panel.width || first.height != frame_panel.height =>
            {
                return Err(ScreenError::Usage(
                    rust_i18n::t!(
                        "cli.screen.is_x_and_the_first_frame",
                        a0 = path.display(),
                        a1 = width,
                        a2 = height,
                        a3 = first.width,
                        a4 = first.height
                    )
                    .to_string(),
                ))
            }
            Some(_) => {}
        }
        frames.push(ScreenFrame {
            pixels: pack(&pixels, format),
            delay_ms,
        });
    }
    let panel = panel.expect("lista não vazia");
    if frames.len() > usize::from(panel.max_frames) {
        return Err(ScreenError::TooManyFrames {
            count: frames.len(),
            max: panel.max_frames,
            width: panel.width,
            height: panel.height,
        });
    }
    let image = ScreenImage::animation(panel, format, 1, frames).map_err(ScreenError::Codec)?;
    Ok((image, files))
}

// ---------------------------------------------------------------------------
// Plano e envio
// ---------------------------------------------------------------------------

/// Números que o plano e o resumo imprimem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenPlan {
    pub panel: ScreenPanel,
    pub format: PixelFormat,
    pub bytes_per_frame: usize,
    pub pages_per_frame: usize,
    pub frames: usize,
    pub packets: usize,
    pub delay_ms: u8,
}

pub fn describe(image: &ScreenImage) -> Result<ScreenPlan, ScreenError> {
    let pages_per_frame = usize::from(image.page_count()?);
    Ok(ScreenPlan {
        panel: image.panel,
        format: image.format,
        bytes_per_frame: image.panel.frame_bytes(image.format),
        pages_per_frame,
        frames: image.frames.len(),
        packets: pages_per_frame * image.frames.len(),
        delay_ms: image
            .frames
            .first()
            .map(|frame| frame.delay_ms)
            .unwrap_or(0),
    })
}

fn format_label(format: PixelFormat) -> std::borrow::Cow<'static, str> {
    match format {
        PixelFormat::Rgb565 => rust_i18n::t!("cli.screen.rgb565_0x25_2_b_pixel_big"),
        PixelFormat::Rgb888 => rust_i18n::t!("cli.screen.rgb888_0x29_3_b_pixel_channel"),
    }
}

fn print_packet(label: &str, packet: &[u8]) {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.screen.text",
            a0 = format!("{:<22}", label),
            a1 = hex(packet)
        )
    );
}

/// As duas primeiras e as duas últimas páginas, com a contagem total.
pub fn print_image_plan(
    plan: &ScreenPlan,
    packets: &[[u8; REPORT_LEN]],
) -> Result<(), ScreenError> {
    if packets.len() != plan.packets {
        return Err(ScreenError::Usage(
            rust_i18n::t!(
                "cli.screen.inconsistent_plan_pages_computed_encoded",
                a0 = plan.packets,
                a1 = packets.len()
            )
            .to_string(),
        ));
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.screen.plan_frames_pages_of_b",
            a0 = plan.frames,
            a1 = plan.packets,
            a2 = SCREEN_CHUNK_BYTES
        )
    );
    if plan.frames == 1 {
        println!("{}", rust_i18n::t!("cli.screen.delay_0_still_image"));
    } else {
        println!(
            "{}",
            rust_i18n::t!("cli.screen.delay_ms_per_frame", a0 = plan.delay_ms)
        );
    }
    let pages = plan.pages_per_frame;
    let mut shown: Vec<(usize, String)> = Vec::new();
    for index in 0..packets.len().min(2) {
        shown.push((
            index,
            rust_i18n::t!(
                "cli.screen.frame_page",
                a0 = index / pages,
                a1 = index % pages
            )
            .to_string(),
        ));
    }
    if packets.len() > 4 {
        for index in packets.len() - 2..packets.len() {
            shown.push((
                index,
                rust_i18n::t!(
                    "cli.screen.frame_page",
                    a0 = index / pages,
                    a1 = index % pages
                )
                .to_string(),
            ));
        }
    } else if packets.len() > 2 {
        for index in 2..packets.len() {
            shown.push((
                index,
                rust_i18n::t!(
                    "cli.screen.frame_page",
                    a0 = index / pages,
                    a1 = index % pages
                )
                .to_string(),
            ));
        }
    }
    for (index, label) in &shown {
        print_packet(label, &packets[*index]);
    }
    Ok(())
}

/// O mínimo do fio que o envio precisa. `Transport` implementa; os testes usam
/// um contador que não toca em HID.
pub trait PacketSink {
    fn send(&mut self, packet: &[u8; REPORT_LEN]) -> Result<(), ScreenError>;
}

pub struct HidSink {
    vid: u16,
    pid: u16,
    transport: Transport,
}

impl HidSink {
    pub fn open(vid: u16, pid: u16) -> Result<Self, ScreenError> {
        Transport::open(vid, pid)
            .map(|transport| Self {
                vid,
                pid,
                transport,
            })
            .map_err(|error| ScreenError::Hid {
                vid,
                pid,
                reason: error.to_string(),
            })
    }

    /// Uma leitura isolada, depois da escrita (o ack do `--clear`).
    pub fn recv(&self, settle_ms: u64) -> Result<[u8; REPORT_LEN], ScreenError> {
        std::thread::sleep(Duration::from_millis(settle_ms));
        self.transport.recv().map_err(|error| ScreenError::Hid {
            vid: self.vid,
            pid: self.pid,
            reason: error.to_string(),
        })
    }
}

impl PacketSink for HidSink {
    fn send(&mut self, packet: &[u8; REPORT_LEN]) -> Result<(), ScreenError> {
        self.transport
            .send(packet)
            .map_err(|error| ScreenError::Hid {
                vid: self.vid,
                pid: self.pid,
                reason: error.to_string(),
            })
    }
}

/// Envia as páginas na ordem, com `gap_ms` entre elas (nunca depois da última).
pub fn send_packets(
    sink: &mut dyn PacketSink,
    packets: &[[u8; REPORT_LEN]],
    gap_ms: u64,
) -> Result<usize, ScreenError> {
    for (index, packet) in packets.iter().enumerate() {
        sink.send(packet)?;
        if index + 1 < packets.len() && gap_ms > 0 {
            std::thread::sleep(Duration::from_millis(gap_ms));
        }
    }
    Ok(packets.len())
}

/// Hora local, sem dependência de data: `localtime_r` sobre o relógio do
/// sistema. O frame `0x28` carrega ano/mês/dia/hora/minuto/segundo de parede.
pub fn local_now() -> Result<Clock, ScreenError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| ScreenError::Hid {
            vid: 0,
            pid: 0,
            reason: rust_i18n::t!("cli.screen.system_clock_before_1970", a0 = error).to_string(),
        })?
        .as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::localtime_r(&seconds, &mut tm) };
    if ok.is_null() {
        return Err(ScreenError::Usage(
            rust_i18n::t!("cli.screen.could_not_convert_the_system_clock").to_string(),
        ));
    }
    Clock::new(
        (tm.tm_year + 1900) as u16,
        (tm.tm_mon + 1) as u8,
        tm.tm_mday as u8,
        tm.tm_hour as u8,
        tm.tm_min as u8,
        tm.tm_sec as u8,
    )
    .map_err(ScreenError::Codec)
}

fn print_write_plan(action: &Action, vid: u16, pid: u16, packet: &[u8; REPORT_LEN]) {
    println!(
        "{}",
        rust_i18n::t!("cli.screen.plan_one_write_frame", a0 = action.name())
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.screen.target_hid_64_b_feature_report",
            a0 = format!("{:04x}", vid),
            a1 = format!("{:04x}", pid)
        )
    );
    println!("{}", rust_i18n::t!("cli.screen.frame_2", a0 = hex(packet)));
    println!("{}", rust_i18n::t!("cli.screen.read_none_before_the_write"));
    println!(
        "{}",
        rust_i18n::t!(
            "cli.screen.the_frame_comes_from_the_codec",
            a0 = unverified()
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
    );
}

/// Executa o plano sem dispositivo aberto: só imprime.
fn plan_only(args: &Args) -> Result<(), ScreenError> {
    match &args.action {
        Action::Image { path, format } => {
            let image = image_from_path(path, *format)?;
            let plan = describe(&image)?;
            println!(
                "{}",
                rust_i18n::t!("cli.screen.screen_image_plan_nothing_sent")
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.panel_x",
                    a0 = plan.panel.width,
                    a1 = plan.panel.height
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.screen.format", a0 = format_label(plan.format))
            );
            println!("{}", rust_i18n::t!("cli.screen.file", a0 = path.display()));
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.frame_b_pages",
                    a0 = plan.bytes_per_frame,
                    a1 = plan.pages_per_frame
                )
            );
            let packets = image.encode()?;
            print_image_plan(&plan, &packets)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.cadence_ms_between_pages_no_read",
                    a0 = args.page_ms
                )
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.the_header_and_checksum_come_from",
                    a0 = unverified()
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
            );
            Ok(())
        }
        Action::Animation {
            dir,
            format,
            delay_ms,
        } => {
            let (image, files) = animation_from_dir(dir, *format, *delay_ms)?;
            let plan = describe(&image)?;
            println!(
                "{}",
                rust_i18n::t!("cli.screen.screen_animation_plan_nothing_sent")
            );
            println!(
                "{}",
                rust_i18n::t!("cli.screen.directory", a0 = dir.display())
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.panel_x",
                    a0 = plan.panel.width,
                    a1 = plan.panel.height
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.screen.format", a0 = format_label(plan.format))
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.frames_b_each_delay_ms",
                    a0 = plan.frames,
                    a1 = plan.bytes_per_frame,
                    a2 = plan.delay_ms
                )
            );
            for (index, path) in files.iter().enumerate() {
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.screen.frame",
                        a0 = format!("{:>2}", index),
                        a1 = path.display()
                    )
                );
            }
            let packets = image.encode()?;
            print_image_plan(&plan, &packets)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.cadence_ms_between_pages_no_read",
                    a0 = args.page_ms
                )
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.the_header_and_checksum_come_from",
                    a0 = unverified()
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
            );
            Ok(())
        }
        Action::Clock => {
            let clock = local_now()?;
            let packet = clock_packet(&clock)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.clock",
                    a0 = format!("{:04}", clock.year),
                    a1 = format!("{:02}", clock.month),
                    a2 = format!("{:02}", clock.day),
                    a3 = format!("{:02}", clock.hour),
                    a4 = format!("{:02}", clock.minute),
                    a5 = format!("{:02}", clock.second)
                )
            );
            print_write_plan(&args.action, args.vid, args.pid, &packet);
            Ok(())
        }
        Action::Clear => {
            let packet = clear_screen_packet();
            println!("{}", rust_i18n::t!("cli.screen.expected_ack_ac_aa_aa_55"));
            print_write_plan(&args.action, args.vid, args.pid, &packet);
            Ok(())
        }
        Action::Language(language) => {
            let packet = language_packet(*language);
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.language_code",
                    a0 = format!("{:?}", language),
                    a1 = language.code()
                )
            );
            print_write_plan(&args.action, args.vid, args.pid, &packet);
            Ok(())
        }
        Action::Brightness(level) => {
            let packet = brightness_packet(*level)?;
            println!("{}", rust_i18n::t!("cli.screen.brightness", a0 = level));
            print_write_plan(&args.action, args.vid, args.pid, &packet);
            Ok(())
        }
        Action::Effect(effect) => {
            let packet = effect_packet(*effect);
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.effect_raw_byte_the_vendor_publishes",
                    a0 = effect
                )
            );
            print_write_plan(&args.action, args.vid, args.pid, &packet);
            Ok(())
        }
    }
}

/// O caminho real. Toda ação aqui é escrita e já passou por `--yes`.
fn write_with_sink(args: &Args, sink: &mut dyn PacketSink) -> Result<(), ScreenError> {
    match &args.action {
        Action::Image { path, format } => {
            let image = image_from_path(path, *format)?;
            let plan = describe(&image)?;
            let packets = image.encode()?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.sending_image_x_pages_ms_between",
                    a0 = plan.panel.width,
                    a1 = plan.panel.height,
                    a2 = plan.packets,
                    a3 = args.page_ms
                )
            );
            let started = Instant::now();
            let sent = send_packets(sink, &packets, args.page_ms)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.sent_pages_in_s",
                    a0 = sent,
                    a1 = format!("{:.1}", started.elapsed().as_secs_f64())
                )
            );
            Ok(())
        }
        Action::Animation {
            dir,
            format,
            delay_ms,
        } => {
            let (image, _files) = animation_from_dir(dir, *format, *delay_ms)?;
            let plan = describe(&image)?;
            let packets = image.encode()?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.sending_animation_of_frames_pages_per",
                    a0 = plan.frames,
                    a1 = plan.pages_per_frame,
                    a2 = plan.delay_ms
                )
            );
            let started = Instant::now();
            let sent = send_packets(sink, &packets, args.page_ms)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.sent_pages_frames_in_s",
                    a0 = sent,
                    a1 = plan.frames,
                    a2 = format!("{:.1}", started.elapsed().as_secs_f64())
                )
            );
            Ok(())
        }
        Action::Clock => {
            let clock = local_now()?;
            let packet = clock_packet(&clock)?;
            sink.send(&packet)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.sent_0x28_with",
                    a0 = format!("{:02}", clock.hour),
                    a1 = format!("{:02}", clock.minute),
                    a2 = format!("{:02}", clock.second)
                )
            );
            Ok(())
        }
        Action::Clear => {
            let packet = clear_screen_packet();
            sink.send(&packet)?;
            println!("{}", rust_i18n::t!("cli.screen.sent_0xac_clear"));
            Ok(())
        }
        Action::Language(language) => {
            let packet = language_packet(*language);
            sink.send(&packet)?;
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.screen.sent_0x27_language",
                    a0 = format!("{:?}", language)
                )
            );
            Ok(())
        }
        Action::Brightness(level) => {
            let packet = brightness_packet(*level)?;
            sink.send(&packet)?;
            println!(
                "{}",
                rust_i18n::t!("cli.screen.sent_0x2e_brightness", a0 = level)
            );
            Ok(())
        }
        Action::Effect(effect) => {
            let packet = effect_packet(*effect);
            sink.send(&packet)?;
            println!(
                "{}",
                rust_i18n::t!("cli.screen.sent_0x2b_effect", a0 = effect)
            );
            Ok(())
        }
    }
}

fn run(args: &Args) -> Result<(), ScreenError> {
    // `--plan` vence `--yes`, e o plano não abre o dispositivo.
    if args.plan || !args.yes {
        return plan_only(args);
    }
    let mut sink = HidSink::open(args.vid, args.pid)?;
    if matches!(args.action, Action::Clear) {
        write_with_sink(args, &mut sink)?;
        match sink.recv(ACK_SETTLE_MS) {
            Ok(reply) => {
                ClearAck::parse(&reply).map_err(|_| ScreenError::ClearAckMismatch {
                    reply: hex(&reply[..5.min(reply.len())]),
                })?;
                println!("{}", rust_i18n::t!("cli.screen.ack_ac_aa_aa_55_55"));
                Ok(())
            }
            Err(error) => {
                println!(
                    "{}",
                    rust_i18n::t!("cli.screen.ack_no_reply_the_clear_was", a0 = error)
                );
                Ok(())
            }
        }
    } else {
        write_with_sink(args, &mut sink)
    }
}

pub fn cli(args: &[String]) -> ExitCode {
    if has(args, "--help") || has(args, "-h") {
        print!("{}", help());
        return ExitCode::SUCCESS;
    }
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            return ExitCode::from(2);
        }
    };
    match run(&parsed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um destino que não é HID: conta as páginas e guarda as primeiras.
    #[derive(Default)]
    struct CountingSink {
        sent: Vec<[u8; REPORT_LEN]>,
    }

    impl PacketSink for CountingSink {
        fn send(&mut self, packet: &[u8; REPORT_LEN]) -> Result<(), ScreenError> {
            self.sent.push(*packet);
            Ok(())
        }
    }

    fn blank_pixels(width: usize, height: usize) -> Vec<u8> {
        vec![0x11u8; width * height * 3]
    }

    fn image_320x172(format: PixelFormat) -> ScreenImage {
        let pixels = blank_pixels(320, 172);
        ScreenImage::static_image(
            ScreenPanel::KEYBOARD_320X172,
            format,
            1,
            pack(&pixels, format),
        )
        .expect("imagem válida")
    }

    #[test]
    fn a_320x172_rgb565_da_1966_paginas() {
        let image = image_320x172(PixelFormat::Rgb565);
        let plan = describe(&image).expect("plano");
        assert_eq!(plan.bytes_per_frame, 110_080);
        assert_eq!(plan.pages_per_frame, 1_966);
        assert_eq!(plan.packets, 1_966);
        let packets = image.encode().expect("encode");
        assert_eq!(packets.len(), 1_966);
        // 1965 páginas cheias + 40 bytes na última.
        assert_eq!(packets[0][6], 56);
        assert_eq!(packets[1_965][6], 40);
        for packet in [packets[0], packets[1_965]] {
            let chunk = sonix_codec::screen::decode_image_chunk(&packet).expect("cabeçalho válido");
            assert_eq!(chunk.command, 0x25);
            assert_eq!(chunk.frame_index, 0);
            assert_eq!(chunk.frame_count, 1);
            assert_eq!(chunk.delay_ms, 0);
        }
        assert_eq!(packets[1_965][4], 0xAD, "página 1965 = 0x07AD, LE");
        assert_eq!(packets[1_965][5], 0x07);
    }

    #[test]
    fn o_rgb888_usa_o_outro_opcode_e_2949_paginas() {
        let image = image_320x172(PixelFormat::Rgb888);
        let plan = describe(&image).expect("plano");
        assert_eq!(plan.bytes_per_frame, 165_120);
        assert_eq!(plan.pages_per_frame, 2_949);
        let packets = image.encode().expect("encode");
        assert_eq!(packets[0][0], 0x29);
    }

    #[test]
    fn a_animacao_numera_os_quadros_e_leva_o_delay() {
        let frame_bytes = pack(&blank_pixels(64, 64), PixelFormat::Rgb565);
        let panel = screen_panel(64, 64);
        let frames: Vec<ScreenFrame> = (0..3)
            .map(|_| ScreenFrame {
                pixels: frame_bytes.clone(),
                delay_ms: 20,
            })
            .collect();
        let image =
            ScreenImage::animation(panel, PixelFormat::Rgb565, 1, frames).expect("animação");
        let plan = describe(&image).expect("plano");
        assert_eq!(plan.frames, 3);
        assert_eq!(plan.pages_per_frame, 64 * 64 * 2 / 56 + 1);
        let packets = image.encode().expect("encode");
        assert_eq!(packets.len(), plan.packets);
        let first = sonix_codec::screen::decode_image_chunk(&packets[0]).expect("página");
        assert_eq!(
            (first.frame_index, first.frame_count, first.delay_ms),
            (0, 3, 20)
        );
        let last =
            sonix_codec::screen::decode_image_chunk(packets.last().unwrap()).expect("página");
        assert_eq!(last.frame_index, 2);
        assert_eq!(last.delay_ms, 20);
    }

    #[test]
    fn tamanho_fora_do_contrato_e_recusado_sem_tocar_em_hid() {
        assert!(matches!(
            panel_for(300, 200),
            Err(ScreenError::PanelSize { .. })
        ));
        let message = panel_for(500, 500).unwrap_err().to_string();
        assert!(message.contains("320x172"), "{message}");
        assert!(message.contains("nada foi enviado"), "{message}");
        // E um buffer com o número errado de pixels também é recusado pelo codec.
        let wrong = ScreenImage::static_image(
            ScreenPanel::KEYBOARD_320X172,
            PixelFormat::Rgb565,
            1,
            vec![0u8; 100],
        );
        assert!(wrong.is_err());
    }

    #[test]
    fn o_plano_nao_envia_nada() {
        let args = Args {
            vid: 0x0c45,
            pid: 0x8009,
            action: Action::Clock,
            page_ms: PAGE_GAP_MS,
            plan: true,
            yes: true,
        };
        assert!(run(&args).is_ok());
        // O mesmo argumento com --yes sairia pelo HID; o plano nunca chega lá.
        let mut sink = CountingSink::default();
        assert!(send_packets(&mut sink, &[], PAGE_GAP_MS).is_ok());
        assert!(sink.sent.is_empty());
    }

    #[test]
    fn a_imagem_de_teste_e_enviada_em_todas_as_paginas() {
        let image = image_320x172(PixelFormat::Rgb565);
        let packets = image.encode().expect("encode");
        let mut sink = CountingSink::default();
        let sent = send_packets(&mut sink, &packets, 0).expect("envio");
        assert_eq!(sent, 1_966);
        assert_eq!(sink.sent.len(), 1_966);
        assert_eq!(sink.sent[0], packets[0]);
        assert_eq!(sink.sent[1_965], packets[1_965]);
    }

    #[test]
    fn os_comandos_simples_montam_um_frame_com_checksum() {
        let brightness = brightness_packet(80).expect("brilho");
        assert_eq!(&brightness[..2], &[0x2E, 80]);
        assert_eq!(
            brightness[7],
            sonix_codec::screen::checksum(&brightness[..7])
        );

        let language = language_packet(ScreenLanguage::English);
        assert_eq!(&language[..2], &[0x27, 1]);
        assert_eq!(
            sonix_codec::screen::decode_language_packet(&language).expect("idioma"),
            ScreenLanguage::English
        );

        let effect = effect_packet(9);
        assert_eq!(&effect[..2], &[0x2B, 9]);

        let clear = clear_screen_packet();
        assert_eq!(clear[0], 0xAC);

        let clock = Clock::new(2026, 12, 2, 9, 41, 7).expect("relógio");
        let packet = clock_packet(&clock).expect("frame");
        assert_eq!(
            sonix_codec::screen::decode_clock_packet(&packet).expect("volta"),
            clock
        );
    }

    #[test]
    fn o_parse_recusa_duas_acoes_e_delay_zero() {
        let two = vec![
            "0c45".into(),
            "8009".into(),
            "--clock".into(),
            "--clear".into(),
        ];
        assert!(parse(&two).is_err());

        let no_delay = vec![
            "0c45".into(),
            "8009".into(),
            "--animation".into(),
            "/tmp/x".into(),
        ];
        assert!(parse(&no_delay).is_err());

        let zero = vec![
            "0c45".into(),
            "8009".into(),
            "--animation".into(),
            "/tmp/x".into(),
            "--delay-ms".into(),
            "0".into(),
        ];
        assert!(matches!(
            parse(&zero),
            Err(ScreenError::DelayOutOfRange { delay: 0 })
        ));

        let brightness = vec![
            "0c45".into(),
            "8009".into(),
            "--brightness".into(),
            "101".into(),
        ];
        assert!(parse(&brightness).is_err());
    }

    #[test]
    fn rgb565_e_big_endian() {
        // vermelho puro = F800, branco = FFFF, e o byte alto vai primeiro.
        let red = pack_rgb565(&[0xFF, 0x00, 0x00]);
        assert_eq!(red, vec![0xF8, 0x00]);
        let white = pack_rgb565(&[0xFF, 0xFF, 0xFF]);
        assert_eq!(white, vec![0xFF, 0xFF]);
        let green = pack_rgb565(&[0x00, 0xFF, 0x00]);
        assert_eq!(green, vec![0x07, 0xE0]);
    }

    /// Um painel de teste com a geometria pedida, sem estar nos presets.
    fn screen_panel(width: u16, height: u16) -> ScreenPanel {
        ScreenPanel::new(width, height, 50, 5).expect("painel")
    }

    #[test]
    fn a_ordem_dos_quadros_e_natural() {
        let mut names = vec!["frame10.png", "frame2.png", "frame1.png"];
        names.sort_by(|left, right| natural_cmp(left, right));
        assert_eq!(names, vec!["frame1.png", "frame2.png", "frame10.png"]);
        // Zero à esquerda não engana: 001 < 010 < 100.
        let mut padded = vec!["100.png", "010.png", "001.png"];
        padded.sort_by(|left, right| natural_cmp(left, right));
        assert_eq!(padded, vec!["001.png", "010.png", "100.png"]);
    }

    #[test]
    fn o_parse_aceita_imagem_animacao_e_comando_simples() {
        let image = vec![
            "0c45".into(),
            "8009".into(),
            "--image".into(),
            "/tmp/x.png".into(),
            "--format".into(),
            "rgb888".into(),
            "--page-ms".into(),
            "9".into(),
            "--plan".into(),
        ];
        let parsed = parse(&image).expect("imagem");
        assert_eq!(parsed.page_ms, 9);
        assert!(parsed.plan);
        assert!(!parsed.yes);
        match parsed.action {
            Action::Image { path, format } => {
                assert_eq!(path, PathBuf::from("/tmp/x.png"));
                assert_eq!(format, PixelFormat::Rgb888);
            }
            other => panic!("esperava imagem, veio {other:?}"),
        }

        let animation = vec![
            "0c45".into(),
            "8009".into(),
            "--animation".into(),
            "/tmp/frames".into(),
            "--delay-ms".into(),
            "40".into(),
        ];
        match parse(&animation).expect("animação").action {
            Action::Animation { delay_ms, .. } => assert_eq!(delay_ms, 40),
            other => panic!("esperava animação, veio {other:?}"),
        }

        let simple = vec![
            "0c45".into(),
            "8009".into(),
            "--brightness".into(),
            "60".into(),
            "--yes".into(),
        ];
        let parsed = parse(&simple).expect("brilho");
        assert_eq!(parsed.action, Action::Brightness(60));
        assert!(parsed.yes);
    }
}
