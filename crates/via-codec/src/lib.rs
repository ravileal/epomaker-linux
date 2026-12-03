//! `via-codec` — the QMK/VIA raw-HID protocol, as bytes.
//!
//! Ten EPOMAKER boards (Galaxy100, Split70, Split65, Luma84, Luma100, Jade75,
//! LOOP 65, LOOP 75, Moonshadow V2, Cybrix 16) are stock QMK with VIA enabled:
//! USB vendor ID `0x342d`, and the vendor bundle's own constants for them are
//! usage page `0xFF60`, usage `0x61`, 32-byte reports, report ID 0, minimum
//! protocol version 9. That means there is nothing to reverse engineer — the
//! protocol is public, and this crate implements it completely.
//!
//! # What is here
//!
//! | Layer | Type | Purpose |
//! |---|---|---|
//! | framing | [`Report`] | 32-byte report, report ID 0, hidapi buffer translation |
//! | IDs | [`CommandId`], [`KeyboardValueId`], [`ChannelId`] | the spec's constants |
//! | requests | [`Request`] | typed builder per command, `encode`/`decode` |
//! | replies | [`Response`] | typed decoder per command, `encode` for fixtures |
//! | bulk | [`Geometry`], [`Plan`], [`Chunk`] | 28-byte chunking and reassembly |
//! | keycodes | [`Keycode`] | the `u16` slots, big-endian on wire, little-endian in memory |
//! | dry run | [`Simulator`] | in-memory keyboard, no HID |
//!
//! # Wire format
//!
//! ```text
//! byte 0        command ID (0x01..=0x15)
//! bytes 1..31   payload, zero padded
//!              └─ chunked buffer commands use 1..3 for a 16-bit offset,
//!                 3 for the size, 4..31 for 28 data bytes
//! ```
//!
//! QMK answers by modifying the request buffer in place and echoing all 32
//! bytes back, so every reply repeats the request's addressing bytes and write
//! commands reply with an unchanged [`Response::Echo`]. A command the firmware
//! does not know comes back with byte 0 rewritten to `0xFF`
//! ([`Response::Unhandled`]).
//!
//! # Reading a keymap
//!
//! ```
//! use via_codec::{Geometry, Plan, Response, Simulator};
//!
//! let geometry = Geometry::new(2, 2, 3).unwrap(); // 2 layers, 2 rows, 3 cols
//! let mut keyboard = Simulator::new(geometry);
//! let plan = Plan::keymap(&geometry).unwrap();
//!
//! let replies: Vec<_> = plan
//!     .read_requests()
//!     .iter()
//!     .map(|request| keyboard.handle_request(request).unwrap())
//!     .collect();
//! let blob = plan.assemble(&replies).unwrap();
//! assert_eq!(blob.len(), 2 * 2 * 3 * 2); // layers × rows × cols × 2 bytes
//! assert!(matches!(
//!     Response::decode(&replies[0]).unwrap(),
//!     Response::KeymapChunk { offset: 0, .. }
//! ));
//! ```
//!
//! Writing is the mirror image: [`Plan::write_requests`] cuts the blob into
//! 28-byte reports, each of which the firmware echoes back unchanged, giving a
//! free confirmation that the bytes arrived.
//!
//! # Deliberately out of scope
//!
//! * HID I/O — this crate never opens a device; it produces and parses buffers.
//! * Keyboard definition (KLE JSON) parsing and keycode tables.
//! * Vial extensions (`0xFE`/`0xFF` framed, 32-byte but a different protocol).
//! * VIA's lighting *channels* beyond naming them: their value IDs belong to
//!   QMK's `via_qmk_*` modules, not to the transport protocol.
//! * Macro *content* (QMK macro bytecode) — only the buffer transfer is here.
//!
//! # References
//!
//! * VIA specification: <https://www.caniusevia.com/docs/specification>
//! * Reference firmware `quantum/via.c` / `quantum/via.h`:
//!   <https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c>
//! * Host implementation: <https://github.com/the-via/app>

pub mod command;
pub mod error;
pub mod frame;
pub mod keycode;
pub mod plan;
pub mod request;
pub mod response;
pub mod sim;
pub mod via_json;

pub use command::{check_protocol, ChannelId, CommandId, KeyboardValueId};
pub use error::Error;
pub use frame::{
    Report, EPOMAKER_VID, MAX_CUSTOM_DATA, MAX_DATA, MAX_PAYLOAD, RAW_USAGE, RAW_USAGE_PAGE,
    REPORT_ID, REPORT_LEN, WIRE_LEN,
};
pub use keycode::Keycode;
pub use plan::{
    BufferKind, Chunk, Geometry, Plan, BYTES_PER_KEYCODE, MAX_BUFFER_BYTES, MAX_COLS, MAX_LAYERS,
    MAX_ROWS,
};
pub use request::Request;
pub use response::{matrix_row_bytes, Response};
pub use sim::Simulator;
pub use via_json::{CustomKeycode, Definition, Keymap, LayoutEntry, Matrix};

/// Re-exported constants the vendor bundle pins for the ten QMK/VIA models.
pub mod vendor {
    pub use crate::command::protocol::MIN_SUPPORTED;
    pub use crate::frame::{EPOMAKER_VID, RAW_USAGE, RAW_USAGE_PAGE, REPORT_ID, REPORT_LEN};
}
