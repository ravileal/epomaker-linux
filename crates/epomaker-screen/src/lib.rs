//! Tela → cor média → frame de cor de tela `0x1400` para teclados Epomaker.
//!
//! Duas partes independentes:
//!
//! * **captura** ([`capture`], [`capture_average_color`], [`Grabber`]) — pega um
//!   frame de um monitor pelo `xdg-desktop-portal` ScreenCast (ashpd + PipeWire)
//!   ou, como alternativa, por X11 `XShmGetImage`, decidido em runtime. O
//!   backend usado fica em [`ScreenCapture::backend`].
//! * **frame** ([`Frame`]) — monta o report de 64 (ou 65) bytes que carrega a
//!   cor, byte a byte conforme `re/analysis/features-stream/REPORT.md`.
//!
//! Este crate **não abre HID**: entrega o buffer pronto. A fiação com
//! `epomaker-hid`/CLI é de outro crate.
//!
//! ```no_run
//! use epomaker_screen::{capture_average_color, Frame, Monitor};
//!
//! # fn main() -> Result<(), epomaker_screen::ScreenError> {
//! let rgb = capture_average_color(Monitor::primary())?;
//! let frame = Frame::from_color(rgb);
//! println!("{} -> {} ({} bytes)", rgb, frame, frame.len());
//! # Ok(())
//! # }
//! ```
//!
//! ## Por que a palavra de comando é `0x0114` e não `0x1400`
//!
//! O fornecedor guarda `0x1400` e a flag `0x01`, mas o builder legado relê o
//! u16 um byte à frente (`cmd+0x21`), o que coloca `0x14` no byte baixo e
//! `0x01` no alto. Ver [`frame::WIRE_WORD`].

#![forbid(unsafe_op_in_unsafe_fn)]

pub mod capture;
pub mod color;
pub mod error;
pub mod frame;
pub mod screen_frame;

pub use capture::{
    capture, capture_average_color, detect_backend, Backend, Grabber, Monitor, PixelFormat,
    ScreenCapture,
};
pub use color::Rgb;
pub use error::ScreenError;
pub use frame::{ChecksumMode, Frame, TransportKind};
pub use screen_frame::{Mosaic, ScreenFrame};

/// Alias para [`Frame`], com o nome usado na descrição da tarefa.
pub type ReportFrame = Frame;
