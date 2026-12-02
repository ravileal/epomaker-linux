//! RAM totals from `/proc/meminfo`.
//!
//! "Used" is `MemTotal - MemAvailable`, the same quantity `free -b` prints in
//! its `used` column and the closest Linux analogue to LibreHardwareMonitor's
//! `AvailableMemory`-based used value. `MemFree` alone would count page cache
//! as used, which is not what the panel means.

use std::path::Path;

use serde::Serialize;

use crate::error::{read_text, SensorsError};

/// Physical memory, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Memory {
    /// `MemTotal`.
    pub total_bytes: u64,
    /// `MemAvailable` (estimate of memory obtainable without swapping).
    pub available_bytes: u64,
    /// `total_bytes - available_bytes`.
    pub used_bytes: u64,
}

/// Read `/proc/meminfo`.
pub fn read() -> Result<Memory, SensorsError> {
    read_from(Path::new("/proc/meminfo"))
}

/// Read an alternative meminfo file.
pub fn read_from(path: &Path) -> Result<Memory, SensorsError> {
    parse_meminfo(&read_text(path)?, path)
}

/// Parse a `/proc/meminfo` body.
///
/// `MemAvailable` is required: kernels from 3.14 on all export it, and the
/// fallback formula (`Free + Buffers + Cached`) systematically understates
/// what is reclaimable, so it would put a wrong number on the panel. A file
/// without it is reported as unusable instead.
pub fn parse_meminfo(text: &str, source: &Path) -> Result<Memory, SensorsError> {
    let total_kib = field_kib(text, "MemTotal")
        .ok_or_else(|| SensorsError::parse(source, "no MemTotal line"))?;
    let available_kib = field_kib(text, "MemAvailable")
        .ok_or_else(|| SensorsError::parse(source, "no MemAvailable line"))?;
    if total_kib == 0 {
        return Err(SensorsError::parse(source, "MemTotal is zero"));
    }
    let available_kib = available_kib.min(total_kib);
    Ok(Memory {
        total_bytes: total_kib * 1024,
        available_bytes: available_kib * 1024,
        used_bytes: (total_kib - available_kib) * 1024,
    })
}

fn field_kib(text: &str, key: &str) -> Option<u64> {
    let line = text
        .lines()
        .find(|l| l.starts_with(key) && l[key.len()..].starts_with(':'))?;
    let rest = line.split_once(':')?.1;
    rest.split_whitespace().next()?.parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "\
MemTotal:       32765532 kB
MemFree:         4431904 kB
MemAvailable:   23243548 kB
Buffers:          123456 kB
Cached:          9876543 kB
SwapTotal:       8388604 kB
SwapFree:        8388604 kB
HugePages_Total:       0
";

    #[test]
    fn used_is_total_minus_available() {
        let mem = parse_meminfo(FIXTURE, Path::new("/proc/meminfo")).unwrap();
        assert_eq!(mem.total_bytes, 32_765_532 * 1024);
        assert_eq!(mem.available_bytes, 23_243_548 * 1024);
        assert_eq!(mem.used_bytes, (32_765_532 - 23_243_548) * 1024);
    }

    #[test]
    fn does_not_confuse_memfree_with_memavailable() {
        let mem = parse_meminfo(FIXTURE, Path::new("/proc/meminfo")).unwrap();
        assert_ne!(mem.available_bytes, 4_431_904 * 1024);
    }

    #[test]
    fn a_file_without_memavailable_is_rejected() {
        let err =
            parse_meminfo("MemTotal: 1000 kB\nMemFree: 500 kB\n", Path::new("x")).unwrap_err();
        assert!(err.to_string().contains("MemAvailable"));
    }

    #[test]
    fn available_is_clamped_to_total() {
        let mem =
            parse_meminfo("MemTotal: 100 kB\nMemAvailable: 999 kB\n", Path::new("x")).unwrap();
        assert_eq!(mem.available_bytes, 100 * 1024);
        assert_eq!(mem.used_bytes, 0);
    }
}
