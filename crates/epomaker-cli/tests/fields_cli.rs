//! `epomaker fields`, pelo binário: os 34 campos da HE65 V2, o null explícito
//! e a validação de faixa antes do plano.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

fn run(args: &[&str]) -> (String, String, i32) {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .args(args)
        .output()
        .expect("o binário tem de rodar");
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn the_default_model_is_the_he65_v2_and_nulls_are_not_zeroes() {
    let (stdout, stderr, code) = run(&["fields"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("HE65 V2"), "{stdout}");
    assert!(stdout.contains("productNum 3417"), "{stdout}");
    assert!(stdout.contains("34 campos"), "{stdout}");
    assert!(stdout.contains("20 com valor, 14 null no fornecedor"), "{stdout}");
    assert!(stdout.contains("field.fn_layer"), "{stdout}");
    assert!(stdout.contains("null (ausente no fornecedor)"), "{stdout}");
    assert!(
        stdout.contains("Não é zero"),
        "a saída precisa dizer que null não é zero:\n{stdout}"
    );
    assert!(!stdout.contains("field.fn_layer             0"), "{stdout}");
}

#[test]
fn the_json_form_carries_every_field_with_its_origin() {
    let (stdout, stderr, code) = run(&["fields", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).expect("JSON");
    let fields = parsed["fields"].as_array().expect("fields");
    assert_eq!(fields.len(), 34);
    let fn_layer = fields
        .iter()
        .find(|f| f["id"] == "field.fn_layer")
        .expect("fn_layer");
    assert!(fn_layer["value"].is_null(), "{fn_layer}");
    assert_eq!(fn_layer["status"], "ausente_no_fornecedor");
    assert_eq!(fn_layer["origin"], "inventory.json");

    let layers = fields
        .iter()
        .find(|f| f["id"] == "field.layers")
        .expect("layers");
    assert_eq!(layers["value"], "4");
    assert_eq!(layers["status"], "presente");
}

#[test]
fn check_accepts_the_declared_ranges_of_the_he65_v2() {
    let (stdout, stderr, code) = run(&["fields", "--check"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("faixas ok"), "{stdout}");
    assert!(stdout.contains("envelope do fornecedor"), "{stdout}");
}

#[test]
fn a_travel_above_the_vendor_envelope_is_refused_before_any_plan() {
    let (stdout, stderr, code) = run(&["fields", "--set", "travel=3.5", "--key", "12"]);
    assert_ne!(code, 0, "{stdout}");
    assert!(stderr.contains("fora de 0.100..=3.300"), "{stderr}");
    assert!(!stdout.contains("magnetic plan"), "{stdout}");
}

#[test]
fn a_travel_on_the_grid_prints_the_dry_run_plan() {
    let (stdout, stderr, code) = run(&["fields", "--set", "travel=1.200", "--key", "12"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains("epomaker magnetic plan 3151 5030 --key 12 --travel 1.200"),
        "{stdout}"
    );
    assert!(stdout.contains("plano (dry-run, nada é escrito)"), "{stdout}");
}

#[test]
fn a_value_off_the_vendor_step_is_refused() {
    let (_, stderr, code) = run(&["fields", "--set", "travel=1.2001", "--key", "12"]);
    assert_ne!(code, 0);
    assert!(stderr.contains("passo"), "{stderr}");
}

#[test]
fn debounce_outside_one_byte_is_refused() {
    let (_, stderr, code) = run(&["fields", "--set", "debounce=256"]);
    assert_ne!(code, 0);
    assert!(stderr.contains("fora de"), "{stderr}");
}

#[test]
fn an_unknown_model_is_an_error_not_an_empty_table() {
    let (_, stderr, code) = run(&["fields", "NAO-EXISTE"]);
    assert_ne!(code, 0);
    assert!(stderr.contains("nenhum modelo casou"), "{stderr}");
}
