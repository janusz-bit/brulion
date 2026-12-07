//! `semanticsearch.{h,cpp}`: background semantic-search indexing and query embedding controller
//! (`SemanticSearch`).
//!
//! Manages the embedding model download, state machine (`unavailable` / `off` / `noModel` / `idle`
//! / `loading` / `indexing` / `ready` / `failed`), [`brulion_index::VaultIndex`] reconciliation
//! and incremental batching, calibration, a 32-entry query-vector LRU cache, and serialized
//! [`PendingWrite`] flushes on detach or disable.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_ai::local::LocalModel;
use brulion_ai::localfiles::{FileTransport, FilesEvent, LocalModelFiles, TransferId};
use brulion_host::Clock;
use brulion_index::VaultIndex;
use brulion_qt::simplified;
use brulion_semantic::calibration::{Calibration, Vector};
use brulion_semantic::chunker::Chunk;
use brulion_semantic::models::{index_file_name, query_mean_of, semantic_models};
use brulion_semantic::notes::{diff_index, note_chunks, note_key};
use brulion_semantic::runner::{Options as RunnerOptions, SemanticRunner, has_semantic_runner};
use brulion_semantic::vectorindex::VectorIndex;
use brulion_tr::tr;
use brulion_util::paths::page_title;
use jiff::civil::Date;

use crate::types::format_data_size;

/// Maximum notes per embedding batch (`MaxBatchNotes`).
pub const MAX_BATCH_NOTES: usize = 16;
/// Maximum note characters per embedding batch (`MaxBatchChars`).
pub const MAX_BATCH_CHARS: usize = 8000;
/// Maximum cached query vectors (`KeptQueries`).
pub const KEPT_QUERIES: usize = 32;
/// Interval between periodic index saves during a long build (`SaveEveryMs`).
pub const SAVE_EVERY_MS: u64 = 60_000;
/// Coalescing interval for `ContentChanged` notifications while indexing (`ContentEveryMs`).
pub const CONTENT_EVERY_MS: u64 = 3_000;
/// Default delay after attach/start before loading the vector index (`startDelayMs`).
pub const DEFAULT_START_DELAY_MS: u64 = 3_000;
/// Default debounce after a vault change before incremental reconciliation (`changeDelayMs`).
pub const DEFAULT_CHANGE_DELAY_MS: u64 = 1_500;
/// Default idle timeout before releasing the embedding model from memory (`idleMs`).
pub const DEFAULT_IDLE_MS: u64 = 5 * 60 * 1000;

/// Opens a [`SemanticRunner`] for `options`.
pub type SemanticOpener =
    Arc<dyn Fn(&RunnerOptions) -> Result<Box<dyn SemanticRunner>, String> + Send + Sync>;
/// Optional synchronization hook invoked before a queued index write flushes.
pub type HookFn = Arc<dyn Fn() + Send + Sync>;

/// Settings callbacks (`setting` / `setSetting` in `SemanticSearch::Options`).
pub type SettingReadFn = Rc<dyn Fn(&str, bool) -> bool>;
pub type SettingWriteFn = Rc<dyn Fn(&str, bool)>;

/// Configuration options for [`SemanticSearch`] (`SemanticSearch::Options`).
pub struct SemanticOptions {
    pub folder: String,
    pub cache_dir: String,
    pub plugin_dirs: Vec<String>,
    pub models: Vec<LocalModel>,
    pub open: Option<SemanticOpener>,
    pub idle_ms: u64,
    pub start_delay_ms: u64,
    pub change_delay_ms: u64,
    pub before_queued_write: Option<HookFn>,
    pub setting: Option<SettingReadFn>,
    pub set_setting: Option<SettingWriteFn>,
}

impl std::fmt::Debug for SemanticOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SemanticOptions")
            .field("folder", &self.folder)
            .field("cache_dir", &self.cache_dir)
            .field("idle_ms", &self.idle_ms)
            .field("start_delay_ms", &self.start_delay_ms)
            .field("change_delay_ms", &self.change_delay_ms)
            .finish_non_exhaustive()
    }
}

impl Default for SemanticOptions {
    fn default() -> Self {
        Self {
            folder: String::new(),
            cache_dir: String::new(),
            plugin_dirs: Vec::new(),
            models: Vec::new(),
            open: None,
            idle_ms: DEFAULT_IDLE_MS,
            start_delay_ms: DEFAULT_START_DELAY_MS,
            change_delay_ms: DEFAULT_CHANGE_DELAY_MS,
            before_queued_write: None,
            setting: None,
            set_setting: None,
        }
    }
}

/// Events emitted by [`SemanticSearch`] (the C++ signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticEvent {
    Configured,
    ModelChanged,
    DownloadChanged,
    EnabledChanged,
    StateChanged,
    ProgressChanged,
    ContentChanged,
    QueryReady(String),
}

/// One note snapshot queued for embedding (`SemanticBatch::Note`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchNote {
    pub id: String,
    pub title: String,
    pub content: String,
    pub key: u64,
}

impl BatchNote {
    /// Reads the current snapshot of `path` from `index` (`None` if absent).
    pub fn from_index(index: &VaultIndex, path: &str) -> Option<Self> {
        let note = index.note(path)?;
        let title = if note.title.is_empty() {
            page_title(path).to_owned()
        } else {
            note.title.clone()
        };
        let content = index
            .content(path)
            .map(|c| c.to_string())
            .unwrap_or_default();
        let key = note_key(&title, &content);
        Some(Self {
            id: path.to_owned(),
            title,
            content,
            key,
        })
    }
}

/// One embedding batch (`SemanticBatch`).
#[derive(Debug, Clone, Default)]
pub struct SemanticBatch {
    pub notes: Vec<BatchNote>,
    pub chunks: Vec<Vec<Chunk>>,
    pub vectors: Vec<Vec<Vector>>,
    pub ok: bool,
    pub error: String,
}

/// Shared holder for the open [`SemanticRunner`] (reused across index and query work).
pub struct SemanticRunnerHolder {
    open: Option<SemanticOpener>,
    inner: Mutex<(Option<Arc<dyn SemanticRunner>>, String)>,
}

impl std::fmt::Debug for SemanticRunnerHolder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SemanticRunnerHolder")
            .finish_non_exhaustive()
    }
}

impl SemanticRunnerHolder {
    pub fn new(open: Option<SemanticOpener>) -> Self {
        Self {
            open,
            inner: Mutex::new((None, String::new())),
        }
    }

    pub fn get(&self, model_path: &str) -> Result<Arc<dyn SemanticRunner>, String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(runner) = &guard.0
            && guard.1 == model_path
        {
            return Ok(Arc::clone(runner));
        }
        guard.0 = None;
        guard.1.clear();
        let Some(open) = &self.open else {
            return Err("the embedding model cannot be opened".to_owned());
        };
        let opts = RunnerOptions {
            model_path: model_path.to_owned(),
            ..RunnerOptions::default()
        };
        let boxed = open(&opts)?;
        let arc: Arc<dyn SemanticRunner> = Arc::from(boxed);
        guard.0 = Some(Arc::clone(&arc));
        guard.1 = model_path.to_owned();
        Ok(arc)
    }

    pub fn release(&self) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let had = guard.0.is_some();
        guard.0 = None;
        guard.1.clear();
        had
    }

    pub fn is_open(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .0
            .is_some()
    }
}

/// Serialized pending write slot (`SemanticPendingWrite`) so queued writes cannot overwrite newer
/// synchronous writes on detach / disable.
#[derive(Debug, Default)]
pub struct PendingWrite {
    inner: Mutex<PendingWriteInner>,
}

#[derive(Debug, Default)]
struct PendingWriteInner {
    file: String,
    bytes: Vec<u8>,
    waiting: bool,
}

impl PendingWrite {
    pub fn put(&self, file: String, bytes: Vec<u8>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.file = file;
        guard.bytes = bytes;
        guard.waiting = true;
    }

    pub fn flush(&self) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.waiting {
            return false;
        }
        guard.waiting = false;
        let bytes = std::mem::take(&mut guard.bytes);
        let file = guard.file.clone();
        if let Some(parent) = Path::new(&file).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&file, &bytes).is_ok()
    }
}

/// One queued background job produced by [`SemanticSearch`] (may be run on a worker thread or
/// inline via [`SemanticSearch::step_job`] / [`SemanticSearch::drain_jobs`]).
pub enum SemanticJob {
    LoadIndex {
        generation: u64,
        file: String,
        model_id: String,
    },
    EmbedBatch {
        generation: u64,
        batch: SemanticBatch,
        model_path: String,
        runner: Arc<SemanticRunnerHolder>,
    },
    EmbedQuery {
        generation: u64,
        key: String,
        model_path: String,
        runner: Arc<SemanticRunnerHolder>,
    },
    FlushWrite {
        pending: Arc<PendingWrite>,
        before: Option<HookFn>,
    },
}

impl std::fmt::Debug for SemanticJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SemanticJob::LoadIndex {
                generation,
                file,
                model_id,
            } => f
                .debug_struct("LoadIndex")
                .field("generation", generation)
                .field("file", file)
                .field("model_id", model_id)
                .finish(),
            SemanticJob::EmbedBatch {
                generation,
                batch,
                model_path,
                ..
            } => f
                .debug_struct("EmbedBatch")
                .field("generation", generation)
                .field("notes", &batch.notes.len())
                .field("model_path", model_path)
                .finish(),
            SemanticJob::EmbedQuery {
                generation,
                key,
                model_path,
                ..
            } => f
                .debug_struct("EmbedQuery")
                .field("generation", generation)
                .field("key", key)
                .field("model_path", model_path)
                .finish(),
            SemanticJob::FlushWrite { .. } => f.debug_struct("FlushWrite").finish_non_exhaustive(),
        }
    }
}

/// Outcome of executing a [`SemanticJob::run`] step, handed back to [`SemanticSearch::apply_outcome`].
#[derive(Debug)]
pub enum SemanticJobOutcome {
    Loaded {
        generation: u64,
        index: Option<Box<VectorIndex>>,
    },
    Embedded {
        generation: u64,
        batch: SemanticBatch,
    },
    QueryEmbedded {
        generation: u64,
        key: String,
        vector: Vector,
        error: String,
    },
    Flushed,
}

impl SemanticJob {
    /// Executes the job (blocking; safe to run on any worker thread).
    pub fn run(self) -> SemanticJobOutcome {
        match self {
            SemanticJob::LoadIndex {
                generation,
                file,
                model_id,
            } => {
                let index = if file.is_empty() {
                    None
                } else {
                    std::fs::read(&file)
                        .ok()
                        .and_then(|bytes| VectorIndex::load(&bytes, &model_id))
                };
                SemanticJobOutcome::Loaded {
                    generation,
                    index: index.map(Box::new),
                }
            }
            SemanticJob::EmbedBatch {
                generation,
                mut batch,
                model_path,
                runner,
            } => {
                match runner.get(&model_path) {
                    Err(err) => {
                        batch.error = if err.is_empty() {
                            "the embedding model cannot be opened".to_owned()
                        } else {
                            err
                        };
                    }
                    Ok(r) => {
                        let mut texts: Vec<String> = Vec::new();
                        for note in &batch.notes {
                            let chunks = note_chunks(&note.title, &note.content);
                            for c in &chunks {
                                texts.push(c.text.clone());
                            }
                            batch.chunks.push(chunks);
                        }
                        let vectors = r.embed_passages(&texts);
                        if vectors.len() != texts.len() {
                            batch.error = "the embedding model gave no vectors".to_owned();
                        } else {
                            let mut at = 0;
                            for chunks in &batch.chunks {
                                let next = at + chunks.len();
                                batch.vectors.push(vectors[at..next].to_vec());
                                at = next;
                            }
                            batch.ok = true;
                        }
                    }
                }
                SemanticJobOutcome::Embedded { generation, batch }
            }
            SemanticJob::EmbedQuery {
                generation,
                key,
                model_path,
                runner,
            } => match runner.get(&model_path) {
                Err(err) => SemanticJobOutcome::QueryEmbedded {
                    generation,
                    key,
                    vector: Vec::new(),
                    error: err,
                },
                Ok(r) => {
                    let vector = r.embed_query(&key);
                    let error = if vector.is_empty() {
                        "the embedding model gave no vector".to_owned()
                    } else {
                        String::new()
                    };
                    SemanticJobOutcome::QueryEmbedded {
                        generation,
                        key,
                        vector,
                        error,
                    }
                }
            },
            SemanticJob::FlushWrite { pending, before } => {
                if let Some(hold) = before {
                    hold();
                }
                pending.flush();
                SemanticJobOutcome::Flushed
            }
        }
    }
}

fn query_key(text: &str) -> String {
    simplified(text)
}

fn size_text(bytes: i64) -> String {
    format_data_size(bytes, 1)
}

/// Semantic-search indexing and query controller (`brulion::shell::SemanticSearch`).
pub struct SemanticSearch {
    transport: Rc<dyn FileTransport>,
    clock: Arc<dyn Clock + Send + Sync>,
    options: SemanticOptions,
    models: Vec<LocalModel>,
    files: Option<LocalModelFiles>,
    runner: Option<Arc<SemanticRunnerHolder>>,
    pending_write: Arc<PendingWrite>,
    available: bool,
    enabled: bool,
    attached: bool,
    notebook_id: String,
    started: bool,
    loaded: bool,
    loading: bool,
    dirty: bool,
    calibrate: bool,
    index: VectorIndex,
    queue: VecDeque<String>,
    queued: HashSet<String>,
    in_flight: Vec<String>,
    total: usize,
    embedded_notes: usize,
    version: i64,
    generation: u64,
    error: String,
    download_error: String,
    state_cache: &'static str,
    was_active: bool,
    queries: HashMap<String, Vector>,
    query_order: VecDeque<String>,
    asked: HashSet<String>,
    start_at_ms: Option<u64>,
    change_at_ms: Option<u64>,
    save_at_ms: Option<u64>,
    idle_at_ms: Option<u64>,
    content_at_ms: Option<u64>,
    jobs: VecDeque<SemanticJob>,
    events: Vec<SemanticEvent>,
}

impl std::fmt::Debug for SemanticSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SemanticSearch")
            .field("available", &self.available)
            .field("state", &self.state())
            .field("notebook_id", &self.notebook_id)
            .field("notes", &self.index.len())
            .finish_non_exhaustive()
    }
}

impl Drop for SemanticSearch {
    fn drop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(runner) = &self.runner {
            runner.release();
        }
    }
}

impl SemanticSearch {
    pub fn new(transport: Rc<dyn FileTransport>, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            transport,
            clock,
            options: SemanticOptions::default(),
            models: Vec::new(),
            files: None,
            runner: None,
            pending_write: Arc::new(PendingWrite::default()),
            available: false,
            enabled: false,
            attached: false,
            notebook_id: String::new(),
            started: false,
            loaded: false,
            loading: false,
            dirty: false,
            calibrate: false,
            index: VectorIndex::default(),
            queue: VecDeque::new(),
            queued: HashSet::new(),
            in_flight: Vec::new(),
            total: 0,
            embedded_notes: 0,
            version: -1,
            generation: 0,
            error: String::new(),
            download_error: String::new(),
            state_cache: "unavailable",
            was_active: false,
            queries: HashMap::new(),
            query_order: VecDeque::new(),
            asked: HashSet::new(),
            start_at_ms: None,
            change_at_ms: None,
            save_at_ms: None,
            idle_at_ms: None,
            content_at_ms: None,
            jobs: VecDeque::new(),
            events: Vec::new(),
        }
    }

    pub fn configure(&mut self, options: SemanticOptions) {
        let models = if options.models.is_empty() {
            semantic_models().to_vec()
        } else {
            options.models.clone()
        };
        let mut files = LocalModelFiles::new(
            &options.folder,
            Rc::clone(&self.transport),
            Arc::clone(&self.clock),
        );
        files.adopt(&models);
        let available = options.open.is_some() || has_semantic_runner(&options.plugin_dirs);
        let runner = Arc::new(SemanticRunnerHolder::new(options.open.clone()));

        self.options = options;
        self.models = models;
        self.files = Some(files);
        self.runner = Some(runner);
        self.available = available;

        self.events.push(SemanticEvent::Configured);
        self.events.push(SemanticEvent::ModelChanged);
        self.events.push(SemanticEvent::EnabledChanged);
        self.refresh_state();
    }

    pub fn model(&self) -> Option<&LocalModel> {
        self.models.first()
    }

    pub fn model_path(&self) -> String {
        match (self.model(), &self.files) {
            (Some(m), Some(f)) => f.path_of(&m.file),
            _ => String::new(),
        }
    }

    pub fn model_name(&self) -> String {
        self.model().map(|m| m.name.clone()).unwrap_or_default()
    }

    pub fn model_maker(&self) -> String {
        self.model().map(|m| m.maker.clone()).unwrap_or_default()
    }

    pub fn model_size(&self) -> String {
        self.model()
            .map(|m| size_text(m.bytes()))
            .unwrap_or_default()
    }

    pub fn model_license(&self) -> String {
        self.model().map(|m| m.license.clone()).unwrap_or_default()
    }

    pub fn model_license_url(&self) -> String {
        self.model()
            .map(|m| m.license_url.clone())
            .unwrap_or_default()
    }

    pub fn model_page_url(&self) -> String {
        self.model().map(|m| m.page_url.clone()).unwrap_or_default()
    }

    pub fn model_here(&self) -> bool {
        match (self.model(), &self.files) {
            (Some(m), Some(f)) => f.has(m),
            _ => false,
        }
    }

    pub fn downloading(&self) -> bool {
        match (self.model(), &self.files) {
            (Some(m), Some(f)) => f.downloading() == m.id,
            _ => false,
        }
    }

    pub fn progress(&self) -> f64 {
        if !self.downloading() {
            return 0.0;
        }
        let Some(f) = &self.files else {
            return 0.0;
        };
        if f.total() > 0 {
            f.received() as f64 / f.total() as f64
        } else {
            0.0
        }
    }

    pub fn progress_text(&self) -> String {
        if !self.downloading() {
            return String::new();
        }
        let Some(f) = &self.files else {
            return String::new();
        };
        tr!(
            "brulion::shell::SemanticSearch",
            "%1 of %2",
            size_text(f.received()),
            size_text(f.total())
        )
    }

    pub fn checking(&self) -> bool {
        self.files.as_ref().is_some_and(LocalModelFiles::checking)
    }

    pub fn download_error(&self) -> &str {
        &self.download_error
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn enabled(&self) -> bool {
        match &self.options.setting {
            Some(f) => f("search/semantic", false),
            None => self.enabled,
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        if on == self.enabled() {
            return;
        }
        if let Some(f) = &self.options.set_setting {
            f("search/semantic", on);
        }
        self.enabled = on;
        self.events.push(SemanticEvent::EnabledChanged);
        if on {
            self.error.clear();
            if !self.model_here() {
                self.download();
            } else if self.started && !self.loaded {
                self.begin();
            }
        } else {
            self.save(true);
            self.stop();
            self.index = VectorIndex::default();
            self.loaded = false;
            self.queue.clear();
            self.queued.clear();
            self.total = 0;
            self.events.push(SemanticEvent::ProgressChanged);
            self.events.push(SemanticEvent::ContentChanged);
        }
        self.refresh_state();
    }

    pub fn download(&mut self) {
        let Some(m) = self.model().cloned() else {
            return;
        };
        let Some(files) = &mut self.files else {
            return;
        };
        if !files.downloading().is_empty() || files.has(&m) {
            return;
        }
        self.download_error.clear();
        files.download(&m);
        self.events.push(SemanticEvent::DownloadChanged);
        self.drain_file_events();
        self.refresh_state();
    }

    pub fn cancel_download(&mut self) {
        if let Some(files) = &mut self.files {
            files.cancel();
        }
        self.drain_file_events();
    }

    pub fn on_download_data(&mut self, id: TransferId, status: u16, bytes: &[u8]) {
        if let Some(files) = &mut self.files {
            files.on_data(id, status, bytes);
        }
        self.drain_file_events();
    }

    pub fn on_download_finished(&mut self, id: TransferId, status: u16, error: Option<&str>) {
        if let Some(files) = &mut self.files {
            files.on_finished(id, status, error);
        }
        self.drain_file_events();
    }

    pub fn step_download_check(&mut self) {
        if let Some(files) = &mut self.files {
            files.step_check();
        }
        self.drain_file_events();
    }

    pub fn check_pending(&self) -> bool {
        self.files
            .as_ref()
            .is_some_and(LocalModelFiles::check_pending)
    }

    pub fn remove(&mut self) {
        let Some(m) = self.model().cloned() else {
            return;
        };
        if self.files.is_none() {
            return;
        }
        self.cancel_download();
        self.set_enabled(false);
        if let Some(runner) = &self.runner {
            runner.release();
        }
        self.queries.clear();
        self.query_order.clear();
        let models = self.models.clone();
        if let Some(files) = &mut self.files {
            files.remove(&m, &models);
        }
        self.drain_file_events();
        if !self.options.cache_dir.is_empty()
            && let Ok(entries) = std::fs::read_dir(&self.options.cache_dir)
        {
            let suffix = index_file_name("", &m.id);
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && name.ends_with(&suffix)
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        self.events.push(SemanticEvent::ModelChanged);
        self.refresh_state();
    }

    pub fn can_run(&self) -> bool {
        self.available
            && self.enabled()
            && self.model_here()
            && self.attached
            && self.started
            && self.error.is_empty()
    }

    pub fn state(&self) -> &'static str {
        if !self.available {
            return "unavailable";
        }
        if !self.enabled() {
            return "off";
        }
        if !self.model_here() {
            return "noModel";
        }
        if !self.attached {
            return "idle";
        }
        if !self.error.is_empty() {
            return "failed";
        }
        if !self.loaded {
            return "loading";
        }
        if !self.queue.is_empty() || !self.in_flight.is_empty() {
            return "indexing";
        }
        "ready"
    }

    pub fn active(&self) -> bool {
        self.available
            && self.enabled()
            && self.model_here()
            && self.attached
            && self.loaded
            && self.error.is_empty()
            && !self.index.is_empty()
    }

    pub fn notes_total(&self) -> usize {
        self.total
    }

    pub fn notes_done(&self) -> usize {
        self.total
            .saturating_sub(self.queue.len())
            .saturating_sub(self.in_flight.len())
    }

    pub fn embedded_notes(&self) -> usize {
        self.embedded_notes
    }

    pub fn idle(&self) -> bool {
        self.in_flight.is_empty()
            && (self.queue.is_empty() || !self.can_run())
            && self.start_at_ms.is_none()
            && self.change_at_ms.is_none()
            && (self.loaded || !self.can_run())
    }

    pub fn index(&self) -> &VectorIndex {
        &self.index
    }

    pub fn index_file(&self) -> String {
        let Some(m) = self.model() else {
            return String::new();
        };
        if self.notebook_id.is_empty() || self.options.cache_dir.is_empty() {
            return String::new();
        }
        format!(
            "{}/{}",
            self.options.cache_dir,
            index_file_name(&self.notebook_id, &m.id)
        )
    }

    pub fn runner_open(&self) -> bool {
        self.runner.as_ref().is_some_and(|r| r.is_open())
    }

    pub fn take_events(&mut self) -> Vec<SemanticEvent> {
        std::mem::take(&mut self.events)
    }

    /// Attaches a notebook (`notebook_id`). Call [`Self::start`] once its [`VaultIndex`] is ready.
    pub fn attach(&mut self, notebook_id: &str) {
        self.detach();
        self.attached = true;
        self.notebook_id = notebook_id.to_owned();
        self.refresh_state();
    }

    /// Marks the attached notebook's index ready and arms the start timer.
    pub fn start(&mut self) {
        if !self.attached || self.started {
            return;
        }
        self.started = true;
        if self.can_run() {
            let now = self.clock.monotonic_ms();
            self.start_at_ms = Some(now.saturating_add(self.options.start_delay_ms));
        }
        self.refresh_state();
    }

    /// Call when the attached [`VaultIndex`] emits `changed`.
    pub fn on_vault_changed(&mut self) {
        if self.loaded && self.can_run() {
            let now = self.clock.monotonic_ms();
            self.change_at_ms = Some(now.saturating_add(self.options.change_delay_ms));
        }
    }

    /// Detaches the notebook, flushing pending index writes synchronously first.
    pub fn detach(&mut self) {
        if !self.attached && self.notebook_id.is_empty() {
            return;
        }
        self.save(true);
        self.stop();
        self.attached = false;
        self.notebook_id.clear();
        self.started = false;
        self.loaded = false;
        self.index = VectorIndex::default();
        self.queue.clear();
        self.queued.clear();
        self.total = 0;
        self.version = -1;
        self.error.clear();
        self.events.push(SemanticEvent::ProgressChanged);
        self.events.push(SemanticEvent::ContentChanged);
        self.refresh_state();
    }

    /// Releases the embedding model immediately if nothing is in flight (e.g. app backgrounded).
    pub fn let_go(&mut self) {
        if !self.in_flight.is_empty() || !self.asked.is_empty() {
            return;
        }
        if let Some(runner) = &self.runner
            && runner.release()
        {
            self.idle_at_ms = None;
        }
    }

    /// Earliest armed timer deadline in monotonic milliseconds.
    pub fn next_timer_ms(&self) -> Option<u64> {
        [
            self.start_at_ms,
            self.change_at_ms,
            self.save_at_ms,
            self.idle_at_ms,
            self.content_at_ms,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Fires every due timer according to `clock.monotonic_ms()`.
    pub fn run_timers(&mut self, vault: Option<&VaultIndex>) {
        let now = self.clock.monotonic_ms();
        if let Some(at) = self.start_at_ms
            && now >= at
        {
            self.start_at_ms = None;
            self.begin();
        }
        if let Some(at) = self.change_at_ms
            && now >= at
        {
            self.change_at_ms = None;
            if let Some(v) = vault {
                self.reconcile(v, false);
            }
        }
        if let Some(at) = self.save_at_ms
            && now >= at
        {
            self.save_at_ms = None;
            self.save(false);
        }
        if let Some(at) = self.idle_at_ms
            && now >= at
        {
            self.idle_at_ms = None;
            if !self.in_flight.is_empty() || !self.asked.is_empty() {
                self.touch_runner();
            } else if let Some(runner) = &self.runner {
                runner.release();
            }
        }
        if let Some(at) = self.content_at_ms
            && now >= at
        {
            self.content_at_ms = None;
            self.events.push(SemanticEvent::ContentChanged);
        }
    }

    /// Returns the cached query vector, or queues a query embedding job and returns `None`.
    pub fn query_vector(&mut self, text: &str) -> Option<Vector> {
        let key = query_key(text);
        if key.is_empty() {
            return None;
        }
        if let Some(vec) = self.queries.get(&key).cloned() {
            self.query_order.retain(|k| k != &key);
            self.query_order.push_back(key);
            return Some(vec);
        }
        if !self.active() || self.asked.contains(&key) {
            return None;
        }
        let runner = self.runner.as_ref().map(Arc::clone)?;
        self.asked.insert(key.clone());
        self.idle_at_ms = None;
        let model_path = self.model_path();
        self.jobs.push_back(SemanticJob::EmbedQuery {
            generation: self.generation,
            key,
            model_path,
            runner,
        });
        None
    }

    /// Pops the next queued background job (for execution on a worker thread).
    pub fn take_job(&mut self) -> Option<SemanticJob> {
        self.jobs.pop_front()
    }

    /// Applies the outcome of a [`SemanticJob::run`] back into the controller.
    pub fn apply_outcome(&mut self, vault: Option<&VaultIndex>, outcome: SemanticJobOutcome) {
        match outcome {
            SemanticJobOutcome::Loaded { generation, index } => {
                if generation != self.generation {
                    return;
                }
                self.loading = false;
                self.index = index.map_or_else(VectorIndex::default, |b| *b);
                self.loaded = true;
                self.calibrate = true;
                if let Some(v) = vault {
                    self.reconcile(v, true);
                } else {
                    self.refresh_state();
                }
            }
            SemanticJobOutcome::Embedded { generation, batch } => {
                if generation != self.generation {
                    return;
                }
                self.in_flight.clear();
                self.touch_runner();
                if !batch.ok {
                    self.fail(batch.error);
                    return;
                }
                for (i, note) in batch.notes.iter().enumerate() {
                    let Some(now) = vault.and_then(|v| BatchNote::from_index(v, &note.id)) else {
                        continue;
                    };
                    if now.key != note.key {
                        self.enqueue(&note.id, true);
                        continue;
                    }
                    self.index
                        .set(&note.id, &batch.chunks[i], &batch.vectors[i], note.key);
                    self.embedded_notes += 1;
                }
                self.dirty = true;
                self.calibrate = true;
                if self.save_at_ms.is_none() {
                    let now = self.clock.monotonic_ms();
                    self.save_at_ms = Some(now.saturating_add(SAVE_EVERY_MS));
                }
                self.events.push(SemanticEvent::ProgressChanged);
                self.notify_content(false);
                if self.queue.is_empty() {
                    self.on_drained();
                } else if let Some(v) = vault {
                    self.dispatch(v);
                }
                self.refresh_state();
            }
            SemanticJobOutcome::QueryEmbedded {
                generation,
                key,
                vector,
                error,
            } => {
                self.asked.remove(&key);
                if generation != self.generation {
                    return;
                }
                self.touch_runner();
                if vector.is_empty() {
                    self.fail(error);
                    return;
                }
                self.queries.insert(key.clone(), vector);
                self.query_order.push_back(key.clone());
                while self.query_order.len() > KEPT_QUERIES {
                    if let Some(oldest) = self.query_order.pop_front() {
                        self.queries.remove(&oldest);
                    }
                }
                self.events.push(SemanticEvent::QueryReady(key));
            }
            SemanticJobOutcome::Flushed => {}
        }
    }

    /// Runs one queued background job inline and applies its outcome.
    pub fn step_job(&mut self, vault: Option<&VaultIndex>) -> bool {
        let Some(job) = self.take_job() else {
            return false;
        };
        let outcome = job.run();
        self.apply_outcome(vault, outcome);
        true
    }

    /// Runs all queued background jobs inline to completion.
    pub fn drain_jobs(&mut self, vault: Option<&VaultIndex>) {
        while self.step_job(vault) {}
    }

    fn drain_file_events(&mut self) {
        let events = match &mut self.files {
            Some(f) => f.take_events(),
            None => return,
        };
        for ev in events {
            match ev {
                FilesEvent::Progress => {
                    self.events.push(SemanticEvent::DownloadChanged);
                }
                FilesEvent::Changed => {
                    self.events.push(SemanticEvent::ModelChanged);
                    self.refresh_state();
                }
                FilesEvent::Finished { ok, error, .. } => {
                    self.download_error = if ok { String::new() } else { error };
                    self.events.push(SemanticEvent::DownloadChanged);
                    self.events.push(SemanticEvent::ModelChanged);
                    if ok {
                        self.error.clear();
                        if self.can_run() {
                            self.begin();
                        }
                    }
                    self.refresh_state();
                }
            }
        }
    }

    fn refresh_state(&mut self) {
        let now = self.state();
        let is_active = self.active();
        if now == self.state_cache && is_active == self.was_active {
            return;
        }
        self.state_cache = now;
        self.was_active = is_active;
        self.events.push(SemanticEvent::StateChanged);
    }

    fn fail(&mut self, error: String) {
        self.error = error;
        self.stop();
        self.refresh_state();
    }

    fn stop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.in_flight.clear();
        self.loading = false;
        self.start_at_ms = None;
        self.change_at_ms = None;
        self.save_at_ms = None;
        self.content_at_ms = None;
        self.asked.clear();
        if let Some(runner) = &self.runner {
            runner.release();
        }
    }

    fn begin(&mut self) {
        if !self.can_run() || self.loaded || self.loading {
            return;
        }
        let Some(model_id) = self.model().map(|m| m.id.clone()) else {
            return;
        };
        self.loading = true;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let file = self.index_file();
        self.refresh_state();
        self.jobs.push_back(SemanticJob::LoadIndex {
            generation,
            file,
            model_id,
        });
    }

    fn reconcile(&mut self, index: &VaultIndex, full: bool) {
        if !self.attached || !self.loaded || !self.can_run() {
            return;
        }
        let mut changed = false;
        if !full {
            let changes = index.changes_since(self.version);
            if !changes.complete {
                self.reconcile(index, true);
                return;
            }
            self.version = index.version();
            for path in changes.notes {
                match BatchNote::from_index(index, &path) {
                    None => {
                        if self.index.contains(&path) {
                            self.index.remove(&path);
                            self.dirty = true;
                            self.calibrate = true;
                            changed = true;
                        }
                        if self.queued.remove(path.as_ref()) {
                            self.queue.retain(|p| p != path.as_ref());
                        }
                    }
                    Some(note) => {
                        if !self.index.contains(&path) || self.index.key(&path) != note.key {
                            self.enqueue(&path, true);
                        }
                    }
                }
            }
        } else {
            self.version = index.version();
            struct Entry {
                id: String,
                key: u64,
                journal: Option<Date>,
            }
            let mut entries: Vec<Entry> = Vec::new();
            index.for_each_note(|path, note| {
                let title = if note.title.is_empty() {
                    page_title(path)
                } else {
                    note.title.as_str()
                };
                let content = index.content(path);
                let text = content.as_deref().unwrap_or("");
                entries.push(Entry {
                    id: path.to_owned(),
                    key: note_key(title, text),
                    journal: note.journal_date,
                });
            });
            entries.sort_by_key(|e| std::cmp::Reverse(e.journal));
            let notes: Vec<(String, u64)> = entries.into_iter().map(|e| (e.id, e.key)).collect();
            let diff = diff_index(&notes, &self.index);
            for id in &diff.remove {
                self.index.remove(id);
            }
            if !diff.remove.is_empty() {
                self.dirty = true;
                self.calibrate = true;
                changed = true;
            }
            self.queue = diff.embed.into_iter().collect();
            self.queued = self.queue.iter().cloned().collect();
        }
        self.total = index.note_count();
        self.events.push(SemanticEvent::ProgressChanged);
        if changed {
            self.notify_content(false);
        }
        if self.in_flight.is_empty() && self.queue.is_empty() {
            self.on_drained();
        } else {
            self.dispatch(index);
        }
        self.refresh_state();
    }

    fn enqueue(&mut self, id: &str, first: bool) {
        if self.queued.contains(id) {
            if !first {
                return;
            }
            self.queue.retain(|p| p != id);
        }
        self.queued.insert(id.to_owned());
        if first {
            self.queue.push_front(id.to_owned());
        } else {
            self.queue.push_back(id.to_owned());
        }
    }

    fn dispatch(&mut self, vault: &VaultIndex) {
        if !self.can_run() || !self.loaded || !self.in_flight.is_empty() {
            return;
        }
        let mut batch = SemanticBatch::default();
        let mut chars = 0usize;
        while batch.notes.len() < MAX_BATCH_NOTES && chars < MAX_BATCH_CHARS {
            let Some(id) = self.queue.pop_front() else {
                break;
            };
            self.queued.remove(&id);
            let Some(note) = BatchNote::from_index(vault, &id) else {
                continue;
            };
            chars += note.content.len();
            self.in_flight.push(id);
            batch.notes.push(note);
        }
        if batch.notes.is_empty() {
            self.on_drained();
            return;
        }
        let Some(runner) = self.runner.as_ref().map(Arc::clone) else {
            return;
        };
        let model_path = self.model_path();
        self.idle_at_ms = None;
        self.jobs.push_back(SemanticJob::EmbedBatch {
            generation: self.generation,
            batch,
            model_path,
            runner,
        });
        self.refresh_state();
    }

    fn on_drained(&mut self) {
        if !self.in_flight.is_empty() || !self.queue.is_empty() {
            return;
        }
        if self.calibrate {
            self.calibrate = false;
            let qmean = self
                .model()
                .map(|m| query_mean_of(&m.id))
                .unwrap_or_default();
            let cal = if qmean.is_empty() || self.index.chunk_count() == 0 {
                Calibration::default()
            } else {
                self.index.estimate_calibration(&qmean)
            };
            self.index.set_calibration(cal);
            self.notify_content(true);
        }
        self.save(false);
        self.refresh_state();
    }

    fn save(&mut self, now: bool) {
        self.save_at_ms = None;
        let file = self.index_file();
        if self.dirty
            && !file.is_empty()
            && self.loaded
            && let Some(model_id) = self.model().map(|m| m.id.clone())
        {
            self.dirty = false;
            let bytes = self.index.save(&model_id);
            self.pending_write.put(file, bytes);
            if !now && self.available {
                self.jobs.push_back(SemanticJob::FlushWrite {
                    pending: Arc::clone(&self.pending_write),
                    before: self.options.before_queued_write.clone(),
                });
                return;
            }
        }
        if now || !self.available {
            self.pending_write.flush();
        }
    }

    fn touch_runner(&mut self) {
        let now = self.clock.monotonic_ms();
        self.idle_at_ms = Some(now.saturating_add(self.options.idle_ms));
    }

    fn notify_content(&mut self, now: bool) {
        if now {
            self.content_at_ms = None;
            self.events.push(SemanticEvent::ContentChanged);
        } else if self.content_at_ms.is_none() {
            let now_ms = self.clock.monotonic_ms();
            self.content_at_ms = Some(now_ms.saturating_add(CONTENT_EVERY_MS));
        }
    }
}
