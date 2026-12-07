//! `wireless` pelo binário: canais, plano e recusas. O `plan` nunca abre HID;
//! só `status` abre, e por isso não é exercitado aqui (sem placa).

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
fn channels_lists_the_five_channels_and_the_ten_rows() {
    let (code, out, err) = run(&["wireless", "channels"]);
    assert_eq!(code, 0, "{out}{err}");
    for channel in 1..=5 {
        assert!(
            out.contains(&format!("bluetooth {channel}")),
            "canal {channel} ausente:\n{out}"
        );
    }
    assert!(out.contains("slot 0e 00 00 00"), "{out}");
    assert!(out.contains("slot 0e 00 04 00"), "{out}");
    assert!(out.contains("slot 0e 00 05 00"), "{out}");
    assert!(out.contains("slot 0e 00 06 00"), "{out}");
    assert!(out.contains("slot 0e 00 ff 00"), "{out}");
    assert!(out.contains("slot 0e 01 00 00"), "{out}");
    assert!(out.contains("slot 0e 01 01 00"), "{out}");
    assert!(out.contains("canais Bluetooth: 1, 2, 3, 4, 5"), "{out}");
    assert!(out.contains("nada foi enviado"), "{out}");
}

#[test]
fn channels_json_is_ten_rows() {
    let (code, out, _) = run(&["wireless", "channels", "--json"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(out.matches("\"label\"").count(), 10, "{out}");
    assert!(out.contains("\"slot\":[14,0,2,0]"), "{out}");
}

#[test]
fn plan_channel_three_prints_slot_and_frame() {
    let (code, out, err) = run(&["wireless", "plan", "--channel", "3"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("SET_CONNECTION_CHANNEL não existe no gen2"), "{out}");
    assert!(out.contains("bluetooth 3"), "{out}");
    assert!(out.contains("slot    : 0e 00 02 00"), "{out}");
    // gen2 single-slot 0x0A, profile 0, slot 16, commit, checksum e4.
    assert!(out.contains("frame   : 0a 00 10 00 00 01 00 e4 0e 00 02 00"), "{out}");
    assert!(out.contains("nada foi enviado"), "{out}");
}

#[test]
fn plan_channel_one_and_five_are_valid() {
    let (code, out, _) = run(&["wireless", "plan", "--channel", "1"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("slot    : 0e 00 00 00"), "{out}");

    let (code, out, _) = run(&["wireless", "plan", "--channel", "5"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("slot    : 0e 00 04 00"), "{out}");
}

#[test]
fn plan_channel_zero_is_refused() {
    let (code, _, err) = run(&["wireless", "plan", "--channel", "0"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("fora de 1..=5"), "{err}");
}

#[test]
fn plan_channel_six_is_refused() {
    let (code, _, err) = run(&["wireless", "plan", "--channel", "6"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("fora de 1..=5"), "{err}");
}

#[test]
fn plan_bt_target_out_of_range_is_refused() {
    let (code, _, err) = run(&["wireless", "plan", "--target", "bt9"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("fora de 1..=5"), "{err}");
}

#[test]
fn plan_pairing_and_fixed_targets() {
    let (code, out, _) = run(&["wireless", "plan", "--pair", "24g"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("slot    : 0e 01 00 00"), "{out}");

    let (code, out, _) = run(&["wireless", "plan", "--target", "cycle"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("slot    : 0e 00 ff 00"), "{out}");

    let (code, out, _) = run(&["wireless", "plan", "--target", "wired"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("slot    : 0e 00 06 00"), "{out}");
}

#[test]
fn plan_yc500_uses_its_own_single_slot_opcode() {
    let (code, out, err) = run(&[
        "wireless", "plan", "--channel", "2", "--family", "yc500", "--slot", "4",
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("no yc500"), "{out}");
    assert!(out.contains("slot    : 0e 00 01 00"), "{out}");
    assert!(out.contains("frame   : 13 00 04 00"), "{out}");
}

#[test]
fn plan_without_a_target_is_a_usage_error() {
    let (code, _, err) = run(&["wireless", "plan"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("exige --channel"), "{err}");
}

#[test]
fn status_without_ids_is_a_usage_error() {
    let (code, _, err) = run(&["wireless", "status"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("usage: epomaker wireless status"), "{err}");
}
