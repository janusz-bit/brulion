//! CSV (RFC 4180) reading and writing: Notion databases on import, task lists on export
//! (`csv.h`, `csv.cpp`).

use brulion_qt::to_double;
use brulion_util::unicode::is_space;

/// Parse CSV text into rows of fields. Quoted fields may contain separators, `""` and line
/// breaks; CRLF, LF and CR end records; a leading BOM is skipped; a final line break does not add
/// an empty row. Malformed quoting is read leniently (a stray quote is kept as text).
pub fn parse_csv(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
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

/// One field: quoted (with `"` doubled) when it contains the separator, a quote, a line break or
/// leading/trailing whitespace.
pub fn csv_field(value: &str, separator: char) -> String {
    let needs_quotes = value.contains(separator)
        || value.contains('"')
        || value.contains('\n')
        || value.contains('\r')
        || value.chars().next().is_some_and(is_space)
        || value.chars().next_back().is_some_and(is_space);
    if !needs_quotes {
        return value.to_owned();
    }
    format!("\"{}\"", value.replace('"', "\"\""))
}

/// One record (no line terminator).
pub fn csv_row<S: AsRef<str>>(fields: &[S], separator: char) -> String {
    let mut out = String::new();
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push(separator);
        }
        out.push_str(&csv_field(field.as_ref(), separator));
    }
    out
}

/// Neutralise spreadsheet formulas in untrusted text ("CSV injection"): a value starting with
/// `=`, `+`, `-`, `@`, tab or CR gets a leading apostrophe. Numbers like "-5" are kept.
pub fn csv_safe_text(value: &str) -> String {
    let Some(first) = value.chars().next() else {
        return String::new();
    };
    if !matches!(first, '=' | '+' | '-' | '@' | '\t' | '\r') {
        return value.to_owned();
    }
    if to_double(value).is_some() {
        value.to_owned()
    } else {
        format!("'{value}")
    }
}
