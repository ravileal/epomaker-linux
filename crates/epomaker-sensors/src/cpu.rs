//! CPU time counters from `/proc/stat`.
//!
//! `/proc/stat` is cumulative since boot, so a single read cannot say how busy
//! the CPU is: usage is the busy fraction of the *delta* between two reads.
//! [`CpuTimes::read`] takes the aggregate `cpu` line; [`usage_percent`] turns
//! two reads into a percentage identical in meaning to what the vendor's
//! LibreHardwareMonitor `TotalProcessorTime` delta produces.

use std::path::Path;

use serde::Serialize;

use crate::error::{read_text, SensorsError};

/// Aggregate CPU jiffies from the first `cpu` line of `/proc/stat`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct CpuTimes {
    /// Normal processes in user mode.
    pub user: u64,
    /// Niced processes in user mode.
    pub nice: u64,
    /// Kernel time.
    pub system: u64,
    /// Idle time.
    pub idle: u64,
    /// Waiting on I/O.
    pub iowait: u64,
    /// Servicing interrupts.
    pub irq: u64,
    /// Servicing softirqs.
    pub softirq: u64,
    /// Time stolen by the hypervisor.
    pub steal: u64,
}

impl CpuTimes {
    /// Sum of all counters. `guest`/`guest_nice` are already inside `user` and
    /// `nice` on Linux, so they are not read and never double-counted.
    pub const fn total(&self) -> u64 {
        self.user
            + self.nice
            + self.system
            + self.idle
            + self.iowait
            + self.irq
            + self.softirq
            + self.steal
    }

    /// Time the CPU was not doing work. `iowait` counts as idle, matching
    /// `top`/`vmstat` and the vendor's "idle" definition.
    pub const fn idle_total(&self) -> u64 {
        self.idle + self.iowait
    }

    /// Read the aggregate line of `/proc/stat`.
    pub fn read() -> Result<Self, SensorsError> {
        Self::read_from(Path::new("/proc/stat"))
    }

    /// Read from an alternative path (tests, containers with a bind mount).
    pub fn read_from(path: &Path) -> Result<Self, SensorsError> {
        parse_stat(&read_text(path)?, path)
    }
}

/// Parse the `cpu` aggregate line out of a `/proc/stat` body.
///
/// Fields after `steal` (`guest`, `guest_nice`) are ignored on purpose.
pub fn parse_stat(text: &str, source: &Path) -> Result<CpuTimes, SensorsError> {
    let line = text
        .lines()
        .find(|l| l.starts_with("cpu "))
        .ok_or_else(|| SensorsError::parse(source, "no aggregate `cpu ` line"))?;
    let mut fields = line.split_whitespace().skip(1);
    let mut next = || -> Result<u64, SensorsError> {
        fields
            .next()
            .ok_or_else(|| SensorsError::parse(source, "truncated aggregate `cpu ` line"))?
            .parse::<u64>()
            .map_err(|e| SensorsError::parse(source, format!("bad counter: {e}")))
    };
    let times = CpuTimes {
        user: next()?,
        nice: next()?,
        system: next()?,
        idle: next()?,
        iowait: next()?,
        irq: next()?,
        softirq: next()?,
        steal: next()?,
    };
    if times.total() == 0 {
        return Err(SensorsError::parse(
            source,
            "aggregate counters are all zero",
        ));
    }
    Ok(times)
}

/// Busy percentage between two reads.
///
/// Returns `None` when the counters did not advance (reads closer together
/// than one jiffy, or a suspended machine), because reporting 0 % there would
/// be a guess rather than a measurement. Counter wrap or a core coming online
/// is absorbed with saturating subtraction.
pub fn usage_percent(previous: &CpuTimes, current: &CpuTimes) -> Option<f32> {
    let total = current.total().saturating_sub(previous.total());
    if total == 0 {
        return None;
    }
    let idle = current.idle_total().saturating_sub(previous.idle_total());
    let busy = total.saturating_sub(idle);
    Some((busy as f64 * 100.0 / total as f64) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "\
cpu  9322601 4246488 2028693 89923409 658622 272211 73651 0 0 0
cpu0 466204 343698 167751 7802328 56453 21539 4292 0 0 0
intr 1234
ctxt 5678
btime 1700000000
";

    #[test]
    fn parses_the_aggregate_line_only() {
        let times = parse_stat(FIXTURE, Path::new("/proc/stat")).unwrap();
        assert_eq!(times.user, 9_322_601);
        assert_eq!(times.steal, 0);
        assert_eq!(
            times.total(),
            9_322_601 + 4_246_488 + 2_028_693 + 89_923_409 + 658_622 + 272_211 + 73_651
        );
        assert_eq!(times.idle_total(), 89_923_409 + 658_622);
    }

    #[test]
    fn usage_is_the_busy_fraction_of_the_delta() {
        let a = CpuTimes {
            user: 100,
            idle: 100,
            ..CpuTimes::default()
        };
        let b = CpuTimes {
            user: 150,
            idle: 150,
            ..CpuTimes::default()
        };
        // 50 jiffies busy out of 100 elapsed.
        assert_eq!(usage_percent(&a, &b), Some(50.0));
    }

    #[test]
    fn a_frozen_counter_is_not_zero_percent() {
        let a = CpuTimes::default();
        assert_eq!(usage_percent(&a, &a), None);
    }

    #[test]
    fn a_decreasing_idle_counter_does_not_underflow() {
        // A per-field counter that goes backwards (driver reset, wrap) must not
        // panic in debug builds and must not report negative idle.
        let a = CpuTimes {
            user: 900,
            idle: 100,
            ..CpuTimes::default()
        };
        let b = CpuTimes {
            user: 1010,
            idle: 90,
            ..CpuTimes::default()
        };
        assert_eq!(usage_percent(&a, &b), Some(100.0));
    }

    #[test]
    fn counters_that_go_backwards_entirely_yield_no_reading() {
        let a = CpuTimes {
            user: 500,
            idle: 500,
            ..CpuTimes::default()
        };
        let b = CpuTimes {
            user: 10,
            idle: 10,
            ..CpuTimes::default()
        };
        assert_eq!(usage_percent(&a, &b), None);
    }

    #[test]
    fn a_missing_aggregate_line_is_an_error() {
        let err = parse_stat("cpu0 1 2 3 4 5 6 7 8\n", Path::new("/proc/stat")).unwrap_err();
        assert!(err.to_string().contains("no aggregate"));
    }
}
