//! `IndexLoader` (`indexloader.h`) — opens a notebook's index fast without stalling its thread:
//! reads, decodes and parses the notes on the host's worker threads (or takes them from the index
//! cache, `brulion_index::indexcache`), and merges the notes into the [`VaultIndex`] on the
//! owner's thread a slice at a time ([`IndexLoader::step`]). docs/PERFORMANCE.md (L1, L2).
//!
//! # The host's part (R7)
//!
//! The core starts no thread: a [`WorkerPool`] lends them (the default pool has none: everything
//! runs on the calling thread, a slice at a time — WebAssembly). The jobs are plain closures the
//! pool runs; they share an `Arc` of the loader's queue (a `Mutex` and condition variables, as the
//! C++'s), and tell the owner that results are ready through the [`Waker`] of
//! [`LoaderOptions::results_ready`] (the C++'s queued `resultsReady()`). The vault and the index
//! are lent to each call of the owner (`start`, `step`, `finish`), touched on the owner's thread
//! only; the workers run pure functions on values they own. A cancelled loader (dropped) lets a
//! worker finish its current file and never waits for it.
//!
//! Notes are merged attachments first (cheap), then the journals folder newest first, then the
//! rest by path; the recency of every note ([`VaultIndex::reserve_sequence`]) follows the path
//! order whatever the merge order. A note the vault reports changed while loading must go to
//! [`IndexLoader::forget`] before the caller indexes the file itself (a worker's older read of it
//! is dropped).
//!
//! # Differences from the C++
//!
//! * The full-text index of a threaded load is assembled on the owner's thread at the end of the
//!   load (the workers prepare each document; the C++ had one more thread build the index): the
//!   cache's section is decoded in slices, the new documents set on it, the whole adopted by
//!   [`VaultIndex::adopt_search`]. The index's own background upkeep after the load
//!   (`set_search_worker`) is the host's ([`crate::SearchPump`]).
//! * Time budgets are `out_of_time` callbacks (as `brulion-index`'s steps); `elapsed_ms` is read
//!   from the vault's file system clock.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use brulion_index::indexcache::{Identity, Reader, content_key};
use brulion_index::search::{
    Document, FORMAT_VERSION as SEARCH_FORMAT_VERSION, SearchDecoder, SearchIndex,
};
use brulion_index::{Links, PreparedNote, VaultIndex, is_indexable, reads_text};
use brulion_markdown::VaultConfig as DialectConfig;
use brulion_util::paths;
use brulion_vault::{DetachedRead, FileStat, Vault, VaultFs, VaultPath, sort_paths};
use jiff::tz::TimeZone;

use crate::pool::{Waker, WorkerPool};

/// What an index cache's identity holds of the program that wrote it
/// ([`LoaderOptions::app_version`], `KeeperPolicy::app_version`): its version and the time zone
/// the notes were parsed in — `:LOGBOOK:` clocks are measured in local time, so a parse made in
/// another zone is not this one's. The app and brulion-cli both name themselves so, and each
/// reads the cache file the other wrote in the device state folder they share.
pub fn index_cache_app_identity(app_version: &str, zone: &TimeZone) -> String {
    let zone_name = match zone.iana_name() {
        Some(name) => name.to_owned(),
        None => zone
            .to_fixed_offset()
            .map_or_else(|_| "local".to_owned(), |offset| offset.to_string()),
    };
    format!("{app_version} {zone_name}")
}

/// Options of an [`IndexLoader`] (`IndexLoader::Options`).
#[derive(Clone)]
pub struct LoaderOptions {
    /// Index cache to read (`indexcache`); "" = none.
    pub cache_path: String,
    /// Merged first, newest first (the journals folder).
    pub first_folder: String,
    /// Prepared notes waiting for a merge before workers pause.
    pub max_pending: usize,
    pub max_pending_bytes: i64,
    /// What the cache's identity holds besides the settings: the Unicode tables' version (the
    /// C++'s `qVersion()`) and the app's version. A cache written with other ones is not used.
    pub qt_version: String,
    pub app_version: String,
    /// Told on a pool thread when results are ready for [`IndexLoader::step`] (once per
    /// empty → non-empty).
    pub results_ready: Option<Waker>,
}

impl Default for LoaderOptions {
    fn default() -> Self {
        Self {
            cache_path: String::new(),
            first_folder: String::new(),
            max_pending: 256,
            max_pending_bytes: 64 << 20,
            qt_version: String::new(),
            app_version: String::new(),
            results_ready: None,
        }
    }
}

impl std::fmt::Debug for LoaderOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoaderOptions")
            .field("cache_path", &self.cache_path)
            .field("first_folder", &self.first_folder)
            .finish_non_exhaustive()
    }
}

/// How a load went (`IndexLoader::Stats`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderStats {
    /// Files to index (notes + attachments).
    pub total: usize,
    /// Of them in the index.
    pub merged: usize,
    /// Notes taken from the index cache (no parsing).
    pub from_cache: usize,
    /// Notes parsed.
    pub parsed: usize,
    pub attachments: usize,
    /// Results dropped: the file changed meanwhile ([`IndexLoader::forget`]).
    pub dropped: usize,
    /// Worker reads that failed (read again on the owner's thread).
    pub read_failed: usize,
    /// Cache records that failed validation (parsed instead).
    pub records_rejected: usize,
    pub workers: usize,
    /// "none" (no cache path), "used", "absent", "disabled", "invalid: <reason>".
    pub cache: String,
    /// The full-text index started from the cache's.
    pub search_from_cache: bool,
    /// From `start()` to the last merge.
    pub elapsed_ms: i64,
}

impl Default for LoaderStats {
    fn default() -> Self {
        Self {
            total: 0,
            merged: 0,
            from_cache: 0,
            parsed: 0,
            attachments: 0,
            dropped: 0,
            read_failed: 0,
            records_rejected: 0,
            workers: 0,
            cache: "none".into(),
            search_from_cache: false,
            elapsed_ms: 0,
        }
    }
}

/// What [`IndexLoader::step`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoaderStep {
    /// Every file merged.
    Done,
    /// More to merge now.
    More,
    /// Nothing ready yet: the waker follows.
    Waiting,
}

/// The loader's signals, taken with [`IndexLoader::take_events`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoaderEvent {
    /// Every file merged (from `step` or `finish`).
    Finished,
}

/// A note to load.
struct Item {
    path: VaultPath,
    /// `Vault::absolute_path`, taken on the owner's thread.
    absolute: String,
    /// `VaultIndex::reserve_sequence` base + position in path order.
    sequence: u64,
}

/// A note read and prepared by a worker (or by the owner itself).
struct LoadResult {
    item: usize,
    read: DetachedRead,
    prepared: Option<PreparedNote>,
    from_cache: bool,
    /// Memory held while it waits (back-pressure).
    bytes: i64,
    /// The note's full-text document for the index built at the end of a threaded load.
    document: Option<(Document, u64)>,
}

#[derive(Default)]
struct Locked {
    results: VecDeque<LoadResult>,
    /// Notes workers are reading and preparing (count against `max_pending`).
    in_flight: usize,
    /// Results the owner took and has not released yet.
    held: usize,
    /// Of `results` and the held ones.
    pending_bytes: i64,
    max_pending: usize,
    max_pending_bytes: i64,
    cancelled: bool,
    /// A wake-up for the owner is on its way.
    posted: bool,
    waker: Option<Waker>,
    config: DialectConfig,
    // The index cache (opened by the first job that needs it, or inline).
    cache_path: String,
    cache_identity: Option<Identity>,
    cache_config: DialectConfig,
    cache_opening: bool,
    cache_opened: bool,
    cache: Option<Arc<Reader>>,
    cache_status: String,
    records_rejected: usize,
    search_from_cache: bool,
    build_search: bool,
}

/// State shared by the loader and its jobs (each job holds it: a cancelled loader may go away
/// while a worker finishes its current file).
struct Shared {
    /// Notes in merge order; never changed after `start`.
    items: Vec<Item>,
    next: AtomicUsize,
    fs: Arc<dyn VaultFs>,
    zone: TimeZone,
    state: Mutex<Locked>,
    /// Space for results, cancellation.
    workers_cv: Condvar,
    /// A result.
    owner_cv: Condvar,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Locked> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wake the owner (once until it looked). Call with the lock held; the waker runs after it.
    fn post(locked: &mut Locked) -> Option<Waker> {
        if locked.cancelled || locked.posted {
            return None;
        }
        let waker = locked.waker.clone()?;
        locked.posted = true;
        Some(waker)
    }

    /// Open the index cache once (the first caller does it, the others wait for it); whether the
    /// full-text index comes from it.
    fn ensure_cache(&self) -> bool {
        let (path, identity) = {
            let mut s = self.lock();
            if s.cache_opened || s.cache_path.is_empty() {
                return s.search_from_cache;
            }
            if s.cache_opening {
                while !s.cache_opened && !s.cancelled {
                    s = self.workers_cv.wait(s).unwrap_or_else(|e| e.into_inner());
                }
                return s.search_from_cache;
            }
            s.cache_opening = true;
            (s.cache_path.clone(), s.cache_identity.clone())
        };
        let mut reader: Option<Arc<Reader>> = None;
        let status = match self.fs.metadata(&path) {
            None => "absent".to_owned(),
            Some(meta) if !meta.exists() => "absent".to_owned(),
            Some(meta) if !meta.is_file() => "invalid: cannot read".to_owned(),
            Some(_) => match self.fs.read(&path, 1 << 40) {
                Ok(Some(bytes)) => match identity {
                    Some(identity) => match Reader::open(bytes, &identity) {
                        Ok(r) => {
                            reader = Some(r);
                            "used".to_owned()
                        }
                        Err(why) => format!("invalid: {why}"),
                    },
                    None => "invalid: no identity".to_owned(),
                },
                _ => "invalid: cannot read".to_owned(),
            },
        };
        let mut s = self.lock();
        s.search_from_cache = reader.as_ref().is_some_and(|r| r.has_search());
        s.cache = reader;
        s.cache_status = status;
        s.cache_opened = true;
        self.workers_cv.notify_all();
        s.search_from_cache
    }

    /// The note of `item` from the cache, when it has a valid record for the text `read` holds.
    fn cached_note(
        &self,
        item: &Item,
        read: &DetachedRead,
    ) -> Option<(brulion_markdown::ParsedNote, u64)> {
        let (cache, config) = {
            let s = self.lock();
            (s.cache.clone(), s.cache_config.clone())
        };
        // (A canvas's record holds its cards' text, never the file's: parsed again, it is cheap.)
        let cache = cache.filter(|_| paths::is_markdown(&item.path))?;
        let record = cache.find(&item.path)?;
        if record.length <= 0
            || usize::try_from(record.file_size).ok() != Some(read.bytes.len())
            || record.content_key != content_key(&read.text)
        {
            return None;
        }
        let note = cache.decode_note(record, &item.path, &read.text, &config);
        if note.is_none() {
            self.lock().records_rejected += 1;
        }
        // (The record's key is the text's: compared above.)
        note.map(|note| (note, record.content_key))
    }

    /// Read and prepare note `i` (pure apart from reading the file).
    fn process(&self, i: usize, config: &DialectConfig) -> LoadResult {
        let search_from_cache = self.ensure_cache();
        let item = &self.items[i];
        let read = Vault::read_detached(self.fs.as_ref(), &item.path, &item.absolute);
        let mut result = LoadResult {
            item: i,
            prepared: None,
            from_cache: false,
            bytes: 0,
            document: None,
            read,
        };
        if result.read.ok {
            let build_search = self.lock().build_search;
            let cached = self.cached_note(item, &result.read);
            let prepared = match cached {
                Some((note, content_key)) => {
                    // Prepared with the config the cache was written for: a config changed since
                    // makes update_prepared parse it again.
                    let cache_config = self.lock().cache_config.clone();
                    result.from_cache = true;
                    // The entry shares the text just read (the decoded blocks point into it)
                    // and takes the key compared with the record's.
                    VaultIndex::prepare_cached(
                        &item.path,
                        &result.read.text,
                        content_key,
                        note,
                        &cache_config,
                    )
                }
                None => VaultIndex::prepare(&item.path, &result.read.text, config, &self.zone),
            };
            // Documents of notes from the cache come with its search section (if it has one).
            if build_search
                && (!result.from_cache || !search_from_cache)
                && let Some(note) = prepared.note()
            {
                // (The text the index keeps: a canvas's cards, not its JSON.)
                result.document = Some((
                    SearchIndex::prepare(&note.title, &note.aliases, prepared.text()),
                    prepared.content_key(),
                ));
            }
            result.prepared = Some(prepared);
        }
        // (The prepared note's planned links too: a few hundred bytes each.)
        let links = result
            .prepared
            .as_ref()
            .and_then(PreparedNote::note)
            .map_or(0, |n| n.links.len());
        result.bytes = i64::try_from(
            result.read.bytes.len() + 2 * result.read.text.len() + 1024 + 512 * links,
        )
        .unwrap_or(i64::MAX);
        result
    }

    fn run_worker(self: &Arc<Self>) {
        loop {
            let i = self.next.fetch_add(1, Ordering::SeqCst);
            if i >= self.items.len() {
                break;
            }
            let config = {
                let mut s = self.lock();
                while !s.cancelled
                    && !(s.results.len() + s.held + s.in_flight < s.max_pending
                        && s.pending_bytes < s.max_pending_bytes)
                {
                    s = self.workers_cv.wait(s).unwrap_or_else(|e| e.into_inner());
                }
                if s.cancelled {
                    return;
                }
                s.in_flight += 1;
                s.config.clone()
            };
            let result = self.process(i, &config);
            let waker = {
                let mut s = self.lock();
                s.in_flight -= 1;
                if s.cancelled {
                    return;
                }
                s.pending_bytes += result.bytes;
                s.results.push_back(result);
                let waker = Self::post(&mut s);
                self.owner_cv.notify_all();
                waker
            };
            if let Some(waker) = waker {
                waker();
            }
        }
    }
}

/// The index loader (see the module's comment).
pub struct IndexLoader {
    pool: WorkerPool,
    options: LoaderOptions,
    shared: Option<Arc<Shared>>,
    /// Results taken from the workers' queue in one go ([`Self::refill`]), merged one by one: the
    /// owner locks the queue and wakes the workers once per batch, not once per note.
    ready: VecDeque<LoadResult>,
    /// Results of the batch merged since the last refill.
    released: usize,
    released_bytes: i64,
    started: bool,
    done: bool,
    search_adopted: bool,
    /// Decoding the cache's full-text index in steps, after the notes.
    search_decoder: Option<SearchDecoder>,
    search_decoder_set: bool,
    /// The documents of a threaded load, set on the cache's index (or a new one) at the end.
    documents: Vec<(String, Document, u64)>,
    attachments: Vec<VaultPath>,
    next_attachment: usize,
    merged_notes: usize,
    forgotten: HashSet<VaultPath>,
    stats: LoaderStats,
    started_ns: u64,
    events: Vec<LoaderEvent>,
}

impl std::fmt::Debug for IndexLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndexLoader")
            .field("started", &self.started)
            .field("done", &self.done)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl IndexLoader {
    pub fn new(pool: WorkerPool, options: LoaderOptions) -> Self {
        let workers = if pool.is_inline() { 0 } else { pool.threads };
        Self {
            pool,
            options,
            shared: None,
            ready: VecDeque::new(),
            released: 0,
            released_bytes: 0,
            started: false,
            done: false,
            search_adopted: false,
            search_decoder: None,
            search_decoder_set: false,
            documents: Vec::new(),
            attachments: Vec::new(),
            next_attachment: 0,
            merged_notes: 0,
            forgotten: HashSet::new(),
            stats: LoaderStats {
                workers,
                ..LoaderStats::default()
            },
            started_ns: 0,
            events: Vec::new(),
        }
    }

    fn threaded(&self) -> bool {
        !self.pool.is_inline()
    }

    fn note_count(&self) -> usize {
        self.shared.as_ref().map_or(0, |s| s.items.len())
    }

    fn notes_merged(&self) -> bool {
        self.merged_notes >= self.note_count()
    }

    fn elapsed_ms(&self, vault: &Vault) -> i64 {
        let ns = vault.fs().monotonic_ns().saturating_sub(self.started_ns);
        i64::try_from(ns / 1_000_000).unwrap_or(i64::MAX)
    }

    /// Start loading `files` (`Vault::files`). Nothing happens the second time.
    pub fn start(&mut self, vault: &mut Vault, index: &mut VaultIndex, files: &[FileStat]) {
        if self.started {
            return;
        }
        self.started = true;
        self.started_ns = vault.fs().monotonic_ns();
        let mut notes: Vec<VaultPath> = Vec::new();
        for f in files {
            if f.is_dir || !is_indexable(&f.path) {
                continue;
            }
            if reads_text(&f.path) {
                notes.push(f.path.clone()); // notes and canvases
            } else {
                self.attachments.push(f.path.clone());
            }
        }
        sort_paths(&mut notes);
        let base = index.reserve_sequence(notes.len());
        // Merge order: the first folder (journals) newest first, then the rest by path.
        let first = if self.options.first_folder.is_empty() {
            String::new()
        } else {
            format!("{}/", self.options.first_folder)
        };
        let mut first_items: Vec<Item> = Vec::new();
        let mut rest: Vec<Item> = Vec::new();
        for (i, path) in notes.iter().enumerate() {
            let item = Item {
                path: path.clone(),
                absolute: vault.absolute_path(path),
                sequence: base + i as u64,
            };
            if !first.is_empty() && path.starts_with(&first) {
                first_items.push(item);
            } else {
                rest.push(item);
            }
        }
        first_items.reverse();
        first_items.extend(rest);
        let items = first_items;
        let identity = Identity::current(
            index.config(),
            vault.id(),
            SEARCH_FORMAT_VERSION,
            &self.options.qt_version,
            &self.options.app_version,
        );
        let mut locked = Locked {
            max_pending: self.options.max_pending.max(1),
            max_pending_bytes: self.options.max_pending_bytes.max(1),
            config: index.config().clone(),
            cache_path: self.options.cache_path.clone(),
            cache_identity: Some(identity),
            cache_config: index.config().clone(),
            cache_status: "none".into(),
            waker: self.options.results_ready.clone(),
            ..Locked::default()
        };
        if items.is_empty() {
            locked.cache_path.clear(); // nothing to take from it
        }
        self.stats.total = items.len() + self.attachments.len();
        self.stats.attachments = self.attachments.len();
        let threaded = self.threaded() && !items.is_empty();
        if threaded {
            locked.build_search = true;
            index.set_search_built_elsewhere(true);
        }
        let count = items.len();
        let shared = Arc::new(Shared {
            items,
            next: AtomicUsize::new(0),
            fs: vault.fs(),
            zone: index.time_zone().clone(),
            state: Mutex::new(locked),
            workers_cv: Condvar::new(),
            owner_cv: Condvar::new(),
        });
        self.shared = Some(shared.clone());
        if threaded {
            for _ in 0..self.pool.threads.min(count) {
                let shared = shared.clone();
                self.pool.run(Box::new(move || shared.run_worker()));
            }
        }
        self.check_done(vault, index); // nothing to load: done at once
    }

    /// Merge what is ready until `out_of_time()` says so (inline: also read and parse).
    pub fn step(
        &mut self,
        vault: &mut Vault,
        index: &mut VaultIndex,
        out_of_time: &mut dyn FnMut() -> bool,
    ) -> LoaderStep {
        if !self.started || self.done {
            return LoaderStep::Done;
        }
        index.begin_batch(Links::AtEnd); // (each link resolved once)
        self.merge_attachments(index, Some(&mut *out_of_time));
        self.merge_notes_within(vault, index, out_of_time);
        if self.notes_merged() {
            self.setup_search(index);
            self.search_step(index, out_of_time);
        }
        index.end_batch(Links::AtEnd);
        self.check_done(vault, index);
        if self.done {
            return LoaderStep::Done;
        }
        if !self.threaded()
            || self.next_attachment < self.attachments.len()
            || !self.ready.is_empty()
        {
            return LoaderStep::More;
        }
        // A batch merged to its end when the time was up: its space goes back to the workers
        // now, or they would wait for it while this waits for them.
        if let Some(shared) = self.shared.clone() {
            let mut s = shared.lock();
            self.release_locked(&shared, &mut s);
            if s.results.is_empty() {
                return LoaderStep::Waiting;
            }
        }
        LoaderStep::More
    }

    /// Everything now: blocks, and this thread takes unstarted files itself. A no-op once done.
    pub fn finish(&mut self, vault: &mut Vault, index: &mut VaultIndex) {
        if !self.started || self.done {
            return;
        }
        index.begin_batch(Links::AtEnd);
        self.merge_attachments(index, None);
        self.merge_all_notes(vault, index);
        self.setup_search(index);
        self.search_step(index, &mut || false);
        index.end_batch(Links::AtEnd);
        self.check_done(vault, index);
    }

    /// A pending or late result for `path` is dropped (the caller indexes the file itself).
    pub fn forget(&mut self, path: &str) {
        if !path.is_empty() {
            self.forgotten.insert(path.to_owned());
        }
    }

    /// The vault's config changed: notes prepared with the old one are parsed again at the merge.
    pub fn config_changed(&mut self, index: &VaultIndex) {
        if let Some(shared) = &self.shared {
            shared.lock().config = index.config().clone();
        }
    }

    /// Every file merged (the full-text index of a threaded load is adopted with it).
    pub fn is_done(&self) -> bool {
        self.done || !self.started
    }

    /// Share of the files merged, 0…1.
    pub fn progress(&self) -> f64 {
        if self.done || self.stats.total == 0 {
            return 1.0;
        }
        (self.stats.merged as f64 / self.stats.total as f64).clamp(0.0, 1.0)
    }

    pub fn stats(&self, vault: &Vault) -> LoaderStats {
        let mut out = self.stats.clone();
        if self.started && !self.done {
            out.elapsed_ms = self.elapsed_ms(vault);
        }
        out
    }

    /// Notes prepared by the workers and waiting for a merge (tests: the back-pressure).
    pub fn pending_results(&self) -> usize {
        self.shared
            .as_ref()
            .map_or(0, |s| s.lock().results.len() + self.ready.len())
    }

    /// The signals since the last call.
    pub fn take_events(&mut self) -> Vec<LoaderEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- owner's thread ----------------------------------------------------------------------------

    /// The workers told the owner (the waker's turn on the owner's thread): the C++'s `onPosted`.
    /// Returns whether results are waiting (the host then calls [`Self::step`]).
    pub fn on_posted(&mut self) -> bool {
        let Some(shared) = &self.shared else {
            return false;
        };
        let mut s = shared.lock();
        s.posted = false;
        !s.results.is_empty()
    }

    fn pop(&mut self) -> Option<LoadResult> {
        if self.ready.is_empty() {
            self.refill();
        }
        let r = self.ready.pop_front()?;
        self.released += 1;
        self.released_bytes += r.bytes;
        Some(r)
    }

    /// Give the merged results' space back to the workers (they may be waiting for it). Call
    /// with the lock held.
    fn release_locked(&mut self, shared: &Shared, s: &mut Locked) {
        if self.released == 0 {
            return;
        }
        s.held = s.held.saturating_sub(self.released);
        s.pending_bytes -= self.released_bytes;
        self.released = 0;
        self.released_bytes = 0;
        shared.workers_cv.notify_all();
    }

    /// Release the merged results of the last batch and take every result that is ready.
    fn refill(&mut self) {
        let Some(shared) = self.shared.clone() else {
            return;
        };
        let mut s = shared.lock();
        self.release_locked(&shared, &mut s);
        if s.results.is_empty() {
            s.posted = false; // the next result wakes the owner again
        } else {
            s.held += s.results.len();
            std::mem::swap(&mut self.ready, &mut s.results); // (`ready` is empty)
        }
    }

    fn merge(&mut self, vault: &mut Vault, index: &mut VaultIndex, r: LoadResult) {
        let Some(shared) = self.shared.clone() else {
            return;
        };
        let item = &shared.items[r.item];
        self.merged_notes += 1;
        self.stats.merged += 1;
        if self.forgotten.contains(&item.path) {
            self.stats.dropped += 1;
            return;
        }
        if !r.read.ok {
            // Re-spelled since the scan (NFC <-> NFD), unreadable, gone: read_text resolves the
            // spelling and does the vault's bookkeeping of a failure.
            self.stats.read_failed += 1;
            if let Some(content) = vault.read_text(&item.path) {
                let prepared =
                    VaultIndex::prepare(&item.path, &content, index.config(), index.time_zone());
                index.update_prepared(prepared, Some(item.sequence));
                self.stats.parsed += 1;
            }
            return;
        }
        vault.adopt_read(&r.read);
        if let Some(prepared) = r.prepared {
            index.update_prepared(prepared, Some(item.sequence));
        }
        if let Some((document, key)) = r.document {
            self.documents.push((item.path.clone(), document, key));
        }
        if r.from_cache {
            self.stats.from_cache += 1;
        } else {
            self.stats.parsed += 1;
        }
    }

    /// Merge attachments until `out_of_time()` says so (`None`: all), at least one.
    fn merge_attachments(
        &mut self,
        index: &mut VaultIndex,
        mut out_of_time: Option<&mut dyn FnMut() -> bool>,
    ) {
        while self.next_attachment < self.attachments.len() {
            let path = self.attachments[self.next_attachment].clone();
            self.next_attachment += 1;
            self.stats.merged += 1;
            if !self.forgotten.contains(&path) {
                index.update(&path, "");
            }
            if let Some(over) = out_of_time.as_deref_mut()
                && over()
            {
                return;
            }
        }
    }

    /// `step`'s merging: at least one note, then until the time is up (or the workers are behind).
    fn merge_notes_within(
        &mut self,
        vault: &mut Vault,
        index: &mut VaultIndex,
        out_of_time: &mut dyn FnMut() -> bool,
    ) {
        while !self.notes_merged() {
            if out_of_time() && self.next_attachment < self.attachments.len() {
                break;
            }
            if let Some(r) = self.pop() {
                self.merge(vault, index, r);
            } else if self.threaded() {
                break; // the workers are on it: the waker follows
            } else {
                let Some(shared) = self.shared.clone() else {
                    break;
                };
                let i = shared.next.fetch_add(1, Ordering::SeqCst);
                if i >= self.note_count() {
                    break;
                }
                let config = index.config().clone();
                let r = shared.process(i, &config);
                self.merge(vault, index, r);
                self.setup_search(index);
            }
            if out_of_time() {
                break;
            }
        }
    }

    /// `finish`'s merging: every note — a result, else an unstarted note, else wait for one a
    /// worker is on.
    fn merge_all_notes(&mut self, vault: &mut Vault, index: &mut VaultIndex) {
        let Some(shared) = self.shared.clone() else {
            return;
        };
        while !self.notes_merged() {
            if let Some(r) = self.pop() {
                self.merge(vault, index, r);
                continue;
            }
            let i = shared.next.fetch_add(1, Ordering::SeqCst);
            if i < self.note_count() {
                let config = index.config().clone();
                let r = shared.process(i, &config);
                self.merge(vault, index, r);
                continue;
            }
            let mut s = shared.lock();
            while s.results.is_empty() && !s.cancelled {
                s = shared.owner_cv.wait(s).unwrap_or_else(|e| e.into_inner());
            }
        }
    }

    /// Once the notes are in (and the cache is open): the cache's full-text index is decoded in
    /// steps, the documents of the notes parsed since set on it, the whole adopted.
    fn setup_search(&mut self, index: &mut VaultIndex) {
        if self.search_decoder_set || !self.notes_merged() && self.threaded() {
            return;
        }
        let Some(shared) = self.shared.clone() else {
            return;
        };
        let s = shared.lock();
        if !s.cache_path.is_empty() && !s.cache_opened {
            return; // not opened yet
        }
        self.search_decoder_set = true;
        let body = s
            .cache
            .as_ref()
            .filter(|_| s.search_from_cache)
            .and_then(|c| c.search_body().map(<[u8]>::to_vec));
        let threaded_build = s.build_search;
        drop(s);
        if let Some(body) = body {
            let len = body.len();
            self.search_decoder = Some(SearchDecoder::new(Arc::from(body), 0..len));
            index.set_search_built_elsewhere(true);
        } else if threaded_build {
            self.search_decoder = None;
        }
    }

    /// Whether a full-text index is still to be adopted.
    fn search_pending(&self) -> bool {
        if self.search_adopted {
            return false;
        }
        let build = self.shared.as_ref().is_some_and(|s| s.lock().build_search);
        build || self.search_decoder.is_some()
    }

    /// Decode the cache's full-text index until `out_of_time()` says so and adopt it (with the
    /// documents the workers prepared) when it is whole.
    fn search_step(&mut self, index: &mut VaultIndex, out_of_time: &mut dyn FnMut() -> bool) {
        if !self.notes_merged() || !self.search_pending() {
            return;
        }
        let mut built = match self.search_decoder.as_mut() {
            Some(decoder) => {
                if !decoder.step(out_of_time) {
                    return;
                }
                // (Empty when it failed: everything is rebuilt.)
                decoder.take()
            }
            None => SearchIndex::default(),
        };
        self.search_decoder = None;
        for (path, document, key) in std::mem::take(&mut self.documents) {
            built.set_document(&path, document, key);
        }
        self.search_adopted = true;
        index.adopt_search(built);
    }

    fn check_done(&mut self, vault: &mut Vault, index: &mut VaultIndex) {
        if self.done
            || self.next_attachment < self.attachments.len()
            || !self.notes_merged()
            || self.search_decoder.is_some()
        {
            return;
        }
        // (A threaded load without a cache's search section adopts the documents it made now.)
        if !self.search_adopted && self.search_pending() {
            self.search_step(index, &mut || false);
        }
        self.done = true;
        self.stats.elapsed_ms = self.elapsed_ms(vault);
        if let Some(shared) = &self.shared {
            let mut s = shared.lock();
            self.stats.cache = s.cache_status.clone();
            self.stats.records_rejected = s.records_rejected;
            self.stats.search_from_cache = s.search_from_cache;
            s.cache = None; // its bytes are not needed any more
        }
        self.events.push(LoaderEvent::Finished);
    }
}

impl Drop for IndexLoader {
    /// Cancels: the workers stop after their current file (never waits for them).
    fn drop(&mut self) {
        if let Some(shared) = &self.shared {
            {
                let mut s = shared.lock();
                s.cancelled = true;
                s.waker = None;
            }
            shared.workers_cv.notify_all();
            shared.owner_cv.notify_all();
        }
    }
}
