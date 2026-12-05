//! Translated texts of database views (messages_p.h / messages.cpp): column names, summaries,
//! errors, notices. The English source texts of the C++'s `QCoreApplication::translate(
//! "brulion::Views", …)` calls, translated through the host's [`Translate`] (R12) and filled in as
//! `QString::arg` does.

use brulion_dataview::Translate;
use brulion_index::Tr;
use brulion_index::query::QueryColumnKind;
use brulion_index::tr::fill;

/// The translation context of the module's texts.
pub const CONTEXT: &str = "brulion::Views";

fn t(tr: &dyn Translate, source: &str) -> String {
    tr.translate(CONTEXT, source, None)
}

fn a(tr: &dyn Translate, source: &str, args: &[String]) -> String {
    fill(&t(tr, source), args)
}

/// A message of another module ([`Tr`]: the query's labels) through the same translator.
pub fn tr_text(tr: &dyn Translate, m: &Tr) -> String {
    fill(&tr.translate(m.context, m.source, None), &m.args)
}

/// The header of a built-in column ("Title", "Status", …); "" for properties and formulas.
pub fn column_label(tr: &dyn Translate, kind: QueryColumnKind) -> String {
    use QueryColumnKind as K;
    let s = match kind {
        K::Title => "Title",
        K::Path => "Path",
        K::Folder => "Folder",
        K::Tags => "Tags",
        K::Modified => "Modified",
        K::Size => "Size",
        K::Date => "Date",
        K::Text => "Text",
        K::Status => "Status",
        K::Priority => "Priority",
        K::Due => "Due",
        K::Scheduled => "Scheduled",
        K::Start => "Start",
        K::Done => "Done",
        K::Created => "Created",
        K::Property | K::Formula => return String::new(),
    };
    t(tr, s)
}

/// The name of a summary function ("Sum", …); an unknown one as it is.
pub fn summary_name(tr: &dyn Translate, function: &str) -> String {
    let s = match function {
        "sum" => "Sum",
        "average" => "Average",
        "median" => "Median",
        "min" => "Min",
        "max" => "Max",
        "range" => "Range",
        "stddev" => "Std. deviation",
        "count" => "Count",
        "empty" => "Empty",
        "filled" => "Filled",
        "unique" => "Unique",
        "checked" => "Checked",
        "unchecked" => "Unchecked",
        "earliest" => "Earliest",
        "latest" => "Latest",
        _ => return function.to_owned(),
    };
    t(tr, s)
}

pub fn summary_without_column(tr: &dyn Translate, column: &str) -> String {
    a(
        tr,
        "The summary of “%1” names a column the view does not show: add it to columns:.",
        &[column.to_owned()],
    )
}

pub fn formula_error(tr: &dyn Translate, column: &str, message: &str) -> String {
    a(
        tr,
        "Column “%1”: %2",
        &[column.to_owned(), message.to_owned()],
    )
}

/// "%n day(s)" (plural forms by `n`).
pub fn days(tr: &dyn Translate, n: i64) -> String {
    tr.translate(CONTEXT, "%n day(s)", Some(n))
}

pub fn map_as_table(tr: &dyn Translate) -> String {
    t(tr, "Map views are shown as a table: Brulion has no maps.")
}

pub fn unknown_view_type(tr: &dyn Translate, kind: &str) -> String {
    a(
        tr,
        "The view type “%1” is not supported: shown as a table.",
        &[kind.to_owned()],
    )
}

pub fn board_needs_group(tr: &dyn Translate) -> String {
    t(
        tr,
        "A board needs a group: its columns are the values of a property (group:status, groupBy). Shown as a table.",
    )
}

pub fn board_without_drops(tr: &dyn Translate) -> String {
    t(
        tr,
        "Cards cannot be moved between these columns: nothing in the notes holds their value.",
    )
}

pub fn not_yaml(tr: &dyn Translate) -> String {
    t(
        tr,
        "This base is not a YAML mapping (filters, formulas, properties, views).",
    )
}

pub fn no_views(tr: &dyn Translate) -> String {
    t(tr, "This base has no views.")
}

/// "View %1: %2" — two `.arg()` calls in the C++ (the number first).
pub fn bad_view(tr: &dyn Translate, number: usize, message: &str) -> String {
    let first = fill(&t(tr, "View %1: %2"), &[number.to_string()]);
    fill(&first, &[message.to_owned()])
}

pub fn bad_filter(tr: &dyn Translate, place: &str, message: &str) -> String {
    a(
        tr,
        "Filter “%1”: %2",
        &[place.to_owned(), message.to_owned()],
    )
}

pub fn bad_formula(tr: &dyn Translate, name: &str, message: &str) -> String {
    a(
        tr,
        "Formula “%1”: %2",
        &[name.to_owned(), message.to_owned()],
    )
}

pub fn circular_formula(tr: &dyn Translate, name: &str) -> String {
    a(
        tr,
        "Formula “%1” refers to itself (through other formulas).",
        &[name.to_owned()],
    )
}

pub fn unknown_summary(tr: &dyn Translate, name: &str) -> String {
    a(tr, "Unknown summary “%1”.", &[name.to_owned()])
}

pub fn unsupported_key(tr: &dyn Translate, key: &str) -> String {
    a(
        tr,
        "“%1” is not supported and is left out.",
        &[key.to_owned()],
    )
}

pub fn block_key_not_ascii(tr: &dyn Translate, key: &str) -> String {
    a(
        tr,
        "“%1” cannot be a block property: a key:: line uses the letters A–Z, digits, - and _.",
        &[key.to_owned()],
    )
}

pub fn not_editable(tr: &dyn Translate) -> String {
    t(tr, "This cell cannot be changed here.")
}

pub fn invalid_value(tr: &dyn Translate, kind: &str) -> String {
    a(
        tr,
        "That is no valid value for a %1 property.",
        &[kind.to_owned()],
    )
}

pub fn yaml_not_editable(tr: &dyn Translate) -> String {
    t(
        tr,
        "The base's YAML cannot be changed safely here (a flow mapping or an unusual layout): edit the file as text.",
    )
}

pub fn no_value(tr: &dyn Translate) -> String {
    t(tr, "No value")
}

pub fn file_name(tr: &dyn Translate) -> String {
    t(tr, "Name")
}
