//! O `slot` de ponta a ponta pelo caminho real: `hidapi` → hidraw → kernel → UHID.
//!
//! O firmware virtual responde as páginas e aplica a escrita de slot com o
//! mesmo codec do harness, então o teste cobre a sequência inteira do proof —
//! identificar, ler o keymap, escrever um slot, ler de volta, restaurar e reler
//! — sem inventar frame nenhum no caminho. Em máquina sem `/dev/uhid` o teste
//! diz por que pulou.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use epomaker_acceptance::proof::Proof;
use uhid_sim::descriptor::{report_descriptor, BUS_USB};
use uhid_sim::log::Logger;
use uhid_sim::sysfs;
use uhid_sim::{FakeFirmware, Server, UhidDevice};
use royuan_codec::Family;

const VENDOR_ID: u16 = 0x3151;
const PRODUCT_ID: u16 = 0x5056; // TH80 V2 no catálogo, família yc500, não anexado.
const BIN: &str = env!("CARGO_BIN_EXE_epomaker-accept");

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

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epomaker-slot-uhid-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

fn run(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN)
        .args(args)
        .output()
        .expect("executar epomaker-accept");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn set_reports(log: &std::path::Path) -> Vec<serde_json::Value> {
    let Ok(text) = fs::read_to_string(log) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|value| value.get("event").and_then(|event| event.as_str()) == Some("set-report"))
        .collect()
}

#[test]
fn the_slot_round_trip_works_over_hidraw_and_uhid() {
    if let Err(reason) = uhid_openable() {
        eprintln!(
            "pulando o teste de integração: /dev/uhid não pôde ser aberto ({reason}); \
             crie o nó (módulo uhid) ou rode com permissão de leitura/escrita nele"
        );
        return;
    }

    let dir = scratch("roundtrip");
    let log = dir.join("frames.jsonl");
    let proof_path = dir.join("board.proof.json");

    let device = UhidDevice::create(
        &report_descriptor(),
        "uhid-kbd slot test",
        VENDOR_ID,
        PRODUCT_ID,
        BUS_USB,
        "uhid-kbd/slot-test",
    )
    .expect("criar dispositivo UHID");

    let deadline = Instant::now() + Duration::from_secs(5);
    while sysfs::uhid_hidraw(VENDOR_ID, PRODUCT_ID).is_none() {
        assert!(
            Instant::now() < deadline,
            "o nó hidraw do dispositivo UHID não apareceu em 5 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    let firmware = FakeFirmware::new(Family::Yc500, VENDOR_ID, PRODUCT_ID);
    let logger = uhid_sim::uhid::shared(Logger::file(&log).expect("log do firmware"));
    let mut server = Server::spawn(device, firmware, logger).expect("iniciar firmware");

    // 1. Sem --yes o plano sai e NENHUM frame vai ao fio.
    let (code, stdout, stderr) = run(&[
        "slot",
        "--vid",
        "0x3151",
        "--pid",
        "0x5056",
        "--proof",
        &proof_path.display().to_string(),
    ]);
    assert_eq!(code, 2, "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("falta --yes"), "{stdout}");
    assert!(stdout.contains("keymap"), "{stdout}");
    assert!(!proof_path.exists(), "o plano não grava proof");
    assert!(
        set_reports(&log).is_empty(),
        "o plano não pode enviar frame: {:?}",
        set_reports(&log)
    );

    // 2. Com --yes, a sequência inteira pelo hidraw.
    let (code, stdout, stderr) = run(&[
        "slot",
        "--yes",
        "--vid",
        "0x3151",
        "--pid",
        "0x5056",
        "--slot",
        "12",
        "--proof",
        &proof_path.display().to_string(),
    ]);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(proof_path.exists(), "stdout={stdout}");
    assert!(stdout.contains("PASS"), "{stdout}");

    // 3. O proof passa no verify e se declara virtual, nunca hardware.
    let (code, stdout, _) = run(&["verify", &proof_path.display().to_string(), "--json"]);
    assert_eq!(code, 0, "{stdout}");
    let json: serde_json::Value = serde_json::from_str(&stdout).expect("json do verify");
    assert_eq!(json["ok"], true, "{json}");
    assert_eq!(json["device_kind"], "virtual");
    assert_eq!(json["hardware_evidence"], false);
    assert_eq!(json["writes"], 1);

    let (code, stdout, _) = run(&[
        "verify",
        &proof_path.display().to_string(),
        "--require-hardware",
    ]);
    assert_eq!(code, 1, "uhid não pode passar por hardware: {stdout}");
    assert!(stdout.contains("not-hardware"), "{stdout}");

    // 4. Os campos do proof que importam para a bancada.
    let proof = Proof::read(&proof_path).expect("proof gravado");
    assert_eq!(proof.initial_image.bytes, 8 * 9 * 56);
    assert_eq!(proof.initial_image.sha256, proof.final_image.sha256);
    assert_eq!(proof.snapshot.gets, proof.snapshot.answered);
    assert_eq!(proof.snapshot.gets, 8 * 9);
    assert_eq!(proof.opcodes_used, vec![0x8F, 0x89, 0x13]);
    let write = &proof.writes[0];
    assert_eq!(write.slot, 12);
    assert_eq!(write.profile, 0);
    assert_eq!(write.page, 0);
    assert_eq!(write.offset_in_page, 48);
    assert_eq!(write.opcode, 0x13);
    assert_ne!(write.before, write.probe);
    assert_eq!(write.read_back, write.probe);
    assert_eq!(write.read_back_status, "match");
    assert_eq!(write.restored, write.before);
    assert_eq!(write.restore_status, "match");
    assert!(proof.invariant.single_write);
    assert_eq!(proof.invariant.writes, 1);
    assert_eq!(proof.invariant.writes_read_back, 1);

    // 5. O firmware viu os frames que o proof declara, e nada de destrutivo.
    let frames = set_reports(&log);
    let actions: Vec<&str> = frames
        .iter()
        .filter_map(|frame| frame.get("action").and_then(|action| action.as_str()))
        .collect();
    assert!(actions.contains(&"identify"), "{actions:?}");
    assert!(actions.contains(&"get-page"), "{actions:?}");
    assert!(actions.contains(&"set-slot"), "{actions:?}");
    let opcodes: Vec<u64> = frames
        .iter()
        .filter_map(|frame| frame.get("opcode").and_then(|opcode| opcode.as_u64()))
        .collect();
    for banned in [0x01, 0x02, 0x0B, 0x0C, 0x16] {
        assert!(!opcodes.contains(&banned), "opcode destrutivo no fio: {banned:#04x}");
    }

    server.shutdown().expect("destruir o dispositivo");
    let deadline = Instant::now() + Duration::from_secs(3);
    while sysfs::uhid_hidraw(VENDOR_ID, PRODUCT_ID).is_some() {
        assert!(
            Instant::now() < deadline,
            "o nó hidraw deveria desaparecer depois do UHID_DESTROY"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
