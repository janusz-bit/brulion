use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_agentlimits::{Credentials, Failure, Kind, Limits, Provider, Window};
use brulion_app_ai_devices::agentlimits::{AgentLimits, account_of, describe, reset_text};
use brulion_app_ai_devices::testing::{FakeAgentsSource, ManualHttp, as_agents_source};
use brulion_app_ai_devices::types::AgentConfig;
use brulion_host::Http;
use brulion_host::testing::FixedClock;
use brulion_qtjson::parse as parse_json;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

fn utc_ms(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> i64 {
    TimeZone::UTC
        .to_timestamp(DateTime::constant(year, month, day, hour, minute, 0, 0))
        .expect("valid utc date")
        .as_millisecond()
}

#[test]
fn account_recognition() {
    let mut env = HashMap::new();
    env.insert("CLAUDE_CONFIG_DIR".to_owned(), "/cfg/claude".to_owned());
    env.insert("CODEX_HOME".to_owned(), "/cfg/codex".to_owned());

    let claude = AgentConfig {
        id: "claude".to_owned(),
        name: "Claude Code".to_owned(),
        command: "npx @agentclientprotocol/claude-agent-acp".to_owned(),
        ..AgentConfig::default()
    };
    let acc = account_of(&claude, "", &env, "/home/ola");
    assert_eq!(acc.provider, Provider::Claude);
    assert_eq!(acc.file, "/cfg/claude/.credentials.json");

    let codex = AgentConfig {
        id: "codex".to_owned(),
        name: "Codex".to_owned(),
        command: "codex-acp".to_owned(),
        ..AgentConfig::default()
    };
    let acc2 = account_of(&codex, "", &env, "/home/ola");
    assert_eq!(acc2.provider, Provider::Codex);
    assert_eq!(acc2.file, "/cfg/codex/auth.json");

    // Remote agents have no local account.
    let remote = AgentConfig {
        id: "remote".to_owned(),
        command: "claude".to_owned(),
        remote_url: "https://komputer.example".to_owned(),
        ..AgentConfig::default()
    };
    assert!(!account_of(&remote, "", &env, "/home/ola").valid());

    // Unknown local program falls back to reported program name.
    let wrapper = AgentConfig {
        id: "custom".to_owned(),
        command: "/usr/local/bin/my-agent".to_owned(),
        ..AgentConfig::default()
    };
    assert!(!account_of(&wrapper, "", &env, "/home/ola").valid());
    let inferred = account_of(&wrapper, "claude-agent-acp", &HashMap::new(), "/home/ola");
    assert_eq!(inferred.provider, Provider::Claude);
    assert_eq!(inferred.file, "/home/ola/.claude/.credentials.json");
}

#[test]
fn reset_text_formats_same_day_week_and_later() {
    let tz = TimeZone::UTC;
    // 2026-11-23 is a Monday.
    let now = utc_ms(2026, 11, 23, 10, 0);
    assert_eq!(reset_text(None, now, &tz), "");
    assert_eq!(
        reset_text(Some(utc_ms(2026, 11, 23, 15, 30)), now, &tz),
        "resets at 15:30"
    );
    assert_eq!(
        reset_text(Some(utc_ms(2026, 11, 25, 9, 5)), now, &tz),
        "resets Wed 09:05"
    );
    assert_eq!(
        reset_text(Some(utc_ms(2026, 12, 2, 18, 0)), now, &tz),
        "resets 2 Dec 18:00"
    );
}

#[test]
fn describe_formats_windows_plan_levels_and_tooltip() {
    let tz = TimeZone::UTC;
    let now = utc_ms(2026, 11, 23, 10, 0);
    let limits = Limits {
        provider: Provider::Claude,
        plan: "max".to_owned(),
        windows: vec![
            Window {
                id: "five_hour".to_owned(),
                kind: Kind::Session,
                model: String::new(),
                minutes: 300,
                used_percent: 42.6,
                resets_at_ms: Some(utc_ms(2026, 11, 23, 14, 0)),
            },
            Window {
                id: "seven_day".to_owned(),
                kind: Kind::Weekly,
                model: String::new(),
                minutes: 10080,
                used_percent: 85.0,
                resets_at_ms: Some(utc_ms(2026, 11, 27, 12, 0)),
            },
            Window {
                id: "seven_day_opus".to_owned(),
                kind: Kind::Model,
                model: "Opus".to_owned(),
                minutes: 10080,
                used_percent: 100.0,
                resets_at_ms: None,
            },
            Window {
                id: "extra_usage".to_owned(),
                kind: Kind::Monthly,
                model: String::new(),
                minutes: 43200,
                used_percent: 10.0,
                resets_at_ms: None,
            },
        ],
        checked_at_ms: Some(now),
        failure: Failure::None,
        status: 200,
    };

    let d = describe(&limits, now, "/home/ola/.claude/.credentials.json", &tz);
    assert_eq!(d.provider, "Claude Code");
    assert!(d.read);
    assert_eq!(d.plan, "Plan: Max");
    assert_eq!(d.checked, "Checked at 10:00");
    assert_eq!(d.summary, "5 h: 43 % · week: 85 %");
    assert_eq!(d.level, "danger");
    assert_eq!(d.windows.len(), 4);
    assert_eq!(d.windows[0].label, "5-hour window");
    assert_eq!(d.windows[0].text, "43 % · resets at 14:00");
    assert_eq!(d.windows[0].level, "");
    assert_eq!(d.windows[1].label, "Week, all models");
    assert_eq!(d.windows[1].level, "warning");
    assert_eq!(d.windows[2].label, "Week, Opus");
    assert_eq!(d.windows[2].text, "100 %");
    assert_eq!(d.windows[2].level, "danger");
    assert_eq!(d.windows[3].label, "Extra usage this month");
    assert!(d.tooltip.contains("Claude Code · Plan: Max"));
    assert!(d.tooltip.contains("Checked at 10:00"));
}

#[test]
fn describe_monthly_fallback_and_failures() {
    let tz = TimeZone::UTC;
    let now = utc_ms(2026, 11, 23, 10, 0);

    let codex_free = Limits {
        provider: Provider::Codex,
        windows: vec![Window {
            id: "monthly".to_owned(),
            kind: Kind::Monthly,
            minutes: 43200,
            used_percent: 25.0,
            ..Window::default()
        }],
        checked_at_ms: Some(now),
        ..Limits::default()
    };
    let d = describe(&codex_free, now, "", &tz);
    assert_eq!(d.summary, "month: 25 %");
    assert_eq!(d.windows[0].label, "Month");

    let cases = [
        (
            Provider::Claude,
            Failure::NoCredentials,
            "Limits: not signed in",
            "claude",
        ),
        (
            Provider::Codex,
            Failure::NoCredentials,
            "Limits: not signed in",
            "codex login",
        ),
        (
            Provider::Claude,
            Failure::ApiKey,
            "Limits: not signed in",
            "API key",
        ),
        (
            Provider::Claude,
            Failure::Expired,
            "Limits: sign in again",
            "Claude Code",
        ),
        (
            Provider::Codex,
            Failure::SignedOut,
            "Limits: sign in again",
            "ChatGPT",
        ),
        (
            Provider::Claude,
            Failure::Offline,
            "Limits: offline",
            "No connection",
        ),
        (
            Provider::Claude,
            Failure::RateLimited,
            "Limits: not available",
            "Asked too often",
        ),
        (
            Provider::Claude,
            Failure::ServerError,
            "Limits: not available",
            "HTTP 503",
        ),
        (
            Provider::Claude,
            Failure::Malformed,
            "Limits: not available",
            "no limits",
        ),
        (
            Provider::Claude,
            Failure::Unreadable,
            "Limits: not available",
            "/tmp/cred.json",
        ),
    ];
    for (provider, failure, want_short, want_sub) in cases {
        let l = Limits {
            provider,
            failure,
            status: 503,
            ..Limits::default()
        };
        let out = describe(&l, now, "/tmp/cred.json", &tz);
        assert_eq!(out.failure_short, want_short);
        assert!(
            out.failure.contains(want_sub),
            "expected {:?} in {:?}",
            want_sub,
            out.failure
        );
    }
}

#[test]
fn controller_refreshes_and_caches_per_account() {
    let agents = Rc::new(FakeAgentsSource::new(vec![
        AgentConfig {
            id: "claude".to_owned(),
            name: "Claude Code".to_owned(),
            command: "claude".to_owned(),
            ..AgentConfig::default()
        },
        AgentConfig {
            id: "codex".to_owned(),
            name: "Codex".to_owned(),
            command: "codex-acp".to_owned(),
            ..AgentConfig::default()
        },
        AgentConfig {
            id: "other".to_owned(),
            name: "Gemini".to_owned(),
            command: "gemini-cli".to_owned(),
            ..AgentConfig::default()
        },
    ]));
    let http = Rc::new(ManualHttp::new());
    let now_dt = DateTime::constant(2026, 11, 23, 10, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(now_dt, utc_ms(2026, 11, 23, 10, 0)));

    let mut ctrl = AgentLimits::new(
        as_agents_source(&agents),
        Rc::clone(&http) as Rc<dyn Http>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    ctrl.set_environment(HashMap::new(), "/home/ola");
    ctrl.set_credentials_reader(|_, _| Credentials {
        token: "secret-tok".to_owned(),
        plan: "pro".to_owned(),
        ..Credentials::default()
    });

    assert!(ctrl.applies("acp:claude"));
    assert!(!ctrl.applies("acp:other"));
    assert!(!ctrl.applies("assistant"));
    assert!(!ctrl.state("acp:other").applies);

    assert!(ctrl.show("acp:claude"));
    assert!(ctrl.state("acp:claude").busy);
    assert_eq!(http.pending_count(), 1);

    let req = http.take_first().expect("usage request");
    let body = parse_json(
        br#"{"five_hour":{"utilization":31.0,"resets_at":"2026-11-23T14:00:00Z"},"seven_day":{"utilization":12.0}}"#,
    )
    .expect("json")
    .to_object();
    req.reply_json(200, &body);

    assert!(ctrl.poll_changed());
    let st = ctrl.state("acp:claude");
    assert!(st.applies);
    assert!(!st.busy);
    assert!(st.read);
    assert_eq!(st.plan, "");
    assert_eq!(st.summary, "5 h: 31 % · week: 12 %");

    // Codex usage response reports `plan_type`, which surfaces as formatted `Plan: Plus`.
    assert!(ctrl.show("acp:codex"));
    let codex_req = http.take_first().expect("codex usage request");
    let codex_body = parse_json(
        br#"{"plan_type":"plus","rate_limit":{"primary_window":{"used_percent":40,"limit_window_seconds":18000}}}"#,
    )
    .expect("json")
    .to_object();
    codex_req.reply_json(200, &codex_body);
    assert!(ctrl.poll_changed());
    let codex_st = ctrl.state("acp:codex");
    assert_eq!(codex_st.plan, "Plan: Plus");
    assert_eq!(codex_st.summary, "5 h: 40 %");

    // Within 5 minutes, `show` does not re-fetch; `refresh` forces it.
    assert!(!ctrl.show("acp:claude"));
    assert_eq!(http.pending_count(), 0);
    assert!(ctrl.refresh("acp:claude"));
    assert_eq!(http.pending_count(), 1);

    ctrl.agents_changed();
    assert!(ctrl.poll_changed());
}
