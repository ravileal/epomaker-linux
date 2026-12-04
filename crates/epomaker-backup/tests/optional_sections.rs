//! Compatibilidade do contêiner com as seções opcionais: arquivo antigo abre,
//! seção nova faz round-trip, seção corrompida é recusada e preserve-and-skip é
//! uma política explícita ao lado do validate estrito.
//!
//! O fixture `tests/data/golden-v1.epobackup` é o arquivo da geração anterior:
//! quatro hashes de seção, nenhum campo `magnetic`/`macro_names`/`screen`. Ele
//! não pode deixar de abrir nem de regravar byte a byte.

use epomaker_backup::model::{
    LayerKind, MacroName, MacroSlot, MagneticKey, MagneticProfile, MagneticSettings,
    ProtocolVariant, ScreenArtifacts, ScreenAsset, ScreenTree, ValidationPolicy,
};
use epomaker_backup::{
    container, decode, decode_with_report, encode, BackupFile, DeviceIdentity, Error,
    OPTIONAL_SECTIONS, SCHEMA_VERSION,
};

const GOLDEN: &str = include_str!("data/golden-v1.epobackup");

fn body_of(text: &str) -> &str {
    let start = text.find('\n').expect("cabeçalho") + 1;
    let end = text.rfind("\nSHA256 ").expect("rodapé");
    &text[start..end]
}

fn reframe(body: &serde_json::Value) -> String {
    container::frame(SCHEMA_VERSION, &serde_json::to_string(body).unwrap())
}

fn file_with_optional_sections() -> BackupFile {
    let mut file = decode(GOLDEN).expect("fixture dourado");
    file.macros
        .push(MacroSlot::from_bytes(3, &[1, 0, 4, 129, 4, 40, 0, 0]).unwrap());
    file.macro_names = Some(vec![
        MacroName::new("rápido", 0),
        MacroName::new("burst", 3),
    ]);

    let mut key = MagneticKey::new(3);
    key.travel = Some(2.0);
    key.rt_press = Some(0.2);
    key.rt_lift = Some(0.15);
    key.dead_zone = Some(0.3);
    file.magnetic = Some(MagneticSettings {
        precision_mm: 0.005,
        profiles: vec![MagneticProfile {
            profile: 0,
            keys: vec![key],
        }],
    });

    file.screen = Some(ScreenArtifacts {
        trees: vec![
            ScreenTree {
                tree: "screen_image_buffer".to_string(),
                assets: vec![ScreenAsset::new("ab".repeat(32), 12).with_name("arte1")],
            },
            ScreenTree {
                tree: "db_img_share".to_string(),
                assets: vec![ScreenAsset::new("cd".repeat(32), 340)],
            },
        ],
    });
    file
}

#[test]
fn an_old_file_still_opens_and_reports_the_absent_optional_sections() {
    let (file, report) = decode_with_report(GOLDEN).expect("arquivo antigo abre");
    assert_eq!(report.schema, 1);
    assert_eq!(report.migrated_from, None);
    assert_eq!(
        report.absent_optional_sections,
        OPTIONAL_SECTIONS.to_vec(),
        "o diagnóstico nomeia as três seções que a geração não gravava"
    );
    assert!(report.is_legacy_generation());
    assert_eq!(
        encode(&file).unwrap(),
        GOLDEN,
        "regravar o arquivo antigo devolve os mesmos bytes: nenhum hash novo entra"
    );
}

#[test]
fn the_committed_capture_on_disk_still_opens() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../epomaker-accept.backup.epbak"
    );
    let text = std::fs::read_to_string(path).expect("captura comitada no repo");
    let file = decode(&text).expect("a captura real anterior às seções abre");
    file.verify_integrity().expect("hashes das 4 seções conferem");
    assert_eq!(file.missing_optional_sections().len(), 3);
}

#[test]
fn the_optional_sections_round_trip_with_their_hashes() {
    let file = file_with_optional_sections();
    let text = encode(&file).expect("arquivo novo sela");
    let back = decode(&text).expect("arquivo novo relê");

    for section in OPTIONAL_SECTIONS {
        assert!(
            back.integrity.get(section).is_some(),
            "seção {section} presente mas sem hash"
        );
        assert!(
            text.contains(&format!("\"{section}\":")),
            "seção {section} ausente do corpo"
        );
    }

    assert!(back.same_content(&file));
    assert_eq!(back.macro_slot_by_name("rápido"), Some(0));
    assert_eq!(back.macro_name_for(3), Some("burst"));
    assert_eq!(back.magnetic_key(0, 3).unwrap().travel, Some(2.0));
    assert_eq!(back.magnetic_key(0, 3).unwrap().rt_lift, Some(0.15));
    assert!(back
        .screen_asset("screen_image_buffer", &"ab".repeat(32))
        .is_some());
    assert!(back.screen_asset("db_img_share", &"cd".repeat(32)).is_some());
    assert_eq!(
        encode(&back).unwrap(),
        text,
        "round-trip é estável byte a byte"
    );
}

#[test]
fn a_corrupted_optional_section_is_refused_by_its_hash() {
    let text = encode(&file_with_optional_sections()).unwrap();
    let mut body: serde_json::Value = serde_json::from_str(body_of(&text)).unwrap();
    body["magnetic"]["precision_mm"] = serde_json::json!(0.01);
    let tampered = reframe(&body);
    match decode(&tampered) {
        Err(Error::SectionHashMismatch { section }) => assert_eq!(section, "magnetic"),
        other => panic!("esperava SectionHashMismatch(magnetic), veio {other:?}"),
    }
}

#[test]
fn a_section_present_without_a_hash_or_hash_without_a_section_is_refused() {
    let text = encode(&file_with_optional_sections()).unwrap();

    let mut body: serde_json::Value = serde_json::from_str(body_of(&text)).unwrap();
    body["integrity"]["sections"]
        .as_object_mut()
        .unwrap()
        .remove("magnetic");
    match decode(&reframe(&body)) {
        Err(Error::Corrupt { what, detail }) => {
            assert_eq!(what, "integrity.sections");
            assert!(detail.contains("sem hash"), "{detail}");
        }
        other => panic!("esperava Corrupt(seção sem hash), veio {other:?}"),
    }

    let mut body: serde_json::Value = serde_json::from_str(body_of(GOLDEN)).unwrap();
    body["integrity"]["sections"]["magnetic"] = serde_json::json!("0".repeat(64));
    match decode(&reframe(&body)) {
        Err(Error::Corrupt { what, detail }) => {
            assert_eq!(what, "integrity.sections");
            assert!(detail.contains("sem dado"), "{detail}");
        }
        other => panic!("esperava Corrupt(hash sem seção), veio {other:?}"),
    }
}

#[test]
fn a_hash_for_an_unknown_section_is_refused() {
    let mut body: serde_json::Value = serde_json::from_str(body_of(GOLDEN)).unwrap();
    body["integrity"]["sections"]["ghost"] = serde_json::json!("0".repeat(64));
    match decode(&reframe(&body)) {
        Err(Error::Corrupt { what, detail }) => {
            assert_eq!(what, "integrity.sections");
            assert!(detail.contains("ghost"), "{detail}");
        }
        other => panic!("esperava Corrupt(seção desconhecida), veio {other:?}"),
    }
}

#[test]
fn preserve_and_skip_reports_and_prunes_while_strict_still_refuses() {
    let mut dirty = decode(GOLDEN).unwrap();
    let duplicate_profile = dirty.profiles[0].clone();
    dirty.profiles.push(duplicate_profile);
    let duplicate_macro = dirty.macros[0].clone();
    dirty.macros.push(duplicate_macro);

    // O caminho de gravação continua estrito: nada de segundo caminho silencioso.
    assert!(matches!(encode(&dirty), Err(Error::DuplicateProfile(0))));
    assert!(matches!(
        dirty.validate_with(ValidationPolicy::Strict),
        Err(Error::DuplicateProfile(0))
    ));

    let report = dirty
        .validate_with(ValidationPolicy::PreserveAndSkip)
        .expect("a política explícita aceita o depurado");
    assert_eq!(report.policy, ValidationPolicy::PreserveAndSkip);
    assert!(!report.is_clean());
    assert!(report.skipped.iter().any(|issue| issue.what == "profile"));
    assert!(report.skipped.iter().any(|issue| issue.what == "macros"));

    let (clean, report) = dirty.sanitized().unwrap();
    assert!(clean.validate().is_ok(), "o resultado passa no validate estrito");
    assert_eq!(clean.profiles.len(), 2, "a cópia repetida saiu");
    assert_eq!(clean.macros.len(), 1, "a macro repetida saiu");
    assert_eq!(clean.active_profile, dirty.active_profile);
    assert!(!report.skipped.is_empty());
    assert!(encode(&clean).is_ok());
}

#[test]
fn preserve_and_skip_drops_a_bad_layer_and_keeps_the_rest_of_the_profile() {
    let mut dirty = decode(GOLDEN).unwrap();
    dirty.profiles[1].layers[0].slots.truncate(7);
    assert!(matches!(
        encode(&dirty),
        Err(Error::SlotCount {
            profile: 1,
            layer: "base",
            found: 7,
            expected: 128
        })
    ));
    let (clean, report) = dirty.sanitized().unwrap();
    assert!(report.skipped.iter().any(|issue| issue.what == "layer"));
    assert!(clean.validate().is_ok());
    assert_eq!(clean.profiles[1].layers.len(), 1, "só a camada torta saiu");
    assert_eq!(clean.profiles[1].layers[0].kind, LayerKind::Fn);
}

#[test]
fn naming_a_macro_builds_the_name_to_slot_index() {
    let mut file = decode(GOLDEN).unwrap();
    file.macros
        .push(MacroSlot::from_bytes(2, &[1, 2]).unwrap());
    file.name_macro("rápido", 0).unwrap();
    file.name_macro("burst", 2).unwrap();
    assert_eq!(file.macro_slot_by_name("rápido"), Some(0));
    assert_eq!(file.macro_slot_by_name("burst"), Some(2));
    assert_eq!(file.macro_name_for(2), Some("burst"));

    // Renomear o slot troca o rótulo; o nome antigo deixa de existir.
    file.name_macro("rápido!", 0).unwrap();
    assert_eq!(file.macro_slot_by_name("rápido"), None);
    assert_eq!(file.macro_slot_by_name("rápido!"), Some(0));

    // Slot sem macro é recusado antes de gravar.
    assert!(file.name_macro("fantasma", 7).is_err());

    let text = encode(&file).unwrap();
    let back = decode(&text).unwrap();
    assert_eq!(back.macro_slot_by_name("rápido!"), Some(0));
    assert_eq!(back.integrity.get("macro_names").map(str::len), Some(64));
}

#[test]
fn an_old_file_without_the_sections_is_not_corrupt() {
    let file = decode(GOLDEN).unwrap();
    assert_eq!(file.magnetic, None);
    assert_eq!(file.macro_names, None);
    assert_eq!(file.screen, None);
    // O backup novo (vazio) também pode não ter nenhuma seção opcional.
    let empty = BackupFile::new(DeviceIdentity::new(
        0x3151,
        0x5038,
        "EPOMAKER HE108",
        ProtocolVariant::RoyuanYc500,
    ));
    let text = encode(&empty).unwrap();
    assert!(!text.contains("\"magnetic\""));
    assert!(!text.contains("\"macro_names\""));
    assert!(!text.contains("\"screen\""));
    let back = decode(&text).unwrap();
    assert_eq!(back.missing_optional_sections(), OPTIONAL_SECTIONS.to_vec());
}
