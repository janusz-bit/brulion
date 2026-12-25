//! Lightweight [`VaultFs`] wrapper that tracks every filesystem mutation through [`AppShell`].
//!
//! Serves two structural invariants with zero manual RPC allowlists:
//! 1. **Browser WASM snapshot persistence:** every file or directory write atomically increments a
//!    monotonic revision counter so `BrowserShell::is_dirty` detects *every* vault mutation.
//! 2. **Desktop file-watcher echo suppression:** every mutated path is queued for
//!    `AppShell::drain_written_paths`, letting Tauri suppress self-inflicted watcher reloads
//!    automatically.
//! 3. **Conflicts:** a mutation of one of the files the open conflicts are about, or of any
//!    conflict copy (one restored from the trash), is remembered, so that `AppShell::handle_rpc`
//!    counts them again after such a request and after no other.

use std::collections::HashSet;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use brulion_vault::{CreateError, FsWriter, Meta, Replaced, VaultFs};

use crate::workspace_tools::is_any_conflict_copy;

const MAX_TRACKED_PATHS: usize = 512;

/// Delegating [`VaultFs`] wrapper that records mutation revisions and written paths.
pub struct TrackingFs {
    inner: Arc<dyn VaultFs>,
    revision: AtomicU64,
    written_paths: Mutex<Vec<String>>,
    /// Paths fell out of `written_paths`: there were too many.
    paths_lost: AtomicBool,
    watched: Mutex<HashSet<String>>,
    watched_changed: AtomicBool,
}

impl TrackingFs {
    pub fn new(inner: Arc<dyn VaultFs>) -> Self {
        Self {
            inner,
            revision: AtomicU64::new(0),
            written_paths: Mutex::new(Vec::new()),
            paths_lost: AtomicBool::new(false),
            watched: Mutex::new(HashSet::new()),
            watched_changed: AtomicBool::new(false),
        }
    }

    /// Watches these files (absolute paths) in place of the ones watched before; what happened
    /// until now is forgotten.
    pub fn watch(&self, paths: HashSet<String>) {
        *self.watched.lock().unwrap_or_else(|e| e.into_inner()) = paths;
        self.watched_changed.store(false, Ordering::Release);
    }

    /// Was a watched file (or a folder it is in), or a conflict copy, changed since the last
    /// question?
    pub fn take_watched_changed(&self) -> bool {
        self.watched_changed.swap(false, Ordering::AcqRel)
    }

    /// Monotonic count of filesystem mutations performed through this wrapper.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Drain all paths mutated since the previous call.
    pub fn drain_written_paths(&self) -> Vec<String> {
        match self.written_paths.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        }
    }

    /// Whether [`Self::drain_written_paths`] left paths out since the previous call of this.
    pub fn take_paths_lost(&self) -> bool {
        self.paths_lost.swap(false, Ordering::AcqRel)
    }

    fn record_mutation(&self, path: &str) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        if path.is_empty() {
            return;
        }
        let watched = self.watched.lock().unwrap_or_else(|e| e.into_inner());
        if is_any_conflict_copy(path) || watched.iter().any(|file| is_at_or_in(file, path)) {
            self.watched_changed.store(true, Ordering::Release);
        }
        drop(watched);
        let mut guard = match self.written_paths.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guard.len() >= MAX_TRACKED_PATHS {
            let drain = guard.len() - (MAX_TRACKED_PATHS / 2);
            guard.drain(..drain);
            self.paths_lost.store(true, Ordering::Release);
        }
        if !guard.iter().any(|existing| existing == path) {
            guard.push(path.to_string());
        }
    }
}

/// `file` is `path` or lies in the folder `path`.
fn is_at_or_in(file: &str, path: &str) -> bool {
    file.strip_prefix(path)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || path.ends_with('/'))
}

impl VaultFs for TrackingFs {
    fn metadata(&self, path: &str) -> Option<Meta> {
        self.inner.metadata(path)
    }

    fn canonical_path(&self, path: &str) -> Option<String> {
        self.inner.canonical_path(path)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        self.inner.read_dir(path)
    }

    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        self.inner.read(path, limit)
    }

    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        self.inner.open_read(path)
    }

    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        let writer = self.inner.create_new(path)?;
        self.record_mutation(path);
        Ok(writer)
    }

    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        let writer = self.inner.create_truncate(path)?;
        self.record_mutation(path);
        Ok(writer)
    }

    fn sync_file(&self, path: &str) -> Result<(), String> {
        self.inner.sync_file(path)
    }

    fn copy_permissions(&self, from: &str, to: &str) {
        self.inner.copy_permissions(from, to);
    }

    fn rename(&self, from: &str, to: &str) -> bool {
        let ok = self.inner.rename(from, to);
        if ok {
            self.record_mutation(from);
            self.record_mutation(to);
        }
        ok
    }

    fn replace(&self, from: &str, to: &str) -> Replaced {
        let res = self.inner.replace(from, to);
        if matches!(res, Replaced::Done) {
            self.record_mutation(from);
            self.record_mutation(to);
        }
        res
    }

    fn remove_file(&self, path: &str) -> bool {
        let ok = self.inner.remove_file(path);
        if ok {
            self.record_mutation(path);
        }
        ok
    }

    fn remove_dir(&self, path: &str) -> bool {
        let ok = self.inner.remove_dir(path);
        if ok {
            self.record_mutation(path);
        }
        ok
    }

    fn remove_dir_all(&self, path: &str) -> bool {
        let ok = self.inner.remove_dir_all(path);
        if ok {
            self.record_mutation(path);
        }
        ok
    }

    fn create_dir(&self, path: &str) -> bool {
        let ok = self.inner.create_dir(path);
        if ok {
            self.record_mutation(path);
        }
        ok
    }

    fn create_dir_all(&self, path: &str) -> bool {
        let ok = self.inner.create_dir_all(path);
        if ok {
            self.record_mutation(path);
        }
        ok
    }

    fn storage_id(&self, path: &str) -> String {
        self.inner.storage_id(path)
    }

    fn syncs(&self) -> bool {
        self.inner.syncs()
    }

    fn monotonic_ns(&self) -> u64 {
        self.inner.monotonic_ns()
    }

    fn sleep_ms(&self, ms: u64) {
        self.inner.sleep_ms(ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_that_writes_more_files_than_are_kept_says_so_once() {
        let fs = TrackingFs::new(Arc::new(brulion_vault::MemFs::new()));
        for n in 0..MAX_TRACKED_PATHS {
            fs.record_mutation(&format!("/notatnik/Żółw {n}.md"));
        }
        assert_eq!(fs.drain_written_paths().len(), MAX_TRACKED_PATHS);
        assert!(!fs.take_paths_lost());
        for n in 0..=MAX_TRACKED_PATHS {
            fs.record_mutation(&format!("/notatnik/Żółw {n}.md"));
        }
        assert!(fs.drain_written_paths().len() < MAX_TRACKED_PATHS);
        assert!(fs.take_paths_lost());
        assert!(!fs.take_paths_lost());
    }
}
