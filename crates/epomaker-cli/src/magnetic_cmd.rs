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
//! # Plano sem base inventada
//!
//! `plan` só monta frames sobre bytes que existem. A base é **sempre** uma
//! leitura: a do `0xE5` feita agora (read-only, segura) ou, quando o operador
//! passa `--backup PATH` de propósito, o blob daquele arquivo. As duas nunca se
//! misturam: o plano imprime `base: leitura da placa` ou `base: arquivo X`, e
//! não existe o antigo "bloco vazio quando não há backup" — uma leitura que
//! falha ou volta vazia é recusada, sem plano e sem frame.
//!
//! Os frames saem do **payload lido**, byte a byte: só os dois bytes da tecla
//! alvo, no campo alterado, são reescritos. Todo o resto — outras teclas,
//! outros campos e as sentinelas `0xFFFF`/`0x0000` — é reenviado idêntico.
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
use std::path::{Path, PathBuf};
use std::time::Duration;

use epomaker_ops::{
    RegionBackup, RegionDump, RegionIdentity, RegionKind, RegionStatus, REGION_SCHEMA,
};
use royuan_codec::frame::{checksum_bit7, Report, REPORT_LEN};
use royuan_codec::magnetic::{
    counts_to_mm, is_unset_count, mm_to_counts, MagneticBlock, MagneticError, MagneticField,
    MagneticModel,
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
#[derive(Debug)]
pub enum MagneticCmdError {
    /// O codec recusou um valor, um índice ou um frame. A mensagem é a dele.
    Codec(MagneticError),

    /// Timeout, eco ou falha de transporte — nada a ver com o codec.
    Io(String),

    /// O backup não pôde ser gravado ou relido.
    Backup(String),

    /// Uso errado da linha de comando (falta uma mudança, valor ilegível).
    Usage(String),

    /// Tecla fora do bloco do modelo.
    Key { index: u16, keys: u16 },

    /// Campo que o `0xE5` desta placa não devolve.
    NotReadable { field: &'static str },

    /// O plano precisaria reenviar uma página com uma tecla que a leitura
    /// devolveu como sentinela (não lida) e não há valor cru para preservar.
    Unread { index: u16 },

    /// Não há base: a leitura falhou, voltou vazia, ou o campo alvo não veio.
    /// Sem base não existe plano — nunca se grava sobre um bloco inventado.
    NoBase(String),

    /// O frame montado divergiria do lido fora dos bytes da tecla alvo. É a
    /// trava de último recurso do contrato "só a tecla alvo muda".
    OutOfScope { field: &'static str, key: u16 },
}

impl std::fmt::Display for MagneticCmdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MagneticCmdError::Codec(error) => write!(f, "{error}"),
            MagneticCmdError::Io(text) => write!(f, "{text}"),
            MagneticCmdError::Backup(reason) => {
                write!(f, "{}", rust_i18n::t!("cli.magnetic.backup", a0 = reason))
            }
            MagneticCmdError::Usage(text) => write!(f, "{text}"),
            MagneticCmdError::Key { index, keys } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.magnetic.key_is_outside_the_model_s",
                    a0 = index,
                    a1 = keys
                )
            ),
            MagneticCmdError::NotReadable { field } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.magnetic.this_board_s_0xe5_block_does", a0 = field)
            ),
            MagneticCmdError::Unread { index } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.magnetic.key_was_not_read_on_this", a0 = index)
            ),
            MagneticCmdError::NoBase(reason) => write!(
                f,
                "{}",
                rust_i18n::t!("cli.magnetic.refused_no_plan_was_built_and", a0 = reason)
            ),
            MagneticCmdError::OutOfScope { field, key } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.magnetic.the_field_frame_would_differ_from",
                    a0 = field,
                    a1 = key
                )
            ),
        }
    }
}

impl std::error::Error for MagneticCmdError {}

impl From<MagneticError> for MagneticCmdError {
    fn from(error: MagneticError) -> Self {
        MagneticCmdError::Codec(error)
    }
}

/// De onde veio a base de um plano. Nunca é inferida nem misturada: o plano
/// imprime exatamente uma destas origens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BaseSource {
    /// A leitura `0xE5` feita agora, nesta sessão.
    Board,
    /// O blob da região `magnetic` de um arquivo passado explicitamente.
    File(PathBuf),
}

impl BaseSource {
    /// `base: leitura da placa` / `base: arquivo X`.
    pub fn label(&self) -> String {
        match self {
            BaseSource::Board => rust_i18n::t!("cli.magnetic.board_read").to_string(),
            BaseSource::File(path) => {
                rust_i18n::t!("cli.magnetic.file", a0 = path.display()).to_string()
            }
        }
    }
}

/// A base de um plano: os bytes como foram lidos, o bloco decodificado e a
/// procedência. Construída só por uma leitura de placa ou por um arquivo.
#[derive(Clone, Debug)]
pub struct MagneticBase {
    pub capture: Capture,
    pub source: BaseSource,
}

impl MagneticBase {
    pub fn new(capture: Capture, source: BaseSource) -> Self {
        Self { capture, source }
    }

    pub fn label(&self) -> String {
        self.source.label()
    }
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

impl Capture {
    /// Reconstrói uma captura a partir de um blob já lido (o da região
    /// `magnetic` de um arquivo). É o único jeito de uma base de arquivo virar
    /// plano, e ele não inventa byte nenhum.
    pub fn from_blob(blob: Vec<u8>, model: MagneticModel) -> Result<Self, MagneticCmdError> {
        let frames = frames_from_region_blob(&blob, model);
        let block = MagneticBlock::decode(model, &frames)?;
        let pages_read = blob.len() / READ_PAGE_BYTES;
        Ok(Capture {
            blob,
            block,
            pages_read,
        })
    }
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

/// Uma tecla que o plano **não** tocou e que mesmo assim mudou na releitura.
#[derive(Clone, Debug, PartialEq)]
pub struct CollateralChange {
    pub key: u16,
    pub field: MagneticField,
    /// Counts crus que a base lida tinha.
    pub expected: u16,
    /// Counts crus que a releitura devolveu (None = sem valor nem sentinela).
    pub read: Option<u16>,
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
    /// O valor da tecla alvo pode ter chegado, mas a releitura mostra outra
    /// tecla (ou outro campo) diferente da base lida. Nada além do alvo podia
    /// mudar: o veredito é falha, com a lista do que mudou.
    Collateral {
        changes: Vec<CollateralChange>,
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
            MagneticCmdError::Io(
                rust_i18n::t!(
                    "cli.magnetic.get_0xe5_sub_page",
                    a0 = sub,
                    a1 = page,
                    a2 = reason
                )
                .to_string(),
            )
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

    /// Monta o plano de uma tecla contra uma base lida, sem tocar no fio.
    ///
    /// A base é a captura desta sessão (leitura da placa) ou o blob de um
    /// arquivo escolhido explicitamente. Só as páginas cujo conteúdo muda entram
    /// no plano, e os bytes fora da tecla alvo são os da base, byte a byte.
    pub fn plan(
        &self,
        base: &Capture,
        key: u16,
        changes: &[Change],
    ) -> Result<MagneticPlan, MagneticCmdError> {
        plan_from_capture(base, key, changes)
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
                MagneticCmdError::Io(
                    rust_i18n::t!(
                        "cli.magnetic.set_0x65_sub_page",
                        a0 = frame[1],
                        a1 = frame[3],
                        a2 = reason
                    )
                    .to_string(),
                )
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

/// Onde um campo vive no blob da captura: `(offset, bytes)`.
///
/// O blob tem as 38 páginas na ordem de [`MAGNETISM_SUBS`], então o offset de um
/// campo não é `sub * algo` — tem de ser caminhado.
fn field_offset(field: MagneticField) -> Option<(usize, usize)> {
    let mut offset = 0usize;
    for (sub, pages) in MAGNETISM_SUBS {
        let span = pages as usize * READ_PAGE_BYTES;
        if sub == field.sub() {
            return Some((offset, span));
        }
        offset += span;
    }
    None
}

/// Os bytes de um campo exatamente como vieram na leitura (2 por tecla), ou
/// `None` quando o blob não tem esse campo.
pub fn field_payload_from_blob(
    blob: &[u8],
    model: MagneticModel,
    field: MagneticField,
) -> Option<Vec<u8>> {
    let (offset, span) = field_offset(field)?;
    if offset + span > blob.len() {
        return None;
    }
    let want = model.block_bytes();
    let mut payload = blob[offset..offset + span.min(want)].to_vec();
    payload.resize(want, 0);
    Some(payload)
}

/// O count cru de uma tecla num campo, direto do blob lido.
fn blob_count(blob: &[u8], key: u16, field: MagneticField) -> Option<u16> {
    let (offset, span) = field_offset(field)?;
    let at = offset + key as usize * 2;
    if at + 1 >= (offset + span).min(blob.len()) {
        return None;
    }
    Some(u16::from_le_bytes([blob[at], blob[at + 1]]))
}

/// O count cru de uma tecla num bloco decodificado (valor em mm ou a sentinela
/// que a leitura lembrou).
pub fn block_count(block: &MagneticBlock, key: u16, field: MagneticField) -> Option<u16> {
    let slot = block.key(key)?;
    match slot.get(field) {
        Some(mm) => mm_to_counts(mm, block.model.precision).ok(),
        None => block.raw_count(key, field),
    }
}

/// A base existe e tem valor? Uma leitura que falhou, voltou só com página
/// vazia, ou um bloco todo sem valor não é base de plano nenhum.
pub fn ensure_base_usable(capture: &Capture) -> Result<(), MagneticCmdError> {
    if capture.pages_read == 0 || capture.blob.is_empty() {
        return Err(MagneticCmdError::NoBase(
            rust_i18n::t!("cli.magnetic.the_0xe5_read_returned_no_page").to_string(),
        ));
    }
    if capture.block.keys.iter().all(|slot| slot.is_empty()) {
        return Err(MagneticCmdError::NoBase(
            rust_i18n::t!("cli.magnetic.the_0xe5_read_decoded_all_128").to_string(),
        ));
    }
    Ok(())
}

/// Todo o payload de um campo é sentinela (`0x0000`/`0xFFFF`)?
fn payload_is_all_unset(payload: &[u8]) -> bool {
    payload
        .chunks_exact(2)
        .all(|pair| is_unset_count(u16::from_le_bytes([pair[0], pair[1]])))
}

/// O frame novo difere do lido só nos dois bytes da tecla `key` (e nos bytes de
/// cabeçalho que mudam por construção: `last` e checksum)?
fn frames_touch_only_key(
    sub: u8,
    old: &[Report],
    new: &[Report],
    key: u16,
) -> Result<(), MagneticCmdError> {
    let field = MagneticField::from_sub(sub);
    let field_name = field.map(field_label).unwrap_or("sub");
    if old.len() != new.len() {
        return Err(MagneticCmdError::OutOfScope {
            field: field_name,
            key,
        });
    }
    for (old, new) in old.iter().zip(new.iter()) {
        let page = old[3] as usize;
        for (at, (before, after)) in old.iter().zip(new.iter()).enumerate() {
            if before == after {
                continue;
            }
            // `last` (4) e o checksum (7) mudam quando o payload muda; o resto
            // do cabeçalho não pode mudar.
            if at == 4 || at == 7 {
                continue;
            }
            if at < WRITE_HEADER_BYTES {
                return Err(MagneticCmdError::OutOfScope {
                    field: field_name,
                    key,
                });
            }
            let index = page * (WRITE_PAGE_BYTES / 2) + (at - WRITE_HEADER_BYTES) / 2;
            if index != key as usize {
                return Err(MagneticCmdError::OutOfScope {
                    field: field_name,
                    key,
                });
            }
        }
    }
    Ok(())
}

/// Número de bytes de cabeçalho num frame `0x65` (o payload começa no 8).
const WRITE_HEADER_BYTES: usize = 8;

/// Monta o plano de uma tecla sobre a base **lida**, sem tocar no fio.
///
/// Os frames nascem do payload da captura: a única coisa que muda são os dois
/// bytes da tecla alvo, no campo alterado. Outras teclas, outros campos e as
/// sentinelas saem byte a byte como vieram — e [`frames_touch_only_key`] recusa
/// se algum dia isso deixar de valer.
///
/// Sem base utilizável — leitura falha, vazia, ou campo alvo todo sentinela —
/// devolve [`MagneticCmdError::NoBase`] e nenhum frame.
pub fn plan_from_capture(
    capture: &Capture,
    key: u16,
    changes: &[Change],
) -> Result<MagneticPlan, MagneticCmdError> {
    let model = capture.block.model;
    if changes.is_empty() {
        return Err(MagneticCmdError::Usage(
            rust_i18n::t!("cli.magnetic.no_change_pass_travel_lift_rt").to_string(),
        ));
    }
    if key >= model.keys {
        return Err(MagneticCmdError::Key {
            index: key,
            keys: model.keys,
        });
    }
    ensure_base_usable(capture)?;
    let base = &capture.block;

    for change in changes {
        if !model.fields().contains(&change.field) || field_offset(change.field).is_none() {
            return Err(MagneticCmdError::NotReadable {
                field: change.field.name(),
            });
        }
        // A faixa é a do codec, com a mensagem dele: nada entra no payload sem
        // passar pelo mesmo portão que a escrita sempre passou.
        let range = change.field.range();
        if !change.mm.is_finite() {
            return Err(MagneticCmdError::Codec(MagneticError::NotFinite {
                field: change.field.name(),
                value: change.mm,
            }));
        }
        if !range.contains(change.mm) {
            return Err(MagneticCmdError::Codec(MagneticError::Range {
                field: change.field.name(),
                value: change.mm,
                min: range.min,
                max: range.max,
            }));
        }
    }

    // Um payload de trabalho por campo; só ele é remexido.
    let mut edited: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
    for change in changes {
        let sub = change.field.sub();
        if !edited.contains_key(&sub) {
            let payload =
                field_payload_from_blob(&capture.blob, model, change.field).ok_or_else(|| {
                    MagneticCmdError::NoBase(
                        rust_i18n::t!(
                            "cli.magnetic.the_read_baseline_does_not_have",
                            a0 = field_label(change.field)
                        )
                        .to_string(),
                    )
                })?;
            if payload_is_all_unset(&payload) {
                return Err(MagneticCmdError::NoBase(
                    rust_i18n::t!(
                        "cli.magnetic.field_came_back_empty_in_the",
                        a0 = field_label(change.field),
                        a1 = model.keys
                    )
                    .to_string(),
                ));
            }
            edited.insert(sub, payload);
        }
        let counts = mm_to_counts(change.mm, model.precision)?;
        let buffer = edited.get_mut(&sub).expect("inserido acima");
        let at = key as usize * 2;
        buffer[at..at + 2].copy_from_slice(&counts.to_le_bytes());
    }

    let mut frames = Vec::new();
    for (sub, new_payload) in &edited {
        let field =
            MagneticField::from_sub(*sub).ok_or(MagneticCmdError::NotReadable { field: "sub" })?;
        let old_payload =
            field_payload_from_blob(&capture.blob, model, field).ok_or_else(|| {
                MagneticCmdError::NoBase(
                    rust_i18n::t!(
                        "cli.magnetic.the_read_baseline_does_not_have_2",
                        a0 = field_label(field)
                    )
                    .to_string(),
                )
            })?;
        let old_frames = frames_from_payload(*sub, &old_payload)?;
        let new_frames = frames_from_payload(*sub, new_payload)?;
        frames_touch_only_key(*sub, &old_frames, &new_frames, key)?;
        for (old, new) in old_frames.iter().zip(new_frames.iter()) {
            if old != new {
                frames.push(*new);
            }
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
            after: counts_to_mm(mm_to_counts(change.mm, model.precision)?, model.precision),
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

/// Compara a releitura com o plano **e** com a base lida, tecla a tecla.
///
/// Duas coisas são conferidas:
///
/// 1. a tecla alvo, em cada campo alterado, está no valor pedido (tolerância de
///    meio count da precisão: `1.234 mm` vira `1.23 mm` no fio);
/// 2. nenhuma outra tecla, em nenhum campo que a leitura cobre, saiu do que a
///    base tinha. Se saiu, o veredito é [`Verdict::Collateral`] com a lista — o
///    plano era para mexer numa tecla só.
pub fn verify(plan: &MagneticPlan, base: &Capture, actual: &MagneticBlock) -> Verdict {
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

    let mut changes: Vec<CollateralChange> = Vec::new();
    for key_index in 0..plan.model.keys {
        for field in plan.model.fields() {
            if key_index == plan.key && plan.rows.iter().any(|row| row.field == field) {
                continue;
            }
            let Some(expected) = blob_count(&base.blob, key_index, field) else {
                continue;
            };
            let read = block_count(actual, key_index, field);
            if read != Some(expected) {
                changes.push(CollateralChange {
                    key: key_index,
                    field,
                    expected,
                    read,
                });
            }
        }
    }
    if !changes.is_empty() {
        return Verdict::Collateral { changes };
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
            std::fs::create_dir_all(parent).map_err(|error| {
                MagneticCmdError::Backup(
                    rust_i18n::t!("cli.common.text", a0 = parent.display(), a1 = error).to_string(),
                )
            })?;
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
    /// A base lida, guardada para a releitura ser comparada contra ela.
    pub capture: Capture,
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
    ensure_base_usable(&capture)?;
    // O plano nasce dos bytes lidos, antes do primeiro frame; se ele recusa
    // (base vazia, campo sem valor), nada é gravado nem enviado.
    let plan = plan_from_capture(&capture, key, changes)?;
    let backup_bytes = save_magnetic_backup(
        &capture,
        family,
        identity,
        &rust_i18n::t!("cli.magnetic.state_before_epomaker_magnetic_set"),
        backup_path,
    )?;
    show(&plan, backup_bytes);
    let frames_sent = session.send(&plan)?;
    Ok(SetOutcome {
        capture_pages: capture.pages_read,
        backup_bytes,
        plan,
        frames_sent,
        capture,
    })
}

/// Carrega um backup e devolve o blob da região magnética, se ele a tiver.
pub fn load_magnetic_backup(path: &Path) -> Result<(RegionBackup, Vec<u8>), MagneticCmdError> {
    let backup =
        RegionBackup::load(path).map_err(|error| MagneticCmdError::Backup(error.to_string()))?;
    let bytes = backup
        .regions
        .iter()
        .find(|dump| dump.kind == RegionKind::Magnetic)
        .filter(|dump| dump.status.is_supported())
        .map(|dump| dump.bytes.clone())
        .ok_or_else(|| {
            MagneticCmdError::Usage(
                rust_i18n::t!(
                    "cli.magnetic.backup_has_no_captured_magnetic_region",
                    a0 = path.display(),
                    a1 = backup.schema
                )
                .to_string(),
            )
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
    let number = trimmed.strip_suffix("mm").map(str::trim).unwrap_or(trimmed);
    let value: f32 = number.parse().map_err(|_| {
        MagneticCmdError::Usage(
            rust_i18n::t!("cli.magnetic.is_not_a_millimetre_value_use", a0 = text).to_string(),
        )
    })?;
    if !value.is_finite() {
        return Err(MagneticCmdError::Usage(
            rust_i18n::t!("cli.magnetic.is_not_a_finite_millimetre_number", a0 = text).to_string(),
        ));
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
    lines.push(
        rust_i18n::t!(
            "cli.magnetic.magnetic_block_keys_2_bytes_per",
            a0 = model.keys,
            a1 = model.precision.vendor_name(),
            a2 = format!("{:.3}", model.precision.mm_per_count()),
            a3 = model.precision.step()
        )
        .to_string(),
    );
    lines.push(
        rust_i18n::t!(
            "cli.magnetic.read_across_pages_of_64_bytes",
            a0 = reading.pages_read,
            a1 = reading
                .fields_read
                .iter()
                .map(|field| field_label(*field))
                .collect::<Vec<_>>()
                .join(", ")
        )
        .to_string(),
    );

    let fields: Vec<MagneticField> = reading.fields_read.clone();
    let header: Vec<String> = fields
        .iter()
        .map(|f| format!("{:>10}", field_label(*f)))
        .collect();
    lines.push(format!("{:>5} {}", rust_i18n::t!("cli.table.key").to_string(), header.join(" ")));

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
        lines.push(
            rust_i18n::t!(
                "cli.magnetic.key_is_not_in_this_block",
                a0 = key.unwrap_or(0),
                a1 = model.keys
            )
            .to_string(),
        );
    }
    lines.push(
        rust_i18n::t!(
            "cli.magnetic.summary_of_keys_with_value_without",
            a0 = with_value,
            a1 = model.keys,
            a2 = without_value,
            a3 = unread
        )
        .to_string(),
    );
    lines
}

/// As linhas de `magnetic plan`.
pub fn render_plan(plan: &MagneticPlan, base_note: &str) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(
        rust_i18n::t!(
            "cli.magnetic.magnetic_plan_key_model_keys_precision",
            a0 = plan.key,
            a1 = plan.model.keys,
            a2 = plan.model.precision.vendor_name(),
            a3 = plan.model.precision.step()
        )
        .to_string(),
    );
    lines.push(rust_i18n::t!("cli.magnetic.base", a0 = base_note).to_string());
    lines.push(format!(
        "{:<12} {:>9} {:>9}      wire",
        rust_i18n::t!("cli.table.field").to_string(),
        rust_i18n::t!("cli.table.before").to_string(),
        rust_i18n::t!("cli.table.after").to_string()
    ));
    for row in &plan.rows {
        let before = match (row.before, row.before_unread) {
            (Some(mm), _) => format!("{mm:.2} mm"),
            (None, true) => rust_i18n::t!("cli.magnetic.unread").to_string(),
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
    lines.push(
        rust_i18n::t!(
            "cli.magnetic.0x65_frames_page_s_to_send",
            a0 = plan.total_pages(),
            a1 = plan.model_pages,
            a2 = plan
                .pages_per_sub()
                .iter()
                .map(
                    |(sub, count)| rust_i18n::t!("cli.magnetic.sub", a0 = sub, a1 = count)
                        .to_string()
                )
                .collect::<Vec<_>>()
                .join("")
        )
        .to_string(),
    );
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
        Verdict::Applied => rust_i18n::t!(
            "cli.magnetic.verdict_applied_key_confirmed_on_re",
            a0 = plan.key,
            a1 = pages_sent
        )
        .to_string(),
        Verdict::Divergent {
            field,
            key,
            expected,
            read,
        } => rust_i18n::t!(
            "cli.magnetic.verdict_divergent_key_expected_mm_read",
            a0 = key,
            a1 = field_label(*field),
            a2 = format!("{:.2}", expected),
            a3 = read
                .map(|mm| format!("{mm:.2} mm"))
                .unwrap_or_else(
                    || rust_i18n::t!("cli.magnetic.nothing_the_key_came_back_with").into()
                )
        )
        .to_string(),
        Verdict::Collateral { changes } => {
            let mut keys: Vec<u16> = changes.iter().map(|change| change.key).collect();
            keys.sort_unstable();
            keys.dedup();
            const MAX: usize = 8;
            let mut list: Vec<String> = keys
                .iter()
                .take(MAX)
                .map(|key| {
                    let fields: Vec<&str> = changes
                        .iter()
                        .filter(|change| change.key == *key)
                        .map(|change| field_label(change.field))
                        .collect();
                    rust_i18n::t!("cli.magnetic.key", a0 = key, a1 = fields.join(", ")).to_string()
                })
                .collect();
            if keys.len() > MAX {
                list.push(rust_i18n::t!("cli.magnetic.key_s", a0 = keys.len() - MAX).to_string());
            }
            rust_i18n::t!(
                "cli.magnetic.verdict_failure_the_re_read_showed",
                a0 = keys.len(),
                a1 = list.join(", "),
                a2 = plan.key,
                a3 = pages_sent
            )
            .to_string()
        }
        Verdict::Timeout(reason) => rust_i18n::t!(
            "cli.magnetic.verdict_timeout_the_block_re_read",
            a0 = reason,
            a1 = pages_sent
        )
        .to_string(),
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
            return Err(rust_i18n::t!("cli.magnetic.timeout_the_board_did_not_answer").to_string());
        }
        let bytes = self.fields.get(&sub).ok_or_else(|| {
            rust_i18n::t!("cli.magnetic.sub_does_not_exist_in_this", a0 = sub).to_string()
        })?;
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
            return Err(rust_i18n::t!(
                "cli.magnetic.opcode_is_not_set_multi_magnetism",
                a0 = format!("{:#04x}", frame[0])
            )
            .to_string());
        }
        let sub = frame[1];
        let page = frame[3] as usize;
        let bytes = self.fields.get_mut(&sub).ok_or_else(|| {
            rust_i18n::t!("cli.magnetic.sub_does_not_exist_in_this", a0 = sub).to_string()
        })?;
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
