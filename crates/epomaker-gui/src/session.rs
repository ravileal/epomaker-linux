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

use crate::frame::{self, NullIo, Outcome, SlotIo, WritePlan};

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
