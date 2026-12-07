//! Port of `tests/app/shell/tst_workspace_sync.cpp`: Nextcloud round-trip, server versions,
//! device-folder sync, first copy before opening, automatic sync, folder change debouncing,
//! connection tests, status errors, history & run details, throttled live view, texts, secret
//! redaction, mass-deletion guard, empty-local guard, folder sync & server renames, hold/release,
//! cancellation & PDF reader suspension, and Syncthing status/config discovery.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicI64;

use brulion_app_sync::{
    DeviceFolderFirstSync, DeviceFolderSettings, FirstSyncEvent, NextcloudSettings, SyncEvent,
    SyncPlatform, SyncRuntime, SyncthingSettings, WorkspaceSync, dav_url_for,
    discover_syncthing_config, is_loopback_url, parse_syncthing_config,
};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;
use brulion_sync::{FileVersion, FolderStorage};
use brulion_vault::fs::{VaultClock, VaultFs};
use brulion_vault::{ChangeSource, MemFs};

use common::{
    FakeOptions, FakeSyncthingTransport, FakeWebDavServer, MemFolderStorage, TestPlatform,
    TestRuntime, TestVaultClock, forward_vault_changes, mem_folder_opener, open_vault, response,
};

fn make_sync(rt: &Rc<TestRuntime>, platform: &Rc<TestPlatform>) -> WorkspaceSync {
    let sync = WorkspaceSync::with_services(
        Rc::clone(rt) as Rc<dyn SyncRuntime>,
        rt.runner(),
        Rc::clone(platform) as Rc<dyn SyncPlatform>,
    );
    sync.set_syncthing_discovery(false);
    sync.set_automatic(false);
    sync.set_language("en");
    sync
}

fn nc_settings(_server: &FakeWebDavServer, folder: &str) -> NextcloudSettings {
    NextcloudSettings {
        enabled: true,
        url: "https://chmura.example.pl".to_owned(),
        user: "jan".to_owned(),
        password: "hasło-źdźbło".to_owned(),
        folder: folder.to_owned(),
        ..NextcloudSettings::default()
    }
}

type HeldRequest = (TransportRequest, Callback<TransportResponse>);

/// Wraps an [`HttpTransport`] and holds `GET` requests in flight (without timing them out) until
/// [`Self::release`] is called, so tests can advance virtual time mid-transfer.
struct HoldGetTransport {
    inner: Rc<dyn HttpTransport>,
    held: RefCell<Vec<HeldRequest>>,
}

impl HoldGetTransport {
    fn new(inner: Rc<dyn HttpTransport>) -> Rc<Self> {
        Rc::new(Self {
            inner,
            held: RefCell::new(Vec::new()),
        })
    }

    fn release(&self) {
        let queued = std::mem::take(&mut *self.held.borrow_mut());
        for (req, done) in queued {
            self.inner.send(req, done);
        }
    }
}

impl HttpTransport for HoldGetTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        if request.method == "GET" {
            self.held.borrow_mut().push((request, done));
            return;
        }
        self.inner.send(request, done);
    }
}

fn sync_to_idle(rt: &Rc<TestRuntime>, sync: &WorkspaceSync) {
    let prev = sync.last_run().map(|r| (r.number, r.repeats));
    sync.sync_now();
    assert!(
        rt.run_until(|| {
            sync.state() != "syncing" && sync.last_run().map(|r| (r.number, r.repeats)) != prev
        }),
        "sync did not finish (state={})",
        sync.state()
    );
}

#[test]
fn nextcloud_round_trip() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    server.put_text("Brulion/Z serwera.md", "Z chmury: żółć.\n");

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    vault
        .borrow_mut()
        .write_text("Lokalna łąka.md", "Lokalna treść.\n", ChangeSource::User);

    let sync = make_sync(&rt, &platform);
    sync.set_device_name("Laptop");
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));

    assert!(sync.configured());
    assert!(sync.active());
    assert_eq!(sync.state(), "idle");

    sync_to_idle(&rt, &sync);
    assert_eq!(sync.state(), "idle");
    assert_eq!(
        vault.borrow_mut().read_text("Z serwera.md").as_deref(),
        Some("Z chmury: żółć.\n")
    );
    assert_eq!(
        server.text("Brulion/Lokalna łąka.md").as_deref(),
        Some("Lokalna treść.\n")
    );
    let report = sync.last_report().expect("last_report");
    assert_eq!(report.uploaded, 1);
    assert_eq!(report.downloaded, 1);
    assert_eq!(report.conflicts, 0);

    // Server edits and local edits the same line -> conflict copy created.
    server.put_text("Brulion/Lokalna łąka.md", "Wersja z chmury.\n");
    vault
        .borrow_mut()
        .write_text("Lokalna łąka.md", "Wersja z laptopa.\n", ChangeSource::User);
    forward_vault_changes(&vault, &sync);
    let _ = sync.take_events();

    sync_to_idle(&rt, &sync);
    assert_eq!(sync.conflict_count(), 1);
    let events = sync.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SyncEvent::ConflictsFound { count: 1 }))
    );

    let conflicts = sync.conflicts();
    assert_eq!(conflicts.len(), 1);
    let copy = conflicts[0].copy.clone();
    assert_eq!(conflicts[0].original, "Lokalna łąka.md");
    assert_eq!(conflicts[0].source, "brulion");
    assert!(conflicts[0].text);

    let details = sync.conflict_details(&copy).expect("conflict_details");
    assert!(details.original_exists);
    assert_eq!(details.ours, "Wersja z laptopa.\n");
    assert_eq!(details.theirs, "Wersja z chmury.\n");

    assert!(sync.resolve_conflict("Lokalna łąka.md", &copy, "Scalona wersja.\n"));
    forward_vault_changes(&vault, &sync);
    assert_eq!(sync.conflict_count(), 0);
    assert_eq!(
        vault.borrow_mut().read_text("Lokalna łąka.md").as_deref(),
        Some("Scalona wersja.\n")
    );

    sync_to_idle(&rt, &sync);
    assert_eq!(
        server.text("Brulion/Lokalna łąka.md").as_deref(),
        Some("Scalona wersja.\n")
    );

    // Disable sync.
    let mut off = nc_settings(&server, "Brulion");
    off.enabled = false;
    sync.set_nextcloud(off);
    assert!(!sync.configured());
    assert!(!sync.active());
    assert_eq!(sync.state(), "disabled");
}

#[test]
fn server_versions() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let opts = FakeOptions {
        file_ids: true,
        versions: true,
        ..FakeOptions::default()
    };
    let server = FakeWebDavServer::with_options(&rt, opts);
    server.mkdir("Brulion");
    server.put_file_by("Brulion/Notatka.md", b"Wersja 1\n", "jan");
    server.put_file_by("Brulion/Notatka.md", b"Wersja 2\n", "ania");

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));
    sync_to_idle(&rt, &sync);

    assert!(sync.keeps_server_versions());

    let versions_out = Rc::new(std::cell::RefCell::new(None));
    let slot = Rc::clone(&versions_out);
    sync.server_versions(
        "Notatka.md",
        Box::new(move |list: Vec<FileVersion>| *slot.borrow_mut() = Some(list)),
    );
    assert!(rt.run_until(|| versions_out.borrow().is_some()));
    let versions = versions_out.borrow().clone().unwrap();
    assert!(!versions.is_empty());

    let text_out = Rc::new(std::cell::RefCell::new(None));
    let slot = Rc::clone(&text_out);
    sync.server_version_text(
        "Notatka.md",
        &versions[0].id,
        Box::new(move |ok, bytes| *slot.borrow_mut() = Some((ok, bytes))),
    );
    assert!(rt.run_until(|| text_out.borrow().is_some()));
    let (ok, bytes) = text_out.borrow().clone().unwrap();
    assert!(ok);
    assert_eq!(bytes, b"Wersja 1\n");

    // Server without versions: server_versions yields empty.
    let plain_server = FakeWebDavServer::new(&rt);
    plain_server.mkdir("Brulion");
    plain_server.put_text("Brulion/Notatka.md", "v2\n");
    let sync2 = make_sync(&rt, &platform);
    sync2.set_transport(Some(plain_server.as_transport()));
    let (vault2, store2) = open_vault(&fs, "/vault2", "/state2", rt.wall_ms());
    sync2.attach(Rc::clone(&vault2), Rc::clone(&store2));
    sync2.set_nextcloud(nc_settings(&plain_server, "Brulion"));
    sync_to_idle(&rt, &sync2);

    let out2 = Rc::new(std::cell::RefCell::new(None));
    let slot2 = Rc::clone(&out2);
    sync2.server_versions(
        "Notatka.md",
        Box::new(move |list: Vec<FileVersion>| *slot2.borrow_mut() = Some(list)),
    );
    assert!(rt.run_until(|| out2.borrow().is_some()));
    assert!(out2.borrow().as_ref().unwrap().is_empty());
}

#[test]
fn device_folder_round_trip() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");

    let fs = MemFs::new();
    fs.mkdir_p("/picked");
    fs.write_file(
        "/picked/Z folderu.md",
        "Z urządzenia: gęś.\n".as_bytes(),
        None,
    );
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    vault
        .borrow_mut()
        .write_text("Z brulionu.md", "Lokalnie.\n", ChangeSource::User);

    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.set_folder_opener(Some(mem_folder_opener(fs.clone())));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    // Both Nextcloud and DeviceFolder configured: device folder takes precedence.
    sync.set_nextcloud(nc_settings(&server, "Brulion"));
    sync.set_device_folder(DeviceFolderSettings {
        address: "/picked".to_owned(),
        name: "Notatki na karcie".to_owned(),
    });

    assert!(sync.uses_device_folder());
    assert_eq!(sync.device_folder_name(), "Notatki na karcie");
    assert!(sync.configured());
    assert!(sync.active());
    assert!(!sync.keeps_server_versions());

    sync_to_idle(&rt, &sync);
    // Nothing went to the Nextcloud server!
    assert_eq!(server.log_size(), 0);
    assert_eq!(
        vault.borrow_mut().read_text("Z folderu.md").as_deref(),
        Some("Z urządzenia: gęś.\n")
    );
    assert_eq!(
        fs.file("/picked/Z brulionu.md"),
        Some(b"Lokalnie.\n".to_vec())
    );

    // Folder removed -> error naming folder, nothing deleted locally.
    assert!(fs.remove_dir_all("/picked"));
    sync_to_idle(&rt, &sync);
    assert_eq!(sync.state(), "error");
    assert!(sync.last_error().contains("Notatki na karcie"));
    assert!(vault.borrow_mut().exists("Z folderu.md"));
    assert!(vault.borrow_mut().exists("Z brulionu.md"));

    // Unlink device folder -> Nextcloud becomes active again.
    sync.set_device_folder(DeviceFolderSettings::default());
    assert!(!sync.uses_device_folder());
    assert!(sync.active());
    sync_to_idle(&rt, &sync);
    assert!(server.log_size() > 0);
    assert_eq!(
        server.text("Brulion/Z brulionu.md").as_deref(),
        Some("Lokalnie.\n")
    );
}

#[test]
fn device_folder_unreachable() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform);
    // Opener returns None (revoked SAF tree URI).
    sync.set_folder_opener(Some(Rc::new(|_| None)));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_device_folder(DeviceFolderSettings {
        address: "content://revoked/tree".to_owned(),
        name: "Karta SD".to_owned(),
    });

    assert!(sync.uses_device_folder());
    assert!(!sync.configured());
    assert!(!sync.active());
    assert_eq!(sync.state(), "disabled");
    assert!(sync.status_text().contains("Karta SD"));
}

#[test]
fn first_copy_before_opening() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let fs = MemFs::new();
    fs.mkdir_p("/picked/Dziennik");
    fs.mkdir_p("/picked/.brulion");
    fs.write_file(
        "/picked/Dziennik/2026-11-08.md",
        "Wpis z żółwiem.\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/picked/.brulion/config.json",
        br#"{"accent":"teal"}"#,
        None,
    );

    fs.mkdir_p("/app-notebook");
    let storage = MemFolderStorage::new(fs.clone(), "/picked") as Rc<dyn FolderStorage>;
    let vault_clock =
        Arc::new(TestVaultClock(Arc::new(AtomicI64::new(rt.wall_ms())))) as Arc<dyn VaultClock>;
    let first = DeviceFolderFirstSync::new(
        "/app-notebook",
        "/app-state",
        storage,
        "/picked",
        "Telefon",
        Arc::new(fs.clone()) as Arc<dyn VaultFs>,
        vault_clock,
        Rc::clone(&rt) as Rc<dyn SyncRuntime>,
    );
    first.start();

    let mut finished = None;
    let mut progress_seen = false;
    assert!(rt.run_until(|| {
        for ev in first.take_events() {
            match ev {
                FirstSyncEvent::Progress { .. } => progress_seen = true,
                FirstSyncEvent::Finished {
                    ok,
                    downloaded,
                    code,
                    message,
                } => finished = Some((ok, downloaded, code, message)),
            }
        }
        finished.is_some()
    }));
    let (ok, downloaded, code, _msg) = finished.unwrap();
    assert!(ok, "first sync failed: {code}");
    assert_eq!(downloaded, 2);
    assert!(progress_seen);
    assert_eq!(
        fs.file("/app-notebook/Dziennik/2026-11-08.md"),
        Some("Wpis z żółwiem.\n".as_bytes().to_vec())
    );

    // Open WorkspaceSync on the prepared notebook -> next sync has 0 changes!
    let (vault, store) = open_vault(&fs, "/app-notebook", "/app-state", rt.wall_ms());
    let sync = make_sync(&rt, &platform);
    sync.set_device_name("Telefon");
    sync.set_folder_opener(Some(mem_folder_opener(fs.clone())));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_device_folder(DeviceFolderSettings {
        address: "/picked".to_owned(),
        name: "Picked".to_owned(),
    });
    sync_to_idle(&rt, &sync);
    let report = sync.last_report().expect("report");
    assert_eq!(report.changes, 0);
}

#[test]
fn automatic_sync() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    server.put_text("Brulion/Start.md", "Auto\n");

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform);
    sync.set_automatic(true);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));

    // Start delay is 1500ms: nothing sent before 1000ms.
    rt.advance_ms(1000);
    assert_eq!(server.log_size(), 0);

    // After 1500ms total, the first automatic sync runs and schedules the next one.
    rt.advance_ms(1000);
    assert!(rt.run_until_no_timers(|| sync.state() == "idle" && sync.last_report().is_some()));
    assert_eq!(
        vault.borrow_mut().read_text("Start.md").as_deref(),
        Some("Auto\n")
    );
    assert!(sync.next_sync_ms() > 0);
    assert!(!sync.next_sync().is_empty());
}

#[test]
fn folder_changes_are_synced_like_edits() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform);
    sync.set_automatic(true);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));

    // Wait for initial start-delay sync.
    rt.advance_ms(2000);
    assert!(rt.run_until_no_timers(|| sync.last_report().is_some()));
    server.clear_log();

    // Create an empty folder and notify local change (debounced).
    vault.borrow_mut().create_folder("Nowy folder");
    sync.notify_local_change();

    // Wait past debounce (20s default in SyncScheduler).
    rt.advance_ms(25_000);
    assert!(rt.run_until_no_timers(|| server.is_dir("Brulion/Nowy folder")));
}

#[test]
fn connection_test() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");

    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));

    // dav_url_for normalization
    assert_eq!(
        dav_url_for("https://chmura.example.pl/", "jan", "Brulion"),
        "https://chmura.example.pl/remote.php/dav/files/jan/Brulion"
    );

    let run_test = |url: &str, user: &str, pass: &str, folder: &str| -> (bool, String) {
        let _ = sync.take_events();
        sync.test_connection(url, user, pass, folder);
        let mut res = None;
        assert!(rt.run_until(|| {
            for ev in sync.take_events() {
                if let SyncEvent::ConnectionTested { ok, message } = ev {
                    res = Some((ok, message));
                }
            }
            res.is_some()
        }));
        assert!(!sync.testing());
        res.unwrap()
    };

    // Existing folder
    let (ok, msg) = run_test(
        "https://chmura.example.pl",
        "jan",
        "hasło-źdźbło",
        "Brulion",
    );
    assert!(ok, "{msg}");
    assert!(msg.contains("ready"));

    // Missing folder (still ok: will be created on first sync)
    let (ok, msg) = run_test("https://chmura.example.pl", "jan", "hasło-źdźbło", "Nowy");
    assert!(ok, "{msg}");
    assert!(msg.contains("will be created"));

    // Bad password
    let (ok, msg) = run_test("https://chmura.example.pl", "jan", "zle", "Brulion");
    assert!(!ok);
    assert!(msg.contains("username") || msg.contains("password") || msg.contains("refused"));

    // Incomplete inputs
    let (ok, _msg) = run_test("", "jan", "hasło-źdźbło", "Brulion");
    assert!(!ok);

    // Stored password reused only for same account
    sync.set_nextcloud(nc_settings(&server, "Brulion"));
    let (ok, _msg) = run_test("https://chmura.example.pl", "jan", "", "Brulion");
    assert!(ok);
    let (ok, _msg) = run_test("https://other.example.pl", "jan", "", "Brulion");
    assert!(!ok);
}

#[test]
fn errors_in_the_status() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));

    // Auth error
    let mut bad = nc_settings(&server, "Brulion");
    bad.password = "wrong-pass".to_owned();
    sync.set_nextcloud(bad);
    sync_to_idle(&rt, &sync);
    assert_eq!(sync.state(), "error");
    assert_eq!(sync.last_error_code(), "auth");
    assert!(!sync.last_error().is_empty());

    // Offline check (automatic scheduler started while offline -> state == "offline")
    let online = Rc::new(Cell::new(false));
    let online_c = Rc::clone(&online);
    sync.set_online_check(Some(Rc::new(move || online_c.get())));
    sync.set_automatic(true);
    sync.set_nextcloud(nc_settings(&server, "Brulion"));
    rt.advance_ms(2_000);
    assert_eq!(sync.state(), "offline");

    // Incomplete settings + sync_now emits ErrorOccurred
    sync.set_automatic(false);
    online.set(true);
    sync.network_online();
    let mut incomplete = nc_settings(&server, "Brulion");
    incomplete.password.clear();
    sync.set_nextcloud(incomplete);
    let _ = sync.take_events();
    sync.sync_now();
    let events = sync.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SyncEvent::ErrorOccurred { .. }))
    );
}

#[test]
fn history_and_details() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    server.put_text("Brulion/A.md", "Pierwsza\n");

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));

    // Run 1: downloads A.md (not quiet)
    sync_to_idle(&rt, &sync);
    // Run 2 & Run 3: quiet no-change runs -> folded into 1 row with repeats == 2
    sync_to_idle(&rt, &sync);
    sync_to_idle(&rt, &sync);

    let rows = sync.history();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].quiet);
    assert_eq!(rows[0].repeats, 2);
    assert!(!rows[1].quiet);

    let details = sync.run_details(rows[1].number).expect("run_details");
    assert_eq!(details.counts.downloaded, 1);
    assert!(details.stats.requests > 0);
    let text = sync.run_details_text(rows[1].number);
    assert!(text.contains(&format!("#{}", rows[1].number)));
    assert!(!sync.history_lines(10).is_empty());

    // Persistence across sessions (same store/state_dir).
    drop(sync);
    let sync2 = make_sync(&rt, &platform);
    sync2.set_transport(Some(server.as_transport()));
    sync2.attach(Rc::clone(&vault), Rc::clone(&store));
    assert_eq!(sync2.history().len(), 2);

    sync2.clear_history();
    assert!(sync2.history().is_empty());
}

#[test]
fn live_is_throttled() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    for i in 0..5 {
        server.put_text(&format!("Brulion/N{i}.md"), &format!("Treść {i}\n"));
    }
    // Hold GET requests in flight so the run stays active past the 250ms live-coalesce window.
    let hold = HoldGetTransport::new(server.as_transport());

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(Rc::clone(&hold) as Rc<dyn HttpTransport>));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));

    sync.sync_now();
    assert!(rt.run_until_no_timers(|| sync.state() == "syncing"));
    // Before the 250ms coalesce timer fires, live view is still throttled.
    assert!(sync.live().is_none());
    rt.advance_ms(300);
    let live = sync.live().expect("live view after coalesce window");
    assert!(live.running);
    assert!(!live.trigger.is_empty());

    // Cancel, release held GETs, and advance past coalesce window -> live view is cleared.
    sync.cancel_sync();
    hold.release();
    assert!(rt.run_until(|| sync.state() != "syncing"));
    rt.advance_ms(300);
    assert!(sync.live().is_none());
}

#[test]
fn texts() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let sync = make_sync(&rt, &platform);

    for (code, st, must_contain) in [
        ("locked", 423, "locked"),
        ("forbidden", 403, "allow"),
        ("too-large", 413, "too large"),
        ("insufficient-storage", 507, "space"),
        ("oversized", 200, "more than"),
        ("server", 500, "server reported"),
        ("conflict", 409, "missing"),
        ("read-failed", 0, "read"),
        ("write-failed", 0, "written"),
        ("case-clash", 0, "letter case"),
        ("unseen-local-file", 0, "appeared"),
        ("remote-busy", 412, "changing"),
        ("conflict-copy-failed", 0, "conflict copy"),
        ("timeout", 0, "No answer"),
        ("network", 0, "No answer"),
        ("auth", 401, "user name"),
        ("unknown", 502, "HTTP 502"),
        ("", 0, "could not be synced"),
        ("custom-code", 0, "custom-code"),
    ] {
        let text = sync.file_error_text(code, st);
        assert!(
            text.to_lowercase().contains(&must_contain.to_lowercase()),
            "file_error_text({code:?}, {st}) = {text:?}"
        );
    }

    for trig in [
        "start",
        "timer",
        "retry",
        "manual",
        "edit",
        "network",
        "foreground",
        "background",
        "confirm",
    ] {
        assert!(
            !sync.trigger_text(trig).is_empty(),
            "empty trigger_text for {trig}"
        );
    }
}

#[test]
fn no_secrets_shown() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    let secret = "tajne-haslo-99999";
    server.add_hook(Rc::new(move |req, _path| {
        if req.method == "PROPFIND" {
            return Some(response(
                500,
                format!("Server error with {secret} and https://jan:{secret}@chmura.example.pl")
                    .as_bytes(),
                &[],
            ));
        }
        None
    }));

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    let mut cfg = nc_settings(&server, "Brulion");
    cfg.password = secret.to_owned();
    sync.set_nextcloud(cfg);

    sync_to_idle(&rt, &sync);
    assert!(!sync.last_error().contains(secret));
    let rows = sync.history();
    assert!(!rows.is_empty());
    let details_text = sync.run_details_text(rows[0].number);
    assert!(!details_text.contains(secret));
}

#[test]
fn mass_deletion_waits_for_confirmation() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    for i in 0..12 {
        server.put_text(&format!("Brulion/Note-{i:02}.md"), &format!("Body {i}\n"));
    }

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));
    sync_to_idle(&rt, &sync);
    assert_eq!(server.files("Brulion").len(), 12);

    // Delete 11 of 12 files locally -> mass-deletion guard triggers.
    let mut deleted = Vec::new();
    for i in 0..11 {
        let name = format!("Note-{i:02}.md");
        assert!(vault.borrow_mut().remove(&name, ChangeSource::User));
        deleted.push(name);
    }
    forward_vault_changes(&vault, &sync);

    sync_to_idle(&rt, &sync);
    assert_eq!(sync.state(), "error");
    assert_eq!(sync.last_error_code(), "needs-confirmation");
    assert!(sync.needs_confirmation());
    assert_eq!(sync.pending_deletions().len(), 11);
    // Server still has all 12 files.
    assert_eq!(server.files("Brulion").len(), 12);

    // Wrong list refused.
    sync.confirm_deletions(&["Note-00.md".to_owned()]);
    rt.drain();
    assert_eq!(server.files("Brulion").len(), 12);

    // Reversed exact list accepted.
    deleted.reverse();
    let prev = sync.last_run().map(|r| (r.number, r.repeats));
    sync.confirm_deletions(&deleted);
    assert!(rt.run_until(|| {
        sync.state() != "syncing" && sync.last_run().map(|r| (r.number, r.repeats)) != prev
    }));
    assert_eq!(sync.state(), "idle");
    assert!(!sync.needs_confirmation());
    assert_eq!(server.files("Brulion").len(), 1);
    assert!(server.text("Brulion/Note-11.md").is_some());
}

#[test]
fn downloads_the_notes_into_a_folder_that_looks_empty() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    for i in 0..4 {
        server.put_text(&format!("Brulion/S{i}.md"), &format!("Server {i}\n"));
    }

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));
    sync_to_idle(&rt, &sync);

    // Wipe every file in the local vault -> local-empty guard triggers.
    for i in 0..4 {
        assert!(
            vault
                .borrow_mut()
                .remove(&format!("S{i}.md"), ChangeSource::User)
        );
    }
    forward_vault_changes(&vault, &sync);

    sync_to_idle(&rt, &sync);
    assert_eq!(sync.last_error_code(), "local-empty");
    assert_eq!(server.files("Brulion").len(), 4);

    // User asks to download from server -> all 4 restored.
    let prev = sync.last_run().map(|r| (r.number, r.repeats));
    sync.download_from_server();
    assert!(rt.run_until(|| {
        sync.state() != "syncing" && sync.last_run().map(|r| (r.number, r.repeats)) != prev
    }));
    assert_eq!(sync.state(), "idle");
    for i in 0..4 {
        assert!(vault.borrow_mut().exists(&format!("S{i}.md")));
    }
}

#[test]
fn folders_travel_and_the_tree_follows() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let opts = FakeOptions {
        file_ids: true,
        ..FakeOptions::default()
    };
    let server = FakeWebDavServer::with_options(&rt, opts);
    server.mkdir("Brulion");
    server.mkdir("Brulion/Projekty");
    server.put_text("Brulion/Projekty/Plan.md", "Plan\n");
    server.put_text("Brulion/Projekty/Inne.md", "Inne\n");
    // Empty nested folders come down as CreateFolderLocal and emit FoldersChanged (folders with
    // files are created implicitly when downloading those files).
    server.mkdir("Brulion/Z chmury/Puste żółw");

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));

    let _ = sync.take_events();
    sync_to_idle(&rt, &sync);
    let events = sync.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        SyncEvent::FoldersChanged { paths } if paths.iter().any(|p| p == "Z chmury/Puste żółw")
    )));
    assert!(vault.borrow_mut().exists("Projekty/Plan.md"));
    let report = sync.last_report().expect("report");
    assert_eq!(report.folders_created, 2);

    // Verify folder_counts_text helper.
    let counts_text = sync.folder_counts_text(2, 1, 1, 1);
    assert!(!counts_text.is_empty());
    assert_eq!(sync.folder_counts_text(0, 0, 0, 0), "");

    // Server renames folder -> FolderMovedHere emitted and history counts recorded.
    assert!(server.move_node("Brulion/Projekty", "Brulion/Archiwum"));
    let _ = sync.take_events();
    sync_to_idle(&rt, &sync);
    let events = sync.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        SyncEvent::FolderMovedHere { from, to } if from == "Projekty" && to == "Archiwum"
    )));
    assert!(vault.borrow_mut().exists("Archiwum/Plan.md"));
    let report = sync.last_report().expect("report");
    assert_eq!(report.folders_moved_here, 1);
    assert!(!sync.file_moves_text(1, 2).is_empty());
}

#[test]
fn hold_sync_and_release() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    server.put_text("Brulion/Hold.md", "Hold\n");
    server.set_latency("PROPFIND", 3);

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));

    // Start a sync, then hold_sync: ready fires only once the in-flight sync finishes.
    sync.sync_now();
    assert!(rt.run_until_no_timers(|| sync.state() == "syncing"));
    let held_ready = Rc::new(Cell::new(false));
    let flag = Rc::clone(&held_ready);
    sync.hold_sync(Box::new(move || flag.set(true)));
    assert!(!held_ready.get());
    assert!(rt.run_until(|| held_ready.get()));
    assert_eq!(sync.state(), "idle");

    // While held, sync_now is queued and does not hit the server.
    server.clear_log();
    server.put_text("Brulion/AfterHold.md", "After\n");
    sync.sync_now();
    rt.drain();
    assert_eq!(server.log_size(), 0);

    // Releasing runs the queued sync.
    sync.release_sync();
    assert!(rt.run_until(|| vault.borrow_mut().exists("AfterHold.md")));
}

#[test]
fn cancel_mid_sync_and_pdf_suspension() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    server.put_text("Brulion/Slow.md", "Slow\n");
    server.set_latency("GET", 10);

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings(&server, "Brulion"));

    sync.sync_now();
    assert!(rt.run_until_no_timers(|| sync.state() == "syncing"));
    assert!(platform.pdf_suspended());

    sync.cancel_sync();
    assert!(rt.run_until(|| sync.state() != "syncing"));
    assert_eq!(sync.state(), "idle");
    assert!(sync.last_error().is_empty());
    assert!(!platform.pdf_suspended());
    assert_eq!(platform.pdf_transitions(), vec![true, false]);
    // Cancelled runs do not overwrite last_report (matching C++ SyncScheduler), but are recorded
    // in sync history with outcome "cancelled".
    assert!(sync.last_report().is_none());
    let run = sync.last_run().expect("cancelled run in history");
    assert_eq!(run.outcome, "cancelled");

    // A run abandoned by disabling sync (no runFinished) still resumes PDF readers.
    server.set_latency("PROPFIND", 10);
    sync.sync_now();
    assert!(rt.run_until_no_timers(|| sync.state() == "syncing"));
    assert!(platform.pdf_suspended());
    let mut off = nc_settings(&server, "Brulion");
    off.enabled = false;
    sync.set_nextcloud(off);
    assert!(!platform.pdf_suspended());
    assert_eq!(platform.pdf_transitions(), vec![true, false, true, false]);
}

#[test]
fn syncthing_status() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let st = FakeSyncthingTransport::new(Rc::clone(&rt));

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    fs.mkdir_p("/vault/.stfolder");

    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(Rc::clone(&st) as Rc<dyn HttpTransport>));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_syncthing(SyncthingSettings {
        url: "http://127.0.0.1:8384".to_owned(),
        api_key: "st-secret-key".to_owned(),
    });

    assert!(rt.run_until(|| sync.syncthing_status().state == "idle"));
    let view = sync.syncthing_status();
    assert!(view.enabled);
    assert!(view.folder);
    assert_eq!(view.folder_id, "notes-id");
    assert_eq!(view.folder_label, "Notatki");
    assert_eq!(view.connected, 2);

    // Syncing 50%
    {
        let mut s = st.state.borrow_mut();
        s.state = "syncing".to_owned();
        s.need_bytes = 500;
        s.global_bytes = 1000;
    }
    sync.refresh_syncthing();
    assert!(rt.run_until(|| sync.syncthing_status().state == "syncing"));
    assert!((sync.syncthing_status().completion - 50.0).abs() < 0.5);

    // Bad API key -> offline state with API key refusal text
    sync.set_syncthing(SyncthingSettings {
        url: "http://127.0.0.1:8384".to_owned(),
        api_key: "wrong-key".to_owned(),
    });
    assert!(rt.run_until(|| sync.syncthing_status().text.contains("refused the API key")));
    assert_eq!(sync.syncthing_status().state, "offline");

    // Offline daemon
    st.state.borrow_mut().offline = true;
    sync.set_syncthing(SyncthingSettings {
        url: "http://127.0.0.1:8384".to_owned(),
        api_key: "st-secret-key".to_owned(),
    });
    assert!(rt.run_until(|| sync.syncthing_status().state == "offline"));

    // Not-shared vault
    {
        let mut s = st.state.borrow_mut();
        s.offline = false;
        s.folder_path = "/other/folder".to_owned();
    }
    sync.refresh_syncthing();
    assert!(rt.run_until(|| sync.syncthing_status().state == "not-shared"));

    // Non-loopback URL is never contacted by auto-discovery (is_loopback_url check).
    assert!(is_loopback_url("http://127.0.0.1:8384"));
    assert!(is_loopback_url("https://localhost:8384"));
    assert!(is_loopback_url("http://[::1]:8384"));
    assert!(!is_loopback_url("http://192.168.1.5:8384"));
    assert!(!is_loopback_url("https://syncthing.example.com"));
}

#[test]
fn syncthing_config_parsing_and_discovery() {
    let xml = br#"
<configuration version="37">
  <gui enabled="true" tls="false">
    <address>127.0.0.1:8384</address>
    <apikey>abc-123-key</apikey>
  </gui>
</configuration>
"#;
    let parsed = parse_syncthing_config(xml).expect("valid config");
    assert_eq!(parsed.url, "http://127.0.0.1:8384");
    assert_eq!(parsed.api_key, "abc-123-key");

    // 0.0.0.0 maps to 127.0.0.1, tls="true" maps to https://
    let tls_xml = br#"
<configuration version="37">
  <gui enabled="true" tls="true">
    <address>0.0.0.0:9000</address>
    <apikey>tls-key</apikey>
  </gui>
</configuration>
"#;
    let tls = parse_syncthing_config(tls_xml).expect("tls config");
    assert_eq!(tls.url, "https://127.0.0.1:9000");

    // Non-loopback GUI address is parsed as-is, then filtered by is_loopback_url.
    let remote_xml = br#"
<configuration>
  <gui enabled="true" tls="false">
    <address>10.0.0.5:8384</address>
    <apikey>remote-key</apikey>
  </gui>
</configuration>
"#;
    let remote = parse_syncthing_config(remote_xml).expect("parsed remote");
    assert!(!is_loopback_url(&remote.url));

    // Missing apikey returns None.
    let no_key_xml = br#"
<configuration>
  <gui enabled="true">
    <address>127.0.0.1:8384</address>
  </gui>
</configuration>
"#;
    assert!(parse_syncthing_config(no_key_xml).is_none());

    // Discovery via XDG_STATE_HOME.
    let platform = TestPlatform::new();
    platform.set_env("XDG_STATE_HOME", "/home/jan/.local/state");
    platform.set_file("/home/jan/.local/state/syncthing/config.xml", xml);
    let found = discover_syncthing_config(platform.as_ref()).expect("discovered");
    assert_eq!(found.api_key, "abc-123-key");
    assert_eq!(found.url, "http://127.0.0.1:8384");
}
