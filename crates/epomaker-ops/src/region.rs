//! Modelo de regiões independente de família.
//!
//! O caminho reversível original só conhecia uma forma de keymap ROYUAN — oito
//! perfis, duas camadas, páginas de 56 bytes e um `LEDPARAM`, que é a geometria
//! do yc500. O gen2 tem quatro perfis e uma camada capturável, e cada família é
//! medida pela sua própria tabela ([`royuan_profiles`], [`royuan_layers`],
//! [`royuan_layer_bytes`]). As outras famílias do repo têm
//! outra forma de estado — o VIA tem camadas de keycodes de 16 bits e canais de
//! custom values; a 睿联威 tem keymap de 132 teclas, macros, luz lateral e uma
//! camada de cor por tecla — mas o problema operacional é o mesmo: **capturar
//! tudo antes de escrever, recusar o que a placa não expõe e repetir a escrita
//! exatamente na mesma ordem**.
//!
//! Este módulo separa as duas coisas que estavam acopladas:
//!
//! * [`RegionProvider`] — o que a família expõe, em ordem canônica, com o
//!   opcode de leitura e de escrita de cada região. Região que a família não
//!   expõe entra como [`RegionStatus::Unsupported`] com o motivo, nunca some.
//! * [`RegionBackend`] — o que o dispositivo sabe fazer, sem abrir HID: ler e
//!   gravar os bytes de uma região. O dublê de teste implementa o mesmo trait.
//!
//! [`RegionBackup::capture`] percorre o provedor; [`restore_region_backup`]
//! confere que o conjunto de regiões do arquivo é exatamente o da placa e só
//! então reescreve, na mesma ordem, relendo cada região.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use royuan_codec::macro_blob::{MACRO_BYTES, MACRO_SLOTS};
use serde::{Deserialize, Serialize};

use crate::error::OpError;

/// Versão do formato de backup por região.
///
/// v1 media o keymap gen2 com a geometria de **escrita** (8 perfis × 2 camadas
/// × 10 páginas de 56): 8192 bytes, com a camada Fn preenchida de zeros porque
/// o `0x90` não responde nessa placa. v2 segue a geometria real de leitura e de
/// escrita — 4 perfis, uma camada (a Fn não tem leitura medida), 512 bytes por
/// camada — e por isso um arquivo v1 **não** pode ser lido como se fosse v2: os
/// offsets mudam e o restore gravaria no lugar errado. [`RegionBackup::load`]
/// recusa o schema antigo com essa mensagem.
///
/// v3 acrescenta a região `magnetic` (o bloco do ponto de acionamento por
/// tecla, `GET 0xE5` / `SET 0x65`). O v3 é **compatível na leitura**: um
/// arquivo v2 continua abrindo e restaurando, e a região magnética — que ele
/// não tem — entra no relatório como pulada, nunca como inventada. Um arquivo
/// v3 aberto por um leitor v2 falha de forma clara: o schema é recusado por
/// [`RegionBackup::check_schema`] e o próprio serde não conhece o valor
/// `magnetic` de `RegionKind` (a mensagem nomeia a variante). Por isso o bump:
/// a grade ganhou uma região que o leitor antigo não sabe endereçar.
pub const REGION_SCHEMA: u32 = 3;

/// Schema mais antigo que este código ainda abre.
///
/// v2 é o formato anterior à região magnética. Ele é aceito porque nenhum
/// offset dele mudou — só falta uma região opcional —, e recusá-lo obrigaria a
/// jogar fora todo backup feito antes do bloco magnético.
pub const REGION_SCHEMA_MIN: u32 = 2;

/// As quatro famílias cujo estado reversível este crate cobre.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BoardFamily {
    /// ROYUAN yc500 (容园 v1).
    RoyuanYc500,
    /// ROYUAN gen2.
    RoyuanGen2,
    /// QMK/VIA raw-HID.
    Via,
    /// 睿联威 (Ruilianwei / RLW).
    Ruilianwei,
}

/// As quatro famílias, na ordem em que a matriz de regiões é impressa.
pub const FAMILIES: [BoardFamily; 4] = [
    BoardFamily::RoyuanYc500,
    BoardFamily::RoyuanGen2,
    BoardFamily::Via,
    BoardFamily::Ruilianwei,
];

impl BoardFamily {
    /// Slug estável (`yc500`, `gen2`, `via`, `ruilianwei`).
    pub fn name(self) -> &'static str {
        match self {
            BoardFamily::RoyuanYc500 => "yc500",
            BoardFamily::RoyuanGen2 => "gen2",
            BoardFamily::Via => "via",
            BoardFamily::Ruilianwei => "ruilianwei",
        }
    }

    /// Nome humano usado nos relatórios.
    pub fn label(self) -> &'static str {
        match self {
            BoardFamily::RoyuanYc500 => "ROYUAN yc500",
            BoardFamily::RoyuanGen2 => "ROYUAN gen2",
            BoardFamily::Via => "VIA/QMK",
            BoardFamily::Ruilianwei => "睿联威",
        }
    }

    /// Converte a família do `royuan-codec`, quando aplicável.
    pub fn from_royuan(family: royuan_codec::Family) -> Self {
        match family {
            royuan_codec::Family::Yc500 => BoardFamily::RoyuanYc500,
            royuan_codec::Family::Gen2 => BoardFamily::RoyuanGen2,
        }
    }

    /// Família do `royuan-codec`, quando a placa fala uma delas.
    pub fn royuan(self) -> Option<royuan_codec::Family> {
        match self {
            BoardFamily::RoyuanYc500 => Some(royuan_codec::Family::Yc500),
            BoardFamily::RoyuanGen2 => Some(royuan_codec::Family::Gen2),
            _ => None,
        }
    }

    /// Escopo de tabela de opcodes (`protocol-variants` quando existe).
    pub fn scope(self) -> &'static str {
        match self {
            BoardFamily::RoyuanYc500 => "yc500",
            BoardFamily::RoyuanGen2 => "rongyuan-v1",
            BoardFamily::Via => "via",
            BoardFamily::Ruilianwei => "ruilianwei",
        }
    }

    /// Interpreta o valor de `--family`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "yc500" | "royuan-yc500" | "royuan_yc500" => Some(BoardFamily::RoyuanYc500),
            "gen2" | "royuan-gen2" | "royuan_gen2" | "rongyuan-v1" => Some(BoardFamily::RoyuanGen2),
            "via" | "qmk" | "qmk-via" => Some(BoardFamily::Via),
            "ruilianwei" | "rlw" | "ruilianwei-codec" | "睿联威" => {
                Some(BoardFamily::Ruilianwei)
            }
            _ => None,
        }
    }
}

/// As sete regiões que o caminho reversível endereça.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionKind {
    /// Identidade do teclado (VID/PID/modelo/firmware). Somente leitura.
    Identity,
    /// Keymap completo: camadas, perfis e páginas.
    KeymapLayers,
    /// Estado de iluminação (efeito, brilho, cor).
    Lighting,
    /// Blob de macros.
    Macros,
    /// Camada de cor por tecla (custom lighting).
    PerKeyLighting,
    /// Bloco de opções gerais (KBOPTION/Win Lock).
    Settings,
    /// Bloco magnético: o ponto de acionamento (e o resto da configuração
    /// magnética) por tecla, `GET_MULTI_MAGNETISM` (0xE5) por sub-índice e
    /// página, reescrito páginas do mesmo bloco em `SET_MULTI_MAGNETISM`
    /// (0x65). Sem semântica: os bytes vão e voltam como vieram.
    Magnetic,
}

/// As sete regiões, na ordem canônica de captura e restauração.
///
/// `magnetic` fica por último de propósito: os índices 0..=5 são os mesmos do
/// schema 2, então um arquivo antigo continua com a imagem canônica igual byte
/// a byte, e a região nova entra depois sem deslocar nada.
pub const REGIONS: [RegionKind; 7] = [
    RegionKind::Identity,
    RegionKind::KeymapLayers,
    RegionKind::Lighting,
    RegionKind::Macros,
    RegionKind::PerKeyLighting,
    RegionKind::Settings,
    RegionKind::Magnetic,
];

impl RegionKind {
    /// Slug usado nos arquivos e no `--plan`.
    pub fn name(self) -> &'static str {
        match self {
            RegionKind::Identity => "identity",
            RegionKind::KeymapLayers => "keymap_layers",
            RegionKind::Lighting => "lighting",
            RegionKind::Macros => "macros",
            RegionKind::PerKeyLighting => "per_key_lighting",
            RegionKind::Settings => "settings",
            RegionKind::Magnetic => "magnetic",
        }
    }

    /// Descrição curta em português.
    pub fn label(self) -> &'static str {
        match self {
            RegionKind::Identity => "identidade",
            RegionKind::KeymapLayers => "keymap (camadas e perfis)",
            RegionKind::Lighting => "iluminação",
            RegionKind::Macros => "macros",
            RegionKind::PerKeyLighting => "iluminação por tecla",
            RegionKind::Settings => "bloco de opções",
            RegionKind::Magnetic => "bloco magnético (ponto de acionamento por tecla)",
        }
    }

    /// Índice estável usado no cabeçalho do arquivo.
    pub fn index(self) -> u8 {
        match self {
            RegionKind::Identity => 0,
            RegionKind::KeymapLayers => 1,
            RegionKind::Lighting => 2,
            RegionKind::Macros => 3,
            RegionKind::PerKeyLighting => 4,
            RegionKind::Settings => 5,
            RegionKind::Magnetic => 6,
        }
    }
}

/// Se a família expõe a região; quando não, por quê.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionStatus {
    /// A família tem comando de leitura (e, quando aplicável, de escrita).
    Supported,
    /// A família não expõe esta região; o motivo fica gravado no backup.
    Unsupported {
        /// Por que a região não existe nesta família.
        reason: String,
    },
}

impl RegionStatus {
    pub fn is_supported(&self) -> bool {
        matches!(self, RegionStatus::Supported)
    }

    /// Texto usado na matriz e no plano.
    pub fn label(&self) -> String {
        match self {
            RegionStatus::Supported => "suportada".to_string(),
            RegionStatus::Unsupported { reason } => format!("não suportada ({reason})"),
        }
    }
}

/// Direção de um opcode no plano.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OpDirection {
    Read,
    Write,
}

/// Um opcode nomeado que a região usa.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RegionOpcode {
    pub name: &'static str,
    pub code: u8,
    pub direction: OpDirection,
}

impl RegionOpcode {
    pub const fn read(name: &'static str, code: u8) -> Self {
        Self {
            name,
            code,
            direction: OpDirection::Read,
        }
    }

    pub const fn write(name: &'static str, code: u8) -> Self {
        Self {
            name,
            code,
            direction: OpDirection::Write,
        }
    }
}

/// O que uma família expõe numa região.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionSpec {
    pub kind: RegionKind,
    pub status: RegionStatus,
    /// Tamanho máximo do blob capturado, quando suportada.
    ///
    /// Numa região de tamanho **medido** (`measured_page` com valor) este é o
    /// teto do plano — o tamanho real é o que a medição devolveu e fica
    /// registrado nos bytes do arquivo.
    pub len: usize,
    pub opcodes: Vec<RegionOpcode>,
    /// Página da medição, quando o protocolo não declara o tamanho do bloco.
    ///
    /// `None` é a região de tamanho fixo (o `len` acima é o contrato). `Some(n)`
    /// é a região **medida**: o backend lê páginas de `n` bytes até o fim do
    /// bloco e o blob é a concatenação crua dessas páginas, com o tamanho que a
    /// placa devolveu. Duas consequências, as duas de propósito:
    ///
    /// * a região é **opcional no arquivo** — uma placa que não responde à
    ///   medição simplesmente não tem a região no backup, em vez de ter um blob
    ///   inventado de zeros;
    /// * o restore aceita a região só quando a placa a declara suportada; sem
    ///   isso ela é pulada.
    pub measured_page: Option<usize>,
}

impl RegionSpec {
    pub fn supported(kind: RegionKind, len: usize, opcodes: Vec<RegionOpcode>) -> Self {
        Self {
            kind,
            status: RegionStatus::Supported,
            len,
            opcodes,
            measured_page: None,
        }
    }

    /// Região cujo tamanho é medido na captura, em páginas de `page_bytes`.
    ///
    /// `max_len` é o teto plano do bloco (quantas páginas o protocolo declara ×
    /// o tamanho de cada uma); o blob pode vir menor e nunca maior.
    pub fn measured(
        kind: RegionKind,
        max_len: usize,
        page_bytes: usize,
        opcodes: Vec<RegionOpcode>,
    ) -> Self {
        Self {
            kind,
            status: RegionStatus::Supported,
            len: max_len,
            opcodes,
            measured_page: Some(page_bytes),
        }
    }

    pub fn unsupported(kind: RegionKind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            status: RegionStatus::Unsupported {
                reason: reason.into(),
            },
            len: 0,
            opcodes: Vec::new(),
            measured_page: None,
        }
    }

    /// Região que a família não expõe **e** cujo tamanho só existiria por
    /// medição.
    ///
    /// A ausência no arquivo é o registro: sem opcode de leitura não há blob
    /// nem tamanho a declarar, e uma entrada "não suportada" de zero bytes
    /// fingiria uma região de tamanho fixo que a placa não tem. A matriz de
    /// regiões continua mostrando o motivo.
    pub fn unsupported_measured(
        kind: RegionKind,
        page_bytes: usize,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            status: RegionStatus::Unsupported {
                reason: reason.into(),
            },
            len: 0,
            opcodes: Vec::new(),
            measured_page: Some(page_bytes),
        }
    }

    pub fn is_supported(&self) -> bool {
        self.status.is_supported()
    }

    /// Região de tamanho medido (opcional no arquivo).
    pub fn is_measured(&self) -> bool {
        self.measured_page.is_some()
    }

    /// Se um blob deste tamanho é aceito para a região.
    ///
    /// Fixa: exatamente `len`. Medida: não vazio, múltiplo da página e dentro
    /// do teto — nunca um blob cortado no meio de uma página.
    pub fn accepts_len(&self, len: usize) -> bool {
        match self.measured_page {
            None => len == self.len,
            Some(page) => len > 0 && len <= self.len && page > 0 && len % page == 0,
        }
    }

    /// Primeiro opcode de escrita, se a região for gravável.
    pub fn write_opcode(&self) -> Option<u8> {
        self.opcodes
            .iter()
            .find(|op| op.direction == OpDirection::Write)
            .map(|op| op.code)
    }
}

/// Quem descreve as regiões de uma família.
pub trait RegionProvider {
    fn family(&self) -> BoardFamily;

    /// Regiões na ordem canônica de captura e restauração.
    fn regions(&self) -> Vec<RegionSpec>;

    fn expected_len(&self, kind: RegionKind) -> Option<usize> {
        self.regions()
            .into_iter()
            .find(|spec| spec.kind == kind && spec.is_supported())
            .map(|spec| spec.len)
    }
}

macro_rules! provider {
    ($name:ident, $family:expr) => {
        /// Provedor de regiões desta família.
        #[derive(Copy, Clone, Debug, Default)]
        pub struct $name;

        impl RegionProvider for $name {
            fn family(&self) -> BoardFamily {
                $family
            }

            fn regions(&self) -> Vec<RegionSpec> {
                specs_for($family)
            }
        }
    };
}

provider!(RoyuanYc500Regions, BoardFamily::RoyuanYc500);
provider!(RoyuanGen2Regions, BoardFamily::RoyuanGen2);
provider!(ViaRegions, BoardFamily::Via);
provider!(RuilianweiRegions, BoardFamily::Ruilianwei);

/// Provedor da família pedida (o chamador não precisa conhecer os tipos).
pub fn provider(family: BoardFamily) -> Box<dyn RegionProvider + Send> {
    match family {
        BoardFamily::RoyuanYc500 => Box::new(RoyuanYc500Regions),
        BoardFamily::RoyuanGen2 => Box::new(RoyuanGen2Regions),
        BoardFamily::Via => Box::new(ViaRegions),
        BoardFamily::Ruilianwei => Box::new(RuilianweiRegions),
    }
}

/// Provedor pela barra, para `Box<dyn RegionProvider>`.
impl RegionProvider for Box<dyn RegionProvider + Send> {
    fn family(&self) -> BoardFamily {
        (**self).family()
    }

    fn regions(&self) -> Vec<RegionSpec> {
        (**self).regions()
    }

    fn expected_len(&self, kind: RegionKind) -> Option<usize> {
        (**self).expected_len(kind)
    }
}

// ------------------------------------------------------------------ tamanhos

/// Perfis endereçados pelo protocolo ROYUAN (yc500, byte 1 do frame, 0..=7).
///
/// No gen2 a placa tem [`GEN2_PROFILES`]; este número é o teto da tabela, não a
/// contagem de todas as famílias. Quem precisa da contagem real usa
/// [`royuan_profiles`].
pub const ROYUAN_PROFILES: usize = 8;
/// Perfis que a HE65 V2 (gen2) declara: `layer: 4` no registro do modelo.
pub const GEN2_PROFILES: usize = 4;
/// Páginas de uma camada no yc500 (escrita em bloco).
pub const YC500_PAGES: usize = 9;
/// Páginas de escrita de uma camada no gen2 (56 bytes cada, a última com 8).
pub const GEN2_PAGES: usize = 10;
/// Páginas de **leitura** de uma camada no gen2: oito reports inteiros de 64
/// bytes (`8a perfil ff página`, `_getKeyMatrix` com `n < 8`), 8 × 64 = 512.
pub const GEN2_READ_PAGES: usize = royuan_codec::keymap::GEN2_READ_PAGES as usize;
/// Bytes por report inteiro na leitura gen2.
pub const GEN2_READ_PAGE_BYTES: usize = royuan_codec::REPORT_LEN;
/// Camadas do keymap gen2 que este crate captura e grava.
///
/// A camada Fn fica de fora: `GET_FN` (0x90) devolve eco na HE65 V2 e deixa a
/// placa surda, então não há como lê-la. Capturar zeros e chamá-los de estado
/// faria todo slot Fn parecer alterado; a camada é declarada fora do keymap
/// gen2 em vez de inventada.
pub const GEN2_KEYMAP_LAYERS: usize = 1;
/// Bytes por página ROYUAN (payload de escrita em bloco).
pub const ROYUAN_PAGE_BYTES: usize = 56;
/// Keymap ROYUAN: perfis × 2 camadas × páginas × 56.
pub const ROYUAN_KEYMAP_YC500: usize = ROYUAN_PROFILES * 2 * YC500_PAGES * ROYUAN_PAGE_BYTES;
/// Keymap gen2: 4 perfis × 1 camada (base) × 512 bytes.
///
/// A camada tem 512 bytes tanto na leitura (8 × 64) quanto na escrita
/// (9 × 56 + 8); o blob segue a ordem perfil → camada → slot.
pub const ROYUAN_KEYMAP_GEN2: usize =
    GEN2_PROFILES * GEN2_KEYMAP_LAYERS * royuan_codec::keymap::LAYER_BYTES;

/// Perfis que a família endereça de fato.
pub fn royuan_profiles(family: royuan_codec::Family) -> usize {
    match family {
        royuan_codec::Family::Yc500 => ROYUAN_PROFILES,
        royuan_codec::Family::Gen2 => GEN2_PROFILES,
    }
}

/// Camadas capturadas e gravadas por família (gen2 só a base).
pub fn royuan_layers(family: royuan_codec::Family) -> usize {
    match family {
        royuan_codec::Family::Yc500 => 2,
        royuan_codec::Family::Gen2 => GEN2_KEYMAP_LAYERS,
    }
}

/// Bytes de uma camada: 504 no yc500 (9 × 56), 512 no gen2.
pub fn royuan_layer_bytes(family: royuan_codec::Family) -> usize {
    match family {
        royuan_codec::Family::Yc500 => YC500_PAGES * ROYUAN_PAGE_BYTES,
        royuan_codec::Family::Gen2 => royuan_codec::keymap::LAYER_BYTES,
    }
}

/// Tamanho do blob de keymap de uma família (perfil → camada → slot).
pub fn royuan_keymap_bytes(family: royuan_codec::Family) -> usize {
    royuan_profiles(family) * royuan_layers(family) * royuan_layer_bytes(family)
}

/// `LEDPARAM` comparável.
pub const ROYUAN_LIGHTING: usize = 7;
/// Blob de macros ROYUAN (50 slots de 256 bytes).
pub const ROYUAN_MACROS: usize = MACRO_SLOTS as usize * MACRO_BYTES;
/// Bloco de opções ROYUAN (option, debounce, sleep, OS, reserva).
pub const ROYUAN_SETTINGS: usize = 8;
/// Bloco de cor por tecla ROYUAN: a camada custom, 126 teclas × 3 bytes (r, g,
/// b) = 378 bytes, escrita em 7 páginas de 56 pela `SAVE_CUSTOM_LAYER` (0x0C) e
/// lida pela `LOAD_CUSTOM_LAYER` (0x8C) — `bundle.pretty.js:38789-38858` e
/// `38554`.
pub const ROYUAN_PER_KEY: usize = royuan_codec::per_key::LAYER_BYTES;

/// Bytes de uma página do bloco magnético na **leitura**: o `0xE5` devolve o
/// report inteiro e o fornecedor concatena os 64 bytes como vieram
/// (`_getMulitMagnetismCMD`, `base_1ce4de03.pretty.js:831-841`).
pub const MAGNETIC_PAGE_BYTES: usize = royuan_codec::REPORT_LEN;

/// Sub-índice e contagem de páginas do bloco magnético, na ordem em que o
/// fornecedor o lê (`getMultiMagnetismInfo`, `850-868`).
///
/// É a tabela do próprio protocolo, não um palpite: `sub 7` (modo por tecla,
/// 2 páginas), `0`/`1` (curso mínimo/máximo, 4 cada), `2`/`3` (pressão de fire
/// down/up), `4` (curso DKS), `10` (tempos DKS, 8 páginas), `5` (tempo MT),
/// `9` (posição de snap), `252` (tipo de eixo) e `251` (zona morta do topo).
/// Cada página é um report de 64 bytes, logo o bloco tem 38 páginas.
pub const MAGNETIC_SUBS: [(u8, u8); 11] = royuan_codec::read::MAGNETISM_SUBS;

const fn magnetic_page_count() -> usize {
    let mut total = 0usize;
    let mut index = 0usize;
    while index < MAGNETIC_SUBS.len() {
        total += MAGNETIC_SUBS[index].1 as usize;
        index += 1;
    }
    total
}

/// Páginas do bloco magnético (38 na tabela do protocolo).
pub const MAGNETIC_PAGES: usize = magnetic_page_count();

/// Tamanho máximo do bloco magnético: 38 páginas × 64 = 2432 bytes.
///
/// O tamanho real é o **medido** na captura (a soma das páginas que a placa
/// respondeu) e fica registrado no próprio arquivo, nos bytes da região; este
/// número é o teto do plano, não uma promessa sobre a placa.
pub const ROYUAN_MAGNETIC: usize = MAGNETIC_PAGES * MAGNETIC_PAGE_BYTES;

/// Por que uma placa ROYUAN fica sem a região por tecla mesmo tendo o comando:
/// sem o mapa tecla→LED do modelo não há como endereçar uma tecla.
pub const PER_KEY_NO_LAYOUT: &str = "o registro do modelo não traz o mapa tecla→LED (contagem de LEDs e índices), então não há cor por tecla endereçável";
/// Identidade: VID + PID + dois bytes de firmware/reserva.
pub const IDENTITY_BYTES: usize = 8;

/// Camadas do keymap VIA usado como referência de placa.
pub const VIA_LAYERS: u8 = 4;
/// Linhas da matriz VIA.
pub const VIA_ROWS: u8 = 6;
/// Colunas da matriz VIA.
pub const VIA_COLS: u8 = 17;
/// Keymap VIA: camadas × linhas × colunas × 2 bytes.
pub const VIA_KEYMAP: usize = VIA_LAYERS as usize * VIA_ROWS as usize * VIA_COLS as usize * 2;
/// Valores de luz VIA (brilho, efeito, velocidade).
pub const VIA_LIGHTING: usize = 3;
/// Buffer de macro VIA de referência.
pub const VIA_MACROS: usize = 512;
/// Opções de layout VIA.
pub const VIA_SETTINGS: usize = 4;

/// Camadas RLW (default, Fn).
pub const RLW_LAYERS: usize = 2;
/// Bytes de uma camada RLW.
pub const RLW_LAYER_BYTES: usize = ruilianwei_codec::keymap::LAYER_BYTES;
/// Keymap RLW completo.
pub const RLW_KEYMAP: usize = RLW_LAYERS * RLW_LAYER_BYTES;
/// Efeito principal + lateral (13 bytes cada) + número da camada custom.
pub const RLW_LIGHTING: usize = 2 * ruilianwei_codec::lighting::EFFECT_PAYLOAD_LEN + 1;
/// Macros RLW: 10 slots de 256.
pub const RLW_MACROS: usize =
    ruilianwei_codec::macro_slot::MAX_SLOTS as usize * ruilianwei_codec::macro_slot::SLOT_LEN;
/// Camada de cor por tecla RLW.
pub const RLW_PER_KEY: usize = ruilianwei_codec::lighting::CUSTOM_BYTES;
/// Bloco de opções RLW (até o byte 18 do pacote 0x14).
pub const RLW_SETTINGS: usize = 24;

fn via_opcode(id: via_codec::CommandId) -> u8 {
    id.as_u8()
}

fn rlw_opcode(command: ruilianwei_codec::frame::Command) -> u8 {
    command as u8
}

/// Região de cor por tecla de uma família ROYUAN.
///
/// O que é capturado é a camada custom crua: 126 teclas × 3 bytes = 378 bytes,
/// exatamente o buffer que `saveCustomLayer` monta (`bundle.pretty.js:38803`
/// percorre as 126 teclas, `38816` corta em páginas de 56). A posição de cada
/// tecla é o próprio índice (`3k`), então a cópia é byte a byte mesmo sem o mapa
/// tecla→LED do modelo — é por isso que a região existe para as duas famílias.
///
/// * `LOAD_CUSTOM_LAYER` (0x8C) — lê as 7 páginas, é o que a captura usa;
/// * `SAVE_CUSTOM_LAYER` (0x0C) — devolve as 7 páginas na mesma ordem.
///
/// Forma do cabeçalho: v1 `[op, layer, 0xFF, page, 56, last, 0, ck]`, v2
/// `[op, layer, 0x80, 1, page, 0, 0, ck]`, checksum `0xFF - sum(0..=6)` no byte
/// 7 (`38554`, `38821-38823`, `38522-38530`).
fn royuan_per_key_spec(family: royuan_codec::Family) -> RegionSpec {
    RegionSpec::supported(
        RegionKind::PerKeyLighting,
        ROYUAN_PER_KEY,
        vec![
            RegionOpcode::read("LOAD_CUSTOM_LAYER", family.custom_layer_get()),
            RegionOpcode::write("SAVE_CUSTOM_LAYER", family.custom_layer_set()),
        ],
    )
}

/// Região magnética de uma família ROYUAN.
///
/// O bloco é o do **gen2**: `GET_MULTI_MAGNETISM` (0xE5) por `[sub, 1, página]`
/// e a escrita `SET_MULTI_MAGNETISM` (0x65), os opcodes que o fornecedor usa em
/// `_getMulitMagnetismCMD`/`setMultiMagnetismInfo` (`base_1ce4de03.pretty.js`,
/// `831-841` e `1025-1040`). Nada é interpretado: o blob é a concatenação crua
/// das páginas de 64 bytes, na ordem sub → página, e o restore devolve os
/// mesmos bytes.
///
/// O tamanho **não é chutado**: vem da tabela de páginas do protocolo
/// ([`MAGNETIC_SUBS`], 38 páginas × 64 = 2432 no teto) e é **medido** na
/// captura — a região guarda o que a placa devolveu. Placa que não responde à
/// medição não ganha um bloco de zeros: a região fica ausente do arquivo.
///
/// O yc500 fica sem a região: nesta crate só o caminho gen2 tem a leitura
/// medida, e inventar a do yc500 a partir da tabela de escrita seria chute.
fn royuan_magnetic_spec(family: royuan_codec::Family) -> RegionSpec {
    match family {
        royuan_codec::Family::Gen2 => RegionSpec::measured(
            RegionKind::Magnetic,
            ROYUAN_MAGNETIC,
            MAGNETIC_PAGE_BYTES,
            vec![
                RegionOpcode::read("GET_MULTI_MAGNETISM", 0xE5),
                RegionOpcode::write("SET_MULTI_MAGNETISM", 0x65),
            ],
        ),
        royuan_codec::Family::Yc500 => RegionSpec::unsupported_measured(
            RegionKind::Magnetic,
            MAGNETIC_PAGE_BYTES,
            "o bloco magnético medido nesta crate é o do gen2 (0xE5/0x65, sub × página); \
             o yc500 não tem leitura medida do bloco, então não é capturado nem inventado",
        ),
    }
}

/// A região por tecla **quando o layout do modelo é conhecido**.
///
/// Escrita endereçada por tecla precisa do mapa tecla→LED; sem ele a região fica
/// [`RegionStatus::Unsupported`] com o motivo, nunca com um mapa inventado.
pub fn royuan_per_key_spec_for_layout(
    family: BoardFamily,
    layout: Option<&royuan_codec::Layout>,
) -> RegionSpec {
    let royuan = match family.royuan() {
        Some(royuan) => royuan,
        None => {
            return RegionSpec::unsupported(RegionKind::PerKeyLighting, "a família não fala ROYUAN")
        }
    };
    match layout {
        Some(layout) if layout.key_count() > 0 => royuan_per_key_spec(royuan),
        _ => RegionSpec::unsupported(RegionKind::PerKeyLighting, PER_KEY_NO_LAYOUT),
    }
}

/// Especificação de regiões de cada família, na ordem canônica.
pub fn specs_for(family: BoardFamily) -> Vec<RegionSpec> {
    match family {
        BoardFamily::RoyuanYc500 => {
            use royuan_codec::Family;
            let f = Family::Yc500;
            vec![
                RegionSpec::supported(
                    RegionKind::Identity,
                    IDENTITY_BYTES,
                    vec![RegionOpcode::read("IDENTIFY", f.identify())],
                ),
                RegionSpec::supported(
                    RegionKind::KeymapLayers,
                    ROYUAN_KEYMAP_YC500,
                    vec![
                        RegionOpcode::read("GET_KEYMATRIX", f.keymap_get()),
                        RegionOpcode::read("GET_FN", f.fn_get()),
                        RegionOpcode::write("SET_KEYMATRIX", f.keymap_set()),
                        RegionOpcode::write("SET_FN", f.fn_set()),
                        RegionOpcode::write(
                            "SET_KEYMATRIX (slot único)",
                            f.single_slot_set(false).unwrap_or(0x13),
                        ),
                        RegionOpcode::write(
                            "SET_FN (slot único)",
                            f.single_slot_set(true).unwrap_or(0x15),
                        ),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::Lighting,
                    ROYUAN_LIGHTING,
                    vec![
                        RegionOpcode::read("GET_LEDPARAM", f.ledparam_get()),
                        RegionOpcode::write("SET_LEDPARAM", f.ledparam_set()),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::Macros,
                    ROYUAN_MACROS,
                    vec![
                        RegionOpcode::read("GET_MACRO", f.macro_get()),
                        RegionOpcode::write("SET_MACRO", f.macro_set()),
                    ],
                ),
                royuan_per_key_spec(f),
                RegionSpec::supported(
                    RegionKind::Settings,
                    ROYUAN_SETTINGS,
                    vec![
                        RegionOpcode::read("GET_KBOPTION", f.options_get()),
                        RegionOpcode::write("SET_KBOPTION", f.options_set()),
                        RegionOpcode::read("GET_DEBOUNCE", f.debounce_get()),
                        RegionOpcode::write("SET_DEBOUNCE", f.debounce_set()),
                        RegionOpcode::read("GET_SLEEPTIME", f.sleep_get()),
                        RegionOpcode::write("SET_SLEEPTIME", f.sleep_set()),
                    ],
                ),
                royuan_magnetic_spec(f),
            ]
        }
        BoardFamily::RoyuanGen2 => {
            use royuan_codec::Family;
            let f = Family::Gen2;
            vec![
                RegionSpec::supported(
                    RegionKind::Identity,
                    IDENTITY_BYTES,
                    vec![RegionOpcode::read("IDENTIFY", f.identify())],
                ),
                RegionSpec::supported(
                    RegionKind::KeymapLayers,
                    ROYUAN_KEYMAP_GEN2,
                    // 4 perfis, camada base, 512 bytes por camada. GET_FN/SET_FN
                    // (0x90/0x10) ficam de fora: o 0x90 voltou eco na HE65 V2 e
                    // deixa a placa surda, então a camada Fn não é capturada
                    // nem gravada — região que a família não lê é declarada
                    // fora, nunca preenchida de zeros (ver GEN2_KEYMAP_LAYERS).
                    vec![
                        RegionOpcode::read("GET_KEYMATRIX", f.keymap_get()),
                        RegionOpcode::write("SET_KEYMATRIX", f.keymap_set()),
                        RegionOpcode::write("SET_KEYMATRIX (slot único)", f.keymap_set()),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::Lighting,
                    ROYUAN_LIGHTING,
                    vec![
                        RegionOpcode::read("GET_LEDPARAM", f.ledparam_get()),
                        RegionOpcode::write("SET_LEDPARAM", f.ledparam_set()),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::Macros,
                    ROYUAN_MACROS,
                    vec![
                        RegionOpcode::read("GET_MACRO", f.macro_get()),
                        RegionOpcode::write("SET_MACRO", f.macro_set()),
                    ],
                ),
                royuan_per_key_spec(f),
                RegionSpec::supported(
                    RegionKind::Settings,
                    ROYUAN_SETTINGS,
                    vec![
                        RegionOpcode::read("GET_KBOPTION", f.options_get()),
                        RegionOpcode::write("SET_KBOPTION", f.options_set()),
                        RegionOpcode::read("GET_DEBOUNCE", f.debounce_get()),
                        RegionOpcode::write("SET_DEBOUNCE", f.debounce_set()),
                        RegionOpcode::read("GET_SLEEPTIME", f.sleep_get()),
                        RegionOpcode::write("SET_SLEEPTIME", f.sleep_set()),
                    ],
                ),
                royuan_magnetic_spec(f),
            ]
        }
        BoardFamily::Via => {
            use via_codec::CommandId;
            vec![
                RegionSpec::supported(
                    RegionKind::Identity,
                    IDENTITY_BYTES,
                    vec![RegionOpcode::read(
                        "GET_PROTOCOL_VERSION",
                        via_opcode(CommandId::GetProtocolVersion),
                    )],
                ),
                RegionSpec::supported(
                    RegionKind::KeymapLayers,
                    VIA_KEYMAP,
                    vec![
                        RegionOpcode::read(
                            "DYNAMIC_KEYMAP_GET_BUFFER",
                            via_opcode(CommandId::GetBuffer),
                        ),
                        RegionOpcode::write(
                            "DYNAMIC_KEYMAP_SET_BUFFER",
                            via_opcode(CommandId::SetBuffer),
                        ),
                        RegionOpcode::read(
                            "GET_LAYER_COUNT",
                            via_opcode(CommandId::GetLayerCount),
                        ),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::Lighting,
                    VIA_LIGHTING,
                    vec![
                        RegionOpcode::read("CUSTOM_GET (RGB_MATRIX)", via_opcode(CommandId::CustomGet)),
                        RegionOpcode::write(
                            "CUSTOM_SET (RGB_MATRIX)",
                            via_opcode(CommandId::CustomSet),
                        ),
                        RegionOpcode::write(
                            "CUSTOM_SAVE (RGB_MATRIX)",
                            via_opcode(CommandId::CustomSave),
                        ),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::Macros,
                    VIA_MACROS,
                    vec![
                        RegionOpcode::read(
                            "MACRO_GET_BUFFER",
                            via_opcode(CommandId::MacroGetBuffer),
                        ),
                        RegionOpcode::write(
                            "MACRO_SET_BUFFER",
                            via_opcode(CommandId::MacroSetBuffer),
                        ),
                        RegionOpcode::read(
                            "MACRO_GET_BUFFER_SIZE",
                            via_opcode(CommandId::MacroGetBufferSize),
                        ),
                    ],
                ),
                RegionSpec::unsupported(
                    RegionKind::PerKeyLighting,
                    "o VIA bruto não tem comando de cor por tecla; a luz é por canal (CUSTOM_GET/SET), capturada em lighting",
                ),
                RegionSpec::supported(
                    RegionKind::Settings,
                    VIA_SETTINGS,
                    vec![
                        RegionOpcode::read(
                            "GET_KEYBOARD_VALUE (LAYOUT_OPTIONS)",
                            via_opcode(CommandId::GetKeyboardValue),
                        ),
                        RegionOpcode::write(
                            "SET_KEYBOARD_VALUE (LAYOUT_OPTIONS)",
                            via_opcode(CommandId::SetKeyboardValue),
                        ),
                    ],
                ),
                RegionSpec::unsupported_measured(
                    RegionKind::Magnetic,
                    MAGNETIC_PAGE_BYTES,
                    "o VIA bruto não tem bloco magnético: o ponto de acionamento é QMK por tecla, não uma leitura de página ROYUAN",
                ),
            ]
        }
        BoardFamily::Ruilianwei => {
            use ruilianwei_codec::frame::Command;
            vec![
                RegionSpec::supported(
                    RegionKind::Identity,
                    IDENTITY_BYTES,
                    vec![RegionOpcode::read(
                        "initProduct/initSupport (0x01)",
                        0x01,
                    )],
                ),
                RegionSpec::supported(
                    RegionKind::KeymapLayers,
                    RLW_KEYMAP,
                    vec![
                        RegionOpcode::read(
                            "getLayoutKey (0x18, 0x80|camada)",
                            rlw_opcode(Command::Keymap),
                        ),
                        RegionOpcode::write(
                            "setKeyMapping/setFnKeyMapping (0x18, camada)",
                            rlw_opcode(Command::Keymap),
                        ),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::Lighting,
                    RLW_LIGHTING,
                    vec![
                        RegionOpcode::read(
                            "getLightingConfig (0x07/0x08)",
                            rlw_opcode(Command::LightingEffect),
                        ),
                        RegionOpcode::write(
                            "setLightingConfig (0x07/0x08)",
                            rlw_opcode(Command::LightingEffect),
                        ),
                        RegionOpcode::read(
                            "getLightingList (0x0A/0x02)",
                            rlw_opcode(Command::LightingList),
                        ),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::Macros,
                    RLW_MACROS,
                    vec![
                        RegionOpcode::read("rlw_macro_read_* (0x19, 0x80|slot)", rlw_opcode(Command::Macro)),
                        RegionOpcode::write("rlw_macro_write_* (0x19, slot)", rlw_opcode(Command::Macro)),
                        RegionOpcode::write(
                            "rlw_macro_delete_* (0x19, sub 3)",
                            rlw_opcode(Command::Macro),
                        ),
                    ],
                ),
                RegionSpec::supported(
                    RegionKind::PerKeyLighting,
                    RLW_PER_KEY,
                    vec![
                        RegionOpcode::read(
                            "getCustomLightValue (0x09, 0x80|índice)",
                            rlw_opcode(Command::CustomLighting),
                        ),
                        RegionOpcode::write(
                            "setCustomLighting (0x09, índice)",
                            rlw_opcode(Command::CustomLighting),
                        ),
                        RegionOpcode::read(
                            "getCustomNumber (0x09, sub 32)",
                            rlw_opcode(Command::CustomLighting),
                        ),
                    ],
                ),
                RegionSpec::unsupported(
                    RegionKind::Settings,
                    "a 睿联威 documenta o comando 0x14 só para escrita (Win Lock/reset); sem leitura não há como capturar e reverter o bloco",
                ),
                RegionSpec::unsupported_measured(
                    RegionKind::Magnetic,
                    MAGNETIC_PAGE_BYTES,
                    "a 睿联威 não expõe bloco magnético no protocolo desta crate (sem GET de página de acionamento); a região não é capturada nem inventada",
                ),
            ]
        }
    }
}

/// Matriz região × família, em texto: `S` suportada, `U` não suportada, com a
/// lista de motivos ao final.
pub fn region_matrix() -> String {
    let mut out = String::new();
    out.push_str("região            yc500  gen2   via    ruilianwei\n");
    for kind in REGIONS {
        out.push_str(&format!("{:<17}", kind.name()));
        for family in FAMILIES {
            let spec = specs_for(family)
                .into_iter()
                .find(|spec| spec.kind == kind)
                .expect("toda família lista as sete regiões");
            out.push_str(&format!(
                "{:<7}",
                if spec.is_supported() { "S" } else { "U" }
            ));
        }
        out.push('\n');
    }
    out.push_str("\nmotivos das não suportadas:\n");
    for family in FAMILIES {
        for spec in specs_for(family) {
            if let RegionStatus::Unsupported { reason } = &spec.status {
                out.push_str(&format!(
                    "  {}/{}: {}\n",
                    family.name(),
                    spec.kind.name(),
                    reason
                ));
            }
        }
    }
    out
}

// ------------------------------------------------------------------- backend

/// O que o dispositivo sabe fazer com uma região, sem HID.
pub trait RegionBackend {
    fn family(&self) -> BoardFamily;

    /// Lê os bytes de uma região. Região não suportada devolve erro, nunca
    /// bytes vazios (vazio é um estado válido).
    fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, OpError>;

    /// Grava os bytes de uma região.
    fn write_region(&mut self, kind: RegionKind, bytes: &[u8]) -> Result<(), OpError>;

    /// Se **esta placa** expõe a região.
    ///
    /// O provedor descreve a família; o backend descreve a placa. Uma região
    /// que a família declara e a placa não tem (o bloco magnético de um gen2
    /// sem eixo magnético, por exemplo) não é lida, não é escrita e não entra
    /// como sucesso: entra como não suportada, com o motivo, e no restore é
    /// pulada. O padrão é `true` — só quem sabe de uma exceção sobrescreve.
    fn supports_region(&self, kind: RegionKind) -> bool {
        let _ = kind;
        true
    }

    /// Imagem de desfazer usada pelo restore quando a conferência divergir.
    ///
    /// O padrão relê a região inteira **antes** da escrita, que é o que dá o
    /// rollback byte a byte. Backends em que essa leitura imediatamente antes
    /// do primeiro `SET` derruba o control endpoint (ROYUAN gen2) devolvem uma
    /// imagem segura — o próprio alvo — e a região passa a ser conferida só
    /// depois da escrita.
    fn undo_image(&mut self, kind: RegionKind, target: &[u8]) -> Result<Vec<u8>, OpError> {
        let _ = target;
        self.read_region(kind)
    }

    /// Avisa que a região vai ser **reproduzida a partir do arquivo**, não
    /// ajustada contra o estado atual.
    ///
    /// Backends com cache de leitura o descartam aqui: um restore completo não
    /// pode pular bytes que o cache acha iguais, porque o que vale é o arquivo.
    /// O `apply` pontual (uma região) não chama este gancho e continua usando o
    /// diff de uma leitura recente.
    fn begin_replay(&mut self, kind: RegionKind) {
        let _ = kind;
    }

    /// Quantas escritas chegaram ao fio (para o teste de "nada foi escrito").
    fn writes(&self) -> usize {
        0
    }
}

// -------------------------------------------------------------------- backup

/// Identidade gravada no cabeçalho do backup por região.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionIdentity {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
}

impl RegionIdentity {
    pub fn new(vendor_id: u16, product_id: u16, model: impl Into<String>) -> Self {
        Self {
            vendor_id,
            product_id,
            model: model.into(),
        }
    }

    pub fn same_model(&self, other: &Self) -> bool {
        self.vendor_id == other.vendor_id && self.product_id == other.product_id
    }
}

/// Uma região como foi lida (ou marcada como não suportada).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionDump {
    pub kind: RegionKind,
    pub status: RegionStatus,
    pub bytes: Vec<u8>,
}

/// Backup completo por região.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionBackup {
    pub schema: u32,
    pub family: BoardFamily,
    pub scope: String,
    pub identity: RegionIdentity,
    pub note: String,
    pub regions: Vec<RegionDump>,
}

impl RegionBackup {
    /// Captura todas as regiões do provedor, na ordem canônica, sem abortar por
    /// uma região que não responde.
    ///
    /// Uma região de tamanho fixo que falha é gravada como não suportada, com o
    /// motivo da falha; uma região de tamanho **medido** que falha fica
    /// simplesmente ausente do arquivo (não há blob inventado nem motivo para
    /// inventar). O backend não é tocado por escrita em nenhum momento.
    ///
    /// Serve para o primeiro contato com uma placa real: o backup fica
    /// explicitamente incompleto (e escrever numa região que ele não capturou
    /// continua recusado), mas o que a placa expõe fica registrado.
    pub fn capture_tolerant<B: RegionBackend + ?Sized>(
        backend: &mut B,
        provider: &dyn RegionProvider,
        identity: RegionIdentity,
        note: &str,
    ) -> Result<Self, OpError> {
        if backend.family() != provider.family() {
            return Err(OpError::RegionSetMismatch {
                backup: provider.family().name().to_string(),
                board: backend.family().name().to_string(),
                detail: "o backend fala outra família que o provedor de regiões".to_string(),
            });
        }
        let mut regions = Vec::new();
        for spec in provider.regions() {
            match &spec.status {
                // Região medida que a família não expõe fica ausente do
                // arquivo: sem blob e sem tamanho a declarar, a entrada seria
                // uma região de zero bytes que a placa não tem.
                RegionStatus::Unsupported { .. } if spec.is_measured() => {}
                RegionStatus::Unsupported { reason } => regions.push(RegionDump {
                    kind: spec.kind,
                    status: RegionStatus::Unsupported {
                        reason: reason.clone(),
                    },
                    bytes: Vec::new(),
                }),
                RegionStatus::Supported if !backend.supports_region(spec.kind) => {
                    if !spec.is_measured() {
                        regions.push(RegionDump {
                            kind: spec.kind,
                            status: RegionStatus::Unsupported {
                                reason: "a placa não expõe esta região (backend)".to_string(),
                            },
                            bytes: Vec::new(),
                        });
                    }
                }
                RegionStatus::Supported => match backend.read_region(spec.kind) {
                    Ok(bytes) if spec.accepts_len(bytes.len()) => regions.push(RegionDump {
                        kind: spec.kind,
                        status: RegionStatus::Supported,
                        bytes,
                    }),
                    // Medição que não fechou uma sequência de páginas inteiras:
                    // não é blob, é leitura truncada. A região fica ausente.
                    Ok(_) if spec.is_measured() => {}
                    Ok(bytes) => regions.push(RegionDump {
                        kind: spec.kind,
                        status: RegionStatus::Unsupported {
                            reason: format!(
                                "leitura curta nesta placa: {} bytes, esperado {}",
                                bytes.len(),
                                spec.len
                            ),
                        },
                        bytes: Vec::new(),
                    }),
                    Err(_) if spec.is_measured() => {}
                    Err(error) => regions.push(RegionDump {
                        kind: spec.kind,
                        status: RegionStatus::Unsupported {
                            reason: format!("leitura falhou nesta placa: {error}"),
                        },
                        bytes: Vec::new(),
                    }),
                },
            }
        }
        Ok(Self {
            schema: REGION_SCHEMA,
            family: provider.family(),
            scope: provider.family().scope().to_string(),
            identity,
            note: note.to_string(),
            regions,
        })
    }

    /// Captura todas as regiões do provedor, na ordem canônica.
    ///
    /// Uma leitura curta ou falha de uma região de tamanho fixo aborta a
    /// captura inteira. O backend não é tocado por escrita em nenhum momento —
    /// capturar nunca muda a placa.
    ///
    /// A região de tamanho **medido** (`RegionSpec::measured_page`) é a
    /// exceção, e só ela: o tamanho dela é o que a medição devolveu, então uma
    /// placa que não responde à medição não tem o bloco — a região fica ausente
    /// do arquivo, em vez de virar zeros ou derrubar o backup das outras
    /// regiões. É o que mantém uma placa sem eixo magnético capturável e o que
    /// impede um bloco inventado de ser restaurado por cima do estado real.
    pub fn capture<B: RegionBackend + ?Sized>(
        backend: &mut B,
        provider: &dyn RegionProvider,
        identity: RegionIdentity,
        note: &str,
    ) -> Result<Self, OpError> {
        if backend.family() != provider.family() {
            return Err(OpError::RegionSetMismatch {
                backup: provider.family().name().to_string(),
                board: backend.family().name().to_string(),
                detail: "o backend fala outra família que o provedor de regiões".to_string(),
            });
        }
        let mut regions = Vec::new();
        for spec in provider.regions() {
            match &spec.status {
                // Região medida que a família não expõe fica ausente do
                // arquivo: sem blob e sem tamanho a declarar, a entrada seria
                // uma região de zero bytes que a placa não tem.
                RegionStatus::Unsupported { .. } if spec.is_measured() => {}
                RegionStatus::Unsupported { reason } => regions.push(RegionDump {
                    kind: spec.kind,
                    status: RegionStatus::Unsupported {
                        reason: reason.clone(),
                    },
                    bytes: Vec::new(),
                }),
                RegionStatus::Supported if !backend.supports_region(spec.kind) => {
                    if spec.is_measured() {
                        continue;
                    }
                    regions.push(RegionDump {
                        kind: spec.kind,
                        status: RegionStatus::Unsupported {
                            reason: "a placa não expõe esta região (backend)".to_string(),
                        },
                        bytes: Vec::new(),
                    });
                }
                RegionStatus::Supported => {
                    let bytes = match backend.read_region(spec.kind) {
                        Ok(bytes) => bytes,
                        Err(_) if spec.is_measured() => continue,
                        Err(e) => {
                            return Err(OpError::ReadFailed {
                                region: spec.kind.name().to_string(),
                                reason: e.to_string(),
                            })
                        }
                    };
                    if !spec.accepts_len(bytes.len()) {
                        if spec.is_measured() {
                            continue;
                        }
                        return Err(OpError::ShortRead {
                            region: spec.kind.name().to_string(),
                            got: bytes.len(),
                            expected: spec.len,
                        });
                    }
                    regions.push(RegionDump {
                        kind: spec.kind,
                        status: RegionStatus::Supported,
                        bytes,
                    });
                }
            }
        }
        Ok(Self {
            schema: REGION_SCHEMA,
            family: provider.family(),
            scope: provider.family().scope().to_string(),
            identity,
            note: note.to_string(),
            regions,
        })
    }

    /// Grava e relê, conferindo o digest.
    pub fn save(&self, path: &Path) -> Result<(), OpError> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| OpError::Json(e.to_string()))?;
        fs::write(path, &json).map_err(|e| OpError::Io {
            path: path.display().to_string(),
            reason: e.to_string(),
        })?;
        let back = Self::load(path)?;
        if back.digest() != self.digest() {
            return Err(OpError::Io {
                path: path.display().to_string(),
                reason: "o arquivo relido não é o backup gravado".to_string(),
            });
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, OpError> {
        let raw = fs::read(path).map_err(|e| OpError::BackupUnreadable {
            path: path.display().to_string(),
            reason: e.to_string(),
        })?;
        let backup: Self = serde_json::from_slice(&raw).map_err(|e| OpError::BackupUnreadable {
            path: path.display().to_string(),
            reason: e.to_string(),
        })?;
        backup
            .check_schema()
            .map_err(|reason| OpError::BackupUnreadable {
                path: path.display().to_string(),
                reason,
            })?;
        Ok(backup)
    }

    /// Recusa schema fora da faixa [v2, v3] em vez de reinterpretar tamanhos.
    ///
    /// Um backup v1 mediu o gen2 com a geometria de escrita (8 perfis, duas
    /// camadas, Fn zerada): os offsets de `keymap_layers` não valem para o
    /// blob v2, e ler os bytes antigos como se fossem novos gravaria o perfil
    /// errado no lugar errado. Um v2 continua valendo (v3 só acrescentou a
    /// região magnética opcional, sem mover nenhum offset). Um v4+ é mais novo
    /// que este código e também não pode ser adivinhado. A mensagem diz o que
    /// fazer em cada caso.
    pub fn check_schema(&self) -> Result<(), String> {
        if self.schema == REGION_SCHEMA || self.schema == REGION_SCHEMA_MIN {
            return Ok(());
        }
        if self.schema > REGION_SCHEMA {
            return Err(format!(
                "schema de backup por região {} é mais novo que o suportado ({REGION_SCHEMA}): \
                 este código não conhece as regiões nem os tamanhos que ele declara; \
                 atualize a ferramenta antes de aplicar ou restaurar este arquivo",
                self.schema
            ));
        }
        Err(format!(
            "schema de backup por região {} não é suportado ({REGION_SCHEMA_MIN}..={REGION_SCHEMA}): \
             o formato v1 media o keymap gen2 com 8 perfis e a camada Fn zerada, \
             então os tamanhos e os offsets não conferem; capture um backup novo \
             desta placa antes de aplicar ou restaurar",
            self.schema
        ))
    }

    /// Identidade estável do conteúdo (FNV-1a 64 sobre o JSON canônico).
    pub fn digest(&self) -> u64 {
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in bytes {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    pub fn region(&self, kind: RegionKind) -> Option<&RegionDump> {
        self.regions.iter().find(|dump| dump.kind == kind)
    }

    pub fn region_mut(&mut self, kind: RegionKind) -> Option<&mut RegionDump> {
        self.regions.iter_mut().find(|dump| dump.kind == kind)
    }

    /// Regiões na ordem em que foram capturadas (a mesma da restauração).
    pub fn kinds(&self) -> Vec<RegionKind> {
        self.regions.iter().map(|dump| dump.kind).collect()
    }

    /// Regiões que a família não expõe, com o motivo gravado no arquivo.
    pub fn unsupported(&self) -> Vec<&RegionDump> {
        self.regions
            .iter()
            .filter(|dump| matches!(dump.status, RegionStatus::Unsupported { .. }))
            .collect()
    }

    /// Imagem canônica: identidade de região + tamanho + bytes, na ordem
    /// canônica. Comparar duas imagens responde "o teclado está no backup?".
    pub fn image(&self) -> Vec<u8> {
        let mut ordered: Vec<&RegionDump> = self.regions.iter().collect();
        ordered.sort_by_key(|dump| dump.kind.index());
        let mut out = Vec::new();
        for dump in ordered {
            out.push(dump.kind.index());
            out.extend_from_slice(&(dump.bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(&dump.bytes);
        }
        out
    }

    /// Recusa um backup cujo conjunto de regiões não é exatamente o da placa.
    ///
    /// Duas tolerâncias, as duas explícitas:
    ///
    /// * uma região de tamanho **medido** pode faltar no arquivo (a placa não
    ///   respondeu à medição, ou o arquivo é de um schema anterior à região);
    /// * nenhuma região a mais é aceita, nenhuma região de tamanho fixo pode
    ///   faltar e a ordem canônica continua sendo conferida.
    pub fn verify_matches(&self, provider: &dyn RegionProvider) -> Result<(), OpError> {
        if let Err(reason) = self.check_schema() {
            return Err(OpError::BackupUnreadable {
                path: format!("backup de {} (schema {})", self.family.name(), self.schema),
                reason,
            });
        }
        if self.family != provider.family() {
            return Err(OpError::RegionSetMismatch {
                backup: self.family.name().to_string(),
                board: provider.family().name().to_string(),
                detail: format!(
                    "backup é de {} e a placa fala {}",
                    self.family.label(),
                    provider.family().label()
                ),
            });
        }
        let specs = provider.regions();
        if self.regions.len() > specs.len() {
            return Err(OpError::RegionSetMismatch {
                backup: format!("{} regiões", self.regions.len()),
                board: format!("{} regiões", specs.len()),
                detail: "o arquivo tem regiões que a grade desta placa não tem".to_string(),
            });
        }
        for dump in &self.regions {
            if !specs.iter().any(|spec| spec.kind == dump.kind) {
                return Err(OpError::RegionSetMismatch {
                    backup: dump.kind.name().to_string(),
                    board: provider.family().name().to_string(),
                    detail: "região do arquivo que a família da placa não endereça".to_string(),
                });
            }
        }
        // Ordem: o arquivo, filtrado às regiões que ele traz, tem de ser uma
        // subsequência da grade na ordem canônica.
        let present: Vec<&RegionSpec> = specs
            .iter()
            .filter(|spec| self.region(spec.kind).is_some())
            .collect();
        for (dump, spec) in self.regions.iter().zip(present.iter()) {
            if dump.kind != spec.kind {
                return Err(OpError::RegionSetMismatch {
                    backup: dump.kind.name().to_string(),
                    board: spec.kind.name().to_string(),
                    detail: "ordem ou conjunto de regiões diferente".to_string(),
                });
            }
            // Região que o backup registra como não suportada simplesmente não
            // está no arquivo: não é placa diferente, é região que não respondeu
            // quando o backup foi feito. Só uma região que a placa declara
            // suportada e o backup diz suportada precisa bater em tamanho.
            let dump_supported = dump.status.is_supported();
            let spec_supported = spec.status.is_supported();
            if dump_supported != spec_supported && dump_supported {
                return Err(OpError::RegionSetMismatch {
                    backup: format!("{}: {}", dump.kind.name(), dump.status.label()),
                    board: format!("{}: {}", spec.kind.name(), spec.status.label()),
                    detail: "estado de suporte diferente".to_string(),
                });
            }
            if !dump_supported {
                continue;
            }
            if spec.is_supported() && !spec.accepts_len(dump.bytes.len()) {
                return Err(OpError::ShortRead {
                    region: dump.kind.name().to_string(),
                    got: dump.bytes.len(),
                    expected: spec.len,
                });
            }
        }
        // Nenhuma região obrigatória pode faltar: só a de tamanho medido é
        // opcional no arquivo.
        for spec in &specs {
            if self.region(spec.kind).is_none() && !spec.is_measured() {
                return Err(OpError::RegionSetMismatch {
                    backup: format!("sem {}", spec.kind.name()),
                    board: format!("{} regiões", specs.len()),
                    detail: "região obrigatória ausente do arquivo".to_string(),
                });
            }
        }
        Ok(())
    }

    /// Alias histórico: o backup cobre a grade que a placa exige.
    pub fn verify_complete(&self, provider: &dyn RegionProvider) -> Result<(), OpError> {
        self.verify_matches(provider)
    }

    /// Backup com uma região substituída (o alvo de um apply pontual).
    pub fn with_region(mut self, kind: RegionKind, bytes: Vec<u8>) -> Result<Self, OpError> {
        let dump = self
            .region_mut(kind)
            .ok_or_else(|| OpError::UnsupportedRegion {
                region: kind.name().to_string(),
                reason: "região ausente no backup".to_string(),
            })?;
        if !dump.status.is_supported() {
            return Err(OpError::UnsupportedRegion {
                region: kind.name().to_string(),
                reason: dump.status.label(),
            });
        }
        dump.bytes = bytes;
        Ok(self)
    }
}

/// Uma diferença entre dois backups por região.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionChange {
    pub kind: RegionKind,
    pub status: RegionStatus,
    pub a_len: usize,
    pub b_len: usize,
    pub first_diff: Option<usize>,
}

impl RegionChange {
    pub fn changed(&self) -> bool {
        self.first_diff.is_some() || self.a_len != self.b_len
    }

    pub fn describe(&self) -> String {
        match self.first_diff {
            None if self.a_len == self.b_len => format!("{}: igual", self.kind.name()),
            None => format!(
                "{}: tamanho {} → {}",
                self.kind.name(),
                self.a_len,
                self.b_len
            ),
            Some(offset) => format!(
                "{}: difere no byte {} ({} → {})",
                self.kind.name(),
                offset,
                self.a_len,
                self.b_len
            ),
        }
    }
}

/// Diff região a região; famílias diferentes são recusadas.
pub fn diff_region_backups(
    a: &RegionBackup,
    b: &RegionBackup,
) -> Result<Vec<RegionChange>, OpError> {
    if a.family != b.family {
        return Err(OpError::RegionSetMismatch {
            backup: a.family.name().to_string(),
            board: b.family.name().to_string(),
            detail: "não se compara keymap de famílias diferentes".to_string(),
        });
    }
    let mut out = Vec::new();
    for kind in REGIONS {
        let left = a.region(kind);
        let right = b.region(kind);
        let (status, a_len, b_len, first) = match (left, right) {
            (Some(l), Some(r)) => (
                l.status.clone(),
                l.bytes.len(),
                r.bytes.len(),
                first_diff(&l.bytes, &r.bytes),
            ),
            (Some(l), None) => (l.status.clone(), l.bytes.len(), 0, Some(0)),
            (None, Some(r)) => (r.status.clone(), 0, r.bytes.len(), Some(0)),
            (None, None) => continue,
        };
        out.push(RegionChange {
            kind,
            status,
            a_len,
            b_len,
            first_diff: first,
        });
    }
    Ok(out)
}

fn first_diff(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b.iter())
        .position(|(x, y)| x != y)
        .or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))
}

// ------------------------------------------------------ preenchimento de macro

/// Até onde vai o conteúdo de um slot de macro; o resto do slot é preenchimento.
///
/// O fluxo de macro de um slot (256 bytes) é o contador de repetição seguido dos
/// passos, e ele **termina no primeiro par `0x00 0x00`** — é onde o decodificador
/// do `royuan-codec` para, e o documento do fornecedor só pede quatro zeros de
/// folga. Depois do terminador não há conteúdo: é preenchimento do slot.
///
/// * slot que começa em `0x00 0x00` está vazio: nenhum byte é conteúdo;
/// * slot sem terminador (todo `0xFF`, como o firmware deixa os slots nunca
///   escritos) tem o rabo `0xFF`/`0x00` descontado, e o que sobra é conteúdo.
pub fn macro_slot_content_len(slot: &[u8]) -> usize {
    let len = slot.len().min(MACRO_BYTES);
    if len < 2 {
        return len;
    }
    if slot[0] == 0 && slot[1] == 0 {
        return 0;
    }
    if let Some(at) = (0..len - 1).find(|&at| slot[at] == 0 && slot[at + 1] == 0) {
        return at + 2;
    }
    let mut end = len;
    while end > 0 && matches!(slot[end - 1], 0x00 | 0xFF) {
        end -= 1;
    }
    end
}

/// Como a releitura de uma região se compara ao bloco que o backup mandou.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionReadback {
    /// Byte a byte, exatamente o que o backup mandou.
    Exact,
    /// Conteúdo idêntico; só o preenchimento mudou porque o firmware o
    /// reescreveu (`0xFF` → `0x00`). Não é restauração byte a byte e também
    /// não é divergência de conteúdo.
    FillerNormalized {
        /// Bytes de preenchimento que voltaram diferentes.
        bytes: usize,
        /// Primeiro deles, no offset da região.
        first_offset: usize,
    },
    /// O conteúdo difere (ou a leitura tem outro tamanho): não é preenchimento.
    Differs {
        /// Primeiro byte que diverge.
        offset: usize,
    },
}

/// Só a região de macro ROYUAN tem preenchimento que o firmware reescreve.
///
/// Medido na HE65 V2 (3151:5030, gen2) em 2026-12-01: a região de macro de
/// 12 800 bytes (50 slots × 256) está cheia de `0xFF` nos slots nunca escritos;
/// depois que um slot é gravado, o firmware zera o preenchimento do slot e não
/// guarda `0xFF` de volta. Reenviar os `0xFF` do backup e reler devolveu `0x00`
/// em 1392 bytes, o primeiro em 1336 (slot 5, byte 56) — os bytes de conteúdo
/// bateram exatamente. Por isso a conferência desta região separa conteúdo de
/// preenchimento; as outras regiões (keymap, luz, identidade, opções) não têm
/// esse comportamento medido e continuam byte a byte.
fn filler_may_normalize(family: BoardFamily, kind: RegionKind) -> bool {
    kind == RegionKind::Macros && family.royuan().is_some()
}

/// Confere uma região relida contra o bloco do backup.
///
/// Fora da região de macro ROYUAN a comparação é byte a byte: um único bit
/// trocado é [`RegionReadback::Differs`]. Na região de macro o conteúdo de cada
/// slot (até o terminador `0x00 0x00`) é comparado estritamente no trecho que os
/// dois lados declaram como conteúdo, e daí até o fim do slot só a troca de
/// preenchimento `0xFF` → `0x00` é aceita — qualquer outra troca também é
/// divergência.
pub fn compare_region_readback(
    family: BoardFamily,
    kind: RegionKind,
    expected: &[u8],
    got: &[u8],
) -> RegionReadback {
    if expected == got {
        return RegionReadback::Exact;
    }
    let Some(offset) = first_diff(expected, got) else {
        return RegionReadback::Exact;
    };
    if expected.len() != got.len() || !filler_may_normalize(family, kind) {
        return RegionReadback::Differs { offset };
    }
    let mut filler_bytes = 0usize;
    let mut first_filler: Option<usize> = None;
    for (index, (want, had)) in expected
        .chunks(MACRO_BYTES)
        .zip(got.chunks(MACRO_BYTES))
        .enumerate()
    {
        let base = index * MACRO_BYTES;
        let len = want.len().min(had.len());
        // Conteúdo é o que os dois lados dizem que é conteúdo: o trecho comum
        // antes do terminador de cada um. Se um lado não tem fluxo (slot nunca
        // escrito, todo `0xFF`), o conteúdo é zero e tudo o que veio depois é
        // preenchimento.
        let common = macro_slot_content_len(want)
            .min(macro_slot_content_len(had))
            .min(len);
        if let Some(at) = first_diff(&want[..common], &had[..common]) {
            return RegionReadback::Differs { offset: base + at };
        }
        for at in common..len {
            if want[at] == had[at] {
                continue;
            }
            if want[at] == 0xFF && had[at] == 0x00 {
                filler_bytes += 1;
                first_filler.get_or_insert(base + at);
            } else {
                return RegionReadback::Differs { offset: base + at };
            }
        }
    }
    match first_filler {
        Some(first_offset) => RegionReadback::FillerNormalized {
            bytes: filler_bytes,
            first_offset,
        },
        None => RegionReadback::Exact,
    }
}

// ------------------------------------------------------------------- restore

/// O que aconteceu com uma região num restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegionRestore {
    /// Os bytes do backup foram escritos e a releitura bateu byte a byte.
    Restored,
    /// Região somente leitura (identidade): foi conferida, nada foi escrito.
    Verified,
    /// Ficou de fora por escopo: não suportada pela placa ou pelo arquivo, ou
    /// fora das regiões pedidas num apply pontual. Não foi escrita nem lida.
    Skipped { reason: String },
    /// A escrita saiu, mas a releitura não voltou — a placa devolveu o próprio
    /// pedido (eco) e não há prova do que ficou gravado. Não é sucesso e não é
    /// divergência: é ausência de leitura, com o motivo medido.
    Unverifiable { reason: String },
    /// O conteúdo do backup confere byte a byte, mas o preenchimento do slot não
    /// voltou igual: o firmware o reescreveu (`0xFF` → `0x00`) e não aceita o
    /// `0xFF` de volta. A placa está com o conteúdo certo — não é falha —, e
    /// também não é restauração byte a byte, porque esses bytes não existem
    /// mais no estado que o firmware sabe guardar.
    FillerNormalized {
        /// Quantos bytes de preenchimento voltaram diferentes.
        bytes: usize,
        /// Primeiro deles, no offset da região.
        first_offset: usize,
    },
}

impl RegionRestore {
    /// Texto curto do estado, para o relatório.
    pub fn label(&self) -> String {
        match self {
            RegionRestore::Restored => "restaurada e conferida".to_string(),
            RegionRestore::Verified => "conferida (somente leitura)".to_string(),
            RegionRestore::Skipped { reason } => format!("pulada — {reason}"),
            RegionRestore::Unverifiable { reason } => format!("NÃO CONFERIDA — {reason}"),
            RegionRestore::FillerNormalized {
                bytes,
                first_offset,
            } => format!(
                "conteúdo idêntico, preenchimento normalizado pelo firmware (0xFF -> 0x00) — \
                 {bytes} byte(s) de preenchimento, primeiro em {first_offset}"
            ),
        }
    }
}

/// Uma linha do relatório de restore: a região e o que aconteceu com ela.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionRestoreLine {
    pub kind: RegionKind,
    pub outcome: RegionRestore,
    /// Frames de escrita que esta região enviou ao fio.
    pub writes: usize,
    /// Bytes escritos (o tamanho do bloco do backup; 0 quando pulada).
    pub bytes: usize,
}

/// Relatório do restore: uma linha por região da grade, sem silêncios.
///
/// Existe para que "restaurado", "pulado" e "não conferível" nunca se
/// confundam: um restore que gravou tudo mas não conseguiu reler uma região não
/// é um restore completo, e o texto do veredito diz isso.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreReport {
    pub lines: Vec<RegionRestoreLine>,
}

impl RestoreReport {
    /// Frames de escrita enviados no total.
    pub fn frames(&self) -> usize {
        self.lines.iter().map(|line| line.writes).sum()
    }

    /// Regiões que chegaram a escrever (conferidas ou não).
    pub fn written_regions(&self) -> usize {
        self.lines.iter().filter(|line| line.writes > 0).count()
    }

    /// Regiões escritas **e** conferidas.
    pub fn restored(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.outcome == RegionRestore::Restored)
            .count()
    }

    /// Regiões com prova de estado final: restauradas, somente leitura
    /// conferidas e as que só tiveram o preenchimento normalizado — nestas o
    /// conteúdo foi conferido byte a byte, que é o que o firmware guarda.
    pub fn verified(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| {
                matches!(
                    line.outcome,
                    RegionRestore::Restored
                        | RegionRestore::Verified
                        | RegionRestore::FillerNormalized { .. }
                )
            })
            .count()
    }

    /// Regiões com conteúdo conferido e preenchimento normalizado pelo firmware,
    /// com o número de bytes que voltaram diferentes.
    pub fn filler_normalized(&self) -> Vec<(RegionKind, usize)> {
        self.lines
            .iter()
            .filter_map(|line| match &line.outcome {
                RegionRestore::FillerNormalized { bytes, .. } => Some((line.kind, *bytes)),
                _ => None,
            })
            .collect()
    }

    /// Regiões que ficaram de fora.
    pub fn skipped(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| matches!(line.outcome, RegionRestore::Skipped { .. }))
            .count()
    }

    /// Regiões escritas sem leitura de volta, com o motivo medido.
    pub fn unverifiable(&self) -> Vec<(RegionKind, String)> {
        self.lines
            .iter()
            .filter_map(|line| match &line.outcome {
                RegionRestore::Unverifiable { reason } => Some((line.kind, reason.clone())),
                _ => None,
            })
            .collect()
    }

    /// Um restore só é completo quando nada ficou sem conferência.
    pub fn is_complete(&self) -> bool {
        self.unverifiable().is_empty()
    }

    pub fn line(&self, kind: RegionKind) -> Option<&RegionRestoreLine> {
        self.lines.iter().find(|line| line.kind == kind)
    }

    /// Uma linha por região, na ordem canônica.
    pub fn render(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| {
                format!(
                    "  {:<17}{} ({} bytes, {} frame(s) de escrita)",
                    line.kind.name(),
                    line.outcome.label(),
                    line.bytes,
                    line.writes
                )
            })
            .collect()
    }

    /// Veredito de uma linha, com o que não foi conferido nomeado.
    pub fn verdict(&self) -> String {
        let unverifiable = self.unverifiable();
        let normalized = self.filler_normalized();
        let mut out = format!(
            "veredito: {} restaurada(s) e conferida(s), {} pulada(s)",
            self.restored(),
            self.skipped()
        );
        if !normalized.is_empty() {
            let names = normalized
                .iter()
                .map(|(kind, _)| kind.name())
                .collect::<Vec<_>>()
                .join(", ");
            let bytes: usize = normalized.iter().map(|(_, bytes)| *bytes).sum();
            out.push_str(&format!(
                ", {} com conteúdo conferido e preenchimento normalizado pelo firmware \
                 ({names}: {bytes} byte(s) 0xFF -> 0x00 — não há como repor o 0xFF)",
                normalized.len()
            ));
        }
        if unverifiable.is_empty() {
            out.push_str(" — restore completo");
            return out;
        }
        let names = unverifiable
            .iter()
            .map(|(kind, _)| kind.name())
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            ", {} NÃO conferida(s) ({names}) — restore parcial, sem prova do que não foi relido",
            unverifiable.len()
        ));
        out
    }
}

/// Replica um backup no backend, na mesma ordem da captura.
///
/// * Confere o conjunto de regiões antes de qualquer escrita.
/// * Pula regiões não suportadas (elas estão no arquivo com o motivo, não são
///   silenciadas) e regiões somente leitura (identidade), mas relê ambas.
/// * Em divergência de leitura, devolve o que já foi escrito e falha nomeando a
///   região (é uma placa com outro estado, não uma placa surda).
/// * Região cuja releitura **não responde** entra no relatório como
///   [`RegionRestore::Unverifiable`] com o motivo medido, e o restore segue:
///   uma leitura a menos não pode desfazer as outras regiões nem fingir que
///   foram conferidas.
///
/// É idempotente: os valores escritos vêm sempre do backup.
pub fn restore_region_backup<B: RegionBackend + ?Sized>(
    backend: &mut B,
    provider: &dyn RegionProvider,
    backup: &RegionBackup,
) -> Result<usize, OpError> {
    Ok(restore_region_backup_report(backend, provider, backup)?.written_regions())
}

/// Igual a [`restore_region_backup`], devolvendo o relatório por região.
pub fn restore_region_backup_report<B: RegionBackend + ?Sized>(
    backend: &mut B,
    provider: &dyn RegionProvider,
    backup: &RegionBackup,
) -> Result<RestoreReport, OpError> {
    restore_region_backup_selected_report(backend, provider, backup, None)
}

/// Igual a [`restore_region_backup`], mas só grava as regiões pedidas.
pub fn restore_region_backup_selected<B: RegionBackend + ?Sized>(
    backend: &mut B,
    provider: &dyn RegionProvider,
    backup: &RegionBackup,
    only: Option<&[RegionKind]>,
) -> Result<usize, OpError> {
    Ok(restore_region_backup_selected_report(backend, provider, backup, only)?.written_regions())
}

/// Igual a [`restore_region_backup_selected`], devolvendo o relatório.
pub fn restore_region_backup_selected_report<B: RegionBackend + ?Sized>(
    backend: &mut B,
    provider: &dyn RegionProvider,
    backup: &RegionBackup,
    only: Option<&[RegionKind]>,
) -> Result<RestoreReport, OpError> {
    backup.verify_matches(provider)?;
    if backend.family() != provider.family() {
        return Err(OpError::RegionSetMismatch {
            backup: backup.family.name().to_string(),
            board: backend.family().name().to_string(),
            detail: "o backend fala outra família".to_string(),
        });
    }

    let wanted = |kind: RegionKind| only.map(|list| list.contains(&kind)).unwrap_or(true);
    let mut undo: Vec<(RegionKind, Vec<u8>)> = Vec::new();
    let mut report = RestoreReport::default();

    for spec in provider.regions() {
        let dump = match backup.region(spec.kind) {
            Some(dump) => dump,
            // Região ausente do arquivo não faz parte deste restore: o arquivo
            // não a declarou (região medida que a placa não respondeu na
            // captura, ou backup anterior a ela), então não há linha — nem
            // sucesso, nem "pulada", porque não havia o que restaurar. A
            // distinção importa: uma região **declarada** no arquivo e não
            // suportada pela placa entra como `Skipped`, mais abaixo.
            None => continue,
        };
        // Região que a placa não declara suportada, ou que o backup não
        // conseguiu ler, não é escrita nem conferida: não há bytes para repor.
        let unsupported = match (&spec.status, &dump.status) {
            (RegionStatus::Unsupported { reason }, _) => Some(reason.clone()),
            (_, RegionStatus::Unsupported { reason }) => Some(reason.clone()),
            _ => None,
        };
        if let Some(reason) = unsupported {
            report.lines.push(RegionRestoreLine {
                kind: spec.kind,
                outcome: RegionRestore::Skipped {
                    reason: format!("não suportada — {reason}"),
                },
                writes: 0,
                bytes: 0,
            });
            continue;
        }
        // A família declara a região, mas esta placa não a expõe: pular é a
        // única resposta honesta (escrever num bloco que a placa não tem é
        // inventar estado, e um GET de conferência voltaria eco).
        if !backend.supports_region(spec.kind) {
            report.lines.push(RegionRestoreLine {
                kind: spec.kind,
                outcome: RegionRestore::Skipped {
                    reason: "não suportada por esta placa — não é lida nem escrita".to_string(),
                },
                writes: 0,
                bytes: 0,
            });
            continue;
        }
        let selected = wanted(spec.kind);
        // Num apply pontual, região fora da lista não é lida nem conferida:
        // o alvo continua sendo o backup inteiro, mas só a região pedida é
        // tocada.
        if only.is_some() && !selected {
            report.lines.push(RegionRestoreLine {
                kind: spec.kind,
                outcome: RegionRestore::Skipped {
                    reason: "fora das regiões pedidas".to_string(),
                },
                writes: 0,
                bytes: 0,
            });
            continue;
        }
        if only.is_none() {
            // Reprodução completa: o arquivo manda, nada é pulado por cache.
            backend.begin_replay(spec.kind);
        }
        let before =
            backend
                .undo_image(spec.kind, &dump.bytes)
                .map_err(|e| OpError::RestoreFailed {
                    region: spec.kind.name().to_string(),
                    reason: format!("leitura antes da escrita falhou: {e}"),
                })?;
        let writable = spec.write_opcode().is_some();
        let writes_before = backend.writes();
        if writable && selected {
            backend
                .write_region(spec.kind, &dump.bytes)
                .map_err(|e| OpError::RestoreFailed {
                    region: spec.kind.name().to_string(),
                    reason: e.to_string(),
                })?;
        }
        let frames = backend.writes().saturating_sub(writes_before);
        // A conferência é tolerante de propósito: a placa que grava e não deixa
        // reler (eco no control endpoint) não pode derrubar as outras regiões.
        // O que ela **não** pode é ser contada como conferida.
        let got = match backend.read_region(spec.kind) {
            Ok(bytes) => bytes,
            Err(error) => {
                report.lines.push(RegionRestoreLine {
                    kind: spec.kind,
                    outcome: RegionRestore::Unverifiable {
                        reason: format!("leitura de conferência falhou: {error}"),
                    },
                    writes: frames,
                    bytes: dump.bytes.len(),
                });
                continue;
            }
        };
        let readback = compare_region_readback(provider.family(), spec.kind, &dump.bytes, &got);
        if let RegionReadback::Differs { offset } = readback {
            let detail = format!(
                "esperado {} bytes, lido {}; primeiro byte diferente em {:?}",
                dump.bytes.len(),
                got.len(),
                Some(offset)
            );
            for (kind, bytes) in undo.iter().rev() {
                let _ = backend.write_region(*kind, bytes);
            }
            let _ = backend.write_region(spec.kind, &before);
            return Err(OpError::RestoreFailed {
                region: spec.kind.name().to_string(),
                reason: detail,
            });
        }
        undo.push((spec.kind, before));
        let outcome = match readback {
            // Conteúdo certo, preenchimento reescrito pelo firmware: a placa
            // não guarda o 0xFF de volta, então exigir o byte a byte aqui é
            // exigir um estado que não existe (ver `filler_may_normalize`).
            RegionReadback::FillerNormalized {
                bytes,
                first_offset,
            } => RegionRestore::FillerNormalized {
                bytes,
                first_offset,
            },
            _ if writable => RegionRestore::Restored,
            _ => RegionRestore::Verified,
        };
        report.lines.push(RegionRestoreLine {
            kind: spec.kind,
            outcome,
            writes: frames,
            bytes: dump.bytes.len(),
        });
    }
    Ok(report)
}

/// Uma linha do plano para uma região: estado, tamanho e opcodes nomeados.
fn spec_line(spec: &RegionSpec, bytes: usize) -> String {
    match &spec.status {
        RegionStatus::Unsupported { reason } if spec.is_measured() => format!(
            "  região {}: não suportada — {} (região medida: ausente do arquivo)",
            spec.kind.name(),
            reason
        ),
        RegionStatus::Unsupported { reason } => format!(
            "  região {}: não suportada — {} (registrada no backup, não gravada)",
            spec.kind.name(),
            reason
        ),
        RegionStatus::Supported => {
            let reads = spec
                .opcodes
                .iter()
                .filter(|op| op.direction == OpDirection::Read)
                .map(|op| format!("{:#04x} {}", op.code, op.name))
                .collect::<Vec<_>>()
                .join(", ");
            let writes = spec
                .opcodes
                .iter()
                .filter(|op| op.direction == OpDirection::Write)
                .map(|op| format!("{:#04x} {}", op.code, op.name))
                .collect::<Vec<_>>()
                .join(", ");
            // Região de tamanho medido não promete o `len`: o plano mostra o
            // teto e a página, e o arquivo guarda o tamanho que a placa deu.
            let size = match spec.measured_page {
                Some(page) => format!(
                    "tamanho medido, até {} bytes em páginas de {} (ausente se a placa não responder)",
                    spec.len, page
                ),
                None if bytes == 0 => format!("{} bytes", spec.len),
                None => format!("{bytes} bytes"),
            };
            format!(
                "  região {}: suportada ({size}) — lê {}; {}",
                spec.kind.name(),
                reads,
                if writes.is_empty() {
                    "somente leitura".to_string()
                } else {
                    format!("escreve {writes}")
                }
            )
        }
    }
}

/// Texto do plano de restauração: cada região, seu estado e seus opcodes.
pub fn render_restore_plan(provider: &dyn RegionProvider, backup: &RegionBackup) -> Vec<String> {
    let mut out = Vec::new();
    out.push(format!(
        "plano de restauração ({} — {}):",
        provider.family().label(),
        backup.identity.model
    ));
    for spec in provider.regions() {
        let dump = backup.region(spec.kind);
        let bytes = dump.map(|d| d.bytes.len()).unwrap_or(0);
        out.push(spec_line(&spec, bytes));
    }
    out
}

/// Texto do plano de restauração, restrito às regiões pedidas (apply pontual).
pub fn render_restore_plan_selected(
    provider: &dyn RegionProvider,
    backup: &RegionBackup,
    only: &[RegionKind],
) -> Vec<String> {
    let mut out = Vec::new();
    out.push(format!(
        "plano de restauração ({} — {}):",
        provider.family().label(),
        backup.identity.model
    ));
    for spec in provider.regions() {
        if !only.contains(&spec.kind) {
            continue;
        }
        let bytes = backup.region(spec.kind).map(|d| d.bytes.len()).unwrap_or(0);
        out.push(spec_line(&spec, bytes));
    }
    out
}

/// Texto do plano de captura: o que o `backup` vai ler, região por região,
/// com o tamanho esperado e o opcode de leitura. Não abre dispositivo.
pub fn render_capture_plan(provider: &dyn RegionProvider, model: &str) -> Vec<String> {
    let mut out = Vec::new();
    out.push(format!(
        "plano de captura ({} — {}):",
        provider.family().label(),
        model
    ));
    for spec in provider.regions() {
        out.push(spec_line(&spec, spec.len));
    }
    out
}

/// Mapa região → estado, usado pelo relatório de backup.
pub fn status_map(provider: &dyn RegionProvider) -> BTreeMap<String, String> {
    provider
        .regions()
        .into_iter()
        .map(|spec| (spec.kind.name().to_string(), spec.status.label()))
        .collect()
}
