//! Erros de validação de bytes. Nada aqui abre HID nem depende de estado do
//! aparelho: são as recusas que o builder devolve antes de qualquer envio.

/// Falha ao montar ou interpretar um frame da família Pan1080.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// O frame montado tem de caber nos 64 bytes do feature report.
    #[error("frame de {0} bytes fora de 9..=64")]
    FrameLength(usize),

    /// O cabeçalho vai nos bytes 1..=6; o byte 7 é o checksum.
    #[error("cabeçalho de {got} bytes não cabe em {max}")]
    HeaderTooLong {
        /// Bytes recebidos.
        got: usize,
        /// Máximo do cabeçalho.
        max: usize,
    },

    /// O corpo começa no byte 8 e vai até 63 (56 bytes).
    #[error("corpo de {got} bytes não cabe em {max}")]
    BodyTooLong {
        /// Bytes recebidos.
        got: usize,
        /// Máximo do corpo.
        max: usize,
    },

    /// Perfis são 0..=7 (o bloco de opções tem oito slots de perfil).
    #[error("perfil {0} fora de 0..=7")]
    ProfileOutOfRange(u8),

    /// Página de um bloco paginado (keymap, macro, recuo) fora do laço do
    /// vendor.
    #[error("página {page} fora de 0..={max}")]
    PageOutOfRange {
        /// Página recebida.
        page: u8,
        /// Maior página aceita.
        max: u8,
    },

    /// Valor de um campo fora da faixa que o vendor valida no setter.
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

    /// O byte 7 não é `0xFF - soma(bytes 0..7)`.
    #[error("checksum 0x{found:02X} no byte 7, esperado 0x{expected:02X}")]
    Checksum {
        /// Checksum calculado.
        expected: u8,
        /// Byte encontrado.
        found: u8,
    },

    /// O primeiro byte da resposta não é o eco do opcode pedido.
    #[error("resposta começa com 0x{found:02X}, esperado o eco de 0x{expected:02X}")]
    UnexpectedOpcode {
        /// Opcode esperado.
        expected: u8,
        /// Byte encontrado.
        found: u8,
    },

    /// Resposta curta ou com contagem de DPI impossível.
    #[error("resposta malformada: {0}")]
    Malformed(&'static str),
}
