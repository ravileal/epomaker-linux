//! Discovery: find the configuration collection of any supported board.
//!
//! No model is hardcoded here. The set of `(usage_page, usage)` pairs the vendor
//! configurator binds to is read from the extracted registry, so a model that
//! ships a new collection is supported as soon as the registry is regenerated.

/// One HID interface reported by the OS.
#[derive(Debug, Clone)]
pub struct Interface {
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface_number: i32,
    pub usage_page: u16,
    pub usage: u16,
    pub product: Option<String>,
}

impl Interface {
    pub fn is(&self, usage_page: u16, usage: u16) -> bool {
        self.usage_page == usage_page && self.usage == usage
    }
}

/// Every HID interface currently attached, regardless of vendor.
pub fn enumerate() -> Result<Vec<Interface>, super::Error> {
    let api = hidapi::HidApi::new()?;
    Ok(api
        .device_list()
        .map(|d| Interface {
            vendor_id: d.vendor_id(),
            product_id: d.product_id(),
            interface_number: d.interface_number(),
            usage_page: d.usage_page(),
            usage: d.usage(),
            product: d.product_string().map(str::to_string),
        })
        .collect())
}

/// Pick the configuration collection for one device from the candidate pairs the
/// vendor registry declares, in the order the caller supplies them.
pub fn pick_config_collection(
    interfaces: &[Interface],
    vendor_id: u16,
    product_id: u16,
    candidates: &[(u16, u16)],
) -> Option<Interface> {
    candidates.iter().find_map(|(page, usage)| {
        interfaces
            .iter()
            .find(|i| i.vendor_id == vendor_id && i.product_id == product_id && i.is(*page, *usage))
            .cloned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(vid: u16, pid: u16, page: u16, usage: u16) -> Interface {
        Interface {
            vendor_id: vid,
            product_id: pid,
            interface_number: 2,
            usage_page: page,
            usage,
            product: None,
        }
    }

    #[test]
    fn picks_by_preference_order_not_by_index() {
        let list = vec![
            iface(0x3151, 0x5038, 0x0001, 0x06),
            iface(0x3151, 0x5038, 0xFFFF, 0x02),
        ];
        let picked = pick_config_collection(&list, 0x3151, 0x5038, &[(0xFFFF, 2), (0x01, 6)])
            .expect("config collection");
        assert_eq!((picked.usage_page, picked.usage), (0xFFFF, 2));
    }

    #[test]
    fn returns_none_when_usage_pair_is_absent() {
        let list = vec![iface(0x3151, 0x5038, 0x01, 0x06)];
        assert!(pick_config_collection(&list, 0x3151, 0x5038, &[(0xFFFF, 2)]).is_none());
    }
}
