//! Date expressions of the query language (`dates/expr.h`, docs/SYNTAX.md §10): `due:today`,
//! `due:<=+7d`, `done:this-week`, `due:overdue`, … The comparison operator is the query module's;
//! this resolves the expression itself.

use std::sync::OnceLock;

use fancy_regex::Regex;
use jiff::civil::{Date, Weekday};

use brulion_text::{fold_key, unicode_regex};

use crate::calendar::{
    add_days, add_months, add_years, day_of_week, end_of_month, is_supported_date, make_date,
    parse_iso_date, sanitize_week_start, start_of_month, start_of_week,
};
use crate::vocabulary::{ALL_LANGS, lookup_weekday};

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

// Every table below reads folded words (`brulion_text::fold_key`: lower case, no diacritics) in
// English, Polish and German. German umlauts therefore arrive as their bare vowel ("überfällig" →
// "uberfallig"), and the tables also list ASCII transliterations ("ueberfaellig", "naechste", …).

fn keyword(word: &str) -> Option<SpecialDate> {
    Some(match word {
        "overdue" | "zalegle" | "zalegly" | "przeterminowane" | "uberfallig" | "ueberfaellig"
        | "uberfaellig" | "ueberfallig" | "uberfallige" | "ueberfaellige" | "uberfaellige"
        | "ueberfallige" | "verspatet" | "verspaetet" => SpecialDate::Overdue,
        "none" | "brak" | "bez" | "keine" | "kein" | "keines" | "keiner" | "ohne" => {
            SpecialDate::None
        }
        "any" | "dowolna" | "dowolny" | "dowolne" | "jakakolwiek" | "kazda" | "beliebig"
        | "beliebige" | "beliebiges" | "beliebiger" | "vorhanden" | "jedes" | "jede" | "jeder"
        | "irgendein" | "irgendeine" | "irgendeins" | "irgendeines" => SpecialDate::Any,
        _ => return None,
    })
}

fn day_word(word: &str) -> Option<i64> {
    Some(match word {
        "today" | "dzis" | "dzisiaj" | "heute" => 0,
        "tomorrow" | "jutro" | "morgen" => 1,
        "yesterday" | "wczoraj" | "gestern" => -1,
        "pojutrze" | "ubermorgen" | "uebermorgen" => 2,
        "przedwczoraj" | "vorgestern" => -2,
        _ => return None,
    })
}

/// The period shift of a "which" word: this = 0, next = +1, last = -1.
fn which_word(word: &str) -> Option<i64> {
    Some(match word {
        "this" | "current" | "ten" | "ta" | "te" | "biezacy" | "biezaca" | "obecny" | "obecna"
        | "diese" | "dieser" | "dieses" | "diesen" | "diesem" | "aktuelle" | "aktueller"
        | "aktuelles" | "aktuellen" | "aktuellem" | "laufende" | "laufender" | "laufendes"
        | "laufenden" | "laufendem" => 0,
        "next" | "nastepny" | "nastepna" | "przyszly" | "przyszla" | "kolejny" | "kolejna"
        | "nachste" | "nachster" | "nachstes" | "nachsten" | "nachstem" | "naechste"
        | "naechster" | "naechstes" | "naechsten" | "naechstem" | "kommende" | "kommender"
        | "kommendes" | "kommenden" | "kommendem" | "folgende" | "folgender" | "folgendes"
        | "folgenden" | "folgendem" => 1,
        "last" | "previous" | "prev" | "zeszly" | "zeszla" | "poprzedni" | "poprzednia"
        | "ubiegly" | "ubiegla" | "ostatni" | "ostatnia" | "letzte" | "letzter" | "letztes"
        | "letzten" | "letztem" | "vorige" | "voriger" | "voriges" | "vorigen" | "vorigem"
        | "vergangene" | "vergangener" | "vergangenes" | "vergangenen" | "vergangenem"
        | "vorherige" | "vorheriger" | "vorheriges" | "vorherigen" | "vorherigem" => -1,
        _ => return None,
    })
}

fn period_word(word: &str) -> Option<Period> {
    Some(match word {
        "week" | "tydzien" | "tygodnia" | "tyg" | "woche" => Period::Week,
        "month" | "miesiac" | "miesiaca" | "mies" | "monat" | "monats" => Period::Month,
        "year" | "rok" | "roku" | "jahr" | "jahres" | "jahrs" => Period::Year,
        _ => return None,
    })
}

fn compound_period(word: &str) -> Option<(Period, i64)> {
    Some(match word {
        "vorwoche" => (Period::Week, -1),
        "vormonat" => (Period::Month, -1),
        "vorjahr" => (Period::Year, -1),
        _ => return None,
    })
}

// Note: `"t"` is Polish `tydzień` (Week) and stays Week; German days use `"d"`, `"tag"`, `"tage"`,
// or `"tagen"`.
fn offset_unit(word: &str) -> Option<OffsetUnit> {
    Some(match word {
        "d" | "day" | "days" | "dzien" | "dni" | "tag" | "tage" | "tagen" => OffsetUnit::Day,
        "w" | "t" | "week" | "weeks" | "tyg" | "tydzien" | "tygodnie" | "tygodni" | "woche"
        | "wochen" => OffsetUnit::Week,
        "m" | "month" | "months" | "mies" | "miesiac" | "miesiace" | "miesiecy" | "monat"
        | "monate" | "monaten" => OffsetUnit::Month,
        "y" | "r" | "j" | "year" | "years" | "rok" | "lata" | "lat" | "jahr" | "jahre"
        | "jahren" => OffsetUnit::Year,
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

/// "this-week", "next-month", "ten-tydzien", "przyszly-miesiac", "diese-woche", "nächsten-monat",
/// "vorwoche", "week" (= this week).
fn parse_period(s: &str, today: Date, week_start: Weekday) -> Option<DateRange> {
    let parts: Vec<&str> = s.split('-').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [one] => {
            if let Some((period, shift)) = compound_period(one) {
                return period_range(period, shift, today, week_start);
            }
            period_range(period_word(one)?, 0, today, week_start)
        }
        // Both word orders: "this-week" and Polish "tydzien-ten" / "tydzien-nastepny".
        [a, b] => {
            let which = which_word(if which_word(a).is_some() { a } else { b })?;
            let period = period_word(if period_word(b).is_some() { b } else { a })?;
            period_range(period, which, today, week_start)
        }
        _ => None,
    }
}

/// Full singular weekday names (no plurals or short abbreviations like "do"/"so"/"pt" that would
/// collide with ordinary text in property filters).
fn weekday_word(word: &str) -> Option<i32> {
    lookup_weekday(word, ALL_LANGS)
        .filter(|w| !w.abbr && !w.plural)
        .map(|w| w.day)
}

fn is_coming_word(word: &str) -> bool {
    matches!(
        word,
        "coming" | "kommende" | "kommender" | "kommendes" | "kommenden" | "kommendem"
    )
}

/// "montag", "friday", "piątek", "diesen-mittwoch", "nächsten-freitag", "letzten-dienstag".
/// Matches `natural_matchers::weekday_date`: bare = next strictly after today; `this` / `diese*` /
/// `kommende*` = today or upcoming; `next` / `nächste*` / `przyszły` = that day in next week;
/// `last` / `letzte*` / `zeszły` = previous strictly before today.
fn parse_weekday(s: &str, today: Date, week_start: Weekday) -> Option<DateRange> {
    let parts: Vec<&str> = s.split('-').filter(|p| !p.is_empty()).collect();
    let dow = day_of_week(today);
    let (day, shift) = match parts.as_slice() {
        [one] => (weekday_word(one)?, None),
        [a, b] => {
            if let Some(day) = weekday_word(b) {
                (day, Some(*a))
            } else {
                (weekday_word(a)?, Some(*b))
            }
        }
        _ => return None,
    };
    let date = match shift {
        None => {
            let ahead = (day - dow + 7) % 7;
            add_days(today, i64::from(if ahead == 0 { 7 } else { ahead }))
        }
        Some(modifier) if is_coming_word(modifier) => {
            add_days(today, i64::from((day - dow + 7) % 7))
        }
        Some(modifier) => match which_word(modifier)? {
            0 => add_days(today, i64::from((day - dow + 7) % 7)),
            1 => {
                let start = i32::from(week_start.to_monday_one_offset());
                add_days(
                    start_of_week(today, week_start)?,
                    i64::from(7 + (day - start + 7) % 7),
                )
            }
            -1 => {
                let back = (dow - day + 7) % 7;
                add_days(today, -i64::from(if back == 0 { 7 } else { back }))
            }
            _ => return None,
        },
    };
    single(date)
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
    parse_offset(&s, today)
        .or_else(|| parse_period(&s, today, week_start))
        .or_else(|| parse_weekday(&s, today, week_start))
}

/// A query date expression resolved relative to `today`:
/// * `today`, `tomorrow`, `yesterday` (Polish `dziś`, `dzisiaj`, `jutro`, `wczoraj`, `pojutrze`,
///   `przedwczoraj`; German `heute`, `morgen`, `gestern`, `übermorgen`, `vorgestern`) → that day;
/// * full weekday names (`monday`…`sunday`, `poniedziałek`…`niedziela`, `montag`…`sonntag`,
///   `sonnabend`, optionally with `this`/`next`/`last`, `ten`/`przyszły`/`zeszły`,
///   `diese*`/`nächste*`/`letzte*`/`kommende*`) → that day;
/// * `YYYY-MM-DD` (or a date-time, whose date is used) → that day;
/// * `+7d`, `-2w`, `+1m`, `+1y`, `7d`, `+7` (days), Polish units (`+2t`, `+1r`, `+3 dni`) and
///   German units (`+3tage`, `-2wochen`, `+1monat`, `+1j`, `+2jahre`; `+2t` stays Polish weeks) →
///   the day at that offset;
/// * `this-week`, `next-month`, `last-year`, `week`/`month`/`year` (= this), Polish
///   `ten-tydzień`, `następny-tydzień`, `zeszły-tydzień`, … and German `diese-woche`,
///   `nächste-woche`, `letzte-woche`, `dieser-monat`, `nächsten-monat`, `dieses-jahr`, `vorwoche`,
///   `vormonat`, `vorjahr`, … → the whole period (weeks per `week_start`);
/// * `A..B` → from the start of A to the end of B (`today..+7d`, `heute..nächste-woche`);
/// * `overdue`/`zaległe`/`überfällig`, `none`/`brak`/`keine`/`ohne`,
///   `any`/`dowolna`/`beliebig`/`vorhanden` → the keyword.
///
/// Case- and diacritic-insensitive (German umlauts may also be written `ae`/`oe`/`ue`); `_` or
/// spaces may replace `-`. None when not understood or when the range would leave years 1–9999.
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
