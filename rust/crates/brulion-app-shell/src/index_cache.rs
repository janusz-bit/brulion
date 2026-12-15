//! The index cache of the open notebook (docs/PERFORMANCE.md "L2 — the index cache" and "Cold
//! start: the index cache"): `<device state folder>/index-cache.bin` holds every note's parse and
//! the full-text index, so opening a notebook parses only the notes that changed since.
//!
//! Reading is [`load_index`], used by every open (with no cache it parses every note, as
//! `brulion_notebook::build_index` does). Writing is [`IndexCacheState`], a thin driver of
//! `brulion_notebook::IndexCacheKeeper` on the host's monotonic clock: the shell owns no timer
//! and starts no thread (R7), so the host calls [`crate::AppShell::index_cache_step`] from a
//! thread of its own and [`crate::AppShell::save_index_cache`] when the app goes to the
//! background or ends — never from an RPC.

use brulion_index::{VaultIndex, reads_text};
use brulion_notebook::{
    IndexCacheKeeper, IndexLoader, KeeperEvent, KeeperPolicy, LoaderOptions, LoaderStats,
    WorkerPool, dialect_config, index_cache_app_identity,
};
use brulion_vault::Vault;
use jiff::tz::TimeZone;

/// The cache's file name in the notebook's device state folder.
pub const INDEX_CACHE_FILE: &str = "index-cache.bin";

/// How long the host may wait before it asks again while a save runs on one of its threads.
const POOL_RESULT_POLL_MS: u64 = 50;

/// A host's choice to keep the index cache (`ShellConfig::index_cache`; `None` keeps none: the
/// browser build, whose notebook lives in memory and is stored as one snapshot).
#[derive(Debug, Clone)]
pub struct IndexCacheConfig {
    /// The threads that encode and write the file. The default has none: the encoding then runs
    /// in slices inside [`crate::AppShell::index_cache_step`] and at once in
    /// [`crate::AppShell::save_index_cache`].
    pub workers: WorkerPool,
    /// No cache for smaller notebooks (the guide, samples): parsing them takes no time.
    pub min_notes: usize,
    /// After an open that had to parse notes the cache is written this long after it.
    pub first_save_quiet_ms: u64,
    /// Changes not saved yet are written at the latest this long after the first of them.
    pub max_dirty_ms: u64,
    /// The app's version: a cache written by another version is parsed again (`brulion-cli` of
    /// the same version shares the file).
    pub app_version: String,
}

impl Default for IndexCacheConfig {
    fn default() -> Self {
        let policy = KeeperPolicy::default();
        Self {
            workers: WorkerPool::default(),
            min_notes: policy.min_notes,
            first_save_quiet_ms: u64::try_from(policy.first_save_quiet_ms).unwrap_or(5_000),
            max_dirty_ms: u64::try_from(policy.max_dirty_ms).unwrap_or(600_000),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }
}

impl IndexCacheConfig {
    /// What the cache's identity holds of the app: its version and the time zone the notes were
    /// parsed in (`:LOGBOOK:` clocks are measured in local time, so a parse made in another zone
    /// is not this one's) — named as `brulion-cli` names itself, which reads and writes the same
    /// file.
    fn identity_app(&self, zone: &TimeZone) -> String {
        index_cache_app_identity(&self.app_version, zone)
    }

    fn policy(&self, zone: &TimeZone) -> KeeperPolicy {
        KeeperPolicy {
            first_save_quiet_ms: i64::try_from(self.first_save_quiet_ms).unwrap_or(i64::MAX),
            max_dirty_ms: i64::try_from(self.max_dirty_ms).unwrap_or(i64::MAX),
            min_notes: self.min_notes,
            app_version: self.identity_app(zone),
            ..KeeperPolicy::default()
        }
    }
}

/// Where a notebook's index cache lives.
pub fn index_cache_path(state_dir: &str) -> String {
    format!("{}/{INDEX_CACHE_FILE}", state_dir.trim_end_matches('/'))
}

/// What a call of [`crate::AppShell::index_cache_step`] or
/// [`crate::AppShell::save_index_cache`] did, for the host's log and its next call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexCacheStep {
    /// Call `index_cache_step` again in this many milliseconds; `None`: nothing is scheduled (a
    /// later change of a note schedules a save again, so the host still looks in now and then).
    pub next_ms: Option<u64>,
    /// A cache file was written since the last call: its size.
    pub saved_bytes: Option<u64>,
    /// How long that save took, snapshot to file.
    pub saved_ms: Option<u64>,
    /// A save failed since the last call (the notebook is untouched; the next open parses).
    pub failed: Option<String>,
}

/// Builds the index of `vault`: every note taken from the cache at `cache_path` when its record
/// matches the text just read (size and content key), parsed otherwise; a cache that is missing,
/// damaged or written for another notebook, configuration, version or time zone is not used at
/// all. `cache` = `None` reads no cache. The full-text index comes from the cache's section when
/// it has one.
///
/// `workers` (`ShellConfig::index_load_workers`) read, decode and parse the notes and prepare
/// their full-text documents while this thread merges (docs/PERFORMANCE.md "Cold start on worker
/// threads"); the call returns when every note is in (`IndexLoader::finish`), the documents set
/// on the full-text index with them, so [`crate::AppShell::warm_search_index`] has nothing left
/// (but for a cache whose full-text section was saved before it was complete: the workers make
/// no document of a note taken from a cache with a section). Without threads (the default pool:
/// the browser build) everything runs here and the documents of notes parsed here are left for
/// the first search or `warm_search_index`.
pub(crate) fn load_index(
    vault: &mut Vault,
    zone: &TimeZone,
    cache: Option<(&IndexCacheConfig, &str)>,
    workers: &WorkerPool,
) -> (VaultIndex, LoaderStats) {
    let mut index = VaultIndex::new(dialect_config(vault.config()));
    // Before any note is read: task clocks are local wall-clock times.
    index.set_time_zone(zone.clone());
    let options = LoaderOptions {
        first_folder: vault.config().journals_folder.clone(),
        cache_path: cache.map(|(_, path)| path.to_owned()).unwrap_or_default(),
        app_version: cache
            .map(|(config, _)| config.identity_app(zone))
            .unwrap_or_default(),
        ..LoaderOptions::default()
    };
    // The open already runs beside the window (docs/TAURI.md "The cold start"); `finish` waits
    // for the workers and takes the files none of them started itself.
    let mut loader = IndexLoader::new(workers.clone(), options);
    let files = vault.files();
    loader.start(vault, &mut index, &files);
    loader.finish(vault, &mut index);
    let stats = loader.stats(vault);
    drop(loader);
    // A note that cannot be read (too large, a link) is still a page of the notebook, an empty
    // one, as it always was.
    for file in &files {
        if !file.is_dir && reads_text(&file.path) && index.shared_entry(&file.path).is_none() {
            index.update(&file.path, "");
        }
    }
    (index, stats)
}

/// What a reload of the open notebook keeps of the keeper it replaces.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CarriedSave {
    dirty: bool,
    due_at: Option<u64>,
}

/// The keeper of one open notebook's cache file and its timers on the host's clock.
pub(crate) struct IndexCacheState {
    keeper: IndexCacheKeeper,
    /// When the keeper's "due" timer fires (monotonic ms).
    due_at: Option<u64>,
    /// The keeper takes its snapshot (or, without threads, encodes) in slices.
    slicing: bool,
    /// The index's version the keeper knows about.
    seen_version: i64,
    max_dirty_ms: u64,
    report: IndexCacheStep,
}

impl std::fmt::Debug for IndexCacheState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndexCacheState")
            .field("due_at", &self.due_at)
            .field("slicing", &self.slicing)
            .field("dirty", &self.keeper.is_dirty())
            .finish_non_exhaustive()
    }
}

impl IndexCacheState {
    /// The keeper of the index just loaded. After an open that parsed notes (or found no usable
    /// cache) the file is due `first_save_quiet_ms` later. `carried` is the state of the keeper
    /// of the same notebook this one replaces (its files changed under the running app): what
    /// that reload parsed is saved like any later change, at the time already set or at the
    /// latest `max_dirty_ms` from now.
    pub(crate) fn new(
        config: &IndexCacheConfig,
        path: &str,
        zone: &TimeZone,
        index: &VaultIndex,
        stats: &LoaderStats,
        now_ms: u64,
        carried: Option<CarriedSave>,
    ) -> Self {
        let mut keeper =
            IndexCacheKeeper::new(config.workers.clone(), path, config.policy(zone), None);
        keeper.loaded(index, stats);
        let mut state = Self {
            keeper,
            due_at: None,
            slicing: false,
            seen_version: index.version(),
            max_dirty_ms: config.max_dirty_ms,
            report: IndexCacheStep::default(),
        };
        state.take_events(now_ms);
        if let Some(carried) = carried {
            if carried.dirty && !state.keeper.is_dirty() {
                state.keeper.on_index_changed();
                state.take_events(now_ms);
            }
            if state.keeper.is_dirty() {
                state.due_at = Some(
                    carried
                        .due_at
                        .unwrap_or_else(|| now_ms.saturating_add(state.max_dirty_ms)),
                );
            }
        }
        state
    }

    pub(crate) fn carry(&self) -> CarriedSave {
        CarriedSave {
            dirty: self.keeper.is_dirty(),
            due_at: self.due_at,
        }
    }

    fn take_events(&mut self, now_ms: u64) {
        for event in self.keeper.take_events() {
            match event {
                KeeperEvent::StartDue { ms } => {
                    self.due_at = Some(now_ms.saturating_add(u64::try_from(ms).unwrap_or(0)));
                }
                KeeperEvent::StopDue => self.due_at = None,
                KeeperEvent::StartSlices => self.slicing = true,
                KeeperEvent::StopSlices => self.slicing = false,
                KeeperEvent::Saved { bytes, ms } => {
                    self.report.saved_bytes = Some(u64::try_from(bytes).unwrap_or(0));
                    self.report.saved_ms = Some(u64::try_from(ms).unwrap_or(0));
                }
                KeeperEvent::SaveFailed { error } => self.report.failed = Some(error),
            }
        }
    }

    /// Tells the keeper of changes of the index since the last call (cheap: one comparison).
    pub(crate) fn note_changes(&mut self, index: &VaultIndex, now_ms: u64) {
        let version = index.version();
        if version != self.seen_version {
            self.seen_version = version;
            self.keeper.on_index_changed();
            self.take_events(now_ms);
        }
    }

    fn take_report(&mut self, now_ms: u64) -> IndexCacheStep {
        let mut report = std::mem::take(&mut self.report);
        report.next_ms = if self.slicing {
            Some(1)
        } else {
            let due = self.due_at.map(|at| at.saturating_sub(now_ms));
            // A save on a host thread tells nobody when it ends: look for its result soon.
            let pool = self.keeper.is_saving().then_some(POOL_RESULT_POLL_MS);
            match (due, pool) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        };
        report
    }

    /// One step of the keeper's work: a due save started, one slice of a snapshot (or of an
    /// inline encoding), the results of saves on the host's threads collected.
    pub(crate) fn step(
        &mut self,
        vault: &mut Vault,
        index: &mut VaultIndex,
        now_ms: u64,
    ) -> IndexCacheStep {
        self.note_changes(index, now_ms);
        self.keeper.process_pool_results();
        self.take_events(now_ms);
        if self.slicing {
            self.keeper.on_slice(vault, index);
            self.take_events(now_ms);
        } else if self.due_at.is_some_and(|at| at <= now_ms) {
            self.due_at = None;
            self.keeper.on_due(vault, index);
            self.take_events(now_ms);
        }
        self.take_report(now_ms)
    }

    /// Writes what is not saved yet, now: only the snapshot is taken on this thread when the
    /// host lent threads (which it lets finish before the process ends); without them the file
    /// is written before this returns.
    pub(crate) fn save_if_dirty(
        &mut self,
        vault: &mut Vault,
        index: &mut VaultIndex,
        now_ms: u64,
    ) -> IndexCacheStep {
        self.note_changes(index, now_ms);
        self.keeper.process_pool_results();
        self.keeper.save_if_dirty(vault, index);
        self.take_events(now_ms);
        self.take_report(now_ms)
    }
}
