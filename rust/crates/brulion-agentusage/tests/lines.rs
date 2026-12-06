//! `tst_agentusage.cpp`'s pure parts: the price table, Claude Code's and Codex's log lines, the
//! folders, the sources and the reports.

mod common;

use std::collections::HashMap;

use brulion_agentlimits::Provider;
use brulion_agentusage::{
    CodexState, DayUse, FAST, History, LOGGED_COST, LONG_CONTEXT, PRICES_AS_OF, Query, Tokens,
    cache_file_for, claude_event, claude_project_folder, codex_event, cost_of, in_folder,
    last_days, may_carry_usage, normalized_model, price_of, report, source_of,
};
use brulion_qt::date_time_from_iso;
use brulion_qtjson::Value;
use common::*;
use jiff::civil::date;

#[test]
fn model_names() {
    let rows: &[(&str, &str, &str, bool)] = &[
        ("opus 5.5", "claude-opus-5-5", "claude-opus-5-5", true),
        ("dated", "claude-opus-4-1-20250805", "claude-opus-4-1", true),
        (
            "sonnet 4",
            "claude-sonnet-4-20250514",
            "claude-sonnet-4",
            true,
        ),
        ("1m", "claude-sonnet-4-5[1m]", "claude-sonnet-4-5", true),
        (
            "bedrock",
            "us.anthropic.claude-opus-4-1-20250805-v1:0",
            "claude-opus-4-1",
            true,
        ),
        (
            "bedrock, no region",
            "anthropic.claude-haiku-4-5-20251001-v1:0",
            "claude-haiku-4-5",
            true,
        ),
        (
            "vertex",
            "claude-opus-4-5@20251101",
            "claude-opus-4-5",
            true,
        ),
        ("upper case", " Claude-Haiku-4-5 ", "claude-haiku-4-5", true),
        (
            "3.5 latest",
            "claude-3-5-sonnet-latest",
            "claude-3-5-sonnet",
            true,
        ),
        ("gpt dated", "gpt-5-2025-08-07", "gpt-5", true),
        (
            "openai prefix",
            "openai/gpt-5.3-codex",
            "gpt-5.3-codex",
            true,
        ),
        (
            "codex mini latest",
            "codex-mini-latest",
            "codex-mini-latest",
            true,
        ),
        ("gpt 6", "gpt-6.2-sol", "gpt-6.2-sol", true),
        ("synthetic", "<synthetic>", "<synthetic>", true),
        ("unknown", "llama-4-maverick", "llama-4-maverick", false),
        ("spark", "gpt-5.3-codex-spark", "gpt-5.3-codex-spark", false),
        ("empty", "", "", false),
    ];
    for (name, model, normalized, priced) in rows {
        assert_eq!(normalized_model(model), *normalized, "{name}");
        assert_eq!(price_of(model).is_some(), *priced, "{name}");
    }
}

/// Models the log names by an alias of the provider's: priced as the model the provider's own
/// program sends for an API key (the same work on the API).
#[test]
fn priced_as() {
    // Codex's automatic approval review (its "guardian"): "codex-auto-review" with a ChatGPT
    // sign-in, gpt-5.6-luna with an API key.
    let rows = [
        ("auto review", "codex-auto-review", "gpt-5.6-luna"),
        (
            "auto review, upper case",
            " Codex-Auto-Review ",
            "gpt-5.6-luna",
        ),
        (
            "auto review, provider prefix",
            "openai/codex-auto-review",
            "gpt-5.6-luna",
        ),
        ("a model itself", "gpt-5.6-luna", "gpt-5.6-luna"),
    ];
    for (name, model, priced_as) in rows {
        let price = price_of(model).unwrap_or_else(|| panic!("{name}: no price"));
        let as_model = price_of(priced_as).expect("a price");
        let t = Tokens {
            input: 400_000,
            cache_read: 300_000,
            output: 20_000,
            ..Tokens::default()
        };
        for flags in [0, FAST, LONG_CONTEXT, FAST | LONG_CONTEXT] {
            assert!(
                near(cost_of(&t, &price, flags), cost_of(&t, &as_model, flags)),
                "{name} {flags}"
            );
        }
        assert_eq!(price.long_above, as_model.long_above, "{name}");
        // (What the history shows keeps the log's name: only the price is the other model's.)
        let last = model.trim().to_lowercase();
        assert_eq!(
            normalized_model(model),
            last.rsplit('/').next().unwrap(),
            "{name}"
        );
    }
    // An alias is priced only as long as the model it is priced as is in the table; a name that
    // is neither is not priced.
    assert!(price_of("codex-auto-review-2").is_none());
}

#[test]
fn prices() {
    // Opus 5.5: 4 / 20 per million, cache writes 1.25× and 2×, reads 0.20.
    let opus = price_of("claude-opus-5-5").unwrap();
    let t = Tokens {
        input: 1_000_000,
        output: 1_000_000,
        cache_write_5m: 1_000_000,
        cache_write_1h: 1_000_000,
        cache_read: 1_000_000,
        ..Tokens::default()
    };
    assert!(near(cost_of(&t, &opus, 0), 4.0 + 20.0 + 5.0 + 8.0 + 0.20));
    assert!(near(
        cost_of(&t, &opus, FAST),
        2.0 * (4.0 + 20.0 + 5.0 + 8.0 + 0.20)
    ));
    // Sonnet 4.5 above 200 K prompt tokens: 6 / 22.50.
    let sonnet = price_of("claude-sonnet-4-5").unwrap();
    let one = Tokens {
        input: 1_000_000,
        ..Tokens::default()
    };
    assert!(near(cost_of(&one, &sonnet, 0), 3.0));
    assert!(near(cost_of(&one, &sonnet, LONG_CONTEXT), 6.0));
    // No long tier: the flag changes nothing.
    assert!(near(cost_of(&one, &opus, LONG_CONTEXT), 4.0));
    // Codex: cached input at its own price.
    let codex = price_of("gpt-5.3-codex").unwrap();
    let c = Tokens {
        input: 1_000_000,
        cache_read: 1_000_000,
        output: 1_000_000,
        ..Tokens::default()
    };
    assert!(near(cost_of(&c, &codex, 0), 1.75 + 0.175 + 14.0));
    // Claude Code's own messages cost nothing.
    assert!(near(cost_of(&t, &price_of("<synthetic>").unwrap(), 0), 0.0));
    assert_eq!(PRICES_AS_OF.len(), 10);
}

/// Every model name of the table with a suffix, a prefix or a context mark is priced as itself.
#[test]
fn names_with_decorations_are_priced_as_the_model() {
    for id in [
        "claude-fable-5-2",
        "claude-opus-4-8",
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
        "gpt-5.4-mini",
        "gpt-6-luna",
        "codex-mini-latest",
    ] {
        let own = price_of(id).unwrap();
        for decorated in [
            format!("{id}-20251101"),
            format!("{id}-2025-08-07"),
            format!("{id}@20251101"),
            format!("{id}[1m]"),
            format!("us.anthropic.{id}-v1:0"),
            format!("openai/{id}"),
            format!(" {} ", id.to_uppercase()),
        ] {
            assert_eq!(price_of(&decorated), Some(own), "{decorated}");
        }
    }
    // Suffixes that are no dates stay.
    assert_eq!(
        normalized_model("claude-opus-4-1-2025080"),
        "claude-opus-4-1-2025080"
    );
    assert_eq!(normalized_model("gpt-5-v"), "gpt-5-v");
    assert_eq!(normalized_model("gpt-5-v1:"), "gpt-5-v1:");
    assert_eq!(normalized_model("gpt-5-v12:34"), "gpt-5");
    // Three suffixes at most come off; a name that is only a suffix stays.
    assert_eq!(normalized_model("-latest"), "-latest");
    assert_eq!(
        normalized_model("x-latest-20250101-v1-v2-v3"),
        "x-latest-20250101"
    );
}

fn msecs(text: &str) -> i64 {
    date_time_from_iso(text).unwrap().utc_ms(0)
}

fn with_usage(
    u: &ClaudeUse,
    edit: impl FnOnce(&mut brulion_qtjson::Object),
) -> brulion_qtjson::Object {
    let mut o = claude_object(u);
    let mut message = o.value("message").to_object();
    let mut usage = message.value("usage").to_object();
    edit(&mut usage);
    message.insert("usage", Value::Object(usage));
    o.insert("message", Value::Object(message));
    o
}

#[test]
fn claude_lines() {
    let u = ClaudeUse {
        input: 12,
        output: 345,
        cache5m: 1000,
        cache1h: 2000,
        cache_read: 50000,
        cwd: "/home/ola/Zażółć gęślą".to_owned(),
        ..ClaudeUse::default()
    };
    let o = with_usage(&u, |usage| {
        usage.insert(
            "output_tokens_details",
            Value::Object(obj(vec![("thinking_tokens", n(100))])),
        );
    });
    let parsed = claude_event(&json_line(&o), "");
    let e = parsed.event.expect("an event");
    assert!(!parsed.malformed);
    assert_eq!(e.key, "msg_01:req_01");
    assert_eq!(e.model, "claude-opus-5-5");
    assert_eq!(e.project, "/home/ola/Zażółć gęślą");
    assert_eq!(e.msecs, msecs("2026-11-24T10:00:00Z"));
    assert_eq!(e.tokens.input, 12);
    assert_eq!(e.tokens.output, 345);
    assert_eq!(e.tokens.cache_write_5m, 1000);
    assert_eq!(e.tokens.cache_write_1h, 2000);
    assert_eq!(e.tokens.cache_read, 50000);
    assert_eq!(e.tokens.reasoning, 100);
    assert_eq!(e.tokens.requests, 1);
    assert_eq!(e.flags, 0);

    // Without the TTL split: a five minutes' write. Fast mode, a cost of its own, microseconds.
    let mut o = with_usage(&u, |usage| {
        usage.insert(
            "output_tokens_details",
            Value::Object(obj(vec![("thinking_tokens", n(100))])),
        );
        usage.remove("cache_creation");
        usage.insert("speed", s("fast"));
    });
    o.insert("costUSD", Value::Double(0.25));
    o.insert("timestamp", s("2026-11-24T10:00:00.123456Z"));
    let f = claude_event(&json_line(&o), "").event.expect("an event");
    assert_eq!(f.tokens.cache_write_5m, 3000);
    assert_eq!(f.tokens.cache_write_1h, 0);
    assert_eq!(f.flags, FAST | LOGGED_COST);
    assert_eq!(f.logged_cost, 0.25);
    assert_eq!(f.msecs % 1000, 123);

    // No cwd: the file's last one. No request id: never deduplicated.
    o.remove("cwd");
    o.remove("requestId");
    let g = claude_event(&json_line(&o), "/home/ola/Notatki")
        .event
        .expect("an event");
    assert_eq!(g.project, "/home/ola/Notatki");
    assert!(g.key.is_empty());

    // A long prompt of Sonnet 4.5.
    let mut big = ClaudeUse {
        model: "claude-sonnet-4-5-20250929".to_owned(),
        cache_read: 250_000,
        ..ClaudeUse::default()
    };
    assert_eq!(
        claude_event(&claude_line(&big), "").event.unwrap().flags,
        LONG_CONTEXT
    );
    // A Windows path, cleaned.
    big.cwd = "C:\\Users\\Ola\\Notatki\\".to_owned();
    assert_eq!(
        claude_event(&claude_line(&big), "").event.unwrap().project,
        "C:/Users/Ola/Notatki"
    );
}

#[test]
fn claude_lines_malformed() {
    let rows: Vec<(&str, Vec<u8>, bool)> = vec![
        (
            "not json",
            br#"{"type":"assistant","message":{"usage""#.to_vec(),
            true,
        ),
        ("array", b"[1,2,3]".to_vec(), true),
        ("user", user_line("usage?"), false),
        (
            "no usage",
            br#"{"type":"assistant","timestamp":"2026-11-24T10:00:00Z","message":{"model":"claude-opus-5-5"}}"#.to_vec(),
            false,
        ),
        (
            "usage not object",
            br#"{"type":"assistant","timestamp":"2026-11-24T10:00:00Z","message":{"usage":7}}"#.to_vec(),
            false,
        ),
        (
            "no counts",
            br#"{"type":"assistant","timestamp":"2026-11-24T10:00:00Z","message":{"usage":{"x":1}}}"#.to_vec(),
            false,
        ),
        (
            "no time",
            br#"{"type":"assistant","message":{"usage":{"input_tokens":1,"output_tokens":2}}}"#.to_vec(),
            false,
        ),
        (
            "bad time",
            br#"{"type":"assistant","timestamp":"wczoraj","message":{"usage":{"input_tokens":1}}}"#.to_vec(),
            false,
        ),
        ("empty object", b"{}".to_vec(), false),
        ("empty line", Vec::new(), true),
    ];
    for (name, line, malformed) in rows {
        let parsed = claude_event(&line, "");
        assert!(parsed.event.is_none(), "{name}");
        assert_eq!(parsed.malformed, malformed, "{name}");
    }
    // Negative and absurd counts are none.
    let odd = br#"{"type":"assistant","timestamp":"2026-11-24T10:00:00Z","message":{"usage":{"input_tokens":-5,"output_tokens":1e300}}}"#;
    let e = claude_event(odd, "").event.expect("an event");
    assert_eq!(e.tokens.input, 0);
    assert!(e.tokens.output > 0);
}

#[test]
fn codex_lines() {
    let mut state = CodexState::default();
    assert!(
        codex_event(&codex_meta_default("/home/ola/Księgowość"), &mut state)
            .event
            .is_none()
    );
    assert_eq!(state.project, "/home/ola/Księgowość");
    assert!(
        codex_event(&codex_turn("gpt-5.3-codex"), &mut state)
            .event
            .is_none()
    );
    assert_eq!(state.model, "gpt-5.3-codex");

    // First turn: 1000 in (800 cached), 200 out (50 reasoning).
    let a = codex_event(
        &codex_count_same(
            "2026-11-24T08:01:00Z",
            codex_usage_object(1000, 800, 200, 50),
        ),
        &mut state,
    )
    .event
    .expect("an event");
    assert_eq!(a.tokens.input, 200);
    assert_eq!(a.tokens.cache_read, 800);
    assert_eq!(a.tokens.output, 200);
    assert_eq!(a.tokens.reasoning, 50);
    assert_eq!(a.model, "gpt-5.3-codex");
    assert_eq!(a.project, "/home/ola/Księgowość");
    assert!(!a.key.is_empty());
    // The same totals again (sent with the rate limits): a repeat.
    assert!(
        codex_event(
            &codex_count_same(
                "2026-11-24T08:01:01Z",
                codex_usage_object(1000, 800, 200, 50)
            ),
            &mut state
        )
        .event
        .is_none()
    );
    // The second turn: cumulative 3000/2500/500/100, the turn's 2000/1700/300/50.
    let b = codex_event(
        &codex_count(
            "2026-11-24T08:02:00Z",
            codex_usage_object(3000, 2500, 500, 100),
            Some(codex_usage_object(2000, 1700, 300, 50)),
        ),
        &mut state,
    )
    .event
    .expect("an event");
    assert_eq!(b.tokens.input, 300);
    assert_eq!(b.tokens.cache_read, 1700);
    assert_eq!(b.tokens.output, 300);
    assert_ne!(a.key, b.key);
    assert_eq!(state.totals.input, 3000);
    // A count without info (rate limits only), other events, malformed lines: nothing.
    let no_info = json_line(&obj(vec![
        ("type", s("event_msg")),
        (
            "payload",
            Value::Object(obj(vec![("type", s("token_count")), ("info", Value::Null)])),
        ),
    ]));
    assert!(codex_event(&no_info, &mut state).event.is_none());
    let other = json_line(&obj(vec![
        ("type", s("response_item")),
        ("payload", Value::Object(obj(vec![]))),
    ]));
    assert!(codex_event(&other, &mut state).event.is_none());
    let cut = codex_event(
        br#"{"type":"event_msg","payload":{"type":"token_cou"#,
        &mut state,
    );
    assert!(cut.event.is_none());
    assert!(cut.malformed);
    assert_eq!(state.totals.input, 3000);
}

#[test]
fn codex_without_turn_usage() {
    // Older rollouts: only the cumulative totals — the differences count.
    let mut state = CodexState::default();
    codex_event(&codex_turn("gpt-5"), &mut state);
    let a = codex_event(
        &codex_count(
            "2026-11-24T08:01:00Z",
            codex_usage_object(1000, 0, 100, 0),
            None,
        ),
        &mut state,
    )
    .event
    .expect("an event");
    let b = codex_event(
        &codex_count(
            "2026-11-24T08:02:00Z",
            codex_usage_object(1500, 400, 160, 10),
            None,
        ),
        &mut state,
    )
    .event
    .expect("an event");
    assert_eq!(a.tokens.input, 1000);
    assert_eq!(b.tokens.input + b.tokens.cache_read, 500);
    assert_eq!(b.tokens.cache_read, 400);
    assert_eq!(b.tokens.output, 60);
    assert_eq!(b.tokens.reasoning, 10);
    // A count without a time moves the totals on, but counts nothing.
    assert!(
        codex_event(
            &codex_count("", codex_usage_object(2000, 400, 200, 10), None),
            &mut state
        )
        .event
        .is_none()
    );
    let c = codex_event(
        &codex_count(
            "2026-11-24T08:04:00Z",
            codex_usage_object(2100, 400, 210, 10),
            None,
        ),
        &mut state,
    )
    .event
    .expect("an event");
    assert_eq!(c.tokens.input, 100);
    assert_eq!(c.tokens.output, 10);
}

#[test]
fn codex_fast() {
    let mut state = CodexState::default();
    codex_event(&codex_turn("gpt-5.4"), &mut state);
    codex_event(
        &codex_settings(obj(vec![("service_tier", s("priority"))])),
        &mut state,
    );
    assert!(state.fast);
    // A settings event without the tier leaves it.
    codex_event(
        &codex_settings(obj(vec![("model", s("gpt-5.4"))])),
        &mut state,
    );
    assert!(state.fast);
    let e = codex_event(
        &codex_count(
            "2026-11-24T08:01:00Z",
            codex_usage_object(300_000, 0, 10, 0),
            None,
        ),
        &mut state,
    )
    .event
    .expect("an event");
    assert_eq!(e.flags, FAST | LONG_CONTEXT);
    codex_event(
        &codex_settings(obj(vec![("service_tier", s("default"))])),
        &mut state,
    );
    assert!(!state.fast);
    // The other names of the fast tiers, in any case.
    for tier in ["Fast", "ULTRAFAST", "Priority"] {
        codex_event(
            &codex_settings(obj(vec![("service_tier", s(tier))])),
            &mut state,
        );
        assert!(state.fast, "{tier}");
        codex_event(
            &codex_settings(obj(vec![("service_tier", Value::Null)])),
            &mut state,
        );
        assert!(!state.fast, "{tier}: null");
    }
}

#[test]
fn folders() {
    assert!(in_folder("/home/ola/Notatki", "/home/ola/Notatki"));
    assert!(in_folder(
        "/home/ola/Notatki/projekt/",
        "/home/ola/Notatki/"
    ));
    assert!(in_folder("/home/ola/Zażółć/a", "/home/ola/Zażółć"));
    assert!(!in_folder("/home/ola/Notatki2", "/home/ola/Notatki"));
    assert!(!in_folder("/home/ola", "/home/ola/Notatki"));
    assert!(!in_folder("/home/ola/notatki", "/home/ola/Notatki"));
    assert!(in_folder(
        "c:/users/ola/notatki/x",
        "C:\\Users\\Ola\\Notatki"
    ));
    assert!(!in_folder("", "/home/ola"));
    assert!(!in_folder("/home/ola", ""));
    // The root as a folder holds everything; a share is no drive (cleaned, it is a Unix path: its
    // case counts).
    assert!(in_folder("/home/ola", "/"));
    assert!(!in_folder("\\\\SERWER\\udział\\a", "\\\\serwer\\UDZIAŁ"));
    assert!(in_folder("\\\\serwer\\udział\\a", "\\\\serwer\\udział"));
}

#[test]
fn project_folders() {
    assert_eq!(
        claude_project_folder("/var/lib/t3code/.t3/worktrees/brulion"),
        "-var-lib-t3code--t3-worktrees-brulion"
    );
    assert_eq!(
        claude_project_folder("/home/ola/Zażółć"),
        "-home-ola-Za----"
    );
    // One dash for each UTF-16 unit: two for a character beyond the plane.
    assert_eq!(claude_project_folder("/a😀b"), "-a--b");
}

#[test]
fn sources() {
    let none: HashMap<String, String> = HashMap::new();
    let mut claude = source_of(
        Provider::Claude,
        &["npx", "@agentclientprotocol/claude-agent-acp"],
        &none,
        "/home/ola",
    );
    assert_eq!(
        claude.folders,
        [
            "/home/ola/.claude/projects",
            "/home/ola/.config/claude/projects"
        ]
    );
    claude = source_of(
        Provider::Claude,
        &["CLAUDE_CONFIG_DIR=~/praca", "claude-agent-acp"],
        &none,
        "/home/ola",
    );
    assert_eq!(claude.folders, ["/home/ola/praca/projects"]);
    assert!(claude.key().starts_with("claude:"));
    let codex = source_of(
        Provider::Codex,
        &["codex-acp"],
        &HashMap::from([("CODEX_HOME".to_owned(), "/srv/codex".to_owned())]),
        "/home/ola",
    );
    assert_eq!(
        codex.folders,
        ["/srv/codex/sessions", "/srv/codex/archived_sessions"]
    );
    assert!(!source_of::<&str>(Provider::None, &[], &none, "/home/ola").valid());
    assert!(cache_file_for("/c", &codex).starts_with("/c/agent-usage/codex-"));
    assert_ne!(cache_file_for("/c", &codex), cache_file_for("/c", &claude));
    // The hash is the source's (sixteen hexadecimal digits), whatever the cache folder.
    let file = cache_file_for("/c", &codex);
    let hash = file
        .strip_prefix("/c/agent-usage/codex-")
        .and_then(|rest| rest.strip_suffix(".json"))
        .expect("a name");
    assert_eq!(hash.len(), 16);
    assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(cache_file_for("/d", &codex).ends_with(&format!("codex-{hash}.json")));
}

#[test]
fn codex_response_records() {
    // A rollout of Codex 0.154 on: a record per API response, then the turn's token_count (its
    // totals the records' sum — without the responses of the turn's own agents).
    let mut state = CodexState::default();
    assert!(
        codex_event(&codex_meta_default("/home/ola/Księgowość"), &mut state)
            .event
            .is_none()
    );
    assert!(
        codex_event(&codex_turn("gpt-6-astra"), &mut state)
            .event
            .is_none()
    );
    assert!(may_carry_usage(
        Provider::Codex,
        &codex_record("2026-11-24T08:01:00Z", "resp_1", obj(vec![]))
    ));
    let a = codex_event(
        &codex_record(
            "2026-11-24T08:01:00Z",
            "resp_1",
            codex_usage_object(1000, 800, 200, 50),
        ),
        &mut state,
    )
    .event
    .expect("an event");
    assert!(state.records);
    assert_eq!(a.key, "codex:response:resp_1");
    assert_eq!(a.tokens.input, 200);
    assert_eq!(a.tokens.cache_read, 800);
    assert_eq!(a.tokens.output, 200);
    assert_eq!(a.tokens.reasoning, 50);
    assert_eq!(a.tokens.requests, 1);
    assert_eq!(a.model, "gpt-6-astra");
    assert_eq!(a.project, "/home/ola/Księgowość");
    // A subagent's response in the same turn: a record of its own.
    let b = codex_event(
        &codex_record(
            "2026-11-24T08:01:30Z",
            "resp_2",
            codex_usage_object(500, 0, 40, 0),
        ),
        &mut state,
    )
    .event
    .expect("an event");
    assert_eq!(b.tokens.input, 500);
    // The turn's count: counted by the records already; its totals still kept.
    assert!(
        codex_event(
            &codex_count_same(
                "2026-11-24T08:02:00Z",
                codex_usage_object(1000, 800, 200, 50)
            ),
            &mut state
        )
        .event
        .is_none()
    );
    assert_eq!(state.totals.input, 1000);
    // A record without an id counts without a key; one without usage, or malformed, not at all.
    let c = codex_event(
        &codex_record("2026-11-24T08:03:00Z", "", codex_usage_object(10, 0, 1, 0)),
        &mut state,
    )
    .event
    .expect("an event");
    assert!(c.key.is_empty());
    assert!(
        codex_event(
            &codex_record("2026-11-24T08:03:00Z", "resp_3", obj(vec![])),
            &mut state
        )
        .event
        .is_none()
    );
    assert!(
        codex_event(
            &codex_record(
                "2026-11-24T08:03:00Z",
                "resp_4",
                codex_usage_object(0, 0, 0, 0)
            ),
            &mut state
        )
        .event
        .is_none()
    );
    let cut = codex_event(
        br#"{"type":"token_usage_record","payload":{"usa"#,
        &mut state,
    );
    assert!(cut.event.is_none());
    assert!(cut.malformed);
    // A record without a time: nothing.
    assert!(
        codex_event(
            &codex_record("", "resp_5", codex_usage_object(10, 0, 1, 0)),
            &mut state
        )
        .event
        .is_none()
    );
}

#[test]
fn reports() {
    let use_ =
        |d: jiff::civil::Date, model: &str, project: &str, input: i64, flags: u8, logged: f64| {
            DayUse {
                date: d,
                model: model.to_owned(),
                project: project.to_owned(),
                flags,
                tokens: Tokens {
                    input,
                    requests: 1,
                    ..Tokens::default()
                },
                logged_cost: logged,
            }
        };
    let h = History {
        provider: Provider::Claude,
        days: vec![
            use_(
                date(2026, 11, 20),
                "claude-opus-5-5",
                "/home/ola/Notatki",
                1_000_000,
                0,
                0.0,
            ),
            use_(
                date(2026, 11, 24),
                "claude-haiku-5-5",
                "/home/ola/Notatki/projekt",
                2_000_000,
                0,
                0.0,
            ),
            use_(
                date(2026, 11, 24),
                "claude-sonnet-5-5",
                "/home/ola/Inne",
                500_000,
                LOGGED_COST,
                1.5,
            ),
            use_(
                date(2026, 10, 1),
                "claude-opus-5-5",
                "/home/ola/Notatki",
                1_000_000,
                0,
                0.0,
            ),
        ],
        ..History::default()
    };
    let week = report(&h, &last_days(date(2026, 11, 24), 7, ""));
    assert_eq!(week.query.from, date(2026, 11, 18));
    assert_eq!(week.days.len(), 7);
    assert_eq!(week.days[2].date, date(2026, 11, 20));
    assert_eq!(week.days[2].totals.tokens.input, 1_000_000);
    assert_eq!(week.days[3].totals.tokens.requests, 0);
    assert_eq!(week.total.tokens.requests, 3);
    assert!(near(week.total.cost, 4.0 + 0.2 + 1.5));
    // The most expensive model first.
    assert_eq!(week.models.len(), 3);
    assert_eq!(week.models[0].name, "claude-opus-5-5");
    assert_eq!(week.models[1].name, "claude-sonnet-5-5");
    assert_eq!(week.projects[0].name, "/home/ola/Notatki/projekt");
    let notebook = report(&h, &last_days(date(2026, 11, 24), 7, "/home/ola/Notatki"));
    assert_eq!(notebook.total.tokens.requests, 2);
    assert_eq!(
        report(&h, &last_days(date(2026, 11, 24), 90, ""))
            .total
            .tokens
            .requests,
        4
    );
    assert_eq!(
        last_days(date(2026, 11, 24), 0, "").from,
        date(2026, 11, 24)
    );
    let backwards = Query {
        from: date(2026, 11, 24),
        to: date(2026, 11, 1),
        folder: String::new(),
    };
    assert!(report(&h, &backwards).days.is_empty());
}

/// The order of the lists: ties in cost go by tokens, then by name.
#[test]
fn reports_are_ordered_by_cost_tokens_and_name() {
    let day = |model: &str, project: &str, input: i64| DayUse {
        date: date(2026, 11, 24),
        model: model.to_owned(),
        project: project.to_owned(),
        flags: 0,
        tokens: Tokens {
            input,
            requests: 1,
            ..Tokens::default()
        },
        logged_cost: 0.0,
    };
    let h = History {
        days: vec![
            day("unknown-b", "/b", 10),
            day("unknown-a", "/a", 10),
            day("unknown-c", "/c", 30),
        ],
        ..History::default()
    };
    let r = report(&h, &last_days(date(2026, 11, 24), 1, ""));
    let models: Vec<&str> = r.models.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(models, ["unknown-c", "unknown-a", "unknown-b"]);
    let projects: Vec<&str> = r.projects.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(projects, ["/c", "/a", "/b"]);
    // Nothing is priced: the cost is not known, the tokens are counted.
    assert!(!r.total.cost_known());
    assert_eq!(r.total.unpriced_requests, 3);
    assert_eq!(r.total.unpriced_tokens, 50);
}

// ---- where the Rust differs from the C++ (each pinned) ----

#[test]
fn a_time_without_a_zone_is_read_as_utc() {
    let u = ClaudeUse {
        time: "2026-11-24T10:00:00".to_owned(),
        ..ClaudeUse::default()
    };
    let e = claude_event(&claude_line(&u), "").event.expect("an event");
    assert_eq!(e.msecs, msecs("2026-11-24T10:00:00Z"));
}

#[test]
fn times_before_1970_and_absurd_ones_are_no_times() {
    let long = "2026-11-24T10:00:00Z".repeat(4);
    for time in ["1969-12-31T23:59:59Z", "", "   ", long.as_str()] {
        let u = ClaudeUse {
            time: time.to_owned(),
            ..ClaudeUse::default()
        };
        assert!(
            claude_event(&claude_line(&u), "").event.is_none(),
            "{time:?}"
        );
    }
    // The time of the epoch itself is one.
    let u = ClaudeUse {
        time: "1970-01-01T00:00:00Z".to_owned(),
        ..ClaudeUse::default()
    };
    assert_eq!(claude_event(&claude_line(&u), "").event.unwrap().msecs, 0);
}

#[test]
fn long_texts_are_cut_as_the_c_plus_plus_cuts_them() {
    let u = ClaudeUse {
        id: "i".repeat(300),
        request: "r".repeat(300),
        model: format!("  {}  ", "m".repeat(300)),
        cwd: format!("/{}", "k".repeat(5000)),
        ..ClaudeUse::default()
    };
    let e = claude_event(&claude_line(&u), "/zapasowy").event.unwrap();
    assert_eq!(e.key, format!("{}:{}", "i".repeat(200), "r".repeat(200)));
    assert_eq!(e.model, "m".repeat(200));
    // (A folder name above 4096 characters is none: the file's last one.)
    assert_eq!(e.project, "/zapasowy");
}
