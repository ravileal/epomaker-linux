//! `SET_USERPIC` / `GET_USERPIC` — the per-key colour picture on `0x0C` / `0x8C`.
//!
//! This command is not a bitmap: it is the RGB triple of every matrix slot, in
//! matrix order, three bytes per slot (8 bits per component, no palette, and —
//! unlike [`SET_LEDPARAM`](crate::led) — **no `0xFAFAFA` white substitution**;
//! the vendor writes `numToRgb(rgb)` straight into the array,
//! `base_1ce4de03.pretty.js:233-234`). It is uploaded as seven pages of 56
//! payload bytes at offset 8, and the two families disagree on both the header
//! and the total size:
//!
//! | | yc500 | gen2 |
//! |---|---|---|
//! | header | `[0x0C, 0, len_lo, len_hi, page, 0]` | `[0x0C, slot, 0xFF, page, len_lo, len_hi]` |
//! | length field | `64 * floor(len / 64)`, LE16 | `56` per page, `0x012A` on page 6 |
//! | picture | 384 bytes = 128 slots × 3 | 378 bytes = 126 slots × 3 |
//! | source | `ycbase_f756a515.pretty.js:177-188` | `base_1ce4de03.pretty.js:216-225` |
//!
//! ## Where the numbers come from
//!
//! * gen2 writes the page-6 length as the **literal** `378 - 56 * 6`
//!   (`base_1ce4de03.pretty.js:220`) — 42 meaningful bytes after six full
//!   pages, i.e. 378 bytes total, and `378 / 3 = 126` slots.
//! * yc500 derives its length from the board's matrix every call:
//!   `64 * Math.floor(this.defaultMatrix.length / 4 * 3 / 64)`
//!   (`ycbase_f756a515.pretty.js:180-181`). A 128-slot matrix is 384 bytes and
//!   that is the only size whose declared length covers the picture, so 384 is
//!   what this module accepts for that family.
//! * Both are confirmed by the protocol notes: `re/analysis/he65v2/web/_src/
//!   PROTOCOL.md:567-580` prints the same two headers and the totals
//!   `384 (128 keys)` / `378 (126 keys)`.
//!
//! Any other length is refused with [`Error::UserPicLength`] instead of being
//! padded or truncated: the board would stage the pages anyway (the gen2 firmware
//! hard-codes page × 56 and commits at page 6, `PROTOCOL.md:582-589`), so a
//! short image is a picture with the wrong tail, not an error the device reports.
//!
//! ## OpenRGB, byte for byte
//!
//! `RoyuanKeyboardController.cpp:445-490` (`SetUserPic`) reproduces the gen2
//! header exactly, once the report-ID byte is discounted: `buffer[2] = layer`,
//! `buffer[3] = 0xFF`, `buffer[4] = frame`, `buffer[5] = len_lo`,
//! `buffer[6] = len_hi`, `buffer[8] = checksum`, payload at `buffer[9]`
//! (`frame_length_lo = {56…56, 42}`, `frame_length_hi = {0…0, 1}`), i.e. the
//! same `0x012A` on page 6. Two differences, neither of them a disagreement
//! about the wire:
//!
//! * its buffer is `USERPIC_SLOTS 128` (`RoyuanKeyboardController.h:29`) × 3 =
//!   384 bytes and the last frame ships 48 bytes (`frame_sizes`) while declaring
//!   42 — the vendor's own array ships 56 and declares 42. Bytes past 378 are
//!   padding either way.
//! * OpenRGB never issues `GET_USERPIC`, and neither does anything else in that
//!   controller: read-back is not part of the feature it implements.
//!
//! ## Reading it back
//!
//! `_getLightPic` (`base_1ce4de03.pretty.js:238-248`) asks for **six** pages
//! (`for s = 0; s < 6`), one byte of page in byte 3, and concatenates the whole
//! 64-byte replies — header included. Six pages of 64 are 384 bytes, which is
//! the 128-slot picture; it never asks for page 6 of the write side, so a
//! 126-slot (378-byte) picture cannot be fully read back. The hardware notes say
//! the same thing from the other side: `0x8C` "returns stable data that does not
//! reflect writes. Treat as write-only" (`PROTOCOL.md:588-590`). This module
//! therefore models the request frames and a decoder that strips the echoed
//! header, and never claims the reply is what was written.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{frame_with, place_payload, seal, ChecksumSlot, Report, REPORT_LEN};
use crate::keymap::BULK_OFFSET;
use crate::led::Rgb;
use crate::opcodes::Family;
use crate::read::{build, Framing};

/// Picture slots on a gen2 board: `378 / 3` (`base_1ce4de03.pretty.js:220`).
pub const USERPIC_SLOTS_GEN2: usize = 126;
/// Picture slots on a yc500 board: `384 / 3` (`PROTOCOL.md:580`).
pub const USERPIC_SLOTS_YC500: usize = 128;
/// Bytes per slot: one RGB triple, raw, no white substitution.
pub const USERPIC_BYTES_PER_SLOT: usize = 3;
/// The gen2 picture: the vendor's literal `378 - 56 * 6` plus six full pages.
pub const USERPIC_GEN2_BYTES: usize = 378;
/// The yc500 picture, from `64 * floor(len / 64)` over a 128-slot matrix.
pub const USERPIC_YC500_BYTES: usize = 384;
/// Payload bytes per page.
pub const USERPIC_PAGE_PAYLOAD: usize = REPORT_LEN - BULK_OFFSET;
/// Pages a picture is written in, both families (`for s < 7`).
pub const USERPIC_PAGES: u8 = 7;
/// Meaningful bytes on gen2 page 6 (`378 - 56 * 6`, `:220`).
pub const USERPIC_LAST_PAGE_BYTES: u16 = 42;
/// Pages the vendor reads back (`for s < 6`, `:242`).
pub const USERPIC_READ_PAGES: u8 = 6;

/// Bytes of the picture a family accepts on the wire.
pub fn image_bytes(family: Family) -> usize {
    match family {
        Family::Yc500 => USERPIC_YC500_BYTES,
        Family::Gen2 => USERPIC_GEN2_BYTES,
    }
}

/// Slots a picture holds, i.e. `image_bytes / 3`.
pub fn image_slots(family: Family) -> usize {
    image_bytes(family) / USERPIC_BYTES_PER_SLOT
}

/// The yc500 length field: `64 * Math.floor(len / 64)`
/// (`ycbase_f756a515.pretty.js:180`).
///
/// It is a *rounded-down* byte count, not a page count: 384 stays 384, 378 would
/// become 320 and leave 58 bytes of picture undeclared.
pub fn yc500_declared_len(bytes: usize) -> u16 {
    let rounded = 64 * (bytes / 64);
    rounded.min(u16::MAX as usize) as u16
}

/// Refuse any picture that is not exactly [`image_bytes`].
pub fn validate_image(family: Family, image: &[u8]) -> Result<(), Error> {
    let expected = image_bytes(family);
    if image.len() == expected {
        Ok(())
    } else {
        Err(Error::UserPicLength {
            family: family.name(),
            got: image.len(),
            expected,
        })
    }
}

// ---------------------------------------------------------------------------
// The picture as colours
// ---------------------------------------------------------------------------

/// A whole picture: one [`Rgb`] per matrix slot, in matrix order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPic {
    pub slots: Vec<Rgb>,
}

impl UserPic {
    /// A picture of `family` slots, every slot `colour`.
    pub fn solid(family: Family, colour: Rgb) -> Self {
        Self {
            slots: vec![colour; image_slots(family)],
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// The bytes the wire carries: raw `R G B` triples, no `0xFAFAFA` mapping
    /// (the vendor only substitutes white in `setLightSetting`,
    /// `base_1ce4de03.pretty.js:1005-1012`, never here).
    pub fn to_image(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.slots.len() * USERPIC_BYTES_PER_SLOT);
        for slot in &self.slots {
            out.extend_from_slice(&[slot.r, slot.g, slot.b]);
        }
        out
    }

    /// Parse a picture of exactly [`image_bytes`].
    pub fn from_image(family: Family, image: &[u8]) -> Result<Self, Error> {
        validate_image(family, image)?;
        Ok(Self {
            slots: image
                .chunks_exact(USERPIC_BYTES_PER_SLOT)
                .map(|t| Rgb::new(t[0], t[1], t[2]))
                .collect(),
        })
    }
}

// ---------------------------------------------------------------------------
// Writing: one page
// ---------------------------------------------------------------------------

/// One `SET_USERPIC` page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPicPage {
    pub family: Family,
    /// Picture slot (`0x00`..). yc500 has no slot byte and always sends 0.
    pub slot: u8,
    pub page: u8,
    pub payload: Vec<u8>,
}

impl UserPicPage {
    /// Page 6 of [`USERPIC_PAGES`].
    pub fn is_last(&self) -> bool {
        self.page + 1 == USERPIC_PAGES
    }

    /// The length field, as the vendor writes it.
    ///
    /// gen2: 56 on pages 0..=5 (`i[4]`), and on page 6 the low byte `42` with
    /// the high byte `1` (`i[4] = 378 - 56 * 6`, `i[5] = 1`, `:220`) — a LE16 of
    /// 298, the same value OpenRGB sends (`frame_length_hi = {…, 1}`).
    /// yc500: `64 * floor(len / 64)` for every page (`:180-181`).
    pub fn declared_len(&self) -> u16 {
        match self.family {
            Family::Gen2 => {
                if self.is_last() {
                    USERPIC_LAST_PAGE_BYTES | 0x0100
                } else {
                    USERPIC_PAGE_PAYLOAD as u16
                }
            }
            Family::Yc500 => yc500_declared_len(image_bytes(Family::Yc500)),
        }
    }

    pub fn encode(&self) -> Result<Report, Error> {
        if self.page >= USERPIC_PAGES {
            return Err(Error::Range {
                what: "userpic page",
                value: self.page as u16,
                max: (USERPIC_PAGES - 1) as u16,
            });
        }
        if self.payload.len() > USERPIC_PAGE_PAYLOAD {
            return Err(Error::Payload(self.payload.len()));
        }
        if self.payload.len() != USERPIC_PAGE_PAYLOAD && !self.is_last() {
            return Err(Error::Payload(self.payload.len()));
        }
        let opcode = self.family.userpic_set();
        let mut report = match self.family {
            Family::Gen2 => {
                let mut report = frame_with(opcode, &[self.slot, 0xFF, self.page]);
                report[4..6].copy_from_slice(&self.declared_len().to_le_bytes());
                report
            }
            Family::Yc500 => {
                if self.slot != 0 {
                    return Err(Error::Layout(
                        "yc500 SET_USERPIC has no slot byte: byte 1 is hard-coded 0 \
                         (ycbase_f756a515.pretty.js:179)"
                            .to_string(),
                    ));
                }
                let mut report = frame_with(opcode, &[0]);
                report[2..4].copy_from_slice(&self.declared_len().to_le_bytes());
                report[4] = self.page;
                report
            }
        };
        place_payload(&mut report, BULK_OFFSET, &self.payload)?;
        Ok(seal(report, ChecksumSlot::Byte7))
    }

    pub fn decode(family: Family, report: &[u8]) -> Result<Self, Error> {
        crate::frame::expect(report, family.userpic_set())?;
        let (slot, page, declared) = match family {
            Family::Gen2 => {
                if report[2] != 0xFF {
                    return Err(Error::Header {
                        index: 2,
                        got: report[2],
                        expected: 0xFF,
                    });
                }
                (
                    report[1],
                    report[3],
                    u16::from_le_bytes([report[4], report[5]]),
                )
            }
            Family::Yc500 => (
                0,
                report[4],
                u16::from_le_bytes([report[2], report[3]]),
            ),
        };
        if page >= USERPIC_PAGES {
            return Err(Error::Range {
                what: "userpic page",
                value: page as u16,
                max: (USERPIC_PAGES - 1) as u16,
            });
        }
        // Pages 0..=5 carry a full 56 bytes; the last page carries the tail.
        // gen2 declares it in the length field's low byte (42, `:220`); yc500's
        // length field is the whole picture, so its last page holds what 384
        // leaves over (`384 - 6 * 56 = 48`).
        let len = match (family, page + 1 == USERPIC_PAGES) {
            (Family::Gen2, true) => (declared & 0x00FF) as usize,
            (Family::Yc500, true) => {
                image_bytes(Family::Yc500) - (USERPIC_PAGES as usize - 1) * USERPIC_PAGE_PAYLOAD
            }
            _ => USERPIC_PAGE_PAYLOAD,
        };
        if len > USERPIC_PAGE_PAYLOAD {
            return Err(Error::Payload(len));
        }
        Ok(Self {
            family,
            slot,
            page,
            payload: report[BULK_OFFSET..BULK_OFFSET + len].to_vec(),
        })
    }
}

/// Split a picture into its seven page packets.
///
/// The image length is validated first, so a caller cannot ship a picture the
/// board would stage with a wrong tail.
pub fn userpic_pages(family: Family, slot: u8, image: &[u8]) -> Result<Vec<Report>, Error> {
    validate_image(family, image)?;
    let mut reports = Vec::with_capacity(USERPIC_PAGES as usize);
    for page in 0..USERPIC_PAGES {
        let start = page as usize * USERPIC_PAGE_PAYLOAD;
        let end = (start + USERPIC_PAGE_PAYLOAD).min(image.len());
        reports.push(
            UserPicPage {
                family,
                slot,
                page,
                payload: image[start..end].to_vec(),
            }
            .encode()?,
        );
    }
    Ok(reports)
}

/// Reassemble the picture from seven validated page packets.
///
/// This is the write path's own inverse (header stripped, payloads joined), not
/// a read from the board: `GET_USERPIC` does not return what was written.
pub fn join_userpic_pages(family: Family, frames: &[&[u8]]) -> Result<Vec<u8>, Error> {
    if frames.len() != USERPIC_PAGES as usize {
        return Err(Error::Range {
            what: "userpic write pages",
            value: frames.len() as u16,
            max: USERPIC_PAGES as u16,
        });
    }
    let mut out = Vec::with_capacity(image_bytes(family));
    for (page, frame) in frames.iter().enumerate() {
        let decoded = UserPicPage::decode(family, frame)?;
        if decoded.page as usize != page {
            return Err(Error::Range {
                what: "userpic page out of order",
                value: decoded.page as u16,
                max: (USERPIC_PAGES - 1) as u16,
            });
        }
        out.extend_from_slice(&decoded.payload);
    }
    out.truncate(image_bytes(family));
    Ok(out)
}

// ---------------------------------------------------------------------------
// Reading: GET_USERPIC 0x8C
// ---------------------------------------------------------------------------

/// One `GET_USERPIC` request.
///
/// gen2 `[0x8C, slot, 0xFF, page]` (`base_1ce4de03.pretty.js:239-243`); yc500
/// `[0x8C, 0, page]` (`ycbase_f756a515.pretty.js:203-207`). Both go through
/// `commonMsg(e, Bit7)`, so byte 7 is the usual `0xFF - sum(0..=6)`.
pub fn encode_userpic_read(family: Family, slot: u8, page: u8) -> Result<Report, Error> {
    if page >= USERPIC_READ_PAGES {
        return Err(Error::Range {
            what: "userpic read page",
            value: page as u16,
            max: (USERPIC_READ_PAGES - 1) as u16,
        });
    }
    match family {
        Family::Gen2 => build(family.userpic_get(), &[slot, 0xFF, page], Framing::Classic),
        Family::Yc500 => {
            if slot != 0 {
                return Err(Error::Layout(
                    "yc500 GET_USERPIC has no slot byte: byte 1 is hard-coded 0 \
                     (ycbase_f756a515.pretty.js:204)"
                        .to_string(),
                ));
            }
            build(family.userpic_get(), &[0, page], Framing::Classic)
        }
    }
}

/// All six read requests, page 0 first.
pub fn userpic_read_frames(
    family: Family,
    slot: u8,
) -> Result<[Report; USERPIC_READ_PAGES as usize], Error> {
    let mut frames = [[0u8; REPORT_LEN]; USERPIC_READ_PAGES as usize];
    for (page, frame) in frames.iter_mut().enumerate() {
        *frame = encode_userpic_read(family, slot, page as u8)?;
    }
    Ok(frames)
}

/// One 64-byte reply to `GET_USERPIC`, exactly as the vendor concatenates it
/// (`base_1ce4de03.pretty.js:245`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPicReadPage {
    pub page: u8,
    pub bytes: [u8; REPORT_LEN],
    /// True when byte 0 is the opcode, i.e. the reply carries a header the
    /// vendor's 384-byte concatenation would swallow as colour data.
    pub echoed: bool,
}

impl UserPicReadPage {
    pub fn decode(page: u8, reply: &[u8]) -> Result<Self, Error> {
        if page >= USERPIC_READ_PAGES {
            return Err(Error::Range {
                what: "userpic read page",
                value: page as u16,
                max: (USERPIC_READ_PAGES - 1) as u16,
            });
        }
        if reply.len() < REPORT_LEN {
            return Err(Error::ReportLength(reply.len()));
        }
        let mut bytes = [0u8; REPORT_LEN];
        bytes.copy_from_slice(&reply[..REPORT_LEN]);
        Ok(Self {
            page,
            echoed: bytes[0] == Family::Gen2.userpic_get(),
            bytes,
        })
    }

    /// The colour bytes this page contributes: 56 of a 64-byte echo (the header
    /// is not colour), all 64 of a bare data page.
    pub fn payload(&self) -> &[u8] {
        if self.echoed {
            &self.bytes[BULK_OFFSET..]
        } else {
            &self.bytes[..]
        }
    }
}

/// A whole `GET_USERPIC` read: the pages received and the colour bytes joined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPicRead {
    pub slot: u8,
    pub pages: Vec<UserPicReadPage>,
    /// Concatenated page payloads: 336 bytes when every page echoed, 384 when
    /// none did.
    pub bytes: Vec<u8>,
    /// Pages that came back with the opcode in byte 0.
    pub echoed_pages: u8,
}

impl UserPicRead {
    pub fn answered(&self) -> bool {
        self.echoed_pages < self.pages.len() as u8
    }

    /// The reply as colours, refused unless it is a whole picture.
    ///
    /// Six pages never reach 378 bytes when they echo, which is the honest
    /// result: the vendor's reader cannot fetch the tail, so this returns
    /// [`Error::UserPicLength`] instead of a picture with a hole.
    pub fn picture(&self, family: Family) -> Result<UserPic, Error> {
        UserPic::from_image(family, &self.bytes)
    }
}

/// Join the pages the board answered, page 0 first.
pub fn join_userpic_read(slot: u8, replies: &[&[u8]]) -> Result<UserPicRead, Error> {
    if replies.is_empty() || replies.len() > USERPIC_READ_PAGES as usize {
        return Err(Error::Range {
            what: "userpic read pages",
            value: replies.len() as u16,
            max: USERPIC_READ_PAGES as u16,
        });
    }
    let mut pages = Vec::with_capacity(replies.len());
    let mut bytes = Vec::with_capacity(replies.len() * REPORT_LEN);
    let mut echoed_pages = 0u8;
    for (page, reply) in replies.iter().enumerate() {
        let decoded = UserPicReadPage::decode(page as u8, reply)?;
        if decoded.echoed {
            echoed_pages += 1;
        }
        bytes.extend_from_slice(decoded.payload());
        pages.push(decoded);
    }
    Ok(UserPicRead {
        slot,
        pages,
        bytes,
        echoed_pages,
    })
}
