//! A Code mode thread's place in the sidebar — the port of the C++ core module `codethreads`
//! (`src/core/codethreads`; docs/CODE.md "Settling and snoozing"), as T3 Code settles and snoozes
//! threads. Pure: a thread page's frontmatter in, its state out, and edits of it as content in →
//! content out (every other byte kept: the edits are `brulion_chat::set_field`'s).
//!
//! A thread page says it in its frontmatter, the keys the same in every language, the times local
//! wall-clock time ("yyyy-MM-dd HH:mm"):
//!
//! ```text
//! ---
//! project: sklep
//! settled: 2026-11-28 10:15        ← the task is done for now: the "Settled" section
//! snoozed: 2026-11-28 18:00        ← hidden in "Snoozed" until then
//! auto-settle: never               ← never settled by itself
//! ---
//! ```
//!
//! A new message of the thread takes `settled:` and `snoozed:` away ([`reactivated`]); a time of
//! `snoozed:` that passed is no snooze.
//!
//! # Where it matches Qt on purpose
//!
//! * Times are read as `QDateTime::fromString` reads "yyyy-MM-dd HH:mm", "yyyy-MM-ddTHH:mm" and
//!   "yyyy-MM-ddTHH:mm:ss" and `QDate::fromString` "yyyy-MM-dd" (probed against Qt 6.12, pinned
//!   by the oracle): exactly two digits a field, a year of four digits after an optional sign
//!   ("+2026" is 2026, "-2026" the year 2027 BC — Qt has no year 0, so Qt's year -n is the
//!   proleptic year 1 - n here), no white space, no other digits; they are written as Qt writes
//!   them ("-2026-01-05 09:00").
//! * "1h" and "3h" are elapsed hours (`QDateTime::addSecs` in the local zone: the wall clock moves
//!   by more or less across a change of the clocks — `brulion_dates::Now::add_seconds`); days are
//!   calendar days (`addDays` keeps the wall-clock time).
//! * A day count that runs past year 9999 makes a time later than any now, as Qt's `QDateTime`
//!   (whose calendar goes on) has it. Found while porting, not copied: Qt's `QDate::addDays` wraps
//!   beyond Julian day 2^31 (some 5.8 million years ahead: `addDays(2147483647)` from 2026 is the
//!   year -968607), so a day count that large settles a thread or removes a worktree at once in
//!   the C++; here it never does.
//!
//! # Differences from the C++
//!
//! * Times are civil `jiff::civil::DateTime`s (wall clock, R7: the zone is the caller's, in
//!   [`brulion_dates::Now`]), compared as wall-clock times: the C++ compares instants of the
//!   system zone, which differ only inside an hour the clocks repeat or skip. "No time" is `None`.
//! * A time past year 9999 does not exist here (jiff's range): a snooze preset or phrase that
//!   lands there from the last days of year 9999 is `None`, where the C++ gives a time of year
//!   10000.
//! * `Cleanup`'s days and day counts are `i64`; a negative day count is none, as in the C++.

#![forbid(unsafe_code)]

use brulion_dates::{Now, UiLocale, Weekday, parse_natural_date};
use jiff::ToSpan;
use jiff::civil::{Date, DateTime, Time};

/// The frontmatter keys.
pub const SETTLED_KEY: &str = "settled";
pub const SNOOZED_KEY: &str = "snoozed";
pub const AUTO_SETTLE_KEY: &str = "auto-settle";

/// What a thread page's frontmatter says of its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct State {
    /// When it was settled (`None`: it is not).
    pub settled: Option<DateTime>,
    /// Until when it is snoozed (`None`: it is not; a time that passed is kept as written).
    pub snoozed_until: Option<DateTime>,
    /// `auto-settle: never`: inactivity and a merged pull request never settle it.
    pub never_auto_settle: bool,
}

/// The value of `key` in the frontmatter (any letter case), "" when it has none.
fn value_of(data: &brulion_markdown::VariantMap, key: &str) -> String {
    data.iter()
        .find(|(k, _)| brulion_qt::eq_ignoring_case(k, key))
        .map(|(_, v)| v.to_qstring().trim().to_owned())
        .unwrap_or_default()
}

/// `content` with `key` set to `value` ("" takes it out) — `brulion_chat::set_field`'s edit.
fn with_field(content: &str, key: &str, value: &str) -> String {
    brulion_chat::set_field(content, key, value)
}

/// 9:00 of `date`.
fn morning_of(date: Date) -> DateTime {
    date.at(9, 0, 0, 0)
}

/// `QDateTime::addDays`: the same wall-clock time `days` later; `None` past the calendar.
fn add_days(time: DateTime, days: i64) -> Option<DateTime> {
    time.checked_add(jiff::Span::new().try_days(days).ok()?)
        .ok()
}

/// `a <= b` where an `a` past year 9999 (`None`) is later than any `b`, as Qt's `QDateTime`
/// there still is.
fn at_or_before(a: Option<DateTime>, b: DateTime) -> bool {
    a.is_some_and(|a| a <= b)
}

/// A fixed preset's end.
fn preset_end(preset: &str, now: &Now) -> Option<DateTime> {
    let hours = |n: i64| {
        now.add_seconds(n * 3600)
            .unwrap_or_else(|| now.datetime.saturating_add((n * 3600).seconds()))
    };
    let today = now.date();
    match preset {
        "1h" => Some(hours(1)),
        "3h" => Some(hours(3)),
        "evening" => {
            let evening = today.at(18, 0, 0, 0);
            Some(if evening > now.datetime {
                evening
            } else {
                add_days(evening, 1)?
            })
        }
        "tomorrow" => Some(morning_of(today.tomorrow().ok()?)),
        "monday" => {
            let days = 8 - i64::from(today.weekday().to_monday_one_offset());
            Some(morning_of(
                today
                    .checked_add(jiff::Span::new().try_days(days).ok()?)
                    .ok()?,
            ))
        }
        _ => None,
    }
}

/// The local "yyyy-MM-dd HH:mm" of `time` (what the keys hold), as `QDateTime::toString` writes
/// it.
pub fn format_time(time: DateTime) -> String {
    let year = i32::from(time.year());
    let year = if year <= 0 {
        format!("-{:04}", 1 - year)
    } else {
        format!("{year:04}")
    };
    format!(
        "{year}-{:02}-{:02} {:02}:{:02}",
        time.month(),
        time.day(),
        time.hour(),
        time.minute()
    )
}

/// Exactly `n` ASCII digits at the start of `s`: their value and the rest.
fn digits(s: &str, n: usize) -> Option<(i64, &str)> {
    let head = s.get(..n)?;
    if !head.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((head.parse().ok()?, &s[n..]))
}

/// "yyyy-MM-dd" at the start of `s` (Qt's reading: an optional sign, four digits; Qt's year -n
/// is the proleptic 1 - n; no year 0), and the rest.
fn date_part(s: &str) -> Option<(Date, &str)> {
    let (sign, s) = match s.as_bytes().first() {
        Some(b'+') => (1, &s[1..]),
        Some(b'-') => (-1, &s[1..]),
        _ => (1, s),
    };
    let (year, s) = digits(s, 4)?;
    let s = s.strip_prefix('-')?;
    let (month, s) = digits(s, 2)?;
    let s = s.strip_prefix('-')?;
    let (day, s) = digits(s, 2)?;
    if year == 0 {
        return None;
    }
    let year = if sign < 0 { 1 - year } else { year };
    let date = Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    Some((date, s))
}

/// "HH:mm" (and ":ss" when `seconds`) making up all of `s`.
fn time_part(s: &str, seconds: bool) -> Option<Time> {
    let (hour, s) = digits(s, 2)?;
    let s = s.strip_prefix(':')?;
    let (minute, s) = digits(s, 2)?;
    let (second, s) = if seconds {
        digits(s.strip_prefix(':')?, 2)?
    } else {
        (0, s)
    };
    if !s.is_empty() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Time::new(hour as i8, minute as i8, second as i8, 0).ok()
}

/// A key's value read: "yyyy-MM-dd HH:mm", "yyyy-MM-ddTHH:mm[:ss]", a bare date (00:00); quotes
/// around it allowed. `None` for anything else.
pub fn parse_time(value: &str) -> Option<DateTime> {
    let mut text = value.trim();
    let b = text.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        text = text[1..text.len() - 1].trim();
    }
    let (date, rest) = date_part(text)?;
    if rest.is_empty() {
        return Some(date.at(0, 0, 0, 0));
    }
    let time = if let Some(t) = rest.strip_prefix(' ') {
        time_part(t, false)
    } else {
        let t = rest.strip_prefix('T')?;
        time_part(t, false).or_else(|| time_part(t, true))
    }?;
    Some(date.to_datetime(Time::new(time.hour(), time.minute(), 0, 0).ok()?))
}

/// The state `content`'s frontmatter gives (none for a page without one; a time that does not
/// read is none).
pub fn read_state(content: &str) -> State {
    // (The frontmatter's YAML reads a bare date as text too: every value is taken as written.)
    let data = brulion_markdown::parse_frontmatter(content).data;
    State {
        settled: parse_time(&value_of(&data, SETTLED_KEY)),
        snoozed_until: parse_time(&value_of(&data, SNOOZED_KEY)),
        never_auto_settle: brulion_qt::eq_ignoring_case(&value_of(&data, AUTO_SETTLE_KEY), "never"),
    }
}

/// `content` settled at `at` (its snooze taken away). The rest byte for byte.
pub fn settle(content: &str, at: DateTime) -> String {
    with_field(
        &with_field(content, SNOOZED_KEY, ""),
        SETTLED_KEY,
        &format_time(at),
    )
}

/// `content` not settled.
pub fn unsettle(content: &str) -> String {
    with_field(content, SETTLED_KEY, "")
}

/// `content` snoozed until `until` (not settled any more); `None` wakes it.
pub fn snooze(content: &str, until: Option<DateTime>) -> String {
    match until {
        None => wake(content),
        Some(until) => with_field(
            &with_field(content, SETTLED_KEY, ""),
            SNOOZED_KEY,
            &format_time(until),
        ),
    }
}

/// `content` woken (no snooze).
pub fn wake(content: &str) -> String {
    with_field(content, SNOOZED_KEY, "")
}

/// `content` with `auto-settle: never` (`never`) or without it.
pub fn set_never_auto_settle(content: &str, never: bool) -> String {
    with_field(content, AUTO_SETTLE_KEY, if never { "never" } else { "" })
}

/// `content` after a new message: neither settled nor snoozed (T3 Code: "any new message
/// reactivates it"). Unchanged when it was neither.
pub fn reactivated(content: &str) -> String {
    wake(&unsettle(content))
}

/// The sidebar's sections, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Pinned,
    Active,
    Snoozed,
    Settled,
    Archived,
}

/// What the app knows of a thread beyond its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Facts {
    pub pinned: bool,
    pub archived: bool,
    /// It waits for the user (a question, an approval) or its turn failed: a snooze ends early.
    pub needs_user: bool,
}

/// Where the sidebar lists a thread at `now`: archived ones last; a snoozed one (until a time
/// still ahead) in Snoozed unless it needs the user; a settled one in Settled; pinned ones on top;
/// the rest Active.
pub fn section_of(state: &State, facts: &Facts, now: DateTime) -> Section {
    let pinned_or_active = if facts.pinned {
        Section::Pinned
    } else {
        Section::Active
    };
    if facts.archived {
        Section::Archived
    } else if facts.needs_user {
        pinned_or_active
    } else if state.snoozed_until.is_some_and(|until| until > now) {
        Section::Snoozed
    } else if state.settled.is_some() {
        Section::Settled
    } else {
        pinned_or_active
    }
}

/// "pinned", "active", "snoozed", "settled", "archived" (the model's `section` role).
pub fn section_name(section: Section) -> &'static str {
    match section {
        Section::Pinned => "pinned",
        Section::Active => "active",
        Section::Snoozed => "snoozed",
        Section::Settled => "settled",
        Section::Archived => "archived",
    }
}

/// The time a snooze preset ends, from `now`: "1h", "3h" (hours later), "evening" (18:00 today,
/// else tomorrow), "tomorrow" (9:00 tomorrow), "monday" (9:00 next Monday); else the text read as
/// a date in words or digits in Polish or English ("jutro o 18", "in 2 hours", "2026-12-01 9:00";
/// a day without a time is 9:00 of it). `None` when it names no time ahead of `now`.
pub fn snooze_end(preset: &str, now: &Now) -> Option<DateTime> {
    let text = preset.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(fixed) = preset_end(text, now) {
        return Some(fixed);
    }
    // Words or digits, in either language (the parser reads both).
    let found = parse_natural_date(text, now, Weekday::Monday, UiLocale::Polish)?;
    let end = match found.spec.time {
        Some(time) => found.spec.date.to_datetime(time),
        None => morning_of(found.spec.date),
    };
    (end > now.datetime).then_some(end)
}

/// A thread settles by itself (T3 Code: after `days` of inactivity, default 7; 0 never) when its
/// last activity is at least `days` before `now`, it is not settled, archived or `auto-settle:
/// never`, and nothing holds it (`busy`: a turn runs, it asks, a message is queued, a
/// sub-conversation will wake it, it is shown).
pub fn settles_from_inactivity(
    state: &State,
    facts: &Facts,
    last_activity: Option<DateTime>,
    now: DateTime,
    days: i64,
    busy: bool,
) -> bool {
    let Some(last) = last_activity else {
        return false;
    };
    if days <= 0 || busy || facts.archived || state.settled.is_some() || state.never_auto_settle {
        return false;
    }
    at_or_before(add_days(last, days), now)
}

/// What a thread's pull request is, as far as settling and cleaning up go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequest {
    None,
    Open,
    Merged,
    Closed,
}

/// gitcli's pull request state ("open", "draft", "merged", "closed"; "" none).
pub fn pull_request_of(state: &str) -> PullRequest {
    match brulion_util::unicode::to_lower(state.trim()).as_str() {
        "open" | "draft" => PullRequest::Open,
        "merged" => PullRequest::Merged,
        "closed" => PullRequest::Closed,
        _ => PullRequest::None,
    }
}

/// A thread settles by itself when its pull request was merged or closed (T3 Code's second
/// rule), unless it is settled, archived, `auto-settle: never` or held (`busy`).
pub fn settles_from_pull_request(
    state: &State,
    facts: &Facts,
    pr: PullRequest,
    busy: bool,
) -> bool {
    matches!(pr, PullRequest::Merged | PullRequest::Closed)
        && !busy
        && !facts.archived
        && state.settled.is_none()
        && !state.never_auto_settle
}

/// When a settled thread's worktree is removed by itself: never, once its pull request is
/// merged, or also `days` after it settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cleanup {
    #[default]
    Never,
    Merged,
    Days(i64),
}

/// The setting's value read: "never", "merged", or the days ("7", "30", as `QString::toInt`
/// reads them); anything else never.
pub fn cleanup_of(setting: &str) -> Cleanup {
    if setting == "merged" {
        return Cleanup::Merged;
    }
    match brulion_qt::string_to_i32(setting) {
        Some(days) if days > 0 => Cleanup::Days(i64::from(days)),
        _ => Cleanup::Never,
    }
}

/// The worktree of a settled thread goes (`git worktree remove`, without --force) when the
/// cleanup says so, it has no uncommitted change (`changes` 0 — untracked files count; -1: the
/// check failed), and no thread that is not settled works in it (`others_active`).
pub fn removes_worktree(
    state: &State,
    pr: PullRequest,
    cleanup: Cleanup,
    now: DateTime,
    changes: i64,
    others_active: bool,
) -> bool {
    let Some(settled) = state.settled else {
        return false;
    };
    if cleanup == Cleanup::Never || changes != 0 || others_active {
        return false;
    }
    if pr == PullRequest::Merged {
        return true;
    }
    matches!(cleanup, Cleanup::Days(days) if at_or_before(add_days(settled, days), now))
}

/// A worktree untouched for `days` (0: never) goes whatever its threads: `last_activity` (its
/// threads' newest message) that long before `now`, no uncommitted change, no turn running in it.
pub fn removes_idle_worktree(
    last_activity: Option<DateTime>,
    days: i64,
    now: DateTime,
    changes: i64,
    running: bool,
) -> bool {
    days > 0
        && changes == 0
        && !running
        && last_activity.is_some_and(|last| at_or_before(add_days(last, days), now))
}
