//! Webhook HTTP server (`brulion-cli app hooks serve`, `src/cli/hooks.cpp`).
//!
//! Accepts `POST <address>/…/hooks/<token>` requests over the hardened [`crate::http::Server`]
//! state machine, checks body UTF-8/size/charset/binary rules via `brulion-webhook`, enforces
//! per-peer rate limits, and forwards the call to the running desktop app's remote-control socket
//! via the narrow [`HookAppClient`] trait. Every log line masks tokens after `/hooks/`.

use std::fmt;

use brulion_cli::types::{CliError, EXIT_UNAVAILABLE, EXIT_USAGE};
use brulion_ipc::{control_key_for, instance::key_for};
use brulion_qt::{HostAddress, Protocol};
use brulion_qtjson::{Object, Value};
use brulion_qurl::{ParsingMode, Url};
use brulion_tr::tr;
use brulion_webhook::{
    BodyError, MAX_BODY_BYTES, Window, kind_name, mask_paths, read_body, token_of_path,
};

use crate::host::{ClockHandle, LogSink};
use crate::http::{ConnId, Request, Response, Server, ServerAction, ServerLimits};

/// Environment variable carrying the app's hook grant (`GrantScope::Hook`).
pub const HOOK_TOKEN_VARIABLE: &str = "BRULION_APP_HOOK_TOKEN";

/// Default listening port for `app hooks serve`.
pub const DEFAULT_PORT: u16 = 8791;

/// Maximum webhook requests one peer address may send per minute.
pub const MAX_REQUESTS_PER_MINUTE: usize = 60;

/// Narrow R7 seam for calling the running Brulion desktop app over its remote-control socket
/// (in production: `brulion_ipc::transport::ControlClient` with identity `(token, "webhooks")`;
/// in tests: an in-memory double).
pub trait HookAppClient {
    fn call(&mut self, method: &str, params: &Object) -> Result<Object, String>;
}

/// Validated startup options for `brulion-cli app hooks serve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookServeOptions {
    pub token: String,
    pub listen: HostAddress,
    pub port: u16,
    pub public_url: String,
    pub stop_on_eof: bool,
    pub control_key: String,
}

/// Validates CLI arguments and environment for `app hooks serve` (mirrors `serveAppHooks` in
/// `src/cli/hooks.cpp`).
pub fn validate_hook_serve_args(
    args: &Object,
    token_env: &str,
    app_data_dir: &str,
    runtime_dir: &str,
) -> Result<HookServeOptions, CliError> {
    let token = token_env.trim().to_owned();
    if token.is_empty() {
        return Err(CliError::new(
            EXIT_UNAVAILABLE,
            "no_grant",
            tr!(
                "brulion::cli",
                "The app starts this server itself, with a grant of its own: Settings → AI → Scheduled conversations → Webhooks"
            ),
        ));
    }

    let listen_raw = args.value("listen").as_str().unwrap_or("127.0.0.1").trim();
    let listen_text = if listen_raw == "localhost" {
        "127.0.0.1"
    } else {
        listen_raw
    };
    let listen = HostAddress::parse(listen_text);
    if listen.is_null() {
        return Err(CliError::new(
            EXIT_USAGE,
            "bad_listen",
            tr!("brulion::cli", "--listen is an IP address of this computer"),
        ));
    }

    let port_val = args.value("port");
    let port_i64 = if port_val.is_undefined() {
        i64::from(DEFAULT_PORT)
    } else if port_val.is_double() {
        i64::from(port_val.to_int())
    } else {
        port_val.to_qstring().trim().parse::<i64>().unwrap_or(0)
    };
    let Ok(port) = u16::try_from(port_i64) else {
        return Err(CliError::new(
            EXIT_USAGE,
            "bad_port",
            tr!("brulion::cli", "--port is 0 … 65535"),
        ));
    };

    let public_url = args.value("publicUrl").to_qstring().trim().to_owned();
    if !public_url.is_empty() {
        let url = Url::parse(&public_url, ParsingMode::Strict);
        if !url.is_valid()
            || (url.scheme() != "https" && url.scheme() != "http")
            || url.host().is_empty()
        {
            return Err(CliError::new(
                EXIT_USAGE,
                "bad_public_url",
                tr!("brulion::cli", "--public-url is an http or https address"),
            ));
        }
    }

    let stop_on_eof = args.value("stopOnEof").to_bool();
    let control_key = control_key_for(&key_for(app_data_dir, runtime_dir));

    Ok(HookServeOptions {
        token,
        listen,
        port,
        public_url,
        stop_on_eof,
        control_key,
    })
}

/// Checks that the running app accepts the hook grant via `hello` before binding the HTTP socket.
pub fn verify_hook_grant(app: &mut dyn HookAppClient) -> Result<(), CliError> {
    if let Err(why) = app.call("hello", &Object::new()) {
        return Err(CliError::new(
            EXIT_UNAVAILABLE,
            "app_not_reached",
            tr!(
                "brulion::cli",
                "The running app did not take the grant: %1",
                &why
            ),
        ));
    }
    Ok(())
}

/// Builds the startup JSON envelope printed on stdout and the masked startup log line.
pub fn started_envelope(
    command_id: &str,
    options: &HookServeOptions,
    bound_port: u16,
) -> (Object, String) {
    let address_str = options.listen.to_string();
    let host = if options.listen.protocol() == Protocol::IPv6 {
        format!("[{address_str}]")
    } else {
        address_str.clone()
    };
    let local = format!("http://{host}:{bound_port}");
    let mut url = if options.public_url.is_empty() {
        local.clone()
    } else {
        options.public_url.clone()
    };
    while url.ends_with('/') {
        url.pop();
    }

    let mut result = Object::new();
    result.insert("url", url.as_str());
    result.insert("local", local.as_str());
    result.insert("address", address_str.as_str());
    result.insert("port", i64::from(bound_port));

    let mut envelope = Object::new();
    envelope.insert("ok", true);
    envelope.insert("command", command_id);
    envelope.insert("result", result);
    envelope.insert("warnings", Value::Array(Vec::new()));

    let log_line =
        format!("webhooks at {url}/hooks/… (listening on {address_str} port {bound_port})");
    (envelope, mask_paths(&log_line))
}

/// Transport actions produced by [`HookRelay`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookTransportAction {
    Write { conn: ConnId, bytes: Vec<u8> },
    Disconnect { conn: ConnId },
    Abort { conn: ConnId },
    Log(String),
}

fn answer(status: u16, body: &Object) -> Response {
    let mut r = Response::json(status, body);
    r.headers.set("Cache-Control", "no-store");
    r.headers.set("X-Content-Type-Options", "nosniff");
    r
}

fn refusal(status: u16, code: &str) -> Response {
    let mut obj = Object::new();
    obj.insert("error", code);
    answer(status, &obj)
}

fn retry_later(status: u16, code: &str, ms: i64) -> Response {
    let mut r = refusal(status, code);
    let secs = ((ms.saturating_add(999)) / 1000).max(1);
    r.headers.set("Retry-After", secs.to_string().into_bytes());
    r
}

/// Pure R7 webhook HTTP relay: wraps [`Server`], per-peer rate limiting, body validation, and
/// forwarding to [`HookAppClient`].
pub struct HookRelay<A: HookAppClient> {
    http: Server,
    per_peer: Window,
    clock: ClockHandle,
    app: A,
    log: Option<LogSink>,
    actions: Vec<HookTransportAction>,
}

impl<A: HookAppClient + fmt::Debug> fmt::Debug for HookRelay<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HookRelay")
            .field("http", &self.http)
            .field("per_peer", &self.per_peer)
            .field("app", &self.app)
            .field("actions", &self.actions.len())
            .finish()
    }
}

impl<A: HookAppClient> HookRelay<A> {
    pub fn new(app: A, clock: ClockHandle) -> Self {
        let limits = ServerLimits {
            max_connections: 32,
            max_connections_per_peer: 8,
            body_timeout_ms: 30_000,
            ..ServerLimits::default()
        };
        Self {
            http: Server::new(limits),
            per_peer: Window::new(MAX_REQUESTS_PER_MINUTE, 60_000),
            clock,
            app,
            log: None,
            actions: Vec::new(),
        }
    }

    pub fn set_log(&mut self, sink: LogSink) {
        self.log = Some(sink);
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    pub fn http(&self) -> &Server {
        &self.http
    }

    /// Evaluates request headers before reading the body, returning `(max_body, early_response)`.
    pub fn check_headers(&mut self, head: &Request) -> (i64, Option<Response>) {
        let token = token_of_path(head.path.as_bytes());
        if token.is_empty() {
            if (head.path == "/" || head.path.is_empty())
                && (head.method == "GET" || head.method == "HEAD")
            {
                return (
                    0,
                    Some(Response::text(
                        200,
                        "Brulion: webhooks of scheduled conversations (POST <address>/hooks/<token>)\n",
                    )),
                );
            }
            return (0, Some(refusal(404, "not_found")));
        }
        if head.method != "POST" {
            let mut r = refusal(405, "method_not_allowed");
            r.headers.set("Allow", "POST");
            return (0, Some(r));
        }
        let now_ms = i64::try_from(self.clock.monotonic_ms()).unwrap_or(i64::MAX);
        if !self.per_peer.allow(&head.peer.to_string(), now_ms) {
            return (0, Some(retry_later(429, "too_many_requests", 60_000)));
        }
        (MAX_BODY_BYTES as i64, None)
    }

    /// Processes a complete webhook HTTP request and produces its response.
    pub fn handle_request(&mut self, request: &Request) -> Response {
        let body = match read_body(&request.body, request.headers.value_bytes("Content-Type")) {
            Ok(b) => b,
            Err(problem) => {
                let code = match problem {
                    BodyError::TooLarge => "too_large",
                    BodyError::Charset => "charset_not_utf8",
                    BodyError::Binary => "not_text",
                    BodyError::NotUtf8 => "not_utf8",
                };
                let status = if problem == BodyError::TooLarge {
                    413
                } else {
                    400
                };
                return refusal(status, code);
            }
        };

        let mut params = Object::new();
        params.insert("token", token_of_path(request.path.as_bytes()));
        params.insert("text", body.text);
        params.insert("kind", kind_name(body.kind));
        params.insert("bytes", body.bytes as f64);
        params.insert("cut", body.cut);

        let result = match self.app.call("chatHook", &params) {
            Ok(r) => r,
            Err(why) => {
                self.emit_log(&format!("the app did not take it: {why}"));
                return retry_later(503, "unavailable", 60_000);
            }
        };

        match result.value("status").as_str().unwrap_or("") {
            "started" => {
                let mut obj = Object::new();
                obj.insert("conversation", result.value("conversation").to_qstring());
                answer(202, &obj)
            }
            "busy" => {
                let retry_ms = result.value("retryAfterMs").to_double_or(60_000.0) as i64;
                retry_later(429, "too_many_requests", retry_ms)
            }
            "unavailable" => retry_later(503, "unavailable", 60_000),
            _ => refusal(404, "not_found"),
        }
    }

    /// Accepts a transport connection.
    pub fn accept(&mut self, conn: ConnId, peer: HostAddress, peer_port: u16) {
        let now = self.clock.monotonic_ms();
        self.http.accept(conn, peer, peer_port, now);
        self.pump();
    }

    /// Feeds raw HTTP bytes from `conn`.
    pub fn receive(&mut self, conn: ConnId, data: &[u8]) {
        let now = self.clock.monotonic_ms();
        self.http.receive(conn, data, now);
        self.pump();
    }

    /// Reports that `conn` closed.
    pub fn disconnect(&mut self, conn: ConnId) {
        self.http.disconnect(conn);
        self.pump();
    }

    /// Drives connection/body/linger timers.
    pub fn poll(&mut self) {
        let now = self.clock.monotonic_ms();
        self.http.poll(now);
        self.pump();
    }

    /// Earliest monotonic timestamp at which [`HookRelay::poll`] has work to do.
    pub fn next_wakeup(&self) -> Option<u64> {
        self.http.next_wakeup()
    }

    /// Drains transport actions for the host.
    pub fn take_actions(&mut self) -> Vec<HookTransportAction> {
        std::mem::take(&mut self.actions)
    }

    fn emit_log(&mut self, line: &str) {
        let masked = mask_paths(line);
        if let Some(sink) = &mut self.log {
            sink(&masked);
        }
        self.actions.push(HookTransportAction::Log(masked));
    }

    fn pump(&mut self) {
        loop {
            let pending = self.http.take_actions();
            if pending.is_empty() {
                break;
            }
            let now = self.clock.monotonic_ms();
            for action in pending {
                match action {
                    ServerAction::Write { conn, bytes } => {
                        self.actions
                            .push(HookTransportAction::Write { conn, bytes });
                    }
                    ServerAction::Disconnect { conn } => {
                        self.actions.push(HookTransportAction::Disconnect { conn });
                    }
                    ServerAction::Abort { conn } => {
                        self.actions.push(HookTransportAction::Abort { conn });
                    }
                    ServerAction::Log(line) => {
                        self.emit_log(&line);
                    }
                    ServerAction::CheckHeaders { conn, request } => {
                        let (max_body, early) = self.check_headers(&request);
                        self.http.headers_decision(conn, max_body, early, now);
                    }
                    ServerAction::Request { reply, request } => {
                        let resp = self.handle_request(&request);
                        self.http.respond(reply, resp, now);
                    }
                }
            }
        }
    }
}
