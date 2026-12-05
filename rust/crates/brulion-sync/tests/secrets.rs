//! tst_sync_secrets as far as it tests the engine: the app password never reaches what a run
//! leaves behind — the reports' per-file errors, the sync history (its JSON file) and the
//! scheduler's status — even when the transport's errors carry it (a base URL typed with user
//! info, request headers in a message). The client's and the logger's part (the ring, the files,
//! the export, stderr) waits for the WebDAV client's port. The client registers the password as
//! a secret (`brulion_log::add_secret`); here the test does it in its place.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use brulion_qt::to_percent_encoding;
use brulion_sync::*;
use brulion_vault::{LocalStore, MemFs};
use common::engine::*;

const PASSWORD: &str = "Zażółć-Gęślą-Jaźń-42!";

/// Timers that never fire: the scheduler here only runs sync_now().
struct NoTimers(Cell<i32>);

impl SchedulerTimers for NoTimers {
    fn now(&self) -> i64 {
        1_791_972_000_000
    }
    fn start(&self, _: i64, _: Box<dyn FnOnce()>) -> i32 {
        self.0.set(self.0.get() + 1);
        self.0.get()
    }
    fn cancel(&self, _: i32) {}
}

/// The device's engine as the scheduler's runner.
struct EngineRunner(Rc<Device>);

impl SyncRunner for EngineRunner {
    fn start_sync(&self, options: SyncRunOptions, done: SyncDoneCallback) {
        self.0.engine.start_sync(options, done);
    }
    fn cancel_sync(&self) {
        self.0.engine.cancel_sync();
    }
    fn activity(&self) -> SyncActivity {
        SyncRunner::activity(&self.0.engine)
    }
}

#[test]
fn secret_never_leaks() {
    brulion_log::add_secret(PASSWORD);
    let encoded =
        String::from_utf8(to_percent_encoding(PASSWORD.as_bytes(), b"", b"").into()).unwrap();
    let token = basic_auth("jan", PASSWORD)[6..].to_owned();
    // nextcloud_dav_url() drops user info typed into the address.
    assert!(
        !nextcloud_dav_url(
            &format!("https://jan:{PASSWORD}@chmura.example.pl"),
            "jan",
            FOLDER
        )
        .contains(PASSWORD)
    );
    let base = format!("https://jan:{encoded}@chmura.example.pl/remote.php/dav/files/jan/Notatki");
    let leaky = Rc::new(move |what: &str| {
        format!("{what} {base}/ -> Authorization: Basic {token} (password {PASSWORD})")
    });

    let server = MemServer::new(&EventLoop::new(), &TestClock::default());
    server.mkdir(FOLDER);
    server.put_text("Notatki/zdalny.md", "z serwera\n");
    let device = Rc::new(Device::new(
        &server,
        "laptop",
        &[("a.md", b"a\n"), ("Żółw.md", "żółw\n".as_bytes())],
    ));
    let history_fs = MemFs::new();
    history_fs.mkdir_p("/conf");
    let mut history = SyncHistory::new(
        Some(LocalStore::new(
            Arc::new(history_fs.clone()),
            "/conf/sync-history.json",
        )),
        50,
    );
    let scheduler = SyncScheduler::new(
        Rc::new(EngineRunner(device.clone())),
        Rc::new(NoTimers(Cell::new(0))),
    );
    let reports: Rc<RefCell<Vec<SyncReport>>> = Rc::default();
    let statuses: Rc<RefCell<Vec<SyncStatus>>> = Rc::default();
    let run = |history: &mut SyncHistory| {
        let before = reports.borrow().len();
        // The scheduler's run_finished gives every report, failed ones too.
        scheduler.sync_now(None, SyncTrigger::Manual);
        assert!(server.event_loop.run_until(|| !scheduler.is_running()));
        assert_eq!(reports.borrow().len(), before + 1);
        history.add_report(reports.borrow().last().unwrap(), false);
        statuses.borrow_mut().push(scheduler.status());
    };
    {
        let r = reports.clone();
        scheduler.on_run_finished(Box::new(move |report, _| {
            r.borrow_mut().push(report.clone())
        }));
    }

    // 1. Wrong password (401), the client's message carrying the address and the header.
    {
        let leaky = leaky.clone();
        server.add_hook(Box::new(move |method, _| {
            Some(WebDavError {
                code: WebDavErrorCode::Auth,
                status: 401,
                message: leaky(method),
                url: String::new(),
            })
        }));
    }
    run(&mut history);
    assert!(
        reports
            .borrow()
            .last()
            .unwrap()
            .remote_error
            .is(WebDavErrorCode::Auth)
    );
    server.clear_hooks();
    // 2. A server error for one file (500).
    {
        let leaky = leaky.clone();
        server.add_hook(Box::new(move |method, path| {
            (method == "PUT" && path.ends_with("/Żółw.md")).then(|| WebDavError {
                code: WebDavErrorCode::Server,
                status: 500,
                message: leaky(method),
                url: String::new(),
            })
        }));
    }
    run(&mut history);
    assert_eq!(reports.borrow().last().unwrap().errors.len(), 1);
    server.clear_hooks();
    // 3. A stalled connection: timeout.
    {
        let leaky = leaky.clone();
        server.add_hook(Box::new(move |method, _| {
            Some(WebDavError {
                code: WebDavErrorCode::Timeout,
                status: 0,
                message: leaky(method),
                url: String::new(),
            })
        }));
    }
    run(&mut history);
    assert!(
        reports
            .borrow()
            .last()
            .unwrap()
            .remote_error
            .is(WebDavErrorCode::Timeout)
    );
    server.clear_hooks();
    assert!(history.store_mut().unwrap().flush());

    let history_json =
        String::from_utf8(history_fs.file("/conf/sync-history.json").unwrap()).unwrap();
    assert_eq!(history.runs().len(), 3);
    assert!(history_json.contains("\"auth\""));
    let mut file_errors = String::new();
    for r in reports.borrow().iter() {
        for e in &r.errors {
            file_errors += &e.message;
            file_errors.push('\n');
        }
    }
    let mut status_texts = String::new();
    for s in statuses.borrow().iter() {
        status_texts += &s.last_error;
        status_texts.push('\n');
    }
    assert!(status_texts.contains("Authorization"), "{status_texts}"); // the scenarios were seen
    let token = basic_auth("jan", PASSWORD)[6..].to_owned();
    for (name, text) in [
        ("history", &history_json),
        ("file errors", &file_errors),
        ("status", &status_texts),
    ] {
        assert!(!text.is_empty(), "{name}");
        assert!(!text.contains(PASSWORD), "{name}: {text}");
        assert!(!text.contains(&encoded), "{name}: {text}");
        assert!(!text.contains(&encoded.to_lowercase()), "{name}");
        assert!(!text.contains(&token), "{name}: {text}");
    }
}
