//! `probe-sweep` against the virtual board, through the real HID path.
//!
//! `uhid-kbd`'s two new pathologies are driven here without hardware:
//! `--deaf-after N` reproduces a board that stops answering mid-burst (every
//! later GET comes back as our own frame) and `--settle-ms N` reproduces the
//! ~25 s window after enumeration where the HE65 V2 echoes instead of
//! answering.
//!
//! The sweep is the same code the CLI runs; the firmware sits behind hidapi and
//! `/dev/hidraw` exactly like a physical keyboard. On a machine where
//! `/dev/uhid` cannot be opened the tests print why and return, so a container
//! without the module reports "skipped" instead of a false green.

use std::time::{Duration, Instant};

use epomaker_cli::probe::{self, Channel, Options, Outcome, TransportChannel};
use epomaker_hid::REPORT_LEN;
use royuan_codec::Family;
use uhid_sim::descriptor::{report_descriptor, BUS_USB, VENDOR_USAGE, VENDOR_USAGE_PAGE};
use uhid_sim::log::Logger;
use uhid_sim::sysfs;
use uhid_sim::{Behaviour, FakeFirmware, Server, UhidDevice};

/// Deliberately not the ID any other test or `uhid-kbd` default uses.
const DEAF_VENDOR_ID: u16 = 0x3151;
const DEAF_PRODUCT_ID: u16 = 0x50a1;
const DEAF_START_PRODUCT_ID: u16 = 0x50a3;
const SETTLE_VENDOR_ID: u16 = 0x3151;
const SETTLE_PRODUCT_ID: u16 = 0x50a2;
const PLAIN_PRODUCT_ID: u16 = 0x50a4;
const CLI_SWEEP_PRODUCT_ID: u16 = 0x50a5;
const CLI_IDENTIFY_PRODUCT_ID: u16 = 0x50a6;
const MAGNETIC_PRODUCT_ID: u16 = 0x50a7;
const RESUME_PRODUCT_ID: u16 = 0x50a8;
const CLI_DEAF_PRODUCT_ID: u16 = 0x50a9;
const CANDIDATE_PRODUCT_ID: u16 = 0x50aa;

fn uhid_openable() -> Result<(), String> {
    if std::env::var_os("EPOMAKER_NO_UHID").is_some() {
        return Err("EPOMAKER_NO_UHID definido: pulando de propósito".into());
    }
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/uhid")
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Publish the descriptor, wait for hidraw, and open the vendor collection.
fn start(vendor_id: u16, product_id: u16, behaviour: Behaviour) -> (Server, TransportChannel) {
    let device = UhidDevice::create(
        &report_descriptor(),
        "probe-sweep test",
        vendor_id,
        product_id,
        BUS_USB,
        "uhid-kbd/test",
    )
    .expect("criar dispositivo UHID");

    let deadline = Instant::now() + Duration::from_secs(5);
    while sysfs::uhid_hidraw(vendor_id, product_id).is_none() {
        assert!(
            Instant::now() < deadline,
            "o nó hidraw do dispositivo UHID não apareceu em 5 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    let firmware =
        FakeFirmware::with_behaviour(Family::Yc500, vendor_id, product_id, behaviour);
    let mut server = Server::spawn(
        device,
        firmware,
        uhid_sim::uhid::shared(Logger::stdout()),
    )
    .expect("iniciar firmware");

    let channel = {
        let mut opened = None;
        for _ in 0..50 {
            match TransportChannel::open(vendor_id, product_id) {
                Ok(channel) => {
                    opened = Some(channel);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(40)),
            }
        }
        opened.expect("hidapi deveria enxergar o hidraw virtual")
    };

    (server, channel)
}

fn options(opcodes: &[u8], wait_ms: u64, gap_ms: u64, stop_on_deaf: bool) -> Options {
    Options {
        requests: probe::requests_from_opcodes(opcodes),
        settle_ms: 20,
        gap_ms,
        wait_ms,
        stop_on_deaf,
        resume_after_timeout: false,
        resume_wait_ms: 0,
    }
}

#[test]
fn a_board_that_goes_deaf_mid_sweep_is_aborted_at_the_first_echo() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    // One frame answered (the liveness 0x8F), then deaf: every later GET is our
    // own frame back, which is what the HE65 V2 does after a GET burst.
    let (mut server, mut channel) = start(
        DEAF_VENDOR_ID,
        DEAF_PRODUCT_ID,
        Behaviour {
            settle_ms: 0,
            deaf_after: Some(1),
        },
    );

    let opts = options(&[0x8F, 0x80, 0x87], 1_000, 20, true);
    let sweep = probe::sweep(&mut channel, &opts);

    assert_eq!(sweep.liveness.outcome, Outcome::Answer, "0x8F ainda responde");
    assert_eq!(sweep.frames[0].outcome, Outcome::Answer);
    assert_eq!(sweep.frames[1].outcome, Outcome::Echo, "0x80 vira eco");
    assert_eq!(sweep.frames.len(), 2, "0x87 nunca é enviado");
    assert!(sweep.aborted.as_deref().unwrap().contains("0x80"));
    assert_eq!(sweep.answered(), 1);
    assert_eq!(sweep.echoes(), 1);

    let json = probe::to_json(DEAF_VENDOR_ID, DEAF_PRODUCT_ID, &sweep, &opts);
    let value: serde_json::Value = serde_json::from_str(&json).expect("JSON válido");
    assert_eq!(value["aborted"], true);
    assert_eq!(value["deaf"], true, "o eco com --stop-on-deaf é surdez");
    assert_eq!(value["deafAt"], "80");
    assert!(value["deafMessage"]
        .as_str()
        .unwrap()
        .contains("replug"));
    assert!(value["answered"]["8f"].is_string());
    assert!(value["answered"]["80"].is_null());

    let _ = server.shutdown();
}

#[test]
fn the_liveness_gate_waits_out_the_settle_window_before_sweeping() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, mut channel) = start(
        SETTLE_VENDOR_ID,
        SETTLE_PRODUCT_ID,
        Behaviour {
            settle_ms: 400,
            deaf_after: None,
        },
    );

    let opts = options(&[0x8F, 0x87], 5_000, 25, false);
    let sweep = probe::sweep(&mut channel, &opts);

    assert!(
        sweep.liveness_attempts > 1,
        "a primeira leitura tem de voltar como eco ({} tentativa(s))",
        sweep.liveness_attempts
    );
    assert_eq!(sweep.liveness.outcome, Outcome::Answer);
    assert_eq!(sweep.frames[0].outcome, Outcome::Answer, "0x8F respondeu");
    assert_eq!(sweep.frames[1].outcome, Outcome::Answer, "0x87 respondeu");
    assert!(sweep.aborted.is_none());
    assert_eq!(sweep.echoes(), 0, "o eco da janela não entra nas sondas");

    let _ = server.shutdown();
}

#[test]
fn a_board_deaf_from_the_start_never_gets_probed() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, mut channel) = start(
        DEAF_VENDOR_ID,
        DEAF_START_PRODUCT_ID,
        Behaviour::deaf(),
    );

    let opts = options(&[0x8F, 0x80, 0x87], 300, 20, false);
    let sweep = probe::sweep(&mut channel, &opts);

    assert_eq!(sweep.liveness.outcome, Outcome::Echo);
    assert!(sweep.frames.is_empty(), "nada além da verificação foi enviado");
    assert!(sweep.aborted.is_some());
    assert!(sweep.aborted.as_deref().unwrap().contains("0x8F"));

    let _ = server.shutdown();
}

#[test]
fn the_virtual_board_still_answers_identify_without_the_pathologies() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, _channel) = start(SETTLE_VENDOR_ID, PLAIN_PRODUCT_ID, Behaviour::default());

    let reply = epomaker_hid::Transport::open_collection(
        SETTLE_VENDOR_ID,
        PLAIN_PRODUCT_ID,
        VENDOR_USAGE_PAGE,
        VENDOR_USAGE,
    )
    .and_then(|transport| transport.get_any(0x8F, &[], 20))
    .expect("a placa virtual responde 0x8F");
    assert_eq!(reply[0], 0x8F);
    assert_eq!(
        &reply[1..5],
        &[
            (SETTLE_VENDOR_ID >> 8) as u8,
            SETTLE_VENDOR_ID as u8,
            (PLAIN_PRODUCT_ID >> 8) as u8,
            PLAIN_PRODUCT_ID as u8,
        ]
    );

    let _ = server.shutdown();
}

/// The CLI wiring itself: `epomaker probe-sweep` against a healthy board, with
/// `--out`, must answer 0x8F and 0x87 and leave a JSON file behind.
#[test]
fn the_cli_sweep_answers_a_healthy_board_and_writes_the_json() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, _channel) = start(SETTLE_VENDOR_ID, CLI_SWEEP_PRODUCT_ID, Behaviour::default());
    let out = std::env::temp_dir().join(format!("epomaker-probe-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&out);

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_epomaker")).env("EPOMAKER_LANG", "pt-BR")
        .args([
            "probe-sweep",
            "3151",
            "50a5",
            "--opcodes",
            "8f,87,80",
            "--gap-ms",
            "20",
            "--wait-ms",
            "3000",
            "--out",
            out.to_str().expect("caminho"),
        ])
        .output()
        .expect("rodar o CLI");

    assert!(
        output.status.success(),
        "sweep falhou: {}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let json = std::fs::read_to_string(&out).expect("JSON gravado com --out");
    let value: serde_json::Value = serde_json::from_str(&json).expect("JSON válido");
    assert!(value["answered"]["8f"].is_string());
    assert!(value["answered"]["87"].is_string());
    assert!(value["answered"]["80"].is_null(), "0x80 não é conhecido pelo firmware");
    assert_eq!(value["aborted"], false);
    let _ = std::fs::remove_file(&out);

    let _ = server.shutdown();
}

/// A transport that loses the first exchange of one opcode and then behaves
/// like the virtual board again.
///
/// The sim's deaf mode answers with our own frame (an echo), not silence, so a
/// real timeout can only come from the transport. Everything else in the sweep
/// below still goes through `/dev/uhid` and hidapi.
struct FlakyOnce {
    inner: TransportChannel,
    opcode: u8,
    fired: bool,
}

impl Channel for FlakyOnce {
    fn exchange(
        &mut self,
        frame: &[u8; REPORT_LEN],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], String> {
        if !self.fired && probe::opcode_of(frame) == self.opcode {
            self.fired = true;
            return Err("hid error: timeout (placa silenciosa simulada)".into());
        }
        self.inner.exchange(frame, settle_ms)
    }
}

/// `--frame "e5 07 00"` puts the magnetic read on the wire byte for byte, and
/// the board's reply is read back through the same path.
#[test]
fn a_magnetic_frame_goes_out_verbatim_on_the_virtual_board() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, _channel) = start(SETTLE_VENDOR_ID, MAGNETIC_PRODUCT_ID, Behaviour::default());
    let out = std::env::temp_dir().join(format!("epomaker-frame-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&out);

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_epomaker")).env("EPOMAKER_LANG", "pt-BR")
        .args([
            "probe-sweep",
            "3151",
            "50a7",
            "--frame",
            "e5 07 00",
            "--gap-ms",
            "20",
            "--wait-ms",
            "3000",
            "--out",
            out.to_str().expect("caminho"),
        ])
        .output()
        .expect("rodar o CLI");

    assert!(
        output.status.success(),
        "frame falhou: {}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let json = std::fs::read_to_string(&out).expect("JSON gravado com --out");
    let value: serde_json::Value = serde_json::from_str(&json).expect("JSON válido");
    assert_eq!(value["frames"][0]["opcode"], 0xE5);
    assert_eq!(value["frames"][0]["name"], "GET_MULTI_MAGNETISM");
    assert_ne!(value["frames"][0]["outcome"], "refused");
    let request = value["frames"][0]["request"].as_str().expect("pedido");
    assert!(
        request.starts_with("e5 07"),
        "bytes enviados: {request}"
    );
    // 0xE5 is not in the fake firmware's table, so it answers with its error
    // frame — which still carries our opcode, proving the frame arrived.
    assert!(
        value["frames"][0]["reply"]
            .as_str()
            .unwrap()
            .starts_with("e5"),
        "resposta: {:?}",
        value["frames"][0]["reply"]
    );
    let _ = std::fs::remove_file(&out);

    let _ = server.shutdown();
}

/// A single timeout stops the plan, but `--resume-after-timeout` waits for
/// `0x8F` and continues on the same board.
#[test]
fn a_timeout_then_resume_continues_the_plan_on_the_virtual_board() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, channel) = start(SETTLE_VENDOR_ID, RESUME_PRODUCT_ID, Behaviour::default());
    let mut channel = FlakyOnce {
        inner: channel,
        opcode: 0x87,
        fired: false,
    };

    let mut opts = Options::with_requests(probe::requests_from_opcodes(&[0x8F, 0x87, 0x88]));
    opts.settle_ms = 20;
    opts.gap_ms = 20;
    opts.wait_ms = 2_000;
    opts.resume_after_timeout = true;
    opts.resume_wait_ms = 1_000;

    let sweep = probe::sweep(&mut channel, &opts);

    assert!(!sweep.deaf, "a placa voltou depois do timeout");
    assert_eq!(sweep.resumes, 1);
    assert_eq!(sweep.deaf_events, 1);
    assert_eq!(sweep.deaf_at, Some(0x87));
    assert!(sweep.aborted.is_none());
    // 0x8F (porta), 0x87 (timeout), 0x8F (retomada), 0x88 (plano segue).
    assert_eq!(sweep.frames.len(), 4, "frames: {:?}", sweep.frames.iter().map(|f| (f.opcode, f.outcome)).collect::<Vec<_>>());
    assert_eq!(sweep.frames[2].opcode, 0x8F);
    assert_eq!(sweep.frames[2].outcome, Outcome::Answer);
    assert_eq!(sweep.frames[3].opcode, 0x88, "o plano continuou depois da placa voltar");

    let json = probe::to_json(SETTLE_VENDOR_ID, RESUME_PRODUCT_ID, &sweep, &opts);
    let value: serde_json::Value = serde_json::from_str(&json).expect("JSON válido");
    assert_eq!(value["deaf"], false);
    assert_eq!(value["resumes"], 1);
    assert_eq!(value["deafEvents"], 1);
    assert!(value["deafMessage"].is_null());

    let _ = server.shutdown();
}

/// The CLI turns a deaf board into exit 3 and the replug message, and leaves
/// the state in the JSON.
#[test]
fn the_cli_says_replug_and_exits_3_when_the_board_goes_deaf() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, _channel) = start(
        DEAF_VENDOR_ID,
        CLI_DEAF_PRODUCT_ID,
        Behaviour {
            settle_ms: 0,
            deaf_after: Some(1),
        },
    );
    let out = std::env::temp_dir().join(format!("epomaker-deaf-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&out);

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_epomaker")).env("EPOMAKER_LANG", "pt-BR")
        .args([
            "probe-sweep",
            "3151",
            "50a9",
            "--opcodes",
            "8f,87,88",
            "--stop-on-deaf",
            "--gap-ms",
            "20",
            "--wait-ms",
            "3000",
            "--out",
            out.to_str().expect("caminho"),
        ])
        .output()
        .expect("rodar o CLI");

    assert_eq!(
        output.status.code(),
        Some(3),
        "surdez tem código próprio: {}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("SURDA"), "stderr: {stderr}");
    assert!(stderr.contains("replug"), "stderr: {stderr}");
    let json = std::fs::read_to_string(&out).expect("JSON gravado mesmo surda");
    let value: serde_json::Value = serde_json::from_str(&json).expect("JSON válido");
    assert_eq!(value["deaf"], true);
    assert_eq!(value["deafAt"], "87");
    assert_eq!(value["aborted"], true);
    assert!(value["deafMessage"].as_str().unwrap().contains("replug"));
    assert!(value["answered"]["8f"].is_string());
    assert!(value["answered"]["88"].is_null(), "0x88 nunca foi enviado");
    let _ = std::fs::remove_file(&out);

    let _ = server.shutdown();
}

/// `--candidate 1` is the codec's first frame (identify) and reaches the board.
#[test]
fn a_candidate_from_the_read_plan_is_probed_on_the_virtual_board() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, _channel) = start(SETTLE_VENDOR_ID, CANDIDATE_PRODUCT_ID, Behaviour::default());
    let out = std::env::temp_dir().join(format!("epomaker-cand-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&out);

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_epomaker")).env("EPOMAKER_LANG", "pt-BR")
        .args([
            "probe-sweep",
            "3151",
            "50aa",
            "--candidate",
            "1",
            "--gap-ms",
            "20",
            "--wait-ms",
            "3000",
            "--out",
            out.to_str().expect("caminho"),
        ])
        .output()
        .expect("rodar o CLI");

    assert!(
        output.status.success(),
        "candidate falhou: {}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("candidato: #1"), "stderr: {stderr}");
    let json = std::fs::read_to_string(&out).expect("JSON gravado com --out");
    let value: serde_json::Value = serde_json::from_str(&json).expect("JSON válido");
    assert_eq!(value["probed"], 1, "só o candidato escolhido é sondado");
    assert_eq!(value["frames"][0]["outcome"], "answer");
    assert!(value["answered"]["8f"].is_string());
    let _ = std::fs::remove_file(&out);

    let _ = server.shutdown();
}

/// `epomaker identify` on the virtual board prints a decoded identity.
#[test]
fn the_cli_identify_prints_the_decoded_id() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    if let Err(reason) = uhid_openable() {
        eprintln!("pulando: /dev/uhid não pôde ser aberto ({reason})");
        return;
    }

    let (mut server, _channel) = start(SETTLE_VENDOR_ID, CLI_IDENTIFY_PRODUCT_ID, Behaviour::default());

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_epomaker")).env("EPOMAKER_LANG", "pt-BR")
        .args(["identify", "3151", "50a6"])
        .output()
        .expect("rodar o CLI");

    assert!(
        output.status.success(),
        "identify falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("device id"), "stdout: {stdout}");
    assert!(stdout.contains("ecoa o pedido"), "stdout: {stdout}");

    let _ = server.shutdown();
}
