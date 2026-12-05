//! Vendor screen / OLED command set (opcodes `0x22`, `0x25`, `0x27`, `0x28`,
//! `0x29`, `0x2B`, `0x2E`, `0xAC`, `0xAD`).
//!
//! This is the *other* screen path from [`crate::lcd`]. `lcd.rs` models the
//! keyboard firmware's TFT upload (`0xFF68` interrupt pages, `04 72` slot
//! header). The bytes below are the app's screen-control service, sent over
//! the same 64-byte feature report as the rest of the vendor protocol:
//! command at byte 0, `sum_complement` checksum at byte 7, payload at 8..64.
//!
//! Evidence, all from the vendor artifacts in `re/`:
//!
//! | behaviour | artifact |
//! |---|---|
//! | checksum at byte 7 over bytes 0..=6 | `re/vendor/bundle.pretty.js:38522-38530` (`buildPacket`, `sum_complement`); `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:1` (`___encodeCmd`, `a[7]=255-(sum&255)`) |
//! | image chunk header + 56-byte payload | `re/analysis/js/c1ce4de03.js:279-293`; `re/vendor/bundle.pretty.js:43515,43525-43528,43589-43595` |
//! | RGB565 big-endian pixels | `re/vendor/bundle.pretty.js:43494-43495` |
//! | static vs animation delay byte | `re/vendor/bundle.pretty.js:43443-43447,43524` |
//! | clock | `re/vendor/bundle.pretty.js:43346-43356`; `re/analysis/js/c1ce4de03.js:294-313` |
//! | clear screen + ack | `re/vendor/bundle.pretty.js:43386-43398`; `re/analysis/js/c1ce4de03.js:330-335` |
//! | language | `re/vendor/bundle.pretty.js:43277,43283-43291,70166-70177` |
//! | brightness | `re/vendor/bundle.pretty.js:43321-43328`; limits `:70159-70163` |
//! | effect | `re/vendor/bundle.pretty.js:43701-43704,43734-43737` |
//! | version reply | `re/vendor/bundle.pretty.js:43658-43671,41600-41627`; `re/analysis/js/c1ce4de03.js:153-160` |
//! | system info `0x22` | `re/analysis/js/c1ce4de03.js:315-327` |
//!
//! The panel geometry is *configuration*, not a protocol constant: the codec
//! takes a [`ScreenPanel`] and refuses pixels that do not match it exactly.
//! Presets carry the geometry the vendor configs publish (see the constants).
//!
//! What the artifacts do not establish, and this module therefore does not
//! invent: the destination layer on a write (the app validates `layerIndex`
//! against 1..=5 but the `0x25` header only carries frame/page fields — the
//! layer byte lives in the `0xA5` partial-update frame, which is not modelled
//! here), and the `0x2B` effect value vocabulary. Language and brightness read
//! back through `0xA7`/`0xAE` (`readScreenByte`) as the vendor app does; the
//! requests are built from the vendor call, not confirmed on a board.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::feature_settings::Clock;
use crate::frame::PACKET_LEN;

/// Screen system-info panel (`SET_OLEDOPTION`).
pub const CMD_SET_OLED_OPTION: u8 = 0x22;

/// TFT/LCD image chunk, RGB565 payload (`SET_TFTLCDDATA`).
pub const CMD_SET_TFTLCD_DATA: u8 = 0x25;

/// Screen language (`SET_OLEDLANGUAGE`).
pub const CMD_SET_OLED_LANGUAGE: u8 = 0x27;

/// Screen clock (`SET_OLEDCLOCK`).
pub const CMD_SET_OLED_CLOCK: u8 = 0x28;

/// TFT/LCD image chunk, 24-bit RGB payload (`SET_SCREEN_24BITDATA`).
pub const CMD_SET_SCREEN_24BIT_DATA: u8 = 0x29;

/// Screen effect (`SET_OLEDEFFECT`).
pub const CMD_SET_OLED_EFFECT: u8 = 0x2B;

/// Screen brightness.
pub const CMD_SET_SCREEN_BRIGHTNESS: u8 = 0x2E;

/// Effect read-back (`GET_OLEDEFFECT`), reply command.
pub const CMD_GET_OLED_EFFECT: u8 = 0xAB;

/// Language read (`GET_OLEDLANGUAGE`). The vendor's `readScreenByte(167)`:
/// `re/vendor/index-DOA6YhL7.js` (`getScreenLanguage`), gated by
/// `supportsLanguageReadback` for the model.
pub const CMD_GET_OLED_LANGUAGE: u8 = 0xA7;

/// Brightness read (`GET_SCREENBRIGHTNESS`). The vendor's `readScreenByte(174)`
/// (`re/vendor/index-DOA6YhL7.js`, `getScreenBrightness`), gated by
/// `brightness.supportsReadback`; the reply is 0..=100.
pub const CMD_GET_SCREEN_BRIGHTNESS: u8 = 0xAE;

/// Clear-screen trigger. The vendor enum names both 44 and 172; the bytes the
/// app actually sends are 172 (`GET_FLASHCHIPERASE` in the screen service).
pub const CMD_FLASH_CHIP_ERASE: u8 = 0xAC;

/// Screen firmware version read (`GET_OLED_VERSION`).
pub const CMD_GET_OLED_VERSION: u8 = 0xAD;

/// Bytes of pixel data one chunk carries (64-byte report minus 8-byte header).
///
/// `re/analysis/js/c1ce4de03.js:280,285` and
/// `re/vendor/bundle.pretty.js:43515,43525-43528`.
pub const SCREEN_CHUNK_BYTES: usize = 56;

/// Index of the checksum byte.
pub const SCREEN_CHECKSUM_INDEX: usize = 7;

/// First payload byte inside the 64-byte report.
pub const SCREEN_PAYLOAD_START: usize = 8;

/// Highest brightness level the vendor configs publish (`:70159-70163`).
pub const MAX_BRIGHTNESS: u8 = 100;

/// `sum_complement` checksum: `0xFF - (sum(bytes) & 0xFF)`.
///
/// `re/vendor/bundle.pretty.js:38528-38530` (`~sum & 255`) and
/// `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:1`
/// (`a[7]=255-(n&255)` with `n` covering bytes 0..=6).
pub fn checksum(bytes: &[u8]) -> u8 {
    let sum: u32 = bytes.iter().map(|b| u32::from(*b)).sum();
    0xFFu8.wrapping_sub((sum & 0xFF) as u8)
}

/// Pad a header to the 64-byte report and seal byte 7.
fn sealed(mut packet: [u8; PACKET_LEN]) -> [u8; PACKET_LEN] {
    packet[SCREEN_CHECKSUM_INDEX] = checksum(&packet[..SCREEN_CHECKSUM_INDEX]);
    packet
}

/// A screen size plus the limits the vendor config attaches to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenPanel {
    /// Panel width in pixels.
    pub width: u16,
    /// Panel height in pixels.
    pub height: u16,
    /// Largest animation the flash layout accepts.
    pub max_frames: u16,
    /// Number of image layers (1-based indices).
    pub layers: u8,
}

impl ScreenPanel {
    /// Epomaker HIT Screen: 320 × 172, 27 frames, 5 layers.
    ///
    /// `re/vendor/bundle.pretty.js:70143,70149-70154` (`productName: "Epomaker
    /// HIT Screen"`, `oledWidth: 320`, `oledHeight: 172`, `oledLayerCount: 5`,
    /// `oledMaxFrames: 27`).
    pub const HIT_320X172: Self = Self {
        width: 320,
        height: 172,
        max_frames: 27,
        layers: 5,
    };

    /// Keyboard-attached screen defaults: 320 × 172, 50 frames, 5 layers.
    ///
    /// `re/vendor/bundle.pretty.js:68126-68130`. Per-model overrides in the
    /// same file change only the geometry (394 × 142 at `:68178`, 240 × 240 at
    /// `:68186` and `:68327`); the frame/layer limits stay the class defaults.
    pub const KEYBOARD_320X172: Self = Self {
        width: 320,
        height: 172,
        max_frames: 50,
        layers: 5,
    };

    /// Keyboard-attached 240 × 240 screen (frame/layer limits inherited from
    /// the class defaults, `re/vendor/bundle.pretty.js:68128-68130`; geometry
    /// from `:68186,68327`).
    pub const KEYBOARD_240X240: Self = Self {
        width: 240,
        height: 240,
        max_frames: 50,
        layers: 5,
    };

    /// Geometry published for one model but not the limits.
    pub const KEYBOARD_394X142: Self = Self {
        width: 394,
        height: 142,
        max_frames: 50,
        layers: 5,
    };

    /// 320 × 170, 250 frames, 1 layer (`re/vendor/index-DOA6YhL7.js:73`;
    /// `bundle.pretty.js:70340` class).
    pub const PANEL_320X170: Self = Self {
        width: 320,
        height: 170,
        max_frames: 250,
        layers: 1,
    };

    /// 160 × 96, 250 frames, 1 layer (`re/vendor/index-DOA6YhL7.js:73`).
    pub const PANEL_160X96: Self = Self {
        width: 160,
        height: 96,
        max_frames: 250,
        layers: 1,
    };

    /// 96 × 160 (rotated 90° model), 80 frames, 1 layer
    /// (`re/vendor/index-DOA6YhL7.js:73`).
    pub const PANEL_96X160: Self = Self {
        width: 96,
        height: 160,
        max_frames: 80,
        layers: 1,
    };

    /// 240 × 135 LCD class: 40 frames, 3 layers, delay 20..=1000 ms and **no**
    /// per-frame delay (`re/vendor/index-DOA6YhL7.js:81`).
    pub const PANEL_240X135: Self = Self {
        width: 240,
        height: 135,
        max_frames: 40,
        layers: 3,
    };

    /// 240 × 136 LCD class: same limits as [`Self::PANEL_240X135`].
    pub const PANEL_240X136: Self = Self {
        width: 240,
        height: 136,
        max_frames: 40,
        layers: 3,
    };

    /// 320 × 240 LCD class: same limits as [`Self::PANEL_240X135`].
    pub const PANEL_320X240: Self = Self {
        width: 320,
        height: 240,
        max_frames: 40,
        layers: 3,
    };

    /// Validate a custom panel.
    pub fn new(width: u16, height: u16, max_frames: u16, layers: u8) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::ScreenContract(
                "screen panel width and height must be non-zero".to_string(),
            ));
        }
        if !(1..=255).contains(&max_frames) {
            return Err(Error::OutOfRange {
                field: "screen max frames",
                value: u32::from(max_frames),
                max: 255,
            });
        }
        if layers == 0 {
            return Err(Error::ScreenContract(
                "screen layer count must be at least 1".to_string(),
            ));
        }
        Ok(Self {
            width,
            height,
            max_frames,
            layers,
        })
    }

    /// Bytes one whole frame occupies in the given format.
    pub fn frame_bytes(self, format: PixelFormat) -> usize {
        usize::from(self.width) * usize::from(self.height) * format.bytes_per_pixel()
    }
}

/// Pixel encoding used by the `0x25` chunk header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PixelFormat {
    /// `SET_TFTLCDDATA` (0x25): 2 bytes per pixel, RGB565 **big-endian**.
    ///
    /// `re/vendor/bundle.pretty.js:43494-43495` pushes `p >> 8` before
    /// `p & 255`.
    Rgb565,
    /// `SET_SCREEN_24BITDATA` (0x29): 3 bytes per pixel, passed through
    /// unchanged (`re/analysis/js/c1ce4de03.js:282`). Channel order is not
    /// established by the artifact.
    Rgb888,
}

impl PixelFormat {
    /// Bytes per pixel.
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            PixelFormat::Rgb565 => 2,
            PixelFormat::Rgb888 => 3,
        }
    }

    /// Command byte that opens every chunk of this format.
    pub const fn command(self) -> u8 {
        match self {
            PixelFormat::Rgb565 => CMD_SET_TFTLCD_DATA,
            PixelFormat::Rgb888 => CMD_SET_SCREEN_24BIT_DATA,
        }
    }
}

/// One frame of a screen image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenFrame {
    /// `width * height * bytes_per_pixel`, row-major.
    pub pixels: Vec<u8>,
    /// Display time in milliseconds. Must be `0` for a static image and
    /// `1..=255` for every frame of an animation.
    pub delay_ms: u8,
}

/// A static image or an animation, ready to be cut into `0x25`/`0x29` chunks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenImage {
    /// Panel the pixels must match.
    pub panel: ScreenPanel,
    /// Pixel encoding.
    pub format: PixelFormat,
    /// Destination layer, 1-based.
    pub layer: u8,
    /// Frames in playback order.
    pub frames: Vec<ScreenFrame>,
}

impl ScreenImage {
    /// Build a single-frame image. The vendor sends delay `0` for static
    /// images (`re/vendor/bundle.pretty.js:43524`).
    pub fn static_image(
        panel: ScreenPanel,
        format: PixelFormat,
        layer: u8,
        pixels: Vec<u8>,
    ) -> Result<Self> {
        let image = Self {
            panel,
            format,
            layer,
            frames: vec![ScreenFrame {
                pixels,
                delay_ms: 0,
            }],
        };
        image.validate()?;
        Ok(image)
    }

    /// Build an animation. At least two frames are required; a one-frame
    /// animation is a static image and must be built with
    /// [`ScreenImage::static_image`].
    pub fn animation(
        panel: ScreenPanel,
        format: PixelFormat,
        layer: u8,
        frames: Vec<ScreenFrame>,
    ) -> Result<Self> {
        let image = Self {
            panel,
            format,
            layer,
            frames,
        };
        image.validate()?;
        Ok(image)
    }

    /// Pages one frame is cut into (`ceil(bytes / 56)`).
    pub fn page_count(&self) -> Result<u16> {
        let bytes = self.panel.frame_bytes(self.format);
        let pages = bytes.div_ceil(SCREEN_CHUNK_BYTES);
        if pages > usize::from(u16::MAX) {
            return Err(Error::OutOfRange {
                field: "screen page count",
                value: pages as u32,
                max: u32::from(u16::MAX),
            });
        }
        Ok(pages as u16)
    }

    /// Check every field against the contract.
    pub fn validate(&self) -> Result<()> {
        if self.layer < 1 || self.layer > self.panel.layers {
            return Err(Error::OutOfRange {
                field: "screen layer",
                value: u32::from(self.layer),
                max: u32::from(self.panel.layers),
            });
        }
        if self.frames.is_empty() {
            return Err(Error::ScreenContract(
                "screen image has no frames".to_string(),
            ));
        }
        if self.frames.len() > usize::from(self.panel.max_frames) {
            return Err(Error::OutOfRange {
                field: "screen frame count",
                value: self.frames.len() as u32,
                max: u32::from(self.panel.max_frames),
            });
        }
        let expected = self.panel.frame_bytes(self.format);
        for (index, frame) in self.frames.iter().enumerate() {
            if frame.pixels.len() != expected {
                return Err(Error::OutOfRange {
                    field: "screen frame pixel bytes",
                    value: frame.pixels.len() as u32,
                    max: expected as u32,
                });
            }
            if self.frames.len() == 1 {
                if frame.delay_ms != 0 {
                    return Err(Error::ScreenContract(
                        "a single-frame image must carry delay 0".to_string(),
                    ));
                }
            } else if frame.delay_ms == 0 {
                return Err(Error::ScreenContract(format!(
                    "frame {index} of an animation has delay 0; the vendor minimum is 1"
                )));
            }
        }
        self.page_count()?;
        Ok(())
    }

    /// Encode the whole image: one 64-byte packet per 56-byte page, per frame.
    ///
    /// Header (`re/analysis/js/c1ce4de03.js:282,287`):
    ///
    /// ```text
    /// 0 command (0x25 RGB565 / 0x29 RGB888)
    /// 1 frame index (0-based)
    /// 2 frame count
    /// 3 delay in ms (0 for a static image)
    /// 4..6 page index, little-endian u16
    /// 6 payload length of this page (56 except the last)
    /// 7 checksum over bytes 0..=6
    /// 8..64 up to 56 payload bytes, zero-padded
    /// ```
    pub fn encode(&self) -> Result<Vec<[u8; PACKET_LEN]>> {
        self.validate()?;
        let frame_count = self.frames.len() as u8;
        let pages = self.page_count()?;
        let mut out = Vec::with_capacity(self.frames.len() * usize::from(pages));
        for (frame_index, frame) in self.frames.iter().enumerate() {
            for page in 0..usize::from(pages) {
                let start = page * SCREEN_CHUNK_BYTES;
                let end = (start + SCREEN_CHUNK_BYTES).min(frame.pixels.len());
                let chunk = &frame.pixels[start..end];
                let mut packet = [0u8; PACKET_LEN];
                packet[0] = self.format.command();
                packet[1] = frame_index as u8;
                packet[2] = frame_count;
                packet[3] = frame.delay_ms;
                packet[4] = (page & 0xFF) as u8;
                packet[5] = (page >> 8) as u8;
                packet[6] = chunk.len() as u8;
                packet[SCREEN_PAYLOAD_START..SCREEN_PAYLOAD_START + chunk.len()]
                    .copy_from_slice(chunk);
                out.push(sealed(packet));
            }
        }
        Ok(out)
    }
}

/// A decoded `0x25`/`0x29` chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageChunk {
    /// Command byte: `0x25` or `0x29`.
    pub command: u8,
    /// Frame index, 0-based.
    pub frame_index: u8,
    /// Frames in the image.
    pub frame_count: u8,
    /// Delay in milliseconds (0 for a static image).
    pub delay_ms: u8,
    /// Page index inside the frame.
    pub page_index: u16,
    /// Bytes carried by this page (`1..=56`).
    pub payload_len: u8,
    /// The payload bytes, unpadded.
    pub pixels: Vec<u8>,
}

impl ImageChunk {
    /// Pixel format implied by the command byte.
    pub fn format(&self) -> Option<PixelFormat> {
        match self.command {
            CMD_SET_TFTLCD_DATA => Some(PixelFormat::Rgb565),
            CMD_SET_SCREEN_24BIT_DATA => Some(PixelFormat::Rgb888),
            _ => None,
        }
    }
}

/// Decode and validate one image chunk, including its checksum.
pub fn decode_image_chunk(report: &[u8]) -> Result<ImageChunk> {
    if report.len() < PACKET_LEN {
        return Err(Error::ShortBuffer {
            needed: PACKET_LEN,
            got: report.len(),
        });
    }
    let expected = checksum(&report[..SCREEN_CHECKSUM_INDEX]);
    let found = report[SCREEN_CHECKSUM_INDEX];
    if expected != found {
        return Err(Error::ScreenChecksum { expected, found });
    }
    let command = report[0];
    if command != CMD_SET_TFTLCD_DATA && command != CMD_SET_SCREEN_24BIT_DATA {
        return Err(Error::ScreenContract(format!(
            "not an image chunk command: 0x{command:02X}"
        )));
    }
    let frame_index = report[1];
    let frame_count = report[2];
    let delay_ms = report[3];
    let page_index = u16::from_le_bytes([report[4], report[5]]);
    let payload_len = report[6];
    if frame_count == 0 {
        return Err(Error::ScreenContract(
            "image chunk declares zero frames".to_string(),
        ));
    }
    if frame_index >= frame_count {
        return Err(Error::ScreenContract(format!(
            "frame index {frame_index} outside 0..{frame_count}"
        )));
    }
    if payload_len == 0 || usize::from(payload_len) > SCREEN_CHUNK_BYTES {
        return Err(Error::ScreenContract(format!(
            "page payload length {payload_len} outside 1..={SCREEN_CHUNK_BYTES}"
        )));
    }
    if frame_count == 1 && delay_ms != 0 {
        return Err(Error::ScreenContract(
            "a single-frame image must carry delay 0".to_string(),
        ));
    }
    if frame_count > 1 && delay_ms == 0 {
        return Err(Error::ScreenContract(
            "an animation frame must carry delay >= 1".to_string(),
        ));
    }
    let carried = usize::from(payload_len);
    let payload_end = SCREEN_PAYLOAD_START + carried;
    if report[payload_end..].iter().any(|b| *b != 0) {
        return Err(Error::ScreenContract(
            "image chunk padding after the payload is not zero".to_string(),
        ));
    }
    Ok(ImageChunk {
        command,
        frame_index,
        frame_count,
        delay_ms,
        page_index,
        payload_len,
        pixels: report[SCREEN_PAYLOAD_START..payload_end].to_vec(),
    })
}

/// Screen language, as the vendor enum numbers it.
///
/// `re/vendor/bundle.pretty.js:43277` (`CHINESE=0, ENGLISH=1, JAPANESE=2`) and
/// the HIT option list at `:70166-70177`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScreenLanguage {
    /// Chinese.
    Chinese = 0,
    /// English.
    English = 1,
    /// Japanese.
    Japanese = 2,
}

impl ScreenLanguage {
    /// Wire code.
    pub const fn code(self) -> u8 {
        match self {
            ScreenLanguage::Chinese => 0,
            ScreenLanguage::English => 1,
            ScreenLanguage::Japanese => 2,
        }
    }

    /// Parse a wire code.
    pub fn from_code(code: u8) -> Result<Self> {
        match code {
            0 => Ok(ScreenLanguage::Chinese),
            1 => Ok(ScreenLanguage::English),
            2 => Ok(ScreenLanguage::Japanese),
            other => Err(Error::OutOfRange {
                field: "screen language code",
                value: u32::from(other),
                max: 2,
            }),
        }
    }
}

/// `0x27 <code>` — `re/vendor/bundle.pretty.js:43291`.
pub fn language_packet(language: ScreenLanguage) -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = CMD_SET_OLED_LANGUAGE;
    packet[1] = language.code();
    sealed(packet)
}

/// Decode a `0x27` packet back to the language.
pub fn decode_language_packet(report: &[u8]) -> Result<ScreenLanguage> {
    if report.len() < PACKET_LEN {
        return Err(Error::ShortBuffer {
            needed: PACKET_LEN,
            got: report.len(),
        });
    }
    if report[0] != CMD_SET_OLED_LANGUAGE {
        return Err(Error::ScreenContract(format!(
            "not a language packet: 0x{:02X}",
            report[0]
        )));
    }
    let expected = checksum(&report[..SCREEN_CHECKSUM_INDEX]);
    if expected != report[SCREEN_CHECKSUM_INDEX] {
        return Err(Error::ScreenChecksum {
            expected,
            found: report[SCREEN_CHECKSUM_INDEX],
        });
    }
    ScreenLanguage::from_code(report[1])
}

/// `0x2E <level>` — brightness `0..=100`, step 1.
///
/// `re/vendor/bundle.pretty.js:43328` builds `[46, e, 0…]`; the accepted range
/// comes from `:70159-70163`.
pub fn brightness_packet(level: u8) -> Result<[u8; PACKET_LEN]> {
    if level > MAX_BRIGHTNESS {
        return Err(Error::OutOfRange {
            field: "screen brightness",
            value: u32::from(level),
            max: u32::from(MAX_BRIGHTNESS),
        });
    }
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = CMD_SET_SCREEN_BRIGHTNESS;
    packet[1] = level;
    Ok(sealed(packet))
}

/// `0x2B <effect>` — `re/vendor/bundle.pretty.js:43704`.
///
/// The artifact passes the value through without a table, so this is a raw
/// byte, not an invented enum.
pub fn effect_packet(effect: u8) -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = CMD_SET_OLED_EFFECT;
    packet[1] = effect;
    sealed(packet)
}

/// `0xAB` — effect read-back request, `re/vendor/bundle.pretty.js:43737`.
pub fn effect_query_packet() -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = CMD_GET_OLED_EFFECT;
    sealed(packet)
}

/// `0xA7` — language read request.
///
/// The vendor sends `[0xA7, 0, 0, 0, 0, 0, 0]` and takes byte 1 of the reply as
/// the language code (`re/vendor/index-DOA6YhL7.js`, `readScreenByte(167)` →
/// `getScreenLanguage`). A model without `supportsLanguageReadback` never calls
/// it, so the caller must gate the request on the catalogue flag.
pub fn language_query_packet() -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = CMD_GET_OLED_LANGUAGE;
    sealed(packet)
}

/// `0xAE` — brightness read request; byte 1 of the reply is 0..=100
/// (`readScreenByte(174)` → `getScreenBrightness`).
pub fn brightness_query_packet() -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = CMD_GET_SCREEN_BRIGHTNESS;
    sealed(packet)
}

/// Byte 1 of a read reply, after the vendor's own validity checks: the reply
/// must be a full report, must echo the opcode, and must not be the request
/// played back byte for byte (`readScreenByte` rejects `i.every((e,t)=>e===n[t])`).
pub fn decode_screen_reply(report: &[u8], request: &[u8; PACKET_LEN]) -> Result<u8> {
    if report.len() < PACKET_LEN {
        return Err(Error::ShortBuffer {
            needed: PACKET_LEN,
            got: report.len(),
        });
    }
    let command = request[0];
    if report[0] != command {
        return Err(Error::ScreenContract(format!(
            "reply is not for 0x{command:02X}: 0x{:02X}",
            report[0]
        )));
    }
    if report[..PACKET_LEN] == request[..] {
        return Err(Error::ScreenContract(format!(
            "0x{command:02X} came back as its own request (echo); the panel did not answer"
        )));
    }
    Ok(report[1])
}

/// Decode a language read reply.
pub fn decode_language_reply(report: &[u8], request: &[u8; PACKET_LEN]) -> Result<ScreenLanguage> {
    ScreenLanguage::from_code(decode_screen_reply(report, request)?)
}

/// Decode a brightness read reply; `0..=MAX_BRIGHTNESS`.
pub fn decode_brightness_reply(report: &[u8], request: &[u8; PACKET_LEN]) -> Result<u8> {
    let level = decode_screen_reply(report, request)?;
    if level > MAX_BRIGHTNESS {
        return Err(Error::OutOfRange {
            field: "screen brightness reply",
            value: u32::from(level),
            max: u32::from(MAX_BRIGHTNESS),
        });
    }
    Ok(level)
}

/// `0xAC` — clear-screen trigger, `re/vendor/bundle.pretty.js:43389`.
pub fn clear_screen_packet() -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = CMD_FLASH_CHIP_ERASE;
    sealed(packet)
}

/// Positive clear-screen acknowledgement: `AC AA AA 55 55`.
///
/// `re/vendor/bundle.pretty.js:43398` and
/// `re/analysis/js/c1ce4de03.js:334` compare exactly these five bytes.
pub struct ClearAck;

impl ClearAck {
    /// Validate a 64-byte reply.
    pub fn parse(reply: &[u8]) -> Result<()> {
        if reply.len() < 5 {
            return Err(Error::ShortBuffer {
                needed: 5,
                got: reply.len(),
            });
        }
        let expected = [CMD_FLASH_CHIP_ERASE, 0xAA, 0xAA, 0x55, 0x55];
        if reply[..5] != expected {
            return Err(Error::BadAck(format!(
                "clear-screen reply {:02X?} does not match AC AA AA 55 55",
                &reply[..5]
            )));
        }
        Ok(())
    }
}

/// `0x28 <yHi> <yLo> <month> <day> <hour> <minute> <second>`.
///
/// `re/vendor/bundle.pretty.js:43355-43356` pushes the year high byte first
/// (`year >> 8`, `year & 255`) at offsets 8–9; the remaining fields follow at
/// 10–14. This is **not** the family-B keyboard clock (`04 28` +
/// `00 01 5A YY …`, [`crate::feature_settings::clock_data_packet`]).
pub fn clock_packet(clock: &Clock) -> Result<[u8; PACKET_LEN]> {
    clock.validate()?;
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = CMD_SET_OLED_CLOCK;
    packet[8] = (clock.year >> 8) as u8;
    packet[9] = (clock.year & 0xFF) as u8;
    packet[10] = clock.month;
    packet[11] = clock.day;
    packet[12] = clock.hour;
    packet[13] = clock.minute;
    packet[14] = clock.second;
    Ok(sealed(packet))
}

/// Decode a `0x28` screen clock packet.
pub fn decode_clock_packet(report: &[u8]) -> Result<Clock> {
    if report.len() < PACKET_LEN {
        return Err(Error::ShortBuffer {
            needed: PACKET_LEN,
            got: report.len(),
        });
    }
    if report[0] != CMD_SET_OLED_CLOCK {
        return Err(Error::ScreenContract(format!(
            "not a screen clock packet: 0x{:02X}",
            report[0]
        )));
    }
    let expected = checksum(&report[..SCREEN_CHECKSUM_INDEX]);
    if expected != report[SCREEN_CHECKSUM_INDEX] {
        return Err(Error::ScreenChecksum {
            expected,
            found: report[SCREEN_CHECKSUM_INDEX],
        });
    }
    let year = u16::from(report[8]) << 8 | u16::from(report[9]);
    Clock::new(
        year, report[10], report[11], report[12], report[13], report[14],
    )
}

/// The system-info panel payload (`0x22`, fields at 8..=21).
///
/// `re/analysis/js/c1ce4de03.js:316-326`: four rounded GiB values as LE u16,
/// CPU usage and temperature as single bytes, then network up/down as LE u16.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemInfo {
    /// Free disk space, GiB.
    pub disk_available_gb: u16,
    /// Total disk space, GiB.
    pub disk_total_gb: u16,
    /// Used memory, GiB.
    pub mem_used_gb: u16,
    /// Total memory, GiB.
    pub mem_total_gb: u16,
    /// CPU usage, percent.
    pub cpu_usage_percent: u8,
    /// CPU temperature, degrees Celsius.
    pub cpu_temperature_c: u8,
    /// Network transmitted, GiB.
    pub net_up_gb: u16,
    /// Network received, GiB.
    pub net_down_gb: u16,
}

impl SystemInfo {
    /// Build the 64-byte `0x22` packet.
    pub fn encode(&self) -> [u8; PACKET_LEN] {
        let mut packet = [0u8; PACKET_LEN];
        packet[0] = CMD_SET_OLED_OPTION;
        packet[8..10].copy_from_slice(&self.disk_available_gb.to_le_bytes());
        packet[10..12].copy_from_slice(&self.disk_total_gb.to_le_bytes());
        packet[12..14].copy_from_slice(&self.mem_used_gb.to_le_bytes());
        packet[14..16].copy_from_slice(&self.mem_total_gb.to_le_bytes());
        packet[16] = self.cpu_usage_percent;
        packet[17] = self.cpu_temperature_c;
        packet[18..20].copy_from_slice(&self.net_up_gb.to_le_bytes());
        packet[20..22].copy_from_slice(&self.net_down_gb.to_le_bytes());
        sealed(packet)
    }

    /// Decode a `0x22` packet, verifying command and checksum.
    pub fn decode(report: &[u8]) -> Result<Self> {
        if report.len() < PACKET_LEN {
            return Err(Error::ShortBuffer {
                needed: PACKET_LEN,
                got: report.len(),
            });
        }
        if report[0] != CMD_SET_OLED_OPTION {
            return Err(Error::ScreenContract(format!(
                "not a system-info packet: 0x{:02X}",
                report[0]
            )));
        }
        let expected = checksum(&report[..SCREEN_CHECKSUM_INDEX]);
        if expected != report[SCREEN_CHECKSUM_INDEX] {
            return Err(Error::ScreenChecksum {
                expected,
                found: report[SCREEN_CHECKSUM_INDEX],
            });
        }
        Ok(Self {
            disk_available_gb: u16::from_le_bytes([report[8], report[9]]),
            disk_total_gb: u16::from_le_bytes([report[10], report[11]]),
            mem_used_gb: u16::from_le_bytes([report[12], report[13]]),
            mem_total_gb: u16::from_le_bytes([report[14], report[15]]),
            cpu_usage_percent: report[16],
            cpu_temperature_c: report[17],
            net_up_gb: u16::from_le_bytes([report[18], report[19]]),
            net_down_gb: u16::from_le_bytes([report[20], report[21]]),
        })
    }
}

/// Round a byte count to the nearest GiB, saturating at `u16::MAX`.
///
/// The vendor divides by `1024^3` and calls `Math.round`
/// (`re/analysis/js/c1ce4de03.js:317-324`); this is the same half-up rounding
/// in integers.
pub fn gb_from_bytes(bytes: u64) -> u16 {
    let gib = (u128::from(bytes) + (1u128 << 29)) >> 30;
    gib.min(u128::from(u16::MAX)) as u16
}

/// A decoded `0xAD` screen version reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenVersion {
    /// Screen firmware version (LE u16 at 1–2).
    pub screen: u16,
    /// Flash version (LE u16 at 3–4), zero when absent.
    pub flash: u16,
    /// Byte 5 equals 1 when an external flash is present.
    pub external_flash: bool,
    /// Product number (LE u32 at 8–11), 3918 for the HIT screen.
    pub product_number: u32,
    /// Mode byte 12.
    pub mode: u8,
    /// ASCII model string at 13–25, zero-trimmed.
    pub model: String,
}

/// Decode a `0xAD` version reply.
///
/// Layout from `re/vendor/bundle.pretty.js:41614-41627`; the two-u16 form also
/// appears at `re/analysis/js/c1ce4de03.js:153-160`, and the product-number
/// check at `re/vendor/bundle.pretty.js:43663-43665`.
pub fn decode_version(report: &[u8]) -> Result<ScreenVersion> {
    if report.len() < 26 {
        return Err(Error::ShortBuffer {
            needed: 26,
            got: report.len(),
        });
    }
    if report[0] != CMD_GET_OLED_VERSION {
        return Err(Error::ScreenContract(format!(
            "not a screen version reply: 0x{:02X}",
            report[0]
        )));
    }
    let model_bytes: Vec<u8> = report[13..26]
        .iter()
        .copied()
        .take_while(|b| *b != 0)
        .collect();
    let model = String::from_utf8(model_bytes)
        .map_err(|_| Error::ScreenContract("screen model is not valid UTF-8".to_string()))?;
    Ok(ScreenVersion {
        screen: u16::from_le_bytes([report[1], report[2]]),
        flash: u16::from_le_bytes([report[3], report[4]]),
        external_flash: report[5] == 1,
        product_number: u32::from_le_bytes([report[8], report[9], report[10], report[11]]),
        mode: report[12],
        model,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_is_the_complement_of_the_header_sum() {
        assert_eq!(checksum(&[0x27, 0x01, 0, 0, 0, 0, 0]), 0xD7);
        assert_eq!(checksum(&[0x28, 0, 0, 0, 0, 0, 0]), 0xD7);
        assert_eq!(checksum(&[0xAC, 0, 0, 0, 0, 0, 0]), 0x53);
        assert_eq!(checksum(&[0x2E, 80, 0, 0, 0, 0, 0]), 0x81);
        // A full 255 sum wraps to 0 instead of underflowing.
        assert_eq!(checksum(&[0xFF, 0, 0, 0, 0, 0, 0]), 0x00);
    }

    #[test]
    fn panel_presets_publish_the_vendor_geometry() {
        assert_eq!(
            ScreenPanel::HIT_320X172.frame_bytes(PixelFormat::Rgb565),
            110_080
        );
        assert_eq!(
            ScreenPanel::KEYBOARD_240X240.frame_bytes(PixelFormat::Rgb565),
            115_200
        );
        assert_eq!(
            ScreenPanel::KEYBOARD_394X142.frame_bytes(PixelFormat::Rgb565),
            111_896
        );
        assert!(ScreenPanel::new(0, 172, 27, 5).is_err());
        assert!(ScreenPanel::new(320, 172, 0, 5).is_err());
        assert!(ScreenPanel::new(320, 172, 27, 0).is_err());
    }

    #[test]
    fn the_published_panels_carry_their_own_frame_and_layer_limits() {
        for (panel, frames, layers) in [
            (ScreenPanel::PANEL_320X170, 250, 1),
            (ScreenPanel::PANEL_160X96, 250, 1),
            (ScreenPanel::PANEL_96X160, 80, 1),
            (ScreenPanel::PANEL_240X135, 40, 3),
            (ScreenPanel::PANEL_240X136, 40, 3),
            (ScreenPanel::PANEL_320X240, 40, 3),
            (ScreenPanel::KEYBOARD_320X172, 50, 5),
            (ScreenPanel::HIT_320X172, 27, 5),
        ] {
            assert_eq!(panel.max_frames, frames, "{}x{}", panel.width, panel.height);
            assert_eq!(panel.layers, layers, "{}x{}", panel.width, panel.height);
        }
    }

    #[test]
    fn the_read_requests_are_the_vendor_read_screen_byte_frames() {
        let language = language_query_packet();
        assert_eq!(language[0], 0xA7);
        assert_eq!(language[1..7], [0; 6]);
        assert_eq!(language[7], checksum(&language[..7]));
        let brightness = brightness_query_packet();
        assert_eq!(brightness[0], 0xAE);
        assert_eq!(brightness[7], checksum(&brightness[..7]));
    }

    #[test]
    fn a_read_reply_needs_its_opcode_a_value_and_is_not_the_request_echoed() {
        let request = language_query_packet();
        let mut report = [0u8; PACKET_LEN];
        report[0] = 0xA7;
        report[1] = 2;
        assert_eq!(
            decode_language_reply(&report, &request).unwrap(),
            ScreenLanguage::Japanese
        );
        report[1] = 3;
        assert!(decode_language_reply(&report, &request).is_err());

        let brightness_request = brightness_query_packet();
        let mut brightness = [0u8; PACKET_LEN];
        brightness[0] = 0xAE;
        brightness[1] = 60;
        assert_eq!(
            decode_brightness_reply(&brightness, &brightness_request).unwrap(),
            60
        );
        brightness[1] = 101;
        assert!(decode_brightness_reply(&brightness, &brightness_request).is_err());

        // The request played back byte for byte is a refusal, not a value.
        assert!(decode_language_reply(&request, &request).is_err());
        // Wrong opcode.
        let mut wrong = [0u8; PACKET_LEN];
        wrong[0] = 0xAE;
        wrong[1] = 1;
        assert!(decode_language_reply(&wrong, &request).is_err());
    }
}
