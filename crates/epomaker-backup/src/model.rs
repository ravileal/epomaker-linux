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

/// Seção **opcional** dos ajustes do eixo magnético (curso, RT, dead zone por
/// tecla). Ausente nos arquivos gravados antes de o formato cobrir o 磁轴.
pub const SECTION_MAGNETIC: &str = "magnetic";
/// Seção **opcional** do índice nome→slot das macros. O nome não viaja no blob
/// (o fornecedor o guarda em `ALL_MACROS`), então ele mora aqui.
pub const SECTION_MACRO_NAMES: &str = "macro_names";
/// Seção **opcional** das árvores de arte de tela (`screen_image_buffer`) e do
/// cache de galeria (`db_img_share`), como referências por hash.
pub const SECTION_SCREEN: &str = "screen";

/// Todas as seções obrigatórias, na ordem em que o arquivo as apresenta.
///
/// Um arquivo v0/v1 antigo declara exatamente estes quatro hashes; a leitura
/// não exige os opcionais, senão o formato deixaria de abrir os próprios
/// arquivos que já gravou.
pub const SECTIONS: [&str; 4] = [
    SECTION_IDENTITY,
    SECTION_KEYMAP,
    SECTION_MACROS,
    SECTION_LIGHTING,
];

/// Seções que só existem em arquivos novos. Ausência não é corrupção: é a
/// geração anterior, que não capturava aquele dado (ver
/// [`BackupFile::missing_optional_sections`]).
pub const OPTIONAL_SECTIONS: [&str; 3] = [
    SECTION_MAGNETIC,
    SECTION_MACRO_NAMES,
    SECTION_SCREEN,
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

/// Maior nome de arte de tela aceito na seção `screen` (`value.length > 20` no
/// fornecedor, ver [`crate::screen_import::MAX_NAME_CHARS`]).
pub const SCREEN_NAME_MAX_CHARS: usize = crate::screen_import::MAX_NAME_CHARS;

/// Maior nome de macro aceito na seção `macro_names`.
///
/// O fornecedor não limita o nome no blob (ele nem viaja no fio); 64 caracteres
/// é o teto que este formato adota para um rótulo digitado pelo usuário.
pub const MACRO_NAME_MAX_CHARS: usize = 64;

/// Ajustes de uma tecla do eixo magnético, em milímetros.
///
/// Espelha os campos do `royuan-codec` (`MagneticField`) sem depender dele: o
/// backup é formato, e o mesmo arquivo precisa ser lido sem o codec da placa.
/// `None` significa "este campo não foi capturado/definido", que é diferente de
/// `0.0 mm` (uma posição real).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MagneticKey {
    /// Índice da tecla no bloco (0-based).
    pub index: u16,
    /// 触发行程 — ponto de acionamento.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel: Option<f32>,
    /// 抬起行程 — ponto de liberação.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift: Option<f32>,
    /// RT触发行程.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rt_press: Option<f32>,
    /// RT抬起行程.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rt_lift: Option<f32>,
    /// 动态键程的起始行程.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<f32>,
    /// 死区.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dead_zone: Option<f32>,
    /// 顶部死区 (só nos modelos que o fornecedor libera).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_dead_zone: Option<f32>,
}

impl MagneticKey {
    /// Tecla vazia (nenhum campo definido).
    pub fn new(index: u16) -> Self {
        Self {
            index,
            travel: None,
            lift: None,
            rt_press: None,
            rt_lift: None,
            dynamic: None,
            dead_zone: None,
            top_dead_zone: None,
        }
    }

    /// Todos os campos em milímetros, na ordem do fornecedor.
    pub fn fields(&self) -> [(&'static str, Option<f32>); 7] {
        [
            ("travel", self.travel),
            ("lift", self.lift),
            ("rt_press", self.rt_press),
            ("rt_lift", self.rt_lift),
            ("dynamic", self.dynamic),
            ("dead_zone", self.dead_zone),
            ("top_dead_zone", self.top_dead_zone),
        ]
    }

    /// `true` quando nenhum campo está definido.
    pub fn is_empty(&self) -> bool {
        self.fields().iter().all(|(_, value)| value.is_none())
    }
}

/// Os ajustes magnéticos de um perfil (o "modo" que o usuário troca no teclado).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MagneticProfile {
    /// Índice do perfil 0..=7, como no keymap.
    pub profile: u8,
    /// Teclas em ordem de índice.
    #[serde(default)]
    pub keys: Vec<MagneticKey>,
}

impl MagneticProfile {
    /// Perfil sem nenhuma tecla.
    pub fn empty(profile: u8) -> Self {
        Self {
            profile,
            keys: Vec::new(),
        }
    }

    /// Tecla por índice.
    pub fn key(&self, index: u16) -> Option<&MagneticKey> {
        self.keys.iter().find(|key| key.index == index)
    }
}

/// Seção `magnetic`: precisão do fio e os ajustes por perfil.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MagneticSettings {
    /// Passo do fio em milímetros (`0.01`, `0.005`, `0.001`).
    pub precision_mm: f32,
    /// Perfis com ajuste capturado, em ordem de índice.
    #[serde(default)]
    pub profiles: Vec<MagneticProfile>,
}

// `f32` não implementa `Eq`; os valores aqui passam por `validate`, que recusa
// NaN/infinito, então a igualdade é total no domínio aceito. O `Eq` manual é o
// que mantém `BackupFile: Eq` como o resto do modelo.
impl Eq for MagneticKey {}
impl Eq for MagneticSettings {}

impl MagneticSettings {
    /// Seção vazia com a precisão do fio.
    pub fn new(precision_mm: f32) -> Self {
        Self {
            precision_mm,
            profiles: Vec::new(),
        }
    }
}

/// Uma entrada do índice nome→slot das macros.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacroName {
    /// Nome mostrado ao usuário.
    pub name: String,
    /// Slot de macro que ele nomeia.
    pub slot: u8,
}

impl MacroName {
    /// Par nome/slot.
    pub fn new(name: impl Into<String>, slot: u8) -> Self {
        Self {
            name: name.into(),
            slot,
        }
    }
}

/// Uma imagem guardada numa árvore, referenciada pelo hash do conteúdo.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenAsset {
    /// SHA-256 do conteúdo, hexadecimal minúsculo (mesmo nome do arquivo no
    /// [`crate::image_store`]).
    pub hash: String,
    /// Tamanho do arquivo em bytes (nunca zero).
    pub bytes: u64,
    /// Nome de exibição, até [`SCREEN_NAME_MAX_CHARS`] caracteres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ScreenAsset {
    /// Referência mínima por hash e tamanho.
    pub fn new(hash: impl Into<String>, bytes: u64) -> Self {
        Self {
            hash: hash.into(),
            bytes,
            name: None,
        }
    }

    /// Anexa o nome de exibição.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
}

/// Uma das duas árvores de imagem do fornecedor.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenTree {
    /// `screen_image_buffer` ou `db_img_share`.
    pub tree: String,
    /// Imagens da árvore, ordenadas por hash.
    #[serde(default)]
    pub assets: Vec<ScreenAsset>,
}

impl ScreenTree {
    /// Árvore vazia (o nome é validado na gravação).
    pub fn new(tree: impl Into<String>) -> Self {
        Self {
            tree: tree.into(),
            assets: Vec::new(),
        }
    }
}

/// Seção `screen`: as duas árvores de arte/cache, com o conteúdo endereçado
/// por hash. Os bytes das imagens continuam no [`crate::image_store`]; o
/// `.epbak` guarda o índice que diz o que existia no momento da captura.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenArtifacts {
    /// Árvores presentes, ordenadas por nome.
    #[serde(default)]
    pub trees: Vec<ScreenTree>,
}

impl ScreenArtifacts {
    /// Seção vazia.
    pub fn new() -> Self {
        Self { trees: Vec::new() }
    }

    /// Árvore por nome.
    pub fn tree(&self, tree: &str) -> Option<&ScreenTree> {
        self.trees.iter().find(|entry| entry.tree == tree)
    }
}

impl Default for ScreenArtifacts {
    fn default() -> Self {
        Self::new()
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

/// Política de validação de um arquivo.
///
/// Duas políticas explícitas, uma flag cada — não existe caminho silencioso:
/// a gravação usa [`ValidationPolicy::Strict`]; quem lê um arquivo de terceiro
/// ou corrompido pode pedir [`ValidationPolicy::PreserveAndSkip`] e receber o
/// que sobrou **com o relatório do que foi pulado**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ValidationPolicy {
    /// Qualquer incoerência é erro (`encode` e `sealed` sempre usam esta).
    #[serde(rename = "strict")]
    Strict,
    /// Mantém o que é válido, descarta a entrada inválida e reporta cada
    /// descarte; usado ao abrir arquivo de origem desconhecida.
    #[serde(rename = "preserve-and-skip")]
    PreserveAndSkip,
}

impl ValidationPolicy {
    /// `true` na política estrita.
    pub fn is_strict(self) -> bool {
        matches!(self, ValidationPolicy::Strict)
    }

    /// `strict` ou `preserve-and-skip`.
    pub fn as_str(self) -> &'static str {
        match self {
            ValidationPolicy::Strict => "strict",
            ValidationPolicy::PreserveAndSkip => "preserve-and-skip",
        }
    }
}

impl fmt::Display for ValidationPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Uma entrada descartada pela política preserve-and-skip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    /// Região do modelo (`profile`, `macros`, `magnetic`, `screen`…).
    pub what: &'static str,
    /// O que foi descartado e por quê.
    pub detail: String,
}

/// Resultado de uma validação, com o que a política pulou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationReport {
    /// Política aplicada.
    pub policy: ValidationPolicy,
    /// Entradas descartadas, na ordem em que foram encontradas.
    pub skipped: Vec<ValidationIssue>,
}

impl ValidationReport {
    /// `true` quando nada foi descartado.
    pub fn is_clean(&self) -> bool {
        self.skipped.is_empty()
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
    /// Ajustes do eixo magnético, quando o arquivo os capturou.
    ///
    /// `None` = arquivo da geração que não guardava 磁轴; não é erosão de dado,
    /// é ausência declarada ([`BackupFile::missing_optional_sections`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magnetic: Option<MagneticSettings>,
    /// Índice nome→slot das macros, ordenado por nome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_names: Option<Vec<MacroName>>,
    /// Árvores de arte de tela e cache de galeria.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<ScreenArtifacts>,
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
            magnetic: None,
            macro_names: None,
            screen: None,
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

    /// Ajuste magnético de uma tecla, se a seção existir.
    pub fn magnetic_key(&self, profile: u8, index: u16) -> Option<&MagneticKey> {
        self.magnetic
            .as_ref()?
            .profiles
            .iter()
            .find(|entry| entry.profile == profile)?
            .key(index)
    }

    /// Slot de macro que um nome nomeia (`None` sem a seção ou sem o nome).
    pub fn macro_slot_by_name(&self, name: &str) -> Option<u8> {
        self.macro_names
            .as_ref()?
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.slot)
    }

    /// Nome do macro de um slot, se a seção existir.
    pub fn macro_name_for(&self, slot: u8) -> Option<&str> {
        self.macro_names
            .as_ref()?
            .iter()
            .find(|entry| entry.slot == slot)
            .map(|entry| entry.name.as_str())
    }

    /// Nomeia o macro de um slot no índice nome→slot.
    ///
    /// O nome não cabe no blob (o fornecedor o guarda em `ALL_MACROS`), então o
    /// índice é a única ponte entre "rápido" e o slot 3. Um slot tem no máximo
    /// um nome e um nome aponta para um slot só: renomear substitui a entrada,
    /// e um nome novo para um slot já nomeado troca o rótulo antigo.
    pub fn name_macro(&mut self, name: impl Into<String>, slot: u8) -> Result<()> {
        let name = name.into();
        if name.trim().is_empty() || name.chars().count() > MACRO_NAME_MAX_CHARS {
            return Err(Error::Corrupt {
                what: "macro_names",
                detail: format!("nome `{name}` vazio ou acima de {MACRO_NAME_MAX_CHARS} caracteres"),
            });
        }
        if self.macro_slot(slot).is_none() {
            return Err(Error::Corrupt {
                what: "macro_names",
                detail: format!("slot {slot} não tem macro no arquivo"),
            });
        }
        let names = self.macro_names.get_or_insert_with(Vec::new);
        names.retain(|entry| entry.slot != slot && entry.name != name);
        names.push(MacroName::new(name, slot));
        names.sort();
        Ok(())
    }

    /// Referência de uma imagem numa árvore, se a seção existir.
    pub fn screen_asset(&self, tree: &str, hash: &str) -> Option<&ScreenAsset> {
        self.screen
            .as_ref()?
            .tree(tree)?
            .assets
            .iter()
            .find(|asset| asset.hash.eq_ignore_ascii_case(hash))
    }

    /// Seções presentes no arquivo (as obrigatórias sempre + as opcionais que
    /// esta geração gravou).
    pub fn present_sections(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = SECTIONS.to_vec();
        if self.magnetic.is_some() {
            out.push(SECTION_MAGNETIC);
        }
        if self.macro_names.is_some() {
            out.push(SECTION_MACRO_NAMES);
        }
        if self.screen.is_some() {
            out.push(SECTION_SCREEN);
        }
        out
    }

    /// Seções opcionais ausentes — o diagnóstico de "arquivo da geração
    /// anterior". Ausência não é erro: a seção não foi capturada, e tratá-la
    /// como vazia seria inventar dado (ver [`crate::container::decode_with_report`]).
    pub fn missing_optional_sections(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.magnetic.is_none() {
            out.push(SECTION_MAGNETIC);
        }
        if self.macro_names.is_none() {
            out.push(SECTION_MACRO_NAMES);
        }
        if self.screen.is_none() {
            out.push(SECTION_SCREEN);
        }
        out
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
        // As opcionais entram no mapa só quando existem. É o que mantém o
        // arquivo antigo byte a byte idêntico ao ser regravado: sem dado, sem
        // hash declarado, e o hash global continua cobrindo o corpo inteiro.
        if let Some(magnetic) = &self.magnetic {
            sections.insert(SECTION_MAGNETIC.to_string(), section_hash(magnetic)?);
        }
        if let Some(names) = &self.macro_names {
            sections.insert(SECTION_MACRO_NAMES.to_string(), section_hash(names)?);
        }
        if let Some(screen) = &self.screen {
            sections.insert(SECTION_SCREEN.to_string(), section_hash(screen)?);
        }
        Ok(Integrity {
            algorithm: "sha256".to_string(),
            sections,
        })
    }

    /// Confere cada seção contra o hash que o arquivo declara.
    ///
    /// As quatro seções obrigatórias são exigidas sempre. As opcionais seguem a
    /// presença do dado: seção presente sem hash é corrupção (o conteúdo não
    /// estaria coberto) e hash sem seção também (o arquivo declara cobrir algo
    /// que não carrega).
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
        for section in OPTIONAL_SECTIONS {
            match (self.integrity.get(section), computed.get(section)) {
                (None, None) => {}
                (Some(stored), Some(expected)) if stored == expected => {}
                (Some(_), Some(_)) => return Err(Error::SectionHashMismatch { section }),
                (Some(_), None) => {
                    return Err(Error::Corrupt {
                        what: "integrity.sections",
                        detail: format!("hash da seção `{section}` sem dado correspondente"),
                    })
                }
                (None, Some(_)) => {
                    return Err(Error::Corrupt {
                        what: "integrity.sections",
                        detail: format!("seção `{section}` presente sem hash"),
                    })
                }
            }
        }
        if let Some(unknown) = self.integrity.sections.keys().find(|section| {
            !SECTIONS.contains(&section.as_str()) && !OPTIONAL_SECTIONS.contains(&section.as_str())
        }) {
            return Err(Error::Corrupt {
                what: "integrity.sections",
                detail: format!("seção `{unknown}` não existe neste schema"),
            });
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

    /// Invariantes estruturais do modelo, na política **estrita**: qualquer
    /// incoerência é erro e nada é gravado. É o caminho de `encode`/`sealed`.
    pub fn validate(&self) -> Result<()> {
        self.validate_strict()
    }

    fn validate_strict(&self) -> Result<()> {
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
                if self.magnetic.is_some() || self.screen.is_some() {
                    return Err(Error::Corrupt {
                        what: "scope",
                        detail: "exportação `macros` carrega seção magnética ou de tela".to_string(),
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
                    if let Some(magnetic) = &self.magnetic {
                        if let Some(entry) = magnetic
                            .profiles
                            .iter()
                            .find(|entry| entry.profile != index)
                        {
                            return Err(Error::Corrupt {
                                what: "scope",
                                detail: format!(
                                    "exportação do perfil {index} traz ajuste magnético do perfil {}",
                                    entry.profile
                                ),
                            });
                        }
                    }
                    if self.screen.is_some() {
                        return Err(Error::Corrupt {
                            what: "scope",
                            detail: format!(
                                "exportação do perfil {index} traz as árvores de tela da máquina"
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
        self.check_optional_sections()?;
        Ok(())
    }

    /// Invariantes das seções opcionais, quando presentes.
    fn check_optional_sections(&self) -> Result<()> {
        if let Some(names) = &self.macro_names {
            let mut seen_names: Vec<&str> = Vec::new();
            let mut seen_slots: Vec<u8> = Vec::new();
            for entry in names {
                if entry.name.trim().is_empty() {
                    return Err(Error::Corrupt {
                        what: "macro_names",
                        detail: "nome de macro vazio".to_string(),
                    });
                }
                if entry.name.chars().count() > MACRO_NAME_MAX_CHARS {
                    return Err(Error::Corrupt {
                        what: "macro_names",
                        detail: format!(
                            "nome `{}` acima de {MACRO_NAME_MAX_CHARS} caracteres",
                            entry.name
                        ),
                    });
                }
                if seen_names.contains(&entry.name.as_str()) {
                    return Err(Error::Corrupt {
                        what: "macro_names",
                        detail: format!("nome `{}` aparece mais de uma vez", entry.name),
                    });
                }
                if seen_slots.contains(&entry.slot) {
                    return Err(Error::Corrupt {
                        what: "macro_names",
                        detail: format!("dois nomes apontam para o slot {}", entry.slot),
                    });
                }
                if self.macro_slot(entry.slot).is_none() {
                    return Err(Error::Corrupt {
                        what: "macro_names",
                        detail: format!(
                            "nome `{}` aponta para o slot {} sem macro no arquivo",
                            entry.name, entry.slot
                        ),
                    });
                }
                seen_names.push(entry.name.as_str());
                seen_slots.push(entry.slot);
            }
        }

        if let Some(magnetic) = &self.magnetic {
            if !magnetic.precision_mm.is_finite() || magnetic.precision_mm <= 0.0 {
                return Err(Error::Corrupt {
                    what: "magnetic",
                    detail: format!(
                        "precisão {} mm não é um passo positivo",
                        magnetic.precision_mm
                    ),
                });
            }
            let mut seen_profiles: Vec<u8> = Vec::new();
            for profile in &magnetic.profiles {
                if profile.profile >= MAX_PROFILES {
                    return Err(Error::ProfileOutOfRange(profile.profile));
                }
                if seen_profiles.contains(&profile.profile) {
                    return Err(Error::DuplicateProfile(profile.profile));
                }
                seen_profiles.push(profile.profile);
                let mut seen_keys: Vec<u16> = Vec::new();
                for key in &profile.keys {
                    if seen_keys.contains(&key.index) {
                        return Err(Error::Corrupt {
                            what: "magnetic",
                            detail: format!(
                                "perfil {}: tecla {} aparece mais de uma vez",
                                profile.profile, key.index
                            ),
                        });
                    }
                    seen_keys.push(key.index);
                    for (field, value) in key.fields() {
                        if let Some(mm) = value {
                            if !mm.is_finite() || mm < 0.0 {
                                return Err(Error::Corrupt {
                                    what: "magnetic",
                                    detail: format!(
                                        "perfil {} tecla {}: {field} = {mm} mm inválido",
                                        profile.profile, key.index
                                    ),
                                });
                            }
                        }
                    }
                }
            }
        }

        if let Some(screen) = &self.screen {
            let mut seen_trees: Vec<&str> = Vec::new();
            for tree in &screen.trees {
                if !crate::image_store::TREES.contains(&tree.tree.as_str()) {
                    return Err(Error::Corrupt {
                        what: "screen",
                        detail: format!(
                            "árvore `{}` desconhecida (use screen_image_buffer ou db_img_share)",
                            tree.tree
                        ),
                    });
                }
                if seen_trees.contains(&tree.tree.as_str()) {
                    return Err(Error::Corrupt {
                        what: "screen",
                        detail: format!("árvore `{}` aparece mais de uma vez", tree.tree),
                    });
                }
                seen_trees.push(tree.tree.as_str());
                let mut seen_hashes: Vec<String> = Vec::new();
                for asset in &tree.assets {
                    if asset.hash.len() != 64
                        || hex_decode(&asset.hash)
                            .filter(|bytes| bytes.len() == 32)
                            .is_none()
                    {
                        return Err(Error::Corrupt {
                            what: "screen",
                            detail: format!("`{}` não é SHA-256 de 64 dígitos", asset.hash),
                        });
                    }
                    let hash = asset.hash.to_ascii_lowercase();
                    if seen_hashes.contains(&hash) {
                        return Err(Error::Corrupt {
                            what: "screen",
                            detail: format!("hash {hash} repetido na árvore {}", tree.tree),
                        });
                    }
                    seen_hashes.push(hash);
                    if asset.bytes == 0 {
                        return Err(Error::Corrupt {
                            what: "screen",
                            detail: "imagem de 0 byte não existe".to_string(),
                        });
                    }
                    if let Some(name) = &asset.name {
                        if name.chars().count() > SCREEN_NAME_MAX_CHARS {
                            return Err(Error::Corrupt {
                                what: "screen",
                                detail: format!(
                                    "nome `{name}` acima de {SCREEN_NAME_MAX_CHARS} caracteres"
                                ),
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Valida sob a política pedida. `Strict` é o caminho de gravação;
    /// `PreserveAndSkip` nunca é usado implicitamente e devolve o relatório do
    /// que descartaria.
    pub fn validate_with(&self, policy: ValidationPolicy) -> Result<ValidationReport> {
        match policy {
            ValidationPolicy::Strict => {
                self.validate_strict()?;
                Ok(ValidationReport {
                    policy,
                    skipped: Vec::new(),
                })
            }
            ValidationPolicy::PreserveAndSkip => Ok(self.sanitized()?.1),
        }
    }

    /// Cópia com as entradas inválidas removidas e o relatório de cada descarte.
    ///
    /// A política preserve-and-skip do fornecedor mantém o que reconhece e
    /// ignora o resto em vez de abortar a gravação inteira. Aqui ela é
    /// **explícita**: quem chama sabe que recebeu um arquivo depurado, e o
    /// `encode` continua estrito para que um arquivo depurado nunca seja
    /// gravado por acidente sem passar pelo relatório.
    pub fn sanitized(&self) -> Result<(BackupFile, ValidationReport)> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(Error::UnsupportedSchema {
                found: self.schema_version,
                current: SCHEMA_VERSION,
            });
        }
        let mut file = self.clone();
        let mut skipped: Vec<ValidationIssue> = Vec::new();

        // Perfis e camadas: duplicata e contagem errada são descartadas.
        let mut profiles = Vec::new();
        let mut seen_profiles: Vec<u8> = Vec::new();
        for profile in &self.profiles {
            if profile.index >= MAX_PROFILES {
                skipped.push(issue(
                    "profile",
                    format!("perfil {} fora de 0..=7; descartado", profile.index),
                ));
                continue;
            }
            if seen_profiles.contains(&profile.index) {
                skipped.push(issue(
                    "profile",
                    format!("perfil {} repetido; a segunda cópia foi descartada", profile.index),
                ));
                continue;
            }
            seen_profiles.push(profile.index);
            let mut layers = Vec::new();
            let mut seen_layers: Vec<LayerKind> = Vec::new();
            for layer in &profile.layers {
                if layer.slots.len() != SLOTS_PER_LAYER {
                    skipped.push(issue(
                        "layer",
                        format!(
                            "perfil {} camada {}: {} slots (esperados {}); camada descartada",
                            profile.index,
                            layer.kind,
                            layer.slots.len(),
                            SLOTS_PER_LAYER
                        ),
                    ));
                    continue;
                }
                if seen_layers.contains(&layer.kind) {
                    skipped.push(issue(
                        "layer",
                        format!(
                            "perfil {} camada {} repetida; a segunda cópia foi descartada",
                            profile.index, layer.kind
                        ),
                    ));
                    continue;
                }
                seen_layers.push(layer.kind);
                layers.push(layer.clone());
            }
            let mut profile = profile.clone();
            profile.layers = layers;
            profiles.push(profile);
        }
        file.profiles = profiles;

        match self.scope {
            ExportScope::MacrosOnly => {
                if !file.profiles.is_empty() {
                    skipped.push(issue(
                        "scope",
                        format!(
                            "exportação `macros` trazia {} perfis; removidos",
                            file.profiles.len()
                        ),
                    ));
                    file.profiles.clear();
                }
                if !file.lighting.is_empty() {
                    skipped.push(issue(
                        "scope",
                        format!(
                            "exportação `macros` trazia {} entradas de luz; removidas",
                            file.lighting.len()
                        ),
                    ));
                    file.lighting.clear();
                }
                file.active_profile = 0;
                if file.magnetic.is_some() || file.screen.is_some() {
                    skipped.push(issue(
                        "scope",
                        "exportação `macros` trazia seção magnética/tela; removida".to_string(),
                    ));
                    file.magnetic = None;
                    file.screen = None;
                }
            }
            ExportScope::Profile(index) => {
                let total = file.profiles.len();
                let mut selected: Vec<Profile> = file
                    .profiles
                    .drain(..)
                    .filter(|profile| profile.index == index)
                    .collect();
                if selected.is_empty() {
                    return Err(Error::ProfileMissing(index));
                }
                if total != 1 || selected[0].index != index {
                    skipped.push(issue(
                        "scope",
                        format!(
                            "exportação do perfil {index} trazia {total} perfis; só o {index} ficou"
                        ),
                    ));
                }
                selected.truncate(1);
                file.profiles = selected;
                file.active_profile = index;
                let before = file.lighting.len();
                file.lighting.retain(|entry| entry.profile == index);
                if file.lighting.len() != before {
                    skipped.push(issue(
                        "scope",
                        format!(
                            "exportação do perfil {index} trazia luz de outro perfil; removida"
                        ),
                    ));
                }
                if !file.macros.is_empty() || file.macro_names.is_some() {
                    skipped.push(issue(
                        "scope",
                        format!(
                            "exportação do perfil {index} trazia macros; removidas com o índice de nomes"
                        ),
                    ));
                    file.macros.clear();
                    file.macro_names = None;
                }
                if let Some(magnetic) = &mut file.magnetic {
                    let before = magnetic.profiles.len();
                    magnetic.profiles.retain(|entry| entry.profile == index);
                    if magnetic.profiles.len() != before {
                        skipped.push(issue(
                            "scope",
                            format!(
                                "exportação do perfil {index} trazia ajuste magnético de outro perfil; removido"
                            ),
                        ));
                    }
                }
                if file.screen.is_some() {
                    skipped.push(issue(
                        "scope",
                        format!(
                            "exportação do perfil {index} trazia as árvores de tela; removidas"
                        ),
                    ));
                    file.screen = None;
                }
            }
            ExportScope::Full => {
                if file.profiles.is_empty() {
                    return Err(Error::NoProfiles);
                }
                if !file
                    .profiles
                    .iter()
                    .any(|profile| profile.index == file.active_profile)
                {
                    let fallback = file
                        .profiles
                        .iter()
                        .map(|profile| profile.index)
                        .min()
                        .unwrap_or(0);
                    skipped.push(issue(
                        "active_profile",
                        format!(
                            "perfil ativo {} não existe; o ativo passa a ser {fallback}",
                            file.active_profile
                        ),
                    ));
                    file.active_profile = fallback;
                }
            }
        }

        // Macros: índice duplicado, blob acima do limite e hex inválido saem.
        let mut macros = Vec::new();
        let mut seen_macros: Vec<u8> = Vec::new();
        for slot in &self.macros {
            if seen_macros.contains(&slot.index) {
                skipped.push(issue(
                    "macros",
                    format!("slot de macro {} repetido; a segunda cópia foi descartada", slot.index),
                ));
                continue;
            }
            if slot.blob.len() > MACRO_MAX_BYTES * 2 {
                skipped.push(issue(
                    "macros",
                    format!(
                        "macro {} tem {} bytes (teto {}); descartada",
                        slot.index,
                        slot.blob.len() / 2,
                        MACRO_MAX_BYTES
                    ),
                ));
                continue;
            }
            if slot.bytes().is_err() {
                skipped.push(issue(
                    "macros",
                    format!("macro {} não é hexadecimal válido; descartada", slot.index),
                ));
                continue;
            }
            seen_macros.push(slot.index);
            macros.push(slot.clone());
        }
        file.macros = macros;

        // Iluminação: par (perfil, efeito) duplicado e segundo `active` saem;
        // o segundo efeito ativo mantém os parâmetros, só perde a marca.
        let mut lighting = Vec::new();
        let mut seen_lighting: Vec<(u8, u8)> = Vec::new();
        let mut active_profiles: Vec<u8> = Vec::new();
        for entry in &file.lighting {
            if entry.profile >= MAX_PROFILES {
                skipped.push(issue(
                    "lighting",
                    format!(
                        "luz do perfil {} fora de 0..=7; descartada",
                        entry.profile
                    ),
                ));
                continue;
            }
            if seen_lighting.contains(&(entry.profile, entry.effect)) {
                skipped.push(issue(
                    "lighting",
                    format!(
                        "luz do perfil {} efeito {} repetida; a segunda cópia foi descartada",
                        entry.profile, entry.effect
                    ),
                ));
                continue;
            }
            seen_lighting.push((entry.profile, entry.effect));
            let mut entry = *entry;
            if entry.active {
                if active_profiles.contains(&entry.profile) {
                    skipped.push(issue(
                        "lighting",
                        format!(
                            "perfil {} declara dois efeitos ativos; a marca do efeito {} foi removida",
                            entry.profile, entry.effect
                        ),
                    ));
                    entry.active = false;
                } else {
                    active_profiles.push(entry.profile);
                }
            }
            lighting.push(entry);
        }
        file.lighting = lighting;

        // Índice nome→slot: nome vazio/repetido e slot sem macro saem.
        if let Some(names) = file.macro_names.clone() {
            let mut kept = Vec::new();
            let mut seen_names: Vec<String> = Vec::new();
            let mut seen_slots: Vec<u8> = Vec::new();
            for entry in names {
                if entry.name.trim().is_empty()
                    || entry.name.chars().count() > MACRO_NAME_MAX_CHARS
                {
                    skipped.push(issue(
                        "macro_names",
                        format!("nome `{}` inválido; descartado", entry.name),
                    ));
                    continue;
                }
                if seen_names.contains(&entry.name) {
                    skipped.push(issue(
                        "macro_names",
                        format!("nome `{}` repetido; a segunda cópia foi descartada", entry.name),
                    ));
                    continue;
                }
                if seen_slots.contains(&entry.slot) {
                    skipped.push(issue(
                        "macro_names",
                        format!(
                            "dois nomes apontam para o slot {}; `{}` foi descartado",
                            entry.slot, entry.name
                        ),
                    ));
                    continue;
                }
                if file.macro_slot(entry.slot).is_none() {
                    skipped.push(issue(
                        "macro_names",
                        format!(
                            "nome `{}` aponta para o slot {} sem macro; descartado",
                            entry.name, entry.slot
                        ),
                    ));
                    continue;
                }
                seen_names.push(entry.name.clone());
                seen_slots.push(entry.slot);
                kept.push(entry.clone());
            }
            file.macro_names = Some(kept);
        }

        // Eixo magnético: perfil/tecla duplicado saem; campo inválido vira None.
        if let Some(magnetic) = file.magnetic.clone() {
            if !magnetic.precision_mm.is_finite() || magnetic.precision_mm <= 0.0 {
                skipped.push(issue(
                    "magnetic",
                    format!(
                        "precisão {} mm inválida; a seção magnética foi descartada",
                        magnetic.precision_mm
                    ),
                ));
                file.magnetic = None;
            } else {
                let mut profiles = Vec::new();
                let mut seen_profiles: Vec<u8> = Vec::new();
                for profile in &magnetic.profiles {
                    if profile.profile >= MAX_PROFILES {
                        skipped.push(issue(
                            "magnetic",
                            format!(
                                "ajuste magnético do perfil {} fora de 0..=7; descartado",
                                profile.profile
                            ),
                        ));
                        continue;
                    }
                    if seen_profiles.contains(&profile.profile) {
                        skipped.push(issue(
                            "magnetic",
                            format!(
                                "ajuste magnético do perfil {} repetido; a segunda cópia foi descartada",
                                profile.profile
                            ),
                        ));
                        continue;
                    }
                    seen_profiles.push(profile.profile);
                    let mut keys = Vec::new();
                    let mut seen_keys: Vec<u16> = Vec::new();
                    for key in &profile.keys {
                        if seen_keys.contains(&key.index) {
                            skipped.push(issue(
                                "magnetic",
                                format!(
                                    "perfil {}: tecla {} repetida; a segunda cópia foi descartada",
                                    profile.profile, key.index
                                ),
                            ));
                            continue;
                        }
                        seen_keys.push(key.index);
                        let mut key = key.clone();
                        for (field, value) in key.fields() {
                            if let Some(mm) = value {
                                if !mm.is_finite() || mm < 0.0 {
                                    skipped.push(issue(
                                        "magnetic",
                                        format!(
                                            "perfil {} tecla {}: {field} = {mm} mm inválido; campo descartado",
                                            profile.profile, key.index
                                        ),
                                    ));
                                    clear_magnetic_field(&mut key, field);
                                }
                            }
                        }
                        if key.is_empty() {
                            skipped.push(issue(
                                "magnetic",
                                format!(
                                    "perfil {} tecla {} sem nenhum campo válido; descartada",
                                    profile.profile, key.index
                                ),
                            ));
                            continue;
                        }
                        keys.push(key);
                    }
                    let mut profile = profile.clone();
                    profile.keys = keys;
                    profiles.push(profile);
                }
                file.magnetic = Some(MagneticSettings {
                    precision_mm: magnetic.precision_mm,
                    profiles,
                });
            }
        }

        // Árvores de arte: árvore desconhecida e asset inválido/duplicado saem.
        if let Some(screen) = file.screen.clone() {
            let mut trees = Vec::new();
            let mut seen_trees: Vec<String> = Vec::new();
            for tree in &screen.trees {
                if !crate::image_store::TREES.contains(&tree.tree.as_str()) {
                    skipped.push(issue(
                        "screen",
                        format!("árvore `{}` desconhecida; descartada", tree.tree),
                    ));
                    continue;
                }
                if seen_trees.contains(&tree.tree) {
                    skipped.push(issue(
                        "screen",
                        format!("árvore `{}` repetida; a segunda cópia foi descartada", tree.tree),
                    ));
                    continue;
                }
                seen_trees.push(tree.tree.clone());
                let mut assets = Vec::new();
                let mut seen_hashes: Vec<String> = Vec::new();
                for asset in &tree.assets {
                    let valid_hash = asset.hash.len() == 64
                        && hex_decode(&asset.hash)
                            .filter(|bytes| bytes.len() == 32)
                            .is_some();
                    if !valid_hash || asset.bytes == 0 {
                        skipped.push(issue(
                            "screen",
                            format!(
                                "{}: referência `{}` inválida; descartada",
                                tree.tree, asset.hash
                            ),
                        ));
                        continue;
                    }
                    if asset
                        .name
                        .as_deref()
                        .is_some_and(|name| name.chars().count() > SCREEN_NAME_MAX_CHARS)
                    {
                        skipped.push(issue(
                            "screen",
                            format!("{}: nome acima de {SCREEN_NAME_MAX_CHARS} caracteres; descartado", tree.tree),
                        ));
                        continue;
                    }
                    let hash = asset.hash.to_ascii_lowercase();
                    if seen_hashes.contains(&hash) {
                        skipped.push(issue(
                            "screen",
                            format!("{}: hash {hash} repetido; a segunda cópia foi descartada", tree.tree),
                        ));
                        continue;
                    }
                    seen_hashes.push(hash);
                    assets.push(asset.clone());
                }
                let mut tree = tree.clone();
                tree.assets = assets;
                trees.push(tree);
            }
            file.screen = Some(ScreenArtifacts { trees });
        }

        file.integrity = Integrity::empty();
        Ok((
            file,
            ValidationReport {
                policy: ValidationPolicy::PreserveAndSkip,
                skipped,
            },
        ))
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
        if let Some(names) = &mut self.macro_names {
            names.sort();
        }
        if let Some(magnetic) = &mut self.magnetic {
            magnetic.profiles.sort_by_key(|profile| profile.profile);
            for profile in &mut magnetic.profiles {
                profile.keys.sort_by_key(|key| key.index);
            }
        }
        if let Some(screen) = &mut self.screen {
            screen.trees.sort_by(|left, right| left.tree.cmp(&right.tree));
            for tree in &mut screen.trees {
                tree.assets
                    .sort_by(|left, right| left.hash.cmp(&right.hash));
            }
        }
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
        if mine != theirs {
            return false;
        }
        self.sorted_macro_names() == other.sorted_macro_names()
            && self.sorted_magnetic() == other.sorted_magnetic()
            && self.sorted_screen() == other.sorted_screen()
    }

    fn sorted_macro_names(&self) -> Option<Vec<MacroName>> {
        self.macro_names.as_ref().map(|names| {
            let mut names = names.clone();
            names.sort();
            names
        })
    }

    fn sorted_magnetic(&self) -> Option<MagneticSettings> {
        self.magnetic.as_ref().map(|magnetic| {
            let mut magnetic = magnetic.clone();
            magnetic.profiles.sort_by_key(|profile| profile.profile);
            for profile in &mut magnetic.profiles {
                profile.keys.sort_by_key(|key| key.index);
            }
            magnetic
        })
    }

    fn sorted_screen(&self) -> Option<ScreenArtifacts> {
        self.screen.as_ref().map(|screen| {
            let mut screen = screen.clone();
            screen.trees.sort_by(|left, right| left.tree.cmp(&right.tree));
            for tree in &mut screen.trees {
                tree.assets.sort_by(|left, right| left.hash.cmp(&right.hash));
            }
            screen
        })
    }

    fn sorted_profiles(&self) -> Vec<&Profile> {
        let mut out: Vec<&Profile> = self.profiles.iter().collect();
        out.sort_by_key(|profile| profile.index);
        out
    }
}

fn issue(what: &'static str, detail: String) -> ValidationIssue {
    ValidationIssue { what, detail }
}

/// Zera um campo do ajuste magnético (a política preserve-and-skip descarta o
/// campo inválido e mantém o resto da tecla).
fn clear_magnetic_field(key: &mut MagneticKey, field: &'static str) {
    match field {
        "travel" => key.travel = None,
        "lift" => key.lift = None,
        "rt_press" => key.rt_press = None,
        "rt_lift" => key.rt_lift = None,
        "dynamic" => key.dynamic = None,
        "dead_zone" => key.dead_zone = None,
        "top_dead_zone" => key.top_dead_zone = None,
        _ => {}
    }
}
