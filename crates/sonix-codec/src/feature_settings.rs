//! Family-B sleep timer, RTC/clock sync, and the only device-state readback
//! upstream establishes.
//!
//! ## Sleep
//!
//! `docs/MACOS-800A.md:40` — "Sleep timer | Never / 1 / 5 / 30 minutes".
//! The session is `04 18` → `04 17` (sub 1, value 1) → data → `04 02` → `04 F0`
//! (`docs/MACOS-800A.md:64-67`, `legacy.rs:90-106,233-236`). The data packet
//! carries the step at byte 8 and `AA 55` at 62–63.
//!
//! ## Clock
//!
//! `04 18` → `04 28` (value 1) → data → `04 02`
//! (`ai-docs/hid-protocol.md:586-621`). The data packet is
//! `00 01 5A yy month day hour minute second 00 weekday` with `AA 55` at
//! 62–63 (`:604-621`, `docs/MACOS-800A.md:66-67`). The same `01 5A yy…` core
//! is what the family-A web driver sends as command 52, which is why the field
//! order is considered settled (`commands/clock.rs:1-10`).
//!
//! ### Family A clock — command 52, transcribed
//!
//! Family A (`AA 55` framing) sets the same RTC through
//! `SET_TEMPORARY_COMMAND_DATA` = 52 (`re/vendor/bundle.pretty.js:101405`)
//! with a 10-byte payload built by `OI` (`:102657-102672`):
//!
//! ```text
//! 0x5A, 0x01, 0x5A, year % 100, month 1..12, day, hour, minute, second, weekday 0..6
//! ```
//!
//! The payload lands at byte 8 of the frame (`SF`, `:101314-101319`, `c.set(r, 8)`),
//! the frame's length byte is the `xF` default `contentSize` of **24** — not the
//! 10 bytes of payload (`xF`, `:101257-101263`) — and byte 6 carries the
//! last-packet flag. [`web_clock_packet`] reproduces those three details
//! exactly; the golden test pins the 64 bytes.
//!
//! ### Family A sleep — not determined, and not invented
//!
//! The family-A command table (`kF`, `re/vendor/bundle.pretty.js:101371-101438`,
//! read in full: 1, 2, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 27, 28, 29, 30,
//! 31, 33, 34, 35, 36, 37, 38, 39, 40, 42, 43, 45, 46, 48, 49, 50, 51, 52, 53,
//! 54, 55, 59, 60, 61, 64, 65, 66, 77, 79, 80, 81, 96, 100…106, 128…134, 144,
//! 250…253) has **no sleep command**; the only timer-ish entries are 52 (the
//! clock above) and 53 (`SET_MUSIC_DATA`). `re/analysis/upstream/src/
//! ak820-PROTOCOL.md` documents the family-A transport and its command subset in
//! full and has no sleep section (the only hit for "sleep" is the feature-family
//! table at line 32, marked "Partially decoded | gohv feature layout (legacy)").
//! `grep -n "SET_SLEEPTIME\|SLEEP_TIME\|sleepTime" re/vendor/bundle.pretty.js`
//! hits only the mouse/Royuan/HFD classes (`:43768`, `:43808`, `:74591`,
//! `:78344`, `:99857`) — none of them speaks `AA 55`.
//!
//! So [`web_sleep_packet`] returns [`Error::Unsupported`]: the semantic is
//! **undetermined**, and a guessed byte would be a write of unknown meaning to
//! the keyboard's flash.
//!
//! ## Device information: there is none for family B
//!
//! This is a finding, not an omission. `ai-docs/hid-protocol.md:142-155`
//! documents the protocol as write-only: "The keyboard does not support
//! reading back its current configuration … no dedicated 'read current
//! settings' command exists in the protocol." `ai-docs/device-info.md` (all 89
//! lines) only records VID/PID/product strings from the vendor XML, never a
//! HID query, and `docs/MACOS-800A.md:41-42` records battery as the single
//! readable value. `docs/HANDOFF.md:46-49` says the same for the whole FF13
//! profile: onboard tables, macros and knob binding "are not decoded for
//! FF13". So [`FEATURE_DEVICE_INFO_SUPPORTED`] is `false`, and the only
//! reply-derived state this module decodes is the COMMIT reply's mode/state
//! pair, which the protocol document does print
//! (`ai-docs/hid-protocol.md:134-140`).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::frame::{ControlFrame, Trailer, WebFrame, PACKET_LEN};

/// Clock-sync init command. `ai-docs/hid-protocol.md:598`.
pub const FEATURE_CMD_CLOCK: u8 = 0x28;

/// Function-settings init command; sleep rides on it.
///
/// `docs/MACOS-800A.md:64-65` — "Sleep uses `18`, `17(sub=1,value=1)`";
/// `ai-docs/ghidra-functions.md:45` — `FUN_00414230` sends "FN switch, sleep
/// time, key response time. Commands: 04 18, 04 17, 00 01, 04 02."
pub const FEATURE_CMD_FUNCTION: u8 = 0x17;

/// Subcommand of the function-settings preamble.
pub const FEATURE_FUNCTION_SUBCOMMAND: u8 = 0x01;

/// Magic byte at data offset 2 of the clock packet.
/// `ai-docs/hid-protocol.md:610`.
pub const FEATURE_CLOCK_MAGIC: u8 = 0x5A;

/// Profile slot the clock packet carries at offset 1.
/// `ai-docs/hid-protocol.md:609` — "1 | profile | 1 (profile number)".
pub const FEATURE_CLOCK_PROFILE: u8 = 0x01;

/// **Family B exposes no device-info query.** See the module docs.
///
/// `ai-docs/hid-protocol.md:142-155`, `ai-docs/device-info.md` (no HID path),
/// `docs/HANDOFF.md:46-49`. Battery (`20 01`) remains the only readable
/// device value; it lives in [`crate::device_info::decode_feature_battery`].
pub const FEATURE_DEVICE_INFO_SUPPORTED: bool = false;

/// Sleep steps the firmware accepts, as `(minutes, code)`.
///
/// `docs/MACOS-800A.md:40`; `legacy.rs:90-101` — 0 → 0, 1 → 1, 5 → 2, 30 → 3.
pub const SLEEP_STEPS: [(u8, u8); 4] = [(0, 0), (1, 1), (5, 2), (30, 3)];

/// Map a minute count to the firmware step, rejecting anything else.
///
/// The vendor offers four fixed choices, so 10 minutes is a caller bug rather
/// than something to round.
pub fn sleep_step(minutes: u8) -> Result<u8> {
    SLEEP_STEPS
        .iter()
        .find(|(m, _)| *m == minutes)
        .map(|(_, code)| *code)
        .ok_or(Error::OutOfRange {
            field: "sleep minutes (0, 1, 5 or 30)",
            value: u32::from(minutes),
            max: 30,
        })
}

/// The `04 17` preamble: `04 17 01 … 01 00`.
///
/// `legacy.rs:235` — `control_packet(0x17, 1, 1)`.
pub fn sleep_preamble() -> [u8; PACKET_LEN] {
    ControlFrame::new(FEATURE_CMD_FUNCTION, FEATURE_FUNCTION_SUBCOMMAND, 1).into_bytes()
}

/// The sleep data packet: step at byte 8, `AA 55` at 62–63, rest zero.
///
/// `legacy.rs:102-105` (hardware-tested on `0C45:800A`,
/// `docs/MACOS-800A.md:209`) and `docs/MACOS-800A.md:64-67`.
pub fn sleep_data_packet(minutes: u8) -> Result<[u8; PACKET_LEN]> {
    let step = sleep_step(minutes)?;
    let mut packet = ControlFrame::zeroed().into_bytes();
    packet[8] = step;
    Trailer::Aa55.write_at(&mut packet, 62)?;
    Ok(packet)
}

/// The `04 28` preamble: `04 28 00 … 01 00`.
///
/// `ai-docs/hid-protocol.md:602` — "byte[0]=`04`, byte[1]=`28`, byte[8]=`01`";
/// `legacy.rs:276` — `control_packet(0x28, 0, 1)`.
pub fn clock_preamble() -> [u8; PACKET_LEN] {
    ControlFrame::new(FEATURE_CMD_CLOCK, 0, 1).into_bytes()
}

/// A validated wall-clock reading for the keyboard RTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    /// Four-digit year, 2000–2099 (the packet stores `year % 2000`).
    pub year: u16,
    /// 1–12.
    pub month: u8,
    /// 1–31, checked against the month.
    pub day: u8,
    /// 0–23.
    pub hour: u8,
    /// 0–59.
    pub minute: u8,
    /// 0–59.
    pub second: u8,
}

impl Clock {
    /// Validate and build a reading.
    pub fn new(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Result<Self> {
        let c = Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        };
        c.validate()?;
        Ok(c)
    }

    /// Range-check every field, including the month's length.
    pub fn validate(&self) -> Result<()> {
        let bad =
            |field: &'static str, value: u32, max: u32| Error::OutOfRange { field, value, max };
        if !(2000..=2099).contains(&self.year) {
            return Err(bad("clock year", u32::from(self.year), 2099));
        }
        if !(1..=12).contains(&self.month) {
            return Err(bad("clock month", u32::from(self.month), 12));
        }
        let max_day = days_in_month(self.year, self.month);
        if self.day < 1 || self.day > max_day {
            return Err(bad("clock day", u32::from(self.day), u32::from(max_day)));
        }
        if self.hour > 23 {
            return Err(bad("clock hour", u32::from(self.hour), 23));
        }
        if self.minute > 59 {
            return Err(bad("clock minute", u32::from(self.minute), 59));
        }
        if self.second > 59 {
            return Err(bad("clock second", u32::from(self.second), 59));
        }
        Ok(())
    }

    /// Sunday = 0 … Saturday = 6, the numbering the packet uses.
    ///
    /// `ai-docs/hid-protocol.md:618` — "0=Sun, 1=Mon, … 6=Sat". Computed with
    /// Sakamoto's method so no date library is pulled in.
    pub fn day_of_week(&self) -> u8 {
        const SHIFT: [u16; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let mut y = self.year;
        if self.month < 3 {
            y -= 1;
        }
        let idx = usize::from(self.month) - 1;
        ((y + y / 4 - y / 100 + y / 400 + SHIFT[idx] + u16::from(self.day)) % 7) as u8
    }
}

/// Days in `month` of `year`, Gregorian.
fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

/// The clock data packet, weekday derived from the date.
///
/// `00 01 5A yy month day hour minute second 00 weekday`, trailer `AA 55` at
/// 62–63 (`ai-docs/hid-protocol.md:604-621`).
pub fn clock_data_packet(clock: &Clock) -> Result<[u8; PACKET_LEN]> {
    clock_data_packet_with_weekday(clock, clock.day_of_week())
}

/// The clock data packet with an explicit weekday byte.
///
/// Exists because the two upstream implementations disagree: the feature-report
/// port copies the family-A payload and hard-codes `4` at offset 10
/// (`legacy.rs:110-118`, "04 at 10"), while the vendor analysis says offset 10
/// is the day of week and 4 is just what that sample happened to be
/// (`ai-docs/hid-protocol.md:618`). Callers that must reproduce a captured
/// packet can pass the byte they saw; everyone else should use
/// [`clock_data_packet`].
pub fn clock_data_packet_with_weekday(clock: &Clock, weekday: u8) -> Result<[u8; PACKET_LEN]> {
    clock.validate()?;
    if weekday > 6 {
        return Err(Error::OutOfRange {
            field: "clock weekday",
            value: u32::from(weekday),
            max: 6,
        });
    }
    let mut packet = ControlFrame::zeroed().into_bytes();
    packet[0] = 0x00;
    packet[1] = FEATURE_CLOCK_PROFILE;
    packet[2] = FEATURE_CLOCK_MAGIC;
    packet[3] = (clock.year % 2000) as u8;
    packet[4] = clock.month;
    packet[5] = clock.day;
    packet[6] = clock.hour;
    packet[7] = clock.minute;
    packet[8] = clock.second;
    packet[9] = 0x00;
    packet[10] = weekday;
    Trailer::Aa55.write_at(&mut packet, 62)?;
    Ok(packet)
}

/// Parse a clock data packet back into a [`Clock`] (plus its weekday byte).
///
/// Used to verify a capture; the device itself has no read-back for this.
pub fn decode_clock_data_packet(packet: &[u8]) -> Result<(Clock, u8)> {
    if packet.len() < 11 {
        return Err(Error::ShortBuffer {
            needed: 11,
            got: packet.len(),
        });
    }
    if packet[1] != FEATURE_CLOCK_PROFILE || packet[2] != FEATURE_CLOCK_MAGIC {
        return Err(Error::AmbiguousProfile(format!(
            "clock packet magic mismatch: byte1={:02X} byte2={:02X}",
            packet[1], packet[2]
        )));
    }
    let clock = Clock::new(
        2000 + u16::from(packet[3]),
        packet[4],
        packet[5],
        packet[6],
        packet[7],
        packet[8],
    )?;
    Ok((clock, packet[10]))
}

// ---------------------------------------------------------------- família A

/// Family-A command byte that carries the clock: `SET_TEMPORARY_COMMAND_DATA`.
///
/// `re/vendor/bundle.pretty.js:101405` — `SET_TEMPORARY_COMMAND_DATA: 52`;
/// `docs/PROTOCOL.md` calls the same opcode "cmd 52" in the TFT clock section.
pub const WEB_CMD_TEMPORARY_DATA: u8 = 52;

/// Marker byte at payload offsets 0 and 2 of the family-A clock payload.
///
/// `OI` (`re/vendor/bundle.pretty.js:102665`) writes `90` (0x5A) at both, with
/// `1` in between: `[90, 1, 90, yy, mm, dd, hh, mi, ss, weekday]`. The
/// dot-matrix variant (`hI`, `:102247`) uses `58` at offset 0 and the same `90`
/// at offset 2 — a different screen, not this builder.
pub const WEB_CLOCK_MARKER: u8 = 0x5A;

/// Byte 2 of the family-A frame: the `xF` default `contentSize`, **not** the
/// 10-byte payload length.
///
/// `xF = async (e, t) => { let { cmd: n, contentSize: r = 24, … } = t; … }`
/// (`re/vendor/bundle.pretty.js:101257-101263`) and `SF` writes that count at
/// byte 2 (`:101314-101319`). `setTftDateTime` passes no `contentSize`, so the
/// byte is 24.
pub const WEB_TEMPORARY_CONTENT_SIZE: u8 = 24;

/// The family-A clock packet: `AA 34 18 00 00 00 01 00` + 10 payload bytes.
///
/// Payload: `[0x5A, 0x01, 0x5A, year % 100, month, day, hour, minute, second,
/// weekday]` — `OI`, `re/vendor/bundle.pretty.js:102657-102672`. `weekday` is
/// 0..=6 with Sunday = 0 and is passed in, as the vendor does (`if (r < 0 ||
/// r > 6) return …`); [`Clock::day_of_week`] computes it when the caller has
/// no separate value.
pub fn web_clock_packet(clock: &Clock, weekday: u8) -> Result<WebFrame> {
    clock.validate()?;
    if weekday > 6 {
        return Err(Error::OutOfRange {
            field: "clock weekday",
            value: u32::from(weekday),
            max: 6,
        });
    }
    let mut payload = [0u8; 10];
    payload[0] = WEB_CLOCK_MARKER;
    payload[1] = 0x01;
    payload[2] = WEB_CLOCK_MARKER;
    payload[3] = (clock.year % 2000) as u8;
    payload[4] = clock.month;
    payload[5] = clock.day;
    payload[6] = clock.hour;
    payload[7] = clock.minute;
    payload[8] = clock.second;
    payload[9] = weekday;
    WebFrame::new(WEB_CMD_TEMPORARY_DATA, WEB_TEMPORARY_CONTENT_SIZE, 0, &payload, true)
}

/// Why family A has no sleep builder.
///
/// Kept as a string so the refusal is visible in the binary and in
/// `doc`/`Debug` output, not only in a comment.
pub const WEB_SLEEP_UNDETERMINED: &str = "sleep da família A (AA 55) não determinado: a tabela de \
     comandos do perfil A (bundle.pretty.js:101371-101438) não tem comando de sleep — só 52 \
     (relógio) e 53 (SET_MUSIC_DATA) — e ak820-PROTOCOL.md não documenta sleep no perfil AA/55; \
     nenhum byte é inventado";

/// **Family A has no known sleep command.** See [`WEB_SLEEP_UNDETERMINED`].
pub const WEB_SLEEP_SUPPORTED: bool = false;

/// Family-A sleep — always [`Error::Unsupported`], because the layout is not
/// published (see the module docs).
pub fn web_sleep_packet(_minutes: u8) -> Result<WebFrame> {
    Err(Error::Unsupported(WEB_SLEEP_UNDETERMINED))
}

/// Mode/state pair carried by a `04 02` reply.
///
/// `ai-docs/hid-protocol.md:134-140`:
/// ```text
/// Sent:     04 02 00 00 ...
/// Response: 04 02 00 01 07 02 ...   (byte[4..5] = current mode/state)
/// ```
/// The document hedges ("may indicate mode/state"), so this is exposed as raw
/// bytes with no interpretation rather than decoded into an effect name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitState {
    /// Reply byte 4.
    pub mode: u8,
    /// Reply byte 5.
    pub state: u8,
}

/// Decode the mode/state pair out of a COMMIT reply, if it is one.
///
/// Returns `None` for a reply that is not `04 02` with status 1, so a caller
/// cannot mistake a data echo for device state.
pub fn parse_commit_state(reply: &[u8]) -> Option<CommitState> {
    if reply.len() < 6 {
        return None;
    }
    if reply[0] != 0x04 || reply[1] != 0x02 || reply[3] != 0x01 {
        return None;
    }
    Some(CommitState {
        mode: reply[4],
        state: reply[5],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_steps_are_the_four_vendor_choices() {
        assert_eq!(sleep_step(0).unwrap(), 0, "Never");
        assert_eq!(sleep_step(1).unwrap(), 1);
        assert_eq!(sleep_step(5).unwrap(), 2);
        assert_eq!(sleep_step(30).unwrap(), 3);
        for bad in [2u8, 4, 10, 15, 60, 255] {
            assert!(matches!(
                sleep_step(bad),
                Err(Error::OutOfRange {
                    field: "sleep minutes (0, 1, 5 or 30)",
                    ..
                })
            ));
        }
    }

    #[test]
    fn sleep_packets_match_the_documented_bytes() {
        let pre = sleep_preamble();
        assert_eq!(&pre[..3], &[0x04, 0x17, 0x01]);
        assert_eq!(&pre[8..10], &[0x01, 0x00]);
        assert!(pre[3..8].iter().all(|b| *b == 0));
        assert!(pre[10..].iter().all(|b| *b == 0));

        let five = sleep_data_packet(5).unwrap();
        assert_eq!(five[8], 2, "5 minutes is step 2");
        assert_eq!(&five[62..], &[0xAA, 0x55]);
        assert!(five[..8].iter().all(|b| *b == 0));
        assert!(five[9..62].iter().all(|b| *b == 0));

        // Never and 30 minutes are the two ends of the table.
        assert_eq!(sleep_data_packet(0).unwrap()[8], 0);
        assert_eq!(sleep_data_packet(30).unwrap()[8], 3);
    }

    #[test]
    fn clock_preamble_carries_value_one_at_byte_eight() {
        let p = clock_preamble();
        assert_eq!(&p[..3], &[0x04, 0x28, 0x00]);
        assert_eq!(p[8], 0x01);
        assert!(p[3..8].iter().all(|b| *b == 0));
        assert!(p[9..].iter().all(|b| *b == 0));
    }

    #[test]
    fn clock_packet_matches_the_documented_layout() {
        // hid-protocol.md:604-621 example: 2026-11-30 14:05:09, Monday.
        let clock = Clock::new(2026, 11, 30, 14, 5, 9).unwrap();
        let p = clock_data_packet(&clock).unwrap();
        assert_eq!(
            &p[..11],
            &[0x00, 0x01, 0x5A, 26, 11, 30, 14, 5, 9, 0x00, 1],
            "00 01 5A yy month day hour minute second 00 weekday"
        );
        assert_eq!(&p[62..], &[0xAA, 0x55]);
        assert!(p[11..62].iter().all(|b| *b == 0));
    }

    #[test]
    fn clock_round_trips_through_the_packet() {
        for (y, m, d) in [(2026, 1, 1), (2000, 2, 29), (2099, 12, 31)] {
            let clock = Clock::new(y, m, d, 23, 59, 59).unwrap();
            let p = clock_data_packet(&clock).unwrap();
            let (back, weekday) = decode_clock_data_packet(&p).unwrap();
            assert_eq!(back, clock);
            assert_eq!(weekday, clock.day_of_week());
        }
    }

    #[test]
    fn weekday_numbering_is_sunday_zero() {
        // 2026-11-30 was a Monday.
        assert_eq!(Clock::new(2026, 11, 30, 0, 0, 0).unwrap().day_of_week(), 1);
        // 2026-11-29 was a Sunday.
        assert_eq!(Clock::new(2026, 11, 29, 0, 0, 0).unwrap().day_of_week(), 0);
        // 2000-01-01 was a Saturday.
        assert_eq!(Clock::new(2000, 1, 1, 0, 0, 0).unwrap().day_of_week(), 6);
    }

    #[test]
    fn explicit_weekday_can_reproduce_the_port_that_hardcodes_four() {
        let clock = Clock::new(2026, 11, 30, 14, 5, 9).unwrap();
        let vendor = clock_data_packet_with_weekday(&clock, 4).unwrap();
        assert_eq!(vendor[10], 4);
        assert!(clock_data_packet_with_weekday(&clock, 7).is_err());
    }

    #[test]
    fn clock_validation_catches_impossible_dates() {
        assert!(
            Clock::new(2026, 2, 29, 0, 0, 0).is_err(),
            "2026 is not a leap year"
        );
        assert!(Clock::new(2024, 2, 29, 0, 0, 0).is_ok());
        assert!(Clock::new(2026, 4, 31, 0, 0, 0).is_err());
        assert!(Clock::new(1999, 1, 1, 0, 0, 0).is_err());
        assert!(Clock::new(2026, 13, 1, 0, 0, 0).is_err());
        assert!(Clock::new(2026, 1, 1, 24, 0, 0).is_err());
        assert!(Clock::new(2026, 1, 1, 0, 60, 0).is_err());
        assert!(Clock::new(2026, 1, 1, 0, 0, 60).is_err());
        assert!(Clock::new(2026, 1, 0, 0, 0, 0).is_err());
    }

    #[test]
    fn clock_decode_rejects_a_foreign_packet() {
        let mut p = [0u8; 64];
        p[1] = 0x01;
        p[2] = 0x00;
        assert!(decode_clock_data_packet(&p).is_err());
        assert_eq!(
            decode_clock_data_packet(&[0u8; 10]),
            Err(Error::ShortBuffer {
                needed: 11,
                got: 10
            })
        );
    }

    #[test]
    fn commit_state_matches_the_documented_reply() {
        // "Response: 04 02 00 01 07 02 ..."
        let reply = [0x04, 0x02, 0x00, 0x01, 0x07, 0x02];
        assert_eq!(
            parse_commit_state(&reply),
            Some(CommitState { mode: 7, state: 2 })
        );
        // A rejected commit (status FF) is not state.
        assert_eq!(parse_commit_state(&[0x04, 0x02, 0x00, 0xFF, 7, 2]), None);
        // A different command is not state either.
        assert_eq!(parse_commit_state(&[0x04, 0x18, 0x00, 0x01, 7, 2]), None);
        assert_eq!(parse_commit_state(&[0x04, 0x02, 0x00]), None);
    }

    #[test]
    fn family_b_has_no_device_info_query() {
        // hid-protocol.md:142-155 — write-only protocol: no query exists, so
        // the flag and the readback path agree that only battery is readable.
        let info_flag = FEATURE_DEVICE_INFO_SUPPORTED;
        let commit_state_readback = parse_commit_state(&[0x04, 0x02, 0x00, 0x01, 0x07, 0x02]);
        assert!(!info_flag);
        assert!(
            commit_state_readback.is_some(),
            "the commit reply is not info"
        );
    }
}
