//! # ruilianwei-codec
//!
//! Codec do protocolo da pilha 睿联威 (Ruilianwei / RLW), usada pelos EPOMAKER
//! HE60 Lite e HE30 PRO — VID `0x2E3C`, usage page `0xFF1B`, usage 145,
//! report ID 1.
//!
//! Todo o material foi derivado estaticamente do bundle do vendor
//! (`re/vendor/bundle.pretty.js`, o app web/hub que carrega o SDK
//! `hid-manager.min-CQ5mLc9W.js`). Nada aqui abre um dispositivo: os bytes
//! saem por um [`Transport`] implementado por quem tem acesso ao `hidraw`.
//!
//! ## O que está aqui
//!
//! | Módulo | Comando | Conteúdo |
//! |---|---|---|
//! | [`frame`] | — | pacote de 63 bytes, cabeçalho de 5 bytes, resposta |
//! | [`identify`] | `0x01` / `0x0D` | string de produto e bitmap de capacidades |
//! | [`fn_lock`] | `0x0E` | bitmap de teclas bloqueadas na Fn |
//! | [`settings`] | `0x14` | reset de fábrica, Win Lock |
//! | [`keymap`] | `0x18` | 2 camadas × 132 teclas de 4 bytes, 10 páginas de 56 |
//! | [`macros`] | `0x19` | 10 slots de 256 bytes, 5 páginas de 58 |
//! | [`trigger`] | `0x21` | curso/RT, calibração, travel test |
//! | [`report_rate`] | `0x21` | 1000/500/250/125 Hz por divisor |
//! | [`profile`] | `0x21 [5]=0x11/0x12` | perfil ativo (até 4 no HE30 PRO) |
//! | [`advanced_key`] | `0x22` | 40 slots (DKS/MT/TGL/RS) |
//! | [`adc`] | `0x23` | stream de 22 canais |
//! | [`socd`] | `0x24` | 20 slots, 2 páginas, power |
//! | [`shaft`] | `0x25` | tipo de eixo por tecla (132 bytes) |
//! | [`lighting`] | `0x02/0x07/0x08/0x09/0x0A` | efeito com cor, listas, camada custom |
//!
//! ## O que não está aqui
//!
//! Nada do caminho RLW ficou de fora por falta de encoder: a identificação
//! (`0x0D`/`0x01`) está em [`identify`], e as lacunas restantes são de
//! *semântica* de campos, não de comando (ver `PROTOCOL.md` §4).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod adc;
pub mod advanced_key;
pub mod device;
pub mod fn_lock;
pub mod frame;
pub mod identify;
pub mod keymap;
pub mod lighting;
pub mod macro_slot;
pub mod profile;
pub mod report_rate;
pub mod settings;
pub mod shaft;
pub mod socd;
pub mod transport;
pub mod trigger;

pub use frame::{Command, Error, Packet, Response, MAX_PAYLOAD, PACKET_LEN, REPORT_ID};
pub use transport::{LoopbackTransport, Transport, FEATURE_REPORT_LEN};

/// Reexporta o módulo de macro com o nome curto usado na documentação.
pub use macro_slot as macros;

/// Nome do vendor para esta pilha, como aparece nos logs do bundle.
pub const VENDOR_STACK_NAME: &str = "睿联威（RLW）";

/// Versão do SDK declarada no bundle (`UR = "1.1.6"`).
pub const SDK_VERSION: &str = device::PROTOCOL_VERSION;
