//! The magnetic-axis control block: stream toggle, the two calibrations, and
//! the yc500 per-key sensitivity mode.
//!
//! Four commands, all `SET`, all one byte of body:
//!
//! | command | opcode | body | source |
//! |---|---|---|---|
//! | `SET_MAGNETISM_REPOR` | `0x1B` | `[0|1]` | `1ce4de03.js@31536`, `a44a7b2b.js@15551` |
//! | `SET_MAGNETISM_CAL` | `0x1C` | `[0|1]` | `1ce4de03.js@31719`, `a44a7b2b.js@15765` |
//! | `SET_MAGNETISM_MAXIMUM_CALIBRATION` | `0x1E` | `[0|1]` | `1ce4de03.js@31907`, `a44a7b2b.js@15982` |
//! | `SET_KEY_MAGNETISM_MODE` | `0x1D` | `[0..=3]` | `a44a7b2b.js@27044` |
//!
//! The vendor builds an 8-byte `Uint8Array`, writes the opcode at byte 0 and
//! `Number(t)` at byte 1, and hands it to `sendMsg(t, Bit7)`; byte 7 is
//! therefore the checksum of bytes 0..=6 and bytes 2..6 are zero.
//!
//! # Why these frames are separated from `magnetic`
//!
//! [`crate::magnetic`] models the **value** block (`0xE5`/`0x65`, 2 bytes per
//! key) — the only magnetic command proved on the HE65 V2. This module models
//! the **control** commands, none of which was ever sent to a board from this
//! repository. `0x1C` and `0x1E` start a two-second calibration sweep on the
//! firmware (the vendor sleeps after sending, `1ce4de03.js@31719`): a wrong or
//! half-finished sweep leaves the key without a usable travel range, so the
//! CLI treats every frame here as plan-first and requires `--yes`.
//!
//! # The `0x9B/0x9C/0x9E` reads
//!
//! These are *not* builders in this module. `0x9C`/`0x9E` are the yc500 table's
//! own `GET_MAGNETISM_CAL`/`GET_MAGNETISM_CALMAX` (`a44a7b2b.js@156`, `@158`);
//! `0x9B` for the stream state exists in neither table and stays a
//! [`crate::read::Confidence::Guess`] in [`crate::read`].

use crate::error::Error;
use crate::frame::Report;
use crate::opcodes::Family;
use crate::read::{build, Framing};

/// `SET_MAGNETISM_REPOR` — live travel stream on/off.
pub fn encode_report_stream(family: Family, enabled: bool) -> Result<Report, Error> {
    build(
        family.magnetism_report_set(),
        &[u8::from(enabled)],
        Framing::Classic,
    )
}

/// `SET_MAGNETISM_CAL` — minimum-travel calibration. The vendor toggles it to
/// `1`, waits, and toggles it back to `0`.
pub fn encode_calibrate_min(family: Family, enabled: bool) -> Result<Report, Error> {
    build(
        family.magnetism_cal_set(),
        &[u8::from(enabled)],
        Framing::Classic,
    )
}

/// `SET_MAGNETISM_MAXIMUM_CALIBRATION` — maximum-travel calibration.
pub fn encode_calibrate_max(family: Family, enabled: bool) -> Result<Report, Error> {
    build(
        family.magnetism_cal_max_set(),
        &[u8::from(enabled)],
        Framing::Classic,
    )
}

/// The four named sensitivity modes the yc500 firmware accepts
/// (`a44a7b2b.js@27044`: `"comfort"|"sensitive"|"gaming"|"custom"`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum KeyMagnetismMode {
    Comfort,
    Sensitive,
    Gaming,
    Custom,
}

impl KeyMagnetismMode {
    pub fn code(self) -> u8 {
        match self {
            KeyMagnetismMode::Comfort => 0,
            KeyMagnetismMode::Sensitive => 1,
            KeyMagnetismMode::Gaming => 2,
            KeyMagnetismMode::Custom => 3,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => KeyMagnetismMode::Comfort,
            1 => KeyMagnetismMode::Sensitive,
            2 => KeyMagnetismMode::Gaming,
            3 => KeyMagnetismMode::Custom,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            KeyMagnetismMode::Comfort => "comfort",
            KeyMagnetismMode::Sensitive => "sensitive",
            KeyMagnetismMode::Gaming => "gaming",
            KeyMagnetismMode::Custom => "custom",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text.trim().to_ascii_lowercase().as_str() {
            "comfort" => KeyMagnetismMode::Comfort,
            "sensitive" => KeyMagnetismMode::Sensitive,
            "gaming" => KeyMagnetismMode::Gaming,
            "custom" => KeyMagnetismMode::Custom,
            _ => return None,
        })
    }
}

/// `SET_KEY_MAGNETISM_MODE` — yc500 only. gen2 answers
/// [`Error::Layout`] because `0x1D` is not in its 47-command table at all.
pub fn encode_key_mode(family: Family, mode: KeyMagnetismMode) -> Result<Report, Error> {
    let opcode = family.key_magnetism_mode_set().ok_or_else(|| {
        Error::Refused(
            "gen2 has no SET_KEY_MAGNETISM_MODE: 0x1D is absent from base_1ce4de03's table"
                .to_string(),
        )
    })?;
    build(opcode, &[mode.code()], Framing::Classic)
}

/// `GET_KEY_MAGNETISM_MODE` (`0x9D`) reply: byte 1 is the mode, 0..=3
/// (`a44a7b2b.js@932`: `switch (t[1])`). Anything else is not a mode the
/// vendor knows, so it is refused instead of being clamped.
pub fn decode_key_mode(family: Family, reply: &[u8]) -> Result<KeyMagnetismMode, Error> {
    let opcode = family.key_magnetism_mode_get().ok_or_else(|| {
        Error::Refused(
            "gen2 has no GET_KEY_MAGNETISM_MODE: 0x9D is absent from base_1ce4de03's table"
                .to_string(),
        )
    })?;
    let (_, base) = crate::read::classify_echo(reply, opcode)?;
    let code = crate::read::field(reply, base, 1)?[0];
    KeyMagnetismMode::from_code(code).ok_or(Error::Range {
        what: "key magnetism mode",
        value: code as u16,
        max: 3,
    })
}
