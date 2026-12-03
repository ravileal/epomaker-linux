//! The screen **read** requests (`0xA5`/`0xA9`) and the two version reads
//! (`0xAD`/`0xAE`).
//!
//! All four are `GET`s the vendor sends as an ordinary 64-byte Bit7 frame. Two
//! of them have a reply this crate can decode honestly; two do not, and the
//! module says so instead of inventing a layout.
//!
//! # `GETTFTLCDDATA` / `GET_SCREEN_24BITDATA`
//!
//! The request is fully specified (`1ce4de03.js@8026`, `a44a7b2b.js@12566`):
//!
//! ```text
//! byte 0  opcode (0xA5 = 16-bit, 0xA9 = 24-bit)
//! byte 1  currentFrame
//! byte 2  frameNum (total frames)
//! byte 3  frameDelay
//! byte 4  data length, bits 0..7
//! byte 5  data length, bits 8..15
//! byte 6  0
//! byte 7  checksum (0xFF - sum 0..=6)
//! byte 8  left   & 0xFF      byte 12  left   >> 8
//! byte 9  top    & 0xFF      byte 13  top    >> 8
//! byte 10 right  & 0xFF      byte 14  right  >> 8
//! byte 11 bottom & 0xFF      byte 15  bottom >> 8
//! byte 16 data length, bits 16..23
//! byte 17 data length, bits 24..31
//! byte 18 channel (the vendor's `i ?? 0`)
//! ```
//!
//! The firmware answers with a one-byte ack (`r[1] === 1`); the vendor retries
//! up to ten times, 100 ms apart, while it sees `0` or no answer. **The payload
//! of that answer is not in the bundle** — the vendor never decodes it here, it
//! hands the raw buffer to the image component. So this module decodes only the
//! ack ([`decode_ack`]) and stops there; a decoder for pixels would be an
//! invention.
//!
//! # `GETOLED_VERSION` / `GETMLED_VERSION`
//!
//! * `0xAD` (`1ce4de03.js@5060`): `LE16` at 1..3 = OLED version, `LE16` at
//!   3..5 = flash version; zero means "unknown", which the vendor maps to
//!   `undefined` rather than to version 0.
//! * `0xAE` (`1ce4de03.js@4825`): `LE16` at 1..3, same zero rule.
//!
//! Both are bare one-byte requests. The yc500 declarations are the same opcodes
//! and the same offsets (`a44a7b2b.js@9132`, `@9415`), so the builder is shared
//! and only the opcode accessor goes through [`Family`].

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::Report;
use crate::opcodes::Family;
use crate::read::{build, Framing};

/// Which panel format a read request asks for.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScreenKind {
    /// `0xA5`, two bytes per pixel (RGB565).
    Rgb565,
    /// `0xA9`, three bytes per pixel.
    Rgb888,
}

impl ScreenKind {
    pub fn opcode(self, family: Family) -> u8 {
        match self {
            ScreenKind::Rgb565 => family.screen_read_16(),
            ScreenKind::Rgb888 => family.screen_read_24(),
        }
    }

    pub fn bytes_per_pixel(self) -> u32 {
        match self {
            ScreenKind::Rgb565 => 2,
            ScreenKind::Rgb888 => 3,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ScreenKind::Rgb565 => "16",
            ScreenKind::Rgb888 => "24",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "16" | "rgb565" | "565" => Some(ScreenKind::Rgb565),
            "24" | "rgb888" | "888" => Some(ScreenKind::Rgb888),
            _ => None,
        }
    }
}

/// The fields of one screen read request, in the vendor's own units.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenRequest {
    /// `currentFrame`, byte 1.
    pub frame: u8,
    /// `frameNum` — how many frames the animation has, byte 2.
    pub total: u8,
    /// `frameDelay`, byte 3.
    pub delay_ms: u8,
    /// `data.length`, the byte count of the frame, split across 4..6 and 16..18.
    pub data_len: u32,
    /// `[left, top, right, bottom]`, each `u16`, low byte first and high byte at
    /// 12..16.
    pub rect: [u16; 4],
    /// The vendor's `i ?? 0`; 0 is the only value seen in the bundle.
    pub channel: u8,
}

impl ScreenRequest {
    /// A request for a whole frame of `width × height` pixels.
    pub fn full_frame(kind: ScreenKind, width: u16, height: u16) -> Self {
        let pixels = u32::from(width) * u32::from(height);
        Self {
            frame: 0,
            total: 1,
            delay_ms: 0,
            data_len: pixels * kind.bytes_per_pixel(),
            rect: [0, 0, width.saturating_sub(1), height.saturating_sub(1)],
            channel: 0,
        }
    }
}

/// Build one `GETTFTLCDDATA` / `GET_SCREEN_24BITDATA` request.
pub fn encode_read(
    family: Family,
    kind: ScreenKind,
    request: &ScreenRequest,
) -> Result<Report, Error> {
    let len = request.data_len;
    let [left, top, right, bottom] = request.rect;
    // Bytes 1..6, then the checksum at 7, then the ten geometry bytes at 8.
    let head = [
        request.frame,
        request.total,
        request.delay_ms,
        (len & 0xFF) as u8,
        ((len >> 8) & 0xFF) as u8,
        0,
    ];
    let tail = [
        (left & 0xFF) as u8,
        (top & 0xFF) as u8,
        (right & 0xFF) as u8,
        (bottom & 0xFF) as u8,
        (left >> 8) as u8,
        (top >> 8) as u8,
        (right >> 8) as u8,
        (bottom >> 8) as u8,
        ((len >> 16) & 0xFF) as u8,
        ((len >> 24) & 0xFF) as u8,
        request.channel,
    ];
    let mut report = crate::frame::frame_with(kind.opcode(family), &head);
    crate::frame::place_payload(&mut report, 8, &tail)?;
    Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
}

/// The firmware's ack: byte 1 is `1` when the frame is ready
/// (`return r !== void 0 && r[1] === 1`).
///
/// `frame` is the echoed opcode, which is the same byte the request carried; the
/// caller passes it because the retry loop must also recognise its own echo.
pub fn decode_ack(reply: &[u8], opcode: u8) -> Result<bool, Error> {
    let (_, base) = crate::read::classify_echo(reply, opcode)?;
    Ok(crate::read::field(reply, base, 1)?[0] == 1)
}

/// `0xAD` reply: the two versions, either of which may be absent.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OledVersion {
    /// `LE16` at 1..3; `None` when the board answered zero, which the vendor
    /// reads as "no version".
    pub oled: Option<u16>,
    /// `LE16` at 3..5, same zero rule.
    pub flash: Option<u16>,
}

/// `GETOLED_VERSION` (`0xAD`), bare request.
pub fn encode_oled_version(family: Family) -> Result<Report, Error> {
    build(family.oled_version(), &[], Framing::Classic)
}

/// `GETMLED_VERSION` (`0xAE`), bare request.
pub fn encode_mled_version(family: Family) -> Result<Report, Error> {
    build(family.mled_version(), &[], Framing::Classic)
}

/// `0xAD` reply.
pub fn decode_oled_version(reply: &[u8]) -> Result<OledVersion, Error> {
    let (_, base) = crate::read::classify_echo(reply, 0xAD)?;
    let f = crate::read::field(reply, base, 4)?;
    let word = |i: usize| u16::from_le_bytes([f[i], f[i + 1]]);
    let oled = word(0);
    let flash = word(2);
    Ok(OledVersion {
        oled: (oled != 0).then_some(oled),
        flash: (flash != 0).then_some(flash),
    })
}

/// `0xAE` reply: one `LE16`, zero meaning "no version".
pub fn decode_mled_version(reply: &[u8]) -> Result<Option<u16>, Error> {
    let (_, base) = crate::read::classify_echo(reply, 0xAE)?;
    let f = crate::read::field(reply, base, 2)?;
    let word = u16::from_le_bytes([f[0], f[1]]);
    Ok((word != 0).then_some(word))
}
