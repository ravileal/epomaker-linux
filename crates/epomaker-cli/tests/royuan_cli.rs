//! O ciclo ROYUAN pelo binário, no backend simulado (`EPOMAKER_SIM=1`).
//!
//! Prova o roteamento: `backup`, `restore`, `diff` e `apply` de uma placa
//! ROYUAN usam o modelo de regiões, o arquivo tem `per_key_lighting`, e a
//! linha `caminho: …` diz qual caminho rodou. O caminho de páginas antigo
//! continua existindo atrás de `--legacy-pages`, e é testado no mesmo lugar.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use epomaker_registry::{Family as RegistryFamily, Registry};

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

/// Par USB que o catálogo resolve para uma única família — o mesmo critério de
/// `Board::from_registry_with_family` (par com fio ou par do receptor 2.4G).
///
/// Fixar VID/PID no teste envelhece rápido: o catálogo é reconstruído a partir
/// dos registros do vendor e um par que ontem era só gen2 hoje pode virar só
/// yc500 (ou ambíguo). Aqui a placa é procurada no próprio catálogo.
fn unique_board(want: RegistryFamily) -> (String, String) {
    let registry = Registry::embedded();
    let mut pairs: Vec<(u16, u16)> = Vec::new();
    for device in registry.devices() {
        pairs.push((device.vendor_id, device.product_id));
        if let (Some(vid), Some(pid)) = (device.wireless_vendor_id, device.wireless_product_id) {
            pairs.push((vid, pid));
        }
    }
    pairs.sort_unstable();
    pairs.dedup();

    let mut candidates: Vec<(usize, u16, u16)> = Vec::new();
    for (vid, pid) in pairs {
        let records = registry.by_usb_ids(vid, pid);
        if records.is_empty() {
            continue;
        }
        let mut families: Vec<RegistryFamily> = Vec::new();
        for record in &records {
            let family = record.family();
            if !families.contains(&family) {
                families.push(family);
            }
        }
        if families == [want] {
            candidates.push((records.len(), vid, pid));
        }
    }
    // Menos linhas primeiro, depois o menor par: escolha determinística.
    candidates.sort_unstable();
    let (_, vid, pid) = candidates.first().copied().unwrap_or_else(|| {
        panic!("o catálogo não tem nenhum par que resolva só para {want:?}")
    });
    (format!("{vid:04x}"), format!("{pid:04x}"))
}

fn gen2_board() -> (&'static str, &'static str) {
    static PAIR: OnceLock<(String, String)> = OnceLock::new();
    let pair = PAIR.get_or_init(|| unique_board(RegistryFamily::RoyuanGen2));
    (pair.0.as_str(), pair.1.as_str())
}

fn yc500_board() -> (&'static str, &'static str) {
    static PAIR: OnceLock<(String, String)> = OnceLock::new();
    let pair = PAIR.get_or_init(|| unique_board(RegistryFamily::RoyuanYc500));
    (pair.0.as_str(), pair.1.as_str())
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("epomaker-royuan-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN)
        .env("EPOMAKER_SIM", "1")
        .env("EPOMAKER_BACKUP_DIR", dir)
        .env_remove("EPOMAKER_LEGACY_PAGES")
        .args(args)
        .output()
        .expect("executar epomaker");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn archived(dir: &Path, ids: (&str, &str)) -> PathBuf {
    dir.join(format!("{}-{}.epbk", ids.0, ids.1))
}

fn safety_file(ids: (&str, &str)) -> String {
    format!("{}-{}.pre-write.ops.json", ids.0, ids.1)
}

#[test]
fn a_royuan_backup_goes_through_the_region_model_with_per_key() {
    let gen2 = gen2_board();
    let dir = scratch("backup");
    let backup = dir.join("gen2.json");
    let (code, out, err) = run(
        &dir,
        &[
            "backup",
            gen2.0,
            gen2.1,
            "--family",
            "gen2",
            "--out",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "backup: {out}\n{err}");
    assert!(
        out.contains("caminho: região (ROYUAN gen2 — per_key_lighting incluída no arquivo)"),
        "{out}"
    );
    assert!(out.contains("6 regiões, 6 suportadas"), "{out}");

    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).expect("backup")).expect("json");
    assert_eq!(json["family"], serde_json::json!("royuan-gen2"));
    let regions = json["regions"].as_array().expect("regiões");
    assert_eq!(regions.len(), 6);
    let per_key = regions
        .iter()
        .find(|dump| dump["kind"] == serde_json::json!("per_key_lighting"))
        .expect("per_key_lighting no arquivo");
    assert_eq!(per_key["status"], serde_json::json!("supported"));
    assert_eq!(
        per_key["bytes"].as_array().expect("bytes").len(),
        378,
        "126 teclas × 3 bytes"
    );
}

#[test]
fn restore_and_diff_round_trip_the_royuan_regions() {
    let gen2 = gen2_board();
    let dir = scratch("restore");
    let backup = dir.join("gen2.json");
    let (code, _, err) = run(
        &dir,
        &[
            "backup",
            gen2.0,
            gen2.1,
            "--family",
            "gen2",
            "--out",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "backup: {err}");

    // Plano (sem --yes): nada de arquivo de segurança.
    let (code, out, err) = run(
        &dir,
        &[
            "restore",
            &backup.to_string_lossy(),
            gen2.0,
            gen2.1,
            "--family",
            "gen2",
        ],
    );
    assert_eq!(code, 0, "restore --plan: {out}\n{err}");
    assert!(out.contains("região per_key_lighting"), "{out}");
    assert!(out.contains("nenhum byte foi enviado"), "{out}");
    assert!(!dir.join(safety_file(gen2)).exists());

    // Aplicado, e de novo (idempotente).
    for round in 0..2 {
        let (code, out, err) = run(
            &dir,
            &[
                "restore",
                &backup.to_string_lossy(),
                gen2.0,
                gen2.1,
                "--family",
                "gen2",
                "--yes",
            ],
        );
        assert_eq!(code, 0, "restore {round}: {out}\n{err}");
        assert!(out.contains("caminho: região (ROYUAN gen2)"), "{out}");
        assert!(out.contains("restore por região"), "{out}");
        assert!(
            out.contains("macros           restaurada e conferida"),
            "macros tem de aparecer conferida no relatório: {out}"
        );
        assert!(out.contains("veredito:") && out.contains("restore completo"), "{out}");
        assert!(dir.join(safety_file(gen2)).exists());
    }

    let (code, out, err) = run(
        &dir,
        &[
            "diff",
            &backup.to_string_lossy(),
            &archived(&dir, gen2).to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "diff: {out}\n{err}");
    assert!(out.contains("nenhuma mudança semântica"), "{out}");
    assert!(out.contains("6 região(ões)"), "{out}");
}

#[test]
fn apply_on_a_royuan_board_uses_the_region_keymap() {
    let yc500 = yc500_board();
    let dir = scratch("apply");
    let backup = dir.join("yc500.json");
    let (code, _, err) = run(
        &dir,
        &[
            "backup",
            yc500.0,
            yc500.1,
            "--family",
            "yc500",
            "--out",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "backup: {err}");

    let (code, out, err) = run(
        &dir,
        &[
            "apply",
            "--keymap",
            "base:5:hid:04",
            "--backup",
            &backup.to_string_lossy(),
            yc500.0,
            yc500.1,
            "--family",
            "yc500",
        ],
    );
    assert_eq!(code, 0, "apply dry: {out}\n{err}");
    assert!(out.contains("dry-run: nada foi escrito"), "{out}");
    assert!(out.contains("região keymap_layers"), "{out}");

    let (code, out, err) = run(
        &dir,
        &[
            "apply",
            "--keymap",
            "base:5:hid:04",
            "--backup",
            &backup.to_string_lossy(),
            yc500.0,
            yc500.1,
            "--family",
            "yc500",
            "--yes",
        ],
    );
    assert_eq!(code, 0, "apply: {out}\n{err}");
    assert!(out.contains("apply por região aplicado"), "{out}");
    assert!(out.contains("1 escrita(s)"), "{out}");
    assert!(out.contains("caminho: região (ROYUAN yc500)"), "{out}");
    // O apply toca só `keymap_layers`; a cor por tecla do arquivo continua lá.
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).expect("backup")).expect("json");
    let per_key = json["regions"]
        .as_array()
        .expect("regiões")
        .iter()
        .find(|dump| dump["kind"] == serde_json::json!("per_key_lighting"))
        .expect("per_key_lighting preservada");
    assert_eq!(per_key["bytes"].as_array().expect("bytes").len(), 378);
}

#[test]
fn the_legacy_page_path_still_runs_and_says_so() {
    let gen2 = gen2_board();
    let dir = scratch("legacy");
    let backup = dir.join("legacy.epbk");
    let (code, out, err) = run(
        &dir,
        &[
            "backup",
            gen2.0,
            gen2.1,
            "--family",
            "gen2",
            "--legacy-pages",
            "--out",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "backup legado: {out}\n{err}");
    assert!(
        out.contains("caminho: página ROYUAN (legado — sem per_key_lighting)"),
        "{out}"
    );
    assert!(out.contains("resumo:"), "{out}");
    let text = fs::read_to_string(&backup).expect("backup legado");
    assert!(
        !text.contains("per_key_lighting"),
        "o caminho legado não captura a cor por tecla"
    );
}

#[test]
fn the_capture_plan_names_every_royuan_region() {
    let gen2 = gen2_board();
    let dir = scratch("plan");
    let (code, out, err) = run(
        &dir,
        &["backup", gen2.0, gen2.1, "--family", "gen2", "--plan"],
    );
    assert_eq!(code, 0, "{out}\n{err}");
    for region in [
        "identity",
        "keymap_layers",
        "lighting",
        "macros",
        "per_key_lighting",
        "settings",
    ] {
        assert!(out.contains(&format!("região {region}")), "{region}: {out}");
    }
    assert!(out.contains("0x8c LOAD_CUSTOM_LAYER"), "{out}");
    assert!(out.contains("0x0c SAVE_CUSTOM_LAYER"), "{out}");
}
