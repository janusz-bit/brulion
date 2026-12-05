//! Obsidian Dataview queries — the body of a ```` ```dataview ```` block (docs/SYNTAX.md §10
//! "Dataview queries"), `src/core/dataview` ported: the Dataview Query Language read by our own
//! parser ([`parse_query`]) and run against the index ([`run_query`]); its expressions
//! ([`parse_expression`], [`Evaluator`]: the formulas of query views and Obsidian Bases'
//! expressions, translated into the same evaluator); inline queries ([`evaluate_inline`]).
//! Read-only, and nothing from a note runs as a script.
//!
//! ```text
//! TABLE file.mtime AS "Changed", status, length(file.tasks) AS Tasks
//! FROM #projekt AND "Projekty" AND -"Projekty/Archiwum"
//! WHERE status != "done" AND (due <= date(today) + dur(7 days) OR !due)
//! SORT due ASC, file.name
//! LIMIT 20
//! ```
//!
//! The C++ is the specification until the facade (docs/RUST.md): the differential oracle
//! (`tests/oracle/`, `tests/qt_oracle.txt.gz`) runs generated notebooks, queries and expressions
//! through both and compares the rendered results byte for byte.
//!
//! ## The design
//!
//! * **Objects take the run's context.** The C++'s page, file and task objects hold a pointer to
//!   their run's `Context` and compute fields when asked; here [`Object::field`] and
//!   [`Object::keys`] are handed the [`Context`] (`&mut`), so values hold no borrow and outlive
//!   nothing. Everything that reads an object's fields — ordering, equality, truthiness, values as
//!   text — takes the context too.
//! * **Errors are values.** The C++ throws `EvalError` (a translated message, or none for "too
//!   costly") and `ParseError`; here every step returns `Result<_, EvalError>` and the messages are
//!   [`Msg`] values, translated at the edge through the [`Translate`] the host gives in
//!   [`Options::translate`] ([`English`]: the C++'s source texts, as Qt gives them without a
//!   catalog — "6 day(s)").
//! * **No clock, no system time zone (R7).** `Options::now` is the host's time (the C++ reads the
//!   clock when it is invalid) and `Options::time_zone` the zone local wall-clock times are in (the
//!   C++ uses the system's). Bases' `random()` calls `Options::random` (0 without one).
//! * **Dates** are a wall-clock time not yet placed in the zone or an instant ([`DateAt`]); a
//!   local `QDateTime` resolves a wall-clock time when it is made (a time in a DST gap moves
//!   forward, one in an overlap is the earlier), here when it is read, with the same result.
//! * **Texts are UTF-8 (R5), measured as Qt measures them**: `length()`, `substring()`,
//!   `padleft()`, `truncate()`, `slice()` and the limits count UTF-16 code units ([`Text`] keeps
//!   the count).
//!
//! ## Where it matches Qt on purpose
//!
//! * `QString::toLower`/`toUpper`/`trimmed`/`simplified`, `QString::number(…, 'g', 12)` and
//!   `'f'`, `QString::toDouble`, `QDate::fromString(…, Qt::ISODate)`, `QTime::fromString(…,
//!   "HH:mm[:ss]")`, `QLocale::c()`'s month and day names (also the narrow ones) and
//!   `QLocale::toDate` come from the shared crates (`brulion-qt`, `brulion-util`, `brulion-dates`).
//! * Strings order by `text::compareNames`, then by UTF-16 code units; paths of a FROM sort by
//!   UTF-16 code units.
//! * The C++'s regular expressions (`\d`, `\s` without Unicode properties: ASCII digits and
//!   PCRE's six blanks) are hand-written matchers with the same matches, bounds included.
//! * `std::llround` of NaN or of a value past `i64` gives `i64::MIN`, as on x86-64.
//!
//! ## Differences
//!
//! * Lone surrogates cannot reach Rust. What the C++ shows of them is matched — a cut inside a
//!   surrogate pair (`substring`, `slice`, `padleft`'s fill, `truncate`) and `reverse()` drop the
//!   halves, as `toUtf8()` drops the C++'s — but values made of them differ inside: `split(s, "")`
//!   keeps a character outside the BMP whole (two halves in Qt), and `length()` of a cut text
//!   counts no half.
//! * Dates beyond the years jiff knows (±9999) are null (Qt goes on to years far beyond).
//! * `date(text, format)`: date-only formats are read by `brulion-dates`' `parse_date`, which takes
//!   either name form for `MMM` / `MMMM` and no sign before a year, where `QLocale::toDateTime`
//!   differs (`date("15 October 2026", "d MMM yyyy")` is a date here, null in the C++); time fields
//!   are read strictly (one or two ASCII digits, two for a doubled letter, AM/PM in any case).
//! * A sort with a comparator that is no order (a lambda's) may order differently (a merge sort
//!   here, `std::stable_sort` there); lambdas compare by address, which differs between the two.
//! * Steps: comparisons inside sorts take different counts of calls, so a query at the edge of
//!   `max_steps` may stop at another point (the same message).
//! * `title()` upper-cases a letter by its simple mapping as `QChar::toUpper`, except the few
//!   whose full mapping is several characters (Greek with ypogegrammeni), which stay.
#![forbid(unsafe_code)]

pub mod ast;
pub mod bases;
pub mod context;
pub mod eval;
pub mod expression;
pub mod functions;
pub mod inline;
pub mod msg;
mod objects;
pub mod parse;
pub mod run;
pub mod value;

pub use ast::{Query, QueryType};
pub use context::{Context, EvalError, Options};
pub use eval::{compare, equals, format_date, format_duration, format_number};
pub use expression::{Evaluator, Expression, Syntax, parse_expression};
pub use inline::{InlineKind, InlineValue, evaluate_inline, is_calendar_query};
pub use msg::{English, Msg, Translate};
pub use parse::parse_query;
pub use run::{Group, QueryResult, Row, run_query, to_markdown, to_plain_text};
pub use value::{
    DateAt, DateValue, Duration, LinkValue, MAX_TEXT_LENGTH, MAX_VALUE_DEPTH, MAX_VALUE_ITEMS,
    Object, Text, Value, canonical_key, parse_date, parse_duration,
};

/// Rows returned when the query has no LIMIT (the total still counts them all).
pub const DEFAULT_ROW_LIMIT: i32 = 500;
/// Most rows a query may make.
pub const MAX_ROWS: i32 = 100_000;
/// The deepest expression or FROM source parse_query() accepts.
pub const MAX_EXPRESSION_DEPTH: i32 = 256;
/// Parentheses, calls, lists, lambdas, indexes and `-` / `!` nested in one another.
pub const MAX_EXPRESSION_NESTING: i32 = 64;
/// GROUP BY commands a query may apply.
pub const MAX_GROUPINGS: i32 = 64;
