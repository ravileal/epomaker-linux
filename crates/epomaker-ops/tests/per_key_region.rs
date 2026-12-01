//! A região `per_key_lighting` das famílias ROYUAN: captura, ordem de
//! restauração, recusa de conjunto diferente e recusa de tamanho errado.
//!
//! O bloco é o cru de 128 registros `[id, r, g, b]` (512 bytes), o mesmo
//! `contentSize` de `GET_CUSTOM_LED_DATA`/`SET_CUSTOM_LED_DATA` no bundle do
//! fornecedor — logo o ciclo é byte a byte, sem depender de mapa tecla→LED.

use epomaker_ops::{
    provider, restore_region_backup, BoardFamily, OpError, RegionBackend, RegionBackup,
    RegionIdentity, RegionKind, RegionSim, RegionStatus, SimulatedKeyboard, ROYUAN_PER_KEY,
};
use royuan_codec::Family;

fn identity() -> RegionIdentity {
    RegionIdentity::new(0x3151, 0x5038, "placa de teste")
}

fn spec(kind: RegionKind) -> epomaker_ops::RegionSpec {
    epomaker_ops::specs_for(BoardFamily::RoyuanYc500)
        .into_iter()
        .find(|spec| spec.kind == kind)
        .unwrap()
}

#[test]
fn per_key_is_supported_in_both_royuan_families() {
    for family in [BoardFamily::RoyuanYc500, BoardFamily::RoyuanGen2] {
        let spec = epomaker_ops::specs_for(family)
            .into_iter()
            .find(|spec| spec.kind == RegionKind::PerKeyLighting)
            .unwrap();
        assert!(spec.is_supported(), "{}", family.name());
        assert_eq!(spec.len, ROYUAN_PER_KEY);
        assert_eq!(spec.len, 378, "126 teclas × 3 bytes");
        let reads: Vec<u8> = spec
            .opcodes
            .iter()
            .filter(|op| op.direction == epomaker_ops::OpDirection::Read)
            .map(|op| op.code)
            .collect();
        assert_eq!(reads, vec![0x8C]);
        assert_eq!(spec.write_opcode(), Some(0x0C));
    }
}

#[test]
fn backup_captures_the_block_and_restore_replays_it_in_order() {
    for family in [BoardFamily::RoyuanYc500, BoardFamily::RoyuanGen2] {
        let royuan = family.royuan().unwrap();
        let prov = provider(family);
        let mut dev = SimulatedKeyboard::new(royuan);

        let backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "antes").unwrap();
        let dump = backup.region(RegionKind::PerKeyLighting).unwrap();
        assert_eq!(dump.status, RegionStatus::Supported);
        assert_eq!(dump.bytes.len(), ROYUAN_PER_KEY);
        assert_eq!(dump.bytes, dev.per_key_block(), "captura == estado da placa");

        // Pinta uma tecla direto no dublê; o backup tem de voltar por cima.
        let mut painted = dev.per_key_block().to_vec();
        painted[1] = 0x11;
        painted[2] = 0x22;
        painted[3] = 0x33;
        dev.set_per_key_block(painted);

        let writes = restore_region_backup(&mut dev, prov.as_ref(), &backup).unwrap();
        assert!(writes > 0);
        assert_eq!(dev.per_key_block(), dump.bytes, "restore devolveu o bloco");
        assert_eq!(
            &dev.per_key_block()[..3],
            &[0, 0, 0],
            "a cor pintada na tecla 0 foi desfeita"
        );

        // Segunda restauração: idempotente.
        restore_region_backup(&mut dev, prov.as_ref(), &backup).unwrap();
        let again = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "de novo").unwrap();
        assert_eq!(again.image(), backup.image());
    }
}

#[test]
fn restore_order_keeps_per_key_between_macros_and_settings() {
    let prov = provider(BoardFamily::RoyuanGen2);
    let mut dev = RegionSim::new(BoardFamily::RoyuanGen2);
    let backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "ordem").unwrap();
    dev.poke(RegionKind::PerKeyLighting).unwrap();
    restore_region_backup(&mut dev, prov.as_ref(), &backup).unwrap();

    let order = dev.write_order();
    let per_key = order
        .iter()
        .position(|kind| *kind == RegionKind::PerKeyLighting)
        .expect("a região por tecla foi escrita");
    let macros = order.iter().position(|kind| *kind == RegionKind::Macros).unwrap();
    let settings = order.iter().position(|kind| *kind == RegionKind::Settings).unwrap();
    assert!(macros < per_key && per_key < settings, "{order:?}");
    assert_eq!(
        dev.region(RegionKind::PerKeyLighting).unwrap(),
        backup.region(RegionKind::PerKeyLighting).unwrap().bytes
    );
}

#[test]
fn a_region_the_backup_could_not_read_is_skipped_not_rewritten() {
    // Um backup feito com --allow-partial registra a região que não respondeu
    // como não suportada. Restaurar esse arquivo não pode inventar bytes para
    // ela: a região é pulada e o resto é restaurado normalmente. A defesa contra
    // "backup de outra placa" continua sendo a identidade, não o suporte.
    let prov = provider(BoardFamily::RoyuanYc500);
    let mut dev = SimulatedKeyboard::new(Family::Yc500);
    let mut backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "x").unwrap();
    let dump = backup.region_mut(RegionKind::PerKeyLighting).unwrap();
    dump.status = RegionStatus::Unsupported {
        reason: "leitura falhou nesta placa: 0x8c voltou como eco".to_string(),
    };
    dump.bytes.clear();

    restore_region_backup(&mut dev, prov.as_ref(), &backup)
        .expect("região ausente do backup é pulada, não recusada");
}

#[test]
fn a_short_block_is_refused_by_the_backend() {
    let mut dev = SimulatedKeyboard::new(Family::Yc500);
    match dev.write_region(RegionKind::PerKeyLighting, &[0u8; 8]) {
        Err(OpError::WriteFailed { reason, .. }) => assert!(reason.contains("378"), "{reason}"),
        other => panic!("esperava recusa de tamanho, veio {other:?}"),
    }
    // O bloco inteiro passa e é lido de volta igual.
    let block: Vec<u8> = (0..ROYUAN_PER_KEY).map(|index| index as u8).collect();
    dev.write_region(RegionKind::PerKeyLighting, &block).unwrap();
    assert_eq!(
        dev.read_region(RegionKind::PerKeyLighting).unwrap(),
        block
    );
}

#[test]
fn the_capture_plan_names_the_per_key_opcodes() {
    let plan = epomaker_ops::render_capture_plan(
        provider(BoardFamily::RoyuanYc500).as_ref(),
        "yc500",
    )
    .join("\n");
    assert!(plan.contains("per_key_lighting: suportada (378 bytes)"), "{plan}");
    assert!(plan.contains("0x8c LOAD_CUSTOM_LAYER"), "{plan}");
    assert!(plan.contains("0x0c SAVE_CUSTOM_LAYER"), "{plan}");
    assert!(!plan.contains("não há comando de cor por tecla"), "{plan}");
    let _ = spec(RegionKind::PerKeyLighting);
}
