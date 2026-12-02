//! Error type. `thiserror` only, no `anyhow`, so the crate stays usable from
//! `no_std`-leaning callers later (std is still required for `sleep`).

/// Result alias used throughout the crate.
pub type Result<T> = core::result::Result<T, Error>;

/// Everything that can go wrong while encoding or parsing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A caller-supplied buffer was shorter than the layout requires.
    #[error("buffer too short: need {needed} bytes, got {got}")]
    ShortBuffer {
        /// Minimum length the layout needs.
        needed: usize,
        /// Actual length provided.
        got: usize,
    },

    /// No interface combination matched either documented profile.
    #[error("cannot classify HID descriptor set: {0}")]
    UnknownProfile(String),

    /// The descriptor set matches more than one reading and guessing would be
    /// a write of the wrong protocol to the device.
    #[error("ambiguous HID descriptor set: {0}")]
    AmbiguousProfile(String),

    /// A field was outside the range the firmware accepts.
    #[error("field {field} out of range: {value} (max {max})")]
    OutOfRange {
        /// Field name, as the protocol document names it.
        field: &'static str,
        /// Value supplied.
        value: u32,
        /// Inclusive maximum.
        max: u32,
    },

    /// The transport (the caller's HID layer) failed.
    #[error("transport failure: {0}")]
    Transport(String),

    /// The control reply did not echo `04 <command>` with status 1.
    #[error("device rejected command 0x{command:02x} (status 0x{status:02x})")]
    Rejected {
        /// Command byte that was not acknowledged.
        command: u8,
        /// Status byte read from reply offset 3.
        status: u8,
    },

    /// START answered `FF` or an all-zero report for every attempt: the
    /// firmware is still busy with a session that ended without COMMIT.
    #[error("device stayed busy for START after {attempts} attempts")]
    Busy {
        /// Number of START attempts performed.
        attempts: u32,
    },

    /// An LCD page acknowledgement was missing or carried unexpected bytes.
    #[error("bad page acknowledgement: {0}")]
    BadAck(String),

    /// The command is documented upstream but its wire format is not
    /// established, so no frame is produced. See [`crate::unsupported`].
    #[error("not established by any wire source: {0}")]
    Unsupported(&'static str),

    /// The key has no published `key_index` because the only table upstream
    /// publishes is ANSI. Refused instead of shifting the ANSI indices, which
    /// would name a different key after the ISO key left of Z.
    #[error("no published key_index for {0}: the FeatureFf13 table is ANSI-only")]
    AnsiOnly(String),

    /// A 2.4 GHz receiver packet violates its documented framing (report ID,
    /// order, length, chunk index or buffer size).
    #[error("2.4 GHz receiver frame: {0}")]
    Wireless(&'static str),

    /// The 32-byte receiver's checksum at byte 31 does not match the sum of
    /// bytes 0..31.
    #[error("2.4 GHz receiver checksum 0x{found:02X}, expected 0x{expected:02X}")]
    WirelessChecksum {
        /// Sum of bytes 0..31, mod 256.
        expected: u8,
        /// Byte 31 as received.
        found: u8,
    },

    /// A frame was too long for the 64-byte feature report it must fit in.
    #[error("payload of {len} bytes does not fit {max}")]
    FrameTooLong {
        /// Supplied length.
        len: usize,
        /// Capacity of one report.
        max: usize,
    },

    /// A vendor screen packet violates the contract established from the app
    /// artifacts (wrong payload size, delay zero inside an animation, a header
    /// whose fields contradict each other, non-zero padding).
    #[error("screen packet contract: {0}")]
    ScreenContract(String),

    /// The byte-7 checksum of a vendor screen packet does not match the
    /// `sum_complement` of bytes 0..=6.
    #[error("screen checksum 0x{found:02X}, expected 0x{expected:02X}")]
    ScreenChecksum {
        /// Computed complement.
        expected: u8,
        /// Byte 7 as received.
        found: u8,
    },
}
