//! What the WebDAV client's tests share: a monotonic clock moved by hand, `await` of an
//! asynchronous operation on the test loop, and a client over the fake server (`Setup`).
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_sync::remote::{Callback, Remote};
use brulion_sync::request::NowMs;
use brulion_sync::webdavclient::WebDavClient;
use brulion_sync::{SyncEngine, SyncReport, SyncRunOptions};
use brulion_vault::fs::VaultClock;
use brulion_vault::{ChangeSource, LocalStore, MemFs, Vault, VaultEvent};

use super::engine::{EventLoop, FOLDER, ROOT, TestClock};
use super::fakeserver::{FakeOptions, FakeWebDavServer};

/// A monotonic clock (ms) moved by hand.
#[derive(Clone, Default)]
pub struct Mono(pub Rc<Cell<i64>>);

impl std::fmt::Debug for Mono {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mono({})", self.0.get())
    }
}

impl Mono {
    pub fn advance(&self, ms: i64) {
        self.0.set(self.0.get() + ms);
    }

    pub fn now_fn(&self) -> NowMs {
        let cell = Rc::clone(&self.0);
        Rc::new(move || cell.get())
    }
}

/// Runs an asynchronous operation on the loop until its callback ran, and returns its result.
pub fn await_<T: 'static>(event_loop: &EventLoop, start: impl FnOnce(Callback<T>)) -> T {
    let slot: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
    let put = Rc::clone(&slot);
    start(Box::new(move |result| {
        *put.borrow_mut() = Some(result);
    }));
    let ran = event_loop.run_until(|| slot.borrow().is_some());
    assert!(ran, "the operation never answered");
    let result = slot.borrow_mut().take();
    result.expect("the operation answered")
}

/// A client over `server` with `user` / `password` for the folder `folder` below the user root.
pub fn client_for(
    event_loop: &Rc<EventLoop>,
    server: &Rc<FakeWebDavServer>,
    mono: &Mono,
    folder: &str,
    user: &str,
    password: &str,
) -> WebDavClient {
    WebDavClient::new(
        &server.url(folder),
        user,
        password,
        Some(server.as_transport()),
        event_loop.post(),
        mono.now_fn(),
    )
}

/// A server with the folder "Notatki" and a client for it.
pub struct Setup {
    pub lp: Rc<EventLoop>,
    pub mono: Mono,
    pub server: Rc<FakeWebDavServer>,
    pub client: WebDavClient,
}

impl Setup {
    pub fn new() -> Self {
        Self::with(FakeOptions::default(), FOLDER)
    }

    pub fn with_options(options: FakeOptions) -> Self {
        Self::with(options, FOLDER)
    }

    pub fn with(options: FakeOptions, folder: &str) -> Self {
        let lp = EventLoop::new();
        let mono = Mono::default();
        let server = FakeWebDavServer::with_options(&lp, options);
        let client = client_for(
            &lp,
            &server,
            &mono,
            folder,
            &server.options.username.clone(),
            &server.options.password.clone(),
        );
        server.mkdir(folder);
        Self {
            lp,
            mono,
            server,
            client,
        }
    }

    /// Runs `start` on the loop and waits for its result.
    pub fn run<T: 'static>(&self, start: impl FnOnce(Callback<T>)) -> T {
        await_(&self.lp, start)
    }
}

impl Default for Setup {
    fn default() -> Self {
        Self::new()
    }
}

/// The test clock as a monotonic one (ms).
pub fn clock_now(clock: &TestClock) -> NowMs {
    let clock = clock.clone();
    Rc::new(move || clock.now_ms())
}

/// One device over any [`Remote`]: a vault over its own `MemFs`, its store and its engine, on a
/// loop and a clock of the test's.
pub struct DavDevice {
    pub fs: MemFs,
    pub clock: TestClock,
    pub vault: Rc<RefCell<Vault>>,
    pub store: Rc<RefCell<LocalStore>>,
    pub remote: Rc<dyn Remote>,
    pub engine: SyncEngine,
    pub lp: Rc<EventLoop>,
}

impl std::fmt::Debug for DavDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DavDevice")
    }
}

impl DavDevice {
    pub fn new(
        lp: &Rc<EventLoop>,
        clock: &TestClock,
        remote: Rc<dyn Remote>,
        name: &str,
        files: &[(&str, &[u8])],
    ) -> Self {
        let fs = MemFs::new();
        fs.mkdir_p(ROOT);
        for (path, bytes) in files {
            fs.write_file(&format!("{ROOT}/{path}"), bytes, Some(clock.now_ms()));
        }
        let mut vault = Vault::new(ROOT, "", Arc::new(fs.clone()), Arc::new(clock.clone()));
        vault.open().expect("open");
        let vault = Rc::new(RefCell::new(vault));
        let store = Rc::new(RefCell::new(LocalStore::new(Arc::new(fs.clone()), "")));
        let (c1, c2) = (clock.clone(), clock.clone());
        let engine = SyncEngine::new(
            &vault,
            &remote,
            &store,
            name,
            lp.post(),
            Rc::new(move || c1.now()),
            Rc::new(move || c2.now_ms()),
        );
        Self {
            fs,
            clock: clock.clone(),
            vault,
            store,
            remote,
            engine,
            lp: Rc::clone(lp),
        }
    }

    /// Hand the vault's changes to the engine (`Vault::changed`).
    pub fn pump_vault_events(&self) {
        let events = self.vault.borrow_mut().take_events();
        for event in events {
            if let VaultEvent::Changed { changes, .. } = event {
                self.engine.on_vault_changed(&changes);
            }
        }
    }

    /// One sync to completion.
    pub fn sync_with(&self, options: SyncRunOptions) -> SyncReport {
        self.pump_vault_events();
        let result: Rc<RefCell<Option<SyncReport>>> = Rc::new(RefCell::new(None));
        let r = Rc::clone(&result);
        self.engine.sync(
            options,
            Some(Box::new(move |report| {
                *r.borrow_mut() = Some(report.clone());
            })),
        );
        assert!(
            self.lp.run_until(|| result.borrow().is_some()),
            "the sync did not finish"
        );
        self.pump_vault_events();
        let report = result.borrow_mut().take();
        report.expect("report")
    }

    pub fn sync(&self) -> SyncReport {
        self.sync_with(SyncRunOptions::default())
    }

    pub fn read(&self, path: &str) -> String {
        self.vault.borrow_mut().read_text(path).unwrap_or_default()
    }

    pub fn read_binary(&self, path: &str) -> Vec<u8> {
        self.vault
            .borrow_mut()
            .read_binary(path)
            .unwrap_or_default()
    }

    pub fn write(&self, path: &str, text: &str) -> bool {
        let ok = self
            .vault
            .borrow_mut()
            .write_text(path, text, ChangeSource::User);
        self.pump_vault_events();
        ok
    }

    pub fn write_bytes(&self, path: &str, data: &[u8]) -> bool {
        let ok = self
            .vault
            .borrow_mut()
            .write_binary(path, data, ChangeSource::User);
        self.pump_vault_events();
        ok
    }

    pub fn remove(&self, path: &str) -> bool {
        let ok = self.vault.borrow_mut().remove(path, ChangeSource::User);
        self.pump_vault_events();
        ok
    }

    pub fn rename(&self, from: &str, to: &str) -> bool {
        let ok = self.vault.borrow_mut().rename(from, to, ChangeSource::User);
        self.pump_vault_events();
        ok
    }

    /// Write a file behind the vault's back (another program).
    pub fn write_behind(&self, path: &str, bytes: &[u8]) {
        self.fs
            .write_file(&format!("{ROOT}/{path}"), bytes, Some(self.clock.now_ms()));
    }

    pub fn rescan(&self) {
        self.vault.borrow_mut().rescan();
        self.pump_vault_events();
    }

    /// Every file on disk outside the trash: path → text.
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

    pub fn file_paths(&self) -> Vec<String> {
        self.files().into_keys().collect()
    }

    /// Every file in the trash.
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

/// A folder in the system's temporary files, removed with it.
pub struct TempDir(pub std::path::PathBuf);

impl std::fmt::Debug for TempDir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TempDir({})", self.0.display())
    }
}

impl TempDir {
    pub fn new(name: &str) -> Self {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "brulion-sync-{}-{}-{name}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        Self(dir)
    }

    pub fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }

    pub fn join(&self, rel: &str) -> String {
        format!("{}/{rel}", self.path())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A file written behind everyone's back, with this modification time (ms; 0: now).
pub fn write_file_behind(root: &str, rel: &str, bytes: &[u8], mtime_ms: i64) -> bool {
    let path = format!("{root}/{rel}");
    if let Some(parent) = std::path::Path::new(&path).parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    if std::fs::write(&path, bytes).is_err() {
        return false;
    }
    if mtime_ms > 0 {
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(mtime_ms as u64);
        let Ok(file) = std::fs::File::options().write(true).open(&path) else {
            return false;
        };
        return file.set_modified(time).is_ok();
    }
    true
}

/// Every file below `root` (relative, '/' between names), sorted.
pub fn files_below(root: &str) -> Vec<String> {
    fn walk(dir: &std::path::Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(&entry.path(), &rel, out);
            } else {
                out.push(rel);
            }
        }
    }
    let mut out = Vec::new();
    walk(std::path::Path::new(root), "", &mut out);
    out.sort();
    out
}

/// A device with a client of its own over `server` (the engine collects the client's exchanges).
pub fn dav_device(
    lp: &Rc<EventLoop>,
    clock: &TestClock,
    server: &Rc<FakeWebDavServer>,
    name: &str,
    files: &[(&str, &[u8])],
) -> (DavDevice, Rc<WebDavClient>) {
    let client = Rc::new(WebDavClient::new(
        &server.url(FOLDER),
        &server.options.username,
        &server.options.password,
        Some(server.as_transport()),
        lp.post(),
        clock_now(clock),
    ));
    let dev = DavDevice::new(lp, clock, client.clone() as Rc<dyn Remote>, name, files);
    client.on_exchange(dev.engine.exchange_sink());
    (dev, client)
}

/// A server, a clock and two devices ("laptop" = a, "telefon" = b), each with its own client.
pub struct DavPair {
    pub lp: Rc<EventLoop>,
    pub clock: TestClock,
    pub server: Rc<FakeWebDavServer>,
    pub a: DavDevice,
    pub client_a: Rc<WebDavClient>,
    pub b: DavDevice,
}

impl DavPair {
    pub fn new(a_files: &[(&str, &[u8])]) -> Self {
        Self::with(a_files, FakeOptions::default())
    }

    pub fn with(a_files: &[(&str, &[u8])], options: FakeOptions) -> Self {
        let lp = EventLoop::new();
        let clock = TestClock::default();
        let server = FakeWebDavServer::with_options(&lp, options);
        let (a, client_a) = dav_device(&lp, &clock, &server, "laptop", a_files);
        let (b, _client_b) = dav_device(&lp, &clock, &server, "telefon", &[]);
        Self {
            lp,
            clock,
            server,
            a,
            client_a,
            b,
        }
    }
}
