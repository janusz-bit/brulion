//! Syncthing helpers (`syncthing.h`): a small client for the local Syncthing daemon's REST API
//! (status shown in the app, finding the folder that contains the vault) and the recommended
//! `.stignore`. Conflict copies made by Syncthing are found by `find_conflicts`
//! ([`crate::conflicts`]).
//!
//! The client is asynchronous like the WebDAV client: every callback runs exactly once, from the
//! event loop, while the client lives.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::LazyLock;

use brulion_log::{Level, ScopedSecret, format_ms};
use brulion_qt::to_percent_encoding;
use brulion_qtjson::{Value, parse};
use brulion_util::unicode::nfc;
use regex::Regex;

use crate::http::{HttpTransport, TransportRequest, TransportResponse};
use crate::remote::{Callback, Post};
use crate::request::{Exchange, NowMs, send_request};
use crate::url::trim_trailing_slashes;

/// "http://127.0.0.1:8384" — the default address of the Syncthing GUI / REST API.
pub fn syncthing_default_url() -> String {
    "http://127.0.0.1:8384".to_owned()
}

/// A Syncthing folder (from /rest/config/folders).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncthingFolder {
    pub id: String,
    /// Falls back to the id.
    pub label: String,
    /// As configured (may start with "~").
    pub path: String,
    pub paused: Option<bool>,
}

/// A failed Syncthing REST call.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncthingError {
    /// HTTP status; 0 = not reachable.
    pub status: i32,
    /// Empty = no error.
    pub message: String,
}

impl SyncthingError {
    pub fn is_error(&self) -> bool {
        !self.message.is_empty()
    }
}

/// Status of a Syncthing folder (or of the daemon when no folder is selected).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyncthingStatus {
    /// Folder state ("idle", "scanning", "syncing", "error", …) or "offline".
    pub state: String,
    pub need_bytes: i64,
    pub global_bytes: i64,
    /// 0-100 (one decimal) of the folder that is in sync.
    pub completion: f64,
    /// Folder errors including pull errors.
    pub errors: i32,
    pub folder_id: String,
    /// Connected remote devices, when known.
    pub connected: Option<i32>,
    /// Why the state is "offline".
    pub error: String,
}

/// Percentage (0-100, rounded down to one decimal) of a folder that is in sync.
pub fn completion_percent(need_bytes: i64, global_bytes: i64) -> f64 {
    if global_bytes <= 0 {
        return if need_bytes > 0 { 0.0 } else { 100.0 };
    }
    let pct = 100.0 * (global_bytes - need_bytes.min(global_bytes)) as f64 / global_bytes as f64;
    ((pct * 10.0).floor() / 10.0).clamp(0.0, 100.0)
}

fn is_windows_drive(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

static DUPLICATE_SLASHES: LazyLock<Regex> = LazyLock::new(|| Regex::new("/{2,}").expect("regex"));

/// Normalise a local folder path for comparison: backslashes → '/', duplicate and trailing
/// slashes removed, "~" expanded with `home` when given, Windows drive letters lower-cased, NFC.
pub fn normalize_fs_path(path: &str, home: &str) -> String {
    let mut s = path.trim().replace('\\', "/");
    if !home.is_empty() && (s == "~" || s.starts_with("~/")) {
        let h = home.replace('\\', "/");
        s = format!("{}{}", trim_trailing_slashes(&h), &s[1..]);
    }
    s = DUPLICATE_SLASHES.replace_all(&s, "/").into_owned();
    if s.len() > 1 {
        s = trim_trailing_slashes(&s).to_owned();
    }
    if is_windows_drive(&s) {
        s = format!("{}{}", s[..1].to_ascii_lowercase(), &s[1..]);
    }
    nfc(&s).into_owned()
}

static HOME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(/home/[^/]+|/Users/[^/]+|/root|/data/data/[^/]+|[a-z]:/Users/[^/]+)(?:/|\n?\z)",
    )
    .expect("regex")
});

/// The home folder contained in an absolute path ("/home/jan/…" → "/home/jan"; also
/// "/Users/x", "/root", "/data/data/<app>", "C:/Users/x").
pub fn guess_home(abs_path: &str) -> Option<String> {
    let s = abs_path.replace('\\', "/");
    HOME.captures(&s).map(|c| c[1].to_owned())
}

fn is_within_fs_path(path: &str, dir: &str, case_insensitive: bool) -> bool {
    let fold = |s: &str| {
        if case_insensitive {
            brulion_util::unicode::to_lower(s)
        } else {
            s.to_owned()
        }
    };
    if dir == "/" {
        return path.starts_with('/');
    }
    let (path, dir) = (fold(path), fold(dir));
    path == dir || path.starts_with(&format!("{dir}/"))
}

/// The folder containing `abs_path` (the longest matching folder path, segment boundaries
/// respected; case-insensitive for Windows paths). Folder paths starting with "~" are expanded
/// with `home`, or the home guessed from `abs_path`.
pub fn find_folder_for_path(
    folders: &[SyncthingFolder],
    abs_path: &str,
    home: &str,
) -> Option<SyncthingFolder> {
    let h = if home.is_empty() {
        guess_home(abs_path).unwrap_or_default()
    } else {
        home.to_owned()
    };
    let target = normalize_fs_path(abs_path, &h);
    let windows = is_windows_drive(&target);
    let mut best: Option<&SyncthingFolder> = None;
    let mut best_length: i64 = -1;
    for folder in folders {
        if folder.path.is_empty() {
            continue;
        }
        let dir = normalize_fs_path(&folder.path, &h);
        if dir.starts_with('~') {
            continue;
        }
        if is_within_fs_path(&target, &dir, windows) && dir.chars().count() as i64 > best_length {
            best = Some(folder);
            best_length = dir.chars().count() as i64;
        }
    }
    best.cloned()
}

/// Recommended .stignore for a vault shared with Syncthing (comments in Polish). Syncthing does
/// not sync .stignore itself: it belongs on every device.
pub fn stignore_template() -> String {
    "// Brulion — zalecany plik .stignore dla folderu z notatkami.\n\
// Syncthing nie synchronizuje samego pliku .stignore: skopiuj go na każde urządzenie.\n\
// Prefiks (?d) pozwala Syncthingowi usunąć taki plik, gdy blokuje usunięcie folderu.\n\
\n\
// Kosz Brulionu — usunięte notatki zostają lokalnie na każdym urządzeniu.\n\
/.trash\n\
\n\
// Lokalny stan urządzenia Brulionu (zgody rozszerzeń, blokada aplikacji, wtyczki).\n\
/.brulion/state\n\
/.brulion/ext-approvals.json\n\
/.brulion/extensions\n\
\n\
// Czaty AI i wątki agentów zostają lokalnie na każdym urządzeniu i synchronizują się na żywo przez Tailscale/ACP.\n\
/.brulion/chats\n\
\n\
// Pliki systemowe macOS i Windows.\n\
(?d).DS_Store\n\
(?d)Thumbs.db\n\
\n\
// Układ okien Obsidiana — każde urządzenie ma własny.\n\
/.obsidian/workspace*.json\n\
\n\
// Kopie zapasowe i kosz Logseqa.\n\
/logseq/bak\n\
/logseq/.recycle\n\
\n\
// Pliki tymczasowe (także zapisy w toku Brulionu).\n\
*.tmp\n\
(?d).brulion-tmp-*\n"
        .to_owned()
}

/// A non-negative count from the REST API (bytes, errors). Garbage is clamped: negative or not a
/// number → 0, beyond the `i64` range → its maximum.
fn json_count(value: &Value) -> i64 {
    if !matches!(value, Value::Integer(_) | Value::Double(_)) {
        return 0;
    }
    let d = value.to_double();
    if d.is_nan() || d <= 0.0 {
        return 0;
    }
    if d >= 9_223_372_036_854_775_808.0 {
        return i64::MAX;
    }
    value.to_integer_or(d as i64)
}

/// a + b for non-negative counts, saturating instead of overflowing, as an int.
fn sum_counts(a: i64, b: i64) -> i32 {
    let sum = a.saturating_add(b);
    sum.min(i64::from(i32::MAX)) as i32
}

#[derive(Debug, Clone, Default)]
pub struct FoldersResult {
    pub folders: Vec<SyncthingFolder>,
    pub error: SyncthingError,
}

#[derive(Debug, Clone, Default)]
pub struct ConnectionsResult {
    pub connected: i32,
    pub error: SyncthingError,
}

/// Where the client's debug lines go (category "brulion.net").
pub type SyncthingLogSink = Rc<dyn Fn(Level, &str)>;

struct Inner {
    api_key: String,
    _secret_api_key: ScopedSecret<'static>,
    transport: Option<Rc<dyn HttpTransport>>,
    post: Post,
    now: NowMs,
    url: String,
    folder_id: RefCell<String>,
    home: RefCell<String>,
    timeout_ms: Cell<i32>,
    log: RefCell<Option<SyncthingLogSink>>,
    me: Weak<Inner>,
}

/// Client for the Syncthing REST API (header X-API-Key).
pub struct SyncthingClient {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for SyncthingClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncthingClient")
            .field("url", &self.inner.url)
            .finish_non_exhaustive()
    }
}

type JsonCallback = Box<dyn FnOnce(Value, SyncthingError)>;

impl Inner {
    fn get_json(&self, path: &str, done: JsonCallback) {
        let mut request = TransportRequest::new("GET", &format!("{}{path}", self.url));
        request.headers = vec![
            ("X-API-Key".to_owned(), self.api_key.clone()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        request.timeout_ms = self.timeout_ms.get();
        let w = self.me.clone();
        let observed = w.clone();
        let path = path.to_owned();
        send_request(
            self.transport.as_ref(),
            &self.post,
            &self.now,
            request,
            Box::new(move |response: TransportResponse| {
                let Some(me) = w.upgrade() else { return };
                if response.status == 0 {
                    done(
                        Value::Undefined,
                        SyncthingError {
                            status: 0,
                            message: format!(
                                "Syncthing is not reachable at {}: {}",
                                me.url, response.network_error
                            ),
                        },
                    );
                    return;
                }
                if !(200..300).contains(&response.status) {
                    let hint = if response.status == 401 || response.status == 403 {
                        " (wrong API key?)"
                    } else {
                        ""
                    };
                    done(
                        Value::Undefined,
                        SyncthingError {
                            status: response.status,
                            message: format!("GET {path} failed: HTTP {}{hint}", response.status),
                        },
                    );
                    return;
                }
                match parse(&response.body) {
                    Ok(doc) => done(doc, SyncthingError::default()),
                    Err(_) => done(
                        Value::Undefined,
                        SyncthingError {
                            status: response.status,
                            message: format!("GET {path}: invalid JSON"),
                        },
                    ),
                }
            }),
            Some(Box::new(move |exchange: &Exchange| {
                let Some(me) = observed.upgrade() else { return };
                let sink = me.log.borrow().clone();
                if let Some(sink) = sink {
                    let route = brulion_qurl::Url::parse(
                        &exchange.url,
                        brulion_qurl::ParsingMode::Tolerant,
                    )
                    .path_decoded();
                    let outcome = if exchange.status != 0 {
                        exchange.status.to_string()
                    } else {
                        exchange.network_error.clone()
                    };
                    sink(
                        Level::Debug,
                        &format!(
                            "syncthing GET {route} -> {outcome} in {}",
                            format_ms(exchange.elapsed_ms)
                        ),
                    );
                }
            })),
        );
    }

    fn connections(&self, done: Callback<ConnectionsResult>) {
        self.get_json(
            "/rest/system/connections",
            Box::new(move |doc, error| {
                let mut result = ConnectionsResult {
                    connected: 0,
                    error,
                };
                if let Some(connections) = doc.get("connections").as_object() {
                    for (_, value) in connections.iter() {
                        if value.get("connected").to_bool() {
                            result.connected += 1;
                        }
                    }
                }
                done(result);
            }),
        );
    }

    fn ping(&self, done: Callback<bool>) {
        self.get_json(
            "/rest/system/ping",
            Box::new(move |doc, error| {
                done(!error.is_error() && doc.get("ping").as_str() == Some("pong"));
            }),
        );
    }

    fn folders(&self, done: Callback<FoldersResult>) {
        self.get_json(
            "/rest/config/folders",
            Box::new(move |doc, error| {
                let mut result = FoldersResult::default();
                if error.is_error() {
                    result.error = error;
                } else if let Some(array) = doc.as_array() {
                    for value in array {
                        let id = value.get("id").to_qstring();
                        if id.is_empty() {
                            continue;
                        }
                        let mut label = value.get("label").to_qstring();
                        if label.is_empty() {
                            label = id.clone();
                        }
                        let paused = value.get("paused");
                        result.folders.push(SyncthingFolder {
                            id,
                            label,
                            path: value.get("path").to_qstring(),
                            paused: paused.is_bool().then(|| paused.to_bool()),
                        });
                    }
                } else {
                    result.error = SyncthingError {
                        status: 200,
                        message: "Unexpected /rest/config/folders response".to_owned(),
                    };
                }
                done(result);
            }),
        );
    }
}

/// The folder (or daemon) status and the connection count, fetched in parallel.
struct Join {
    pending: Cell<i32>,
    with_connections: Cell<bool>,
    connected: Cell<Option<i32>>,
    status: RefCell<SyncthingStatus>,
    done: RefCell<Option<Callback<SyncthingStatus>>>,
}

impl Join {
    fn arrive(&self) {
        self.pending.set(self.pending.get() - 1);
        if self.pending.get() > 0 {
            return;
        }
        let mut status = self.status.borrow().clone();
        if self.with_connections.get() {
            status.connected = self.connected.get();
        }
        if let Some(done) = self.done.borrow_mut().take() {
            done(status);
        }
    }
}

impl SyncthingClient {
    /// `api_key` from Syncthing's settings (Actions → Settings → API Key); `url` empty =
    /// [`syncthing_default_url`]. The transport, the host's event loop and a monotonic clock in
    /// ms are lent. The key is masked in every log line while the client lives.
    pub fn new(
        api_key: &str,
        transport: Option<Rc<dyn HttpTransport>>,
        url: &str,
        post: Post,
        now: NowMs,
    ) -> Self {
        let mut url = trim_trailing_slashes(url.trim()).to_owned();
        if url.is_empty() {
            url = syncthing_default_url();
        }
        let inner = Rc::new_cyclic(|me| Inner {
            api_key: api_key.to_owned(),
            _secret_api_key: ScopedSecret::new(api_key),
            transport,
            post,
            now,
            url,
            folder_id: RefCell::new(String::new()),
            home: RefCell::new(String::new()),
            timeout_ms: Cell::new(10_000),
            log: RefCell::new(None),
            me: me.clone(),
        });
        Self { inner }
    }

    pub fn url(&self) -> &str {
        &self.inner.url
    }

    /// Folder used by `status` when called without an id.
    pub fn set_folder_id(&self, folder_id: &str) {
        *self.inner.folder_id.borrow_mut() = folder_id.to_owned();
    }

    pub fn folder_id(&self) -> String {
        self.inner.folder_id.borrow().clone()
    }

    /// Home folder used to expand "~" in folder paths (else guessed from the path searched for).
    pub fn set_home(&self, home: &str) {
        *self.inner.home.borrow_mut() = home.to_owned();
    }

    /// Time limit per request in ms (default 10 000).
    pub fn set_timeout(&self, msec: i32) {
        self.inner.timeout_ms.set(msec.max(0));
    }

    pub fn set_log(&self, sink: Option<SyncthingLogSink>) {
        *self.inner.log.borrow_mut() = sink;
    }

    /// True when the daemon answers /rest/system/ping with this API key.
    pub fn ping(&self, done: Callback<bool>) {
        self.inner.ping(done);
    }

    /// Configured folders (error when unreachable, unauthorised or malformed).
    pub fn folders(&self, done: Callback<FoldersResult>) {
        self.inner.folders(done);
    }

    /// Number of connected remote devices.
    pub fn connections(&self, done: Callback<ConnectionsResult>) {
        self.inner.connections(done);
    }

    /// Status of `folder_id` (empty: the configured folder). Without any folder: whether the
    /// daemon is reachable plus the connection count. Never fails: problems give state "offline"
    /// with `error`.
    pub fn status(&self, folder_id: &str, done: Callback<SyncthingStatus>) {
        let join = Rc::new(Join {
            pending: Cell::new(2),
            with_connections: Cell::new(false),
            connected: Cell::new(None),
            status: RefCell::new(SyncthingStatus::default()),
            done: RefCell::new(Some(done)),
        });
        let first = Rc::clone(&join);
        self.inner.connections(Box::new(move |result| {
            if !result.error.is_error() {
                first.connected.set(Some(result.connected));
            }
            first.arrive();
        }));
        let id = if folder_id.is_empty() {
            self.folder_id()
        } else {
            folder_id.to_owned()
        };
        if id.is_empty() {
            self.inner.ping(Box::new(move |ok| {
                {
                    let mut status = join.status.borrow_mut();
                    status.state = if ok { "idle" } else { "offline" }.to_owned();
                    status.completion = if ok { 100.0 } else { 0.0 };
                    if !ok {
                        status.error = "unreachable".to_owned();
                    }
                }
                join.with_connections.set(true);
                join.arrive();
            }));
            return;
        }
        let path = format!(
            "/rest/db/status?folder={}",
            to_percent_encoding(id.as_bytes(), b"", b"")
        );
        self.inner.get_json(
            &path,
            Box::new(move |doc, error| {
                {
                    let mut status = join.status.borrow_mut();
                    status.folder_id = id.clone();
                    if error.is_error() {
                        status.state = "offline".to_owned();
                        status.error = error.message;
                    } else {
                        status.state = doc.get("state").to_qstring();
                        if status.state.is_empty() {
                            status.state = "unknown".to_owned();
                        }
                        status.need_bytes = json_count(doc.get("needBytes"));
                        status.global_bytes = json_count(doc.get("globalBytes"));
                        status.completion =
                            completion_percent(status.need_bytes, status.global_bytes);
                        status.errors = sum_counts(
                            json_count(doc.get("errors")),
                            json_count(doc.get("pullErrors")),
                        );
                        join.with_connections.set(true);
                    }
                }
                join.arrive();
            }),
        );
    }

    /// The configured folder that contains `abs_path` (e.g. the vault folder), if any.
    pub fn find_folder_for_path(
        &self,
        abs_path: &str,
        done: Callback<(Option<SyncthingFolder>, SyncthingError)>,
    ) {
        let w = self.inner.me.clone();
        let abs_path = abs_path.to_owned();
        self.inner.folders(Box::new(move |result| {
            let Some(me) = w.upgrade() else { return };
            if result.error.is_error() {
                done((None, result.error));
                return;
            }
            let home = me.home.borrow().clone();
            done((
                find_folder_for_path(&result.folders, &abs_path, &home),
                SyncthingError::default(),
            ));
        }));
    }
}
