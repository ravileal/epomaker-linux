//! Prova das invariantes do orquestrador, sem hardware.
//!
//! Cada teste corresponde a uma linha do contrato em `README.md`:
//! 1. apply sem backup em disco é recusado;
//! 2. escrita perdida/corrompida é detectada na leitura de volta e restaurada;
//! 3. variante errada (opcode de yc500 num gen2) é recusada antes de qualquer
//!    byte;
//! 4. depois de uma falha, o estado é byte a byte o do backup;
//! 5. restore é idempotente.

use std::path::PathBuf;

use epomaker_ops::{
    apply, restore, Backup, BoardProfile, Fault, Keyboard, OpError, Page, Plan, SimulatedKeyboard,
    Slot, Touched,
};
use royuan_codec::keymap::SLOTS_PER_LAYER;
use royuan_codec::{Family, KeySlot, LayerKind, LedFlags, LedParam, Rgb, Speed};

// --------------------------------------------------------------------- apoio

fn tmp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epomaker-ops-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("tmp");
    dir
}

fn lighting() -> LedParam {
    LedParam::new(
        2,
        Speed::from_host(1).unwrap(),
        200,
        3,
        LedFlags::Fixed,
        Rgb::new(0x20, 0x40, 0x80),
    )
}

/// Um teclado determinístico: 8 perfis, 2 camadas, slots 0..125 preenchidos.
fn board(family: Family) -> SimulatedKeyboard {
    let mut keyboard = SimulatedKeyboard::new(family);
    for profile in 0..8u8 {
        for layer in [LayerKind::Base, LayerKind::Fn] {
            for slot in 0..126u8 {
                let usage = 0x04u8.wrapping_add(slot).wrapping_add(profile);
                let value = match layer {
                    LayerKind::Base => KeySlot::Hid { usage },
                    LayerKind::Fn => KeySlot::Consumer {
                        usage: 0x00E9u16 + slot as u16,
                    },
                };
                keyboard.set_slot(Slot::new(layer, profile, slot), value);
            }
        }
    }
    keyboard.set_lighting(lighting());
    keyboard
}

fn plan_one() -> Plan {
    Plan::new().and_slot(Slot::new(LayerKind::Base, 0, 12), KeySlot::Hid { usage: 0x66 })
}

fn plan_many() -> Plan {
    Plan::new()
        .and_slot(Slot::new(LayerKind::Base, 0, 12), KeySlot::Hid { usage: 0x66 })
        .and_slot(Slot::new(LayerKind::Base, 0, 13), KeySlot::Hid { usage: 0x67 })
        // slot 100 cai na página 7: duas páginas tocadas
        .and_slot(Slot::new(LayerKind::Fn, 3, 100), KeySlot::Macro {
            mode: royuan_codec::MacroMode::Hold,
            index: 4,
        })
}

fn image(keyboard: &mut SimulatedKeyboard) -> Vec<u8> {
    keyboard.image().expect("leitura completa")
}

// --------------------------------------------------------- 1. backup obrigatório

#[test]
fn apply_sem_backup_em_disco_e_recusado() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "sem disco").unwrap();
    let path = tmp_dir("sem-backup").join("backup.json");
    let _ = std::fs::remove_file(&path);

    let err = apply(&mut keyboard, &profile, &plan_one(), &backup, &path).unwrap_err();
    assert!(
        matches!(err, OpError::BackupMissing { .. }),
        "esperava BackupMissing, veio {err:?}"
    );
    assert_eq!(keyboard.writes(), 0, "nada pode chegar ao fio");
}

#[test]
fn apply_com_backup_adulterado_e_recusado() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "ok").unwrap();
    let path = tmp_dir("adulterado").join("backup.json");
    backup.save(&path).unwrap();

    // outro backup, de um estado diferente, gravado no mesmo caminho
    let mut other = board(Family::Yc500);
    other.set_slot(Slot::new(LayerKind::Base, 0, 1), KeySlot::Hid { usage: 0x77 });
    let other_backup = Backup::capture(&mut other, &profile, "outro").unwrap();
    other_backup.save(&path).unwrap();

    let err = apply(&mut keyboard, &profile, &plan_one(), &backup, &path).unwrap_err();
    assert!(
        matches!(err, OpError::BackupDiffers { .. }),
        "esperava BackupDiffers, veio {err:?}"
    );
    assert_eq!(keyboard.writes(), 0);
}

#[test]
fn captura_recusa_leitura_curta() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    keyboard.inject(Fault::ShortPage);

    let err = Backup::capture(&mut keyboard, &profile, "curto").unwrap_err();
    match &err {
        OpError::ShortRead { got, expected, .. } => {
            assert_eq!(*expected, 56);
            assert_eq!(*got, 55);
        }
        other => panic!("esperava ShortRead, veio {other:?}"),
    }
    assert_eq!(keyboard.writes(), 0);
}

#[test]
fn captura_recusa_leitura_com_erro() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    keyboard.inject(Fault::ReadError);
    let err = Backup::capture(&mut keyboard, &profile, "erro").unwrap_err();
    assert!(matches!(err, OpError::ReadFailed { .. }), "veio {err:?}");
}

#[test]
fn backup_cobre_a_grade_inteira() {
    for (scope, family) in [("yc500", Family::Yc500), ("rongyuan-v1", Family::Gen2)] {
        let profile = BoardProfile::open(scope).unwrap();
        let mut keyboard = board(family);
        let backup = Backup::capture(&mut keyboard, &profile, "grade").unwrap();
        let pages = profile.pages();
        assert_eq!(backup.pages.len(), 8 * 2 * pages as usize);
        assert_eq!(backup.family, family);
        backup.verify_complete(&profile).unwrap();
        assert_eq!(backup.image().len(), 8 * 2 * profile.layer_bytes() + 7);

        let path = tmp_dir("grade").join(format!("{scope}.json"));
        backup.save(&path).unwrap();
        let loaded = Backup::load(&path).unwrap();
        assert_eq!(loaded, backup);
        assert_eq!(loaded.digest(), backup.digest());

        // estado lido do teclado é exatamente a imagem do backup
        assert_eq!(image(&mut keyboard), backup.image());
    }
}

// ------------------------------------------------- 2. escrita perdida / corrompida

#[test]
fn escrita_perdida_e_detectada_e_restaurada() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("drop").join("backup.json");
    backup.save(&path).unwrap();

    keyboard.inject(Fault::DropWrite);
    let err = apply(&mut keyboard, &profile, &plan_one(), &backup, &path).unwrap_err();

    match &err {
        OpError::Diverged {
            divergences,
            restored,
            writes_undone,
            restore_error,
        } => {
            assert!(restored, "restore tinha de ter rodado: {divergences}");
            assert!(restore_error.is_none(), "{restore_error:?}");
            assert_eq!(*writes_undone, 1, "um slot tocado = uma escrita desfeita");
            assert!(
                divergences.contains("página 0 do perfil 0 (camada base)"),
                "o erro tem de nomear a região: {divergences}"
            );
            assert!(
                divergences.contains("offset"),
                "o erro tem de nomear o byte: {divergences}"
            );
        }
        other => panic!("esperava Diverged, veio {other:?}"),
    }

    assert_eq!(image(&mut keyboard), backup.image());
    assert_eq!(keyboard.pending_faults(), 0);
    assert!(keyboard.writes() >= 2, "uma escrita descartada + uma de restore");
}

#[test]
fn escrita_corrompida_muda_o_estado_e_o_restore_desfaz() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let at = Slot::new(LayerKind::Base, 0, 12);

    // escrita direta pelo transporte, sem orquestrador: comprova que a falha
    // realmente altera o estado (senão o teste de restore não provaria nada)
    keyboard.inject(Fault::CorruptWrite);
    keyboard
        .write_keymap_slot(at, KeySlot::Hid { usage: 0x66 })
        .unwrap();
    let mutated = image(&mut keyboard);
    assert_ne!(mutated, backup.image(), "a corrupção tem de ser visível");

    let touched = Touched {
        slots: vec![at],
        lighting: false,
    };
    restore(&mut keyboard, &profile, &backup, &touched).unwrap();
    assert_eq!(image(&mut keyboard), backup.image());
}

#[test]
fn leitura_de_volta_obsoleta_e_detectada_e_restaurada() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("stale").join("backup.json");
    backup.save(&path).unwrap();

    keyboard.inject(Fault::StaleReadBack);
    let err = apply(&mut keyboard, &profile, &plan_one(), &backup, &path).unwrap_err();
    assert!(matches!(err, OpError::Diverged { .. }), "veio {err:?}");
    assert_eq!(image(&mut keyboard), backup.image());
}

// ------------------------------------------- 3. variante errada, antes de qualquer byte

#[test]
fn opcode_de_yc500_num_gen2_e_recusado_antes_de_qualquer_byte() {
    let profile = BoardProfile::open("yc500").unwrap();
    assert_eq!(profile.family(), Family::Yc500);

    // backup legítimo, capturado num yc500
    let mut real = board(Family::Yc500);
    let backup = Backup::capture(&mut real, &profile, "yc500 real").unwrap();
    let path = tmp_dir("familia").join("backup.json");
    backup.save(&path).unwrap();

    // o "dispositivo" é um gen2
    let mut wrong = SimulatedKeyboard::new(Family::Gen2);
    let err = apply(&mut wrong, &profile, &plan_one(), &backup, &path).unwrap_err();

    let message = err.to_string();
    match &err {
        OpError::WrongFamily {
            profile, device, ..
        } => {
            assert_eq!(profile, "yc500");
            assert_eq!(device, "gen2");
        }
        other => panic!("esperava WrongFamily, veio {other:?}"),
    }
    assert!(
        message.contains("0x09") && message.contains("0x0a"),
        "o erro tem de mostrar os opcodes: {message}"
    );
    assert!(
        message.contains("nada foi escrito"),
        "o erro tem de dizer que nada foi escrito: {message}"
    );
    assert_eq!(wrong.writes(), 0, "nenhum byte pode chegar ao gen2");
}

#[test]
fn perfil_e_dispositivo_da_mesma_familia_passam() {
    let profile = BoardProfile::open("rongyuan-v1").unwrap();
    assert_eq!(profile.family(), Family::Gen2);
    let keyboard = board(Family::Gen2);
    epomaker_ops::check_compatible(&profile, &keyboard.family()).unwrap();
}

#[test]
fn variante_ambigua_e_recusada() {
    // FEA_CMD_GET_RF_VERSION vale 128 numa variante RongYuan e 197 noutra
    let err = BoardProfile::open_requiring("rongyuan-v1", &["FEA_CMD_GET_RF_VERSION"]).unwrap_err();
    match &err {
        OpError::AmbiguousVariant {
            command,
            candidates,
        } => {
            assert_eq!(command, "FEA_CMD_GET_RF_VERSION");
            assert!(candidates.contains("=128") && candidates.contains("=197"), "{candidates}");
        }
        other => panic!("esperava AmbiguousVariant, veio {other:?}"),
    }
}

#[test]
fn escopo_que_nao_e_teclado_e_recusado() {
    let err = BoardProfile::open("dongle-ch585").unwrap_err();
    assert!(matches!(err, OpError::UnknownCommand { .. }), "veio {err:?}");
    let err = BoardProfile::open("nao-existe").unwrap_err();
    assert!(matches!(err, OpError::UnknownVariant(_)), "veio {err:?}");
}

#[test]
fn tabela_das_variantes_bate_com_o_codec() {
    for scope in [
        "yc500",
        "kb-yc-base",
        "yzw-hf68",
        "yc3121-mk908b",
        "yc3121-mk825",
        "pan1080-g62-3395",
        "ms-pan1080",
    ] {
        let profile = BoardProfile::open(scope).unwrap_or_else(|e| panic!("{scope}: {e}"));
        assert_eq!(profile.family(), Family::Yc500, "{scope}");
    }
    for scope in ["rongyuan-v1", "rongyuan-v1-nordic", "rongyuan-v1-led"] {
        let profile = BoardProfile::open(scope).unwrap_or_else(|e| panic!("{scope}: {e}"));
        assert_eq!(profile.family(), Family::Gen2, "{scope}");
    }
}

// --------------------------------------- 4. estado igual ao backup depois da falha

#[test]
fn apos_falha_o_estado_e_byte_a_byte_o_do_backup() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("identico").join("backup.json");
    backup.save(&path).unwrap();
    let before = image(&mut keyboard);
    assert_eq!(before, backup.image());

    // duas páginas tocadas; a segunda escrita é corrompida
    keyboard.inject(Fault::CorruptWrite);
    keyboard.inject(Fault::DropWrite);
    let err = apply(&mut keyboard, &profile, &plan_many(), &backup, &path).unwrap_err();
    assert!(matches!(err, OpError::Diverged { .. }), "veio {err:?}");

    let after = image(&mut keyboard);
    assert_eq!(after, before, "o teclado tem de voltar ao byte do backup");
    assert_eq!(after, backup.image());
}

#[test]
fn escrita_bem_sucedida_confirma_cada_pagina_tocada() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("feliz").join("backup.json");
    backup.save(&path).unwrap();

    let applied = apply(&mut keyboard, &profile, &plan_many(), &backup, &path).unwrap();
    assert_eq!(applied.writes, 3);
    assert_eq!(applied.slots, 3);
    assert_eq!(applied.pages_verified, 2);
    assert!(!applied.lighting);

    let target = backup.patched(&plan_many()).unwrap();
    assert_eq!(image(&mut keyboard), target.image());
    assert_ne!(image(&mut keyboard), backup.image());
}

#[test]
fn backup_desatualizado_e_recusado_antes_de_escrever() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("obsoleto").join("backup.json");
    backup.save(&path).unwrap();

    // alguém mexeu no teclado depois do backup
    keyboard.set_slot(
        Slot::new(LayerKind::Base, 0, 40),
        KeySlot::Hid { usage: 0x99 },
    );

    let err = apply(&mut keyboard, &profile, &plan_one(), &backup, &path).unwrap_err();
    match &err {
        OpError::BackupStale { region } => {
            assert!(region.contains("perfil 0"), "{region}");
        }
        other => panic!("esperava BackupStale, veio {other:?}"),
    }
    assert_eq!(keyboard.writes(), 0);
}

// --------------------------------------------------------- 5. idempotência do restore

#[test]
fn restore_e_idempotente() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("idem").join("backup.json");
    backup.save(&path).unwrap();

    keyboard.inject(Fault::CorruptWrite);
    apply(&mut keyboard, &profile, &plan_one(), &backup, &path).unwrap_err();

    let touched = Touched {
        slots: vec![Slot::new(LayerKind::Base, 0, 12)],
        lighting: true,
    };
    let settled = image(&mut keyboard);
    let first = restore(&mut keyboard, &profile, &backup, &touched).unwrap();
    assert_eq!(image(&mut keyboard), settled);
    let second = restore(&mut keyboard, &profile, &backup, &touched).unwrap();
    assert_eq!(image(&mut keyboard), settled);
    assert_eq!(first, second, "restore repetido faz o mesmo trabalho");
    assert_eq!(settled, backup.image());
}

#[test]
fn aplicar_o_mesmo_plano_duas_vezes_nao_muda_nada() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("duas").join("backup.json");
    backup.save(&path).unwrap();

    apply(&mut keyboard, &profile, &plan_many(), &backup, &path).unwrap();
    let first = image(&mut keyboard);
    let again = apply(&mut keyboard, &profile, &plan_many(), &backup, &path).unwrap();
    assert_eq!(again.writes, 3, "a segunda passada ainda escreve e confere");
    assert_eq!(image(&mut keyboard), first);
}

// --------------------------------------------------------------- bordas de endereço

#[test]
fn enderecamento_de_slot_respeita_a_familia() {
    // gen2 transmite 10 páginas: o slot 127 mora na décima, offset 4
    let (page, offset) = Slot::new(LayerKind::Base, 0, 127)
        .locate(Family::Gen2)
        .unwrap();
    assert_eq!(page, Page::new(LayerKind::Base, 0, 9));
    assert_eq!(offset, 4);

    // yc500 transmite 9 páginas: os slots 126 e 127 não existem no fio
    let err = Slot::new(LayerKind::Base, 0, 126)
        .locate(Family::Yc500)
        .unwrap_err();
    assert!(matches!(err, OpError::Unaddressable { .. }), "veio {err:?}");

    // e o orquestrador recusa o plano antes de escrever
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("slot126").join("backup.json");
    backup.save(&path).unwrap();
    let plan = Plan::new().and_slot(Slot::new(LayerKind::Base, 0, 126), KeySlot::None);
    let err = apply(&mut keyboard, &profile, &plan, &backup, &path).unwrap_err();
    assert!(matches!(err, OpError::Unaddressable { .. }), "veio {err:?}");
    assert_eq!(keyboard.writes(), 0);
}

#[test]
fn sim_recusa_opcode_de_outra_familia_sem_mexer_no_estado() {
    let mut keyboard = board(Family::Gen2);
    let at = Slot::new(LayerKind::Base, 0, 5);
    let before = keyboard.slot(at);
    keyboard.inject(Fault::ForeignOpcode);
    let err = keyboard
        .write_keymap_slot(at, KeySlot::Hid { usage: 0x11 })
        .unwrap_err();
    assert!(matches!(err, OpError::Transport(_)), "veio {err:?}");
    assert_eq!(keyboard.slot(at), before);
}

#[test]
fn iluminacao_entra_no_plano_e_no_read_back() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("luz").join("backup.json");
    backup.save(&path).unwrap();

    let nova = LedParam::new(
        5,
        Speed::from_host(3).unwrap(),
        64,
        1,
        LedFlags::Rainbow,
        Rgb::WHITE,
    );
    let plan = Plan::new().and_lighting(nova);
    let applied = apply(&mut keyboard, &profile, &plan, &backup, &path).unwrap();
    assert_eq!(applied.writes, 1);
    assert!(applied.lighting);
    assert_eq!(keyboard.lighting(), nova);

    // e uma falha na luz volta ao backup, tanto por escrita descartada
    // quanto por leitura de volta obsoleta
    for fault in [Fault::DropWrite, Fault::StaleReadBack] {
        let mut keyboard = board(Family::Yc500);
        let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
        backup.save(&path).unwrap();
        keyboard.inject(fault);
        let err = apply(&mut keyboard, &profile, &plan, &backup, &path).unwrap_err();
        match &err {
            OpError::Diverged {
                divergences,
                restored,
                ..
            } => {
                assert!(restored, "{}: {divergences}", fault.name());
                assert!(
                    divergences.contains("iluminação"),
                    "{}: o erro tem de nomear a luz: {divergences}",
                    fault.name()
                );
            }
            other => panic!("{}: esperava Diverged, veio {other:?}", fault.name()),
        }
        assert_eq!(image(&mut keyboard), backup.image(), "{}", fault.name());
    }
}

#[test]
fn plano_vazio_e_recusado() {
    let profile = BoardProfile::open("yc500").unwrap();
    let mut keyboard = board(Family::Yc500);
    let backup = Backup::capture(&mut keyboard, &profile, "antes").unwrap();
    let path = tmp_dir("vazio").join("backup.json");
    backup.save(&path).unwrap();
    let err = apply(&mut keyboard, &profile, &Plan::new(), &backup, &path).unwrap_err();
    assert!(matches!(err, OpError::Transport(_)), "veio {err:?}");
    assert_eq!(keyboard.writes(), 0);
}

#[test]
fn sessenta_e_quatro_bytes_de_slot_por_pagina() {
    // 56 bytes por página / 4 por slot = 14 slots por página
    assert_eq!(SLOTS_PER_LAYER % 14, 2);
    let (page, offset) = Slot::new(LayerKind::Fn, 7, 27).locate(Family::Gen2).unwrap();
    assert_eq!(page.page, 1);
    assert_eq!(offset, 108 % 56);
}
