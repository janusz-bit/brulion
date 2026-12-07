//! One Markdown table as CSV and back (docs/SYNTAX.md §9 "CSV"): the table menu's "Copy as CSV" /
//! "Save as CSV…" and the editor's "/Table from CSV…" (`tablecsv.h`).
//!
//! Export: RFC 4180 with `,`, CRLF records, the header row first; a formula cell is its result
//! ([`TableEval`]), other cells their text as written (Markdown kept, `<br>` a line break, `\|` a
//! pipe); values a spreadsheet would run as a formula get an apostrophe ([`csv_safe_text`]).
//! Import: the separator is detected (`,`, `;` or tab — Excel's `sep=;` first line too), quotes,
//! doubled quotes, line breaks in quotes, CRLF/LF/CR and a UTF-8 BOM are read as RFC 4180 says; the
//! first record is the header. Cells go into the table as text: a value starting with `=` is
//! escaped (`\=`) so it stays text, pipes and line breaks are escaped by `serialize_table`.
//! Bounded: at most [`MAX_CSV_ROWS`] rows, [`MAX_CSV_COLUMNS`] columns and
//! [`MAX_CSV_CELL_LENGTH`] UTF-16 units a cell (cut with "…"); more is dropped and reported
//! (`truncated`).

use std::sync::LazyLock;

use brulion_calc::{TableAlign, TableEval, TableModel};
use brulion_util::strings::{cut_length, utf16_len};
use regex::Regex;

use crate::csv::{csv_row, csv_safe_text, parse_csv};

pub const MAX_CSV_ROWS: usize = 2000;
pub const MAX_CSV_COLUMNS: usize = 64;
pub const MAX_CSV_CELL_LENGTH: usize = 10000;
/// Larger texts are not read at all (UTF-16 code units).
pub const MAX_CSV_TEXT_LENGTH: usize = 16 * 1024 * 1024;

/// What [`detect_csv_separator`] reads: the records of about the first 64 kB, at most 20.
const SAMPLE_LENGTH: usize = 64 * 1024;
const SAMPLE_RECORDS: usize = 20;

static BR: LazyLock<Regex> = LazyLock::new(|| {
    // (PCRE's `\s` without UCP: the ASCII white space.)
    Regex::new(r"(?i)<br[ \t\n\x0B\x0C\r]*/?>").expect("the <br> pattern is valid")
});

/// A cell's text for CSV: `<br>` a line break (the table's form of one).
pub(crate) fn plain_cell(cell: &str) -> String {
    if !cell.contains('<') {
        return cell.to_owned();
    }
    BR.replace_all(cell, "\n").into_owned()
}

/// The first records of `text` ([`SAMPLE_LENGTH`], [`SAMPLE_RECORDS`]) split by `separator`.
fn sample(text: &str, separator: char) -> Vec<Vec<String>> {
    let cut = cut_length(text, SAMPLE_LENGTH);
    let mut rows = parse_csv(&text[..cut], separator);
    if cut < text.len() && !rows.is_empty() {
        rows.pop(); // cut in the middle
    }
    rows.truncate(SAMPLE_RECORDS);
    rows
}

/// Excel's "sep=;" line at the start: the separator it names.
fn declared_separator(text: &str) -> Option<char> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(4).collect();
    if !head.eq_ignore_ascii_case("sep=") {
        return None;
    }
    let separator = chars.next()?;
    if separator.len_utf16() != 1 {
        return None;
    }
    match chars.next() {
        None | Some('\n') | Some('\r') => Some(separator),
        Some(_) => None,
    }
}

/// The CSV of a table: `eval` gives formula cells their results (cells it has no result for are
/// written as they are). Records end with CRLF.
pub fn table_to_csv(model: &TableModel, eval: &TableEval, separator: char) -> String {
    let mut columns = model.header.len();
    for row in &model.rows {
        columns = columns.max(row.len());
    }
    // Cell `c` of `row` (`r`: its index in model.rows, None for the header): a formula's result
    // when `eval` has one, else the text as written.
    let cell_text = |row: &[String], r: Option<usize>, c: usize| -> String {
        let trimmed = row[c].trim();
        let formula = r.is_some() && trimmed.starts_with('=') && !trimmed[1..].trim().is_empty();
        if formula
            && let Some(r) = r
            && let Some(Some(value)) = eval.values.get(r).and_then(|values| values.get(c))
        {
            return value.clone();
        }
        plain_cell(&row[c])
    };
    let mut out = String::new();
    let record = |row: &[String], r: Option<usize>, out: &mut String| {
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
    record(&model.header, None, &mut out);
    for (r, row) in model.rows.iter().enumerate() {
        record(row, Some(r), &mut out);
    }
    out
}

/// `,`, `;` or tab: the one splitting the first records into the same number (at least two) of
/// fields most consistently; `,` when none does.
pub fn detect_csv_separator(text: &str) -> char {
    if let Some(declared) = declared_separator(text) {
        return declared;
    }
    let mut best = ',';
    let mut best_score = 0usize;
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

/// A table read from CSV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvTable {
    pub model: TableModel,
    pub separator: char,
    /// Rows, columns or cell text were left out (the bounds above).
    pub truncated: bool,
}

/// The table of a CSV text; `None` when it holds no field with text (or is too large to read).
pub fn table_from_csv(text: &str) -> Option<CsvTable> {
    if utf16_len(text) > MAX_CSV_TEXT_LENGTH {
        return None;
    }
    let mut text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut truncated = false;
    let separator;
    if let Some(declared) = declared_separator(text) {
        separator = declared;
        // The records after the "sep=" line and its line break (CRLF, LF or CR).
        let rest = &text[4 + declared.len_utf8()..];
        let skip = if rest.starts_with("\r\n") {
            2
        } else {
            rest.chars().next().map_or(0, char::len_utf8)
        };
        text = &rest[skip..];
    } else {
        separator = detect_csv_separator(text);
    }
    let mut records = parse_csv(text, separator);
    // Records without any text (blank lines, ";;;" lines) are left out.
    records.retain(|r| !r.iter().all(|f| f.trim().is_empty()));
    if records.is_empty() {
        return None;
    }
    if records.len() > MAX_CSV_ROWS + 1 {
        records.truncate(MAX_CSV_ROWS + 1);
        truncated = true;
    }
    let mut columns = records.iter().map(Vec::len).max().unwrap_or(0);
    if columns > MAX_CSV_COLUMNS {
        columns = MAX_CSV_COLUMNS;
        truncated = true;
    }
    let mut cell = |field: &str| -> String {
        let mut v = field.trim().to_owned();
        if utf16_len(&v) > MAX_CSV_CELL_LENGTH {
            v.truncate(cut_length(&v, MAX_CSV_CELL_LENGTH - 1));
            v.push('…');
            truncated = true;
        }
        if v.starts_with('=') {
            v.insert(0, '\\'); // text, not a formula
        }
        v
    };
    let mut row = |record: &[String]| -> Vec<String> {
        (0..columns)
            .map(|c| record.get(c).map_or_else(String::new, |f| cell(f)))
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
