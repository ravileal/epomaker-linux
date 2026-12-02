//! Captura de um monitor: detecção de backend, `Grabber` e API pública.
//!
//! A ordem é: portal ScreenCast quando a sessão é Wayland e o portal existe
//! (é o único caminho que vê a tela composta inteira); X11 (`XShmGetImage`)
//! caso contrário ou se o portal falhar. `EPOMAKER_SCREEN_BACKEND=portal|x11`
//! força um dos dois.

pub mod portal;
pub mod x11;

use std::fmt;
use std::time::Duration;

use crate::color::Rgb;
use crate::error::ScreenError;
use crate::screen_frame::{Mosaic, ScreenFrame};

pub use crate::screen_frame::PixelFormat;

/// Backend que de fato capturou o frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// `xdg-desktop-portal` ScreenCast + PipeWire.
    Portal,
    /// X11 `ShmGetImage` (MIT-SHM).
    X11Shm,
    /// X11 `GetImage` (SHM indisponível neste servidor).
    X11Image,
}

impl Backend {
    /// Nome estável para log.
    pub const fn as_str(self) -> &'static str {
        match self {
            Backend::Portal => "xdg-desktop-portal ScreenCast (PipeWire)",
            Backend::X11Shm => "X11 MIT-SHM (XShmGetImage)",
            Backend::X11Image => "X11 GetImage (sem SHM)",
        }
    }
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Qual monitor capturar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// Índice do monitor (0 = primário).
    pub index: usize,
}

impl Monitor {
    /// Monitor primário.
    pub const fn primary() -> Self {
        Monitor { index: 0 }
    }

    /// Monitor pelo índice.
    pub const fn index(index: usize) -> Self {
        Monitor { index }
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Monitor::primary()
    }
}

/// Frame capturado + qual backend o produziu.
#[derive(Clone, Debug)]
pub struct ScreenCapture {
    backend: Backend,
    frame: ScreenFrame,
}

impl ScreenCapture {
    /// Backend usado.
    pub const fn backend(&self) -> Backend {
        self.backend
    }

    /// Frame cru.
    pub const fn frame(&self) -> &ScreenFrame {
        &self.frame
    }

    /// Consome e devolve o frame.
    pub fn into_frame(self) -> ScreenFrame {
        self.frame
    }

    /// Cor média do monitor (a cor que vai no report).
    pub fn average_color(&self) -> Rgb {
        self.frame.average_color()
    }

    /// Mosaico 21×6 — não usado pelo frame atual, ver [`Mosaic`].
    pub fn mosaic_21x6(&self) -> Mosaic {
        self.frame.mosaic_21x6()
    }
}

enum Inner {
    X11(Box<x11::Session>),
    Portal,
}

/// Sessão de captura reutilizável.
///
/// Nada fica rodando em background: para o X11 a conexão é reaproveitada
/// entre grabs; para o portal cada `grab` abre e fecha a sessão (o portal não
/// permite reaproveitar sem persistência).
pub struct Grabber {
    inner: Inner,
    backend: Backend,
    portal_timeout: Duration,
}

impl Grabber {
    /// Abre a captura com o melhor backend disponível.
    pub fn open() -> Result<Self, ScreenError> {
        let forced = std::env::var("EPOMAKER_SCREEN_BACKEND")
            .ok()
            .map(|v| v.to_ascii_lowercase());

        match forced.as_deref() {
            Some("x11") => Self::open_x11(),
            Some("portal") => Ok(Self::open_portal()),
            Some(other) => Err(ScreenError::X11(format!(
                "EPOMAKER_SCREEN_BACKEND={other} inválido (use portal ou x11)"
            ))),
            None => {
                if prefer_portal() && portal::available() {
                    return Ok(Self::open_portal());
                }
                match Self::open_x11() {
                    Ok(g) => Ok(g),
                    Err(x11_err) => {
                        if portal::available() {
                            Ok(Self::open_portal())
                        } else {
                            Err(x11_err)
                        }
                    }
                }
            }
        }
    }

    fn open_x11() -> Result<Self, ScreenError> {
        let session = x11::Session::connect()?;
        Ok(Grabber {
            inner: Inner::X11(Box::new(session)),
            backend: Backend::X11Shm,
            portal_timeout: portal::DEFAULT_TIMEOUT,
        })
    }

    fn open_portal() -> Self {
        Grabber {
            inner: Inner::Portal,
            backend: Backend::Portal,
            portal_timeout: portal::DEFAULT_TIMEOUT,
        }
    }

    /// Backend escolhido na abertura. Para X11 o valor exato (SHM ou GetImage)
    /// aparece em [`ScreenCapture::backend`] depois do primeiro grab.
    pub const fn backend(&self) -> Backend {
        self.backend
    }

    /// Captura um frame do monitor.
    pub fn grab(&mut self, monitor: Monitor) -> Result<ScreenCapture, ScreenError> {
        match &self.inner {
            Inner::X11(session) => {
                let (backend, frame) = session.grab(monitor)?;
                self.backend = backend;
                Ok(ScreenCapture { backend, frame })
            }
            Inner::Portal => match portal::capture(monitor, self.portal_timeout) {
                Ok(frame) => Ok(ScreenCapture { backend: Backend::Portal, frame }),
                Err(portal_err) => {
                    // Portal recusou (interface ausente, diálogo negado, sem
                    // frame): troca em definitivo para X11 em vez de falhar.
                    let session = x11::Session::connect().map_err(|x11_err| ScreenError::AllBackends {
                        portal: portal_err.to_string(),
                        x11: x11_err.to_string(),
                    })?;
                    let (backend, frame) = session.grab(monitor)?;
                    self.inner = Inner::X11(Box::new(session));
                    self.backend = backend;
                    Ok(ScreenCapture { backend, frame })
                }
            },
        }
    }
}

fn prefer_portal() -> bool {
    matches!(
        std::env::var("XDG_SESSION_TYPE").unwrap_or_default().as_str(),
        "wayland"
    ) || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Captura um frame de `monitor` com o melhor backend disponível.
pub fn capture(monitor: Monitor) -> Result<ScreenCapture, ScreenError> {
    Grabber::open()?.grab(monitor)
}

/// Cor média do monitor — a API principal deste crate.
///
/// Abre a captura, lê um frame, reduz e devolve; não abre HID nem deixa nada
/// rodando.
pub fn capture_average_color(monitor: Monitor) -> Result<Rgb, ScreenError> {
    Ok(capture(monitor)?.average_color())
}

/// Descreve o backend que seria usado, sem capturar (não abre diálogo).
pub fn detect_backend() -> Backend {
    match std::env::var("EPOMAKER_SCREEN_BACKEND").ok().as_deref() {
        Some("x11") => Backend::X11Shm,
        Some("portal") => Backend::Portal,
        _ if prefer_portal() && portal::available() => Backend::Portal,
        _ => Backend::X11Shm,
    }
}
