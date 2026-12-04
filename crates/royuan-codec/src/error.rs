//! Errors. Every decoder fails with a reason rather than guessing.

use crate::frame::REPORT_LEN;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("report is {0} bytes, expected {REPORT_LEN}")]
    ReportLength(usize),

    #[error("unexpected opcode {got:#04x}, expected {expected:#04x}")]
    Opcode { got: u8, expected: u8 },

    #[error("checksum mismatch: frame carries {found:#04x}, bytes give {expected:#04x}")]
    Checksum { found: u8, expected: u8 },

    #[error("unexpected header byte {index}: {got:#04x}, expected {expected:#04x}")]
    Header {
        index: usize,
        got: u8,
        expected: u8,
    },

    #[error("{what} {value} out of range (max {max})")]
    Range {
        what: &'static str,
        value: u16,
        max: u16,
    },

    #[error("payload is {0} bytes, a bulk page carries at most 56")]
    Payload(usize),

    #[error("animation has {got} frame(s); the vendor refuses a GIF with fewer than {min}")]
    FrameCount { got: u8, min: u8 },

    #[error("colour buffer is {got} bytes; this command takes at most {max} (one RGB triple per matrix slot)")]
    ColourBuffer { got: usize, max: usize },

    #[error("entry list is {0} bytes, a layer is exactly 512")]
    LayerLength(usize),

    #[error("macro blob is {0} bytes, a slot holds at most 256")]
    MacroLength(usize),

    #[error("macro blob is truncated at byte {0}")]
    MacroTruncated(usize),

    #[error("userpic picture is {got} bytes; {family} takes exactly {expected}")]
    UserPicLength {
        family: &'static str,
        got: usize,
        expected: usize,
    },

    #[error("slot index {0} is out of range")]
    Slot(u8),

    #[error("LED effect id {id} is outside the {family} mode table ({allowed})")]
    EffectOutOfRange {
        id: u8,
        family: &'static str,
        allowed: &'static str,
    },

    #[error("side-light effect {effect} has no id on the {family} side-light table")]
    EffectUnavailable {
        effect: &'static str,
        family: &'static str,
    },

    #[error("LED layout: {0}")]
    Layout(String),

    #[error("{0}")]
    Refused(String),

    #[error("no per-key LED layout is known for this board: {0}")]
    NoLayout(String),

    #[error("json: {0}")]
    Json(String),
}
