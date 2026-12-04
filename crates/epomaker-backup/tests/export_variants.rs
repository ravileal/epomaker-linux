//! Exportação do container: perfil único, backup inteiro e só macros.
//!
//! O que os testes travam: o recorte fica gravado no arquivo, o hash é
//! recalculado sobre o recorte (não copiado), a gravação é create-only, e um
//! recorte não é aceito como fonte de restauração.

use epomaker_backup::model::{
    ExportScope, LayerKind, MagneticKey, MagneticProfile, MagneticSettings, ScreenArtifacts,
    ScreenTree,
};
use epomaker_backup::{
    decode, encode, export_all, export_macros, export_profile, plan_restore, write_export, Error,
    LightingState, ProtocolVariant, RestorePolicy, Slot,
};
use epomaker_backup::{BackupFile, DeviceIdentity, LightingEntry, MacroSlot};

fn board() -> BackupFile {
    let mut file = BackupFile::new(DeviceIdentity::new(
        0x3151,
        0x5038,
        "EPOMAKER HE108",
        ProtocolVariant::RoyuanYc500,
    ))
    .with_timestamp(1_700_000_000);
    file.set_slot(0, LayerKind::Base, 0, Slot::from_hid(0x04))
        .unwrap();
    file.set_slot(0, LayerKind::Base, 1, Slot::from_hid(0x05))
        .unwrap();
    file.set_slot(1, LayerKind::Base, 0, Slot::from_hid(0x29))
        .unwrap();
    file.macros
        .push(MacroSlot::from_bytes(0, &[0x01, 0x00, 0x04, 0x81, 0x04, 0x28, 0x00, 0x00]).unwrap());
    file.macros
        .push(MacroSlot::from_bytes(1, &[0x02, 0x00, 0x05, 0x81, 0x05, 0x28, 0x00, 0x00]).unwrap());
    file.lighting
        .push(LightingEntry::new(0, 1, LightingState::new(1, 2, 4, [0xFF, 0x00, 0x00])).active());
    file.lighting.push(LightingEntry::new(
        1,
        2,
        LightingState::new(2, 1, 3, [0x00, 0xFF, 0x00]),
    ));
    file
}

#[test]
fn the_full_export_carries_no_scope_field() {
    let text = export_all(&board()).unwrap();
    assert_eq!(
        text,
        encode(&board()).unwrap(),
        "backup inteiro é o container puro"
    );
    assert!(
        !text.contains("\"scope\""),
        "campo omitido no backup inteiro"
    );
    assert_eq!(decode(&text).unwrap().scope, ExportScope::Full);
}

#[test]
fn a_single_profile_export_round_trips_with_its_scope_and_hash() {
    let text = export_profile(&board(), 1).unwrap();
    assert!(text.contains("\"scope\": {"), "recorte gravado no arquivo");

    let back = decode(&text).expect("recorte também é selado");
    assert_eq!(back.scope, ExportScope::Profile(1));
    assert_eq!(back.profiles.len(), 1);
    assert_eq!(back.profiles[0].index, 1);
    assert_eq!(back.active_profile, 1);
    assert_eq!(back.slot(1, LayerKind::Base, 0), Some(Slot::from_hid(0x29)));
    assert_eq!(back.slot(0, LayerKind::Base, 0), None, "perfil 0 não veio");
    assert!(back.macros.is_empty(), "macros são globais, ficam fora");
    assert_eq!(back.lighting.len(), 1);
    assert_eq!(back.lighting[0].profile, 1);
    back.verify_integrity().unwrap();

    // Reexportar o que foi lido devolve os mesmos bytes: o hash acompanha.
    assert_eq!(encode(&back).unwrap(), text);
}

#[test]
fn a_macros_export_round_trips_without_keymap() {
    let text = export_macros(&board()).unwrap();
    let back = decode(&text).expect("recorte de macros é selado");
    assert_eq!(back.scope, ExportScope::MacrosOnly);
    assert!(back.profiles.is_empty());
    assert!(back.lighting.is_empty());
    assert_eq!(back.macros.len(), 2);
    assert_eq!(
        back.macros[1].bytes().unwrap(),
        vec![0x02, 0x00, 0x05, 0x81, 0x05, 0x28, 0x00, 0x00]
    );
    back.verify_integrity().unwrap();
    assert_eq!(encode(&back).unwrap(), text);
}

#[test]
fn a_tampered_crop_breaks_the_hash() {
    let text = export_profile(&board(), 0).unwrap();
    let tampered = text.replace("\"profile\": 0", "\"profile\": 1");
    assert!(matches!(
        decode(&tampered),
        Err(Error::FileHashMismatch { .. })
    ));
}

#[test]
fn a_profile_that_does_not_exist_is_refused() {
    assert!(matches!(
        export_profile(&board(), 3),
        Err(Error::ProfileMissing(3))
    ));
}

#[test]
fn a_partial_export_is_not_a_restore_source() {
    let full = decode(&export_all(&board()).unwrap()).unwrap();
    for text in [
        export_profile(&board(), 0).unwrap(),
        export_macros(&board()).unwrap(),
    ] {
        let partial = decode(&text).unwrap();
        assert!(matches!(
            plan_restore(&full, &partial, &RestorePolicy::strict()),
            Err(Error::PartialExport { .. })
        ));
    }
}

#[test]
fn exports_carry_only_the_optional_sections_that_belong_to_the_cut() {
    let mut file = board();
    file.name_macro("rápido", 0).unwrap();
    let mut key0 = MagneticKey::new(0);
    key0.travel = Some(2.0);
    let mut key1 = MagneticKey::new(0);
    key1.travel = Some(1.5);
    file.magnetic = Some(MagneticSettings {
        precision_mm: 0.01,
        profiles: vec![
            MagneticProfile {
                profile: 0,
                keys: vec![key0],
            },
            MagneticProfile {
                profile: 1,
                keys: vec![key1],
            },
        ],
    });
    file.screen = Some(ScreenArtifacts {
        trees: vec![ScreenTree::new("screen_image_buffer")],
    });

    let full = decode(&export_all(&file).unwrap()).unwrap();
    assert!(full.magnetic.is_some() && full.screen.is_some());
    assert!(full.macro_names.is_some());

    // Recorte de macros leva o índice nome→slot junto e nada de tela/磁轴.
    let macros = decode(&export_macros(&file).unwrap()).unwrap();
    assert_eq!(macros.macro_slot_by_name("rápido"), Some(0));
    assert!(macros.magnetic.is_none());
    assert!(macros.screen.is_none());

    // Recorte de um perfil leva só o ajuste magnético daquele perfil.
    let profile = decode(&export_profile(&file, 1).unwrap()).unwrap();
    assert_eq!(
        profile
            .magnetic
            .as_ref()
            .unwrap()
            .profiles
            .iter()
            .map(|entry| entry.profile)
            .collect::<Vec<_>>(),
        vec![1]
    );
    assert!(profile.macros.is_empty());
    assert!(profile.macro_names.is_none());
    assert!(profile.screen.is_none());
}

#[test]
fn writing_is_create_only_and_leaves_the_first_file_intact() {
    let dir = std::env::temp_dir().join(format!("epbak-variants-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let path = dir.join("board.epbak");
    write_export(&path, &board(), ExportScope::Full).unwrap();
    let first = std::fs::read_to_string(&path).unwrap();

    for scope in [
        ExportScope::Full,
        ExportScope::MacrosOnly,
        ExportScope::Profile(0),
    ] {
        assert!(
            matches!(
                write_export(&path, &board(), scope),
                Err(Error::AlreadyExists { .. })
            ),
            "segunda gravação com {scope:?} tinha de falhar"
        );
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), first);

    // Caminho novo, recorte novo: grava e lê.
    let macros_path = dir.join("board-macros.epbak");
    write_export(&macros_path, &board(), ExportScope::MacrosOnly).unwrap();
    assert_eq!(
        decode(&std::fs::read_to_string(&macros_path).unwrap())
            .unwrap()
            .scope,
        ExportScope::MacrosOnly
    );

    std::fs::remove_dir_all(&dir).unwrap();
}
