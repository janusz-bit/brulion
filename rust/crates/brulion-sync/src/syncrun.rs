//! One run of the [`SyncEngine`](crate::SyncEngine) (`syncrun_p.h`, `syncrun.cpp`): list both
//! sides, decide per path ([`plan_sync`]), transfer, merge, record. Moves and folders are in
//! [`crate::syncfolders`].
//!
//! Order: list both sides, load the states, adopt the case-only folder renames of the server,
//! the empty-side guard, adopt the folder and file renames of the server, recognise local folder
//! renames; then (Transfer) the folder renames are moved on the server, the local file renames
//! are recognised and moved there too, the groups without a deletion run first, the mass-deletion
//! guard looks at what they transferred, the groups with a deletion follow, and last the folders.
//!
//! The run is shared (`Rc<RefCell<Run>>`); every asynchronous step goes through [`guarded`]: it
//! does nothing once the run finished or the engine is gone, and ends the run with NotReady
//! when the vault, the client or the store went away.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_log::redact;
use brulion_qtjson::{Object, Value, parse};
use brulion_text::{Fnv1a64, content_hash, fnv1a64_hex};
use brulion_util::strings::utf16_cmp;
use brulion_vault::config::{
    NOTEBOOK_SETTINGS_FILES, VAULT_CONFIG_PATH, VAULT_DICTIONARY_PATH, is_chat_data_file,
    is_notebook_data_file, is_notebook_settings_file,
};
use brulion_vault::fs::VaultFs;
use brulion_vault::localstore::LocalStore;
use brulion_vault::types::{ChangeSource, FileStat, VaultPath};
use brulion_vault::{PIECE_BYTES, Vault};

use crate::conflicts::{conflict_copy_path, parse_brulion_conflict};
use crate::errors::*;
use crate::merge::{merge_json3, merge_word_set3, merge3};
use crate::pool::JobPool;
use crate::remote::*;
use crate::syncengine::*;
use crate::synctypes::*;

/// Tracked files (besides the vault config) before the "one side suddenly empty" guard applies.
pub(crate) const EMPTY_SIDE_GUARD_MIN: i32 = 2;
/// Attempts to merge when the remote file keeps changing under us (HTTP 412).
const MAX_MERGE_ATTEMPTS: i32 = 3;
/// Slowest requests kept per run.
const SLOWEST_KEPT: usize = 5;

pub(crate) type RunRc = Rc<RefCell<Run>>;

/// The local file as read for this run.
#[derive(Debug, Clone, Default)]
pub(crate) struct LocalSnap {
    pub is_text: bool,
    pub hash: String,
    pub stat: FileStat,
    /// is_text: the decoded content.
    pub text: String,
    /// Raw content (empty when not read: unchanged binary file).
    pub bytes: Vec<u8>,
    pub has_bytes: bool,
}

impl LocalSnap {
    fn text_if_text(&self) -> Option<String> {
        self.is_text.then(|| self.text.clone())
    }
}

/// What one path's processing ended with.
#[derive(Debug, Clone)]
pub(crate) enum Outcome {
    Done,
    Skipped,
    Failed {
        code: String,
        message: String,
        status: i32,
    },
    Fatal(WebDavError),
}

impl Outcome {
    fn failed(code: &str, message: impl Into<String>) -> Self {
        Outcome::Failed {
            code: code.to_owned(),
            message: message.into(),
            status: 0,
        }
    }

    fn from_error(error: &WebDavError) -> Self {
        if error.is_fatal() {
            Outcome::Fatal(error.clone())
        } else {
            Outcome::Failed {
                code: web_dav_error_code_name(error.code).to_owned(),
                message: error.message.clone(),
                status: error.status,
            }
        }
    }
}

type Done = Rc<dyn Fn(Outcome)>;
type Retry = Rc<dyn Fn()>;

/// Everything known about one path while processing it.
#[derive(Debug, Clone, Default)]
pub(crate) struct PathCtx {
    pub path: VaultPath,
    pub snap: Option<LocalSnap>,
    /// As listed (may be outdated).
    pub remote: Option<RemoteEntry>,
    pub state: Option<SyncFileState>,
}

/// A download kept in a staging file of the vault, not in memory; removed when the last copy
/// goes, unless taken by the vault.
pub(crate) struct StagedDownload {
    fs: Arc<dyn VaultFs>,
    pub file: RefCell<String>,
    pub size: std::cell::Cell<i64>,
    pub hash: RefCell<String>,
    pub error: RefCell<String>,
}

impl std::fmt::Debug for StagedDownload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StagedDownload")
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

impl StagedDownload {
    fn take(&self) -> String {
        std::mem::take(&mut *self.file.borrow_mut())
    }
}

impl Drop for StagedDownload {
    fn drop(&mut self) {
        let file = self.file.borrow();
        if !file.is_empty() {
            self.fs.remove_file(&file);
        }
    }
}

/// Content of the remote file as fetched by GET.
#[derive(Debug, Clone, Default)]
pub(crate) struct RemoteContent {
    /// Empty when `staged`.
    pub data: Vec<u8>,
    pub staged: Option<Rc<StagedDownload>>,
    /// Stored as SyncFileState::remote_etag.
    pub version: String,
    /// Usable for If-Match ("" when the server has none).
    pub etag: String,
    pub error: WebDavError,
    /// The download could not be kept locally: no remote failure.
    pub write_error: String,
}

impl RemoteContent {
    fn size(&self) -> i64 {
        self.staged
            .as_ref()
            .map_or(self.data.len() as i64, |s| s.size.get())
    }
    fn hash(&self) -> String {
        self.staged
            .as_ref()
            .map_or_else(|| fnv1a64_hex(&self.data), |s| s.hash.borrow().clone())
    }
}

/// Decoded text (for text paths that are valid UTF-8) and the content hash of some bytes.
pub(crate) struct Content {
    pub text: Option<String>,
    pub hash: String,
}

#[derive(Debug, Default)]
pub(crate) struct ReadResult {
    pub snap: Option<LocalSnap>,
    pub vanished: bool,
    pub error: String,
}

/// A folder (or file) renamed or moved on one side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FolderMove {
    pub from: VaultPath,
    pub to: VaultPath,
}

/// One run.
pub(crate) struct Run {
    pub engine: Option<Weak<RefCell<crate::syncengine::EngineInner>>>,
    pub options: SyncRunOptions,
    pub report: SyncReport,
    pub local: BTreeMap<VaultPath, FileStat>,
    pub remote: BTreeMap<VaultPath, RemoteEntry>,
    pub states: BTreeMap<VaultPath, SyncFileState>,
    /// Every entry of the server as this run knows it.
    pub remote_all: BTreeMap<VaultPath, RemoteEntry>,
    pub folder_states: BTreeSet<VaultPath>,
    /// The rename journal: new local path -> synced path.
    pub renamed_here: BTreeMap<VaultPath, VaultPath>,
    pub moves: Vec<FolderMove>,
    pub file_moves: Vec<FolderMove>,
    pub uploaded_new: BTreeMap<String, i32>,
    pub downloaded_new: BTreeMap<String, i32>,
    pub later_groups: Vec<Vec<String>>,
    /// The deferred groups to run again once the collected deletions match
    /// `SyncRunOptions::expected_deletions`.
    pub replay_groups: Option<Vec<Vec<String>>>,
    pub recheck_remote_empty: bool,
    pub local_looked_empty: bool,
    pub remote_looked_empty: bool,
    pub pool: Option<JobPool>,
    pub done: i32,
    pub total: i32,
    pub cancelled: bool,
    pub finished: bool,
    pub hold_deletions: bool,
    pub store_lock: Option<Box<dyn Any>>,
    pub run_started: i64,
    pub activity_started: i64,
    pub phase: Option<SyncPhaseTime>,
    pub phase_bytes: i64,
    pub active: Vec<VaultPath>,
    pub remote_entries: i32,
}

// ---------------------------------------------------------------------------------------------
// Access

pub(crate) fn engine(rc: &RunRc) -> Option<crate::syncengine::EngineRc> {
    rc.borrow().engine.as_ref().and_then(Weak::upgrade)
}

pub(crate) fn vault(rc: &RunRc) -> Option<Rc<RefCell<Vault>>> {
    engine(rc).and_then(|e| e.borrow().vault.upgrade())
}

pub(crate) fn remote(rc: &RunRc) -> Option<Rc<dyn Remote>> {
    engine(rc).and_then(|e| e.borrow().remote.upgrade())
}

pub(crate) fn store(rc: &RunRc) -> Option<Rc<RefCell<LocalStore>>> {
    engine(rc).and_then(|e| e.borrow().store.upgrade())
}

/// The vault (alive: [`guarded`] checked it).
pub(crate) fn v(rc: &RunRc) -> Rc<RefCell<Vault>> {
    vault(rc).expect("vault")
}
pub(crate) fn r(rc: &RunRc) -> Rc<dyn Remote> {
    remote(rc).expect("remote")
}
pub(crate) fn st(rc: &RunRc) -> Rc<RefCell<LocalStore>> {
    store(rc).expect("store")
}

pub(crate) fn now(rc: &RunRc) -> SyncTime {
    let clock = engine(rc).map(|e| e.borrow().clock.clone());
    match clock {
        Some(clock) => clock(),
        None => SyncTime {
            local: brulion_qt::IsoDateTime {
                year: 1970,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0,
                second: 0,
                msec: 0,
                zone: brulion_qt::IsoZone::Utc,
            },
            ms: 0,
        },
    }
}

fn monotonic(rc: &RunRc) -> i64 {
    let clock = engine(rc).map(|e| e.borrow().monotonic.clone());
    clock.map_or(0, |c| c())
}

pub(crate) fn post(rc: &RunRc, task: Task) {
    if let Some(e) = engine(rc) {
        let post = e.borrow().post.clone();
        post(task);
    }
}

fn setting<T>(rc: &RunRc, f: impl Fn(&crate::syncengine::EngineInner) -> T, default: T) -> T {
    engine(rc).map_or(default, |e| f(&e.borrow()))
}
pub(crate) fn max_file_size(rc: &RunRc) -> i64 {
    setting(rc, |e| e.max_file_size, 0)
}
pub(crate) fn max_base_size(rc: &RunRc) -> i64 {
    setting(rc, |e| e.max_base_size, 0)
}
fn stream_above(rc: &RunRc) -> i64 {
    setting(rc, |e| e.stream_above, 0)
}
fn concurrency(rc: &RunRc) -> i32 {
    setting(rc, |e| e.concurrency, 1)
}
pub(crate) fn device(rc: &RunRc) -> String {
    setting(rc, |e| e.device.clone(), String::new())
}

fn deps_alive(rc: &RunRc) -> bool {
    vault(rc).is_some() && remote(rc).is_some() && store(rc).is_some()
}

/// A continuation that runs only while the run goes on (see the module's documentation).
pub(crate) fn guarded<T: 'static>(
    rc: &RunRc,
    f: impl FnOnce(&RunRc, T) + 'static,
) -> Box<dyn FnOnce(T)> {
    let rc = rc.clone();
    Box::new(move |arg| {
        if rc.borrow().finished || engine(&rc).is_none() {
            return;
        }
        if !deps_alive(&rc) {
            dependency_lost(&rc);
            return;
        }
        f(&rc, arg);
    })
}

pub(crate) fn new_run(
    engine: &crate::syncengine::EngineRc,
    options: SyncRunOptions,
    number: i32,
) -> RunRc {
    let start = (engine.borrow().monotonic.clone())();
    let report = SyncReport {
        run_number: number,
        trigger: options.trigger,
        ..SyncReport::default()
    };
    Rc::new(RefCell::new(Run {
        engine: Some(Rc::downgrade(engine)),
        options,
        report,
        local: BTreeMap::new(),
        remote: BTreeMap::new(),
        states: BTreeMap::new(),
        remote_all: BTreeMap::new(),
        folder_states: BTreeSet::new(),
        renamed_here: BTreeMap::new(),
        moves: Vec::new(),
        file_moves: Vec::new(),
        uploaded_new: BTreeMap::new(),
        downloaded_new: BTreeMap::new(),
        later_groups: Vec::new(),
        replay_groups: None,
        recheck_remote_empty: false,
        local_looked_empty: false,
        remote_looked_empty: false,
        pool: None,
        done: 0,
        total: 0,
        cancelled: false,
        finished: false,
        hold_deletions: false,
        store_lock: None,
        run_started: start,
        activity_started: start,
        phase: None,
        phase_bytes: 0,
        active: Vec::new(),
        remote_entries: 0,
    }))
}

// ---------------------------------------------------------------------------------------------
// Instrumentation

pub(crate) fn activity(rc: &RunRc) -> SyncActivity {
    let t = monotonic(rc);
    let r = rc.borrow();
    let mut a = SyncActivity {
        running: !r.finished,
        run_number: r.report.run_number,
        idle_ms: t - r.activity_started,
        ..SyncActivity::default()
    };
    drop(r);
    if let Some(remote) = remote(rc) {
        a.requests_in_flight = remote.requests_in_flight();
        a.waiting_for = remote.in_flight(4);
        if a.requests_in_flight > 0 {
            a.idle_ms = a.idle_ms.min(remote.idle_ms());
        }
    }
    a
}

fn begin_phase(rc: &RunRc, phase: SyncPhase) {
    end_phase(rc, 0);
    let t = monotonic(rc);
    let mut r = rc.borrow_mut();
    let start_ms = t - r.run_started;
    r.phase = Some(SyncPhaseTime {
        phase,
        start_ms,
        ..SyncPhaseTime::default()
    });
    r.phase_bytes = r.report.stats.bytes_sent + r.report.stats.bytes_received;
}

fn end_phase(rc: &RunRc, items: i32) {
    let t = monotonic(rc);
    let mut r = rc.borrow_mut();
    let Some(mut time) = r.phase.take() else {
        return;
    };
    time.duration_ms = t - r.run_started - time.start_ms;
    time.items = items;
    time.bytes = r.report.stats.bytes_sent + r.report.stats.bytes_received - r.phase_bytes;
    r.report.phases.push(time);
}

pub(crate) fn on_exchange(rc: &RunRc, exchange: &HttpExchange) {
    let t = monotonic(rc);
    let mut r = rc.borrow_mut();
    let stall = t - r.activity_started;
    r.report.stats.longest_stall_ms = r.report.stats.longest_stall_ms.max(stall);
    r.activity_started = t;
    let st = &mut r.report.stats;
    st.requests += 1;
    *st.requests_by_method
        .entry(exchange.method.clone())
        .or_default() += 1;
    st.request_ms += exchange.elapsed_ms;
    st.bytes_sent += exchange.bytes_sent;
    st.bytes_received += exchange.bytes_received;
    if exchange.method == "PROPFIND" {
        st.listing_bytes += exchange.bytes_received;
    }
    if exchange.timed_out {
        st.timeouts += 1;
    }
    let s = exchange.status;
    let expected = s == 404
        || s == 412
        || (exchange.method == "MKCOL" && (s == 405 || s == 409))
        || (exchange.method == "MOVE" && (s == 405 || s == 501));
    if s == 0 || (s >= 400 && !expected) {
        st.failed_requests += 1;
    }
    if !exchange.protocol.is_empty() {
        st.protocol = exchange.protocol.clone();
    }
    let request = SyncRequestTime {
        method: exchange.method.clone(),
        path: exchange.path.clone(),
        status: s,
        ms: exchange.elapsed_ms,
        bytes: exchange.bytes_sent + exchange.bytes_received,
    };
    let at = st.slowest.iter().position(|x| x.ms < request.ms);
    if at.is_some() || st.slowest.len() < SLOWEST_KEPT {
        st.slowest.insert(at.unwrap_or(st.slowest.len()), request);
        st.slowest.truncate(SLOWEST_KEPT);
    }
}

fn note_precondition_retry(rc: &RunRc) {
    rc.borrow_mut().report.stats.precondition_retries += 1;
}

pub(crate) fn progress(rc: &RunRc, phase: ProgressPhase, done: i32, total: i32, path: &str) {
    let t = monotonic(rc);
    let p = {
        let mut r = rc.borrow_mut();
        r.activity_started = t;
        SyncProgress {
            phase,
            done,
            total,
            path: path.to_owned(),
            active: r.active.clone(),
            remote_entries: r.remote_entries,
            bytes_done: r.report.stats.bytes_sent + r.report.stats.bytes_received,
            changes: r.report.change_count() as i32,
            errors: r.report.errors.len() as i32,
            elapsed_ms: t - r.run_started,
        }
    };
    let callback = rc.borrow().options.on_progress.clone();
    if let Some(callback) = callback {
        callback(&p);
    }
    if let Some(e) = engine(rc) {
        emit_progress(&e, &p);
    }
}

// ---------------------------------------------------------------------------------------------
// Phases

pub(crate) fn dependency_lost(rc: &RunRc) {
    {
        let mut r = rc.borrow_mut();
        if r.finished || r.engine.is_none() {
            return;
        }
        r.report.sync_error = SyncError::new(
            SyncErrorCode::NotReady,
            "The vault, WebDAV client or store went away during sync",
        );
    }
    finish(rc);
}

pub(crate) fn start(rc: &RunRc) {
    let started = now(rc).local;
    rc.borrow_mut().report.started = Some(started);
    let open = vault(rc).is_some_and(|v| v.borrow().is_open());
    if !open || remote(rc).is_none() || store(rc).is_none() {
        refuse(
            rc,
            SyncErrorCode::NotReady,
            "Sync needs an open vault, a WebDAV client and a store".to_owned(),
        );
        return;
    }
    if !v(rc).borrow().is_storage_available() {
        let root = v(rc).borrow().root_path().to_owned();
        refuse(
            rc,
            SyncErrorCode::VaultUnavailable,
            format!("The vault folder is missing or on another storage: {root}"),
        );
        return;
    }
    if !lock_store(rc) {
        refuse(
            rc,
            SyncErrorCode::OtherProcess,
            "Another process of this device is syncing this notebook".to_owned(),
        );
        return;
    }
    begin_phase(rc, SyncPhase::Connect);
    progress(rc, ProgressPhase::Connecting, 0, 0, "");
    check_remote_identity(rc);
    begin_phase(rc, SyncPhase::ListRemote);
    progress(rc, ProgressPhase::Listing, 0, 1, "");
    list_remote(rc);
}

fn refuse(rc: &RunRc, code: SyncErrorCode, message: String) {
    rc.borrow_mut().report.sync_error = SyncError::new(code, message);
    let me = rc.clone();
    post(rc, Box::new(move || finish(&me)));
}

fn lock_store(rc: &RunRc) -> bool {
    let store = st(rc);
    if !store.borrow().is_persistent() {
        return true;
    }
    let locker = engine(rc).and_then(|e| e.borrow().locker.clone());
    if let Some(locker) = locker {
        let path = format!("{}.sync-lock", store.borrow().file_path());
        match locker(&path) {
            LockAttempt::Busy => return false,
            LockAttempt::Held(lock) => rc.borrow_mut().store_lock = Some(lock),
            LockAttempt::Unavailable => {}
        }
    }
    store.borrow_mut().reload();
    true
}

pub(crate) fn cancel(rc: &RunRc) {
    let pool = {
        let mut r = rc.borrow_mut();
        r.cancelled = true;
        r.pool.clone()
    };
    if let Some(pool) = pool {
        pool.stop();
    }
}

pub(crate) fn abandon(rc: &RunRc) {
    let pool = {
        let mut r = rc.borrow_mut();
        r.finished = true;
        r.engine = None;
        r.store_lock = None;
        r.pool.take()
    };
    if let Some(pool) = pool {
        pool.stop();
    }
}

fn check_remote_identity(rc: &RunRc) {
    let store = st(rc);
    let meta = store.borrow().get(META_KEY);
    let identity = r(rc).identity();
    let start_over = rc.borrow().options.start_over;
    if start_over {
        if let Some(e) = engine(rc) {
            reset_state(&e);
        }
    } else if meta.is_object() && meta.get("remote").to_qstring() == identity {
        return;
    } else if !meta.is_undefined()
        && let Some(e) = engine(rc)
    {
        reset_state(&e);
    }
    let mut o = Object::new();
    o.insert("remote", Value::String(identity.as_str().into()));
    store.borrow_mut().set(META_KEY, Value::Object(o));
}

/// Remote folders not worth listing (ignored ones; ".brulion" holds the config).
fn skip_remote_dir(path: &str) -> bool {
    path != ".brulion" && !is_syncable_path(path)
}

fn list_remote(rc: &RunRc) {
    let weak = Rc::downgrade(rc);
    let weak2 = Rc::downgrade(rc);
    let options = ListOptions {
        skip_dir: Some(Box::new(skip_remote_dir)),
        cancelled: Some(Box::new(move || {
            weak.upgrade().is_none_or(|run| {
                let r = run.borrow();
                r.cancelled || r.engine.is_none()
            })
        })),
        on_progress: Some(Box::new(move |done, known, entries| {
            let Some(run) = weak2.upgrade() else {
                return;
            };
            if run.borrow().finished || run.borrow().engine.is_none() {
                return;
            }
            run.borrow_mut().remote_entries = entries;
            progress(&run, ProgressPhase::Listing, done, known, "");
        })),
    };
    r(rc).list(
        options,
        guarded(rc, |rc, result: ListResult| {
            if rc.borrow().cancelled || result.error.is(WebDavErrorCode::Cancelled) {
                rc.borrow_mut().cancelled = true;
                finish(rc);
                return;
            }
            if result.error.is(WebDavErrorCode::NotFound) {
                // First sync into a folder that does not exist yet.
                r(rc).ensure_base(guarded(rc, |rc, error: WebDavError| {
                    if error.is_error() {
                        rc.borrow_mut().report.remote_error = error;
                        finish(rc);
                        return;
                    }
                    on_listed(rc, Vec::new());
                }));
                return;
            }
            if result.error.is_error() {
                rc.borrow_mut().report.remote_error = result.error;
                finish(rc);
                return;
            }
            on_listed(rc, result.entries);
        }),
    );
}

fn on_listed(rc: &RunRc, entries: Vec<RemoteEntry>) {
    let folders = {
        let mut r = rc.borrow_mut();
        let mut folders = 1;
        for entry in entries {
            if entry.is_dir {
                folders += 1;
            }
            if !entry.is_dir && is_syncable_path(&entry.path) {
                r.remote.insert(entry.path.clone(), entry.clone());
            }
            r.remote_all.insert(entry.path.clone(), entry);
        }
        r.report.stats.remote_folders = folders;
        r.report.stats.remote_files = r.remote.len() as i32;
        folders
    };
    end_phase(rc, folders);
    begin_phase(rc, SyncPhase::ListLocal);
    progress(rc, ProgressPhase::ListingLocal, 0, 0, "");
    list_local(rc);
    let local = rc.borrow().local.len() as i32;
    rc.borrow_mut().report.stats.local_files = local;
    end_phase(rc, local);
    begin_phase(rc, SyncPhase::Compare);
    progress(rc, ProgressPhase::Comparing, 0, 0, "");
    load_states(rc);
    let tracked = rc.borrow().states.len() as i32;
    rc.borrow_mut().report.stats.tracked_files = tracked;
    if rc.borrow().cancelled {
        finish(rc);
        return;
    }
    crate::syncfolders::adopt_case_only_folder_renames(rc);
    // The guard first: a side that looked empty makes the folder renames stricter.
    if !rc.borrow().options.allow_empty_side && !guard_empty_sides(rc) {
        finish(rc);
        return;
    }
    crate::syncfolders::adopt_remote_folder_moves(rc);
    crate::syncfolders::adopt_remote_file_moves(rc);
    let moves = crate::syncfolders::find_folder_moves(rc);
    rc.borrow_mut().moves = moves;
    let tracked = rc.borrow().states.len() as i32;
    end_phase(rc, tracked);
    start_transfer(rc);
}

fn list_local(rc: &RunRc) {
    let vault = v(rc);
    let mut vault = vault.borrow_mut();
    if vault.is_watching() {
        vault.rescan();
    }
    let mut files = vault.files();
    // files() omits .brulion/**; notebook_data_files() adds config, dictionary, and comments,
    // chat_data_files() the persisted AI chat threads (.brulion/chats/*.json).
    files.extend(vault.notebook_data_files());
    files.extend(vault.chat_data_files());
    let mut r = rc.borrow_mut();
    for stat in files {
        if !stat.is_dir && is_syncable_path(&stat.path) {
            r.local.insert(stat.path.clone(), stat);
        }
    }
}

fn load_states(rc: &RunRc) {
    let store = st(rc);
    let prefix = state_key("");
    let values = store.borrow().values(&prefix);
    {
        let mut r = rc.borrow_mut();
        for (key, value) in values.iter() {
            let path = &key.as_str()[prefix.len()..];
            if let Some(state) = value.as_object().and_then(SyncFileState::from_json)
                && is_syncable_path(path)
            {
                r.states.insert(path.to_owned(), state);
            }
        }
        let folder_prefix = folder_key("");
        for key in store.borrow().keys(&folder_prefix) {
            let path = &key[folder_prefix.len()..];
            if is_syncable_path(path) {
                r.folder_states.insert(path.to_owned());
            }
        }
    }
    // The rename journal; an entry whose rename was synced or whose old path was forgotten is
    // done.
    let renamed_prefix = renamed_key("");
    let renamed = store.borrow().values(&renamed_prefix);
    for (key, value) in renamed.iter() {
        let to = key.as_str()[renamed_prefix.len()..].to_owned();
        let from = value.get("from").to_qstring();
        let done = {
            let r = rc.borrow();
            from.is_empty()
                || from == to
                || r.states.contains_key(&to)
                || !r.states.contains_key(&from)
        };
        if done {
            store.borrow_mut().remove(key.as_str());
        } else {
            rc.borrow_mut().renamed_here.insert(to, from);
        }
    }
    backfill_remote_ids(rc);
}

fn backfill_remote_ids(rc: &RunRc) {
    let store = st(rc);
    let mut r = rc.borrow_mut();
    let r = &mut *r;
    for (path, state) in r.states.iter_mut() {
        let Some(remote) = r.remote.get(path) else {
            continue;
        };
        if remote.file_id.is_empty()
            || remote.file_id == state.remote_id
            || remote_version(remote) != state.remote_etag
        {
            continue;
        }
        state.remote_id = remote.file_id.clone();
        store
            .borrow_mut()
            .set(&state_key(path), Value::Object(state.to_json()));
    }
}

fn guard_empty_sides(rc: &RunRc) -> bool {
    let mut tracked = 0;
    let mut only_remote = Vec::new();
    let mut only_local = Vec::new();
    let (mut local_has, mut remote_has) = (false, false);
    {
        let r = rc.borrow();
        for path in r.states.keys() {
            if is_notebook_settings_file(path) {
                continue;
            }
            tracked += 1;
            let has_local = r.local.contains_key(path);
            let has_remote = r.remote.contains_key(path);
            local_has |= has_local;
            remote_has |= has_remote;
            if has_remote && !has_local {
                only_remote.push(path.clone());
            } else if has_local && !has_remote {
                only_local.push(path.clone());
            }
        }
    }
    if tracked < EMPTY_SIDE_GUARD_MIN {
        return true;
    }
    if !local_has && remote_has {
        let wanted: Vec<SyncFileState> = {
            let r = rc.borrow();
            only_remote.iter().map(|p| r.states[p].clone()).collect()
        };
        let mut here = crate::syncfolders::new_local_hashes(rc, &wanted);
        let moved = crate::syncfolders::count_moved(rc, &only_remote, true, &mut here);
        if moved * 2 > only_remote.len() as i32 {
            rc.borrow_mut().local_looked_empty = true;
            return true;
        }
        rc.borrow_mut().report.sync_error = SyncError::new(
            SyncErrorCode::LocalEmpty,
            format!(
                "None of the {tracked} files synced before exist locally; refusing to delete them on the server"
            ),
        );
        return false;
    }
    if !remote_has && local_has {
        let mut none = BTreeMap::new();
        let moved = crate::syncfolders::count_moved(rc, &only_local, false, &mut none);
        if moved * 2 > only_local.len() as i32 {
            rc.borrow_mut().remote_looked_empty = true;
            return true;
        }
        // New files of the same sizes on the server may be the moved ones: decided by their
        // content after the first pass.
        let plausible = {
            let r = rc.borrow();
            let mut sizes: BTreeMap<i64, i32> = BTreeMap::new();
            for (path, entry) in &r.remote {
                if !r.states.contains_key(path) {
                    *sizes.entry(entry.size).or_default() += 1;
                }
            }
            let mut plausible = 0;
            for path in &only_local {
                let left = sizes.entry(r.states[path].size).or_default();
                if *left > 0 {
                    *left -= 1;
                    plausible += 1;
                }
            }
            plausible
        };
        if plausible * 2 > only_local.len() as i32 {
            let mut r = rc.borrow_mut();
            r.recheck_remote_empty = true;
            r.remote_looked_empty = true;
            return true;
        }
        rc.borrow_mut().report.sync_error = SyncError::new(
            SyncErrorCode::RemoteEmpty,
            format!(
                "None of the {tracked} files synced before exist on the server; refusing to delete them locally"
            ),
        );
        return false;
    }
    true
}

fn recheck_remote_empty(rc: &RunRc) -> bool {
    let (only_local, mut arrived) = {
        let r = rc.borrow();
        let only_local: Vec<VaultPath> = r
            .states
            .keys()
            .filter(|p| {
                !is_notebook_settings_file(p)
                    && r.local.contains_key(*p)
                    && !r.remote.contains_key(*p)
            })
            .cloned()
            .collect();
        (only_local, r.downloaded_new.clone())
    };
    let moved = crate::syncfolders::count_moved(rc, &only_local, false, &mut arrived);
    if only_local.is_empty() || moved * 2 > only_local.len() as i32 {
        return true;
    }
    rc.borrow_mut().report.sync_error = SyncError::new(
        SyncErrorCode::RemoteEmpty,
        format!(
            "None of the {} files synced before exist on the server; refusing to delete them locally",
            only_local.len()
        ),
    );
    false
}

/// The mass-deletion rule.
pub(crate) fn trips_mass_deletion_guard(deletions: i32, files: i32) -> bool {
    if deletions <= 0 {
        return false;
    }
    if deletions >= files && deletions >= EMPTY_SIDE_GUARD_MIN {
        return true;
    }
    deletions >= MASS_DELETION_MIN_FILES
        && f64::from(deletions) > f64::from(files) * MASS_DELETION_RATIO
}

fn count_without_config<V>(files: &BTreeMap<VaultPath, V>) -> i32 {
    files.len() as i32
        - NOTEBOOK_SETTINGS_FILES
            .iter()
            .filter(|p| files.contains_key(**p))
            .count() as i32
}

fn guard_mass_deletion(rc: &RunRc) {
    {
        let mut r = rc.borrow_mut();
        if r.options.confirm_deletions && r.options.expected_deletions.is_some() {
            // Approved deletions: collect what this run would delete first, deleting nothing,
            // and run the deferred groups again only when it is the approved list.
            r.hold_deletions = true;
            r.replay_groups = Some(r.later_groups.clone());
            return;
        }
        if r.options.confirm_deletions || r.options.allow_empty_side {
            return;
        }
    }
    let max_size = max_file_size(rc);
    let mut local_deletions = Vec::new();
    let mut remote_deletions = Vec::new();
    let candidates: Vec<(
        VaultPath,
        SyncFileState,
        Option<FileStat>,
        Option<RemoteEntry>,
    )> = {
        let r = rc.borrow();
        r.states
            .iter()
            .filter(|(p, _)| !is_notebook_settings_file(p))
            .map(|(p, s)| {
                (
                    p.clone(),
                    s.clone(),
                    r.local.get(p).cloned(),
                    r.remote.get(p).cloned(),
                )
            })
            .collect()
    };
    for (path, state, local, remote) in candidates {
        match (local, remote) {
            (None, Some(remote)) => {
                if remote.size <= max_size && remote_version(&remote) == state.remote_etag {
                    remote_deletions.push(path);
                }
            }
            (Some(local), None) => {
                if local.size > max_size {
                    continue;
                }
                let read = read_local(rc, &path, &local, Some(&state));
                if read.snap.is_some_and(|s| s.hash == state.local_hash) {
                    local_deletions.push(path);
                }
            }
            _ => {}
        }
    }
    let (mut uploaded, mut downloaded) = {
        let r = rc.borrow();
        (r.uploaded_new.clone(), r.downloaded_new.clone())
    };
    let moved_here = crate::syncfolders::count_moved(rc, &remote_deletions, true, &mut uploaded);
    let moved_there = crate::syncfolders::count_moved(rc, &local_deletions, false, &mut downloaded);
    let local = local_deletions.len() as i32 - moved_there;
    let remote = remote_deletions.len() as i32 - moved_here;
    let mut r = rc.borrow_mut();
    let unproven = (r.local_looked_empty && remote > 0) || (r.remote_looked_empty && local > 0);
    r.hold_deletions = trips_mass_deletion_guard(local, count_without_config(&r.local))
        || trips_mass_deletion_guard(remote, count_without_config(&r.remote))
        || unproven;
}

/// Whether the deletions a held-back pass collected are exactly the approved ones.
fn collected_deletions_approved(r: &Run) -> bool {
    let Some(expected) = &r.options.expected_deletions else {
        return false;
    };
    let key = |c: &SyncChange| (c.path.clone(), c.action == SyncAction::DeleteRemote);
    let mut collected: Vec<_> = r.report.pending_deletions.iter().map(key).collect();
    let mut approved: Vec<_> = expected.iter().map(key).collect();
    collected.sort();
    approved.sort();
    collected == approved
}

fn start_transfer(rc: &RunRc) {
    begin_phase(rc, SyncPhase::Transfer);
    // Folder renames first, then the file renames (recognised once the folder moves are applied).
    crate::syncfolders::move_folders(
        rc,
        0,
        Box::new(|rc: &RunRc| {
            if !rc.borrow().cancelled {
                let moves = crate::syncfolders::find_file_moves(rc);
                rc.borrow_mut().file_moves = moves;
            }
            crate::syncfolders::move_files(rc, Box::new(process_all));
        }),
    );
}

fn process_all(rc: &RunRc) {
    if rc.borrow().cancelled {
        finish(rc);
        return;
    }
    let (groups, total) = {
        let r = rc.borrow();
        let mut paths: Vec<String> = r
            .local
            .keys()
            .chain(r.remote.keys())
            .chain(r.states.keys())
            .cloned()
            .collect();
        paths.sort_by(|a, b| utf16_cmp(a, b));
        paths.dedup();
        let groups = group_by_case(&paths, &|p| r.local.contains_key(p), &|p| {
            r.remote.contains_key(p)
        });
        (groups, paths.len() as i32)
    };
    {
        let mut r = rc.borrow_mut();
        r.total = total;
        r.report.stats.paths_checked = total;
    }
    progress(rc, ProgressPhase::Syncing, 0, total, "");
    let mut first = Vec::new();
    {
        let mut r = rc.borrow_mut();
        for group in groups {
            let deletes = group
                .iter()
                .any(|p| crate::syncfolders::is_deletion_candidate(&r, p));
            if deletes {
                r.later_groups.push(group);
            } else {
                first.push(group);
            }
        }
    }
    run_pass(rc, first, Box::new(after_first_pass));
}

type Next = Box<dyn FnOnce(&RunRc)>;

fn run_pass(rc: &RunRc, groups: Vec<Vec<String>>, next: Next) {
    let post_fn = engine(rc).map(|e| e.borrow().post.clone());
    let Some(post_fn) = post_fn else {
        return;
    };
    let pool = JobPool::new(concurrency(rc), post_fn);
    rc.borrow_mut().pool = Some(pool.clone());
    for group in groups {
        let weak = Rc::downgrade(rc);
        pool.add(Box::new(move |done| match weak.upgrade() {
            Some(run) => run_group(&run, Rc::new(group), 0, Rc::new(RefCell::new(Some(done)))),
            None => done(),
        }));
    }
    let next = guarded(rc, move |rc, ()| next(rc));
    pool.start(Box::new(move || next(())));
}

fn after_first_pass(rc: &RunRc) {
    {
        let r = rc.borrow();
        if r.cancelled || r.report.remote_error.is_error() {
            drop(r);
            finish(rc);
            return;
        }
    }
    let recheck = rc.borrow().recheck_remote_empty;
    if recheck && !recheck_remote_empty(rc) {
        finish(rc);
        return;
    }
    guard_mass_deletion(rc);
    let later = std::mem::take(&mut rc.borrow_mut().later_groups);
    run_pass(rc, later, Box::new(after_second_pass));
}

fn after_second_pass(rc: &RunRc) {
    {
        let r = rc.borrow();
        if r.cancelled || r.report.remote_error.is_error() {
            drop(r);
            finish(rc);
            return;
        }
    }
    let replay = rc.borrow_mut().replay_groups.take();
    if let Some(groups) = replay {
        if collected_deletions_approved(&rc.borrow()) {
            let mut r = rc.borrow_mut();
            r.report.pending_deletions.clear();
            r.hold_deletions = false;
            r.total += groups.iter().map(|g| g.len() as i32).sum::<i32>();
            drop(r);
            run_pass(rc, groups, Box::new(after_second_pass));
            return;
        }
        // Not what the user approved: everything stays held back, nothing is deleted.
        rc.borrow_mut().report.deletions_changed = true;
    }
    crate::syncfolders::sync_folders(rc, Box::new(finish));
}

type GroupDone = Rc<RefCell<Option<crate::pool::Done>>>;

fn run_group(rc: &RunRc, group: Rc<Vec<String>>, index: usize, group_done: GroupDone) {
    let stop = {
        let r = rc.borrow();
        index >= group.len() || r.cancelled || r.finished
    };
    if stop {
        if let Some(done) = group_done.borrow_mut().take() {
            done();
        }
        return;
    }
    let path = group[index].clone();
    rc.borrow_mut().active.push(path.clone());
    let p = path.clone();
    let on_done = guarded(rc, move |rc, outcome: Outcome| {
        {
            let mut r = rc.borrow_mut();
            if let Some(i) = r.active.iter().position(|a| *a == p) {
                r.active.remove(i);
            }
        }
        let fatal = matches!(outcome, Outcome::Fatal(_));
        match outcome {
            Outcome::Done | Outcome::Skipped => {}
            Outcome::Failed {
                code,
                message,
                status,
            } => rc.borrow_mut().report.errors.push(SyncFileError {
                path: p.clone(),
                message: redact(&message),
                code,
                status,
            }),
            Outcome::Fatal(error) => {
                let pool = {
                    let mut r = rc.borrow_mut();
                    if !r.report.remote_error.is_error() {
                        r.report.remote_error = error;
                    }
                    r.pool.clone()
                };
                if let Some(pool) = pool {
                    pool.stop();
                }
            }
        }
        let (done, total) = {
            let mut r = rc.borrow_mut();
            r.done += 1;
            (r.done, r.total)
        };
        progress(rc, ProgressPhase::Syncing, done, total, &p);
        if fatal {
            if let Some(done) = group_done.borrow_mut().take() {
                done();
            }
            return;
        }
        run_group(rc, group, index + 1, group_done);
    });
    let on_done = RefCell::new(Some(on_done));
    sync_path(
        rc,
        &path,
        Rc::new(move |outcome| {
            if let Some(f) = on_done.borrow_mut().take() {
                f(outcome);
            }
        }),
    );
}

pub(crate) fn finish(rc: &RunRc) {
    let pool = {
        let mut r = rc.borrow_mut();
        if r.finished {
            return;
        }
        r.finished = true;
        r.pool.take()
    };
    if let Some(pool) = pool {
        pool.stop();
    }
    {
        let mut r = rc.borrow_mut();
        r.report.cancelled = r.cancelled;
        r.report
            .pending_deletions
            .sort_by(|a, b| utf16_cmp(&a.path, &b.path));
        r.report.needs_confirmation = !r.report.pending_deletions.is_empty();
    }
    let items = {
        let r = rc.borrow();
        if r.phase
            .as_ref()
            .is_some_and(|p| p.phase == SyncPhase::Transfer)
        {
            r.done
        } else {
            0
        }
    };
    end_phase(rc, items);
    if let Some(store) = store(rc) {
        begin_phase(rc, SyncPhase::SaveState);
        let (done, total) = {
            let r = rc.borrow();
            (r.done, r.total)
        };
        progress(rc, ProgressPhase::Saving, done, total, "");
        store.borrow_mut().flush();
        end_phase(rc, 0);
    }
    rc.borrow_mut().store_lock = None;
    let finished = now(rc).local;
    let t = monotonic(rc);
    {
        let mut r = rc.borrow_mut();
        r.report.finished = Some(finished);
        r.report.duration_ms = t - r.run_started;
    }
    let (failed, cancelled, done, total) = {
        let r = rc.borrow();
        (r.report.failed(), r.cancelled, r.done, r.total)
    };
    if !failed && !cancelled {
        progress(rc, ProgressPhase::Done, done, total, "");
    }
    let report = {
        let mut r = rc.borrow_mut();
        if r.report.remote_error.is_error() {
            r.report.remote_error.message = redact(&r.report.remote_error.message);
        }
        if r.report.sync_error.is_error() {
            r.report.sync_error.message = redact(&r.report.sync_error.message);
        }
        r.report.clone()
    };
    if let Some(e) = engine(rc) {
        run_finished(&e, &report);
    }
}

// ---------------------------------------------------------------------------------------------
// One path

fn sync_path(rc: &RunRc, path: &str, done: Done) {
    let (local_stat, remote_entry, state) = {
        let r = rc.borrow();
        (
            r.local.get(path).cloned(),
            r.remote.get(path).cloned(),
            r.states.get(path).cloned(),
        )
    };
    let mut ctx = PathCtx {
        path: path.to_owned(),
        snap: None,
        remote: remote_entry,
        state,
    };
    let max_size = max_file_size(rc);
    if local_stat.as_ref().is_some_and(|s| s.size > max_size)
        || ctx.remote.as_ref().is_some_and(|r| r.size > max_size)
    {
        rc.borrow_mut().report.skipped.push(path.to_owned());
        done(Outcome::Done);
        return;
    }
    // The local file into ctx.snap; false when the path is finished.
    let read_snap = |ctx: &mut PathCtx, known: Option<&SyncFileState>| {
        let read = read_local(rc, path, local_stat.as_ref().expect("stat"), known);
        if read.vanished {
            done(Outcome::Skipped);
            return false;
        }
        if !read.error.is_empty() {
            done(Outcome::failed("read-failed", read.error));
            return false;
        }
        ctx.snap = read.snap;
        true
    };
    let plan_now = |ctx: &PathCtx| {
        let facts = SyncFacts {
            local: ctx.snap.is_some(),
            remote: ctx.remote.is_some(),
            known: ctx.state.is_some(),
            local_changed: ctx
                .snap
                .as_ref()
                .is_some_and(|s| ctx.state.as_ref().is_none_or(|st| s.hash != st.local_hash)),
            remote_changed: ctx.remote.as_ref().is_some_and(|r| {
                ctx.state
                    .as_ref()
                    .is_none_or(|st| remote_version(r) != st.remote_etag)
            }),
        };
        plan_sync(&facts)
    };
    if local_stat.is_some() {
        let state = ctx.state.clone();
        if !read_snap(&mut ctx, state.as_ref()) {
            return;
        }
    }
    let mut plan = plan_now(&ctx);
    // A text file taken as unchanged by its size and time alone: read after all when anything
    // is to be done with it.
    if plan != SyncPlan::Noop
        && ctx.snap.as_ref().is_some_and(|s| !s.has_bytes)
        && is_sync_text_path(path)
    {
        if !read_snap(&mut ctx, None) {
            return;
        }
        plan = plan_now(&ctx);
    }
    let hold = rc.borrow().hold_deletions;
    if hold && matches!(plan, SyncPlan::DeleteRemote | SyncPlan::DeleteLocal) {
        rc.borrow_mut().report.pending_deletions.push(SyncChange {
            path: path.to_owned(),
            action: if plan == SyncPlan::DeleteRemote {
                SyncAction::DeleteRemote
            } else {
                SyncAction::DeleteLocal
            },
        });
        done(Outcome::Done);
        return;
    }
    match plan {
        SyncPlan::Noop => refresh_state(rc, &ctx, done),
        SyncPlan::Upload => upload(rc, ctx, done),
        SyncPlan::Download => download(rc, ctx, done),
        SyncPlan::Reconcile => reconcile(rc, ctx, 0, done),
        SyncPlan::DeleteRemote => delete_remote(rc, ctx, done),
        SyncPlan::DeleteLocal => delete_local(rc, &ctx, done),
        SyncPlan::Forget => {
            forget(rc, path);
            done(Outcome::Done);
        }
    }
}

pub(crate) fn classify(path: &str, bytes: &[u8]) -> Content {
    if is_sync_text_path(path)
        && let Some(text) = decode_sync_text(bytes)
    {
        let hash = content_hash(&text);
        return Content {
            text: Some(text),
            hash,
        };
    }
    Content {
        text: None,
        hash: fnv1a64_hex(bytes),
    }
}

fn exists_on_disk(rc: &RunRc, path: &str) -> bool {
    let vault = v(rc);
    let vault = vault.borrow();
    let abs = vault.absolute_path(path);
    vault.fs().metadata(&abs).is_some_and(|m| m.exists())
}

pub(crate) fn read_local(
    rc: &RunRc,
    path: &str,
    stat: &FileStat,
    state: Option<&SyncFileState>,
) -> ReadResult {
    let mut result = ReadResult::default();
    if let Some(state) = state
        && state.size == stat.size
        && state.mtime == Some(stat.mtime)
        && (!is_sync_text_path(path) || state.settled())
    {
        result.snap = Some(LocalSnap {
            hash: state.local_hash.clone(),
            stat: stat.clone(),
            ..LocalSnap::default()
        });
        return result;
    }
    if streamed(rc, path, stat.size) {
        match hash_in_pieces(rc, path) {
            Ok(hash) => {
                result.snap = Some(LocalSnap {
                    hash,
                    stat: stat.clone(),
                    ..LocalSnap::default()
                });
            }
            Err(error) => {
                if !exists_on_disk(rc, path) {
                    result.vanished = true;
                } else {
                    result.error = error;
                }
            }
        }
        return result;
    }
    let vault = v(rc);
    let read = vault.borrow_mut().read_binary(path);
    let Some(bytes) = read else {
        let error = vault.borrow().error_string().to_owned();
        if !exists_on_disk(rc, path) {
            result.vanished = true;
        } else {
            result.error = error;
        }
        return result;
    };
    let content = classify(path, &bytes);
    result.snap = Some(LocalSnap {
        is_text: content.text.is_some(),
        text: content.text.unwrap_or_default(),
        hash: content.hash,
        stat: stat.clone(),
        bytes,
        has_bytes: true,
    });
    result
}

pub(crate) fn streamed(rc: &RunRc, path: &str, size: i64) -> bool {
    !is_sync_text_path(path) && (size < 0 || size > stream_above(rc))
}

pub(crate) fn hash_in_pieces(rc: &RunRc, path: &str) -> Result<String, String> {
    let vault = v(rc);
    let file = vault.borrow_mut().open_for_reading(path);
    let Some(mut file) = file else {
        return Err(vault.borrow().error_string().to_owned());
    };
    let mut hash = Fnv1a64::new();
    let mut piece = vec![0u8; PIECE_BYTES];
    loop {
        match file.read(&mut piece) {
            Ok(0) => return Ok(hash.hex()),
            Ok(n) => hash.add(&piece[..n]),
            Err(e) => return Err(format!("Cannot read {path}: {e}")),
        }
    }
}

fn put_from_vault(
    rc: &RunRc,
    path: &str,
    size: i64,
    options: PutOptions,
    done: Callback<PutResult>,
) {
    let source = Rc::downgrade(&v(rc));
    let p = path.to_owned();
    r(rc).put_from(
        path,
        size,
        Box::new(move || {
            let Some(vault) = source.upgrade() else {
                return Err("The notebook was closed".to_owned());
            };
            let file = vault.borrow_mut().open_for_reading(&p);
            file.map(|f| f as Box<dyn Read>)
                .ok_or_else(|| vault.borrow().error_string().to_owned())
        }),
        options,
        done,
    );
}

fn put_local(rc: &RunRc, ctx: &PathCtx, options: PutOptions, done: Callback<PutResult>) {
    let snap = ctx.snap.as_ref().expect("snap");
    if !snap.has_bytes && streamed(rc, &ctx.path, snap.stat.size) {
        put_from_vault(rc, &ctx.path, snap.stat.size, options, done);
        return;
    }
    match local_bytes(rc, &ctx.path, snap) {
        Ok(bytes) => r(rc).put(&ctx.path, bytes, options, done),
        Err(error) => done(PutResult {
            etag: String::new(),
            error: WebDavError::make(WebDavErrorCode::Cancelled, error, ""),
        }),
    }
}

fn local_bytes(rc: &RunRc, path: &str, snap: &LocalSnap) -> Result<Vec<u8>, String> {
    if snap.has_bytes {
        return Ok(snap.bytes.clone());
    }
    let vault = v(rc);
    let read = vault.borrow_mut().read_binary(path);
    read.ok_or_else(|| vault.borrow().error_string().to_owned())
}

fn check_local_unchanged(rc: &RunRc, path: &str, snap: Option<&LocalSnap>) -> Option<Outcome> {
    let vault = v(rc);
    let current = vault.borrow_mut().stat(path);
    let Some(snap) = snap else {
        if current.is_some() {
            return Some(Outcome::Skipped);
        }
        if exists_on_disk(rc, path) {
            let files = local_files_beside(rc, path);
            if let Some(other) = files
                .iter()
                .find(|f| f.path != path && brulion_util::unicode::eq_ignore_case(&f.path, path))
            {
                return Some(Outcome::failed(
                    "case-clash",
                    format!(
                        "{path}: a local file whose name differs only in letter case exists ({}); rename one of them",
                        other.path
                    ),
                ));
            }
            return Some(Outcome::failed(
                "unseen-local-file",
                format!("{path}: a local file exists that the vault has not seen yet; will retry"),
            ));
        }
        return None;
    };
    let Some(current) = current.filter(|c| !c.is_dir) else {
        return Some(Outcome::Skipped);
    };
    if snap.is_text {
        let bytes = vault.borrow_mut().read_binary(path);
        if bytes.is_none_or(|b| classify(path, &b).hash != snap.hash) {
            return Some(Outcome::Skipped);
        }
    } else if current.size != snap.stat.size || current.mtime != snap.stat.mtime {
        return Some(Outcome::Skipped);
    }
    None
}

type FetchDone = Box<dyn FnOnce(&RunRc, RemoteContent)>;
type EtagDone = Box<dyn FnOnce(&RunRc, String)>;

fn fetch_remote(rc: &RunRc, path: &str, listed: Option<RemoteEntry>, done: FetchDone) {
    let mut options = GetOptions {
        size: listed.as_ref().map(|l| l.size),
        sink: None,
    };
    let mut done: FetchDone = done;
    if streamed(rc, path, listed.as_ref().map_or(-1, |l| l.size)) {
        // Into a staging file next to the file, hashed as it comes.
        let vault = v(rc);
        let staging = vault.borrow_mut().new_staging_file(path);
        let Some((file, writer)) = staging else {
            let content = RemoteContent {
                write_error: vault.borrow().error_string().to_owned(),
                ..RemoteContent::default()
            };
            let g = guarded(rc, move |rc, ()| done(rc, content));
            post(rc, Box::new(move || g(())));
            return;
        };
        let stage = Rc::new(StagedDownload {
            fs: vault.borrow().fs(),
            file: RefCell::new(file),
            size: std::cell::Cell::new(0),
            hash: RefCell::new(String::new()),
            error: RefCell::new(String::new()),
        });
        let writer = Rc::new(RefCell::new(Some(writer)));
        let hash = Rc::new(RefCell::new(Fnv1a64::new()));
        {
            let (stage, writer, hash) = (stage.clone(), writer.clone(), hash.clone());
            options.sink = Some(Box::new(move |piece: &[u8]| {
                let mut w = writer.borrow_mut();
                let Some(w) = w.as_mut() else {
                    return false;
                };
                if let Err(e) = w.write_all(piece) {
                    *stage.error.borrow_mut() = e.to_string();
                    return false;
                }
                hash.borrow_mut().add(piece);
                stage.size.set(stage.size.get() + piece.len() as i64);
                true
            }));
        }
        let p = path.to_owned();
        let inner = done;
        done = Box::new(move |rc: &RunRc, got: RemoteContent| {
            let mut content = got;
            if let Some(mut w) = writer.borrow_mut().take()
                && stage.error.borrow().is_empty()
                && let Err(e) = w.flush()
            {
                *stage.error.borrow_mut() = e.to_string();
            }
            let error = stage.error.borrow().clone();
            if !error.is_empty() {
                content = RemoteContent {
                    write_error: format!("Cannot write the download of {p}: {error}"),
                    ..RemoteContent::default()
                };
            } else if !content.error.is_error() {
                *stage.hash.borrow_mut() = hash.borrow().hex();
                content.staged = Some(stage.clone());
            }
            if content.staged.is_none() {
                let file = stage.take();
                if !file.is_empty() {
                    stage.fs.remove_file(&file);
                }
            }
            inner(rc, content);
        });
    }
    let p = path.to_owned();
    r(rc).get(
        path,
        options,
        guarded(rc, move |rc, result: GetResult| {
            let mut content = RemoteContent {
                error: result.error.clone(),
                ..RemoteContent::default()
            };
            if result.error.is_error() {
                done(rc, content);
                return;
            }
            content.data = result.data;
            content.etag = if !result.etag.is_empty() {
                result.etag.clone()
            } else {
                listed.as_ref().map_or_else(String::new, |l| l.etag.clone())
            };
            content.version = match &listed {
                Some(l) if l.etag.is_empty() || result.etag.is_empty() => remote_version(l),
                _ => result.etag.clone(),
            };
            if !content.version.is_empty() {
                done(rc, content);
                return;
            }
            version_after_put(
                rc,
                &p,
                String::new(),
                Box::new(move |rc, version| {
                    content.version = version;
                    done(rc, content);
                }),
            );
        }),
    );
}

fn version_after_put(rc: &RunRc, path: &str, etag: String, done: EtagDone) {
    if !etag.is_empty() {
        done(rc, etag);
        return;
    }
    r(rc).stat(
        path,
        guarded(rc, move |rc, result: StatResult| {
            done(
                rc,
                result
                    .entry
                    .as_ref()
                    .map_or_else(String::new, remote_version),
            );
        }),
    );
}

pub(crate) fn save_state(
    rc: &RunRc,
    path: &str,
    hash: &str,
    version: &str,
    base_text: Option<&str>,
    stat: Option<&FileStat>,
) {
    let st_ = match stat {
        Some(s) => Some(s.clone()),
        None => v(rc).borrow_mut().stat(path),
    };
    let synced_at = now(rc).ms;
    let remote_id = rc
        .borrow()
        .remote_all
        .get(path)
        .map_or_else(String::new, |e| e.file_id.clone());
    let state = SyncFileState {
        local_hash: hash.to_owned(),
        remote_etag: version.to_owned(),
        size: st_
            .as_ref()
            .map_or(base_text.map_or(0, |t| t.len() as i64), |s| s.size),
        mtime: st_.as_ref().map(|s| s.mtime),
        synced_at,
        checked_at: synced_at,
        remote_id,
    };
    let store = st(rc);
    let mut store = store.borrow_mut();
    store.set(&state_key(path), Value::Object(state.to_json()));
    store.remove(&renamed_key(path));
    let keep_base =
        base_text.filter(|t| is_sync_text_path(path) && t.len() as i64 <= max_base_size(rc));
    store.set(
        &base_key(path),
        keep_base.map_or(Value::Undefined, |t| Value::String(t.into())),
    );
}

fn forget(rc: &RunRc, path: &str) {
    let store = st(rc);
    let mut store = store.borrow_mut();
    store.remove(&state_key(path));
    store.remove(&base_key(path));
}

pub(crate) fn record(rc: &RunRc, path: &str, action: SyncAction) {
    let mut r = rc.borrow_mut();
    let report = &mut r.report;
    report.changes.push(SyncChange {
        path: path.to_owned(),
        action,
    });
    match action {
        SyncAction::Upload => report.uploaded += 1,
        SyncAction::Download => report.downloaded += 1,
        SyncAction::Merge => report.merged += 1,
        SyncAction::Conflict => report.conflicts.push(path.to_owned()),
        SyncAction::DeleteLocal => report.deleted_local += 1,
        SyncAction::DeleteRemote => report.deleted_remote += 1,
        SyncAction::CreateFolderLocal | SyncAction::CreateFolderRemote => {
            report.folders_created += 1;
        }
        SyncAction::DeleteFolderLocal | SyncAction::DeleteFolderRemote => {
            report.folders_deleted += 1;
        }
        SyncAction::MoveRemote => report.folders_moved += 1,
        SyncAction::MoveLocal => report.folders_moved_here += 1,
        SyncAction::MoveFileRemote => report.files_moved += 1,
        SyncAction::MoveFileLocal => report.files_moved_here += 1,
    }
}

fn refresh_state(rc: &RunRc, ctx: &PathCtx, done: Done) {
    let snap = ctx.snap.as_ref().expect("snap");
    let state = ctx.state.as_ref().expect("state");
    let mut next = state.clone();
    next.size = snap.stat.size;
    next.mtime = Some(snap.stat.mtime);
    if snap.has_bytes && !next.settled() {
        let mut checked = next.clone();
        checked.checked_at = now(rc).ms;
        if checked.settled() {
            next = checked;
        }
    }
    if next != *state {
        st(rc)
            .borrow_mut()
            .set(&state_key(&ctx.path), Value::Object(next.to_json()));
    }
    done(Outcome::Done);
}

fn upload(rc: &RunRc, ctx: PathCtx, done: Done) {
    let snap = ctx.snap.clone().expect("snap");
    let mut bytes = None;
    if snap.has_bytes || !streamed(rc, &ctx.path, snap.stat.size) {
        match local_bytes(rc, &ctx.path, &snap) {
            Ok(b) => bytes = Some(b),
            Err(error) => {
                done(Outcome::failed("read-failed", error));
                return;
            }
        }
    }
    let mut options = PutOptions {
        mtime: Some(snap.stat.mtime),
        ..PutOptions::default()
    };
    match &ctx.remote {
        None => options.if_none_match = true,
        Some(remote) if !remote.etag.is_empty() => options.if_match = remote.etag.clone(),
        _ => {}
    }
    let c = ctx.clone();
    let finished = guarded(rc, move |rc, result: PutResult| {
        if result.error.is(WebDavErrorCode::Precondition) {
            // Someone changed / created the remote file since we listed it: compare and merge.
            note_precondition_retry(rc);
            let mut fresh = c;
            fresh.remote = None;
            reconcile(rc, fresh, 1, done);
            return;
        }
        if result.error.is(WebDavErrorCode::Cancelled) {
            done(Outcome::failed("read-failed", result.error.message));
            return;
        }
        if result.error.is_error() {
            done(Outcome::from_error(&result.error));
            return;
        }
        crate::syncfolders::note_remote_written(rc, &c.path, false);
        version_after_put(
            rc,
            &c.path.clone(),
            result.etag,
            Box::new(move |rc, version| {
                let snap = c.snap.as_ref().expect("snap");
                save_state(
                    rc,
                    &c.path,
                    &snap.hash,
                    &version,
                    snap.text_if_text().as_deref(),
                    Some(&snap.stat),
                );
                record(rc, &c.path, SyncAction::Upload);
                if c.state.is_none() {
                    *rc.borrow_mut()
                        .uploaded_new
                        .entry(snap.hash.clone())
                        .or_default() += 1;
                }
                done(Outcome::Done);
            }),
        );
    });
    match bytes {
        Some(bytes) => r(rc).put(&ctx.path, bytes, options, finished),
        None => put_from_vault(rc, &ctx.path, snap.stat.size, options, finished),
    }
}

fn download(rc: &RunRc, ctx: PathCtx, done: Done) {
    let listed = ctx.remote.clone();
    let path = ctx.path.clone();
    fetch_remote(
        rc,
        &path,
        listed,
        Box::new(move |rc, remote: RemoteContent| {
            if remote.error.is(WebDavErrorCode::NotFound) {
                done(Outcome::Done);
                return;
            }
            if !remote.write_error.is_empty() {
                done(Outcome::failed("write-failed", remote.write_error));
                return;
            }
            if remote.error.is_error() {
                done(Outcome::from_error(&remote.error));
                return;
            }
            let content = match &remote.staged {
                Some(s) => Content {
                    text: None,
                    hash: s.hash.borrow().clone(),
                },
                None => classify(&ctx.path, &remote.data),
            };
            if let Some(snap) = &ctx.snap
                && snap.hash == content.hash
            {
                save_state(
                    rc,
                    &ctx.path,
                    &content.hash,
                    &remote.version,
                    content.text.as_deref(),
                    Some(&snap.stat),
                );
                done(Outcome::Done);
                return;
            }
            if let Some(changed) = check_local_unchanged(rc, &ctx.path, ctx.snap.as_ref()) {
                done(changed);
                return;
            }
            let vault = v(rc);
            let written = match &remote.staged {
                Some(s) => {
                    let file = s.take();
                    vault
                        .borrow_mut()
                        .write_staged(&ctx.path, &file, ChangeSource::Sync)
                }
                None => {
                    vault
                        .borrow_mut()
                        .write_binary(&ctx.path, &remote.data, ChangeSource::Sync)
                }
            };
            if !written {
                let error = vault.borrow().error_string().to_owned();
                done(Outcome::failed("write-failed", error));
                return;
            }
            save_state(
                rc,
                &ctx.path,
                &content.hash,
                &remote.version,
                content.text.as_deref(),
                None,
            );
            record(rc, &ctx.path, SyncAction::Download);
            if ctx.state.is_none() {
                *rc.borrow_mut()
                    .downloaded_new
                    .entry(content.hash)
                    .or_default() += 1;
            }
            done(Outcome::Done);
        }),
    );
}

fn reconcile(rc: &RunRc, ctx: PathCtx, attempt: i32, done: Done) {
    if attempt >= MAX_MERGE_ATTEMPTS {
        done(Outcome::failed(
            sync_error_code_name(SyncErrorCode::RemoteBusy),
            format!(
                "{} keeps changing on the server; will retry on the next sync",
                ctx.path
            ),
        ));
        return;
    }
    let listed = ctx.remote.clone();
    let path = ctx.path.clone();
    fetch_remote(
        rc,
        &path,
        listed,
        Box::new(move |rc, remote: RemoteContent| {
            if remote.error.is(WebDavErrorCode::NotFound) {
                let mut fresh = ctx;
                fresh.remote = None;
                upload(rc, fresh, done);
                return;
            }
            if !remote.write_error.is_empty() {
                done(Outcome::failed("write-failed", remote.write_error));
                return;
            }
            if remote.error.is_error() {
                done(Outcome::from_error(&remote.error));
                return;
            }
            let retry: Retry = {
                let (rc2, ctx2, done2) = (rc.clone(), ctx.clone(), done.clone());
                Rc::new(move || reconcile_again(&rc2, ctx2.clone(), attempt + 1, done2.clone()))
            };
            compare_and_merge(rc, &ctx, remote, retry, done);
        }),
    );
}

fn reconcile_again(rc: &RunRc, ctx: PathCtx, attempt: i32, done: Done) {
    note_precondition_retry(rc);
    let current = v(rc).borrow_mut().stat(&ctx.path);
    let Some(current) = current else {
        done(Outcome::Skipped);
        return;
    };
    let fresh = read_local(rc, &ctx.path, &current, None);
    if fresh.vanished {
        done(Outcome::Skipped);
        return;
    }
    if !fresh.error.is_empty() {
        done(Outcome::failed("read-failed", fresh.error));
        return;
    }
    let mut next = ctx;
    next.snap = fresh.snap;
    next.remote = None;
    reconcile(rc, next, attempt, done);
}

fn compare_and_merge(rc: &RunRc, ctx: &PathCtx, remote: RemoteContent, retry: Retry, done: Done) {
    let snap = ctx.snap.as_ref().expect("snap");
    let remote_text = if snap.is_text && remote.staged.is_none() {
        decode_sync_text(&remote.data)
    } else {
        None
    };
    let Some(remote_text) = remote_text.filter(|_| snap.is_text) else {
        // Binary (or not UTF-8): equal bytes or both versions kept.
        if remote.hash() == snap.hash {
            save_state(
                rc,
                &ctx.path,
                &snap.hash,
                &remote.version,
                None,
                Some(&snap.stat),
            );
            done(Outcome::Done);
            return;
        }
        conflict(rc, ctx.clone(), remote, retry, done);
        return;
    };
    if remote_text == snap.text {
        save_state(
            rc,
            &ctx.path,
            &snap.hash,
            &remote.version,
            Some(&snap.text),
            Some(&snap.stat),
        );
        done(Outcome::Done);
        return;
    }
    match merge_text(rc, &ctx.path, &snap.text, &remote_text, ctx.state.as_ref()) {
        None => conflict(rc, ctx.clone(), remote, retry, done),
        Some(merged) => publish_merge(rc, ctx.clone(), remote, merged, remote_text, retry, done),
    }
}

fn publish_merge(
    rc: &RunRc,
    ctx: PathCtx,
    remote: RemoteContent,
    merged: String,
    remote_text: String,
    retry: Retry,
    done: Done,
) {
    let snap = ctx.snap.clone().expect("snap");
    if let Some(changed) = check_local_unchanged(rc, &ctx.path, Some(&snap)) {
        done(changed);
        return;
    }
    if merged != snap.text {
        let vault = v(rc);
        let ok = vault
            .borrow_mut()
            .write_text(&ctx.path, &merged, ChangeSource::Sync);
        if !ok {
            let error = vault.borrow().error_string().to_owned();
            done(Outcome::failed("write-failed", error));
            return;
        }
    }
    let action = if merged == remote_text {
        SyncAction::Download
    } else if merged == snap.text {
        SyncAction::Upload
    } else {
        SyncAction::Merge
    };
    let finish_merge = {
        let (path, merged, done) = (ctx.path.clone(), merged.clone(), done.clone());
        move |rc: &RunRc, version: String| {
            save_state(
                rc,
                &path,
                &content_hash(&merged),
                &version,
                Some(&merged),
                None,
            );
            record(rc, &path, action);
            done(Outcome::Done);
        }
    };
    if merged == remote_text {
        finish_merge(rc, remote.version);
        return;
    }
    let options = PutOptions {
        if_match: remote.etag.clone(),
        ..PutOptions::default()
    };
    let bytes = merged_bytes(rc, &ctx, &merged);
    let path = ctx.path.clone();
    r(rc).put(
        &ctx.path,
        bytes,
        options,
        guarded(rc, move |rc, result: PutResult| {
            if result.error.is(WebDavErrorCode::Precondition) {
                retry();
                return;
            }
            if result.error.is_error() {
                done(Outcome::from_error(&result.error));
                return;
            }
            crate::syncfolders::note_remote_written(rc, &path, false);
            version_after_put(rc, &path, result.etag, Box::new(finish_merge));
        }),
    );
}

fn merged_bytes(rc: &RunRc, ctx: &PathCtx, merged: &str) -> Vec<u8> {
    let snap = ctx.snap.as_ref().expect("snap");
    if merged == snap.text && snap.has_bytes {
        return snap.bytes.clone();
    }
    let written = v(rc).borrow_mut().read_binary(&ctx.path);
    if let Some(written) = written
        && decode_sync_text(&written).as_deref() == Some(merged)
    {
        return written;
    }
    merged.as_bytes().to_vec()
}

fn keep_remote_copy(
    rc: &RunRc,
    path: &str,
    remote: &RemoteContent,
) -> Result<(VaultPath, bool), String> {
    if let Some(existing) = find_conflict_copy(rc, path, remote.size(), &remote.hash()) {
        return Ok((existing, false));
    }
    let target = conflict_copy_path(path, &device(rc), civil(now(rc).local));
    let vault = v(rc);
    let copy = match &remote.staged {
        Some(s) => {
            let file = s.take();
            vault
                .borrow_mut()
                .create_staged(&target, &file, ChangeSource::Sync)
        }
        None => vault
            .borrow_mut()
            .create_binary(&target, &remote.data, ChangeSource::Sync),
    };
    if copy.is_empty() {
        let error = vault.borrow().error_string().to_owned();
        return Err(format!("Cannot save the conflict copy of {path}: {error}"));
    }
    rc.borrow_mut().report.conflict_copies.push(copy.clone());
    Ok((copy, true))
}

/// The wall clock as a civil date-time (the stamp of a conflict copy).
fn civil(t: brulion_qt::IsoDateTime) -> jiff::civil::DateTime {
    jiff::civil::DateTime::new(
        t.year as i16,
        t.month as i8,
        t.day as i8,
        t.hour as i8,
        t.minute as i8,
        t.second as i8,
        i32::from(t.msec) * 1_000_000,
    )
    .unwrap_or_default()
}

fn conflict(rc: &RunRc, ctx: PathCtx, remote: RemoteContent, retry: Retry, done: Done) {
    // 1. Keep the remote version safe locally first.
    let (copy, created) = match keep_remote_copy(rc, &ctx.path, &remote) {
        Ok(c) => c,
        Err(error) => {
            done(Outcome::failed("conflict-copy-failed", error));
            return;
        }
    };
    // 2. The local version wins at the original path.
    let mut local = ctx.clone();
    {
        let snap = local.snap.as_mut().expect("snap");
        if !snap.has_bytes && !streamed(rc, &ctx.path, snap.stat.size) {
            match local_bytes(rc, &ctx.path, snap) {
                Ok(bytes) => {
                    snap.bytes = bytes;
                    snap.has_bytes = true;
                }
                Err(error) => {
                    done(Outcome::failed("read-failed", error));
                    return;
                }
            }
        }
    }
    let options = PutOptions {
        if_match: remote.etag.clone(),
        ..PutOptions::default()
    };
    put_local(
        rc,
        &local,
        options,
        guarded(rc, move |rc, result: PutResult| {
            if result.error.is(WebDavErrorCode::Precondition) {
                retry();
                return;
            }
            if result.error.is(WebDavErrorCode::Cancelled) {
                done(Outcome::failed("read-failed", result.error.message));
                return;
            }
            if result.error.is_error() {
                done(Outcome::from_error(&result.error));
                return;
            }
            crate::syncfolders::note_remote_written(rc, &ctx.path, false);
            let path = ctx.path.clone();
            version_after_put(
                rc,
                &path,
                result.etag,
                Box::new(move |rc, version| {
                    let snap = ctx.snap.as_ref().expect("snap");
                    save_state(
                        rc,
                        &ctx.path,
                        &snap.hash,
                        &version,
                        snap.text_if_text().as_deref(),
                        Some(&snap.stat),
                    );
                    record(rc, &ctx.path, SyncAction::Conflict);
                    // 3. Upload a new copy right away so other devices see both versions.
                    if created {
                        upload_conflict_copy(rc, copy, remote, done);
                    } else {
                        done(Outcome::Done);
                    }
                }),
            );
        }),
    );
}

fn upload_conflict_copy(rc: &RunRc, copy: VaultPath, remote: RemoteContent, done: Done) {
    let options = PutOptions {
        if_none_match: true,
        ..PutOptions::default()
    };
    let staged_size = remote.staged.as_ref().map(|s| s.size.get());
    let data = if staged_size.is_none() {
        Some(remote.data.clone())
    } else {
        None
    };
    let c = copy.clone();
    let finished = guarded(rc, move |rc, result: PutResult| {
        if result.error.is_error() {
            if result.error.is_fatal() {
                done(Outcome::from_error(&result.error));
                return;
            }
            // The conflict copy will be uploaded on the next sync.
            done(Outcome::Done);
            return;
        }
        crate::syncfolders::note_remote_written(rc, &c, false);
        let path = c.clone();
        version_after_put(
            rc,
            &path,
            result.etag,
            Box::new(move |rc, version| {
                let content = match &remote.staged {
                    Some(s) => Content {
                        text: None,
                        hash: s.hash.borrow().clone(),
                    },
                    None => classify(&c, &remote.data),
                };
                save_state(
                    rc,
                    &c,
                    &content.hash,
                    &version,
                    content.text.as_deref(),
                    None,
                );
                done(Outcome::Done);
            }),
        );
    });
    match (data, staged_size) {
        (Some(data), _) => r(rc).put(&copy, data, options, finished),
        (None, Some(size)) => put_from_vault(rc, &copy, size, options, finished),
        (None, None) => {}
    }
}

fn delete_remote(rc: &RunRc, ctx: PathCtx, done: Done) {
    let options = RemoveOptions {
        if_match: ctx
            .remote
            .as_ref()
            .map_or_else(String::new, |r| r.etag.clone()),
    };
    let path = ctx.path.clone();
    r(rc).remove(
        &path,
        options,
        guarded(rc, move |rc, error: WebDavError| {
            if error.is(WebDavErrorCode::Precondition) {
                // Changed on the server since we listed it: the modification wins.
                note_precondition_retry(rc);
                let mut fresh = ctx;
                fresh.snap = None;
                fresh.remote = None;
                download(rc, fresh, done);
                return;
            }
            if error.is_error() {
                done(Outcome::from_error(&error));
                return;
            }
            crate::syncfolders::note_remote_deleted(rc, &ctx.path);
            forget(rc, &ctx.path);
            record(rc, &ctx.path, SyncAction::DeleteRemote);
            done(Outcome::Done);
        }),
    );
}

fn delete_local(rc: &RunRc, ctx: &PathCtx, done: Done) {
    if let Some(changed) = check_local_unchanged(rc, &ctx.path, ctx.snap.as_ref()) {
        done(changed);
        return;
    }
    let vault = v(rc);
    let ok = vault.borrow_mut().remove(&ctx.path, ChangeSource::Sync);
    if !ok {
        let error = vault.borrow().error_string().to_owned();
        done(Outcome::failed("write-failed", error));
        return;
    }
    forget(rc, &ctx.path);
    record(rc, &ctx.path, SyncAction::DeleteLocal);
    done(Outcome::Done);
}

fn is_json_object(text: &str) -> bool {
    let json = text.strip_prefix('\u{feff}').unwrap_or(text);
    matches!(parse(json.as_bytes()), Ok(Value::Object(_)))
}

/// The vault config is JSON: merged key by key unless the line merge is fine.
fn merge_config_text(base: &str, local: &str, remote: &str) -> Option<String> {
    if base.is_empty() {
        return merge_json3("", local, remote);
    }
    let result = merge3(base, local, remote);
    if result.clean && is_json_object(&result.text) {
        return Some(result.text);
    }
    merge_json3(base, local, remote)
}

/// A drawing by its name and start.
fn is_drawing_text(path: &str, text: &str) -> bool {
    let units = brulion_drawing::excalidraw::HEAD_BYTES;
    let mut end = 0;
    let mut count = 0;
    for (i, c) in text.char_indices() {
        if count + c.len_utf16() > units {
            break;
        }
        count += c.len_utf16();
        end = i + c.len_utf8();
    }
    brulion_drawing::drawingfile::looks_like_drawing_file(path, &text.as_bytes()[..end])
}

/// A text changed on both sides against its base (canvas by node, drawing by element, any
/// other text line by line).
fn merge_against_base(
    path: &str,
    base: &str,
    local: &str,
    remote: &str,
    now_ms: i64,
) -> Option<String> {
    let is_canvas = brulion_canvas::canvas::is_canvas_path(path);
    let is_drawing = !is_canvas && (is_drawing_text(path, local) || is_drawing_text(path, remote));
    if is_canvas || is_drawing {
        if remote == base {
            return Some(local.to_owned());
        }
        if local == base {
            return Some(remote.to_owned());
        }
    }
    if is_canvas {
        return brulion_canvas::merge_canvas_files(base, local, remote);
    }
    if is_drawing {
        let merged = brulion_drawing::merge::merge_drawing_files(
            base.as_bytes(),
            local.as_bytes(),
            remote.as_bytes(),
            now_ms,
        )?;
        return decode_sync_text(&merged);
    }
    let result = merge3(base, local, remote);
    if is_chat_data_file(path) {
        // A chat thread is the app's JSON, and a clean line merge need not be JSON (two messages
        // appended at the same place merge into one broken object): such a thread keeps both
        // versions instead (a conflict copy).
        return (result.clean && is_json_object(&result.text)).then_some(result.text);
    }
    result.clean.then_some(result.text)
}

fn merge_text(
    rc: &RunRc,
    path: &str,
    local: &str,
    remote: &str,
    state: Option<&SyncFileState>,
) -> Option<String> {
    // No history: merge against an empty base (keeps the union of both versions).
    let mut base = String::new();
    let mut have_base = true;
    if state.is_some() {
        let stored = st(rc).borrow().get(&base_key(path));
        have_base = stored.is_string();
        base = stored.to_qstring();
    }
    if path == VAULT_CONFIG_PATH {
        return merge_config_text(if have_base { &base } else { "" }, local, remote);
    }
    if path == VAULT_DICTIONARY_PATH {
        return Some(merge_word_set3(
            if have_base { &base } else { "" },
            local,
            remote,
        ));
    }
    if !have_base {
        return None;
    }
    merge_against_base(path, &base, local, remote, now(rc).ms)
}

/// The local files listed with `path`: the settings folder's data files, the persisted chat
/// threads, or the vault's files ([`list_local`] takes all three). A conflict copy is listed with
/// its original: it keeps the original's folder and extension — and the settings' copies, which
/// stay on this device (no list above takes them), with the settings
/// ([`brulion_vault::Vault::settings_conflict_files`]).
fn local_files_beside(rc: &RunRc, path: &str) -> Vec<FileStat> {
    let vault = v(rc);
    if is_notebook_data_file(path) {
        let mut vault = vault.borrow_mut();
        let mut files = vault.notebook_data_files();
        if path == VAULT_CONFIG_PATH {
            files.extend(vault.settings_conflict_files());
        }
        files
    } else if is_chat_data_file(path) {
        vault.borrow_mut().chat_data_files()
    } else {
        vault.borrow().files()
    }
}

fn find_conflict_copy(rc: &RunRc, path: &str, size: i64, hash: &str) -> Option<VaultPath> {
    let files = local_files_beside(rc, path);
    for file in files {
        if file.is_dir || file.size != size {
            continue;
        }
        let Some(parsed) = parse_brulion_conflict(&file.path) else {
            continue;
        };
        if parsed.original != path {
            continue;
        }
        let found = if streamed(rc, &file.path, size) {
            hash_in_pieces(rc, &file.path).ok()
        } else {
            v(rc)
                .borrow_mut()
                .read_binary(&file.path)
                .map(|b| fnv1a64_hex(&b))
        };
        if found.as_deref() == Some(hash) {
            return Some(file.path);
        }
    }
    None
}
