//! `IndexCacheKeeper` (`indexcachekeeper.h`) — keeps a notebook's index cache file
//! (`brulion_index::indexcache`, L2 of docs/PERFORMANCE.md) up to date: written soon after the
//! first load when anything had to be parsed, then when the app asks for it
//! ([`IndexCacheKeeper::save_if_dirty`]: the app goes to the background, the notebook closes) and,
//! while the app stays in front, at the latest [`KeeperPolicy::max_dirty_ms`] after the first
//! change not saved yet — never again and again while someone types. The owner's thread only
//! takes a snapshot of the index (`SnapshotTaker`: reference counts, a few milliseconds per
//! slice); encoding it and writing the file run on a pool thread. Without threads (WebAssembly)
//! the encoding runs on the owner's thread too, in slices — or at once in `save_if_dirty`, when
//! nobody is looking. No file for small notebooks ([`KeeperPolicy::min_notes`]) nor above
//! [`KeeperPolicy::max_bytes`].
//!
//! # The host's part (R7)
//!
//! The keeper owns no timer: its events ([`KeeperEvent`]) tell the host to start or stop the
//! "due" timer (single shot: then [`IndexCacheKeeper::on_due`]) and the "slices" timer (a 1 ms
//! interval: [`IndexCacheKeeper::on_slice`]; not 0 ms, which stalls Qt's timers in the browser),
//! and report a save or its failure (the C++'s signals and its two log lines: "Index cache not
//! saved: …" once per session, "Index cache saved: n notes, size in time"). The host calls
//! [`IndexCacheKeeper::on_index_changed`] when the index reports a change (`take_changed`), and
//! [`IndexCacheKeeper::process_pool_results`] when the pool's job tells it ([`Waker`]). The vault
//! and the index are lent to each call.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use brulion_index::VaultIndex;
use brulion_index::indexcache::{
    FileStat as CacheStat, Identity, SnapshotData, Writer, WriterState, encode,
};
use brulion_index::search::FORMAT_VERSION as SEARCH_FORMAT_VERSION;
use brulion_index::snapshot::{SnapshotTaker, TakerState, take_snapshot};
use brulion_vault::{Vault, VaultFs};

use crate::indexloader::LoaderStats;
use crate::pool::{Waker, WorkerPool};

/// The keeper's rules (`IndexCacheKeeper::Policy`).
#[derive(Debug, Clone)]
pub struct KeeperPolicy {
    /// After a load that parsed anything.
    pub first_save_quiet_ms: i64,
    /// Unsaved changes are written at the latest this long after the first of them (while the
    /// app stays in front: going to the background writes them at once, `save_if_dirty`).
    pub max_dirty_ms: i64,
    /// No cache for smaller notebooks (the guide, samples).
    pub min_notes: usize,
    pub max_bytes: i64,
    /// The owner's thread's work per slice (snapshot; inline: encoding).
    pub slice_ms: i64,
    /// What the cache's identity holds besides the settings (see `LoaderOptions`).
    pub qt_version: String,
    pub app_version: String,
}

impl Default for KeeperPolicy {
    fn default() -> Self {
        Self {
            first_save_quiet_ms: 5000,
            max_dirty_ms: 10 * 60 * 1000,
            min_notes: 200,
            max_bytes: 256 << 20,
            slice_ms: 4,
            qt_version: String::new(),
            app_version: String::new(),
        }
    }
}

/// What the keeper asks of the host, and its signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeeperEvent {
    /// Start (or restart) the single-shot "due" timer: then [`IndexCacheKeeper::on_due`].
    StartDue {
        ms: i64,
    },
    StopDue,
    /// Start the repeating 1 ms timer: then [`IndexCacheKeeper::on_slice`] on every tick.
    StartSlices,
    StopSlices,
    /// The file was written (`bytes`, `ms` from the start of the encoding).
    Saved {
        bytes: i64,
        ms: i64,
    },
    /// It could not be written (English, for the log); the old file stays.
    SaveFailed {
        error: String,
    },
}

/// Write `bytes` to `path` atomically (the folder is created). The error text on failure.
pub fn write_index_cache_file(fs: &dyn VaultFs, path: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = brulion_vault::util::parent_dir(path);
    if !fs.create_dir_all(&dir) {
        return Err(format!("cannot create {dir}"));
    }
    brulion_vault::util::save_atomically(fs, path, bytes)
}

/// The largest index cache worth writing where storage has a quota (the browser's IndexedDB,
/// docs/WASM.md): the cache file it replaces (`replaced` bytes) plus half of what is still free, so
/// notes, History and settings keep the other half — never more than `cap`. Unknown `usage` or
/// `quota` (< 0, quota 0): `cap`. For [`KeeperPolicy::max_bytes`].
pub fn index_cache_budget(usage: i64, quota: i64, replaced: i64, cap: i64) -> i64 {
    if usage < 0 || quota <= 0 {
        return cap;
    }
    let free = (quota - usage).max(0);
    cap.min(replaced.max(0) + free / 2)
}

/// How often, and how long each time, a save waits for the full-text index while more than a few
/// of its documents are pending (a bulk build after a load). A few pending documents (an edit a
/// moment ago) do not hold it up: the file carries the others, a load builds those.
const SEARCH_WAITS: u32 = 5;
const SEARCH_WAIT_MS: i64 = 1000;
const FEW_PENDING_DOCUMENTS: usize = 16;
/// A snapshot the index's changes interrupted is taken again after this.
const SNAPSHOT_RETRY_MS: i64 = 2000;

/// Snapshots are numbered (every keeper, every file): a write never replaces the file of a newer
/// snapshot — two saves may run at once (a periodic one still writing when the notebook closes).
static SNAPSHOT_NUMBERS: AtomicU64 = AtomicU64::new(0);

/// (File system, path) → number of the snapshot in the file; the lock also serialises the
/// writes. The file system is part of the key: a path means a file only on its own file system
/// (the tests of one process keep a notebook each, under the same path, and a newer snapshot of
/// one must not supersede an older snapshot of another — its file would never be written). The
/// file system is told by the address of its object: a number taken after the old one's last
/// write is higher than any left in the map, so an address reused later cannot supersede it.
static WRITTEN: LazyLock<Mutex<HashMap<(usize, String), u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// `write_index_cache_file` unless a newer snapshot's file is there (then superseded, no error).
fn write_snapshot_file(
    fs: &dyn VaultFs,
    path: &str,
    bytes: &[u8],
    number: u64,
) -> (Result<(), String>, bool) {
    let mut newest = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    let key = (std::ptr::from_ref(fs).cast::<()>().addr(), path.to_owned());
    if newest.get(&key).copied().unwrap_or(0) > number {
        return (Ok(()), true);
    }
    let result = write_index_cache_file(fs, path, bytes);
    if result.is_ok() {
        newest.insert(key, number);
    }
    (result, false)
}

/// What a save reports back to the keeper.
#[derive(Debug, Clone, Default)]
struct SaveResult {
    error: String,
    bytes: i64,
    ms: i64,
    superseded: bool,
    from_pool: bool,
}

/// What a write job shares with its keeper.
#[derive(Default)]
struct KeeperShared {
    results: Mutex<Vec<SaveResult>>,
    waker: Mutex<Option<Waker>>,
}

/// The keeper (see the module's comment).
pub struct IndexCacheKeeper {
    pool: WorkerPool,
    path: String,
    policy: KeeperPolicy,
    shared: Arc<KeeperShared>,
    due_active: bool,
    slices_active: bool,
    taker: Option<SnapshotTaker<'static>>,
    /// Inline: encoding in slices.
    writer: Option<Writer>,
    writer_number: u64,
    buffer: Vec<u8>,
    /// Monotonic ns at the snapshot's start.
    clock_ns: Option<u64>,
    /// Encodings and writes on the pool.
    pool_jobs: usize,
    loaded: bool,
    dirty: bool,
    failure_logged: bool,
    saved_once: bool,
    search_waits: u32,
    events: Vec<KeeperEvent>,
}

impl std::fmt::Debug for IndexCacheKeeper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndexCacheKeeper")
            .field("path", &self.path)
            .field("dirty", &self.dirty)
            .finish_non_exhaustive()
    }
}

/// An `out_of_time` that says so after `ms` of the file system's monotonic clock.
fn budget(fs: Arc<dyn VaultFs>, ms: i64) -> impl FnMut() -> bool {
    let start = fs.monotonic_ns();
    let limit = u64::try_from(ms.max(0))
        .unwrap_or(0)
        .saturating_mul(1_000_000);
    move || fs.monotonic_ns().saturating_sub(start) >= limit
}

impl IndexCacheKeeper {
    /// `path`: the cache file (`<device state folder>/index-cache.bin`). `waker`: told on a pool
    /// thread when a write finished ([`Self::process_pool_results`] follows on the owner's).
    pub fn new(pool: WorkerPool, path: &str, policy: KeeperPolicy, waker: Option<Waker>) -> Self {
        let shared = Arc::new(KeeperShared::default());
        *shared.waker.lock().unwrap_or_else(|e| e.into_inner()) = waker;
        Self {
            pool,
            path: path.to_owned(),
            policy,
            shared,
            due_active: false,
            slices_active: false,
            taker: None,
            writer: None,
            writer_number: 0,
            buffer: Vec::new(),
            clock_ns: None,
            pool_jobs: 0,
            loaded: false,
            dirty: false,
            failure_logged: false,
            saved_once: false,
            search_waits: 0,
            events: Vec::new(),
        }
    }

    fn identity(&self, vault: &Vault, index: &VaultIndex) -> Identity {
        Identity::current(
            index.config(),
            vault.id(),
            SEARCH_FORMAT_VERSION,
            &self.policy.qt_version,
            &self.policy.app_version,
        )
    }

    /// The vault's files as the cache wants them (`Vault::stat`), taken once per snapshot.
    fn stats_of(vault: &Vault) -> HashMap<String, CacheStat> {
        vault
            .files()
            .into_iter()
            .map(|f| {
                (
                    f.path,
                    CacheStat {
                        size: f.size,
                        mtime_ms: f.mtime,
                    },
                )
            })
            .collect()
    }

    fn stepping(&self) -> bool {
        self.taker.is_some() || self.writer.is_some()
    }

    fn start_due(&mut self, ms: i64) {
        self.due_active = true;
        self.events.push(KeeperEvent::StartDue { ms });
    }

    fn stop_due(&mut self) {
        if self.due_active {
            self.due_active = false;
            self.events.push(KeeperEvent::StopDue);
        }
    }

    fn start_slices(&mut self) {
        if !self.slices_active {
            self.slices_active = true;
            self.events.push(KeeperEvent::StartSlices);
        }
    }

    fn stop_slices(&mut self) {
        if self.slices_active {
            self.slices_active = false;
            self.events.push(KeeperEvent::StopSlices);
        }
    }

    fn too_large(&self) -> String {
        format!(
            "larger than {}",
            brulion_log::format_bytes(self.policy.max_bytes)
        )
    }

    fn big_enough(&self, index: &VaultIndex) -> bool {
        index.paths().len() >= self.policy.min_notes
    }

    fn elapsed_ms(&self, vault: &Vault) -> i64 {
        self.clock_ns.map_or(0, |start| {
            i64::try_from(vault.fs().monotonic_ns().saturating_sub(start) / 1_000_000)
                .unwrap_or(i64::MAX)
        })
    }

    /// The index changed (`VaultIndex::take_changed` was true): unsaved changes wait for the
    /// longest wait. (A snapshot being taken gives up at its next step: the index moved.)
    pub fn on_index_changed(&mut self) {
        if !self.loaded {
            return;
        }
        self.dirty = true;
        // The longest wait runs from the first unsaved change: typing never postpones it.
        if !self.due_active && !self.stepping() {
            self.start_due(self.policy.max_dirty_ms);
        }
    }

    /// The index was loaded ([`crate::IndexLoader::stats`]): save soon when anything was parsed
    /// or the cache had no full-text index; from now on follow the changes (see the module's
    /// comment).
    pub fn loaded(&mut self, index: &VaultIndex, stats: &LoaderStats) {
        self.loaded = true;
        // (Documents pending: the cache's full-text index lacked some, or had stale ones.)
        self.dirty = stats.cache != "used"
            || stats.parsed > 0
            || stats.records_rejected > 0
            || !stats.search_from_cache
            || index.pending_search_documents() > 0;
        if self.dirty {
            self.start_due(self.policy.first_save_quiet_ms);
        }
    }

    /// The "due" timer fired: the periodic save, a snapshot in slices, then the encoding.
    pub fn on_due(&mut self, vault: &mut Vault, index: &mut VaultIndex) {
        self.due_active = false;
        if self.stepping() || !self.dirty {
            return;
        }
        if !self.big_enough(index) {
            self.dirty = false;
            return;
        }
        // Wait a little for the full-text index being built (the file is more useful with it).
        if index.pending_search_documents() > FEW_PENDING_DOCUMENTS
            && self.search_waits < SEARCH_WAITS
        {
            self.search_waits += 1;
            self.start_due(SEARCH_WAIT_MS);
            return;
        }
        self.search_waits = 0;
        self.clock_ns = Some(vault.fs().monotonic_ns());
        let identity = self.identity(vault, index);
        let stats = Self::stats_of(vault);
        self.taker = Some(SnapshotTaker::new(
            identity,
            Box::new(move |p: &str| stats.get(p).copied()),
        ));
        self.start_slices();
    }

    /// A tick of the slices timer: a step of the snapshot (inline: of the encoding).
    pub fn on_slice(&mut self, vault: &mut Vault, index: &mut VaultIndex) {
        if let Some(taker) = self.taker.as_mut() {
            let mut over = budget(vault.fs(), self.policy.slice_ms);
            let state = taker.step(index, &mut over);
            if state == TakerState::More {
                return;
            }
            let snapshot = taker.take();
            self.taker = None;
            self.stop_slices();
            if state == TakerState::Aborted {
                self.start_due(SNAPSHOT_RETRY_MS); // (still dirty)
                return;
            }
            let Some(snapshot) = snapshot else {
                return;
            };
            self.dirty = !snapshot.search_complete(); // (else written again once it is)
            self.encode(vault, snapshot, true);
            return;
        }
        let Some(writer) = self.writer.as_mut() else {
            self.stop_slices();
            return;
        };
        let mut over = budget(vault.fs(), self.policy.slice_ms);
        let state = writer.step(&mut over, &mut self.buffer);
        let too_big = i64::try_from(self.buffer.len()).unwrap_or(i64::MAX) > self.policy.max_bytes;
        if state == WriterState::More && !too_big {
            return;
        }
        self.finish_writer(vault);
    }

    /// Encode `snapshot` and write it: on the pool, else on this thread (in slices or at once).
    fn encode(&mut self, vault: &Vault, snapshot: Arc<SnapshotData>, sliced: bool) {
        let number = SNAPSHOT_NUMBERS.fetch_add(1, Ordering::SeqCst) + 1;
        if !self.pool.is_inline() {
            self.pool_jobs += 1;
            let fs = vault.fs();
            let shared = self.shared.clone();
            let path = self.path.clone();
            let max_bytes = self.policy.max_bytes;
            let too_large = self.too_large();
            let started = fs.monotonic_ns();
            self.pool.run(Box::new(move || {
                let mut result = SaveResult {
                    from_pool: true,
                    ..SaveResult::default()
                };
                let bytes = encode(snapshot);
                if i64::try_from(bytes.len()).unwrap_or(i64::MAX) > max_bytes {
                    result.error = too_large;
                } else {
                    let (written, superseded) =
                        write_snapshot_file(fs.as_ref(), &path, &bytes, number);
                    result.superseded = superseded;
                    if let Err(error) = written {
                        result.error = error;
                    }
                }
                result.bytes = if result.error.is_empty() {
                    i64::try_from(bytes.len()).unwrap_or(i64::MAX)
                } else {
                    0
                };
                result.ms = i64::try_from(fs.monotonic_ns().saturating_sub(started) / 1_000_000)
                    .unwrap_or(0);
                shared
                    .results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(result);
                let waker = shared
                    .waker
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if let Some(waker) = waker {
                    waker();
                }
            }));
            return;
        }
        self.writer = Some(Writer::new(snapshot));
        self.writer_number = number;
        self.buffer.clear();
        if sliced {
            self.start_slices();
        } else {
            self.finish_writer(vault);
        }
    }

    /// The inline encoding: the rest at once, then the file.
    fn finish_writer(&mut self, vault: &Vault) {
        self.stop_slices();
        let Some(mut writer) = self.writer.take() else {
            return;
        };
        while i64::try_from(self.buffer.len()).unwrap_or(i64::MAX) <= self.policy.max_bytes
            && writer.step(&mut || false, &mut self.buffer) == WriterState::More
        {}
        let bytes = std::mem::take(&mut self.buffer);
        let mut result = SaveResult::default();
        if i64::try_from(bytes.len()).unwrap_or(i64::MAX) > self.policy.max_bytes {
            result.error = self.too_large();
        } else {
            let fs = vault.fs();
            let (written, superseded) =
                write_snapshot_file(fs.as_ref(), &self.path, &bytes, self.writer_number);
            result.superseded = superseded;
            if let Err(error) = written {
                result.error = error;
            }
        }
        result.bytes = if result.error.is_empty() {
            i64::try_from(bytes.len()).unwrap_or(i64::MAX)
        } else {
            0
        };
        result.ms = self.elapsed_ms(vault);
        self.report(result);
    }

    /// The pool's jobs that finished since (the host calls it when the waker fired).
    pub fn process_pool_results(&mut self) {
        let results = std::mem::take(
            &mut *self
                .shared
                .results
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for result in results {
            self.report(result);
        }
    }

    fn report(&mut self, result: SaveResult) {
        if result.from_pool {
            self.pool_jobs = self.pool_jobs.saturating_sub(1);
        }
        // Changes made meanwhile are saved at the latest after the longest wait.
        if self.dirty && !self.due_active && !self.stepping() {
            self.start_due(self.policy.max_dirty_ms);
        }
        if result.superseded {
            return; // a newer snapshot's file is there already
        }
        if !result.error.is_empty() {
            // The log's line, once per session (a read-only folder, a full disk).
            self.failure_logged = true;
            self.events.push(KeeperEvent::SaveFailed {
                error: result.error,
            });
            return;
        }
        self.saved_once = true;
        self.events.push(KeeperEvent::Saved {
            bytes: result.bytes,
            ms: result.ms,
        });
    }

    /// Drop the steps of a save under way (its snapshot is taken again).
    fn cancel_steps(&mut self) {
        self.stop_due();
        self.stop_slices();
        self.taker = None;
        self.writer = None;
        self.buffer = Vec::new();
    }

    /// Write what is not saved yet, now: the app went to the background or loses the notebook.
    /// Only the snapshot is taken on this thread (at once, with the few full-text documents still
    /// pending built first); the encoding and the file follow on a pool thread — which the host
    /// must let finish before the process ends — or, without threads, here and now. A no-op when
    /// nothing changed since the last snapshot and for small notebooks.
    pub fn save_if_dirty(&mut self, vault: &mut Vault, index: &mut VaultIndex) {
        if self.writer.is_some() && !self.dirty {
            self.finish_writer(vault); // an inline encoding under way: its snapshot is the newest
            return;
        }
        if !self.dirty {
            return;
        }
        self.cancel_steps();
        if !self.big_enough(index) {
            self.dirty = false;
            return;
        }
        // The few documents still pending (an edit a moment ago) go into the file; more (a bulk
        // build) are left to the next load.
        let pending = index.pending_search_documents();
        if pending > 0 && pending <= FEW_PENDING_DOCUMENTS {
            index.flush_search();
        }
        self.clock_ns = Some(vault.fs().monotonic_ns());
        let identity = self.identity(vault, index);
        let stats = Self::stats_of(vault);
        let snapshot = take_snapshot(index, identity, &|p: &str| stats.get(p).copied());
        self.dirty = !snapshot.search_complete();
        self.encode(vault, snapshot, false);
    }

    /// Encode and write now, on this thread (brulion-cli at exit, tests). True when written.
    pub fn save_now(&mut self, vault: &mut Vault, index: &mut VaultIndex) -> bool {
        self.cancel_steps();
        if !self.big_enough(index) {
            return false;
        }
        self.dirty = false;
        self.clock_ns = Some(vault.fs().monotonic_ns());
        let number = SNAPSHOT_NUMBERS.fetch_add(1, Ordering::SeqCst) + 1;
        let identity = self.identity(vault, index);
        let stats = Self::stats_of(vault);
        let bytes = encode(take_snapshot(index, identity, &|p: &str| {
            stats.get(p).copied()
        }));
        let mut result = SaveResult::default();
        if i64::try_from(bytes.len()).unwrap_or(i64::MAX) > self.policy.max_bytes {
            result.error = self.too_large();
        } else {
            let fs = vault.fs();
            let (written, superseded) =
                write_snapshot_file(fs.as_ref(), &self.path, &bytes, number);
            result.superseded = superseded;
            if let Err(error) = written {
                result.error = error;
            }
        }
        result.bytes = if result.error.is_empty() {
            i64::try_from(bytes.len()).unwrap_or(i64::MAX)
        } else {
            0
        };
        result.ms = self.elapsed_ms(vault);
        let ok = result.error.is_empty();
        self.report(result);
        ok
    }

    /// Changes not saved yet.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The file was written by this keeper (since it was created).
    pub fn has_saved(&self) -> bool {
        self.saved_once
    }

    /// An encoding or a write is under way.
    pub fn is_saving(&self) -> bool {
        self.stepping() || self.pool_jobs > 0
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Whether a failed save was reported already (the log line is once per session).
    pub fn failure_logged(&self) -> bool {
        self.failure_logged
    }

    /// The events since the last call.
    pub fn take_events(&mut self) -> Vec<KeeperEvent> {
        std::mem::take(&mut self.events)
    }
}

impl Drop for IndexCacheKeeper {
    /// (A write on the pool still finishes.)
    fn drop(&mut self) {
        *self.shared.waker.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
