//! CSV reading, detection and type inference for the CSV and Airtable importers
//! (`csvimport.cpp`, `csvimport_p.h`): reading a file, cell parsing, the per-column plan, a row's
//! page and the analysis. The public functions of `csvimport.h` are re-exported from
//! [`crate::csvimport`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use brulion_calc::{TableAlign, TableModel, serialize_table};
use brulion_markdown::frontmatter::stringify_yaml;
use brulion_markdown::{Value, VariantMap};
use brulion_qt::{eq_ignoring_case, simplified, string_to_i32, to_double};
use brulion_text::{
    TextEncoding, decode_text_as, detect_encoding, encoding_from_name, encoding_name,
};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::{case_fold, is_digit, is_space, to_lower};
use fancy_regex::Regex as FancyRegex;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{Offset, TimeZone};
use regex::Regex;
use sha1::{Digest, Sha1};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::csvimport::{
    CSV_PREVIEW_ROWS, CsvAnalysis, CsvAttachmentRef, CsvColumnInfo, CsvColumnType, CsvFileAnalysis,
    CsvFlavor, CsvImportMode, CsvImportOptions, MAX_CSV_IMPORT_CELL_LENGTH, MAX_CSV_IMPORT_COLUMNS,
    MAX_CSV_IMPORT_ROWS,
};
use crate::files::InputFile;
use crate::htmlmarkdown::{HtmlToMarkdownOptions, escape_markdown_text, html_to_markdown};
use crate::htmlutil::escape_text_formulas;
use crate::importutil::{
    ImportContext, VaultPath, add_title_alias, attachment_link, normalize_newlines,
    note_with_frontmatter, page_segment, tag_name,
};
use crate::iomsg::plural;
use crate::links::wiki_link;

const SAMPLE_CHARS: usize = 120;
/// Records read to detect the separator and the header.
const DETECT_RECORDS: usize = 100;
/// Most rows a "one table page" holds (more: a warning, the rest left out).
const MAX_TABLE_ROWS: usize = 5000;
/// Characters of the analysis' sample page.
const MAX_SAMPLE_PAGE: usize = 4000;
/// Rows looked at to infer a column's type.
const INFER_ROWS: usize = 2000;

/// `\s` of PCRE without Unicode properties (what `QRegularExpression` matches).
const WS: &str = r"[ \t\n\x0B\x0C\r]";

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid pattern")
}

fn fancy(pattern: &str) -> FancyRegex {
    FancyRegex::new(pattern).expect("valid pattern")
}

fn shortened(text: &str, max: usize) -> String {
    let s = simplified(text);
    if utf16_len(&s) <= max {
        return s;
    }
    format!("{}…", &s[..cut_length(&s, max)])
}

/// Header words (folded: lower case, no diacritics) of the columns that name a row.
fn is_title_header(folded: &str) -> bool {
    matches!(
        folded,
        "name"
            | "title"
            | "nazwa"
            | "tytul"
            | "subject"
            | "temat"
            | "content"
            | "task"
            | "zadanie"
            | "imie i nazwisko"
            | "full name"
            | "page"
            | "strona"
            | "nazwisko"
    )
}

fn is_body_header(folded: &str) -> bool {
    matches!(
        folded,
        "notes"
            | "note"
            | "notatki"
            | "notatka"
            | "description"
            | "opis"
            | "body"
            | "content"
            | "tresc"
            | "text"
            | "tekst"
            | "comments"
            | "uwagi"
            | "details"
            | "szczegoly"
    )
}

fn is_tags_header(folded: &str) -> bool {
    matches!(
        folded,
        "tags"
            | "tag"
            | "tagi"
            | "labels"
            | "etykiety"
            | "categories"
            | "kategorie"
            | "keywords"
            | "slowa kluczowe"
    )
}

/// Lower case without Polish diacritics and surrounding spaces ("Tytuł" → "tytul").
fn fold_header(header: &str) -> String {
    let lowered = to_lower(header.trim());
    let folded: String = lowered
        .chars()
        .map(|c| match c {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            other => other,
        })
        .collect();
    simplified(&folded)
}

// ---- Reading -----------------------------------------------------------------------------------

/// A CSV file as read: its header (names made unique) and rows (each as wide as the header).
#[derive(Debug, Clone)]
pub struct CsvData {
    pub path: String,
    /// File name without its extension.
    pub name: String,
    pub encoding: TextEncoding,
    pub encoding_detected: bool,
    pub separator: char,
    pub header: bool,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub truncated: bool,
}

impl Default for CsvData {
    fn default() -> Self {
        CsvData {
            path: String::new(),
            name: String::new(),
            encoding: TextEncoding::Utf8,
            encoding_detected: true,
            separator: ',',
            header: true,
            columns: Vec::new(),
            rows: Vec::new(),
            truncated: false,
        }
    }
}

struct Parsed {
    records: Vec<Vec<String>>,
    truncated: bool,
}

struct Reader {
    records: Vec<Vec<String>>,
    truncated: bool,
    row: Vec<String>,
    field: String,
    /// The field's length in UTF-16 units (the C++ limits `QString::size()`).
    field_units: usize,
    was_quoted: bool,
    row_has_data: bool,
}

impl Reader {
    fn end_field(&mut self) {
        if self.row.len() < MAX_CSV_IMPORT_COLUMNS {
            if self.field_units > MAX_CSV_IMPORT_CELL_LENGTH {
                let cut = cut_length(&self.field, MAX_CSV_IMPORT_CELL_LENGTH);
                self.field.truncate(cut);
                self.field.push('…');
                self.truncated = true;
            }
            self.row.push(std::mem::take(&mut self.field));
        } else {
            self.truncated = true;
        }
        self.field.clear();
        self.field_units = 0;
        self.was_quoted = false;
    }

    fn end_row(&mut self, max_records: usize) -> bool {
        self.end_field();
        if self.row_has_data
            || self.row.len() > 1
            || self.row.first().is_some_and(|f| !f.is_empty())
        {
            self.records.push(std::mem::take(&mut self.row));
        }
        self.row.clear();
        self.row_has_data = false;
        self.records.len() < max_records
    }

    fn push(&mut self, c: char) {
        self.field.push(c);
        self.field_units += c.len_utf16();
    }
}

/// Bounded RFC 4180 parsing: CRLF / LF / CR end records outside quotes, `""` is a quote, a stray
/// quote inside an unquoted field is text.
fn parse_bounded(text: &str, separator: char, max_records: usize, for_detection: bool) -> Parsed {
    let mut r = Reader {
        records: Vec::new(),
        truncated: false,
        row: Vec::new(),
        field: String::new(),
        field_units: 0,
        was_quoted: false,
        row_has_data: false,
    };
    let mut quoted = false;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek().is_some_and(|&(_, n)| n == '"') {
                    r.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else if r.field_units <= MAX_CSV_IMPORT_CELL_LENGTH {
                r.push(c);
            } else {
                r.truncated = true;
            }
            continue;
        }
        if c == separator {
            r.end_field();
            r.row_has_data = true;
        } else if c == '\r' || c == '\n' {
            let mut end = i + 1;
            if c == '\r' && chars.peek().is_some_and(|&(_, n)| n == '\n') {
                chars.next();
                end += 1;
            }
            if !r.end_row(max_records) {
                // More records follow (anything but blank lines).
                if text[end..].chars().any(|k| !is_space(k)) {
                    r.truncated = !for_detection;
                }
                return Parsed {
                    records: r.records,
                    truncated: r.truncated,
                };
            }
        } else if c == '"' && r.field.is_empty() && !r.was_quoted {
            quoted = true;
            r.was_quoted = true;
            r.row_has_data = true;
        } else if r.field_units <= MAX_CSV_IMPORT_CELL_LENGTH {
            r.push(c);
            r.row_has_data = true;
        } else {
            r.truncated = true;
        }
    }
    if r.row_has_data || !r.field.is_empty() || !r.row.is_empty() {
        r.end_row(max_records);
    }
    Parsed {
        records: r.records,
        truncated: r.truncated,
    }
}

/// Excel's first line "sep=;" names the separator: (the separator, the bytes to skip).
fn excel_separator_line(text: &str) -> Option<(char, usize)> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| regex("(?i)^\"?sep=(.)\"?[ \\t]*(?:\\r\\n|\\n|\\r|$)"));
    let head = &text[..cut_length(text, 16)];
    let m = RE.captures(head)?;
    Some((m[1].chars().next()?, m.get(0)?.end()))
}

fn detect_separator(text: &str, path: &str) -> char {
    if paths::extension(path) == ".tsv" {
        return '\t';
    }
    let mut best = ',';
    let mut best_score = 0;
    for sep in [',', ';', '\t', '|'] {
        let p = parse_bounded(text, sep, DETECT_RECORDS, true);
        let Some(first) = p.records.first() else {
            continue;
        };
        let width = first.len();
        if width < 2 {
            continue;
        }
        let score = p.records.iter().filter(|r| r.len() == width).count();
        if score > best_score {
            best = sep;
            best_score = score;
        }
    }
    best
}

// ---- Cells -------------------------------------------------------------------------------------

/// A number as a spreadsheet writes it ("1 234,50", "1,234.50", "1.234,50", "12,5", "1e3").
pub fn is_csv_number(cell: &str) -> Option<f64> {
    static PLAIN: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^-?(?:0|[1-9][0-9]*)(?:[.,][0-9]+)?(?:[eE][-+]?[0-9]+)?$"));
    static SPACED: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"^-?[1-9][0-9]{0,2}(?:[ \x{00A0}\x{202F}\x{2009}][0-9]{3})+(?:[.,][0-9]+)?$")
    });
    static COMMA_THOUSANDS: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^-?[1-9][0-9]{0,2}(?:,[0-9]{3})+(?:\.[0-9]+)?$"));
    static DOT_THOUSANDS: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^-?[1-9][0-9]{0,2}(?:\.[0-9]{3})+(?:,[0-9]+)?$"));
    let mut s = cell.trim().to_owned();
    if s.is_empty() || utf16_len(&s) > 40 {
        return None;
    }
    // Leading zeros ("007", "00-950") and a plus sign ("+48 …") are codes, not numbers.
    if s.starts_with('0') && s.chars().nth(1).is_some_and(is_digit) {
        return None;
    }
    if PLAIN.is_match(&s) {
        s = s.replace(',', ".");
    } else if SPACED.is_match(&s) {
        s.retain(|c| !matches!(c, ' ' | '\u{A0}' | '\u{202F}' | '\u{2009}'));
        s = s.replace(',', ".");
    } else if COMMA_THOUSANDS.is_match(&s) && s.matches(',').count() > 1 {
        s = s.replace(',', "");
    } else if COMMA_THOUSANDS.is_match(&s) && s.contains('.') {
        s = s.replace(',', "");
    } else if DOT_THOUSANDS.is_match(&s) && (s.matches('.').count() > 1 || s.contains(',')) {
        s = s.replace('.', "").replace(',', ".");
    } else {
        return None;
    }
    let d = to_double(&s)?;
    if !d.is_finite() {
        return None;
    }
    // Integers beyond 2^53 are identifiers (they would lose digits).
    if d.abs() > 9_007_199_254_740_992.0 {
        return None;
    }
    Some(d)
}

pub fn csv_boolean(cell: &str) -> Option<bool> {
    let s = to_lower(cell.trim());
    match s.as_str() {
        "true" | "yes" | "tak" | "checked" | "✓" | "✔" | "☑" | "prawda" => Some(true),
        "false" | "no" | "nie" | "unchecked" | "☐" | "✗" | "✘" | "fałsz" | "falsz" => {
            Some(false)
        }
        _ => None,
    }
}

fn month_number(word: &str) -> i32 {
    let mut w = to_lower(word);
    if w.ends_with('.') {
        w.pop();
    }
    const ENGLISH: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    const GENITIVE: [&str; 12] = [
        "stycznia",
        "lutego",
        "marca",
        "kwietnia",
        "maja",
        "czerwca",
        "lipca",
        "sierpnia",
        "września",
        "października",
        "listopada",
        "grudnia",
    ];
    const NOMINATIVE: [&str; 12] = [
        "styczeń",
        "luty",
        "marzec",
        "kwiecień",
        "maj",
        "czerwiec",
        "lipiec",
        "sierpień",
        "wrzesień",
        "październik",
        "listopad",
        "grudzień",
    ];
    const SHORT: [&str; 12] = [
        "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
    ];
    let units = utf16_len(&w);
    for i in 0..12 {
        if w == ENGLISH[i]
            || w == GENITIVE[i]
            || w == NOMINATIVE[i]
            || w == SHORT[i]
            || (units >= 3 && ENGLISH[i].starts_with(&w) && units <= 4)
        {
            return i as i32 + 1;
        }
    }
    0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateOrder {
    #[default]
    Auto,
    DayFirst,
    MonthFirst,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsvDate {
    pub date: Date,
    pub time: Option<Time>,
    /// An instant ("Z", an offset): date and time are UTC.
    pub utc: bool,
    /// "05/06/2026": day and month could be swapped.
    pub ambiguous: bool,
}

fn int_of(s: &str) -> i32 {
    string_to_i32(s).unwrap_or(0)
}

fn make_date(year: i32, month: i32, day: i32) -> Option<Date> {
    if !(1..=9999).contains(&year) {
        return None;
    }
    Date::new(
        year as i16,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()
}

/// "2026-11-20", "20.11.2026", "11/20/2026", "20 listopada 2026", "Nov 20, 2026", with an optional
/// time "14:30", "2:30pm", "14:30:00Z", "T14:30:00+01:00".
pub fn parse_csv_date(cell: &str, order: DateOrder) -> Option<CsvDate> {
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        regex(&format!(
            r"(?:[ T]+|,{WS}*)([0-9]{{1,2}})[:.]([0-9]{{2}})(?::([0-9]{{2}})(?:[.,][0-9]+)?)?{WS}*([aApP]\.?[mM]\.?)?{WS}*(Z|[+-][0-9]{{2}}:?[0-9]{{2}}|UTC|GMT)?$"
        ))
    });
    static ISO: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^([0-9]{4})[-/.]([0-9]{1,2})[-/.]([0-9]{1,2})$"));
    static NUMERIC: LazyLock<FancyRegex> = LazyLock::new(|| {
        fancy(&format!(
            r"^([0-9]{{1,2}})([./-])([0-9]{{1,2}})\2([0-9]{{4}}|[0-9]{{2}})(?:{WS}*r\.?)?$"
        ))
    });
    static DAY_MONTH_NAME: LazyLock<Regex> = LazyLock::new(|| {
        regex(&format!(
            r"^([0-9]{{1,2}})\.?{WS}+(\p{{L}}+\.?){WS}+([0-9]{{4}})(?:{WS}*r\.?)?$"
        ))
    });
    static MONTH_NAME_DAY: LazyLock<Regex> = LazyLock::new(|| {
        regex(&format!(
            r"^(\p{{L}}+\.?){WS}+([0-9]{{1,2}})(?:st|nd|rd|th)?,?{WS}+([0-9]{{4}})$"
        ))
    });
    let s = cell.trim();
    let units = utf16_len(s);
    if !(6..=48).contains(&units) {
        return None;
    }
    let mut date_part = s;
    let mut time: Option<Time> = None;
    let mut zone = String::new();
    if let Some(m) = TIME.captures(s)
        && m.get(0).is_some_and(|w| w.start() > 0)
    {
        let mut hour = int_of(m.get(1).map_or("", |g| g.as_str()));
        let minute = int_of(m.get(2).map_or("", |g| g.as_str()));
        let second = int_of(m.get(3).map_or("", |g| g.as_str()));
        let ampm = to_lower(m.get(4).map_or("", |g| g.as_str()));
        if !ampm.is_empty() {
            if !(1..=12).contains(&hour) {
                return None;
            }
            let pm = ampm.starts_with('p');
            hour = (hour % 12) + if pm { 12 } else { 0 };
        }
        if !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second) {
            return None;
        }
        time = Time::new(hour as i8, minute as i8, second as i8, 0).ok();
        zone = m.get(5).map_or("", |g| g.as_str()).to_owned();
        date_part = &s[..m.get(0).map_or(s.len(), |w| w.start())];
    }
    let mut date_part = date_part.trim();
    if date_part.ends_with(',') {
        date_part = &date_part[..date_part.len() - 1];
    }
    let mut date: Option<Date> = None;
    let mut ambiguous = false;
    if let Some(m) = ISO.captures(date_part) {
        date = make_date(int_of(&m[1]), int_of(&m[2]), int_of(&m[3]));
    } else if let Ok(Some(m)) = NUMERIC.captures(date_part) {
        let a = int_of(&m[1]);
        let b = int_of(&m[3]);
        let mut year = int_of(&m[4]);
        if m[4].len() == 2 {
            year += if year < 70 { 2000 } else { 1900 };
        }
        let mut day_first = &m[2] != "/";
        match order {
            DateOrder::DayFirst => day_first = true,
            DateOrder::MonthFirst => day_first = false,
            DateOrder::Auto => {}
        }
        if a > 12 && b <= 12 {
            day_first = true;
        } else if b > 12 && a <= 12 {
            day_first = false;
        }
        ambiguous = a <= 12 && b <= 12 && a != b;
        date = if day_first {
            make_date(year, b, a)
        } else {
            make_date(year, a, b)
        };
    } else if let Some(m) = DAY_MONTH_NAME.captures(date_part) {
        let month = month_number(&m[2]);
        if month != 0 {
            date = make_date(int_of(&m[3]), month, int_of(&m[1]));
        }
    } else if let Some(m) = MONTH_NAME_DAY.captures(date_part) {
        let month = month_number(&m[1]);
        if month != 0 {
            date = make_date(int_of(&m[3]), month, int_of(&m[2]));
        }
    }
    let date = date?;
    if !(1000..=9999).contains(&i32::from(date.year())) {
        return None;
    }
    let mut out = CsvDate {
        date,
        time,
        utc: false,
        ambiguous,
    };
    if !zone.is_empty()
        && let Some(t) = time
    {
        out.utc = true;
        if zone != "Z" && zone != "UTC" && zone != "GMT" {
            let digits: Vec<char> = zone.chars().skip(1).filter(|c| *c != ':').collect();
            let hh: String = digits.iter().take(2).collect();
            let mm: String = digits.iter().rev().take(2).rev().collect();
            let minutes = int_of(&hh) * 60 + int_of(&mm);
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let seconds = sign * minutes * 60;
            if seconds.abs() > 16 * 3600 {
                return None;
            }
            let at = Offset::from_seconds(seconds)
                .ok()?
                .to_timestamp(date.to_datetime(t))
                .ok()?;
            let utc = Offset::UTC.to_datetime(at);
            out.date = utc.date();
            out.time = Some(utc.time());
        }
    }
    Some(out)
}

/// A cell's items by `separator` (", " also splits at "," without the space; "\n" by lines),
/// trimmed, quotes around an item removed, empty items and repeats dropped.
pub fn split_list(cell: &str, separator: &str) -> Vec<String> {
    let items: Vec<String> = if separator == "\n" {
        cell.replace("\r\n", "\n")
            .split('\n')
            .map(str::to_owned)
            .collect()
    } else {
        let trimmed = separator.trim();
        let sep = if trimmed.is_empty() {
            separator
        } else {
            trimmed
        };
        cell.split(sep).map(str::to_owned).collect()
    };
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let mut t = item.trim().to_owned();
        if utf16_len(&t) >= 2 && t.starts_with('"') && t.ends_with('"') {
            t = t[1..t.len() - 1].trim().to_owned();
        }
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// A frontmatter key from a header: characters YAML keys would need quotes for removed.
pub fn property_key(header: &str) -> String {
    let mut s = simplified(header);
    s.retain(|c| {
        !(matches!(
            c,
            ':' | '#'
                | '{'
                | '}'
                | '['
                | ']'
                | ','
                | '&'
                | '*'
                | '!'
                | '|'
                | '>'
                | '\''
                | '"'
                | '%'
                | '@'
                | '`'
        ) || matches!(
            c.general_category(),
            GeneralCategory::Control | GeneralCategory::Format
        ))
    });
    let mut s = simplified(&s);
    while s.starts_with(['-', '?', '.']) {
        s = s[1..].trim().to_owned();
    }
    if utf16_len(&s) > 80 {
        s.truncate(cut_length(&s, 80));
    }
    s
}

// ---- Public helpers ----------------------------------------------------------------------------

pub fn looks_like_csv(file: &InputFile) -> bool {
    let ext = paths::extension(&file.path);
    if ext != ".csv" && ext != ".tsv" {
        return false;
    }
    !file.data.is_empty()
}

/// Where an attachment downloaded beforehand sits in the input.
pub fn csv_attachment_input_path(url: &str, name: &str) -> String {
    let digest = Sha1::digest(url.trim().as_bytes());
    let hash: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let mut file = paths::basename(name.trim()).to_owned();
    if file.is_empty() {
        file = "attachment".to_owned();
    }
    format!("_attachments/{}/{file}", &hash[..16])
}

/// The attachments of an Airtable cell, `[]` for a cell that holds none.
pub fn parse_attachment_cell(cell: &str) -> Vec<CsvAttachmentRef> {
    static ITEM: LazyLock<Regex> = LazyLock::new(|| {
        regex(&format!(
            r"^{WS}*(.*?){WS}*\((https?://[^ \t\n\x0B\x0C\r()]+)\){WS}*(?:,|$)"
        ))
    });
    let mut out = Vec::new();
    let s = cell.trim();
    if !s.ends_with(')') || !s.contains("(http") {
        return out;
    }
    // "name (https://…)" items joined by "," (Airtable) — a name may hold commas and parentheses,
    // an address no spaces.
    let mut pos = 0;
    while pos < s.len() {
        let Some(m) = ITEM.captures(&s[pos..]) else {
            return Vec::new();
        };
        let whole = m.get(0).expect("group 0");
        if whole.end() == 0 {
            return Vec::new();
        }
        out.push(CsvAttachmentRef {
            name: m[1].trim().to_owned(),
            url: m[2].to_owned(),
        });
        pos += whole.end();
        if out.len() > 500 {
            break;
        }
    }
    out
}

/// A cell as a typed value; `None` when it does not fit the type (or the column is skipped).
pub fn csv_cell_value(
    cell: &str,
    kind: CsvColumnType,
    list_separator: &str,
    zone: &TimeZone,
    day_first: bool,
) -> Option<Value> {
    let s = cell.trim();
    match kind {
        CsvColumnType::Skip => None,
        CsvColumnType::Checkbox => {
            if s.is_empty() {
                return Some(Value::Bool(false));
            }
            if let Some(b) = csv_boolean(s) {
                return Some(Value::Bool(b));
            }
            match s {
                "1" => Some(Value::Bool(true)),
                "0" => Some(Value::Bool(false)),
                _ => None,
            }
        }
        CsvColumnType::Auto | CsvColumnType::Text => {
            if s.is_empty() {
                None
            } else {
                Some(Value::String(cell.replace("\r\n", "\n").trim().to_owned()))
            }
        }
        CsvColumnType::Number => {
            let d = is_csv_number(s)?;
            if d == d.floor() && d.abs() < 1e15 {
                Some(Value::Int(d as i64))
            } else {
                Some(Value::Double(d))
            }
        }
        CsvColumnType::Date | CsvColumnType::DateTime => {
            let d = parse_csv_date(
                s,
                if day_first {
                    DateOrder::DayFirst
                } else {
                    DateOrder::MonthFirst
                },
            )?;
            if kind == CsvColumnType::Date || d.time.is_none() {
                let mut day = d.date;
                if d.utc
                    && let Some(t) = d.time
                {
                    day = in_zone(d.date, t, zone)?.date();
                }
                return Some(Value::Date(day));
            }
            let time = d.time?;
            let at: DateTime = if d.utc {
                in_zone(d.date, time, zone)?
            } else {
                d.date.to_datetime(time)
            };
            let t = at.time();
            Some(Value::String(format!(
                "{}T{:02}:{:02}{}",
                brulion_dates::iso_date(at.date()),
                t.hour(),
                t.minute(),
                if t.second() != 0 {
                    format!(":{:02}", t.second())
                } else {
                    String::new()
                }
            )))
        }
        CsvColumnType::List
        | CsvColumnType::Tags
        | CsvColumnType::Links
        | CsvColumnType::Attachments => {
            let items = split_list(
                cell,
                if list_separator.is_empty() {
                    ", "
                } else {
                    list_separator
                },
            );
            if items.is_empty() {
                None
            } else {
                Some(Value::StringList(items))
            }
        }
    }
}

/// A UTC date and time in `zone`.
fn in_zone(date: Date, time: Time, zone: &TimeZone) -> Option<DateTime> {
    let instant = Offset::UTC.to_timestamp(date.to_datetime(time)).ok()?;
    Some(zone.to_datetime(instant))
}

// ---- Reading a file ----------------------------------------------------------------------------

pub fn read_csv(file: &InputFile, options: &CsvImportOptions) -> CsvData {
    let mut out = CsvData {
        path: file.path.clone(),
        ..CsvData::default()
    };
    let mut stem = paths::basename(&file.path).to_owned();
    if let Some(dot) = stem.rfind('.').filter(|&d| d > 0) {
        stem.truncate(dot);
    }
    out.name = if stem.trim().is_empty() {
        "CSV".to_owned()
    } else {
        stem.trim().to_owned()
    };
    let detected = detect_encoding(&file.data);
    let chosen = encoding_from_name(&options.encoding);
    out.encoding_detected = chosen.is_none();
    out.encoding = chosen.unwrap_or(detected.encoding);
    let content = decode_text_as(&file.data, out.encoding);
    let mut view: &str = content.strip_prefix('\u{FEFF}').unwrap_or(&content);
    let mut separator: Option<char> = None;
    if let Some((sep, skip)) = excel_separator_line(view) {
        separator = Some(sep);
        view = &view[skip..];
    }
    if let Some(chosen) = options.separator {
        separator = Some(chosen);
    }
    let separator = separator.unwrap_or_else(|| detect_separator(view, &file.path));
    out.separator = separator;
    let parsed = parse_bounded(view, separator, MAX_CSV_IMPORT_ROWS + 1, false);
    out.truncated = parsed.truncated;
    let mut records = parsed.records;
    // Trailing all-empty records (spreadsheets write rows of separators).
    while records
        .last()
        .is_some_and(|r| r.iter().all(|c| c.trim().is_empty()))
    {
        records.pop();
    }
    if records.is_empty() {
        return out;
    }
    out.header = options.header.unwrap_or_else(|| detect_header(&records));
    let width = records.iter().map(Vec::len).max().unwrap_or(0);
    let mut header: Vec<String> = Vec::new();
    if out.header {
        header = records.remove(0).iter().map(|h| simplified(h)).collect();
    }
    while header.len() < width {
        header.push(String::new());
    }
    // Names for unnamed and repeated columns.
    let mut used: HashSet<String> = HashSet::new();
    for (i, slot) in header.iter_mut().enumerate() {
        let h = if slot.is_empty() {
            tr!("IoMessages", "Column %1", i + 1)
        } else {
            slot.clone()
        };
        let mut unique = h.clone();
        let mut n = 2;
        while used.contains(&case_fold(&unique)) {
            unique = format!("{h} {n}");
            n += 1;
        }
        used.insert(case_fold(&unique));
        *slot = unique;
    }
    if records.len() > MAX_CSV_IMPORT_ROWS {
        records.truncate(MAX_CSV_IMPORT_ROWS);
        out.truncated = true;
    }
    for r in &mut records {
        while r.len() < header.len() {
            r.push(String::new());
        }
    }
    out.columns = header;
    out.rows = records;
    out
}

/// Is the first record a header (as Python's csv.Sniffer: typed columns below text names)?
pub fn detect_header(records: &[Vec<String>]) -> bool {
    if records.len() < 2 {
        return true;
    }
    let first = &records[0];
    let mut empty = 0;
    let mut seen: HashSet<String> = HashSet::new();
    for c in first {
        let t = c.trim();
        if t.is_empty() {
            empty += 1;
            continue;
        }
        if !seen.insert(case_fold(t)) {
            return false; // repeated names: data
        }
    }
    if empty * 2 > first.len() {
        return false;
    }
    // Votes by column (as Python's csv.Sniffer): the header cell differs from a column of numbers,
    // dates or booleans below it.
    let mut votes: i32 = 0;
    let rows = records.len().min(DETECT_RECORDS);
    for col in 0..first.len() {
        let (mut numbers, mut dates, mut bools, mut filled) = (0usize, 0usize, 0usize, 0usize);
        let mut lengths: HashSet<usize> = HashSet::new();
        for record in &records[1..rows] {
            let cell = record.get(col).map_or("", |c| c.trim());
            if cell.is_empty() {
                continue;
            }
            filled += 1;
            numbers += usize::from(is_csv_number(cell).is_some());
            dates += usize::from(parse_csv_date(cell, DateOrder::Auto).is_some());
            bools += usize::from(csv_boolean(cell).is_some());
            lengths.insert(utf16_len(cell));
        }
        if filled == 0 {
            continue;
        }
        let head = first.get(col).map_or("", |c| c.trim());
        let mut typed_vote = |count: usize, head_is_type: bool| {
            if count * 10 >= filled * 8 {
                votes += if head_is_type { -1 } else { 1 };
            }
        };
        typed_vote(numbers, is_csv_number(head).is_some());
        typed_vote(dates, parse_csv_date(head, DateOrder::Auto).is_some());
        typed_vote(bools, csv_boolean(head).is_some());
        if lengths.len() == 1
            && filled >= 2
            && lengths.iter().next().is_some_and(|&l| utf16_len(head) != l)
        {
            votes += 1;
        }
    }
    votes >= 0
}

// ---- Planning ----------------------------------------------------------------------------------

/// What one column becomes.
#[derive(Debug, Clone)]
pub struct CsvColumnPlan {
    pub name: String,
    pub property: String,
    pub inferred: CsvColumnType,
    pub kind: CsvColumnType,
    pub list_separator: String,
    pub day_first: bool,
    pub attachments: bool,
    /// `plan_data`: the column naming the rows (an API's primary field).
    pub primary: bool,
    pub filled: i32,
    pub sample: String,
}

impl Default for CsvColumnPlan {
    fn default() -> Self {
        CsvColumnPlan {
            name: String::new(),
            property: String::new(),
            inferred: CsvColumnType::Text,
            kind: CsvColumnType::Text,
            list_separator: ", ".to_owned(),
            day_first: true,
            attachments: false,
            primary: false,
            filled: 0,
            sample: String::new(),
        }
    }
}

/// One file's plan.
#[derive(Debug, Clone, Default)]
pub struct CsvFilePlan {
    pub data: CsvData,
    pub columns: Vec<CsvColumnPlan>,
    /// `None`: a template (or nothing usable: the row number).
    pub title_column: Option<usize>,
    pub body_column: Option<usize>,
    /// The title of each row (template or column; empty when the row gives none).
    pub titles: Vec<String>,
    /// Folder of the pages under the import folder ("" = the file's name when several files are
    /// imported, else none).
    pub folder: String,
}

fn detect_list_separator(rows: &[Vec<String>], col: usize, sample: usize) -> String {
    let (mut comma, mut semicolon, mut pipe, mut newline) = (0, 0, 0, 0);
    for row in &rows[..sample] {
        let cell = &row[col];
        comma += i32::from(cell.contains(','));
        semicolon += i32::from(cell.contains(';'));
        pipe += i32::from(cell.contains('|'));
        newline += i32::from(cell.contains('\n'));
    }
    let best = comma.max(semicolon).max(pipe).max(newline);
    if best == 0 || best == comma {
        ", ".to_owned()
    } else if best == semicolon {
        ";".to_owned()
    } else if best == pipe {
        "|".to_owned()
    } else {
        "\n".to_owned()
    }
}

/// The inferred type of a column (without links: they need every file's titles).
fn infer_column(col: &mut CsvColumnPlan, data: &CsvData, c: usize, flavor: CsvFlavor) {
    static SLASH: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^([0-9]{1,2})/([0-9]{1,2})/[0-9]{2,4}"));
    let sample = data.rows.len().min(INFER_ROWS);
    let (
        mut filled,
        mut numbers,
        mut dates,
        mut with_time,
        mut bools,
        mut attachments,
        mut multiline,
    ) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut day_first_votes, mut month_first_votes, mut slash_dates) = (0, 0, 0);
    let mut longest = 0usize;
    for row in &data.rows[..sample] {
        let cell = row[c].trim();
        if cell.is_empty() {
            continue;
        }
        if col.sample.is_empty() {
            col.sample = shortened(cell, SAMPLE_CHARS);
        }
        filled += 1;
        longest = longest.max(utf16_len(cell));
        multiline += usize::from(cell.contains('\n'));
        numbers += usize::from(is_csv_number(cell).is_some());
        bools += usize::from(csv_boolean(cell).is_some());
        if !parse_attachment_cell(cell).is_empty() {
            attachments += 1;
        }
        if let Some(d) = parse_csv_date(cell, DateOrder::Auto) {
            dates += 1;
            with_time += usize::from(d.time.is_some());
            // "a/b/yyyy": which one is the day?
            if let Some(m) = SLASH.captures(cell) {
                slash_dates += 1;
                if int_of(&m[1]) > 12 {
                    day_first_votes += 1;
                } else if int_of(&m[2]) > 12 {
                    month_first_votes += 1;
                }
            }
        }
    }
    for row in &data.rows[sample..] {
        filled += usize::from(!row[c].trim().is_empty());
    }
    col.filled = filled as i32;
    col.day_first = slash_dates == 0 || day_first_votes > month_first_votes;
    let checked = data.rows[..sample]
        .iter()
        .filter(|row| eq_ignoring_case(row[c].trim(), "checked"))
        .count();
    let folded = fold_header(&col.name);
    let seen = filled.min(sample);
    if seen == 0 {
        col.inferred = CsvColumnType::Text;
    } else if bools == seen && (flavor != CsvFlavor::Airtable || checked == seen) {
        col.inferred = CsvColumnType::Checkbox;
    } else if flavor == CsvFlavor::Airtable && checked == seen {
        col.inferred = CsvColumnType::Checkbox;
    } else if numbers == seen {
        col.inferred = CsvColumnType::Number;
    } else if dates == seen {
        col.inferred = if with_time > 0 {
            CsvColumnType::DateTime
        } else {
            CsvColumnType::Date
        };
    } else if attachments * 10 >= seen * 8 {
        col.inferred = CsvColumnType::Attachments;
        col.attachments = true;
    } else if is_tags_header(&folded) {
        col.inferred = CsvColumnType::Tags;
        col.list_separator = detect_list_separator(&data.rows, c, sample);
    } else {
        col.inferred = CsvColumnType::Text;
        // A list (multiple select): short items repeating across rows, many cells with several.
        let sep = detect_list_separator(&data.rows, c, sample);
        if seen >= 3 && longest <= 300 && multiline * 2 < seen {
            let (mut with_separator, mut items) = (0usize, 0usize);
            let mut distinct: HashSet<String> = HashSet::new();
            let mut item_length = 0usize;
            for row in &data.rows[..sample] {
                let cell = &row[c];
                if cell.trim().is_empty() {
                    continue;
                }
                let parts = split_list(cell, &sep);
                with_separator += usize::from(parts.len() > 1);
                items += parts.len();
                for p in &parts {
                    distinct.insert(case_fold(p));
                    item_length += utf16_len(p);
                }
            }
            if items > 0
                && with_separator * 10 >= seen * 3
                && item_length / items <= 30
                && distinct.len() * 10 <= items * 7
            {
                col.inferred = CsvColumnType::List;
                col.list_separator = sep;
            }
        }
    }
}

/// The column naming the rows when none is chosen: by its header, else the first one with (mostly)
/// distinct, short, filled values.
fn guess_title_column(data: &CsvData, columns: &[CsvColumnPlan]) -> Option<usize> {
    for (c, col) in columns.iter().enumerate() {
        if is_title_header(&fold_header(&col.name)) && col.filled > 0 {
            return Some(c);
        }
    }
    let rows = data.rows.len().min(INFER_ROWS);
    for (c, col) in columns.iter().enumerate() {
        let t = col.inferred;
        if matches!(
            t,
            CsvColumnType::Checkbox | CsvColumnType::Number | CsvColumnType::Attachments
        ) {
            continue;
        }
        let mut distinct: HashSet<String> = HashSet::new();
        let mut filled = 0usize;
        let mut longest = 0usize;
        for row in &data.rows[..rows] {
            let cell = row[c].trim();
            if cell.is_empty() {
                continue;
            }
            filled += 1;
            longest = longest.max(utf16_len(cell));
            distinct.insert(case_fold(cell));
        }
        if filled * 10 >= rows * 8 && distinct.len() * 10 >= filled * 8 && longest <= 200 {
            return Some(c);
        }
    }
    if columns.is_empty() { None } else { Some(0) }
}

fn guess_body_column(
    data: &CsvData,
    columns: &[CsvColumnPlan],
    title: Option<usize>,
) -> Option<usize> {
    for (c, col) in columns.iter().enumerate() {
        if Some(c) == title
            || col.inferred != CsvColumnType::Text
            || !is_body_header(&fold_header(&col.name))
        {
            continue;
        }
        let mut total = 0usize;
        let mut filled = 0usize;
        let mut multiline = false;
        for row in &data.rows {
            let cell = &row[c];
            if cell.trim().is_empty() {
                continue;
            }
            filled += 1;
            total += utf16_len(cell);
            multiline = multiline || cell.contains('\n');
        }
        if filled > 0 && (multiline || total / filled > 40) {
            return Some(c);
        }
    }
    None
}

fn column_by_name(columns: &[CsvColumnPlan], name: &str) -> Option<usize> {
    let key = case_fold(name.trim());
    columns.iter().position(|c| case_fold(&c.name) == key)
}

fn row_title(plan: &CsvFilePlan, row: usize, options: &CsvImportOptions) -> String {
    if !options.title_template.trim().is_empty() {
        return simplified(&render_row_template(&options.title_template, plan, row));
    }
    match plan.title_column {
        None => String::new(),
        Some(c) => simplified(&plan.data.rows[row][c]),
    }
}

/// `{{Column}}` / `{{row}}` of `template` filled in for row `row` of `plan`.
pub fn render_row_template(template: &str, plan: &CsvFilePlan, row: usize) -> String {
    static PLACEHOLDER: LazyLock<Regex> =
        LazyLock::new(|| regex(&format!(r"\{{\{{{WS}*([^{{}}]+?){WS}*\}}\}}")));
    static SOURCE: LazyLock<Regex> =
        LazyLock::new(|| regex(&format!(r#"^source\[{WS}*["'](.*)["']{WS}*\]$"#)));
    let mut out = String::new();
    let mut pos = 0;
    for m in PLACEHOLDER.captures_iter(template) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&template[pos..whole.start()]);
        pos = whole.end();
        let mut name = m[1].to_owned();
        // Obsidian Importer's {{source["Column"]}}.
        if let Some(s) = SOURCE.captures(&name) {
            name = s[1].to_owned();
        }
        if eq_ignoring_case(&name, "row") {
            out.push_str(&(row + 1).to_string());
            continue;
        }
        if let Some(c) = column_by_name(&plan.columns, &name) {
            out.push_str(&simplified(&plan.data.rows[row][c]));
        }
    }
    out.push_str(&template[pos..]);
    out
}

/// The plan of one table: columns of `fixed` (by name) keep its type and separator (an API's field
/// types; `primary` marks the title column), the others are inferred; `None` (and a warning) when
/// it has no rows.
pub fn plan_data(
    data: CsvData,
    options: &CsvImportOptions,
    flavor: CsvFlavor,
    warnings: &mut Vec<String>,
    fixed: &HashMap<String, CsvColumnPlan>,
) -> Option<CsvFilePlan> {
    let mut plan = CsvFilePlan {
        data,
        title_column: None,
        body_column: None,
        ..CsvFilePlan::default()
    };
    let path = plan.data.path.clone();
    if plan.data.columns.is_empty() || plan.data.rows.is_empty() {
        warnings.push(tr!(
            "IoMessages",
            "“%1” holds no rows and was skipped.",
            path
        ));
        return None;
    }
    if plan.data.truncated {
        warnings.push(tr!(
            "IoMessages",
            "“%1” is larger than Brulion imports (%2 rows, %3 columns, %4 characters a cell); the rest was left out.",
            path,
            MAX_CSV_IMPORT_ROWS,
            MAX_CSV_IMPORT_COLUMNS,
            MAX_CSV_IMPORT_CELL_LENGTH
        ));
    }
    let mut keys: HashSet<String> = HashSet::new();
    for c in 0..plan.data.columns.len() {
        let mut col = CsvColumnPlan {
            name: plan.data.columns[c].clone(),
            ..CsvColumnPlan::default()
        };
        if let Some(fixed_plan) = fixed.get(&col.name) {
            col = fixed_plan.clone();
            col.name = plan.data.columns[c].clone();
            for row in &plan.data.rows {
                if row[c].trim().is_empty() {
                    continue;
                }
                col.filled += 1;
                if col.sample.is_empty() {
                    col.sample = shortened(&row[c], SAMPLE_CHARS);
                }
            }
        } else {
            infer_column(&mut col, &plan.data, c, flavor);
        }
        let chosen = options.columns.get(&col.name).cloned().unwrap_or_default();
        col.kind = if chosen.kind == CsvColumnType::Auto {
            col.inferred
        } else {
            chosen.kind
        };
        let mut property = property_key(if chosen.property.trim().is_empty() {
            &col.name
        } else {
            &chosen.property
        });
        if property.is_empty() {
            property = tr!("IoMessages", "Column %1", c + 1);
        }
        if col.kind == CsvColumnType::Tags {
            property = "tags".to_owned();
        } else if eq_ignoring_case(&property, "tags") && col.kind == CsvColumnType::List {
            col.kind = CsvColumnType::Tags;
            property = "tags".to_owned();
        }
        if eq_ignoring_case(&property, "brulion")
            || eq_ignoring_case(&property, "aliases")
            || eq_ignoring_case(&property, "source")
            || (eq_ignoring_case(&property, "tags") && col.kind != CsvColumnType::Tags)
        {
            property.push_str(" (CSV)");
        }
        if col.kind != CsvColumnType::Tags {
            let mut unique = property.clone();
            let mut n = 2;
            while keys.contains(&case_fold(&unique)) {
                unique = format!("{property} {n}");
                n += 1;
            }
            keys.insert(case_fold(&unique));
            property = unique;
        }
        col.property = property;
        if !options.list_separator.is_empty() && !fixed.contains_key(&col.name) {
            col.list_separator = options.list_separator.clone();
        }
        plan.columns.push(col);
    }
    if options.title_template.trim().is_empty() {
        let mut title: Option<usize> = None;
        if !options.title_column.trim().is_empty() {
            title = column_by_name(&plan.columns, &options.title_column);
            if title.is_none() {
                warnings.push(tr!(
                    "IoMessages",
                    "“%1” has no column “%2”; Brulion chose the column that names the pages.",
                    path,
                    options.title_column
                ));
            }
        }
        if title.is_none() {
            title = plan
                .columns
                .iter()
                .position(|c| fixed.get(&c.name).is_some_and(|f| f.primary));
        }
        plan.title_column = title.or_else(|| guess_title_column(&plan.data, &plan.columns));
    }
    plan.body_column = if options.body_column == "-" {
        None
    } else if options.body_column.trim().is_empty() {
        guess_body_column(&plan.data, &plan.columns, plan.title_column)
    } else {
        column_by_name(&plan.columns, &options.body_column)
    };
    if plan.body_column == plan.title_column {
        plan.body_column = None;
    }
    let titles: Vec<String> = (0..plan.data.rows.len())
        .map(|r| row_title(&plan, r, options))
        .collect();
    plan.titles = titles;
    Some(plan)
}

/// Columns of `plans` whose items are titles of rows become Links (unless chosen otherwise).
pub fn infer_links(plans: &mut [CsvFilePlan], options: &CsvImportOptions) {
    // Links: a text or list column whose items are (mostly) titles of rows — Airtable's linked
    // records, a "Related" column of a spreadsheet.
    let mut titles: HashSet<String> = HashSet::new();
    for p in plans.iter() {
        for t in &p.titles {
            if !t.is_empty() {
                titles.insert(case_fold(t));
            }
        }
    }
    if titles.len() < 2 {
        return;
    }
    for p in plans.iter_mut() {
        for c in 0..p.columns.len() {
            let (title, body) = (p.title_column, p.body_column);
            let col = &mut p.columns[c];
            if Some(c) == title
                || Some(c) == body
                || (col.inferred != CsvColumnType::Text && col.inferred != CsvColumnType::List)
            {
                continue;
            }
            let sep = if col.inferred == CsvColumnType::List {
                col.list_separator.clone()
            } else {
                ", ".to_owned()
            };
            let (mut items, mut matched) = (0usize, 0usize);
            let rows = p.data.rows.len().min(INFER_ROWS);
            for row in &p.data.rows[..rows] {
                if utf16_len(&row[c]) > 2000 {
                    continue;
                }
                let parts = split_list(&row[c], &sep);
                items += parts.len();
                matched += parts
                    .iter()
                    .filter(|s| titles.contains(&case_fold(s)))
                    .count();
            }
            if items > 0 && matched > 0 && matched * 10 >= items * 8 {
                col.inferred = CsvColumnType::Links;
                col.list_separator = if options.list_separator.is_empty() {
                    sep
                } else {
                    options.list_separator.clone()
                };
                if options
                    .columns
                    .get(&col.name)
                    .is_none_or(|o| o.kind == CsvColumnType::Auto)
                {
                    col.kind = CsvColumnType::Links;
                }
            }
        }
    }
}

/// Plans of every CSV file of `files` (links between rows of all of them inferred together).
pub fn plan_csv(
    files: &[InputFile],
    options: &CsvImportOptions,
    flavor: CsvFlavor,
    warnings: &mut Vec<String>,
) -> Vec<CsvFilePlan> {
    let mut plans = Vec::new();
    for f in files {
        if !looks_like_csv(f) || f.path.starts_with("_attachments/") {
            continue;
        }
        let mut data = read_csv(f, options);
        if flavor == CsvFlavor::Airtable {
            data.name = airtable_table_name(&data.name);
        }
        if let Some(plan) = plan_data(data, options, flavor, warnings, &HashMap::new()) {
            plans.push(plan);
        }
    }
    infer_links(&mut plans, options);
    plans
}

/// "Książki-Grid view" → "Książki".
pub fn airtable_table_name(file_stem: &str) -> String {
    // Airtable names the download "<Table>-<View>.csv" ("Książki-Grid view.csv").
    static VIEW: LazyLock<Regex> =
        LazyLock::new(|| regex(r"(?i)-(?:Grid view|Grid|Widok siatki)(?: [0-9]+)?$"));
    let name = VIEW.replace(file_stem, "").into_owned();
    if name.trim().is_empty() {
        file_stem.to_owned()
    } else {
        name.trim().to_owned()
    }
}

// ---- A row's page ------------------------------------------------------------------------------

fn looks_like_html(text: &str) -> bool {
    static TAGS: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"(?i)<(?:p|br|div|ul|ol|li|b|i|strong|em|a|h[1-6]|span|table)\b[^>]*>")
    });
    TAGS.is_match(text)
}

/// The page of one row.
#[derive(Debug, Clone, Default)]
pub struct CsvRowPage {
    pub frontmatter: VariantMap,
    /// Frontmatter keys in column order.
    pub order: Vec<String>,
    pub body: String,
    /// Cells that did not fit their column's type (kept as text).
    pub mismatched: i32,
}

/// How the conversion finds what lies outside the row.
pub struct CsvRowContext<'a> {
    /// Wiki-link text for a title (the page of another row, "[[Page]]" or "[[Path|Title]]"); unset:
    /// "[[title]]".
    pub link: Option<&'a dyn Fn(&str) -> String>,
    /// An attachment of the input added to the vault: its vault path, or "" when it is not in the
    /// input.
    pub attachment: Option<&'a dyn Fn(&CsvAttachmentRef) -> String>,
    pub zone: TimeZone,
}

impl std::fmt::Debug for CsvRowContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CsvRowContext")
            .field("link", &self.link.is_some())
            .field("attachment", &self.attachment.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for CsvRowContext<'_> {
    fn default() -> Self {
        CsvRowContext {
            link: None,
            attachment: None,
            zone: TimeZone::UTC,
        }
    }
}

fn wiki_title_link(title: &str, context: &CsvRowContext) -> String {
    if title.starts_with("[[") && title.ends_with("]]") {
        return title.to_owned();
    }
    if let Some(link) = context.link {
        return link(title);
    }
    let clean: String = title
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | '|'))
        .collect();
    format!("[[{clean}]]")
}

pub fn csv_row_page(
    plan: &CsvFilePlan,
    row: usize,
    options: &CsvImportOptions,
    context: &CsvRowContext,
) -> CsvRowPage {
    let mut page = CsvRowPage::default();
    let cells = &plan.data.rows[row];
    let mut tags: Vec<String> = Vec::new();
    let mut embeds: Vec<String> = Vec::new();
    for (c, col) in plan.columns.iter().enumerate() {
        if Some(c) == plan.title_column && options.title_template.trim().is_empty() {
            continue;
        }
        if Some(c) == plan.body_column || col.kind == CsvColumnType::Skip {
            continue;
        }
        let cell = &cells[c];
        if cell.trim().is_empty() && col.kind != CsvColumnType::Checkbox {
            continue;
        }
        let value: Option<Value> = match col.kind {
            CsvColumnType::Tags => {
                for item in split_list(cell, &col.list_separator) {
                    let tag = tag_name(&item);
                    if !tag.is_empty() && !tags.contains(&tag) {
                        tags.push(tag);
                    }
                }
                continue;
            }
            CsvColumnType::Links => {
                let links: Vec<String> = split_list(cell, &col.list_separator)
                    .iter()
                    .map(|item| wiki_title_link(item, context))
                    .collect();
                Some(Value::StringList(links))
            }
            CsvColumnType::Attachments => {
                let mut values: Vec<String> = Vec::new();
                let refs = parse_attachment_cell(cell);
                if refs.is_empty() {
                    values.extend(split_list(cell, &col.list_separator));
                }
                for r in &refs {
                    let path = match context.attachment {
                        Some(attachment) if options.attachments => attachment(r),
                        _ => String::new(),
                    };
                    if path.is_empty() {
                        values.push(r.url.clone());
                        continue;
                    }
                    values.push(wiki_link(&path, "", "", "", false));
                    embeds.push(attachment_link(&path, ""));
                }
                Some(Value::StringList(values))
            }
            _ => {
                let value = csv_cell_value(
                    cell,
                    col.kind,
                    &col.list_separator,
                    &context.zone,
                    col.day_first,
                );
                if value.is_none() {
                    page.mismatched += 1;
                    Some(Value::String(cell.trim().to_owned()))
                } else {
                    value
                }
            }
        };
        let Some(value) = value else { continue };
        page.frontmatter.insert(col.property.clone(), value);
        page.order.push(col.property.clone());
    }
    if !tags.is_empty() {
        page.frontmatter
            .insert("tags".to_owned(), Value::StringList(tags));
        page.order.push("tags".to_owned());
    }
    let mut body = String::new();
    if let Some(b) = plan.body_column {
        let text = &cells[b];
        body = if looks_like_html(text) {
            html_to_markdown(text, &HtmlToMarkdownOptions::default()).markdown
        } else {
            text.clone()
        };
        body = normalize_newlines(&body);
    }
    if !embeds.is_empty() {
        // Pictures and PDFs shown on the page (other files are linked from the property).
        let shown: Vec<&String> = embeds.iter().filter(|e| e.starts_with('!')).collect();
        if !shown.is_empty() {
            let joined = shown
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            body = if body.is_empty() {
                joined
            } else {
                format!("{body}\n\n{joined}")
            };
        }
    }
    page.body = body;
    page
}

/// The whole table as a Markdown table page (bounded rows) and whether rows were left out.
pub fn csv_table_page(plan: &CsvFilePlan) -> (String, bool) {
    let mut model = TableModel::default();
    let mut shown: Vec<usize> = Vec::new();
    for (c, col) in plan.columns.iter().enumerate() {
        if col.kind == CsvColumnType::Skip {
            continue;
        }
        shown.push(c);
        model
            .header
            .push(escape_markdown_text(&col.name, false, false));
        model.aligns.push(if col.kind == CsvColumnType::Number {
            TableAlign::Right
        } else {
            TableAlign::None
        });
    }
    let rows = plan.data.rows.len().min(MAX_TABLE_ROWS);
    let truncated = plan.data.rows.len() > MAX_TABLE_ROWS;
    for row in &plan.data.rows[..rows] {
        let mut out: Vec<String> = Vec::new();
        for &c in &shown {
            let v = row[c].trim().replace("\r\n", "\n").replace('\r', "\n");
            let lines: Vec<String> = v
                .split('\n')
                .map(|l| escape_markdown_text(l.trim(), false, false))
                .collect();
            let mut v = lines.join("<br>");
            if v.starts_with('=') {
                v.insert(0, '\\'); // text, not a formula
            }
            out.push(v);
        }
        model.rows.push(out);
    }
    (escape_text_formulas(&serialize_table(&model)), truncated)
}

/// An Obsidian base showing the pages of `folder` as a table with `properties` as its columns.
pub fn csv_base_file(folder: &str, view_name: &str, properties: &[String]) -> String {
    let mut filters = BTreeMap::new();
    filters.insert(
        "and".to_owned(),
        Value::List(vec![
            Value::String(format!(
                "file.inFolder(\"{}\")",
                folder.replace('"', "\\\"")
            )),
            Value::String("file.ext == \"md\"".to_owned()),
        ]),
    );
    let mut order = vec![Value::String("file.name".to_owned())];
    order.extend(properties.iter().map(|p| Value::String(p.clone())));
    let mut view = BTreeMap::new();
    view.insert("type".to_owned(), Value::String("table".to_owned()));
    view.insert("name".to_owned(), Value::String(view_name.to_owned()));
    view.insert("order".to_owned(), Value::List(order));
    let mut base = VariantMap::new();
    base.insert("filters".to_owned(), Value::Map(filters));
    base.insert("views".to_owned(), Value::List(vec![Value::Map(view)]));
    stringify_yaml(&base, &["filters".to_owned(), "views".to_owned()])
}

/// The import of `plans` into `ctx` (pages, attachments, the base; Table mode: table pages), as
/// the CSV and Airtable importers do it. `source_name` goes into the pages' `source` key (nothing
/// when empty).
pub fn import_csv_plans(
    plans: &[CsvFilePlan],
    options: &CsvImportOptions,
    ctx: &mut ImportContext,
    files: &[InputFile],
    source_name: &str,
) {
    use std::cell::RefCell;
    let several = plans.len() > 1;
    // Downloaded attachments by input path.
    let mut inputs: BTreeMap<&str, &InputFile> = BTreeMap::new();
    for f in files {
        if f.path.starts_with("_attachments/") {
            inputs.insert(&f.path, f);
        }
    }
    if options.mode == CsvImportMode::Table {
        for plan in plans {
            let (table, truncated) = csv_table_page(plan);
            let mut fm = VariantMap::new();
            if !source_name.is_empty() {
                fm.insert("source".to_owned(), Value::String(source_name.to_owned()));
            }
            add_title_alias(&mut fm, &plan.data.name);
            let path = ctx.claim_page(&page_segment(&plan.data.name));
            ctx.add_page(
                &path,
                &note_with_frontmatter(&fm, &["aliases".to_owned(), "source".to_owned()], &table),
            );
            if truncated {
                ctx.warn(&tr!(
                    "IoMessages",
                    "“%1” has more than %2 rows; the table page holds the first %2. Import it as one page per row to keep all of them.",
                    plan.data.path,
                    MAX_TABLE_ROWS
                ));
            }
        }
        return;
    }
    // Titles → the page of their first row (links of other rows lead there).
    struct Planned {
        title: String,
        path: VaultPath,
    }
    let mut planned: Vec<Vec<Planned>> = Vec::new();
    let mut page_by_title: HashMap<String, VaultPath> = HashMap::new();
    let (mut untitled, mut repeated) = (0i64, 0i64);
    for plan in plans {
        let mut rows: Vec<Planned> = Vec::new();
        let folder = if !plan.folder.is_empty() {
            plan.folder.clone()
        } else if several {
            page_segment(&plan.data.name)
        } else {
            String::new()
        };
        let mut seen: HashSet<String> = HashSet::new();
        for r in 0..plan.data.rows.len() {
            let mut title = plan.titles.get(r).cloned().unwrap_or_default();
            if title.is_empty() {
                title = format!("{} {}", plan.data.name, r + 1);
                untitled += 1;
            }
            let mut segments: Vec<String> = Vec::new();
            if !folder.is_empty() {
                segments.push(folder.clone());
            }
            if !options.folder_template.trim().is_empty() {
                for s in render_row_template(&options.folder_template, plan, r).split('/') {
                    if !s.trim().is_empty() {
                        segments.push(page_segment(&simplified(s)));
                    }
                }
            }
            segments.push(page_segment(&title));
            let path = ctx.claim_page(&segments.join("/"));
            if !seen.insert(case_fold(&title)) {
                repeated += 1;
            }
            page_by_title
                .entry(case_fold(&title))
                .or_insert_with(|| path.clone());
            rows.push(Planned { title, path });
        }
        planned.push(rows);
    }
    let zone = ctx.options().time_zone.clone();
    let attachment_by_url: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    let ctx_cell = RefCell::new(&mut *ctx);
    let attachment = |r: &CsvAttachmentRef| -> String {
        if let Some(found) = attachment_by_url.borrow().get(&r.url) {
            return found.clone();
        }
        let wanted = csv_attachment_input_path(&r.url, &r.name);
        let mut file = inputs.get(wanted.as_str()).copied();
        if file.is_none() {
            // The file name may have been sanitised by the archive reader: match by the folder.
            let prefix = format!("{}/", paths::dirname(&wanted));
            file = inputs
                .iter()
                .find(|(key, _)| key.starts_with(&prefix))
                .map(|(_, f)| *f);
        }
        let Some(file) = file else {
            return String::new();
        };
        let path = ctx_cell
            .borrow_mut()
            .add_attachment_file(paths::basename(&file.path), file);
        attachment_by_url
            .borrow_mut()
            .insert(r.url.clone(), path.clone());
        path
    };
    let link = |title: &str| -> String {
        let clean: String = title
            .chars()
            .filter(|c| !matches!(c, '[' | ']' | '|'))
            .collect();
        let Some(path) = page_by_title.get(&case_fold(title)) else {
            return format!("[[{clean}]]");
        };
        let stem = paths::page_title(path);
        if stem == clean {
            return format!("[[{stem}]]");
        }
        format!("[[{stem}|{clean}]]")
    };
    let context = CsvRowContext {
        link: Some(&link),
        attachment: Some(&attachment),
        zone,
    };
    let mut mismatched = 0i64;
    for (p, plan) in plans.iter().enumerate() {
        let mut properties: Vec<String> = Vec::new();
        for r in 0..plan.data.rows.len() {
            let mut page = csv_row_page(plan, r, options, &context);
            mismatched += i64::from(page.mismatched);
            for k in &page.order {
                if !properties.contains(k) {
                    properties.push(k.clone());
                }
            }
            let pl = &planned[p][r];
            add_title_alias(&mut page.frontmatter, &pl.title);
            if !source_name.is_empty() {
                page.frontmatter
                    .insert("source".to_owned(), Value::String(source_name.to_owned()));
            }
            let mut order = page.order.clone();
            order.insert(0, "aliases".to_owned());
            if !source_name.is_empty() && !order.iter().any(|k| k == "source") {
                order.push("source".to_owned());
            }
            ctx_cell.borrow_mut().add_page(
                &pl.path,
                &note_with_frontmatter(&page.frontmatter, &order, &page.body),
            );
        }
        // A base next to the pages (not for pages at the notebook's top: it would show every note).
        let relative_folder = if !plan.folder.is_empty() {
            plan.folder.clone()
        } else if several {
            page_segment(&plan.data.name)
        } else {
            String::new()
        };
        let pages_folder =
            paths::join(&ctx_cell.borrow().options().target_folder, &relative_folder);
        if options.base && !plan.data.rows.is_empty() && !pages_folder.is_empty() {
            let base_path = ctx_cell.borrow_mut().claim_file(&paths::join(
                &relative_folder,
                &format!("{}.base", page_segment(&plan.data.name)),
            ));
            ctx_cell.borrow_mut().add_file(
                &base_path,
                csv_base_file(&pages_folder, &plan.data.name, &properties).as_bytes(),
            );
        }
    }
    let mut ctx = ctx_cell.borrow_mut();
    if untitled > 0 {
        ctx.warn(&plural(
            "%n row(s) had no title; their pages are named after the file and the row number.",
            untitled,
        ));
    }
    if repeated > 0 {
        ctx.warn(&plural(
            "%n row(s) have the same title as an earlier row; their pages got a number (“… 2”).",
            repeated,
        ));
    }
    if mismatched > 0 {
        ctx.warn(&plural(
            "%n value(s) did not fit their column's type and were kept as text.",
            mismatched,
        ));
    }
}

// ---- The analysis ------------------------------------------------------------------------------

/// The analysis of the CSV files of an input: what an import of them would do with the options.
pub fn analyze_csv(
    files: &[InputFile],
    options: &CsvImportOptions,
    flavor: CsvFlavor,
    zone: &TimeZone,
) -> CsvAnalysis {
    let mut out = CsvAnalysis::default();
    let plans = plan_csv(files, options, flavor, &mut out.warnings);
    // The sample page of each file, with the links of the whole input.
    let mut titles: HashMap<String, String> = HashMap::new();
    for p in &plans {
        for t in &p.titles {
            if !t.is_empty() {
                titles.entry(case_fold(t)).or_insert_with(|| t.clone());
            }
        }
    }
    for plan in &plans {
        let mut a = CsvFileAnalysis {
            path: plan.data.path.clone(),
            name: plan.data.name.clone(),
            encoding: encoding_name(plan.data.encoding).to_owned(),
            encoding_detected: plan.data.encoding_detected,
            separator: plan.data.separator,
            header: plan.data.header,
            row_count: plan.data.rows.len() as i32,
            truncated: plan.data.truncated,
            ..CsvFileAnalysis::default()
        };
        a.title_column = match plan.title_column {
            Some(c) if options.title_template.trim().is_empty() => plan.columns[c].name.clone(),
            _ => String::new(),
        };
        a.body_column = plan
            .body_column
            .map(|c| plan.columns[c].name.clone())
            .unwrap_or_default();
        for c in &plan.columns {
            a.columns.push(CsvColumnInfo {
                name: c.name.clone(),
                property: c.property.clone(),
                inferred: c.inferred,
                kind: c.kind,
                list_separator: c.list_separator.clone(),
                attachments: c.attachments,
                filled: c.filled,
                sample: c.sample.clone(),
            });
        }
        for r in 0..plan.data.rows.len().min(CSV_PREVIEW_ROWS) {
            a.rows.push(plan.data.rows[r].clone());
            let t = plan.titles.get(r).cloned().unwrap_or_default();
            a.titles.push(if t.is_empty() {
                format!("{} {}", plan.data.name, r + 1)
            } else {
                t
            });
        }
        let mut urls: HashSet<String> = HashSet::new();
        if options.mode == CsvImportMode::Pages && options.attachments {
            for (c, col) in plan.columns.iter().enumerate() {
                if col.kind != CsvColumnType::Attachments {
                    continue;
                }
                for row in &plan.data.rows {
                    for r in parse_attachment_cell(&row[c]) {
                        if urls.insert(r.url.clone()) {
                            a.attachments.push(r);
                        }
                    }
                }
            }
        }
        if options.mode == CsvImportMode::Table {
            a.sample_page = csv_table_page(plan).0;
        } else if !plan.data.rows.is_empty() {
            let link = |title: &str| -> String {
                let shown = titles.get(&case_fold(title)).map_or(title, String::as_str);
                format!("[[{shown}]]")
            };
            let context = CsvRowContext {
                link: Some(&link),
                attachment: None,
                zone: zone.clone(),
            };
            let mut page = csv_row_page(plan, 0, options, &context);
            add_title_alias(
                &mut page.frontmatter,
                a.titles.first().map_or("", String::as_str),
            );
            let mut order = page.order.clone();
            order.insert(0, "aliases".to_owned());
            a.sample_page = note_with_frontmatter(&page.frontmatter, &order, &page.body);
        }
        if utf16_len(&a.sample_page) > MAX_SAMPLE_PAGE {
            let cut = cut_length(&a.sample_page, MAX_SAMPLE_PAGE);
            a.sample_page = format!("{}\n…", &a.sample_page[..cut]);
        }
        out.files.push(a);
    }
    out
}
