//! 2.4 GHz single-packet protocol: order `05` (lighting) and `09` (macro).
//!
//! This is a **third** framing, not the family-A `AA` frame and not the
//! family-B `04` control packet: the receiver gets one self-contained output
//! message per order, with no `04 18` / `04 02` / `04 F0` handshake.
//!
//! ## The layout both sources agree on
//!
//! ```text
//! byte 0      report ID 0x00
//! byte 1      order        0x05 lighting / 0x09 macro
//! byte 2      length       0x10 (16) lighting / 0x1C (28) or the last chunk
//! byte 3      chunk index  0-based; lighting is always chunk 0
//! byte 4..    body
//! ```
//!
//! Sources: `parsiya/f108-pro ai-docs/hid-protocol.md:399-419` (wireless
//! lighting table: offsets 4 mode, 5–7 RGB, 12 colourful, 13 brightness,
//! 14 speed, 15 direction, 18–19 trailer), `ai-docs/macro-protocol.md:165-188`
//! (28-byte chunks, byte 1 = `0x09`, byte 2 = size, byte 3 = index, bytes
//! 4–31 = 28 data bytes, 2 ms between chunks) and
//! `gha-projects/ak820-mac docs/receptor-24g.md:29-40` (`[orden] [longitud]
//! [n.º de trozo] [hasta 28 bytes] [suma]`, 32-byte output messages on the
//! `0C45:FDFD` receiver, sum at byte 31).
//!
//! ## Lighting body
//!
//! Sixteen bytes, with the field order the wireless table publishes
//! (`parsiya/f108-pro ai-docs/hid-protocol.md:405-420`): `0` effect, `1..4`
//! R,G,B, `4..8` and `12..14` zero, `8` rainbow, `9` brightness 0–5, `10` speed
//! 0–5, `11` direction, `14..16` `AA 55`.
//!
//! `gha-projects/ak820-mac docs/receptor-24g.md:36-37` describes the same body
//! as "un trozo de 16 bytes = los 16 primeros bytes del paquete por cable", and
//! the wired family-A packet has `driverSetting = 0xFF` at body byte 4
//! (`docs/PROTOCOL.md:126`). That is the one byte where the two descriptions
//! differ: the wireless table calls absolute 8–11 "reserved 0x00". This encoder
//! follows the explicit per-byte wireless table (zero) and leaves the wired
//! `0xFF` out; the divergence is named here instead of being presented as
//! agreement.
//!
//! ## The one place the sources contradict, and how it is handled
//!
//! Two receiver framings exist and the length is a **receiver parameter**, not
//! a family constant (`re/analysis/upstream/REPORT.md` (4)):
//!
//! * **64 bytes** (`0C45:F108`): same layout, bytes 20–63 zero, **no**
//!   documented sum (`hid-protocol.md:399-419`; `macro-protocol.md:165-188`).
//!   Body capacity 60 bytes, enough for the 28-byte macro chunk.
//! * **32 bytes** (`0C45:FDFD`): sum in byte 31 = sum of bytes 0..31, mod 256
//!   (`receptor-24g.md:38-39`). That leaves 27 body bytes, which cannot hold
//!   the 28-byte macro chunk the same document claims (21 chunks: 20 × 28 +
//!   16). The two statements are arithmetically incompatible, so the clear
//!   part is implemented and the ambiguous part refused:
//!   [`encode_macro`] refuses a 28-byte chunk on [`Receiver::R32`] with
//!   [`Error::Wireless`] instead of inventing a 27-byte chunk.
//!
//! Nothing here was guessed: a lighting body of 16 bytes fits both receivers,
//! and the macro layout closes only in the 64-byte one.

use crate::error::{Error, Result};
use crate::frame::Trailer;
use crate::lighting::{LedMode, LedParam, WEB_LED_PAYLOAD_LEN};

/// Report ID the receiver expects before the order byte.
///
/// `ai-docs/hid-protocol.md:401` — offset 0, "(unused) 0x00";
/// `docs/receptor-24g.md:33` — "con el report id `00` delante".
pub const REPORT_ID: u8 = 0x00;

/// Order byte for lighting (`docs/receptor-24g.md:9,36`;
/// `ai-docs/hid-protocol.md:402` — "command 0x05 0x10").
pub const ORDER_LIGHTING: u8 = 0x05;

/// Order byte for macros (`docs/receptor-24g.md:11`;
/// `ai-docs/macro-protocol.md:174` — "Byte 1: 0x09").
pub const ORDER_MACRO: u8 = 0x09;

/// Declared length of the lighting body (`ai-docs/hid-protocol.md:402`).
pub const LIGHTING_LEN: u8 = 0x10;

/// Bytes per macro chunk (`ai-docs/macro-protocol.md:174` — "0x1C").
pub const MACRO_CHUNK: usize = 0x1C;

/// Bytes before the body: report ID, order, length, chunk index.
pub const HEADER_LEN: usize = 4;

/// One of the two documented receivers, which decides frame length and whether
/// the last byte is a checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Receiver {
    /// AK820 Pro `0C45:FDFD`: 32-byte message, sum at byte 31
    /// (`docs/receptor-24g.md:38-39`).
    R32,
    /// F108 Pro `0C45:F108`: 64-byte message, no documented sum
    /// (`ai-docs/hid-protocol.md:419`; `ai-docs/macro-protocol.md:180`).
    R64,
}

impl Receiver {
    /// Frame length in bytes, report ID included.
    pub const fn frame_len(self) -> usize {
        match self {
            Receiver::R32 => 32,
            Receiver::R64 => 64,
        }
    }

    /// Whether the last byte carries the sum of the preceding bytes.
    pub const fn has_sum(self) -> bool {
        match self {
            Receiver::R32 => true,
            Receiver::R64 => false,
        }
    }

    /// Body capacity: frame minus header, minus the sum byte when present.
    pub const fn body_capacity(self) -> usize {
        self.frame_len() - HEADER_LEN - if self.has_sum() { 1 } else { 0 }
    }

    /// Recover the receiver from a frame length.
    pub fn from_frame_len(len: usize) -> Result<Self> {
        match len {
            32 => Ok(Receiver::R32),
            64 => Ok(Receiver::R64),
            _ => Err(Error::Wireless("frame is neither 32 nor 64 bytes")),
        }
    }
}

/// One decoded receiver packet: header plus a borrowed body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet<'a> {
    /// Byte 1: `0x05` or `0x09`.
    pub order: u8,
    /// Byte 2: declared body length.
    pub len: u8,
    /// Byte 3: 0-based chunk index.
    pub chunk: u8,
    /// Bytes 4..4+len.
    pub body: &'a [u8],
    /// Which receiver framing the frame matched.
    pub receiver: Receiver,
}

/// Sum of bytes 0..31, mod 256, as the 32-byte receiver expects in byte 31
/// (`docs/receptor-24g.md:38-39`).
pub fn checksum(frame: &[u8]) -> u8 {
    frame
        .iter()
        .take(31)
        .fold(0u8, |acc, b| acc.wrapping_add(*b))
}

/// Build one receiver message.
///
/// Frame layout from `ai-docs/hid-protocol.md:399-419` and
/// `docs/receptor-24g.md:29-40`; the sum, when the receiver has one, is
/// `sum(bytes 0..31) mod 256` written at byte 31.
pub fn encode_packet(
    receiver: Receiver,
    order: u8,
    chunk: u8,
    body: &[u8],
) -> Result<Vec<u8>> {
    if body.len() > receiver.body_capacity() {
        return Err(Error::Wireless("body does not fit the receiver frame"));
    }
    let mut out = vec![0u8; receiver.frame_len()];
    out[0] = REPORT_ID;
    out[1] = order;
    out[2] = body.len() as u8;
    out[3] = chunk;
    out[HEADER_LEN..HEADER_LEN + body.len()].copy_from_slice(body);
    if receiver.has_sum() {
        let sum = checksum(&out);
        let last = receiver.frame_len() - 1;
        out[last] = sum;
    }
    Ok(out)
}

/// Encode the 16-byte lighting body into one receiver message.
///
/// Field order and reserved bytes: `parsiya/f108-pro
/// ai-docs/hid-protocol.md:405-420` (absolute 4 mode, 5–7 RGB, 8–11 reserved,
/// 12 colourful, 13 brightness, 14 speed, 15 direction, 16–17 reserved, 18–19
/// trailer). The trailer is `AA 55` in wire order (`0x55AA` as a little-endian
/// `u16`, same source), matching the wired packet's bytes 14–15.
///
/// Both receivers accept the body: 4 + 16 = 20 bytes, well inside the 32-byte
/// frame's 27-byte body window.
pub fn encode_lighting(param: &LedParam, receiver: Receiver) -> Result<Vec<u8>> {
    param.validate()?;
    let mut body = [0u8; WEB_LED_PAYLOAD_LEN];
    if param.mode != LedMode::Off {
        body[0] = param.mode.as_u8();
        body[1..4].copy_from_slice(&param.rgb.as_array());
        body[8] = u8::from(param.color_mode != 0);
        body[9] = param.brightness;
        body[10] = param.speed;
        body[11] = param.direction as u8;
    }
    // mode 0 leaves RGB/colourful/brightness/speed/direction zero
    // (`ai-docs/hid-protocol.md:422-423`).
    Trailer::Aa55.write_at(&mut body, 14)?;
    encode_packet(receiver, ORDER_LIGHTING, 0, &body)
}

/// Decode one lighting message back into [`LedParam`].
///
/// Validates the receiver length and, on the 32-byte receiver, the byte-31
/// sum (`docs/receptor-24g.md:38-39`) before reading the body with
/// [`LedParam::decode_web`] (`ai-docs/hid-protocol.md:399-419`).
pub fn decode_lighting(frame: &[u8]) -> Result<LedParam> {
    let packet = decode_packet(frame)?;
    if packet.order != ORDER_LIGHTING {
        return Err(Error::Wireless("not a lighting order (0x05)"));
    }
    if packet.len != LIGHTING_LEN || packet.chunk != 0 {
        return Err(Error::Wireless("lighting is one 16-byte chunk 0"));
    }
    LedParam::decode_web(packet.body)
}

/// Split a macro buffer into 28-byte chunks and frame each one.
///
/// The buffer is chunked exactly as given: the trailer order is **not**
/// appended here because the sources disagree — `ai-docs/macro-protocol.md:187`
/// writes `0x55 0xAA` and `docs/receptor-24g.md:40` writes `AA 55`. The caller
/// supplies the terminated buffer, so neither order is claimed.
///
/// A 28-byte chunk needs a 60-byte body window; the 32-byte receiver only has
/// 27, so it is refused with [`Error::Wireless`] (see the module docs).
pub fn encode_macro(receiver: Receiver, data: &[u8]) -> Result<Vec<Vec<u8>>> {
    if data.is_empty() {
        return Ok(vec![encode_packet(receiver, ORDER_MACRO, 0, &[])?]);
    }
    if receiver.body_capacity() < MACRO_CHUNK && data.len() > receiver.body_capacity() {
        return Err(Error::Wireless(
            "32-byte receiver: 28-byte macro chunk and byte-31 sum cannot both fit",
        ));
    }
    data.chunks(MACRO_CHUNK)
        .enumerate()
        .map(|(index, chunk)| encode_packet(receiver, ORDER_MACRO, index as u8, chunk))
        .collect()
}

/// Decode one macro chunk, returning the declared body bytes.
///
/// `ai-docs/macro-protocol.md:173-180` — byte 1 `0x09`, byte 2 chunk size,
/// byte 3 chunk index, bytes 4–31 the data.
pub fn decode_macro_packet(frame: &[u8]) -> Result<Vec<u8>> {
    let packet = decode_packet(frame)?;
    if packet.order != ORDER_MACRO {
        return Err(Error::Wireless("not a macro order (0x09)"));
    }
    Ok(packet.body.to_vec())
}

/// Parse and validate the common header, verifying the 32-byte checksum.
///
/// Framing and checksum: `gha-projects/ak820-mac docs/receptor-24g.md:29-40`.
pub fn decode_packet(frame: &[u8]) -> Result<Packet<'_>> {
    let receiver = Receiver::from_frame_len(frame.len())?;
    if frame[0] != REPORT_ID {
        return Err(Error::Wireless("report ID is not 0x00"));
    }
    if receiver.has_sum() {
        let expected = checksum(frame);
        let found = frame[receiver.frame_len() - 1];
        if found != expected {
            return Err(Error::WirelessChecksum { expected, found });
        }
    }
    let len = usize::from(frame[2]);
    if len > receiver.body_capacity() {
        return Err(Error::Wireless("declared length exceeds the receiver body"));
    }
    Ok(Packet {
        order: frame[1],
        len: frame[2],
        chunk: frame[3],
        body: &frame[HEADER_LEN..HEADER_LEN + len],
        receiver,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::{Direction, LedMode, Rgb};

    fn static_cyan() -> LedParam {
        LedParam {
            mode: LedMode::Static,
            rgb: Rgb::new(0x11, 0x22, 0x33),
            brightness: 5,
            speed: 3,
            direction: Direction::Left,
            ..LedParam::default()
        }
    }

    #[test]
    fn lighting_body_follows_the_wireless_table() {
        let param = static_cyan();
        let frame = encode_lighting(&param, Receiver::R64).unwrap();
        #[rustfmt::skip]
        let body: [u8; 16] = [
            0x01, 0x11, 0x22, 0x33, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x05, 0x03, 0x00, 0x00, 0x00, 0xAA, 0x55,
        ];
        assert_eq!(frame[0..4], [0x00, 0x05, 0x10, 0x00]);
        assert_eq!(&frame[4..20], &body);
        assert_eq!(frame[20..], [0u8; 44]);
    }

    #[test]
    fn off_leaves_the_colour_fields_zero() {
        let param = LedParam {
            mode: LedMode::Off,
            ..static_cyan()
        };
        let frame = encode_lighting(&param, Receiver::R64).unwrap();
        assert_eq!(
            &frame[4..20],
            &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xAA, 0x55]
        );
    }

    #[test]
    fn r32_lighting_gets_the_byte_31_sum() {
        let frame = encode_lighting(&static_cyan(), Receiver::R32).unwrap();
        assert_eq!(frame.len(), 32);
        assert_eq!(frame[31], checksum(&frame));
        assert_eq!(&frame[20..31], &[0u8; 11]);
    }

    #[test]
    fn lighting_round_trips_on_both_receivers() {
        let param = static_cyan();
        for receiver in [Receiver::R32, Receiver::R64] {
            let frame = encode_lighting(&param, receiver).unwrap();
            assert_eq!(decode_lighting(&frame).unwrap(), param);
        }
    }

    #[test]
    fn r32_macro_chunk_is_refused_not_truncated() {
        let data = [0x04u8; MACRO_CHUNK];
        assert!(matches!(
            encode_macro(Receiver::R32, &data),
            Err(Error::Wireless(_))
        ));
        assert_eq!(Receiver::R32.body_capacity(), 27);
    }

    #[test]
    fn r64_macro_splits_into_28_byte_chunks() {
        let data = [0x04u8; 30];
        let frames = encode_macro(Receiver::R64, &data).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0][0..4], [0x00, 0x09, 0x1C, 0x00]);
        assert_eq!(&frames[0][4..32], &[0x04u8; 28]);
        assert_eq!(frames[1][0..4], [0x00, 0x09, 0x02, 0x01]);
        assert_eq!(&frames[1][4..6], &[0x04, 0x04]);
        assert_eq!(&frames[1][6..], &[0u8; 58]);
    }

    #[test]
    fn macro_round_trips_per_chunk() {
        let data = [0x04u8; 30];
        for frame in encode_macro(Receiver::R64, &data).unwrap() {
            assert!(!decode_macro_packet(&frame).unwrap().is_empty());
        }
    }

    #[test]
    fn wrong_checksum_and_wrong_length_are_typed_errors() {
        let mut frame = encode_lighting(&static_cyan(), Receiver::R32).unwrap();
        frame[31] ^= 0xFF;
        assert!(matches!(
            decode_lighting(&frame),
            Err(Error::WirelessChecksum { .. })
        ));
        assert!(matches!(
            decode_lighting(&[0u8; 33]),
            Err(Error::Wireless(_))
        ));
    }
}
