//! Integration tests for `mcpremote`, `authserver`, and `oauth` — porting
//! `tests/cli/tst_cli_remote_mcp.cpp` plus companion command and TLS-reloader checks.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_cli::commands::serve::DispatcherBackend;
use brulion_cli::context::Context;
use brulion_cli::types::{EXIT_NOT_FOUND, EXIT_USAGE};
use brulion_cli_serve::authserver::{MetadataFetchResult, MetadataFetcher, NoMetadataFetcher};
use brulion_cli_serve::host::{FsHandle, MemStateFs, StateFs, std_fs};
use brulion_cli_serve::http::{
    ConnId, Headers, Request, Response, ServerLimits, form_encode, origin_of, parse_form,
};
use brulion_cli_serve::mcpremote::{
    RemoteMcpServer, RemoteOptions, RemoteTransportAction, TlsLoader, decode_mcp_header_value,
    list_remote_clients, load_password_file, parse_listen_address, revoke_remote_clients,
    set_remote_password,
};
use brulion_cli_serve::oauth::{self, Store};
use brulion_crypto::sha256;
use brulion_host::testing::FixedClock;
use brulion_qt::{HostAddress, base64, from_utf8};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::Url;
use jiff::civil;

const PASSWORD: &str = "Hasło właściciela 1";
const CLAUDE_REDIRECT: &str = "https://claude.ai/api/mcp/auth_callback";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-cli-serve-remote-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn join(&self, rel: &str) -> String {
        self.path.join(rel).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct Pkce {
    verifier: String,
    challenge: String,
}

fn make_pkce() -> Pkce {
    let verifier = oauth::random_token("", 40);
    let digest = sha256(verifier.as_bytes());
    let challenge = oauth::base64url(&digest);
    Pkce {
        verifier,
        challenge,
    }
}

struct Tokens {
    client_id: String,
    access: String,
    refresh: String,
    scope: String,
}

fn hidden_input(html: &[u8], name: &str) -> String {
    let text = from_utf8(html);
    let needle = format!("name=\"{name}\" value=\"");
    let Some(start) = text.find(&needle) else {
        return String::new();
    };
    let rest = &text[start + needle.len()..];
    let Some(end) = rest.find('"') else {
        return String::new();
    };
    rest[..end].to_owned()
}

fn encode_form_pairs(fields: &[(String, String)]) -> Vec<u8> {
    let mut out = String::new();
    for (k, v) in fields {
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str(&form_encode(k));
        out.push('=');
        out.push_str(&form_encode(v));
    }
    out.into_bytes()
}

fn location_query(resp: &Response) -> HashMap<String, String> {
    let loc = resp.headers.value("Location");
    let Some((_, q)) = loc.split_once('?') else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    if let Some(items) = parse_form(q.as_bytes()) {
        for (k, v) in items {
            out.insert(k, v);
        }
    }
    out
}

fn resp_json(resp: &Response) -> Object {
    match parse(&resp.body) {
        Ok(Value::Object(o)) => o,
        _ => Object::new(),
    }
}

fn rpc(id: i64, method: &str, params: Option<Object>) -> Object {
    let mut o = Object::new();
    o.insert("jsonrpc", "2.0");
    o.insert("id", id);
    o.insert("method", method);
    if let Some(p) = params {
        o.insert("params", Value::Object(p));
    }
    o
}

fn tool_names(resp: &Response) -> Vec<String> {
    resp_json(resp)
        .value("result")
        .to_object()
        .value("tools")
        .items()
        .iter()
        .map(|v| v.to_object().value("name").to_qstring())
        .collect()
}

struct Harness {
    _tmp: TempDir,
    vault: String,
    auth_file: String,
    clock: Arc<FixedClock>,
    logs: Rc<RefCell<Vec<String>>>,
    server: RemoteMcpServer,
    port: u16,
}

impl Harness {
    fn new(options: RemoteOptions) -> Self {
        Self::with_options(options, None, None)
    }

    fn with_options(
        mut options: RemoteOptions,
        existing_tmp: Option<TempDir>,
        existing_auth: Option<String>,
    ) -> Self {
        let tmp = existing_tmp.unwrap_or_else(|| TempDir::new("mcp"));
        let vault = tmp.join("Notatki");
        fs::create_dir_all(format!("{vault}/Zwierzęta")).expect("mkdir vault");
        let note_path = format!("{vault}/Zwierzęta/Żółw.md");
        if !std::path::Path::new(&note_path).exists() {
            fs::write(&note_path, "- żółw błotny śpi w ogrodzie\n").expect("write note");
        }
        let auth_file = match existing_auth {
            Some(path) => path,
            None => {
                let path = tmp.join("auth/mcp-remote.json");
                let mut store = Store::new(path.clone());
                store
                    .update(|s| {
                        s.password = oauth::hash_password(PASSWORD, 1000);
                        true
                    })
                    .expect("write initial auth state");
                path
            }
        };
        let mut ctx = Context::new();
        ctx.globals.vault = vault.clone();
        ctx.globals.state_dir = tmp.join("state");
        ctx.globals.now = "2026-10-14 10:30".to_owned();
        ctx.resolve_vault().expect("resolve vault");

        options.auth_file = auth_file.clone();
        let port = if options.port == 0 {
            18780
        } else {
            options.port
        };
        let clock = Arc::new(FixedClock::new(
            civil::date(2026, 10, 14).at(10, 30, 0, 0),
            1_791_973_800_000,
        ));
        let logs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let mut server = RemoteMcpServer::with_seams(
            Box::new(DispatcherBackend::new(ctx)),
            options,
            std_fs(),
            clock.clone(),
        );
        let sink_logs = logs.clone();
        server.set_log(Box::new(move |line| {
            sink_logs.borrow_mut().push(line.to_owned());
        }));
        server.start(port).expect("start RemoteMcpServer");
        Self {
            _tmp: tmp,
            vault,
            auth_file,
            clock,
            logs,
            server,
            port,
        }
    }

    fn advance_secs(&self, secs: i64) {
        self.clock.advance(secs * 1000);
    }

    fn send(
        &mut self,
        method: &str,
        target: &str,
        body: Vec<u8>,
        extra_headers: &[(&str, &str)],
    ) -> Response {
        self.send_with_fetcher(method, target, body, extra_headers, &mut NoMetadataFetcher)
    }

    fn send_with_fetcher(
        &mut self,
        method: &str,
        target: &str,
        body: Vec<u8>,
        extra_headers: &[(&str, &str)],
        fetcher: &mut dyn MetadataFetcher,
    ) -> Response {
        let (path, query) = match target.split_once('?') {
            Some((p, q)) => (p.to_owned(), q.to_owned()),
            None => (target.to_owned(), String::new()),
        };
        let mut headers = Headers::new();
        let mut has_host = false;
        for (name, value) in extra_headers {
            if name.eq_ignore_ascii_case("Host") {
                has_host = true;
            }
            headers.add(*name, *value);
        }
        if !has_host {
            headers.add("Host", format!("127.0.0.1:{}", self.port));
        }
        let req = Request {
            method: method.to_owned(),
            target: target.to_owned(),
            path,
            query,
            minor_version: 1,
            headers,
            body,
            peer: HostAddress::parse("127.0.0.1"),
            peer_port: 54321,
            secure: false,
        };
        self.server.handle_http(&req, fetcher)
    }

    fn post_form(
        &mut self,
        path: &str,
        fields: &[(&str, &str)],
        extra_headers: &[(&str, &str)],
    ) -> Response {
        self.post_form_with_fetcher(path, fields, extra_headers, &mut NoMetadataFetcher)
    }

    fn post_form_with_fetcher(
        &mut self,
        path: &str,
        fields: &[(&str, &str)],
        extra_headers: &[(&str, &str)],
        fetcher: &mut dyn MetadataFetcher,
    ) -> Response {
        let owned: Vec<(String, String)> = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let body = encode_form_pairs(&owned);
        let mut hdrs = extra_headers.to_vec();
        hdrs.push(("Content-Type", "application/x-www-form-urlencoded"));
        self.send_with_fetcher("POST", path, body, &hdrs, fetcher)
    }

    fn post_json(&mut self, path: &str, body: &Object, extra_headers: &[(&str, &str)]) -> Response {
        let bytes = to_json(&Value::Object(body.clone()), JsonFormat::Compact).into_bytes();
        let mut hdrs = extra_headers.to_vec();
        hdrs.push(("Content-Type", "application/json"));
        self.send("POST", path, bytes, &hdrs)
    }

    fn register_client(&mut self, redirect: &str, name: &str) -> String {
        let mut body = Object::new();
        body.insert("redirect_uris", Value::Array(vec![Value::from(redirect)]));
        body.insert("client_name", name);
        body.insert("token_endpoint_auth_method", "none");
        body.insert(
            "grant_types",
            Value::Array(vec![
                Value::from("authorization_code"),
                Value::from("refresh_token"),
            ]),
        );
        let r = self.post_json("/register", &body, &[]);
        assert_eq!(r.status, 201, "register failed: {}", from_utf8(&r.body));
        resp_json(&r).value("client_id").to_qstring()
    }

    fn authorize(
        &mut self,
        client_id: &str,
        pkce: &Pkce,
        redirect: &str,
        overrides: &[(&str, Option<&str>)],
    ) -> Response {
        let endpoint = self.server.endpoint().to_owned();
        let mut params: Vec<(String, String)> = vec![
            ("response_type".to_owned(), "code".to_owned()),
            ("client_id".to_owned(), client_id.to_owned()),
            ("redirect_uri".to_owned(), redirect.to_owned()),
            ("code_challenge".to_owned(), pkce.challenge.clone()),
            ("code_challenge_method".to_owned(), "S256".to_owned()),
            ("state".to_owned(), "stan-żółw".to_owned()),
            ("scope".to_owned(), "notes:read notes:write".to_owned()),
            ("resource".to_owned(), endpoint),
        ];
        for (k, v) in overrides {
            params.retain(|(pk, _)| pk != k);
            if let Some(val) = v {
                params.push(((*k).to_owned(), (*val).to_owned()));
            }
        }
        let target = format!("/authorize?{}", from_utf8(&encode_form_pairs(&params)));
        self.send("GET", &target, Vec::new(), &[])
    }

    fn sign_in_and_decide_with_fetcher(
        &mut self,
        page: &Response,
        action: &str,
        write: bool,
        fetcher: &mut dyn MetadataFetcher,
    ) -> Response {
        let req_id = hidden_input(&page.body, "request");
        let csrf = hidden_input(&page.body, "csrf");
        let consent = self.post_form_with_fetcher(
            "/authorize",
            &[
                ("request", &req_id),
                ("csrf", &csrf),
                ("action", "signin"),
                ("password", PASSWORD),
            ],
            &[],
            fetcher,
        );
        if !from_utf8(&consent.body).contains("name=\"action\" value=\"allow\"") {
            return consent;
        }
        let consent_csrf = hidden_input(&consent.body, "csrf");
        let mut fields = vec![
            ("request", req_id.as_str()),
            ("csrf", consent_csrf.as_str()),
            ("action", action),
        ];
        if write {
            fields.push(("write", "on"));
        }
        self.post_form_with_fetcher("/authorize", &fields, &[], fetcher)
    }

    fn sign_in_and_decide(&mut self, page: &Response, action: &str, write: bool) -> Response {
        self.sign_in_and_decide_with_fetcher(page, action, write, &mut NoMetadataFetcher)
    }

    fn exchange(&mut self, client_id: &str, code: &str, pkce: &Pkce, redirect: &str) -> Response {
        let endpoint = self.server.endpoint().to_owned();
        self.post_form(
            "/token",
            &[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", redirect),
                ("client_id", client_id),
                ("code_verifier", &pkce.verifier),
                ("resource", &endpoint),
            ],
            &[],
        )
    }

    fn connect_client(&mut self, write: bool) -> Tokens {
        let client_id = self.register_client(CLAUDE_REDIRECT, "Claude");
        let pkce = make_pkce();
        let page = self.authorize(&client_id, &pkce, CLAUDE_REDIRECT, &[]);
        let allowed = self.sign_in_and_decide(&page, "allow", write);
        let code = location_query(&allowed)
            .get("code")
            .cloned()
            .unwrap_or_default();
        let token = self.exchange(&client_id, &code, &pkce, CLAUDE_REDIRECT);
        let json = resp_json(&token);
        Tokens {
            client_id,
            access: json.value("access_token").to_qstring(),
            refresh: json.value("refresh_token").to_qstring(),
            scope: json.value("scope").to_qstring(),
        }
    }

    fn mcp(&mut self, access: &str, message: &Object, extra: &[(&str, &str)]) -> Response {
        let auth = format!("Bearer {access}");
        let mut hdrs: Vec<(&str, &str)> = vec![
            ("Authorization", &auth),
            ("Accept", "application/json, text/event-stream"),
        ];
        hdrs.extend_from_slice(extra);
        self.post_json("/mcp", message, &hdrs)
    }

    fn initialize(&mut self, access: &str, version: &str) -> String {
        let mut client_info = Object::new();
        client_info.insert("name", "test");
        client_info.insert("version", "1");
        let mut params = Object::new();
        params.insert("protocolVersion", version);
        params.insert("capabilities", Value::Object(Object::new()));
        params.insert("clientInfo", Value::Object(client_info));
        let r = self.mcp(access, &rpc(1, "initialize", Some(params)), &[]);
        r.headers.value("Mcp-Session-Id")
    }

    fn raw_wire(&mut self, conn: ConnId, bytes: &[u8], now_ms: u64) -> (Vec<u8>, bool) {
        fn drain(
            conn: ConnId,
            acts: Vec<RemoteTransportAction>,
            out: &mut Vec<u8>,
            closed: &mut bool,
        ) {
            for act in acts {
                match act {
                    RemoteTransportAction::Write { conn: c, bytes: b } if c == conn => {
                        out.extend_from_slice(&b);
                    }
                    RemoteTransportAction::Disconnect { conn: c }
                    | RemoteTransportAction::Abort { conn: c }
                        if c == conn =>
                    {
                        *closed = true;
                    }
                    _ => {}
                }
            }
        }
        self.server
            .accept(conn, HostAddress::parse("127.0.0.1"), 55555, now_ms);
        self.server.receive(conn, bytes, now_ms);
        let mut out = Vec::new();
        let mut closed = false;
        drain(
            conn,
            self.server.take_transport_actions(),
            &mut out,
            &mut closed,
        );
        if !closed {
            // Flush lingering close (`LINGER_QUIET_MS = 500`, matching C++ `Connection::closeSoon`).
            self.server.poll(now_ms + 500);
            drain(
                conn,
                self.server.take_transport_actions(),
                &mut out,
                &mut closed,
            );
        }
        if closed {
            self.server.disconnect(conn);
        }
        (out, closed)
    }
}

#[test]
fn metadata_and_home_endpoints() {
    let mut h = Harness::new(RemoteOptions::default());
    let base = h.server.issuer().to_owned();
    let endpoint = h.server.endpoint().to_owned();
    assert!(endpoint.ends_with("/mcp"));

    for path in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/mcp",
    ] {
        let r = h.send("GET", path, Vec::new(), &[]);
        assert_eq!(r.status, 200);
        let j = resp_json(&r);
        assert_eq!(j.value("resource").to_qstring(), endpoint);
        assert_eq!(
            j.value("authorization_servers").items(),
            &[Value::from(base.as_str())]
        );
        assert_eq!(
            j.value("scopes_supported").items(),
            &[Value::from("notes:read"), Value::from("notes:write")]
        );
    }
    for path in [
        "/.well-known/oauth-authorization-server",
        "/.well-known/openid-configuration",
    ] {
        let r = h.send("GET", path, Vec::new(), &[]);
        assert_eq!(r.status, 200);
        let j = resp_json(&r);
        assert_eq!(j.value("issuer").to_qstring(), base);
        assert_eq!(
            j.value("code_challenge_methods_supported").items(),
            &[Value::from("S256")]
        );
        assert!(
            j.value("token_endpoint_auth_methods_supported")
                .items()
                .contains(&Value::from("none"))
        );
        assert!(j.value("client_id_metadata_document_supported").to_bool());
        assert!(
            j.value("authorization_response_iss_parameter_supported")
                .to_bool()
        );
        assert_eq!(
            j.value("registration_endpoint").to_qstring(),
            format!("{base}/register")
        );
    }
    assert_eq!(
        h.send(
            "POST",
            "/.well-known/oauth-authorization-server",
            Vec::new(),
            &[]
        )
        .status,
        405
    );
    assert_eq!(
        h.send(
            "HEAD",
            "/.well-known/oauth-protected-resource",
            Vec::new(),
            &[]
        )
        .status,
        200
    );

    let home = h.send("GET", "/", Vec::new(), &[]);
    assert_eq!(home.status, 200);
    assert!(from_utf8(&home.body).contains(&endpoint));
    assert_eq!(h.send("GET", "/nic-tu-nie-ma", Vec::new(), &[]).status, 404);
}

#[test]
fn unauthenticated_requests_and_early_body_refusal() {
    let mut h = Harness::new(RemoteOptions::default());
    let base = h.server.issuer().to_owned();

    let r = h.mcp("", &rpc(1, "tools/list", None), &[]);
    assert_eq!(r.status, 401);
    let r = h.send(
        "POST",
        "/mcp",
        b"{}".to_vec(),
        &[("Content-Type", "application/json")],
    );
    assert_eq!(r.status, 401);
    let challenge = r.headers.value("WWW-Authenticate");
    assert!(challenge.starts_with("Bearer "));
    assert!(challenge.contains(&format!(
        "resource_metadata=\"{base}/.well-known/oauth-protected-resource\""
    )));
    assert!(challenge.contains("scope=\"notes:read notes:write\""));
    assert!(!challenge.contains("error="));

    let r = h.mcp("bat_nieprawdziwy", &rpc(1, "tools/list", None), &[]);
    assert_eq!(r.status, 401);
    assert!(
        r.headers
            .value("WWW-Authenticate")
            .contains("error=\"invalid_token\"")
    );
    assert_eq!(
        h.send(
            "POST",
            "/mcp",
            b"{}".to_vec(),
            &[("Authorization", "Basic eDp5")]
        )
        .status,
        401
    );

    // Large body without a token is refused from the header fields without waiting for the body.
    let raw_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: 10000000\r\n\r\n{{",
        h.port
    );
    let (answer, closed) = h.raw_wire(1, raw_req.as_bytes(), 100);
    assert!(answer.starts_with(b"HTTP/1.1 401 "));
    assert!(closed);
}

#[test]
fn dynamic_client_registration_and_rate_limit() {
    let mut h = Harness::new(RemoteOptions::default());

    let mut body = Object::new();
    body.insert(
        "redirect_uris",
        Value::Array(vec![Value::from(CLAUDE_REDIRECT)]),
    );
    body.insert("client_name", "Claude\u{202e}\nżółw");
    let r = h.post_json("/register", &body, &[]);
    assert_eq!(r.status, 201);
    let j = resp_json(&r);
    assert!(j.value("client_id").to_qstring().starts_with("bcl_"));
    assert_eq!(j.value("token_endpoint_auth_method").to_qstring(), "none");
    assert_eq!(j.value("client_name").to_qstring(), "Claude żółw");
    assert!(!j.contains_key("client_secret"));

    // Unauthenticated registration is not persisted until a grant is approved.
    let state_bytes = fs::read(&h.auth_file).expect("read state file");
    assert!(!from_utf8(&state_bytes).contains("bcl_"));

    let bad_cases: &[(&str, &str)] = &[
        (
            r#"{"redirect_uris":["http://evil.example/cb"]}"#,
            "invalid_redirect_uri",
        ),
        (
            r#"{"redirect_uris":["javascript:alert(1)"]}"#,
            "invalid_redirect_uri",
        ),
        (
            r#"{"redirect_uris":["https://a.example/cb#x"]}"#,
            "invalid_redirect_uri",
        ),
        (r#"{"redirect_uris":[]}"#, "invalid_redirect_uri"),
        (
            r#"{"redirect_uris":"https://a.example/cb"}"#,
            "invalid_redirect_uri",
        ),
        (r#"{"client_name":"x"}"#, "invalid_redirect_uri"),
        (
            r#"{"redirect_uris":["https://claude.ai/api/mcp/auth_callback"],"token_endpoint_auth_method":"private_key_jwt"}"#,
            "invalid_client_metadata",
        ),
        (
            r#"{"redirect_uris":["https://claude.ai/api/mcp/auth_callback"],"grant_types":["implicit"]}"#,
            "invalid_client_metadata",
        ),
        (
            r#"{"redirect_uris":["https://claude.ai/api/mcp/auth_callback"],"response_types":["token"]}"#,
            "invalid_client_metadata",
        ),
    ];
    for (raw_json, expected_err) in bad_cases {
        let r = h.send(
            "POST",
            "/register",
            raw_json.as_bytes().to_vec(),
            &[("Content-Type", "application/json")],
        );
        assert_eq!(r.status, 400, "body: {raw_json}");
        assert_eq!(resp_json(&r).value("error").to_qstring(), *expected_err);
    }

    let r = h.send(
        "POST",
        "/register",
        b"{nie json".to_vec(),
        &[("Content-Type", "application/json")],
    );
    assert_eq!(
        resp_json(&r).value("error").to_qstring(),
        "invalid_client_metadata"
    );
    let r = h.send(
        "POST",
        "/register",
        b"{}".to_vec(),
        &[("Content-Type", "text/plain")],
    );
    assert_eq!(r.status, 400);

    // Rate limit: 30 in 10 minutes.
    let mut created = 1;
    let mut ok_body = Object::new();
    ok_body.insert(
        "redirect_uris",
        Value::Array(vec![Value::from(CLAUDE_REDIRECT)]),
    );
    for _ in 0..35 {
        let r = h.post_json("/register", &ok_body, &[]);
        if r.status == 201 {
            created += 1;
        } else {
            assert_eq!(r.status, 429);
        }
    }
    assert_eq!(created, 30);
    h.advance_secs(601);
    assert_eq!(h.post_json("/register", &ok_body, &[]).status, 201);
}

#[test]
fn authorize_errors_and_loopback_port_matching() {
    let mut h = Harness::new(RemoteOptions::default());
    let base = h.server.issuer().to_owned();
    let client = h.register_client(CLAUDE_REDIRECT, "Claude");
    let pkce = make_pkce();

    // Unknown client or redirect: error page, never redirect.
    let r = h.authorize("bcl_nieznany", &pkce, CLAUDE_REDIRECT, &[]);
    assert_eq!(r.status, 400);
    assert!(!r.headers.has("Location"));
    assert!(from_utf8(&r.body).contains("not registered"));

    let r = h.authorize(&client, &pkce, "https://evil.example/cb", &[]);
    assert_eq!(r.status, 400);
    assert!(!r.headers.has("Location"));

    let r = h.authorize(&client, &pkce, CLAUDE_REDIRECT, &[("client_id", None)]);
    assert_eq!(r.status, 400);
    assert_eq!(
        h.send("GET", "/authorize?client_id=a&client_id=b", Vec::new(), &[])
            .status,
        400
    );
    assert_eq!(
        h.send("GET", "/authorize?client_id=%ZZ", Vec::new(), &[])
            .status,
        400
    );

    // Other errors redirect back with state + iss (RFC 9207).
    struct RedirectCase<'a> {
        overrides: &'a [(&'a str, Option<&'a str>)],
        expected: &'a str,
    }
    let redirect_cases = [
        RedirectCase {
            overrides: &[("code_challenge", None)],
            expected: "invalid_request",
        },
        RedirectCase {
            overrides: &[("code_challenge_method", Some("plain"))],
            expected: "invalid_request",
        },
        RedirectCase {
            overrides: &[("code_challenge_method", None)],
            expected: "invalid_request",
        },
        RedirectCase {
            overrides: &[("response_type", Some("token"))],
            expected: "unsupported_response_type",
        },
        RedirectCase {
            overrides: &[("resource", Some("https://evil.example/mcp"))],
            expected: "invalid_target",
        },
    ];
    for c in redirect_cases {
        let res = h.authorize(&client, &pkce, CLAUDE_REDIRECT, c.overrides);
        assert_eq!(res.status, 303);
        assert!(
            res.headers
                .value("Location")
                .starts_with(&format!("{CLAUDE_REDIRECT}?"))
        );
        let q = location_query(&res);
        assert_eq!(q.get("error").map(String::as_str), Some(c.expected));
        assert_eq!(q.get("state").map(String::as_str), Some("stan-żółw"));
        assert_eq!(q.get("iss").map(String::as_str), Some(base.as_str()));
    }

    // Loopback client (e.g. Claude Code) matches any ephemeral port.
    let local = h.register_client("http://127.0.0.1/callback", "Claude Code");
    let r = h.authorize(&local, &pkce, "http://127.0.0.1:41234/callback", &[]);
    assert_eq!(r.status, 200);
    assert!(from_utf8(&r.body).contains("Sign in"));
}

#[test]
fn sign_in_consent_and_backoff_delay() {
    let mut h = Harness::new(RemoteOptions::default());
    let base = h.server.issuer().to_owned();
    let client = h.register_client(CLAUDE_REDIRECT, "Claude");
    let pkce = make_pkce();

    let page = h.authorize(&client, &pkce, CLAUDE_REDIRECT, &[]);
    assert_eq!(page.status, 200);
    let body = from_utf8(&page.body);
    assert!(body.contains("<strong>Claude</strong>"));
    assert!(body.contains("Notatki"));
    let csp = page.headers.value("Content-Security-Policy");
    assert!(csp.contains("default-src 'none'"));
    assert!(csp.contains("frame-ancestors 'none'"));
    assert_eq!(page.headers.value("X-Frame-Options"), "DENY");
    assert_eq!(page.headers.value("Cache-Control"), "no-store");

    let req_id = hidden_input(&page.body, "request");
    let csrf = hidden_input(&page.body, "csrf");
    assert!(!req_id.is_empty() && !csrf.is_empty());

    // Wrong password.
    let r = h.post_form(
        "/authorize",
        &[
            ("request", &req_id),
            ("csrf", &csrf),
            ("action", "signin"),
            ("password", "złe hasło"),
        ],
        &[],
    );
    assert_eq!(r.status, 200);
    assert!(from_utf8(&r.body).contains("Wrong password."));
    assert!(!from_utf8(&r.body).contains("value=\"allow\""));

    // Bad CSRF & bad Origin refused.
    assert_eq!(
        h.post_form(
            "/authorize",
            &[
                ("request", &req_id),
                ("csrf", "podrobiony"),
                ("action", "signin"),
                ("password", PASSWORD),
            ],
            &[],
        )
        .status,
        403
    );
    assert_eq!(
        h.post_form(
            "/authorize",
            &[
                ("request", &req_id),
                ("csrf", &csrf),
                ("action", "signin"),
                ("password", PASSWORD),
            ],
            &[("Origin", "https://evil.example")],
        )
        .status,
        403
    );
    assert_eq!(
        h.post_form(
            "/authorize",
            &[
                ("request", "nieznane"),
                ("csrf", &csrf),
                ("action", "signin")
            ],
            &[],
        )
        .status,
        400
    );

    // Consent before sign-in does not redirect.
    let r = h.post_form(
        "/authorize",
        &[("request", &req_id), ("csrf", &csrf), ("action", "allow")],
        &[],
    );
    assert!(!r.headers.has("Location"));

    // Valid sign-in with matching Origin.
    let self_origin = origin_of(&Url::new(&base));
    let consent = h.post_form(
        "/authorize",
        &[
            ("request", &req_id),
            ("csrf", &csrf),
            ("action", "signin"),
            ("password", PASSWORD),
        ],
        &[("Origin", &self_origin)],
    );
    assert_eq!(consent.status, 200);
    let cbody = from_utf8(&consent.body);
    assert!(cbody.contains("Allow access to your notes?"));
    assert!(cbody.contains("claude.ai"));
    assert!(cbody.contains("name=\"write\""));
    assert!(cbody.contains("a name the app gave itself"));
    assert!(
        consent
            .headers
            .value("Content-Security-Policy")
            .contains("form-action 'self' https://claude.ai")
    );
    let consent_csrf = hidden_input(&consent.body, "csrf");
    assert_ne!(consent_csrf, csrf);

    // Deny redirects with access_denied and removes pending request.
    let denied = h.post_form(
        "/authorize",
        &[
            ("request", &req_id),
            ("csrf", &consent_csrf),
            ("action", "deny"),
        ],
        &[],
    );
    assert_eq!(denied.status, 303);
    let q = location_query(&denied);
    assert_eq!(q.get("error").map(String::as_str), Some("access_denied"));
    assert_eq!(q.get("state").map(String::as_str), Some("stan-żółw"));
    assert_eq!(q.get("iss").map(String::as_str), Some(base.as_str()));

    assert_eq!(
        h.post_form(
            "/authorize",
            &[
                ("request", &req_id),
                ("csrf", &consent_csrf),
                ("action", "allow"),
            ],
            &[],
        )
        .status,
        400
    );

    // Allow issues code + iss + state, and logs never leak the password.
    let p2 = h.authorize(&client, &pkce, CLAUDE_REDIRECT, &[]);
    let allowed = h.sign_in_and_decide(&p2, "allow", true);
    assert_eq!(allowed.status, 303);
    let q = location_query(&allowed);
    assert!(q.get("code").is_some_and(|c| c.starts_with("bac_")));
    assert_eq!(q.get("iss").map(String::as_str), Some(base.as_str()));
    assert_eq!(q.get("state").map(String::as_str), Some("stan-żółw"));
    assert!(h.logs.borrow().iter().any(|l| l.contains("wrong password")));
    assert!(h.logs.borrow().iter().all(|l| !l.contains(PASSWORD)));

    // Sign-in exponential backoff after 5 wrong attempts.
    let mut h2 = Harness::new(RemoteOptions::default());
    let client2 = h2.register_client(CLAUDE_REDIRECT, "Claude");
    let page2 = h2.authorize(&client2, &pkce, CLAUDE_REDIRECT, &[]);
    let r2 = hidden_input(&page2.body, "request");
    let c2 = hidden_input(&page2.body, "csrf");
    for _ in 0..4 {
        let wrong = h2.post_form(
            "/authorize",
            &[
                ("request", &r2),
                ("csrf", &c2),
                ("action", "signin"),
                ("password", "zgadywanie"),
            ],
            &[],
        );
        assert!(from_utf8(&wrong.body).contains("Wrong password."));
    }
    let fifth = h2.post_form(
        "/authorize",
        &[
            ("request", &r2),
            ("csrf", &c2),
            ("action", "signin"),
            ("password", "zgadywanie"),
        ],
        &[],
    );
    assert_eq!(fifth.status, 403);

    let page3 = h2.authorize(&client2, &pkce, CLAUDE_REDIRECT, &[]);
    let r3 = hidden_input(&page3.body, "request");
    let c3 = hidden_input(&page3.body, "csrf");
    let delayed = h2.post_form(
        "/authorize",
        &[
            ("request", &r3),
            ("csrf", &c3),
            ("action", "signin"),
            ("password", PASSWORD),
        ],
        &[],
    );
    assert!(from_utf8(&delayed.body).contains("Too many wrong passwords"));

    h2.advance_secs(2);
    let ok = h2.post_form(
        "/authorize",
        &[
            ("request", &r3),
            ("csrf", &c3),
            ("action", "signin"),
            ("password", PASSWORD),
        ],
        &[],
    );
    assert!(from_utf8(&ok.body).contains("value=\"allow\""));
}

#[test]
fn token_exchange_pkce_replay_and_expiry() {
    let mut h = Harness::new(RemoteOptions::default());
    let client = h.register_client(CLAUDE_REDIRECT, "Claude");
    let pkce = make_pkce();
    let page = h.authorize(&client, &pkce, CLAUDE_REDIRECT, &[]);
    let allowed = h.sign_in_and_decide(&page, "allow", true);
    let code = location_query(&allowed)
        .get("code")
        .cloned()
        .unwrap_or_default();
    assert!(!code.is_empty());

    let wrong_pkce = make_pkce();
    let r = h.exchange(&client, &code, &wrong_pkce, CLAUDE_REDIRECT);
    assert_eq!(r.status, 400);
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_grant");

    let r = h.exchange(&client, &code, &pkce, "https://claude.ai/other");
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_grant");

    let other_client = h.register_client(CLAUDE_REDIRECT, "Other");
    let r = h.exchange(&other_client, &code, &pkce, CLAUDE_REDIRECT);
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_grant");

    let r = h.post_form(
        "/token",
        &[("grant_type", "password"), ("client_id", &client)],
        &[],
    );
    assert_eq!(
        resp_json(&r).value("error").to_qstring(),
        "unsupported_grant_type"
    );
    let r = h.post_form(
        "/token",
        &[("grant_type", "authorization_code"), ("client_id", "bcl_x")],
        &[],
    );
    assert_eq!(r.status, 401);
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_client");

    let r = h.send(
        "POST",
        "/token",
        b"grant_type=authorization_code&code=a&code=b".to_vec(),
        &[("Content-Type", "application/x-www-form-urlencoded")],
    );
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_request");
    let r = h.send(
        "POST",
        "/token",
        b"{}".to_vec(),
        &[("Content-Type", "application/json")],
    );
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_request");

    // Correct verifier succeeds.
    let r = h.exchange(&client, &code, &pkce, CLAUDE_REDIRECT);
    assert_eq!(r.status, 200);
    let j = resp_json(&r);
    assert_eq!(j.value("token_type").to_qstring(), "Bearer");
    assert_eq!(j.value("expires_in").to_int(), 3600);
    assert_eq!(j.value("scope").to_qstring(), "notes:read notes:write");
    assert_eq!(r.headers.value("Cache-Control"), "no-store");
    let access = j.value("access_token").to_qstring();
    assert!(access.starts_with("bat_"));
    assert!(j.value("refresh_token").to_qstring().starts_with("brt_"));
    assert!(!h.initialize(&access, "2025-06-18").is_empty());

    // State file stores hashes only, never plaintext tokens.
    let state_text = from_utf8(&fs::read(&h.auth_file).expect("read state"));
    assert!(state_text.contains("Claude"));
    assert!(!state_text.contains(&access));

    // Reusing the code revokes the issued grant immediately.
    let r = h.exchange(&client, &code, &pkce, CLAUDE_REDIRECT);
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_grant");
    assert_eq!(h.mcp(&access, &rpc(2, "tools/list", None), &[]).status, 401);

    // Expired code is rejected.
    let second = make_pkce();
    let p2 = h.authorize(&client, &second, CLAUDE_REDIRECT, &[]);
    let allowed2 = h.sign_in_and_decide(&p2, "allow", true);
    let code2 = location_query(&allowed2)
        .get("code")
        .cloned()
        .unwrap_or_default();
    h.advance_secs(61);
    let r = h.exchange(&client, &code2, &second, CLAUDE_REDIRECT);
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_grant");
}

#[test]
fn legacy_sessions_mcp_tools_sse_and_delete() {
    let mut h = Harness::new(RemoteOptions::default());
    let t = h.connect_client(true);
    assert!(!t.access.is_empty());

    let mut init_params = Object::new();
    init_params.insert("protocolVersion", "2025-11-25");
    let r = h.mcp(&t.access, &rpc(1, "initialize", Some(init_params)), &[]);
    assert_eq!(r.status, 200);
    let res = resp_json(&r).value("result").to_object();
    assert_eq!(res.value("protocolVersion").to_qstring(), "2025-11-25");
    let instructions = res.value("instructions").to_qstring();
    assert!(instructions.contains("\"Notatki\""));
    assert!(!instructions.contains(&h.vault));
    let session = r.headers.value("Mcp-Session-Id");
    assert!(session.len() >= 32);

    let in_session = [
        ("Mcp-Session-Id", session.as_str()),
        ("MCP-Protocol-Version", "2025-11-25"),
    ];
    let mut notif = Object::new();
    notif.insert("jsonrpc", "2.0");
    notif.insert("method", "notifications/initialized");
    let r = h.mcp(&t.access, &notif, &in_session);
    assert_eq!(r.status, 202);
    assert!(r.body.is_empty());

    // Session & version checks.
    assert_eq!(
        h.mcp(&t.access, &rpc(2, "tools/list", None), &[]).status,
        400
    );
    assert_eq!(
        h.mcp(
            &t.access,
            &rpc(2, "tools/list", None),
            &[("Mcp-Session-Id", "nieznana")]
        )
        .status,
        404
    );
    assert_eq!(
        h.mcp(
            &t.access,
            &rpc(2, "tools/list", None),
            &[
                ("Mcp-Session-Id", &session),
                ("MCP-Protocol-Version", "2025-03-26"),
            ]
        )
        .status,
        400
    );

    // tools/list filters destructive & app-only tools.
    let r = h.mcp(&t.access, &rpc(2, "tools/list", None), &in_session);
    assert_eq!(r.status, 200);
    let tools = tool_names(&r);
    assert!(tools.iter().any(|n| n == "brulion_search"));
    assert!(tools.iter().any(|n| n == "brulion_capture"));
    assert!(!tools.iter().any(|n| n == "brulion_page_delete"));
    assert!(!tools.iter().any(|n| n == "brulion_app_open"));
    assert!(!tools.iter().any(|n| n == "brulion_app_screenshot"));

    // tools/call search with Polish diacritics folding.
    let mut args = Object::new();
    args.insert("text", "zolw blotny");
    let mut call_params = Object::new();
    call_params.insert("name", "brulion_search");
    call_params.insert("arguments", Value::Object(args));
    let r = h.mcp(
        &t.access,
        &rpc(3, "tools/call", Some(call_params)),
        &in_session,
    );
    assert_eq!(r.status, 200);
    let call = resp_json(&r).value("result").to_object();
    assert!(!call.value("isError").to_bool());
    let hits = call
        .value("structuredContent")
        .to_object()
        .value("result")
        .to_object()
        .value("hits")
        .to_array();
    assert_eq!(hits.len(), 1);
    assert!(
        hits[0]
            .to_object()
            .value("excerpt")
            .to_qstring()
            .contains("żółw błotny")
    );

    // tools/call capture writes journal.
    let mut cap_args = Object::new();
    cap_args.insert("text", "Nakarmić żółwia");
    let mut cap_params = Object::new();
    cap_params.insert("name", "brulion_capture");
    cap_params.insert("arguments", Value::Object(cap_args));
    let r = h.mcp(
        &t.access,
        &rpc(4, "tools/call", Some(cap_params)),
        &in_session,
    );
    assert!(
        !resp_json(&r)
            .value("result")
            .to_object()
            .value("isError")
            .to_bool()
    );
    let journal =
        fs::read_to_string(format!("{}/journals/2026-10-14.md", h.vault)).expect("read journal");
    assert!(journal.contains("Nakarmić żółwia"));

    // App tool refused (-32602), unknown method (-32601).
    let mut app_params = Object::new();
    app_params.insert("name", "brulion_app_open");
    let r = h.mcp(
        &t.access,
        &rpc(5, "tools/call", Some(app_params)),
        &in_session,
    );
    assert_eq!(
        resp_json(&r)
            .value("error")
            .to_object()
            .value("code")
            .to_int(),
        -32602
    );
    let r = h.mcp(&t.access, &rpc(6, "resources/list", None), &in_session);
    assert_eq!(
        resp_json(&r)
            .value("error")
            .to_object()
            .value("code")
            .to_int(),
        -32601
    );

    // SSE response when client only accepts text/event-stream.
    let bearer = format!("Bearer {}", t.access);
    let r = h.post_json(
        "/mcp",
        &rpc(7, "ping", None),
        &[
            ("Authorization", &bearer),
            ("Accept", "text/event-stream"),
            ("Mcp-Session-Id", &session),
        ],
    );
    assert_eq!(r.status, 200);
    assert_eq!(r.headers.value("Content-Type"), "text/event-stream");
    assert!(r.body.starts_with(b"event: message\ndata: {"));
    assert!(r.body.ends_with(b"}\n\n"));

    // GET /mcp -> 405; bad JSON -> 400 -32700; batch -> 400; bad Content-Type -> 415; bad Accept -> 406.
    assert_eq!(
        h.send("GET", "/mcp", Vec::new(), &[("Authorization", &bearer)])
            .status,
        405
    );
    let r = h.send(
        "POST",
        "/mcp",
        b"{nie json".to_vec(),
        &[
            ("Authorization", &bearer),
            ("Content-Type", "application/json"),
        ],
    );
    assert_eq!(r.status, 400);
    assert_eq!(
        resp_json(&r)
            .value("error")
            .to_object()
            .value("code")
            .to_int(),
        -32700
    );
    assert_eq!(
        h.send(
            "POST",
            "/mcp",
            b"[]".to_vec(),
            &[
                ("Authorization", &bearer),
                ("Content-Type", "application/json"),
            ]
        )
        .status,
        400
    );
    assert_eq!(
        h.send(
            "POST",
            "/mcp",
            b"{}".to_vec(),
            &[("Authorization", &bearer), ("Content-Type", "text/plain")]
        )
        .status,
        415
    );
    assert_eq!(
        h.post_json(
            "/mcp",
            &rpc(8, "ping", None),
            &[("Authorization", &bearer), ("Accept", "text/html")]
        )
        .status,
        406
    );

    // DELETE ends the session; another connection cannot touch our session.
    assert_eq!(
        h.send(
            "DELETE",
            "/mcp",
            Vec::new(),
            &[("Authorization", &bearer), ("Mcp-Session-Id", &session)]
        )
        .status,
        204
    );
    assert_eq!(
        h.mcp(&t.access, &rpc(9, "tools/list", None), &in_session)
            .status,
        404
    );
    let mine = h.initialize(&t.access, "2025-06-18");
    let other = h.connect_client(true);
    assert_eq!(
        h.mcp(
            &other.access,
            &rpc(10, "tools/list", None),
            &[("Mcp-Session-Id", &mine)]
        )
        .status,
        404
    );
    let other_bearer = format!("Bearer {}", other.access);
    assert_eq!(
        h.send(
            "DELETE",
            "/mcp",
            Vec::new(),
            &[("Authorization", &other_bearer), ("Mcp-Session-Id", &mine)]
        )
        .status,
        404
    );
}

#[test]
fn reading_connection_and_read_only_server() {
    // 1) Read-only grant on a read-write server -> 403 insufficient_scope on write tool.
    let mut h = Harness::new(RemoteOptions::default());
    let t = h.connect_client(false);
    assert_eq!(t.scope, "notes:read");
    let session = h.initialize(&t.access, "2025-06-18");
    let r = h.mcp(
        &t.access,
        &rpc(2, "tools/list", None),
        &[("Mcp-Session-Id", &session)],
    );
    let tools = tool_names(&r);
    assert!(tools.iter().any(|n| n == "brulion_search"));
    assert!(!tools.iter().any(|n| n == "brulion_capture"));

    let mut cap_args = Object::new();
    cap_args.insert("text", "x");
    let mut cap_params = Object::new();
    cap_params.insert("name", "brulion_capture");
    cap_params.insert("arguments", Value::Object(cap_args));
    let r = h.mcp(
        &t.access,
        &rpc(3, "tools/call", Some(cap_params)),
        &[("Mcp-Session-Id", &session)],
    );
    assert_eq!(r.status, 403);
    assert!(
        r.headers
            .value("WWW-Authenticate")
            .contains("error=\"insufficient_scope\"")
    );
    assert!(
        r.headers
            .value("WWW-Authenticate")
            .contains("scope=\"notes:read notes:write\"")
    );

    // Refresh cannot widen scope.
    let r = h.post_form(
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &t.refresh),
            ("client_id", &t.client_id),
            ("scope", "notes:read notes:write"),
        ],
        &[],
    );
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_scope");

    // 2) Server started with read_only = true.
    let mut h_ro = Harness::new(RemoteOptions {
        read_only: true,
        ..RemoteOptions::default()
    });
    let meta = h_ro.send(
        "GET",
        "/.well-known/oauth-protected-resource",
        Vec::new(),
        &[],
    );
    assert_eq!(
        resp_json(&meta).value("scopes_supported").items(),
        &[Value::from("notes:read")]
    );
    let client = h_ro.register_client(CLAUDE_REDIRECT, "Claude");
    let pkce = make_pkce();
    let page = h_ro.authorize(&client, &pkce, CLAUDE_REDIRECT, &[]);
    let req_id = hidden_input(&page.body, "request");
    let csrf = hidden_input(&page.body, "csrf");
    let consent = h_ro.post_form(
        "/authorize",
        &[
            ("request", &req_id),
            ("csrf", &csrf),
            ("action", "signin"),
            ("password", PASSWORD),
        ],
        &[],
    );
    let cbody = from_utf8(&consent.body);
    assert!(cbody.contains("read-only"));
    assert!(!cbody.contains("name=\"write\""));
    let c_csrf = hidden_input(&consent.body, "csrf");
    let allowed = h_ro.post_form(
        "/authorize",
        &[
            ("request", &req_id),
            ("csrf", &c_csrf),
            ("action", "allow"),
            ("write", "on"),
        ],
        &[],
    );
    let code = location_query(&allowed)
        .get("code")
        .cloned()
        .unwrap_or_default();
    let tok = h_ro.exchange(&client, &code, &pkce, CLAUDE_REDIRECT);
    let j = resp_json(&tok);
    assert_eq!(j.value("scope").to_qstring(), "notes:read");
    let access = j.value("access_token").to_qstring();
    let session = h_ro.initialize(&access, "2025-06-18");
    let list = h_ro.mcp(
        &access,
        &rpc(2, "tools/list", None),
        &[("Mcp-Session-Id", &session)],
    );
    assert!(!tool_names(&list).iter().any(|n| n == "brulion_capture"));

    let mut cap_args2 = Object::new();
    cap_args2.insert("text", "x");
    let mut cap_params2 = Object::new();
    cap_params2.insert("name", "brulion_capture");
    cap_params2.insert("arguments", Value::Object(cap_args2));
    let call = h_ro.mcp(
        &access,
        &rpc(3, "tools/call", Some(cap_params2)),
        &[("Mcp-Session-Id", &session)],
    );
    assert_eq!(call.status, 200);
    assert_eq!(
        resp_json(&call)
            .value("error")
            .to_object()
            .value("code")
            .to_int(),
        -32602
    );
}

#[test]
fn modern_2026_requests_and_header_validation() {
    let mut h = Harness::new(RemoteOptions::default());
    let t = h.connect_client(true);

    let mut client_info = Object::new();
    client_info.insert("name", "test");
    let mut meta = Object::new();
    meta.insert("io.modelcontextprotocol/protocolVersion", "2026-07-28");
    meta.insert(
        "io.modelcontextprotocol/clientCapabilities",
        Value::Object(Object::new()),
    );
    meta.insert(
        "io.modelcontextprotocol/clientInfo",
        Value::Object(client_info),
    );

    let send_modern =
        |h: &mut Harness, id: i64, method: &str, mut params: Object, hdrs: &[(&str, &str)]| {
            params.insert("_meta", Value::Object(meta.clone()));
            h.mcp(&t.access, &rpc(id, method, Some(params)), hdrs)
        };

    let r = send_modern(
        &mut h,
        1,
        "server/discover",
        Object::new(),
        &[
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "server/discover"),
        ],
    );
    assert_eq!(r.status, 200);
    let result = resp_json(&r).value("result").to_object();
    assert_eq!(result.value("resultType").to_qstring(), "complete");
    assert!(
        result
            .value("supportedVersions")
            .items()
            .contains(&Value::from("2026-07-28"))
    );
    assert!(result.value("ttlMs").to_integer_or(0) > 0);
    assert_eq!(result.value("cacheScope").to_qstring(), "private");
    assert!(
        result
            .value("_meta")
            .to_object()
            .contains_key("io.modelcontextprotocol/serverInfo")
    );
    assert!(!r.headers.has("Mcp-Session-Id"));

    // tools/list ignores Mcp-Session-Id in modern era.
    let r = send_modern(
        &mut h,
        2,
        "tools/list",
        Object::new(),
        &[
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "tools/list"),
            ("Mcp-Session-Id", "ignored"),
        ],
    );
    assert_eq!(r.status, 200);
    assert!(tool_names(&r).iter().any(|n| n == "brulion_search"));

    // Base64-encoded Mcp-Name header.
    let encoded_name = format!("=?base64?{}?=", base64::encode(b"brulion_search"));
    assert_eq!(
        decode_mcp_header_value(encoded_name.as_bytes()).as_deref(),
        Some("brulion_search")
    );
    assert_eq!(decode_mcp_header_value(b"=?base64?!!!?="), None);
    let mut s_args = Object::new();
    s_args.insert("text", "żółw");
    let mut call_p = Object::new();
    call_p.insert("name", "brulion_search");
    call_p.insert("arguments", Value::Object(s_args));
    let r = send_modern(
        &mut h,
        3,
        "tools/call",
        call_p,
        &[
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "tools/call"),
            ("Mcp-Name", &encoded_name),
        ],
    );
    assert_eq!(r.status, 200);
    assert_eq!(
        resp_json(&r)
            .value("result")
            .to_object()
            .value("resultType")
            .to_qstring(),
        "complete"
    );

    // Header mismatches -> 400 -32020.
    struct MismatchCase<'a> {
        method: &'a str,
        name: Option<&'a str>,
        headers: &'a [(&'a str, &'a str)],
    }
    let mismatch_cases = [
        MismatchCase {
            method: "tools/list",
            name: None,
            headers: &[("Mcp-Method", "tools/list")],
        },
        MismatchCase {
            method: "tools/list",
            name: None,
            headers: &[
                ("MCP-Protocol-Version", "2025-11-25"),
                ("Mcp-Method", "tools/list"),
            ],
        },
        MismatchCase {
            method: "tools/list",
            name: None,
            headers: &[("MCP-Protocol-Version", "2026-07-28")],
        },
        MismatchCase {
            method: "tools/list",
            name: None,
            headers: &[
                ("MCP-Protocol-Version", "2026-07-28"),
                ("Mcp-Method", "tools/call"),
            ],
        },
        MismatchCase {
            method: "tools/call",
            name: Some("brulion_search"),
            headers: &[
                ("MCP-Protocol-Version", "2026-07-28"),
                ("Mcp-Method", "tools/call"),
            ],
        },
        MismatchCase {
            method: "tools/call",
            name: Some("brulion_search"),
            headers: &[
                ("MCP-Protocol-Version", "2026-07-28"),
                ("Mcp-Method", "tools/call"),
                ("Mcp-Name", "brulion_capture"),
            ],
        },
    ];
    for c in mismatch_cases {
        let mut p = Object::new();
        if let Some(n) = c.name {
            p.insert("name", n);
        }
        let res = send_modern(&mut h, 4, c.method, p, c.headers);
        assert_eq!(res.status, 400);
        assert_eq!(
            resp_json(&res)
                .value("error")
                .to_object()
                .value("code")
                .to_int(),
            -32020
        );
    }

    // Unsupported modern version -> 400 -32022 with supported list.
    let mut old_meta = meta.clone();
    old_meta.insert("io.modelcontextprotocol/protocolVersion", "1900-01-01");
    let mut old_p = Object::new();
    old_p.insert("_meta", Value::Object(old_meta));
    let r = h.mcp(
        &t.access,
        &rpc(5, "tools/list", Some(old_p)),
        &[
            ("MCP-Protocol-Version", "1900-01-01"),
            ("Mcp-Method", "tools/list"),
        ],
    );
    assert_eq!(r.status, 400);
    assert_eq!(
        resp_json(&r)
            .value("error")
            .to_object()
            .value("code")
            .to_int(),
        -32022
    );
    assert!(
        resp_json(&r)
            .value("error")
            .to_object()
            .value("data")
            .to_object()
            .value("supported")
            .items()
            .contains(&Value::from("2026-07-28"))
    );

    // Missing capabilities -> 400 -32602.
    let mut no_caps = meta.clone();
    no_caps.remove("io.modelcontextprotocol/clientCapabilities");
    let mut no_caps_p = Object::new();
    no_caps_p.insert("_meta", Value::Object(no_caps));
    let r = h.mcp(
        &t.access,
        &rpc(6, "tools/list", Some(no_caps_p)),
        &[
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "tools/list"),
        ],
    );
    assert_eq!(r.status, 400);
    assert_eq!(
        resp_json(&r)
            .value("error")
            .to_object()
            .value("code")
            .to_int(),
        -32602
    );

    // Unknown method in modern era -> 404 -32601.
    let r = send_modern(
        &mut h,
        7,
        "prompts/list",
        Object::new(),
        &[
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "prompts/list"),
        ],
    );
    assert_eq!(r.status, 404);
    assert_eq!(
        resp_json(&r)
            .value("error")
            .to_object()
            .value("code")
            .to_int(),
        -32601
    );

    // Legacy fallback without session -> 400 -32600.
    let r = h.mcp(&t.access, &rpc(8, "tools/list", None), &[]);
    assert_eq!(r.status, 400);
    assert_eq!(
        resp_json(&r)
            .value("error")
            .to_object()
            .value("code")
            .to_int(),
        -32600
    );
}

#[test]
fn refresh_rotation_expiry_and_revocation() {
    let mut h = Harness::new(RemoteOptions::default());
    let t = h.connect_client(true);

    let r = h.post_form(
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &t.refresh),
            ("client_id", &t.client_id),
        ],
        &[],
    );
    assert_eq!(r.status, 200);
    let access2 = resp_json(&r).value("access_token").to_qstring();
    let refresh2 = resp_json(&r).value("refresh_token").to_qstring();
    assert_ne!(refresh2, t.refresh);
    assert!(!h.initialize(&t.access, "2025-06-18").is_empty());
    assert!(!h.initialize(&access2, "2025-06-18").is_empty());

    // Another client cannot use refresh2.
    let other_id = h.register_client(CLAUDE_REDIRECT, "Other");
    let r = h.post_form(
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh2),
            ("client_id", &other_id),
        ],
        &[],
    );
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_grant");

    // Previous refresh token within grace window (5 s) rotates cleanly.
    h.advance_secs(5);
    let r = h.post_form(
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &t.refresh),
            ("client_id", &t.client_id),
        ],
        &[],
    );
    assert_eq!(r.status, 200);
    let refresh3 = resp_json(&r).value("refresh_token").to_qstring();

    let r = h.post_form(
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh3),
            ("client_id", &t.client_id),
        ],
        &[],
    );
    assert_eq!(r.status, 200);
    let refresh4 = resp_json(&r).value("refresh_token").to_qstring();
    let access4 = resp_json(&r).value("access_token").to_qstring();

    // Reuse of replaced token after grace period revokes the entire grant.
    h.advance_secs(60);
    let r = h.post_form(
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &t.refresh),
            ("client_id", &t.client_id),
        ],
        &[],
    );
    assert_eq!(r.status, 400);
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_grant");
    assert!(h.logs.borrow().iter().any(|l| l.contains("used again")));
    assert_eq!(
        resp_json(&h.post_form(
            "/token",
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh4),
                ("client_id", &t.client_id),
            ],
            &[],
        ))
        .value("error")
        .to_qstring(),
        "invalid_grant"
    );
    assert_eq!(
        h.mcp(&access4, &rpc(1, "tools/list", None), &[]).status,
        401
    );

    // Expiry + external file revocation + RFC 7009 /revoke endpoint.
    let t2 = h.connect_client(true);
    h.advance_secs(3601);
    let r = h.mcp(&t2.access, &rpc(1, "tools/list", None), &[]);
    assert_eq!(r.status, 401);
    assert!(
        r.headers
            .value("WWW-Authenticate")
            .contains("error=\"invalid_token\"")
    );

    let r = h.post_form(
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &t2.refresh),
            ("client_id", &t2.client_id),
        ],
        &[],
    );
    assert_eq!(r.status, 200);
    let access_fresh = resp_json(&r).value("access_token").to_qstring();
    let refresh_fresh = resp_json(&r).value("refresh_token").to_qstring();
    assert!(!h.initialize(&access_fresh, "2025-06-18").is_empty());

    // Another client cannot revoke via /revoke (returns 200 per RFC 7009).
    let stranger = h.register_client(CLAUDE_REDIRECT, "Stranger");
    assert_eq!(
        h.post_form(
            "/revoke",
            &[("token", &refresh_fresh), ("client_id", &stranger)],
            &[]
        )
        .status,
        200
    );
    assert!(!h.initialize(&access_fresh, "2025-06-18").is_empty());

    // Owner client revokes via /revoke.
    assert_eq!(
        h.post_form(
            "/revoke",
            &[("token", &refresh_fresh), ("client_id", &t2.client_id)],
            &[]
        )
        .status,
        200
    );
    assert_eq!(
        h.mcp(&access_fresh, &rpc(2, "tools/list", None), &[])
            .status,
        401
    );

    // External state file clear revokes immediately.
    let t3 = h.connect_client(true);
    let mut external = Store::new(h.auth_file.clone());
    external
        .update(|s| {
            s.grants.clear();
            true
        })
        .expect("clear grants externally");
    assert_eq!(
        h.mcp(&t3.access, &rpc(3, "tools/list", None), &[]).status,
        401
    );

    // Refresh token expiry after 60 days.
    let t4 = h.connect_client(true);
    h.advance_secs(61 * 86400);
    let r = h.post_form(
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &t4.refresh),
            ("client_id", &t4.client_id),
        ],
        &[],
    );
    assert_eq!(resp_json(&r).value("error").to_qstring(), "invalid_grant");
}

struct FakeFetcher {
    fetches: usize,
    last_url: String,
    document: Option<Object>,
}

impl MetadataFetcher for FakeFetcher {
    fn fetch(&mut self, url: &Url) -> MetadataFetchResult {
        self.fetches += 1;
        self.last_url = url.to_encoded();
        match &self.document {
            Some(doc) => Ok((doc.clone(), 300)),
            None => Err("HTTP 404".to_owned()),
        }
    }
}

#[test]
fn metadata_document_clients_and_confidential_client() {
    let mut h = Harness::new(RemoteOptions::default());
    let client_id = "https://claude.ai/oauth/mcp-oauth-client-metadata";
    let mut doc = Object::new();
    doc.insert("client_id", client_id);
    doc.insert("client_name", "Claude");
    doc.insert(
        "redirect_uris",
        Value::Array(vec![Value::from(CLAUDE_REDIRECT)]),
    );
    doc.insert("token_endpoint_auth_method", "none");

    let mut fetcher = FakeFetcher {
        fetches: 0,
        last_url: String::new(),
        document: Some(doc.clone()),
    };

    let pkce = make_pkce();
    let page = h.authorize(client_id, &pkce, CLAUDE_REDIRECT, &[]);
    assert_eq!(page.status, 200);
    assert!(from_utf8(&page.body).contains("<strong>claude.ai</strong>"));
    assert_eq!(fetcher.fetches, 0);

    let r = h.sign_in_and_decide_with_fetcher(&page, "allow", true, &mut fetcher);
    assert_eq!(fetcher.fetches, 1);
    assert_eq!(fetcher.last_url, client_id);
    assert_eq!(r.status, 303);
    let code = location_query(&r).get("code").cloned().unwrap_or_default();
    let tok = h.exchange(client_id, &code, &pkce, CLAUDE_REDIRECT);
    assert_eq!(tok.status, 200);
    assert!(
        !h.initialize(
            &resp_json(&tok).value("access_token").to_qstring(),
            "2025-06-18"
        )
        .is_empty()
    );

    // Cached document avoids refetch and shows client name on consent page.
    let page2 = h.authorize(client_id, &pkce, CLAUDE_REDIRECT, &[]);
    let consent = h.post_form_with_fetcher(
        "/authorize",
        &[
            ("request", &hidden_input(&page2.body, "request")),
            ("csrf", &hidden_input(&page2.body, "csrf")),
            ("action", "signin"),
            ("password", PASSWORD),
        ],
        &[],
        &mut fetcher,
    );
    assert!(from_utf8(&consent.body).contains("<strong>Claude</strong>"));
    assert!(from_utf8(&consent.body).contains("described at claude.ai"));
    assert_eq!(fetcher.fetches, 1);

    // Unlisted redirect, mismatched client_id, fetch error, non-public IP client_id.
    h.advance_secs(3600);
    let p_bad_redir = h.authorize(client_id, &pkce, "https://claude.ai/inny", &[]);
    let r = h.sign_in_and_decide_with_fetcher(&p_bad_redir, "allow", true, &mut fetcher);
    assert_eq!(r.status, 400);
    assert!(from_utf8(&r.body).contains("redirect_uris"));
    assert!(!r.headers.has("Location"));

    doc.insert("client_id", "https://evil.example/c.json");
    fetcher.document = Some(doc);
    h.advance_secs(3600);
    let p_bad_id = h.authorize(client_id, &pkce, CLAUDE_REDIRECT, &[]);
    let r = h.sign_in_and_decide_with_fetcher(&p_bad_id, "allow", true, &mut fetcher);
    assert_eq!(r.status, 400);

    fetcher.document = None;
    h.advance_secs(3600);
    let p_err = h.authorize(client_id, &pkce, CLAUDE_REDIRECT, &[]);
    let r = h.sign_in_and_decide_with_fetcher(&p_err, "allow", true, &mut fetcher);
    assert_eq!(r.status, 400);
    assert!(from_utf8(&r.body).contains("HTTP 404"));

    assert_eq!(
        h.authorize("https://10.0.0.1/c.json", &pkce, CLAUDE_REDIRECT, &[])
            .status,
        400
    );

    // Confidential client with Basic auth.
    let mut conf = Object::new();
    conf.insert(
        "redirect_uris",
        Value::Array(vec![Value::from(CLAUDE_REDIRECT)]),
    );
    conf.insert("client_name", "Poufny");
    conf.insert("token_endpoint_auth_method", "client_secret_basic");
    let reg = h.post_json("/register", &conf, &[]);
    assert_eq!(reg.status, 201);
    let id = resp_json(&reg).value("client_id").to_qstring();
    let secret = resp_json(&reg).value("client_secret").to_qstring();
    assert!(secret.starts_with("bcs_"));

    let pkce2 = make_pkce();
    let p_conf = h.authorize(&id, &pkce2, CLAUDE_REDIRECT, &[]);
    let code_conf = location_query(&h.sign_in_and_decide(&p_conf, "allow", true))
        .get("code")
        .cloned()
        .unwrap_or_default();
    let fields = [
        ("grant_type", "authorization_code"),
        ("code", code_conf.as_str()),
        ("redirect_uri", CLAUDE_REDIRECT),
        ("code_verifier", pkce2.verifier.as_str()),
    ];
    let mut with_id = fields.to_vec();
    with_id.push(("client_id", &id));
    assert_eq!(h.post_form("/token", &with_id, &[]).status, 401);

    let bad_basic = format!(
        "Basic {}",
        base64::encode(format!("{id}:bcs_zly").as_bytes())
    );
    let r = h.post_form("/token", &fields, &[("Authorization", &bad_basic)]);
    assert_eq!(r.status, 401);
    assert!(r.headers.value("WWW-Authenticate").starts_with("Basic"));

    let good_basic = format!(
        "Basic {}",
        base64::encode(format!("{id}:{secret}").as_bytes())
    );
    let r = h.post_form("/token", &fields, &[("Authorization", &good_basic)]);
    assert_eq!(r.status, 200);
    assert!(!resp_json(&r).value("access_token").to_qstring().is_empty());
}

#[test]
fn restart_origin_host_limits_and_start_checks() {
    // Restart keeps connections when public_url + auth_file match.
    let tmp = TempDir::new("restart");
    let auth_file = tmp.join("auth/mcp-remote.json");
    let mut store = Store::new(auth_file.clone());
    store
        .update(|s| {
            s.password = oauth::hash_password(PASSWORD, 1000);
            true
        })
        .expect("init store");
    let mut h1 = Harness::with_options(
        RemoteOptions {
            public_url: "http://localhost:9".to_owned(),
            port: 19001,
            ..RemoteOptions::default()
        },
        Some(tmp),
        Some(auth_file.clone()),
    );
    let t = h1.connect_client(true);
    let Harness {
        _tmp: tmp_back,
        auth_file: af_back,
        ..
    } = h1;
    let mut h2 = Harness::with_options(
        RemoteOptions {
            public_url: "http://localhost:9".to_owned(),
            port: 19002,
            ..RemoteOptions::default()
        },
        Some(tmp_back),
        Some(af_back),
    );
    assert!(!h2.initialize(&t.access, "2025-06-18").is_empty());
    assert_eq!(
        h2.post_form(
            "/token",
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &t.refresh),
                ("client_id", &t.client_id),
            ],
            &[]
        )
        .status,
        200
    );

    // Origin, CORS, Host, pipelining, 100-continue, and ServerLimits.
    let mut h = Harness::new(RemoteOptions {
        allowed_origins: vec!["https://inspector.example".to_owned()],
        max_body_bytes: 64 * 1024,
        limits: ServerLimits {
            header_timeout_ms: 300,
            max_connections_per_peer: 2,
            ..ServerLimits::default()
        },
        ..RemoteOptions::default()
    });
    let t = h.connect_client(true);

    assert_eq!(
        h.mcp(
            &t.access,
            &rpc(1, "initialize", None),
            &[("Origin", "https://evil.example")]
        )
        .status,
        403
    );
    assert_eq!(
        h.mcp(
            &t.access,
            &rpc(1, "initialize", None),
            &[("Origin", "null")]
        )
        .status,
        403
    );
    let r = h.mcp(
        &t.access,
        &rpc(1, "initialize", None),
        &[("Origin", "https://inspector.example")],
    );
    assert_eq!(r.status, 200);
    assert_eq!(
        r.headers.value("Access-Control-Allow-Origin"),
        "https://inspector.example"
    );
    assert!(
        r.headers
            .value("Access-Control-Expose-Headers")
            .contains("Mcp-Session-Id")
    );

    let pre = h.send(
        "OPTIONS",
        "/mcp",
        Vec::new(),
        &[
            ("Origin", "https://inspector.example"),
            ("Access-Control-Request-Method", "POST"),
        ],
    );
    assert_eq!(pre.status, 204);
    assert!(
        pre.headers
            .value("Access-Control-Allow-Headers")
            .contains("Authorization")
    );
    assert_eq!(
        h.send(
            "OPTIONS",
            "/mcp",
            Vec::new(),
            &[("Origin", "https://evil.example")]
        )
        .status,
        403
    );

    // Metadata allows any origin (*).
    let meta = h.send(
        "GET",
        "/.well-known/oauth-protected-resource",
        Vec::new(),
        &[("Origin", "https://evil.example")],
    );
    assert_eq!(meta.status, 200);
    assert_eq!(meta.headers.value("Access-Control-Allow-Origin"), "*");

    // DNS rebinding Host -> 421.
    let bad_host = format!(
        "GET / HTTP/1.1\r\nHost: evil.example:{}\r\nConnection: close\r\n\r\n",
        h.port
    );
    let (ans, _) = h.raw_wire(10, bad_host.as_bytes(), 1000);
    assert!(ans.starts_with(b"HTTP/1.1 421 "));

    // Keep-alive pipelining & Expect: 100-continue over the byte state machine.
    let host_hdr = format!("Host: 127.0.0.1:{}\r\n", h.port);
    let piped = format!(
        "GET /.well-known/oauth-protected-resource HTTP/1.1\r\n{host_hdr}\r\nGET /nie HTTP/1.1\r\n{host_hdr}Connection: close\r\n\r\n"
    );
    let (ans, closed) = h.raw_wire(11, piped.as_bytes(), 1100);
    let ans_text = from_utf8(&ans);
    assert!(ans_text.starts_with("HTTP/1.1 200 "));
    assert!(ans_text.contains("HTTP/1.1 404 "));
    assert!(closed);

    let cont = format!(
        "POST /token HTTP/1.1\r\n{host_hdr}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: 3\r\nExpect: 100-continue\r\nConnection: close\r\n\r\na=1"
    );
    let (ans, _) = h.raw_wire(12, cont.as_bytes(), 1200);
    assert!(ans.starts_with(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 4"));

    // Slowloris header timeout -> 408.
    let slow = format!("GET / HTTP/1.1\r\n{host_hdr}X-Slow: 1\r\n");
    h.server
        .accept(13, HostAddress::parse("127.0.0.1"), 55556, 2000);
    h.server.receive(13, slow.as_bytes(), 2000);
    let _ = h.server.take_transport_actions();
    h.server.poll(2500);
    let acts = h.server.take_transport_actions();
    let wrote_408 = acts.iter().any(|a| match a {
        RemoteTransportAction::Write { conn, bytes } => {
            *conn == 13 && bytes.starts_with(b"HTTP/1.1 408 ")
        }
        _ => false,
    });
    assert!(wrote_408);
    h.server.disconnect(13);

    // Per-peer connection limit -> 3rd concurrent connection gets 503.
    h.server
        .accept(20, HostAddress::parse("127.0.0.1"), 1, 3000);
    h.server
        .accept(21, HostAddress::parse("127.0.0.1"), 2, 3000);
    let _ = h.server.take_transport_actions();
    h.server
        .accept(22, HostAddress::parse("127.0.0.1"), 3, 3000);
    let acts = h.server.take_transport_actions();
    assert!(acts.iter().any(|a| match a {
        RemoteTransportAction::Write { conn, bytes } => {
            *conn == 22 && bytes.starts_with(b"HTTP/1.1 503 ")
        }
        _ => false,
    }));
    h.server.disconnect(20);
    h.server.disconnect(21);

    // Start checks: missing password, bad public URLs, wildcard without --public-url, proxy mount path.
    let mem = Rc::new(RefCell::new(MemStateFs::new()));
    let mut ctx = Context::new();
    ctx.globals.vault = h.vault.clone();
    ctx.globals.state_dir = h._tmp.join("state2");
    ctx.resolve_vault().expect("resolve vault");

    let mut no_pw = RemoteMcpServer::with_seams(
        Box::new(DispatcherBackend::new(ctx)),
        RemoteOptions {
            auth_file: "/missing/mcp-remote.json".to_owned(),
            ..RemoteOptions::default()
        },
        mem.clone(),
        h.clock.clone(),
    );
    let err = no_pw.start(18780).unwrap_err();
    assert!(err.contains("password"));

    let mut store_mem = Store::with_fs("/auth/mcp-remote.json", mem.clone());
    store_mem
        .update(|s| {
            s.password = oauth::hash_password(PASSWORD, 1000);
            true
        })
        .expect("write mem auth");

    for bad_url in [
        "http://notes.example.com",
        "ftp://a.example",
        "https://a.example/?x=1",
    ] {
        let mut ctx2 = Context::new();
        ctx2.globals.vault = h.vault.clone();
        ctx2.resolve_vault().expect("resolve");
        let mut s = RemoteMcpServer::with_seams(
            Box::new(DispatcherBackend::new(ctx2)),
            RemoteOptions {
                auth_file: "/auth/mcp-remote.json".to_owned(),
                public_url: bad_url.to_owned(),
                ..RemoteOptions::default()
            },
            mem.clone(),
            h.clock.clone(),
        );
        assert!(s.start(18780).is_err(), "expected failure for {bad_url}");
    }

    let mut ctx3 = Context::new();
    ctx3.globals.vault = h.vault.clone();
    ctx3.resolve_vault().expect("resolve");
    let mut any_addr = RemoteMcpServer::with_seams(
        Box::new(DispatcherBackend::new(ctx3)),
        RemoteOptions {
            auth_file: "/auth/mcp-remote.json".to_owned(),
            address: HostAddress::parse("0.0.0.0"),
            ..RemoteOptions::default()
        },
        mem,
        h.clock.clone(),
    );
    assert!(any_addr.start(18780).unwrap_err().contains("--public-url"));

    // Proxy mount path `/brulion/mcp`.
    let mut h_proxy = Harness::new(RemoteOptions {
        public_url: "https://notes.example.com/brulion/mcp".to_owned(),
        allowed_hosts: vec!["127.0.0.1".to_owned()],
        ..RemoteOptions::default()
    });
    assert_eq!(
        h_proxy.server.endpoint(),
        "https://notes.example.com/brulion/mcp"
    );
    assert_eq!(h_proxy.server.issuer(), "https://notes.example.com/brulion");
    let r = h_proxy.send(
        "GET",
        "/.well-known/oauth-protected-resource/brulion/mcp",
        Vec::new(),
        &[],
    );
    assert_eq!(
        resp_json(&r).value("resource").to_qstring(),
        "https://notes.example.com/brulion/mcp"
    );
    let r = h_proxy.send(
        "GET",
        "/brulion/.well-known/openid-configuration",
        Vec::new(),
        &[],
    );
    assert_eq!(
        resp_json(&r).value("token_endpoint").to_qstring(),
        "https://notes.example.com/brulion/token"
    );
    assert_eq!(
        h_proxy
            .send(
                "GET",
                "/.well-known/oauth-authorization-server/brulion",
                Vec::new(),
                &[]
            )
            .status,
        200
    );
    let r = h_proxy.send(
        "POST",
        "/brulion/mcp",
        b"{}".to_vec(),
        &[("Content-Type", "application/json")],
    );
    assert_eq!(r.status, 401);
    assert!(r.headers.value("WWW-Authenticate").contains(
        "resource_metadata=\"https://notes.example.com/brulion/.well-known/oauth-protected-resource\""
    ));
    assert_eq!(
        h_proxy
            .send(
                "POST",
                "/mcp",
                b"{}".to_vec(),
                &[("Content-Type", "application/json")]
            )
            .status,
        401
    );
}

#[derive(Default)]
struct RecordingTlsLoader {
    loads: Rc<RefCell<Vec<(String, String)>>>,
}

impl TlsLoader for RecordingTlsLoader {
    fn load_pem(&mut self, cert_path: &str, key_path: &str) -> Result<(), String> {
        self.loads
            .borrow_mut()
            .push((cert_path.to_owned(), key_path.to_owned()));
        Ok(())
    }
}

#[test]
fn tls_hot_reload_and_companion_commands() {
    let mem = Rc::new(RefCell::new(MemStateFs::new()));
    mem.borrow_mut().insert_file(
        "/tls/cert.pem",
        b"-----BEGIN CERTIFICATE-----\n1\n".to_vec(),
    );
    mem.borrow_mut()
        .insert_file("/tls/key.pem", b"-----BEGIN PRIVATE KEY-----\n1\n".to_vec());
    let fs_handle: FsHandle = mem.clone();

    // Companion command: set_remote_password, load_password_file, list_remote_clients, revoke_remote_clients.
    let short = set_remote_password(
        fs_handle.clone(),
        "/state/mcp.json",
        "short",
        false,
        false,
        Some(1000),
    );
    assert_eq!(short.error.as_ref().map(|e| e.exit), Some(EXIT_USAGE));

    let printed = set_remote_password(
        fs_handle.clone(),
        "/state/mcp.json",
        PASSWORD,
        true,
        false,
        Some(1000),
    );
    assert!(printed.error.is_none());
    let hash = printed.value.to_object().value("hash").to_qstring();
    assert!(oauth::is_password_hash(&hash));

    let set_res = set_remote_password(
        fs_handle.clone(),
        "/state/mcp.json",
        PASSWORD,
        false,
        false,
        Some(1000),
    );
    assert!(set_res.error.is_none());

    mem.borrow_mut()
        .write_private_atomic("/state/pw.txt", format!("{hash}\n").as_bytes())
        .expect("write pw file");
    assert_eq!(
        load_password_file(&fs_handle, "/state/pw.txt", 1000).expect("load hash"),
        hash
    );

    let list = list_remote_clients(fs_handle.clone(), "/state/mcp.json", 1_000_000);
    assert!(list.error.is_none());
    assert!(list.value.to_object().value("passwordSet").to_bool());
    assert!(list.text.contains("No connections."));

    let rev_missing = revoke_remote_clients(fs_handle.clone(), "/state/mcp.json", "no-such", false);
    assert_eq!(
        rev_missing.error.as_ref().map(|e| e.exit),
        Some(EXIT_NOT_FOUND)
    );
    let rev_all = revoke_remote_clients(fs_handle.clone(), "/state/mcp.json", "", true);
    assert!(rev_all.error.is_none());

    assert_eq!(
        parse_listen_address("localhost"),
        Some(HostAddress::parse("127.0.0.1"))
    );
    assert_eq!(
        parse_listen_address("*"),
        Some(HostAddress::parse("0.0.0.0"))
    );
    assert!(parse_listen_address("not an address").is_none());

    // TLS loader + hot reload when mtime changes.
    let tmp = TempDir::new("tls");
    let vault = tmp.join("Notatki");
    fs::create_dir_all(&vault).expect("mkdir vault");
    let mut ctx = Context::new();
    ctx.globals.vault = vault;
    ctx.resolve_vault().expect("resolve");

    let loads = Rc::new(RefCell::new(Vec::new()));
    let clock = Arc::new(FixedClock::new(
        civil::date(2026, 10, 14).at(10, 30, 0, 0),
        1_791_973_800_000,
    ));
    let mut server = RemoteMcpServer::with_seams(
        Box::new(DispatcherBackend::new(ctx)),
        RemoteOptions {
            auth_file: "/state/mcp.json".to_owned(),
            tls_certificate: "/tls/cert.pem".to_owned(),
            tls_key: "/tls/key.pem".to_owned(),
            ..RemoteOptions::default()
        },
        fs_handle,
        clock,
    );
    server.set_tls_loader(Box::new(RecordingTlsLoader {
        loads: loads.clone(),
    }));
    server.start(18443).expect("start tls server");
    assert!(server.is_tls());
    assert!(server.issuer().starts_with("https://127.0.0.1:18443"));
    assert_eq!(loads.borrow().len(), 1);

    // Unchanged mtime -> no reload.
    server.maintain();
    assert_eq!(loads.borrow().len(), 1);

    // Updated mtime -> reloads certificate and logs.
    mem.borrow_mut().insert_file(
        "/tls/cert.pem",
        b"-----BEGIN CERTIFICATE-----\n2\n".to_vec(),
    );
    server.maintain();
    assert_eq!(loads.borrow().len(), 2);
    assert!(
        server
            .take_transport_actions()
            .iter()
            .any(|a| matches!(a, RemoteTransportAction::Log(s) if s.contains("reloaded")))
    );

    // Without an attached TlsLoader, TLS startup MUST fail instead of silently serving plaintext.
    let mut ctx_no_tls = Context::new();
    ctx_no_tls.globals.vault = tmp.join("Notatki");
    ctx_no_tls.resolve_vault().expect("resolve");
    let mut no_loader_server = RemoteMcpServer::with_seams(
        Box::new(DispatcherBackend::new(ctx_no_tls)),
        RemoteOptions {
            auth_file: "/state/mcp.json".to_owned(),
            tls_certificate: "/tls/cert.pem".to_owned(),
            tls_key: "/tls/key.pem".to_owned(),
            ..RemoteOptions::default()
        },
        mem.clone(),
        Arc::new(FixedClock::new(
            civil::date(2026, 10, 14).at(10, 30, 0, 0),
            1_791_973_800_000,
        )),
    );
    let err = no_loader_server
        .start(18444)
        .expect_err("TLS without a TlsLoader must be rejected");
    assert!(err.contains("has no TLS"), "{err}");
    assert!(!no_loader_server.is_tls());
}
