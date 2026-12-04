//! The per-key GIF animation: `SET_USERGIF` (`0x12` gen2 / `0x19` yc500) and
//! the yc500-only start frame `0x18`.
//!
//! The command is the per-key colour buffer of [`crate::userpic`] sent once per
//! animation frame: the vendor builds `ceil(matrix.length / 4) * 3` bytes —
//! one RGB triple per matrix slot — writes the per-key colours into it, and
//! ships it as 56-byte pages at offset 8.
//!
//! | | gen2 | yc500 |
//! |---|---|---|
//! | page header | `[0x12, currentFrame, page, 1, frameNum, delayLo, delayHi]` | `[0x19, page, currentFrame, frameNum, delay]` |
//! | page count | **fixed 7** (`for (let r = 0; r < 7; r++)`) | `ceil(len / 56)` |
//! | delay width | `u16` LE at 5..7 | one byte at 4 |
//! | start frame | same opcode with byte 3 = 0 | `[0x18]` |
//! | source | `1ce4de03.js@36602` | `a44a7b2b.js@11957` |
//!
//! Two consequences the API makes explicit:
//!
//! * On gen2 the page loop is hard-coded: seven pages are always sent, the last
//!   ones zero-padded, whether or not the colour buffer fills them. That is the
//!   vendor's behaviour and this module reproduces it byte for byte.
//! * On yc500 the page count comes from the data, so a short buffer sends fewer
//!   pages — and a zero-length buffer sends none.
//!
//! # The size limit
//!
//! The buffer is the per-slot colour picture, three bytes per matrix slot. The
//! matrices this crate models are 128 slots ([`crate::userpic::USERPIC_SLOTS_YC500`],
//! `512 / 4` in [`crate::keymap`]), so the ceiling is `128 * 3 = 384` bytes for
//! both families. Anything longer is refused with
//! [`Error::ColourBuffer`] rather than truncated: the firmware would happily
//! stage a 7th gen2 page of the extra bytes and commit a picture whose tail
//! belongs to no key.
//!
//! Nothing here is a capture: no board in this repository has ever received a
//! GIF frame. The bytes are the vendor's own arrays.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{frame_with, place_payload, seal, ChecksumSlot, Report, REPORT_LEN};
use crate::keymap::BULK_OFFSET;
use crate::opcodes::Family;
use crate::read::{build, Framing};

/// Payload bytes per page: 64-byte report minus the 8-byte header.
pub const GIF_PAGE_PAYLOAD: usize = REPORT_LEN - BULK_OFFSET;
/// Colour bytes a GIF buffer holds: 128 matrix slots × 3.
pub const GIF_MAX_BYTES: usize = 128 * 3;
/// Pages the gen2 loop always sends (`i < 7`).
pub const GEN2_GIF_PAGES: u8 = 7;
/// yc500 delay is one byte, so the ceiling is 255 ms.
pub const YC500_GIF_DELAY_MAX: u16 = u8::MAX as u16;
/// Fewest frames an animation may carry: the vendor's own generator refuses a
/// GIF with one frame ("生成动画至少需要两帧", `dist/js/0ef7facd.js:28`).
pub const MIN_FRAMES: u8 = 2;
/// Frame delay the vendor's input saturates at, both families
/// (`t<0?t=0:t>255&&(t=255)`, `dist/js/8c1f1a77.js:1`).
pub const MAX_FRAME_DELAY_MS: u16 = u8::MAX as u16;

/// One animation frame: where it sits in the sequence and how long it shows.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GifFrame {
    /// `currentFrame` — which frame of the animation this page belongs to.
    pub current_frame: u8,
    /// `frameNum` — how many frames the animation has.
    pub frame_num: u8,
    /// `frameDelay` in milliseconds. gen2 carries it as `u16`, yc500 as `u8`.
    pub delay_ms: u16,
}

/// `SET_USERGIFSTART`.
///
/// yc500 sends the bare `[0x18]` frame (`a44a7b2b.js@11834`). gen2 has no
/// separate start frame: it sends `SET_USERGIF` with byte 3 = 0
/// (`1ce4de03.js@36438`), which this function builds for that family so the
/// caller does not have to know the difference.
pub fn encode_start(family: Family) -> Result<Report, Error> {
    match family {
        Family::Yc500 => build(0x18, &[], Framing::Classic),
        Family::Gen2 => build(family.user_gif_set(), &[0, 0, 0], Framing::Classic),
    }
}

/// One `SET_USERGIF` page with an explicit payload slice.
///
/// `payload` may be at most [`GIF_PAGE_PAYLOAD`] bytes; it is padded to the full
/// page with zeros, exactly as the vendor's `concat(new Array(56 - len).fill(0))`.
pub fn encode_page(
    family: Family,
    frame: &GifFrame,
    page: u8,
    payload: &[u8],
) -> Result<Report, Error> {
    if payload.len() > GIF_PAGE_PAYLOAD {
        return Err(Error::Payload(payload.len()));
    }
    if frame.frame_num < MIN_FRAMES {
        return Err(Error::FrameCount {
            got: frame.frame_num,
            min: MIN_FRAMES,
        });
    }
    if frame.delay_ms > MAX_FRAME_DELAY_MS {
        return Err(Error::Range {
            what: "GIF frame delay (ms)",
            value: frame.delay_ms,
            max: MAX_FRAME_DELAY_MS,
        });
    }
    match family {
        Family::Gen2 => {
            let fields = [
                frame.current_frame,
                page,
                1,
                frame.frame_num,
                (frame.delay_ms & 0xFF) as u8,
                (frame.delay_ms >> 8) as u8,
            ];
            let mut report = frame_with(family.user_gif_set(), &fields);
            place_payload(&mut report, BULK_OFFSET, payload)?;
            Ok(seal(report, ChecksumSlot::Byte7))
        }
        Family::Yc500 => {
            if frame.delay_ms > YC500_GIF_DELAY_MAX {
                return Err(Error::Range {
                    what: "yc500 GIF frame delay (ms)",
                    value: frame.delay_ms,
                    max: YC500_GIF_DELAY_MAX,
                });
            }
            let fields = [
                page,
                frame.current_frame,
                frame.frame_num,
                frame.delay_ms as u8,
            ];
            let mut report = frame_with(family.user_gif_set(), &fields);
            place_payload(&mut report, BULK_OFFSET, payload)?;
            Ok(seal(report, ChecksumSlot::Byte7))
        }
    }
}

/// The whole animation frame as page reports.
///
/// * `0` bytes: gen2 still emits its seven blank pages (the vendor's loop is
///   unconditional), yc500 emits nothing (`n < s.length` never runs).
/// * `1..=384` bytes: gen2 always seven pages, yc500 `ceil(len / 56)`.
/// * `385` bytes or more: [`Error::ColourBuffer`].
pub fn pages(family: Family, frame: &GifFrame, colours: &[u8]) -> Result<Vec<Report>, Error> {
    if colours.len() > GIF_MAX_BYTES {
        return Err(Error::ColourBuffer {
            got: colours.len(),
            max: GIF_MAX_BYTES,
        });
    }
    let count = match family {
        Family::Gen2 => GEN2_GIF_PAGES as usize,
        Family::Yc500 => colours.len().div_ceil(GIF_PAGE_PAYLOAD),
    };
    let mut reports = Vec::with_capacity(count);
    for page in 0..count {
        let start = page * GIF_PAGE_PAYLOAD;
        let end = (start + GIF_PAGE_PAYLOAD).min(colours.len());
        let payload = if start < colours.len() {
            &colours[start..end]
        } else {
            &[][..]
        };
        reports.push(encode_page(family, frame, page as u8, payload)?);
    }
    Ok(reports)
}

/// Decode a page back into its header and payload. Used by the golden tests and
/// by the CLI's echo check; the board never sends this command, only receives.
pub fn decode_page(family: Family, report: &[u8]) -> Result<(GifFrame, u8, Vec<u8>), Error> {
    let opcode = family.user_gif_set();
    crate::frame::verify(report, ChecksumSlot::Byte7)?;
    crate::frame::expect(report, opcode)?;
    match family {
        Family::Gen2 => Ok((
            GifFrame {
                current_frame: report[1],
                frame_num: report[4],
                delay_ms: u16::from_le_bytes([report[5], report[6]]),
            },
            report[2],
            report[BULK_OFFSET..].to_vec(),
        )),
        Family::Yc500 => Ok((
            GifFrame {
                current_frame: report[2],
                frame_num: report[3],
                delay_ms: report[4] as u16,
            },
            report[1],
            report[BULK_OFFSET..].to_vec(),
        )),
    }
}
