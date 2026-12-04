//! Migração v0 → v1 e a regra de "nunca para trás".
//!
//! O fixture `tests/data/legacy-v0.epobackup` é um arquivo da geração anterior
//! montado pelo `examples/make_legacy_fixture.rs`: um perfil, slots em u32
//! little-endian, macros como arrays de bytes, uma única iluminação, nenhum
//! hash.

use epomaker_backup::model::{LayerKind, ProtocolVariant};
use epomaker_backup::{
    container, decode, encode, migrate_to, plan_restore, Error, RestorePolicy, Slot,
};

const LEGACY: &str = include_str!("data/legacy-v0.epobackup");
const GOLDEN: &str = include_str!("data/golden-v1.epobackup");

fn body_of(text: &str) -> &str {
    let start = text.find('\n').expect("cabeçalho") + 1;
    let end = text.rfind("\nSHA256 ").expect("rodapé");
    &text[start..end]
}

#[test]
fn legacy_file_migrates_to_a_sealed_v1() {
    let file = decode(LEGACY).expect("v0 deve migrar");
    assert_eq!(file.schema_version, 1);
    assert_eq!(file.captured_at, 1_690_000_000, "timestamp é preservado");
    assert_eq!(file.device.usb_id(), (0x3151, 0x5038));
    assert_eq!(file.device.variant, ProtocolVariant::RoyuanYc500);
    assert_eq!(file.device.firmware, None, "v0 não guardava firmware");
    assert_eq!(file.active_profile, 0, "perfil único vira o ativo");
    file.verify_integrity().expect("migração sela os hashes");
}

#[test]
fn legacy_slots_keep_the_same_four_bytes() {
    let file = decode(LEGACY).unwrap();
    let base = &file
        .profile(0)
        .unwrap()
        .layer(LayerKind::Base)
        .unwrap()
        .slots;
    assert_eq!(base[0], Slot::from_hid(0x29));
    assert_eq!(base[3], Slot::from_hid(0x04));
    assert_eq!(base[12].to_hex(), "09000000");
    assert_eq!(base[127].to_hex(), "0A010000");
    let fnn = &file.profile(0).unwrap().layer(LayerKind::Fn).unwrap().slots;
    assert_eq!(fnn[3], Slot::from_hid(0x50));
    assert_eq!(fnn[4], Slot::from_hid(0x51));
}

#[test]
fn legacy_macros_and_lighting_are_rebuilt_with_indexes() {
    let file = decode(LEGACY).unwrap();
    assert_eq!(file.macros.len(), 1);
    assert_eq!(file.macros[0].index, 0, "índice é a posição no array v0");
    assert_eq!(
        file.macros[0].bytes().unwrap(),
        vec![1, 0, 4, 129, 4, 0, 40, 0, 0],
        "press(0x04) seguido do release da mesma tecla"
    );

    let entry = file.lighting.first().expect("iluminação migrada");
    assert_eq!(entry.profile, 0);
    assert_eq!(entry.effect, entry.state.mode, "effect = mode na v0");
    assert!(entry.active, "o efeito único era o aceso");
    assert_eq!(entry.state.brightness, 4);
    assert_eq!(entry.state.flags, 7);
    assert_eq!(entry.state.color, [255, 0, 0]);
}

#[test]
fn migration_report_lists_the_five_transformations() {
    let (file, report) = epomaker_backup::migrate::decode_v0(body_of(LEGACY)).unwrap();
    assert_eq!(report.from, 0);
    assert_eq!(report.to, 1);
    assert_eq!(report.notes.len(), 5);
    assert!(report.changed());
    assert_eq!(file.schema_version, 1);
    let text = encode(&file).unwrap();
    let again = decode(&text).unwrap();
    assert!(again.same_content(&file));
    assert!(plan_restore(&again, &file, &RestorePolicy::strict())
        .unwrap()
        .is_empty());
}

#[test]
fn migrated_file_is_stable_when_rewritten() {
    let file = decode(LEGACY).unwrap();
    let once = encode(&file).unwrap();
    let twice = encode(&decode(&once).unwrap()).unwrap();
    assert_eq!(once, twice);
    assert!(once.starts_with("EPOMAKER-BACKUP 1\n"));
}

#[test]
fn downgrade_is_refused() {
    let mut file = decode(LEGACY).unwrap();
    assert!(matches!(
        migrate_to(&mut file, 0),
        Err(Error::DowngradeUnsupported { from: 1, to: 0 })
    ));
    assert_eq!(
        migrate_to(&mut file, 1).unwrap().notes,
        Vec::<&'static str>::new()
    );
    assert!(matches!(
        migrate_to(&mut file, 2),
        Err(Error::UnsupportedSchema {
            found: 2,
            current: 1
        })
    ));
}

#[test]
fn header_and_body_version_must_agree() {
    // Corpo v1 dizendo "0" sob um cabeçalho que diz "1": não é migração, é
    // incoerência — migrar aqui gravaria um arquivo híbrido.
    let mut body: serde_json::Value = serde_json::from_str(body_of(GOLDEN)).unwrap();
    body["schema_version"] = serde_json::json!(0);
    let text = container::frame(1, &serde_json::to_string(&body).unwrap());
    assert!(matches!(
        decode(&text),
        Err(Error::Corrupt {
            what: "schema_version",
            ..
        })
    ));
}

#[test]
fn v0_body_that_claims_to_be_v1_is_corrupt() {
    let mut body: serde_json::Value = serde_json::from_str(body_of(LEGACY)).unwrap();
    body["schema_version"] = serde_json::json!(1);
    let text = container::frame(0, &serde_json::to_string(&body).unwrap());
    assert!(matches!(
        decode(&text),
        Err(Error::Corrupt {
            what: "schema_version",
            ..
        })
    ));
}
