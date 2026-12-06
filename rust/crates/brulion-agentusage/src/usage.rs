//! `usage.h`, `usage.cpp`: what AI agents of this computer used — tokens, requests and what they
//! would cost on the API — as their own session logs tell it (docs/UI.md "AI agents (ACP)", "Its
//! usage"; T3 Code and ccusage read the same files). Pure: a log line in, an event out; events in,
//! totals out; the price table ([`crate::prices`]). Reading the folders and the incremental
//! cache: [`crate::history`]; off the GUI thread: [`crate::reader`].
//!
//! * Claude Code `${CLAUDE_CONFIG_DIR:-~/.claude}/projects/<folder>/*.jsonl` (and the subagents'
//!   files below them): an assistant line carries timestamp, cwd, requestId, message.id,
//!   message.model and message.usage (input_tokens, output_tokens, cache_creation_input_tokens
//!   split by cache_creation.ephemeral_5m/1h_input_tokens, cache_read_input_tokens,
//!   output_tokens_details.thinking_tokens, speed), sometimes costUSD. One message is often
//!   logged several times while it streams (and again when a session is resumed into another
//!   file): it counts once, by message.id + requestId, as ccusage counts it.
//! * Codex `${CODEX_HOME:-~/.codex}/sessions/YYYY/MM/DD/rollout-*.jsonl` and archived_sessions
//!   (also compressed by Codex, rollout-*.jsonl.zst): session_meta (cwd), turn_context (model),
//!   event_msg token_count with info.total_token_usage (cumulative for the session) and
//!   info.last_token_usage (the turn's) — input_tokens (cached_input_tokens included),
//!   output_tokens (reasoning_output_tokens included); thread_settings_applied's service_tier
//!   (priority: fast). Since Codex 0.154 a token_usage_record line per API response
//!   (payload.usage, payload.response_id): a rollout that has them counts each response once by
//!   its id (a fork's copies too) and its token_count events not — they leave out the responses
//!   of a turn's own agents. Before: a token_count whose cumulative totals did not move is a
//!   repeat and counts nothing; otherwise the turn's usage counts (the difference of the totals
//!   when the event has no last_token_usage). A fork's copied history repeats its parent's
//!   cumulative totals: those count once.
//!
//! The cost is an estimate of what the same tokens would cost on the provider's API (the price
//! table, dated) — a subscription pays nothing more for them. A costUSD in the log wins over the
//! table. A model the table does not know: its tokens count, its cost is "not known".

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::ops::AddAssign;

use brulion_agentlimits::{Provider, iso_text_ms};
use brulion_qt::{clean_path, eq_ignoring_case, left, starts_with_ignoring_case};
use brulion_qtjson::{Value, parse};
use brulion_util::strings::{utf16_cmp, utf16_len};
use brulion_util::unicode::{is_letter, to_lower};
use jiff::civil::Date;

use crate::prices::{cost_of, price_of, prompt_tokens};

/// Fast mode (Claude's speed "fast", Codex's priority tier).
pub const FAST: u8 = 1;
/// A long prompt (above the model's threshold: Sonnet 4.5's 200 K, the GPT-5.4+ 272 K).
pub const LONG_CONTEXT: u8 = 2;
/// A cost the log gave itself (costUSD).
pub const LOGGED_COST: u8 = 4;

/// Tokens of some requests, by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tokens {
    /// Input not read from a cache (Codex: input_tokens − cached_input_tokens).
    pub input: i64,
    /// Output, reasoning included.
    pub output: i64,
    /// Written to the prompt cache for five minutes (Claude).
    pub cache_write_5m: i64,
    /// Written to it for an hour (Claude).
    pub cache_write_1h: i64,
    /// Read from the cache (Claude's cache reads, Codex's cached input).
    pub cache_read: i64,
    /// Of `output`: thinking / reasoning (shown apart, priced as output).
    pub reasoning: i64,
    pub requests: i64,
}

impl Tokens {
    pub fn cache_write(&self) -> i64 {
        self.cache_write_5m + self.cache_write_1h
    }

    /// Every token (reasoning is part of output).
    pub fn total(&self) -> i64 {
        self.input + self.output + self.cache_write_5m + self.cache_write_1h + self.cache_read
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0 && self.requests == 0
    }
}

impl AddAssign for Tokens {
    fn add_assign(&mut self, other: Tokens) {
        self.input += other.input;
        self.output += other.output;
        self.cache_write_5m += other.cache_write_5m;
        self.cache_write_1h += other.cache_write_1h;
        self.cache_read += other.cache_read;
        self.reasoning += other.reasoning;
        self.requests += other.requests;
    }
}

/// One request's use, as a log tells it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Event {
    /// Counted once by it ("" never deduplicated).
    pub key: String,
    /// When (ms since the epoch).
    pub msecs: i64,
    /// As the log names it ("claude-opus-5-5", "gpt-5.3-codex"; "" not known).
    pub model: String,
    /// The folder the agent ran in (the session's cwd, cleaned; "" not known).
    pub project: String,
    /// `FAST`, `LONG_CONTEXT`, `LOGGED_COST`.
    pub flags: u8,
    /// `requests` = 1.
    pub tokens: Tokens,
    /// USD, with `LOGGED_COST`.
    pub logged_cost: f64,
}

/// What a line gave: the event (if any) and whether the line was malformed (no JSON object).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parsed {
    pub event: Option<Event>,
    pub malformed: bool,
}

/// A token count of a log: a non-negative whole number (anything else: 0).
fn count(value: &Value) -> i64 {
    let d = value.to_double();
    if !d.is_finite() || d <= 0.0 {
        0
    } else if d >= 9e15 {
        9_000_000_000_000_000
    } else {
        d as i64
    }
}

/// An ISO time as the agents write it ("2026-11-24T10:00:00.123Z", microseconds too), in ms since
/// the epoch (`None`: none). A time without its zone is read as UTC (the C++ takes the
/// computer's).
fn iso_msecs(value: &Value) -> Option<i64> {
    let text = value.to_qstring();
    let text = text.trim();
    if text.is_empty() || utf16_len(text) > 64 {
        return None;
    }
    iso_text_ms(text).filter(|&ms| ms >= 0)
}

/// A drive's path ("C:\…", "c:/…") or a Windows share ("\\server\…").
fn windows_path(path: &str) -> bool {
    let mut chars = path.chars();
    let (a, b, c) = (chars.next(), chars.next(), chars.next());
    let drive = matches!((a, b, c), (Some(a), Some(':'), Some('\\' | '/'))
        if a.len_utf16() == 1 && is_letter(a));
    drive || path.starts_with("\\\\")
}

/// A folder as the logs name it, cleaned ("\" as "/" on a Windows path; no trailing "/").
fn clean_folder(path: &str) -> String {
    let p = path.trim();
    if p.is_empty() || utf16_len(p) > 4096 {
        return String::new();
    }
    if windows_path(p) {
        return clean_path(&p.replace('\\', "/"));
    }
    clean_path(p)
}

/// The line as a JSON object (`None` and `malformed` for anything else; an empty object is `None`
/// without being malformed).
fn object_of(line: &[u8], malformed: &mut bool) -> Option<Value> {
    match parse(line) {
        Ok(value) if value.is_object() => Some(value),
        _ => {
            *malformed = true;
            None
        }
    }
}

fn is_empty_object(value: &Value) -> bool {
    value.as_object().is_none_or(|o| o.is_empty())
}

fn tier_flags(model: &str, prompt: i64) -> u8 {
    match price_of(model) {
        Some(price) if price.long_above > 0 && prompt > price.long_above => LONG_CONTEXT,
        _ => 0,
    }
}

/// A Codex usage object (`{input_tokens, cached_input_tokens, output_tokens,
/// reasoning_output_tokens, total_tokens}`) as raw counts: input with the cached part in it,
/// cache_read the cached part. The `total_tokens` too.
fn codex_usage(value: &Value) -> Option<(Tokens, i64)> {
    if !value.is_object() {
        return None;
    }
    if !value.get("input_tokens").is_double()
        && !value.get("output_tokens").is_double()
        && !value.get("total_tokens").is_double()
    {
        return None;
    }
    let mut tokens = Tokens {
        input: count(value.get("input_tokens")),
        ..Tokens::default()
    };
    tokens.cache_read = count(value.get("cached_input_tokens")).min(tokens.input);
    tokens.output = count(value.get("output_tokens"));
    tokens.reasoning = count(value.get("reasoning_output_tokens")).min(tokens.output);
    let total = if value.get("total_tokens").is_double() {
        count(value.get("total_tokens"))
    } else {
        tokens.input + tokens.output
    };
    Some((tokens, total))
}

fn minus(a: i64, b: i64) -> i64 {
    if a > b { a - b } else { 0 }
}

/// A Codex model name from an object's model / model_name ("" none).
fn codex_model(o: &Value) -> String {
    for key in ["model", "model_name"] {
        let m = o.get(key).to_qstring();
        let m = m.trim();
        if !m.is_empty() {
            return left(m, 200).to_owned();
        }
    }
    String::new()
}

/// The event of a Codex turn's (or response's) `turn` usage at the line's time (`None`: no time,
/// no tokens).
fn codex_turn(line: &Value, state: &CodexState, turn: &Tokens, key: &str) -> Option<Event> {
    let msecs = iso_msecs(line.get("timestamp"))?;
    if turn.input == 0 && turn.output == 0 {
        return None;
    }
    let mut e = Event {
        key: key.to_owned(),
        msecs,
        model: state.model.clone(),
        project: state.project.clone(),
        ..Event::default()
    };
    e.tokens.cache_read = turn.cache_read;
    e.tokens.input = minus(turn.input, turn.cache_read);
    e.tokens.output = turn.output;
    e.tokens.reasoning = turn.reasoning;
    e.tokens.requests = 1;
    if state.fast {
        e.flags |= FAST;
    }
    e.flags |= tier_flags(&e.model, turn.input);
    Some(e)
}

/// The bytes a line must have to be parsed at all (the rest is skipped unread: huge tool
/// results).
pub fn may_carry_usage(provider: Provider, line: &[u8]) -> bool {
    let has = |needle: &[u8]| line.windows(needle.len()).any(|w| w == needle);
    match provider {
        Provider::Claude => has(b"\"usage\""),
        Provider::Codex => {
            has(b"token_count")
                || has(b"token_usage_record")
                || has(b"turn_context")
                || has(b"session_meta")
                || has(b"thread_settings_applied")
        }
        Provider::None => false,
    }
}

/// A Claude Code log line as an event (`None`: no usage in it — a user line, a tool result, a
/// malformed one: `malformed` set). Prefers the line's cwd; else `fallback_project`.
pub fn claude_event(line: &[u8], fallback_project: &str) -> Parsed {
    let mut out = Parsed::default();
    let Some(o) = object_of(line, &mut out.malformed) else {
        return out;
    };
    if is_empty_object(&o) || o.get("type").to_qstring() != "assistant" {
        return out;
    }
    let message = o.get("message");
    let usage = message.get("usage");
    if !usage.is_object() {
        return out;
    }
    if !usage.get("input_tokens").is_double() && !usage.get("output_tokens").is_double() {
        return out;
    }
    let Some(msecs) = iso_msecs(o.get("timestamp")) else {
        return out;
    };
    let mut e = Event {
        msecs,
        model: left(message.get("model").to_qstring().trim(), 200).to_owned(),
        ..Event::default()
    };
    e.tokens.input = count(usage.get("input_tokens"));
    e.tokens.output = count(usage.get("output_tokens"));
    e.tokens.cache_read = count(usage.get("cache_read_input_tokens"));
    let written = count(usage.get("cache_creation_input_tokens"));
    let creation = usage.get("cache_creation");
    let hour = count(creation.get("ephemeral_1h_input_tokens"));
    let minutes = count(creation.get("ephemeral_5m_input_tokens"));
    // (Without the split, or a split smaller than the whole: the rest is a five minutes' write.)
    e.tokens.cache_write_1h = hour;
    e.tokens.cache_write_5m = minutes.max(minus(written, hour));
    e.tokens.reasoning =
        count(usage.get("output_tokens_details").get("thinking_tokens")).min(e.tokens.output);
    e.tokens.requests = 1;
    let id = message.get("id").to_qstring();
    let request = o.get("requestId").to_qstring();
    if !id.is_empty() && !request.is_empty() {
        e.key = format!("{}:{}", left(&id, 200), left(&request, 200));
    }
    e.project = clean_folder(&o.get("cwd").to_qstring());
    if e.project.is_empty() {
        e.project = fallback_project.to_owned();
    }
    if usage.get("speed").to_qstring() == "fast" {
        e.flags |= FAST;
    }
    e.flags |= tier_flags(&e.model, prompt_tokens(&e.tokens));
    let cost = o.get("costUSD");
    if cost.is_double() {
        let c = cost.to_double();
        if c.is_finite() && (0.0..1e6).contains(&c) {
            e.flags |= LOGGED_COST;
            e.logged_cost = c;
        }
    }
    out.event = Some(e);
    out
}

/// What a Codex rollout carries from line to line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodexState {
    pub has_totals: bool,
    /// The last cumulative total_token_usage (input as input_tokens: cached included).
    pub totals: Tokens,
    /// Its total_tokens.
    pub total_tokens: i64,
    /// The last turn_context's model.
    pub model: String,
    /// session_meta's cwd.
    pub project: String,
    /// The last service tier is priority.
    pub fast: bool,
    /// It has token_usage_record lines: they count, its token_count events not.
    pub records: bool,
}

/// A Codex rollout line: updates `state` and gives the event of a token_count that counts
/// (`None`: anything else, a repeated count, a malformed line: `malformed` set).
pub fn codex_event(line: &[u8], state: &mut CodexState) -> Parsed {
    let mut out = Parsed::default();
    let Some(o) = object_of(line, &mut out.malformed) else {
        return out;
    };
    if is_empty_object(&o) {
        return out;
    }
    let kind_of_line = o.get("type").to_qstring();
    let payload = o.get("payload");
    if kind_of_line == "session_meta" {
        let cwd = clean_folder(&payload.get("cwd").to_qstring());
        if !cwd.is_empty() {
            state.project = cwd;
        }
        return out;
    }
    if kind_of_line == "turn_context" {
        let model = codex_model(payload);
        if !model.is_empty() {
            state.model = model;
        }
        let cwd = clean_folder(&payload.get("cwd").to_qstring());
        if !cwd.is_empty() && state.project.is_empty() {
            state.project = cwd;
        }
        return out;
    }
    // One API response's use (Codex 0.154 on): counted once by its response id — a fork's
    // copied records too —, and the rollout's token_count events no longer (each repeats the
    // records' sum, without the responses of a turn's agents).
    if kind_of_line == "token_usage_record" {
        state.records = true;
        let model = codex_model(payload);
        if !model.is_empty() {
            state.model = model;
        }
        let Some((use_, _)) = codex_usage(payload.get("usage")) else {
            return out;
        };
        let response = left(&payload.get("response_id").to_qstring(), 200).to_owned();
        let key = if response.is_empty() {
            String::new()
        } else {
            format!("codex:response:{response}")
        };
        out.event = codex_turn(&o, state, &use_, &key);
        return out;
    }
    if kind_of_line != "event_msg" {
        return out;
    }
    let kind = payload.get("type").to_qstring();
    if kind == "thread_settings_applied" {
        let settings = payload.get("thread_settings");
        if settings
            .as_object()
            .is_some_and(|s| s.contains_key("service_tier"))
        {
            let tier = to_lower(&settings.get("service_tier").to_qstring());
            state.fast = tier == "priority" || tier == "fast" || tier == "ultrafast";
        }
        return out;
    }
    if kind != "token_count" {
        return out;
    }
    let info = payload.get("info");
    if is_empty_object(info) {
        return out;
    }
    let model = codex_model(info);
    if !model.is_empty() {
        state.model = model;
    }
    let totals_read = codex_usage(info.get("total_token_usage"));
    // A repeat (Codex sends the count again with the rate limits): the totals did not move.
    if let Some((totals, total_tokens)) = &totals_read
        && state.has_totals
        && *totals == state.totals
        && *total_tokens == state.total_tokens
    {
        return out;
    }
    let turn = match codex_usage(info.get("last_token_usage")) {
        Some((turn, _)) => turn,
        None => {
            let Some((totals, _)) = &totals_read else {
                return out;
            };
            let before = if state.has_totals {
                state.totals
            } else {
                Tokens::default()
            };
            let mut turn = Tokens {
                input: minus(totals.input, before.input),
                ..Tokens::default()
            };
            turn.cache_read = minus(totals.cache_read, before.cache_read).min(turn.input);
            turn.output = minus(totals.output, before.output);
            turn.reasoning = minus(totals.reasoning, before.reasoning).min(turn.output);
            turn
        }
    };
    let mut key = String::new();
    if let Some((totals, total_tokens)) = totals_read {
        state.has_totals = true;
        state.totals = totals;
        state.total_tokens = total_tokens;
        // A fork repeats its parent's counts with their cumulative totals: one key for both.
        key = format!(
            "codex:{}:{}:{}:{}:{}",
            totals.input, totals.cache_read, totals.output, totals.reasoning, total_tokens
        );
    }
    // (A rollout with token_usage_record lines counts those: every record comes before its
    // count.)
    if state.records {
        return out;
    }
    out.event = codex_turn(&o, state, &turn, &key);
    out
}

/// Claude Code's folder name for a project ("/home/ola/Notatki" → "-home-ola-Notatki": every
/// character that is no ASCII letter or digit becomes "-", one for each UTF-16 unit).
pub fn claude_project_folder(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                out.push('-');
            }
        }
    }
    out
}

/// `project` is `folder` or inside it (paths compared cleaned, "\" as "/", a drive's letters in
/// any case).
pub fn in_folder(project: &str, folder: &str) -> bool {
    let p = clean_folder(project);
    let f = clean_folder(folder);
    if p.is_empty() || f.is_empty() {
        return false;
    }
    let insensitive = windows_path(&f);
    let same = |a: &str, b: &str| {
        if insensitive {
            eq_ignoring_case(a, b)
        } else {
            a == b
        }
    };
    if same(&p, &f) {
        return true;
    }
    let prefix = if f.ends_with('/') { f } else { format!("{f}/") };
    if insensitive {
        starts_with_ignoring_case(&p, &prefix)
    } else {
        p.starts_with(&prefix)
    }
}

/// Tokens and cost of some use.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Totals {
    pub tokens: Tokens,
    /// USD, of the priced part.
    pub cost: f64,
    /// Requests of models without a price.
    pub unpriced_requests: i64,
    /// Their tokens.
    pub unpriced_tokens: i64,
}

impl Totals {
    pub fn cost_known(&self) -> bool {
        self.unpriced_requests == 0
    }

    pub fn add(&mut self, tokens: &Tokens, flags: u8, logged_cost: f64, model: &str) {
        self.tokens += *tokens;
        if flags & LOGGED_COST != 0 {
            self.cost += logged_cost;
            return;
        }
        if let Some(price) = price_of(model) {
            self.cost += cost_of(tokens, &price, flags);
            return;
        }
        self.unpriced_requests += tokens.requests;
        self.unpriced_tokens += tokens.total();
    }
}

impl AddAssign for Totals {
    fn add_assign(&mut self, other: Totals) {
        self.tokens += other.tokens;
        self.cost += other.cost;
        self.unpriced_requests += other.unpriced_requests;
        self.unpriced_tokens += other.unpriced_tokens;
    }
}

/// One day's use of one model in one project (the history the cache keeps, by local date).
#[derive(Debug, Clone, PartialEq)]
pub struct DayUse {
    pub date: Date,
    pub model: String,
    pub project: String,
    pub flags: u8,
    pub tokens: Tokens,
    pub logged_cost: f64,
}

/// What the logs of one agent's folders hold: every day's use (in the time zone it was read in).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct History {
    pub provider: Provider,
    /// Oldest first.
    pub days: Vec<DayUse>,
    /// When (UTC ms; `None`: never read).
    pub read_at_ms: Option<i64>,
    /// A log folder exists.
    pub found: bool,
    /// Log files read (or known from the cache).
    pub files: i32,
    /// Malformed or too long lines left out.
    pub skipped_lines: i64,
    /// Why it could not be read ("" none).
    pub error: String,
}

/// A period and a filter of a report.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// First day (local), inclusive.
    pub from: Date,
    /// Last day, inclusive.
    pub to: Date,
    /// Only this project folder (and below); "" all.
    pub folder: String,
}

impl Default for Query {
    fn default() -> Self {
        Self {
            from: Date::constant(1970, 1, 1),
            to: Date::constant(1970, 1, 1),
            folder: String::new(),
        }
    }
}

/// `days` days up to `today` (7 → today and the six before).
pub fn last_days(today: Date, days: i32, folder: &str) -> Query {
    let back = i64::from(days.max(1) - 1);
    let from = jiff::Span::new()
        .try_days(back)
        .ok()
        .and_then(|span| today.checked_sub(span).ok())
        .unwrap_or(Date::MIN);
    Query {
        from,
        to: today,
        folder: folder.to_owned(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayTotals {
    pub date: Date,
    pub totals: Totals,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct NamedTotals {
    /// A model, a project folder.
    pub name: String,
    pub totals: Totals,
}

/// The use of a period.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub query: Query,
    pub total: Totals,
    /// Every day of the period, oldest first (empty ones too).
    pub days: Vec<DayTotals>,
    /// The most expensive first (then the most tokens).
    pub models: Vec<NamedTotals>,
    /// The most tokens first.
    pub projects: Vec<NamedTotals>,
}

fn by_cost(a: &NamedTotals, b: &NamedTotals) -> Ordering {
    if a.totals.cost != b.totals.cost {
        return b
            .totals
            .cost
            .partial_cmp(&a.totals.cost)
            .unwrap_or(Ordering::Equal);
    }
    by_tokens(a, b)
}

fn by_tokens(a: &NamedTotals, b: &NamedTotals) -> Ordering {
    b.totals
        .tokens
        .total()
        .cmp(&a.totals.tokens.total())
        .then_with(|| utf16_cmp(&a.name, &b.name))
}

/// The use of `query`'s period in `history`.
pub fn report(history: &History, query: &Query) -> Report {
    let mut out = Report {
        query: query.clone(),
        ..Report::default()
    };
    if query.from > query.to {
        return out;
    }
    let mut by_day: BTreeMap<Date, Totals> = BTreeMap::new();
    let mut by_model: HashMap<String, Totals> = HashMap::new();
    let mut by_project: HashMap<String, Totals> = HashMap::new();
    for d in &history.days {
        if d.date < query.from || d.date > query.to {
            continue;
        }
        if !query.folder.is_empty() && !in_folder(&d.project, &query.folder) {
            continue;
        }
        let mut t = Totals::default();
        t.add(&d.tokens, d.flags, d.logged_cost, &d.model);
        out.total += t;
        *by_day.entry(d.date).or_default() += t;
        *by_model.entry(d.model.clone()).or_default() += t;
        *by_project.entry(d.project.clone()).or_default() += t;
    }
    let mut day = query.from;
    loop {
        out.days.push(DayTotals {
            date: day,
            totals: by_day.get(&day).copied().unwrap_or_default(),
        });
        match day.tomorrow() {
            Ok(next) if next <= query.to => day = next,
            _ => break,
        }
    }
    out.models = by_model
        .into_iter()
        .map(|(name, totals)| NamedTotals { name, totals })
        .collect();
    out.projects = by_project
        .into_iter()
        .map(|(name, totals)| NamedTotals { name, totals })
        .collect();
    out.models.sort_by(by_cost);
    out.projects.sort_by(by_tokens);
    out
}
