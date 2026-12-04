//! Brulion's dates — the Rust side of `src/core/dates`: local wall-clock dates, natural-language
//! dates in every UI language (Polish, English, German), recurrence rules, query date
//! expressions and human formats. All dates are local wall-clock values ([`DateSpec`]), never
//! converted through UTC; supported years 1–9999.
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`names`] (`names.h`) | [`UiLocale`], [`NameForm`], [`polish_weekday_name`], [`polish_month_name`], [`weekday_name`], [`month_name`], [`long_date`], [`english_ordinal`], [`polish_plural`] |
//! | [`languages`] (`languages.h`) | [`ui_locales`], [`language_code`], [`ui_locale_for`], [`ui_locale_or`], [`ui_language`], [`language_name`], [`qt_locale_name`], [`decimal_comma`] |
//! | [`calendar`] (`local.h`, `types.h`'s `DateSpec`) | [`DateSpec`], [`parse_date_spec`], [`parse_iso_date`], [`parse_clock_time`], [`is_supported_date`], [`compare_date_specs`], [`start_of_week`] / [`end_of_week`], [`start_of_month`] / [`end_of_month`], [`sanitize_week_start`], and `QDate`'s arithmetic ([`add_days`], [`add_months`], [`add_years`], [`days_to`], [`day_of_week`]) |
//! | [`natural`] (`natural.h`) | [`parse_natural_date`], [`find_natural_dates`] → [`NaturalDate`] (spec + byte range), [`strip_natural_date`] |
//! | [`recurrence`] (`recurrence.h`) | [`RecurrenceRule`], [`parse_recurrence`], [`format_recurrence`], [`canonical_recurrence`], [`parse_weekday_list`], [`repeater_to_rule`], [`rule_to_repeater`], [`normalize_rule`], [`next_occurrence`], [`occurrences_between`] |
//! | [`expr`] (`expr.h`) | [`resolve_date_expr`] → [`DateExpr`] ([`DateRange`] or [`SpecialDate`]) |
//! | [`qt_format`] (`QLocale`'s date formats) | [`QtLocale`], [`qt_format::format_date`], [`qt_format::parse_date`], month and day names of the C and Polish locales |
//! | [`format`] (`format.h`) | [`format_human`], [`format_date_short`], [`format_date_with_weekday`], [`relative_day_word`] |
//!
//! Nothing here reads the system clock: callers pass `now` / `today`. Natural-language and
//! recurrence parsing are case- and diacritic-insensitive (`brulion_text::fold_key`).
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * Dates are `jiff::civil::Date`, always valid: where the C++ takes or returns an invalid
//!   `QDate`/`DateSpec`, this takes or returns `None`. jiff has a year 0 and ends at 9999, where
//!   `QDate` has no year 0 and goes on; results outside 1–9999 are rejected by both.
//! * `now` is a [`Now`] (a wall-clock date-time and its zone, the C++'s `QDateTime`): "za 3
//!   godziny" adds elapsed time in its zone, as `QDateTime::addSecs` does. (Not a
//!   `jiff::ZonedDateTime`: jiff's instants end hours before 10000-01-01, the C++ reads dates
//!   up to the end of 9999-12-31.)
//! * Positions ([`NaturalDate::start`], the protected mask) are UTF-8 byte offsets (R5).
//! * The patterns run on `fancy-regex` with the C++'s look-arounds; the few that only check
//!   what follows a match (the quantity after a number) are hand-written scanners.
//! * Week starts are [`jiff::civil::Weekday`]; weekday numbers in rules stay 1 = Monday … 7.

#![forbid(unsafe_code)]

pub mod calendar;
pub mod expr;
pub mod format;
pub mod languages;
pub mod names;
pub mod natural;
mod natural_matchers;
mod protect;
pub mod qt_format;
pub mod recurrence;
pub mod vocabulary;

pub use calendar::*;
pub use expr::*;
pub use format::*;
pub use languages::*;
pub use names::*;
pub use natural::{NaturalDate, Now, find_natural_dates, parse_natural_date, strip_natural_date};
pub use protect::protected_mask;
pub use qt_format::QtLocale;
pub use recurrence::*;

pub use jiff::ZonedDateTime;
pub use jiff::civil::{Date, Time, Weekday};
pub use jiff::tz::TimeZone;
