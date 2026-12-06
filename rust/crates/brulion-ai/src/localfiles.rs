//! `localfiles.h` / `localfiles.cpp`: the files of the models on the device ([`crate::local`]) in
//! the app's models folder: which models are there, downloading one, removing it. A download can
//! stop anywhere — no network, the app closed, [`LocalModelFiles::cancel`] — and goes on from
//! where it stopped: each file is written as `<name>.part`, asked for from its size on (an HTTP
//! range), checked against its SHA-256 when whole and only then given its name. So a file with a
//! model's name is a whole, checked file.
//!
//! Models may share a file ([`LocalModel`]: an adapted model and its maker's own — the identical
//! [`LocalFile`]), so a model is on the device when its download finished — `<id>.downloaded` says
//! so — and its files are there. A file another model on the device (or being downloaded) needs
//! stays when one of them is removed, and goes with the last.
//!
//! Older versions marked nothing: [`LocalModelFiles::adopt`] marks the models whole in such a
//! folder, once — it then writes `.adopted` there (making the folder), also when nothing was
//! adopted, and never looks again.
//!
//! # The host's part (R7)
//!
//! The network is the host's ([`FileTransport`]): it starts a GET and reports back on its main
//! thread what arrives — [`LocalModelFiles::on_data`] piece by piece, then
//! [`LocalModelFiles::on_finished`] — never inside the call. A download holds little in memory:
//! the host reads ahead at most [`READ_AHEAD_BYTES`] and lets the server wait while it is not
//! read (an app off the screen on Android), asks for the file as it is
//! (`Accept-Encoding: identity`), over HTTP/1.1, follows redirects to no less safe address and
//! gives up after [`STALL_MS`] without bytes. The checksum is computed in steps of
//! [`CHECK_STEP`] bytes: the host calls [`LocalModelFiles::step_check`] while
//! [`LocalModelFiles::check_pending`], from its event loop. What happens is told through
//! [`LocalModelFiles::take_events`].

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use brulion_host::Clock;
use sha2::{Digest, Sha256};

use crate::local::{LocalFile, LocalModel};

/// No bytes for this long: the download gives up (and can go on later).
pub const STALL_MS: u32 = 60 * 1000;
/// A file is checked in steps of this size, the event loop running in between.
pub const CHECK_STEP: usize = 8 * 1024 * 1024;
/// What a download holds in memory before it is written; beyond it the network waits.
pub const READ_AHEAD_BYTES: i64 = 4 * 1024 * 1024;

/// A request on its way ([`FileTransport::get`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TransferId(pub u64);

/// What the download needs of the network.
pub trait FileTransport {
    /// Starts a GET of `url`, from byte `range_from` on when it is more than 0 (`Range:
    /// bytes=N-`). The host reports with `on_data` and `on_finished` (of the same id).
    fn get(&self, url: &str, range_from: u64) -> TransferId;
    /// Stops a request: nothing more is reported of it.
    fn abort(&self, id: TransferId);
}

/// What [`LocalModelFiles`] tells ([`LocalModelFiles::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesEvent {
    /// `received()` or `checking()` changed (at most ten times a second while bytes arrive).
    Progress,
    /// The download of the model `id` ended: `ok`, or `error` says why not ("": it was
    /// cancelled).
    Finished { id: String, ok: bool, error: String },
    /// Which models are on the device changed (a download finished, files were removed).
    Changed,
}

fn megabytes(bytes: i64) -> String {
    format!("{} MB", (bytes + 1024 * 1024 - 1) / (1024 * 1024))
}

/// An I/O error as `QFile::errorString()` words it, without the system's number.
fn why(error: &std::io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or("").to_string()
}

fn size_of(path: &Path) -> i64 {
    std::fs::metadata(path).map_or(0, |m| m.len() as i64)
}

fn is_file_of_size(path: &Path, bytes: i64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() as i64 == bytes)
}

/// The free space of the disk under a folder (`QStorageInfo::bytesAvailable()`); none: not known.
pub type FreeSpace = Box<dyn Fn(&Path) -> Option<i64>>;

/// `ai::LocalModelFiles`.
pub struct LocalModelFiles {
    folder: String,
    spare_bytes: i64,
    transport: Rc<dyn FileTransport>,
    clock: Arc<dyn Clock + Send + Sync>,
    free_space: Option<FreeSpace>,
    /// The model being downloaded.
    id: String,
    model: LocalModel,
    /// Its file being downloaded or checked.
    file: LocalFile,
    part_path: PathBuf,
    part: Option<File>,
    transfer: Option<TransferId>,
    /// The size the part had when this request started.
    resumed_at: i64,
    /// The first bytes of the answer were seen.
    started: bool,
    cancelled: bool,
    checking: bool,
    hash: Option<Sha256>,
    check_file: Option<(File, i64)>,
    received: i64,
    total: i64,
    last_progress_ms: u64,
    events: VecDeque<FilesEvent>,
}

impl std::fmt::Debug for LocalModelFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalModelFiles")
            .field("folder", &self.folder)
            .field("downloading", &self.id)
            .finish_non_exhaustive()
    }
}

impl LocalModelFiles {
    pub fn new(
        folder: &str,
        transport: Rc<dyn FileTransport>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            folder: folder.into(),
            spare_bytes: 64 * 1024 * 1024,
            transport,
            clock,
            free_space: None,
            id: String::new(),
            model: LocalModel::default(),
            file: LocalFile::default(),
            part_path: PathBuf::new(),
            part: None,
            transfer: None,
            resumed_at: 0,
            started: false,
            cancelled: false,
            checking: false,
            hash: None,
            check_file: None,
            received: 0,
            total: 0,
            last_progress_ms: 0,
            events: VecDeque::new(),
        }
    }

    /// Where the free space of the disk is told from (without it the space is not checked).
    pub fn set_free_space(&mut self, free_space: Option<FreeSpace>) {
        self.free_space = free_space;
    }

    /// The free space a download leaves beyond its own bytes (64 MB; tests: more than any disk).
    pub fn set_spare_bytes(&mut self, bytes: i64) {
        self.spare_bytes = bytes;
    }

    /// What happened since the last call, in order.
    pub fn take_events(&mut self) -> Vec<FilesEvent> {
        self.events.drain(..).collect()
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Where a model's file is (or will be): in the folder by its name, a file of the user's own
    /// where it is ([`LocalFile::path`]).
    pub fn path_of(&self, file: &LocalFile) -> String {
        if file.path.is_empty() {
            format!("{}/{}", self.folder, file.name)
        } else {
            file.path.clone()
        }
    }

    fn marker_of(&self, model: &LocalModel) -> PathBuf {
        PathBuf::from(format!("{}/{}.downloaded", self.folder, model.id))
    }

    /// Every file of `model` is there, whole.
    fn whole(&self, model: &LocalModel) -> bool {
        let files = model.files();
        files
            .iter()
            .all(|file| is_file_of_size(Path::new(&self.path_of(file)), file.bytes))
            && !files.is_empty()
    }

    /// `model` was downloaded, and every file of it is there, whole and checked.
    pub fn has(&self, model: &LocalModel) -> bool {
        !model.id.is_empty() && self.marker_of(model).exists() && self.whole(model)
    }

    /// The first time for the folder (no `.adopted` in it): every model of `models` whose files
    /// are all there is marked downloaded — a folder of an older version, which marked nothing —,
    /// then `.adopted` is written (the folder made first). Afterwards nothing.
    pub fn adopt(&mut self, models: &[LocalModel]) {
        // Once: later the files of a model removed (kept for another one) or of one
        // half-downloaded (a shared file only) would look the same as an older version's.
        let adopted = PathBuf::from(format!("{}/.adopted", self.folder));
        if adopted.exists() || std::fs::create_dir_all(&self.folder).is_err() {
            return;
        }
        for model in models {
            if !model.id.is_empty() && self.whole(model) {
                let _ = File::create(self.marker_of(model));
            }
        }
        let _ = File::create(adopted);
    }

    /// The bytes of `model` on the device: its whole files and the part of one downloaded so far.
    pub fn bytes_here(&self, model: &LocalModel) -> i64 {
        let mut bytes = 0;
        for file in model.files() {
            let path = self.path_of(&file);
            if is_file_of_size(Path::new(&path), file.bytes) {
                bytes += file.bytes;
            } else {
                bytes += size_of(Path::new(&format!("{path}.part"))).min(file.bytes);
            }
        }
        bytes
    }

    fn whole_bytes(&self) -> i64 {
        self.model
            .files()
            .iter()
            .filter(|file| is_file_of_size(Path::new(&self.path_of(file)), file.bytes))
            .map(|file| file.bytes)
            .sum()
    }

    /// The id of the model being downloaded ("": none).
    pub fn downloading(&self) -> &str {
        &self.id
    }

    /// Its bytes here so far.
    pub fn received(&self) -> i64 {
        self.received
    }

    /// Its bytes in all.
    pub fn total(&self) -> i64 {
        self.total
    }

    /// The download is whole and being checked (a second or a few).
    pub fn checking(&self) -> bool {
        self.checking
    }

    /// Downloads what `model` lacks, file after file; [`FilesEvent::Finished`] says how it ended.
    /// Nothing while another download runs (one at a time). Its files all there already: only
    /// marked downloaded (no free space needed).
    pub fn download(&mut self, model: &LocalModel) {
        if !self.id.is_empty() {
            return;
        }
        self.model = model.clone();
        self.id = model.id.clone();
        self.cancelled = false;
        self.checking = false;
        self.total = model.bytes();
        self.received = self.bytes_here(model);
        self.last_progress_ms = self.clock.monotonic_ms();
        if std::fs::create_dir_all(&self.folder).is_err() {
            let error = format!("cannot make the folder {}", self.folder);
            self.end(false, error);
            return;
        }
        // Nothing missing (files another model shares, a part whole but not yet checked):
        // nothing is written, so no free space is needed — it is only marked downloaded.
        let missing = self.total - self.received;
        if missing > 0
            && let Some(free) = self
                .free_space
                .as_ref()
                .and_then(|f| f(Path::new(&self.folder)))
            && free < missing + self.spare_bytes
        {
            let error = format!(
                "not enough free space: {} needed, {} free",
                megabytes(missing + self.spare_bytes),
                megabytes(free)
            );
            self.end(false, error);
            return;
        }
        self.events.push_back(FilesEvent::Progress);
        self.next_file();
    }

    fn next_file(&mut self) {
        for file in self.model.files() {
            let path = self.path_of(&file);
            if is_file_of_size(Path::new(&path), file.bytes) {
                continue;
            }
            // Not this model's file: a leftover of another size — no other model's either (a
            // name in the folder is one file: models share only the identical LocalFile).
            if Path::new(&path).exists() {
                let _ = std::fs::remove_file(&path);
            }
            self.begin(&file);
            return;
        }
        self.end(true, String::new());
    }

    fn begin(&mut self, file: &LocalFile) {
        self.file = file.clone();
        self.part_path = PathBuf::from(format!("{}.part", self.path_of(file)));
        if size_of(&self.part_path) > file.bytes {
            let _ = std::fs::remove_file(&self.part_path);
        }
        self.resumed_at = size_of(&self.part_path);
        self.started = false;
        if self.resumed_at == file.bytes {
            self.check(); // it was whole already (the app closed before it was checked)
            return;
        }
        match OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.part_path)
        {
            Ok(part) => self.part = Some(part),
            Err(error) => {
                let message = format!("cannot write {}: {}", self.part_path.display(), why(&error));
                self.end(false, message);
                return;
            }
        }
        self.transfer = Some(self.transport.get(&file.url, self.resumed_at as u64));
    }

    /// The host's: `bytes` of the answer of `id` came, whose HTTP status is `status`.
    pub fn on_data(&mut self, id: TransferId, status: u16, bytes: &[u8]) {
        if self.transfer != Some(id) {
            return;
        }
        if status != 200 && status != 206 {
            return; // an error page: read by on_finished
        }
        if !self.started {
            self.started = true;
            // Asked for the rest, answered with the whole file (a server without ranges): from
            // the start.
            if status == 200
                && self.resumed_at > 0
                && let Some(part) = &self.part
            {
                let _ = part.set_len(0);
                self.resumed_at = 0;
            }
        }
        // Never more than the file's own size, whatever the server sends: a longer answer is not
        // the model's file (and would fill the storage before any checksum is looked at).
        let part_size = size_of(&self.part_path);
        let too_long = part_size + bytes.len() as i64 > self.file.bytes;
        let write = if too_long {
            Ok(())
        } else {
            self.part
                .as_mut()
                .map_or(Ok(()), |part| part.write_all(bytes))
        };
        if too_long || write.is_err() {
            let message = if too_long {
                format!(
                    "the server sent more than the file's {}: not the file {}",
                    megabytes(self.file.bytes),
                    self.file.name
                )
            } else {
                let error = write.err().map(|e| why(&e)).unwrap_or_default();
                format!("cannot write {}: {error}", self.part_path.display())
            };
            self.transport.abort(id);
            self.transfer = None;
            self.part = None;
            if too_long {
                let _ = std::fs::remove_file(&self.part_path);
            }
            self.end(false, message);
            return;
        }
        self.received = self.whole_bytes() + size_of(&self.part_path);
        let now = self.clock.monotonic_ms();
        if now.saturating_sub(self.last_progress_ms) >= 100 {
            self.last_progress_ms = now;
            self.events.push_back(FilesEvent::Progress);
        }
    }

    /// The host's: the request `id` ended with HTTP status `status` (0: none) — `error` the
    /// transport's message when it failed (no connection, a break, a stall).
    pub fn on_finished(&mut self, id: TransferId, status: u16, error: Option<&str>) {
        if self.transfer != Some(id) {
            return;
        }
        self.transfer = None;
        self.part = None;
        if self.cancelled {
            self.end(false, String::new());
            return;
        }
        if error.is_some() || status >= 400 {
            // What arrived stays: the next download goes on from there.
            let message = if status >= 400 {
                format!("the server answered with an error (HTTP {status})")
            } else {
                error.unwrap_or_default().to_string()
            };
            self.end(false, message);
            return;
        }
        if status != 200 && status != 206 {
            self.end(false, format!("the server answered with HTTP {status}"));
            return;
        }
        let size = size_of(&self.part_path);
        if size != self.file.bytes {
            if size > self.file.bytes {
                let _ = std::fs::remove_file(&self.part_path);
            }
            let message = format!(
                "the download ended early ({} of {})",
                megabytes(size),
                megabytes(self.file.bytes)
            );
            self.end(false, message);
            return;
        }
        self.check();
    }

    fn check(&mut self) {
        self.checking = true;
        self.received = self.whole_bytes() + self.file.bytes;
        self.events.push_back(FilesEvent::Progress);
        self.hash = Some(Sha256::new());
        match File::open(&self.part_path) {
            Ok(file) => {
                let size = size_of(&self.part_path);
                self.check_file = Some((file, size));
            }
            Err(error) => {
                let message = format!("cannot read {}: {}", self.part_path.display(), why(&error));
                self.end(false, message);
            }
        }
    }

    /// Is a checksum being computed: the host calls [`step_check`](Self::step_check) from its
    /// event loop.
    pub fn check_pending(&self) -> bool {
        self.hash.is_some() && self.check_file.is_some() && !self.id.is_empty()
    }

    /// The next step of the checksum ([`CHECK_STEP`] bytes); the last one names the file and goes
    /// on to the next.
    pub fn step_check(&mut self) {
        if self.id.is_empty() || !self.check_pending() {
            return; // cancelled meanwhile
        }
        let mut buffer = vec![0u8; CHECK_STEP];
        let mut read = 0;
        let mut at_end = false;
        if let Some((file, _)) = self.check_file.as_mut() {
            while read < CHECK_STEP {
                match file.read(&mut buffer[read..]) {
                    Ok(0) | Err(_) => {
                        at_end = true;
                        break;
                    }
                    Ok(n) => read += n,
                }
            }
        }
        if let Some(hash) = self.hash.as_mut() {
            hash.update(&buffer[..read]);
        }
        if !at_end && read > 0 {
            return; // the next step: the host calls again
        }
        self.check_file = None;
        let sum: String = self
            .hash
            .take()
            .map(|h| h.finalize().iter().map(|b| format!("{b:02x}")).collect())
            .unwrap_or_default();
        self.checking = false;
        if sum != self.file.sha256.to_lowercase() {
            let _ = std::fs::remove_file(&self.part_path);
            let message = format!(
                "the file {} arrived damaged (its checksum differs): download it again",
                self.file.name
            );
            self.end(false, message);
            return;
        }
        let target = self.path_of(&self.file);
        let _ = std::fs::remove_file(&target);
        if let Err(error) = std::fs::rename(&self.part_path, &target) {
            let message = format!("cannot name {target}: {}", why(&error));
            self.end(false, message);
            return;
        }
        self.next_file();
    }

    /// Stops the download; what it has stays for the next one. [`FilesEvent::Finished`] with an
    /// empty error.
    pub fn cancel(&mut self) {
        if self.id.is_empty() {
            return;
        }
        self.cancelled = true;
        if let Some(id) = self.transfer.take() {
            self.transport.abort(id);
        }
        self.hash = None;
        self.check_file = None;
        self.part = None;
        self.end(false, String::new());
    }

    fn end(&mut self, ok: bool, error: String) {
        let id = std::mem::take(&mut self.id);
        self.checking = false;
        self.hash = None;
        self.check_file = None;
        self.part = None;
        self.received = 0;
        self.total = 0;
        let (mut ok, mut error) = (ok, error);
        if ok {
            let marker = self.marker_of(&self.model);
            if let Err(e) = File::create(&marker) {
                ok = false;
                error = format!("cannot write {}: {}", marker.display(), why(&e));
            }
        }
        self.events.push_back(FilesEvent::Progress);
        if ok {
            self.events.push_back(FilesEvent::Changed);
        }
        self.events
            .push_back(FilesEvent::Finished { id, ok, error });
    }

    /// Deletes `model`'s files and partial downloads (its running download stops first) — but
    /// not a file another model of `models` needs too (the identical [`LocalFile`]), one on the
    /// device or being downloaded.
    pub fn remove(&mut self, model: &LocalModel, models: &[LocalModel]) -> bool {
        if self.id == model.id {
            self.cancel();
        }
        let marker = self.marker_of(model);
        let mut ok = !marker.exists() || std::fs::remove_file(&marker).is_ok();
        // What another model needs too stays (the same file, not just its name): one on the
        // device, or one being downloaded.
        let mut kept: Vec<LocalFile> = Vec::new();
        for other in models {
            let downloading = !self.id.is_empty() && self.id == other.id;
            if other.id == model.id || (!downloading && !self.has(other)) {
                continue;
            }
            kept.extend(other.files());
        }
        for file in model.files() {
            if kept.contains(&file) {
                continue;
            }
            let path = self.path_of(&file);
            for path in [path.clone(), format!("{path}.part")] {
                if Path::new(&path).exists() && std::fs::remove_file(&path).is_err() {
                    ok = false;
                }
            }
        }
        self.events.push_back(FilesEvent::Changed);
        ok
    }
}
