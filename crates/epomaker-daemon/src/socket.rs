//! Ciclo de vida do socket Unix: criar, detectar instância viva, atender.
//!
//! O transporte é o serviço inteiro. Não há porta TCP, não há TLS, não há
//! autenticação porque não há quem se autenticar: o controle de acesso é o
//! modo `0600` do socket dentro de um diretório `0700` sob `$XDG_RUNTIME_DIR`,
//! ou seja, o mesmo usuário que já pode abrir `/dev/hidraw`.
//!
//! Duas armadilhas tratadas explicitamente:
//!
//! * **socket órfão** — só é removido quando o pid do `.pid` irmão está morto;
//!   com o pid vivo o processo recusa subir em vez de roubar o endereço;
//! * **cliente que cai** — cada conexão é uma thread, e o `Drop` do guard de
//!   escrita devolve o dispositivo mesmo quando o `write` na conexão falha.

use std::fs;
use std::io::{self, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::rpc::{self, Frame, RpcError};
use crate::service::{Daemon, WATCH_METHOD};

/// Falhas de arranque; todas impedem o processo de subir.
#[derive(Debug)]
pub enum StartupError {
    /// Outro processo vivo já é dono do socket.
    AlreadyRunning {
        path: PathBuf,
        pid: u32,
    },
    /// `XDG_RUNTIME_DIR` ausente: não se inventa um diretório mundial.
    NoRuntimeDir,
    Io {
        path: PathBuf,
        reason: String,
    },
}

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartupError::AlreadyRunning { path, pid } => write!(
                f,
                "{} já é de outro epomakerd (pid {pid}); não vou tomar o endereço",
                path.display()
            ),
            StartupError::NoRuntimeDir => write!(
                f,
                "XDG_RUNTIME_DIR não está definido; o socket mora em $XDG_RUNTIME_DIR/epomaker/"
            ),
            StartupError::Io { path, reason } => {
                write!(f, "io em {}: {reason}", path.display())
            }
        }
    }
}

impl std::error::Error for StartupError {}

/// `$XDG_RUNTIME_DIR/epomaker/epomakerd.sock`.
pub fn default_socket_path() -> Result<PathBuf, StartupError> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or(StartupError::NoRuntimeDir)?;
    Ok(PathBuf::from(runtime)
        .join("epomaker")
        .join("epomakerd.sock"))
}

/// Arquivo de pid irmão do socket.
pub fn pid_path_for(socket: &Path) -> PathBuf {
    socket.with_file_name("epomakerd.pid")
}

/// Um processo vivo tem `/proc/<pid>`; o pid 1 sempre tem.
fn pid_alive(pid: u32) -> bool {
    pid > 0 && Path::new(&format!("/proc/{pid}")).exists()
}

fn read_pid(path: &Path) -> Option<u32> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
}

/// Cria o diretório do socket com `0700`.
pub fn prepare_dir(socket: &Path) -> Result<(), StartupError> {
    let dir = socket.parent().ok_or_else(|| StartupError::Io {
        path: socket.to_path_buf(),
        reason: "socket sem diretório pai".to_string(),
    })?;
    fs::create_dir_all(dir).map_err(|err| StartupError::Io {
        path: dir.to_path_buf(),
        reason: err.to_string(),
    })?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|err| StartupError::Io {
        path: dir.to_path_buf(),
        reason: format!("não consigo aplicar 0700: {err}"),
    })
}

/// Liga o socket: recusa instância viva, limpa órfão, aplica `0600`, grava pid.
pub struct Socket {
    pub path: PathBuf,
    pub pid_path: PathBuf,
    listener: UnixListener,
    pid: u32,
}

impl Socket {
    pub fn bind(path: PathBuf) -> Result<Self, StartupError> {
        prepare_dir(&path)?;
        let pid_path = pid_path_for(&path);
        if path.exists() {
            match read_pid(&pid_path) {
                Some(pid) if pid_alive(pid) => {
                    return Err(StartupError::AlreadyRunning { path, pid })
                }
                Some(pid) => crate::log(&format!(
                    "socket órfão de pid {pid} (morto); removendo {}",
                    path.display()
                )),
                None => crate::log(&format!(
                    "socket sem .pid legível; tratando como órfão: {}",
                    path.display()
                )),
            }
            fs::remove_file(&path).map_err(|err| StartupError::Io {
                path: path.clone(),
                reason: err.to_string(),
            })?;
            let _ = fs::remove_file(&pid_path);
        }
        let listener = UnixListener::bind(&path).map_err(|err| StartupError::Io {
            path: path.clone(),
            reason: err.to_string(),
        })?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|err| {
            StartupError::Io {
                path: path.clone(),
                reason: format!("não consigo aplicar 0600: {err}"),
            }
        })?;
        let pid = std::process::id();
        fs::write(&pid_path, format!("{pid}\n")).map_err(|err| StartupError::Io {
            path: pid_path.clone(),
            reason: err.to_string(),
        })?;
        let _ = fs::set_permissions(&pid_path, fs::Permissions::from_mode(0o600));
        Ok(Self {
            path,
            pid_path,
            listener,
            pid,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Aceita conexões para sempre, uma thread por cliente.
    pub fn serve(self, daemon: Arc<Daemon>) -> io::Result<()> {
        for stream in self.listener.incoming() {
            match stream {
                Ok(stream) => {
                    let daemon = Arc::clone(&daemon);
                    std::thread::spawn(move || {
                        if let Err(err) = handle_client(stream, &daemon) {
                            if err.kind() != io::ErrorKind::BrokenPipe
                                && err.kind() != io::ErrorKind::ConnectionReset
                            {
                                crate::log(&format!("conexão encerrada: {err}"));
                            }
                        }
                    });
                }
                Err(err) => crate::log(&format!("accept falhou: {err}")),
            }
        }
        Ok(())
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if read_pid(&self.pid_path) == Some(self.pid) {
            let _ = fs::remove_file(&self.pid_path);
        }
    }
}

fn send(stream: &mut UnixStream, value: &Value) -> io::Result<()> {
    let mut line = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    line.push(b'\n');
    stream.write_all(&line)?;
    stream.flush()
}

/// Atende uma conexão até o cliente fechar a linha ou a conexão.
pub fn handle_client(stream: UnixStream, daemon: &Daemon) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    loop {
        let line = match rpc::read_line_limited(&mut reader, daemon.cfg.max_line) {
            Ok(Some(line)) => line,
            Ok(None) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        match rpc::parse_line(&line, daemon.cfg.max_line) {
            Frame::Eof => return Ok(()),
            Frame::Blank => continue,
            Frame::Oversized(error) => {
                send(&mut writer, &rpc::failure(Value::Null, &error))?;
                return Ok(());
            }
            Frame::Invalid { id, error } => {
                send(&mut writer, &rpc::failure(id, &error))?;
                continue;
            }
            Frame::Request(request) => {
                if request.method == WATCH_METHOD {
                    if request.is_notification() {
                        // Sem `id` não há onde pendurar o fluxo; ignora.
                        continue;
                    }
                    return subscribe(writer, daemon, request.id);
                }
                let outcome = daemon.dispatch(&request.method, &request.params);
                if request.is_notification() {
                    continue;
                }
                let reply = match outcome {
                    Ok(result) => rpc::success(request.id, result),
                    Err(error) => rpc::failure(request.id, &error),
                };
                send(&mut writer, &reply)?;
            }
        }
    }
}

/// Vira a conexão num fluxo de eventos até o cliente cair.
fn subscribe(mut stream: UnixStream, daemon: &Daemon, id: Value) -> io::Result<()> {
    let snapshot = daemon.device_snapshot();
    let (subscriber, rx) = daemon.events.subscribe();
    let devices: Vec<Value> = snapshot.iter().map(|(_, data)| data.clone()).collect();
    let reply = rpc::success(
        id,
        serde_json::json!({
            "subscribed": true,
            "watch": WATCH_METHOD,
            "events": [
                "device-added",
                "device-removed",
                "device-state",
                "backup-created",
                "write-applied",
                "error"
            ],
            "state": { "count": devices.len(), "devices": devices },
            "devices": snapshot.iter().map(|(_, data)| data.clone()).collect::<Vec<_>>(),
        }),
    );
    let result = send(&mut stream, &reply).and_then(|_| {
        stream.set_read_timeout(Some(Duration::from_millis(200)))?;
        loop {
            if peer_gone(&stream) {
                return Ok(());
            }
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(event) => send(&mut stream, &event)?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    });
    daemon.events.unsubscribe(subscriber);
    result
}

/// `true` quando o cliente fechou o lado dele.
///
/// `UnixStream::peek` é instável na biblioteca padrão, então o teste é um
/// `poll` de timeout zero seguido de `recv(MSG_PEEK)`: se o `poll` diz que há
/// algo e o `recv` volta 0, é EOF. Um pedido inesperado no meio de uma
/// assinatura não é fechamento; os bytes ficam lá e são ignorados.
fn peer_gone(stream: &UnixStream) -> bool {
    use std::os::unix::io::AsRawFd;
    let fd = stream.as_raw_fd();
    let mut pollfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `pollfd` aponta para uma variável local válida durante a chamada.
    let ready = unsafe { libc::poll(&mut pollfd, 1, 0) };
    if ready <= 0 {
        return false;
    }
    if pollfd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
        && pollfd.revents & libc::POLLIN == 0
    {
        return true;
    }
    let mut probe = [0u8; 1];
    // SAFETY: o buffer tem um byte e o fd é o do socket vivo nesta chamada.
    let read = unsafe {
        libc::recv(
            fd,
            probe.as_mut_ptr().cast(),
            probe.len(),
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    read == 0
}

/// Resposta de erro de arranque, sem panic nem backtrace na cara do usuário.
pub fn startup_failure(error: &StartupError) -> i32 {
    eprintln!("epomakerd: {error}");
    match error {
        StartupError::AlreadyRunning { .. } => 3,
        StartupError::NoRuntimeDir => 2,
        StartupError::Io { .. } => 1,
    }
}

/// Erro de RPC em texto, para log de servidor (não vai para o cliente).
pub fn log_error(context: &str, error: &RpcError) {
    crate::log(&format!("{context}: {error}"));
}
