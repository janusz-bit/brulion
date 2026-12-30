//! Habit schedule parsing (PL/EN/DE), formatting, and calendar due-day calculations.

use brulion_plugin_sdk::brulion::{self, ApiResult};
use brulion_plugin_sdk::{Value, json};

use crate::dates::{
    add_months, add_years, civil, days_in_month, from_civil, months_between, weekday_of,
};
use crate::i18n::{is_ascii_space, plural, simplify, ui_language};

pub const MAX_INTERVAL: i64 = 999;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleKind {
    Days,
    Weekdays,
    MonthDay,
    Times,
}

impl ScheduleKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Days => "days",
            Self::Weekdays => "weekdays",
            Self::MonthDay => "monthDay",
            Self::Times => "times",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Week,
    Month,
    Year,
}

impl Period {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    pub fn max_days(self) -> i64 {
        match self {
            Self::Week => 7,
            Self::Month => 31,
            Self::Year => 366,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    pub kind: ScheduleKind,
    pub interval: i64,
    pub weekdays: Vec<i64>,
    /// 0 = the month's last day.
    pub month_day: i64,
    pub times: i64,
    pub period: Period,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            kind: ScheduleKind::Days,
            interval: 1,
            weekdays: Vec::new(),
            month_day: 0,
            times: 1,
            period: Period::Week,
        }
    }
}

fn count_word(word: &str) -> Option<i64> {
    match word {
        "raz" | "jeden" | "jednego" | "once" | "one" | "ein" | "eins" | "einmal" => Some(1),
        "dwa" | "twice" | "two" | "zwei" | "zweimal" => Some(2),
        "trzy" | "thrice" | "three" | "drei" | "dreimal" => Some(3),
        "cztery" | "four" | "vier" | "viermal" => Some(4),
        "piec" | "five" | "funf" | "funfmal" => Some(5),
        "szesc" | "six" | "sechs" | "sechsmal" => Some(6),
        "siedem" | "seven" | "sieben" | "siebenmal" => Some(7),
        _ => None,
    }
}

fn period_word(word: &str) -> Option<Period> {
    match word {
        "tydzien" | "tygodniu" | "tygodnie" | "tygodni" | "tydz" | "tyg" | "week" | "weeks"
        | "wk" | "woche" | "wochen" => Some(Period::Week),
        "miesiac" | "miesiacu" | "miesiace" | "miesiecy" | "mies" | "month" | "months" | "mo"
        | "monat" | "monate" | "monaten" => Some(Period::Month),
        "rok" | "roku" | "lata" | "lat" | "year" | "years" | "yr" | "jahr" | "jahre" | "jahren" => {
            Some(Period::Year)
        }
        _ => None,
    }
}

/// A count written as a number or a word ("3", "trzy", "raz", "twice"); `None` when invalid/overflow.
fn count_of(word: &str) -> Option<i64> {
    if !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit()) {
        word.parse::<i64>().ok()
    } else {
        count_word(word)
    }
}

/// The units and separators of "N razy w tygodniu", in the order they are tried.
const UNITS: &[&str] = &[
    "x", "×", "razy", "raz", "times", "time", "dni", "dzien", "days", "day", "-mal", "mal", "tage",
    "tag",
];
const SEPARATORS: &[&str] = &[
    "w", "na", "a", "an", "per", "every", "each", "in", "in a", "in an", "pro", "im", "in der",
    "je", "alle",
];

fn skip_spaces(s: &str, mut p: usize) -> usize {
    let bytes = s.as_bytes();
    while p < bytes.len() && is_ascii_space(bytes[p]) {
        p += 1;
    }
    p
}

fn is_lower_ascii_word(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase())
}

fn after_separator(s: &str, p: usize) -> Option<(Option<&str>, &str)> {
    let p = skip_spaces(s, p);
    let rest = &s[p..];
    let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digit_len > 0 {
        let digits = &rest[..digit_len];
        let q = skip_spaces(s, p + digit_len);
        let word = &s[q..];
        if is_lower_ascii_word(word) {
            return Some((Some(digits), word));
        }
    }
    if is_lower_ascii_word(rest) {
        return Some((None, rest));
    }
    None
}

fn separated(s: &str, p: usize) -> Option<(Option<&str>, &str)> {
    let p = skip_spaces(s, p);
    let rest = &s[p..];
    if rest.starts_with('/')
        && let Some(res) = after_separator(s, p + 1)
    {
        return Some(res);
    }
    for &sep in SEPARATORS {
        if rest.starts_with(sep) {
            let after = p + sep.len();
            if let Some(&next) = s.as_bytes().get(after)
                && (is_ascii_space(next) || next.is_ascii_digit())
                && let Some(res) = after_separator(s, after)
            {
                return Some(res);
            }
        }
    }
    None
}

/// The rest of a "times" schedule from byte offset `at` (after the count):
/// `unit? sep (count)? period`.
fn times_rest(s: &str, at: usize) -> Option<(Option<&str>, &str)> {
    let p = skip_spaces(s, at);
    let rest = &s[p..];
    for &unit in UNITS {
        if rest.starts_with(unit)
            && let Some(res) = separated(s, p + unit.len())
        {
            return Some(res);
        }
    }
    separated(s, p)
}

/// "3 razy w tygodniu", "3x/tydz", "raz na 2 tygodnie", "twice a month", "3 days a week",
/// "3-mal pro Woche", "einmal im Monat", "3-mal in 2 Wochen".
fn parse_times(folded: &str) -> Option<Schedule> {
    let mut candidates: Vec<&str> = Vec::new();
    let digit_len = folded.bytes().take_while(u8::is_ascii_digit).count();
    if digit_len > 0 {
        candidates.push(&folded[..digit_len]);
    } else {
        let word_len = folded.bytes().take_while(u8::is_ascii_lowercase).count();
        for n in (1..=word_len).rev() {
            candidates.push(&folded[..n]);
        }
    }
    for count in candidates {
        if let Some((interval_opt, period_str)) = times_rest(folded, count.len()) {
            let times = count_of(count)?;
            let period = period_word(period_str)?;
            if times < 1 {
                return None;
            }
            let n = if let Some(interval_str) = interval_opt {
                let parsed = interval_str.parse::<i64>().ok()?;
                if !(1..=MAX_INTERVAL).contains(&parsed) {
                    return None;
                }
                parsed
            } else {
                1
            };
            if times > period.max_days() * n {
                return None;
            }
            return Some(Schedule {
                kind: ScheduleKind::Times,
                times,
                period,
                interval: n,
                ..Schedule::default()
            });
        }
    }
    None
}

/// A recurrence rule (`brulion.parseRecurrence`) as a habit's schedule.
fn from_rule(rule: &Value) -> Option<Schedule> {
    let interval = rule.get("interval").and_then(Value::as_i64).unwrap_or(1);
    if !(1..=MAX_INTERVAL).contains(&interval) {
        return None;
    }
    let every = rule.get("every").and_then(Value::as_str)?;
    let workdays = rule
        .get("workdays")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let last_day = rule
        .get("lastDay")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let month_day = rule.get("monthDay").and_then(Value::as_i64);
    let weekdays_opt: Option<Vec<i64>> = rule
        .get("weekdays")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_i64).collect());

    match every {
        "day" => {
            if workdays {
                if interval != 1 {
                    return None; // every 2nd business day: no habit schedule
                }
                Some(Schedule {
                    kind: ScheduleKind::Weekdays,
                    weekdays: vec![1, 2, 3, 4, 5],
                    ..Schedule::default()
                })
            } else {
                Some(Schedule {
                    kind: ScheduleKind::Days,
                    interval,
                    ..Schedule::default()
                })
            }
        }
        "week" => {
            if weekdays_opt.is_some() || workdays {
                Some(Schedule {
                    kind: ScheduleKind::Weekdays,
                    interval,
                    weekdays: weekdays_opt.unwrap_or_else(|| vec![1, 2, 3, 4, 5]),
                    ..Schedule::default()
                })
            } else {
                Some(Schedule {
                    kind: ScheduleKind::Times,
                    interval,
                    period: Period::Week,
                    ..Schedule::default()
                })
            }
        }
        "month" => {
            if last_day || month_day.is_some() {
                Some(Schedule {
                    kind: ScheduleKind::MonthDay,
                    interval,
                    month_day: if last_day { 0 } else { month_day.unwrap_or(0) },
                    ..Schedule::default()
                })
            } else {
                Some(Schedule {
                    kind: ScheduleKind::Times,
                    interval,
                    period: Period::Month,
                    ..Schedule::default()
                })
            }
        }
        "year" => Some(Schedule {
            kind: ScheduleKind::Times,
            interval,
            period: Period::Year,
            ..Schedule::default()
        }),
        _ => None,
    }
}

fn strip_when_done_suffix(folded: &str) -> &str {
    for suffix in [" when done", " po wykonaniu", " nach erledigung"] {
        if let Some(rest) = folded.strip_suffix(suffix) {
            return rest.trim_end();
        }
    }
    folded
}

/// A habit's schedule, the value of its `habit::` property; `None` when not understood.
pub fn parse_schedule(text: &str) -> ApiResult<Option<Schedule>> {
    let raw_folded = brulion::fold(text)?;
    // A sentence's full stop is no part of a count or a weekday list ("co miesiąc 15." keeps its
    // own: the recurrence parser reads the text as written).
    let trimmed_folded = simplify(raw_folded.trim_end_matches('.'));
    let folded = strip_when_done_suffix(&trimmed_folded);
    if folded.is_empty() || matches!(folded, "tak" | "yes" | "true") {
        return Ok(Some(Schedule::default()));
    }
    if let Some(times) = parse_times(folded) {
        return Ok(Some(times));
    }
    if let Some(weekdays) = brulion::parse_weekdays(folded)?
        && !weekdays.is_empty()
    {
        return Ok(Some(Schedule {
            kind: ScheduleKind::Weekdays,
            weekdays,
            ..Schedule::default()
        }));
    }
    if let Some(rule) = brulion::parse_recurrence(text)? {
        return Ok(from_rule(&rule));
    }
    let trimmed = text.trim();
    let without_dot = trimmed.trim_end_matches('.');
    if without_dot != trimmed
        && let Some(rule) = brulion::parse_recurrence(without_dot)?
    {
        return Ok(from_rule(&rule));
    }
    Ok(None)
}

/// "3 razy w tygodniu", "twice a month", "5 razy na 2 tygodnie", "3-mal pro Woche".
fn format_times(s: &Schedule, lang: &str) -> String {
    match lang {
        "pl" => {
            let count = if s.times == 1 {
                "raz".to_string()
            } else {
                format!("{} razy", s.times)
            };
            if s.interval == 1 {
                let where_str = match s.period {
                    Period::Week => " w tygodniu",
                    Period::Month => " w miesiącu",
                    Period::Year => " w roku",
                };
                return format!("{count}{where_str}");
            }
            let forms: &[&str] = match s.period {
                Period::Week => &["%d tydzień", "%d tygodnie", "%d tygodni"],
                Period::Month => &["%d miesiąc", "%d miesiące", "%d miesięcy"],
                Period::Year => &["%d rok", "%d lata", "%d lat"],
            };
            format!("{count} na {}", plural(s.interval, forms))
        }
        "de" => {
            let count = match s.times {
                1 => "einmal".to_string(),
                2 => "zweimal".to_string(),
                n => format!("{n}-mal"),
            };
            if s.interval == 1 {
                let where_str = match s.period {
                    Period::Week => " pro Woche",
                    Period::Month => " pro Monat",
                    Period::Year => " pro Jahr",
                };
                return format!("{count}{where_str}");
            }
            let unit = match s.period {
                Period::Week => "Wochen",
                Period::Month => "Monaten",
                Period::Year => "Jahren",
            };
            format!("{count} in {} {unit}", s.interval)
        }
        _ => {
            let count = match s.times {
                1 => "once".to_string(),
                2 => "twice".to_string(),
                n => format!("{n} times"),
            };
            if s.interval == 1 {
                format!("{count} a {}", s.period.as_str())
            } else {
                format!("{count} every {} {}s", s.interval, s.period.as_str())
            }
        }
    }
}

/// Short weekday name in `lang` (`"pl"` | `"de"` | `"en"`), matching `brulion-dates::names`.
fn short_weekday_in(day: i64, lang: &str) -> &'static str {
    const PL: [&str; 7] = ["pn", "wt", "śr", "czw", "pt", "sob", "nd"];
    const DE: [&str; 7] = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let table = match lang {
        "pl" => &PL,
        "de" => &DE,
        _ => &EN,
    };
    table
        .get((day - 1).clamp(0, 6) as usize)
        .copied()
        .unwrap_or("")
}

/// The schedule as words in `lang` (`"pl"` | `"de"` | `"en"`); `parse_schedule` reads them back.
pub fn format_schedule_in(s: &Schedule, lang: &str) -> ApiResult<String> {
    match s.kind {
        ScheduleKind::Days => brulion::format_recurrence(
            &json!({ "every": "day", "interval": s.interval }),
            Some(lang),
        ),
        ScheduleKind::Weekdays => {
            if s.interval == 1 && s.weekdays == [1, 2, 3, 4, 5] {
                return Ok(match lang {
                    "pl" => "w dni robocze",
                    "de" => "werktags",
                    _ => "every weekday",
                }
                .to_string());
            }
            if s.interval == 1 {
                let mut names = Vec::with_capacity(s.weekdays.len());
                for &d in &s.weekdays {
                    names.push(short_weekday_in(d, lang));
                }
                return Ok(names.join(", "));
            }
            brulion::format_recurrence(
                &json!({ "every": "week", "interval": s.interval, "weekdays": s.weekdays }),
                Some(lang),
            )
        }
        ScheduleKind::MonthDay => {
            if s.month_day == 0 {
                brulion::format_recurrence(
                    &json!({ "every": "month", "interval": s.interval, "lastDay": true }),
                    Some(lang),
                )
            } else {
                brulion::format_recurrence(
                    &json!({ "every": "month", "interval": s.interval, "monthDay": s.month_day }),
                    Some(lang),
                )
            }
        }
        ScheduleKind::Times => {
            if s.times == 1 && s.interval > 1 {
                brulion::format_recurrence(
                    &json!({ "every": s.period.as_str(), "interval": s.interval }),
                    Some(lang),
                )
            } else {
                Ok(format_times(s, lang))
            }
        }
    }
}

/// The schedule as words in the interface's language; `parse_schedule` reads them back.
pub fn format_schedule(s: &Schedule) -> ApiResult<String> {
    format_schedule_in(s, ui_language())
}

pub fn schedule_json(s: &Schedule) -> ApiResult<Value> {
    Ok(json!({
        "kind": s.kind.as_str(),
        "interval": s.interval,
        "weekdays": s.weekdays,
        "monthDay": s.month_day,
        "times": s.times,
        "period": s.period.as_str(),
        "words": format_schedule(s)?,
    }))
}

/// The first day of the period holding day `n`.
pub fn period_start(period: Period, n: i64, week_start: i64) -> i64 {
    match period {
        Period::Week => n - (weekday_of(n) - week_start + 7).rem_euclid(7),
        Period::Month => {
            let (y, m, _) = civil(n);
            from_civil(y, m, 1)
        }
        Period::Year => {
            let (y, _, _) = civil(n);
            from_civil(y, 1, 1)
        }
    }
}

/// Is day `n` a due day of a days / weekdays / month-day schedule starting on `start`?
pub fn is_scheduled(s: &Schedule, start: i64, n: i64, week_start: i64) -> bool {
    if n < start {
        return false;
    }
    let interval = s.interval.max(1);
    match s.kind {
        ScheduleKind::Days => (n - start).rem_euclid(interval) == 0,
        ScheduleKind::Weekdays => {
            if !s.weekdays.contains(&weekday_of(n)) {
                return false;
            }
            let weeks = (period_start(Period::Week, n, week_start)
                - period_start(Period::Week, start, week_start))
            .div_euclid(7);
            weeks.rem_euclid(interval) == 0
        }
        ScheduleKind::MonthDay => {
            if months_between(start, n).rem_euclid(interval) != 0 {
                return false;
            }
            let (y, m, d) = civil(n);
            let last = days_in_month(y, m);
            let target = if s.month_day <= 0 {
                last
            } else {
                s.month_day.min(last)
            };
            d == target
        }
        ScheduleKind::Times => false,
    }
}

pub fn add_periods(period: Period, n: i64, k: i64) -> i64 {
    match period {
        Period::Week => n + 7 * k,
        Period::Month => add_months(n, k),
        Period::Year => add_years(n, k),
    }
}

pub fn periods_between(period: Period, a: i64, b: i64) -> i64 {
    match period {
        Period::Week => (b - a).div_euclid(7),
        Period::Month => months_between(a, b),
        Period::Year => {
            let (ya, _, _) = civil(a);
            let (yb, _, _) = civil(b);
            yb - ya
        }
    }
}

/// The block of `interval` periods holding `day`, for a times habit anchored at `start`.
pub fn block_of(s: &Schedule, start: i64, day: i64, week_start: i64) -> (i64, i64) {
    let interval = s.interval.max(1);
    let anchor = period_start(s.period, start, week_start);
    let n = periods_between(s.period, anchor, period_start(s.period, day, week_start));
    let index = n.div_euclid(interval); // floor: a day before the anchor belongs to an earlier block
    let first = add_periods(s.period, anchor, index * interval);
    (first, add_periods(s.period, first, interval) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: i64 = 1;
    const SUN: i64 = 7;

    fn d(y: i64, m: i64, day: i64) -> i64 {
        from_civil(y, m, day)
    }

    fn times(times: i64, period: Period, interval: i64) -> Schedule {
        Schedule {
            kind: ScheduleKind::Times,
            times,
            period,
            interval,
            ..Schedule::default()
        }
    }

    /// What the host's `brulion.fold` does to these labels: lower case, Polish and German letters
    /// without diacritics.
    fn fold(s: &str) -> String {
        s.to_lowercase()
            .chars()
            .map(|c| match c {
                'ą' => 'a',
                'ć' => 'c',
                'ę' => 'e',
                'ł' => 'l',
                'ń' => 'n',
                'ó' => 'o',
                'ś' => 's',
                'ź' | 'ż' => 'z',
                'ü' => 'u',
                'ö' => 'o',
                'ä' => 'a',
                other => other,
            })
            .collect()
    }

    #[test]
    fn parse_times_reads_polish_english_and_german_counts() {
        let cases = [
            ("3 razy w tygodniu", times(3, Period::Week, 1)),
            ("3x/tydz", times(3, Period::Week, 1)),
            ("3 x w tyg", times(3, Period::Week, 1)),
            ("raz w miesiacu", times(1, Period::Month, 1)),
            ("raz na 2 tygodnie", times(1, Period::Week, 2)),
            ("5 razy na 2 tygodnie", times(5, Period::Week, 2)),
            ("dwa razy w roku", times(2, Period::Year, 1)),
            ("piec razy w miesiacu", times(5, Period::Month, 1)),
            ("szesc dni w tygodniu", times(6, Period::Week, 1)),
            ("twice a month", times(2, Period::Month, 1)),
            ("3 days a week", times(3, Period::Week, 1)),
            ("once every 3 months", times(1, Period::Month, 3)),
            ("4 times per year", times(4, Period::Year, 1)),
            ("3-mal pro woche", times(3, Period::Week, 1)),
            ("einmal im monat", times(1, Period::Month, 1)),
            ("3-mal in 2 wochen", times(3, Period::Week, 2)),
            ("zweimal pro jahr", times(2, Period::Year, 1)),
            ("7 razy w tygodniu", times(7, Period::Week, 1)),
            ("14 razy na 2 tygodnie", times(14, Period::Week, 2)),
            ("31 razy w miesiacu", times(31, Period::Month, 1)),
            ("1 raz na 999 lat", times(1, Period::Year, 999)),
        ];
        for (text, want) in cases {
            assert_eq!(parse_times(text), Some(want), "{text:?}");
        }
    }

    #[test]
    fn parse_times_rejects_malformed_and_impossible_counts() {
        for text in [
            "",
            "razy w tygodniu",
            "0 razy w tygodniu",
            "8 razy w tygodniu",
            "15 razy na 2 tygodnie",
            "32 razy w miesiacu",
            "367 razy w roku",
            "3 razy na 0 tygodni",
            "3 razy na 1000 tygodni",
            "99999999999999999999 razy w tygodniu",
            "3 razy na 99999999999999999999 tygodni",
            "3 razy w dniu",
            "3 razy w",
            "3 razy",
            "3",
            "trzy",
            "codziennie",
            "co 2 dni",
            "pon, sr, pt",
            "3 razy w tygodniu!",
            "osiem razy w tygodniu",
            "3 razy w tygodniu ąę",
        ] {
            assert_eq!(parse_times(text), None, "{text:?}");
        }
    }

    #[test]
    fn polish_labels_with_diacritics_read_back_after_folding() {
        let cases = [
            (times(1, Period::Week, 1), "raz w tygodniu"),
            (times(3, Period::Month, 1), "3 razy w miesiącu"),
            (times(2, Period::Week, 2), "2 razy na 2 tygodnie"),
            (times(5, Period::Week, 5), "5 razy na 5 tygodni"),
            (times(1, Period::Month, 1), "raz w miesiącu"),
            (times(4, Period::Month, 2), "4 razy na 2 miesiące"),
            (times(4, Period::Month, 12), "4 razy na 12 miesięcy"),
            (times(2, Period::Year, 22), "2 razy na 22 lata"),
            (times(2, Period::Year, 1), "2 razy w roku"),
        ];
        for (s, label) in cases {
            assert_eq!(format_times(&s, "pl"), label);
            assert_eq!(parse_times(&fold(label)), Some(s.clone()), "{label:?}");
        }
        for s in [
            times(1, Period::Week, 1),
            times(2, Period::Month, 1),
            times(3, Period::Year, 1),
            times(6, Period::Week, 3),
            times(2, Period::Month, 4),
        ] {
            for lang in ["pl", "en", "de", "xx"] {
                let label = format_times(&s, lang);
                assert_eq!(
                    parse_times(&fold(&label)),
                    Some(s.clone()),
                    "{lang}: {label:?}"
                );
            }
        }
        assert_eq!(
            format_times(&times(2, Period::Week, 1), "de"),
            "zweimal pro Woche"
        );
        assert_eq!(
            format_times(&times(3, Period::Month, 2), "de"),
            "3-mal in 2 Monaten"
        );
        assert_eq!(
            format_times(&times(3, Period::Year, 2), "en"),
            "3 times every 2 years"
        );
        assert_eq!(fold("Ćwiczę źrebię żółć ŁÓDŹ"), "cwicze zrebie zolc lodz");
    }

    #[test]
    fn from_rule_maps_recurrence_rules() {
        let weekdays = |list: Vec<i64>, interval| Schedule {
            kind: ScheduleKind::Weekdays,
            interval,
            weekdays: list,
            ..Schedule::default()
        };
        let month_day = |day, interval| Schedule {
            kind: ScheduleKind::MonthDay,
            interval,
            month_day: day,
            ..Schedule::default()
        };
        let cases = [
            (json!({ "every": "day" }), Some(Schedule::default())),
            (
                json!({ "every": "day", "interval": 3 }),
                Some(Schedule {
                    interval: 3,
                    ..Schedule::default()
                }),
            ),
            (
                json!({ "every": "day", "workdays": true }),
                Some(weekdays(vec![1, 2, 3, 4, 5], 1)),
            ),
            (
                json!({ "every": "day", "workdays": true, "interval": 2 }),
                None,
            ),
            (json!({ "every": "day", "interval": 0 }), None),
            (json!({ "every": "day", "interval": -1 }), None),
            (json!({ "every": "day", "interval": 1000 }), None),
            (
                json!({ "every": "day", "interval": 999 }),
                Some(Schedule {
                    interval: 999,
                    ..Schedule::default()
                }),
            ),
            (
                json!({ "every": "week", "weekdays": [1, 3, 5] }),
                Some(weekdays(vec![1, 3, 5], 1)),
            ),
            (
                json!({ "every": "week", "weekdays": [2, "x", 4] }),
                Some(weekdays(vec![2, 4], 1)),
            ),
            (
                json!({ "every": "week", "interval": 2, "workdays": true }),
                Some(weekdays(vec![1, 2, 3, 4, 5], 2)),
            ),
            (
                json!({ "every": "week", "interval": 2 }),
                Some(times(1, Period::Week, 2)),
            ),
            (
                json!({ "every": "month", "monthDay": 15 }),
                Some(month_day(15, 1)),
            ),
            (
                json!({ "every": "month", "lastDay": true, "monthDay": 15 }),
                Some(month_day(0, 1)),
            ),
            (
                json!({ "every": "month", "interval": 3 }),
                Some(times(1, Period::Month, 3)),
            ),
            (json!({ "every": "year" }), Some(times(1, Period::Year, 1))),
            (json!({ "every": "hour" }), None),
            (json!({ "interval": 2 }), None),
            (json!({ "every": 7 }), None),
            (json!(null), None),
        ];
        for (rule, want) in cases {
            assert_eq!(from_rule(&rule), want, "{rule}");
        }
    }

    #[test]
    fn period_start_follows_the_week_start() {
        let wednesday = d(2026, 3, 4);
        let sunday = d(2026, 3, 8);
        let monday = d(2026, 3, 9);
        assert_eq!(period_start(Period::Week, wednesday, MON), d(2026, 3, 2));
        assert_eq!(period_start(Period::Week, wednesday, SUN), d(2026, 3, 1));
        assert_eq!(period_start(Period::Week, sunday, MON), d(2026, 3, 2));
        assert_eq!(period_start(Period::Week, sunday, SUN), sunday);
        assert_eq!(period_start(Period::Week, monday, MON), monday);
        assert_eq!(period_start(Period::Week, monday, SUN), sunday);
        assert_eq!(period_start(Period::Week, wednesday, 6), d(2026, 2, 28)); // Saturday
        assert_eq!(
            period_start(Period::Month, d(2028, 2, 29), MON),
            d(2028, 2, 1)
        );
        assert_eq!(
            period_start(Period::Year, d(2028, 2, 29), MON),
            d(2028, 1, 1)
        );
        // before 1970
        assert_eq!(
            period_start(Period::Week, d(1969, 12, 31), MON),
            d(1969, 12, 29)
        );
        assert_eq!(
            period_start(Period::Month, d(1969, 12, 31), MON),
            d(1969, 12, 1)
        );
    }

    #[test]
    fn block_of_week_month_and_year_blocks() {
        // weeks
        let s = times(2, Period::Week, 1);
        assert_eq!(
            block_of(&s, d(2026, 3, 4), d(2026, 3, 8), MON),
            (d(2026, 3, 2), d(2026, 3, 8))
        );
        assert_eq!(
            block_of(&s, d(2026, 3, 4), d(2026, 3, 8), SUN),
            (d(2026, 3, 8), d(2026, 3, 14))
        );
        // every 2 weeks from Wednesday 03-04: Mon 03-02..Sun 03-15, then 03-16..03-29
        let s = times(3, Period::Week, 2);
        assert_eq!(
            block_of(&s, d(2026, 3, 4), d(2026, 3, 15), MON),
            (d(2026, 3, 2), d(2026, 3, 15))
        );
        assert_eq!(
            block_of(&s, d(2026, 3, 4), d(2026, 3, 16), MON),
            (d(2026, 3, 16), d(2026, 3, 29))
        );
        // Sunday weeks: Sun 03-01..Sat 03-14
        assert_eq!(
            block_of(&s, d(2026, 3, 4), d(2026, 3, 14), SUN),
            (d(2026, 3, 1), d(2026, 3, 14))
        );
        // a day before the anchor belongs to an earlier block (floor, not truncation)
        assert_eq!(
            block_of(&s, d(2026, 3, 4), d(2026, 3, 1), MON),
            (d(2026, 2, 16), d(2026, 3, 1))
        );

        // months across a leap and a non-leap February
        let s = times(1, Period::Month, 1);
        let start = d(2028, 1, 10);
        assert_eq!(
            block_of(&s, start, d(2028, 2, 28), MON),
            (d(2028, 2, 1), d(2028, 2, 29))
        );
        assert_eq!(
            block_of(&s, start, d(2028, 2, 29), MON),
            (d(2028, 2, 1), d(2028, 2, 29))
        );
        assert_eq!(
            block_of(&s, start, d(2028, 3, 1), MON),
            (d(2028, 3, 1), d(2028, 3, 31))
        );
        let start = d(2026, 1, 10);
        assert_eq!(
            block_of(&s, start, d(2026, 2, 28), MON),
            (d(2026, 2, 1), d(2026, 2, 28))
        );
        assert_eq!(
            block_of(&s, start, d(2026, 3, 1), MON),
            (d(2026, 3, 1), d(2026, 3, 31))
        );
        // two-month blocks from 31 January 2028
        let s = times(1, Period::Month, 2);
        let start = d(2028, 1, 31);
        assert_eq!(
            block_of(&s, start, d(2028, 2, 29), MON),
            (d(2028, 1, 1), d(2028, 2, 29))
        );
        assert_eq!(
            block_of(&s, start, d(2028, 3, 1), MON),
            (d(2028, 3, 1), d(2028, 4, 30))
        );
        assert_eq!(
            block_of(&s, start, d(2027, 12, 31), MON),
            (d(2027, 11, 1), d(2027, 12, 31))
        );
        // years: 2028 has 366 days
        let s = times(1, Period::Year, 1);
        assert_eq!(
            block_of(&s, d(2028, 2, 29), d(2028, 12, 31), MON),
            (d(2028, 1, 1), d(2028, 12, 31))
        );
        let s = times(1, Period::Year, 2);
        assert_eq!(
            block_of(&s, d(2028, 2, 29), d(2029, 3, 1), MON),
            (d(2028, 1, 1), d(2029, 12, 31))
        );
        // interval 0 is read as 1
        let s = times(1, Period::Week, 0);
        assert_eq!(
            block_of(&s, d(2026, 3, 4), d(2026, 3, 4), MON),
            (d(2026, 3, 2), d(2026, 3, 8))
        );
    }

    #[test]
    fn is_scheduled_due_days() {
        let start = d(2026, 3, 2); // Monday
        let every3 = Schedule {
            interval: 3,
            ..Schedule::default()
        };
        assert!(!is_scheduled(&every3, start, start - 3, MON)); // before the start
        assert!(is_scheduled(&every3, start, start, MON));
        assert!(!is_scheduled(&every3, start, start + 1, MON));
        assert!(!is_scheduled(&every3, start, start + 2, MON));
        assert!(is_scheduled(&every3, start, start + 3, MON));
        let zero = Schedule {
            interval: 0,
            ..Schedule::default()
        };
        assert!(is_scheduled(&zero, start, start + 1, MON)); // interval 0 is read as 1

        // the 31st falls back to a shorter month's last day; every 2 months from January
        let s = Schedule {
            kind: ScheduleKind::MonthDay,
            month_day: 31,
            interval: 2,
            ..Schedule::default()
        };
        let jan = d(2028, 1, 1);
        assert!(is_scheduled(&s, jan, d(2028, 1, 31), MON));
        assert!(!is_scheduled(&s, jan, d(2028, 2, 29), MON)); // odd month
        assert!(is_scheduled(&s, jan, d(2028, 3, 31), MON));
        assert!(!is_scheduled(&s, jan, d(2028, 4, 30), MON));
        let s = Schedule { interval: 1, ..s };
        assert!(is_scheduled(&s, jan, d(2028, 2, 29), MON));
        assert!(!is_scheduled(&s, jan, d(2028, 2, 28), MON));
        assert!(!is_scheduled(&s, jan, d(2026, 2, 28), MON)); // before the start
        assert!(is_scheduled(&s, d(2026, 1, 1), d(2026, 2, 28), MON));
        assert!(is_scheduled(&s, jan, d(2028, 4, 30), MON));

        // weekdays every other week depend on where weeks start
        let s = Schedule {
            kind: ScheduleKind::Weekdays,
            weekdays: vec![7],
            interval: 2,
            ..Schedule::default()
        };
        for (day, monday_weeks, sunday_weeks) in [
            (d(2026, 3, 8), true, false),
            (d(2026, 3, 15), false, true),
            (d(2026, 3, 22), true, false),
            (d(2026, 3, 9), false, false), // a Monday
        ] {
            assert_eq!(is_scheduled(&s, start, day, MON), monday_weeks, "{day}");
            assert_eq!(is_scheduled(&s, start, day, SUN), sunday_weeks, "{day}");
        }
        assert!(!is_scheduled(&times(1, Period::Week, 1), start, start, MON));
    }

    #[test]
    fn periods_add_and_count() {
        assert_eq!(add_periods(Period::Week, 10, -2), -4);
        assert_eq!(
            add_periods(Period::Month, d(2028, 1, 31), 1),
            d(2028, 2, 29)
        );
        assert_eq!(
            add_periods(Period::Month, d(2026, 1, 31), 1),
            d(2026, 2, 28)
        );
        assert_eq!(add_periods(Period::Year, d(2028, 2, 29), 1), d(2029, 2, 28));
        assert_eq!(add_periods(Period::Year, d(2028, 2, 29), 4), d(2032, 2, 29));
        assert_eq!(periods_between(Period::Week, 0, 13), 1);
        assert_eq!(periods_between(Period::Week, 0, -1), -1);
        assert_eq!(
            periods_between(Period::Month, d(2028, 1, 31), d(2028, 3, 1)),
            2
        );
        assert_eq!(
            periods_between(Period::Year, d(2028, 12, 31), d(2029, 1, 1)),
            1
        );
        assert_eq!(Period::Month.max_days(), 31);
        assert_eq!(Period::Year.max_days(), 366);
        assert_eq!(ScheduleKind::MonthDay.as_str(), "monthDay");
    }

    #[test]
    fn strips_when_done_suffixes() {
        assert_eq!(
            strip_when_done_suffix("3 times a week when done"),
            "3 times a week"
        );
        assert_eq!(
            strip_when_done_suffix("co miesiac 15. po wykonaniu"),
            "co miesiac 15."
        );
        assert_eq!(
            strip_when_done_suffix("5-mal in 2 wochen nach erledigung"),
            "5-mal in 2 wochen"
        );
        assert_eq!(strip_when_done_suffix("every day"), "every day");
    }
}
