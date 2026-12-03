//! `sendSyncColor` — gen2 `0x0F`, the synchronised colour page.
//!
//! The vendor method (`1ce4de03.js@38965`) is the `SET_USERPIC` buffer's twin,
//! but the header is its own thing and it is not in either opcode table:
//!
//! ```text
//! [0x0F, 1, page, 56, last] + 56 colour bytes
//! ```
//!
//! * byte 1 is the constant `1`;
//! * byte 2 is the page index, byte 3 the constant `56`, byte 4 `last`;
//! * the page count is `ceil(len / 56)` over the colour buffer, and a short
//!   last page is zero-padded;
//! * the whole thing goes through `sendMsg(..., Bit7)`, so byte 7 is the
//!   checksum of bytes 0..=6 and bytes 5..6 stay zero.
//!
//! The flow only exists when `supportsLightSync()` is true, i.e. when byte 11 of
//! the `0x8F` identity reply is `1` (`1ce4de03.js@39050`). That gate is the
//! caller's job: this module builds bytes, it does not ask the board anything.
//!
//! The colour buffer is the same per-slot picture as [`crate::user_gif`] — one
//! RGB triple per matrix slot, 128 slots, 384 bytes — so the same ceiling and
//! the same [`Error::ColourBuffer`] refusal apply.

use crate::error::Error;
use crate::frame::{frame_with, place_payload, seal, ChecksumSlot, Report, REPORT_LEN};
use crate::keymap::BULK_OFFSET;
use crate::opcodes::Family;

/// Payload bytes per page (64-byte report minus the 8-byte header).
pub const SYNC_COLOR_PAGE_PAYLOAD: usize = REPORT_LEN - BULK_OFFSET;
/// Colour bytes the buffer holds: 128 matrix slots × 3.
pub const SYNC_COLOR_MAX_BYTES: usize = 128 * 3;

/// One page, with an explicit payload slice.
pub fn encode_page(
    family: Family,
    page: u8,
    last: bool,
    payload: &[u8],
) -> Result<Report, Error> {
    let opcode = family.sync_color().ok_or_else(|| {
        Error::Refused(
            "sendSyncColor 0x0F exists only in the gen2 class; yc500 has no equivalent"
                .to_string(),
        )
    })?;
    if payload.len() > SYNC_COLOR_PAGE_PAYLOAD {
        return Err(Error::Payload(payload.len()));
    }
    let fields = [1, page, 56, u8::from(last)];
    let mut report = frame_with(opcode, &fields);
    place_payload(&mut report, BULK_OFFSET, payload)?;
    Ok(seal(report, ChecksumSlot::Byte7))
}

/// The whole colour buffer as pages, `last` set on the final one.
pub fn pages(family: Family, colours: &[u8]) -> Result<Vec<Report>, Error> {
    if family.sync_color().is_none() {
        return Err(Error::Refused(
            "sendSyncColor 0x0F exists only in the gen2 class; yc500 has no equivalent"
                .to_string(),
        ));
    }
    if colours.len() > SYNC_COLOR_MAX_BYTES {
        return Err(Error::ColourBuffer {
            got: colours.len(),
            max: SYNC_COLOR_MAX_BYTES,
        });
    }
    let count = colours.len().div_ceil(SYNC_COLOR_PAGE_PAYLOAD);
    let mut reports = Vec::with_capacity(count);
    for page in 0..count {
        let start = page * SYNC_COLOR_PAGE_PAYLOAD;
        let end = (start + SYNC_COLOR_PAGE_PAYLOAD).min(colours.len());
        reports.push(encode_page(
            family,
            page as u8,
            page + 1 == count,
            &colours[start..end],
        )?);
    }
    Ok(reports)
}
