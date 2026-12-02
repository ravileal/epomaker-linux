//! Testes de integração dos métodos novos: sobem o daemon simulado com um
//! mouse CH585 no socket temporário e conversam JSON-RPC.
//!
//! O que se prova: o socket é `0600` dentro de um diretório `0700`; `ping`
//! responde; todo `apply` devolve plano + token e **não** escreve sem
//! confirmação; token inválido é recusado; a confirmação executa e a leitura de
//! volta bate; e o `watch.subscribe` emite estado, escrita e erro.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_epomakerd");
const MOUSE: (u16, u16) = (0x3151, 0x5043);

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Harness {
    dir: PathBuf,
    socket: PathBuf,
    child: Child,
}

impl Harness {
    fn start() -> Harness {
        let dir = std::env::temp_dir().join(format!(
            "epomakerd-ext-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).expect("run");
        fs::create_dir_all(dir.join("backups")).expect("backups");
        let socket = dir.join("run").join("epomaker").join("epomakerd.sock");
        let log = fs::File::create(dir.join("daemon.log")).expect("log");
        let child = Command::new(BIN)
            .arg("--simulated")
            .arg("--sim-mouse")
            .arg("--socket")
            .arg(&socket)
            .arg("--backup-dir")
            .arg(dir.join("backups"))
            .env("XDG_RUNTIME_DIR", dir.join("run"))
            .env("EPOMAKERD_SIM_PID", 0x5041u16.to_string())
            .env("EPOMAKERD_SIM_MOUSE_PID", 0x5043u16.to_string())
            .env("EPOMAKERD_SIM_VARIANT", "gen2")
            .env("EPOMAKERD_WATCH_INTERVAL_MS", "50")
            .stdout(Stdio::null())
            .stderr(Stdio::from(log))
            .spawn()
            .expect("spawn epomakerd");
        let harness = Harness { dir, socket, child };
        harness.wait_ready();
        harness
    }

    fn wait_ready(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if UnixStream::connect(&self.socket).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("epomakerd não subiu; log:\n{}", self.log());
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.join("daemon.log")).unwrap_or_default()
    }

    fn client(&self) -> Client {
        Client::connect(&self.socket)
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::thread::panicking() {
            eprintln!("--- log do daemon ---\n{}", self.log());
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct Client {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Client {
    fn connect(path: &Path) -> Client {
        let stream = UnixStream::connect(path)
            .unwrap_or_else(|error| panic!("connect em {}: {error}", path.display()));
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .expect("timeout");
        let reader = BufReader::new(stream.try_clone().expect("clone"));
        Client {
            writer: stream,
            reader,
        }
    }

    fn call(&mut self, id: i64, method: &str, params: Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.send(&request.to_string());
        self.read()
    }

    fn send(&mut self, line: &str) {
        self.writer
            .write_all(format!("{line}\n").as_bytes())
            .expect("write");
        self.writer.flush().expect("flush");
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        let read = self.reader.read_line(&mut line).expect("read");
        assert!(read > 0, "conexão fechada antes da resposta");
        serde_json::from_str(line.trim_end())
            .unwrap_or_else(|error| panic!("resposta não é JSON: {error}\nlinha: {line}"))
    }

    fn ok(&mut self, id: i64, method: &str, params: Value) -> Value {
        let reply = self.call(id, method, params);
        assert!(reply.get("error").is_none(), "{method} falhou: {reply}");
        reply["result"].clone()
    }

    fn err(&mut self, id: i64, method: &str, params: Value) -> Value {
        let reply = self.call(id, method, params);
        assert!(
            reply.get("error").is_some(),
            "{method} deveria ter sido recusado: {reply}"
        );
        reply["error"].clone()
    }

    /// Lê eventos até encontrar o nome pedido, ignorando os demais (o watcher
    /// pode publicar `device-added` no arranque).
    fn event(&mut self, name: &str) -> Value {
        for _ in 0..20 {
            let line = self.read();
            if line["method"] == json!("watch.event") && line["params"]["event"] == json!(name) {
                return line["params"]["data"].clone();
            }
        }
        panic!("evento `{name}` não chegou em 20 linhas");
    }
}

fn mouse(vid: u16, pid: u16) -> Value {
    json!({ "vid": vid, "pid": pid })
}

#[test]
fn socket_is_0600_inside_a_0700_directory() {
    let harness = Harness::start();
    let mode = fs::metadata(&harness.socket)
        .expect("socket")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "o socket é 0600");
    let dir_mode = fs::metadata(harness.socket.parent().expect("parent"))
        .expect("diretório")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(dir_mode, 0o700, "o diretório é 0700");
    assert!(
        harness.socket.with_file_name("epomakerd.pid").exists(),
        "o pid irmão existe"
    );
}

#[test]
fn ping_and_version_list_the_new_methods() {
    let harness = Harness::start();
    let mut client = harness.client();

    let pong = client.ok(1, "ping", json!({}));
    assert_eq!(pong["pong"], json!(true));
    assert!(pong["uptime_ms"].as_u64().is_some());

    let version = client.ok(2, "version", json!({}));
    let methods: Vec<&str> = version["methods"]
        .as_array()
        .expect("methods")
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    for method in [
        "mouse.read",
        "mouse.apply",
        "mouse.apply.confirm",
        "macro.list",
        "macro.read",
        "macro.apply",
        "macro.apply.confirm",
        "macro.delete",
        "fn.read",
        "settings.read",
        "settings.apply",
        "settings.apply.confirm",
        "profile.read",
        "profile.apply",
        "profile.apply.confirm",
    ] {
        assert!(methods.contains(&method), "falta {method}: {methods:?}");
    }
    assert_eq!(version["watch"], json!("watch.subscribe"));
}

#[test]
fn mouse_apply_returns_plan_and_token_without_writing_then_confirm_writes() {
    let harness = Harness::start();
    let mut client = harness.client();
    let (vid, pid) = MOUSE;

    let before = client.ok(1, "mouse.read", mouse(vid, pid));
    assert_eq!(before["values"]["debounce_ms"], json!(4));
    assert_eq!(before["values"]["polling_hz"], json!(1000));
    assert_eq!(before["values"]["dpi"]["count"], json!(3));

    // Plano: erro tipado, plano em hex e token; nada é escrito.
    let refused = client.err(
        2,
        "mouse.apply",
        json!({ "vid": vid, "pid": pid, "set": { "debounce": 7 } }),
    );
    assert_eq!(refused["code"], json!(-32001));
    assert_eq!(refused["data"]["kind"], json!("confirm-required"));
    let token = refused["data"]["token"]
        .as_str()
        .expect("token")
        .to_string();
    assert_eq!(token.len(), 16);
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    let frame = refused["data"]["plan"]["steps"][0]["frame"]
        .as_str()
        .expect("frame");
    assert!(frame.starts_with("04 07"), "frame do SET_DEBOUNCE: {frame}");
    assert_eq!(
        refused["data"]["plan"]["steps"][0]["get_frame"],
        json!("84 00 00 00 00 00 00 7b")
    );

    assert_eq!(
        client.ok(3, "mouse.read", mouse(vid, pid))["values"]["debounce_ms"],
        json!(4),
        "o plano não pode ter escrito"
    );

    // Token inválido é recusado, mesmo com confirm: yes.
    let wrong = client.err(
        4,
        "mouse.apply",
        json!({
            "vid": vid, "pid": pid, "set": { "debounce": 7 },
            "confirm": "yes", "token": "0000000000000000"
        }),
    );
    assert_eq!(wrong["code"], json!(-32010));
    assert_eq!(wrong["data"]["kind"], json!("token-mismatch"));
    assert_eq!(
        client.ok(5, "mouse.read", mouse(vid, pid))["values"]["debounce_ms"],
        json!(4)
    );

    // Confirmação com o token certo executa e relê.
    let applied = client.ok(
        6,
        "mouse.apply.confirm",
        json!({
            "vid": vid, "pid": pid, "set": { "debounce": 7 },
            "confirm": "yes", "token": token
        }),
    );
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(applied["writes"], json!(1));
    assert_eq!(applied["results"][0]["after"], json!(7));
    assert_eq!(applied["results"][0]["verified"], json!(true));
    assert_eq!(applied["state"]["values"]["debounce_ms"], json!(7));
    assert_eq!(
        client.ok(7, "mouse.read", mouse(vid, pid))["values"]["debounce_ms"],
        json!(7),
        "a leitura independente confirma a escrita"
    );

    // O token também serve como `confirm` direto.
    let plan = client.err(
        8,
        "mouse.apply",
        json!({ "vid": vid, "pid": pid, "set": { "polling": 4000 } }),
    );
    let token = plan["data"]["token"].as_str().expect("token").to_string();
    let applied = client.ok(
        9,
        "mouse.apply",
        json!({
            "vid": vid, "pid": pid, "set": { "polling": 4000 }, "confirm": token
        }),
    );
    assert_eq!(applied["state"]["values"]["polling_hz"], json!(4000));
}

#[test]
fn profile_settings_fn_and_macro_round_trip() {
    let harness = Harness::start();
    let mut client = harness.client();
    let ids = json!({ "vid": 0x3151, "pid": 0x5041 });

    let before = client.ok(1, "profile.read", ids.clone());
    assert_eq!(before["profile"], json!(1));

    let plan = client.err(
        2,
        "profile.apply",
        json!({ "vid": 0x3151, "pid": 0x5041, "profile": 2 }),
    );
    assert_eq!(plan["code"], json!(-32001));
    assert!(plan["data"]["plan"]["frames"]["write"]
        .as_str()
        .unwrap()
        .starts_with("04 02"));
    let token = plan["data"]["token"].as_str().unwrap().to_string();
    let applied = client.ok(
        3,
        "profile.apply.confirm",
        json!({ "vid": 0x3151, "pid": 0x5041, "profile": 2, "confirm": "yes", "token": token }),
    );
    assert_eq!(applied["profile"], json!(2));
    assert_eq!(
        client.ok(4, "profile.read", ids.clone())["profile"],
        json!(2)
    );

    let settings = client.ok(5, "settings.read", ids.clone());
    assert_eq!(settings["values"]["debounce"], json!(5));
    assert_eq!(settings["values"]["autoos"], json!(true));
    assert_eq!(
        settings["values"]["sleeptime"],
        json!([120, 120, 1680, 1680])
    );

    let plan = client.err(
        6,
        "settings.apply",
        json!({
            "vid": 0x3151, "pid": 0x5041,
            "set": { "debounce": 9, "autoos": true }
        }),
    );
    assert_eq!(plan["code"], json!(-32001));
    assert_eq!(plan["data"]["plan"]["writes"], json!(2));
    let token = plan["data"]["token"].as_str().unwrap().to_string();
    let applied = client.ok(
        7,
        "settings.apply.confirm",
        json!({
            "vid": 0x3151, "pid": 0x5041,
            "set": { "debounce": 9, "autoos": true },
            "confirm": "yes", "token": token
        }),
    );
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(applied["results"].as_array().unwrap().len(), 2);
    let settings = client.ok(8, "settings.read", ids.clone());
    assert_eq!(settings["values"]["debounce"], json!(9));
    assert_eq!(settings["values"]["autoos"], json!(true));

    // Fn: página 0 tem o slot 4 ligado (HID A) e não é eco.
    let layer = client.ok(
        9,
        "fn.read",
        json!({ "vid": 0x3151, "pid": 0x5041, "page": 0 }),
    );
    assert_eq!(layer["mode"], json!("page"));
    assert_eq!(layer["echoed_pages"], json!(0));
    let slot = layer["pages"][0]["slots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|slot| slot["slot"] == json!(4))
        .expect("slot 4")
        .clone();
    assert_eq!(slot["kind"], json!("hid"));
    assert!(slot["text"].as_str().unwrap().contains('A'), "{slot}");

    let whole = client.ok(10, "fn.read", json!({ "vid": 0x3151, "pid": 0x5041 }));
    assert_eq!(whole["mode"], json!("layer"));
    assert!(whole["bound"].as_u64().unwrap() >= 2);
    assert_eq!(whole["pages"].as_array().unwrap().len(), 8);

    // Macro semeada no slot 3.
    let list = client.ok(11, "macro.list", json!({ "vid": 0x3151, "pid": 0x5041 }));
    let slots = list["slots"].as_array().expect("slots");
    let seeded = slots
        .iter()
        .find(|entry| entry["slot"] == json!(3))
        .expect("slot 3 ocupado");
    assert!(seeded["text"].as_str().unwrap().contains("press(A)"));

    let single = client.ok(
        12,
        "macro.read",
        json!({ "vid": 0x3151, "pid": 0x5041, "slot": 3 }),
    );
    assert_eq!(single["blank"], json!(false));
    assert!(single["text"].as_str().unwrap().contains("press(A)"));

    // Grava a macro 2 e relê.
    let text = r#"macro(2) name="B" repeat=1: press(B)"#;
    let plan = client.err(
        13,
        "macro.apply",
        json!({ "vid": 0x3151, "pid": 0x5041, "slot": 2, "text": text }),
    );
    assert_eq!(plan["code"], json!(-32001));
    let frames = plan["data"]["plan"]["frames"].as_array().unwrap();
    assert!(!frames.is_empty());
    assert_eq!(frames[0]["opcode"], json!("0x0b"));
    let token = plan["data"]["token"].as_str().unwrap().to_string();
    let applied = client.ok(
        14,
        "macro.apply.confirm",
        json!({
            "vid": 0x3151, "pid": 0x5041, "slot": 2, "text": text,
            "confirm": "yes", "token": token
        }),
    );
    assert_eq!(applied["applied"], json!(true));
    assert!(applied["text"].as_str().unwrap().contains("press(B)"));
    let read = client.ok(
        15,
        "macro.read",
        json!({ "vid": 0x3151, "pid": 0x5041, "slot": 2 }),
    );
    assert!(read["text"].as_str().unwrap().contains("press(B)"));

    // Delete não tem frame: é honesto sobre isso.
    let deleted = client.ok(
        16,
        "macro.delete",
        json!({ "vid": 0x3151, "pid": 0x5041, "slot": 2 }),
    );
    assert_eq!(deleted["deleted"], json!(false));
    assert_eq!(deleted["wire_frames"], json!(0));
    assert_eq!(deleted["erased"], json!(false));
}

#[test]
fn watch_streams_device_state_write_applied_and_error() {
    let harness = Harness::start();
    let mut watcher = harness.client();
    let hello = watcher.call(1, "watch.subscribe", json!({}));
    assert_eq!(hello["result"]["subscribed"], json!(true));
    let events: Vec<&str> = hello["result"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    for name in ["device-state", "write-applied", "error"] {
        assert!(events.contains(&name), "falta {name}: {events:?}");
    }
    assert_eq!(hello["result"]["state"]["count"], json!(2));

    let mut client = harness.client();
    // Token errado publica `error`.
    let plan = client.err(
        2,
        "mouse.apply",
        json!({ "vid": MOUSE.0, "pid": MOUSE.1, "set": { "debounce": 8 } }),
    );
    let token = plan["data"]["token"].as_str().unwrap().to_string();
    client.err(
        3,
        "mouse.apply",
        json!({
            "vid": MOUSE.0, "pid": MOUSE.1, "set": { "debounce": 8 },
            "confirm": "yes", "token": "deadbeefdeadbeef"
        }),
    );
    let error = watcher.event("error");
    assert_eq!(error["method"], json!("mouse.apply"));
    assert_eq!(error["kind"], json!("token-mismatch"));

    // Confirmação publica `write-applied` e `device-state`.
    client.ok(
        4,
        "mouse.apply.confirm",
        json!({
            "vid": MOUSE.0, "pid": MOUSE.1, "set": { "debounce": 8 },
            "confirm": "yes", "token": token
        }),
    );
    let applied = watcher.event("write-applied");
    assert_eq!(applied["method"], json!("mouse.apply.confirm"));
    assert_eq!(applied["verified"], json!(true));
    let state = watcher.event("device-state");
    assert_eq!(state["count"], json!(2));
}
