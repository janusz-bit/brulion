//! Helpers shared by the tests (ported from the top of `tst_agentlimits.cpp`).
#![allow(dead_code)]

use brulion_agentlimits::{Kind, Limits, Window};
use brulion_qt::{base64, date_time_from_iso};

/// UTC ms of a time as `QDateTime(QDate(y, m, d), QTime(h, min), UTC)` gives it.
pub fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
    date_time_from_iso(&format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:00Z"))
        .expect("a date")
        .utc_ms(0)
}

pub fn checked() -> i64 {
    utc(2026, 11, 22, 14, 30)
}

/// `toString(Qt::ISODate)` of a UTC time: seconds, no fraction.
pub fn iso(ms: i64) -> String {
    jiff::Timestamp::from_second(ms.div_euclid(1000))
        .expect("a time")
        .to_string()
}

/// A window as a line: "id kind model percent minutes reset" (reset ISO in UTC, "-" unknown).
pub fn line(w: &Window) -> String {
    let kind = match w.kind {
        Kind::Session => "session",
        Kind::Weekly => "weekly",
        Kind::Model => "model",
        Kind::Monthly => "monthly",
    };
    let model = if w.model.is_empty() { "-" } else { &w.model };
    let reset = w.resets_at_ms.map_or("-".to_owned(), iso);
    format!(
        "{} {} {} {} {} {}",
        w.id, kind, model, w.used_percent, w.minutes, reset
    )
}

pub fn lines(limits: &Limits) -> Vec<String> {
    limits.windows.iter().map(line).collect()
}

/// A JWT with the claims `claims` (JSON text; not signed: only its payload is read).
pub fn jwt(claims: &str) -> String {
    let part = |bytes: &[u8]| {
        base64::encode(bytes)
            .trim_end_matches('=')
            .replace('+', "-")
            .replace('/', "_")
    };
    format!(
        "{}.{}.{}",
        part(br#"{"alg":"none"}"#),
        part(claims.as_bytes()),
        part(b"podpis")
    )
}

/// Claude's answer as an account on Max gets it (python's microseconds, a model's week, nulls).
pub const CLAUDE_MAX: &str = r#"{
  "five_hour": {"utilization": 12.0, "resets_at": "2026-11-22T18:00:00.413528+00:00"},
  "seven_day": {"utilization": 68.0, "resets_at": "2026-11-27T07:00:00.413548+00:00"},
  "seven_day_oauth_apps": null,
  "seven_day_opus": {"utilization": 91.0, "resets_at": "2026-11-27T07:00:00.413556+00:00"},
  "seven_day_sonnet": {"utilization": 3.5, "resets_at": null},
  "iguana_necktie": null,
  "extra_usage": {"is_enabled": false, "monthly_limit": null, "used_credits": null, "utilization": null}
}"#;

/// The newer shape: a model's week in `limits`, extra usage spent.
pub const CLAUDE_SCOPED: &str = r#"{
  "five_hour": {"utilization": 100, "resets_at": "2026-11-22T16:00:00Z"},
  "seven_day": {"utilization": 50, "resets_at": "2026-11-29T09:30:00Z"},
  "seven_day_opus": null,
  "limits": [
    {"kind": "weekly_scoped", "percent": 80, "resets_at": "2026-11-29T09:30:00Z",
     "scope": {"model": {"display_name": "Fable"}}},
    {"kind": "weekly_scoped", "percent": 10, "resets_at": null, "scope": {"model": {"display_name": "fable"}}},
    {"kind": "weekly_scoped", "percent": null, "scope": {"model": {"display_name": "Haiku"}}},
    {"kind": "something_new", "percent": 30}
  ],
  "seven_day_fable": {"utilization": 99, "resets_at": null},
  "extra_usage": {"is_enabled": true, "monthly_limit": 5000, "used_credits": 1250, "utilization": 24}
}"#;

/// Codex on Plus, with a model's own limits.
pub const CODEX_PLUS: &str = r#"{
  "plan_type": "plus",
  "rate_limit": {
    "allowed": true,
    "limit_reached": false,
    "primary_window": {"used_percent": 23, "limit_window_seconds": 18000, "reset_after_seconds": 12600, "reset_at": 1795370400},
    "secondary_window": {"used_percent": 41.5, "limit_window_seconds": 604800, "reset_after_seconds": 404000, "reset_at": 1795762800}
  },
  "credits": {"has_credits": false, "unlimited": false, "balance": "0"},
  "additional_rate_limits": [
    {"limit_name": "GPT-5.3-Codex-Spark", "metered_feature": "codex_bengalfox",
     "rate_limit": {"allowed": true, "limit_reached": false,
                    "primary_window": {"used_percent": 5, "limit_window_seconds": 18000, "reset_at": 1795370400},
                    "secondary_window": null}},
    {"limit_name": "", "rate_limit": {"primary_window": {"used_percent": 1}}}
  ]
}"#;

/// Codex on Free: a month, no lengths given, a reset given only as seconds from now.
pub const CODEX_FREE: &str = r#"{
  "plan_type": "free",
  "rate_limit": {"primary_window": {"used_percent": 130, "reset_after_seconds": 3600}, "secondary_window": null}
}"#;
