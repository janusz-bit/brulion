//! Weekly and monthly notes — the Rust side of `src/core/periodic` (docs/SYNTAX.md §1 "Weekly and
//! monthly notes"): pages next to the daily ones, one per ISO week and one per month, with their
//! own folder, file name format and template in the notebook's config. UI-free and without the
//! vault: the calendar arithmetic (ISO weeks: Monday first, week 1 holds the year's first
//! Thursday, so 2027-01-01 is in 2026-W53 and 2024-12-30 in 2025-W01), the file names both ways
//! and the phrases a user types ("ten tydzień", "next month", "2026-W45", "listopad 2026").
//!
//! File name formats (relative to the period's folder, without ".md"; a "/" makes subfolders):
//! * weekly — its own small format, as Qt has no week tokens: `yyyy` the ISO week-year, `yy` its
//!   last two digits, `ww` the ISO week with a leading zero, `w` without; text in single quotes is
//!   literal (`''` is a quote), other characters but letters are literal. Default `yyyy-'W'ww` →
//!   "2026-W45".
//! * monthly — a Qt date format ([`brulion_dates::qt_format`]) applied to the month's 1st, which
//!   must name the month alone: default `yyyy-MM` → "2026-11"; `MMMM yyyy` → "November 2026".
//!
//! Names are written with English month names (like the daily notes) and read back with English
//! or Polish ones; a name that does not format back to itself is no periodic note.
//!
//! # Differences from the C++
//!
//! * Dates are `jiff` dates and always valid: the C++'s invalid `QDate` is `None`.
//! * The notebook's settings come as [`PeriodicSettings`] (the six fields of `VaultConfig` this
//!   module reads) until the vault is ported.
//! * Monthly names are read by [`brulion_dates::qt_format::parse_date`] rather than Qt's parser;
//!   since a name must format back to itself, both accept the same names (pinned by the tests).

#![forbid(unsafe_code)]

use std::collections::HashSet;

use brulion_dates::qt_format::{
    self, QtLocale, eq_ignore_case, format_date, month_name, standalone_month_name,
};
use brulion_dates::{
    Date, NameForm, Now, UiLocale, Weekday, add_days, add_months, day_of_week, end_of_month,
    end_of_week, make_date, parse_iso_date, parse_natural_date, start_of_month, start_of_week,
};
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_util::unicode::{is_letter, to_upper};

/// A kind of periodic note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Period {
    Week,
    Month,
}

/// The notebook's settings of its weekly and monthly notes (`VaultConfig`'s fields).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeriodicSettings {
    pub weekly_folder: String,
    pub weekly_file_format: String,
    pub weekly_template: String,
    pub monthly_folder: String,
    pub monthly_file_format: String,
    pub monthly_template: String,
}

impl Default for PeriodicSettings {
    fn default() -> Self {
        PeriodicSettings {
            weekly_folder: "journals".into(),
            weekly_file_format: "yyyy-'W'ww".into(),
            weekly_template: "templates/weekly.md".into(),
            monthly_folder: "journals".into(),
            monthly_file_format: "yyyy-MM".into(),
            monthly_template: "templates/monthly.md".into(),
        }
    }
}

/// "week" / "month" (routes, the command line's JSON).
pub fn period_name(period: Period) -> &'static str {
    match period {
        Period::Week => "week",
        Period::Month => "month",
    }
}

/// "week", "weekly", "tydzień", "tygodniowa" … / "month", "monthly", "miesiąc" … (case- and
/// diacritic-insensitive); None otherwise.
pub fn parse_period_name(name: &str) -> Option<Period> {
    match fold_key(name.trim()).as_str() {
        "week" | "weekly" | "weeks" | "tydzien" | "tygodniowa" | "tygodniowy" | "tygodniowe"
        | "w" => Some(Period::Week),
        "month" | "monthly" | "months" | "miesiac" | "miesieczna" | "miesieczny" | "miesieczne"
        | "m" => Some(Period::Month),
        _ => None,
    }
}

/// An ISO week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct IsoWeek {
    /// The ISO week-year (not always the calendar year of the day).
    pub year: i32,
    /// 1–53.
    pub week: i32,
}

/// The ISO week of `date`.
pub fn iso_week(date: Date) -> IsoWeek {
    let iso = date.iso_week_date();
    IsoWeek {
        year: i32::from(iso.year()),
        week: i32::from(iso.week()),
    }
}

/// 52 or 53 (53 when the year starts or, in a leap year, ends on a Thursday); 0 outside 1–9999.
pub fn iso_weeks_in_year(year: i64) -> i32 {
    if !(1..=9999).contains(&year) {
        return 0;
    }
    // 28 December is always in the year's last week.
    make_date(year, 12, 28).map_or(0, |d| iso_week(d).week)
}

/// The Monday of ISO week `week` of week-year `year`; None when there is no such week.
pub fn iso_week_start(year: i64, week: i64) -> Option<Date> {
    if week < 1 || week > i64::from(iso_weeks_in_year(year)) {
        return None;
    }
    // 4 January is always in week 1.
    let jan4 = make_date(year, 1, 4)?;
    add_days(jan4, 1 - i64::from(day_of_week(jan4)) + 7 * (week - 1))
}

/// The first day of the period holding `date`: its ISO week's Monday, its month's 1st.
pub fn period_start(period: Period, date: Date) -> Option<Date> {
    match period {
        Period::Week => start_of_week(date, Weekday::Monday),
        Period::Month => Some(start_of_month(date)),
    }
}

/// The last day: the Sunday, the month's last day.
pub fn period_end(period: Period, date: Date) -> Option<Date> {
    match period {
        Period::Week => end_of_week(date, Weekday::Monday),
        Period::Month => Some(end_of_month(date)),
    }
}

/// The start of the period `count` periods after the one holding `date` (negative: before);
/// None outside years 1–9999.
pub fn shift_period(period: Period, date: Date, count: i64) -> Option<Date> {
    let start = period_start(period, date)?;
    let out = match period {
        Period::Week => add_days(start, 7 * count)?,
        Period::Month => add_months(start, count)?,
    };
    (1..=9999).contains(&out.year()).then_some(out)
}

/// The defaults of the notebook's config: "yyyy-'W'ww", "yyyy-MM".
pub fn default_file_format(period: Period) -> &'static str {
    match period {
        Period::Week => "yyyy-'W'ww",
        Period::Month => "yyyy-MM",
    }
}

// ---- Weekly file name formats ------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum WeekToken {
    Literal(String),
    Year4,
    Year2,
    Week2,
    Week1,
}

/// The tokens of a weekly format; None when it has a letter outside quotes that is no token, an
/// unclosed quote, or no year or week.
fn week_tokens(format: &str) -> Option<Vec<WeekToken>> {
    let chars: Vec<char> = format.chars().collect();
    let mut out: Vec<WeekToken> = Vec::new();
    let literal = |out: &mut Vec<WeekToken>, c: char| match out.last_mut() {
        Some(WeekToken::Literal(s)) => s.push(c),
        _ => out.push(WeekToken::Literal(c.to_string())),
    };
    let (mut year, mut week, mut quoted) = (false, false, false);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' && chars.get(i + 1) == Some(&'\'') {
            // '': a quote, quoted or not
            literal(&mut out, c);
            i += 2;
            continue;
        }
        if c == '\'' {
            quoted = !quoted;
        } else if quoted || !is_letter(c) {
            literal(&mut out, c);
        } else if c == 'y' || c == 'w' {
            let n = chars[i..].iter().take_while(|&&x| x == c).count();
            match (c, n) {
                ('y', 4) => out.push(WeekToken::Year4),
                ('y', 2) => out.push(WeekToken::Year2),
                ('w', 2) => out.push(WeekToken::Week2),
                ('w', 1) => out.push(WeekToken::Week1),
                _ => return None,
            }
            if c == 'y' {
                year = true;
            } else {
                week = true;
            }
            i += n;
            continue;
        } else {
            return None; // a letter that is no token
        }
        i += 1;
    }
    (!quoted && year && week).then_some(out)
}

fn format_week(tokens: &[WeekToken], w: IsoWeek) -> String {
    let mut out = String::new();
    for t in tokens {
        match t {
            WeekToken::Literal(s) => out.push_str(s),
            WeekToken::Year4 => out.push_str(&format!("{:04}", w.year)),
            WeekToken::Year2 => out.push_str(&format!("{:02}", w.year % 100)),
            WeekToken::Week2 => out.push_str(&format!("{:02}", w.week)),
            WeekToken::Week1 => out.push_str(&w.week.to_string()),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, Default)]
struct WeekFields {
    year4: Option<i64>,
    year2: Option<i64>,
    week: Option<i64>,
}

/// The C++'s anchored, case-insensitive `^…$` of the format (literals escaped, `(\d{4})`,
/// `(\d{2})`, `(\d{1,2})`), as a backtracking matcher; the last of repeated fields wins.
///
/// The search order is the regex's (a `w` tries two digits before one), but whether the tokens
/// from `index` on match the name from byte `at` on does not depend on the fields read so far, so
/// a state that failed once is never tried again: at most `tokens × name` states instead of
/// `2^w` tries for a format with `w` one-or-two-digit weeks.
fn match_week(name: &str, tokens: &[WeekToken]) -> Option<WeekFields> {
    match_week_from(
        name,
        0,
        tokens,
        0,
        WeekFields::default(),
        &mut HashSet::new(),
    )
}

fn match_week_from(
    name: &str,
    at: usize,
    tokens: &[WeekToken],
    index: usize,
    f: WeekFields,
    failed: &mut HashSet<(usize, usize)>,
) -> Option<WeekFields> {
    if failed.contains(&(index, at)) {
        return None;
    }
    let found = match_week_token(name, at, tokens, index, f, failed);
    if found.is_none() {
        failed.insert((index, at));
    }
    found
}

fn match_week_token(
    name: &str,
    at: usize,
    tokens: &[WeekToken],
    index: usize,
    f: WeekFields,
    failed: &mut HashSet<(usize, usize)>,
) -> Option<WeekFields> {
    let Some(token) = tokens.get(index) else {
        return (at == name.len()).then_some(f);
    };
    let digits = |n: usize| -> Option<i64> {
        let s = name.get(at..at + n)?;
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse().ok())
            .flatten()
    };
    let next = index + 1;
    match token {
        WeekToken::Literal(s) => {
            let len = qt_format_starts_with_ci(name.get(at..)?, s)?;
            match_week_from(name, at + len, tokens, next, f, failed)
        }
        WeekToken::Year4 => {
            let year4 = Some(digits(4)?);
            match_week_from(
                name,
                at + 4,
                tokens,
                next,
                WeekFields { year4, ..f },
                failed,
            )
        }
        WeekToken::Year2 => {
            let year2 = Some(digits(2)?);
            match_week_from(
                name,
                at + 2,
                tokens,
                next,
                WeekFields { year2, ..f },
                failed,
            )
        }
        WeekToken::Week2 => {
            let week = Some(digits(2)?);
            match_week_from(name, at + 2, tokens, next, WeekFields { week, ..f }, failed)
        }
        WeekToken::Week1 => [2, 1].into_iter().find_map(|n| {
            let week = Some(digits(n)?);
            match_week_from(name, at + n, tokens, next, WeekFields { week, ..f }, failed)
        }),
    }
}

fn qt_format_starts_with_ci(text: &str, prefix: &str) -> Option<usize> {
    let mut rest = text.char_indices();
    for p in prefix.chars() {
        let (_, t) = rest.next()?;
        if brulion_util::unicode::case_fold_char(t) != brulion_util::unicode::case_fold_char(p) {
            return None;
        }
    }
    Some(rest.next().map_or(text.len(), |(i, _)| i))
}

fn parse_week_name(tokens: &[WeekToken], name: &str) -> Option<Date> {
    let f = match_week(name, tokens)?;
    let year = f.year4.or(f.year2.map(|y| 2000 + y))?;
    // Parts that disagree ("2026-W45 (2027)", "2026-W45-27") do not format back to the name.
    let start = iso_week_start(year, f.week?)?;
    eq_ignore_case(&format_week(tokens, iso_week(start)), name).then_some(start)
}

// ---- Monthly file name formats (Qt date formats) -----------------------------------------------

/// A format split on '/' outside 'quoted' literals.
fn split_format_path(format: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut quoted = false;
    let mut start = 0;
    for (i, c) in format.char_indices() {
        if c == '\'' {
            quoted = !quoted;
        } else if c == '/' && !quoted {
            parts.push(&format[start..i]);
            start = i + 1;
        }
    }
    parts.push(&format[start..]);
    parts
}

/// Every occurrence of `needle` in `hay`, letter case aside, replaced by `with`.
fn replace_ignore_case(hay: &str, needle: &str, with: &str) -> String {
    let mut out = String::with_capacity(hay.len());
    let mut i = 0;
    while i < hay.len() {
        if let Some(len) = qt_format_starts_with_ci(&hay[i..], needle) {
            out.push_str(with);
            i += len;
        } else {
            let c = hay[i..].chars().next().unwrap_or_default();
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

fn contains_ignore_case(hay: &str, needle: &str) -> bool {
    hay.char_indices()
        .any(|(i, _)| qt_format_starts_with_ci(&hay[i..], needle).is_some())
}

/// `text` is what `format` writes for `d`: letter case aside, and a month's name also in its own
/// (standalone) form — Polish "listopad 2026" for the "listopada 2026" Qt writes.
fn formats_back_to(d: Date, format: &str, text: &str, locale: QtLocale) -> bool {
    let written = format_date(d, format, locale);
    if eq_ignore_case(&written, text) {
        return true;
    }
    let month = i64::from(d.month());
    [true, false].into_iter().any(|long| {
        let name = month_name(locale, month, long);
        let standalone = standalone_month_name(locale, month, long);
        name != standalone
            && contains_ignore_case(&written, name)
            && eq_ignore_case(&replace_ignore_case(&written, name, standalone), text)
    })
}

/// A PCRE `\w` without Unicode properties: ASCII letters, digits and '_'.
fn is_ascii_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `text` with a month's standalone name (Polish "listopad") as the name Qt reads ("listopada"):
/// the first month whose standalone name stands in `text` as a whole word (`(?<!\w)…(?!\w)`,
/// case-insensitive), every occurrence of it.
fn with_format_month_names(text: &str, locale: QtLocale) -> String {
    for m in 1..=12 {
        for long in [true, false] {
            let standalone = standalone_month_name(locale, m, long);
            let name = month_name(locale, m, long);
            if standalone == name || standalone.is_empty() {
                continue;
            }
            let whole_word_at = |i: usize| -> Option<usize> {
                let len = qt_format_starts_with_ci(&text[i..], standalone)?;
                let before_ok = !text[..i].chars().next_back().is_some_and(is_ascii_word);
                let after_ok = !text[i + len..].chars().next().is_some_and(is_ascii_word);
                (before_ok && after_ok).then_some(len)
            };
            if !text.char_indices().any(|(i, _)| whole_word_at(i).is_some()) {
                continue;
            }
            let mut out = String::with_capacity(text.len());
            let mut i = 0;
            while i < text.len() {
                if let Some(len) = whole_word_at(i) {
                    out.push_str(name);
                    i += len;
                } else {
                    let c = text[i..].chars().next().unwrap_or_default();
                    out.push(c);
                    i += c.len_utf8();
                }
            }
            return out;
        }
    }
    text.to_string()
}

fn try_parse_month(text: &str, format: &str, locale: QtLocale) -> Option<Date> {
    let d = qt_format::parse_date(text, format, locale, 2000).or_else(|| {
        qt_format::parse_date(&with_format_month_names(text, locale), format, locale, 2000)
    })?;
    (d.day() == 1 && formats_back_to(d, format, text, locale)).then_some(d)
}

fn parse_month_strict(text: &str, format: &str, locale: QtLocale) -> Option<Date> {
    if let Some(d) = try_parse_month(text, format, locale) {
        return Some(d);
    }
    let format_parts = split_format_path(format);
    let text_parts: Vec<&str> = text.split('/').collect();
    if format_parts.len() < 2 || format_parts.len() != text_parts.len() {
        return None;
    }
    (0..format_parts.len()).rev().find_map(|k| {
        let candidate = qt_format::parse_date(text_parts[k], format_parts[k], locale, 2000)?;
        let candidate = candidate.first_of_month();
        formats_back_to(candidate, format, text, locale).then_some(candidate)
    })
}

fn contains_digit(s: &str) -> bool {
    s.chars().any(|c| c.is_numeric())
}

fn contains_letter(s: &str) -> bool {
    s.chars().any(is_letter)
}

/// A name may not leave its folder or hide itself.
fn safe_relative_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('/') || name.ends_with('/') || name.contains('\\') {
        return false;
    }
    name.split('/')
        .all(|part| !part.trim().is_empty() && !part.starts_with('.'))
}

/// The longest usable file name format, in characters: far more than any real one, short enough
/// that a format from a synced config cannot make each path's check slow or recurse deeply.
pub const MAX_FORMAT_CHARS: usize = 256;

/// A file name format that names every period apart and reads back (see the crate comment).
pub fn is_usable_format(period: Period, format: &str) -> bool {
    let f = format.trim();
    if f.is_empty() || f.chars().count() > MAX_FORMAT_CHARS {
        return false;
    }
    let date = |y, m, d| make_date(y, m, d).unwrap_or(Date::MIN);
    match period {
        Period::Week => {
            let Some(tokens) = week_tokens(f) else {
                return false;
            };
            // Every week of a year apart and readable back, across years too.
            for d in [
                date(2026, 12, 28),
                date(2027, 1, 4),
                date(2020, 12, 31),
                date(2026, 3, 2),
            ] {
                let name = format_week(&tokens, iso_week(d));
                if !safe_relative_name(&name)
                    || parse_week_name(&tokens, &name) != period_start(Period::Week, d)
                {
                    return false;
                }
            }
            format_week(&tokens, iso_week(date(2026, 1, 5)))
                != format_week(&tokens, iso_week(date(2027, 1, 4)))
        }
        Period::Month => {
            // A month's name: the same for each of its days, another for the next month and year.
            let c = QtLocale::C;
            let base = date(2026, 1, 1);
            let name = format_date(base, f, c);
            if name != format_date(date(2026, 1, 15), f, c)
                || name != format_date(date(2026, 1, 31), f, c)
                || name == format_date(date(2026, 2, 1), f, c)
                || name == format_date(date(2027, 1, 1), f, c)
                || !safe_relative_name(&name)
            {
                return false;
            }
            let reads_back = |d: Date| parse_month_strict(&format_date(d, f, c), f, c) == Some(d);
            reads_back(base) && reads_back(date(2026, 11, 1)) && reads_back(date(1999, 12, 1))
        }
    }
}

/// `format` (trimmed) when usable, else the period's default.
fn usable_format(period: Period, format: &str) -> String {
    if is_usable_format(period, format) {
        format.trim().to_string()
    } else {
        default_file_format(period).to_string()
    }
}

fn format_setting(period: Period, settings: &PeriodicSettings) -> &str {
    match period {
        Period::Week => &settings.weekly_file_format,
        Period::Month => &settings.monthly_file_format,
    }
}

/// The notebook's file name format for a period, trimmed; an unusable one gives the default.
pub fn file_format(period: Period, settings: &PeriodicSettings) -> String {
    usable_format(period, format_setting(period, settings))
}

/// The period's folder, normalised.
pub fn folder(period: Period, settings: &PeriodicSettings) -> String {
    paths::normalize(match period {
        Period::Week => &settings.weekly_folder,
        Period::Month => &settings.monthly_folder,
    })
}

/// The period's template, normalised.
pub fn template_path(period: Period, settings: &PeriodicSettings) -> String {
    paths::normalize(match period {
        Period::Week => &settings.weekly_template,
        Period::Month => &settings.monthly_template,
    })
}

/// The note's name of the period holding `date` (relative to its folder, without ".md"), written
/// in `locale` (the C locale: English month names); "" when the format does not read back.
pub fn name_for(period: Period, date: Date, format: &str, locale: QtLocale) -> String {
    let Some(start) = period_start(period, date).filter(|s| (1..=9999).contains(&s.year())) else {
        return String::new();
    };
    let f = usable_format(period, format);
    match period {
        Period::Week => {
            let w = iso_week(start);
            match week_tokens(&f) {
                Some(tokens) if (1..=9999).contains(&w.year) => format_week(&tokens, w),
                _ => String::new(),
            }
        }
        Period::Month => {
            let name = format_date(start, &f, locale);
            if parse_month_strict(&name, &f, locale) == Some(start) {
                name
            } else {
                format_date(start, default_file_format(period), QtLocale::C)
            }
        }
    }
}

/// The start of the period a name names (strictly: it must format back to itself, letter case
/// aside); month names may be English or Polish.
pub fn date_from_name(period: Period, name: &str, format: &str) -> Option<Date> {
    if name.is_empty() || (period == Period::Week && !contains_digit(name)) {
        return None;
    }
    let f = usable_format(period, format);
    if period == Period::Week {
        return parse_week_name(&week_tokens(&f)?, name);
    }
    let parse =
        |locale| parse_month_strict(name, &f, locale).filter(|d| (1..=9999).contains(&d.year()));
    // English month names; Polish ones too when the name has letters.
    let english = parse(QtLocale::C);
    if english.is_some() || !contains_letter(name) {
        return english;
    }
    parse(QtLocale::Polish)
}

fn relative_in_folder(path: &str, folder: &str) -> Option<String> {
    let p = paths::normalize(path);
    if !paths::is_markdown(&p) {
        return None;
    }
    let rel = if folder.is_empty() {
        p.as_str()
    } else {
        let prefix_len = folder.len() + 1;
        let head = p.get(..prefix_len)?;
        if !eq_ignore_case(head, &format!("{folder}/")) {
            return None;
        }
        &p[prefix_len..]
    };
    let rel = paths::strip_markdown_extension(rel);
    (!rel.is_empty()).then(|| rel.to_string())
}

/// The vault path of the period's note: "<folder>/<name>.md"; "" when there is none.
pub fn path_for(period: Period, date: Date, settings: &PeriodicSettings) -> String {
    let name = name_for(period, date, format_setting(period, settings), QtLocale::C);
    if name.is_empty() {
        return String::new();
    }
    paths::join(&folder(period, settings), &format!("{name}.md"))
}

/// The start of the period of a note path (a Markdown file inside the period's folder — letter
/// case aside — whose name reads back with the period's format).
pub fn date_from_path(period: Period, path: &str, settings: &PeriodicSettings) -> Option<Date> {
    let rel = relative_in_folder(path, &folder(period, settings))?;
    date_from_name(period, &rel, format_setting(period, settings))
}

/// A periodic note: its period and start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PeriodicNote {
    pub period: Period,
    pub start: Date,
}

/// The weekly or monthly note `path` is (the week first).
pub fn periodic_note_from_path(path: &str, settings: &PeriodicSettings) -> Option<PeriodicNote> {
    [Period::Week, Period::Month]
        .into_iter()
        .find_map(|period| {
            date_from_path(period, path, settings).map(|start| PeriodicNote { period, start })
        })
}

/// What a period is called in the UI: "Tydzień 45 (2–8 listopada 2026)", "Tydzień 1 (29 grudnia
/// 2025 – 4 stycznia 2026)" / "Week 45 (Nov 2–8, 2026)" / "Woche 50 (7.–13. Dez. 2026)";
/// "Listopad 2026" / "November 2026" / "Dezember 2026".
pub fn period_label(period: Period, date: Date, locale: UiLocale) -> String {
    let Some(start) = period_start(period, date) else {
        return String::new();
    };
    if period == Period::Month {
        let month =
            brulion_dates::month_name(i64::from(start.month()), locale, NameForm::Nominative);
        let mut chars = month.chars();
        let capitalised = chars
            .next()
            .map(|c| to_upper(&c.to_string()) + chars.as_str())
            .unwrap_or_default();
        return format!("{capitalised} {}", start.year());
    }
    let Some(end) = period_end(period, date) else {
        return String::new();
    };
    let month = |d: Date| {
        let form = match locale {
            UiLocale::Polish => NameForm::Genitive,
            UiLocale::English | UiLocale::German => NameForm::Short,
        };
        brulion_dates::month_name(i64::from(d.month()), locale, form)
    };
    let full = |d: Date| match locale {
        UiLocale::Polish => format!("{} {} {}", d.day(), month(d), d.year()),
        UiLocale::German => format!("{}. {} {}", d.day(), month(d), d.year()),
        UiLocale::English => format!("{} {}, {}", month(d), d.day(), d.year()),
    };
    let range = if start.year() != end.year() {
        format!("{} – {}", full(start), full(end))
    } else if start.month() != end.month() {
        match locale {
            UiLocale::Polish => format!("{} {} – {}", start.day(), month(start), full(end)),
            UiLocale::German => format!("{}. {} – {}", start.day(), month(start), full(end)),
            UiLocale::English => format!("{} {} – {}", month(start), start.day(), full(end)),
        }
    } else {
        match locale {
            UiLocale::Polish => format!("{}–{}", start.day(), full(end)),
            UiLocale::German => format!("{}.–{}", start.day(), full(end)),
            UiLocale::English => format!(
                "{} {}–{}, {}",
                month(start),
                start.day(),
                end.day(),
                end.year()
            ),
        }
    };
    let week_word = match locale {
        UiLocale::Polish => "Tydzień",
        UiLocale::English => "Week",
        UiLocale::German => "Woche",
    };
    format!("{week_word} {} ({range})", iso_week(start).week)
}

// ---- Phrases ----------------------------------------------------------------------------------

/// "ten tydzień", "w przyszłym miesiącu", "next month", … (folded text): how many periods from
/// the current one; None when the phrase is none.
fn relative_offset(period: Period, folded: &str) -> Option<i64> {
    const WEEK_WORDS: &[&str] = &[
        "tydzien",
        "tydz",
        "tydz.",
        "tygodnia",
        "tygodniu",
        "tygodniem",
        "week",
    ];
    const MONTH_WORDS: &[&str] = &[
        "miesiac",
        "mies",
        "mies.",
        "miesiaca",
        "miesiacu",
        "miesiacem",
        "month",
    ];
    const THIS_WORDS: &[&str] = &[
        "ten",
        "tym",
        "tego",
        "biezacy",
        "biezacym",
        "biezacego",
        "obecny",
        "obecnym",
        "aktualny",
        "this",
        "current",
    ];
    const NEXT_WORDS: &[&str] = &[
        "przyszly",
        "przyszlym",
        "przyszlego",
        "nastepny",
        "nastepnym",
        "nastepnego",
        "kolejny",
        "kolejnym",
        "next",
        "following",
    ];
    const LAST_WORDS: &[&str] = &[
        "zeszly",
        "zeszlym",
        "zeszlego",
        "poprzedni",
        "poprzednim",
        "poprzedniego",
        "ubiegly",
        "ubieglym",
        "ubieglego",
        "miniony",
        "minionym",
        "last",
        "previous",
        "past",
    ];
    let nouns = if period == Period::Week {
        WEEK_WORDS
    } else {
        MONTH_WORDS
    };
    let mut words: Vec<&str> = folded.split(' ').filter(|w| !w.is_empty()).collect();
    if words.len() > 1 && (words[0] == "w" || words[0] == "the") {
        words.remove(0); // "w przyszłym tygodniu", "the next week"
    }
    match words.as_slice() {
        [] => Some(0),
        [one] => nouns.contains(one).then_some(0),
        [which, noun] if nouns.contains(noun) => {
            if THIS_WORDS.contains(which) {
                Some(0)
            } else if NEXT_WORDS.contains(which) {
                Some(1)
            } else if LAST_WORDS.contains(which) {
                Some(-1)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The month a (folded) word names: Polish or English, full, genitive or short; 0 for none.
fn month_of_word(word: &str) -> i64 {
    for m in 1..=12 {
        for locale in [UiLocale::Polish, UiLocale::English] {
            for form in [NameForm::Nominative, NameForm::Genitive, NameForm::Short] {
                let name = fold_key(brulion_dates::month_name(m, locale, form));
                let name = name.strip_suffix('.').unwrap_or(&name);
                if !name.is_empty() && name == word {
                    return m;
                }
            }
        }
    }
    0
}

/// The ASCII digits of all of `s` as a number (`\d` without Unicode properties).
fn ascii_number(s: &str) -> Option<i64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

fn explicit_week(folded: &str, today: Date) -> Option<Date> {
    // "2026-w45", "2026w45", "2026 w45": ^(\d{4})[- ]?w(\d{1,2})$
    let iso = || -> Option<(i64, i64)> {
        let year = ascii_number(folded.get(..4)?)?;
        let rest = &folded[4..];
        let rest = rest.strip_prefix(['-', ' ']).unwrap_or(rest);
        let week = rest.strip_prefix('w')?;
        (1..=2).contains(&week.len()).then_some(())?;
        Some((year, ascii_number(week)?))
    };
    // "w45", "w45 2026", "tydzien 45", "tydz. 45 2026", "week 45, 2026":
    // ^(?:w|tydz\.?|tydzien|week|wk)\s*(\d{1,2})(?:[ ,/]+(\d{4}))?$
    let named = || -> Option<(Option<i64>, i64)> {
        let rest = ["tydzien", "tydz.", "tydz", "week", "wk", "w"]
            .iter()
            .find_map(|p| folded.strip_prefix(p))?;
        let rest = rest.trim_start_matches(char::is_whitespace);
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=2).contains(&digits) {
            return None;
        }
        let week = ascii_number(&rest[..digits])?;
        let tail = &rest[digits..];
        if tail.is_empty() {
            return Some((None, week));
        }
        let year = tail.trim_start_matches([' ', ',', '/']);
        if year.len() == tail.len() || year.len() != 4 {
            return None;
        }
        Some((Some(ascii_number(year)?), week))
    };
    let (year, week) = if let Some((y, w)) = iso() {
        (y, w)
    } else {
        let (y, w) = named()?;
        (y.unwrap_or_else(|| i64::from(iso_week(today).year)), w)
    };
    iso_week_start(year, week)
}

fn explicit_month(folded: &str, today: Date) -> Option<Date> {
    let split_num = |s: &str, sep: &[char]| -> Option<(String, String)> {
        let i = s.find(sep)?;
        Some((s[..i].to_string(), s[i + 1..].to_string()))
    };
    let (year, month) = if let Some((y, m)) =
        split_num(folded, &['-', '/', '.']).filter(|(y, m)| {
            y.len() == 4
                && (1..=2).contains(&m.len())
                && ascii_number(y).is_some()
                && ascii_number(m).is_some()
        }) {
        // "2026-11", "2026/11"
        (ascii_number(&y)?, ascii_number(&m)?)
    } else if let Some((m, y)) = split_num(folded, &['-', '/', '.']).filter(|(m, y)| {
        y.len() == 4
            && (1..=2).contains(&m.len())
            && ascii_number(y).is_some()
            && ascii_number(m).is_some()
    }) {
        // "11.2026", "11/2026", "11-2026"
        (ascii_number(&y)?, ascii_number(&m)?)
    } else {
        // "listopad", "listopad 2026", "nov 2026", "november, 2026": ^([a-z]+)\.?(?:[ ,]+(\d{4}))?$
        let letters = folded.bytes().take_while(u8::is_ascii_lowercase).count();
        if letters == 0 {
            return None;
        }
        let word = &folded[..letters];
        let rest = &folded[letters..];
        let rest = rest.strip_prefix('.').unwrap_or(rest);
        let year = if rest.is_empty() {
            i64::from(today.year())
        } else {
            let y = rest.trim_start_matches([' ', ',']);
            if y.len() == rest.len() || y.len() != 4 {
                return None;
            }
            ascii_number(y)?
        };
        (year, month_of_word(word))
    };
    if !(1..=12).contains(&month) || !(1..=9999).contains(&year) {
        return None;
    }
    make_date(year, month, 1)
}

/// The period a typed phrase names, as its start, relative to `now`'s date:
/// * this / next / last: "ten tydzień", "bieżący miesiąc", "przyszły tydzień", "następny
///   miesiąc", "zeszły tydzień", "this week", "next month", "last week"; "" or the period's own
///   word alone ("tydzień", "week") is the current one;
/// * weeks: "2026-W45", "2026W45", "W45", "w45 2026", "tydzień 45", "tydz. 45 2026", "week 45"
///   (the year: the current ISO week-year); a week the year does not have is no week;
/// * months: "2026-11", "11.2026", "11/2026", "listopad", "listopad 2026", "listopada 2026",
///   "Nov 2026", "November" (the year: the current one);
/// * the notebook's own file name (`settings`, may be None);
/// * any date [`parse_natural_date`] understands, whole: its period ("jutro", "15 października",
///   "za 2 tygodnie", "2026-11-03").
///
/// Case- and diacritic-insensitive; None when nothing fits.
pub fn parse_period_phrase(
    period: Period,
    text: &str,
    now: &Now,
    week_start: Weekday,
    locale: UiLocale,
    settings: Option<&PeriodicSettings>,
) -> Option<Date> {
    let today = now.date();
    if !brulion_dates::is_supported_date(today) {
        return None;
    }
    let trimmed = text.trim();
    // (`\s+` → " " without Unicode properties: runs of ASCII white space only.)
    let mut folded = String::with_capacity(trimmed.len());
    for c in fold_key(trimmed).chars() {
        let ascii_space = matches!(c, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r');
        if !ascii_space {
            folded.push(c);
        } else if !folded.ends_with(' ') || folded.is_empty() {
            folded.push(' ');
        }
    }
    if let Some(offset) = relative_offset(period, &folded) {
        return shift_period(period, today, offset);
    }
    let explicit = match period {
        Period::Week => explicit_week(&folded, today),
        Period::Month => explicit_month(&folded, today),
    };
    if explicit.is_some() {
        return explicit;
    }
    if let Some(settings) = settings
        && let Some(d) = date_from_name(period, trimmed, format_setting(period, settings))
    {
        return Some(d);
    }
    if let Some(iso) = parse_iso_date(trimmed) {
        return period_start(period, iso);
    }
    let found = parse_natural_date(trimmed, now, week_start, locale)?;
    if found.start == 0 && found.length >= trimmed.len() {
        return period_start(period, found.spec.date);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The matcher before memoization: the same search, every branch tried again.
    fn match_week_naive(
        name: &str,
        at: usize,
        tokens: &[WeekToken],
        f: WeekFields,
    ) -> Option<WeekFields> {
        let Some((token, rest)) = tokens.split_first() else {
            return (at == name.len()).then_some(f);
        };
        let digits = |n: usize| -> Option<i64> {
            let s = name.get(at..at + n)?;
            s.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| s.parse().ok())
                .flatten()
        };
        let field = |n: usize, set: fn(WeekFields, i64) -> WeekFields| {
            match_week_naive(name, at + n, rest, set(f, digits(n)?))
        };
        match token {
            WeekToken::Literal(s) => {
                let len = qt_format_starts_with_ci(name.get(at..)?, s)?;
                match_week_naive(name, at + len, rest, f)
            }
            WeekToken::Year4 => field(4, |f, v| WeekFields {
                year4: Some(v),
                ..f
            }),
            WeekToken::Year2 => field(2, |f, v| WeekFields {
                year2: Some(v),
                ..f
            }),
            WeekToken::Week2 => field(2, |f, v| WeekFields { week: Some(v), ..f }),
            WeekToken::Week1 => [2, 1]
                .into_iter()
                .find_map(|n| field(n, |f, v| WeekFields { week: Some(v), ..f })),
        }
    }

    fn fields(f: Option<WeekFields>) -> Option<(Option<i64>, Option<i64>, Option<i64>)> {
        f.map(|f| (f.year4, f.year2, f.week))
    }

    /// Short formats of week tokens, digits-only literals and separators: many ways to split.
    fn small_format() -> impl Strategy<Value = String> {
        prop::collection::vec(
            prop::sample::select(vec!["w", "ww", "yyyy", "yy", "-", "1", "'Ż'", "ż", " "]),
            1..9,
        )
        .prop_map(|parts| parts.concat())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// The memoized matcher finds what the naive one finds — the same fields, so the same
        /// split of the digits — on names of digits and the format's literals.
        #[test]
        fn memoized_matches_naive(format in small_format(), name in "[0-9żŻ -]{0,14}") {
            if let Some(tokens) = week_tokens(&format) {
                prop_assert_eq!(
                    fields(match_week(&name, &tokens)),
                    fields(match_week_naive(&name, 0, &tokens, WeekFields::default()))
                );
            }
        }

        /// …and on the names a format writes, and their neighbours.
        #[test]
        fn memoized_matches_naive_on_written_names(
            format in small_format(),
            year in 1i32..=9999,
            week in 1i32..=53,
            cut in 0usize..3,
        ) {
            if let Some(tokens) = week_tokens(&format) {
                let written = format_week(&tokens, IsoWeek { year, week });
                for name in [
                    written.clone(),
                    format!("{written}1"),
                    format!("1{written}"),
                    written.chars().skip(cut).collect::<String>(),
                ] {
                    prop_assert_eq!(
                        fields(match_week(&name, &tokens)),
                        fields(match_week_naive(&name, 0, &tokens, WeekFields::default()))
                    );
                }
            }
        }
    }
}
