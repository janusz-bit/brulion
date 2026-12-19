//! [`Vault::write_text_if_unchanged_async`]: an editor's save with its work on the host's writer
//! (`vaultwrite.cpp`, Zed's save). The vault's thread takes the text and what it knows of the file
//! ([`WriteJob`]), the writer reads, compares, snapshots, writes, stats and hashes
//! ([`WriteJob::run`], no vault state), and the vault's thread merges the result. Every other
//! vault call waits for the writes in flight first, so nothing ever sees a write half-way or lands
//! before or after it.

use std::sync::{Arc, Condvar, Mutex, PoisonError};

use brulion_util::paths;

use crate::contentcache::ContentCache;
use crate::fs::VaultFs;
use crate::history::History;
use crate::scan::ScanScope;
use crate::types::{
    ChangeSource, ChangeType, FileStat, VaultChange, VaultPath, change_source_name,
};
use crate::util::{self, ContentRead, StampedSave, UTF8_BOM};
use crate::vault::{
    BeforeRenameHook, MAX_READ_BYTES, OwnText, Vault, VaultEvent, WriteExecutor, WriteOutcome,
    WriteWaker, same_stat, stat_of, tr,
};

/// Runs on the writing thread after an async write wrote (the file's text as read_text() gives it).
pub type AfterWrite = Box<dyn FnOnce(&str) + Send>;

/// A compare-and-swap write whose work runs away from the vault's thread.
pub struct AsyncTextWrite {
    pub path: VaultPath,
    /// Shared: [`Vault::holds_text`] recognises this very text afterwards.
    pub content: Arc<str>,
    pub expected: String,
    pub source: ChangeSource,
    /// On the writing thread after `content` was written (only then): the file's text as
    /// read_text() gives it. It must touch only what it captures.
    pub after_write: Option<AfterWrite>,
}

impl std::fmt::Debug for AsyncTextWrite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AsyncTextWrite")
            .field("path", &self.path)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl AsyncTextWrite {
    pub fn new(path: &str, content: impl Into<Arc<str>>, expected: &str) -> Self {
        Self {
            path: path.to_string(),
            content: content.into(),
            expected: expected.to_string(),
            source: ChangeSource::User,
            after_write: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobResult {
    Written,
    /// The file holds the new bytes already.
    Unchanged,
    /// Other text than `expected`: nothing written.
    Changed,
    /// Not the plain case: write_text_if_unchanged() on the vault's thread decides.
    Fallback,
    Failed,
}

/// What run() found and did.
#[derive(Debug)]
pub(crate) struct JobOutput {
    pub result: JobResult,
    /// What was written (a BOM kept).
    pub data: Vec<u8>,
    /// `data` decoded, as after_write got it.
    pub written_text: Option<Arc<str>>,
    pub data_hash: String,
    /// Changed: the hash of what the file holds.
    pub read_hash: String,
    pub written: Option<FileStat>,
    pub save: StampedSave,
    pub error: String,
    pub history_error: String,
}

#[derive(Default)]
struct JobState {
    finished: bool,
    output: Option<JobOutput>,
    after_write: Option<AfterWrite>,
}

/// One write_text_if_unchanged_async(): what the vault's thread knew at the start, the work on
/// the writer and its result.
pub(crate) struct WriteJob {
    pub ticket: u64,
    pub generation: u64,
    pub path: VaultPath,
    pub dir: VaultPath,
    pub absolute: String,
    /// The folders above it (a symlinked one: Fallback).
    pub ancestors_absolute: Vec<String>,
    pub content: Arc<str>,
    pub expected: String,
    pub source: ChangeSource,
    pub history_reason: String,
    /// The snapshot's time (the vault's clock, on its thread).
    pub at_ms: i64,
    pub history: Option<Arc<History>>,
    pub fs: Arc<dyn VaultFs>,
    /// The file's stat as the vault knows it.
    pub known: FileStat,
    /// "" when unknown.
    pub known_hash: String,
    /// A watcher batch for `dir` (not an own echo) was queued.
    pub pending_before: bool,
    pub probe_clock: bool,
    pub before_rename: Option<BeforeRenameHook>,
    state: Mutex<JobState>,
    finished: Condvar,
}

impl WriteJob {
    /// The work, on the writer: no vault state, only these fields.
    pub fn run(&self) {
        let after_write = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .after_write
            .take();
        let output = self.work(after_write);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.output = Some(output);
        state.finished = true;
        self.finished.notify_all();
    }

    fn work(&self, after_write: Option<AfterWrite>) -> JobOutput {
        let fs = self.fs.as_ref();
        let mut out = JobOutput {
            result: JobResult::Fallback,
            data: Vec::new(),
            written_text: None,
            data_hash: String::new(),
            read_hash: String::new(),
            written: None,
            save: StampedSave::default(),
            error: String::new(),
            history_error: String::new(),
        };
        for folder in &self.ancestors_absolute {
            if fs.metadata(folder).is_some_and(|m| m.is_symlink) {
                return out;
            }
        }
        let mut mark = util::mark_before_read(fs, &self.absolute);
        let meta = fs.metadata(&self.absolute);
        let plain = !mark.absent
            && meta.as_ref().is_some_and(|m| {
                !m.is_symlink && m.is_file() && same_stat(&stat_of(m, &self.path), &self.known)
            });
        if !plain {
            return out;
        }
        let ContentRead::Ok(bytes) = util::read_content(fs, &self.absolute, MAX_READ_BYTES as u64)
        else {
            return out;
        };
        mark.bytes = bytes.clone();
        // The exact bytes decide, never a hash.
        if util::decode_utf8(&bytes) != self.expected {
            out.read_hash = brulion_text::fnv1a64_hex(&bytes);
            out.result = JobResult::Changed;
            return out;
        }
        if !self.known_hash.is_empty() && brulion_text::fnv1a64_hex(&bytes) != self.known_hash {
            return out; // other bytes of the same text behind an unchanged stat (a BOM added)
        }
        let mut data = self.content.as_bytes().to_vec();
        if !data.starts_with(UTF8_BOM) && bytes.starts_with(UTF8_BOM) {
            let mut with_bom = UTF8_BOM.to_vec();
            with_bom.extend_from_slice(&data);
            data = with_bom;
        }
        if data == bytes {
            out.result = JobResult::Unchanged;
            return out;
        }
        if let Some(history) = &self.history
            && bytes.len() as i64 <= ContentCache::MAX_ITEM_BYTES
            && !history.snapshot_bytes_at(&self.path, &bytes, &self.history_reason, self.at_ms)
        {
            out.history_error = history.error_string();
        }
        let hook = self.before_rename.clone();
        let path = self.path.clone();
        let mut before_rename = || {
            if let Some(hook) = &hook {
                hook(&path);
            }
        };
        out.save = util::save_atomically_stamped(
            fs,
            &self.absolute,
            &data,
            &mut before_rename,
            Some(&mark),
            self.probe_clock,
        );
        if out.save.changed {
            out.result = JobResult::Changed;
            return out;
        }
        if !out.save.ok {
            out.error = out.save.error.clone();
            out.result = JobResult::Failed;
            return out;
        }
        match fs.metadata(&self.absolute) {
            Some(m) if m.is_file() && !m.is_symlink => out.written = Some(stat_of(&m, &self.path)),
            _ => {
                out.error = tr("%1 disappeared right after it was written", &[&self.path]);
                out.result = JobResult::Failed;
                return out;
            }
        }
        out.data_hash = brulion_text::fnv1a64_hex(&data);
        if let Some(after_write) = after_write {
            let text: Arc<str> = Arc::from(util::decode_utf8(&data));
            after_write(&text);
            out.written_text = Some(text);
        }
        out.data = data;
        out.result = JobResult::Written;
        out
    }

    fn is_finished(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .finished
    }

    /// Waits for run() to end and takes its output.
    fn take_output(&self) -> JobOutput {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.finished {
            state = self
                .finished
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.output.take().expect("a finished job's output")
    }
}

impl Vault {
    pub(crate) fn write_async(&mut self, write: AsyncTextWrite) -> u64 {
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        let path = paths::normalize(&write.path);
        let dir = paths::dirname(&path).to_string();
        let known = self.files.get(&path).cloned();
        let plain = self.is_open
            && !path.is_empty()
            && util::is_tracked(&path)
            && known.as_ref().is_some_and(|k| !k.is_dir)
            && !self.stale_content.contains(&path)
            && (dir.is_empty() || self.dirs.contains_key(&dir))
            && self.require_storage();
        if !plain {
            let outcome =
                self.write_text_if_unchanged(&path, &write.content, &write.expected, write.source);
            let error = if outcome == WriteOutcome::Failed {
                self.error.clone()
            } else {
                String::new()
            };
            self.emit(VaultEvent::WriteDone {
                ticket,
                outcome,
                error,
            });
            return ticket;
        }
        let job = Arc::new(WriteJob {
            ticket,
            generation: self.generation,
            absolute: self.abs_path(&path),
            ancestors_absolute: util::ancestors(&path)
                .iter()
                .map(|f| self.abs_path(f))
                .collect(),
            content: write.content,
            expected: write.expected,
            source: write.source,
            history_reason: if self.history_reason.is_empty() {
                change_source_name(write.source).to_string()
            } else {
                self.history_reason.clone()
            },
            at_ms: self.now_ms(),
            history: self.history.clone(),
            fs: self.fs.clone(),
            known: known.unwrap_or_default(),
            known_hash: self.hashes.get(&path).cloned().unwrap_or_default(),
            pending_before: self.foreign_batch_pending(&dir),
            probe_clock: self.probes_folder_clock(&dir),
            before_rename: self.before_rename_hook.clone(),
            state: Mutex::new(JobState {
                finished: false,
                output: None,
                after_write: write.after_write,
            }),
            finished: Condvar::new(),
            path,
            dir,
        });
        self.writes.push_back(job.clone());
        match &self.write_executor {
            None => {
                // No threads (WebAssembly): the same work, at once.
                job.run();
                self.merge_write(&job);
            }
            Some(executor) => {
                let waker = self.write_waker.clone();
                executor(Box::new(move || {
                    job.run();
                    if let Some(waker) = waker {
                        waker();
                    }
                }));
            }
        }
        ticket
    }

    /// Waits for every write in flight and merges them, oldest first.
    pub fn wait_for_writes(&mut self) {
        while let Some(job) = self.writes.front().cloned() {
            self.merge_write(&job);
        }
    }

    /// Reads and queries: wait for the writes in flight and merge them. (The C++ leaves their
    /// reports to the event loop; here every report is an event the host takes afterwards.)
    pub(crate) fn settle_writes(&mut self) {
        self.wait_for_writes();
    }

    /// settle_writes() when a write of `path` is in flight.
    pub(crate) fn settle_writes_to(&mut self, path: &str) {
        if self.writes.iter().any(|job| job.path == path) {
            self.settle_writes();
        }
    }

    /// The destructor: wait for the writer, report nothing.
    pub(crate) fn abandon_writes(&mut self) {
        for job in std::mem::take(&mut self.writes) {
            let _ = job.take_output();
        }
    }

    /// Merges a job (waiting for it): the vault's state now, then its report.
    pub(crate) fn merge_write(&mut self, job: &Arc<WriteJob>) {
        let Some(at) = self.writes.iter().position(|j| Arc::ptr_eq(j, job)) else {
            return; // merged already
        };
        let output = job.take_output();
        self.writes.remove(at);
        let ticket = job.ticket;
        if job.generation != self.generation || !self.is_open {
            self.emit(VaultEvent::WriteDone {
                ticket,
                outcome: WriteOutcome::Failed,
                error: self.error.clone(),
            });
            return;
        }
        let path = job.path.clone();
        let mut changes = Vec::new();
        let mut outcome = WriteOutcome::Written;
        let mut failure = String::new();
        match output.result {
            JobResult::Written => {
                let written = output.written.clone().unwrap_or_default();
                self.track_file(&written);
                self.remember_content(
                    &path,
                    &output.data,
                    true,
                    Some(&output.data_hash),
                    output.written_text.clone(),
                    None,
                );
                self.note_unsettled(&written, true, Some(output.save.fine_stamps));
                if self.watcher.is_some() {
                    self.note_own_write(&job.dir, &output.save, job.pending_before);
                }
                self.watch_file(&path);
                changes.push(VaultChange::new(
                    ChangeType::Modified,
                    path.clone(),
                    job.source,
                ));
                if !job.content.starts_with('\u{feff}') {
                    self.own_texts.retain(|own| own.path != path);
                    self.own_texts.push_back(OwnText {
                        path: path.clone(),
                        text: job.content.clone(),
                        hash: output.data_hash.clone(),
                    });
                    if self.own_texts.len() > MAX_OWN_TEXTS {
                        self.own_texts.pop_front();
                    }
                }
            }
            JobResult::Unchanged => {}
            JobResult::Changed => {
                if let Some(hash) = self.hashes.get(&path)
                    && *hash != output.read_hash
                {
                    self.stale_content.insert(path.clone());
                }
                let scope = ScanScope {
                    files: [path.clone()].into(),
                    ..Default::default()
                };
                changes = self.reconcile(&scope, ChangeSource::External);
                outcome = WriteOutcome::Changed;
            }
            JobResult::Fallback => {
                outcome =
                    self.write_text_if_unchanged(&path, &job.content, &job.expected, job.source);
            }
            JobResult::Failed => {
                failure = tr("Cannot write %1: %2", &[&path, &output.error]);
                outcome = WriteOutcome::Failed;
            }
        }
        if outcome == WriteOutcome::Failed && failure.is_empty() {
            failure = self.error.clone();
        }
        if !failure.is_empty() {
            self.fail(failure.clone());
        }
        self.emit(VaultEvent::WriteDone {
            ticket,
            outcome,
            error: if outcome == WriteOutcome::Failed {
                failure
            } else {
                String::new()
            },
        });
        self.finish(changes, ticket);
        // A watcher batch that waited for the write goes on.
        if self.writes.is_empty()
            && (!self.pending_dirs.is_empty() || !self.pending_files.is_empty())
        {
            self.start_batch_timer();
        }
    }

    // --- the public API ----------------------------------------------------------------------

    /// write_text_if_unchanged() with its work on the writer: returns a ticket (> 0) at once; a
    /// [`VaultEvent::WriteDone`] follows with the outcome — from
    /// [`Self::merge_finished_writes`], from the next vault call that changes files, or before
    /// this returns (no writer, or not the plain case).
    pub fn write_text_if_unchanged_async(&mut self, write: AsyncTextWrite) -> u64 {
        self.write_async(write)
    }

    /// Where the async writes run their work (one at a time, in order); `None` (the default):
    /// at once, on this thread. `waker` is told when a job finished (on the writer's thread).
    pub fn set_write_executor(
        &mut self,
        executor: Option<WriteExecutor>,
        waker: Option<WriteWaker>,
    ) {
        self.wait_for_writes();
        self.write_executor = executor;
        self.write_waker = waker;
    }

    /// Merges the writes that have finished, oldest first (the host calls it on the vault's
    /// thread when the waker rang).
    pub fn merge_finished_writes(&mut self) {
        while let Some(job) = self.writes.front().cloned() {
            if !job.is_finished() {
                return;
            }
            self.merge_write(&job);
        }
    }

    /// Async writes not merged yet.
    pub fn has_writes_in_flight(&self) -> bool {
        !self.writes.is_empty()
    }

    /// While a `Changed` of an async write is being reported: its ticket; 0 otherwise (the
    /// events carry the ticket here).
    pub fn reporting_write(&self) -> u64 {
        self.reporting.last().copied().unwrap_or(0)
    }

    /// True when the file is known to hold `text` — the very string (not an equal one) a merged
    /// async write wrote there, and the vault has seen nothing else there since.
    pub fn holds_text(&self, raw_path: &str, text: &Arc<str>) -> bool {
        let path = paths::normalize(raw_path);
        if self.writes.iter().any(|job| job.path == path) {
            return false;
        }
        self.own_texts
            .iter()
            .find(|o| o.path == path)
            .is_some_and(|own| {
                Arc::ptr_eq(&own.text, text)
                    && self.files.contains_key(&path)
                    && self.hashes.get(&path) == Some(&own.hash)
                    && !self.stale_content.contains(&path)
            })
    }

    /// Tests: runs on the writing thread of every write between syncing its temporary file and
    /// renaming it over the file.
    pub fn set_before_rename_hook(&mut self, hook: Option<BeforeRenameHook>) {
        self.wait_for_writes();
        self.before_rename_hook = hook;
    }
}

/// The texts [`Vault::holds_text`] remembers.
pub(crate) const MAX_OWN_TEXTS: usize = 16;
