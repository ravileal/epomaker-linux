//! CLI-level guards of `probe-sweep` that need no device at all.
//!
//! The allowlist is enforced before HID is touched, so these tests pass on a
//! machine with no keyboard attached and prove that a write opcode can never
//! reach the board.

use std::process::Command;

fn epomaker(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_epomaker")).env("EPOMAKER_LANG", "pt-BR")
        .args(args)
        .output()
        .expect("rodar o binário epomaker")
}

#[test]
fn a_write_opcode_is_refused_before_the_device_is_opened() {
    let output = epomaker(&["probe-sweep", "3151", "5030", "--opcodes", "07,09"]);
    assert_eq!(
        output.status.code(),
        Some(2),
        "recusa tem código próprio: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("allowlist"), "stderr: {stderr}");
    assert!(stderr.contains("0x07"), "stderr: {stderr}");
    assert!(stderr.contains("0x09"), "stderr: {stderr}");
    assert!(
        !stderr.contains("open:"),
        "não deveria tentar abrir o dispositivo: {stderr}"
    );
}

#[test]
fn the_communication_frames_are_not_reads_either() {
    // 0x01 COMMUNICATION_START and 0x02 COMMUNICATION_END open/close a vendor
    // session; they are not GETs and are refused like any other non-read.
    let output = epomaker(&["probe-sweep", "3151", "5030", "--opcodes", "01,02"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("0x01") && stderr.contains("0x02"), "stderr: {stderr}");
}

#[test]
fn a_bad_opcode_list_is_rejected_without_touching_hid() {
    let output = epomaker(&["probe-sweep", "3151", "5030", "--opcodes", "zz"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("opcode inválido"), "stderr: {stderr}");
}

#[test]
fn the_magnetic_and_identity_reads_are_on_the_allowlist_now() {
    // 0xE5 was measured answering on the board; the magnetic trio and the two
    // identity GETs come with it. --plan-only proves the allowlist accepted
    // them without opening HID.
    let output = epomaker(&[
        "probe-sweep",
        "3151",
        "5030",
        "--opcodes",
        "8f,e5,9c,9e,9b,d0,e6",
        "--plan-only",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    for (opcode, name) in [
        ("0xe5", "GET_MULTI_MAGNETISM"),
        ("0x9c", "GET_MAGNETISM_CAL"),
        ("0x9e", "GET_MAGNETISM_CALMAX"),
        ("0x9b", "GET_MAGNETISM_REPORT"),
        ("0xd0", "GET_SKU"),
        ("0xe6", "GET_FEATURE_LIST"),
    ] {
        assert!(
            stdout.contains(&format!("{opcode} {name}")),
            "{opcode} {name} fora do plano: {stdout}"
        );
    }
    assert!(
        !stdout.contains("fora da allowlist"),
        "nada pode ser descartado: {stdout}"
    );
}

#[test]
fn the_refused_set_still_names_the_six_writes() {
    // Session start/end, the LED/backup/macro writes and the pager burst are
    // refused before HID is opened — the magnetic extension did not open a
    // hole for them.
    let output = epomaker(&[
        "probe-sweep", "3151", "5030", "--opcodes", "01,02,07,09,0c,42",
    ]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    for opcode in ["0x01", "0x02", "0x07", "0x09", "0x0c", "0x42"] {
        assert!(stderr.contains(opcode), "{opcode} fora da recusa: {stderr}");
    }
    assert!(!stderr.contains("open:"), "não deveria abrir HID: {stderr}");
}

#[test]
fn a_write_frame_is_refused_before_hid() {
    let output = epomaker(&["probe-sweep", "3151", "5030", "--frame", "07 01 00"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("0x07"), "stderr: {stderr}");
    assert!(stderr.contains("allowlist"), "stderr: {stderr}");
    assert!(!stderr.contains("open:"), "stderr: {stderr}");
}

#[test]
fn a_prefixed_write_frame_is_judged_by_its_real_opcode() {
    // 0xAA is transport, not the opcode: 0x07 is still a write.
    let output = epomaker(&["probe-sweep", "3151", "5030", "--frame", "aa 07"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("0x07"), "stderr: {stderr}");
}

#[test]
fn the_frame_selectors_are_exclusive_and_validated() {
    let both = epomaker(&[
        "probe-sweep", "3151", "5030", "--candidate", "1", "--frame", "8f",
    ]);
    assert_eq!(both.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&both.stderr).contains("exclusivos"));

    let bad_frame = epomaker(&["probe-sweep", "3151", "5030", "--frame", "zz"]);
    assert_eq!(bad_frame.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_frame.stderr).contains("byte inválido"));

    let bad_candidate = epomaker(&["probe-sweep", "3151", "5030", "--candidate", "0"]);
    assert_eq!(bad_candidate.status.code(), Some(1));

    let missing = epomaker(&["probe-sweep", "3151", "5030", "--candidate", "9999"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("não existe"));
}

#[test]
fn the_deaf_flags_are_mutually_exclusive() {
    let output = epomaker(&[
        "probe-sweep",
        "3151",
        "5030",
        "--stop-on-deaf",
        "--resume-after-timeout",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("contradizem"));
}

#[test]
fn the_candidate_list_needs_no_board_and_numbers_the_frames() {
    let output = epomaker(&["probe-sweep", "--list-candidates"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("#1 "), "{stdout}");
    assert!(stdout.contains("0x8f"), "o identify é o candidato 1: {stdout}");
    assert!(stdout.contains("GET_MULTI_MAGNETISM"), "{stdout}");
}

#[test]
fn usage_is_printed_without_vid_and_pid() {
    let output = epomaker(&["probe-sweep"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("usage: epomaker probe-sweep"), "stderr: {stderr}");
}
