//! JSON-lines frame log.
//!
//! One JSON object per line, on stdout or in a file. The log is the witness of
//! what actually crossed the UHID boundary: opcode, profile/page, checksum
//! verdict and the bytes the firmware answered with. It is not required for the
//! proof — the proof is produced by the harness — but it is what makes a failed
//! run debuggable without a kernel trace.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::Value;

/// A line-oriented JSON sink with a monotonic sequence number.
pub struct Logger {
    out: Box<dyn Write + Send>,
    seq: u64,
}

impl Logger {
    pub fn stdout() -> Self {
        Self {
            out: Box::new(BufWriter::new(io::stdout())),
            seq: 0,
        }
    }

    pub fn file(path: &Path) -> io::Result<Self> {
        Ok(Self {
            out: Box::new(BufWriter::new(File::create(path)?)),
            seq: 0,
        })
    }

    /// Write one line. Errors are swallowed: a broken log must not take the
    /// device down while a host is waiting for a feature report.
    pub fn write(&mut self, mut value: Value) {
        self.seq += 1;
        if let Value::Object(map) = &mut value {
            map.insert("seq".to_string(), Value::from(self.seq));
        }
        let _ = serde_json::to_writer(&mut self.out, &value);
        let _ = self.out.write_all(b"\n");
        let _ = self.out.flush();
    }
}

/// The logger shared by the server thread and the main thread.
pub type SharedLogger = Arc<Mutex<Logger>>;

/// Convenience: `{ "event": ... }`.
pub fn line(event: &str) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("event".to_string(), Value::from(event));
    Value::Object(map)
}

/// Hex, for byte fields.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
