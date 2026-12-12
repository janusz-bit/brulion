//! Lightweight [`VaultFs`] wrapper that tracks every filesystem mutation through [`AppShell`].
//!
//! Serves two structural invariants with zero manual RPC allowlists:
//! 1. **Browser WASM snapshot persistence:** every file or directory write atomically increments a
//!    monotonic revision counter so `BrowserShell::is_dirty` detects *every* vault mutation.
//! 2. **Desktop file-watcher echo suppression:** every mutated path is queued for
//!    `AppShell::drain_written_paths`, letting Tauri suppress self-inflicted watcher reloads
//!    automatically.

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use brulion_vault::{CreateError, FsWriter, Meta, Replaced, VaultFs};

const MAX_TRACKED_PATHS: usize = 512;

/// Delegating [`VaultFs`] wrapper that records mutation revisions and written paths.
pub struct TrackingFs {
    inner: Arc<dyn VaultFs>,
    revision: AtomicU64,
    written_paths: Mutex<Vec<String>>,
}

impl TrackingFs {
    pub fn new(inner: Arc<dyn VaultFs>) -> Self {
        Self {
            inner,
            revision: AtomicU64::new(0),
            written_paths: Mutex::new(Vec::new()),
        }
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

    fn record_mutation(&self, path: &str) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        if path.is_empty() {
            return;
        }
        let mut guard = match self.written_paths.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guard.len() >= MAX_TRACKED_PATHS {
            let drain = guard.len() - (MAX_TRACKED_PATHS / 2);
            guard.drain(..drain);
        }
        if !guard.iter().any(|existing| existing == path) {
            guard.push(path.to_string());
        }
    }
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
