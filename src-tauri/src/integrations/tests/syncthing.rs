//! Tests for Syncthing daemon status queries and `.stignore` generation helpers.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;
use brulion_sync::syncthing::{
    SyncthingFolder, completion_percent, find_folder_for_path, stignore_template,
    syncthing_default_url,
};

use crate::paths::PersistedSyncthingConfig;
use crate::sync::SyncEventLoop;

use super::super::dto::SyncthingStatusDto;
use super::super::http::ObservingTransport;
use super::super::syncthing::{
    SyncthingFileCounts, query_syncthing_status_with_transport, syncthing_counts_observer,
    vault_has_stignore, write_stignore_to_vault,
};
use super::MockSyncthingTransport;

#[test]
fn syncthing_stignore_generation_guard_and_status_helpers() {
    let dir = tempfile::tempdir().unwrap();
    let vault_str = dir.path().to_string_lossy().into_owned();
    assert!(!vault_has_stignore(Some(&vault_str)));

    let first = write_stignore_to_vault(&vault_str, false).unwrap();
    assert!(first.written);
    assert!(!first.already_existed);
    assert!(vault_has_stignore(Some(&vault_str)));

    let stignore_path = dir.path().join(".stignore");
    let original = fs::read_to_string(&stignore_path).unwrap();
    assert!(original.contains("/.trash"));
    assert!(original.contains(".brulion-tmp-*"));

    // Non-overwrite guard refuses to clobber custom edits.
    fs::write(&stignore_path, "// custom\n").unwrap();
    let skipped = write_stignore_to_vault(&vault_str, false).unwrap();
    assert!(!skipped.written);
    assert!(skipped.already_existed);
    assert_eq!(fs::read_to_string(&stignore_path).unwrap(), "// custom\n");

    // Explicit overwrite replaces with template.
    let replaced = write_stignore_to_vault(&vault_str, true).unwrap();
    assert!(replaced.written);
    assert!(replaced.already_existed);
    assert_eq!(
        fs::read_to_string(&stignore_path).unwrap(),
        stignore_template()
    );

    // Path matching and completion percent helpers.
    let folders = vec![
        SyncthingFolder {
            id: "other".to_owned(),
            label: "Other".to_owned(),
            path: "/home/jan/Documents".to_owned(),
            paused: Some(false),
        },
        SyncthingFolder {
            id: "vault-folder".to_owned(),
            label: "Brulion".to_owned(),
            path: "~/Documents/Brulion".to_owned(),
            paused: Some(false),
        },
    ];
    let matched = find_folder_for_path(&folders, "/home/jan/Documents/Brulion", "/home/jan")
        .expect("matching folder");
    assert_eq!(matched.id, "vault-folder");
    assert!((completion_percent(2_500, 10_000) - 75.0).abs() < f64::EPSILON);

    // End-to-end SyncthingClient status + auto-folder-detection + file counts capture.
    let lp = SyncEventLoop::new();
    let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
    let mock_inner: Rc<dyn HttpTransport> = Rc::new(MockSyncthingTransport {
        vault_path: vault_str.clone(),
    });
    let transport: Rc<dyn HttpTransport> = Rc::new(ObservingTransport {
        inner: mock_inner,
        observer: syncthing_counts_observer(Rc::clone(&counts)),
    });
    let cfg = PersistedSyncthingConfig {
        api_url: syncthing_default_url(),
        api_key: "test-key".to_owned(),
        folder_id: String::new(),
    };
    let status =
        query_syncthing_status_with_transport(&cfg, Some(&vault_str), transport, &lp, &counts);
    assert!(status.ok, "{status:?}");
    assert_eq!(status.state, "syncing");
    assert_eq!(status.folder_id, "brulion-notes");
    assert_eq!(status.folder_label, "Brulion Notes");
    assert!((status.completion_percent - 75.0).abs() < f64::EPSILON);
    assert_eq!(status.need_files, 3);
    assert_eq!(status.global_files, 42);
    assert_eq!(status.need_bytes, 2_500);
    assert_eq!(status.global_bytes, 10_000);
    assert_eq!(status.connected_devices, 2);
    assert_eq!(status.errors, 0);
}

// ---------------------------------------------------------------------------------------
// Syncthing
// ---------------------------------------------------------------------------------------

type Responder = Box<dyn Fn(&str) -> (i32, String)>;

struct ScriptedTransport {
    respond: Responder,
    urls: Rc<RefCell<Vec<String>>>,
}

impl HttpTransport for ScriptedTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        self.urls.borrow_mut().push(request.url.clone());
        let (status, body) = (self.respond)(&request.url);
        done(TransportResponse {
            status,
            body: body.into_bytes(),
            ..TransportResponse::default()
        });
    }
}

fn syncthing_status_with(
    cfg: &PersistedSyncthingConfig,
    vault_root: Option<&str>,
    respond: Responder,
) -> (SyncthingStatusDto, Vec<String>) {
    let lp = SyncEventLoop::new();
    let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
    let urls = Rc::new(RefCell::new(Vec::new()));
    let inner: Rc<dyn HttpTransport> = Rc::new(ScriptedTransport {
        respond,
        urls: Rc::clone(&urls),
    });
    let transport: Rc<dyn HttpTransport> = Rc::new(ObservingTransport {
        inner,
        observer: syncthing_counts_observer(Rc::clone(&counts)),
    });
    let status = query_syncthing_status_with_transport(cfg, vault_root, transport, &lp, &counts);
    let urls = urls.borrow().clone();
    (status, urls)
}

#[test]
fn syncthing_counts_observer_reads_only_successful_db_status_answers() {
    let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
    let observe = syncthing_counts_observer(Rc::clone(&counts));
    let resp = |status: i32, body: &str| TransportResponse {
        status,
        body: body.as_bytes().to_vec(),
        ..TransportResponse::default()
    };
    let body = r#"{"needFiles": 7, "globalFiles": 99}"#;
    observe(
        "http://127.0.0.1:8384/rest/system/connections",
        &resp(200, body),
    );
    observe(
        "http://127.0.0.1:8384/rest/db/status?folder=a",
        &resp(500, body),
    );
    observe(
        "http://127.0.0.1:8384/rest/db/status?folder=a",
        &resp(199, body),
    );
    assert_eq!(counts.borrow().need_files, 0);
    assert_eq!(counts.borrow().global_files, 0);
    observe(
        "http://127.0.0.1:8384/rest/db/status?folder=a",
        &resp(200, body),
    );
    assert_eq!(
        (counts.borrow().need_files, counts.borrow().global_files),
        (7, 99)
    );
    // Malformed JSON keeps the last counts; missing or negative fields count as 0.
    observe(
        "http://127.0.0.1:8384/rest/db/status?folder=a",
        &resp(200, "<html>błąd"),
    );
    assert_eq!(
        (counts.borrow().need_files, counts.borrow().global_files),
        (7, 99)
    );
    observe(
        "http://127.0.0.1:8384/rest/db/status?folder=a",
        &resp(299, r#"{"needFiles": -4, "globalFiles": "dużo"}"#),
    );
    assert_eq!(
        (counts.borrow().need_files, counts.borrow().global_files),
        (0, 0)
    );
}

#[test]
fn syncthing_status_with_a_bad_url_is_offline_without_requests() {
    let cfg = PersistedSyncthingConfig {
        api_url: "ftp://nas.local".to_owned(),
        api_key: "k".to_owned(),
        folder_id: "notatki-ż".to_owned(),
    };
    let (status, urls) =
        syncthing_status_with(&cfg, Some("/tmp"), Box::new(|_| (200, "{}".to_owned())));
    assert!(urls.is_empty());
    assert!(!status.ok);
    assert_eq!(status.state, "offline");
    assert_eq!(status.folder_id, "notatki-ż");
    assert!(
        status.message.starts_with("Unsupported URL scheme"),
        "{}",
        status.message
    );
}

#[test]
fn syncthing_status_of_an_unreachable_daemon_is_offline() {
    let cfg = PersistedSyncthingConfig {
        api_url: "http://127.0.0.1:8384".to_owned(),
        api_key: "k".to_owned(),
        folder_id: "notatki".to_owned(),
    };
    let (status, _) = syncthing_status_with(&cfg, None, Box::new(|_| (0, String::new())));
    assert!(!status.ok, "{status:?}");
    assert_eq!(status.state, "offline");
    assert_eq!(status.folder_id, "notatki");
    assert!(!status.message.is_empty());
    assert_eq!(
        (
            status.need_files,
            status.global_files,
            status.connected_devices
        ),
        (0, 0, 0)
    );
}

#[test]
fn syncthing_status_with_a_configured_folder_skips_the_lookup_and_clamps_counts() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("Dokumenty").join("Notatki źdźbło");
    fs::create_dir_all(&vault).unwrap();
    let vault_str = vault.to_string_lossy().into_owned();
    let cfg = PersistedSyncthingConfig {
        api_url: "http://127.0.0.1:8384".to_owned(),
        api_key: " klucz ".to_owned(),
        folder_id: "  notatki-ąę  ".to_owned(),
    };
    let (status, urls) = syncthing_status_with(
        &cfg,
        Some(&vault_str),
        Box::new(|url| {
            if url.contains("/rest/db/status") {
                (
                    200,
                    r#"{"state":"idle","needFiles":0,"globalFiles":12,"needBytes":-5,"globalBytes":4096,"errors":-2,"pullErrors":0}"#
                        .to_owned(),
                )
            } else if url.contains("/rest/system/connections") {
                (200, r#"{"connections":{}}"#.to_owned())
            } else {
                (404, String::new())
            }
        }),
    );
    assert!(
        urls.iter().all(|u| !u.contains("/rest/config/folders")),
        "a configured folder needs no lookup: {urls:?}"
    );
    assert!(status.ok, "{status:?}");
    assert_eq!(status.folder_id, "notatki-ąę");
    assert_eq!(status.state, "idle");
    assert_eq!(status.need_bytes, 0);
    assert_eq!(status.global_bytes, 4096);
    assert_eq!(status.errors, 0);
    assert_eq!(status.global_files, 12);
    assert_eq!(status.connected_devices, 0);
    assert!(
        status
            .message
            .starts_with("Folder 'notatki-ąę': idle (100.0% in sync"),
        "{}",
        status.message
    );
}

#[test]
fn syncthing_status_without_a_matching_folder_reports_the_daemon_only() {
    let dir = tempfile::tempdir().unwrap();
    let vault_str = dir
        .path()
        .join("Notatki żółwia")
        .to_string_lossy()
        .into_owned();
    let cfg = PersistedSyncthingConfig {
        api_url: "http://127.0.0.1:8384".to_owned(),
        api_key: "k".to_owned(),
        folder_id: String::new(),
    };
    let (status, urls) = syncthing_status_with(
        &cfg,
        Some(&vault_str),
        Box::new(|url| {
            if url.contains("/rest/config/folders") {
                (
                    200,
                    r#"[{"id":"inny","label":"Inny","path":"/gdzie/indziej"}]"#.to_owned(),
                )
            } else if url.contains("/rest/system/connections") {
                (
                    200,
                    r#"{"connections":{"A":{"connected":true}}}"#.to_owned(),
                )
            } else if url.contains("/rest/system/ping") || url.contains("/rest/system/status") {
                (200, r#"{"ping":"pong"}"#.to_owned())
            } else {
                (404, String::new())
            }
        }),
    );
    assert!(
        urls.iter().any(|u| u.contains("/rest/config/folders")),
        "{urls:?}"
    );
    assert!(status.ok, "{status:?}");
    assert_eq!(status.state, "idle");
    assert_eq!(status.folder_id, "");
    assert_eq!(status.folder_label, "");
    assert_eq!(status.connected_devices, 1);
    assert_eq!(
        status.message,
        "Syncthing daemon reachable (1 connected peer(s); no matching folder detected)"
    );
}

#[test]
fn stignore_helpers_refuse_missing_vaults() {
    assert!(!vault_has_stignore(None));
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("brak-zeszytu-ąę");
    let missing_str = missing.to_string_lossy().into_owned();
    assert!(!vault_has_stignore(Some(&missing_str)));
    assert!(write_stignore_to_vault(&missing_str, true).is_err());
    assert!(!missing.exists());

    // A Polish vault path works and leaves no temporary file behind.
    let vault = dir.path().join("Zeszyt żółwia");
    fs::create_dir_all(&vault).unwrap();
    let vault_str = vault.to_string_lossy().into_owned();
    let written = write_stignore_to_vault(&vault_str, false).unwrap();
    assert!(written.written && !written.already_existed);
    assert!(
        written.path.ends_with("Zeszyt żółwia/.stignore"),
        "{}",
        written.path
    );
    let names: Vec<String> = fs::read_dir(&vault)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec![".stignore".to_owned()]);
    // A directory named .stignore is not a file.
    let other = dir.path().join("inny");
    fs::create_dir_all(other.join(".stignore")).unwrap();
    assert!(!vault_has_stignore(Some(&other.to_string_lossy())));
}
