//! `/sys/class/hidraw` lookups.
//!
//! The kernel exposes a UHID device like any other HID device, so the only
//! place the difference is visible is sysfs: a physical board lives under
//! `/sys/devices/.../usbN/...`, a UHID device under
//! `/sys/devices/virtual/misc/uhid/`. The tool uses that to report the node it
//! created and to refuse an ID that already belongs to attached hardware (two
//! HID devices with the same `vid:pid` cannot be told apart by a
//! `vid:pid`-based opener).

use std::fs;
use std::path::{Path, PathBuf};

/// One hidraw node as the kernel sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HidrawNode {
    /// `/dev/hidrawN`.
    pub path: PathBuf,
    /// `HID_ID`, parsed into `(vendor_id, product_id)`.
    pub vendor_id: u16,
    pub product_id: u16,
    /// `DRIVER=` from the uevent.
    pub driver: Option<String>,
    /// `HID_PHYS=` from the uevent (`usb-0000:02:00.0-3/input2` on real
    /// hardware, whatever `UHID_CREATE2` was given on a virtual device).
    pub phys: Option<String>,
    /// Real path of the HID device (the `device` symlink target).
    pub sysfs: PathBuf,
    /// `true` when sysfs says this device is backed by `/dev/uhid`.
    pub uhid: bool,
}

impl HidrawNode {
    pub fn usb(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor_id, self.product_id)
    }

    pub fn is_uhid(&self) -> bool {
        self.uhid
    }
}

fn parse_hid_id(uevent: &str) -> Option<(u16, u16)> {
    let line = uevent
        .lines()
        .find(|line| line.starts_with("HID_ID="))?
        .trim_start_matches("HID_ID=");
    let mut parts = line.split(':');
    let _bus = parts.next()?;
    let vendor = u16::from_str_radix(parts.next()?.trim(), 16).ok()?;
    let product = u16::from_str_radix(parts.next()?.trim(), 16).ok()?;
    Some((vendor, product))
}

fn parse_driver(uevent: &str) -> Option<String> {
    uevent
        .lines()
        .find(|line| line.starts_with("DRIVER="))
        .map(|line| line.trim_start_matches("DRIVER=").to_string())
}

fn parse_phys(uevent: &str) -> Option<String> {
    uevent
        .lines()
        .find(|line| line.starts_with("HID_PHYS="))
        .map(|line| line.trim_start_matches("HID_PHYS=").to_string())
}

fn node_number(path: &Path) -> u32 {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("hidraw"))
        .and_then(|number| number.parse().ok())
        .unwrap_or(u32::MAX)
}

/// Every hidraw node currently attached, in hidraw-number order.
pub fn scan() -> Vec<HidrawNode> {
    let mut nodes: Vec<HidrawNode> = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/hidraw") else {
        return nodes;
    };
    for entry in entries.flatten() {
        let sysfs_link = entry.path().join("device");
        let Ok(sysfs) = fs::canonicalize(&sysfs_link) else {
            continue;
        };
        let Ok(uevent) = fs::read_to_string(sysfs.join("uevent")) else {
            continue;
        };
        let Some((vendor_id, product_id)) = parse_hid_id(&uevent) else {
            continue;
        };
        let name = entry.file_name();
        nodes.push(HidrawNode {
            path: PathBuf::from("/dev").join(&name),
            vendor_id,
            product_id,
            driver: parse_driver(&uevent),
            phys: parse_phys(&uevent),
            uhid: sysfs.to_string_lossy().contains("/uhid/"),
            sysfs,
        });
    }
    nodes.sort_by_key(|node| node_number(&node.path));
    nodes
}

/// The UHID-backed node for this `vid:pid`, if it exists.
pub fn uhid_hidraw(vendor_id: u16, product_id: u16) -> Option<HidrawNode> {
    uhid_hidraws(vendor_id, product_id).into_iter().next()
}

/// Every UHID-backed node for this `vid:pid`, in hidraw-number order.
///
/// An impersonator may publish more than one collection with the same IDs
/// (interface 1 for the vendor listener, interface 2 for the configuration
/// collection), so the callers that care about the node path need the list.
pub fn uhid_hidraws(vendor_id: u16, product_id: u16) -> Vec<HidrawNode> {
    scan()
        .into_iter()
        .filter(|node| node.uhid && node.vendor_id == vendor_id && node.product_id == product_id)
        .collect()
}

/// A non-UHID node that already owns this `vid:pid`.
///
/// When this returns `Some`, a `vid:pid`-based opener (both `epomaker` and
/// `epomaker-accept`) would race with real hardware, so the virtual device is
/// refused unless the caller forces it.
pub fn conflicting_hidraw(vendor_id: u16, product_id: u16) -> Option<HidrawNode> {
    scan()
        .into_iter()
        .find(|node| !node.uhid && node.vendor_id == vendor_id && node.product_id == product_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hid_id_is_parsed_from_the_uevent() {
        let uevent = "DRIVER=hid-generic\nHID_ID=0003:00003151:00005054\nHID_NAME=uhid-kbd\n";
        assert_eq!(parse_hid_id(uevent), Some((0x3151, 0x5054)));
        assert_eq!(parse_driver(uevent).as_deref(), Some("hid-generic"));
    }

    #[test]
    fn a_uhid_path_is_recognised_in_sysfs() {
        let node = PathBuf::from("/sys/devices/virtual/misc/uhid/0003:3151:5054.0012");
        assert!(node.to_string_lossy().contains("/uhid/"));
        let physical = PathBuf::from(
            "/sys/devices/pci0000:00/0000:02:00.0/usb1/1-8/1-8:1.2/0003:3151:5038.000D",
        );
        assert!(!physical.to_string_lossy().contains("/uhid/"));
    }
}
