//! Macro slot blob and its page packets.
//!
//! A macro slot is 256 bytes, written as one report per 56-byte page,
//! `[op, slot, page, len, last, 0, 0, ck]` + payload at byte 8. The opcode is
//! 0x16 on yc500 and 0x0B on gen2; the packet shape is identical.
//!
//! Blob layout: a u16 LE repeat count, then a strictly alternating event/delay
//! stream, then zeros.
//!
//! * key or mouse button: `[code, down<<7 | delay]` when delay is 1..=127, and
//!   `[code, down<<7, delay u16 LE]` when delay is 0 or above 127.
//! * mouse move: `[0xF9, down<<7 | delay, dx i8, dy i8]`.
//! * the stream ends at the first two zero bytes; the published document asks
//!   for four, which zero padding supplies.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{checksum_bit7, frame_with, place_payload, Report, REPORT_LEN};
use crate::keymap::BULK_OFFSET;
use crate::opcodes::Family;
use crate::read::{build, Framing};

/// Macro slots on a board.
pub const MACRO_SLOTS: u8 = 50;
/// Bytes in one macro slot.
pub const MACRO_BYTES: usize = 256;
/// Payload bytes per macro page.
pub const MACRO_PAGE_PAYLOAD: usize = REPORT_LEN - BULK_OFFSET;
/// Pages needed for a full slot (ceil(256 / 56)).
pub const MACRO_PAGES: u8 = 5;

/// `KEY_DOWN_MASK` in an event byte.
pub const KEY_DOWN_MASK: u8 = 0x80;
/// Mouse-move event code.
pub const COORDINATE_MOTION: u8 = 0xF9;
/// First and last mouse-button codes.
pub const MOUSE_FIRST: u8 = 0xF0;
pub const MOUSE_LAST: u8 = 0xF4;

/// One step of a macro.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroStep {
    /// A keyboard usage or mouse-button code (0xF0..=0xF4).
    Key { code: u8, down: bool, delay_ms: u16 },
    /// A relative pointer move.
    Move { x: i8, y: i8, delay_ms: u16 },
}

impl MacroStep {
    pub fn is_mouse_button(code: u8) -> bool {
        (MOUSE_FIRST..=MOUSE_LAST).contains(&code)
    }

    fn delay_prefix(down: bool) -> u8 {
        if down {
            KEY_DOWN_MASK
        } else {
            0
        }
    }
}

/// A whole macro: repeat count plus steps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    pub repeat: u16,
    pub steps: Vec<MacroStep>,
}

impl Macro {
    pub fn new(repeat: u16, steps: Vec<MacroStep>) -> Self {
        Self { repeat, steps }
    }

    /// Serialise to a blob, terminated by two zero bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + self.steps.len() * 4 + 2);
        out.extend_from_slice(&self.repeat.to_le_bytes());
        for step in &self.steps {
            match *step {
                MacroStep::Key { code, down, delay_ms } => {
                    let prefix = MacroStep::delay_prefix(down);
                    if delay_ms == 0 || delay_ms > 127 {
                        out.push(code);
                        out.push(prefix);
                        out.extend_from_slice(&delay_ms.to_le_bytes());
                    } else {
                        out.push(code);
                        out.push(prefix | delay_ms as u8);
                    }
                }
                MacroStep::Move { x, y, delay_ms } => {
                    out.push(COORDINATE_MOTION);
                    out.push((delay_ms & 0x7F) as u8);
                    out.push(x as u8);
                    out.push(y as u8);
                }
            }
        }
        out.push(0);
        out.push(0);
        out
    }

    /// Serialise and zero-pad to the 256-byte slot.
    pub fn encode_padded(&self) -> Result<[u8; MACRO_BYTES], Error> {
        let blob = self.encode();
        if blob.len() > MACRO_BYTES {
            return Err(Error::MacroLength(blob.len()));
        }
        let mut out = [0u8; MACRO_BYTES];
        out[..blob.len()].copy_from_slice(&blob);
        Ok(out)
    }

    /// Parse a blob (a full 256-byte slot or the prefix the vendor sends).
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < 2 {
            return Err(Error::MacroTruncated(bytes.len()));
        }
        let repeat = u16::from_le_bytes([bytes[0], bytes[1]]);
        let mut steps = Vec::new();
        let mut pos = 2;
        while pos + 1 < bytes.len() {
            let code = bytes[pos];
            let flags = bytes[pos + 1];
            if code == 0 && flags == 0 {
                break;
            }
            let down = flags & KEY_DOWN_MASK != 0;
            if code == COORDINATE_MOTION {
                if pos + 3 >= bytes.len() {
                    return Err(Error::MacroTruncated(pos));
                }
                steps.push(MacroStep::Move {
                    x: bytes[pos + 2] as i8,
                    y: bytes[pos + 3] as i8,
                    delay_ms: (flags & 0x7F) as u16,
                });
                pos += 4;
                continue;
            }
            let inline = flags & 0x7F;
            if inline != 0 {
                steps.push(MacroStep::Key {
                    code,
                    down,
                    delay_ms: inline as u16,
                });
                pos += 2;
                continue;
            }
            if pos + 3 >= bytes.len() {
                return Err(Error::MacroTruncated(pos));
            }
            steps.push(MacroStep::Key {
                code,
                down,
                delay_ms: u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]),
            });
            pos += 4;
        }
        Ok(Self { repeat, steps })
    }
}

/// One macro page packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroPage {
    pub family: Family,
    pub slot: u8,
    pub page: u8,
    pub last: bool,
    pub payload: Vec<u8>,
}

impl MacroPage {
    pub fn encode(&self) -> Result<Report, Error> {
        if self.slot >= MACRO_SLOTS {
            return Err(Error::Slot(self.slot));
        }
        if self.page >= MACRO_PAGES {
            return Err(Error::Range {
                what: "macro page",
                value: self.page as u16,
                max: (MACRO_PAGES - 1) as u16,
            });
        }
        if self.payload.len() > MACRO_PAGE_PAYLOAD {
            return Err(Error::Payload(self.payload.len()));
        }
        if self.payload.len() != MACRO_PAGE_PAYLOAD && !self.last {
            return Err(Error::Payload(self.payload.len()));
        }
        let fields = [
            self.slot,
            self.page,
            self.payload.len() as u8,
            u8::from(self.last),
            0,
            0,
            0,
        ];
        let mut report = frame_with(self.family.macro_set(), &fields);
        place_payload(&mut report, BULK_OFFSET, &self.payload)?;
        Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
    }

    pub fn decode(family: Family, report: &[u8]) -> Result<Self, Error> {
        crate::frame::expect(report, family.macro_set())?;
        let len = report[3] as usize;
        if len > MACRO_PAGE_PAYLOAD {
            return Err(Error::Payload(len));
        }
        Ok(Self {
            family,
            slot: report[1],
            page: report[2],
            last: report[4] != 0,
            payload: report[BULK_OFFSET..BULK_OFFSET + len].to_vec(),
        })
    }
}

/// Split a blob into page packets, `last` set on the final one.
pub fn macro_pages(family: Family, slot: u8, blob: &[u8]) -> Result<Vec<Report>, Error> {
    if blob.len() > MACRO_BYTES {
        return Err(Error::MacroLength(blob.len()));
    }
    if blob.is_empty() {
        return Err(Error::MacroTruncated(0));
    }
    let pages = blob.len().div_ceil(MACRO_PAGE_PAYLOAD);
    let mut reports = Vec::with_capacity(pages);
    for page in 0..pages {
        let start = page * MACRO_PAGE_PAYLOAD;
        let end = (start + MACRO_PAGE_PAYLOAD).min(blob.len());
        reports.push(
            MacroPage {
                family,
                slot,
                page: page as u8,
                last: page + 1 == pages,
                payload: blob[start..end].to_vec(),
            }
            .encode()?,
        );
    }
    Ok(reports)
}

/// Convenience: encode a macro straight to its page packets.
pub fn pages_for_macro(family: Family, slot: u8, macro_blob: &Macro) -> Result<Vec<Report>, Error> {
    let padded = macro_blob.encode_padded()?;
    // Send only the page prefix that carries a non-zero byte. Trimming is per
    // page, never per byte: a step's four-byte form ends in zeros that must be
    // transmitted.
    let last_used_page = padded
        .chunks(MACRO_PAGE_PAYLOAD)
        .rposition(|chunk| chunk.iter().any(|b| *b != 0))
        .unwrap_or(0);
    let used = ((last_used_page + 1) * MACRO_PAGE_PAYLOAD).min(MACRO_BYTES);
    macro_pages(family, slot, &padded[..used])
}

/// Check the checksum of a macro page.
pub fn verify_page(report: &[u8]) -> Result<(), Error> {
    crate::frame::verify(report, crate::frame::ChecksumSlot::Byte7)
}

/// `SET_MACRO` as the **yc500 base class** declares it: `0x0B`.
///
/// The base table spells `FEA_CMD_SET_MACRO = 11` (`f756a515.js@758`) and the
/// concrete `CommonKbYc500` overrides it with `0x16`
/// (`a44a7b2b.js@357`), which is what [`Family::macro_set`] returns. A board
/// that still runs the older base therefore needs `0x0B` on the same
/// `[op, slot, page, len, last, 0, 0, ck]` + 56-byte shape — and on yc500
/// `0x0B` is not a gen2 command, it is *this* family's earlier revision.
///
/// Kept as an explicit opcode parameter instead of a third [`Family`] value:
/// the family is a property of the board, the revision of its base class is a
/// property of the frame.
pub fn encode_page_with_opcode(
    opcode: u8,
    slot: u8,
    page: u8,
    last: bool,
    payload: &[u8],
) -> Result<Report, Error> {
    if payload.len() > MACRO_PAGE_PAYLOAD {
        return Err(Error::Payload(payload.len()));
    }
    let fields = [slot, page, MACRO_PAGE_PAYLOAD as u8, u8::from(last), 0, 0];
    let mut report = frame_with(opcode, &fields);
    place_payload(&mut report, BULK_OFFSET, payload)?;
    Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
}

/// The legacy yc500 macro page, `0x0B`.
pub fn encode_legacy_yc500_page(
    slot: u8,
    page: u8,
    last: bool,
    payload: &[u8],
) -> Result<Report, Error> {
    encode_page_with_opcode(0x0B, slot, page, last, payload)
}

/// Exposed for callers that want to compute the checksum before sealing.
pub fn page_checksum(report: &[u8]) -> u8 {
    checksum_bit7(report)
}

// ---------------------------------------------------------------------------
// Reading a macro back: GET_MACRO 0x8B
// ---------------------------------------------------------------------------

/// Pages of a macro read: `for (let s = 0; s < 4; s++)`
/// (`base_1ce4de03.pretty.js:567`, `ycbase_f756a515.pretty.js:142`).
///
/// Four pages of 64 bytes are exactly [`MACRO_BYTES`] — the same 256 bytes the
/// write side sends as five 56-byte pages.
pub const MACRO_READ_PAGES: u8 = 4;

/// `GET_MACRO` (`0x8B`) request: `i[0] = 0x8B, i[1] = slot, i[2] = page`
/// (`base_1ce4de03.pretty.js:566-567`). Identical in both families; only the
/// *write* opcode differs (0x16 yc500 / 0x0B gen2).
pub fn encode_macro_read(
    family: Family,
    slot: u8,
    page: u8,
    framing: Framing,
) -> Result<Report, Error> {
    if slot >= MACRO_SLOTS {
        return Err(Error::Slot(slot));
    }
    if page >= MACRO_READ_PAGES {
        return Err(Error::Range {
            what: "macro read page",
            value: page as u16,
            max: (MACRO_READ_PAGES - 1) as u16,
        });
    }
    build(family.macro_get(), &[slot, page], framing)
}

/// All four `GET_MACRO` requests for one slot, page 0 first.
pub fn macro_read_frames(family: Family, slot: u8) -> Result<[Report; MACRO_READ_PAGES as usize], Error> {
    let mut frames = [[0u8; REPORT_LEN]; MACRO_READ_PAGES as usize];
    for (page, slot_frame) in frames.iter_mut().enumerate() {
        *slot_frame = encode_macro_read(family, slot, page as u8, Framing::Classic)?;
    }
    Ok(frames)
}

/// The vendor's stop condition: a run of four zero bytes anywhere in the page
/// (`nt`, `base_1ce4de03.pretty.js:1579-1584`). The reader breaks on the page
/// that carries it instead of sending the rest.
pub fn macro_page_is_terminal(reply: &[u8]) -> bool {
    reply.windows(4).any(|w| w == [0, 0, 0, 0])
}

/// A whole `GET_MACRO` read: the pages received and the joined 256-byte blob.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroRead {
    pub slot: u8,
    pub pages: Vec<[u8; REPORT_LEN]>,
    /// Concatenated pages, truncated at the first terminal page.
    pub bytes: Vec<u8>,
    /// Pages that came back byte-for-byte as the request (an echo).
    pub echoed_pages: u8,
}

impl MacroRead {
    pub fn answered(&self) -> bool {
        self.echoed_pages < self.pages.len() as u8
    }

    /// Parse the received pages into a [`Macro`].
    ///
    /// The vendor reads the repeat count as a LE16 at 0 and the events from 2
    /// (`buffToMacroEvents`, `base_1ce4de03.pretty.js:574-583`), which is what
    /// [`Macro::decode`] does; the only difference is the stop condition (four
    /// zero bytes there, two here), and the truncation below already applied the
    /// vendor's.
    pub fn macro_blob(&self) -> Result<Macro, Error> {
        Macro::decode(&self.bytes)
    }
}

/// Join the pages the board answered, stopping at the vendor's terminal page.
///
/// The pages are bare data (the vendor concatenates whole 64-byte replies,
/// `567-572`), so a page whose byte 0 is `0x8B` is an echo and is *not* joined:
/// letting the echo in would overwrite the repeat count.
pub fn join_macro_pages(slot: u8, replies: &[&[u8]]) -> Result<MacroRead, Error> {
    if replies.is_empty() || replies.len() > MACRO_READ_PAGES as usize {
        return Err(Error::Range {
            what: "macro read pages",
            value: replies.len() as u16,
            max: MACRO_READ_PAGES as u16,
        });
    }
    let mut pages = Vec::with_capacity(replies.len());
    let mut bytes = Vec::with_capacity(replies.len() * REPORT_LEN);
    let mut echoed_pages = 0u8;
    for reply in replies {
        if reply.len() < REPORT_LEN {
            return Err(Error::ReportLength(reply.len()));
        }
        let mut page = [0u8; REPORT_LEN];
        page.copy_from_slice(&reply[..REPORT_LEN]);
        if page[0] == 0x8B {
            echoed_pages += 1;
            pages.push(page);
            continue;
        }
        pages.push(page);
        bytes.extend_from_slice(&page);
    }
    if bytes.len() > MACRO_BYTES {
        bytes.truncate(MACRO_BYTES);
    }
    Ok(MacroRead {
        slot,
        pages,
        bytes,
        echoed_pages,
    })
}

/// The whole read in one call: the four request frames, page 0 first.
pub fn macro_read(family: Family, slot: u8) -> Result<Vec<Report>, Error> {
    Ok(macro_read_frames(family, slot)?.to_vec())
}
