//! Error type shared by every layer of the codec.
//!
//! All variants are `Clone + PartialEq` so tests can assert on the exact
//! failure instead of matching strings.

/// Everything that can go wrong while building, decoding or reassembling a
/// VIA report. Decoding is strict: a report whose command byte is `0xFF`
/// becomes [`crate::Response::Unhandled`], which is a *value*, not an error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("report must be 32 bytes, or 33 with the report ID prefix, got {0}")]
    WrongLength(usize),

    #[error("unexpected report ID {0:#04x}; VIA raw HID uses report ID 0")]
    WrongReportId(u8),

    #[error("unknown VIA command ID {0:#04x}")]
    UnknownCommand(u8),

    #[error("unknown keyboard value ID {0:#04x}")]
    UnknownKeyboardValue(u8),

    #[error("keyboard value {value:#04x} cannot be written with SET_KEYBOARD_VALUE")]
    ValueNotWritable { value: u8 },

    #[error("payload of {len} bytes exceeds the {max}-byte limit")]
    PayloadTooLong { len: usize, max: usize },

    #[error("payload of {len} bytes is shorter than the {need} bytes required")]
    PayloadTooShort { len: usize, need: usize },

    #[error("field write at {index}..{end} escapes the 32-byte report")]
    OutOfRange { index: usize, end: usize },

    #[error("chunk size {size} exceeds the {max}-byte data window")]
    ChunkTooLarge { size: usize, max: usize },

    #[error("buffer of {total} bytes exceeds the 16-bit offset limit of {max}")]
    BufferTooLarge { total: usize, max: usize },

    #[error(
        "invalid geometry: {layers} layers, {rows} rows, {cols} cols \
         (limits {max_layers}/{max_rows}/{max_cols})"
    )]
    InvalidGeometry {
        layers: u8,
        rows: u8,
        cols: u8,
        max_layers: u8,
        max_rows: u8,
        max_cols: u8,
    },

    #[error(
        "reply {index} does not match its chunk: expected offset {expected_offset} \
         len {expected_len}, got {got}"
    )]
    ReplyMismatch {
        index: usize,
        expected_offset: u16,
        expected_len: u8,
        got: String,
    },

    #[error("expected {expected} replies, got {got}")]
    ReplyCount { expected: usize, got: usize },

    #[error("data length {len} does not match the plan's {expected} bytes")]
    LengthMismatch { len: usize, expected: usize },

    #[error("command {command:#04x} was not echoed back unchanged")]
    EchoMismatch { command: u8 },

    #[error("slot out of range: layer {layer}, row {row}, col {col}")]
    SlotOutOfRange { layer: u8, row: u8, col: u8 },

    #[error("protocol version {version:#06x} is older than the required {minimum:#06x}")]
    ProtocolTooOld { version: u16, minimum: u16 },
}
