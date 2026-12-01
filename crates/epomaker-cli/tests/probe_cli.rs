//! CLI-level guards of `probe-sweep` that need no device at all.
//!
//! The allowlist is enforced before HID is touched, so these tests pass on a
//! machine with no keyboard attached and prove that a write opcode can never
//! reach the board.

use std::process::Command;

fn epomaker(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_epomaker"))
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
fn usage_is_printed_without_vid_and_pid() {
    let output = epomaker(&["probe-sweep"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("usage: epomaker probe-sweep"), "stderr: {stderr}");
}
