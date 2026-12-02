//! The report descriptor the virtual board publishes.
//!
//! One HID device, two top-level collections, exactly as a dongle presents
//! itself to the vendor configurator:
//!
//! * a vendor-defined collection (`usage page 0xFFFF`, usage `2`) with one
//!   64-byte **feature** report and one 64-byte **output** report, report ID 0
//!   — this is the collection `epomaker-hid` binds to;
//! * a boot keyboard collection (`usage page 0x01`, usage `0x06`) with the
//!   standard 8-byte input report (8 modifier bits, 8 reserved bits, six key
//!   codes) and the 8-bit LED output report, so the kernel also registers an
//!   input device and the node looks like a keyboard to everything else.
//!
//! Report ID 0 means the descriptor carries no `Report ID` item: the 64 bytes
//! travel raw, which is what the vendor protocol expects. [`summarize`] parses
//! the bytes back so the tests (and `--describe`) assert the structure instead
//! of trusting a hex blob.

/// Feature/output payload size on the wire, report ID excluded.
pub const REPORT_LEN: usize = 64;
/// The vendor usage page the configurator filters on.
pub const VENDOR_USAGE_PAGE: u16 = 0xFFFF;
/// The vendor usage of the configuration collection.
pub const VENDOR_USAGE: u16 = 2;
/// USB bus type written into `UHID_CREATE2`.
pub const BUS_USB: u16 = 0x03;

/// The descriptor, byte for byte.
///
/// ```text
/// 06 FF FF     Usage Page (Vendor-Defined 0xFFFF)
/// 09 02        Usage (2)
/// A1 01        Collection (Application)
///   09 01        Usage (1)
///   15 00        Logical Minimum (0)
///   26 FF 00     Logical Maximum (255)
///   75 08        Report Size (8)
///   95 40        Report Count (64)
///   B1 02        Feature (Data,Var,Abs)
///   09 02        Usage (2)
///   91 02        Output (Data,Var,Abs)
/// C0           End Collection
/// 05 01 09 06  Usage Page (Generic Desktop), Usage (Keyboard)
/// A1 01        Collection (Application)
///   ... boot keyboard, 8-byte input + 1-byte LED output ...
/// C0
/// ```
pub fn report_descriptor() -> Vec<u8> {
    let mut d = Vec::with_capacity(112);
    // Vendor collection: usage page 0xFFFF, usage 2.
    d.extend_from_slice(&[0x06, 0xFF, 0xFF]);
    d.extend_from_slice(&[0x09, 0x02]);
    d.extend_from_slice(&[0xA1, 0x01]);
    d.extend_from_slice(&[0x09, 0x01]);
    d.extend_from_slice(&[0x15, 0x00]);
    d.extend_from_slice(&[0x26, 0xFF, 0x00]);
    d.extend_from_slice(&[0x75, 0x08]);
    d.extend_from_slice(&[0x95, 0x40]);
    d.extend_from_slice(&[0xB1, 0x02]); // Feature: 64 bytes
    d.extend_from_slice(&[0x09, 0x02]);
    d.extend_from_slice(&[0x91, 0x02]); // Output: 64 bytes
    d.extend_from_slice(&[0xC0]);

    // Boot keyboard collection (HID 1.11 appendix B.1).
    d.extend_from_slice(&[0x05, 0x01, 0x09, 0x06, 0xA1, 0x01]);
    d.extend_from_slice(&[0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7]);
    d.extend_from_slice(&[0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08]);
    d.extend_from_slice(&[0x81, 0x02]); // modifiers
    d.extend_from_slice(&[0x95, 0x01, 0x75, 0x08, 0x81, 0x01]); // reserved
    d.extend_from_slice(&[0x95, 0x05, 0x75, 0x01, 0x05, 0x08, 0x19, 0x01, 0x29, 0x05]);
    d.extend_from_slice(&[0x91, 0x02]); // five LED bits
    d.extend_from_slice(&[0x95, 0x01, 0x75, 0x03, 0x91, 0x01]); // LED padding
    d.extend_from_slice(&[0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x25, 0x65]);
    d.extend_from_slice(&[0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x81, 0x00]); // six keys
    d.extend_from_slice(&[0xC0]);
    d
}

/// What one top-level collection declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub usage_page: u16,
    pub usage: u16,
    pub feature_bytes: usize,
    pub output_bytes: usize,
    pub input_bytes: usize,
}

/// Parse the descriptor into its top-level collections.
///
/// A deliberately small HID item parser: enough to assert usage page/usage and
/// how many bytes each report type carries, which is the part of the descriptor
/// the kernel and the transport actually depend on.
pub fn summarize(descriptor: &[u8]) -> Vec<Collection> {
    struct Acc {
        usage_page: u16,
        usage: u16,
        feature_bits: u32,
        output_bits: u32,
        input_bits: u32,
    }

    let mut accs: Vec<Acc> = Vec::new();
    let mut usage_page: u16 = 0;
    let mut usage: u16 = 0;
    let mut report_size: u32 = 0;
    let mut report_count: u32 = 0;
    let mut depth: usize = 0;
    let mut index = 0;

    while index < descriptor.len() {
        let prefix = descriptor[index];
        if prefix == 0xFE {
            // Long item: size byte, tag byte, data, then the size byte again.
            if index + 2 >= descriptor.len() {
                break;
            }
            let data_len = descriptor[index + 1] as usize;
            index += 3 + data_len;
            continue;
        }
        let size = match prefix & 0x03 {
            3 => 4,
            other => other as usize,
        };
        let kind = (prefix >> 2) & 0x03;
        let tag = prefix >> 4;
        let data_start = index + 1;
        let data_end = data_start + size;
        if data_end > descriptor.len() {
            break;
        }
        let value = match size {
            0 => 0u32,
            1 => descriptor[data_start] as u32,
            2 => u16::from_le_bytes([descriptor[data_start], descriptor[data_start + 1]]) as u32,
            _ => u32::from_le_bytes([
                descriptor[data_start],
                descriptor[data_start + 1],
                descriptor[data_start + 2],
                descriptor[data_start + 3],
            ]),
        };
        match kind {
            1 => match tag {
                0x0 => usage_page = value as u16,
                0x7 => report_size = value,
                0x9 => report_count = value,
                _ => {}
            },
            2 => {
                if tag == 0x0 {
                    usage = value as u16;
                }
            }
            0 => match tag {
                0xA => {
                    if depth == 0 {
                        accs.push(Acc {
                            usage_page,
                            usage,
                            feature_bits: 0,
                            output_bits: 0,
                            input_bits: 0,
                        });
                    }
                    depth += 1;
                }
                0xC => depth = depth.saturating_sub(1),
                0x8 | 0x9 | 0xB => {
                    if let Some(top) = accs.last_mut() {
                        let bits = report_size * report_count;
                        match tag {
                            0x8 => top.input_bits += bits,
                            0x9 => top.output_bits += bits,
                            _ => top.feature_bits += bits,
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
        index = data_end;
    }
    accs.into_iter()
        .map(|acc| Collection {
            usage_page: acc.usage_page,
            usage: acc.usage,
            feature_bytes: (acc.feature_bits / 8) as usize,
            output_bytes: (acc.output_bits / 8) as usize,
            input_bytes: (acc.input_bits / 8) as usize,
        })
        .collect()
}

/// The vendor collection summary, or `None` when the descriptor lacks it.
pub fn vendor_collection() -> Option<Collection> {
    summarize(&report_descriptor())
        .into_iter()
        .find(|collection| {
            collection.usage_page == VENDOR_USAGE_PAGE && collection.usage == VENDOR_USAGE
        })
}

// ---------------------------------------------------------------------------
// HE65 V2 impersonation: the two descriptors the real board publishes.
// ---------------------------------------------------------------------------

/// The real board's configuration collection, byte for byte.
///
/// This is `/sys/class/hidraw/hidraw7`'s report descriptor on a 3151:5030
/// HE65 V2 (interface 2), read back with `HIDIOCGRDESC`:
///
/// ```text
/// 06 FF FF     Usage Page (Vendor-Defined 0xFFFF)
/// 09 02        Usage (2)
/// A1 01        Collection (Application)
///   09 02        Usage (2)
///   15 80        Logical Minimum (-128)
///   25 7F        Logical Maximum (127)
///   95 40        Report Count (64)
///   75 08        Report Size (8)
///   B1 02        Feature (Data,Var,Abs)
/// C0           End Collection
/// ```
///
/// Exactly 20 bytes, report ID 0, one 64-byte feature report — the collection
/// `common_hid_rs.exe` filters on (`usage_page 65535`, `usage 2`,
/// `interface_number 2`, `report_count 64`, `Feature`).
pub fn he65_config_descriptor() -> Vec<u8> {
    vec![
        0x06, 0xFF, 0xFF, // Usage Page (Vendor 0xFFFF)
        0x09, 0x02, // Usage (2)
        0xA1, 0x01, // Collection (Application)
        0x09, 0x02, //   Usage (2)
        0x15, 0x80, //   Logical Minimum (-128)
        0x25, 0x7F, //   Logical Maximum (127)
        0x95, 0x40, //   Report Count (64)
        0x75, 0x08, //   Report Size (8)
        0xB1, 0x02, //   Feature (Data,Var,Abs)
        0xC0, // End Collection
    ]
}

/// The real board's vendor listener collection, byte for byte.
///
/// On the same board this collection lives on interface 1
/// (`/dev/hidraw6`, itself a 171-byte descriptor with several collections).
/// Only the trailing vendor collection is reproduced: usage page `0xFFFF`,
/// usage 1, report ID 5, 31-byte input report. That is the shape the vendor
/// stack names in its `Vendor` filter (`usage 1`, `usage_page 65535`,
/// `interface_number 1`, `report_type Input`); it is a listen-only endpoint,
/// so no feature traffic is expected on it.
pub fn he65_vendor_listener_descriptor() -> Vec<u8> {
    vec![
        0x06, 0xFF, 0xFF, // Usage Page (Vendor 0xFFFF)
        0x09, 0x01, // Usage (1)
        0xA1, 0x01, // Collection (Application)
        0x85, 0x05, //   Report ID (5)
        0x09, 0x01, //   Usage (1)
        0x15, 0x00, //   Logical Minimum (0)
        0x26, 0xFF, 0x00, //   Logical Maximum (255)
        0x75, 0x08, //   Report Size (8)
        0x95, 0x1F, //   Report Count (31)
        0x81, 0x02, //   Input (Data,Var,Abs)
        0xC0, // End Collection
    ]
}

/// The boot keyboard collection summary, or `None`.
pub fn keyboard_collection() -> Option<Collection> {
    summarize(&report_descriptor())
        .into_iter()
        .find(|collection| collection.usage_page == 0x0001 && collection.usage == 0x0006)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_descriptor_is_short_enough_for_uhid() {
        let descriptor = report_descriptor();
        assert!(descriptor.len() > 40);
        assert!(
            descriptor.len() < 4096,
            "UHID_CREATE2 carries at most HID_MAX_DESCRIPTOR_SIZE bytes"
        );
    }

    #[test]
    fn the_vendor_collection_is_ffff_slash_2_with_64_byte_feature_and_output() {
        let vendor = vendor_collection().expect("coleção de configuração");
        assert_eq!(vendor.usage_page, 0xFFFF);
        assert_eq!(vendor.usage, 2);
        assert_eq!(vendor.feature_bytes, 64, "feature report de 64 bytes");
        assert_eq!(vendor.output_bytes, 64, "output report de 64 bytes");
        assert_eq!(
            vendor.input_bytes, 0,
            "a coleção de configuração não tem input"
        );
    }

    #[test]
    fn the_boot_keyboard_collection_is_8_byte_input_and_1_byte_led_output() {
        let keyboard = keyboard_collection().expect("coleção de teclado");
        assert_eq!(keyboard.usage_page, 0x0001);
        assert_eq!(keyboard.usage, 0x0006);
        assert_eq!(
            keyboard.input_bytes, 8,
            "modificadores + reservado + seis teclas"
        );
        assert_eq!(keyboard.output_bytes, 1, "cinco bits de LED + padding");
    }

    #[test]
    fn the_bytes_contain_the_documented_items() {
        let descriptor = report_descriptor();
        // Vendor usage page, usage 2, 64 → 64-byte feature, output.
        assert!(descriptor
            .windows(5)
            .any(|w| w == [0x06, 0xFF, 0xFF, 0x09, 0x02]));
        assert!(descriptor.windows(2).any(|w| w == [0x95, 0x40]));
        assert!(descriptor.windows(2).any(|w| w == [0xB1, 0x02]));
        assert!(descriptor.windows(2).any(|w| w == [0x91, 0x02]));
        // Boot keyboard usage.
        assert!(descriptor.windows(4).any(|w| w == [0x05, 0x01, 0x09, 0x06]));
        // No Report ID item: report id 0 for every report.
        assert!(
            !descriptor.iter().any(|byte| byte == &0x85),
            "report ID 0 means the descriptor carries no Report ID item"
        );
    }

    #[test]
    fn report_id_zero_is_what_the_transport_expects() {
        assert_eq!(REPORT_LEN, 64);
        assert_eq!(VENDOR_USAGE_PAGE, epomaker_hid::VENDOR_USAGE_PAGE);
        assert_eq!(VENDOR_USAGE, epomaker_hid::VENDOR_USAGE);
    }
}
