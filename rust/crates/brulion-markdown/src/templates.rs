//! Templates (`templates.h`, SYNTAX §12): `{{date}}`, `{{date:FORMAT}}`, `{{time}}`,
//! `{{time:FORMAT}}`, `{{title}}`, `{{weekday}}`, `{{month}}`, `{{week}}`, `{{end}}`,
//! `{{end:FORMAT}}`, `{{cursor}}`, and the variables of extensions, `{{<extension>/<name>
//! arguments}}`.
//!
//! The variables are found by a hand-written scanner that matches exactly what the C++'s pattern
//! `\{\{[ \t]*(?:([A-Za-z]+)[ \t]*(?::([^}\r\n]*))?|([A-Za-z0-9_-]+)/([^\s{}/]+)(?:[ \t]+([^}\r\n]*))?)\}\}`
//! matches (PCRE without Unicode properties: `\s` is ASCII white space). `FORMAT` is a Qt
//! date-time format string (`QLocale::toString(QDateTime, format)` of `pl_PL` for Polish, of
//! `en_US` for English and German, as the C++ picks them).
//!
//! # Differences from the C++
//!
//! * [`TemplateResult::cursor`] is a byte offset into the text (R5), `None` without a
//!   `{{cursor}}`.
//! * `now` is a wall-clock [`DateTime`] without a time zone: the format letter `t` (the zone's
//!   name or offset) writes nothing (pinned by `tests/edit_templates.rs`).

use brulion_dates::qt_format::{self, QtLocale};
use brulion_dates::{NameForm, UiLocale, day_of_week, month_name, weekday_name};
use jiff::civil::{Date, DateTime};

use crate::macros::is_macro_name;

/// A variable of an extension, `{{silownia/plan Przysiad}}`: `(extension, name, arguments)` → its
/// text (Markdown, any number of lines), or `None` to leave it as written.
pub type TemplateVariable<'a> = &'a dyn Fn(&str, &str, &str) -> Option<String>;

/// Values available to [`apply_template`].
#[derive(Clone, Copy)]
pub struct TemplateVars<'a> {
    /// Local date and time.
    pub now: DateTime,
    /// The page title.
    pub title: &'a str,
    pub locale: UiLocale,
    /// The last day of the period a weekly or monthly note covers (`{{end}}`); `None`: `now`'s
    /// day.
    pub end: Option<Date>,
    /// The variables of extensions (docs/TEMPLATES.md "Variables of extensions"); `None`: every
    /// one is left as written (brulion-cli, quick capture).
    pub variable: Option<TemplateVariable<'a>>,
}

impl std::fmt::Debug for TemplateVars<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TemplateVars")
            .field("now", &self.now)
            .field("title", &self.title)
            .field("locale", &self.locale)
            .field("end", &self.end)
            .field("variable", &self.variable.map(|_| "<fn>"))
            .finish()
    }
}

/// A filled template.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TemplateResult {
    pub text: String,
    /// Byte offset of the first `{{cursor}}` in `text`; `None` when absent.
    pub cursor: Option<usize>,
}

fn qt_locale_of(locale: UiLocale) -> QtLocale {
    // pl_PL for Polish, en_US (the C locale's names) for the others.
    match locale {
        UiLocale::Polish => QtLocale::Polish,
        _ => QtLocale::C,
    }
}

/// `QLocale::toString(QDateTime, format)` (Qt 6.12) for the locales of [`QtLocale`]: `d dd ddd
/// dddd`, `M MM MMM MMMM`, `yy yyyy`, `h hh` (12-hour with an AM/PM field), `H HH`, `m mm`, `s
/// ss`, `z zzz`, `AP ap A a Ap aP`, `'quoted'` text; `t` writes nothing; every other character is
/// itself.
pub fn format_date_time(dt: DateTime, format: &str, locale: QtLocale) -> String {
    format_qt(dt, format, locale).unwrap_or_default()
}

/// [`format_date_time`] as Qt gives it: `None` for Qt's null string, when the format wrote
/// nothing at all (a lone `'` at its end is all it holds) — a template keeps such a variable as
/// written.
fn format_qt(dt: DateTime, format: &str, locale: QtLocale) -> Option<String> {
    let chars: Vec<char> = format.chars().collect();
    let has_ap = contains_ap(&chars);
    let date = dt.date();
    let (year, month, day) = (
        i64::from(dt.year()),
        i64::from(dt.month()),
        i64::from(dt.day()),
    );
    let mut out = String::new();
    let mut wrote = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            if let Some(text) = read_quoted(&chars, &mut i) {
                out.push_str(&text);
                wrote = true;
            }
            continue;
        }
        wrote = true;
        let mut repeat = chars[i..].iter().take_while(|&&x| x == c).count();
        match c {
            'y' => {
                if repeat >= 4 {
                    repeat = 4;
                    if year < 0 {
                        out.push_str(&format!("-{:04}", -year));
                    } else {
                        out.push_str(&format!("{year:04}"));
                    }
                } else if repeat >= 2 {
                    repeat = 2;
                    out.push_str(&format!("{:02}", year.rem_euclid(100)));
                } else {
                    out.push('y');
                }
            }
            'M' => {
                repeat = repeat.min(4);
                match repeat {
                    1 => out.push_str(&month.to_string()),
                    2 => out.push_str(&format!("{month:02}")),
                    n => out.push_str(qt_format::month_name(locale, month, n == 4)),
                }
            }
            'd' => {
                repeat = repeat.min(4);
                match repeat {
                    1 => out.push_str(&day.to_string()),
                    2 => out.push_str(&format!("{day:02}")),
                    n => out.push_str(qt_format::day_name(
                        locale,
                        i64::from(day_of_week(date)),
                        n == 4,
                    )),
                }
            }
            'h' | 'H' | 'm' | 's' => {
                repeat = repeat.min(2);
                let value = match c {
                    'h' => {
                        let hour = i64::from(dt.hour());
                        if !has_ap {
                            hour
                        } else if hour > 12 {
                            hour - 12
                        } else if hour == 0 {
                            12
                        } else {
                            hour
                        }
                    }
                    'H' => i64::from(dt.hour()),
                    'm' => i64::from(dt.minute()),
                    _ => i64::from(dt.second()),
                };
                if repeat == 2 {
                    out.push_str(&format!("{value:02}"));
                } else {
                    out.push_str(&value.to_string());
                }
            }
            'a' | 'A' => {
                // amText / pmText: "AM" / "PM" in both locales.
                let text = if dt.hour() < 12 { "AM" } else { "PM" };
                let next = chars.get(i + 1).copied();
                repeat = if matches!(next, Some('p' | 'P')) {
                    2
                } else {
                    1
                };
                if c == 'A' && (repeat == 1 || next == Some('P')) {
                    out.push_str(text);
                } else if c == 'a' && (repeat == 1 || next == Some('p')) {
                    out.push_str(&text.to_lowercase());
                } else {
                    out.push_str(text);
                }
            }
            'z' => {
                repeat = repeat.min(3);
                let mut ms = format!("{:03}", dt.millisecond());
                if repeat != 3 {
                    // The fraction of the second without (up to two) trailing zeros.
                    for _ in 0..2 {
                        if ms.ends_with('0') {
                            ms.pop();
                        }
                    }
                }
                out.push_str(&ms);
            }
            't' => {
                // The time zone: none (a wall-clock time).
                repeat = repeat.min(4);
            }
            _ => {
                for _ in 0..repeat {
                    out.push(c);
                }
            }
        }
        i += repeat;
    }
    wrote.then_some(out)
}

/// Qt's `qt_readEscapedFormatString`: the text of a quoted part starting at `chars[*i] == '\''`
/// (`None`: Qt's null string, for a `'` at the end).
fn read_quoted(chars: &[char], i: &mut usize) -> Option<String> {
    *i += 1;
    if *i == chars.len() {
        return None;
    }
    if chars[*i] == '\'' {
        // '' outside a quoted string
        *i += 1;
        return Some("'".to_string());
    }
    let mut out = String::new();
    while *i < chars.len() {
        if chars[*i] == '\'' {
            if chars.get(*i + 1) == Some(&'\'') {
                out.push('\'');
                *i += 2;
            } else {
                break;
            }
        } else {
            out.push(chars[*i]);
            *i += 1;
        }
    }
    if *i < chars.len() {
        *i += 1;
    }
    Some(out)
}

/// Qt's `timeFormatContainsAP`: an `a` / `A` outside quotes.
fn contains_ap(chars: &[char]) -> bool {
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' {
            read_quoted(chars, &mut i);
            continue;
        }
        if chars[i] == 'a' || chars[i] == 'A' {
            return true;
        }
        i += 1;
    }
    false
}

/// Replacement for one variable; `None` keeps the placeholder as written.
fn resolve_var(name: &str, arg: &str, vars: &TemplateVars<'_>) -> Option<String> {
    let locale = qt_locale_of(vars.locale);
    let format =
        |dt: DateTime| format_qt(dt, if arg.is_empty() { "yyyy-MM-dd" } else { arg }, locale);
    let today = vars.now.date();
    match name {
        "date" => format(vars.now),
        "time" => format_qt(vars.now, if arg.is_empty() { "HH:mm" } else { arg }, locale),
        "title" => Some(vars.title.to_string()),
        "weekday" => Some(
            weekday_name(
                i64::from(day_of_week(today)),
                vars.locale,
                NameForm::Nominative,
            )
            .to_string(),
        ),
        "month" if arg.is_empty() => Some(
            month_name(i64::from(today.month()), vars.locale, NameForm::Nominative).to_string(),
        ),
        "week" if arg.is_empty() => Some(today.iso_week_date().week().to_string()),
        "end" => {
            let end = match vars.end {
                Some(end) => end.to_datetime(vars.now.time()),
                None => vars.now,
            };
            format(end)
        }
        _ => None,
    }
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// PCRE's `\s` without Unicode properties.
fn is_pcre_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

fn is_id_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

/// One variable matched at `at` (`tpl[at..]` starts with `{{`).
enum Matched {
    /// `{{name}}` / `{{name:argument}}`: the name's and the argument's ranges.
    Builtin {
        name: (usize, usize),
        arg: Option<(usize, usize)>,
    },
    /// `{{extension/name arguments}}`.
    Extension {
        id: (usize, usize),
        name: (usize, usize),
        args: Option<(usize, usize)>,
    },
}

/// The variable at `at` and the end of its match, or `None`.
fn match_at(tpl: &str, at: usize) -> Option<(Matched, usize)> {
    let b = tpl.as_bytes();
    let n = b.len();
    let mut i = at + 2;
    while i < n && is_blank(b[i]) {
        i += 1;
    }
    let start = i;
    // `([A-Za-z]+)[ \t]*(?::([^}\r\n]*))?\}\}`
    let mut j = start;
    while j < n && b[j].is_ascii_alphabetic() {
        j += 1;
    }
    if j > start {
        let name = (start, j);
        let mut k = j;
        while k < n && is_blank(b[k]) {
            k += 1;
        }
        let mut arg = None;
        if k < n && b[k] == b':' {
            let from = k + 1;
            let mut e = from;
            while e < n && !matches!(b[e], b'}' | b'\r' | b'\n') {
                e += 1;
            }
            arg = Some((from, e));
            k = e;
        }
        if b[k..].starts_with(b"}}") {
            return Some((Matched::Builtin { name, arg }, k + 2));
        }
    }
    // `([A-Za-z0-9_-]+)/([^\s{}/]+)(?:[ \t]+([^}\r\n]*))?\}\}`
    let mut j = start;
    while j < n && is_id_byte(b[j]) {
        j += 1;
    }
    if j == start || j >= n || b[j] != b'/' {
        return None;
    }
    let id = (start, j);
    let name_from = j + 1;
    let mut k = name_from;
    while k < n && !is_pcre_space(b[k]) && !matches!(b[k], b'{' | b'}' | b'/') {
        k += 1;
    }
    if k == name_from {
        return None;
    }
    let name = (name_from, k);
    if b[k..].starts_with(b"}}") {
        return Some((
            Matched::Extension {
                id,
                name,
                args: None,
            },
            k + 2,
        ));
    }
    if k < n && is_blank(b[k]) {
        while k < n && is_blank(b[k]) {
            k += 1;
        }
        let from = k;
        while k < n && !matches!(b[k], b'}' | b'\r' | b'\n') {
            k += 1;
        }
        if b[k..].starts_with(b"}}") {
            return Some((
                Matched::Extension {
                    id,
                    name,
                    args: Some((from, k)),
                },
                k + 2,
            ));
        }
    }
    None
}

/// Fill a template. `{{date}}` = yyyy-MM-dd, `{{time}}` = HH:mm, `{{date:FORMAT}}` /
/// `{{time:FORMAT}}` take Qt date-time format strings (names in the UI language: Polish "środa,
/// 14 października 2026"), `{{weekday}}` is the localised weekday name, `{{title}}` the page title
/// (not expanded again), `{{month}}` the month's name as a heading has it ("listopad",
/// "November"; Qt's MMMM writes "listopada"), `{{week}}` the ISO week number of `now`'s day,
/// `{{end}}` / `{{end:FORMAT}}` the period's last day (`vars.end`; else `now`'s day) like
/// `{{date}}`. `{{cursor}}` is removed and its first byte offset returned. Variable names are
/// case-insensitive and may have blanks inside the braces; unknown variables are left as written.
/// `{{<extension>/<name> arguments}}` (an id of letters, digits, `-` and `_`, a name as
/// [`is_macro_name`] takes it, arguments up to the `}}` on the same line) is `vars.variable`'s; a
/// macro, `{{ext:…}}`, is no template variable: it stays as written, alive in the note made from
/// the template.
pub fn apply_template(tpl: &str, vars: &TemplateVars<'_>) -> TemplateResult {
    let mut out = TemplateResult::default();
    let mut last = 0;
    let mut search = 0;
    while let Some(found) = tpl.get(search..).and_then(|rest| rest.find("{{")) {
        let at = search + found;
        let Some((matched, end)) = match_at(tpl, at) else {
            search = at + 1;
            continue;
        };
        out.text.push_str(&tpl[last..at]);
        last = end;
        search = end;
        let written = &tpl[at..end];
        match matched {
            Matched::Extension { id, name, args } => {
                let name = tpl[name.0..name.1].trim();
                let value = match vars.variable {
                    Some(variable) if is_macro_name(name) => variable(
                        &tpl[id.0..id.1].to_ascii_lowercase(),
                        name,
                        args.map_or("", |(f, t)| tpl[f..t].trim()),
                    ),
                    _ => None,
                };
                out.text.push_str(value.as_deref().unwrap_or(written));
            }
            Matched::Builtin { name, arg } => {
                let name = tpl[name.0..name.1].to_ascii_lowercase();
                if name == "cursor" {
                    out.cursor.get_or_insert(out.text.len());
                    continue;
                }
                let arg = arg.map_or("", |(f, t)| tpl[f..t].trim());
                match resolve_var(&name, arg, vars) {
                    Some(value) => out.text.push_str(&value),
                    None => out.text.push_str(written),
                }
            }
        }
    }
    out.text.push_str(&tpl[last..]);
    out
}
