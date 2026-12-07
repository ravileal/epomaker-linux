//! Library half of `epomaker-cli`.
//!
//! The binary is thin; the two pieces with logic worth testing on their own
//! live here so integration tests can drive them without spawning the CLI:
//!
//! * [`probe`] — the settle-aware, read-only opcode sweep that refuses to send
//!   anything that is not on the hardcoded allowlist.
//! * [`identify`] — decoding of the `0x8F` answer, tolerant of boards that do
//!   not echo the opcode (EPOMAKER HE65 V2 answers `0x59`) but still rejecting
//!   the echo of our own frame.

pub mod i18n;
pub mod identify;
pub mod magnetic_cmd;
pub mod perkey_cmd;
pub mod probe;
pub mod read_plan;
pub mod royuan_region;
pub mod watch;

rust_i18n::i18n!("locales", fallback = "pt-BR");
