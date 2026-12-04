//! Date expressions of the query language (`dates/expr.h`, docs/SYNTAX.md §10): `due:today`,
//! `due:<=+7d`, `done:this-week`, `due:overdue`, … The comparison operator is the query module's;
//! this resolves the expression itself.

use std::sync::OnceLock;

use fancy_regex::Regex;
use jiff::civil::{Date, Weekday};

use brulion_text::{fold_key, unicode_regex};

use crate::calendar::{
    add_days, add_months, add_years, end_of_month, is_supported_date, make_date, parse_iso_date,
    sanitize_week_start, start_of_month, start_of_week,
};

/// An inclusive range of local dates (`from == to` for a single day).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DateRange {
    pub from: Date,
    pub to: Date,
}

impl DateRange {
    pub fn contains(&self, date: Date) -> bool {
        date >= self.from && date <= self.to
    }
}

/// Keywords that are not ranges: `overdue` (open tasks due before today), `none` (no date),
/// `any` (any date).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpecialDate {
    Overdue,
    None,
    Any,
}

/// A resolved date expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateExpr {
    Range(DateRange),
    Special(SpecialDate),
}

#[derive(Clone, Copy)]
enum Period {
    Week,
    Month,
    Year,
}

#[derive(Clone, Copy)]
enum OffsetUnit {
    Day,
    Week,
    Month,
    Year,
}

fn keyword(word: &str) -> Option<SpecialDate> {
    Some(match word {
        "overdue" | "zalegle" | "zalegly" | "przeterminowane" => SpecialDate::Overdue,
        "none" | "brak" | "bez" => SpecialDate::None,
        "any" | "dowolna" | "dowolny" | "dowolne" | "jakakolwiek" | "kazda" => SpecialDate::Any,
        _ => return None,
    })
}

fn day_word(word: &str) -> Option<i64> {
    Some(match word {
        "today" | "dzis" | "dzisiaj" => 0,
        "tomorrow" | "jutro" => 1,
        "yesterday" | "wczoraj" => -1,
        "pojutrze" => 2,
        "przedwczoraj" => -2,
        _ => return None,
    })
}

/// The period shift of a "which" word: this = 0, next = +1, last = -1.
fn which_word(word: &str) -> Option<i64> {
    Some(match word {
        "this" | "current" | "ten" | "ta" | "biezacy" | "biezaca" | "obecny" => 0,
        "next" | "nastepny" | "nastepna" | "przyszly" | "przyszla" | "kolejny" => 1,
        "last" | "previous" | "prev" | "zeszly" | "zeszla" | "poprzedni" | "poprzednia"
        | "ubiegly" | "ostatni" => -1,
        _ => return None,
    })
}

fn period_word(word: &str) -> Option<Period> {
    Some(match word {
        "week" | "tydzien" | "tygodnia" | "tyg" => Period::Week,
        "month" | "miesiac" | "miesiaca" | "mies" => Period::Month,
        "year" | "rok" | "roku" => Period::Year,
        _ => return None,
    })
}

fn offset_unit(word: &str) -> Option<OffsetUnit> {
    Some(match word {
        "d" | "day" | "days" | "dzien" | "dni" => OffsetUnit::Day,
        "w" | "t" | "week" | "weeks" | "tyg" | "tydzien" | "tygodnie" | "tygodni" => {
            OffsetUnit::Week
        }
        "m" | "month" | "months" | "mies" | "miesiac" | "miesiace" | "miesiecy" => {
            OffsetUnit::Month
        }
        "y" | "r" | "year" | "years" | "rok" | "lata" | "lat" => OffsetUnit::Year,
        _ => return None,
    })
}

fn single(date: Option<Date>) -> Option<DateRange> {
    date.filter(|&d| is_supported_date(d))
        .map(|d| DateRange { from: d, to: d })
}

/// The range of the week, month or year containing `today`, shifted by `shift` periods.
fn period_range(period: Period, shift: i64, today: Date, week_start: Weekday) -> Option<DateRange> {
    let range = match period {
        Period::Week => {
            let from = add_days(start_of_week(today, week_start)?, 7 * shift)?;
            DateRange {
                from,
                to: add_days(from, 6)?,
            }
        }
        Period::Month => {
            let from = add_months(start_of_month(today), shift)?;
            DateRange {
                from,
                to: end_of_month(from),
            }
        }
        Period::Year => {
            let year = i64::from(today.year()) + shift;
            DateRange {
                from: make_date(year, 1, 1)?,
                to: make_date(year, 12, 31)?,
            }
        }
    };
    (is_supported_date(range.from) && is_supported_date(range.to)).then_some(range)
}

/// "+7d", "-2w", "+1m", "3d" (the sign optional with a unit), "+7" (days), "+3-dni".
fn parse_offset(s: &str, today: Date) -> Option<DateRange> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| unicode_regex(r"^([+-]?)([0-9]+)-?([a-z]*)\z"));
    let m = re.captures(s).ok()??;
    let sign = m.get(1).map_or("", |g| g.as_str());
    let unit_word = m.get(3).map_or("", |g| g.as_str());
    if sign.is_empty() && unit_word.is_empty() {
        return None; // a bare number is not a date
    }
    let unit = if unit_word.is_empty() {
        OffsetUnit::Day
    } else {
        offset_unit(unit_word)?
    };
    let mut n: i64 = m.get(2)?.as_str().parse().ok()?;
    // Anything beyond ~10 000 years cannot land in the supported range.
    if n > 4_000_000 {
        return None;
    }
    if sign == "-" {
        n = -n;
    }
    single(match unit {
        OffsetUnit::Day => add_days(today, n),
        OffsetUnit::Week => add_days(today, 7 * n),
        OffsetUnit::Month => add_months(today, n),
        OffsetUnit::Year => add_years(today, n),
    })
}

/// "this-week", "next-month", "ten-tydzien", "przyszly-miesiac", "week" (= this week).
fn parse_period(s: &str, today: Date, week_start: Weekday) -> Option<DateRange> {
    let parts: Vec<&str> = s.split('-').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [one] => period_range(period_word(one)?, 0, today, week_start),
        // Both word orders: "this-week" and Polish "tydzien-ten" / "tydzien-nastepny".
        [a, b] => {
            let which = which_word(if which_word(a).is_some() { a } else { b })?;
            let period = period_word(if period_word(b).is_some() { b } else { a })?;
            period_range(period, which, today, week_start)
        }
        _ => None,
    }
}

/// Trimmed, with every run of whitespace or '_' replaced by '-' ("this week" → "this-week").
fn normalize_expr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_run = false;
    for c in s.trim().chars() {
        let sep = c.is_whitespace() || c == '_';
        if sep && !in_run {
            out.push('-');
        } else if !sep {
            out.push(c);
        }
        in_run = sep;
    }
    out
}

/// One side of an expression, before normalize_expr().
fn resolve_single(side: &str, today: Date, week_start: Weekday) -> Option<DateRange> {
    static ISO: OnceLock<Regex> = OnceLock::new();
    let s = normalize_expr(side);
    if let Some(days) = day_word(&s) {
        return single(add_days(today, days));
    }
    // "2026-10-15", also a date-time ("2026-10-15t09:00", or "-" where a space was) → its date.
    let iso = ISO.get_or_init(|| {
        unicode_regex(r"^([0-9]{4}-[0-9]{2}-[0-9]{2})(?:[t-][0-9]{1,2}:[0-9]{2})?\z")
    });
    if let Ok(Some(m)) = iso.captures(&s) {
        return single(parse_iso_date(m.get(1)?.as_str()));
    }
    parse_offset(&s, today).or_else(|| parse_period(&s, today, week_start))
}

/// A query date expression resolved relative to `today`:
/// * `today`, `tomorrow`, `yesterday` (also `dziś`, `dzisiaj`, `jutro`, `wczoraj`, `pojutrze`,
///   `przedwczoraj`) → that day;
/// * `YYYY-MM-DD` (or a date-time, whose date is used) → that day;
/// * `+7d`, `-2w`, `+1m`, `+1y`, `7d`, `+7` (days), Polish units (`+2t`, `+1r`, `+3 dni`) → the
///   day at that offset;
/// * `this-week`, `next-month`, `last-year`, `week`/`month`/`year` (= this) and Polish
///   `ten-tydzień`, `następny-tydzień`, `zeszły-tydzień`, … → the whole period (weeks per
///   `week_start`);
/// * `A..B` → from the start of A to the end of B (`today..+7d`);
/// * `overdue`/`zaległe`, `none`/`brak`, `any`/`dowolna` → the keyword.
///
/// Case- and diacritic-insensitive; `_` or spaces may replace `-`. None when not understood or
/// when the range would leave years 1–9999.
pub fn resolve_date_expr(expr: &str, today: Date, week_start: Weekday) -> Option<DateExpr> {
    let folded = fold_key(expr);
    let folded = folded.trim();
    if folded.is_empty() {
        return None;
    }
    // A plain split and trim (a regex like \s*\.\.\s* would backtrack on long whitespace).
    let sides: Vec<&str> = folded.split("..").collect();
    if sides.len() > 2 {
        return None;
    }
    if sides.len() == 1
        && let Some(k) = keyword(&normalize_expr(folded))
    {
        return Some(DateExpr::Special(k));
    }
    if !is_supported_date(today) {
        return None;
    }
    let start = sanitize_week_start(i64::from(week_start.to_monday_one_offset()));
    // "A..B" runs from the start of A to the end of B (swapped when A starts after B ends).
    let a = resolve_single(sides[0], today, start)?;
    let b = if sides.len() == 2 {
        resolve_single(sides[1], today, start)?
    } else {
        a
    };
    Some(DateExpr::Range(if a.from <= b.to {
        DateRange {
            from: a.from,
            to: b.to,
        }
    } else {
        DateRange {
            from: b.from,
            to: a.to,
        }
    }))
}
