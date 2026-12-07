//! O subcomando `magnetic` pelo código e pelo binário.
//!
//! A lógica de leitura/plano/escrita roda aqui dentro, com o firmware falso de
//! [`epomaker_cli::magnetic_cmd::SimMagnetic`] e com canais que falham ou
//! corrompem de propósito. O binário é exercitado com `EPOMAKER_SIM=1` e com as
//! variações `EPOMAKER_SIM_MAGNETIC_*`. Nenhum teste abre HID nem pede `--yes`
//! contra hardware real.
//!
//! O contrato que estes testes guardam: **nenhum plano nasce sem base lida**, e
//! **nenhum frame difere do lido fora dos bytes da tecla alvo**.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use epomaker_cli::magnetic_cmd::{
    block_from_region_blob, field_payload_from_blob, load_magnetic_backup, parse_mm,
    plan_from_capture, render_plan, render_read, render_verdict, verify, write_with_backup,
    Capture, Change, MagneticCmdError, MagneticIo, MagneticSession, SimMagnetic, Verdict,
};
use epomaker_ops::{RegionKind, RegionStatus};
use epomaker_registry::{Family as RegistryFamily, Registry};
use royuan_codec::{MagneticBlock, MagneticError, MagneticField, MagneticModel, Report};

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

// ------------------------------------------------------------------ helpers

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "epomaker-magnetic-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

fn model() -> MagneticModel {
    MagneticModel::HE65_V2
}

/// Um par USB cujo catálogo resolve para gen2 e que declara eixo magnético.
fn magnetic_pair() -> (String, String) {
    static PAIR: OnceLock<(String, String)> = OnceLock::new();
    let pair = PAIR.get_or_init(|| {
        let registry = Registry::embedded();
        let mut candidates: Vec<(u16, u16)> = Vec::new();
        for device in registry.devices() {
            if device.family() != RegistryFamily::RoyuanGen2 {
                continue;
            }
            if !registry
                .model_configs(device.vendor_id, device.product_id)
                .iter()
                .any(|config| config.magnetic_axis)
            {
                continue;
            }
            candidates.push((device.vendor_id, device.product_id));
            if let (Some(vid), Some(pid)) =
                (device.wireless_vendor_id, device.wireless_product_id)
            {
                candidates.push((vid, pid));
            }
        }
        candidates.sort_unstable();
        candidates.dedup();
        let (vid, pid) = candidates
            .first()
            .copied()
            .expect("o catálogo não tem nenhum gen2 com eixo magnético");
        (format!("{vid:04x}"), format!("{pid:04x}"))
    });
    pair.clone()
}

fn run(dir: &Path, sim: bool, args: &[&str]) -> (i32, String, String) {
    let mut command = Command::new(BIN);
    command.env("EPOMAKER_LANG", "pt-BR");
    command.env("EPOMAKER_BACKUP_DIR", dir);
    if sim {
        command.env("EPOMAKER_SIM", "1");
    } else {
        command.env_remove("EPOMAKER_SIM");
    }
    command.env_remove("EPOMAKER_SIM_MAGNETIC_STUCK");
    command.env_remove("EPOMAKER_SIM_MAGNETIC_EMPTY");
    command.env_remove("EPOMAKER_SIM_MAGNETIC_FAIL");
    command.env_remove("EPOMAKER_SIM_FAMILY");
    let output = command.args(args).output().expect("executar epomaker");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn run_with(dir: &Path, extra: &[(&str, &str)], args: &[&str]) -> (i32, String, String) {
    let mut command = Command::new(BIN);
    command.env("EPOMAKER_LANG", "pt-BR");
    command.env("EPOMAKER_BACKUP_DIR", dir);
    command.env("EPOMAKER_SIM", "1");
    for (key, value) in extra {
        command.env(key, value);
    }
    let output = command.args(args).output().expect("executar epomaker");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn travel_change(mm: f32) -> Vec<Change> {
    vec![Change {
        field: MagneticField::Travel,
        mm,
    }]
}

/// A placa medida: 126 teclas com travel 2.00 mm (200 counts) e 126/127 com a
/// sentinela `0xFFFF` — o estado exato do bug.
fn measured_sim() -> SimMagnetic {
    let model = model();
    let mut sim = SimMagnetic::new(model);
    for key in 0..126u16 {
        sim.set_count(MagneticField::Travel, key, 200);
    }
    sim.set_count(MagneticField::Travel, 126, u16::MAX);
    sim.set_count(MagneticField::Travel, 127, u16::MAX);
    sim
}

fn capture_of(sim: SimMagnetic) -> Capture {
    MagneticSession::new(sim, model())
        .capture()
        .expect("captura da base")
}

/// O count de uma tecla no payload de um frame `0x65` (56 bytes, 28 por página).
fn frame_count(frame: &Report, key: u16) -> u16 {
    let page = frame[3] as usize;
    let offset = key as usize - page * 28;
    u16::from_le_bytes([frame[8 + offset * 2], frame[9 + offset * 2]])
}

/// Canal que anota a ordem: o backup tem de existir no instante do primeiro
/// frame.
struct OrderIo {
    sim: SimMagnetic,
    backup: PathBuf,
    backup_present_at_write: Vec<bool>,
    pauses: Vec<Duration>,
}

impl MagneticIo for OrderIo {
    fn read_page(&mut self, sub: u8, page: u8) -> Result<Report, String> {
        self.sim.read_page(sub, page)
    }

    fn write_frame(&mut self, frame: &Report) -> Result<(), String> {
        self.backup_present_at_write.push(self.backup.exists());
        self.sim.write_frame(frame)
    }

    fn pause(&mut self, wait: Duration) {
        self.pauses.push(wait);
    }
}

/// Canal que lê bem até um orçamento de páginas e depois para de responder —
/// o timeout da releitura, sem precisar de hardware.
struct FlakyIo {
    sim: SimMagnetic,
    budget: usize,
    reads: usize,
}

impl MagneticIo for FlakyIo {
    fn read_page(&mut self, sub: u8, page: u8) -> Result<Report, String> {
        if self.reads >= self.budget {
            return Err("timeout: a placa parou de responder".to_string());
        }
        self.reads += 1;
        self.sim.read_page(sub, page)
    }

    fn write_frame(&mut self, frame: &Report) -> Result<(), String> {
        self.sim.write_frame(frame)
    }

    fn pause(&mut self, _wait: Duration) {}
}

/// Firmware que grava o frame e ainda estraga a tecla 5: a releitura mostra uma
/// tecla fora do plano alterada.
struct CorruptingIo {
    sim: SimMagnetic,
}

impl MagneticIo for CorruptingIo {
    fn read_page(&mut self, sub: u8, page: u8) -> Result<Report, String> {
        self.sim.read_page(sub, page)
    }

    fn write_frame(&mut self, frame: &Report) -> Result<(), String> {
        self.sim.write_frame(frame)?;
        self.sim.set_count(MagneticField::Travel, 5, 300);
        Ok(())
    }

    fn pause(&mut self, _wait: Duration) {}
}

// --------------------------------------------------------------- leitura

#[test]
fn read_decodes_travel_and_lift_in_millimetres() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let model = model();
    let mut session = MagneticSession::new(SimMagnetic::new(model), model);
    let reading = session.read_block().expect("leitura do bloco");

    let slot = reading.block.key(12).expect("tecla 12");
    assert_eq!(slot.travel_mm, Some(1.00));
    assert_eq!(slot.lift_mm, Some(1.20));
    assert_eq!(slot.rt_press_mm, None);
    assert_eq!(reading.pages_read, 20, "quatro páginas por campo, cinco campos");
    assert_eq!(runtime_fields(&reading.fields_read), "travel, lift, rt-press, rt-lift, dynamic");

    let lines = render_read(&reading, model, Some(12)).join("\n");
    assert!(lines.contains("precisão 0.01mm"), "{lines}");
    assert!(lines.contains("128 de 128 teclas"), "{lines}");
    assert!(lines.contains("1.00"), "{lines}");
    assert!(lines.contains("1.20"), "{lines}");
}

fn runtime_fields(fields: &[MagneticField]) -> String {
    fields
        .iter()
        .map(|field| epomaker_cli::magnetic_cmd::field_label(*field))
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn read_shows_the_measured_sentinel_as_a_dash_and_counts_it() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    // MEDIDO: a HE65 V2 devolve 0xFFFF na tecla 126 do sub 0 (655.35 mm crus).
    let model = model();
    let mut sim = SimMagnetic::new(model);
    sim.set_count(MagneticField::Travel, 126, u16::MAX);
    let mut session = MagneticSession::new(sim, model);
    let reading = session.read_block().expect("leitura com sentinela");

    assert_eq!(reading.block.key(126).unwrap().travel_mm, None);
    assert_eq!(reading.block.key(12).unwrap().travel_mm, Some(1.00));

    let text = render_read(&reading, model, Some(126)).join("\n");
    assert!(text.contains("126"), "{text}");
    assert!(text.contains('—'), "{text}");
    let summary = text.lines().last().unwrap();
    assert!(summary.contains("127 de 128 teclas com valor"), "{summary}");
    assert!(summary.contains("1 sem valor"), "{summary}");
    assert!(summary.contains("1 com sentinela"), "{summary}");
}

// ------------------------------------------------------------------ plano

#[test]
fn the_measured_case_changes_key_12_only_and_keeps_125_keys_and_both_sentinels() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    // O caso medido: base 200 counts em 126 teclas, alvo a tecla 12 para 120.
    let base = capture_of(measured_sim());
    let plan = plan_from_capture(&base, 12, &travel_change(1.20)).expect("plano");

    assert_eq!(plan.total_pages(), 1, "só a página 0 da tecla 12 muda");
    assert_eq!(plan.frames[0][3], 0);
    for key in 0..28u16 {
        let counts = frame_count(&plan.frames[0], key);
        if key == 12 {
            assert_eq!(counts, 120, "a tecla alvo é a única que muda");
        } else {
            assert_eq!(counts, 200, "tecla {key} tinha de ficar em 200");
        }
    }
    // As 125 outras teclas com valor continuam em 200; 126/127 continuam FFFF.
    let payload = field_payload_from_blob(&base.blob, model(), MagneticField::Travel).unwrap();
    for key in 0..128u16 {
        let at = key as usize * 2;
        let counts = u16::from_le_bytes([payload[at], payload[at + 1]]);
        match key {
            12 => assert_eq!(counts, 200, "a base lida é 200 na tecla alvo"),
            126 | 127 => assert_eq!(counts, u16::MAX, "sentinela preservada na {key}"),
            _ => assert_eq!(counts, 200),
        }
    }
}

#[test]
fn a_plan_changes_only_the_target_key_bytes_in_every_sent_frame() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let base = capture_of(measured_sim());
    let plan = plan_from_capture(&base, 12, &travel_change(1.20)).expect("plano");
    let before = field_payload_from_blob(&base.blob, model(), MagneticField::Travel).unwrap();

    for frame in &plan.frames {
        let start = frame[3] as usize * 56;
        let len = (before.len() - start).min(56);
        for offset in 0..len {
            let key = ((start + offset) / 2) as u16;
            let got = frame[8 + offset];
            if key == 12 {
                continue;
            }
            assert_eq!(
                got,
                before[start + offset],
                "byte {offset} da página {} mudou fora da tecla 12",
                frame[3]
            );
        }
        // Na tecla alvo, só os dois bytes dela podem diferir.
        let at = 8 + (12 - frame[3] as usize * 28) * 2;
        let counts = u16::from_le_bytes([frame[at], frame[at + 1]]);
        assert_eq!(counts, 120);
    }
}

#[test]
fn a_page_that_carries_a_sentinel_resends_it_byte_for_byte() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let base = capture_of(measured_sim());
    // Alvo na tecla 126, que mora na página 4 junto com a 127 (0xFFFF).
    let plan = plan_from_capture(&base, 126, &travel_change(2.00)).expect("plano");
    assert_eq!(plan.total_pages(), 1);
    assert_eq!(plan.frames[0][3], 4);
    assert_eq!(frame_count(&plan.frames[0], 126), 200, "2.00 mm explícito");
    assert_eq!(
        frame_count(&plan.frames[0], 127),
        u16::MAX,
        "a tecla 127 não lida sai byte a byte como 0xFFFF"
    );
}

#[test]
fn a_plan_never_comes_from_an_empty_read() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let base = capture_of(SimMagnetic::empty(model()));
    let error = plan_from_capture(&base, 12, &travel_change(1.20)).expect_err("base vazia");
    assert!(matches!(error, MagneticCmdError::NoBase(_)), "{error}");
    let text = error.to_string();
    assert!(text.contains("sem valor"), "{text}");
    assert!(text.contains("nenhum plano foi montado"), "{text}");
}

#[test]
fn a_plan_never_comes_from_a_failed_read() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let mut session = MagneticSession::new(SimMagnetic::new(model()).failing_reads(), model());
    let error = session.capture().expect_err("a leitura tem de falhar");
    assert!(matches!(error, MagneticCmdError::Io(_)), "{error}");
    assert_eq!(session.writes(), 0, "sem base, nenhum frame");
}

#[test]
fn a_field_that_came_back_all_sentinel_is_not_a_base() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let model = model();
    let mut sim = SimMagnetic::new(model);
    // rt-press inteiro em 0xFFFF: o campo não tem base, mesmo com travel lido.
    for key in 0..128u16 {
        sim.set_count(MagneticField::RtPress, key, u16::MAX);
    }
    let base = capture_of(sim);
    let error = plan_from_capture(
        &base,
        12,
        &[Change {
            field: MagneticField::RtPress,
            mm: 1.4,
        }],
    )
    .expect_err("campo vazio");
    assert!(matches!(error, MagneticCmdError::NoBase(_)), "{error}");
    assert!(error.to_string().contains("veio vazio"), "{error}");
}

#[test]
fn plan_writes_an_unread_key_only_when_the_value_is_explicit() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let base = capture_of(measured_sim());
    let plan = plan_from_capture(&base, 126, &travel_change(2.00)).expect("plano explícito");
    let text = render_plan(&plan, "leitura da placa").join("\n");
    assert!(text.contains("não lida"), "{text}");
    assert!(text.contains("base  : leitura da placa"), "{text}");
    assert_eq!(plan.total_pages(), 1);
}

#[test]
fn plan_from_a_read_base_sends_only_the_page_of_the_target() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let base = capture_of(SimMagnetic::new(model()));
    let plan = plan_from_capture(&base, 12, &travel_change(1.40)).expect("plano");
    // A base tem travel 1.00 em todas as teclas; a 12 mora na página 0.
    assert_eq!(plan.total_pages(), 1, "só a página da tecla 12 difere");
    assert_eq!(plan.frames[0][3], 0);
    assert_eq!(frame_count(&plan.frames[0], 0), 100, "a tecla 0 fica em 1.00 mm");
    assert_eq!(frame_count(&plan.frames[0], 12), 140);
    assert_eq!(plan.rows[0].before_counts, Some(100));
    assert_eq!(plan.rows[0].after_counts, 140);

    let text = render_plan(&plan, "leitura da placa").join("\n");
    assert!(text.contains("140"), "o valor cru aparece: {text}");
    assert!(text.contains("65 00 01 00"), "o frame em hex: {text}");
    assert!(text.contains("base  : leitura da placa"), "{text}");
}

#[test]
fn plan_refuses_out_of_range_with_the_codec_message() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let base = capture_of(SimMagnetic::new(model()));
    let error = plan_from_capture(&base, 12, &travel_change(5.0)).expect_err("fora de faixa");
    let text = error.to_string();
    assert_eq!(text, "magnetic travel is 5.00 mm, outside 0.10..=4.00 mm");
    assert!(matches!(
        error,
        MagneticCmdError::Codec(MagneticError::Range { .. })
    ));
}

#[test]
fn plan_refuses_dead_zone_because_the_block_is_never_read_back() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let base = capture_of(SimMagnetic::new(model()));
    let error = plan_from_capture(
        &base,
        3,
        &[Change {
            field: MagneticField::DeadZone,
            mm: 0.2,
        }],
    )
    .expect_err("dead zone não é lida");
    assert!(matches!(error, MagneticCmdError::NotReadable { .. }));
    assert!(error.to_string().contains("deadZoneTravel"), "{error}");
}

#[test]
fn plan_refuses_a_key_outside_the_model() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let base = capture_of(SimMagnetic::new(model()));
    let error = plan_from_capture(&base, 200, &travel_change(1.2)).expect_err("tecla fora");
    assert!(error.to_string().contains("200"));
    assert!(error.to_string().contains("128"));
}

#[test]
fn millimetres_accept_the_suffix_and_reject_garbage() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    assert_eq!(parse_mm("1.20mm").unwrap(), 1.20);
    assert_eq!(parse_mm("1.20").unwrap(), 1.20);
    assert!(parse_mm("nan").is_err());
    assert!(parse_mm("alto").is_err());
}

// ---------------------------------------------------------------- escrita

#[test]
fn set_saves_the_backup_before_the_first_frame_and_verifies() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let model = model();
    let dir = scratch("set-order");
    let backup = dir.join("board.magnetic.epbk");
    let io = OrderIo {
        sim: SimMagnetic::new(model),
        backup: backup.clone(),
        backup_present_at_write: Vec::new(),
        pauses: Vec::new(),
    };
    let mut session = MagneticSession::new(io, model);

    let changes = vec![
        Change {
            field: MagneticField::Travel,
            mm: 1.20,
        },
        Change {
            field: MagneticField::Lift,
            mm: 1.40,
        },
    ];
    let outcome = write_with_backup(
        &mut session,
        12,
        &changes,
        epomaker_ops::BoardFamily::RoyuanGen2,
        epomaker_ops::RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
        &backup,
        |_plan, _bytes| {},
    )
    .expect("set");

    let io = session.io();
    assert!(!io.backup_present_at_write.is_empty());
    assert!(
        io.backup_present_at_write.iter().all(|seen| *seen),
        "o backup tem de existir no primeiro frame"
    );
    assert_eq!(outcome.frames_sent, 2, "uma página por campo alterado");
    // A captura espaça as 38 leituras em 30 ms; a escrita é o resto:
    // 10 ms antes de cada frame, 5 ms entre eles, 100 ms depois do último.
    let read_gap = Duration::from_millis(30);
    let read_pauses = io.pauses.iter().filter(|wait| **wait == read_gap).count();
    assert_eq!(read_pauses, 37, "38 páginas de captura = 37 intervalos");
    let write_pauses: Vec<Duration> = io
        .pauses
        .iter()
        .copied()
        .filter(|wait| *wait != read_gap)
        .collect();
    assert_eq!(
        write_pauses,
        vec![
            Duration::from_millis(10),
            Duration::from_millis(10),
            Duration::from_millis(5),
            Duration::from_millis(100),
        ]
    );

    let reading = session.read_block().expect("releitura");
    assert_eq!(
        verify(&outcome.plan, &outcome.capture, &reading.block),
        Verdict::Applied
    );
    assert_eq!(
        reading.block.key(12).unwrap().travel_mm,
        Some(1.20)
    );
    assert_eq!(reading.block.key(12).unwrap().lift_mm, Some(1.40));

    let (stored, blob) = load_magnetic_backup(&backup).expect("backup legível");
    assert_eq!(blob.len(), 2432, "38 páginas de 64 bytes");
    assert_eq!(stored.schema, 3);
    assert_eq!(stored.identity.vendor_id, 0x3151);
    let dump = stored.region(RegionKind::Magnetic).expect("região magnetic");
    assert_eq!(dump.status, RegionStatus::Supported);
    // O backup é o estado de ANTES: travel 1.00 na tecla 12.
    let before = block_from_region_blob(&dump.bytes, model).expect("blob decodifica");
    assert_eq!(before.key(12).unwrap().travel_mm, Some(1.00));
}

#[test]
fn set_that_starts_from_the_measured_block_keeps_the_other_keys_at_200() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let model = model();
    let dir = scratch("set-measured");
    let backup = dir.join("board.magnetic.epbk");
    let mut session = MagneticSession::new(measured_sim(), model);
    let outcome = write_with_backup(
        &mut session,
        12,
        &travel_change(1.20),
        epomaker_ops::BoardFamily::RoyuanGen2,
        epomaker_ops::RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
        &backup,
        |_plan, _bytes| {},
    )
    .expect("set");

    assert_eq!(outcome.frames_sent, 1, "uma página só");
    // Cada frame enviado só difere do lido nos dois bytes da tecla 12.
    let before = field_payload_from_blob(&outcome.capture.blob, model, MagneticField::Travel)
        .expect("payload do travel");
    for frame in &outcome.plan.frames {
        let start = frame[3] as usize * 56;
        for offset in 0..(before.len() - start).min(56) {
            if (start + offset) / 2 == 12 {
                continue;
            }
            assert_eq!(frame[8 + offset], before[start + offset]);
        }
    }
    let reading = session.read_block().expect("releitura");
    assert_eq!(
        verify(&outcome.plan, &outcome.capture, &reading.block),
        Verdict::Applied
    );
    assert_eq!(reading.block.key(12).unwrap().travel_mm, Some(1.20));
    assert_eq!(reading.block.key(11).unwrap().travel_mm, Some(2.00));
    assert_eq!(reading.block.key(125).unwrap().travel_mm, Some(2.00));
    assert_eq!(reading.block.key(126).unwrap().travel_mm, None);
}

#[test]
fn a_read_back_that_changes_another_key_is_a_loud_failure_with_the_list() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let model = model();
    let dir = scratch("collateral");
    let backup = dir.join("board.magnetic.epbk");
    let io = CorruptingIo {
        sim: measured_sim(),
    };
    let mut session = MagneticSession::new(io, model);
    let outcome = write_with_backup(
        &mut session,
        12,
        &travel_change(1.20),
        epomaker_ops::BoardFamily::RoyuanGen2,
        epomaker_ops::RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
        &backup,
        |_plan, _bytes| {},
    )
    .expect("set");

    let reading = session.read_block().expect("releitura");
    let verdict = verify(&outcome.plan, &outcome.capture, &reading.block);
    match &verdict {
        Verdict::Collateral { changes } => {
            assert!(
                changes.iter().any(|change| change.key == 5),
                "a tecla 5 tem de aparecer na lista: {changes:?}"
            );
        }
        other => panic!("veredito devia ser colateral, veio {other:?}"),
    }
    let line = render_verdict(&outcome.plan, &verdict, outcome.frames_sent);
    assert!(line.contains("FALHA"), "{line}");
    assert!(line.contains("tecla 5"), "{line}");
}

#[test]
fn a_stuck_firmware_is_reported_as_divergent_with_field_and_value() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let model = model();
    let dir = scratch("divergent");
    let backup = dir.join("board.magnetic.epbk");
    let mut session = MagneticSession::new(SimMagnetic::new(model).ignoring_writes(), model);
    let outcome = write_with_backup(
        &mut session,
        12,
        &travel_change(1.40),
        epomaker_ops::BoardFamily::RoyuanGen2,
        epomaker_ops::RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
        &backup,
        |_plan, _bytes| {},
    )
    .expect("set");

    let reading = session.read_block().expect("releitura");
    let verdict = verify(&outcome.plan, &outcome.capture, &reading.block);
    match &verdict {
        Verdict::Divergent { field, key, expected, read } => {
            assert_eq!(*field, MagneticField::Travel);
            assert_eq!(*key, 12);
            assert_eq!(*expected, 1.40);
            assert_eq!(*read, Some(1.00));
        }
        other => panic!("veredito devia ser divergente, veio {other:?}"),
    }
    let line = render_verdict(&outcome.plan, &verdict, outcome.frames_sent);
    assert!(line.contains("divergente"), "{line}");
    assert!(line.contains("travel"), "{line}");
    assert!(line.contains("1.40"), "{line}");
    assert!(line.contains("1.00"), "{line}");
}

#[test]
fn a_read_back_that_times_out_is_reported_as_timeout() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let model = model();
    let dir = scratch("timeout");
    let backup = dir.join("board.magnetic.epbk");
    // A captura lê 38 páginas; a releitura começa na 39 e falha ali.
    let io = FlakyIo {
        sim: SimMagnetic::new(model),
        budget: 38,
        reads: 0,
    };
    let mut session = MagneticSession::new(io, model);
    let outcome = write_with_backup(
        &mut session,
        12,
        &travel_change(1.30),
        epomaker_ops::BoardFamily::RoyuanGen2,
        epomaker_ops::RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
        &backup,
        |_plan, _bytes| {},
    )
    .expect("captura e escrita passaram");

    let error = session.read_block().expect_err("a releitura tem de falhar");
    let line = render_verdict(
        &outcome.plan,
        &Verdict::Timeout(error.to_string()),
        outcome.frames_sent,
    );
    assert!(line.contains("timeout"), "{line}");
    assert!(line.contains("não pôde ser conferido"), "{line}");
}

#[test]
fn a_capture_that_fails_writes_no_frame_and_no_plan() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let model = model();
    let dir = scratch("capture-fail");
    let backup = dir.join("board.magnetic.epbk");
    let mut session = MagneticSession::new(SimMagnetic::new(model).failing_reads(), model);
    let mut shown = false;
    let error = write_with_backup(
        &mut session,
        12,
        &travel_change(1.30),
        epomaker_ops::BoardFamily::RoyuanGen2,
        epomaker_ops::RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
        &backup,
        |_plan, _bytes| shown = true,
    )
    .expect_err("captura falhou");
    assert!(matches!(error, MagneticCmdError::Io(_)), "{error}");
    assert_eq!(session.io().writes.len(), 0, "nenhum frame com a captura falha");
    assert!(!backup.exists(), "sem captura não há backup");
    assert!(!shown, "o plano nem chega a ser mostrado");
}

#[test]
fn a_backup_without_the_magnetic_region_is_refused() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let dir = scratch("no-magnetic");
    let path = dir.join("other.epbk");
    let backup = epomaker_ops::RegionBackup {
        schema: 3,
        family: epomaker_ops::BoardFamily::RoyuanGen2,
        scope: "gen2".to_string(),
        identity: epomaker_ops::RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
        note: String::new(),
        regions: vec![],
    };
    backup.save(&path).expect("gravar");
    let error = load_magnetic_backup(&path).expect_err("sem região magnetic");
    assert!(error.to_string().contains("não tem a região magnetic"), "{error}");
}

// -------------------------------------------------------------------- CLI

#[test]
fn cli_plan_reads_the_board_and_prints_the_frames() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-plan");
    let (code, out, err) = run(
        &dir,
        true,
        &[
            "magnetic", "plan", &vid, &pid, "--family", "gen2", "--key", "12", "--travel",
            "1.20mm",
        ],
    );
    assert_eq!(code, 0, "plan com EPOMAKER_SIM: {out}\n{err}");
    assert!(out.contains("base  : leitura da placa"), "{out}");
    assert!(out.contains("65 00 01 00"), "frame em hex: {out}");
    assert!(out.contains("0x65"), "{out}");
    assert!(out.contains("120"), "{out}");
    assert!(out.contains("1.20 mm"), "{out}");
    assert!(
        fs::read_dir(&dir).expect("dir").next().is_none(),
        "plan não pode gravar backup"
    );
}

#[test]
fn cli_plan_says_when_it_used_an_explicit_backup_file() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-plan-file");
    // Um set simulado produz o arquivo de base.
    let (code, _out, err) = run(
        &dir,
        true,
        &[
            "magnetic", "set", &vid, &pid, "--family", "gen2", "--key", "12", "--travel",
            "1.20mm", "--yes",
        ],
    );
    assert_eq!(code, 0, "set simulado: {err}");
    let backup = dir.join(format!("{vid}-{pid}.magnetic.epbk"));
    let (code, out, err) = run(
        &dir,
        false,
        &[
            "magnetic",
            "plan",
            &vid,
            &pid,
            "--family",
            "gen2",
            "--key",
            "12",
            "--travel",
            "1.30mm",
            "--backup",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "plan por arquivo: {out}\n{err}");
    assert!(
        out.contains(&format!("base  : arquivo {}", backup.display())),
        "{out}"
    );
    assert!(!out.contains("base  : leitura da placa"), "{out}");
}

#[test]
fn cli_plan_refuses_a_base_file_that_does_not_exist() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-plan-missing");
    let missing = dir.join("nao-existe.epbk");
    let (code, out, err) = run(
        &dir,
        false,
        &[
            "magnetic",
            "plan",
            &vid,
            &pid,
            "--family",
            "gen2",
            "--key",
            "12",
            "--travel",
            "1.20mm",
            "--backup",
            &missing.to_string_lossy(),
        ],
    );
    assert_ne!(code, 0, "{out}");
    assert!(err.contains("não existe"), "{err}");
    assert!(!out.contains("frames 0x65"), "{out}");
}

#[test]
fn cli_plan_refuses_an_empty_read() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-plan-empty");
    let (code, out, err) = run_with(
        &dir,
        &[("EPOMAKER_SIM_MAGNETIC_EMPTY", "1")],
        &[
            "magnetic", "plan", &vid, &pid, "--family", "gen2", "--key", "12", "--travel",
            "1.20mm",
        ],
    );
    assert_ne!(code, 0, "leitura vazia não pode gerar plano: {out}");
    assert!(err.contains("nenhum plano foi montado"), "{err}");
    assert!(err.contains("sem valor"), "{err}");
    assert!(!out.contains("frames 0x65"), "{out}");
}

#[test]
fn cli_plan_refuses_a_read_that_fails() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-plan-fail");
    let (code, out, err) = run_with(
        &dir,
        &[("EPOMAKER_SIM_MAGNETIC_FAIL", "1")],
        &[
            "magnetic", "plan", &vid, &pid, "--family", "gen2", "--key", "12", "--travel",
            "1.20mm",
        ],
    );
    assert_ne!(code, 0, "{out}");
    assert!(err.contains("nenhum plano foi montado"), "{err}");
    assert!(!out.contains("frames 0x65"), "{out}");
}

#[test]
fn cli_plan_refuses_out_of_range_before_anything() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-range");
    let (code, _out, err) = run(
        &dir,
        true,
        &[
            "magnetic", "plan", &vid, &pid, "--family", "gen2", "--key", "12", "--travel", "9mm",
        ],
    );
    assert_ne!(code, 0);
    assert!(
        err.contains("magnetic travel is 9.00 mm, outside 0.10..=4.00 mm"),
        "{err}"
    );
}

#[test]
fn cli_set_without_yes_prints_the_live_plan_and_exits_two() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-no-yes");
    let backup = dir.join(format!("{vid}-{pid}.magnetic.epbk"));
    let (code, out, err) = run(
        &dir,
        true,
        &[
            "magnetic", "set", &vid, &pid, "--family", "gen2", "--key", "12", "--travel",
            "1.30mm",
        ],
    );
    assert_eq!(code, 2, "sem --yes: {out}\n{err}");
    assert!(out.contains("base  : leitura da placa"), "{out}");
    assert!(out.contains("65 00 01 00"), "{out}");
    assert!(!backup.exists(), "sem --yes nada é gravado");
}

#[test]
fn cli_set_applies_reads_back_and_keeps_a_magnetic_backup() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-set");
    let backup = dir.join(format!("{vid}-{pid}.magnetic.epbk"));
    let (code, out, err) = run(
        &dir,
        true,
        &[
            "magnetic", "set", &vid, &pid, "--family", "gen2", "--key", "12", "--travel",
            "1.20mm", "--yes",
        ],
    );
    assert_eq!(code, 0, "set: {out}\n{err}");
    assert!(out.contains("região magnetic"), "{out}");
    assert!(out.contains("base  : leitura da placa"), "{out}");
    assert!(out.contains("veredito: aplicado"), "{out}");
    assert!(backup.exists(), "backup magnético em disco");
    let backup = epomaker_ops::RegionBackup::load(&backup).expect("backup legível");
    assert!(backup.region(RegionKind::Magnetic).is_some());
    let dump = backup.region(RegionKind::Magnetic).unwrap();
    assert_eq!(dump.bytes.len(), 2432);
}

#[test]
fn cli_set_reports_divergence_and_fails_when_the_firmware_does_not_apply() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-divergent");
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .env("EPOMAKER_SIM", "1")
        .env("EPOMAKER_SIM_MAGNETIC_STUCK", "1")
        .env("EPOMAKER_BACKUP_DIR", &dir)
        .args([
            "magnetic", "set", &vid, &pid, "--family", "gen2", "--key", "12", "--travel",
            "1.40mm", "--yes",
        ])
        .output()
        .expect("executar epomaker");
    let code = output.status.code().unwrap_or(-1);
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_ne!(code, 0, "divergência tem de sair diferente de zero: {out}");
    assert!(out.contains("veredito: divergente"), "{out}");
    assert!(out.contains("travel"), "{out}");
}

#[test]
fn cli_read_json_reports_precision_and_key_count() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-json");
    let (code, out, err) = run(
        &dir,
        true,
        &[
            "magnetic", "read", &vid, &pid, "--family", "gen2", "--key", "12", "--json",
        ],
    );
    assert_eq!(code, 0, "{out}\n{err}");
    let json: serde_json::Value = serde_json::from_str(&out).expect("json");
    assert_eq!(json["precision"], serde_json::json!("0.01mm"));
    assert_eq!(json["keys"], serde_json::json!(128));
    assert_eq!(json["key"], serde_json::json!(12));
    assert_eq!(json["keys_read"][0]["travel"], serde_json::json!(1.0));
    assert_eq!(json["keys_read"][0]["index"], serde_json::json!(12));
}

#[test]
fn cli_refuses_a_board_without_a_magnetic_axis() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    // Um VIA do catálogo: família errada, recusa antes de abrir HID.
    let dir = scratch("cli-via");
    let (code, out, err) = run(&dir, false, &["magnetic", "read", "342d", "e489"]);
    assert_ne!(code, 0, "{out}");
    assert!(
        err.contains("não fala esse comando") && err.contains("nenhum frame foi enviado"),
        "{err}"
    );
}

#[test]
fn cli_restore_prints_the_plan_and_reuses_the_region_machine() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (vid, pid) = magnetic_pair();
    let dir = scratch("cli-restore");
    // Um set para produzir o arquivo.
    let (code, _out, err) = run(
        &dir,
        true,
        &[
            "magnetic", "set", &vid, &pid, "--family", "gen2", "--key", "12", "--travel",
            "1.20mm", "--yes",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let backup = dir.join(format!("{vid}-{pid}.magnetic.epbk"));

    let (code, out, err) = run(
        &dir,
        false,
        &[
            "magnetic",
            "restore",
            "--backup",
            &backup.to_string_lossy(),
            "--family",
            "gen2",
        ],
    );
    assert_eq!(code, 0, "dry-run: {out}\n{err}");
    assert!(out.contains("região magnetic: suportada"), "{out}");
    assert!(out.contains("dry-run: nada foi escrito"), "{out}");

    // Com --yes no backend simulado a região não é exposta: a máquina de
    // restore responde Skipped, não inventa escrita.
    let (code, out, err) = run(
        &dir,
        true,
        &[
            "magnetic",
            "restore",
            "--backup",
            &backup.to_string_lossy(),
            "--family",
            "gen2",
            "--yes",
        ],
    );
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("Skipped: 1"), "{out}");
    assert!(out.contains("Restored: 0"), "{out}");
    assert!(out.contains("pulada"), "{out}");
}

#[test]
fn cli_restore_refuses_a_backup_without_the_region() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let dir = scratch("cli-restore-empty");
    let path = dir.join("plain.epbk");
    let backup = epomaker_ops::RegionBackup {
        schema: 3,
        family: epomaker_ops::BoardFamily::RoyuanGen2,
        scope: "gen2".to_string(),
        identity: epomaker_ops::RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
        note: String::new(),
        regions: vec![],
    };
    backup.save(&path).expect("gravar");
    let (code, _out, err) = run(
        &dir,
        false,
        &[
            "magnetic",
            "restore",
            "--backup",
            &path.to_string_lossy(),
            "--family",
            "gen2",
        ],
    );
    assert_ne!(code, 0);
    assert!(err.contains("não tem a região magnetic"), "{err}");
}
