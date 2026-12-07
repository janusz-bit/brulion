//! Shared lightweight types and formatting helpers for `brulion-app-ai-devices`.

use std::collections::HashMap;

use brulion_acp::{Scope, Scopes};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;

/// Partner-id prefix for ACP agents (`WorkspaceAgents::Prefix`).
pub const ACP_PREFIX: &str = "acp:";

/// Source of configured ACP agents (narrow host trait shared by [`crate::agentlimits::AgentLimits`]
/// and [`crate::agentusage::AgentUsage`]).
pub trait AgentsSource {
    fn agents(&self) -> Vec<AgentConfig>;
    fn program_name(&self, id: &str) -> String;
    fn available(&self) -> bool {
        true
    }
}

/// True when `partner` is an ACP agent id (`"acp:<id>"`).
pub fn is_agent_partner(partner: &str) -> bool {
    partner.trim().starts_with(ACP_PREFIX)
}

/// Converts forward slashes to native path separators (`QDir::toNativeSeparators`).
pub fn to_native_separators(path: &str) -> String {
    #[cfg(windows)]
    {
        path.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        path.to_owned()
    }
}

/// One configured ACP agent (`brulion::shell::AgentConfig` from `workspaceagents.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentConfig {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub tools: bool,
    pub env: HashMap<String, String>,
    pub remote_url: String,
    /// Remote agent id on the remote host (`AgentConfig::remote` in C++).
    pub remote_id: String,
    pub remote_token: String,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            command: String::new(),
            args: Vec::new(),
            tools: true,
            env: HashMap::new(),
            remote_url: String::new(),
            remote_id: String::new(),
            remote_token: String::new(),
        }
    }
}

impl AgentConfig {
    /// True when the agent lives on a remote host rather than a local program.
    pub fn is_remote(&self) -> bool {
        !self.remote_url.is_empty()
    }

    /// The chat-partner identifier (`"acp:<id>"`).
    pub fn partner_id(&self) -> String {
        format!("{ACP_PREFIX}{}", self.id)
    }
}

/// Splits a command string into program + arguments, matching `QProcess::splitCommand`.
///
/// Whitespace separates tokens; double quotes enclose a token (or part of one), and `""` inside
/// quotes produces a literal `"`.
pub fn split_command(command: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    let mut chars = command.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
            has_token = true;
        } else if c.is_whitespace() {
            if has_token {
                args.push(std::mem::take(&mut current));
                has_token = false;
            }
        } else {
            current.push(c);
            has_token = true;
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

/// Replaces `%n` in a translated plural string with `n` (as Qt's `tr(..., n)` does in English).
pub fn counted(text: String, n: i64) -> String {
    text.replace("%n", &n.to_string())
}

/// Formats a byte size using base-1024 traditional units (`B`, `KiB`/`kB`, `MB`, `GB`, `TB`),
/// matching `QLocale::formattedDataSize(bytes, precision, QLocale::DataSizeTraditionalFormat)` in
/// the English / C locale.
pub fn format_data_size(bytes: i64, precision: usize) -> String {
    const UNITS: &[&str] = &["B", "kB", "MB", "GB", "TB", "PB", "EB"];
    if bytes.abs() < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value.abs() >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.precision$} {}", UNITS[unit])
}

/// Converts UTC milliseconds since the Unix epoch to a civil [`DateTime`] in `tz`.
pub fn utc_ms_to_civil(ms: i64, tz: &TimeZone) -> Option<DateTime> {
    Timestamp::from_millisecond(ms)
        .ok()
        .map(|ts| ts.to_zoned(tz.clone()).datetime())
}

/// Formats `HH:MM` (24-hour clock).
pub fn format_hm(dt: DateTime) -> String {
    format!("{:02}:{:02}", dt.hour(), dt.minute())
}

/// Three-letter English weekday name (`Mon` … `Sun`).
pub fn short_weekday(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "Mon",
        Weekday::Tuesday => "Tue",
        Weekday::Wednesday => "Wed",
        Weekday::Thursday => "Thu",
        Weekday::Friday => "Fri",
        Weekday::Saturday => "Sat",
        Weekday::Sunday => "Sun",
    }
}

/// Three-letter English month name (`Jan` … `Dec`).
pub fn short_month(month: i8) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

/// Formats `ddd HH:mm` (e.g. `"Mon 14:30"`).
pub fn format_weekday_hm(dt: DateTime) -> String {
    format!(
        "{} {:02}:{:02}",
        short_weekday(dt.weekday()),
        dt.hour(),
        dt.minute()
    )
}

/// Formats `d MMM HH:mm` (e.g. `"15 Oct 14:30"`).
pub fn format_day_month_hm(dt: DateTime) -> String {
    format!(
        "{} {} {:02}:{:02}",
        dt.day(),
        short_month(dt.month()),
        dt.hour(),
        dt.minute()
    )
}

/// Formats `d MMM` (e.g. `"15 Oct"`).
pub fn format_day_month(date: Date) -> String {
    format!("{} {}", date.day(), short_month(date.month()))
}

/// Formats `ddd d MMM` (e.g. `"Thu 15 Oct"`).
pub fn format_weekday_day_month(date: Date) -> String {
    format!(
        "{} {} {}",
        short_weekday(date.weekday()),
        date.day(),
        short_month(date.month())
    )
}

/// Full English month name (`January` … `December`).
pub fn full_month(month: i8) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

/// Formats `d MMMM yyyy` (e.g. `"1 April 2026"`).
pub fn format_day_full_month_year(date: Date) -> String {
    format!(
        "{} {} {}",
        date.day(),
        full_month(date.month()),
        date.year()
    )
}

/// Sets or clears a single [`Scope`] flag in `scopes`.
pub fn set_scope_flag(scopes: Scopes, scope: Scope, on: bool) -> Scopes {
    let mut out = Scopes::NONE;
    for candidate in [Scope::See, Scope::Steer, Scope::Start] {
        let keep = if candidate == scope {
            on
        } else {
            scopes.contains(candidate)
        };
        if keep {
            out.insert(Scopes::of(candidate));
        }
    }
    out
}

/// Base64url-encodes `bytes` without `=` padding (`QByteArray::Base64UrlEncoding | OmitTrailingEquals`).
pub fn base64url_no_pad(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | (bytes[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    match bytes.len() - i {
        1 => {
            let n = (bytes[i] as u32) << 16;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
        }
        2 => {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        _ => {}
    }
    out
}

/// Generates a cryptographically random 32-byte URL-safe base64 token (43 characters).
pub fn random_token() -> String {
    let mut raw = [0u8; 32];
    if getrandom::fill(&mut raw).is_err() {
        return String::new();
    }
    base64url_no_pad(&raw)
}

/// Generates a cryptographically random 32-byte lowercase hex token (64 hex characters).
pub fn random_hex_token() -> String {
    let mut raw = [0u8; 32];
    if getrandom::fill(&mut raw).is_err() {
        return String::new();
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for b in raw {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
