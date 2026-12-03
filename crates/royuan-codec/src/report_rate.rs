//! `SET_REPORT` / `GET_REPORT` for both families, and the yc500 `0xF0` revision.
//!
//! The gen2 pair (`0x03`/`0x83`) already lives in [`crate::config`] and
//! [`crate::read`]; this module adds the yc500 pair without touching them,
//! because the two disagree on both the opcode and the rate table.
//!
//! | | gen2 | yc500 |
//! |---|---|---|
//! | `SET` | `0x03`, body `[0, index]` | `0x04`, body `[channel, index]` |
//! | `GET` | `0x83`, bare | `0x84`, body `[channel]` |
//! | index | 0..6 = 8k/4k/2k/1k/500/250/125 | 0..5 = 8k/4k/2k/1k/500/125 |
//! | source | `1ce4de03.js@?` (`FEA_CMD_SET_REPORT=3`) | `64cb1bcf.js@781`, `@1095` |
//!
//! Two traps this module makes impossible to walk into:
//!
//! * **250 Hz does not exist on yc500.** The subclass's switch has no `case
//!   250`, so [`encode_set`] refuses it with [`Error::Range`] instead of
//!   sending index 5 (which is 125 Hz there).
//! * **Index 5 means 250 Hz on gen2 and 125 Hz on yc500.** Sending a gen2 index
//!   to a yc500 board halves the polling rate silently, which is what the
//!   family parameter is for.
//!
//! On yc500 the reply's index sits at byte 2 as well (`switch (r[2])`,
//! `64cb1bcf.js@1192`), so the decoder is the same shape with a different echo.
//!
//! # `0xF0` (`FEA_CMD_GET_REV`)
//!
//! The same subclass re-declares the USB version as `0xF0` (`64cb1bcf.js@179`)
//! and keeps `0x80` for the RF version. The request is bare and the answer is
//! the usual `LE16` at bytes 1..3; zero means "not reported", like `0x80`.

use crate::error::Error;
use crate::frame::Report;
use crate::opcodes::Family;
use crate::read::{build, Framing, ReportRate};

/// `GET_REV` on the yc500 Yc3121 subclass.
pub const LEGACY_REVISION_OPCODE: u8 = 0xF0;

/// `SET_REPORT` for either family. `channel` is used by yc500 only; gen2's
/// byte 1 is the constant `0` the vendor writes there.
pub fn encode_set(
    family: Family,
    rate: ReportRate,
    channel: u8,
) -> Result<Report, Error> {
    let (set, _) = family.report_rate_pair();
    let index = match family {
        Family::Gen2 => rate.index(),
        Family::Yc500 => yc500_index(rate)?,
    };
    match family {
        Family::Gen2 => build(set, &[0, index], Framing::Classic),
        Family::Yc500 => build(set, &[channel, index], Framing::Classic),
    }
}

/// `GET_REPORT` request. gen2 sends the bare `0x83`; yc500 sends `0x84` with the
/// channel in byte 1.
pub fn encode_get(family: Family, channel: u8) -> Result<Report, Error> {
    let (_, get) = family.report_rate_pair();
    match family {
        Family::Gen2 => build(get, &[], Framing::Classic),
        Family::Yc500 => build(get, &[channel], Framing::Classic),
    }
}

/// Decode either family's reply. `None` keeps the vendor's "unknown index"
/// behaviour instead of inventing a rate.
pub fn decode(family: Family, reply: &[u8]) -> Result<Option<ReportRate>, Error> {
    let (_, get) = family.report_rate_pair();
    let (_, base) = crate::read::classify_echo(reply, get)?;
    let index = crate::read::field(reply, base + 1, 1)?[0];
    match family {
        Family::Gen2 => Ok(ReportRate::from_index(index)),
        Family::Yc500 => Ok(yc500_rate(index)),
    }
}

/// yc500 index for a rate. 250 Hz has no index on this family.
pub fn yc500_index(rate: ReportRate) -> Result<u8, Error> {
    Ok(match rate {
        ReportRate::Hz8000 => 0,
        ReportRate::Hz4000 => 1,
        ReportRate::Hz2000 => 2,
        ReportRate::Hz1000 => 3,
        ReportRate::Hz500 => 4,
        ReportRate::Hz125 => 5,
        ReportRate::Hz250 => {
            return Err(Error::Range {
                what: "yc500 report rate (Hz): 250 has no index in the yc500 switch",
                value: 250,
                max: 8000,
            })
        }
    })
}

/// yc500 index → rate. 6..255 are unknown, as in the vendor's `default: return`.
pub fn yc500_rate(index: u8) -> Option<ReportRate> {
    Some(match index {
        0 => ReportRate::Hz8000,
        1 => ReportRate::Hz4000,
        2 => ReportRate::Hz2000,
        3 => ReportRate::Hz1000,
        4 => ReportRate::Hz500,
        5 => ReportRate::Hz125,
        _ => return None,
    })
}

/// Parse `8000`, `8k`, `125hz` into a [`ReportRate`].
pub fn parse_rate(text: &str) -> Option<ReportRate> {
    let clean = text.trim().to_ascii_lowercase();
    let hz: u32 = match clean.strip_suffix("hz") {
        Some(rest) => rest.trim().parse().ok()?,
        None => match clean.strip_suffix('k') {
            Some(rest) => (rest.trim().parse::<f32>().ok()? * 1000.0) as u32,
            None => clean.parse().ok()?,
        },
    };
    match hz {
        8000 => Some(ReportRate::Hz8000),
        4000 => Some(ReportRate::Hz4000),
        2000 => Some(ReportRate::Hz2000),
        1000 => Some(ReportRate::Hz1000),
        500 => Some(ReportRate::Hz500),
        250 => Some(ReportRate::Hz250),
        125 => Some(ReportRate::Hz125),
        _ => None,
    }
}

/// `0xF0` request, yc500 only.
pub fn encode_legacy_revision(family: Family) -> Result<Report, Error> {
    let opcode = family.legacy_revision().ok_or_else(|| {
        Error::Refused(
            "0xF0 GET_REV is declared only by the yc500 Yc3121 subclass (64cb1bcf.js@179)"
                .to_string(),
        )
    })?;
    build(opcode, &[], Framing::Classic)
}

/// `0xF0` reply: `LE16` at 1..3, zero meaning "not reported".
pub fn decode_legacy_revision(reply: &[u8]) -> Result<Option<u16>, Error> {
    let (_, base) = crate::read::classify_echo(reply, LEGACY_REVISION_OPCODE)?;
    let f = crate::read::field(reply, base, 2)?;
    let word = u16::from_le_bytes([f[0], f[1]]);
    Ok((word != 0).then_some(word))
}
