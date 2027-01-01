//! [`StdFs`]: [`VaultFs`] over `std::fs` (feature `std-fs`) — what a Rust host lends the vault,
//! and what the real-disk tests run against. The core never constructs it (R7).
//!
//! # Differences from Qt
//!
//! * `readable` / `writable` / `executable` come from the permission bits that apply to everyone
//!   who owns the file (Unix: the owner's bits; elsewhere `readonly()`), not from `access(2)`:
//!   `std` has no safe call for it. A folder is readable when it can be listed.
//! * The storage identity is the device number (Unix), not `QStorageInfo`'s device and mount root;
//!   "" elsewhere (never compared).
//! * `replace` is `std::fs::rename` (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` on Windows);
//!   permission and busy refusals count as [`Replaced::Busy`], as the C++'s fallback does.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::fs::{CreateError, FsWriter, Kind, Meta, Replaced, Target, VaultFs};

/// The file system of the machine.
#[derive(Debug)]
pub struct StdFs {
    start: Instant,
}

impl Default for StdFs {
    fn default() -> Self {
        Self::new()
    }
}

impl StdFs {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

fn ms_of(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
}

/// `vaultutil::fineStampOf()`: whole milliseconds are coarse; else nanoseconds modulo 2^64.
fn fine_of(time: SystemTime) -> Option<i64> {
    let (secs, nanos) = match time.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_nanos() as i64),
        Err(e) => {
            let d = e.duration();
            let total = -(d.as_nanos() as i128);
            (
                total.div_euclid(1_000_000_000) as i64,
                total.rem_euclid(1_000_000_000) as i64,
            )
        }
    };
    if nanos % 1_000_000 == 0 {
        return None;
    }
    Some(
        (secs as u64)
            .wrapping_mul(1_000_000_000)
            .wrapping_add(nanos as u64) as i64,
    )
}

/// `vaultutil::fineStampOf()` of a file time: `None` for a whole millisecond (coarse), else its
/// nanoseconds since the epoch modulo 2^64 (only compared with each other).
pub fn fine_stamp_of(time: SystemTime) -> Option<i64> {
    fine_of(time)
}

#[cfg(unix)]
fn perms(meta: &fs::Metadata) -> (bool, bool, bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode();
    (mode & 0o400 != 0, mode & 0o200 != 0, mode & 0o100 != 0)
}

#[cfg(not(unix))]
fn perms(meta: &fs::Metadata) -> (bool, bool, bool) {
    (true, !meta.permissions().readonly(), true)
}

fn target(meta: &fs::Metadata, path: &str) -> Target {
    let kind = if meta.is_dir() {
        Kind::Dir
    } else if meta.is_file() {
        Kind::File
    } else {
        Kind::Other
    };
    let (mut readable, writable, executable) = perms(meta);
    if kind == Kind::Dir {
        readable = readable && fs::read_dir(path).is_ok();
    }
    let modified = meta.modified().ok();
    #[cfg(unix)]
    let ctime_ms = {
        use std::os::unix::fs::MetadataExt;
        Some(meta.ctime() * 1000 + meta.ctime_nsec() / 1_000_000)
    };
    #[cfg(not(unix))]
    let ctime_ms = None;
    Target {
        kind,
        size: meta.len() as i64,
        mtime_ms: modified.map_or(0, ms_of),
        fine_mtime: modified.and_then(fine_of),
        ctime_ms,
        birth_ms: meta.created().ok().map(ms_of),
        readable,
        writable,
        executable,
    }
}

struct StdWriter(File);

impl Write for StdWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

impl FsWriter for StdWriter {
    fn sync(&mut self) -> Result<(), String> {
        self.0.sync_data().map_err(|e| e.to_string())
    }
}

impl VaultFs for StdFs {
    fn metadata(&self, path: &str) -> Option<Meta> {
        let own = fs::symlink_metadata(path).ok()?;
        let is_symlink = own.file_type().is_symlink();
        let target = if is_symlink {
            fs::metadata(path).ok().map(|m| target(&m, path))
        } else {
            Some(target(&own, path))
        };
        Some(Meta { is_symlink, target })
    }

    fn canonical_path(&self, path: &str) -> Option<String> {
        let p = fs::canonicalize(path).ok()?;
        let s = p.to_str()?.replace('\\', "/");
        // (Windows' verbatim prefix, as Qt never shows it.)
        if let Some(rest) = s.strip_prefix("//?/") {
            if let Some(unc) = rest
                .strip_prefix("UNC/")
                .or_else(|| rest.strip_prefix("unc/"))
            {
                return Some(format!("//{unc}"));
            }
            return Some(rest.to_string());
        }
        Some(s)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if let Some(name) = entry.file_name().to_str() {
                out.push(name.to_string());
            }
        }
        Ok(out)
    }

    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let metadata = file.metadata().map_err(|e| e.to_string())?;
        // A folder opens on Unix, with a size of its own (4096 on ext4): refused before the size
        // is compared, as QFile::open refuses one ("is a directory"), on every file system.
        if metadata.is_dir() {
            return Err(format!("{path}: is a directory"));
        }
        let size = metadata.len();
        if size > limit {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        if size > 0 {
            bytes.reserve(size as usize);
            (&mut file)
                .take(size)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            return Ok(Some(bytes));
        }
        // No size (empty, or a file of /proc or /sys, some of which never end): in pieces.
        (&mut file)
            .take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        Ok((bytes.len() as u64 <= limit).then_some(bytes))
    }

    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        Ok(Box::new(File::open(path).map_err(|e| e.to_string())?))
    }

    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map(|f| Box::new(StdWriter(f)) as Box<dyn FsWriter>)
            .map_err(|e| CreateError {
                exists: e.kind() == std::io::ErrorKind::AlreadyExists,
                message: e.to_string(),
            })
    }

    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        File::create(path)
            .map(|f| Box::new(StdWriter(f)) as Box<dyn FsWriter>)
            .map_err(|e| e.to_string())
    }

    fn sync_file(&self, path: &str) -> Result<(), String> {
        let file = OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        file.sync_data().map_err(|e| e.to_string())
    }

    fn copy_permissions(&self, from: &str, to: &str) {
        if let Ok(meta) = fs::metadata(from) {
            let _ = fs::set_permissions(to, meta.permissions());
        }
    }

    fn rename(&self, from: &str, to: &str) -> bool {
        // Refused over an existing entry, as QFile::rename() — but a case-only rename of the
        // source itself, which a case-insensitive file system shows at both names.
        if fs::symlink_metadata(to).is_ok()
            && !from.eq_ignore_ascii_case(to)
            && from.to_lowercase() != to.to_lowercase()
        {
            return false;
        }
        fs::rename(from, to).is_ok()
    }

    fn replace(&self, from: &str, to: &str) -> Replaced {
        match fs::rename(from, to) {
            Ok(()) => Replaced::Done,
            Err(e)
                if e.kind() == std::io::ErrorKind::PermissionDenied
                    || e.kind() == std::io::ErrorKind::ResourceBusy =>
            {
                Replaced::Busy(e.to_string())
            }
            Err(e) => Replaced::Failed(e.to_string()),
        }
    }

    fn remove_file(&self, path: &str) -> bool {
        fs::remove_file(path).is_ok()
    }

    fn remove_dir(&self, path: &str) -> bool {
        fs::remove_dir(path).is_ok()
    }

    fn remove_dir_all(&self, path: &str) -> bool {
        // (std's never follows links inside.)
        fs::remove_dir_all(path).is_ok()
    }

    fn create_dir(&self, path: &str) -> bool {
        fs::create_dir(path).is_ok()
    }

    fn create_dir_all(&self, path: &str) -> bool {
        fs::create_dir_all(path).is_ok()
    }

    #[cfg(unix)]
    fn storage_id(&self, path: &str) -> String {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(path)
            .map(|m| m.dev().to_string())
            .unwrap_or_default()
    }

    #[cfg(not(unix))]
    fn storage_id(&self, _path: &str) -> String {
        String::new()
    }

    fn monotonic_ns(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }

    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}
