//! The shipped binary's own HTTP(S) client: [`brulion_host::Http`] over `ureq` and rustls (ring),
//! so that `publish run` to GitHub Pages, WebDAV and Nextcloud, and `import --from todoist|airtable`
//! work without a host that lends a network stack (`main.rs` plugs it in with
//! [`Context::with_http`](crate::context::Context::with_http); [`Context::new`] stays offline, so
//! no test of the library touches the network by accident).
//!
//! It is the transport of `acp serve --nextcloud`'s sync ([`UreqTransport`]) behind the host's
//! interface, with the same rules:
//!
//! * any status is an answer (a 401 or a 500 is a response, never a transport error); only no
//!   answer at all is [`HttpError::Network`] / [`HttpError::Timeout`];
//! * any method, `PROPFIND`, `MKCOL` and the rest of WebDAV's;
//! * redirects are followed only to the same server ([`brulion_sync::http::is_same_server`]), so
//!   the `Authorization` header never reaches another origin; a redirect elsewhere is returned to
//!   the caller as the 3xx answer it is;
//! * the system's root certificates, webpki-roots' when it has none; no OpenSSL.
//!
//! The [`Http`] contract wants a callback never to run inside `send`: a request waits in a queue
//! and [`UreqHttp::step`] (the [`HttpDriver`]'s `step`) sends one and calls its callback. The one
//! thread of the command waits for each answer.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use brulion_host::{Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, RequestId};
use brulion_sync::http::{TransportRequest, TransportResponse};

use crate::commands::serve_sync::UreqTransport;
use crate::context::HttpDriver;

/// The time limit of a request that sets none (`timeout_ms` 0): without progress for this long it
/// fails with [`HttpError::Timeout`].
const DEFAULT_TIMEOUT_MS: i32 = 120_000;

struct Pending {
    id: u64,
    request: HttpRequest,
    done: HttpCallback,
}

/// [`Http`] over `ureq`: requests queue up, [`UreqHttp::step`] sends them one by one.
#[derive(Default)]
pub struct UreqHttp {
    /// Built by the first request (loading the system's certificates costs, and a command that
    /// sends nothing never pays it).
    transport: OnceCell<UreqTransport>,
    next: Cell<u64>,
    queue: RefCell<VecDeque<Pending>>,
    cancelled: RefCell<VecDeque<HttpCallback>>,
}

impl std::fmt::Debug for UreqHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UreqHttp")
            .field("waiting", &self.queue.borrow().len())
            .finish_non_exhaustive()
    }
}

impl UreqHttp {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sends the next request and calls its callback; `false` when nothing was waiting.
    pub fn step(&self) -> bool {
        let cancelled = self.cancelled.borrow_mut().pop_front();
        if let Some(done) = cancelled {
            done(Err(HttpError::Cancelled));
            return true;
        }
        let next = self.queue.borrow_mut().pop_front();
        let Some(pending) = next else {
            return false;
        };
        let result = self.execute(&pending.request);
        (pending.done)(result);
        true
    }

    fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        let transport = self.transport.get_or_init(UreqTransport::new);
        let timeout_ms = if request.timeout_ms == 0 {
            DEFAULT_TIMEOUT_MS
        } else {
            i32::try_from(request.timeout_ms).unwrap_or(i32::MAX)
        };
        let mut wire = TransportRequest::new(&request.method, &request.url);
        wire.headers = request
            .headers
            .iter()
            .map(|h| (h.name.clone(), h.value.clone()))
            .collect();
        wire.body = request.body.clone();
        wire.timeout_ms = timeout_ms;
        // The limit counts the time without data, so a large upload is not cut short.
        wire.timeout_while_idle = true;
        answer_of(transport.execute(&wire))
    }
}

/// The host's result of the transport's answer.
fn answer_of(response: TransportResponse) -> Result<HttpResponse, HttpError> {
    if response.timed_out {
        return Err(HttpError::Timeout);
    }
    if response.too_large || response.status == 0 {
        let message = if response.network_error.is_empty() {
            "No answer".to_owned()
        } else {
            response.network_error
        };
        return Err(HttpError::Network(message));
    }
    let mut headers: Vec<Header> = response
        .headers
        .into_iter()
        .map(|(name, value)| Header::new(name, value))
        .collect();
    headers.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(HttpResponse {
        status: u16::try_from(response.status).unwrap_or(0),
        headers,
        body: response.body,
    })
}

impl Http for UreqHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = self.next.get() + 1;
        self.next.set(id);
        self.queue
            .borrow_mut()
            .push_back(Pending { id, request, done });
        RequestId(id)
    }

    fn cancel(&self, id: RequestId) {
        let mut queue = self.queue.borrow_mut();
        if let Some(at) = queue.iter().position(|p| p.id == id.0)
            && let Some(pending) = queue.remove(at)
        {
            self.cancelled.borrow_mut().push_back(pending.done);
        }
    }
}

/// The driver `main.rs` installs: [`UreqHttp`] and its `step`.
pub fn default_driver() -> HttpDriver {
    let http = Rc::new(UreqHttp::new());
    let stepper = Rc::clone(&http);
    HttpDriver {
        http,
        step: Box::new(move || stepper.step()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use super::*;

    /// What a one-shot test server saw of a request.
    #[derive(Debug, Clone, Default)]
    struct Seen {
        method: String,
        target: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl Seen {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
    }

    type Reply = Box<dyn Fn(&Seen) -> (u16, Vec<(String, String)>, Vec<u8>) + Send>;

    /// A loopback server answering every request with `reply`, recording what it saw.
    fn serve(reply: Reply) -> (u16, Arc<Mutex<Vec<Seen>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut writer = stream;
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let mut request = Seen {
                    method: parts.next().unwrap_or("").to_owned(),
                    target: parts.next().unwrap_or("").to_owned(),
                    ..Seen::default()
                };
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                        break;
                    }
                    if let Some((n, v)) = h.split_once(':') {
                        request
                            .headers
                            .push((n.trim().to_owned(), v.trim().to_owned()));
                    }
                }
                let length: usize = request
                    .header("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                request.body = vec![0; length];
                let _ = reader.read_exact(&mut request.body);
                let (status, headers, body) = reply(&request);
                log.lock().unwrap().push(request);
                let mut head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (n, v) in headers {
                    head.push_str(&format!("{n}: {v}\r\n"));
                }
                head.push_str("\r\n");
                let _ = writer.write_all(head.as_bytes());
                let _ = writer.write_all(&body);
            }
        });
        (port, seen)
    }

    /// Sends `request` through the driver the way a command does: queue, step, callback.
    fn round_trip(http: &UreqHttp, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        let slot: Rc<RefCell<Option<Result<HttpResponse, HttpError>>>> = Rc::default();
        let sink = Rc::clone(&slot);
        http.send(request, Box::new(move |r| *sink.borrow_mut() = Some(r)));
        assert!(
            slot.borrow().is_none(),
            "the callback ran inside send (the Http contract)"
        );
        assert!(http.step());
        assert!(!http.step(), "nothing is left");
        slot.borrow_mut().take().expect("the callback ran")
    }

    fn request(method: &str, port: u16, path: &str) -> HttpRequest {
        let mut r = HttpRequest::new(method, format!("http://127.0.0.1:{port}{path}"));
        r.timeout_ms = 10_000;
        r
    }

    #[test]
    fn webdav_methods_headers_bodies_and_polish_paths_arrive_intact() {
        let (port, seen) = serve(Box::new(|_| {
            (207, vec![("ETag".into(), "\"e42\"".into())], "<ok/>".into())
        }));
        let http = UreqHttp::new();
        for method in ["PROPFIND", "MKCOL", "PUT", "DELETE"] {
            let mut r = request(
                method,
                port,
                "/dav/%C5%82%C4%85ka/%C5%BC%C3%B3%C5%82%C4%87.md",
            );
            r.headers = vec![
                Header::new("Authorization", "Basic dXplcjpoYXNsbw=="),
                Header::new("Depth", "1"),
                Header::new("If-None-Match", "*"),
            ];
            if method == "PUT" || method == "PROPFIND" {
                r.body = "Zażółć gęślą jaźń".as_bytes().to_vec();
            }
            let response = round_trip(&http, r).expect("an answer");
            assert_eq!(response.status, 207, "{method}");
            assert_eq!(response.body, b"<ok/>");
            assert_eq!(
                response.header("etag"),
                Some("\"e42\""),
                "{:?}",
                response.headers
            );
        }
        let seen = seen.lock().unwrap();
        let methods: Vec<&str> = seen.iter().map(|s| s.method.as_str()).collect();
        assert_eq!(methods, ["PROPFIND", "MKCOL", "PUT", "DELETE"]);
        for s in seen.iter() {
            assert_eq!(s.target, "/dav/%C5%82%C4%85ka/%C5%BC%C3%B3%C5%82%C4%87.md");
            assert_eq!(s.header("authorization"), Some("Basic dXplcjpoYXNsbw=="));
            assert_eq!(s.header("depth"), Some("1"));
            assert_eq!(s.header("if-none-match"), Some("*"));
        }
        assert_eq!(seen[2].body, "Zażółć gęślą jaźń".as_bytes());
        assert_eq!(seen[1].body, b"", "MKCOL carries no body");
    }

    #[test]
    fn a_failure_status_is_an_answer_not_an_error() {
        let (port, _) = serve(Box::new(|s| match s.target.as_str() {
            "/401" => (401, vec![], b"no".to_vec()),
            "/412" => (412, vec![], Vec::new()),
            _ => (500, vec![], "błąd serwera".as_bytes().to_vec()),
        }));
        let http = UreqHttp::new();
        for (path, status) in [("/401", 401), ("/412", 412), ("/boom", 500)] {
            let response = round_trip(&http, request("GET", port, path)).expect("an answer");
            assert_eq!(response.status, status, "{path}");
        }
        let response = round_trip(&http, request("GET", port, "/boom")).unwrap();
        assert_eq!(response.body, "błąd serwera".as_bytes());
    }

    #[test]
    fn a_redirect_on_the_same_server_is_followed_with_its_credentials() {
        let (port, seen) = serve(Box::new(|s| {
            if s.target == "/stare" {
                (307, vec![("Location".into(), "/nowe".into())], Vec::new())
            } else {
                (200, vec![], b"tu".to_vec())
            }
        }));
        let http = UreqHttp::new();
        let mut r = request("PUT", port, "/stare");
        r.headers = vec![Header::new("Authorization", "Basic c2VrcmV0")];
        r.body = b"dane".to_vec();
        let response = round_trip(&http, r).expect("an answer");
        assert_eq!(
            (response.status, response.body.as_slice()),
            (200, &b"tu"[..])
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].target, "/nowe");
        assert_eq!(seen[1].method, "PUT");
        assert_eq!(seen[1].body, b"dane");
        assert_eq!(seen[1].header("authorization"), Some("Basic c2VrcmV0"));
    }

    #[test]
    fn a_redirect_to_another_origin_is_not_followed_and_gets_no_credentials() {
        let (other_port, other_seen) = serve(Box::new(|_| (200, vec![], b"obcy".to_vec())));
        let (port, seen) = serve(Box::new(move |_| {
            (
                302,
                vec![(
                    "Location".into(),
                    format!("http://127.0.0.1:{other_port}/skarb"),
                )],
                Vec::new(),
            )
        }));
        let http = UreqHttp::new();
        let mut r = request("GET", port, "/dane");
        r.headers = vec![Header::new("Authorization", "Bearer tajny-token")];
        let response = round_trip(&http, r).expect("the redirect itself is the answer");
        assert_eq!(response.status, 302);
        assert!(
            response.header("location").unwrap().contains("/skarb"),
            "{:?}",
            response.headers
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
        thread::sleep(Duration::from_millis(100));
        assert!(
            other_seen.lock().unwrap().is_empty(),
            "the other origin got a request: {:?}",
            other_seen.lock().unwrap()
        );
    }

    #[test]
    fn no_answer_is_a_network_error_or_a_timeout() {
        // A port nobody listens on.
        let closed = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let http = UreqHttp::new();
        let err = round_trip(&http, request("GET", closed, "/")).unwrap_err();
        assert!(matches!(err, HttpError::Network(_)), "{err:?}");

        // A server that accepts and never answers.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = silent.local_addr().unwrap().port();
        thread::spawn(move || {
            let held: Vec<_> = silent.incoming().flatten().collect();
            thread::sleep(Duration::from_secs(5));
            drop(held);
        });
        let mut r = request("GET", port, "/");
        r.timeout_ms = 300;
        let err = round_trip(&http, r).unwrap_err();
        assert_eq!(err, HttpError::Timeout);
    }

    #[test]
    fn a_queued_request_can_be_cancelled() {
        let http = UreqHttp::new();
        let slot: Rc<RefCell<Option<Result<HttpResponse, HttpError>>>> = Rc::default();
        let sink = Rc::clone(&slot);
        let id = http.send(
            request("GET", 9, "/"),
            Box::new(move |r| *sink.borrow_mut() = Some(r)),
        );
        http.cancel(id);
        assert!(http.step());
        assert_eq!(slot.borrow_mut().take(), Some(Err(HttpError::Cancelled)));
        assert!(!http.step());
    }
}
