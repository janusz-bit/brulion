//! tst_sync_webdav: the WebDAV client against the in-memory server (listing, transfers,
//! preconditions, errors, timeouts), its instrumentation and its streamed transfers. The C++
//! file's twelve `NetworkHttpTransport…` rows (Qt's network stack against a local HTTP server)
//! belong to the host, not to the core: `redirectsStayWithTheSameServer` and
//! `theBodyLimitHasADefault` — the pure parts of that transport — are ported, and
//! `webDavClientOverTheNetworkTransport` runs over the host's `Http` trait
//! ([`brulion_sync::http::HostTransport`]).

mod common;

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::rc::Rc;

use brulion_host::{Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, RequestId};
use brulion_log::Level;
use brulion_sync::http::{
    HostTransport, HttpAbort, HttpTransport, TransportRequest, TransportResponse, body_limit,
    is_same_server,
};
use brulion_sync::webdavclient::WebDavClient;
use brulion_sync::*;
use common::engine::{EventLoop, FOLDER};
use common::fakeserver::{FakeOptions, FakeWebDavServer, no_response, status};
use common::webdav::{Mono, Setup, await_, client_for};
use unicode_normalization::UnicodeNormalization;

const EIGHT: i64 = 1_791_964_800_000; // 2026-10-14 08:00:00 UTC
const MEBIBYTE: i64 = 1024 * 1024;

fn sized(size: i64) -> GetOptions {
    GetOptions {
        size: Some(size),
        sink: None,
    }
}

fn listing(result: &ListResult) -> Vec<String> {
    result
        .entries
        .iter()
        .map(|e| format!("{}{}", if e.is_dir { "dir:" } else { "file:" }, e.path))
        .collect()
}

fn request_paths(requests: &[common::fakeserver::LoggedRequest]) -> Vec<String> {
    requests.iter().map(|r| r.path.clone()).collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn no_options() -> PutOptions {
    PutOptions::default()
}

// ---------------------------------------------------------------------------------------------
// Doubles

/// What a [`FixedTransport`] saw of a request.
#[derive(Debug, Clone)]
struct Seen {
    timeout_ms: i32,
    max_body_bytes: i64,
}

/// A transport that answers every request with a fixed response (optionally synchronously).
struct FixedTransport {
    lp: Rc<EventLoop>,
    answer: RefCell<TransportResponse>,
    synchronous: Cell<bool>,
    requests: RefCell<Vec<Seen>>,
}

impl FixedTransport {
    fn new(lp: &Rc<EventLoop>, answer: TransportResponse) -> Rc<Self> {
        Rc::new(Self {
            lp: Rc::clone(lp),
            answer: RefCell::new(answer),
            synchronous: Cell::new(false),
            requests: RefCell::new(Vec::new()),
        })
    }
}

impl HttpTransport for FixedTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        self.requests.borrow_mut().push(Seen {
            timeout_ms: request.timeout_ms,
            max_body_bytes: request.max_body_bytes,
        });
        let answer = self.answer.borrow().clone();
        if self.synchronous.get() {
            done(answer);
        } else {
            self.lp.push(Box::new(move || done(answer)));
        }
    }
}

fn plain_client(lp: &Rc<EventLoop>, transport: &Rc<dyn HttpTransport>, base: &str) -> WebDavClient {
    WebDavClient::new(
        base,
        "a",
        "b",
        Some(Rc::clone(transport)),
        lp.post(),
        Mono::default().now_fn(),
    )
}

fn answer(status: i32, body: &str) -> TransportResponse {
    TransportResponse::with_status(status, body.as_bytes())
}

/// A device of `size` bytes of a fixed pattern that counts how it is read.
struct CountingDevice {
    size: i64,
    pos: i64,
    largest_read: Rc<Cell<usize>>,
    handed_out: Rc<Cell<i64>>,
}

fn byte_at(at: i64) -> u8 {
    ((at * 7919 + 13) & 0xff) as u8
}

fn pattern(size: i64) -> Vec<u8> {
    (0..size).map(byte_at).collect()
}

impl CountingDevice {
    fn new(size: i64) -> Self {
        Self {
            size,
            pos: 0,
            largest_read: Rc::new(Cell::new(0)),
            handed_out: Rc::new(Cell::new(0)),
        }
    }
}

impl Read for CountingDevice {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.largest_read
            .set(self.largest_read.get().max(buf.len()));
        let n = (buf.len() as i64).min(self.size - self.pos).max(0) as usize;
        for (i, slot) in buf.iter_mut().take(n).enumerate() {
            *slot = byte_at(self.pos + i as i64);
        }
        self.pos += n as i64;
        self.handed_out.set(self.handed_out.get() + n as i64);
        Ok(n)
    }
}

// ---------------------------------------------------------------------------------------------
// test()

#[test]
fn test_succeeds_with_depth_zero() {
    let s = Setup::new();
    let r = s.run(|cb| s.client.test(cb));
    assert!(r.ok);
    assert!(!r.error.is_error());
    let propfinds = s.server.requests("PROPFIND");
    assert_eq!(propfinds.len(), 1);
    assert_eq!(propfinds[0].header("depth"), "0");
    assert_eq!(propfinds[0].path, "/remote.php/dav/files/jan/Notatki");
}

#[test]
fn test_reports_wrong_credentials() {
    let s = Setup::new();
    let bad = client_for(&s.lp, &s.server, &s.mono, FOLDER, "jan", "złe-hasło");
    let r = s.run(|cb| bad.test(cb));
    assert!(!r.ok);
    assert!(r.error.is(WebDavErrorCode::Auth));
    assert_eq!(r.error.status, 401);
}

#[test]
fn test_reports_forbidden_and_not_found() {
    let s = Setup::new();
    s.server.add_hook(Rc::new(
        |_: &TransportRequest, _: &str| -> Option<TransportResponse> { Some(status(403)) },
    ));
    let forbidden = s.run(|cb| s.client.test(cb));
    assert!(forbidden.error.is(WebDavErrorCode::Forbidden));
    assert_eq!(forbidden.error.status, 403);

    let other = FakeWebDavServer::new(&s.lp);
    let missing = client_for(
        &s.lp,
        &other,
        &s.mono,
        "Brak",
        "jan",
        &other.options.password,
    );
    let not_found = s.run(|cb| missing.test(cb));
    assert!(not_found.error.is(WebDavErrorCode::NotFound));
    assert_eq!(not_found.error.status, 404);
}

#[test]
fn test_reports_network_failures() {
    let lp = EventLoop::new();
    let transport = FixedTransport::new(
        &lp,
        TransportResponse {
            network_error: "Connection refused".to_owned(),
            ..TransportResponse::default()
        },
    );
    let t: Rc<dyn HttpTransport> = transport;
    let c = plain_client(&lp, &t, "https://h/dav");
    let r = await_(&lp, |cb| c.test(cb));
    assert!(!r.ok);
    assert!(r.error.is(WebDavErrorCode::Network));
    assert_eq!(r.error.status, 0);
    assert!(r.error.message.contains("Connection refused"));
    assert!(r.error.is_fatal());
}

#[test]
fn test_reports_html_login_pages_as_parse_errors() {
    let lp = EventLoop::new();
    let t: Rc<dyn HttpTransport> = FixedTransport::new(&lp, answer(207, "<html>login</html>"));
    let c = plain_client(&lp, &t, "https://h/dav");
    let r = await_(&lp, |cb| c.test(cb));
    assert!(r.error.is(WebDavErrorCode::Parse));
}

#[test]
fn sends_authorization_and_x_requested_with() {
    let s = Setup::new();
    s.run(|cb| s.client.test(cb));
    let request = s.server.requests("").remove(0);
    assert_eq!(
        request.header("authorization"),
        basic_auth("jan", "hasło-źdźbło")
    );
    assert!(request.header("authorization").starts_with("Basic "));
    assert_eq!(request.header("x-requested-with"), "XMLHttpRequest");
}

#[test]
fn callbacks_never_run_inside_the_call() {
    let lp = EventLoop::new();
    let transport = FixedTransport::new(&lp, answer(207, "<d:multistatus xmlns:d=\"DAV:\"/>"));
    transport.synchronous.set(true);
    let t: Rc<dyn HttpTransport> = transport;
    let c = plain_client(&lp, &t, "https://h/dav");
    let called = Rc::new(Cell::new(false));
    let ok = Rc::new(Cell::new(false));
    let (c1, o1) = (Rc::clone(&called), Rc::clone(&ok));
    c.test(Box::new(move |r| {
        c1.set(true);
        o1.set(r.ok);
    }));
    assert!(!called.get());
    assert!(lp.run_until(|| called.get()));
    assert!(ok.get());
    // Errors detected before any request are delivered later too.
    let failed = Rc::new(Cell::new(false));
    let f1 = Rc::clone(&failed);
    c.put(
        "",
        b"x".to_vec(),
        no_options(),
        Box::new(move |r| f1.set(r.error.is_error())),
    );
    assert!(!failed.get());
    assert!(lp.run_until(|| failed.get()));
}

#[test]
fn callbacks_are_dropped_when_the_client_is_gone() {
    let s = Setup::new();
    s.server.set_latency("PROPFIND", 3);
    let client = client_for(
        &s.lp,
        &s.server,
        &s.mono,
        FOLDER,
        "jan",
        &s.server.options.password,
    );
    let called = Rc::new(Cell::new(false));
    let c1 = Rc::clone(&called);
    client.test(Box::new(move |_| c1.set(true)));
    drop(client);
    s.lp.run_all();
    assert!(!called.get());
}

// ---------------------------------------------------------------------------------------------
// list()

#[test]
fn lists_recursively_with_depth_one() {
    let s = Setup::new();
    s.server.put_text("Notatki/Strona.md", "abc");
    s.server
        .put_text("Notatki/journals/2026-10-14.md", "dziennik");
    s.server
        .put_text("Notatki/Zażółć gęślą jaźń/notatka #1?.md", "ą");
    s.server.put_text("Notatki/a/b/c/głęboko.md", "x");
    let r = s.run(|cb| s.client.list(ListOptions::default(), cb));
    assert!(!r.error.is_error());
    assert_eq!(
        listing(&r),
        strings(&[
            "file:Strona.md",
            "dir:Zażółć gęślą jaźń",
            "file:Zażółć gęślą jaźń/notatka #1?.md",
            "dir:a",
            "dir:a/b",
            "dir:a/b/c",
            "file:a/b/c/głęboko.md",
            "dir:journals",
            "file:journals/2026-10-14.md",
        ])
    );
    for request in s.server.requests("PROPFIND") {
        assert_eq!(request.header("depth"), "1");
    }
    assert_eq!(
        r.entries[0],
        RemoteEntry {
            path: "Strona.md".to_owned(),
            is_dir: false,
            etag: s.server.etag("Notatki/Strona.md"),
            mtime: EIGHT,
            size: 3,
            file_id: String::new(),
        }
    );
}

#[test]
fn list_and_stat_carry_the_file_ids() {
    for (name, file_ids, unknown) in [
        ("Nextcloud", true, false),
        ("a server without them (404 propstat)", false, true),
        ("a server that ignores them", false, false),
    ] {
        let s = Setup::with_options(FakeOptions {
            file_ids,
            file_ids_unknown: unknown,
            ..FakeOptions::default()
        });
        s.server.put_text("Notatki/Łódź/żółw.md", "1");
        let expected = |rel: &str| {
            if file_ids {
                s.server.file_id(rel)
            } else {
                String::new()
            }
        };
        let r = s.run(|cb| s.client.list(ListOptions::default(), cb));
        assert!(!r.error.is_error(), "{name}");
        assert_eq!(r.entries.len(), 2, "{name}");
        assert_eq!(r.entries[0].file_id, expected("Notatki/Łódź"), "{name}");
        assert_eq!(
            r.entries[1].file_id,
            expected("Notatki/Łódź/żółw.md"),
            "{name}"
        );
        assert_eq!(
            r.entries[1].etag,
            s.server.etag("Notatki/Łódź/żółw.md"),
            "{name}"
        );
        if file_ids {
            assert_ne!(r.entries[0].file_id, r.entries[1].file_id, "{name}");
        }
        let file = s.run(|cb| s.client.stat("Łódź/żółw.md", cb));
        assert_eq!(
            file.entry.expect("the file").file_id,
            expected("Notatki/Łódź/żółw.md"),
            "{name}"
        );
        // Kept when the file is overwritten and moved, like on Nextcloud.
        let id = s.server.file_id("Notatki/Łódź/żółw.md");
        s.server.put_text("Notatki/Łódź/żółw.md", "2");
        assert!(s.server.move_node("Notatki/Łódź", "Notatki/Kraków"));
        assert_eq!(s.server.file_id("Notatki/Kraków/żółw.md"), id, "{name}");
    }
}

#[test]
fn list_works_with_other_href_styles_and_prefixes() {
    for (name, full_url, prefix) in [
        ("full URLs", true, "d"),
        ("D: prefix", false, "D"),
        ("default namespace", false, ""),
    ] {
        let s = Setup::with_options(FakeOptions {
            full_url_hrefs: full_url,
            prefix: prefix.to_owned(),
            ..FakeOptions::default()
        });
        s.server.put_text("Notatki/x/ż.md", "1");
        let r = s.run(|cb| s.client.list(ListOptions::default(), cb));
        assert_eq!(listing(&r), strings(&["dir:x", "file:x/ż.md"]), "{name}");
    }
}

#[test]
fn list_respects_the_concurrency_limit() {
    let s = Setup::new();
    for folder in ["a", "b", "c", "d", "e", "f", "ż"] {
        s.server.put_text(&format!("Notatki/{folder}/x.md"), "1");
    }
    s.server.set_latency("PROPFIND", 5);
    s.client.set_list_concurrency(2);
    let r = s.run(|cb| s.client.list(ListOptions::default(), cb));
    assert_eq!(r.entries.len(), 14);
    assert_eq!(s.server.peak_in_flight("PROPFIND"), 2);
}

#[test]
fn list_does_not_descend_into_skipped_folders() {
    let s = Setup::new();
    s.server.put_text("Notatki/.git/objects/aa", "x");
    s.server.put_text("Notatki/a.md", "x");
    let options = ListOptions {
        skip_dir: Some(Box::new(|p: &str| p == ".git")),
        ..ListOptions::default()
    };
    let r = s.run(|cb| s.client.list(options, cb));
    assert_eq!(listing(&r), strings(&["dir:.git", "file:a.md"]));
    for request in s.server.requests("PROPFIND") {
        assert!(!request.path.ends_with(".git"));
    }
}

#[test]
fn list_of_a_missing_base_is_not_found() {
    let s = Setup::new();
    let server = FakeWebDavServer::new(&s.lp);
    let c = client_for(
        &s.lp,
        &server,
        &s.mono,
        "Brak",
        "jan",
        &server.options.password,
    );
    let r = s.run(|cb| c.list(ListOptions::default(), cb));
    assert!(r.error.is(WebDavErrorCode::NotFound));
    assert!(r.entries.is_empty());
}

#[test]
fn list_skips_a_sub_folder_deleted_meanwhile() {
    let s = Setup::new();
    s.server.put_text("Notatki/a/x.md", "1");
    s.server.put_text("Notatki/b.md", "2");
    s.server.add_hook(Rc::new(
        |request: &TransportRequest, path: &str| -> Option<TransportResponse> {
            (request.method == "PROPFIND" && path.ends_with("/a")).then(|| status(404))
        },
    ));
    let r = s.run(|cb| s.client.list(ListOptions::default(), cb));
    assert!(!r.error.is_error());
    assert_eq!(listing(&r), strings(&["dir:a", "file:b.md"]));
}

#[test]
fn list_fails_on_other_sub_folder_errors() {
    let s = Setup::new();
    s.server.put_text("Notatki/a/x.md", "1");
    s.server.add_hook(Rc::new(
        |request: &TransportRequest, path: &str| -> Option<TransportResponse> {
            (request.method == "PROPFIND" && path.ends_with("/a")).then(|| status(500))
        },
    ));
    let r = s.run(|cb| s.client.list(ListOptions::default(), cb));
    assert!(r.error.is(WebDavErrorCode::Server));
    assert!(r.entries.is_empty());
}

#[test]
fn list_stops_when_cancelled() {
    let s = Setup::new();
    s.server.put_text("Notatki/a/x.md", "1");
    let options = ListOptions {
        cancelled: Some(Box::new(|| true)),
        ..ListOptions::default()
    };
    let r = s.run(|cb| s.client.list(options, cb));
    assert!(r.error.is(WebDavErrorCode::Cancelled));
    assert!(s.server.requests("PROPFIND").is_empty());
}

/// A server with one more folder in every folder.
struct EndlessTransport {
    lp: Rc<EventLoop>,
    requests: Cell<i32>,
}

impl HttpTransport for EndlessTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        self.requests.set(self.requests.get() + 1);
        let folder = |href: &str| {
            format!(
                "<d:response><d:href>{href}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>"
            )
        };
        let this = brulion_qurl::Url::parse(&request.url, brulion_qurl::ParsingMode::Tolerant)
            .path_fully_encoded();
        let body = format!(
            "<d:multistatus xmlns:d=\"DAV:\">{}{}</d:multistatus>",
            folder(&this),
            folder(&format!("{this}g%C5%82%C4%85b/"))
        );
        let r = answer(207, &body);
        self.lp.push(Box::new(move || done(r)));
    }
}

#[test]
fn list_gives_up_on_a_server_without_an_end() {
    let lp = EventLoop::new();
    let transport = Rc::new(EndlessTransport {
        lp: Rc::clone(&lp),
        requests: Cell::new(0),
    });
    let t: Rc<dyn HttpTransport> = transport.clone();
    let client = plain_client(&lp, &t, "https://example.org/dav/Notatki");
    let r = await_(&lp, |cb| client.list(ListOptions::default(), cb));
    assert!(r.error.is(WebDavErrorCode::Oversized));
    assert!(!r.error.is_fatal());
    assert!(
        r.error.message.contains("64 deep") && r.error.message.contains("głąb/głąb"),
        "{}",
        r.error.message
    );
    assert!(r.entries.is_empty());
    assert_eq!(transport.requests.get(), client.list_limits().max_depth);
}

#[test]
fn list_gives_up_above_its_limits() {
    // On the server: a/b/c/głęboko.md and nine files beside the folder a — 13 entries, 4 deep.
    for (name, max_depth, max_entries, problem) in [
        ("defaults", 64, 500_000, ""),
        ("as deep and as many as allowed", 4, 13, ""),
        (
            "a folder too deep",
            3,
            13,
            "folders more than 3 deep (a/b/c)",
        ),
        (
            "one entry too many",
            4,
            12,
            "more than 12 files and folders",
        ),
        ("limits below one are one", 0, 0, "more than 1 "),
    ] {
        let s = Setup::new();
        s.server.put_text("Notatki/a/b/c/głęboko.md", "1");
        for i in 0..9 {
            s.server.put_text(&format!("Notatki/plik{i}.md"), "x");
        }
        s.client.set_list_limits(ListLimits {
            max_depth,
            max_entries,
        });
        let r = s.run(|cb| s.client.list(ListOptions::default(), cb));
        if problem.is_empty() {
            assert!(!r.error.is_error(), "{name}: {}", r.error.message);
            assert_eq!(r.entries.len(), 13, "{name}");
            continue;
        }
        assert!(r.error.is(WebDavErrorCode::Oversized), "{name}");
        assert!(
            r.error.message.contains(problem),
            "{name}: {}",
            r.error.message
        );
        assert!(r.entries.is_empty(), "{name}");
    }
}

#[test]
fn list_fails_on_a_folder_answer_without_an_end() {
    // (The limit of a folder's answer is 128 MiB: the transport reports what the network one
    // does when the server sends more.)
    let lp = EventLoop::new();
    let transport = FixedTransport::new(
        &lp,
        TransportResponse {
            too_large: true,
            network_error: "The answer to PROPFIND … is larger than 134217728 bytes".to_owned(),
            ..TransportResponse::default()
        },
    );
    let t: Rc<dyn HttpTransport> = transport.clone();
    let client = plain_client(&lp, &t, "https://example.org/dav/Notatki");
    let r = await_(&lp, |cb| client.list(ListOptions::default(), cb));
    assert!(r.error.is(WebDavErrorCode::Oversized));
    assert_eq!(transport.requests.borrow().len(), 1);
    assert_eq!(
        transport.requests.borrow()[0].max_body_bytes,
        128 * MEBIBYTE
    );
}

#[test]
fn list_ignores_hrefs_outside_the_base() {
    let lp = EventLoop::new();
    let t: Rc<dyn HttpTransport> = FixedTransport::new(
        &lp,
        answer(
            207,
            "<d:multistatus xmlns:d=\"DAV:\">\n\
<d:response><d:href>/dav/N/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>\n\
<d:response><d:href>/elsewhere/x.md</d:href><d:propstat><d:prop><d:resourcetype/></d:prop></d:propstat></d:response>\n\
<d:response><d:href>/dav/N/../escape.md</d:href><d:propstat><d:prop><d:resourcetype/></d:prop></d:propstat></d:response>\n\
<d:response><d:href>y.md</d:href><d:propstat><d:prop><d:resourcetype/><d:getetag>\"1\"</d:getetag></d:prop></d:propstat></d:response>\n\
</d:multistatus>",
        ),
    );
    let c = plain_client(&lp, &t, "https://h/dav/N");
    let r = await_(&lp, |cb| c.list(ListOptions::default(), cb));
    assert_eq!(
        r.entries,
        vec![RemoteEntry {
            path: "y.md".to_owned(),
            is_dir: false,
            etag: "1".to_owned(),
            mtime: 0,
            size: 0,
            file_id: String::new(),
        }]
    );
}

#[test]
fn keeps_the_server_spelling_of_nfd_names() {
    let s = Setup::new();
    let nfd: String = "Zażółć.md".nfd().collect();
    s.server.put_text(&format!("Notatki/{nfd}"), "treść");
    let r = s.run(|cb| s.client.list(ListOptions::default(), cb));
    assert_eq!(listing(&r), strings(&["file:Zażółć.md"]));
    let got = s.run(|cb| s.client.get("Zażółć.md", GetOptions::default(), cb));
    assert!(!got.error.is_error());
    assert_eq!(String::from_utf8(got.data).unwrap(), "treść");
    // Uploads go to the same (NFD) file instead of creating an NFC twin.
    let put = s.run(|cb| {
        s.client
            .put("Zażółć.md", b"nowa".to_vec(), no_options(), cb)
    });
    assert!(!put.error.is_error());
    assert_eq!(
        s.server.text(&format!("Notatki/{nfd}")),
        Some("nowa".to_owned())
    );
    assert_eq!(s.server.files(FOLDER).len(), 1);
}

#[test]
fn new_files_go_into_folders_the_server_spells_in_nfd() {
    // A macOS client created "Źródła" in NFD; a new note in it (NFC locally) must land in that
    // folder, not fail with 409 (or create an NFC twin) on a normalisation-sensitive server.
    let s = Setup::new();
    let nfd_dir: String = "Źródła".nfd().collect();
    assert_ne!(nfd_dir, "Źródła");
    s.server
        .put_text(&format!("Notatki/{nfd_dir}/stary.md"), "stary");
    let listed = s.run(|cb| s.client.list(ListOptions::default(), cb));
    assert_eq!(
        listing(&listed),
        strings(&["dir:Źródła", "file:Źródła/stary.md"])
    );

    let put = s.run(|cb| {
        s.client
            .put("Źródła/nowy.md", b"nowy".to_vec(), no_options(), cb)
    });
    assert!(!put.error.is_error(), "{}", put.error.message);
    assert_eq!(
        s.server.text(&format!("Notatki/{nfd_dir}/nowy.md")),
        Some("nowy".to_owned())
    );
    // A new sub-folder below it, too.
    let nested = s.run(|cb| {
        s.client
            .put("Źródła/Łąka/głęboki.md", b"g".to_vec(), no_options(), cb)
    });
    assert!(!nested.error.is_error(), "{}", nested.error.message);
    assert_eq!(
        s.server.text(&format!("Notatki/{nfd_dir}/Łąka/głęboki.md")),
        Some("g".to_owned())
    );
    assert!(!s.server.is_dir("Notatki/Źródła")); // no NFC twin of the folder
    // stat, get and remove of the new file use the folder's server spelling as well.
    let st = s.run(|cb| s.client.stat("Źródła/nowy.md", cb));
    assert!(st.entry.is_some());
    let got = s.run(|cb| s.client.get("Źródła/nowy.md", GetOptions::default(), cb));
    assert_eq!(got.data, b"nowy");
    let removed = s.run(|cb| {
        s.client
            .remove("Źródła/nowy.md", RemoveOptions::default(), cb)
    });
    assert!(!removed.is_error());
    assert!(
        s.server
            .text(&format!("Notatki/{nfd_dir}/nowy.md"))
            .is_none()
    );
}

#[test]
fn huge_timeouts_do_not_overflow() {
    let lp = EventLoop::new();
    let transport = FixedTransport::new(&lp, answer(200, "x"));
    let t: Rc<dyn HttpTransport> = transport.clone();
    let c = plain_client(&lp, &t, "https://h/dav");
    c.set_timeout(i32::MAX / 2);
    let r = await_(&lp, |cb| c.get("a.md", GetOptions::default(), cb));
    assert!(!r.error.is_error());
    assert_eq!(transport.requests.borrow().len(), 1);
    // Ten times the base timeout for an unknown size, clamped instead of wrapping around.
    assert_eq!(transport.requests.borrow()[0].timeout_ms, i32::MAX);
}

// ---------------------------------------------------------------------------------------------
// File operations

#[test]
fn versions_of_a_file() {
    // Nextcloud keeps a file's earlier contents (files_versions): listed newest first with who
    // wrote each, and each fetched by its id. A server without them says so.
    let now = Rc::new(Cell::new(1_790_000_000_000_i64));
    let clock = Rc::clone(&now);
    let s = Setup::with_options(FakeOptions {
        file_ids: true,
        versions: true,
        now: Some(Rc::new(move || clock.get())),
        ..FakeOptions::default()
    });
    s.server
        .put_file_by("Notatki/Łódź/żółw.md", b"pierwsza\n", "ania");
    now.set(now.get() + 60_000);
    s.server
        .put_file_by("Notatki/Łódź/żółw.md", b"druga\n", "jan");
    now.set(now.get() + 60_000);
    s.server
        .put_file_by("Notatki/Łódź/żółw.md", b"trzecia\n", "ania");
    let r = s.run(|cb| s.client.versions("Łódź/żółw.md", cb));
    assert!(!r.error.is_error(), "{}", r.error.message);
    assert!(r.supported);
    assert_eq!(r.versions.len(), 2);
    assert_eq!(r.versions[0].author, "jan");
    assert_eq!(r.versions[0].mtime, now.get() - 60_000);
    assert_eq!(r.versions[0].size, 6);
    assert_eq!(r.versions[1].author, "ania");
    let older = s.run(|cb| s.client.get_version("Łódź/żółw.md", &r.versions[1].id, cb));
    assert!(!older.error.is_error(), "{}", older.error.message);
    assert_eq!(older.data, b"pierwsza\n");
    // A file never overwritten has none; a missing one is NotFound.
    s.server.put_text("Notatki/nowa.md", "x");
    let none = s.run(|cb| s.client.versions("nowa.md", cb));
    assert!(!none.error.is_error());
    assert!(none.versions.is_empty());
    let missing = s.run(|cb| s.client.versions("brak.md", cb));
    assert!(missing.error.is(WebDavErrorCode::NotFound));
}

#[test]
fn versions_of_a_server_without_them() {
    let s = Setup::new(); // no oc:fileid: not Nextcloud
    s.server.put_text("Notatki/a.md", "1");
    let r = s.run(|cb| s.client.versions("a.md", cb));
    assert!(!r.error.is_error());
    assert!(!r.supported);
    assert!(r.versions.is_empty());
}

#[test]
fn get_returns_bytes_and_etag() {
    let s = Setup::new();
    s.server.put_text("Notatki/a.md", "zażółć");
    let r = s.run(|cb| s.client.get("a.md", GetOptions::default(), cb));
    assert_eq!(String::from_utf8(r.data).unwrap(), "zażółć");
    assert_eq!(r.etag, s.server.etag("Notatki/a.md"));
    let missing = s.run(|cb| s.client.get("brak.md", GetOptions::default(), cb));
    assert!(missing.error.is(WebDavErrorCode::NotFound));
}

#[test]
fn get_stops_at_what_the_file_may_hold() {
    let s = Setup::new();
    s.server
        .put_file("Notatki/duży.bin", &vec![b'x'; 3 * MEBIBYTE as usize]);
    // Listed with ten bytes, sent with three mebibytes: more than a file grows meanwhile.
    let refused = s.run(|cb| s.client.get("duży.bin", sized(10), cb));
    assert!(refused.error.is(WebDavErrorCode::Oversized));
    assert!(!refused.error.is_fatal());
    assert!(refused.data.is_empty());
    assert!(
        refused.error.message.contains("larger than 1048586 bytes"),
        "{}",
        refused.error.message
    );
    // Twice the expected size is what a file may have grown to.
    let grown = s.run(|cb| s.client.get("duży.bin", sized(2 * MEBIBYTE), cb));
    assert!(!grown.error.is_error(), "{}", grown.error.message);
    assert_eq!(grown.data.len() as i64, 3 * MEBIBYTE);
    // Of unknown size: whatever fits the default.
    let unknown = s.run(|cb| s.client.get("duży.bin", GetOptions::default(), cb));
    assert_eq!(unknown.data.len() as i64, 3 * MEBIBYTE);
}

#[test]
fn download_limits() {
    let most = i64::MAX;
    for (name, size, limit) in [
        ("unknown", -1, 256 * MEBIBYTE),
        ("empty", 0, MEBIBYTE),
        ("a note", 2000, MEBIBYTE + 2000),
        ("a mebibyte", MEBIBYTE, 2 * MEBIBYTE),
        ("a film", 150 * MEBIBYTE, 300 * MEBIBYTE),
        ("above the default", 300 * MEBIBYTE, 600 * MEBIBYTE),
        ("no size a file has", most, most),
        ("half of that", most / 2 + 1, most),
    ] {
        let given = (size >= 0).then_some(size);
        assert_eq!(WebDavClient::max_download_bytes(given), limit, "{name}");
        if size < 0 {
            // (A size no server means.)
            assert_eq!(WebDavClient::max_download_bytes(Some(-5)), limit, "{name}");
        }
    }
}

#[test]
fn answers_to_changes_are_small() {
    // PUT, DELETE, MKCOL and MOVE are answered with a status and, at most, an error page.
    let s = Setup::new();
    s.server.put_text("Notatki/a.md", "1");
    s.server.add_hook(Rc::new(
        |request: &TransportRequest, _: &str| -> Option<TransportResponse> {
            if request.method == "PROPFIND" || request.method == "GET" {
                return None;
            }
            if request.max_body_bytes != 1024 * 1024 {
                return Some(status(599));
            }
            // An error page without an end.
            Some(answer(500, &"e".repeat(2 * 1024 * 1024)))
        },
    ));
    let put = s.run(|cb| s.client.put("b.md", b"x".to_vec(), no_options(), cb));
    assert!(
        put.error.is(WebDavErrorCode::Oversized),
        "{}",
        put.error.message
    );
    let removed = s.run(|cb| s.client.remove("a.md", RemoveOptions::default(), cb));
    assert!(
        removed.is(WebDavErrorCode::Oversized),
        "{}",
        removed.message
    );
    let made = s.run(|cb| s.client.mkcol("nowy", cb));
    assert!(made.is(WebDavErrorCode::Oversized), "{}", made.message);
    let moved = s.run(|cb| {
        s.client
            .move_path("a.md", "c.md", MoveOptions::default(), cb)
    });
    assert!(moved.is(WebDavErrorCode::Oversized), "{}", moved.message);
}

#[test]
fn put_creates_missing_parents_once() {
    let s = Setup::new();
    let r = s.run(|cb| s.client.put("a/b/ć.md", b"x".to_vec(), no_options(), cb));
    assert!(!r.error.is_error());
    assert_eq!(s.server.text("Notatki/a/b/ć.md"), Some("x".to_owned()));
    assert_eq!(r.etag, s.server.etag("Notatki/a/b/ć.md"));
    assert_eq!(
        request_paths(&s.server.requests("MKCOL")),
        strings(&[
            "/remote.php/dav/files/jan/Notatki/a",
            "/remote.php/dav/files/jan/Notatki/a/b"
        ])
    );
    s.run(|cb| s.client.put("a/b/d.md", b"y".to_vec(), no_options(), cb));
    assert_eq!(s.server.requests("MKCOL").len(), 2);
}

#[test]
fn put_accepts_existing_folders_it_did_not_know() {
    let s = Setup::new();
    s.server.put_text("Notatki/istniejący/x.md", "1");
    let r = s.run(|cb| {
        s.client
            .put("istniejący/y.md", b"2".to_vec(), no_options(), cb)
    });
    assert!(!r.error.is_error());
    assert_eq!(
        s.server.text("Notatki/istniejący/y.md"),
        Some("2".to_owned())
    );
}

#[test]
fn put_recreates_folders_deleted_behind_its_back() {
    let s = Setup::new();
    s.server.put_text("Notatki/f/x.md", "1");
    s.run(|cb| s.client.list(ListOptions::default(), cb));
    s.server.remove("Notatki/f");
    let r = s.run(|cb| s.client.put("f/y.md", b"2".to_vec(), no_options(), cb));
    assert!(!r.error.is_error());
    assert_eq!(s.server.text("Notatki/f/y.md"), Some("2".to_owned()));
}

#[test]
fn put_recreates_nested_folders_when_an_ancestor_vanished() {
    let s = Setup::new();
    s.server.put_text("Notatki/a/b/x.md", "1");
    s.run(|cb| s.client.list(ListOptions::default(), cb));
    s.server.remove("Notatki/a");
    let r = s.run(|cb| s.client.put("a/b/c/y.md", b"2".to_vec(), no_options(), cb));
    assert!(!r.error.is_error(), "{}", r.error.message);
    assert_eq!(s.server.text("Notatki/a/b/c/y.md"), Some("2".to_owned()));
}

#[test]
fn put_honours_preconditions() {
    let s = Setup::new();
    s.server.put_text("Notatki/a.md", "v1");
    let etag = s.server.etag("Notatki/a.md");
    let if_match = PutOptions {
        if_match: etag,
        ..PutOptions::default()
    };
    assert!(
        !s.run(|cb| s.client.put("a.md", b"v2".to_vec(), if_match.clone(), cb))
            .error
            .is_error()
    );
    assert_eq!(s.server.text("Notatki/a.md"), Some("v2".to_owned()));
    let stale = s.run(|cb| s.client.put("a.md", b"v3".to_vec(), if_match.clone(), cb));
    assert!(stale.error.is(WebDavErrorCode::Precondition));
    assert_eq!(stale.error.status, 412);
    assert_eq!(s.server.text("Notatki/a.md"), Some("v2".to_owned()));
    let create = PutOptions {
        if_none_match: true,
        ..PutOptions::default()
    };
    assert!(
        s.run(|cb| s.client.put("a.md", b"v4".to_vec(), create.clone(), cb))
            .error
            .is(WebDavErrorCode::Precondition)
    );
    assert!(
        !s.run(|cb| s.client.put("nowy.md", b"n".to_vec(), create.clone(), cb))
            .error
            .is_error()
    );
    assert_eq!(s.server.text("Notatki/nowy.md"), Some("n".to_owned()));
    let puts = s.server.requests("PUT");
    assert_eq!(puts.last().expect("a PUT").header("if-none-match"), "*");
}

#[test]
fn put_sends_quoted_if_match_and_mtime() {
    let s = Setup::new();
    s.server.put_text("Notatki/a.md", "v1");
    let etag = s.server.etag("Notatki/a.md");
    let options = PutOptions {
        if_match: etag.clone(),
        mtime: Some(1_760_000_000_500),
        ..PutOptions::default()
    };
    s.run(|cb| s.client.put("a.md", b"v2".to_vec(), options, cb));
    let put = s.server.requests("PUT").remove(0);
    assert_eq!(put.header("if-match"), format!("\"{etag}\""));
    let quoted = put.header("if-match");
    assert!(
        quoted.starts_with("\"e")
            && quoted.ends_with('"')
            && quoted[2..quoted.len() - 1]
                .bytes()
                .all(|b| b.is_ascii_hexdigit()),
        "{quoted}"
    );
    assert_eq!(put.header("x-oc-mtime"), "1760000000");
    assert_eq!(put.header("content-type"), "application/octet-stream");
}

#[test]
fn put_without_etag_header() {
    let s = Setup::with_options(FakeOptions {
        put_etag: false,
        ..FakeOptions::default()
    });
    let r = s.run(|cb| s.client.put("a.md", b"x".to_vec(), no_options(), cb));
    assert!(!r.error.is_error());
    assert!(r.etag.is_empty());
    let st = s.run(|cb| s.client.stat("a.md", cb));
    assert_eq!(
        st.entry.expect("the file").etag,
        s.server.etag("Notatki/a.md")
    );
}

#[test]
fn put_refuses_the_base_folder() {
    let s = Setup::new();
    let r = s.run(|cb| s.client.put("/", b"x".to_vec(), no_options(), cb));
    assert!(r.error.is_error());
    assert!(s.server.requests("PUT").is_empty());
}

#[test]
fn remove_deletes_tolerates_missing_and_honours_if_match() {
    let s = Setup::new();
    s.server.put_text("Notatki/a.md", "1");
    s.server.put_text("Notatki/b.md", "1");
    assert!(
        !s.run(|cb| s.client.remove("a.md", RemoveOptions::default(), cb))
            .is_error()
    );
    assert!(s.server.text("Notatki/a.md").is_none());
    assert!(
        !s.run(|cb| s.client.remove("a.md", RemoveOptions::default(), cb))
            .is_error()
    );
    let stale = RemoveOptions {
        if_match: "stare".to_owned(),
    };
    assert!(
        s.run(|cb| s.client.remove("b.md", stale, cb))
            .is(WebDavErrorCode::Precondition)
    );
    assert_eq!(s.server.text("Notatki/b.md"), Some("1".to_owned()));
    let base = s.run(|cb| s.client.remove("", RemoveOptions::default(), cb));
    assert!(base.is_error());
    assert!(base.message.contains("base folder"));
}

#[test]
fn mkcol_creates_and_accepts_existing_folders() {
    let s = Setup::new();
    assert!(!s.run(|cb| s.client.mkcol("nowy folder", cb)).is_error());
    assert!(!s.run(|cb| s.client.mkcol("nowy folder", cb)).is_error());
    assert!(s.server.is_dir("Notatki/nowy folder"));
    assert!(
        s.run(|cb| s.client.mkcol("a/b", cb))
            .is(WebDavErrorCode::Conflict)
    );
}

#[test]
fn ensure_base_creates_a_nested_base() {
    let s = Setup::new();
    let server = FakeWebDavServer::new(&s.lp);
    let client = client_for(
        &s.lp,
        &server,
        &s.mono,
        "Dokumenty/Moje notatki/Brulion",
        "jan",
        &server.options.password,
    );
    assert!(!s.run(|cb| client.ensure_base(cb)).is_error());
    assert!(server.is_dir("Dokumenty/Moje notatki/Brulion"));
    let r = s.run(|cb| client.list(ListOptions::default(), cb));
    assert!(!r.error.is_error());
    assert!(r.entries.is_empty());
    assert!(!s.run(|cb| client.ensure_base(cb)).is_error());
}

#[test]
fn stat_of_files_folders_and_missing_paths() {
    let s = Setup::new();
    s.server.put_text("Notatki/f/a.md", "123");
    let missing = s.run(|cb| s.client.stat("brak.md", cb));
    assert!(!missing.error.is_error());
    assert!(missing.entry.is_none());
    let folder = s
        .run(|cb| s.client.stat("f", cb))
        .entry
        .expect("the folder");
    assert!(folder.is_dir);
    assert_eq!(folder.path, "f");
    assert_eq!(folder.size, 0);
    let file = s
        .run(|cb| s.client.stat("f/a.md", cb))
        .entry
        .expect("the file");
    assert!(!file.is_dir);
    assert_eq!(file.size, 3);
}

#[test]
fn maps_server_errors_to_codes() {
    for (status_code, code) in [
        (500, WebDavErrorCode::Server),
        (507, WebDavErrorCode::InsufficientStorage),
        (423, WebDavErrorCode::Locked),
        (413, WebDavErrorCode::TooLarge),
        (418, WebDavErrorCode::Http),
    ] {
        let s = Setup::new();
        s.server.add_hook(Rc::new(
            move |_: &TransportRequest, _: &str| -> Option<TransportResponse> {
                Some(status(status_code))
            },
        ));
        let r = s.run(|cb| s.client.get("a.md", GetOptions::default(), cb));
        assert_eq!(r.error.code, code, "{status_code}");
        assert_eq!(r.error.status, status_code);
        assert!(r.error.message.contains(&status_code.to_string()));
    }
}

#[test]
fn identity_names_account_and_folder() {
    let s = Setup::new();
    assert_eq!(
        s.client.identity(),
        "jan@https://chmura.example.pl/remote.php/dav/files/jan/Notatki"
    );
    let trailing = WebDavClient::new(
        " https://h/dav/N/ ",
        "ola",
        "x",
        Some(s.server.as_transport()),
        s.lp.post(),
        s.mono.now_fn(),
    );
    assert_eq!(trailing.identity(), "ola@https://h/dav/N");
}

// ---------------------------------------------------------------------------------------------
// Timeouts

#[test]
fn stalled_requests_time_out() {
    let s = Setup::new();
    s.server.add_hook(Rc::new(
        |_: &TransportRequest, _: &str| -> Option<TransportResponse> { Some(no_response()) },
    ));
    s.client.set_timeout(30);
    let t = s.run(|cb| s.client.test(cb));
    assert!(t.error.is(WebDavErrorCode::Timeout));
    assert_eq!(t.error.status, 0);
    let l = s.run(|cb| s.client.list(ListOptions::default(), cb));
    assert!(l.error.is(WebDavErrorCode::Timeout));
    assert!(l.error.message.contains("timed out"));
    assert!(l.error.is_fatal());
    assert!(
        s.run(|cb| s.client.remove("a.md", RemoveOptions::default(), cb))
            .is(WebDavErrorCode::Timeout)
    );
}

#[test]
fn transfers_get_extra_time_for_their_size() {
    // (The server's answer takes 300 "virtual" ms: the time limit is the transport's.)
    let s = Setup::new();
    s.server.set_virtual_ms("PUT", 300);
    s.server.set_virtual_ms("GET", 300);
    s.client.set_timeout(100);
    s.client.set_min_bytes_per_second(1_000_000);
    // 400 kB at 1 MB/s adds 400 ms to the 100 ms base: the 300 ms upload succeeds.
    let big = s.run(|cb| {
        s.client
            .put("d/duży.bin", vec![b'x'; 400_000], no_options(), cb)
    });
    assert!(!big.error.is_error(), "{}", big.error.message);
    let small = s.run(|cb| s.client.put("mały.bin", b"x".to_vec(), no_options(), cb));
    assert!(small.error.is(WebDavErrorCode::Timeout));
    assert!(
        !s.run(|cb| s.client.get("d/duży.bin", sized(400_000), cb))
            .error
            .is_error()
    );
    // Without a size hint a download gets ten times the base timeout (1 s here).
    assert!(
        !s.run(|cb| s.client.get("d/duży.bin", GetOptions::default(), cb))
            .error
            .is_error()
    );
}

#[test]
fn zero_timeout_disables_the_limit() {
    let s = Setup::new();
    s.server.set_virtual_ms("PROPFIND", 50);
    s.client.set_timeout(0);
    assert!(s.run(|cb| s.client.test(cb)).ok);
}

// ---------------------------------------------------------------------------------------------
// The pure parts of the network transport (the transport itself is the host's)

#[test]
fn redirects_stay_with_the_same_server() {
    for (name, origin, target, same) in [
        (
            "another path",
            "https://chmura.pl/dav/",
            "https://chmura.pl/remote.php/dav/",
            true,
        ),
        (
            "the host in other case",
            "https://chmura.pl/",
            "https://Chmura.PL/x",
            true,
        ),
        (
            "the default port spelled out",
            "https://chmura.pl/",
            "https://chmura.pl:443/x",
            true,
        ),
        (
            "http's default port spelled out",
            "http://chmura.pl:80/",
            "http://chmura.pl/x",
            true,
        ),
        (
            "the same other port",
            "http://dom.lan:8080/",
            "http://dom.lan:8080/x",
            true,
        ),
        (
            "upgraded to https",
            "http://chmura.pl/",
            "https://chmura.pl/",
            true,
        ),
        (
            "upgraded on the same port",
            "http://dom.lan:8443/",
            "https://dom.lan:8443/",
            true,
        ),
        (
            "another host",
            "https://chmura.pl/",
            "https://zla.example/",
            false,
        ),
        (
            "a host that only starts alike",
            "https://chmura.pl/",
            "https://chmura.pl.zla.example/",
            false,
        ),
        (
            "another port",
            "https://chmura.pl/",
            "https://chmura.pl:8443/",
            false,
        ),
        (
            "another port of http",
            "http://dom.lan:8080/",
            "http://dom.lan:9090/",
            false,
        ),
        (
            "upgraded to another port",
            "http://dom.lan:8080/",
            "https://dom.lan/",
            false,
        ),
        (
            "upgraded from the default port to another",
            "http://dom.lan/",
            "https://dom.lan:8443/",
            false,
        ),
        (
            "down to http",
            "https://chmura.pl/",
            "http://chmura.pl/",
            false,
        ),
        (
            "down to http on https's port",
            "https://chmura.pl/",
            "http://chmura.pl:443/",
            false,
        ),
        (
            "another scheme",
            "https://chmura.pl/",
            "ftp://chmura.pl/",
            false,
        ),
        ("a file", "https://chmura.pl/", "file:///etc/passwd", false),
    ] {
        assert_eq!(is_same_server(origin, target), same, "{name}");
    }
}

#[test]
fn the_body_limit_has_a_default() {
    let mut request = TransportRequest::default();
    assert_eq!(request.body_limit(), 256 * MEBIBYTE);
    request.max_body_bytes = 5;
    assert_eq!(request.body_limit(), 5);
    request.max_body_bytes = -1;
    assert_eq!(
        request.body_limit(),
        brulion_sync::http::DEFAULT_MAX_BODY_BYTES
    );
    assert_eq!(body_limit(0), 256 * MEBIBYTE);
    let r = TransportResponse::oversized(
        "GET",
        "https://jan:haslo@chmura.pl/%C5%BC%C3%B3%C5%82w%201.md",
        0,
    );
    assert!(r.too_large);
    assert_eq!(r.status, 0);
    // (As a person reads the address, and without the password in it.)
    assert_eq!(
        r.network_error,
        "The answer to GET https://chmura.pl/żółw 1.md is larger than 268435456 bytes"
    );
}

/// What the host's answer to a request is.
type Responder = Rc<dyn Fn(&HttpRequest) -> Result<HttpResponse, HttpError>>;

/// The host's `Http`, answering from the loop with what the responder says.
struct LoopHttp {
    lp: Rc<EventLoop>,
    seen: Rc<RefCell<Vec<HttpRequest>>>,
    responder: Responder,
}

impl Http for LoopHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        self.seen.borrow_mut().push(request.clone());
        let responder = Rc::clone(&self.responder);
        self.lp.push(Box::new(move || done(responder(&request))));
        RequestId(self.seen.borrow().len() as u64)
    }

    fn cancel(&self, _id: RequestId) {}
}

fn host_client(
    lp: &Rc<EventLoop>,
    base: &str,
    responder: impl Fn(&HttpRequest) -> Result<HttpResponse, HttpError> + 'static,
) -> (WebDavClient, Rc<RefCell<Vec<HttpRequest>>>) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let http = Rc::new(LoopHttp {
        lp: Rc::clone(lp),
        seen: Rc::clone(&seen),
        responder: Rc::new(responder),
    });
    let transport: Rc<dyn HttpTransport> = Rc::new(HostTransport::new(http));
    let client = WebDavClient::new(
        base,
        "jan",
        "hasło",
        Some(transport),
        lp.post(),
        Mono::default().now_fn(),
    );
    (client, seen)
}

#[test]
fn web_dav_client_over_the_host_s_http() {
    let lp = EventLoop::new();
    let (client, seen) = host_client(&lp, "http://127.0.0.1:4321/dav/N", |request| {
        if request.method == "PROPFIND" {
            return Ok(HttpResponse {
                status: 207,
                headers: vec![Header::new("Content-Type", "application/xml")],
                body: b"<d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/dav/N/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>\n\
<d:response><d:href>/dav/N/%C5%BC.md</d:href><d:propstat><d:prop><d:getetag>\"7\"</d:getetag><d:getcontentlength>2</d:getcontentlength><d:resourcetype/></d:prop></d:propstat></d:response></d:multistatus>".to_vec(),
            });
        }
        Ok(HttpResponse {
            status: 405,
            ..HttpResponse::default()
        })
    });
    let r = await_(&lp, |cb| client.list(ListOptions::default(), cb));
    assert!(!r.error.is_error(), "{}", r.error.message);
    assert_eq!(
        r.entries,
        vec![RemoteEntry {
            path: "ż.md".to_owned(),
            is_dir: false,
            etag: "7".to_owned(),
            mtime: 0,
            size: 2,
            file_id: String::new(),
        }]
    );
    let first = seen.borrow()[0].clone();
    let auth = first
        .headers
        .iter()
        .find(|h| h.name == "Authorization")
        .expect("Authorization");
    assert_eq!(auth.value, basic_auth("jan", "hasło"));
    assert_eq!(first.url, "http://127.0.0.1:4321/dav/N/");
    assert_eq!(first.method, "PROPFIND");
}

#[test]
fn the_host_transport_maps_the_hosts_results() {
    let lp = EventLoop::new();
    // A host's timeout, a refused connection and a cancelled request become what the client
    // reports for them.
    for (name, outcome, expected) in [
        ("timeout", Err(HttpError::Timeout), WebDavErrorCode::Timeout),
        (
            "refused",
            Err(HttpError::Network("Connection refused".to_owned())),
            WebDavErrorCode::Network,
        ),
        (
            "cancelled",
            Err(HttpError::Cancelled),
            WebDavErrorCode::Network,
        ),
    ] {
        let (client, seen) = host_client(&lp, "https://h/dav", move |_| outcome.clone());
        client.set_timeout(7_000);
        let r = await_(&lp, |cb| client.test(cb));
        assert!(r.error.is(expected), "{name}");
        // The time limit is the host's request's.
        assert_eq!(seen.borrow()[0].timeout_ms, 7_000, "{name}");
        if name == "timeout" {
            assert!(
                r.error.message.contains("timed out after 7 s"),
                "{}",
                r.error.message
            );
        }
    }
    // Names of headers are lower-cased, a status is a response.
    let (client, _) = host_client(&lp, "https://h/dav", |_| {
        Ok(HttpResponse {
            status: 200,
            headers: vec![Header::new("ETag", "\"abc\"")],
            body: "zażółć".as_bytes().to_vec(),
        })
    });
    let got = await_(&lp, |cb| client.get("a.md", GetOptions::default(), cb));
    assert_eq!(got.etag, "abc");
    assert_eq!(String::from_utf8(got.data).unwrap(), "zażółć");
}

#[test]
fn a_transport_that_answers_too_much_gets_an_oversized_error() {
    // The limit holds whatever carried the request (the in-memory server hands over all it has).
    let lp = EventLoop::new();
    let transport = FixedTransport::new(&lp, answer(200, &"x".repeat(2 * 1024 * 1024)));
    let t: Rc<dyn HttpTransport> = transport;
    let client = plain_client(&lp, &t, "https://h/dav");
    let got = await_(&lp, |cb| client.get("a.md", sized(10), cb));
    assert!(got.error.is(WebDavErrorCode::Oversized));
    assert!(
        got.error
            .message
            .starts_with("The answer to GET https://h/dav/a.md is larger than "),
        "{}",
        got.error.message
    );
}

#[test]
fn an_abort_runs_its_hook_once_and_at_once_when_it_came_first() {
    let abort = HttpAbort::default();
    let count = Rc::new(Cell::new(0));
    let c = Rc::clone(&count);
    abort.on_abort(Box::new(move || c.set(c.get() + 1)));
    assert!(!abort.aborted());
    abort.abort();
    abort.abort(); // (again, after the end: nothing)
    assert!(abort.aborted());
    assert_eq!(count.get(), 1);
    let late = Rc::new(Cell::new(0));
    let l = Rc::clone(&late);
    abort.on_abort(Box::new(move || l.set(1)));
    assert_eq!(late.get(), 1);
}

// ---------------------------------------------------------------------------------------------
// Instrumentation: exchanges, in-flight requests, listing progress, log lines

#[test]
fn emits_an_exchange_per_request() {
    let s = Setup::new();
    s.server.put_text("Notatki/Dziennik/2026-10-14.md", "wpis");
    let exchanges: Rc<RefCell<Vec<HttpExchange>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&exchanges);
    s.client.on_exchange(Rc::new(move |e: &HttpExchange| {
        sink.borrow_mut().push(e.clone())
    }));
    let l = s.run(|cb| s.client.list(ListOptions::default(), cb));
    assert!(!l.error.is_error());
    let g = s.run(|cb| {
        s.client
            .get("Dziennik/2026-10-14.md", GetOptions::default(), cb)
    });
    assert_eq!(g.data, b"wpis");
    let p = s.run(|cb| {
        s.client
            .put("Zażółć.md", "gęślą".as_bytes().to_vec(), no_options(), cb)
    });
    assert!(!p.error.is_error());
    let exchanges = exchanges.borrow();
    assert_eq!(exchanges.len(), s.server.log_size());
    assert_eq!(exchanges[0].method, "PROPFIND");
    assert_eq!(exchanges[0].status, 207);
    assert!(exchanges[0].bytes_received > 0);
    assert!(exchanges[0].bytes_sent > 0); // the PROPFIND body
    let get = &exchanges[2];
    assert_eq!(get.method, "GET");
    assert_eq!(get.bytes_received, 4);
    assert_eq!(get.path, "Dziennik/2026-10-14.md");
    assert_eq!(exchanges[1].path, "Dziennik/");
    assert_eq!(exchanges[0].path, "");
    let put = exchanges.last().expect("an exchange");
    assert_eq!(put.method, "PUT");
    assert_eq!(put.bytes_sent, "gęślą".len() as i64);
    assert_eq!(put.path, "Zażółć.md");
    for e in exchanges.iter() {
        assert!(e.elapsed_ms >= 0);
    }
    assert_eq!(s.client.requests_in_flight(), 0);
    assert_eq!(s.client.idle_ms(), 0);
    assert!(s.client.in_flight(4).is_empty());
    // Elsewhere than below the base: the full URL without user info.
    assert_eq!(
        s.client.relative_path("https://jan:x@other.example/a"),
        "https://other.example/a"
    );
    assert_eq!(
        s.client
            .relative_path(&format!("{}/Dziennik/", s.server.url(FOLDER))),
        "Dziennik/"
    );
}

#[test]
fn tracks_requests_in_flight() {
    let s = Setup::new();
    s.server.set_latency("GET", 5);
    s.server.put_text("Notatki/a.md", "a");
    s.server.put_text("Notatki/Folder z ę/b.md", "b");
    let a: Rc<RefCell<Option<GetResult>>> = Rc::new(RefCell::new(None));
    let b: Rc<RefCell<Option<GetResult>>> = Rc::new(RefCell::new(None));
    let (a1, b1) = (Rc::clone(&a), Rc::clone(&b));
    s.client.get(
        "a.md",
        GetOptions::default(),
        Box::new(move |r| *a1.borrow_mut() = Some(r)),
    );
    s.client.get(
        "Folder z ę/b.md",
        GetOptions::default(),
        Box::new(move |r| *b1.borrow_mut() = Some(r)),
    );
    assert_eq!(s.client.requests_in_flight(), 2);
    assert_eq!(
        s.client.in_flight(4),
        strings(&["GET a.md", "GET Folder z ę/b.md"])
    );
    assert_eq!(s.client.in_flight(1), strings(&["GET a.md"]));
    s.mono.advance(50);
    assert!(s.client.idle_ms() >= 40);
    assert!(s.lp.run_until(|| a.borrow().is_some() && b.borrow().is_some()));
    assert_eq!(s.client.requests_in_flight(), 0);
    assert_eq!(s.client.idle_ms(), 0);
}

#[test]
fn reports_listing_progress() {
    let s = Setup::new();
    for f in ["A", "B", "A/Ż"] {
        s.server.mkdir(&format!("Notatki/{f}"));
    }
    s.server.put_text("Notatki/A/Ż/x.md", "x");
    let steps: Rc<RefCell<Vec<(i32, i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&steps);
    let options = ListOptions {
        on_progress: Some(Box::new(move |done, known, entries| {
            sink.borrow_mut().push((done, known, entries));
        })),
        ..ListOptions::default()
    };
    let l = s.run(|cb| s.client.list(options, cb));
    assert!(!l.error.is_error());
    let steps = steps.borrow();
    assert_eq!(steps.len(), 4);
    let last = steps.last().expect("a step");
    assert_eq!(last.0, 4);
    assert_eq!(last.1, 4);
    assert_eq!(last.2, 4); // A, B, A/Ż, A/Ż/x.md
    for (done, known, _) in steps.iter() {
        assert!(done <= known);
    }
}

#[test]
fn logs_each_request_without_secrets() {
    let lines: Rc<RefCell<Vec<(Level, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let s = Setup::new();
    let sink = Rc::clone(&lines);
    s.client
        .set_net_log(Some(Rc::new(move |level: Level, line: &str| {
            sink.borrow_mut().push((level, line.to_owned()));
        })));
    s.client.set_log_tag("#42");
    s.server.put_text("Notatki/Dziennik/a.md", "wpis");
    s.run(|cb| s.client.list(ListOptions::default(), cb));
    s.server.add_hook(Rc::new(
        |request: &TransportRequest, _: &str| -> Option<TransportResponse> {
            (request.method == "GET").then(no_response)
        },
    ));
    s.client.set_timeout(30);
    s.run(|cb| s.client.get("Dziennik/a.md", sized(4), cb));
    s.server.set_hooks(vec![Rc::new(
        |_: &TransportRequest, _: &str| -> Option<TransportResponse> {
            Some(TransportResponse::with_headers(
                200,
                b"<html>login</html>",
                &[("content-type", "text/html; charset=UTF-8")],
            ))
        },
    )]);
    s.run(|cb| s.client.test(cb));
    let lines = lines.borrow();
    let all = lines
        .iter()
        .map(|(level, line)| format!("{} {line}", *level as i32))
        .collect::<Vec<_>>()
        .join("\n");
    let debug_line = regex::Regex::new(
        r"(?m)^0 #42 PROPFIND \(base\) -> 207 in \d+ ms \(sent \d+ B, received [0-9.]+ (B|KB)\)$",
    )
    .expect("regex");
    assert!(debug_line.is_match(&all), "{all}");
    assert!(all.contains("#42 PROPFIND Dziennik/ -> 207"), "{all}");
    assert!(
        all.contains("#42 GET Dziennik/a.md timed out after"),
        "{all}"
    );
    assert!(
        all.contains("#42 PROPFIND (base) -> 200 text/html; charset=UTF-8: not a WebDAV answer"),
        "{all}"
    );
    assert!(!all.contains("hasło"));
    assert!(!all.to_lowercase().contains("authorization"));
    assert!(!all.contains("wpis")); // never bodies
}

#[test]
fn registers_its_secrets() {
    // (The registry is the process's and the tests share it: no counting, only what it masks.)
    {
        let lp = EventLoop::new();
        let _client = WebDavClient::new(
            "https://h/dav",
            "jan",
            "Zażółć-Gęślą-42",
            None,
            lp.post(),
            Mono::default().now_fn(),
        );
        assert_eq!(brulion_log::redact("x Zażółć-Gęślą-42 y"), "x *** y");
        let token = basic_auth("jan", "Zażółć-Gęślą-42")[6..].to_owned();
        assert_eq!(brulion_log::redact(&token), "***");
    }
    assert_eq!(
        brulion_log::redact("x Zażółć-Gęślą-42 y"),
        "x Zażółć-Gęślą-42 y"
    );
}

#[test]
fn a_client_without_a_transport_fails_with_a_network_error() {
    let lp = EventLoop::new();
    let client = WebDavClient::new(
        "https://h/dav",
        "jan",
        "x",
        None,
        lp.post(),
        Mono::default().now_fn(),
    );
    let r = await_(&lp, |cb| client.test(cb));
    assert!(r.error.is(WebDavErrorCode::Network));
    assert!(r.error.message.contains("No HTTP transport"));
}

// ---------------------------------------------------------------------------------------------
// Streamed transfers (SyncEngine::stream_above())

#[test]
fn get_hands_the_body_to_a_sink_in_pieces() {
    for streams in [true, false] {
        let s = Setup::with_options(FakeOptions {
            streams,
            stream_piece: 64 * 1024,
            ..FakeOptions::default()
        });
        let film = pattern(5 * MEBIBYTE + 17);
        s.server.put_file("Notatki/załączniki/film.mp4", &film);
        let kept = Rc::new(RefCell::new(Vec::<u8>::new()));
        let largest = Rc::new(Cell::new(0usize));
        let pieces = Rc::new(Cell::new(0));
        let (k, l, p) = (Rc::clone(&kept), Rc::clone(&largest), Rc::clone(&pieces));
        let get = GetOptions {
            size: Some(film.len() as i64),
            sink: Some(Box::new(move |piece: &[u8]| {
                k.borrow_mut().extend_from_slice(piece);
                l.set(l.get().max(piece.len()));
                p.set(p.get() + 1);
                true
            })),
        };
        let r = s.run(|cb| s.client.get("załączniki/film.mp4", get, cb));
        assert!(!r.error.is_error(), "{}", r.error.message);
        assert!(r.data.is_empty()); // (all of it went to the sink)
        assert!(!r.etag.is_empty());
        assert_eq!(*kept.borrow(), film);
        if streams {
            assert_eq!(largest.get(), 64 * 1024);
            assert!(pieces.get() > 80);
            assert!(s.server.largest_payload() < 1024 * 1024); // nothing whole crossed the transport
        } else {
            assert_eq!(pieces.get(), 1); // handed over at once
        }
    }
}

#[test]
fn get_stops_when_the_sink_refuses() {
    let s = Setup::with_options(FakeOptions {
        streams: true,
        ..FakeOptions::default()
    });
    s.server
        .put_file("Notatki/skan.pdf", &vec![b'p'; MEBIBYTE as usize]);
    let kept = Rc::new(Cell::new(0usize));
    let k = Rc::clone(&kept);
    let get = GetOptions {
        size: Some(MEBIBYTE),
        sink: Some(Box::new(move |piece: &[u8]| {
            if k.get() >= 128 * 1024 {
                return false; // a full disk
            }
            k.set(k.get() + piece.len());
            true
        })),
    };
    let r = s.run(|cb| s.client.get("skan.pdf", get, cb));
    assert!(r.error.is(WebDavErrorCode::Cancelled));
    assert!(!r.error.is_fatal()); // (the network is fine: other files go on)
    assert_eq!(kept.get(), 128 * 1024);
}

#[test]
fn put_from_reads_the_source_as_it_is_sent() {
    for streams in [true, false] {
        let s = Setup::with_options(FakeOptions {
            streams,
            ..FakeOptions::default()
        });
        let size = 3 * MEBIBYTE + 5;
        let opened = Rc::new(Cell::new(0));
        let o = Rc::clone(&opened);
        let source: UploadSource = Box::new(move || {
            o.set(o.get() + 1);
            Ok(Box::new(CountingDevice::new(size)) as Box<dyn Read>)
        });
        let r = s.run(|cb| {
            s.client
                .put_from("Zdjęcia/łąka.jpg", size, source, no_options(), cb)
        });
        assert!(!r.error.is_error(), "{}", r.error.message);
        assert_eq!(opened.get(), 1);
        assert_eq!(
            s.server.bytes("Notatki/Zdjęcia/łąka.jpg"),
            Some(pattern(size))
        );
        if streams {
            assert!(s.server.largest_payload() < 1024 * 1024);
        }
    }
}

#[test]
fn put_from_never_sends_what_it_cannot_read() {
    // A file that cannot be read is no empty upload: the server's version stays.
    for (name, unreadable) in [("cannot be opened", true), ("another size", false)] {
        let s = Setup::with_options(FakeOptions {
            streams: true,
            ..FakeOptions::default()
        });
        s.server.put_file("Notatki/raport.pdf", b"stara wersja");
        s.server.clear_log();
        let source: UploadSource = Box::new(move || {
            if unreadable {
                return Err("Brak dostępu do pliku „raport.pdf”".to_owned());
            }
            // Not the 4096 bytes announced.
            Ok(Box::new(CountingDevice::new(10)) as Box<dyn Read>)
        });
        let r = s.run(|cb| {
            s.client
                .put_from("raport.pdf", 4096, source, no_options(), cb)
        });
        assert!(r.error.is(WebDavErrorCode::Cancelled), "{name}");
        assert!(!r.error.is_fatal(), "{name}");
        if unreadable {
            assert!(
                r.error.message.contains("Brak dostępu"),
                "{}",
                r.error.message
            );
        }
        assert!(s.server.requests("PUT").is_empty(), "{name}");
        assert_eq!(
            s.server.text("Notatki/raport.pdf"),
            Some("stara wersja".to_owned()),
            "{name}"
        );
    }
}

#[test]
fn put_from_does_not_stream_through_a_transport_that_does_not() {
    // The source is read whole first; a source of another size is no upload there either.
    let s = Setup::new();
    s.server.put_file("Notatki/raport.pdf", b"stara wersja");
    s.server.clear_log();
    let source: UploadSource = Box::new(|| Ok(Box::new(CountingDevice::new(10)) as Box<dyn Read>));
    let r = s.run(|cb| {
        s.client
            .put_from("raport.pdf", 4096, source, no_options(), cb)
    });
    assert!(r.error.is(WebDavErrorCode::Cancelled));
    assert!(
        r.error.message.contains("changed its size"),
        "{}",
        r.error.message
    );
    assert!(s.server.requests("PUT").is_empty());
}

#[test]
fn the_clients_log_lines_carry_no_password_typed_into_the_address() {
    // tst_sync_secrets' client half: the server address as a user might type it, with the user
    // name and the password in it (the worst case), a wrong password, a server error, a stalled
    // connection and a login page — no line the client logs holds the password, its encoded
    // form, the Basic token or a header.
    const PASSWORD: &str = "Zażółć-Gęślą-Jaźń-42!";
    let s = Setup::with_options(FakeOptions {
        password: PASSWORD.to_owned(),
        ..FakeOptions::default()
    });
    let encoded = brulion_qt::to_percent_encoding(PASSWORD.as_bytes(), b"", b"");
    let base = s
        .server
        .url(FOLDER)
        .replacen("https://", &format!("https://jan:{encoded}@"), 1);
    assert!(base.contains(&encoded));
    let client = WebDavClient::new(
        &base,
        "jan",
        PASSWORD,
        Some(s.server.as_transport()),
        s.lp.post(),
        s.mono.now_fn(),
    );
    let lines: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&lines);
    client.set_net_log(Some(Rc::new(move |_: Level, line: &str| {
        sink.borrow_mut().push(line.to_owned());
    })));
    client.set_timeout(150);
    s.server.put_text("Notatki/zdalny.md", "z serwera\n");
    // 1. Wrong password (401).
    s.server.set_hooks(vec![Rc::new(
        |_: &TransportRequest, _: &str| -> Option<TransportResponse> { Some(status(401)) },
    )]);
    assert!(s.run(|cb| client.test(cb)).error.is(WebDavErrorCode::Auth));
    // 2. A server error for one file (500).
    s.server.set_hooks(vec![Rc::new(
        |request: &TransportRequest, _: &str| -> Option<TransportResponse> {
            (request.method == "PUT").then(|| status(500))
        },
    )]);
    assert!(
        s.run(|cb| client.put("Żółw.md", b"x".to_vec(), PutOptions::default(), cb))
            .error
            .is(WebDavErrorCode::Server)
    );
    // 3. A stalled connection: timeout.
    s.server.set_hooks(vec![Rc::new(
        |_: &TransportRequest, _: &str| -> Option<TransportResponse> { Some(no_response()) },
    )]);
    assert!(
        s.run(|cb| client.test(cb))
            .error
            .is(WebDavErrorCode::Timeout)
    );
    // 4. A login page instead of WebDAV: parse error.
    s.server.set_hooks(vec![Rc::new(
        |request: &TransportRequest, _: &str| -> Option<TransportResponse> {
            (request.method == "PROPFIND").then(|| {
                TransportResponse::with_headers(
                    200,
                    b"<html><form>login</form></html>",
                    &[("content-type", "text/html")],
                )
            })
        },
    )]);
    assert!(s.run(|cb| client.test(cb)).error.is(WebDavErrorCode::Parse));
    let all = lines.borrow().join("\n");
    // (The scenarios really were logged, so the checks below look at something.)
    assert!(all.contains("PROPFIND (base) -> 401"), "{all}");
    assert!(all.contains("PUT Żółw.md -> 500"), "{all}");
    assert!(all.contains("timed out after"), "{all}");
    assert!(all.contains("not a WebDAV answer"), "{all}");
    let token = basic_auth("jan", PASSWORD)[6..].to_owned();
    assert!(!all.contains(PASSWORD), "{all}");
    assert!(!all.contains(&encoded), "{all}");
    assert!(!all.contains(&encoded.to_lowercase()), "{all}");
    assert!(!all.contains(&token), "{all}");
    assert!(
        !all.to_lowercase().contains("authorization: basic"),
        "{all}"
    );
}

// ---------------------------------------------------------------------------------------------
// Properties

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(300))]

        /// Whatever Polish name and bytes: a file put is the file got, listed, with its size.
        #[test]
        fn a_file_put_is_the_file_got(
            folder in "[a-zA-Z0-9ąęłóśżźćń]{0,10}",
            name in "[a-zA-Z0-9ąęłóśżźćń]{1,12}( [a-zA-Z0-9ąęłó]{1,8})?\\.md",
            data in proptest::collection::vec(any::<u8>(), 0..2000),
        ) {
            let s = Setup::new();
            let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            let put = s.run(|cb| s.client.put(&path, data.clone(), PutOptions::default(), cb));
            prop_assert!(!put.error.is_error(), "{}", put.error.message);
            let got = s.run(|cb| s.client.get(&path, GetOptions::default(), cb));
            prop_assert_eq!(&got.data, &data);
            prop_assert_eq!(&got.etag, &put.etag);
            let stat = s.run(|cb| s.client.stat(&path, cb));
            prop_assert_eq!(stat.entry.map(|e| e.size), Some(data.len() as i64));
            let listed = s.run(|cb| s.client.list(ListOptions::default(), cb));
            prop_assert!(!listed.error.is_error());
            prop_assert!(listed.entries.iter().any(|e| e.path == path && !e.is_dir));
        }

        /// A redirect to the very same address stays with the server.
        #[test]
        fn an_address_is_its_own_server(
            secure in any::<bool>(),
            host in "[a-z]{1,8}(\\.[a-z]{2,4})?",
            port in proptest::option::of(1025u16..60000),
            path in "(/[a-z]{1,6}){0,3}",
        ) {
            let scheme = if secure { "https" } else { "http" };
            let port = port.map_or_else(String::new, |p| format!(":{p}"));
            let url = format!("{scheme}://{host}{port}{path}/");
            prop_assert!(is_same_server(&url, &url));
            // Never down from https to http.
            if secure {
                prop_assert!(!is_same_server(&url, &url.replacen("https", "http", 1)));
            }
        }
    }
}
