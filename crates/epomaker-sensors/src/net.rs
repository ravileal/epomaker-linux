//! Cumulative network byte counters from `/proc/net/dev`.
//!
//! Only hardware-backed uplinks are summed: an interface counts when
//! `/sys/class/net/<name>/device` exists. Bridges, veth pairs, Docker links and
//! tunnels are skipped because their bytes are already counted on the physical
//! link underneath — adding them would show double the real traffic on a
//! machine that runs containers, which is exactly the machine the panel is
//! usually plugged into.
//!
//! The counters are since boot, and the panel's two GiB fields are that total,
//! not a rate: the vendor feeds `NetworkInterface.GetIPv4Statistics()` totals
//! into the same fields, so a display that resets on reboot is expected
//! behaviour, not a bug.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{read_text, SensorsError};

/// Interface name prefixes that are virtual and never counted on their own.
const VIRTUAL_PREFIXES: [&str; 8] = ["veth", "br-", "virbr", "docker", "tun", "tap", "wg", "wt"];

/// Bytes received and transmitted on physical uplinks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Net {
    /// Total bytes received.
    pub rx_bytes: u64,
    /// Total bytes transmitted.
    pub tx_bytes: u64,
    /// Interfaces that contributed, by name.
    pub interfaces: Vec<String>,
}

/// Read `/proc/net/dev`, filtering against `/sys/class/net`.
pub fn read() -> Result<Net, SensorsError> {
    read_from(
        Path::new("/proc/net/dev"),
        Some(Path::new("/sys/class/net")),
    )
}

/// Read an alternative `net/dev`, optionally filtering against a sysfs tree.
///
/// Pass `None` to count every non-loopback interface (useful in a container
/// where `/sys/class/net` may be pruned).
pub fn read_from(path: &Path, sysfs: Option<&Path>) -> Result<Net, SensorsError> {
    let keep = |name: &str| match sysfs {
        Some(root) => is_physical(root, name),
        None => name != "lo",
    };
    parse_filtered(&read_text(path)?, path, &keep)
}

/// Parse a `/proc/net/dev` body, counting every non-loopback interface.
pub fn parse_net_dev(text: &str, source: &Path) -> Result<Net, SensorsError> {
    parse_filtered(text, source, &|name| name != "lo")
}

/// Whether a link is a hardware uplink that should be counted.
///
/// A missing sysfs entry is treated as "not hardware": in a container the
/// fallback in [`read_from`] (`None`) is the path that counts `eth0`.
pub fn is_physical(sysfs: &Path, name: &str) -> bool {
    if name.is_empty() || name == "lo" {
        return false;
    }
    let dir: PathBuf = sysfs.join(name);
    if dir.join("bridge").is_dir() {
        return false;
    }
    if dir.join("device").exists() {
        return true;
    }
    !VIRTUAL_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
        && dir.is_dir()
}

fn parse_filtered(
    text: &str,
    source: &Path,
    keep: &dyn Fn(&str) -> bool,
) -> Result<Net, SensorsError> {
    let mut net = Net::default();
    for line in text.lines().skip(2) {
        let Some((name, counters)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if !keep(name) {
            continue;
        }
        let mut fields = counters.split_whitespace();
        let rx = fields
            .next()
            .ok_or_else(|| SensorsError::parse(source, format!("{name}: no rx counter")))?
            .parse::<u64>()
            .map_err(|e| SensorsError::parse(source, format!("{name}: rx: {e}")))?;
        // dev: rx_bytes rx_packets rx_errs rx_drop rx_fifo rx_frame rx_compressed
        // rx_multicast, then tx_bytes at offset 8.
        let tx = fields
            .nth(7)
            .ok_or_else(|| SensorsError::parse(source, format!("{name}: no tx counter")))?
            .parse::<u64>()
            .map_err(|e| SensorsError::parse(source, format!("{name}: tx: {e}")))?;
        net.rx_bytes = net.rx_bytes.saturating_add(rx);
        net.tx_bytes = net.tx_bytes.saturating_add(tx);
        net.interfaces.push(name.to_owned());
    }
    if net.interfaces.is_empty() {
        return Err(SensorsError::parse(
            source,
            "no countable interface (no hardware uplink and no fallback)",
        ));
    }
    Ok(net)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FIXTURE: &str = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 7057671002 6473479    0    0    0     0          0         0 7057671002 6473479    0    0    0     0       0          0
enp6s0: 31098709162 30584333    0  455    0     0          0     55857 10132265765 15564080    0    0    0     0       0          0
docker0: 8261440   58143    0    0    0     0          0         0 17149917   55381    0    2    0     0       0          0
veth1234: 100       1    0    0    0     0          0         0 200       2    0    0    0     0       0          0
";

    fn sysfs_with(tag: &str, links: &[(&str, bool, bool)]) -> PathBuf {
        // (name, has_device, is_bridge)
        let root =
            std::env::temp_dir().join(format!("epomaker-sensors-net-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for (name, device, bridge) in links {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            if *bridge {
                fs::create_dir_all(dir.join("bridge")).unwrap();
            }
            if *device {
                // A symlink is what the kernel exposes; an empty file has the
                // same `exists()` behaviour for this check.
                fs::write(dir.join("device"), b"").unwrap();
            }
        }
        root
    }

    #[test]
    fn sums_only_hardware_uplinks() {
        let root = sysfs_with(
            "hw",
            &[
                ("enp6s0", true, false),
                ("docker0", false, true),
                ("veth1234", false, false),
            ],
        );
        let net = read_from(
            &{
                let p = root.join("net_dev");
                fs::write(&p, FIXTURE).unwrap();
                p
            },
            Some(&root),
        )
        .unwrap();
        assert_eq!(net.rx_bytes, 31_098_709_162);
        assert_eq!(net.tx_bytes, 10_132_265_765);
        assert_eq!(net.interfaces, vec!["enp6s0".to_owned()]);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_unfiltered_parser_still_skips_loopback() {
        let net = parse_net_dev(FIXTURE, Path::new("/proc/net/dev")).unwrap();
        assert_eq!(net.rx_bytes, 31_098_709_162 + 8_261_440 + 100);
        assert_eq!(net.tx_bytes, 10_132_265_765 + 17_149_917 + 200);
        assert_eq!(net.interfaces.len(), 3);
    }

    #[test]
    fn loopback_only_is_an_error() {
        let text = "h\nh\n    lo: 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16\n";
        assert!(parse_net_dev(text, Path::new("/proc/net/dev")).is_err());
    }

    #[test]
    fn a_short_counter_line_is_an_error() {
        let text = "h\nh\neth0: 1 2 3\n";
        assert!(parse_net_dev(text, Path::new("/proc/net/dev")).is_err());
    }

    #[test]
    fn a_bridge_only_sysfs_tree_yields_no_reading() {
        let root = sysfs_with("bridgeonly", &[("docker0", false, true)]);
        let p = root.join("net_dev");
        fs::write(&p, FIXTURE).unwrap();
        // enp6s0 is in the fixture but absent from this sysfs tree, so it is
        // not treated as hardware and nothing remains.
        assert!(read_from(&p, Some(&root)).is_err());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn this_machine_has_a_countable_uplink() {
        let net = read().expect("/proc/net/dev must be readable");
        assert!(!net.interfaces.is_empty());
        assert!(!net.interfaces.iter().any(|n| n == "lo"));
    }
}
