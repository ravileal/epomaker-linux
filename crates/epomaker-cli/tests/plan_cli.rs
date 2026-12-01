//! O plano de leitura do `probe-sweep`, sem tocar em HID.
//!
//! `--plan-only` imprime o plano e sai antes de abrir o dispositivo, então estes
//! testes rodam em qualquer máquina. O que se prova: o gen2 usa o plano do
//! codec, o par ambíguo e o `--catalogue` caem na lista fixa, e a allowlist de
//! leitura continua sendo o filtro final.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

fn sweep(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN)
        .args(["probe-sweep"])
        .args(args)
        .output()
        .expect("rodar epomaker probe-sweep");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn the_gen2_plan_comes_from_the_codec_and_never_opens_hid() {
    let (code, out, err) = sweep(&["3151", "5041", "--family", "gen2", "--plan-only"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("read_plan do codec"), "{out}");
    assert!(out.contains("0x8a GET_KEYMATRIX"), "{out}");
    assert!(out.contains("0x8c LOAD_CUSTOM_LAYER"), "{out}");
    assert!(out.contains("0x86 GET_DEBOUNCE"), "{out}");
    assert!(!out.contains("0x0a "), "nenhuma escrita do gen2: {out}");
    assert!(
        !err.contains("open:"),
        "o plano não pode abrir o dispositivo: {err}"
    );
}

#[test]
fn a_unique_gen2_pair_is_detected_without_family() {
    // 3151:5009 (KiiBOOM Cybrix 29) é a única linha do catálogo nesse par e a
    // família dela é gen2. O antigo 3151:502b virou o par do receptor 2.4G da
    // HE75 Mag (yc500) no catálogo reconstruído.
    let (code, out, _) = sweep(&["3151", "5009", "--plan-only"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("read_plan do codec"), "{out}");
}

#[test]
fn an_ambiguous_pair_falls_back_to_the_catalogue_list() {
    // 3151:5038 é yc500 e gen2 ao mesmo tempo.
    let (code, out, _) = sweep(&["3151", "5038", "--plan-only"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("lista fixa"), "{out}");
    assert!(out.contains("catálogo"), "{out}");
}

#[test]
fn catalogue_can_be_forced() {
    let (code, out, _) = sweep(&["3151", "5041", "--catalogue", "--plan-only"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("lista fixa"), "{out}");
}

#[test]
fn explicit_opcodes_win_and_are_still_allowlisted() {
    let (code, out, _) = sweep(&["3151", "5041", "--opcodes", "8f,8c", "--plan-only"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("0x8c LOAD_CUSTOM_LAYER"), "{out}");
    assert!(!out.contains("0x89"), "{out}");

    // Um write explícito continua sendo recusado antes de qualquer HID.
    let (code, out, err) = sweep(&["3151", "5041", "--opcodes", "8f,0c"]);
    assert_eq!(code, 2, "{out}\n{err}");
    assert!(err.contains("allowlist"), "{err}");
    assert!(err.contains("0x0c"), "{err}");
}

#[test]
fn the_planned_allowlist_never_contains_a_write() {
    let (code, out, _) = sweep(&["3151", "5041", "--family", "gen2", "--plan-only"]);
    assert_eq!(code, 0, "{out}");
    for write in [
        "0x0a ", "0x0b ", "0x0c ", "0x06 ", "0x09 ", "0x07 ", "0x16 ",
    ] {
        assert!(!out.contains(write), "{write} é escrita: {out}");
    }
}
