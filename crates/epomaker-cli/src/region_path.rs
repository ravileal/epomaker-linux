//! O caminho de escrita reversível para as famílias que não são ROYUAN.
//!
//! As regras são as mesmas de [`crate::write_path`]: sem `--yes` nada sai;
//! backup em disco obrigatório antes de qualquer escrita; releitura de cada
//! região tocada; restauração ao backup em divergência. A diferença é que a
//! unidade de trabalho é uma **região** do modelo de `epomaker-ops`, não uma
//! página ROYUAN — é o que permite VIA e 睿联威 usarem o mesmo caminho.

use std::fs;
use std::path::{Path, PathBuf};

use epomaker_backup::{self as backup_store, BackupFile, ProtocolVariant};
use epomaker_ops::region::{VIA_COLS, VIA_ROWS};
use epomaker_ops::{
    diff_region_backups, provider, render_restore_plan, restore_region_backup_selected_report,
    BoardFamily, OpDirection, RegionBackend, RegionBackup, RegionChange, RegionDump, RegionKind,
    RegionProvider, RegionStatus, RestoreReport,
};

use crate::board::Board;
use crate::error::CliError;
use crate::write_path::{DiffReport, PlanReport};
use epomaker_cli::read_plan::ReplyClass;

// ------------------------------------------------------------------- captura

/// O que `backup` produziu no caminho por região.
#[derive(Clone, Debug)]
pub struct RegionBackupReport {
    pub path: PathBuf,
    pub archived: Option<PathBuf>,
    pub family: BoardFamily,
    pub regions: usize,
    pub supported: usize,
    /// Regiões que não foram capturadas, cada linha com o veredito na frente
    /// (`ECO` ou `FALHA DE LEITURA`) — uma resposta de valor 0 não entra aqui.
    pub unsupported: Vec<String>,
    /// O veredito de cada região, na classificação de três vias: `RESPOSTA`,
    /// `RESPOSTA_VAZIA` ou `ECO`.
    pub answers: Vec<RegionAnswer>,
}

/// O veredito de uma região inteira.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionAnswer {
    pub region: String,
    pub verdict: ReplyClass,
}

impl RegionAnswer {
    pub fn describe(&self) -> String {
        rust_i18n::t!(
            "cli.common.text",
            a0 = self.region,
            a1 = self.verdict.label()
        )
        .to_string()
    }
}

impl RegionBackupReport {
    /// Uma linha por região, com o veredito — o relatório que substitui o
    /// antigo "não suportada nesta placa" binário.
    pub fn verdict_lines(&self) -> Vec<String> {
        self.answers.iter().map(RegionAnswer::describe).collect()
    }
}

/// Uma região inteira de bytes zero é resposta de valor 0, não silêncio.
fn verdict_of_dump(dump: &RegionDump) -> Option<ReplyClass> {
    match &dump.status {
        RegionStatus::Supported => Some(if dump.bytes.iter().all(|byte| *byte == 0) {
            ReplyClass::EmptyAnswer
        } else {
            ReplyClass::Answer
        }),
        RegionStatus::Unsupported { reason } if reason_is_echo(reason) => Some(ReplyClass::Echo),
        RegionStatus::Unsupported { .. } => None,
    }
}

/// O motivo de uma leitura recusada diz se foi eco ou falha de transporte.
fn reason_is_echo(reason: &str) -> bool {
    reason.contains("voltou ECO")
        || reason.contains("eco do pedido")
        || reason.contains("voltou como eco")
}

fn unsupported_line(kind: &str, reason: &str) -> String {
    let verdict: std::borrow::Cow<'static, str> = if reason_is_echo(reason) {
        "ECO".into()
    } else {
        rust_i18n::t!("cli.region.read_failure")
    };
    rust_i18n::t!("cli.region.text", a0 = kind, a1 = verdict, a2 = reason).to_string()
}

/// Captura todas as regiões e grava o arquivo, conferindo por releitura.
pub fn capture_region<B: RegionBackend + ?Sized>(
    backend: &mut B,
    board: &Board,
    out: &Path,
    note: &str,
    allow_partial: bool,
) -> Result<RegionBackupReport, CliError> {
    let family = board.family()?;
    if backend.family() != family {
        return Err(CliError::Ops(epomaker_ops::OpError::RegionSetMismatch {
            backup: family.name().to_string(),
            board: backend.family().name().to_string(),
            detail: rust_i18n::t!("cli.region.the_backend_speaks_another_family_than").to_string(),
        }));
    }
    let prov = provider(family);
    let backup = if allow_partial {
        RegionBackup::capture_tolerant(backend, prov.as_ref(), board.region_identity(), note)?
    } else {
        RegionBackup::capture(backend, prov.as_ref(), board.region_identity(), note)?
    };
    write_region_file(&backup, out)?;

    let store = board.backup_path();
    let archived = if store != out {
        write_region_file(&backup, &store)?;
        Some(store)
    } else {
        None
    };

    let unsupported = backup
        .regions
        .iter()
        .filter_map(|dump| match &dump.status {
            RegionStatus::Unsupported { reason } => {
                Some(unsupported_line(dump.kind.name(), reason))
            }
            RegionStatus::Supported => None,
        })
        .collect::<Vec<_>>();
    let answers = backup
        .regions
        .iter()
        .filter_map(|dump| {
            verdict_of_dump(dump).map(|verdict| RegionAnswer {
                region: dump.kind.name().to_string(),
                verdict,
            })
        })
        .collect::<Vec<_>>();
    Ok(RegionBackupReport {
        path: out.to_path_buf(),
        archived,
        family,
        regions: backup.regions.len(),
        supported: backup
            .regions
            .iter()
            .filter(|dump| dump.status.is_supported())
            .count(),
        unsupported,
        answers,
    })
}

fn write_region_file(backup: &RegionBackup, path: &Path) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| CliError::io(parent, e))?;
        }
    }
    backup.save(path)?;
    Ok(())
}

/// Lê um arquivo por região.
pub fn load_region(path: &Path) -> Result<RegionBackup, CliError> {
    Ok(RegionBackup::load(path)?)
}

/// Um backup de qualquer um dos dois formatos.
#[derive(Clone, Debug)]
pub enum AnyBackup {
    Region(RegionBackup),
    Sealed(BackupFile),
}

/// Detecta o formato pelo conteúdo, não pela extensão.
pub fn load_any(path: &Path) -> Result<AnyBackup, CliError> {
    let text = fs::read_to_string(path).map_err(|e| CliError::io(path, e))?;
    if text.trim_start().starts_with('{') {
        if let Ok(backup) = serde_json::from_str::<RegionBackup>(&text) {
            return Ok(AnyBackup::Region(backup));
        }
    }
    Ok(AnyBackup::Sealed(backup_store::decode(&text)?))
}

// ---------------------------------------------------------------------- diff

/// Diff de qualquer par de backups.
#[derive(Clone, Debug)]
pub enum AnyDiff {
    Region {
        changes: Vec<RegionChange>,
        family: BoardFamily,
    },
    Sealed(DiffReport),
}

impl AnyDiff {
    pub fn render(&self) -> String {
        match self {
            AnyDiff::Sealed(report) => report.render(),
            AnyDiff::Region { changes, family } => {
                let changed = changes.iter().filter(|change| change.changed()).count();
                let mut out =
                    vec![
                        rust_i18n::t!("cli.region.per_region_diff", a0 = family.label())
                            .to_string(),
                    ];
                if changed == 0 {
                    out.push(rust_i18n::t!("cli.region.no_semantic_change").to_string());
                }
                for change in changes.iter().filter(|change| change.changed()) {
                    out.push(format!("  {}", change.describe()));
                }
                out.push(
                    rust_i18n::t!(
                        "cli.region.change_s_in_compared_region_s",
                        a0 = changed,
                        a1 = changes.len()
                    )
                    .to_string(),
                );
                out.join("\n")
            }
        }
    }
}

/// Diff que escolhe o motor pelo formato dos dois arquivos.
pub fn diff_any(a: &Path, b: &Path) -> Result<AnyDiff, CliError> {
    match (load_any(a)?, load_any(b)?) {
        (AnyBackup::Region(left), AnyBackup::Region(right)) => {
            let changes = diff_region_backups(&left, &right)?;
            Ok(AnyDiff::Region {
                changes,
                family: right.family,
            })
        }
        (AnyBackup::Sealed(left), AnyBackup::Sealed(right)) => {
            let changes = backup_store::diff(&left, &right);
            let summary = backup_store::summarize(&changes);
            Ok(AnyDiff::Sealed(DiffReport {
                changes,
                summary,
                variant: right.device.variant,
            }))
        }
        _ => Err(CliError::Usage(
            rust_i18n::t!("cli.region.a_per_region_backup_cannot_be").to_string(),
        )),
    }
}

// ------------------------------------------------------------ plano/opcodes

fn push_opcode(list: &mut Vec<u8>, code: u8) {
    if !list.contains(&code) {
        list.push(code);
    }
}

/// Plano por região: nomeia cada região e cada opcode que será usado.
pub fn plan_region_report(
    prov: &dyn RegionProvider,
    backup: &RegionBackup,
) -> Result<PlanReport, CliError> {
    let mut report = PlanReport::default();
    report.lines = render_restore_plan(prov, backup);
    for spec in prov.regions() {
        match &spec.status {
            RegionStatus::Unsupported { .. } => {}
            RegionStatus::Supported => {
                for op in &spec.opcodes {
                    match op.direction {
                        OpDirection::Read => push_opcode(&mut report.verify_opcodes, op.code),
                        OpDirection::Write => push_opcode(&mut report.write_opcodes, op.code),
                    }
                }
                if spec.write_opcode().is_some() {
                    report.writes += 1;
                }
            }
        }
    }
    report.lighting = prov
        .regions()
        .iter()
        .any(|spec| spec.kind == RegionKind::Lighting && spec.is_supported());
    Ok(report)
}

/// Plano restrito a um conjunto de regiões: `apply` grava só o keymap, então o
/// plano não pode anunciar as outras quatro escritas.
pub fn plan_region_report_selected(
    prov: &dyn RegionProvider,
    backup: &RegionBackup,
    only: &[RegionKind],
) -> Result<PlanReport, CliError> {
    let mut report = PlanReport::default();
    report.lines = epomaker_ops::render_restore_plan_selected(prov, backup, only);
    for spec in prov
        .regions()
        .into_iter()
        .filter(|spec| only.contains(&spec.kind))
    {
        if !spec.is_supported() {
            continue;
        }
        for op in &spec.opcodes {
            match op.direction {
                OpDirection::Read => push_opcode(&mut report.verify_opcodes, op.code),
                OpDirection::Write => push_opcode(&mut report.write_opcodes, op.code),
            }
        }
        if spec.write_opcode().is_some() {
            report.writes += 1;
        }
    }
    report.lighting = only.contains(&RegionKind::Lighting)
        && prov
            .regions()
            .iter()
            .any(|spec| spec.kind == RegionKind::Lighting && spec.is_supported());
    Ok(report)
}

// ------------------------------------------------------------------ restore

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionApplied {
    pub writes: usize,
    /// Regiões suportadas com prova de estado final (restauradas ou somente
    /// leitura conferida).
    pub regions_verified: usize,
    /// Regiões não suportadas que ficaram registradas no backup.
    pub unsupported: Vec<String>,
    /// Regiões escritas cuja releitura não voltou, com o motivo medido.
    pub unverifiable: Vec<String>,
    /// Relatório por região: restaurada, pulada ou não conferível.
    pub report: RestoreReport,
}

#[derive(Clone, Debug)]
pub struct RegionRestoreOutcome {
    pub report: PlanReport,
    pub applied: Option<RegionApplied>,
    pub target: PathBuf,
    pub family: BoardFamily,
}

/// Provedor restrito a um conjunto de regiões.
///
/// O backup do `magnetic set` carrega **só** a região `magnetic`; a grade
/// inteira da família recusaria esse recorte como "região obrigatória
/// ausente". Restringir o provedor ao que o arquivo traz é o que torna o
/// recorte um restore legítimo: só as regiões pedidas são exigidas, lidas e
/// escritas.
pub struct SelectedRegions<'a> {
    inner: &'a dyn RegionProvider,
    only: Vec<RegionKind>,
}

impl<'a> SelectedRegions<'a> {
    pub fn new(inner: &'a dyn RegionProvider, only: &[RegionKind]) -> Self {
        Self {
            inner,
            only: only.to_vec(),
        }
    }
}

impl RegionProvider for SelectedRegions<'_> {
    fn family(&self) -> BoardFamily {
        self.inner.family()
    }

    fn regions(&self) -> Vec<epomaker_ops::RegionSpec> {
        self.inner
            .regions()
            .into_iter()
            .filter(|spec| self.only.contains(&spec.kind))
            .collect()
    }
}

/// O provedor da família, restrito às regiões pedidas.
pub fn selected_provider<'a>(
    inner: &'a dyn RegionProvider,
    only: &[RegionKind],
) -> Box<dyn RegionProvider + 'a> {
    Box::new(SelectedRegions::new(inner, only))
}

/// Restaura um backup por região.
///
/// Sem `yes`, só monta e imprime o plano. Com `yes`, grava o backup de
/// segurança do estado atual e replica as regiões na ordem canônica.
pub fn run_region_restore<B: RegionBackend + ?Sized>(
    backend: &mut B,
    board: &Board,
    path: &Path,
    yes: bool,
) -> Result<RegionRestoreOutcome, CliError> {
    run_region_restore_scoped(backend, board, path, yes, None)
}

/// Restaura só as regiões pedidas — é o caminho do `magnetic restore`, cujo
/// arquivo carrega a região `magnetic` e nada mais.
pub fn run_region_restore_selected<B: RegionBackend + ?Sized>(
    backend: &mut B,
    board: &Board,
    path: &Path,
    yes: bool,
    only: &[RegionKind],
) -> Result<RegionRestoreOutcome, CliError> {
    run_region_restore_scoped(backend, board, path, yes, Some(only))
}

fn run_region_restore_scoped<B: RegionBackend + ?Sized>(
    backend: &mut B,
    board: &Board,
    path: &Path,
    yes: bool,
    only: Option<&[RegionKind]>,
) -> Result<RegionRestoreOutcome, CliError> {
    let family = board.family()?;
    let backup = load_region(path)?;
    verify_region_identity(&backup, board)?;
    let prov = provider(family);
    let scoped = only.map(|only| selected_provider(prov.as_ref(), only));
    let view: &dyn RegionProvider = match &scoped {
        Some(scoped) => scoped.as_ref(),
        None => prov.as_ref(),
    };
    // Recusa de conjunto de regiões acontece antes de qualquer leitura grande.
    // Com `only`, só as regiões pedidas são exigidas do arquivo.
    backup.verify_matches(view)?;
    let report = match only {
        Some(only) => plan_region_report_selected(view, &backup, only)?,
        None => plan_region_report(view, &backup)?,
    };

    if !yes {
        return Ok(RegionRestoreOutcome {
            report,
            applied: None,
            target: path.to_path_buf(),
            family,
        });
    }

    let safety = board.safety_path();
    if let Some(parent) = safety.parent() {
        fs::create_dir_all(parent).map_err(|e| CliError::io(parent, e))?;
    }
    let current = RegionBackup::capture_tolerant(
        backend,
        prov.as_ref(),
        board.region_identity(),
        &rust_i18n::t!("cli.region.state_before_the_restore"),
    )?;
    current.save(&safety)?;

    let restore = restore_region_backup_selected_report(backend, view, &backup, only)?;
    let unsupported = unsupported_names(&backup);
    let applied = RegionApplied {
        writes: restore.written_regions(),
        regions_verified: restore.verified(),
        unsupported,
        unverifiable: restore
            .unverifiable()
            .into_iter()
            .map(|(kind, reason)| {
                rust_i18n::t!("cli.common.text", a0 = kind.name(), a1 = reason).to_string()
            })
            .collect(),
        report: restore,
    };
    Ok(RegionRestoreOutcome {
        report,
        applied: Some(applied),
        target: path.to_path_buf(),
        family,
    })
}

fn unsupported_names(backup: &RegionBackup) -> Vec<String> {
    backup
        .regions
        .iter()
        .filter_map(|dump: &RegionDump| match &dump.status {
            RegionStatus::Unsupported { .. } => Some(dump.kind.name().to_string()),
            RegionStatus::Supported => None,
        })
        .collect()
}

/// Confere que o arquivo foi capturado desta placa e desta família.
pub fn verify_region_identity(backup: &RegionBackup, board: &Board) -> Result<(), CliError> {
    let family = board.family()?;
    let want = board.region_identity();
    if backup.family == family && backup.identity.same_model(&want) {
        return Ok(());
    }
    let fields = if backup.family != family {
        rust_i18n::t!("cli.region.family_field").to_string()
    } else if backup.identity.vendor_id != want.vendor_id {
        "vendor".to_string()
    } else {
        "product".to_string()
    };
    Err(CliError::IdentityMismatch {
        expected: format!("{} {} [{}]", board.usb(), want.model, variant_label(family)),
        found: format!(
            "{:04x}:{:04x} {} [{}]",
            backup.identity.vendor_id,
            backup.identity.product_id,
            backup.identity.model,
            variant_label(backup.family)
        ),
        fields,
    })
}

fn variant_label(family: BoardFamily) -> String {
    match family {
        BoardFamily::RoyuanYc500 => ProtocolVariant::RoyuanYc500.as_str().to_string(),
        BoardFamily::RoyuanGen2 => ProtocolVariant::RoyuanGen2.as_str().to_string(),
        BoardFamily::Via => ProtocolVariant::Via.as_str().to_string(),
        BoardFamily::Ruilianwei => ProtocolVariant::Ruilianwei.as_str().to_string(),
    }
}

// -------------------------------------------------------------------- apply

/// Uma edição de keymap no modelo por região.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionKeymapEdit {
    /// 0 = base, 1 = Fn.
    pub layer: u8,
    /// Perfil ROYUAN (0..=7); ignorado pelas famílias de camada única.
    pub profile: u8,
    /// Índice achatado dentro da camada.
    pub index: u16,
    /// Bytes já codificados para a família (2 no VIA, 4 na 睿联威 e no ROYUAN).
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct RegionApplyOutcome {
    pub report: PlanReport,
    pub applied: Option<RegionApplied>,
}

/// Aplica uma tecla num backup por região, exigindo o backup em disco.
pub fn run_region_apply<B: RegionBackend + ?Sized>(
    backend: &mut B,
    board: &Board,
    edit: &RegionKeymapEdit,
    backup_path: &Path,
    yes: bool,
) -> Result<RegionApplyOutcome, CliError> {
    let family = board.family()?;
    if yes && !backup_path.exists() {
        return Err(CliError::NoBackupForBoard {
            path: backup_path.display().to_string(),
        });
    }
    let base = if backup_path.exists() {
        let loaded = load_region(backup_path)?;
        verify_region_identity(&loaded, board)?;
        loaded
    } else {
        // Dry-run sem arquivo: monta o alvo a partir do estado atual, só para
        // imprimir o plano; nada é escrito.
        RegionBackup::capture_tolerant(
            backend,
            provider(family).as_ref(),
            board.region_identity(),
            &rust_i18n::t!("cli.region.dry_run_with_no_backup"),
        )?
    };
    let prov = provider(family);
    base.verify_matches(prov.as_ref())?;

    let target = patch_region_keymap(&base, family, edit)?;
    let report = plan_region_report_selected(prov.as_ref(), &target, &[RegionKind::KeymapLayers])?;
    if !yes {
        return Ok(RegionApplyOutcome {
            report,
            applied: None,
        });
    }

    let safety = board.safety_path();
    if let Some(parent) = safety.parent() {
        fs::create_dir_all(parent).map_err(|e| CliError::io(parent, e))?;
    }
    let current = RegionBackup::capture_tolerant(
        backend,
        prov.as_ref(),
        board.region_identity(),
        &rust_i18n::t!("cli.region.before_the_apply"),
    )?;
    current.save(&safety)?;

    let applied = restore_region_backup_selected_report(
        backend,
        prov.as_ref(),
        &target,
        Some(&[RegionKind::KeymapLayers]),
    )?;
    // O apply continua estrito: sem leitura de volta não há como afirmar que a
    // tecla entrou, e "0 conferidas" numa saída de sucesso seria uma mentira.
    if let Some((kind, reason)) = applied.unverifiable().into_iter().next() {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.region.apply_with_no_check_on_the",
                a0 = kind.name(),
                a1 = reason
            )
            .to_string(),
        ));
    }
    Ok(RegionApplyOutcome {
        report,
        applied: Some(RegionApplied {
            writes: applied.written_regions(),
            regions_verified: applied.verified(),
            unsupported: unsupported_names(&target),
            unverifiable: Vec::new(),
            report: applied,
        }),
    })
}

/// Offset do keymap por família.
pub fn keymap_offset(family: BoardFamily, edit: &RegionKeymapEdit) -> Result<usize, CliError> {
    // O ROYUAN tem layout próprio (perfil → camada → slot, páginas contíguas de
    // 56) e é o backend de região que diz onde o slot cai.
    if let Some(royuan) = family.royuan() {
        if edit.layer > 1 {
            return Err(CliError::Usage(
                rust_i18n::t!(
                    "cli.region.layer_outside_the_matrix_0_1",
                    a0 = edit.layer,
                    a1 = family.label()
                )
                .to_string(),
            ));
        }
        let layer = if edit.layer == 0 {
            royuan_codec::LayerKind::Base
        } else {
            royuan_codec::LayerKind::Fn
        };
        return epomaker_cli::royuan_region::royuan_slot_offset(
            royuan,
            edit.profile,
            layer,
            edit.index,
        )
        .map_err(|error| CliError::Usage(error.to_string()));
    }

    let (key_len, per_layer, layers) = match family {
        BoardFamily::Via => (2usize, VIA_ROWS as usize * VIA_COLS as usize, 4u8),
        BoardFamily::Ruilianwei => (
            ruilianwei_codec::keymap::KEY_LEN,
            ruilianwei_codec::keymap::KEYS,
            2u8,
        ),
        BoardFamily::RoyuanYc500 | BoardFamily::RoyuanGen2 => unreachable!("tratado acima"),
    };
    if edit.layer >= layers {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.region.layer_outside_the_matrix_0",
                a0 = edit.layer,
                a1 = family.label(),
                a2 = layers - 1
            )
            .to_string(),
        ));
    }
    let index = edit.index as usize;
    if index >= per_layer {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.region.index_outside_layer_0",
                a0 = index,
                a1 = family.label(),
                a2 = per_layer - 1
            )
            .to_string(),
        ));
    }
    if edit.bytes.len() != key_len {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.region.expects_bytes_per_key_got",
                a0 = family.label(),
                a1 = key_len,
                a2 = edit.bytes.len()
            )
            .to_string(),
        ));
    }
    Ok((edit.layer as usize * per_layer + index) * key_len)
}

/// A tecla Fn não se remapeia: o app do fornecedor recusa o clique nela
/// ("Fn按键无法修改", `index.e985458e.js:487`). O firmware aceitaria
/// (`PROTOCOL.md`, "Overwriting a slot holding Fn is permitted"), então a
/// recusa é nossa — e ela vale também no dry-run, antes de qualquer frame.
/// `restore` não passa por aqui: um backup com a Fn alterada continua
/// restaurável de propósito.
pub(crate) fn fn_remap_refusal(
    family: BoardFamily,
    layer: u8,
    index: u16,
    current: [u8; 4],
    new: &[u8],
) -> Option<String> {
    if family.royuan().is_none() || layer != 0 || new.len() != 4 {
        return None;
    }
    if !royuan_codec::KeySlot::decode(current).is_fn() {
        return None;
    }
    Some(rust_i18n::t!("cli.region.slot_of_the_base_layer_is", a0 = index).to_string())
}

fn patch_region_keymap(
    backup: &RegionBackup,
    family: BoardFamily,
    edit: &RegionKeymapEdit,
) -> Result<RegionBackup, CliError> {
    let offset = keymap_offset(family, edit)?;
    let mut target = backup.clone();
    let dump = target.region_mut(RegionKind::KeymapLayers).ok_or_else(|| {
        CliError::Usage(
            rust_i18n::t!("cli.region.backup_without_the_keymap_layers_region").to_string(),
        )
    })?;
    let end = offset + edit.bytes.len();
    if end > dump.bytes.len() {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.region.edit_at_runs_past_the_byte",
                a0 = offset,
                a1 = end,
                a2 = dump.bytes.len()
            )
            .to_string(),
        ));
    }
    // A tecla Fn não se remapeia: o app do fornecedor recusa o clique nela
    // ("Fn按键无法修改", `index.e985458e.js:487`). O firmware aceitaria
    // (`PROTOCOL.md`, "Overwriting a slot holding Fn is permitted"), então a
    // recusa é nossa — e ela vale também no dry-run, antes de qualquer frame.
    // `restore` não passa por aqui: um backup com a Fn alterada continua
    // restaurável de propósito.
    let mut current = [0u8; 4];
    if end - offset == 4 {
        current.copy_from_slice(&dump.bytes[offset..end]);
    }
    if let Some(reason) = fn_remap_refusal(family, edit.layer, edit.index, current, &edit.bytes) {
        return Err(CliError::Usage(reason));
    }
    dump.bytes[offset..end].copy_from_slice(&edit.bytes);
    Ok(target)
}

/// Traduz `--keymap CAMADA:INDICE:VALOR` para a codificação da família.
pub fn parse_region_keymap(text: &str, family: BoardFamily) -> Result<RegionKeymapEdit, CliError> {
    let parts: Vec<&str> = text.splitn(3, ':').collect();
    if parts.len() != 3 {
        return Err(CliError::Usage(
            rust_i18n::t!("cli.region.keymap_expects_layer_index_value_e", a0 = text).to_string(),
        ));
    }
    let layer = match parts[0].to_ascii_lowercase().as_str() {
        "base" | "0" => 0u8,
        "fn" | "1" => 1u8,
        other => {
            return Err(CliError::Usage(
                rust_i18n::t!("cli.region.unknown_layer_use_base_or_fn", a0 = other).to_string(),
            ))
        }
    };
    let index: u16 = parts[1].parse().map_err(|_| {
        CliError::Usage(rust_i18n::t!("cli.region.invalid_index", a0 = parts[1]).to_string())
    })?;
    let bytes = match family {
        BoardFamily::Via => {
            let code = parse_keycode(parts[2])?;
            code.to_le_bytes().to_vec()
        }
        BoardFamily::Ruilianwei => parse_rlw_key(parts[2])?,
        other => {
            return Err(CliError::Usage(
                rust_i18n::t!(
                    "cli.region.does_not_use_per_region_keymap",
                    a0 = other.label()
                )
                .to_string(),
            ))
        }
    };
    Ok(RegionKeymapEdit {
        layer,
        profile: 0,
        index,
        bytes,
    })
}

fn parse_keycode(text: &str) -> Result<u16, CliError> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("hid:") {
        return parse_hex_u16(rest);
    }
    if let Some(rest) = text.strip_prefix("consumer:") {
        return parse_hex_u16(rest);
    }
    if let Some(rest) = text.strip_prefix("raw:") {
        return parse_hex_u16(rest);
    }
    parse_hex_u16(text)
}

fn parse_rlw_key(text: &str) -> Result<Vec<u8>, CliError> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("raw:") {
        let cleaned = rest.replace([' ', ',', '.'], "");
        if cleaned.len() != 8 || !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(CliError::Usage(
                rust_i18n::t!("cli.region.ruilianwei_raw_expects_4_bytes_8").to_string(),
            ));
        }
        let mut bytes = Vec::with_capacity(4);
        for index in (0..8).step_by(2) {
            bytes.push(
                u8::from_str_radix(&cleaned[index..index + 2], 16).map_err(|_| {
                    CliError::Usage(
                        rust_i18n::t!("cli.region.invalid_hex_value", a0 = cleaned).to_string(),
                    )
                })?,
            );
        }
        return Ok(bytes);
    }
    let usage = if let Some(rest) = text.strip_prefix("hid:") {
        parse_hex_u16(rest)?
    } else if let Some(rest) = text.strip_prefix("consumer:") {
        parse_hex_u16(rest)?
    } else {
        parse_hex_u16(text)?
    };
    Ok(ruilianwei_codec::keymap::KeyMapping::keyboard(usage as u8)
        .to_bytes()
        .to_vec())
}

fn parse_hex_u16(text: &str) -> Result<u16, CliError> {
    let text = text
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    u16::from_str_radix(text, 16).map_err(|_| {
        CliError::Usage(rust_i18n::t!("cli.region.invalid_hex_value", a0 = text).to_string())
    })
}

/// Um plano textual para uma placa que não está conectada (`restore --plan`).
pub fn plan_only(path: &Path, board: &Board) -> Result<PlanReport, CliError> {
    let family = board.family()?;
    let backup = load_region(path)?;
    verify_region_identity(&backup, board)?;
    let prov = provider(family);
    backup.verify_matches(prov.as_ref())?;
    plan_region_report(prov.as_ref(), &backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_ops::{RegionDump, RegionStatus};

    fn dump(status: RegionStatus, bytes: &[u8]) -> RegionDump {
        RegionDump {
            kind: RegionKind::Settings,
            status,
            bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn a_region_of_zeros_is_an_empty_answer_not_a_refusal() {
        let answered = dump(RegionStatus::Supported, &[0u8; 8]);
        assert_eq!(verdict_of_dump(&answered), Some(ReplyClass::EmptyAnswer));

        let filled = dump(RegionStatus::Supported, &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(verdict_of_dump(&filled), Some(ReplyClass::Answer));
    }

    #[test]
    fn only_an_echo_keeps_the_old_unsupported_wording() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let echo = dump(
            RegionStatus::Unsupported {
                reason: "0x8c voltou ECO: frame idêntico ao pedido".to_string(),
            },
            &[],
        );
        assert_eq!(verdict_of_dump(&echo), Some(ReplyClass::Echo));
        let line = unsupported_line("per_key_lighting", "0x8c voltou ECO: frame idêntico");
        assert!(line.starts_with("per_key_lighting: ECO —"), "{line}");

        let failed = dump(
            RegionStatus::Unsupported {
                reason: "leitura falhou nesta placa: timeout".to_string(),
            },
            &[],
        );
        assert_eq!(verdict_of_dump(&failed), None);
        let line = unsupported_line("macros", "leitura falhou nesta placa: timeout");
        assert!(
            line.starts_with("macros: FALHA DE LEITURA —"),
            "falha de transporte não é 'não suportado': {line}"
        );
    }

    #[test]
    fn the_fn_key_refuses_a_remap_but_a_normal_slot_does_not() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        use epomaker_ops::BoardFamily;

        let fn_slot = [0x0A, 0x01, 0x00, 0x00];
        let hid = [0x00, 0x00, 0x04, 0x00];
        let reason = fn_remap_refusal(
            BoardFamily::RoyuanGen2,
            0,
            71,
            fn_slot,
            &[0x00, 0x00, 0x05, 0x00],
        )
        .expect("a Fn recusa");
        assert!(reason.contains("tecla Fn"), "{reason}");
        assert!(reason.contains("71"), "{reason}");

        assert!(fn_remap_refusal(BoardFamily::RoyuanGen2, 0, 12, hid, &fn_slot).is_none());
        // Só a camada base: a Fn da camada Fn é outra tecla.
        assert!(fn_remap_refusal(BoardFamily::RoyuanGen2, 1, 12, fn_slot, &hid).is_none());
        // VIA/ruilianwei não usam o slot de 4 bytes do ROYUAN.
        assert!(fn_remap_refusal(BoardFamily::Via, 0, 12, fn_slot, &hid).is_none());
    }
}
