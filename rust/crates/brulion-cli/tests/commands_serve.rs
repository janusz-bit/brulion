//! Integration tests for the server, OAuth, ACP host, ACP stdio agent, webhook server, and ACP
//! usage commands wired from `brulion-cli-serve` into `brulion-cli`:
//! `mcp.{serve,password,clients,revoke}`, `acp.{serve,pair,clients,revoke,grant,agent,usage}`, and
//! `app.hooks.serve`, plus the 187/187 registry completeness invariant.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use brulion_acp::{Scope, Scopes};
use brulion_cli::commands::{find_handler, handler_for};
use brulion_cli::registry::{commands, find_command};
use brulion_cli::{Context, Streams, execute, run};
use brulion_cli_serve::acp::host::{HostStateStore, PairedDevice, secret_hash};
use brulion_cli_serve::oauth::{self, Client, Grant, Store, Token};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-cli-serve-wire-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn join(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }

    fn join_str(&self, rel: &str) -> String {
        self.path.join(rel).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn empty_context() -> Context {
    Context::new().with_environment(Box::new(|_| None))
}

fn cli_with(context: Context, words: &[&str], stdin: &str) -> (i32, String, String) {
    let mut argv = vec!["brulion-cli".to_owned()];
    argv.extend(words.iter().map(|w| (*w).to_owned()));
    let mut input = Cursor::new(stdin.as_bytes().to_vec());
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let code = {
        let mut streams = Streams {
            stdin: &mut input,
            stdout: &mut out,
            stderr: &mut err,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        run(&argv, context, &mut streams)
    };
    (
        code,
        String::from_utf8(out).expect("UTF-8 stdout"),
        String::from_utf8(err).expect("UTF-8 stderr"),
    )
}

fn json(text: &str) -> Object {
    match parse(text.as_bytes()) {
        Ok(Value::Object(o)) => o,
        other => panic!("expected JSON object: {other:?}: {text}"),
    }
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, bytes).expect("write file");
}

fn http_get_loopback(port: u16, path: &str, auth_header: Option<&str>) -> String {
    let addr = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(&addr).expect("connect loopback server");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set read timeout");
    let auth = match auth_header {
        Some(h) => format!("Authorization: {h}\r\n"),
        None => String::new(),
    };
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\n{auth}Connection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).expect("write HTTP GET");
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).expect("read HTTP response");
    String::from_utf8_lossy(&resp).into_owned()
}

// ---- 1. Registry completeness (203/203 commands mapped, zero `not_ported`) ----------------------

#[test]
fn all_registered_commands_have_real_handlers() {
    let all = commands();
    assert_eq!(all.len(), 203);
    for cmd in all {
        assert!(
            find_handler(cmd.def.id).is_some(),
            "command {} has no real handler",
            cmd.def.id
        );
    }
    assert!(find_handler("unknown.command").is_none());

    // Direct `execute()` on server/stdio commands returns `not_a_tool` (exit 2), never `not_ported`.
    for id in ["mcp.serve", "acp.serve", "acp.agent", "app.hooks.serve"] {
        let cmd = find_command(id).expect("registered command");
        let tmp = TempDir::new("exec");
        let mut ctx = empty_context();
        ctx.globals.vault = tmp.path.to_string_lossy().into_owned();
        let res = execute(&mut ctx, cmd, &Object::new());
        let err = res.error.expect("server command is not a tool");
        assert_eq!(err.exit, 2, "{id}");
        assert_eq!(err.code, "not_a_tool", "{id}");
    }

    // Unknown command still falls back to `not_ported` via `handler_for`.
    let fallback_cmd = find_command("version").expect("version");
    let mut ctx = empty_context();
    let mut call = brulion_cli::Call::new(&mut ctx, fallback_cmd, Object::new());
    let fallback = handler_for("no.such.command")(&mut call);
    assert_eq!(
        fallback.error.as_ref().map(|e| e.code.as_str()),
        Some("not_ported")
    );
}

// ---- 2. `mcp password`, `mcp clients`, `mcp revoke` --------------------------------------------

#[test]
fn mcp_password_clients_and_revoke_round_trip() {
    let tmp = TempDir::new("mcp-mgmt");
    let auth_file = tmp.join_str("state/mcp-remote.json");

    // Missing --stdin -> password_needs_stdin (exit 2).
    let (code, out, _) = cli_with(
        empty_context(),
        &["mcp", "password", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "password_needs_stdin"
    );

    // Too short password -> password_too_short (exit 2).
    let mut ctx = empty_context();
    ctx.set_stdin("krótkie\n");
    let (code, out, _) = cli_with(
        ctx,
        &["--stdin", "mcp", "password", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "password_too_short"
    );

    // --print-hash prints a PBKDF2-SHA256 hash without writing the state file.
    let mut ctx = empty_context();
    ctx.set_stdin("Hasło do notatek 1\n");
    let (code, out, _) = cli_with(ctx, &["--stdin", "mcp", "password", "--print-hash"], "");
    assert_eq!(code, 0, "{out}");
    let printed_hash = json(&out).value("result").get("hash").to_qstring();
    assert!(
        printed_hash.starts_with("pbkdf2-sha256$600000$"),
        "{printed_hash}"
    );
    assert!(!Path::new(&auth_file).exists());

    // --dry-run creates nothing.
    let mut ctx = empty_context();
    ctx.set_stdin("Hasło do notatek 1\n");
    let (code, out, _) = cli_with(
        ctx,
        &[
            "--stdin",
            "--dry-run",
            "mcp",
            "password",
            "--auth-file",
            &auth_file,
        ],
        "",
    );
    assert_eq!(code, 0, "{out}");
    assert!(json(&out).value("result").get("dryRun").to_bool());
    assert!(!Path::new(&auth_file).exists());

    // Real password write persists the OAuth state file.
    let mut ctx = empty_context();
    ctx.set_stdin("Hasło do notatek 1\n");
    let (code, out, _) = cli_with(
        ctx,
        &["--stdin", "mcp", "password", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let res = json(&out).value("result").to_object();
    assert!(res.value("changed").to_bool());
    assert_eq!(res.value("authFile").to_qstring(), auth_file);
    assert!(Path::new(&auth_file).is_file());

    // `mcp clients` on freshly initialized state: passwordSet=true, 0 connections.
    let (code, out, _) = cli_with(
        empty_context(),
        &["mcp", "clients", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let res = json(&out).value("result").to_object();
    assert!(res.value("passwordSet").to_bool());
    assert!(res.value("connections").to_array().is_empty());

    let (code, text, _) = cli_with(
        empty_context(),
        &[
            "--format",
            "text",
            "mcp",
            "clients",
            "--auth-file",
            &auth_file,
        ],
        "",
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("No connections."), "{text}");

    // Seed two OAuth connections and one registered client into the state file.
    let mut store = Store::new(auth_file.as_str());
    store
        .update(|s| {
            s.clients.push(Client {
                id: "bcl_claude".to_owned(),
                name: "Claude Desktop".to_owned(),
                redirect_uris: vec!["https://claude.ai/api/mcp/auth_callback".to_owned()],
                created: Some(1_791_970_000_000),
                ..Client::default()
            });
            s.grants.push(Grant {
                id: "bgr_one".to_owned(),
                client_id: "bcl_claude".to_owned(),
                client_name: "Claude Desktop".to_owned(),
                redirect_uri: "https://claude.ai/api/mcp/auth_callback".to_owned(),
                scopes: vec!["notes:read".to_owned(), "notes:write".to_owned()],
                created: Some(1_791_970_000_000),
                last_used: Some(1_791_973_000_000),
                refresh: Token {
                    hash: "h_ref_1".to_owned(),
                    expires: Some(1_893_456_000_000),
                },
                ..Grant::default()
            });
            s.grants.push(Grant {
                id: "bgr_two".to_owned(),
                client_id: "https://chatgpt.com/mcp".to_owned(),
                client_name: "ChatGPT".to_owned(),
                client_kind: "metadata".to_owned(),
                redirect_uri: "https://chatgpt.com/callback".to_owned(),
                scopes: vec!["notes:read".to_owned()],
                created: Some(1_791_971_000_000),
                last_used: Some(1_791_973_500_000),
                refresh: Token {
                    hash: "h_ref_2".to_owned(),
                    expires: Some(1_893_456_000_000),
                },
                ..Grant::default()
            });
            true
        })
        .expect("seed oauth grants");

    // `mcp clients` lists both grants.
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "mcp",
            "clients",
            "--auth-file",
            &auth_file,
            "--now",
            "2026-10-14 10:30",
        ],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let conns = json(&out).value("result").get("connections").to_array();
    assert_eq!(conns.len(), 2);
    assert_eq!(conns[0].get("id").to_qstring(), "bgr_one");
    assert_eq!(conns[0].get("returnsTo").to_qstring(), "claude.ai");
    assert!(conns[0].get("write").to_bool());
    assert!(!conns[1].get("write").to_bool());

    // `mcp revoke` usage and not_found checks.
    let (code, out, _) = cli_with(
        empty_context(),
        &["mcp", "revoke", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "revoke_what"
    );

    let (code, out, _) = cli_with(
        empty_context(),
        &["mcp", "revoke", "bgr_missing", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 3, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "not_found"
    );

    // Revoke one connection by id.
    let (code, out, _) = cli_with(
        empty_context(),
        &["mcp", "revoke", "bgr_one", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let revoked = json(&out).value("result").get("revoked").to_array();
    assert_eq!(revoked, vec![Value::from("bgr_one")]);

    // Revoke all remaining connections.
    let (code, out, _) = cli_with(
        empty_context(),
        &["mcp", "revoke", "--all", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let revoked = json(&out).value("result").get("revoked").to_array();
    assert_eq!(revoked, vec![Value::from("bgr_two")]);

    let (code, out, _) = cli_with(
        empty_context(),
        &["mcp", "clients", "--auth-file", &auth_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        json(&out)
            .value("result")
            .get("connections")
            .to_array()
            .is_empty()
    );
}

// ---- 3. `acp pair`, `acp clients`, `acp grant`, `acp revoke` -----------------------------------

#[test]
fn acp_pair_clients_grant_and_revoke_round_trip() {
    let tmp = TempDir::new("acp-mgmt");
    let state_file = tmp.join_str("state/acp-remote.json");

    // --dry-run does not create the state file.
    let (code, out, _) = cli_with(
        empty_context(),
        &["--dry-run", "acp", "pair", "--state-file", &state_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    assert!(json(&out).value("result").get("dryRun").to_bool());
    assert!(!Path::new(&state_file).exists());

    // Seed public URL so `acp pair` produces a pairing link and terminal QR code.
    let mut store = HostStateStore::with_std_fs(state_file.as_str());
    store
        .update(|s| {
            s.public_url = "https://agent.example.com".to_owned();
            true
        })
        .expect("seed host state");

    // `acp pair` in JSON.
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "pair",
            "--state-file",
            &state_file,
            "--now",
            "2026-10-14 10:30",
        ],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let res = json(&out).value("result").to_object();
    let pairing_code = res.value("code").to_qstring();
    assert_eq!(pairing_code.len(), 9, "{pairing_code}");
    assert_eq!(pairing_code.as_bytes()[4], b'-');
    assert_eq!(res.value("url").to_qstring(), "https://agent.example.com");
    assert!(
        res.value("link")
            .to_qstring()
            .starts_with("brulion://pair?"),
        "{}",
        res.value("link").to_qstring()
    );

    // `acp pair` in text includes QR blocks, code, and address.
    let (code, text, _) = cli_with(
        empty_context(),
        &[
            "--format",
            "text",
            "acp",
            "pair",
            "--state-file",
            &state_file,
        ],
        "",
    );
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains('█') || text.contains('▀') || text.contains('▄'),
        "expected terminal QR in text output: {text}"
    );
    assert!(text.contains("Pairing code:"), "{text}");
    assert!(
        text.contains("Address: https://agent.example.com"),
        "{text}"
    );

    // `acp clients` shows pairingCodeValid=true and empty device list.
    let (code, out, _) = cli_with(
        empty_context(),
        &["acp", "clients", "--state-file", &state_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let res = json(&out).value("result").to_object();
    assert!(res.value("pairingCodeValid").to_bool());
    assert!(res.value("devices").to_array().is_empty());

    // Seed two paired devices into the host state file.
    store
        .update(|s| {
            s.devices.push(PairedDevice {
                id: "dev_phone".to_owned(),
                name: "Telefon".to_owned(),
                token_hash: secret_hash("tok-phone"),
                created_ms: Some(1_791_970_000_000),
                last_used_ms: Some(1_791_973_000_000),
                scopes: Scopes::ALL,
            });
            s.devices.push(PairedDevice {
                id: "dev_tablet".to_owned(),
                name: "Tablet".to_owned(),
                token_hash: secret_hash("tok-tablet"),
                created_ms: Some(1_791_971_000_000),
                last_used_ms: Some(1_791_973_500_000),
                scopes: Scopes::of(Scope::See),
            });
            true
        })
        .expect("seed paired devices");

    // `acp clients` lists both devices.
    let (code, out, _) = cli_with(
        empty_context(),
        &["acp", "clients", "--state-file", &state_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let devices = json(&out).value("result").get("devices").to_array();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].get("id").to_qstring(), "dev_phone");
    assert_eq!(devices[1].get("id").to_qstring(), "dev_tablet");

    // `acp grant` replaces scopes; invalid scope -> exit 2; missing device -> exit 3.
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "grant",
            "dev_phone",
            "see,steer",
            "--state-file",
            &state_file,
        ],
        "",
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        json(&out).value("result").get("scopes").to_array(),
        vec![Value::from("see"), Value::from("steer")]
    );

    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "grant",
            "dev_phone",
            "bogus",
            "--state-file",
            &state_file,
        ],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_scope"
    );

    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "grant",
            "dev_none",
            "see",
            "--state-file",
            &state_file,
        ],
        "",
    );
    assert_eq!(code, 3, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "not_found"
    );

    // `acp revoke --scope steer` removes only `steer`, keeping `dev_phone` paired with `see`.
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "revoke",
            "dev_phone",
            "--scope",
            "steer",
            "--state-file",
            &state_file,
        ],
        "",
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        json(&out).value("result").get("revokedScope").to_qstring(),
        "steer"
    );

    // Unpair one device.
    let (code, out, _) = cli_with(
        empty_context(),
        &["acp", "revoke", "dev_phone", "--state-file", &state_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        json(&out).value("result").get("revoked").to_array(),
        vec![Value::from("dev_phone")]
    );

    // Unpair all remaining devices and invalidate active pairing code.
    let (code, out, _) = cli_with(
        empty_context(),
        &["acp", "revoke", "--all", "--state-file", &state_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        json(&out).value("result").get("revoked").to_array(),
        vec![Value::from("dev_tablet")]
    );

    let (code, out, _) = cli_with(
        empty_context(),
        &["acp", "clients", "--state-file", &state_file],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let res = json(&out).value("result").to_object();
    assert!(res.value("devices").to_array().is_empty());
    assert!(!res.value("pairingCodeValid").to_bool());
}

// ---- 4. `acp usage` ----------------------------------------------------------------------------

fn claude_usage_line(id: &str, ts: &str, cwd: &str, input: i64, output: i64) -> String {
    let mut usage = Object::new();
    usage.insert("input_tokens", input);
    usage.insert("output_tokens", output);
    let mut msg = Object::new();
    msg.insert("id", format!("msg_{id}"));
    msg.insert("model", "claude-opus-5-5");
    msg.insert("usage", usage);
    let mut row = Object::new();
    row.insert("type", "assistant");
    row.insert("timestamp", ts);
    row.insert("cwd", cwd);
    row.insert("requestId", format!("req_{id}"));
    row.insert("message", msg);
    format!("{}\n", to_json(&Value::Object(row), JsonFormat::Compact))
}

#[test]
fn acp_usage_reads_seeded_logs_and_validates_flags() {
    let tmp = TempDir::new("acp-usage");
    let home = tmp.join("home");
    let notebook = tmp.join("Notatki Żółwia");
    let claude_dir = tmp.join("claude-cfg");
    let codex_dir = tmp.join("codex-home");
    let cache_dir = tmp.join("cache");
    fs::create_dir_all(&home).expect("mkdir home");
    fs::create_dir_all(&notebook).expect("mkdir notebook");
    fs::create_dir_all(&cache_dir).expect("mkdir cache");

    let nb_str = notebook.to_string_lossy().into_owned();
    let claude_log = claude_dir.join("projects/-x-Notatki/session.jsonl");
    let mut claude_text = String::new();
    claude_text.push_str(&claude_usage_line(
        "1",
        "2026-11-24T10:00:00Z",
        &nb_str,
        300,
        100,
    ));
    claude_text.push_str(&claude_usage_line(
        "2",
        "2026-11-23T10:00:00Z",
        "/other/project",
        1000,
        200,
    ));
    write_file(&claude_log, claude_text.as_bytes());

    let make_ctx = || {
        let home_s = home.to_string_lossy().into_owned();
        let claude_s = claude_dir.to_string_lossy().into_owned();
        let codex_s = codex_dir.to_string_lossy().into_owned();
        let cache_s = cache_dir.to_string_lossy().into_owned();
        Context::new().with_environment(Box::new(move |name| match name {
            "HOME" => Some(home_s.clone()),
            "CLAUDE_CONFIG_DIR" => Some(claude_s.clone()),
            "CODEX_HOME" => Some(codex_s.clone()),
            "XDG_CACHE_HOME" => Some(cache_s.clone()),
            _ => None,
        }))
    };

    // Full JSON output across all projects.
    let (code, out, _) = cli_with(
        make_ctx(),
        &["acp", "usage", "--now", "2026-11-24 12:00"],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let res = json(&out).value("result").to_object();
    assert_eq!(res.value("days").to_int(), 30);
    let agents = res.value("agents").to_array();
    assert_eq!(agents.len(), 2);
    assert_eq!(agents[0].get("agent").to_qstring(), "claude");
    assert!(agents[0].get("found").to_bool());
    assert_eq!(agents[0].get("total").get("tokens").to_int(), 1600);
    assert_eq!(agents[0].get("total").get("requests").to_int(), 2);

    // Filtered to `--agent claude --notebook --vault <notebook>`.
    let (code, out, _) = cli_with(
        make_ctx(),
        &[
            "acp",
            "usage",
            "--agent",
            "claude",
            "--days",
            "7",
            "--notebook",
            "--vault",
            &nb_str,
            "--now",
            "2026-11-24 12:00",
        ],
        "",
    );
    assert_eq!(code, 0, "{out}");
    let res = json(&out).value("result").to_object();
    assert_eq!(res.value("folder").to_qstring(), nb_str);
    let agents = res.value("agents").to_array();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].get("total").get("tokens").to_int(), 400);

    // Text output format.
    let (code, text, _) = cli_with(
        make_ctx(),
        &[
            "--format",
            "text",
            "acp",
            "usage",
            "--agent",
            "claude",
            "--now",
            "2026-11-24 12:00",
        ],
        "",
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("The last 30 days"), "{text}");
    assert!(text.contains("Claude Code"), "{text}");

    // Argument validation errors.
    let (code, out, _) = cli_with(make_ctx(), &["acp", "usage", "--days", "0"], "");
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_days"
    );

    let (code, out, _) = cli_with(make_ctx(), &["acp", "usage", "--notebook", "--all"], "");
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_scope"
    );
}

// ---- 5. `mcp serve` validation + live loopback HTTP smoke test ---------------------------------

#[test]
fn mcp_serve_validation_and_live_http_smoke() {
    let tmp = TempDir::new("mcp-serve");
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    let auth_file = tmp.join_str("state/mcp-remote.json");
    fs::create_dir_all(&vault).expect("mkdir vault");
    write_file(&tmp.join("Notatki/Ogród.md"), "- żółw\n".as_bytes());

    // Invalid listen IP -> bad_listen (exit 2).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "mcp",
            "serve",
            "--vault",
            &vault,
            "--state-dir",
            &state_dir,
            "--listen",
            "not-an-ip",
        ],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_listen"
    );

    // Invalid port -> bad_port (exit 2).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "mcp",
            "serve",
            "--vault",
            &vault,
            "--state-dir",
            &state_dir,
            "--port",
            "70000",
        ],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_port"
    );

    // Missing TLS pair -> cannot_serve (exit 5).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "mcp",
            "serve",
            "--vault",
            &vault,
            "--auth-file",
            &auth_file,
            "--tls-cert",
            "/tmp/only-cert.pem",
        ],
        "",
    );
    assert_eq!(code, 5, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "cannot_serve"
    );

    // Wildcard without --public-url -> cannot_serve (exit 5).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "mcp",
            "serve",
            "--vault",
            &vault,
            "--auth-file",
            &auth_file,
            "--listen",
            "0.0.0.0",
        ],
        "",
    );
    assert_eq!(code, 5, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "cannot_serve"
    );

    // Missing password -> cannot_serve (exit 5).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "mcp",
            "serve",
            "--vault",
            &vault,
            "--auth-file",
            &auth_file,
            "--port",
            "0",
        ],
        "",
    );
    assert_eq!(code, 5, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "cannot_serve"
    );

    // Seed a fast-iteration password hash so we can start the real TCP server and query metadata.
    let mut store = Store::new(auth_file.as_str());
    store
        .update(|s| {
            s.password = oauth::hash_password("Hasło właściciela 1", 1000);
            true
        })
        .expect("seed password");

    let stop = Arc::new(AtomicBool::new(false));
    let client_stop = Arc::clone(&stop);
    let client_resp: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let client_resp_out = Arc::clone(&client_resp);
    let client_handle: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
    let client_handle_in = Arc::clone(&client_handle);

    let ctx = empty_context()
        .with_stop_signal(stop)
        .with_on_listening(Box::new(move |port| {
            let stop_flag = Arc::clone(&client_stop);
            let resp_slot = Arc::clone(&client_resp_out);
            let handle = thread::spawn(move || {
                let raw = http_get_loopback(port, "/.well-known/oauth-protected-resource", None);
                *resp_slot.lock().expect("lock resp") = Some(raw);
                stop_flag.store(true, Ordering::Relaxed);
            });
            *client_handle_in.lock().expect("lock handle") = Some(handle);
        }));

    let (code, out, err) = cli_with(
        ctx,
        &[
            "mcp",
            "serve",
            "--vault",
            &vault,
            "--state-dir",
            &state_dir,
            "--auth-file",
            &auth_file,
            "--port",
            "0",
        ],
        "",
    );
    if let Some(handle) = client_handle.lock().expect("lock join").take() {
        handle.join().expect("join HTTP client thread");
    }

    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let first_line = out.lines().next().expect("startup JSON line");
    let doc = json(first_line);
    assert!(doc.value("ok").to_bool());
    assert_eq!(doc.value("command").to_qstring(), "mcp.serve");
    let res = doc.value("result").to_object();
    let bound_port = res.value("port").to_int();
    assert!(bound_port > 0, "{first_line}");
    assert_eq!(
        res.value("endpoint").to_qstring(),
        format!("http://127.0.0.1:{bound_port}/mcp")
    );

    let http_resp = client_resp
        .lock()
        .expect("lock resp")
        .clone()
        .expect("HTTP response captured");
    assert!(http_resp.starts_with("HTTP/1.1 200 OK"), "{http_resp}");
    assert!(
        http_resp.contains(&format!("http://127.0.0.1:{bound_port}/mcp")),
        "{http_resp}"
    );
}

// ---- 6. `acp serve` validation + live loopback HTTP smoke test ---------------------------------

#[test]
fn acp_serve_validation_and_live_http_smoke() {
    let tmp = TempDir::new("acp-serve");
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    let state_file = tmp.join_str("state/acp-remote.json");
    fs::create_dir_all(&vault).expect("mkdir vault");

    // Bad listen IP -> bad_listen (exit 2).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-file",
            &state_file,
            "--listen",
            "bogus-host",
        ],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_listen"
    );

    // Duplicate --agent -> bad_agent (exit 2).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-file",
            &state_file,
            "--agent",
            "claude;claude",
        ],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_agent"
    );

    // Missing --agent -> cannot_serve (exit 5).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-file",
            &state_file,
        ],
        "",
    );
    assert_eq!(code, 5, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "cannot_serve"
    );

    // Missing TLS key -> cannot_serve (exit 5).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-file",
            &state_file,
            "--agent",
            "claude",
            "--tls-cert",
            "/tmp/only-cert.pem",
        ],
        "",
    );
    assert_eq!(code, 5, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "cannot_serve"
    );

    // --tailscale + --tailscale-serve -> bad_tailscale (exit 2).
    let (code, out, _) = cli_with(
        empty_context(),
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-file",
            &state_file,
            "--agent",
            "claude",
            "--tailscale",
            "--tailscale-serve",
        ],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_tailscale"
    );

    // Seed a paired device so the live loopback client can authenticate `GET /acp/v1/info`.
    let mut store = HostStateStore::with_std_fs(state_file.as_str());
    store
        .update(|s| {
            s.devices.push(PairedDevice {
                id: "dev_smoke".to_owned(),
                name: "Smoke Phone".to_owned(),
                token_hash: secret_hash("tok-smoke-123"),
                created_ms: Some(1_791_970_000_000),
                last_used_ms: Some(1_791_970_000_000),
                scopes: Scopes::ALL,
            });
            true
        })
        .expect("seed paired device");

    let stop = Arc::new(AtomicBool::new(false));
    let client_stop = Arc::clone(&stop);
    let client_resp: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let client_resp_out = Arc::clone(&client_resp);
    let client_handle: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
    let client_handle_in = Arc::clone(&client_handle);

    let ctx = empty_context()
        .with_stop_signal(stop)
        .with_on_listening(Box::new(move |port| {
            let stop_flag = Arc::clone(&client_stop);
            let resp_slot = Arc::clone(&client_resp_out);
            let handle = thread::spawn(move || {
                let raw = http_get_loopback(port, "/acp/v1/info", Some("Bearer tok-smoke-123"));
                *resp_slot.lock().expect("lock resp") = Some(raw);
                stop_flag.store(true, Ordering::Relaxed);
            });
            *client_handle_in.lock().expect("lock handle") = Some(handle);
        }));

    let (code, out, err) = cli_with(
        ctx,
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-dir",
            &state_dir,
            "--state-file",
            &state_file,
            "--agent",
            "claude",
            "--port",
            "0",
        ],
        "",
    );
    if let Some(handle) = client_handle.lock().expect("lock join").take() {
        handle.join().expect("join HTTP client thread");
    }

    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let first_line = out.lines().next().expect("startup JSON line");
    let doc = json(first_line);
    assert!(doc.value("ok").to_bool());
    assert_eq!(doc.value("command").to_qstring(), "acp.serve");
    let res = doc.value("result").to_object();
    let bound_port = res.value("port").to_int();
    assert!(bound_port > 0, "{first_line}");
    let agents = res.value("agents").to_array();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].get("id").to_qstring(), "claude");

    let http_resp = client_resp
        .lock()
        .expect("lock resp")
        .clone()
        .expect("HTTP response captured");
    assert!(http_resp.starts_with("HTTP/1.1 200 OK"), "{http_resp}");
    assert!(http_resp.contains("\"claude\""), "{http_resp}");
}

#[test]
fn acp_serve_reads_its_agents_file_again_while_it_runs() {
    let tmp = TempDir::new("acp-serve-agents");
    let vault = tmp.join_str("Notatki");
    let state_file = tmp.join_str("state/acp-remote.json");
    let agents_file = tmp.join("state/agents.json");
    let agents_path = tmp.join_str("state/agents.json");
    fs::create_dir_all(&vault).expect("mkdir vault");
    fs::create_dir_all(tmp.join("state")).expect("mkdir state");

    // A file that is broken when the server starts is refused, its content untold.
    write_file(&agents_file, b"[{\"command\": \"/bin/a --key s3cret\"}]");
    let args = [
        "acp",
        "serve",
        "--vault",
        &vault,
        "--state-file",
        &state_file,
        "--agents",
        &agents_path,
        "--port",
        "0",
    ];
    let (code, out, err) = cli_with(empty_context(), &args, "");
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_agent"
    );
    assert!(
        !out.contains("s3cret") && !err.contains("s3cret"),
        "{out}{err}"
    );

    let mut store = HostStateStore::with_std_fs(state_file.as_str());
    store
        .update(|s| {
            s.devices.push(PairedDevice {
                id: "dev_agents".to_owned(),
                name: "Telefon".to_owned(),
                token_hash: secret_hash("tok-agents-123"),
                created_ms: Some(1_791_970_000_000),
                last_used_ms: Some(1_791_970_000_000),
                scopes: Scopes::ALL,
            });
            true
        })
        .expect("seed paired device");
    write_file(
        &agents_file,
        r#"[{"id":"moj","name":"Mój","command":"/nie ma/moj --key s3cret"}]"#.as_bytes(),
    );

    let stop = Arc::new(AtomicBool::new(false));
    let client_stop = Arc::clone(&stop);
    let (answers_tx, answers) = std::sync::mpsc::channel();
    let ctx = empty_context()
        .with_stop_signal(stop)
        .with_on_listening(Box::new(move |port| {
            let stop = Arc::clone(&client_stop);
            let agents_file = agents_file.clone();
            let answers = answers_tx.clone();
            thread::spawn(move || {
                let auth = Some("Bearer tok-agents-123");
                let info = || http_req_loopback(port, "GET", "/acp/v1/info", auth, None);
                let _ = answers.send(info());
                write_file(
                    &agents_file,
                    br#"[{"id":"nowy","command":"\"/nie ma/nowy\" --key s3cret"}]"#,
                );
                let _ = answers.send(info());
                let body = Some(r#"{"agent":"nowy"}"#);
                let _ = answers.send(http_req_loopback(
                    port,
                    "POST",
                    "/acp/v1/streams",
                    auth,
                    body,
                ));
                stop.store(true, Ordering::Relaxed);
            });
        }));
    let (code, out, err) = cli_with(ctx, &args, "");
    assert_eq!(code, 0, "stdout={out} stderr={err}");

    let agents = |(status, body): (u16, String)| {
        assert_eq!(status, 200, "{body}");
        json(&body)
            .value("agents")
            .to_array()
            .iter()
            .map(|a| (a.get("id").to_qstring(), a.get("command").to_qstring()))
            .collect::<Vec<_>>()
    };
    let wait = Duration::from_secs(10);
    let first = agents(answers.recv_timeout(wait).expect("first info"));
    assert_eq!(first, vec![("moj".to_owned(), "nie".to_owned())]);
    let second = agents(answers.recv_timeout(wait).expect("second info"));
    assert_eq!(second, vec![("nowy".to_owned(), "nowy".to_owned())]);
    let (status, body) = answers.recv_timeout(wait).expect("stream");
    assert_eq!(status, 201, "{body}");

    // Neither the announcement nor the log, a failed start among it, tells a command or a folder.
    assert!(err.contains("cannot start nowy"), "{err}");
    for said in [&out, &err] {
        assert!(
            !said.contains("s3cret") && !said.contains("nie ma"),
            "{said}"
        );
    }
}

/// The list may come from a pipe (`--agents <(...)`), which gives it once.
#[cfg(unix)]
#[test]
fn acp_serve_takes_its_agents_from_a_pipe() {
    let tmp = TempDir::new("acp-serve-pipe");
    let vault = tmp.join_str("Notatki");
    let state_file = tmp.join_str("state/acp-remote.json");
    let pipe = tmp.join_str("state/agenci");
    fs::create_dir_all(&vault).expect("mkdir vault");
    fs::create_dir_all(tmp.join("state")).expect("mkdir state");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .expect("mkfifo")
            .success()
    );
    let writer = pipe.clone();
    thread::spawn(move || {
        let _ = fs::write(
            writer,
            r#"[{"id":"moj","name":"Mój","command":"/bin/cat"}]"#,
        );
    });
    let (done_tx, done) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let stop = Arc::new(AtomicBool::new(false));
        let at_once = Arc::clone(&stop);
        let ctx = empty_context()
            .with_stop_signal(stop)
            .with_on_listening(Box::new(move |_| at_once.store(true, Ordering::Relaxed)));
        let args = [
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-file",
            &state_file,
            "--agents",
            &pipe,
            "--port",
            "0",
        ];
        let _ = done_tx.send(cli_with(ctx, &args, ""));
    });
    let (code, out, err) = done
        .recv_timeout(Duration::from_secs(20))
        .expect("the server started and stopped");
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    assert!(out.contains("\"moj\""), "{out}");
}

// ---- 7. `acp agent` over piped stdin/stdout ----------------------------------------------------

#[test]
fn acp_agent_stdio_initialize_session_and_eof() {
    let tmp = TempDir::new("acp-agent");
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    fs::create_dir_all(&vault).expect("mkdir vault");
    write_file(&tmp.join("Notatki/Zakupy.md"), "- chleb\n".as_bytes());

    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"session/new","params":{}}"#,
        "\n",
    );

    let (code, out, err) = cli_with(
        empty_context(),
        &["acp", "agent", "--vault", &vault, "--state-dir", &state_dir],
        input,
    );
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let lines: Vec<Object> = out.lines().map(json).collect();
    assert_eq!(lines.len(), 2, "stdout={out} stderr={err}");

    // `initialize` response.
    assert_eq!(lines[0].value("id").to_int(), 1);
    let init_res = lines[0].value("result").to_object();
    assert_eq!(init_res.value("protocolVersion").to_int(), 1);
    assert_eq!(
        init_res.value("agentInfo").get("name").to_qstring(),
        "brulion"
    );
    assert_eq!(
        init_res.value("agentInfo").get("version").to_qstring(),
        env!("CARGO_PKG_VERSION")
    );

    // `session/new` response.
    assert_eq!(lines[1].value("id").to_int(), 2);
    let session_id = lines[1].value("result").get("sessionId").to_qstring();
    assert!(
        session_id.starts_with("brulion-"),
        "expected brulion- session id: {session_id}"
    );

    // Without a notebook: `initialize` succeeds and `session/new` returns a JSON-RPC error.
    let (code, out, _) = cli_with(empty_context(), &["acp", "agent"], input);
    assert_eq!(code, 0, "{out}");
    let lines: Vec<Object> = out.lines().map(json).collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert_eq!(lines[0].value("result").get("protocolVersion").to_int(), 1);
    assert!(lines[1].contains_key("error"), "{out}");
}

fn http_req_loopback(
    port: u16,
    method: &str,
    path: &str,
    auth: Option<&str>,
    body: Option<&str>,
) -> (u16, String) {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;

    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect loopback");
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let body_bytes = body.unwrap_or("").as_bytes();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body_bytes.len()
    );
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
    }
    if let Some(a) = auth {
        req.push_str(&format!("Authorization: {a}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).expect("write headers");
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).expect("write body");
    }
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    let status = resp
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let payload = resp
        .split_once("\r\n\r\n")
        .map_or_else(String::new, |(_, b)| b.to_owned());
    (status, payload)
}

#[test]
fn acp_serve_live_remote_pty_terminal_round_trip() {
    use brulion_qt::base64;

    let tmp = TempDir::new("acp-serve-pty");
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    let state_file = tmp.join_str("state/acp-remote.json");
    let project_dir = tmp.join_str("demo-proj");
    let projects_file = tmp.join_str("state/projects.json");
    fs::create_dir_all(&vault).expect("mkdir vault");
    fs::create_dir_all(&state_dir).expect("mkdir state");
    fs::create_dir_all(&project_dir).expect("mkdir project");
    let project_json = format!(
        r#"[{{"id":"demo","name":"Demo","path":"{}"}}]"#,
        project_dir.replace('\\', "\\\\")
    );
    write_file(&tmp.join("state/projects.json"), project_json.as_bytes());

    let mut store = HostStateStore::with_std_fs(state_file.as_str());
    store
        .update(|s| {
            s.devices.push(PairedDevice {
                id: "dev_pty".to_owned(),
                name: "PTY Client".to_owned(),
                token_hash: secret_hash("tok-pty-123"),
                created_ms: Some(1_791_970_000_000),
                last_used_ms: Some(1_791_970_000_000),
                scopes: Scopes::ALL,
            });
            true
        })
        .expect("seed paired device");

    let stop = Arc::new(AtomicBool::new(false));
    let client_stop = Arc::clone(&stop);
    let result_slot: Arc<Mutex<Option<Result<String, String>>>> = Arc::new(Mutex::new(None));
    let result_out = Arc::clone(&result_slot);
    let client_handle: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
    let client_handle_in = Arc::clone(&client_handle);

    let ctx = empty_context()
        .with_stop_signal(stop)
        .with_on_listening(Box::new(move |port| {
            let stop_flag = Arc::clone(&client_stop);
            let slot = Arc::clone(&result_out);
            let handle = thread::spawn(move || {
                let auth = Some("Bearer tok-pty-123");
                let outcome = (|| -> Result<String, String> {
                    let (st, info_body) =
                        http_req_loopback(port, "GET", "/acp/v1/info", auth, None);
                    if st != 200 {
                        return Err(format!("info status {st}: {info_body}"));
                    }
                    if !info_body.contains("\"terminal\"") {
                        return Err(format!("missing terminal feature in info: {info_body}"));
                    }

                    let (st, open_body) = http_req_loopback(
                        port,
                        "POST",
                        "/acp/v1/projects/demo/terminals",
                        auth,
                        Some(r#"{"columns":90,"rows":25}"#),
                    );
                    if st != 201 {
                        return Err(format!("open status {st}: {open_body}"));
                    }
                    let tid = json(&open_body).value("terminal").to_qstring();
                    if tid.is_empty() {
                        return Err(format!("empty terminal id: {open_body}"));
                    }

                    let (st, rsz_body) = http_req_loopback(
                        port,
                        "POST",
                        &format!("/acp/v1/terminals/{tid}/resize"),
                        auth,
                        Some(r#"{"columns":100,"rows":30}"#),
                    );
                    if st != 204 {
                        return Err(format!("resize status {st}: {rsz_body}"));
                    }

                    let cmd_b64 = base64::encode("printf 'zażółć-%s\\n' ok\n".as_bytes());
                    let (st, in_body) = http_req_loopback(
                        port,
                        "POST",
                        &format!("/acp/v1/terminals/{tid}/input"),
                        auth,
                        Some(&format!(r#"{{"data":"{cmd_b64}"}}"#)),
                    );
                    if st != 204 {
                        return Err(format!("input status {st}: {in_body}"));
                    }

                    let mut offset = 0_i64;
                    let mut collected = Vec::new();
                    for _ in 0..20 {
                        let (st, out_body) = http_req_loopback(
                            port,
                            "GET",
                            &format!("/acp/v1/terminals/{tid}/output?from={offset}&wait=1"),
                            auth,
                            None,
                        );
                        if st != 200 {
                            return Err(format!("output status {st}: {out_body}"));
                        }
                        let obj = json(&out_body);
                        let raw = base64::decode_lenient(obj.value("data").to_qstring().as_bytes());
                        collected.extend_from_slice(&raw);
                        offset = offset.max(obj.value("next").to_int() as i64);
                        if String::from_utf8_lossy(&collected).contains("zażółć-ok") {
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&collected).into_owned();
                    if !text.contains("zażółć-ok") {
                        return Err(format!("output did not contain zażółć-ok: {text:?}"));
                    }

                    let (st, del_body) = http_req_loopback(
                        port,
                        "DELETE",
                        &format!("/acp/v1/terminals/{tid}"),
                        auth,
                        None,
                    );
                    if st != 204 {
                        return Err(format!("delete status {st}: {del_body}"));
                    }

                    let (st, after_body) = http_req_loopback(
                        port,
                        "GET",
                        &format!("/acp/v1/terminals/{tid}/output?from=0&wait=0"),
                        auth,
                        None,
                    );
                    if st != 404 {
                        return Err(format!("expected 404 after delete, got {st}: {after_body}"));
                    }
                    Ok(text)
                })();
                *slot.lock().expect("lock result") = Some(outcome);
                stop_flag.store(true, Ordering::Relaxed);
            });
            *client_handle_in.lock().expect("lock handle") = Some(handle);
        }));

    let (code, out, err) = cli_with(
        ctx,
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-dir",
            &state_dir,
            "--state-file",
            &state_file,
            "--projects",
            &projects_file,
            "--agent",
            "claude",
            "--port",
            "0",
        ],
        "",
    );
    if let Some(handle) = client_handle.lock().expect("lock join").take() {
        handle.join().expect("join PTY HTTP client thread");
    }

    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let outcome = result_slot
        .lock()
        .expect("lock result")
        .take()
        .expect("client ran");
    match outcome {
        Ok(text) => assert!(text.contains("zażółć-ok"), "{text:?}"),
        Err(msg) => panic!("live remote PTY test failed: {msg}"),
    }
}

#[cfg(unix)]
struct FakeTailscaled {
    socket_path: String,
    whois_queries: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl FakeTailscaled {
    fn start(socket_path: PathBuf, status_json: String, whois_json: Option<String>) -> Self {
        use std::os::unix::net::UnixListener;

        let _ = fs::remove_file(&socket_path);
        let listener = UnixListener::bind(&socket_path).expect("bind fake tailscaled socket");
        listener.set_nonblocking(true).expect("set nonblocking");
        let whois_queries = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));

        let queries_bg = Arc::clone(&whois_queries);
        let stop_bg = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let first_line = req.lines().next().unwrap_or("");
                        let target = first_line.split_whitespace().nth(1).unwrap_or("");
                        let resp = if target.starts_with("/localapi/v0/status") {
                            format!(
                                "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                                status_json.len(),
                                status_json
                            )
                        } else if target.starts_with("/localapi/v0/whois") {
                            queries_bg
                                .lock()
                                .expect("lock queries")
                                .push(target.to_owned());
                            if let Some(ref body) = whois_json {
                                format!(
                                    "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                                    body.len(),
                                    body
                                )
                            } else {
                                "HTTP/1.0 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned()
                            }
                        } else {
                            "HTTP/1.0 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned()
                        };
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            socket_path: socket_path.to_string_lossy().into_owned(),
            whois_queries,
            stop,
            handle: Some(handle),
        }
    }
}

#[cfg(unix)]
impl Drop for FakeTailscaled {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let _ = fs::remove_file(&self.socket_path);
    }
}

#[cfg(unix)]
fn http_post_loopback_with_headers(
    port: u16,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect loopback");
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let body_bytes = body.as_bytes();
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        body_bytes.len()
    );
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).expect("write headers");
    stream.write_all(body_bytes).expect("write body");
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    let status = resp
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let payload = resp
        .split_once("\r\n\r\n")
        .map_or_else(String::new, |(_, b)| b.to_owned());
    (status, payload)
}

#[cfg(unix)]
#[test]
fn acp_serve_tailnet_codeless_pairing_and_no_tailnet_trust_flag() {
    let tmp = TempDir::new("acp-serve-tailnet");
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    fs::create_dir_all(&vault).expect("mkdir vault");
    fs::create_dir_all(&state_dir).expect("mkdir state");

    let status_json = r#"{
        "BackendState": "Running",
        "Self": {
            "DNSName": "nixos.tail1ea20e.ts.net.",
            "HostName": "nixos",
            "TailscaleIPs": ["100.108.227.25"],
            "UserID": 42
        },
        "CurrentTailnet": { "Name": "ala.github" },
        "User": { "42": { "LoginName": "ala.żółć@github", "DisplayName": "Ala" } }
    }"#
    .to_owned();
    let owner_whois = r#"{
        "Node": {
            "ComputedName": "pixel-9-pro-1",
            "Name": "pixel-9-pro-1.tail1ea20e.ts.net."
        },
        "UserProfile": {
            "ID": 42,
            "LoginName": "ala.żółć@github",
            "DisplayName": "Ala"
        }
    }"#
    .to_owned();

    // 1. `--tailscale --listen 127.0.0.1` without `--no-tailnet-trust`: codeless pairing succeeds
    //    via tailscaled LocalAPI whois and emits `http://nixos.tail1ea20e.ts.net:<port>`.
    {
        let fake_ts = FakeTailscaled::start(
            tmp.join("tailscaled-owner.sock"),
            status_json.clone(),
            Some(owner_whois.clone()),
        );
        let sock_env = fake_ts.socket_path.clone();
        let state_file = tmp.join_str("state/acp-trusted.json");
        let stop = Arc::new(AtomicBool::new(false));
        let client_stop = Arc::clone(&stop);
        let pair_res: Arc<Mutex<Option<(u16, String)>>> = Arc::new(Mutex::new(None));
        let pair_res_out = Arc::clone(&pair_res);
        let handle_slot: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
        let handle_in = Arc::clone(&handle_slot);

        let ctx = Context::new()
            .with_environment(Box::new(move |name| match name {
                "BRULION_TAILSCALE_SOCKET" => Some(sock_env.clone()),
                "BRULION_TAILSCALE_PROGRAM" => Some(String::new()),
                _ => None,
            }))
            .with_stop_signal(stop)
            .with_on_listening(Box::new(move |port| {
                let stop_flag = Arc::clone(&client_stop);
                let out_slot = Arc::clone(&pair_res_out);
                let h = thread::spawn(move || {
                    let res = http_post_loopback_with_headers(
                        port,
                        "/acp/v1/pair",
                        &[],
                        r#"{"device":""}"#,
                    );
                    *out_slot.lock().expect("lock pair_res") = Some(res);
                    stop_flag.store(true, Ordering::Relaxed);
                });
                *handle_in.lock().expect("lock handle") = Some(h);
            }));

        let (code, out, err) = cli_with(
            ctx,
            &[
                "acp",
                "serve",
                "--vault",
                &vault,
                "--state-dir",
                &state_dir,
                "--state-file",
                &state_file,
                "--agent",
                "claude",
                "--tailscale",
                "--listen",
                "127.0.0.1",
                "--port",
                "0",
            ],
            "",
        );
        if let Some(h) = handle_slot.lock().expect("join").take() {
            h.join().expect("join client");
        }
        assert_eq!(code, 0, "stdout={out} stderr={err}");
        let doc = json(out.lines().next().expect("startup json"));
        let res = doc.value("result").to_object();
        let port = res.value("port").to_int();
        assert_eq!(
            res.value("url").to_qstring(),
            format!("http://nixos.tail1ea20e.ts.net:{port}")
        );
        let tailnet = res.value("tailnet").to_object();
        assert!(tailnet.value("trust").to_bool(), "tailnet={tailnet:?}");
        assert_eq!(tailnet.value("login").to_qstring(), "ala.żółć@github");

        let (status, body) = pair_res
            .lock()
            .expect("lock")
            .clone()
            .expect("pair response");
        assert_eq!(status, 200, "codeless tailnet pair should succeed: {body}");
        let paired = json(&body);
        assert!(
            paired.value("token").to_qstring().starts_with("bat_"),
            "{body}"
        );
        assert_eq!(
            paired.value("device").get("name").to_qstring(),
            "pixel-9-pro-1"
        );
        assert!(
            !fake_ts.whois_queries.lock().expect("queries").is_empty(),
            "expected tailscaled localapi whois query"
        );
    }

    // 2. `--tailscale --listen 127.0.0.1 --no-tailnet-trust`: codeless pairing MUST return 403 `code_needed`.
    {
        let fake_ts = FakeTailscaled::start(
            tmp.join("tailscaled-notrust.sock"),
            status_json.clone(),
            Some(owner_whois.clone()),
        );
        let sock_env = fake_ts.socket_path.clone();
        let state_file = tmp.join_str("state/acp-notrust.json");
        let stop = Arc::new(AtomicBool::new(false));
        let client_stop = Arc::clone(&stop);
        let pair_res: Arc<Mutex<Option<(u16, String)>>> = Arc::new(Mutex::new(None));
        let pair_res_out = Arc::clone(&pair_res);
        let handle_slot: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
        let handle_in = Arc::clone(&handle_slot);

        let ctx = Context::new()
            .with_environment(Box::new(move |name| match name {
                "BRULION_TAILSCALE_SOCKET" => Some(sock_env.clone()),
                "BRULION_TAILSCALE_PROGRAM" => Some(String::new()),
                _ => None,
            }))
            .with_stop_signal(stop)
            .with_on_listening(Box::new(move |port| {
                let stop_flag = Arc::clone(&client_stop);
                let out_slot = Arc::clone(&pair_res_out);
                let h = thread::spawn(move || {
                    let res = http_post_loopback_with_headers(
                        port,
                        "/acp/v1/pair",
                        &[],
                        r#"{"device":"Pixel"}"#,
                    );
                    *out_slot.lock().expect("lock pair_res") = Some(res);
                    stop_flag.store(true, Ordering::Relaxed);
                });
                *handle_in.lock().expect("lock handle") = Some(h);
            }));

        let (code, out, err) = cli_with(
            ctx,
            &[
                "acp",
                "serve",
                "--vault",
                &vault,
                "--state-dir",
                &state_dir,
                "--state-file",
                &state_file,
                "--agent",
                "claude",
                "--tailscale",
                "--listen",
                "127.0.0.1",
                "--no-tailnet-trust",
                "--port",
                "0",
            ],
            "",
        );
        if let Some(h) = handle_slot.lock().expect("join").take() {
            h.join().expect("join client");
        }
        assert_eq!(code, 0, "stdout={out} stderr={err}");
        let doc = json(out.lines().next().expect("startup json"));
        let tailnet = doc.value("result").to_object().value("tailnet").to_object();
        assert!(!tailnet.value("trust").to_bool(), "tailnet={tailnet:?}");

        let (status, body) = pair_res
            .lock()
            .expect("lock")
            .clone()
            .expect("pair response");
        assert_eq!(status, 403, "expected 403 code_needed: {body}");
        assert!(body.contains("\"code_needed\""), "{body}");
        assert!(
            fake_ts.whois_queries.lock().expect("queries").is_empty(),
            "whois must not be queried when --no-tailnet-trust is set"
        );
    }

    // 3. `--tailscale-serve`: defaults public URL to `https://<dns>` and trusts `Tailscale-User-Login`
    //    (including extra `--tailnet-user`) when loopback whois returns unknown.
    {
        let fake_ts = FakeTailscaled::start(tmp.join("tailscaled-serve.sock"), status_json, None);
        let sock_env = fake_ts.socket_path.clone();
        let state_file = tmp.join_str("state/acp-serve-hdr.json");
        let stop = Arc::new(AtomicBool::new(false));
        let client_stop = Arc::clone(&stop);
        let pair_res: Arc<Mutex<Option<(u16, String)>>> = Arc::new(Mutex::new(None));
        let pair_res_out = Arc::clone(&pair_res);
        let handle_slot: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
        let handle_in = Arc::clone(&handle_slot);

        let ctx = Context::new()
            .with_environment(Box::new(move |name| match name {
                "BRULION_TAILSCALE_SOCKET" => Some(sock_env.clone()),
                "BRULION_TAILSCALE_PROGRAM" => Some(String::new()),
                _ => None,
            }))
            .with_stop_signal(stop)
            .with_on_listening(Box::new(move |port| {
                let stop_flag = Arc::clone(&client_stop);
                let out_slot = Arc::clone(&pair_res_out);
                let h = thread::spawn(move || {
                    let res = http_post_loopback_with_headers(
                        port,
                        "/acp/v1/pair",
                        &[("Tailscale-User-Login", "ola@github")],
                        r#"{"device":"Telefon Oli"}"#,
                    );
                    *out_slot.lock().expect("lock pair_res") = Some(res);
                    stop_flag.store(true, Ordering::Relaxed);
                });
                *handle_in.lock().expect("lock handle") = Some(h);
            }));

        let (code, out, err) = cli_with(
            ctx,
            &[
                "acp",
                "serve",
                "--vault",
                &vault,
                "--state-dir",
                &state_dir,
                "--state-file",
                &state_file,
                "--agent",
                "claude",
                "--tailscale-serve",
                "--tailnet-user",
                "ola@github",
                "--port",
                "0",
            ],
            "",
        );
        if let Some(h) = handle_slot.lock().expect("join").take() {
            h.join().expect("join client");
        }
        assert_eq!(code, 0, "stdout={out} stderr={err}");
        let doc = json(out.lines().next().expect("startup json"));
        let res = doc.value("result").to_object();
        assert_eq!(
            res.value("url").to_qstring(),
            "https://nixos.tail1ea20e.ts.net"
        );
        let tailnet = res.value("tailnet").to_object();
        assert!(tailnet.value("serve").to_bool(), "tailnet={tailnet:?}");
        assert!(tailnet.value("trust").to_bool(), "tailnet={tailnet:?}");

        let (status, body) = pair_res
            .lock()
            .expect("lock")
            .clone()
            .expect("pair response");
        assert_eq!(
            status, 200,
            "Serve header for --tailnet-user should pair without code: {body}"
        );
        assert_eq!(
            json(&body).value("device").get("name").to_qstring(),
            "Telefon Oli"
        );
    }
}
