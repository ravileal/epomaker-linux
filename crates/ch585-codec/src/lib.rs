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
//! Está em [`crate::unsupported`], com a prova de cada item e um frame que
//! devolve [`Error::Unsupported`] em vez de bytes inventados: payload de
//! `SET_LED_PARAM`/`GET_LED_PARAM` (o LED do **mouse**), payload de
//! `RESET_RECEIVER_LED`, handshake de pareamento e validação de checksum no
//! dongle. O LED do **receptor** tem leiaute e está em [`crate::receiver_led`].
//! Os bytes 5/6 de `GET_VERSION_ID` são
//! ambíguos no próprio vendor (duas leituras, ambas expostas em
//! [`info::DeviceInfo`]) e os bytes 4..=6 do cabeçalho são reservados-zero
//! ([`frame::RESERVED_HEADER`]).
//!
//! ## Onda C — famílias sem hardware
//!
//! Esta crate também hospeda os builders puros das famílias vizinhas que usam
//! a mesma casca de 64 bytes com checksum `Bit7`: o bloco magnético/háptico do
//! CH585 ([`magnetic`]), os comandos básicos que faltavam ([`mouse_basic`]), o
//! receptor ([`receiver`]), o Pan1080 ([`pan1080`]) e o transporte 24G
//! ([`relay`]). O RLW ([`rlw`]) e o áudio A5 5A ([`audio`]) têm framing próprio.
//!
//! **Nenhum deles foi exercitado em placa.** O status de todos é
//! `IMPLEMENTADO NÃO TESTADO`; o golden test prova o frame, não o efeito. A
//! blocklist de boot/flash/reset está em [`refusals`] e em
//! [`receiver::REFUSED`], sem nenhuma função que produza os bytes.

#![forbid(unsafe_code)]

pub mod audio;
pub mod buttons;
pub mod dongle;
pub mod dpi;
pub mod error;
pub mod frame;
pub mod info;
pub mod macro_slots;
pub mod magnetic;
pub mod mouse_basic;
pub mod opcodes;
pub mod pan1080;
pub mod performance;
pub mod receiver;
pub mod receiver_led;
pub mod recoil;
pub mod refusals;
pub mod relay;
pub mod report_rate;
pub mod rlw;
pub mod sensor;
pub mod transport;
pub mod unsupported;

pub use buttons::{Action, KEYCODE_LEN, KEY_COUNT};
pub use dongle::{Dongle, DongleStatus};
pub use dpi::{DpiBlock, DpiRange, DpiSlot};
pub use error::Error;
pub use frame::{
    checksum, verify, Frame, Report, BODY_OFFSET, CHECKSUM_INDEX, REPORT_ID, REPORT_LEN,
    RESERVED_HEADER,
};
pub use info::{DeviceInfo, BOOTLOADER_MAGIC, RESET_SETTLE_MS};
pub use magnetic::{
    AxisCalibration, HapticLevel, MagneticParams, PressTravelLevel, ReleaseTravelLevel, RtLevel,
    Side, SideMagnetic, Sides,
};
pub use mouse_basic::AllParams0;
pub use opcodes::Opcode;
pub use pan1080::{MouseOption0, OptionFlags, PanDpiSlot};
pub use performance::{KeyResponse, WHEEL_SIMULATE_MAX_MS, WHEEL_SIMULATE_MIN_MS};
pub use receiver::{ImageRequest, Rect};
pub use receiver_led::{DongleReceiverLed, ReceiverLed};
pub use recoil::{Bullet, Gun};
pub use report_rate::{PollingRate, RatePolicy};
pub use sensor::{
    AngleRange, SensorProfile, ANGLE_TUNE_MAX_DEGREES, ANGLE_TUNE_MIN_DEGREES,
    ANGLE_TUNE_STANDARD_MAX_DEGREES,
};
pub use transport::{Device, Transport};
pub use unsupported::{Unsupported, ALL as UNSUPPORTED};

/// Fatos que o vendor **não** fixa em lugar nenhum — não invente valores para
/// eles; se precisar, meça no hardware e atualize esta lista.
///
/// Cada entrada tem a prova e a recusa tipada em [`crate::unsupported`]; esta
/// lista existe para quem procura por texto, não por API.
pub const UNKNOWNS: &[&str] = &[
    "payload de SET_LED_PARAM (0x17) / GET_LED_PARAM (0x97): só o opcode existe; o protocolo de LED do mouse é null neste gerador",
    "payload de RESET_RECEIVER_LED (0x1A): o SET (0x19) e o GET (0x99) do receptor têm leiaute (ver `receiver_led`), o reset não",
    "handshake de pareamento: a UI chama enterPair/getPairState, e o protocolo do CH585 não define nenhum dos dois",
    "bytes 5 e 6 de GET_VERSION_ID: mode/deviceType ou minor/major de firmware (duas leituras no vendor)",
    "se o dongle valida o checksum dos comandos que encaminha",
    "resposta de SET_*: o vendor não lê nada (waitForResponse: !1)",
];
