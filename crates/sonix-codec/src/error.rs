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

    /// A frame was too long for the 64-byte feature report it must fit in.
    #[error("payload of {len} bytes does not fit {max}")]
    FrameTooLong {
        /// Supplied length.
        len: usize,
        /// Capacity of one report.
        max: usize,
    },
}
