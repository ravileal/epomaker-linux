//! Backend xdg-desktop-portal `ScreenCast` (ashpd) + PipeWire.
//!
//! O fluxo é o de um cliente de captura normal: pede uma sessão de ScreenCast
//! com fonte `MONITOR`, escolhe o stream do monitor pedido, recebe o fd do
//! remote PipeWire e puxa **um** buffer. A sessão é fechada ao fim da função —
//! nada fica residente.
//!
//! Em desktops que exigem consentimento (KDE, GNOME), a chamada `Start`
//! apresenta o diálogo do portal; sem aprovação ela termina em erro e o
//! chamador pode cair para o X11.

use std::cell::RefCell;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::time::Duration;

use ashpd::desktop::screencast::{
    CursorMode, Screencast, SelectSourcesOptions, SourceType, StartCastOptions,
};
use ashpd::desktop::PersistMode;
use pipewire as pw;
use pw::spa;

use crate::capture::Monitor;
use crate::error::ScreenError;
use crate::screen_frame::{PixelFormat, ScreenFrame};

/// Prazo padrão para o usuário aprovar o diálogo e o primeiro frame chegar.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// O serviço `org.freedesktop.portal.Desktop` está no barramento da sessão **e**
/// expõe a interface `ScreenCast`?
///
/// Não abre diálogo: cria e derruba uma sessão de portal sem `SelectSources`
/// (o `CreateSession` falha com `UnknownInterface` quando o backend do portal
/// não implementa ScreenCast — caso do `xdg-desktop-portal-gtk`).
pub fn available() -> bool {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return false;
    };
    rt.block_on(async {
        let Ok(conn) = zbus::Connection::session().await else {
            return false;
        };
        let reply = conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &("org.freedesktop.portal.Desktop",),
            )
            .await;
        let owned = match reply {
            Ok(msg) => msg.body().deserialize::<bool>().unwrap_or(false),
            Err(_) => false,
        };
        if !owned {
            return false;
        }

        let Ok(proxy) = Screencast::new().await else {
            return false;
        };
        proxy.create_session(Default::default()).await.is_ok()
    })
}

/// Captura um frame pelo portal.
///
/// `timeout` limita tanto a resposta do diálogo quanto a espera pelo primeiro
/// buffer do PipeWire.
pub fn capture(monitor: Monitor, timeout: Duration) -> Result<ScreenFrame, ScreenError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ScreenError::Portal(format!("runtime tokio: {e}")))?;

    rt.block_on(async move { capture_inner(monitor, timeout).await })
}

async fn capture_inner(monitor: Monitor, timeout: Duration) -> Result<ScreenFrame, ScreenError> {
    let proxy = Screencast::new()
        .await
        .map_err(|e| ScreenError::Portal(format!("abrir interface: {e}")))?;

    let session = proxy
        .create_session(Default::default())
        .await
        .map_err(|e| ScreenError::Portal(format!("CreateSession: {e}")))?;

    proxy
        .select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_cursor_mode(CursorMode::HIDDEN)
                .set_sources(SourceType::MONITOR)
                .set_multiple(false)
                .set_persist_mode(PersistMode::DoNot),
        )
        .await
        .map_err(|e| ScreenError::Portal(format!("SelectSources: {e}")))?;

    let start = tokio::time::timeout(
        timeout,
        proxy.start(&session, None, StartCastOptions::default()),
    )
    .await
    .map_err(|_| {
        ScreenError::Portal(format!(
            "o portal não respondeu ao diálogo em {}s (precisa de aprovação interativa)",
            timeout.as_secs()
        ))
    })?
    .map_err(|e| ScreenError::Portal(format!("Start: {e}")))?;

    let response = start
        .response()
        .map_err(|e| ScreenError::Portal(format!("resposta do Start: {e}")))?;

    let streams = response.streams();
    let available = streams.len();
    let stream = streams.get(monitor.index).ok_or(ScreenError::MonitorOutOfRange {
        requested: monitor.index,
        available,
    })?;

    let node_id = stream.pipe_wire_node_id();
    let size = stream.size();

    let fd = proxy
        .open_pipe_wire_remote(&session, Default::default())
        .await
        .map_err(|e| ScreenError::Portal(format!("OpenPipeWireRemote: {e}")))?;

    // A sessão do portal precisa continuar viva enquanto o stream é lido;
    // `session` só cai no fim desta função.
    grab_frame(fd, node_id, size, timeout)
}

#[derive(Default)]
struct StreamState {
    mainloop: Option<pw::main_loop::MainLoopRc>,
    format: Option<(spa::param::video::VideoFormat, u32, u32)>,
    buffer: Option<(usize, Vec<u8>)>,
}

fn grab_frame(
    fd: OwnedFd,
    node_id: u32,
    hint: Option<(i32, i32)>,
    timeout: Duration,
) -> Result<ScreenFrame, ScreenError> {
    pw::init();

    let mainloop = pw::main_loop::MainLoopRc::new(None)
        .map_err(|e| ScreenError::Portal(format!("pipewire main loop: {e}")))?;
    let context = pw::context::ContextRc::new(&mainloop, None)
        .map_err(|e| ScreenError::Portal(format!("pipewire context: {e}")))?;
    let core = context
        .connect_fd_rc(fd, None)
        .map_err(|e| ScreenError::Portal(format!("conectar ao remote PipeWire: {e}")))?;

    let state = Rc::new(RefCell::new(StreamState {
        mainloop: Some(mainloop.clone()),
        ..Default::default()
    }));

    let props = pw::properties::properties! {
        *pw::keys::MEDIA_TYPE => "Video",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Screen",
    };

    let stream = pw::stream::StreamRc::new(core, "epomaker-screen", props)
        .map_err(|e| ScreenError::Portal(format!("criar stream: {e}")))?;

    let listener = stream
        .add_local_listener_with_user_data(state.clone())
        .param_changed(|_, state, id, param| {
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let Some(param) = param else { return };
            let mut info = spa::param::video::VideoInfoRaw::default();
            if info.parse(param).is_err() {
                return;
            }
            let size = info.size();
            state.borrow_mut().format = Some((info.format(), size.width, size.height));
        })
        .process(|stream, state| {
            if let Some(mut buffer) = stream.dequeue_buffer() {
                if let Some(data) = buffer.datas_mut().first_mut() {
                    let chunk = data.chunk();
                    let stride = chunk.stride();
                    let size = chunk.size() as usize;
                    if let Some(slice) = data.data() {
                        let len = size.min(slice.len());
                        state.borrow_mut().buffer = Some((stride.max(0) as usize, slice[..len].to_vec()));
                    }
                }
                if let Some(mainloop) = state.borrow().mainloop.clone() {
                    mainloop.quit();
                }
            }
        })
        .register()
        .map_err(|e| ScreenError::Portal(format!("listener do stream: {e}")))?;

    let timer = mainloop.loop_().add_timer({
        let mainloop = mainloop.clone();
        move |_| mainloop.quit()
    });
    timer
        .update_timer(Some(timeout), None)
        .into_result()
        .map_err(|e| ScreenError::Portal(format!("timer do pipewire: {e:?}")))?;

    stream
        .connect(
            spa::utils::Direction::Input,
            Some(node_id),
            pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
            &mut [],
        )
        .map_err(|e| ScreenError::Portal(format!("conectar stream ao nó {node_id}: {e}")))?;

    mainloop.run();

    drop(timer);
    drop(listener);
    drop(stream);

    let state = state.borrow();
    let Some((stride, data)) = state.buffer.as_ref() else {
        return Err(ScreenError::Timeout(timeout));
    };

    let (format, width, height) = match state.format {
        Some(v) => v,
        None => {
            let (w, h) = match hint {
                Some((w, h)) if w > 0 && h > 0 => (w as u32, h as u32),
                _ => {
                    let stride = *stride;
                    return Err(ScreenError::InvalidFrame(format!(
                        "stream sem formato e sem tamanho (stride {stride}, {} bytes)",
                        data.len()
                    )));
                }
            };
            (spa::param::video::VideoFormat::BGRx, w, h)
        }
    };

    let pixel_format = match format {
        f if f == spa::param::video::VideoFormat::BGRx => PixelFormat::Bgrx,
        f if f == spa::param::video::VideoFormat::RGBx => PixelFormat::Rgbx,
        f if f == spa::param::video::VideoFormat::RGBA => PixelFormat::Rgba,
        f if f == spa::param::video::VideoFormat::BGRA => PixelFormat::Bgra,
        other => {
            return Err(ScreenError::Portal(format!(
                "formato de vídeo {other:?} não suportado (esperado BGRx/RGBx/RGBA/BGRA)"
            )));
        }
    };

    let stride = (*stride).max(width as usize * 4);
    let needed = stride * height as usize;
    let mut data = data.clone();
    if data.len() < needed {
        data.resize(needed, 0);
    }

    ScreenFrame::new(width, height, stride, pixel_format, data)
}
