//! `agentusage.{h,cpp}`: session-log token and cost usage controller (`AgentUsage`).
//!
//! Wraps [`brulion_agentusage::UsageReader`], formatting short summaries and multi-day details
//! (bars, model breakdowns, unpriced notices) for the UI.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_agentlimits::{Provider, provider_of};
use brulion_agentusage::{
    History, PRICES_AS_OF, ReadJob, ReadOutcome, Source, Totals, UsageReader, last_days, report,
    source_of as usage_source_of,
};
use brulion_host::Clock;
use brulion_qt::date_from_iso;
use brulion_tr::tr;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::types::{
    ACP_PREFIX, AgentConfig, AgentsSource, counted, format_day_full_month_year, format_day_month,
    format_hm, format_weekday_day_month, is_agent_partner, short_weekday, split_command,
    to_native_separators, utc_ms_to_civil,
};

/// One day bar in [`UsageDetails::bars`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UsageBar {
    pub day: String,
    pub label: String,
    pub mark: String,
    pub tip: String,
    pub tokens: f64,
    pub cost: f64,
    pub today: bool,
}

/// One model row in [`UsageDetails::models`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UsageModelRow {
    pub name: String,
    pub cost: String,
    pub kinds: String,
    pub requests: String,
}

/// Short summary state (`AgentUsage::describe` / `AgentUsage::state`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UsageState {
    pub applies: bool,
    pub busy: bool,
    pub provider: String,
    pub read: bool,
    pub checked: String,
    pub failure: String,
    pub summary: String,
    pub today: String,
}

/// Full usage details (`AgentUsage::describeDetails` / `AgentUsage::details`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UsageDetails {
    pub summary: UsageState,
    pub folder: String,
    pub total: String,
    pub bars: Vec<UsageBar>,
    pub max_tokens: f64,
    pub max_cost: f64,
    pub models: Vec<UsageModelRow>,
    pub empty: bool,
    pub empty_text: String,
    pub note: String,
    pub unpriced: String,
    pub where_: String,
}

fn provider_label(provider: Provider) -> String {
    match provider {
        Provider::Claude => "Claude Code".to_owned(),
        Provider::Codex => "Codex".to_owned(),
        Provider::None => String::new(),
    }
}

/// `value` with `decimals`, dropping a trailing `.0` (`"1.0"` -> `"1"`).
fn format_number(value: f64, decimals: usize) -> String {
    let mut text = format!("{value:.decimals$}");
    if decimals > 0 {
        let zero = format!(".{}", "0".repeat(decimals));
        if text.ends_with(&zero) {
            text.truncate(text.len() - zero.len());
        }
    }
    text
}

/// The money of a cost (no sign): `"4.10"`, `"61"`.
fn money(usd: f64) -> String {
    if usd < 10.0 {
        format!("{usd:.2}")
    } else {
        format!("{usd:.0}")
    }
}

/// What a period used, in a few words: `"1.2 M tokens · ≈ 4.10 USD"`.
fn used_text(t: &Totals) -> String {
    tr!(
        "brulion::shell::AgentUsage",
        "%1 · %2",
        disambiguation = "tokens · their cost",
        tokens_words(t.tokens.total()),
        cost_text(t)
    )
}

/// The cost of a period, or its tokens when no part of it has a price.
fn cost_or_tokens(t: &Totals) -> String {
    if t.cost <= 0.0 && t.unpriced_requests > 0 {
        tokens_words(t.tokens.total())
    } else {
        cost_text(t)
    }
}

fn none_history(provider: Provider) -> History {
    History {
        provider,
        ..History::default()
    }
}

/// Resolves an agent configuration to its usage log source (`AgentUsage::sourceOf`).
pub fn source_of(
    agent: &AgentConfig,
    program_name: &str,
    environment: &HashMap<String, String>,
    home: &str,
) -> Source {
    if agent.is_remote() || agent.command.trim().is_empty() {
        return Source::default();
    }
    let mut words = split_command(&agent.command);
    words.extend(agent.args.iter().cloned());
    let provider = provider_of(&words, program_name);
    if provider == Provider::None {
        return Source::default();
    }
    usage_source_of(provider, &words, environment, home)
}

/// Abbreviated token count (`"999"`, `"1.2 K"`, `"12 K"`, `"1.2 M"`, `"100 M"`, `"1 B"`).
pub fn tokens_text(tokens: i64) -> String {
    if tokens < 1000 {
        return tokens.max(0).to_string();
    }
    let mut value = tokens as f64 / 1000.0;
    for unit in 0..3 {
        let decimals = if value < if unit == 0 { 10.0 } else { 100.0 } {
            1
        } else {
            0
        };
        let scale = if decimals > 0 { 10.0 } else { 1.0 };
        let shown = (value * scale).round() / scale;
        if shown < 1000.0 || unit == 2 {
            let n = format_number(shown, decimals);
            return match unit {
                0 => tr!(
                    "brulion::shell::AgentUsage",
                    "%1 K",
                    disambiguation = "thousands of tokens",
                    n
                ),
                1 => tr!(
                    "brulion::shell::AgentUsage",
                    "%1 M",
                    disambiguation = "millions of tokens",
                    n
                ),
                _ => tr!(
                    "brulion::shell::AgentUsage",
                    "%1 B",
                    disambiguation = "billions of tokens",
                    n
                ),
            };
        }
        value /= 1000.0;
    }
    String::new()
}

/// Token count in words (`"0 tokens"`, `"1.2 M tokens"`).
pub fn tokens_words(tokens: i64) -> String {
    if tokens < 1000 {
        return counted(
            tr!("brulion::shell::AgentUsage", "%n tokens"),
            tokens.max(0),
        );
    }
    tr!(
        "brulion::shell::AgentUsage",
        "%1 tokens",
        disambiguation = "an abbreviated number: 1.2 M tokens",
        tokens_text(tokens)
    )
}

/// Estimated API cost text (`"0 USD"`, `"< 0.01 USD"`, `"≈ 4.10 USD"`, `"≥ 4.10 USD"`, `"cost not known"`).
pub fn cost_text(totals: &Totals) -> String {
    if totals.cost <= 0.0 && totals.unpriced_requests > 0 {
        return tr!("brulion::shell::AgentUsage", "cost not known");
    }
    if totals.cost <= 0.0 {
        return tr!(
            "brulion::shell::AgentUsage",
            "%1 USD",
            disambiguation = "no cost",
            0
        );
    }
    if totals.cost < 0.005 {
        return tr!(
            "brulion::shell::AgentUsage",
            "< %1 USD",
            disambiguation = "a cost under a cent",
            "0.01"
        );
    }
    if totals.unpriced_requests > 0 {
        tr!(
            "brulion::shell::AgentUsage",
            "≥ %1 USD",
            disambiguation = "a cost of which a part is not known",
            money(totals.cost)
        )
    } else {
        tr!(
            "brulion::shell::AgentUsage",
            "≈ %1 USD",
            disambiguation = "an estimated cost",
            money(totals.cost)
        )
    }
}

/// Formats a summary of `history` as of `today` (`AgentUsage::describe`).
pub fn describe(history: &History, today: Date, zone: &TimeZone) -> UsageState {
    let mut out = UsageState {
        provider: provider_label(history.provider),
        read: history.read_at_ms.is_some(),
        ..UsageState::default()
    };
    let Some(read_ms) = history.read_at_ms else {
        return out;
    };
    if let Some(local) = utc_ms_to_civil(read_ms, zone) {
        out.checked = tr!("brulion::shell::AgentUsage", "Read at %1", format_hm(local));
    }
    if !history.found {
        out.failure = tr!(
            "brulion::shell::AgentUsage",
            "No session logs of %1 on this computer yet: they appear once it has worked here.",
            provider_label(history.provider)
        );
        out.summary = tr!("brulion::shell::AgentUsage", "No usage yet");
        return out;
    }
    let day = report(history, &last_days(today, 1, "")).total;
    let month = report(history, &last_days(today, 30, "")).total;
    out.summary = if day.tokens.requests == 0 {
        tr!(
            "brulion::shell::AgentUsage",
            "Today nothing · 30 days %1",
            cost_or_tokens(&month)
        )
    } else {
        tr!(
            "brulion::shell::AgentUsage",
            "Today %1 · %2 · 30 days %3",
            disambiguation = "usage: today's tokens · their cost · 30 days' cost",
            tokens_words(day.tokens.total()),
            cost_text(&day),
            cost_or_tokens(&month)
        )
    };
    out.today = if day.tokens.requests == 0 {
        tr!("brulion::shell::AgentUsage", "Used today: nothing")
    } else {
        tr!(
            "brulion::shell::AgentUsage",
            "Used today: %1 at API prices",
            used_text(&day)
        )
    };
    out
}

/// Formats full details for `days` ending on `today`, optionally filtered to `folder`
/// (`AgentUsage::describeDetails`).
pub fn describe_details(
    history: &History,
    today: Date,
    days: i32,
    folder: &str,
    zone: &TimeZone,
) -> UsageDetails {
    let summary = describe(history, today, zone);
    let days = days.clamp(1, 366);
    let r = report(history, &last_days(today, days, folder));
    let req_clamped = r.total.tokens.requests.min(i64::from(i32::MAX));
    let total = counted(
        tr!(
            "brulion::shell::AgentUsage",
            "%1 · %2 · %n requests",
            tokens_words(r.total.tokens.total()),
            cost_text(&r.total)
        ),
        req_clamped,
    );

    let step = if days <= 7 {
        1
    } else if days <= 31 {
        7
    } else {
        14
    };
    let mut bars = Vec::with_capacity(r.days.len());
    let mut max_tokens: f64 = 0.0;
    let mut max_cost: f64 = 0.0;
    for (i, d) in r.days.iter().enumerate() {
        let tokens = d.totals.tokens.total() as f64;
        max_tokens = max_tokens.max(tokens);
        max_cost = max_cost.max(d.totals.cost);
        let date = format_weekday_day_month(d.date);
        let marked = (r.days.len() - 1 - i).is_multiple_of(step);
        let mark = if marked {
            if days <= 7 {
                short_weekday(d.date.weekday()).to_owned()
            } else {
                format_day_month(d.date)
            }
        } else {
            String::new()
        };
        let tip = if d.totals.tokens.requests == 0 {
            tr!(
                "brulion::shell::AgentUsage",
                "%1: nothing",
                disambiguation = "a day: no use",
                date
            )
        } else {
            tr!(
                "brulion::shell::AgentUsage",
                "%1: %2",
                disambiguation = "a day: its use",
                date,
                used_text(&d.totals)
            )
        };
        bars.push(UsageBar {
            day: format!(
                "{:04}-{:02}-{:02}",
                d.date.year(),
                d.date.month(),
                d.date.day()
            ),
            label: date,
            mark,
            tip,
            tokens,
            cost: d.totals.cost,
            today: d.date == today,
        });
    }

    let mut models = Vec::with_capacity(r.models.len());
    for m in &r.models {
        let t = &m.totals.tokens;
        let mut kinds = vec![
            tr!(
                "brulion::shell::AgentUsage",
                "input %1",
                tokens_text(t.input)
            ),
            tr!(
                "brulion::shell::AgentUsage",
                "output %1",
                tokens_text(t.output)
            ),
        ];
        if t.cache_write() > 0 {
            kinds.push(tr!(
                "brulion::shell::AgentUsage",
                "cache write %1",
                tokens_text(t.cache_write())
            ));
        }
        if t.cache_read > 0 {
            kinds.push(tr!(
                "brulion::shell::AgentUsage",
                "cache read %1",
                tokens_text(t.cache_read)
            ));
        }
        if t.reasoning > 0 {
            kinds.push(tr!(
                "brulion::shell::AgentUsage",
                "reasoning %1",
                disambiguation = "of the output",
                tokens_text(t.reasoning)
            ));
        }
        models.push(UsageModelRow {
            name: if m.name.is_empty() {
                tr!("brulion::shell::AgentUsage", "A model not named")
            } else {
                m.name.clone()
            },
            cost: cost_text(&m.totals),
            kinds: kinds.join(" · "),
            requests: counted(
                tr!("brulion::shell::AgentUsage", "%n requests"),
                t.requests.min(i64::from(i32::MAX)),
            ),
        });
    }

    let empty = r.total.tokens.requests == 0;
    let empty_text = if folder.is_empty() {
        tr!("brulion::shell::AgentUsage", "Nothing used in these days.")
    } else {
        tr!(
            "brulion::shell::AgentUsage",
            "Nothing used in this notebook in these days."
        )
    };
    let prices_date = date_from_iso(PRICES_AS_OF)
        .and_then(|(y, m, d)| Date::new(y as i16, m as i8, d as i8).ok())
        .map(format_day_full_month_year)
        .unwrap_or_else(|| PRICES_AS_OF.to_owned());
    let note = tr!(
        "brulion::shell::AgentUsage",
        "The cost is what the same tokens would cost on the API (its prices of %1): a subscription pays nothing more for them.",
        prices_date
    );
    let unpriced = if r.total.unpriced_requests > 0 {
        tr!(
            "brulion::shell::AgentUsage",
            "Models without a known price: their %1 are not in the cost.",
            tokens_words(r.total.unpriced_tokens)
        )
    } else {
        String::new()
    };

    UsageDetails {
        summary,
        folder: to_native_separators(folder),
        total,
        bars,
        max_tokens,
        max_cost,
        models,
        empty,
        empty_text,
        note,
        unpriced,
        where_: String::new(),
    }
}

/// Controller for session-log usage of local ACP agents (`brulion::shell::AgentUsage`).
///
/// The host executes the [`ReadJob`] returned by [`Self::show`] / [`Self::refresh`] on a worker
/// thread and delivers the [`ReadOutcome`] back to [`Self::finish_read`].
pub struct AgentUsage {
    agents: Rc<dyn AgentsSource>,
    clock: Arc<dyn Clock>,
    zone: TimeZone,
    cache_dir: String,
    workspace_root: String,
    environment: HashMap<String, String>,
    home: String,
    reader: UsageReader,
    serial: u64,
    dirty: bool,
}

impl std::fmt::Debug for AgentUsage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentUsage")
            .field("cache_dir", &self.cache_dir)
            .field("workspace_root", &self.workspace_root)
            .field("serial", &self.serial)
            .finish_non_exhaustive()
    }
}

impl AgentUsage {
    pub fn new(
        agents: Rc<dyn AgentsSource>,
        clock: Arc<dyn Clock>,
        cache_dir: &str,
        workspace_root: &str,
    ) -> Self {
        let mut environment = HashMap::new();
        for name in ["CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
            if let Ok(val) = std::env::var(name) {
                environment.insert(name.to_owned(), val);
            }
        }
        let reader = UsageReader::new(cache_dir, Arc::clone(&clock));
        Self {
            agents,
            clock,
            zone: TimeZone::UTC,
            cache_dir: cache_dir.to_owned(),
            workspace_root: workspace_root.to_owned(),
            environment,
            home: String::new(),
            reader,
            serial: 0,
            dirty: false,
        }
    }

    pub fn set_cache_dir(&mut self, dir: &str) {
        self.cache_dir = dir.to_owned();
        self.reset_reader();
    }

    pub fn set_workspace_root(&mut self, root: &str) {
        self.workspace_root = root.to_owned();
    }

    pub fn set_environment(&mut self, environment: HashMap<String, String>, home: &str) {
        self.environment = environment;
        self.home = home.to_owned();
    }

    pub fn set_time_zone(&mut self, zone: TimeZone) {
        self.zone = zone;
        self.reset_reader();
    }

    fn reset_reader(&mut self) {
        self.reader.cancel_all();
        self.reader = UsageReader::new(&self.cache_dir, Arc::clone(&self.clock));
        self.reader.set_time_zone(self.zone.clone());
    }

    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn agents_changed(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.dirty = true;
    }

    pub fn poll_changed(&mut self) -> bool {
        let keys = self.reader.take_changed();
        if !keys.is_empty() {
            self.serial = self.serial.wrapping_add(keys.len() as u64);
            self.dirty = true;
        }
        std::mem::replace(&mut self.dirty, false)
    }

    pub fn today(&self) -> Date {
        utc_ms_to_civil(self.clock.now_utc_ms(), &self.zone)
            .map_or_else(|| self.clock.now_local().date(), |dt| dt.date())
    }

    pub fn source(&self, partner: &str) -> Source {
        if !is_agent_partner(partner) || !self.agents.available() {
            return Source::default();
        }
        let id = partner.trim().strip_prefix(ACP_PREFIX).unwrap_or("");
        for a in self.agents.agents() {
            if a.id == id {
                return source_of(
                    &a,
                    &self.agents.program_name(id),
                    &self.environment,
                    &self.home,
                );
            }
        }
        Source::default()
    }

    pub fn applies(&self, partner: &str) -> bool {
        self.source(partner).valid()
    }

    /// Starts a reading if the source has not been read within [`UsageReader::REFRESH_MS`].
    pub fn show(&mut self, partner: &str) -> Option<ReadJob> {
        let source = self.source(partner);
        if !source.valid() {
            return None;
        }
        let job = self.reader.refresh(&source, false);
        self.sync_reader_changes();
        job
    }

    /// Forces a reading unless one is already in flight.
    pub fn refresh(&mut self, partner: &str) -> Option<ReadJob> {
        let source = self.source(partner);
        if !source.valid() {
            return None;
        }
        let job = self.reader.refresh(&source, true);
        self.sync_reader_changes();
        job
    }

    /// Delivers the outcome of a [`ReadJob`] back to the reader.
    pub fn finish_read(&mut self, outcome: ReadOutcome) {
        self.reader.finished(outcome);
        self.sync_reader_changes();
    }

    fn sync_reader_changes(&mut self) {
        let keys = self.reader.take_changed();
        if !keys.is_empty() {
            self.serial = self.serial.wrapping_add(keys.len() as u64);
            self.dirty = true;
        }
    }

    pub fn state(&self, partner: &str) -> UsageState {
        let source = self.source(partner);
        if !source.valid() {
            return UsageState::default();
        }
        let mut history = self.reader.history(&source);
        if history.provider == Provider::None {
            history = none_history(source.provider);
        }
        let mut out = describe(&history, self.today(), &self.zone);
        out.applies = true;
        out.busy = self.reader.busy(&source);
        out
    }

    pub fn details(&self, partner: &str, days: i32, notebook_only: bool) -> UsageDetails {
        let source = self.source(partner);
        if !source.valid() {
            return UsageDetails::default();
        }
        let folder = if notebook_only {
            self.workspace_root.as_str()
        } else {
            ""
        };
        let mut history = self.reader.history(&source);
        if history.provider == Provider::None {
            history = none_history(source.provider);
        }
        let mut out = describe_details(&history, self.today(), days, folder, &self.zone);
        out.summary.applies = true;
        out.summary.busy = self.reader.busy(&source);
        let where_list: Vec<String> = source
            .folders
            .iter()
            .map(String::as_str)
            .map(to_native_separators)
            .collect();
        out.where_ = tr!(
            "brulion::shell::AgentUsage",
            "From the session logs in %1, on this computer only.",
            where_list.join(", ")
        );
        out
    }
}
