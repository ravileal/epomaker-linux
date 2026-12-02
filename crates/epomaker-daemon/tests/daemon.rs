//! Testes de ponta a ponta: sobem o binário `epomakerd` de verdade, com a
//! fonte simulada, e conversam pelo socket.
//!
//! Nenhum teste abre `/dev/hidraw`: o backend simulado é escolhido por
//! `--simulated`/`EPOMAKERD_SIM=1`, e cada caso usa o seu próprio
//! `XDG_RUNTIME_DIR`, então dois testes nunca disputam o mesmo socket.
//!
//! O que se prova aqui é o contrato, não o codec (que já tem testes próprios):
//! caminho feliz de cada método, as recusas (sem `confirm`, sem backup,
//! identidade trocada, escrita concorrente), o enquadramento (JSON quebrado,
//! linha gigante) e o que acontece quando o cliente cai no meio.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_epomakerd");

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Harness {
    dir: PathBuf,
    socket: PathBuf,
    backup_dir: PathBuf,
    child: Child,
}

impl Harness {
    fn start(pid: u16) -> Harness {
        Self::start_with(pid, &[])
    }

    fn start_with(sim_pid: u16, extra: &[&str]) -> Harness {
        let dir = std::env::temp_dir().join(format!(
            "epomakerd-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).expect("run dir");
        fs::create_dir_all(dir.join("backups")).expect("backup dir");
        let socket = dir.join("run").join("epomaker").join("epomakerd.sock");
        let backup_dir = dir.join("backups");
        let log = fs::File::create(dir.join("daemon.log")).expect("log");
        let child = Command::new(BIN)
            .arg("--simulated")
            .arg("--socket")
            .arg(&socket)
            .arg("--backup-dir")
            .arg(&backup_dir)
            .args(extra)
            .env("XDG_RUNTIME_DIR", dir.join("run"))
            .env("EPOMAKERD_SIM_PID", sim_pid.to_string())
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

    fn backup_path(&self) -> PathBuf {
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
        let stream = UnixStream::connect(path).unwrap_or_else(|err| {
            panic!("connect em {}: {err}", path.display())
        });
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
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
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
        serde_json::from_str(line.trim_end()).unwrap_or_else(|err| {
            panic!("resposta não é JSON: {err}\nlinha: {line}")
        })
    }

    /// `result` de uma chamada que precisa ter dado certo.
    fn ok(&mut self, id: i64, method: &str, params: Value) -> Value {
        let reply = self.call(id, method, params);
        assert!(
            reply.get("error").is_none(),
            "{method} falhou: {reply}"
        );
        reply["result"].clone()
    }

    /// `error` de uma chamada que precisa ter sido recusada.
    fn err(&mut self, id: i64, method: &str, params: Value) -> Value {
        let reply = self.call(id, method, params);
        assert!(
            reply.get("error").is_some(),
            "{method} deveria ter sido recusado: {reply}"
        );
        reply["error"].clone()
    }
}

fn capture(client: &mut Client, path: &Path) -> Value {
    client.ok(
        1,
        "backup.create",
        json!({ "path": path.display().to_string() }),
    )
}

/// Bytes de um slot, lidos por `keymap.read` (página que contém o slot).
fn slot_bytes(client: &mut Client, layer: &str, profile: u64, slot: u64) -> String {
    let page = (slot / 14) as u64;
    let result = client.ok(
        99,
        "keymap.read",
        json!({
            "layer": layer,
            "profile": profile,
            "page_from": page,
            "page_to": page,
        }),
    );
    let slots = result["pages"][0]["slots"].as_array().expect("slots");
    for entry in slots {
        if entry["slot"].as_u64() == Some(slot) {
            return entry["bytes"].as_str().expect("bytes").to_string();
        }
    }
    panic!("slot {slot} não veio na leitura: {result}");
}

// ------------------------------------------------------------------ arranque

#[test]
fn ping_and_version_describe_the_service() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();

    let pong = client.ok(1, "ping", json!({}));
    assert_eq!(pong["pong"], json!(true));

    let version = client.ok(2, "version", json!({}));
    assert_eq!(version["name"], json!("epomakerd"));
    assert_eq!(version["protocol"], json!("jsonrpc-2.0"));
    assert_eq!(version["transport"], json!("unix-socket"));
    assert_eq!(version["backend"], json!("simulated"));
    assert_eq!(
        version["socket"].as_str().unwrap(),
        harness.socket.display().to_string()
    );
    let methods: Vec<&str> = version["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m.as_str().unwrap())
        .collect();
    assert!(methods.contains(&"devices.list"));
    assert!(methods.contains(&"keymap.apply"));
    assert_eq!(version["watch"], json!("watch.subscribe"));
}

#[test]
fn refuses_to_share_the_socket_with_a_live_daemon() {
    let harness = Harness::start(0x5041);
    // O pid do `.pid` irmão é o do daemon vivo: subir de novo tem de falhar.
    let pid_file = harness.socket.with_file_name("epomakerd.pid");
    assert!(pid_file.exists(), "o daemon grava o pid irmão");
    let output = Command::new(BIN)
        .arg("--simulated")
        .arg("--socket")
        .arg(&harness.socket)
        .arg("--backup-dir")
        .arg(&harness.backup_dir)
        .env("XDG_RUNTIME_DIR", harness.dir.join("run"))
        .output()
        .expect("segunda instância");
    assert!(!output.status.success(), "a segunda instância tem de sair com erro");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("pid"),
        "o erro tem de nomear o pid dono: {stderr}"
    );
    // O daemon original continua atendendo.
    let mut client = harness.client();
    assert_eq!(client.ok(1, "ping", json!({}))["pong"], json!(true));
}

#[test]
fn reclaims_a_stale_socket_whose_pid_is_dead() {
    let dir = std::env::temp_dir().join(format!(
        "epomakerd-stale-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    let socket_dir = dir.join("run").join("epomaker");
    fs::create_dir_all(&socket_dir).expect("dir");
    let socket = socket_dir.join("epomakerd.sock");
    fs::write(&socket, b"").expect("socket de mentira");
    // pid 999999 não existe: o arquivo é órfão e pode ser removido.
    fs::write(socket_dir.join("epomakerd.pid"), "999999\n").expect("pid");

    let child = Command::new(BIN)
        .arg("--simulated")
        .arg("--socket")
        .arg(&socket)
        .arg("--backup-dir")
        .arg(dir.join("backups"))
        .env("XDG_RUNTIME_DIR", dir.join("run"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");
    let mut child = child;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut ready = false;
    while Instant::now() < deadline {
        if UnixStream::connect(&socket).is_ok() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&dir);
    assert!(ready, "o socket órfão deveria ter sido reclamado");
}

// ------------------------------------------------------------------- devices

#[test]
fn devices_list_reports_attached_board_and_backup_presence() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();

    let before = client.ok(1, "devices.list", json!({}));
    assert_eq!(before["attached"], json!(1));
    let board = before["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["attached"] == json!(true))
        .expect("placa anexada")
        .clone();
    assert_eq!(board["usb"], json!("3151:5041"));
    assert_eq!(board["family"], json!("yc500"));
    assert_eq!(board["variant"], json!("royuan-yc500"));
    assert_eq!(board["scope"], json!("yc500"));
    assert_eq!(board["backup_exists"], json!(false));
    assert_eq!(board["addressable"], json!(true));

    capture(&mut client, &harness.backup_path());

    let after = client.ok(2, "devices.list", json!({}));
    let board = after["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["attached"] == json!(true))
        .expect("placa anexada")
        .clone();
    assert_eq!(board["backup_exists"], json!(true));
    assert_eq!(
        board["backup"].as_str().unwrap(),
        harness.backup_path().display().to_string()
    );
}

#[test]
fn devices_probe_answers_identify_first_directly() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();

    let probe = client.ok(1, "devices.probe", json!({ "vid": 0x3151, "pid": 0x5041 }));
    assert_eq!(probe["ok"], json!(true));
    assert_eq!(probe["opcode"], json!("0x8f"));
    assert_eq!(probe["transport"], json!("direct"));
    assert!(probe["reply"].as_str().unwrap().starts_with("8f"));

    // Posicional também é aceito, porque é o que `epomakerd` documenta.
    let positional = client.ok(2, "devices.probe", json!([0x3151, 0x5041]));
    assert_eq!(positional["ok"], json!(true));

    let missing = client.err(3, "devices.probe", json!({ "vid": 0x1234, "pid": 0x0001 }));
    assert_eq!(missing["code"], json!(-32007));
    assert_eq!(missing["data"]["kind"], json!("no-device"));
}

// -------------------------------------------------------------------- backup

#[test]
fn backup_create_returns_path_sha_and_section_counts() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();
    let path = harness.dir.join("captura.epbk");

    let created = capture(&mut client, &path);
    assert_eq!(created["path"].as_str().unwrap(), path.display().to_string());
    let sha = created["sha256"].as_str().expect("sha256");
    assert_eq!(sha.len(), 64);
    assert!(sha.chars().all(|c| c.is_ascii_hexdigit()));

    let sections = &created["sections"];
    assert_eq!(sections["identity"], json!(1));
    assert_eq!(sections["keymap"], json!(16), "8 perfis × 2 camadas");
    assert_eq!(sections["profiles"], json!(8));
    assert_eq!(sections["macros"], json!(0));
    assert_eq!(sections["lighting"], json!(1));
    assert_eq!(sections["slots_stored"], json!(2048));
    assert!(sections["slots_set"].as_u64().unwrap() > 0);
    assert!(created["bytes"].as_u64().unwrap() > 0);
    assert_eq!(created["identity"]["variant"], json!("royuan-yc500"));
    assert!(path.exists(), "o arquivo tem de existir no caminho pedido");

    // O arquivo é o contêiner versionado de verdade.
    let text = fs::read_to_string(&path).expect("arquivo");
    assert!(text.starts_with("EPOMAKER-BACKUP 1"));
    assert!(text.trim_end().lines().last().unwrap().starts_with("SHA256 "));

    // Repetir a captura do mesmo estado dá o mesmo conteúdo.
    let again = capture(&mut client, &harness.dir.join("captura-2.epbk"));
    assert_eq!(again["sections"], created["sections"]);
}

#[test]
fn backup_diff_counts_semantic_changes() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();
    let before = harness.dir.join("a.epbk");
    let after = harness.dir.join("b.epbk");
    capture(&mut client, &before);
    capture(&mut client, &harness.backup_path());

    let applied = client.ok(
        2,
        "keymap.apply",
        json!({
            "layer": "base",
            "slot": 12,
            "value": "hid:66",
            "confirm": "yes",
        }),
    );
    assert_eq!(applied["applied"], json!(true));
    capture(&mut client, &after);

    let diff = client.ok(
        3,
        "backup.diff",
        json!({ "a": before.display().to_string(), "b": after.display().to_string() }),
    );
    assert_eq!(diff["counts"]["slots"], json!(1));
    assert_eq!(diff["counts"]["lighting"], json!(0));
    assert_eq!(diff["counts"]["identity"], json!(false));
    assert_eq!(diff["counts"]["total"], json!(1));
    assert!(diff["changes"][0]["describe"]
        .as_str()
        .unwrap()
        .contains("perfil 0"));
}

#[test]
fn backup_restore_refuses_a_file_from_another_board() {
    let owner = Harness::start(0x5041);
    let mut owner_client = owner.client();
    let path = owner.dir.join("dono.epbk");
    capture(&mut owner_client, &path);

    let intruder = Harness::start(0x5042);
    let mut client = intruder.client();
    let error = client.err(
        1,
        "backup.restore",
        json!({ "path": path.display().to_string(), "confirm": "yes" }),
    );
    assert_eq!(error["code"], json!(-32003));
    assert_eq!(error["data"]["kind"], json!("identity-mismatch"));
    assert!(error["message"].as_str().unwrap().contains("5041"));

    // Nada foi escrito: a leitura continua igual ao estado semeado.
    let slot = slot_bytes(&mut client, "base", 0, 12);
    assert_ne!(slot, "00000000");
}

#[test]
fn backup_restore_requires_confirm_and_then_writes_back() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();
    let backup = harness.backup_path();
    capture(&mut client, &backup);
    let original = slot_bytes(&mut client, "base", 0, 12);

    client.ok(
        2,
        "keymap.apply",
        json!({ "layer": "base", "slot": 12, "value": "hid:66", "confirm": "yes" }),
    );
    assert_ne!(slot_bytes(&mut client, "base", 0, 12), original);

    let refused = client.err(
        3,
        "backup.restore",
        json!({ "path": backup.display().to_string() }),
    );
    assert_eq!(refused["code"], json!(-32001));
    assert_eq!(refused["data"]["kind"], json!("confirm-required"));
    assert!(refused["data"]["plan"]["opcodes"]["write"].is_array());
    assert_ne!(slot_bytes(&mut client, "base", 0, 12), original, "sem confirm nada muda");

    let restored = client.ok(
        4,
        "backup.restore",
        json!({ "path": backup.display().to_string(), "confirm": "yes" }),
    );
    assert_eq!(restored["restored"], json!(true));
    assert_eq!(restored["writes"], json!(1));
    assert_eq!(restored["changes"]["slots"], json!(1));
    assert_eq!(slot_bytes(&mut client, "base", 0, 12), original);

    // Repetir o restore no estado do alvo não escreve nada (idempotente).
    let again = client.ok(
        5,
        "backup.restore",
        json!({ "path": backup.display().to_string(), "confirm": "yes" }),
    );
    assert_eq!(again["restored"], json!(false));
    assert_eq!(again["already_at_target"], json!(true));
    assert_eq!(again["writes"], json!(0));
}

// -------------------------------------------------------------------- keymap

#[test]
fn keymap_read_returns_the_requested_page_range() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();

    let read = client.ok(
        1,
        "keymap.read",
        json!({ "layer": "base", "profile": 0, "page_from": 0, "page_to": 1 }),
    );
    assert_eq!(read["family"], json!("yc500"));
    assert_eq!(read["layer"], json!("base"));
    let pages = read["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0]["page"], json!(0));
    assert_eq!(pages[0]["length"], json!(56));
    assert_eq!(pages[0]["slots"].as_array().unwrap().len(), 14);
    assert_eq!(pages[1]["slots"][0]["slot"], json!(14));

    // Faixa fora da família é erro de parâmetro, não leitura parcial.
    let error = client.err(
        2,
        "keymap.read",
        json!({ "layer": "base", "page_from": 0, "page_to": 99 }),
    );
    assert_eq!(error["code"], json!(-32602));

    let bad_layer = client.err(3, "keymap.read", json!({ "layer": "middle" }));
    assert_eq!(bad_layer["code"], json!(-32602));
}

#[test]
fn keymap_apply_refuses_without_confirm_and_without_backup() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();

    // Sem backup em disco a recusa vem antes de qualquer confirmação.
    let no_backup = client.err(
        1,
        "keymap.apply",
        json!({ "layer": "base", "slot": 12, "value": "hid:66", "confirm": "yes" }),
    );
    assert_eq!(no_backup["code"], json!(-32002));
    assert_eq!(no_backup["data"]["kind"], json!("backup-required"));
    assert!(no_backup["data"]["plan"]["opcodes"]["write"][0]
        .as_str()
        .unwrap()
        .starts_with("0x"));

    capture(&mut client, &harness.backup_path());
    let before = slot_bytes(&mut client, "base", 0, 12);

    let no_confirm = client.err(
        2,
        "keymap.apply",
        json!({ "layer": "base", "slot": 12, "value": "hid:66" }),
    );
    assert_eq!(no_confirm["code"], json!(-32001));
    assert_eq!(no_confirm["data"]["plan"]["opcodes"]["write"], json!(["0x13"]));
    // `GET_KEYMATRIX` do yc500 resolve em 0x89: é com ele que a página volta.
    assert_eq!(no_confirm["data"]["plan"]["opcodes"]["verify"], json!(["0x89"]));
    assert_eq!(slot_bytes(&mut client, "base", 0, 12), before);

    // `confirm` tem de ser exatamente a palavra combinada.
    let wrong = client.err(
        3,
        "keymap.apply",
        json!({ "layer": "base", "slot": 12, "value": "hid:66", "confirm": "true" }),
    );
    assert_eq!(wrong["code"], json!(-32001));
    assert_eq!(slot_bytes(&mut client, "base", 0, 12), before);
}

#[test]
fn keymap_apply_with_confirm_reports_opcodes_and_reads_back() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();
    capture(&mut client, &harness.backup_path());

    let applied = client.ok(
        1,
        "keymap.apply",
        json!({
            "layer": "base",
            "profile": 0,
            "slot": 12,
            "value": "hid:66",
            "confirm": "yes",
        }),
    );
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(applied["slot"], json!(12));
    assert_eq!(applied["opcodes"]["write"], json!(["0x13"]));
    assert_eq!(applied["opcodes"]["verify"], json!(["0x89"]));
    assert_eq!(applied["writes"], json!(1));
    assert_eq!(applied["pages_verified"], json!(1));
    assert_eq!(
        applied["value"], json!("00 00 66 00"),
        "HID usage 0x66 no formato do firmware: [0x00, 0x00, usage, 0x00]"
    );
    assert_eq!(slot_bytes(&mut client, "base", 0, 12), "00 00 66 00");

    // Repetir o mesmo valor é seguro (idempotente onde o hardware permite).
    let again = client.ok(
        2,
        "keymap.apply",
        json!({ "layer": "base", "slot": 12, "value": "hid:66", "confirm": "yes" }),
    );
    assert_eq!(again["applied"], json!(true));
    assert_eq!(slot_bytes(&mut client, "base", 0, 12), "00 00 66 00");

    // A camada Fn usa outro opcode de escrita (0x15 no yc500).
    let fn_apply = client.ok(
        3,
        "keymap.apply",
        json!({ "layer": "fn", "slot": 3, "value": "consumer:00E9", "confirm": "yes" }),
    );
    assert_eq!(fn_apply["opcodes"]["write"], json!(["0x15"]));
}

// ------------------------------------------------------------------ lighting

#[test]
fn lighting_read_and_apply_round_trip() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();
    capture(&mut client, &harness.backup_path());

    let before = client.ok(1, "lighting.read", json!({}));
    assert_eq!(before["mode"], json!(2));
    assert_eq!(before["brightness"], json!(180));
    assert_eq!(before["color"], json!("204080"));
    assert_eq!(before["rgb"], json!([0x20, 0x40, 0x80]));

    let refused = client.err(
        2,
        "lighting.apply",
        json!({ "mode": 4, "speed": 2, "brightness": 200, "color": "ff0000" }),
    );
    assert_eq!(refused["code"], json!(-32001));
    assert_eq!(refused["data"]["plan"]["opcodes"]["write"], json!(["0x07"]));

    let applied = client.ok(
        3,
        "lighting.apply",
        json!({
            "mode": 4,
            "speed": 2,
            "brightness": 200,
            "color": "#ff0000",
            "confirm": "yes",
        }),
    );
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(applied["opcodes"]["write"], json!(["0x07"]));

    let after = client.ok(4, "lighting.read", json!({}));
    assert_eq!(after["mode"], json!(4));
    assert_eq!(after["speed"], json!(2));
    assert_eq!(after["brightness"], json!(200));
    assert_eq!(after["color"], json!("ff0000"));

    // O alias documentado é o mesmo método, com a mesma exigência.
    let alias = client.err(
        5,
        "lighting.apply.confirm",
        json!({ "mode": 1, "brightness": 10 }),
    );
    assert_eq!(alias["code"], json!(-32001));
}

// ------------------------------------------------------------ concorrência

#[test]
fn two_concurrent_writers_second_gets_a_busy_error() {
    let harness = Harness::start_with(0x5041, &["--sim-write-delay-ms", "200"]);
    let mut setup = harness.client();
    capture(&mut setup, &harness.backup_path());

    let mut first = harness.client();
    let mut second = harness.client();
    let socket = harness.socket.clone();
    let handle = std::thread::spawn(move || {
        first.ok(
            1,
            "keymap.apply",
            json!({ "layer": "base", "slot": 1, "value": "hid:04", "confirm": "yes" }),
        )
    });

    // Espera a primeira escrita entrar em andamento.
    std::thread::sleep(Duration::from_millis(120));
    let busy = second.err(
        2,
        "keymap.apply",
        json!({ "layer": "base", "slot": 2, "value": "hid:05", "confirm": "yes" }),
    );
    assert_eq!(busy["code"], json!(-32004));
    assert_eq!(busy["data"]["kind"], json!("busy"));

    let applied = handle.join().expect("primeira escrita");
    assert_eq!(applied["applied"], json!(true));

    // Depois que a primeira termina, a sessão está livre outra vez.
    let _ = UnixStream::connect(&socket).expect("socket vivo");
    let later = second.ok(
        3,
        "keymap.apply",
        json!({ "layer": "base", "slot": 2, "value": "hid:05", "confirm": "yes" }),
    );
    assert_eq!(later["applied"], json!(true));
}

#[test]
fn a_client_that_disconnects_mid_request_does_not_lock_the_device() {
    let harness = Harness::start_with(0x5041, &["--sim-write-delay-ms", "150"]);
    let mut setup = harness.client();
    capture(&mut setup, &harness.backup_path());

    {
        let mut ghost = harness.client();
        ghost.send(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "keymap.apply",
                "params": {
                    "layer": "base", "slot": 7, "value": "hid:07", "confirm": "yes"
                }
            })
            .to_string(),
        );
        // Fecha sem ler a resposta.
    }

    // O guard da escrita é liberado no Drop do pedido órfão.
    std::thread::sleep(Duration::from_millis(600));
    let mut client = harness.client();
    let applied = client.ok(
        2,
        "keymap.apply",
        json!({ "layer": "base", "slot": 8, "value": "hid:08", "confirm": "yes" }),
    );
    assert_eq!(applied["applied"], json!(true));
}

// ---------------------------------------------------------------- protocolo

#[test]
fn malformed_json_is_a_parse_error_and_the_connection_survives() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();

    client.send("{isto não é json");
    let error = client.read();
    assert_eq!(error["error"]["code"], json!(-32700));
    assert_eq!(error["id"], json!(null));
    assert!(error["error"]["message"].as_str().unwrap().contains("JSON"));

    // A conexão continua utilizável.
    assert_eq!(client.ok(1, "ping", json!({}))["pong"], json!(true));

    // Requisição sem método e versão errada também são -32600.
    client.send(r#"{"jsonrpc":"2.0","id":9}"#);
    assert_eq!(client.read()["error"]["code"], json!(-32600));
    client.send(r#"{"jsonrpc":"1.0","id":10,"method":"ping"}"#);
    assert_eq!(client.read()["error"]["code"], json!(-32600));
}

#[test]
fn unknown_method_is_a_method_not_found_error() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();
    let error = client.err(1, "keymap.explode", json!({}));
    assert_eq!(error["code"], json!(-32601));
}

#[test]
fn oversized_line_is_rejected_and_the_connection_closed() {
    let harness = Harness::start_with(0x5041, &["--max-line", "128"]);
    let mut client = harness.client();

    let huge = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "ping",
        "params": { "padding": "x".repeat(400) },
    })
    .to_string();
    client.send(&huge);

    let error = client.read();
    assert_eq!(error["error"]["code"], json!(-32008));
    assert_eq!(error["error"]["data"]["kind"], json!("line-too-long"));
    assert_eq!(error["error"]["data"]["limit"], json!(128));

    // O daemon fecha a conexão: a próxima leitura encontra EOF.
    let mut line = String::new();
    let read = client.reader.read_line(&mut line).expect("read");
    assert_eq!(read, 0, "a conexão deveria ter sido encerrada");
}

// ---------------------------------------------------------------- watch

#[test]
fn watch_subscribe_streams_the_documented_events() {
    let harness = Harness::start(0x5041);
    let mut watcher = harness.client();
    let hello = watcher.call(1, "watch.subscribe", json!({}));
    let result = &hello["result"];
    assert_eq!(result["subscribed"], json!(true));
    let events: Vec<&str> = result["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e.as_str().unwrap())
        .collect();
    assert_eq!(
        events,
        vec![
            "device-added",
            "device-removed",
            "device-state",
            "backup-created",
            "write-applied",
            "error"
        ]
    );
    assert_eq!(result["devices"][0]["usb"], json!("3151:5041"));

    let mut client = harness.client();
    capture(&mut client, &harness.backup_path());
    let event = watcher.read();
    assert_eq!(event["method"], json!("watch.event"));
    assert_eq!(event["params"]["event"], json!("backup-created"));
    assert_eq!(event["params"]["data"]["usb"], json!("3151:5041"));
    assert_eq!(event["params"]["data"]["sha256"].as_str().unwrap().len(), 64);

    client.ok(
        2,
        "keymap.apply",
        json!({ "layer": "base", "slot": 5, "value": "hid:05", "confirm": "yes" }),
    );
    let event = watcher.read();
    assert_eq!(event["params"]["event"], json!("write-applied"));
    assert_eq!(event["params"]["data"]["method"], json!("keymap.apply"));
    assert_eq!(event["params"]["data"]["writes"], json!(1));
}

#[test]
fn gen2_board_uses_its_own_opcodes_and_page_grid() {
    // `EPOMAKERD_SIM_VARIANT=gen2` faz o simulador falar a outra família: o
    // mesmo slot tem outro opcode de escrita e a camada tem 10 páginas.
    let dir = std::env::temp_dir().join(format!(
        "epomakerd-gen2-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("run")).expect("run");
    fs::create_dir_all(dir.join("backups")).expect("backups");
    let socket = dir.join("run").join("epomaker").join("epomakerd.sock");
    let child = Command::new(BIN)
        .arg("--simulated")
        .arg("--socket")
        .arg(&socket)
        .arg("--backup-dir")
        .arg(dir.join("backups"))
        .env("XDG_RUNTIME_DIR", dir.join("run"))
        .env("EPOMAKERD_SIM_VARIANT", "gen2")
        .env("EPOMAKERD_WATCH_INTERVAL_MS", "50")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn gen2");
    let mut child = child;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && UnixStream::connect(&socket).is_err() {
        std::thread::sleep(Duration::from_millis(20));
    }

    let mut client = Client::connect(&socket);
    let list = client.ok(1, "devices.list", json!({}));
    assert_eq!(list["devices"][0]["family"], json!("gen2"));
    assert_eq!(list["devices"][0]["variant"], json!("royuan-gen2"));
    assert_eq!(list["devices"][0]["scope"], json!("rongyuan-v1"));

    let created = capture(&mut client, &dir.join("backups").join("3151-5041.epbk"));
    // 8 perfis × 2 camadas × 10 páginas no gen2.
    assert_eq!(created["sections"]["keymap"], json!(16));
    assert_eq!(created["sections"]["slots_stored"], json!(2048));

    let read = client.ok(
        3,
        "keymap.read",
        json!({ "layer": "base", "page_from": 9, "page_to": 9 }),
    );
    assert_eq!(read["pages"][0]["length"], json!(8), "a 10ª página do gen2 tem 8 bytes");

    let applied = client.ok(
        4,
        "keymap.apply",
        json!({ "layer": "base", "slot": 127, "value": "hid:04", "confirm": "yes" }),
    );
    // No gen2 o slot único usa `SET_KEYMATRIX` (0x0A), não o 0x13 do yc500.
    assert_eq!(applied["opcodes"]["write"], json!(["0x0a"]));

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unaddressable_slot_is_a_parameter_error_not_a_device_error() {
    let harness = Harness::start(0x5041);
    let mut client = harness.client();
    capture(&mut client, &harness.backup_path());

    // O yc500 transmite 9 páginas = 504 bytes: o slot 126 não tem caminho.
    let error = client.err(
        2,
        "keymap.apply",
        json!({ "layer": "base", "slot": 126, "value": "hid:04", "confirm": "yes" }),
    );
    assert_eq!(error["code"], json!(-32602));
    assert!(error["message"].as_str().unwrap().contains("slot 126"));
}
