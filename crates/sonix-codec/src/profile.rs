//! Profile detection from the HID report descriptor.
//!
//! The rule this module implements comes from `docs/PROTOCOL.md:24`:
//!
//! > A device counts as family B when it has `0xFF13` and no `0xFF67`.
//!
//! and `docs/MACOS-800A.md:25-26`:
//!
//! > A device counts as this profile only if it exposes FF13 and no FF67.
//!
//! `docs/PROTOCOL.md:12-13` states the reason plainly: "Commands must be
//! selected by endpoint profile, not PID or OS alone." [`InterfaceDescriptor`]
//! therefore carries no VID/PID field at all — classification by PID is not
//! merely discouraged here, it is unrepresentable.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Usage page of the family-B control interface: 64-byte feature reports.
///
/// `docs/MACOS-800A.md:15` — "interface 3, usage page FF13, 64-byte
/// input/output/feature, report ID 0".
pub const USAGE_PAGE_CONTROL_FEATURE: u16 = 0xFF13;

/// Usage page of the family-A TFT bulk interface (4104-byte output reports).
///
/// `docs/PROTOCOL.md:24` — "1× iface 3 (TFT upload, usage page `0xFF67`)";
/// `crates/ak820-protocol/src/device.rs:81` — `TFT_USAGE_PAGE = 0xFF67`.
pub const USAGE_PAGE_TFT_BULK: u16 = 0xFF67;

/// Usage page of the screen-data interface: 4096-byte output, 64-byte input.
///
/// Family A: control (`docs/PROTOCOL.md:24`, "1× iface 2 (control, usage page
/// `0xFF68`)"). Family B: TFT data (`docs/MACOS-800A.md:16`).
pub const USAGE_PAGE_TFT_DATA: u16 = 0xFF68;

/// Usage pages the web driver accepts as a *control* endpoint, in the order it
/// prefers them.
///
/// `crates/ak820-protocol/src/device.rs:74` — `CONTROL_USAGE_PAGES`; the same
/// list appears in the vendor bundle as `va = [65384, 65408, 65376, 65280,
/// 65281, 65307]` (`re/vendor/bundle.pretty.js:21481`).
pub const CONTROL_USAGE_PAGES: [u16; 6] = [0xFF68, 0xFF80, 0xFF60, 0xFF00, 0xFF01, 0xFF1B];

/// Output-report length of the family-A TFT interface (8-byte chunk header +
/// 4096-byte payload).
///
/// `docs/PROTOCOL.md:204` — "its descriptor advertises a 4104-byte output
/// report (found via `ak820 hid-descriptors`)".
pub const WEB_TFT_REPORT_LEN: u16 = 4104;

/// Output-report length that marks a family-B screen interface.
///
/// `docs/MACOS-800A.md:16` — "2 | FF68 | 64-byte input, 4096-byte output,
/// report ID 0 | TFT data".
pub const FEATURE_TFT_REPORT_LEN: u16 = 4096;

/// One HID interface as the caller read it from the descriptor.
///
/// Deliberately no `vid`, no `pid`, no `product`: those three values are shared
/// across incompatible firmware (see `docs/PROTOCOL.md:19-24`) and must not be
/// able to influence the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceDescriptor {
    /// `bInterfaceNumber`.
    pub interface: u8,
    /// Usage page of the top-level application collection.
    pub usage_page: u16,
    /// Feature-report length in bytes, if the interface declares one.
    pub feature_report_len: Option<u16>,
    /// Output-report length in bytes, if the interface declares one.
    pub output_report_len: Option<u16>,
    /// Whether the interface exposes interrupt endpoints (needed for the
    /// 4096-byte screen pages).
    pub has_interrupt_endpoints: bool,
}

impl InterfaceDescriptor {
    /// Convenience constructor for tests and callers that only know the shape.
    pub const fn new(
        interface: u8,
        usage_page: u16,
        feature_report_len: Option<u16>,
        output_report_len: Option<u16>,
        has_interrupt_endpoints: bool,
    ) -> Self {
        Self {
            interface,
            usage_page,
            feature_report_len,
            output_report_len,
            has_interrupt_endpoints,
        }
    }
}

/// Which of the two incompatible command sets a device speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Profile {
    /// Family B: `04 <cmd>` 64-byte feature reports on `0xFF13`, screen data on
    /// `0xFF68` (AK820 ANSI 800A, Aula / Epomaker F108 Pro).
    FeatureFf13,
    /// Family A: `AA`/`55` frames on the web driver's vendor endpoint,
    /// 4104-byte TFT chunks on `0xFF67` (AK820 Pro firmware 1.07 and later).
    WebAa55,
}

impl Profile {
    /// Which of the two framings this profile uses.
    pub const fn framing(&self) -> &'static str {
        match self {
            Profile::FeatureFf13 => "04 <cmd> <sub>, LE u16 @8..10, 64-byte feature report",
            Profile::WebAa55 => "0xAA magic, cmd @1, 8-byte header + 56-byte payload",
        }
    }

    /// Feature availability, mirroring `crates/ak820-protocol/src/capabilities.rs`
    /// and `docs/MACOS-800A.md:34-47`.
    pub const fn capabilities(&self) -> Capabilities {
        match self {
            Profile::WebAa55 => Capabilities {
                lighting: true,
                per_key_color: true,
                keymap: true,
                fn_keymap: true,
                macros: true,
                device_info: true,
                clock_sync: true,
                sleep_timer: true,
                lcd_upload: true,
                bootloader: false,
            },
            Profile::FeatureFf13 => Capabilities {
                lighting: true,
                per_key_color: true,
                // `docs/MACOS-800A.md:233-238` refused the table because the
                // GUI's logical order was not reconstructed. Two upstream
                // projects publish it: `gha-projects/ak820-mac
                // docs/PROTOCOL.md:78-96` (the full ANSI `key_index` list) and
                // `parsiya/f108-pro ai-docs/key-map.md:5-16,20-160` (same
                // numbering, "Light index matches key index 1:1"). The order
                // is therefore ANSI-established and the flag says so. ISO has
                // no table: `encode_ansi_keymap` refuses ISO-only keys with
                // `Error::AnsiOnly` and `ISO_LAYOUT_SUPPORTED` stays false.
                keymap: true,
                fn_keymap: true,
                macros: false,
                device_info: false,
                clock_sync: true,
                sleep_timer: true,
                lcd_upload: true,
                bootloader: false,
            },
        }
    }
}

/// Per-profile feature availability. Kept as plain booleans so the UI layer can
/// gate controls without matching on protocol strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Global lighting effects (20 modes).
    pub lighting: bool,
    /// Per-key colour bank.
    pub per_key_color: bool,
    /// Base-layer keymap write with a known slot encoding.
    pub keymap: bool,
    /// Fn-layer keymap write with a known slot encoding.
    pub fn_keymap: bool,
    /// Onboard macro storage.
    pub macros: bool,
    /// `GET_DEVICE_INFO` with a decoded layout.
    pub device_info: bool,
    /// RTC / clock sync.
    pub clock_sync: bool,
    /// Idle sleep timer.
    pub sleep_timer: bool,
    /// LCD/TFT image upload.
    pub lcd_upload: bool,
    /// ISP/DFU entry. **False for every profile**: no open implementation.
    pub bootloader: bool,
}

/// Outcome of [`resolve`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedProfile {
    /// Which command set to use.
    pub profile: Profile,
    /// Interface carrying control frames.
    pub control_interface: u8,
    /// Usage page of the control interface.
    pub control_usage_page: u16,
    /// Interface carrying screen data, when the board has a screen.
    pub data_interface: Option<u8>,
    /// Usage page of the screen interface.
    pub data_usage_page: Option<u16>,
    /// Human-readable reason, for logs and bug reports.
    pub evidence: &'static str,
}

impl ResolvedProfile {
    /// Convenience: is this the 64-byte feature-report family?
    pub const fn is_feature_family(&self) -> bool {
        matches!(self.profile, Profile::FeatureFf13)
    }

    /// Capabilities of the resolved profile.
    pub const fn capabilities(&self) -> Capabilities {
        self.profile.capabilities()
    }
}

/// Classify a descriptor set.
///
/// Rules, in order:
///
/// 1. `0xFF13` present and `0xFF67` absent → [`Profile::FeatureFf13`], control
///    on `0xFF13`, data on `0xFF68` when present.
/// 2. `0xFF67` present → [`Profile::WebAa55`]. This wins even when `0xFF13` is
///    also present: `device.rs:135-137` keeps a family-A board on its protocol
///    because "`0xFF13` on a family-A board is unverified".
/// 3. Neither → error naming the usage pages that were seen, so a bug report
///    alone is enough to extend the table.
///
/// The function takes no PID argument by design.
pub fn resolve(descriptors: &[InterfaceDescriptor]) -> Result<ResolvedProfile> {
    let ff13 = descriptors
        .iter()
        .find(|d| d.usage_page == USAGE_PAGE_CONTROL_FEATURE);
    let ff67 = descriptors
        .iter()
        .find(|d| d.usage_page == USAGE_PAGE_TFT_BULK);
    let ff68 = descriptors
        .iter()
        .find(|d| d.usage_page == USAGE_PAGE_TFT_DATA);

    if let Some(tft) = ff67 {
        // Family A. Prefer control pages in the web driver's own order.
        let control = CONTROL_USAGE_PAGES
            .iter()
            .find_map(|page| descriptors.iter().find(|d| d.usage_page == *page))
            .ok_or_else(|| {
                Error::AmbiguousProfile(format!(
                    "0xFF67 TFT interface present but no control interface among {:04X?}",
                    CONTROL_USAGE_PAGES
                ))
            })?;
        return Ok(ResolvedProfile {
            profile: Profile::WebAa55,
            control_interface: control.interface,
            control_usage_page: control.usage_page,
            data_interface: Some(tft.interface),
            data_usage_page: Some(tft.usage_page),
            evidence: "0xFF67 bulk interface present: web AA/55 profile",
        });
    }

    if let Some(control) = ff13 {
        return Ok(ResolvedProfile {
            profile: Profile::FeatureFf13,
            control_interface: control.interface,
            control_usage_page: control.usage_page,
            data_interface: ff68.map(|d| d.interface),
            data_usage_page: ff68.map(|d| d.usage_page),
            evidence: "0xFF13 feature interface present, 0xFF67 absent: legacy feature profile",
        });
    }

    let seen: Vec<String> = descriptors
        .iter()
        .map(|d| format!("if{}={:04X}", d.interface, d.usage_page))
        .collect();
    Err(Error::UnknownProfile(format!(
        "no 0xFF13 and no 0xFF67 among [{}]",
        seen.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ak820_800a() -> Vec<InterfaceDescriptor> {
        // Nine collections, condensed to the two vendor ones that matter.
        // `docs/MACOS-800A.md:13-16`.
        vec![
            InterfaceDescriptor::new(0, 0x0001, None, None, false),
            InterfaceDescriptor::new(1, 0x000C, None, None, false),
            InterfaceDescriptor::new(2, 0xFF68, Some(64), Some(4096), true),
            InterfaceDescriptor::new(3, 0xFF13, Some(64), Some(64), false),
        ]
    }

    fn ak820_web() -> Vec<InterfaceDescriptor> {
        // `docs/PROTOCOL.md:24`.
        vec![
            InterfaceDescriptor::new(1, 0x0001, None, None, false),
            InterfaceDescriptor::new(2, 0xFF68, Some(64), Some(64), false),
            InterfaceDescriptor::new(3, 0xFF67, Some(64), Some(4104), true),
        ]
    }

    #[test]
    fn ff13_without_ff67_is_the_feature_profile() {
        let r = resolve(&ak820_800a()).unwrap();
        assert_eq!(r.profile, Profile::FeatureFf13);
        assert_eq!(r.control_interface, 3);
        assert_eq!(r.control_usage_page, 0xFF13);
        assert_eq!(r.data_interface, Some(2));
        assert_eq!(r.data_usage_page, Some(0xFF68));
        assert!(r.is_feature_family());
    }

    #[test]
    fn ff67_is_the_web_profile_even_with_ff13_present() {
        let mut descriptors = ak820_web();
        descriptors.push(InterfaceDescriptor::new(4, 0xFF13, Some(64), Some(64), false));
        let r = resolve(&descriptors).unwrap();
        assert_eq!(r.profile, Profile::WebAa55);
        assert_eq!(r.control_interface, 2);
        assert_eq!(r.data_interface, Some(3));
        assert_eq!(r.data_usage_page, Some(0xFF67));
    }

    #[test]
    fn same_pid_different_usage_pages_resolve_differently() {
        // Both boards enumerate as 0C45:800A; the profile is decided by the
        // descriptor alone. Modelled as a PID -> descriptor map so the point
        // is explicit even though `resolve` cannot see a PID.
        let boards: [(u16, Vec<InterfaceDescriptor>); 2] =
            [(0x800A, ak820_800a()), (0x800A, ak820_web())];
        let profiles: Vec<Profile> = boards
            .iter()
            .map(|(_, d)| resolve(d).unwrap().profile)
            .collect();
        assert_eq!(profiles, vec![Profile::FeatureFf13, Profile::WebAa55]);
    }

    #[test]
    fn different_pids_same_descriptor_resolve_identically() {
        let pids = [0x8009u16, 0x800A, 0xFEFE];
        let first = resolve(&ak820_800a()).unwrap();
        for pid in pids {
            let _ = pid; // no API takes it; asserted structurally below
            assert_eq!(resolve(&ak820_800a()).unwrap(), first);
        }
    }

    #[test]
    fn empty_and_keyboard_only_sets_are_refused() {
        assert!(matches!(
            resolve(&[]),
            Err(Error::UnknownProfile(_))
        ));
        let keyboard_only = vec![InterfaceDescriptor::new(0, 0x0001, Some(8), None, false)];
        match resolve(&keyboard_only) {
            Err(Error::UnknownProfile(msg)) => assert!(msg.contains("0xFF13")),
            other => panic!("expected UnknownProfile, got {other:?}"),
        }
    }

    #[test]
    fn ff67_without_any_control_page_is_ambiguous_not_guessed() {
        let set = vec![InterfaceDescriptor::new(3, 0xFF67, None, Some(4104), true)];
        assert!(matches!(
            resolve(&set),
            Err(Error::AmbiguousProfile(_))
        ));
    }

    #[test]
    fn control_page_preference_follows_the_web_driver_order() {
        let set = vec![
            InterfaceDescriptor::new(1, 0xFF00, Some(64), None, false),
            InterfaceDescriptor::new(2, 0xFF68, Some(64), None, false),
            InterfaceDescriptor::new(3, 0xFF67, None, Some(4104), true),
        ];
        let r = resolve(&set).unwrap();
        assert_eq!(r.control_usage_page, 0xFF68);
        assert_eq!(r.control_interface, 2);
    }

    #[test]
    fn capability_matrix_matches_upstream() {
        let feature = Profile::FeatureFf13.capabilities();
        assert!(feature.lighting && feature.per_key_color && feature.lcd_upload);
        assert!(
            feature.keymap && feature.fn_keymap,
            "ANSI key table order is published (gha PROTOCOL.md:78-96)"
        );
        assert!(!feature.macros && !feature.device_info);

        let web = Profile::WebAa55.capabilities();
        assert!(web.keymap && web.macros && web.device_info && web.lcd_upload);
        assert!(!web.bootloader && !feature.bootloader);
    }
}
