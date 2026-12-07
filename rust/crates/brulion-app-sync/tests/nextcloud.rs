//! Port of the UI-free tests in `tests/app/shell/tst_nextcloud.cpp`: picked device folder
//! becoming a notebook, shared Nextcloud folder guard, account/remote URL helpers, symlinked
//! notebook identity, and detached controller sending zero requests.

mod common;

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicI64;

use brulion_app_sync::{
    DeviceFolderFirstSync, DeviceFolderSettings, FirstSyncEvent, NextcloudSettings, SyncEvent,
    SyncPlatform, SyncRuntime, WorkspaceSync, default_folder, nextcloud_remote,
    nextcloud_remote_folder, same_nextcloud_account,
};
use brulion_sync::FolderStorage;
use brulion_vault::fs::{VaultClock, VaultFs};
use brulion_vault::{ChangeSource, MemFs, Vault};

use common::{
    FakeWebDavServer, MemFolderStorage, TestPlatform, TestRuntime, TestVaultClock,
    mem_folder_opener, open_vault,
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

#[test]
fn picked_folder_becomes_a_notebook() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");

    let fs = MemFs::new();
    fs.mkdir_p("/picked/Notatki");
    fs.write_file(
        "/picked/Notatki/Żółw.md",
        "Treść z wybranego folderu.\n".as_bytes(),
        None,
    );
    fs.mkdir_p("/app-nb");

    let storage = MemFolderStorage::new(fs.clone(), "/picked") as Rc<dyn FolderStorage>;
    let clock =
        Arc::new(TestVaultClock(Arc::new(AtomicI64::new(rt.wall_ms())))) as Arc<dyn VaultClock>;
    let first = DeviceFolderFirstSync::new(
        "/app-nb",
        "/app-state",
        storage,
        "/picked",
        "Telefon",
        Arc::new(fs.clone()) as Arc<dyn VaultFs>,
        clock,
        Rc::clone(&rt) as Rc<dyn SyncRuntime>,
    );
    first.start();
    let mut ok = None;
    assert!(rt.run_until(|| {
        for ev in first.take_events() {
            if let FirstSyncEvent::Finished { ok: done_ok, .. } = ev {
                ok = Some(done_ok);
            }
        }
        ok.is_some()
    }));
    assert_eq!(ok, Some(true));

    let (vault, store) = open_vault(&fs, "/app-nb", "/app-state", rt.wall_ms());
    assert_eq!(
        vault.borrow_mut().read_text("Notatki/Żółw.md").as_deref(),
        Some("Treść z wybranego folderu.\n")
    );

    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.set_folder_opener(Some(mem_folder_opener(fs.clone())));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_device_folder(DeviceFolderSettings {
        address: "/picked".to_owned(),
        name: "Wybrany".to_owned(),
    });

    vault
        .borrow_mut()
        .write_text("Nowy.md", "Z telefonu.\n", ChangeSource::User);
    let prev = sync.last_run().map(|r| (r.number, r.repeats));
    sync.sync_now();
    assert!(rt.run_until(|| {
        sync.state() != "syncing" && sync.last_run().map(|r| (r.number, r.repeats)) != prev
    }));
    assert_eq!(server.log_size(), 0);
    assert_eq!(fs.file("/picked/Nowy.md"), Some(b"Z telefonu.\n".to_vec()));

    // Unlinking stops device-folder sync without removing local files.
    sync.set_device_folder(DeviceFolderSettings::default());
    assert!(!sync.uses_device_folder());
    assert!(vault.borrow_mut().exists("Notatki/Żółw.md"));
}

#[test]
fn shared_folder_stops_sync() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion");
    server.mkdir("Brulion/Podfolder");
    server.mkdir("Inny");

    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, "/vault", "/state", rt.wall_ms());

    let make_cfg = |folder: &str, shared_with: &str| NextcloudSettings {
        enabled: true,
        url: "https://chmura.example.pl".to_owned(),
        user: "jan".to_owned(),
        password: "hasło-źdźbło".to_owned(),
        folder: folder.to_owned(),
        shared_with: shared_with.to_owned(),
        ..NextcloudSettings::default()
    };

    // Helper implementing the same overlap rule as the shell: same folder or nested on same account.
    let folders_overlap = |u1: &str, user1: &str, f1: &str, u2: &str, user2: &str, f2: &str| {
        if !same_nextcloud_account(u1, user1, u2, user2) {
            return false;
        }
        let a = default_folder(f1);
        let b = default_folder(f2);
        a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
    };

    let rows = [
        (
            "same folder",
            "https://chmura.example.pl",
            "jan",
            "Brulion",
            "https://chmura.example.pl",
            "jan",
            "Brulion",
            true,
        ),
        (
            "folder inside",
            "https://chmura.example.pl",
            "jan",
            "Brulion/Podfolder",
            "https://chmura.example.pl",
            "jan",
            "Brulion",
            true,
        ),
        (
            "different folders",
            "https://chmura.example.pl",
            "jan",
            "Brulion",
            "https://chmura.example.pl",
            "jan",
            "Inny",
            false,
        ),
        (
            "different accounts",
            "https://chmura.example.pl",
            "jan",
            "Brulion",
            "https://chmura.example.pl",
            "ania",
            "Brulion",
            false,
        ),
    ];
    for (label, u1, usr1, f1, u2, usr2, f2, expect) in rows {
        assert_eq!(
            folders_overlap(u1, usr1, f1, u2, usr2, f2),
            expect,
            "row {label}"
        );
    }

    let sync = make_sync(&rt, &platform);
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));

    // Shared folder blocks sync and emits FolderSharingFound once.
    let _ = sync.take_events();
    sync.set_nextcloud(make_cfg("Brulion", "/other/Drugi notatnik"));
    assert!(sync.folder_shared());
    assert_eq!(sync.folder_shared_with(), "Drugi notatnik");
    assert!(!sync.active());
    assert_eq!(sync.state(), "error");
    assert_eq!(sync.last_error_code(), "folder-shared");
    let events = sync.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, SyncEvent::FolderSharingFound { .. }))
            .count(),
        1
    );

    // Calling sync_now while shared emits ErrorOccurred and sends zero requests.
    sync.sync_now();
    rt.drain();
    assert_eq!(server.log_size(), 0);
    let events = sync.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SyncEvent::ErrorOccurred { .. }))
    );

    // Changing to an unshared folder unblocks and syncs normally.
    sync.set_nextcloud(make_cfg("Inny", ""));
    assert!(!sync.folder_shared());
    assert!(sync.active());
    let prev = sync.last_run().map(|r| (r.number, r.repeats));
    sync.sync_now();
    assert!(rt.run_until(|| {
        sync.state() != "syncing" && sync.last_run().map(|r| (r.number, r.repeats)) != prev
    }));
    assert!(server.log_size() > 0);

    // Re-sharing warns again.
    let _ = sync.take_events();
    sync.set_nextcloud(make_cfg("Brulion", "/other/Drugi notatnik"));
    let events = sync.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, SyncEvent::FolderSharingFound { .. }))
            .count(),
        1
    );
}

#[test]
fn nextcloud_account_and_remote_helpers() {
    assert_eq!(default_folder(""), "Brulion");
    assert_eq!(default_folder("   "), "Brulion");
    assert_eq!(default_folder("  Notatki/Praca  "), "Notatki/Praca");

    assert!(same_nextcloud_account(
        "https://Chmura.Example.PL/",
        "jan",
        "chmura.example.pl",
        " jan "
    ));
    assert!(!same_nextcloud_account(
        "https://chmura.example.pl",
        "jan",
        "https://chmura.example.pl",
        "ania"
    ));

    let remote = nextcloud_remote("https://chmura.example.pl/", "jan", "Notatki/Żółć");
    assert_eq!(
        nextcloud_remote_folder("https://chmura.example.pl", "jan", &remote),
        "Notatki/Żółć"
    );
    assert_eq!(
        nextcloud_remote_folder("https://other.example.pl", "jan", &remote),
        ""
    );
}

#[test]
fn symlinked_notebook_is_one_notebook() {
    let fs = MemFs::new();
    fs.mkdir_p("/real/Notatnik");
    assert!(fs.symlink("/real/Notatnik", "/link-notatnik"));
    let id_real = Vault::id_for_path(&fs, "/real/Notatnik");
    let id_link = Vault::id_for_path(&fs, "/link-notatnik");
    assert!(!id_real.is_empty());
    assert_eq!(id_real, id_link);
}

#[test]
fn detached_syncs_nothing() {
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
    sync.set_nextcloud(NextcloudSettings {
        enabled: true,
        url: "https://chmura.example.pl".to_owned(),
        user: "jan".to_owned(),
        password: "hasło-źdźbło".to_owned(),
        folder: "Brulion".to_owned(),
        ..NextcloudSettings::default()
    });

    // Detach before the start delay fires -> zero requests even after advancing time.
    sync.detach();
    rt.advance_ms(30_000);
    assert_eq!(server.log_size(), 0);
}
