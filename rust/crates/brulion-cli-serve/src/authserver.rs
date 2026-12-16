//! OAuth 2.1 authorization server and protected resource metadata for `brulion-cli mcp serve`
//! (`src/cli/authserver.{h,cpp}`).
//!
//! Implements RFC 9728 (Protected Resource Metadata), RFC 8414 (Authorization Server Metadata),
//! RFC 7591 (Dynamic Client Registration), Client ID Metadata Documents (with SSRF/public-IP
//! validation), OAuth 2.1 authorization code + PKCE S256 with owner sign-in and consent HTML
//! pages, RFC 9207 (`iss` parameter), RFC 8707 (`resource` indicator), rotating refresh tokens
//! with grace window and reuse detection, RFC 7009 revocation, and Bearer token verification.
//!
//! Pure R7: clock comes from [`ClockHandle`], state lives in [`Store`] over [`crate::host::StateFs`],
//! and metadata document fetching is delegated via [`MetadataFetcher`] or [`AuthOutcome::FetchMetadata`].

use std::collections::HashMap;
use std::fmt;

use brulion_qt::{HostAddress, Protocol, base64, left, simplified};
use brulion_qtjson::{Object, Value, parse};
use brulion_qurl::{ParsingMode, Url};
use brulion_tr::tr;
use brulion_util::strings::utf16_len;

use crate::host::{ClockHandle, LogSink, SystemClock};
use crate::http::{
    Request, Response, form_encode, html_escape, origin_of, parse_form, preferred_language,
};
use crate::oauth::{
    Client, Grant, State, Store, Token, constant_time_equals, is_pkce_challenge, pkce_matches,
    random_token, token_hash, verify_password,
};

pub const SCOPE_READ: &str = "notes:read";
pub const SCOPE_WRITE: &str = "notes:write";

const FORM_BODY_LIMIT: i64 = 16 * 1024;
const REGISTRATION_BODY_LIMIT: i64 = 64 * 1024;
pub const MAX_METADATA_BYTES: usize = 64 * 1024;
const MAX_REDIRECT_URIS: usize = 10;
const MAX_NEW_CLIENTS: usize = 100;
const NEW_CLIENT_TTL_SECONDS: i64 = 24 * 3600;
const MAX_REGISTRATIONS_PER_WINDOW: usize = 30;
const REGISTRATION_WINDOW_SECONDS: i64 = 600;
const MAX_PENDING: usize = 50;
const FREE_FAILURES: i64 = 5;
const FAILURE_WINDOW_SECONDS: i64 = 15 * 60;
const MAX_DELAY_SECONDS: i64 = 15 * 60;
const MAX_FAILURES_PER_SIGN_IN: i32 = 5;
const MAX_ACCESS_TOKENS_PER_GRANT: usize = 5;
const MAX_METADATA_CACHE: usize = 32;
const DOCUMENTATION_URL: &str =
    "https://github.com/janusz-bit/brulion/blob/main/docs/CLI.md#remote-mcp-server";

/// Configuration for [`AuthServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    /// Public base URL without trailing slash (e.g. `"https://notes.example.com"`).
    pub issuer: String,
    /// Optional mount path prefix (`""` or `"/brulion"`).
    pub base_path: String,
    /// MCP endpoint URL (`issuer + "/mcp"`, the tokens' audience).
    pub resource: String,
    pub notebook_name: String,
    /// False when started with `--read-only`.
    pub allow_write: bool,
    pub allow_destructive: bool,
    /// Password hash from `--password-file` (when empty, read from the state file).
    pub password_hash: String,
    pub access_ttl_seconds: i64,
    pub refresh_ttl_seconds: i64,
    pub code_ttl_seconds: i64,
    pub refresh_grace_seconds: i64,
    pub pending_ttl_seconds: i64,
    pub max_grants: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            issuer: String::new(),
            base_path: String::new(),
            resource: String::new(),
            notebook_name: String::new(),
            allow_write: true,
            allow_destructive: false,
            password_hash: String::new(),
            access_ttl_seconds: 3600,
            refresh_ttl_seconds: 60 * 86400,
            code_ttl_seconds: 60,
            refresh_grace_seconds: 30,
            pending_ttl_seconds: 600,
            max_grants: 100,
        }
    }
}

/// Result of fetching a Client ID Metadata Document (`Ok((document, max_age_seconds))` or `Err`).
pub type MetadataFetchResult = Result<(Object, i64), String>;

/// Host seam for fetching HTTPS Client ID Metadata Documents (no redirects, public IPs only,
/// 10 s timeout, 64 KiB max).
pub trait MetadataFetcher {
    fn fetch(&mut self, url: &Url) -> MetadataFetchResult;
}

/// Default [`MetadataFetcher`] that refuses all metadata fetches (for environments without
/// outbound HTTP or tests that do not supply a fetcher).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMetadataFetcher;

impl MetadataFetcher for NoMetadataFetcher {
    fn fetch(&mut self, _url: &Url) -> MetadataFetchResult {
        Err("client metadata fetching is disabled".to_owned())
    }
}

/// Parses `Cache-Control` `max-age` clamped to `60..=86400` seconds (default 300; `no-store` /
/// `no-cache` → 60).
pub fn max_age_of(cache_control: &str) -> i64 {
    let mut age = 300_i64;
    for part in cache_control.split(',') {
        let p = part.trim().to_ascii_lowercase();
        if p == "no-store" || p == "no-cache" {
            return 60;
        }
        if let Some(rest) = p.strip_prefix("max-age=")
            && let Ok(v) = rest.parse::<i64>()
        {
            age = v;
        }
    }
    age.clamp(60, 86400)
}

/// Validates raw bytes of a fetched metadata document (size <= 64 KiB, valid JSON object).
pub fn parse_metadata_document(body: &[u8]) -> Result<Object, String> {
    if body.len() > MAX_METADATA_BYTES {
        return Err("the document is too large".to_owned());
    }
    match parse(body) {
        Ok(Value::Object(o)) => Ok(o),
        _ => Err("not a JSON object".to_owned()),
    }
}

// ---- Security checks ----------------------------------------------------------------------------

fn is_public_ipv4(v4: u32) -> bool {
    let top = v4 >> 24;
    let top16 = v4 >> 16;
    let top24 = v4 >> 8;
    // 0.0.0.0/8, 10.0.0.0/8, 127.0.0.0/8
    if top == 0 || top == 10 || top == 127 {
        return false;
    }
    // 100.64.0.0/10 (CGNAT / Tailscale)
    if (v4 & 0xffc0_0000) == 0x6440_0000 {
        return false;
    }
    // 169.254.0.0/16 (link-local), 192.168.0.0/16 (private)
    if top16 == 0xa9fe || top16 == 0xc0a8 {
        return false;
    }
    // 172.16.0.0/12 (private)
    if (v4 & 0xfff0_0000) == 0xac10_0000 {
        return false;
    }
    // 192.0.0.0/24, 192.0.2.0/24, 198.51.100.0/24, 203.0.113.0/24
    if matches!(top24, 0xc00000 | 0xc00002 | 0xc63364 | 0xcb0071) {
        return false;
    }
    // 198.18.0.0/15 (benchmarking)
    if (v4 & 0xfffe_0000) == 0xc612_0000 {
        return false;
    }
    // 224.0.0.0/4 (multicast) and 240.0.0.0/4 (reserved / broadcast)
    if top >= 224 {
        return false;
    }
    true
}

/// True when `address` is global unicast (not private, loopback, link-local, site-local, ULA,
/// CGNAT/Tailscale, NAT64, 6to4, documentation, discard, multicast, or reserved).
pub fn is_public_address(address: &HostAddress) -> bool {
    if address.is_null() {
        return false;
    }
    match address.protocol() {
        Protocol::Unknown => false,
        Protocol::IPv4 => address.to_ipv4_address().is_some_and(is_public_ipv4),
        Protocol::IPv6 => {
            let b = address.to_ipv6_address();
            // IPv4-mapped ::ffff:0:0/96
            if b[..10] == [0; 10] && b[10] == 0xff && b[11] == 0xff {
                let v4 = u32::from_be_bytes([b[12], b[13], b[14], b[15]]);
                return is_public_ipv4(v4);
            }
            // Unspecified ::, loopback ::1, deprecated IPv4-compatible ::/96
            if b[..12] == [0; 12] {
                return false;
            }
            // NAT64 64:ff9b::/96 and 64:ff9b:1::/48
            if b[..12] == [0, 0x64, 0xff, 0x9b, 0, 0, 0, 0, 0, 0, 0, 0]
                || b[..6] == [0, 0x64, 0xff, 0x9b, 0, 1]
            {
                return false;
            }
            // Discard 100::/64
            if b[..8] == [1, 0, 0, 0, 0, 0, 0, 0] {
                return false;
            }
            // Documentation 2001:db8::/32
            if b[..4] == [0x20, 0x01, 0x0d, 0xb8] {
                return false;
            }
            // 6to4 2002::/16
            if b[..2] == [0x20, 0x02] {
                return false;
            }
            // ULA fc00::/7
            if (b[0] & 0xfe) == 0xfc {
                return false;
            }
            // Link-local fe80::/10 and site-local fec0::/10
            if b[0] == 0xfe && (b[1] & 0x80) == 0x80 {
                return false;
            }
            // Multicast ff00::/8
            if b[0] == 0xff {
                return false;
            }
            true
        }
    }
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "localhost" || h == "127.0.0.1" || h == "::1"
}

/// True when `client_id` is a valid HTTPS Client ID Metadata Document URL (default port 443,
/// non-IP host, non-root path without dot segments, no userinfo or fragment, <= 1024 chars).
pub fn is_metadata_client_id(client_id: &str) -> bool {
    if !client_id.starts_with("https://") || utf16_len(client_id) > 1024 {
        return false;
    }
    let url = Url::parse(client_id, ParsingMode::Strict);
    if !url.is_valid()
        || url.scheme() != "https"
        || url.host().is_empty()
        || url.has_user_info()
        || url.has_fragment()
        || (url.port() != -1 && url.port() != 443)
    {
        return false;
    }
    if !HostAddress::parse(&url.host()).is_null() {
        return false;
    }
    let path = url.path_fully_encoded();
    !path.is_empty()
        && path != "/"
        && !path.contains("/./")
        && !path.contains("/../")
        && !path.ends_with("/.")
        && !path.ends_with("/..")
}

/// True when `uri` is an allowed redirect URI: `https://` or `http://` on a loopback host,
/// absolute, printable ASCII, no userinfo or fragment, <= 2048 chars.
pub fn is_allowed_redirect_uri(uri: &str) -> bool {
    if uri.is_empty() || utf16_len(uri) > 2048 {
        return false;
    }
    if uri
        .chars()
        .any(|c| (c as u32) <= 0x20 || (c as u32) >= 0x7f)
    {
        return false;
    }
    let url = Url::parse(uri, ParsingMode::Strict);
    if !url.is_valid()
        || url.scheme().is_empty()
        || url.has_fragment()
        || url.has_user_info()
        || url.host().is_empty()
    {
        return false;
    }
    if url.scheme() == "https" {
        return true;
    }
    url.scheme() == "http" && is_loopback_host(&url.host())
}

/// Exact redirect URI match, or RFC 8252 §7.3 loopback-port-agnostic match for `http://` loopback.
pub fn redirect_matches(registered: &str, presented: &str) -> bool {
    if registered == presented {
        return true;
    }
    let a = Url::parse(registered, ParsingMode::Strict);
    let b = Url::parse(presented, ParsingMode::Strict);
    if !a.is_valid()
        || !b.is_valid()
        || a.scheme() != "http"
        || b.scheme() != "http"
        || !is_loopback_host(&a.host())
        || !a.host().eq_ignore_ascii_case(&b.host())
    {
        return false;
    }
    a.path_fully_encoded() == b.path_fully_encoded()
        && a.query_pretty() == b.query_pretty()
        && !a.has_user_info()
        && !b.has_user_info()
        && !b.has_fragment()
}

/// RFC 8707 resource comparison: case-insensitive scheme & host, default port normalized,
/// trailing slashes stripped, identical query, no userinfo or fragment.
pub fn same_resource(a: &str, b: &str) -> bool {
    let x = Url::parse(a, ParsingMode::Strict);
    let y = Url::parse(b, ParsingMode::Strict);
    if !x.is_valid() || !y.is_valid() || x.has_fragment() || y.has_fragment() {
        return false;
    }
    let norm_path = |u: &Url| -> String {
        let mut p = u.path_fully_encoded();
        while p.ends_with('/') {
            p.pop();
        }
        p
    };
    let norm_port = |u: &Url| -> i32 {
        let p = u.port();
        if p >= 0 {
            p
        } else if u.scheme().eq_ignore_ascii_case("https") {
            443
        } else {
            80
        }
    };
    x.scheme().eq_ignore_ascii_case(y.scheme())
        && x.host().eq_ignore_ascii_case(&y.host())
        && norm_port(&x) == norm_port(&y)
        && norm_path(&x) == norm_path(&y)
        && x.query_pretty() == y.query_pretty()
        && !x.has_user_info()
        && !y.has_user_info()
}

// ---- Helpers ------------------------------------------------------------------------------------

fn clean_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        let drop = c.is_control()
            || matches!(
                c,
                '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{feff}'
            );
        out.push(if drop { ' ' } else { c });
    }
    let s = simplified(&out);
    if utf16_len(&s) > 80 {
        format!("{}…", left(&s, 79))
    } else {
        s
    }
}

fn oauth_error(status: u16, error: &str, description: &str) -> Response {
    let mut o = Object::new();
    o.insert("error", error);
    o.insert("error_description", description);
    let mut r = Response::json(status, &o);
    r.headers.set("Pragma", "no-cache");
    r
}

fn single_valued(data: &[u8]) -> Option<HashMap<String, String>> {
    let pairs = parse_form(data)?;
    let mut out = HashMap::with_capacity(pairs.len());
    for (name, value) in pairs {
        if out.contains_key(&name) {
            return None;
        }
        out.insert(name, value);
    }
    Some(out)
}

fn is_form(request: &Request) -> bool {
    let ct = request.headers.value("Content-Type");
    ct.split(';')
        .next()
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("application/x-www-form-urlencoded")
}

fn is_json(request: &Request) -> bool {
    let ct = request.headers.value("Content-Type");
    ct.split(';')
        .next()
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("application/json")
}

fn is_resource_metadata_path(path: &str, base: &str) -> bool {
    const NAME: &str = "/.well-known/oauth-protected-resource";
    path == NAME
        || path == format!("{NAME}{base}/mcp")
        || path == format!("{base}{NAME}")
        || path == format!("{base}{NAME}/mcp")
}

fn is_server_metadata_path(path: &str, base: &str) -> bool {
    for name in [
        "/.well-known/oauth-authorization-server",
        "/.well-known/openid-configuration",
    ] {
        if path == format!("{name}{base}") || path == format!("{base}{name}") {
            return true;
        }
    }
    false
}

fn string_array(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

fn token_response(access: &str, expires_in: i64, refresh: &str, scopes: &[String]) -> Response {
    let mut o = Object::new();
    o.insert("access_token", access);
    o.insert("token_type", "Bearer");
    o.insert("expires_in", expires_in);
    o.insert("refresh_token", refresh);
    o.insert("scope", scopes.join(" "));
    let mut r = Response::json(200, &o);
    r.headers.set("Cache-Control", "no-store");
    r.headers.set("Pragma", "no-cache");
    r
}

// ---- AuthServer ---------------------------------------------------------------------------------

/// Authenticated caller extracted from a Bearer access token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub grant_id: String,
    pub client_name: String,
    pub can_write: bool,
}

/// Result of handling one OAuth endpoint request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthOutcome {
    /// Immediate HTTP response.
    Respond(Response),
    /// Owner signed in for a Client ID Metadata Document client; the host must fetch `url` and
    /// call [`AuthServer::finish_metadata`] to obtain the HTTP response.
    FetchMetadata {
        pending_id: String,
        url: Box<Url>,
        lang: String,
    },
}

#[derive(Debug, Clone)]
struct Pending {
    id: String,
    csrf: String,
    created_ms: i64,
    client_id: String,
    redirect_uri: String,
    redirect_uri_bound: bool,
    state: String,
    challenge: String,
    resource: String,
    asked_write: bool,
    metadata_client: bool,
    metadata_checked: bool,
    client_name: String,
    signed_in: bool,
    failures: i32,
}

#[derive(Debug, Clone)]
struct AuthCode {
    client_id: String,
    client_name: String,
    client_kind: String,
    redirect_uri: String,
    redirect_uri_bound: bool,
    challenge: String,
    resource: String,
    scopes: Vec<String>,
    expires_ms: i64,
    used: bool,
    grant_id: String,
}

#[derive(Debug, Clone)]
struct CachedMetadata {
    document: Object,
    expires_ms: i64,
}

/// OAuth 2.1 authorization server state machine for `brulion-cli mcp serve`.
pub struct AuthServer {
    config: ServerConfig,
    store: Store,
    clock: ClockHandle,
    log: Option<LogSink>,
    new_clients: Vec<Client>,
    registrations_ms: Vec<i64>,
    pending: HashMap<String, Pending>,
    codes: HashMap<String, AuthCode>,
    failures_ms: Vec<i64>,
    last_used: HashMap<String, i64>,
    metadata_cache: HashMap<String, CachedMetadata>,
}

impl fmt::Debug for AuthServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthServer")
            .field("issuer", &self.config.issuer)
            .field("resource", &self.config.resource)
            .field("pending", &self.pending.len())
            .field("codes", &self.codes.len())
            .finish_non_exhaustive()
    }
}

impl AuthServer {
    pub fn new(config: ServerConfig, store: Store) -> Self {
        Self::with_clock(config, store, std::sync::Arc::new(SystemClock::new()))
    }

    pub fn with_clock(config: ServerConfig, store: Store, clock: ClockHandle) -> Self {
        Self {
            config,
            store,
            clock,
            log: None,
            new_clients: Vec::new(),
            registrations_ms: Vec::new(),
            pending: HashMap::new(),
            codes: HashMap::new(),
            failures_ms: Vec::new(),
            last_used: HashMap::new(),
            metadata_cache: HashMap::new(),
        }
    }

    pub fn set_log(&mut self, sink: LogSink) {
        self.log = Some(sink);
    }

    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    fn now_ms(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    fn say(&mut self, line: &str) {
        if let Some(sink) = &mut self.log {
            sink(line);
        }
    }

    fn route<'a>(&self, path: &'a str) -> &'a str {
        let base = &self.config.base_path;
        if !base.is_empty()
            && let Some(rest) = path.strip_prefix(base.as_str())
            && rest.starts_with('/')
        {
            return rest;
        }
        path
    }

    pub fn resource_metadata_url(&self) -> String {
        format!(
            "{}/.well-known/oauth-protected-resource",
            self.config.issuer
        )
    }

    pub fn resource_scopes(&self) -> Vec<String> {
        let mut scopes = vec![SCOPE_READ.to_owned()];
        if self.config.allow_write {
            scopes.push(SCOPE_WRITE.to_owned());
        }
        scopes
    }

    /// True when `path` belongs to the OAuth metadata or protocol endpoints.
    pub fn owns(&self, path: &str) -> bool {
        if is_resource_metadata_path(path, &self.config.base_path)
            || is_server_metadata_path(path, &self.config.base_path)
        {
            return true;
        }
        matches!(
            self.route(path),
            "/authorize" | "/token" | "/register" | "/revoke"
        )
    }

    pub fn body_limit(&self, path: &str) -> i64 {
        if self.route(path) == "/register" {
            REGISTRATION_BODY_LIMIT
        } else {
            FORM_BODY_LIMIT
        }
    }

    /// Handles an OAuth HTTP request without blocking on remote metadata fetches.
    pub fn handle(&mut self, request: &Request) -> AuthOutcome {
        let p = &request.path;
        let is_get = request.method == "GET" || request.method == "HEAD";
        let not_allowed = |allow: &str| {
            let mut r = Response::text(405, "Method not allowed");
            r.headers.set("Allow", allow);
            AuthOutcome::Respond(r)
        };
        if is_resource_metadata_path(p, &self.config.base_path) {
            if !is_get {
                return not_allowed("GET, HEAD");
            }
            return AuthOutcome::Respond(self.protected_resource_metadata());
        }
        if is_server_metadata_path(p, &self.config.base_path) {
            if !is_get {
                return not_allowed("GET, HEAD");
            }
            return AuthOutcome::Respond(self.authorization_server_metadata());
        }
        match self.route(p) {
            "/authorize" => {
                if is_get {
                    AuthOutcome::Respond(self.authorize_get(request))
                } else if request.method == "POST" {
                    self.authorize_post(request)
                } else {
                    not_allowed("GET, HEAD, POST")
                }
            }
            "/token" => {
                if request.method != "POST" {
                    return not_allowed("POST");
                }
                AuthOutcome::Respond(self.token(request))
            }
            "/register" => {
                if request.method != "POST" {
                    return not_allowed("POST");
                }
                AuthOutcome::Respond(self.register_client(request))
            }
            "/revoke" => {
                if request.method != "POST" {
                    return not_allowed("POST");
                }
                AuthOutcome::Respond(self.revoke(request))
            }
            _ => AuthOutcome::Respond(Response::text(404, "Not found")),
        }
    }

    /// Convenience synchronous wrapper around [`Self::handle`] + [`Self::finish_metadata`].
    pub fn handle_with_fetcher(
        &mut self,
        request: &Request,
        fetcher: &mut dyn MetadataFetcher,
    ) -> Response {
        match self.handle(request) {
            AuthOutcome::Respond(r) => r,
            AuthOutcome::FetchMetadata {
                pending_id,
                url,
                lang,
            } => {
                let result = fetcher.fetch(&url);
                self.finish_metadata(&pending_id, result, &lang)
            }
        }
    }

    /// Completes a deferred [`AuthOutcome::FetchMetadata`] step.
    pub fn finish_metadata(
        &mut self,
        pending_id: &str,
        result: MetadataFetchResult,
        lang: &str,
    ) -> Response {
        let Some(pending) = self.pending.get(pending_id).cloned() else {
            return self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "This sign-in has expired. Start again from the app."
                ),
                400,
            );
        };
        let document = match result {
            Ok((doc, max_age)) => {
                let ttl = max_age.clamp(60, 86400);
                if self.metadata_cache.len() >= MAX_METADATA_CACHE {
                    self.metadata_cache.clear();
                }
                self.metadata_cache.insert(
                    pending.client_id.clone(),
                    CachedMetadata {
                        document: doc.clone(),
                        expires_ms: self.now_ms() + ttl * 1000,
                    },
                );
                doc
            }
            Err(why) => return self.refuse_metadata(pending_id, &pending.client_id, &why, lang),
        };
        self.apply_metadata(pending_id, &document, lang)
    }

    fn refuse_metadata(
        &mut self,
        pending_id: &str,
        client_id: &str,
        why: &str,
        lang: &str,
    ) -> Response {
        self.say(&format!("client metadata of {client_id} refused: {why}"));
        self.pending.remove(pending_id);
        let msg = tr!(
            "brulion::cli",
            "The app's description at %1 does not allow this sign-in: %2",
            client_id,
            why
        );
        self.error_page(lang, &msg, 400)
    }

    fn apply_metadata(&mut self, pending_id: &str, document: &Object, lang: &str) -> Response {
        let Some(pending) = self.pending.get(pending_id).cloned() else {
            return self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "This sign-in has expired. Start again from the app."
                ),
                400,
            );
        };
        if document.value("client_id").to_qstring() != pending.client_id {
            return self.refuse_metadata(
                pending_id,
                &pending.client_id,
                "its client_id is not its address",
                lang,
            );
        }
        let mut uris = Vec::new();
        for v in document.value("redirect_uris").items() {
            if let Some(s) = v.as_str()
                && is_allowed_redirect_uri(s)
            {
                uris.push(s.to_owned());
            }
        }
        if !uris
            .iter()
            .any(|u| redirect_matches(u, &pending.redirect_uri))
        {
            return self.refuse_metadata(
                pending_id,
                &pending.client_id,
                &format!(
                    "the return address {} is not among its redirect_uris",
                    pending.redirect_uri
                ),
                lang,
            );
        }
        let name = clean_name(&document.value("client_name").to_qstring());
        if let Some(slot) = self.pending.get_mut(pending_id) {
            if !name.is_empty() {
                slot.client_name = name;
            }
            slot.metadata_checked = true;
            let updated = slot.clone();
            return self.consent_page(&updated, lang);
        }
        self.error_page(
            lang,
            &tr!(
                "brulion::cli",
                "This sign-in has expired. Start again from the app."
            ),
            400,
        )
    }

    pub fn protected_resource_metadata(&self) -> Response {
        let mut o = Object::new();
        o.insert("resource", self.config.resource.as_str());
        o.insert(
            "authorization_servers",
            Value::Array(vec![Value::from(self.config.issuer.as_str())]),
        );
        o.insert("scopes_supported", string_array(&self.resource_scopes()));
        o.insert(
            "bearer_methods_supported",
            Value::Array(vec![Value::from("header")]),
        );
        o.insert("resource_name", "Brulion");
        o.insert("resource_documentation", DOCUMENTATION_URL);
        let mut r = Response::json(200, &o);
        r.headers.set("Cache-Control", "public, max-age=300");
        r.headers.set("Access-Control-Allow-Origin", "*");
        r
    }

    pub fn authorization_server_metadata(&self) -> Response {
        let base = &self.config.issuer;
        let mut scopes = self.resource_scopes();
        scopes.push("offline_access".to_owned());
        let mut o = Object::new();
        o.insert("issuer", base.as_str());
        o.insert("authorization_endpoint", format!("{base}/authorize"));
        o.insert("token_endpoint", format!("{base}/token"));
        o.insert("registration_endpoint", format!("{base}/register"));
        o.insert("revocation_endpoint", format!("{base}/revoke"));
        o.insert("scopes_supported", string_array(&scopes));
        o.insert(
            "response_types_supported",
            Value::Array(vec![Value::from("code")]),
        );
        o.insert(
            "response_modes_supported",
            Value::Array(vec![Value::from("query")]),
        );
        o.insert(
            "grant_types_supported",
            Value::Array(vec![
                Value::from("authorization_code"),
                Value::from("refresh_token"),
            ]),
        );
        o.insert(
            "token_endpoint_auth_methods_supported",
            Value::Array(vec![
                Value::from("none"),
                Value::from("client_secret_post"),
                Value::from("client_secret_basic"),
            ]),
        );
        o.insert(
            "revocation_endpoint_auth_methods_supported",
            Value::Array(vec![
                Value::from("none"),
                Value::from("client_secret_post"),
                Value::from("client_secret_basic"),
            ]),
        );
        o.insert(
            "code_challenge_methods_supported",
            Value::Array(vec![Value::from("S256")]),
        );
        o.insert("client_id_metadata_document_supported", true);
        o.insert("authorization_response_iss_parameter_supported", true);
        o.insert("service_documentation", DOCUMENTATION_URL);
        let mut r = Response::json(200, &o);
        r.headers.set("Cache-Control", "public, max-age=300");
        r.headers.set("Access-Control-Allow-Origin", "*");
        r
    }

    // ---- Dynamic client registration (RFC 7591) ----

    fn register_client(&mut self, request: &Request) -> Response {
        let t = self.now_ms();
        self.registrations_ms
            .retain(|&d| (t - d) <= REGISTRATION_WINDOW_SECONDS * 1000);
        if self.registrations_ms.len() >= MAX_REGISTRATIONS_PER_WINDOW {
            let mut r = oauth_error(
                429,
                "invalid_client_metadata",
                "Too many registrations; try again later",
            );
            r.headers.set("Retry-After", "60");
            return r;
        }
        if !is_json(request) {
            return oauth_error(
                400,
                "invalid_client_metadata",
                "The registration must be JSON",
            );
        }
        let meta = match parse(&request.body) {
            Ok(Value::Object(o)) => o,
            _ => {
                return oauth_error(
                    400,
                    "invalid_client_metadata",
                    "The registration is not a JSON object",
                );
            }
        };
        let uris = meta.value("redirect_uris");
        let Some(uri_list) = uris.as_array() else {
            return oauth_error(
                400,
                "invalid_redirect_uri",
                "redirect_uris: one to ten URIs",
            );
        };
        if uri_list.is_empty() || uri_list.len() > MAX_REDIRECT_URIS {
            return oauth_error(
                400,
                "invalid_redirect_uri",
                "redirect_uris: one to ten URIs",
            );
        }
        let mut client = Client::default();
        for v in uri_list {
            let Some(u) = v.as_str() else {
                return oauth_error(
                    400,
                    "invalid_redirect_uri",
                    "A redirect URI must be https, or http on a loopback address, with no fragment",
                );
            };
            if !is_allowed_redirect_uri(u) {
                return oauth_error(
                    400,
                    "invalid_redirect_uri",
                    "A redirect URI must be https, or http on a loopback address, with no fragment",
                );
            }
            if !client.redirect_uris.iter().any(|existing| existing == u) {
                client.redirect_uris.push(u.to_owned());
            }
        }
        let method_val = meta.value("token_endpoint_auth_method");
        let method = if method_val.is_undefined() || method_val.is_null() {
            "none".to_owned()
        } else {
            method_val.to_qstring()
        };
        if method != "none" && method != "client_secret_post" && method != "client_secret_basic" {
            return oauth_error(
                400,
                "invalid_client_metadata",
                "token_endpoint_auth_method: none, client_secret_post or client_secret_basic",
            );
        }
        if meta.contains_key("grant_types") {
            let has_code = meta
                .value("grant_types")
                .items()
                .iter()
                .any(|v| v.to_qstring() == "authorization_code");
            if !has_code {
                return oauth_error(
                    400,
                    "invalid_client_metadata",
                    "grant_types must include authorization_code",
                );
            }
        }
        if meta.contains_key("response_types") {
            let all_code = meta
                .value("response_types")
                .items()
                .iter()
                .all(|v| v.to_qstring() == "code");
            if !all_code {
                return oauth_error(400, "invalid_client_metadata", "response_types: only code");
            }
        }
        client.id = random_token("bcl_", 16);
        client.name = clean_name(&meta.value("client_name").to_qstring());
        client.auth_method = method.clone();
        let uri = meta.value("client_uri").to_qstring();
        if uri.starts_with("https://")
            && utf16_len(&uri) <= 512
            && Url::parse(&uri, ParsingMode::Strict).is_valid()
        {
            client.uri = uri;
        }
        client.software_id = clean_name(&meta.value("software_id").to_qstring());
        client.software_version = clean_name(&meta.value("software_version").to_qstring());
        client.created = Some(t);
        let mut secret = String::new();
        if method != "none" {
            secret = random_token("bcs_", 32);
            client.secret_hash = token_hash(&secret);
        }
        self.registrations_ms.push(t);
        self.new_clients.retain(|c| {
            c.created
                .is_some_and(|cr| (t - cr) <= NEW_CLIENT_TTL_SECONDS * 1000)
        });
        while self.new_clients.len() >= MAX_NEW_CLIENTS {
            self.new_clients.remove(0);
        }
        let log_label = if client.name.is_empty() {
            client.id.clone()
        } else {
            client.name.clone()
        };
        let mut out = Object::new();
        out.insert("client_id", client.id.as_str());
        out.insert("client_id_issued_at", t / 1000);
        out.insert("redirect_uris", string_array(&client.redirect_uris));
        out.insert(
            "grant_types",
            Value::Array(vec![
                Value::from("authorization_code"),
                Value::from("refresh_token"),
            ]),
        );
        out.insert("response_types", Value::Array(vec![Value::from("code")]));
        out.insert("token_endpoint_auth_method", method.as_str());
        if !client.name.is_empty() {
            out.insert("client_name", client.name.as_str());
        }
        if !client.uri.is_empty() {
            out.insert("client_uri", client.uri.as_str());
        }
        if !secret.is_empty() {
            out.insert("client_secret", secret.as_str());
            out.insert("client_secret_expires_at", 0_i64);
        }
        self.new_clients.push(client);
        self.say(&format!("registered a client: {log_label}"));
        let mut r = Response::json(201, &out);
        r.headers.set("Pragma", "no-cache");
        r
    }

    fn registered_client(&mut self, id: &str) -> Option<Client> {
        let _ = self.store.refresh();
        if let Some(c) = self.store.state().client(id) {
            return Some(c.clone());
        }
        let t = self.now_ms();
        self.new_clients
            .iter()
            .find(|c| {
                c.id == id
                    && c.created
                        .is_some_and(|cr| (t - cr) <= NEW_CLIENT_TTL_SECONDS * 1000)
            })
            .cloned()
    }

    fn password_hash(&mut self) -> String {
        if !self.config.password_hash.is_empty() {
            return self.config.password_hash.clone();
        }
        let _ = self.store.refresh();
        self.store.state().password.clone()
    }

    // ---- Authorization endpoint ----

    fn prune_pending(&mut self) {
        let t = self.now_ms();
        let ttl_ms = self.config.pending_ttl_seconds * 1000;
        self.pending.retain(|_, p| (t - p.created_ms) <= ttl_ms);
        while self.pending.len() >= MAX_PENDING {
            let oldest = self
                .pending
                .iter()
                .min_by_key(|(_, p)| p.created_ms)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                self.pending.remove(&k);
            } else {
                break;
            }
        }
    }

    fn authorize_get(&mut self, request: &Request) -> Response {
        let lang = preferred_language(request);
        let Some(params) = single_valued(request.query.as_bytes()) else {
            return self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "The sign-in address is malformed or gives a parameter twice."
                ),
                400,
            );
        };
        let get = |k: &str| params.get(k).cloned().unwrap_or_default();
        let scope_raw = get("scope");
        let scopes: Vec<&str> = scope_raw.split(' ').filter(|s| !s.is_empty()).collect();
        let raw_redirect_uri = get("redirect_uri");
        let mut pending = Pending {
            id: String::new(),
            csrf: String::new(),
            created_ms: 0,
            client_id: get("client_id"),
            redirect_uri_bound: !raw_redirect_uri.is_empty(),
            redirect_uri: raw_redirect_uri,
            state: get("state"),
            challenge: get("code_challenge"),
            resource: get("resource"),
            asked_write: scopes.is_empty() || scopes.contains(&SCOPE_WRITE),
            metadata_client: false,
            metadata_checked: false,
            client_name: String::new(),
            signed_in: false,
            failures: 0,
        };
        if pending.client_id.is_empty() {
            return self.error_page(
                lang,
                &tr!("brulion::cli", "The sign-in address names no app."),
                400,
            );
        }
        pending.metadata_client = is_metadata_client_id(&pending.client_id);
        if pending.metadata_client {
            if !is_allowed_redirect_uri(&pending.redirect_uri) {
                return self.error_page(
                    lang,
                    &tr!(
                        "brulion::cli",
                        "The app's return address is missing or not allowed."
                    ),
                    400,
                );
            }
            pending.client_name = Url::new(&pending.client_id).host();
        } else {
            let Some(client) = self.registered_client(&pending.client_id) else {
                return self.error_page(
                    lang,
                    &tr!(
                        "brulion::cli",
                        "This app is not registered here (any more). Remove the connector in the app and add it again."
                    ),
                    400,
                );
            };
            if pending.redirect_uri.is_empty() && client.redirect_uris.len() == 1 {
                pending.redirect_uri = client.redirect_uris[0].clone();
            }
            if !client
                .redirect_uris
                .iter()
                .any(|u| redirect_matches(u, &pending.redirect_uri))
            {
                return self.error_page(
                    lang,
                    &tr!(
                        "brulion::cli",
                        "The app's return address is not the one it registered."
                    ),
                    400,
                );
            }
            pending.client_name = client.name;
        }
        let fail = |this: &Self, pending: &Pending, error: &str, desc: &str| {
            if pending.metadata_client {
                this.error_page(lang, desc, 400)
            } else {
                this.redirect_error(pending, error, desc)
            }
        };
        if get("response_type") != "code" {
            return fail(
                self,
                &pending,
                "unsupported_response_type",
                "Only response_type=code is supported",
            );
        }
        if !is_pkce_challenge(&pending.challenge) {
            return fail(
                self,
                &pending,
                "invalid_request",
                "A PKCE code_challenge (S256) is required",
            );
        }
        if get("code_challenge_method") != "S256" {
            return fail(
                self,
                &pending,
                "invalid_request",
                "code_challenge_method must be S256",
            );
        }
        if !pending.resource.is_empty() && !same_resource(&pending.resource, &self.config.resource)
        {
            let desc = format!(
                "The resource is not this server's MCP endpoint ({})",
                self.config.resource
            );
            return fail(self, &pending, "invalid_target", &desc);
        }
        if self.password_hash().is_empty() {
            return self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "No password is set for this server: run brulion-cli mcp password on it first."
                ),
                503,
            );
        }
        self.prune_pending();
        pending.id = random_token("", 24);
        pending.csrf = random_token("", 24);
        pending.created_ms = self.now_ms();
        let resp = self.sign_in_page(&pending, lang, "");
        self.pending.insert(pending.id.clone(), pending);
        resp
    }

    fn authorize_post(&mut self, request: &Request) -> AuthOutcome {
        let lang = preferred_language(request);
        let origin = request.headers.value("Origin");
        if !origin.is_empty()
            && origin != "null"
            && !origin.eq_ignore_ascii_case(&origin_of(&Url::new(&self.config.issuer)))
        {
            return AuthOutcome::Respond(self.error_page(
                lang,
                &tr!("brulion::cli", "This form came from another site."),
                403,
            ));
        }
        let form = if is_form(request) {
            single_valued(&request.body)
        } else {
            None
        };
        let Some(form) = form else {
            return AuthOutcome::Respond(self.error_page(
                lang,
                &tr!("brulion::cli", "The form is malformed."),
                400,
            ));
        };
        self.prune_pending();
        let req_id = form.get("request").cloned().unwrap_or_default();
        let Some(pending) = self.pending.get(&req_id).cloned() else {
            return AuthOutcome::Respond(self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "This sign-in has expired. Start again from the app."
                ),
                400,
            ));
        };
        let csrf = form.get("csrf").map(String::as_str).unwrap_or("");
        if !constant_time_equals(csrf.as_bytes(), pending.csrf.as_bytes()) {
            return AuthOutcome::Respond(self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "The form is no longer valid. Start again from the app."
                ),
                403,
            ));
        }
        let action = form.get("action").map(String::as_str).unwrap_or("");
        if action == "signin" {
            if pending.signed_in {
                return self.after_sign_in(&pending.id, lang);
            }
            let password = form.get("password").map(String::as_str).unwrap_or("");
            return self.sign_in(&pending.id, password, lang);
        }
        if (action == "allow" || action == "deny") && pending.signed_in && pending.metadata_checked
        {
            let write = form.get("write").map(String::as_str) == Some("on");
            return AuthOutcome::Respond(self.decide(&pending, action == "allow", write));
        }
        AuthOutcome::Respond(self.sign_in_page(&pending, lang, ""))
    }

    fn sign_in_delay(&self) -> i64 {
        let t = self.now_ms();
        let mut count = 0_i64;
        let mut last = i64::MIN;
        for &d in &self.failures_ms {
            if (t - d) / 1000 <= FAILURE_WINDOW_SECONDS {
                count += 1;
                if d > last {
                    last = d;
                }
            }
        }
        if count < FREE_FAILURES {
            return 0;
        }
        let shift = (count - FREE_FAILURES).min(12) as u32;
        let delay = (1_i64 << shift).min(MAX_DELAY_SECONDS);
        let since = (t - last) / 1000;
        (delay - since).max(0)
    }

    fn sign_in(&mut self, pending_id: &str, password: &str, lang: &str) -> AuthOutcome {
        let Some(pending) = self.pending.get(pending_id).cloned() else {
            return AuthOutcome::Respond(self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "This sign-in has expired. Start again from the app."
                ),
                400,
            ));
        };
        let wait = self.sign_in_delay();
        if wait > 0 {
            let msg = tr!(
                "brulion::cli",
                "Too many wrong passwords. Try again in %1 s.",
                wait
            );
            return AuthOutcome::Respond(self.sign_in_page(&pending, lang, &msg));
        }
        let hash = self.password_hash();
        if hash.is_empty() {
            return AuthOutcome::Respond(self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "No password is set for this server: run brulion-cli mcp password on it first."
                ),
                503,
            ));
        }
        if password.is_empty() || utf16_len(password) > 1024 {
            return AuthOutcome::Respond(self.sign_in_page(&pending, lang, ""));
        }
        let right = verify_password(&hash, password);
        if !right {
            let t = self.now_ms();
            self.failures_ms.push(t);
            while self.failures_ms.len() > 64 {
                self.failures_ms.remove(0);
            }
            self.say(&format!(
                "wrong password at sign-in ({})",
                pending.client_name
            ));
            let failures = {
                let slot = self.pending.get_mut(pending_id).expect("present");
                slot.failures += 1;
                slot.failures
            };
            if failures >= MAX_FAILURES_PER_SIGN_IN {
                self.pending.remove(pending_id);
                return AuthOutcome::Respond(self.error_page(
                    lang,
                    &tr!(
                        "brulion::cli",
                        "Too many wrong passwords. Start again from the app."
                    ),
                    403,
                ));
            }
            let updated = self.pending.get(pending_id).cloned().unwrap_or(pending);
            return AuthOutcome::Respond(self.sign_in_page(
                &updated,
                lang,
                &tr!("brulion::cli", "Wrong password."),
            ));
        }
        self.failures_ms.clear();
        if let Some(slot) = self.pending.get_mut(pending_id) {
            slot.signed_in = true;
            slot.csrf = random_token("", 24);
        }
        self.after_sign_in(pending_id, lang)
    }

    fn after_sign_in(&mut self, pending_id: &str, lang: &str) -> AuthOutcome {
        let Some(pending) = self.pending.get(pending_id).cloned() else {
            return AuthOutcome::Respond(self.error_page(
                lang,
                &tr!(
                    "brulion::cli",
                    "This sign-in has expired. Start again from the app."
                ),
                400,
            ));
        };
        if !pending.metadata_client {
            if let Some(slot) = self.pending.get_mut(pending_id) {
                slot.metadata_checked = true;
            }
            return AuthOutcome::Respond(self.consent_page(&pending, lang));
        }
        if pending.metadata_checked {
            return AuthOutcome::Respond(self.consent_page(&pending, lang));
        }
        let t = self.now_ms();
        if let Some(cached) = self.metadata_cache.get(&pending.client_id).cloned()
            && cached.expires_ms > t
        {
            return AuthOutcome::Respond(self.apply_metadata(pending_id, &cached.document, lang));
        }
        AuthOutcome::FetchMetadata {
            pending_id: pending_id.to_owned(),
            url: Box::new(Url::parse(&pending.client_id, ParsingMode::Strict)),
            lang: lang.to_owned(),
        }
    }

    fn decide(&mut self, pending: &Pending, allow: bool, write: bool) -> Response {
        self.pending.remove(&pending.id);
        if !allow {
            self.say(&format!("refused {}", pending.client_name));
            return self.redirect_error(
                pending,
                "access_denied",
                "The owner did not allow the connection",
            );
        }
        let mut scopes = vec![SCOPE_READ.to_owned()];
        if write && self.config.allow_write && pending.asked_write {
            scopes.push(SCOPE_WRITE.to_owned());
        }
        let t = self.now_ms();
        self.codes
            .retain(|_, c| c.expires_ms.saturating_add(600_000) > t);
        let code = AuthCode {
            client_id: pending.client_id.clone(),
            client_name: pending.client_name.clone(),
            client_kind: if pending.metadata_client {
                "metadata".to_owned()
            } else {
                "registered".to_owned()
            },
            redirect_uri: pending.redirect_uri.clone(),
            redirect_uri_bound: pending.redirect_uri_bound,
            challenge: pending.challenge.clone(),
            resource: self.config.resource.clone(),
            scopes: scopes.clone(),
            expires_ms: t + self.config.code_ttl_seconds * 1000,
            used: false,
            grant_id: String::new(),
        };
        let value = random_token("bac_", 32);
        self.codes.insert(token_hash(&value), code);
        self.say(&format!(
            "allowed {} ({})",
            pending.client_name,
            scopes.join(" ")
        ));
        let mut params = vec![("code".to_owned(), value)];
        if !pending.state.is_empty() {
            params.push(("state".to_owned(), pending.state.clone()));
        }
        params.push(("iss".to_owned(), self.config.issuer.clone()));
        self.redirect(&pending.redirect_uri, &params)
    }

    fn redirect(&self, redirect_uri: &str, params: &[(String, String)]) -> Response {
        let mut location = redirect_uri.to_owned();
        location.push(if redirect_uri.contains('?') { '&' } else { '?' });
        for (i, (k, v)) in params.iter().enumerate() {
            if i > 0 {
                location.push('&');
            }
            location.push_str(&form_encode(k));
            location.push('=');
            location.push_str(&form_encode(v));
        }
        let mut r = Response::empty(303);
        r.headers.set("Location", location);
        r.headers.set("Referrer-Policy", "no-referrer");
        r
    }

    fn redirect_error(&self, pending: &Pending, error: &str, description: &str) -> Response {
        let mut params = vec![
            ("error".to_owned(), error.to_owned()),
            ("error_description".to_owned(), description.to_owned()),
        ];
        if !pending.state.is_empty() {
            params.push(("state".to_owned(), pending.state.clone()));
        }
        params.push(("iss".to_owned(), self.config.issuer.clone()));
        self.redirect(&pending.redirect_uri, &params)
    }

    // ---- Token endpoint ----

    fn authenticate_client(
        &mut self,
        request: &Request,
        form: &HashMap<String, String>,
    ) -> Result<String, Response> {
        let auth = request.headers.value("Authorization");
        // Compare bytes: the value may hold non-ASCII (obs-text) where byte 6 is no char boundary.
        let basic = auth
            .as_bytes()
            .get(..6)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"Basic "));
        let mut basic_id = String::new();
        let mut basic_secret = String::new();
        if basic {
            // The first 6 bytes are ASCII, so byte 6 is a char boundary.
            let decoded = base64::decode_strict(auth[6..].trim().as_bytes());
            let parsed = decoded.and_then(|bytes| {
                let colon = bytes.iter().position(|&b| b == b':')?;
                let mut left_form = b"x=".to_vec();
                left_form.extend_from_slice(&bytes[..colon]);
                let mut right_form = b"x=".to_vec();
                right_form.extend_from_slice(&bytes[colon + 1..]);
                let id_pairs = parse_form(&left_form)?;
                let sec_pairs = parse_form(&right_form)?;
                Some((id_pairs.first()?.1.clone(), sec_pairs.first()?.1.clone()))
            });
            let Some((id, secret)) = parsed else {
                let mut r = oauth_error(401, "invalid_client", "Malformed Basic authentication");
                r.headers.set("WWW-Authenticate", "Basic realm=\"brulion\"");
                return Err(r);
            };
            basic_id = id;
            basic_secret = secret;
        }
        let form_id = form.get("client_id").cloned().unwrap_or_default();
        if basic
            && (form.contains_key("client_secret") || (!form_id.is_empty() && form_id != basic_id))
        {
            return Err(oauth_error(
                400,
                "invalid_request",
                "More than one way of client authentication",
            ));
        }
        let id = if basic { basic_id } else { form_id };
        if id.is_empty() {
            return Err(oauth_error(401, "invalid_client", "client_id is missing"));
        }
        if is_metadata_client_id(&id) {
            return Ok(id);
        }
        let Some(client) = self.registered_client(&id) else {
            return Err(oauth_error(401, "invalid_client", "Unknown client"));
        };
        if client.secret_hash.is_empty() {
            return Ok(id);
        }
        let secret = if basic {
            basic_secret
        } else {
            form.get("client_secret").cloned().unwrap_or_default()
        };
        if secret.is_empty()
            || !constant_time_equals(
                token_hash(&secret).as_bytes(),
                client.secret_hash.as_bytes(),
            )
        {
            let mut r = oauth_error(401, "invalid_client", "Wrong client credentials");
            if basic {
                r.headers.set("WWW-Authenticate", "Basic realm=\"brulion\"");
            }
            return Err(r);
        }
        Ok(id)
    }

    fn token(&mut self, request: &Request) -> Response {
        if !is_form(request) {
            return oauth_error(
                400,
                "invalid_request",
                "The token request must be application/x-www-form-urlencoded",
            );
        }
        let Some(form) = single_valued(&request.body) else {
            return oauth_error(
                400,
                "invalid_request",
                "Malformed form, or a parameter given twice",
            );
        };
        let client_id = match self.authenticate_client(request, &form) {
            Ok(id) => id,
            Err(resp) => return resp,
        };
        match form.get("grant_type").map(String::as_str) {
            Some("authorization_code") => self.token_from_code(&form, &client_id),
            Some("refresh_token") => self.token_from_refresh(&form, &client_id),
            _ => oauth_error(
                400,
                "unsupported_grant_type",
                "grant_type: authorization_code or refresh_token",
            ),
        }
    }

    fn token_from_code(&mut self, form: &HashMap<String, String>, client_id: &str) -> Response {
        let value = form.get("code").map(String::as_str).unwrap_or("");
        if value.is_empty() {
            return oauth_error(400, "invalid_request", "code is missing");
        }
        let hash = token_hash(value);
        let t = self.now_ms();
        let Some(code) = self.codes.get(&hash).cloned() else {
            return oauth_error(400, "invalid_grant", "Unknown or expired code");
        };
        if code.used {
            let grant_id = code.grant_id;
            self.codes.remove(&hash);
            let _ = self.store.update(|s| {
                let before = s.grants.len();
                s.grants.retain(|g| g.id != grant_id);
                s.grants.len() != before
            });
            self.say("a code was used twice: its connection is revoked");
            return oauth_error(400, "invalid_grant", "The code was already used");
        }
        if code.expires_ms <= t {
            self.codes.remove(&hash);
            return oauth_error(400, "invalid_grant", "The code expired");
        }
        if code.client_id != client_id {
            return oauth_error(
                400,
                "invalid_grant",
                "The code was issued to another client",
            );
        }
        let redirect_uri = form.get("redirect_uri").map(String::as_str).unwrap_or("");
        if code.redirect_uri_bound {
            if redirect_uri.is_empty() {
                return oauth_error(
                    400,
                    "invalid_grant",
                    "redirect_uri is required when it was included in the authorization request",
                );
            }
            if redirect_uri != code.redirect_uri {
                return oauth_error(
                    400,
                    "invalid_grant",
                    "redirect_uri differs from the authorization request's",
                );
            }
        } else if !redirect_uri.is_empty() && redirect_uri != code.redirect_uri {
            return oauth_error(
                400,
                "invalid_grant",
                "redirect_uri differs from the authorization request's",
            );
        }
        let verifier = form.get("code_verifier").map(String::as_str).unwrap_or("");
        if !pkce_matches(verifier, &code.challenge) {
            return oauth_error(
                400,
                "invalid_grant",
                "The PKCE code_verifier does not match",
            );
        }
        let resource = form.get("resource").map(String::as_str).unwrap_or("");
        if !resource.is_empty() && !same_resource(resource, &code.resource) {
            return oauth_error(
                400,
                "invalid_target",
                "The resource is not this server's MCP endpoint",
            );
        }
        if let Some(slot) = self.codes.get_mut(&hash) {
            slot.used = true;
        }

        let access = random_token("bat_", 32);
        let refresh = random_token("brt_", 32);
        let grant = Grant {
            id: random_token("bgr_", 12),
            client_id: client_id.to_owned(),
            client_name: code.client_name.clone(),
            client_kind: code.client_kind.clone(),
            redirect_uri: code.redirect_uri.clone(),
            scopes: code.scopes.clone(),
            resource: code.resource.clone(),
            created: Some(t),
            last_used: Some(t),
            refreshed: Some(t),
            access: vec![Token {
                hash: token_hash(&access),
                expires: Some(t + self.config.access_ttl_seconds * 1000),
            }],
            refresh: Token {
                hash: token_hash(&refresh),
                expires: Some(t + self.config.refresh_ttl_seconds * 1000),
            },
            previous: Token::default(),
            previous_rotated: None,
            retired: Vec::new(),
        };
        let new_client = if code.client_kind == "registered" {
            self.new_clients.iter().find(|c| c.id == client_id).cloned()
        } else {
            None
        };
        let max_grants = self.config.max_grants;
        let grant_id = grant.id.clone();
        let grant_name = grant.client_name.clone();
        let grant_scopes = grant.scopes.clone();
        let new_client_id = new_client.as_ref().map(|c| c.id.clone());
        let written = self.store.update(|s: &mut State| {
            s.prune(t);
            if let Some(nc) = new_client
                && s.client(&nc.id).is_none()
            {
                s.clients.push(nc);
            }
            while s.grants.len() >= max_grants {
                if let Some((idx, _)) = s
                    .grants
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, g)| g.last_used.unwrap_or(i64::MIN))
                {
                    s.grants.remove(idx);
                } else {
                    break;
                }
            }
            s.grants.push(grant);
            true
        });
        if let Err(err) = written {
            self.say(&format!("cannot write the state file: {err}"));
            return oauth_error(500, "server_error", "The server cannot save the connection");
        }
        if let Some(id) = new_client_id {
            self.new_clients.retain(|c| c.id != id);
        }
        if let Some(slot) = self.codes.get_mut(&hash) {
            slot.grant_id = grant_id;
        }
        self.say(&format!(
            "connected {grant_name} ({})",
            grant_scopes.join(" ")
        ));
        token_response(
            &access,
            self.config.access_ttl_seconds,
            &refresh,
            &grant_scopes,
        )
    }

    fn token_from_refresh(&mut self, form: &HashMap<String, String>, client_id: &str) -> Response {
        let presented = form.get("refresh_token").map(String::as_str).unwrap_or("");
        if presented.is_empty() {
            return oauth_error(400, "invalid_request", "refresh_token is missing");
        }
        let hash = token_hash(presented);
        let t = self.now_ms();
        let asked: Vec<String> = form
            .get("scope")
            .map(|s| {
                s.split(' ')
                    .filter(|p| !p.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let resource = form.get("resource").cloned().unwrap_or_default();

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum RefreshOutcome {
            NotFound,
            Reused,
            Expired,
            WrongClient,
            BadScope,
            BadResource,
            Rotated,
        }

        let mut outcome = RefreshOutcome::NotFound;
        let mut access = String::new();
        let mut refresh = String::new();
        let mut scopes = Vec::new();
        let mut client_name = String::new();
        let access_ttl = self.config.access_ttl_seconds;
        let refresh_ttl = self.config.refresh_ttl_seconds;
        let grace = self.config.refresh_grace_seconds;
        let our_resource = self.config.resource.clone();

        let update_res = self.store.update(|s: &mut State| {
            for i in 0..s.grants.len() {
                let current =
                    constant_time_equals(s.grants[i].refresh.hash.as_bytes(), hash.as_bytes());
                let previous = !s.grants[i].previous.hash.is_empty()
                    && constant_time_equals(s.grants[i].previous.hash.as_bytes(), hash.as_bytes());
                let retired = s.grants[i]
                    .retired
                    .iter()
                    .any(|r| constant_time_equals(r.hash.as_bytes(), hash.as_bytes()));
                if !current && !previous && !retired {
                    continue;
                }
                client_name = s.grants[i].client_name.clone();
                let within_grace = previous
                    && s.grants[i]
                        .previous_rotated
                        .is_some_and(|rot| (t - rot) <= grace * 1000);
                if retired || (previous && !within_grace) {
                    s.grants.remove(i);
                    outcome = RefreshOutcome::Reused;
                    return true;
                }
                if s.grants[i].client_id != client_id {
                    outcome = RefreshOutcome::WrongClient;
                    return false;
                }
                if current && s.grants[i].refresh.expires.is_none_or(|exp| exp <= t) {
                    s.grants.remove(i);
                    outcome = RefreshOutcome::Expired;
                    return true;
                }
                for scope in &asked {
                    if scope != "offline_access" && !s.grants[i].scopes.contains(scope) {
                        outcome = RefreshOutcome::BadScope;
                        return false;
                    }
                }
                if !resource.is_empty() && !same_resource(&resource, &our_resource) {
                    outcome = RefreshOutcome::BadResource;
                    return false;
                }
                let g = &mut s.grants[i];
                if current {
                    if !g.previous.hash.is_empty() {
                        g.retired.push(g.previous.clone());
                    }
                    g.previous = g.refresh.clone();
                    g.previous_rotated = Some(t);
                } else {
                    g.retired.push(g.refresh.clone());
                }
                access = random_token("bat_", 32);
                refresh = random_token("brt_", 32);
                g.refresh = Token {
                    hash: token_hash(&refresh),
                    expires: Some(t + refresh_ttl * 1000),
                };
                g.access.push(Token {
                    hash: token_hash(&access),
                    expires: Some(t + access_ttl * 1000),
                });
                while g.access.len() > MAX_ACCESS_TOKENS_PER_GRANT {
                    g.access.remove(0);
                }
                g.refreshed = Some(t);
                g.last_used = Some(t);
                scopes = g.scopes.clone();
                s.prune(t);
                outcome = RefreshOutcome::Rotated;
                return true;
            }
            false
        });
        if let Err(err) = update_res {
            self.say(&format!("cannot write the state file: {err}"));
            return oauth_error(500, "server_error", "The server cannot save the connection");
        }
        match outcome {
            RefreshOutcome::Rotated => token_response(&access, access_ttl, &refresh, &scopes),
            RefreshOutcome::Reused => {
                self.say(&format!(
                    "a replaced refresh token was used again: the connection of {client_name} is revoked"
                ));
                oauth_error(
                    400,
                    "invalid_grant",
                    "The refresh token was already used: the connection is revoked",
                )
            }
            RefreshOutcome::Expired => {
                oauth_error(400, "invalid_grant", "The refresh token expired")
            }
            RefreshOutcome::WrongClient => oauth_error(
                400,
                "invalid_grant",
                "The refresh token belongs to another client",
            ),
            RefreshOutcome::BadScope => {
                oauth_error(400, "invalid_scope", "More scopes than were granted")
            }
            RefreshOutcome::BadResource => oauth_error(
                400,
                "invalid_target",
                "The resource is not this server's MCP endpoint",
            ),
            RefreshOutcome::NotFound => oauth_error(
                400,
                "invalid_grant",
                "Unknown, expired or revoked refresh token",
            ),
        }
    }

    // ---- Revocation (RFC 7009) ----

    fn revoke(&mut self, request: &Request) -> Response {
        if !is_form(request) {
            return oauth_error(
                400,
                "invalid_request",
                "The request must be application/x-www-form-urlencoded",
            );
        }
        let Some(form) = single_valued(&request.body) else {
            return oauth_error(
                400,
                "invalid_request",
                "Malformed form, or a parameter given twice",
            );
        };
        let client_id = match self.authenticate_client(request, &form) {
            Ok(id) => id,
            Err(resp) => return resp,
        };
        let token = form.get("token").map(String::as_str).unwrap_or("");
        let hash = token_hash(token);
        let mut revoked = String::new();
        let _ = self.store.update(|s: &mut State| {
            let before = s.grants.len();
            s.grants.retain(|g| {
                if g.client_id != client_id {
                    return true;
                }
                let same = |t: &Token| {
                    !t.hash.is_empty() && constant_time_equals(t.hash.as_bytes(), hash.as_bytes())
                };
                let matched = same(&g.refresh)
                    || same(&g.previous)
                    || g.access.iter().any(same)
                    || g.retired.iter().any(same);
                if matched {
                    revoked = g.client_name.clone();
                }
                !matched
            });
            s.grants.len() != before
        });
        if !revoked.is_empty() {
            self.say(&format!("{revoked} ended its connection"));
        }
        Response::empty(200)
    }

    // ---- Bearer verification ----

    pub fn unauthorized(&self, error: &str, description: &str) -> Response {
        let mut challenge = format!(
            "Bearer resource_metadata=\"{}\", scope=\"{}\"",
            self.resource_metadata_url(),
            self.resource_scopes().join(" ")
        );
        if !error.is_empty() {
            let d = description.replace(['"', '\\'], "");
            challenge.push_str(&format!(", error=\"{error}\", error_description=\"{d}\""));
        }
        let mut o = Object::new();
        o.insert(
            "error",
            if error.is_empty() {
                "unauthorized"
            } else {
                error
            },
        );
        o.insert(
            "error_description",
            if description.is_empty() {
                "Sign in: an access token is required"
            } else {
                description
            },
        );
        let mut r = Response::json(401, &o);
        r.headers.set("WWW-Authenticate", challenge);
        r
    }

    pub fn insufficient_scope(&self, description: &str) -> Response {
        let d = description.replace(['"', '\\'], "");
        let mut o = Object::new();
        o.insert("error", "insufficient_scope");
        o.insert("error_description", d.as_str());
        let mut r = Response::json(403, &o);
        r.headers.set(
            "WWW-Authenticate",
            format!(
                "Bearer error=\"insufficient_scope\", scope=\"{}\", resource_metadata=\"{}\", error_description=\"{d}\"",
                self.resource_scopes().join(" "),
                self.resource_metadata_url()
            ),
        );
        r
    }

    /// Validates the Bearer token on an MCP request.
    pub fn authenticate(&mut self, request: &Request) -> Result<Access, Response> {
        let count = request.headers.count("Authorization");
        if count == 0 {
            return Err(self.unauthorized("", ""));
        }
        let raw = request.headers.value_bytes("Authorization");
        let space = raw.iter().position(|&b| b == b' ');
        let (scheme, token_bytes) = match space {
            Some(i) => (&raw[..i], raw[i + 1..].trim_ascii()),
            None => (raw, &[][..]),
        };
        let token68 = !token_bytes.is_empty()
            && token_bytes
                .iter()
                .all(|&b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b));
        if count > 1
            || !scheme.eq_ignore_ascii_case(b"Bearer")
            || !token68
            || token_bytes.len() > 512
        {
            return Err(self.unauthorized("invalid_token", "Malformed Authorization header"));
        }
        if let Err(err) = self.store.refresh() {
            self.say(&format!("cannot read the state file: {err}"));
        }
        let presented = std::str::from_utf8(token_bytes).unwrap_or("");
        let t = self.now_ms();
        let hash = token_hash(presented);
        let Some(grant) = self.store.grant_by_access_token(presented).cloned() else {
            return Err(
                self.unauthorized("invalid_token", "The access token is unknown or revoked")
            );
        };
        let Some(live) = grant
            .access
            .iter()
            .find(|a| constant_time_equals(a.hash.as_bytes(), hash.as_bytes()))
        else {
            return Err(
                self.unauthorized("invalid_token", "The access token is unknown or revoked")
            );
        };
        if live.expires.is_none_or(|exp| exp <= t) {
            return Err(self.unauthorized("invalid_token", "The access token expired"));
        }
        if !same_resource(&grant.resource, &self.config.resource) {
            return Err(
                self.unauthorized("invalid_token", "The access token is for another resource")
            );
        }
        self.last_used.insert(grant.id.clone(), t);
        let can_write = grant.can_write() && self.config.allow_write;
        Ok(Access {
            grant_id: grant.id,
            client_name: grant.client_name,
            can_write,
        })
    }

    /// Persists buffered `lastUsed` timestamps to disk.
    pub fn flush_last_used(&mut self) {
        if self.last_used.is_empty() {
            return;
        }
        let used = std::mem::take(&mut self.last_used);
        let _ = self.store.update(|s: &mut State| {
            let mut changed = false;
            for g in &mut s.grants {
                if let Some(&ts) = used.get(&g.id)
                    && g.last_used.is_none_or(|prev| ts > prev)
                {
                    g.last_used = Some(ts);
                    changed = true;
                }
            }
            changed
        });
    }

    // ---- HTML pages ----

    fn page(
        &self,
        lang: &str,
        title: &str,
        body: &str,
        form_target: &str,
        status: u16,
    ) -> Response {
        const STYLE: &str = "\n:root{color-scheme:light dark;--bg:#f4f1ea;--card:#fffdf8;--fg:#1d1b18;--muted:#625d55;--line:#ddd6c8;--accent:#c4422f;--on-accent:#fff;--warn:#7a4f00;--warn-bg:#fdf0cf;--err:#9e1c12;--err-bg:#fbe4e1}\n@media (prefers-color-scheme:dark){:root{--bg:#000;--card:#141414;--fg:#ece9e4;--muted:#a8a29a;--line:#2e2c2a;--accent:#ff7a66;--on-accent:#2b0a05;--warn:#f2b33d;--warn-bg:#2b2310;--err:#ff8a7d;--err-bg:#2e1512}}\n*{box-sizing:border-box}\nbody{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px 16px;background:var(--bg);color:var(--fg);font:16px/1.5 system-ui,-apple-system,\"Segoe UI\",Roboto,\"Noto Sans\",sans-serif}\nmain{width:100%;max-width:27rem;background:var(--card);border:1px solid var(--line);border-radius:14px;padding:28px 24px}\n.brand{margin:0 0 6px;font-size:13px;font-weight:700;letter-spacing:.08em;text-transform:uppercase;color:var(--accent)}\nh1{margin:0 0 14px;font-size:22px;line-height:1.3}\np{margin:0 0 12px}\n.muted{color:var(--muted);font-size:14px}\n.box{border:1px solid var(--line);border-radius:10px;padding:12px 14px;margin:0 0 16px}\n.box p:last-child{margin:0}\n.host{font-size:18px;font-weight:700;word-break:break-all}\n.warn,.err{border-radius:10px;padding:10px 12px;font-size:14px;margin:0 0 16px}\n.warn{background:var(--warn-bg);color:var(--warn)}\n.err{background:var(--err-bg);color:var(--err)}\nlabel{display:block;font-weight:600;margin:0 0 6px}\ninput[type=password]{width:100%;font:inherit;padding:10px 12px;border-radius:8px;border:1px solid var(--line);background:transparent;color:inherit}\ninput[type=password]:focus{outline:2px solid var(--accent);outline-offset:1px}\n.check{display:flex;gap:10px;align-items:flex-start;font-weight:400;margin:0 0 12px}\n.check input{margin-top:5px;accent-color:var(--accent)}\n.actions{display:flex;gap:10px;flex-wrap:wrap;margin-top:20px}\nbutton{font:inherit;font-weight:600;padding:10px 18px;border-radius:8px;border:1px solid var(--line);background:transparent;color:inherit;cursor:pointer}\nbutton.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent)}\ncode{font-size:13px;overflow-wrap:anywhere}\n";
        let html = format!(
            "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex\"><title>{} · Brulion</title><style>{STYLE}</style></head><body><main><p class=\"brand\">Brulion</p><h1>{}</h1>{body}</main></body></html>\n",
            html_escape(title),
            html_escape(title)
        );
        let mut r = Response::html(status, html);
        let form_action = if form_target.is_empty() {
            "'self'".to_owned()
        } else {
            format!("'self' {form_target}")
        };
        r.headers.set(
            "Content-Security-Policy",
            format!(
                "default-src 'none'; style-src 'unsafe-inline'; form-action {form_action}; frame-ancestors 'none'; base-uri 'none'"
            ),
        );
        r.headers.set("X-Frame-Options", "DENY");
        r.headers.set("Referrer-Policy", "same-origin");
        r.headers.set("Cache-Control", "no-store");
        r.headers.set("Pragma", "no-cache");
        r
    }

    fn error_page(&self, lang: &str, message: &str, status: u16) -> Response {
        let title = tr!("brulion::cli", "The connection cannot be made");
        let close = tr!("brulion::cli", "You can close this page.");
        let body = format!(
            "<p class=\"err\">{}</p><p class=\"muted\">{}</p>",
            html_escape(message),
            html_escape(&close)
        );
        self.page(lang, &title, &body, "", status)
    }

    fn client_identity(&self, pending: &Pending) -> String {
        if pending.metadata_client {
            let host = Url::new(&pending.client_id).host();
            tr!("brulion::cli", "described at %1", host)
        } else {
            tr!("brulion::cli", "a name the app gave itself")
        }
    }

    fn sign_in_page(&self, pending: &Pending, lang: &str, error: &str) -> Response {
        let name = if pending.client_name.is_empty() {
            tr!("brulion::cli", "An app without a name")
        } else {
            pending.client_name.clone()
        };
        let strong_name = format!("<strong>{}</strong>", html_escape(&name));
        let nb = html_escape(&self.config.notebook_name);
        let host = html_escape(&Url::new(&self.config.issuer).host());
        let intro = tr!(
            "brulion::cli",
            "%1 asks for access to the notebook “%2” on %3.",
            strong_name,
            nb,
            host
        );
        let mut body = format!("<p>{intro}</p>");
        if !error.is_empty() {
            body.push_str(&format!(
                "<p class=\"err\" role=\"alert\">{}</p>",
                html_escape(error)
            ));
        }
        let action_url = html_escape(&format!("{}/authorize", self.config.base_path));
        let pwd_label = html_escape(&tr!("brulion::cli", "Password"));
        let pwd_hint = tr!(
            "brulion::cli",
            "The password of this server, set with %1.",
            "<code>brulion-cli mcp password</code>"
        );
        let cont = html_escape(&tr!("brulion::cli", "Continue"));
        body.push_str(&format!(
            "<form method=\"post\" action=\"{action_url}\"><input type=\"hidden\" name=\"request\" value=\"{}\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><label for=\"password\">{pwd_label}</label><input type=\"password\" id=\"password\" name=\"password\" autocomplete=\"current-password\" required autofocus><p class=\"muted\" style=\"margin-top:8px\">{pwd_hint}</p><div class=\"actions\"><button class=\"primary\" type=\"submit\" name=\"action\" value=\"signin\">{cont}</button></div></form>",
            html_escape(&pending.id),
            html_escape(&pending.csrf)
        ));
        let title = tr!("brulion::cli", "Sign in to Brulion");
        self.page(lang, &title, &body, "", 200)
    }

    fn consent_page(&self, pending: &Pending, lang: &str) -> Response {
        let name = if pending.client_name.is_empty() {
            tr!("brulion::cli", "An app without a name")
        } else {
            pending.client_name.clone()
        };
        let target = Url::new(&pending.redirect_uri);
        let after = html_escape(&tr!("brulion::cli", "After your answer it continues at"));
        let mut body = format!(
            "<div class=\"box\"><p><strong>{}</strong> <span class=\"muted\">({})</span></p><p class=\"muted\">{after}</p><p class=\"host\">{}</p><p><code>{}</code></p></div>",
            html_escape(&name),
            html_escape(&self.client_identity(pending)),
            html_escape(&target.host()),
            html_escape(&pending.redirect_uri)
        );
        let loopback = target.scheme() == "http" && is_loopback_host(&target.host());
        if loopback {
            let warn = tr!(
                "brulion::cli",
                "The answer goes to a program on the computer you are using now (localhost). Allow it only if you are setting one up there yourself."
            );
            body.push_str(&format!("<p class=\"warn\">{}</p>", html_escape(&warn)));
        } else if !pending.metadata_client {
            let warn = tr!(
                "brulion::cli",
                "Brulion cannot check the name: the app gave it itself. Allow only if you are adding Brulion in that app right now and the address above belongs to it."
            );
            body.push_str(&format!("<p class=\"warn\">{}</p>", html_escape(&warn)));
        }
        let action_url = html_escape(&format!("{}/authorize", self.config.base_path));
        let read_desc = html_escape(&tr!(
            "brulion::cli",
            "It will be able to search and read every note of this notebook."
        ));
        body.push_str(&format!(
            "<form method=\"post\" action=\"{action_url}\"><input type=\"hidden\" name=\"request\" value=\"{}\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><p>{read_desc}</p>",
            html_escape(&pending.id),
            html_escape(&pending.csrf)
        ));
        if self.config.allow_write && pending.asked_write {
            let changes = if self.config.allow_destructive {
                tr!(
                    "brulion::cli",
                    "Also allow it to change notes: write in the journal, add tasks and reminders, edit, replace, move and delete pages (deleted pages go to the trash)."
                )
            } else {
                tr!(
                    "brulion::cli",
                    "Also allow it to change notes: write in the journal, add tasks and reminders, edit pages (it can never delete or replace them)."
                )
            };
            body.push_str(&format!(
                "<label class=\"check\"><input type=\"checkbox\" name=\"write\" value=\"on\" checked><span>{}</span></label>",
                html_escape(&changes)
            ));
        } else if !self.config.allow_write {
            let ro = tr!(
                "brulion::cli",
                "This server is read-only: nothing can be changed through it."
            );
            body.push_str(&format!("<p class=\"muted\">{}</p>", html_escape(&ro)));
        }
        let allow_btn = html_escape(&tr!("brulion::cli", "Allow"));
        let deny_btn = html_escape(&tr!("brulion::cli", "Deny"));
        let revoke_note = tr!(
            "brulion::cli",
            "You can end the connection at any time: %1.",
            "<code>brulion-cli mcp revoke</code>"
        );
        body.push_str(&format!(
            "<div class=\"actions\"><button class=\"primary\" type=\"submit\" name=\"action\" value=\"allow\">{allow_btn}</button><button type=\"submit\" name=\"action\" value=\"deny\">{deny_btn}</button></div></form><p class=\"muted\" style=\"margin-top:18px\">{revoke_note}</p>"
        ));
        let title = tr!("brulion::cli", "Allow access to your notes?");
        self.page(lang, &title, &body, &origin_of(&target), 200)
    }

    pub fn home_page(&self, request: &Request) -> Response {
        let lang = preferred_language(request);
        let intro = tr!(
            "brulion::cli",
            "This is the MCP server of a Brulion notebook. To use it from claude.ai, the Claude app or ChatGPT, add this address there as a custom connector:"
        );
        let hint = tr!(
            "brulion::cli",
            "Then sign in with the password set with brulion-cli mcp password."
        );
        let body = format!(
            "<p>{}</p><div class=\"box\"><p class=\"host\">{}</p></div><p class=\"muted\">{}</p>",
            html_escape(&intro),
            html_escape(&self.config.resource),
            html_escape(&hint)
        );
        let title = tr!("brulion::cli", "Brulion for AI apps");
        self.page(lang, &title, &body, "", 200)
    }
}

impl Drop for AuthServer {
    fn drop(&mut self) {
        self.flush_last_used();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;

    use brulion_crypto::sha256;
    use brulion_host::testing::FixedClock;
    use jiff::civil;

    use super::*;
    use crate::host::MemStateFs;
    use crate::oauth::{base64url, hash_password};

    fn test_server() -> AuthServer {
        let fs = Rc::new(RefCell::new(MemStateFs::new()));
        let store = Store::with_fs("/state/oauth.json", fs);
        let config = ServerConfig {
            issuer: "https://notatki.example.pl".to_owned(),
            resource: "https://notatki.example.pl/mcp".to_owned(),
            password_hash: hash_password("Hasło właściciela 1", 100),
            allow_write: true,
            ..ServerConfig::default()
        };
        let clock = Arc::new(FixedClock::new(
            civil::date(2026, 12, 13).at(10, 0, 0, 0),
            1_797_156_000_000,
        ));
        AuthServer::with_clock(config, store, clock)
    }

    fn post_form(path: &str, pairs: &[(&str, &str)]) -> Request {
        let mut body = String::new();
        for (k, v) in pairs {
            if !body.is_empty() {
                body.push('&');
            }
            body.push_str(&form_encode(k));
            body.push('=');
            body.push_str(&form_encode(v));
        }
        let mut req = Request {
            method: "POST".to_owned(),
            path: path.to_owned(),
            body: body.into_bytes(),
            ..Request::default()
        };
        req.headers
            .set("Content-Type", "application/x-www-form-urlencoded");
        req
    }

    fn hidden_value(html: &[u8], name: &str) -> String {
        let text = String::from_utf8_lossy(html);
        let needle = format!("name=\"{name}\" value=\"");
        let start = text.find(&needle).expect("hidden input") + needle.len();
        let rest = &text[start..];
        let end = rest.find('"').expect("closing quote");
        rest[..end].to_owned()
    }

    fn register_client(server: &mut AuthServer, redirect_uri: &str) -> String {
        let mut req = Request {
            method: "POST".to_owned(),
            path: "/register".to_owned(),
            body: format!(
                r#"{{"client_name":"Test App","redirect_uris":["{redirect_uri}"],"token_endpoint_auth_method":"none"}}"#
            )
            .into_bytes(),
            ..Request::default()
        };
        req.headers.set("Content-Type", "application/json");
        let resp = server.handle_with_fetcher(&req, &mut NoMetadataFetcher);
        assert_eq!(resp.status, 201);
        let doc = parse(&resp.body).expect("json");
        doc.get("client_id").to_qstring()
    }

    fn authorize_to_code(
        server: &mut AuthServer,
        client_id: &str,
        redirect_uri: Option<&str>,
    ) -> (String, String) {
        let verifier = random_token("", 40);
        let challenge = base64url(&sha256(verifier.as_bytes()));
        let mut query = format!(
            "response_type=code&client_id={}&code_challenge={}&code_challenge_method=S256&scope=notes:read&state=st1",
            form_encode(client_id),
            form_encode(&challenge)
        );
        if let Some(uri) = redirect_uri {
            query.push_str(&format!("&redirect_uri={}", form_encode(uri)));
        }
        let get_req = Request {
            method: "GET".to_owned(),
            path: "/authorize".to_owned(),
            query,
            ..Request::default()
        };
        let sign_in_page = server.handle_with_fetcher(&get_req, &mut NoMetadataFetcher);
        assert_eq!(sign_in_page.status, 200);
        let pending_id = hidden_value(&sign_in_page.body, "request");
        let csrf = hidden_value(&sign_in_page.body, "csrf");

        let mut sign_in = post_form(
            "/authorize",
            &[
                ("request", &pending_id),
                ("csrf", &csrf),
                ("action", "signin"),
                ("password", "Hasło właściciela 1"),
            ],
        );
        sign_in.headers.set("Origin", "https://notatki.example.pl");
        let consent_page = server.handle_with_fetcher(&sign_in, &mut NoMetadataFetcher);
        assert_eq!(consent_page.status, 200);
        let csrf2 = hidden_value(&consent_page.body, "csrf");

        let mut allow = post_form(
            "/authorize",
            &[
                ("request", &pending_id),
                ("csrf", &csrf2),
                ("action", "allow"),
            ],
        );
        allow.headers.set("Origin", "https://notatki.example.pl");
        let redir = server.handle_with_fetcher(&allow, &mut NoMetadataFetcher);
        assert_eq!(redir.status, 303);
        let loc = redir.headers.value("location");
        let query = loc.split_once('?').map_or("", |(_, q)| q);
        let params = parse_form(query.as_bytes()).expect("valid redirect query");
        let code = params
            .into_iter()
            .find(|(k, _)| k == "code")
            .map(|(_, v)| v)
            .expect("auth code in redirect");
        (code, verifier)
    }

    #[test]
    fn token_requires_redirect_uri_when_bound_in_authorize() {
        let mut server = test_server();
        let redirect = "https://claude.ai/api/mcp/auth_callback";
        let client_id = register_client(&mut server, redirect);
        let (code, verifier) = authorize_to_code(&mut server, &client_id, Some(redirect));

        // Omitting redirect_uri when it was sent to /authorize must fail (RFC 6749 §4.1.3).
        let missing_req = post_form(
            "/token",
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &verifier),
            ],
        );
        let resp = server.handle_with_fetcher(&missing_req, &mut NoMetadataFetcher);
        assert_eq!(resp.status, 400);
        let err = parse(&resp.body).expect("json");
        assert_eq!(err.get("error").to_qstring(), "invalid_grant");

        // Mismatched redirect_uri must also fail.
        let wrong_req = post_form(
            "/token",
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", "https://evil.example/cb"),
            ],
        );
        let resp = server.handle_with_fetcher(&wrong_req, &mut NoMetadataFetcher);
        assert_eq!(resp.status, 400);

        // Exact matching redirect_uri succeeds and issues tokens.
        let ok_req = post_form(
            "/token",
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", redirect),
            ],
        );
        let resp = server.handle_with_fetcher(&ok_req, &mut NoMetadataFetcher);
        assert_eq!(resp.status, 200);
        let body = parse(&resp.body).expect("json");
        let access_token = body.get("access_token").to_qstring();
        assert!(access_token.starts_with("bat_"));

        // Revoking with wrong token leaves grant active; revoking with real token revokes it.
        let bad_revoke = post_form(
            "/revoke",
            &[("client_id", &client_id), ("token", "bat_wrong_token")],
        );
        assert_eq!(
            server
                .handle_with_fetcher(&bad_revoke, &mut NoMetadataFetcher)
                .status,
            200
        );
        let mut auth_req = Request {
            method: "POST".to_owned(),
            path: "/mcp".to_owned(),
            ..Request::default()
        };
        auth_req
            .headers
            .set("Authorization", format!("Bearer {access_token}"));
        assert!(server.authenticate(&auth_req).is_ok());

        let good_revoke = post_form(
            "/revoke",
            &[("client_id", &client_id), ("token", &access_token)],
        );
        assert_eq!(
            server
                .handle_with_fetcher(&good_revoke, &mut NoMetadataFetcher)
                .status,
            200
        );
        assert!(server.authenticate(&auth_req).is_err());
    }

    #[test]
    fn token_allows_omitted_redirect_uri_when_not_bound_in_authorize() {
        let mut server = test_server();
        let redirect = "https://claude.ai/api/mcp/auth_callback";
        let client_id = register_client(&mut server, redirect);
        let (code, verifier) = authorize_to_code(&mut server, &client_id, None);

        let ok_req = post_form(
            "/token",
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &verifier),
            ],
        );
        let resp = server.handle_with_fetcher(&ok_req, &mut NoMetadataFetcher);
        assert_eq!(resp.status, 200);
    }
}
