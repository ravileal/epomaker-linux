//! A sequência de aceitação, em uma função só, com o proof como saída.
//!
//! Ordem (nenhum passo pode ser reordenado):
//!
//! ```text
//! 0  identidade      0x8F responde? sem identidade não se escreve
//! 1  snapshot        todo GET documentado, buracos contados
//! 2  gate            buracos acima do limite → recusa, nada foi escrito
//! 3  backup          captura + grava + relê (o `apply` reabre e compara)
//! 4  backup portátil `epomaker-backup` versionado, decodificado de volta
//! 5  escrita         UM slot, para um valor derivado do que foi lido
//! 6  leitura de volta o valor escrito tem de aparecer no fio
//! 7  restore         o valor original volta, e é relido
//! 8  snapshot final  byte a byte igual ao inicial
//! 9  proof           passos, opcodes, tempos e deltas; `verify` recusa o resto
//! ```
//!
//! O dry-run (sem `--yes`) não chega aqui: nem um GET é enviado.

use std::path::{Path, PathBuf};
use std::time::Instant;

use epomaker_backup::{
    BackupFile, DeviceIdentity, LayerKind as FileLayer, LightingEntry, LightingState,
    ProtocolVariant, Slot as FileSlot,
};
use epomaker_ops::{
    apply, page_len, restore, wire_shape, Backup, BoardProfile, Keyboard, Op, OpError, Plan, Slot,
    Touched,
};
use royuan_codec::{Family, KeySlot, LayerKind};

use crate::audit::{Audited, Event};
use crate::board::ResolvedBoard;
use crate::blocklist;
use crate::identify::{layer_name, Identify};
use crate::proof::{
    BackupSection, BoardSection, DeviceKind, DeviceSection, IdentifySection, ImageDigest,
    Invariant, Mode, Proof, SnapshotSection, Step, Verdict, WriteRecord, PROOF_SCHEMA, TOOL,
};
use crate::snapshot::{self, Policy, Snapshot};

/// O que a execução vai fazer.
#[derive(Clone, Debug)]
pub struct RunConfig {
    /// Sem isto, nada é escrito.
    pub confirm: bool,
    /// Execução contra o dublê em memória.
    pub simulated: bool,
    /// De onde veio o estado: preenchido pelo CLI antes de `execute`.
    pub device: DeviceSection,
    pub profile: u8,
    pub slot: u8,
    pub layer: LayerKind,
    pub retries: u8,
    pub max_unanswered: usize,
    pub backup_path: PathBuf,
    pub portable_path: PathBuf,
    pub proof_path: PathBuf,
}

impl RunConfig {
    pub fn new(confirm: bool, simulated: bool) -> Self {
        let backup_path = PathBuf::from("epomaker-accept.backup.json");
        Self {
            confirm,
            simulated,
            device: if simulated {
                DeviceSection::simulated()
            } else {
                // O CLI preenche com a classificação medida; um default não
                // classificado é recusado pelo verify (physical sem nó).
                DeviceSection {
                    kind: DeviceKind::Physical,
                    node: None,
                    sysfs: None,
                    driver: None,
                    evidence: Vec::new(),
                }
            },
            profile: 0,
            slot: 12,
            layer: LayerKind::Base,
            retries: 1,
            max_unanswered: 0,
            portable_path: with_extension(&backup_path, "epbak"),
            backup_path,
            proof_path: PathBuf::from("epomaker-accept.proof.json"),
        }
    }
}

/// Acrescenta/ troca a extensão de um caminho mantendo o nome.
pub fn with_extension(path: &Path, extension: &str) -> PathBuf {
    let mut out = path.to_path_buf();
    if let Some(stem) = path.file_stem() {
        let mut name = stem.to_os_string();
        name.push(".");
        name.push(extension);
        out.set_file_name(name);
    }
    out
}

/// Por que a execução parou antes de escrever.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalCode {
    /// Falta `--yes`.
    NotConfirmed,
    /// O `0x8F` não respondeu.
    UnresolvedIdentity,
    /// A variante de protocolo não resolve.
    VariantUnresolved,
    /// O snapshot inicial tem GETs sem resposta acima do limite.
    SnapshotGate,
    /// O slot pedido não é endereçável nesta família.
    UnaddressableSlot,
}

impl RefusalCode {
    pub fn as_str(self) -> &'static str {
        match self {
            RefusalCode::NotConfirmed => "not-confirmed",
            RefusalCode::UnresolvedIdentity => "unresolved-identity",
            RefusalCode::VariantUnresolved => "variant-unresolved",
            RefusalCode::SnapshotGate => "snapshot-gate",
            RefusalCode::UnaddressableSlot => "unaddressable-slot",
        }
    }

    /// Código de saída do processo.
    pub fn exit_code(self) -> i32 {
        match self {
            RefusalCode::NotConfirmed => crate::EXIT_REFUSED,
            RefusalCode::UnresolvedIdentity | RefusalCode::VariantUnresolved => {
                crate::EXIT_UNRESOLVED
            }
            RefusalCode::SnapshotGate | RefusalCode::UnaddressableSlot => crate::EXIT_GATE,
        }
    }
}

/// Uma recusa: nada foi escrito.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: RefusalCode,
    pub detail: String,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "recusado ({}): {}", self.code.as_str(), self.detail)
    }
}

/// Como a execução terminou.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// Sem `--yes`: plano impresso, zero frames.
    DryRun,
    Refused(Refusal),
    Failed(Proof),
    Passed(Proof),
}

impl Outcome {
    pub fn exit_code(&self) -> i32 {
        match self {
            Outcome::DryRun => crate::EXIT_REFUSED,
            Outcome::Refused(refusal) => refusal.code.exit_code(),
            Outcome::Failed(_) => crate::EXIT_FAILED,
            Outcome::Passed(_) => crate::EXIT_OK,
        }
    }

    pub fn proof(&self) -> Option<&Proof> {
        match self {
            Outcome::Failed(proof) | Outcome::Passed(proof) => Some(proof),
            _ => None,
        }
    }
}

/// O plano que o dry-run imprime. Sem números inventados: só o que vai acontecer.
pub fn plan_text(board: &ResolvedBoard, cfg: &RunConfig) -> String {
    let pages = epomaker_ops::page_count(board.family);
    let gets = 8 * 2 * pages as usize + 1;
    format!(
        "Sequência de aceitação para {model} ({usb}, família {family}, variante {variant})\n\
         \x20 1. identificar a placa pelo 0x8f e exigir resposta\n\
         \x20 2. snapshot de {gets} GETs ({profiles} perfis × 2 camadas × {pages} páginas + GET_LEDPARAM)\n\
         \x20 3. backup completo para {backup} (+ portátil versionado em {portable}), relido e reconferido\n\
         \x20 4. UMA escrita mínima: {slot}, para um valor diferente do lido, e leitura de volta\n\
         \x20 5. restore do mesmo slot e releitura do valor original\n\
         \x20 6. snapshot final, que tem de ser byte a byte igual ao inicial\n\
         \x20 7. proof em {proof}\n\
         Recusa antes de escrever: identidade não resolvida, variante ambígua, ou mais de {max} GET(s) sem resposta.\n\
         Nada foi enviado ao teclado: falta --yes.",
        model = board.model,
        usb = board.usb(),
        family = board.family.name(),
        variant = board.variant,
        gets = gets,
        profiles = 8,
        pages = pages,
        backup = cfg.backup_path.display(),
        portable = cfg.portable_path.display(),
        slot = Slot::new(cfg.layer, cfg.profile, cfg.slot),
        proof = cfg.proof_path.display(),
        max = cfg.max_unanswered,
    )
}

/// Estado acumulado de uma execução, do começo até o proof.
struct Run {
    board: BoardSection,
    simulated: bool,
    device: DeviceSection,
    initial: SnapshotSection,
    initial_digest: ImageDigest,
    backup: BackupSection,
    writes: Vec<WriteRecord>,
    steps: Vec<Step>,
    notes: Vec<String>,
    opcodes: Vec<u8>,
    started: Instant,
}

impl Run {
    fn note_opcodes(&mut self, opcodes: impl IntoIterator<Item = u8>) {
        for opcode in opcodes {
            if !self.opcodes.contains(&opcode) {
                self.opcodes.push(opcode);
            }
        }
    }

    fn finish(self, final_digest: ImageDigest, result: Verdict) -> Proof {
        let initial_equals_final =
            self.initial_digest.is_present() && self.initial_digest.sha256 == final_digest.sha256;
        let destructive: Vec<u8> = self
            .opcodes
            .iter()
            .copied()
            .filter(|opcode| blocklist::is_destructive(*opcode))
            .collect();
        let read_backs = self
            .writes
            .iter()
            .filter(|write| write_read_back(write))
            .count();
        Proof {
            tool: TOOL.to_string(),
            tool_version: crate::VERSION.to_string(),
            schema: PROOF_SCHEMA,
            simulated: self.simulated,
            device_kind: self.device.kind,
            mode: Mode::Run,
            generated_unix: unix_now(),
            board: self.board,
            device: self.device,
            snapshot: self.initial,
            backup: self.backup,
            writes: self.writes.clone(),
            steps: self.steps,
            opcodes_used: self.opcodes,
            initial_image: self.initial_digest,
            final_image: final_digest,
            invariant: Invariant {
                initial_equals_final,
                writes: self.writes.len(),
                writes_read_back: read_backs,
                destructive_opcodes: destructive,
                single_write: self.writes.len() == crate::proof::MAX_WRITES,
            },
            result,
            total_micros: self.started.elapsed().as_micros() as u64,
            notes: self.notes,
        }
    }

    fn fail(mut self, step: &str, detail: String) -> Outcome {
        self.steps.push(Step {
            name: step.to_string(),
            kind: "abort".to_string(),
            ok: false,
            ms: 0,
            micros: 0,
            reads: 0,
            writes: 0,
            opcodes: Vec::new(),
            detail: detail.clone(),
        });
        self.notes.push(format!("abortado em {step}: {detail}"));
        let final_digest = self.initial_digest.clone();
        Outcome::Failed(self.finish(final_digest, Verdict::Fail))
    }
}

fn write_read_back(write: &WriteRecord) -> bool {
    write.read_back_status == "match" && write.read_back == write.probe
}

fn step_of(name: &str, kind: &str, ok: bool, micros: u64, events: &[Event], detail: String) -> Step {
    let mut opcodes: Vec<u8> = Vec::new();
    for event in events {
        if !opcodes.contains(&event.opcode) {
            opcodes.push(event.opcode);
        }
    }
    Step {
        name: name.to_string(),
        kind: kind.to_string(),
        ok,
        ms: micros / 1000,
        micros,
        reads: events.iter().filter(|event| !event.kind.is_write()).count(),
        writes: events.iter().filter(|event| event.kind.is_write()).count(),
        opcodes,
        detail,
    }
}

fn snapshot_section(snapshot: &Snapshot) -> SnapshotSection {
    SnapshotSection {
        gets: snapshot.gets(),
        answered: snapshot.answered(),
        unanswered: snapshot.unanswered.clone(),
        passes: snapshot.passes,
        attempts: snapshot.attempts(),
        image_bytes: snapshot.image.len(),
        image_sha256: snapshot.sha256(),
        micros: snapshot.micros,
    }
}

pub(crate) fn board_section(board: &ResolvedBoard, candidates: &[crate::board::Candidate], identify: IdentifySection) -> BoardSection {
    let mut names: Vec<String> = Vec::new();
    for candidate in candidates {
        if !names.contains(&candidate.model) {
            names.push(candidate.model.clone());
        }
    }
    BoardSection {
        vendor_id: board.vendor_id,
        product_id: board.product_id,
        usb: board.usb(),
        model: board.model.clone(),
        model_candidates: names,
        catalog_family: board.catalog_family_label().to_string(),
        protocol_family: board.family.name().to_string(),
        scope: board.scope.to_string(),
        variant: board.variant.clone(),
        confirmed_by: board.confirmed_by,
        config_collection: board.collection(),
        usage_page: board.usage_page,
        usage: board.usage,
        interface_number: board.interface_number,
        wireless: board.wireless,
        identify,
    }
}

/// O valor de teste: derivado do que foi lido, nunca inventado do nada.
///
/// Se o slot tem um `Hid{usage}`, o teste usa outro usage conhecido; se está
/// morto (ou é macro/consumer), usa `A` (`0x04`). O restore devolve exatamente os
/// quatro bytes lidos, então qualquer valor serve — mas ele **tem** de ser
/// diferente do original, senão a leitura de volta não prova nada.
pub fn probe_value(original: KeySlot) -> KeySlot {
    match original {
        KeySlot::Hid { usage } if usage != 0x04 => KeySlot::Hid { usage: 0x04 },
        _ => KeySlot::Hid { usage: 0x05 },
    }
}

fn read_slot<K: Keyboard + ?Sized>(keyboard: &mut K, at: Slot, family: Family) -> Result<[u8; 4], OpError> {
    let (page, offset) = at.locate(family)?;
    let bytes = match page.layer {
        LayerKind::Base => keyboard.read_keymap_page(page),
        LayerKind::Fn => keyboard.read_fn_page(page),
    }?;
    let expected = page_len(family, page.page);
    if bytes.len() != expected || bytes.len() < offset + 4 {
        return Err(OpError::ShortRead {
            region: page.to_string(),
            got: bytes.len(),
            expected,
        });
    }
    let mut out = [0u8; 4];
    out.copy_from_slice(&bytes[offset..offset + 4]);
    Ok(out)
}

fn slot_at(cfg: &RunConfig) -> Slot {
    Slot::new(cfg.layer, cfg.profile, cfg.slot)
}

fn delta(before: &[u8], after: &[u8]) -> usize {
    before
        .iter()
        .zip(after.iter())
        .filter(|(a, b)| a != b)
        .count()
        + before.len().abs_diff(after.len())
}

/// Roda a sequência inteira.
///
/// Aceita qualquer [`Keyboard`], então roda igual contra o dublê e contra o HID
/// real. Devolve [`Outcome::Refused`] quando a recusa é uma regra (não um erro
/// de transporte) e [`Outcome::Failed`] com o proof parcial quando o teclado
/// respondeu errado no meio.
pub fn execute<K: Keyboard + Identify>(
    keyboard: &mut Audited<K>,
    board: &ResolvedBoard,
    candidates: &[crate::board::Candidate],
    cfg: &RunConfig,
) -> Result<Outcome, String> {
    let profile = match board.profile() {
        Ok(profile) => profile,
        Err(error) => {
            return Ok(Outcome::Refused(Refusal {
                code: RefusalCode::VariantUnresolved,
                detail: error.to_string(),
            }))
        }
    };
    if !cfg.confirm {
        return Ok(Outcome::DryRun);
    }
    let family = profile.family();
    let at = slot_at(cfg);
    if let Err(error) = at.locate(family) {
        return Ok(Outcome::Refused(Refusal {
            code: RefusalCode::UnaddressableSlot,
            detail: error.to_string(),
        }));
    }

    let started = Instant::now();

    // 0. identidade
    let began = Instant::now();
    let identity = keyboard.identify();
    let identify_ms = began.elapsed().as_micros() as u64;
    let identify = match &identity {
        Ok(reply) => IdentifySection {
            opcode: reply.opcode,
            answered: true,
            via: reply.via.to_string(),
            prefix: reply.bytes.iter().copied().take(8).collect(),
            error: None,
        },
        Err(error) => IdentifySection {
            opcode: 0x8F,
            answered: false,
            via: if cfg.simulated { "simulated" } else { "unknown" }.to_string(),
            prefix: Vec::new(),
            error: Some(error.clone()),
        },
    };
    let mut run = Run {
        board: board_section(board, candidates, identify),
        simulated: cfg.simulated,
        device: if cfg.simulated {
            DeviceSection::simulated()
        } else {
            cfg.device.clone()
        },
        initial: SnapshotSection {
            gets: 0,
            answered: 0,
            unanswered: Vec::new(),
            passes: 0,
            attempts: 0,
            image_bytes: 0,
            image_sha256: String::new(),
            micros: 0,
        },
        initial_digest: ImageDigest::of(&[]),
        backup: BackupSection {
            path: cfg.backup_path.display().to_string(),
            sha256: String::new(),
            bytes: 0,
            pages: 0,
            portable_path: cfg.portable_path.display().to_string(),
            portable_sha256: String::new(),
            portable_schema: epomaker_backup::SCHEMA_VERSION,
            unaddressable_slots: unaddressable_slots(family),
        },
        writes: Vec::new(),
        steps: Vec::new(),
        notes: vec![
            format!(
                "alvo: slot {} do perfil {} (camada {})",
                at.slot,
                at.profile,
                layer_name(at.layer)
            ),
            format!("família de opcodes: {}", family.name()),
        ],
        opcodes: vec![0x8F],
        started,
    };
    // O 0x8F sai por um caminho que não é `Keyboard` (é `Identify`), então este
    // passo declara o frame explicitamente em vez de fingir que o auditor o viu.
    let identify_step = Step {
        name: "identify".to_string(),
        kind: "get".to_string(),
        ok: identity.is_ok(),
        ms: identify_ms / 1000,
        micros: identify_ms,
        reads: 1,
        writes: 0,
        opcodes: vec![0x8F],
        detail: match &identity {
            Ok(reply) => format!(
                "0x8f respondeu via {} ({})",
                reply.via,
                reply
                    .bytes
                    .iter()
                    .take(8)
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            Err(error) => format!("0x8f não respondeu: {error}"),
        },
    };
    run.note_opcodes(identify_step.opcodes.iter().copied());
    run.steps.push(identify_step);

    if let Err(error) = &identity {
        return Ok(Outcome::Refused(Refusal {
            code: RefusalCode::UnresolvedIdentity,
            detail: format!("a placa não se identificou pelo 0x8f: {error}; nada foi escrito"),
        }));
    }

    // 1. snapshot inicial
    let mark = keyboard.events().len();
    let began = Instant::now();
    let initial = snapshot::capture(
        keyboard,
        family,
        &Policy {
            retries: cfg.retries,
            max_unanswered: cfg.max_unanswered,
        },
    );
    let elapsed = began.elapsed().as_micros() as u64;
    let detail = format!(
        "{}/{} GETs responderam em {} passada(s), {} tentativa(s)",
        initial.answered(),
        initial.gets(),
        initial.passes,
        initial.attempts()
    );
    let step = step_of("snapshot-initial", "get", initial.complete(), elapsed, keyboard.events_since(mark), detail);
    run.note_opcodes(step.opcodes.iter().copied());
    run.steps.push(step);
    run.initial = snapshot_section(&initial);
    run.initial_digest = ImageDigest::of(&initial.image);

    // 2. gate
    if !initial.unanswered.is_empty() {
        let refusal = Refusal {
            code: RefusalCode::SnapshotGate,
            detail: format!(
                "{} GET(s) sem resposta (limite {}): {}; sem o estado inteiro não há backup, e sem backup não se escreve",
                initial.unanswered.len(),
                cfg.max_unanswered,
                initial.unanswered.join(", ")
            ),
        };
        return Ok(Outcome::Refused(refusal));
    }

    // 3. backup do orquestrador
    let mark = keyboard.events().len();
    let began = Instant::now();
    let backup = match Backup::capture(keyboard, &profile, "epomaker-accept: estado antes da escrita de aceitação") {
        Ok(backup) => backup,
        Err(error) => return Ok(run.fail("backup-capture", error.to_string())),
    };
    let step = step_of(
        "backup-capture",
        "backup",
        true,
        began.elapsed().as_micros() as u64,
        keyboard.events_since(mark),
        format!("{} páginas, digest {:016x}", backup.pages.len(), backup.digest()),
    );
    run.note_opcodes(step.opcodes.iter().copied());
    run.steps.push(step);

    let began = Instant::now();
    if let Err(error) = backup.save(&cfg.backup_path) {
        return Ok(run.fail("backup-save", error.to_string()));
    }
    let file_bytes = match std::fs::read(&cfg.backup_path) {
        Ok(bytes) => bytes,
        Err(error) => return Ok(run.fail("backup-save", format!("io: {error}"))),
    };
    run.steps.push(Step {
        name: "backup-save".to_string(),
        kind: "backup".to_string(),
        ok: true,
        ms: began.elapsed().as_micros() as u64 / 1000,
        micros: began.elapsed().as_micros() as u64,
        reads: 0,
        writes: 0,
        opcodes: Vec::new(),
        detail: format!("{} bytes em {}", file_bytes.len(), cfg.backup_path.display()),
    });
    run.backup.path = cfg.backup_path.display().to_string();
    run.backup.bytes = file_bytes.len();
    run.backup.pages = backup.pages.len();
    run.backup.sha256 = epomaker_backup::hash::sha256_hex(&file_bytes);

    // 4. backup portátil versionado + releitura
    let began = Instant::now();
    let portable = match portable_backup(&backup, board, &profile) {
        Ok(portable) => portable,
        Err(detail) => return Ok(run.fail("backup-portable", detail)),
    };
    let text = match epomaker_backup::encode(&portable) {
        Ok(text) => text,
        Err(error) => return Ok(run.fail("backup-portable", error.to_string())),
    };
    if let Err(error) = std::fs::write(&cfg.portable_path, &text) {
        return Ok(run.fail(
            "backup-portable",
            format!("io em {}: {error}", cfg.portable_path.display()),
        ));
    }
    let decoded = match epomaker_backup::decode(&text) {
        Ok(decoded) => decoded,
        Err(error) => return Ok(run.fail("backup-portable", error.to_string())),
    };
    if let Err(error) = decoded.verify_integrity() {
        return Ok(run.fail("backup-portable", error.to_string()));
    }
    if !decoded.same_content(&portable.clone().normalized()) {
        return Ok(run.fail(
            "backup-portable",
            "o backup portátil relido não tem o mesmo conteúdo do gravado".to_string(),
        ));
    }
    run.backup.portable_sha256 = epomaker_backup::hash::sha256_hex(text.as_bytes());
    run.backup.portable_schema = decoded.schema_version;
    run.steps.push(Step {
        name: "backup-portable".to_string(),
        kind: "backup".to_string(),
        ok: true,
        ms: began.elapsed().as_micros() as u64 / 1000,
        micros: began.elapsed().as_micros() as u64,
        reads: 0,
        writes: 0,
        opcodes: Vec::new(),
        detail: format!(
            "schema {} ({} bytes), hash e seções conferidos na releitura",
            decoded.schema_version,
            text.len()
        ),
    });

    // 5. a escrita mínima
    let before = match backup.slot_value(at, family) {
        Ok(value) => value,
        Err(error) => return Ok(run.fail("read-slot", error.to_string())),
    };
    let probe = probe_value(before);
    let before_bytes = before.encode();
    let probe_bytes = probe.encode();
    let (page, offset) = at.locate(family).map_err(|error| error.to_string())?;
    let opcode = wire_shape(family, Op::KeymapSlot, at.layer).opcode;
    let plan = Plan::new().and_slot(at, probe);

    let mark = keyboard.events().len();
    let began = Instant::now();
    let applied = apply(keyboard, &profile, &plan, &backup, &cfg.backup_path);
    let write_micros = began.elapsed().as_micros() as u64;
    let write_events = keyboard.events_since(mark).to_vec();
    let step = step_of(
        "write-slot",
        "write",
        applied.is_ok(),
        write_micros,
        &write_events,
        match &applied {
            Ok(applied) => format!(
                "{} escrita(s), {} página(s) conferida(s) pelo apply",
                applied.writes, applied.pages_verified
            ),
            Err(error) => error.to_string(),
        },
    );
    run.note_opcodes(step.opcodes.iter().copied());
    run.steps.push(step);
    if let Err(error) = applied {
        return Ok(run.fail("write-slot", error.to_string()));
    }

    // 6. leitura de volta
    let began = Instant::now();
    let read_back = match read_slot(keyboard, at, family) {
        Ok(bytes) => bytes,
        Err(error) => return Ok(run.fail("read-back", error.to_string())),
    };
    let read_back_micros = began.elapsed().as_micros() as u64;
    let read_back_status = if read_back == probe_bytes {
        "match"
    } else {
        "diverged"
    };
    run.steps.push(Step {
        name: "read-back".to_string(),
        kind: "read-back".to_string(),
        ok: read_back == probe_bytes,
        ms: read_back_micros / 1000,
        micros: read_back_micros,
        reads: 1,
        writes: 0,
        opcodes: vec![match at.layer {
            LayerKind::Base => family.keymap_get(),
            LayerKind::Fn => family.fn_get(),
        }],
        detail: format!(
            "relido {:02x?} contra o escrito {:02x?}",
            read_back, probe_bytes
        ),
    });

    // 7. restore
    let mut touched = Touched::default();
    touched.slots.push(at);
    let began = Instant::now();
    let restored_writes = restore(keyboard, &profile, &backup, &touched);
    let restore_micros = began.elapsed().as_micros() as u64;
    run.steps.push(Step {
        name: "restore".to_string(),
        kind: "restore".to_string(),
        ok: restored_writes.is_ok(),
        ms: restore_micros / 1000,
        micros: restore_micros,
        reads: 0,
        writes: restored_writes.as_ref().copied().unwrap_or(0),
        opcodes: vec![opcode],
        detail: match &restored_writes {
            Ok(writes) => format!("{writes} escrita(s) de volta, página reconferida"),
            Err(error) => error.to_string(),
        },
    });
    if let Err(error) = restored_writes {
        return Ok(run.fail("restore", error.to_string()));
    }
    let restored = match read_slot(keyboard, at, family) {
        Ok(bytes) => bytes,
        Err(error) => return Ok(run.fail("restore-read-back", error.to_string())),
    };
    let restore_status = if restored == before_bytes {
        "match"
    } else {
        "diverged"
    };

    // 8. snapshot final
    let mark = keyboard.events().len();
    let began = Instant::now();
    let final_snapshot = snapshot::capture(
        keyboard,
        family,
        &Policy {
            retries: cfg.retries,
            max_unanswered: cfg.max_unanswered,
        },
    );
    let final_step = step_of(
        "snapshot-final",
        "get",
        final_snapshot.complete(),
        began.elapsed().as_micros() as u64,
        keyboard.events_since(mark),
        format!(
            "{}/{} GETs responderam",
            final_snapshot.answered(),
            final_snapshot.gets()
        ),
    );
    run.note_opcodes(final_step.opcodes.iter().copied());
    run.steps.push(final_step);

    let same = initial.same_state(&final_snapshot);
    let first_difference = first_difference(&initial.image, &final_snapshot.image);
    run.steps.push(Step {
        name: "compare".to_string(),
        kind: "verify".to_string(),
        ok: same,
        ms: 0,
        micros: 0,
        reads: 0,
        writes: 0,
        opcodes: Vec::new(),
        detail: match first_difference {
            None => format!("imagens idênticas ({} bytes)", initial.image.len()),
            Some(offset) => format!(
                "imagens diferentes a partir do offset {offset} ({} contra {} bytes)",
                initial.image.len(),
                final_snapshot.image.len()
            ),
        },
    });

    run.writes.push(WriteRecord {
        region: at.to_string(),
        profile: at.profile,
        layer: layer_name(at.layer).to_string(),
        slot: at.slot,
        page: page.page,
        offset_in_page: offset,
        opcode,
        before: before_bytes.to_vec(),
        probe: probe_bytes.to_vec(),
        read_back: read_back.to_vec(),
        restored: restored.to_vec(),
        byte_delta: delta(&before_bytes, &probe_bytes),
        read_back_status: read_back_status.to_string(),
        restore_status: restore_status.to_string(),
        write_micros,
        read_back_micros,
        restore_micros,
    });

    run.notes.push(format!(
        "backup portátil: keymap completo ({} perfis) + luz modelada como efeito ativo do perfil 0",
        8
    ));
    run.notes.push(format!(
        "GETs cobertos: 0x{identify:02x} (identify), 0x{keymap:02x} (todas as páginas do keymap base), 0x{fn_page:02x} (todas as páginas Fn) e 0x{led:02x} (LEDPARAM) — o estado que o restore devolve; GET_MACRO/USERPIC ficam fora porque o backup não os cobre e um restore parcial deles seria pior que a ausência",
        identify = 0x8F,
        keymap = family.keymap_get(),
        fn_page = family.fn_get(),
        led = family.ledparam_get(),
    ));
    if !unaddressable_slots(family).is_empty() {
        run.notes.push(format!(
            "slots {:?} não são transmitidos nesta família ({} páginas de {} bytes); entram zero no arquivo portátil e ficam marcados no proof",
            unaddressable_slots(family),
            epomaker_ops::page_count(family),
            epomaker_ops::page_len(family, 0),
        ));
    }

    let verdict = if same && read_back_status == "match" && restore_status == "match" {
        Verdict::Pass
    } else {
        Verdict::Fail
    };
    let final_digest = ImageDigest::of(&final_snapshot.image);
    let proof = run.finish(final_digest, verdict);
    Ok(match proof.result {
        Verdict::Pass => Outcome::Passed(proof),
        Verdict::Fail => Outcome::Failed(proof),
    })
}

fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b.iter())
        .position(|(x, y)| x != y)
        .or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))
}

/// Slots que o fio não transmite nesta família.
pub fn unaddressable_slots(family: Family) -> Vec<u8> {
    let slots = (0..royuan_codec::keymap::SLOTS_PER_LAYER).collect::<Vec<_>>();
    let limit = epomaker_ops::page_count(family) as usize * epomaker_ops::page_len(family, 0);
    slots
        .into_iter()
        .filter(|slot| slot * 4 + 4 > limit)
        .map(|slot| slot as u8)
        .collect()
}

/// Traduz o backup do orquestrador para o formato versionado do
/// `epomaker-backup`, que é o arquivo que sobrevive ao harness.
///
/// O keymap é copiado slot a slot (bytes crus, sem interpretar). O yc500
/// transmite 504 dos 512 bytes da camada: os dois slots que não têm caminho de
/// leitura entram como zero e ficam listados no proof — inventar conteúdo ali
/// seria pior do que declarar o buraco.
fn portable_backup(
    backup: &Backup,
    board: &ResolvedBoard,
    profile: &BoardProfile,
) -> Result<BackupFile, String> {
    let family = profile.family();
    let variant = match family {
        Family::Yc500 => ProtocolVariant::RoyuanYc500,
        Family::Gen2 => ProtocolVariant::RoyuanGen2,
    };
    let identity = DeviceIdentity::new(board.vendor_id, board.product_id, board.model.clone(), variant);
    let mut file = BackupFile::new(identity).with_timestamp(unix_now());

    for profile_index in 0..8u8 {
        for layer in [LayerKind::Base, LayerKind::Fn] {
            for slot in 0..royuan_codec::keymap::SLOTS_PER_LAYER {
                let at = Slot::new(layer, profile_index, slot as u8);
                let value = match backup.slot_value(at, family) {
                    Ok(value) => value,
                    Err(_) => KeySlot::None,
                };
                file.set_slot(
                    profile_index,
                    match layer {
                        LayerKind::Base => FileLayer::Base,
                        LayerKind::Fn => FileLayer::Fn,
                    },
                    slot,
                    FileSlot::from_royuan(value),
                )
                .map_err(|error| error.to_string())?;
            }
        }
    }

    let lighting = backup.lighting;
    file.lighting.push(
        LightingEntry::new(
            0,
            lighting.mode,
            LightingState::new(
                lighting.mode,
                lighting.speed.host(),
                lighting.brightness,
                [lighting.rgb.r, lighting.rgb.g, lighting.rgb.b],
            )
            .with_option(lighting.option)
            .with_flags(lighting.flags.code()),
        )
        .active(),
    );
    Ok(file)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Executa contra o dublê em memória, sem tocar em `/dev/hidraw`.
pub fn simulate(
    resolution: &crate::board::Resolution,
    cfg: &RunConfig,
) -> Result<Outcome, String> {
    let mut cfg = cfg.clone();
    cfg.simulated = true;
    cfg.device = DeviceSection::simulated();
    let mut keyboard = Audited::new(epomaker_ops::SimulatedKeyboard::new(resolution.board.family));
    execute(&mut keyboard, &resolution.board, &resolution.candidates, &cfg)
}
