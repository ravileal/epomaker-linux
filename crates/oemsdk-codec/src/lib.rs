//! `oemsdk-codec` — codec da família OEM SDK, isto é, os quatro mouses Nex/YXT
//! do catálogo.
//!
//! ## O que a família é (e o que ela não é)
//!
//! Os quatro registros **não compartilham um protocolo**:
//!
//! | registro | vid:pid | quem fala |
//! |---|---|---|
//! | `3554-F515-NexPro` | 13652:62741 | módulo nativo do app, frames de 16 bytes |
//! | `3554-F517-NexPro-2.4G` | 13652:62743 | o mesmo módulo, atrás do receptor |
//! | `b6a4-4000-NexLite` | 46756:16384 | SDK do fornecedor em WebAssembly |
//! | `b6a4-4001-NexLite-24g` | 46756:16385 | o mesmo SDK, modo receptor |
//!
//! O Nex Pro é implementado aqui: `kM` (gerente de protocolo) mais `cj`
//! (transporte), registrados em `re/vendor/bundle.pretty.js:79774` e `:80091`.
//! O Nex LITE é registrado com outro gerente, `MM`, e outro transporte, `ON`
//! (`:81999`), e todo acesso passa por `this.sdk.*` — a API do
//! `assets/yxt-mouse-sdk-Q4YuY2ji.js`, carregado sob demanda em `:80108`. Esse
//! chunk **não está** na árvore extraída e o `sendRawData` do gerente devolve
//! `rawCommandNotSupported` (`:81562`): não há frame visível para o app. Por
//! isso o Nex LITE fica documentado e não implementado, e está em
//! [`UNKNOWNS`].
//!
//! ## O protocolo do Nex Pro, em uma página
//!
//! * **Frame**: 16 bytes, report ID 8 nos dois sentidos
//!   (`re/vendor/bundle.pretty.js:76827`, `:76928`).
//! * **Cabeçalho**: `[cmd, status, addrHI, addrLO, len, payload…]`, payload de
//!   até 10 bytes, `addr` big-endian (`nj`, `:76704`; `rj`, `:76711`).
//! * **Checksum**: `frame[15] = 85 - soma(frame[0..15]) - 8`
//!   (`tj`, `:76697`).
//! * **Sem comando de "configurar X"**: todo ajuste é leitura/escrita de flash
//!   por endereço (`ReadFlashData` / `WriteFlashData`), com o mapa `QA`
//!   (`:76688`) em [`regs`]. Escrita de 1 byte vai em par
//!   `[valor, 85 - valor]` (`writeByteMirrored`, `:77645`).
//! * **Direto versus dongle**: não há campo de alvo. O que muda é a interface
//!   HID que o chamador abre — `usagePage` 0xFF05 no cabo e 0xFF02 atrás do
//!   receptor (`:80066`, `:80081`) — ver [`Transport`].
//!
//! ## Exemplo
//!
//! ```text
//! let mut mouse = Device::new(meu_transporte);      // sensor PAW3395
//! let nivel = mouse.battery()?.percent;
//! mouse.set_polling_rate(Rate::Hz1000)?;
//! mouse.set_dpi_slot(0, Slot { x: 800, y: 800 })?;
//! ```
//!
//! ## O que **não** está estabelecido
//!
//! Em [`UNKNOWNS`], resumido: o framing do Nex LITE (dentro do WASM),
//! significado dos bytes de status além do 1, payload dos quatro comandos que
//! só existem na enumeração, semântica de cinco registradores declarados e não
//! usados, layout dos blocos de atalho e de macro, e a unidade da tensão de
//! bateria.

#![forbid(unsafe_code)]

pub mod buttons;
pub mod dpi;
pub mod error;
pub mod frame;
pub mod lighting;
pub mod opcodes;
pub mod rate;
pub mod regs;
pub mod status;
pub mod transport;
pub mod tuning;

pub use buttons::{Button, Kind};
pub use dpi::{Color, Range, Sensor, Slot};
pub use error::Error;
pub use frame::{checksum, struct_crc, Frame, Request, Response, FRAME_LEN, MAX_PAYLOAD, REPORT_ID};
pub use lighting::{DpiLight, DongleRgb};
pub use opcodes::{status_flags, Cmd};
pub use rate::Rate;
pub use status::{Battery, Identity, Online, Pairing, Profile, StatusPush, Version};
pub use transport::{Device, Transport};
pub use tuning::SensorMode;

/// Fatos que o vendor **não** fixa em lugar nenhum — não invente valores para
/// eles; se precisar, meça no hardware e atualize esta lista.
pub const UNKNOWNS: &[&str] = &[
    "Nex LITE (b6a4:4000 / b6a4:4001): o framing inteiro vive no WASM do SDK do fornecedor \
     (assets/yxt-mouse-sdk-Q4YuY2ji.js, carregado em bundle.pretty.js:80108), chunk ausente da \
     árvore extraída; o registro diz reportId 0, usagePage 0xFF00, usage 1, mas comprimento, \
     cabeçalho e checksum não estão em JS nenhum",
    "byte 1 da resposta: o vendor só interpreta o valor 1 (\"não suportado\"); os outros valores \
     não aparecem em nenhum caminho do bundle",
    "payload e semântica de PCDriverStatus (2), SetDongleRGBBar (24), GetDongleRGBBar (25), \
     SetDongle3RGB (44) e GetDongle3RGB (45): só existem na enumeração XA",
    "registradores declarados e nunca lidos/escritos pelo bundle: DecorLightBase (160), \
     DecorLightSwitch (167), MovingOff (179), WheelDebounceTime (227), DebounceReleaseTime (229)",
    "layout interno dos blocos de atalho (256 + tecla * 32, 32 bytes) além do fato de existirem",
    "layout do bloco de macro (768 + id * 384): 31 bytes de cabeçalho, 5 bytes por evento, 1 byte \
     de rodapé, nome de 30 bytes — a codificação dos eventos não foi decodificada aqui",
    "unidade da tensão de bateria (bytes 7 e 8, big-endian): o vendor exibe o número cru",
    "se o dongle valida o checksum dos frames que encaminha",
    "por que a UI oferece 6 estágios de DPI (dpiConfig.maxStages) e o protocolo tem 8 slots",
    "sensor 3955 usa slot de 6 bytes (use6ByteSlot: true) — formato não implementado",
    "sensores com tabela `values` (3311 e 3335): a codificação não é linear e não foi transcrita",
];

/// Os quatro registros que esta família cobre.
pub const RECORDS: &[&str] = &[
    "3554-F515-NexPro",
    "3554-F517-NexPro-2.4G",
    "b6a4-4000-NexLite",
    "b6a4-4001-NexLite-24g",
];

/// Comandos implementados, pelos nomes do vendor.
pub const COMMANDS_IMPLEMENTED: [Cmd; 17] = Cmd::IMPLEMENTED;

/// Comandos que existem só na enumeração do vendor.
pub const COMMANDS_DOCUMENTED_ONLY: [Cmd; 5] = Cmd::DOCUMENTED_ONLY;
