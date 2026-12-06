//! `tst_agentlimits.cpp`'s pure parts: which agents are Claude Code or Codex, where their sign-in
//! files are, the sign-in files read, the usage answers of both providers as windows, the
//! requests and the answers' failures.

mod common;

use std::collections::HashMap;

use brulion_agentlimits::{
    Credentials, Failure, Level, Limits, MAX_BODY_BYTES, Provider, claude_credentials,
    claude_usage, codex_credentials, codex_usage, credentials_file, failure_code, level_of,
    provider_of, read_credentials, usage_from, usage_from_result, usage_request,
};
use brulion_host::{HttpError, HttpRequest, HttpResponse};
use common::*;

fn provider_named(name: &str) -> Provider {
    match name {
        "claude" => Provider::Claude,
        "codex" => Provider::Codex,
        _ => Provider::None,
    }
}

fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

#[test]
fn providers() {
    let rows: &[(&str, &[&str], &str, &str)] = &[
        (
            "Claude Code preset",
            &["npx", "-y", "@agentclientprotocol/claude-agent-acp"],
            "",
            "claude",
        ),
        (
            "Codex preset",
            &["npx", "-y", "@agentclientprotocol/codex-acp"],
            "",
            "codex",
        ),
        (
            "Zed's adapter",
            &["npx", "@zed-industries/claude-code-acp@latest"],
            "",
            "claude",
        ),
        (
            "Zed's Codex",
            &["npx", "-y", "@zed-industries/codex-acp"],
            "",
            "codex",
        ),
        (
            "a Nix store path",
            &["/nix/store/abc-claude-agent-acp-0.109.0/bin/claude-agent-acp"],
            "",
            "claude",
        ),
        (
            "with the environment",
            &["env", "CODEX_HOME=/home/ola/praca", "codex-acp"],
            "",
            "codex",
        ),
        (
            "Gemini CLI",
            &["npx", "-y", "@google/gemini-cli", "--acp"],
            "",
            "",
        ),
        ("OpenCode", &["npx", "-y", "opencode-ai", "acp"], "", ""),
        (
            "own agent, initialize says Claude",
            &["/home/ola/bin/mój-agent"],
            "claude-agent-acp",
            "claude",
        ),
        (
            "own agent, initialize says Codex",
            &["agent"],
            "codex-acp",
            "codex",
        ),
        ("own agent", &["python3", "agent.py"], "Mój agent", ""),
        ("nothing", &[], "", ""),
    ];
    for (name, command, agent_name, provider) in rows {
        assert_eq!(
            provider_of(*command, agent_name).name(),
            *provider,
            "{name}"
        );
    }
}

#[test]
fn providers_by_program_names() {
    // The program's file name without ".exe", any case; the lower-case of Polish text.
    for word in [
        "C:/Program Files/bin/CLAUDE.EXE",
        "claude.cmd",
        "/usr/bin/Claude",
    ] {
        assert_eq!(provider_of(&[word], ""), Provider::Claude, "{word}");
    }
    assert_eq!(provider_of(&["codex.js"], ""), Provider::Codex);
    assert_eq!(provider_of(&["/opt/codex/bin/"], ""), Provider::None);
    assert_eq!(provider_of(&["claudette"], ""), Provider::None);
    assert_eq!(provider_of(&["ŻÓŁW-CODEX-ACP"], ""), Provider::Codex);
    assert_eq!(provider_of(&["x"], "KLAUDIA CODEX"), Provider::Codex);
    assert_eq!(provider_of(&["x"], "Claude"), Provider::Claude);
    assert_eq!(provider_of::<&str>(&[], "Claude Codex"), Provider::Claude);
}

#[test]
fn files() {
    let claude: &[&str] = &["npx", "-y", "@agentclientprotocol/claude-agent-acp"];
    let rows: &[(&str, &str, &[&str], &str, &str)] = &[
        (
            "Claude, the home folder",
            "claude",
            claude,
            "",
            "/home/żaneta/.claude/.credentials.json",
        ),
        (
            "Claude, the environment",
            "claude",
            claude,
            "CLAUDE_CONFIG_DIR=/srv/claude-praca",
            "/srv/claude-praca/.credentials.json",
        ),
        (
            "Claude, the command's own",
            "claude",
            &[
                "CLAUDE_CONFIG_DIR=/home/żaneta/.claude-druga",
                "npx",
                "claude-agent-acp",
            ],
            "CLAUDE_CONFIG_DIR=/srv/inny",
            "/home/żaneta/.claude-druga/.credentials.json",
        ),
        (
            "Claude, env with a tilde",
            "claude",
            &[
                "env",
                "-u",
                "X",
                "CLAUDE_CONFIG_DIR=~/konta/firma",
                "claude-agent-acp",
            ],
            "",
            "/home/żaneta/konta/firma/.credentials.json",
        ),
        (
            "Claude, an assignment after the program is an argument",
            "claude",
            &["claude-agent-acp", "CLAUDE_CONFIG_DIR=/x"],
            "",
            "/home/żaneta/.claude/.credentials.json",
        ),
        (
            "Codex, the home folder",
            "codex",
            &["codex-acp"],
            "",
            "/home/żaneta/.codex/auth.json",
        ),
        (
            "Codex, CODEX_HOME",
            "codex",
            &["codex-acp"],
            "CODEX_HOME=/opt/codex/",
            "/opt/codex/auth.json",
        ),
        ("neither", "", &["gemini"], "", ""),
    ];
    for (name, provider, command, environment, file) in rows {
        let mut env = HashMap::new();
        if let Some((key, value)) = environment.split_once('=') {
            env.insert(key.to_owned(), value.to_owned());
        }
        assert_eq!(
            credentials_file(provider_named(provider), *command, &env, "/home/żaneta"),
            *file,
            "{name}"
        );
    }
}

#[test]
fn files_edges() {
    let none: HashMap<String, String> = HashMap::new();
    let codex: &[&str] = &["codex-acp"];
    // A blank folder is no folder; "~" alone is the home; the flags of env take an argument.
    let blank = HashMap::from([("CODEX_HOME".to_owned(), "  ".to_owned())]);
    assert_eq!(
        credentials_file(Provider::Codex, codex, &blank, "/home/ola"),
        "/home/ola/.codex/auth.json"
    );
    let tilde = HashMap::from([("CODEX_HOME".to_owned(), "~".to_owned())]);
    assert_eq!(
        credentials_file(Provider::Codex, codex, &tilde, "/home/ola"),
        "/home/ola/auth.json"
    );
    assert_eq!(
        credentials_file(
            Provider::Codex,
            &[
                "env",
                "-C",
                "/tmp",
                "-i",
                "A=b",
                "CODEX_HOME=/a/../b//c",
                "x"
            ],
            &none,
            "/home/ola"
        ),
        "/b/c/auth.json"
    );
    // The last assignment of the command wins; an empty name is no assignment.
    assert_eq!(
        credentials_file(
            Provider::Codex,
            &["CODEX_HOME=/a", "CODEX_HOME=/b", "codex-acp"],
            &none,
            "/home/ola"
        ),
        "/b/auth.json"
    );
    assert_eq!(
        credentials_file(
            Provider::Codex,
            &["=x", "CODEX_HOME=/a"],
            &none,
            "/home/ola"
        ),
        "/home/ola/.codex/auth.json"
    );
    // No home: the current folder.
    assert_eq!(
        credentials_file(Provider::Claude, &["claude"], &none, ""),
        ".claude/.credentials.json"
    );
    assert_eq!(
        credentials_file(Provider::None, &["claude"], &none, "/home/ola"),
        ""
    );
}

#[test]
fn claude_credentials_read() {
    struct Row {
        name: &'static str,
        json: &'static str,
        failure: &'static str,
        token: &'static str,
        plan: &'static str,
        expires: i64,
    }
    let rows = [
        Row {
            name: "signed in",
            json: r#"{"claudeAiOauth":{"accessToken":" sk-ant-oat01-fake ","refreshToken":"sk-ant-ort01-fake","expiresAt":1795370400000,"scopes":["user:inference","user:profile"],"subscriptionType":"max","rateLimitTier":"default_claude_max_20x"}}"#,
            failure: "",
            token: "sk-ant-oat01-fake",
            plan: "max",
            expires: 1_795_370_400_000,
        },
        Row {
            name: "no expiry",
            json: r#"{"claudeAiOauth":{"accessToken":"t0k3n"}}"#,
            failure: "",
            token: "t0k3n",
            plan: "",
            expires: 0,
        },
        Row {
            name: "no OAuth sign-in",
            json: r#"{"mcpOAuth":{}}"#,
            failure: "no_credentials",
            token: "",
            plan: "",
            expires: 0,
        },
        Row {
            name: "empty token",
            json: r#"{"claudeAiOauth":{"accessToken":""}}"#,
            failure: "no_credentials",
            token: "",
            plan: "",
            expires: 0,
        },
        Row {
            name: "a token that is no text",
            json: r#"{"claudeAiOauth":{"accessToken":12}}"#,
            failure: "no_credentials",
            token: "",
            plan: "",
            expires: 0,
        },
        Row {
            name: "not JSON",
            json: "claudeAiOauth=abc",
            failure: "unreadable",
            token: "",
            plan: "",
            expires: 0,
        },
        Row {
            name: "an array",
            json: "[1,2]",
            failure: "unreadable",
            token: "",
            plan: "",
            expires: 0,
        },
        Row {
            name: "empty file",
            json: "",
            failure: "unreadable",
            token: "",
            plan: "",
            expires: 0,
        },
    ];
    for row in rows {
        let c = claude_credentials(row.json.as_bytes());
        assert_eq!(failure_code(c.failure), row.failure, "{}", row.name);
        assert_eq!(c.token, row.token, "{}", row.name);
        assert_eq!(c.plan, row.plan, "{}", row.name);
        assert_eq!(c.expires_at_ms.unwrap_or(0), row.expires, "{}", row.name);
    }
    // A long plan is cut to 40 characters.
    let long = format!(
        r#"{{"claudeAiOauth":{{"accessToken":"x","subscriptionType":"{}"}}}}"#,
        "ż".repeat(60)
    );
    assert_eq!(claude_credentials(long.as_bytes()).plan.chars().count(), 40);
}

#[test]
fn codex_credentials_read() {
    let id = jwt(
        r#"{"https://api.openai.com/auth":{"chatgpt_plan_type":"plus","chatgpt_account_id":"konto-żółw"},"email":"ola@example.org"}"#,
    );
    let access = jwt(r#"{"exp":1795370400}"#);
    let file = |tokens: &str| {
        format!(
            r#"{{"OPENAI_API_KEY":null,"tokens":{tokens},"last_refresh":"2026-11-20T10:00:00Z"}}"#
        )
    };
    let with_account = format!(
        r#"{{"id_token":"{id}","access_token":"{access}","refresh_token":"rt-fake","account_id":"ws-1234"}}"#
    );
    let mut c = codex_credentials(file(&with_account).as_bytes());
    assert!(c.ok());
    assert_eq!(c.token, access);
    assert_eq!(c.account_id, "ws-1234");
    assert_eq!(c.plan, "plus");
    assert_eq!(c.expires_at_ms, Some(utc(2026, 11, 22, 18, 0)));

    // Without account_id: the id token's workspace; an opaque access token has no expiry.
    let without =
        format!(r#"{{"id_token":"{id}","access_token":"opaque-token","refresh_token":"rt-fake"}}"#);
    c = codex_credentials(file(&without).as_bytes());
    assert!(c.ok());
    assert_eq!(c.account_id, "konto-żółw");
    assert_eq!(c.expires_at_ms, None);

    // An API key's sign-in: no tokens, no subscription.
    c = codex_credentials(br#"{"OPENAI_API_KEY":"sk-proj-fake"}"#);
    assert_eq!(c.failure, Failure::ApiKey);
    c = codex_credentials(br#"{"auth_mode":"apikey","tokens":null}"#);
    assert_eq!(c.failure, Failure::ApiKey);
    c = codex_credentials(br#"{"auth_mode":"ApiKey"}"#);
    assert_eq!(c.failure, Failure::ApiKey);
    c = codex_credentials(br#"{"OPENAI_API_KEY":null}"#);
    assert_eq!(c.failure, Failure::NoCredentials);
    c = codex_credentials(br#"{"OPENAI_API_KEY":"  "}"#);
    assert_eq!(c.failure, Failure::NoCredentials);
    c = codex_credentials(br#"{"tokens":{"id_token":"zepsuty.token"}}"#);
    assert_eq!(c.failure, Failure::NoCredentials);
    c = codex_credentials(b"not json");
    assert_eq!(c.failure, Failure::Unreadable);
    c = codex_credentials(b"[]");
    assert_eq!(c.failure, Failure::Unreadable);
    // A malformed id token leaves the plan unknown, nothing else.
    c = codex_credentials(
        br#"{"tokens":{"access_token":"a.b","id_token":"x.!!!.y","account_id":"w"}}"#,
    );
    assert!(c.ok());
    assert!(c.plan.is_empty());
}

#[test]
fn read_files() {
    assert_eq!(
        read_credentials(Provider::Claude, "/nonexistent/brulion/.credentials.json").failure,
        Failure::NoCredentials
    );
    assert_eq!(
        read_credentials(Provider::None, "/etc/hostname").failure,
        Failure::NoCredentials
    );
    assert_eq!(
        read_credentials(Provider::Claude, "").failure,
        Failure::NoCredentials
    );
    let dir = std::env::temp_dir().join(format!("brulion-agentlimits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(".credentials.json");
    std::fs::write(&file, br#"{"claudeAiOauth":{"accessToken":"z-pliku"}}"#).unwrap();
    let path = file.to_str().unwrap();
    assert_eq!(read_credentials(Provider::Claude, path).token, "z-pliku");
    // A folder where the file should be.
    assert_eq!(
        read_credentials(Provider::Codex, dir.to_str().unwrap()).failure,
        Failure::Unreadable
    );
    // A file above 1 MiB.
    let big = dir.join("big.json");
    std::fs::write(&big, vec![b' '; MAX_BODY_BYTES + 1]).unwrap();
    assert_eq!(
        read_credentials(Provider::Claude, big.to_str().unwrap()).failure,
        Failure::Unreadable
    );
    std::fs::remove_dir_all(&dir).ok();
}

fn windows(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|r| (*r).to_owned()).collect()
}

#[test]
fn claude_answers() {
    struct Row {
        name: &'static str,
        json: String,
        failure: &'static str,
        windows: Vec<String>,
    }
    let row = |name, json: &str, failure, rows: &[&str]| Row {
        name,
        json: json.to_owned(),
        failure,
        windows: windows(rows),
    };
    let rows = [
        row(
            "Max",
            CLAUDE_MAX,
            "",
            &[
                "five_hour session - 12 300 2026-11-22T18:00:00Z",
                "seven_day weekly - 68 10080 2026-11-27T07:00:00Z",
                "seven_day_opus model Opus 91 10080 2026-11-27T07:00:00Z",
                "seven_day_sonnet model Sonnet 3.5 10080 -",
            ],
        ),
        row(
            "a model's week in limits, extra usage",
            CLAUDE_SCOPED,
            "",
            &[
                "five_hour session - 100 300 2026-11-22T16:00:00Z",
                "seven_day weekly - 50 10080 2026-11-29T09:30:00Z",
                "seven_day_fable model Fable 80 10080 2026-11-29T09:30:00Z",
                "extra_usage monthly - 25 43200 -",
            ],
        ),
        row(
            "over 100 and under 0 clamped",
            r#"{"five_hour":{"utilization":130.2,"resets_at":"2026-11-22T18:00:00Z"},"seven_day":{"utilization":-4,"resets_at":"zła data"}}"#,
            "",
            &[
                "five_hour session - 100 300 2026-11-22T18:00:00Z",
                "seven_day weekly - 0 10080 -",
            ],
        ),
        row(
            "a window not started",
            r#"{"five_hour":{"utilization":null,"resets_at":null},"seven_day":{"utilization":7,"resets_at":null}}"#,
            "",
            &["seven_day weekly - 7 10080 -"],
        ),
        row("windows as text", r#"{"five_hour":"12%"}"#, "", &[]),
        row(
            "extra usage by utilization",
            r#"{"five_hour":null,"seven_day":null,"extra_usage":{"is_enabled":true,"monthly_limit":null,"used_credits":null,"utilization":64}}"#,
            "",
            &["extra_usage monthly - 64 43200 -"],
        ),
        row(
            "an error object",
            r#"{"type":"error","error":{"type":"authentication_error"}}"#,
            "malformed",
            &[],
        ),
        row(
            "HTML",
            "<html><body>Bad gateway</body></html>",
            "malformed",
            &[],
        ),
        row("empty", "", "malformed", &[]),
        row("null", "null", "malformed", &[]),
        row("cut off", &CLAUDE_MAX[..60], "malformed", &[]),
    ];
    for row in rows {
        let limits = claude_usage(row.json.as_bytes(), Some(checked()));
        assert_eq!(failure_code(limits.failure), row.failure, "{}", row.name);
        assert_eq!(lines(&limits), row.windows, "{}", row.name);
        assert_eq!(limits.provider, Provider::Claude, "{}", row.name);
        assert_eq!(limits.checked_at_ms, Some(checked()), "{}", row.name);
    }
}

#[test]
fn codex_answers() {
    struct Row {
        name: &'static str,
        json: &'static str,
        failure: &'static str,
        plan: &'static str,
        windows: Vec<String>,
    }
    let rows = [
        Row {
            name: "Plus",
            json: CODEX_PLUS,
            failure: "",
            plan: "plus",
            windows: windows(&[
                "primary session - 23 300 2026-11-22T18:00:00Z",
                "secondary weekly - 41.5 10080 2026-11-27T07:00:00Z",
                "model:GPT-5.3-Codex-Spark:primary model GPT-5.3-Codex-Spark 5 300 2026-11-22T18:00:00Z",
            ]),
        },
        Row {
            name: "Free: a month",
            json: CODEX_FREE,
            failure: "",
            plan: "free",
            windows: windows(&["primary monthly - 100 43200 2026-11-22T15:30:00Z"]),
        },
        Row {
            name: "no lengths on Pro",
            json: r#"{"plan_type":"pro","rate_limit":{"primary_window":{"used_percent":2},"secondary_window":{"used_percent":9,"reset_at":1796083200}}}"#,
            failure: "",
            plan: "pro",
            windows: windows(&[
                "primary session - 2 300 -",
                "secondary weekly - 9 10080 2026-12-01T00:00:00Z",
            ]),
        },
        Row {
            name: "no limits on the plan",
            json: r#"{"plan_type":"team","rate_limit":null}"#,
            failure: "",
            plan: "team",
            windows: vec![],
        },
        Row {
            name: "percent as text",
            json: r#"{"rate_limit":{"primary_window":{"used_percent":"5"}}}"#,
            failure: "",
            plan: "",
            windows: vec![],
        },
        Row {
            name: "a detail object",
            json: r#"{"detail":"Unauthorized"}"#,
            failure: "malformed",
            plan: "",
            windows: vec![],
        },
        Row {
            name: "not JSON",
            json: "{plan_type: plus}",
            failure: "malformed",
            plan: "",
            windows: vec![],
        },
    ];
    for row in rows {
        let limits = codex_usage(row.json.as_bytes(), Some(checked()));
        assert_eq!(failure_code(limits.failure), row.failure, "{}", row.name);
        assert_eq!(limits.plan, row.plan, "{}", row.name);
        assert_eq!(lines(&limits), row.windows, "{}", row.name);
        assert_eq!(limits.provider, Provider::Codex, "{}", row.name);
    }
}

#[test]
fn levels() {
    assert_eq!(level_of(0.0), Level::Normal);
    assert_eq!(level_of(80.0), Level::Normal);
    assert_eq!(level_of(80.5), Level::Warning);
    assert_eq!(level_of(99.9), Level::Warning);
    assert_eq!(level_of(100.0), Level::Danger);
    assert_eq!(
        claude_usage(CLAUDE_MAX.as_bytes(), Some(checked())).highest(),
        91.0
    );
    assert_eq!(Limits::default().highest(), 0.0);
}

#[test]
fn requests() {
    let mut c = Credentials {
        token: "sk-ant-oat01-fake".to_owned(),
        ..Credentials::default()
    };
    let mut r = usage_request(Provider::Claude, &c);
    assert_eq!(r.method, "GET");
    assert_eq!(r.url, "https://api.anthropic.com/api/oauth/usage");
    assert_eq!(
        header(&r, "authorization"),
        Some("Bearer sk-ant-oat01-fake")
    );
    assert_eq!(header(&r, "anthropic-beta"), Some("oauth-2025-04-20"));
    assert!(
        header(&r, "user-agent")
            .unwrap()
            .starts_with("claude-code/")
    );
    assert_eq!(header(&r, "chatgpt-account-id"), None);
    assert!(r.timeout_ms > 0);
    assert_eq!(MAX_BODY_BYTES, 1024 * 1024);

    c.token = "eyJ.fake.token".to_owned();
    c.account_id = "ws-1234".to_owned();
    r = usage_request(Provider::Codex, &c);
    assert_eq!(r.url, "https://chatgpt.com/backend-api/wham/usage");
    assert!(r.url.starts_with("https://"));
    assert_eq!(header(&r, "authorization"), Some("Bearer eyJ.fake.token"));
    assert_eq!(header(&r, "chatgpt-account-id"), Some("ws-1234"));
    assert_eq!(header(&r, "anthropic-beta"), None);
    c.account_id.clear();
    assert_eq!(
        header(&usage_request(Provider::Codex, &c), "chatgpt-account-id"),
        None
    );
}

#[test]
fn answers() {
    for (name, status, failure) in [
        ("ok", 200u16, ""),
        ("no network", 0, "offline"),
        ("expired token", 401, "signed_out"),
        ("forbidden", 403, "signed_out"),
        ("too many", 429, "rate_limited"),
        ("server", 503, "server_error"),
        ("not found", 404, "server_error"),
    ] {
        let response = HttpResponse {
            status,
            body: CLAUDE_MAX.as_bytes().to_vec(),
            ..HttpResponse::default()
        };
        let limits = usage_from(Provider::Claude, &response, Some(checked()));
        assert_eq!(failure_code(limits.failure), failure, "{name}");
        assert_eq!(
            limits.status,
            if status == 200 { 0 } else { i32::from(status) },
            "{name}"
        );
        assert_eq!(limits.windows.is_empty(), status != 200, "{name}");
    }
}

// ---- where the Rust differs from the C++ (each pinned) ----

#[test]
fn a_request_without_a_response_is_offline() {
    for error in [
        HttpError::Network("Host not found".to_owned()),
        HttpError::Timeout,
        HttpError::Cancelled,
    ] {
        let limits = usage_from_result(Provider::Codex, &Err(error), Some(checked()));
        assert_eq!(limits.failure, Failure::Offline);
        assert_eq!(limits.status, 0);
        assert_eq!(limits.provider, Provider::Codex);
    }
}

#[test]
fn a_body_above_one_mebibyte_is_refused() {
    let big = |len| {
        let mut body = CLAUDE_MAX.as_bytes().to_vec();
        body.resize(len, b' ');
        Ok(HttpResponse {
            status: 200,
            body,
            ..HttpResponse::default()
        })
    };
    assert!(usage_from_result(Provider::Claude, &big(MAX_BODY_BYTES), None).ok());
    let refused = usage_from_result(Provider::Claude, &big(MAX_BODY_BYTES + 1), None);
    assert_eq!(refused.failure, Failure::Offline);
    assert!(refused.windows.is_empty());
}

#[test]
fn a_time_without_a_zone_is_read_as_utc() {
    let limits = claude_usage(
        br#"{"five_hour":{"utilization":1,"resets_at":"2026-11-22T18:00:00"}}"#,
        None,
    );
    assert_eq!(
        limits.windows[0].resets_at_ms,
        Some(utc(2026, 11, 22, 18, 0))
    );
    assert_eq!(limits.checked_at_ms, None);
    // An offset, a long fraction, spaces around.
    let limits = claude_usage(
        br#"{"five_hour":{"utilization":1,"resets_at":" 2026-11-22T19:00:00.123456789+01:00 "}}"#,
        None,
    );
    assert_eq!(
        limits.windows[0].resets_at_ms,
        Some(utc(2026, 11, 22, 18, 0) + 123)
    );
}

#[test]
fn a_reset_from_seconds_after_the_check() {
    // Without a check time a window with only reset_after_seconds has no reset.
    let limits = codex_usage(CODEX_FREE.as_bytes(), None);
    assert_eq!(limits.windows[0].resets_at_ms, None);
    // A negative or absent offset gives none either.
    let limits = codex_usage(
        br#"{"rate_limit":{"primary_window":{"used_percent":1,"reset_after_seconds":-5}}}"#,
        Some(checked()),
    );
    assert_eq!(limits.windows[0].resets_at_ms, None);
    // Unix seconds win over the offset.
    let limits = codex_usage(
        br#"{"rate_limit":{"primary_window":{"used_percent":1,"reset_at":1795370400,"reset_after_seconds":5}}}"#,
        Some(checked()),
    );
    assert_eq!(limits.windows[0].resets_at_ms, Some(1_795_370_400_000));
}

#[test]
fn credentials_never_show_their_token() {
    let c = Credentials {
        token: "sk-ant-oat01-niewidoczny".to_owned(),
        ..Credentials::default()
    };
    let shown = format!("{c:?}");
    assert!(!shown.contains("niewidoczny"), "{shown}");
    assert!(shown.contains("***"));
}
