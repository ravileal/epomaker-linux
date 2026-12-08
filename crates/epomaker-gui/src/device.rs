//! Which boards are attached, and what the catalogue says about them.
//!
//! Discovery is the vendor registry's own filter (`usage page 0xFFFF`, `usage
//! 2`), the collection the Windows configurator binds to. A USB pair is not a
//! model — five vendor models share `3151:5030` — so the panel shows the pair,
//! the catalogue label and the protocol family, and never pretends a single
//! row is "the" board when the catalogue lists several.

use epomaker_hid::discovery::Interface;
use epomaker_hid::{VENDOR_USAGE, VENDOR_USAGE_PAGE};
use epomaker_registry::{Confidence, Family, Registry};

use rust_i18n::t;

/// What the catalogue says about a mouse: the sensor and the ceilings it
/// declares. Only present for the CH585 mouse lineage, so the UI can hide the
/// mouse tab for every keyboard instead of guessing from the product name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseInfo {
    /// Sensor model the vendor declares, when it declares one. Several CH585
    /// rows leave it `null`; a missing model disables the sensor-dependent
    /// controls rather than assuming a sensor.
    pub sensor: Option<String>,
    /// DPI ceiling the config class declares.
    pub max_dpi: u16,
    /// DPI floor the device record declares (`dpi.min`), default 50.
    pub min_dpi: u16,
    /// Base DPI step the device record declares (`dpi.delt`), default 50.
    pub dpi_step: u16,
    /// Report rates the model exposes, ascending.
    pub polling_hz: Vec<u16>,
    /// Sleep ranges the model declares (`sleepTimers`), per radio. `None` when
    /// the record publishes no bounds; the editor then keeps the supplier-wide
    /// 0..=65535 and says the model did not narrow it.
    pub sleep: Option<MouseSleepBounds>,
}

/// One model-declared sleep threshold, in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SleepBounds {
    pub min: u16,
    pub max: u16,
    pub default_seconds: u16,
}

impl SleepBounds {
    /// Clamp an edited value into the model's range, never into a guessed one.
    pub fn clamp(&self, seconds: u16) -> u16 {
        seconds.clamp(self.min, self.max.max(self.min))
    }
}

/// The two radio timers, each optional because a record may publish one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseSleepBounds {
    pub wireless: Option<SleepBounds>,
    pub bluetooth: Option<SleepBounds>,
}

/// The panel the catalogue declares for one USB pair.
///
/// `confidence` is kept so the tab can say whether the vendor record named the
/// screen or only the config class implied it. When the catalogue has no value
/// at all, `screen` is `None` and the caller shows `screen_reason` instead of a
/// button — the HE65 V2 pair (`3151:5030`) is exactly that case: its class sets
/// `isSupportOLED=false`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenInfo {
    /// `oled` / `tft` / `declared`.
    pub kind: String,
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub confidence: Confidence,
    /// The catalogue row's own source line, cited in the tab.
    pub source: String,
}

/// One board as the device panel shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardInfo {
    pub vendor_id: u16,
    pub product_id: u16,
    /// `product_string` the kernel reports for the configuration collection.
    pub product: Option<String>,
    /// Catalogue label of the record that matches the pair.
    pub model: String,
    /// Human family name ("ROYUAN gen2").
    pub family: String,
    /// Family slug the region API expects (`gen2`), empty when unsupported.
    pub family_key: Option<&'static str>,
    /// How many catalogue records share this USB pair.
    pub records: usize,
    /// Every distinct model name the pair resolves to.
    pub candidates: Vec<String>,
    /// The configuration collection (0xFFFF/2) is present.
    pub config_collection: bool,
    /// The catalogue marks this pair as a magnetic-axis board. Only these can
    /// take the `0x65` SnapKey path; every other board binds through the keymap.
    pub magnetic: bool,
    /// Number of HID interfaces the board exposes.
    pub interfaces: usize,
    /// `Some` only for a mouse the catalogue resolves as CH585.
    pub mouse: Option<MouseInfo>,
    /// Panel declared for this pair, when the catalogue has one.
    pub screen: Option<ScreenInfo>,
    /// Why there is no screen, measured from the catalogue (the source line of
    /// the rows that say there is none).
    pub screen_reason: Option<String>,
}

impl BoardInfo {
    pub fn usb(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor_id, self.product_id)
    }

    /// True when the pair is unambiguous in the catalogue.
    pub fn is_unique(&self) -> bool {
        self.records <= 1
    }

    /// The board can be addressed by the proven gen2 slot flow.
    pub fn supports_slot_write(&self) -> bool {
        self.family_key == Some("gen2") && self.config_collection
    }

    /// The catalogue resolved this pair as a CH585 mouse.
    pub fn is_mouse(&self) -> bool {
        self.mouse.is_some()
    }

    /// A keyboard this GUI can read settings from (gen2 / yc500).
    pub fn is_keyboard(&self) -> bool {
        matches!(self.family_key, Some("gen2") | Some("yc500"))
    }

    /// The catalogue declares a magnetic-axis board, so SnapKey can travel as
    /// `SET_MULTI_MAGNETISM 0x65` (MDS cannot: see `royuan_codec::snap_key`).
    pub fn is_magnetic(&self) -> bool {
        self.magnetic
    }

    /// The catalogue names a panel for this pair.
    pub fn has_screen(&self) -> bool {
        self.screen.is_some()
    }

    /// The geometry line the tab prints, e.g. `320x172 (oled)`.
    pub fn screen_geometry(&self) -> Option<String> {
        self.screen
            .as_ref()
            .map(|screen| match (screen.width, screen.height) {
                (Some(width), Some(height)) => format!("{width}x{height} ({})", screen.kind),
                _ => format!("{} (sem geometria publicada)", screen.kind),
            })
    }

    /// [`BoardInfo::screen_geometry`] in the current locale.
    pub fn screen_geometry_localized(&self) -> Option<String> {
        self.screen
            .as_ref()
            .map(|screen| match (screen.width, screen.height) {
                (Some(width), Some(height)) => format!("{width}x{height} ({})", screen.kind),
                _ => t!("device.screen_no_geometry", kind = screen.kind).into_owned(),
            })
    }

    pub fn summary(&self) -> String {
        format!(
            "{} — {} ({}) — {} interface(s)",
            self.usb(),
            self.model,
            self.family,
            self.interfaces
        )
    }

    /// [`BoardInfo::summary`] in the current locale.
    pub fn summary_localized(&self) -> String {
        t!(
            "device.summary",
            usb = self.usb(),
            model = self.model.as_str(),
            family = self.family.as_str(),
            interfaces = self.interfaces
        )
        .into_owned()
    }
}

/// Family slug understood by the region API, or `None`.
pub fn family_key(family: Family) -> Option<&'static str> {
    match family {
        Family::RoyuanGen2 => Some("gen2"),
        Family::RoyuanYc500 => Some("yc500"),
        Family::QmkVia => Some("via"),
        Family::Ruilianwei => Some("ruilianwei"),
        Family::RoyuanCh585 => Some("ch585"),
        _ => None,
    }
}

/// Family name for display.
pub fn family_label(family: Family) -> &'static str {
    match family {
        Family::RoyuanGen2 => "ROYUAN gen2",
        Family::RoyuanYc500 => "ROYUAN yc500",
        Family::QmkVia => "QMK/VIA",
        Family::Ruilianwei => "Ruilianwei",
        Family::RoyuanCh585 => "ROYUAN CH585",
        Family::Pan1080 => "Pan1080",
        Family::Huafenda => "Huafenda",
        Family::OemSdk => "OEM SDK",
        Family::Sonix => "Sonix",
        Family::Unknown => "desconhecida",
    }
}

/// [`family_label`] in the current locale: the catalogue names are proper
/// nouns and stay as they are; only the unknown fallback is translated.
pub fn family_label_localized(family: Family) -> String {
    match family {
        Family::Unknown => t!("device.family_unknown").into_owned(),
        other => family_label(other).to_string(),
    }
}

/// Casefolded, vendor-prefix-free tokens of a product string or catalogue
/// label. `HE65 V2`, `EPOMAKER HE65 V2` and `EPOMAKER HE65 V2 TMR` share them.
fn product_tokens(value: &str) -> Vec<String> {
    value
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty() && *token != "epomaker")
        .map(str::to_string)
        .collect()
}

/// True when the USB product string names the catalogue label. Tokens compare
/// as a set (`HE65 V2` against `… HE65 V2 TMR`) and a joined form catches
/// strings that omit the spaces (`HE65V2`).
fn product_matches(product: &str, label: &str) -> bool {
    let wanted = product_tokens(product);
    if wanted.is_empty() {
        return false;
    }
    let offered = product_tokens(label);
    wanted.iter().all(|token| offered.contains(token))
        || offered.concat().contains(&wanted.concat())
}

/// Resolve a list of HID interfaces into the boards the catalogue knows.
///
/// Pure: the caller passes what `discovery::enumerate()` returned, so this can
/// be tested without a keyboard plugged in.
pub fn resolve(interfaces: &[Interface]) -> Vec<BoardInfo> {
    let registry = Registry::embedded();
    let mut pairs: Vec<(u16, u16)> = Vec::new();
    for interface in interfaces {
        let pair = (interface.vendor_id, interface.product_id);
        if !pairs.contains(&pair) {
            pairs.push(pair);
        }
    }

    let mut out = Vec::new();
    for (vendor_id, product_id) in pairs {
        let records = registry.by_usb_ids(vendor_id, product_id);
        if records.is_empty() {
            continue;
        }
        let own: Vec<&Interface> = interfaces
            .iter()
            .filter(|i| i.vendor_id == vendor_id && i.product_id == product_id)
            .collect();
        let config_collection = own.iter().any(|i| i.is(VENDOR_USAGE_PAGE, VENDOR_USAGE));
        let product = own.iter().find_map(|i| i.product.clone());
        // Several models share this pair; the USB product string is the only
        // per-board evidence, so it picks both the label and the family.
        let selected = product
            .as_deref()
            .and_then(|product| {
                records
                    .iter()
                    .position(|record| product_matches(product, record.label()))
            })
            .unwrap_or(0);
        let family = records[selected].family();
        let mut candidates: Vec<String> = Vec::new();
        for record in &records {
            let label = record.label().to_string();
            if !candidates.contains(&label) {
                candidates.push(label);
            }
        }
        let model = records
            .get(selected)
            .map(|record| record.label().to_string())
            .unwrap_or_else(|| t!("device.no_name").into_owned());
        let mouse = mouse_info(&registry, vendor_id, product_id, family);
        let (screen, screen_reason) = screen_info(&registry, vendor_id, product_id);
        let magnetic = registry
            .model_configs(vendor_id, product_id)
            .iter()
            .any(|config| config.magnetic_axis);
        out.push(BoardInfo {
            vendor_id,
            product_id,
            product,
            model,
            family: family_label(family).to_string(),
            family_key: family_key(family),
            records: records.len(),
            candidates,
            config_collection,
            magnetic,
            interfaces: own.len(),
            mouse,
            screen,
            screen_reason,
        });
    }
    out.sort_by(|a, b| a.usb().cmp(&b.usb()));
    out
}

/// Screen capability for one USB pair, with the reason when there is none.
///
/// The value wins over the hole (a pair can list several catalogue rows); when
/// every row is `unknown`, the first row's source line becomes the measured
/// reason the tab prints instead of a button.
pub fn screen_info(
    registry: &Registry,
    vendor_id: u16,
    product_id: u16,
) -> (Option<ScreenInfo>, Option<String>) {
    let rows = registry.capabilities_for_usb(vendor_id, product_id);
    if rows.is_empty() {
        return (
            None,
            Some(
                t!(
                    "device.screen_no_capabilities",
                    pair = format!("{vendor_id:04x}:{product_id:04x}")
                )
                .into_owned(),
            ),
        );
    };
    if let Some(row) = rows.iter().find(|row| row.screen.value.is_some()) {
        let screen = row.screen.value.as_ref().expect("filtrado");
        return (
            Some(ScreenInfo {
                kind: screen.kind.clone(),
                width: screen.width,
                height: screen.height,
                confidence: row.screen.confidence,
                source: row.screen.source.clone(),
            }),
            None,
        );
    }
    let mut sources: Vec<&str> = rows
        .iter()
        .map(|row| row.screen.source.as_str())
        .filter(|source| !source.trim().is_empty())
        .collect();
    sources.dedup();
    let source = sources
        .first()
        .map(|source| (*source).to_string())
        .unwrap_or_else(|| t!("device.no_source_declared").into_owned());
    (
        None,
        Some(
            t!(
                "device.screen_none_reason",
                pair = format!("{vendor_id:04x}:{product_id:04x}"),
                count = rows.len(),
                source = source.as_str()
            )
            .into_owned(),
        ),
    )
}

/// Mouse capabilities for a CH585 pair, from the catalogue's per-row record.
///
/// Only the CH585 lineage counts as a mouse here: the family enum already says
/// so (`RoyuanCh585` is the 8 kHz mouse stack), and a row with a known sensor
/// is treated the same way. Everything else stays `None`, so no keyboard ever
/// grows a mouse tab.
pub fn mouse_info(
    registry: &Registry,
    vendor_id: u16,
    product_id: u16,
    family: Family,
) -> Option<MouseInfo> {
    let rows = registry.capabilities_for_usb(vendor_id, product_id);
    let ch585 = family == Family::RoyuanCh585
        || rows.iter().any(|row| {
            row.family
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case("RoyuanCh585"))
        });
    if !ch585 {
        return None;
    }
    let sensor = rows
        .iter()
        .find_map(|row| row.sensor.value.as_ref().and_then(|s| s.model.clone()))
        .filter(|name| !name.is_empty());
    let max_dpi = rows
        .iter()
        .filter_map(|row| row.sensor.value.as_ref().and_then(|s| s.max_dpi))
        .max()
        .unwrap_or(0);
    // Faixa e passo do registro do dispositivo (`dpi.min` / `dpi.delt`), não da
    // classe de capacidade: `by_usb_ids` traz o `Device` com o bloco `dpi`.
    let devices = registry.by_usb_ids(vendor_id, product_id);
    let min_dpi = devices
        .iter()
        .filter_map(|device| device.dpi.as_ref().and_then(|dpi| dpi.min))
        .fold(f32::INFINITY, f32::min);
    let min_dpi = if min_dpi.is_finite() { min_dpi } else { 50.0 };
    let dpi_step = devices
        .iter()
        .filter_map(|device| device.dpi.as_ref().and_then(|dpi| dpi.step))
        .find(|step| *step > 0.0)
        .unwrap_or(50.0);
    let mut polling_hz: Vec<u16> = rows
        .iter()
        .filter_map(|row| row.polling_hz.value.clone())
        .flatten()
        .collect();
    polling_hz.sort_unstable();
    polling_hz.dedup();
    let sleep = sleep_bounds(&devices);
    Some(MouseInfo {
        sensor,
        max_dpi: max_dpi.min(u16::MAX as u32) as u16,
        min_dpi: (min_dpi as u32).clamp(50, 52_000) as u16,
        dpi_step: (dpi_step as u32).clamp(1, 52_000) as u16,
        polling_hz,
        sleep,
    })
}

fn bounds_of(range: Option<&epomaker_registry::SleepRange>) -> Option<SleepBounds> {
    let range = range?;
    let (min, max) = (range.min?, range.max?);
    let min = u16::try_from(min).ok()?;
    let max = u16::try_from(max).ok()?;
    if max < min {
        return None;
    }
    Some(SleepBounds {
        min,
        max,
        default_seconds: range
            .default_seconds
            .and_then(|value| u16::try_from(value).ok())
            .unwrap_or(min)
            .clamp(min, max),
    })
}

/// Read `sleepTimers` from every record for the pair; the first record that
/// declares a bounds pair wins, so two rows can never average into one.
fn sleep_bounds(devices: &[&epomaker_registry::Device]) -> Option<MouseSleepBounds> {
    let mut out = MouseSleepBounds::default();
    for device in devices {
        let Some(timers) = device.sleep_timers.as_ref() else {
            continue;
        };
        if out.wireless.is_none() {
            out.wireless = bounds_of(
                timers
                    .sleep_24
                    .as_ref()
                    .and_then(|profile| profile.sleep.as_ref()),
            );
        }
        if out.bluetooth.is_none() {
            out.bluetooth = bounds_of(
                timers
                    .sleep_bt
                    .as_ref()
                    .and_then(|profile| profile.sleep.as_ref()),
            );
        }
    }
    if out.wireless.is_none() && out.bluetooth.is_none() {
        None
    } else {
        Some(out)
    }
}

/// Enumerate the live HID tree and resolve it.
pub fn scan() -> Result<Vec<BoardInfo>, String> {
    let interfaces = epomaker_hid::discovery::enumerate().map_err(|error| error.to_string())?;
    Ok(resolve(&interfaces))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(vid: u16, pid: u16, page: u16, usage: u16, product: Option<&str>) -> Interface {
        Interface {
            vendor_id: vid,
            product_id: pid,
            interface_number: 2,
            usage_page: page,
            usage,
            product: product.map(str::to_string),
        }
    }

    #[test]
    fn the_he65_pair_resolves_to_gen2_and_reports_its_shared_catalogue_rows() {
        let interfaces = vec![
            iface(0x3151, 0x5030, 0x0001, 0x06, Some("HE65 V2")),
            iface(0x3151, 0x5030, 0xFFFF, 0x02, Some("HE65 V2")),
        ];
        let boards = resolve(&interfaces);
        assert_eq!(boards.len(), 1);
        let board = &boards[0];
        assert_eq!(board.usb(), "3151:5030");
        assert_eq!(board.family, "ROYUAN gen2");
        assert_eq!(board.family_key, Some("gen2"));
        assert!(board.config_collection, "0xFFFF/2 está na lista");
        assert_eq!(board.interfaces, 2);
        assert!(board.records >= 2, "o par é compartilhado no catálogo");
        assert!(!board.is_unique());
        assert!(board.supports_slot_write());
        assert!(board.summary().contains("3151:5030"));
    }

    #[test]
    fn a_board_without_the_config_collection_cannot_take_a_slot_write() {
        let interfaces = vec![iface(0x3151, 0x5030, 0x0001, 0x06, None)];
        let board = &resolve(&interfaces)[0];
        assert!(!board.config_collection);
        assert!(!board.supports_slot_write());
    }

    #[test]
    fn unknown_vendors_are_dropped_instead_of_guessed() {
        let interfaces = vec![
            iface(0x046D, 0xC52B, 0xFFFF, 0x02, Some("Logitech receiver")),
            iface(0x3151, 0x5030, 0xFFFF, 0x02, None),
        ];
        let boards = resolve(&interfaces);
        assert_eq!(boards.len(), 1, "só a placa do catálogo entra");
        assert_eq!(boards[0].vendor_id, 0x3151);
    }

    #[test]
    fn every_catalogue_family_maps_to_a_region_slug_or_to_none() {
        for family in [
            Family::RoyuanGen2,
            Family::RoyuanYc500,
            Family::QmkVia,
            Family::Ruilianwei,
        ] {
            assert!(family_key(family).is_some(), "{family:?} sem slug");
            assert!(!family_label(family).is_empty());
        }
        assert_eq!(family_key(Family::Sonix), None);
    }

    #[test]
    fn the_he65_pair_has_no_screen_and_the_rt85_pair_declares_one() {
        let registry = Registry::embedded();
        let (screen, reason) = screen_info(&registry, 0x3151, 0x5030);
        assert!(screen.is_none());
        let reason = reason.expect("motivo medido");
        assert!(reason.contains("3151:5030"), "{reason}");
        assert!(reason.contains("isSupportOLED=false"), "{reason}");

        let (screen, reason) = screen_info(&registry, 0x3151, 0x5002);
        assert!(reason.is_none());
        let screen = screen.expect("RT85 declara tela");
        assert_eq!((screen.width, screen.height), (Some(320), Some(172)));
        assert_eq!(screen.kind, "oled");
        assert_eq!(screen.confidence, Confidence::ClassInference);
    }

    #[test]
    fn a_ch585_pair_resolves_as_a_mouse_with_its_catalogue_ceilings() {
        let interfaces = vec![iface(0x3151, 0x503A, 0xFFFF, 0x02, Some("EM5 PRO"))];
        let boards = resolve(&interfaces);
        assert_eq!(boards.len(), 1);
        let board = &boards[0];
        assert_eq!(board.family_key, Some("ch585"));
        assert!(board.is_mouse());
        assert!(!board.is_keyboard());
        let mouse = board.mouse.as_ref().expect("mouse resolvido");
        assert_eq!(mouse.max_dpi, 40_000);
        // O registro do par não publica `dpi`; o piso/passo ficam nos defaults.
        assert_eq!((mouse.min_dpi, mouse.dpi_step), (50, 50));
        assert!(mouse.polling_hz.contains(&8_000), "{:?}", mouse.polling_hz);
        assert_eq!(
            mouse.sensor.as_deref(),
            None,
            "o catálogo não declara o sensor do EM5 PRO"
        );
    }

    #[test]
    fn a_keyboard_pair_never_grows_a_mouse_tab() {
        let interfaces = vec![iface(0x3151, 0x5030, 0xFFFF, 0x02, Some("HE65 V2"))];
        let board = &resolve(&interfaces)[0];
        assert!(!board.is_mouse());
        assert!(board.mouse.is_none());
        assert!(board.is_keyboard());
    }

    #[test]
    fn usb_product_string_selects_the_matching_catalogue_record() {
        let he65 = resolve(&[iface(0x3151, 0x5030, 0xFFFF, 0x02, Some("HE65 V2"))]);
        assert_eq!(he65.len(), 1);
        let board = &he65[0];
        assert_ne!(board.model, "EPOMAKER G84 HE", "o USB reporta HE65 V2");
        assert_eq!(board.model, "EPOMAKER HE65 V2 TMR");
        assert!(board.family.contains("gen2"), "{}", board.family);
        assert_eq!(board.family_key, Some("gen2"));
        assert!(board.records >= 5, "records={}", board.records);
        assert!(board.candidates.len() >= 5, "{:?}", board.candidates);
        assert!(
            board.candidates.iter().any(|label| label == "EPOMAKER HE65 V2 TMR"),
            "{:?}",
            board.candidates
        );

        let g84 = resolve(&[iface(0x3151, 0x5030, 0xFFFF, 0x02, Some("G84 HE"))]);
        assert_eq!(g84[0].model, "EPOMAKER G84 HE");

        for product in [None, Some("desconhecido")] {
            let boards = resolve(&[iface(0x3151, 0x5030, 0xFFFF, 0x02, product)]);
            assert_eq!(boards[0].model, "EPOMAKER G84 HE", "produto={product:?}");
        }
    }
}
