//! # epomaker-sensors
//!
//! Linux system metrics, packed exactly the way the vendor's Windows-only
//! `system_info_hid_rs.exe` packs them into the OLED system panel.
//!
//! The vendor reads LibreHardwareMonitor on Windows; on Linux the same numbers
//! come from the kernel, and each source is named in the table below. Nothing
//! in this crate opens a HID device: [`Sample::frame`] hands back the 64 bytes
//! and the caller (the CLI, the daemon) writes them.
//!
//! | panel field | source |
//! |---|---|
//! | disk available / total | `statvfs(3)` on a mount point |
//! | RAM used / total | `/proc/meminfo` (`MemTotal`, `MemAvailable`) |
//! | CPU usage | `/proc/stat`, delta between two reads |
//! | CPU temperature | `hwmon` `coretemp` / `k10temp` / `zenpower` |
//! | network up / down | `/proc/net/dev`, summed over non-loopback links |
//! | GPU temperature / utilization | NVML, `nvml` feature only (not paneled) |
//!
//! ## What is missing stays missing
//!
//! A metric that cannot be read here does not become a plausible-looking
//! number. The field is packed as `0`, the name is listed by
//! [`Sample::unavailable`], and the JSON report carries the same list next to
//! the real values. [`Sample::cpu_temperature_c`] is `None` on a machine with
//! no CPU hwmon driver, for example, rather than a motherboard sensor standing
//! in for the package temperature.
//!
//! ```
//! use std::time::Duration;
//!
//! let sample = epomaker_sensors::sample(std::path::Path::new("/"), Duration::from_millis(50));
//! let frame = sample.frame();
//! assert_eq!(frame.len(), 64);
//! assert_eq!(frame[0], 0x22);
//! assert_eq!(epomaker_sensors::Panel::decode(&frame).unwrap(), sample.panel());
//! ```
#![deny(unsafe_code)]
#![warn(missing_docs)]

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

pub mod cpu;
pub mod disk;
pub mod frame;
pub mod memory;
pub mod net;
pub mod thermal;

#[cfg(feature = "nvml")]
pub mod nvml;

mod error;

pub use error::SensorsError;
pub use frame::{celsius, checksum, gib, percent, Panel, CMD_SET_OLED_OPTION, PACKET_LEN};

/// Panel field names, in wire order, for reports.
pub const PANEL_FIELDS: [&str; 8] = [
    "disk_available_gb",
    "disk_total_gb",
    "mem_used_gb",
    "mem_total_gb",
    "cpu_usage_percent",
    "cpu_temperature_c",
    "net_up_gb",
    "net_down_gb",
];

/// One measurement round.
///
/// Every metric is optional because this runs on unknown hardware: a container
/// without `hwmon`, a machine without a network uplink, a host without NVIDIA.
/// `None` means "not available", never "zero".
#[derive(Debug, Clone, Serialize)]
pub struct Sample {
    /// CPU busy percentage over the sampling interval.
    pub cpu_usage_percent: Option<f32>,
    /// CPU package temperature, °C.
    pub cpu_temperature_c: Option<f32>,
    /// Which hwmon driver/label produced the temperature, e.g. `k10temp Tctl`.
    pub cpu_temperature_source: Option<String>,
    /// RAM figures.
    pub memory: Option<memory::Memory>,
    /// Disk figures for the sampled mount point.
    pub disk: Option<disk::Disk>,
    /// Network counters.
    pub net: Option<net::Net>,
    /// GPU figures, only with the `nvml` feature.
    #[cfg(feature = "nvml")]
    pub gpu: Option<nvml::Gpu>,
    /// Sources that existed but could not be read. Empty on a healthy machine.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

impl Sample {
    /// The panel fields, with `0` wherever the metric is unavailable.
    pub fn panel(&self) -> Panel {
        Panel {
            disk_available_gb: self
                .disk
                .as_ref()
                .map(|d| gib(d.available_bytes))
                .unwrap_or(0),
            disk_total_gb: self.disk.as_ref().map(|d| gib(d.total_bytes)).unwrap_or(0),
            mem_used_gb: self.memory.as_ref().map(|m| gib(m.used_bytes)).unwrap_or(0),
            mem_total_gb: self
                .memory
                .as_ref()
                .map(|m| gib(m.total_bytes))
                .unwrap_or(0),
            cpu_usage_percent: self.cpu_usage_percent.map(percent).unwrap_or(0),
            cpu_temperature_c: self.cpu_temperature_c.map(celsius).unwrap_or(0),
            net_up_gb: self.net.as_ref().map(|n| gib(n.tx_bytes)).unwrap_or(0),
            net_down_gb: self.net.as_ref().map(|n| gib(n.rx_bytes)).unwrap_or(0),
        }
    }

    /// The 64-byte `0x22` report for this sample.
    pub fn frame(&self) -> [u8; PACKET_LEN] {
        self.panel().encode()
    }

    /// The frame as lowercase hex.
    pub fn frame_hex(&self) -> String {
        self.panel().encode_hex()
    }

    /// Names of the panel fields that were packed as zero for lack of a source.
    pub fn unavailable(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.disk.is_none() {
            missing.push("disk_available_gb");
            missing.push("disk_total_gb");
        }
        if self.memory.is_none() {
            missing.push("mem_used_gb");
            missing.push("mem_total_gb");
        }
        if self.cpu_usage_percent.is_none() {
            missing.push("cpu_usage_percent");
        }
        if self.cpu_temperature_c.is_none() {
            missing.push("cpu_temperature_c");
        }
        if self.net.is_none() {
            missing.push("net_up_gb");
            missing.push("net_down_gb");
        }
        missing
    }

    /// Machine-readable inspection report: what was packed, what was not, and
    /// the raw values everything came from.
    pub fn report(&self) -> serde_json::Value {
        let unavailable = self.unavailable();
        serde_json::json!({
            "panel": self.panel(),
            "frame_hex": self.frame_hex(),
            "unavailable": unavailable,
            "metrics": self,
        })
    }
}

/// Take one sample over `interval`, reading the disk usage of `mount`.
///
/// CPU usage needs two `/proc/stat` reads, so this blocks for `interval`.
/// Failures on any single source are recorded in [`Sample::problems`] and the
/// rest of the sample is still returned.
pub fn sample(mount: &Path, interval: Duration) -> Sample {
    let mut problems = Vec::new();

    let cpu_usage_percent = match cpu::CpuTimes::read() {
        Ok(first) => {
            std::thread::sleep(interval);
            match cpu::CpuTimes::read() {
                Ok(second) => match cpu::usage_percent(&first, &second) {
                    Some(usage) => Some(usage),
                    None => {
                        problems.push(
                            "cpu usage: /proc/stat counters did not advance during the interval"
                                .to_owned(),
                        );
                        None
                    }
                },
                Err(err) => {
                    problems.push(format!("cpu usage: {err}"));
                    None
                }
            }
        }
        Err(err) => {
            problems.push(format!("cpu usage: {err}"));
            None
        }
    };

    let (cpu_temperature_c, cpu_temperature_source) = match thermal::read() {
        Some(temp) => (
            Some(temp.celsius),
            Some(format!("{} {}", temp.driver, temp.label)),
        ),
        None => (None, None),
    };

    let memory = match memory::read() {
        Ok(mem) => Some(mem),
        Err(err) => {
            problems.push(format!("memory: {err}"));
            None
        }
    };

    let disk = match disk::read(mount) {
        Ok(disk) => Some(disk),
        Err(err) => {
            problems.push(format!("disk: {err}"));
            None
        }
    };

    let net = match net::read() {
        Ok(net) => Some(net),
        Err(err) => {
            problems.push(format!("network: {err}"));
            None
        }
    };

    #[cfg(feature = "nvml")]
    let gpu = nvml::read(0);

    Sample {
        cpu_usage_percent,
        cpu_temperature_c,
        cpu_temperature_source,
        memory,
        disk,
        net,
        #[cfg(feature = "nvml")]
        gpu,
        problems,
    }
}

/// One sample on `/` with a 250 ms CPU window: the daemon's default.
pub fn sample_default() -> Sample {
    sample(Path::new("/"), Duration::from_millis(250))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_sample() -> Sample {
        Sample {
            cpu_usage_percent: None,
            cpu_temperature_c: None,
            cpu_temperature_source: None,
            memory: None,
            disk: None,
            net: None,
            #[cfg(feature = "nvml")]
            gpu: None,
            problems: Vec::new(),
        }
    }

    #[test]
    fn nothing_available_packs_zeroes_and_says_so() {
        let sample = empty_sample();
        assert_eq!(sample.panel(), Panel::default());
        assert_eq!(sample.unavailable(), PANEL_FIELDS.to_vec());
        assert_eq!(sample.frame()[0], CMD_SET_OLED_OPTION);
        assert_eq!(sample.frame()[CHECKSUM_INDEX_FOR_TEST], 0xDD);
    }

    const CHECKSUM_INDEX_FOR_TEST: usize = 7;

    #[test]
    #[cfg(not(feature = "nvml"))]
    fn absent_gpu_is_not_reported_when_the_feature_is_off() {
        let sample = empty_sample();
        assert!(!sample.report().to_string().contains("gpu"));
    }

    #[test]
    fn partial_availability_only_zeroes_the_missing_fields() {
        let mut sample = empty_sample();
        sample.memory = Some(memory::Memory {
            total_bytes: 16 * 1024 * 1024 * 1024,
            available_bytes: 6 * 1024 * 1024 * 1024,
            used_bytes: 10 * 1024 * 1024 * 1024,
        });
        let panel = sample.panel();
        assert_eq!(panel.mem_total_gb, 16);
        assert_eq!(panel.mem_used_gb, 10);
        assert_eq!(panel.disk_total_gb, 0);
        assert_eq!(
            sample.unavailable(),
            vec![
                "disk_available_gb",
                "disk_total_gb",
                "cpu_usage_percent",
                "cpu_temperature_c",
                "net_up_gb",
                "net_down_gb"
            ]
        );
    }

    #[test]
    fn a_real_sample_is_internally_consistent() {
        let sample = sample(Path::new("/"), Duration::from_millis(120));
        let panel = sample.panel();
        if let Some(mem) = sample.memory {
            assert_eq!(panel.mem_total_gb, gib(mem.total_bytes));
            assert!(panel.mem_used_gb <= panel.mem_total_gb);
        }
        if sample.cpu_usage_percent.is_some() {
            assert!(panel.cpu_usage_percent <= 100);
        }
        assert!(sample.problems.is_empty(), "{:?}", sample.problems);
        let decoded = Panel::decode(&sample.frame()).unwrap();
        assert_eq!(decoded, panel);
    }
}
