//! `epomaker watch` contra um servidor que fala o protocolo do epomakerd.
//!
//! O servidor aqui é um socket Unix de teste, não o daemon: o que se prova é o
//! cliente — manda `watch.subscribe`, imprime o snapshot e cada `watch.event`
//! até `--count`, que é o que torna o fluxo consumível sem Ctrl-C em teste.
//! A lógica de fluxo contra o daemon real está coberta em `epomaker-daemon` e
//! no `watch.rs` da lib.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("epomaker-watch-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

/// Sobe um socket que responde à assinatura e emite `events` notificações.
fn serve(path: PathBuf, events: usize) -> std::thread::JoinHandle<String> {
    let listener = UnixListener::bind(&path).expect("bind do socket de teste");
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("aceitar cliente");
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut line = String::new();
        reader.read_line(&mut line).expect("ler o pedido");
        let mut writer = stream;
        writeln!(
            writer,
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"subscribed":true,"events":["device-added","backup-created","write-applied"],"devices":[{{"usb":"3151:5041","model":"HE108 (simulado)"}}]}}}}"#
        )
        .expect("resposta");
        let names = ["device-added", "backup-created", "write-applied"];
        for index in 0..events {
            let name = names[index % names.len()];
            writeln!(
                writer,
                r#"{{"jsonrpc":"2.0","method":"watch.event","params":{{"event":"{name}","data":{{"usb":"3151:5041","writes":{index}}}}}}}"#
            )
            .expect("evento");
        }
        writer.flush().expect("flush");
        std::thread::sleep(std::time::Duration::from_millis(200));
        line
    })
}

#[test]
fn watch_prints_the_snapshot_and_events_then_exits_on_count() {
    let dir = scratch("plain");
    let socket = dir.join("epomakerd.sock");
    let server = serve(socket.clone(), 2);

    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .args([
            "watch",
            "--socket",
            socket.to_str().unwrap(),
            "--count",
            "2",
        ])
        .output()
        .expect("rodar epomaker watch");
    assert!(
        output.status.success(),
        "watch falhou: {}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("assinado: 3 evento(s)"), "{stdout}");
    assert!(stdout.contains("3151:5041 HE108 (simulado)"), "{stdout}");
    assert!(stdout.contains("device-added:"), "{stdout}");
    assert!(stdout.contains("backup-created:"), "{stdout}");
    assert!(
        !stdout.contains("write-applied:"),
        "parou em --count 2: {stdout}"
    );
    assert!(stdout.find("assinado").unwrap() < stdout.find("device-added").unwrap());

    let request = server.join().expect("servidor");
    assert!(request.contains("watch.subscribe"), "{request}");
}

#[test]
fn watch_json_prints_raw_notifications() {
    let dir = scratch("json");
    let socket = dir.join("epomakerd.sock");
    let server = serve(socket.clone(), 1);

    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .args([
            "watch",
            "--socket",
            socket.to_str().unwrap(),
            "--json",
            "--count",
            "1",
        ])
        .output()
        .expect("rodar epomaker watch --json");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"method\":\"watch.event\""), "{stdout}");
    assert!(stdout.contains("\"event\":\"device-added\""), "{stdout}");
    let _ = server.join();
}

#[test]
fn watch_reports_a_missing_socket_without_panicking() {
    let dir = scratch("missing");
    let socket = dir.join("nope.sock");
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .args(["watch", "--socket", socket.to_str().unwrap()])
        .output()
        .expect("rodar epomaker watch");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("não consigo conectar"), "{stderr}");
}

#[test]
fn the_watch_usage_is_documented() {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR").arg("--help").output().expect("help");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("epomaker watch"), "{stdout}");
    let _ = UnixStream::connect("/nonexistent");
}
