//! Helpers shared by the tests: the top of `tst_agentusage.cpp` — log lines in the shapes the
//! agents write (synthetic), files, fixtures, options.
#![allow(dead_code)]

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use brulion_agentlimits::{Provider, iso_text_ms};
use brulion_agentusage::{History, Query, ReadOptions, Source, Totals, report};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

pub const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/core/agentusage/fixtures"
);

/// A fixture's bytes (tests/core/agentusage/fixtures: make-fixtures.sh).
pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}/{name}")).unwrap_or_else(|e| panic!("no fixture {name}: {e}"))
}

// ---- JSON lines ---------------------------------------------------------------------------

pub fn obj(pairs: Vec<(&str, Value)>) -> Object {
    let mut o = Object::new();
    for (key, value) in pairs {
        o.insert(key, value);
    }
    o
}

pub fn s(text: &str) -> Value {
    Value::from(text)
}

pub fn n(number: i64) -> Value {
    Value::Integer(number)
}

/// The object as a log line: compact JSON and a newline.
pub fn json_line(o: &Object) -> Vec<u8> {
    let mut text = to_json(&Value::Object(o.clone()), JsonFormat::Compact);
    text.push('\n');
    text.into_bytes()
}

#[derive(Debug, Clone)]
pub struct ClaudeUse {
    pub id: String,
    pub request: String,
    pub time: String,
    pub model: String,
    pub input: i64,
    pub output: i64,
    pub cache5m: i64,
    pub cache1h: i64,
    pub cache_read: i64,
    pub cwd: String,
}

impl Default for ClaudeUse {
    fn default() -> Self {
        Self {
            id: "msg_01".to_owned(),
            request: "req_01".to_owned(),
            time: "2026-11-24T10:00:00.000Z".to_owned(),
            model: "claude-opus-5-5".to_owned(),
            input: 100,
            output: 50,
            cache5m: 0,
            cache1h: 0,
            cache_read: 0,
            cwd: "/home/ola/Notatki".to_owned(),
        }
    }
}

impl ClaudeUse {
    /// Another message (`msg_NN`, `req_NN`) of the same use.
    pub fn numbered(&self, number: u32) -> ClaudeUse {
        ClaudeUse {
            id: format!("msg_{number:02}"),
            request: format!("req_{number:02}"),
            ..self.clone()
        }
    }
}

pub fn claude_object(u: &ClaudeUse) -> Object {
    let usage = obj(vec![
        ("input_tokens", n(u.input)),
        ("output_tokens", n(u.output)),
        ("cache_creation_input_tokens", n(u.cache5m + u.cache1h)),
        ("cache_read_input_tokens", n(u.cache_read)),
        (
            "cache_creation",
            Value::Object(obj(vec![
                ("ephemeral_5m_input_tokens", n(u.cache5m)),
                ("ephemeral_1h_input_tokens", n(u.cache1h)),
            ])),
        ),
        ("service_tier", s("standard")),
    ]);
    let content = Value::Array(vec![Value::Object(obj(vec![
        ("type", s("text")),
        ("text", s("Cześć")),
    ]))]);
    obj(vec![
        ("type", s("assistant")),
        ("timestamp", s(&u.time)),
        ("cwd", s(&u.cwd)),
        ("sessionId", s("s1")),
        ("requestId", s(&u.request)),
        ("isSidechain", Value::Bool(false)),
        (
            "message",
            Value::Object(obj(vec![
                ("id", s(&u.id)),
                ("type", s("message")),
                ("role", s("assistant")),
                ("model", s(&u.model)),
                ("content", content),
                ("usage", Value::Object(usage)),
            ])),
        ),
    ])
}

pub fn claude_line(u: &ClaudeUse) -> Vec<u8> {
    json_line(&claude_object(u))
}

pub fn user_line(text: &str) -> Vec<u8> {
    json_line(&obj(vec![
        ("type", s("user")),
        ("timestamp", s("2026-11-24T09:59:00.000Z")),
        (
            "message",
            Value::Object(obj(vec![("role", s("user")), ("content", s(text))])),
        ),
    ]))
}

pub fn codex_usage_object(input: i64, cached: i64, output: i64, reasoning: i64) -> Object {
    obj(vec![
        ("input_tokens", n(input)),
        ("cached_input_tokens", n(cached)),
        ("output_tokens", n(output)),
        ("reasoning_output_tokens", n(reasoning)),
        ("total_tokens", n(input + output)),
    ])
}

pub fn codex_meta(cwd: &str, time: &str) -> Vec<u8> {
    json_line(&obj(vec![
        ("timestamp", s(time)),
        ("type", s("session_meta")),
        (
            "payload",
            Value::Object(obj(vec![("id", s("0199")), ("cwd", s(cwd))])),
        ),
    ]))
}

pub fn codex_meta_default(cwd: &str) -> Vec<u8> {
    codex_meta(cwd, "2026-11-24T08:00:00.000Z")
}

pub fn codex_turn(model: &str) -> Vec<u8> {
    codex_turn_at(model, "2026-11-24T08:00:01.000Z")
}

pub fn codex_turn_at(model: &str, time: &str) -> Vec<u8> {
    json_line(&obj(vec![
        ("timestamp", s(time)),
        ("type", s("turn_context")),
        (
            "payload",
            Value::Object(obj(vec![("model", s(model)), ("cwd", s("/x"))])),
        ),
    ]))
}

/// A token_count with cumulative totals and (when `last` is given) the turn's.
pub fn codex_count(time: &str, total: Object, last: Option<Object>) -> Vec<u8> {
    let mut info = obj(vec![("total_token_usage", Value::Object(total))]);
    if let Some(last) = last {
        info.insert("last_token_usage", Value::Object(last));
    }
    json_line(&obj(vec![
        ("timestamp", s(time)),
        ("type", s("event_msg")),
        (
            "payload",
            Value::Object(obj(vec![
                ("type", s("token_count")),
                ("info", Value::Object(info)),
            ])),
        ),
    ]))
}

/// A token_count whose totals are also the turn's.
pub fn codex_count_same(time: &str, total: Object) -> Vec<u8> {
    codex_count(time, total.clone(), Some(total))
}

/// A token_usage_record: one API response's use (Codex 0.154 on), `response` its id ("" none).
pub fn codex_record(time: &str, response: &str, usage: Object) -> Vec<u8> {
    let mut payload = obj(vec![
        ("thread_id", s("0199")),
        ("turn_id", s("1")),
        ("usage", Value::Object(usage.clone())),
        ("thread_token_usage", Value::Object(usage)),
    ]);
    if !response.is_empty() {
        payload.insert("response_id", s(response));
    }
    json_line(&obj(vec![
        ("timestamp", s(time)),
        ("type", s("token_usage_record")),
        ("payload", Value::Object(payload)),
    ]))
}

/// A thread_settings_applied event with `settings`.
pub fn codex_settings(settings: Object) -> Vec<u8> {
    json_line(&obj(vec![
        ("type", s("event_msg")),
        ("timestamp", s("2026-11-24T08:00:00Z")),
        (
            "payload",
            Value::Object(obj(vec![
                ("type", s("thread_settings_applied")),
                ("thread_settings", Value::Object(settings)),
            ])),
        ),
    ]))
}

pub fn concat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

// ---- files --------------------------------------------------------------------------------

/// A folder of a test's own, removed afterwards.
#[derive(Debug)]
pub struct TempDir {
    path: std::path::PathBuf,
}

impl TempDir {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "brulion-agentusage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&path).expect("a temporary folder");
        Self { path }
    }

    pub fn path(&self) -> &str {
        self.path.to_str().expect("UTF-8 path")
    }

    /// `QDir(path()).filePath(relative)`.
    pub fn file(&self, relative: &str) -> String {
        format!("{}/{relative}", self.path())
    }
}

impl Default for TempDir {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub fn write_file(path: &str, bytes: &[u8]) {
    write_or_append(path, bytes, false);
}

pub fn append_file(path: &str, bytes: &[u8]) {
    write_or_append(path, bytes, true);
}

fn write_or_append(path: &str, bytes: &[u8], append: bool) {
    use std::io::Write;
    if let Some(parent) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(parent).expect("a folder");
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true);
    if append {
        options.append(true);
    } else {
        options.write(true).truncate(true);
    }
    options
        .open(path)
        .expect("a file")
        .write_all(bytes)
        .expect("written");
}

/// A file's time moved on from now by `seconds` (the cache knows a file by its size and time).
pub fn touch(path: &str, seconds: i64) {
    let now = SystemTime::now();
    let time = if seconds >= 0 {
        now + Duration::from_secs(seconds as u64)
    } else {
        now - Duration::from_secs(seconds.unsigned_abs())
    };
    set_time(path, time);
}

/// A file's time set to `time` (Codex keeps a rollout's time when it compresses or moves it).
pub fn set_time(path: &str, time: SystemTime) {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("a file")
        .set_modified(time)
        .expect("a time");
}

// ---- the rollout fixture ------------------------------------------------------------------

/// What tests/core/agentusage/fixtures/rollout.jsonl holds: three API responses of gpt-6-astra.
pub const ROLLOUT_REQUESTS: i64 = 3;
pub const ROLLOUT_INPUT: i64 = 4000 + 3000 + 1000; // (not cached)
pub const ROLLOUT_CACHED: i64 = 8000 + 12000 + 15000;
pub const ROLLOUT_OUTPUT: i64 = 900 + 400 + 700;
pub const ROLLOUT_NAME: &str =
    "rollout-2026-11-24T08-00-00-019ad3c1-7f2e-7a40-b1c5-5e0d2f8a9b31.jsonl";

// ---- sources and options ------------------------------------------------------------------

pub fn claude_source(root: &str) -> Source {
    Source {
        provider: Provider::Claude,
        folders: vec![format!("{root}/projects")],
    }
}

pub fn codex_source(root: &str) -> Source {
    Source {
        provider: Provider::Codex,
        folders: vec![
            format!("{root}/sessions"),
            format!("{root}/archived_sessions"),
        ],
    }
}

/// 2026-11-25 12:00 UTC.
pub fn now_ms() -> i64 {
    iso_text_ms("2026-11-25T12:00:00Z").expect("a time")
}

pub fn options(cache: &str) -> ReadOptions<'static> {
    options_in(cache, TimeZone::UTC)
}

pub fn options_in(cache: &str, zone: TimeZone) -> ReadOptions<'static> {
    let mut o = ReadOptions::new(now_ms());
    o.cache_file = cache.to_owned();
    o.time_zone = zone;
    o
}

pub fn total_of(h: &History) -> Totals {
    total_in(h, "")
}

pub fn total_in(h: &History, folder: &str) -> Totals {
    report(
        h,
        &Query {
            from: date(2025, 1, 1),
            to: date(2027, 1, 1),
            folder: folder.to_owned(),
        },
    )
    .total
}

pub fn day_query(day: Date) -> Query {
    Query {
        from: day,
        to: day,
        folder: String::new(),
    }
}

pub fn month_query(year: i16, month: i8) -> Query {
    Query {
        from: date(year, month, 1),
        to: date(year, month, 28).last_of_month(),
        folder: String::new(),
    }
}

pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
