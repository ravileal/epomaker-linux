//! O caminho de escrita reversível da CLI.
//!
//! Regras que valem para todos os comandos daqui:
//!
//! * **Sem `--yes`, nada sai.** Todo comando monta o [`PlanReport`] primeiro;
//!   `--yes` só decide se o plano vira frame.
//! * **Backup em disco obrigatório.** `apply` procura o arquivo da placa e
//!   recusa quando ele não existe; `restore` confere a identidade do arquivo
//!   contra a placa conectada antes de ler qualquer página.
//! * **A invariante é a de `epomaker-ops`.** Antes de escrever, o estado atual
//!   é capturado num backup de segurança em disco; depois da escrita, cada
//!   página tocada é relida e, ao divergir, a região volta ao backup.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use epomaker_backup::{
    self as backup_store, BackupFile, Change, DiffSummary, LayerKind as BackupLayer, LightingEntry,
    LightingState, ProtocolVariant, Slot as BackupSlot,
};
use epomaker_hw::{slot_write_opcode, HidOpcodes};
use epomaker_ops::{apply, Backup, BoardProfile, Keyboard, Plan, Slot};
use royuan_codec::{Family, KeySlot, LayerKind, LedFlags, LedParam, Rgb, Speed};

use crate::board::Board;
use crate::error::CliError;

// ------------------------------------------------------------------- captura

/// O que `backup` produziu.
#[derive(Clone, Debug)]
pub struct BackupReport {
    pub path: PathBuf,
    /// Cópia no diretório convencional da placa, quando `--out` aponta para
    /// outro lugar. É esse arquivo que `apply` encontra sozinho.
    pub archived: Option<PathBuf>,
    pub pages: usize,
    pub slots: usize,
    pub profiles: usize,
    pub lighting: [u8; 3],
}

/// Captura o estado inteiro, grava o arquivo e o relê.
pub fn capture<K: Keyboard>(
    keyboard: &mut K,
    board: &Board,
    out: &Path,
    note: &str,
) -> Result<BackupReport, CliError> {
    let profile = board.profile()?;
    let ops_backup = Backup::capture(keyboard, &profile, note)?;
    let file = file_from_ops(&ops_backup, board, now())?;
    write_file(&file, out)?;

    let store = board.backup_path();
    let archived = if store != out {
        write_file(&file, &store)?;
        Some(store)
    } else {
        None
    };

    Ok(BackupReport {
        path: out.to_path_buf(),
        archived,
        pages: ops_backup.pages.len(),
        slots: ops_backup
            .pages
            .iter()
            .map(|page| (page.bytes.len() / 4).min(128))
            .sum(),
        profiles: 8,
        lighting: {
            let rgb = ops_backup.lighting.rgb;
            [rgb.r, rgb.g, rgb.b]
        },
    })
}

/// Backup formatado, selado e conferido por releitura.
fn write_file(file: &BackupFile, path: &Path) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| CliError::io(parent, e))?;
        }
    }
    let sealed = file.clone().sealed()?;
    let text = backup_store::encode(&sealed)?;
    fs::write(path, text).map_err(|e| CliError::io(path, e))?;
    let read_back = load(path)?;
    if !read_back.same_content(&sealed) {
        return Err(CliError::Io {
            path: path.display().to_string(),
            reason: rust_i18n::t!("cli.write_path.the_re_read_file_is_not").to_string(),
        });
    }
    Ok(())
}

/// Lê um backup do disco, conferindo o enquadramento e cada hash de seção.
pub fn load(path: &Path) -> Result<BackupFile, CliError> {
    let text = fs::read_to_string(path).map_err(|e| CliError::io(path, e))?;
    Ok(backup_store::decode(&text)?)
}

/// Converte o backup do orquestrador no formato versionado com identidade.
pub fn file_from_ops(
    ops_backup: &Backup,
    board: &Board,
    captured_at: u64,
) -> Result<BackupFile, CliError> {
    let mut file = BackupFile::new(board.identity()).with_timestamp(captured_at);
    file.active_profile = 0;
    for dump in &ops_backup.pages {
        let layer = to_backup_layer(dump.layer);
        for (index_in_page, chunk) in dump.bytes.chunks_exact(4).enumerate() {
            let index = dump.page as usize * 14 + index_in_page;
            if index >= 128 {
                break;
            }
            let mut bytes = [0u8; 4];
            bytes.copy_from_slice(chunk);
            file.set_slot(dump.profile, layer, index, BackupSlot::from_bytes(bytes))?;
        }
    }
    // O ROYUAN tem **um** estado de iluminação, não uma tabela por efeito: o
    // modo mora dentro do estado e a entrada fica no efeito 0.
    let light = ops_backup.lighting;
    let rgb = light.rgb;
    file.lighting.push(LightingEntry {
        profile: 0,
        effect: 0,
        active: true,
        state: LightingState {
            mode: light.mode,
            speed: light.speed.host(),
            brightness: light.brightness,
            option: light.option,
            flags: light.flags.code(),
            color: [rgb.r, rgb.g, rgb.b],
        },
    });
    Ok(file)
}

// ---------------------------------------------------------------------- diff

#[derive(Clone, Debug)]
pub struct DiffReport {
    pub changes: Vec<Change>,
    pub summary: DiffSummary,
    pub variant: ProtocolVariant,
}

impl DiffReport {
    pub fn render(&self) -> String {
        let mut out = Vec::new();
        if self.changes.is_empty() {
            out.push(rust_i18n::t!("cli.region.no_semantic_change").to_string());
        }
        for change in &self.changes {
            out.push(format!("  {}", change.describe(self.variant)));
        }
        let s = &self.summary;
        out.push(
            rust_i18n::t!(
                "cli.write_path.change_s_slot_s_macro_s",
                a0 = s.total,
                a1 = s.slots,
                a2 = s.macros,
                a3 = s.lighting,
                a4 = if s.identity {
                    rust_i18n::t!("cli.write_path.different")
                } else {
                    rust_i18n::t!("cli.write_path.same")
                }
            )
            .to_string(),
        );
        out.join("\n")
    }
}

/// Diff semântico entre dois arquivos de backup.
#[allow(dead_code)]
pub fn diff_files(a: &Path, b: &Path) -> Result<DiffReport, CliError> {
    let left = load(a)?;
    let right = load(b)?;
    let changes = backup_store::diff(&left, &right);
    let summary = backup_store::summarize(&changes);
    Ok(DiffReport {
        changes,
        summary,
        variant: right.device.variant,
    })
}

// ------------------------------------------------------------- plano/opcodes

/// O plano em texto, com os opcodes exatos que o adaptador vai enviar.
#[derive(Clone, Debug, Default)]
pub struct PlanReport {
    pub lines: Vec<String>,
    pub write_opcodes: Vec<u8>,
    pub verify_opcodes: Vec<u8>,
    pub writes: usize,
    pub slots: usize,
    pub lighting: bool,
}

impl PlanReport {
    pub fn render(&self) -> String {
        self.render_with(false)
    }

    /// Igual a [`PlanReport::render`], mas sem a frase de dry-run — para o
    /// caminho que já aplicou o plano.
    pub fn render_applied(&self) -> String {
        self.render_with(true)
    }

    fn render_with(&self, applied: bool) -> String {
        let mut out = vec![rust_i18n::t!(
            "cli.write_path.write_plan_write_s",
            a0 = if applied {
                rust_i18n::t!("cli.write_path.applied").into_owned()
            } else {
                "dry-run".to_string()
            },
            a1 = self.writes
        )
        .to_string()];
        out.extend(self.lines.iter().cloned());
        if self.write_opcodes.is_empty() {
            out.push(rust_i18n::t!("cli.write_path.nothing_to_write").to_string());
        } else {
            out.push(
                rust_i18n::t!(
                    "cli.write_path.write_opcodes_verify",
                    a0 = hex_list(&self.write_opcodes),
                    a1 = hex_list(&self.verify_opcodes)
                )
                .to_string(),
            );
            if !applied {
                out.push(rust_i18n::t!("cli.write_path.no_byte_was_sent_without_yes").to_string());
            }
        }
        out.join("\n")
    }
}

/// Traduz um plano nos frames que ele produz, sem tocar no dispositivo.
pub fn plan_report(plan: &Plan, profile: &BoardProfile) -> Result<PlanReport, CliError> {
    let family = profile.family();
    let opcodes = HidOpcodes::resolve(crate::write_path::family_scope(family))?;
    let mut report = PlanReport::default();

    for (at, value) in plan.slots() {
        let opcode = slot_write_opcode(family, at.layer);
        report.lines.push(
            rust_i18n::t!(
                "cli.write_path.profile_layer_slot_writes_opcode_bytes",
                a0 = at.profile,
                a1 = layer_name(at.layer),
                a2 = at.slot,
                a3 = BackupSlot::from_royuan(value).describe(ProtocolVariant::RoyuanYc500),
                a4 = format!("{:#04x}", opcode),
                a5 = hex_bytes(&value.encode())
            )
            .to_string(),
        );
        push_opcode(&mut report.write_opcodes, opcode);
        let (page, _) = at.locate(family)?;
        let verify = match at.layer {
            LayerKind::Base => opcodes.get_keymap,
            LayerKind::Fn => opcodes.get_fn,
        };
        push_opcode(&mut report.verify_opcodes, verify);
        report.lines.push(
            rust_i18n::t!(
                "cli.write_path.re_reads_with_opcode_to_check",
                a0 = page,
                a1 = format!("{:#04x}", verify)
            )
            .to_string(),
        );
        report.writes += 1;
        report.slots += 1;
    }

    if let Some(light) = plan.lighting() {
        let rgb = light.rgb;
        report.lines.push(
            rust_i18n::t!(
                "cli.write_path.lighting_writes_opcode_mode_brightness_colour",
                a0 = format!("{:#04x}", opcodes.set_ledparam),
                a1 = light.mode,
                a2 = light.brightness,
                a3 = format!("{:02x}", rgb.r),
                a4 = format!("{:02x}", rgb.g),
                a5 = format!("{:02x}", rgb.b)
            )
            .to_string(),
        );
        push_opcode(&mut report.write_opcodes, opcodes.set_ledparam);
        push_opcode(&mut report.verify_opcodes, opcodes.get_ledparam);
        report.writes += 1;
        report.lighting = true;
    }
    Ok(report)
}

/// Plano a partir do diff `estado_atual → alvo`.
pub fn plan_from_changes(changes: &[Change]) -> Result<Plan, CliError> {
    let mut plan = Plan::new();
    let mut lighting: Option<LedParam> = None;
    for change in changes {
        match change {
            Change::Slot {
                profile,
                layer,
                index,
                to,
                ..
            } => {
                plan = plan.and_slot(
                    Slot::new(to_royuan_layer(*layer), *profile, *index),
                    to.to_royuan(),
                );
            }
            Change::Lighting {
                to: Some(entry), ..
            } if entry.active => {
                lighting = Some(led_from_state(entry.state)?);
            }
            _ => {}
        }
    }
    if let Some(light) = lighting {
        plan = plan.and_lighting(light);
    }
    Ok(plan)
}

// ------------------------------------------------------------------ restore

#[derive(Clone, Debug)]
pub struct RestoreOutcome {
    pub report: PlanReport,
    pub applied: Option<epomaker_ops::Applied>,
    pub target: PathBuf,
}

/// Restaura um arquivo no teclado.
///
/// Sem `yes`, só lê o estado atual e devolve o plano. Com `yes`, grava o
/// backup de segurança antes de qualquer escrita e chama a invariante de
/// `epomaker-ops` (escrita → releitura → restore em divergência).
pub fn run_restore<K: Keyboard>(
    keyboard: &mut K,
    board: &Board,
    path: &Path,
    yes: bool,
) -> Result<RestoreOutcome, CliError> {
    let target = load(path)?;
    verify_identity(&target, board)?;
    let profile = board.profile()?;

    let current = Backup::capture(
        keyboard,
        &profile,
        &rust_i18n::t!("cli.region.state_before_the_restore"),
    )?;
    let current_file = file_from_ops(&current, board, now())?;
    let changes = backup_store::diff(&current_file, &target);
    let plan = plan_from_changes(&changes)?;
    let report = plan_report(&plan, &profile)?;

    if !yes || plan.is_empty() {
        return Ok(RestoreOutcome {
            report,
            applied: None,
            target: path.to_path_buf(),
        });
    }

    let safety = board.safety_path();
    if let Some(parent) = safety.parent() {
        fs::create_dir_all(parent).map_err(|e| CliError::io(parent, e))?;
    }
    current.save(&safety)?;
    let applied = apply(keyboard, &profile, &plan, &current, &safety)?;
    Ok(RestoreOutcome {
        report,
        applied: Some(applied),
        target: path.to_path_buf(),
    })
}

// -------------------------------------------------------------------- apply

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeymapSpec {
    pub layer: LayerKind,
    pub profile: u8,
    pub index: u8,
    pub value: KeySlot,
}

#[derive(Clone, Debug)]
pub struct ApplyOutcome {
    pub report: PlanReport,
    pub applied: Option<epomaker_ops::Applied>,
}

/// Aplica um slot de keymap, exigindo o backup da placa em disco.
pub fn run_keymap_apply<K: Keyboard>(
    keyboard: &mut K,
    board: &Board,
    spec: &KeymapSpec,
    backup_path: &Path,
    yes: bool,
) -> Result<ApplyOutcome, CliError> {
    if yes && !backup_path.exists() {
        return Err(CliError::NoBackupForBoard {
            path: backup_path.display().to_string(),
        });
    }
    if backup_path.exists() {
        let file = load(backup_path)?;
        verify_identity(&file, board)?;
    }
    let profile = board.profile()?;

    let plan = Plan::new().and_slot(Slot::new(spec.layer, spec.profile, spec.index), spec.value);
    let report = plan_report(&plan, &profile)?;
    if !yes {
        return Ok(ApplyOutcome {
            report,
            applied: None,
        });
    }

    let current = Backup::capture(
        keyboard,
        &profile,
        &rust_i18n::t!("cli.region.before_the_apply"),
    )?;
    // Mesma recusa do caminho por região: a Fn não se remapeia
    // ("Fn按键无法修改", `index.e985458e.js:487`). O backup recém-lido é o
    // estado real da placa, então a checagem acontece antes de qualquer frame.
    if spec.layer == royuan_codec::LayerKind::Base {
        let at = Slot::new(spec.layer, spec.profile, spec.index);
        if current.slot_value(at, profile.family())?.is_fn() {
            return Err(CliError::Usage(
                rust_i18n::t!(
                    "cli.write_path.slot_of_profile_is_the_fn",
                    a0 = spec.index,
                    a1 = spec.profile
                )
                .to_string(),
            ));
        }
    }
    let safety = board.safety_path();
    if let Some(parent) = safety.parent() {
        fs::create_dir_all(parent).map_err(|e| CliError::io(parent, e))?;
    }
    current.save(&safety)?;
    let applied = apply(keyboard, &profile, &plan, &current, &safety)?;
    Ok(ApplyOutcome {
        report,
        applied: Some(applied),
    })
}

/// Confere que o arquivo foi capturado desta placa.
pub fn verify_identity(file: &BackupFile, board: &Board) -> Result<(), CliError> {
    let want = board.identity();
    if file.device.same_model(&want) {
        return Ok(());
    }
    let fields = want
        .differences(&file.device)
        .join(", ")
        .replace("vendor_id", "vendor")
        .replace("product_id", "product");
    Err(CliError::IdentityMismatch {
        expected: describe_identity(&want),
        found: describe_identity(&file.device),
        fields: if fields.is_empty() {
            "modelo".to_string()
        } else {
            fields
        },
    })
}

// ------------------------------------------------------------------ parsing

pub fn parse_spec(text: &str, profile: u8) -> Result<KeymapSpec, CliError> {
    let parts: Vec<&str> = text.splitn(3, ':').collect();
    if parts.len() != 3 {
        return Err(CliError::Usage(
            rust_i18n::t!("cli.region.keymap_expects_layer_index_value_e", a0 = text).to_string(),
        ));
    }
    let layer = match parts[0].to_ascii_lowercase().as_str() {
        "base" | "0" => LayerKind::Base,
        "fn" | "1" => LayerKind::Fn,
        other => {
            return Err(CliError::Usage(
                rust_i18n::t!("cli.region.unknown_layer_use_base_or_fn", a0 = other).to_string(),
            ))
        }
    };
    let index: u8 = parts[1].parse().map_err(|_| {
        CliError::Usage(rust_i18n::t!("cli.region.invalid_index", a0 = parts[1]).to_string())
    })?;
    if index as usize >= royuan_codec::keymap::SLOTS_PER_LAYER {
        return Err(CliError::Usage(
            rust_i18n::t!("cli.write_path.index_outside_the_layer_0_127", a0 = index).to_string(),
        ));
    }
    if profile >= 8 {
        return Err(CliError::Usage(
            rust_i18n::t!(
                "cli.write_path.profile_outside_the_protocol_0_7",
                a0 = profile
            )
            .to_string(),
        ));
    }
    Ok(KeymapSpec {
        layer,
        profile,
        index,
        value: parse_value(parts[2])?,
    })
}

pub fn parse_value(text: &str) -> Result<KeySlot, CliError> {
    if let Some(rest) = text.strip_prefix("hid:") {
        return Ok(KeySlot::Hid {
            usage: parse_u8(rest)?,
        });
    }
    if let Some(rest) = text.strip_prefix("consumer:") {
        return Ok(KeySlot::Consumer {
            usage: parse_hex_u16(rest)?,
        });
    }
    if let Some(rest) = text.strip_prefix("macro:") {
        let (mode, index) = rest.split_once(',').ok_or_else(|| {
            CliError::Usage(
                rust_i18n::t!("cli.write_path.macro_expects_macro_mode_index").to_string(),
            )
        })?;
        return Ok(KeySlot::Macro {
            mode: royuan_codec::MacroMode::from_code(parse_u8(mode)?),
            index: parse_u8(index)?,
        });
    }
    if let Some(rest) = text.strip_prefix("raw:") {
        let trimmed = rest.trim();
        let bytes: Vec<u8> = if !trimmed.contains([',', ' ', '.'])
            && trimmed.len() % 2 == 0
            && trimmed.chars().all(|c| c.is_ascii_hexdigit())
        {
            (0..trimmed.len() / 2)
                .map(|i| parse_u8(&trimmed[i * 2..i * 2 + 2]))
                .collect::<Result<_, _>>()?
        } else {
            trimmed
                .split([',', ' ', '.'])
                .filter(|part| !part.is_empty())
                .map(parse_u8)
                .collect::<Result<_, _>>()?
        };
        let bytes: [u8; 4] = bytes.as_slice().try_into().map_err(|_| {
            CliError::Usage(rust_i18n::t!("cli.write_path.raw_expects_exactly_4_bytes").to_string())
        })?;
        return Ok(KeySlot::Raw(bytes));
    }
    // Bare: 8 dígitos hexadecimais são os 4 bytes crus; o resto é usage HID.
    let digits = text.trim_start_matches("0x");
    if digits.len() == 8 && digits.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut bytes = [0u8; 4];
        for (i, slot) in bytes.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).map_err(|_| {
                CliError::Usage(
                    rust_i18n::t!("cli.write_path.invalid_value", a0 = text).to_string(),
                )
            })?;
        }
        return Ok(KeySlot::Raw(bytes));
    }
    Ok(KeySlot::Hid {
        usage: parse_u8(text)?,
    })
}

fn parse_u8(text: &str) -> Result<u8, CliError> {
    let text = text
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    u8::from_str_radix(text, 16).map_err(|_| {
        CliError::Usage(rust_i18n::t!("cli.region.invalid_hex_value", a0 = text).to_string())
    })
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

// -------------------------------------------------------------------- apoio

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn to_backup_layer(layer: LayerKind) -> BackupLayer {
    match layer {
        LayerKind::Base => BackupLayer::Base,
        LayerKind::Fn => BackupLayer::Fn,
    }
}

fn to_royuan_layer(layer: BackupLayer) -> LayerKind {
    match layer {
        BackupLayer::Base => LayerKind::Base,
        BackupLayer::Fn => LayerKind::Fn,
    }
}

fn led_from_state(state: LightingState) -> Result<LedParam, CliError> {
    let speed = Speed::from_host(state.speed).map_err(|e| {
        CliError::Usage(rust_i18n::t!("cli.write_path.invalid_lighting_speed", a0 = e).to_string())
    })?;
    Ok(LedParam::new(
        state.mode,
        speed,
        state.brightness,
        state.option,
        LedFlags::from_code(state.flags),
        Rgb::new(state.color[0], state.color[1], state.color[2]),
    ))
}

fn describe_identity(identity: &epomaker_backup::DeviceIdentity) -> String {
    format!(
        "{:04x}:{:04x} {} [{}]",
        identity.vendor_id, identity.product_id, identity.model, identity.variant
    )
}

fn layer_name(layer: LayerKind) -> &'static str {
    match layer {
        LayerKind::Base => "base",
        LayerKind::Fn => "Fn",
    }
}

fn push_opcode(list: &mut Vec<u8>, opcode: u8) {
    if !list.contains(&opcode) {
        list.push(opcode);
    }
}

fn hex_list(opcodes: &[u8]) -> String {
    opcodes
        .iter()
        .map(|op| format!("{op:#04x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Escopo de protocolo de uma família (espelha `epomaker_hw::scope_for`).
pub fn family_scope(family: Family) -> &'static str {
    epomaker_hw::scope_for(family)
}

// ------------------------------------------------------------------- testes

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use epomaker_ops::SimulatedKeyboard;
    use royuan_codec::KeySlot;

    use super::*;

    fn backup_root() -> PathBuf {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| {
            let dir = std::env::temp_dir().join(format!("epomaker-cli-{}", std::process::id()));
            fs::create_dir_all(&dir).expect("tmp");
            std::env::set_var(crate::board::BACKUP_DIR_ENV, &dir);
            dir
        })
        .clone()
    }

    fn board(pid: u16) -> Board {
        backup_root();
        Board::new(0x3151, pid, "EPOMAKER HE108", ProtocolVariant::RoyuanYc500)
    }

    fn lighting() -> LedParam {
        LedParam::new(
            2,
            Speed::from_host(1).unwrap(),
            200,
            3,
            LedFlags::Fixed,
            Rgb::new(0x20, 0x40, 0x80),
        )
    }

    fn simulated() -> SimulatedKeyboard {
        let mut keyboard = SimulatedKeyboard::new(Family::Yc500);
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
        keyboard.set_lighting(lighting());
        keyboard
    }

    fn tmp_file(name: &str) -> PathBuf {
        let path = backup_root().join(name);
        let _ = fs::remove_file(&path);
        path
    }

    // ------------------------------------------ a) sem --yes, zero escritas

    #[test]
    fn apply_sem_yes_nao_escreve_nada() {
        let board = board(0x5041);
        let mut keyboard = simulated();
        let path = tmp_file("gating.epbk");
        capture(&mut keyboard, &board, &path, "teste").unwrap();

        let spec = parse_spec("base:12:hid:04", 0).unwrap();
        let before = keyboard.writes();
        let outcome = run_keymap_apply(&mut keyboard, &board, &spec, &path, false).unwrap();

        assert!(outcome.applied.is_none());
        assert_eq!(
            keyboard.writes(),
            before,
            "nenhum frame pode sair sem --yes"
        );
        assert!(outcome.report.write_opcodes.contains(&0x13));
        assert!(outcome
            .report
            .lines
            .iter()
            .any(|l| l.contains("opcode 0x13")));
    }

    // --------------------------------- b) round-trip do arquivo de backup

    #[test]
    fn backup_round_trip_pela_cli() {
        let board = board(0x5042);
        let mut keyboard = simulated();
        let path = tmp_file("roundtrip.epbk");
        let report = capture(&mut keyboard, &board, &path, "antes do remap").unwrap();

        assert_eq!(report.pages, 8 * 2 * 9);
        assert_eq!(
            report.archived.as_deref(),
            Some(board.backup_path().as_path())
        );
        assert!(path.exists() && report.archived.as_ref().unwrap().exists());

        let read_back = load(&path).unwrap();
        assert_eq!(read_back.device, board.identity());
        assert_eq!(read_back.profile_indices(), (0..8u8).collect::<Vec<_>>());
        assert_eq!(
            read_back.slot(0, BackupLayer::Base, 12),
            Some(BackupSlot::from_royuan(keyboard.slot(Slot::new(
                LayerKind::Base,
                0,
                12
            ))))
        );
        assert_eq!(
            read_back.slot(7, BackupLayer::Fn, 125),
            Some(BackupSlot::from_royuan(keyboard.slot(Slot::new(
                LayerKind::Fn,
                7,
                125
            ))))
        );
        let light = read_back.lighting_state(0, 0).unwrap();
        assert_eq!(light.mode, 2);
        assert_eq!(light.speed, 1);
        assert_eq!(light.color, [0x20, 0x40, 0x80]);
        read_back.verify_integrity().unwrap();

        // segunda captura do mesmo estado: mesmo conteúdo.
        let again = tmp_file("roundtrip-2.epbk");
        capture(&mut keyboard, &board, &again, "de novo").unwrap();
        assert!(read_back.same_content(&load(&again).unwrap()));
    }

    // ------------------------------------------------- c) contagens do diff

    #[test]
    fn diff_reporta_contagens_semanticas() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let board = board(0x5043);
        let mut keyboard = simulated();
        let before = tmp_file("diff-a.epbk");
        capture(&mut keyboard, &board, &before, "a").unwrap();

        keyboard.set_slot(
            Slot::new(LayerKind::Base, 0, 12),
            KeySlot::Hid { usage: 0x66 },
        );
        keyboard.set_slot(
            Slot::new(LayerKind::Fn, 3, 100),
            KeySlot::Hid { usage: 0x67 },
        );
        let mut changed_light = lighting();
        changed_light.mode = 4;
        keyboard.set_lighting(changed_light);

        let after = tmp_file("diff-b.epbk");
        capture(&mut keyboard, &board, &after, "b").unwrap();

        let report = diff_files(&before, &after).unwrap();
        assert_eq!(report.summary.total, 3);
        assert_eq!(report.summary.slots, 2);
        assert_eq!(report.summary.macros, 0);
        assert_eq!(report.summary.lighting, 1);
        assert!(!report.summary.identity);
        assert_eq!(report.changes.len(), 3);
        let rendered = report.render();
        assert!(rendered.contains("perfil 0 base slot 12"), "{rendered}");
        assert!(rendered.contains("3 mudança(s): 2 slot(s)"), "{rendered}");
    }

    // ------------------------------ d) restore recusa identidade diferente

    #[test]
    fn restore_recusa_backup_de_outra_placa() {
        let owner = board(0x5044);
        let intruder = board(0x5045);
        let mut keyboard = simulated();
        let path = tmp_file("foreign.epbk");
        capture(&mut keyboard, &owner, &path, "do dono").unwrap();

        let before = keyboard.writes();
        let err = run_restore(&mut keyboard, &intruder, &path, true).unwrap_err();
        assert!(matches!(err, CliError::IdentityMismatch { .. }), "{err:?}");
        assert_eq!(
            keyboard.writes(),
            before,
            "recusa acontece antes de qualquer frame"
        );
    }

    // -------------------------------- e) restore sem backup/--yes e completo

    #[test]
    fn restore_sem_yes_nao_escreve_e_com_yes_volta_ao_backup() {
        let board = board(0x5046);
        let mut keyboard = simulated();
        let path = tmp_file("restore.epbk");
        capture(&mut keyboard, &board, &path, "alvo").unwrap();

        keyboard.set_slot(
            Slot::new(LayerKind::Base, 0, 5),
            KeySlot::Hid { usage: 0x77 },
        );
        let mut light = keyboard.lighting();
        light.brightness = 10;
        keyboard.set_lighting(light);

        let before = keyboard.writes();
        let dry = run_restore(&mut keyboard, &board, &path, false).unwrap();
        assert!(dry.applied.is_none());
        assert_eq!(keyboard.writes(), before, "--plan não escreve");
        assert_eq!(dry.report.writes, 2, "um slot e a iluminação");
        assert!(dry.report.write_opcodes.contains(&0x13));
        assert!(dry.report.write_opcodes.contains(&0x07));

        let applied = run_restore(&mut keyboard, &board, &path, true).unwrap();
        assert!(applied.applied.is_some());
        let target = load(&path).unwrap();
        assert_eq!(
            keyboard.slot(Slot::new(LayerKind::Base, 0, 5)),
            target.slot(0, BackupLayer::Base, 5).unwrap().to_royuan()
        );
        assert_eq!(
            keyboard.lighting().mode,
            target.lighting_state(0, 0).unwrap().mode
        );
    }

    #[test]
    fn apply_recusa_placa_sem_backup_em_disco() {
        let board = board(0x5047);
        let mut keyboard = simulated();
        let missing = tmp_file("nao-existe.epbk");
        let spec = parse_spec("base:1:hid:04", 0).unwrap();
        let before = keyboard.writes();
        let err = run_keymap_apply(&mut keyboard, &board, &spec, &missing, true).unwrap_err();
        assert!(matches!(err, CliError::NoBackupForBoard { .. }), "{err:?}");
        assert_eq!(keyboard.writes(), before);
    }

    #[test]
    fn parse_spec_accepts_the_documented_forms() {
        assert_eq!(
            parse_spec("base:12:hid:04", 0).unwrap(),
            KeymapSpec {
                layer: LayerKind::Base,
                profile: 0,
                index: 12,
                value: KeySlot::Hid { usage: 0x04 },
            }
        );
        assert_eq!(
            parse_value("raw:0A010000").unwrap(),
            KeySlot::Raw([0x0A, 1, 0, 0])
        );
        assert_eq!(
            parse_value("consumer:00E9").unwrap(),
            KeySlot::Consumer { usage: 0x00E9 }
        );
        assert!(parse_spec("base:999:hid:04", 0).is_err());
        assert!(parse_spec("middle:1:hid:04", 0).is_err());
    }
}
