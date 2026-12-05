//! A chart's numbers from its page (C++ `data.cpp`): a table, a calc block or a query's groups;
//! and its text alternative.

use brulion_calc::{
    CalcLocale, NumberFormatOptions, Scope, TableEval, TableModel, column_index, evaluate_calc,
    evaluate_table, find_calc_blocks, find_tables, format_number, page_scope, parse_locale_number,
    parse_table, table_cell_value, table_summary_rows,
};
use brulion_text::fold_key;
use brulion_util::strings::utf16_len;

use crate::{
    Data, DataResult, Error, ErrorCode, PageSources, Series, SourceCalc, SourceKind, SourceTable,
    Spec, Translate, Type, cut_at, limits, type_name,
};

fn cap_label(text: &str) -> String {
    let t = brulion_qt::simplified(text);
    if utf16_len(&t) > limits::MAX_LABEL_LENGTH {
        return format!("{}…", cut_at(&t, limits::MAX_LABEL_LENGTH - 1));
    }
    t
}

/// `text` with every `<br\s*/?>` (any case; PCRE2's ASCII `\s`) a space.
fn breaks_to_spaces(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut i = 0;
    while i + 3 <= bytes.len() {
        if bytes[i] == b'<'
            && bytes[i + 1].eq_ignore_ascii_case(&b'b')
            && bytes[i + 2].eq_ignore_ascii_case(&b'r')
        {
            let mut j = i + 3;
            while j < bytes.len()
                && matches!(bytes[j], b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
            {
                j += 1;
            }
            if bytes.get(j) == Some(&b'/') {
                j += 1;
            }
            if bytes.get(j) == Some(&b'>') {
                out.push_str(&text[last..i]);
                out.push(' ');
                last = j + 1;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[last..]);
    out
}

/// A table's text as a label (a header, a cell): what it shows — its inline Markdown reduced as
/// "Copy as plain text" does (`strip_inline_markup`), a line break `<br>` a space — capped.
fn plain_label(text: &str) -> String {
    if text.contains('<') {
        cap_label(&brulion_markdown::strip_inline_markup(&breaks_to_spaces(
            text,
        )))
    } else {
        cap_label(&brulion_markdown::strip_inline_markup(text))
    }
}

/// The label of a table cell: a formula's result, else the cell's text as it shows.
fn cell_label(model: &TableModel, eval: &TableEval, row: usize, column: usize) -> String {
    let cell = model.rows[row].get(column).map_or("", |c| c.trim());
    if cell.starts_with('=') {
        return cap_label(&table_cell_value(model, eval, row, column));
    }
    plain_label(cell)
}

/// A value of a chart: a finite number not beyond `limits::MAX_MAGNITUDE`, else NaN (a gap).
fn value_of(text: &str, locale: CalcLocale) -> f64 {
    if text.is_empty() || utf16_len(text) > 200 {
        return f64::NAN;
    }
    match parse_locale_number(text, locale) {
        Some(n) if n.value.is_finite() && n.value.abs() <= limits::MAX_MAGNITUDE => n.value,
        _ => f64::NAN,
    }
}

fn clean(v: f64) -> f64 {
    if v.is_finite() && v.abs() <= limits::MAX_MAGNITUDE {
        v
    } else {
        f64::NAN
    }
}

/// The column named `name`: a header (case- and diacritic-insensitive, light Markdown left out),
/// else column letters ("B").
fn find_column(model: &TableModel, name: &str) -> Option<usize> {
    let key = fold_key(name);
    if let Some(c) = model
        .header
        .iter()
        .position(|h| fold_key(&brulion_calc::strip_inline_markup(h)) == key)
    {
        return Some(c);
    }
    match column_index(name.trim()) {
        Some(letters) if letters >= 0 && (letters as usize) < model.header.len() => {
            Some(letters as usize)
        }
        _ => None,
    }
}

/// The calc variables of the calc blocks above `line` (`PageSources::scope_at` unset).
fn scope_above(page: &PageSources, line: usize) -> Scope {
    if let Some(scope_at) = &page.scope_at {
        return scope_at(line);
    }
    let mut scope = Scope::default();
    for c in &page.calcs {
        if c.line < line {
            evaluate_calc(&c.source, &mut scope, page.locale);
        }
    }
    scope
}

trait AtLine {
    fn line(&self) -> usize;
}

impl AtLine for SourceTable {
    fn line(&self) -> usize {
        self.line
    }
}

impl AtLine for SourceCalc {
    fn line(&self) -> usize {
        self.line
    }
}

/// `index` among `items` (0: the last one above `chart_line`).
fn pick<T: AtLine>(items: &[T], index: usize, chart_line: usize) -> Option<&T> {
    if index > 0 {
        return items.get(index - 1);
    }
    items.iter().filter(|item| item.line() < chart_line).last()
}

fn fail(code: ErrorCode, line: usize, detail: impl Into<String>) -> DataResult {
    DataResult {
        data: Data::default(),
        error: Some(Error {
            code,
            line,
            detail: detail.into(),
        }),
    }
}

fn index_detail(spec: &Spec) -> String {
    if spec.source_index > 0 {
        spec.source_index.to_string()
    } else {
        String::new()
    }
}

fn from_table(spec: &Spec, page: &PageSources) -> DataResult {
    let table = pick(&page.tables, spec.source_index, page.chart_line);
    let model = match table.and_then(|t| parse_table(&t.text)) {
        Some(m) if !m.header.is_empty() => m,
        _ => return fail(ErrorCode::NoTable, spec.source_line, index_detail(spec)),
    };
    let table = table.expect("a parsed table");
    let summary = table_summary_rows(&model);
    let first = summary.leading;
    let last = model.rows.len().saturating_sub(summary.trailing); // exclusive
    if last.saturating_sub(first) > limits::MAX_POINTS {
        return fail(ErrorCode::TooLarge, 0, "points");
    }
    let formulas = model
        .rows
        .iter()
        .any(|row| row.iter().any(|c| c.trim().starts_with('=')));
    let scope = if formulas {
        scope_above(page, table.line)
    } else {
        Scope::default()
    };
    let eval = evaluate_table(&model, page.locale, &scope);
    let columns = model.header.len();
    let rows = first..last.max(first);

    // The labels' column: `x`, else the first one (none when the table has only one column).
    let mut x_column = (columns > 1).then_some(0);
    if !spec.x.is_empty() {
        match find_column(&model, &spec.x) {
            Some(c) => x_column = Some(c),
            None => return fail(ErrorCode::UnknownColumn, spec.x_line, spec.x.clone()),
        }
    }
    let mut y_columns: Vec<usize> = Vec::new();
    if !spec.y.is_empty() {
        for name in &spec.y {
            match find_column(&model, name) {
                Some(c) if !y_columns.contains(&c) => y_columns.push(c),
                Some(_) => {}
                None => return fail(ErrorCode::UnknownColumn, spec.y_line, name.clone()),
            }
        }
        if y_columns.len() > limits::MAX_SERIES {
            return fail(ErrorCode::TooLarge, spec.y_line, "series");
        }
    } else {
        // Every other column whose filled cells are mostly numbers.
        for c in 0..columns {
            if y_columns.len() >= limits::MAX_SERIES {
                break;
            }
            if Some(c) == x_column {
                continue;
            }
            let (mut filled, mut numbers) = (0, 0);
            for r in rows.clone() {
                let v = table_cell_value(&model, &eval, r, c);
                if v.is_empty() {
                    continue;
                }
                filled += 1;
                if !value_of(&v, page.locale).is_nan() {
                    numbers += 1;
                }
            }
            if numbers > 0 && numbers * 2 >= filled {
                y_columns.push(c);
            }
        }
    }
    if y_columns.is_empty() {
        return fail(ErrorCode::NoValues, 0, "");
    }

    let mut data = Data::default();
    if let Some(x) = x_column {
        data.labels_name = plain_label(&model.header[x]);
    }
    for r in rows.clone() {
        data.labels.push(match x_column {
            Some(x) => cell_label(&model, &eval, r, x),
            None => (r - first + 1).to_string(),
        });
    }
    let mut any = false;
    for &c in &y_columns {
        let mut s = Series {
            name: plain_label(&model.header[c]),
            values: Vec::new(),
        };
        for r in rows.clone() {
            let v = value_of(&table_cell_value(&model, &eval, r, c), page.locale);
            any = any || !v.is_nan();
            s.values.push(v);
        }
        data.series.push(s);
    }
    if !any {
        return fail(ErrorCode::NoValues, 0, "");
    }
    DataResult { data, error: None }
}

fn is_aggregate_line(input: &str) -> bool {
    matches!(
        fold_key(input.trim()).as_str(),
        "sum" | "total" | "suma" | "razem" | "avg" | "average" | "mean" | "srednia"
    )
}

/// The text of a calc line without its comment, for a label.
fn line_label(input: &str) -> String {
    let mut t = input;
    for mark in ["//", "#"] {
        if let Some(at) = t.find(mark)
            && at > 0
        {
            t = &t[..at];
        }
    }
    t.trim().to_owned()
}

fn from_calc(spec: &Spec, page: &PageSources) -> DataResult {
    let Some(block) = pick(&page.calcs, spec.source_index, page.chart_line) else {
        return fail(ErrorCode::NoCalc, spec.source_line, index_detail(spec));
    };
    let mut scope = scope_above(page, block.line);
    let results = evaluate_calc(&block.source, &mut scope, page.locale);
    let mut data = Data::default();
    let mut s = Series::default();
    for r in &results {
        let Some(numeric) = r.numeric else { continue };
        if r.has_error() || is_aggregate_line(&r.input) {
            continue;
        }
        let v = clean(numeric);
        if v.is_nan() {
            continue;
        }
        if data.labels.len() >= limits::MAX_POINTS {
            return fail(ErrorCode::TooLarge, 0, "points");
        }
        let label = if !r.label.is_empty() {
            r.label.clone()
        } else if !r.assigned.is_empty() {
            r.assigned.clone()
        } else {
            line_label(&r.input)
        };
        data.labels.push(cap_label(&label));
        s.values.push(v);
    }
    if s.values.is_empty() {
        return fail(ErrorCode::NoValues, 0, "");
    }
    data.series.push(s);
    DataResult { data, error: None }
}

fn from_query(spec: &Spec, page: &PageSources) -> DataResult {
    let Some(run_query) = &page.run_query else {
        return fail(ErrorCode::QueryUnavailable, spec.source_line, "");
    };
    let counts = run_query(&spec.query);
    if !counts.error.is_empty() {
        return fail(ErrorCode::QueryFailed, spec.source_line, counts.error);
    }
    if counts.groups.len() > limits::MAX_POINTS {
        return fail(ErrorCode::TooLarge, 0, "points");
    }
    let mut data = Data::default();
    let mut s = Series::default();
    for (label, value) in &counts.groups {
        data.labels.push(cap_label(label));
        s.values.push(clean(*value));
    }
    if s.values.iter().all(|v| v.is_nan()) {
        return fail(ErrorCode::NoValues, 0, "");
    }
    data.series.push(s);
    DataResult { data, error: None }
}

/// The sources of `content` (a whole page): its tables and calc blocks (`find_tables`,
/// `find_calc_blocks`) with `page_scope` for formulas. `chart_line`: the chart's line.
pub fn page_sources(content: &str, chart_line: usize, locale: CalcLocale) -> PageSources {
    let text = content.to_owned();
    PageSources {
        tables: find_tables(content)
            .into_iter()
            .map(|span| SourceTable {
                line: span.start_line,
                text: content[span.from..span.to].to_owned(),
            })
            .collect(),
        calcs: find_calc_blocks(content)
            .into_iter()
            .map(|block| SourceCalc {
                line: block.start_line,
                source: block.source,
            })
            .collect(),
        chart_line,
        locale,
        scope_at: Some(Box::new(move |line| page_scope(&text, Some(line), locale))),
        run_query: None,
    }
}

/// The chart's numbers from the page. Tables: the rows except summary rows, the labels from `x`
/// (cells as shown, light Markdown left out), the values of each `y` column (a formula's result,
/// else the cell read as a number; anything else a gap); without `y`, every column (other than
/// `x`) whose cells are mostly numbers. Calc: each line with a numeric result (assignments and
/// `Label:` lines by their name, others by their text; `sum` lines left out). Query: one point
/// per group.
pub fn resolve_data(spec: &Spec, page: &PageSources) -> DataResult {
    let out = match spec.source {
        SourceKind::Table => from_table(spec, page),
        SourceKind::Calc => from_calc(spec, page),
        SourceKind::Query => from_query(spec, page),
    };
    if out.error.is_some() || spec.chart_type != Type::Pie {
        return out;
    }
    // A pie draws the first series' values above zero.
    let positive = out.data.series[0]
        .values
        .iter()
        .filter(|&&v| v > 0.0)
        .count();
    if positive == 0 {
        return fail(ErrorCode::NoPositiveValues, 0, "");
    }
    if positive > limits::MAX_SLICES {
        return fail(ErrorCode::TooLarge, 0, "slices");
    }
    out
}

fn number(v: f64, locale: CalcLocale) -> String {
    format_number(v, locale, NumberFormatOptions::default())
}

/// The text alternative: the type, title and every value ("Bar chart “Budżet”: Styczeń –
/// Przychód 1200, Koszt 900; …"), cut after about `max_length` UTF-16 units.
pub fn describe_chart(
    spec: &Spec,
    data: &Data,
    locale: CalcLocale,
    max_length: usize,
    tr: Translate<'_>,
) -> String {
    let arg = |template: &'static str, args: &[&str]| brulion_qt::arg(&tr(template), args);
    let mut out = if spec.title.is_empty() {
        type_name(spec.chart_type, tr)
    } else {
        arg("%1 “%2”", &[&type_name(spec.chart_type, tr), &spec.title])
    };
    let value = |v: f64| {
        if v.is_nan() {
            tr("no value")
        } else {
            number(v, locale)
        }
    };
    let pie = spec.chart_type == Type::Pie && !data.series.is_empty();
    let mut total = 0.0;
    if pie {
        for &v in &data.series[0].values {
            total += if v > 0.0 { v } else { 0.0 };
        }
    }
    let at = |s: &Series, i: usize| s.values.get(i).copied().unwrap_or(f64::NAN);
    let mut points: Vec<String> = Vec::new();
    let mut length = utf16_len(&out);
    for (i, label) in data.labels.iter().enumerate() {
        if length >= max_length {
            break;
        }
        let point = if pie {
            let v = at(&data.series[0], i);
            if v.is_nan() || v <= 0.0 {
                continue;
            }
            arg(
                "%1: %2 (%3%)",
                &[
                    label,
                    &value(v),
                    &number((v / total * 1000.0).round() / 10.0, locale),
                ],
            )
        } else if data.series.len() == 1 {
            arg("%1: %2", &[label, &value(at(&data.series[0], i))])
        } else {
            let values: Vec<String> = data
                .series
                .iter()
                .map(|s| arg("%1 %2", &[&s.name, &value(at(s, i))]))
                .collect();
            arg("%1: %2", &[label, &values.join(", ")])
        };
        length += utf16_len(&point) + 2;
        points.push(point);
    }
    if !points.is_empty() {
        out.push_str(": ");
        out.push_str(&points.join("; "));
    }
    if utf16_len(&out) > max_length {
        // `QString::left` keeps half of a surrogate pair it cuts: the bridge's U+FFFD.
        let n = max_length.saturating_sub(1).max(1);
        let kept = brulion_qt::left(&out, n);
        let mut cut = kept.to_owned();
        if utf16_len(kept) < n && kept.len() < out.len() {
            cut.push('\u{fffd}');
        }
        cut.push('…');
        return cut;
    }
    out.push('.');
    out
}
