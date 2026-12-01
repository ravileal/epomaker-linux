//! O binário, ponta a ponta: códigos de saída e arquivos.
//!
//! Aqui se testa o contrato que um script de bancada usa de verdade: `run` sem
//! `--yes` sai com 2 e não escreve nada; `probe` de placa fora do catálogo sai
//! com 3; `verify` de prova adulterada sai com 1. Nenhum teste pede `--yes`
//! contra hardware real — a única placa que existe nesta máquina é um receptor,
//! e escrever nele não é trabalho de teste.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker-accept");
const EXIT_OK: i32 = 0;
const EXIT_FAILED: i32 = 1;
const EXIT_REFUSED: i32 = 2;
const EXIT_UNRESOLVED: i32 = 3;
const EXIT_USAGE: i32 = 64;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epomaker-cli-{name}"));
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

fn paths(dir: &Path) -> Vec<String> {
    vec![
        dir.join("board.backup.json").display().to_string(),
        dir.join("board.backup.epbak").display().to_string(),
        dir.join("board.proof.json").display().to_string(),
    ]
}

#[test]
fn run_without_yes_prints_the_plan_and_exits_2() {
    let dir = scratch("dry");
    let [backup, portable, proof] = <[String; 3]>::try_from(paths(&dir)).expect("3 caminhos");
    let (code, stdout, _) = run(&[
        "run",
        "--simulate",
        "--backup",
        &backup,
        "--portable",
        &portable,
        "--proof",
        &proof,
    ]);
    assert_eq!(code, EXIT_REFUSED, "sem --yes o código é 2");
    assert!(stdout.contains("Sequência de aceitação"), "{stdout}");
    assert!(stdout.contains("falta --yes"), "{stdout}");
    assert!(!Path::new(&proof).exists(), "dry-run não grava proof");
    assert!(!Path::new(&backup).exists(), "dry-run não grava backup");
}

#[test]
fn a_simulated_run_writes_a_proof_that_verify_accepts() {
    let dir = scratch("run");
    let [backup, portable, proof] = <[String; 3]>::try_from(paths(&dir)).expect("3 caminhos");
    let (code, stdout, stderr) = run(&[
        "run",
        "--simulate",
        "--yes",
        "--backup",
        &backup,
        "--portable",
        &portable,
        "--proof",
        &proof,
    ]);
    assert_eq!(code, EXIT_OK, "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("PASS simulado"), "{stdout}");
    assert!(Path::new(&proof).exists());

    let (code, stdout, _) = run(&["verify", &proof]);
    assert_eq!(code, EXIT_OK, "{stdout}");
    assert!(stdout.contains("verify: ok"), "{stdout}");

    let (code, stdout, _) = run(&["verify", &proof, "--json"]);
    assert_eq!(code, EXIT_OK);
    let json: serde_json::Value = serde_json::from_str(&stdout).expect("json do verify");
    assert_eq!(json["ok"], true);
    assert_eq!(json["simulated"], true);
}

#[test]
fn verify_rejects_a_proof_whose_final_state_differs() {
    let dir = scratch("tamper-final");
    let [backup, portable, proof] = <[String; 3]>::try_from(paths(&dir)).expect("3 caminhos");
    let (code, _, _) = run(&[
        "run", "--simulate", "--yes", "--backup", &backup, "--portable", &portable, "--proof",
        &proof,
    ]);
    assert_eq!(code, EXIT_OK);

    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&proof).expect("proof")).expect("json");
    json["final_image"]["sha256"] = serde_json::json!("f".repeat(64));
    fs::write(&proof, serde_json::to_vec_pretty(&json).expect("json")).expect("gravar");

    let (code, stdout, _) = run(&["verify", &proof]);
    assert_eq!(code, EXIT_FAILED, "prova adulterada tem de sair com 1");
    assert!(stdout.contains("initial-final"), "{stdout}");
}

#[test]
fn verify_rejects_a_proof_that_smuggled_a_destructive_opcode() {
    let dir = scratch("tamper-opcode");
    let [backup, portable, proof] = <[String; 3]>::try_from(paths(&dir)).expect("3 caminhos");
    let (code, _, _) = run(&[
        "run", "--simulate", "--yes", "--backup", &backup, "--portable", &portable, "--proof",
        &proof,
    ]);
    assert_eq!(code, EXIT_OK);

    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&proof).expect("proof")).expect("json");
    json["writes"][0]["opcode"] = serde_json::json!(0x02);
    fs::write(&proof, serde_json::to_vec_pretty(&json).expect("json")).expect("gravar");

    let (code, stdout, _) = run(&["verify", &proof]);
    assert_eq!(code, EXIT_FAILED);
    assert!(stdout.contains("destructive-opcode"), "{stdout}");
}

#[test]
fn probe_exits_3_when_the_board_is_not_in_the_catalog() {
    let (code, stdout, _) = run(&["probe", "--vid", "0x1234", "--pid", "0x5678"]);
    assert_eq!(code, EXIT_UNRESOLVED, "{stdout}");
    assert!(stdout.contains("não está no catálogo"), "{stdout}");
}

#[test]
fn probe_simulate_exits_0_and_names_family_and_identify() {
    let (code, stdout, _) = run(&["probe", "--simulate"]);
    assert_eq!(code, EXIT_OK, "{stdout}");
    assert!(stdout.contains("identify 0x8f: respondeu"), "{stdout}");
    assert!(stdout.contains("royuan-codec"), "{stdout}");
    assert!(stdout.contains("coleção de configuração"), "{stdout}");
}

#[test]
fn probe_json_is_machine_readable() {
    let (code, stdout, _) = run(&["probe", "--simulate", "--family", "gen2", "--json"]);
    assert_eq!(code, EXIT_OK);
    let json: serde_json::Value = serde_json::from_str(&stdout).expect("json");
    assert_eq!(json["board"]["protocol_family"], "gen2");
    assert_eq!(json["identify"]["answered"], true);
}

#[test]
fn run_refuses_an_unknown_board_instead_of_guessing_a_family() {
    let dir = scratch("unknown-board");
    let [backup, portable, proof] = <[String; 3]>::try_from(paths(&dir)).expect("3 caminhos");
    let (code, stdout, _) = run(&[
        "run", "--vid", "0x1234", "--pid", "0x5678", "--yes", "--backup", &backup,
        "--portable", &portable, "--proof", &proof,
    ]);
    assert_eq!(code, EXIT_UNRESOLVED, "{stdout}");
    assert!(stdout.contains("recusado"), "{stdout}");
    assert!(!Path::new(&proof).exists());
}

#[test]
fn an_unknown_flag_is_a_usage_error_and_not_a_silent_yes() {
    let (code, _, stderr) = run(&["run", "--simulate", "--yess"]);
    assert_eq!(code, EXIT_USAGE);
    assert!(stderr.contains("flag desconhecida"), "{stderr}");
}

#[test]
fn verify_of_a_missing_file_is_a_usage_error() {
    let (code, _, stderr) = run(&["verify", "/nonexistent/proof.json"]);
    assert_eq!(code, EXIT_USAGE, "{stderr}");
}

#[test]
fn probe_without_hardware_still_exits_non_zero() {
    // Sem `--simulate` e sem `--vid/--pid`, a máquina de teste pode ter ou não
    // interfaces do catálogo; o contrato é: nunca 0 sem um identify respondido.
    let (code, stdout, _) = run(&["probe"]);
    if code == EXIT_OK {
        assert!(stdout.contains("respondeu"), "{stdout}");
    } else {
        assert!(
            code == EXIT_FAILED || code == EXIT_UNRESOLVED,
            "código inesperado {code}: {stdout}"
        );
    }
}

#[test]
fn a_simulated_proof_is_labelled_and_cannot_pass_for_hardware() {
    let dir = scratch("device-kind");
    let [backup, portable, proof] = <[String; 3]>::try_from(paths(&dir)).expect("3 caminhos");
    let (code, stdout, stderr) = run(&[
        "run", "--simulate", "--yes", "--backup", &backup, "--portable", &portable, "--proof",
        &proof,
    ]);
    assert_eq!(code, EXIT_OK, "stdout={stdout} stderr={stderr}");

    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(&proof).expect("proof")).expect("json");
    assert_eq!(json["device_kind"], "simulated");
    assert_eq!(json["device"]["kind"], "simulated");

    let (code, stdout, _) = run(&["verify", &proof, "--json"]);
    assert_eq!(code, EXIT_OK, "{stdout}");
    let json: serde_json::Value = serde_json::from_str(&stdout).expect("json do verify");
    assert_eq!(json["device_kind"], "simulated");
    assert_eq!(json["hardware_evidence"], false);

    let (code, stdout, _) = run(&["verify", &proof, "--require-hardware"]);
    assert_eq!(code, EXIT_FAILED, "{stdout}");
    assert!(stdout.contains("not-hardware"), "{stdout}");
}

#[test]
fn a_virtual_proof_is_valid_but_require_hardware_refuses_it() {
    // Um proof virtual (uhid) é válido como prova, mas --require-hardware tem
    // de recusá-lo; a recusa não pode depender de `simulated`.
    let dir = scratch("device-kind-virtual");
    let [backup, portable, proof] = <[String; 3]>::try_from(paths(&dir)).expect("3 caminhos");
    let (code, _, _) = run(&[
        "run", "--simulate", "--yes", "--backup", &backup, "--portable", &portable, "--proof",
        &proof,
    ]);
    assert_eq!(code, EXIT_OK);

    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&proof).expect("proof")).expect("json");
    json["simulated"] = serde_json::json!(false);
    json["device_kind"] = serde_json::json!("virtual");
    json["device"]["kind"] = serde_json::json!("virtual");
    json["device"]["node"] = serde_json::json!("/dev/hidraw9");
    json["device"]["sysfs"] =
        serde_json::json!("/sys/devices/virtual/misc/uhid/0003:3151:5054.0012");
    json["device"]["evidence"] = serde_json::json!(["nó uhid"]);
    json["board"]["identify"]["via"] = serde_json::json!("direct");
    fs::write(&proof, serde_json::to_vec_pretty(&json).expect("json")).expect("gravar");

    let (code, stdout, _) = run(&["verify", &proof]);
    assert_eq!(code, EXIT_OK, "{stdout}");
    assert!(stdout.contains("VIRTUAL"), "{stdout}");

    let (code, stdout, _) = run(&["verify", &proof, "--require-hardware"]);
    assert_eq!(code, EXIT_FAILED, "{stdout}");
    assert!(stdout.contains("not-hardware"), "{stdout}");
}
