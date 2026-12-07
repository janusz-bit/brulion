//! Main-thread attachment indexer (`AttachmentIndexer` in
//! `src/app/attachments/attachmentindexer.{h,cpp}`): owns the search index, manifest coordination,
//! page LRU cache, OCR engine probe state, timers, events, and steppable [`AttachmentWorker`].

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use brulion_attachments::{
    ATTACHMENT_SCOPES, AttachmentSearch, Hit, Manifest, ManifestEntry, Page, PageSource, Prepared,
    PreparedPage, Scopes, decode_manifest, decode_record_page, encode_manifest,
};
use brulion_qt::dir_file_path;
use brulion_vault::{ChangeType, VaultChange};

use crate::cache::{PageCache, notebooks_dir, record_path};
use crate::events::{
    FileJob, IndexerEvent, IndexerState, IndexerTimer, ProgressSnapshot, StepOutcome,
    WorkerMessage, WorkerSettings,
};
use crate::helpers::{
    DEFAULT_CACHE_BYTES, format_cache_size, is_searchable_attachment, language_names,
};
use crate::host::{AttachmentHost, EngineProbe};
use crate::ocrdata::ocr_languages_for;
use crate::pdfsearch::{MatchRect, match_rects_on_page};
use crate::worker::AttachmentWorker;

/// Default startup delay passed to [`AttachmentIndexer::start`] (milliseconds).
pub const START_DELAY_MS: u64 = 3000;

/// Coalescing window for [`IndexerEvent::ContentChanged`] (milliseconds).
pub const CONTENT_COALESCE_MS: u64 = 250;

/// Debounce delay before saving the notebook's manifest (milliseconds).
pub const MANIFEST_SAVE_DELAY_MS: u64 = 2000;

/// State shared between [`AttachmentIndexer`], [`AttachmentWorker`], and [`PageLookup`]
/// (`AttachmentIndexer::Shared`).
#[derive(Debug, Default)]
pub struct SharedState {
    pub cache_dir: String,
    /// Vault path → manifest entry.
    pub manifest: Manifest,
    /// Host absolute file path → vault path.
    pub path_of_file: HashMap<String, String>,
}

fn page_of(
    shared: &Mutex<SharedState>,
    host: &dyn AttachmentHost,
    absolute_file: &str,
    size: i64,
    mtime: i64,
    page: usize,
) -> Option<Page> {
    let file = {
        let guard = shared.lock().unwrap_or_else(|p| p.into_inner());
        let path = guard.path_of_file.get(absolute_file)?;
        let entry = guard.manifest.get(path)?;
        if entry.size != size || entry.mtime != mtime || guard.cache_dir.is_empty() {
            return None;
        }
        record_path(&guard.cache_dir, &entry.hash)
    };
    let bytes = host.read_cache_file(&file)?;
    decode_record_page(&bytes, page)
}

/// Thread-safe page lookup that outlives [`AttachmentIndexer`] (`AttachmentIndexer::PageLookup`).
///
/// Used by PDF viewer search jobs running on background threads; returns `None` once the owning
/// indexer has been dropped or when the file's size/mtime no longer matches the cached record.
#[derive(Clone)]
pub struct PageLookup {
    shared: Weak<Mutex<SharedState>>,
    host: Arc<dyn AttachmentHost>,
}

impl std::fmt::Debug for PageLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageLookup")
            .field("alive", &(self.shared.strong_count() > 0))
            .finish()
    }
}

impl PageLookup {
    /// Look up 1-based `page` of `absolute_file` if the cache holds a record matching `size` and
    /// `mtime`.
    pub fn page_of_file(
        &self,
        absolute_file: &str,
        size: i64,
        mtime: i64,
        page: usize,
    ) -> Option<Page> {
        let shared = self.shared.upgrade()?;
        page_of(
            &shared,
            self.host.as_ref(),
            absolute_file,
            size,
            mtime,
            page,
        )
    }
}

/// Whole-notebook attachment text indexer (`brulion::attachsearch::AttachmentIndexer`).
pub struct AttachmentIndexer {
    host: Arc<dyn AttachmentHost>,
    attached: bool,
    cache_dir: String,
    manifest_file: String,
    search: AttachmentSearch,
    shared: Arc<Mutex<SharedState>>,
    worker: Option<AttachmentWorker>,
    generation: u64,
    started: bool,

    start_timer_active: bool,
    content_timer_active: bool,
    manifest_timer_active: bool,

    enabled: bool,
    ocr_enabled: bool,
    ocr_languages_setting: String,
    ui_language: String,
    paused: Arc<AtomicBool>,
    cache_cap: Arc<AtomicI64>,

    probe_asked: AtomicBool,
    ocr_available: bool,
    ocr_reason: String,
    ocr_engine: String,
    ocr_installed: Vec<String>,
    ocr_user_dir: String,

    state: IndexerState,
    files_total: i32,
    files_done: i32,
    current_file: String,
    current_page: i32,
    current_pages: i32,
    pages_to_recognize: i32,
    pages_recognized: i32,
    cache_bytes_used: i64,
    worker_idle: bool,

    pages: Mutex<PageCache>,
    events: Mutex<Vec<IndexerEvent>>,
}

impl std::fmt::Debug for AttachmentIndexer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentIndexer")
            .field("attached", &self.attached)
            .field("started", &self.started)
            .field("generation", &self.generation)
            .field("enabled", &self.enabled)
            .field("ocr_enabled", &self.ocr_enabled)
            .field("paused", &self.paused.load(Ordering::Relaxed))
            .field("state", &self.state())
            .field("indexed_files", &self.indexed_files())
            .field("indexed_pages", &self.indexed_pages())
            .field("cache_bytes_used", &self.cache_bytes_used)
            .field("worker_idle", &self.worker_idle)
            .finish()
    }
}

impl Drop for AttachmentIndexer {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.as_mut() {
            worker.request_stop();
        }
        if self.manifest_timer_active {
            self.save_manifest();
        }
    }
}

impl AttachmentIndexer {
    pub fn new(host: Arc<dyn AttachmentHost>) -> Self {
        let no_ocr_backend = host.ocr_backend() == "none";
        let ocr_reason = if no_ocr_backend {
            host.ocr_unavailable_reason_when_none()
        } else {
            "probing".to_owned()
        };
        AttachmentIndexer {
            host,
            attached: false,
            cache_dir: String::new(),
            manifest_file: String::new(),
            search: AttachmentSearch::new(),
            shared: Arc::new(Mutex::new(SharedState::default())),
            worker: None,
            generation: 0,
            started: false,
            start_timer_active: false,
            content_timer_active: false,
            manifest_timer_active: false,
            enabled: true,
            ocr_enabled: false,
            ocr_languages_setting: "auto".to_owned(),
            ui_language: "en".to_owned(),
            paused: Arc::new(AtomicBool::new(false)),
            cache_cap: Arc::new(AtomicI64::new(DEFAULT_CACHE_BYTES)),
            probe_asked: AtomicBool::new(no_ocr_backend),
            ocr_available: false,
            ocr_reason,
            ocr_engine: String::new(),
            ocr_installed: Vec::new(),
            ocr_user_dir: String::new(),
            state: IndexerState::Idle,
            files_total: 0,
            files_done: 0,
            current_file: String::new(),
            current_page: 0,
            current_pages: 0,
            pages_to_recognize: 0,
            pages_recognized: 0,
            cache_bytes_used: 0,
            worker_idle: true,
            pages: Mutex::new(PageCache::default()),
            events: Mutex::new(Vec::new()),
        }
    }

    fn emit(&self, event: IndexerEvent) {
        self.events
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(event);
    }

    /// Take all pending [`IndexerEvent`]s emitted since the last call, in emission order.
    pub fn take_events(&self) -> Vec<IndexerEvent> {
        let mut guard = self.events.lock().unwrap_or_else(|p| p.into_inner());
        std::mem::take(&mut *guard)
    }

    // ---- Attachment & lifecycle --------------------------------------------------------------

    /// Attach to the host's open vault with device cache directory `cache_dir` and notebook
    /// manifest path `manifest_file`. Nothing is read before [`Self::start`] fires.
    pub fn attach(&mut self, cache_dir: impl Into<String>, manifest_file: impl Into<String>) {
        self.detach();
        let cache_dir = cache_dir.into();
        let manifest_file = manifest_file.into();
        self.attached = true;
        self.cache_dir = cache_dir.clone();
        self.manifest_file = manifest_file.clone();
        self.generation += 1;
        let loaded = if !manifest_file.is_empty() {
            self.host
                .read_cache_file(&manifest_file)
                .and_then(|bytes| decode_manifest(&bytes))
        } else {
            None
        };
        {
            let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            shared.cache_dir = cache_dir;
            shared.manifest = loaded.unwrap_or_default();
            shared.path_of_file.clear();
        }
    }

    /// Detach from the current vault, stopping the worker and flushing any unsaved manifest.
    pub fn detach(&mut self) {
        self.stop_start_timer();
        self.stop_worker();
        if self.manifest_timer_active {
            self.save_manifest();
        }
        self.attached = false;
        self.started = false;
        self.generation += 1;
        self.pages.lock().unwrap_or_else(|p| p.into_inner()).clear();
        let had = self.search.file_count() > 0;
        self.search.clear();
        {
            let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            shared.manifest.clear();
            shared.path_of_file.clear();
        }
        self.files_total = 0;
        self.files_done = 0;
        self.current_page = 0;
        self.current_pages = 0;
        self.pages_to_recognize = 0;
        self.pages_recognized = 0;
        self.current_file.clear();
        self.state = IndexerState::Idle;
        self.worker_idle = true;
        if had {
            self.emit(IndexerEvent::ContentChanged);
        }
        self.emit(IndexerEvent::ProgressChanged);
        self.emit(IndexerEvent::StateChanged);
    }

    /// Schedule indexing to begin after `delay_ms` (default [`START_DELAY_MS`]).
    ///
    /// Emits [`IndexerEvent::StartTimer`] for [`IndexerTimer::Start`]; the host calls
    /// [`Self::fire_start_timer`] when it expires.
    pub fn start(&mut self, delay_ms: u64) {
        if !self.attached || self.started || self.start_timer_active {
            return;
        }
        self.start_timer_active = true;
        self.emit(IndexerEvent::StartTimer {
            timer: IndexerTimer::Start,
            delay_ms,
        });
    }

    /// Called by the host when [`IndexerTimer::Start`] expires.
    pub fn fire_start_timer(&mut self) {
        if !self.start_timer_active {
            return;
        }
        self.start_timer_active = false;
        self.started = true;
        self.queue_all();
    }

    /// Called by the host when [`IndexerTimer::Content`] expires.
    pub fn fire_content_timer(&mut self) {
        if !self.content_timer_active {
            return;
        }
        self.content_timer_active = false;
        self.emit(IndexerEvent::ContentChanged);
    }

    /// Called by the host when [`IndexerTimer::Manifest`] expires.
    pub fn fire_manifest_timer(&mut self) {
        if !self.manifest_timer_active {
            return;
        }
        self.save_manifest();
    }

    pub fn attached(&self) -> bool {
        self.attached
    }

    pub fn started(&self) -> bool {
        self.started
    }

    pub fn start_timer_active(&self) -> bool {
        self.start_timer_active
    }

    pub fn content_timer_active(&self) -> bool {
        self.content_timer_active
    }

    pub fn manifest_timer_active(&self) -> bool {
        self.manifest_timer_active
    }

    // ---- Settings ----------------------------------------------------------------------------

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled == on {
            return;
        }
        self.enabled = on;
        self.emit(IndexerEvent::SettingsChanged);
        if !on {
            self.stop_worker();
            self.pages.lock().unwrap_or_else(|p| p.into_inner()).clear();
            self.search.clear();
            self.state = IndexerState::Idle;
            self.content_touched();
        } else if self.started {
            self.queue_all();
        }
        self.emit(IndexerEvent::StateChanged);
    }

    pub fn ocr_enabled(&self) -> bool {
        self.ocr_enabled
    }

    pub fn set_ocr_enabled(&mut self, on: bool) {
        if self.ocr_enabled == on {
            return;
        }
        self.ocr_enabled = on;
        if on {
            self.probe_engine();
        }
        self.emit(IndexerEvent::SettingsChanged);
        let langs = self.ocr_languages();
        let ocr_on = on && self.ocr_available;
        if let Some(worker) = self.worker.as_mut() {
            worker.set_settings(WorkerSettings {
                ocr: ocr_on,
                languages: langs,
            });
            self.emit(IndexerEvent::WakeWorker);
        }
        if on && self.started {
            self.queue_all();
        }
    }

    pub fn ocr_languages_setting(&self) -> &str {
        &self.ocr_languages_setting
    }

    pub fn set_ocr_languages_setting(&mut self, setting: &str) {
        let trimmed = setting.trim();
        let next = if trimmed.is_empty() { "auto" } else { trimmed };
        if self.ocr_languages_setting == next {
            return;
        }
        let before = self.ocr_languages();
        self.ocr_languages_setting = next.to_owned();
        self.emit(IndexerEvent::SettingsChanged);
        let after = self.ocr_languages();
        if after != before {
            let ocr_on = self.ocr_enabled && self.ocr_available;
            if let Some(worker) = self.worker.as_mut() {
                worker.set_settings(WorkerSettings {
                    ocr: ocr_on,
                    languages: after,
                });
                self.emit(IndexerEvent::WakeWorker);
            }
            if self.ocr_enabled && self.started {
                self.queue_all();
            }
        }
    }

    pub fn ocr_languages(&self) -> String {
        ocr_languages_for(
            &self.ocr_languages_setting,
            &self.ui_language,
            &self.ocr_installed,
        )
    }

    pub fn ui_language(&self) -> &str {
        &self.ui_language
    }

    pub fn set_ui_language(&mut self, language: &str) {
        if self.ui_language == language {
            return;
        }
        let before = self.ocr_languages();
        self.ui_language = language.to_owned();
        let after = self.ocr_languages();
        if after != before {
            self.emit(IndexerEvent::SettingsChanged);
            let ocr_on = self.ocr_enabled && self.ocr_available;
            if let Some(worker) = self.worker.as_mut() {
                worker.set_settings(WorkerSettings {
                    ocr: ocr_on,
                    languages: after,
                });
                self.emit(IndexerEvent::WakeWorker);
            }
            if self.ocr_enabled && self.started {
                self.queue_all();
            }
        }
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused.load(Ordering::Acquire) == paused {
            return;
        }
        self.paused.store(paused, Ordering::Release);
        if self.worker.is_some() {
            self.emit(IndexerEvent::WakeWorker);
        }
        self.emit(IndexerEvent::StateChanged);
    }

    pub fn cache_cap(&self) -> i64 {
        self.cache_cap.load(Ordering::Acquire)
    }

    pub fn set_cache_cap(&mut self, bytes: i64) {
        self.cache_cap.store(bytes, Ordering::Release);
    }

    // ---- Capabilities & lazy OCR engine probe ------------------------------------------------

    pub fn pdf_text_available(&self) -> bool {
        self.host.pdf_text_available()
    }

    pub fn document_text_available(&self) -> bool {
        self.host.document_text_available()
    }

    fn probe_engine(&self) {
        if !self.probe_asked.swap(true, Ordering::AcqRel) {
            self.emit(IndexerEvent::ProbeOcrEngine);
        }
    }

    pub fn ocr_available(&self) -> bool {
        self.probe_engine();
        self.ocr_available
    }

    pub fn ocr_unavailable_reason(&self) -> &str {
        self.probe_engine();
        &self.ocr_reason
    }

    pub fn ocr_engine_name(&self) -> &str {
        self.probe_engine();
        &self.ocr_engine
    }

    pub fn ocr_installed_languages(&self) -> &[String] {
        self.probe_engine();
        &self.ocr_installed
    }

    pub fn ocr_user_data_dir(&self) -> &str {
        self.probe_engine();
        &self.ocr_user_dir
    }

    /// Whether the OCR library has been probed (or a probe has been requested).
    pub fn engine_asked(&self) -> bool {
        self.probe_asked.load(Ordering::Acquire)
    }

    /// Deliver the result of probing the OCR engine (`AttachmentIndexer::applyEngine`).
    pub fn apply_engine(&mut self, probe: EngineProbe) {
        self.probe_asked.store(true, Ordering::Release);
        let before = self.ocr_languages();
        self.ocr_available = probe.available;
        self.ocr_reason = probe.unavailable_reason;
        self.ocr_engine = probe.engine_name;
        self.ocr_installed = probe.installed_languages;
        self.ocr_user_dir = probe.user_data_dir;
        self.emit(IndexerEvent::EngineChanged);
        let after = self.ocr_languages();
        if after != before {
            self.emit(IndexerEvent::SettingsChanged);
        }
        let ocr_on = self.ocr_enabled && self.ocr_available;
        if let Some(worker) = self.worker.as_mut() {
            worker.set_settings(WorkerSettings {
                ocr: ocr_on,
                languages: after,
            });
            self.emit(IndexerEvent::WakeWorker);
        }
        if self.ocr_enabled && self.ocr_available && self.started {
            self.queue_all();
        }
        self.emit(IndexerEvent::StateChanged);
    }

    /// Convenience helper for synchronous / test hosts: execute [`AttachmentHost::probe_ocr_engine`]
    /// and apply its result.
    pub fn complete_probe(&mut self) {
        let probe = self.host.probe_ocr_engine();
        self.apply_engine(probe);
    }

    // ---- Progress & status -------------------------------------------------------------------

    pub fn state(&self) -> IndexerState {
        if !self.enabled {
            return IndexerState::Off;
        }
        if !self.host.pdf_text_available()
            && !self.host.document_text_available()
            && !self.ocr_available
            && self.ocr_reason != "probing"
        {
            return IndexerState::Unavailable;
        }
        if self.paused.load(Ordering::Acquire) {
            return IndexerState::Paused;
        }
        self.state
    }

    pub fn state_str(&self) -> &'static str {
        self.state().as_str()
    }

    pub fn files_total(&self) -> i32 {
        self.files_total
    }

    pub fn files_done(&self) -> i32 {
        self.files_done
    }

    pub fn current_file(&self) -> &str {
        &self.current_file
    }

    pub fn current_page(&self) -> i32 {
        self.current_page
    }

    pub fn current_pages(&self) -> i32 {
        self.current_pages
    }

    pub fn pages_to_recognize(&self) -> i32 {
        self.pages_to_recognize
    }

    pub fn pages_recognized(&self) -> i32 {
        self.pages_recognized
    }

    pub fn indexed_files(&self) -> usize {
        self.search.file_count()
    }

    pub fn indexed_pages(&self) -> usize {
        self.search.page_count()
    }

    pub fn cache_bytes(&self) -> i64 {
        self.cache_bytes_used
    }

    pub fn cache_size_text(&self) -> String {
        format_cache_size(self.cache_bytes_used, &self.ui_language)
    }

    /// Nothing waits to be read (`AttachmentIndexer::idle`).
    pub fn idle(&self) -> bool {
        !self.start_timer_active
            && self.worker.as_ref().is_none_or(|w| !w.busy())
            && self.worker_idle
    }

    pub fn revision(&self) -> u64 {
        self.search.revision()
    }

    pub fn index(&self) -> &AttachmentSearch {
        &self.search
    }

    pub fn language_names(codes: &str) -> String {
        language_names(codes)
    }

    // ---- Queries, pages, highlights ----------------------------------------------------------

    /// Search indexed attachments (`AttachmentIndexer::search`), filling excerpts from the cache.
    pub fn search(&self, query: &str, limit: usize, kinds: Scopes) -> Vec<Hit> {
        if !self.enabled {
            return Vec::new();
        }
        let lookup = |path: &str, page: usize| self.page(path, page);
        self.search.search(query, limit, kinds, Some(&lookup))
    }

    /// Search across all attachment scopes ([`ATTACHMENT_SCOPES`]).
    pub fn search_all(&self, query: &str, limit: usize) -> Vec<Hit> {
        self.search(query, limit, ATTACHMENT_SCOPES)
    }

    /// Cached page `page` (1-based) of vault-relative `path` (`AttachmentIndexer::page`).
    pub fn page(&self, path: &str, page: usize) -> Option<Page> {
        if let Some(cached) = self
            .pages
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(path, page)
        {
            return Some(cached);
        }
        let file = {
            let shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            let entry = shared.manifest.get(path)?;
            if self.cache_dir.is_empty() {
                return None;
            }
            record_path(&self.cache_dir, &entry.hash)
        };
        let bytes = self.host.read_cache_file(&file)?;
        let read = decode_record_page(&bytes, page)?;
        self.pages.lock().unwrap_or_else(|p| p.into_inner()).insert(
            path.to_owned(),
            page,
            read.clone(),
        );
        Some(read)
    }

    /// Page `page` (1-based) by absolute file path and `(size, mtime)` (`AttachmentIndexer::pageOfFile`).
    pub fn page_of_file(
        &self,
        absolute_file: &str,
        size: i64,
        mtime: i64,
        page: usize,
    ) -> Option<Page> {
        page_of(
            &self.shared,
            self.host.as_ref(),
            absolute_file,
            size,
            mtime,
            page,
        )
    }

    /// Weak handle to [`Self::page_of_file`] that safely outlives this indexer.
    pub fn page_lookup(&self) -> PageLookup {
        PageLookup {
            shared: Arc::downgrade(&self.shared),
            host: Arc::clone(&self.host),
        }
    }

    /// Highlight rectangles for `query` on 1-based `page_number` of `path`
    /// (`AttachmentIndexer::matchRects`).
    pub fn match_rects(&self, path: &str, page_number: usize, query: &str) -> Vec<MatchRect> {
        let Some(p) = self.page(path, page_number.max(1)) else {
            return Vec::new();
        };
        match_rects_on_page(&p, query)
    }

    /// OCR-recognized text of 1-based `page_number` of `path` (`AttachmentIndexer::recognizedText`).
    pub fn recognized_text(&self, path: &str, page_number: usize) -> String {
        self.page(path, page_number.max(1))
            .filter(|p| p.source == PageSource::Ocr)
            .map(|p| p.text)
            .unwrap_or_default()
    }

    // ---- Vault change handling & cache clearing ----------------------------------------------

    /// Process a batch of vault changes (`AttachmentIndexer::onVaultChanged`).
    pub fn on_vault_changed(&mut self, changes: &[VaultChange]) {
        for change in changes {
            match change.kind {
                ChangeType::Deleted => {
                    if is_searchable_attachment(&change.path) || self.search.contains(&change.path)
                    {
                        self.forget(&change.path);
                    }
                }
                ChangeType::Renamed => {
                    if !is_searchable_attachment(&change.old_path)
                        && !self.search.contains(&change.old_path)
                    {
                        self.queue(&change.path, true);
                        continue;
                    }
                    let entry = {
                        let shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
                        shared.manifest.get(&change.old_path).cloned()
                    };
                    if let Some(worker) = self.worker.as_mut() {
                        worker.drop_path(&change.old_path);
                    }
                    let searchable = is_searchable_attachment(&change.path);
                    if self.search.contains(&change.old_path) && searchable {
                        self.search.rename(&change.old_path, &change.path);
                        self.content_touched();
                    } else if self.search.contains(&change.old_path) {
                        self.search.remove(&change.old_path);
                        self.content_touched();
                    }
                    {
                        let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
                        shared.manifest.remove(&change.old_path);
                        if let Some(e) = entry
                            && searchable
                        {
                            shared.manifest.insert(change.path.clone(), e);
                        }
                        shared.path_of_file.retain(|_, v| v != &change.old_path);
                        if self.attached && searchable {
                            shared.path_of_file.insert(
                                self.host.vault_absolute_path(&change.path),
                                change.path.clone(),
                            );
                        }
                    }
                    self.save_manifest_later();
                    self.queue(&change.path, true);
                }
                ChangeType::Created | ChangeType::Modified => {
                    if is_searchable_attachment(&change.path) {
                        self.pages.lock().unwrap_or_else(|p| p.into_inner()).clear();
                        self.queue(&change.path, true);
                    }
                }
            }
        }
    }

    /// Delete every cached record and manifest on this device and re-queue the notebook
    /// (`AttachmentIndexer::clearCache`).
    pub fn clear_cache(&mut self) {
        self.stop_worker();
        self.pages.lock().unwrap_or_else(|p| p.into_inner()).clear();
        if !self.cache_dir.is_empty() {
            for info in self.host.list_cache_files(&self.cache_dir, ".bat") {
                let path = dir_file_path(&self.cache_dir, &info.name);
                self.host.remove_cache_file(&path);
            }
            let nb_dir = notebooks_dir(&self.cache_dir);
            for info in self.host.list_cache_files(&nb_dir, ".manifest") {
                let path = dir_file_path(&nb_dir, &info.name);
                self.host.remove_cache_file(&path);
            }
        }
        {
            let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            shared.manifest.clear();
            shared.path_of_file.clear();
        }
        self.generation += 1;
        self.search.clear();
        self.cache_bytes_used = 0;
        self.content_touched();
        self.emit(IndexerEvent::ContentChanged);
        self.queue_all();
    }

    // ---- Worker driving & message application ------------------------------------------------

    /// Apply one [`WorkerMessage`] produced by [`AttachmentWorker::step`].
    pub fn apply_worker_message(&mut self, msg: WorkerMessage) {
        match msg {
            WorkerMessage::ApplyFile {
                generation,
                path,
                entry,
                prepared,
            } => self.apply_file(generation, &path, entry, prepared),
            WorkerMessage::ApplyPages {
                generation,
                path,
                pages,
            } => self.apply_pages(generation, &path, pages),
            WorkerMessage::PublishPage {
                generation,
                path,
                page,
                prepared,
                read,
            } => {
                self.apply_pages(generation, &path, vec![prepared]);
                if generation == self.generation && self.enabled {
                    self.pages
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .insert(path, page, read);
                }
            }
            WorkerMessage::RecordSaved { generation, path } => {
                if generation == self.generation {
                    self.pages
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .remove_path(&path);
                }
            }
            WorkerMessage::ApplyProgress {
                generation,
                progress,
            } => self.apply_progress(generation, progress),
            WorkerMessage::CacheMeasured { generation, bytes } => {
                if generation == self.generation && self.cache_bytes_used != bytes {
                    self.cache_bytes_used = bytes;
                    self.emit(IndexerEvent::ContentChanged);
                }
            }
        }
    }

    /// Run one worker step without applying its messages yet (for hosts or tests that inspect
    /// queued messages).
    pub fn step_worker_raw(&mut self) -> (StepOutcome, Vec<WorkerMessage>) {
        let mut messages = Vec::new();
        let outcome = match self.worker.as_mut() {
            Some(worker) => worker.step(&mut messages),
            None => StepOutcome::Idle,
        };
        (outcome, messages)
    }

    /// Run one worker step and apply all resulting messages to this indexer.
    pub fn step_worker(&mut self) -> StepOutcome {
        let (outcome, messages) = self.step_worker_raw();
        for msg in messages {
            self.apply_worker_message(msg);
        }
        outcome
    }

    /// Drive the worker step-by-step until it reports [`StepOutcome::Idle`],
    /// [`StepOutcome::Waiting`], or [`StepOutcome::Stopped`].
    pub fn run_until_idle(&mut self) -> StepOutcome {
        loop {
            let outcome = self.step_worker();
            if outcome != StepOutcome::Progressed {
                return outcome;
            }
        }
    }

    /// Direct read-only access to the active worker (for diagnostics and tests).
    pub fn worker(&self) -> Option<&AttachmentWorker> {
        self.worker.as_ref()
    }

    // ---- Internal helpers --------------------------------------------------------------------

    fn queue_all(&mut self) {
        if !self.attached || !self.enabled || !self.started {
            return;
        }
        let mut jobs = Vec::new();
        let mut present = HashSet::new();
        for st in self.host.vault_files() {
            if st.is_dir || !is_searchable_attachment(&st.path) {
                continue;
            }
            present.insert(st.path.clone());
            let file = self.host.vault_absolute_path(&st.path);
            jobs.push(FileJob {
                path: st.path,
                file,
                size: st.size,
                mtime: st.mtime,
            });
        }
        let dropped = {
            let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            let before = shared.manifest.len();
            shared.manifest.retain(|path, _| present.contains(path));
            shared.manifest.len() != before
        };
        if dropped {
            self.save_manifest_later();
        }
        for path in self.search.paths() {
            if !present.contains(&path) {
                self.search.remove(&path);
            }
        }
        if jobs.is_empty() {
            return;
        }
        self.ensure_worker();
        let Some(worker) = self.worker.as_mut() else {
            return;
        };
        self.worker_idle = false;
        for job in jobs {
            worker.enqueue(job, false);
        }
        self.emit(IndexerEvent::WakeWorker);
    }

    fn queue(&mut self, path: &str, front: bool) {
        if !self.attached || !self.enabled || !self.started || !is_searchable_attachment(path) {
            return;
        }
        let Some(st) = self.host.vault_stat(path) else {
            return;
        };
        if st.is_dir || !self.host.vault_reaches(path) {
            return;
        }
        self.ensure_worker();
        let Some(worker) = self.worker.as_mut() else {
            return;
        };
        self.worker_idle = false;
        worker.enqueue(
            FileJob {
                path: path.to_owned(),
                file: self.host.vault_absolute_path(path),
                size: st.size,
                mtime: st.mtime,
            },
            front,
        );
        self.emit(IndexerEvent::WakeWorker);
    }

    fn forget(&mut self, path: &str) {
        if let Some(worker) = self.worker.as_mut() {
            worker.drop_path(path);
        }
        {
            let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            shared.manifest.remove(path);
            shared.path_of_file.retain(|_, v| v != path);
        }
        if self.search.contains(path) {
            self.search.remove(path);
            self.content_touched();
        }
        self.save_manifest_later();
    }

    fn stop_worker(&mut self) {
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        worker.request_stop();
        self.worker_idle = true;
        self.emit(IndexerEvent::StopWorker);
    }

    fn ensure_worker(&mut self) {
        if self.worker.is_some()
            || !self.attached
            || self.cache_dir.is_empty()
            || (!self.host.document_text_available()
                && !self.host.pdf_text_available()
                && !self.ocr_available)
        {
            return;
        }
        let settings = WorkerSettings {
            ocr: self.ocr_enabled && self.ocr_available,
            languages: self.ocr_languages(),
        };
        self.worker = Some(AttachmentWorker::new(
            self.generation,
            self.cache_dir.clone(),
            Arc::clone(&self.cache_cap),
            Arc::clone(&self.paused),
            Arc::clone(&self.shared),
            Arc::clone(&self.host),
            settings,
        ));
    }

    fn apply_file(
        &mut self,
        generation: u64,
        path: &str,
        entry: ManifestEntry,
        prepared: Prepared,
    ) {
        if generation != self.generation || !self.attached || !self.enabled {
            return;
        }
        let mut manifest_changed = false;
        if !entry.hash.is_empty() {
            let abs = self.host.vault_absolute_path(path);
            let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            if shared.manifest.get(path) != Some(&entry) {
                shared.manifest.insert(path.to_owned(), entry);
                manifest_changed = true;
            }
            shared.path_of_file.insert(abs, path.to_owned());
        }
        if manifest_changed {
            self.save_manifest_later();
        }
        self.search.set(prepared);
        self.content_touched();
    }

    fn apply_pages(&mut self, generation: u64, path: &str, pages: Vec<PreparedPage>) {
        if generation != self.generation || !self.enabled {
            return;
        }
        {
            let mut cache = self.pages.lock().unwrap_or_else(|p| p.into_inner());
            for page in pages {
                cache.remove(path, page.page);
                self.search.set_page(path, page);
            }
        }
        self.content_touched();
    }

    fn apply_progress(&mut self, generation: u64, p: ProgressSnapshot) {
        if generation != self.generation {
            return;
        }
        self.worker_idle = p.state == IndexerState::Idle;
        let mut progress_changed = false;
        if self.files_total != p.files_total {
            self.files_total = p.files_total;
            progress_changed = true;
        }
        if self.files_done != p.files_done {
            self.files_done = p.files_done;
            progress_changed = true;
        }
        if self.current_file != p.current_file {
            self.current_file = p.current_file;
            progress_changed = true;
        }
        if self.current_page != p.current_page {
            self.current_page = p.current_page;
            progress_changed = true;
        }
        if self.current_pages != p.current_pages {
            self.current_pages = p.current_pages;
            progress_changed = true;
        }
        if self.pages_to_recognize != p.pages_to_recognize {
            self.pages_to_recognize = p.pages_to_recognize;
            progress_changed = true;
        }
        if self.pages_recognized != p.pages_recognized {
            self.pages_recognized = p.pages_recognized;
            progress_changed = true;
        }
        let next_state = if p.state == IndexerState::Paused {
            if self.paused.load(Ordering::Acquire) {
                IndexerState::Paused
            } else {
                self.state
            }
        } else {
            p.state
        };
        let state_changed = self.state != next_state;
        self.state = next_state;
        if progress_changed {
            self.emit(IndexerEvent::ProgressChanged);
        }
        if state_changed {
            self.emit(IndexerEvent::StateChanged);
        }
    }

    fn stop_start_timer(&mut self) {
        if self.start_timer_active {
            self.start_timer_active = false;
            self.emit(IndexerEvent::StopTimer(IndexerTimer::Start));
        }
    }

    fn content_touched(&mut self) {
        if !self.content_timer_active {
            self.content_timer_active = true;
            self.emit(IndexerEvent::StartTimer {
                timer: IndexerTimer::Content,
                delay_ms: CONTENT_COALESCE_MS,
            });
        }
    }

    fn save_manifest_later(&mut self) {
        if !self.manifest_file.is_empty() {
            self.manifest_timer_active = true;
            self.emit(IndexerEvent::StartTimer {
                timer: IndexerTimer::Manifest,
                delay_ms: MANIFEST_SAVE_DELAY_MS,
            });
        }
    }

    /// Flush the notebook's manifest immediately (`AttachmentIndexer::saveManifest`).
    pub fn save_manifest(&mut self) {
        if self.manifest_timer_active {
            self.manifest_timer_active = false;
            self.emit(IndexerEvent::StopTimer(IndexerTimer::Manifest));
        }
        if self.manifest_file.is_empty() {
            return;
        }
        let bytes = {
            let shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            encode_manifest(&shared.manifest)
        };
        if !self.host.write_cache_file(&self.manifest_file, &bytes) {
            log::warn!(target: "brulion.index", "Attachment text: the manifest could not be saved");
        }
    }
}
