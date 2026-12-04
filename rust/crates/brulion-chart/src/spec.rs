//! Reading a ```` ```chart ```` block (C++ `spec.cpp`) and the module's messages.

use brulion_text::fold_key;

use crate::{Error, ErrorCode, SourceKind, Spec, SpecResult, Translate, Type, cut_at, limits};

/// A line's text cut for an error message.
fn excerpt(text: &str) -> String {
    let t = text.trim();
    if brulion_util::strings::utf16_len(t) > 40 {
        format!("{}…", cut_at(t, 39))
    } else {
        t.to_owned()
    }
}

/// The line without a trailing `// comment` (one after a blank: `http://` stays).
fn without_comment(line: &str) -> &str {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    for k in 1..chars.len().saturating_sub(1) {
        if chars[k].1 == '/' && chars[k + 1].1 == '/' && chars[k - 1].1.is_whitespace() {
            return line[..chars[k].0].trim();
        }
    }
    line.trim()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    None,
    Type,
    Table,
    Calc,
    Query,
    X,
    Y,
    Title,
}

fn key_of(word: &str) -> Key {
    match fold_key(word).as_str() {
        "type" | "typ" | "rodzaj" => Key::Type,
        "table" | "tabela" | "tabelka" => Key::Table,
        "calc" | "obliczenia" => Key::Calc,
        "query" | "zapytanie" => Key::Query,
        "x" | "labels" | "label" | "etykiety" | "etykieta" => Key::X,
        "y" | "values" | "value" | "series" | "wartosci" | "wartosc" | "serie" => Key::Y,
        "title" | "tytul" => Key::Title,
        _ => Key::None,
    }
}

fn type_of(value: &str) -> Option<Type> {
    match fold_key(value).as_str() {
        "bar" | "bars" | "column" | "columns" | "slupkowy" | "slupki" | "kolumnowy" => {
            Some(Type::Bar)
        }
        "line" | "lines" | "liniowy" | "linia" | "linie" => Some(Type::Line),
        "pie" | "kolowy" | "kolo" => Some(Type::Pie),
        _ => None,
    }
}

/// "above" (0) or a number from 1 (`QString::toInt`).
fn source_index_of(value: &str) -> Option<usize> {
    let v = fold_key(value);
    if v.is_empty() || matches!(v.as_str(), "above" | "powyzej" | "previous" | "poprzednia") {
        return Some(0);
    }
    match brulion_qt::string_to_i32(&v) {
        Some(n) if (1..=100_000).contains(&n) => Some(n as usize),
        _ => None,
    }
}

/// A column name as written: quotes or brackets around it dropped.
fn column_name(name: &str) -> String {
    let n = name.trim();
    let quoted = n.chars().count() >= 2
        && matches!(
            (n.chars().next(), n.chars().next_back()),
            (Some('"'), Some('"')) | (Some('['), Some(']')) | (Some('„'), Some('”' | '"'))
        );
    if quoted {
        let first = n.chars().next().map_or(0, char::len_utf8);
        let last = n.chars().next_back().map_or(0, char::len_utf8);
        return n[first..n.len() - last].trim().to_owned();
    }
    n.to_owned()
}

/// `Przychód, "Koszt, brutto"; [Zysk]` → the names (separators outside quotes and brackets).
fn column_list(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut close: Option<char> = None;
    let mut start = 0;
    let push = |from: usize, to: usize, out: &mut Vec<String>| {
        let name = column_name(&value[from..to]);
        if !name.is_empty() {
            out.push(name);
        }
    };
    for (i, c) in value.char_indices() {
        if let Some(wanted) = close {
            // An unclosed quote ends with the value.
            if c == wanted || (wanted == '”' && c == '"') {
                close = None;
            }
            continue;
        }
        match c {
            '"' => close = Some('"'),
            '„' => close = Some('”'),
            '[' => close = Some(']'),
            ',' | ';' => {
                push(start, i, &mut out);
                start = i + 1;
            }
            _ => {}
        }
    }
    push(start, value.len(), &mut out);
    out
}

/// Read the block's text (between the fences): `key: value` lines; keys case- and
/// diacritic-insensitive with Polish names; `//` comments and `#` lines; blank lines skipped.
pub fn parse_spec(source: &str) -> SpecResult {
    let mut spec = Spec::default();
    let fail = |spec: Spec, code: ErrorCode, line: usize, detail: String| SpecResult {
        spec,
        error: Some(Error { code, line, detail }),
    };
    if brulion_util::strings::utf16_len(source) > limits::MAX_SPEC_LENGTH {
        return fail(spec, ErrorCode::TooLarge, 0, "source".into());
    }
    let mut source_given = false;
    for (i, line) in brulion_text::split_lines(source).iter().enumerate() {
        let line_no = i + 1;
        let raw = line.text.trim();
        if raw.is_empty() || raw.starts_with("//") || raw.starts_with('#') || raw.starts_with("%%")
        {
            continue;
        }
        let line = without_comment(raw);
        let colon = match line.find(':') {
            Some(c) if c > 0 => c,
            _ => return fail(spec, ErrorCode::Syntax, line_no, excerpt(raw)),
        };
        let word = line[..colon].trim();
        let value = line[colon + 1..].trim();
        let key = key_of(word);
        if matches!(key, Key::Table | Key::Calc | Key::Query) {
            // The one data source.
            if std::mem::replace(&mut source_given, true) {
                return fail(spec, ErrorCode::SeveralSources, line_no, String::new());
            }
            spec.source_line = line_no;
        }
        match key {
            Key::None => return fail(spec, ErrorCode::UnknownKey, line_no, excerpt(word)),
            Key::Type => match type_of(value) {
                Some(t) => spec.chart_type = t,
                None => return fail(spec, ErrorCode::InvalidType, line_no, excerpt(value)),
            },
            Key::Table | Key::Calc => {
                spec.source = if key == Key::Table {
                    SourceKind::Table
                } else {
                    SourceKind::Calc
                };
                match source_index_of(value) {
                    Some(index) => spec.source_index = index,
                    None => {
                        return fail(spec, ErrorCode::InvalidSource, line_no, excerpt(value));
                    }
                }
            }
            Key::Query => {
                spec.source = SourceKind::Query;
                if value.is_empty() {
                    return fail(spec, ErrorCode::EmptyQuery, line_no, String::new());
                }
                spec.query = value.to_owned();
            }
            Key::X => {
                spec.x = column_name(value);
                spec.x_line = line_no;
            }
            Key::Y => {
                spec.y = column_list(value);
                spec.y_line = line_no;
            }
            Key::Title => spec.title = cut_at(value, limits::MAX_LABEL_LENGTH).to_owned(),
        }
    }
    SpecResult { spec, error: None }
}

/// The chart's type in words ("Bar chart"), through `tr`.
pub fn type_name(chart_type: Type, tr: Translate<'_>) -> String {
    tr(match chart_type {
        Type::Bar => "Bar chart",
        Type::Line => "Line chart",
        Type::Pie => "Pie chart",
    })
}

impl Error {
    /// "Line 3: …" in the UI language: the English source texts given to `tr` (the app's
    /// translator, context "ChartMessages"; [`crate::english`] keeps them).
    pub fn message(&self, tr: Translate<'_>) -> String {
        let arg = |template: &'static str, a: &str| brulion_qt::arg(&tr(template), &[a]);
        let detail = self.detail.as_str();
        let mut text = match self.code {
            ErrorCode::Syntax => arg("cannot read “%1”: write “key: value”.", detail),
            ErrorCode::UnknownKey => arg(
                "unknown key “%1” (type, table, calc, query, x, y, title).",
                detail,
            ),
            ErrorCode::InvalidType => arg("“%1” is no chart type (bar, line, pie).", detail),
            ErrorCode::InvalidSource => arg(
                "“%1” names no table or calc block (“above” or its number on the page).",
                detail,
            ),
            ErrorCode::SeveralSources => {
                tr("a chart takes its data from one table, calc block or query.")
            }
            ErrorCode::NoTable if detail.is_empty() => tr("there is no table above the chart."),
            ErrorCode::NoTable => arg("the page has no table number %1.", detail),
            ErrorCode::NoCalc if detail.is_empty() => tr("there is no calc block above the chart."),
            ErrorCode::NoCalc => arg("the page has no calc block number %1.", detail),
            ErrorCode::UnknownColumn => arg("the table has no column “%1”.", detail),
            ErrorCode::NoValues => tr("there are no numbers to draw."),
            ErrorCode::NoPositiveValues => tr("a pie chart needs values above zero."),
            ErrorCode::TooLarge => match detail {
                "points" => arg(
                    "too many points to draw (more than %1).",
                    &limits::MAX_POINTS.to_string(),
                ),
                "series" => arg(
                    "too many series to draw (more than %1).",
                    &limits::MAX_SERIES.to_string(),
                ),
                "slices" => arg(
                    "too many slices to draw (more than %1).",
                    &limits::MAX_SLICES.to_string(),
                ),
                _ => arg(
                    "the chart's text is too long (more than %1 kB).",
                    &(limits::MAX_SPEC_LENGTH / 1024).to_string(),
                ),
            },
            ErrorCode::QueryFailed => arg("the query cannot run: %1", detail),
            ErrorCode::QueryUnavailable => tr("charts of query results are drawn in the app only."),
            ErrorCode::EmptyQuery => tr("write the query after “query:”."),
        };
        if self.line > 0 {
            return brulion_qt::arg(&tr("Line %1: %2"), &[&self.line.to_string(), &text]);
        }
        // `text[0] = text[0].toUpper()`: the first character's simple upper case.
        if let Some(first) = text.chars().next() {
            let mut upper = first.to_uppercase();
            if let (Some(u), None) = (upper.next(), upper.next()) {
                text.replace_range(..first.len_utf8(), u.encode_utf8(&mut [0; 4]));
            }
        }
        text
    }
}
