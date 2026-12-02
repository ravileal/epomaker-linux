//! # epomaker-music
//!
//! Turns what the machine is playing into the 64-byte rhythm report an
//! Epomaker keyboard expects, without a resident service: open the sink
//! monitor, analyse, hand frames to a callback, exit.
//!
//! ```no_run
//! use epomaker_music::{run_capture, Frame};
//!
//! // One frame per hop, straight from the default sink's monitor.
//! run_capture("@DEFAULT_MONITOR@", |bytes: &[u8; 64]| {
//!     // hand `bytes` to the HID write — that wiring lives in the CLI.
//!     let _ = Frame::from_bytes(*bytes).to_hex();
//! })
//! .unwrap();
//! ```
//!
//! The frame layout and the level curve were measured from the vendor daemon;
//! see `re/analysis/features-stream/REPORT.md` §2. The short version:
//!
//! ```text
//! 52 59 | 0d 00 | 00 00 00 00 | 21 levels (0..=6) | 00 | 00 × 34
//! ```
//!
//! ```no_run
//! use epomaker_music::Frame;
//!
//! let bytes = Frame::from_levels(&[0, 1, 2, 3, 4, 5, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
//! assert_eq!(bytes.len(), 64);
//! ```
//!
//! This crate never opens a HID device: the 64 bytes are the whole contract.

pub mod analysis;
pub mod capture;
pub mod error;
pub mod frame;

pub use analysis::{
    curve, levels_from_values, Analysis, AnalysisParams, Analyzer, BAND_COUNT, DEFAULT_FFT_SIZE,
    DEFAULT_HOP, DEFAULT_SAMPLE_RATE,
};
pub use capture::{
    parec_binary, pulse_socket, realtime_frame_rate, run_capture, run_capture_with, Backend,
    CaptureConfig, CaptureStats, DEFAULT_MONITOR,
};
pub use error::Error;
pub use frame::{
    build_frame, build_frame_from_values, quantise, Frame, COMMAND, FRAME_LEN, LEVEL_COUNT,
    LEVEL_MAX, MAGIC,
};
