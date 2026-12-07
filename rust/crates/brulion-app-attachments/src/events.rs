//! Events, state enums, jobs, and messages between [`crate::AttachmentIndexer`] and
//! [`crate::AttachmentWorker`].

use brulion_attachments::{Kind, ManifestEntry, Page, Prepared, PreparedPage};

/// Public state reported by [`crate::AttachmentIndexer::state`] (`AttachmentIndexer::state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IndexerState {
    Off,
    Unavailable,
    #[default]
    Idle,
    Waiting,
    Reading,
    Recognizing,
    Paused,
}

impl IndexerState {
    /// Exact string QML and Tauri frontends expect (`"off"`, `"unavailable"`, `"idle"`, `"waiting"`,
    /// `"reading"`, `"recognizing"`, `"paused"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            IndexerState::Off => "off",
            IndexerState::Unavailable => "unavailable",
            IndexerState::Idle => "idle",
            IndexerState::Waiting => "waiting",
            IndexerState::Reading => "reading",
            IndexerState::Recognizing => "recognizing",
            IndexerState::Paused => "paused",
        }
    }
}

/// Timers owned by the host on behalf of [`crate::AttachmentIndexer`] (docs/RUST.md R7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndexerTimer {
    /// Delayed startup after `start(delay_ms)` (default 3000 ms).
    Start,
    /// Coalesced `ContentChanged` notification (250 ms).
    Content,
    /// Debounced manifest save (2000 ms).
    Manifest,
}

/// Signals and host requests emitted by [`crate::AttachmentIndexer`] (`take_events()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexerEvent {
    SettingsChanged,
    StateChanged,
    ProgressChanged,
    EngineChanged,
    ContentChanged,
    /// Ask the host to start or restart a single-shot timer.
    StartTimer {
        timer: IndexerTimer,
        delay_ms: u64,
    },
    /// Ask the host to stop a timer if running.
    StopTimer(IndexerTimer),
    /// Ask the host to probe OCR availability off the main thread and call
    /// [`crate::AttachmentIndexer::apply_engine`].
    ProbeOcrEngine,
    /// Ask the host to wake/drive the background worker.
    WakeWorker,
    /// Ask the host to stop any active worker run for the superseded generation.
    StopWorker,
}

/// Progress update posted from [`crate::AttachmentWorker`] to [`crate::AttachmentIndexer`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProgressSnapshot {
    pub state: IndexerState,
    pub files_total: i32,
    pub files_done: i32,
    pub current_file: String,
    pub current_page: i32,
    pub current_pages: i32,
    pub pages_to_recognize: i32,
    pub pages_recognized: i32,
}

/// A queued attachment waiting for text extraction (`AttachmentIndexer::FileJob`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileJob {
    /// Vault-relative path.
    pub path: String,
    /// Host absolute file path.
    pub file: String,
    pub size: i64,
    /// Modification time, ms since the epoch.
    pub mtime: i64,
}

/// A queued attachment whose pages wait for OCR (`IndexerWorker::OcrJob`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrJob {
    pub job: FileJob,
    pub hash: Vec<u8>,
    pub kind: Kind,
    /// 1-based page numbers waiting for OCR.
    pub pages: Vec<usize>,
}

/// OCR settings shared with [`crate::AttachmentWorker`] (`IndexerWorker::Settings`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkerSettings {
    pub ocr: bool,
    pub languages: String,
}

impl WorkerSettings {
    /// OCR is enabled and at least one language is configured (`IndexerWorker::ocrWanted`).
    pub fn ocr_wanted(&self) -> bool {
        self.ocr && !self.languages.is_empty()
    }
}

/// One queued update produced by [`crate::AttachmentWorker`] for the main-thread
/// [`crate::AttachmentIndexer::apply_worker_message`].
#[derive(Debug, Clone)]
pub enum WorkerMessage {
    ApplyFile {
        generation: u64,
        path: String,
        entry: ManifestEntry,
        prepared: Prepared,
    },
    ApplyPages {
        generation: u64,
        path: String,
        pages: Vec<PreparedPage>,
    },
    /// One OCR'd page published immediately to search and the page cache before the record saves.
    PublishPage {
        generation: u64,
        path: String,
        page: usize,
        prepared: PreparedPage,
        read: Page,
    },
    /// The worker wrote `path`'s record: cached pages for `path` should be invalidated.
    RecordSaved {
        generation: u64,
        path: String,
    },
    ApplyProgress {
        generation: u64,
        progress: ProgressSnapshot,
    },
    CacheMeasured {
        generation: u64,
        bytes: i64,
    },
}

/// Outcome of one [`crate::AttachmentWorker::step`] call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    /// Processed a file, an OCR page, or cache pruning; more work may remain.
    Progressed,
    /// Work exists, but the indexer is paused or PDF access is suspended by sync.
    Waiting,
    /// All queues are empty (or only OCR jobs remain while OCR is disabled) and the worker is idle.
    Idle,
    /// Stopped via cancellation flag.
    Stopped,
}
