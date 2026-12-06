//! The WebDAV client (`webdavclient.h`; Nextcloud, ownCloud, any RFC 4918 server) on top of an
//! [`HttpTransport`]: HTTP Basic auth, paths relative to the base URL with every segment
//! percent-encoded. Every operation is asynchronous: its callback runs exactly once, from the
//! event loop (never inside the call), and only while the client lives. Failures are values
//! ([`WebDavError`]), never panics.
//!
//! Requests carry `X-Requested-With: XMLHttpRequest` (Nextcloud then answers 401 without a
//! browser login prompt) and a time limit for the transport to enforce: the base timeout (60 s)
//! plus, for transfers, the time the payload takes at `min_bytes_per_second` (16 KiB/s) — a
//! stalled connection fails as Timeout instead of hanging the sync.
//!
//! The client implements the engine's [`Remote`]; what only the app asks of it — a connection
//! test, a folder's creation, a file's earlier versions — are methods of its own.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::rc::{Rc, Weak};
use std::sync::LazyLock;

use brulion_log::{Level, ScopedSecret, format_bytes, format_ms};
use brulion_qt::to_percent_encoding;
use brulion_qurl::{ParsingMode, Url, from_percent_encoding};
use brulion_util::paths;
use regex::Regex;

use crate::davxml::{DavResource, parse_multistatus, propfind_body, versions_propfind_body};
use crate::errors::{WebDavError, WebDavErrorCode};
use crate::http::{BodyReader, HttpTransport, PieceFn, TransportRequest, TransportResponse};
use crate::pool::{Done, JobPool};
use crate::remote::{
    Callback, GetOptions, GetResult, HttpExchange, ListOptions, ListResult, MoveOptions, Post,
    PutOptions, PutResult, Remote, RemoveOptions, Sink, StatResult, UploadSource,
};
use crate::request::{Exchange, NowMs, send_request};
use crate::synctypes::RemoteEntry;
use crate::url::{
    basic_auth, href_pathname, join_url, normalize_etag, quote_etag, relative_to,
    trim_trailing_slashes, url_pathname,
};

/// Downloads of unknown size get this many times the base timeout.
const UNKNOWN_SIZE_FACTOR: i64 = 10;
/// Bound for creating missing ancestors of the base URL.
const MAX_BASE_DEPTH: i32 = 32;
/// Answers slower than this get an info line in the log (normal mode).
const SLOW_ANSWER_MS: i64 = 5000;
/// The largest answers accepted. A folder's listing takes some 600 bytes for an entry: this is a
/// folder of two hundred thousand files. Every other answer is a status with, at most, an error
/// page.
const MAX_LISTING_BYTES: i64 = 128 * 1024 * 1024;
const MAX_STATUS_BYTES: i64 = 1024 * 1024;
/// What a download may hold above its expected size when that is small.
const DOWNLOAD_SLACK_BYTES: i64 = 1024 * 1024;

/// `WebDavTestResult`.
#[derive(Debug, Clone, Default)]
pub struct WebDavTestResult {
    pub ok: bool,
    /// When not `ok`: Auth (401), Forbidden, NotFound, Network, Timeout, Parse, …
    pub error: WebDavError,
}

/// Where a listing gives up (error Oversized): more than any notebook holds, and what a server
/// that invents a folder in every folder would otherwise go on listing for ever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListLimits {
    /// Segments of the deepest path; a folder that deep is one too many.
    pub max_depth: i32,
    /// Files and folders in all.
    pub max_entries: i64,
}

impl Default for ListLimits {
    fn default() -> Self {
        Self {
            max_depth: 64,
            max_entries: 500_000,
        }
    }
}

/// An earlier content of a file that Nextcloud keeps (files_versions).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileVersion {
    /// Its name under the file's versions ([`WebDavClient::get_version`]).
    pub id: String,
    /// When it was written (ms since epoch).
    pub mtime: i64,
    pub size: i64,
    /// Who wrote it (nc:version-author: a user id; "" before Nextcloud 28).
    pub author: String,
}

/// `VersionsResult`.
#[derive(Debug, Clone)]
pub struct VersionsResult {
    /// Newest first.
    pub versions: Vec<FileVersion>,
    /// False: the server keeps none (no oc:fileid, or no Nextcloud versions there).
    pub supported: bool,
    pub error: WebDavError,
}

/// The client's lines for the event log, category "brulion.net": a debug line per request
/// (method, path relative to the base, status, ms, bytes — never headers or bodies), an info line
/// for answers slower than 5 s, a warning for timeouts and network failures.
pub type NetLogSink = Rc<dyn Fn(Level, &str)>;
/// Gets every finished request (the engine collects its statistics from it).
pub type ExchangeSink = Rc<dyn Fn(&HttpExchange)>;

type PropfindCallback = Box<dyn FnOnce(WebDavError, Vec<DavResource>)>;

static ORIGIN_AND_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^([a-z][a-z0-9+.\-]*://[^/]+)(/.*)$").expect("regex"));

/// "https://h/a/b/" → "https://h/a/"; `None` at the root.
fn parent_url(url: &str) -> Option<String> {
    let (origin, rest) = match ORIGIN_AND_PATH.captures(url) {
        Some(c) => (c[1].to_owned(), c[2].to_owned()),
        None => (String::new(), url.to_owned()),
    };
    let path = trim_trailing_slashes(&rest);
    match path.rfind('/') {
        Some(slash) if slash > 0 => Some(format!("{origin}{}/", &path[..slash])),
        _ => None,
    }
}

fn entry_for(path: &str, res: &DavResource) -> RemoteEntry {
    RemoteEntry {
        path: path.to_owned(),
        is_dir: res.is_collection,
        etag: res.etag.clone(),
        mtime: res.mtime,
        size: if res.is_collection { 0 } else { res.size },
        file_id: res.file_id.clone(),
    }
}

/// The normalised ETag of an answer: the `first` header, else `second` ("" when neither is sent).
fn etag_of(response: &TransportResponse, first: &str, second: &str) -> String {
    let mut etag = response.header(first);
    if etag.is_empty() {
        etag = response.header(second);
    }
    normalize_etag(&etag)
}

/// State of one `list()` call.
struct ListRun {
    options: ListOptions,
    done: RefCell<Option<Callback<ListResult>>>,
    pool: JobPool,
    entries: RefCell<Vec<RemoteEntry>>,
    seen: RefCell<HashSet<String>>,
    error: RefCell<WebDavError>,
    folders_done: Cell<i32>,
    /// Including the base folder.
    folders_known: Cell<i32>,
}

/// An upload's body: `data`, or (`source` set) a reader of `size` bytes opened for each attempt.
struct PutBody {
    data: Vec<u8>,
    source: Option<UploadSource>,
    size: i64,
    /// Why the source could not be sent ("" while it could): the upload fails as Cancelled.
    refused: RefCell<String>,
}

/// An upload's reader that checks it is as long as announced: it ends the transfer (an error to
/// the transport) and says why in `body.refused` when it is not.
struct SizedReader {
    inner: Box<dyn Read>,
    left: i64,
    body: Rc<PutBody>,
}

impl SizedReader {
    fn refuse(&self, why: String) -> std::io::Error {
        *self.body.refused.borrow_mut() = why.clone();
        std::io::Error::other(why)
    }
}

impl Read for SizedReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            // The end: the source must have nothing more.
            let mut probe = [0u8; 1];
            return match self.inner.read(&mut probe) {
                Ok(0) => Ok(0),
                Ok(_) => Err(self.refuse(format!(
                    "The file to upload changed its size (more than {} bytes)",
                    self.body.size
                ))),
                Err(e) => Err(self.refuse(format!("The file to upload cannot be read: {e}"))),
            };
        }
        let want = usize::try_from(self.left)
            .unwrap_or(usize::MAX)
            .min(buf.len());
        match self.inner.read(&mut buf[..want]) {
            Ok(0) => Err(self.refuse(format!(
                "The file to upload changed its size (less than {} bytes)",
                self.body.size
            ))),
            Ok(n) => {
                self.left -= n as i64;
                Ok(n)
            }
            Err(e) => Err(self.refuse(format!("The file to upload cannot be read: {e}"))),
        }
    }
}

struct State {
    log_tag: String,
    /// Open requests: id → "METHOD path", in sending order.
    in_flight: BTreeMap<u64, String>,
    next_request_id: u64,
    last_activity: i64,
    timeout_ms: i32,
    min_bytes_per_second: i64,
    list_concurrency: i32,
    list_limits: ListLimits,
    /// Folders known to exist on the server ("" = base).
    known_dirs: HashSet<String>,
    /// Normalised path → path as spelled on the server, when they differ (NFD names).
    remote_names: HashMap<String, String>,
}

/// One request to send ([`Inner::request`]).
struct Req {
    method: &'static str,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    timeout_ms: i32,
    max_body: i64,
    body_reader: Option<BodyReader>,
    sink: Option<PieceFn>,
}

impl Req {
    fn new(method: &'static str, url: String, timeout_ms: i32, max_body: i64) -> Self {
        Self {
            method,
            url,
            headers: Vec::new(),
            body: Vec::new(),
            timeout_ms,
            max_body,
            body_reader: None,
            sink: None,
        }
    }

    fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }
}

struct Inner {
    base_url: String,
    username: String,
    authorization: String,
    _secret_password: ScopedSecret<'static>,
    _secret_token: ScopedSecret<'static>,
    transport: Option<Rc<dyn HttpTransport>>,
    post: Post,
    now: NowMs,
    base_pathname: String,
    st: RefCell<State>,
    exchange_listeners: RefCell<Vec<ExchangeSink>>,
    net_log: RefCell<Option<NetLogSink>>,
    me: Weak<Inner>,
}

/// The WebDAV client with HTTP Basic auth (`WebDavClient`).
pub struct WebDavClient {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for WebDavClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebDavClient")
            .field("base_url", &self.inner.base_url)
            .field("username", &self.inner.username)
            .finish_non_exhaustive()
    }
}

impl WebDavClient {
    /// `base_url`: the folder all paths are relative to (e.g. from `nextcloud_dav_url`). The
    /// transport, the host's event loop and a monotonic clock in ms are lent. The password and
    /// the Basic token are registered with `brulion_log` (masked in every log line) while the
    /// client lives.
    pub fn new(
        base_url: &str,
        username: &str,
        password: &str,
        transport: Option<Rc<dyn HttpTransport>>,
        post: Post,
        now: NowMs,
    ) -> Self {
        let base = trim_trailing_slashes(base_url.trim()).to_owned();
        let authorization = basic_auth(username, password);
        let token = authorization
            .split_once(' ')
            .map_or(String::new(), |(_, t)| t.to_owned());
        let base_pathname = url_pathname(&base);
        let inner = Rc::new_cyclic(|me| Inner {
            base_url: base,
            username: username.to_owned(),
            authorization,
            _secret_password: ScopedSecret::new(password),
            _secret_token: ScopedSecret::new(token),
            transport,
            post,
            now,
            base_pathname,
            st: RefCell::new(State {
                log_tag: String::new(),
                in_flight: BTreeMap::new(),
                next_request_id: 0,
                last_activity: 0,
                timeout_ms: 60_000,
                min_bytes_per_second: 16 * 1024,
                list_concurrency: 4,
                list_limits: ListLimits::default(),
                known_dirs: HashSet::new(),
                remote_names: HashMap::new(),
            }),
            exchange_listeners: RefCell::new(Vec::new()),
            net_log: RefCell::new(None),
            me: me.clone(),
        });
        Self { inner }
    }

    pub fn base_url(&self) -> &str {
        &self.inner.base_url
    }

    pub fn username(&self) -> &str {
        &self.inner.username
    }

    /// Base time limit per request in ms (default 60 000; 0 = none).
    pub fn set_timeout(&self, msec: i32) {
        self.inner.st.borrow_mut().timeout_ms = msec.max(0);
    }

    pub fn timeout(&self) -> i32 {
        self.inner.st.borrow().timeout_ms
    }

    /// Slowest accepted transfer rate for the size-based extra time (default 16 KiB/s).
    pub fn set_min_bytes_per_second(&self, bytes_per_second: i64) {
        self.inner.st.borrow_mut().min_bytes_per_second = bytes_per_second.max(1);
    }

    /// Parallel PROPFIND requests while listing (default 4).
    pub fn set_list_concurrency(&self, count: i32) {
        self.inner.st.borrow_mut().list_concurrency = count.max(1);
    }

    /// Where `list` gives up (at least 1 each).
    pub fn set_list_limits(&self, limits: ListLimits) {
        self.inner.st.borrow_mut().list_limits = ListLimits {
            max_depth: limits.max_depth.max(1),
            max_entries: limits.max_entries.max(1),
        };
    }

    pub fn list_limits(&self) -> ListLimits {
        self.inner.st.borrow().list_limits
    }

    /// The largest answer accepted to a download of the expected `size` ([`GetOptions::size`]):
    /// twice the size, or a mebibyte more for small files — room for a file that grew since it
    /// was listed, not for a server that never stops sending.
    pub fn max_download_bytes(size: Option<i64>) -> i64 {
        let default = crate::http::DEFAULT_MAX_BODY_BYTES;
        let Some(size) = size.filter(|s| *s >= 0) else {
            return default;
        };
        // (A size no file has would overflow twice itself: the default bounds it.)
        if size >= default {
            return if size > i64::MAX / 2 {
                i64::MAX
            } else {
                size * 2
            };
        }
        (size * 2).max(size + DOWNLOAD_SLACK_BYTES)
    }

    pub fn log_tag(&self) -> String {
        self.inner.st.borrow().log_tag.clone()
    }

    /// Where the client's log lines go (category "brulion.net").
    pub fn set_net_log(&self, sink: Option<NetLogSink>) {
        *self.inner.net_log.borrow_mut() = sink;
    }

    /// Calls `listener` with every finished request (`exchanged`).
    pub fn on_exchange(&self, listener: ExchangeSink) {
        self.inner.exchange_listeners.borrow_mut().push(listener);
    }

    /// `url` relative to the base folder ("" = the base; the full URL, user info removed, when
    /// it lies elsewhere) — for log lines and statistics.
    pub fn relative_path(&self, url: &str) -> String {
        self.inner.relative_path(url)
    }

    /// Check that the base folder is reachable with these credentials (PROPFIND Depth 0).
    pub fn test(&self, done: Callback<WebDavTestResult>) {
        self.inner.propfind(
            "",
            0,
            Box::new(move |error, _| {
                done(WebDavTestResult {
                    ok: !error.is_error(),
                    error,
                });
            }),
        );
    }

    /// Create a folder ("" = the base folder); an existing one (405) is fine.
    pub fn mkcol(&self, path: &str, done: Callback<WebDavError>) {
        let me = &self.inner;
        let p = paths::normalize(path);
        let url = me.url_for(&p, true);
        let w = me.me.clone();
        me.request(
            Req::new("MKCOL", url.clone(), me.timeout(), MAX_STATUS_BYTES),
            Box::new(move |response| {
                let Some(me) = w.upgrade() else { return };
                let error = me.mkcol_result(&response, &url);
                if error.is_error() {
                    done(error);
                    return;
                }
                me.st.borrow_mut().known_dirs.insert(p);
                done(WebDavError::default());
            }),
        );
    }

    /// The earlier contents Nextcloud keeps of a file (its versions folder under
    /// `remote.php/dav/versions/<user>/versions/<fileid>`); NotFound for a missing file;
    /// `supported` false (no error) where the server keeps none.
    pub fn versions(&self, path: &str, done: Callback<VersionsResult>) {
        let w = self.inner.me.clone();
        self.stat(
            path,
            Box::new(move |file| {
                let Some(me) = w.upgrade() else { return };
                let entry = match (&file.entry, file.error.is_error()) {
                    (Some(entry), false) => entry.clone(),
                    _ => {
                        let error = if file.error.is_error() {
                            file.error
                        } else {
                            WebDavError {
                                code: WebDavErrorCode::NotFound,
                                status: 404,
                                message: "No such file".to_owned(),
                                url: String::new(),
                            }
                        };
                        done(VersionsResult {
                            versions: Vec::new(),
                            supported: true,
                            error,
                        });
                        return;
                    }
                };
                match me.versions_url(&entry.file_id) {
                    None => done(VersionsResult {
                        versions: Vec::new(),
                        supported: false,
                        error: WebDavError::default(),
                    }),
                    Some(url) => me.list_versions(url, done),
                }
            }),
        );
    }

    /// One of them (`versions`'s id).
    pub fn get_version(&self, path: &str, id: &str, done: Callback<GetResult>) {
        let w = self.inner.me.clone();
        let id = id.to_owned();
        self.stat(
            path,
            Box::new(move |file| {
                let Some(me) = w.upgrade() else { return };
                let url = file
                    .entry
                    .as_ref()
                    .and_then(|e| me.versions_url(&e.file_id));
                let Some(url) = url else {
                    let error = if file.error.is_error() {
                        file.error
                    } else {
                        WebDavError {
                            code: WebDavErrorCode::NotFound,
                            status: 404,
                            message: "No such version".to_owned(),
                            url: String::new(),
                        }
                    };
                    done(GetResult {
                        data: Vec::new(),
                        etag: String::new(),
                        error,
                    });
                    return;
                };
                let version_url = format!("{url}/{}", to_percent_encoding(id.as_bytes(), b"", b""));
                let w = me.me.clone();
                let shown = version_url.clone();
                me.request(
                    Req::new(
                        "GET",
                        version_url,
                        me.unknown_size_timeout(),
                        Self::max_download_bytes(None),
                    ),
                    Box::new(move |response| {
                        let Some(me) = w.upgrade() else { return };
                        let error = me.check(&response, "GET", &shown, &[200]);
                        done(GetResult {
                            data: if error.is_error() {
                                Vec::new()
                            } else {
                                response.body
                            },
                            etag: String::new(),
                            error,
                        });
                    }),
                );
            }),
        );
    }
}

impl Remote for WebDavClient {
    fn identity(&self) -> String {
        format!("{}@{}", self.inner.username, self.inner.base_url)
    }

    fn set_log_tag(&self, tag: &str) {
        self.inner.st.borrow_mut().log_tag = tag.to_owned();
    }

    fn requests_in_flight(&self) -> i32 {
        self.inner.st.borrow().in_flight.len() as i32
    }

    fn idle_ms(&self) -> i64 {
        let st = self.inner.st.borrow();
        if st.in_flight.is_empty() {
            return 0;
        }
        (self.inner.now)() - st.last_activity
    }

    fn in_flight(&self, max: usize) -> Vec<String> {
        self.inner
            .st
            .borrow()
            .in_flight
            .values()
            .take(max)
            .cloned()
            .collect()
    }

    /// Recursive listing of everything below the base folder, one PROPFIND Depth 1 per folder
    /// (Nextcloud refuses Depth: infinity). NotFound when the base folder does not exist; a
    /// sub-folder deleted while listing is skipped.
    fn list(&self, options: ListOptions, done: Callback<ListResult>) {
        self.inner.list(options, done);
    }

    /// Properties of one file or folder (PROPFIND Depth 0); no entry when it does not exist.
    fn stat(&self, path: &str, done: Callback<StatResult>) {
        let p = paths::normalize(path);
        let shown = p.clone();
        self.inner.propfind(
            &p,
            0,
            Box::new(move |error, resources| {
                if error.is_error() && !error.is(WebDavErrorCode::NotFound) {
                    done(StatResult { entry: None, error });
                } else if let Some(first) = resources.first() {
                    done(StatResult {
                        entry: Some(entry_for(&shown, first)),
                        error: WebDavError::default(),
                    });
                } else {
                    // NotFound (propfind passes no resources), or none listed.
                    done(StatResult::default());
                }
            }),
        );
    }

    /// Download a file (NotFound when missing).
    fn get(&self, path: &str, options: GetOptions, done: Callback<GetResult>) {
        self.inner.get(path, options, done);
    }

    /// Upload a file, creating missing parent folders first (MKCOL; 405 = exists). A parent
    /// deleted behind the client's back (409) is recreated and the upload retried once.
    fn put(&self, path: &str, data: Vec<u8>, options: PutOptions, done: Callback<PutResult>) {
        let size = data.len() as i64;
        self.inner.put_body(
            path,
            Rc::new(PutBody {
                data,
                source: None,
                size,
                refused: RefCell::new(String::new()),
            }),
            options,
            done,
        );
    }

    /// `put` of the bytes `source` gives, read piece by piece as they are sent where the
    /// transport streams (otherwise read whole first). `size`: the bytes expected, for the time
    /// limit; a source of another size fails the upload (Cancelled) rather than completing it.
    fn put_from(
        &self,
        path: &str,
        size: i64,
        source: UploadSource,
        options: PutOptions,
        done: Callback<PutResult>,
    ) {
        self.inner.put_body(
            path,
            Rc::new(PutBody {
                data: Vec::new(),
                source: Some(source),
                size: size.max(0),
                refused: RefCell::new(String::new()),
            }),
            options,
            done,
        );
    }

    /// Delete a file or folder; a missing path is not an error. Refuses the base folder.
    /// Deleting a folder deletes everything in it (WebDAV has no other DELETE).
    fn remove(&self, path: &str, options: RemoveOptions, done: Callback<WebDavError>) {
        self.inner.remove(path, options, done);
    }

    /// Rename or move a file or folder on the server (WebDAV MOVE, "Overwrite: F" unless
    /// `options.overwrite`), creating the missing parent folders of `to` first. An existing
    /// destination fails with Precondition (412), a missing source with NotFound; servers that do
    /// not move answer 405 / 501 (NotAllowed / Server). Refuses the base folder and moves into
    /// itself. The server's spelling of names inside a moved folder (NFD) is kept.
    fn move_path(&self, from: &str, to: &str, options: MoveOptions, done: Callback<WebDavError>) {
        self.inner.move_path(from, to, options, done);
    }

    /// The direct children of a folder (PROPFIND Depth 1), sorted by path; NotFound when the
    /// folder does not exist. An entry that cannot be named as a child of the folder fails the
    /// listing (Parse) instead of being left out: an empty answer means an empty folder.
    fn list_folder(&self, path: &str, done: Callback<ListResult>) {
        self.inner.list_folder(path, done);
    }

    /// Create a folder and its missing parent folders; existing ones are fine.
    fn mkdirs(&self, path: &str, done: Callback<WebDavError>) {
        let p = paths::normalize(path);
        if p.is_empty() {
            self.ensure_base(done);
            return;
        }
        // `ensure_parents` creates the folders of a file path: "<p>/" names a file inside <p>.
        self.inner.ensure_parents(&format!("{p}/"), false, done);
    }

    /// Make sure the base folder exists, creating missing ancestors of the base URL as needed.
    fn ensure_base(&self, done: Callback<WebDavError>) {
        let w = self.inner.me.clone();
        let url = format!("{}/", self.inner.base_url);
        self.inner.mkcol_url(
            url,
            0,
            Box::new(move |error| {
                let Some(me) = w.upgrade() else { return };
                if !error.is_error() {
                    me.st.borrow_mut().known_dirs.insert(String::new());
                }
                done(error);
            }),
        );
    }
}

impl Inner {
    fn timeout(&self) -> i32 {
        self.st.borrow().timeout_ms
    }

    fn unknown_size_timeout(&self) -> i32 {
        let ms = i64::from(self.timeout()) * UNKNOWN_SIZE_FACTOR;
        ms.min(i64::from(i32::MAX)) as i32
    }

    fn timeout_for(&self, bytes: i64) -> i32 {
        let (timeout, min_bps) = {
            let st = self.st.borrow();
            (st.timeout_ms, st.min_bytes_per_second)
        };
        if timeout <= 0 {
            return 0;
        }
        let extra = (bytes.max(0) as f64 * 1000.0 / min_bps as f64).ceil();
        let total = f64::from(timeout) + extra;
        if total >= f64::from(i32::MAX) {
            i32::MAX
        } else {
            total as i32
        }
    }

    // --- names and URLs

    /// Relative path as the server spells it: the listed name, or for a path below a listed
    /// folder that folder's spelling plus the rest (NFD folders created by macOS clients).
    fn server_name(&self, path: &str) -> String {
        let st = self.st.borrow();
        if let Some(name) = st.remote_names.get(path) {
            return name.clone();
        }
        // A new file or folder inside a folder the server spells differently (NFD): keep that
        // folder's spelling, else a normalisation-sensitive server sees a missing parent (409).
        let mut end = path.len();
        while let Some(slash) = path[..end].rfind('/') {
            if slash == 0 {
                break;
            }
            if let Some(name) = st.remote_names.get(&path[..slash]) {
                return format!("{name}{}", &path[slash..]);
            }
            end = slash;
        }
        path.to_owned()
    }

    fn url_for(&self, path: &str, dir: bool) -> String {
        join_url(
            &self.base_url,
            &self.server_name(&paths::normalize(path)),
            dir,
        )
    }

    fn relative_raw(&self, href: &str, request_url: &str) -> Option<String> {
        relative_to(&href_pathname(href, request_url), &self.base_pathname)
    }

    fn relative_path(&self, url: &str) -> String {
        let parsed = Url::parse(url, ParsingMode::Tolerant);
        let mut full = parsed.to_string_removing(true, true, true);
        if full.is_empty() {
            full = url.to_owned();
        }
        match relative_to(&url_pathname(&full), &self.base_pathname) {
            None => full,
            Some(rel) if !rel.is_empty() && parsed.path_ends_with_slash() => format!("{rel}/"),
            Some(rel) => rel,
        }
    }

    fn shown_request(&self, method: &str, url: &str) -> String {
        let path = self.relative_path(url);
        format!(
            "{method} {}",
            if path.is_empty() { "(base)" } else { &path }
        )
    }

    fn log_prefix(&self) -> String {
        let tag = self.st.borrow().log_tag.clone();
        if tag.is_empty() {
            tag
        } else {
            format!("{tag} ")
        }
    }

    fn log(&self, level: Level, line: &str) {
        let sink = self.net_log.borrow().clone();
        if let Some(sink) = sink {
            sink(level, line);
        }
    }

    fn versions_url(&self, file_id: &str) -> Option<String> {
        let url = Url::parse(&self.base_url, ParsingMode::Tolerant);
        let path = url.path_fully_encoded();
        let at = path.find("/dav/files/");
        let user = at
            .map(|at| path[at + 11..].split('/').next().unwrap_or("").to_owned())
            .unwrap_or_default();
        let at = at?;
        if user.is_empty() || file_id.is_empty() {
            return None;
        }
        let origin = ORIGIN_AND_PATH
            .captures(&self.base_url)
            .map(|c| c[1].to_owned())?;
        Some(format!(
            "{origin}{}/dav/versions/{user}/versions/{}",
            &path[..at],
            to_percent_encoding(file_id.as_bytes(), b"", b"")
        ))
    }

    // --- sending

    fn request(&self, req: Req, done: Callback<TransportResponse>) {
        let id = {
            let mut st = self.st.borrow_mut();
            st.next_request_id += 1;
            if st.in_flight.is_empty() {
                // Idle time counts from the first open request.
                st.last_activity = (self.now)();
            }
            st.next_request_id
        };
        let shown = self.shown_request(req.method, &req.url);
        self.st.borrow_mut().in_flight.insert(id, shown);
        let mut headers = vec![
            ("Authorization".to_owned(), self.authorization.clone()),
            ("X-Requested-With".to_owned(), "XMLHttpRequest".to_owned()),
        ];
        headers.extend(req.headers);
        let w = self.me.clone();
        let progress = {
            let w = w.clone();
            Rc::new(move |_: i64, _: i64| {
                if let Some(me) = w.upgrade() {
                    me.st.borrow_mut().last_activity = (me.now)();
                }
            })
        };
        let request = TransportRequest {
            method: req.method.to_owned(),
            url: req.url,
            headers,
            body: req.body,
            timeout_ms: req.timeout_ms,
            on_progress: Some(progress),
            max_body_bytes: req.max_body,
            body_reader: req.body_reader,
            body_sink: req.sink,
            ..TransportRequest::default()
        };
        let alive = w.clone();
        send_request(
            self.transport.as_ref(),
            &self.post,
            &self.now,
            request,
            Box::new(move |response| {
                if alive.upgrade().is_none() {
                    return;
                }
                done(response);
            }),
            Some(Box::new(move |exchange: &Exchange| {
                let Some(me) = w.upgrade() else { return };
                {
                    let mut st = me.st.borrow_mut();
                    st.in_flight.remove(&id);
                    st.last_activity = (me.now)();
                }
                me.log_exchange(exchange);
                me.emit_exchange(exchange);
            })),
        );
    }

    fn emit_exchange(&self, exchange: &Exchange) {
        let listeners: Vec<ExchangeSink> = self.exchange_listeners.borrow().clone();
        if listeners.is_empty() {
            return;
        }
        let public = HttpExchange {
            method: exchange.method.clone(),
            path: self.relative_path(&exchange.url),
            status: exchange.status,
            timed_out: exchange.timed_out,
            elapsed_ms: exchange.elapsed_ms,
            bytes_sent: exchange.bytes_sent,
            bytes_received: exchange.bytes_received,
            protocol: exchange.protocol.clone(),
        };
        for listener in listeners {
            listener(&public);
        }
    }

    fn log_exchange(&self, exchange: &Exchange) {
        let prefix = self.log_prefix();
        let what = self.shown_request(&exchange.method, &exchange.url);
        if exchange.status == 0 {
            if exchange.timed_out {
                self.log(
                    Level::Warning,
                    &format!(
                        "{prefix}{what} timed out after {}",
                        format_ms(exchange.elapsed_ms)
                    ),
                );
            } else {
                let reason = if exchange.network_error.is_empty() {
                    "no response"
                } else {
                    &exchange.network_error
                };
                self.log(
                    Level::Warning,
                    &format!(
                        "{prefix}{what} failed after {}: {reason}",
                        format_ms(exchange.elapsed_ms)
                    ),
                );
            }
            return;
        }
        if exchange.elapsed_ms >= SLOW_ANSWER_MS {
            self.log(
                Level::Info,
                &format!(
                    "{prefix}slow answer: {what} -> {} in {} ({})",
                    exchange.status,
                    format_ms(exchange.elapsed_ms),
                    format_bytes(exchange.bytes_sent + exchange.bytes_received)
                ),
            );
            return;
        }
        let mut details = format!(
            "sent {}, received {}",
            format_bytes(exchange.bytes_sent),
            format_bytes(exchange.bytes_received)
        );
        if !exchange.protocol.is_empty() {
            details.push_str(", ");
            details.push_str(&exchange.protocol);
        }
        self.log(
            Level::Debug,
            &format!(
                "{prefix}{what} -> {} in {} ({details})",
                exchange.status,
                format_ms(exchange.elapsed_ms)
            ),
        );
    }

    fn check(
        &self,
        response: &TransportResponse,
        method: &str,
        url: &str,
        ok: &[i32],
    ) -> WebDavError {
        if response.status == 0 {
            if response.too_large {
                return WebDavError {
                    code: WebDavErrorCode::Oversized,
                    status: 0,
                    message: response.network_error.clone(),
                    url: url.to_owned(),
                };
            }
            if response.timed_out {
                return WebDavError {
                    code: WebDavErrorCode::Timeout,
                    status: 0,
                    message: response.network_error.clone(),
                    url: url.to_owned(),
                };
            }
            let reason = if response.network_error.is_empty() {
                "no response"
            } else {
                &response.network_error
            };
            return WebDavError {
                code: WebDavErrorCode::Network,
                status: 0,
                message: format!("{method} {url} failed: {reason}"),
                url: url.to_owned(),
            };
        }
        if ok.contains(&response.status) {
            return WebDavError::default();
        }
        let mut message = format!("{method} {url} failed: HTTP {}", response.status);
        if !response.reason.is_empty() {
            message.push_str(&format!(" ({})", response.reason));
        }
        WebDavError::from_status(response.status, message, url)
    }

    /// MKCOL: 405 (exists already), 200 and 201 are success.
    fn mkcol_result(&self, response: &TransportResponse, url: &str) -> WebDavError {
        if response.status == 405 {
            WebDavError::default()
        } else {
            self.check(response, "MKCOL", url, &[200, 201])
        }
    }

    fn fail(&self, error: WebDavError, done: Callback<WebDavError>) {
        let post = Rc::clone(&self.post);
        post(Box::new(move || done(error)));
    }

    fn fail_with<T: 'static>(
        &self,
        error: WebDavError,
        done: Callback<T>,
        make: fn(WebDavError) -> T,
    ) {
        let post = Rc::clone(&self.post);
        post(Box::new(move || done(make(error))));
    }

    // --- PROPFIND

    fn propfind_raw(&self, raw_path: &str, depth: i32, done: PropfindCallback) {
        let url = join_url(&self.base_url, raw_path, true);
        let w = self.me.clone();
        self.request(
            Req::new("PROPFIND", url.clone(), self.timeout(), MAX_LISTING_BYTES)
                .header("Depth", depth.to_string())
                .header("Content-Type", "application/xml; charset=utf-8")
                .with_body(propfind_body().to_vec()),
            Box::new(move |response| {
                let Some(me) = w.upgrade() else { return };
                let error = me.check(&response, "PROPFIND", &url, &[200, 207]);
                if error.is_error() {
                    done(error, Vec::new());
                    return;
                }
                let parsed = parse_multistatus(&response.body);
                if !parsed.ok() {
                    let content_type: String = response.header("content-type").chars().take(60).collect();
                    me.log(
                        Level::Info,
                        &format!(
                            "{}{} -> {} {}: not a WebDAV answer (a login page? check the server address)",
                            me.log_prefix(),
                            me.shown_request("PROPFIND", &url),
                            response.status,
                            content_type
                        ),
                    );
                    done(
                        WebDavError {
                            code: WebDavErrorCode::Parse,
                            status: response.status,
                            message: parsed.error,
                            url,
                        },
                        Vec::new(),
                    );
                    return;
                }
                done(WebDavError::default(), parsed.resources);
            }),
        );
    }

    fn propfind(&self, path: &str, depth: i32, done: PropfindCallback) {
        self.propfind_raw(&self.server_name(&paths::normalize(path)), depth, done);
    }

    // --- list

    fn list(&self, options: ListOptions, done: Callback<ListResult>) {
        let concurrency = self.st.borrow().list_concurrency;
        let pool = JobPool::new(concurrency, Rc::clone(&self.post));
        let run = Rc::new(ListRun {
            options,
            done: RefCell::new(Some(done)),
            pool: pool.clone(),
            entries: RefCell::new(Vec::new()),
            seen: RefCell::new(HashSet::from([String::new()])),
            error: RefCell::new(WebDavError::default()),
            folders_done: Cell::new(0),
            folders_known: Cell::new(1),
        });
        {
            let mut st = self.st.borrow_mut();
            st.known_dirs.clear();
            st.remote_names.clear();
        }
        self.list_dir(&run, String::new(), true);
        let w = self.me.clone();
        let finishing = Rc::clone(&run);
        pool.start(Box::new(move || {
            let Some(me) = w.upgrade() else { return };
            let mut result = ListResult {
                entries: Vec::new(),
                error: finishing.error.borrow().clone(),
            };
            if !result.error.is_error() {
                result.entries = finishing.entries.borrow().clone();
                result.entries.sort_by(|a, b| a.path.cmp(&b.path));
            }
            let Some(done) = finishing.done.borrow_mut().take() else {
                return;
            };
            let post = Rc::clone(&me.post);
            let alive = Rc::downgrade(&me);
            post(Box::new(move || {
                if alive.upgrade().is_some() {
                    done(result);
                }
            }));
        }));
    }

    fn list_dir(&self, run: &Rc<ListRun>, raw: String, is_base: bool) {
        let w = self.me.clone();
        let run = Rc::clone(run);
        let pool = run.pool.clone();
        pool.add(Box::new(move |job_done: Done| {
            let Some(me) = w.upgrade() else { return };
            if run.error.borrow().is_error() {
                job_done();
                return;
            }
            if run.options.cancelled.as_ref().is_some_and(|c| c()) {
                *run.error.borrow_mut() = WebDavError::make(
                    WebDavErrorCode::Cancelled,
                    "Listing cancelled",
                    me.base_url.clone(),
                );
                run.pool.stop();
                job_done();
                return;
            }
            let w = w.clone();
            let raw2 = raw.clone();
            me.propfind_raw(
                &raw,
                1,
                Box::new(move |error, resources| {
                    let Some(me) = w.upgrade() else { return };
                    if !error.is_error() {
                        me.add_listing(&run, &raw2, &resources);
                    } else if is_base || !error.is(WebDavErrorCode::NotFound) {
                        // (A sub-folder deleted meanwhile is skipped.)
                        if !run.error.borrow().is_error() {
                            *run.error.borrow_mut() = error;
                        }
                        run.pool.stop();
                    }
                    job_done();
                }),
            );
        }));
    }

    fn add_listing(&self, run: &Rc<ListRun>, raw: &str, resources: &[DavResource]) {
        let folder = paths::normalize(raw);
        self.st.borrow_mut().known_dirs.insert(folder.clone());
        run.folders_done.set(run.folders_done.get() + 1);
        let request_url = join_url(&self.base_url, raw, true);
        let limits = self.st.borrow().list_limits;
        let give_up = |what: String| {
            if !run.error.borrow().is_error() {
                *run.error.borrow_mut() = WebDavError::make(
                    WebDavErrorCode::Oversized,
                    format!("The server lists {what}: no notebook is this large"),
                    self.base_url.clone(),
                );
            }
            run.pool.stop();
        };
        for res in resources {
            let Some(raw_rel) = self.relative_raw(&res.href, &request_url) else {
                continue;
            };
            let path = paths::normalize(&raw_rel);
            if path.is_empty() || path == folder || run.seen.borrow().contains(&path) {
                continue;
            }
            run.seen.borrow_mut().insert(path.clone());
            if raw_rel != path {
                self.st
                    .borrow_mut()
                    .remote_names
                    .insert(path.clone(), raw_rel.clone());
            }
            run.entries.borrow_mut().push(entry_for(&path, res));
            if run.entries.borrow().len() as i64 > limits.max_entries {
                give_up(format!(
                    "more than {} files and folders",
                    limits.max_entries
                ));
                return;
            }
            if !res.is_collection {
                continue;
            }
            self.st.borrow_mut().known_dirs.insert(path.clone());
            let skip = run.options.skip_dir.as_ref().is_some_and(|f| f(&path));
            if !skip {
                // (The folder is listed itself; what it holds is deeper than any notebook goes.)
                let depth = path.matches('/').count() as i64 + 1;
                if depth >= i64::from(limits.max_depth) {
                    let shown: String = path.chars().take(200).collect();
                    give_up(format!(
                        "folders more than {} deep ({shown})",
                        limits.max_depth
                    ));
                    return;
                }
                run.folders_known.set(run.folders_known.get() + 1);
                self.list_dir(run, raw_rel, false);
            }
        }
        if let Some(progress) = &run.options.on_progress {
            progress(
                run.folders_done.get(),
                run.folders_known.get(),
                run.entries.borrow().len() as i32,
            );
        }
    }

    fn list_folder(&self, path: &str, done: Callback<ListResult>) {
        let folder = paths::normalize(path);
        let raw = self.server_name(&folder);
        let w = self.me.clone();
        let raw2 = raw.clone();
        self.propfind_raw(
            &raw,
            1,
            Box::new(move |error, resources| {
                let Some(me) = w.upgrade() else { return };
                let mut result = ListResult {
                    entries: Vec::new(),
                    error: error.clone(),
                };
                if error.is_error() {
                    done(result);
                    return;
                }
                // Callers decide from this answer that a folder is empty (and DELETE it with
                // everything in it): an entry that cannot be named as a child of the folder (an
                // href elsewhere, a name such as "\" that collapses onto the folder) is not
                // skipped but fails the listing, and so does a second entry for the folder.
                let request_url = join_url(&me.base_url, &raw2, true);
                let child_prefix = if folder.is_empty() {
                    String::new()
                } else {
                    format!("{folder}/")
                };
                let mut seen_self = false;
                for res in &resources {
                    let raw_rel = me.relative_raw(&res.href, &request_url);
                    let child = raw_rel
                        .as_deref()
                        .map(paths::normalize)
                        .unwrap_or_default();
                    if raw_rel.is_some() && child == folder && !std::mem::replace(&mut seen_self, true) {
                        continue; // the folder itself
                    }
                    if raw_rel.is_none() || child == folder || !child.starts_with(&child_prefix) {
                        result.error = WebDavError::make(
                            WebDavErrorCode::Parse,
                            format!(
                                "PROPFIND {folder}: an entry that is not a child of the folder ({})",
                                res.href
                            ),
                            request_url.clone(),
                        );
                        result.entries.clear();
                        break;
                    }
                    result.entries.push(entry_for(&child, res));
                }
                result.entries.sort_by(|a, b| a.path.cmp(&b.path));
                done(result);
            }),
        );
    }

    // --- get

    fn get(&self, path: &str, options: GetOptions, done: Callback<GetResult>) {
        let url = self.url_for(path, false);
        let timeout_ms = match options.size {
            Some(size) => self.timeout_for(size),
            None => self.unknown_size_timeout(),
        };
        // A sink that refused a piece ends the download as the caller's (Cancelled), not the
        // network's.
        let refused = Rc::new(Cell::new(false));
        let streams = self.transport.as_ref().is_some_and(|t| t.streams());
        let keep: Option<Rc<RefCell<Sink>>> = options.sink.map(|sink| Rc::new(RefCell::new(sink)));
        let mut sink: Option<PieceFn> = None;
        if let (Some(keep), true) = (&keep, streams) {
            let refused = Rc::clone(&refused);
            let keep = Rc::clone(keep);
            sink = Some(Rc::new(move |piece: &[u8]| {
                if refused.get() {
                    return false;
                }
                let ok = {
                    let mut f = keep.borrow_mut();
                    (*f)(piece)
                };
                refused.set(!ok);
                ok
            }));
        }
        let streamed = sink.is_some();
        let mut req = Req::new(
            "GET",
            url.clone(),
            timeout_ms,
            Self::max_download(options.size),
        );
        req.sink = sink;
        let w = self.me.clone();
        self.request(
            req,
            Box::new(move |response| {
                let Some(me) = w.upgrade() else { return };
                let cancelled = |url: &str| GetResult {
                    data: Vec::new(),
                    etag: String::new(),
                    error: WebDavError {
                        code: WebDavErrorCode::Cancelled,
                        status: 0,
                        message: "The download could not be kept".to_owned(),
                        url: url.to_owned(),
                    },
                };
                if refused.get() {
                    done(cancelled(&url));
                    return;
                }
                let error = me.check(&response, "GET", &url, &[200]);
                if error.is_error() {
                    done(GetResult {
                        data: Vec::new(),
                        etag: String::new(),
                        error,
                    });
                    return;
                }
                if let (Some(keep), false) = (&keep, streamed) {
                    // A transport that does not stream: the whole body, handed over at once.
                    if !response.body.is_empty()
                        && !{
                            let mut f = keep.borrow_mut();
                            (*f)(&response.body[..])
                        }
                    {
                        done(cancelled(&url));
                        return;
                    }
                    done(GetResult {
                        data: Vec::new(),
                        etag: etag_of(&response, "etag", "oc-etag"),
                        error: WebDavError::default(),
                    });
                    return;
                }
                let etag = etag_of(&response, "etag", "oc-etag");
                done(GetResult {
                    data: response.body,
                    etag,
                    error: WebDavError::default(),
                });
            }),
        );
    }

    fn max_download(size: Option<i64>) -> i64 {
        WebDavClient::max_download_bytes(size)
    }

    // --- put

    fn put_body(
        &self,
        path: &str,
        body: Rc<PutBody>,
        options: PutOptions,
        done: Callback<PutResult>,
    ) {
        let p = paths::normalize(path);
        if p.is_empty() {
            self.fail_with(
                WebDavError::make(
                    WebDavErrorCode::Http,
                    "Cannot PUT the base folder",
                    self.base_url.clone(),
                ),
                done,
                |error| PutResult {
                    etag: String::new(),
                    error,
                },
            );
            return;
        }
        let callback: Rc<RefCell<Option<Callback<PutResult>>>> = Rc::new(RefCell::new(Some(done)));
        let w = self.me.clone();
        let finish: Rc<dyn Fn(TransportResponse)> = {
            let w = w.clone();
            let callback = Rc::clone(&callback);
            let body = Rc::clone(&body);
            let p = p.clone();
            Rc::new(move |response: TransportResponse| {
                let Some(me) = w.upgrade() else { return };
                let Some(done) = callback.borrow_mut().take() else {
                    return;
                };
                let refused = body.refused.borrow().clone();
                let url = me.url_for(&p, false);
                if !refused.is_empty() {
                    done(PutResult {
                        etag: String::new(),
                        error: WebDavError {
                            code: WebDavErrorCode::Cancelled,
                            status: 0,
                            message: refused,
                            url,
                        },
                    });
                    return;
                }
                let error = me.check(&response, "PUT", &url, &[200, 201, 204]);
                if error.is_error() {
                    done(PutResult {
                        etag: String::new(),
                        error,
                    });
                    return;
                }
                done(PutResult {
                    etag: etag_of(&response, "oc-etag", "etag"),
                    error: WebDavError::default(),
                });
            })
        };
        let fail: Rc<dyn Fn(WebDavError)> = {
            let callback = Rc::clone(&callback);
            Rc::new(move |error: WebDavError| {
                if let Some(done) = callback.borrow_mut().take() {
                    done(PutResult {
                        etag: String::new(),
                        error,
                    });
                }
            })
        };
        let p2 = p.clone();
        self.ensure_parents(
            &p,
            false,
            Box::new(move |error| {
                let Some(me) = w.upgrade() else { return };
                if error.is_error() {
                    fail(error);
                    return;
                }
                let w2 = w.clone();
                let (p3, body2, options2, finish2, fail2) = (
                    p2.clone(),
                    Rc::clone(&body),
                    options.clone(),
                    Rc::clone(&finish),
                    Rc::clone(&fail),
                );
                me.send_put_body(
                    &p2,
                    &body,
                    &options,
                    Box::new(move |response| {
                        if response.status != 409 {
                            finish2(response);
                            return;
                        }
                        let Some(me) = w2.upgrade() else { return };
                        // The parent folder is missing after all (deleted by someone else):
                        // create, retry once.
                        let finish3 = Rc::clone(&finish2);
                        let (p4, body3, options3) =
                            (p3.clone(), Rc::clone(&body2), options2.clone());
                        let w3 = w2.clone();
                        me.ensure_parents(
                            &p3,
                            true,
                            Box::new(move |retry_error| {
                                let Some(me) = w3.upgrade() else { return };
                                if retry_error.is_error() {
                                    fail2(retry_error);
                                    return;
                                }
                                me.send_put_body(
                                    &p4,
                                    &body3,
                                    &options3,
                                    Box::new(move |r| finish3(r)),
                                );
                            }),
                        );
                    }),
                );
            }),
        );
    }

    fn send_put_body(
        &self,
        path: &str,
        body: &Rc<PutBody>,
        options: &PutOptions,
        done: Callback<TransportResponse>,
    ) {
        let url = self.url_for(path, false);
        let mut req = Req::new("PUT", url, 0, MAX_STATUS_BYTES)
            .header("Content-Type", "application/octet-stream");
        if !options.if_match.is_empty() {
            req = req.header("If-Match", quote_etag(&options.if_match));
        }
        if options.if_none_match {
            req = req.header("If-None-Match", "*");
        }
        if let Some(mtime) = options.mtime {
            req = req.header(
                "X-OC-MTime",
                ((mtime as f64 / 1000.0).floor() as i64).to_string(),
            );
        }
        let Some(source) = &body.source else {
            req.timeout_ms = self.timeout_for(body.data.len() as i64);
            req.body = body.data.clone();
            self.request(req, done);
            return;
        };
        // Opened for this attempt; a file that cannot be read, or is not the size it was, is no
        // upload.
        let refuse = |why: String, done: Callback<TransportResponse>| {
            *body.refused.borrow_mut() = why.clone();
            let post = Rc::clone(&self.post);
            post(Box::new(move || {
                done(TransportResponse {
                    network_error: why,
                    ..TransportResponse::default()
                });
            }));
        };
        let reader = match source() {
            Ok(reader) => reader,
            Err(error) => {
                refuse(
                    if error.is_empty() {
                        "The file to upload cannot be read".to_owned()
                    } else {
                        error
                    },
                    done,
                );
                return;
            }
        };
        req.timeout_ms = self.timeout_for(body.size);
        if self.transport.as_ref().is_some_and(|t| t.streams()) {
            req.body_reader = Some(BodyReader {
                reader: Box::new(SizedReader {
                    inner: reader,
                    left: body.size,
                    body: Rc::clone(body),
                }),
                size: body.size,
            });
            self.request(req, done);
            return;
        }
        // A transport that does not stream: read whole, as `put` would have been given it.
        let mut data = Vec::new();
        let limit = u64::try_from(body.size).unwrap_or(0).saturating_add(1);
        let mut reader = reader.take(limit);
        if let Err(e) = reader.read_to_end(&mut data) {
            refuse(format!("The file to upload cannot be read: {e}"), done);
            return;
        }
        if data.len() as i64 != body.size {
            refuse(
                format!(
                    "The file to upload changed its size ({} bytes, not {})",
                    data.len(),
                    body.size
                ),
                done,
            );
            return;
        }
        req.timeout_ms = self.timeout_for(data.len() as i64);
        req.body = data;
        self.request(req, done);
    }

    // --- remove and move

    fn remove(&self, path: &str, options: RemoveOptions, done: Callback<WebDavError>) {
        let p = paths::normalize(path);
        if p.is_empty() {
            self.fail(
                WebDavError::make(
                    WebDavErrorCode::Http,
                    "Refusing to DELETE the base folder",
                    self.base_url.clone(),
                ),
                done,
            );
            return;
        }
        let url = self.url_for(&p, false);
        let mut req = Req::new("DELETE", url.clone(), self.timeout(), MAX_STATUS_BYTES);
        if !options.if_match.is_empty() {
            req = req.header("If-Match", quote_etag(&options.if_match));
        }
        let w = self.me.clone();
        self.request(
            req,
            Box::new(move |response| {
                let Some(me) = w.upgrade() else { return };
                if response.status == 404 {
                    done(WebDavError::default());
                    return;
                }
                let error = me.check(&response, "DELETE", &url, &[200, 202, 204]);
                if error.is_error() {
                    done(error);
                    return;
                }
                me.forget_known(&p);
                done(WebDavError::default());
            }),
        );
    }

    fn move_path(&self, from: &str, to: &str, options: MoveOptions, done: Callback<WebDavError>) {
        let p = paths::normalize(from);
        let q = paths::normalize(to);
        if p.is_empty() || q.is_empty() {
            self.fail(
                WebDavError::make(
                    WebDavErrorCode::Http,
                    "Refusing to MOVE the base folder",
                    self.base_url.clone(),
                ),
                done,
            );
            return;
        }
        if p == q || q.starts_with(&format!("{p}/")) {
            self.fail(
                WebDavError::make(
                    WebDavErrorCode::Http,
                    format!("Refusing to MOVE {p} into itself"),
                    self.base_url.clone(),
                ),
                done,
            );
            return;
        }
        let w = self.me.clone();
        let q2 = q.clone();
        self.ensure_parents(
            &q,
            false,
            Box::new(move |parent_error| {
                let Some(me) = w.upgrade() else { return };
                if parent_error.is_error() {
                    done(parent_error);
                    return;
                }
                let url = me.url_for(&p, options.folder);
                let spelled_to = me.server_name(&q2);
                let destination = join_url(&me.base_url, &spelled_to, options.folder);
                let req = Req::new("MOVE", url.clone(), me.timeout(), MAX_STATUS_BYTES)
                    .header("Destination", destination)
                    .header("Overwrite", if options.overwrite { "T" } else { "F" });
                let w = me.me.clone();
                me.request(
                    req,
                    Box::new(move |response| {
                        let Some(me) = w.upgrade() else { return };
                        let error = me.check(&response, "MOVE", &url, &[201, 204]);
                        if error.is_error() {
                            done(error);
                            return;
                        }
                        me.rebase_known(&p, &q2, &spelled_to);
                        done(WebDavError::default());
                    }),
                );
            }),
        );
    }

    // --- folders

    /// `ensure_parents`: the folders above the file `path` ("a/b/c.md" → "a", "a/b").
    fn ensure_parents(&self, path: &str, force: bool, done: Callback<WebDavError>) {
        let mut segments: Vec<String> = path.split('/').map(str::to_owned).collect();
        segments.pop();
        self.ensure_parents_from(
            Rc::new(segments),
            0,
            String::new(),
            force,
            path.to_owned(),
            done,
        );
    }

    fn ensure_parents_from(
        &self,
        segments: Rc<Vec<String>>,
        mut index: usize,
        mut dir: String,
        force: bool,
        path: String,
        done: Callback<WebDavError>,
    ) {
        while index < segments.len() {
            dir = if dir.is_empty() {
                segments[index].clone()
            } else {
                format!("{dir}/{}", segments[index])
            };
            if force || !self.st.borrow().known_dirs.contains(&dir) {
                break;
            }
            index += 1;
        }
        if index >= segments.len() {
            done(WebDavError::default());
            return;
        }
        let url = self.url_for(&dir, true);
        let w = self.me.clone();
        self.request(
            Req::new("MKCOL", url.clone(), self.timeout(), MAX_STATUS_BYTES),
            Box::new(move |response| {
                let Some(me) = w.upgrade() else { return };
                if response.status == 409 && !force {
                    // A folder above is missing although we thought it existed: start over.
                    me.ensure_parents(&path, true, done);
                    return;
                }
                let error = me.mkcol_result(&response, &url);
                if error.is_error() {
                    done(error);
                    return;
                }
                me.st.borrow_mut().known_dirs.insert(dir.clone());
                me.ensure_parents_from(segments, index + 1, dir, force, path, done);
            }),
        );
    }

    fn mkcol_url(&self, url: String, depth: i32, done: Callback<WebDavError>) {
        let w = self.me.clone();
        self.request(
            Req::new("MKCOL", url.clone(), self.timeout(), MAX_STATUS_BYTES),
            Box::new(move |response| {
                let Some(me) = w.upgrade() else { return };
                // 409: the parent is missing — create it first (bounded), then retry.
                let parent = if response.status == 409 && depth < MAX_BASE_DEPTH {
                    parent_url(&url)
                } else {
                    None
                };
                let Some(parent) = parent else {
                    done(me.mkcol_result(&response, &url));
                    return;
                };
                let w = me.me.clone();
                me.mkcol_url(
                    parent,
                    depth + 1,
                    Box::new(move |error| {
                        let Some(me) = w.upgrade() else { return };
                        if error.is_error() {
                            done(error);
                            return;
                        }
                        let w = me.me.clone();
                        let shown = url.clone();
                        me.request(
                            Req::new("MKCOL", url, me.timeout(), MAX_STATUS_BYTES),
                            Box::new(move |retry| {
                                let Some(me) = w.upgrade() else { return };
                                done(me.mkcol_result(&retry, &shown));
                            }),
                        );
                    }),
                );
            }),
        );
    }

    /// After a MOVE: the known folders and the server's spellings follow the moved path.
    fn rebase_known(&self, from: &str, to: &str, spelled_to: &str) {
        let spelled_from = self.server_name(from);
        let prefix = format!("{from}/");
        let within = |path: &str| path == from || path.starts_with(&prefix);
        let mut st = self.st.borrow_mut();
        let dirs: HashSet<String> = st
            .known_dirs
            .iter()
            .map(|dir| {
                if within(dir) {
                    format!("{to}{}", &dir[from.len()..])
                } else {
                    dir.clone()
                }
            })
            .collect();
        st.known_dirs = dirs;
        let mut names = HashMap::new();
        for (path, spelled_path) in &st.remote_names {
            if !within(path) {
                names.insert(path.clone(), spelled_path.clone());
                continue;
            }
            let key = format!("{to}{}", &path[from.len()..]);
            let spelled = format!(
                "{spelled_to}{}",
                spelled_path.get(spelled_from.len()..).unwrap_or("")
            );
            if spelled != key {
                names.insert(key, spelled);
            }
        }
        if spelled_to != to {
            names.insert(to.to_owned(), spelled_to.to_owned());
        }
        st.remote_names = names;
    }

    /// After a DELETE: forget the known folders at and below `path`.
    fn forget_known(&self, path: &str) {
        let prefix = format!("{path}/");
        let mut st = self.st.borrow_mut();
        st.known_dirs
            .retain(|dir| !(dir == path || dir.starts_with(&prefix)));
        st.remote_names
            .retain(|key, _| !(key == path || key.starts_with(&prefix)));
    }

    // --- versions

    fn list_versions(&self, url: String, done: Callback<VersionsResult>) {
        let w = self.me.clone();
        let shown = url.clone();
        self.request(
            Req::new(
                "PROPFIND",
                format!("{url}/"),
                self.timeout(),
                MAX_LISTING_BYTES,
            )
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .with_body(versions_propfind_body().to_vec()),
            Box::new(move |response| {
                let Some(me) = w.upgrade() else { return };
                // (No versions app there: the folder is not found — none kept, not an error.)
                if response.status == 404 || response.status == 405 {
                    done(VersionsResult {
                        versions: Vec::new(),
                        supported: false,
                        error: WebDavError::default(),
                    });
                    return;
                }
                let error = me.check(&response, "PROPFIND", &shown, &[207]);
                if error.is_error() {
                    done(VersionsResult {
                        versions: Vec::new(),
                        supported: true,
                        error,
                    });
                    return;
                }
                let parsed = parse_multistatus(&response.body);
                if !parsed.ok() {
                    done(VersionsResult {
                        versions: Vec::new(),
                        supported: true,
                        error: WebDavError {
                            code: WebDavErrorCode::Parse,
                            status: response.status,
                            message: parsed.error,
                            url: shown,
                        },
                    });
                    return;
                }
                done(VersionsResult {
                    versions: versions_of(&parsed.resources),
                    supported: true,
                    error: WebDavError::default(),
                });
            }),
        );
    }
}

impl Req {
    fn with_body(mut self, body: Vec<u8>) -> Self {
        self.body = body;
        self
    }
}

/// The versions a listing of a file's versions folder names, newest first (the folder left out).
fn versions_of(resources: &[DavResource]) -> Vec<FileVersion> {
    let mut versions = Vec::new();
    for r in resources {
        let last = r.href.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
        let name = from_percent_encoding(last);
        if !r.is_collection && !name.is_empty() {
            versions.push(FileVersion {
                id: name,
                mtime: r.mtime,
                size: r.size,
                author: r.version_author.clone(),
            });
        }
    }
    versions.sort_by_key(|v| std::cmp::Reverse(v.mtime));
    versions
}
