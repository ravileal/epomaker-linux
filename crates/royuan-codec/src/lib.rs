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
//! * `SET_USERPIC` (`0x0C`) is the same 56-byte page shape, seven times, but the
//!   header and the picture size are per family — see [`userpic`].
//!
//! Nothing in this crate touches a HID device: it only produces and parses byte
//! strings, which is what makes every shaped packet testable against a fixture.

pub mod blocklist;
pub mod config;
pub mod dks;
pub mod dpi;
pub mod effects;
pub mod error;
pub mod fn_layer;
pub mod frame;
pub mod json;
pub mod kboption;
pub mod keycodes;
pub mod keymap;
pub mod led;
pub mod led_map;
pub mod macro_blob;
pub mod macro_edit;
pub mod magnetic;
pub mod magnetism_ctl;
pub mod opcodes;
pub mod per_key;
pub mod read;
pub mod receiver;
pub mod report_rate;
pub mod screen_data;
pub mod sku;
pub mod snap_key;
pub mod sync_color;
pub mod travel_setting;
pub mod user_gif;
pub mod userpic;
pub mod wireless;

pub use blocklist::{
    for_family as blocklist_for_family, refusal as blocklist_refusal, Refusal, REFUSALS,
};
pub use config::{
    decode_auto_os, decode_revision, encode_reset, encode_revision, encode_set_auto_os,
    encode_set_debounce, encode_set_kboption, encode_set_profile, encode_set_report_rate,
    encode_set_sleeptime, Revision,
};
pub use error::Error;
pub use effects::{
    mode_range as effect_mode_range, sled_range, Effect, SledEffect, USER_COLOR_YC500,
};
pub use fn_layer::{
    encode_fn_page, fn_read_frames, join_fn_pages, FnLayer, FnPage, FN_BYTES, FN_PAGES,
};
pub use frame::{checksum_bit7, checksum_bit8, ChecksumSlot, Report, COMMAND_LEN, REPORT_LEN};
pub use keycodes::{
    all as keycodes, by_bytes as keycode_by_bytes, by_category as keycodes_by_category,
    from_value as keycode_from_value, lookup as keycode_lookup, validate as keycode_validate,
    Category as KeycodeCategory, Keycode, KeycodeError, KEYCODES,
};
pub use keymap::{
    check_combo, is_hid_usage, ComboError, KeyCombo, KeySlot, KeymapPage, Layer, LayerKind,
    MacroMode, PlaybackMode, Special, SlotMeaning, COMBO_MAX_KEYS, COMBO_MIN_KEYS,
    GEN2_READ_PAGES,
};
pub use dks::{
    DksError, DksLevel, DksProfile, DKS_ENTRY_LEN, DKS_LEVELS, DKS_MAX_ENTRIES, DKS_MAX_MM,
    DKS_MIN_MM, DKS_SCALE, DKS_STEP_MM, DKS_TABLE_LEN, DKS_WIRE_MAX_MM,
};
pub use dpi::{
    DpiError, DpiSetting, DpiStepRange, Sensor, DPI_DEFAULT_STEP, DPI_GLOBAL_MAX, DPI_GLOBAL_MIN,
};
pub use travel_setting::{
    TravelError, TravelSetting, TRAVEL_MAX_MM, TRAVEL_MIN_MM,
};
pub use led::{LedFlags, LedParam, Rgb, SledParam, Speed, LED_OPTION_MAX};
pub use led_map::{
    byte_range as led_byte_range, slot_for_label, slot_for_usage, LedSlot, SlotKind,
    HE65_V2_SLOTS, LED_BYTES_PER_KEY, LED_LAYER_BYTES, LED_SLOTS,
};
pub use macro_blob::{
    encode_legacy_yc500_page, encode_macro_read, encode_page_with_opcode, join_macro_pages,
    macro_page_is_terminal, macro_read_frames, Macro, MacroPage, MacroRead, MacroStep,
    MACRO_READ_PAGES,
};
pub use kboption::{
    decode_gen2_power_save, encode_power_save, gen2_power_save_request, Yc500KbOption,
    GEN2_LED_ON_OFF,
};
pub use magnetic::{
    counts_to_mm, decode_page, is_on_step, mm_to_counts, MagneticBlock, MagneticError,
    MagneticField, MagneticKey, MagneticModel, MmRange, Precision, HE65_V2_BLOCK_BYTES,
    HE65_V2_KEYS, MAGNETIC_GET_OPCODE, MAGNETIC_HEADER_LEN, MAGNETIC_PAGE_PAYLOAD,
    MAGNETIC_SET_OPCODE, TRAVEL_STEP_MM,
};
pub use magnetism_ctl::{
    encode_calibrate_max, encode_calibrate_min, encode_key_mode, encode_report_stream,
    KeyMagnetismMode,
};
pub use report_rate::{
    parse_rate, yc500_index, yc500_rate, LEGACY_REVISION_OPCODE,
};
pub use screen_data::{
    encode_mled_version, encode_oled_version, encode_read as encode_screen_read, OledVersion,
    ScreenKind, ScreenRequest,
};
pub use sync_color::{SYNC_COLOR_MAX_BYTES, SYNC_COLOR_PAGE_PAYLOAD};
pub use user_gif::{
    pages as user_gif_pages, GifFrame, GEN2_GIF_PAGES, GIF_MAX_BYTES, GIF_PAGE_PAYLOAD,
    MAX_FRAME_DELAY_MS, MIN_FRAMES, YC500_GIF_DELAY_MAX,
};
pub use opcodes::{Family, Os, RelayTarget};
pub use per_key::{Block, LayerHeader, LayerPage, Layout, LedPage};
pub use read::{
    build as build_read, keymap_page_frame, keymap_read_frames, keymap_read_sequence,
    keymatrix_probe_candidates, read_plan, Candidate, Confidence, DeviceInfo, Framing, KbOption,
    KeymapReadSequence, MatrixPage, ReadCommand, ReadStep, ReplyLayout, ReportRate, Shape,
    SleepTime, Target, Variant, KEYMAP_ECHO_RETRIES, KEYMAP_PROFILE_LAYERS, KEYMAP_SETTLE_MS,
    KEYMAP_SON_PROFILES,
};
pub use receiver::ReceiverStatus;
pub use userpic::{
    encode_userpic_read, image_bytes, image_slots, join_userpic_pages, join_userpic_read,
    userpic_pages, userpic_read_frames, validate_image, yc500_declared_len, UserPic, UserPicPage,
    UserPicRead, UserPicReadPage, USERPIC_BYTES_PER_SLOT, USERPIC_GEN2_BYTES, USERPIC_PAGES,
    USERPIC_PAGE_PAYLOAD, USERPIC_READ_PAGES, USERPIC_SLOTS_GEN2, USERPIC_SLOTS_YC500,
    USERPIC_YC500_BYTES,
};
pub use sku::{company_allows_sku, encode_set_sku, SKU_COMPANY};
pub use snap_key::{
    BoundKey, KeyGroup, KeyGroupBinding, MagneticSnap, MAGNETISM_MODE_FIRE, MAGNETISM_MODE_SNAP,
    MAGNETISM_SUB_BOUND_KEY, MAGNETISM_SUB_KEY_MODE, SLOT_TAG_MDS, SLOT_TAG_SNAP,
};
pub use wireless::{
    channel_function, channels as wireless_channels, decode_status, encode_channel_switch,
    encode_from_parts as wireless_from_parts, encode_true_8k, pairing_function,
    status_request as wireless_status_request, table as wireless_table, ConnectionFunction,
    ConnectionStatus, Link, Pairing, WirelessError, CHANNEL_MAX, CHANNEL_MIN, CONNECTION_TAG,
    MODE_LINK, MODE_PAIR,
};
