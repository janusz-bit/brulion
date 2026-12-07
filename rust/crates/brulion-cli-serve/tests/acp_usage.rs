//! Tests for `acp::usage` (`run_acp_usage`, ported from `tests/cli/tst_cli_acp_usage.cpp`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use jiff::civil::Date;
use jiff::tz::TimeZone;

use brulion_cli_serve::acp::usage::{AcpUsageRequest, run_acp_usage};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-cli-serve-usage-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn join(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir parent");
    }
    fs::write(path, bytes).expect("write file");
}

fn json_line(o: &Object) -> String {
    let mut s = to_json(&Value::Object(o.clone()), JsonFormat::Compact);
    s.push('\n');
    s
}

fn claude_line(id: &str, ts: &str, cwd: &str, input: i64, output: i64) -> String {
    let mut usage = Object::new();
    usage.insert("input_tokens", input);
    usage.insert("output_tokens", output);
    usage.insert("cache_read_input_tokens", 1000);
    let mut msg = Object::new();
    msg.insert("id", format!("msg_{id}"));
    msg.insert("model", "claude-opus-5-5");
    msg.insert("usage", usage);
    let mut o = Object::new();
    o.insert("type", "assistant");
    o.insert("timestamp", ts);
    o.insert("cwd", cwd);
    o.insert("requestId", format!("req_{id}"));
    o.insert("message", msg);
    json_line(&o)
}

fn codex_count(ts: &str, input: i64, cached: i64, output: i64) -> String {
    let mut total = Object::new();
    total.insert("input_tokens", input);
    total.insert("cached_input_tokens", cached);
    total.insert("output_tokens", output);
    total.insert("reasoning_output_tokens", 0_i64);
    total.insert("total_tokens", input + output);
    let mut info = Object::new();
    info.insert("total_token_usage", total);
    let mut payload = Object::new();
    payload.insert("type", "token_count");
    payload.insert("info", info);
    let mut o = Object::new();
    o.insert("timestamp", ts);
    o.insert("type", "event_msg");
    o.insert("payload", payload);
    json_line(&o)
}

fn build_fixture(tmp: &TempDir) -> (PathBuf, PathBuf, PathBuf, HashMap<String, String>) {
    let home = tmp.join("dom");
    let notebook = tmp.join("Notatki Żółwia");
    let cache = tmp.join("cache");
    fs::create_dir_all(&notebook).expect("notebook");
    fs::create_dir_all(&home).expect("home");
    fs::create_dir_all(&cache).expect("cache");

    let nb_str = notebook.to_string_lossy().into_owned();
    let claude_dir = home.join("konfiguracja claude");
    let claude_log = claude_dir.join("projects/-x-Notatki/a.jsonl");
    let mut claude_content = String::new();
    claude_content.push_str(&claude_line("1", "2026-11-24T10:00:00Z", &nb_str, 100, 50));
    claude_content.push_str(&claude_line("1", "2026-11-24T10:00:00Z", &nb_str, 100, 50));
    claude_content.push_str(&claude_line(
        "2",
        "2026-11-24T10:05:00Z",
        &format!("{nb_str}/podfolder"),
        200,
        10,
    ));
    claude_content.push_str(&claude_line(
        "3",
        "2026-11-23T10:00:00Z",
        "/home/ola/Inne",
        1000,
        0,
    ));
    claude_content.push_str(&claude_line("4", "2026-11-14T10:00:00Z", &nb_str, 5000, 0));
    claude_content.push_str("{zepsuta linia \"usage\"\n");
    write_file(&claude_log, claude_content.as_bytes());

    let codex_dir = home.join("codex");
    let rollout_path = codex_dir.join("sessions/2026/11/24/rollout-2026-11-24T10-00-00-a.jsonl");
    let mut meta_payload = Object::new();
    meta_payload.insert("cwd", nb_str.as_str());
    let mut meta = Object::new();
    meta.insert("timestamp", "2026-11-24T09:00:00Z");
    meta.insert("type", "session_meta");
    meta.insert("payload", meta_payload);

    let mut ctx_payload = Object::new();
    ctx_payload.insert("model", "gpt-5.3-codex");
    let mut ctx = Object::new();
    ctx.insert("timestamp", "2026-11-24T09:00:01Z");
    ctx.insert("type", "turn_context");
    ctx.insert("payload", ctx_payload);

    let mut rollout = String::new();
    rollout.push_str(&json_line(&meta));
    rollout.push_str(&json_line(&ctx));
    rollout.push_str(&codex_count("2026-11-24T09:01:00Z", 1000, 800, 100));
    rollout.push_str(&codex_count("2026-11-24T09:01:01Z", 1000, 800, 100));
    rollout.push_str(&codex_count("2026-11-24T09:02:00Z", 3000, 2500, 300));
    write_file(&rollout_path, rollout.as_bytes());

    let mut env = HashMap::new();
    env.insert(
        "CLAUDE_CONFIG_DIR".to_owned(),
        claude_dir.to_string_lossy().into_owned(),
    );
    env.insert(
        "CODEX_HOME".to_owned(),
        codex_dir.to_string_lossy().into_owned(),
    );
    (home, notebook, cache, env)
}

fn base_req(
    home: &Path,
    notebook: &Path,
    cache: &Path,
    env: &HashMap<String, String>,
) -> AcpUsageRequest {
    AcpUsageRequest {
        agent: String::new(),
        days: 7,
        notebook: false,
        all: false,
        vault_root: Some(notebook.to_string_lossy().into_owned()),
        environment: env.clone(),
        home: home.to_string_lossy().into_owned(),
        cache_dir: cache.to_string_lossy().into_owned(),
        now_utc_ms: 1_795_518_000_000,
        today: Date::constant(2026, 11, 24),
        time_zone: TimeZone::UTC,
    }
}

#[test]
fn both_agents_usage_and_cache() {
    let tmp = TempDir::new("both");
    let (home, notebook, cache, env) = build_fixture(&tmp);
    let req = base_req(&home, &notebook, &cache, &env);

    let r = run_acp_usage(&req);
    assert!(r.error.is_none(), "{:?}", r.error);
    let result = r.value.to_object();
    assert_eq!(result.value("from").to_qstring(), "2026-11-18");
    assert_eq!(result.value("to").to_qstring(), "2026-11-24");
    assert!(result.value("folder").is_null());
    assert_eq!(result.value("pricesAsOf").to_qstring().len(), 10);
    assert!(
        result
            .value("note")
            .to_qstring()
            .contains("subscription pays nothing more")
    );

    let agents = result.value("agents").items();
    assert_eq!(agents.len(), 2);

    let claude = agents[0].to_object();
    assert_eq!(claude.value("agent").to_qstring(), "claude");
    assert!(claude.value("found").to_bool());
    assert_eq!(claude.value("files").to_int(), 1);
    assert_eq!(claude.value("skippedLines").to_int(), 1);
    let total = claude.value("total").to_object();
    assert_eq!(total.value("requests").to_int(), 3);
    assert_eq!(total.value("input").to_int(), 1300);
    assert_eq!(total.value("cacheRead").to_int(), 3000);
    assert!(total.value("costKnown").to_bool());
    assert!(total.value("costUsd").to_double() > 0.0);
    assert_eq!(claude.value("days").items().len(), 7);
    assert_eq!(
        claude
            .value("days")
            .items()
            .last()
            .unwrap()
            .to_object()
            .value("requests")
            .to_int(),
        2
    );
    assert_eq!(
        claude
            .value("models")
            .items()
            .first()
            .unwrap()
            .to_object()
            .value("model")
            .to_qstring(),
        "claude-opus-5-5"
    );
    assert_eq!(claude.value("projects").items().len(), 3);

    let codex = agents[1].to_object();
    assert_eq!(codex.value("agent").to_qstring(), "codex");
    let codex_total = codex.value("total").to_object();
    assert_eq!(codex_total.value("requests").to_int(), 2);
    assert_eq!(
        codex_total.value("input").to_int() + codex_total.value("cacheRead").to_int(),
        3000
    );
    assert_eq!(codex_total.value("output").to_int(), 300);

    // Human-readable text summary.
    assert!(r.text.contains("Claude Code  "));
    assert!(r.text.contains(" requests  "));
    assert!(r.text.contains("claude-opus-5-5"));
    assert!(r.text.contains("gpt-5.3-codex"));
    assert!(r.text.contains("subscription pays nothing more"));

    // Second run hits the written cache and yields identical totals.
    let again = run_acp_usage(&req);
    assert!(again.error.is_none());
    let again_total = again.value.to_object().value("agents").items()[0]
        .to_object()
        .value("total")
        .to_object();
    assert_eq!(again_total, total);
}

#[test]
fn one_agent_and_notebook_scope_and_refusals_and_empty() {
    let tmp = TempDir::new("scope");
    let (home, notebook, cache, env) = build_fixture(&tmp);

    let mut req = base_req(&home, &notebook, &cache, &env);
    req.agent = "claude".to_owned();
    req.days = 30;
    let r = run_acp_usage(&req);
    assert!(r.error.is_none());
    let agents = r.value.to_object().value("agents").to_array();
    assert_eq!(agents.len(), 1);
    assert_eq!(
        agents[0]
            .to_object()
            .value("total")
            .to_object()
            .value("requests")
            .to_int(),
        4
    );

    req.notebook = true;
    let r = run_acp_usage(&req);
    assert!(r.error.is_none());
    assert_eq!(
        r.value.to_object().value("folder").to_qstring(),
        notebook.to_string_lossy()
    );
    assert_eq!(
        r.value.to_object().value("agents").items()[0]
            .to_object()
            .value("total")
            .to_object()
            .value("requests")
            .to_int(),
        3
    );

    // Refusals: days out of range, mutually exclusive notebook+all, unknown agent.
    let mut bad = base_req(&home, &notebook, &cache, &env);
    bad.days = 0;
    let e = run_acp_usage(&bad).error.expect("bad days 0");
    assert_eq!(e.exit, 2);
    assert_eq!(e.code, "bad_days");

    bad.days = 400;
    assert_eq!(run_acp_usage(&bad).error.expect("bad days 400").exit, 2);

    bad.days = 7;
    bad.notebook = true;
    bad.all = true;
    let e = run_acp_usage(&bad).error.expect("bad scope");
    assert_eq!(e.exit, 2);
    assert_eq!(e.code, "bad_scope");

    bad.notebook = false;
    bad.all = false;
    bad.agent = "gemini".to_owned();
    assert_eq!(run_acp_usage(&bad).error.expect("unknown agent").exit, 2);

    // Empty logs directory.
    let empty_tmp = TempDir::new("empty");
    let mut empty_req = base_req(&empty_tmp.path, &notebook, &cache, &HashMap::new());
    empty_req.agent = "codex".to_owned();
    let r = run_acp_usage(&empty_req);
    assert!(r.error.is_none());
    let codex = r.value.to_object().value("agents").items()[0].to_object();
    assert!(!codex.value("found").to_bool());
    assert_eq!(
        codex.value("total").to_object().value("requests").to_int(),
        0
    );
}
