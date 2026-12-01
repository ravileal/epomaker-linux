//! A sequência completa, em memória: o caso que tem de passar sem hardware.
//!
//! Nenhum teste deste arquivo abre `/dev/hidraw`: ou usa o dublê de
//! `epomaker-ops`, ou usa um dublê que falha de propósito. É a diferença entre
//! um harness que só funciona na bancada e um que qualquer CI roda.

use std::fs;
use std::path::PathBuf;

use epomaker_acceptance::audit::Audited;
use epomaker_acceptance::board;
use epomaker_acceptance::identify::Unidentifiable;
use epomaker_acceptance::proof::{self, Verdict};
use epomaker_acceptance::run::{self, Outcome, RefusalCode, RunConfig};
use epomaker_ops::{Fault, SimulatedKeyboard};
use royuan_codec::Family;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epomaker-accept-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

fn config(dir: &std::path::Path) -> RunConfig {
    let mut cfg = RunConfig::new(true, true);
    cfg.backup_path = dir.join("board.backup.json");
    cfg.portable_path = dir.join("board.backup.epbak");
    cfg.proof_path = dir.join("board.proof.json");
    cfg
}

#[test]
fn a_simulated_run_produces_a_valid_proof() {
    let dir = scratch("run-yc500");
    let cfg = config(&dir);
    let resolution = board::simulate(Some(Family::Yc500)).expect("placa do catálogo");
    let outcome = run::simulate(&resolution, &cfg).expect("execução");

    let proof_json = match outcome {
        Outcome::Passed(proof_json) => proof_json,
        other => panic!("esperava PASS, veio {:?}", other.exit_code()),
    };

    assert!(proof_json.simulated);
    assert_eq!(proof_json.result, Verdict::Pass);
    assert_eq!(proof_json.writes.len(), 1, "uma única escrita reversível");
    assert!(proof::is_valid(&proof_json), "{:?}", proof::verify(&proof_json));
    assert_eq!(
        proof_json.initial_image.sha256, proof_json.final_image.sha256,
        "o teclado tem de voltar ao estado de partida"
    );

    let write = &proof_json.writes[0];
    assert_eq!(write.read_back_status, "match");
    assert_eq!(write.restore_status, "match");
    assert_eq!(write.restored, write.before);
    assert_eq!(write.read_back, write.probe);
    assert!(write.byte_delta >= 1, "a escrita tem de mudar algum byte");

    // O arquivo existe, relê, e o `verify` do arquivo também passa.
    assert!(cfg.backup_path.exists());
    assert!(cfg.portable_path.exists());
    proof_json.write(&cfg.proof_path).expect("gravar proof");
    let reloaded = proof::Proof::read(&cfg.proof_path).expect("reler proof");
    assert_eq!(reloaded, proof_json);
    assert!(proof::verify(&reloaded).is_empty());
}

#[test]
fn the_backup_file_is_a_versioned_container_that_round_trips() {
    let dir = scratch("backup-roundtrip");
    let cfg = config(&dir);
    let resolution = board::simulate(Some(Family::Yc500)).expect("placa do catálogo");
    let outcome = run::simulate(&resolution, &cfg).expect("execução");
    assert!(matches!(outcome, Outcome::Passed(_)));

    let body = fs::read_to_string(&cfg.portable_path).expect("ler portátil");
    assert!(
        body.starts_with(epomaker_backup::MAGIC),
        "o arquivo tem de começar com o enquadramento versionado"
    );
    let restored = epomaker_backup::decode(&body).expect("decodificar portátil");
    restored.verify_integrity().expect("integridade das seções");
    assert_eq!(restored.device.usb_id(), (resolution.board.vendor_id, resolution.board.product_id));
    assert_eq!(
        restored.device.variant,
        epomaker_backup::ProtocolVariant::RoyuanYc500
    );
    assert_eq!(restored.profile_indices().len(), 8);

    let ops_backup = fs::read(&cfg.backup_path).expect("ler backup do orquestrador");
    let backup: serde_json::Value = serde_json::from_slice(&ops_backup).expect("json");
    assert_eq!(backup["pages"].as_array().expect("páginas").len(), 8 * 2 * 9);
}

#[test]
fn both_families_pass_the_same_sequence() {
    for family in [Family::Yc500, Family::Gen2] {
        let dir = scratch(&format!("family-{}", family.name()));
        let cfg = config(&dir);
        let resolution = board::simulate(Some(family)).expect("placa do catálogo");
        assert_eq!(resolution.board.family, family);
        let outcome = run::simulate(&resolution, &cfg).expect("execução");
        let proof_json = outcome.proof().expect("proof");
        assert_eq!(proof_json.result, Verdict::Pass, "{family:?}");
        assert!(proof::is_valid(proof_json), "{:?}", proof::verify(proof_json));
        // O opcode de escrita é o da família, não um número fixo.
        let expected = if family == Family::Yc500 {
            family.single_slot_set(false).expect("yc500 tem slot único")
        } else {
            family.keymap_set()
        };
        assert_eq!(proof_json.writes[0].opcode, expected);
        assert!(proof_json.opcodes_used.contains(&family.keymap_get()));
    }
}

#[test]
fn a_dry_run_sends_nothing_at_all() {
    let dir = scratch("dry-run");
    let mut cfg = config(&dir);
    cfg.confirm = false;
    let resolution = board::simulate(Some(Family::Yc500)).expect("placa do catálogo");
    let mut keyboard = Audited::new(SimulatedKeyboard::new(resolution.board.family));

    let outcome = run::execute(
        &mut keyboard,
        &resolution.board,
        &resolution.candidates,
        &cfg,
    )
    .expect("execução");

    assert!(matches!(outcome, Outcome::DryRun));
    assert_eq!(keyboard.writes(), 0, "dry-run não escreve");
    assert_eq!(keyboard.reads(), 0, "dry-run nem lê");
    assert!(keyboard.events().is_empty());
    assert!(!cfg.proof_path.exists(), "dry-run não produz proof");
    assert!(!cfg.backup_path.exists(), "dry-run não produz backup");
}

#[test]
fn a_board_that_does_not_answer_the_identify_is_refused_before_any_write() {
    let dir = scratch("no-identify");
    let cfg = config(&dir);
    let resolution = board::simulate(Some(Family::Yc500)).expect("placa do catálogo");
    let mut keyboard = Audited::new(Unidentifiable(SimulatedKeyboard::new(
        resolution.board.family,
    )));

    let outcome = run::execute(
        &mut keyboard,
        &resolution.board,
        &resolution.candidates,
        &cfg,
    )
    .expect("execução");

    match outcome {
        Outcome::Refused(refusal) => assert_eq!(refusal.code, RefusalCode::UnresolvedIdentity),
        other => panic!("esperava recusa, veio {:?}", other.exit_code()),
    }
    assert_eq!(keyboard.writes(), 0);
    assert!(!cfg.proof_path.exists());
}

#[test]
fn unanswered_gets_above_the_threshold_stop_the_run() {
    let dir = scratch("snapshot-gate");
    let cfg = config(&dir);
    let resolution = board::simulate(Some(Family::Yc500)).expect("placa do catálogo");
    let mut device = SimulatedKeyboard::new(resolution.board.family);
    // Duas leituras falhas: com retries = 1, a página fica sem resposta.
    device.inject(Fault::ReadError);
    device.inject(Fault::ReadError);
    let mut keyboard = Audited::new(device);

    let outcome = run::execute(
        &mut keyboard,
        &resolution.board,
        &resolution.candidates,
        &cfg,
    )
    .expect("execução");

    match outcome {
        Outcome::Refused(refusal) => {
            assert_eq!(refusal.code, RefusalCode::SnapshotGate);
            assert!(refusal.detail.contains("sem resposta"), "{}", refusal.detail);
        }
        other => panic!("esperava recusa, veio {:?}", other.exit_code()),
    }
    assert_eq!(keyboard.writes(), 0, "sem snapshot completo não há escrita");
    assert_eq!(
        epomaker_acceptance::EXIT_GATE,
        4,
        "o gate tem código de saída próprio"
    );
}

#[test]
fn the_written_slot_really_returns_to_the_original_value() {
    let dir = scratch("slot-restored");
    let cfg = config(&dir);
    let resolution = board::simulate(Some(Family::Yc500)).expect("placa do catálogo");
    let mut keyboard = Audited::new(SimulatedKeyboard::new(resolution.board.family));
    let outcome = run::execute(
        &mut keyboard,
        &resolution.board,
        &resolution.candidates,
        &cfg,
    )
    .expect("execução");
    let proof_json = outcome.proof().expect("proof");
    let write = &proof_json.writes[0];

    // A única escrita que sobra no dispositivo é o restore (valor original).
    let device = keyboard.inner();
    let at = epomaker_ops::Slot::new(
        if write.layer == "Fn" {
            royuan_codec::LayerKind::Fn
        } else {
            royuan_codec::LayerKind::Base
        },
        write.profile,
        write.slot,
    );
    assert_eq!(device.slot(at).encode().to_vec(), write.before);
}
