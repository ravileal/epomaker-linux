//! `slot`: a escrita de **um** slot no fluxo que a HE65 V2 aceitou, medido.
//!
//! O que diferencia este caminho do `run` não é o número de escritas, é a
//! **leitura**. No gen2 a leitura do keymap e a escrita de slot não têm a mesma
//! forma:
//!
//! * leitura (`0x8A`): `[profile, 0xFF, page, son]` e a resposta é o report de
//!   64 bytes inteiro — **8 páginas de 64 bytes** por perfil, dados a partir do
//!   offset 0, sem eco de opcode (`re/analysis/keymap-read/REPORT.md`);
//! * escrita de slot (`0x0A`): `[profile, slot, 0, 0, commit, os]` com os 4
//!   bytes do slot em `8..12`; o commit é o byte 5 e vale `1`;
//! * leitura de volta: a mesma página de leitura (64 bytes = 16 slots), no
//!   offset `(slot % 16) * 4`.
//!
//! Enviar a rajada de leitura imediatamente antes do `0x0A` foi o que deixou a
//! placa surda. Aqui a ordem é: `0x8F`, keymap inteiro (uma sessão), UMA escrita,
//! 100 ms, uma leitura de volta, o restore pelo mesmo caminho, releitura e o
//! keymap de novo. Sem rajada antes da escrita.
//!
//! A camada Fn (`0x90`) fica fora: na HE65 V2 ela volta eco e deixa a placa
//! surda (medido), então a imagem é a camada base — a mesma que o slot toca.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use epomaker_hid::{is_echo, op, packet, Transport, REPORT_LEN};
use epomaker_ops::{page_count, page_len, wire_shape, Op, Slot, PROFILES};
use epomaker_registry::Registry;
use royuan_codec::{Family, KeySlot, LayerKind, Os};

use crate::board::{self, Candidate, ResolvedBoard};
use crate::identify::layer_name;
use crate::proof::{
    BackupSection, DeviceSection, IdentifySection, ImageDigest, Invariant, Mode, Proof,
    SnapshotSection, Step, Verdict, WriteRecord, PROOF_SCHEMA, TOOL,
};
use crate::run::{self, probe_value, Outcome, Refusal, RefusalCode};

/// Espera antes de ler a resposta de uma página (o app usa 10 ms, o hub 100 ms).
pub const READ_SETTLE_MS: u64 = 30;
/// Pausa entre a identidade/última leitura e o frame de escrita.
pub const WRITE_GAP_MS: u64 = 10;
/// `vendorSleep` entre o frame de commit e a leitura de volta.
pub const COMMIT_MS: u64 = 100;

/// Geometria da **leitura** de keymap, que não é a da escrita gen2.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ReadGeometry {
    /// Páginas por perfil/camada.
    pub pages: u8,
    /// Bytes úteis por página.
    pub width: usize,
    /// Onde o payload começa dentro do report de 64 bytes.
    pub payload_at: usize,
}

impl ReadGeometry {
    pub fn of(family: Family) -> Self {
        match family {
            // Leitura do gen2: o report inteiro é payload (8 × 64 = 512).
            Family::Gen2 => Self {
                pages: 8,
                width: REPORT_LEN,
                payload_at: 0,
            },
            // yc500: 9 páginas de 56 bytes úteis depois do cabeçalho de 8.
            Family::Yc500 => Self {
                pages: page_count(family),
                width: page_len(family, 0),
                payload_at: 8,
            },
        }
    }

    pub fn layer_bytes(&self) -> usize {
        self.pages as usize * self.width
    }

    /// Página e offset de um slot **na leitura**.
    pub fn locate(&self, slot: u8) -> Option<(u8, usize)> {
        let offset = slot as usize * 4;
        if offset + 4 > self.layer_bytes() {
            return None;
        }
        Some(((offset / self.width) as u8, offset % self.width))
    }
}

/// Frame de leitura de página, byte a byte como o vendor manda.
pub fn keymap_read_frame(family: Family, profile: u8, page: u8) -> [u8; REPORT_LEN] {
    match family {
        // `8a <profile> ff <page> 00 00 00 <ck>`: sem len, sem last, sem OS.
        Family::Gen2 => packet(family.keymap_get(), &[profile, 0xFF, page, 0]),
        // `89 <profile> f8 01 <page> 00 00 <ck>`.
        Family::Yc500 => packet(
            family.keymap_get(),
            &[profile, family.bulk_sentinel(), 1, page],
        ),
    }
}

/// Frame de escrita de um slot, com o valor cru em `8..12`.
///
/// O encoder do codec dá o cabeçalho e o checksum; os quatro bytes são
/// sobrescritos com o que foi lido, sem passar por decode/encode, para que o
/// fio receba exatamente o valor medido.
pub fn slot_write_frame(
    family: Family,
    profile: u8,
    slot: u8,
    value: [u8; 4],
    commit: bool,
) -> Result<[u8; REPORT_LEN], String> {
    let decoded = KeySlot::decode(value);
    let mut frame = match family {
        Family::Gen2 => royuan_codec::keymap::encode_single_slot_gen2(
            profile, slot, Os::Win, commit, decoded,
        ),
        Family::Yc500 => {
            royuan_codec::keymap::encode_single_slot_yc500(LayerKind::Base, profile, slot, decoded)
        }
    }
    .map_err(|error| error.to_string())?;
    frame[8..12].copy_from_slice(&value);
    Ok(frame)
}

/// O transporte do fluxo, atrás de um trait para o teste em memória.
pub trait Wire {
    fn family(&self) -> Family;
    /// Resposta crua ao `0x8F`.
    fn identify(&mut self) -> Result<[u8; REPORT_LEN], String>;
    /// Página de keymap como veio (o fluxo sabe onde está o payload).
    fn read_page(&mut self, profile: u8, page: u8) -> Result<[u8; REPORT_LEN], String>;
    /// Envia **um** frame de slot; não espera resposta.
    fn write_slot(
        &mut self,
        profile: u8,
        slot: u8,
        value: [u8; 4],
        commit: bool,
    ) -> Result<(), String>;
}

/// O fio real: `/dev/hidraw` pela coleção de configuração.
pub struct HidWire {
    transport: Transport,
    family: Family,
}

impl HidWire {
    pub fn new(transport: Transport, family: Family) -> Self {
        Self { transport, family }
    }
}

impl Wire for HidWire {
    fn family(&self) -> Family {
        self.family
    }

    fn identify(&mut self) -> Result<[u8; REPORT_LEN], String> {
        // O 0x8F desta placa não ecoa o opcode de volta de forma uniforme; o
        // contrato honesto é "não é o nosso próprio frame".
        self.transport
            .get_any(op::IDENTIFY, &[], READ_SETTLE_MS)
            .map_err(|error| error.to_string())
    }

    fn read_page(&mut self, profile: u8, page: u8) -> Result<[u8; REPORT_LEN], String> {
        let frame = keymap_read_frame(self.family, profile, page);
        let reply = self
            .transport
            .exchange_raw(frame, READ_SETTLE_MS)
            .map_err(|error| error.to_string())?;
        if is_echo(&reply, &frame) {
            return Err(format!(
                "a página {page} do perfil {profile} voltou como eco do pedido"
            ));
        }
        Ok(reply)
    }

    fn write_slot(
        &mut self,
        profile: u8,
        slot: u8,
        value: [u8; 4],
        commit: bool,
    ) -> Result<(), String> {
        let frame = slot_write_frame(self.family, profile, slot, value, commit)?;
        self.transport.send(&frame).map_err(|error| error.to_string())
    }
}

/// O que o `slot` vai fazer.
#[derive(Clone, Debug)]
pub struct SlotConfig {
    pub confirm: bool,
    pub profile: u8,
    pub slot: u8,
    pub proof_path: PathBuf,
    pub backup_path: PathBuf,
    pub portable_path: PathBuf,
}

impl SlotConfig {
    pub fn new(confirm: bool) -> Self {
        let proof_path = PathBuf::from("epomaker-accept.slot.proof.json");
        Self {
            confirm,
            profile: 0,
            slot: 12,
            backup_path: run::with_extension(&proof_path, "keymap.bin"),
            portable_path: run::with_extension(&proof_path, "epbak"),
            proof_path,
        }
    }
}

/// O plano, impresso sem `--yes`. Nenhum frame é montado a partir daqui.
pub fn plan_text(board: &ResolvedBoard, cfg: &SlotConfig) -> String {
    let geometry = ReadGeometry::of(board.family);
    let at = Slot::new(LayerKind::Base, cfg.profile, cfg.slot);
    let (page, offset) = geometry
        .locate(cfg.slot)
        .unwrap_or((0, 0));
    let write_shape = match board.family {
        Family::Gen2 => "0a <perfil> <slot> 00 00 01 00 <ck> + valor em 8..12",
        Family::Yc500 => "13 <perfil> <slot> 00 00 00 00 <ck> + valor em 8..12",
    };
    format!(
        "Escrita de UM slot para {model} ({usb}, família {family}, variante {variant})\n\
         \x20 1. identificar pelo 0x8f (uma vez, sessão única)\n\
         \x20 2. ler o keymap base: {profiles} perfis × {pages} páginas de {width} bytes ({bytes} bytes)\n\
         \x20 3. gravar o mesmo estado em {backup} (+ portátil {portable})\n\
         \x20 4. UMA escrita: {at}, commit=1, valor diferente do lido ({write_shape})\n\
         \x20 5. 100 ms, leitura de volta da página {page} (offset {offset}) e comparação\n\
         \x20 6. restore do valor original pelo mesmo frame único, releitura e comparação\n\
         \x20 7. reler o keymap e exigir digest igual ao inicial; proof em {proof}\n\
         Nada foi enviado ao teclado: falta --yes.",
        model = board.model,
        usb = board.usb(),
        family = board.family.name(),
        variant = board.variant,
        profiles = PROFILES,
        pages = geometry.pages,
        width = geometry.width,
        bytes = PROFILES as usize * geometry.layer_bytes(),
        backup = cfg.backup_path.display(),
        portable = cfg.portable_path.display(),
        at = at,
        write_shape = write_shape,
        page = page,
        offset = offset,
        proof = cfg.proof_path.display(),
    )
}

/// Estado acumulado até o proof.
struct Run {
    board: crate::proof::BoardSection,
    device: DeviceSection,
    snapshot: SnapshotSection,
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
        let read_backs = self
            .writes
            .iter()
            .filter(|write| {
                write.read_back_status == "match" && write.read_back == write.probe
            })
            .count();
        Proof {
            tool: TOOL.to_string(),
            tool_version: crate::VERSION.to_string(),
            schema: PROOF_SCHEMA,
            simulated: false,
            device_kind: self.device.kind,
            mode: Mode::Run,
            generated_unix: unix_now(),
            board: self.board,
            device: self.device,
            snapshot: self.snapshot,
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
                destructive_opcodes: Vec::new(),
                single_write: self.writes.len() == crate::proof::MAX_WRITES,
            },
            result,
            total_micros: self.started.elapsed().as_micros() as u64,
            notes: self.notes,
        }
    }
}

#[allow(clippy::too_many_arguments)] // espelha o `Step` do schema, campo a campo
fn step(name: &str, kind: &str, ok: bool, micros: u64, reads: usize, writes: usize, opcodes: Vec<u8>, detail: String) -> Step {
    Step {
        name: name.to_string(),
        kind: kind.to_string(),
        ok,
        ms: micros / 1000,
        micros,
        reads,
        writes,
        opcodes,
        detail,
    }
}

fn delta(before: &[u8], after: &[u8]) -> usize {
    before
        .iter()
        .zip(after.iter())
        .filter(|(a, b)| a != b)
        .count()
        + before.len().abs_diff(after.len())
}

/// Os 4 bytes de um slot dentro de uma página de leitura.
fn slot_bytes(reply: &[u8; REPORT_LEN], geometry: &ReadGeometry, offset: usize) -> [u8; 4] {
    let start = geometry.payload_at + offset;
    let mut out = [0u8; 4];
    out.copy_from_slice(&reply[start..start + 4]);
    out
}

fn read_keymap(wire: &mut dyn Wire, geometry: &ReadGeometry) -> Result<(Vec<u8>, u64), String> {
    let started = Instant::now();
    let mut image = Vec::with_capacity(PROFILES as usize * geometry.layer_bytes());
    for profile in 0..PROFILES {
        for page in 0..geometry.pages {
            let reply = wire
                .read_page(profile, page)
                .map_err(|error| format!("página {page} do perfil {profile}: {error}"))?;
            let end = geometry.payload_at + geometry.width;
            if reply.len() < end {
                return Err(format!(
                    "página {page} do perfil {profile}: {} bytes, esperado {end}",
                    reply.len()
                ));
            }
            image.extend_from_slice(&reply[geometry.payload_at..end]);
        }
    }
    Ok((image, started.elapsed().as_micros() as u64))
}

fn portable_backup(
    image: &[u8],
    board: &ResolvedBoard,
    geometry: &ReadGeometry,
) -> Result<epomaker_backup::BackupFile, String> {
    use epomaker_backup::{
        BackupFile, DeviceIdentity, LayerKind as FileLayer, ProtocolVariant, Slot as FileSlot,
    };
    let variant = match board.family {
        Family::Yc500 => ProtocolVariant::RoyuanYc500,
        Family::Gen2 => ProtocolVariant::RoyuanGen2,
    };
    let identity = DeviceIdentity::new(
        board.vendor_id,
        board.product_id,
        board.model.clone(),
        variant,
    );
    let mut file = BackupFile::new(identity).with_timestamp(unix_now());
    for profile in 0..PROFILES {
        let base = profile as usize * geometry.layer_bytes();
        for slot in 0..royuan_codec::keymap::SLOTS_PER_LAYER {
            let offset = base + slot * 4;
            if offset + 4 > image.len() {
                // Slot que a família não transmite (126/127 no yc500): fica
                // fora em vez de virar zero disfarçado de valor.
                continue;
            }
            let mut bytes = [0u8; 4];
            bytes.copy_from_slice(&image[offset..offset + 4]);
            file.set_slot(
                profile,
                FileLayer::Base,
                slot,
                FileSlot::from_royuan(KeySlot::decode(bytes)),
            )
            .map_err(|error| error.to_string())?;
        }
    }
    file.sealed().map_err(|error| error.to_string())
}

fn save_backup(
    image: &[u8],
    board: &ResolvedBoard,
    geometry: &ReadGeometry,
    cfg: &SlotConfig,
) -> Result<BackupSection, String> {
    std::fs::write(&cfg.backup_path, image)
        .map_err(|error| format!("io em {}: {error}", cfg.backup_path.display()))?;
    let raw = std::fs::read(&cfg.backup_path)
        .map_err(|error| format!("io em {}: {error}", cfg.backup_path.display()))?;
    if raw != image {
        return Err(format!(
            "o backup relido em {} não é a imagem medida",
            cfg.backup_path.display()
        ));
    }

    let portable = portable_backup(image, board, geometry)?;
    let text = epomaker_backup::encode(&portable).map_err(|error| error.to_string())?;
    std::fs::write(&cfg.portable_path, &text)
        .map_err(|error| format!("io em {}: {error}", cfg.portable_path.display()))?;
    let decoded = epomaker_backup::decode(&text).map_err(|error| error.to_string())?;
    decoded.verify_integrity().map_err(|error| error.to_string())?;
    if !decoded.same_content(&portable.clone().normalized()) {
        return Err("o backup portátil relido não tem o conteúdo do gravado".to_string());
    }

    Ok(BackupSection {
        path: cfg.backup_path.display().to_string(),
        sha256: epomaker_backup::hash::sha256_hex(image),
        bytes: image.len(),
        pages: PROFILES as usize * geometry.pages as usize,
        portable_path: cfg.portable_path.display().to_string(),
        portable_sha256: epomaker_backup::hash::sha256_hex(text.as_bytes()),
        portable_schema: decoded.schema_version,
        unaddressable_slots: run::unaddressable_slots(board.family),
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn snapshot_section(image: &[u8], geometry: &ReadGeometry, micros: u64) -> SnapshotSection {
    let gets = PROFILES as usize * geometry.pages as usize;
    SnapshotSection {
        gets,
        answered: gets,
        unanswered: Vec::new(),
        passes: 1,
        attempts: gets,
        image_bytes: image.len(),
        image_sha256: epomaker_backup::hash::sha256_hex(image),
        micros,
    }
}

/// Roda a sequência contra qualquer [`Wire`] — o HID real ou um em memória.
pub fn execute(
    wire: &mut dyn Wire,
    board: &ResolvedBoard,
    candidates: &[Candidate],
    device: &DeviceSection,
    cfg: &SlotConfig,
) -> Result<Outcome, String> {
    if !cfg.confirm {
        return Ok(Outcome::DryRun);
    }
    let family = board.family;
    let geometry = ReadGeometry::of(family);
    let Some((page_index, offset)) = geometry.locate(cfg.slot) else {
        return Ok(Outcome::Refused(Refusal {
            code: RefusalCode::UnaddressableSlot,
            detail: format!(
                "slot {} não é endereçável nesta família ({} páginas de {} bytes)",
                cfg.slot, geometry.pages, geometry.width
            ),
        }));
    };
    if cfg.profile >= PROFILES {
        return Ok(Outcome::Refused(Refusal {
            code: RefusalCode::UnaddressableSlot,
            detail: format!("o protocolo endereça {PROFILES} perfis (0..=7)"),
        }));
    }

    let started = Instant::now();
    let at = Slot::new(LayerKind::Base, cfg.profile, cfg.slot);
    let opcode = slot_write_frame(family, cfg.profile, cfg.slot, [0; 4], true)?[0];
    let read_opcode = family.keymap_get();

    // 0. identidade
    let began = Instant::now();
    let identity = wire.identify();
    let identify_micros = began.elapsed().as_micros() as u64;
    let identify = match &identity {
        Ok(reply) => IdentifySection {
            opcode: op::IDENTIFY,
            answered: true,
            via: "direct".to_string(),
            prefix: reply.iter().copied().take(8).collect(),
            error: None,
        },
        Err(error) => IdentifySection {
            opcode: op::IDENTIFY,
            answered: false,
            via: "direct".to_string(),
            prefix: Vec::new(),
            error: Some(error.clone()),
        },
    };
    let mut run = Run {
        board: run::board_section(board, candidates, identify),
        device: device.clone(),
        snapshot: snapshot_section(&[], &geometry, 0),
        initial_digest: ImageDigest::of(&[]),
        backup: BackupSection {
            path: cfg.backup_path.display().to_string(),
            sha256: String::new(),
            bytes: 0,
            pages: 0,
            portable_path: cfg.portable_path.display().to_string(),
            portable_sha256: String::new(),
            portable_schema: epomaker_backup::SCHEMA_VERSION,
            unaddressable_slots: run::unaddressable_slots(family),
        },
        writes: Vec::new(),
        steps: Vec::new(),
        notes: vec![
            format!("alvo: {at}"),
            format!("família de opcodes: {}", family.name()),
            format!(
                "leitura do keymap: {PROFILES} perfis × {} páginas de {} bytes (camada base)",
                geometry.pages, geometry.width
            ),
        ],
        opcodes: Vec::new(),
        started,
    };
    let identify_step = Step {
        name: "identify".to_string(),
        kind: "get".to_string(),
        ok: identity.is_ok(),
        ms: identify_micros / 1000,
        micros: identify_micros,
        reads: 1,
        writes: 0,
        opcodes: vec![op::IDENTIFY],
        detail: match &identity {
            Ok(reply) => format!("0x8f respondeu: {}", hex(&reply[..8.min(reply.len())])),
            Err(error) => format!("0x8f não respondeu: {error}"),
        },
    };
    run.note_opcodes([op::IDENTIFY]);
    run.steps.push(identify_step);
    if let Err(error) = &identity {
        return Ok(Outcome::Refused(Refusal {
            code: RefusalCode::UnresolvedIdentity,
            detail: format!("a placa não se identificou pelo 0x8f: {error}; nada foi escrito"),
        }));
    }

    // 1. keymap inicial
    let (initial, initial_micros) = match read_keymap(wire, &geometry) {
        Ok(read) => read,
        Err(error) => {
            return Err(format!(
                "leitura inicial do keymap falhou: {error}; nada foi escrito"
            ))
        }
    };
    run.note_opcodes([read_opcode]);
    run.steps.push(step(
        "keymap-initial",
        "get",
        true,
        initial_micros,
        PROFILES as usize * geometry.pages as usize,
        0,
        vec![read_opcode],
        format!(
            "{} bytes em {} páginas de {} bytes",
            initial.len(),
            PROFILES as usize * geometry.pages as usize,
            geometry.width
        ),
    ));
    run.snapshot = snapshot_section(&initial, &geometry, initial_micros);
    run.initial_digest = ImageDigest::of(&initial);

    // 2. backup dos arquivos (nenhum frame)
    let began = Instant::now();
    let backup = match save_backup(&initial, board, &geometry, cfg) {
        Ok(backup) => backup,
        Err(error) => return Err(format!("{error}; nada foi escrito")),
    };
    run.backup = backup;
    run.steps.push(step(
        "backup-save",
        "backup",
        true,
        began.elapsed().as_micros() as u64,
        0,
        0,
        Vec::new(),
        format!(
            "{} bytes em {} + portátil em {}",
            run.backup.bytes, run.backup.path, run.backup.portable_path
        ),
    ));

    // 3. o valor do slot, do estado lido
    let layer_base = cfg.profile as usize * geometry.layer_bytes();
    let layer_offset = cfg.slot as usize * 4;
    let mut before = [0u8; 4];
    before.copy_from_slice(&initial[layer_base + layer_offset..layer_base + layer_offset + 4]);
    let probe = probe_value(KeySlot::decode(before)).encode();
    if probe == before {
        return Err(format!(
            "o valor de teste para o slot {} é igual ao lido ({:02x?}); não provaria nada",
            cfg.slot, before
        ));
    }
    let write_frame = slot_write_frame(family, cfg.profile, cfg.slot, probe, true)?;

    // 4. UMA escrita, sem leitura imediatamente antes
    std::thread::sleep(Duration::from_millis(WRITE_GAP_MS));
    let began = Instant::now();
    let write_result = wire.write_slot(cfg.profile, cfg.slot, probe, true);
    let write_micros = began.elapsed().as_micros() as u64;
    run.note_opcodes([opcode]);
    run.steps.push(step(
        "write-slot",
        "write",
        write_result.is_ok(),
        write_micros,
        0,
        1,
        vec![opcode],
        format!("um frame com commit: {}", hex(&write_frame[..12])),
    ));
    if let Err(error) = write_result {
        // O frame pode ter saído em parte: tenta o restore antes de desistir.
        let _ = wire.write_slot(cfg.profile, cfg.slot, before, true);
        return Err(format!(
            "envio do frame de escrita falhou: {error}; o restore foi tentado"
        ));
    }

    // 5. 100 ms e a leitura de volta. Falha aqui **não** aborta: o restore tem
    // de acontecer de qualquer jeito, e o proof registra o status real.
    std::thread::sleep(Duration::from_millis(COMMIT_MS));
    let began = Instant::now();
    let read_back = wire.read_page(cfg.profile, page_index);
    let read_back_micros = began.elapsed().as_micros() as u64;
    let read_back_bytes = match &read_back {
        Ok(reply) => slot_bytes(reply, &geometry, offset).to_vec(),
        Err(_) => Vec::new(),
    };
    let read_back_status = match &read_back {
        Ok(_) if read_back_bytes.as_slice() == probe => "match",
        Ok(_) => "diverged",
        Err(_) => "unread",
    };
    run.note_opcodes([read_opcode]);
    run.steps.push(step(
        "read-back",
        "read-back",
        read_back_status == "match",
        read_back_micros,
        1,
        0,
        vec![read_opcode],
        match &read_back {
            Ok(_) => format!(
                "relido {:02x?} contra o escrito {:02x?}",
                read_back_bytes, probe
            ),
            Err(error) => format!("leitura de volta falhou: {error}"),
        },
    ));

    // 6. restore pelo mesmo frame único
    std::thread::sleep(Duration::from_millis(WRITE_GAP_MS));
    let began = Instant::now();
    if let Err(error) = wire.write_slot(cfg.profile, cfg.slot, before, true) {
        return Err(format!(
            "envio do frame de restore falhou: {error}; o slot pode estar com o valor de teste {:02x?}",
            probe
        ));
    }
    let restore_micros = began.elapsed().as_micros() as u64;
    run.note_opcodes([opcode]);
    run.steps.push(step(
        "restore",
        "restore",
        true,
        restore_micros,
        0,
        1,
        vec![opcode],
        format!(
            "um frame com o valor original: {}",
            hex(&slot_write_frame(family, cfg.profile, cfg.slot, before, true)?[..12])
        ),
    ));

    std::thread::sleep(Duration::from_millis(COMMIT_MS));
    let began = Instant::now();
    let restored = wire.read_page(cfg.profile, page_index);
    let restored_bytes = match &restored {
        Ok(reply) => slot_bytes(reply, &geometry, offset).to_vec(),
        Err(_) => Vec::new(),
    };
    let restore_status = match &restored {
        Ok(_) if restored_bytes.as_slice() == before => "match",
        Ok(_) => "diverged",
        Err(_) => "unread",
    };
    run.note_opcodes([read_opcode]);
    run.steps.push(step(
        "restore-read-back",
        "read-back",
        restore_status == "match",
        began.elapsed().as_micros() as u64,
        1,
        0,
        vec![read_opcode],
        match &restored {
            Ok(_) => format!(
                "relido {:02x?} contra o original {:02x?}",
                restored_bytes, before
            ),
            Err(error) => format!("releitura do restore falhou: {error}"),
        },
    ));

    // 7. keymap final. Sem ele não há como afirmar igualdade: o proof sai como
    // fail (nunca com um digest inventado), mas o restore já foi confirmado.
    let (final_image, final_micros, final_detail) = match read_keymap(wire, &geometry) {
        Ok((image, micros)) => {
            let detail = format!("{} bytes", image.len());
            (image, micros, detail)
        }
        Err(error) => (
            Vec::new(),
            0,
            format!("leitura final do keymap falhou: {error}"),
        ),
    };
    run.note_opcodes([read_opcode]);
    run.steps.push(step(
        "keymap-final",
        "get",
        !final_image.is_empty(),
        final_micros,
        PROFILES as usize * geometry.pages as usize,
        0,
        vec![read_opcode],
        final_detail,
    ));

    let final_digest = ImageDigest::of(&final_image);
    let same = !initial.is_empty() && initial == final_image;
    let first_difference = first_difference(&initial, &final_image);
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
            None => format!("imagens idênticas ({} bytes)", initial.len()),
            Some(difference) => format!(
                "imagens diferentes a partir do offset {difference} ({} contra {} bytes)",
                initial.len(),
                final_image.len()
            ),
        },
    });

    run.writes.push(WriteRecord {
        region: at.to_string(),
        profile: cfg.profile,
        layer: layer_name(LayerKind::Base).to_string(),
        slot: cfg.slot,
        page: page_index,
        offset_in_page: offset,
        opcode,
        before: before.to_vec(),
        probe: probe.to_vec(),
        read_back: read_back_bytes,
        restored: restored_bytes,
        byte_delta: delta(&before, &probe),
        read_back_status: read_back_status.to_string(),
        restore_status: restore_status.to_string(),
        write_micros,
        read_back_micros,
        restore_micros,
    });

    run.notes.push(
        "a camada Fn não é lida: o 0x90 volta eco e deixa a HE65 V2 surda; a imagem é a camada base"
            .to_string(),
    );
    run.notes.push(format!(
        "leitura de página do {}: {} páginas de {} bytes, payload no offset {}",
        family.name(),
        geometry.pages,
        geometry.width,
        geometry.payload_at
    ));

    let verdict = if same && read_back_status == "match" && restore_status == "match" {
        Verdict::Pass
    } else {
        Verdict::Fail
    };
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

/// O alvo do `slot`: catálogo apenas, sem abrir HID.
///
/// A interface é preenchida pelo que a enumeração vê (a mesma coleção de
/// configuração `0xFFFF/2` que o transporte vai abrir), nunca inventada.
pub fn target(
    registry: &Registry,
    vendor_id: Option<u16>,
    product_id: Option<u16>,
) -> Result<Option<board::Resolution>, String> {
    let interfaces = match epomaker_hid::discovery::enumerate() {
        Ok(interfaces) => interfaces,
        // Com `--vid/--pid` explícitos a enumeração só serve para preencher a
        // interface; sem ela a resolução ainda vale e a abertura falha claro.
        Err(_) if vendor_id.is_some() && product_id.is_some() => Vec::new(),
        Err(error) => return Err(format!("enumeração HID falhou: {error}")),
    };
    let (vendor_id, product_id) = match (vendor_id, product_id) {
        (Some(vendor_id), Some(product_id)) => (vendor_id, product_id),
        (None, None) => {
            let Some(found) = interfaces.iter().find(|interface| {
                !registry
                    .by_usb_ids(interface.vendor_id, interface.product_id)
                    .is_empty()
            }) else {
                return Ok(None);
            };
            (found.vendor_id, found.product_id)
        }
        _ => return Err("--vid e --pid vão juntos".to_string()),
    };
    let mut resolution = board::resolve(registry, vendor_id, product_id, None)
        .map_err(|error| error.to_string())?;
    resolution.board.interface_number = interfaces
        .iter()
        .find(|interface| {
            interface.vendor_id == vendor_id
                && interface.product_id == product_id
                && interface.usage_page == resolution.board.usage_page
                && interface.usage == resolution.board.usage
        })
        .or_else(|| {
            interfaces.iter().find(|interface| {
                interface.vendor_id == vendor_id && interface.product_id == product_id
            })
        })
        .map(|interface| interface.interface_number);
    Ok(Some(resolution))
}

/// `wire_shape` é a tabela única de opcodes; exposto para o teste conferir que
/// o frame de escrita usa o opcode de slot da família.
pub fn slot_opcode(family: Family, layer: LayerKind) -> u8 {
    wire_shape(family, Op::KeymapSlot, layer).opcode
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex12(frame: &[u8; REPORT_LEN]) -> String {
        hex(&frame[..12])
    }

    #[test]
    fn the_gen2_read_frame_is_the_vendor_frame_for_all_eight_pages() {
        // `8a 00 ff 00 00 00 00 76`, checksum descendo um por página.
        let expected = [
            "8a 00 ff 00 00 00 00 76",
            "8a 00 ff 01 00 00 00 75",
            "8a 00 ff 02 00 00 00 74",
            "8a 00 ff 03 00 00 00 73",
            "8a 00 ff 04 00 00 00 72",
            "8a 00 ff 05 00 00 00 71",
            "8a 00 ff 06 00 00 00 70",
            "8a 00 ff 07 00 00 00 6f",
        ];
        for page in 0..8u8 {
            let frame = keymap_read_frame(Family::Gen2, 0, page);
            assert_eq!(
                hex(&frame[..8]),
                expected[page as usize],
                "página {page}"
            );
            assert!(frame[8..].iter().all(|byte| *byte == 0));
        }
    }

    #[test]
    fn the_gen2_read_frame_carries_the_profile_in_byte_one() {
        let frame = keymap_read_frame(Family::Gen2, 3, 2);
        assert_eq!(frame[1], 3);
        assert_eq!(frame[2], 0xFF);
        assert_eq!(frame[3], 2);
        assert_eq!(frame[4], 0);
        assert_eq!(frame[5], 0);
        assert_eq!(frame[6], 0);
        let sum: u8 = frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(frame[7]), 0xFF);
    }

    #[test]
    fn the_gen2_slot_frame_matches_the_frame_that_worked_on_the_board() {
        // Frame medido na HE65 V2: `0a 00 0c 00 00 01 00 e8 00 00 0a 00`.
        let frame = slot_write_frame(Family::Gen2, 0, 12, [0, 0, 0x0a, 0], true)
            .expect("frame de slot");
        assert_eq!(hex12(&frame), "0a 00 0c 00 00 01 00 e8 00 00 0a 00");
        let sum: u8 = frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(frame[7]), 0xFF);

        let restore = slot_write_frame(Family::Gen2, 0, 12, [0, 0, 0, 0], true)
            .expect("frame de restore");
        assert_eq!(hex12(&restore), "0a 00 0c 00 00 01 00 e8 00 00 00 00");
    }

    #[test]
    fn the_gen2_slot_frame_keeps_the_raw_bytes_it_was_given() {
        // Bytes que não decodificam para um Hid limpo continuam no fio como
        // vieram: o proof compara o valor cru, não uma re-codificação.
        let frame = slot_write_frame(Family::Gen2, 0, 12, [0xAA, 0x55, 0x11, 0x22], true)
            .expect("frame");
        assert_eq!(&frame[8..12], &[0xAA, 0x55, 0x11, 0x22]);
    }

    #[test]
    fn the_gen2_read_geometry_is_eight_pages_of_sixty_four_bytes() {
        let geometry = ReadGeometry::of(Family::Gen2);
        assert_eq!(geometry.pages, 8);
        assert_eq!(geometry.width, 64);
        assert_eq!(geometry.layer_bytes(), 512);
        // 16 slots por página.
        assert_eq!(geometry.locate(12), Some((0, 48)));
        assert_eq!(geometry.locate(15), Some((0, 60)));
        assert_eq!(geometry.locate(16), Some((1, 0)));
        assert_eq!(geometry.locate(127), Some((7, 60)));
        assert_eq!(geometry.locate(128), None);
    }

    #[test]
    fn the_yc500_read_geometry_is_the_bulk_page() {
        let geometry = ReadGeometry::of(Family::Yc500);
        assert_eq!(geometry.pages, 9);
        assert_eq!(geometry.width, 56);
        assert_eq!(geometry.layer_bytes(), 504);
        assert_eq!(geometry.locate(12), Some((0, 48)));
        assert_eq!(geometry.locate(14), Some((1, 0)));
        assert_eq!(geometry.locate(126), None);
        assert_eq!(geometry.locate(127), None);
    }

    #[test]
    fn the_slot_opcode_comes_from_the_wire_table() {
        assert_eq!(slot_opcode(Family::Gen2, LayerKind::Base), 0x0A);
        assert_eq!(slot_opcode(Family::Yc500, LayerKind::Base), 0x13);
    }
}
