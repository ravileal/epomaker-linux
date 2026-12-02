//! Errors shared by every metric reader.
//!
//! A missing file is not an error here: readers return `Option` and the caller
//! reports the field as unavailable. `SensorsError` is reserved for files that
//! exist but cannot be read or parsed, which is a bug or a kernel ABI change
//! and must not be swallowed.

use std::io;
use std::path::Path;

use thiserror::Error;

/// A metric source that exists but could not be used.
#[derive(Debug, Error)]
pub enum SensorsError {
    /// The source could not be read.
    #[error("{path}: {source}")]
    Io {
        /// Path that failed.
        path: String,
        /// Underlying OS error.
        #[source]
        source: io::Error,
    },
    /// The source was read but did not look like what the kernel documents.
    #[error("{path}: {detail}")]
    Parse {
        /// Path that was parsed.
        path: String,
        /// What was expected and what was found.
        detail: String,
    },
}

impl SensorsError {
    /// Wrap an I/O failure with the path that produced it.
    pub fn io(path: impl AsRef<Path>, source: io::Error) -> Self {
        Self::Io {
            path: path.as_ref().display().to_string(),
            source,
        }
    }

    /// Build a parse failure for `path`.
    pub fn parse(path: impl AsRef<Path>, detail: impl Into<String>) -> Self {
        Self::Parse {
            path: path.as_ref().display().to_string(),
            detail: detail.into(),
        }
    }
}

/// Read a text file, mapping the error to [`SensorsError`].
pub(crate) fn read_text(path: impl AsRef<Path>) -> Result<String, SensorsError> {
    std::fs::read_to_string(path.as_ref()).map_err(|e| SensorsError::io(path, e))
}
