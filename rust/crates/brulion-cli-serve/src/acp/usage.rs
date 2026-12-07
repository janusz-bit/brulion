//! `brulion-cli acp usage` (`src/cli/acpusage.cpp`): token and API-equivalent cost reports read
//! from Claude Code and Codex session logs via `brulion-agentusage` and `brulion-agentlimits`.

use std::collections::HashMap;

use brulion_agentlimits::{Provider, provider_name};
use brulion_agentusage::{
    PRICES_AS_OF, ReadOptions, Totals, cache_file_for, last_days, price_of, read_history, report,
    source_of,
};
use brulion_cli::types::{CliError, CommandResult, EXIT_USAGE};
use brulion_dates::iso_date;
use brulion_qt::number_f;
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use jiff::civil::Date;
use jiff::tz::TimeZone;

/// Inputs to `acp usage` (pure R7: environment, home, cache dir, clock, and time zone are passed
/// in rather than read from globals).
#[derive(Debug, Clone)]
pub struct AcpUsageRequest {
    /// `""` (both), `"claude"`, or `"codex"`.
    pub agent: String,
    /// Number of days ending on `today` (`1..=366`, default `30`).
    pub days: i32,
    /// Restrict usage to the notebook folder (`vault_root`).
    pub notebook: bool,
    /// Include every project folder (mutually exclusive with `notebook`).
    pub all: bool,
    /// Resolved absolute path of the notebook folder when `notebook` is true.
    pub vault_root: Option<String>,
    /// Relevant environment variables (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`).
    pub environment: HashMap<String, String>,
    /// User's home directory.
    pub home: String,
    /// Writable cache root (empty = no incremental cache).
    pub cache_dir: String,
    /// Current wall-clock instant in UTC milliseconds.
    pub now_utc_ms: i64,
    /// Local calendar date for "today".
    pub today: Date,
    /// Local time zone for day bucketing.
    pub time_zone: TimeZone,
}

impl Default for AcpUsageRequest {
    fn default() -> Self {
        Self {
            agent: String::new(),
            days: 30,
            notebook: false,
            all: false,
            vault_root: None,
            environment: HashMap::new(),
            home: String::new(),
            cache_dir: String::new(),
            now_utc_ms: 0,
            today: Date::constant(2026, 1, 1),
            time_zone: TimeZone::UTC,
        }
    }
}

fn totals_json(t: &Totals) -> Object {
    let mut o = Object::new();
    o.insert("input", t.tokens.input as f64);
    o.insert("output", t.tokens.output as f64);
    o.insert("cacheWrite5m", t.tokens.cache_write_5m as f64);
    o.insert("cacheWrite1h", t.tokens.cache_write_1h as f64);
    o.insert("cacheRead", t.tokens.cache_read as f64);
    o.insert("reasoning", t.tokens.reasoning as f64);
    o.insert("tokens", t.tokens.total() as f64);
    o.insert("requests", t.tokens.requests as f64);
    o.insert("costUsd", (t.cost * 1e6).round() / 1e6);
    o.insert("costKnown", t.cost_known());
    o.insert("unpricedRequests", t.unpriced_requests as f64);
    o.insert("unpricedTokens", t.unpriced_tokens as f64);
    o
}

fn format_cost(t: &Totals) -> String {
    if t.cost <= 0.0 && t.unpriced_requests > 0 {
        return tr!("brulion::cli", "cost not known");
    }
    let usd = number_f(t.cost, 2);
    if t.unpriced_requests > 0 {
        tr!("brulion::cli", "≥ %1 USD", &usd)
    } else {
        tr!("brulion::cli", "≈ %1 USD", &usd)
    }
}

fn format_line(what: &str, t: &Totals) -> String {
    let tokens = t.tokens.total().to_string();
    let requests = t.tokens.requests.to_string();
    let cost = format_cost(t);
    tr!(
        "brulion::cli",
        "%1  %2 tokens  %3 requests  %4",
        what,
        &tokens,
        &requests,
        &cost
    )
}

/// Runs `acp usage` and returns the structured JSON and human-readable text report.
pub fn run_acp_usage(req: &AcpUsageRequest) -> CommandResult {
    if !(1..=366).contains(&req.days) {
        return CommandResult::failure(CliError::new(
            EXIT_USAGE,
            "bad_days",
            tr!("brulion::cli", "--days takes 1 … 366"),
        ));
    }
    if req.notebook && req.all {
        return CommandResult::failure(CliError::new(
            EXIT_USAGE,
            "bad_scope",
            tr!("brulion::cli", "--notebook and --all exclude each other"),
        ));
    }

    let folder = if req.notebook {
        match &req.vault_root {
            Some(root) if !root.is_empty() => root.clone(),
            _ => {
                return CommandResult::failure(CliError::new(
                    brulion_cli::types::EXIT_UNAVAILABLE,
                    "no_vault",
                    "No notebook specified for --notebook",
                ));
            }
        }
    } else {
        String::new()
    };

    let providers: Vec<Provider> = match req.agent.as_str() {
        "" => vec![Provider::Claude, Provider::Codex],
        "claude" => vec![Provider::Claude],
        "codex" => vec![Provider::Codex],
        other => {
            return CommandResult::failure(CliError::new(
                EXIT_USAGE,
                "bad_agent",
                format!("Unknown agent: {other}"),
            ));
        }
    };

    let query = last_days(req.today, req.days, &folder);
    let from_str = iso_date(query.from);
    let to_str = iso_date(query.to);
    let days_str = req.days.to_string();

    let mut agents = Vec::new();
    let mut lines = Vec::new();
    lines.push(if folder.is_empty() {
        tr!(
            "brulion::cli",
            "The last %1 days (%2 … %3), all projects",
            &days_str,
            &from_str,
            &to_str
        )
    } else {
        tr!(
            "brulion::cli",
            "The last %1 days (%2 … %3), in %4",
            &days_str,
            &from_str,
            &to_str,
            &folder
        )
    });

    let empty_cmd: [&str; 0] = [];
    for provider in providers {
        let source = source_of(provider, &empty_cmd, &req.environment, &req.home);
        let mut options = ReadOptions::new(req.now_utc_ms);
        options.time_zone = req.time_zone.clone();
        if !req.cache_dir.is_empty() {
            options.cache_file = cache_file_for(&req.cache_dir, &source);
        }
        let history = read_history(&source, &options);
        let r = report(&history, &query);
        let name = if provider == Provider::Claude {
            "Claude Code"
        } else {
            "Codex"
        };

        let day_rows: Vec<Value> = r
            .days
            .iter()
            .map(|d| {
                let mut o = totals_json(&d.totals);
                o.insert("date", iso_date(d.date));
                Value::Object(o)
            })
            .collect();

        let model_rows: Vec<Value> = r
            .models
            .iter()
            .map(|m| {
                let mut o = totals_json(&m.totals);
                o.insert("model", m.name.as_str());
                o.insert("priced", price_of(&m.name).is_some());
                Value::Object(o)
            })
            .collect();

        let project_rows: Vec<Value> = r
            .projects
            .iter()
            .map(|p| {
                let mut o = totals_json(&p.totals);
                o.insert("folder", p.name.as_str());
                Value::Object(o)
            })
            .collect();

        let folder_values: Vec<Value> = source
            .folders
            .iter()
            .map(|f| Value::from(f.as_str()))
            .collect();

        let mut agent_obj = Object::new();
        agent_obj.insert("agent", provider_name(provider));
        agent_obj.insert("name", name);
        agent_obj.insert("folders", Value::Array(folder_values));
        agent_obj.insert("found", history.found);
        agent_obj.insert("files", i64::from(history.files));
        agent_obj.insert("skippedLines", history.skipped_lines as f64);
        agent_obj.insert("total", totals_json(&r.total));
        agent_obj.insert("days", Value::Array(day_rows));
        agent_obj.insert("models", Value::Array(model_rows));
        agent_obj.insert("projects", Value::Array(project_rows));
        agents.push(Value::Object(agent_obj));

        lines.push(String::new());
        if !history.found {
            let joined = source.folders.join(", ");
            lines.push(tr!(
                "brulion::cli",
                "%1: no session logs in %2",
                name,
                &joined
            ));
            continue;
        }
        lines.push(format_line(name, &r.total));
        for m in &r.models {
            let label = if m.name.is_empty() {
                tr!("brulion::cli", "(a model not named)")
            } else {
                m.name.clone()
            };
            lines.push(format!("  {}", format_line(&label, &m.totals)));
        }
        if history.skipped_lines > 0 {
            let skipped = history.skipped_lines.to_string();
            lines.push(format!(
                "  {}",
                tr!(
                    "brulion::cli",
                    "%1 lines of the logs could not be read",
                    &skipped
                )
            ));
        }
    }

    let note = tr!(
        "brulion::cli",
        "Costs are what the same tokens would cost on the API (its prices of %1): a subscription pays nothing more for them.",
        PRICES_AS_OF
    );
    lines.push(String::new());
    lines.push(note.clone());

    let mut out = Object::new();
    out.insert("days", i64::from(req.days));
    out.insert("from", from_str.as_str());
    out.insert("to", to_str.as_str());
    if folder.is_empty() {
        out.insert("folder", Value::Null);
    } else {
        out.insert("folder", folder.as_str());
    }
    out.insert("pricesAsOf", PRICES_AS_OF);
    out.insert("note", note.as_str());
    out.insert("agents", Value::Array(agents));

    let mut text = lines.join("\n");
    text.push('\n');

    CommandResult {
        value: Value::Object(out),
        warnings: Vec::new(),
        error: None,
        text,
        raw: false,
    }
}
