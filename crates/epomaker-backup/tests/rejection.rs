//! Caminhos de recusa. Todo arquivo que não é exatamente o que diz ser tem de
//! falhar com a causa certa — e nenhum deles pode virar "restauração parcial".

use epomaker_backup::model::{BackupFile, DeviceIdentity, LayerKind, ProtocolVariant};
use epomaker_backup::{
    container, decode, decode_bytes, encode, plan_restore, Error, RestorePolicy, Slot,
};

const GOLDEN: &str = include_str!("data/golden-v1.epobackup");

fn golden_body() -> &'static str {
    let start = GOLDEN.find('\n').unwrap() + 1;
    let end = GOLDEN.rfind("\nSHA256 ").unwrap();
    &GOLDEN[start..end]
}

/// Troca o primeiro `00000400` (slot A do perfil 0) por `00000500` (B).
fn tampered_body() -> String {
    let body = golden_body();
    assert!(body.contains("00000400"));
    body.replacen("00000400", "00000500", 1)
}

#[test]
fn empty_input_is_truncated() {
    assert!(matches!(
        decode(""),
        Err(Error::Truncated {
            stage: "cabeçalho",
            ..
        })
    ));
}

#[test]
fn header_without_body_is_truncated() {
    assert!(matches!(
        decode("EPOMAKER-BACKUP 1\n"),
        Err(Error::Truncated { .. })
    ));
}

#[test]
fn body_cut_in_half_is_truncated() {
    let cut = &GOLDEN[..GOLDEN.len() * 2 / 3];
    assert!(matches!(decode(cut), Err(Error::Truncated { .. })));
}

#[test]
fn trailer_cut_in_half_is_truncated() {
    let cut = &GOLDEN[..GOLDEN.len() - 20];
    match decode(cut) {
        Err(Error::Truncated { stage, .. }) => assert_eq!(stage, "rodapé"),
        other => panic!("esperava truncamento no rodapé, veio {other:?}"),
    }
}

#[test]
fn trailer_with_short_hash_is_truncated_not_corrupt() {
    let mut text = GOLDEN.to_string();
    let len = text.len();
    text.truncate(len - 30);
    text.push('\n');
    assert!(matches!(
        decode(&text),
        Err(Error::Truncated {
            stage: "rodapé",
            ..
        })
    ));
}

#[test]
fn a_non_backup_file_is_named_as_such() {
    assert!(matches!(decode("hello\nworld\n"), Err(Error::NotBackup)));
    assert!(matches!(
        decode(&GOLDEN.replacen("EPOMAKER-BACKUP", "EPOMAKER-CONFIG", 1)),
        Err(Error::NotBackup)
    ));
}

#[test]
fn one_changed_byte_breaks_the_file_hash() {
    let tampered = GOLDEN.replacen("00000400", "00000500", 1);
    match decode(&tampered) {
        Err(Error::FileHashMismatch { expected, found }) => {
            assert_ne!(expected, found);
            assert_eq!(expected.len(), 64);
        }
        other => panic!("esperava FileHashMismatch, veio {other:?}"),
    }
}

#[test]
fn a_reframed_body_with_stale_section_hash_is_rejected() {
    // Sem o hash por seção, este arquivo passaria: o hash global está correto
    // para o corpo novo. É exatamente o ataque que a integridade por seção pega.
    let text = container::frame(1, &tampered_body());
    match decode(&text) {
        Err(Error::SectionHashMismatch { section }) => assert_eq!(section, "keymap"),
        other => panic!("esperava SectionHashMismatch(keymap), veio {other:?}"),
    }
}

#[test]
fn a_newer_schema_is_refused_instead_of_guessed() {
    let text = GOLDEN.replacen("EPOMAKER-BACKUP 1", "EPOMAKER-BACKUP 7", 1);
    match decode(&text) {
        Err(Error::UnsupportedSchema { found, current }) => {
            assert_eq!((found, current), (7, 1));
        }
        other => panic!("esperava UnsupportedSchema, veio {other:?}"),
    }
}

#[test]
fn a_non_numeric_schema_is_corrupt() {
    let text = GOLDEN.replacen("EPOMAKER-BACKUP 1", "EPOMAKER-BACKUP um", 1);
    assert!(matches!(
        decode(&text),
        Err(Error::Corrupt {
            what: "cabeçalho",
            ..
        })
    ));
}

#[test]
fn unknown_fields_are_rejected() {
    let mut body: serde_json::Value = serde_json::from_str(golden_body()).unwrap();
    body["surprise"] = serde_json::json!(1);
    let text = container::frame(1, &serde_json::to_string(&body).unwrap());
    assert!(matches!(decode(&text), Err(Error::Json(_))));
}

#[test]
fn non_utf8_input_is_rejected() {
    let bytes = [0xFFu8, 0xFE, 0x00, 0x01];
    assert!(matches!(
        decode_bytes(&bytes),
        Err(Error::Corrupt {
            what: "codificação",
            ..
        })
    ));
}

#[test]
fn a_layer_must_have_exactly_128_slots() {
    let mut file = decode(GOLDEN).unwrap();
    file.profiles[0].layers[0].slots.truncate(3);
    match encode(&file) {
        Err(Error::SlotCount {
            profile,
            layer,
            found,
            expected,
        }) => {
            assert_eq!((profile, layer, found, expected), (0, "base", 3, 128));
        }
        other => panic!("esperava SlotCount, veio {other:?}"),
    }
}

#[test]
fn duplicate_profile_layer_macro_and_lighting_are_each_rejected() {
    let mut file = decode(GOLDEN).unwrap();
    let clone = file.profiles[0].clone();
    file.profiles.push(clone);
    assert!(matches!(encode(&file), Err(Error::DuplicateProfile(0))));

    let mut file = decode(GOLDEN).unwrap();
    let layer = file.profiles[0].layers[0].clone();
    file.profiles[0].layers.push(layer);
    assert!(matches!(
        encode(&file),
        Err(Error::DuplicateLayer {
            profile: 0,
            layer: "base"
        })
    ));

    let mut file = decode(GOLDEN).unwrap();
    let macro_slot = file.macros[0].clone();
    file.macros.push(macro_slot);
    assert!(matches!(encode(&file), Err(Error::DuplicateMacro(0))));

    let mut file = decode(GOLDEN).unwrap();
    let entry = file.lighting[0];
    file.lighting.push(entry);
    assert!(matches!(
        encode(&file),
        Err(Error::DuplicateLighting {
            profile: 0,
            effect: 1
        })
    ));
}

#[test]
fn two_active_effects_in_one_profile_are_rejected() {
    let mut file = decode(GOLDEN).unwrap();
    for entry in &mut file.lighting {
        entry.active = true;
    }
    assert!(matches!(
        encode(&file),
        Err(Error::Corrupt {
            what: "lighting",
            ..
        })
    ));
}

#[test]
fn a_macro_larger_than_a_slot_is_rejected() {
    let blob = vec![0u8; epomaker_backup::MACRO_MAX_BYTES + 1];
    assert!(matches!(
        epomaker_backup::MacroSlot::from_bytes(0, &blob),
        Err(Error::MacroTooLong {
            index: 0,
            len: 257,
            max: 256
        })
    ));
}

#[test]
fn active_profile_must_exist() {
    let mut file = decode(GOLDEN).unwrap();
    file.active_profile = 5;
    assert!(matches!(
        encode(&file),
        Err(Error::Corrupt {
            what: "active_profile",
            ..
        })
    ));
}

#[test]
fn a_slot_out_of_range_is_rejected_at_write_time() {
    let mut file = BackupFile::new(DeviceIdentity::new(
        0x3151,
        0x5038,
        "EPOMAKER HE108",
        ProtocolVariant::RoyuanYc500,
    ));
    assert!(matches!(
        file.set_slot(0, LayerKind::Base, 128, Slot::from_hid(0x04)),
        Err(Error::SlotOutOfRange { index: 128, .. })
    ));
    assert!(matches!(
        file.set_slot(8, LayerKind::Base, 0, Slot::from_hid(0x04)),
        Err(Error::ProfileOutOfRange(8))
    ));
}

#[test]
fn restoring_onto_another_model_is_refused_until_overridden() {
    let current = decode(GOLDEN).unwrap();
    let mut desired = decode(GOLDEN).unwrap();
    desired.device = DeviceIdentity::new(0x342d, 0x9999, "EPOMAKER Luma84", ProtocolVariant::Via);
    desired
        .set_slot(0, LayerKind::Base, 3, Slot::from_hid(0x06))
        .unwrap();

    match plan_restore(&current, &desired, &RestorePolicy::strict()) {
        Err(Error::IdentityMismatch { current, desired }) => {
            assert_eq!(current.usb_id(), (0x3151, 0x5038));
            assert_eq!(desired.usb_id(), (0x342d, 0x9999));
            let text = Error::IdentityMismatch { current, desired }.to_string();
            assert!(text.contains("EPOMAKER HE108"), "{text}");
            assert!(text.contains("EPOMAKER Luma84"), "{text}");
        }
        other => panic!("esperava IdentityMismatch, veio {other:?}"),
    }

    let ops = plan_restore(
        &current,
        &desired,
        &RestorePolicy::allowing_identity_mismatch(),
    )
    .expect("override explícito autoriza");
    assert!(ops
        .iter()
        .any(|op| matches!(op, epomaker_backup::Op::SetSlot { index: 3, .. })));
}

#[test]
fn a_lighting_entry_removed_from_the_backup_is_restored_as_removal() {
    let current = decode(GOLDEN).unwrap();
    let mut desired = decode(GOLDEN).unwrap();
    desired.lighting.retain(|entry| entry.effect == 1);
    let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
    assert!(ops.iter().any(|op| matches!(
        op,
        epomaker_backup::Op::RemoveLighting {
            profile: 0,
            effect: 2
        }
    )));
}
