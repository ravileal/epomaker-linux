//! `epomaker light perkey` pelo binário: help e recusas que não tocam no HID.
//!
//! Os caminhos que leem ou escrevem a camada são provados com o firmware falso
//! nos testes de unidade do módulo (`perkey_cmd`); aqui só o que o processo
//! precisa decidir antes de abrir a placa: o subcomando, o slot, a cor e o
//! `--yes` do probe.

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

fn run(args: &[&str]) -> Output {
    Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .args(args)
        .output()
        .expect("o binário epomaker roda")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn light_perkey_help_sai_zero_e_nomeia_os_opcodes() {
    let output = run(&["light", "perkey", "--help"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("SAVE_CUSTOM_LAYER"), "{stdout}");
    assert!(stdout.contains("LOAD_CUSTOM_LAYER"), "{stdout}");
    assert!(stdout.contains("--one-key-probe"), "{stdout}");
}

#[test]
fn light_sem_subcomando_falha_com_usage() {
    let output = run(&["light"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("light perkey"));
}

#[test]
fn slot_fora_da_tabela_e_recusado_antes_de_abrir_a_placa() {
    let output = run(&[
        "light", "perkey", "3151", "5030", "--set", "4=ff0000", "--yes", "--family", "gen2",
    ]);
    assert!(!output.status.success());
    let text = stderr(&output);
    assert!(text.contains("slot 4"), "{text}");
    assert!(text.contains("não existe na tabela"), "{text}");
}

#[test]
fn cor_fora_de_faixa_e_recusada_antes_de_abrir_a_placa() {
    let output = run(&[
        "light", "perkey", "3151", "5030", "--set", "Q=ff00", "--yes", "--family", "gen2",
    ]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("fora de faixa"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn probe_sem_yes_e_recusado_antes_de_abrir_a_placa() {
    let output = run(&[
        "light",
        "perkey",
        "3151",
        "5030",
        "--one-key-probe",
        "Q=ff0000",
        "--family",
        "gen2",
    ]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("exige --yes"),
        "{}",
        stderr(&output)
    );
}
