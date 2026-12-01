//! Erros do codec. Todos são de validação de bytes: nada aqui abre HID nem
//! depende de estado do dispositivo.

/// Falha ao montar ou interpretar um frame da família OEM SDK (Nex).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// O frame é sempre de 16 bytes (`Nex frame must be 16 bytes, got …` —
    /// `re/vendor/bundle.pretty.js:76697`, `:76704`).
    #[error("frame precisa ter exatamente 16 bytes, veio com {0}")]
    FrameLength(usize),

    /// O payload do frame vai de 0 a 10 bytes (`Nex payload max 10 bytes,
    /// got …` — `re/vendor/bundle.pretty.js:76704`).
    #[error("payload de {got} bytes não cabe em {max}")]
    PayloadTooLong { got: usize, max: usize },

    /// Checksum do frame: `frame[15] = 85 - soma(frame[0..15]) - 8`
    /// (`tj`, `re/vendor/bundle.pretty.js:76697`).
    #[error("checksum 0x{found:02X} no byte 15, esperado 0x{expected:02X}")]
    Checksum { expected: u8, found: u8 },

    /// O primeiro byte da resposta não é o eco do comando enviado. O vendor
    /// confere isso em toda leitura (`re/vendor/bundle.pretty.js:77618`).
    #[error("resposta começa com 0x{found:02X}, esperado o eco de 0x{expected:02X}")]
    UnexpectedCmd { expected: u8, found: u8 },

    /// A resposta veio mais curta que o campo que o vendor lê.
    #[error("resposta com {got} bytes, esperado pelo menos {need}")]
    ShortResponse { got: usize, need: usize },

    /// A resposta veio com um `addr` diferente do pedido. O vendor descarta a
    /// resposta nesse caso, porque pode ser um push de flash não solicitado
    /// (`o.addr !== e` — `re/vendor/bundle.pretty.js:77622`).
    #[error("resposta para o endereço 0x{found:04X}, pedido 0x{expected:04X}")]
    AddrMismatch { expected: u16, found: u16 },

    /// `addr + len` passou do espaço de configuração de 256 bytes
    /// (`Nex readPage addr/len out of range` — `re/vendor/bundle.pretty.js:77603`).
    #[error("endereço 0x{addr:04X} + {len} bytes passa dos 256 do espaço de configuração")]
    AddrOutOfRange { addr: u16, len: usize },

    /// O endereço passou do espaço total de 16 bits que o vendor usa para
    /// blocos de atalho e macros (`$A.ShortcutBase = 256`, `MacroBase = 768` —
    /// `re/vendor/bundle.pretty.js:76690`).
    #[error("endereço 0x{addr:04X} + {len} bytes não cabe em 16 bits")]
    AddrOverflow { addr: u16, len: usize },

    /// Perfis vão de 0 a 3 (`Nex profile must be 0..3, got …` —
    /// `re/vendor/bundle.pretty.js:78544`).
    #[error("perfil {0} fora de 0..=3")]
    ProfileOutOfRange(u8),

    /// DPI fora da faixa do sensor (`dpiToEepromValue` devolve `null` —
    /// `re/vendor/bundle.pretty.js:77933`).
    #[error("DPI {value} fora da faixa {min}..={max}")]
    DpiOutOfRange { value: u16, min: u16, max: u16 },

    /// `encodeSlotXY` recusa eixos em classes de escala diferentes
    /// (`i.dpiEx !== a.dpiEx` — `re/vendor/bundle.pretty.js:77887`).
    #[error("DPI de X e Y caem em classes de escala diferentes nesta faixa do sensor")]
    DpiAxesDiffer,

    /// São 8 slots (`Rj = 8` — `re/vendor/bundle.pretty.js:77987`).
    #[error("slot de DPI {0} fora de 0..=7")]
    SlotOutOfRange(u8),

    /// `currentDpi` e `dpiMax` são índices de slot (`must be 0..7` /
    /// `must be 1..8` — `re/vendor/bundle.pretty.js:78116`, `:78128`).
    #[error("{field} = {value} fora de {min}..={max}")]
    SlotIndex {
        field: &'static str,
        value: u8,
        min: u8,
        max: u8,
    },

    /// Só existem sete taxas no código do vendor (`Lj` —
    /// `re/vendor/bundle.pretty.js:77965`).
    #[error("report rate de {hz} Hz não existe nesta família")]
    UnsupportedRate { hz: u32 },

    /// Byte de report rate que não está em `Lj` (`Bj` devolve `null` —
    /// `re/vendor/bundle.pretty.js:78231`).
    #[error("código de report rate 0x{0:02X} desconhecido")]
    UnknownRateCode(u8),

    /// Modo do LED de DPI é 0..=2 (`mode must be 0..2, got …` —
    /// `re/vendor/bundle.pretty.js:78173`).
    #[error("modo de LED de DPI {0} fora de 0..=2")]
    LightMode(u8),

    /// O vendor satura níveis em vez de recusar; aqui recusamos para o chamador
    /// não achar que gravou um valor que a placa nunca vai ler igual.
    #[error("{field} = {value} fora de {min}..={max}")]
    Level {
        field: &'static str,
        value: u8,
        min: u8,
        max: u8,
    },

    /// `SensorMode must be 0 (LP) or 1 (HP)` — `re/vendor/bundle.pretty.js:78489`.
    #[error("modo de sensor {0} fora de 0 (LP) / 1 (HP)")]
    SensorMode(u8),

    /// São 12 teclas na tabela de botões (`keyNo` 0..=11 —
    /// `re/vendor/bundle.pretty.js:79168`).
    #[error("botão {0} fora de 0..=11")]
    ButtonOutOfRange(u8),

    /// O sensor existe na tabela do vendor mas usa um formato de slot que este
    /// codec não implementa (`use6ByteSlot: true` no sensor 3955 —
    /// `re/vendor/bundle.pretty.js:77857`).
    #[error("não implementado: {0}")]
    NotSupported(&'static str),

    /// Campo de macro fora da faixa que o próprio SDK valida antes de chamar o
    /// WASM (`J.keyID`/`J.macroID`/`J.randomDelay`/`J.macro`,
    /// `re/vendor/yxt-mouse-sdk.pretty.js:1291-1345`).
    #[error("macro: {field} = {value} fora de {min}..={max}")]
    MacroRange {
        /// Nome do campo, como o SDK o chama.
        field: &'static str,
        /// Valor recebido.
        value: i64,
        /// Menor valor aceito.
        min: i64,
        /// Maior valor aceito.
        max: i64,
    },

    /// Bloco de macro truncado, com código de evento desconhecido ou com
    /// comprimento que não fecha.
    #[error("bloco de macro: {0}")]
    MacroBlock(&'static str),

    /// O firmware respondeu com o byte de status 1, que o vendor lê como
    /// "este comando não é suportado" (`t.data[1] === 1` —
    /// `re/vendor/bundle.pretty.js:78781`).
    #[error("o dispositivo não suporta este comando (status 1)")]
    Unsupported,

    /// Erro devolvido pela implementação de [`crate::Transport`].
    #[error("transporte: {0}")]
    Transport(String),
}
