//! Shared test harness for `brulion-publish`: an in-memory notebook (`Notebook` over `VaultIndex`
//! and `VaultConfig`), a single-threaded `EventLoop` + `Net` (`Http`), a fixed `Clock`, RAII
//! temporary directories, and the in-memory servers (`FakeGitHub`, `FakeWebDavServer`,
//! `FakeNextcloud`).
#![allow(dead_code)]

pub mod fakegithub;
pub mod fakenextcloud;
pub mod fakeserver;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_host::testing::FixedClock;
use brulion_host::{Clock, Http, HttpCallback, HttpError, HttpRequest, HttpResult, RequestId};
use brulion_index::{VaultIndex, reads_text};
use brulion_markdown::VaultConfig as DialectConfig;
use brulion_publish::{
    ItemKind, PreparedSite, PublishItem, PublishReport, PublishScope, PublishTarget, ReportFn,
    SiteBuild, build_site, prepare_site,
};
use brulion_qt::from_utf8;
use brulion_sync::{Post, Task};
use brulion_vault::config::VaultConfig;
use jiff::civil::{DateTime, date};

type Responder = Box<dyn FnMut(&HttpRequest) -> Option<HttpResult>>;

/// An [`Http`] double answered by a function when [`EventLoop`] steps.
pub struct Net {
    pending: RefCell<VecDeque<(RequestId, HttpRequest, HttpCallback)>>,
    responder: RefCell<Responder>,
    next: Cell<u64>,
}

impl std::fmt::Debug for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Net").finish_non_exhaustive()
    }
}

impl Net {
    pub fn new(responder: impl FnMut(&HttpRequest) -> Option<HttpResult> + 'static) -> Rc<Net> {
        Rc::new(Net {
            pending: RefCell::new(VecDeque::new()),
            responder: RefCell::new(Box::new(responder)),
            next: Cell::new(1),
        })
    }

    pub fn run_one(&self) -> bool {
        let next = self.pending.borrow_mut().pop_front();
        let Some((_, request, done)) = next else {
            return false;
        };
        let answer = (self.responder.borrow_mut())(&request);
        if let Some(result) = answer {
            done(result);
        }
        true
    }
}

impl Http for Net {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = RequestId(self.next.get());
        self.next.set(id.0 + 1);
        self.pending.borrow_mut().push_back((id, request, done));
        id
    }

    fn cancel(&self, id: RequestId) {
        let found = {
            let mut pending = self.pending.borrow_mut();
            let at = pending.iter().position(|(queued, _, _)| *queued == id);
            at.and_then(|at| pending.remove(at))
        };
        if let Some((_, _, done)) = found {
            done(Err(HttpError::Cancelled));
        }
    }
}

/// The host's event loop: queued tasks run in order, then any attached `Net` answers one request.
#[derive(Default)]
pub struct EventLoop {
    tasks: RefCell<VecDeque<Task>>,
    nets: RefCell<Vec<Rc<Net>>>,
}

impl EventLoop {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn post(self: &Rc<Self>) -> Post {
        let me = self.clone();
        Rc::new(move |task| me.tasks.borrow_mut().push_back(task))
    }

    pub fn add_net(&self, net: &Rc<Net>) {
        self.nets.borrow_mut().push(net.clone());
    }

    fn step(&self) -> bool {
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

    pub fn run_until(&self, done: impl Fn() -> bool) -> bool {
        for _ in 0..2_000_000 {
            if done() {
                return true;
            }
            if !self.step() {
                return done();
            }
        }
        done()
    }

    pub fn run_all(&self) {
        self.run_until(|| false);
    }
}

/// A fixed clock standing at `year-month-day hour:minute:00`.
pub fn fixed_clock(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Arc<dyn Clock> {
    Arc::new(FixedClock::new(
        date(year, month, day).at(hour, minute, 0, 0),
        0,
    ))
}

pub fn default_now() -> DateTime {
    date(2026, 11, 20).at(18, 30, 0, 0)
}

/// A temporary folder removed when dropped.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-publish-{}-{seq}-{label}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create test tempdir");
        TempDir { path }
    }

    pub fn path(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    pub fn file_path(&self, rel: &str) -> String {
        format!("{}/{rel}", self.path())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// An in-memory notebook: files by vault path and the index over them (`publishtest::Notebook`).
pub struct Notebook {
    pub files: BTreeMap<String, Vec<u8>>,
    pub config: VaultConfig,
    pub index: VaultIndex,
}

impl Default for Notebook {
    fn default() -> Self {
        Self::new()
    }
}

impl Notebook {
    pub fn new() -> Self {
        Notebook {
            files: BTreeMap::new(),
            config: VaultConfig::default(),
            index: VaultIndex::new(DialectConfig::default()),
        }
    }

    pub fn write_bytes(&mut self, path: &str, data: &[u8]) {
        self.files.insert(path.to_owned(), data.to_vec());
        let text = if reads_text(path) {
            from_utf8(data)
        } else {
            String::new()
        };
        self.index.update(path, &text);
    }

    pub fn write(&mut self, path: &str, text: &str) {
        self.write_bytes(path, text.as_bytes());
    }

    pub fn remove(&mut self, path: &str) {
        self.files.remove(path);
        self.index.remove(path);
    }

    pub fn prepare(&self, target: &PublishTarget, now: DateTime) -> PreparedSite {
        let read = |path: &str| self.files.get(path).cloned();
        prepare_site(
            &self.index,
            &self.config,
            target,
            &read,
            "Zeszyt",
            Some(now),
        )
    }

    pub fn site_at(&self, target: &PublishTarget, now: DateTime) -> SiteBuild {
        build_site(&self.prepare(target, now).input)
    }

    pub fn site(&self, target: &PublishTarget) -> SiteBuild {
        self.site_at(target, default_now())
    }
}

/// A small blog: two published pages linking to each other and to a picture, a private page,
/// and a private note (`publishtest::writeBlog`).
pub fn write_blog(nb: &mut Notebook) {
    nb.write(
        "Blog/Pierwszy wpis.md",
        "---\ntags: blog\n---\n# Pierwszy wpis\n\nZażółć gęślą jaźń — zobacz \
         [[Drugi wpis]] i [[Szkic]].\n\n![[kot.png]]\n",
    );
    nb.write(
        "Blog/Drugi wpis.md",
        "Drugi tekst o łąkach, link do [[Pierwszy wpis]] i [[Notatki prywatne]].\n",
    );
    nb.write(
        "Blog/Szkic.md",
        "---\npublish: false\n---\nJeszcze nie gotowe.\n",
    );
    nb.write("Notatki prywatne.md", "Hasło do wifi: tajne.\n");
    nb.write_bytes("assets/kot.png", b"\x89PNG\r\n\x1a\nkot");
}

pub fn scope_of(items: &[(ItemKind, &str)]) -> PublishScope {
    let mut scope = PublishScope::default();
    for &(kind, value) in items {
        scope.add(PublishItem::new(kind, value));
    }
    scope
}

/// Run a publisher operation on `event_loop` until its report arrives.
pub fn run_publisher(event_loop: &EventLoop, start: impl FnOnce(ReportFn)) -> PublishReport {
    let out: Rc<RefCell<Option<PublishReport>>> = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&out);
    start(Box::new(move |report| {
        *slot.borrow_mut() = Some(report);
    }));
    let settled = event_loop.run_until(|| out.borrow().is_some());
    assert!(settled, "publisher operation never finished");
    out.borrow_mut().take().expect("a report")
}
