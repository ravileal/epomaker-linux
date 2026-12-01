//! Mapeamento dos registros "Unknown" do registry do EPOMAKER HUB.
//!
//! `crates/epomaker-registry` classifica cada registro pela `description` em
//! chinês que o bundle do configurador traz. 26 dos 71 registros carregam o
//! texto genérico ("Vendor A 专业键盘设备，支持背光控制和配置档切换") ou nenhum
//! texto, e ficam como `Family::Unknown`. Este crate carrega `mapping.json`
//! (gerado por `scripts/gen_mapping.py`) e responde a família real desses 26,
//! com a citação de arquivo+linha da fábrica que decidiu o protocolo.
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
const MAPPING_JSON: &str = include_str!("../mapping.json");
/// O registry real, lido direto do crate existente (sem cópia, sem drift).
const REGISTRY_JSON: &str =
    include_str!("../../../../crates/epomaker-registry/data/inventory.json");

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
    /// Não resolvido — deve ser zero para os 26 mapeados.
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
}

impl Device {
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or("<sem nome>")
    }

    /// Família que o registry sozinho consegue dar (a regra de `description`).
    pub fn family_from_description(&self) -> Family {
        classify(self.vendor_id, self.description.as_deref().unwrap_or(""))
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
}

impl Mapping {
    /// Carrega o registry embutido e o `mapping.json` embutido.
    pub fn embedded() -> Self {
        let devices: Vec<Device> =
            serde_json::from_str(REGISTRY_JSON).expect("registry embutido precisa parsear");
        let file: MappingFile =
            serde_json::from_str(MAPPING_JSON).expect("mapping.json precisa parsear");
        Self { file, devices }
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

    pub fn entry_for_index(&self, index: usize) -> Option<&MappingEntry> {
        self.file.records.iter().find(|e| e.registry_index == index)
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
    pub fn family_for_index(&self, index: usize) -> Family {
        if let Some(entry) = self.entry_for_index(index) {
            if entry.family() != Family::Unresolved {
                return entry.family();
            }
        }
        self.devices
            .get(index)
            .map(|d| d.family_from_description())
            .unwrap_or(Family::Unresolved)
    }

    /// Família para um par USB. Registros do mapeamento têm precedência; se
    /// nenhum casar, cai na regra de `description` do registry.
    ///
    /// O PID sozinho não identifica modelo: 0x5038 hospeda HE65/HE75 V2 TMR
    /// (v1) e também o Cybrix 29 (V2), e 0x4015 hospeda toda a linha Phantom
    /// V2. Para o conjunto completo use [`Mapping::families_for`].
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
            if d.vendor_id == vendor_id && d.product_id == product_id {
                let f = self.family_for_index(i);
                if seen.insert(f) {
                    out.push(f);
                }
            }
        }
        out
    }

    /// Registros do registry sem família. Vazio é o esperado: significa que
    /// nenhum dos 71 ficou sem classificação.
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
    fn registry_embutido_tem_71_registros() {
        let m = m();
        assert_eq!(m.devices().len(), 71, "registry mudou de tamanho");
        assert_eq!(m.file().registry_records, 71);
    }

    #[test]
    fn registry_classifica_26_como_unknown() {
        let m = m();
        let unknown = m.unknown_indices();
        assert_eq!(unknown.len(), 26, "esperado 26 Unknown, veio {:?}", unknown);
        assert_eq!(m.file().records_total_unknown, 26);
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
    fn family_for_responde_os_26_e_os_ja_classificados() {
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
        // 0x5038 tem HE65/HE75 V2 TMR (v1) e Cybrix 29 (V2).
        let fams = m.families_for(0x3151, 0x5038);
        assert!(fams.contains(&Family::Yc500), "fams={fams:?}");
        assert!(fams.len() >= 2, "colisão de PID deveria aparecer, veio {fams:?}");
    }

    #[test]
    fn citacoes_existem_no_bundle() {
        let m = m();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let bundle = root.join("re/vendor/bundle.pretty.js");
        let Ok(text) = std::fs::read_to_string(&bundle) else {
            eprintln!("bundle ausente em {:?}, pulando checagem de citação", bundle);
            return;
        };
        let lines: Vec<&str> = text.lines().collect();
        for e in m.entries() {
            let r = &e.resolution;
            let check = |cite: &Citation, token: &str, what: &str| {
                assert!(cite.file.ends_with("bundle.pretty.js"), "arquivo inesperado: {cite}");
                let line = lines
                    .get(cite.line - 1)
                    .unwrap_or_else(|| panic!("{what} fora do bundle: {cite}"));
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
