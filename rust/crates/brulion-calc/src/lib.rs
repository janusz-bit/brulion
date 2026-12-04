//! Brulion's own expression engine — the Rust side of `src/core/calc` (docs/SYNTAX.md §9): calc
//! blocks, inline calculations and GFM table formulas. A tokenizer, a Pratt parser and an
//! evaluator — no script engine, no eval. Never panics on hostile input: every problem is a
//! per-line error; input length (4000 characters per expression), nesting, recursion, list size
//! (20 000 items), string size (100 000 characters) and total work are bounded. Results are plain
//! text, never HTML.
//!
//! | Area (C++ header) | API |
//! |---|---|
//! | calc blocks, inline (`calc.h`) | [`evaluate_calc`], [`evaluate_inline`] → [`CalcLineResult`]; [`find_calc_blocks`], [`PageCalc`], [`page_scope`] |
//! | values (`value.h`) | [`Value`], [`Scope`] |
//! | numbers (`numbers.h`) | [`format_number`], [`format_unit_number`], [`format_fixed`], [`format_money`], [`parse_locale_number`], [`currency_code`], [`strip_inline_markup`] |
//! | units (`units.h`) | [`Unit`], [`UnitDef`], [`find_unit`], [`superscript`] |
//! | errors (`errors.h`) | [`CalcError`], [`CalcErrorCode`], [`boolean_word`] |
//! | tables (`table.h`) | [`TableModel`], [`parse_table`], [`serialize_table`], [`find_tables`], [`replace_table`], [`evaluate_table`] → [`TableEval`], [`display_width`], [`column_name`], [`column_index`], [`cell_name`], row and column edits |
//! | sorting, filtering (`tablesort.h`) | [`sort_table_text`], [`table_sort_order`], [`table_column_kind`], [`table_summary_rows`], [`table_value_matches`], [`table_rows_shown`] |
//!
//! The language: see `calc/calc.h` (numbers with decimal commas, units, money, percentages,
//! functions in English, Polish and German, `name = expr`, `f(x) = …`, `ans`, aggregates).
//!
//! # Differences from the C++
//!
//! * Positions (table spans, references) are UTF-8 byte offsets; limits the C++ counts in UTF-16
//!   units (expression length, display length) are still counted in them.
//! * `QString::number`'s ties-away-from-zero rounding and `QString::toDouble` are `brulion-qt`'s
//!   (`number_f`, `number_e`, `to_double`, shared with the other ports); the shortest
//!   round-trip digits of `round()` come from Rust's formatter (the same digits).
//! * Graphemes for [`display_width`] come from `unicode-segmentation` (Qt's
//!   QTextBoundaryFinder: the same UAX #29 rules).
//! * [`TableEval`] holds `None` where the C++ holds null strings; [`TableSortOptions::today`] is
//!   an `Option`; [`column_index`] returns `None` where the C++ returns -1; columns and rows are
//!   `usize` (a negative column cannot be asked for); [`page_scope`] takes `None` for the C++'s
//!   `uptoLine = -1`; [`sort_table_text`] takes the scope explicitly (the C++'s default: empty).
//! * A string [`Value`] keeps its length in UTF-16 units (what `QString::size` gives at no cost):
//!   long-string work is charged and limited as in the C++, and costs about the same.
//! * Lone surrogates cannot reach Rust strings (the lexer test feeds U+FFFD instead).
//! * The evaluator's depth limits are sized for optimised frames, as the C++'s are (calc/calc.h:
//!   about 1 MiB at the limits); debug builds compile this crate at `opt-level = 1`
//!   (rust/Cargo.toml) so that tests on 2 MiB threads hold.

#![forbid(unsafe_code)]

mod blocks;
mod calc;
mod errors;
mod evaluator;
mod lexer;
mod numbers;
mod pagescope;
mod parser;
mod table;
mod tableedit;
mod tableeval;
mod tablesort;
mod units;
mod util;
mod value;

/// The language of formatted numbers, value words and error messages: the UI language shared
/// with the dates module.
pub type CalcLocale = brulion_dates::UiLocale;

pub use calc::{CalcLineResult, evaluate_calc, evaluate_inline};
pub use errors::{CalcError, CalcErrorCode, boolean_word};
pub use numbers::{
    Currency, NBSP, NumberFormatOptions, ParsedNumber, SIGNIFICANT_DIGITS, UNIT_DECIMALS,
    currency_code, format_fixed, format_money, format_number, format_unit_number,
    parse_locale_number, strip_inline_markup,
};
pub use pagescope::{CalcBlock, PageCalc, find_calc_blocks, page_scope};
pub use parser::{column_index_of, normalize_header};
pub use table::{
    TableAlign, TableModel, TableSpan, cell_name, column_index, column_name, display_width,
    find_tables, parse_delimiter_row, parse_table, replace_table, serialize_table, split_table_row,
};
pub use tableedit::{
    insert_table_column, insert_table_row, move_table_column, move_table_row, permute_table_rows,
    remove_table_column, remove_table_row,
};
pub use tableeval::{CYCLE_MARKER, ERROR_MARKER, TableEval, evaluate_table};
pub use tablesort::{
    MAX_SORT_ROWS, SortKind, SortOrder, TableSortOptions, TableSummaryRows, sort_table_text,
    table_cell_value, table_column_kind, table_rows_shown, table_sort_order, table_summary_rows,
    table_value_matches,
};
pub use units::{Dimension, Unit, UnitDef, UnitFactor, find_quantity_unit, find_unit, superscript};
pub use util::{is_identifier, sanitize_identifier};
pub use value::{Scope, Value, ValueType};
