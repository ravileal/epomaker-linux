//! `extras` pelo binário: só o caminho de plano. Nenhum teste aqui abre HID —
//! sem `--yes` o comando imprime os frames em hex e não toca em dispositivo.

use std::process::Command;

use epomaker_registry::{Family as RegistryFamily, Registry};

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

/// Um par USB cujos registros incluem `want`. `--family` resolve a ambiguidade,
/// então o par não precisa ser único — só precisa existir.
fn board(want: RegistryFamily) -> (String, String) {
    let registry = Registry::embedded();
    for device in registry.devices() {
        if device.family() == want {
            return (format!("{:04x}", device.vendor_id), format!("{:04x}", device.product_id));
        }
    }
    panic!("o catálogo não tem nenhuma linha {want:?}");
}

fn run(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR").args(args).output().expect("executar epomaker");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn gen2_writes_print_frames_and_never_open_a_device() {
    let (vid, pid) = board(RegistryFamily::RoyuanGen2);

    let (code, out, _) = run(&[
        "extras", &vid, &pid, "--family", "gen2", "magnetism", "--stream", "on", "--cal-min",
        "on",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1b 01 00 00 00 00 00 e3"), "{out}");
    assert!(out.contains("1c 01 00 00 00 00 00 e2"), "{out}");
    assert!(out.contains("nada foi enviado"), "{out}");

    let (code, out, _) = run(&[
        "extras", &vid, &pid, "--family", "gen2", "gif", "--frame", "2", "--frames", "5",
        "--delay", "40",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("gif: 8 frame(s)"), "{out}");
    assert!(out.contains("12 00 00 00 00 00 00 ed"), "{out}");

    let (code, out, _) = run(&[
        "extras", &vid, &pid, "--family", "gen2", "screen-read", "--kind", "16", "--width", "64",
        "--height", "32",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("a5 00 01 00 00 10 00 49"), "{out}");
}

#[test]
fn the_sku_gate_refuses_anything_but_titanhub() {
    let (vid, pid) = board(RegistryFamily::RoyuanGen2);
    let (code, out, err) = run(&["extras", &vid, &pid, "--family", "gen2", "sku", "--set", "7"]);
    assert_eq!(code, 1);
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("TITANHUB"), "{err}");

    let (code, out, _) = run(&[
        "extras", &vid, &pid, "--family", "gen2", "sku", "--set", "7", "--company", "TITANHUB",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("50 07 00 00 00 00 00 a8"), "{out}");
}

#[test]
fn yc500_writes_print_the_bitfield_and_the_rate() {
    let (vid, pid) = board(RegistryFamily::RoyuanYc500);

    let (code, out, _) = run(&[
        "extras", &vid, &pid, "--family", "yc500", "kboption", "--set", "C4,1,1",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("06 00 c4 01 01 00 00"), "{out}");

    let (code, out, _) = run(&[
        "extras", &vid, &pid, "--family", "yc500", "report-rate", "--set", "1000",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("04 00 03 00 00 00 00 f8"), "{out}");

    // 250 Hz não existe nesta família: o índice 5 é 125 Hz.
    let (code, _, err) = run(&[
        "extras", &vid, &pid, "--family", "yc500", "report-rate", "--set", "250",
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("250"), "{err}");

    let (code, out, _) = run(&[
        "extras", &vid, &pid, "--family", "yc500", "weather", "--forecast", "22,1",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("2a 00 00 00 00 00 00 d5 16 01"), "{out}");

    let (code, out, _) = run(&[
        "extras", &vid, &pid, "--family", "yc500", "macro-legacy", "--slot", "4", "--blob",
        "10 11 12 13",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("0b 04 00 38 01 00 00 b7"), "{out}");
}

#[test]
fn an_unknown_subcommand_names_the_usage() {
    let (code, _, err) = run(&["extras", "3151", "5030", "--family", "gen2", "nope"]);
    assert_eq!(code, 1);
    assert!(err.contains("subcomando desconhecido"), "{err}");
}
