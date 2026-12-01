//! `codec-fuzz` — property-based hardening for every byte-level codec in the
//! workspace.
//!
//! This crate contains no production code: it is the harness that feeds
//! hostile, truncated and adversarial frames to the public decoders of
//! `royuan-codec`, `via-codec`, `sonix-codec`, `ruilianwei-codec` and
//! `ch585-codec` and asserts that none of them panic, over-read, or report a
//! value they cannot re-encode. The entry-point table and the defects found are
//! in `README.md`; the tests live under `tests/`, one file per crate.
