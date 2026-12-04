//! What the host lends the vault (docs/RUST.md R7): the file system, its watcher and the clock.
//!
//! The vault does no I/O of its own. Every look at the disk (`QFileInfo`, `QDirIterator`,
//! `std::filesystem::last_write_time`), every read and write (`QFile`, `QSaveFile`), every rename
//! and removal goes through [`VaultFs`]; the file system watcher (`QFileSystemWatcher`) through
//! [`VaultWatcher`]; the wall clock (`QDateTime::currentDateTime`) through [`VaultClock`].
//!
//! Phase 0's `brulion-host` lends HTTP, the clock and processes but no file system (2026-12-04,
//! branch `t3/rust-phase0-foundation`): the trait is defined here, in the shape of those traits
//! (object-safe, `Send + Sync`, blocking calls on a thread the host owns), so the bridge's facade
//! can implement it over Qt — or [`crate::StdFs`] (feature `std-fs`) serves.
//!
//! Paths are absolute, with "/" separators (Qt's spelling on every platform: "C:/Notatki"), in
//! UTF-8.

use std::io::{Read, Write};

/// What an entry is (followed through a link).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    /// A device, a socket, a pipe: neither file nor folder to the vault.
    Other,
}

/// What a link leads to, or the entry itself when it is none (`QFileInfo` follows links for all
/// of these, as `stat(2)` does).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    /// Bytes (0 for a folder's purposes; the vault never reads a folder's size).
    pub size: i64,
    /// Modification time, ms since the epoch (UTC).
    pub mtime_ms: i64,
    /// The modification time in nanoseconds of the file system's clock (not the Unix epoch) when
    /// the file system keeps it finer than milliseconds; `None` when it is a whole millisecond
    /// (coarse time stamps: FAT, exFAT, HFS+, the browser's file system) — `vaultutil::fineMtime()`.
    pub fine_mtime: Option<i64>,
    /// Metadata change time (ms since the epoch), when the file system has one.
    pub ctime_ms: Option<i64>,
    /// Birth time (ms since the epoch), when the file system has one.
    pub birth_ms: Option<i64>,
    /// `QFileInfo::isReadable()`.
    pub readable: bool,
    /// `QFileInfo::isWritable()`.
    pub writable: bool,
    /// `QFileInfo::isExecutable()` (a folder's search permission).
    pub executable: bool,
}

/// What is at a path: `QFileInfo`'s answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    /// The entry itself is a symbolic link (`QFileInfo::isSymLink()`; a Windows junction and a
    /// shortcut count as links too).
    pub is_symlink: bool,
    /// What it is, followed through a link; `None` for a link that leads nowhere.
    pub target: Option<Target>,
}

impl Meta {
    /// `QFileInfo::exists()`: there, followed through a link.
    pub fn exists(&self) -> bool {
        self.target.is_some()
    }
    /// `QFileInfo::isDir()`.
    pub fn is_dir(&self) -> bool {
        matches!(
            self.target,
            Some(Target {
                kind: Kind::Dir,
                ..
            })
        )
    }
    /// `QFileInfo::isFile()`.
    pub fn is_file(&self) -> bool {
        matches!(
            self.target,
            Some(Target {
                kind: Kind::File,
                ..
            })
        )
    }
}

/// What a [`VaultFs::replace`] did (`vault/filesync.h`'s `Replaced`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replaced {
    Done,
    /// Refused for a moment: another program holds one of the files (on Windows a virus scanner,
    /// an indexer, a sync client) — tried again.
    Busy(String),
    /// Any other failure: final.
    Failed(String),
}

/// A file open for writing (a temporary file of an atomic write, a staged download).
pub trait FsWriter: Write + Send {
    /// Syncs the file's data to its storage (`fdatasync()`, `FlushFileBuffers()`).
    fn sync(&mut self) -> Result<(), String>;
}

/// Why a file could not be created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateError {
    /// Something is there already (`O_EXCL`).
    pub exists: bool,
    /// `QFile::errorString()`.
    pub message: String,
}

/// The file system, lent by the host.
pub trait VaultFs: Send + Sync {
    /// What is at `path`; `None` when nothing is (not even a link: `lstat(2)` fails).
    fn metadata(&self, path: &str) -> Option<Meta>;
    /// `QFileInfo::canonicalFilePath()`: every link resolved, `None` when it leads nowhere.
    fn canonical_path(&self, path: &str) -> Option<String>;
    /// The names in the folder `path` (hidden and system ones too, no "." and ".."), in the file
    /// system's order. `Err` (the reason) when it cannot be listed.
    fn read_dir(&self, path: &str) -> Result<Vec<String>, String>;
    /// The content of the file at `path` (followed through a link: callers look first), at most
    /// `limit` bytes: `Ok(None)` when it holds more — by its size, or by what reading it gave (a
    /// file of /proc reports no size and may never end: read in pieces, never more than
    /// `limit + 1` bytes in memory). `Err` with `QFile::errorString()`.
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String>;
    /// The file open for reading in pieces (no limit).
    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String>;
    /// A new file at `path`, never over an existing entry (`O_CREAT | O_EXCL`), open for writing.
    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError>;
    /// The file at `path` open for writing from its start, created or truncated.
    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String>;
    /// Syncs the data of the existing file at `path` (opened for writing, never truncated).
    fn sync_file(&self, path: &str) -> Result<(), String>;
    /// Gives `to` the permissions of `from` (`QFile::setPermissions(QFileInfo(from).permissions())`).
    fn copy_permissions(&self, from: &str, to: &str);
    /// `QFile::rename()` / `QDir::rename()`: renames the entry `from` itself (a link stays a link)
    /// to `to`, refused when something is at `to` already.
    fn rename(&self, from: &str, to: &str) -> bool;
    /// Renames the file `from` over the file `to` in one step (`to` may exist and is replaced):
    /// the platform's rename of an atomic write (`filesync.h`'s `FileReplace`).
    fn replace(&self, from: &str, to: &str) -> Replaced;
    /// Removes the entry at `path` (a link itself, never what it points to); not a folder.
    fn remove_file(&self, path: &str) -> bool;
    /// Removes the empty folder at `path` (`QDir().rmdir()`).
    fn remove_dir(&self, path: &str) -> bool;
    /// Removes the folder at `path` with everything in it, never following links
    /// (`QDir::removeRecursively()`).
    fn remove_dir_all(&self, path: &str) -> bool;
    /// Creates the folder `path` (its parent there: `QDir().mkdir()`).
    fn create_dir(&self, path: &str) -> bool;
    /// Creates the folder `path` and the missing ones above it (`QDir().mkpath()`).
    fn create_dir_all(&self, path: &str) -> bool;
    /// Identity of the storage holding the folder `path` ("" unknown: never compared). The C++
    /// default: `QStorageInfo`'s device and mount root.
    fn storage_id(&self, path: &str) -> String;
    /// Whether the vault's own writes sync their data themselves (`filesync.h`: a `FileSync` set,
    /// as the app does). Without it a write is `QSaveFile`'s and the echo of an own save lists
    /// its folder.
    fn syncs(&self) -> bool {
        true
    }
    /// Nanoseconds of a clock that never goes back (`QElapsedTimer`): the time an own write's
    /// steps take, against the file system's stamps.
    fn monotonic_ns(&self) -> u64;
    /// Waits `ms` milliseconds (a rename refused for a moment is tried again a little later).
    fn sleep_ms(&self, ms: u64);
}

/// The file system watcher (`QFileSystemWatcher`), lent by the host. Its events come back
/// through [`crate::Vault::on_watcher_event`].
pub trait VaultWatcher: Send {
    /// Watches `paths` (folders and files, absolute); returns those that cannot be watched.
    fn add_paths(&mut self, paths: &[String]) -> Vec<String>;
    fn remove_paths(&mut self, paths: &[String]);
    /// The folders watched now.
    fn directories(&self) -> Vec<String>;
    /// The files watched now.
    fn files(&self) -> Vec<String>;
}

/// The wall clock, lent by the host (`QDateTime::currentDateTime`; tests set their own).
pub trait VaultClock: Send + Sync {
    /// Now, ms since the epoch.
    fn now_ms(&self) -> i64;
    /// The time zone of local wall-clock times (trash stamps; History shows its times in it).
    fn time_zone(&self) -> jiff::tz::TimeZone;
}

/// The system's clock and zone.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl VaultClock for SystemClock {
    fn now_ms(&self) -> i64 {
        jiff::Timestamp::now().as_millisecond()
    }
    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::system()
    }
}

/// The local wall-clock date and time of `ms` (ms since the epoch) in `zone`.
pub fn local_time(ms: i64, zone: &jiff::tz::TimeZone) -> Option<jiff::civil::DateTime> {
    let ts = jiff::Timestamp::from_millisecond(ms).ok()?;
    Some(zone.to_datetime(ts))
}

/// A watcher that delivers no events of its own but keeps the watched paths as
/// `QFileSystemWatcher` does (a path that is not there cannot be watched; folders and files apart,
/// by what is there): the vault's default, for a host that feeds the events itself.
pub struct RecordingWatcher {
    fs: std::sync::Arc<dyn VaultFs>,
    dirs: std::collections::BTreeSet<String>,
    files: std::collections::BTreeSet<String>,
}

impl RecordingWatcher {
    pub fn new(fs: std::sync::Arc<dyn VaultFs>) -> Self {
        Self {
            fs,
            dirs: Default::default(),
            files: Default::default(),
        }
    }
}

impl std::fmt::Debug for RecordingWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingWatcher")
            .field("dirs", &self.dirs)
            .field("files", &self.files)
            .finish()
    }
}

impl VaultWatcher for RecordingWatcher {
    fn add_paths(&mut self, paths: &[String]) -> Vec<String> {
        let mut failed = Vec::new();
        for p in paths {
            match self.fs.metadata(p) {
                Some(meta) if meta.is_dir() => {
                    self.dirs.insert(p.clone());
                }
                Some(meta) if meta.exists() => {
                    self.files.insert(p.clone());
                }
                _ => failed.push(p.clone()),
            }
        }
        failed
    }
    fn remove_paths(&mut self, paths: &[String]) {
        for p in paths {
            self.dirs.remove(p);
            self.files.remove(p);
        }
    }
    fn directories(&self) -> Vec<String> {
        self.dirs.iter().cloned().collect()
    }
    fn files(&self) -> Vec<String> {
        self.files.iter().cloned().collect()
    }
}
