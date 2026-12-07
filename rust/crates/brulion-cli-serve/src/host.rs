//! Narrow R7 host seams for `brulion-cli-serve`: state-file storage ([`StateFs`]), wall/monotonic
//! clock ([`SystemClock`]), and deterministic in-memory doubles ([`MemStateFs`]).
//!
//! No Qt, no async runtime, and no raw OS sockets or PTY assumptions live inside the protocol
//! modules: every module takes narrow traits so production binaries wire real OS handles while
//! tests drive everything deterministically in memory.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use brulion_host::Clock;
use brulion_qt::clean_path;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// A shared clock handle (mirrors `brulion-acp::ClockHandle`).
pub type ClockHandle = Arc<dyn Clock + Send + Sync>;

/// A shared single-threaded file-system handle (R7).
pub type FsHandle = Rc<RefCell<dyn StateFs>>;

/// Constructs a real [`StdStateFs`] behind [`FsHandle`].
pub fn std_fs() -> FsHandle {
    Rc::new(RefCell::new(StdStateFs::new()))
}

/// Receives diagnostic log lines from servers and daemons.
pub type LogSink = Box<dyn FnMut(&str)>;

/// File-system seam for server state, project registries, TLS certificates, and scratch folders.
pub trait StateFs {
    fn exists(&self, path: &str) -> bool;
    fn is_dir(&self, path: &str) -> bool;
    fn is_symlink(&self, path: &str) -> bool;
    fn read(&self, path: &str) -> Result<Vec<u8>, String>;
    /// Atomically writes `bytes` to `path` creating parent folders as needed, with owner-only
    /// permissions (0600 on Unix).
    fn write_private_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), String>;
    fn modified_ms(&self, path: &str) -> Option<i64>;
    fn file_size(&self, path: &str) -> Option<u64>;
    fn mkdir_all(&mut self, path: &str) -> Result<(), String>;
    fn remove_file(&mut self, path: &str) -> Result<(), String>;
    fn canonicalize(&self, path: &str) -> Option<String>;
    /// Lists entry names (direct children, not full paths) inside directory `path`, sorted.
    fn list_dir(&self, path: &str) -> Vec<String>;
}

/// Real file-system implementation of [`StateFs`] using `std::fs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdStateFs;

impl StdStateFs {
    pub fn new() -> Self {
        Self
    }
}

impl StateFs for StdStateFs {
    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn is_dir(&self, path: &str) -> bool {
        std::fs::metadata(path).is_ok_and(|m| m.is_dir())
    }

    fn is_symlink(&self, path: &str) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| e.to_string())
    }

    fn write_private_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let target = Path::new(path);
        if let Some(parent) = target.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let temp = format!("{path}.new");
        let write_result = (|| -> std::io::Result<()> {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.mode(0o600);
            }
            let mut file = options.open(&temp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temp, target)
        })();
        if let Err(err) = write_result {
            let _ = std::fs::remove_file(&temp);
            return Err(err.to_string());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(target, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    fn modified_ms(&self, path: &str) -> Option<i64> {
        let meta = std::fs::metadata(path).ok()?;
        let time = meta.modified().ok()?;
        match time.duration_since(UNIX_EPOCH) {
            Ok(after) => i64::try_from(after.as_millis()).ok(),
            Err(before) => i64::try_from(before.duration().as_millis())
                .ok()
                .map(|m| -m),
        }
    }

    fn file_size(&self, path: &str) -> Option<u64> {
        std::fs::metadata(path).ok().map(|m| m.len())
    }

    fn mkdir_all(&mut self, path: &str) -> Result<(), String> {
        std::fs::create_dir_all(path).map_err(|e| e.to_string())
    }

    fn remove_file(&mut self, path: &str) -> Result<(), String> {
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }

    fn canonicalize(&self, path: &str) -> Option<String> {
        std::fs::canonicalize(path)
            .ok()
            .map(|p| clean_path(&p.to_string_lossy()))
    }

    fn list_dir(&self, path: &str) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(path) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }
}

/// One file stored inside [`MemStateFs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemFile {
    pub bytes: Vec<u8>,
    pub modified_ms: i64,
    pub private: bool,
}

/// Deterministic in-memory [`StateFs`] for unit and integration tests.
#[derive(Debug, Clone, Default)]
pub struct MemStateFs {
    files: BTreeMap<String, MemFile>,
    dirs: BTreeSet<String>,
    symlinks: BTreeMap<String, String>,
    now_ms: i64,
    fail_writes: Option<String>,
}

impl MemStateFs {
    pub fn new() -> Self {
        let mut fs = Self {
            now_ms: 1_700_000_000_000,
            ..Self::default()
        };
        fs.dirs.insert("/".to_owned());
        fs
    }

    pub fn set_time_ms(&mut self, ms: i64) {
        self.now_ms = ms;
    }

    pub fn advance_ms(&mut self, delta: i64) {
        self.now_ms += delta;
    }

    pub fn set_fail_writes(&mut self, error: Option<String>) {
        self.fail_writes = error;
    }

    pub fn insert_dir(&mut self, path: &str) {
        let p = clean_path(path);
        let mut cur = String::new();
        for part in p.split('/') {
            if part.is_empty() {
                if cur.is_empty() {
                    cur.push('/');
                    self.dirs.insert(cur.clone());
                }
                continue;
            }
            if cur.ends_with('/') {
                cur.push_str(part);
            } else if cur.is_empty() {
                cur.push_str(part);
            } else {
                cur.push('/');
                cur.push_str(part);
            }
            self.dirs.insert(cur.clone());
        }
    }

    pub fn insert_file(&mut self, path: &str, bytes: impl Into<Vec<u8>>) {
        let p = clean_path(path);
        if let Some(slash) = p.rfind('/')
            && slash > 0
        {
            self.insert_dir(&p[..slash]);
        }
        self.now_ms += 1;
        self.files.insert(
            p,
            MemFile {
                bytes: bytes.into(),
                modified_ms: self.now_ms,
                private: false,
            },
        );
    }

    pub fn insert_symlink(&mut self, link: &str, target: &str) {
        let l = clean_path(link);
        if let Some(slash) = l.rfind('/')
            && slash > 0
        {
            self.insert_dir(&l[..slash]);
        }
        self.symlinks.insert(l, clean_path(target));
    }

    pub fn file_bytes(&self, path: &str) -> Option<&[u8]> {
        let resolved = self.resolve_symlinks(&clean_path(path))?;
        self.files.get(&resolved).map(|f| f.bytes.as_slice())
    }

    pub fn is_private(&self, path: &str) -> bool {
        self.files.get(&clean_path(path)).is_some_and(|f| f.private)
    }

    fn resolve_symlinks(&self, path: &str) -> Option<String> {
        let mut current = clean_path(path);
        for _ in 0..16 {
            if let Some(target) = self.symlinks.get(&current) {
                current = target.clone();
                continue;
            }
            // Check symlinked ancestor prefixes.
            let mut replaced = None;
            for (link, target) in &self.symlinks {
                let prefix = if link.ends_with('/') {
                    link.clone()
                } else {
                    format!("{link}/")
                };
                if let Some(rest) = current.strip_prefix(&prefix) {
                    replaced = Some(clean_path(&format!("{target}/{rest}")));
                    break;
                }
            }
            if let Some(next) = replaced {
                current = next;
                continue;
            }
            return Some(current);
        }
        None
    }
}

impl StateFs for MemStateFs {
    fn exists(&self, path: &str) -> bool {
        let Some(resolved) = self.resolve_symlinks(path) else {
            return false;
        };
        self.files.contains_key(&resolved) || self.dirs.contains(&resolved)
    }

    fn is_dir(&self, path: &str) -> bool {
        let Some(resolved) = self.resolve_symlinks(path) else {
            return false;
        };
        self.dirs.contains(&resolved)
    }

    fn is_symlink(&self, path: &str) -> bool {
        self.symlinks.contains_key(&clean_path(path))
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        let resolved = self
            .resolve_symlinks(path)
            .ok_or_else(|| format!("symlink loop: {path}"))?;
        self.files
            .get(&resolved)
            .map(|f| f.bytes.clone())
            .ok_or_else(|| format!("not found: {path}"))
    }

    fn write_private_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        if let Some(err) = &self.fail_writes {
            return Err(err.clone());
        }
        let p = clean_path(path);
        if let Some(slash) = p.rfind('/')
            && slash > 0
        {
            self.insert_dir(&p[..slash]);
        }
        self.now_ms += 1;
        self.files.insert(
            p,
            MemFile {
                bytes: bytes.to_vec(),
                modified_ms: self.now_ms,
                private: true,
            },
        );
        Ok(())
    }

    fn modified_ms(&self, path: &str) -> Option<i64> {
        let resolved = self.resolve_symlinks(path)?;
        self.files.get(&resolved).map(|f| f.modified_ms)
    }

    fn file_size(&self, path: &str) -> Option<u64> {
        let resolved = self.resolve_symlinks(path)?;
        self.files.get(&resolved).map(|f| f.bytes.len() as u64)
    }

    fn mkdir_all(&mut self, path: &str) -> Result<(), String> {
        if let Some(err) = &self.fail_writes {
            return Err(err.clone());
        }
        self.insert_dir(path);
        Ok(())
    }

    fn remove_file(&mut self, path: &str) -> Result<(), String> {
        let p = clean_path(path);
        if self.symlinks.remove(&p).is_some() || self.files.remove(&p).is_some() {
            Ok(())
        } else {
            Err(format!("not found: {path}"))
        }
    }

    fn canonicalize(&self, path: &str) -> Option<String> {
        let resolved = self.resolve_symlinks(path)?;
        if self.files.contains_key(&resolved) || self.dirs.contains(&resolved) {
            Some(resolved)
        } else {
            None
        }
    }

    fn list_dir(&self, path: &str) -> Vec<String> {
        let Some(dir) = self.resolve_symlinks(path) else {
            return Vec::new();
        };
        if !self.dirs.contains(&dir) {
            return Vec::new();
        }
        let prefix = if dir == "/" {
            "/".to_owned()
        } else {
            format!("{dir}/")
        };
        let mut names = BTreeSet::new();
        for key in self
            .files
            .keys()
            .chain(self.dirs.iter())
            .chain(self.symlinks.keys())
        {
            if let Some(rest) = key.strip_prefix(&prefix)
                && !rest.is_empty()
                && !rest.contains('/')
            {
                names.insert(rest.to_owned());
            }
        }
        names.into_iter().collect()
    }
}

/// Real system clock implementing [`brulion_host::Clock`].
#[derive(Debug)]
pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now_local(&self) -> DateTime {
        TimeZone::system().to_datetime(Timestamp::now())
    }

    fn now_utc_ms(&self) -> i64 {
        Timestamp::now().as_millisecond()
    }

    fn monotonic_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}
