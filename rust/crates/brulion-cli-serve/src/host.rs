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
    /// Atomically writes a regular notebook or project file `bytes` to `path`, creating parent
    /// folders as needed: an existing file keeps its permission bits (an executable script stays
    /// executable), a new one gets the default permissions (umask).
    fn write_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), String>;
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
        atomic_write(Path::new(path), bytes, AtomicMode::Private).map_err(|e| e.to_string())
    }

    fn write_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        atomic_write(Path::new(path), bytes, AtomicMode::Regular).map_err(|e| e.to_string())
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

/// What [`atomic_write`] gives the file it writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AtomicMode {
    /// Owner-only (0600 on Unix) from before the first byte is written.
    Private,
    /// The permission bits of the file it replaces, else the default ones (umask).
    Regular,
}

/// How many unique temporary names [`atomic_write`] tries before giving up.
const TEMP_ATTEMPTS: u32 = 16;

/// Writes `bytes` to a new temporary file beside `target` and renames it over `target`.
///
/// The temporary file has an unpredictable name (`.brulion-tmp-<pid>-<random>`) and is created
/// with `create_new` (`O_CREAT | O_EXCL`), which never opens an existing file and never follows a
/// symlink, even a dangling one: nothing a synced or cloned folder holds (a user's `<file>.new`, a
/// planted symlink) is truncated, written through or renamed away. A symlink at `target` itself is
/// replaced by the rename, not followed, and its mode is never read through it. The temporary file
/// is removed when writing, syncing or renaming fails.
fn atomic_write(target: &Path, bytes: &[u8], mode: AtomicMode) -> std::io::Result<()> {
    let parent = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)?;
    #[cfg(unix)]
    let final_mode = match mode {
        AtomicMode::Private => Some(0o600),
        AtomicMode::Regular => {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::symlink_metadata(target)
                .ok()
                .filter(std::fs::Metadata::is_file)
                .map(|m| m.permissions().mode() & 0o777)
        }
    };
    // A file whose final bits are known starts owner-only and gets them before the rename, so
    // private bytes are never readable by others, not even for a moment; a new regular file is
    // created with the default permissions (umask).
    #[cfg(unix)]
    let (temp, mut file) = create_temp(parent, final_mode.is_some())?;
    #[cfg(not(unix))]
    let (temp, mut file) = create_temp(parent, mode == AtomicMode::Private)?;
    let written = (|| -> std::io::Result<()> {
        #[cfg(unix)]
        if let Some(bits) = final_mode {
            use std::os::unix::fs::PermissionsExt as _;
            file.set_permissions(std::fs::Permissions::from_mode(bits))?;
        }
        file.write_all(bytes)?;
        file.sync_all()
    })();
    drop(file);
    let renamed = written.and_then(|()| std::fs::rename(&temp, target));
    if renamed.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    renamed
}

/// Creates a new, empty temporary file with a unique random name inside `dir`.
/// `owner_only` creates it with mode 0600 on Unix (ignored elsewhere).
fn create_temp(
    dir: &Path,
    owner_only: bool,
) -> std::io::Result<(std::path::PathBuf, std::fs::File)> {
    let mut last = None;
    for _ in 0..TEMP_ATTEMPTS {
        let mut random = [0_u8; 8];
        brulion_crypto::system_random(&mut random);
        let suffix: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let temp = dir.join(format!(".brulion-tmp-{}-{suffix}", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if owner_only {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = owner_only;
        match options.open(&temp) {
            Ok(file) => return Ok((temp, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => last = Some(err),
            Err(err) => return Err(err),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no unique temporary file name")))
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

    /// Stores `bytes` at `path`; `private` marks the file owner-only, `None` keeps the mark of
    /// the file it replaces (a new file is not private), like [`StateFs::write_atomic`].
    fn write_file(
        &mut self,
        path: &str,
        bytes: &[u8],
        private: Option<bool>,
    ) -> Result<(), String> {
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
        let private = private.unwrap_or_else(|| self.files.get(&p).is_some_and(|f| f.private));
        self.files.insert(
            p,
            MemFile {
                bytes: bytes.to_vec(),
                modified_ms: self.now_ms,
                private,
            },
        );
        Ok(())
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
            if cur.is_empty() || cur.ends_with('/') {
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
        self.write_file(path, bytes, Some(true))
    }

    fn write_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.write_file(path, bytes, None)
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
