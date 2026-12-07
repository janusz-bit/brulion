//! Port of `tests/app/shell/tst_workspace_sync_encryption.cpp`: new encrypted notebook and second
//! device, refusals (wrong password, short password, folder with files, empty password), device
//! without key is locked, connection test tells encrypted folder, password change, plain setting
//! never syncs encrypted folder, and old plain folder gets moved note.

mod common;

use std::rc::Rc;

use brulion_app_sync::{NextcloudSettings, SyncEvent, SyncPlatform, SyncRuntime, WorkspaceSync};
use brulion_sync::KEY_FILE_PATH;
use brulion_vault::{ChangeSource, MemFs};

use common::{FakeWebDavServer, TestPlatform, TestRuntime, open_vault};

const URL: &str = "https://chmura.example.pl";
const USER: &str = "jan";
const APP_PASSWORD: &str = "hasło-źdźbło";
const SECRET: &str = "długie-polskie-hasło-123";

fn make_sync(
    rt: &Rc<TestRuntime>,
    platform: &Rc<TestPlatform>,
    server: &Rc<FakeWebDavServer>,
) -> WorkspaceSync {
    let sync = WorkspaceSync::with_services(
        Rc::clone(rt) as Rc<dyn SyncRuntime>,
        rt.runner(),
        Rc::clone(platform) as Rc<dyn SyncPlatform>,
    );
    sync.set_syncthing_discovery(false);
    sync.set_automatic(false);
    sync.set_language("en");
    sync.set_kdf_iterations(1_000);
    sync.set_transport(Some(server.as_transport()));
    sync
}

fn plain_settings(folder: &str) -> NextcloudSettings {
    NextcloudSettings {
        enabled: true,
        url: URL.to_owned(),
        user: USER.to_owned(),
        password: APP_PASSWORD.to_owned(),
        folder: folder.to_owned(),
        ..NextcloudSettings::default()
    }
}

fn encrypted_settings(folder: &str, key: Vec<u8>) -> NextcloudSettings {
    NextcloudSettings {
        enabled: true,
        url: URL.to_owned(),
        user: USER.to_owned(),
        password: APP_PASSWORD.to_owned(),
        folder: folder.to_owned(),
        encrypted: true,
        notebook_key: key,
        ..NextcloudSettings::default()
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

enum SetupOutcome {
    Ready {
        folder: String,
        notebook_key: Vec<u8>,
        recovery_key: String,
    },
    Failed(String),
}

fn run_setup(
    rt: &Rc<TestRuntime>,
    sync: &WorkspaceSync,
    folder: &str,
    secret: &str,
) -> SetupOutcome {
    let _ = sync.take_events();
    sync.set_up_encryption(URL, USER, APP_PASSWORD, folder, secret);
    let mut made: Option<(String, Vec<u8>, String)> = None;
    let mut ready_recovery: Option<String> = None;
    let mut failed: Option<String> = None;
    assert!(rt.run_until(|| {
        for ev in sync.take_events() {
            match ev {
                SyncEvent::EncryptionKeyMade {
                    folder,
                    notebook_key,
                    recovery_key,
                } => made = Some((folder, notebook_key, recovery_key)),
                SyncEvent::EncryptionReady { recovery_key } => {
                    ready_recovery = Some(recovery_key);
                }
                SyncEvent::EncryptionFailed { message } => failed = Some(message),
                _ => {}
            }
        }
        ready_recovery.is_some() || failed.is_some()
    }));
    assert!(!sync.encryption_busy());
    if let Some(msg) = failed {
        return SetupOutcome::Failed(msg);
    }
    let (f, key, rec) = made.expect("EncryptionKeyMade emitted before EncryptionReady");
    assert_eq!(ready_recovery.as_deref(), Some(rec.as_str()));
    SetupOutcome::Ready {
        folder: f,
        notebook_key: key,
        recovery_key: rec,
    }
}

#[test]
fn a_new_encrypted_notebook_and_a_second_device() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    let fs = MemFs::new();

    // Device 1 sets up encryption on a new folder and syncs a Polish note.
    let (vault1, store1) = open_vault(&fs, "/dev1", "/state1", rt.wall_ms());
    vault1.borrow_mut().write_text(
        "Tajne/Żółć.md",
        "Sekretna treść: zażółć gęślą jaźń.\n",
        ChangeSource::App,
    );
    let sync1 = make_sync(&rt, &platform, &server);
    sync1.attach(Rc::clone(&vault1), Rc::clone(&store1));

    let (key1, recovery) = match run_setup(&rt, &sync1, "Brulion-E2EE", SECRET) {
        SetupOutcome::Ready {
            notebook_key,
            recovery_key,
            ..
        } => (notebook_key, recovery_key),
        SetupOutcome::Failed(msg) => panic!("setup failed: {msg}"),
    };
    assert_eq!(key1.len(), 32);
    assert!(!recovery.is_empty());
    assert!(
        server
            .bytes(&format!("Brulion-E2EE/{KEY_FILE_PATH}"))
            .is_some()
    );
    assert!(server.bytes("Brulion-E2EE/README.txt").is_some());

    sync1.set_nextcloud(encrypted_settings("Brulion-E2EE", key1.clone()));
    assert!(!sync1.locked());
    sync_to_idle(&rt, &sync1);
    assert_eq!(sync1.state(), "idle");

    // Plaintext path and content must not appear anywhere on the server.
    assert!(server.bytes("Brulion-E2EE/Tajne/Żółć.md").is_none());
    for (name, body) in server.files("Brulion-E2EE") {
        assert!(!name.contains("Żółć"), "plaintext name leaked: {name}");
        assert!(!body.contains("zażółć"), "plaintext body leaked in {name}");
    }

    // Device 2 unlocks the same folder using the password and downloads the decrypted note.
    let (vault2, store2) = open_vault(&fs, "/dev2", "/state2", rt.wall_ms());
    let sync2 = make_sync(&rt, &platform, &server);
    sync2.attach(Rc::clone(&vault2), Rc::clone(&store2));

    let key2 = match run_setup(&rt, &sync2, "Brulion-E2EE", SECRET) {
        SetupOutcome::Ready {
            notebook_key,
            recovery_key,
            ..
        } => {
            assert!(
                recovery_key.is_empty(),
                "unlocking must not invent a new recovery key"
            );
            notebook_key
        }
        SetupOutcome::Failed(msg) => panic!("unlock failed: {msg}"),
    };
    assert_eq!(key2, key1);

    sync2.set_nextcloud(encrypted_settings("Brulion-E2EE", key2));
    sync_to_idle(&rt, &sync2);
    assert_eq!(
        vault2.borrow_mut().read_text("Tajne/Żółć.md").as_deref(),
        Some("Sekretna treść: zażółć gęślą jaźń.\n")
    );

    // Device 3 can also unlock with the recovery key.
    let (vault3, store3) = open_vault(&fs, "/dev3", "/state3", rt.wall_ms());
    let sync3 = make_sync(&rt, &platform, &server);
    sync3.attach(Rc::clone(&vault3), Rc::clone(&store3));
    let key3 = match run_setup(&rt, &sync3, "Brulion-E2EE", &recovery) {
        SetupOutcome::Ready { notebook_key, .. } => notebook_key,
        SetupOutcome::Failed(msg) => panic!("recovery unlock failed: {msg}"),
    };
    assert_eq!(key3, key1);
}

#[test]
fn refusals() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform, &server);
    sync.attach(Rc::clone(&vault), Rc::clone(&store));

    // Create an encrypted folder first for the wrong-password case.
    assert!(matches!(
        run_setup(&rt, &sync, "Enc", SECRET),
        SetupOutcome::Ready { .. }
    ));
    // Create a non-empty plain folder for the folder-with-files case.
    server.mkdir("NonEmpty");
    server.put_text("NonEmpty/Existing.md", "plain\n");

    let cases = [
        ("wrong password", "Enc", "zupełnie-inne-hasło-999"),
        ("short password", "NewShort", "abc"),
        ("folder with files", "NonEmpty", SECRET),
        ("empty password", "NewEmpty", "   "),
    ];
    for (label, folder, secret) in cases {
        match run_setup(&rt, &sync, folder, secret) {
            SetupOutcome::Failed(msg) => {
                assert!(!msg.is_empty(), "{label}: empty failure message");
            }
            SetupOutcome::Ready { .. } => {
                panic!("{label}: expected refusal but setup succeeded");
            }
        }
    }
}

#[test]
fn a_device_without_the_key_is_locked() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform, &server);
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(encrypted_settings("Enc", Vec::new()));

    assert!(sync.locked());
    assert!(!sync.active());
    assert_eq!(sync.state(), "locked");
    assert!(!sync.status_text().is_empty());

    // Calling sync_now while locked does not touch the server.
    sync.sync_now();
    rt.drain();
    assert_eq!(server.log_size(), 0);
}

#[test]
fn the_connection_test_tells_an_encrypted_folder() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let sync = make_sync(&rt, &platform, &server);
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    assert!(matches!(
        run_setup(&rt, &sync, "Enc", SECRET),
        SetupOutcome::Ready { .. }
    ));

    let _ = sync.take_events();
    sync.test_connection(URL, USER, APP_PASSWORD, "Enc");
    let mut tested = None;
    assert!(rt.run_until(|| {
        for ev in sync.take_events() {
            if let SyncEvent::ConnectionTested { ok, message } = ev {
                tested = Some((ok, message));
            }
        }
        tested.is_some()
    }));
    let (ok, msg) = tested.unwrap();
    assert!(ok);
    assert!(
        msg.to_lowercase().contains("encrypted"),
        "expected encrypted hint, got: {msg}"
    );
}

#[test]
fn the_password_changed() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    vault
        .borrow_mut()
        .write_text("Wpis.md", "Przed zmianą hasła.\n", ChangeSource::App);

    let sync = make_sync(&rt, &platform, &server);
    sync.attach(Rc::clone(&vault), Rc::clone(&store));

    let (key, recovery) = match run_setup(&rt, &sync, "Enc", SECRET) {
        SetupOutcome::Ready {
            notebook_key,
            recovery_key,
            ..
        } => (notebook_key, recovery_key),
        SetupOutcome::Failed(msg) => panic!("setup failed: {msg}"),
    };
    sync.set_nextcloud(encrypted_settings("Enc", key.clone()));
    sync_to_idle(&rt, &sync);

    let new_secret = "nowe-mocne-hasło-456";
    let _ = sync.take_events();
    sync.change_encryption_password(new_secret);
    let mut changed = false;
    let mut failed: Option<String> = None;
    assert!(rt.run_until(|| {
        for ev in sync.take_events() {
            match ev {
                SyncEvent::EncryptionPasswordChanged => changed = true,
                SyncEvent::EncryptionFailed { message } => failed = Some(message),
                _ => {}
            }
        }
        changed || failed.is_some()
    }));
    assert!(changed, "password change failed: {:?}", failed);

    // Old password no longer unlocks, new password and original recovery key both yield same key.
    assert!(matches!(
        run_setup(&rt, &sync, "Enc", SECRET),
        SetupOutcome::Failed(_)
    ));
    match run_setup(&rt, &sync, "Enc", new_secret) {
        SetupOutcome::Ready { notebook_key, .. } => assert_eq!(notebook_key, key),
        SetupOutcome::Failed(msg) => panic!("new password unlock failed: {msg}"),
    }
    match run_setup(&rt, &sync, "Enc", &recovery) {
        SetupOutcome::Ready { notebook_key, .. } => assert_eq!(notebook_key, key),
        SetupOutcome::Failed(msg) => panic!("recovery unlock failed: {msg}"),
    }
}

#[test]
fn a_plain_setting_never_syncs_an_encrypted_folder() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    vault
        .borrow_mut()
        .write_text("Tajne.md", "Nie wolno wysłać jawnie!\n", ChangeSource::App);

    let sync = make_sync(&rt, &platform, &server);
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    assert!(matches!(
        run_setup(&rt, &sync, "Enc", SECRET),
        SetupOutcome::Ready { .. }
    ));

    // Configure plain (unencrypted) settings pointing at the encrypted folder.
    sync.set_nextcloud(plain_settings("Enc"));
    sync.sync_now();
    assert!(rt.run_until(|| sync.locked()));
    assert_eq!(sync.state(), "locked");
    assert!(server.bytes("Enc/Tajne.md").is_none());
}

#[test]
fn the_old_plain_folder_gets_a_note() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());
    vault
        .borrow_mut()
        .write_text("Jawna.md", "Stary folder.\n", ChangeSource::App);

    let sync = make_sync(&rt, &platform, &server);
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(plain_settings("Brulion"));
    sync_to_idle(&rt, &sync);
    assert_eq!(sync.state(), "idle");

    // Set up encryption in a new folder -> old plain folder gets the moved note.
    assert!(matches!(
        run_setup(&rt, &sync, "Brulion-E2EE", SECRET),
        SetupOutcome::Ready { .. }
    ));
    rt.drain();

    let note = server
        .text("Brulion/Brulion — this notebook moved to an encrypted folder.md")
        .expect("moved note written in old plain folder");
    assert!(note.contains("Brulion-E2EE"));
    assert!(note.contains("Ten notatnik przeniesiono do zaszyfrowanego folderu"));
}
