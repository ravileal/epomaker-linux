//! Erros do codec. Todos são de validação de bytes: nada aqui abre HID nem
//! depende de estado do dispositivo.

/// Falha ao montar ou interpretar um pacote CH585.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// O relatório precisa ter exatamente 64 bytes (o vendor sempre preenche
    /// até 64 — `re/vendor/bundle.pretty.js:38531`, `buildPacket(e, t = 64)`).
    #[error("relatório precisa ter exatamente 64 bytes, veio com {0}")]
    ReportLength(usize),

    /// O cabeçalho cabe em 6 bytes (índices 1..=6); o índice 7 é o checksum.
    #[error("payload de {got} bytes não cabe no cabeçalho (máximo {max})")]
    PayloadTooLong { got: usize, max: usize },

    /// O corpo vai do índice 8 ao 63 (56 bytes), como no bloco de DPI e nas
    /// páginas de macro.
    #[error("corpo de {got} bytes não cabe em 56 (a partir do índice 8)")]
    BodyTooLong { got: usize },

    /// Um bloco de corpo chegou truncado.
    #[error("corpo de {got} bytes, esperado 56")]
    BodyTooShort { got: usize },

    /// Checksum CH585: `frame[7] = 0xFF - (soma(frame[0..7]) & 0xFF)`.
    #[error("checksum 0x{found:02X} no byte 7, esperado 0x{expected:02X}")]
    Checksum { expected: u8, found: u8 },

    /// O primeiro byte da resposta não é o eco do opcode enviado.
    #[error("resposta começa com 0x{found:02X}, esperado o eco de 0x{expected:02X}")]
    UnexpectedOpcode { expected: u8, found: u8 },

    /// DPI fora de `min..=max` da faixa do modelo.
    #[error("DPI {value} fora da faixa {min}..={max}")]
    DpiOutOfRange { value: u16, min: u16, max: u16 },

    /// DPI que não é múltiplo do passo (o vendor usa 50).
    #[error("DPI {value} não é múltiplo do passo de {step}")]
    DpiStep { value: u16, step: u16 },

    /// O índice do slot atual é 0..=7 (`xA` satura em 0..7 —
    /// `re/vendor/bundle.pretty.js:74872`).
    #[error("slot DPI {0} fora de 0..=7")]
    SlotOutOfRange(u8),

    /// A contagem de slots ativos é 1..=8 (`xA` satura em 1..8).
    #[error("quantidade de slots DPI {0} fora de 1..=8")]
    SlotCountOutOfRange(u8),

    /// 1k/2k/4k/8k só existem quando `isSupport8KPolling` está ligado; fora
    /// disso o vendor só oferece 125/250/500/1000 Hz.
    #[error("report rate de {hz} Hz não é suportado por esta política de polling")]
    UnsupportedRate { hz: u32 },

    /// Código de report rate recebido que não está em `Jk`
    /// (`re/vendor/bundle.pretty.js:73832`).
    #[error("código de report rate 0x{0:02X} desconhecido")]
    UnknownRateCode(u8),

    /// Perfis são 0..=7 ("Profile must be 0-7" —
    /// `re/vendor/bundle.pretty.js:74995`).
    #[error("perfil {0} fora de 0..=7")]
    ProfileOutOfRange(u8),

    /// IDs de macro vão de 0 a 63 (`sx.MACRO_ID_MAX` —
    /// `re/vendor/bundle.pretty.js:41896`).
    #[error("id de macro {0} fora de 0..=63")]
    MacroIdOutOfRange(u8),

    /// Cinco páginas de 56 bytes cobrem os 256 bytes de uma macro.
    #[error("página de macro {0} fora de 0..=4")]
    MacroPageOutOfRange(u8),

    /// O dongle respondeu que o mouse está fora de alcance
    /// (`offlineByteIndex: 4`, `re/vendor/bundle.pretty.js:72303`).
    #[error("o dongle reporta o mouse offline (mouse dormindo)")]
    MouseOffline,

    /// O canal do dongle nunca ficou livre/dados prontos dentro do orçamento
    /// de polls.
    #[error("canal do dongle não ficou pronto após {0} polls de status")]
    ChannelNotReady(usize),

    /// O frame de status do dongle não passa no filtro de plausibilidade
    /// (`OS`, `re/vendor/bundle.pretty.js:45078`).
    #[error("frame de status do dongle implausível: {0}")]
    BadStatusFrame(&'static str),

    /// Campo do LED do receptor fora da faixa que o próprio vendor valida em
    /// `Ik`/`Lk` (`re/vendor/bundle.pretty.js:73667-73685`).
    #[error("LED do receptor: {field} = {value} fora de {min}..={max}")]
    ReceiverLedOutOfRange {
        /// Nome do campo.
        field: &'static str,
        /// Valor recebido.
        value: u8,
        /// Menor valor aceito.
        min: u8,
        /// Maior valor aceito.
        max: u8,
    },

    /// Índice de tecla fora da tabela de 16 botões (`kA = 16` —
    /// `re/vendor/bundle.pretty.js:75260`).
    #[error("tecla {0} fora de 0..=15")]
    KeyOutOfRange(u8),

    /// Slot de recuo (arma) fora da tabela do vendor: `maxGun = 16`
    /// (`re/analysis/js/index.beauty.js:101347`).
    #[error("arma {0} fora de 0..=15 (o vendor tem 16 slots de recuo)")]
    GunOutOfRange(u8),

    /// Mais triplas de recuo que o buffer de 256 bytes do vendor
    /// (`new Uint8Array(256)`, `960b540a.js@6646`).
    #[error("{got} tiros não cabem no buffer de recuo (máximo {max})")]
    TooManyBullets {
        /// Tiros recebidos.
        got: usize,
        /// Máximo do buffer (85 triplas de 3 bytes).
        max: usize,
    },

    /// Página de um bloco paginado (keymap, macro, recuo) fora da faixa.
    #[error("página {page} fora de 0..={max}")]
    PageOutOfRange {
        /// Página recebida.
        page: u8,
        /// Maior página aceita.
        max: u8,
    },

    /// Payload variável maior que o bloco de uma página.
    #[error("payload de {got} bytes não cabe em {max}")]
    PayloadOverflow {
        /// Bytes recebidos.
        got: usize,
        /// Máximo do bloco.
        max: usize,
    },

    /// Resposta sem o terminador que o vendor exige (`0x16` no áudio A5 5A,
    /// `(t[4+len] === 22)`, `51139f2c.js@___decodeData`).
    #[error("terminador 0x{expected:02X} ausente na posição {at} (achei 0x{found:02X})")]
    MissingTerminator {
        /// Byte esperado.
        expected: u8,
        /// Posição conferida.
        at: usize,
        /// Byte encontrado.
        found: u8,
    },

    /// Valor de um byte de ajuste fora da faixa que o vendor valida no
    /// `setter` citado no item correspondente.
    #[error("{field} = {value} fora de {min}..={max}")]
    ValueOutOfRange {
        /// Nome do campo.
        field: &'static str,
        /// Valor recebido.
        value: i32,
        /// Menor valor aceito.
        min: i32,
        /// Maior valor aceito.
        max: i32,
    },

    /// Curso de liberação no mesmo nível ou acima do de pressionamento.
    ///
    /// A página do mouse magnético exige `release <= press - 1`
    /// (`K=(e,s)=>Math.max(0,Math.min(9,Math.min(e,s-1)))`, `3beeb5bd.js`).
    #[error(
        "释放行程档位 {release} não fica abaixo da 按下行程档位 {press} (máximo release = press-1)"
    )]
    MagneticTravelPair {
        /// 按下行程档位 enviado.
        press: u8,
        /// 释放行程档位 enviado.
        release: u8,
    },

    /// Erro devolvido pela implementação de [`crate::Transport`].
    #[error("transporte: {0}")]
    Transport(String),

    /// Caminho documentado que o fornecedor não estabelece (ver
    /// [`crate::unsupported`]). Carrega o motivo, não um palpite.
    #[error("não estabelecido pelo fornecedor: {0}")]
    Unsupported(&'static str),

    /// Frame fora do leiaute documentado, com o motivo curto.
    #[error("frame inválido: {0}")]
    Malformed(&'static str),
}
