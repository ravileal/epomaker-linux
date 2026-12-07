//! `advanced` pelo binário: os quatro dry-runs. Nenhum teste abre HID.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

fn run(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .args(args)
        .output()
        .expect("executar epomaker");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn combo_two_and_three_keys_print_the_vendor_slot() {
    let (code, out, _) = run(&["advanced", "combo", "0xE0", "0x04"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("slot   : 00 e0 04 00"), "{out}");
    assert!(out.contains("frame  : 0a 00 00 00 00 01 00 f4"), "{out}");
    assert!(out.contains("nada foi enviado"), "{out}");

    let (code, out, _) = run(&["advanced", "combo", "0xE0", "0xE2", "0x4C"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("slot   : 00 e0 e2 4c"), "{out}");
}

#[test]
fn combo_refuses_one_key_three_identical_and_non_hid() {
    for args in [
        vec!["advanced", "combo", "0x04"],
        vec!["advanced", "combo", "4", "4", "4"],
        vec!["advanced", "combo", "0x04", "0x03"],
        vec!["advanced", "combo", "0x04", "0x05", "0x06", "0x07"],
    ] {
        let (code, _, err) = run(&args);
        assert_eq!(code, 1, "{args:?} should fail, stderr={err}");
    }
}

#[test]
fn combo_json_carries_the_slot_and_dry_run_flag() {
    let (code, out, _) = run(&["advanced", "combo", "0xE0", "0x04", "--json"]);
    assert_eq!(code, 0, "{out}");
    let value: serde_json::Value = serde_json::from_str(out.trim()).expect("json");
    assert_eq!(value["slot"], "00 e0 04 00");
    assert_eq!(value["dry_run"], true);
}

#[test]
fn dks_prints_the_sixteen_byte_entry() {
    let (code, out, _) = run(&["advanced", "dks"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("10 1e 1e 10 00 00 00 00 00 00 00 00 00 00 00 00"), "{out}");
    assert!(out.contains("16 bytes"), "{out}");
}

#[test]
fn dks_refuses_overlap_and_a_course_gap() {
    let (code, _, err) = run(&["advanced", "dks", "--make1", "2.0", "--make2", "1.0"]);
    assert_eq!(code, 1);
    assert!(err.contains("overlap"), "{err}");

    let (code, _, err) = run(&[
        "advanced", "dks", "--make1", "1.0", "--make2", "2.5", "--break1", "2.4",
        "--break2", "1.0",
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("cover"), "{err}");
}

#[test]
fn dks_four_actions_are_the_four_levels() {
    let (code, out, _) = run(&[
        "advanced", "dks", "--a1", "0x04", "--a2", "0x05", "--a3", "0x06", "--a4", "0x07",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("10 1e 1e 10 00 04 00 05 00 06 00 07"),
        "{out}"
    );
}

#[test]
fn travel_is_capped_at_three_point_three_and_upto_0005() {
    let (code, out, _) = run(&["advanced", "travel", "1.600"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("counts : 320"), "{out}");

    let (code, _, err) = run(&["advanced", "travel", "3.31"]);
    assert_eq!(code, 1);
    assert!(err.contains("outside"), "{err}");

    let (code, _, err) = run(&["advanced", "travel", "1.6005"]);
    assert_eq!(code, 1);
    assert!(err.contains("multiple"), "{err}");
}

#[test]
fn travel_uses_the_model_step_when_declared() {
    let (code, out, _) = run(&[
        "advanced", "travel", "1.61", "--model-step", "0.01",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("passo 0.010"), "{out}");
    assert!(out.contains("counts : 161"), "{out}");
}

#[test]
fn dpi_takes_the_step_from_the_sensor() {
    let (code, out, _) = run(&[
        "advanced", "dpi", "10000", "--sensor", "PAW3311", "--max", "24000",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("passo  : 100"), "{out}");

    let (code, out, _) = run(&[
        "advanced", "dpi", "40000", "--sensor", "PAW3955", "--max", "40000",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("passo  : 100"), "{out}");

    let (code, _, err) = run(&[
        "advanced", "dpi", "9990", "--sensor", "PAW3311", "--max", "24000",
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("multiple"), "{err}");
}

#[test]
fn dpi_step_ranges_override_the_sensor() {
    let (code, out, _) = run(&[
        "advanced", "dpi", "32000", "--sensor", "PAW3315", "--max", "32000", "--range",
        "50-10000:50", "--range", "10000-16000:100", "--range", "16000-32000:200",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("passo  : 200 (3 override)"), "{out}");
}
