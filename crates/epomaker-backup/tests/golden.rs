//! Fixture dourado: o arquivo comitado em `tests/data/` fecha o ciclo.
//!
//! Este teste é o que trava o formato: se um campo mudar de nome, de ordem
//! canônica ou de valor, o round-trip deixa de ser byte a byte e ele falha. É
//! proposital que seja rígido — o arquivo é um contrato com o futuro.

use epomaker_backup::model::{LayerKind, ProtocolVariant};
use epomaker_backup::{decode, diff, encode, plan_restore, RestorePolicy, Slot};

const GOLDEN: &str = include_str!("data/golden-v1.epobackup");

#[test]
fn golden_round_trips_byte_for_byte() {
    let file = decode(GOLDEN).expect("fixture dourado deve ler");
    let re_encoded = encode(&file).expect("fixture dourado deve regravar");
    assert_eq!(
        re_encoded, GOLDEN,
        "regravar o fixture tem de devolver os mesmos bytes"
    );
}

#[test]
fn golden_is_framed_with_magic_version_and_hash() {
    let mut lines = GOLDEN.lines();
    assert_eq!(lines.next(), Some("EPOMAKER-BACKUP 1"));
    let last = GOLDEN.lines().last().unwrap_or_default();
    assert!(last.starts_with("SHA256 "), "rodapé: {last}");
    assert_eq!(last.len(), "SHA256 ".len() + 64);
    assert!(GOLDEN.ends_with('\n'));
}

#[test]
fn golden_carries_the_expected_identity_and_content() {
    let file = decode(GOLDEN).unwrap();

    assert_eq!(file.schema_version, 1);
    assert_eq!(file.captured_at, 1_730_000_000);
    assert_eq!(file.device.usb_id(), (0x3151, 0x5038));
    assert_eq!(file.device.model, "EPOMAKER HE108");
    assert_eq!(file.device.variant, ProtocolVariant::RoyuanYc500);
    assert_eq!(file.device.firmware.as_deref(), Some("v1.04"));
    assert_eq!(file.active_profile, 0);

    assert_eq!(file.profiles.len(), 2, "dois perfis no fixture");
    let base = &file
        .profile(0)
        .unwrap()
        .layer(LayerKind::Base)
        .unwrap()
        .slots;
    assert_eq!(base.len(), 128);
    assert_eq!(base[0], Slot::from_hid(0x29), "Esc no slot 0");
    assert_eq!(base[10].to_hex(), "0300E900", "consumer Volume+ no slot 10");
    assert_eq!(base[12].to_hex(), "09000000", "macro Repeat #0 no slot 12");
    assert_eq!(base[127].to_hex(), "0A010000", "tecla Fn no slot 127");
    assert_eq!(base[50], Slot::NONE);

    let fnn = &file.profile(0).unwrap().layer(LayerKind::Fn).unwrap().slots;
    assert_eq!(fnn[3], Slot::from_hid(0x50));

    assert_eq!(file.macros.len(), 1);
    assert_eq!(file.macros[0].index, 0);
    assert_eq!(
        file.macros[0].bytes().unwrap(),
        vec![0x01, 0x00, 0x04, 0x81, 0x04, 0x28, 0x05, 0x81, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00],
        "blob opaco da macro"
    );

    assert_eq!(file.lighting.len(), 2);
    let static_effect = file.lighting_state(0, 1).unwrap();
    assert_eq!(static_effect.mode, 1);
    assert_eq!(static_effect.brightness, 4);
    assert_eq!(static_effect.color, [0xFF, 0x00, 0x00]);
    assert!(file.lighting.iter().find(|e| e.effect == 1).unwrap().active);
    assert!(!file.lighting.iter().find(|e| e.effect == 2).unwrap().active);
}

#[test]
fn golden_declares_a_hash_for_every_section() {
    let file = decode(GOLDEN).unwrap();
    assert_eq!(file.integrity.algorithm, "sha256");
    for section in epomaker_backup::SECTIONS {
        let hash = file
            .integrity
            .get(section)
            .unwrap_or_else(|| panic!("seção {section} sem hash"));
        assert_eq!(hash.len(), 64, "seção {section}: {hash}");
        assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    file.verify_integrity().expect("hashes conferem");
}

#[test]
fn golden_diff_against_itself_is_empty() {
    let file = decode(GOLDEN).unwrap();
    assert!(diff(&file, &file).is_empty());
    assert_eq!(
        plan_restore(&file, &file, &RestorePolicy::strict()).unwrap(),
        Vec::new()
    );
}

#[test]
fn golden_slots_describe_by_the_declared_family() {
    let file = decode(GOLDEN).unwrap();
    let slot = file.slot(0, LayerKind::Base, 12).unwrap();
    assert_eq!(slot.describe(file.device.variant), "macro Repeat #0");
    let slot = file.slot(0, LayerKind::Base, 0).unwrap();
    assert_eq!(slot.describe(file.device.variant), "hid 0x29");
    let slot = file.slot(0, LayerKind::Base, 10).unwrap();
    assert_eq!(slot.describe(file.device.variant), "consumer 0x00E9");
}
