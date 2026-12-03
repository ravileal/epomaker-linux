//! # sonix-codec
//!
//! Wire-format codecs for Sonix SN32F2xx keyboards sold as Epomaker / Ajazz /
//! Aula boards: USB `0x0C45:0x8009` (wired + 2.4 GHz dongle) and
//! `0x0C45:0x800A` (AK820 Pro ANSI, Aula / Epomaker F108 Pro), plus the
//! `0xFEFE` Bluetooth stack and the `0x7140` ISP bootloader.
//!
//! Two **incompatible** command sets exist behind those shared PIDs. They are
//! selected by the HID report descriptor (usage page), never by PID:
//!
//! | Profile | Control interface | Framing | Screen data |
//! |---|---|---|---|
//! | [`Profile::FeatureFf13`] | `0xFF13`, 64-byte feature reports, no report ID | `04 <cmd> <sub>`, LE u16 at bytes 8–9, `AA 55` trailer | `0xFF68`, 4096-byte output report on interrupt EP |
//! | [`Profile::WebAa55`] | `0xFF68` (one of `CONTROL_USAGE_PAGES`), report ID 0 | `AA` magic, cmd byte 1, 8-byte header + 56-byte payload | `0xFF67`, 4104-byte output report, bespoke 8-byte chunk header |
//!
//! ## What this crate does and does not do
//!
//! It encodes and decodes bytes. It never opens a HID device: every sequence
//! is written against the [`HidTransport`] trait, which the caller implements
//! (hidapi, libusb, a pcap replay, a test double). That keeps the protocol
//! verifiable without hardware.
//!
//! ## Attribution
//!
//! The byte layouts and constants below are adapted from two MIT-licensed
//! reverse-engineering projects. Every constant names the upstream file and
//! line it was read from; [`README.md`](../README.md) carries the full feature
//! matrix and the list of what is still unknown.
//!
//! - `wsclx/ak820pro-modder` (MIT, © wsclx and contributors):
//!   `docs/PROTOCOL.md`, `docs/MACOS-800A.md`, `docs/PER-KEY-RGB.md`,
//!   `docs/HANDOFF.md`, `crates/ak820-protocol/src/{protocol,legacy,legacy_rgb,legacy_tft,device}.rs`
//! - `parsiya/f108-pro` (MIT, © Parsia Hakimian):
//!   `ai-docs/hid-protocol.md`, `ai-docs/lcd-upload-investigation.md`,
//!   `ai-docs/device-info.md`, `pkg/aula/{device,lighting,perkey,lcd,transport}.go`
//!
//! This crate is MIT. Adaptations were re-expressed for a transport-agnostic
//! API; no upstream code was copied verbatim.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod ack;
pub mod device_info;
pub mod error;
pub mod feature_keymap;
pub mod feature_macro;
pub mod feature_settings;
pub mod frame;
pub mod keymap;
pub mod lcd;
pub mod lighting;
pub mod perkey;
pub mod profile;
pub mod screen;
pub mod session;
pub mod transport;
pub mod unsupported;
pub mod wireless;

pub use ack::{ControlAck, PageAck, WebResponse};
pub use device_info::{Battery, WebDeviceInfo};
pub use error::{Error, Result};
pub use feature_keymap::{
    key_index_of_name, key_index_of_usage, FeatureKeyAction, KeyCap, RemapLayer, SpecialFunction,
    KEY_CAPS,
};
pub use feature_macro::{Macro, MacroStep, MouseButton};
pub use feature_settings::{
    web_clock_packet, web_sleep_packet, Clock, CommitState, SLEEP_STEPS, WEB_CLOCK_MARKER,
    WEB_CMD_TEMPORARY_DATA, WEB_SLEEP_SUPPORTED, WEB_SLEEP_UNDETERMINED,
    WEB_TEMPORARY_CONTENT_SIZE,
};
pub use frame::{ControlFrame, Trailer, WebFrame, HEADER_LEN, PACKET_LEN, PAYLOAD_PER_PACKET};
pub use lighting::{Direction, LedMode, LedParam, Rgb};
pub use perkey::{BankFlavour, ColorPagePlan, KeyColor};
pub use profile::{resolve, InterfaceDescriptor, Profile, ResolvedProfile, CONTROL_USAGE_PAGES};
pub use screen::{
    brightness_packet, checksum as screen_checksum, clear_screen_packet, clock_packet,
    decode_clock_packet, decode_image_chunk, decode_language_packet, decode_version,
    effect_packet, effect_query_packet, language_packet, ClearAck, ImageChunk, PixelFormat,
    ScreenFrame, ScreenImage, ScreenLanguage, ScreenPanel, ScreenVersion, SystemInfo,
    MAX_BRIGHTNESS,
};
pub use session::FeatureSession;
pub use transport::{
    feature_w_value, ControlRequest, HidTransport, Pacing, ReportType, BM_REQUEST_TYPE_GET_REPORT,
    BM_REQUEST_TYPE_SET_REPORT, B_REQUEST_GET_REPORT, B_REQUEST_SET_REPORT,
    W_VALUE_FEATURE_REPORT_ID_0,
};
pub use unsupported::{
    bootloader_entry, Unsupported, ALL as UNSUPPORTED, BOOTLOADER_DFU, OTA_COMMAND_BYTES,
};
pub use wireless::{decode_lighting, encode_lighting, encode_macro, Receiver};

/// USB vendor ID shared by every Sonix keyboard this crate covers.
///
/// `docs/PROTOCOL.md:18` — "VID `0x0C45` (Sonix Technology Co. Ltd.) … Earlier
/// upstream notes that listed `0x8009` as the VID had it swapped with the PID."
pub const VID_SONIX: u16 = 0x0C45;

/// PIDs observed on this family, **advisory only**.
///
/// From `docs/PROTOCOL.md:19-23` and `ai-docs/device-info.md:25-28`:
/// `0x8009` wired/dongle, `0x800A` alternate wired revision, `0xFEFE`
/// Bluetooth, `0x7140` ISP bootloader. `0x800A` alone covers an `0xFF13` board
/// (AK820 ANSI, F108 Pro) *and* an `0xFF67` board, so no function in this
/// crate accepts a PID as a classification input on purpose.
pub const PIDS_OBSERVED: [u16; 4] = [0x8009, 0x800A, 0xFEFE, 0x7140];

/// PID of the ISP/bootloader, excluded from application enumeration.
///
/// `docs/PROTOCOL.md:23` — "`0x7140` — ISP/bootloader mode (hidden pins under
/// spacebar); excluded from `PRODUCT_IDS`, so the app never sends it control
/// frames".
pub const PID_BOOTLOADER: u16 = 0x7140;
