//! Shared in-memory test harness for `brulion-app-sync` integration tests:
//! deterministic [`TestRuntime`] (event loop + virtual timers + virtual clock),
//! [`TestPlatform`], [`MemFolderStorage`], [`FakeSyncthingTransport`], plus proven
//! in-memory WebDAV, GitHub, Forgejo, and GitLab servers.
#![allow(dead_code, unused_imports)]

pub mod fakeforgejo;
pub mod fakegithub;
pub mod fakegitlab;
pub mod fakeserver;
pub mod net;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_app_sync::{
    BackgroundRunner, FolderOpener, FsSecretStore, MemorySettingsStore, PlatformKind,
    PostedBackgroundRunner, SyncPlatform, SyncRuntime, WorkspaceGitHub, WorkspaceSync,
    utc_sync_time,
};
use brulion_host::Http;
use brulion_qt::clean_path;
use brulion_qurl::Url;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::{Callback, Post};
use brulion_sync::{
    FolderEntry, FolderError, FolderErrorCode, FolderListResult, FolderReadResult,
    FolderStatResult, FolderStorage, SyncTime, Task,
};
use brulion_vault::fs::{Replaced, VaultClock, VaultFs};
use brulion_vault::{LocalStore, MemFs, Vault, VaultEvent};

pub use fakeforgejo::FakeForgejo;
pub use fakegithub::FakeGitHub;
pub use fakegitlab::FakeGitLab;
pub use fakeserver::{FakeOptions, FakeWebDavServer, LoggedRequest, no_response, response, status};
pub use net::Net;

/// UTC milliseconds since epoch for a civil date and time.
pub fn civil_ms(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    ((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000
}

// -------------------------------------------------------------------------------------------------
// Deterministic TestRuntime (SyncRuntime + FakeWebDavServer + Net event loop)

struct TimerEntry {
    handle: i32,
    due_ms: i64,
    seq: u64,
    callback: Box<dyn FnOnce()>,
}

pub struct TestRuntime {
    tasks: RefCell<VecDeque<Task>>,
    timers: RefCell<Vec<TimerEntry>>,
    nets: RefCell<Vec<Rc<Net>>>,
    wall_ms: Cell<i64>,
    mono_ms: Cell<i64>,
    next_handle: Cell<i32>,
    next_seq: Cell<u64>,
}

impl Default for TestRuntime {
    fn default() -> Self {
        Self {
            tasks: RefCell::new(VecDeque::new()),
            timers: RefCell::new(Vec::new()),
            nets: RefCell::new(Vec::new()),
            wall_ms: Cell::new(civil_ms(2026, 11, 8, 10, 0, 0)),
            mono_ms: Cell::new(1_000),
            next_handle: Cell::new(1),
            next_seq: Cell::new(1),
        }
    }
}

impl TestRuntime {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn set_wall_ms(&self, ms: i64) {
        self.wall_ms.set(ms);
    }

    pub fn wall_ms(&self) -> i64 {
        self.wall_ms.get()
    }

    pub fn add_net(&self, net: &Rc<Net>) {
        self.nets.borrow_mut().push(Rc::clone(net));
    }

    pub fn post(self: &Rc<Self>) -> Post {
        let me = Rc::clone(self);
        Rc::new(move |task| me.tasks.borrow_mut().push_back(task))
    }

    pub fn runner(self: &Rc<Self>) -> Rc<dyn BackgroundRunner> {
        Rc::new(PostedBackgroundRunner::new(
            Rc::clone(self) as Rc<dyn SyncRuntime>
        )) as Rc<dyn BackgroundRunner>
    }

    fn step_immediate(&self) -> bool {
        let task = self.tasks.borrow_mut().pop_front();
        if let Some(task) = task {
            task();
            return true;
        }
        let nets: Vec<Rc<Net>> = self.nets.borrow().clone();
        for net in nets {
            if net.run_one() {
                return true;
            }
        }
        false
    }

    fn fire_next_due_timer(&self, up_to_mono: i64) -> bool {
        let entry = {
            let mut timers = self.timers.borrow_mut();
            let idx = timers
                .iter()
                .enumerate()
                .filter(|(_, t)| t.due_ms <= up_to_mono)
                .min_by_key(|(_, t)| (t.due_ms, t.seq))
                .map(|(i, _)| i);
            idx.map(|i| timers.remove(i))
        };
        let Some(entry) = entry else {
            return false;
        };
        let delta = (entry.due_ms - self.mono_ms.get()).max(0);
        if delta > 0 {
            self.mono_ms.set(self.mono_ms.get() + delta);
            self.wall_ms.set(self.wall_ms.get() + delta);
        }
        (entry.callback)();
        true
    }

    /// Drains all posted tasks and queued `Net` replies without advancing virtual time.
    pub fn drain(&self) {
        for _ in 0..500_000 {
            if !self.step_immediate() && !self.fire_next_due_timer(self.mono_ms.get()) {
                break;
            }
        }
    }

    /// Advances virtual time by `ms` milliseconds, firing all due timers and draining posted work.
    pub fn advance_ms(&self, ms: i64) {
        let target = self.mono_ms.get() + ms.max(0);
        for _ in 0..500_000 {
            if self.step_immediate() {
                continue;
            }
            if self.fire_next_due_timer(target) {
                continue;
            }
            break;
        }
        let remaining = (target - self.mono_ms.get()).max(0);
        if remaining > 0 {
            self.mono_ms.set(self.mono_ms.get() + remaining);
            self.wall_ms.set(self.wall_ms.get() + remaining);
        }
        self.drain();
    }

    /// Runs posted tasks and `Net` replies until `done()` holds (without advancing timers).
    pub fn run_until_no_timers(&self, mut done: impl FnMut() -> bool) -> bool {
        for _ in 0..500_000 {
            if done() {
                return true;
            }
            if !self.step_immediate() && !self.fire_next_due_timer(self.mono_ms.get()) {
                return done();
            }
        }
        done()
    }

    /// Runs posted tasks, `Net` replies, and advances virtual timers until `done()` holds or
    /// `max_virtual_ms` virtual time has elapsed.
    pub fn run_until(&self, mut done: impl FnMut() -> bool) -> bool {
        self.run_until_limit(600_000, &mut done)
    }

    pub fn run_until_limit(&self, max_virtual_ms: i64, done: &mut impl FnMut() -> bool) -> bool {
        let limit = self.mono_ms.get() + max_virtual_ms;
        for _ in 0..1_000_000 {
            if done() {
                return true;
            }
            if self.step_immediate() {
                continue;
            }
            if self.fire_next_due_timer(limit) {
                continue;
            }
            return done();
        }
        done()
    }

    pub fn pending_timer_count(&self) -> usize {
        self.timers.borrow().len()
    }
}

impl SyncRuntime for TestRuntime {
    fn post(&self, task: Task) {
        self.tasks.borrow_mut().push_back(task);
    }

    fn start_timer(&self, delay_ms: i64, callback: Box<dyn FnOnce()>) -> i32 {
        let handle = self.next_handle.get();
        self.next_handle.set(handle + 1);
        let seq = self.next_seq.get();
        self.next_seq.set(seq + 1);
        let due_ms = self.mono_ms.get() + delay_ms.max(0);
        self.timers.borrow_mut().push(TimerEntry {
            handle,
            due_ms,
            seq,
            callback,
        });
        handle
    }

    fn cancel_timer(&self, handle: i32) {
        if handle == 0 {
            return;
        }
        self.timers.borrow_mut().retain(|t| t.handle != handle);
    }

    fn now(&self) -> SyncTime {
        utc_sync_time(self.wall_ms.get())
    }

    fn monotonic_ms(&self) -> i64 {
        self.mono_ms.get()
    }
}

// -------------------------------------------------------------------------------------------------
// Vault & LocalStore helpers over MemFs

#[derive(Debug, Clone)]
pub struct TestVaultClock(pub Arc<AtomicI64>);

impl VaultClock for TestVaultClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }

    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::UTC
    }
}

pub fn open_vault(
    fs: &MemFs,
    root: &str,
    state_dir: &str,
    now_ms: i64,
) -> (Rc<RefCell<Vault>>, Rc<RefCell<LocalStore>>) {
    fs.mkdir_p(root);
    if !state_dir.is_empty() {
        fs.mkdir_p(state_dir);
    }
    let clock = Arc::new(TestVaultClock(Arc::new(AtomicI64::new(now_ms))));
    let mut vault = Vault::new(root, state_dir, Arc::new(fs.clone()), clock);
    vault.open().expect("vault open");
    let store_path = if state_dir.is_empty() {
        String::new()
    } else {
        format!("{}/store.json", clean_path(state_dir))
    };
    let store = LocalStore::new(Arc::new(fs.clone()), &store_path);
    (Rc::new(RefCell::new(vault)), Rc::new(RefCell::new(store)))
}

/// Drains `VaultEvent::Changed` from `vault` and forwards them to `sync`.
pub fn forward_vault_changes(vault: &Rc<RefCell<Vault>>, sync: &WorkspaceSync) {
    let events = vault.borrow_mut().take_events();
    for ev in events {
        if let VaultEvent::Changed(changes) = ev {
            sync.on_vault_changed(&changes);
        }
    }
}

/// Drains `VaultEvent::Changed` from `vault` and forwards them to `gh`.
pub fn forward_vault_changes_gh(vault: &Rc<RefCell<Vault>>, gh: &WorkspaceGitHub) {
    let events = vault.borrow_mut().take_events();
    for ev in events {
        if let VaultEvent::Changed(changes) = ev {
            gh.on_vault_changed(&changes);
        }
    }
}

// -------------------------------------------------------------------------------------------------
// TestPlatform (SyncPlatform double)

#[derive(Default)]
pub struct TestPlatform {
    pub kind: Cell<PlatformKind>,
    pub host_name: RefCell<String>,
    pub home_dir: RefCell<String>,
    pub env: RefCell<BTreeMap<String, String>>,
    pub files: RefCell<BTreeMap<String, Vec<u8>>>,
    pub pdf_suspended: Cell<bool>,
    pub pdf_transitions: RefCell<Vec<bool>>,
}

impl TestPlatform {
    pub fn new() -> Rc<Self> {
        let p = Rc::new(Self::default());
        *p.host_name.borrow_mut() = "komputer-testowy".to_owned();
        *p.home_dir.borrow_mut() = "/home/jan".to_owned();
        p
    }

    pub fn set_env(&self, key: &str, value: &str) {
        self.env
            .borrow_mut()
            .insert(key.to_owned(), value.to_owned());
    }

    pub fn set_file(&self, path: &str, bytes: &[u8]) {
        self.files
            .borrow_mut()
            .insert(clean_path(path), bytes.to_vec());
    }

    pub fn pdf_suspended(&self) -> bool {
        self.pdf_suspended.get()
    }

    pub fn pdf_transitions(&self) -> Vec<bool> {
        self.pdf_transitions.borrow().clone()
    }
}

impl SyncPlatform for TestPlatform {
    fn kind(&self) -> PlatformKind {
        self.kind.get()
    }

    fn host_name(&self) -> String {
        self.host_name.borrow().clone()
    }

    fn home_dir(&self) -> String {
        self.home_dir.borrow().clone()
    }

    fn env_var(&self, name: &str) -> Option<String> {
        self.env.borrow().get(name).cloned()
    }

    fn read_host_file(&self, path: &str, max_bytes: u64) -> Option<Vec<u8>> {
        let data = self.files.borrow().get(&clean_path(path))?.clone();
        if data.len() as u64 > max_bytes {
            return None;
        }
        Some(data)
    }

    fn set_pdf_readers_suspended(&self, suspended: bool) {
        self.pdf_suspended.set(suspended);
        self.pdf_transitions.borrow_mut().push(suspended);
    }
}

// -------------------------------------------------------------------------------------------------
// MemFolderStorage (in-memory FolderStorage over MemFs)

pub struct MemFolderStorage {
    fs: MemFs,
    root: String,
    unavailable: Cell<bool>,
}

impl MemFolderStorage {
    pub fn new(fs: MemFs, root: &str) -> Rc<Self> {
        Rc::new(Self {
            fs,
            root: clean_path(root),
            unavailable: Cell::new(false),
        })
    }

    pub fn set_unavailable(&self, on: bool) {
        self.unavailable.set(on);
    }

    fn full(&self, rel: &str) -> String {
        if rel.is_empty() {
            self.root.clone()
        } else {
            format!("{}/{}", self.root, rel.trim_start_matches('/'))
        }
    }

    fn check_root(&self) -> Result<(), FolderError> {
        if self.unavailable.get() {
            return Err(FolderError::make(
                FolderErrorCode::Unavailable,
                format!("Folder {} is unavailable", self.root),
            ));
        }
        match self.fs.metadata(&self.root) {
            Some(m) if m.is_dir() => Ok(()),
            _ => Err(FolderError::make(
                FolderErrorCode::Unavailable,
                format!("Folder {} does not exist", self.root),
            )),
        }
    }
}

impl FolderStorage for MemFolderStorage {
    fn describe(&self) -> String {
        self.root.clone()
    }

    fn stat(&self, path: &str) -> FolderStatResult {
        if let Err(error) = self.check_root() {
            return FolderStatResult { entry: None, error };
        }
        let abs = self.full(path);
        match self.fs.metadata(&abs).and_then(|m| m.target) {
            Some(t) => FolderStatResult {
                entry: Some(FolderEntry {
                    name: path.rsplit('/').next().unwrap_or("").to_owned(),
                    is_dir: t.kind == brulion_vault::Kind::Dir,
                    size: t.size,
                    mtime: t.mtime_ms,
                }),
                error: FolderError::default(),
            },
            None => FolderStatResult::default(),
        }
    }

    fn list(&self, folder: &str) -> FolderListResult {
        if let Err(error) = self.check_root() {
            return FolderListResult {
                entries: Vec::new(),
                error,
            };
        }
        let abs = self.full(folder);
        match self.fs.metadata(&abs) {
            Some(m) if m.is_dir() => {}
            _ => {
                return FolderListResult {
                    entries: Vec::new(),
                    error: FolderError::make(
                        FolderErrorCode::NotFound,
                        format!("Folder {folder} not found"),
                    ),
                };
            }
        }
        let names = match self.fs.read_dir(&abs) {
            Ok(n) => n,
            Err(msg) => {
                return FolderListResult {
                    entries: Vec::new(),
                    error: FolderError::make(FolderErrorCode::Failed, msg),
                };
            }
        };
        let mut entries = Vec::new();
        for name in names {
            let child = format!("{abs}/{name}");
            if let Some(t) = self.fs.metadata(&child).and_then(|m| m.target) {
                entries.push(FolderEntry {
                    name,
                    is_dir: t.kind == brulion_vault::Kind::Dir,
                    size: t.size,
                    mtime: t.mtime_ms,
                });
            }
        }
        FolderListResult {
            entries,
            error: FolderError::default(),
        }
    }

    fn read(&self, path: &str, max_bytes: i64) -> FolderReadResult {
        if let Err(error) = self.check_root() {
            return FolderReadResult {
                data: Vec::new(),
                error,
            };
        }
        let abs = self.full(path);
        match self.fs.metadata(&abs) {
            Some(m) if m.is_file() => {}
            _ => {
                return FolderReadResult {
                    data: Vec::new(),
                    error: FolderError::make(
                        FolderErrorCode::NotFound,
                        format!("{path} not found"),
                    ),
                };
            }
        }
        match self.fs.read(&abs, max_bytes.max(0) as u64) {
            Ok(Some(data)) => FolderReadResult {
                data,
                error: FolderError::default(),
            },
            Ok(None) => FolderReadResult {
                data: Vec::new(),
                error: FolderError::make(
                    FolderErrorCode::Failed,
                    format!("{path} exceeds {max_bytes} bytes"),
                ),
            },
            Err(msg) => FolderReadResult {
                data: Vec::new(),
                error: FolderError::make(FolderErrorCode::Failed, msg),
            },
        }
    }

    fn write(&self, path: &str, data: &[u8]) -> FolderStatResult {
        if let Err(error) = self.check_root() {
            return FolderStatResult { entry: None, error };
        }
        let abs = self.full(path);
        let parent = abs.rfind('/').map_or("", |i| &abs[..i]);
        if !parent.is_empty() && !self.fs.metadata(parent).is_some_and(|m| m.is_dir()) {
            return FolderStatResult {
                entry: None,
                error: FolderError::make(
                    FolderErrorCode::NotFound,
                    format!("Parent of {path} missing"),
                ),
            };
        }
        if !self.fs.write_file(&abs, data, None) {
            return FolderStatResult {
                entry: None,
                error: FolderError::make(
                    FolderErrorCode::Failed,
                    format!("Could not write {path}"),
                ),
            };
        }
        self.stat(path)
    }

    fn make_folder(&self, path: &str) -> FolderError {
        if path.is_empty() {
            if self.unavailable.get() {
                return FolderError::make(FolderErrorCode::Unavailable, "Unavailable");
            }
            if self.fs.create_dir_all(&self.root) {
                return FolderError::default();
            }
            return FolderError::make(FolderErrorCode::Failed, "Could not create root");
        }
        if let Err(error) = self.check_root() {
            return error;
        }
        let abs = self.full(path);
        if self.fs.metadata(&abs).is_some_and(|m| m.exists()) {
            return FolderError::make(FolderErrorCode::Exists, format!("{path} already exists"));
        }
        let parent = abs.rfind('/').map_or("", |i| &abs[..i]);
        if !parent.is_empty() && !self.fs.metadata(parent).is_some_and(|m| m.is_dir()) {
            return FolderError::make(
                FolderErrorCode::NotFound,
                format!("Parent of {path} missing"),
            );
        }
        if self.fs.create_dir(&abs) {
            FolderError::default()
        } else {
            FolderError::make(FolderErrorCode::Failed, format!("Could not mkdir {path}"))
        }
    }

    fn remove(&self, path: &str) -> FolderError {
        if let Err(error) = self.check_root() {
            return error;
        }
        let abs = self.full(path);
        let Some(meta) = self.fs.metadata(&abs) else {
            return FolderError::make(FolderErrorCode::NotFound, format!("{path} not found"));
        };
        let ok = if meta.is_dir() {
            self.fs.remove_dir_all(&abs)
        } else {
            self.fs.remove_file(&abs)
        };
        if ok {
            FolderError::default()
        } else {
            FolderError::make(FolderErrorCode::Failed, format!("Could not remove {path}"))
        }
    }

    fn move_path(&self, from: &str, to: &str, overwrite: bool) -> FolderError {
        if let Err(error) = self.check_root() {
            return error;
        }
        let src = self.full(from);
        let dst = self.full(to);
        if !self.fs.metadata(&src).is_some_and(|m| m.exists()) {
            return FolderError::make(FolderErrorCode::NotFound, format!("{from} not found"));
        }
        let parent = dst.rfind('/').map_or("", |i| &dst[..i]);
        if !parent.is_empty() && !self.fs.metadata(parent).is_some_and(|m| m.is_dir()) {
            return FolderError::make(FolderErrorCode::NotFound, format!("Parent of {to} missing"));
        }
        if let Some(meta) = self.fs.metadata(&dst)
            && meta.exists()
        {
            if !overwrite {
                return FolderError::make(FolderErrorCode::Exists, format!("{to} exists"));
            }
            if meta.is_dir() {
                let _ = self.fs.remove_dir_all(&dst);
            } else {
                let _ = self.fs.remove_file(&dst);
            }
        }
        if self.fs.rename(&src, &dst) {
            FolderError::default()
        } else {
            FolderError::make(
                FolderErrorCode::Failed,
                format!("Could not move {from} to {to}"),
            )
        }
    }
}

pub fn mem_folder_opener(fs: MemFs) -> FolderOpener {
    Rc::new(move |address: &str| {
        if address.trim().is_empty() {
            return None;
        }
        Some(MemFolderStorage::new(fs.clone(), address) as Rc<dyn FolderStorage>)
    })
}

// -------------------------------------------------------------------------------------------------
// FakeSyncthingTransport (HttpTransport double for Syncthing REST API)

#[derive(Debug, Clone)]
pub struct FakeSyncthingState {
    pub api_key: String,
    pub offline: bool,
    pub folder_id: String,
    pub folder_label: String,
    pub folder_path: String,
    pub state: String,
    pub need_bytes: i64,
    pub global_bytes: i64,
    pub errors: i32,
    pub connected: i32,
    pub requests: Vec<String>,
}

impl Default for FakeSyncthingState {
    fn default() -> Self {
        Self {
            api_key: "st-secret-key".to_owned(),
            offline: false,
            folder_id: "notes-id".to_owned(),
            folder_label: "Notatki".to_owned(),
            folder_path: "/vault".to_owned(),
            state: "idle".to_owned(),
            need_bytes: 0,
            global_bytes: 1000,
            errors: 0,
            connected: 2,
            requests: Vec::new(),
        }
    }
}

pub struct FakeSyncthingTransport {
    runtime: Rc<TestRuntime>,
    pub state: RefCell<FakeSyncthingState>,
    next_id: Cell<u64>,
}

impl FakeSyncthingTransport {
    pub fn new(runtime: Rc<TestRuntime>) -> Rc<Self> {
        Rc::new(Self {
            runtime,
            state: RefCell::new(FakeSyncthingState::default()),
            next_id: Cell::new(1),
        })
    }
}

impl HttpTransport for FakeSyncthingTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        let url = Url::new(&request.url);
        let path = url.path_fully_encoded();
        let query = url.query_fully_encoded();
        let api_key = request
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("x-api-key"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default();

        let resp = {
            let mut st = self.state.borrow_mut();
            st.requests.push(if query.is_empty() {
                path.clone()
            } else {
                format!("{path}?{query}")
            });
            if st.offline {
                TransportResponse {
                    status: 0,
                    network_error: "Connection refused".to_owned(),
                    ..TransportResponse::default()
                }
            } else if api_key != st.api_key {
                TransportResponse {
                    status: 403,
                    body: b"CSRF Error / Invalid API Key".to_vec(),
                    ..TransportResponse::default()
                }
            } else if path == "/rest/system/ping" {
                TransportResponse {
                    status: 200,
                    body: br#"{"ping":"pong"}"#.to_vec(),
                    ..TransportResponse::default()
                }
            } else if path == "/rest/config/folders" {
                let body = if st.folder_id.is_empty() {
                    "[]".to_owned()
                } else {
                    format!(
                        r#"[{{"id":"{}","label":"{}","path":"{}","paused":false}}]"#,
                        st.folder_id, st.folder_label, st.folder_path
                    )
                };
                TransportResponse {
                    status: 200,
                    body: body.into_bytes(),
                    ..TransportResponse::default()
                }
            } else if path == "/rest/db/status" {
                let body = format!(
                    r#"{{"state":"{}","needBytes":{},"globalBytes":{},"errors":{},"pullErrors":0}}"#,
                    st.state, st.need_bytes, st.global_bytes, st.errors
                );
                TransportResponse {
                    status: 200,
                    body: body.into_bytes(),
                    ..TransportResponse::default()
                }
            } else if path == "/rest/system/connections" {
                let mut entries = Vec::new();
                for i in 0..st.connected {
                    entries.push(format!(r#""dev-{i}":{{"connected":true}}"#));
                }
                entries.push(r#""dev-off":{"connected":false}"#.to_owned());
                let body = format!(r#"{{"connections":{{{}}}}}"#, entries.join(","));
                TransportResponse {
                    status: 200,
                    body: body.into_bytes(),
                    ..TransportResponse::default()
                }
            } else {
                TransportResponse {
                    status: 404,
                    body: b"Not Found".to_vec(),
                    ..TransportResponse::default()
                }
            }
        };

        self.runtime.post(Box::new(move || done(resp)));
        id
    }

    fn cancel(&self, _id: u64) {}
}
