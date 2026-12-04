//! O modelo em memória do backup — o que cada campo significa.
//!
//! O desenho parte de uma observação das três famílias de protocolo deste repo:
//!
//! * ROYUAN yc500/gen2 (`royuan-codec`): keymap por **perfil** (byte `profile`,
//!   0..=7) e, dentro dele, duas tabelas — base e Fn — de 128 slots de 4 bytes.
//! * VIA/QMK (`via-codec`): camadas de keycodes de 16 bits, indexadas por
//!   (camada, linha, coluna); o buffer é achatado e não existe "perfil".
//! * Sonix (`sonix-codec`): tabela de 512 bytes (128 × 4) na família A, 576
//!   bytes (144 × 4) na B, sem perfil e sem ordem lógica conhecida.
//!
//! O denominador comum é **o slot de 4 bytes**. O modelo então é:
//! `perfis → camadas (base, fn) → 128 slots`, com o número de perfis variando
//! de 1 (VIA, Sonix, ROYUAN com perfil único) a 8 (ROYUAN). Guardar slots crus
//! e a família no cabeçalho é o que permite diff e restauração sem que o mesmo
//! byte signifique coisas diferentes em arquivos diferentes.
//!
//! Fora do modelo, e declarado no README: mapas de RGB por tecla, imagens de
//! TFT, eixos magnéticos (curso de atuação), bootloader/DFU.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::hash::{hex_decode, hex_encode, section_hash};
use crate::slot::{Slot, SLOT_LEN};

/// Versão do schema que este crate escreve e a única que ele produz.
pub const SCHEMA_VERSION: u16 = 1;

/// Slots em uma camada. ROYUAN e Sonix família A usam 128; a família B do
/// Sonix usa 144, que este formato não representa (ver README, lacunas).
pub const SLOTS_PER_LAYER: usize = 128;

/// Perfis que o byte `profile` do ROYUAN endereça.
pub const MAX_PROFILES: u8 = 8;

/// Maior blob de macro que cabe em um slot (ROYUAN) e que serve de teto para
/// as outras famílias, cujo tamanho é negociado no handshake.
pub const MACRO_MAX_BYTES: usize = 256;

/// Nomes das seções cobertas por hash de integridade.
pub const SECTION_IDENTITY: &str = "identity";
/// Seção do keymap: perfis, camadas, slots e o perfil ativo.
pub const SECTION_KEYMAP: &str = "keymap";
/// Seção das macros (blobs opacos).
pub const SECTION_MACROS: &str = "macros";
/// Seção da iluminação (um estado por efeito).
pub const SECTION_LIGHTING: &str = "lighting";

/// Todas as seções, na ordem em que o arquivo as apresenta.
pub const SECTIONS: [&str; 4] = [
    SECTION_IDENTITY,
    SECTION_KEYMAP,
    SECTION_MACROS,
    SECTION_LIGHTING,
];

/// Família de protocolo do teclado que gerou o backup.
///
/// O valor é gravado no arquivo e governa a interpretação dos slots; nunca é
/// deduzido do VID/PID na leitura (as três famílias compartilham IDs).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ProtocolVariant {
    /// ROYUAN yc500 (容园 v1): 8 perfis, keymap em páginas de 56 bytes.
    #[serde(rename = "royuan-yc500")]
    RoyuanYc500,
    /// ROYUAN gen2: mesmos 8 perfis, cabeçalho de página diferente.
    #[serde(rename = "royuan-gen2")]
    RoyuanGen2,
    /// QMK/VIA (VID `0x342d`): camadas de keycodes de 16 bits.
    #[serde(rename = "via")]
    Via,
    /// 睿联威 (Ruilianwei / RLW): keymap de 132 teclas, luz por tecla.
    #[serde(rename = "ruilianwei")]
    Ruilianwei,
    /// Sonix SN32F2xx (VID `0x0C45`), famílias A e B.
    #[serde(rename = "sonix-sn32f2xx")]
    Sonix,
}

impl ProtocolVariant {
    /// Slug estável, igual ao usado no JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            ProtocolVariant::RoyuanYc500 => "royuan-yc500",
            ProtocolVariant::RoyuanGen2 => "royuan-gen2",
            ProtocolVariant::Via => "via",
            ProtocolVariant::Ruilianwei => "ruilianwei",
            ProtocolVariant::Sonix => "sonix-sn32f2xx",
        }
    }

    /// Família do `royuan-codec`, quando o slot é interpretável por ela.
    pub fn royuan_family(self) -> Option<royuan_codec::Family> {
        match self {
            ProtocolVariant::RoyuanYc500 => Some(royuan_codec::Family::Yc500),
            ProtocolVariant::RoyuanGen2 => Some(royuan_codec::Family::Gen2),
            _ => None,
        }
    }

    /// Quantos perfis o protocolo endereça: 8 no ROYUAN, 1 nas outras.
    pub fn profile_count(self) -> u8 {
        match self {
            ProtocolVariant::RoyuanYc500 | ProtocolVariant::RoyuanGen2 => MAX_PROFILES,
            _ => 1,
        }
    }
}

impl fmt::Display for ProtocolVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Identidade do teclado no momento da captura.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceIdentity {
    /// `idVendor` do descritor USB.
    pub vendor_id: u16,
    /// `idProduct` do descritor USB.
    pub product_id: u16,
    /// Nome comercial (rótulo humano; não entra na checagem de modelo).
    pub model: String,
    /// Família de protocolo que interpreta os slots.
    pub variant: ProtocolVariant,
    /// Revisão de firmware lida no `GET_REVISION`/`IDENTIFY`, quando o
    /// protocolo a devolve. `null`/ausente significa "não conhecida", não
    /// "vazia".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware: Option<String>,
}

impl DeviceIdentity {
    /// Monta a identidade mínima (sem firmware).
    pub fn new(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        variant: ProtocolVariant,
    ) -> Self {
        Self {
            vendor_id,
            product_id,
            model: model.into(),
            variant,
            firmware: None,
        }
    }

    /// Anexa a revisão de firmware.
    pub fn with_firmware(mut self, firmware: impl Into<String>) -> Self {
        self.firmware = Some(firmware.into());
        self
    }

    /// `(vendor, product)`.
    pub fn usb_id(&self) -> (u16, u16) {
        (self.vendor_id, self.product_id)
    }

    /// Mesmo modelo: mesmos IDs USB **e** mesma família de protocolo.
    ///
    /// O nome comercial e o firmware ficam de fora de propósito — o mesmo
    /// `0x3151:0x5038` aparece com nomes diferentes no catálogo do fornecedor,
    /// e uma atualização de firmware não transforma o keymap em outro teclado.
    /// Já trocar a família no mesmo PID muda o significado de cada byte, e por
    /// isso reprova.
    pub fn same_model(&self, other: &Self) -> bool {
        self.vendor_id == other.vendor_id
            && self.product_id == other.product_id
            && self.variant == other.variant
    }

    /// Campos que diferem, para a mensagem de recusa.
    pub fn differences(&self, other: &Self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.vendor_id != other.vendor_id {
            out.push("vendor_id");
        }
        if self.product_id != other.product_id {
            out.push("product_id");
        }
        if self.variant != other.variant {
            out.push("variant");
        }
        if self.model != other.model {
            out.push("model");
        }
        if self.firmware != other.firmware {
            out.push("firmware");
        }
        out
    }
}

impl fmt::Display for DeviceIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ({:04x}:{:04x}, {}",
            self.model, self.vendor_id, self.product_id, self.variant
        )?;
        if let Some(firmware) = &self.firmware {
            write!(f, ", fw {firmware}")?;
        }
        f.write_str(")")
    }
}

/// Qual das duas tabelas de um perfil.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LayerKind {
    /// Camada base: slot vazio é tecla morta.
    #[serde(rename = "base")]
    Base,
    /// Camada Fn: slot vazio é transparente (cai para a base).
    #[serde(rename = "fn")]
    Fn,
}

impl LayerKind {
    /// `base` ou `fn`.
    pub fn as_str(self) -> &'static str {
        match self {
            LayerKind::Base => "base",
            LayerKind::Fn => "fn",
        }
    }

    /// As duas camadas, na ordem em que o modelo as compara.
    pub const ALL: [LayerKind; 2] = [LayerKind::Base, LayerKind::Fn];
}

impl fmt::Display for LayerKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Uma camada de 128 slots de 4 bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// `base` ou `fn`.
    pub kind: LayerKind,
    /// Exatamente [`SLOTS_PER_LAYER`] slots.
    pub slots: Vec<Slot>,
}

impl Layer {
    /// Camada vazia do tipo pedido.
    pub fn empty(kind: LayerKind) -> Self {
        Self {
            kind,
            slots: vec![Slot::NONE; SLOTS_PER_LAYER],
        }
    }

    /// Camada a partir de bytes crus: 512 bytes, 128 slots. `profile` só entra
    /// na mensagem de erro.
    pub fn from_bytes(profile: u8, kind: LayerKind, bytes: &[u8]) -> Result<Self> {
        if bytes.len() != SLOTS_PER_LAYER * SLOT_LEN {
            return Err(Error::SlotCount {
                profile,
                layer: kind.as_str(),
                found: bytes.len() / SLOT_LEN,
                expected: SLOTS_PER_LAYER,
            });
        }
        let mut slots = Vec::with_capacity(SLOTS_PER_LAYER);
        for chunk in bytes.chunks_exact(SLOT_LEN) {
            slots.push(Slot::from_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        Ok(Self { kind, slots })
    }

    /// Os 512 bytes da camada, na ordem dos slots.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SLOTS_PER_LAYER * SLOT_LEN);
        for slot in &self.slots {
            out.extend_from_slice(&slot.bytes());
        }
        out
    }

    /// Slot por índice.
    pub fn slot(&self, index: usize) -> Option<Slot> {
        self.slots.get(index).copied()
    }

    /// Grava um slot, recusando índice fora de 0..128.
    pub fn set_slot(&mut self, index: usize, slot: Slot) -> Result<()> {
        let entry = self.slots.get_mut(index).ok_or(Error::SlotOutOfRange {
            profile: 0,
            layer: self.kind.as_str(),
            index: index.min(u8::MAX as usize) as u8,
        })?;
        *entry = slot;
        Ok(())
    }
}

/// Um perfil: o "banco de memória" que o usuário troca no teclado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Índice 0..=7.
    pub index: u8,
    /// Camadas presentes (no máximo uma `base` e uma `fn`).
    pub layers: Vec<Layer>,
}

impl Profile {
    /// Perfil com as duas camadas vazias.
    pub fn empty(index: u8) -> Self {
        Self {
            index,
            layers: vec![Layer::empty(LayerKind::Base), Layer::empty(LayerKind::Fn)],
        }
    }

    /// Camada do tipo pedido, se existir.
    pub fn layer(&self, kind: LayerKind) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.kind == kind)
    }

    /// Camada mutável do tipo pedido, se existir.
    pub fn layer_mut(&mut self, kind: LayerKind) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|layer| layer.kind == kind)
    }

    /// Camada do tipo pedido, criando vazia se faltar.
    pub fn ensure_layer(&mut self, kind: LayerKind) -> &mut Layer {
        if self.layer(kind).is_none() {
            self.layers.push(Layer::empty(kind));
            self.layers.sort_by_key(|layer| layer.kind);
        }
        self.layer_mut(kind).expect("camada recém-criada")
    }

    /// Os 128 slots da camada, com `none` onde ela não existe.
    pub fn slots(&self, kind: LayerKind) -> Vec<Slot> {
        match self.layer(kind) {
            Some(layer) if layer.slots.len() == SLOTS_PER_LAYER => layer.slots.clone(),
            _ => vec![Slot::NONE; SLOTS_PER_LAYER],
        }
    }
}

/// Parâmetros de um efeito de iluminação, **crus** (ids de modo variam por
/// família: 0..25 no ROYUAN, 0..19 no Sonix).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightingState {
    /// Id do efeito/modo como o firmware o numera.
    pub mode: u8,
    /// Velocidade na escala do aparelho (0..=4 ROYUAN, 0..=5 Sonix), já
    /// convertida para a escala do host no caso do ROYUAN.
    pub speed: u8,
    /// Brilho como o firmware o aceita.
    pub brightness: u8,
    /// Nibble específico do modo (direção, slot de USERPIC).
    pub option: u8,
    /// Nibble de flags (7 = cor fixa, 8 = arco-íris na maioria das placas).
    pub flags: u8,
    /// Cor R, G, B na ordem do host (o `0xFAFAFA` de fio vira `FFFFFF` antes
    /// de entrar aqui).
    pub color: [u8; 3],
}

impl LightingState {
    /// Estado de um efeito.
    pub fn new(mode: u8, speed: u8, brightness: u8, color: [u8; 3]) -> Self {
        Self {
            mode,
            speed,
            brightness,
            option: 0,
            flags: 7,
            color,
        }
    }

    /// Ajusta o nibble de opção.
    pub fn with_option(mut self, option: u8) -> Self {
        self.option = option & 0x0F;
        self
    }

    /// Ajusta o nibble de flags.
    pub fn with_flags(mut self, flags: u8) -> Self {
        self.flags = flags & 0x0F;
        self
    }
}

/// O estado de um efeito de iluminação, por perfil.
///
/// Um teclado guarda **um conjunto de parâmetros por efeito** (o que estava
/// configurado quando o usuário passou por ele) e um efeito ativo por perfil.
/// O modelo grava (perfil, efeito) → estado + o marcador `active`, que é o que
/// diferencia "restaurar os parâmetros" de "voltar a acender o mesmo efeito".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightingEntry {
    /// Perfil dono do estado.
    pub profile: u8,
    /// Id do efeito a que estes parâmetros pertencem.
    pub effect: u8,
    /// `true` no efeito que estava aceso neste perfil na captura.
    pub active: bool,
    /// Parâmetros gravados.
    pub state: LightingState,
}

impl LightingEntry {
    /// Entrada completa, inativa.
    pub fn new(profile: u8, effect: u8, state: LightingState) -> Self {
        Self {
            profile,
            effect,
            active: false,
            state,
        }
    }

    /// Marca a entrada como o efeito aceso.
    pub fn active(mut self) -> Self {
        self.active = true;
        self
    }
}

/// Um slot de macro: blob **opaco** — este formato não interpreta o bytecode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacroSlot {
    /// Índice do slot de macro.
    pub index: u8,
    /// Bytes do blob em hexadecimal maiúsculo (pode ser vazio).
    pub blob: String,
}

impl MacroSlot {
    /// Blob a partir de bytes.
    pub fn from_bytes(index: u8, blob: &[u8]) -> Result<Self> {
        if blob.len() > MACRO_MAX_BYTES {
            return Err(Error::MacroTooLong {
                index,
                len: blob.len(),
                max: MACRO_MAX_BYTES,
            });
        }
        Ok(Self {
            index,
            blob: hex_encode(blob),
        })
    }

    /// Bytes do blob.
    pub fn bytes(&self) -> Result<Vec<u8>> {
        hex_decode(&self.blob).ok_or(Error::InvalidHex {
            field: "macro blob",
            value: self.blob.clone(),
            expected: 0,
        })
    }

    /// `true` quando o slot está vazio.
    pub fn is_empty(&self) -> bool {
        self.blob.is_empty() || self.blob.chars().all(|c| c == '0')
    }
}

/// Hashes por seção, gravados junto com o conteúdo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Integrity {
    /// Sempre `sha256` hoje; o campo permite trocar o algoritmo sem mudar o
    /// layout do arquivo.
    pub algorithm: String,
    /// Nome da seção → SHA-256 do JSON canônico dela.
    pub sections: BTreeMap<String, String>,
}

impl Integrity {
    /// Hash declarado para uma seção, se houver.
    pub fn get(&self, section: &str) -> Option<&str> {
        self.sections.get(section).map(String::as_str)
    }

    /// Conjunto vazio (o que se tem antes de selar).
    pub fn empty() -> Self {
        Self {
            algorithm: "sha256".to_string(),
            sections: BTreeMap::new(),
        }
    }
}

/// Qual recorte do backup um arquivo carrega.
///
/// O `.epbak` completo tem perfis, keymap, macros e iluminação. Uma exportação
/// pode ser um recorte: um perfil só (para mandar o keymap de um perfil a
/// alguém), todas as macros (para trocar só elas) ou o backup inteiro. O
/// recorte fica gravado **no arquivo**, e não só no nome dele, porque um
/// arquivo de macros restaurado como se fosse completo apagaria o keymap: a
/// leitura precisa poder recusar.
///
/// `Full` não é escrito no JSON (campo omitido), então os backups anteriores a
/// este campo continuam byte a byte idênticos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportScope {
    /// Backup inteiro: perfis, macros e iluminação.
    #[serde(rename = "full")]
    Full,
    /// Só as macros; sem perfis e sem iluminação.
    #[serde(rename = "macros")]
    MacrosOnly,
    /// Um único perfil, com a iluminação dele; macros ficam de fora.
    #[serde(rename = "profile")]
    Profile(u8),
}

impl ExportScope {
    /// `true` só no backup inteiro.
    pub fn is_full(&self) -> bool {
        matches!(self, ExportScope::Full)
    }

    /// `full`, `macros` ou `profile <n>`.
    pub fn describe(self) -> String {
        match self {
            ExportScope::Full => "full".to_string(),
            ExportScope::MacrosOnly => "macros".to_string(),
            ExportScope::Profile(index) => format!("profile {index}"),
        }
    }
}

impl Default for ExportScope {
    fn default() -> Self {
        ExportScope::Full
    }
}

/// O backup inteiro — a unidade que se grava, difuna e restaura.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupFile {
    /// Versão do schema (sempre [`SCHEMA_VERSION`] em memória).
    pub schema_version: u16,
    /// Instante da captura, em segundos Unix UTC (0 = não informado).
    pub captured_at: u64,
    /// Quem foi fotografado.
    pub device: DeviceIdentity,
    /// Perfil selecionado no teclado no momento da captura.
    pub active_profile: u8,
    /// Recorte que o arquivo carrega; omitido no backup inteiro.
    #[serde(default, skip_serializing_if = "ExportScope::is_full")]
    pub scope: ExportScope,
    /// Perfis, em ordem de índice.
    pub profiles: Vec<Profile>,
    /// Macros, em ordem de índice.
    pub macros: Vec<MacroSlot>,
    /// Iluminação por efeito, ordenada por (perfil, efeito).
    pub lighting: Vec<LightingEntry>,
    /// Hashes por seção, calculados na gravação e verificados na leitura.
    #[serde(default = "Integrity::empty")]
    pub integrity: Integrity,
}

/// Corpo coberto pela seção `keymap`: perfis + perfil ativo.
#[derive(Serialize)]
struct KeymapSection<'a> {
    active_profile: u8,
    profiles: &'a [Profile],
}

impl BackupFile {
    /// Backup novo, vazio, com o perfil 0 em duas camadas.
    pub fn new(device: DeviceIdentity) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            captured_at: 0,
            device,
            active_profile: 0,
            scope: ExportScope::Full,
            profiles: vec![Profile::empty(0)],
            macros: Vec::new(),
            lighting: Vec::new(),
            integrity: Integrity::empty(),
        }
    }

    /// Fixa o instante da captura.
    pub fn with_timestamp(mut self, captured_at: u64) -> Self {
        self.captured_at = captured_at;
        self
    }

    /// Perfil por índice.
    pub fn profile(&self, index: u8) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.index == index)
    }

    /// Perfil mutável por índice.
    pub fn profile_mut(&mut self, index: u8) -> Option<&mut Profile> {
        self.profiles
            .iter_mut()
            .find(|profile| profile.index == index)
    }

    /// Perfil por índice, criando-o com as duas camadas vazias se faltar.
    pub fn ensure_profile(&mut self, index: u8) -> &mut Profile {
        if self.profile(index).is_none() {
            self.profiles.push(Profile::empty(index));
            self.profiles.sort_by_key(|profile| profile.index);
        }
        self.profile_mut(index).expect("perfil recém-criado")
    }

    /// Camada, se existir.
    pub fn layer(&self, profile: u8, kind: LayerKind) -> Option<&Layer> {
        self.profile(profile).and_then(|p| p.layer(kind))
    }

    /// Os 128 slots de uma camada, com `none` onde ela não existe.
    pub fn slots(&self, profile: u8, kind: LayerKind) -> Vec<Slot> {
        match self.profile(profile) {
            Some(p) => p.slots(kind),
            None => vec![Slot::NONE; SLOTS_PER_LAYER],
        }
    }

    /// Um slot, se a camada existir.
    pub fn slot(&self, profile: u8, kind: LayerKind, index: usize) -> Option<Slot> {
        self.profile(profile)
            .and_then(|p| p.layer(kind))
            .and_then(|layer| layer.slot(index))
    }

    /// Grava um slot, criando perfil e camada quando faltam.
    pub fn set_slot(
        &mut self,
        profile: u8,
        kind: LayerKind,
        index: usize,
        slot: Slot,
    ) -> Result<()> {
        if profile >= MAX_PROFILES {
            return Err(Error::ProfileOutOfRange(profile));
        }
        if index >= SLOTS_PER_LAYER {
            return Err(Error::SlotOutOfRange {
                profile,
                layer: kind.as_str(),
                index: index.min(u8::MAX as usize) as u8,
            });
        }
        self.ensure_profile(profile).ensure_layer(kind).slots[index] = slot;
        Ok(())
    }

    /// Macro por índice.
    pub fn macro_slot(&self, index: u8) -> Option<&MacroSlot> {
        self.macros.iter().find(|slot| slot.index == index)
    }

    /// Entrada de iluminação de um efeito.
    pub fn lighting_state(&self, profile: u8, effect: u8) -> Option<&LightingState> {
        self.lighting
            .iter()
            .find(|entry| entry.profile == profile && entry.effect == effect)
            .map(|entry| &entry.state)
    }

    /// Índices de perfil presentes nos dois backups, em ordem.
    pub fn profile_indices(&self) -> Vec<u8> {
        let mut out: Vec<u8> = self.profiles.iter().map(|p| p.index).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Hash recalculado de cada seção, na ordem de [`SECTIONS`].
    pub fn computed_integrity(&self) -> Result<Integrity> {
        let keymap = KeymapSection {
            active_profile: self.active_profile,
            profiles: &self.profiles,
        };
        let mut sections = BTreeMap::new();
        sections.insert(SECTION_IDENTITY.to_string(), section_hash(&self.device)?);
        sections.insert(SECTION_KEYMAP.to_string(), section_hash(&keymap)?);
        sections.insert(SECTION_MACROS.to_string(), section_hash(&self.macros)?);
        sections.insert(SECTION_LIGHTING.to_string(), section_hash(&self.lighting)?);
        Ok(Integrity {
            algorithm: "sha256".to_string(),
            sections,
        })
    }

    /// Confere cada seção contra o hash que o arquivo declara.
    pub fn verify_integrity(&self) -> Result<()> {
        if self.integrity.algorithm != "sha256" {
            return Err(Error::Corrupt {
                what: "integrity.algorithm",
                detail: format!("`{}` desconhecido", self.integrity.algorithm),
            });
        }
        let computed = self.computed_integrity()?;
        for section in SECTIONS {
            match (self.integrity.get(section), computed.get(section)) {
                (Some(stored), Some(expected)) if stored == expected => {}
                (Some(_), Some(_)) => {
                    return Err(Error::SectionHashMismatch { section });
                }
                _ => {
                    return Err(Error::Corrupt {
                        what: "integrity.sections",
                        detail: format!("seção `{section}` sem hash"),
                    })
                }
            }
        }
        Ok(())
    }

    /// Recalcula os hashes e devolve o arquivo pronto para gravar.
    ///
    /// Além de [`BackupFile::validate`], recusa macro com tecla presa: o
    /// fornecedor faz a mesma checagem antes de gravar
    /// (`checkAreAllKeysReleased`), e um arquivo que carrega `press` sem
    /// `release` deixaria a tecla travada no host assim que fosse restaurado.
    /// A checagem fica **aqui**, no caminho de gravação, e não na leitura: um
    /// backup antigo com macro torto continua abrindo, e quem quiser auditá-lo
    /// chama [`BackupFile::check_macro_balance`].
    pub fn sealed(mut self) -> Result<Self> {
        self.validate()?;
        self.check_macro_balance()?;
        self.integrity = self.computed_integrity()?;
        Ok(self)
    }

    /// Confere o balanço press/release de cada slot de macro.
    pub fn check_macro_balance(&self) -> Result<()> {
        crate::macro_balance::check_all(&self.macros).map_err(Error::from)
    }

    /// Invariantes estruturais do modelo.
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(Error::UnsupportedSchema {
                found: self.schema_version,
                current: SCHEMA_VERSION,
            });
        }
        match self.scope {
            ExportScope::MacrosOnly => {
                if !self.profiles.is_empty() || !self.lighting.is_empty() {
                    return Err(Error::Corrupt {
                        what: "scope",
                        detail: format!(
                            "exportação `macros` carrega {} perfis e {} entradas de luz",
                            self.profiles.len(),
                            self.lighting.len()
                        ),
                    });
                }
            }
            ExportScope::Full | ExportScope::Profile(_) => {
                if self.profiles.is_empty() {
                    return Err(Error::NoProfiles);
                }
                let mut seen_profiles = Vec::new();
                for profile in &self.profiles {
                    if profile.index >= MAX_PROFILES {
                        return Err(Error::ProfileOutOfRange(profile.index));
                    }
                    if seen_profiles.contains(&profile.index) {
                        return Err(Error::DuplicateProfile(profile.index));
                    }
                    seen_profiles.push(profile.index);

                    let mut seen_layers: Vec<LayerKind> = Vec::new();
                    for layer in &profile.layers {
                        if layer.slots.len() != SLOTS_PER_LAYER {
                            return Err(Error::SlotCount {
                                profile: profile.index,
                                layer: layer.kind.as_str(),
                                found: layer.slots.len(),
                                expected: SLOTS_PER_LAYER,
                            });
                        }
                        if seen_layers.contains(&layer.kind) {
                            return Err(Error::DuplicateLayer {
                                profile: profile.index,
                                layer: layer.kind.as_str(),
                            });
                        }
                        seen_layers.push(layer.kind);
                    }
                }
                if !seen_profiles.contains(&self.active_profile) {
                    return Err(Error::Corrupt {
                        what: "active_profile",
                        detail: format!("perfil {} não existe no arquivo", self.active_profile),
                    });
                }
                if let ExportScope::Profile(index) = self.scope {
                    let single = self.profiles.len() == 1
                        && self.profiles[0].index == index
                        && self.active_profile == index;
                    if !single {
                        return Err(Error::Corrupt {
                            what: "scope",
                            detail: format!(
                                "exportação do perfil {index} traz {} perfis e o ativo é {}",
                                self.profiles.len(),
                                self.active_profile
                            ),
                        });
                    }
                    if let Some(entry) = self.lighting.iter().find(|e| e.profile != index) {
                        return Err(Error::Corrupt {
                            what: "scope",
                            detail: format!(
                                "exportação do perfil {index} traz luz do perfil {}",
                                entry.profile
                            ),
                        });
                    }
                }
            }
        }

        let mut seen_macros = Vec::new();
        for slot in &self.macros {
            if seen_macros.contains(&slot.index) {
                return Err(Error::DuplicateMacro(slot.index));
            }
            seen_macros.push(slot.index);
            if slot.blob.len() > MACRO_MAX_BYTES * 2 {
                return Err(Error::MacroTooLong {
                    index: slot.index,
                    len: slot.blob.len() / 2,
                    max: MACRO_MAX_BYTES,
                });
            }
            slot.bytes()?;
        }

        let mut seen_lighting = Vec::new();
        let mut active_profiles = Vec::new();
        for entry in &self.lighting {
            if entry.profile >= MAX_PROFILES {
                return Err(Error::ProfileOutOfRange(entry.profile));
            }
            if seen_lighting.contains(&(entry.profile, entry.effect)) {
                return Err(Error::DuplicateLighting {
                    profile: entry.profile,
                    effect: entry.effect,
                });
            }
            seen_lighting.push((entry.profile, entry.effect));
            if entry.active {
                if active_profiles.contains(&entry.profile) {
                    return Err(Error::Corrupt {
                        what: "lighting",
                        detail: format!("perfil {} declara dois efeitos ativos", entry.profile),
                    });
                }
                active_profiles.push(entry.profile);
            }
        }
        Ok(())
    }

    /// Mesma coisa que [`BackupFile::validate`] mais a ordenação canônica:
    /// perfis por índice, camadas base→fn, macros por índice, iluminação por
    /// (perfil, efeito). É o estado em que o arquivo é gravado e comparado.
    pub fn normalized(mut self) -> Self {
        self.profiles.sort_by_key(|profile| profile.index);
        for profile in &mut self.profiles {
            profile.layers.sort_by_key(|layer| layer.kind);
        }
        self.macros.sort_by_key(|slot| slot.index);
        self.lighting
            .sort_by_key(|entry| (entry.profile, entry.effect));
        self
    }

    /// Igualdade de **conteúdo**: ignora instante de captura e hashes.
    ///
    /// É a comparação que a restauração usa, senão dois backups do mesmo
    /// teclado feitos em minutos diferentes nunca seriam "iguais" e o plano
    /// nunca ficaria vazio.
    pub fn same_content(&self, other: &Self) -> bool {
        if self.device != other.device || self.active_profile != other.active_profile {
            return false;
        }
        if self.sorted_profiles() != other.sorted_profiles() {
            return false;
        }
        let mut mine: Vec<&MacroSlot> = self.macros.iter().collect();
        mine.sort_by_key(|slot| slot.index);
        let mut theirs: Vec<&MacroSlot> = other.macros.iter().collect();
        theirs.sort_by_key(|slot| slot.index);
        if mine != theirs {
            return false;
        }
        let mut mine: Vec<(u8, u8, bool, LightingState)> = self
            .lighting
            .iter()
            .map(|e| (e.profile, e.effect, e.active, e.state))
            .collect();
        mine.sort();
        let mut theirs: Vec<(u8, u8, bool, LightingState)> = other
            .lighting
            .iter()
            .map(|e| (e.profile, e.effect, e.active, e.state))
            .collect();
        theirs.sort();
        mine == theirs
    }

    fn sorted_profiles(&self) -> Vec<&Profile> {
        let mut out: Vec<&Profile> = self.profiles.iter().collect();
        out.sort_by_key(|profile| profile.index);
        out
    }
}
