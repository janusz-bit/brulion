//! Tests for `hooks` (`brulion-cli app hooks serve`, ported from
//! `tests/cli/tst_cli_process.cpp::appHooks`) and `hostsync` (`HostSync`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use brulion_host::Clock;
use brulion_qt::HostAddress;
use brulion_qtjson::{Object, Value, parse};
use jiff::civil::DateTime;

use brulion_cli_serve::hooks::{
    DEFAULT_PORT, HookAppClient, HookRelay, HookTransportAction, MAX_REQUESTS_PER_MINUTE,
    started_envelope, validate_hook_serve_args, verify_hook_grant,
};
use brulion_cli_serve::hostsync::{HostSync, HostSyncOptions, SyncOutcomeReport, SyncRunner};
use brulion_cli_serve::http::{Request, Response};
use brulion_webhook::MAX_BODY_BYTES;

struct FakeClock {
    utc: AtomicI64,
    mono: AtomicU64,
}

impl FakeClock {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            utc: AtomicI64::new(1_795_251_600_000),
            mono: AtomicU64::new(1_000),
        })
    }

    fn advance(&self, ms: u64) {
        self.mono.fetch_add(ms, Ordering::Relaxed);
        self.utc.fetch_add(ms as i64, Ordering::Relaxed);
    }
}

impl Clock for FakeClock {
    fn now_local(&self) -> DateTime {
        DateTime::constant(2026, 11, 21, 9, 0, 0, 0)
    }
    fn now_utc_ms(&self) -> i64 {
        self.utc.load(Ordering::Relaxed)
    }
    fn monotonic_ms(&self) -> u64 {
        self.mono.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Default)]
struct FakeHookApp {
    calls: Vec<(String, Object)>,
    hello_error: Option<String>,
    known_token: String,
    busy_token: String,
    fail_calls: bool,
}

impl HookAppClient for FakeHookApp {
    fn call(&mut self, method: &str, params: &Object) -> Result<Object, String> {
        self.calls.push((method.to_owned(), params.clone()));
        if method == "hello" {
            if let Some(err) = &self.hello_error {
                return Err(err.clone());
            }
            return Ok(Object::new());
        }
        if self.fail_calls {
            return Err("socket closed".to_owned());
        }
        let token = params.value("token").to_qstring();
        let mut out = Object::new();
        if token == self.known_token {
            out.insert("status", "started");
            out.insert("conversation", "AI/2026-11-21 Listonosz.md");
        } else if token == self.busy_token {
            out.insert("status", "busy");
            out.insert("retryAfterMs", 45_000.0);
        } else {
            out.insert("status", "unknown");
        }
        Ok(out)
    }
}

fn send_http(
    relay: &mut HookRelay<FakeHookApp>,
    conn: u64,
    peer: &str,
    raw: &[u8],
) -> (u16, String, Object) {
    relay.accept(conn, HostAddress::parse(peer), 40000);
    relay.receive(conn, raw);
    let mut written = Vec::new();
    for action in relay.take_actions() {
        if let HookTransportAction::Write { conn: c, bytes } = action
            && c == conn
        {
            written.extend_from_slice(&bytes);
        }
    }
    relay.disconnect(conn);
    let text = String::from_utf8_lossy(&written).into_owned();
    let status = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    let json = parse(body.as_bytes())
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    (status, text, json)
}

#[test]
fn hook_serve_args_validation_and_envelope() {
    let args = Object::new();
    // Missing hook token env -> no_grant.
    let err = validate_hook_serve_args(&args, "", "/data", "/run/user/1000").unwrap_err();
    assert_eq!(err.code, "no_grant");

    // Bad listen address -> bad_listen.
    let mut bad_listen = Object::new();
    bad_listen.insert("listen", "nie-adres");
    let err = validate_hook_serve_args(&bad_listen, "tok", "/data", "/run/user/1000").unwrap_err();
    assert_eq!(err.code, "bad_listen");

    // Bad port -> bad_port.
    let mut bad_port = Object::new();
    bad_port.insert("port", 70_000);
    let err = validate_hook_serve_args(&bad_port, "tok", "/data", "/run/user/1000").unwrap_err();
    assert_eq!(err.code, "bad_port");

    // Bad public URL -> bad_public_url.
    let mut bad_url = Object::new();
    bad_url.insert("publicUrl", "ftp://example.com");
    let err = validate_hook_serve_args(&bad_url, "tok", "/data", "/run/user/1000").unwrap_err();
    assert_eq!(err.code, "bad_public_url");

    // Valid defaults.
    let opts = validate_hook_serve_args(&args, "  secret  ", "/data", "/run/user/1000")
        .expect("valid defaults");
    assert_eq!(opts.token, "secret");
    assert_eq!(opts.port, DEFAULT_PORT);
    assert_eq!(opts.listen, HostAddress::parse("127.0.0.1"));
    assert!(opts.control_key.ends_with("-control"));

    let (env, log) = started_envelope("app.hooks.serve", &opts, 9876);
    assert!(env.value("ok").to_bool());
    assert_eq!(env.value("result").to_object().value("port").to_int(), 9876);
    assert_eq!(
        env.value("result").to_object().value("url").to_qstring(),
        "http://127.0.0.1:9876"
    );
    assert!(log.contains("webhooks at "));

    // Verify grant check.
    let mut app = FakeHookApp::default();
    assert!(verify_hook_grant(&mut app).is_ok());
    app.hello_error = Some("unauthorized".to_owned());
    let err = verify_hook_grant(&mut app).unwrap_err();
    assert_eq!(err.code, "app_not_reached");
}

#[test]
fn hook_relay_forwarding_validation_and_rate_limits() {
    let clock = FakeClock::new();
    let known = "a".repeat(43);
    let busy = "b".repeat(43);
    let app = FakeHookApp {
        known_token: known.clone(),
        busy_token: busy.clone(),
        ..FakeHookApp::default()
    };
    let mut relay = HookRelay::new(app, clock.clone());

    // Root GET health text.
    let (status, text, _) = send_http(
        &mut relay,
        1,
        "127.0.0.1",
        b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
    );
    assert_eq!(status, 200);
    assert!(text.contains("webhooks"));

    // JSON POST -> 202 with indented JSON forwarded.
    let json_body = r#"{"kto":"listonosz","pokój":"sień"}"#;
    let req = format!(
        "POST /hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{json_body}",
        json_body.len()
    );
    let (status, _, out) = send_http(&mut relay, 2, "127.0.0.1", req.as_bytes());
    assert_eq!(status, 202);
    assert_eq!(
        out.value("conversation").to_qstring(),
        "AI/2026-11-21 Listonosz.md"
    );
    let (method, params) = relay.app().calls.last().expect("call recorded");
    assert_eq!(method, "chatHook");
    assert_eq!(params.value("token").to_qstring(), known);
    assert_eq!(params.value("kind").to_qstring(), "json");
    assert!(params.value("text").to_qstring().contains("pokój"));

    // Mounted under prefix + form body.
    let form_body = "temat=Przesy%C5%82ka&od=DHL";
    let req = format!(
        "POST /brulion/hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{form_body}",
        form_body.len()
    );
    let (status, _, _) = send_http(&mut relay, 3, "127.0.0.1", req.as_bytes());
    assert_eq!(status, 202);
    let (_, params) = relay.app().calls.last().expect("call recorded");
    assert_eq!(params.value("kind").to_qstring(), "form");
    assert!(params.value("text").to_qstring().contains("Przesyłka"));

    // Empty body -> 202.
    let req =
        format!("POST /hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n");
    let (status, _, _) = send_http(&mut relay, 4, "127.0.0.1", req.as_bytes());
    assert_eq!(status, 202);

    // Unknown token -> 404; busy token -> 429 with Retry-After.
    let unknown = "x".repeat(43);
    let req = format!(
        "POST /hooks/{unknown} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
    );
    let (status, _, _) = send_http(&mut relay, 5, "127.0.0.1", req.as_bytes());
    assert_eq!(status, 404);

    let req = format!(
        "POST /hooks/{busy} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\nok"
    );
    let (status, raw_resp, _) = send_http(&mut relay, 6, "127.0.0.1", req.as_bytes());
    assert_eq!(status, 429);
    assert!(raw_resp.contains("Retry-After: 45\r\n"), "{raw_resp}");

    // GET on hook path -> 405 Method Not Allowed with Allow: POST.
    let req = format!("GET /hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    let (status, raw_resp, _) = send_http(&mut relay, 7, "127.0.0.1", req.as_bytes());
    assert_eq!(status, 405);
    assert!(raw_resp.contains("Allow: POST\r\n"), "{raw_resp}");

    // Non-UTF-8 bytes -> 400 not_utf8; non-UTF-8 charset -> 400 charset_not_utf8.
    let mut bad_utf8 = format!(
        "POST /hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain\r\nContent-Length: 6\r\n\r\n"
    )
    .into_bytes();
    bad_utf8.extend_from_slice(b"Za\xbf\xf3\xb3\xe6");
    let (status, _, err_json) = send_http(&mut relay, 8, "127.0.0.1", &bad_utf8);
    assert_eq!(status, 400);
    assert_eq!(err_json.value("error").to_qstring(), "not_utf8");

    let req = format!(
        "POST /hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain; charset=iso-8859-2\r\nContent-Length: 2\r\n\r\nok"
    );
    let (status, _, err_json) = send_http(&mut relay, 9, "127.0.0.1", req.as_bytes());
    assert_eq!(status, 400);
    assert_eq!(err_json.value("error").to_qstring(), "charset_not_utf8");

    // Per-peer rate limit (separate peer hits 429 after MAX_REQUESTS_PER_MINUTE).
    let peer = "10.0.0.99";
    let ping =
        format!("POST /hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n");
    for i in 0..MAX_REQUESTS_PER_MINUTE {
        let (st, _, _) = send_http(&mut relay, 100 + i as u64, peer, ping.as_bytes());
        assert_eq!(st, 202, "request {i}");
    }
    let (st, _, _) = send_http(&mut relay, 999, peer, ping.as_bytes());
    assert_eq!(st, 429);

    // After a minute, rate limit window resets.
    clock.advance(61_000);
    let (st, _, _) = send_http(&mut relay, 1000, peer, ping.as_bytes());
    assert_eq!(st, 202);
}

#[derive(Debug, Default, Clone)]
struct FakeSyncRunner {
    starts: Arc<AtomicU64>,
    cancels: Arc<AtomicU64>,
}

impl SyncRunner for FakeSyncRunner {
    fn start_sync(&mut self) {
        self.starts.fetch_add(1, Ordering::Relaxed);
    }
    fn cancel(&mut self) {
        self.cancels.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn host_sync_coalescing_debounce_timeout_and_status() {
    let clock = FakeClock::new();

    // Validation: missing server/user/password refused.
    let mut bad = HostSync::new(HostSyncOptions::default(), clock.clone());
    assert!(bad.start(Box::new(FakeSyncRunner::default())).is_err());

    let opts = HostSyncOptions {
        server: "https://cloud.example.com".to_owned(),
        user: "ala".to_owned(),
        folder: "Notatki".to_owned(),
        password: "app-password".to_owned(),
        device: "nixos".to_owned(),
        interval_seconds: 60,
        after_change_ms: 2_000,
        timeout_ms: 10_000,
    };
    let mut sync = HostSync::new(opts, clock.clone());
    assert!(sync.dav_url().contains("cloud.example.com"));
    assert!(!sync.is_enabled());

    // Start triggers first sync immediately.
    let runner = FakeSyncRunner::default();
    sync.start(Box::new(runner.clone())).expect("start");
    assert!(sync.is_enabled());
    assert!(sync.is_running());
    assert_eq!(runner.starts.load(Ordering::Relaxed), 1);

    // A second sync_now during an active run queues a follow-up run rather than overlapping.
    let done1 = Arc::new(AtomicU64::new(0));
    let done2 = Arc::new(AtomicU64::new(0));
    let d1 = done1.clone();
    sync.sync_now(Some(Box::new(move |ok| {
        d1.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
    })));
    let d2 = done2.clone();
    sync.sync_now(Some(Box::new(move |ok| {
        d2.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
    })));
    assert_eq!(done1.load(Ordering::Relaxed), 0);

    // First run finishes -> starts the follow-up run; callers wait for the follow-up.
    sync.on_finished(&SyncOutcomeReport {
        uploaded: 1,
        downloaded: 2,
        ..SyncOutcomeReport::default()
    });
    assert!(sync.is_running());
    assert_eq!(done1.load(Ordering::Relaxed), 0);

    // Follow-up finishes -> both callbacks invoked with ok=true, status reflects counts.
    sync.on_finished(&SyncOutcomeReport {
        uploaded: 3,
        downloaded: 1,
        ..SyncOutcomeReport::default()
    });
    assert!(!sync.is_running());
    assert_eq!(done1.load(Ordering::Relaxed), 1);
    assert_eq!(done2.load(Ordering::Relaxed), 1);

    let status = sync.status();
    assert!(status.value("enabled").to_bool());
    assert!(!status.value("running").to_bool());
    assert!(status.value("ok").to_bool());
    assert_eq!(status.value("uploaded").to_int(), 3);
    assert_eq!(status.value("downloaded").to_int(), 1);

    // Local change triggers debounced sync after 2s.
    sync.changed();
    assert!(!sync.is_running());
    clock.advance(2_000);
    sync.poll();
    assert!(sync.is_running());

    // If a run exceeds timeout_ms, poll cancels it.
    clock.advance(10_000);
    sync.poll();
    sync.on_finished(&SyncOutcomeReport {
        cancelled: true,
        failed: true,
        failure_message: "timed out".to_owned(),
        ..SyncOutcomeReport::default()
    });
    assert!(!sync.is_running());
    assert!(!sync.status().value("ok").to_bool());
    assert_eq!(runner.starts.load(Ordering::Relaxed), 3);
    assert_eq!(runner.cancels.load(Ordering::Relaxed), 1);
}

// ---------------------------------------------------------------------------------------------
// hooks: header checks, answers, limits and log masking
// ---------------------------------------------------------------------------------------------

/// A 43-character token as `brulion_webhook::new_token` makes them.
const TOKEN: &str = "Zg7_kq-PzXy0aBcDeFgHiJkLmNoPqRsTuVwXyZ01234";

/// An app whose `chatHook` answer the test sets.
#[derive(Debug)]
struct ScriptedApp {
    answer: Result<Object, String>,
    calls: Vec<Object>,
}

impl ScriptedApp {
    fn status(status: &str) -> Self {
        let mut out = Object::new();
        out.insert("status", status);
        out.insert("conversation", "AI/2026-12-16 Żółta skrzynka.md");
        Self {
            answer: Ok(out),
            calls: Vec::new(),
        }
    }
}

impl HookAppClient for ScriptedApp {
    fn call(&mut self, method: &str, params: &Object) -> Result<Object, String> {
        assert_eq!(method, "chatHook");
        self.calls.push(params.clone());
        self.answer.clone()
    }
}

fn head(method: &str, path: &str, peer: &str) -> Request {
    Request {
        method: method.to_owned(),
        target: path.to_owned(),
        path: path.to_owned(),
        peer: HostAddress::parse(peer),
        ..Request::default()
    }
}

fn post(path: &str, content_type: &str, body: &[u8]) -> Request {
    let mut r = head("POST", path, "127.0.0.1");
    if !content_type.is_empty() {
        r.headers.add("Content-Type", content_type);
    }
    r.body = body.to_vec();
    r
}

fn error_of(response: &Response) -> String {
    parse(&response.body)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
        .value("error")
        .to_qstring()
}

fn retry_after(response: &Response) -> String {
    String::from_utf8_lossy(response.headers.value_bytes("Retry-After")).into_owned()
}

#[test]
fn hook_headers_accept_only_post_to_a_well_formed_token() {
    let clock = FakeClock::new();
    let mut relay = HookRelay::new(ScriptedApp::status("started"), clock);

    // Health text on the root, for GET and HEAD only.
    for method in ["GET", "HEAD"] {
        let (max, early) = relay.check_headers(&head(method, "/", "127.0.0.1"));
        assert_eq!(max, 0);
        assert_eq!(early.expect("answered").status, 200, "{method}");
    }

    // Accepted: the token, under a prefix, with trailing slashes.
    for path in [
        format!("/hooks/{TOKEN}"),
        format!("/hooks/{TOKEN}/"),
        format!("/hooks/{TOKEN}//"),
        format!("/brulion/notatki/hooks/{TOKEN}"),
    ] {
        let (max, early) = relay.check_headers(&head("POST", &path, "127.0.0.1"));
        assert!(early.is_none(), "{path}");
        assert_eq!(max, MAX_BODY_BYTES as i64, "{path}");
    }

    // Malformed tokens and paths: 404 before anything is read.
    let short = &TOKEN[..42];
    let long = format!("{TOKEN}x");
    let dotted = format!("{}.", &TOKEN[..42]);
    let polish = format!("{}ż", &TOKEN[..41]);
    for path in [
        "/".to_owned(),
        "/hooks".to_owned(),
        "/hooks/".to_owned(),
        format!("/hooks/{short}"),
        format!("/hooks/{long}"),
        format!("/hooks/{dotted}"),
        format!("/hooks/{polish}"),
        format!("/HOOKS/{TOKEN}"),
        format!("/hooksy/{TOKEN}"),
        format!("/hooks/{TOKEN}/wiecej"),
        format!("/hooks/%5A{}", &TOKEN[1..]),
    ] {
        let (max, early) = relay.check_headers(&head("POST", &path, "127.0.0.1"));
        let early = early.unwrap_or_else(|| panic!("{path} was let through"));
        assert_eq!(max, 0);
        assert_eq!(early.status, 404, "{path}");
        assert_eq!(error_of(&early), "not_found", "{path}");
    }

    // Any other method on a hook: 405 with Allow: POST.
    for method in ["GET", "HEAD", "PUT", "DELETE", "OPTIONS", "post"] {
        let (_, early) = relay.check_headers(&head(method, &format!("/hooks/{TOKEN}"), "::1"));
        let early = early.expect("refused");
        assert_eq!(early.status, 405, "{method}");
        assert_eq!(early.headers.value_bytes("Allow"), b"POST");
        assert_eq!(error_of(&early), "method_not_allowed");
    }
    assert!(
        relay.app().calls.is_empty(),
        "a header check called the app"
    );
}

#[test]
fn hook_rate_limit_counts_posts_per_peer_and_resets_with_the_window() {
    let clock = FakeClock::new();
    let mut relay = HookRelay::new(ScriptedApp::status("started"), clock.clone());
    let path = format!("/hooks/{TOKEN}");
    let allowed = |relay: &mut HookRelay<ScriptedApp>, peer: &str| {
        relay.check_headers(&head("POST", &path, peer)).1.is_none()
    };

    // Refused methods do not use up a peer's budget.
    for _ in 0..(MAX_REQUESTS_PER_MINUTE * 2) {
        let (_, early) = relay.check_headers(&head("GET", &path, "10.1.1.1"));
        assert_eq!(early.expect("405").status, 405);
    }

    for i in 0..MAX_REQUESTS_PER_MINUTE {
        assert!(allowed(&mut relay, "10.1.1.1"), "request {i}");
    }
    let (max, early) = relay.check_headers(&head("POST", &path, "10.1.1.1"));
    let refused = early.expect("one too many");
    assert_eq!(max, 0);
    assert_eq!(refused.status, 429);
    assert_eq!(error_of(&refused), "too_many_requests");
    assert_eq!(retry_after(&refused), "60");

    // Other peers (IPv4 and IPv6) have budgets of their own.
    assert!(allowed(&mut relay, "10.1.1.2"));
    assert!(allowed(&mut relay, "fd7a:115c:a1e0::1"));

    // A refused request is not counted: the window still ends a minute after the first ones.
    clock.advance(59_999);
    assert!(!allowed(&mut relay, "10.1.1.1"), "the window ended early");
    clock.advance(1);
    for i in 0..MAX_REQUESTS_PER_MINUTE {
        assert!(
            allowed(&mut relay, "10.1.1.1"),
            "after the window, request {i}"
        );
    }
    assert!(!allowed(&mut relay, "10.1.1.1"));
}

#[test]
fn hook_answers_carry_exact_retry_after_seconds() {
    let clock = FakeClock::new();
    let path = format!("/hooks/{TOKEN}");
    let busy = |retry: Option<Value>| {
        let mut out = Object::new();
        out.insert("status", "busy");
        if let Some(v) = retry {
            out.insert("retryAfterMs", v);
        }
        ScriptedApp {
            answer: Ok(out),
            calls: Vec::new(),
        }
    };
    let cases: [(Option<Value>, &str); 9] = [
        (Some(Value::from(1.0)), "1"),
        (Some(Value::from(999.0)), "1"),
        (Some(Value::from(1000.0)), "1"),
        (Some(Value::from(1001.0)), "2"),
        (Some(Value::from(45_000.0)), "45"),
        (Some(Value::from(0.0)), "1"),
        (Some(Value::from(-30_000.0)), "1"),
        (Some(Value::from(f64::MAX)), "9223372036854775"),
        (None, "60"),
    ];
    for (retry, expected) in cases {
        let mut relay = HookRelay::new(busy(retry.clone()), clock.clone());
        let answer = relay.handle_request(&post(&path, "text/plain", b"ok"));
        assert_eq!(answer.status, 429, "{retry:?}");
        assert_eq!(error_of(&answer), "too_many_requests");
        assert_eq!(retry_after(&answer), expected, "{retry:?}");
    }

    // The app unavailable, or not reached: 503 with a minute's Retry-After.
    let mut relay = HookRelay::new(ScriptedApp::status("unavailable"), clock.clone());
    let answer = relay.handle_request(&post(&path, "", b""));
    assert_eq!(
        (answer.status, retry_after(&answer)),
        (503, "60".to_owned())
    );
    assert_eq!(error_of(&answer), "unavailable");

    let mut relay = HookRelay::new(
        ScriptedApp {
            answer: Err("gniazdo zamknięte".to_owned()),
            calls: Vec::new(),
        },
        clock.clone(),
    );
    let answer = relay.handle_request(&post(&path, "", b""));
    assert_eq!(
        (answer.status, retry_after(&answer)),
        (503, "60".to_owned())
    );

    // Anything else the app says (or nothing): 404, with no Retry-After.
    for status in ["unknown", "", "STARTED"] {
        let mut relay = HookRelay::new(ScriptedApp::status(status), clock.clone());
        let answer = relay.handle_request(&post(&path, "", b""));
        assert_eq!(answer.status, 404, "{status}");
        assert!(answer.headers.value_bytes("Retry-After").is_empty());
    }

    // Started: 202 naming the conversation, never cached.
    let mut relay = HookRelay::new(ScriptedApp::status("started"), clock);
    let answer = relay.handle_request(&post(&path, "", b""));
    assert_eq!(answer.status, 202);
    assert_eq!(answer.headers.value_bytes("Cache-Control"), b"no-store");
    assert_eq!(
        answer.headers.value_bytes("X-Content-Type-Options"),
        b"nosniff"
    );
    assert!(String::from_utf8_lossy(&answer.body).contains("Żółta skrzynka"));
}

#[test]
fn hook_bodies_in_polish_are_forwarded_as_text_json_or_form() {
    let clock = FakeClock::new();
    let mut relay = HookRelay::new(ScriptedApp::status("started"), clock);
    let path = format!("/hooks/{TOKEN}/");

    let text = "Paczka dla Łucji: zażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";
    let answer = relay.handle_request(&post(&path, "text/plain; charset=UTF-8", text.as_bytes()));
    assert_eq!(answer.status, 202);
    let sent = relay.app().calls.last().expect("forwarded").clone();
    assert_eq!(
        sent.value("token").to_qstring(),
        TOKEN,
        "trailing slash kept in the token"
    );
    assert_eq!(sent.value("kind").to_qstring(), "text");
    assert_eq!(sent.value("text").to_qstring(), text);
    assert_eq!(sent.value("bytes").to_int() as usize, text.len());
    assert!(!sent.value("cut").to_bool());

    // A byte order mark is dropped; a JSON object is recognised without its media type.
    let mut with_bom = vec![0xEF, 0xBB, 0xBF];
    with_bom.extend_from_slice(r#"{"miasto":"Łódź"}"#.as_bytes());
    assert_eq!(
        relay.handle_request(&post(&path, "", &with_bom)).status,
        202
    );
    let sent = relay.app().calls.last().expect("forwarded").clone();
    assert_eq!(sent.value("kind").to_qstring(), "json");
    assert!(sent.value("text").to_qstring().contains("Łódź"));
    assert!(!sent.value("text").to_qstring().starts_with('\u{feff}'));

    let form = "imi%C4%99=%C5%81ucja&miasto=Gda%C5%84sk";
    let answer = relay.handle_request(&post(
        &path,
        "application/x-www-form-urlencoded",
        form.as_bytes(),
    ));
    assert_eq!(answer.status, 202);
    let sent = relay.app().calls.last().expect("forwarded").clone();
    assert_eq!(sent.value("kind").to_qstring(), "form");
    assert!(sent.value("text").to_qstring().contains("Łucja"));
    assert!(sent.value("text").to_qstring().contains("Gdańsk"));

    // Whitespace only is an empty body.
    assert_eq!(
        relay.handle_request(&post(&path, "", b" \r\n\t ")).status,
        202
    );
    let sent = relay.app().calls.last().expect("forwarded").clone();
    assert_eq!(sent.value("kind").to_qstring(), "empty");

    // Refused before the app hears of them.
    let calls = relay.app().calls.len();
    let refused = [
        (
            post(&path, "text/plain; charset=windows-1250", b"ok"),
            400,
            "charset_not_utf8",
        ),
        (
            post(&path, "text/plain", b"Za\xbf\xf3\xb3\xe6"),
            400,
            "not_utf8",
        ),
        (
            post(&path, "text/plain", "ę\u{0}\u{0}\u{1}\u{2}".as_bytes()),
            400,
            "not_text",
        ),
        (
            post(&path, "text/plain", &vec![b'a'; MAX_BODY_BYTES + 1]),
            413,
            "too_large",
        ),
    ];
    for (request, status, code) in refused {
        let answer = relay.handle_request(&request);
        assert_eq!((answer.status, error_of(&answer).as_str()), (status, code));
    }
    assert_eq!(relay.app().calls.len(), calls);

    // The largest body is taken (its text cut to what a conversation holds).
    let largest = "ż".repeat(MAX_BODY_BYTES / 2);
    assert_eq!(largest.len(), MAX_BODY_BYTES);
    assert_eq!(
        relay
            .handle_request(&post(&path, "text/plain", largest.as_bytes()))
            .status,
        202
    );
    let sent = relay.app().calls.last().expect("forwarded").clone();
    assert_eq!(sent.value("bytes").to_int() as usize, MAX_BODY_BYTES);
    assert!(sent.value("cut").to_bool());
    let cut = sent.value("text").to_qstring();
    assert!(
        cut.len() < MAX_BODY_BYTES && cut.chars().all(|c| c == 'ż'),
        "cut mid-letter"
    );
}

/// What a raw HTTP exchange wrote, and what was logged meanwhile.
fn exchange(relay: &mut HookRelay<ScriptedApp>, conn: u64, raw: &[u8]) -> (u16, String) {
    relay.accept(conn, HostAddress::parse("192.168.7.40"), 51000);
    relay.receive(conn, raw);
    let mut written = Vec::new();
    for action in relay.take_actions() {
        if let HookTransportAction::Write { conn: c, bytes } = action
            && c == conn
        {
            written.extend_from_slice(&bytes);
        }
    }
    relay.disconnect(conn);
    relay.take_actions();
    let text = String::from_utf8_lossy(&written).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, text)
}

#[test]
fn hook_body_over_the_limit_is_refused_before_it_is_read() {
    let clock = FakeClock::new();
    let mut relay = HookRelay::new(ScriptedApp::status("started"), clock);

    // Only the headers arrive: the answer does not wait for a megabyte that never comes.
    let raw = format!(
        "POST /hooks/{TOKEN} HTTP/1.1\r\nHost: h\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\nzażółć",
        MAX_BODY_BYTES + 1
    );
    let (status, text) = exchange(&mut relay, 1, raw.as_bytes());
    assert_eq!(status, 413, "{text}");
    assert!(relay.app().calls.is_empty());

    // Exactly the limit goes through.
    let mut raw = format!(
        "POST /hooks/{TOKEN} HTTP/1.1\r\nHost: h\r\nContent-Type: text/plain\r\nContent-Length: {MAX_BODY_BYTES}\r\n\r\n"
    )
    .into_bytes();
    raw.extend(std::iter::repeat_n(b'x', MAX_BODY_BYTES));
    let (status, _) = exchange(&mut relay, 2, &raw);
    assert_eq!(status, 202);
    assert_eq!(relay.app().calls.len(), 1);

    // A chunked body growing past the limit is cut off as well.
    let mut raw =
        format!("POST /hooks/{TOKEN} HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n")
            .into_bytes();
    let piece = vec![b'y'; 64 * 1024];
    for _ in 0..=(MAX_BODY_BYTES / piece.len()) {
        raw.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
        raw.extend_from_slice(&piece);
        raw.extend_from_slice(b"\r\n");
    }
    raw.extend_from_slice(b"0\r\n\r\n");
    let (status, _) = exchange(&mut relay, 3, &raw);
    assert_eq!(status, 413);
    assert_eq!(relay.app().calls.len(), 1);

    // A chunked body in Polish under the limit is taken.
    let body = "Przesyłka dotarła do Wrocławia";
    let raw = format!(
        "POST /hooks/{TOKEN} HTTP/1.1\r\nHost: h\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
        body.len()
    );
    let (status, _) = exchange(&mut relay, 4, raw.as_bytes());
    assert_eq!(status, 202);
    assert_eq!(
        relay
            .app()
            .calls
            .last()
            .expect("forwarded")
            .value("text")
            .to_qstring(),
        body
    );
}

#[test]
fn hook_tokens_are_masked_in_every_log_line() {
    let clock = FakeClock::new();
    let lines: Rc<RefCell<Vec<String>>> = Rc::default();
    let mut relay = HookRelay::new(ScriptedApp::status("started"), clock);
    let sink = lines.clone();
    relay.set_log(Box::new(move |line: &str| {
        sink.borrow_mut().push(line.to_owned())
    }));

    let mut logged = Vec::new();
    let mut run = |relay: &mut HookRelay<ScriptedApp>, conn: u64, raw: Vec<u8>| {
        relay.accept(conn, HostAddress::parse("192.168.7.40"), 51000);
        relay.receive(conn, &raw);
        relay.disconnect(conn);
        for action in relay.take_actions() {
            if let HookTransportAction::Log(line) = action {
                logged.push(line);
            }
        }
    };
    let request = |method: &str, path: &str, body: &[u8]| {
        let mut raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: h\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    };

    // Started, under a prefix, with a trailing slash and a query.
    run(
        &mut relay,
        1,
        request("POST", &format!("/hooks/{TOKEN}"), "żółw".as_bytes()),
    );
    run(
        &mut relay,
        2,
        request("POST", &format!("/n/hooks/{TOKEN}/?a=1"), b"x"),
    );
    // Refused: method, charset, size, an unknown token, a busy app, the app not reached.
    run(
        &mut relay,
        3,
        request("GET", &format!("/hooks/{TOKEN}"), b""),
    );
    run(
        &mut relay,
        4,
        request("POST", &format!("/hooks/{TOKEN}"), b"Za\xbf"),
    );
    run(
        &mut relay,
        5,
        format!("POST /hooks/{TOKEN} HTTP/1.1\r\nHost: h\r\nContent-Length: 99999999\r\n\r\n")
            .into_bytes(),
    );
    *relay.app_mut() = ScriptedApp::status("unknown");
    run(
        &mut relay,
        6,
        request("POST", &format!("/hooks/{TOKEN}"), b"x"),
    );
    *relay.app_mut() = ScriptedApp::status("busy");
    run(
        &mut relay,
        7,
        request("POST", &format!("/hooks/{TOKEN}"), b"x"),
    );
    *relay.app_mut() = ScriptedApp {
        answer: Err(format!("nie ma wątku dla /hooks/{TOKEN}")),
        calls: Vec::new(),
    };
    run(
        &mut relay,
        8,
        request("POST", &format!("/hooks/{TOKEN}"), b"x"),
    );
    // A malformed request line carrying the token.
    run(
        &mut relay,
        9,
        format!("POST /hooks/{TOKEN} HTTP/9.9\r\n\r\n").into_bytes(),
    );

    let sunk = lines.borrow().clone();
    assert_eq!(sunk, logged, "the sink and the actions log the same lines");
    assert!(sunk.len() >= 8, "too little was logged: {sunk:#?}");
    let secret = &TOKEN[4..];
    for line in &sunk {
        assert!(
            !line.contains(secret),
            "a token leaked into the log: {line}"
        );
    }
    let masked = format!("/hooks/{}…", &TOKEN[..4]);
    assert!(
        sunk.iter().filter(|l| l.contains(&masked)).count() >= 7,
        "{sunk:#?}"
    );
    assert!(
        sunk.iter()
            .any(|l| l.contains("the app did not take it: nie ma wątku"))
    );

    // The startup line is masked too, a public address included.
    let mut args = Object::new();
    args.insert(
        "publicUrl",
        format!("https://przykład.pl/hooks/{TOKEN}").as_str(),
    );
    let options = validate_hook_serve_args(&args, "tok", "/d", "/r").expect("valid");
    let (_, line) = started_envelope("app.hooks.serve", &options, 8791);
    assert!(!line.contains(secret), "{line}");
}

// ---------------------------------------------------------------------------------------------
// hostsync: coalescing, debounce, cooldown, timeouts and recovery
// ---------------------------------------------------------------------------------------------

fn sync_options() -> HostSyncOptions {
    HostSyncOptions {
        server: "https://chmura.example.pl/apps/files/".to_owned(),
        user: "łucja".to_owned(),
        folder: "Notatki/Żółć gęślą".to_owned(),
        password: "hasło-aplikacji".to_owned(),
        device: "laptop-żanety".to_owned(),
        interval_seconds: 300,
        after_change_ms: 2_000,
        timeout_ms: 60_000,
    }
}

fn starts(r: &FakeSyncRunner) -> u64 {
    r.starts.load(Ordering::Relaxed)
}

fn cancels(r: &FakeSyncRunner) -> u64 {
    r.cancels.load(Ordering::Relaxed)
}

fn ok_run() -> SyncOutcomeReport {
    SyncOutcomeReport::default()
}

/// A started `HostSync` whose first run already finished.
fn idle_sync(clock: &Arc<FakeClock>, opts: HostSyncOptions) -> (HostSync, FakeSyncRunner) {
    let runner = FakeSyncRunner::default();
    let mut sync = HostSync::new(opts, clock.clone());
    sync.start(Box::new(runner.clone())).expect("start");
    sync.on_finished(&ok_run());
    assert_eq!(starts(&runner), 1);
    (sync, runner)
}

#[test]
fn host_sync_options_polish_paths_and_validation() {
    let clock = FakeClock::new();
    let sync = HostSync::new(sync_options(), clock.clone());
    assert_eq!(
        sync.dav_url(),
        "https://chmura.example.pl/remote.php/dav/files/%C5%82ucja/Notatki/%C5%BB%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85"
    );
    assert_eq!(sync.device_name(), "laptop-żanety");
    let unnamed = HostSync::new(
        HostSyncOptions {
            device: String::new(),
            ..sync_options()
        },
        clock.clone(),
    );
    assert_eq!(unnamed.device_name(), "brulion-cli");

    for bad in [
        HostSyncOptions {
            server: "   ".to_owned(),
            ..sync_options()
        },
        HostSyncOptions {
            user: " \t".to_owned(),
            ..sync_options()
        },
        HostSyncOptions {
            password: String::new(),
            ..sync_options()
        },
    ] {
        let runner = FakeSyncRunner::default();
        let mut sync = HostSync::new(bad, clock.clone());
        assert!(sync.start(Box::new(runner.clone())).is_err());
        assert!(!sync.is_enabled());
        assert_eq!(starts(&runner), 0);
    }

    // Not started: changes are ignored, a sync request fails at once, nothing is due.
    let mut off = HostSync::new(sync_options(), clock.clone());
    off.changed();
    off.poll();
    assert_eq!(off.next_wakeup(), None);
    let heard = Rc::new(RefCell::new(None));
    let h = heard.clone();
    off.sync_now(Some(Box::new(move |ok| *h.borrow_mut() = Some(ok))));
    assert_eq!(*heard.borrow(), Some(false));
    let status = off.status();
    assert!(!status.value("enabled").to_bool());
    assert!(!status.contains_key("last"));
}

#[test]
fn host_sync_coalesces_a_burst_of_changes_into_one_debounced_run() {
    let clock = FakeClock::new();
    let (mut sync, runner) = idle_sync(&clock, sync_options());

    // Fifty changes over 1.9 s: the debounce counts from the first.
    let first_change = clock.monotonic_ms();
    for _ in 0..50 {
        sync.changed();
        clock.advance(38);
        sync.poll();
    }
    assert_eq!(starts(&runner), 1, "a run started inside the debounce");
    assert_eq!(sync.next_wakeup(), Some(first_change + 2_000));
    clock.advance(first_change + 1_999 - clock.monotonic_ms());
    sync.poll();
    assert_eq!(starts(&runner), 1, "a run started a millisecond early");
    clock.advance(1);
    sync.poll();
    assert_eq!(starts(&runner), 2);
    assert!(sync.is_running());

    // Changes during the run coalesce into one follow-up after it, never an overlapping run.
    for _ in 0..20 {
        sync.changed();
        clock.advance(500);
        sync.poll();
    }
    assert_eq!(starts(&runner), 2);
    sync.on_finished(&ok_run());
    assert_eq!(starts(&runner), 3, "the follow-up run");
    sync.on_finished(&ok_run());
    assert!(!sync.is_running());
    clock.advance(10_000);
    sync.poll();
    assert_eq!(starts(&runner), 3, "a change was synced twice");

    // A negative debounce syncs at the next poll.
    let (mut sync, runner) = idle_sync(
        &clock,
        HostSyncOptions {
            after_change_ms: -5,
            ..sync_options()
        },
    );
    sync.changed();
    sync.poll();
    assert_eq!(starts(&runner), 2);
}

#[test]
fn host_sync_periodic_runs_keep_their_cadence_with_a_30_second_floor() {
    let clock = FakeClock::new();
    let t0 = clock.monotonic_ms();
    let (mut sync, runner) = idle_sync(
        &clock,
        HostSyncOptions {
            interval_seconds: 5,
            timeout_ms: 600_000,
            ..sync_options()
        },
    );
    assert_eq!(sync.next_wakeup(), Some(t0 + 30_000), "the floor is 30 s");
    clock.advance(29_999);
    sync.poll();
    assert_eq!(starts(&runner), 1);
    clock.advance(1);
    sync.poll();
    assert_eq!(starts(&runner), 2);

    // The cadence holds while a run goes on (its timeout is further off); ticks during a run
    // queue one follow-up only.
    assert_eq!(sync.next_wakeup(), Some(t0 + 30_000 + 30_000));
    clock.advance(30_000);
    sync.poll();
    clock.advance(30_000);
    sync.poll();
    assert_eq!(starts(&runner), 2);
    sync.on_finished(&ok_run());
    assert_eq!(starts(&runner), 3);
    sync.on_finished(&ok_run());
    assert_eq!(starts(&runner), 3);
}

#[test]
fn host_sync_cancels_a_run_past_its_timeout_once_and_recovers() {
    let clock = FakeClock::new();
    let lines: Rc<RefCell<Vec<String>>> = Rc::default();
    let runner = FakeSyncRunner::default();
    let mut sync = HostSync::new(sync_options(), clock.clone());
    let sink = lines.clone();
    sync.set_log(Box::new(move |l: &str| {
        sink.borrow_mut().push(l.to_owned())
    }));
    sync.start(Box::new(runner.clone())).expect("start");

    let first_result = Rc::new(RefCell::new(Vec::new()));
    let r = first_result.clone();
    sync.sync_now(Some(Box::new(move |ok| r.borrow_mut().push(ok))));

    clock.advance(59_999);
    sync.poll();
    assert_eq!(cancels(&runner), 0, "cancelled early");
    clock.advance(1);
    sync.poll();
    assert_eq!(cancels(&runner), 1);
    assert!(
        sync.is_running(),
        "still running until the engine says it stopped"
    );
    clock.advance(120_000);
    sync.poll();
    assert_eq!(cancels(&runner), 1, "cancelled twice");

    sync.on_finished(&SyncOutcomeReport {
        cancelled: true,
        duration_ms: 60_000,
        ..SyncOutcomeReport::default()
    });
    // The waiter asked during the first run and waits for the follow-up run.
    assert_eq!(*first_result.borrow(), Vec::<bool>::new());
    assert_eq!(starts(&runner), 2);
    sync.on_finished(&SyncOutcomeReport {
        failed: true,
        failure_code: "network".to_owned(),
        failure_message: "Brak połączenia z serwerem „chmura”".to_owned(),
        needs_confirmation: true,
        uploaded: 1,
        downloaded: 2,
        merged: 3,
        conflicts: 1,
        duration_ms: 1234,
        ..SyncOutcomeReport::default()
    });
    assert_eq!(*first_result.borrow(), vec![false]);
    let status = sync.status();
    assert!(!status.value("ok").to_bool());
    assert_eq!(status.value("error").to_qstring(), "network");
    assert_eq!(status.value("uploaded").to_int(), 1);
    assert_eq!(
        status.value("downloaded").to_int(),
        5,
        "merged counts as downloaded"
    );
    assert_eq!(status.value("last").to_qstring(), "2026-11-21T09:00:00");

    // Recovery: the next run succeeds and clears the error.
    sync.sync_now(None);
    sync.on_finished(&SyncOutcomeReport {
        uploaded: 4,
        ..SyncOutcomeReport::default()
    });
    let status = sync.status();
    assert!(status.value("ok").to_bool());
    assert!(!status.contains_key("error"));
    assert_eq!(status.value("uploaded").to_int(), 4);
    assert_eq!(status.value("downloaded").to_int(), 0);

    let log = lines.borrow().clone();
    assert_eq!(log[0], "sync: cancelled after 60 s");
    assert_eq!(log[1], "sync: 0 up, 0 down, 0 conflicts in 60000 ms");
    assert_eq!(
        log[2],
        "sync: 1 up, 5 down, 1 conflicts in 1234 ms, failed: network (Brak połączenia z serwerem „chmura”), deletions held back (more than the guard allows: confirm them in the app)"
    );
    assert_eq!(log.len(), 4);

    // Dropping it while a run goes on cancels that run; dropping it idle does not.
    sync.sync_now(None);
    drop(sync);
    assert_eq!(cancels(&runner), 2);
    let (idle, idle_runner) = idle_sync(&clock, sync_options());
    drop(idle);
    assert_eq!(cancels(&idle_runner), 0);
}
