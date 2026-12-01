//! O contrato de linha de comando do `slot`, sem hardware.
//!
//! O plano (sem `--yes`) tem de sair com 2 e não criar arquivo nenhum; uma
//! placa fora do catálogo tem de sair com 3; e um slot que a família não
//! endereça tem de ser recusado antes de abrir o dispositivo (código 4).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker-accept");
const EXIT_REFUSED: i32 = 2;
const EXIT_UNRESOLVED: i32 = 3;
const EXIT_GATE: i32 = 4;
const EXIT_USAGE: i32 = 64;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epomaker-slot-cli-{name}"));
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

#[test]
fn slot_without_yes_prints_the_plan_and_writes_nothing() {
    let dir = scratch("dry");
    let proof = dir.join("board.proof.json");
    let (code, stdout, stderr) = run(&[
        "slot",
        "--vid",
        "0x3151",
        "--pid",
        "0x5056",
        "--slot",
        "12",
        "--proof",
        &proof.display().to_string(),
    ]);
    assert_eq!(code, EXIT_REFUSED, "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("Escrita de UM slot"), "{stdout}");
    assert!(stdout.contains("falta --yes"), "{stdout}");
    assert!(stdout.contains("páginas"), "{stdout}");
    assert!(!Path::new(&proof).exists(), "o plano não grava proof");
    assert!(!dir.join("board.keymap.bin").exists());
    assert!(!dir.join("board.epbak").exists());
}

#[test]
fn slot_with_an_unknown_board_exits_3() {
    let (code, stdout, _) = run(&["slot", "--vid", "0x1234", "--pid", "0x5678"]);
    assert_eq!(code, EXIT_UNRESOLVED, "{stdout}");
    assert!(stdout.contains("não está no catálogo"), "{stdout}");
}

#[test]
fn slot_refuses_an_unaddressable_slot_before_touching_the_device() {
    // O yc500 transmite 9 páginas de 56 bytes: os slots 126 e 127 não existem
    // no fio. A recusa acontece antes de abrir o hidraw.
    let dir = scratch("unaddressable");
    let proof = dir.join("board.proof.json");
    let (code, stdout, _) = run(&[
        "slot",
        "--yes",
        "--vid",
        "0x3151",
        "--pid",
        "0x5056",
        "--slot",
        "126",
        "--proof",
        &proof.display().to_string(),
    ]);
    assert_eq!(code, EXIT_GATE, "{stdout}");
    assert!(stdout.contains("não é endereçável"), "{stdout}");
    assert!(!proof.exists());
}

#[test]
fn slot_rejects_an_unknown_flag_instead_of_guessing() {
    let (code, _, stderr) = run(&["slot", "--yess", "--vid", "0x3151", "--pid", "0x5056"]);
    assert_eq!(code, EXIT_USAGE);
    assert!(stderr.contains("flag desconhecida"), "{stderr}");
}

#[test]
fn slot_requires_vid_and_pid_together() {
    let (code, _, stderr) = run(&["slot", "--vid", "0x3151"]);
    assert_eq!(code, EXIT_USAGE, "{stderr}");
    assert!(stderr.contains("--vid e --pid vão juntos"), "{stderr}");
}
