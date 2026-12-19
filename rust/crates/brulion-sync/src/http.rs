//! The HTTP seam of the sync module (`http.h`): everything that talks HTTP — the WebDAV client,
//! the Syncthing client, the encrypting layer, the folder transport — does it through
//! [`HttpTransport`], so each is testable without a network (the tests have an in-memory WebDAV
//! server) and the host brings the real network ([`HostTransport`] over `brulion-host`'s `Http`).
//!
//! Single-threaded like the engine: [`HttpTransport::send`] answers through its callback exactly
//! once, from the host's event loop, never inside the call (the client tolerates a transport that
//! does answer inside it, see `request`).
//!
//! What the C++ `NetworkHttpTransport` does with Qt's network stack — redirects followed only to
//! the same server ([`is_same_server`]), the time limit, the limit of an answer's size — is the
//! host's: a transport that reads a network applies them; [`crate::request::send_request`]
//! checks the size limit for the ones that do not.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::rc::Rc;

use brulion_host::{Header, Http, HttpError, HttpRequest as HostRequest};
use brulion_qurl::{ParsingMode, Url};

use crate::remote::Callback;

/// What an answer may be at most, in bytes, when the request names no limit (`DefaultMaxBodyBytes`).
pub const DEFAULT_MAX_BODY_BYTES: i64 = 256 * 1024 * 1024;
/// The largest piece handed to a sink or read from a body (`StreamPieceBytes`).
pub const STREAM_PIECE_BYTES: usize = 256 * 1024;

/// A body's piece sink: false stops the transfer.
pub type PieceFn = Rc<dyn Fn(&[u8]) -> bool>;
/// Transfer progress: payload bytes sent, bytes received so far.
pub type ProgressFn = Rc<dyn Fn(i64, i64)>;

/// Stops a request on its way (`HttpAbort`): [`HttpAbort::abort`] ends it as a broken connection
/// would, or does nothing when it is over.
#[derive(Default)]
pub struct HttpAbort {
    aborted: Cell<bool>,
    hook: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl std::fmt::Debug for HttpAbort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpAbort")
            .field("aborted", &self.aborted.get())
            .finish()
    }
}

impl HttpAbort {
    pub fn abort(&self) {
        self.aborted.set(true);
        let hook = self.hook.borrow_mut().take();
        if let Some(hook) = hook {
            hook();
        }
    }

    pub fn aborted(&self) -> bool {
        self.aborted.get()
    }

    /// The transport's: how to stop its request — at once when `abort` came first.
    pub fn on_abort(&self, hook: Box<dyn FnOnce()>) {
        if self.aborted.get() {
            hook();
        } else {
            *self.hook.borrow_mut() = Some(hook);
        }
    }
}

/// An upload's body read as it is sent: exactly `size` bytes, then the end. A transport that
/// streams reads until the reader returns 0.
pub struct BodyReader {
    pub reader: Box<dyn Read>,
    pub size: i64,
}

impl std::fmt::Debug for BodyReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BodyReader")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// `HttpRequest`.
#[derive(Default)]
pub struct TransportRequest {
    /// "GET", "PUT", "PROPFIND", "MKCOL", …
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Time limit in ms for the whole exchange; 0 = none.
    pub timeout_ms: i32,
    /// `timeout_ms` counts only the time without data.
    pub timeout_while_idle: bool,
    /// Transfer progress, from the event loop; counts as activity for stall detection.
    pub on_progress: Option<ProgressFn>,
    /// The largest answer accepted, in bytes; 0 = [`DEFAULT_MAX_BODY_BYTES`].
    pub max_body_bytes: i64,
    /// The answer's body as it arrives (a 2xx answer's), piece by piece.
    pub on_data: Option<PieceFn>,
    /// Lets the sender stop the request on its way.
    pub abort: Option<Rc<HttpAbort>>,
    /// Only for a transport that [`HttpTransport::streams`]: the body is read from here as it
    /// is sent (`body` stays empty).
    pub body_reader: Option<BodyReader>,
    /// Only for a transport that streams: a 2xx answer's body goes here piece by piece instead of
    /// into [`TransportResponse::body`]. False stops the request.
    pub body_sink: Option<PieceFn>,
}

impl std::fmt::Debug for TransportRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransportRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("body", &self.body.len())
            .field("timeout_ms", &self.timeout_ms)
            .finish_non_exhaustive()
    }
}

impl TransportRequest {
    pub fn new(method: &str, url: &str) -> Self {
        Self {
            method: method.to_owned(),
            url: url.to_owned(),
            ..Self::default()
        }
    }

    /// `maxBodyBytes`, or the default.
    pub fn body_limit(&self) -> i64 {
        body_limit(self.max_body_bytes)
    }

    /// Value of a request header (any case), "" when absent.
    pub fn header(&self, name: &str) -> String {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    pub fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
    }
}

/// `maxBodyBytes` as a limit: itself when positive, else the default.
pub fn body_limit(max_body_bytes: i64) -> i64 {
    if max_body_bytes > 0 {
        max_body_bytes
    } else {
        DEFAULT_MAX_BODY_BYTES
    }
}

/// HTTP response headers indexed by lower-cased header name.
#[expect(
    clippy::disallowed_types,
    reason = "public HTTP header lookup map constructed by brulion-cli and src-tauri; looked up by lower-cased name and never serialized in iteration order"
)]
pub type TransportHeaders = std::collections::HashMap<String, String>;

/// `HttpResponse`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransportResponse {
    /// HTTP status; 0 = no HTTP answer (see `network_error`).
    pub status: i32,
    /// Names in lower case.
    pub headers: TransportHeaders,
    pub body: Vec<u8>,
    /// Transport failure (DNS, refused, TLS, timeout).
    pub network_error: String,
    /// The time limit expired.
    pub timed_out: bool,
    /// The body was larger than the request's limit: no status, no body.
    pub too_large: bool,
    /// "h2" / "http/1.1" when the transport knows it.
    pub protocol: String,
    /// Why a layer before the server (the encrypting one) answered in its place (English, no
    /// secret): it goes into the error's message. "" for a server's answer.
    pub reason: String,
}

impl TransportResponse {
    /// An answer with a status and a body.
    pub fn with_status(status: i32, body: &[u8]) -> Self {
        Self {
            status,
            body: body.to_vec(),
            ..Self::default()
        }
    }

    /// An answer with a status, a body and headers (names are lower-cased).
    pub fn with_headers(status: i32, body: &[u8], headers: &[(&str, &str)]) -> Self {
        let mut r = Self::with_status(status, body);
        for (name, value) in headers {
            r.headers
                .insert(name.to_ascii_lowercase(), (*value).to_owned());
        }
        r
    }

    /// Value of a response header (any case), "" when absent.
    pub fn header(&self, name: &str) -> String {
        self.headers
            .get(&name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    /// The answer to a request whose answer is over its limit: there is no status and no body,
    /// and the error says so — who does not ask sees a failed request, never a cut answer.
    pub fn oversized(method: &str, url: &str, max_body_bytes: i64) -> Self {
        let shown = Url::parse(url, ParsingMode::Tolerant).to_string_removing(true, false, false);
        Self {
            too_large: true,
            network_error: format!(
                "The answer to {method} {shown} is larger than {} bytes",
                body_limit(max_body_bytes)
            ),
            ..Self::default()
        }
    }
}

/// Sends HTTP requests. Implementations call `done` exactly once, from the event loop (never
/// inside the call; the client tolerates a transport that does).
pub trait HttpTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>);
    /// True when the transport reads [`TransportRequest::body_reader`] and hands an answer to
    /// [`TransportRequest::body_sink`] piece by piece. False (the default): the sender never
    /// sets them, and bodies travel whole.
    fn streams(&self) -> bool {
        false
    }
}

/// The port a URL leads to: its own, or the scheme's.
fn effective_port(url: &Url) -> i32 {
    if url.port() >= 0 {
        url.port()
    } else if url.scheme().eq_ignore_ascii_case("https") {
        443
    } else {
        80
    }
}

/// Does a redirect from `origin` to `target` stay with the same server, so that the request's
/// Authorization header may follow it? The same host and port — another port of a host is
/// another program, perhaps another user's — or the usual upgrade from http to https, each on its
/// default port. Never from https down to http, never to another scheme. (Followed by the host's
/// transport, as `NetworkHttpTransport` does.)
pub fn is_same_server(origin: &str, target: &str) -> bool {
    let origin = Url::parse(origin, ParsingMode::Tolerant);
    let target = Url::parse(target, ParsingMode::Tolerant);
    let origin_secure = origin.scheme().eq_ignore_ascii_case("https");
    let target_secure = target.scheme().eq_ignore_ascii_case("https");
    if !target_secure && !target.scheme().eq_ignore_ascii_case("http") {
        return false;
    }
    if !target.host().eq_ignore_ascii_case(&origin.host()) || (origin_secure && !target_secure) {
        return false;
    }
    if effective_port(&target) == effective_port(&origin) {
        return true;
    }
    !origin_secure
        && target_secure
        && effective_port(&origin) == 80
        && effective_port(&target) == 443
}

// ---------------------------------------------------------------------------------------------
// The host's network

/// [`HttpTransport`] over the host's [`Http`]: bodies travel whole (it does not stream), the
/// time limit is the host's (`timeout_ms` of its request), redirects, proxies and certificates
/// are its network stack's. A request's `Content-Length` is the host's to set.
pub struct HostTransport {
    http: Rc<dyn Http>,
}

impl std::fmt::Debug for HostTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HostTransport")
    }
}

impl HostTransport {
    pub fn new(http: Rc<dyn Http>) -> Self {
        Self { http }
    }
}

impl HttpTransport for HostTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let method = request.method.clone();
        let url = request.url.clone();
        let timeout_ms = request.timeout_ms;
        let mut host = HostRequest::new(request.method, request.url);
        host.headers = request
            .headers
            .into_iter()
            .map(|(name, value)| Header::new(name, value))
            .collect();
        host.body = request.body;
        host.timeout_ms = u32::try_from(timeout_ms).unwrap_or(0);
        self.http.send(
            host,
            Box::new(move |result| {
                let response = match result {
                    Ok(answer) => {
                        let mut r = TransportResponse {
                            status: i32::from(answer.status),
                            body: answer.body,
                            ..TransportResponse::default()
                        };
                        for header in answer.headers {
                            r.headers
                                .insert(header.name.to_ascii_lowercase(), header.value);
                        }
                        r
                    }
                    Err(HttpError::Timeout) => TransportResponse {
                        timed_out: true,
                        network_error: timeout_text(&method, &url, timeout_ms),
                        ..TransportResponse::default()
                    },
                    Err(HttpError::Cancelled) => TransportResponse {
                        network_error: "Stopped".to_owned(),
                        ..TransportResponse::default()
                    },
                    Err(HttpError::Network(message)) => TransportResponse {
                        network_error: message,
                        ..TransportResponse::default()
                    },
                };
                done(response);
            }),
        );
    }
}

/// `"GET https://h/x timed out after 30 s"` (the limit in whole seconds, rounded up).
pub fn timeout_text(method: &str, url: &str, timeout_ms: i32) -> String {
    let shown = Url::parse(url, ParsingMode::Tolerant).to_string_removing(true, false, false);
    format!(
        "{method} {shown} timed out after {} s",
        (i64::from(timeout_ms) + 999) / 1000
    )
}
