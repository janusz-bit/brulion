//! tst_sync_syncthing: `SyncthingClient` against a fake REST API; folder/path helpers; the
//! .stignore template.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;
use brulion_sync::syncthing::*;
use common::engine::EventLoop;
use common::webdav::{Mono, await_};
use unicode_normalization::UnicodeNormalization;

const FOLDERS: &str = r#"[
{"id":"notatki-1","label":"Notatki","path":"/home/jan/Sync/Notatki","type":"sendreceive","paused":false},
{"id":"sync","label":"Sync","path":"~/Sync/","type":"sendreceive"},
{"id":"android","label":"","path":"/storage/emulated/0/Brulion"},
{"label":"bez id","path":"/x"}
]"#;

fn json(body: &str, status: i32) -> TransportResponse {
    TransportResponse::with_headers(
        status,
        body.as_bytes(),
        &[("content-type", "application/json")],
    )
}

/// A request as the fake saw it: its URL and headers.
type Seen = (String, Vec<(String, String)>);

/// A fake Syncthing REST API (API key "klucz").
struct FakeSyncthing {
    lp: Rc<EventLoop>,
    api_key: String,
    down: Cell<bool>,
    requests: RefCell<Vec<Seen>>,
}

impl FakeSyncthing {
    fn new(lp: &Rc<EventLoop>) -> Rc<Self> {
        Rc::new(Self {
            lp: Rc::clone(lp),
            api_key: "klucz".to_owned(),
            down: Cell::new(false),
            requests: RefCell::new(Vec::new()),
        })
    }

    fn handle(&self, request: &TransportRequest) -> TransportResponse {
        if self.down.get() {
            return TransportResponse {
                network_error: "Connection refused".to_owned(),
                ..TransportResponse::default()
            };
        }
        if request.header("x-api-key") != self.api_key {
            return json(r#"{"error":"Forbidden"}"#, 403);
        }
        let (path, query) = request
            .url
            .split_once("://")
            .map_or(request.url.as_str(), |(_, rest)| rest)
            .split_once('/')
            .map_or(("", ""), |(_, rest)| {
                rest.split_once('?').unwrap_or((rest, ""))
            });
        let path = format!("/{path}");
        match path.as_str() {
            "/rest/system/ping" => json(r#"{"ping":"pong"}"#, 200),
            "/rest/config/folders" => json(FOLDERS, 200),
            "/rest/system/connections" => json(
                r#"{"total":{},"connections":{"AAA":{"connected":true},"BBB":{"connected":false},"CCC":{"connected":true}}}"#,
                200,
            ),
            "/rest/db/status" => {
                let folder = query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("folder="))
                    .map(brulion_qurl::from_percent_encoding)
                    .unwrap_or_default();
                match folder.as_str() {
                    "notatki-1" => json(
                        r#"{"state":"syncing","needBytes":250,"globalBytes":1000,"errors":1,"pullErrors":2}"#,
                        200,
                    ),
                    "idle" => json(
                        r#"{"state":"idle","needBytes":0,"globalBytes":0,"errors":0}"#,
                        200,
                    ),
                    // Garbage: values outside every integer range, negative counts.
                    "ogromny" => json(
                        r#"{"state":"syncing","needBytes":1e30,"globalBytes":1e300,"errors":1e20,"pullErrors":-5}"#,
                        200,
                    ),
                    "zażółć" => json(
                        r#"{"state":"scanning","needBytes":0,"globalBytes":10}"#,
                        200,
                    ),
                    _ => json(r#"{"error":"no such folder"}"#, 404),
                }
            }
            _ => json("{}", 404),
        }
    }
}

impl HttpTransport for FakeSyncthing {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        self.requests
            .borrow_mut()
            .push((request.url.clone(), request.headers.clone()));
        let response = self.handle(&request);
        self.lp.push(Box::new(move || done(response)));
    }
}

fn client(lp: &Rc<EventLoop>, fake: &Rc<FakeSyncthing>, key: &str, url: &str) -> SyncthingClient {
    SyncthingClient::new(
        key,
        Some(Rc::clone(fake) as Rc<dyn HttpTransport>),
        url,
        lp.post(),
        Mono::default().now_fn(),
    )
}

fn header(headers: &[(String, String)], name: &str) -> String {
    headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

fn folder(path: &str, id: &str) -> SyncthingFolder {
    SyncthingFolder {
        id: if id.is_empty() { path } else { id }.to_owned(),
        label: id.to_owned(),
        path: path.to_owned(),
        paused: None,
    }
}

#[test]
fn uses_the_default_url_and_sends_the_api_key() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "");
    assert_eq!(c.url(), "http://127.0.0.1:8384");
    assert!(await_(&lp, |cb| c.ping(cb)));
    let requests = fake.requests.borrow();
    assert_eq!(requests[0].0, "http://127.0.0.1:8384/rest/system/ping");
    assert_eq!(header(&requests[0].1, "x-api-key"), "klucz");
    assert_eq!(header(&requests[0].1, "accept"), "application/json");
}

#[test]
fn lists_folders() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "http://127.0.0.1:8384/");
    let r = await_(&lp, |cb| c.folders(cb));
    assert!(!r.error.is_error());
    let expected = [
        SyncthingFolder {
            id: "notatki-1".to_owned(),
            label: "Notatki".to_owned(),
            path: "/home/jan/Sync/Notatki".to_owned(),
            paused: Some(false),
        },
        SyncthingFolder {
            id: "sync".to_owned(),
            label: "Sync".to_owned(),
            path: "~/Sync/".to_owned(),
            paused: None,
        },
        SyncthingFolder {
            id: "android".to_owned(),
            label: "android".to_owned(),
            path: "/storage/emulated/0/Brulion".to_owned(),
            paused: None,
        },
    ];
    assert_eq!(r.folders, expected);
}

#[test]
fn counts_connected_devices() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "");
    let r = await_(&lp, |cb| c.connections(cb));
    assert_eq!(r.connected, 2);
    assert!(!r.error.is_error());
}

#[test]
fn folder_status_with_completion_and_summed_errors() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "");
    let s = await_(&lp, |cb| c.status("notatki-1", cb));
    let expected = SyncthingStatus {
        state: "syncing".to_owned(),
        need_bytes: 250,
        global_bytes: 1000,
        completion: 75.0,
        errors: 3,
        folder_id: "notatki-1".to_owned(),
        connected: Some(2),
        error: String::new(),
    };
    assert_eq!(s, expected);
    assert_eq!(await_(&lp, |cb| c.status("idle", cb)).completion, 100.0);
}

#[test]
fn out_of_range_numbers_are_clamped() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "");
    let s = await_(&lp, |cb| c.status("ogromny", cb));
    assert_eq!(s.state, "syncing");
    assert_eq!(s.need_bytes, i64::MAX);
    assert_eq!(s.global_bytes, i64::MAX);
    assert_eq!(s.errors, i32::MAX);
    assert!((0.0..=100.0).contains(&s.completion));
}

#[test]
fn folder_ids_are_encoded() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "");
    let s = await_(&lp, |cb| c.status("zażółć", cb));
    assert_eq!(s.state, "scanning");
    assert_eq!(s.completion, 100.0);
    let requests = fake.requests.borrow();
    let wanted = "folder=za%C5%BC%C3%B3%C5%82%C4%87";
    assert!(
        requests.last().is_some_and(|r| r.0.contains(wanted))
            || requests.first().is_some_and(|r| r.0.contains(wanted))
    );
}

#[test]
fn uses_the_configured_folder_without_an_id() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "");
    c.set_folder_id("notatki-1");
    assert_eq!(c.folder_id(), "notatki-1");
    assert_eq!(await_(&lp, |cb| c.status("", cb)).state, "syncing");
}

#[test]
fn without_a_folder_reports_daemon_reachability() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "");
    let expected = SyncthingStatus {
        state: "idle".to_owned(),
        completion: 100.0,
        connected: Some(2),
        ..SyncthingStatus::default()
    };
    assert_eq!(await_(&lp, |cb| c.status("", cb)), expected);
}

#[test]
fn every_failure_maps_to_offline() {
    let lp = EventLoop::new();
    let down_fake = FakeSyncthing::new(&lp);
    down_fake.down.set(true);
    let down = client(&lp, &down_fake, "klucz", "");
    assert_eq!(
        await_(&lp, |cb| down.status("notatki-1", cb)).state,
        "offline"
    );
    let daemon = await_(&lp, |cb| down.status("", cb));
    assert_eq!(daemon.state, "offline");
    assert!(daemon.connected.is_none());
    assert_eq!(daemon.error, "unreachable");
    assert!(!await_(&lp, |cb| down.ping(cb)));

    let fake = FakeSyncthing::new(&lp);
    let wrong_key = client(&lp, &fake, "zły", "");
    let st = await_(&lp, |cb| wrong_key.status("notatki-1", cb));
    assert_eq!(st.state, "offline");
    assert!(st.error.contains("403"));
    assert!(st.error.contains("API key"));
    let unknown = client(&lp, &fake, "klucz", "");
    assert_eq!(
        await_(&lp, |cb| unknown.status("nie-ma", cb)).state,
        "offline"
    );
}

#[test]
fn folders_fails_when_unreachable_or_unauthorised() {
    let lp = EventLoop::new();
    let down_fake = FakeSyncthing::new(&lp);
    down_fake.down.set(true);
    let down = client(&lp, &down_fake, "klucz", "");
    let unreachable = await_(&lp, |cb| down.folders(cb));
    assert!(unreachable.error.is_error());
    assert_eq!(unreachable.error.status, 0);
    assert!(unreachable.error.message.contains("not reachable"));
    let fake = FakeSyncthing::new(&lp);
    let wrong = client(&lp, &fake, "x", "");
    let forbidden = await_(&lp, |cb| wrong.folders(cb));
    assert_eq!(forbidden.error.status, 403);
}

/// Answers every request with a page of HTML.
struct HtmlTransport {
    lp: Rc<EventLoop>,
}

impl HttpTransport for HtmlTransport {
    fn send(&self, _request: TransportRequest, done: Callback<TransportResponse>) {
        self.lp.push(Box::new(move || {
            done(TransportResponse::with_status(200, b"<html>"))
        }));
    }
}

#[test]
fn rejects_invalid_json() {
    let lp = EventLoop::new();
    let transport: Rc<dyn HttpTransport> = Rc::new(HtmlTransport { lp: Rc::clone(&lp) });
    let c = SyncthingClient::new(
        "k",
        Some(transport),
        "",
        lp.post(),
        Mono::default().now_fn(),
    );
    let r = await_(&lp, |cb| c.folders(cb));
    assert!(r.error.message.contains("invalid JSON"));
}

#[test]
fn finds_the_folder_containing_a_path() {
    let lp = EventLoop::new();
    let fake = FakeSyncthing::new(&lp);
    let c = client(&lp, &fake, "klucz", "");
    let find = |path: &str| await_(&lp, |cb| c.find_folder_for_path(path, cb)).0;
    assert_eq!(
        find("/home/jan/Sync/Notatki/journals")
            .expect("a folder")
            .id,
        "notatki-1"
    );
    assert_eq!(find("/home/jan/Sync/Inne").expect("a folder").id, "sync");
    assert_eq!(
        find("/storage/emulated/0/Brulion/").expect("a folder").id,
        "android"
    );
    assert!(find("/home/jan/Dokumenty").is_none());
}

// --- pure helpers

#[test]
fn normalizes_fs_paths() {
    assert_eq!(
        normalize_fs_path("/home/jan/Sync//Notatki/", ""),
        "/home/jan/Sync/Notatki"
    );
    assert_eq!(normalize_fs_path("~/Sync", "/home/jan/"), "/home/jan/Sync");
    assert_eq!(normalize_fs_path("~", "/home/jan"), "/home/jan");
    assert_eq!(
        normalize_fs_path("C:\\Users\\Jan\\Notatki\\", ""),
        "c:/Users/Jan/Notatki"
    );
    assert_eq!(normalize_fs_path("/", ""), "/");
    assert_eq!(normalize_fs_path("~/x", ""), "~/x");
    let nfd: String = "/Zażół".nfd().collect();
    assert_eq!(normalize_fs_path(&nfd, ""), "/Zażół");
}

#[test]
fn guesses_the_home() {
    assert_eq!(guess_home("/home/jan/Sync").as_deref(), Some("/home/jan"));
    assert_eq!(guess_home("/Users/ania/x").as_deref(), Some("/Users/ania"));
    assert_eq!(guess_home("/root").as_deref(), Some("/root"));
    assert_eq!(
        guess_home("/data/data/pl.brulion/files").as_deref(),
        Some("/data/data/pl.brulion")
    );
    assert_eq!(
        guess_home("C:\\Users\\Łucja\\Notatki").as_deref(),
        Some("C:/Users/Łucja")
    );
    assert!(guess_home("/storage/emulated/0/x").is_none());
    assert!(guess_home("/rooted").is_none());
}

#[test]
fn find_folder_prefers_the_longest_prefix_and_respects_segments() {
    let folders = [
        folder("/data", ""),
        folder("/data/notes", ""),
        folder("/data/notes-old", ""),
    ];
    let path = |p: &str| find_folder_for_path(&folders, p, "").map(|f| f.path);
    assert_eq!(path("/data/notes/a.md").as_deref(), Some("/data/notes"));
    assert_eq!(path("/data/notes-old").as_deref(), Some("/data/notes-old"));
    assert_eq!(path("/data/notesy").as_deref(), Some("/data"));
    assert!(path("/other").is_none());
    assert!(find_folder_for_path(&[], "/data", "").is_none());
    assert_eq!(
        find_folder_for_path(&[folder("/", "")], "/cokolwiek", "")
            .map(|f| f.path)
            .as_deref(),
        Some("/")
    );
}

#[test]
fn find_folder_is_case_insensitive_on_windows_and_expands_home() {
    assert!(
        find_folder_for_path(
            &[folder("C:\\Users\\Jan\\Sync", "")],
            "c:/users/jan/sync/Notatki",
            ""
        )
        .is_some()
    );
    // POSIX: case matters.
    assert!(find_folder_for_path(&[folder("/Home/Jan", "")], "/home/jan/x", "").is_none());
    assert!(
        find_folder_for_path(&[folder("~/Notatki", "")], "/srv/x/Notatki/a", "/srv/x").is_some()
    );
    assert!(
        find_folder_for_path(
            &[folder("~/Notatki", "")],
            "/storage/emulated/0/Notatki",
            ""
        )
        .is_none()
    );
}

#[test]
fn completion_percent_rounds_down_to_one_decimal() {
    assert_eq!(completion_percent(0, 0), 100.0);
    assert_eq!(completion_percent(5, 0), 0.0);
    assert_eq!(completion_percent(1, 3), 66.6);
    assert_eq!(completion_percent(10, 5), 0.0);
    assert_eq!(completion_percent(250, 1000), 75.0);
}

#[test]
fn the_stignore_template() {
    let template = stignore_template();
    let lines: Vec<&str> = template.split('\n').collect();
    for pattern in [
        "/.trash",
        "/.brulion/state",
        "/.brulion/ext-approvals.json",
        "/.brulion/extensions",
        "/.brulion/chats",
        "(?d).DS_Store",
        "(?d)Thumbs.db",
        "/.obsidian/workspace*.json",
        "/logseq/bak",
        "/logseq/.recycle",
        "*.tmp",
        "(?d).brulion-tmp-*",
    ] {
        assert!(lines.contains(&pattern), "{pattern}");
    }
    let mut polish_comment = false;
    for line in &lines {
        assert_eq!(*line, line.trim_end());
        polish_comment = polish_comment || (line.starts_with("// ") && line.contains("notatk"));
    }
    assert!(polish_comment);
    assert!(template.contains("każde urządzenie"));
    assert!(template.contains("Tailscale/ACP"));
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// A normalised path is normal: normalising it again changes nothing.
        #[test]
        fn normalizing_a_path_twice_is_normalizing_it_once(path in "[a-zA-Z0-9/\\\\~:._ąęłóśżźćń-]{0,30}") {
            let once = normalize_fs_path(&path, "");
            prop_assert_eq!(normalize_fs_path(&once, ""), once);
        }

        /// Whatever the byte counts the REST API gives, a folder is 0 to 100 % in sync.
        #[test]
        fn a_completion_is_a_percentage(need in 0i64..i64::MAX, global in 0i64..i64::MAX) {
            let pct = completion_percent(need, global);
            prop_assert!((0.0..=100.0).contains(&pct));
        }

        /// The folder found for a path contains it, whatever the other folders are.
        #[test]
        fn the_folder_found_contains_the_path(
            dirs in proptest::collection::vec("(/[a-z]{1,4}){1,3}", 1..5),
            sub in "(/[a-z]{1,4}){0,3}",
        ) {
            let folders: Vec<SyncthingFolder> = dirs.iter().map(|d| folder(d, "")).collect();
            let target = format!("{}{sub}", dirs[0]);
            let found = find_folder_for_path(&folders, &target, "").expect("the first folder contains it");
            let inside = target == found.path || target.starts_with(&format!("{}/", found.path));
            prop_assert!(inside);
            // (The longest one wins.)
            prop_assert!(found.path.len() >= dirs[0].len());
        }
    }
}
