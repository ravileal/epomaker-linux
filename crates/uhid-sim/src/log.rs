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
use std::time::{SystemTime, UNIX_EPOCH};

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
    ///
    /// Every line carries `ts` (UTC, millisecond resolution) and its epoch
    /// equivalent, which is what makes a frame log orderable against the
    /// vendor app's own log without relying on wall-clock guesses.
    pub fn write(&mut self, mut value: Value) {
        self.seq += 1;
        let now = SystemTime::now();
        let (ts, millis) = utc_iso_and_millis(now);
        if let Value::Object(map) = &mut value {
            map.entry("ts".to_string()).or_insert(Value::from(ts));
            map.entry("ts_unix_ms".to_string())
                .or_insert(Value::from(millis));
            map.insert("seq".to_string(), Value::from(self.seq));
        }
        let _ = serde_json::to_writer(&mut self.out, &value);
        let _ = self.out.write_all(b"\n");
        let _ = self.out.flush();
    }
}

/// Days since 1970-01-01 → (year, month, day). Howard Hinnant's algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (year + i64::from(month <= 2), month, day)
}

/// `(2026-12-02T01:23:45.678Z, epoch_millis)` for a `SystemTime`.
pub fn utc_iso_and_millis(time: SystemTime) -> (String, u64) {
    let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since_epoch.as_secs() as i64;
    let millis = since_epoch.subsec_millis();
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let (hour, minute, second) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    (
        format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
        ),
        since_epoch.as_millis() as u64,
    )
}

/// Convenience: the current UTC timestamp, ISO-8601 with milliseconds.
pub fn utc_now_iso() -> String {
    utc_iso_and_millis(SystemTime::now()).0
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
