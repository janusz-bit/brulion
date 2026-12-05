//! The engine's test harness (the C++ tests' synctest.h and fakewebdavserver.h, at the WebDAV
//! client's level): an event loop, an in-memory WebDAV server of the Nextcloud flavour (ETags,
//! oc:fileid kept on overwrite and move, If-Match / If-None-Match, MOVE with Overwrite, hooks that
//! inject failures, a request log), a client over it ([`MemRemote`]) and devices (a vault over
//! `MemFs`, a store, an engine).
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_qt::{IsoDateTime, IsoZone};
use brulion_sync::*;
use brulion_vault::fs::VaultClock;
use brulion_vault::{LocalStore, MemFs, Vault};

// ---------------------------------------------------------------------------------------------
// Event loop

/// The host's event loop: tasks run in order, one at a time.
#[derive(Default)]
pub struct EventLoop {
    queue: RefCell<VecDeque<Task>>,
    pub steps: Cell<u64>,
}

impl EventLoop {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn post(self: &Rc<Self>) -> Post {
        let me = self.clone();
        Rc::new(move |task| me.queue.borrow_mut().push_back(task))
    }

    pub fn push(&self, task: Task) {
        self.queue.borrow_mut().push_back(task);
    }

    /// Run tasks until `done` holds or nothing is left; false when it never held.
    pub fn run_until(&self, done: impl Fn() -> bool) -> bool {
        for _ in 0..10_000_000 {
            if done() {
                return true;
            }
            let task = self.queue.borrow_mut().pop_front();
            match task {
                Some(task) => {
                    self.steps.set(self.steps.get() + 1);
                    task();
                }
                None => return done(),
            }
        }
        done()
    }

    pub fn run_all(&self) {
        self.run_until(|| false);
    }

    pub fn is_idle(&self) -> bool {
        self.queue.borrow().is_empty()
    }
}

// ---------------------------------------------------------------------------------------------
// Clock

/// A controllable wall clock (UTC), starting at 2026-10-14 10:00:00.
#[derive(Clone)]
pub struct TestClock {
    pub ms: Arc<AtomicI64>,
}

pub const START_MS: i64 = 1_791_972_000_000; // 2026-10-14T10:00:00Z

impl Default for TestClock {
    fn default() -> Self {
        Self {
            ms: Arc::new(AtomicI64::new(START_MS)),
        }
    }
}

impl std::fmt::Debug for TestClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TestClock({})", self.now_ms())
    }
}

impl VaultClock for TestClock {
    fn now_ms(&self) -> i64 {
        self.ms.load(Ordering::SeqCst)
    }
    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::UTC
    }
}

impl TestClock {
    pub fn advance(&self, ms: i64) {
        self.ms.fetch_add(ms, Ordering::SeqCst);
    }
    pub fn now(&self) -> SyncTime {
        sync_time(self.now_ms())
    }
}

/// ms since the epoch as the engine's time (UTC as the local zone).
pub fn sync_time(ms: i64) -> SyncTime {
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    SyncTime {
        local: IsoDateTime {
            year: y as i32,
            month: m as u8,
            day: d as u8,
            hour: (rest / 3_600_000) as u8,
            minute: (rest / 60_000 % 60) as u8,
            second: (rest / 1000 % 60) as u8,
            msec: (rest % 1000) as u16,
            zone: IsoZone::Local,
        },
        ms,
    }
}

// ---------------------------------------------------------------------------------------------
// The server

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub is_dir: bool,
    pub data: Vec<u8>,
    pub mtime: i64,
    pub etag: String,
    pub file_id: String,
}

#[derive(Debug, Clone)]
pub struct ServerOptions {
    pub put_etag: bool,
    pub no_etags: bool,
    pub supports_move: bool,
    pub move_keeps_etags: bool,
    pub file_ids: bool,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            put_etag: true,
            no_etags: false,
            supports_move: true,
            move_keeps_etags: true,
            file_ids: false,
        }
    }
}

/// One request as the server saw it: its method and the path relative to the user root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    pub method: String,
    pub path: String,
    pub if_match: String,
    pub if_none_match: bool,
}

/// A hook may answer a request in the server's place with an error (method, path relative to
/// the user root).
pub type Hook = Box<dyn Fn(&str, &str) -> Option<WebDavError>>;

/// An in-memory WebDAV server (paths relative to the user root, "" the root itself).
pub struct MemServer {
    pub options: RefCell<ServerOptions>,
    pub nodes: RefCell<BTreeMap<String, Node>>,
    etag_counter: Cell<u32>,
    file_id_counter: Cell<u32>,
    pub clock: TestClock,
    pub log: RefCell<Vec<Logged>>,
    pub hooks: RefCell<Vec<Hook>>,
    in_flight: RefCell<HashMap<String, i32>>,
    peak: RefCell<HashMap<String, i32>>,
    pub event_loop: Rc<EventLoop>,
    /// Requests of these methods are answered only after this many more turns of the loop.
    pub latency: RefCell<HashMap<String, u32>>,
    /// The largest piece of a file that crossed the transport at once (a GET's body or one
    /// piece of a streamed one, a PUT's body or one piece read from its source).
    pub largest_payload: Cell<usize>,
    /// Streamed GETs of paths ending in `.0` break off after `.1` bytes (`None`: never).
    pub drop_streamed: RefCell<Option<(String, usize)>>,
}

fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

impl MemServer {
    pub fn new(event_loop: &Rc<EventLoop>, clock: &TestClock) -> Rc<Self> {
        Self::with_options(event_loop, clock, ServerOptions::default())
    }

    pub fn with_options(
        event_loop: &Rc<EventLoop>,
        clock: &TestClock,
        options: ServerOptions,
    ) -> Rc<Self> {
        let server = Rc::new(Self {
            options: RefCell::new(options),
            nodes: RefCell::new(BTreeMap::new()),
            etag_counter: Cell::new(0),
            file_id_counter: Cell::new(0),
            clock: clock.clone(),
            log: RefCell::new(Vec::new()),
            hooks: RefCell::new(Vec::new()),
            in_flight: RefCell::new(HashMap::new()),
            peak: RefCell::new(HashMap::new()),
            event_loop: event_loop.clone(),
            latency: RefCell::new(HashMap::new()),
            largest_payload: Cell::new(0),
            drop_streamed: RefCell::new(None),
        });
        let root = server.new_dir();
        server.nodes.borrow_mut().insert(String::new(), root);
        server
    }

    fn next_etag(&self) -> String {
        self.etag_counter.set(self.etag_counter.get() + 1);
        format!("e{:06x}", self.etag_counter.get())
    }

    fn next_file_id(&self) -> String {
        self.file_id_counter.set(self.file_id_counter.get() + 1);
        format!("{:08}ocfake", self.file_id_counter.get())
    }

    fn new_dir(&self) -> Node {
        Node {
            is_dir: true,
            data: Vec::new(),
            mtime: self.clock.now_ms(),
            etag: self.next_etag(),
            file_id: self.next_file_id(),
        }
    }

    pub fn mkdir(&self, rel: &str) {
        let mut current = String::new();
        for segment in rel.split('/').filter(|s| !s.is_empty()) {
            if !current.is_empty() {
                current.push('/');
            }
            current.push_str(segment);
            if !self.nodes.borrow().contains_key(&current) {
                let dir = self.new_dir();
                self.nodes.borrow_mut().insert(current.clone(), dir);
            }
        }
    }

    /// A file written directly on the server (as another client would), parents included.
    pub fn put_file(&self, rel: &str, content: &[u8]) {
        self.mkdir(parent_of(rel));
        let id = match self.nodes.borrow().get(rel) {
            Some(n) if !n.is_dir => n.file_id.clone(),
            _ => self.next_file_id(),
        };
        let etag = self.next_etag();
        self.nodes.borrow_mut().insert(
            rel.to_owned(),
            Node {
                is_dir: false,
                data: content.to_vec(),
                mtime: self.clock.now_ms(),
                etag,
                file_id: id,
            },
        );
    }

    pub fn put_text(&self, rel: &str, text: &str) {
        self.put_file(rel, text.as_bytes());
    }

    pub fn remove(&self, rel: &str) {
        let prefix = format!("{rel}/");
        self.nodes
            .borrow_mut()
            .retain(|k, _| k != rel && !k.starts_with(&prefix));
    }

    fn move_nodes(&self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let moved: Vec<(String, Node)> = {
            let mut nodes = self.nodes.borrow_mut();
            let keys: Vec<String> = nodes
                .keys()
                .filter(|k| *k == from || k.starts_with(&prefix))
                .cloned()
                .collect();
            keys.into_iter()
                .map(|k| {
                    let n = nodes.remove(&k).expect("node");
                    (format!("{to}{}", &k[from.len()..]), n)
                })
                .collect()
        };
        let keep = self.options.borrow().move_keeps_etags;
        for (key, mut node) in moved {
            if !keep {
                node.etag = self.next_etag();
            }
            self.nodes.borrow_mut().insert(key, node);
        }
    }

    /// A move made directly on the server.
    pub fn move_node(&self, from: &str, to: &str) -> bool {
        if !self.nodes.borrow().contains_key(from) || self.nodes.borrow().contains_key(to) {
            return false;
        }
        self.mkdir(parent_of(to));
        self.move_nodes(from, to);
        true
    }

    pub fn text(&self, rel: &str) -> Option<String> {
        self.nodes
            .borrow()
            .get(rel)
            .filter(|n| !n.is_dir)
            .map(|n| String::from_utf8_lossy(&n.data).into_owned())
    }

    pub fn bytes(&self, rel: &str) -> Option<Vec<u8>> {
        self.nodes
            .borrow()
            .get(rel)
            .filter(|n| !n.is_dir)
            .map(|n| n.data.clone())
    }

    pub fn etag(&self, rel: &str) -> String {
        self.nodes
            .borrow()
            .get(rel)
            .map_or_else(String::new, |n| n.etag.clone())
    }

    pub fn file_id(&self, rel: &str) -> String {
        self.nodes
            .borrow()
            .get(rel)
            .map_or_else(String::new, |n| n.file_id.clone())
    }

    pub fn is_dir(&self, rel: &str) -> bool {
        self.nodes.borrow().get(rel).is_some_and(|n| n.is_dir)
    }

    /// A new ETag without a content change.
    pub fn touch_etag(&self, rel: &str) {
        let etag = self.next_etag();
        if let Some(n) = self.nodes.borrow_mut().get_mut(rel) {
            n.etag = etag;
        }
    }

    pub fn set_etag(&self, rel: &str, etag: &str) {
        if let Some(n) = self.nodes.borrow_mut().get_mut(rel) {
            n.etag = etag.to_owned();
        }
    }

    /// Files below `folder`: path relative to it -> text.
    pub fn files(&self, folder: &str) -> BTreeMap<String, String> {
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        self.nodes
            .borrow()
            .iter()
            .filter(|(k, n)| !n.is_dir && k.starts_with(&prefix))
            .map(|(k, n)| {
                (
                    k[prefix.len()..].to_owned(),
                    String::from_utf8_lossy(&n.data).into_owned(),
                )
            })
            .collect()
    }

    pub fn requests(&self, method: &str) -> Vec<Logged> {
        self.log
            .borrow()
            .iter()
            .filter(|l| method.is_empty() || l.method == method)
            .cloned()
            .collect()
    }

    pub fn clear_log(&self) {
        self.log.borrow_mut().clear();
    }

    pub fn peak_in_flight(&self, method: &str) -> i32 {
        self.peak.borrow().get(method).copied().unwrap_or(0)
    }

    pub fn add_hook(&self, hook: Hook) {
        self.hooks.borrow_mut().push(hook);
    }

    /// Streamed GETs of paths ending in `suffix` break off after `after` bytes (`None`: never).
    pub fn drop_streamed_gets(&self, rule: Option<(&str, usize)>) {
        *self.drop_streamed.borrow_mut() = rule.map(|(s, n)| (s.to_owned(), n));
    }

    fn payload(&self, bytes: usize) {
        self.largest_payload
            .set(self.largest_payload.get().max(bytes));
    }

    pub fn clear_hooks(&self) {
        self.hooks.borrow_mut().clear();
    }

    /// Log a request and ask the hooks.
    fn request(&self, method: &str, path: &str) -> Option<WebDavError> {
        self.log.borrow_mut().push(Logged {
            method: method.to_owned(),
            path: path.to_owned(),
            if_match: String::new(),
            if_none_match: false,
        });
        let hooks = self.hooks.borrow();
        hooks.iter().find_map(|h| h(method, path))
    }

    fn entry(&self, base: &str, path: &str, node: &Node) -> RemoteEntry {
        let o = self.options.borrow();
        let rel = if base.is_empty() {
            path.to_owned()
        } else {
            path[base.len() + 1..].to_owned()
        };
        RemoteEntry {
            path: rel,
            is_dir: node.is_dir,
            etag: if o.no_etags {
                String::new()
            } else {
                node.etag.clone()
            },
            mtime: node.mtime / 1000 * 1000,
            size: if node.is_dir {
                0
            } else {
                node.data.len() as i64
            },
            file_id: if o.file_ids {
                node.file_id.clone()
            } else {
                String::new()
            },
        }
    }
}

/// HTTP status as a WebDAV error.
pub fn status_error(method: &str, status: i32) -> WebDavError {
    WebDavError::from_status(status, format!("{method} failed: HTTP {status}"), "")
}

// ---------------------------------------------------------------------------------------------
// The client

/// The WebDAV client over the in-memory server, for the folder `base` of the user root.
pub struct MemRemote {
    pub server: Rc<MemServer>,
    pub base: String,
    pub identity: String,
    pub in_flight: Rc<Cell<i32>>,
    pub log_tag: RefCell<String>,
    /// The requests open now: "METHOD path", oldest first.
    pub open: Rc<RefCell<Vec<String>>>,
    pub exchanges: RefCell<Option<Rc<dyn Fn(&HttpExchange)>>>,
}

impl MemRemote {
    pub fn new(server: &Rc<MemServer>, base: &str) -> Rc<Self> {
        Rc::new(Self {
            server: server.clone(),
            base: base.to_owned(),
            identity: format!("jan@https://chmura.example.pl/remote.php/dav/files/jan/{base}"),
            in_flight: Rc::new(Cell::new(0)),
            log_tag: RefCell::new(String::new()),
            open: Rc::new(RefCell::new(Vec::new())),
            exchanges: RefCell::new(None),
        })
    }

    fn abs(&self, path: &str) -> String {
        match (self.base.is_empty(), path.is_empty()) {
            (true, _) => path.to_owned(),
            (false, true) => self.base.clone(),
            (false, false) => format!("{}/{path}", self.base),
        }
    }

    /// Answer from the event loop (after the method's latency), reporting the exchange.
    fn answer<T: HasError + 'static>(&self, method: &str, done: Callback<T>, value: T) {
        let status = value.error().map_or(200, |e| e.status);
        let last = self.server.log.borrow().last().cloned();
        let path = last.map_or_else(String::new, |l| {
            if self.base.is_empty() {
                l.path
            } else {
                l.path
                    .strip_prefix(&self.base)
                    .map_or(l.path.clone(), |p| p.trim_start_matches('/').to_owned())
            }
        });
        let exchange = HttpExchange {
            method: method.to_owned(),
            path: path.clone(),
            status,
            bytes_received: 100,
            bytes_sent: 10,
            elapsed_ms: 1,
            ..HttpExchange::default()
        };
        self.answer_with(method, done, value, exchange);
    }

    fn answer_with<T: 'static>(
        &self,
        method: &str,
        done: Callback<T>,
        value: T,
        exchange: HttpExchange,
    ) {
        let label = format!("{method} {}", exchange.path);
        self.open.borrow_mut().push(label.clone());
        let open = self.open.clone();
        let sink = self.exchanges.borrow().clone();
        let done: Callback<T> = Box::new(move |v| {
            let at = open.borrow().iter().position(|x| *x == label);
            if let Some(i) = at {
                open.borrow_mut().remove(i);
            }
            if let Some(sink) = sink {
                sink(&exchange);
            }
            done(v);
        });
        let turns = self
            .server
            .latency
            .borrow()
            .get(method)
            .copied()
            .unwrap_or(0);
        let count = self
            .server
            .in_flight
            .borrow()
            .get(method)
            .copied()
            .unwrap_or(0)
            + 1;
        self.server
            .in_flight
            .borrow_mut()
            .insert(method.to_owned(), count);
        let peak = self.server.peak.borrow().get(method).copied().unwrap_or(0);
        if count > peak {
            self.server
                .peak
                .borrow_mut()
                .insert(method.to_owned(), count);
        }
        self.in_flight.set(self.in_flight.get() + 1);
        let server = self.server.clone();
        let flight = self.in_flight.clone();
        let m = method.to_owned();
        let finish: Task = Box::new(move || {
            let c = server.in_flight.borrow().get(&m).copied().unwrap_or(1) - 1;
            server.in_flight.borrow_mut().insert(m, c);
            flight.set(flight.get() - 1);
            done(value);
        });
        delay(&self.server.event_loop, turns, finish);
    }

    fn mkdirs_now(&self, rel_abs: &str) -> Result<(), WebDavError> {
        let mut current = String::new();
        for segment in rel_abs.split('/').filter(|s| !s.is_empty()) {
            if !current.is_empty() {
                current.push('/');
            }
            current.push_str(segment);
            let is = self.server.nodes.borrow().get(&current).map(|n| n.is_dir);
            match is {
                Some(true) => {}
                Some(false) => return Err(status_error("MKCOL", 409)),
                None => {
                    if let Some(e) = self.server.request("MKCOL", &current) {
                        return Err(e);
                    }
                    let dir = self.server.new_dir();
                    self.server.nodes.borrow_mut().insert(current.clone(), dir);
                }
            }
        }
        Ok(())
    }

    fn put_now(&self, path: &str, data: Vec<u8>, options: &PutOptions) -> PutResult {
        let abs = self.abs(path);
        if let Err(error) = self.mkdirs_now(parent_of(&abs)) {
            return PutResult {
                etag: String::new(),
                error,
            };
        }
        let hooked = self.server.request("PUT", &abs);
        if let Some(last) = self.server.log.borrow_mut().last_mut() {
            last.if_match = options.if_match.clone();
            last.if_none_match = options.if_none_match;
        }
        if let Some(error) = hooked {
            return PutResult {
                etag: String::new(),
                error,
            };
        }
        let existing = self.server.nodes.borrow().get(&abs).cloned();
        if existing.as_ref().is_some_and(|n| n.is_dir) {
            return PutResult {
                etag: String::new(),
                error: status_error("PUT", 405),
            };
        }
        if !options.if_match.is_empty()
            && existing.as_ref().is_none_or(|n| n.etag != options.if_match)
        {
            return PutResult {
                etag: String::new(),
                error: status_error("PUT", 412),
            };
        }
        if options.if_none_match && existing.is_some() {
            return PutResult {
                etag: String::new(),
                error: status_error("PUT", 412),
            };
        }
        let etag = self.server.next_etag();
        let id = existing.map_or_else(|| self.server.next_file_id(), |n| n.file_id);
        self.server.nodes.borrow_mut().insert(
            abs,
            Node {
                is_dir: false,
                data,
                mtime: self.server.clock.now_ms(),
                etag: etag.clone(),
                file_id: id,
            },
        );
        let o = self.server.options.borrow();
        PutResult {
            etag: if o.put_etag && !o.no_etags {
                etag
            } else {
                String::new()
            },
            error: WebDavError::default(),
        }
    }
}

/// The error a result carries (for the exchange's status).
pub trait HasError {
    fn error(&self) -> Option<&WebDavError>;
}
impl HasError for ListResult {
    fn error(&self) -> Option<&WebDavError> {
        self.error.is_error().then_some(&self.error)
    }
}
impl HasError for StatResult {
    fn error(&self) -> Option<&WebDavError> {
        self.error.is_error().then_some(&self.error)
    }
}
impl HasError for GetResult {
    fn error(&self) -> Option<&WebDavError> {
        self.error.is_error().then_some(&self.error)
    }
}
impl HasError for PutResult {
    fn error(&self) -> Option<&WebDavError> {
        self.error.is_error().then_some(&self.error)
    }
}
impl HasError for WebDavError {
    fn error(&self) -> Option<&WebDavError> {
        self.is_error().then_some(self)
    }
}

/// One run of `engine` to completion on `event_loop`.
pub fn run_sync(
    engine: &SyncEngine,
    event_loop: &EventLoop,
    options: SyncRunOptions,
) -> SyncReport {
    let result: Rc<RefCell<Option<SyncReport>>> = Rc::new(RefCell::new(None));
    let r = result.clone();
    engine.sync(
        options,
        Some(Box::new(move |report| {
            *r.borrow_mut() = Some(report.clone())
        })),
    );
    assert!(
        event_loop.run_until(|| result.borrow().is_some()),
        "the sync did not finish"
    );
    result.borrow_mut().take().expect("report")
}

/// An engine over the given vault, client and store, on the server's loop and clock.
pub fn engine_over(
    server: &MemServer,
    vault: &Rc<RefCell<Vault>>,
    remote: &Rc<dyn Remote>,
    store: &Rc<RefCell<LocalStore>>,
    device: &str,
) -> SyncEngine {
    let (c1, c2) = (server.clock.clone(), server.clock.clone());
    SyncEngine::new(
        vault,
        remote,
        store,
        device,
        server.event_loop.post(),
        Rc::new(move || c1.now()),
        Rc::new(move || c2.now_ms()),
    )
}

/// A vault over a file system of its own holding `files`.
pub fn vault_with(clock: &TestClock, files: &[(&str, &[u8])]) -> (MemFs, Rc<RefCell<Vault>>) {
    let fs = MemFs::new();
    fs.mkdir_p(ROOT);
    for (path, bytes) in files {
        fs.write_file(&format!("{ROOT}/{path}"), bytes, Some(clock.now_ms()));
    }
    let mut vault = Vault::new(ROOT, "", Arc::new(fs.clone()), Arc::new(clock.clone()));
    vault.open().expect("open");
    (fs, Rc::new(RefCell::new(vault)))
}

fn delay(event_loop: &Rc<EventLoop>, turns: u32, task: Task) {
    if turns == 0 {
        event_loop.push(task);
        return;
    }
    let el = event_loop.clone();
    event_loop.push(Box::new(move || delay(&el, turns - 1, task)));
}

impl Remote for MemRemote {
    fn identity(&self) -> String {
        self.identity.clone()
    }

    fn set_log_tag(&self, tag: &str) {
        *self.log_tag.borrow_mut() = tag.to_owned();
    }

    fn in_flight(&self, max: usize) -> Vec<String> {
        self.open.borrow().iter().take(max).cloned().collect()
    }

    fn requests_in_flight(&self) -> i32 {
        self.in_flight.get()
    }

    fn list(&self, options: ListOptions, done: Callback<ListResult>) {
        let base = self.base.clone();
        if options.cancelled.as_ref().is_some_and(|c| c()) {
            self.answer(
                "PROPFIND",
                done,
                ListResult {
                    entries: Vec::new(),
                    error: WebDavError::make(WebDavErrorCode::Cancelled, "cancelled", ""),
                },
            );
            return;
        }
        if let Some(error) = self.server.request("PROPFIND", &base) {
            self.answer(
                "PROPFIND",
                done,
                ListResult {
                    entries: Vec::new(),
                    error,
                },
            );
            return;
        }
        if !self.server.is_dir(&base) {
            self.answer(
                "PROPFIND",
                done,
                ListResult {
                    entries: Vec::new(),
                    error: status_error("PROPFIND", 404),
                },
            );
            return;
        }
        let prefix = if base.is_empty() {
            String::new()
        } else {
            format!("{base}/")
        };
        let mut entries = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        let mut folders = 1;
        for (path, node) in self.server.nodes.borrow().iter() {
            if path.is_empty() || !path.starts_with(&prefix) {
                continue;
            }
            let entry = self.server.entry(&base, path, node);
            if skipped
                .iter()
                .any(|s| entry.path.starts_with(&format!("{s}/")))
            {
                continue;
            }
            if node.is_dir {
                folders += 1;
                if options
                    .skip_dir
                    .as_ref()
                    .is_some_and(|skip| skip(&entry.path))
                {
                    skipped.push(entry.path.clone());
                }
            }
            entries.push(entry);
        }
        entries.sort_by(|a, b| brulion_util::strings::utf16_cmp(&a.path, &b.path));
        if let Some(p) = &options.on_progress {
            p(folders, folders, entries.len() as i32);
        }
        self.answer(
            "PROPFIND",
            done,
            ListResult {
                entries,
                error: WebDavError::default(),
            },
        );
    }

    fn stat(&self, path: &str, done: Callback<StatResult>) {
        let abs = self.abs(path);
        if let Some(error) = self.server.request("PROPFIND", &abs) {
            self.answer("PROPFIND", done, StatResult { entry: None, error });
            return;
        }
        let entry = self
            .server
            .nodes
            .borrow()
            .get(&abs)
            .map(|n| self.server.entry(&self.base, &abs, n));
        self.answer(
            "PROPFIND",
            done,
            StatResult {
                entry,
                error: WebDavError::default(),
            },
        );
    }

    fn get(&self, path: &str, mut options: GetOptions, done: Callback<GetResult>) {
        let abs = self.abs(path);
        if let Some(error) = self.server.request("GET", &abs) {
            self.answer(
                "GET",
                done,
                GetResult {
                    data: Vec::new(),
                    etag: String::new(),
                    error,
                },
            );
            return;
        }
        let node = self.server.nodes.borrow().get(&abs).cloned();
        let result = match node {
            None => GetResult {
                error: status_error("GET", 404),
                ..GetResult::default()
            },
            Some(n) if n.is_dir => GetResult {
                error: status_error("GET", 405),
                ..GetResult::default()
            },
            Some(n) => {
                let etag = if self.server.options.borrow().no_etags {
                    String::new()
                } else {
                    n.etag
                };
                match options.sink.as_mut() {
                    Some(sink) => {
                        let mut ok = true;
                        let drop = self
                            .server
                            .drop_streamed
                            .borrow()
                            .clone()
                            .filter(|(suffix, _)| abs.ends_with(suffix.as_str()));
                        let mut sent = 0;
                        let mut dropped = false;
                        for piece in n.data.chunks(64 * 1024) {
                            if let Some((_, after)) = &drop
                                && sent + piece.len() > *after
                            {
                                dropped = true;
                                break;
                            }
                            self.server.payload(piece.len());
                            sent += piece.len();
                            if !sink(piece) {
                                ok = false;
                                break;
                            }
                        }
                        GetResult {
                            data: Vec::new(),
                            etag,
                            error: if dropped {
                                WebDavError::make(
                                    WebDavErrorCode::Network,
                                    "Connection closed",
                                    "",
                                )
                            } else if ok {
                                WebDavError::default()
                            } else {
                                WebDavError::make(
                                    WebDavErrorCode::Cancelled,
                                    "GET stopped by the sink",
                                    "",
                                )
                            },
                        }
                    }
                    None => GetResult {
                        data: {
                            self.server.payload(n.data.len());
                            n.data
                        },
                        etag,
                        error: WebDavError::default(),
                    },
                }
            }
        };
        self.answer("GET", done, result);
    }

    fn put(&self, path: &str, data: Vec<u8>, options: PutOptions, done: Callback<PutResult>) {
        self.server.payload(data.len());
        let result = self.put_now(path, data, &options);
        self.answer("PUT", done, result);
    }

    fn put_from(
        &self,
        path: &str,
        size: i64,
        source: UploadSource,
        options: PutOptions,
        done: Callback<PutResult>,
    ) {
        let result = match source() {
            Err(error) => PutResult {
                etag: String::new(),
                error: WebDavError::make(WebDavErrorCode::Cancelled, error, ""),
            },
            Ok(mut reader) => {
                let mut data = Vec::new();
                let mut piece = vec![0u8; 64 * 1024];
                let read = loop {
                    match reader.read(&mut piece) {
                        Ok(0) => break Ok(data.len()),
                        Ok(n) => {
                            self.server.payload(n);
                            data.extend_from_slice(&piece[..n]);
                        }
                        Err(e) => break Err(e),
                    }
                };
                match read {
                    Ok(_) if data.len() as i64 == size => self.put_now(path, data, &options),
                    Ok(_) => PutResult {
                        etag: String::new(),
                        error: WebDavError::make(
                            WebDavErrorCode::Cancelled,
                            "the file changed size",
                            "",
                        ),
                    },
                    Err(e) => PutResult {
                        etag: String::new(),
                        error: WebDavError::make(WebDavErrorCode::Cancelled, e.to_string(), ""),
                    },
                }
            }
        };
        self.answer("PUT", done, result);
    }

    fn remove(&self, path: &str, options: RemoveOptions, done: Callback<WebDavError>) {
        let abs = self.abs(path);
        if let Some(error) = self.server.request("DELETE", &abs) {
            self.answer("DELETE", done, error);
            return;
        }
        let node = self.server.nodes.borrow().get(&abs).cloned();
        let error = match node {
            None => WebDavError::default(),
            Some(n) if !options.if_match.is_empty() && n.etag != options.if_match => {
                status_error("DELETE", 412)
            }
            Some(_) => {
                self.server.remove(&abs);
                WebDavError::default()
            }
        };
        self.answer("DELETE", done, error);
    }

    fn move_path(&self, from: &str, to: &str, options: MoveOptions, done: Callback<WebDavError>) {
        let (abs_from, abs_to) = (self.abs(from), self.abs(to));
        if let Err(error) = self.mkdirs_now(parent_of(&abs_to)) {
            self.answer("MOVE", done, error);
            return;
        }
        if let Some(error) = self.server.request("MOVE", &abs_from) {
            self.answer("MOVE", done, error);
            return;
        }
        let error = if !self.server.options.borrow().supports_move {
            status_error("MOVE", 405)
        } else if !self.server.nodes.borrow().contains_key(&abs_from) {
            status_error("MOVE", 404)
        } else if abs_to == abs_from || abs_to.starts_with(&format!("{abs_from}/")) {
            status_error("MOVE", 403)
        } else {
            let exists = self.server.nodes.borrow().contains_key(&abs_to);
            if exists && !options.overwrite {
                status_error("MOVE", 412)
            } else {
                if exists {
                    self.server.remove(&abs_to);
                }
                self.server.move_nodes(&abs_from, &abs_to);
                WebDavError::default()
            }
        };
        self.answer("MOVE", done, error);
    }

    fn list_folder(&self, path: &str, done: Callback<ListResult>) {
        let abs = self.abs(path);
        if let Some(error) = self.server.request("PROPFIND", &abs) {
            self.answer(
                "PROPFIND",
                done,
                ListResult {
                    entries: Vec::new(),
                    error,
                },
            );
            return;
        }
        if !self.server.is_dir(&abs) {
            self.answer(
                "PROPFIND",
                done,
                ListResult {
                    entries: Vec::new(),
                    error: status_error("PROPFIND", 404),
                },
            );
            return;
        }
        let prefix = format!("{abs}/");
        let entries: Vec<RemoteEntry> = self
            .server
            .nodes
            .borrow()
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix) && !k[prefix.len()..].contains('/'))
            .map(|(k, n)| self.server.entry(&self.base, k, n))
            .collect();
        self.answer(
            "PROPFIND",
            done,
            ListResult {
                entries,
                error: WebDavError::default(),
            },
        );
    }

    fn mkdirs(&self, path: &str, done: Callback<WebDavError>) {
        let abs = self.abs(path);
        let error = self.mkdirs_now(&abs).err().unwrap_or_default();
        self.answer("MKCOL", done, error);
    }

    fn ensure_base(&self, done: Callback<WebDavError>) {
        let base = self.base.clone();
        let error = self.mkdirs_now(&base).err().unwrap_or_default();
        self.answer("MKCOL", done, error);
    }
}

// ---------------------------------------------------------------------------------------------
// Devices

pub const FOLDER: &str = "Notatki";
pub const ROOT: &str = "/vault";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub up: i32,
    pub down: i32,
    pub del_l: i32,
    pub del_r: i32,
    pub merged: i32,
    pub conflicts: i32,
    pub errors: i32,
}

pub fn counts(r: &SyncReport) -> Counts {
    Counts {
        up: r.uploaded,
        down: r.downloaded,
        del_l: r.deleted_local,
        del_r: r.deleted_remote,
        merged: r.merged,
        conflicts: r.conflicts.len() as i32,
        errors: r.errors.len() as i32,
    }
}

pub fn c(
    up: i32,
    down: i32,
    del_l: i32,
    del_r: i32,
    merged: i32,
    conflicts: i32,
    errors: i32,
) -> Counts {
    Counts {
        up,
        down,
        del_l,
        del_r,
        merged,
        conflicts,
        errors,
    }
}

/// One device: a vault over its own `MemFs`, its store, client and engine.
pub struct Device {
    pub name: String,
    pub fs: MemFs,
    pub clock: TestClock,
    pub vault: Rc<RefCell<Vault>>,
    pub store: Rc<RefCell<LocalStore>>,
    pub remote: Rc<MemRemote>,
    pub dyn_remote: Rc<dyn Remote>,
    pub engine: SyncEngine,
    pub event_loop: Rc<EventLoop>,
    /// The vault's changes, as `Vault::changed` reported them.
    pub changes: RefCell<Vec<brulion_vault::VaultChange>>,
}

impl Device {
    pub fn new(server: &Rc<MemServer>, name: &str, files: &[(&str, &[u8])]) -> Self {
        Self::with(server, name, files, FOLDER, true)
    }

    pub fn with(
        server: &Rc<MemServer>,
        name: &str,
        files: &[(&str, &[u8])],
        folder: &str,
        open: bool,
    ) -> Self {
        let fs = MemFs::new();
        let clock = server.clock.clone();
        fs.mkdir_p(ROOT);
        for (path, bytes) in files {
            fs.write_file(&format!("{ROOT}/{path}"), bytes, Some(clock.now_ms()));
        }
        let mut vault = Vault::new(ROOT, "", Arc::new(fs.clone()), Arc::new(clock.clone()));
        if open {
            vault.open().expect("open");
        }
        let vault = Rc::new(RefCell::new(vault));
        let store = Rc::new(RefCell::new(LocalStore::new(Arc::new(fs.clone()), "")));
        let remote = MemRemote::new(server, folder);
        let dyn_remote: Rc<dyn Remote> = remote.clone();
        let c1 = clock.clone();
        let c2 = clock.clone();
        let engine = SyncEngine::new(
            &vault,
            &dyn_remote,
            &store,
            name,
            server.event_loop.post(),
            Rc::new(move || c1.now()),
            Rc::new(move || c2.now_ms()),
        );
        *remote.exchanges.borrow_mut() = Some(engine.exchange_sink());
        Self {
            name: name.to_owned(),
            fs,
            clock,
            vault,
            store,
            remote,
            dyn_remote,
            engine,
            event_loop: server.event_loop.clone(),
            changes: RefCell::new(Vec::new()),
        }
    }

    /// Hand the vault's changes to the engine (`Vault::changed`).
    pub fn pump_vault_events(&self) {
        let events = self.vault.borrow_mut().take_events();
        for event in events {
            if let brulion_vault::VaultEvent::Changed { changes, .. } = event {
                self.engine.on_vault_changed(&changes);
                self.changes.borrow_mut().extend(changes);
            }
        }
    }

    /// One sync to completion.
    pub fn sync_with(&self, options: SyncRunOptions) -> SyncReport {
        self.pump_vault_events();
        let result: Rc<RefCell<Option<SyncReport>>> = Rc::new(RefCell::new(None));
        let r = result.clone();
        self.engine.sync(
            options,
            Some(Box::new(move |report| {
                *r.borrow_mut() = Some(report.clone())
            })),
        );
        let ok = self.event_loop.run_until(|| result.borrow().is_some());
        assert!(ok, "the sync did not finish");
        self.pump_vault_events();
        result.borrow_mut().take().expect("report")
    }

    pub fn sync(&self) -> SyncReport {
        self.sync_with(SyncRunOptions::default())
    }

    pub fn read(&self, path: &str) -> String {
        self.vault.borrow_mut().read_text(path).unwrap_or_default()
    }

    pub fn write(&self, path: &str, text: &str) -> bool {
        let ok = self
            .vault
            .borrow_mut()
            .write_text(path, text, brulion_vault::ChangeSource::User);
        self.pump_vault_events();
        ok
    }

    pub fn write_bytes(&self, path: &str, data: &[u8]) -> bool {
        let ok =
            self.vault
                .borrow_mut()
                .write_binary(path, data, brulion_vault::ChangeSource::User);
        self.pump_vault_events();
        ok
    }

    pub fn remove(&self, path: &str) -> bool {
        let ok = self
            .vault
            .borrow_mut()
            .remove(path, brulion_vault::ChangeSource::User);
        self.pump_vault_events();
        ok
    }

    pub fn rename(&self, from: &str, to: &str) -> bool {
        let ok = self
            .vault
            .borrow_mut()
            .rename(from, to, brulion_vault::ChangeSource::User);
        self.pump_vault_events();
        ok
    }

    /// Write a file behind the vault's back (another program).
    pub fn write_behind(&self, path: &str, bytes: &[u8]) {
        self.fs
            .write_file(&format!("{ROOT}/{path}"), bytes, Some(self.clock.now_ms()));
    }

    /// … with this modification time.
    pub fn write_behind_at(&self, path: &str, bytes: &[u8], mtime_ms: i64) {
        self.fs
            .write_file(&format!("{ROOT}/{path}"), bytes, Some(mtime_ms));
    }

    pub fn rescan(&self) {
        self.vault.borrow_mut().rescan();
        self.pump_vault_events();
    }

    /// Every file on disk outside the trash: path -> text.
    pub fn files(&self) -> BTreeMap<String, String> {
        self.fs
            .files_below(ROOT)
            .into_iter()
            .filter(|p| !p.starts_with(".trash/"))
            .map(|p| {
                let bytes = self.fs.file(&format!("{ROOT}/{p}")).unwrap_or_default();
                (p, String::from_utf8_lossy(&bytes).into_owned())
            })
            .collect()
    }

    pub fn trash(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .fs
            .files_below(ROOT)
            .into_iter()
            .filter(|p| p.starts_with(".trash/"))
            .collect();
        out.sort();
        out
    }
}

/// A file map literal.
pub fn bytes_of(files: &[(&str, &str)]) -> Vec<(String, Vec<u8>)> {
    files
        .iter()
        .map(|(p, t)| ((*p).to_owned(), t.as_bytes().to_vec()))
        .collect()
}

pub fn map(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(p, t)| ((*p).to_owned(), (*t).to_owned()))
        .collect()
}
