//! Free/total space of one mount point via `statvfs(3)`.
//!
//! `f_bavail` (blocks available to unprivileged users) is the number `df` shows
//! as available, and it is what the panel's "disk free" means. Reserved blocks
//! therefore count as used, which is correct for the user looking at the panel.
//!
//! This is the one module besides `nvml` that needs `unsafe`: `statvfs` has no
//! safe wrapper in std. The block is two calls and the struct is `repr(C)` in
//! libc, so the FFI surface stays as small as it can be.

#![allow(unsafe_code)]

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::SensorsError;

/// Space on one mount point, in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Disk {
    /// Mount point that was measured.
    pub path: PathBuf,
    /// `f_blocks * f_frsize`.
    pub total_bytes: u64,
    /// `f_bavail * f_frsize`.
    pub available_bytes: u64,
}

/// Measure the filesystem mounted at `path` (any path inside it works).
pub fn read(path: &Path) -> Result<Disk, SensorsError> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| SensorsError::parse(path, "mount path contains a NUL byte"))?;
    // SAFETY: `statvfs` only writes into the provided zeroed struct, and
    // `c_path` is a valid NUL-terminated string for the duration of the call.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(SensorsError::io(path, std::io::Error::last_os_error()));
    }
    // POSIX leaves f_frsize optional; f_bsize is the same block size on Linux
    // filesystems that do not fill it in.
    let block = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    } as u64;
    Ok(Disk {
        path: path.to_path_buf(),
        total_bytes: (stat.f_blocks as u64).saturating_mul(block),
        available_bytes: (stat.f_bavail as u64).saturating_mul(block),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_filesystem_is_measurable() {
        let disk = read(Path::new("/")).expect("/ must be statvfs-able");
        assert!(disk.total_bytes > 0);
        assert!(disk.available_bytes <= disk.total_bytes);
    }

    #[test]
    fn a_missing_mount_is_an_error_not_a_zero() {
        let err = read(Path::new("/definitely/not/a/mount")).unwrap_err();
        assert!(matches!(err, SensorsError::Io { .. }), "{err}");
    }
}
