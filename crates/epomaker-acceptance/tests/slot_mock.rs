//! O fluxo `slot` contra um fio em memória.
//!
//! Aqui não há HID: o objetivo é exercitar a lógica do proof (imagens, escrita
//! única, leitura de volta, restore) e a recusa do `verify` quando a leitura de
//! volta não bate. O caminho real (`hidapi` → hidraw) é o teste de uhid.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use epomaker_acceptance::board;
use epomaker_acceptance::proof::{self, DeviceKind, DeviceSection, Proof, Verdict};
use epomaker_acceptance::run::Outcome;
use epomaker_acceptance::slot::{self, ReadGeometry, SlotConfig, Wire};
use epomaker_registry::Registry;
use royuan_codec::{Family, KeySlot, LayerKind};

const REPORT_LEN: usize = 64;
const BIN: &str = env!("CARGO_BIN_EXE_epomaker-accept");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epomaker-slot-mock-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

/// Um teclado em memória com a geometria de leitura de cada família.
struct MemoryWire {
    family: Family,
    /// 8 perfis × 512 bytes (camada base).
    keymap: Vec<u8>,
    /// `true` aplica a escrita; `false` deixa o valor onde estava.
    write_lands: bool,
    /// Corrompe um byte fora do slot quando uma escrita chega.
    clobber: Option<(usize, u8)>,
    /// Falha a primeira leitura depois da escrita (o caso do eco/stale).
    arm_fail_after_write: bool,
    fail_next_read: bool,
    writes: usize,
}

impl MemoryWire {
    fn new(family: Family) -> Self {
        let mut keymap = vec![0u8; 8 * 512];
        for profile in 0..8 {
            for slot in 0..128usize {
                let usage = 0x04 + (slot % 0x60) as u8;
                let offset = profile * 512 + slot * 4;
                keymap[offset..offset + 4].copy_from_slice(&KeySlot::Hid { usage }.encode());
            }
        }
        Self {
            family,
            keymap,
            write_lands: true,
            clobber: None,
            arm_fail_after_write: false,
            fail_next_read: false,
            writes: 0,
        }
    }

    fn failing() -> Self {
        let mut wire = Self::new(Family::Gen2);
        wire.write_lands = false;
        wire
    }

    fn slot(&self, profile: u8, slot: u8) -> [u8; 4] {
        let offset = profile as usize * 512 + slot as usize * 4;
        let mut out = [0u8; 4];
        out.copy_from_slice(&self.keymap[offset..offset + 4]);
        out
    }
}

impl Wire for MemoryWire {
    fn family(&self) -> Family {
        self.family
    }

    fn identify(&mut self) -> Result<[u8; REPORT_LEN], String> {
        let mut reply = [0u8; REPORT_LEN];
        reply[..8].copy_from_slice(&[0x8F, 0x31, 0x51, 0x50, 0x56, 0x01, 0x00, 0x00]);
        Ok(reply)
    }

    fn read_page(&mut self, profile: u8, page: u8) -> Result<[u8; REPORT_LEN], String> {
        if self.fail_next_read {
            self.fail_next_read = false;
            return Err("a página voltou como eco do pedido".to_string());
        }
        let geometry = ReadGeometry::of(self.family);
        let start = profile as usize * 512 + page as usize * geometry.width;
        let mut reply = [0u8; REPORT_LEN];
        match self.family {
            Family::Gen2 => {
                reply.copy_from_slice(&self.keymap[start..start + geometry.width]);
            }
            Family::Yc500 => {
                reply[0] = self.family.keymap_get();
                reply[1] = profile;
                reply[2] = self.family.bulk_sentinel();
                reply[3] = 1;
                reply[4] = page;
                let payload = &self.keymap[start..start + geometry.width];
                reply[8..8 + payload.len()].copy_from_slice(payload);
            }
        }
        Ok(reply)
    }

    fn write_slot(
        &mut self,
        profile: u8,
        slot: u8,
        value: [u8; 4],
        _commit: bool,
    ) -> Result<(), String> {
        self.writes += 1;
        if self.arm_fail_after_write {
            self.fail_next_read = true;
            self.arm_fail_after_write = false;
        }
        if self.write_lands {
            let offset = profile as usize * 512 + slot as usize * 4;
            self.keymap[offset..offset + 4].copy_from_slice(&value);
        }
        if let Some((offset, byte)) = self.clobber {
            self.keymap[offset] = byte;
        }
        Ok(())
    }
}

fn fixture_device() -> DeviceSection {
    // Fixture claramente virtual: este fio não é hardware e o proof não pode
    // dizer que é.
    DeviceSection {
        kind: DeviceKind::Virtual,
        node: Some("/dev/hidraw0".to_string()),
        sysfs: Some("/sys/devices/virtual/misc/uhid/0003:3151:5056.0001".to_string()),
        driver: Some("hid-generic".to_string()),
        evidence: vec!["fio em memória do teste".to_string()],
    }
}

fn run(wire: &mut MemoryWire, dir: &std::path::Path) -> (Outcome, Proof) {
    let registry = Registry::embedded();
    let (vendor_id, product_id) = match wire.family {
        Family::Yc500 => (0x3151, 0x5056),
        Family::Gen2 => (0x3151, 0x4015),
    };
    let resolution =
        board::resolve(&registry, vendor_id, product_id, None).expect("placa do catálogo");
    let mut cfg = SlotConfig::new(true);
    cfg.proof_path = dir.join("board.proof.json");
    cfg.backup_path = dir.join("board.keymap.bin");
    cfg.portable_path = dir.join("board.epbak");
    let outcome = slot::execute(
        wire,
        &resolution.board,
        &resolution.candidates,
        &fixture_device(),
        &cfg,
    )
    .expect("execução");
    let proof = outcome.proof().expect("proof").clone();
    proof.write(&cfg.proof_path).expect("gravar proof");
    (outcome, proof)
}

#[test]
fn a_slot_past_the_first_page_reads_the_right_bytes_of_the_layer() {
    // O slot 20 mora na página 1 (16 slots por página), offset 16. O valor
    // "antes" tem de vir do offset 80 da camada, não do offset 16 da página.
    let dir = scratch("page-one");
    let mut wire = MemoryWire::new(Family::Gen2);
    let expected = wire.slot(0, 20);
    let mut cfg = SlotConfig::new(true);
    let (outcome, proof) = {
        let registry = Registry::embedded();
        let resolution = board::resolve(&registry, 0x3151, 0x4015, None).expect("gen2");
        cfg.slot = 20;
        cfg.proof_path = dir.join("board.proof.json");
        cfg.backup_path = dir.join("board.keymap.bin");
        cfg.portable_path = dir.join("board.epbak");
        let outcome = slot::execute(
            &mut wire,
            &resolution.board,
            &resolution.candidates,
            &fixture_device(),
            &cfg,
        )
        .expect("execução");
        let proof = outcome.proof().expect("proof").clone();
        (outcome, proof)
    };
    assert!(matches!(outcome, Outcome::Passed(_)), "{outcome:?}");
    let write = &proof.writes[0];
    assert_eq!(write.page, 1);
    assert_eq!(write.offset_in_page, 16);
    assert_eq!(write.before, expected.to_vec(), "o antes vem da camada, não da página");
    assert_ne!(write.before, write.probe);
    assert_eq!(write.read_back, write.probe);
    assert_eq!(write.restored, write.before);
}

#[test]
fn a_gen2_round_trip_produces_a_proof_that_verifies() {
    let dir = scratch("gen2-ok");
    let mut wire = MemoryWire::new(Family::Gen2);
    let before = wire.slot(0, 12);
    let (outcome, proof) = run(&mut wire, &dir);

    assert!(matches!(outcome, Outcome::Passed(_)), "{outcome:?}");
    assert_eq!(proof.result, Verdict::Pass);
    assert!(proof::verify(&proof).is_empty(), "{:?}", proof::verify(&proof));

    // A imagem é a camada base inteira: 8 perfis × 8 páginas × 64 bytes.
    assert_eq!(proof.initial_image.bytes, 8 * 8 * 64);
    assert_eq!(proof.initial_image.sha256, proof.final_image.sha256);
    assert_eq!(proof.snapshot.gets, 64);
    assert_eq!(proof.snapshot.answered, 64);
    assert!(proof.snapshot.unanswered.is_empty());

    // Exatamente uma escrita, com leitura de volta e restore.
    assert_eq!(proof.writes.len(), 1);
    let write = &proof.writes[0];
    assert_eq!(write.opcode, 0x0A, "escrita de slot do gen2");
    assert_eq!(write.profile, 0);
    assert_eq!(write.slot, 12);
    assert_eq!(write.page, 0, "slot 12 mora na página 0 da leitura");
    assert_eq!(write.offset_in_page, 48);
    assert_eq!(write.before, before.to_vec());
    assert_ne!(write.before, write.probe);
    assert_eq!(write.read_back, write.probe);
    assert_eq!(write.read_back_status, "match");
    assert_eq!(write.restored, write.before);
    assert_eq!(write.restore_status, "match");
    assert_eq!(write.byte_delta, 1);

    assert_eq!(proof.opcodes_used, vec![0x8F, 0x8A, 0x0A]);
    assert!(proof.invariant.initial_equals_final);
    assert!(proof.invariant.single_write);
    assert_eq!(proof.invariant.writes, 1);
    assert_eq!(proof.invariant.writes_read_back, 1);

    // O teclado em memória voltou ao valor inicial.
    assert_eq!(wire.slot(0, 12), before);
    assert_eq!(wire.writes, 2, "uma escrita e um restore, nada mais");

    // O backup existe e relê com o mesmo digest.
    let raw = fs::read(dir.join("board.keymap.bin")).expect("backup cru");
    assert_eq!(raw.len(), 8 * 8 * 64);
    assert!(dir.join("board.epbak").exists());
    assert!(!proof.backup.sha256.is_empty());
    assert!(!proof.backup.portable_sha256.is_empty());
}

#[test]
fn a_read_back_that_does_not_bring_the_value_is_rejected_by_verify() {
    let dir = scratch("diverged");
    let mut wire = MemoryWire::failing();
    let (outcome, proof) = run(&mut wire, &dir);

    assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
    assert_eq!(proof.result, Verdict::Fail);
    assert_eq!(proof.writes[0].read_back_status, "diverged");
    assert_ne!(proof.writes[0].read_back, proof.writes[0].probe);

    let problems = proof::verify(&proof);
    assert!(
        problems.iter().any(|problem| problem.code == "write-read-back"),
        "{problems:?}"
    );

    // E o caminho de disco: `verify` sai com 1 e nomeia o problema.
    let output = Command::new(BIN)
        .args(["verify", &dir.join("board.proof.json").display().to_string()])
        .output()
        .expect("verify");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("write-read-back"), "{stdout}");
}

#[test]
fn a_read_back_that_cannot_be_read_still_restores_and_fails_the_proof() {
    // Eco/stale na leitura de volta: o harness não pode desistir sem restaurar.
    let dir = scratch("unread");
    let mut wire = MemoryWire::new(Family::Gen2);
    let before = wire.slot(0, 12);
    wire.arm_fail_after_write = true;
    let (outcome, proof) = run(&mut wire, &dir);

    assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
    let write = &proof.writes[0];
    assert_eq!(write.read_back_status, "unread");
    assert!(write.read_back.is_empty());
    assert_eq!(write.restore_status, "match");
    assert_eq!(write.restored, before.to_vec());
    assert_eq!(wire.slot(0, 12), before, "o valor original voltou");
    assert!(proof::verify(&proof)
        .iter()
        .any(|problem| problem.code == "write-read-back"));
}

#[test]
fn a_write_that_changes_another_byte_fails_the_initial_final_invariant() {
    let dir = scratch("touched");
    let mut wire = MemoryWire::new(Family::Gen2);
    // A escrita do slot 12 também mexe no byte 5 do slot 20: o "restore" só
    // devolve o slot tocado, então a imagem final não fecha.
    wire.clobber = Some((20 * 4, 0x7F));
    let (outcome, proof) = run(&mut wire, &dir);

    assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
    assert_eq!(proof.result, Verdict::Fail);
    assert_ne!(proof.initial_image.sha256, proof.final_image.sha256);
    let problems = proof::verify(&proof);
    assert!(
        problems.iter().any(|problem| problem.code == "initial-final"),
        "{problems:?}"
    );
}

#[test]
fn every_family_geometry_reads_its_own_page_grid() {
    for (family, bytes) in [(Family::Gen2, 8 * 8 * 64), (Family::Yc500, 8 * 9 * 56)] {
        let mut wire = MemoryWire::new(family);
        let dir = scratch(&format!("geom-{}", family.name()));
        let (_, proof) = run(&mut wire, &dir);
        assert_eq!(proof.initial_image.bytes, bytes, "{}", family.name());
        assert_eq!(proof.snapshot.gets, proof.backup.pages);
        assert_eq!(proof.snapshot.answered, proof.snapshot.gets);
        assert_eq!(
            proof.initial_image.sha256, proof.final_image.sha256,
            "{}",
            family.name()
        );
    }
}

#[test]
fn a_slot_the_family_does_not_transmit_is_refused_before_writing() {
    let dir = scratch("unaddressable");
    let mut wire = MemoryWire::new(Family::Yc500);
    let registry = Registry::embedded();
    let resolution = board::resolve(&registry, 0x3151, 0x5056, None).expect("yc500");
    let mut cfg = SlotConfig::new(true);
    cfg.slot = 126;
    cfg.proof_path = dir.join("board.proof.json");
    cfg.backup_path = dir.join("board.keymap.bin");
    cfg.portable_path = dir.join("board.epbak");
    let outcome = slot::execute(
        &mut wire,
        &resolution.board,
        &resolution.candidates,
        &fixture_device(),
        &cfg,
    )
    .expect("execução");
    assert!(matches!(outcome, Outcome::Refused(_)), "{outcome:?}");
    assert_eq!(wire.writes, 0, "nada pode ir ao fio");
    assert!(!dir.join("board.proof.json").exists());
}

#[test]
fn the_layer_name_is_the_base_one() {
    assert_eq!(
        epomaker_acceptance::identify::layer_name(LayerKind::Base),
        "base"
    );
}
