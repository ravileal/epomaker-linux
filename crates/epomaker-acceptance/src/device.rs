//! Classificação do dispositivo: hardware físico, UHID virtual ou dublê.
//!
//! O harness não pode aceitar a própria palavra de quem gerou o proof sobre
//! "isto é hardware". A classificação é feita **no momento da execução**, pelo
//! sysfs do nó hidraw que o `hidapi` abriu:
//!
//! * `/sys/devices/.../usbN/.../0003:VVVV:PPPP.*` → hardware;
//! * `/sys/devices/virtual/misc/uhid/...` → dispositivo UHID (virtual), e o
//!   proof guarda o caminho como evidência.
//!
//! O `verify` reconfere que o `device_kind` declarado não contradiz essa
//! evidência: uma prova UHID rotulada como física é recusada.

use std::path::{Path, PathBuf};

use crate::proof::{DeviceKind, DeviceSection};

/// O que o sysfs diz de um nó hidraw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeProbe {
    pub node: PathBuf,
    pub sysfs: Option<PathBuf>,
    pub driver: Option<String>,
    pub uhid: bool,
    /// O descritor publicado pelo nó declara `usage page 0xFFFF / usage 2`.
    pub vendor_collection: bool,
}

/// `true` quando o caminho real do dispositivo está sob `uhid`.
pub fn is_uhid_path(path: &Path) -> bool {
    path.to_string_lossy().contains("/uhid/")
}

fn read_driver(sysfs: &Path) -> Option<String> {
    let uevent = std::fs::read_to_string(sysfs.join("uevent")).ok()?;
    uevent
        .lines()
        .find(|line| line.starts_with("DRIVER="))
        .map(|line| line.trim_start_matches("DRIVER=").to_string())
}

/// Lê o descritor de report do nó e procura a coleção de configuração.
fn has_vendor_collection(sysfs: &Path) -> bool {
    let Ok(descriptor) = std::fs::read(sysfs.join("report_descriptor")) else {
        return false;
    };
    descriptor
        .windows(5)
        .any(|window| window == [0x06, 0xFF, 0xFF, 0x09, 0x02])
}

/// Interroga o sysfs de um `/dev/hidrawN`.
pub fn probe_node(node: &Path) -> NodeProbe {
    let name = node
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let link = Path::new("/sys/class/hidraw").join(&name).join("device");
    let sysfs = std::fs::canonicalize(&link).ok();
    NodeProbe {
        node: node.to_path_buf(),
        driver: sysfs.as_deref().and_then(read_driver),
        uhid: sysfs.as_deref().map(is_uhid_path).unwrap_or(false),
        vendor_collection: sysfs.as_deref().map(has_vendor_collection).unwrap_or(false),
        sysfs,
    }
}

impl NodeProbe {
    pub fn kind(&self) -> DeviceKind {
        if self.uhid {
            DeviceKind::Virtual
        } else {
            DeviceKind::Physical
        }
    }

    pub fn section(&self) -> DeviceSection {
        let kind = self.kind();
        let mut evidence = vec![format!("nó hidraw: {}", self.node.display())];
        match &self.sysfs {
            Some(sysfs) => evidence.push(format!("sysfs: {}", sysfs.display())),
            None => evidence.push("sysfs não resolvido para este nó".to_string()),
        }
        if let Some(driver) = &self.driver {
            evidence.push(format!("driver: {driver}"));
        }
        match kind {
            DeviceKind::Virtual => {
                evidence.push(
                    "o caminho sysfs está sob /virtual/misc/uhid: o dispositivo foi criado por \
                     /dev/uhid, não é hardware USB"
                        .to_string(),
                );
            }
            DeviceKind::Physical => {
                evidence.push("o caminho sysfs é um dispositivo USB anexado".to_string());
            }
            DeviceKind::Simulated => {}
        }
        if self.vendor_collection {
            evidence.push(
                "o descritor do nó declara usage page 0xFFFF / usage 2 (coleção de configuração)"
                    .to_string(),
            );
        }
        DeviceSection {
            kind,
            node: Some(self.node.display().to_string()),
            sysfs: self.sysfs.as_ref().map(|path| path.display().to_string()),
            driver: self.driver.clone(),
            evidence,
        }
    }
}

/// Classifica o dispositivo que o `hidapi` abriria para este filtro.
///
/// Usa exatamente o mesmo filtro do [`epomaker_hid::Transport`]
/// (`vid:pid` + `usage_page`/`usage`), então o nó inspecionado é o nó que o
/// harness vai abrir. Se o nó não puder ser classificado, a execução recusa em
/// vez de adivinhar "hardware".
pub fn inspect(
    vendor_id: u16,
    product_id: u16,
    usage_page: u16,
    usage: u16,
) -> Result<DeviceSection, String> {
    let api = hidapi::HidApi::new().map_err(|error| format!("hidapi: {error}"))?;
    let info = api
        .device_list()
        .find(|device| {
            device.vendor_id() == vendor_id
                && device.product_id() == product_id
                && device.usage_page() == usage_page
                && device.usage() == usage
        })
        .ok_or_else(|| {
            format!(
                "nenhum nó hidraw com {vendor_id:04x}:{product_id:04x} e usage page \
                 {usage_page:#06x}/{usage} para classificar"
            )
        })?;
    let path = info.path().to_string_lossy().into_owned();
    let probe = probe_node(Path::new(&path));
    if probe.sysfs.is_none() {
        return Err(format!(
            "o nó {path} não tem sysfs legível; sem isso não dá para separar hardware de UHID"
        ));
    }
    Ok(probe.section())
}

/// Todos os `vid:pid` que têm pelo menos um nó UHID anexado.
///
/// Usado pelo `probe --virtual` para escolher o alvo virtual quando o catálogo
/// também tem uma placa física anexada.
pub fn virtual_usb_ids() -> Vec<(u16, u16)> {
    let mut ids: Vec<(u16, u16)> = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/hidraw") else {
        return ids;
    };
    for entry in entries.flatten() {
        let link = entry.path().join("device");
        let Ok(sysfs) = std::fs::canonicalize(&link) else {
            continue;
        };
        if !is_uhid_path(&sysfs) {
            continue;
        }
        let Ok(uevent) = std::fs::read_to_string(sysfs.join("uevent")) else {
            continue;
        };
        let Some(line) = uevent
            .lines()
            .find(|line| line.starts_with("HID_ID="))
            .map(|line| line.trim_start_matches("HID_ID="))
        else {
            continue;
        };
        let mut parts = line.split(':');
        let _bus = parts.next();
        let (Some(vendor), Some(product)) = (parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(vendor_id), Ok(product_id)) = (
            u16::from_str_radix(vendor, 16),
            u16::from_str_radix(product, 16),
        ) else {
            continue;
        };
        if !ids.contains(&(vendor_id, product_id)) {
            ids.push((vendor_id, product_id));
        }
    }
    ids
}

/// O primeiro alvo do catálogo que é um dispositivo UHID.
pub fn first_virtual_registry_target(registry: &epomaker_registry::Registry) -> Option<(u16, u16)> {
    virtual_usb_ids()
        .into_iter()
        .find(|(vendor_id, product_id)| !registry.by_usb_ids(*vendor_id, *product_id).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uhid_sysfs_path_classifies_as_virtual() {
        let probe = NodeProbe {
            node: PathBuf::from("/dev/hidraw9"),
            sysfs: Some(PathBuf::from(
                "/sys/devices/virtual/misc/uhid/0003:3151:5054.0012",
            )),
            driver: Some("hid-generic".to_string()),
            uhid: true,
            vendor_collection: true,
        };
        let section = probe.section();
        assert_eq!(section.kind, DeviceKind::Virtual);
        assert!(section
            .evidence
            .iter()
            .any(|evidence| evidence.contains("uhid")));
        assert!(section.sysfs.unwrap().contains("/uhid/"));
    }

    #[test]
    fn a_usb_sysfs_path_classifies_as_physical() {
        let probe = NodeProbe {
            node: PathBuf::from("/dev/hidraw6"),
            sysfs: Some(PathBuf::from(
                "/sys/devices/pci0000:00/0000:02:00.0/usb1/1-8/1-8:1.2/0003:3151:5038.000D",
            )),
            driver: Some("hid-generic".to_string()),
            uhid: false,
            vendor_collection: true,
        };
        assert_eq!(probe.kind(), DeviceKind::Physical);
    }

    #[test]
    fn the_uhid_marker_is_specific_enough() {
        assert!(is_uhid_path(Path::new(
            "/sys/devices/virtual/misc/uhid/0003:3151:5054.0012"
        )));
        assert!(!is_uhid_path(Path::new(
            "/sys/devices/pci0000:00/0000:02:00.0/usb1/1-8/1-8:1.2/0003:3151:5038.000D"
        )));
        // A board whose product string mentions "uhid" is not a virtual device:
        // only the sysfs path decides.
        assert!(!is_uhid_path(Path::new(
            "/sys/devices/pci0000:00/0000:02:00.0/usb1/1-9/1-9:1.0/0003:1234:5678.0001"
        )));
    }
}
