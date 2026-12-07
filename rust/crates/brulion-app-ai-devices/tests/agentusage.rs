use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_agentlimits::Provider;
use brulion_agentusage::{DayUse, History, Tokens, Totals};
use brulion_app_ai_devices::agentusage::{
    AgentUsage, cost_text, describe, describe_details, source_of, tokens_text, tokens_words,
};
use brulion_app_ai_devices::testing::{FakeAgentsSource, as_agents_source, temp_test_dir};
use brulion_app_ai_devices::types::AgentConfig;
use brulion_host::testing::FixedClock;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

fn utc_ms(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> i64 {
    DateTime::constant(year, month, day, hour, minute, 0, 0)
        .to_zoned(TimeZone::UTC)
        .expect("valid utc date")
        .timestamp()
        .as_millisecond()
}

#[test]
fn token_and_cost_formatting() {
    let token_rows: &[(i64, &str, &str)] = &[
        (-5, "0", "0 tokens"),
        (0, "0", "0 tokens"),
        (1, "1", "1 tokens"),
        (999, "999", "999 tokens"),
        (1_000, "1 K", "1 K tokens"),
        (1_250, "1.3 K", "1.3 K tokens"),
        (9_949, "9.9 K", "9.9 K tokens"),
        (10_000, "10 K", "10 K tokens"),
        (999_499, "999 K", "999 K tokens"),
        (999_500, "1 M", "1 M tokens"),
        (1_200_000, "1.2 M", "1.2 M tokens"),
        (100_000_000, "100 M", "100 M tokens"),
        (1_500_000_000, "1.5 B", "1.5 B tokens"),
    ];
    for &(n, want_short, want_words) in token_rows {
        assert_eq!(tokens_text(n), want_short, "tokens_text({n})");
        assert_eq!(tokens_words(n), want_words, "tokens_words({n})");
    }

    assert_eq!(cost_text(&Totals::default()), "0 USD");
    assert_eq!(
        cost_text(&Totals {
            cost: 0.0,
            unpriced_requests: 2,
            ..Totals::default()
        }),
        "cost not known"
    );
    assert_eq!(
        cost_text(&Totals {
            cost: 0.004,
            ..Totals::default()
        }),
        "< 0.01 USD"
    );
    assert_eq!(
        cost_text(&Totals {
            cost: 4.1,
            ..Totals::default()
        }),
        "≈ 4.10 USD"
    );
    assert_eq!(
        cost_text(&Totals {
            cost: 4.1,
            unpriced_requests: 1,
            ..Totals::default()
        }),
        "≥ 4.10 USD"
    );
    assert_eq!(
        cost_text(&Totals {
            cost: 61.4,
            ..Totals::default()
        }),
        "≈ 61 USD"
    );
}

#[test]
fn source_of_resolves_claude_and_codex() {
    let mut env = HashMap::new();
    env.insert("CLAUDE_CONFIG_DIR".to_owned(), "/cfg/claude".to_owned());
    let claude = AgentConfig {
        id: "claude".to_owned(),
        command: "claude".to_owned(),
        ..AgentConfig::default()
    };
    let s = source_of(&claude, "", &env, "/home/ola");
    assert!(s.valid());
    assert_eq!(s.provider, Provider::Claude);
    assert_eq!(s.folders, vec!["/cfg/claude/projects".to_owned()]);

    let remote = AgentConfig {
        id: "r".to_owned(),
        command: "claude".to_owned(),
        remote_url: "http://host:8790".to_owned(),
        ..AgentConfig::default()
    };
    assert!(!source_of(&remote, "", &env, "/home/ola").valid());
}

#[test]
fn describe_and_details_format_bars_models_and_unpriced() {
    let tz = TimeZone::UTC;
    let today = Date::constant(2026, 11, 23);

    // Never read.
    let unread = describe(
        &History {
            provider: Provider::Claude,
            ..History::default()
        },
        today,
        &tz,
    );
    assert!(!unread.read);
    assert_eq!(unread.provider, "Claude Code");

    // Read, no log folder yet.
    let unfound = describe(
        &History {
            provider: Provider::Codex,
            read_at_ms: Some(utc_ms(2026, 11, 23, 9, 15)),
            found: false,
            ..History::default()
        },
        today,
        &tz,
    );
    assert!(unfound.read);
    assert_eq!(unfound.checked, "Read at 09:15");
    assert_eq!(unfound.summary, "No usage yet");
    assert!(unfound.failure.contains("Codex"));

    // Real usage with priced + unpriced models and two projects.
    let history = History {
        provider: Provider::Claude,
        days: vec![
            DayUse {
                date: Date::constant(2026, 11, 22),
                model: "claude-sonnet-4-5-20250929".to_owned(),
                project: "/notes/dom".to_owned(),
                flags: 0,
                tokens: Tokens {
                    input: 100_000,
                    output: 50_000,
                    cache_write_5m: 10_000,
                    cache_write_1h: 0,
                    cache_read: 20_000,
                    reasoning: 5_000,
                    requests: 3,
                },
                logged_cost: 0.0,
            },
            DayUse {
                date: today,
                model: "nieznany-model-żółć".to_owned(),
                project: "/notes/praca".to_owned(),
                flags: 0,
                tokens: Tokens {
                    input: 500,
                    output: 200,
                    requests: 1,
                    ..Tokens::default()
                },
                logged_cost: 0.0,
            },
        ],
        read_at_ms: Some(utc_ms(2026, 11, 23, 11, 30)),
        found: true,
        files: 2,
        skipped_lines: 0,
        error: String::new(),
    };

    let sum = describe(&history, today, &tz);
    assert!(sum.summary.contains("700 tokens"));
    assert!(sum.today.contains("Used today:"));

    let det = describe_details(&history, today, 7, "", &tz);
    assert_eq!(det.bars.len(), 7);
    assert!(det.bars.last().expect("last bar").today);
    assert!(!det.empty);
    assert_eq!(det.models.len(), 2);
    assert!(!det.unpriced.is_empty());
    assert!(
        det.models
            .iter()
            .any(|m| m.kinds.contains("cache write") && m.kinds.contains("reasoning"))
    );

    // Filtered to a notebook with no matching usage.
    let empty_det = describe_details(&history, today, 7, "/notes/inny", &tz);
    assert!(empty_det.empty);
    assert_eq!(
        empty_det.empty_text,
        "Nothing used in this notebook in these days."
    );
}

#[test]
fn controller_reads_session_logs_on_disk() {
    let dir = temp_test_dir("agentusage");
    let claude_dir = dir.join("claude");
    let proj_dir = claude_dir.join("projects").join("moj-notes");
    std::fs::create_dir_all(&proj_dir).expect("mkdir");
    let log_line = r#"{"type":"assistant","timestamp":"2026-11-23T09:00:00Z","cwd":"/notes/żółć","requestId":"req_1","message":{"id":"msg_1","model":"claude-sonnet-4-5-20250929","usage":{"input_tokens":1200,"output_tokens":300}}}"#;
    std::fs::write(proj_dir.join("session.jsonl"), format!("{log_line}\n")).expect("write log");

    let agents = Rc::new(FakeAgentsSource::new(vec![AgentConfig {
        id: "claude".to_owned(),
        name: "Claude Code".to_owned(),
        command: "claude".to_owned(),
        ..AgentConfig::default()
    }]));
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 10, 0, 0, 0),
        utc_ms(2026, 11, 23, 10, 0),
    ));
    let mut usage = AgentUsage::new(
        as_agents_source(&agents),
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
        &dir.join("cache").to_string_lossy(),
        "/notes/żółć",
    );
    let mut env = HashMap::new();
    env.insert(
        "CLAUDE_CONFIG_DIR".to_owned(),
        claude_dir.to_string_lossy().into_owned(),
    );
    usage.set_environment(env, &dir.to_string_lossy());

    assert!(usage.applies("acp:claude"));
    let job = usage.show("acp:claude").expect("read job");
    assert!(usage.state("acp:claude").busy);
    let outcome = job.run();
    usage.finish_read(outcome);
    assert!(usage.poll_changed());

    let st = usage.state("acp:claude");
    assert!(st.applies && st.read && !st.busy);
    assert!(st.summary.contains("1.5 K tokens"), "got {}", st.summary);

    let det = usage.details("acp:claude", 7, true);
    assert!(!det.empty);
    assert!(det.where_.contains("projects"));

    let _ = std::fs::remove_dir_all(&dir);
}
