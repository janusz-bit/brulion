//! Qt's date formats (`QLocale::toString(QDate, format)` and `QLocale::toDate(text, format,
//! baseYear)`) for the locales Brulion writes and reads file names with: C (English names; also
//! what `en_US` writes) and Polish (`pl_PL`). The daily, weekly and monthly notes keep their file
//! name formats in the notebook's config as Qt format strings ("yyyy-MM-dd", "MMMM yyyy"), so the
//! Rust side reads and writes them as Qt does (docs/RUST.md: "QLocale's formats → own tables").
//!
//! Formatting, pinned against Qt 6.12 (tests/qt_format.rs):
//! * `d` `dd` the day (1 / 2 digits), `ddd` `dddd` the weekday's short / long name, `M` `MM` the
//!   month, `MMM` `MMMM` its short / long name (Polish: the genitive, "listopada"), `yy` `yyyy` the
//!   year (2 / 4 digits, zero-padded). A longer run is split: `ddddd` is `dddd` + `d`, `MMMMM`
//!   `MMMM` + `M`; of a run of `y`, four make `yyyy`, two `yy`, a single one stays a letter
//!   (`yyyyy` → "2026y").
//! * `'text'` is literal (`''` inside or outside is a quote); every other character, time
//!   letters (`h`, `m`, `s`, `a`, `t`, `z`) and `w` included, is literal.
//!
//! Parsing reads what formatting writes — a field's canonical shape (four digits of `yyyy`, two of
//! `MM`, one or two of `M`, a name of `MMMM`, case-insensitive), with backtracking ("12026" in
//! `Myyyy` is January 2026). Qt's parser is more lenient in places; Brulion's callers accept a
//! name only when it formats back to itself, so the two agree on everything they accept. Two-digit
//! years fall into the century of `base_year`; a field the format lacks is 1 (day, month) or 1900
//! (year), as in Qt; year 0 does not exist.

use jiff::civil::Date;

use brulion_util::unicode::case_fold_char;

use crate::calendar::{day_of_week, make_date};

/// A locale of Qt's date formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QtLocale {
    /// `QLocale::c()`: English names. `en_US` writes the same date fields.
    C,
    /// `pl_PL`: Polish names, the genitive for `MMMM`.
    Polish,
}

const EN_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const EN_MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const EN_DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const EN_DAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const PL_MONTHS: [&str; 12] = [
    "stycznia",
    "lutego",
    "marca",
    "kwietnia",
    "maja",
    "czerwca",
    "lipca",
    "sierpnia",
    "września",
    "października",
    "listopada",
    "grudnia",
];
const PL_MONTHS_STANDALONE: [&str; 12] = [
    "styczeń",
    "luty",
    "marzec",
    "kwiecień",
    "maj",
    "czerwiec",
    "lipiec",
    "sierpień",
    "wrzesień",
    "październik",
    "listopad",
    "grudzień",
];
const PL_MONTHS_SHORT: [&str; 12] = [
    "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
];
const PL_DAYS: [&str; 7] = [
    "poniedziałek",
    "wtorek",
    "środa",
    "czwartek",
    "piątek",
    "sobota",
    "niedziela",
];
const PL_DAYS_SHORT: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

/// `QLocale::monthName(month, long ? LongFormat : ShortFormat)`: the form a format writes
/// (Polish: "listopada", "lis"). "" outside 1–12.
pub fn month_name(locale: QtLocale, month: i64, long: bool) -> &'static str {
    let table = match (locale, long) {
        (QtLocale::C, true) => &EN_MONTHS,
        (QtLocale::C, false) => &EN_MONTHS_SHORT,
        (QtLocale::Polish, true) => &PL_MONTHS,
        (QtLocale::Polish, false) => &PL_MONTHS_SHORT,
    };
    usize::try_from(month - 1)
        .ok()
        .and_then(|i| table.get(i))
        .copied()
        .unwrap_or("")
}

/// `QLocale::standaloneMonthName`: the name on its own (Polish "listopad"; the short names and
/// the English ones are the same as [`month_name`]).
pub fn standalone_month_name(locale: QtLocale, month: i64, long: bool) -> &'static str {
    match (locale, long) {
        (QtLocale::Polish, true) => usize::try_from(month - 1)
            .ok()
            .and_then(|i| PL_MONTHS_STANDALONE.get(i))
            .copied()
            .unwrap_or(""),
        _ => month_name(locale, month, long),
    }
}

/// `QLocale::dayName(day, long ? LongFormat : ShortFormat)` (1 = Monday … 7 = Sunday; Polish
/// short names end with a dot: "wt.").
pub fn day_name(locale: QtLocale, day: i64, long: bool) -> &'static str {
    let table = match (locale, long) {
        (QtLocale::C, true) => &EN_DAYS,
        (QtLocale::C, false) => &EN_DAYS_SHORT,
        (QtLocale::Polish, true) => &PL_DAYS,
        (QtLocale::Polish, false) => &PL_DAYS_SHORT,
    };
    usize::try_from(day - 1)
        .ok()
        .and_then(|i| table.get(i))
        .copied()
        .unwrap_or("")
}

/// `QLocale::dayName(day, QLocale::NarrowFormat)` (1 = Monday … 7 = Sunday): in C the day's number
/// ("1" … "7"), Polish "p", "w", "ś", "c", "p", "s", "n" (Qt 6.12, probed). "" outside 1–7.
pub fn narrow_day_name(locale: QtLocale, day: i64) -> &'static str {
    const EN: [&str; 7] = ["1", "2", "3", "4", "5", "6", "7"];
    const PL: [&str; 7] = ["p", "w", "ś", "c", "p", "s", "n"];
    let table = match locale {
        QtLocale::C => &EN,
        QtLocale::Polish => &PL,
    };
    usize::try_from(day - 1)
        .ok()
        .and_then(|i| table.get(i))
        .copied()
        .unwrap_or("")
}

/// A field or a literal of a format.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Literal(String),
    Year4,
    Year2,
    Month1,
    Month2,
    MonthShort,
    MonthLong,
    Day1,
    Day2,
    DayShort,
    DayLong,
}

fn tokens(format: &str) -> Vec<Token> {
    let chars: Vec<char> = format.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let literal = |out: &mut Vec<Token>, s: &str| match out.last_mut() {
        Some(Token::Literal(l)) => l.push_str(s),
        _ => out.push(Token::Literal(s.to_string())),
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let run = chars[i..].iter().take_while(|&&x| x == c).count();
        match c {
            '\'' => {
                if chars.get(i + 1) == Some(&'\'') {
                    literal(&mut out, "'");
                    i += 2;
                    continue;
                }
                // A quoted literal up to the closing quote ('' inside it is a quote).
                let mut text = String::new();
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            text.push('\'');
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    text.push(chars[i]);
                    i += 1;
                }
                literal(&mut out, &text);
            }
            'd' | 'M' => {
                let n = run.min(4);
                out.push(match (c, n) {
                    ('d', 1) => Token::Day1,
                    ('d', 2) => Token::Day2,
                    ('d', 3) => Token::DayShort,
                    ('d', _) => Token::DayLong,
                    ('M', 1) => Token::Month1,
                    ('M', 2) => Token::Month2,
                    ('M', 3) => Token::MonthShort,
                    _ => Token::MonthLong,
                });
                i += n;
            }
            'y' if run >= 4 => {
                out.push(Token::Year4);
                i += 4;
            }
            'y' if run >= 2 => {
                out.push(Token::Year2);
                i += 2;
            }
            _ => {
                literal(&mut out, c.encode_utf8(&mut [0; 4]));
                i += 1;
            }
        }
    }
    out
}

/// `QLocale::toString(date, format)` in `locale`.
pub fn format_date(date: Date, format: &str, locale: QtLocale) -> String {
    let (y, m, d) = (
        i64::from(date.year()),
        i64::from(date.month()),
        i64::from(date.day()),
    );
    let mut out = String::new();
    for t in tokens(format) {
        match t {
            Token::Literal(s) => out.push_str(&s),
            Token::Year4 if y < 0 => out.push_str(&format!("-{:04}", -y)),
            Token::Year4 => out.push_str(&format!("{y:04}")),
            Token::Year2 => out.push_str(&format!("{:02}", y.rem_euclid(100))),
            Token::Month1 => out.push_str(&m.to_string()),
            Token::Month2 => out.push_str(&format!("{m:02}")),
            Token::MonthShort => out.push_str(month_name(locale, m, false)),
            Token::MonthLong => out.push_str(month_name(locale, m, true)),
            Token::Day1 => out.push_str(&d.to_string()),
            Token::Day2 => out.push_str(&format!("{d:02}")),
            Token::DayShort => out.push_str(day_name(locale, i64::from(day_of_week(date)), false)),
            Token::DayLong => out.push_str(day_name(locale, i64::from(day_of_week(date)), true)),
        }
    }
    out
}

/// `prefix` starts `text`, letter case aside (simple case folding): the bytes of `text` it
/// covers.
pub(crate) fn starts_with_ci(text: &str, prefix: &str) -> Option<usize> {
    let mut rest = text.char_indices();
    for p in prefix.chars() {
        let (_, t) = rest.next()?;
        if case_fold_char(t) != case_fold_char(p) {
            return None;
        }
    }
    Some(rest.next().map_or(text.len(), |(i, _)| i))
}

/// `a` and `b` are equal, letter case aside (`QString::compare(…, Qt::CaseInsensitive) == 0`).
pub use brulion_util::unicode::eq_ignore_case;

#[derive(Debug, Clone, Copy, Default)]
struct Fields {
    year: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
}

fn digits_at(text: &str, at: usize, n: usize) -> Option<i64> {
    let s = text.get(at..at + n)?;
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| s.parse().ok())
        .flatten()
}

fn parse_from(
    text: &str,
    at: usize,
    tokens: &[Token],
    fields: Fields,
    locale: QtLocale,
    base_year: i64,
) -> Option<Fields> {
    let Some((token, rest)) = tokens.split_first() else {
        return (at == text.len()).then_some(fields);
    };
    let next = |at: usize, f: Fields| parse_from(text, at, rest, f, locale, base_year);
    match token {
        Token::Literal(s) => text[at..]
            .starts_with(s.as_str())
            .then(|| next(at + s.len(), fields))
            .flatten(),
        Token::Year4 => {
            let y = digits_at(text, at, 4)?;
            next(
                at + 4,
                Fields {
                    year: Some(y),
                    ..fields
                },
            )
        }
        Token::Year2 => {
            let y = digits_at(text, at, 2)?;
            next(
                at + 2,
                Fields {
                    year: Some(base_year - base_year.rem_euclid(100) + y),
                    ..fields
                },
            )
        }
        Token::Month2 => next(
            at + 2,
            Fields {
                month: Some(digits_at(text, at, 2)?),
                ..fields
            },
        ),
        Token::Day2 => next(
            at + 2,
            Fields {
                day: Some(digits_at(text, at, 2)?),
                ..fields
            },
        ),
        Token::Month1 | Token::Day1 => [2, 1].into_iter().find_map(|n| {
            let v = digits_at(text, at, n)?;
            let f = if *token == Token::Month1 {
                Fields {
                    month: Some(v),
                    ..fields
                }
            } else {
                Fields {
                    day: Some(v),
                    ..fields
                }
            };
            next(at + n, f)
        }),
        Token::MonthShort | Token::MonthLong => (1..=12).find_map(|m| {
            let long = *token == Token::MonthLong;
            let names = [month_name(locale, m, long), month_name(locale, m, !long)];
            names.iter().filter(|n| !n.is_empty()).find_map(|name| {
                let len = starts_with_ci(&text[at..], name)?;
                next(
                    at + len,
                    Fields {
                        month: Some(m),
                        ..fields
                    },
                )
            })
        }),
        Token::DayShort | Token::DayLong => (1..=7).find_map(|d| {
            let len = starts_with_ci(&text[at..], day_name(locale, d, *token == Token::DayLong))?;
            next(at + len, fields)
        }),
    }
}

/// `QLocale::toDate(text, format, base_year)`: the date `text` names in `format`, read as the
/// module comment says; None when it does not fit or names no day.
pub fn parse_date(text: &str, format: &str, locale: QtLocale, base_year: i64) -> Option<Date> {
    let f = parse_from(
        text,
        0,
        &tokens(format),
        Fields::default(),
        locale,
        base_year,
    )?;
    let year = f.year.unwrap_or(1900);
    if year == 0 {
        return None;
    }
    make_date(year, f.month.unwrap_or(1), f.day.unwrap_or(1))
}
