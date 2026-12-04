//! O par press/release de macro: press sem release, release sem press e par
//! válido — no slot, no arquivo e no caminho de leitura.
//!
//! Os bytes usados são os do slot de 256 bytes do `royuan_codec::macro_edit`
//! (`rey/vendor/bundle.pretty.js:42174-42197`): `repeat` u16 LE, registros
//! `[usage, flag|delay]`, terminator `00 00`.

use epomaker_backup::model::{DeviceIdentity, LayerKind, MacroSlot, ProtocolVariant};
use epomaker_backup::{
    check_macro_balance, decode, encode, BackupFile, Error, MacroBalanceKind, Slot,
};

fn board() -> BackupFile {
    let mut file = BackupFile::new(DeviceIdentity::new(
        0x3151,
        0x5038,
        "EPOMAKER HE108",
        ProtocolVariant::RoyuanYc500,
    ));
    file.set_slot(0, LayerKind::Base, 0, Slot::from_hid(0x04))
        .unwrap();
    file
}

/// `press(0x04)` com delay 1, sem release.
const STUCK: [u8; 4] = [0x01, 0x00, 0x04, 0x81];
/// `release(0x05)` sem press nenhum.
const ORPHAN: [u8; 4] = [0x01, 0x00, 0x05, 0x01];
/// `press(0x04)` + `release(0x04)`.
const PAIR: [u8; 8] = [0x01, 0x00, 0x04, 0x81, 0x04, 0x28, 0x00, 0x00];

#[test]
fn a_press_without_release_is_refused_at_write_time() {
    let mut file = board();
    file.macros.push(MacroSlot::from_bytes(0, &STUCK).unwrap());
    let error = encode(&file).expect_err("tecla presa não é gravada");
    match error {
        Error::MacroBalance(problem) => {
            assert_eq!(problem.index, 0);
            assert_eq!(problem.kind, MacroBalanceKind::Unreleased { usage: 0x04 });
        }
        other => panic!("erro errado: {other}"),
    }
}

#[test]
fn a_release_without_press_is_refused_at_write_time() {
    let mut file = board();
    file.macros.push(MacroSlot::from_bytes(3, &ORPHAN).unwrap());
    let error = encode(&file).expect_err("release órfão não é gravado");
    match error {
        Error::MacroBalance(problem) => {
            assert_eq!(problem.index, 3);
            assert_eq!(problem.kind, MacroBalanceKind::Unpressed { usage: 0x05 });
        }
        other => panic!("erro errado: {other}"),
    }
}

#[test]
fn a_valid_pair_round_trips_and_audits_clean() {
    let mut file = board();
    file.macros.push(MacroSlot::from_bytes(0, &PAIR).unwrap());
    file.check_macro_balance().unwrap();
    let text = encode(&file).unwrap();
    let back = decode(&text).unwrap();
    assert_eq!(back.macros[0].bytes().unwrap(), PAIR.to_vec());
    // O container carrega o blob cru: nada é reescrito para "consertar" o
    // macro, e o que sai é o que entrou.
    assert!(text.contains("01000481042800"));
}

#[test]
fn the_error_names_the_slot_and_the_key() {
    let mut file = board();
    file.macros
        .push(MacroSlot::from_bytes(0, &[0x01, 0x00, 0x1A, 0x81, 0x00, 0x00]).unwrap());
    let message = encode(&file).unwrap_err().to_string();
    assert!(message.contains("macro 0"), "{message}");
    assert!(message.contains("0x1A"), "{message}");
    assert!(message.contains("presa"), "{message}");
}

#[test]
fn reading_stays_permissive_for_files_sealed_before_the_rule() {
    // Arquivo montado à mão: hash de seção correto, macro com tecla presa. A
    // leitura aceita (backups antigos abrem); a gravação recusa.
    let mut file = board();
    file.macros.push(MacroSlot::from_bytes(0, &STUCK).unwrap());
    file.validate().unwrap();
    let damaged = file.clone().sealed().expect_err("selar recusa");
    assert!(matches!(damaged, Error::MacroBalance(_)));

    let mut repaired = file.clone();
    repaired.validate().unwrap();
    repaired.integrity = repaired.computed_integrity().unwrap();
    let body = serde_json::to_string_pretty(&repaired).unwrap();
    let text = epomaker_backup::container::frame(1, &body);
    let back = decode(&text).expect("leitura não julga balanço");
    assert_eq!(back.macros[0].bytes().unwrap(), STUCK.to_vec());
    assert!(matches!(
        back.check_macro_balance(),
        Err(Error::MacroBalance(_))
    ));
}

#[test]
fn the_free_function_reports_the_first_stuck_key() {
    let macros = vec![
        MacroSlot::from_bytes(0, &PAIR).unwrap(),
        MacroSlot::from_bytes(1, &STUCK).unwrap(),
    ];
    let problem = check_macro_balance(&macros).unwrap_err();
    assert_eq!(problem.index, 1);
}
