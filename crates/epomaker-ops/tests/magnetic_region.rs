//! A região `magnetic` (bloco do ponto de acionamento por tecla) no caminho
//! por região.
//!
//! O que se prova aqui, sem hardware:
//!
//! 1. a região é a do gen2, de **tamanho medido** — 38 páginas de 64 bytes na
//!    tabela do protocolo (2432 no teto), nunca um número inventado;
//! 2. o backup guarda as páginas **como vieram** e o restore devolve os mesmos
//!    bytes, byte a byte;
//! 3. placa que não responde à medição não ganha um bloco de zeros: a região
//!    fica fora do arquivo;
//! 4. arquivo do schema anterior (sem a região) continua abrindo e restaurando,
//!    e a região ausente aparece como **pulada**;
//! 5. arquivo mais novo que este código é recusado com mensagem clara, e um
//!    leitor antigo não consegue nem ler o valor `magnetic`;
//! 6. região declarada no arquivo e não suportada pela placa é pulada, nunca
//!    contada como sucesso.

use epomaker_ops::{
    provider, restore_region_backup, restore_region_backup_report, BoardFamily, OpError,
    RegionBackend, RegionBackup, RegionDump, RegionIdentity, RegionKind, RegionRestore, RegionSim,
    RegionStatus, MAGNETIC_PAGES, MAGNETIC_PAGE_BYTES, REGIONS, REGION_SCHEMA, REGION_SCHEMA_MIN,
    ROYUAN_MAGNETIC,
};

fn identity() -> RegionIdentity {
    RegionIdentity::new(0x3151, 0x5041, "placa magnética de teste")
}

/// Bloco determinístico de 38 páginas de 64 bytes (o teto do protocolo).
fn block() -> Vec<u8> {
    (0..ROYUAN_MAGNETIC)
        .map(|index| (index as u8).wrapping_mul(29).wrapping_add(0x11))
        .collect()
}

/// Backend gen2 com o resto das regiões no [`RegionSim`] e o bloco magnético
/// guardado à parte — é o dublê de firmware do bloco.
struct MagneticFake {
    inner: RegionSim,
    block: Option<Vec<u8>>,
    /// Se esta placa declara o bloco (uma placa sem eixo magnético responde
    /// não, e o restore tem de pular em vez de escrever).
    supported: bool,
    magnetic_writes: usize,
}

impl MagneticFake {
    fn new(block: Option<Vec<u8>>) -> Self {
        Self {
            inner: RegionSim::new(BoardFamily::RoyuanGen2),
            supported: block.is_some(),
            block,
            magnetic_writes: 0,
        }
    }
}

impl RegionBackend for MagneticFake {
    fn family(&self) -> BoardFamily {
        BoardFamily::RoyuanGen2
    }

    fn supports_region(&self, kind: RegionKind) -> bool {
        if kind == RegionKind::Magnetic {
            return self.supported;
        }
        self.inner.supports_region(kind)
    }

    fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, OpError> {
        if kind == RegionKind::Magnetic {
            return self.block.clone().ok_or_else(|| OpError::UnsupportedRegion {
                region: kind.name().to_string(),
                reason: "esta placa não responde ao bloco magnético".to_string(),
            });
        }
        self.inner.read_region(kind)
    }

    fn write_region(&mut self, kind: RegionKind, bytes: &[u8]) -> Result<(), OpError> {
        if kind == RegionKind::Magnetic {
            if !self.supported {
                return Err(OpError::UnsupportedRegion {
                    region: kind.name().to_string(),
                    reason: "esta placa não expõe o bloco magnético".to_string(),
                });
            }
            self.block = Some(bytes.to_vec());
            self.magnetic_writes += 1;
            return Ok(());
        }
        self.inner.write_region(kind, bytes)
    }

    fn writes(&self) -> usize {
        self.inner.writes() + self.magnetic_writes
    }
}

#[test]
fn magnetic_is_the_measured_gen2_block() {
    let gen2 = provider(BoardFamily::RoyuanGen2)
        .regions()
        .into_iter()
        .find(|spec| spec.kind == RegionKind::Magnetic)
        .expect("gen2 lista a região magnética");
    assert!(gen2.is_supported());
    assert!(gen2.is_measured(), "o tamanho é medido, não declarado");
    assert_eq!(gen2.measured_page, Some(MAGNETIC_PAGE_BYTES));
    assert_eq!(MAGNETIC_PAGE_BYTES, 64);
    assert_eq!(MAGNETIC_PAGES, 38, "2+4+4+4+4+4+8+2+2+2+2 páginas");
    assert_eq!(gen2.len, ROYUAN_MAGNETIC);
    assert_eq!(gen2.len, 2432);
    assert_eq!(gen2.write_opcode(), Some(0x65));
    let reads: Vec<u8> = gen2
        .opcodes
        .iter()
        .filter(|op| op.direction == epomaker_ops::OpDirection::Read)
        .map(|op| op.code)
        .collect();
    assert_eq!(reads, vec![0xE5]);

    // Última da ordem canônica, para não deslocar o índice das outras.
    assert_eq!(REGIONS.last(), Some(&RegionKind::Magnetic));
    assert_eq!(RegionKind::Magnetic.index(), 6);
    assert_eq!(RegionKind::Settings.index(), 5);

    // As famílias sem o bloco medido o declaram fora, com motivo.
    for family in [
        BoardFamily::RoyuanYc500,
        BoardFamily::Via,
        BoardFamily::Ruilianwei,
    ] {
        let spec = provider(family)
            .regions()
            .into_iter()
            .find(|spec| spec.kind == RegionKind::Magnetic)
            .expect("toda família lista a região");
        match spec.status {
            RegionStatus::Unsupported { reason } => assert!(!reason.is_empty()),
            RegionStatus::Supported => panic!("{} não pode declarar bloco magnético", family.name()),
        }
    }
}

#[test]
fn capture_keeps_the_pages_as_they_came_and_restore_replays_them() {
    let prov = provider(BoardFamily::RoyuanGen2);
    let board = block();
    let mut dev = MagneticFake::new(Some(board.clone()));

    let backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "antes").unwrap();
    let dump = backup.region(RegionKind::Magnetic).expect("região magnética");
    assert_eq!(dump.status, RegionStatus::Supported);
    assert_eq!(dump.bytes, board, "as páginas vão para o arquivo como vieram");
    assert_eq!(
        dump.bytes.len(),
        dev.block.as_ref().unwrap().len(),
        "o tamanho registrado no arquivo é o medido na placa"
    );
    assert_eq!(
        dump.bytes.len() % MAGNETIC_PAGE_BYTES,
        0,
        "o tamanho medido é um número inteiro de páginas"
    );

    // Edição simulada do ponto de acionamento: um byte por página.
    let mut edited = board.clone();
    for page in 0..MAGNETIC_PAGES {
        let at = page * MAGNETIC_PAGE_BYTES + 3;
        edited[at] ^= 0x5A;
    }
    dev.block = Some(edited.clone());
    assert_ne!(dev.block.as_ref().unwrap(), &board);

    let report = restore_region_backup_report(&mut dev, prov.as_ref(), &backup).unwrap();
    let line = report.line(RegionKind::Magnetic).expect("linha da magnética");
    assert_eq!(line.outcome, RegionRestore::Restored);
    assert_eq!(line.bytes, ROYUAN_MAGNETIC);
    assert!(line.writes > 0);
    assert_eq!(dev.block.as_ref().unwrap(), &board, "restore byte a byte");

    // E o estado final é o do arquivo, não uma aproximação: uma nova captura
    // é igual à primeira.
    let after = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "depois").unwrap();
    assert_eq!(after.region(RegionKind::Magnetic).unwrap().bytes, board);
}

#[test]
fn a_board_without_the_block_leaves_the_region_out_instead_of_zeros() {
    let prov = provider(BoardFamily::RoyuanGen2);
    let mut dev = RegionSim::new(BoardFamily::RoyuanGen2);
    let backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "sem bloco").unwrap();
    assert!(
        backup.region(RegionKind::Magnetic).is_none(),
        "sem resposta não há bloco: nada de zeros no arquivo"
    );

    let report = restore_region_backup_report(&mut dev, prov.as_ref(), &backup).unwrap();
    // Região que o arquivo não declara não entra no restore: sem linha, e
    // nunca como restaurada.
    assert!(report.line(RegionKind::Magnetic).is_none());
    assert_eq!(report.skipped(), 0);
    assert_eq!(report.restored(), 5);
    assert_eq!(report.unverifiable().len(), 0);
}

#[test]
fn an_old_schema_file_opens_and_restores_without_the_region() {
    assert_eq!(REGION_SCHEMA, 3);
    assert_eq!(REGION_SCHEMA_MIN, 2);

    let prov = provider(BoardFamily::RoyuanGen2);
    let board = block();
    let mut dev = MagneticFake::new(Some(board.clone()));
    let mut backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "novo").unwrap();
    assert!(backup.region(RegionKind::Magnetic).is_some());

    // Simula o arquivo v2: schema antigo e sem a região.
    backup.schema = REGION_SCHEMA_MIN;
    backup.regions.retain(|dump| dump.kind != RegionKind::Magnetic);
    let json = serde_json::to_vec_pretty(&backup).unwrap();
    let path = std::env::temp_dir().join(format!(
        "epomaker-magnetic-v2-{}.epbk.json",
        std::process::id()
    ));
    std::fs::write(&path, &json).unwrap();

    let loaded = RegionBackup::load(&path).expect("arquivo v2 continua abrindo");
    assert_eq!(loaded.schema, REGION_SCHEMA_MIN);
    loaded.verify_matches(prov.as_ref()).expect("grade v2 aceita");

    let report = restore_region_backup_report(&mut dev, prov.as_ref(), &loaded).unwrap();
    assert!(
        report.line(RegionKind::Magnetic).is_none(),
        "região ausente no arquivo não é restaurada nem some como sucesso"
    );
    assert_eq!(report.unverifiable().len(), 0);
    assert_eq!(report.restored(), 5);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_newer_schema_is_refused_with_a_clear_message() {
    let mut backup = RegionBackup::capture(
        &mut MagneticFake::new(Some(block())),
        provider(BoardFamily::RoyuanGen2).as_ref(),
        identity(),
        "futuro",
    )
    .unwrap();
    backup.schema = REGION_SCHEMA + 1;
    let error = backup.check_schema().expect_err("schema do futuro é recusado");
    assert!(error.contains("mais novo que o suportado"), "{error}");
    assert!(error.contains("atualize a ferramenta"), "{error}");

    backup.schema = 1;
    let error = backup.check_schema().expect_err("v1 continua recusado");
    assert!(error.contains("não é suportado"), "{error}");
}

/// Um leitor do schema 2, como o código anterior à região magnética: seis
/// variantes de região, nada de `magnetic`.
#[derive(serde::Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
enum LegacyRegionKind {
    Identity,
    KeymapLayers,
    Lighting,
    Macros,
    PerKeyLighting,
    Settings,
}

#[derive(serde::Deserialize, Debug)]
#[allow(dead_code)]
struct LegacyDump {
    kind: LegacyRegionKind,
    status: serde_json::Value,
    bytes: Vec<u8>,
}

#[derive(serde::Deserialize, Debug)]
#[allow(dead_code)]
struct LegacyBackup {
    schema: u32,
    family: serde_json::Value,
    scope: String,
    identity: serde_json::Value,
    note: String,
    regions: Vec<LegacyDump>,
}

#[test]
fn a_new_file_fails_in_an_old_reader_with_the_region_named() {
    let backup = RegionBackup::capture(
        &mut MagneticFake::new(Some(block())),
        provider(BoardFamily::RoyuanGen2).as_ref(),
        identity(),
        "novo formato",
    )
    .unwrap();
    assert_eq!(backup.schema, REGION_SCHEMA);
    let json = serde_json::to_vec(&backup).unwrap();

    // O leitor antigo não conhece o valor `magnetic`: a mensagem do serde
    // nomeia a variante, em vez de decodificar bytes errados.
    let error = serde_json::from_slice::<LegacyBackup>(&json)
        .expect_err("leitor v2 não lê a região nova");
    let text = error.to_string();
    assert!(
        text.contains("magnetic"),
        "a mensagem tem de nomear a região: {text}"
    );

    // E um arquivo do schema 2 ainda é lido por esse mesmo leitor: o
    // upgrade é de mão única, de propósito.
    let mut old = backup.clone();
    old.schema = REGION_SCHEMA_MIN;
    old.regions.retain(|dump| dump.kind != RegionKind::Magnetic);
    let legacy_json = serde_json::to_vec(&old).unwrap();
    serde_json::from_slice::<LegacyBackup>(&legacy_json)
        .expect("o formato antigo continua legível pelo leitor antigo");
}

#[test]
fn a_region_declared_but_not_supported_by_the_board_is_skipped() {
    let prov = provider(BoardFamily::RoyuanGen2);
    let board = block();
    let mut writer = MagneticFake::new(Some(board.clone()));
    let backup = RegionBackup::capture(&mut writer, prov.as_ref(), identity(), "com bloco").unwrap();
    let dump = backup.region(RegionKind::Magnetic).unwrap().clone();
    assert_eq!(dump.bytes, board);

    // Mesma família, mesma grade, placa sem o bloco: o arquivo declara a
    // região, a placa não a tem.
    let mut reader = MagneticFake::new(None);
    assert!(!reader.supports_region(RegionKind::Magnetic));
    let report = restore_region_backup_report(&mut reader, prov.as_ref(), &backup).unwrap();
    let line = report.line(RegionKind::Magnetic).expect("linha da magnética");
    match &line.outcome {
        RegionRestore::Skipped { reason } => {
            assert!(reason.contains("não suportada por esta placa"), "{reason}")
        }
        other => panic!("região não suportada tem de ser pulada, veio {other:?}"),
    }
    assert_eq!(line.writes, 0);
    assert_eq!(reader.magnetic_writes, 0, "nada foi escrito no bloco");
    assert!(
        !report
            .verdict()
            .contains("magnetic restaurada"),
        "pulada não aparece como sucesso"
    );
    assert!(report.line(RegionKind::Magnetic).unwrap().outcome != RegionRestore::Restored);
}

#[test]
fn a_measured_blob_must_be_whole_pages() {
    let prov = provider(BoardFamily::RoyuanGen2);

    // 21 páginas inteiras: aceito, e o tamanho registrado é o medido.
    let short = block()[..21 * MAGNETIC_PAGE_BYTES].to_vec();
    let mut dev = MagneticFake::new(Some(short.clone()));
    let backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "21 páginas").unwrap();
    let dump = backup.region(RegionKind::Magnetic).unwrap();
    assert_eq!(dump.bytes.len(), short.len());
    assert_eq!(dump.bytes, short);
    backup.verify_matches(prov.as_ref()).expect("medida dentro do teto");

    // Blob cortado no meio de uma página não é medição: a região fica ausente.
    let mut dev = MagneticFake::new(Some(block()[..100].to_vec()));
    let backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "cortado").unwrap();
    assert!(backup.region(RegionKind::Magnetic).is_none());
}

#[test]
fn the_region_survives_a_save_and_load_round_trip() {
    let prov = provider(BoardFamily::RoyuanGen2);
    let board = block();
    let mut dev = MagneticFake::new(Some(board.clone()));
    let backup = RegionBackup::capture(&mut dev, prov.as_ref(), identity(), "disco").unwrap();

    let path = std::env::temp_dir().join(format!(
        "epomaker-magnetic-save-{}.epbk.json",
        std::process::id()
    ));
    backup.save(&path).expect("grava e relê com o mesmo digest");
    let loaded = RegionBackup::load(&path).unwrap();
    assert_eq!(loaded.schema, REGION_SCHEMA);
    assert_eq!(loaded.digest(), backup.digest());
    let dump: &RegionDump = loaded.region(RegionKind::Magnetic).unwrap();
    assert_eq!(dump.bytes, board);

    // O restore do arquivo relido devolve o mesmo estado.
    let report = restore_region_backup(&mut dev, prov.as_ref(), &loaded).unwrap();
    assert!(report >= 5);
    assert_eq!(dev.block.as_ref().unwrap(), &board);
    let _ = std::fs::remove_file(&path);
}
