//! One Markdown table as CSV and back, and a rectangle of its cells copied, cleared and pasted
//! into — the `io` module's `io/tablecsv.h` and `io/tablecells.h` (with the parts of `io/csv.h`
//! they use), which only the editor calls: the table menu's "Copy as CSV" / "Save as CSV…", the
//! editor's "/Table from CSV…", and the cell selection's Ctrl+C / Ctrl+X / Ctrl+V / Delete
//! (docs/SYNTAX.md §9 "CSV", docs/UI.md "Tables"). Pure functions over
//! [`brulion_calc::TableModel`]: the editor writes the model back with
//! [`brulion_calc::serialize_table`].
//!
//! Export: RFC 4180 with `,`, CRLF records, the header row first; a formula cell is its result
//! ([`TableEval`]), other cells their text as written (Markdown kept, `<br>` a line break, `\|` a
//! pipe); values a spreadsheet would run as a formula get an apostrophe ([`csv_safe_text`]).
//! Import: the separator is detected (`,`, `;` or tab — Excel's `sep=;` first line too), quotes,
//! doubled quotes, line breaks in quotes, CRLF/LF/CR and a UTF-8 BOM are read as RFC 4180 says; the
//! first record is the header. Cells go into the table as text: a value starting with `=` is
//! escaped (`\=`) so it stays text. Bounded: at most [`MAX_CSV_ROWS`] rows, [`MAX_CSV_COLUMNS`]
//! columns and [`MAX_CSV_CELL_LENGTH`] UTF-16 units a cell (cut with "…"); more is dropped and
//! reported (`truncated`).
//!
//! Cell copies: TSV (one record per line, fields joined by tabs, a field with a tab, a quote or a
//! line break quoted with `"` doubled; one cell is just its text) or a Markdown table of its own
//! (the header of the columns and the rows, with the columns' alignments). Paste: the text is a
//! Markdown table (its delimiter row left out), TSV, CSV (detected separator, several records) or
//! one value; cells are trimmed, and in TSV/CSV a value starting with `=` is escaped.
//!
//! # Where it matches Qt on purpose
//!
//! * Lengths and bounds count UTF-16 units as `QString::size()` (the cell bound, the 16 MB text
//!   bound, the separator's 64 kB sample).
//! * `<br>` matches `<br\s*/?>` with ASCII white space, case-insensitive (`QRegularExpression`
//!   without Unicode properties).
//! * White space is `QChar::isSpace` (= `char::is_whitespace`); numbers in [`csv_safe_text`] are
//!   `QString::toDouble`'s ([`brulion_qt::to_double`]).
//!
//! # Differences
//!
//! * `io/csv.h` is shared with the notebook import/export and the code files' table view; only the
//!   four functions these use are here ([`parse_csv`], [`csv_field`], [`csv_row`],
//!   [`csv_safe_text`]): they belong to the `io` crate once it is in Rust.
//! * A cell cut to the bound never ends inside a surrogate pair (Qt keeps a lone high surrogate):
//!   there the cut text is one unit shorter.
//! * A Unicode separator outside the BMP cannot be declared by `sep=` (the C++ reads one UTF-16
//!   unit there; such a line is no declaration for either).

use std::sync::LazyLock;

use brulion_calc::{TableAlign, TableEval, TableModel};
use regex::Regex;

use crate::utf16;

/// At most this many body rows are read from a CSV text or pasted.
pub const MAX_CSV_ROWS: usize = 2000;
/// At most this many columns.
pub const MAX_CSV_COLUMNS: usize = 64;
/// A longer cell is cut (UTF-16 units, "…" included).
pub const MAX_CSV_CELL_LENGTH: usize = 10000;
/// Larger texts are not read at all (UTF-16 units).
pub const MAX_CSV_TEXT_LENGTH: usize = 16 * 1024 * 1024;

/// What [`detect_csv_separator`] reads: the records of about the first 64 kB, at most 20.
const SAMPLE_LENGTH: usize = 64 * 1024;
const SAMPLE_RECORDS: usize = 20;

const BOM: char = '\u{feff}';

static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br(?-u:\s)*/?>").expect("pattern"));

/// The text's UTF-16 length is above `max` (bytes ≥ units: only long texts are counted).
fn longer_than(text: &str, max: usize) -> bool {
    text.len() > max && utf16::len(text) > max
}

// ---------------------------------------------------------------------------------------------
// CSV (io/csv.h)
// ---------------------------------------------------------------------------------------------

/// Parse CSV text into rows of fields (`io::parseCsv`). Quoted fields may contain separators,
/// `""` and line breaks; CRLF, LF and CR end records; a leading BOM is skipped; a final line
/// break does not add an empty row. Malformed quoting is read leniently (a stray quote is kept as
/// text).
pub fn parse_csv(text: &str, separator: char) -> Vec<Vec<String>> {
    let text = text.strip_prefix(BOM).unwrap_or(text);
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false; // inside a quoted field
    let mut was_quoted = false; // the current field started with a quote
    let mut row_has_data = false; // the current record has at least one character or separator
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == separator {
            row.push(std::mem::take(&mut field));
            was_quoted = false;
            row_has_data = true;
        } else if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            was_quoted = false;
            rows.push(std::mem::take(&mut row));
            row_has_data = false;
        } else if c == '"' && field.is_empty() && !was_quoted {
            quoted = true;
            was_quoted = true;
            row_has_data = true;
        } else {
            field.push(c);
            row_has_data = true;
        }
    }
    if row_has_data || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// One field (`io::csvField`): quoted (with `"` doubled) when it contains the separator, a quote,
/// a line break or leading/trailing white space.
pub fn csv_field(value: &str, separator: char) -> String {
    let needs_quotes = value.contains(separator)
        || value.contains(['"', '\n', '\r'])
        || value.starts_with(char::is_whitespace)
        || value.ends_with(char::is_whitespace);
    if !needs_quotes {
        return value.to_owned();
    }
    format!("\"{}\"", value.replace('"', "\"\""))
}

/// One record, no line terminator (`io::csvRow`).
pub fn csv_row<S: AsRef<str>>(fields: &[S], separator: char) -> String {
    let mut out = String::new();
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push(separator);
        }
        out.push_str(&csv_field(f.as_ref(), separator));
    }
    out
}

/// Spreadsheet formulas in untrusted text neutralised (`io::csvSafeText`, "CSV injection"): a
/// value starting with `=`, `+`, `-`, `@`, tab or CR gets a leading apostrophe. Numbers like "-5"
/// are kept.
pub fn csv_safe_text(value: &str) -> String {
    let Some(c) = value.chars().next() else {
        return String::new();
    };
    if !matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r') || brulion_qt::to_double(value).is_some() {
        return value.to_owned();
    }
    format!("'{value}")
}

// ---------------------------------------------------------------------------------------------
// A table as CSV (io/tablecsv.h)
// ---------------------------------------------------------------------------------------------

/// A cell's text with `<br>` as a line break (the table's form of one).
fn plain_cell(cell: &str) -> String {
    if !cell.contains('<') {
        return cell.to_owned();
    }
    BR.replace_all(cell, "\n").into_owned()
}

/// A formula cell's text: `=` and something after it.
fn is_formula_text(text: &str) -> bool {
    let t = text.trim();
    t.starts_with('=') && !t[1..].trim().is_empty()
}

/// `eval`'s result of cell (r, c), when it has one.
fn result_of(eval: &TableEval, r: usize, c: usize) -> Option<&String> {
    eval.values
        .get(r)
        .and_then(|row| row.get(c))
        .and_then(Option::as_ref)
}

/// The CSV of a table (`io::tableToCsv`): `eval` gives formula cells their results (cells it has
/// no result for are written as they are). Records end with CRLF.
pub fn table_to_csv(model: &TableModel, eval: &TableEval, separator: char) -> String {
    let columns = model
        .rows
        .iter()
        .map(Vec::len)
        .fold(model.header.len(), usize::max);
    let cell_text = |row: &[String], r: Option<usize>, c: usize| -> String {
        if let Some(r) = r
            && is_formula_text(&row[c])
            && let Some(v) = result_of(eval, r, c)
        {
            return v.clone();
        }
        plain_cell(&row[c])
    };
    let mut out = String::new();
    let mut record = |row: &[String], r: Option<usize>| {
        let fields: Vec<String> = (0..columns)
            .map(|c| {
                csv_safe_text(&if c < row.len() {
                    cell_text(row, r, c)
                } else {
                    String::new()
                })
            })
            .collect();
        out.push_str(&csv_row(&fields, separator));
        out.push_str("\r\n");
    };
    record(&model.header, None);
    for (r, row) in model.rows.iter().enumerate() {
        record(row, Some(r));
    }
    out
}

/// The first records of `text` split by `separator` (the sample of [`detect_csv_separator`]).
fn sample(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = parse_csv(brulion_qt::left(text, SAMPLE_LENGTH), separator);
    if longer_than(text, SAMPLE_LENGTH) && !rows.is_empty() {
        rows.pop(); // cut in the middle
    }
    rows.truncate(SAMPLE_RECORDS);
    rows
}

/// Excel's "sep=;" line at the start: the separator it names and the byte offset after it (in
/// `text` without its BOM).
fn declared_separator(text: &str) -> Option<(char, usize)> {
    let text = text.strip_prefix(BOM).unwrap_or(text);
    if !brulion_qt::starts_with_ignoring_case(text, "sep=") {
        return None;
    }
    // (Case folding keeps characters in the BMP: "sep=" is four characters, as in the C++.)
    let mut chars = text.char_indices().skip(4);
    let (at, separator) = chars.next()?;
    // (One UTF-16 unit in the C++: a character outside the BMP is never followed by a line end.)
    if separator.len_utf16() != 1 {
        return None;
    }
    match chars.next() {
        None | Some((_, '\n' | '\r')) => Some((separator, at + separator.len_utf8())),
        _ => None,
    }
}

/// `,`, `;` or tab (`io::detectCsvSeparator`): the one splitting the first records into the same
/// number (at least two) of fields most consistently; `,` when none does.
pub fn detect_csv_separator(text: &str) -> char {
    if let Some((declared, _)) = declared_separator(text) {
        return declared;
    }
    let mut best = ',';
    let mut best_score = 0;
    for candidate in ['\t', ';', ','] {
        let rows = sample(text, candidate);
        let fields = rows.first().map_or(0, Vec::len);
        if fields < 2 {
            continue;
        }
        let same = rows.iter().filter(|r| r.len() == fields).count();
        let score = same * 1000 + fields.min(999);
        if score > best_score {
            // ties: tab, then semicolon (decimal commas), then comma
            best_score = score;
            best = candidate;
        }
    }
    best
}

/// A table read from CSV (`io::CsvTable`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvTable {
    pub model: TableModel,
    pub separator: char,
    /// Rows, columns or cell text were left out (the bounds).
    pub truncated: bool,
}

/// A value cut to [`MAX_CSV_CELL_LENGTH`] UTF-16 units ("…" its last).
fn cut_to_bound(value: &mut String, truncated: &mut bool) {
    if longer_than(value, MAX_CSV_CELL_LENGTH) {
        let keep = brulion_qt::left(value, MAX_CSV_CELL_LENGTH - 1).len();
        value.truncate(keep);
        value.push('…');
        *truncated = true;
    }
}

/// The table of a CSV text (`io::tableFromCsv`); `None` when it holds no field with text (or is
/// too large to read).
pub fn table_from_csv(text: &str) -> Option<CsvTable> {
    if longer_than(text, MAX_CSV_TEXT_LENGTH) {
        return None;
    }
    let mut text = text.strip_prefix(BOM).unwrap_or(text);
    let separator;
    if let Some((declared, end)) = declared_separator(text) {
        separator = declared;
        // The records after the "sep=" line and its line break (CRLF, LF or CR).
        let after = &text[end..];
        text = after
            .strip_prefix("\r\n")
            .unwrap_or_else(|| after.get(1..).unwrap_or(""));
    } else {
        separator = detect_csv_separator(text);
    }
    let mut records = parse_csv(text, separator);
    // Records without any text (blank lines, ";;;" lines) are left out.
    records.retain(|r| r.iter().any(|f| !f.trim().is_empty()));
    if records.is_empty() {
        return None;
    }
    let mut truncated = false;
    if records.len() > MAX_CSV_ROWS + 1 {
        records.truncate(MAX_CSV_ROWS + 1);
        truncated = true;
    }
    let mut columns = records.iter().map(Vec::len).max().unwrap_or(0);
    if columns > MAX_CSV_COLUMNS {
        columns = MAX_CSV_COLUMNS;
        truncated = true;
    }
    let mut row = |record: &[String]| -> Vec<String> {
        (0..columns)
            .map(|c| {
                let Some(field) = record.get(c) else {
                    return String::new();
                };
                let mut v = field.trim().to_owned();
                cut_to_bound(&mut v, &mut truncated);
                if v.starts_with('=') {
                    v.insert(0, '\\'); // text, not a formula
                }
                v
            })
            .collect()
    };
    let header = row(&records[0]);
    let rows: Vec<Vec<String>> = records[1..].iter().map(|r| row(r)).collect();
    Some(CsvTable {
        model: TableModel {
            header,
            aligns: vec![TableAlign::None; columns],
            rows,
        },
        separator,
        truncated,
    })
}

// ---------------------------------------------------------------------------------------------
// A rectangle of cells (io/tablecells.h)
// ---------------------------------------------------------------------------------------------

/// A rectangle of a table as it is shown (`io::TableCells`): `rows` are the body rows (indexes
/// into [`TableModel::rows`], -1 the header row) in display order — hidden (filtered) rows are
/// left out by the caller —, `first_column`..=`last_column` the columns.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableCells {
    pub rows: Vec<i32>,
    pub first_column: i32,
    pub last_column: i32,
}

/// The text of cell (r, c) (r -1 the header): a formula's result, else the text as written (""
/// past the end of a short row).
fn shown_cell(model: &TableModel, eval: &TableEval, r: i32, c: usize) -> String {
    if r < 0 {
        return model.header.get(c).cloned().unwrap_or_default();
    }
    let r = r as usize;
    let Some(row) = model.rows.get(r) else {
        return String::new();
    };
    let text = row.get(c).cloned().unwrap_or_default();
    if is_formula_text(&text)
        && let Some(v) = result_of(eval, r, c)
    {
        return v.clone();
    }
    text
}

/// The valid part of a rectangle: its rows that exist and its columns clamped; `None` when empty.
fn clamp(model: &TableModel, cells: &TableCells) -> Option<(Vec<i32>, usize, usize)> {
    let first = cells.first_column.max(0) as i64;
    let last = i64::from(cells.last_column).min(model.header.len() as i64 - 1);
    let rows: Vec<i32> = cells
        .rows
        .iter()
        .copied()
        .filter(|&r| r >= -1 && (r as i64) < model.rows.len() as i64)
        .collect();
    (!rows.is_empty() && first <= last).then_some((rows, first as usize, last as usize))
}

fn tsv_field(text: &str) -> String {
    if !text.contains(['\t', '\n', '\r', '"']) {
        return text.to_owned();
    }
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// The rectangle's cells as TSV (`io::tableCellsToTsv`); "" when it names no cell.
pub fn table_cells_to_tsv(model: &TableModel, eval: &TableEval, cells: &TableCells) -> String {
    let Some((rows, first, last)) = clamp(model, cells) else {
        return String::new();
    };
    let records: Vec<Vec<String>> = rows
        .iter()
        .map(|&r| {
            (first..=last)
                .map(|c| plain_cell(&shown_cell(model, eval, r, c)))
                .collect()
        })
        .collect();
    records_to_tsv(&records)
}

/// Records of fields (each a cell's plain text) as TSV (`io::recordsToTsv`), quoted as above;
/// one cell is its text.
pub fn records_to_tsv<S: AsRef<str>>(records: &[Vec<S>]) -> String {
    if records.len() == 1 && records[0].len() == 1 {
        return records[0][0].as_ref().to_owned(); // one cell: its text
    }
    records
        .iter()
        .map(|record| {
            record
                .iter()
                .map(|f| tsv_field(f.as_ref()))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The rectangle as a Markdown table (`io::tableCellsToMarkdown`, [`brulion_calc::serialize_table`]);
/// "" when it names no cell.
pub fn table_cells_to_markdown(model: &TableModel, eval: &TableEval, cells: &TableCells) -> String {
    let Some((rows, first, last)) = clamp(model, cells) else {
        return String::new();
    };
    let mut out = TableModel::default();
    for c in first..=last {
        out.header.push(model.header[c].clone());
        out.aligns
            .push(model.aligns.get(c).copied().unwrap_or(TableAlign::None));
    }
    for r in rows {
        if r < 0 {
            continue; // the header is the table's own
        }
        out.rows.push(
            (first..=last)
                .map(|c| shown_cell(model, eval, r, c))
                .collect(),
        );
    }
    brulion_calc::serialize_table(&out)
}

/// Pasted text as a grid of cells (`io::PastedCells`): the records, each with its fields; empty
/// when the text is empty. Bounded by [`MAX_CSV_ROWS`] (+1), [`MAX_CSV_COLUMNS`] and
/// [`MAX_CSV_CELL_LENGTH`]; `truncated` says that something was cut.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PastedCells {
    pub grid: Vec<Vec<String>>,
    pub truncated: bool,
}

/// Pasted text read as a grid (`io::parsePastedCells`, see the module docs).
pub fn parse_pasted_cells(text: &str) -> PastedCells {
    let mut out = PastedCells::default();
    if longer_than(text, MAX_CSV_TEXT_LENGTH) {
        out.truncated = true;
        return out;
    }
    let text = text.strip_prefix(BOM).unwrap_or(text);
    if text.is_empty() {
        return out;
    }
    let mut escape_formulas = true;
    let as_table = if text.contains('|') {
        brulion_calc::parse_table(text)
    } else {
        None
    };
    let mut records: Vec<Vec<String>> = if let Some(table) = as_table {
        escape_formulas = false;
        std::iter::once(table.header).chain(table.rows).collect()
    } else if text.contains('\t') {
        parse_csv(text, '\t')
    } else if text.contains(['\n', '\r']) {
        parse_csv(text, detect_csv_separator(text))
    } else {
        escape_formulas = false;
        vec![vec![text.to_owned()]]
    };
    if records.len() > MAX_CSV_ROWS + 1 {
        records.truncate(MAX_CSV_ROWS + 1);
        out.truncated = true;
    }
    for record in &mut records {
        if record.len() > MAX_CSV_COLUMNS {
            record.truncate(MAX_CSV_COLUMNS);
            out.truncated = true;
        }
        for field in record.iter_mut() {
            let mut v = field.trim().replace("\r\n", "\n").replace('\r', "\n");
            cut_to_bound(&mut v, &mut out.truncated);
            if escape_formulas && v.starts_with('=') {
                v.insert(0, '\\');
            }
            *field = v;
        }
    }
    out.grid = records;
    out
}

/// Where a paste goes (`io::PasteTarget`): the top-left cell is (`rows[0]`, `column`); `rows` are
/// the rows from there down, in display order (-1, the header, only first). `selected_rows` x
/// `selected_columns` is the selection the paste was made over (1 x 1 for a single cell).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteTarget {
    pub rows: Vec<i32>,
    pub column: i32,
    pub selected_rows: i32,
    pub selected_columns: i32,
}

/// What a paste did (`io::PasteResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PasteResult {
    /// Cells whose text changed.
    pub cells: usize,
    /// Rows appended below the last one for the rest of the grid.
    pub rows_added: usize,
    /// Columns of the grid that did not fit (tables get no columns from a paste).
    pub columns_cut: usize,
    /// The rectangle the paste filled: rows (those appended included) …
    pub rows: usize,
    /// … and columns, from the top-left cell.
    pub columns: usize,
}

impl PasteResult {
    pub fn changed(&self) -> bool {
        self.cells > 0 || self.rows_added > 0
    }
}

/// Cell (r, c) of the model to write (r -1 the header); a short row grows to it.
fn cell_mut(model: &mut TableModel, r: i32, c: usize) -> &mut String {
    if r < 0 {
        return &mut model.header[c];
    }
    let row = &mut model.rows[r as usize];
    if row.len() <= c {
        row.resize(c + 1, String::new());
    }
    &mut row[c]
}

/// Write `grid` into `model` from the target's top-left cell on (`io::pasteTableCells`). One value
/// over a bigger selection fills all of it. Rows the grid needs below the last row are appended
/// (at most [`MAX_CSV_ROWS`] of them); columns past the table's last one are left out.
pub fn paste_table_cells(
    model: &mut TableModel,
    target: &PasteTarget,
    grid: &[Vec<String>],
) -> PasteResult {
    let mut result = PasteResult::default();
    let columns = model.header.len() as i64;
    let column = i64::from(target.column);
    if grid.is_empty() || target.rows.is_empty() || column < 0 || column >= columns {
        return result;
    }
    let grid_columns = grid.iter().map(Vec::len).max().unwrap_or(0) as i64;
    if grid_columns == 0 {
        return result;
    }
    let fill = grid.len() == 1
        && grid_columns == 1
        && (target.selected_rows > 1 || target.selected_columns > 1);
    let row_count = if fill {
        i64::from(target.selected_rows.max(1)).min(target.rows.len() as i64)
    } else {
        grid.len() as i64
    };
    let available = columns - column;
    let column_count = if fill {
        i64::from(target.selected_columns.max(1)).min(available)
    } else {
        grid_columns.min(available)
    };
    result.columns_cut = if fill {
        0
    } else {
        (grid_columns - available).max(0) as usize
    };
    // The rows the paste writes: those of the target, then new ones below the table's last.
    let added = (row_count - target.rows.len() as i64).clamp(0, MAX_CSV_ROWS as i64) as usize;
    let mut rows: Vec<i32> = target
        .rows
        .iter()
        .copied()
        .take(row_count as usize)
        .collect();
    for _ in 0..added {
        model.rows.push(vec![String::new(); columns as usize]);
        rows.push(model.rows.len() as i32 - 1);
    }
    result.rows_added = added;
    result.rows = rows.len();
    result.columns = column_count as usize;
    for (i, &r) in rows.iter().enumerate() {
        if r < -1 || r as i64 >= model.rows.len() as i64 || (r == -1 && i > 0) {
            continue;
        }
        for j in 0..column_count as usize {
            let c = column as usize + j;
            let value = if fill {
                &grid[0][0]
            } else {
                grid[i].get(j).map_or("", String::as_str)
            };
            let cell = cell_mut(model, r, c);
            if cell != value {
                *cell = value.to_owned();
                result.cells += 1;
            }
        }
    }
    result
}

/// Empty the rectangle's cells (`io::clearTableCells`); how many had text.
pub fn clear_table_cells(model: &mut TableModel, cells: &TableCells) -> usize {
    let Some((rows, first, last)) = clamp(model, cells) else {
        return 0;
    };
    let mut changed = 0;
    for r in rows {
        for c in first..=last {
            let cell = cell_mut(model, r, c);
            if !cell.is_empty() {
                cell.clear();
                changed += 1;
            }
        }
    }
    changed
}
