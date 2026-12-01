//! The small configuration commands: profile, debounce, keyboard options,
//! sleep timers, report rate, auto-OS, firmware revision and the factory reset.
//!
//! Every pair here is `SET = GET & 0x7F` inside one family, and the two families
//! disagree on more than the opcode: yc500 puts the debounce value in byte 2 and
//! has no report-rate command at all, while gen2 keeps it in byte 1 and spells
//! the keyboard options as five fields instead of a bitfield.
//!
//! # Vendor sources
//!
//! Line numbers are the beautified classes the HE65 V2 inherits:
//! `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js` (gen2, `rongyuan-v1`
//! base) and `re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js` (yc500 base).
//! Each is the *pre-seal* array the vendor hands to `sendMsg(t, Bit7)`, which
//! pads to 64 bytes and writes `0xFF - sum(0..=6)` at byte 7.
//!
//! | command | yc500 | gen2 | request after the opcode | source |
//! |---|---|---|---|---|
//! | `SET_PROFILE` | `0x05` | `0x04` | `[profile]` | ycbase `283-287`, base `167-171` |
//! | `SET_DEBOUNCE` | `0x11` | `0x06` | `[0, value]` / `[value]` | ycbase `169-170`, base `179-180` |
//! | `SET_KBOPTION` | `0x06` (silent) | `0x09` | `[os, fn, anti, rt/25, wasd]` | base `1230-1233` |
//! | `SET_SLEEPTIME` | `0x12` | `0x11` | four LE16 at bytes 8..16 | yc500 `37-47`, base `187-196` |
//! | `SET_REPORT` | — | `0x03` | `[0, index]` | base `1381-1411` |
//! | `SET_AUTOOS` | `0x17` | `0x17` | `[0|1]` | base `1432-1437` |
//! | `REVISION` | `0x80` | `0x80` | bare; reply LE16 at 1..3 | ycbase `159-165`, base `137-144` |
//! | reset | `0x02` | `0x01` | bare, all other bytes zero | ycbase `416-419`, base `120-126` |
//!
//! The keyboard-option *setter* is gen2 only on purpose: the yc500 base defines
//! `setKBOption = async t => !1` and `getKBOption = async () => {}`
//! (`ycbase_f756a515.pretty.js:319-320`), so any yc500 payload would be
//! invention. [`encode_set_kboption`] refuses that family instead.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{frame_with, seal, ChecksumSlot, Report};
use crate::opcodes::Family;
use crate::read::{build, classify_echo, Framing, KbOption, ReportRate, SleepTime};

/// Byte 8 of a sleep-time frame: the first LE16 of the four.
pub const SLEEP_FIRST: usize = 8;
/// Bytes 8..16 carry the four timers; byte 7 is the checksum of 0..=6 only.
pub const SLEEP_LAST: usize = 16;

// ---------------------------------------------------------------------------
// Profile
// ---------------------------------------------------------------------------

/// `SET_PROFILE` — the active layer/profile, one byte.
///
/// yc500 `new Uint8Array([5, t])` (`ycbase_f756a515.pretty.js:286`), gen2
/// `e[0] = 4, e[1] = t` of an 8-byte array (`base_1ce4de03.pretty.js:167-171`).
pub fn encode_set_profile(family: Family, profile: u8) -> Result<Report, Error> {
    build(family.profile_set(), &[profile], Framing::Classic)
}

// ---------------------------------------------------------------------------
// Debounce
// ---------------------------------------------------------------------------

/// `SET_DEBOUNCE` — the value's byte differs by family.
///
/// gen2: `e[1] = t` (`base_1ce4de03.pretty.js:179-180`). yc500:
/// `new Uint8Array([17, 0, t])` (`ycbase_f756a515.pretty.js:170`), i.e. the
/// value sits in byte 2 — the same offset its getter reads
/// (`ycbase_f756a515.pretty.js:171-174`).
pub fn encode_set_debounce(family: Family, value: u8) -> Result<Report, Error> {
    match family {
        Family::Yc500 => build(family.debounce_set(), &[0, value], Framing::Classic),
        Family::Gen2 => build(family.debounce_set(), &[value], Framing::Classic),
    }
}

// ---------------------------------------------------------------------------
// Keyboard options
// ---------------------------------------------------------------------------

/// `SET_KBOPTION` — five fields, gen2 only.
///
/// `e[1] = mac?1 : ios?2 : android?3 : 0` (`base_1ce4de03.pretty.js:1230`),
/// `e[2] = fnIndex`, `e[3] = 防误触开关`, `e[4] = RTStab / 25`,
/// `e[5] = WASDSwap ? 1 : 0` (`1230-1233`). The yc500 base has no setter
/// (`ycbase_f756a515.pretty.js:319`), so this refuses [`Family::Yc500`] rather
/// than sending a field layout that family never reads.
pub fn encode_set_kboption(family: Family, option: &KbOption) -> Result<Report, Error> {
    if family != Family::Gen2 {
        return Err(Error::Layout(
            "yc500 setKBOption is empty in the vendor base (ycbase_f756a515.pretty.js:319)"
                .to_string(),
        ));
    }
    if option.rt_stab > 125 || option.rt_stab % 25 != 0 {
        return Err(Error::Range {
            what: "RT stability (multiples of 25 ms)",
            value: option.rt_stab as u16,
            max: 125,
        });
    }
    let fields = [
        option.system.vendor_byte(),
        option.fn_index,
        u8::from(option.anti_mistouch),
        option.rt_stab / 25,
        u8::from(option.wasd_swap),
    ];
    build(family.options_set(), &fields, Framing::Classic)
}

// ---------------------------------------------------------------------------
// Sleep timers
// ---------------------------------------------------------------------------

/// `SET_SLEEPTIME` — four LE16 minutes at bytes 8..16, identical in both
/// families apart from the opcode (`base_1ce4de03.pretty.js:187-196`,
/// `yc500_a44a7b2b.pretty.js:37-47`).
///
/// The bytes land *after* the checksum slot, so `0xFF - sum(0..=6)` does not
/// cover them; the vendor's own arrays rely on that too.
pub fn encode_set_sleeptime(family: Family, sleep: &SleepTime) -> Result<Report, Error> {
    let mut frame = frame_with(family.sleep_set(), &[]);
    frame[SLEEP_FIRST..SLEEP_FIRST + 2].copy_from_slice(&sleep.time_bt.to_le_bytes());
    frame[SLEEP_FIRST + 2..SLEEP_FIRST + 4].copy_from_slice(&sleep.time_24.to_le_bytes());
    frame[SLEEP_FIRST + 4..SLEEP_FIRST + 6].copy_from_slice(&sleep.deep_bt.to_le_bytes());
    frame[SLEEP_FIRST + 6..SLEEP_LAST].copy_from_slice(&sleep.deep_24.to_le_bytes());
    Ok(seal(frame, ChecksumSlot::Byte7))
}

// ---------------------------------------------------------------------------
// Report rate
// ---------------------------------------------------------------------------

/// `SET_REPORT` (`0x03`) — gen2 only, index at byte 2 with byte 1 zero
/// (`base_1ce4de03.pretty.js:1381-1411`).
///
/// yc500 has no report-rate command in its base class at all, so this refuses
/// that family with [`Error::Layout`] instead of borrowing gen2's number.
pub fn encode_set_report_rate(family: Family, rate: ReportRate) -> Result<Report, Error> {
    if family != Family::Gen2 {
        return Err(Error::Layout(
            "yc500 has no report-rate command: SET_REPORT 0x03 appears only in the gen2 base"
                .to_string(),
        ));
    }
    let (set, _) = family.report_rate().ok_or(Error::Layout(
        "this family has no report-rate pair".to_string(),
    ))?;
    build(set, &[0, rate.index()], Framing::Classic)
}

// ---------------------------------------------------------------------------
// Auto-OS
// ---------------------------------------------------------------------------

/// `SET_AUTOOS` (`0x17`): `e[1] = t ? 1 : 0` (`base_1ce4de03.pretty.js:1432-1437`).
pub fn encode_set_auto_os(enabled: bool) -> Result<Report, Error> {
    build(0x17, &[u8::from(enabled)], Framing::Classic)
}

/// `GET_AUTOOS` (`0x97`) reply: `e[1] === 1` (`base_1ce4de03.pretty.js:1438-1443`).
pub fn decode_auto_os(reply: &[u8]) -> Result<bool, Error> {
    let (_, base) = classify_echo(reply, 0x97)?;
    crate::read::field(reply, base, 1).map(|f| f[0] == 1)
}

// ---------------------------------------------------------------------------
// Revision
// ---------------------------------------------------------------------------

/// `REVISION` (`0x80`), bare request — `getRFVersion`
/// (`base_1ce4de03.pretty.js:137-144`) and the yc500 `getUSBVersion` on the
/// same number (`ycbase_f756a515.pretty.js:159-165`).
pub fn encode_revision(family: Family, framing: Framing) -> Result<Report, Error> {
    build(family.revision(), &[], framing)
}

/// `0x80` reply: the echoed opcode at byte 0 and a LE16 firmware word at 1..3
/// (`e[2] << 8 | e[1]`, `base_1ce4de03.pretty.js:141-143`).
///
/// Zero is a real answer for this family: the vendor returns `undefined`
/// (i.e. "unknown") when the word is zero, and the HE65 V2 over cable is
/// documented as answering zeros.
pub fn decode_revision(reply: &[u8]) -> Result<u16, Error> {
    let (_, base) = classify_echo(reply, 0x80)?;
    let f = crate::read::field(reply, base, 2)?;
    Ok(u16::from_le_bytes([f[0], f[1]]))
}

// ---------------------------------------------------------------------------
// Reset
// ---------------------------------------------------------------------------

/// The factory reset, `0x01` (gen2) / `0x02` (yc500).
///
/// gen2 builds a 64-byte array with only byte 0 set and waits 2 s
/// (`base_1ce4de03.pretty.js:120-126`); yc500 sends the 1-byte array `[2]`
/// (`ycbase_f756a515.pretty.js:416-419`). Both go through `sendMsg(t, Bit7)`,
/// so the frame on the wire is the opcode, five zero bytes, the checksum and
/// then padding — which is what this returns.
///
/// **Destructive**: it erases the board's configuration. The acceptance proofs
/// refuse this opcode; it is here so a *deliberate* reset has a typed frame and
/// a test instead of a hand-built array.
pub fn encode_reset(family: Family) -> Report {
    let frame = frame_with(family.reset(), &[]);
    seal(frame, ChecksumSlot::Byte7)
}

/// A decoded revision word, so a caller never mistakes "0" for a decode failure.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision(pub u16);

impl Revision {
    /// The vendor's `i !== 0` guard: a zero word means "no answer".
    pub fn is_reported(self) -> bool {
        self.0 != 0
    }
}
