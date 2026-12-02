//! Backend X11: `XShmGetImage` (MIT-SHM) com queda para `GetImage`.
//!
//! Funciona tanto num Xorg puro quanto no XWayland do Plasma. No XWayland o
//! root window só contém janelas X11 — o que é o esperado para um cliente X.

use std::os::fd::{AsRawFd, OwnedFd};

use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};
use x11rb::rust_connection::RustConnection;

use crate::capture::{Backend, Monitor};
use crate::error::ScreenError;
use crate::screen_frame::{PixelFormat, ScreenFrame};

/// Um retângulo de root window, em coordenadas de root.
#[derive(Clone, Copy, Debug)]
struct Rect {
    x: i16,
    y: i16,
    w: u16,
    h: u16,
}

impl Rect {
    fn bytes(&self) -> u32 {
        self.w as u32 * self.h as u32 * 4
    }

    fn width(&self) -> u32 {
        self.w as u32
    }

    fn height(&self) -> u32 {
        self.h as u32
    }

    fn stride(&self) -> usize {
        self.w as usize * 4
    }
}

/// Conexão X11 viva, reutilizável entre grabs (o processo continua sendo
/// "comando e sai": nada fica residente).
pub struct Session {
    conn: RustConnection,
    screen_num: usize,
}

impl Session {
    /// Abre a conexão usando `DISPLAY`/`XAUTHORITY` do ambiente.
    pub fn connect() -> Result<Self, ScreenError> {
        let (conn, screen_num) = x11rb::connect(None).map_err(|e| ScreenError::X11(format!("conexão: {e}")))?;
        Ok(Session { conn, screen_num })
    }

    fn root(&self) -> x11rb::protocol::xproto::Window {
        self.conn.setup().roots[self.screen_num].root
    }

    /// Captura o monitor pedido, preferindo SHM.
    pub fn grab(&self, monitor: Monitor) -> Result<(Backend, ScreenFrame), ScreenError> {
        let root = self.root();
        let rect = self.monitor_rect(root, monitor)?;

        match self.grab_shm(root, rect) {
            Ok(frame) => Ok((Backend::X11Shm, frame)),
            Err(shm_err) => match self.grab_image(root, rect) {
                Ok(frame) => Ok((Backend::X11Image, frame)),
                Err(img_err) => Err(ScreenError::X11(format!(
                    "XShmGetImage falhou ({shm_err}); GetImage falhou ({img_err})"
                ))),
            },
        }
    }

    fn monitor_rect(&self, root: u32, monitor: Monitor) -> Result<Rect, ScreenError> {
        let screen = &self.conn.setup().roots[self.screen_num];
        let whole = Rect {
            x: 0,
            y: 0,
            w: screen.width_in_pixels,
            h: screen.height_in_pixels,
        };

        // RandR 1.5 lista os monitores lógicos (no XWayland, os outputs do
        // compositor). Se a extensão não existir, cai para o root inteiro.
        if let Ok(cookie) = self.conn.randr_query_version(1, 5) {
            if cookie.reply().is_ok() {
                if let Ok(cookie) = self.conn.randr_get_monitors(root, true) {
                    if let Ok(reply) = cookie.reply() {
                        let available = reply.monitors.len();
                        if available > 0 {
                            let Some(m) = reply.monitors.get(monitor.index) else {
                                return Err(ScreenError::MonitorOutOfRange {
                                    requested: monitor.index,
                                    available,
                                });
                            };
                            return Ok(Rect { x: m.x, y: m.y, w: m.width, h: m.height });
                        }
                    }
                }
            }
        }

        if monitor.index == 0 {
            Ok(whole)
        } else {
            Err(ScreenError::MonitorOutOfRange { requested: monitor.index, available: 1 })
        }
    }

    /// Caminho rápido: o servidor escreve direto num segmento compartilhado.
    fn grab_shm(&self, root: u32, rect: Rect) -> Result<ScreenFrame, ScreenError> {
        let size = rect.bytes();
        let seg = self
            .conn
            .generate_id()
            .map_err(|e| ScreenError::X11(format!("id do segmento: {e}")))?;

        let cookie = self
            .conn
            .shm_create_segment(seg, size, false)
            .map_err(|e| ScreenError::X11(format!("ShmCreateSegment: {e}")))?;
        let reply = cookie
            .reply()
            .map_err(|e| ScreenError::X11(format!("ShmCreateSegment reply: {e}")))?;

        let fd: OwnedFd = reply.shm_fd;

        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size as usize,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            let _ = self.conn.shm_detach(seg);
            return Err(ScreenError::X11("mmap do segmento SHM falhou".into()));
        }

        let result = (|| {
            self.conn
                .shm_get_image(root, rect.x, rect.y, rect.w, rect.h, !0, 2, seg, 0)
                .map_err(|e| ScreenError::X11(format!("ShmGetImage: {e}")))?
                .reply()
                .map_err(|e| ScreenError::X11(format!("ShmGetImage reply: {e}")))?;

            let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, size as usize) };
            ScreenFrame::new(rect.width(), rect.height(), rect.stride(), PixelFormat::Bgrx, slice.to_vec())
        })();

        unsafe {
            libc::munmap(ptr, size as usize);
        }
        let _ = self.conn.shm_detach(seg);
        result
    }

    /// Caminho de compatibilidade: a imagem volta pela conexão.
    fn grab_image(&self, root: u32, rect: Rect) -> Result<ScreenFrame, ScreenError> {
        let reply = self
            .conn
            .get_image(ImageFormat::Z_PIXMAP, root, rect.x, rect.y, rect.w, rect.h, !0)
            .map_err(|e| ScreenError::X11(format!("GetImage: {e}")))?
            .reply()
            .map_err(|e| ScreenError::X11(format!("GetImage reply: {e}")))?;

        if reply.depth != 24 && reply.depth != 32 {
            return Err(ScreenError::X11(format!(
                "profundidade {} não suportada (esperado 24/32)",
                reply.depth
            )));
        }

        ScreenFrame::new(
            rect.width(),
            rect.height(),
            rect.stride(),
            PixelFormat::Bgrx,
            reply.data,
        )
    }
}
