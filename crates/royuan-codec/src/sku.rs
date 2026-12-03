//! `SET_SKU` — gen2 `0x50`, one byte, gated by the vendor on `TITANHUB`.
//!
//! `setSku` (`1ce4de03.js@36276`) first checks
//! `this.deviceType.company !== "TITANHUB"` and returns `!1` without sending
//! anything; only then does it build `e[0] = 0x50, e[1] = sku` and send it with
//! `sendMsg(e, Bit7)`.
//!
//! The HE65 V2 is an EPOMAKER model, not TITANHUB, so its own record would
//! never take this path — the gate is reproduced in the builder rather than
//! documented and forgotten: a caller that cannot name the company as TITANHUB
//! gets [`Error::Layout`] instead of a frame the vendor refuses to send.
//!
//! The matching read, `GET_SKU 0xD0`, already exists in [`crate::read`]
//! (`decode_sku`).

use crate::error::Error;
use crate::frame::Report;
use crate::opcodes::Family;
use crate::read::{build, Framing};

/// The only `company` the vendor allows to write the SKU.
pub const SKU_COMPANY: &str = "TITANHUB";

/// Would the vendor send `SET_SKU` for this company string?
pub fn company_allows_sku(company: &str) -> bool {
    company == SKU_COMPANY
}

/// `SET_SKU` (`0x50`), gen2 only.
///
/// The SKU is one byte on the wire; the vendor passes `t` straight into
/// `e[1]` with no range check, so every `u8` is legal and there is nothing to
/// clamp. The model's SKU table lives in the registry, not here.
pub fn encode_set_sku(family: Family, company: &str, sku: u8) -> Result<Report, Error> {
    let opcode = family.sku_set().ok_or_else(|| {
        Error::Refused("SET_SKU 0x50 is a gen2 command; the yc500 table has no SKU write".to_string())
    })?;
    if !company_allows_sku(company) {
        return Err(Error::Refused(format!(
            "SET_SKU is gated on company == \"{SKU_COMPANY}\" by the vendor; {company:?} never sends it"
        )));
    }
    build(opcode, &[sku], Framing::Classic)
}
