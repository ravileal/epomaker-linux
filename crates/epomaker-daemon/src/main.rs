//! Binário `epomakerd`: processo de primeiro plano, descartável.
//!
//! Nada se instala sozinho: sem daemonizar e sem escrever em `~/.config`. A
//! unidade systemd de usuário é um arquivo real da crate
//! (`units/epomakerd.service`), copiado à mão por quem quiser o serviço no
//! login — o `README.md` traz o passo a passo com as prévias.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use epomaker_backup::ProtocolVariant;
use epomaker_daemon::board::Board;
use epomaker_daemon::service::Config;
use epomaker_daemon::socket::{self, Socket};
use epomaker_daemon::source::{RealSource, SimSource, Source};
use epomaker_daemon::Daemon;

fn main() {
    let code = run();
    std::process::exit(code);
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return 0;
    }
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("epomakerd {}", epomaker_daemon::VERSION);
        return 0;
    }

    let simulated = args.iter().any(|arg| arg == "--simulated") || env_flag("EPOMAKERD_SIM");
    let socket_path = match flag(&args, "--socket") {
        Some(path) => PathBuf::from(path),
        None => match std::env::var_os("EPOMAKERD_SOCKET") {
            Some(path) => PathBuf::from(path),
            None => match socket::default_socket_path() {
                Ok(path) => path,
                Err(error) => return socket::startup_failure(&error),
            },
        },
    };
    if args.iter().any(|arg| arg == "--print-socket") {
        println!("{}", socket_path.display());
        return 0;
    }

    let backup_dir = match flag(&args, "--backup-dir") {
        Some(path) => PathBuf::from(path),
        None => default_backup_dir(),
    };
    let idle_timeout = Duration::from_millis(
        flag(&args, "--idle-timeout-ms")
            .and_then(|text| text.parse().ok())
            .or_else(|| env_u64("EPOMAKERD_IDLE_TIMEOUT_MS"))
            .unwrap_or(30_000),
    );
    let watch_interval = Duration::from_millis(
        flag(&args, "--watch-interval-ms")
            .and_then(|text| text.parse().ok())
            .or_else(|| env_u64("EPOMAKERD_WATCH_INTERVAL_MS"))
            .unwrap_or(2_000),
    );
    let max_line = flag(&args, "--max-line")
        .and_then(|text| text.parse().ok())
        .unwrap_or(epomaker_daemon::rpc::MAX_LINE);

    let source = if simulated {
        let pid = env_u64("EPOMAKERD_SIM_PID").unwrap_or(0x5041) as u16;
        let variant = match std::env::var("EPOMAKERD_SIM_VARIANT").as_deref() {
            Ok("gen2") => ProtocolVariant::RoyuanGen2,
            _ => ProtocolVariant::RoyuanYc500,
        };
        let board = Board::new(0x3151, pid, "EPOMAKER HE108 (simulado)", variant);
        let delay = Duration::from_millis(
            flag(&args, "--sim-write-delay-ms")
                .and_then(|text| text.parse().ok())
                .or_else(|| env_u64("EPOMAKERD_SIM_WRITE_DELAY_MS"))
                .unwrap_or(0),
        );
        epomaker_daemon::log("MODO SIMULADO: nenhum hardware será tocado");
        let mut sim = SimSource::single(board, delay);
        if env_flag("EPOMAKERD_SIM_MOUSE") || args.iter().any(|arg| arg == "--sim-mouse") {
            let mouse_pid = env_u64("EPOMAKERD_SIM_MOUSE_PID").unwrap_or(0x5043) as u16;
            sim = sim.with_mouse(0x3151, mouse_pid, "EPOMAKER Click (simulado)");
        }
        Source::Sim(sim)
    } else {
        Source::Real(RealSource::new(idle_timeout))
    };

    let cfg = Config {
        socket_path: socket_path.clone(),
        backup_dir: backup_dir.clone(),
        idle_timeout,
        max_line,
        watch_interval,
    };
    let daemon = Arc::new(Daemon::new(source, cfg));

    let socket = match Socket::bind(socket_path.clone()) {
        Ok(socket) => socket,
        Err(error) => return socket::startup_failure(&error),
    };
    epomaker_daemon::log(&format!(
        "escutando em {} (modo {}, socket 0600, sem rede; pid {})",
        socket_path.display(),
        daemon.source.mode(),
        socket.pid()
    ));
    epomaker_daemon::log(&format!("backups em {}", backup_dir.display()));

    daemon.spawn_watcher();
    match socket.serve(daemon) {
        Ok(()) => 0,
        Err(error) => {
            epomaker_daemon::log(&format!("serviço encerrado: {error}"));
            1
        }
    }
}

/// `$EPOMAKERD_BACKUP_DIR`, senão `$EPOMAKER_BACKUP_DIR` (o mesmo da CLI),
/// senão `$XDG_DATA_HOME/epomaker/backups`, senão `~/.local/share/...`.
fn default_backup_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EPOMAKERD_BACKUP_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os("EPOMAKER_BACKUP_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(data).join("epomaker").join("backups");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".local")
        .join("share")
        .join("epomaker")
        .join("backups")
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == name {
            return iter.next().map(String::as_str);
        }
        if let Some(rest) = arg
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('='))
        {
            return Some(rest);
        }
    }
    None
}

fn env_flag(name: &str) -> bool {
    matches!(
        std::env::var(name).as_deref(),
        Ok("1") | Ok("yes") | Ok("true")
    )
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|text| text.parse().ok())
}

const USAGE: &str = "\
epomakerd — serviço local do EPOMAKER sobre socket Unix (sem rede)

uso: epomakerd [--socket PATH] [--backup-dir PATH] [--idle-timeout-ms N]
               [--watch-interval-ms N] [--simulated] [--sim-mouse]
               [--sim-write-delay-ms N] [--print-socket] [--version]

  --socket PATH            default: $XDG_RUNTIME_DIR/epomaker/epomakerd.sock
  --backup-dir PATH        default: $EPOMAKERD_BACKUP_DIR, $EPOMAKER_BACKUP_DIR,
                           $XDG_DATA_HOME/epomaker/backups
  --idle-timeout-ms N      espera máxima pelo dispositivo livre (default 30000)
  --simulated              teclado em memória; anuncia `backend: simulated`
  --sim-mouse              com --simulated, acrescenta um mouse CH585 (3151:5043)
  --print-socket           imprime o caminho do socket e sai

O processo roda em primeiro plano e não se instala em lugar nenhum.";
