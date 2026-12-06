//! tst_sync_encrypted's rows that sync devices through the fake WebDAV server with
//! `EncryptingTransport` in between — the server holds no plain name and no plain byte, yet
//! notes, folders, renames, deletions, merges, conflicts and large attachments in pieces travel
//! as without it; what is not the notebook's on the server is left alone, a file changed there
//! is never taken, a name too long to encrypt is one file's error, and a device with another key
//! sees an empty folder and deletes nothing — and the layer's own rows over a canned inner
//! transport (the listing, the limits, the upload read as it is sent, streamed downloads).

mod common;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::rc::Rc;

use brulion_sync::encryptingtransport::EncryptingTransport;
use brulion_sync::encryption::{self, Keys};
use brulion_sync::http::{BodyReader, HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::*;
use common::engine::{EventLoop, FOLDER, TestClock};
use common::fakeserver::{FakeOptions, FakeWebDavServer};
use common::webdav::{DavDevice, clock_now};

const MIB: i64 = 1024 * 1024;
const BASE: &str = "https://chmura.example.pl/remote.php/dav/files/jan/Notatki";

fn notebook_key(fill: u8) -> Vec<u8> {
    vec![fill; encryption::NOTEBOOK_KEY_SIZE]
}

fn pattern(size: usize, seed: usize) -> Vec<u8> {
    (0..size)
        .map(|i| ((i * 7919 + 13 + seed * 31) & 0xff) as u8)
        .collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// A device whose client reaches the server through `EncryptingTransport`.
struct EncryptedDevice {
    transport: Rc<EncryptingTransport>,
    dev: DavDevice,
}

impl EncryptedDevice {
    fn new(
        lp: &Rc<EventLoop>,
        clock: &TestClock,
        server: &Rc<FakeWebDavServer>,
        name: &str,
        files: &[(&str, &[u8])],
        key: &[u8],
    ) -> Self {
        let transport = Rc::new(EncryptingTransport::new(
            Some(server.as_transport()),
            &server.url(FOLDER),
            Keys::from_notebook_key(key),
        ));
        let client = Rc::new(WebDavClient::new(
            &server.url(FOLDER),
            &server.options.username,
            &server.options.password,
            Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
            lp.post(),
            clock_now(clock),
        ));
        let dev = DavDevice::new(lp, clock, Rc::clone(&client) as Rc<dyn Remote>, name, files);
        client.on_exchange(dev.engine.exchange_sink());
        Self { transport, dev }
    }

    fn sync(&self) -> SyncReport {
        self.dev.sync()
    }
}

fn ok(report: &SyncReport) -> bool {
    if report.failed() {
        eprintln!("{}", report.failure_message());
    }
    !report.failed()
}

/// The server's files of the notebook's folder whose names are not encrypted ones.
fn plain_names_on_server(server: &FakeWebDavServer, key: &[u8]) -> Vec<String> {
    let keys = Keys::from_notebook_key(key);
    server
        .files(FOLDER)
        .into_keys()
        .filter(|name| encryption::decrypt_path(&keys, name).is_none())
        .collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

/// Some server file of the notebook holds `bytes` as they are.
fn server_holds(server: &FakeWebDavServer, bytes: &[u8]) -> bool {
    server.files(FOLDER).into_keys().any(|name| {
        contains(
            &server
                .bytes(&format!("{FOLDER}/{name}"))
                .unwrap_or_default(),
            bytes,
        )
    })
}

fn server_path_of(plain: &str, key: &[u8]) -> String {
    format!(
        "{FOLDER}/{}",
        encryption::encrypt_path(&Keys::from_notebook_key(key), plain)
            .expect("an encryptable name")
    )
}

struct World {
    lp: Rc<EventLoop>,
    clock: TestClock,
    server: Rc<FakeWebDavServer>,
}

impl World {
    fn new() -> Self {
        Self::with(FakeOptions::default())
    }

    fn with(options: FakeOptions) -> Self {
        let lp = EventLoop::new();
        let server = FakeWebDavServer::with_options(&lp, options);
        Self {
            lp,
            clock: TestClock::default(),
            server,
        }
    }

    fn device(&self, name: &str, files: &[(&str, &[u8])]) -> EncryptedDevice {
        self.device_with_key(name, files, &notebook_key(b'k'))
    }

    fn device_with_key(&self, name: &str, files: &[(&str, &[u8])], key: &[u8]) -> EncryptedDevice {
        EncryptedDevice::new(&self.lp, &self.clock, &self.server, name, files, key)
    }
}

#[test]
fn two_devices_share_an_encrypted_notebook() {
    let w = World::new();
    w.server.mkdir(FOLDER);
    let photo = pattern(300 * 1024, 1);
    let a = w.device(
        "Laptop",
        &[
            ("Dziennik/2026-11-28.md", "- Zażółć gęślą jaźń\n".as_bytes()),
            ("Projekty/Łódź/plan.md", "# Plan\n- [ ] bilety\n".as_bytes()),
            ("assets/zdjęcie.jpg", &photo),
        ],
    );
    assert!(ok(&a.sync()));
    assert!(!w.server.files(FOLDER).is_empty());
    assert_eq!(
        plain_names_on_server(&w.server, &notebook_key(b'k')),
        Vec::<String>::new()
    );
    assert!(!server_holds(&w.server, "Zażółć".as_bytes()));
    assert!(!server_holds(&w.server, b"bilety"));
    assert!(!server_holds(&w.server, &photo[1000..1064]));

    let b = w.device("Telefon", &[]);
    let first = b.sync();
    assert!(ok(&first));
    assert_eq!(first.downloaded, 3);
    assert_eq!(
        b.dev.read("Dziennik/2026-11-28.md"),
        "- Zażółć gęślą jaźń\n"
    );
    assert_eq!(
        b.dev.read("Projekty/Łódź/plan.md"),
        "# Plan\n- [ ] bilety\n"
    );
    assert_eq!(b.dev.read_binary("assets/zdjęcie.jpg"), photo);
    // Settled: nothing more either way.
    assert_eq!(
        common::engine::counts(&a.sync()),
        common::engine::Counts::default()
    );
    assert_eq!(
        common::engine::counts(&b.sync()),
        common::engine::Counts::default()
    );
}

#[test]
fn changes_moves_deletions_and_conflicts() {
    let w = World::new();
    w.server.mkdir(FOLDER);
    let a = w.device(
        "Laptop",
        &[
            ("Stare/notatka.md", b"jeden\n"),
            ("lista.md", b"a\nb\nc\n"),
            ("usuń.md", b"x\n"),
        ],
    );
    assert!(ok(&a.sync()));
    let b = w.device("Telefon", &[]);
    assert!(ok(&b.sync()));

    // A renames a folder (one MOVE on the server) and deletes a note; B edits another.
    w.clock.advance(60_000);
    assert!(a.dev.rename("Stare", "Nowe"));
    assert!(a.dev.remove("usuń.md"));
    assert!(b.dev.write("lista.md", "a\nb\nc\nd z telefonu\n"));
    w.server.clear_log();
    assert!(ok(&a.sync()));
    assert_eq!(w.server.requests("MOVE").len(), 1);
    assert!(ok(&b.sync()));
    assert_eq!(b.dev.read("Nowe/notatka.md"), "jeden\n");
    assert!(!b.dev.files().contains_key("usuń.md"));
    assert!(ok(&a.sync()));
    assert_eq!(a.dev.read("lista.md"), "a\nb\nc\nd z telefonu\n");

    // Both change the same line: merged where they can be, a conflict copy where not.
    assert!(a.dev.write("lista.md", "A z laptopa\nb\nc\nd z telefonu\n"));
    assert!(
        b.dev
            .write("lista.md", "A z telefonu\nb\nc\nd z telefonu\n")
    );
    assert!(ok(&a.sync()));
    let conflicted = b.sync();
    assert!(ok(&conflicted));
    assert_eq!(conflicted.conflicts.len(), 1);
    assert!(ok(&a.sync()));
    assert_eq!(a.dev.files().len(), b.dev.files().len());
    assert_eq!(
        plain_names_on_server(&w.server, &notebook_key(b'k')),
        Vec::<String>::new()
    );
}

#[test]
fn large_attachments_in_pieces() {
    let w = World::with(FakeOptions {
        streams: true,
        ..FakeOptions::default()
    });
    w.server.mkdir(FOLDER);
    let film = pattern(20 * MIB as usize, 2);
    let a = w.device("Laptop", &[("Filmy/wakacje.mov", &film)]);
    a.dev.engine.set_stream_above(0);
    assert!(a.transport.streams());
    assert!(ok(&a.sync()));
    assert!(
        w.server.largest_payload() < MIB as usize,
        "{}",
        w.server.largest_payload()
    );
    assert_eq!(
        w.server
            .bytes(&server_path_of("Filmy/wakacje.mov", &notebook_key(b'k')))
            .expect("the file")
            .len() as i64,
        encryption::encrypted_size(film.len() as i64)
    );
    let b = w.device("Telefon", &[]);
    b.dev.engine.set_stream_above(0);
    assert!(ok(&b.sync()));
    assert_eq!(b.dev.read_binary("Filmy/wakacje.mov"), film);
    assert!(
        w.server.largest_payload() < MIB as usize,
        "{}",
        w.server.largest_payload()
    );
}

#[test]
fn what_is_not_the_notebooks_is_left_alone() {
    let w = World::new();
    w.server
        .put_text(&format!("{FOLDER}/.brulion/encryption.json"), "{}");
    w.server.put_text(
        &format!("{FOLDER}/README.txt"),
        "This folder is encrypted by Brulion.",
    );
    w.server
        .put_text(&format!("{FOLDER}/Notatka z innej aplikacji.md"), "jawna");
    let a = w.device("Laptop", &[("moja.md", b"moja\n")]);
    assert!(ok(&a.sync()));
    assert_eq!(
        a.dev.files().into_keys().collect::<Vec<_>>(),
        strings(&["moja.md"])
    );
    assert_eq!(
        w.server.text(&format!("{FOLDER}/README.txt")),
        Some("This folder is encrypted by Brulion.".to_owned())
    );
    assert_eq!(
        w.server
            .text(&format!("{FOLDER}/Notatka z innej aplikacji.md")),
        Some("jawna".to_owned())
    );
    assert_eq!(
        plain_names_on_server(&w.server, &notebook_key(b'k')).len(),
        3
    );
}

#[test]
fn a_file_changed_on_the_server_is_not_taken() {
    let w = World::new();
    w.server.mkdir(FOLDER);
    let a = w.device("Laptop", &[("a.md", b"pierwsza\n"), ("b.md", b"druga\n")]);
    assert!(ok(&a.sync()));
    let path = server_path_of("a.md", &notebook_key(b'k'));
    let mut changed = w.server.bytes(&path).expect("the file");
    let at = changed.len() - 3;
    changed[at] ^= 0x20;
    w.server.put_file(&path, &changed);
    let b = w.device("Telefon", &[]);
    let report = b.sync();
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].path, "a.md");
    assert!(
        report.errors[0].message.contains("cannot be decrypted"),
        "{}",
        report.errors[0].message
    );
    // (One file's error: never "locked", never the network.)
    assert_eq!(report.errors[0].code, "http");
    assert_eq!(
        b.dev.files().into_keys().collect::<Vec<_>>(),
        strings(&["b.md"])
    );
    // … and A, which has the file, keeps its own version.
    a.sync();
    assert_eq!(a.dev.read("a.md"), "pierwsza\n");
}

#[test]
fn a_name_too_long_to_encrypt_is_one_files_error() {
    let w = World::new();
    w.server.mkdir(FOLDER);
    let long_name = format!("{}.md", "ż".repeat(80)); // 163 bytes of UTF-8
    let a = w.device(
        "Laptop",
        &[
            (&long_name, "długa\n".as_bytes()),
            ("krótka.md", "krótka\n".as_bytes()),
        ],
    );
    let report = a.sync();
    assert!(ok(&report));
    assert_eq!(report.uploaded, 1);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].path, long_name);
    assert!(
        report.errors[0].message.contains("too long to encrypt"),
        "{}",
        report.errors[0].message
    );
    assert_eq!(report.errors[0].code, "http");
}

#[test]
fn another_key_sees_an_empty_folder() {
    let w = World::new();
    w.server.mkdir(FOLDER);
    let a = w.device("Laptop", &[("a.md", b"a\n"), ("b.md", b"b\n")]);
    assert!(ok(&a.sync()));
    let before: BTreeMap<String, String> = w.server.files(FOLDER);
    let stranger = w.device_with_key("Obcy", &[("c.md", b"c\n")], &notebook_key(b'z'));
    assert!(ok(&stranger.sync()));
    assert_eq!(
        stranger.dev.files().into_keys().collect::<Vec<_>>(),
        strings(&["c.md"])
    );
    // Nothing of A's was deleted or overwritten; the stranger's note sits beside them.
    let after = w.server.files(FOLDER);
    for (name, text) in &before {
        assert_eq!(after.get(name), Some(text));
    }
    assert_eq!(after.len(), before.len() + 1);
    assert!(ok(&a.sync()));
    assert_eq!(
        a.dev.files().into_keys().collect::<Vec<_>>(),
        strings(&["a.md", "b.md"])
    );
}

#[test]
fn streamed_downloads_changed_or_cut_are_refused() {
    for (name, cut) in [("a byte changed", false), ("the last chunk gone", true)] {
        let w = World::with(FakeOptions {
            streams: true,
            ..FakeOptions::default()
        });
        w.server.mkdir(FOLDER);
        let film = pattern(2 * encryption::CHUNK_SIZE + 500, 4);
        let a = w.device("Laptop", &[("film.mov", &film), ("notatka.md", b"n\n")]);
        assert!(ok(&a.sync()), "{name}");
        let path = server_path_of("film.mov", &notebook_key(b'k'));
        let mut stored = w.server.bytes(&path).expect("the file");
        if cut {
            stored.truncate(stored.len() - (500 + encryption::TAG_SIZE));
        } else {
            stored[encryption::HEADER_SIZE + 70000] ^= 1;
        }
        w.server.put_file(&path, &stored);
        let b = w.device("Telefon", &[]);
        b.dev.engine.set_stream_above(0);
        let report = b.sync();
        assert!(ok(&report), "{name}");
        assert_eq!(report.errors.len(), 1, "{name}");
        assert_eq!(report.errors[0].path, "film.mov", "{name}");
        assert_eq!(
            b.dev.files().into_keys().collect::<Vec<_>>(),
            strings(&["notatka.md"]),
            "{name}"
        );
        assert_eq!(b.dev.trash(), Vec::<String>::new(), "{name}"); // (no partial file anywhere)
    }
}

// ---------------------------------------------------------------------------------------------
// The layer over a canned inner transport

/// An inner transport that answers every request with `answer` (after recording it), at once.
struct Canned {
    answer: RefCell<TransportResponse>,
    sent: RefCell<Vec<(String, String)>>,
    streaming: Cell<bool>,
}

impl Canned {
    fn new(answer: TransportResponse) -> Rc<Self> {
        Rc::new(Self {
            answer: RefCell::new(answer),
            sent: RefCell::new(Vec::new()),
            streaming: Cell::new(false),
        })
    }
}

impl HttpTransport for Canned {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        self.sent
            .borrow_mut()
            .push((request.method.clone(), request.url.clone()));
        let answer = self.answer.borrow().clone();
        if let Some(sink) = &request.body_sink
            && (200..300).contains(&answer.status)
        {
            let mut r = answer;
            let body = std::mem::take(&mut r.body);
            for piece in body.chunks(1000) {
                if !sink(piece) {
                    done(TransportResponse {
                        network_error: "stopped by the sink".to_owned(),
                        ..TransportResponse::default()
                    });
                    return;
                }
            }
            done(r);
            return;
        }
        done(answer);
    }

    fn streams(&self) -> bool {
        self.streaming.get()
    }
}

fn request_for(method: &str, path: &str) -> TransportRequest {
    TransportRequest::new(method, &format!("{BASE}/{path}"))
}

/// `request` sent through `transport`, its answer (synchronous inner transports only).
fn ask(transport: &EncryptingTransport, request: TransportRequest) -> TransportResponse {
    let answer: Rc<RefCell<TransportResponse>> = Rc::default();
    let a = Rc::clone(&answer);
    transport.send(request, Box::new(move |r| *a.borrow_mut() = r));
    let out = answer.borrow().clone();
    out
}

fn layer(inner: &Rc<Canned>) -> EncryptingTransport {
    EncryptingTransport::new(
        Some(Rc::clone(inner) as Rc<dyn HttpTransport>),
        BASE,
        Keys::from_notebook_key(&notebook_key(b'k')),
    )
}

#[test]
fn requests_outside_the_folder_are_refused_by_the_layer() {
    let w = World::new();
    let transport = EncryptingTransport::new(
        Some(w.server.as_transport()),
        &w.server.url(FOLDER),
        Keys::from_notebook_key(&notebook_key(b'k')),
    );
    let request = TransportRequest::new("GET", &format!("{}/a.md", w.server.url("Inny")));
    assert_eq!(transport.encrypted(request).unwrap_err().status, 403);
    // The folder itself goes as it is; below it every name is encrypted.
    let folder_url = format!("{}/", w.server.url(FOLDER));
    let sent = transport
        .encrypted(TransportRequest::new("GET", &folder_url))
        .expect("the folder itself");
    assert_eq!(sent.url, folder_url);
    let sent = transport
        .encrypted(TransportRequest::new(
            "GET",
            &format!("{}/Dziennik/", w.server.url(FOLDER)),
        ))
        .expect("a folder below");
    assert!(!sent.url.contains("Dziennik"));
    assert!(sent.url.ends_with('/'));
}

#[test]
fn an_upload_is_encrypted_as_it_is_read() {
    let w = World::new();
    let transport = EncryptingTransport::new(
        Some(w.server.as_transport()),
        &w.server.url(FOLDER),
        Keys::from_notebook_key(&notebook_key(b'k')),
    );
    let film = pattern(3 * encryption::CHUNK_SIZE + 77, 3);
    let mut request = TransportRequest::new("PUT", &format!("{}/film.mov", w.server.url(FOLDER)));
    request.body_reader = Some(BodyReader {
        reader: Box::new(Cursor::new(film.clone())),
        size: film.len() as i64,
    });
    let mut sent = transport.encrypted(request).expect("a PUT");
    let mut device = sent.body_reader.take().expect("a body reader");
    // The Content-Length.
    assert_eq!(device.size, encryption::encrypted_size(film.len() as i64));
    let mut body = Vec::new();
    let mut piece = [0u8; 1000];
    loop {
        let n = device.reader.read(&mut piece).expect("a piece");
        if n == 0 {
            break;
        }
        body.extend_from_slice(&piece[..n]);
    }
    assert_eq!(body.len() as i64, device.size);
    let keys = Keys::from_notebook_key(&notebook_key(b'k'));
    assert_eq!(
        encryption::open(&keys, &body).expect("opens").as_slice(),
        film.as_slice()
    );

    // A file that shrank after its size was taken: the body fails (a read error), it is never
    // sent shorter than its Content-Length as if that were all of it.
    let mut request = TransportRequest::new("PUT", &format!("{}/film.mov", w.server.url(FOLDER)));
    request.body_reader = Some(BodyReader {
        reader: Box::new(Cursor::new(film[..1000].to_vec())),
        size: 5000,
    });
    let mut cut = transport
        .encrypted(request)
        .expect("a PUT")
        .body_reader
        .take()
        .expect("a reader");
    assert_eq!(cut.size, encryption::encrypted_size(5000));
    let mut chunk = [0u8; 4096];
    let mut total = 0i64;
    let failed = loop {
        match cut.reader.read(&mut chunk) {
            Ok(0) => break false,
            Ok(n) => total += n as i64,
            Err(_) => break true,
        }
    };
    assert!(failed);
    assert!(total < cut.size);
}

#[test]
fn a_listing_is_rewritten_by_the_layer() {
    let keys = Keys::from_notebook_key(&notebook_key(b'k'));
    let base = "/remote.php/dav/files/jan/Notatki";
    let resource = |href: String, dir: bool, size: i64| DavResource {
        href,
        is_collection: dir,
        size,
        etag: "e1".into(),
        ..DavResource::default()
    };
    let body = write_multistatus(&[
        resource(format!("{base}/"), true, 0),
        resource(
            format!(
                "{base}/{}/",
                encryption::encrypt_name(&keys, "Łódź").unwrap()
            ),
            true,
            0,
        ),
        resource(
            format!(
                "{base}/{}",
                encryption::encrypt_name(&keys, "a.md").unwrap()
            ),
            false,
            encryption::encrypted_size(5),
        ),
        resource(
            format!(
                "{base}/{}",
                encryption::encrypt_name(&keys, "zły rozmiar.md").unwrap()
            ),
            false,
            47,
        ), // no file has it
        resource(format!("{base}/README.txt"), false, 10),
        resource("/remote.php/dav/files/jan/Inny/x".into(), false, 49), // outside
    ]);
    let inner = Canned::new(TransportResponse::with_status(207, &body));
    let transport = layer(&inner);
    let answer = ask(&transport, request_for("PROPFIND", ""));
    assert_eq!(answer.status, 207);
    let listed = parse_multistatus(&answer.body);
    assert!(listed.ok());
    let hrefs: Vec<String> = listed
        .resources
        .iter()
        .map(|r| format!("{} {}", r.href, r.size))
        .collect();
    assert_eq!(
        hrefs,
        vec![
            format!("{base}/ 0"),
            format!("{base}/%C5%81%C3%B3d%C5%BA/ 0"),
            format!("{base}/a.md 5"),
        ]
    );
    // Answers that are not listings go back as they came.
    *inner.answer.borrow_mut() = TransportResponse::with_status(404, b"");
    assert_eq!(ask(&transport, request_for("PROPFIND", "Brak")).status, 404);
    *inner.answer.borrow_mut() = TransportResponse::with_status(207, b"<html>login</html>");
    assert_eq!(
        ask(&transport, request_for("PROPFIND", "")).body,
        b"<html>login</html>"
    );
}

#[test]
fn request_limits_and_refusals_of_the_layer() {
    let inner = Canned::new(TransportResponse::with_status(201, b""));
    let transport = layer(&inner);
    let mut get = request_for("GET", "a.md");
    get.max_body_bytes = 1000;
    assert_eq!(
        transport.encrypted(get).expect("a GET").max_body_bytes,
        encryption::encrypted_size(1000)
    );
    let mut list = request_for("PROPFIND", "");
    list.max_body_bytes = 1000;
    assert_eq!(
        transport
            .encrypted(list)
            .expect("a PROPFIND")
            .max_body_bytes,
        3000
    );
    // A MOVE whose destination cannot be encrypted goes nowhere.
    let mut mv = request_for("MOVE", "a.md");
    mv.headers = vec![(
        "Destination".to_owned(),
        format!("{BASE}/{}", "x".repeat(150)),
    )];
    let moved = ask(&transport, mv);
    assert_eq!(moved.status, 400);
    assert!(moved.reason.contains("too long"));
    assert!(inner.sent.borrow().is_empty());
    // A DELETE goes with its path encrypted, its answer as it came.
    assert_eq!(ask(&transport, request_for("DELETE", "a.md")).status, 201);
    assert!(!inner.sent.borrow().last().expect("sent").1.contains("a.md"));
    // No transport behind it: a network error.
    let alone = EncryptingTransport::new(None, BASE, Keys::from_notebook_key(&notebook_key(b'k')));
    assert!(
        !ask(&alone, request_for("GET", "a.md"))
            .network_error
            .is_empty()
    );
}

#[test]
fn streamed_downloads_refused_or_failed() {
    let keys = Keys::from_notebook_key(&notebook_key(b'k'));
    let inner = Canned::new(TransportResponse::with_status(
        200,
        &encryption::seal(&keys, &pattern(5000, 9), None),
    ));
    inner.streaming.set(true);
    let transport = layer(&inner);
    assert!(transport.streams());
    // The client's sink refuses a piece: the download stops.
    let mut get = request_for("GET", "a.md");
    let pieces = Rc::new(Cell::new(0));
    let p = Rc::clone(&pieces);
    get.body_sink = Some(Rc::new(move |_: &[u8]| {
        p.set(p.get() + 1);
        p.get() < 1
    }));
    assert!(!ask(&transport, get).network_error.is_empty());
    // A failed answer goes back as it came, nothing handed to the sink.
    *inner.answer.borrow_mut() = TransportResponse::with_status(500, b"");
    let received = Rc::new(RefCell::new(Vec::<u8>::new()));
    let r = Rc::clone(&received);
    let mut get = request_for("GET", "a.md");
    get.body_sink = Some(Rc::new(move |piece: &[u8]| {
        r.borrow_mut().extend_from_slice(piece);
        true
    }));
    assert_eq!(ask(&transport, get).status, 500);
    assert!(received.borrow().is_empty());
    // A whole download of a failed answer, too.
    assert_eq!(ask(&transport, request_for("GET", "a.md")).status, 500);
}
