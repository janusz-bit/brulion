//! Deterministic in-memory test doubles for all host seams in `brulion-app-io` (R7).
//!
//! No real network, no background threads, no wall-clock dependence:
//! * [`FixedClock`] and [`FakeHttp`] re-exported from `brulion-host`
//! * [`ManualLoop`] for single-threaded [`Post`] and [`PostAfter`]
//! * [`FakeTransport`] for [`HttpTransport`] and [`CloudHost`]
//! * [`FakeWorkspace`] implementing [`WorkspaceHost`], [`ConflictSyncHost`], and [`SyncHistoryHost`]
//!   with a live [`VaultIndex`]
//! * [`FakeWebPictureHost`], [`FakePaperRenderer`], [`FakeExportPlatform`], [`FakeSettings`],
//!   [`FakeDocumentProvider`]
//! * [`TempDir`] RAII scratch folder for filesystem-backed tests

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_cloudimport::{CloudHost, NowMs, PostAfter};
use brulion_dates::UiLocale;
use brulion_host::Clock;
pub use brulion_host::testing::{FakeHttp, FixedClock};
use brulion_index::VaultIndex;
use brulion_io::paperdoc::{PaperDocument, PaperRenderer, RenderedPdf};
use brulion_io::paperpicture::PicturePreparer;
use brulion_markdown::TagStyles;
use brulion_markdown::types::VaultConfig as MarkdownVaultConfig;
use brulion_qt::eq_ignoring_case;
use brulion_qurl::Url;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::{Callback, Post, Task};
use brulion_util::paths;
use brulion_vault::config::VaultConfig;
use brulion_vault::history::HistoryEntry;
use brulion_vault::types::{ChangeSource, FileStat};
use jiff::SignedDuration;
use jiff::civil::{DateTime, Weekday};
use jiff::tz::TimeZone;

use crate::conflictresolver::{ConflictDetails, ConflictKind, ConflictSummary, ConflictSyncHost};
use crate::fileexchange::{DocumentEntry, DocumentProvider};
use crate::host::{
    ExportPlatformHost, IoSettingsHost, PlatformKind, PrintOutcome, WebPictureHost, WorkspaceHost,
};
use crate::syncviews::{SyncHistoryHost, SyncRunDetails};

// ---- TempDir ----------------------------------------------------------------------------------

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// RAII temporary folder removed on drop.
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(prefix: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-app-io-{prefix}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        TempDir { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn path_str(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    pub fn file_path(&self, rel: &str) -> String {
        self.path.join(rel).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

// ---- ManualLoop -------------------------------------------------------------------------------

#[derive(Default)]
struct LoopState {
    tasks: VecDeque<Task>,
    timers: VecDeque<(u64, Task)>,
}

/// Deterministic single-threaded event loop for [`Post`] and [`PostAfter`].
#[derive(Clone, Default)]
pub struct ManualLoop {
    state: Rc<RefCell<LoopState>>,
}

impl fmt::Debug for ManualLoop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.state.borrow();
        f.debug_struct("ManualLoop")
            .field("tasks", &s.tasks.len())
            .field("timers", &s.timers.len())
            .finish()
    }
}

impl ManualLoop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn post(&self) -> Post {
        let state = Rc::clone(&self.state);
        Rc::new(move |task: Task| {
            state.borrow_mut().tasks.push_back(task);
        })
    }

    pub fn post_after(&self) -> PostAfter {
        let state = Rc::clone(&self.state);
        Rc::new(move |delay_ms: u64, task: Task| {
            state.borrow_mut().timers.push_back((delay_ms, task));
        })
    }

    /// Run all queued immediate tasks (including tasks posted by those tasks).
    pub fn run_pending(&self) -> usize {
        let mut ran = 0usize;
        loop {
            let next = self.state.borrow_mut().tasks.pop_front();
            let Some(task) = next else {
                break;
            };
            task();
            ran += 1;
        }
        ran
    }

    /// Run the next scheduled delayed timer, returning its delay if one ran.
    pub fn run_next_timer(&self) -> Option<u64> {
        let next = self.state.borrow_mut().timers.pop_front()?;
        (next.1)();
        Some(next.0)
    }

    /// Run all immediate tasks and delayed timers until quiescent.
    pub fn run_all(&self) -> usize {
        let mut total = 0usize;
        loop {
            let n = self.run_pending();
            total += n;
            if self.run_next_timer().is_some() {
                total += 1;
            } else if n == 0 {
                break;
            }
        }
        total
    }
}

// ---- FakeTransport ----------------------------------------------------------------------------

type TransportResponder = Box<dyn FnMut(&TransportRequest) -> TransportResponse>;

struct PendingTransport {
    request: TransportRequest,
    done: Callback<TransportResponse>,
}

/// Recorded metadata of a [`TransportRequest`] handled by [`FakeTransport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RecordedRequest {
    pub fn header(&self, name: &str) -> &str {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map_or("", |(_, v)| v.as_str())
    }
}

/// Scripted single-threaded [`HttpTransport`] double.
pub struct FakeTransport {
    responder: RefCell<TransportResponder>,
    pending: RefCell<VecDeque<PendingTransport>>,
    sent: RefCell<Vec<RecordedRequest>>,
}

impl fmt::Debug for FakeTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeTransport")
            .field("sent", &self.sent.borrow().len())
            .field("pending", &self.pending.borrow().len())
            .finish()
    }
}

impl FakeTransport {
    pub fn new(
        responder: impl FnMut(&TransportRequest) -> TransportResponse + 'static,
    ) -> Rc<Self> {
        Rc::new(FakeTransport {
            responder: RefCell::new(Box::new(responder)),
            pending: RefCell::new(VecDeque::new()),
            sent: RefCell::new(Vec::new()),
        })
    }

    /// Deliver all pending requests in FIFO order (including follow-ups spawned by callbacks).
    pub fn run_pending(&self) -> usize {
        let mut count = 0usize;
        loop {
            let next = self.pending.borrow_mut().pop_front();
            let Some(item) = next else {
                break;
            };
            let resp = (self.responder.borrow_mut())(&item.request);
            (item.done)(resp);
            count += 1;
        }
        count
    }

    pub fn pending_count(&self) -> usize {
        self.pending.borrow().len()
    }

    pub fn sent(&self) -> Vec<RecordedRequest> {
        self.sent.borrow().clone()
    }

    /// Build a [`CloudHost`] backed by `self`, `event_loop`, and `clock`.
    pub fn cloud_host(
        self: &Rc<Self>,
        event_loop: &ManualLoop,
        clock: &Arc<FixedClock>,
    ) -> CloudHost {
        let clock_ref = Arc::clone(clock);
        let now_ms: NowMs = Rc::new(move || clock_ref.now_utc_ms());
        CloudHost {
            transport: Rc::clone(self) as Rc<dyn HttpTransport>,
            post_after: event_loop.post_after(),
            now_ms,
        }
    }
}

impl HttpTransport for FakeTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        self.sent.borrow_mut().push(RecordedRequest {
            method: request.method.clone(),
            url: request.url.clone(),
            headers: request.headers.clone(),
            body: request.body.clone(),
        });
        self.pending
            .borrow_mut()
            .push_back(PendingTransport { request, done });
    }
}

// ---- FakeWorkspace ----------------------------------------------------------------------------

fn to_markdown_config(cfg: &VaultConfig) -> MarkdownVaultConfig {
    let week = Weekday::from_monday_one_offset(cfg.week_starts_on.clamp(1, 7) as i8)
        .unwrap_or(Weekday::Monday);
    MarkdownVaultConfig {
        journals_folder: cfg.journals_folder.clone(),
        journal_file_format: cfg.journal_file_format.clone(),
        default_reminder_time: cfg.default_reminder_time,
        week_starts_on: week,
        journal_mode: cfg.journal_mode,
        page_mode: cfg.page_mode,
    }
}

#[derive(Default)]
struct SharedVaultStore {
    files: BTreeMap<String, Vec<u8>>,
    history_entries: HashMap<String, Vec<HistoryEntry>>,
    history_contents: HashMap<String, String>,
    next_history_id: u64,
}

impl SharedVaultStore {
    fn snapshot(&mut self, path: &str, bytes: &[u8], time_ms: i64, reason: &str) {
        self.next_history_id += 1;
        let id = format!("snap-{}", self.next_history_id);
        let entry = HistoryEntry {
            id: id.clone(),
            time_ms,
            size: bytes.len() as i64,
            reason: reason.to_owned(),
        };
        let text = String::from_utf8_lossy(bytes).into_owned();
        self.history_contents.insert(id, text);
        self.history_entries
            .entry(paths::normalize(path))
            .or_default()
            .insert(0, entry);
    }
}

/// Separate [`ConflictSyncHost`] double created by [`FakeWorkspace::conflict_sync`] so callers can
/// hold `&FakeWorkspace` and `&mut FakeConflictSync` simultaneously without aliasing errors.
pub struct FakeConflictSync {
    store: Rc<RefCell<SharedVaultStore>>,
    pub conflicts: Vec<ConflictSummary>,
    pub kinds: HashMap<String, ConflictKind>,
    pub trashed: Vec<(String, Vec<u8>)>,
    pub fail_resolve: bool,
    pub fail_discard: bool,
    pub time_ms: i64,
}

impl fmt::Debug for FakeConflictSync {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeConflictSync")
            .field("conflicts", &self.conflicts.len())
            .field("trashed", &self.trashed.len())
            .finish_non_exhaustive()
    }
}

impl FakeConflictSync {
    /// Register a conflict pair with explicit kind and source (`"syncthing"` or `"brulion"`).
    pub fn add_conflict(&mut self, original: &str, copy: &str, kind: ConflictKind, source: &str) {
        let orig_norm = paths::normalize(original);
        let copy_norm = paths::normalize(copy);
        let title = if paths::is_markdown(&orig_norm) {
            paths::page_title(&orig_norm)
        } else {
            paths::basename(&orig_norm)
        }
        .to_owned();
        self.conflicts.push(ConflictSummary {
            original: orig_norm,
            copy: copy_norm.clone(),
            title,
            time: "2026-10-14 09:30".to_owned(),
            device: "ABCDEFG".to_owned(),
            source: source.to_owned(),
        });
        self.kinds.insert(copy_norm, kind);
    }
}

impl ConflictSyncHost for FakeConflictSync {
    fn conflicts(&self) -> Vec<ConflictSummary> {
        self.conflicts.clone()
    }

    fn conflict_details(&self, copy_path: &str) -> Option<ConflictDetails> {
        let norm = paths::normalize(copy_path);
        let summary = self
            .conflicts
            .iter()
            .find(|c| eq_ignoring_case(&c.copy, &norm))?;
        let store = self.store.borrow();
        let original_exists = store.files.contains_key(&summary.original);
        let kind = self
            .kinds
            .get(&summary.copy)
            .copied()
            .unwrap_or(ConflictKind::Text);
        let (ours, theirs) = if matches!(kind, ConflictKind::Text | ConflictKind::Canvas) {
            (
                store
                    .files
                    .get(&summary.original)
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default(),
                store
                    .files
                    .get(&summary.copy)
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default(),
            )
        } else {
            (String::new(), String::new())
        };
        Some(ConflictDetails {
            original: summary.original.clone(),
            copy: summary.copy.clone(),
            title: summary.title.clone(),
            time: summary.time.clone(),
            device: summary.device.clone(),
            source: summary.source.clone(),
            kind,
            original_exists: Some(original_exists),
            ours,
            theirs,
        })
    }

    fn discard_conflict_copy(&mut self, copy_path: &str) -> bool {
        if self.fail_discard {
            return false;
        }
        let norm = paths::normalize(copy_path);
        if let Some(bytes) = self.store.borrow_mut().files.remove(&norm) {
            self.trashed.push((norm.clone(), bytes));
        }
        self.conflicts.retain(|c| !eq_ignoring_case(&c.copy, &norm));
        self.kinds.remove(&norm);
        true
    }

    fn resolve_conflict(&mut self, original: &str, copy: &str, text: &str) -> bool {
        self.resolve_conflict_bytes(original, copy, text.as_bytes(), true)
    }

    fn resolve_conflict_bytes(
        &mut self,
        original: &str,
        copy: &str,
        bytes: &[u8],
        trash_copy: bool,
    ) -> bool {
        if self.fail_resolve {
            return false;
        }
        let orig_norm = paths::normalize(original);
        let copy_norm = paths::normalize(copy);
        let mut store = self.store.borrow_mut();
        if let Some(prev) = store.files.get(&orig_norm).cloned() {
            store.snapshot(&orig_norm, &prev, self.time_ms, "replace");
        }
        store.files.insert(orig_norm, bytes.to_vec());
        if trash_copy {
            if let Some(copy_bytes) = store.files.remove(&copy_norm) {
                self.trashed.push((copy_norm.clone(), copy_bytes));
            }
            self.conflicts
                .retain(|c| !eq_ignoring_case(&c.copy, &copy_norm));
            self.kinds.remove(&copy_norm);
        }
        true
    }
}

/// In-memory workspace double implementing [`WorkspaceHost`] and [`SyncHistoryHost`] with a live
/// [`VaultIndex`]; call [`Self::conflict_sync`] for a coupled [`FakeConflictSync`].
pub struct FakeWorkspace {
    pub open: bool,
    pub vault_name: String,
    pub vault_root: String,
    pub state_dir: String,
    pub app_data_dir: String,
    pub cache_dir: String,
    pub config: VaultConfig,
    store: Rc<RefCell<SharedVaultStore>>,
    pub extra_folders: BTreeSet<String>,
    pub unreadable_paths: BTreeSet<String>,
    pub fail_writes_on: BTreeSet<String>,
    pub macro_texts: HashMap<String, HashMap<String, String>>,
    pub tag_styles: TagStyles,
    pub picture_cache: HashMap<String, Vec<u8>>,
    pub now_local: DateTime,
    pub now_utc_ms: i64,
    pub time_zone: TimeZone,
    pub ui_locale: UiLocale,
    pub locale_name: String,
    pub index: VaultIndex,
    // SyncHistoryHost state
    pub sync_runs: HashMap<i32, SyncRunDetails>,
}

impl fmt::Debug for FakeWorkspace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeWorkspace")
            .field("open", &self.open)
            .field("vault_name", &self.vault_name)
            .field("files", &self.store.borrow().files.len())
            .finish_non_exhaustive()
    }
}

impl Default for FakeWorkspace {
    fn default() -> Self {
        Self::new("Test Notebook")
    }
}

impl FakeWorkspace {
    pub fn new(vault_name: impl Into<String>) -> Self {
        let config = VaultConfig::default();
        let index = VaultIndex::new(to_markdown_config(&config));
        FakeWorkspace {
            open: true,
            vault_name: vault_name.into(),
            vault_root: String::new(),
            state_dir: String::new(),
            app_data_dir: String::new(),
            cache_dir: String::new(),
            config,
            store: Rc::new(RefCell::new(SharedVaultStore::default())),
            extra_folders: BTreeSet::new(),
            unreadable_paths: BTreeSet::new(),
            fail_writes_on: BTreeSet::new(),
            macro_texts: HashMap::new(),
            tag_styles: TagStyles::new(),
            picture_cache: HashMap::new(),
            now_local: DateTime::constant(2026, 10, 14, 12, 0, 0, 0),
            now_utc_ms: 1_791_979_200_000,
            time_zone: TimeZone::UTC,
            ui_locale: UiLocale::English,
            locale_name: "en_GB".to_owned(),
            index,
            sync_runs: HashMap::new(),
        }
    }

    /// Create a coupled [`FakeConflictSync`] sharing this workspace's files and version history.
    pub fn conflict_sync(&self) -> FakeConflictSync {
        FakeConflictSync {
            store: Rc::clone(&self.store),
            conflicts: Vec::new(),
            kinds: HashMap::new(),
            trashed: Vec::new(),
            fail_resolve: false,
            fail_discard: false,
            time_ms: self.now_utc_ms,
        }
    }

    pub fn set_config(&mut self, config: VaultConfig) {
        self.index.set_config(to_markdown_config(&config));
        self.config = config;
    }

    pub fn put_text(&mut self, path: &str, text: &str) {
        let norm = paths::normalize(path);
        self.store
            .borrow_mut()
            .files
            .insert(norm.clone(), text.as_bytes().to_vec());
        self.index.update(&norm, text);
    }

    pub fn put_binary(&mut self, path: &str, bytes: &[u8]) {
        let norm = paths::normalize(path);
        self.store
            .borrow_mut()
            .files
            .insert(norm.clone(), bytes.to_vec());
        if brulion_index::reads_text(&norm) {
            let text = String::from_utf8_lossy(bytes);
            self.index.update(&norm, &text);
        } else {
            self.index.update(&norm, "");
        }
    }

    pub fn add_folder(&mut self, folder: &str) {
        let norm = paths::normalize(folder);
        if !norm.is_empty() {
            self.extra_folders.insert(norm);
        }
    }

    pub fn add_history(&mut self, path: &str, entry: HistoryEntry, content: &str) {
        let norm = paths::normalize(path);
        let mut store = self.store.borrow_mut();
        store
            .history_contents
            .insert(entry.id.clone(), content.to_owned());
        store.history_entries.entry(norm).or_default().push(entry);
    }

    fn all_folders(&self) -> Vec<String> {
        let mut set: BTreeSet<String> = self.extra_folders.clone();
        for path in self
            .store
            .borrow()
            .files
            .keys()
            .filter(|p| !paths::is_ignored(p))
        {
            let mut cur = path.as_str();
            while let Some((parent, _)) = cur.rsplit_once('/') {
                if parent.is_empty() {
                    break;
                }
                set.insert(parent.to_owned());
                cur = parent;
            }
        }
        set.into_iter().collect()
    }
}

impl WorkspaceHost for FakeWorkspace {
    fn is_open(&self) -> bool {
        self.open
    }

    fn vault_name(&self) -> String {
        self.vault_name.clone()
    }

    fn vault_root(&self) -> String {
        self.vault_root.clone()
    }

    fn state_dir(&self) -> String {
        self.state_dir.clone()
    }

    fn app_data_dir(&self) -> String {
        self.app_data_dir.clone()
    }

    fn config(&self) -> VaultConfig {
        self.config.clone()
    }

    fn files(&self) -> Vec<String> {
        self.store
            .borrow()
            .files
            .keys()
            .filter(|p| !paths::is_ignored(p))
            .cloned()
            .collect()
    }

    fn file_stats(&self) -> Vec<FileStat> {
        self.store
            .borrow()
            .files
            .iter()
            .filter(|(path, _)| !paths::is_ignored(path))
            .map(|(path, bytes)| FileStat::new(path, false, bytes.len() as i64, self.now_utc_ms))
            .collect()
    }

    fn folders(&self) -> Vec<String> {
        self.all_folders()
    }

    fn exists(&self, path: &str) -> bool {
        let norm = paths::normalize(path);
        let store = self.store.borrow();
        if store.files.contains_key(&norm) || self.extra_folders.contains(&norm) {
            return true;
        }
        let prefix = format!("{norm}/");
        store.files.keys().any(|k| k.starts_with(&prefix))
    }

    fn file_size(&self, path: &str) -> Option<i64> {
        let norm = paths::normalize(path);
        self.store.borrow().files.get(&norm).map(|b| b.len() as i64)
    }

    fn read_text(&self, path: &str) -> Option<String> {
        let norm = paths::normalize(path);
        if self.unreadable_paths.contains(&norm) {
            return None;
        }
        self.store
            .borrow()
            .files
            .get(&norm)
            .map(|b| String::from_utf8_lossy(b).into_owned())
    }

    fn read_binary(&self, path: &str) -> Option<Vec<u8>> {
        let norm = paths::normalize(path);
        if self.unreadable_paths.contains(&norm) {
            return None;
        }
        self.store.borrow().files.get(&norm).cloned()
    }

    fn write_text(&mut self, path: &str, text: &str, _source: ChangeSource) -> Result<(), String> {
        let norm = paths::normalize(path);
        if self.fail_writes_on.contains(&norm) {
            return Err("simulated write error".to_owned());
        }
        self.put_text(&norm, text);
        Ok(())
    }

    fn write_binary(
        &mut self,
        path: &str,
        data: &[u8],
        _source: ChangeSource,
    ) -> Result<(), String> {
        let norm = paths::normalize(path);
        if self.fail_writes_on.contains(&norm) {
            return Err("simulated write error".to_owned());
        }
        self.put_binary(&norm, data);
        Ok(())
    }

    fn remove(&mut self, path: &str, _source: ChangeSource) -> Result<(), String> {
        let norm = paths::normalize(path);
        self.store.borrow_mut().files.remove(&norm);
        self.index.remove(&norm);
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str, _source: ChangeSource) -> Result<(), String> {
        let from_norm = paths::normalize(from);
        let to_norm = paths::normalize(to);
        let Some(bytes) = self.store.borrow_mut().files.remove(&from_norm) else {
            return Err("file not found".to_owned());
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        self.store.borrow_mut().files.insert(to_norm.clone(), bytes);
        self.index.rename(&from_norm, &to_norm, &text);
        Ok(())
    }

    fn cache_dir(&self) -> String {
        self.cache_dir.clone()
    }

    fn list_history(&self, path: &str) -> Vec<HistoryEntry> {
        let norm = paths::normalize(path);
        self.store
            .borrow()
            .history_entries
            .get(&norm)
            .cloned()
            .unwrap_or_default()
    }

    fn read_history(&self, id: &str) -> Option<String> {
        self.store.borrow().history_contents.get(id).cloned()
    }

    fn local_time_from_ms(&self, ms: i64) -> DateTime {
        let epoch = DateTime::constant(1970, 1, 1, 0, 0, 0, 0);
        epoch
            .checked_add(SignedDuration::from_millis(ms))
            .unwrap_or(self.now_local)
    }

    fn index(&self) -> Option<&VaultIndex> {
        self.open.then_some(&self.index)
    }

    fn macro_texts(&self, _paths: &[String]) -> HashMap<String, HashMap<String, String>> {
        self.macro_texts.clone()
    }

    fn tag_styles(&self) -> TagStyles {
        self.tag_styles.clone()
    }

    fn picture_cache_read(&self, url: &str) -> Option<Vec<u8>> {
        self.picture_cache.get(url).cloned()
    }

    fn now_local(&self) -> DateTime {
        self.now_local
    }

    fn now_utc_ms(&self) -> i64 {
        self.now_utc_ms
    }

    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }

    fn ui_locale(&self) -> UiLocale {
        self.ui_locale
    }

    fn locale_name(&self) -> String {
        self.locale_name.clone()
    }
}

impl SyncHistoryHost for FakeWorkspace {
    fn run_details(&self, number: i32) -> Option<SyncRunDetails> {
        self.sync_runs.get(&number).cloned()
    }
}

// ---- FakeWebPictureHost -----------------------------------------------------------------------

/// In-memory [`WebPictureHost`] double.
#[derive(Debug, Default)]
pub struct FakeWebPictureHost {
    pub cached: HashMap<String, (Vec<u8>, String)>,
    pub extra_private_hosts: BTreeSet<String>,
    pub requested: Vec<(String, bool)>,
}

impl FakeWebPictureHost {
    pub fn insert(&mut self, url: &str, bytes: Vec<u8>, format: &str) {
        self.cached
            .insert(url.to_owned(), (bytes, format.to_owned()));
    }
}

impl WebPictureHost for FakeWebPictureHost {
    fn cached_picture(&self, url: &str) -> Option<(Vec<u8>, String)> {
        self.cached.get(url).cloned()
    }

    fn is_private_host(&self, host: &str) -> bool {
        self.extra_private_hosts.contains(host) || brulion_webpicture::is_private_host(host)
    }

    fn load_web_picture(&mut self, url: &str, force: bool) {
        self.requested.push((url.to_owned(), force));
    }
}

// ---- FakePaperRenderer ------------------------------------------------------------------------

/// Deterministic [`PaperRenderer`] double that outputs minimal `%PDF-1.4` bytes.
#[derive(Debug, Default)]
pub struct FakePaperRenderer {
    pub rendered_titles: RefCell<Vec<String>>,
    pub fail: bool,
}

impl FakePaperRenderer {
    pub fn shared() -> Rc<Self> {
        Rc::new(Self::default())
    }
}

impl PaperRenderer for FakePaperRenderer {
    fn picture_preparer(&self) -> Option<PicturePreparer> {
        None
    }

    fn render_pdf(&self, document: &PaperDocument) -> Option<RenderedPdf> {
        self.rendered_titles
            .borrow_mut()
            .push(document.title().to_owned());
        if self.fail {
            return None;
        }
        let body = format!(
            "%PDF-1.4\n% title: {}\n% notes: {}\n%%EOF\n",
            document.title(),
            document.note_count()
        );
        Some(RenderedPdf {
            data: body.into_bytes(),
            pages: document.note_count().max(1),
            warnings: Vec::new(),
        })
    }
}

// ---- FakeExportPlatform -----------------------------------------------------------------------

/// Deterministic [`ExportPlatformHost`] double.
pub struct FakeExportPlatform {
    pub platform: PlatformKind,
    pub print_available: bool,
    pub print_outcome: PrintOutcome,
    pub default_save_folder: String,
    pub export_folder: String,
    pub renderer: Option<Rc<dyn PaperRenderer>>,
    pub write_to_disk: bool,
    pub fail_local_write: Option<String>,
    pub fail_document_write: Option<String>,
    pub downloads_response: Option<Result<String, String>>,
    pub fail_browser_download: Option<String>,
    pub fail_print: Option<String>,
    pub written_files: Vec<(String, Vec<u8>)>,
    pub written_documents: Vec<(String, Vec<u8>)>,
    pub downloads: Vec<(String, String, Vec<u8>)>,
    pub browser_downloads: Vec<(String, String, Vec<u8>)>,
    pub printed_titles: Vec<(String, Option<String>)>,
    pub printed_pdfs: Vec<(String, Vec<u8>)>,
    pub printed_html: Vec<Vec<u8>>,
}

impl fmt::Debug for FakeExportPlatform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeExportPlatform")
            .field("platform", &self.platform)
            .field("written_files", &self.written_files.len())
            .field("printed_titles", &self.printed_titles.len())
            .finish_non_exhaustive()
    }
}

impl Default for FakeExportPlatform {
    fn default() -> Self {
        FakeExportPlatform {
            platform: PlatformKind::Desktop,
            print_available: true,
            print_outcome: PrintOutcome::Printed,
            default_save_folder: String::new(),
            export_folder: String::new(),
            renderer: Some(FakePaperRenderer::shared()),
            write_to_disk: false,
            fail_local_write: None,
            fail_document_write: None,
            downloads_response: None,
            fail_browser_download: None,
            fail_print: None,
            written_files: Vec::new(),
            written_documents: Vec::new(),
            downloads: Vec::new(),
            browser_downloads: Vec::new(),
            printed_titles: Vec::new(),
            printed_pdfs: Vec::new(),
            printed_html: Vec::new(),
        }
    }
}

impl ExportPlatformHost for FakeExportPlatform {
    fn platform(&self) -> PlatformKind {
        self.platform
    }

    fn print_available(&self) -> bool {
        self.print_available
    }

    fn default_save_folder(&self) -> String {
        self.default_save_folder.clone()
    }

    fn export_folder(&self) -> String {
        self.export_folder.clone()
    }

    fn paper_renderer(&self) -> Option<Rc<dyn PaperRenderer>> {
        self.renderer.clone()
    }

    fn write_local_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        if let Some(err) = &self.fail_local_write {
            return Err(err.clone());
        }
        if self.write_to_disk {
            if let Some(parent) = Path::new(path).parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(path, data).map_err(|e| e.to_string())?;
        }
        self.written_files.push((path.to_owned(), data.to_vec()));
        Ok(())
    }

    fn write_document_url(&mut self, url: &str, data: &[u8]) -> Result<(), String> {
        if let Some(err) = &self.fail_document_write {
            return Err(err.clone());
        }
        self.written_documents.push((url.to_owned(), data.to_vec()));
        Ok(())
    }

    fn save_to_downloads(
        &mut self,
        file_name: &str,
        mime: &str,
        data: &[u8],
    ) -> Option<Result<String, String>> {
        let response = self.downloads_response.clone()?;
        self.downloads
            .push((file_name.to_owned(), mime.to_owned(), data.to_vec()));
        Some(response)
    }

    fn download_in_browser(
        &mut self,
        file_name: &str,
        mime: &str,
        data: &[u8],
    ) -> Result<(), String> {
        if let Some(err) = &self.fail_browser_download {
            return Err(err.clone());
        }
        self.browser_downloads
            .push((file_name.to_owned(), mime.to_owned(), data.to_vec()));
        Ok(())
    }

    fn print_document(
        &mut self,
        document: &PaperDocument,
        title: &str,
        pdf_path: Option<&str>,
    ) -> Result<PrintOutcome, String> {
        if let Some(err) = &self.fail_print {
            return Err(err.clone());
        }
        self.printed_titles
            .push((title.to_owned(), pdf_path.map(str::to_owned)));
        if let Some(path) = pdf_path {
            let bytes = self
                .renderer
                .as_ref()
                .and_then(|r| r.render_pdf(document))
                .map(|p| p.data)
                .unwrap_or_else(|| b"%PDF-1.4\n%%EOF\n".to_vec());
            if let Some(parent) = Path::new(path).parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(path, bytes).map_err(|e| e.to_string())?;
        }
        Ok(self.print_outcome)
    }

    fn print_pdf_bytes(&mut self, title: &str, pdf_bytes: &[u8]) -> Result<(), String> {
        if let Some(err) = &self.fail_print {
            return Err(err.clone());
        }
        self.printed_pdfs
            .push((title.to_owned(), pdf_bytes.to_vec()));
        Ok(())
    }

    fn print_html_in_browser(&mut self, html: &[u8]) -> Result<(), String> {
        if let Some(err) = &self.fail_print {
            return Err(err.clone());
        }
        self.printed_html.push(html.to_vec());
        Ok(())
    }
}

// ---- FakeSettings -----------------------------------------------------------------------------

/// In-memory [`IoSettingsHost`] double.
#[derive(Debug)]
pub struct FakeSettings {
    pub ms_todo_client_id: String,
    pub ms_todo_authority: String,
    pub nextcloud_enabled: bool,
    pub nextcloud_server: String,
    pub nextcloud_user: String,
    pub nextcloud_folder: String,
    pub nextcloud_interval_minutes: i32,
    pub nextcloud_device_name: String,
    pub nextcloud_password: String,
    pub proposed_nextcloud_folder: String,
    pub folder_users: HashMap<String, String>,
    pub fail_password_write: bool,
    pub disable_everywhere_calls: Vec<bool>,
    pub syncthing_url: String,
    pub syncthing_api_key: String,
    pub fail_syncthing_key_write: bool,
}

impl Default for FakeSettings {
    fn default() -> Self {
        Self {
            ms_todo_client_id: String::new(),
            ms_todo_authority: String::new(),
            nextcloud_enabled: false,
            nextcloud_server: String::new(),
            nextcloud_user: String::new(),
            nextcloud_folder: String::new(),
            nextcloud_interval_minutes: 15,
            nextcloud_device_name: String::new(),
            nextcloud_password: String::new(),
            proposed_nextcloud_folder: "Notatki".to_owned(),
            folder_users: HashMap::new(),
            fail_password_write: false,
            disable_everywhere_calls: Vec::new(),
            syncthing_url: String::new(),
            syncthing_api_key: String::new(),
            fail_syncthing_key_write: false,
        }
    }
}

fn normalized_folder_key(folder: &str) -> String {
    folder.trim().trim_matches('/').to_lowercase()
}

fn folders_overlap(a: &str, b: &str) -> bool {
    let a = normalized_folder_key(a);
    let b = normalized_folder_key(b);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
}

impl IoSettingsHost for FakeSettings {
    fn ms_todo_client_id(&self) -> String {
        self.ms_todo_client_id.clone()
    }

    fn set_ms_todo_client_id(&mut self, value: &str) {
        self.ms_todo_client_id = value.to_owned();
    }

    fn ms_todo_authority(&self) -> String {
        self.ms_todo_authority.clone()
    }

    fn set_ms_todo_authority(&mut self, value: &str) {
        self.ms_todo_authority = value.to_owned();
    }

    fn nextcloud_enabled(&self) -> bool {
        self.nextcloud_enabled
    }

    fn nextcloud_server(&self) -> String {
        self.nextcloud_server.clone()
    }

    fn nextcloud_user(&self) -> String {
        self.nextcloud_user.clone()
    }

    fn nextcloud_folder(&self) -> String {
        self.nextcloud_folder.clone()
    }

    fn nextcloud_interval_minutes(&self) -> i32 {
        self.nextcloud_interval_minutes
    }

    fn nextcloud_device_name(&self) -> String {
        self.nextcloud_device_name.clone()
    }

    fn nextcloud_password_set(&self) -> bool {
        !self.nextcloud_password.is_empty()
    }

    fn nextcloud_password(&self) -> String {
        self.nextcloud_password.clone()
    }

    fn proposed_nextcloud_folder(&self) -> String {
        if !self.nextcloud_folder.is_empty() {
            self.nextcloud_folder.clone()
        } else if !self.proposed_nextcloud_folder.is_empty() {
            self.proposed_nextcloud_folder.clone()
        } else {
            "Notatki".to_owned()
        }
    }

    fn nextcloud_folder_user(&self, folder: &str) -> String {
        for (taken, notebook) in &self.folder_users {
            if folders_overlap(taken, folder) {
                return notebook.clone();
            }
        }
        String::new()
    }

    fn set_nextcloud_password(&mut self, password: &str) -> bool {
        if self.fail_password_write {
            return false;
        }
        self.nextcloud_password = password.to_owned();
        true
    }

    fn set_nextcloud_settings(
        &mut self,
        enabled: bool,
        server: &str,
        user: &str,
        folder: &str,
        interval_minutes: i32,
        device_name: &str,
    ) {
        self.nextcloud_enabled = enabled;
        self.nextcloud_server = server.to_owned();
        self.nextcloud_user = user.to_owned();
        self.nextcloud_folder = folder.to_owned();
        self.nextcloud_interval_minutes = interval_minutes;
        self.nextcloud_device_name = device_name.to_owned();
    }

    fn disable_nextcloud_everywhere(&mut self, except_current: bool) {
        self.disable_everywhere_calls.push(except_current);
        if !except_current {
            self.nextcloud_enabled = false;
        }
    }

    fn syncthing_url(&self) -> String {
        self.syncthing_url.clone()
    }

    fn set_syncthing_url(&mut self, url: &str) {
        self.syncthing_url = url.to_owned();
    }

    fn syncthing_api_key(&self) -> String {
        self.syncthing_api_key.clone()
    }

    fn set_syncthing_api_key(&mut self, key: &str) -> bool {
        if self.fail_syncthing_key_write {
            return false;
        }
        self.syncthing_api_key = key.to_owned();
        true
    }

    fn clear_syncthing_api_key(&mut self) -> bool {
        if self.fail_syncthing_key_write {
            return false;
        }
        self.syncthing_api_key.clear();
        true
    }
}

// ---- FakeDocumentProvider ---------------------------------------------------------------------

/// In-memory [`DocumentProvider`] double for testing `content://` / virtual trees and cycles.
#[derive(Debug, Default)]
pub struct FakeDocumentProvider {
    pub trees: HashMap<String, String>,
    pub entries: HashMap<String, DocumentEntry>,
    pub children: HashMap<String, Vec<DocumentEntry>>,
    pub data: HashMap<String, Vec<u8>>,
    pub read_errors: HashMap<String, String>,
    pub listings: AtomicU64,
    pub reads: AtomicU64,
}

impl FakeDocumentProvider {
    pub fn add_tree(&mut self, tree_uri: &str, root_uri: &str, name: &str) {
        self.trees.insert(tree_uri.to_owned(), root_uri.to_owned());
        self.add_dir(root_uri, name, Vec::new());
    }

    pub fn add_dir(&mut self, uri: &str, name: &str, kids: Vec<DocumentEntry>) -> DocumentEntry {
        let entry = DocumentEntry {
            uri: uri.to_owned(),
            name: name.to_owned(),
            is_dir: true,
            size: -1,
            is_virtual: false,
        };
        self.entries.insert(uri.to_owned(), entry.clone());
        self.children.insert(uri.to_owned(), kids);
        entry
    }

    pub fn add_child(&mut self, parent_uri: &str, child: DocumentEntry) {
        self.children
            .entry(parent_uri.to_owned())
            .or_default()
            .push(child);
    }

    pub fn add_file(&mut self, uri: &str, name: &str, bytes: Vec<u8>) -> DocumentEntry {
        let entry = DocumentEntry {
            uri: uri.to_owned(),
            name: name.to_owned(),
            is_dir: false,
            size: bytes.len() as i64,
            is_virtual: false,
        };
        self.entries.insert(uri.to_owned(), entry.clone());
        self.data.insert(uri.to_owned(), bytes);
        entry
    }

    pub fn add_file_unknown_size(
        &mut self,
        uri: &str,
        name: &str,
        bytes: Vec<u8>,
    ) -> DocumentEntry {
        let entry = DocumentEntry {
            uri: uri.to_owned(),
            name: name.to_owned(),
            is_dir: false,
            size: -1,
            is_virtual: false,
        };
        self.entries.insert(uri.to_owned(), entry.clone());
        self.data.insert(uri.to_owned(), bytes);
        entry
    }

    pub fn add_virtual(&mut self, uri: &str, name: &str) -> DocumentEntry {
        let entry = DocumentEntry {
            uri: uri.to_owned(),
            name: name.to_owned(),
            is_dir: false,
            size: -1,
            is_virtual: true,
        };
        self.entries.insert(uri.to_owned(), entry.clone());
        entry
    }
}

impl DocumentProvider for FakeDocumentProvider {
    fn stat(&self, url: &Url) -> Result<DocumentEntry, String> {
        let raw = url.to_encoded();
        let uri = self.trees.get(&raw).cloned().unwrap_or(raw);
        self.entries
            .get(&uri)
            .cloned()
            .ok_or_else(|| format!("unknown document: {uri}"))
    }

    fn children(&self, folder: &DocumentEntry) -> Result<Vec<DocumentEntry>, String> {
        self.listings.fetch_add(1, Ordering::Relaxed);
        Ok(self.children.get(&folder.uri).cloned().unwrap_or_default())
    }

    fn read(&self, file: &DocumentEntry, max_bytes: i64) -> Result<Vec<u8>, String> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        if let Some(err) = self.read_errors.get(&file.uri) {
            return Err(err.clone());
        }
        let bytes = self
            .data
            .get(&file.uri)
            .ok_or_else(|| format!("missing data: {}", file.uri))?;
        if max_bytes >= 0 {
            let cap = usize::try_from(max_bytes)
                .unwrap_or(usize::MAX)
                .saturating_add(1)
                .min(bytes.len());
            return Ok(bytes[..cap].to_vec());
        }
        Ok(bytes.clone())
    }
}
