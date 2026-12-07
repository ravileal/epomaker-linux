//! O plano de leitura do `probe-sweep`, sem tocar em HID.
//!
//! `--plan-only` imprime o plano e sai antes de abrir o dispositivo, então estes
//! testes rodam em qualquer máquina. O que se prova: o gen2 usa o plano do
//! codec, o par ambíguo e o `--catalogue` caem na lista fixa, e a allowlist de
//! leitura continua sendo o filtro final.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

fn sweep(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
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

/// As linhas do catálogo embutido para um par USB, como o CLI as imprime.
///
/// Lê o mesmo binário (`epomaker catalog`), sem HID: o teste prova a premissa
/// de dados no mesmo lugar onde ela é usada, em vez de confiar num comentário.
fn catalogue_lines(pair: &str) -> Vec<String> {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .arg("catalog")
        .output()
        .expect("rodar epomaker catalog");
    assert!(output.status.success(), "epomaker catalog falhou");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.lines()
        .filter(|line| line.starts_with(pair))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_pair_in_two_families_falls_back_to_the_fixed_catalogue_list() {
    // 3151:5009 tem duas linhas no catálogo: a KiiBOOM Cybrix 29 é gen2 e a
    // yc3121_fibo75_soc_hall_8k é yc500. O par deixou de ser único quando o
    // catálogo cresceu de 59 para 1342 linhas; escolher uma das famílias em
    // silêncio sondaria a placa com o plano errado.
    let lines = catalogue_lines("3151:5009");
    assert_eq!(
        lines.len(),
        2,
        "3151:5009 tem de continuar ambíguo (duas famílias): {lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("KiiBOOM Cybrix 29") && line.ends_with("RoyuanGen2")),
        "a linha gen2 do par tem de ser a KiiBOOM Cybrix 29: {lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("yc3121_fibo75_soc_hall_8k")
                && line.ends_with("RoyuanYc500")),
        "a linha yc500 do par tem de ser a yc3121_fibo75_soc_hall_8k: {lines:?}"
    );

    let (code, out, err) = sweep(&["3151", "5009", "--plan-only"]);
    assert_eq!(code, 0, "par ambíguo ainda imprime o plano: {out}\n{err}");
    assert!(
        out.contains("catálogo (lista fixa"),
        "par ambíguo (gen2 e yc500) cai na lista fixa e a mensagem diz que caiu: {out}"
    );
    assert!(
        !out.contains("read_plan do codec") && !out.contains("ROYUAN gen2"),
        "par ambíguo não pode escolher gen2 em silêncio: {out}"
    );
    assert!(!out.contains("0x0a "), "nenhuma escrita do gen2: {out}");
    assert!(
        !err.contains("open:"),
        "o plano não pode abrir o dispositivo: {err}"
    );
}

#[test]
fn a_unique_gen2_pair_is_detected_without_family() {
    // 374a:a262 (VKMS yc3123_vk99c_3m_1k) é hoje a única linha do catálogo
    // nesse par e a família dela é gen2, então o `--family` não é preciso.
    let lines = catalogue_lines("374a:a262");
    assert!(
        lines.len() == 1
            && lines[0].contains("yc3123_vk99c_3m_1k")
            && lines[0].ends_with("RoyuanGen2"),
        "374a:a262 precisa continuar sendo uma linha gen2 só: {lines:?}"
    );

    let (code, out, err) = sweep(&["374a", "a262", "--plan-only"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(
        out.contains("read_plan do codec"),
        "par único gen2 tem de usar o plano do codec: {out}"
    );
    assert!(
        out.contains("ROYUAN gen2"),
        "par único gen2 tem de nomear a família detectada: {out}"
    );
    assert!(
        !out.contains("lista fixa"),
        "par único gen2 não cai na lista fixa: {out}"
    );
    assert!(!out.contains("0x0a "), "nenhuma escrita do gen2: {out}");
    assert!(
        !err.contains("open:"),
        "o plano não pode abrir o dispositivo: {err}"
    );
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
