//! A folder of this device as the other side of a sync (`folderstorage.h`; docs/ANDROID.md "A
//! folder picked in the system's dialog"): the notebook lives in the app's own storage, where
//! files are fast, watched and written atomically, and the engine keeps it in sync with a folder
//! the app reaches only through an API of the system — Android's Storage Access Framework — or a
//! plain folder ([`LocalFolderStorage`]: the tests, and any platform). `FolderDavTransport`
//! ([`crate::foldertransport`]) puts such a folder behind the transport of a WebDAV client, so
//! the engine, its three-way merge and its guards are the same as with Nextcloud.
//!
//! Differences from the C++: methods take `&self` (a storage is shared: the host and the
//! transport hold it, and a double changes its behaviour while it is in use); a file's
//! pieces are `&[u8]` sinks and `Vec<u8>` sources.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use crate::http::STREAM_PIECE_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FolderErrorCode {
    #[default]
    None,
    /// The path (or the folder it should be in) does not exist.
    NotFound,
    /// A folder to create exists already, or a move's destination.
    Exists,
    /// No access any more (Android: the picked folder's permission was taken back).
    NotAllowed,
    /// The folder itself cannot be reached (storage removed, provider gone).
    Unavailable,
    /// The storage cannot do this (a move): the caller has another way.
    Unsupported,
    /// Reading or writing failed.
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderError {
    pub code: FolderErrorCode,
    /// Technical details (English), for logs.
    pub message: String,
}

impl FolderError {
    pub fn is_error(&self) -> bool {
        self.code != FolderErrorCode::None
    }

    pub fn is(&self, code: FolderErrorCode) -> bool {
        self.code == code
    }

    pub fn make(code: FolderErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// "not-found", "exists", "not-allowed", "unavailable", "unsupported", "failed" ("" for None).
pub fn folder_error_name(code: FolderErrorCode) -> &'static str {
    match code {
        FolderErrorCode::None => "",
        FolderErrorCode::NotFound => "not-found",
        FolderErrorCode::Exists => "exists",
        FolderErrorCode::NotAllowed => "not-allowed",
        FolderErrorCode::Unavailable => "unavailable",
        FolderErrorCode::Unsupported => "unsupported",
        FolderErrorCode::Failed => "failed",
    }
}

/// A file or folder of the storage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderEntry {
    /// The name as the storage spells it (`list`); "" for `stat` of the folder itself.
    pub name: String,
    pub is_dir: bool,
    /// Bytes (files).
    pub size: i64,
    /// Last modification, ms since the epoch; 0 when the storage does not say.
    pub mtime: i64,
}

#[derive(Debug, Clone, Default)]
pub struct FolderStatResult {
    /// `None` (and no error) when the path does not exist.
    pub entry: Option<FolderEntry>,
    pub error: FolderError,
}

#[derive(Debug, Clone, Default)]
pub struct FolderListResult {
    /// The folder's children (any order).
    pub entries: Vec<FolderEntry>,
    /// NotFound: the folder does not exist; never an empty list instead.
    pub error: FolderError,
}

#[derive(Debug, Clone, Default)]
pub struct FolderReadResult {
    pub data: Vec<u8>,
    pub error: FolderError,
}

/// A piece of a file read ([`FolderStorage::read_into`]): false stops the reading.
pub type PieceSink<'a> = &'a mut dyn FnMut(&[u8]) -> bool;
/// The next piece of a file to write ([`FolderStorage::write_from`]): an empty one at its end,
/// `None` when the source failed (then nothing is written).
pub type PieceSource<'a> = &'a mut dyn FnMut() -> Option<Vec<u8>>;

fn failed(what: &str, path: &str, why: &str) -> FolderError {
    FolderError::make(FolderErrorCode::Failed, format!("{what} {path}: {why}"))
}

/// `input` (an open file) handed to `sink` in pieces of [`STREAM_PIECE_BYTES`] until its end:
/// Failed (naming `file`) when it cannot be read, grows past `max_bytes` or a piece is refused.
pub fn read_pieces(
    input: &mut dyn Read,
    file: &str,
    max_bytes: i64,
    sink: PieceSink<'_>,
) -> FolderError {
    let mut piece = vec![0u8; STREAM_PIECE_BYTES];
    let mut total: i64 = 0;
    loop {
        let n = match input.read(&mut piece) {
            Ok(0) => return FolderError::default(),
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return failed("Read", file, &e.to_string()),
        };
        total += n as i64;
        if total > max_bytes {
            return failed("Read", file, &format!("it grew past {max_bytes} bytes"));
        }
        if !sink(&piece[..n]) {
            return failed("Read", file, "the piece read was not kept");
        }
    }
}

/// The folder, reached by relative paths: "Dziennik/2026-11-22.md", "" for the folder itself;
/// '/' between names, never "." or ".." (the transport refuses them before asking). Synchronous;
/// the transport calls it from one place at a time. Implementations tell a folder that cannot be
/// read from an empty one: a failed listing is an error, never an empty list — the engine would
/// take every file for deleted there.
pub trait FolderStorage {
    /// For log lines: what the folder is ("/home/jan/Notatki", "primary:Brulion").
    fn describe(&self) -> String;
    /// A file or folder; no entry when it does not exist.
    fn stat(&self, path: &str) -> FolderStatResult;
    /// The children of a folder.
    fn list(&self, folder: &str) -> FolderListResult;
    /// The whole file; Failed when it is larger than `max_bytes`.
    fn read(&self, path: &str, max_bytes: i64) -> FolderReadResult;
    /// Writes the whole file, created or replaced (its folder exists: else NotFound); the entry
    /// it has afterwards.
    fn write(&self, path: &str, data: &[u8]) -> FolderStatResult;
    /// Creates a folder in an existing one (else NotFound); Exists when the name is taken. ""
    /// is the folder itself: created where the storage can (else NotAllowed).
    fn make_folder(&self, path: &str) -> FolderError;
    /// Deletes a file, or a folder with everything in it; NotFound when missing.
    fn remove(&self, path: &str) -> FolderError;
    /// Moves or renames a file or folder into an existing folder; Exists when `to` is taken and
    /// not `overwrite`. Unsupported by default: the engine then copies and deletes.
    fn move_path(&self, from: &str, to: &str, overwrite: bool) -> FolderError {
        let _ = (from, to, overwrite);
        FolderError::make(
            FolderErrorCode::Unsupported,
            "This folder cannot move files",
        )
    }

    /// True when `read_into` and `write_from` hold no more than a piece of a file at a time (the
    /// transport then streams). False by default: they go through `read` and `write`, the whole
    /// file in memory.
    fn streams(&self) -> bool {
        false
    }

    /// The file handed to `sink` in order, in pieces of at most [`STREAM_PIECE_BYTES`]; errors as
    /// `read`'s, Failed when the sink refused a piece.
    fn read_into(&self, path: &str, max_bytes: i64, sink: PieceSink<'_>) -> FolderError {
        let read = self.read(path, max_bytes);
        if read.error.is_error() {
            return read.error;
        }
        for piece in read.data.chunks(STREAM_PIECE_BYTES) {
            if !sink(piece) {
                return FolderError::make(
                    FolderErrorCode::Failed,
                    format!("The piece read from {path} was not kept"),
                );
            }
        }
        FolderError::default()
    }

    /// The file written from `source`'s pieces until an empty one, created or replaced as
    /// `write` does — all of it or nothing: when the source fails (Failed) the file stays as it
    /// was.
    fn write_from(&self, path: &str, source: PieceSource<'_>) -> FolderStatResult {
        let mut data = Vec::new();
        loop {
            match source() {
                None => {
                    return FolderStatResult {
                        entry: None,
                        error: FolderError::make(
                            FolderErrorCode::Failed,
                            format!("The body for {path} could not be read"),
                        ),
                    };
                }
                Some(piece) if piece.is_empty() => break,
                Some(piece) => data.extend_from_slice(&piece),
            }
        }
        self.write(path, &data)
    }
}

/// A plain folder of the file system (`std::fs`; files written through a temporary file that
/// replaces the old one only when all of it was written, as `QSaveFile` does).
#[derive(Debug, Clone)]
pub struct LocalFolderStorage {
    root: String,
}

static SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// `QDir::cleanPath`: separators as '/', "." and ".." resolved, no trailing slash.
fn clean_path(path: &str) -> String {
    brulion_qt::clean_path(path)
}

fn entry_of(name: &str, meta: &fs::Metadata) -> FolderEntry {
    let is_dir = meta.is_dir();
    FolderEntry {
        name: name.to_owned(),
        is_dir,
        size: if is_dir { 0 } else { meta.len() as i64 },
        mtime: meta
            .modified()
            .ok()
            .map_or(0, |t| match t.duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_millis() as i64,
                Err(e) => -(e.duration().as_millis() as i64),
            }),
    }
}

impl LocalFolderStorage {
    pub fn new(root: &str) -> Self {
        Self {
            root: clean_path(root),
        }
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    fn absolute(&self, path: &str) -> String {
        if path.is_empty() {
            self.root.clone()
        } else {
            format!("{}/{path}", self.root)
        }
    }

    /// The file opened for reading, or why it cannot be (missing, a folder, over `max_bytes`).
    fn open_to_read(&self, path: &str, max_bytes: i64) -> Result<(fs::File, String), FolderError> {
        let file = self.absolute(path);
        let meta = match fs::metadata(&file) {
            Ok(meta) => meta,
            Err(_) => {
                return Err(FolderError::make(
                    FolderErrorCode::NotFound,
                    format!("No file {file}"),
                ));
            }
        };
        if meta.is_dir() {
            return Err(failed("Read", &file, "a folder"));
        }
        if meta.len() as i64 > max_bytes {
            return Err(failed(
                "Read",
                &file,
                &format!("{} bytes, more than {max_bytes}", meta.len()),
            ));
        }
        match fs::File::open(&file) {
            Ok(f) => Ok((f, file)),
            Err(e) => Err(failed("Read", &file, &e.to_string())),
        }
    }

    fn parent_exists(path: &str) -> bool {
        Path::new(path)
            .parent()
            .is_some_and(|p| p.as_os_str().is_empty() || p.is_dir())
    }
}

/// A temporary file next to `target` that becomes the target when committed, and is gone when
/// it is dropped without (`QSaveFile`).
struct SaveFile {
    target: PathBuf,
    temp: PathBuf,
    file: Option<fs::File>,
    committed: bool,
}

impl SaveFile {
    fn open(target: &str) -> std::io::Result<Self> {
        let target = PathBuf::from(target);
        let dir = target.parent().map(Path::to_path_buf).unwrap_or_default();
        let name = target
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let temp = dir.join(format!(
            ".brulion-tmp-{}-{}-{name}",
            std::process::id(),
            SAVE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let file = fs::File::create(&temp)?;
        // (The permissions of the file it replaces stay.)
        if let Ok(meta) = fs::metadata(&target) {
            let _ = fs::set_permissions(&temp, meta.permissions());
        }
        Ok(Self {
            target,
            temp,
            file: Some(file),
            committed: false,
        })
    }

    fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        match &mut self.file {
            Some(file) => file.write_all(bytes),
            None => Err(std::io::Error::other("closed")),
        }
    }

    fn commit(&mut self) -> std::io::Result<()> {
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        fs::rename(&self.temp, &self.target)?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for SaveFile {
    fn drop(&mut self) {
        if !self.committed {
            self.file = None;
            let _ = fs::remove_file(&self.temp);
        }
    }
}

impl FolderStorage for LocalFolderStorage {
    fn describe(&self) -> String {
        self.root.clone()
    }

    fn stat(&self, path: &str) -> FolderStatResult {
        let file = self.absolute(path);
        let Ok(meta) = fs::metadata(&file) else {
            return FolderStatResult::default();
        };
        let name = Path::new(&file)
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut entry = entry_of(&name, &meta);
        if path.is_empty() {
            entry.name.clear();
        }
        FolderStatResult {
            entry: Some(entry),
            error: FolderError::default(),
        }
    }

    fn list(&self, folder: &str) -> FolderListResult {
        let dir = self.absolute(folder);
        if !fs::metadata(&dir).is_ok_and(|m| m.is_dir()) {
            return FolderListResult {
                entries: Vec::new(),
                error: FolderError::make(FolderErrorCode::NotFound, format!("No folder {dir}")),
            };
        }
        let read = match fs::read_dir(&dir) {
            Ok(read) => read,
            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                return FolderListResult {
                    entries: Vec::new(),
                    error: FolderError::make(
                        FolderErrorCode::NotAllowed,
                        format!("Folder {dir} cannot be read"),
                    ),
                };
            }
            Err(e) => {
                return FolderListResult {
                    entries: Vec::new(),
                    error: failed("List", &dir, &e.to_string()),
                };
            }
        };
        let mut entries = Vec::new();
        for child in read.flatten() {
            let Ok(kind) = child.file_type() else {
                continue;
            };
            // A link names something elsewhere: not part of this folder's notes.
            if kind.is_symlink() {
                continue;
            }
            let Ok(meta) = child.metadata() else {
                continue;
            };
            if meta.is_file() || meta.is_dir() {
                entries.push(entry_of(&child.file_name().to_string_lossy(), &meta));
            }
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        FolderListResult {
            entries,
            error: FolderError::default(),
        }
    }

    fn read(&self, path: &str, max_bytes: i64) -> FolderReadResult {
        let mut data = Vec::new();
        let error = self.read_into(path, max_bytes, &mut |piece: &[u8]| {
            data.extend_from_slice(piece);
            true
        });
        if error.is_error() {
            return FolderReadResult {
                data: Vec::new(),
                error,
            };
        }
        FolderReadResult {
            data,
            error: FolderError::default(),
        }
    }

    fn write(&self, path: &str, data: &[u8]) -> FolderStatResult {
        let mut given = false;
        self.write_from(path, &mut || {
            if given {
                return Some(Vec::new());
            }
            given = true;
            Some(data.to_vec()) // (an empty file: the end at once)
        })
    }

    fn make_folder(&self, path: &str) -> FolderError {
        let dir = self.absolute(path);
        if Path::new(&dir).exists() {
            return FolderError::make(FolderErrorCode::Exists, format!("{dir} exists"));
        }
        if path.is_empty() {
            return match fs::create_dir_all(&dir) {
                Ok(()) => FolderError::default(),
                Err(_) => failed("Create", &dir, "mkpath failed"),
            };
        }
        if !Self::parent_exists(&dir) {
            return FolderError::make(FolderErrorCode::NotFound, format!("No folder for {dir}"));
        }
        match fs::create_dir(&dir) {
            Ok(()) => FolderError::default(),
            Err(_) => failed("Create", &dir, "mkdir failed"),
        }
    }

    fn remove(&self, path: &str) -> FolderError {
        let target = self.absolute(path);
        let link = fs::symlink_metadata(&target);
        let exists = fs::metadata(&target).is_ok();
        if !exists && link.is_err() {
            return FolderError::make(FolderErrorCode::NotFound, format!("No {target}"));
        }
        let is_link = link.as_ref().is_ok_and(|m| m.file_type().is_symlink());
        if fs::metadata(&target).is_ok_and(|m| m.is_dir()) && !is_link {
            return match fs::remove_dir_all(&target) {
                Ok(()) => FolderError::default(),
                Err(_) => failed("Delete", &target, "not everything deleted"),
            };
        }
        match fs::remove_file(&target) {
            Ok(()) => FolderError::default(),
            Err(e) => failed("Delete", &target, &e.to_string()),
        }
    }

    fn move_path(&self, from: &str, to: &str, overwrite: bool) -> FolderError {
        let source = self.absolute(from);
        let target = self.absolute(to);
        if !Path::new(&source).exists() {
            return FolderError::make(FolderErrorCode::NotFound, format!("No {source}"));
        }
        if !Self::parent_exists(&target) {
            return FolderError::make(FolderErrorCode::NotFound, format!("No folder for {target}"));
        }
        if Path::new(&target).exists() {
            if !overwrite {
                return FolderError::make(FolderErrorCode::Exists, format!("{target} exists"));
            }
            let error = self.remove(to);
            if error.is_error() {
                return error;
            }
        }
        match fs::rename(&source, &target) {
            Ok(()) => FolderError::default(),
            Err(_) => failed("Move", &source, &format!("rename to {target} failed")),
        }
    }

    fn streams(&self) -> bool {
        true
    }

    fn read_into(&self, path: &str, max_bytes: i64, sink: PieceSink<'_>) -> FolderError {
        let (mut file, name) = match self.open_to_read(path, max_bytes) {
            Ok(opened) => opened,
            Err(error) => return error,
        };
        read_pieces(&mut file, &name, max_bytes, sink)
    }

    fn write_from(&self, path: &str, source: PieceSource<'_>) -> FolderStatResult {
        let file = self.absolute(path);
        let refused = |error: FolderError| FolderStatResult { entry: None, error };
        if !Self::parent_exists(&file) {
            return refused(FolderError::make(
                FolderErrorCode::NotFound,
                format!("No folder for {file}"),
            ));
        }
        if Path::new(&file).is_dir() {
            return refused(failed("Write", &file, "a folder"));
        }
        // (The file is replaced only when all of it was written — or stays as it was.)
        let mut save = match SaveFile::open(&file) {
            Ok(save) => save,
            Err(e) => return refused(failed("Write", &file, &e.to_string())),
        };
        loop {
            match source() {
                None => {
                    // (Never committed: the temporary file goes, the file stays as it was.)
                    return refused(failed("Write", &file, "its body could not be read"));
                }
                Some(piece) if piece.is_empty() => break,
                Some(piece) => {
                    if let Err(e) = save.write_all(&piece) {
                        return refused(failed("Write", &file, &e.to_string()));
                    }
                }
            }
        }
        if let Err(e) = save.commit() {
            return refused(failed("Write", &file, &e.to_string()));
        }
        let mut after = self.stat(path);
        if !after.error.is_error() && after.entry.is_none() {
            after.error = failed("Write", &file, "gone right after it was written");
        }
        after
    }
}
