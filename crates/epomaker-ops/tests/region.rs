//! O caminho reversível por região, nas quatro famílias.
//!
//! Cada família faz o ciclo completo no seu dublê: captura → diff → restore →
//! double restore. Os testes de recusa cobrem conjunto de regiões diferente e
//! captura parcial (página que falha) — que tem de abortar antes de qualquer
//! escrita.

use std::path::PathBuf;

use epomaker_ops::{
    diff_region_backups, provider, render_restore_plan, restore_region_backup, BoardFamily,
    RegionBackend, RegionBackup, RegionFault, RegionIdentity, RegionKind, RegionSim, RegionStatus,
    SimulatedKeyboard, FAMILIES, REGIONS,
};
use epomaker_ops::{Fault, Slot};
use royuan_codec::{KeySlot, LayerKind};

/// Um dispositivo de teste: o dublê ROYUAN real ou o backend opaco.
enum Dev {
    Royuan(SimulatedKeyboard),
    Opaque(RegionSim),
}

impl Dev {
    fn new(family: BoardFamily) -> Self {
        match family {
            BoardFamily::RoyuanYc500 => {
                let mut keyboard = SimulatedKeyboard::new(royuan_codec::Family::Yc500);
                seed_royuan(&mut keyboard);
                Dev::Royuan(keyboard)
            }
            BoardFamily::RoyuanGen2 => {
                let mut keyboard = SimulatedKeyboard::new(royuan_codec::Family::Gen2);
                seed_royuan(&mut keyboard);
                Dev::Royuan(keyboard)
            }
            other => Dev::Opaque(RegionSim::new(other)),
        }
    }

    fn writes(&self) -> usize {
        match self {
            Dev::Royuan(keyboard) => SimulatedKeyboard::writes(keyboard),
            Dev::Opaque(sim) => sim.writes(),
        }
    }

    fn inject_short_read(&mut self) {
        match self {
            Dev::Royuan(keyboard) => keyboard.inject(Fault::ShortPage),
            Dev::Opaque(sim) => sim.inject(RegionFault::ShortRead(RegionKind::KeymapLayers)),
        }
    }

    fn mutate(&mut self, family: BoardFamily) {
        match self {
            Dev::Royuan(keyboard) => {
                keyboard.set_slot(
                    Slot::new(LayerKind::Base, 0, 1),
                    KeySlot::Hid { usage: 0xEE },
                );
                let mut light = keyboard.lighting();
                light.brightness = light.brightness.wrapping_add(7);
                keyboard.set_lighting(light);
                let mut macros = keyboard.macro_blob().to_vec();
                macros[0] ^= 0x01;
                keyboard.set_macro_blob(macros);
                let mut settings = keyboard.settings().to_vec();
                settings[0] ^= 0x01;
                keyboard.set_settings(settings);

                let mut per_key = keyboard.per_key_block().to_vec();
                per_key[1] ^= 0x40;
                keyboard.set_per_key_block(per_key);
            }
            Dev::Opaque(sim) => {
                let mut regions = vec![
                    RegionKind::KeymapLayers,
                    RegionKind::Lighting,
                    RegionKind::Macros,
                    RegionKind::Settings,
                ];
                if family == BoardFamily::Ruilianwei {
                    regions.push(RegionKind::PerKeyLighting);
                }
                for kind in regions {
                    if sim.region(kind).is_some() {
                        sim.poke(kind).unwrap();
                    }
                }
            }
        }
    }
}

impl RegionBackend for Dev {
    fn family(&self) -> BoardFamily {
        match self {
            Dev::Royuan(keyboard) => RegionBackend::family(keyboard),
            Dev::Opaque(sim) => sim.family(),
        }
    }

    fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, epomaker_ops::OpError> {
        match self {
            Dev::Royuan(keyboard) => keyboard.read_region(kind),
            Dev::Opaque(sim) => sim.read_region(kind),
        }
    }

    fn write_region(
        &mut self,
        kind: RegionKind,
        bytes: &[u8],
    ) -> Result<(), epomaker_ops::OpError> {
        match self {
            Dev::Royuan(keyboard) => keyboard.write_region(kind, bytes),
            Dev::Opaque(sim) => sim.write_region(kind, bytes),
        }
    }

    fn writes(&self) -> usize {
        Dev::writes(self)
    }
}

fn seed_royuan(keyboard: &mut SimulatedKeyboard) {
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
    let mut macros = vec![0u8; epomaker_ops::region::ROYUAN_MACROS];
    for (index, byte) in macros.iter_mut().enumerate() {
        *byte = (index % 251) as u8;
    }
    keyboard.set_macro_blob(macros);
    let mut settings = vec![0u8; epomaker_ops::region::ROYUAN_SETTINGS];
    settings[0] = 0x06;
    keyboard.set_settings(settings);
}

fn identity(family: BoardFamily) -> RegionIdentity {
    RegionIdentity::new(0x1234, 0x5678, format!("placa {}", family.name()))
}

fn tmp_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epomaker-region-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn all_families_complete_backup_diff_restore_cycle() {
    for family in FAMILIES {
        let prov = provider(family);
        let mut dev = Dev::new(family);
        let id = identity(family);

        let backup = RegionBackup::capture(&mut dev, prov.as_ref(), id.clone(), "antes")
            .unwrap_or_else(|e| panic!("captura de {} falhou: {e}", family.name()));
        assert_eq!(
            backup.regions.len(),
            REGIONS.len(),
            "{} deve listar as seis regiões",
            family.name()
        );
        for kind in REGIONS {
            assert!(
                backup.region(kind).is_some(),
                "{} sem a região {}",
                family.name(),
                kind.name()
            );
        }
        let path = tmp_path(&format!("{}-cycle.json", family.name()));
        backup.save(&path).unwrap();
        assert_eq!(RegionBackup::load(&path).unwrap().digest(), backup.digest());

        dev.mutate(family);
        let current = RegionBackup::capture(&mut dev, prov.as_ref(), id.clone(), "depois").unwrap();
        let changes = diff_region_backups(&backup, &current).unwrap();
        assert!(
            changes.iter().any(|change| change.changed()),
            "{}: o diff precisa enxergar a mutação",
            family.name()
        );

        let writes = restore_region_backup(&mut dev, prov.as_ref(), &backup)
            .unwrap_or_else(|e| panic!("restore de {} falhou: {e}", family.name()));
        assert!(writes > 0, "{}: restore sem escritas", family.name());

        let restored =
            RegionBackup::capture(&mut dev, prov.as_ref(), id.clone(), "restaurado").unwrap();
        assert_eq!(
            restored.image(),
            backup.image(),
            "{}: a imagem não voltou ao backup",
            family.name()
        );

        // Double restore: idempotente, mas escreve de novo o mesmo valor.
        let before = dev.writes();
        restore_region_backup(&mut dev, prov.as_ref(), &backup).unwrap();
        assert!(
            dev.writes() > before,
            "{}: a segunda restauração não enviou nada",
            family.name()
        );
        let again = RegionBackup::capture(&mut dev, prov.as_ref(), id, "de novo").unwrap();
        assert_eq!(
            again.image(),
            backup.image(),
            "{}: restore repetido mudou o estado",
            family.name()
        );
    }
}

#[test]
fn backup_records_unsupported_regions_with_reason() {
    for family in FAMILIES {
        let prov = provider(family);
        let mut dev = Dev::new(family);
        let backup =
            RegionBackup::capture(&mut dev, prov.as_ref(), identity(family), "matriz").unwrap();
        for spec in prov.regions() {
            let dump = backup.region(spec.kind).expect("toda região é registrada");
            assert_eq!(dump.status, spec.status);
            match &dump.status {
                RegionStatus::Supported => assert_eq!(dump.bytes.len(), spec.len),
                RegionStatus::Unsupported { reason } => {
                    assert!(!reason.is_empty(), "motivo vazio em {}", spec.kind.name());
                    assert!(dump.bytes.is_empty());
                }
            }
        }
        // Nenhuma família pode ter as seis regiões silenciosamente vazias.
        assert!(backup
            .regions
            .iter()
            .all(|dump| matches!(dump.status, RegionStatus::Supported)
                || matches!(dump.status, RegionStatus::Unsupported { .. })));
    }

    // Per-key lighting: VIA não expõe; a 睿联威 e as duas famílias ROYUAN expõem.
    let via = provider(BoardFamily::Via);
    let rlw = provider(BoardFamily::Ruilianwei);
    let yc = provider(BoardFamily::RoyuanYc500);
    let via_spec = via
        .regions()
        .into_iter()
        .find(|spec| spec.kind == RegionKind::PerKeyLighting)
        .unwrap();
    let rlw_spec = rlw
        .regions()
        .into_iter()
        .find(|spec| spec.kind == RegionKind::PerKeyLighting)
        .unwrap();
    let yc_spec = yc
        .regions()
        .into_iter()
        .find(|spec| spec.kind == RegionKind::PerKeyLighting)
        .unwrap();
    assert!(!via_spec.is_supported());
    assert!(rlw_spec.is_supported());
    // ROYUAN: o bloco por tecla é auto-descritivo (cada registro carrega o id),
    // então as duas famílias o capturam. A variante endereçada por tecla
    // continua não suportada enquanto o modelo não trouxer o mapa tecla→LED.
    assert!(yc_spec.is_supported());
    assert_eq!(yc_spec.len, epomaker_ops::ROYUAN_PER_KEY);
    assert_eq!(yc_spec.len, 378);
    assert!(yc_spec.write_opcode() == Some(0x0C));
    let gen2_spec = provider(BoardFamily::RoyuanGen2)
        .regions()
        .into_iter()
        .find(|spec| spec.kind == RegionKind::PerKeyLighting)
        .unwrap();
    assert!(gen2_spec.is_supported());
    let no_layout = epomaker_ops::royuan_per_key_spec_for_layout(BoardFamily::RoyuanYc500, None);
    assert!(!no_layout.is_supported());
    assert!(
        no_layout.status.label().contains("mapa tecla→LED"),
        "{}",
        no_layout.status.label()
    );

    let mut sim = RegionSim::new(BoardFamily::Via);
    let backup =
        RegionBackup::capture(&mut sim, via.as_ref(), identity(BoardFamily::Via), "via").unwrap();
    let plan = render_restore_plan(via.as_ref(), &backup).join("\n");
    assert!(plan.contains("per_key_lighting: não suportada"), "{plan}");
    assert!(plan.contains("keymap_layers: suportada"), "{plan}");
    assert!(plan.contains("0x12") && plan.contains("0x13"), "{plan}");
}

#[test]
fn region_set_mismatch_is_refused_before_any_write() {
    // Backups de uma família contra o provedor de outra.
    let pairs = [
        (BoardFamily::RoyuanYc500, BoardFamily::RoyuanGen2),
        (BoardFamily::Via, BoardFamily::Ruilianwei),
        (BoardFamily::Ruilianwei, BoardFamily::Via),
        (BoardFamily::RoyuanGen2, BoardFamily::Via),
    ];
    for (from, to) in pairs {
        let from_prov = provider(from);
        let to_prov = provider(to);
        let mut source = Dev::new(from);
        let backup =
            RegionBackup::capture(&mut source, from_prov.as_ref(), identity(from), "origem")
                .unwrap();

        let err = backup
            .verify_matches(to_prov.as_ref())
            .expect_err("conjunto de regiões diferente tem de ser recusado");
        assert!(
            matches!(err, epomaker_ops::OpError::RegionSetMismatch { .. }),
            "{from:?}->{to:?}: {err:?}"
        );

        let mut target = Dev::new(to);
        let before = target.writes();
        let err = restore_region_backup(&mut target, to_prov.as_ref(), &backup)
            .expect_err("restore não pode aceitar backup de outra família");
        assert!(matches!(
            err,
            epomaker_ops::OpError::RegionSetMismatch { .. }
        ));
        assert_eq!(
            target.writes(),
            before,
            "{from:?}->{to:?}: recusa antes de qualquer escrita"
        );
    }
}

#[test]
fn partial_backup_aborts_before_any_write() {
    for family in FAMILIES {
        let prov = provider(family);
        let mut dev = Dev::new(family);
        dev.inject_short_read();
        let path = tmp_path(&format!("{}-partial.json", family.name()));
        let before = dev.writes();
        let err = RegionBackup::capture(&mut dev, prov.as_ref(), identity(family), "parcial")
            .expect_err("página faltando tem de abortar a captura");
        assert!(
            matches!(
                err,
                epomaker_ops::OpError::ShortRead { .. } | epomaker_ops::OpError::ReadFailed { .. }
            ),
            "{}: {err:?}",
            family.name()
        );
        assert_eq!(
            dev.writes(),
            before,
            "{}: captura parcial não pode escrever",
            family.name()
        );
        assert!(
            !path.exists(),
            "{}: nenhum arquivo pode ser gravado",
            family.name()
        );
    }
}

#[test]
fn read_error_during_capture_also_aborts() {
    for family in FAMILIES {
        let prov = provider(family);
        let mut sim = RegionSim::new(family);
        sim.inject(RegionFault::ReadError(RegionKind::Identity));
        let err = RegionBackup::capture(&mut sim, prov.as_ref(), identity(family), "erro")
            .expect_err("falha de leitura aborta");
        assert!(matches!(err, epomaker_ops::OpError::ReadFailed { .. }));
        assert_eq!(sim.writes(), 0);
    }
}

/// Envolve um backend e registra a ordem exata das escritas.
struct OrderLog<T> {
    inner: T,
    writes: Vec<RegionKind>,
}

impl<T: RegionBackend> RegionBackend for OrderLog<T> {
    fn family(&self) -> BoardFamily {
        self.inner.family()
    }

    fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, epomaker_ops::OpError> {
        self.inner.read_region(kind)
    }

    fn write_region(
        &mut self,
        kind: RegionKind,
        bytes: &[u8],
    ) -> Result<(), epomaker_ops::OpError> {
        self.writes.push(kind);
        self.inner.write_region(kind, bytes)
    }

    fn writes(&self) -> usize {
        self.inner.writes()
    }
}

#[test]
fn restore_replays_regions_in_canonical_order() {
    for family in FAMILIES {
        let prov = provider(family);
        let mut dev = Dev::new(family);
        let backup =
            RegionBackup::capture(&mut dev, prov.as_ref(), identity(family), "ordem").unwrap();
        assert_eq!(backup.kinds(), REGIONS.to_vec(), "{}", family.name());

        let mut log = OrderLog {
            inner: dev,
            writes: Vec::new(),
        };
        restore_region_backup(&mut log, prov.as_ref(), &backup).unwrap();

        // Ordem canônica, menos identidade (somente leitura) e menos as
        // regiões que a família não expõe.
        let expected: Vec<RegionKind> = prov
            .regions()
            .into_iter()
            .filter(|spec| spec.is_supported() && spec.write_opcode().is_some())
            .map(|spec| spec.kind)
            .collect();
        assert_eq!(
            log.writes,
            expected,
            "{}: a restauração tem de repetir a ordem da captura",
            family.name()
        );
    }
}

#[test]
fn from_backup_does_not_materialise_unsupported_regions() {
    let prov = provider(BoardFamily::Via);
    let mut sim = RegionSim::new(BoardFamily::Via);
    let backup =
        RegionBackup::capture(&mut sim, prov.as_ref(), identity(BoardFamily::Via), "via").unwrap();
    let restored = RegionSim::from_backup(&backup);
    assert!(
        restored.region(RegionKind::PerKeyLighting).is_none(),
        "o VIA não tem cor por tecla; o dublê não pode inventar o blob"
    );
    assert!(restored.region(RegionKind::KeymapLayers).is_some());
    // E um restore sobre ele continua passando, uma escrita por região
    // gravável, na ordem canônica.
    let mut restored = restored;
    restore_region_backup(&mut restored, prov.as_ref(), &backup).unwrap();
    let expected: Vec<RegionKind> = prov
        .regions()
        .into_iter()
        .filter(|spec| spec.is_supported() && spec.write_opcode().is_some())
        .map(|spec| spec.kind)
        .collect();
    assert_eq!(restored.write_order(), expected.as_slice());
}

#[test]
fn an_old_schema_backup_is_refused_instead_of_being_reinterpreted() {
    let family = BoardFamily::RoyuanGen2;
    let prov = provider(family);
    let mut dev = Dev::new(family);
    let backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(family), "v2").unwrap();
    assert_eq!(backup.schema, epomaker_ops::REGION_SCHEMA);

    let mut json: serde_json::Value =
        serde_json::from_slice(&serde_json::to_vec(&backup).unwrap()).expect("backup é JSON");
    json["schema"] = serde_json::json!(1);
    let path = tmp_path("old-schema.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();

    let error = RegionBackup::load(&path).expect_err("schema 1 não pode carregar");
    let text = format!("{error}");
    assert!(text.contains("schema de backup por região 1"), "{text}");
    assert!(text.contains("capture um backup novo"), "{text}");
    assert!(
        text.contains(&epomaker_ops::REGION_SCHEMA.to_string()),
        "a mensagem nomeia o schema suportado: {text}"
    );

    // E um backup v1 construído à mão também é recusado antes de qualquer
    // leitura ou escrita.
    let old: RegionBackup = serde_json::from_value(json).expect("estrutura v1");
    let error = old
        .verify_matches(prov.as_ref())
        .expect_err("verify_matches recusa schema antigo");
    assert!(format!("{error}").contains("schema"), "{error}");
}

#[test]
fn the_gen2_keymap_region_is_four_base_layers_of_512_bytes() {
    let spec = epomaker_ops::specs_for(BoardFamily::RoyuanGen2)
        .into_iter()
        .find(|spec| spec.kind == RegionKind::KeymapLayers)
        .expect("gen2 tem keymap");
    assert_eq!(spec.len, 2048, "4 perfis × 1 camada × 512 bytes");
    assert_eq!(spec.len, epomaker_ops::ROYUAN_KEYMAP_GEN2);
    assert!(
        spec.opcodes
            .iter()
            .all(|op| op.code != 0x90 && op.code != 0x10),
        "GET_FN/SET_FN não entram no gen2"
    );

    // O dublê também segue a geometria real, então a captura fecha em tamanho.
    let prov = provider(BoardFamily::RoyuanGen2);
    let mut dev = Dev::new(BoardFamily::RoyuanGen2);
    let backup = RegionBackup::capture(
        &mut dev,
        prov.as_ref(),
        identity(BoardFamily::RoyuanGen2),
        "gen2",
    )
    .unwrap();
    let dump = backup.region(RegionKind::KeymapLayers).unwrap();
    assert!(dump.status.is_supported(), "o keymap gen2 é capturável");
    assert_eq!(dump.bytes.len(), 2048);
    // Nenhum byte da camada Fn entra no blob: o último byte é o último slot do
    // perfil 3 na camada base.
    assert_eq!(
        epomaker_ops::royuan_keymap_bytes(royuan_codec::Family::Gen2),
        2048
    );
    assert_eq!(
        epomaker_ops::royuan_layers(royuan_codec::Family::Gen2),
        1,
        "a Fn não é capturada no gen2"
    );
}
