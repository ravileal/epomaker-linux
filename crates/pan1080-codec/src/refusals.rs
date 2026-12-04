//! Blocklist: os dois opcodes que o crate **não** monta.
//!
//! Não existe função que devolva `0x02` ou `0xD6`, e o golden test percorre
//! [`crate::COMMANDS`] para provar que nenhum builder declara um deles. A
//! escolha é política, não técnica: os bytes são triviais, o efeito não é
//! reversível com o backup que este workspace faz.

/// `FEA_CMD_SET_RESERT` (`0x02`) — reinicia a MCU do mouse.
///
/// `reset=async(t=!0)=>{ ... sendMsg(new Uint8Array([FEA_CMD_SET_RESERT])) }`
/// (`fde61d29.js:1@11838`). O vendor espera ACK e dorme.
pub const SET_MCU_RESET: u8 = 0x02;

/// `FEA_CMD_SET_WANGBA_RESET` (`0xD6`) — restaura a configuração de fábrica.
///
/// `getWangBaReset` (`210f50c8.js:1@169`) monta `new Uint8Array(1)` e pede
/// resposta no byte 1. Apesar do nome, é reset de fábrica.
pub const SET_FACTORY_RESET: u8 = 0xD6;

/// Uma recusa, com o motivo escrito.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// Opcode recusado.
    pub opcode: u8,
    /// Constante do vendor.
    pub command: &'static str,
    /// Por que não há caminho de envio.
    pub reason: &'static str,
    /// Onde está a prova nos bytes do vendor.
    pub source: &'static str,
}

/// As duas recusas.
pub const REFUSED: &[Refusal] = &[
    Refusal {
        opcode: SET_MCU_RESET,
        command: "FEA_CMD_SET_RESERT",
        reason: "reinicia a MCU; fora de escopo por política, não por falta de bytes",
        source: "fde61d29.js:1@11838",
    },
    Refusal {
        opcode: SET_FACTORY_RESET,
        command: "FEA_CMD_SET_WANGBA_RESET",
        reason: "restaura a configuração de fábrica; irreversível com o backup atual",
        source: "210f50c8.js:1@169",
    },
];

/// `true` quando o opcode tem recusa declarada.
pub fn is_refused(opcode: u8) -> bool {
    REFUSED.iter().any(|refusal| refusal.opcode == opcode)
}
