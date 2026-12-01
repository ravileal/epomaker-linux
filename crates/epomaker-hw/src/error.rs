//! Falhas do adaptador.
//!
//! Toda recusa acontece **antes** de qualquer frame de escrita sair: dispositivo
//! fora do catálogo, família sem driver, coleção de configuração ausente e
//! opcode ambíguo são erros de abertura, não de meio de escrita.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum HwError {
    /// O par USB não existe no catálogo embutido do fornecedor.
    #[error("{vendor_id:04x}:{product_id:04x} não está no catálogo de dispositivos")]
    NotInCatalog { vendor_id: u16, product_id: u16 },

    /// Existe no catálogo, mas o stack não é ROYUAN yc500/gen2.
    #[error("{vendor_id:04x}:{product_id:04x} é {stack}, que este adaptador não dirige")]
    UnsupportedStack {
        vendor_id: u16,
        product_id: u16,
        stack: String,
    },

    /// O registro não declara usage page/usage da coleção de configuração.
    #[error(
        "{vendor_id:04x}:{product_id:04x} não declara a coleção de configuração (usage page/usage)"
    )]
    MissingCollection { vendor_id: u16, product_id: u16 },

    /// `protocol_variants::resolve` recusou porque o escopo não fixa o número.
    #[error("opcode ambíguo para {command} em {scope}: {candidates} — fixe a variante; nada foi escrito")]
    AmbiguousVariant {
        scope: String,
        command: String,
        candidates: String,
    },

    /// O escopo de protocolo não existe.
    #[error("escopo de protocolo desconhecido: {0}")]
    UnknownVariant(String),

    /// O escopo existe mas não define o comando exigido.
    #[error("{command} não existe no escopo {scope}")]
    UnknownCommand { scope: String, command: String },

    /// A tabela resolvida não bate com o que `royuan-codec` transmite.
    #[error(
        "o escopo {scope} resolve {command} para {opcode:#04x}, mas {family} transmite {expected:#04x}"
    )]
    OpcodeDivergence {
        scope: String,
        command: String,
        opcode: u8,
        family: String,
        expected: u8,
    },

    /// Falha de transporte devolvida pelo `epomaker-hid`.
    #[error("transporte: {0}")]
    Transport(String),

    /// O dispositivo respondeu menos bytes que o esperado.
    #[error("resposta curta: {got} bytes, esperado {expected}")]
    ShortRead { got: usize, expected: usize },

    /// A resposta não ecoou o opcode pedido (ou não veio).
    #[error("o dispositivo não respondeu ao opcode {opcode:#04x}")]
    NoReply { opcode: u8 },

    /// Endereço fora da grade desta família.
    #[error("{0} não é endereçável nesta família")]
    Unaddressable(String),

    /// Erro bruto de HID ao abrir a coleção.
    #[error("{0}")]
    Hid(#[from] epomaker_hid::Error),
}

impl From<HwError> for epomaker_ops::OpError {
    fn from(err: HwError) -> Self {
        match err {
            HwError::ShortRead { got, expected } => epomaker_ops::OpError::ShortRead {
                region: "resposta HID".to_string(),
                got,
                expected,
            },
            HwError::Unaddressable(region) => epomaker_ops::OpError::Unaddressable {
                region,
                reason: "o adaptador recusou o endereço antes de montar o frame".to_string(),
            },
            other => epomaker_ops::OpError::Transport(other.to_string()),
        }
    }
}
