//! Bidirectional sync of a vault with a WebDAV folder (`syncengine.h`): the decision table, the
//! paths it syncs, the store's keys and [`SyncEngine`], which starts runs ([`crate::syncrun`]) and
//! keeps the rename journal. See the C++ header for the rules; they are the same here.
//!
//! The engine does no I/O of its own (R7): the vault (`brulion-vault` over the host's file
//! system), the store, the WebDAV client ([`Remote`]), the event loop ([`Post`]), the clocks and
//! the store's lock between processes are lent by the host. Everything runs on one thread.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use brulion_qtjson::{Object, Value};
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::Vault;
use brulion_vault::config::{COMMENTS_FOLDER, is_notebook_data_file};
use brulion_vault::localstore::LocalStore;
use brulion_vault::types::{ChangeSource, ChangeType, VaultChange, VaultPath};

use crate::remote::{HttpExchange, Post, Remote, StoreLocker, SyncTime};
use crate::syncrun::{self, RunRc};
use crate::synctypes::*;

/// Files the engine merges as text, by extension: md markdown txt json csv canvas css ics opml
/// html svg. Everything else is transferred as opaque bytes.
pub fn is_sync_text_path(path: &str) -> bool {
    const TEXT: [&str; 11] = [
        "md", "markdown", "txt", "json", "csv", "canvas", "css", "ics", "opml", "html", "svg",
    ];
    let name = paths::basename(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => TEXT.contains(&to_lower(&name[dot + 1..]).as_str()),
        _ => false,
    }
}

/// `paths::is_ignored`, with hidden (dot) segments compared in any letter case.
fn is_ignored_any_case(path: &str) -> bool {
    if paths::is_ignored(path) {
        return true;
    }
    let lowered: Vec<String> = path
        .split('/')
        .map(|s| {
            if s.starts_with('.') {
                to_lower(s)
            } else {
                s.to_owned()
            }
        })
        .collect();
    let lowered = lowered.join("/");
    lowered != path && paths::is_ignored(&lowered)
}

/// Paths the engine syncs: everything the vault tracks except ignored folders (hidden ones in any
/// letter case) and temp files, plus the notebook's settings files and comments (never
/// `.brulion/chats/`, which stays device-local and syncs exclusively via live Tailscale/ACP).
pub fn is_syncable_path(path: &str) -> bool {
    let p = paths::normalize(path);
    if p.is_empty() {
        return false;
    }
    if is_notebook_data_file(&p) || p == COMMENTS_FOLDER {
        return true;
    }
    !is_ignored_any_case(&p)
}

/// Strict UTF-8 decoding for sync (a leading BOM is dropped); `None` when the bytes are not
/// valid UTF-8 — such files travel as raw bytes, never re-encoded.
pub fn decode_sync_text(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

/// Facts about one path that decide what to do ([`plan_sync`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyncFacts {
    pub local: bool,
    pub remote: bool,
    /// A sync state exists (the path was synced before).
    pub known: bool,
    pub local_changed: bool,
    pub remote_changed: bool,
}

/// What to do with a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncPlan {
    Noop,
    Upload,
    Download,
    Reconcile,
    DeleteRemote,
    DeleteLocal,
    Forget,
}

/// The decision table (pure). Reconcile = compare contents and merge. A deletion on one side
/// loses against a modification on the other (the modified file is restored).
pub fn plan_sync(f: &SyncFacts) -> SyncPlan {
    if !f.known {
        return match (f.local, f.remote) {
            (true, true) => SyncPlan::Reconcile,
            (true, false) => SyncPlan::Upload,
            (false, true) => SyncPlan::Download,
            (false, false) => SyncPlan::Forget,
        };
    }
    if f.local && f.remote {
        return match (f.local_changed, f.remote_changed) {
            (true, true) => SyncPlan::Reconcile,
            (true, false) => SyncPlan::Upload,
            (false, true) => SyncPlan::Download,
            (false, false) => SyncPlan::Noop,
        };
    }
    if f.local {
        return if f.local_changed {
            SyncPlan::Upload
        } else {
            SyncPlan::DeleteLocal
        };
    }
    if f.remote {
        return if f.remote_changed {
            SyncPlan::Download
        } else {
            SyncPlan::DeleteRemote
        };
    }
    SyncPlan::Forget
}

/// Group sorted paths whose names differ only in letter case; inside a group, names that exist
/// locally but not on the server come first.
pub fn group_by_case(
    sorted_paths: &[String],
    is_local: &dyn Fn(&str) -> bool,
    is_remote: &dyn Fn(&str) -> bool,
) -> Vec<Vec<String>> {
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut group_of: std::collections::BTreeMap<String, usize> = Default::default();
    for path in sorted_paths {
        let key = to_lower(path);
        match group_of.get(&key) {
            Some(&i) => groups[i].push(path.clone()),
            None => {
                group_of.insert(key, groups.len());
                groups.push(vec![path.clone()]);
            }
        }
    }
    let rank = |p: &str| if is_local(p) && !is_remote(p) { 0 } else { 1 };
    for group in &mut groups {
        if group.len() > 1 {
            group.sort_by(|a, b| {
                rank(a)
                    .cmp(&rank(b))
                    .then_with(|| brulion_util::strings::utf16_cmp(a, b))
            });
        }
    }
    groups
}

/// "sync/state/<path>".
pub fn state_key(path: &str) -> String {
    format!("sync/state/{path}")
}
/// "sync/base/<path>".
pub fn base_key(path: &str) -> String {
    format!("sync/base/{path}")
}
/// "sync/folder/<path>": a folder that existed on both sides after a run.
pub fn folder_key(path: &str) -> String {
    format!("sync/folder/{path}")
}
/// "sync/renamed/<new path>" -> {"from": synced path}: the rename journal.
pub fn renamed_key(path: &str) -> String {
    format!("sync/renamed/{path}")
}
/// "sync/meta".
pub const META_KEY: &str = "sync/meta";

/// Mass-deletion guard: a side loses more than this share of its files ...
pub const MASS_DELETION_RATIO: f64 = 0.25;
/// ... and at least this many files.
pub const MASS_DELETION_MIN_FILES: i32 = 10;

/// Listeners of the engine's signals.
pub type ProgressListener = Box<dyn Fn(&SyncProgress)>;
pub type ReportListener = Box<dyn Fn(&SyncReport)>;
/// Called once with a run's report.
pub type SyncDoneCallback = Box<dyn FnOnce(&SyncReport)>;

pub(crate) struct EngineInner {
    pub vault: Weak<RefCell<Vault>>,
    pub remote: Weak<dyn Remote>,
    pub store: Weak<RefCell<LocalStore>>,
    pub device: String,
    pub post: Post,
    pub clock: Rc<dyn Fn() -> SyncTime>,
    pub monotonic: Rc<dyn Fn() -> i64>,
    pub locker: Option<StoreLocker>,
    pub concurrency: i32,
    pub max_file_size: i64,
    pub stream_above: i64,
    pub max_base_size: i64,
    pub run: Option<RunRc>,
    pub waiters: Vec<SyncDoneCallback>,
    pub next_run_number: i32,
    pub on_started: Vec<Box<dyn Fn()>>,
    pub on_progress: Vec<ProgressListener>,
    pub on_finished: Vec<ReportListener>,
}

pub(crate) type EngineRc = Rc<RefCell<EngineInner>>;

/// Bidirectional vault ⇄ WebDAV sync with three-way merge (`SyncEngine`).
pub struct SyncEngine {
    pub(crate) inner: EngineRc,
}

impl std::fmt::Debug for SyncEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncEngine")
            .field("device", &self.inner.borrow().device)
            .finish_non_exhaustive()
    }
}

impl SyncEngine {
    /// None of the dependencies is owned (a dependency gone during a run ends it with
    /// NotReady); `device` names this device in conflict copies.
    pub fn new(
        vault: &Rc<RefCell<Vault>>,
        remote: &Rc<dyn Remote>,
        store: &Rc<RefCell<LocalStore>>,
        device: &str,
        post: Post,
        clock: Rc<dyn Fn() -> SyncTime>,
        monotonic: Rc<dyn Fn() -> i64>,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(EngineInner {
                vault: Rc::downgrade(vault),
                remote: Rc::downgrade(remote),
                store: Rc::downgrade(store),
                device: device.to_owned(),
                post,
                clock,
                monotonic,
                locker: None,
                concurrency: 4,
                max_file_size: 200 * 1024 * 1024,
                stream_above: 4 * 1024 * 1024,
                max_base_size: 2 * 1024 * 1024,
                run: None,
                waiters: Vec::new(),
                next_run_number: 1,
                on_started: Vec::new(),
                on_progress: Vec::new(),
                on_finished: Vec::new(),
            })),
        }
    }

    pub fn device(&self) -> String {
        self.inner.borrow().device.clone()
    }
    /// The store's lock between processes (default: none).
    pub fn set_store_locker(&self, locker: Option<StoreLocker>) {
        self.inner.borrow_mut().locker = locker;
    }
    pub fn set_clock(&self, clock: Rc<dyn Fn() -> SyncTime>) {
        self.inner.borrow_mut().clock = clock;
    }
    pub fn now(&self) -> SyncTime {
        let clock = self.inner.borrow().clock.clone();
        clock()
    }
    /// Transfers in flight (default 4, at least 1).
    pub fn set_concurrency(&self, count: i32) {
        self.inner.borrow_mut().concurrency = count.max(1);
    }
    pub fn concurrency(&self) -> i32 {
        self.inner.borrow().concurrency
    }
    /// Larger files are skipped (default 200 MB).
    pub fn set_max_file_size(&self, bytes: i64) {
        self.inner.borrow_mut().max_file_size = bytes.max(0);
    }
    pub fn max_file_size(&self) -> i64 {
        self.inner.borrow().max_file_size
    }
    /// Text files up to this size keep a merge base (default 2 MB).
    pub fn set_max_base_size(&self, bytes: i64) {
        self.inner.borrow_mut().max_base_size = bytes.max(0);
    }
    pub fn max_base_size(&self) -> i64 {
        self.inner.borrow().max_base_size
    }
    /// Files other than notes larger than this travel in pieces (default 4 MiB; 0: all of them).
    pub fn set_stream_above(&self, bytes: i64) {
        self.inner.borrow_mut().stream_above = bytes.max(0);
    }
    pub fn stream_above(&self) -> i64 {
        self.inner.borrow().stream_above
    }
    pub fn is_syncing(&self) -> bool {
        self.inner.borrow().run.is_some()
    }
    /// Number of the next run (default 1).
    pub fn set_next_run_number(&self, number: i32) {
        self.inner.borrow_mut().next_run_number = number.max(1);
    }
    pub fn next_run_number(&self) -> i32 {
        self.inner.borrow().next_run_number
    }
    pub fn on_started(&self, listener: Box<dyn Fn()>) {
        self.inner.borrow_mut().on_started.push(listener);
    }
    pub fn on_progress(&self, listener: ProgressListener) {
        self.inner.borrow_mut().on_progress.push(listener);
    }
    pub fn on_finished(&self, listener: ReportListener) {
        self.inner.borrow_mut().on_finished.push(listener);
    }

    /// What the running run waits for.
    pub fn activity(&self) -> SyncActivity {
        let run = self.inner.borrow().run.clone();
        run.map(|r| syncrun::activity(&r)).unwrap_or_default()
    }

    /// A finished request of the client (the run's statistics).
    pub fn on_exchange(&self, exchange: &HttpExchange) {
        let run = self.inner.borrow().run.clone();
        if let Some(run) = run {
            syncrun::on_exchange(&run, exchange);
        }
    }

    /// Where the client reports its finished requests (`WebDavClient::exchanged`).
    pub fn exchange_sink(&self) -> Rc<dyn Fn(&HttpExchange)> {
        let weak = Rc::downgrade(&self.inner);
        Rc::new(move |exchange: &HttpExchange| {
            let run = weak.upgrade().and_then(|e| e.borrow().run.clone());
            if let Some(run) = run {
                syncrun::on_exchange(&run, exchange);
            }
        })
    }

    /// Start a run, or join the running one (then `options` are ignored). `done` gets the report
    /// — also when cancelled or failed — after the finished listeners. True when a new run
    /// started.
    pub fn sync(&self, options: SyncRunOptions, done: Option<SyncDoneCallback>) -> bool {
        let number = {
            let mut e = self.inner.borrow_mut();
            if let Some(done) = done {
                e.waiters.push(done);
            }
            if e.run.is_some() {
                return false;
            }
            let number = e.next_run_number;
            e.next_run_number += 1;
            number
        };
        if let Some(remote) = self.inner.borrow().remote.upgrade() {
            remote.set_log_tag(&format!("#{number}"));
        }
        let run = syncrun::new_run(&self.inner, options, number);
        self.inner.borrow_mut().run = Some(run.clone());
        let listeners = std::mem::take(&mut self.inner.borrow_mut().on_started);
        for l in &listeners {
            l();
        }
        let mut e = self.inner.borrow_mut();
        let added = std::mem::replace(&mut e.on_started, listeners);
        e.on_started.extend(added);
        drop(e);
        syncrun::start(&run);
        true
    }

    /// Stop the running sync between files; transfers in flight complete.
    pub fn cancel(&self) {
        let run = self.inner.borrow().run.clone();
        if let Some(run) = run {
            syncrun::cancel(&run);
        }
    }

    /// A dependency went away: the running run ends with NotReady (from the event loop).
    pub fn dependency_destroyed(&self) {
        let (run, post) = {
            let e = self.inner.borrow();
            (e.run.as_ref().map(Rc::downgrade), e.post.clone())
        };
        if let Some(weak) = run {
            post(Box::new(move || {
                if let Some(run) = weak.upgrade() {
                    syncrun::dependency_lost(&run);
                }
            }));
        }
    }

    fn store(&self) -> Option<Rc<RefCell<LocalStore>>> {
        self.inner.borrow().store.upgrade()
    }

    /// Forget all bookkeeping: the next sync behaves like the first one.
    pub fn reset_state(&self) {
        reset_state(&self.inner);
    }

    /// Stored state of one path.
    pub fn state_of(&self, path: &str) -> Option<SyncFileState> {
        let store = self.store()?;
        let v = store.borrow().get(&state_key(&paths::normalize(path)));
        SyncFileState::from_json(v.as_object()?)
    }

    /// Stored merge base (last synced text) of one path.
    pub fn merge_base_of(&self, path: &str) -> Option<String> {
        let store = self.store()?;
        let v = store.borrow().get(&base_key(&paths::normalize(path)));
        v.as_str().map(str::to_owned)
    }

    /// The folder existed on both sides after a run.
    pub fn knows_folder(&self, path: &str) -> bool {
        self.store()
            .is_some_and(|s| s.borrow().contains(&folder_key(&paths::normalize(path))))
    }

    /// The synced path `path` was renamed from in the vault since it was last synced ("" when
    /// none is recorded).
    pub fn renamed_from(&self, path: &str) -> VaultPath {
        self.store().map_or_else(String::new, |s| {
            s.borrow()
                .get(&renamed_key(&paths::normalize(path)))
                .get("from")
                .to_qstring()
        })
    }

    /// The vault's changes (`Vault::changed`): the rename journal follows renames and deletions.
    pub fn on_vault_changed(&self, changes: &[VaultChange]) {
        let Some(store) = self.store() else {
            return;
        };
        let mut store = store.borrow_mut();
        for change in changes {
            if change.kind == ChangeType::Deleted {
                store.remove(&renamed_key(&change.path));
                continue;
            }
            if change.kind != ChangeType::Renamed {
                continue;
            }
            // A chain (A -> B -> C) is recorded from its start; renamed back, nothing is left.
            let earlier = store.get(&renamed_key(&change.old_path));
            store.remove(&renamed_key(&change.old_path));
            if matches!(change.source, ChangeSource::Sync | ChangeSource::External) {
                continue;
            }
            let origin = if earlier.is_object() {
                earlier.get("from").to_qstring()
            } else {
                change.old_path.clone()
            };
            if origin.is_empty()
                || origin == change.path
                || !is_syncable_path(&change.path)
                || !store.contains(&state_key(&origin))
            {
                continue;
            }
            let mut o = Object::new();
            o.insert("from", Value::String(origin.as_str().into()));
            store.set(&renamed_key(&change.path), Value::Object(o));
        }
    }
}

impl Drop for SyncEngine {
    fn drop(&mut self) {
        let run = self.inner.borrow_mut().run.take();
        if let Some(run) = run {
            syncrun::abandon(&run);
        }
    }
}

pub(crate) fn reset_state(engine: &EngineRc) {
    let Some(store) = engine.borrow().store.upgrade() else {
        return;
    };
    let mut s = store.borrow_mut();
    s.remove_prefix(&state_key(""));
    s.remove_prefix(&base_key(""));
    s.remove_prefix(&folder_key(""));
    s.remove_prefix(&renamed_key(""));
    s.remove(META_KEY);
}

/// The run finished: listeners first, then the waiters.
pub(crate) fn run_finished(engine: &EngineRc, report: &SyncReport) {
    let (waiters, listeners) = {
        let mut e = engine.borrow_mut();
        e.run = None;
        (
            std::mem::take(&mut e.waiters),
            std::mem::take(&mut e.on_finished),
        )
    };
    for l in &listeners {
        l(report);
    }
    {
        let mut e = engine.borrow_mut();
        let added = std::mem::replace(&mut e.on_finished, listeners);
        e.on_finished.extend(added);
    }
    for w in waiters {
        w(report);
    }
}

pub(crate) fn emit_progress(engine: &EngineRc, progress: &SyncProgress) {
    let listeners = std::mem::take(&mut engine.borrow_mut().on_progress);
    for l in &listeners {
        l(progress);
    }
    let mut e = engine.borrow_mut();
    let added = std::mem::replace(&mut e.on_progress, listeners);
    e.on_progress.extend(added);
}
