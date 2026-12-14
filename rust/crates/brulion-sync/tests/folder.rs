//! tst_sync_folder: the sync with a folder of this device — `FolderDavTransport` answering
//! WebDAV over a `FolderStorage` (statuses, conditions), the WebDAV client over it, and the engine
//! keeping a vault in sync with a `LocalFolderStorage`: the same engine as Nextcloud's, with a
//! folder that cannot be read never taken for an empty one.
//!
//! The C++ file's four rows about the worker thread (`answersOnTheOwnerThread`,
//! `destroyedWithRequestsQueued`, `piecesAreHandedOverOnTheOwnerThread`'s thread half,
//! `destroyedWhileAPieceWaits`) have no counterpart: the transport answers from the host's loop on
//! the core's thread, a worker is the host's (R7); the loop-order half of the first and the
//! pieces of the third are ported.

mod common;

use std::cell::{Cell, RefCell};
use std::io::{Cursor, Read};
use std::rc::Rc;

use brulion_sync::foldertransport::answer;
use brulion_sync::http::{
    BodyReader, HttpTransport, STREAM_PIECE_BYTES, TransportRequest, TransportResponse,
};
use brulion_sync::*;
use common::engine::{Counts, TestClock, c};
use common::webdav::{DavDevice, TempDir, clock_now, files_below, write_file_behind};

const ID: &str = "5f2a9c0d1e3b4a76";
const MIB: i64 = 1024 * 1024;
const FOLDER_TIME: i64 = 1_790_000_000_000; // 2026-09-21

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

// ---------------------------------------------------------------------------------------------
// Doubles

/// A storage around `LocalFolderStorage` whose operations can be made to fail, or to say they
/// cannot move (Android's document providers).
struct TestStorage {
    inner: LocalFolderStorage,
    stat_error: RefCell<FolderError>,
    list_error: RefCell<FolderError>,
    write_error: RefCell<FolderError>,
    can_create_root: Cell<bool>,
    can_move: Cell<bool>,
    /// False: as a storage that reads and writes files whole.
    streaming: Cell<bool>,
    /// The largest file read or written whole.
    largest_whole: Cell<i64>,
    /// The largest piece read or written.
    largest_piece: Cell<i64>,
    pieces_read: Cell<i32>,
    moves: Cell<i32>,
}

impl TestStorage {
    fn new(root: &str) -> Rc<Self> {
        Rc::new(Self {
            inner: LocalFolderStorage::new(root),
            stat_error: RefCell::new(FolderError::default()),
            list_error: RefCell::new(FolderError::default()),
            write_error: RefCell::new(FolderError::default()),
            can_create_root: Cell::new(true),
            can_move: Cell::new(true),
            streaming: Cell::new(true),
            largest_whole: Cell::new(0),
            largest_piece: Cell::new(0),
            pieces_read: Cell::new(0),
            moves: Cell::new(0),
        })
    }
}

impl std::fmt::Debug for TestStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TestStorage")
    }
}

impl FolderStorage for TestStorage {
    fn describe(&self) -> String {
        self.inner.describe()
    }

    fn stat(&self, path: &str) -> FolderStatResult {
        let error = self.stat_error.borrow().clone();
        if error.is_error() {
            return FolderStatResult { entry: None, error };
        }
        self.inner.stat(path)
    }

    fn list(&self, folder: &str) -> FolderListResult {
        let error = self.list_error.borrow().clone();
        if error.is_error() {
            return FolderListResult {
                entries: Vec::new(),
                error,
            };
        }
        self.inner.list(folder)
    }

    fn read(&self, path: &str, max_bytes: i64) -> FolderReadResult {
        let read = self.inner.read(path, max_bytes);
        self.largest_whole
            .set(self.largest_whole.get().max(read.data.len() as i64));
        read
    }

    fn write(&self, path: &str, data: &[u8]) -> FolderStatResult {
        self.largest_whole
            .set(self.largest_whole.get().max(data.len() as i64));
        let error = self.write_error.borrow().clone();
        if error.is_error() {
            return FolderStatResult { entry: None, error };
        }
        self.inner.write(path, data)
    }

    fn streams(&self) -> bool {
        self.streaming.get()
    }

    fn read_into(&self, path: &str, max_bytes: i64, sink: PieceSink<'_>) -> FolderError {
        if !self.streaming.get() {
            // (FolderStorage's own: through `read`, the whole file.)
            let read = self.read(path, max_bytes);
            if read.error.is_error() {
                return read.error;
            }
            for piece in read.data.chunks(STREAM_PIECE_BYTES) {
                if !sink(piece) {
                    return FolderError::make(
                        FolderErrorCode::Failed,
                        format!("The piece read from {path} was not kept"),
                    );
                }
            }
            return FolderError::default();
        }
        self.inner.read_into(path, max_bytes, &mut |piece: &[u8]| {
            self.largest_piece
                .set(self.largest_piece.get().max(piece.len() as i64));
            self.pieces_read.set(self.pieces_read.get() + 1);
            sink(piece)
        })
    }

    fn write_from(&self, path: &str, source: PieceSource<'_>) -> FolderStatResult {
        if !self.streaming.get() {
            let mut data = Vec::new();
            loop {
                match source() {
                    None => {
                        return FolderStatResult {
                            entry: None,
                            error: FolderError::make(
                                FolderErrorCode::Failed,
                                format!("The body for {path} could not be read"),
                            ),
                        };
                    }
                    Some(piece) if piece.is_empty() => break,
                    Some(piece) => data.extend_from_slice(&piece),
                }
            }
            return self.write(path, &data);
        }
        let error = self.write_error.borrow().clone();
        if error.is_error() {
            return FolderStatResult { entry: None, error };
        }
        self.inner.write_from(path, &mut || {
            let piece = source();
            if let Some(piece) = &piece {
                self.largest_piece
                    .set(self.largest_piece.get().max(piece.len() as i64));
            }
            piece
        })
    }

    fn make_folder(&self, path: &str) -> FolderError {
        if path.is_empty() && !self.can_create_root.get() {
            return FolderError::make(
                FolderErrorCode::NotAllowed,
                "the picked folder itself cannot be made",
            );
        }
        self.inner.make_folder(path)
    }

    fn remove(&self, path: &str) -> FolderError {
        self.inner.remove(path)
    }

    fn move_path(&self, from: &str, to: &str, overwrite: bool) -> FolderError {
        self.moves.set(self.moves.get() + 1);
        if !self.can_move.get() {
            return FolderError::make(
                FolderErrorCode::Unsupported,
                "This folder cannot move files",
            );
        }
        self.inner.move_path(from, to, overwrite)
    }
}

/// An upload's body that cannot be read past `fail_at` bytes (a file that went away half-way).
struct FailingDevice {
    pos: i64,
    fail_at: i64,
}

impl Read for FailingDevice {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.fail_at {
            return Err(std::io::Error::other("the file went away"));
        }
        let n = (buf.len() as i64).min(self.fail_at - self.pos) as usize;
        buf[..n].fill(b'z');
        self.pos += n as i64;
        Ok(n)
    }
}

fn pattern(size: i64, seed: i64) -> Vec<u8> {
    (0..size)
        .map(|i| ((i * 7919 + 13 + seed * 31) & 0xff) as u8)
        .collect()
}

fn request(method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> TransportRequest {
    let mut r = TransportRequest::new(
        method,
        &join_url(&device_folder_url(ID), path, path.ends_with('/')),
    );
    r.headers = headers
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
        .collect();
    r.body = body.to_vec();
    r
}

/// One request answered at once (`FolderDavTransport::answer`).
fn ask(storage: &dyn FolderStorage, r: &mut TransportRequest) -> TransportResponse {
    answer(storage, &url_pathname(&device_folder_url(ID)), r)
}

fn ask_with(
    storage: &dyn FolderStorage,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> TransportResponse {
    ask(storage, &mut request(method, path, headers, body))
}

fn href_names(response: &TransportResponse) -> Vec<String> {
    let parsed = parse_multistatus(&response.body);
    let base = url_pathname(&device_folder_url(ID));
    let mut out: Vec<String> = parsed
        .resources
        .iter()
        .map(|res| {
            let rel = relative_to(&url_pathname(&res.href), &base);
            format!(
                "{}{}",
                rel.unwrap_or_else(|| "?".to_owned()),
                if res.is_collection { "/" } else { "" }
            )
        })
        .collect();
    out.sort();
    out
}

fn read_file(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// A vault and a folder of the device, synced by an engine through FolderDavTransport

struct FolderDevice {
    dev: DavDevice,
    clock: TestClock,
    /// (Removed with the device.)
    _tmp: TempDir,
    folder_root: String,
    storage: Rc<TestStorage>,
    transport: Rc<FolderDavTransport>,
    folder_time: Cell<i64>,
}

impl FolderDevice {
    fn new(vault_files: &[(&str, &[u8])], folder_files: &[(&str, &[u8])]) -> Self {
        let lp = common::engine::EventLoop::new();
        let clock = TestClock::default();
        let tmp = TempDir::new("folder");
        let folder_root = tmp.join("folder");
        for (rel, bytes) in folder_files {
            assert!(write_file_behind(&folder_root, rel, bytes, FOLDER_TIME));
        }
        std::fs::create_dir_all(&folder_root).expect("the folder");
        let storage = TestStorage::new(&folder_root);
        let transport = Rc::new(FolderDavTransport::new(
            Some(Rc::clone(&storage) as Rc<dyn FolderStorage>),
            &device_folder_url(ID),
            lp.post(),
        ));
        let client = Rc::new(WebDavClient::new(
            &device_folder_url(ID),
            "device",
            "",
            Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
            lp.post(),
            clock_now(&clock),
        ));
        client.set_list_concurrency(1);
        let dev = DavDevice::new(
            &lp,
            &clock,
            client.clone() as Rc<dyn Remote>,
            "Telefon",
            vault_files,
        );
        dev.engine.set_concurrency(1);
        client.on_exchange(dev.engine.exchange_sink());
        Self {
            dev,
            clock,
            _tmp: tmp,
            folder_root,
            storage,
            transport,
            folder_time: Cell::new(FOLDER_TIME),
        }
    }

    fn sync(&self) -> SyncReport {
        self.dev.sync()
    }

    /// A file as Syncthing would write it into the folder (its own modification time).
    fn write_in_folder(&self, rel: &str, text: &str) {
        self.folder_time.set(self.folder_time.get() + 60_000);
        assert!(write_file_behind(
            &self.folder_root,
            rel,
            text.as_bytes(),
            self.folder_time.get()
        ));
    }

    fn folder_text(&self, rel: &str) -> String {
        String::from_utf8_lossy(&read_file(&format!("{}/{rel}", self.folder_root))).into_owned()
    }

    fn folder_files(&self) -> Vec<String> {
        files_below(&self.folder_root)
    }

    fn vault_files(&self) -> Vec<String> {
        self.dev.file_paths()
    }
}

// ---------------------------------------------------------------------------------------------
// Addresses

#[test]
fn urls() {
    assert_eq!(device_folder_url("abc"), "brulion-folder://device/abc");
    assert!(is_device_folder_url("brulion-folder://device/abc"));
    assert!(is_device_folder_url("BRULION-FOLDER://device/abc"));
    assert!(!is_device_folder_url(
        "https://chmura.example.pl/remote.php/dav/files/jan"
    ));
    let uri = "content://com.android.externalstorage.documents/tree/primary%3ABrulion";
    assert_eq!(device_folder_id(uri).chars().count(), 16);
    assert_eq!(device_folder_id(uri), device_folder_id(uri));
    assert_ne!(device_folder_id(uri), device_folder_id(&format!("{uri}2")));
    // (An id is percent-encoded.)
    assert_eq!(
        device_folder_url("a b/ż"),
        "brulion-folder://device/a%20b%2F%C5%BC"
    );
}

#[test]
fn etags() {
    let entry = |name: &str, is_dir: bool, size: i64, mtime: i64| FolderEntry {
        name: name.to_owned(),
        is_dir,
        size,
        mtime,
    };
    assert_eq!(
        brulion_sync::foldertransport::etag_of(&entry("a.md", false, 10, 0x1f)),
        "1f-a"
    );
    assert_eq!(
        brulion_sync::foldertransport::etag_of(&entry("Dziennik", true, 0, 0x1f)),
        "d1f"
    );
    // A change of size or time is a new version.
    let etag =
        |size, mtime| brulion_sync::foldertransport::etag_of(&entry("a", false, size, mtime));
    assert_ne!(etag(10, 5), etag(11, 5));
    assert_ne!(etag(10, 5), etag(10, 6));
}

// ---------------------------------------------------------------------------------------------
// The transport alone

#[test]
fn propfind() {
    let tmp = TempDir::new("propfind");
    assert!(write_file_behind(
        &tmp.path(),
        "Zażółć gęślą jaźń.md",
        "# Pchnąć\n".as_bytes(),
        0
    ));
    assert!(write_file_behind(
        &tmp.path(),
        "Dziennik/2026-11-22.md",
        "- [ ] łódź\n".as_bytes(),
        0
    ));
    std::fs::create_dir_all(tmp.join("Pusty folder")).expect("a folder");
    let storage = LocalFolderStorage::new(&tmp.path());

    let root = ask_with(&storage, "PROPFIND", "", &[("Depth", "1")], b"");
    assert_eq!(root.status, 207);
    assert!(parse_multistatus(&root.body).ok());
    assert_eq!(
        href_names(&root),
        strings(&["/", "Dziennik/", "Pusty folder/", "Zażółć gęślą jaźń.md"])
    );

    let folder = ask_with(&storage, "PROPFIND", "Dziennik/", &[("Depth", "1")], b"");
    assert_eq!(folder.status, 207);
    assert_eq!(
        href_names(&folder),
        strings(&["Dziennik/", "Dziennik/2026-11-22.md"])
    );
    let resources = parse_multistatus(&folder.body).resources;
    let file = resources.iter().find(|r| !r.is_collection).expect("a file");
    assert_eq!(file.size, "- [ ] łódź\n".len() as i64);
    assert!(!file.etag.is_empty());
    assert!(file.mtime > 0);

    // Depth 0: the entry alone; no depth (infinity) is refused as Nextcloud does.
    assert_eq!(
        href_names(&ask_with(
            &storage,
            "PROPFIND",
            "Dziennik/",
            &[("Depth", "0")],
            b""
        )),
        strings(&["Dziennik/"])
    );
    assert_eq!(
        ask_with(&storage, "PROPFIND", "Dziennik/", &[], b"").status,
        403
    );
    assert_eq!(
        ask_with(&storage, "PROPFIND", "Brak/", &[("Depth", "1")], b"").status,
        404
    );
}

#[test]
fn get_and_put() {
    let tmp = TempDir::new("getput");
    assert!(write_file_behind(
        &tmp.path(),
        "Notatka.md",
        "stara treść\n".as_bytes(),
        0
    ));
    let storage = LocalFolderStorage::new(&tmp.path());

    let got = ask_with(&storage, "GET", "Notatka.md", &[], b"");
    assert_eq!(got.status, 200);
    assert_eq!(got.body, "stara treść\n".as_bytes());
    let etag = normalize_etag(&got.header("etag"));
    assert!(!etag.is_empty());
    assert_eq!(ask_with(&storage, "GET", "Brak.md", &[], b"").status, 404);

    // Conditions: another version, or a file that exists for "create only".
    assert_eq!(
        ask_with(
            &storage,
            "PUT",
            "Notatka.md",
            &[("If-Match", "\"0-0\"")],
            b"x"
        )
        .status,
        412
    );
    assert_eq!(
        ask_with(
            &storage,
            "PUT",
            "Notatka.md",
            &[("If-None-Match", "*")],
            b"x"
        )
        .status,
        412
    );
    let quoted = quote_etag(&etag);
    assert_eq!(
        ask_with(&storage, "PUT", "Nowa.md", &[("If-Match", &quoted)], b"x").status,
        412
    );
    assert_eq!(
        storage.read("Notatka.md", 1000).data,
        "stara treść\n".as_bytes()
    );

    let replaced = ask_with(
        &storage,
        "PUT",
        "Notatka.md",
        &[("If-Match", &quoted)],
        "nowa treść\n".as_bytes(),
    );
    assert_eq!(replaced.status, 204);
    assert!(!replaced.header("etag").is_empty());
    assert_eq!(
        storage.read("Notatka.md", 1000).data,
        "nowa treść\n".as_bytes()
    );

    let created = ask_with(&storage, "PUT", "Źródła/łąka.md", &[], b"x");
    assert_eq!(created.status, 409); // no parent folder: the client makes it first
    assert_eq!(ask_with(&storage, "MKCOL", "Źródła/", &[], b"").status, 201);
    assert_eq!(
        ask_with(
            &storage,
            "PUT",
            "Źródła/łąka.md",
            &[("If-None-Match", "*")],
            b"x"
        )
        .status,
        201
    );
    assert!(std::path::Path::new(&tmp.join("Źródła/łąka.md")).exists());
    // A folder is not a file.
    assert_eq!(ask_with(&storage, "PUT", "Źródła", &[], b"x").status, 405);
    assert_eq!(ask_with(&storage, "GET", "Źródła", &[], b"").status, 405);
}

#[test]
fn folders() {
    let tmp = TempDir::new("folders");
    let storage = LocalFolderStorage::new(&tmp.path());
    assert_eq!(
        ask_with(&storage, "MKCOL", "Projekty/", &[], b"").status,
        201
    );
    assert_eq!(
        ask_with(&storage, "MKCOL", "Projekty/", &[], b"").status,
        405
    );
    assert_eq!(
        ask_with(&storage, "MKCOL", "Brak/Głęboko/", &[], b"").status,
        409
    );
    // The folder itself exists: MKCOL of the base answers 405 (the client's ensure_base()).
    assert_eq!(ask_with(&storage, "MKCOL", "", &[], b"").status, 405);

    assert!(write_file_behind(
        &tmp.path(),
        "Projekty/Plan.md",
        b"plan",
        0
    ));
    let plan = storage.stat("Projekty/Plan.md").entry.expect("the file");
    assert_eq!(
        ask_with(
            &storage,
            "DELETE",
            "Projekty/Plan.md",
            &[("If-Match", "\"zła\"")],
            b""
        )
        .status,
        412
    );
    let quoted = quote_etag(&brulion_sync::foldertransport::etag_of(&plan));
    assert_eq!(
        ask_with(
            &storage,
            "DELETE",
            "Projekty/Plan.md",
            &[("If-Match", &quoted)],
            b""
        )
        .status,
        204
    );
    assert!(!std::path::Path::new(&tmp.join("Projekty/Plan.md")).exists());
    assert_eq!(
        ask_with(&storage, "DELETE", "Projekty/Plan.md", &[], b"").status,
        404
    );
    // Never the folder itself.
    assert_eq!(ask_with(&storage, "DELETE", "", &[], b"").status, 403);
    assert!(std::path::Path::new(&tmp.path()).exists());
}

#[test]
fn move_requests() {
    let tmp = TempDir::new("move");
    assert!(write_file_behind(&tmp.path(), "A/notatka.md", b"a", 0));
    assert!(write_file_behind(&tmp.path(), "B/inna.md", b"b", 0));
    let storage = LocalFolderStorage::new(&tmp.path());
    let destination = |path: &str| join_url(&device_folder_url(ID), path, false);
    let mv = |storage: &dyn FolderStorage, from: &str, headers: &[(&str, &str)]| {
        ask_with(storage, "MOVE", from, headers, b"").status
    };
    let to = destination("B/inna.md");
    assert_eq!(
        mv(
            &storage,
            "A/notatka.md",
            &[("Destination", &to), ("Overwrite", "F")]
        ),
        412
    );
    let to = destination("C/x.md");
    assert_eq!(mv(&storage, "A/notatka.md", &[("Destination", &to)]), 409);
    let to = destination("A/w środku");
    assert_eq!(mv(&storage, "A/", &[("Destination", &to)]), 403);
    assert_eq!(
        mv(
            &storage,
            "A/notatka.md",
            &[(
                "Destination",
                "https://chmura.example.pl/remote.php/dav/files/jan/x.md"
            )]
        ),
        502
    );
    let to = destination("B/przeniesiona.md");
    assert_eq!(
        mv(
            &storage,
            "A/notatka.md",
            &[("Destination", &to), ("Overwrite", "F")]
        ),
        201
    );
    assert!(std::path::Path::new(&tmp.join("B/przeniesiona.md")).exists());
    let to = destination("B/inna.md");
    assert_eq!(
        mv(
            &storage,
            "B/przeniesiona.md",
            &[("Destination", &to), ("Overwrite", "T")]
        ),
        204
    );
    assert_eq!(storage.read("B/inna.md", 10).data, b"a");

    // Storage that cannot move: 405, and the engine copies and deletes instead.
    let cannot = TestStorage::new(&tmp.path());
    cannot.can_move.set(false);
    let to = destination("A/z.md");
    assert_eq!(
        mv(cannot.as_ref(), "B/inna.md", &[("Destination", &to)]),
        405
    );
}

#[test]
fn refuses_what_is_outside() {
    for (name, url) in [
        (
            "another folder",
            "brulion-folder://device/0000000000000000/a.md".to_owned(),
        ),
        ("above", "brulion-folder://device/a.md".to_owned()),
        ("dot dot", format!("{}/../0000/a.md", device_folder_url(ID))),
        (
            "dot dot encoded",
            format!("{}/%2E%2E/a.md", device_folder_url(ID)),
        ),
    ] {
        let tmp = TempDir::new("outside");
        assert!(write_file_behind(&tmp.path(), "a.md", "poza".as_bytes(), 0));
        let root = tmp.join("folder");
        std::fs::create_dir_all(&root).expect("a folder");
        let storage = LocalFolderStorage::new(&root);
        let mut r = TransportRequest::new("GET", &url);
        let response = ask(&storage, &mut r);
        assert!(
            response.status == 403 || response.status == 404,
            "{name}: {}",
            response.status
        );
        assert_ne!(response.body, "poza".as_bytes(), "{name}");
    }
}

#[test]
fn storage_failures() {
    for (name, code, status) in [
        ("permission taken back", FolderErrorCode::NotAllowed, 403),
        ("storage removed", FolderErrorCode::Unavailable, 503),
        ("read failed", FolderErrorCode::Failed, 500),
    ] {
        let tmp = TempDir::new("failures");
        let storage = TestStorage::new(&tmp.path());
        *storage.list_error.borrow_mut() = FolderError::make(code, "nie można");
        let listing = ask_with(storage.as_ref(), "PROPFIND", "", &[("Depth", "1")], b"");
        assert_eq!(listing.status, status, "{name}");
        assert_eq!(
            String::from_utf8_lossy(&listing.body),
            "nie można",
            "{name}"
        );
        *storage.list_error.borrow_mut() = FolderError::default();
        *storage.write_error.borrow_mut() = FolderError::make(code, "zapis");
        assert_eq!(
            ask_with(storage.as_ref(), "PUT", "a.md", &[], b"x").status,
            status,
            "{name}"
        );
    }
}

#[test]
fn too_large_answer() {
    let tmp = TempDir::new("toolarge");
    assert!(write_file_behind(
        &tmp.path(),
        "duży.bin",
        &vec![b'x'; 5000],
        0
    ));
    let storage = LocalFolderStorage::new(&tmp.path());
    let mut r = request("GET", "duży.bin", &[], b"");
    r.max_body_bytes = 1000;
    let response = ask(&storage, &mut r);
    assert!(response.too_large);
    assert_eq!(response.status, 0);
}

// ---------------------------------------------------------------------------------------------
// The transport on the host's loop

#[test]
fn answers_from_the_loop_in_order_never_inside_send() {
    let lp = common::engine::EventLoop::new();
    let tmp = TempDir::new("loop");
    assert!(write_file_behind(&tmp.path(), "a.md", "ą".as_bytes(), 0));
    let storage = TestStorage::new(&tmp.path());
    let transport = FolderDavTransport::new(
        Some(Rc::clone(&storage) as Rc<dyn FolderStorage>),
        &device_folder_url(ID),
        lp.post(),
    );
    let order: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    for i in 0..5 {
        let order = Rc::clone(&order);
        transport.send(
            request("GET", "a.md", &[], b""),
            Box::new(move |r| order.borrow_mut().push(format!("{i}:{}", r.status))),
        );
    }
    assert!(order.borrow().is_empty()); // never inside send()
    assert!(lp.run_until(|| order.borrow().len() == 5));
    assert_eq!(
        *order.borrow(),
        strings(&["0:200", "1:200", "2:200", "3:200", "4:200"])
    );
}

#[test]
fn answers_from_the_event_loop() {
    let lp = common::engine::EventLoop::new();
    let tmp = TempDir::new("loop2");
    let storage = TestStorage::new(&tmp.path());
    let transport = FolderDavTransport::new(
        Some(Rc::clone(&storage) as Rc<dyn FolderStorage>),
        &device_folder_url(ID),
        lp.post(),
    );
    let status = Rc::new(Cell::new(0));
    let s = Rc::clone(&status);
    transport.send(
        request("MKCOL", "Nowy/", &[], b""),
        Box::new(move |r| s.set(r.status)),
    );
    assert_eq!(status.get(), 0); // still from the event loop
    assert!(lp.run_until(|| status.get() != 0));
    assert_eq!(status.get(), 201);
}

#[test]
fn a_transport_without_a_folder_fails_every_request() {
    let lp = common::engine::EventLoop::new();
    let transport = FolderDavTransport::new(None, &device_folder_url(ID), lp.post());
    assert!(!transport.streams());
    let got: Rc<RefCell<Option<TransportResponse>>> = Rc::new(RefCell::new(None));
    let g = Rc::clone(&got);
    transport.send(
        request("GET", "a.md", &[], b""),
        Box::new(move |r| *g.borrow_mut() = Some(r)),
    );
    assert!(lp.run_until(|| got.borrow().is_some()));
    let response = got.borrow_mut().take().expect("an answer");
    assert_eq!(response.status, 0);
    assert_eq!(response.network_error, "No folder");
}

// ---------------------------------------------------------------------------------------------
// The WebDAV client over it

#[test]
fn client() {
    let lp = common::engine::EventLoop::new();
    let clock = TestClock::default();
    let tmp = TempDir::new("client");
    assert!(write_file_behind(
        &tmp.path(),
        "Dziennik/2026-11-22.md",
        "- [ ] kupić żółty ser\n".as_bytes(),
        0
    ));
    assert!(write_file_behind(
        &tmp.path(),
        "Strona główna.md",
        "# Brulion\n".as_bytes(),
        0
    ));
    let storage: Rc<dyn FolderStorage> = Rc::new(LocalFolderStorage::new(&tmp.path()));
    let transport: Rc<dyn HttpTransport> = Rc::new(FolderDavTransport::new(
        Some(storage),
        &device_folder_url(ID),
        lp.post(),
    ));
    let client = WebDavClient::new(
        &device_folder_url(ID),
        "device",
        "",
        Some(transport),
        lp.post(),
        clock_now(&clock),
    );
    client.set_list_concurrency(1);

    let listed = common::webdav::await_(&lp, |cb| client.list(ListOptions::default(), cb));
    assert!(!listed.error.is_error(), "{}", listed.error.message);
    let paths: Vec<String> = listed
        .entries
        .iter()
        .map(|e| format!("{}{}", e.path, if e.is_dir { "/" } else { "" }))
        .collect();
    assert_eq!(
        paths,
        strings(&["Dziennik/", "Dziennik/2026-11-22.md", "Strona główna.md"])
    );

    let put = common::webdav::await_(&lp, |cb| {
        client.put(
            "Nowy/Głęboki/łąka.md",
            b"trawa".to_vec(),
            PutOptions::default(),
            cb,
        )
    });
    assert!(!put.error.is_error(), "{}", put.error.message);
    assert!(!put.etag.is_empty());
    let got = common::webdav::await_(&lp, |cb| {
        client.get("Nowy/Głęboki/łąka.md", GetOptions::default(), cb)
    });
    assert_eq!(got.data, b"trawa");
    assert_eq!(got.etag, put.etag);

    let tested = common::webdav::await_(&lp, |cb| client.test(cb));
    assert!(tested.ok);
}

// ---------------------------------------------------------------------------------------------
// The engine

#[test]
fn first_sync_fetches_the_folder() {
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\x01";
    let d = FolderDevice::new(
        &[],
        &[
            ("Strona główna.md", "# Brulion\n".as_bytes()),
            ("Dziennik/2026-11-22.md", "- [ ] żółw\n".as_bytes()),
            ("obrazek.png", png),
        ],
    );
    let report = d.sync();
    assert!(!report.failed(), "{}", report.failure_message());
    assert_eq!(common::engine::counts(&report), c(0, 3, 0, 0, 0, 0, 0));
    assert_eq!(d.dev.read("Dziennik/2026-11-22.md"), "- [ ] żółw\n");
    assert_eq!(d.dev.read_binary("obrazek.png"), png);
    // Nothing to do the second time.
    assert_eq!(common::engine::counts(&d.sync()), Counts::default());
}

#[test]
fn first_sync_fills_an_empty_folder() {
    let d = FolderDevice::new(
        &[
            ("Strona główna.md", "# Brulion\n".as_bytes()),
            ("Projekty/Łódź.md", "rejs\n".as_bytes()),
        ],
        &[],
    );
    let report = d.sync();
    assert!(!report.failed(), "{}", report.failure_message());
    assert_eq!(common::engine::counts(&report), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(d.folder_text("Projekty/Łódź.md"), "rejs\n");
    assert_eq!(common::engine::counts(&d.sync()), Counts::default());
}

#[test]
fn changes_travel_both_ways() {
    let d = FolderDevice::new(&[("Notatka.md", "jeden\ndwa\ntrzy\n".as_bytes())], &[]);
    assert!(!d.sync().failed());
    // Syncthing brings a new note and a change to the third line; the app changes the first.
    d.write_in_folder("Z komputera.md", "napisane na komputerze\n");
    d.write_in_folder("Notatka.md", "jeden\ndwa\ntrzy — z komputera\n");
    d.clock.advance(60_000);
    assert!(d.dev.write("Notatka.md", "jeden — z telefonu\ndwa\ntrzy\n"));
    let report = d.sync();
    assert!(!report.failed(), "{}", report.failure_message());
    assert_eq!(report.downloaded, 1);
    assert_eq!(report.merged, 1);
    assert_eq!(report.conflicts.len(), 0);
    let merged = "jeden — z telefonu\ndwa\ntrzy — z komputera\n";
    assert_eq!(d.dev.read("Notatka.md"), merged);
    assert_eq!(d.folder_text("Notatka.md"), merged);
    assert_eq!(d.dev.read("Z komputera.md"), "napisane na komputerze\n");
    assert_eq!(common::engine::counts(&d.sync()), Counts::default());
}

#[test]
fn conflict_keeps_both_versions() {
    let d = FolderDevice::new(&[("Lista.md", "mleko\n".as_bytes())], &[]);
    assert!(!d.sync().failed());
    d.write_in_folder("Lista.md", "mleko owsiane\n");
    d.clock.advance(60_000);
    assert!(d.dev.write("Lista.md", "mleko krowie\n"));
    let report = d.sync();
    assert!(!report.failed(), "{}", report.failure_message());
    assert_eq!(report.conflicts.len(), 1);
    assert_eq!(d.dev.read("Lista.md"), "mleko krowie\n");
    assert_eq!(d.folder_text("Lista.md"), "mleko krowie\n");
    // The folder's version is kept as a conflict copy on both sides.
    let copies: Vec<String> = d
        .folder_files()
        .into_iter()
        .filter(|p| p.contains(".conflict-"))
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(d.folder_text(&copies[0]), "mleko owsiane\n");
    assert!(d.vault_files().contains(&copies[0]));
}

#[test]
fn deletions_travel() {
    let d = FolderDevice::new(&[("a.md", b"a"), ("b.md", b"b"), ("c.md", b"c")], &[]);
    assert!(!d.sync().failed());
    std::fs::remove_file(format!("{}/a.md", d.folder_root)).expect("deleted");
    assert!(d.dev.remove("b.md"));
    let report = d.sync();
    assert!(!report.failed(), "{}", report.failure_message());
    assert_eq!(report.deleted_local, 1);
    assert_eq!(report.deleted_remote, 1);
    assert_eq!(d.vault_files(), strings(&["c.md"]));
    assert_eq!(d.folder_files(), strings(&["c.md"]));
}

#[test]
fn comments_sync_with_a_device_folder() {
    const FIRST: &str = ".brulion/comments/20261129-101200-ania-k3f9.md";
    const SECOND: &str = ".brulion/comments/20261130-080000-ola-zz11.md";
    let first_v1 = "---\nnote: Żółw.md\nauthor: Ania\n---\nZażółć gęślą jaźń.\n";
    let first_v2 = "---\nnote: Żółw.md\nauthor: Ania\nresolved: true\n---\nŹdźbło poprawione.\n";
    let second = "---\nnote: Żółw.md\nauthor: Ola\n---\nKomentarz z folderu: ąćęłńóśźż.\n";

    let d = FolderDevice::new(
        &[
            ("Żółw.md", "- notatka\n".as_bytes()),
            (FIRST, first_v1.as_bytes()),
            (".brulion/comments/.ukryty.md", b"ukryty"),
        ],
        &[],
    );
    let first_sync = d.sync();
    assert!(!first_sync.failed(), "{}", first_sync.failure_message());
    assert_eq!(common::engine::counts(&first_sync), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(d.folder_text(FIRST), first_v1);
    assert!(!d.folder_files().iter().any(|p| p.contains(".ukryty")));

    // Edit propagates from vault to folder, and a comment created in the folder reaches the vault.
    d.clock.advance(60_000);
    assert!(d.dev.write(FIRST, first_v2));
    d.write_in_folder(SECOND, second);
    let second_sync = d.sync();
    assert!(!second_sync.failed(), "{}", second_sync.failure_message());
    assert_eq!(common::engine::counts(&second_sync), c(1, 1, 0, 0, 0, 0, 0));
    assert_eq!(d.folder_text(FIRST), first_v2);
    assert_eq!(d.dev.read(SECOND), second);

    // Deletions propagate in both directions.
    assert!(d.dev.remove(FIRST));
    std::fs::remove_file(format!("{}/{SECOND}", d.folder_root)).expect("deleted");
    let third_sync = d.sync();
    assert!(!third_sync.failed(), "{}", third_sync.failure_message());
    assert_eq!(common::engine::counts(&third_sync), c(0, 0, 1, 1, 0, 0, 0));
    assert_eq!(d.folder_files(), strings(&["Żółw.md"]));
    assert!(!d.dev.vault.borrow_mut().exists(FIRST));
    assert!(!d.dev.vault.borrow_mut().exists(SECOND));
    assert_eq!(common::engine::counts(&d.sync()), Counts::default());
}

#[test]
fn chat_threads_sync_with_a_device_folder() {
    const FIRST: &str = ".brulion/chats/watek-1.json";
    const SECOND: &str = ".brulion/chats/watek-2.json";
    let first_v1 = "{\n  \"id\": \"watek-1\",\n  \"title\": \"Zażółć gęślą jaźń\"\n}";
    let first_v2 = "{\n  \"id\": \"watek-1\",\n  \"title\": \"Źdźbło poprawione\"\n}";
    let second = "{\n  \"id\": \"watek-2\",\n  \"title\": \"Z folderu: ąćęłńóśźż\"\n}";

    let d = FolderDevice::new(
        &[
            ("Żółw.md", "- notatka\n".as_bytes()),
            (FIRST, first_v1.as_bytes()),
            (".brulion/chats/.watek-1.json.tmp", b"{}"),
            (".brulion/chats/notatka.txt", b"tekst"),
            (".brulion/chats/archiwum/stary.json", b"{}"),
        ],
        &[],
    );
    let first_sync = d.sync();
    assert!(!first_sync.failed(), "{}", first_sync.failure_message());
    assert_eq!(common::engine::counts(&first_sync), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(d.folder_text(FIRST), first_v1);
    assert_eq!(d.folder_files(), strings(&[FIRST, "Żółw.md"]));

    // The app's edit (behind the vault) reaches the folder, and a thread another device wrote
    // into the folder reaches the vault.
    d.clock.advance(60_000);
    d.dev.write_behind(FIRST, first_v2.as_bytes());
    d.write_in_folder(SECOND, second);
    let second_sync = d.sync();
    assert!(!second_sync.failed(), "{}", second_sync.failure_message());
    assert_eq!(common::engine::counts(&second_sync), c(1, 1, 0, 0, 0, 0, 0));
    assert_eq!(d.folder_text(FIRST), first_v2);
    assert_eq!(d.dev.read(SECOND), second);

    // Deletions propagate in both directions: the app deletes a thread behind the vault, another
    // device deletes the other one in the folder.
    assert!(brulion_vault::VaultFs::remove_file(
        &d.dev.fs,
        &format!("{}/{FIRST}", common::engine::ROOT)
    ));
    std::fs::remove_file(format!("{}/{SECOND}", d.folder_root)).expect("deleted");
    let third_sync = d.sync();
    assert!(!third_sync.failed(), "{}", third_sync.failure_message());
    assert_eq!(common::engine::counts(&third_sync), c(0, 0, 1, 1, 0, 0, 0));
    assert_eq!(d.folder_files(), strings(&["Żółw.md"]));
    assert!(!d.dev.vault.borrow_mut().exists(FIRST));
    assert!(!d.dev.vault.borrow_mut().exists(SECOND));
    assert!(!d.dev.files().contains_key(SECOND));
    assert!(d.dev.files().contains_key(".brulion/chats/notatka.txt"));
    assert_eq!(common::engine::counts(&d.sync()), Counts::default());
}

#[test]
fn renamed_folder_moves() {
    for (name, can_move) in [("the storage moves", true), ("copy and delete", false)] {
        let d = FolderDevice::new(&[("Stare/1.md", b"jeden"), ("Stare/2.md", b"dwa")], &[]);
        d.storage.can_move.set(can_move);
        assert!(!d.sync().failed(), "{name}");
        assert!(d.dev.rename("Stare", "Nowe"), "{name}");
        let report = d.sync();
        assert!(!report.failed(), "{name}: {}", report.failure_message());
        assert_eq!(
            d.folder_files(),
            strings(&["Nowe/1.md", "Nowe/2.md"]),
            "{name}"
        );
        assert_eq!(d.storage.moves.get(), 1, "{name}");
        assert_eq!(
            common::engine::counts(&d.sync()),
            Counts::default(),
            "{name}"
        );
    }
}

/// A folder that cannot be read is never an empty one: nothing is deleted in the notebook.
#[test]
fn unreadable_folder_deletes_nothing() {
    for (name, code, webdav) in [
        (
            "permission taken back",
            FolderErrorCode::NotAllowed,
            WebDavErrorCode::Forbidden,
        ),
        (
            "storage removed",
            FolderErrorCode::Unavailable,
            WebDavErrorCode::Server,
        ),
    ] {
        let d = FolderDevice::new(&[("a.md", b"a"), ("b.md", b"b")], &[]);
        assert!(!d.sync().failed(), "{name}");
        *d.storage.list_error.borrow_mut() = FolderError::make(code, "brak dostępu");
        let report = d.sync();
        assert!(report.failed(), "{name}");
        assert_eq!(report.remote_error.code, webdav, "{name}");
        assert_eq!(report.deleted_local, 0, "{name}");
        assert_eq!(d.vault_files(), strings(&["a.md", "b.md"]), "{name}");
        // Access back: nothing to do.
        *d.storage.list_error.borrow_mut() = FolderError::default();
        assert_eq!(
            common::engine::counts(&d.sync()),
            Counts::default(),
            "{name}"
        );
    }
}

/// The picked folder deleted (Android cannot make it again): the run fails, nothing deleted.
#[test]
fn vanished_folder_deletes_nothing() {
    let d = FolderDevice::new(&[("a.md", b"a"), ("b.md", b"b")], &[]);
    assert!(!d.sync().failed());
    d.storage.can_create_root.set(false);
    std::fs::remove_dir_all(&d.folder_root).expect("removed");
    let report = d.sync();
    assert!(report.failed());
    assert_eq!(report.remote_error.code, WebDavErrorCode::Forbidden);
    assert_eq!(d.vault_files(), strings(&["a.md", "b.md"]));
    assert!(!std::path::Path::new(&d.folder_root).exists());
}

/// A folder emptied behind the app's back (a card swapped, an empty folder picked by mistake):
/// the engine's guard refuses to mirror it.
#[test]
fn emptied_folder_is_refused() {
    let d = FolderDevice::new(&[("a.md", b"a"), ("b.md", b"b"), ("c.md", b"c")], &[]);
    assert!(!d.sync().failed());
    std::fs::remove_dir_all(&d.folder_root).expect("removed");
    std::fs::create_dir_all(&d.folder_root).expect("made");
    let report = d.sync();
    assert!(report.failed());
    assert_eq!(report.sync_error.code, SyncErrorCode::RemoteEmpty);
    assert_eq!(d.vault_files(), strings(&["a.md", "b.md", "c.md"]));
}

#[test]
fn write_failure_is_per_file() {
    let d = FolderDevice::new(&[("a.md", b"a")], &[]);
    assert!(!d.sync().failed());
    assert!(d.dev.write("a.md", "zmiana"));
    *d.storage.write_error.borrow_mut() = FolderError::make(FolderErrorCode::Failed, "dysk pełny");
    let failed = d.sync();
    assert_eq!(failed.errors.len(), 1);
    *d.storage.write_error.borrow_mut() = FolderError::default();
    let retried = d.sync();
    assert!(!retried.failed(), "{}", retried.failure_message());
    assert_eq!(retried.uploaded, 1);
    assert_eq!(d.folder_text("a.md"), "zmiana");
}

#[test]
fn synchronous_transport_syncs_too() {
    // (The transport answers from the loop in every case here: the C++'s synchronous mode.)
    let d = FolderDevice::new(&[("a.md", b"a")], &[("b.md", b"b")]);
    let report = d.sync();
    assert!(!report.failed(), "{}", report.failure_message());
    assert_eq!(common::engine::counts(&report), c(1, 1, 0, 0, 0, 0, 0));
}

// ---------------------------------------------------------------------------------------------
// Large files in pieces

#[test]
fn large_files_travel_in_pieces() {
    let film = pattern(20 * MIB, 1);
    let scan = pattern(12 * MIB, 2);
    let d = FolderDevice::new(
        &[
            ("Filmy/wakacje.mov", &film),
            ("Notatka.md", "Zażółć\n".as_bytes()),
        ],
        &[("Skany/umowa.pdf", &scan)],
    );
    assert!(d.transport.streams());
    let report = d.sync();
    assert!(!report.failed(), "{}", report.failure_message());
    assert_eq!(
        read_file(&format!("{}/Filmy/wakacje.mov", d.folder_root)),
        film
    );
    assert_eq!(d.dev.read_binary("Skany/umowa.pdf"), scan);
    // Neither file was held whole on its way: pieces of at most 256 KiB.
    assert!(
        d.storage.largest_whole.get() < MIB,
        "{}",
        d.storage.largest_whole.get()
    );
    assert!(d.storage.largest_piece.get() > 0);
    assert!(d.storage.largest_piece.get() <= STREAM_PIECE_BYTES as i64);
}

#[test]
fn a_storage_that_does_not_stream_gets_whole_files() {
    let film = pattern(6 * MIB, 3);
    let d = FolderDevice::new(&[("wideo.mov", &film)], &[]);
    d.storage.streaming.set(false);
    assert!(!d.transport.streams());
    let report = d.sync();
    assert!(!report.failed(), "{}", report.failure_message());
    assert_eq!(read_file(&format!("{}/wideo.mov", d.folder_root)), film);
    assert_eq!(d.storage.largest_whole.get(), film.len() as i64);
    assert_eq!(d.storage.largest_piece.get(), 0);
}

#[test]
fn pieces_are_handed_to_the_sink() {
    let tmp = TempDir::new("pieces");
    let photo = pattern(3 * MIB + 17, 4);
    assert!(write_file_behind(&tmp.path(), "zdjęcie.jpg", &photo, 0));
    let storage = TestStorage::new(&tmp.path());
    let received = Rc::new(RefCell::new(Vec::<u8>::new()));
    let largest = Rc::new(Cell::new(0usize));
    let (r1, l1) = (Rc::clone(&received), Rc::clone(&largest));
    let mut r = request("GET", "zdjęcie.jpg", &[], b"");
    r.body_sink = Some(Rc::new(move |piece: &[u8]| {
        l1.set(l1.get().max(piece.len()));
        r1.borrow_mut().extend_from_slice(piece);
        true
    }));
    let answer = ask(storage.as_ref(), &mut r);
    assert_eq!(answer.status, 200);
    assert!(answer.body.is_empty());
    assert!(!answer.header("etag").is_empty());
    assert_eq!(*received.borrow(), photo);
    assert!(largest.get() <= STREAM_PIECE_BYTES);
}

#[test]
fn a_refused_piece_stops_the_download() {
    let tmp = TempDir::new("refused");
    assert!(write_file_behind(
        &tmp.path(),
        "a.bin",
        &pattern(2 * MIB, 5),
        0
    ));
    let storage = TestStorage::new(&tmp.path());
    let pieces = Rc::new(Cell::new(0));
    let p = Rc::clone(&pieces);
    let mut r = request("GET", "a.bin", &[], b"");
    // A full disk at the second.
    r.body_sink = Some(Rc::new(move |_: &[u8]| {
        p.set(p.get() + 1);
        p.get() < 2
    }));
    let answer = ask(storage.as_ref(), &mut r);
    assert_eq!(pieces.get(), 2);
    assert_eq!(answer.status, 0);
    assert!(!answer.network_error.is_empty());
}

#[test]
fn a_storage_that_does_not_stream_answers_pieces_too() {
    // `answer()` with a sink or a body reader over a storage that reads and writes files whole
    // (the trait's own `read_into` and `write_from`).
    let tmp = TempDir::new("whole");
    let storage = TestStorage::new(&tmp.path());
    storage.streaming.set(false);
    let photo = pattern(MIB + 3, 8);
    assert!(write_file_behind(&tmp.path(), "zdjęcie.jpg", &photo, 0));
    let received = Rc::new(RefCell::new(Vec::<u8>::new()));
    let largest = Rc::new(Cell::new(0usize));
    let (r1, l1) = (Rc::clone(&received), Rc::clone(&largest));
    let mut r = request("GET", "zdjęcie.jpg", &[], b"");
    r.body_sink = Some(Rc::new(move |piece: &[u8]| {
        l1.set(l1.get().max(piece.len()));
        r1.borrow_mut().extend_from_slice(piece);
        true
    }));
    assert_eq!(ask(storage.as_ref(), &mut r).status, 200);
    assert_eq!(*received.borrow(), photo);
    assert_eq!(largest.get(), STREAM_PIECE_BYTES);
    assert_eq!(storage.largest_whole.get(), photo.len() as i64);
    // A file of whole pieces: one call per piece, no empty one after them.
    assert!(write_file_behind(
        &tmp.path(),
        "równo.bin",
        &pattern(2 * STREAM_PIECE_BYTES as i64, 3),
        0
    ));
    let calls = Rc::new(Cell::new(0));
    let c1 = Rc::clone(&calls);
    let mut even = request("GET", "równo.bin", &[], b"");
    even.body_sink = Some(Rc::new(move |piece: &[u8]| {
        c1.set(c1.get() + 1);
        !piece.is_empty()
    }));
    assert_eq!(ask(storage.as_ref(), &mut even).status, 200);
    assert_eq!(calls.get(), 2);
    r.body_sink = Some(Rc::new(|_: &[u8]| false));
    assert!(!ask(storage.as_ref(), &mut r).network_error.is_empty());

    let mut put = request("PUT", "kopia.jpg", &[], b"");
    put.body_reader = Some(BodyReader {
        reader: Box::new(Cursor::new(photo.clone())),
        size: photo.len() as i64,
    });
    assert_eq!(ask(storage.as_ref(), &mut put).status, 201);
    assert_eq!(read_file(&tmp.join("kopia.jpg")), photo);
    put.body_reader = Some(BodyReader {
        reader: Box::new(FailingDevice {
            pos: 0,
            fail_at: MIB,
        }),
        size: 3 * MIB,
    });
    assert!(ask(storage.as_ref(), &mut put).status >= 400);
    assert_eq!(read_file(&tmp.join("kopia.jpg")), photo); // as it was
}

#[test]
fn an_upload_read_in_pieces() {
    let tmp = TempDir::new("upload");
    let storage = LocalFolderStorage::new(&tmp.path());
    let film = pattern(5 * MIB + 3, 7);
    let mut r = request("PUT", "film.mov", &[], b"");
    r.body_reader = Some(BodyReader {
        reader: Box::new(Cursor::new(film.clone())),
        size: film.len() as i64,
    });
    assert_eq!(ask(&storage, &mut r).status, 201);
    assert_eq!(read_file(&tmp.join("film.mov")), film);
}

#[test]
fn an_upload_that_fails_half_way_leaves_no_file() {
    let tmp = TempDir::new("halfway");
    assert!(write_file_behind(
        &tmp.path(),
        "stary.mov",
        "poprzednia wersja".as_bytes(),
        0
    ));
    let storage = LocalFolderStorage::new(&tmp.path());
    for name in ["nowy.mov", "stary.mov"] {
        let mut r = request("PUT", name, &[], b"");
        r.body_reader = Some(BodyReader {
            reader: Box::new(FailingDevice {
                pos: 0,
                fail_at: MIB,
            }),
            size: 3 * MIB,
        });
        let response = ask(&storage, &mut r);
        assert!(response.status >= 400, "{name}: {}", response.status);
    }
    assert!(!std::path::Path::new(&tmp.join("nowy.mov")).exists());
    assert_eq!(
        read_file(&tmp.join("stary.mov")),
        "poprzednia wersja".as_bytes()
    );
    assert_eq!(files_below(&tmp.path()), strings(&["stary.mov"]));
}

#[test]
fn an_upload_shorter_than_its_size_is_refused() {
    let tmp = TempDir::new("short");
    let storage = LocalFolderStorage::new(&tmp.path());
    let all = pattern(1000, 0);
    let mut r = request("PUT", "krótki.bin", &[], b"");
    // (No longer at its start: 990 bytes left of 1000.)
    r.body_reader = Some(BodyReader {
        reader: Box::new(Cursor::new(all[10..].to_vec())),
        size: 1000,
    });
    assert!(ask(&storage, &mut r).status >= 400);
    assert!(!std::path::Path::new(&tmp.join("krótki.bin")).exists());
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(100))]

        /// A file put to a folder of the device is the file read, with the ETag the PUT gave
        /// (modification time and size), and a request outside the folder is refused.
        #[test]
        fn a_put_file_is_the_file_got(
            name in "[a-zA-Z0-9ąęłóśżźćń]{1,12}\\.md",
            data in proptest::collection::vec(any::<u8>(), 0..3000),
        ) {
            let tmp = TempDir::new("prop");
            let storage = LocalFolderStorage::new(&tmp.path());
            let put = ask_with(&storage, "PUT", &name, &[], &data);
            prop_assert_eq!(put.status, 201);
            let got = ask_with(&storage, "GET", &name, &[], b"");
            prop_assert_eq!(got.status, 200);
            prop_assert_eq!(&got.body, &data);
            prop_assert_eq!(got.header("etag"), put.header("etag"));
            let mut outside = TransportRequest::new("GET", "brulion-folder://device/0000/a.md");
            prop_assert_eq!(ask(&storage, &mut outside).status, 403);
        }
    }
}
