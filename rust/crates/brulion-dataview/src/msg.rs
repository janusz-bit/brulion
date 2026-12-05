//! Texts for the user (messages.cpp): the English source texts of the C++'s
//! `QCoreApplication::translate("brulion::Dataview", …)` calls (and three of "brulion::Bases"),
//! translated through a [`Translate`] the host gives (R12; [`English`] without one), their
//! arguments filled in as `QString::arg` does ([`brulion_index::tr::fill`]).

use brulion_index::tr::fill;

/// The translation context of the module's texts.
pub const CONTEXT: &str = "brulion::Dataview";
/// The context of Bases' own texts ("in %1", "%1 ago", "a few seconds", regular expressions).
pub const BASES_CONTEXT: &str = "brulion::Bases";

/// Translates a source text: `QCoreApplication::translate(context, source, nullptr, n)`. With `n`
/// the text's `%n` is replaced by it (the plural forms of a catalog chosen by it).
pub trait Translate {
    fn translate(&self, context: &str, source: &str, n: Option<i64>) -> String;
}

/// No catalog: the source text, `%n` replaced by the number (what Qt does without a translator) —
/// but for a negative number, which Qt's `replacePercentN` leaves as "%n" (a duration of more than
/// 2^31 days wraps the C++'s `int` and shows "%n day(s)").
#[derive(Debug, Clone, Copy, Default)]
pub struct English;

impl Translate for English {
    fn translate(&self, _context: &str, source: &str, n: Option<i64>) -> String {
        match n {
            Some(n) if n >= 0 => source.replace("%n", &n.to_string()),
            _ => source.to_owned(),
        }
    }
}

/// A message of a query or an expression that failed (parsing or running), as a value: rendered
/// with [`Msg::text`] (translated) or [`Msg::english`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    AtLine(i32, Box<Msg>),
    EmptyQuery,
    ExpectedQueryType(String),
    CalendarNeedsDate,
    CalendarWithoutId,
    UnknownCommand(String),
    FromNotFirst,
    BadSource(String),
    CsvNotSupported,
    BadLimit(String, i32),
    UnclosedString,
    UnclosedLink,
    ExpectedExpression(String),
    ExpectedClosing(String, String),
    ExpectedName(String),
    Unexpected(String),
    UnknownFunction(String),
    UnsupportedFunction(String),
    WrongArgumentCount(String),
    TooDeep,
    TooLong(i32),
    ValueTooDeep(i32),
    ValueTooLarge(i64, i64),
    ResultTooLarge(i64, i64),
    BadDate(String),
    BadDuration(String),
    TooCostly,
    TooManyRows(i32),
    NotAFunction(String),
    /// Bases: a regular expression literal.
    RegexNotSupported,
}

impl Msg {
    /// The message in English (no catalog), byte for byte the C++'s.
    pub fn english(&self) -> String {
        self.text(&English)
    }

    /// The message translated by `tr`.
    pub fn text(&self, tr: &dyn Translate) -> String {
        let t = |source: &str| tr.translate(CONTEXT, source, None);
        let a = |source: &str, args: &[String]| fill(&t(source), args);
        match self {
            Msg::AtLine(line, inner) => a("Line %1: %2", &[line.to_string(), inner.text(tr)]),
            Msg::EmptyQuery => t("Write a query, e.g. LIST FROM #projekt or TASK WHERE !completed."),
            Msg::ExpectedQueryType(found) => a(
                "A Dataview query starts with LIST, TABLE, TASK or CALENDAR, not “%1”.",
                std::slice::from_ref(found),
            ),
            Msg::CalendarNeedsDate => {
                t("CALENDAR needs the date to show each page on, e.g. CALENDAR file.day.")
            }
            Msg::CalendarWithoutId => t("A CALENDAR has no WITHOUT ID: it shows pages on days."),
            Msg::UnknownCommand(found) => a(
                "Unknown command “%1”. Available: FROM, WHERE, SORT, GROUP BY, FLATTEN, LIMIT.",
                std::slice::from_ref(found),
            ),
            Msg::FromNotFirst => t("FROM comes once, right after LIST, TABLE or TASK."),
            Msg::BadSource(found) => a(
                "Cannot read the source “%1”. Examples: #tag, \"Folder\", [[Page]], outgoing([[Page]]).",
                std::slice::from_ref(found),
            ),
            Msg::CsvNotSupported => t("csv() sources are not supported."),
            // (.arg(max).arg(found): chained, so a %1 in `found` is not replaced again.)
            Msg::BadLimit(found, max) => fill(
                &fill(&t("LIMIT needs a whole number from 1 to %1, not “%2”."), &[max.to_string()]),
                std::slice::from_ref(found),
            ),
            Msg::UnclosedString => t("A string is not closed with \"."),
            Msg::UnclosedLink => t("A link is not closed with ]]."),
            Msg::ExpectedExpression(found) if found.is_empty() => {
                t("An expression is missing at the end.")
            }
            Msg::ExpectedExpression(found) => {
                a("Expected a value or a field, found “%1”.", std::slice::from_ref(found))
            }
            Msg::ExpectedClosing(closing, found) if found.is_empty() => {
                a("“%1” is missing at the end.", std::slice::from_ref(closing))
            }
            Msg::ExpectedClosing(closing, found) => {
                a("Expected “%1”, found “%2”.", &[closing.clone(), found.clone()])
            }
            Msg::ExpectedName(after) => a("A name is missing after %1.", std::slice::from_ref(after)),
            Msg::Unexpected(found) => a("Unexpected “%1”.", std::slice::from_ref(found)),
            Msg::UnknownFunction(name) => a("Unknown function “%1”.", std::slice::from_ref(name)),
            Msg::UnsupportedFunction(name) => a(
                "The function “%1” is not supported: Brulion does not run regular expressions or scripts from notes.",
                std::slice::from_ref(name),
            ),
            Msg::WrongArgumentCount(name) => {
                a("Wrong number of arguments for “%1”.", std::slice::from_ref(name))
            }
            Msg::TooDeep => t("The expression is nested too deeply."),
            Msg::TooLong(max) => a(
                "The expression is too long: at most %1 operators may follow one another.",
                &[max.to_string()],
            ),
            Msg::ValueTooDeep(max) => a(
                "A list, object or lambda is nested more than %1 levels deep.",
                &[max.to_string()],
            ),
            Msg::ValueTooLarge(items, chars) => fill(
                &fill(
                    &t("A value is too large: more than %1 items or %2 characters."),
                    &[items.to_string()],
                ),
                &[chars.to_string()],
            ),
            Msg::ResultTooLarge(items, chars) => fill(
                &fill(
                    &t("The results are too large: more than %1 items or %2 characters."),
                    &[items.to_string()],
                ),
                &[chars.to_string()],
            ),
            Msg::BadDate(text) => a(
                "Cannot read the date “%1”. Examples: date(today), date(2026-10-15), date(\"2026-10-15 09:30\").",
                std::slice::from_ref(text),
            ),
            Msg::BadDuration(text) => a(
                "Cannot read the duration “%1”. Examples: dur(3 days), dur(\"1h 30m\").",
                std::slice::from_ref(text),
            ),
            Msg::TooCostly => t(
                "The query takes too long to evaluate. Narrow it down with FROM or WHERE.",
            ),
            Msg::TooManyRows(max) => {
                a("The query makes more than %1 rows.", &[max.to_string()])
            }
            Msg::NotAFunction(name) => a("“%1” is not a function.", std::slice::from_ref(name)),
            Msg::RegexNotSupported => tr.translate(
                BASES_CONTEXT,
                "Regular expressions are not supported: a note from anywhere could make one run for minutes. Use contains(), startsWith() or split() with a text.",
                None,
            ),
        }
    }
}

impl std::fmt::Display for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.english())
    }
}

/// The first column of a TABLE (the page).
pub fn file_header(tr: &dyn Translate) -> String {
    tr.translate(CONTEXT, "File", None)
}

/// The first column of a grouped TABLE without a GROUP BY … AS name.
pub fn group_header(tr: &dyn Translate) -> String {
    tr.translate(CONTEXT, "Group", None)
}

/// A unit of a duration in words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Years,
    Months,
    Weeks,
    Days,
    Hours,
    Minutes,
    Seconds,
    Milliseconds,
}

/// "%n day(s)" and the like (`messages::days(n)`); `n` is the C++'s `int(n)`.
pub fn amount(tr: &dyn Translate, unit: Unit, n: i32) -> String {
    let source = match unit {
        Unit::Years => "%n year(s)",
        Unit::Months => "%n month(s)",
        Unit::Weeks => "%n week(s)",
        Unit::Days => "%n day(s)",
        Unit::Hours => "%n hour(s)",
        Unit::Minutes => "%n minute(s)",
        Unit::Seconds => "%n second(s)",
        Unit::Milliseconds => "%n millisecond(s)",
    };
    tr.translate(CONTEXT, source, Some(i64::from(n)))
}

/// Bases' "a few seconds".
pub fn few_seconds(tr: &dyn Translate) -> String {
    tr.translate(BASES_CONTEXT, "a few seconds", None)
}

/// Bases' "in %1" (`future`) or "%1 ago".
pub fn relative(tr: &dyn Translate, amount: &str, future: bool) -> String {
    let source = if future { "in %1" } else { "%1 ago" };
    fill(
        &tr.translate(BASES_CONTEXT, source, None),
        &[amount.to_owned()],
    )
}
