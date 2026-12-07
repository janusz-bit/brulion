//! Shared test doubles for `brulion-app-background` integration tests: an event loop, controllable
//! clock, controllable one-shot timer, in-memory WebDAV server over [`HttpTransport`], and a
//! temporary-directory guard for real-disk tests.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use brulion_app_background::{BackgroundTimer, TimerHandle};
use brulion_qurl::{ParsingMode, Url, from_percent_encoding};
use brulion_sync::davxml::{DavResource, write_multistatus};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::{Callback, Post, Task};
use brulion_sync::{basic_auth, normalize_etag, quote_etag};
use brulion_vault::VaultClock;
use jiff::tz::TimeZone;

/// 2026-10-14 10:00:00 UTC in milliseconds (matches `kNow` in `tst_background.cpp`).
pub const K_NOW_UTC_MS: i64 = 1_791_972_000_000;

/// 2026-11-20 10:00:00 UTC in milliseconds (matches `writesWithTheKey` in `tst_automation_run.cpp`).
pub const K_AUTOMATION_NOW_UTC_MS: i64 = 1_795_168_800_000;

// ---- Event loop ---------------------------------------------------------------------------------

#[derive(Default)]
pub struct EventLoop {
    queue: RefCell<VecDeque<Task>>,
}

impl EventLoop {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn post(self: &Rc<Self>) -> Post {
        let me = self.clone();
        Rc::new(move |task| me.queue.borrow_mut().push_back(task))
    }

    pub fn run_until(&self, done: impl Fn() -> bool) -> bool {
        for _ in 0..100_000 {
            if done() {
                return true;
            }
            let task = self.queue.borrow_mut().pop_front();
            match task {
                Some(task) => task(),
                None => return done(),
            }
        }
        done()
    }

    pub fn run_all(&self) {
        self.run_until(|| false);
    }
}

// ---- Clock --------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct FixedClock {
    ms: Arc<AtomicI64>,
    tz: TimeZone,
}

impl std::fmt::Debug for FixedClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FixedClock({})", self.now_ms())
    }
}

impl FixedClock {
    pub fn utc(ms: i64) -> Self {
        Self {
            ms: Arc::new(AtomicI64::new(ms)),
            tz: TimeZone::UTC,
        }
    }

    pub fn in_zone(ms: i64, tz: TimeZone) -> Self {
        Self {
            ms: Arc::new(AtomicI64::new(ms)),
            tz,
        }
    }

    pub fn advance(&self, ms: i64) {
        self.ms.fetch_add(ms, Ordering::SeqCst);
    }
}

impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.ms.load(Ordering::SeqCst)
    }

    fn time_zone(&self) -> TimeZone {
        self.tz.clone()
    }
}

// ---- Timer --------------------------------------------------------------------------------------

struct TimerEntry {
    delay_ms: i32,
    cancelled: Rc<Cell<bool>>,
    callback: Option<Box<dyn FnOnce()>>,
}

struct FakeTimerHandle {
    cancelled: Rc<Cell<bool>>,
}

impl TimerHandle for FakeTimerHandle {
    fn cancel(&self) {
        self.cancelled.set(true);
    }
}

#[derive(Default)]
pub struct FakeTimer {
    entries: RefCell<Vec<TimerEntry>>,
}

impl FakeTimer {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn active_count(&self) -> usize {
        self.entries
            .borrow()
            .iter()
            .filter(|e| !e.cancelled.get() && e.callback.is_some())
            .count()
    }

    pub fn recorded_delays(&self) -> Vec<i32> {
        self.entries.borrow().iter().map(|e| e.delay_ms).collect()
    }

    /// Fires the earliest still-active timer; returns `true` if one fired.
    pub fn fire_next(&self) -> bool {
        let cb = {
            let mut entries = self.entries.borrow_mut();
            let mut found = None;
            for entry in entries.iter_mut() {
                if !entry.cancelled.get()
                    && let Some(cb) = entry.callback.take()
                {
                    found = Some(cb);
                    break;
                }
            }
            found
        };
        if let Some(cb) = cb {
            cb();
            true
        } else {
            false
        }
    }
}

impl BackgroundTimer for FakeTimer {
    fn start_once(&self, ms: i32, on_fire: Box<dyn FnOnce()>) -> Box<dyn TimerHandle> {
        let cancelled = Rc::new(Cell::new(false));
        self.entries.borrow_mut().push(TimerEntry {
            delay_ms: ms,
            cancelled: cancelled.clone(),
            callback: Some(on_fire),
        });
        Box::new(FakeTimerHandle { cancelled })
    }
}

// ---- In-memory WebDAV server over HttpTransport -------------------------------------------------

#[derive(Debug, Clone, Default)]
struct DavNode {
    is_dir: bool,
    data: Vec<u8>,
    etag: String,
    mtime: i64,
}

#[derive(Debug, Clone)]
pub struct LoggedHttpRequest {
    pub method: String,
    pub path: String,
}

pub struct FakeWebDavServer {
    pub origin: String,
    pub root: String,
    pub folder: String,
    pub username: String,
    pub password: String,
    event_loop: Rc<EventLoop>,
    nodes: RefCell<BTreeMap<String, DavNode>>,
    etag_seq: Cell<u32>,
    requests: RefCell<Vec<LoggedHttpRequest>>,
    paused: Cell<bool>,
    pending: RefCell<Vec<Box<dyn FnOnce()>>>,
}

impl FakeWebDavServer {
    pub fn new(event_loop: Rc<EventLoop>) -> Rc<Self> {
        let server = Rc::new(Self {
            origin: "https://chmura.example.pl".to_owned(),
            root: "/remote.php/dav/files/jan".to_owned(),
            folder: "Notatki".to_owned(),
            username: "jan".to_owned(),
            password: "hasło-źdźbło".to_owned(),
            event_loop,
            nodes: RefCell::new(BTreeMap::new()),
            etag_seq: Cell::new(0),
            requests: RefCell::new(Vec::new()),
            paused: Cell::new(false),
            pending: RefCell::new(Vec::new()),
        });
        server.ensure_dir(&server.root);
        server.ensure_dir(&format!("{}/{}", server.root, server.folder));
        server
    }

    pub fn folder_url(&self) -> String {
        self.url(&self.folder)
    }

    pub fn url(&self, relative: &str) -> String {
        let full = if relative.is_empty() {
            self.root.clone()
        } else {
            format!("{}/{relative}", self.root)
        };
        format!("{}{}", self.origin, encode_href(&full))
    }

    pub fn put_text(&self, relative: &str, text: &str) {
        let full = format!("{}/{relative}", self.root);
        self.ensure_parents(&full);
        let etag = self.next_etag();
        self.nodes.borrow_mut().insert(
            full,
            DavNode {
                is_dir: false,
                data: text.as_bytes().to_vec(),
                etag,
                mtime: K_NOW_UTC_MS,
            },
        );
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.set(paused);
    }

    pub fn release_all(&self) {
        let tasks = std::mem::take(&mut *self.pending.borrow_mut());
        let post = self.event_loop.post();
        for task in tasks {
            post(task);
        }
    }

    pub fn requests(&self) -> Vec<LoggedHttpRequest> {
        self.requests.borrow().clone()
    }

    fn next_etag(&self) -> String {
        let n = self.etag_seq.get() + 1;
        self.etag_seq.set(n);
        format!("etag-{n}")
    }

    fn ensure_dir(&self, path: &str) {
        let mut cur = String::new();
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            cur.push('/');
            cur.push_str(seg);
            let etag = self.next_etag();
            self.nodes
                .borrow_mut()
                .entry(cur.clone())
                .or_insert(DavNode {
                    is_dir: true,
                    data: Vec::new(),
                    etag,
                    mtime: K_NOW_UTC_MS,
                });
        }
    }

    fn ensure_parents(&self, path: &str) {
        if let Some(slash) = path.rfind('/')
            && slash > 0
        {
            self.ensure_dir(&path[..slash]);
        }
    }

    fn handle(&self, req: &TransportRequest) -> TransportResponse {
        let path = decode_path(&req.url);
        self.requests.borrow_mut().push(LoggedHttpRequest {
            method: req.method.clone(),
            path: path.clone(),
        });

        let expected_auth = basic_auth(&self.username, &self.password);
        if req.header("authorization") != expected_auth {
            return TransportResponse::with_status(401, b"Unauthorized");
        }

        match req.method.as_str() {
            "PROPFIND" => self.handle_propfind(req, &path),
            "GET" => self.handle_get(&path),
            "PUT" => self.handle_put(req, &path),
            "MKCOL" => self.handle_mkcol(&path),
            "DELETE" => self.handle_delete(req, &path),
            _ => TransportResponse::with_status(405, b"Method Not Allowed"),
        }
    }

    fn handle_propfind(&self, req: &TransportRequest, path: &str) -> TransportResponse {
        let depth = req.header("depth");
        let depth = depth.trim();
        if depth != "0" && depth != "1" {
            return TransportResponse::with_status(403, b"Depth not allowed");
        }
        let nodes = self.nodes.borrow();
        let Some(node) = nodes.get(path) else {
            return TransportResponse::with_status(404, b"Not Found");
        };
        let mut resources = vec![to_resource(path, node)];
        if depth == "1" && node.is_dir {
            let prefix = format!("{path}/");
            for (child_path, child) in nodes.iter() {
                if let Some(rest) = child_path.strip_prefix(&prefix)
                    && !rest.is_empty()
                    && !rest.contains('/')
                {
                    resources.push(to_resource(child_path, child));
                }
            }
        }
        TransportResponse::with_headers(
            207,
            &write_multistatus(&resources),
            &[("content-type", "application/xml; charset=utf-8")],
        )
    }

    fn handle_get(&self, path: &str) -> TransportResponse {
        let nodes = self.nodes.borrow();
        let Some(node) = nodes.get(path) else {
            return TransportResponse::with_status(404, b"Not Found");
        };
        if node.is_dir {
            return TransportResponse::with_status(405, b"Is a directory");
        }
        let etag = quote_etag(&node.etag);
        TransportResponse::with_headers(200, &node.data, &[("etag", &etag)])
    }

    fn handle_put(&self, req: &TransportRequest, path: &str) -> TransportResponse {
        let parent = parent_of(path);
        if !parent.is_empty() && !self.nodes.borrow().get(parent).is_some_and(|n| n.is_dir) {
            return TransportResponse::with_status(409, b"Parent missing");
        }
        let mut nodes = self.nodes.borrow_mut();
        let existed = nodes.contains_key(path);
        if req.has_header("if-match") {
            let wanted = normalize_etag(&req.header("if-match"));
            if nodes.get(path).is_none_or(|n| n.etag != wanted) {
                return TransportResponse::with_status(412, b"Precondition failed");
            }
        }
        if req.header("if-none-match").trim() == "*" && existed {
            return TransportResponse::with_status(412, b"Exists");
        }
        let etag = self.next_etag();
        let quoted = quote_etag(&etag);
        nodes.insert(
            path.to_owned(),
            DavNode {
                is_dir: false,
                data: req.body.clone(),
                etag,
                mtime: K_NOW_UTC_MS,
            },
        );
        TransportResponse::with_headers(if existed { 204 } else { 201 }, b"", &[("etag", &quoted)])
    }

    fn handle_mkcol(&self, path: &str) -> TransportResponse {
        let parent = parent_of(path);
        if !parent.is_empty() && !self.nodes.borrow().get(parent).is_some_and(|n| n.is_dir) {
            return TransportResponse::with_status(409, b"Parent missing");
        }
        let mut nodes = self.nodes.borrow_mut();
        if nodes.contains_key(path) {
            return TransportResponse::with_status(405, b"Exists");
        }
        let etag = self.next_etag();
        nodes.insert(
            path.to_owned(),
            DavNode {
                is_dir: true,
                data: Vec::new(),
                etag,
                mtime: K_NOW_UTC_MS,
            },
        );
        TransportResponse::with_status(201, b"")
    }

    fn handle_delete(&self, req: &TransportRequest, path: &str) -> TransportResponse {
        let mut nodes = self.nodes.borrow_mut();
        let Some(node) = nodes.get(path) else {
            return TransportResponse::with_status(404, b"Not Found");
        };
        if req.has_header("if-match") && node.etag != normalize_etag(&req.header("if-match")) {
            return TransportResponse::with_status(412, b"Precondition failed");
        }
        let prefix = format!("{path}/");
        nodes.retain(|k, _| k != path && !k.starts_with(&prefix));
        TransportResponse::with_status(204, b"")
    }
}

impl HttpTransport for FakeWebDavServer {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let response = self.handle(&request);
        let deliver: Box<dyn FnOnce()> = Box::new(move || done(response));
        if self.paused.get() {
            self.pending.borrow_mut().push(deliver);
        } else {
            self.event_loop.post()(deliver);
        }
    }
}

fn to_resource(path: &str, node: &DavNode) -> DavResource {
    let mut href = encode_href(path);
    if node.is_dir && !href.ends_with('/') {
        href.push('/');
    }
    DavResource {
        href,
        is_collection: node.is_dir,
        etag: node.etag.clone(),
        mtime: node.mtime,
        size: if node.is_dir {
            0
        } else {
            node.data.len() as i64
        },
        ..DavResource::default()
    }
}

fn encode_href(path: &str) -> String {
    path.split('/')
        .map(|part| {
            if part.is_empty() {
                String::new()
            } else {
                brulion_qt::to_percent_encoding(part.as_bytes(), b"", b"")
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn decode_path(url: &str) -> String {
    let url = Url::parse(url, ParsingMode::Tolerant);
    let encoded = url.path_fully_encoded();
    let mut path = encoded
        .split('/')
        .map(from_percent_encoding)
        .collect::<Vec<_>>()
        .join("/");
    while path.len() > 1 && path.ends_with('/') {
        path.pop();
    }
    if path.is_empty() {
        "/".to_owned()
    } else {
        path
    }
}

fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

// ---- Temporary directory for real-disk tests ----------------------------------------------------

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(prefix: &str) -> Self {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("brulion-bg-{prefix}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    pub fn path_str(&self) -> String {
        self.path.to_string_lossy().replace('\\', "/")
    }

    pub fn file_path(&self, rel: &str) -> String {
        format!("{}/{rel}", self.path_str())
    }

    pub fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.file_path(rel);
        let full = Path::new(&path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("mkdir");
        }
        std::fs::write(full, bytes).expect("write file");
    }

    pub fn read(&self, rel: &str) -> Vec<u8> {
        std::fs::read(self.file_path(rel)).unwrap_or_default()
    }

    pub fn exists(&self, rel: &str) -> bool {
        Path::new(&self.file_path(rel)).exists()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
