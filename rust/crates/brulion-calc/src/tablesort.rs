//! Sorting and filtering GFM tables (`calc/tablesort.h`, docs/SYNTAX.md §9 "Sorting and filtering
//! tables").
//!
//! A column compares by what every non-empty cell of it is: numbers as people write them, else
//! dates in the forms Brulion reads elsewhere ("2026-10-15", "15.10.2026", "15 października 2026",
//! "[[2026-10-15]]", with a time too), else text in Polish alphabetical order
//! (`brulion_text::compare_names`). A formula cell compares by its result. Empty cells go last in
//! both directions; the sort is stable. Summary rows stay where they are (see
//! [`table_summary_rows`]).

use std::cmp::Ordering;
use std::sync::OnceLock;

use fancy_regex::Regex;

use brulion_dates::{Date, DateSpec, Now, Weekday, days_to, parse_date_spec, parse_natural_date};
use brulion_text::{
    Line, compare_name_keys, compare_names, fold_key, join_lines, name_sort_key, split_lines,
    unicode_regex,
};
use brulion_util::unicode::is_digit;

use crate::CalcLocale;
use crate::evaluator::MAX_EXPRESSION_LENGTH;
use crate::numbers::{parse_locale_number, strip_inline_markup};
use crate::parser::{Direction, RefKind};
use crate::table::{TableModel, TableSpan, parse_table, replace_table};
use crate::tableedit::permute_table_rows;
use crate::tableeval::{TableEval, evaluate_table, normalized_headers, parse_table_formula};
use crate::util::{is_table_formula, to_nfc, utf16_len};
use crate::value::Scope;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Ascending,
    Descending,
}

/// How the cells of a column compare ([`table_column_kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKind {
    Number,
    Date,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableSortOptions {
    /// Numbers ("12,50" in Polish, "12.50" in English) and the day-month order of dates ("10/11").
    pub locale: CalcLocale,
    /// Dates written without a year ("15 paź", "15.10") are their next occurrence after this day;
    /// None: such cells are no dates.
    pub today: Option<Date>,
}

impl Default for TableSortOptions {
    fn default() -> Self {
        TableSortOptions {
            locale: CalcLocale::Polish,
            today: None,
        }
    }
}

/// Bounds (tables come from anywhere): a longer table is not sorted.
pub const MAX_SORT_ROWS: usize = 20000;

/// The rows the sort leaves in place: `leading` rows at the start of the body and `trailing` rows
/// at its end that summarise the others. leading + trailing ≤ rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableSummaryRows {
    pub leading: usize,
    pub trailing: usize,
}

/// What the summary rule needs to know of a formula's references: (above, below) — `above`, a
/// range of several rows or a whole column; `below`.
fn formula_reach(cell: &str, headers: &[String]) -> (bool, bool) {
    let trimmed = cell.trim();
    if !is_table_formula(trimmed) || utf16_len(&trimmed[1..]) > MAX_EXPRESSION_LENGTH {
        return (false, false);
    }
    // The references are no numbers: any locale reads them alike.
    let program = parse_table_formula(&to_nfc(&trimmed[1..]), headers, CalcLocale::Polish);
    let (mut above, mut below) = (false, false);
    for r in &program.refs {
        match r.kind {
            RefKind::Direction if r.direction == Direction::Above => above = true,
            RefKind::Direction if r.direction == Direction::Below => below = true,
            RefKind::Range if r.row1 != r.row2 => above = true, // B:B too: rows 0..i32::MAX
            _ => {}
        }
    }
    (above, below)
}

fn regexes() -> &'static (Regex, Regex, Regex) {
    static RES: OnceLock<(Regex, Regex, Regex)> = OnceLock::new();
    RES.get_or_init(|| {
        (
            unicode_regex(r"!?\[\[([^\]|]*)(?:\|([^\]]*))?\]\]"),
            unicode_regex(r"!?\[([^\]]*)\]\([^)]*\)"),
            unicode_regex(r"(?i)<br[ \t\n\x0B\x0C\r]*/?>"),
        )
    })
}

/// The light Markdown of a cell left out for comparing: links show their text.
fn plain_cell(cell: &str) -> String {
    if cell.is_empty() {
        return String::new();
    }
    if !cell.contains('[') && !cell.contains('<') {
        return strip_inline_markup(cell);
    }
    let (wiki, link, br) = regexes();
    let mut out = String::new();
    let mut last = 0;
    for m in wiki.captures_iter(cell) {
        let Ok(m) = m else { break };
        let Some(whole) = m.get(0) else { continue };
        out.push_str(&cell[last..whole.start()]);
        match m.get(2).filter(|g| !g.as_str().is_empty()) {
            Some(alias) => out.push_str(alias.as_str()),
            None => out.push_str(m.get(1).map_or("", |g| g.as_str())),
        }
        last = whole.end();
    }
    out.push_str(&cell[last..]);
    let out = link.replace_all(&out, "$1").into_owned();
    let out = br.replace_all(&out, " ").into_owned();
    strip_inline_markup(&out)
}

fn number_of(value: &str, locale: CalcLocale) -> Option<f64> {
    if value.is_empty() || utf16_len(value) > 200 {
        return None;
    }
    parse_locale_number(value, locale)
        .map(|n| n.value)
        .filter(|v| v.is_finite())
}

/// A date (and time) written in a form Brulion reads: minutes since a day 0, so dates with and
/// without a time compare in one order.
fn date_of(value: &str, options: TableSortOptions) -> Option<i64> {
    if value.is_empty() || utf16_len(value) > 80 {
        return None;
    }
    let mut v = value;
    if v.starts_with("[[") && v.ends_with("]]") && v.len() >= 4 {
        v = v[2..v.len() - 2].trim(); // a link to a day
    }
    let minutes = |spec: DateSpec| {
        let day = days_to(Date::constant(1, 1, 1), spec.date);
        let (h, m) = spec
            .time
            .map_or((0, 0), |t| (i64::from(t.hour()), i64::from(t.minute())));
        day * 1440 + h * 60 + m
    };
    if let Some(iso) = parse_date_spec(v) {
        return Some(minutes(iso));
    }
    // Only explicit dates: words like "jutro" or "piątek" in a table are text.
    let today = options.today?;
    if !v.chars().any(is_digit) {
        return None;
    }
    let found = parse_natural_date(
        v,
        &Now::floating(today.at(12, 0, 0, 0)),
        Weekday::Monday,
        options.locale,
    )?;
    if found.start != 0 || found.length != v.len() {
        return None;
    }
    Some(minutes(found.spec))
}

/// The values of a column's body cells (summary rows included).
fn column_values(model: &TableModel, eval: &TableEval, column: usize) -> Vec<String> {
    (0..model.rows.len())
        .map(|r| table_cell_value(model, eval, r, column))
        .collect()
}

fn kind_of(values: &[String], options: TableSortOptions) -> SortKind {
    if values.iter().all(String::is_empty) {
        return SortKind::Text;
    }
    // (Empty cells do not count.)
    if values
        .iter()
        .all(|v| v.is_empty() || number_of(v, options.locale).is_some())
    {
        return SortKind::Number;
    }
    if values
        .iter()
        .all(|v| v.is_empty() || date_of(v, options).is_some())
    {
        return SortKind::Date;
    }
    SortKind::Text
}

/// A filter's operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    None,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
}

fn take_operator(filter: &mut &str) -> Op {
    const OPS: [(&str, Op); 10] = [
        (">=", Op::GreaterEqual),
        ("<=", Op::LessEqual),
        ("!=", Op::NotEqual),
        ("<>", Op::NotEqual),
        ("≥", Op::GreaterEqual),
        ("≤", Op::LessEqual),
        ("≠", Op::NotEqual),
        (">", Op::Greater),
        ("<", Op::Less),
        ("=", Op::Equal),
    ];
    for (text, op) in OPS {
        if let Some(rest) = filter.strip_prefix(text) {
            *filter = rest.trim();
            return op;
        }
    }
    Op::None
}

fn compares(op: Op, c: Ordering) -> bool {
    match op {
        Op::Less => c.is_lt(),
        Op::LessEqual => c.is_le(),
        Op::Greater => c.is_gt(),
        Op::GreaterEqual => c.is_ge(),
        Op::Equal => c.is_eq(),
        Op::NotEqual => c.is_ne(),
        Op::None => true,
    }
}

fn three_way<T: PartialOrd>(a: T, b: T) -> Ordering {
    if a < b {
        Ordering::Less
    } else if b < a {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// The rows the sort leaves in place: rows at the end of the table whose formulas add up the
/// column (`above`/`powyżej`, a range of several rows, a whole column `B:B`) and rows at its start
/// reading `below`/`poniżej`.
pub fn table_summary_rows(model: &TableModel) -> TableSummaryRows {
    let n = model.rows.len();
    if n == 0 {
        return TableSummaryRows::default();
    }
    let headers = normalized_headers(&model.header);
    let reach = |r: usize| {
        model.rows[r].iter().fold((false, false), |(a, b), cell| {
            let (fa, fb) = formula_reach(cell, &headers);
            (a || fa, b || fb)
        })
    };
    let mut last = n;
    while last > 0 && reach(last - 1).0 {
        last -= 1;
    }
    let mut first = 0;
    while first < last && reach(first).1 {
        first += 1;
    }
    TableSummaryRows {
        leading: first,
        trailing: n - last,
    }
}

/// What a cell shows, for comparing: a formula's result (`eval`, when it has one for the cell),
/// else the cell's text without light Markdown (`**x**`, `[[Strona|alias]]` → alias, `[tekst](url)`
/// → tekst, `<br>` → space), trimmed.
pub fn table_cell_value(model: &TableModel, eval: &TableEval, row: usize, column: usize) -> String {
    let Some(cells) = model.rows.get(row) else {
        return String::new();
    };
    let cell = cells.get(column).map_or("", |c| c.trim());
    if is_table_formula(cell)
        && let Some(Some(value)) = eval.values.get(row).and_then(|r| r.get(column))
    {
        return value.trim().to_string();
    }
    plain_cell(cell)
}

/// The kind of column `column` (Text when it has no non-empty cell, or when out of range).
pub fn table_column_kind(
    model: &TableModel,
    eval: &TableEval,
    column: usize,
    options: TableSortOptions,
) -> SortKind {
    if column >= model.header.len() {
        return SortKind::Text;
    }
    let values = column_values(model, eval, column);
    let summary = table_summary_rows(model);
    kind_of(
        &values[summary.leading..values.len() - summary.trailing],
        options,
    )
}

/// The rows in sorted order: element i is the old index of the row that goes to position i
/// (summary rows keep theirs). Empty when `column` is out of range or the table is too long.
pub fn table_sort_order(
    model: &TableModel,
    eval: &TableEval,
    column: usize,
    order: SortOrder,
    options: TableSortOptions,
) -> Vec<usize> {
    let n = model.rows.len();
    if column >= model.header.len() || n > MAX_SORT_ROWS {
        return Vec::new();
    }
    let mut rows: Vec<usize> = (0..n).collect();
    let summary = table_summary_rows(model);
    let (from, to) = (summary.leading, n - summary.trailing);
    if to < from + 2 {
        return rows;
    }
    let values = column_values(model, eval, column);
    let kind = kind_of(&values[from..to], options);
    // The keys once per row; empty cells last in both directions.
    #[derive(Default)]
    struct Key {
        empty: bool,
        number: f64,
        date: i64,
        name: String,
    }
    let mut keys: Vec<Key> = (0..n)
        .map(|_| Key {
            empty: true,
            ..Key::default()
        })
        .collect();
    for r in from..to {
        let v = &values[r];
        if v.is_empty() {
            continue;
        }
        let k = &mut keys[r];
        k.empty = false;
        match kind {
            SortKind::Number => k.number = number_of(v, options.locale).unwrap_or(0.0),
            SortKind::Date => k.date = date_of(v, options).unwrap_or(0),
            SortKind::Text => k.name = name_sort_key(v),
        }
    }
    let descending = order == SortOrder::Descending;
    rows[from..to].sort_by(|&a, &b| {
        let (ka, kb) = (&keys[a], &keys[b]);
        if ka.empty || kb.empty {
            return ka.empty.cmp(&kb.empty); // the empty one last
        }
        let c = match kind {
            SortKind::Number => three_way(ka.number, kb.number),
            SortKind::Date => three_way(ka.date, kb.date),
            SortKind::Text => compare_name_keys(&ka.name, &values[a], &kb.name, &values[b]),
        };
        if descending { c.reverse() } else { c }
    });
    rows
}

/// The table text `table` with its rows sorted by `column`; `scope` gives the formulas their
/// variables. When no formula names a moved row by its A1 address, every row keeps its line byte
/// for byte; otherwise the A1 references follow their rows and the table is written anew. None when
/// `table` is no table, the column is out of range, the table is too long or the rows are in that
/// order already.
pub fn sort_table_text(
    table: &str,
    column: usize,
    order: SortOrder,
    options: TableSortOptions,
    scope: &Scope,
) -> Option<String> {
    let model = parse_table(table)?;
    if column >= model.header.len() || model.rows.len() > MAX_SORT_ROWS {
        return None;
    }
    let eval = evaluate_table(&model, options.locale, scope);
    let sorted = table_sort_order(&model, &eval, column, order, options);
    let mut moved = model.clone();
    let order_i32: Vec<i32> = sorted.iter().map(|&i| i as i32).collect();
    if sorted.is_empty() || !permute_table_rows(&mut moved, &order_i32) {
        return None;
    }
    let lines = split_lines(table);
    let header = lines
        .iter()
        .position(|l| !l.text.trim().is_empty())
        .unwrap_or(lines.len());
    let body = header + 2;
    let n = model.rows.len();
    if body + n > lines.len() {
        return None; // (parse_table() read the same lines)
    }
    // Every formula as it was (only the rows moved): the lines move as they are.
    let formulas_kept = (0..n).all(|i| moved.rows[i] == model.rows[sorted[i]]);
    if formulas_kept {
        let mut out: Vec<Line<'_>> = lines.clone();
        for i in 0..n {
            out[body + i].text = lines[body + sorted[i]].text;
        }
        return Some(join_lines(&out));
    }
    // The references followed their rows: the table written anew, in the text's line ending.
    let last = &lines[body + n - 1];
    let span = TableSpan {
        from: lines[header].start,
        to: last.start + last.text.len(),
        ..TableSpan::default()
    };
    Some(replace_table(table, &span, &moved))
}

/// Whether a cell showing `value` passes the filter `filter` (docs/SYNTAX.md §9): empty — every
/// cell; `> 100`, `>= 2026-01-01`, `< 5`, `<=`, `=`, `!=` (also `<>`, `≥`, `≤`, `≠`) — numbers and
/// dates by value, `=` / `!=` text as case- and diacritic-insensitive equality, `<` / `>` text
/// alphabetically, `=` alone: empty cells, `!=` alone: cells with text; `!tekst` — cells not
/// containing it; any other text — cells containing it (`zolw` finds `Żółw`).
pub fn table_value_matches(value: &str, filter: &str, options: TableSortOptions) -> bool {
    let filter = filter.trim();
    if filter.is_empty() {
        return true;
    }
    let value = value.trim();
    let mut operand = filter;
    let op = take_operator(&mut operand);
    if op == Op::None {
        if let Some(rest) = filter.strip_prefix('!')
            && !rest.is_empty()
        {
            let needle = fold_key(rest.trim());
            return needle.is_empty() || !fold_key(value).contains(&needle);
        }
        return fold_key(value).contains(&fold_key(filter));
    }
    let equality = matches!(op, Op::Equal | Op::NotEqual);
    // `=` alone: empty cells, `!=` alone: cells with text; another operator is still being typed.
    if operand.is_empty() {
        return !equality || value.is_empty() == (op == Op::Equal);
    }
    let number = number_of(operand, options.locale);
    if let Some(n) = number
        && let Some(a) = number_of(value, options.locale)
    {
        return compares(op, three_way(a, n));
    }
    let date = date_of(operand, options);
    if let Some(d) = date
        && let Some(a) = date_of(value, options)
    {
        return compares(op, three_way(a, d));
    }
    if equality {
        return (fold_key(value) == fold_key(operand)) == (op == Op::Equal);
    }
    if number.is_some() || date.is_some() || value.is_empty() {
        return false; // `> 100` on a cell that is no number
    }
    compares(op, compare_names(value, operand))
}

/// Which rows of `model` show under `filters` (one per column, "" = none; missing entries are
/// none): a row shows when every filter matches its cell. Summary rows always show.
pub fn table_rows_shown<S: AsRef<str>>(
    model: &TableModel,
    eval: &TableEval,
    filters: &[S],
    options: TableSortOptions,
) -> Vec<bool> {
    let n = model.rows.len();
    let mut shown = vec![true; n];
    let columns = filters.len().min(model.header.len());
    let active = |c: usize| !filters[c].as_ref().trim().is_empty();
    if !(0..columns).any(active) {
        return shown;
    }
    let summary = table_summary_rows(model);
    for (r, row_shown) in shown
        .iter_mut()
        .enumerate()
        .take(n - summary.trailing)
        .skip(summary.leading)
    {
        *row_shown = filters[..columns].iter().enumerate().all(|(c, filter)| {
            !active(c)
                || table_value_matches(
                    &table_cell_value(model, eval, r, c),
                    filter.as_ref(),
                    options,
                )
        });
    }
    shown
}
