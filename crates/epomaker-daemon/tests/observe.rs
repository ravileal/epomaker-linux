//! Testes dos métodos de observação da Onda E: `device.state`, `input.test`,
//! `screen.list`, `screen.render` e `system.info`.
//!
//! Sobe o binário real com a fonte simulada (teclado yc500 + mouse CH585) e
//! conversa JSON-RPC pelo socket. Nenhum teste abre `/dev/hidraw`: o caminho
//! real de `input.test` é recusado cedo quando não há nó, e o simulado
//! declara `simulated: true` em vez de inventar relatórios.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_epomakerd");
const KEYBOARD: (u16, u16) = (0x3151, 0x5041);
const MOUSE: (u16, u16) = (0x3151, 0x5043);

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Harness {
    dir: PathBuf,
    socket: PathBuf,
    backup_dir: PathBuf,
    child: Child,
}

impl Harness {
    fn start() -> Harness {
        let dir = std::env::temp_dir().join(format!(
            "epomakerd-observe-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).expect("run");
        fs::create_dir_all(dir.join("backups")).expect("backups");
        let socket = dir.join("run").join("epomaker").join("epomakerd.sock");
        let backup_dir = dir.join("backups");
        let log = fs::File::create(dir.join("daemon.log")).expect("log");
        let child = Command::new(BIN)
            .arg("--simulated")
            .arg("--sim-mouse")
            .arg("--socket")
            .arg(&socket)
            .arg("--backup-dir")
            .arg(&backup_dir)
            .env("XDG_RUNTIME_DIR", dir.join("run"))
            .env("EPOMAKERD_SIM_PID", KEYBOARD.1.to_string())
            .env("EPOMAKERD_SIM_MOUSE_PID", MOUSE.1.to_string())
            .env("EPOMAKERD_WATCH_INTERVAL_MS", "50")
            .stdout(Stdio::null())
            .stderr(Stdio::from(log))
            .spawn()
            .expect("spawn epomakerd");
        let harness = Harness {
            dir,
            socket,
            backup_dir,
            child,
        };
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

    fn keyboard_backup(&self) -> PathBuf {
        self.backup_dir.join("3151-5041.epbk")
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
        self.writer
            .write_all(format!("{request}\n").as_bytes())
            .expect("write");
        self.writer.flush().expect("flush");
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
}

fn ids(vid: u16, pid: u16) -> Value {
    json!({ "vid": vid, "pid": pid })
}

// ------------------------------------------------------------- device.state

#[test]
fn version_lists_the_five_observation_methods() {
    let harness = Harness::start();
    let mut client = harness.client();
    let version = client.ok(1, "version", json!({}));
    let methods: Vec<&str> = version["methods"]
        .as_array()
        .expect("methods")
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    for method in [
        "device.state",
        "input.test",
        "screen.list",
        "screen.render",
        "system.info",
        "music.read",
        "music.configure",
    ] {
        assert!(methods.contains(&method), "falta {method}: {methods:?}");
    }
    assert_eq!(
        methods.len(),
        epomaker_daemon::METHODS.len(),
        "version lista METHODS; watch.subscribe vai no campo próprio"
    );
}

#[test]
fn device_state_reports_identity_monitor_profile_and_lighting() {
    let harness = Harness::start();
    let mut client = harness.client();

    let state = client.ok(1, "device.state", ids(KEYBOARD.0, KEYBOARD.1));
    assert_eq!(state["usb"], json!("3151:5041"));
    assert_eq!(state["family"], json!("yc500"));
    assert_eq!(state["variant"], json!("royuan-yc500"));
    assert_eq!(state["attached"], json!(true));
    assert_eq!(state["addressable"], json!(true));
    assert_eq!(state["written"], json!(false));
    assert_eq!(state["profile"], json!(1), "o simulador semeia perfil 1");
    assert_eq!(state["lighting"]["mode"], json!(2));
    assert_eq!(state["lighting"]["brightness"], json!(180));
    assert_eq!(state["monitor"]["enabled"], json!(true));
    assert_eq!(state["monitor"]["interval_ms"], json!(50));
    assert_eq!(state["errors"], json!([]));
    assert_eq!(state["backup"]["exists"], json!(false));
    let capabilities: Vec<&str> = state["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert!(capabilities.contains(&"keymap"));
    assert!(capabilities.contains(&"macro"));

    // Capturar o backup muda só `backup.exists`; o estado continua legível.
    client.ok(
        2,
        "backup.create",
        json!({ "path": harness.keyboard_backup().display().to_string() }),
    );
    let after = client.ok(3, "device.state", ids(KEYBOARD.0, KEYBOARD.1));
    assert_eq!(after["backup"]["exists"], json!(true));
    assert_eq!(
        after["backup"]["path"].as_str().unwrap(),
        harness.keyboard_backup().display().to_string()
    );
}

#[test]
fn device_state_describes_the_mouse_without_writing() {
    let harness = Harness::start();
    let mut client = harness.client();
    let state = client.ok(1, "device.state", ids(MOUSE.0, MOUSE.1));
    assert_eq!(state["family"], json!("royuan-ch585"));
    assert_eq!(state["addressable"], json!(false));
    assert_eq!(state["variant"], json!(null));
    assert_eq!(
        state["profile"],
        json!(null),
        "não há perfil ROYUAN no mouse"
    );
    assert_eq!(state["capabilities"], json!(["mouse"]));
    assert_eq!(state["written"], json!(false));
    assert_eq!(state["monitor"]["enabled"], json!(true));

    // Sem vid/pid e com dois dispositivos anexados, o pedido é ambíguo.
    let ambiguous = client.err(2, "device.state", json!({}));
    assert_eq!(ambiguous["code"], json!(-32602));

    let missing = client.err(3, "device.state", ids(0x1234, 0x0001));
    assert_eq!(missing["code"], json!(-32007));
}

// ---------------------------------------------------------------- input.test

#[test]
fn input_test_is_read_only_and_honest_in_simulation() {
    let harness = Harness::start();
    let mut client = harness.client();

    let keyboard = client.ok(
        1,
        "input.test",
        json!({ "vid": KEYBOARD.0, "pid": KEYBOARD.1, "kind": "keyboard", "duration_ms": 30 }),
    );
    assert_eq!(keyboard["simulated"], json!(true));
    assert_eq!(keyboard["read_only"], json!(true));
    assert_eq!(keyboard["count"], json!(0));
    assert_eq!(keyboard["reports"], json!([]));
    assert_eq!(keyboard["kind"], json!("keyboard"));
    assert!(keyboard["note"]
        .as_str()
        .unwrap()
        .contains("nenhum byte foi lido"));

    let mouse = client.ok(
        2,
        "input.test",
        json!({ "vid": MOUSE.0, "pid": MOUSE.1, "kind": "mouse", "duration_ms": 10 }),
    );
    assert_eq!(mouse["simulated"], json!(true));
    assert_eq!(mouse["family"], json!("royuan-ch585"));

    // Tipo trocado é recusa tipada, não leitura do dispositivo errado.
    let wrong = client.err(
        3,
        "input.test",
        json!({ "vid": MOUSE.0, "pid": MOUSE.1, "kind": "keyboard" }),
    );
    assert_eq!(wrong["code"], json!(-32009));
    assert_eq!(wrong["data"]["kind"], json!("unsupported"));

    // Parâmetros fora da faixa são erro do pedido.
    let zero = client.err(
        4,
        "input.test",
        json!({ "vid": KEYBOARD.0, "pid": KEYBOARD.1, "duration_ms": 0 }),
    );
    assert_eq!(zero["code"], json!(-32602));
    let missing = client.err(5, "input.test", json!({ "pid": KEYBOARD.1 }));
    assert_eq!(missing["code"], json!(-32602));
}

// -------------------------------------------------------------------- screen

#[test]
fn screen_list_reports_drm_connectors() {
    let harness = Harness::start();
    let mut client = harness.client();
    let list = client.ok(1, "screen.list", json!({}));
    let screens = list["screens"].as_array().expect("screens");
    assert_eq!(list["count"], json!(screens.len()));
    assert_eq!(list["source"], json!("sysfs:/sys/class/drm"));
    for screen in screens {
        assert_eq!(screen["connected"], json!(true));
        assert!(screen["id"].as_str().unwrap().contains('-'));
        assert_eq!(screen["primary"], json!(null));
    }
}

fn solid(width: u32, height: u32, rgb: [u8; 3]) -> String {
    vec![rgb; (width * height) as usize]
        .iter()
        .map(|pixel| format!("{:02x}{:02x}{:02x}ff", pixel[0], pixel[1], pixel[2]))
        .collect()
}

#[test]
fn screen_render_builds_the_color_frame_without_writing() {
    let harness = Harness::start();
    let mut client = harness.client();

    let rendered = client.ok(
        1,
        "screen.render",
        json!({ "width": 2, "height": 2, "pixels": solid(2, 2, [255, 0, 0]) }),
    );
    assert_eq!(rendered["average"]["hex"], json!("#FF0000"));
    assert_eq!(rendered["average"]["rgb"], json!([255, 0, 0]));
    assert_eq!(rendered["frame"]["length"], json!(64));
    assert_eq!(rendered["frame"]["opcode"], json!("0x1400"));
    assert_eq!(rendered["frame"]["wire_word"], json!("0x0114"));
    assert_eq!(rendered["frame"]["checksum_index"], json!(7));
    assert!(rendered["frame"]["hex"]
        .as_str()
        .unwrap()
        .starts_with("14 01 FF 00 00"));
    assert_eq!(rendered["written"], json!(false));
    assert_eq!(rendered["mosaic"]["cols"], json!(21));
    assert_eq!(rendered["mosaic"]["rows"], json!(6));
    assert_eq!(rendered["mosaic"]["cells"].as_array().unwrap().len(), 21);
    assert!(rendered["pixels_sha256"].as_str().unwrap().len() == 64);

    // Recorte muda a cor média; o transporte `write` prefixa 0x55 e tem 65 bytes.
    let cropped = client.ok(
        2,
        "screen.render",
        json!({
            "width": 2, "height": 1,
            "format": "rgb",
            "pixels": "ff0000 00ff00",
            "crop": { "x": 1, "y": 0, "width": 1, "height": 1 },
            "transport": "write",
            "checksum": "bit8",
        }),
    );
    assert_eq!(cropped["average"]["hex"], json!("#00FF00"));
    assert_eq!(cropped["frame"]["length"], json!(65));
    assert_eq!(cropped["frame"]["checksum_index"], json!(9));
    assert!(cropped["frame"]["hex"]
        .as_str()
        .unwrap()
        .starts_with("55 14 01"));
}

#[test]
fn screen_render_refuses_limits_and_bad_buffers() {
    let harness = Harness::start();
    let mut client = harness.client();

    let zero = client.err(
        1,
        "screen.render",
        json!({ "width": 0, "height": 1, "pixels": "" }),
    );
    assert_eq!(zero["code"], json!(-32602));

    let too_wide = client.err(
        2,
        "screen.render",
        json!({ "width": 8193, "height": 1, "pixels": "" }),
    );
    assert_eq!(too_wide["code"], json!(-32602));

    let too_many_pixels = client.err(
        3,
        "screen.render",
        json!({ "width": 8192, "height": 977, "pixels": "" }),
    );
    assert_eq!(too_many_pixels["code"], json!(-32602));
    assert!(too_many_pixels["message"]
        .as_str()
        .unwrap()
        .contains("8000000"));

    let short_buffer = client.err(
        4,
        "screen.render",
        json!({ "width": 2, "height": 2, "pixels": "00000000" }),
    );
    assert_eq!(short_buffer["code"], json!(-32602));

    let bad_crop = client.err(
        5,
        "screen.render",
        json!({
            "width": 2, "height": 2, "pixels": solid(2, 2, [1, 2, 3]),
            "crop": { "x": 2, "y": 0, "width": 1, "height": 1 },
        }),
    );
    assert_eq!(bad_crop["code"], json!(-32602));

    let bad_format = client.err(
        6,
        "screen.render",
        json!({ "width": 1, "height": 1, "format": "cmyk", "pixels": "00000000" }),
    );
    assert_eq!(bad_format["code"], json!(-32602));
}

// -------------------------------------------------------------------- system

#[test]
fn system_info_returns_the_panel_frame_locally() {
    let harness = Harness::start();
    let mut client = harness.client();
    let info = client.ok(1, "system.info", json!({ "mount": "/", "interval_ms": 10 }));
    assert_eq!(info["written"], json!(false));
    assert_eq!(info["mount"], json!("/"));
    assert_eq!(info["interval_ms"], json!(10));
    assert!(info["frame_hex"].as_str().unwrap().starts_with("22"));
    assert_eq!(info["frame_hex"].as_str().unwrap().len(), 64 * 2);
    assert!(info["panel"].is_object());
    assert!(info["metrics"].is_object());
    assert!(info["unavailable"].is_array());

    let missing = client.err(
        2,
        "system.info",
        json!({ "mount": "/nao/existe/mesmo", "interval_ms": 0 }),
    );
    assert_eq!(missing["code"], json!(-32602));

    let too_long = client.err(
        3,
        "system.info",
        json!({ "mount": "/", "interval_ms": 2001 }),
    );
    assert_eq!(too_long["code"], json!(-32602));
}
