//! `agentlimits.{h,cpp}`: subscription limits of local ACP agents (`AgentLimits`).
//!
//! Wraps [`brulion_agentlimits::LimitsReader`] over the host's [`brulion_host::Http`] and
//! [`brulion_host::Clock`], formatting windows, levels, reset times, failures, and tooltips for
//! the UI.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_agentlimits::{
    Account, Credentials, Failure, Kind, Level, Limits, LimitsReader, Provider, Window,
    credentials_file, level_of, provider_of,
};
use brulion_host::{Clock, Http};
use brulion_tr::tr;
use jiff::Span;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::types::{
    ACP_PREFIX, AgentConfig, AgentsSource, format_day_month, format_hm, is_agent_partner,
    short_weekday, split_command, to_native_separators, utc_ms_to_civil,
};

/// One formatted limit window row (`windows` entry of `AgentLimits::describe`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowRow {
    pub label: String,
    pub text: String,
    pub level: String,
}

/// Formatted limits state for one partner (`AgentLimits::describe` / `AgentLimits::state`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LimitsState {
    pub applies: bool,
    pub busy: bool,
    pub provider: String,
    pub read: bool,
    pub plan: String,
    pub checked: String,
    pub failure: String,
    pub failure_short: String,
    pub summary: String,
    pub level: String,
    pub windows: Vec<WindowRow>,
    pub tooltip: String,
}

fn percent_text(percent: f64) -> String {
    let rounded = (percent + 0.5).floor() as i64;
    tr!("brulion::shell::AgentLimits", "%1 %", rounded)
}

fn level_name(level: Level) -> String {
    match level {
        Level::Warning => "warning".to_owned(),
        Level::Danger => "danger".to_owned(),
        Level::Normal => String::new(),
    }
}

/// A window's short name in the chip ("5 h", "week", "Opus").
fn short_label(w: &Window) -> String {
    match w.kind {
        Kind::Session => {
            let hours = if w.minutes > 0 {
                (w.minutes + 30) / 60
            } else {
                5
            };
            tr!(
                "brulion::shell::AgentLimits",
                "%1 h",
                disambiguation = "hours of a limit window",
                hours
            )
        }
        Kind::Weekly => tr!(
            "brulion::shell::AgentLimits",
            "week",
            disambiguation = "a limit window"
        ),
        Kind::Model => w.model.clone(),
        Kind::Monthly => tr!(
            "brulion::shell::AgentLimits",
            "month",
            disambiguation = "a limit window"
        ),
    }
}

/// A window's name in the menu ("5-hour window", "Week, all models", "Week, Opus").
fn long_label(w: &Window, provider: Provider) -> String {
    match w.kind {
        Kind::Session => {
            let hours = if w.minutes > 0 {
                (w.minutes + 30) / 60
            } else {
                5
            };
            tr!("brulion::shell::AgentLimits", "%1-hour window", hours)
        }
        Kind::Weekly => tr!("brulion::shell::AgentLimits", "Week, all models"),
        Kind::Model => {
            if w.minutes > 0 && w.minutes < 24 * 60 {
                tr!(
                    "brulion::shell::AgentLimits",
                    "%1, %2-hour window",
                    w.model,
                    (w.minutes + 30) / 60
                )
            } else {
                tr!("brulion::shell::AgentLimits", "Week, %1", w.model)
            }
        }
        Kind::Monthly => {
            if provider == Provider::Claude && w.id == "extra_usage" {
                tr!("brulion::shell::AgentLimits", "Extra usage this month")
            } else {
                tr!("brulion::shell::AgentLimits", "Month")
            }
        }
    }
}

fn provider_label(provider: Provider) -> String {
    match provider {
        Provider::Claude => "Claude Code".to_owned(),
        Provider::Codex => "Codex".to_owned(),
        Provider::None => String::new(),
    }
}

/// What to do when the limits cannot be shown.
fn failure_text(limits: &Limits, file: &str) -> String {
    let claude = limits.provider == Provider::Claude;
    match limits.failure {
        Failure::None => String::new(),
        Failure::NoCredentials => {
            if claude {
                tr!(
                    "brulion::shell::AgentLimits",
                    "Not signed in to Claude Code on this computer: run claude in a terminal and sign in (/login), then refresh."
                )
            } else {
                tr!(
                    "brulion::shell::AgentLimits",
                    "Not signed in to Codex with ChatGPT on this computer: run codex login in a terminal, then refresh."
                )
            }
        }
        Failure::Unreadable => tr!(
            "brulion::shell::AgentLimits",
            "The sign-in file cannot be read: %1",
            to_native_separators(file)
        ),
        Failure::ApiKey => tr!(
            "brulion::shell::AgentLimits",
            "Signed in with an API key: a key has no subscription limits."
        ),
        Failure::Expired => tr!(
            "brulion::shell::AgentLimits",
            "The sign-in has expired: use %1 once (it renews it), then refresh.",
            provider_label(limits.provider)
        ),
        Failure::SignedOut => {
            if claude {
                tr!(
                    "brulion::shell::AgentLimits",
                    "Claude did not take the sign-in: run claude /login in a terminal, then refresh."
                )
            } else {
                tr!(
                    "brulion::shell::AgentLimits",
                    "ChatGPT did not take the sign-in: run codex login in a terminal, then refresh."
                )
            }
        }
        Failure::RateLimited => tr!(
            "brulion::shell::AgentLimits",
            "Asked too often: try again in a few minutes."
        ),
        Failure::Offline => tr!(
            "brulion::shell::AgentLimits",
            "No connection: try again when you are online."
        ),
        Failure::ServerError => tr!(
            "brulion::shell::AgentLimits",
            "The limits could not be read (HTTP %1): try again later.",
            limits.status
        ),
        Failure::Malformed => tr!(
            "brulion::shell::AgentLimits",
            "The answer had no limits in it: try again later."
        ),
    }
}

/// The failure in a few words (the chip, the menu).
fn failure_short(failure: Failure) -> String {
    match failure {
        Failure::None => String::new(),
        Failure::NoCredentials | Failure::ApiKey => {
            tr!("brulion::shell::AgentLimits", "Limits: not signed in")
        }
        Failure::Expired | Failure::SignedOut => {
            tr!("brulion::shell::AgentLimits", "Limits: sign in again")
        }
        Failure::Offline => tr!("brulion::shell::AgentLimits", "Limits: offline"),
        Failure::RateLimited | Failure::Unreadable | Failure::ServerError | Failure::Malformed => {
            tr!("brulion::shell::AgentLimits", "Limits: not available")
        }
    }
}

/// Resolves an agent configuration to its provider and credentials file (`AgentLimits::accountOf`).
pub fn account_of(
    agent: &AgentConfig,
    program_name: &str,
    environment: &HashMap<String, String>,
    home: &str,
) -> Account {
    if agent.is_remote() || agent.command.trim().is_empty() {
        return Account::default();
    }
    let mut words = split_command(&agent.command);
    words.extend(agent.args.iter().cloned());
    let provider = provider_of(&words, program_name);
    if provider == Provider::None {
        return Account::default();
    }
    Account::new(
        provider,
        credentials_file(provider, &words, environment, home),
    )
}

/// Formats when a limit window resets relative to `now_ms` in `zone` (`AgentLimits::resetText`).
pub fn reset_text(resets_at_ms: Option<i64>, now_ms: i64, zone: &TimeZone) -> String {
    let Some(resets_ms) = resets_at_ms else {
        return String::new();
    };
    let Some(local) = utc_ms_to_civil(resets_ms, zone) else {
        return String::new();
    };
    let Some(now_local) = utc_ms_to_civil(now_ms, zone) else {
        return String::new();
    };
    let today: Date = now_local.date();
    let date: Date = local.date();
    let time = format_hm(local);
    if date == today {
        return tr!("brulion::shell::AgentLimits", "resets at %1", time);
    }
    let next_week = Span::new()
        .try_days(7)
        .ok()
        .and_then(|s| today.checked_add(s).ok())
        .unwrap_or(Date::MAX);
    if date > today && date < next_week {
        return tr!(
            "brulion::shell::AgentLimits",
            "resets %1 %2",
            disambiguation = "weekday, time",
            short_weekday(date.weekday()),
            time
        );
    }
    tr!(
        "brulion::shell::AgentLimits",
        "resets %1 %2",
        disambiguation = "date, time",
        format_day_month(date),
        time
    )
}

/// Formats `limits` for display (`AgentLimits::describe`).
pub fn describe(limits: &Limits, now_ms: i64, file: &str, zone: &TimeZone) -> LimitsState {
    let mut out = LimitsState {
        provider: provider_label(limits.provider),
        read: limits.checked_at_ms.is_some(),
        ..LimitsState::default()
    };
    if !limits.plan.is_empty() {
        let mut chars = limits.plan.chars();
        let capitalized = match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
            None => String::new(),
        };
        out.plan = tr!("brulion::shell::AgentLimits", "Plan: %1", capitalized);
    }
    if let Some(checked_ms) = limits.checked_at_ms
        && let Some(local) = utc_ms_to_civil(checked_ms, zone)
    {
        out.checked = tr!(
            "brulion::shell::AgentLimits",
            "Checked at %1",
            format_hm(local)
        );
    }
    out.failure = failure_text(limits, file);
    out.failure_short = failure_short(limits.failure);

    // The chip: the five hours and the week (a month where neither is: Codex Free).
    let mut parts: Vec<String> = Vec::new();
    for w in &limits.windows {
        if w.kind == Kind::Session || w.kind == Kind::Weekly {
            parts.push(tr!(
                "brulion::shell::AgentLimits",
                "%1: %2",
                disambiguation = "a limit window: its percentage",
                short_label(w),
                percent_text(w.used_percent)
            ));
        }
    }
    if parts.is_empty() {
        for w in &limits.windows {
            if w.kind == Kind::Monthly {
                parts.push(tr!(
                    "brulion::shell::AgentLimits",
                    "%1: %2",
                    disambiguation = "a limit window: its percentage",
                    short_label(w),
                    percent_text(w.used_percent)
                ));
            }
        }
    }
    out.summary = parts.join(" · ");
    out.level = level_name(level_of(limits.highest()));

    for w in &limits.windows {
        let reset = reset_text(w.resets_at_ms, now_ms, zone);
        let pct = percent_text(w.used_percent);
        let text = if reset.is_empty() {
            pct
        } else {
            tr!(
                "brulion::shell::AgentLimits",
                "%1 · %2",
                disambiguation = "a percentage · when it resets",
                pct,
                reset
            )
        };
        out.windows.push(WindowRow {
            label: long_label(w, limits.provider),
            text,
            level: level_name(level_of(w.used_percent)),
        });
    }

    // The tooltip: who, each window, what to do, when it was read.
    let header = if limits.plan.is_empty() {
        provider_label(limits.provider)
    } else {
        tr!(
            "brulion::shell::AgentLimits",
            "%1 · %2",
            disambiguation = "an agent · its plan",
            provider_label(limits.provider),
            out.plan
        )
    };
    let mut tip = vec![header];
    for row in &out.windows {
        tip.push(tr!(
            "brulion::shell::AgentLimits",
            "%1: %2",
            disambiguation = "a limit window: its percentage and reset",
            row.label,
            row.text
        ));
    }
    if !out.failure.is_empty() {
        tip.push(out.failure.clone());
    }
    if !out.checked.is_empty() {
        tip.push(out.checked.clone());
    }
    out.tooltip = tip.join("\n");
    out
}

/// Controller for subscription limits of local ACP agents (`brulion::shell::AgentLimits`).
pub struct AgentLimits {
    agents: Rc<dyn AgentsSource>,
    http: Rc<dyn Http>,
    clock: Arc<dyn Clock>,
    zone: TimeZone,
    environment: HashMap<String, String>,
    home: String,
    reader: LimitsReader,
    serial: u64,
    dirty: bool,
}

impl std::fmt::Debug for AgentLimits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentLimits")
            .field("home", &self.home)
            .field("serial", &self.serial)
            .finish_non_exhaustive()
    }
}

impl AgentLimits {
    pub fn new(agents: Rc<dyn AgentsSource>, http: Rc<dyn Http>, clock: Arc<dyn Clock>) -> Self {
        let mut environment = HashMap::new();
        for name in ["CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
            if let Ok(val) = std::env::var(name) {
                environment.insert(name.to_owned(), val);
            }
        }
        let reader = LimitsReader::new(Arc::clone(&clock));
        Self {
            agents,
            http,
            clock,
            zone: TimeZone::UTC,
            environment,
            home: String::new(),
            reader,
            serial: 0,
            dirty: false,
        }
    }

    pub fn set_time_zone(&mut self, zone: TimeZone) {
        self.zone = zone;
    }

    pub fn set_environment(&mut self, environment: HashMap<String, String>, home: &str) {
        self.environment = environment;
        self.home = home.to_owned();
    }

    pub fn set_credentials_reader(
        &mut self,
        read: impl Fn(Provider, &str) -> Credentials + 'static,
    ) {
        self.reader.set_credentials_reader(read);
    }

    pub fn set_http(&mut self, http: Rc<dyn Http>) {
        self.http = http;
        self.reader = LimitsReader::new(Arc::clone(&self.clock));
    }

    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// Bumps the revision and marks changed (call when the workspace's agent list changes or
    /// finishes probing).
    pub fn agents_changed(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.dirty = true;
    }

    /// Drains any updates from [`LimitsReader`] and returns whether state changed since the last
    /// call (the C++ `changed()` signal).
    pub fn poll_changed(&mut self) -> bool {
        let changed_keys = self.reader.take_changed();
        if !changed_keys.is_empty() {
            self.serial = self.serial.wrapping_add(changed_keys.len() as u64);
            self.dirty = true;
        }
        std::mem::replace(&mut self.dirty, false)
    }

    pub fn account(&self, partner: &str) -> Account {
        if !is_agent_partner(partner) || !self.agents.available() {
            return Account::default();
        }
        let id = partner.trim().strip_prefix(ACP_PREFIX).unwrap_or("");
        for a in self.agents.agents() {
            if a.id == id {
                return account_of(
                    &a,
                    &self.agents.program_name(id),
                    &self.environment,
                    &self.home,
                );
            }
        }
        Account::default()
    }

    pub fn applies(&self, partner: &str) -> bool {
        self.account(partner).valid()
    }

    /// Refreshes the partner's limits if older than [`LimitsReader::REFRESH_MS`].
    pub fn show(&mut self, partner: &str) -> bool {
        let account = self.account(partner);
        if !account.valid() {
            return false;
        }
        let started = self.reader.refresh(&*self.http, &account, false);
        self.sync_reader_changes();
        started
    }

    /// Forces a refresh of the partner's limits unless one is already in flight.
    pub fn refresh(&mut self, partner: &str) -> bool {
        let account = self.account(partner);
        if !account.valid() {
            return false;
        }
        let started = self.reader.refresh(&*self.http, &account, true);
        self.sync_reader_changes();
        started
    }

    fn sync_reader_changes(&mut self) {
        let keys = self.reader.take_changed();
        if !keys.is_empty() {
            self.serial = self.serial.wrapping_add(keys.len() as u64);
            self.dirty = true;
        }
    }

    /// Current formatted state for `partner`.
    pub fn state(&self, partner: &str) -> LimitsState {
        let account = self.account(partner);
        if !account.valid() {
            return LimitsState::default();
        }
        let mut limits = self.reader.limits(&account);
        if limits.provider == Provider::None {
            limits.provider = account.provider;
        }
        let mut out = describe(&limits, self.clock.now_utc_ms(), &account.file, &self.zone);
        out.applies = true;
        out.busy = self.reader.busy(&account);
        out
    }
}
