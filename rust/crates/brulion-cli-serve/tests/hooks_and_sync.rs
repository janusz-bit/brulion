//! Tests for `hooks` (`brulion-cli app hooks serve`, ported from
//! `tests/cli/tst_cli_process.cpp::appHooks`) and `hostsync` (`HostSync`).

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use brulion_host::Clock;
use brulion_qt::HostAddress;
use brulion_qtjson::{Object, parse};
use jiff::civil::DateTime;

use brulion_cli_serve::hooks::{
    DEFAULT_PORT, HookAppClient, HookRelay, HookTransportAction, MAX_REQUESTS_PER_MINUTE,
    started_envelope, validate_hook_serve_args, verify_hook_grant,
};
use brulion_cli_serve::hostsync::{HostSync, HostSyncOptions, SyncOutcomeReport, SyncRunner};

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
