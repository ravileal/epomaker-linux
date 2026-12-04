//! Estado local da máquina: tabela de recuo (P04), RT por dispositivo (P03),
//! preferências (P05), idioma (P07), marcador de idioma (P08) e autostart
//! (P12) — os cinco locais de persistência que o fornecedor guarda fora do
//! `.epbak`.

use std::fs;
use std::path::PathBuf;

use epomaker_backup::localstate::{
    GunTable, LanguagePref, LocalState, LocalStateError, Preferences, RtStab, LANGUAGE_CODES,
    MAX_GUN_BULLETS, MAX_RT_STAB_MS,
};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epbak-local-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_gun_table_needs_between_one_and_the_max_of_bullets() {
    let dir = scratch("gun");
    let state = LocalState::new(&dir);

    let empty = GunTable::new("tk68-he", 3);
    assert!(matches!(
        state.save_gun_table(&empty),
        Err(LocalStateError::EmptyGunTable)
    ));

    let one = GunTable::new("tk68-he", 3).with_bullets([7u16]);
    let path = state.save_gun_table(&one).unwrap();
    assert_eq!(
        path.file_name().unwrap().to_string_lossy(),
        "DeviceGun_tk68-he.json"
    );
    assert_eq!(state.load_gun_table("tk68-he").unwrap(), Some(one));

    let at_max = GunTable::new("tk68-he", 3).with_bullets((0..MAX_GUN_BULLETS).map(|n| n as u16));
    state.save_gun_table(&at_max).unwrap();

    let over = GunTable::new("tk68-he", 3).with_bullets((0..=MAX_GUN_BULLETS).map(|n| n as u16));
    assert!(matches!(
        state.save_gun_table(&over),
        Err(LocalStateError::TooManyBullets {
            bullets: 33,
            max: 32
        })
    ));

    // Um id com caminho não vira nome de arquivo.
    let escape = GunTable::new("../etc/passwd", 3).with_bullets([1u16]);
    assert!(matches!(
        state.save_gun_table(&escape),
        Err(LocalStateError::InvalidDeviceKey { .. })
    ));
    assert_eq!(state.load_gun_table("outro").unwrap(), None);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_rt_stab_is_two_files_per_device_with_a_125_ms_ceiling() {
    let dir = scratch("rt");
    let state = LocalState::new(&dir);
    assert_eq!(state.load_rt_stab("he108").unwrap(), None);

    let (value_path, open_path) = state.save_rt_stab("he108", RtStab::new(0)).unwrap();
    assert_eq!(fs::read_to_string(&value_path).unwrap(), "0");
    assert_eq!(fs::read_to_string(&open_path).unwrap(), "1");
    assert_eq!(state.load_rt_stab("he108").unwrap(), Some(RtStab::new(0)));

    let at_max = RtStab {
        value_ms: MAX_RT_STAB_MS,
        open: false,
    };
    state.save_rt_stab("he108", at_max).unwrap();
    assert_eq!(state.load_rt_stab("he108").unwrap(), Some(at_max));

    assert!(matches!(
        state.save_rt_stab("he108", RtStab::new(MAX_RT_STAB_MS + 1)),
        Err(LocalStateError::RtStabOutOfRange {
            value: 126,
            max: 125
        })
    ));
    // O valor recusado não sobrescreveu o anterior.
    assert_eq!(state.load_rt_stab("he108").unwrap(), Some(at_max));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_rt_stab_is_a_local_key_per_device_and_never_enters_the_backup() {
    let dir = scratch("device-config");
    let state = LocalState::new(&dir);

    let path = state.save_device_rt_stab("he108", RtStab::new(8)).unwrap();
    assert_eq!(
        path.file_name().unwrap().to_string_lossy(),
        "he108.json",
        "a chave local por device mora em devices/<id>.json"
    );
    assert_eq!(
        state.load_device_rt_stab("he108").unwrap(),
        Some(RtStab::new(8))
    );
    assert_eq!(
        state.load_device_rt_stab("he65").unwrap(),
        None,
        "o RT de um device não vaza para outro"
    );

    // A tabela de recuo convive no mesmo arquivo e a regravação preserva o RT.
    let table = GunTable::new("he108", 3).with_bullets([5u16, 6]);
    let mut config = state.load_device_config("he108").unwrap().unwrap();
    config.gun_table = Some(table.clone());
    state.save_device_config(&config).unwrap();
    let back = state.load_device_config("he108").unwrap().unwrap();
    assert_eq!(back.rt_stab, Some(RtStab::new(8)));
    assert_eq!(back.gun_table, Some(table));

    // Faixa do RT validada antes do I/O, como nos outros caminhos.
    assert!(matches!(
        state.save_device_rt_stab("he108", RtStab::new(MAX_RT_STAB_MS + 1)),
        Err(LocalStateError::RtStabOutOfRange {
            value: 126,
            max: 125
        })
    ));
    assert_eq!(
        state.load_device_rt_stab("he108").unwrap(),
        Some(RtStab::new(8)),
        "o valor recusado não sobrescreveu o anterior"
    );

    // O backup é retrato da placa: nenhuma chave de RT/estabilização entra nele.
    let file = epomaker_backup::BackupFile::new(epomaker_backup::DeviceIdentity::new(
        0x3151,
        0x5038,
        "EPOMAKER HE108",
        epomaker_backup::ProtocolVariant::RoyuanYc500,
    ));
    let text = epomaker_backup::encode(&file).unwrap();
    assert!(!text.contains("rt_stab"));
    assert!(!text.to_ascii_lowercase().contains("rtstab"));

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn preferences_are_typed_and_unknown_keys_survive_a_rewrite() {
    let dir = scratch("prefs");
    let state = LocalState::new(&dir);
    let mut preferences = Preferences {
        language: Some("pt".to_string()),
        auto_language: false,
        hide_cursor_when_typing: true,
        background_color: Some("#101010".to_string()),
        background_blur: 12,
        mouse_standby_s: 300,
        mouse_bt_standby_s: 120,
        mouse_24g_standby_s: 60,
        ..Preferences::default()
    };
    preferences
        .extra
        .insert("DISABLE_COMPATIBILITY_PROMPT".to_string(), true.into());
    state.save_preferences(&preferences).unwrap();
    let back = state.load_preferences().unwrap();
    assert_eq!(back, preferences);
    assert_eq!(
        back.extra.get("DISABLE_COMPATIBILITY_PROMPT"),
        Some(&serde_json::json!(true)),
        "chave futura do fornecedor preservada"
    );
    // A gravação é atômica: o temporário não fica para trás.
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_language_file_is_the_vendor_one_with_a_closed_code_list() {
    let dir = scratch("language");
    let state = LocalState::new(&dir);
    assert_eq!(state.load_language().unwrap(), None);
    assert_eq!(LANGUAGE_CODES.len(), 15);

    let good = LanguagePref {
        language_code: "pt".to_string(),
        updated_at: "2026-12-03T12:00:00Z".to_string(),
    };
    let path = state.save_language(&good).unwrap();
    assert_eq!(
        path.file_name().unwrap().to_string_lossy(),
        "main-language.json"
    );
    assert_eq!(state.load_language().unwrap(), Some(good));

    let bad = LanguagePref {
        language_code: "xx".to_string(),
        updated_at: "2026-12-03T12:00:00Z".to_string(),
    };
    assert!(matches!(
        state.save_language(&bad),
        Err(LocalStateError::UnknownLanguage { .. })
    ));

    let unset = LanguagePref {
        language_code: "auto".to_string(),
        updated_at: "  ".to_string(),
    };
    assert!(matches!(
        state.save_language(&unset),
        Err(LocalStateError::MissingTimestamp)
    ));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_click_language_marker_is_a_zero_byte_file_created_once() {
    let dir = scratch("click");
    let state = LocalState::new(&dir);
    assert!(!state.language_was_chosen());
    let marker = state.mark_language_chosen().unwrap();
    assert_eq!(fs::metadata(&marker).unwrap().len(), 0);
    assert!(state.language_was_chosen());
    // Segunda chamada: idempotente, e o conteúdo (vazio) não muda.
    assert_eq!(state.mark_language_chosen().unwrap(), marker);
    assert_eq!(fs::metadata(&marker).unwrap().len(), 0);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn autostart_is_an_xdg_entry_that_toggles_cleanly() {
    let dir = scratch("autostart");
    let state = LocalState::new(&dir);
    assert!(!state.autostart_enabled());

    let path = state
        .set_autostart(true, "/usr/bin/epomaker-gui")
        .unwrap()
        .expect("entrada criada");
    assert_eq!(path, state.autostart_path());
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("[Desktop Entry]\n"));
    assert!(text.contains("Exec=/usr/bin/epomaker-gui\n"), "{text}");
    assert!(text.contains("X-GNOME-Autostart-enabled=true"));
    assert!(state.autostart_enabled());

    // Desligar remove o arquivo; desligar de novo não é erro.
    assert_eq!(state.set_autostart(false, "ignorado").unwrap(), None);
    assert!(!state.autostart_enabled());
    assert_eq!(state.set_autostart(false, "ignorado").unwrap(), None);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_exec_path_with_spaces_is_quoted_and_one_with_newlines_is_refused() {
    let dir = scratch("exec");
    let state = LocalState::new(&dir);
    let path = state
        .set_autostart(true, "/home/ravi/My Apps/epomaker gui")
        .unwrap()
        .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("Exec=\"/home/ravi/My Apps/epomaker gui\""),
        "{text}"
    );
    assert!(matches!(
        state.set_autostart(true, "/bin/epomaker\nHidden=true"),
        Err(LocalStateError::AutostartExec { .. })
    ));
    assert!(matches!(
        state.set_autostart(true, "  "),
        Err(LocalStateError::AutostartExec { .. })
    ));
    fs::remove_dir_all(&dir).unwrap();
}
