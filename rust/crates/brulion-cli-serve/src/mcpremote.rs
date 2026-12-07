//! Remote MCP server over Streamable HTTP + OAuth 2.1 (`src/cli/mcpremote.{h,cpp}`).
//!
//! Serves `<public URL>/mcp` for Claude, ChatGPT, and other MCP HTTP clients, supporting both
//! the handshake protocol (up to `2025-11-25` with `Mcp-Session-Id`) and the per-request protocol
//! (`2026-07-28` with `MCP-Protocol-Version`, `Mcp-Method`, and `Mcp-Name` header validation),
//! CORS allowlisting, Host header anti-DNS-rebinding checks, JSON & SSE responses, and companion
//! `mcp password` / `mcp clients` / `mcp revoke` state operations.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use brulion_cli::context::Context;
use brulion_cli::mcp::{
    MCP_HEADER_MISMATCH, MCP_INVALID_REQUEST, MCP_PARSE_ERROR, McpDispatcher, McpPolicy, Outcome,
    PROTOCOL_VERSION_KEY, error_response, find_tool, is_modern,
};
use brulion_cli::registry::tool_name;
use brulion_cli::types::{CliError, CommandResult, EXIT_NOT_FOUND, EXIT_UNAVAILABLE, EXIT_USAGE};
use brulion_qt::{HostAddress, Protocol, base64, clean_path, dir_file_path, from_utf8, left};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::{ParsingMode, Url};
use brulion_tr::tr;
use brulion_util::strings::utf16_len;

use crate::authserver::{
    AuthOutcome, AuthServer, MetadataFetchResult, MetadataFetcher, ServerConfig,
};
use crate::host::{ClockHandle, FsHandle, LogSink, SystemClock, std_fs};
use crate::http::{
    self, ConnId, Headers, Reply, Request, Response, Server, ServerAction, ServerLimits, origin_of,
};
use crate::oauth::{
    MIN_PASSWORD_LENGTH, PASSWORD_ITERATIONS, State, Store, hash_password, is_password_hash,
    random_token, time_text,
};

/// Default state file name inside the notebook's device state folder.
pub const AUTH_FILE_NAME: &str = "mcp-remote.json";

/// Host seam for dispatching MCP JSON-RPC requests (`McpDispatcher` in production, or fakes in
/// unit tests).
pub trait McpBackend {
    fn handle(&mut self, request: &Object, policy: &McpPolicy) -> Outcome;

    /// Returns `(writes, tool_display_name)` when `name` is an offered tool under `policy`.
    fn tool_info(&self, name: &str, policy: &McpPolicy) -> Option<(bool, String)> {
        find_tool(name, policy).map(|c| (c.def.writes, tool_name(c)))
    }

    fn notebook_name(&self) -> String;
    fn program_name(&self) -> String {
        "brulion-cli".to_owned()
    }
}

/// Production [`McpBackend`] backed by [`brulion_cli::context::Context`] and
/// [`brulion_cli::mcp::McpDispatcher`].
#[derive(Debug)]
pub struct DispatcherBackend {
    ctx: Context,
}

impl DispatcherBackend {
    pub fn new(ctx: Context) -> Self {
        Self { ctx }
    }

    pub fn context(&self) -> &Context {
        &self.ctx
    }

    pub fn context_mut(&mut self) -> &mut Context {
        &mut self.ctx
    }
}

impl McpBackend for DispatcherBackend {
    fn handle(&mut self, request: &Object, policy: &McpPolicy) -> Outcome {
        let mut dispatcher = McpDispatcher::new(&mut self.ctx);
        dispatcher.handle(request, policy)
    }

    fn notebook_name(&self) -> String {
        let root = self.ctx.vault_root().trim_end_matches('/');
        root.rsplit('/').next().unwrap_or(root).to_owned()
    }

    fn program_name(&self) -> String {
        self.ctx.program.clone()
    }
}

/// Optional host seam for loading and hot-reloading TLS PEM certificates/keys.
pub trait TlsLoader {
    fn load_pem(&mut self, cert_path: &str, key_path: &str) -> Result<(), String>;
}

/// Configuration options for [`RemoteMcpServer`].
#[derive(Debug, Clone)]
pub struct RemoteOptions {
    pub address: HostAddress,
    pub port: u16,
    /// `""` defaults to `http(s)://<address>:<port>`.
    pub public_url: String,
    pub auth_file: String,
    /// Password hash from `--password-file` (when empty, read from the state file).
    pub password_hash: String,
    pub read_only: bool,
    pub allow_destructive: bool,
    pub tls_certificate: String,
    pub tls_key: String,
    pub allowed_origins: Vec<String>,
    pub allowed_hosts: Vec<String>,
    pub max_body_bytes: i64,
    pub max_sessions: usize,
    pub max_sessions_per_grant: usize,
    pub session_idle_seconds: i64,
    pub maintenance_interval_ms: u64,
    pub limits: ServerLimits,
    pub auth: ServerConfig,
}

impl Default for RemoteOptions {
    fn default() -> Self {
        Self {
            address: HostAddress::parse("127.0.0.1"),
            port: 8780,
            public_url: String::new(),
            auth_file: String::new(),
            password_hash: String::new(),
            read_only: false,
            allow_destructive: false,
            tls_certificate: String::new(),
            tls_key: String::new(),
            allowed_origins: Vec::new(),
            allowed_hosts: Vec::new(),
            max_body_bytes: 16 * 1024 * 1024,
            max_sessions: 256,
            max_sessions_per_grant: 32,
            session_idle_seconds: 3600,
            maintenance_interval_ms: 30_000,
            limits: ServerLimits::default(),
            auth: ServerConfig::default(),
        }
    }
}

/// Result of handling one HTTP request on [`RemoteMcpServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteOutcome {
    Respond(Response),
    FetchMetadata {
        pending_id: String,
        url: Box<Url>,
        lang: String,
        cors: Headers,
    },
}

/// Action surfaced when driving [`RemoteMcpServer`] as an end-to-end byte-level HTTP state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteTransportAction {
    Write {
        conn: ConnId,
        bytes: Vec<u8>,
    },
    Disconnect {
        conn: ConnId,
    },
    Abort {
        conn: ConnId,
    },
    FetchMetadata {
        reply: Reply,
        pending_id: String,
        url: Box<Url>,
        lang: String,
        cors: Headers,
    },
    Log(String),
}

#[derive(Debug, Clone)]
struct Session {
    grant_id: String,
    version: String,
    last_used_ms: i64,
}

fn normalized_host(host: &str, https: bool) -> String {
    let mut h = host.trim().to_ascii_lowercase();
    let default_port = if https { ":443" } else { ":80" };
    if h.ends_with(default_port) {
        h.truncate(h.len() - default_port.len());
    }
    h
}

fn url_authority(url: &Url) -> String {
    let host = url.host();
    let bracketed = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    let port = url.port();
    if port >= 0 {
        format!("{bracketed}:{port}")
    } else {
        bracketed
    }
}

fn json_rpc_error(status: u16, id: &Value, code: i32, message: &str, data: &Value) -> Response {
    Response::json(status, &error_response(id, code, message, data))
}

/// Decodes `Mcp-Name` / `Mcp-Param` header values: `"=?base64?…?="` decoded as UTF-8, else raw
/// text. Returns `None` on malformed base64.
pub fn decode_mcp_header_value(raw: &[u8]) -> Option<String> {
    if raw.starts_with(b"=?base64?") && raw.ends_with(b"?=") && raw.len() >= 11 {
        let inner = &raw[9..raw.len() - 2];
        let decoded = base64::decode_strict(inner)?;
        return Some(from_utf8(&decoded));
    }
    Some(brulion_qt::from_latin1(raw))
}

fn is_any_address(addr: &HostAddress) -> bool {
    match addr.protocol() {
        Protocol::IPv4 => addr.to_ipv4_address() == Some(0),
        Protocol::IPv6 => addr.to_ipv6_address() == [0; 16],
        Protocol::Unknown => false,
    }
}

fn apply_headers(response: &mut Response, extra: &Headers) {
    for f in extra.fields() {
        if !response.headers.has(&f.name) {
            response.headers.add(f.name.clone(), f.value.clone());
        }
    }
}

/// Remote MCP Streamable HTTP + OAuth 2.1 server (`brulion-cli mcp serve`).
pub struct RemoteMcpServer {
    backend: Box<dyn McpBackend>,
    options: RemoteOptions,
    fs: FsHandle,
    clock: ClockHandle,
    tls_loader: Option<Box<dyn TlsLoader>>,
    http: Server,
    auth: Option<AuthServer>,
    bound_port: u16,
    issuer: String,
    base_path: String,
    endpoint: String,
    hosts: Vec<String>,
    origins: Vec<String>,
    sessions: HashMap<String, Session>,
    cert_modified: Option<i64>,
    key_modified: Option<i64>,
    log: Rc<RefCell<Option<LogSink>>>,
    transport_actions: Vec<RemoteTransportAction>,
}

impl fmt::Debug for RemoteMcpServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteMcpServer")
            .field("endpoint", &self.endpoint)
            .field("bound_port", &self.bound_port)
            .field("sessions", &self.sessions.len())
            .finish_non_exhaustive()
    }
}

impl RemoteMcpServer {
    pub fn new(backend: Box<dyn McpBackend>, options: RemoteOptions) -> Self {
        Self::with_seams(
            backend,
            options,
            std_fs(),
            std::sync::Arc::new(SystemClock::new()),
        )
    }

    pub fn with_seams(
        backend: Box<dyn McpBackend>,
        options: RemoteOptions,
        fs: FsHandle,
        clock: ClockHandle,
    ) -> Self {
        let http = Server::new(options.limits);
        Self {
            backend,
            options,
            fs,
            clock,
            tls_loader: None,
            http,
            auth: None,
            bound_port: 0,
            issuer: String::new(),
            base_path: String::new(),
            endpoint: String::new(),
            hosts: Vec::new(),
            origins: Vec::new(),
            sessions: HashMap::new(),
            cert_modified: None,
            key_modified: None,
            log: Rc::new(RefCell::new(None)),
            transport_actions: Vec::new(),
        }
    }

    pub fn set_tls_loader(&mut self, loader: Box<dyn TlsLoader>) {
        self.tls_loader = Some(loader);
    }

    pub fn set_log(&mut self, sink: LogSink) {
        *self.log.borrow_mut() = Some(sink);
    }

    pub fn port(&self) -> u16 {
        self.bound_port
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    pub fn is_tls(&self) -> bool {
        self.http.is_tls()
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn auth(&self) -> Option<&AuthServer> {
        self.auth.as_ref()
    }

    pub fn auth_mut(&mut self) -> Option<&mut AuthServer> {
        self.auth.as_mut()
    }

    pub fn http(&self) -> &Server {
        &self.http
    }

    pub fn backend(&self) -> &dyn McpBackend {
        self.backend.as_ref()
    }

    pub fn backend_mut(&mut self) -> &mut dyn McpBackend {
        self.backend.as_mut()
    }

    fn say(&mut self, line: &str) {
        if let Some(sink) = self.log.borrow_mut().as_mut() {
            sink(line);
        }
        self.transport_actions
            .push(RemoteTransportAction::Log(line.to_owned()));
    }

    fn route<'a>(&self, path: &'a str) -> &'a str {
        if !self.base_path.is_empty() {
            if let Some(rest) = path.strip_prefix(self.base_path.as_str())
                && rest.starts_with('/')
            {
                return rest;
            }
            if path == self.base_path {
                return "/";
            }
        }
        path
    }

    fn load_tls(&mut self) -> Result<(), String> {
        let cert = self.options.tls_certificate.clone();
        let key = self.options.tls_key.clone();
        if let Some(loader) = &mut self.tls_loader {
            loader.load_pem(&cert, &key)?;
        } else {
            // Validate PEM presence via StateFs when no external TLS loader is attached.
            let cert_bytes = self.fs.borrow().read(&cert).map_err(|e| {
                tr!(
                    "brulion::cli",
                    "Cannot read the certificate or its key: %1",
                    e
                )
            })?;
            let key_bytes = self.fs.borrow().read(&key).map_err(|e| {
                tr!(
                    "brulion::cli",
                    "Cannot read the certificate or its key: %1",
                    e
                )
            })?;
            let cert_text = from_utf8(&cert_bytes);
            if !cert_text.contains("-----BEGIN CERTIFICATE-----") {
                return Err(tr!("brulion::cli", "%1 holds no PEM certificate", cert));
            }
            let key_text = from_utf8(&key_bytes);
            let has_key = key_text.contains("-----BEGIN PRIVATE KEY-----")
                || key_text.contains("-----BEGIN RSA PRIVATE KEY-----")
                || key_text.contains("-----BEGIN EC PRIVATE KEY-----");
            if !has_key || key_text.contains("ENCRYPTED") {
                return Err(tr!(
                    "brulion::cli",
                    "%1 holds no PEM private key (RSA or EC) without a passphrase",
                    key
                ));
            }
        }
        self.http.set_tls(true);
        self.cert_modified = self.fs.borrow().modified_ms(&cert);
        self.key_modified = self.fs.borrow().modified_ms(&key);
        Ok(())
    }

    /// Validates options, loads TLS & OAuth state, computes canonical issuer/endpoint/hosts/CORS,
    /// and binds to `bound_port` (pass `options.port` or the OS-assigned ephemeral port).
    pub fn start(&mut self, bound_port: u16) -> Result<(), String> {
        let tls = !self.options.tls_certificate.is_empty() || !self.options.tls_key.is_empty();
        if tls && (self.options.tls_certificate.is_empty() || self.options.tls_key.is_empty()) {
            return Err(tr!("brulion::cli", "--tls-cert and --tls-key go together"));
        }
        let mut public_url = self.options.public_url.trim().to_owned();
        let any_address = is_any_address(&self.options.address);
        if public_url.is_empty() && any_address {
            return Err(tr!(
                "brulion::cli",
                "--public-url is needed when the server listens on all addresses"
            ));
        }
        if tls {
            self.load_tls()?;
        }
        self.bound_port = bound_port;
        if public_url.is_empty() {
            let addr_text = self.options.address.to_string();
            let host = if self.options.address.protocol() == Protocol::IPv6 {
                format!("[{addr_text}]")
            } else {
                addr_text
            };
            public_url = format!(
                "{}://{host}:{bound_port}",
                if tls { "https" } else { "http" }
            );
        }
        let url = Url::parse(&public_url, ParsingMode::Strict);
        let loopback_host =
            url.host() == "localhost" || HostAddress::parse(&url.host()).is_loopback();
        if !url.is_valid()
            || url.host().is_empty()
            || url.has_user_info()
            || url.has_query()
            || url.has_fragment()
            || (url.scheme() != "https" && !(url.scheme() == "http" && loopback_host))
        {
            return Err(tr!(
                "brulion::cli",
                "--public-url must be an https:// address (http:// only on this computer): %1",
                public_url
            ));
        }
        let mut path = url.path_fully_encoded();
        while path.ends_with('/') {
            path.pop();
        }
        if let Some(stripped) = path.strip_suffix("/mcp") {
            path = stripped.to_owned();
        }
        self.base_path = path.clone();
        let mut base = url.clone();
        base.set_path_decoded(&path);
        self.issuer = base.to_encoded();
        while self.issuer.ends_with('/') {
            self.issuer.pop();
        }
        self.endpoint = format!("{}/mcp", self.issuer);

        let https = url.scheme() == "https";
        self.hosts.clear();
        self.hosts
            .push(normalized_host(&url_authority(&url), https));
        for loopback in ["localhost", "127.0.0.1", "[::1]"] {
            self.hosts.push(format!("{loopback}:{bound_port}"));
        }
        if !any_address {
            let addr_text = self.options.address.to_string();
            let a = if self.options.address.protocol() == Protocol::IPv6 {
                format!("[{addr_text}]")
            } else {
                addr_text
            };
            self.hosts
                .push(format!("{}:{bound_port}", a.to_ascii_lowercase()));
        }
        for h in &self.options.allowed_hosts {
            self.hosts.push(normalized_host(h, https));
        }
        self.origins.clear();
        self.origins.push(origin_of(&url));
        for o in &self.options.allowed_origins {
            self.origins.push(origin_of(&Url::new(o)));
        }

        let mut store = Store::with_fs(self.options.auth_file.clone(), self.fs.clone());
        if let Err(err) = store.refresh() {
            return Err(tr!(
                "brulion::cli",
                "Cannot read %1: %2",
                self.options.auth_file,
                err
            ));
        }
        if self.options.password_hash.is_empty() && store.state().password.is_empty() {
            let program = self.backend.program_name();
            return Err(tr!(
                "brulion::cli",
                "No password is set: run %1 mcp password first (or give --password-file)",
                program
            ));
        }
        let mut config = self.options.auth.clone();
        config.issuer = self.issuer.clone();
        config.base_path = self.base_path.clone();
        config.resource = self.endpoint.clone();
        config.notebook_name = self.backend.notebook_name();
        config.allow_write = !self.options.read_only;
        config.allow_destructive = self.options.allow_destructive && !self.options.read_only;
        config.password_hash = self.options.password_hash.clone();
        let mut auth = AuthServer::with_clock(config, store, self.clock.clone());
        let log = self.log.clone();
        auth.set_log(Box::new(move |line| {
            if let Some(sink) = log.borrow_mut().as_mut() {
                sink(line);
            }
        }));
        self.auth = Some(auth);
        Ok(())
    }

    /// Periodic maintenance: flushes `lastUsed`, prunes idle sessions, and reloads changed TLS files.
    pub fn maintain(&mut self) {
        if let Some(auth) = &mut self.auth {
            auth.flush_last_used();
        }
        self.prune_sessions();
        if !self.http.is_tls() {
            return;
        }
        let cert_m = self.fs.borrow().modified_ms(&self.options.tls_certificate);
        let key_m = self.fs.borrow().modified_ms(&self.options.tls_key);
        if cert_m == self.cert_modified && key_m == self.key_modified {
            return;
        }
        match self.load_tls() {
            Ok(()) => self.say("TLS certificate reloaded"),
            Err(err) => self.say(&format!("TLS certificate not reloaded: {err}")),
        }
    }

    fn prune_sessions(&mut self) {
        let now_ms = self.clock.now_utc_ms();
        let idle_ms = self.options.session_idle_seconds * 1000;
        self.sessions
            .retain(|_, s| (now_ms - s.last_used_ms) <= idle_ms);
    }

    pub fn host_allowed(&self, host: &str) -> bool {
        if host.is_empty() {
            return true;
        }
        let https = self.issuer.starts_with("https://");
        let norm = normalized_host(host, https);
        self.hosts.iter().any(|h| h == &norm)
    }

    pub fn origin_allowed(&self, origin: &str) -> bool {
        if origin.is_empty() {
            return true;
        }
        if origin == "null" {
            return false;
        }
        let norm = origin_of(&Url::new(origin));
        self.origins.iter().any(|o| o == &norm)
    }

    fn cors_headers(&self, origin: &str) -> Headers {
        let mut h = Headers::new();
        if origin.is_empty() || !self.origin_allowed(origin) {
            return h;
        }
        h.add("Access-Control-Allow-Origin", origin);
        h.add(
            "Access-Control-Expose-Headers",
            "Mcp-Session-Id, MCP-Protocol-Version, WWW-Authenticate",
        );
        h.add("Vary", "Origin");
        h
    }

    /// Evaluates request headers before reading the body, returning `(max_body_bytes, early_response)`.
    pub fn on_headers(&mut self, head: &Request) -> (i64, Option<Response>) {
        let host = head.headers.value("Host");
        if !self.host_allowed(&host) {
            self.say(&format!("{} refused: Host {}", head.peer, left(&host, 100)));
            return (
                0,
                Some(Response::text(
                    421,
                    "This server does not answer for that host name",
                )),
            );
        }
        let origin = head.headers.value("Origin");
        let r = self.route(&head.path).to_owned();
        let owns_path = self.auth.as_ref().is_some_and(|a| a.owns(&head.path));
        let metadata = owns_path && head.path.contains("/.well-known/");
        if head.method == "OPTIONS" {
            if !self.origin_allowed(&origin) && !metadata {
                return (0, Some(Response::text(403, "This origin is not allowed")));
            }
            let mut r204 = Response::empty(204);
            let allow_origin = if metadata && !self.origin_allowed(&origin) {
                "*"
            } else {
                &origin
            };
            r204.headers
                .set("Access-Control-Allow-Origin", allow_origin);
            r204.headers
                .set("Access-Control-Allow-Methods", "GET, POST, DELETE, OPTIONS");
            r204.headers.set(
                "Access-Control-Allow-Headers",
                "Authorization, Content-Type, Accept, Mcp-Session-Id, MCP-Protocol-Version, Mcp-Method, Mcp-Name, Last-Event-ID",
            );
            r204.headers.set("Access-Control-Max-Age", "600");
            r204.headers.set("Vary", "Origin");
            return (0, Some(r204));
        }
        if !metadata && r != "/authorize" && !self.origin_allowed(&origin) {
            self.say(&format!(
                "{} refused: Origin {}",
                head.peer,
                left(&origin, 100)
            ));
            return (
                0,
                Some(json_rpc_error(
                    403,
                    &Value::Null,
                    MCP_INVALID_REQUEST,
                    &tr!("brulion::cli", "This origin is not allowed"),
                    &Value::Undefined,
                )),
            );
        }
        if owns_path {
            let limit = self
                .auth
                .as_ref()
                .map_or(16 * 1024, |a| a.body_limit(&head.path));
            return (limit, None);
        }
        if r == "/mcp" {
            let cors = self.cors_headers(&origin);
            if let Some(auth) = &mut self.auth
                && let Err(mut refusal) = auth.authenticate(head)
            {
                apply_headers(&mut refusal, &cors);
                return (0, Some(refusal));
            }
            let max_body = if head.method == "POST" {
                self.options.max_body_bytes
            } else {
                0
            };
            return (max_body, None);
        }
        if r == "/" && (head.method == "GET" || head.method == "HEAD") {
            let home = self
                .auth
                .as_ref()
                .map_or_else(|| Response::text(404, "Not found"), |a| a.home_page(head));
            return (0, Some(home));
        }
        (0, Some(Response::text(404, "Not found")))
    }

    /// Handles a complete HTTP request (after [`Self::on_headers`] allowed it).
    pub fn handle_request(&mut self, request: &Request) -> RemoteOutcome {
        let origin = request.headers.value("Origin");
        let cors = self.cors_headers(&origin);
        let owns = self.auth.as_ref().is_some_and(|a| a.owns(&request.path));
        if owns {
            let outcome = self.auth.as_mut().expect("started").handle(request);
            return match outcome {
                AuthOutcome::Respond(mut resp) => {
                    apply_headers(&mut resp, &cors);
                    RemoteOutcome::Respond(resp)
                }
                AuthOutcome::FetchMetadata {
                    pending_id,
                    url,
                    lang,
                } => RemoteOutcome::FetchMetadata {
                    pending_id,
                    url,
                    lang,
                    cors,
                },
            };
        }
        if self.route(&request.path) == "/mcp" {
            let mut resp = self.handle_mcp(request);
            apply_headers(&mut resp, &cors);
            return RemoteOutcome::Respond(resp);
        }
        RemoteOutcome::Respond(Response::text(404, "Not found"))
    }

    /// Synchronous convenience handler running [`Self::on_headers`] + [`Self::handle_request`] +
    /// optional [`MetadataFetcher`].
    pub fn handle_http(
        &mut self,
        request: &Request,
        fetcher: &mut dyn MetadataFetcher,
    ) -> Response {
        let (max_body, early) = self.on_headers(request);
        if let Some(resp) = early {
            return resp;
        }
        if request.body.len() as i64 > max_body {
            return Response::text(413, "The request body is too large");
        }
        match self.handle_request(request) {
            RemoteOutcome::Respond(resp) => resp,
            RemoteOutcome::FetchMetadata {
                pending_id,
                url,
                lang,
                cors,
            } => {
                let res = fetcher.fetch(&url);
                self.finish_metadata(&pending_id, res, &lang, &cors)
            }
        }
    }

    pub fn finish_metadata(
        &mut self,
        pending_id: &str,
        result: MetadataFetchResult,
        lang: &str,
        cors: &Headers,
    ) -> Response {
        let mut resp = self
            .auth
            .as_mut()
            .expect("started")
            .finish_metadata(pending_id, result, lang);
        apply_headers(&mut resp, cors);
        resp
    }

    // ---- Transport state-machine pass-through ----

    pub fn accept(&mut self, conn: ConnId, peer: HostAddress, peer_port: u16, now_ms: u64) {
        self.http.accept(conn, peer, peer_port, now_ms);
        self.drain_http(now_ms);
    }

    pub fn receive(&mut self, conn: ConnId, data: &[u8], now_ms: u64) {
        self.http.receive(conn, data, now_ms);
        self.drain_http(now_ms);
    }

    pub fn disconnect(&mut self, conn: ConnId) {
        self.http.disconnect(conn);
    }

    pub fn poll(&mut self, now_ms: u64) {
        self.http.poll(now_ms);
        self.drain_http(now_ms);
    }

    pub fn complete_metadata(
        &mut self,
        reply: Reply,
        pending_id: &str,
        result: MetadataFetchResult,
        lang: &str,
        cors: &Headers,
        now_ms: u64,
    ) {
        let resp = self.finish_metadata(pending_id, result, lang, cors);
        self.http.respond(reply, resp, now_ms);
        self.drain_http(now_ms);
    }

    pub fn take_transport_actions(&mut self) -> Vec<RemoteTransportAction> {
        std::mem::take(&mut self.transport_actions)
    }

    fn drain_http(&mut self, now_ms: u64) {
        loop {
            let actions = self.http.take_actions();
            if actions.is_empty() {
                break;
            }
            for action in actions {
                match action {
                    ServerAction::Write { conn, bytes } => {
                        self.transport_actions
                            .push(RemoteTransportAction::Write { conn, bytes });
                    }
                    ServerAction::Disconnect { conn } => {
                        self.transport_actions
                            .push(RemoteTransportAction::Disconnect { conn });
                    }
                    ServerAction::Abort { conn } => {
                        self.transport_actions
                            .push(RemoteTransportAction::Abort { conn });
                    }
                    ServerAction::Log(line) => self.say(&line),
                    ServerAction::CheckHeaders { conn, request } => {
                        let (max_body, early) = self.on_headers(&request);
                        self.http.headers_decision(conn, max_body, early, now_ms);
                    }
                    ServerAction::Request { reply, request } => match self.handle_request(&request)
                    {
                        RemoteOutcome::Respond(resp) => {
                            self.http.respond(reply, resp, now_ms);
                        }
                        RemoteOutcome::FetchMetadata {
                            pending_id,
                            url,
                            lang,
                            cors,
                        } => {
                            self.transport_actions
                                .push(RemoteTransportAction::FetchMetadata {
                                    reply,
                                    pending_id,
                                    url,
                                    lang,
                                    cors,
                                });
                        }
                    },
                }
            }
        }
    }

    // ---- MCP endpoint ----

    fn handle_mcp(&mut self, request: &Request) -> Response {
        let access = match self.auth.as_mut().expect("started").authenticate(request) {
            Ok(a) => a,
            Err(refusal) => return refusal,
        };
        let session_header = request.headers.value("Mcp-Session-Id");
        if request.method == "GET" || request.method == "HEAD" {
            let mut r = Response::text(
                405,
                "This server sends no messages of its own: no SSE stream",
            );
            r.headers.set("Allow", "POST, DELETE");
            return r;
        }
        if request.method == "DELETE" {
            if session_header.is_empty() {
                return Response::text(400, "Mcp-Session-Id is missing");
            }
            let owned = self
                .sessions
                .get(&session_header)
                .is_some_and(|s| s.grant_id == access.grant_id);
            if !owned {
                return Response::text(404, "No such session");
            }
            self.sessions.remove(&session_header);
            return Response::empty(204);
        }
        if request.method != "POST" {
            let mut r = Response::text(405, "Method not allowed");
            r.headers.set("Allow", "POST, DELETE");
            return r;
        }
        let ct = request.headers.value("Content-Type");
        let mime = ct.split(';').next().unwrap_or("").trim();
        if !mime.eq_ignore_ascii_case("application/json") {
            return json_rpc_error(
                415,
                &Value::Null,
                MCP_INVALID_REQUEST,
                &tr!("brulion::cli", "The body must be application/json"),
                &Value::Undefined,
            );
        }
        let mut respond_json = true;
        if request.headers.has("Accept") {
            let mut accepts_json = false;
            let mut accepts_sse = false;
            for item in request.headers.tokens("Accept") {
                let kind = item.split(';').next().unwrap_or("").trim();
                accepts_json = accepts_json
                    || kind.eq_ignore_ascii_case("application/json")
                    || kind.eq_ignore_ascii_case("application/*")
                    || kind == "*/*";
                accepts_sse = accepts_sse || kind.eq_ignore_ascii_case("text/event-stream");
            }
            if !accepts_json && !accepts_sse {
                return json_rpc_error(
                    406,
                    &Value::Null,
                    MCP_INVALID_REQUEST,
                    &tr!(
                        "brulion::cli",
                        "Accept must allow application/json or text/event-stream"
                    ),
                    &Value::Undefined,
                );
            }
            respond_json = accepts_json;
        }
        let doc = match parse(&request.body) {
            Ok(doc) => doc,
            Err(err) => {
                return json_rpc_error(
                    400,
                    &Value::Null,
                    MCP_PARSE_ERROR,
                    &tr!("brulion::cli", "Parse error: %1", err.error_string()),
                    &Value::Undefined,
                );
            }
        };
        let Value::Object(message) = doc else {
            return json_rpc_error(
                400,
                &Value::Null,
                MCP_INVALID_REQUEST,
                &tr!("brulion::cli", "Expected one JSON-RPC message (no batches)"),
                &Value::Undefined,
            );
        };
        let id = message.value("id").clone();
        let method = message.value("method").to_qstring();
        let params = message.value("params").to_object();
        let modern = method != "initialize" && is_modern(&message);

        if modern {
            let version = params.value("_meta").get(PROTOCOL_VERSION_KEY).to_qstring();
            let mismatch = |what: &str| {
                json_rpc_error(
                    400,
                    &id,
                    MCP_HEADER_MISMATCH,
                    &tr!("brulion::cli", "Header mismatch: %1", what),
                    &Value::Undefined,
                )
            };
            if request.headers.value("MCP-Protocol-Version") != version {
                return mismatch("MCP-Protocol-Version");
            }
            if !message.contains_key("id") && !method.is_empty() {
                // Notification: Mcp-Method optional.
            } else if request.headers.value("Mcp-Method") != method {
                return mismatch("Mcp-Method");
            }
            if method == "tools/call" || method == "resources/read" || method == "prompts/get" {
                let key = if method == "resources/read" {
                    "uri"
                } else {
                    "name"
                };
                let body_name = params.value(key).to_qstring();
                let header_name = decode_mcp_header_value(request.headers.value_bytes("Mcp-Name"));
                if !request.headers.has("Mcp-Name") || header_name.as_deref() != Some(&body_name) {
                    return mismatch("Mcp-Name");
                }
            }
        } else if method != "initialize" && message.contains_key("id") {
            if session_header.is_empty() {
                return json_rpc_error(
                    400,
                    &id,
                    MCP_INVALID_REQUEST,
                    &tr!(
                        "brulion::cli",
                        "Mcp-Session-Id is missing: send initialize first"
                    ),
                    &Value::Undefined,
                );
            }
            let Some(session) = self.sessions.get_mut(&session_header) else {
                return json_rpc_error(
                    404,
                    &id,
                    MCP_INVALID_REQUEST,
                    &tr!("brulion::cli", "The session ended: initialize again"),
                    &Value::Undefined,
                );
            };
            if session.grant_id != access.grant_id {
                return json_rpc_error(
                    404,
                    &id,
                    MCP_INVALID_REQUEST,
                    &tr!("brulion::cli", "The session ended: initialize again"),
                    &Value::Undefined,
                );
            }
            let version = request.headers.value("MCP-Protocol-Version");
            if !version.is_empty() && version != session.version {
                return json_rpc_error(
                    400,
                    &id,
                    MCP_INVALID_REQUEST,
                    &tr!(
                        "brulion::cli",
                        "MCP-Protocol-Version %1 is not the session's %2",
                        left(&version, 40),
                        session.version
                    ),
                    &Value::Undefined,
                );
            }
            session.last_used_ms = self.clock.now_utc_ms();
        }

        let policy = McpPolicy {
            remote: true,
            read_only: self.options.read_only || !access.can_write,
            allow_destructive: self.options.allow_destructive
                && !(self.options.read_only || !access.can_write),
            ..McpPolicy::default()
        };
        if method == "tools/call" && !self.options.read_only && !access.can_write {
            let server_policy = McpPolicy {
                read_only: false,
                allow_destructive: self.options.allow_destructive,
                ..policy.clone()
            };
            let tool = params.value("name").to_qstring();
            if let Some((true, display)) = self.backend.tool_info(&tool, &server_policy) {
                let msg = tr!(
                    "brulion::cli",
                    "This connection may only read: %1 changes notes",
                    display
                );
                return self
                    .auth
                    .as_ref()
                    .expect("started")
                    .insufficient_scope(&msg);
            }
        }
        let outcome = self.backend.handle(&message, &policy);
        let Some(resp_obj) = outcome.response else {
            return Response::empty(202);
        };
        let mut r = Response {
            status: outcome.http_status,
            ..Response::default()
        };
        if method == "initialize" && resp_obj.contains_key("result") {
            self.prune_sessions();
            let evict = |sessions: &mut HashMap<String, Session>, grant: Option<&str>| {
                let oldest = sessions
                    .iter()
                    .filter(|(_, s)| grant.is_none_or(|g| s.grant_id == g))
                    .min_by_key(|(_, s)| s.last_used_ms)
                    .map(|(k, _)| k.clone());
                if let Some(k) = oldest {
                    sessions.remove(&k);
                }
            };
            while self
                .sessions
                .values()
                .filter(|s| s.grant_id == access.grant_id)
                .count()
                >= self.options.max_sessions_per_grant
            {
                evict(&mut self.sessions, Some(&access.grant_id));
            }
            while self.sessions.len() >= self.options.max_sessions {
                evict(&mut self.sessions, None);
            }
            let session_id = random_token("", 24);
            self.sessions.insert(
                session_id.clone(),
                Session {
                    grant_id: access.grant_id,
                    version: outcome.negotiated,
                    last_used_ms: self.clock.now_utc_ms(),
                },
            );
            r.headers.set("Mcp-Session-Id", session_id);
        }
        let body = to_json(&Value::Object(resp_obj), JsonFormat::Compact).into_bytes();
        if respond_json {
            r.headers.set("Content-Type", "application/json");
            r.body = body;
        } else {
            r.headers.set("Content-Type", "text/event-stream");
            r.headers.set("Cache-Control", "no-cache");
            r.headers.set("X-Accel-Buffering", "no");
            let mut sse = b"event: message\ndata: ".to_vec();
            sse.extend_from_slice(&body);
            sse.extend_from_slice(b"\n\n");
            r.body = sse;
        }
        r
    }
}

impl Drop for RemoteMcpServer {
    fn drop(&mut self) {
        if let Some(auth) = &mut self.auth {
            auth.flush_last_used();
        }
    }
}

// ---- Command helpers (`mcp password`, `mcp clients`, `mcp revoke`, `remote_auth_file`) ----------

/// Resolves `--auth-file` or defaults to `<state_dir>/mcp-remote.json`.
pub fn remote_auth_file(ctx: &mut Context, args: &Object) -> Result<String, CliError> {
    let given = args.value("authFile").to_qstring();
    let given = given.trim();
    if !given.is_empty() {
        let expanded = if let Some(rest) = given.strip_prefix("~/") {
            let home = ctx.env("HOME").unwrap_or_default();
            format!("{home}/{rest}")
        } else {
            given.to_owned()
        };
        let abs = if expanded.starts_with('/') {
            expanded
        } else {
            let cwd = std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{cwd}/{expanded}")
        };
        return Ok(clean_path(&abs));
    }
    ctx.resolve_vault()?;
    let state = ctx.state_dir();
    if state.is_empty() {
        return Err(CliError::new(
            EXIT_USAGE,
            "auth_file_required",
            tr!(
                "brulion::cli",
                "Without device state (--no-history) give the state file with --auth-file"
            ),
        ));
    }
    Ok(dir_file_path(&state, AUTH_FILE_NAME))
}

/// Parses `--listen` values (`"localhost"`, `"*"`, `"0.0.0.0"`, `"::"`, or an IP literal).
pub fn parse_listen_address(listen: &str) -> Option<HostAddress> {
    let s = listen.trim();
    let addr = match s {
        "localhost" => HostAddress::parse("127.0.0.1"),
        "*" | "0.0.0.0" => HostAddress::parse("0.0.0.0"),
        "::" => HostAddress::parse("::"),
        other => HostAddress::parse(other),
    };
    (!addr.is_null()).then_some(addr)
}

/// Reads and validates a `--password-file` (accepting either an existing PBKDF2 hash or a raw
/// password >= [`MIN_PASSWORD_LENGTH`]).
pub fn load_password_file(fs: &FsHandle, path: &str, iterations: u32) -> Result<String, CliError> {
    let bytes = fs.borrow().read(path).map_err(|e| {
        CliError::new(
            EXIT_UNAVAILABLE,
            "cannot_read",
            tr!("brulion::cli", "Cannot read %1: %2", path, e),
        )
    })?;
    let limit = bytes.len().min(4096);
    let mut secret = from_utf8(&bytes[..limit]);
    while secret.ends_with('\n') || secret.ends_with('\r') {
        secret.pop();
    }
    if is_password_hash(&secret) {
        return Ok(secret.trim().to_owned());
    }
    if utf16_len(&secret) >= MIN_PASSWORD_LENGTH {
        return Ok(hash_password(&secret, iterations));
    }
    Err(CliError::new(
        EXIT_USAGE,
        "password_too_short",
        tr!(
            "brulion::cli",
            "The password needs at least %1 characters",
            MIN_PASSWORD_LENGTH
        ),
    ))
}

/// Pure core of `brulion-cli mcp password`.
pub fn set_remote_password(
    fs: FsHandle,
    auth_file: &str,
    password: &str,
    print_hash: bool,
    dry_run: bool,
    iterations: Option<u32>,
) -> CommandResult {
    let mut pwd = password.to_owned();
    while pwd.ends_with('\n') || pwd.ends_with('\r') {
        pwd.pop();
    }
    if utf16_len(&pwd) < MIN_PASSWORD_LENGTH {
        return CommandResult::failure(CliError::new(
            EXIT_USAGE,
            "password_too_short",
            tr!(
                "brulion::cli",
                "The password needs at least %1 characters",
                MIN_PASSWORD_LENGTH
            ),
        ));
    }
    if utf16_len(&pwd) > 1024 {
        return CommandResult::failure(CliError::new(
            EXIT_USAGE,
            "password_too_long",
            tr!(
                "brulion::cli",
                "The password is longer than 1024 characters"
            ),
        ));
    }
    let hash = hash_password(&pwd, iterations.unwrap_or(PASSWORD_ITERATIONS));
    if print_hash {
        let mut o = Object::new();
        o.insert("hash", hash.as_str());
        return CommandResult {
            value: Value::Object(o),
            text: format!("{hash}\n"),
            ..CommandResult::default()
        };
    }
    if dry_run {
        let mut o = Object::new();
        o.insert("authFile", auth_file);
        o.insert("dryRun", true);
        return CommandResult {
            value: Value::Object(o),
            ..CommandResult::default()
        };
    }
    let mut store = Store::with_fs(auth_file, fs);
    if let Err(err) = store.update(|s: &mut State| {
        s.password = hash;
        true
    }) {
        return CommandResult::failure(
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_write",
                tr!("brulion::cli", "Cannot write %1: %2", auth_file, err),
            )
            .detail("path", auth_file),
        );
    }
    let mut o = Object::new();
    o.insert("authFile", auth_file);
    o.insert("changed", true);
    o.insert("connections", store.state().grants.len() as i64);
    CommandResult {
        value: Value::Object(o),
        text: tr!(
            "brulion::cli",
            "Password set (%1). Connections made before keep working; end them with mcp revoke.",
            auth_file
        ),
        ..CommandResult::default()
    }
}

/// Pure core of `brulion-cli mcp clients`.
pub fn list_remote_clients(fs: FsHandle, auth_file: &str, now_ms: i64) -> CommandResult {
    let mut store = Store::with_fs(auth_file, fs);
    if let Err(err) = store.refresh() {
        return CommandResult::failure(
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_read",
                tr!("brulion::cli", "Cannot read %1: %2", auth_file, err),
            )
            .detail("path", auth_file),
        );
    }
    let mut state = store.state().clone();
    state.prune(now_ms);
    let mut connections = Vec::with_capacity(state.grants.len());
    let mut text = String::new();
    for g in &state.grants {
        let mut o = Object::new();
        o.insert("id", g.id.as_str());
        o.insert("client", g.client_name.as_str());
        o.insert("clientId", g.client_id.as_str());
        o.insert("kind", g.client_kind.as_str());
        o.insert("returnsTo", Url::new(&g.redirect_uri).host());
        o.insert(
            "scopes",
            Value::Array(g.scopes.iter().map(|s| Value::from(s.as_str())).collect()),
        );
        o.insert("write", g.can_write());
        o.insert("connected", time_text(g.created));
        o.insert("lastUsed", time_text(g.last_used));
        o.insert("expires", time_text(g.refresh.expires));
        connections.push(Value::Object(o));

        let label = if g.client_name.is_empty() {
            &g.client_id
        } else {
            &g.client_name
        };
        let mode = if g.can_write() {
            tr!("brulion::cli", "reads and writes")
        } else {
            tr!("brulion::cli", "reads")
        };
        let conn_str = tr!("brulion::cli", "connected %1", time_text(g.created));
        let used_str = tr!("brulion::cli", "last used %1", time_text(g.last_used));
        text.push_str(&format!(
            "{}  {label}  {mode}  {conn_str}  {used_str}\n",
            g.id
        ));
    }
    let mut clients = Vec::with_capacity(state.clients.len());
    for c in &state.clients {
        let mut o = Object::new();
        o.insert("id", c.id.as_str());
        o.insert("name", c.name.as_str());
        o.insert(
            "redirectUris",
            Value::Array(
                c.redirect_uris
                    .iter()
                    .map(|u| Value::from(u.as_str()))
                    .collect(),
            ),
        );
        o.insert("registered", time_text(c.created));
        clients.push(Value::Object(o));
    }
    if connections.is_empty() {
        text = format!("{}\n", tr!("brulion::cli", "No connections."));
    }
    let mut out = Object::new();
    out.insert("authFile", auth_file);
    out.insert("passwordSet", !state.password.is_empty());
    out.insert("connections", Value::Array(connections));
    out.insert("clients", Value::Array(clients));
    CommandResult {
        value: Value::Object(out),
        text,
        ..CommandResult::default()
    }
}

/// Pure core of `brulion-cli mcp revoke`.
pub fn revoke_remote_clients(
    fs: FsHandle,
    auth_file: &str,
    target: &str,
    all: bool,
) -> CommandResult {
    let target = target.trim();
    if target.is_empty() == !all {
        return CommandResult::failure(CliError::new(
            EXIT_USAGE,
            "revoke_what",
            tr!(
                "brulion::cli",
                "Name a connection or client (mcp clients), or give --all"
            ),
        ));
    }
    let mut store = Store::with_fs(auth_file, fs);
    let mut revoked = Vec::new();
    let mut client_removed = false;
    if let Err(err) = store.update(|s: &mut State| {
        let before = s.grants.len();
        s.grants.retain(|g| {
            let matched = all || g.id == target || g.client_id == target;
            if matched {
                revoked.push(g.id.clone());
            }
            !matched
        });
        let clients_before = s.clients.len();
        s.clients.retain(|c| !(all || c.id == target));
        client_removed = s.clients.len() != clients_before;
        s.grants.len() != before || client_removed
    }) {
        return CommandResult::failure(
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_write",
                tr!("brulion::cli", "Cannot write %1: %2", auth_file, err),
            )
            .detail("path", auth_file),
        );
    }
    if !all && revoked.is_empty() && !client_removed {
        return CommandResult::failure(
            CliError::new(
                EXIT_NOT_FOUND,
                "not_found",
                tr!("brulion::cli", "No connection or client %1", target),
            )
            .detail("connection", target),
        );
    }
    let mut out = Object::new();
    out.insert("authFile", auth_file);
    out.insert(
        "revoked",
        Value::Array(revoked.iter().map(|r| Value::from(r.as_str())).collect()),
    );
    let msg = format!(
        "{}\n",
        tr!("brulion::cli", "Connections ended: %1", revoked.len())
    );
    CommandResult {
        value: Value::Object(out),
        text: msg,
        ..CommandResult::default()
    }
}

/// Convenience helper for HTTP tests/callers: merges `extra` headers onto `response`.
pub fn with_headers(mut response: Response, extra: &Headers) -> Response {
    apply_headers(&mut response, extra);
    response
}

/// Checks whether a parsed HTTP request carries valid headers for the MCP server (re-export helper).
pub fn is_valid_mcp_origin(server: &RemoteMcpServer, req: &Request) -> bool {
    let origin = req.headers.value("Origin");
    server.origin_allowed(&origin)
}

/// Formats `http::ServerLimits` default for callers that construct [`RemoteOptions`].
pub fn default_http_limits() -> http::ServerLimits {
    http::ServerLimits::default()
}
