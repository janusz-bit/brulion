//! One backup as a ZIP archive, written and read streamed (`archive.h`, `archive.cpp`): a
//! notebook's attachments may be hundreds of megabytes and phones are small, so neither side ever
//! holds the whole archive in memory (restoring holds one file at a time).
//!
//! [`BackupWriter`] writes one backup: a [`Task`] the host steps on a thread of its pool or in
//! slices on its own thread. A file that changes while being read is read again, so the archive
//! never holds a torn entry. A failed or cancelled run leaves nothing behind; earlier backups are
//! never touched. [`ArchiveReader`] reads a backup entry by entry with strict checks
//! ([`ArchiveReader::read_entries`]): a backup may come from anywhere, so names and sizes are the
//! archive's claims until checked, and hostile input gives problems, never a panic.

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use brulion_util::paths;
use brulion_util::unicode::{is_letter, nfc, to_lower};
use flate2::Crc;

use crate::backup::{SourceFile, Sources, backup_manifest, is_notebook_data_file};
use crate::task::{Clock, Task};
use crate::zipread::{self, DirectoryError, PIECE_BYTES, RawEntry};
use crate::zipwriter::{ZipError, ZipOptions, ZipWriter};

pub use crate::zipread::{Extraction, Step};

const MAX_READ_ATTEMPTS: i32 = 3;
/// A file is read, checksummed and deflated this much at a time: the unit a slice may overrun by.
const READ_PIECE_BYTES: usize = 64 << 10;
/// More than any deflate stream can expand (about 1032:1), with room for headers.
const MAX_DEFLATE_RATIO: u64 = 1100;
/// `ArchiveReader::read` keeps an entry in memory.
const MAX_READ_ENTRY_BYTES: u64 = 1 << 30;

/// The extensions of files that are compressed already: stored, not deflated again.
const COMPRESSED_EXTENSIONS: [&str; 33] = [
    "png", "jpg", "jpeg", "gif", "webp", "heic", "avif", "zip", "gz", "bz2", "xz", "7z", "rar",
    "mp3", "m4a", "aac", "ogg", "opus", "mp4", "m4v", "mov", "webm", "mkv", "pdf", "docx", "xlsx",
    "pptx", "odt", "ods", "epub", "woff", "woff2", "3gp",
];

fn is_compressed_format(path: &str) -> bool {
    path.rfind('.').is_some_and(|dot| {
        let extension = to_lower(&path[dot + 1..]);
        COMPRESSED_EXTENSIONS.contains(&extension.as_str())
    })
}

fn is_control(c: char) -> bool {
    (c as u32) < 0x20 || c as u32 == 0x7f
}

/// A name for the log: a hostile entry's control characters never reach a log line.
fn printable(name: &str) -> String {
    let cut = brulion_qt::left(name, 300);
    cut.chars()
        .map(|c| if is_control(c) { '?' } else { c })
        .collect()
}

/// `info.lastModified().toMSecsSinceEpoch()`.
fn modified_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| jiff::Timestamp::try_from(t).ok())
        .map_or(0, |t| t.as_millisecond())
}

// ---- Writing ----------------------------------------------------------------------------------

/// Why a backup could not be written (the app turns these into its messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WriteError {
    #[default]
    None,
    Cancelled,
    /// The folder is gone: an unplugged drive, a removed folder.
    FolderMissing,
    /// It refuses the temporary file.
    FolderUnwritable,
    /// Writing failed under way: a full disk, a drive pulled out.
    WriteFailed,
    /// Above [`WriteOptions::max_bytes`].
    TooLarge,
    /// No file of the notebook could be read: such an archive is no backup.
    NothingArchived,
}

/// Called before each read of a file (its path, the offset), on the writing thread (tests).
pub type OnRead = Arc<dyn Fn(&str, i64) + Send + Sync>;

#[derive(Clone)]
pub struct WriteOptions {
    /// The backup's absolute path (`free_backup_path`).
    pub target_path: String,
    /// `Vault::id()`, for the manifest.
    pub notebook_id: String,
    /// Make a missing folder (the device's own; a chosen one is not made).
    pub create_folder: bool,
    /// Write the temporary file here and move it to `target_path` when finished ("": beside the
    /// target). The browser: outside the storage's mounts, which would save it again and again
    /// while it grows.
    pub work_folder: String,
    /// The archive may not grow above this; 0: no limit.
    pub max_bytes: i64,
    pub compression_level: i32,
    /// Tests: called before each read of a file.
    pub on_read: Option<OnRead>,
    /// The zone the entries' DOS times are written in (`None`: the system's).
    pub time_zone: Option<jiff::tz::TimeZone>,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            target_path: String::new(),
            notebook_id: String::new(),
            create_folder: false,
            work_folder: String::new(),
            max_bytes: 0,
            compression_level: 6,
            on_read: None,
            time_zone: None,
        }
    }
}

impl std::fmt::Debug for WriteOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WriteOptions")
            .field("target_path", &self.target_path)
            .field("notebook_id", &self.notebook_id)
            .field("max_bytes", &self.max_bytes)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WriteResult {
    pub error: WriteError,
    /// English, for the log.
    pub detail: String,
    /// The finished backup; "" unless `error` is `None`.
    pub path: String,
    pub bytes: i64,
    pub files: i32,
    /// Files left out: they could not be read, kept changing, or have names a backup may not
    /// hold.
    pub skipped: Vec<String>,
    /// Deleted or renamed after the run started, or the storage went.
    pub vanished: Vec<String>,
}

impl WriteResult {
    pub fn ok(&self) -> bool {
        self.error == WriteError::None
    }

    /// Nothing was left out. Only then the run stands for the notebook: its fingerprint is
    /// stored and older complete backups may go. Otherwise the archive is kept as an incomplete
    /// copy.
    pub fn complete(&self) -> bool {
        self.ok() && self.skipped.is_empty() && self.vanished.is_empty()
    }
}

/// `QSaveFile`: the archive is written to `<name>.XXXXXX` next to its place and put there when
/// it is whole; dropped before that, the temporary file goes.
#[derive(Debug)]
struct SaveFile {
    file: File,
    temp: PathBuf,
    target: PathBuf,
    committed: bool,
}

impl SaveFile {
    fn create(target: &str) -> Result<SaveFile, String> {
        const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let mut last = String::from("cannot create the temporary file");
        for _ in 0..16 {
            let temp = PathBuf::from(format!(
                "{target}.{}",
                brulion_util::strings::random_text(ALPHABET, 6)
            ));
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&temp)
            {
                Ok(file) => {
                    return Ok(SaveFile {
                        file,
                        temp,
                        target: PathBuf::from(target),
                        committed: false,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = e.to_string(),
                Err(e) => return Err(e.to_string()),
            }
        }
        Err(last)
    }

    /// The temporary file cut to `size` and put in place of the target.
    fn commit(&mut self, size: u64) -> Result<(), String> {
        self.file.set_len(size).map_err(|e| e.to_string())?;
        self.file.flush().map_err(|e| e.to_string())?;
        self.file.sync_all().map_err(|e| e.to_string())?;
        std::fs::rename(&self.temp, &self.target).map_err(|e| e.to_string())?;
        self.committed = true;
        Ok(())
    }
}

impl Write for SaveFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.file.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Seek for SaveFile {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(pos)
    }
}

impl Drop for SaveFile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.temp);
        }
    }
}

/// The file being added: read in pieces, a few at a time per step, so that one slice (the
/// browser's) never takes more than a moment whatever the file's size.
#[derive(Debug)]
struct Current {
    source: usize,
    file: File,
    size: i64,
    mtime: i64,
    /// Bytes read and written.
    offset: i64,
    /// Of the file's bytes in the progress.
    counted: i64,
    attempt: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pumped {
    More,
    Done,
    Retry,
    Skip,
    Fatal,
}

/// A handle that stops a [`BackupWriter`] from any thread (it only sets a flag).
#[derive(Debug, Clone)]
pub struct Canceller(Arc<AtomicBool>);

impl Canceller {
    pub(crate) fn from_flag(flag: Arc<AtomicBool>) -> Canceller {
        Canceller(flag)
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Writes one backup (see the module's comment). A [`Task`]: the host steps it.
#[derive(Debug)]
pub struct BackupWriter {
    sources: Sources,
    options: WriteOptions,
    cancel: Arc<AtomicBool>,
    done_bytes: Arc<AtomicI64>,
    finished: Arc<AtomicBool>,
    result: WriteResult,
    zip: Option<ZipWriter<SaveFile>>,
    work_path: String,
    started: bool,
    /// The settings folder's files (`is_notebook_data_file`) not counted.
    archived_notebook_files: i32,
    next_file: usize,
    next_folder: usize,
    current: Option<Current>,
    piece: Vec<u8>,
}

impl BackupWriter {
    /// A run that will write `sources` as `options` say.
    pub fn new(sources: Sources, options: WriteOptions) -> Self {
        Self {
            sources,
            options,
            cancel: Arc::new(AtomicBool::new(false)),
            done_bytes: Arc::new(AtomicI64::new(0)),
            finished: Arc::new(AtomicBool::new(false)),
            result: WriteResult::default(),
            zip: None,
            work_path: String::new(),
            started: false,
            archived_notebook_files: 0,
            next_file: 0,
            next_folder: 0,
            current: None,
            piece: Vec::new(),
        }
    }

    /// Stops the run: it ends with `WriteError::Cancelled` at its next step.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// A handle to cancel from another thread (the writer may be on a pool's thread).
    pub fn canceller(&self) -> Canceller {
        Canceller(self.cancel.clone())
    }

    /// 0 … 1 of the bytes to read.
    pub fn progress(&self) -> f64 {
        let total = self.sources.total_bytes;
        if total <= 0 {
            return if self.finished.load(Ordering::SeqCst) {
                1.0
            } else {
                0.0
            };
        }
        (self.done_bytes.load(Ordering::SeqCst) as f64 / total as f64).min(1.0)
    }

    /// A handle to read the progress from another thread.
    pub fn progress_handle(&self) -> ProgressHandle {
        ProgressHandle {
            done: self.done_bytes.clone(),
            total: self.sources.total_bytes,
            finished: self.finished.clone(),
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::SeqCst)
    }

    pub fn result(&self) -> &WriteResult {
        &self.result
    }

    pub fn into_result(self) -> WriteResult {
        self.result
    }

    fn open(&mut self) {
        let target_path = self.options.target_path.clone();
        let target = Path::new(&target_path);
        let folder = target
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = if folder.is_empty() {
            ".".to_owned()
        } else {
            folder
        };
        if !Path::new(&folder).is_dir() {
            if !self.options.create_folder {
                self.fail(WriteError::FolderMissing, &format!("no folder {folder}"));
                return;
            }
            if std::fs::create_dir_all(&folder).is_err() {
                self.fail(
                    WriteError::FolderUnwritable,
                    &format!("cannot create {folder}"),
                );
                return;
            }
        }
        let file_name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if self.options.work_folder.is_empty() {
            self.work_path = self.options.target_path.clone();
        } else {
            let _ = std::fs::create_dir_all(&self.options.work_folder);
            self.work_path = format!(
                "{}/{file_name}",
                self.options.work_folder.trim_end_matches('/')
            );
        }
        match SaveFile::create(&self.work_path) {
            Ok(file) => {
                let options = ZipOptions {
                    max_bytes: self.options.max_bytes,
                    time_zone: self
                        .options
                        .time_zone
                        .clone()
                        .unwrap_or_else(jiff::tz::TimeZone::system),
                    ..ZipOptions::default()
                };
                self.zip = Some(ZipWriter::new(file, options));
                self.piece = vec![0u8; READ_PIECE_BYTES];
            }
            Err(error) => self.fail(WriteError::FolderUnwritable, &error),
        }
    }

    fn zip(&mut self) -> &mut ZipWriter<SaveFile> {
        self.zip
            .as_mut()
            .expect("the archive writer exists while a run is on")
    }

    /// The writer failed: the run fails with the reason it knows.
    fn fail_for_writer(&mut self) {
        let error = self.zip.as_ref().map_or(ZipError::None, ZipWriter::error);
        match error {
            ZipError::TooLarge => {
                let limit = self.options.max_bytes;
                self.fail(
                    WriteError::TooLarge,
                    &format!("above the limit of {limit} bytes"),
                );
            }
            ZipError::Compression => {
                self.fail(WriteError::WriteFailed, "the compression failed");
            }
            ZipError::Misuse => {
                self.fail(WriteError::WriteFailed, "the archive writer was misused");
            }
            _ => self.fail(WriteError::WriteFailed, "the archive could not be written"),
        }
    }

    fn fail(&mut self, error: WriteError, detail: &str) {
        // (Only the first reason counts; the temporary file is removed with the SaveFile.)
        if self.result.error == WriteError::None {
            self.result.error = error;
            self.result.detail = detail.to_owned();
        }
        self.zip = None;
    }

    fn add_folder(&mut self, folder: &str) {
        if check_folder_path(folder) != EntryPath::Ok {
            self.result.skipped.push(folder.to_owned());
            return;
        }
        if !self.zip().add_folder(folder.as_bytes(), 0) {
            self.fail_for_writer();
        }
    }

    /// Start the source `index` (its attempt `attempt`): `self.current`, or nothing when it is
    /// left out.
    fn start_file(&mut self, index: usize, attempt: i32) {
        let source: SourceFile = self.sources.files[index].clone();
        // A link is no file of the notebook (the vault lists none): one put in a file's place
        // since the files were listed — by a sync, by another program — would have the backup
        // read what it points at, a file anywhere on the device. Asked before the file is
        // opened and after.
        let is_link =
            |path: &str| std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
        if is_link(&source.absolute_path) {
            self.result.skipped.push(source.path);
            return;
        }
        let Ok(info) = std::fs::metadata(&source.absolute_path) else {
            self.result.vanished.push(source.path);
            return;
        };
        let file = File::open(&source.absolute_path);
        let Ok(file) = file else {
            self.result.skipped.push(source.path);
            return;
        };
        if is_link(&source.absolute_path) {
            self.result.skipped.push(source.path);
            return;
        }
        let size = i64::try_from(info.len()).unwrap_or(i64::MAX);
        let mtime = modified_ms(&info);
        let level = if is_compressed_format(&source.path) {
            0
        } else {
            self.options.compression_level
        };
        if !self
            .zip()
            .begin_file(source.path.as_bytes(), mtime, size, level)
        {
            self.fail_for_writer();
            return;
        }
        self.current = Some(Current {
            source: index,
            file,
            size,
            mtime,
            offset: 0,
            counted: 0,
            attempt,
        });
    }

    fn pump(&mut self, clock: &Clock, budget_ms: u32) -> Pumped {
        let Some(mut c) = self.current.take() else {
            return Pumped::Skip;
        };
        let path = self.sources.files[c.source].path.clone();
        let absolute = self.sources.files[c.source].absolute_path.clone();
        let result = loop {
            if c.offset > c.size {
                break None;
            }
            if self.cancel.load(Ordering::SeqCst) {
                self.fail(WriteError::Cancelled, "");
                return Pumped::Fatal;
            }
            if let Some(hook) = &self.options.on_read {
                hook(&path, c.offset);
            }
            if c.offset >= c.size {
                break None;
            }
            let want = usize::try_from((c.size - c.offset).min(self.piece.len() as i64))
                .unwrap_or(self.piece.len());
            let got = match c.file.read(&mut self.piece[..want]) {
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break Some(Pumped::Skip),
            };
            if got == 0 {
                // Shorter than when it was opened.
                break Some(Pumped::Retry);
            }
            c.counted += got as i64;
            self.done_bytes.fetch_add(got as i64, Ordering::SeqCst);
            let ok = {
                let zip = self.zip.as_mut().expect("the archive writer exists");
                zip.write(&self.piece[..got])
            };
            if !ok {
                self.fail_for_writer();
                return Pumped::Fatal;
            }
            c.offset += got as i64;
            if clock.over(budget_ms) && c.offset < c.size {
                self.current = Some(c);
                return Pumped::More;
            }
        };
        if let Some(how) = result {
            self.current = Some(c);
            return how;
        }
        // The end: the entry is committed only if the file still is what was read. (Anything
        // else costs this entry alone: the writer starts the next one where this began.)
        let mut extra = [0u8; 1];
        let more = c.file.read(&mut extra).unwrap_or(1);
        let changed = match std::fs::metadata(&absolute) {
            Ok(now) => {
                more != 0
                    || i64::try_from(now.len()).ok() != Some(c.size)
                    || modified_ms(&now) != c.mtime
            }
            Err(_) => true,
        };
        if changed {
            self.current = Some(c);
            return Pumped::Retry;
        }
        if !self.zip().end_file() {
            self.current = Some(c);
            self.fail_for_writer();
            return Pumped::Fatal;
        }
        self.current = Some(c);
        Pumped::Done
    }

    fn finish_file(&mut self, how: Pumped) {
        let Some(c) = self.current.take() else {
            return;
        };
        let path = self.sources.files[c.source].path.clone();
        match how {
            Pumped::Done => {
                self.result.files += 1;
                if !is_notebook_data_file(&path) {
                    self.archived_notebook_files += 1;
                }
            }
            Pumped::Retry => {
                if let Some(zip) = self.zip.as_mut() {
                    zip.abandon_file();
                }
                self.done_bytes.fetch_sub(c.counted, Ordering::SeqCst);
                if c.attempt + 1 < MAX_READ_ATTEMPTS {
                    self.start_file(c.source, c.attempt + 1);
                } else {
                    // It keeps changing; the next run takes it.
                    self.result.skipped.push(path);
                }
            }
            Pumped::Skip => {
                if let Some(zip) = self.zip.as_mut() {
                    zip.abandon_file();
                }
                self.done_bytes.fetch_sub(c.counted, Ordering::SeqCst);
                self.result.skipped.push(path);
            }
            Pumped::More | Pumped::Fatal => {}
        }
    }

    fn finish_archive(&mut self) {
        if self.archived_notebook_files == 0 {
            // The storage went, or nothing could be read: this is no copy of the notebook.
            let count = self.sources.notebook_file_count();
            self.fail(
                WriteError::NothingArchived,
                &format!("none of {count} files could be read"),
            );
            return;
        }
        // The manifest, the ZIP's comment: everything is known only now, whether anything was
        // left out too.
        let manifest = backup_manifest(
            &self.options.notebook_id,
            self.result.skipped.is_empty() && self.result.vanished.is_empty(),
            self.result.files,
        );
        if !self.zip().finish(&manifest) {
            self.fail_for_writer();
            return;
        }
        // Cut after the manifest: an entry given up may have reached further than the archive's
        // end.
        let size = self.zip().offset();
        let Some(zip) = self.zip.take() else {
            return;
        };
        let mut file = zip.into_inner();
        if let Err(error) = file.commit(u64::try_from(size).unwrap_or(0)) {
            self.fail(WriteError::WriteFailed, &error);
            return;
        }
        drop(file);
        if self.work_path != self.options.target_path {
            let target = self.options.target_path.clone();
            // (`QFile::rename` does not replace.)
            if Path::new(&target).exists() || std::fs::rename(&self.work_path, &target).is_err() {
                let _ = std::fs::remove_file(&self.work_path);
                self.fail(
                    WriteError::WriteFailed,
                    &format!("cannot move the archive to {target}"),
                );
                return;
            }
        }
        self.result.path = self.options.target_path.clone();
        self.result.bytes = size;
    }
}

/// Reads a run's progress from another thread.
#[derive(Debug, Clone)]
pub struct ProgressHandle {
    done: Arc<AtomicI64>,
    total: i64,
    finished: Arc<AtomicBool>,
}

impl ProgressHandle {
    /// 0 … 1 of the bytes to read.
    pub fn progress(&self) -> f64 {
        if self.total <= 0 {
            return if self.finished.load(Ordering::SeqCst) {
                1.0
            } else {
                0.0
            };
        }
        (self.done.load(Ordering::SeqCst) as f64 / self.total as f64).min(1.0)
    }
}

impl Task for BackupWriter {
    fn step(&mut self, budget_ms: u32) -> bool {
        if self.finished.load(Ordering::SeqCst) {
            return true;
        }
        if !self.started {
            self.started = true;
            if self.cancel.load(Ordering::SeqCst) {
                self.fail(WriteError::Cancelled, "");
            } else {
                self.open();
            }
        }
        let clock = Clock::start();
        while self.result.ok() {
            if self.cancel.load(Ordering::SeqCst) {
                self.fail(WriteError::Cancelled, "");
                break;
            }
            if self.current.is_some() {
                let how = self.pump(&clock, budget_ms);
                if how == Pumped::More {
                    return false;
                }
                self.finish_file(how);
            } else if self.next_file < self.sources.files.len() {
                let index = self.next_file;
                self.next_file += 1;
                let source = &self.sources.files[index];
                if check_entry_path(&source.path) != EntryPath::Ok {
                    let (path, size) = (source.path.clone(), source.size);
                    self.result.skipped.push(path);
                    self.done_bytes.fetch_add(size, Ordering::SeqCst);
                } else {
                    self.start_file(index, 0);
                }
            } else if self.next_folder < self.sources.empty_folders.len() {
                let folder = self.sources.empty_folders[self.next_folder].clone();
                self.next_folder += 1;
                self.add_folder(&folder);
            } else {
                self.finish_archive();
                break;
            }
            if clock.over(budget_ms) && self.result.ok() {
                return false;
            }
        }
        self.finished.store(true, Ordering::SeqCst);
        true
    }
}

// ---- Reading ----------------------------------------------------------------------------------

/// What a backup's entry name may be. Strict: a backup may come from anywhere, and Brulion's own
/// never holds anything else (the writer leaves such files out and says so).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryPath {
    Ok,
    /// Absolute, "..", a backslash, a drive letter, control characters, not NFC, …
    Unsafe,
    /// .trash, .git, temporary files, … Of the settings folder only the notebook's own files
    /// are allowed ([`is_notebook_data_file`]: .brulion/config.json, .brulion/dictionary.txt and
    /// the comments, `.brulion/comments/<name>.md`).
    Ignored,
}

/// What a file's entry may be named.
pub fn check_entry_path(path: &str) -> EntryPath {
    check_path(path, false)
}

/// What a folder's entry may be named (without its "/"): as a file's, but nothing of the settings
/// folder — its allowed names are files, and a folder in the place of one would take the
/// notebook's settings, dictionary or a comment away.
pub fn check_folder_path(path: &str) -> EntryPath {
    check_path(path, true)
}

fn check_path(path: &str, folder: bool) -> EntryPath {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\u{FFFD}')
    {
        return EntryPath::Unsafe;
    }
    let mut chars = path.chars();
    if let (Some(first), Some(second)) = (chars.next(), chars.next())
        && second == ':'
        && first.len_utf16() == 1
        && is_letter(first)
    {
        return EntryPath::Unsafe;
    }
    if path.chars().any(is_control) || nfc(path) != path {
        return EntryPath::Unsafe;
    }
    // No segment empty or only dots and spaces (Windows drops trailing ones: "..  " is "..").
    if path
        .split('/')
        .any(|segment| segment.chars().all(|c| c == '.' || c == ' '))
    {
        return EntryPath::Unsafe;
    }
    if paths::is_ignored(path) && (folder || !is_notebook_data_file(path)) {
        return EntryPath::Ignored;
    }
    EntryPath::Ok
}

/// Why a file is not accepted as a backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArchiveProblem {
    #[default]
    None,
    /// The file cannot be read.
    Unreadable,
    /// No ZIP archive, or a damaged one.
    NotAZip,
    /// Begins like a ZIP archive but has no usable end: cut short (an interrupted copy or
    /// download).
    Truncated,
    /// A ZIP archive that Brulion did not write: no manifest
    /// ([`crate::RestoreCheckOptions::require_manifest`]).
    NotABackup,
    /// An entry escapes the notebook ([`check_entry_path`]).
    UnsafePath,
    /// An entry the notebook's folder may not hold.
    IgnoredPath,
    /// Two entries of one path, or a file used as a folder.
    Duplicate,
    /// Encrypted, or an unknown compression method.
    Unsupported,
    /// Above [`ArchiveLimits`], or sizes no compression can give (a ZIP bomb).
    TooLarge,
    /// An entry's bytes do not match its checksum.
    Damaged,
    /// No file of a notebook in it: restoring it would only empty the notebook.
    NoFiles,
    /// Names one case-insensitive storage cannot hold apart ("Plan.md", "plan.md").
    CaseCollision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveLimits {
    pub max_entries: i64,
    pub max_entry_bytes: i64,
    pub max_total_bytes: i64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: 1_000_000,
            max_entry_bytes: 64 << 30,
            max_total_bytes: 256 << 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArchiveEntry {
    /// Without the trailing "/" of a folder.
    pub path: String,
    /// In the archive (the C++'s -1 of an entry that is none is not representable).
    pub index: usize,
    pub folder: bool,
    pub size: i64,
    pub compressed_size: i64,
    pub crc32: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArchiveInfo {
    pub problem: ArchiveProblem,
    /// English, for the log (an entry's name with its control characters replaced).
    pub detail: String,
    pub entries: Vec<ArchiveEntry>,
    pub total_bytes: i64,
}

impl ArchiveInfo {
    pub fn ok(&self) -> bool {
        self.problem == ArchiveProblem::None
    }
}

fn refuse(problem: ArchiveProblem, detail: impl Into<String>) -> ArchiveInfo {
    ArchiveInfo {
        problem,
        detail: detail.into(),
        ..ArchiveInfo::default()
    }
}

/// A backup read entry by entry. Used by one thread at a time. Malformed or hostile input gives
/// problems, never a panic: names and sizes are the archive's claims until checked.
#[derive(Debug)]
pub struct ArchiveReader {
    path: String,
    raw: Vec<RawEntry>,
    open: bool,
}

impl ArchiveReader {
    pub fn new(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            raw: Vec::new(),
            open: false,
        }
    }

    /// The entries, every one checked (central directory only: no entry's bytes are read).
    pub fn read_entries(&mut self, limits: &ArchiveLimits) -> ArchiveInfo {
        self.open = false;
        let mut file = match File::open(&self.path) {
            Ok(f) => f,
            Err(e) => return refuse(ArchiveProblem::Unreadable, e.to_string()),
        };
        let size = file.metadata().map_or(0, |m| m.len());
        let directory = if size == 0 {
            Err(DirectoryError::Corrupted)
        } else {
            zipread::read_directory(&mut file, size)
        };
        let raw = match directory {
            Ok(raw) => raw,
            Err(_) => {
                // A ZIP starts with the first entry's header; its end — the directory — is what
                // an interrupted copy or download misses.
                let mut start = [0u8; 4];
                let head = size >= 4
                    && file.seek(SeekFrom::Start(0)).is_ok()
                    && file.read_exact(&mut start).is_ok();
                if head && (&start == b"PK\x03\x04" || &start == b"PK\x05\x06") {
                    return refuse(
                        ArchiveProblem::Truncated,
                        "a ZIP archive without its end: cut short or damaged",
                    );
                }
                return refuse(ArchiveProblem::NotAZip, "no ZIP archive");
            }
        };
        self.raw = raw;
        self.open = true;
        let count = self.raw.len() as i64;
        if count > limits.max_entries {
            return refuse(ArchiveProblem::TooLarge, format!("{count} entries"));
        }
        let mut out = ArchiveInfo {
            entries: Vec::with_capacity(self.raw.len()),
            ..ArchiveInfo::default()
        };
        let mut files: HashSet<String> = HashSet::new();
        let mut folders: HashSet<String> = HashSet::new();
        for (i, raw) in self.raw.iter().enumerate() {
            let Ok(raw_name) = String::from_utf8(raw.name.clone()) else {
                return refuse(ArchiveProblem::UnsafePath, "a name that is no UTF-8");
            };
            // (Qt's decoder drops a byte order mark at the start.)
            let raw_name = raw_name
                .strip_prefix('\u{feff}')
                .map_or(raw_name.clone(), str::to_owned);
            let folder = raw_name.ends_with('/');
            let path = if folder {
                raw_name[..raw_name.len() - 1].to_owned()
            } else {
                raw_name.clone()
            };
            let checked = if folder {
                check_folder_path(&path)
            } else {
                check_entry_path(&path)
            };
            match checked {
                EntryPath::Ok => {}
                EntryPath::Unsafe => {
                    return refuse(
                        ArchiveProblem::UnsafePath,
                        format!("unsafe entry “{}”", printable(&raw_name)),
                    );
                }
                EntryPath::Ignored => {
                    return refuse(
                        ArchiveProblem::IgnoredPath,
                        format!("ignored entry “{}”", printable(&raw_name)),
                    );
                }
            }
            if raw.encrypted() || !raw.supported() {
                return refuse(
                    ArchiveProblem::Unsupported,
                    format!("entry “{}”", printable(&path)),
                );
            }
            let (size, compressed) = (raw.size, raw.compressed_size);
            match i64::try_from(size) {
                Ok(s) if s <= limits.max_entry_bytes => {}
                _ => {
                    return refuse(
                        ArchiveProblem::TooLarge,
                        format!("entry “{}”", printable(&path)),
                    );
                }
            }
            let impossible = if raw.method == 0 {
                size != compressed
            } else {
                size > compressed
                    .saturating_add(1)
                    .saturating_mul(MAX_DEFLATE_RATIO)
            };
            if impossible {
                return refuse(
                    ArchiveProblem::TooLarge,
                    format!("impossible sizes of “{}”", printable(&path)),
                );
            }
            out.total_bytes += size as i64;
            if out.total_bytes > limits.max_total_bytes {
                return refuse(
                    ArchiveProblem::TooLarge,
                    format!("{} bytes in all", out.total_bytes),
                );
            }
            if folder && size != 0 {
                return refuse(
                    ArchiveProblem::NotAZip,
                    format!("a folder with content: “{}”", printable(&path)),
                );
            }
            let seen = if folder { &mut folders } else { &mut files };
            if !seen.insert(path.clone()) {
                return refuse(
                    ArchiveProblem::Duplicate,
                    format!("“{}” twice", printable(&path)),
                );
            }
            out.entries.push(ArchiveEntry {
                path,
                index: i,
                folder,
                size: size as i64,
                compressed_size: compressed as i64,
                crc32: raw.crc32,
            });
        }
        // A file used as a folder ("a" and "a/b") could not be written back whole.
        for entry in &out.entries {
            for (slash, _) in entry.path.match_indices('/') {
                if slash > 0 && files.contains(&entry.path[..slash]) {
                    return refuse(
                        ArchiveProblem::Duplicate,
                        format!("“{}” is a file and a folder", printable(&entry.path)),
                    );
                }
            }
            if entry.folder && files.contains(&entry.path) {
                return refuse(
                    ArchiveProblem::Duplicate,
                    format!("“{}” is a file and a folder", printable(&entry.path)),
                );
            }
        }
        out
    }

    /// Inflate the entry and compare its checksum, keeping nothing.
    pub fn verify(&self, entry: &ArchiveEntry, cancel: Option<&AtomicBool>) -> bool {
        if !self.open || entry.folder {
            return self.open;
        }
        let Some(mut extraction) = self.begin_extract(entry) else {
            return false;
        };
        loop {
            match extraction.step(None, u32::MAX, cancel) {
                Step::More => {}
                Step::Done => return true,
                Step::Failed => return false,
            }
        }
    }

    /// The entry's bytes; nothing when it is damaged or larger than it claimed. Holds the whole
    /// entry (up to 1 GiB): for notes and small files; larger ones go through
    /// [`Self::extract_to`].
    pub fn read(&self, entry: &ArchiveEntry) -> Option<Vec<u8>> {
        if !self.open || entry.folder {
            return None;
        }
        if entry.size == 0 {
            return Some(Vec::new()); // an empty file
        }
        if u64::try_from(entry.size).ok()? > MAX_READ_ENTRY_BYTES {
            return None;
        }
        let mut bytes: Vec<u8> = Vec::new();
        bytes
            .try_reserve_exact(usize::try_from(entry.size).ok()?)
            .ok()?;
        self.extract_to(entry, &mut bytes, None).then_some(bytes)
    }

    /// Inflate the entry into `out` as it comes, at most 64 KiB at a time whatever its size, its
    /// checksum compared: false when it is damaged, larger than it claimed, `out` refuses a
    /// write or `cancel` is set (`out` then holds a part: the caller drops it).
    pub fn extract_to(
        &self,
        entry: &ArchiveEntry,
        out: &mut dyn Write,
        cancel: Option<&AtomicBool>,
    ) -> bool {
        if !self.open || entry.folder {
            return false;
        }
        let Some(mut extraction) = self.begin_extract(entry) else {
            return false;
        };
        loop {
            match extraction.step(Some(&mut *out), u32::MAX, cancel) {
                Step::More => {}
                Step::Done => return true,
                Step::Failed => return false,
            }
        }
    }

    /// [`Self::extract_to`] in steps ([`Self::verify`]: `step` with no device). `None` for a
    /// folder or an archive that is not open.
    pub fn begin_extract(&self, entry: &ArchiveEntry) -> Option<Extraction> {
        if !self.open || entry.folder {
            return None;
        }
        let raw = self.raw.get(entry.index)?;
        let file = File::open(&self.path).ok()?;
        Some(Extraction::new(raw, file))
    }
}

/// CRC-32 (as ZIP records it) of a file on disk; nothing when it cannot be read or `cancel` is
/// set.
pub fn file_crc32(absolute_path: &str, cancel: Option<&AtomicBool>) -> Option<u32> {
    let mut file = File::open(absolute_path).ok()?;
    let mut buffer = vec![0u8; PIECE_BYTES];
    let mut crc = Crc::new();
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return None;
        }
        match file.read(&mut buffer) {
            Ok(0) => return Some(crc.sum()),
            Ok(n) => crc.update(&buffer[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}
