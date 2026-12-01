//! # epomaker-hw
//!
//! Ponte entre o orquestrador reversível (`epomaker-ops`) e o hardware real:
//! [`HidKeyboard`] implementa [`epomaker_ops::Keyboard`] sobre
//! [`epomaker_hid::Transport`], montando cada frame com `royuan-codec`.
//!
//! Três decisões que valem para todo o crate:
//!
//! * **Nenhum opcode por USB ID.** A família vem do registro do fornecedor;
//!   os seis números vêm de `protocol_variants::resolve` e uma resolução
//!   ambígua é erro de abertura, não um palpite.
//! * **Recusa antes do frame.** Endereço fora da grade (slots 126/127 do
//!   yc500) e página ausente falham sem enviar nada.
//! * **Teste sem HID.** O trait [`FeatureTransport`] permite provar o
//!   mapeamento frame→operação com um dublê; nenhum teste abre `/dev/hidraw`.

pub mod error;
pub mod keyboard;
pub mod opcodes;
pub mod transport;

pub use error::HwError;
pub use keyboard::{slot_write_opcode, HidKeyboard};
pub use opcodes::{scope_for, HidOpcodes, REQUIRED};
pub use transport::FeatureTransport;
