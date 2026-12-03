//! Lista central das recusas da onda — opcodes que esta crate **não** monta.
//!
//! Cada entrada é dado, não caminho de envio: não existe função que produza
//! esses bytes. A lista serve ao relatório e ao teste, para que a decisão
//! apareça sem precisar procurar comentário em cada módulo.
//!
//! Fonte dos bytes: `docs/PROTOCOL-MAP.md` §6 (fora de escopo por decisão do
//! usuário) e os chunks citados em cada entrada.

/// Um opcode deliberadamente ausente do codec.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// Família a que o opcode pertence.
    pub family: &'static str,
    /// Opcode no byte 0 (ou `None` para o bloco de OTA sem opcode).
    pub opcode: Option<u8>,
    /// Nome do vendor.
    pub command: &'static str,
    /// Por que não há builder.
    pub reason: &'static str,
}

/// Todas as recusas desta onda.
pub const ALL: &[Refusal] = &[
    Refusal {
        family: "Pan1080 · mouse",
        opcode: Some(0x02),
        command: "FEA_CMD_SET_RESERT",
        reason: "reinicia a MCU (fde61d29.js@11884) — reset fora de escopo",
    },
    Refusal {
        family: "Pan1080 · mouse",
        opcode: Some(0xD6),
        command: "FEA_CMD_SET_WANGBA_RESET",
        reason: "reset de fábrica (210f50c8.js@242) — fora de escopo",
    },
    Refusal {
        family: "CH585 · receptor",
        opcode: Some(0x30),
        command: "SET_OLEDBOOTLOADER",
        reason: "entra no bootloader da tela (c020f657e.js:10) — risco de brick",
    },
    Refusal {
        family: "CH585 · receptor",
        opcode: Some(0x31),
        command: "SET_OLEDBOOTSTART",
        reason: "inicia a gravação da tela (c020f657e.js:12) — risco de brick",
    },
    Refusal {
        family: "CH585 · receptor",
        opcode: Some(0x32),
        command: "SETTFTFLASHDATA",
        reason: "grava a flash da tela (c020f657e.js:55) — risco de brick",
    },
    Refusal {
        family: "CH585 · receptor",
        opcode: Some(0xB0),
        command: "GET_OLEDBOOTLOADER",
        reason: "confirma boot da tela (c020f657e.js:11)",
    },
    Refusal {
        family: "CH585 · receptor",
        opcode: Some(0xB1),
        command: "GET_OLEDBOOTCHECKSUM",
        reason: "checksum do firmware da tela (c020f657e.js:13)",
    },
    Refusal {
        family: "CH585 · receptor",
        opcode: Some(0xB2),
        command: "GETTFTFLASHDATA",
        reason: "prepara a gravação da flash da tela (c020f657e.js:56)",
    },
    Refusal {
        family: "transporte · 24G/dongle",
        opcode: Some(0x7F),
        command: "ENTER_BOOTLOADER_USB",
        reason: "bootloader USB, 7F 55 AA 55 AA (index.e985458e.js boot_usb)",
    },
    Refusal {
        family: "transporte · 24G/dongle",
        opcode: Some(0xF8),
        command: "ENTER_BOOTLOADER_RF",
        reason: "bootloader de RF, F8 55 AA 55 AA (index.e985458e.js boot_rf)",
    },
    Refusal {
        family: "transporte · 24G/dongle",
        opcode: Some(0xBA),
        command: "OTA",
        reason: "entrada de OTA/atualização de firmware — fora de escopo",
    },
    Refusal {
        family: "睿联威 · RLW",
        opcode: Some(0x0B),
        command: "enterBootloader",
        reason: "entra no bootloader (hid-manager.pretty.js:1507-1513) — sem caminho de envio",
    },
];

/// `true` se a família+opcode está na lista.
pub fn contains(family: &str, opcode: u8) -> bool {
    ALL.iter()
        .any(|entry| entry.family == family && entry.opcode == Some(opcode))
}
