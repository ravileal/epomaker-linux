//! O subcomando `magnetic`: o bloco do eixo magnético (`0xE5`/`0x65`) por tecla.
//!
//! O codec ([`royuan_codec::magnetic`]) sabe transformar bytes em milímetros e
//! milímetros em frames; o que faltava era a ordem em volta dele. Este módulo é
//! essa ordem, sem HID no meio: tudo passa pelo trait [`MagneticIo`], então um
//! firmware falso nos testes grava a sequência exata — leitura, escrita, pausas
//! — e as mesmas funções rodam no dispositivo real.
//!
//! # O que é lido
//!
//! A tabela de leitura do fornecedor ([`MAGNETISM_SUBS`]) é a autoridade sobre
//! quais sub-índices o `0xE5` devolve: `0`, `1`, `2`, `3`, `4`, `251` e os de
//! manutenção (`5`, `7`, `9`, `10`, `252`). O sub `6` (死区) é **escrito** pelo
//! fornecedor mas **não lido** por esse `GET` — por isso este módulo recusa uma
//! mudança de dead zone em vez de gravá-la às cegas, sem como conferir a
//! releitura.
//!
//! * [`MagneticSession::read_block`] lê só os campos que o modelo usa (20
//!   páginas no HE65 V2: quatro por campo em `0,1,2,3,4`) e devolve o
//!   [`MagneticBlock`] decodificado.
//! * [`MagneticSession::capture`] lê **todas** as 38 páginas da tabela, byte a
//!   byte, e é o que vai para o backup: é a mesma captura do caminho por região
//!   ([`crate::royuan_region`]), com a geometria de leitura do fornecedor.
//!
//! # Plano sem HID
//!
//! `plan` não abre dispositivo. O "antes" vem de uma base: o backup magnético em
//! disco (`--backup PATH`, ou o arquivo convencional da placa) quando existe, e
//! um bloco vazio — todas as teclas sem valor, como o fornecedor grava o que não
//! tem valor — quando não existe. O plano então compara os frames `0x65` do
//! alvo com os da base e mostra **só as páginas que mudam**, com o payload em
//! hex. No `set` a base é a captura ao vivo, então o plano impresso antes da
//! escrita é exatamente o que vai para o fio.
//!
//! # Escrita
//!
//! Só as páginas que diferem são enviadas (56 bytes de payload cada, o mesmo
//! corte do fornecedor), com o ritmo medido: 10 ms antes de cada transferência,
//! 5 ms entre páginas e 100 ms depois da última. Nenhum frame sai antes de o
//! backup estar gravado e relido do disco — quem garante a ordem é
//! [`MagneticSession::send`] só ser chamado depois de
//! [`save_magnetic_backup`].

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use epomaker_ops::{
    RegionBackup, RegionDump, RegionIdentity, RegionKind, RegionStatus, REGION_SCHEMA,
};
use royuan_codec::frame::{checksum_bit7, Report, REPORT_LEN};
use royuan_codec::magnetic::{
    counts_to_mm, mm_to_counts, MagneticBlock, MagneticError, MagneticField, MagneticModel,
};
use royuan_codec::read::MAGNETISM_SUBS;

/// `GET_MULTI_MAGNETISM` (`0xE5`).
pub const MAGNETIC_GET: u8 = 0xE5;
/// `SET_MULTI_MAGNETISM` (`0x65`).
pub const MAGNETIC_SET: u8 = 0x65;
/// Bytes que uma página de leitura entrega (o report inteiro, sem cabeçalho).
pub const READ_PAGE_BYTES: usize = REPORT_LEN;
/// Bytes úteis de uma página de escrita (o resto do report é padding).
pub const WRITE_PAGE_BYTES: usize = 56;
/// Pausa entre duas leituras de página (`READ_SPACING_MS` do caminho por região).
pub const READ_GAP_MS: u64 = 30;
/// Pausa antes de cada transferência de escrita (`SEND_TIME` do fornecedor).
pub const WRITE_PRE_MS: u64 = 10;
/// Pausa entre páginas de escrita.
pub const WRITE_PAGE_GAP_MS: u64 = 5;
/// Pausa depois da última transferência do lote.
pub const WRITE_POST_MS: u64 = 100;

/// O mínimo do fio que este módulo precisa: uma página de leitura e um frame de
/// escrita, com uma pausa entre eles.
///
/// O transporte real ([`crate::magnetic_cli`], sobre `epomaker_hid::Transport`)
/// e o dublê de firmware dos testes implementam o mesmo trait.
pub trait MagneticIo {
    /// Envia `[0xE5, sub, 1, página]` e devolve o report de 64 bytes como veio.
    fn read_page(&mut self, sub: u8, page: u8) -> Result<Report, String>;

    /// Envia um frame `0x65` já montado e conferido pelo codec.
    fn write_frame(&mut self, frame: &Report) -> Result<(), String>;

    /// Quem dorme entre as transferências. Os testes gravam a pausa em vez de
    /// esperá-la.
    fn pause(&mut self, wait: Duration) {
        std::thread::sleep(wait);
    }
}

/// Um `Box<dyn MagneticIo>` também é um canal: é o que deixa o comando escolher
/// entre o HID real e o dublê em tempo de execução.
impl<I: MagneticIo + ?Sized> MagneticIo for Box<I> {
    fn read_page(&mut self, sub: u8, page: u8) -> Result<Report, String> {
        (**self).read_page(sub, page)
    }

    fn write_frame(&mut self, frame: &Report) -> Result<(), String> {
        (**self).write_frame(frame)
    }

    fn pause(&mut self, wait: Duration) {
        (**self).pause(wait)
    }
}

/// Por que um plano, uma leitura ou uma escrita não pôde acontecer.
#[derive(Debug, thiserror::Error)]
pub enum MagneticCmdError {
    /// O codec recusou um valor, um índice ou um frame. A mensagem é a dele.
    #[error("{0}")]
    Codec(#[from] MagneticError),

    /// Timeout, eco ou falha de transporte — nada a ver com o codec.
    #[error("{0}")]
    Io(String),

    /// O backup não pôde ser gravado ou relido.
    #[error("backup: {0}")]
    Backup(String),

    /// Uso errado da linha de comando (falta uma mudança, valor ilegível).
    #[error("{0}")]
    Usage(String),

    /// Tecla fora do bloco do modelo.
    #[error("tecla {index} está fora das {keys} teclas do modelo")]
    Key { index: u16, keys: u16 },

    /// Campo que o `0xE5` desta placa não devolve.
    #[error(
        "o bloco 0xE5 desta placa não carrega {field} (o fornecedor escreve esse sub mas não o \
         lê); sem releitura não há como conferir, então nada foi escrito"
    )]
    NotReadable { field: &'static str },

    /// O plano precisaria reenviar uma página com uma tecla que a leitura
    /// devolveu como sentinela (não lida) e não há valor cru para preservar.
    #[error(
        "tecla {index} não foi lida nesta placa (sentinela 0xFFFF/0x0000) e o plano não tem o \
         valor cru para reenviar; recusado em vez de gravar 0 — passe o valor explicitamente"
    )]
    Unread { index: u16 },
}

/// Um campo com o valor que se quer gravar.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Change {
    pub field: MagneticField,
    pub mm: f32,
}

/// O que uma leitura devolveu, além do bloco decodificado.
#[derive(Clone, Debug)]
pub struct Reading {
    pub block: MagneticBlock,
    pub pages_read: usize,
    pub fields_read: Vec<MagneticField>,
}

/// O bloco inteiro como a placa o guarda, byte a byte, mais a decodificação.
#[derive(Clone, Debug)]
pub struct Capture {
    /// As 38 páginas de 64 bytes da tabela do fornecedor, na ordem
    /// [`MAGNETISM_SUBS`] — o mesmo blob do caminho por região.
    pub blob: Vec<u8>,
    pub block: MagneticBlock,
    pub pages_read: usize,
}

/// Uma linha do plano: um campo e o antes/depois em milímetros e em counts.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanRow {
    pub field: MagneticField,
    pub before: Option<f32>,
    pub after: f32,
    pub before_counts: Option<u16>,
    pub after_counts: u16,
    /// A base veio de uma leitura e a tecla não tinha valor nesse campo
    /// (sentinela 0xFFFF ou 0x0000): a tecla não foi lida, e o plano só a
    /// escreve porque o valor foi passado explicitamente.
    pub before_unread: bool,
}

/// O plano completo de uma tecla: os valores e as páginas que mudam.
#[derive(Clone, Debug)]
pub struct MagneticPlan {
    pub model: MagneticModel,
    pub key: u16,
    pub rows: Vec<PlanRow>,
    /// Frames `0x65` que diferem da base, em ordem de sub e de página.
    pub frames: Vec<Report>,
    /// Total de páginas que o modelo usa nos campos do plano (o denominador).
    pub model_pages: usize,
}

impl MagneticPlan {
    /// Quantas páginas de cada sub serão enviadas.
    pub fn pages_per_sub(&self) -> Vec<(u8, usize)> {
        let mut out: Vec<(u8, usize)> = Vec::new();
        for frame in &self.frames {
            match out.iter_mut().find(|(sub, _)| *sub == frame[1]) {
                Some((_, count)) => *count += 1,
                None => out.push((frame[1], 1)),
            }
        }
        out
    }

    pub fn total_pages(&self) -> usize {
        self.frames.len()
    }
}

/// O resultado da releitura depois da escrita.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Applied,
    Divergent {
        field: MagneticField,
        key: u16,
        expected: f32,
        read: Option<f32>,
    },
    Timeout(String),
}

/// Sessão sobre um canal magnético: modelo, ritmo e contadores.
pub struct MagneticSession<IO: MagneticIo> {
    io: IO,
    model: MagneticModel,
    read_gap: Duration,
    pre_write: Duration,
    page_gap: Duration,
    post_write: Duration,
    reads: usize,
    writes: usize,
}

impl<IO: MagneticIo> MagneticSession<IO> {
    pub fn new(io: IO, model: MagneticModel) -> Self {
        Self {
            io,
            model,
            read_gap: Duration::from_millis(READ_GAP_MS),
            pre_write: Duration::from_millis(WRITE_PRE_MS),
            page_gap: Duration::from_millis(WRITE_PAGE_GAP_MS),
            post_write: Duration::from_millis(WRITE_POST_MS),
            reads: 0,
            writes: 0,
        }
    }

    /// Ritmo de escrita (padrão: 10 ms antes, 5 ms entre páginas, 100 ms depois).
    pub fn with_pacing(mut self, before: Duration, between: Duration, after: Duration) -> Self {
        self.pre_write = before;
        self.page_gap = between;
        self.post_write = after;
        self
    }

    /// Espaço entre páginas de leitura.
    pub fn with_read_gap(mut self, gap: Duration) -> Self {
        self.read_gap = gap;
        self
    }

    pub fn model(&self) -> MagneticModel {
        self.model
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    pub fn writes(&self) -> usize {
        self.writes
    }

    pub fn io(&self) -> &IO {
        &self.io
    }

    pub fn io_mut(&mut self) -> &mut IO {
        &mut self.io
    }

    pub fn into_inner(self) -> IO {
        self.io
    }

    fn pause_read(&mut self) {
        let gap = self.read_gap;
        self.io.pause(gap);
    }

    fn read_page(&mut self, sub: u8, page: u8) -> Result<Report, MagneticCmdError> {
        let reply = self.io.read_page(sub, page).map_err(|reason| {
            MagneticCmdError::Io(format!("GET 0xE5 sub {sub} página {page}: {reason}"))
        })?;
        self.reads += 1;
        Ok(reply)
    }

    /// Lê só os campos que o modelo usa (20 páginas no HE65 V2) e decodifica.
    pub fn read_block(&mut self) -> Result<Reading, MagneticCmdError> {
        let mut frames = Vec::new();
        let mut fields_read = Vec::new();
        let mut pages_read = 0usize;
        for (sub, pages) in MAGNETISM_SUBS {
            let Some(field) = MagneticField::from_sub(sub) else {
                continue;
            };
            if !self.model.fields().contains(&field) {
                continue;
            }
            let mut payload = Vec::new();
            for page in 0..pages {
                if pages_read > 0 {
                    self.pause_read();
                }
                let reply = self.read_page(sub, page)?;
                payload.extend_from_slice(&reply);
                pages_read += 1;
            }
            let want = self.model.block_bytes();
            payload.truncate(want);
            payload.resize(want, 0);
            frames.extend(frames_from_payload(sub, &payload)?);
            fields_read.push(field);
        }
        let block = MagneticBlock::decode(self.model, &frames)?;
        Ok(Reading {
            block,
            pages_read,
            fields_read,
        })
    }

    /// Lê o bloco inteiro como a placa o guarda — todas as páginas da tabela —
    /// e devolve o blob byte a byte junto com a decodificação.
    pub fn capture(&mut self) -> Result<Capture, MagneticCmdError> {
        let mut blob = Vec::new();
        let mut pages_read = 0usize;
        for (sub, pages) in MAGNETISM_SUBS {
            for page in 0..pages {
                if pages_read > 0 {
                    self.pause_read();
                }
                let reply = self.read_page(sub, page)?;
                blob.extend_from_slice(&reply);
                pages_read += 1;
            }
        }
        let frames = frames_from_region_blob(&blob, self.model);
        let block = MagneticBlock::decode(self.model, &frames)?;
        Ok(Capture {
            blob,
            block,
            pages_read,
        })
    }

    /// Monta o plano de uma tecla contra uma base conhecida, sem tocar no fio.
    ///
    /// A base é o estado atual (no `set`) ou o backup em disco (no `plan`). Só
    /// as páginas cujo conteúdo muda entram no plano; uma página cujo payload é
    /// idêntico ao da base não é reenviada.
    pub fn plan(
        &self,
        base: &MagneticBlock,
        key: u16,
        changes: &[Change],
    ) -> Result<MagneticPlan, MagneticCmdError> {
        plan_changes(self.model, base, key, changes)
    }

    /// Envia as páginas do plano com o ritmo do fornecedor.
    pub fn send(&mut self, plan: &MagneticPlan) -> Result<usize, MagneticCmdError> {
        let mut sent = 0usize;
        for frame in &plan.frames {
            self.io.pause(self.pre_write);
            if sent > 0 {
                self.io.pause(self.page_gap);
            }
            self.io.write_frame(frame).map_err(|reason| {
                MagneticCmdError::Io(format!(
                    "SET 0x65 sub {} página {}: {reason}",
                    frame[1], frame[3]
                ))
            })?;
            self.writes += 1;
            sent += 1;
        }
        if sent > 0 {
            self.io.pause(self.post_write);
        }
        Ok(sent)
    }
}

/// Monta o plano de uma tecla contra uma base conhecida, sem tocar no fio.
///
/// A base é o estado atual (no `set`) ou o backup em disco (no `plan`). Só as
/// páginas cujo payload muda entram no plano: uma página idêntica à da base não
/// é reenviada, e a escrita fica restrita ao que de fato difere.
pub fn plan_changes(
    model: MagneticModel,
    base: &MagneticBlock,
    key: u16,
    changes: &[Change],
) -> Result<MagneticPlan, MagneticCmdError> {
    if changes.is_empty() {
        return Err(MagneticCmdError::Usage(
            "nenhuma mudança: passe --travel, --lift, --rt-press, --rt-lift ou --dynamic".to_string(),
        ));
    }
    if key >= model.keys {
        return Err(MagneticCmdError::Key {
            index: key,
            keys: model.keys,
        });
    }
    let mut target = base.clone();
    {
        let slot = target.key_mut(key).ok_or(MagneticCmdError::Key {
            index: key,
            keys: model.keys,
        })?;
        for change in changes {
            if !model.fields().contains(&change.field)
                || !MAGNETISM_SUBS
                    .iter()
                    .any(|(sub, _)| *sub == change.field.sub())
            {
                return Err(MagneticCmdError::NotReadable {
                    field: change.field.name(),
                });
            }
            slot.set(change.field, Some(change.mm))?;
        }
    }

    let current_frames = base.encode().map_err(|error| match error {
        MagneticError::UnsetKey { index, .. } => MagneticCmdError::Unread { index },
        other => MagneticCmdError::Codec(other),
    })?;
    let target_frames = target.encode().map_err(|error| match error {
        MagneticError::UnsetKey { index, .. } => MagneticCmdError::Unread { index },
        other => MagneticCmdError::Codec(other),
    })?;
    let mut current: BTreeMap<(u8, u8), Report> = BTreeMap::new();
    for frame in current_frames {
        current.insert((frame[1], frame[3]), frame);
    }
    let mut frames = Vec::new();
    for frame in target_frames {
        match current.get(&(frame[1], frame[3])) {
            Some(old) if *old == frame => {}
            _ => frames.push(frame),
        }
    }

    let mut rows = Vec::new();
    for change in changes {
        let slot = base.key(key);
        let before = slot.and_then(|slot| slot.get(change.field));
        // A tecla não tinha valor na base e a base veio de uma leitura: o slot
        // está sem leitura (sentinela). O valor só entra porque foi passado
        // explicitamente nesta mudança.
        let before_unread = before.is_none()
            && base
                .raw_count(key, change.field)
                .is_some_and(|raw| raw == 0 || raw == u16::MAX);
        rows.push(PlanRow {
            field: change.field,
            before,
            after: counts_to_mm(
                mm_to_counts(change.mm, model.precision)?,
                model.precision,
            ),
            before_counts: before
                .map(|mm| mm_to_counts(mm, model.precision))
                .transpose()?,
            after_counts: mm_to_counts(change.mm, model.precision)?,
            before_unread,
        });
    }

    let mut touched: Vec<MagneticField> = Vec::new();
    for row in &rows {
        if !touched.contains(&row.field) {
            touched.push(row.field);
        }
    }
    let model_pages = touched.len() * model.write_pages();

    Ok(MagneticPlan {
        model,
        key,
        rows,
        frames,
        model_pages,
    })
}

/// Compara a releitura com o que o plano pediu, tecla a tecla.
///
/// A tolerância é meio count da precisão do modelo: o fio só guarda múltiplos
/// do passo, então `1.234 mm` a 0.01 mm volta como `1.23 mm` e isso é aplicado,
/// não divergência.
pub fn verify(plan: &MagneticPlan, actual: &MagneticBlock) -> Verdict {
    let tol = plan.model.precision.mm_per_count() / 2.0 + 1e-4;
    for row in &plan.rows {
        let read = actual.key(plan.key).and_then(|slot| slot.get(row.field));
        match read {
            Some(mm) if (mm - row.after).abs() <= tol => {}
            other => {
                return Verdict::Divergent {
                    field: row.field,
                    key: plan.key,
                    expected: row.after,
                    read: other,
                }
            }
        }
    }
    Verdict::Applied
}

/// Grava o backup magnético (região `Magnetic`, schema 3) e relê o arquivo.
///
/// A releitura é a do próprio [`RegionBackup::save`]: digest igual ou erro. Um
/// erro aqui aborta antes de qualquer frame.
pub fn save_magnetic_backup(
    capture: &Capture,
    family: epomaker_ops::BoardFamily,
    identity: RegionIdentity,
    note: &str,
    path: &Path,
) -> Result<usize, MagneticCmdError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|error| MagneticCmdError::Backup(format!("{}: {error}", parent.display())))?;
        }
    }
    let backup = RegionBackup {
        schema: REGION_SCHEMA,
        family,
        scope: family.scope().to_string(),
        identity,
        note: note.to_string(),
        regions: vec![RegionDump {
            kind: RegionKind::Magnetic,
            status: RegionStatus::Supported,
            bytes: capture.blob.clone(),
        }],
    };
    backup
        .save(path)
        .map_err(|error| MagneticCmdError::Backup(error.to_string()))?;
    Ok(capture.blob.len())
}

/// O que um `set` fez, na ordem em que fez.
#[derive(Clone, Debug)]
pub struct SetOutcome {
    /// Páginas lidas na captura que virou backup.
    pub capture_pages: usize,
    /// Bytes gravados no arquivo de backup (o blob da região magnetic).
    pub backup_bytes: usize,
    pub plan: MagneticPlan,
    pub frames_sent: usize,
}

/// Captura → backup em disco → plano → escrita: a ordem inteira do `set`.
///
/// A garantia mora aqui, não na CLI: o backup é gravado (e relido, pelo
/// [`RegionBackup::save`]) **antes** do primeiro frame. Se a captura falhar, o
/// erro sobe sem que nenhum `write_frame` seja chamado; se a gravação falhar,
/// também. O callback `show` roda entre o backup e a escrita, que é onde a CLI
/// imprime o plano e os frames em hex.
pub fn write_with_backup<IO, F>(
    session: &mut MagneticSession<IO>,
    key: u16,
    changes: &[Change],
    family: epomaker_ops::BoardFamily,
    identity: RegionIdentity,
    backup_path: &Path,
    mut show: F,
) -> Result<SetOutcome, MagneticCmdError>
where
    IO: MagneticIo,
    F: FnMut(&MagneticPlan, usize),
{
    let capture = session.capture()?;
    let backup_bytes = save_magnetic_backup(
        &capture,
        family,
        identity,
        "estado antes de `epomaker magnetic set`",
        backup_path,
    )?;
    let plan = session.plan(&capture.block, key, changes)?;
    show(&plan, backup_bytes);
    let frames_sent = session.send(&plan)?;
    Ok(SetOutcome {
        capture_pages: capture.pages_read,
        backup_bytes,
        plan,
        frames_sent,
    })
}

/// Carrega um backup e devolve o blob da região magnética, se ele a tiver.
pub fn load_magnetic_backup(path: &Path) -> Result<(RegionBackup, Vec<u8>), MagneticCmdError> {
    let backup = RegionBackup::load(path)
        .map_err(|error| MagneticCmdError::Backup(error.to_string()))?;
    let bytes = backup
        .regions
        .iter()
        .find(|dump| dump.kind == RegionKind::Magnetic)
        .filter(|dump| dump.status.is_supported())
        .map(|dump| dump.bytes.clone())
        .ok_or_else(|| {
            MagneticCmdError::Usage(format!(
                "o backup {} não tem a região magnetic capturada (schema {}); capture com \
                 `epomaker magnetic set` ou `epomaker backup` antes de restaurar",
                path.display(),
                backup.schema
            ))
        })?;
    Ok((backup, bytes))
}

/// Decodifica um blob de região (38 páginas de 64 bytes) no bloco do modelo.
pub fn block_from_region_blob(
    blob: &[u8],
    model: MagneticModel,
) -> Result<MagneticBlock, MagneticCmdError> {
    let frames = frames_from_region_blob(blob, model);
    Ok(MagneticBlock::decode(model, &frames)?)
}

/// Corta os bytes de um campo em frames `0x65` de 56 bytes de payload, com o
/// flag de último só na última página — a mesma paginação do fornecedor.
fn frames_from_payload(sub: u8, payload: &[u8]) -> Result<Vec<Report>, MagneticCmdError> {
    if payload.is_empty() {
        return Ok(Vec::new());
    }
    let pages = payload.len().div_ceil(WRITE_PAGE_BYTES);
    let mut frames = Vec::with_capacity(pages);
    for page in 0..pages {
        let start = page * WRITE_PAGE_BYTES;
        let end = (start + WRITE_PAGE_BYTES).min(payload.len());
        let mut frame: Report = [0u8; REPORT_LEN];
        frame[0] = MAGNETIC_SET;
        frame[1] = sub;
        frame[2] = 1;
        frame[3] = page as u8;
        frame[4] = u8::from(page + 1 == pages);
        frame[8..8 + (end - start)].copy_from_slice(&payload[start..end]);
        frame[7] = checksum_bit7(&frame);
        frames.push(frame);
    }
    Ok(frames)
}

/// Converte o blob de uma região (páginas de leitura) nos frames `0x65` que o
/// decodificador do codec entende.
fn frames_from_region_blob(blob: &[u8], model: MagneticModel) -> Vec<Report> {
    let mut frames = Vec::new();
    let mut offset = 0usize;
    for (sub, pages) in MAGNETISM_SUBS {
        let span = pages as usize * READ_PAGE_BYTES;
        if offset + span > blob.len() {
            break;
        }
        let Some(field) = MagneticField::from_sub(sub) else {
            offset += span;
            continue;
        };
        if !model.fields().contains(&field) {
            offset += span;
            continue;
        }
        let want = model.block_bytes();
        let mut payload = blob[offset..offset + span.min(want)].to_vec();
        payload.resize(want, 0);
        if let Ok(mut chunk) = frames_from_payload(sub, &payload) {
            frames.append(&mut chunk);
        }
        offset += span;
    }
    frames
}

/// Lê um valor em milímetros, com ou sem o sufixo `mm`.
pub fn parse_mm(text: &str) -> Result<f32, MagneticCmdError> {
    let trimmed = text.trim();
    let number = trimmed
        .strip_suffix("mm")
        .map(str::trim)
        .unwrap_or(trimmed);
    let value: f32 = number.parse().map_err(|_| {
        MagneticCmdError::Usage(format!(
            "`{text}` não é um valor em milímetros (use 1.20 ou 1.20mm)"
        ))
    })?;
    if !value.is_finite() {
        return Err(MagneticCmdError::Usage(format!(
            "`{text}` não é um número finito de milímetros"
        )));
    }
    Ok(value)
}

/// Nome curto de um campo, para as colunas do relatório.
pub fn field_label(field: MagneticField) -> &'static str {
    match field {
        MagneticField::Travel => "travel",
        MagneticField::Lift => "lift",
        MagneticField::RtPress => "rt-press",
        MagneticField::RtLift => "rt-lift",
        MagneticField::Dynamic => "dynamic",
        MagneticField::DeadZone => "dead-zone",
        MagneticField::TopDeadZone => "top-dead-zone",
    }
}

fn mm_cell(value: Option<f32>) -> String {
    match value {
        Some(mm) => format!("{mm:.2}"),
        None => "—".to_string(),
    }
}

/// As linhas de `magnetic read`.
pub fn render_read(reading: &Reading, model: MagneticModel, key: Option<u16>) -> Vec<String> {
    let mut lines = Vec::new();
    let with_value = reading
        .block
        .keys
        .iter()
        .filter(|slot| !slot.is_empty())
        .count();
    let unread = reading
        .block
        .keys
        .iter()
        .filter(|slot| reading.block.is_unread(slot.index))
        .count();
    let without_value = model.keys as usize - with_value;
    lines.push(format!(
        "bloco magnético: {} teclas, 2 bytes por tecla, precisão {} (1 count = {:.3} mm, ×{})",
        model.keys,
        model.precision.vendor_name(),
        model.precision.mm_per_count(),
        model.precision.step()
    ));
    lines.push(format!(
        "lido em {} páginas de 64 bytes: {}",
        reading.pages_read,
        reading
            .fields_read
            .iter()
            .map(|field| field_label(*field))
            .collect::<Vec<_>>()
            .join(", ")
    ));

    let fields: Vec<MagneticField> = reading.fields_read.clone();
    let header: Vec<String> = fields.iter().map(|f| format!("{:>10}", field_label(*f))).collect();
    lines.push(format!("{:>5} {}", "tecla", header.join(" ")));

    // Every slot is printed, so a key the board left as a sentinel shows "—"
    // instead of silently disappearing from the table.
    let keys: Vec<&royuan_codec::magnetic::MagneticKey> = reading
        .block
        .keys
        .iter()
        .filter(|slot| key.map_or(true, |wanted| slot.index == wanted))
        .collect();
    for slot in &keys {
        let cells: Vec<String> = fields
            .iter()
            .map(|field| format!("{:>10}", mm_cell(slot.get(*field))))
            .collect();
        lines.push(format!("{:>5} {}", slot.index, cells.join(" ")));
    }
    if keys.is_empty() {
        lines.push(format!(
            "tecla {} não está neste bloco (0..{})",
            key.unwrap_or(0),
            model.keys
        ));
    }
    lines.push(format!(
        "resumo: {with_value} de {} teclas com valor; {without_value} sem valor; {unread} com \
         sentinela de tecla não populada (—)",
        model.keys
    ));
    lines
}

/// As linhas de `magnetic plan`.
pub fn render_plan(plan: &MagneticPlan, base_note: &str) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(format!(
        "plano magnetic — tecla {} (modelo: {} teclas, precisão {} ×{})",
        plan.key,
        plan.model.keys,
        plan.model.precision.vendor_name(),
        plan.model.precision.step()
    ));
    lines.push(format!("base  : {base_note}"));
    lines.push(format!(
        "{:<12} {:>9} {:>9}      wire",
        "campo", "antes", "depois"
    ));
    for row in &plan.rows {
        let before = match (row.before, row.before_unread) {
            (Some(mm), _) => format!("{mm:.2} mm"),
            (None, true) => "— não lida".to_string(),
            (None, false) => "—".to_string(),
        };
        lines.push(format!(
            "{:<12} {:>9} {:>9}   {:>6} -> {:<6} counts",
            field_label(row.field),
            before,
            format!("{:.2} mm", row.after),
            row.before_counts
                .map(|count| count.to_string())
                .unwrap_or_else(|| "—".into()),
            row.after_counts
        ));
    }
    lines.push(format!(
        "frames 0x65: {} página(s) a enviar de {} que o campo usa{}",
        plan.total_pages(),
        plan.model_pages,
        plan.pages_per_sub()
            .iter()
            .map(|(sub, count)| format!(" (sub {sub}: {count})"))
            .collect::<Vec<_>>()
            .join("")
    ));
    for frame in &plan.frames {
        lines.push(format!(
            "  {} | {}",
            hex(&frame[..8]),
            hex(&frame[8..frame_used_len(frame, plan.model.block_bytes())])
        ));
    }
    lines
}

/// Quantos bytes do report um frame realmente usa: cabeçalho + payload da página.
fn frame_used_len(frame: &Report, block_bytes: usize) -> usize {
    let page = frame[3] as usize;
    let start = page * WRITE_PAGE_BYTES;
    let len = block_bytes.saturating_sub(start).min(WRITE_PAGE_BYTES);
    (8 + len).min(REPORT_LEN)
}

/// `65 00 01 00 01 00 00 f5`.
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Uma linha de veredito em PT-BR.
pub fn render_verdict(plan: &MagneticPlan, verdict: &Verdict, pages_sent: usize) -> String {
    match verdict {
        Verdict::Applied => format!(
            "veredito: aplicado — tecla {} conferida na releitura ({} página(s) escrita(s))",
            plan.key, pages_sent
        ),
        Verdict::Divergent {
            field,
            key,
            expected,
            read,
        } => format!(
            "veredito: divergente — tecla {} {} esperado {:.2} mm, lido {}; o teclado pode estar \
             em outro estado",
            key,
            field_label(*field),
            expected,
            read.map(|mm| format!("{mm:.2} mm"))
                .unwrap_or_else(|| "nada (a tecla voltou sem valor)".into())
        ),
        Verdict::Timeout(reason) => format!(
            "veredito: timeout — a releitura do bloco falhou ({reason}); {} página(s) foram \
             enviadas e o estado não pôde ser conferido",
            pages_sent
        ),
    }
}

/// Dublê de firmware magnético: guarda o bloco por sub e aplica os frames
/// `0x65` que chegam, para a releitura enxergar o que foi escrito.
///
/// É o backend de `EPOMAKER_SIM=1`, e o mesmo objeto que os testes usam para
/// exercitar `read`, `plan` e `set` sem hardware.
pub struct SimMagnetic {
    model: MagneticModel,
    fields: BTreeMap<u8, Vec<u8>>,
    apply_writes: bool,
    fail_reads: bool,
    pub writes: Vec<Report>,
    pub pauses: Vec<Duration>,
    pub reads: usize,
}

impl SimMagnetic {
    /// Um HE65 V2 de mentira com `travel` de 1.00 mm em toda tecla e `lift` de
    /// 1.20 mm nas 64 primeiras — valores no formato do fornecedor (counts).
    pub fn new(model: MagneticModel) -> Self {
        let mut fields = BTreeMap::new();
        for (sub, _) in MAGNETISM_SUBS {
            fields.insert(sub, vec![0u8; model.block_bytes()]);
        }
        let mut sim = Self {
            model,
            fields,
            apply_writes: true,
            fail_reads: false,
            writes: Vec::new(),
            pauses: Vec::new(),
            reads: 0,
        };
        let travel = mm_to_counts(1.00, model.precision).expect("1.00 mm é válido");
        let lift = mm_to_counts(1.20, model.precision).expect("1.20 mm é válido");
        for key in 0..model.keys as usize {
            sim.put_count(MagneticField::Travel, key, travel);
        }
        for key in 0..(model.keys as usize / 2) {
            sim.put_count(MagneticField::Lift, key, lift);
        }
        sim
    }

    /// O modelo que este dublê imita.
    pub fn model(&self) -> MagneticModel {
        self.model
    }

    /// Um bloco vazio, sem valor nenhum (o estado de fábrica de um campo).
    pub fn empty(model: MagneticModel) -> Self {
        let mut sim = Self::new(model);
        for (_, bytes) in sim.fields.iter_mut() {
            bytes.fill(0);
        }
        sim
    }

    /// Firmware que aceita os frames mas não os aplica: a releitura discorda.
    pub fn ignoring_writes(mut self) -> Self {
        self.apply_writes = false;
        self
    }

    /// Firmware que não responde à leitura: timeout na captura/releitura.
    pub fn failing_reads(mut self) -> Self {
        self.fail_reads = true;
        self
    }

    /// Grava um count cru numa tecla, para os testes plantarem sentinelas
    /// (`0xFFFF`) ou valores fora da grade que a placa real devolve.
    pub fn set_count(&mut self, field: MagneticField, key: u16, count: u16) {
        self.put_count(field, key as usize, count);
    }

    fn put_count(&mut self, field: MagneticField, key: usize, count: u16) {
        if let Some(bytes) = self.fields.get_mut(&field.sub()) {
            let at = key * 2;
            if at + 1 < bytes.len() {
                bytes[at..at + 2].copy_from_slice(&count.to_le_bytes());
            }
        }
    }
}

impl MagneticIo for SimMagnetic {
    fn read_page(&mut self, sub: u8, page: u8) -> Result<Report, String> {
        if self.fail_reads {
            return Err("timeout: a placa não respondeu ao 0xE5".to_string());
        }
        let bytes = self
            .fields
            .get(&sub)
            .ok_or_else(|| format!("sub {sub} não existe neste modelo"))?;
        let start = page as usize * READ_PAGE_BYTES;
        let mut report = [0u8; REPORT_LEN];
        if start < bytes.len() {
            let end = (start + READ_PAGE_BYTES).min(bytes.len());
            report[..end - start].copy_from_slice(&bytes[start..end]);
        }
        self.reads += 1;
        Ok(report)
    }

    fn write_frame(&mut self, frame: &Report) -> Result<(), String> {
        if frame[0] != MAGNETIC_SET {
            return Err(format!(
                "opcode {:#04x} não é SET_MULTI_MAGNETISM",
                frame[0]
            ));
        }
        let sub = frame[1];
        let page = frame[3] as usize;
        let bytes = self
            .fields
            .get_mut(&sub)
            .ok_or_else(|| format!("sub {sub} não existe neste modelo"))?;
        if self.apply_writes {
            let start = page * WRITE_PAGE_BYTES;
            if start < bytes.len() {
                let end = (start + WRITE_PAGE_BYTES).min(bytes.len());
                bytes[start..end].copy_from_slice(&frame[8..8 + (end - start)]);
            }
        }
        self.writes.push(*frame);
        Ok(())
    }

    fn pause(&mut self, wait: Duration) {
        self.pauses.push(wait);
    }
}
