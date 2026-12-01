//! Identidade dos quatro teclados RLW declarados no vendor.

use crate::frame::{REPORT_ID, USAGE, USAGE_PAGE};

/// Par (VID, PID) de um modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceId {
    /// Vendor ID USB.
    pub vendor_id: u16,
    /// Product ID USB.
    pub product_id: u16,
    /// Nome comercial usado pelo vendor.
    pub name: &'static str,
    /// Tipo de configuração: `CL` (HE60 Lite) ou `ML` (HE30 PRO).
    pub config: ConfigFamily,
}

/// Família de configuração — muda contagem de perfis e layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFamily {
    /// `new CL` — 1 perfil de keymap, 61 teclas.
    He60Lite,
    /// `new ML` — 4 perfis (`profileCount = deviceIds.length`), 29 teclas.
    He30Pro,
}

/// VID 睿联威 (0x2E3C).
pub const VENDOR_ID: u16 = 0x2E3C;

/// HE60 Lite (PID 50021 = 0xC365).
pub const HE60_LITE: DeviceId = DeviceId {
    vendor_id: VENDOR_ID,
    product_id: 50021,
    name: "HE60 Lite",
    config: ConfigFamily::He60Lite,
};

/// HE30 PRO, PID 50024 (0xC368).
pub const HE30_PRO_50024: DeviceId = DeviceId {
    vendor_id: VENDOR_ID,
    product_id: 50024,
    name: "EPOMAKER HE30 PRO",
    config: ConfigFamily::He30Pro,
};

/// HE30 PRO, PID 50022 (0xC366).
pub const HE30_PRO_50022: DeviceId = DeviceId {
    vendor_id: VENDOR_ID,
    product_id: 50022,
    name: "EPOMAKER HE30 PRO",
    config: ConfigFamily::He30Pro,
};

/// HE30 PRO, PID 50023 (0xC367).
pub const HE30_PRO_50023: DeviceId = DeviceId {
    vendor_id: VENDOR_ID,
    product_id: 50023,
    name: "EPOMAKER HE30 PRO",
    config: ConfigFamily::He30Pro,
};

/// Todos os modelos registrados.
pub const MODELS: [DeviceId; 4] = [
    HE60_LITE,
    HE30_PRO_50024,
    HE30_PRO_50022,
    HE30_PRO_50023,
];

impl DeviceId {
    /// Procura o modelo por VID/PID.
    pub fn find(vendor_id: u16, product_id: u16) -> Option<&'static DeviceId> {
        MODELS
            .iter()
            .find(|m| m.vendor_id == vendor_id && m.product_id == product_id)
    }

    /// Filtro que o SDK recebe (`deviceFilters`).
    pub const fn matches_hid_filter(&self) -> (u16, u16, u16, u16, u8) {
        (
            self.vendor_id,
            self.product_id,
            USAGE_PAGE,
            USAGE,
            REPORT_ID,
        )
    }
}

/// Estride da matriz: `matrixIndex = linha * 22 + coluna`.
pub const MATRIX_STRIDE: u16 = 22;
/// Perfis lógicos declarados (`deviceIds: [1,2,3,4]`).
pub const PROFILE_DEVICE_IDS: [u8; 4] = [1, 2, 3, 4];
/// Versão de protocolo declarada nos registros de modelo.
pub const PROTOCOL_VERSION: &str = "1.1.6";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vid_e_pids_batem_com_o_bundle() {
        assert_eq!(VENDOR_ID, 11836);
        assert_eq!(HE60_LITE.product_id, 50021);
        assert_eq!(HE30_PRO_50024.product_id, 50024);
        assert_eq!(HE30_PRO_50022.product_id, 50022);
        assert_eq!(HE30_PRO_50023.product_id, 50023);
        assert_eq!(MODELS.len(), 4);
    }

    #[test]
    fn filtro_hid_e_usage_page_0xff1b_com_usage_145() {
        let (vid, pid, page, usage, report) = HE60_LITE.matches_hid_filter();
        assert_eq!((vid, pid), (0x2E3C, 50021));
        assert_eq!(page, 0xFF1B);
        assert_eq!(usage, 145);
        assert_eq!(report, 1);
    }

    #[test]
    fn find_por_vid_pid() {
        assert_eq!(DeviceId::find(0x2E3C, 50022).unwrap().name, "EPOMAKER HE30 PRO");
        assert!(DeviceId::find(0x2E3C, 1).is_none());
    }

    #[test]
    fn he60_tem_um_perfil_e_he30_quatro() {
        assert_eq!(HE60_LITE.config, ConfigFamily::He60Lite);
        assert_eq!(HE30_PRO_50022.config, ConfigFamily::He30Pro);
        assert_eq!(PROFILE_DEVICE_IDS, [1, 2, 3, 4]);
    }
}
