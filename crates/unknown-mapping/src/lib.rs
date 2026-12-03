//! Mapeamento dos registros "Unknown" do registry do EPOMAKER HUB.
//!
//! `crates/epomaker-registry` classifica cada registro pela `description` em
//! chinês que o bundle do configurador traz. As linhas que carregam o texto
//! genérico ("Vendor A 专业键盘设备，支持背光控制和配置档切换") ou nenhum texto
//! ficam como `Family::Unknown`; este crate carrega `mapping.json` (re-keyed por
//! `re/tools/rekey_mapping.py`) e responde a família real delas, com a citação
//! de arquivo+linha da fábrica que decidiu o protocolo.
//!
//! O mapeamento é indexado por identidade estável — `(vendorId, productId,
//! name)` — e não pela posição no array. `registryIndex` continua no arquivo
//! como conveniência de leitura, mas nada aqui depende dele: quando o parser
//! ganha ou perde uma linha, as posições andam e um mapa posicional passaria a
//! atribuir, por exemplo, a resolução da HE75 V2 TMR à HE75 Mag.
//!
//! O `productNum` do registro (o id que a placa devolve no reply `0x8F` de
//! identidade) e a classe de config gen2 vencem tanto a prosa quanto a cadeia
//! da fábrica, exatamente como em
//! `epomaker_registry::Family::classify_record`. É o que separa as cinco linhas
//! que dividem `0x3151:0x5030`: a HE65 V2 TMR (device id 3417) fala gen2 mesmo
//! com `keyboardProtocol` v1 na cadeia, e a HE75 V2 TMR (3613) fala yc500.
//!
//! A cadeia da fábrica (bundle.pretty.js):
//!
//! ```text
//! jD.registerAll  :70014  registra TODO registro do array AD com ...
//!   ... cD        :70018  registerDevice(vid, pid, cD, t, ED)
//! cD (VendorAProtocolManager, :68991)
//!   :68994  let n = t?.keyMappingConfig?.keyboardProtocol === `v2`
//!   :68997  this.keyMappingProtocol = n ? new Cx(...) : new qb(...)
//! qb :40286  protocolId `vendor-a-keymapping-v1`
//! Cx :44083  extends qb, protocolId `vendor-a-keymapping-v2`
//! ```
//!
//! O registro escolhe o ramo pelo `config` que carrega (`config: new OE`); a
//! classe de config só atribui dados e herda `keyboardProtocol` da cadeia
//! (`LE`/`RE`/`KE` gravam `v2`; `zE`/`BE`/`HE`/`UE`/`VE`/`WE`/`GE` herdam de
//! `RE`/`UE`; o resto não grava nada e cai no ramo v1).

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// `mapping.json`, gerado por `scripts/gen_mapping.py`.
const MAPPING_JSON: &str = include_str!("../data/mapping.json");
/// O registry real, lido direto do crate existente (sem cópia, sem drift).
const REGISTRY_JSON: &str =
    include_str!("../../epomaker-registry/data/inventory.json");

/// Pilha OEM de protocolo, na taxonomia pedida pelo contrato.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Family {
    /// 容园 v1 / YC500 v1: keymapping `vendor-a-keymapping-v1` (qb).
    Yc500,
    /// YC500 磁轴 V2: keymapping `vendor-a-keymapping-v2` (Cx).
    Gen2,
    /// CH585 8K ("真 v2"), inclui a pilha de mouse `*-v2-real`.
    Ch585,
    /// QMK/VIA.
    Qmk,
    /// 睿联威 (RLW).
    Ruilianwei,
    /// SDK do fabricante (Nex / YXT), sem RE de protocolo.
    OemSdk,
    /// 华奋达.
    Huafenda,
    /// Sonix SN32F2xx.
    Sonix,
    /// Panchip PAN1080 (mouse), família própria do app v4 (`fde61d29.js`).
    Pan1080,
    /// Não resolvido — deve ser zero para todos os registros mapeados.
    #[serde(rename = "unresolved")]
    Unresolved,
}

impl Family {
    pub fn as_str(self) -> &'static str {
        match self {
            Family::Yc500 => "yc500",
            Family::Gen2 => "gen2",
            Family::Ch585 => "ch585",
            Family::Qmk => "qmk",
            Family::Ruilianwei => "ruilianwei",
            Family::OemSdk => "oem-sdk",
            Family::Huafenda => "huafenda",
            Family::Sonix => "sonix",
            Family::Pan1080 => "pan1080",
            Family::Unresolved => "unresolved",
        }
    }
}

/// Espelho fiel de `crates/epomaker-registry/src/lib.rs::Family::classify`
/// (linhas 90-120), usado para saber quais registros o registry chama de
/// `Unknown` e para responder `family_for` dos 45 registros já descritos.
pub fn classify(vendor_id: u16, description: &str) -> Family {
    let d = description;
    if d.contains("QMK") || d.contains("VIA") {
        return Family::Qmk;
    }
    if d.contains("华奋达") {
        return Family::Huafenda;
    }
    if d.contains("睿联威") {
        return Family::Ruilianwei;
    }
    if d.contains("CH585") {
        return Family::Ch585;
    }
    if d.contains("YC500 V2") || d.contains("YC500 磁轴 V2") {
        return Family::Gen2;
    }
    if d.contains("容园 v2") || d.contains("真 v2") {
        return Family::Ch585;
    }
    if d.contains("容园 v1") || d.contains("容园") {
        return Family::Yc500;
    }
    if d.contains("SDK") || d.contains("YXT") {
        return Family::OemSdk;
    }
    if vendor_id == 0x0C45 {
        return Family::Sonix;
    }
    Family::Unresolved
}

/// Um registro do registry embutido, no subconjunto que interessa aqui.
#[derive(Debug, Clone, Deserialize)]
pub struct Device {
    #[serde(rename = "vendorId")]
    pub vendor_id: u16,
    #[serde(rename = "productId")]
    pub product_id: u16,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "configClass")]
    pub config_class: Option<String>,
    /// `productNum`: o id que a placa devolve no reply `0x8F` de identidade.
    /// Cinco modelos dividem `0x3151:0x5030`, então o par USB não basta.
    #[serde(default, rename = "productNum")]
    pub product_num: Option<u32>,
    /// Par USB que o receptor 2.4G do modelo enumera.
    #[serde(default, rename = "wirelessVid")]
    pub wireless_vendor_id: Option<u16>,
    #[serde(default, rename = "wirelessPid")]
    pub wireless_product_id: Option<u16>,
}

impl Device {
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or("<sem nome>")
    }

    /// Família que o registry sozinho consegue dar (a regra de `description`).
    pub fn family_from_description(&self) -> Family {
        classify(self.vendor_id, self.description.as_deref().unwrap_or(""))
    }

    /// Espelho de `epomaker_registry::Family::classify_record`: um device id
    /// gen2 (`0x8F` → 2959 G84 HE / 3417 HE65 V2) ou uma classe de config cujo
    /// barramento de comandos é o gen2 (`ZE`, `Ry5088_MLCY_EPOMAKERHE65Pro`)
    /// vence a prosa e a cadeia da fábrica.
    pub fn family_from_record(&self) -> Family {
        if self.gen2_device_identity() {
            Family::Gen2
        } else {
            self.family_from_description()
        }
    }

    /// True quando o registro é gen2 pelo id de dispositivo ou pela classe de
    /// config, independentemente do que a `description` diz.
    pub fn gen2_device_identity(&self) -> bool {
        const GEN2_CONFIG_CLASSES: [&str; 2] =
            ["ZE", "Ry5088_MLCY_EPOMAKERHE65Pro"];
        const GEN2_DEVICE_IDS: [u32; 2] = [2959, 3417];
        if let Some(class) = self.config_class.as_deref() {
            if GEN2_CONFIG_CLASSES
                .iter()
                .any(|known| known.eq_ignore_ascii_case(class))
            {
                return true;
            }
        }
        self.product_num
            .is_some_and(|id| GEN2_DEVICE_IDS.contains(&id))
    }

    /// True quando o par USB do registro (com fio ou o do receptor 2.4G) é o
    /// par consultado.
    pub fn matches_usb_pair(&self, vendor_id: u16, product_id: u16) -> bool {
        (self.vendor_id, self.product_id) == (vendor_id, product_id)
            || (self.wireless_vendor_id, self.wireless_product_id)
                == (Some(vendor_id), Some(product_id))
    }
}

/// Citação `arquivo:linha`, obrigatória em toda entrada do mapeamento.
#[derive(Debug, Clone, Deserialize)]
pub struct Citation {
    pub file: String,
    pub line: usize,
}

impl std::fmt::Display for Citation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChainLink {
    pub class: String,
    #[serde(default)]
    pub extends: Option<String>,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    /// `vendor-a-keyboard`, `mouse`, `receiver-clone`, `hit-controller`, ...
    pub path: String,
    pub bundle_record: Citation,
    #[serde(default)]
    pub bundle_product_id: Option<u16>,
    #[serde(default)]
    pub config_class_in_bundle: Option<String>,
    #[serde(default)]
    pub config_class_line: Option<usize>,
    #[serde(default)]
    pub base_chain: Vec<ChainLink>,
    #[serde(default)]
    pub keyboard_protocol: Option<String>,
    #[serde(default)]
    pub keyboard_protocol_set_by: Option<Citation>,
    pub protocol_module: ModuleRef,
    pub instantiated_at: Citation,
    pub protocol_id: String,
    pub family: Family,
    pub variant: String,
    pub confidence: Confidence,
    pub reason: String,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleRef {
    pub class: String,
    pub file: String,
    pub line: usize,
}

impl ModuleRef {
    pub fn citation(&self) -> Citation {
        Citation { file: self.file.clone(), line: self.line }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingEntry {
    pub registry_index: usize,
    pub vendor_id: u16,
    pub product_id: u16,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub config_class: Option<String>,
    pub resolution: Resolution,
}

impl MappingEntry {
    pub fn family(&self) -> Family {
        self.resolution.family
    }

    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or("<sem nome>")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FactoryStep {
    pub class: String,
    pub line: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Factory {
    pub manager: FactoryStep,
    pub dispatch_key: String,
    pub instantiation_line: usize,
    pub registration: FactoryStep,
    pub variants: BTreeMap<String, VariantRef>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantRef {
    pub class: String,
    pub line: usize,
    pub protocol_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationModel {
    pub name: String,
    pub config_class: String,
    pub keyboard_protocol: String,
    pub family_by_description: Family,
    pub agree: bool,
    pub config_line: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Calibration {
    pub gen2_agree: usize,
    pub gen2_total: usize,
    pub yc500_agree: usize,
    pub yc500_total: usize,
    pub models: Vec<CalibrationModel>,
    #[serde(default, rename = "excludedParserArtifacts")]
    pub excluded_parser_artifacts: Vec<serde_json::Value>,
    #[serde(default, rename = "disagreements")]
    pub disagreements: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingFile {
    pub generated_from: String,
    pub registry: String,
    pub registry_records: usize,
    pub records_total_unknown: usize,
    pub factory: Factory,
    pub calibration: Calibration,
    pub records: Vec<MappingEntry>,
}

/// Registro que ficou sem família — a lista tem de estar vazia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmappedRecord {
    pub index: usize,
    pub vendor_id: u16,
    pub product_id: u16,
    pub name: Option<String>,
}

/// Registry + mapeamento prontos para consulta.
pub struct Mapping {
    file: MappingFile,
    devices: Vec<Device>,
    /// `(vendorId, productId, name)` → família. É a chave real; `registryIndex`
    /// no arquivo é só conveniência de leitura.
    by_identity: BTreeMap<(u16, u16, Option<String>), Family>,
}

impl Mapping {
    /// Carrega o registry embutido e o `mapping.json` embutido.
    pub fn embedded() -> Self {
        let devices: Vec<Device> =
            serde_json::from_str(REGISTRY_JSON).expect("registry embutido precisa parsear");
        let file: MappingFile =
            serde_json::from_str(MAPPING_JSON).expect("mapping.json precisa parsear");
        Self::new(file, devices)
    }

    /// Monta o mapa por identidade a partir de um registry e de um mapping já
    /// parseados. Os testes usam isto para provar que a resolução não muda
    /// quando as posições do array mudam.
    pub fn new(file: MappingFile, devices: Vec<Device>) -> Self {
        let by_identity = file
            .records
            .iter()
            .filter(|entry| entry.family() != Family::Unresolved)
            .map(|entry| {
                (
                    (entry.vendor_id, entry.product_id, entry.name.clone()),
                    entry.family(),
                )
            })
            .collect();
        Self {
            file,
            devices,
            by_identity,
        }
    }

    pub fn file(&self) -> &MappingFile {
        &self.file
    }

    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    pub fn entries(&self) -> &[MappingEntry] {
        &self.file.records
    }

    /// Entrada do mapeamento pela posição no array. Só para leitura humana: a
    /// resolução usa [`Mapping::entry_for_identity`].
    pub fn entry_for_index(&self, index: usize) -> Option<&MappingEntry> {
        self.file.records.iter().find(|e| e.registry_index == index)
    }

    /// Entrada do mapeamento pela identidade estável do modelo.
    pub fn entry_for_identity(
        &self,
        vendor_id: u16,
        product_id: u16,
        name: Option<String>,
    ) -> Option<&MappingEntry> {
        self.file.records.iter().find(|entry| {
            entry.vendor_id == vendor_id
                && entry.product_id == product_id
                && entry.name == name
        })
    }

    /// Índices que o registry classifica como `Unknown` pela própria regra.
    pub fn unknown_indices(&self) -> Vec<usize> {
        self.devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d.family_from_description() == Family::Unresolved)
            .map(|(i, _)| i)
            .collect()
    }

    /// Família de um registro específico do registry (não só do VID/PID).
    ///
    /// Ordem de autoridade, a mesma de `epomaker_registry::Device::family`:
    /// device id/classe gen2 → mapeamento por identidade → `description`.
    pub fn family_for_index(&self, index: usize) -> Family {
        self.devices
            .get(index)
            .map(|device| self.family_for_device(device))
            .unwrap_or(Family::Unresolved)
    }

    /// Família de um registro do registry já materializado.
    pub fn family_for_device(&self, device: &Device) -> Family {
        if device.gen2_device_identity() {
            return Family::Gen2;
        }
        if let Some(family) = self
            .by_identity
            .get(&(device.vendor_id, device.product_id, device.name.clone()))
        {
            return *family;
        }
        device.family_from_description()
    }

    /// Família para um par USB, contando também o par do receptor 2.4G do
    /// modelo. Registros do mapeamento têm precedência; se nenhum casar, cai
    /// na regra de `description` do registry.
    ///
    /// O PID sozinho não identifica modelo: 0x5030 (e o wireless 0x5038)
    /// hospeda a HE65 V2 TMR (gen2 pelo device id 3417) e a HE75 V2 TMR
    /// (yc500), entre outras. Para o conjunto completo use
    /// [`Mapping::families_for`].
    pub fn family_for(&self, vendor_id: u16, product_id: u16) -> Family {
        self.families_for(vendor_id, product_id)
            .first()
            .copied()
            .unwrap_or(Family::Unresolved)
    }

    /// Todas as famílias distintas que aparecem para um par USB, em ordem de
    /// registry. Mais de uma significa colisão de PID (o configurador separa
    /// por `productNum` lido na identidade — ver `sD`/`productFallback`).
    pub fn families_for(&self, vendor_id: u16, product_id: u16) -> Vec<Family> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (i, d) in self.devices.iter().enumerate() {
            if d.matches_usb_pair(vendor_id, product_id) {
                let f = self.family_for_index(i);
                if seen.insert(f) {
                    out.push(f);
                }
            }
        }
        out
    }

    /// Registros do registry sem família. Vazio é o esperado: significa que
    /// nenhuma linha do catálogo ficou sem classificação.
    pub fn unmapped(&self) -> Vec<UnmappedRecord> {
        self.devices
            .iter()
            .enumerate()
            .filter(|(i, _)| self.family_for_index(*i) == Family::Unresolved)
            .map(|(i, d)| UnmappedRecord {
                index: i,
                vendor_id: d.vendor_id,
                product_id: d.product_id,
                name: d.name.clone(),
            })
            .collect()
    }

    /// Entradas cuja resolução ficou explicitamente em aberto.
    pub fn unresolved(&self) -> Vec<&MappingEntry> {
        self.file
            .records
            .iter()
            .filter(|e| e.family() == Family::Unresolved)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m() -> Mapping {
        Mapping::embedded()
    }

    #[test]
    fn censo_do_mapping_bate_com_o_catalogo_embutido() {
        let m = m();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(REGISTRY_JSON).expect("registry embutido precisa parsear");
        assert!(!rows.is_empty(), "catalogue vazio");
        assert!(
            rows.iter()
                .all(|row| row["vendorId"].is_u64() && row["productId"].is_u64()),
            "linha do catálogo sem par USB"
        );
        assert_eq!(
            m.devices().len(),
            rows.len(),
            "o registry embutido perdeu linha ao parsear"
        );
        assert_eq!(
            m.file().registry_records,
            rows.len(),
            "o censo declarado no mapping não bate com o catálogo"
        );
    }

    #[test]
    fn censo_de_unknown_bate_com_o_mapeamento() {
        let m = m();
        let unknown = m.unknown_indices();
        assert!(
            !unknown.is_empty(),
            "nenhum registro Unknown: a regra de description mudou?"
        );
        assert_eq!(
            m.file().records_total_unknown,
            unknown.len(),
            "o mapping declara um total de Unknown diferente do registry"
        );
        assert_eq!(
            m.entries().len(),
            unknown.len(),
            "há entrada de mapping sobrando ou faltando"
        );
        for index in unknown {
            let device = &m.devices()[index];
            assert!(
                m.entry_for_identity(device.vendor_id, device.product_id, device.name.clone())
                    .is_some(),
                "{} ficou sem entrada por identidade",
                device.label()
            );
        }
    }

    #[test]
    fn mapeamento_cobre_exatamente_os_unknown_do_registry() {
        let m = m();
        let unknown: BTreeSet<usize> = m.unknown_indices().into_iter().collect();
        let mapped: BTreeSet<usize> =
            m.entries().iter().map(|e| e.registry_index).collect();
        assert_eq!(mapped.len(), m.entries().len(), "índice duplicado no mapping");
        assert_eq!(mapped, unknown, "mapping e registry discordam no conjunto Unknown");
    }

    #[test]
    fn cada_entrada_aponta_para_o_registro_certo() {
        let m = m();
        for e in m.entries() {
            let d = &m.devices()[e.registry_index];
            assert_eq!(d.vendor_id, e.vendor_id, "vid errado em {}", e.registry_index);
            assert_eq!(d.product_id, e.product_id, "pid errado em {}", e.registry_index);
            assert_eq!(d.name, e.name, "nome errado em {}", e.registry_index);
        }
    }

    #[test]
    fn nenhum_registro_fica_sem_familia() {
        let m = m();
        let unmapped = m.unmapped();
        assert!(
            unmapped.is_empty(),
            "registros sem família: {:?}",
            unmapped
        );
        assert!(m.unresolved().is_empty(), "entradas unresolved: {}", m.unresolved().len());
        for e in m.entries() {
            assert_ne!(e.family(), Family::Unresolved, "{} ficou unresolved", e.label());
        }
    }

    #[test]
    fn toda_entrada_tem_citacao_e_justificativa() {
        let m = m();
        for e in m.entries() {
            let r = &e.resolution;
            assert!(!r.protocol_module.class.is_empty());
            assert!(r.protocol_module.line > 0, "{} sem linha do módulo", e.label());
            assert!(r.instantiated_at.line > 0, "{} sem linha de instanciação", e.label());
            assert!(r.bundle_record.line > 0, "{} sem linha do registro", e.label());
            assert!(!r.protocol_id.is_empty());
            assert!(!r.reason.is_empty(), "{} sem razão", e.label());
            assert!(
                r.reason.contains(':') || r.reason.contains("config"),
                "{} sem referência de linha na razão",
                e.label()
            );
            match r.confidence {
                Confidence::High | Confidence::Medium => {}
                Confidence::Low => panic!("{} ficou com confiança low", e.label()),
            }
        }
    }

    #[test]
    fn familias_batem_com_a_fabrica() {
        let m = m();
        for e in m.entries() {
            let r = &e.resolution;
            let expect = match r.keyboard_protocol.as_deref() {
                Some("v2") => Family::Gen2,
                Some("v1") => Family::Yc500,
                _ => r.family,
            };
            if r.path == "vendor-a-keyboard" || r.path == "receiver-clone" {
                assert_eq!(r.family, expect, "{} inconsistente com keyboardProtocol", e.label());
                assert_eq!(r.protocol_id, if expect == Family::Gen2 {
                    "vendor-a-keymapping-v2"
                } else {
                    "vendor-a-keymapping-v1"
                });
            }
        }
    }

    #[test]
    fn calibracao_fecha_sem_divergencia() {
        let m = m();
        let c = &m.file().calibration;
        assert_eq!(c.gen2_agree, c.gen2_total, "gen2 divergiu");
        assert_eq!(c.yc500_agree, c.yc500_total, "yc500 divergiu");
        assert!(c.disagreements.is_empty(), "disagreements: {:?}", c.disagreements);
        assert!(c.gen2_total >= 10 && c.yc500_total >= 4, "amostra pequena demais");
        for model in &c.models {
            assert!(model.agree, "{} não calibrou", model.name);
        }
    }

    #[test]
    fn family_for_responde_os_mapeados_e_os_descritos() {
        let m = m();
        // mapeados
        assert_eq!(m.family_for(0x3151, 0x5056), Family::Yc500); // TH80 V2
        assert_eq!(m.family_for(0x3151, 0x502F), Family::Yc500); // HE75 Mag v1
        assert_eq!(m.family_for(0x3151, 0x503A), Family::Ch585); // EM5 PRO
        assert_eq!(m.family_for(0x3554, 0xF515), Family::OemSdk); // Nex Pro
        // já classificados pela description
        assert_eq!(m.family_for(0x3151, 0x5032), Family::Ch585); // Click Lite CH585
        assert_eq!(m.family_for(0x3151, 0x4015), Family::Gen2); // linha Phantom V2
        // fora do registry
        assert_eq!(m.family_for(0xDEAD, 0xBEEF), Family::Unresolved);
    }

    #[test]
    fn colisao_de_pid_fica_visivel() {
        let m = m();
        // 0x5030 hospeda G84 HE e HE65 V2 TMR (gen2 pelo device id 2959/3417)
        // junto de HE75 V2 TMR, HE60 Wireless e HE108 (yc500). O receptor
        // 0x5038 repete o mesmo conjunto para os modelos 2.4G.
        for (vid, pid) in [(0x3151, 0x5030), (0x3151, 0x5038)] {
            let fams = m.families_for(vid, pid);
            assert!(
                fams.contains(&Family::Gen2),
                "{vid:04x}:{pid:04x} deveria ter gen2, veio {fams:?}"
            );
            assert!(
                fams.contains(&Family::Yc500),
                "{vid:04x}:{pid:04x} deveria ter yc500, veio {fams:?}"
            );
            assert!(
                fams.len() >= 2,
                "colisão de PID deveria aparecer em {vid:04x}:{pid:04x}, veio {fams:?}"
            );
        }
    }

    #[test]
    fn o_id_do_0x8f_separa_as_linhas_do_0x5030() {
        let m = m();
        let he65 = m
            .devices()
            .iter()
            .find(|d| d.name.as_deref() == Some("EPOMAKER HE65 V2 TMR") && d.product_id == 0x5030)
            .expect("HE65 V2 TMR em 0x5030");
        assert_eq!(he65.product_num, Some(3417));
        assert_eq!(he65.family_from_description(), Family::Unresolved);
        assert_eq!(
            m.family_for_device(he65),
            Family::Gen2,
            "o device id 3417 do reply 0x8F é gen2 mesmo com a prosa genérica"
        );

        let he75 = m
            .devices()
            .iter()
            .find(|d| d.name.as_deref() == Some("EPOMAKER HE75 V2 TMR") && d.product_id == 0x5030)
            .expect("HE75 V2 TMR em 0x5030");
        assert_eq!(he75.product_num, Some(3613));
        assert_eq!(
            m.family_for_device(he75),
            Family::Yc500,
            "mesmo PID, device id diferente, família diferente"
        );
    }

    #[test]
    fn familia_por_identidade_nao_depende_da_posicao_no_array() {
        let m = m();
        let expected: Vec<Family> = (0..m.devices().len()).map(|i| m.family_for_index(i)).collect();

        // Cada entrada passa a apontar para outra posição, como aconteceria se
        // o parser ganhasse ou perdesse uma linha antes desta. A resolução não
        // pode mudar, porque ela é chaveada por (vid, pid, nome).
        let n = m.devices().len();
        let mut raw: serde_json::Value =
            serde_json::from_str(MAPPING_JSON).expect("mapping.json precisa parsear");
        for (k, entry) in raw["records"]
            .as_array_mut()
            .expect("records é array")
            .iter_mut()
            .enumerate()
        {
            entry["registryIndex"] = serde_json::json!((k * 7 + 3) % n);
        }
        let file: MappingFile = serde_json::from_value(raw).expect("mapping reindexado");
        let devices: Vec<Device> =
            serde_json::from_str(REGISTRY_JSON).expect("registry embutido precisa parsear");
        let scrambled = Mapping::new(file, devices);

        for (index, family) in expected.iter().enumerate() {
            assert_eq!(
                scrambled.family_for_index(index),
                *family,
                "a família da posição {index} mudou quando o registryIndex foi trocado"
            );
        }
    }

    #[test]
    fn toda_familia_do_catalogo_anterior_sobrevive() {
        let m = m();
        let baseline: serde_json::Value =
            serde_json::from_str(include_str!("../data/family-baseline.json"))
                .expect("family-baseline.json precisa parsear");
        let records = baseline["records"].as_array().expect("records do baseline");
        assert!(!records.is_empty(), "baseline vazio");

        let mut high = 0;
        for rec in records {
            let vendor_id = rec["vendorId"].as_u64().expect("vendorId") as u16;
            let product_id = rec["productId"].as_u64().expect("productId") as u16;
            let name = rec["name"].as_str().map(str::to_string);
            let family: Family =
                serde_json::from_value(rec["family"].clone()).expect("família do baseline");
            let confidence = rec["confidence"].as_str().unwrap_or("");

            let device = m
                .devices()
                .iter()
                .find(|d| {
                    d.vendor_id == vendor_id && d.product_id == product_id && d.name == name
                })
                .unwrap_or_else(|| {
                    panic!("modelo do catálogo anterior desapareceu: {name:?} ({vendor_id:04x}:{product_id:04x})")
                });
            assert_eq!(
                m.family_for_device(device),
                family,
                "{} trocou de família desde o catálogo anterior",
                device.label()
            );
            if confidence == "high" {
                high += 1;
            }
        }
        assert!(
            high > 0,
            "o baseline precisa carregar as resoluções de alta confiança"
        );

        // O clone de receptor 0x5052 não é linha do catálogo (o vendor o gera
        // do wirelessForm do TH80 V2), mas a família de alta confiança que ele
        // carregava continua respondível pelo par do receptor.
        for clone in baseline["receiverClones"]
            .as_array()
            .expect("receiverClones do baseline")
        {
            let vendor_id = clone["vendorId"].as_u64().expect("vendorId") as u16;
            let product_id = clone["productId"].as_u64().expect("productId") as u16;
            let family: Family =
                serde_json::from_value(clone["family"].clone()).expect("família do clone");
            assert!(
                m.devices()
                    .iter()
                    .all(|d| d.vendor_id != vendor_id || d.product_id != product_id),
                "o clone de receptor não deveria ter linha própria no catálogo"
            );
            assert_eq!(
                m.family_for(vendor_id, product_id),
                family,
                "o par do receptor {vendor_id:04x}:{product_id:04x} perdeu a família"
            );
            assert_eq!(
                m.families_for(vendor_id, product_id),
                vec![family],
                "o par do receptor {vendor_id:04x}:{product_id:04x} ficou ambíguo"
            );
        }
    }

    #[test]
    fn citacoes_existem_no_arquivo_citado() {
        let m = m();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let bundle = root.join("re/vendor/bundle.pretty.js");
        let Ok(_) = std::fs::read_to_string(&bundle) else {
            eprintln!("bundle ausente em {:?}, pulando checagem de citação", bundle);
            return;
        };
        // Cada citação é conferida no arquivo que ela declara: o bundle do HUB
        // para a fábrica e os chunks da app v4 para a família do fornecedor.
        // Nenhuma linha é aceita sem o token esperado no arquivo real.
        let mut cache: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in m.entries() {
            let r = &e.resolution;
            let mut check = |cite: &Citation, token: &str, what: &str| {
                assert!(
                    cite.file.ends_with("bundle.pretty.js")
                        || cite.file.starts_with("re/vendor/app_v4/resources/app/dist/js/"),
                    "arquivo inesperado: {cite}"
                );
                if !cache.contains_key(&cite.file) {
                    let text = std::fs::read_to_string(root.join(&cite.file))
                        .unwrap_or_else(|_| panic!("arquivo citado ausente: {cite}"));
                    cache.insert(
                        cite.file.clone(),
                        text.lines().map(str::to_string).collect(),
                    );
                }
                let lines = cache.get(&cite.file).expect("arquivo em cache");
                let line = lines
                    .get(cite.line - 1)
                    .unwrap_or_else(|| panic!("{what} fora do arquivo: {cite}"));
                assert!(
                    line.contains(token),
                    "{what} {cite} não contém {token:?}: {line}"
                );
            };
            check(&r.bundle_record, "", "registro");
            check(&r.instantiated_at, &r.protocol_module.class, "instanciação");
            check(&r.protocol_module.citation(), &r.protocol_module.class, "módulo");
            if let (Some(cfg), Some(line)) = (&r.config_class_in_bundle, r.config_class_line) {
                check(&Citation { file: r.bundle_record.file.clone(), line }, cfg, "config");
            }
            for link in &r.base_chain {
                check(&Citation { file: r.bundle_record.file.clone(), line: link.line },
                      &link.class, "classe base");
            }
        }
    }
}
