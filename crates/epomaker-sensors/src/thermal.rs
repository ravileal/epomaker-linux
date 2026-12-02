//! CPU temperature from hwmon.
//!
//! Only CPU drivers are trusted: `coretemp` (Intel), `k10temp` (AMD) and
//! `zenpower` (AMD, out of tree). Motherboard sensors (`asus`, `nct6775`) and
//! `acpitz` sit next to the socket on most boards and read several degrees off,
//! so they are not used as a substitute. When no CPU driver is present the
//! temperature is reported unavailable and the panel byte stays 0.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// hwmon driver names that measure the CPU package.
pub const CPU_DRIVERS: [&str; 3] = ["coretemp", "k10temp", "zenpower"];

/// One accepted sensor reading.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CpuTemp {
    /// Degrees Celsius.
    pub celsius: f32,
    /// hwmon driver directory name.
    pub driver: String,
    /// Sensor label, e.g. `Tctl` or `Package id 0`.
    pub label: String,
    /// Full path of `tempN_input`.
    pub path: PathBuf,
}

/// Labels that mean "the CPU package", best first. `Tctl` is the control
/// temperature AMD firmware steers the fan curve by, and what `sensors` prints
/// as `Tctl`; `Tccd1` is one chiplet and may not be the hottest.
const LABEL_PRIORITY: [&str; 5] = ["Tctl", "Tdie", "Package id 0", "Tccd1", "Physical id 0"];

/// Find the CPU temperature, scanning `/sys/class/hwmon`.
pub fn read() -> Option<CpuTemp> {
    read_from(Path::new("/sys/class/hwmon"))
}

/// Scan an alternative hwmon root (tests, containers).
pub fn read_from(root: &Path) -> Option<CpuTemp> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    dirs.sort();
    let mut candidates = Vec::new();
    for dir in dirs {
        let driver = std::fs::read_to_string(dir.join("name"))
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        if !CPU_DRIVERS.contains(&driver.as_str()) {
            continue;
        }
        candidates.extend(read_dir_sensors(&dir, &driver));
    }
    pick(&candidates)
}

/// Read every `tempN_input` with a label from one hwmon directory.
fn read_dir_sensors(dir: &Path, driver: &str) -> Vec<CpuTemp> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(index) = name
            .strip_prefix("temp")
            .and_then(|rest| rest.strip_suffix("_input"))
        else {
            continue;
        };
        if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(millidegrees) = raw.trim().parse::<i64>() else {
            continue;
        };
        // hwmon documents millidegrees Celsius. Anything outside a plausible
        // CPU range is a broken driver or a different unit; skip it rather
        // than clamp it into a fake reading.
        if !(-40_000..=150_000).contains(&millidegrees) {
            continue;
        }
        let label = std::fs::read_to_string(dir.join(format!("temp{index}_label")))
            .map(|s| s.trim().to_owned())
            .unwrap_or_else(|_| format!("temp{index}"));
        out.push(CpuTemp {
            celsius: millidegrees as f32 / 1000.0,
            driver: driver.to_owned(),
            label,
            path,
        });
    }
    out
}

/// Choose the best reading: known package label first, then first sensor.
fn pick(candidates: &[CpuTemp]) -> Option<CpuTemp> {
    let rank = |c: &CpuTemp| -> usize {
        LABEL_PRIORITY
            .iter()
            .position(|label| label.eq_ignore_ascii_case(&c.label))
            .unwrap_or(LABEL_PRIORITY.len())
    };
    candidates
        .iter()
        .min_by_key(|c| (rank(c), c.label.clone()))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn hwmon_dir(root: &Path, name: &str, driver: &str, sensors: &[(&str, i64)]) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("name"), format!("{driver}\n")).unwrap();
        for (i, (label, value)) in sensors.iter().enumerate() {
            fs::write(
                dir.join(format!("temp{}_input", i + 1)),
                format!("{value}\n"),
            )
            .unwrap();
            fs::write(
                dir.join(format!("temp{}_label", i + 1)),
                format!("{label}\n"),
            )
            .unwrap();
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-sensors-thermal-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn prefers_tctl_over_a_chiplet_sensor() {
        let root = scratch("tctl");
        hwmon_dir(
            &root,
            "hwmon1",
            "k10temp",
            &[("Tctl", 50_875), ("Tccd1", 51_000)],
        );
        let temp = read_from(&root).unwrap();
        assert_eq!(temp.label, "Tctl");
        assert_eq!(temp.celsius, 50.875);
        assert_eq!(temp.driver, "k10temp");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn ignores_non_cpu_drivers() {
        let root = scratch("noncpu");
        hwmon_dir(&root, "hwmon2", "asus", &[("CPU Temperature", 42_000)]);
        hwmon_dir(&root, "hwmon3", "nvme", &[("Composite", 38_850)]);
        assert_eq!(read_from(&root), None);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn missing_label_falls_back_to_the_first_sensor() {
        let root = scratch("nolabel");
        let dir = root.join("hwmon0");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("name"), "coretemp\n").unwrap();
        fs::write(dir.join("temp1_input"), "44000\n").unwrap();
        let temp = read_from(&root).unwrap();
        assert_eq!(temp.label, "temp1");
        assert_eq!(temp.celsius, 44.0);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn absurd_values_are_dropped_not_clamped() {
        let root = scratch("absurd");
        hwmon_dir(&root, "hwmon0", "coretemp", &[("Package id 0", 4_400_000)]);
        assert_eq!(read_from(&root), None);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_empty_root_is_none() {
        let root = scratch("empty");
        assert_eq!(read_from(&root), None);
        fs::remove_dir_all(&root).ok();
    }
}
