//! `ch585-codec` — codec do family ROYUAN CH585 8 kHz (mouses EPOMAKER e o
//! dongle deles).
//!
//! Esta crate só monta e interpreta bytes. Nada aqui abre HID, nada aqui
//! adivinha modelo: quem tem o dispositivo escolhe a faixa de DPI e a política
//! de report rate.
//!
//! ## O que está estabelecido (e onde)
//!
//! * **Relatório**: feature report de 64 bytes, report ID 0, nos dois sentidos
//!   (`re/vendor/bundle.pretty.js:3549`, `:3569`; `reportId: 0` em cada modelo
//!   CH585, p.ex. `:76494`).
//! * **Checksum**: `frame[7] = 0xFF - (soma(frame[0..7]) & 0xFF)`
//!   (`buildPacket` com `{startIndex:0, endIndex:7, checksumIndex:7}`,
//!   `:38522`).
//! * **Cabeçalho/corpo**: `[op, args..., checksum, 0..0, corpo a partir do 8]`
//!   (`:75940` para DPI, `:42199` para macro).
//! * **Endereçamento direto vs dongle**: no cabo o frame vai cru; atrás do
//!   receptor 2.4G o mesmo frame é embrulhado em `F6` (trava alvo 5), `F7`
//!   (status) e `FC` (busca resposta) — [`Dongle`] implementa isso como um
//!   [`Transport`].
//! * **Nomes**: `Gk`/`Kk` do vendor (`:73818`, `:73821`), reexportados em
//!   [`Opcode::vendor_name`].
//!
//! ## Exemplo
//!
//! ```text
//! // um transporte qualquer que fale feature report de 64 bytes
//! let mut mouse = Device::new(meu_transporte);
//! mouse.set_polling_rate(PollingRate::Hz8000)?;   // erro em política Standard
//! let bloco = mouse.dpi(0)?;
//! ```
//!
//! O caminho atrás do dongle é o mesmo código, com um adaptador:
//!
//! ```text
//! let mut mouse = Device::new(Dongle::new(meu_transporte));
//! ```
//!
//! ## O que **não** está estabelecido
//!
//! Está listado no README e em [`UNKNOWNS`]; em resumo: payload de LED,
//! handshake de pareamento (a UI existe, o opcode não), semântica dos bytes 5/6
//! de `GET_VERSION_ID`, e os campos 4..7 do cabeçalho em comandos de escrita.

#![forbid(unsafe_code)]

pub mod dongle;
pub mod dpi;
pub mod error;
pub mod frame;
pub mod info;
pub mod macro_slots;
pub mod opcodes;
pub mod report_rate;
pub mod transport;

pub use dongle::{Dongle, DongleStatus};
pub use dpi::{DpiBlock, DpiRange, DpiSlot};
pub use error::Error;
pub use frame::{checksum, Frame, Report, BODY_OFFSET, CHECKSUM_INDEX, REPORT_ID, REPORT_LEN};
pub use info::{DeviceInfo, BOOTLOADER_MAGIC};
pub use opcodes::Opcode;
pub use report_rate::{PollingRate, RatePolicy};
pub use transport::{Device, Transport};

/// Fatos que o vendor **não** fixa em lugar nenhum — não invente valores para
/// eles; se precisar, meça no hardware e atualize esta lista.
pub const UNKNOWNS: &[&str] = &[
    "payload de SET_LED_PARAM (0x17) / GET_LED_PARAM (0x97): só o opcode existe",
    "payload de SET_RECEIVER_LED (0x19) / RESET_RECEIVER_LED (0x1A) / GET_RECEIVER_LED (0x99)",
    "handshake de pareamento: a UI chama enterPair/getPairState, nenhum opcode implementado",
    "bytes 5 e 6 de GET_VERSION_ID: mode/deviceType ou minor/major de firmware",
    "significado dos bytes 4..6 do cabeçalho nos comandos SET (o vendor manda zero)",
    "se o dongle valida o checksum dos comandos que encaminha",
    "resposta de SET_*: o vendor não lê nada (waitForResponse: !1)",
];
