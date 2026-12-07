//! The local containers this workspace writes: `.json` region backups and the
//! sealed `.epbak` text container.
//!
//! Nothing here is a new format. Listing reads the directory, detection reads
//! the content (never the extension), export copies bytes with `create_new`, and
//! import validation explains what the page can and cannot execute. No HID is
//! opened by this module.

use rust_i18n::t;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// First word of the sealed container (`epomaker-backup`).
pub const MAGIC: &str = "EPOMAKER-BACKUP";

/// Which of our two containers a file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupFormat {
    /// The region API's schema-2 JSON (`epomaker-ops`), what Backup writes.
    Region,
    /// The portable, hash-sealed text container (`epomaker-backup`).
    Sealed,
    Unknown,
}

impl BackupFormat {
    pub fn label_pt(self) -> String {
        match self {
            BackupFormat::Region => t!("localstore.format.region").into_owned(),
            BackupFormat::Sealed => t!("localstore.format.sealed").into_owned(),
            BackupFormat::Unknown => t!("localstore.format.unknown").into_owned(),
        }
    }

    pub fn short_pt(self) -> String {
        match self {
            BackupFormat::Region => t!("localstore.format_short.region").into_owned(),
            BackupFormat::Sealed => t!("localstore.format_short.sealed").into_owned(),
            BackupFormat::Unknown => "?".to_string(),
        }
    }
}

/// Detect by content: a sealed container starts with the magic line, a region
/// backup is a JSON object that deserializes as `RegionBackup`. The extension
/// is deliberately ignored — a `.json` can hold either.
pub fn detect_format(text: &str) -> BackupFormat {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{')
        && serde_json::from_str::<epomaker_ops::RegionBackup>(trimmed).is_ok()
    {
        return BackupFormat::Region;
    }
    if trimmed.starts_with(MAGIC) && epomaker_backup::decode(trimmed).is_ok() {
        return BackupFormat::Sealed;
    }
    BackupFormat::Unknown
}

/// One file the page lists.
#[derive(Clone, Debug)]
pub struct LocalFile {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
    pub format: BackupFormat,
}

impl LocalFile {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

fn is_container_name(path: &Path) -> bool {
    path.extension()
        .map(|ext| {
            let ext = ext.to_string_lossy().to_ascii_lowercase();
            ext == "json" || ext == "epbak"
        })
        .unwrap_or(false)
}

/// List the containers in `dir`, newest first. A missing directory is an
/// explicit empty listing, not an error: the first backup creates it.
pub fn list_dir(dir: &Path) -> Result<Vec<LocalFile>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(dir).map_err(|error| {
        t!(
            "localstore.error.list_failed",
            dir = dir.display().to_string(),
            error = error.to_string()
        )
        .into_owned()
    })?;
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_container_name(&path) {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        let format = fs::read_to_string(&path)
            .map(|text| detect_format(&text))
            .unwrap_or(BackupFormat::Unknown);
        files.push(LocalFile {
            path,
            bytes: metadata.len(),
            modified: metadata.modified().ok(),
            format,
        });
    }
    files.sort_by(|left, right| {
        right
            .modified
            .cmp(&left.modified)
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(files)
}

/// `YYYY-MM-DD HH:MM` in local time, or `—` when the file system does not say.
pub fn modified_label(modified: Option<SystemTime>) -> String {
    let Some(modified) = modified else {
        return "—".to_string();
    };
    let Ok(since) = modified.duration_since(SystemTime::UNIX_EPOCH) else {
        return "—".to_string();
    };
    let seconds = since.as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::localtime_r(&seconds, &mut tm) };
    if ok.is_null() {
        return "—".to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}

/// Whether the export target is free or would overwrite an existing file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportState {
    New,
    Exists,
}

pub fn export_state(dst: &Path) -> ExportState {
    if dst.exists() {
        ExportState::Exists
    } else {
        ExportState::New
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportReport {
    pub path: PathBuf,
    pub bytes: u64,
}

/// Copy one of our containers to `dst`.
///
/// Create-only: a free name is opened with `create_new`, so an existing file is
/// never truncated by accident. Overwriting needs `overwrite = true`, which the
/// UI only sets from an explicit checkbox — there is no implicit path.
pub fn export_copy(src: &Path, dst: &Path, overwrite: bool) -> Result<ExportReport, String> {
    if src == dst {
        return Err(t!("localstore.error.same_file").into_owned());
    }
    let text = fs::read_to_string(src).map_err(|error| {
        t!(
            "localstore.error.read_failed",
            path = src.display().to_string(),
            error = error.to_string()
        )
        .into_owned()
    })?;
    let format = detect_format(&text);
    if format == BackupFormat::Unknown {
        return Err(t!(
            "localstore.error.not_a_container",
            path = src.display().to_string()
        )
        .into_owned());
    }
    if let Some(parent) = dst.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| {
                t!(
                    "localstore.error.create_failed",
                    path = parent.display().to_string(),
                    error = error.to_string()
                )
                .into_owned()
            })?;
        }
    }
    let mut source = File::open(src).map_err(|error| {
        t!(
            "localstore.error.open_failed",
            path = src.display().to_string(),
            error = error.to_string()
        )
        .into_owned()
    })?;
    let mut target = if dst.exists() {
        if !overwrite {
            return Err(t!(
                "localstore.error.already_exists",
                path = dst.display().to_string()
            )
            .into_owned());
        }
        OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(dst)
            .map_err(|error| {
                t!(
                    "localstore.error.open_failed",
                    path = dst.display().to_string(),
                    error = error.to_string()
                )
                .into_owned()
            })?
    } else {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dst)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    t!(
                        "localstore.error.appeared",
                        path = dst.display().to_string()
                    )
                    .into_owned()
                } else {
                    t!(
                        "localstore.error.create_failed",
                        path = dst.display().to_string(),
                        error = error.to_string()
                    )
                    .into_owned()
                }
            })?
    };
    let bytes = io::copy(&mut source, &mut target)
        .and_then(|bytes| target.flush().map(|_| bytes))
        .map_err(|error| {
            t!(
                "localstore.error.write_failed",
                path = dst.display().to_string(),
                error = error.to_string()
            )
            .into_owned()
        })?;
    Ok(ExportReport {
        path: dst.to_path_buf(),
        bytes,
    })
}

/// The default export name beside the source, never over the source itself.
pub fn export_destination(dir: &Path, src: &Path) -> PathBuf {
    let stem = src
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "backup".to_string());
    let ext = src
        .extension()
        .map(|ext| ext.to_string_lossy().to_string())
        .unwrap_or_else(|| "epbak".to_string());
    dir.join(format!("{stem}-export.{ext}"))
}

/// Why the import button is (or is not) available for this file.
///
/// The sealed container is verified here but not executed by this page: the
/// GUI's restore engine speaks the region schema, and inventing a converter
/// would be a new write path. The refusal says exactly that.
pub fn import_availability(
    format: BackupFormat,
    has_board: bool,
    demo: bool,
) -> Result<(), String> {
    match format {
        BackupFormat::Unknown => Err(t!("localstore.import.unknown").into_owned()),
        BackupFormat::Sealed => {
            Err(t!("localstore.import.sealed_not_executed").into_owned())
        }
        BackupFormat::Region => {
            if !has_board {
                Err(t!("localstore.import.pick_board").into_owned())
            } else if demo {
                Err(if crate::debug::enabled() {
                    t!("localstore.import.demo_debug").into_owned()
                } else {
                    t!("localstore.import.demo_clean").into_owned()
                })
            } else {
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_ops::{BoardFamily, RegionBackup, RegionIdentity, REGION_SCHEMA};
    use std::time::Duration;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-localstore-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn region_text() -> String {
        let backup = RegionBackup {
            schema: REGION_SCHEMA,
            family: BoardFamily::RoyuanGen2,
            scope: "gen2".to_string(),
            identity: RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
            note: "teste".to_string(),
            regions: Vec::new(),
        };
        serde_json::to_string_pretty(&backup).expect("serializa")
    }

    fn sealed_text() -> String {
        use epomaker_backup::{BackupFile, DeviceIdentity, ProtocolVariant};
        let file = BackupFile::new(DeviceIdentity::new(
            0x3151,
            0x5030,
            "EPOMAKER HE65 V2",
            ProtocolVariant::RoyuanGen2,
        ));
        epomaker_backup::encode(&file).expect("sela")
    }

    #[test]
    fn detection_reads_the_content_and_ignores_the_extension() {
        assert_eq!(detect_format(&region_text()), BackupFormat::Region);
        assert_eq!(detect_format(&sealed_text()), BackupFormat::Sealed);
        assert_eq!(detect_format("{\"nada\": true}"), BackupFormat::Unknown);
        assert_eq!(detect_format("texto qualquer"), BackupFormat::Unknown);
    }

    #[test]
    fn the_listing_keeps_only_our_container_names_and_sorts_newest_first() {
        let dir = scratch("list");
        fs::write(dir.join("a.json"), region_text()).unwrap();
        fs::write(dir.join("b.epbak"), sealed_text()).unwrap();
        fs::write(dir.join("notas.txt"), "x").unwrap();
        fs::write(dir.join("quebrado.json"), "{").unwrap();
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let middle = old + Duration::from_secs(30);
        let new = old + Duration::from_secs(60);
        File::open(dir.join("a.json")).unwrap().set_modified(old).unwrap();
        File::open(dir.join("b.epbak")).unwrap().set_modified(new).unwrap();
        File::open(dir.join("quebrado.json"))
            .unwrap()
            .set_modified(middle)
            .unwrap();
        let files = list_dir(&dir).unwrap();
        assert_eq!(files.len(), 3, "o .txt fica de fora");
        assert_eq!(files[0].name(), "b.epbak");
        assert_eq!(files[0].format, BackupFormat::Sealed);
        let broken = files.iter().find(|file| file.name() == "quebrado.json").unwrap();
        assert_eq!(broken.format, BackupFormat::Unknown);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_directory_lists_empty_instead_of_failing() {
        let dir = std::env::temp_dir().join("epomaker-gui-nao-existe-xyz");
        let _ = fs::remove_dir_all(&dir);
        assert!(list_dir(&dir).unwrap().is_empty());
    }

    #[test]
    fn export_is_create_only_and_needs_the_explicit_flag_to_overwrite() {
        let dir = scratch("export");
        let src = dir.join("board.epbak");
        fs::write(&src, sealed_text()).unwrap();
        let dst = dir.join("copia.epbak");
        let report = export_copy(&src, &dst, false).unwrap();
        assert_eq!(report.bytes, fs::metadata(&dst).unwrap().len());
        assert_eq!(fs::read_to_string(&dst).unwrap(), fs::read_to_string(&src).unwrap());

        let error = export_copy(&src, &dst, false).unwrap_err();
        assert!(error.contains("já existe"), "{error}");
        assert_eq!(fs::read_to_string(&dst).unwrap(), fs::read_to_string(&src).unwrap());

        fs::write(&dst, "antigo").unwrap();
        let report = export_copy(&src, &dst, true).unwrap();
        assert!(report.bytes > 0);
        assert_eq!(fs::read_to_string(&dst).unwrap(), fs::read_to_string(&src).unwrap());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn export_refuses_an_unknown_file_and_the_same_path() {
        let dir = scratch("export-refuse");
        let src = dir.join("x.json");
        fs::write(&src, "não é backup").unwrap();
        let error = export_copy(&src, &dir.join("y.json"), false).unwrap_err();
        assert!(error.contains("não é um container nosso"), "{error}");
        assert!(export_copy(&src, &src, false).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_default_export_name_never_points_at_the_source() {
        let dir = PathBuf::from("/tmp");
        let src = PathBuf::from("/tmp/3151-5030-1.json");
        let dst = export_destination(&dir, &src);
        assert_eq!(dst, PathBuf::from("/tmp/3151-5030-1-export.json"));
        assert_ne!(dst, src);
    }

    #[test]
    fn import_names_the_real_reason_it_cannot_run() {
        let _locale_guard = crate::i18n::locale_test_lock();
        assert!(import_availability(BackupFormat::Region, true, false).is_ok());
        let error = import_availability(BackupFormat::Region, false, false).unwrap_err();
        assert!(error.contains("selecione a placa"));
        // The diagnostic wording is behind the gate; the product wording is not.
        crate::debug::pin_for_test(true);
        let error = import_availability(BackupFormat::Region, true, true).unwrap_err();
        assert!(error.contains("modo captura"), "{error}");
        crate::debug::pin_for_test(false);
        let error = import_availability(BackupFormat::Region, true, true).unwrap_err();
        assert!(error.contains("nenhuma placa conectada"), "{error}");
        assert!(!error.contains("modo captura"), "{error}");
        crate::debug::unpin_for_test();
        let error = import_availability(BackupFormat::Sealed, true, false).unwrap_err();
        assert!(error.contains("caminho por região"));
        let error = import_availability(BackupFormat::Unknown, true, false).unwrap_err();
        assert!(error.contains("formato não reconhecido"));
    }
}
