//! Pairing: commands 5 (`enterPair`) and 6 (`getPairState`) of the 16-byte
//! frame.
//!
//! These live in the **OEM SDK / Compx** command set, not in the CH585 64-byte
//! frame: the vendor implements `enterPair`/`getPairState` on the `XA` enum
//! (`re/vendor/bundle.pretty.js:78712-78747`) and an independent project
//! documents the same payload (`azaek/hrtz docs/PROTOCOL.md:49-50`). The CH585
//! 64-byte frame keeps its own pairing gap; this module does not close it.
//!
//! ## Frame
//!
//! ```text
//! [0]     cmd        5 = enter pair, 6 = pairing status
//! [1]     status     0 in a request
//! [2..4]  addr       big-endian, 0 for pairing
//! [4]     len        2  ← declared, see the flag below
//! [5..15] payload
//! [15]    crc        (0x55 - sum(b0..b15) - 0x08) & 0xFF
//! ```
//!
//! Report ID 8 stays outside the buffer ([`crate::REPORT_ID`]).
//!
//! ## The vendor writes three bytes and declares two
//!
//! `enterPair` sets `n[4] = 2` and `n[7] = cid & 255`
//! (`re/vendor/bundle.pretty.js:78721`). With the payload starting at byte 5 and
//! `len = 2`, the declared payload is bytes 5..7 (`00 00`) while the CID sits at
//! byte 7, **outside** the declared length. Both the Epomaker app and the
//! Zaopin app do it, so [`enter_pair`] reproduces it literally: changing
//! `len` to 3 would be a guess, not a reading
//! (`re/analysis/upstream/REPORT.md` (7), flag (a)).
//!
//! The reply to command 6 carries the state in byte 5 — `1` pairing, `2`
//! failed, `3` paired — and the remaining seconds in byte 6
//! (`azaek/hrtz docs/PROTOCOL.md:50`; `re/vendor/bundle.pretty.js:78757`).

use crate::error::Error;
use crate::frame::{checksum, Frame, Request, Response, FRAME_LEN};
use crate::opcodes::Cmd;
use crate::status::Pairing;

/// Build the literal `enterPair` frame for one product CID.
///
/// `azaek/hrtz docs/PROTOCOL.md:49` — "len 2. The vendor app sends
/// `[0]=0 [1]=0 [2]=CID`"; `re/vendor/bundle.pretty.js:78712-78747` —
/// `n[0]=DongleEnterPair; n[4]=2; n[7]=cid&255; n[15]=crc`.
///
/// A CID of 0 is the "any mouse of this brand" form the vendor app uses when
/// the user has not picked a model.
pub fn enter_pair(cid: u8) -> Frame {
    let mut frame = [0u8; FRAME_LEN];
    frame[0] = Cmd::DongleEnterPair.as_u8();
    frame[4] = 2; // declared payload length, exactly as `n[4] = 2`
    frame[5] = 0;
    frame[6] = 0;
    frame[7] = cid; // CID outside the declared length — reproduced, not fixed
    frame[15] = checksum(&frame);
    frame
}

/// `enterPair` with CID 0: pair with any mouse of the brand.
///
/// Same bytes as [`enter_pair`] with `cid = 0`
/// (`azaek/hrtz docs/PROTOCOL.md:49` — "0,0 = any").
pub fn enter_pair_any() -> Frame {
    enter_pair(0)
}

/// The `GetPairState` request (command 6, no payload).
///
/// `azaek/hrtz docs/PROTOCOL.md:50`; `re/vendor/bundle.pretty.js:78737`.
pub fn pair_state_request() -> Result<Frame, Error> {
    Request::new(Cmd::GetPairState).encode()
}

/// Decode a `GetPairState` reply, requiring the command echo.
///
/// Byte 5 = `1` pairing / `2` failed / `3` paired, byte 6 = seconds left
/// (`re/vendor/bundle.pretty.js:78737-78760`).
pub fn decode_pair_state(frame: &Frame) -> Result<Pairing, Error> {
    Pairing::parse(&Response::parse_echo(frame, Cmd::GetPairState)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::seal;

    #[test]
    fn enter_pair_declares_two_and_writes_three_bytes() {
        let frame = enter_pair(0x3E);
        assert_eq!(frame[0], 5);
        assert_eq!(frame[4], 2, "len stays 2, as the vendor writes it");
        assert_eq!(frame[7], 0x3E, "CID at byte 7, outside the declared length");
        assert_eq!(frame[5..7], [0, 0]);
        assert_eq!(frame[15], checksum(&frame));
        // The checksum covers bytes 0..15 with the report ID folded in as -8.
        assert_eq!(
            frame[15],
            (0x55u8)
                .wrapping_sub(frame[..15].iter().fold(0, |a, b| a.wrapping_add(*b)))
                .wrapping_sub(0x08)
        );
    }

    #[test]
    fn any_brand_is_cid_zero() {
        assert_eq!(enter_pair_any(), enter_pair(0));
    }

    #[test]
    fn pair_state_reply_decodes_the_three_states() {
        for (byte, expected) in [
            (1u8, crate::status::PairState::Pairing),
            (2, crate::status::PairState::Fail),
            (3, crate::status::PairState::Success),
        ] {
            let mut reply = [0u8; FRAME_LEN];
            reply[0] = Cmd::GetPairState.as_u8();
            reply[4] = 2;
            reply[5] = byte;
            reply[6] = 9;
            let reply = seal(reply);
            let pairing = decode_pair_state(&reply).unwrap();
            assert_eq!(pairing.state, expected);
            assert_eq!(pairing.remaining_seconds, 9);
        }
    }

    #[test]
    fn pair_state_request_is_command_six_without_payload() {
        let frame = pair_state_request().unwrap();
        assert_eq!(frame[0], 6);
        assert_eq!(frame[4], 0);
    }
}
