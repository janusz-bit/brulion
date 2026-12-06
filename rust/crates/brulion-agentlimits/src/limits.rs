//! `limits.h`: the subscription limits of an AI agent's account — Claude Code's and Codex's —
//! as the agents' own programs read them. Everything here is pure (JSON in, windows out; a
//! request built from credentials) but [`read_credentials`], which reads a file.
//!
//! * Claude: `GET https://api.anthropic.com/api/oauth/usage` with the OAuth access token of
//!   `${CLAUDE_CONFIG_DIR:-~/.claude}/.credentials.json` (`claudeAiOauth.accessToken`),
//!   `anthropic-beta: oauth-2025-04-20` and Claude Code's user agent: `{five_hour, seven_day,
//!   seven_day_<model>, limits [weekly_scoped with a model], extra_usage}`.
//! * Codex: `GET https://chatgpt.com/backend-api/wham/usage` with the ChatGPT access token of
//!   `${CODEX_HOME:-~/.codex}/auth.json` (`tokens.access_token`) and its workspace
//!   (`Chatgpt-Account-Id`): `{plan_type, rate_limit {primary_window, secondary_window},
//!   additional_rate_limits [{limit_name, rate_limit}]}`.
//!
//! A token is never refreshed here (that would rotate the agent's own sign-in): an expired one
//! says so. Times are milliseconds since the epoch, UTC (`Option<i64>`: `None` is the C++'s
//! invalid `QDateTime`).

use std::collections::HashMap;
use std::io::Read;

use brulion_host::{Header, HttpRequest, HttpResponse, HttpResult};
use brulion_qt::{base64, date_time_from_iso, eq_ignoring_case, left};
use brulion_qtjson::{Value, parse};
use brulion_util::unicode::{to_lower, to_upper_char};

const SESSION_MINUTES: i32 = 5 * 60;
const WEEK_MINUTES: i32 = 7 * 24 * 60;
const MONTH_MINUTES: i32 = 30 * 24 * 60;
/// The most a sign-in file or an answer's body may hold (1 MiB).
pub const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_FILE_BYTES: u64 = MAX_BODY_BYTES as u64;

/// The usage endpoints (https only, the providers' own hosts).
pub const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
pub const CODEX_USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
/// The user agent Claude's endpoint answers (Claude Code's).
pub const CLAUDE_USER_AGENT: &str = "claude-code/2.1.273";
/// A percentage above this is a warning.
pub const WARNING_PERCENT: f64 = 80.0;

/// Whose limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Provider {
    #[default]
    None,
    /// Claude Code (claude-agent-acp, claude-code-acp, `claude`).
    Claude,
    /// Codex (codex-acp, `codex`).
    Codex,
}

impl Provider {
    /// "claude", "codex", "" for `None` (`providerName`).
    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::None => "",
        }
    }
}

/// `providerName`.
pub fn provider_name(provider: Provider) -> &'static str {
    provider.name()
}

/// `name` as a word of a command: its file name without ".exe"/".cmd"/".bat"/".js", lower-case.
fn program_name(word: &str) -> String {
    let file = word.rsplit('/').next().unwrap_or(word);
    let mut base = to_lower(file);
    for suffix in [".exe", ".cmd", ".bat", ".js"] {
        if base.ends_with(suffix) {
            base.truncate(base.len() - suffix.len());
        }
    }
    base
}

/// The provider an agent is: by its command line's words (the program and its arguments; npx's
/// package names count — "@agentclientprotocol/claude-agent-acp", "@zed-industries/codex-acp"),
/// else by what its initialize said it is (`agent_name`: "claude-agent-acp", "codex-acp").
/// `None` for anything else (Gemini CLI, OpenCode, an agent of the user's own).
pub fn provider_of<S: AsRef<str>>(command: &[S], agent_name: &str) -> Provider {
    for word in command {
        let word = word.as_ref();
        let lower = to_lower(word);
        let program = program_name(word);
        if lower.contains("claude-agent-acp")
            || lower.contains("claude-code-acp")
            || program == "claude"
        {
            return Provider::Claude;
        }
        if lower.contains("codex-acp") || program == "codex" {
            return Provider::Codex;
        }
    }
    let name = to_lower(agent_name);
    if name.contains("claude") {
        Provider::Claude
    } else if name.contains("codex") {
        Provider::Codex
    } else {
        Provider::None
    }
}

/// `QDir(dir).filePath(name)` for a name that is not absolute.
fn file_path(dir: &str, name: &str) -> String {
    let dir = if dir.is_empty() { "." } else { dir };
    if name.starts_with('/') {
        name.to_owned()
    } else if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// The file with the account's sign-in: Claude's `.credentials.json` in `CLAUDE_CONFIG_DIR`,
/// Codex's `auth.json` in `CODEX_HOME` — as the agent's command sets them (`VAR=value program …`,
/// `env VAR=value …`), else as `environment` does, else under `home` (~/.claude, ~/.codex). ""
/// for `None`.
pub fn credentials_file<S: AsRef<str>>(
    provider: Provider,
    command: &[S],
    environment: &HashMap<String, String>,
    home: &str,
) -> String {
    let variable = match provider {
        Provider::Claude => "CLAUDE_CONFIG_DIR",
        Provider::Codex => "CODEX_HOME",
        Provider::None => return String::new(),
    };
    // The assignments in front of the program (`VAR=value prog`, `env [-flags] VAR=value prog`).
    let mut dir = String::new();
    let env = command
        .first()
        .is_some_and(|first| program_name(first.as_ref()) == "env");
    let mut i = usize::from(env);
    while i < command.len() {
        let word = command[i].as_ref();
        if env && word.starts_with('-') {
            if word == "-u" || word == "-C" || word == "-S" {
                i += 1; // (its argument)
            }
            i += 1;
            continue;
        }
        let Some(eq) = word.find('=').filter(|&eq| eq > 0) else {
            break;
        };
        if word[..eq] == *variable {
            dir = word[eq + 1..].to_owned();
        }
        i += 1;
    }
    if dir.is_empty() {
        dir = environment.get(variable).cloned().unwrap_or_default();
    }
    if dir.starts_with("~/") || dir == "~" {
        dir = format!("{home}{}", &dir[1..]);
    }
    if dir.trim().is_empty() {
        dir = file_path(
            home,
            if provider == Provider::Claude {
                ".claude"
            } else {
                ".codex"
            },
        );
    }
    brulion_qt::clean_path(&file_path(
        &dir,
        if provider == Provider::Claude {
            ".credentials.json"
        } else {
            "auth.json"
        },
    ))
}

/// Why no limits can be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Failure {
    #[default]
    None,
    /// No sign-in file (not signed in, or the sign-in is in the system's keyring).
    NoCredentials,
    /// The file cannot be read, or is no JSON with a token.
    Unreadable,
    /// Signed in with an API key: no subscription, no limits.
    ApiKey,
    /// The token's own expiry is past (the agent renews it when it runs).
    Expired,
    /// The provider refused the token (401, 403).
    SignedOut,
    /// The provider asks to wait (429).
    RateLimited,
    /// No answer (no network, a timeout).
    Offline,
    /// Another answer (5xx, …).
    ServerError,
    /// An answer that is not the usage JSON.
    Malformed,
}

/// "no_credentials", "unreadable", "api_key", "expired", "signed_out", "rate_limited", "offline",
/// "server_error", "malformed"; "" for `None`.
pub fn failure_code(failure: Failure) -> &'static str {
    match failure {
        Failure::None => "",
        Failure::NoCredentials => "no_credentials",
        Failure::Unreadable => "unreadable",
        Failure::ApiKey => "api_key",
        Failure::Expired => "expired",
        Failure::SignedOut => "signed_out",
        Failure::RateLimited => "rate_limited",
        Failure::Offline => "offline",
        Failure::ServerError => "server_error",
        Failure::Malformed => "malformed",
    }
}

/// The sign-in of an account, as read from its file. Held only for a request; its `Debug` never
/// shows the token.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Credentials {
    /// The OAuth / ChatGPT access token ("" none).
    pub token: String,
    /// Codex: the ChatGPT workspace (`tokens.account_id`).
    pub account_id: String,
    /// The token's own expiry (UTC ms; `None`: not known).
    pub expires_at_ms: Option<i64>,
    /// What the file says of the plan ("max", "pro", "plus"; "" not known).
    pub plan: String,
    pub failure: Failure,
}

impl Credentials {
    pub fn ok(&self) -> bool {
        self.failure == Failure::None && !self.token.is_empty()
    }
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("token", &if self.token.is_empty() { "" } else { "***" })
            .field("account_id", &self.account_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("plan", &self.plan)
            .field("failure", &self.failure)
            .finish()
    }
}

/// The JSON object a sign-in file is.
fn credentials_root(json: &[u8]) -> Option<Value> {
    match parse(json) {
        Ok(value) if value.is_object() => Some(value),
        _ => None,
    }
}

/// `QString::trimmed()` of a string member.
fn trimmed(value: &Value) -> String {
    value.to_qstring().trim().to_owned()
}

/// A number of seconds or milliseconds that is positive and finite, as an integer.
fn positive(value: f64) -> Option<i64> {
    (value > 0.0 && value.is_finite()).then_some(value as i64)
}

/// Claude's `.credentials.json`: `{"claudeAiOauth": {"accessToken", "expiresAt" (ms),
/// "subscriptionType"}}`.
pub fn claude_credentials(json: &[u8]) -> Credentials {
    let mut out = Credentials::default();
    let Some(root) = credentials_root(json) else {
        out.failure = Failure::Unreadable;
        return out;
    };
    let oauth = root.get("claudeAiOauth");
    out.token = trimmed(oauth.get("accessToken"));
    if out.token.is_empty() {
        out.failure = Failure::NoCredentials;
        return out;
    }
    out.expires_at_ms = positive(oauth.get("expiresAt").to_double());
    out.plan = left(&trimmed(oauth.get("subscriptionType")), 40).to_owned();
    out
}

/// The claims of a JWT's payload (undefined when it is none).
fn jwt_claims(token: &str) -> Value {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Value::Undefined;
    }
    let payload = base64::decode_lenient_url(parts[1].as_bytes());
    match parse(&payload) {
        Ok(claims) if claims.is_object() => claims,
        _ => Value::Undefined,
    }
}

/// Codex's `auth.json`: `{"OPENAI_API_KEY", "tokens": {"access_token", "account_id",
/// "id_token"}}` — the plan from the id token's claims, the expiry from the access token's when
/// it is a JWT.
pub fn codex_credentials(json: &[u8]) -> Credentials {
    let mut out = Credentials::default();
    let Some(root) = credentials_root(json) else {
        out.failure = Failure::Unreadable;
        return out;
    };
    let tokens = root.get("tokens");
    out.token = trimmed(tokens.get("access_token"));
    if out.token.is_empty() {
        // An API key's sign-in has no tokens: nothing to show.
        let api_key = !trimmed(root.get("OPENAI_API_KEY")).is_empty()
            || eq_ignoring_case(&root.get("auth_mode").to_qstring(), "apikey");
        out.failure = if api_key {
            Failure::ApiKey
        } else {
            Failure::NoCredentials
        };
        return out;
    }
    out.account_id = trimmed(tokens.get("account_id"));
    let id_claims = jwt_claims(&tokens.get("id_token").to_qstring());
    let auth = id_claims.get("https://api.openai.com/auth");
    out.plan = left(&trimmed(auth.get("chatgpt_plan_type")), 40).to_owned();
    if out.account_id.is_empty() {
        out.account_id = trimmed(auth.get("chatgpt_account_id"));
    }
    let exp = jwt_claims(&out.token).get("exp").to_double();
    out.expires_at_ms = positive(exp).map(|seconds| seconds.saturating_mul(1000));
    out
}

/// The credentials of `provider` in `file` (at most 1 MiB is read): `NoCredentials` when it is
/// not there, `Unreadable` when it cannot be read.
pub fn read_credentials(provider: Provider, file: &str) -> Credentials {
    let failed = |failure| Credentials {
        failure,
        ..Credentials::default()
    };
    if provider == Provider::None || file.is_empty() {
        return failed(Failure::NoCredentials);
    }
    let path = std::path::Path::new(file);
    if !path.exists() {
        return failed(Failure::NoCredentials);
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return failed(Failure::Unreadable);
    };
    if meta.is_dir() || meta.len() > MAX_FILE_BYTES {
        return failed(Failure::Unreadable);
    }
    let Ok(f) = std::fs::File::open(path) else {
        return failed(Failure::Unreadable);
    };
    let mut json = Vec::new();
    if f.take(MAX_FILE_BYTES).read_to_end(&mut json).is_err() {
        return failed(Failure::Unreadable);
    }
    if provider == Provider::Claude {
        claude_credentials(&json)
    } else {
        codex_credentials(&json)
    }
}

/// The kind of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Kind {
    /// The five hours (Claude's five_hour, Codex's primary window).
    #[default]
    Session,
    /// The week, all models.
    Weekly,
    /// A model's own weekly allowance ("Opus", "GPT-5.3-Codex-Spark").
    Model,
    /// A month (Codex Free's, Claude's extra usage spending).
    Monthly,
}

/// One limit window of an account.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Window {
    /// Stable per provider: "five_hour", "seven_day", "seven_day_opus", "primary", …
    pub id: String,
    pub kind: Kind,
    /// A `Model` window's model as the provider names it ("" others).
    pub model: String,
    /// How long the window is (300, 10080; 0 not known).
    pub minutes: i32,
    /// 0–100.
    pub used_percent: f64,
    /// UTC ms; `None`: not known (a window not started).
    pub resets_at_ms: Option<i64>,
}

/// The limits of one account at one time.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Limits {
    pub provider: Provider,
    /// "max", "pro", "plus", "team" … as the provider gives it ("" not known).
    pub plan: String,
    /// Sessions first, then the week, the models' weeks, the months.
    pub windows: Vec<Window>,
    /// When they were read (UTC ms; `None`: never).
    pub checked_at_ms: Option<i64>,
    pub failure: Failure,
    /// The HTTP status of a failed answer (0 none).
    pub status: i32,
}

impl Limits {
    pub fn ok(&self) -> bool {
        self.failure == Failure::None
    }

    /// The most used window's percentage (0 without windows).
    pub fn highest(&self) -> f64 {
        self.windows
            .iter()
            .fold(0.0, |top, w| top.max(w.used_percent))
    }
}

/// How a percentage is shown: "warning" above 80 %, "danger" at 100 %.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Normal,
    Warning,
    Danger,
}

pub fn level_of(used_percent: f64) -> Level {
    if used_percent >= 100.0 {
        Level::Danger
    } else if used_percent > WARNING_PERCENT {
        Level::Warning
    } else {
        Level::Normal
    }
}

fn clamp_percent(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

/// What the C++'s `(\.\d{3})\d+` replacement does: more than three digits of a fraction cut to
/// three (Python's microseconds; Qt reads three).
fn shorten_fractions(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        out.push(chars[i]);
        if chars[i] == '.' {
            let digits = chars[i + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if digits >= 4 {
                out.extend(&chars[i + 1..i + 4]);
                i += 1 + digits;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// An ISO time as the providers write it ("2026-11-22T18:00:00.123456+00:00", "…Z"), in UTC ms.
/// A time without a zone is read as UTC (the C++ takes the system's zone).
fn iso_time(value: &Value) -> Option<i64> {
    let text = trimmed(value);
    if text.is_empty() {
        return None;
    }
    let time =
        date_time_from_iso(&text).or_else(|| date_time_from_iso(&shorten_fractions(&text)))?;
    Some(time.utc_ms(0))
}

/// A time given in Unix seconds (0 or none: `None`), in ms.
fn unix_time(value: &Value) -> Option<i64> {
    positive(value.to_double()).map(|seconds| seconds.saturating_mul(1000))
}

/// "opus" → "Opus", "sonnet_4" → "Sonnet 4".
fn model_name(key: &str) -> String {
    let spaced = key.replace('_', " ");
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => format!("{}{}", to_upper_char(first), chars.as_str()),
        None => String::new(),
    }
}

/// `name.toLower()` with every run of characters outside a–z and 0–9 as one "_".
fn model_key(name: &str) -> String {
    let mut out = String::new();
    let mut in_run = false;
    for c in to_lower(name).chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('_');
            in_run = true;
        }
    }
    out
}

fn kind_for(minutes: i32) -> Kind {
    if minutes >= MONTH_MINUTES {
        Kind::Monthly
    } else if minutes >= 24 * 60 {
        Kind::Weekly
    } else {
        Kind::Session
    }
}

fn kind_order(kind: Kind) -> u8 {
    match kind {
        Kind::Session => 0,
        Kind::Weekly => 1,
        Kind::Model => 2,
        Kind::Monthly => 3,
    }
}

fn sort_windows(windows: &mut [Window]) {
    windows.sort_by_key(|w| kind_order(w.kind));
}

/// A Codex window (`{used_percent, limit_window_seconds, reset_after_seconds, reset_at}`); `None`
/// when it is none.
fn codex_window(
    value: &Value,
    id: &str,
    fallback_minutes: i32,
    checked_at_ms: Option<i64>,
) -> Option<Window> {
    if !value.get("used_percent").is_double() {
        return None;
    }
    let seconds = value.get("limit_window_seconds").to_double();
    let minutes = if seconds > 0.0 && seconds.is_finite() {
        (seconds / 60.0).round() as i32
    } else {
        fallback_minutes
    };
    let resets_at_ms = unix_time(value.get("reset_at")).or_else(|| {
        let checked = checked_at_ms?;
        let after = value.get("reset_after_seconds").to_double_or(-1.0);
        (after >= 0.0 && after.is_finite())
            .then(|| checked.saturating_add((after as i64).saturating_mul(1000)))
    });
    Some(Window {
        id: id.to_owned(),
        kind: kind_for(minutes),
        model: String::new(),
        minutes,
        used_percent: clamp_percent(value.get("used_percent").to_double()),
        resets_at_ms,
    })
}

/// Claude's usage answer (api/oauth/usage) as windows. `Malformed` when it is no JSON object or
/// has no window at all.
pub fn claude_usage(json: &[u8], checked_at_ms: Option<i64>) -> Limits {
    let mut out = Limits {
        provider: Provider::Claude,
        checked_at_ms,
        ..Limits::default()
    };
    let root = match parse(json) {
        Ok(value) if value.is_object() => value,
        _ => {
            out.failure = Failure::Malformed;
            return out;
        }
    };
    // A window may come without its utilization (not started): left out.
    let window = |value: &Value, id: &str, kind: Kind, minutes: i32, model: &str| {
        value.get("utilization").is_double().then(|| Window {
            id: id.to_owned(),
            kind,
            model: model.to_owned(),
            minutes,
            used_percent: clamp_percent(value.get("utilization").to_double()),
            resets_at_ms: iso_time(value.get("resets_at")),
        })
    };
    out.windows.extend(window(
        root.get("five_hour"),
        "five_hour",
        Kind::Session,
        SESSION_MINUTES,
        "",
    ));
    out.windows.extend(window(
        root.get("seven_day"),
        "seven_day",
        Kind::Weekly,
        WEEK_MINUTES,
        "",
    ));
    // A model's own week: the newer list (weekly_scoped with a model), then seven_day_<model>.
    let mut models: Vec<String> = Vec::new();
    for limit in root.get("limits").items() {
        let name = trimmed(limit.get("scope").get("model").get("display_name"));
        if limit.get("kind").to_qstring() != "weekly_scoped"
            || name.is_empty()
            || !limit.get("percent").is_double()
            || models.contains(&to_lower(&name))
        {
            continue;
        }
        models.push(to_lower(&name));
        out.windows.push(Window {
            id: format!("seven_day_{}", model_key(&name)),
            kind: Kind::Model,
            model: left(&name, 80).to_owned(),
            minutes: WEEK_MINUTES,
            used_percent: clamp_percent(limit.get("percent").to_double()),
            resets_at_ms: iso_time(limit.get("resets_at")),
        });
    }
    if let Some(object) = root.as_object() {
        for (key, value) in object.iter() {
            let key = key.as_str();
            let Some(rest) = key.strip_prefix("seven_day_") else {
                continue;
            };
            if key == "seven_day_oauth_apps" {
                continue;
            }
            let name = model_name(rest);
            if name.is_empty() || models.contains(&to_lower(&name)) {
                continue;
            }
            if let Some(w) = window(value, key, Kind::Model, WEEK_MINUTES, left(&name, 80)) {
                models.push(to_lower(&name));
                out.windows.push(w);
            }
        }
    }
    // Extra usage, paid for beyond the plan: how much of its monthly limit is spent.
    let extra = root.get("extra_usage");
    if extra.get("is_enabled").to_bool() {
        let limit = extra.get("monthly_limit").to_double();
        let used = extra.get("used_credits").to_double_or(-1.0);
        let mut percent = -1.0;
        if limit > 0.0 && used >= 0.0 {
            percent = used / limit * 100.0;
        } else if extra.get("utilization").is_double() {
            percent = extra.get("utilization").to_double();
        }
        if percent >= 0.0 && percent.is_finite() {
            out.windows.push(Window {
                id: "extra_usage".to_owned(),
                kind: Kind::Monthly,
                model: String::new(),
                minutes: MONTH_MINUTES,
                used_percent: clamp_percent(percent),
                resets_at_ms: None,
            });
        }
    }
    let has = |key: &str| root.as_object().is_some_and(|o| o.contains_key(key));
    if out.windows.is_empty() && !has("five_hour") && !has("seven_day") {
        out.failure = Failure::Malformed;
    }
    sort_windows(&mut out.windows);
    out
}

/// Codex's usage answer (backend-api/wham/usage) as windows.
pub fn codex_usage(json: &[u8], checked_at_ms: Option<i64>) -> Limits {
    let mut out = Limits {
        provider: Provider::Codex,
        checked_at_ms,
        ..Limits::default()
    };
    let root = match parse(json) {
        Ok(value) if value.is_object() => value,
        _ => {
            out.failure = Failure::Malformed;
            return out;
        }
    };
    out.plan = left(&trimmed(root.get("plan_type")), 40).to_owned();
    // Free and Go plans have a month where the others have five hours.
    let monthly = out.plan == "free" || out.plan == "go";
    let rate = root.get("rate_limit");
    out.windows.extend(codex_window(
        rate.get("primary_window"),
        "primary",
        if monthly {
            MONTH_MINUTES
        } else {
            SESSION_MINUTES
        },
        checked_at_ms,
    ));
    out.windows.extend(codex_window(
        rate.get("secondary_window"),
        "secondary",
        WEEK_MINUTES,
        checked_at_ms,
    ));
    // A model's own limits (GPT-5.3-Codex-Spark …).
    for limit in root.get("additional_rate_limits").items() {
        let name = left(&trimmed(limit.get("limit_name")), 80).to_owned();
        if name.is_empty() {
            continue;
        }
        let r = limit.get("rate_limit");
        for (position, short, fallback) in [
            ("primary_window", "primary", SESSION_MINUTES),
            ("secondary_window", "secondary", WEEK_MINUTES),
        ] {
            let id = format!("model:{name}:{short}");
            if let Some(mut w) = codex_window(r.get(position), &id, fallback, checked_at_ms) {
                w.kind = Kind::Model;
                w.model = name.clone();
                out.windows.push(w);
            }
        }
    }
    let has_rate_limit = root
        .as_object()
        .is_some_and(|o| o.contains_key("rate_limit"));
    if out.windows.is_empty() && !has_rate_limit {
        out.failure = Failure::Malformed;
    }
    sort_windows(&mut out.windows);
    out
}

/// The request that reads `provider`'s limits with `credentials` (GET, 15 s; the answer's body
/// is at most [`MAX_BODY_BYTES`], which [`usage_from_result`] enforces).
pub fn usage_request(provider: Provider, credentials: &Credentials) -> HttpRequest {
    let mut r = HttpRequest::new("GET", "");
    r.timeout_ms = 15_000;
    r.headers.push(Header::new("Accept", "application/json"));
    r.headers.push(Header::new(
        "Authorization",
        format!("Bearer {}", credentials.token),
    ));
    match provider {
        Provider::Claude => {
            r.url = CLAUDE_USAGE_URL.to_owned();
            r.headers
                .push(Header::new("anthropic-beta", "oauth-2025-04-20"));
            r.headers.push(Header::new("User-Agent", CLAUDE_USER_AGENT));
        }
        Provider::Codex => {
            r.url = CODEX_USAGE_URL.to_owned();
            r.headers.push(Header::new("OpenAI-Beta", "codex-1"));
            r.headers.push(Header::new("Originator", "Codex Desktop"));
            if !credentials.account_id.is_empty() {
                r.headers
                    .push(Header::new("Chatgpt-Account-Id", &credentials.account_id));
            }
        }
        Provider::None => {}
    }
    r
}

/// `response` (of [`usage_request`]) as limits: the windows of a 2xx, else the failure
/// (401/403 `SignedOut`, 429 `RateLimited`, no answer (status 0) `Offline`, …).
pub fn usage_from(
    provider: Provider,
    response: &HttpResponse,
    checked_at_ms: Option<i64>,
) -> Limits {
    if (200..300).contains(&response.status) {
        return if provider == Provider::Claude {
            claude_usage(&response.body, checked_at_ms)
        } else {
            codex_usage(&response.body, checked_at_ms)
        };
    }
    let failure = match response.status {
        0 => Failure::Offline,
        401 | 403 => Failure::SignedOut,
        429 => Failure::RateLimited,
        _ => Failure::ServerError,
    };
    Limits {
        provider,
        checked_at_ms,
        failure,
        status: i32::from(response.status),
        ..Limits::default()
    }
}

/// What the host's HTTP gave as limits: [`usage_from`] of a response, `Offline` for no answer
/// (no network, a timeout) and for a body above [`MAX_BODY_BYTES`] (the C++'s transport refuses
/// it: no status, no body).
pub fn usage_from_result(
    provider: Provider,
    result: &HttpResult,
    checked_at_ms: Option<i64>,
) -> Limits {
    match result {
        Ok(response) if response.body.len() <= MAX_BODY_BYTES => {
            usage_from(provider, response, checked_at_ms)
        }
        _ => usage_from(provider, &HttpResponse::default(), checked_at_ms),
    }
}
