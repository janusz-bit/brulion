//! tst_sync_processes: two processes of one device syncing one notebook through the same store
//! file (Android: the app and its background check, docs/ANDROID.md "Sprawdzanie notatek w
//! tle"): a run holds the store's sync lock, a run while another process holds it is refused
//! (OtherProcess) and leaves everything as it was, and every run starts from the state the other
//! process's runs left in the store.
//!
//! The lock itself is the host's (`QLockFile` on "<store file>.sync-lock": it takes over the lock
//! of a process that died, which is its business, not the engine's): the tests lend the engine a
//! registry of held lock paths, and the two processes share one `MemFs` — the vault's folder and
//! the store file. The row of the dead owner's lock has no counterpart; the lock that cannot be
//! made at all (`LockAttempt::Unavailable`) is tested in its place.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use brulion_qtjson::Value;
use brulion_sync::*;
use brulion_vault::fs::VaultClock;
use brulion_vault::{LocalStore, MemFs, Vault};
use common::engine::{Counts, EventLoop, ROOT, TestClock, c, counts};
use common::fakeserver::FakeWebDavServer;
use common::webdav::DavDevice;

const STORE_FILE: &str = "/state/store.json";

/// The lock paths held, as `QLockFile`s of the processes would hold them.
type Registry = Rc<RefCell<BTreeSet<String>>>;

struct Guard {
    registry: Registry,
    path: String,
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.registry.borrow_mut().remove(&self.path);
    }
}

fn locker(registry: &Registry, calls: &Rc<Cell<i32>>) -> StoreLocker {
    let registry = Rc::clone(registry);
    let calls = Rc::clone(calls);
    Rc::new(move |path: &str| {
        calls.set(calls.get() + 1);
        if !registry.borrow_mut().insert(path.to_owned()) {
            return LockAttempt::Busy;
        }
        LockAttempt::Held(Box::new(Guard {
            registry: Rc::clone(&registry),
            path: path.to_owned(),
        }))
    })
}

/// One process's view of the notebook: its own Vault, LocalStore (on the shared file) and engine.
struct Process {
    dev: DavDevice,
    store: Rc<RefCell<LocalStore>>,
}

impl Process {
    /// `flush_now`: every change is written at once (re-reading the file) — the app's store waits
    /// the default delay instead, so between runs it keeps what it read.
    fn new(
        lp: &Rc<EventLoop>,
        clock: &TestClock,
        server: &Rc<FakeWebDavServer>,
        fs: &MemFs,
        locker: Option<StoreLocker>,
        device: &str,
        flush_now: bool,
    ) -> Self {
        let client = Rc::new(WebDavClient::new(
            &server.url(common::engine::FOLDER),
            &server.options.username,
            &server.options.password,
            Some(server.as_transport()),
            lp.post(),
            common::webdav::clock_now(clock),
        ));
        let mut vault = Vault::new(ROOT, "", Arc::new(fs.clone()), Arc::new(clock.clone()));
        vault.open().expect("open");
        let vault = Rc::new(RefCell::new(vault));
        let store = Rc::new(RefCell::new(LocalStore::new(
            Arc::new(fs.clone()),
            STORE_FILE,
        )));
        if flush_now {
            store.borrow_mut().set_flush_delay(0);
        }
        let remote: Rc<dyn Remote> = client.clone();
        let (c1, c2) = (clock.clone(), clock.clone());
        let engine = SyncEngine::new(
            &vault,
            &remote,
            &store,
            device,
            lp.post(),
            Rc::new(move || c1.now()),
            Rc::new(move || c2.now_ms()),
        );
        engine.set_store_locker(locker);
        client.on_exchange(engine.exchange_sink());
        // (The device only needs the engine's loop and the vault's pieces.)
        let dev = DavDevice {
            fs: fs.clone(),
            clock: clock.clone(),
            vault,
            store: Rc::clone(&store),
            remote,
            engine,
            lp: Rc::clone(lp),
        };
        Self { dev, store }
    }

    fn sync(&self) -> SyncReport {
        self.dev.sync()
    }
}

struct World {
    lp: Rc<EventLoop>,
    clock: TestClock,
    server: Rc<FakeWebDavServer>,
    fs: MemFs,
}

impl World {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let lp = EventLoop::new();
        let clock = TestClock::default();
        let server = FakeWebDavServer::new(&lp);
        let fs = MemFs::new();
        fs.mkdir_p(ROOT);
        fs.mkdir_p("/state");
        for (path, bytes) in files {
            fs.write_file(&format!("{ROOT}/{path}"), bytes, Some(clock.now_ms()));
        }
        Self {
            lp,
            clock,
            server,
            fs,
        }
    }

    fn process(&self, locker: Option<StoreLocker>, device: &str, flush_now: bool) -> Process {
        Process::new(
            &self.lp,
            &self.clock,
            &self.server,
            &self.fs,
            locker,
            device,
            flush_now,
        )
    }
}

#[test]
fn a_run_while_another_process_syncs_is_refused() {
    let w = World::new(&[(
        "Zakupy.md",
        "- [ ] Kupić żółty ser ⏰ 2026-10-14 18:00".as_bytes(),
    )]);
    let registry: Registry = Rc::default();
    let calls = Rc::new(Cell::new(0));
    let app = w.process(Some(locker(&registry, &calls)), "Telefon", true);

    // The other process (the background check) is in the middle of its run.
    let lock_path = format!("{STORE_FILE}.sync-lock");
    registry.borrow_mut().insert(lock_path.clone());
    let refused = app.sync();
    assert!(refused.sync_error.is(SyncErrorCode::OtherProcess));
    assert_eq!(refused.failure_code(), "other-process");
    assert_eq!(counts(&refused), Counts::default());
    assert!(w.server.requests("").is_empty());
    assert!(!app.store.borrow().contains(&state_key("Zakupy.md")));

    registry.borrow_mut().remove(&lock_path);
    let synced = app.sync();
    assert!(!synced.failed(), "{}", synced.failure_code());
    assert_eq!(synced.uploaded, 1);
    // The lock is gone with the run: the next process may take it.
    assert!(registry.borrow().is_empty());
    assert!(matches!(
        (locker(&registry, &calls))(&lock_path),
        LockAttempt::Held(_)
    ));
}

#[test]
fn a_run_starts_from_what_the_other_process_left_in_the_store() {
    let w = World::new(&[(
        "Łódź.md",
        "# Łódź\n- Spotkanie ⏰ 2026-10-15 09:00".as_bytes(),
    )]);
    let registry: Registry = Rc::default();
    let calls = Rc::new(Cell::new(0));
    // The app opened the notebook (and read the store) before the check ran.
    let app = w.process(Some(locker(&registry, &calls)), "Telefon", false);
    {
        let check = w.process(Some(locker(&registry, &calls)), "Telefon", true);
        let report = check.sync();
        assert!(!report.failed(), "{}", report.failure_code());
        assert_eq!(report.uploaded, 1);
        // Something else the other process kept in the store meanwhile.
        check
            .store
            .borrow_mut()
            .set("test/znacznik", Value::String("zażółć".into()));
        assert!(check.store.borrow_mut().flush());
    }
    // (Read before the check.)
    assert!(!app.store.borrow().contains(&state_key("Łódź.md")));

    // Another device edits the note; the app's run sees the check's state, not its stale copy: a
    // plain download, no merge of two "new" files.
    w.server.put_text(
        &format!("{}/Łódź.md", common::engine::FOLDER),
        "# Łódź\n- Spotkanie ⏰ 2026-10-15 10:30",
    );
    w.clock.advance(60_000);
    let report = app.sync();
    assert!(!report.failed(), "{}", report.failure_code());
    assert_eq!(counts(&report), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(
        app.dev.read("Łódź.md"),
        "# Łódź\n- Spotkanie ⏰ 2026-10-15 10:30"
    );
    assert_eq!(
        app.store.borrow().get("test/znacznik").to_qstring(),
        "zażółć"
    );
}

#[test]
fn a_lock_that_cannot_be_made_syncs_without_one() {
    // (The state folder cannot hold a lock file: the store cannot be saved there either, so
    // there is nobody to share it with.)
    let w = World::new(&[("Notatka.md", "Treść".as_bytes())]);
    let locker: StoreLocker = Rc::new(|_: &str| LockAttempt::Unavailable);
    let app = w.process(Some(locker), "Telefon", true);
    let report = app.sync();
    assert!(!report.failed(), "{}", report.failure_code());
    assert_eq!(report.uploaded, 1);
}

#[test]
fn a_store_in_memory_needs_no_lock() {
    let lp = EventLoop::new();
    let clock = TestClock::default();
    let server = FakeWebDavServer::new(&lp);
    let client = Rc::new(WebDavClient::new(
        &server.url(common::engine::FOLDER),
        &server.options.username,
        &server.options.password,
        Some(server.as_transport()),
        lp.post(),
        common::webdav::clock_now(&clock),
    ));
    let device = DavDevice::new(
        &lp,
        &clock,
        client.clone() as Rc<dyn Remote>,
        "Telefon",
        &[("Notatka.md", "Treść".as_bytes())],
    );
    let calls = Rc::new(Cell::new(0));
    device
        .engine
        .set_store_locker(Some(locker(&Registry::default(), &calls)));
    client.on_exchange(device.engine.exchange_sink());
    let report = device.sync();
    assert!(!report.failed(), "{}", report.failure_code());
    assert_eq!(report.uploaded, 1);
    assert_eq!(calls.get(), 0);
}
