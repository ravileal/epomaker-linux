//! The only module that touches hardware.
//!
//! Everything here is a thin shell over already-proven building blocks:
//! `epomaker_hid::Transport` for the feature reports, `royuan_region` (the CLI
//! library) for the schema-2 region capture/restore, and [`crate::frame`] for
//! the single-slot write. Reads and writes happen on a worker thread; the UI
//! only ever sees results.

use std::path::{Path, PathBuf};
use std::time::Duration;

use epomaker_hid::{op, Transport, REPORT_LEN};
use epomaker_ops::{
    provider, restore_region_backup, restore_region_backup_selected, BoardFamily, RegionBackup,
    RegionIdentity, RegionKind, RegionStatus,
};
use royuan_codec::fn_layer::{fn_read_frames, FN_BYTES, FN_PAGES};
use royuan_codec::macro_blob::{encode_macro_read, join_macro_pages, MACRO_READ_PAGES};
use royuan_codec::macro_edit::{Macro, MACRO_SLOTS, SLOT_BYTES};
use royuan_codec::read::Framing;
use royuan_codec::{Family, Os};

use crate::frame::{self, NullIo, Outcome, SlotIo, WritePlan};
use crate::macros::{self, ConfirmedMacro, MacroIo, MacroOutcome, MacroRow, NullMacroIo};
use crate::mouse::{
    ConfirmedMouse, MouseIo, MouseOutcome, MouseSnapshot,
};
use crate::settings::{
    ConfirmedSetting, SettingIo, SettingOutcome, SettingsSnapshot,
};

/// Pages of 64 bytes that make one 512-byte layer.
pub const READ_PAGES: u8 = 8;

/// `0x8A` page request: `[0x8A, profile, 0xFF, page, 0, 0, 0, ck]`.
pub fn page_frame(profile: u8, page: u8) -> [u8; REPORT_LEN] {
    frame::read_page_frame(profile, page)
}

/// Read one 512-byte layer in a single device session.
///
/// The board answers one page and then goes deaf unless the eight pages arrive
/// back to back inside the same open handle, which is why this opens, reads all
/// eight and drops the transport.
pub fn read_layer(vendor_id: u16, product_id: u16, profile: u8) -> Result<Vec<u8>, String> {
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    // The vendor app sends the identity frame before a batch; keep it.
    let _ = transport.get(op::IDENTIFY, &[]);
    let mut image = Vec::with_capacity(READ_PAGES as usize * REPORT_LEN);
    for page in 0..READ_PAGES {
        let request = page_frame(profile, page);
        let reply = transport
            .exchange_raw(request, 25)
            .map_err(|error| error.to_string())?;
        if reply == request {
            return Err(format!(
                "página {page} voltou como eco: a placa não respondeu (pode precisar de replug)"
            ));
        }
        image.extend_from_slice(&reply);
    }
    Ok(image)
}

/// Live single-slot channel: same timings as `epomaker slot-write`.
struct HidSlotIo {
    transport: Transport,
}

impl HidSlotIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }
}

impl SlotIo for HidSlotIo {
    fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.transport.send(frame).map_err(|error| error.to_string())?;
        // The vendor sleep after a slot frame, before any read-back.
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    fn read_back(&mut self, profile: u8, slot: u8) -> Result<[u8; 4], String> {
        let page = slot / 16;
        let request = page_frame(profile, page);
        let reply = self
            .transport
            .exchange_raw(request, 30)
            .map_err(|error| error.to_string())?;
        if reply == request {
            return Err("a leitura de volta voltou como eco; nada foi confirmado".to_string());
        }
        let offset = (slot as usize % 16) * 4;
        let mut out = [0u8; 4];
        out.copy_from_slice(&reply[offset..offset + 4]);
        Ok(out)
    }
}

/// Run a plan against the real board.
///
/// Dry-run never opens the device: the frame is already rendered in the dialog,
/// and [`frame::perform`] returns "simulated" without touching a transport.
pub fn write_slot(plan: &WritePlan) -> Result<Outcome, String> {
    if plan.dry_run {
        return Ok(frame::perform(&mut NullIo, plan));
    }
    let mut io = HidSlotIo::open(plan.vendor_id, plan.product_id)?;
    // Identity first: confirms the board answers before anything is written.
    let _ = io.transport.get(op::IDENTIFY, &[]);
    // No read before the write — that burst is what stalls the endpoint.
    std::thread::sleep(Duration::from_millis(10));
    Ok(frame::perform(&mut io, plan))
}

// ---------------------------------------------------------------------------
// Macros: GET_MACRO 0x8B, SET_MACRO pages, read-back
// ---------------------------------------------------------------------------

/// What one "read the macros" pass produced.
#[derive(Clone, Debug, Default)]
pub struct MacroReadReport {
    /// Decoded slots, index order.
    pub rows: Vec<MacroRow>,
    /// Slots that answered but did not decode, with the reason.
    pub skipped: Vec<String>,
    /// Pages that came back as the request itself.
    pub echoed_pages: u8,
    /// Slots whose page 0 was all zero (free), skipped without reading pages 1..3.
    pub empty_slots: usize,
}

/// Read the whole macro block, one slot at a time.
///
/// Each slot is four `0x8B` requests of 64 bytes, exactly the vendor's
/// `GET_MACRO`; a slot whose page 0 is all zero is left alone, which is the
/// same stop condition the vendor uses (four zero bytes end the read).
pub fn read_macros(
    vendor_id: u16,
    product_id: u16,
    family: Family,
) -> Result<MacroReadReport, String> {
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    let mut report = MacroReadReport::default();
    for slot in 0..MACRO_SLOTS as u8 {
        let mut replies: Vec<[u8; REPORT_LEN]> = Vec::with_capacity(MACRO_READ_PAGES as usize);
        for page in 0..MACRO_READ_PAGES {
            let request = encode_macro_read(family, slot, page, Framing::Classic)
                .map_err(|error| error.to_string())?;
            let reply = transport
                .exchange_raw(request, 25)
                .map_err(|error| format!("macro({slot}) página {page}: {error}"))?;
            let all_zero = reply.iter().all(|byte| *byte == 0);
            replies.push(reply);
            if page == 0 && all_zero {
                report.empty_slots += 1;
                break;
            }
        }
        if replies[0].iter().all(|byte| *byte == 0) {
            continue;
        }
        let refs: Vec<&[u8]> = replies.iter().map(|reply| &reply[..]).collect();
        let read = join_macro_pages(slot, &refs).map_err(|error| error.to_string())?;
        report.echoed_pages = report.echoed_pages.saturating_add(read.echoed_pages);
        if read.bytes.is_empty() {
            continue;
        }
        match Macro::decode(&read.bytes, format!("Macro {}", slot + 1)) {
            Ok(mac) if !mac.is_empty() => {
                let mut bytes = [0u8; SLOT_BYTES];
                let copied = read.bytes.len().min(SLOT_BYTES);
                bytes[..copied].copy_from_slice(&read.bytes[..copied]);
                report.rows.push(MacroRow {
                    index: slot as usize,
                    name: mac.name.clone(),
                    events: mac.events.len(),
                    wire_bytes: mac.wire_len().unwrap_or(0),
                    text: mac.to_text(slot as usize),
                    bytes,
                });
            }
            Ok(_) => {}
            Err(error) => report.skipped.push(format!("macro({slot}): {error}")),
        }
    }
    Ok(report)
}

/// Live macro channel: one report per page, 100 ms apart, then a slot read.
struct HidMacroIo {
    transport: Transport,
    family: Family,
}

impl HidMacroIo {
    fn open(vendor_id: u16, product_id: u16, family: Family) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport, family })
    }
}

impl MacroIo for HidMacroIo {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.transport
            .send(frame)
            .map_err(|error| error.to_string())?;
        // Vendor cadence for a macro page: 100 ms after each, no reply expected.
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    fn read_slot(&mut self, slot: u8) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::with_capacity(SLOT_BYTES);
        let mut replies: Vec<[u8; REPORT_LEN]> = Vec::with_capacity(MACRO_READ_PAGES as usize);
        for page in 0..MACRO_READ_PAGES {
            let request = encode_macro_read(self.family, slot, page, Framing::Classic)
                .map_err(|error| error.to_string())?;
            let reply = self
                .transport
                .exchange_raw(request, 30)
                .map_err(|error| format!("releitura de macro({slot}) página {page}: {error}"))?;
            if reply == request {
                return Err(format!(
                    "releitura de macro({slot}) página {page} voltou como eco; nada confirmado"
                ));
            }
            replies.push(reply);
        }
        let refs: Vec<&[u8]> = replies.iter().map(|reply| &reply[..]).collect();
        let read = join_macro_pages(slot, &refs).map_err(|error| error.to_string())?;
        bytes.extend_from_slice(&read.bytes);
        Ok(bytes)
    }
}

/// Send a confirmed macro plan and read the slot back.
///
/// The macro writer in this version is the gen2 page shape (`0x0B`); the plan
/// was built with exactly those frames, so the read-back uses the same family.
pub fn write_macro(accepted: &ConfirmedMacro) -> Result<MacroOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(macros::execute(&mut NullMacroIo, accepted));
    }
    let mut io = HidMacroIo::open(plan.vendor_id, plan.product_id, Family::Gen2)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    Ok(macros::execute(&mut io, accepted))
}

// ---------------------------------------------------------------------------
// Fn layer: GET_FN 0x90, eight pages, no write
// ---------------------------------------------------------------------------

/// What one `0x90` read produced, with the measured reason when it failed.
#[derive(Clone, Debug)]
pub struct FnReadResult {
    /// 512 bytes, concatenated the way the vendor concatenates whole replies.
    pub image: Vec<u8>,
    pub pages: u8,
    pub echoed_pages: u8,
    /// At least one page answered.
    pub answered: bool,
    /// Why the layer is not usable, when it is not.
    pub reason: Option<String>,
    pub profile: u8,
    pub os: Os,
}

/// Read the Fn layer: [`FN_PAGES`] requests of `0x90`, all inside one session.
///
/// Nothing is written and nothing is invented: a board that echoes all eight
/// pages is reported as `answered == false`, with the echo count as the reason.
pub fn read_fn(
    vendor_id: u16,
    product_id: u16,
    family: Family,
    profile: u8,
    os: Os,
) -> Result<FnReadResult, String> {
    if !matches!(family, Family::Gen2) {
        return Err(format!(
            "a leitura Fn desta GUI monta o pedido do gen2 (os, perfil, 0xFF, página); \
             esta placa fala {}",
            family.name()
        ));
    }
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    let frames = fn_read_frames(family, profile, os).map_err(|error| error.to_string())?;
    let mut replies: Vec<[u8; REPORT_LEN]> = Vec::with_capacity(FN_PAGES as usize);
    let mut echoed_pages = 0u8;
    for (page, request) in frames.iter().enumerate() {
        let reply = transport
            .exchange_raw(*request, 25)
            .map_err(|error| format!("página {page} de 0x90: {error}"))?;
        if reply[0] == 0x90 {
            echoed_pages += 1;
        }
        replies.push(reply);
    }
    let mut image = Vec::with_capacity(FN_BYTES);
    for reply in &replies {
        image.extend_from_slice(reply);
    }
    let answered = echoed_pages < FN_PAGES;
    let reason = if !answered {
        Some(format!(
            "as {FN_PAGES} páginas voltaram como o próprio pedido (eco de 0x90): \
             a placa não respondeu à camada Fn nesta sessão"
        ))
    } else if echoed_pages > 0 {
        Some(format!(
            "{echoed_pages} de {FN_PAGES} páginas voltaram como eco; \
             esses 64 bytes da grade são o pedido, não a camada"
        ))
    } else {
        None
    };
    Ok(FnReadResult {
        image,
        pages: FN_PAGES,
        echoed_pages,
        answered,
        reason,
        profile,
        os,
    })
}


// ---------------------------------------------------------------------------
// Mouse: CH585 feature reports, one field at a time
// ---------------------------------------------------------------------------

/// Live mouse channel: 64-byte feature reports, vendor cadence on writes.
struct HidMouseIo {
    transport: Transport,
}

impl HidMouseIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }
}

impl MouseIo for HidMouseIo {
    fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        self.transport
            .exchange_raw(*request, 25)
            .map_err(|error| error.to_string())
    }

    fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(10));
        self.transport.send(frame).map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }
}

/// Read all fourteen mouse fields, one GET each, in one open handle.
pub fn read_mouse(
    vendor_id: u16,
    product_id: u16,
    profile: u8,
) -> Result<MouseSnapshot, String> {
    let mut io = HidMouseIo::open(vendor_id, product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    Ok(MouseSnapshot::read(&mut io, profile))
}

/// Run a confirmed mouse plan against the board.
pub fn write_mouse(accepted: &ConfirmedMouse) -> Result<MouseOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(crate::mouse::execute(&mut crate::mouse::NullMouseIo, accepted));
    }
    let mut io = HidMouseIo::open(plan.vendor_id, plan.product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    Ok(crate::mouse::execute(&mut io, accepted))
}

// ---------------------------------------------------------------------------
// Keyboard settings: GET/SET profile, debounce, sleep, auto-OS, KB option
// ---------------------------------------------------------------------------

/// Live settings channel: same one-frame discipline as the CLI.
struct HidSettingIo {
    transport: Transport,
}

impl HidSettingIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }
}

impl SettingIo for HidSettingIo {
    fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        self.transport
            .exchange_raw(*request, 30)
            .map_err(|error| error.to_string())
    }

    fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(10));
        self.transport.send(frame).map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }
}

/// Read the five settings blocks, one GET each.
pub fn read_settings(
    vendor_id: u16,
    product_id: u16,
    family: royuan_codec::Family,
) -> Result<SettingsSnapshot, String> {
    let mut io = HidSettingIo::open(vendor_id, product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    Ok(SettingsSnapshot::read(&mut io, family))
}

/// Run a confirmed settings plan.
pub fn write_setting(accepted: &ConfirmedSetting) -> Result<SettingOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(crate::settings::execute(
            &mut crate::settings::NullSettingIo,
            accepted,
        ));
    }
    let mut io = HidSettingIo::open(plan.vendor_id, plan.product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    Ok(crate::settings::execute(&mut io, accepted))
}

/// One line of the region table the Backup tab shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionLine {
    pub kind: String,
    pub supported: bool,
    pub bytes: usize,
    pub reason: Option<String>,
}

impl RegionLine {
    pub fn status(&self) -> String {
        match (&self.supported, &self.reason) {
            (true, _) => format!("suportada ({} bytes)", self.bytes),
            (false, Some(reason)) => format!("não suportada: {reason}"),
            (false, None) => "não suportada".to_string(),
        }
    }
}

/// What a backup produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSummary {
    pub path: PathBuf,
    pub family: String,
    pub model: String,
    pub regions: Vec<RegionLine>,
    pub supported: usize,
}

impl BackupSummary {
    pub fn total(&self) -> usize {
        self.regions.len()
    }

    pub fn unsupported(&self) -> Vec<&RegionLine> {
        self.regions.iter().filter(|line| !line.supported).collect()
    }
}

fn lines_of(backup: &RegionBackup) -> Vec<RegionLine> {
    backup
        .regions
        .iter()
        .map(|dump| RegionLine {
            kind: dump.kind.name().to_string(),
            supported: dump.status.is_supported(),
            bytes: dump.bytes.len(),
            reason: match &dump.status {
                RegionStatus::Unsupported { reason } => Some(reason.clone()),
                RegionStatus::Supported => None,
            },
        })
        .collect()
}

/// Capture every region (schema 2) and write the file.
///
/// Uses the tolerant capture: a region the board refuses is recorded as
/// unsupported *with its reason* instead of aborting, which is exactly what the
/// UI must show the operator.
pub fn backup(
    vendor_id: u16,
    product_id: u16,
    family: royuan_codec::Family,
    model: &str,
    out: &Path,
) -> Result<BackupSummary, String> {
    let backend =
        epomaker_cli::royuan_region::RoyuanRegion::open(vendor_id, product_id, family)
            .map_err(|error| format!("não consigo abrir o HID: {error}"))?;
    let board_family = BoardFamily::from_royuan(family);
    let prov = provider(board_family);
    let mut backend = backend;
    let captured = RegionBackup::capture_tolerant(
        &mut backend,
        prov.as_ref(),
        RegionIdentity::new(vendor_id, product_id, model),
        "captura via epomaker-gui",
    )
    .map_err(|error| error.to_string())?;

    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
    }
    captured.save(out).map_err(|error| error.to_string())?;

    let regions = lines_of(&captured);
    let supported = regions.iter().filter(|line| line.supported).count();
    Ok(BackupSummary {
        path: out.to_path_buf(),
        family: board_family.label().to_string(),
        model: model.to_string(),
        regions,
        supported,
    })
}

/// What a restore would do / did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestorePreview {
    pub path: PathBuf,
    pub family: String,
    pub model: String,
    pub regions: Vec<RegionLine>,
    /// First bulk page of the keymap region, as the backend builds it.
    pub first_frame: Option<String>,
    /// Pages the keymap region alone is written in.
    pub keymap_pages: usize,
}

impl RestorePreview {
    pub fn writable_regions(&self) -> Vec<&RegionLine> {
        self.regions
            .iter()
            .filter(|line| line.supported && line.kind != "identity")
            .collect()
    }
}

/// Read a backup file and describe what a restore would write.
pub fn preview_restore(path: &Path) -> Result<RestorePreview, String> {
    let backup = RegionBackup::load(path).map_err(|error| error.to_string())?;
    let regions = lines_of(&backup);
    let mut first_frame = None;
    let mut keymap_pages = 0;
    if let Some(dump) = backup
        .regions
        .iter()
        .find(|dump| dump.kind.name() == "keymap_layers")
    {
        if dump.status.is_supported() && dump.bytes.len() >= 512 {
            keymap_pages = (dump.bytes.len() + 55) / 56;
            if backup.family == BoardFamily::RoyuanGen2 {
                let page = royuan_codec::keymap::KeymapPage::gen2(
                    0,
                    0,
                    royuan_codec::opcodes::Os::Win,
                    false,
                    &dump.bytes[..56],
                );
                if let Ok(report) = page.encode() {
                    first_frame = Some(frame::hex(&report[..12]));
                }
            }
        }
    }
    Ok(RestorePreview {
        path: path.to_path_buf(),
        family: backup.family.label().to_string(),
        model: backup.identity.model.clone(),
        regions,
        first_frame,
        keymap_pages,
    })
}

/// Replay a backup through the region API. Writes, so the caller must have
/// confirmed the dialog first.
pub fn restore(
    vendor_id: u16,
    product_id: u16,
    family: royuan_codec::Family,
    path: &Path,
) -> Result<usize, String> {
    let backup = RegionBackup::load(path).map_err(|error| error.to_string())?;
    if backup.identity.vendor_id != vendor_id || backup.identity.product_id != product_id {
        return Err(format!(
            "o backup é de {:04x}:{:04x} ({}), não desta placa",
            backup.identity.vendor_id, backup.identity.product_id, backup.identity.model
        ));
    }
    let board_family = BoardFamily::from_royuan(family);
    if backup.family != board_family {
        return Err(format!(
            "o backup é da família {}, a placa fala {}",
            backup.family.label(),
            board_family.label()
        ));
    }
    let mut backend =
        epomaker_cli::royuan_region::RoyuanRegion::open(vendor_id, product_id, family)
            .map_err(|error| format!("não consigo abrir o HID: {error}"))?;
    let prov = provider(board_family);
    restore_region_backup(&mut backend, prov.as_ref(), &backup).map_err(|error| error.to_string())
}

/// Replay **only** the keymap region of a backup (the whole-keymap write the
/// advanced panel offers). Same replay code as [`restore`], one region.
pub fn restore_keymap_only(
    vendor_id: u16,
    product_id: u16,
    family: royuan_codec::Family,
    path: &Path,
) -> Result<usize, String> {
    let backup = RegionBackup::load(path).map_err(|error| error.to_string())?;
    if backup.identity.vendor_id != vendor_id || backup.identity.product_id != product_id {
        return Err(format!(
            "o backup é de {:04x}:{:04x} ({}), não desta placa",
            backup.identity.vendor_id, backup.identity.product_id, backup.identity.model
        ));
    }
    let board_family = BoardFamily::from_royuan(family);
    if backup.family != board_family {
        return Err(format!(
            "o backup é da família {}, a placa fala {}",
            backup.family.label(),
            board_family.label()
        ));
    }
    let mut backend =
        epomaker_cli::royuan_region::RoyuanRegion::open(vendor_id, product_id, family)
            .map_err(|error| format!("não consigo abrir o HID: {error}"))?;
    let prov = provider(board_family);
    restore_region_backup_selected(
        &mut backend,
        prov.as_ref(),
        &backup,
        Some(&[RegionKind::KeymapLayers]),
    )
    .map_err(|error| error.to_string())
}

/// Default backup directory, honouring `EPOMAKER_BACKUP_DIR` like the CLI.
pub fn backup_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EPOMAKER_BACKUP_DIR") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("epomaker-backups")
}

/// `~/epomaker-backups/3151-5030-<unix>.json`
pub fn default_backup_path(vendor_id: u16, product_id: u16) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    backup_dir().join(format!("{vendor_id:04x}-{product_id:04x}-{stamp}.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_ops::{RegionDump, RegionKind, REGION_SCHEMA};

    fn scratch_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("epomaker-gui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    fn write_sample_backup(path: &Path, vendor_id: u16, product_id: u16) {
        let backup = RegionBackup {
            schema: REGION_SCHEMA,
            family: BoardFamily::RoyuanGen2,
            scope: BoardFamily::RoyuanGen2.scope().to_string(),
            identity: RegionIdentity::new(vendor_id, product_id, "EPOMAKER HE65 V2"),
            note: "teste".to_string(),
            regions: vec![
                RegionDump {
                    kind: RegionKind::KeymapLayers,
                    status: RegionStatus::Supported,
                    bytes: vec![0x11; 4096],
                },
                RegionDump {
                    kind: RegionKind::PerKeyLighting,
                    status: RegionStatus::Unsupported {
                        reason: "sem layout por tecla nesta placa".to_string(),
                    },
                    bytes: Vec::new(),
                },
            ],
        };
        backup.save(path).expect("gravou o backup de teste");
    }

    #[test]
    fn the_read_frame_is_the_one_keymap_read_uses() {
        let request = page_frame(1, 3);
        assert_eq!(&request[..7], &[0x8A, 1, 0xFF, 3, 0, 0, 0]);
        let sum: u8 = request[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(request[7]), 0xFF);
    }

    #[test]
    fn preview_reads_the_file_and_names_every_region_including_the_skipped_one() {
        let path = scratch_dir().join("preview.json");
        write_sample_backup(&path, 0x3151, 0x5030);
        let preview = preview_restore(&path).expect("plano legível");
        assert_eq!(preview.family, "ROYUAN gen2");
        assert_eq!(preview.model, "EPOMAKER HE65 V2");
        assert_eq!(preview.regions.len(), 2);
        assert!(preview.first_frame.is_some(), "keymap gen2 tem página 0");
        assert_eq!(preview.keymap_pages, 4096 / 56 + 1);
        let unsupported: Vec<&RegionLine> = preview
            .regions
            .iter()
            .filter(|line| !line.supported)
            .collect();
        assert_eq!(unsupported.len(), 1);
        assert!(unsupported[0].status().contains("sem layout por tecla"));
        assert_eq!(
            preview
                .writable_regions()
                .iter()
                .map(|line| line.kind.as_str())
                .collect::<Vec<_>>(),
            ["keymap_layers"]
        );
    }

    #[test]
    fn a_backup_from_another_board_is_refused_before_any_hid_is_opened() {
        let path = scratch_dir().join("outra-placa.json");
        write_sample_backup(&path, 0x3151, 0x5030);
        let error = restore(0x1234, 0x5678, royuan_codec::Family::Gen2, &path)
            .expect_err("backup de outra placa tem de ser recusado");
        assert!(error.contains("não desta placa"), "{error}");
        let error = restore_keymap_only(0x1234, 0x5678, royuan_codec::Family::Gen2, &path)
            .expect_err("idem no caminho só-keymap");
        assert!(error.contains("não desta placa"), "{error}");
    }

    #[test]
    fn preview_of_a_missing_file_is_an_error_and_not_a_panic() {
        let error = preview_restore(Path::new("/nonexistent/epomaker/backup.json"))
            .expect_err("arquivo ausente");
        assert!(!error.is_empty());
    }

    #[test]
    fn default_backup_path_lives_under_the_backup_dir() {
        let path = default_backup_path(0x3151, 0x5030);
        assert!(path.to_string_lossy().starts_with(&*backup_dir().to_string_lossy()));
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("3151-5030-"), "{name}");
        assert!(name.ends_with(".json"), "{name}");
    }

    #[test]
    fn region_lines_name_the_reason_an_unsupported_region_was_skipped() {
        let line = RegionLine {
            kind: "per_key_lighting".to_string(),
            supported: false,
            bytes: 0,
            reason: Some("a placa não expõe layout por tecla".to_string()),
        };
        assert!(line.status().contains("não suportada"));
        assert!(line.status().contains("layout por tecla"));
        let ok = RegionLine {
            kind: "keymap_layers".to_string(),
            supported: true,
            bytes: 4096,
            reason: None,
        };
        assert_eq!(ok.status(), "suportada (4096 bytes)");
    }
}
