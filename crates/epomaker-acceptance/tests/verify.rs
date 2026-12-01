//! `verify` contra proofs reais e proofs adulterados.
//!
//! O ponto do arquivo é que ele não é auto-afirmativo: mudar **um** campo de
//! resumo tem de derrubar a conferência, e um opcode destrutivo que sobreviveu a
//! alguma edição tem de ser recusado mesmo que o campo `result` diga `pass`.

use std::fs;
use std::path::PathBuf;

use epomaker_acceptance::board;
use epomaker_acceptance::proof::{self, Proof, Verdict};
use epomaker_acceptance::run::{self, Outcome, RunConfig};
use royuan_codec::Family;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epomaker-verify-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

fn genuine(dir: &std::path::Path) -> Proof {
    let mut cfg = RunConfig::new(true, true);
    cfg.backup_path = dir.join("board.backup.json");
    cfg.portable_path = dir.join("board.backup.epbak");
    cfg.proof_path = dir.join("board.proof.json");
    let resolution = board::simulate(Some(Family::Yc500)).expect("placa do catálogo");
    let outcome = run::simulate(&resolution, &cfg).expect("execução");
    match outcome {
        Outcome::Passed(proof) => proof,
        _ => panic!("a execução simulada tem de passar"),
    }
}

#[test]
fn the_genuine_proof_verifies() {
    let dir = scratch("genuine");
    let proof = genuine(&dir);
    assert_eq!(proof.result, Verdict::Pass);
    assert!(proof::verify(&proof).is_empty(), "{:?}", proof::verify(&proof));
}

#[test]
fn a_proof_whose_final_image_differs_from_the_initial_one_is_rejected() {
    let dir = scratch("tampered-final");
    let mut proof = genuine(&dir);
    // "Conserta" o digest final para outro valor: é o que uma restauração
    // incompleta produziria.
    proof.final_image.sha256 = "0".repeat(64);
    let problems = proof::verify(&proof);
    assert!(
        problems.iter().any(|problem| problem.code == "initial-final"),
        "esperava recusa por inicial ≠ final, veio {problems:?}"
    );

    // E o arquivo adulterado também é recusado pelo caminho de disco.
    let path = dir.join("tampered.json");
    fs::write(&path, proof.to_json()).expect("gravar");
    let reloaded = Proof::read(&path).expect("reler");
    assert!(!proof::is_valid(&reloaded));
}

#[test]
fn a_proof_containing_a_destructive_opcode_is_rejected() {
    let dir = scratch("tampered-opcode");
    let mut proof = genuine(&dir);
    // Reset de fábrica no yc500, escondido no passo de escrita.
    proof.writes[0].opcode = 0x02;
    let problems = proof::verify(&proof);
    assert!(
        problems.iter().any(|problem| problem.code == "destructive-opcode"),
        "esperava recusa por opcode destrutivo, veio {problems:?}"
    );

    // O mesmo opcode escondido na lista consolidada também tem de aparecer.
    let mut other = genuine(&dir);
    other.opcodes_used.push(0x0C); // SET_USERPIC
    let problems = proof::verify(&other);
    assert!(problems
        .iter()
        .any(|problem| problem.code == "destructive-opcode"));
}

#[test]
fn rewriting_both_digests_to_the_same_value_still_fails() {
    let dir = scratch("tamper-both");
    let mut proof = genuine(&dir);
    let fake = "a".repeat(64);
    proof.initial_image.sha256 = fake.clone();
    proof.final_image.sha256 = fake;
    let problems = proof::verify(&proof);
    assert!(
        problems.iter().any(|problem| problem.code == "snapshot-digest"),
        "trocar os dois digests iguais tem de ser recusado pelo snapshot medido: {problems:?}"
    );
}

#[test]
fn a_write_without_a_read_back_is_rejected() {
    let dir = scratch("no-read-back");
    let mut proof = genuine(&dir);
    let write = &mut proof.writes[0];
    write.read_back_status = "skipped".to_string();
    write.read_back = Vec::new();
    let problems = proof::verify(&proof);
    assert!(problems
        .iter()
        .any(|problem| problem.code == "write-read-back"));
}

#[test]
fn a_proof_that_claims_two_writes_is_rejected_as_not_minimal() {
    let dir = scratch("two-writes");
    let mut proof = genuine(&dir);
    let clone = proof.writes[0].clone();
    proof.writes.push(clone);
    let problems = proof::verify(&proof);
    assert!(problems
        .iter()
        .any(|problem| problem.code == "too-many-writes"));
}

#[test]
fn the_blocklist_is_not_empty_and_names_both_resets() {
    let resets: Vec<u8> = epomaker_acceptance::blocklist::DESTRUCTIVE
        .iter()
        .filter(|entry| entry.name.contains("RESERT"))
        .map(|entry| entry.opcode)
        .collect();
    assert!(resets.contains(&0x01));
    assert!(resets.contains(&0x02));
    assert!(epomaker_acceptance::blocklist::check(0x02).is_err());
    assert!(epomaker_acceptance::blocklist::check(0x13).is_ok());
}
