//! O caminho reversível por região, pelo binário: VIA e 睿联威 usam os mesmos
//! comandos da ROYUAN.
//!
//! Tudo aqui roda no backend simulado (`EPOMAKER_SIM=1`), com diretório de
//! backups isolado por teste. Nenhum teste pede `--yes` contra hardware real.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");
const EXIT_OK: i32 = 0;
const EXIT_FAILED: i32 = 1;

const VIA: (&str, &str) = ("342d", "e489");
const RLW: (&str, &str) = ("2e3c", "c365");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "epomaker-region-cli-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .env("EPOMAKER_SIM", "1")
        .env("EPOMAKER_BACKUP_DIR", dir)
        .args(args)
        .output()
        .expect("executar epomaker");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn safety(dir: &Path, ids: (&str, &str)) -> PathBuf {
    dir.join(format!("{}-{}.pre-write.ops.json", ids.0, ids.1))
}

fn archived(dir: &Path, ids: (&str, &str)) -> PathBuf {
    dir.join(format!("{}-{}.epbk", ids.0, ids.1))
}

fn region_names() -> [&'static str; 6] {
    [
        "identity",
        "keymap_layers",
        "lighting",
        "macros",
        "per_key_lighting",
        "settings",
    ]
}

/// Ciclo completo para uma família não-ROYUAN: backup, plano, restore (dry e
/// aplicado), double restore, diff e apply.
fn cycle(
    name: &str,
    family: &str,
    ids: (&str, &str),
    unsupported: &str,
    write_opcodes: &[&str],
) {
    let dir = scratch(name);
    let backup = dir.join("board.json");

    let (code, out, err) = run(&dir, &["backup", ids.0, ids.1, "--out", &backup.to_string_lossy()]);
    assert_eq!(code, EXIT_OK, "backup: {out}\n{err}");
    assert!(backup.exists(), "backup não gravado: {out}\n{err}");
    assert!(
        out.contains("6 regiões, 5 suportadas"),
        "backup deve listar as seis regiões: {out}"
    );
    assert!(out.contains(&format!("{unsupported}: ")), "{out}");

    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).expect("backup")).expect("json");
    let regions = json["regions"].as_array().expect("regiões");
    assert_eq!(regions.len(), 6);
    for name in region_names() {
        assert!(
            regions
                .iter()
                .any(|dump| dump["kind"] == serde_json::json!(name)),
            "região {name} ausente do arquivo"
        );
    }
    assert_eq!(json["family"], serde_json::json!(family));
    assert!(
        regions
            .iter()
            .any(|dump| dump["kind"] == serde_json::json!(unsupported)),
        "região não suportada tem de ficar registrada"
    );

    // `backup --plan` nomeia cada região e cada opcode e não grava nada.
    let planned = dir.join("planned.json");
    let (code, out, err) = run(
        &dir,
        &[
            "backup",
            ids.0,
            ids.1,
            "--plan",
            "--out",
            &planned.to_string_lossy(),
        ],
    );
    assert_eq!(code, EXIT_OK, "backup --plan: {out}\n{err}");
    for name in region_names() {
        assert!(out.contains(&format!("região {name}")), "{out}");
    }
    for opcode in write_opcodes {
        assert!(out.contains(opcode), "opcode {opcode} fora do plano: {out}");
    }
    assert!(out.contains("dry-run"), "{out}");
    assert!(!planned.exists(), "--plan não pode gravar arquivo");

    // Plano de restauração sem --yes: nada de arquivo de segurança.
    let (code, out, err) = run(
        &dir,
        &["restore", &backup.to_string_lossy(), ids.0, ids.1],
    );
    assert_eq!(code, EXIT_OK, "restore --plan: {out}\n{err}");
    for name in region_names() {
        assert!(out.contains(&format!("região {name}")), "{out}");
    }
    for opcode in write_opcodes {
        assert!(out.contains(opcode), "opcode {opcode} fora do plano: {out}");
    }
    assert!(out.contains("nenhum byte foi enviado"), "{out}");
    assert!(
        !safety(&dir, ids).exists(),
        "dry-run não pode gravar o backup de segurança"
    );

    // --plan vence --yes: continua sem escrever.
    let (code, out, _) = run(
        &dir,
        &[
            "restore",
            &backup.to_string_lossy(),
            ids.0,
            ids.1,
            "--plan",
            "--yes",
        ],
    );
    assert_eq!(code, EXIT_OK, "{out}");
    assert!(
        !out.contains("aplicado") && !safety(&dir, ids).exists(),
        "--plan com --yes não pode escrever: {out}"
    );

    // Restore aplicado, e de novo (idempotente).
    for round in 0..2 {
        let (code, out, err) = run(
            &dir,
            &[
                "restore",
                &backup.to_string_lossy(),
                ids.0,
                ids.1,
                "--yes",
            ],
        );
        assert_eq!(code, EXIT_OK, "restore {round}: {out}\n{err}");
        assert!(out.contains("restore por região"), "{out}");
        assert!(out.contains("restaurada e conferida"), "{out}");
        assert!(out.contains("escrita(s)"), "{out}");
        assert!(
            out.contains("veredito:") && out.contains("restore completo"),
            "o veredito tem de fechar o relatório: {out}"
        );
        assert!(safety(&dir, ids).exists(), "restore tem de gravar a segurança");
    }

    // Diff entre o backup e a cópia arquivada da placa: idênticos.
    let (code, out, err) = run(
        &dir,
        &[
            "diff",
            &backup.to_string_lossy(),
            &archived(&dir, ids).to_string_lossy(),
        ],
    );
    assert_eq!(code, EXIT_OK, "diff: {out}\n{err}");
    assert!(out.contains("nenhuma mudança semântica"), "{out}");
    assert!(out.contains("6 região(ões)"), "{out}");

    // Apply pontual: dry-run e aplicado.
    let (code, out, err) = run(
        &dir,
        &[
            "apply",
            "--keymap",
            "base:5:hid:04",
            "--backup",
            &backup.to_string_lossy(),
            ids.0,
            ids.1,
        ],
    );
    assert_eq!(code, EXIT_OK, "apply dry: {out}\n{err}");
    assert!(out.contains("dry-run: nada foi escrito"), "{out}");

    let (code, out, err) = run(
        &dir,
        &[
            "apply",
            "--keymap",
            "base:5:hid:04",
            "--backup",
            &backup.to_string_lossy(),
            ids.0,
            ids.1,
            "--yes",
        ],
    );
    assert_eq!(code, EXIT_OK, "apply: {out}\n{err}");
    assert!(out.contains("apply por região aplicado"), "{out}");
    assert!(out.contains("1 escrita(s)"), "{out}");
}

#[test]
fn via_board_runs_the_whole_region_cycle() {
    cycle(
        "via",
        "via",
        VIA,
        "per_key_lighting",
        &["0x13", "0x0f", "0x03"],
    );
}

#[test]
fn ruilianwei_board_runs_the_whole_region_cycle() {
    cycle(
        "rlw",
        "ruilianwei",
        RLW,
        "settings",
        &["0x18", "0x19", "0x09"],
    );
}

#[test]
fn restore_refuses_a_backup_with_a_missing_region() {
    let dir = scratch("missing-region");
    let backup = dir.join("via.json");
    let (code, _, err) = run(&dir, &["backup", VIA.0, VIA.1, "--out", &backup.to_string_lossy()]);
    assert_eq!(code, EXIT_OK, "{err}");

    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).expect("backup")).expect("json");
    let regions = json["regions"].as_array_mut().expect("regiões");
    regions.retain(|dump| dump["kind"] != serde_json::json!("macros"));
    let tampered = dir.join("tampered.json");
    fs::write(&tampered, serde_json::to_vec_pretty(&json).expect("json")).expect("gravar");

    let (code, out, err) = run(
        &dir,
        &[
            "restore",
            &tampered.to_string_lossy(),
            VIA.0,
            VIA.1,
            "--yes",
        ],
    );
    assert_eq!(code, EXIT_FAILED, "conjunto de regiões diferente: {out}\n{err}");
    assert!(err.contains("outra grade") || err.contains("regiões"), "{err}");
    assert!(
        !safety(&dir, VIA).exists(),
        "recusa antes de qualquer escrita: nada de backup de segurança"
    );
}

#[test]
fn restore_refuses_a_backup_from_another_family() {
    let dir = scratch("cross-family");
    let backup = dir.join("via.json");
    let (code, _, err) = run(&dir, &["backup", VIA.0, VIA.1, "--out", &backup.to_string_lossy()]);
    assert_eq!(code, EXIT_OK, "{err}");

    let (code, out, err) = run(
        &dir,
        &[
            "restore",
            &backup.to_string_lossy(),
            RLW.0,
            RLW.1,
            "--family",
            "ruilianwei",
            "--yes",
        ],
    );
    assert_eq!(code, EXIT_FAILED, "{out}\n{err}");
    assert!(err.contains("restore recusado"), "{err}");
    assert!(!safety(&dir, RLW).exists(), "nada pode ser escrito");
}

#[test]
fn an_ambiguous_usb_pair_is_refused_without_a_family_override() {
    let dir = scratch("ambiguous");
    let backup = dir.join("ambiguous.json");
    let (code, out, err) = run(&dir, &["backup", "3151", "5038", "--out", &backup.to_string_lossy()]);
    assert_eq!(code, EXIT_FAILED, "{out}\n{err}");
    assert!(err.contains("mais de uma família"), "{err}");
    assert!(err.contains("--family"), "{err}");
    assert!(!backup.exists(), "recusa não pode gravar backup");

    // Com o override o plano sai; nada é aberto.
    let (code, out, err) = run(&dir, &["backup", "3151", "5038", "--family", "gen2", "--plan"]);
    assert_eq!(code, EXIT_OK, "{out}\n{err}");
    assert!(out.contains("plano de captura (ROYUAN gen2"), "{out}");
    assert!(out.contains("região keymap_layers"), "{out}");
}

#[test]
fn a_family_override_that_the_catalog_does_not_support_is_refused() {
    let dir = scratch("wrong-family");
    let (code, _, err) = run(&dir, &["backup", VIA.0, VIA.1, "--family", "ruilianwei", "--plan"]);
    assert_eq!(code, EXIT_FAILED);
    assert!(err.contains("não confere"), "{err}");
}

#[test]
fn regions_command_prints_the_matrix() {
    let dir = scratch("matrix");
    let (code, out, err) = run(&dir, &["regions"]);
    assert_eq!(code, EXIT_OK, "{err}");
    for name in region_names() {
        assert!(out.contains(name), "matriz sem {name}: {out}");
    }
    for family in ["yc500", "gen2", "via", "ruilianwei"] {
        assert!(out.contains(family), "matriz sem {family}: {out}");
    }
    assert!(out.contains("motivos das não suportadas"), "{out}");
}
