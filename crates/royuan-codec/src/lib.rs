//! `royuan-codec` — typed encoders and decoders for the ROYUAN HID protocol.
//!
//! Two command families share this wire format and collide on opcodes, so every
//! encoder takes the [`Family`] explicitly; nothing here guesses from a USB ID.
//!
//! Wire facts this crate encodes (all from the public protocol document and,
//! where it is silent, from the vendor's own JavaScript):
//!
//! * Feature reports are 64 bytes, report ID 0. Commands are 9-byte frames
//!   padded with zeros into that report (bytes 9..63 are always zero here).
//! * Checksum is `0xFF - (sum & 0xFF)`: byte 7 for app-mode commands, byte 8 for
//!   `SET_LEDPARAM` / `SET_SLEDPARAM`.
//! * A keymap slot is 4 bytes; byte 0 is the type tag.
//! * Keymaps are bulk-written as page packets carrying 56 payload bytes at
//!   offset 8. yc500 sends 9 pages (`[profile, 0xF8, 1, page]`), gen2 sends 10
//!   (`[profile, 0xFF, page, len, last, os]`).
//!
//! Nothing in this crate touches a HID device: it only produces and parses byte
//! strings, which is what makes every shaped packet testable against a fixture.

pub mod error;
pub mod frame;
pub mod json;
pub mod keymap;
pub mod led;
pub mod macro_blob;
pub mod opcodes;
pub mod per_key;
pub mod read;
pub mod receiver;

pub use error::Error;
pub use frame::{checksum_bit7, checksum_bit8, ChecksumSlot, Report, COMMAND_LEN, REPORT_LEN};
pub use keymap::{KeySlot, KeymapPage, Layer, LayerKind, MacroMode, Special, SlotMeaning};
pub use led::{LedFlags, LedParam, Rgb, Speed};
pub use macro_blob::{Macro, MacroPage, MacroStep};
pub use opcodes::{Family, Os, RelayTarget};
pub use per_key::{Block, LayerHeader, LayerPage, Layout, LedPage};
pub use read::{
    build as build_read, read_plan, Candidate, Confidence, DeviceInfo, Framing, KbOption,
    MatrixPage, ReadCommand, ReadStep, ReplyLayout, ReportRate, Shape, SleepTime, Target, Variant,
};
pub use receiver::ReceiverStatus;
