//! Errors for capture and analysis.

/// Anything that can go wrong while turning audio into frames.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The requested geometry or device name cannot work.
    #[error("invalid configuration: {0}")]
    Config(String),

    /// The PulseAudio/PipeWire native stream could not be opened.
    #[error("pulse backend unavailable: {0}")]
    Pulse(String),

    /// The `parec` fallback could not be started or died.
    #[error("parec backend failed: {0}")]
    Parec(String),

    /// Reading from the capture stream failed.
    #[error("capture read failed: {0}")]
    Io(#[from] std::io::Error),

    /// No backend could be opened with the current environment.
    #[error("no audio backend available (tried pulse{native_note} and parec): {detail}")]
    NoBackend {
        native_note: &'static str,
        detail: String,
    },
}

impl Error {
    pub(crate) fn config(msg: impl Into<String>) -> Self {
        Self::Config(msg.into())
    }
}
