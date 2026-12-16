//! Scheduled conversations of the AI chat — the Rust side of `src/core/schedule` (docs/UI.md
//! "Scheduled conversations"): when one runs — a rule written in words, Polish, English or German,
//! through Brulion's own date parsing —, the rule shown back in words, its next run, and the
//! schedules as the device keeps them (JSON).
//!
//! ```text
//! "codziennie o 7:30", "w poniedziałki o 9:00", "w dni robocze o 8"   Repeat (a rule and a time)
//! "every day at 7:30", "on mondays at 9am", "weekdays at 8"          Repeat
//! "täglich um 7:30", "montags um 9", "werktags um 8"                  Repeat (a German UI)
//! "co 3 godziny", "co pół godziny", "every 2 hours", "hourly"         Interval (at least 15 min)
//! "alle 3 Stunden", "stündlich", "jede halbe Stunde"                 Interval
//! "jutro o 8", "w piątek o 18", "2026-12-01 18:00", "tomorrow 8am"   Once (in the future)
//! (no rule: only its webhook starts it)                               None
//! ```
//!
//! Every time is local wall-clock time (as reminders: never through UTC). A run is due once the
//! wall clock reaches it: a time a spring-forward skips (02:30) runs at the first minute after the
//! gap, a time an autumn hour repeats runs once. An interval counts elapsed time from the last run
//! (in the zone the caller names). A run missed while the app was closed is due once at its next
//! start: the next run is always computed from the last one (or from when the schedule was set
//! up).
//!
//! # Differences from the C++
//!
//! * [`parse_when`] returns `Result<When, WhenError>` (the C++'s optional and out-parameter).
//! * [`When`] is an enum whose variants hold only their own fields; the C++'s invalid `QDate` /
//!   `DateSpec` of a schedule (never ran) is `None`.
//! * The local time zone is passed in ([`Now`], a `TimeZone` for [`next_run`]) instead of read
//!   from the system: the C++ uses `QDateTime`'s local time.
//! * JSON is `serde_json`: objects with their keys sorted and compact output, as Qt's
//!   `QJsonDocument` writes them.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::sync::OnceLock;

use fancy_regex::Regex;

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Map, Value, json};

use brulion_dates::{
    DateSpec, Freq, NaturalDate, Now, RecurrenceRule, UiLocale, Weekday, add_days,
    compare_date_specs, day_of_week, format_human, format_recurrence, make_time, normalize_rule,
    parse_clock_time, parse_date_spec, parse_natural_date, parse_recurrence, parse_weekday_list,
    polish_plural,
};
use brulion_text::{fold_key, unicode_regex};

/// The shortest interval accepted ("co 5 minut" is refused: TooOften).
pub const MIN_INTERVAL_MINUTES: i64 = 15;
/// The longest one (31 days).
pub const MAX_INTERVAL_MINUTES: i64 = 31 * 24 * 60;
/// The time of a rule or a day named without one ("codziennie", "jutro").
pub const DEFAULT_HOUR: i8 = 9;
/// The schedules a device keeps for one notebook (more are left out when read).
pub const MAX_SCHEDULES: usize = 50;
/// The longest title and prompt kept (in UTF-16 units, as the C++ counts them).
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_PROMPT_CHARS: usize = 20000;

/// When a scheduled conversation runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    /// A single run: the day and the time (local wall-clock).
    Once { date: Date, time: Time },
    /// The days of a rule (without "when done"), at a time of day.
    Repeat { rule: RecurrenceRule, time: Time },
    /// The minutes between runs (MIN_INTERVAL_MINUTES … MAX_INTERVAL_MINUTES).
    Interval { minutes: i64 },
    /// No time of its own: only its webhook (Schedule::hook) and Run now start it.
    None,
}

impl When {
    pub fn is_valid(&self) -> bool {
        match self {
            When::Once { .. } | When::None => true,
            When::Repeat { rule, .. } => !rule.when_done,
            When::Interval { minutes } => {
                (MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(minutes)
            }
        }
    }
}

/// Why [`parse_when`] understood nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WhenError {
    /// Nothing written.
    Empty,
    /// No rule, interval or date in it.
    NotUnderstood,
    /// An interval under MIN_INTERVAL_MINUTES (or over the longest).
    TooOften,
    /// A single time that has passed.
    Past,
    /// A rule "when done" ("po wykonaniu"): a conversation is never done.
    WhenDone,
}

/// "H:mm" ("7:30", "18:00").
fn clock(time: Time) -> String {
    format!("{}:{:02}", time.hour(), time.minute())
}

/// The text with its edges tidied: spaces simplified, a full stop at its end dropped.
fn tidy(text: &str) -> String {
    let out = brulion_qt::simplified(text);
    out.trim_end_matches(['.', '!']).trim().to_string()
}

/// An interval in minutes ("co 3 godziny", "every 30 minutes", "hourly", "alle 3 Stunden"):
/// Some(Ok(minutes)), Some(Err(())) for one out of range, None for none. `key` is folded.
fn interval_minutes(key: &str) -> Option<Result<i64, ()>> {
    static PATTERNS: OnceLock<[Regex; 4]> = OnceLock::new();
    // (PCRE without Unicode properties: `\s` and `\d` are ASCII; spelled out here.)
    const S: &str = r"[ \t\n\x0B\x0C\r]";
    let [counted, hour, half_hour, quarter] = PATTERNS.get_or_init(|| {
        [
            format!(
                r"^(?:co|every|each|alle|jede){S}+(?:([0-9]+){S}*)?(godzin[aey]?|godz\.?|hours?|hrs?|h|stunden?|std\.?|minut[aey]?|minutes?|minuten?|mins?|min\.?|m)\z"
            ),
            r"^(?:hourly|co godzine|stundlich|jede stunde)\z".to_string(),
            format!(r"^(?:co{S}+pol{S}+godziny|every{S}+half{S}+(?:an{S}+)?hour|(?:jede|alle){S}+halbe{S}+stunde)\z"),
            format!(
                r"^(?:co{S}+kwadrans|every{S}+quarter{S}+(?:of{S}+an{S}+)?(?:an{S}+)?hour|(?:jede|alle){S}+viertelstunden?)\z"
            ),
        ]
        .map(|p| unicode_regex(&p))
    });
    let is = |re: &Regex| re.is_match(key).unwrap_or(false);
    if is(hour) {
        return Some(Ok(60));
    }
    if is(half_hour) {
        return Some(Ok(30));
    }
    if is(quarter) {
        return Some(Ok(15));
    }
    let caps = counted.captures(key).ok().flatten()?;
    let count = match caps.get(1) {
        None => 1,
        Some(digits) => match digits.as_str().parse::<i64>() {
            Ok(n) => n,
            Err(_) => return Some(Err(())),
        },
    };
    if count <= 0 || count > MAX_INTERVAL_MINUTES {
        return Some(Err(()));
    }
    let unit = caps
        .get(2)
        .and_then(|u| u.as_str().chars().next())
        .unwrap_or('m');
    let minutes = if matches!(unit, 'g' | 'h' | 's') {
        count * 60
    } else {
        count
    };
    if !(MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(&minutes) {
        return Some(Err(()));
    }
    Some(Ok(minutes))
}

/// The phrase found covers all of `text` (but spaces around it).
fn whole(found: &NaturalDate, text: &str) -> bool {
    text[..found.start].trim().is_empty() && text[found.end()..].trim().is_empty()
}

fn floating(date: Date) -> Now {
    Now::floating(date.at(0, 0, 0, 0))
}

fn date(y: i16, m: i8, d: i8) -> Date {
    Date::new(y, m, d).unwrap_or(Date::MIN)
}

/// A rule of days ("codziennie", "w poniedziałki", "every monday", "weekdays"): Brulion's
/// recurrence rules, and English weekdays in the plural after "on" ("on mondays and fridays" —
/// "on monday" is a single day, as "w piątek" is).
fn rule(text: &str, locale: UiLocale) -> Option<RecurrenceRule> {
    // A day named once ("w piątek", "on monday") is a date, whatever the rules read in it.
    if let Some(found) =
        parse_natural_date(text, &floating(date(2001, 1, 1)), Weekday::Monday, locale)
        && whole(&found, text)
    {
        return None;
    }
    if let Some(r) = parse_recurrence(text) {
        return Some(r);
    }
    let key = brulion_qt::simplified(&fold_key(text));
    if matches!(
        key.as_str(),
        "weekdays" | "on weekdays" | "workdays" | "dni robocze"
    ) {
        return Some(RecurrenceRule {
            weekdays_only: true,
            ..RecurrenceRule::default()
        });
    }
    let rest = key.strip_prefix("on ")?;
    // `[a-z]s\b` without Unicode properties: a letter, an "s", then no ASCII word character.
    let b = rest.as_bytes();
    let plural = (0..b.len().saturating_sub(1)).any(|i| {
        b[i].is_ascii_lowercase()
            && b[i + 1] == b's'
            && b.get(i + 2)
                .is_none_or(|&c| !(c.is_ascii_alphanumeric() || c == b'_'))
    });
    let days = parse_weekday_list(rest);
    if days.is_empty() || !plural {
        return None;
    }
    Some(normalize_rule(&RecurrenceRule {
        weekdays: days,
        ..RecurrenceRule::new(Freq::Week, 1)
    }))
}

/// A time of day alone ("o 7:30", "at 9am", "rano"), no day named.
fn time_only(text: &str, locale: UiLocale) -> Option<Time> {
    // Read from two days: a phrase that names a day ("w piątek", "jutro") lands elsewhere than
    // the day itself in one of them. (A time of midnight is the next day's.)
    let mut time: Option<Time> = None;
    for day in [date(2001, 1, 1), date(2001, 6, 13)] {
        let found = parse_natural_date(text, &floating(day), Weekday::Monday, locale)?;
        if !whole(&found, text) {
            return None;
        }
        let t = found.spec.time?;
        let offset = brulion_dates::days_to(day, found.spec.date);
        if !(offset == 0 || (offset == 1 && t == Time::midnight())) {
            return None;
        }
        if time.is_some_and(|prev| prev != t) {
            return None;
        }
        time = Some(t);
    }
    time
}

/// Monthly rules without a day run on the day the schedule is set up (a run's day would let the
/// series drift).
fn anchored(mut r: RecurrenceRule, today: Date) -> RecurrenceRule {
    if r.freq == Freq::Month && r.month_day.is_none() && !r.last_day_of_month {
        r.month_day = Some(i64::from(today.day()));
    }
    normalize_rule(&r)
}

/// A Monday: the epoch of the workday count.
const MONDAY: Date = Date::constant(2001, 1, 1);

/// Workdays (Monday–Friday) from MONDAY up to `day` (not counting it); negative before it.
fn workdays_before(day: Date) -> i64 {
    let days = brulion_dates::days_to(MONDAY, day);
    days.div_euclid(7) * 5 + days.rem_euclid(7).min(5)
}

/// The first workday on or after `day`.
fn workday_from(day: Date) -> Option<Date> {
    match day_of_week(day) {
        6 => add_days(day, 2),
        7 => add_days(day, 1),
        _ => Some(day),
    }
}

/// `count` workdays after the workday `day`.
fn add_workdays(day: Date, count: i64) -> Option<Date> {
    let mut d = add_days(day, count / 5 * 7)?;
    for _ in 0..count % 5 {
        d = workday_from(add_days(d, 1)?)?;
    }
    Some(d)
}

/// Months from year 0 (a month's place, to count months between two days).
fn month_index(day: Date) -> i64 {
    i64::from(day.year()) * 12 + i64::from(day.month()) - 1
}

/// The day of a month (`index` as [`month_index`]): `month_day` clamped to its length, None for
/// the last day; None outside the supported years.
fn day_of_month(index: i64, month_day: Option<i64>) -> Option<Date> {
    let year = i16::try_from(index.div_euclid(12)).ok()?;
    let month = i8::try_from(index.rem_euclid(12) + 1).ok()?;
    let first = Date::new(year, month, 1).ok()?;
    let length = i64::from(first.days_in_month());
    let day = month_day.map_or(length, |d| d.clamp(1, length));
    let out = Date::new(year, month, i8::try_from(day).ok()?).ok()?;
    brulion_dates::is_supported_date(out).then_some(out)
}

/// The first day on or after `from` on which the rule's series has a run. The series counts its
/// interval from `anchor`, the day the schedule was set up (or its rule last changed), and a rule
/// that names no day keeps the anchor's: weekly on its weekday, yearly on its day of the year,
/// monthly on its day of the month. So a run on another day (a late one, a catch-up) never moves
/// the series.
fn first_run_day(rule: &RecurrenceRule, anchor: Date, from: Date) -> Option<Date> {
    let r = normalize_rule(rule);
    let n = r.interval.max(1);
    match r.freq {
        Freq::Day if r.weekdays_only => {
            let day = workday_from(from)?;
            let start = workday_from(anchor)?;
            let k = (workdays_before(day) - workdays_before(start)).rem_euclid(n);
            add_workdays(day, (n - k) % n)
        }
        Freq::Day => {
            let k = brulion_dates::days_to(anchor, from).rem_euclid(n);
            add_days(from, (n - k) % n)
        }
        Freq::Week => {
            let days: Vec<i64> = if !r.weekdays.is_empty() {
                r.weekdays.clone()
            } else if r.weekdays_only {
                vec![1, 2, 3, 4, 5]
            } else {
                vec![i64::from(day_of_week(anchor))]
            };
            let monday = |d: Date| add_days(d, 1 - i64::from(day_of_week(d)));
            let anchor_week = monday(anchor)?;
            let mut week = monday(from)?;
            let k = (brulion_dates::days_to(anchor_week, week) / 7).rem_euclid(n);
            if k != 0 {
                week = add_days(week, 7 * (n - k))?;
            }
            // In this (active) week, a day not before `from`; else the first of the next one.
            let earliest = brulion_dates::days_to(week, from).max(0) + 1;
            match days.iter().find(|&&d| d >= earliest) {
                Some(&d) => add_days(week, d - 1),
                None => add_days(week, 7 * n + days[0] - 1),
            }
            .filter(|&d| brulion_dates::is_supported_date(d))
        }
        Freq::Month => {
            let month_day = if r.last_day_of_month {
                None
            } else {
                Some(r.month_day.unwrap_or(i64::from(anchor.day())))
            };
            let mut index = month_index(from);
            let k = (index - month_index(anchor)).rem_euclid(n);
            if k != 0 {
                index += n - k;
            }
            let day = day_of_month(index, month_day)?;
            if day >= from {
                return Some(day);
            }
            day_of_month(index + n, month_day)
        }
        Freq::Year => {
            let on = |year: i64| -> Option<Date> {
                let index = year * 12 + i64::from(anchor.month()) - 1;
                day_of_month(index, Some(i64::from(anchor.day())))
            };
            let mut year = i64::from(from.year());
            let k = (year - i64::from(anchor.year())).rem_euclid(n);
            if k != 0 {
                year += n - k;
            }
            let day = on(year)?;
            if day >= from {
                return Some(day);
            }
            on(year + n)
        }
    }
}

/// The instants the wall clock reads `dt` in `zone`: (the earlier, the later); the same twice
/// but in the autumn's repeated hour.
fn instants(dt: DateTime, zone: &TimeZone) -> Option<(Timestamp, Timestamp)> {
    let ambiguous = zone.to_ambiguous_timestamp(dt);
    let a = ambiguous.earlier().ok()?;
    let b = ambiguous.later().ok()?;
    Some((a.min(b), a.max(b)))
}

/// An interval's run is due at `now` (in its zone) after the one at `last` (wall-clock): the
/// elapsed time is compared, not the wall clock. A wall-clock minute the autumn shows twice is
/// read from the clock: `now` reading earlier than `last` is the second copy of the hour, and
/// `last` is the latest copy not after `now`. So in the repeated hour a run is never due again
/// each minute, nor sooner than the interval after the last.
fn interval_due(last: &DateSpec, minutes: i64, now: &Now) -> Option<bool> {
    let zone = &now.time_zone;
    let last_dt = last.date.to_datetime(last.time.unwrap_or(Time::midnight()));
    let now_spec = wall_clock(now);
    let now_dt = now_spec.date.to_datetime(now_spec.time?);
    let (now_first, now_second) = instants(now_dt, zone)?;
    let now_at = if now_dt < last_dt {
        now_second
    } else {
        now_first
    };
    let (last_first, last_second) = instants(last_dt, zone)?;
    let last_at = if last_second <= now_at {
        last_second
    } else {
        last_first
    };
    let next = last_at
        .checked_add(SignedDuration::from_secs(minutes.checked_mul(60)?))
        .ok()?;
    Some(now_at >= next)
}

/// The wall-clock minute of `moment` (its local date and time, seconds dropped).
pub fn wall_clock(moment: &Now) -> DateSpec {
    let dt = moment.datetime;
    DateSpec::new(
        dt.date(),
        make_time(i64::from(dt.hour()), i64::from(dt.minute())),
    )
}

/// The rule written in `text` (any letter case, diacritics optional), relative to `now` (local
/// wall-clock: "jutro", "w piątek" and a bare time count from it).
pub fn parse_when(text: &str, now: &Now, locale: UiLocale) -> Result<When, WhenError> {
    let written = tidy(text);
    if written.is_empty() {
        return Err(WhenError::Empty);
    }
    let key = fold_key(&written);
    // An interval: "co 3 godziny", "every 30 minutes".
    match interval_minutes(&key) {
        Some(Ok(minutes)) => return Ok(When::Interval { minutes }),
        Some(Err(())) => return Err(WhenError::TooOften),
        None => {}
    }
    let today = now.date();
    let repeat = |r: RecurrenceRule, time: Time| -> Result<When, WhenError> {
        if r.when_done {
            return Err(WhenError::WhenDone);
        }
        Ok(When::Repeat {
            rule: anchored(r, today),
            time,
        })
    };
    let default_time = Time::constant(DEFAULT_HOUR, 0, 0, 0);
    // A rule of days alone ("codziennie": at DEFAULT_HOUR), or with a time before or after it.
    if let Some(r) = rule(&written, locale) {
        return repeat(r, default_time);
    }
    let words: Vec<&str> = written.split(' ').filter(|w| !w.is_empty()).collect();
    for k in 1..words.len() {
        let left = words[..k].join(" ");
        let right = words[k..].join(" ");
        if let Some(r) = rule(&left, locale)
            && let Some(time) = time_only(&right, locale)
        {
            return repeat(r, time);
        }
        if let Some(time) = time_only(&left, locale)
            && let Some(r) = rule(&right, locale)
        {
            return repeat(r, time);
        }
    }
    // Once: a day and a time ("jutro o 8"; a day alone at DEFAULT_HOUR).
    if let Some(found) = parse_natural_date(&written, now, Weekday::Monday, locale)
        && whole(&found, &written)
    {
        let time = found.spec.time.unwrap_or(default_time);
        if compare_date_specs(
            &DateSpec::new(found.spec.date, Some(time)),
            &wall_clock(now),
        )
        .is_le()
        {
            return Err(WhenError::Past);
        }
        return Ok(When::Once {
            date: found.spec.date,
            time,
        });
    }
    Err(WhenError::NotUnderstood)
}

/// How [`describe_when`] says a schedule in one language (`%1`: a number; `%1 %2`: a day and a
/// time).
struct WhenWords {
    hour: &'static str,
    hours: &'static str,
    minutes: &'static str,
    at: &'static str,
    once: &'static str,
    webhook: &'static str,
}

fn when_words(locale: UiLocale) -> WhenWords {
    match locale {
        UiLocale::Polish => WhenWords {
            hour: "co godzinę",
            hours: "co %1 %2",
            minutes: "co %1 %2",
            at: " o ",
            once: "jednorazowo: %1 o %2",
            webhook: "tylko przez webhook",
        },
        UiLocale::German => WhenWords {
            hour: "stündlich",
            hours: "alle %1 Stunden",
            minutes: "alle %1 Minuten",
            at: " um ",
            once: "einmalig: %1 um %2",
            webhook: "nur über seinen Webhook",
        },
        UiLocale::English => WhenWords {
            hour: "every hour",
            hours: "every %1 hours",
            minutes: "every %1 minutes",
            at: " at ",
            once: "once: %1 at %2",
            webhook: "only by its webhook",
        },
    }
}

fn arg2(pattern: &str, a: &str, b: &str) -> String {
    pattern.replace("%1", a).replace("%2", b)
}

/// "co 3 godziny", "every 90 minutes", "alle 3 Stunden" (Polish takes the plural's form).
fn describe_interval(minutes: i64, locale: UiLocale) -> String {
    let w = when_words(locale);
    let polish = locale == UiLocale::Polish;
    if minutes % 60 != 0 {
        let unit = if polish {
            polish_plural(minutes, "minutę", "minuty", "minut")
        } else {
            ""
        };
        return arg2(w.minutes, &minutes.to_string(), unit);
    }
    let h = minutes / 60;
    if h == 1 {
        return w.hour.to_string();
    }
    let unit = if polish {
        polish_plural(h, "godzinę", "godziny", "godzin")
    } else {
        ""
    };
    arg2(w.hours, &h.to_string(), unit)
}

/// The rule in words: "codziennie o 7:30", "co tydzień w poniedziałek o 9:00", "co 3 godziny",
/// "jednorazowo: jutro o 8:00" ("every day at 7:30", "every 3 hours", "once: tomorrow at 8:00");
/// `today` for the words of a single run's day ("jutro"; None: always its date).
pub fn describe_when(when: &When, locale: UiLocale, today: Option<Date>) -> String {
    let w = when_words(locale);
    match when {
        When::Interval { minutes } => describe_interval(*minutes, locale),
        When::Repeat { rule, time } => format_recurrence(rule, locale) + w.at + &clock(*time),
        When::Once { date, time } => arg2(
            w.once,
            &format_human(&DateSpec::day(*date), locale, today),
            &clock(*time),
        ),
        When::None => w.webhook.to_string(),
    }
}

/// The first run strictly after `after` (a wall-clock time: the last run, or when the schedule
/// was set up); None when there is none (a single run at or before `after`, an invalid rule). An
/// interval adds elapsed time in `zone`. A rule's series counts from `after`'s day: see
/// [`next_run_anchored`] for a series set up on another day.
pub fn next_run(when: &When, after: &DateSpec, zone: &TimeZone) -> Option<DateSpec> {
    next_run_anchored(when, after, after.date, zone)
}

/// [`next_run`] of a series set up on `anchor` (the day it was set up or its rule last changed):
/// a rule's interval counts from it and a rule that names no day keeps its day (weekly its
/// weekday, yearly its date, monthly its day), so a late or caught-up run never moves the series
/// nor brings a second run that day. An interval's `after` in the autumn's repeated hour is its
/// later copy (with no clock reading to tell them apart): successive next runs only move forward.
pub fn next_run_anchored(
    when: &When,
    after: &DateSpec,
    anchor: Date,
    zone: &TimeZone,
) -> Option<DateSpec> {
    if !when.is_valid() {
        return None;
    }
    let from_time = after.time.unwrap_or(Time::midnight());
    let from = DateSpec::new(after.date, Some(from_time));
    match when {
        When::Once { date, time } => {
            let at = DateSpec::new(*date, Some(*time));
            compare_date_specs(&at, &from).is_gt().then_some(at)
        }
        When::Interval { minutes } => {
            // Elapsed time: the zone knows the changes of the clock.
            let start = after.date.to_datetime(from_time);
            let elapsed = SignedDuration::from_secs(minutes.checked_mul(60)?);
            let at = zone
                .to_ambiguous_zoned_datetime(start)
                .later()
                .and_then(|z| z.checked_add(elapsed))
                .map(|z| z.datetime())
                .or_else(|_| start.checked_add(elapsed))
                .ok()?;
            Some(wall_clock(&Now::new(at, zone.clone())))
        }
        When::Repeat { rule, time } => {
            // Its time later today, when the series has a run today; else the series' next day.
            let mut day = first_run_day(rule, anchor, from.date)?;
            if day == from.date && *time <= from_time {
                day = first_run_day(rule, anchor, add_days(from.date, 1)?)?;
            }
            Some(DateSpec::new(day, Some(*time)))
        }
        When::None => None,
    }
}

/// The rule as kept: {kind: "once", at: "2026-11-23 08:00"} | {kind: "repeat", rule: "every day",
/// time: "07:30"} | {kind: "interval", minutes: 180} | {kind: "none"} (only by its webhook).
pub fn when_to_json(when: &When) -> Value {
    match when {
        When::Once { date, time } => {
            json!({"kind": "once", "at": DateSpec::new(*date, Some(*time)).to_string()})
        }
        When::Repeat { rule, time } => json!({
            "kind": "repeat",
            "rule": format_recurrence(rule, UiLocale::English),
            "time": format!("{:02}:{:02}", time.hour(), time.minute()),
        }),
        When::Interval { minutes } => json!({"kind": "interval", "minutes": minutes}),
        When::None => json!({"kind": "none"}),
    }
}

/// A date-time as kept ("2026-11-23 08:00"; a bare date or anything else is none).
fn spec_from(value: Option<&Value>) -> Option<DateSpec> {
    parse_date_spec(value.and_then(Value::as_str).unwrap_or("")).filter(DateSpec::has_time)
}

/// `QJsonValue::toInt(default)`: a JSON number that is an integer (a double with no fraction
/// within int's range), else the default.
fn json_int(value: Option<&Value>, default: i64) -> i64 {
    match value.and_then(Value::as_f64) {
        Some(f) if f.fract() == 0.0 && f >= f64::from(i32::MIN) && f <= f64::from(i32::MAX) => {
            f as i64
        }
        _ => default,
    }
}

/// A rule read back: None for a malformed one.
pub fn when_from_json(object: &Value) -> Option<When> {
    let get = |k: &str| object.get(k);
    let when = match get("kind").and_then(Value::as_str).unwrap_or("") {
        "once" => {
            let at = spec_from(get("at"))?;
            When::Once {
                date: at.date,
                time: at.time?,
            }
        }
        "repeat" => {
            let rule = parse_recurrence(get("rule").and_then(Value::as_str).unwrap_or(""))?;
            let time = parse_clock_time(get("time").and_then(Value::as_str).unwrap_or(""))?;
            When::Repeat { rule, time }
        }
        "interval" => When::Interval {
            minutes: json_int(get("minutes"), 0),
        },
        "none" => When::None,
        _ => return None,
    };
    when.is_valid().then_some(when)
}

/// A scheduled conversation as the device keeps it (per notebook, never in the notebook, which
/// syncs from anywhere: a synced file must not start agents). A rule [`When::None`] needs a
/// webhook (a schedule read back without one is left out).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    /// "s" and random hex digits, made by the app.
    pub id: String,
    /// Its name.
    pub title: String,
    /// The message sent each run.
    pub prompt: String,
    /// Who answers: "" the built-in assistant, "acp:<id>", an extension's.
    pub partner: String,
    /// The rule as written ("codziennie o 7:30").
    pub when_text: String,
    pub when: When,
    /// Each run continues one conversation (`conversation`) instead of starting a new one.
    pub continues: bool,
    /// The conversation it continues ("" none yet).
    pub conversation: String,
    pub enabled: bool,
    /// When it was set up (or its rule last changed).
    pub created: Option<DateSpec>,
    /// None: never ran.
    pub last_run: Option<DateSpec>,
    /// The conversation of its last run.
    pub last_conversation: String,
    /// Why its last run did not start ("" it did).
    pub last_error: String,
    /// Who set it up: "" the user, else an agent's (a client's) name.
    pub by: String,
    /// The conversation of the AI agent that set it up ("" the user's).
    pub parent: String,
    /// The secret of its webhook (43 base64url characters), "" none.
    pub hook: String,
    /// When its webhook last started a run (None: never). It does not move the timed rule.
    pub last_hook: Option<DateSpec>,
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule {
            id: String::new(),
            title: String::new(),
            prompt: String::new(),
            partner: String::new(),
            when_text: String::new(),
            when: When::None,
            continues: false,
            conversation: String::new(),
            enabled: true,
            created: None,
            last_run: None,
            last_conversation: String::new(),
            last_error: String::new(),
            by: String::new(),
            parent: String::new(),
            hook: String::new(),
            last_hook: None,
        }
    }
}

impl Schedule {
    /// The next run: after the last one, else after `created`; None when there is none (a single
    /// run done; switched off is not considered here).
    /// A rule's series counts from the day it was set up (`created`).
    pub fn next(&self, zone: &TimeZone) -> Option<DateSpec> {
        let after = self.last_run.as_ref().or(self.created.as_ref())?;
        let anchor = self.created.as_ref().unwrap_or(after).date;
        next_run_anchored(&self.when, after, anchor, zone)
    }

    /// It is on and its next run has come by `now` (wall-clock, in `now`'s zone; an interval
    /// compares the time elapsed since its last run, the autumn's repeated hour included).
    pub fn is_due(&self, now: &Now) -> bool {
        if !self.enabled {
            return false;
        }
        if let When::Interval { minutes } = self.when
            && self.when.is_valid()
            && let Some(last) = self.last_run.as_ref().or(self.created.as_ref())
            && let Some(due) = interval_due(last, minutes, now)
        {
            return due;
        }
        self.next(&now.time_zone)
            .is_some_and(|at| compare_date_specs(&at, &wall_clock(now)).is_le())
    }
}

/// The schedule as kept (keys sorted, as Qt's JSON objects).
pub fn schedule_to_json(s: &Schedule) -> Value {
    let spec = |d: &Option<DateSpec>| d.map(|d| d.to_string()).unwrap_or_default();
    let mut out = Map::new();
    out.insert("id".into(), s.id.clone().into());
    out.insert("title".into(), s.title.clone().into());
    out.insert("prompt".into(), s.prompt.clone().into());
    out.insert("partner".into(), s.partner.clone().into());
    out.insert("when".into(), s.when_text.clone().into());
    out.insert("rule".into(), when_to_json(&s.when));
    out.insert("continues".into(), s.continues.into());
    out.insert("enabled".into(), s.enabled.into());
    out.insert("created".into(), spec(&s.created).into());
    let mut put = |key: &str, value: String| {
        if !value.is_empty() {
            out.insert(key.into(), value.into());
        }
    };
    put("conversation", s.conversation.clone());
    put("lastRun", spec(&s.last_run));
    put("lastConversation", s.last_conversation.clone());
    put("lastError", s.last_error.clone());
    put("by", s.by.clone());
    put("parent", s.parent.clone());
    put("hook", s.hook.clone());
    put("lastHook", spec(&s.last_hook));
    Value::Object(out)
}

/// A schedule read back: None for a malformed one (no id, prompt or valid rule).
pub fn schedule_from_json(o: &Value) -> Option<Schedule> {
    let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let flag = |k: &str, default: bool| o.get(k).and_then(Value::as_bool).unwrap_or(default);
    static ID: OnceLock<Regex> = OnceLock::new();
    static HOOK: OnceLock<Regex> = OnceLock::new();
    let id_re = ID.get_or_init(|| unicode_regex(r"^[A-Za-z0-9_-]{1,64}\z"));
    let hook_re = HOOK.get_or_init(|| unicode_regex(r"^[A-Za-z0-9_-]{43}\z"));
    let id = text("id").trim().to_string();
    let prompt = brulion_qt::left(text("prompt").trim(), MAX_PROMPT_CHARS).to_owned();
    let when = when_from_json(o.get("rule").unwrap_or(&Value::Null));
    if !id_re.is_match(&id).unwrap_or(false) || prompt.is_empty() {
        return None;
    }
    let hook = text("hook");
    let s = Schedule {
        id,
        prompt,
        when: when?,
        title: brulion_qt::left(&brulion_qt::simplified(&text("title")), MAX_TITLE_CHARS)
            .to_owned(),
        partner: text("partner").trim().to_string(),
        when_text: brulion_qt::simplified(&text("when")),
        continues: flag("continues", false),
        conversation: text("conversation"),
        enabled: flag("enabled", true),
        created: spec_from(o.get("created")),
        last_run: spec_from(o.get("lastRun")),
        last_conversation: text("lastConversation"),
        last_error: text("lastError"),
        by: brulion_qt::left(&brulion_qt::simplified(&text("by")), 64).to_owned(),
        parent: text("parent"),
        // A webhook's secret of the right shape, else none.
        hook: if hook_re.is_match(&hook).unwrap_or(false) {
            hook
        } else {
            String::new()
        },
        last_hook: spec_from(o.get("lastHook")),
    };
    // (A rule with no time of its own runs only by its webhook: without one it never runs.)
    if s.created.is_none() || (s.when == When::None && s.hook.is_empty()) {
        return None;
    }
    Some(s)
}

/// The schedules kept as JSON (an array of [`schedule_to_json`]): malformed entries left out, ids
/// kept once, at most MAX_SCHEDULES; nothing for anything that is no array.
pub fn parse_schedules(json: &[u8]) -> Vec<Schedule> {
    let mut out = Vec::new();
    let Ok(Value::Array(rows)) = serde_json::from_slice::<Value>(json) else {
        return out;
    };
    let mut ids = HashSet::new();
    for row in &rows {
        if out.len() == MAX_SCHEDULES {
            break;
        }
        let Some(s) = schedule_from_json(row) else {
            continue;
        };
        if ids.insert(s.id.clone()) {
            out.push(s);
        }
    }
    out
}

/// The schedules as compact JSON (as Qt's `QJsonDocument::Compact`).
pub fn serialize_schedules(schedules: &[Schedule]) -> Vec<u8> {
    let array: Vec<Value> = schedules.iter().map(schedule_to_json).collect();
    serde_json::to_vec(&Value::Array(array)).unwrap_or_default()
}
