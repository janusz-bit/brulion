//! Page properties as typed fields (docs/SYNTAX.md §4 "Editing page properties"; `pageprops.h`):
//! reading the properties of a page — the YAML frontmatter and the leading Logseq `key:: value`
//! lines — with a type per value, and pure single-property edits (content in → content out) that
//! change only the lines of that one property.
//!
//! Writing rules in short: the key part of an edited YAML line is kept as written (quotes, `key :`
//! spacing), lists keep their style (block items at their indentation, untouched items verbatim,
//! flow lists stay flow), new keys go before the closing delimiter, a page without properties gets
//! a new frontmatter block; Logseq lines change only in their value (or key) range. Every YAML edit
//! is verified by parsing the result (the body byte-identical, every other key unchanged, the
//! edited key reads back as intended); frontmatter that cannot be edited safely is refused
//! ([`PropertyEditStatus::Unsafe`]) and the content returned unchanged.
//!
//! # Differences from the C++
//!
//! * [`PageProperty::line`] is `None` where the C++ keeps -1 (a key of an indented root mapping).
//! * Values are [`Value`]s: the C++'s other numeric `QVariant` types (int, float, …) are
//!   [`Value::Int`] / [`Value::Double`]; a `QVariant` holding a null `QString` is
//!   `Value::String("")` (both read as an empty text).

use std::collections::{HashMap, HashSet};

use brulion_text::{Line, detect_eol, split_lines};
use brulion_util::unicode::{eq_ignore_case, nfc, to_lower};

use crate::frontmatter::{
    BYTE_ORDER_MARK, FrontmatterBlock, FrontmatterEntry, find_frontmatter, frontmatter_entries,
    is_yaml_mapping, parse_yaml, parse_yaml_with_keys, rebuild_lines, split_yaml_key_line,
    starts_with_bom, stringify_yaml, yaml_block_scalar, yaml_comment_start, yaml_flow_string,
    yaml_quoted, yaml_scalar, yaml_string,
};
use crate::lines::{
    doc_comment_ranges, indent_of, is_ascii_digit, is_ascii_letter, is_blank, is_space_or_tab,
    mask_ranges, trim_end_blanks,
};
use crate::notemode::NOTE_MODE_KEY;
use crate::properties::{
    clean_name, match_property_line, names_from, parse_property_value, ref_name,
    split_top_level_commas, unique_case_insensitive,
};
use crate::types::VariantMap;
use crate::value::{Value, qt_number};

/// Largest integer kept as a number (as the YAML parser does).
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// Most cells of [`lcs_match`]'s table (16 MB): a list of thousands of items in a note from
/// anywhere must not take all the memory.
const MAX_LCS_CELLS: usize = 1 << 22;

static NULL: Value = Value::Null;

/// The type of a property value (how the panel edits it). Types are never stored: they are read
/// from the value ([`infer_property_type`]), for an empty value from the key elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertyType {
    Text,
    Number,
    Checkbox,
    Date,
    DateTime,
    List,
    Tags,
    Aliases,
    Unsupported,
}

/// Where a property is written: the YAML frontmatter or the leading `key:: value` lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertySource {
    Yaml,
    Logseq,
}

const ALL_TYPES: [PropertyType; 9] = [
    PropertyType::Text,
    PropertyType::Number,
    PropertyType::Checkbox,
    PropertyType::Date,
    PropertyType::DateTime,
    PropertyType::List,
    PropertyType::Tags,
    PropertyType::Aliases,
    PropertyType::Unsupported,
];

/// "text", "number", "checkbox", "date", "datetime", "list", "tags", "aliases", "unsupported".
pub fn property_type_name(t: PropertyType) -> &'static str {
    match t {
        PropertyType::Text => "text",
        PropertyType::Number => "number",
        PropertyType::Checkbox => "checkbox",
        PropertyType::Date => "date",
        PropertyType::DateTime => "datetime",
        PropertyType::List => "list",
        PropertyType::Tags => "tags",
        PropertyType::Aliases => "aliases",
        PropertyType::Unsupported => "unsupported",
    }
}

/// Inverse of [`property_type_name`] (case-insensitive); `None` for any other text.
pub fn parse_property_type(name: &str) -> Option<PropertyType> {
    ALL_TYPES
        .into_iter()
        .find(|&t| eq_ignore_case(name, property_type_name(t)))
}

/// "yaml" | "logseq".
pub fn property_source_name(s: PropertySource) -> &'static str {
    match s {
        PropertySource::Yaml => "yaml",
        PropertySource::Logseq => "logseq",
    }
}

/// Inverse of [`property_source_name`] (case-insensitive); `None` for any other text.
pub fn parse_property_source(name: &str) -> Option<PropertySource> {
    if eq_ignore_case(name, "yaml") {
        Some(PropertySource::Yaml)
    } else if eq_ignore_case(name, "logseq") {
        Some(PropertySource::Logseq)
    } else {
        None
    }
}

/// Keys with a fixed type: tags/tag → Tags, aliases/alias → Aliases (case-insensitive).
pub fn fixed_property_type(key: &str) -> Option<PropertyType> {
    let k = key.trim();
    if eq_ignore_case(k, "tags") || eq_ignore_case(k, "tag") {
        Some(PropertyType::Tags)
    } else if eq_ignore_case(k, "aliases") || eq_ignore_case(k, "alias") {
        Some(PropertyType::Aliases)
    } else {
        None
    }
}

// ---- helpers -------------------------------------------------------------------------------------

fn is_list_type(t: PropertyType) -> bool {
    matches!(
        t,
        PropertyType::List | PropertyType::Tags | PropertyType::Aliases
    )
}

/// `QVariant::toList()` of a list.
fn to_list(v: &Value) -> Vec<Value> {
    match v {
        Value::List(items) => items.clone(),
        Value::StringList(items) => items.iter().map(|s| Value::String(s.clone())).collect(),
        _ => Vec::new(),
    }
}

/// `QVariant::toBool()`.
fn to_bool(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Int(n) => *n != 0,
        Value::Double(d) => *d != 0.0,
        Value::String(s) => !(s.is_empty() || s == "0" || eq_ignore_case(s, "false")),
        Value::StringList(l) if l.len() == 1 => to_bool(&Value::String(l[0].clone())),
        _ => false,
    }
}

fn value_of<'a>(data: &'a VariantMap, key: &str) -> &'a Value {
    data.get(key).unwrap_or(&NULL)
}

fn nfc_lower(s: &str) -> String {
    to_lower(&nfc(s))
}

fn same_name(a: &str, b: &str) -> bool {
    nfc_lower(a) == nfc_lower(b)
}

fn bom_of(content: &str) -> &'static str {
    if starts_with_bom(content) {
        "\u{feff}"
    } else {
        ""
    }
}

fn is_reserved_key(key: &str) -> bool {
    eq_ignore_case(key.trim(), NOTE_MODE_KEY)
}

fn is_logseq_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|c| is_ascii_letter(c) || is_ascii_digit(c) || c == b'_' || c == b'-')
}

fn number_text(v: &Value) -> String {
    match v {
        Value::Double(d) => qt_number(*d),
        _ => v.to_qstring(),
    }
}

/// `QString::toDouble` of a text of ASCII digits, sign, '.' and exponent: `None` on an overflow
/// or when a non-zero number underflows to zero (Qt fails both).
fn qt_to_double(t: &str) -> Option<f64> {
    let d: f64 = t.parse().ok()?;
    if !d.is_finite() {
        return None;
    }
    if d == 0.0 {
        let mantissa = t.split(['e', 'E']).next().unwrap_or("");
        if mantissa.bytes().any(|c| (b'1'..=b'9').contains(&c)) {
            return None;
        }
    }
    Some(d)
}

/// The text a PCRE pattern ending in `$` (no multiline) matches against: `$` also matches before
/// a final "\n".
fn without_final_newline(s: &str) -> &str {
    s.strip_suffix('\n').unwrap_or(s)
}

fn digits_from(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    i
}

/// A date / datetime as written: "YYYY-MM-DD" or "YYYY-MM-DD[T ]HH:mm[:ss]".
#[derive(Debug, Clone, Copy)]
struct DateText {
    year: u32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    has_time: bool,
    separator: char,
    seconds: bool,
}

impl Default for DateText {
    fn default() -> Self {
        DateText {
            year: 0,
            month: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            has_time: false,
            separator: 'T',
            seconds: false,
        }
    }
}

fn number_at(b: &[u8], from: usize, len: usize) -> Option<u32> {
    let part = b.get(from..from + len)?;
    if !part.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(part.iter().fold(0, |n, &c| n * 10 + u32::from(c - b'0')))
}

/// `^(\d{4})-(\d{2})-(\d{2})(?:([T ])(\d{2}):(\d{2})(?::(\d{2}))?)?$` with a valid `QDate` /
/// `QTime`.
fn parse_date_text(s: &str) -> Option<DateText> {
    let b = without_final_newline(s).as_bytes();
    if !(b.len() == 10 || b.len() == 16 || b.len() == 19) {
        return None;
    }
    let mut out = DateText {
        year: number_at(b, 0, 4)?,
        month: number_at(b, 5, 2)?,
        day: number_at(b, 8, 2)?,
        ..DateText::default()
    };
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    // QDate has no year 0.
    if out.year == 0
        || jiff::civil::Date::new(out.year as i16, out.month as i8, out.day as i8).is_err()
    {
        return None;
    }
    if b.len() > 10 {
        if b[10] != b'T' && b[10] != b' ' {
            return None;
        }
        out.has_time = true;
        out.separator = b[10] as char;
        out.hour = number_at(b, 11, 2)?;
        if b[13] != b':' {
            return None;
        }
        out.minute = number_at(b, 14, 2)?;
        if b.len() == 19 {
            if b[16] != b':' {
                return None;
            }
            out.seconds = true;
            out.second = number_at(b, 17, 2)?;
        }
        if out.hour > 23 || out.minute > 59 || out.second > 59 {
            return None;
        }
    }
    Some(out)
}

fn format_date(d: &DateText) -> String {
    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
}

fn format_date_text(d: &DateText) -> String {
    let mut out = format_date(d);
    if d.has_time {
        out.push(d.separator);
        out.push_str(&format!("{:02}:{:02}", d.hour, d.minute));
        if d.seconds {
            out.push_str(&format!(":{:02}", d.second));
        }
    }
    out
}

/// `d` as a datetime: a date alone at 00:00.
fn with_time(mut d: DateText) -> DateText {
    if !d.has_time {
        d.has_time = true;
        d.hour = 0;
        d.minute = 0;
        d.second = 0;
    }
    d
}

/// `[[YYYY-MM-DD]]` (a Logseq journal link) → the date text, else `None`.
fn linked_date(s: &str) -> Option<&str> {
    if s.starts_with("[[") && s.ends_with("]]") && s.len() > 4 {
        let inner = &s[2..s.len() - 2];
        if let Some(d) = parse_date_text(inner)
            && !d.has_time
        {
            return Some(inner);
        }
    }
    None
}

/// A Logseq number: `[-+]?\d+(\.\d+)?` (strict: what a person typed elsewhere stays text).
fn strict_number(s: &str) -> Option<Value> {
    let t = without_final_newline(s);
    let b = t.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let d0 = i;
    i = digits_from(b, i);
    if i == d0 {
        return None;
    }
    if i < b.len() && b[i] == b'.' {
        let f0 = i + 1;
        i = digits_from(b, f0);
        if i == f0 {
            return None;
        }
    }
    if i != b.len() {
        return None;
    }
    if !t.contains('.')
        && let Ok(n) = t.parse::<i64>()
        && (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&n)
    {
        return Some(Value::Int(n));
    }
    qt_to_double(t).map(Value::Double)
}

/// An item of a YAML list as text: scalars as written, an unquoted [[Page]] — a one-string nested
/// list; in a block list two levels deep — as "[[Page]]"; `None` for anything else.
fn yaml_item_text(item: &Value) -> Option<String> {
    match item {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(if *b { "true" } else { "false" }.into()),
        Value::Int(_) | Value::Double(_) => Some(number_text(item)),
        Value::List(_) | Value::StringList(_) => {
            let inner = to_list(item);
            if inner.len() != 1 {
                return None;
            }
            let mut one = inner.into_iter().next()?;
            if one.is_list() {
                let deeper = to_list(&one);
                if deeper.len() != 1 {
                    return None;
                }
                one = deeper.into_iter().next()?;
            }
            match one {
                Value::String(s) => Some(format!("[[{s}]]")),
                _ => None,
            }
        }
        _ => None,
    }
}

/// A YAML value's list items as the panel shows them (empty items dropped; a scalar reads as a
/// list of one).
fn yaml_list_items(value: &Value) -> Vec<String> {
    let items = if value.is_list() {
        to_list(value)
    } else {
        vec![value.clone()]
    };
    items
        .iter()
        .filter(|item| !item.is_null())
        .filter_map(yaml_item_text)
        .collect()
}

fn unsupported_text(v: &Value) -> &'static str {
    if v.is_map() { "{…}" } else { "[…]" }
}

/// The value of a YAML scalar item, read with the parser: `- "a"` → "a".
fn yaml_item_value(item_text: &str) -> Value {
    parse_yaml(&format!("k: {item_text}"))
        .remove("k")
        .unwrap_or_default()
}

// ---- the value to write ---------------------------------------------------------------------------

/// A value as it is to be written, in the canonical form of its type.
#[derive(Debug, Clone)]
struct Intended {
    kind: PropertyType,
    empty: bool,
    /// Text: String; Number: Int / Double; Checkbox: Bool; Date / DateTime: String.
    scalar: Value,
    /// List / Tags / Aliases.
    items: Vec<String>,
}

/// `s` with its line breaks as "\n" and its ends trimmed (as typed text is kept).
fn normalized_text(s: &str) -> String {
    s.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

/// `s` on one line: its line breaks as blanks, its ends trimmed.
fn one_line(s: &str) -> String {
    normalized_text(s).replace('\n', " ")
}

/// The items of a list value as typed, each on one line; blank items dropped.
fn typed_items(value: &Value) -> Vec<String> {
    let mut out: Vec<String> = if value.is_list() {
        to_list(value)
            .iter()
            .map(|v| one_line(&v.to_qstring()))
            .collect()
    } else if !value.is_null() {
        vec![one_line(&value.to_qstring())]
    } else {
        Vec::new()
    };
    out.retain(|s| !s.is_empty());
    out
}

/// `items` as names of `kind` (List items as they are), duplicates dropped case-insensitively;
/// `None` when an item can be no such name.
fn list_names(kind: PropertyType, mut items: Vec<String>) -> Option<Vec<String>> {
    if kind != PropertyType::List {
        for item in &mut items {
            *item = clean_list_item(kind, item);
            if item.is_empty() {
                return None;
            }
        }
    }
    Some(unique_case_insensitive(&items))
}

fn trimmed_text(value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else {
        value.to_qstring().trim().to_string()
    }
}

/// `value` of `kind` in its canonical form; `None` when it is no such value (InvalidValue).
/// `old`: the current value as read (a datetime keeps its separator and seconds).
fn intended_value(value: &Value, kind: PropertyType, old: &Value) -> Option<Intended> {
    let mut out = Intended {
        kind,
        empty: false,
        scalar: Value::Null,
        items: Vec::new(),
    };
    match kind {
        PropertyType::Text | PropertyType::Unsupported => {
            out.kind = PropertyType::Text;
            let s = normalized_text(&if value.is_null() {
                String::new()
            } else {
                value.to_qstring()
            });
            out.empty = s.is_empty();
            if !out.empty {
                out.scalar = Value::String(s);
            }
            Some(out)
        }
        PropertyType::Number => {
            match value {
                Value::Double(d) => {
                    if !d.is_finite() {
                        return None;
                    }
                    out.scalar = Value::Double(*d);
                    return Some(out);
                }
                Value::Int(n) => {
                    out.scalar = Value::Int(*n);
                    return Some(out);
                }
                _ => {}
            }
            let s = trimmed_text(value);
            if s.is_empty() {
                out.empty = true;
                return Some(out);
            }
            out.scalar = parse_number_input(&s)?;
            Some(out)
        }
        PropertyType::Checkbox => {
            if let Value::Bool(b) = value {
                out.scalar = Value::Bool(*b);
                return Some(out);
            }
            let s = trimmed_text(value);
            if s.is_empty() {
                out.empty = true;
                return Some(out);
            }
            if eq_ignore_case(&s, "true") {
                out.scalar = Value::Bool(true);
            } else if eq_ignore_case(&s, "false") {
                out.scalar = Value::Bool(false);
            } else {
                return None;
            }
            Some(out)
        }
        PropertyType::Date | PropertyType::DateTime => {
            let mut s = match value {
                Value::Date(d) => brulion_dates::iso_date(*d),
                Value::DateTime(dt) => format!(
                    "{}T{:02}:{:02}",
                    brulion_dates::iso_date(dt.date()),
                    dt.hour(),
                    dt.minute()
                ),
                _ => trimmed_text(value),
            };
            if s.is_empty() {
                out.empty = true;
                return Some(out);
            }
            if let Some(d) = linked_date(&s) {
                s = d.to_string();
            }
            let d = parse_date_text(&s)?;
            if kind == PropertyType::Date {
                if d.has_time {
                    return None;
                }
                out.scalar = Value::String(format_date_text(&d));
                return Some(out);
            }
            let before = if old.is_null() {
                DateText::default()
            } else {
                parse_date_text(old.to_qstring().trim()).unwrap_or_default()
            };
            // New values: Obsidian's form (`T`); an existing datetime keeps its separator and
            // seconds.
            let mut dt = with_time(d);
            dt.separator = before.separator;
            dt.seconds = dt.seconds || before.seconds;
            out.scalar = Value::String(format_date_text(&dt));
            Some(out)
        }
        PropertyType::List | PropertyType::Tags | PropertyType::Aliases => {
            out.items = list_names(kind, typed_items(value))?;
            out.empty = out.items.is_empty();
            Some(out)
        }
    }
}

/// The value YAML reads back for a scalar Intended (Null when empty).
fn yaml_scalar_value(t: &Intended) -> Value {
    if t.empty {
        Value::Null
    } else {
        t.scalar.clone()
    }
}

fn canonical_yaml(v: &Value) -> String {
    let mut data = VariantMap::new();
    data.insert("k".into(), v.clone());
    stringify_yaml(&data, &[])
}

/// Names of the tags / aliases a YAML value holds (list items as [`yaml_list_items`] reads them,
/// so `- [[Dom]]` is "Dom").
fn yaml_names(value: &Value, kind: PropertyType) -> Vec<String> {
    let tags = kind == PropertyType::Tags;
    if value.is_list() {
        names_from(&Value::StringList(yaml_list_items(value)), tags)
    } else {
        names_from(value, tags)
    }
}

/// The YAML string `old` is text `t` once its ends are trimmed: a text committed unchanged keeps
/// its form.
fn same_trimmed_text(old: &Value, t: &Intended) -> bool {
    let (PropertyType::Text, Value::String(old)) = (t.kind, old) else {
        return false;
    };
    let s = normalized_text(old);
    if t.empty {
        s.is_empty()
    } else {
        Some(s.as_str()) == t.scalar.as_str()
    }
}

/// The YAML value `read` (of a present key) reads as `t`.
fn yaml_reads_as(read: &Value, t: &Intended) -> bool {
    match t.kind {
        PropertyType::List => read.is_list() && yaml_list_items(read) == t.items,
        PropertyType::Tags | PropertyType::Aliases => {
            if t.items.is_empty() {
                return read.is_null() || (read.is_list() && to_list(read).is_empty());
            }
            yaml_names(read, t.kind) == t.items
        }
        _ => canonical_yaml(read) == canonical_yaml(&yaml_scalar_value(t)),
    }
}

// ---- YAML documents -------------------------------------------------------------------------------

#[derive(Default)]
struct YamlDoc<'a> {
    fm: FrontmatterBlock,
    lines: Vec<Line<'a>>,
    data: VariantMap,
    keys: Vec<String>,
    entries: Vec<FrontmatterEntry>,
    /// "" | "notMapping" | "indented"
    problem: &'static str,
}

fn yaml_doc(content: &str) -> Option<YamlDoc<'_>> {
    let fm = find_frontmatter(content)?;
    let lines = split_lines(content);
    let (data, keys) = parse_yaml_with_keys(&fm.yaml);
    let entries = frontmatter_entries(&lines, fm.end_line);
    let problem = if !is_yaml_mapping(&fm.yaml) {
        "notMapping"
    } else {
        let placed: HashSet<&str> = entries.iter().map(|e| e.key.as_str()).collect();
        if keys.iter().any(|k| !placed.contains(k.as_str())) {
            "indented"
        } else {
            ""
        }
    };
    Some(YamlDoc {
        fm,
        lines,
        data,
        keys,
        entries,
        problem,
    })
}

fn entries_of(doc: &YamlDoc<'_>, key: &str) -> Vec<FrontmatterEntry> {
    doc.entries
        .iter()
        .filter(|e| e.key == key)
        .cloned()
        .collect()
}

fn canonical_without(mut data: VariantMap, skip: &[&str]) -> String {
    for k in skip {
        data.remove(*k);
    }
    stringify_yaml(&data, &[])
}

/// Checks an edit of `before` (frontmatter `fm`): the BOM kept, the body byte-identical, every key
/// but `touched` parses to the same value, and `check` accepts the edited mapping.
fn verify_yaml(
    before: &str,
    fm: &FrontmatterBlock,
    after: &str,
    touched: &[&str],
    check: impl Fn(&VariantMap) -> bool,
) -> bool {
    if starts_with_bom(before) != starts_with_bom(after) {
        return false;
    }
    let body = &before[fm.body_start..];
    let before_data = parse_yaml(&fm.yaml);
    let Some(edited) = find_frontmatter(after) else {
        // The whole block went: only when nothing else was in it.
        return after == format!("{}{body}", bom_of(before))
            && canonical_without(before_data, touched).is_empty()
            && check(&VariantMap::new());
    };
    if &after[edited.body_start..] != body {
        return false;
    }
    let after_data = parse_yaml(&edited.yaml);
    canonical_without(after_data.clone(), touched) == canonical_without(before_data, touched)
        && check(&after_data)
}

/// A line with its terminator, for building entries.
#[derive(Debug, Clone, Default)]
struct OutLine {
    text: String,
    eol: String,
}

fn out_line(text: impl Into<String>, eol: impl Into<String>) -> OutLine {
    OutLine {
        text: text.into(),
        eol: eol.into(),
    }
}

fn joined(lines: &[OutLine]) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&l.text);
        out.push_str(&l.eol);
    }
    out
}

/// For each item of `b`, the index of the item of `a` it keeps in a longest common subsequence of
/// the two (`None`: a new item). Quadratic, for the items of one list: past [`MAX_LCS_CELLS`] only
/// the unchanged start and end are kept.
fn lcs_match(a: &[String], b: &[String]) -> Vec<Option<usize>> {
    let n = a.len();
    let m = b.len();
    let mut out = vec![None; m];
    if (n + 1).saturating_mul(m + 1) > MAX_LCS_CELLS {
        let mut p = 0;
        while p < n && p < m && a[p] == b[p] {
            out[p] = Some(p);
            p += 1;
        }
        let mut s = 1;
        while s <= n.min(m) - p && a[n - s] == b[m - s] {
            out[m - s] = Some(n - s);
            s += 1;
        }
        return out;
    }
    let w = m + 1;
    let mut dp = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if a[i] == b[j] {
                dp[(i + 1) * w + j + 1] + 1
            } else {
                dp[(i + 1) * w + j].max(dp[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out[j] = Some(i);
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// The key of a list item for matching old items with new ones.
fn item_match_key(item_value: Value, kind: PropertyType) -> String {
    let one = Value::List(vec![item_value]);
    let keys = if kind == PropertyType::List {
        yaml_list_items(&one)
    } else {
        yaml_names(&one, kind)
    };
    if keys.len() == 1 {
        keys.into_iter().next().unwrap_or_default()
    } else {
        "\0".into() // never matches a new item
    }
}

/// The text after a line's indentation starts a block list item (`- a`, a bare `-`).
fn is_block_item(rest: &str) -> bool {
    rest == "-" || rest.starts_with("- ") || rest.starts_with("-\t")
}

/// The leading blanks of the frontmatter's block list items ("  " when it has none: Obsidian).
fn block_list_indent(doc: &YamlDoc<'_>) -> String {
    for e in &doc.entries {
        for i in e.first + 1..e.last {
            let t = doc.lines[i].text;
            let ind = indent_of(t);
            if is_block_item(&t[ind.chars..]) {
                return t[..ind.chars].to_string();
            }
        }
    }
    "  ".into()
}

/// The items of a flow list between its brackets, as written: split on the commas outside quotes
/// and brackets, trimmed, empty ones dropped.
fn split_flow_items(inner: &str) -> Vec<String> {
    let b = inner.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i64;
    let mut quote = 0u8;
    let mut start = 0;
    for i in 0..=b.len() {
        let c = if i < b.len() { b[i] } else { b',' };
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
            continue;
        }
        if (c == b'"' || c == b'\'') && inner[start..i].trim().is_empty() {
            quote = c;
        } else if c == b'[' || c == b'{' {
            depth += 1;
        } else if c == b']' || c == b'}' {
            depth -= 1;
        } else if c == b',' && depth == 0 {
            let item = inner[start..i].trim();
            if !item.is_empty() {
                out.push(item.to_string());
            }
            start = i + 1;
        }
    }
    out
}

/// The lines of YAML entry `key` holding `t` (with terminators): `old` is the entry it replaces
/// (its key part, comment and list style are kept), `None` for a new one. `keep_comments`: the
/// indented `# comment` lines under a value written on its key line stay after the new value.
fn yaml_entry_text(
    doc: &YamlDoc<'_>,
    old: Option<&FrontmatterEntry>,
    key: &str,
    t: &Intended,
    eol: &str,
    last_eol: &str,
    keep_comments: bool,
) -> String {
    let mut key_part = format!("{}:", yaml_string(key));
    let mut comment = "";
    let mut comment_gap = " ";
    let mut rest = "";
    let mut first_line = "";
    if let Some(old) = old {
        first_line = doc.lines[old.first].text;
        if let Some(kl) = split_yaml_key_line(first_line) {
            key_part = first_line[..kl.colon + 1].to_string();
            let fb = first_line.as_bytes();
            let c = yaml_comment_start(first_line, kl.rest);
            if c < first_line.len() {
                comment = &first_line[c..];
                let mut g = c;
                while g > kl.rest && is_space_or_tab(fb[g - 1]) {
                    g -= 1;
                }
                if g < c && g > kl.rest {
                    comment_gap = &first_line[g..c];
                }
            }
            rest = trim_end_blanks(&first_line[kl.rest..c]);
        }
    }
    // Comment lines under a value on the key line (only comments and blank lines follow it; a
    // block scalar's lines are its text, `#` too): they stay after the new value.
    let mut kept_comments: Vec<OutLine> = Vec::new();
    if let Some(old) = old
        && keep_comments
        && old.last > old.first + 1
        && !rest.starts_with('|')
        && !rest.starts_with('>')
    {
        let only_comments = (old.first + 1..old.last).all(|i| {
            let l = doc.lines[i].text.trim();
            l.is_empty() || l.starts_with('#')
        });
        if only_comments {
            for i in old.first + 1..old.last {
                kept_comments.push(out_line(doc.lines[i].text, doc.lines[i].eol.as_str()));
            }
        }
    }
    let mut out: Vec<OutLine> = Vec::new();
    let with_comment = |line: String, has_value: bool| -> String {
        if comment.is_empty() {
            line
        } else {
            format!(
                "{line}{}{comment}",
                if has_value { comment_gap } else { " " }
            )
        }
    };
    // The entry's last line ends as the old entry did (the kept comments end it when there are).
    let finish = |mut out: Vec<OutLine>, kept: Vec<OutLine>| -> String {
        if let Some(last) = out.last_mut() {
            if kept.is_empty() {
                last.eol = last_eol.to_string();
            } else {
                last.eol = if eol.is_empty() {
                    detect_eol(&doc.fm.yaml).as_str().to_string()
                } else {
                    eol.to_string()
                };
            }
        }
        out.extend(kept);
        joined(&out)
    };

    if !is_list_type(t.kind) {
        if t.empty {
            out.push(out_line(with_comment(key_part, false), eol));
        } else if t.kind == PropertyType::Text && t.scalar.to_qstring().contains('\n') {
            let s = t.scalar.to_qstring();
            if let Some(block) = yaml_block_scalar(&s, "  ") {
                out.push(out_line(format!("{key_part} {}", block[0]), eol));
                for l in &block[1..] {
                    out.push(out_line(l.as_str(), eol));
                }
            } else {
                out.push(out_line(format!("{key_part} {}", yaml_quoted(&s)), eol));
            }
        } else {
            let value = if t.kind == PropertyType::Number {
                number_text(&t.scalar)
            } else {
                yaml_scalar(&t.scalar).unwrap_or_default()
            };
            out.push(out_line(
                with_comment(format!("{key_part} {value}"), true),
                eol,
            ));
        }
        return finish(out, kept_comments);
    }

    if t.items.is_empty() {
        out.push(out_line(with_comment(format!("{key_part} []"), true), eol));
        return finish(out, kept_comments);
    }

    // The style of the old entry: a block list, a flow list or anything else.
    let (block, flow) = match old {
        Some(old) => (
            rest.is_empty() && old.last > old.first + 1,
            rest.starts_with('[') && rest != "[]",
        ),
        None => (false, false),
    };

    if let (true, Some(old)) = (flow, old) {
        // One line; the items as written where they did not change.
        let mut text = rest.to_string();
        let mut comments_inside = false;
        // (A list on its key line with comment lines under it: those stay, the list is that line.)
        if kept_comments.is_empty() {
            for i in old.first + 1..old.last {
                let l = doc.lines[i].text.trim();
                if yaml_comment_start(l, 0) < l.len() {
                    comments_inside = true;
                }
                text.push(' ');
                text.push_str(l);
            }
        }
        let old_raw = if !comments_inside && text.ends_with(']') {
            split_flow_items(&text[1..text.len() - 1])
        } else {
            Vec::new()
        };
        let old_keys: Vec<String> = old_raw
            .iter()
            .map(|raw| item_match_key(yaml_item_value(raw), t.kind))
            .collect();
        let kept = lcs_match(&old_keys, &t.items);
        let parts: Vec<String> = t
            .items
            .iter()
            .enumerate()
            .map(|(k, item)| match kept[k] {
                Some(o) => old_raw[o].clone(),
                None => yaml_flow_string(item),
            })
            .collect();
        let one_line_before = old.last == old.first + 1 || !kept_comments.is_empty();
        let line = format!("{key_part} [{}]", parts.join(", "));
        out.push(out_line(
            if one_line_before {
                with_comment(line, true)
            } else {
                line
            },
            eol,
        ));
        return finish(out, kept_comments);
    }

    // A block list: the key line, then `- item` lines.
    let mut item_prefix = format!("{}- ", block_list_indent(doc));
    struct Unit {
        /// Leading comments / blank lines, then the item line.
        lines: Vec<OutLine>,
        key: String,
    }
    let mut units: Vec<Unit> = Vec::new();
    let mut trailing: Vec<OutLine> = Vec::new(); // comments after the last item
    let mut simple = block;
    if let (true, Some(old)) = (block, old) {
        let mut current = Vec::new();
        let mut item_indent: Option<usize> = None;
        for i in old.first + 1..old.last {
            let l = &doc.lines[i];
            let ind = indent_of(l.text);
            let body = &l.text[ind.chars..];
            if is_blank(l.text) || body.starts_with('#') {
                current.push(out_line(l.text, l.eol.as_str()));
                continue;
            }
            if !is_block_item(body) || item_indent.is_some_and(|c| ind.col != c) {
                simple = false; // a multi-line item or a nested list: rewritten whole
                break;
            }
            if item_indent.is_none() {
                item_indent = Some(ind.col);
                let lb = l.text.as_bytes();
                let mut v = ind.chars + 1;
                while v < lb.len() && is_space_or_tab(lb[v]) {
                    v += 1;
                }
                // `- ` / `-   ` / `-\t` as written; a bare `-` gives the usual `- `.
                item_prefix = if v > ind.chars + 1 {
                    l.text[..v].to_string()
                } else {
                    format!("{}- ", &l.text[..ind.chars])
                };
            }
            current.push(out_line(l.text, l.eol.as_str()));
            let key = item_match_key(yaml_item_value(body[1..].trim()), t.kind);
            units.push(Unit {
                lines: std::mem::take(&mut current),
                key,
            });
        }
        trailing = current;
    }
    let mut old_keys: Vec<String> = Vec::new();
    match old {
        Some(old) if simple => {
            out.push(out_line(first_line, doc.lines[old.first].eol.as_str()));
            old_keys = units.iter().map(|u| u.key.clone()).collect();
        }
        _ => out.push(out_line(with_comment(key_part, false), eol)),
    }
    let kept = lcs_match(&old_keys, &t.items);
    for (k, item) in t.items.iter().enumerate() {
        match kept[k] {
            Some(o) => out.extend(units[o].lines.iter().cloned()),
            None => out.push(out_line(
                format!(
                    "{item_prefix}{}",
                    yaml_scalar(&Value::String(item.clone())).unwrap_or_else(|| yaml_quoted(item))
                ),
                eol,
            )),
        }
    }
    if simple {
        out.extend(trailing);
    }
    finish(out, kept_comments)
}

/// Replace (or add) entry `key` of a frontmatter with `t`; verified. `None`: not safely possible.
fn write_yaml_entry(content: &str, doc: &YamlDoc<'_>, key: &str, t: &Intended) -> Option<String> {
    let entries = entries_of(doc, key);
    let verified = |edited: &str| {
        verify_yaml(content, &doc.fm, edited, &[key], |data| {
            data.get(key).is_some_and(|v| yaml_reads_as(v, t))
        })
    };
    let Some(first) = entries.first() else {
        let eol = doc.lines[doc.fm.end_line - 1].eol.as_str();
        let edited = rebuild_lines(
            &doc.lines,
            &[],
            Some(doc.fm.end_line),
            &yaml_entry_text(doc, None, key, t, eol, eol, true),
        );
        return verified(&edited).then_some(edited);
    };
    // Comment lines under the old value stay — unless they would read as part of the new one
    // (under a block scalar): then they go with the old value.
    for keep_comments in [true, false] {
        let text = yaml_entry_text(
            doc,
            Some(first),
            key,
            t,
            doc.lines[first.first].eol.as_str(),
            doc.lines[first.last - 1].eol.as_str(),
            keep_comments,
        );
        let edited = rebuild_lines(&doc.lines, &entries, Some(first.first), &text);
        if verified(&edited) {
            return Some(edited);
        }
    }
    None
}

/// A new frontmatter block holding only `key` in front of `content`.
fn create_frontmatter(content: &str, key: &str, t: &Intended) -> Option<String> {
    let eol = detect_eol(content).as_str();
    let bom = bom_of(content);
    let body = &content[bom.len()..];
    let empty = YamlDoc::default(); // no entries: default styles
    let out = format!(
        "{bom}---{eol}{}---{eol}{body}",
        yaml_entry_text(&empty, None, key, t, eol, eol, true)
    );
    let fm = find_frontmatter(&out)?;
    if &out[fm.body_start..] != body {
        return None;
    }
    let (data, keys) = parse_yaml_with_keys(&fm.yaml);
    if keys.len() != 1 || keys[0] != key || !yaml_reads_as(value_of(&data, key), t) {
        return None;
    }
    Some(out)
}

// ---- Logseq lines ---------------------------------------------------------------------------------

/// The top-level comma parts of `text`, trimmed, empty ones dropped.
fn comma_parts(text: &str) -> Vec<String> {
    split_top_level_commas(text)
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// One `key:: value` line of the leading block; byte positions in the line's text.
#[derive(Debug, Clone)]
struct LogseqLine {
    line: usize,
    key: String,
    key_from: usize,
    after_colons: usize,
    value_from: usize,
    value_to: usize,
    /// The value as written (trimmed; a `%%comment%%` in it cut off).
    raw: String,
}

/// The leading `key:: value` lines from line `from` on (after blank lines), found as
/// parse_structure finds them: on the text with `%%comments%%` masked, a BOM ignored.
fn logseq_lines(content: &str, lines: &[Line<'_>], from: usize) -> Vec<LogseqLine> {
    let mut out = Vec::new();
    let comments = doc_comment_ranges(content, lines);
    let masked = if comments.is_empty() {
        String::new()
    } else {
        mask_ranges(content, &comments)
    };
    let bom = if starts_with_bom(content) {
        BYTE_ORDER_MARK.len_utf8()
    } else {
        0
    };
    let masked_line = |k: usize| -> &str {
        let whole: &str = if comments.is_empty() {
            lines[k].text
        } else {
            &masked[lines[k].start..lines[k].start + lines[k].text.len()]
        };
        &whole[if k == 0 { bom.min(whole.len()) } else { 0 }..]
    };
    let n = lines.len();
    let mut j = from;
    while j < n && is_blank(masked_line(j)) {
        j += 1;
    }
    while j < n {
        let m = masked_line(j);
        let Some(pm) = match_property_line(m) else {
            break;
        };
        let text = lines[j].text;
        let skip = text.len() - m.len();
        let value = &text[skip + pm.value_from..skip + pm.value_to];
        // The value ends where a `%%comment%%` (masked in `m`) starts.
        let masked_value = &m.as_bytes()[pm.value_from..pm.value_from + value.len()];
        let end = value
            .bytes()
            .zip(masked_value)
            .position(|(a, &b)| a != b)
            .unwrap_or(value.len());
        out.push(LogseqLine {
            line: j,
            key_from: skip,
            after_colons: skip + pm.key.len() + 2,
            value_from: skip + pm.value_from,
            value_to: skip + pm.value_to,
            raw: value[..end].trim().to_string(),
            key: pm.key,
        });
        j += 1;
    }
    out
}

fn body_start_line(content: &str) -> usize {
    find_frontmatter(content).map_or(0, |fm| fm.body_start_line)
}

/// The type a value reads as (`empty` for an empty value).
///
/// YAML (`value` from `parse_yaml`): maps, lists holding maps or deeper lists → Unsupported; fixed
/// keys; bool → Checkbox; numbers → Number; a string "YYYY-MM-DD" (a valid date) → Date;
/// "YYYY-MM-DD[T ]HH:mm[:ss]" → DateTime; a list of scalars and one-string nested lists → List;
/// null → `empty`; any other string → Text.
/// Logseq (`value` = the raw value text): fixed keys; "true" / "false" (any case) → Checkbox; a
/// strict number `[-+]?\d+(\.\d+)?` → Number; a date / datetime, also "[[2026-10-28]]" → Date;
/// all comma parts `[[…]]` / `#…` → List; "" → `empty`; else Text. A string list reads as List.
pub fn infer_property_type(
    key: &str,
    value: &Value,
    source: PropertySource,
    empty: PropertyType,
) -> PropertyType {
    let fixed = fixed_property_type(key);
    if source == PropertySource::Yaml {
        if value.is_map() {
            return PropertyType::Unsupported;
        }
        if value.is_list() {
            for item in to_list(value) {
                if item.is_map() || (item.is_list() && yaml_item_text(&item).is_none()) {
                    return PropertyType::Unsupported;
                }
            }
            return fixed.unwrap_or(PropertyType::List);
        }
        if let Some(f) = fixed {
            return f;
        }
        return match value {
            Value::Null => empty,
            Value::Bool(_) => PropertyType::Checkbox,
            Value::Int(_) | Value::Double(_) => PropertyType::Number,
            Value::String(s) => match parse_date_text(s) {
                Some(d) if d.has_time => PropertyType::DateTime,
                Some(_) => PropertyType::Date,
                None => PropertyType::Text,
            },
            _ => PropertyType::Text,
        };
    }
    if let Some(f) = fixed {
        return f;
    }
    if value.is_list() {
        return PropertyType::List;
    }
    let raw = trimmed_text(value);
    if raw.is_empty() {
        return empty;
    }
    if eq_ignore_case(&raw, "true") || eq_ignore_case(&raw, "false") {
        return PropertyType::Checkbox;
    }
    if strict_number(&raw).is_some() {
        return PropertyType::Number;
    }
    if linked_date(&raw).is_some() {
        return PropertyType::Date;
    }
    if let Some(d) = parse_date_text(&raw) {
        return if d.has_time {
            PropertyType::DateTime
        } else {
            PropertyType::Date
        };
    }
    if matches!(
        parse_property_value(&to_lower(key), &raw),
        Value::StringList(_)
    ) {
        return PropertyType::List;
    }
    PropertyType::Text
}

/// The values a page property holds, as text, for statistics and suggestions: a scalar's text
/// (numbers in their shortest form, booleans "true" / "false"), list items one by one (an
/// unquoted YAML [[Page]] as "[[Page]]"), the names of tags and aliases; nothing for an empty or
/// unsupported value.
pub fn property_value_texts(key: &str, value: &Value, source: PropertySource) -> Vec<String> {
    let kind = infer_property_type(key, value, source, PropertyType::Text);
    if value.is_null() || kind == PropertyType::Unsupported {
        return Vec::new();
    }
    if source == PropertySource::Yaml {
        match kind {
            PropertyType::List => return yaml_list_items(value),
            PropertyType::Tags | PropertyType::Aliases => return yaml_names(value, kind),
            PropertyType::Number => return vec![number_text(value)],
            PropertyType::Checkbox => {
                return vec![if to_bool(value) { "true" } else { "false" }.into()];
            }
            _ => {}
        }
    } else if value.is_list() || kind == PropertyType::Tags || kind == PropertyType::Aliases {
        let mut out = if value.is_list() {
            value.to_string_list()
        } else {
            parse_property_value(&to_lower(key), &value.to_qstring()).to_string_list()
        };
        out.retain(|s| !s.is_empty());
        return out;
    }
    // A scalar: its text.
    let s = value.to_qstring().trim().to_string();
    if s.is_empty() { Vec::new() } else { vec![s] }
}

// ---- reading --------------------------------------------------------------------------------------

/// One page property.
#[derive(Debug, Clone, PartialEq)]
pub struct PageProperty {
    /// As written (YAML key unquoted).
    pub key: String,
    pub source: PropertySource,
    /// The property's type.
    pub kind: PropertyType,
    /// Typed: String (text; date "YYYY-MM-DD"; datetime as written), Int / Double, Bool,
    /// StringList (List / Tags / Aliases); Null when empty.
    pub value: Value,
    /// List: items as written ("[[Dom]]" kept); Tags / Aliases: names without '#'.
    pub items: Vec<String>,
    /// One line for display and previews ("a, b"; "{…}" for a map).
    pub text: String,
    pub empty: bool,
    /// False: Unsupported, or the block cannot be edited safely.
    pub editable: bool,
    /// A text with line breaks.
    pub multiline: bool,
    /// Logseq date written as [[YYYY-MM-DD]].
    pub link_date: bool,
    /// Document line of the key (`None`: a key the line scan cannot place).
    pub line: Option<usize>,
}

impl Default for PageProperty {
    fn default() -> Self {
        PageProperty {
            key: String::new(),
            source: PropertySource::Yaml,
            kind: PropertyType::Text,
            value: Value::Null,
            items: Vec::new(),
            text: String::new(),
            empty: false,
            editable: true,
            multiline: false,
            link_date: false,
            line: None,
        }
    }
}

/// One of the page's property blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagePropertyBlock {
    pub source: PropertySource,
    /// YAML: the opening `---`; Logseq: the first property line.
    pub first_line: usize,
    /// YAML: the closing delimiter; Logseq: the last property line.
    pub last_line: usize,
    /// Keys can be set and added safely.
    pub editable: bool,
    /// "" | "notMapping" | "indented" (a key not at column 0).
    pub problem: &'static str,
}

/// The page properties of a note.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageProperties {
    /// YAML entries in document order (without the note mode key `brulion`), then the Logseq
    /// lines.
    pub items: Vec<PageProperty>,
    pub yaml: Option<PagePropertyBlock>,
    pub logseq: Option<PagePropertyBlock>,
}

impl PageProperties {
    /// Where a new property goes: YAML when there is a YAML block or no block at all, the Logseq
    /// lines when only they exist.
    pub fn add_target(&self) -> PropertySource {
        if self.yaml.is_none() && self.logseq.is_some() {
            PropertySource::Logseq
        } else {
            PropertySource::Yaml
        }
    }

    /// The [`add_target`](Self::add_target) block (or a new YAML block) is editable.
    pub fn can_add(&self) -> bool {
        match self.add_target() {
            PropertySource::Logseq => self.logseq.as_ref().is_some_and(|b| b.editable),
            PropertySource::Yaml => self.yaml.as_ref().is_none_or(|b| b.editable),
        }
    }

    /// The property `key` of `source` (exact key; Logseq keys case-insensitively).
    pub fn find(&self, source: PropertySource, key: &str) -> Option<&PageProperty> {
        self.items.iter().find(|p| {
            p.source == source
                && match source {
                    PropertySource::Yaml => p.key == key,
                    PropertySource::Logseq => same_name(&p.key, key),
                }
        })
    }
}

fn logseq_property(l: &LogseqLine) -> PageProperty {
    let raw = Value::String(l.raw.clone());
    let mut p = PageProperty {
        key: l.key.clone(),
        source: PropertySource::Logseq,
        line: Some(l.line),
        empty: l.raw.is_empty(),
        kind: infer_property_type(&l.key, &raw, PropertySource::Logseq, PropertyType::Text),
        text: l.raw.clone(),
        ..PageProperty::default()
    };
    match p.kind {
        PropertyType::Number => p.value = strict_number(&l.raw).unwrap_or_default(),
        PropertyType::Checkbox => p.value = Value::Bool(eq_ignore_case(&l.raw, "true")),
        PropertyType::Date => {
            if let Some(d) = linked_date(&l.raw) {
                p.value = Value::String(d.to_string());
                p.link_date = true;
            } else {
                p.value = raw;
            }
        }
        PropertyType::List => {
            p.items = comma_parts(&l.raw);
            p.value = Value::StringList(p.items.clone());
        }
        PropertyType::Tags | PropertyType::Aliases => {
            p.items = parse_property_value(&to_lower(&l.key), &l.raw).to_string_list();
            p.value = Value::StringList(p.items.clone());
            p.empty = p.items.is_empty();
        }
        _ => {
            if !p.empty {
                p.value = raw;
            }
        }
    }
    if is_list_type(p.kind) {
        p.text = p.items.join(", ");
    }
    p
}

fn yaml_property(key: &str, v: &Value, line: Option<usize>, block_editable: bool) -> PageProperty {
    let mut p = PageProperty {
        key: key.to_string(),
        source: PropertySource::Yaml,
        line,
        kind: infer_property_type(key, v, PropertySource::Yaml, PropertyType::Text),
        empty: v.is_null(),
        ..PageProperty::default()
    };
    match p.kind {
        PropertyType::List | PropertyType::Tags | PropertyType::Aliases => {
            p.items = if p.kind == PropertyType::List {
                yaml_list_items(v)
            } else {
                yaml_names(v, p.kind)
            };
            p.value = Value::StringList(p.items.clone());
            p.text = p.items.join(", ");
            p.empty = p.items.is_empty();
        }
        PropertyType::Number => {
            p.value = v.clone();
            p.text = number_text(v);
        }
        PropertyType::Checkbox => {
            let b = to_bool(v);
            p.value = Value::Bool(b);
            p.text = if b { "true" } else { "false" }.into();
        }
        PropertyType::Unsupported => p.text = unsupported_text(v).into(),
        _ => {
            if !p.empty {
                let s = v.to_qstring();
                p.multiline = s.contains('\n');
                p.text = one_line(&s);
                p.value = Value::String(s);
            }
        }
    }
    p.editable = block_editable && p.kind != PropertyType::Unsupported;
    p
}

/// The page properties of `content` with the lines they were read from.
struct PageRead<'a> {
    props: PageProperties,
    yaml: Option<YamlDoc<'a>>,
    logseq: Vec<LogseqLine>,
    lines: Vec<Line<'a>>,
}

fn read_page(content: &str) -> PageRead<'_> {
    let yaml = yaml_doc(content);
    let lines = match &yaml {
        Some(doc) => doc.lines.clone(),
        None => split_lines(content),
    };
    let mut props = PageProperties::default();
    let mut from = 0;
    if let Some(doc) = &yaml {
        let editable = doc.problem.is_empty();
        props.yaml = Some(PagePropertyBlock {
            source: PropertySource::Yaml,
            first_line: 0,
            last_line: doc.fm.end_line,
            editable,
            problem: doc.problem,
        });
        let mut line_of: HashMap<&str, usize> = HashMap::new();
        for e in &doc.entries {
            line_of.entry(e.key.as_str()).or_insert(e.first);
        }
        for key in &doc.keys {
            if key != NOTE_MODE_KEY {
                // (the page header's mode toggle stands for it)
                props.items.push(yaml_property(
                    key,
                    value_of(&doc.data, key),
                    line_of.get(key.as_str()).copied(),
                    editable,
                ));
            }
        }
        from = doc.fm.body_start_line;
    }
    let logseq = logseq_lines(content, &lines, from);
    if let (Some(first), Some(last)) = (logseq.first(), logseq.last()) {
        props.logseq = Some(PagePropertyBlock {
            source: PropertySource::Logseq,
            first_line: first.line,
            last_line: last.line,
            editable: true,
            problem: "",
        });
        props.items.extend(logseq.iter().map(logseq_property));
    }
    PageRead {
        props,
        yaml,
        logseq,
        lines,
    }
}

/// The page properties of `content` — a whole note, or a frontmatter row's body. The Logseq lines
/// are found as `parse_note` finds them (after the frontmatter and blank lines, `%%comments%%`
/// masked, a BOM ignored). Linear in `content`.
pub fn read_page_properties(content: &str) -> PageProperties {
    read_page(content).props
}

/// The tags / aliases of the page's properties (YAML and Logseq, deduplicated
/// case-insensitively).
pub fn page_list_items(props: &PageProperties, kind: PropertyType) -> Vec<String> {
    let out: Vec<String> = props
        .items
        .iter()
        .filter(|p| fixed_property_type(&p.key) == Some(kind) && p.kind == kind)
        .flat_map(|p| p.items.iter().cloned())
        .collect();
    unique_case_insensitive(&out)
}

/// Another property of the page (not `except` = (source, key) itself) has the key `key`.
fn page_has_key(props: &PageProperties, key: &str, except: Option<(PropertySource, &str)>) -> bool {
    props.items.iter().any(|p| {
        if let Some((source, except_key)) = except
            && p.source == source
            && match p.source {
                PropertySource::Logseq => same_name(&p.key, except_key),
                PropertySource::Yaml => p.key == except_key,
            }
        {
            return false;
        }
        same_name(&p.key, key)
    })
}

fn replace_line(lines: &[Line<'_>], at: usize, text: &str) -> String {
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        out.push_str(if i == at { text } else { l.text });
        out.push_str(l.eol.as_str());
    }
    out
}

fn logseq_item(name: &str, hash: bool) -> String {
    if name.contains(',') || (hash && name.contains(' ')) {
        format!("{}{name}]]", if hash { "#[[" } else { "[[" })
    } else if hash {
        format!("#{name}")
    } else {
        name.to_string()
    }
}

/// The value text of a Logseq line holding `t` (`old`: the line now, `None` for a new one).
fn logseq_value_text(t: &Intended, old: Option<&LogseqLine>) -> String {
    if t.empty && !is_list_type(t.kind) {
        return String::new();
    }
    match t.kind {
        PropertyType::Text => one_line(&t.scalar.to_qstring()),
        PropertyType::Number => number_text(&t.scalar),
        PropertyType::Checkbox => if to_bool(&t.scalar) { "true" } else { "false" }.into(),
        PropertyType::Date => {
            let s = t.scalar.to_qstring();
            if old.is_some_and(|o| linked_date(&o.raw).is_some()) {
                format!("[[{s}]]")
            } else {
                s
            }
        }
        PropertyType::DateTime => t.scalar.to_qstring(),
        PropertyType::List => {
            // A Logseq list is links and tags: those stay as written, any other item becomes a
            // link — also an old text's parts ("a, b" as a list: `[[a]], [[b]]`).
            let out: Vec<String> = t
                .items
                .iter()
                .map(|item| {
                    if ref_name(item).is_empty() {
                        format!("[[{}]]", item.trim())
                    } else {
                        item.clone()
                    }
                })
                .collect();
            out.join(", ")
        }
        PropertyType::Tags | PropertyType::Aliases => {
            let mut old_by_name: HashMap<String, String> = HashMap::new(); // name -> as written
            let mut hash = false;
            if let Some(old) = old {
                for p in comma_parts(&old.raw) {
                    hash = hash || p.starts_with('#');
                    let name = clean_name(&p);
                    if !name.is_empty() {
                        old_by_name.entry(name).or_insert(p);
                    }
                }
            }
            let out: Vec<String> = t
                .items
                .iter()
                .map(|item| {
                    old_by_name
                        .get(item)
                        .cloned()
                        .unwrap_or_else(|| logseq_item(item, hash))
                })
                .collect();
            out.join(", ")
        }
        PropertyType::Unsupported => String::new(),
    }
}

/// The Logseq line `old` holds `t` already, as its own type reads it (`ilosc:: 1.50` is 1.5,
/// `done:: TRUE` is true): a value committed unchanged keeps its form.
fn logseq_holds(old: &LogseqLine, t: &Intended) -> bool {
    if t.empty {
        return old.raw.is_empty();
    }
    match t.kind {
        PropertyType::Number => {
            strict_number(&old.raw).is_some_and(|n| number_text(&n) == number_text(&t.scalar))
        }
        PropertyType::Checkbox => {
            eq_ignore_case(&old.raw, if to_bool(&t.scalar) { "true" } else { "false" })
        }
        _ => false,
    }
}

/// The (key, raw value) pairs of the Logseq block, for verification.
fn logseq_pairs(lines: &[LogseqLine]) -> Vec<(String, String)> {
    lines
        .iter()
        .map(|l| (l.key.clone(), l.raw.clone()))
        .collect()
}

/// `edited` (an edit of `before`) holds the Logseq lines `expected`, and its frontmatter is the
/// one `before` had (none stays none: a body starting with `---` must not become one).
fn verify_logseq(before: &str, edited: &str, expected: &[(String, String)]) -> bool {
    match (find_frontmatter(before), find_frontmatter(edited)) {
        (None, None) => {}
        (Some(b), Some(a)) if b.yaml == a.yaml && b.end_line == a.end_line => {}
        _ => return false,
    }
    let lines = split_lines(edited);
    logseq_pairs(&logseq_lines(edited, &lines, body_start_line(edited))) == expected
}

// ---- edits ----------------------------------------------------------------------------------------

/// The outcome of a property edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyEditStatus {
    Changed,
    Unchanged,
    NotFound,
    /// The block cannot be edited safely (or the edit did not verify): nothing changed.
    Unsafe,
    /// Empty / line break / (Logseq) not `[A-Za-z0-9_-]+`.
    InvalidKey,
    /// Another property of the page has this key (case-insensitive, NFC).
    KeyExists,
    /// `brulion` (the page header's mode toggle stands for it).
    Reserved,
    /// A number that is none, a date that is none, a bad tag / alias.
    InvalidValue,
}

/// The content after an edit and what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyEditResult {
    /// The new content (== the input unless Changed).
    pub content: String,
    pub status: PropertyEditStatus,
}

/// "changed", "unchanged", "notFound", "unsafe", "invalidKey", "keyExists", "reserved",
/// "invalidValue".
pub fn property_edit_status_name(s: PropertyEditStatus) -> &'static str {
    match s {
        PropertyEditStatus::Changed => "changed",
        PropertyEditStatus::Unchanged => "unchanged",
        PropertyEditStatus::NotFound => "notFound",
        PropertyEditStatus::Unsafe => "unsafe",
        PropertyEditStatus::InvalidKey => "invalidKey",
        PropertyEditStatus::KeyExists => "keyExists",
        PropertyEditStatus::Reserved => "reserved",
        PropertyEditStatus::InvalidValue => "invalidValue",
    }
}

fn unchanged(content: &str, status: PropertyEditStatus) -> PropertyEditResult {
    PropertyEditResult {
        content: content.to_string(),
        status,
    }
}

fn changed(content: String) -> PropertyEditResult {
    PropertyEditResult {
        content,
        status: PropertyEditStatus::Changed,
    }
}

/// The status of an edit with key `key` of `source` that [`check_property_key`] finds a problem
/// with.
fn key_problem_status(key: &str, source: PropertySource) -> Option<PropertyEditStatus> {
    match check_property_key(key, source) {
        "" => None,
        "reserved" => Some(PropertyEditStatus::Reserved),
        _ => Some(PropertyEditStatus::InvalidKey),
    }
}

/// The index of the Logseq line of `key` (case-insensitive, NFC) in `lines`.
fn logseq_index(lines: &[LogseqLine], key: &str) -> Option<usize> {
    lines.iter().position(|l| same_name(&l.key, key))
}

fn set_logseq(
    content: &str,
    page: &PageRead<'_>,
    key: &str,
    value: &Value,
    kind: PropertyType,
) -> PropertyEditResult {
    use PropertyEditStatus as S;
    if !is_logseq_key(key) {
        return unchanged(content, S::InvalidKey);
    }
    let Some(last_line) = page.logseq.last() else {
        return unchanged(content, S::NotFound);
    };
    let found = logseq_index(&page.logseq, key);
    let old = found.map(|i| &page.logseq[i]);
    if old.is_none() && page_has_key(&page.props, key, None) {
        return unchanged(content, S::KeyExists);
    }
    let old_value = old.map_or(Value::Null, |o| Value::String(o.raw.clone()));
    let Some(t) = intended_value(value, kind, &old_value) else {
        return unchanged(content, S::InvalidValue);
    };
    let value_text = logseq_value_text(&t, old);
    let mut expected = logseq_pairs(&page.logseq);
    let edited = if let (Some(old), Some(found)) = (old, found) {
        if old.raw == value_text || logseq_holds(old, &t) {
            return unchanged(content, S::Unchanged);
        }
        let line = page.lines[old.line].text;
        let text = if value_text.is_empty() {
            format!("{}{}", &line[..old.after_colons], &line[old.value_to..])
        } else if old.value_from == old.value_to {
            format!(
                "{} {value_text}{}",
                &line[..old.after_colons],
                &line[old.after_colons..]
            )
        } else {
            format!(
                "{}{value_text}{}",
                &line[..old.value_from],
                &line[old.value_to..]
            )
        };
        expected[found].1 = value_text;
        replace_line(&page.lines, old.line, &text)
    } else {
        // A new line after the last one (which gets a line break when it ends the document).
        let last = last_line.line;
        let new_line = if value_text.is_empty() {
            format!("{key}::")
        } else {
            format!("{key}:: {value_text}")
        };
        let mut edited = String::new();
        for (i, l) in page.lines.iter().enumerate() {
            edited.push_str(l.text);
            if i != last {
                edited.push_str(l.eol.as_str());
            } else if l.eol.is_none() {
                edited.push_str(detect_eol(content).as_str());
                edited.push_str(&new_line);
            } else {
                edited.push_str(l.eol.as_str());
                edited.push_str(&new_line);
                edited.push_str(l.eol.as_str());
            }
        }
        expected.push((key.to_string(), value_text));
        edited
    };
    if !verify_logseq(content, &edited, &expected) {
        return unchanged(content, S::Unsafe);
    }
    if t.kind == PropertyType::List && !t.empty {
        // A list must read back as one (an item like `a]]b` cannot be a link).
        let after = read_page(&edited);
        let ok = after
            .props
            .find(PropertySource::Logseq, key)
            .is_some_and(|p| p.kind == PropertyType::List && p.items.len() == t.items.len());
        if !ok {
            return unchanged(content, S::InvalidValue);
        }
    }
    changed(edited)
}

fn remove_logseq(content: &str, page: &PageRead<'_>, key: &str) -> PropertyEditResult {
    let mut drop: HashSet<usize> = HashSet::new();
    let mut expected = Vec::new();
    for l in &page.logseq {
        if same_name(&l.key, key) {
            drop.insert(l.line);
        } else {
            expected.push((l.key.clone(), l.raw.clone()));
        }
    }
    if drop.is_empty() {
        return unchanged(content, PropertyEditStatus::NotFound);
    }
    let lines = &page.lines;
    // The lines without `dropped`; `blank`: the first dropped line stays as an empty line.
    let without = |dropped: &HashSet<usize>, blank: bool| -> String {
        let mut out = String::new();
        let mut last_kept: Option<usize> = None;
        let first_dropped = dropped.iter().copied().min();
        for (i, l) in lines.iter().enumerate() {
            if blank && Some(i) == first_dropped {
                out.push_str(l.eol.as_str());
                last_kept = Some(i);
                continue;
            }
            if dropped.contains(&i) {
                continue;
            }
            out.push_str(l.text);
            out.push_str(l.eol.as_str());
            last_kept = Some(i);
        }
        // The document ended inside the dropped lines without a final line break: so does the
        // result. (A trailing terminator gives a last empty line: dropping that one changes
        // nothing.)
        let ended_without = lines.last().is_some_and(|l| {
            l.eol.is_none() && !l.text.is_empty() && dropped.contains(&(lines.len() - 1))
        });
        if ended_without && let Some(k) = last_kept {
            out.truncate(out.len() - lines[k].eol.as_str().len());
        }
        if starts_with_bom(content) && !starts_with_bom(&out) {
            out.insert(0, BYTE_ORDER_MARK);
        }
        out
    };
    let tries = if expected.is_empty() {
        // The block goes with the blank lines after it: the page gets back its old start. Unless
        // the body would then read differently (it starts with `---` and would become a
        // frontmatter): then the blank lines stay, else an empty line stands for the block.
        let mut with_blanks = drop.clone();
        let mut j = page.logseq.last().map_or(0, |l| l.line + 1);
        while j < lines.len() && is_blank(lines[j].text) {
            with_blanks.insert(j);
            j += 1;
        }
        vec![
            without(&with_blanks, false),
            without(&drop, false),
            without(&drop, true),
        ]
    } else {
        vec![without(&drop, false)]
    };
    for out in tries {
        if verify_logseq(content, &out, &expected) {
            return changed(out);
        }
    }
    unchanged(content, PropertyEditStatus::Unsafe)
}

fn rename_logseq(
    content: &str,
    page: &PageRead<'_>,
    old_key: &str,
    new_key: &str,
) -> PropertyEditResult {
    use PropertyEditStatus as S;
    if !is_logseq_key(new_key) {
        return unchanged(content, S::InvalidKey);
    }
    let Some(found) = logseq_index(&page.logseq, old_key) else {
        return unchanged(content, S::NotFound);
    };
    let l = &page.logseq[found];
    if l.key == new_key {
        return unchanged(content, S::Unchanged);
    }
    if !same_name(new_key, old_key)
        && page_has_key(
            &page.props,
            new_key,
            Some((PropertySource::Logseq, old_key)),
        )
    {
        return unchanged(content, S::KeyExists);
    }
    let line = page.lines[l.line].text;
    let text = format!(
        "{}{new_key}{}",
        &line[..l.key_from],
        &line[l.key_from + l.key.len()..]
    );
    let edited = replace_line(&page.lines, l.line, &text);
    let mut expected = logseq_pairs(&page.logseq);
    expected[found].0 = new_key.to_string();
    if !verify_logseq(content, &edited, &expected) {
        return unchanged(content, S::Unsafe);
    }
    changed(edited)
}

fn holder_of(
    props: &PageProperties,
    source: PropertySource,
    kind: PropertyType,
) -> Option<&PageProperty> {
    // The plural key first (frontmatter_get's order), then the singular one.
    let plural_key = if kind == PropertyType::Tags {
        "tags"
    } else {
        "aliases"
    };
    let mut singular = None;
    for p in &props.items {
        if p.source != source || fixed_property_type(&p.key) != Some(kind) {
            continue;
        }
        if eq_ignore_case(&p.key, plural_key) {
            return Some(p);
        }
        if singular.is_none() {
            singular = Some(p);
        }
    }
    singular
}

/// Key check for `source`: "" when fine, else "empty", "lineBreak", "logseqKey" (a Logseq key may
/// only have the characters `[A-Za-z0-9_-]`), "reserved" (the note mode key `brulion`).
pub fn check_property_key(key: &str, source: PropertySource) -> &'static str {
    if key.trim().is_empty() {
        return "empty";
    }
    if key.contains(['\n', '\r']) {
        return "lineBreak";
    }
    if source == PropertySource::Logseq {
        return if is_logseq_key(key) { "" } else { "logseqKey" };
    }
    if is_reserved_key(key) {
        return "reserved";
    }
    ""
}

/// A tag / alias a person typed, checked: the name to write (trimmed; a tag without its '#'), or
/// "" when it cannot be one (empty, a line break; an alias with `[[`, `]]`, `|`, `#` or `^`).
pub fn clean_list_item(kind: PropertyType, item: &str) -> String {
    if item.contains(['\n', '\r']) {
        return String::new();
    }
    let s = item.trim();
    match kind {
        PropertyType::Aliases => {
            if s.contains("[[") || s.contains("]]") || s.contains(['|', '#', '^']) {
                String::new()
            } else {
                s.to_string()
            }
        }
        PropertyType::Tags => clean_name(s),
        _ => s.to_string(),
    }
}

/// Set `key` of `source` to `value` written as `kind`, adding the key when the block has no such
/// key (and no other property of the page has it, else KeyExists); `key` is matched as written
/// (the YAML key unquoted; Logseq keys case-insensitively). Value forms accepted:
///   Text: a string (multi-line → YAML block scalar; Logseq: line breaks become spaces);
///   Number: a number or a text ([`parse_number_input`]); Checkbox: bool (or "true" / "false");
///   Date: "YYYY-MM-DD"; DateTime: "YYYY-MM-DD HH:mm" or "…THH:mm" (seconds optional);
///   List / Tags / Aliases: a list of strings (blank items dropped; tags lose a leading '#';
///   duplicates dropped case-insensitively). Null / "" / [] = empty.
/// Unchanged when the value already reads the same.
pub fn set_page_property(
    content: &str,
    source: PropertySource,
    key: &str,
    value: &Value,
    kind: PropertyType,
) -> PropertyEditResult {
    use PropertyEditStatus as S;
    if let Some(bad) = key_problem_status(key, source) {
        return unchanged(content, bad);
    }
    // Tags and aliases are lists of names whatever the caller says.
    let kind = fixed_property_type(key).unwrap_or(kind);
    let page = read_page(content);
    if source == PropertySource::Logseq {
        return set_logseq(content, &page, key, value, kind);
    }
    let Some(doc) = &page.yaml else {
        if page_has_key(&page.props, key, None) {
            return unchanged(content, S::KeyExists);
        }
        let Some(t) = intended_value(value, kind, &Value::Null) else {
            return unchanged(content, S::InvalidValue);
        };
        return match create_frontmatter(content, key, &t) {
            Some(out) => changed(out),
            None => unchanged(content, S::Unsafe),
        };
    };
    if !doc.problem.is_empty() {
        return unchanged(content, S::Unsafe);
    }
    let entries = entries_of(doc, key);
    if entries.is_empty() && page_has_key(&page.props, key, None) {
        return unchanged(content, S::KeyExists);
    }
    let old = value_of(&doc.data, key);
    let Some(t) = intended_value(value, kind, old) else {
        return unchanged(content, S::InvalidValue);
    };
    // Already so; a list keeps a form that reads the same (`tags: a, b`) — but an empty list of a
    // type the key has nowhere else (`key:` set as a list) is written as `key: []`.
    let empty_list = t.kind == PropertyType::List && t.empty && !old.is_list();
    if entries.len() == 1 && (same_trimmed_text(old, &t) || (!empty_list && yaml_reads_as(old, &t)))
    {
        return unchanged(content, S::Unchanged);
    }
    match write_yaml_entry(content, doc, key, &t) {
        None => unchanged(content, S::Unsafe),
        Some(out) if out == content => unchanged(content, S::Unchanged),
        Some(out) => changed(out),
    }
}

/// Add the new property `key` to `source` ("Add property…"): refused with KeyExists when the page
/// has the key already, in either block and in any case (NFC), else [`set_page_property`].
pub fn add_page_property(
    content: &str,
    source: PropertySource,
    key: &str,
    value: &Value,
    kind: PropertyType,
) -> PropertyEditResult {
    if let Some(bad) = key_problem_status(key, source) {
        return unchanged(content, bad);
    }
    if page_has_key(&read_page_properties(content), key, None) {
        return unchanged(content, PropertyEditStatus::KeyExists);
    }
    set_page_property(content, source, key, value, kind)
}

/// Remove `key` of `source` (YAML: every duplicate entry). Removing the last property removes the
/// YAML block (unless the body would then start a frontmatter of its own) or the Logseq lines with
/// the blank lines after them.
pub fn remove_page_property(
    content: &str,
    source: PropertySource,
    key: &str,
) -> PropertyEditResult {
    use PropertyEditStatus as S;
    let page = read_page(content);
    if source == PropertySource::Logseq {
        return remove_logseq(content, &page, key);
    }
    if is_reserved_key(key) {
        return unchanged(content, S::Reserved);
    }
    let Some(doc) = &page.yaml else {
        return unchanged(content, S::NotFound);
    };
    let entries = entries_of(doc, key);
    if entries.is_empty() {
        return unchanged(
            content,
            if doc.problem.is_empty() {
                S::NotFound
            } else {
                S::Unsafe
            },
        );
    }
    if !doc.problem.is_empty() {
        return unchanged(content, S::Unsafe);
    }
    let absent = |data: &VariantMap| !data.contains_key(key);
    let empty = (1..doc.fm.end_line)
        .all(|i| entries.iter().any(|e| i >= e.first && i < e.last) || is_blank(doc.lines[i].text));
    if empty {
        // Nothing but blank lines left: the whole block goes — unless the body would then start a
        // frontmatter of its own (then an empty block stays).
        let whole = format!("{}{}", bom_of(content), &content[doc.fm.body_start..]);
        if verify_yaml(content, &doc.fm, &whole, &[key], absent) {
            return changed(whole);
        }
    }
    let edited = rebuild_lines(&doc.lines, &entries, None, "");
    if !verify_yaml(content, &doc.fm, &edited, &[key], absent) {
        return unchanged(content, S::Unsafe);
    }
    changed(edited)
}

/// Rename `old_key` of `source` to `new_key`: only the key text changes (YAML: the key part of the
/// entry's first line; the value lines stay byte-identical). KeyExists when another property of
/// the page has `new_key` (case-insensitive; a change of case alone is allowed).
pub fn rename_page_property(
    content: &str,
    source: PropertySource,
    old_key: &str,
    new_key: &str,
) -> PropertyEditResult {
    use PropertyEditStatus as S;
    if source == PropertySource::Yaml && is_reserved_key(old_key) {
        return unchanged(content, S::Reserved);
    }
    if let Some(bad) = key_problem_status(new_key, source) {
        return unchanged(content, bad);
    }
    let page = read_page(content);
    if source == PropertySource::Logseq {
        return rename_logseq(content, &page, old_key, new_key);
    }
    let Some(doc) = &page.yaml else {
        return unchanged(content, S::NotFound);
    };
    if !doc.problem.is_empty() {
        return unchanged(content, S::Unsafe);
    }
    let entries = entries_of(doc, old_key);
    let Some(kept) = entries.last() else {
        return unchanged(content, S::NotFound);
    };
    if new_key == old_key {
        return unchanged(content, S::Unchanged);
    }
    if !same_name(new_key, old_key)
        && page_has_key(&page.props, new_key, Some((PropertySource::Yaml, old_key)))
    {
        return unchanged(content, S::KeyExists);
    }
    // The entry whose value the page shows (the last of duplicates) keeps its value lines; the
    // other duplicates go.
    let first = doc.lines[kept.first].text;
    let Some(kl) = split_yaml_key_line(first) else {
        return unchanged(content, S::Unsafe);
    };
    let mut renamed = format!(
        "{}{}{}",
        yaml_string(new_key),
        &first[kl.colon..],
        doc.lines[kept.first].eol.as_str()
    );
    for i in kept.first + 1..kept.last {
        renamed.push_str(doc.lines[i].text);
        renamed.push_str(doc.lines[i].eol.as_str());
    }
    let value = value_of(&doc.data, old_key);
    let edited = rebuild_lines(&doc.lines, &entries, Some(kept.first), &renamed);
    let ok = verify_yaml(content, &doc.fm, &edited, &[old_key, new_key], |data| {
        !data.contains_key(old_key)
            && data
                .get(new_key)
                .is_some_and(|v| canonical_yaml(v) == canonical_yaml(value))
    });
    if ok {
        changed(edited)
    } else {
        unchanged(content, S::Unsafe)
    }
}

/// The page's tags / aliases (`kind` Tags | Aliases) for the page header: add `item` to the
/// property holding them (YAML `tags` / `tag` resp. `aliases` / `alias`, else Logseq `tags::` /
/// `tag::` …), creating `tags` / `aliases` where new properties go; Unchanged when the page has it
/// already (case-insensitive, NFC).
pub fn add_page_list_item(content: &str, kind: PropertyType, item: &str) -> PropertyEditResult {
    use PropertyEditStatus as S;
    if kind != PropertyType::Tags && kind != PropertyType::Aliases {
        return unchanged(content, S::InvalidValue);
    }
    let name = clean_list_item(kind, item);
    if name.is_empty() {
        return unchanged(content, S::InvalidValue);
    }
    let props = read_page_properties(content);
    if page_list_items(&props, kind)
        .iter()
        .any(|have| same_name(have, &name))
    {
        return unchanged(content, S::Unchanged);
    }
    let holder = holder_of(&props, PropertySource::Yaml, kind)
        .or_else(|| holder_of(&props, PropertySource::Logseq, kind));
    if let Some(holder) = holder {
        if !holder.editable || holder.kind != kind {
            return unchanged(content, S::Unsafe);
        }
        let mut items = holder.items.clone();
        items.push(name);
        return set_page_property(
            content,
            holder.source,
            &holder.key,
            &Value::StringList(items),
            kind,
        );
    }
    if !props.can_add() {
        return unchanged(content, S::Unsafe);
    }
    let key = if kind == PropertyType::Tags {
        "tags"
    } else {
        "aliases"
    };
    set_page_property(
        content,
        props.add_target(),
        key,
        &Value::StringList(vec![name]),
        kind,
    )
}

/// Take `item` out of every page-level property holding it (case-insensitive, NFC); a property
/// whose list becomes empty is removed. NotFound when no property holds it.
pub fn remove_page_list_item(content: &str, kind: PropertyType, item: &str) -> PropertyEditResult {
    use PropertyEditStatus as S;
    if kind != PropertyType::Tags && kind != PropertyType::Aliases {
        return unchanged(content, S::NotFound);
    }
    let name = if kind == PropertyType::Tags {
        clean_name(item)
    } else {
        item.trim().to_string()
    };
    if name.is_empty() {
        return unchanged(content, S::NotFound);
    }
    let mut current = content.to_string();
    let mut any = false;
    // Each holder in turn (lines move after an edit: read again every time).
    let mut done: HashSet<String> = HashSet::new();
    for _round in 0..16 {
        let props = read_page_properties(&current);
        let mut holder = None;
        for p in &props.items {
            let id = format!("{}:{}", property_source_name(p.source), p.key);
            if done.contains(&id) || fixed_property_type(&p.key) != Some(kind) || p.kind != kind {
                continue;
            }
            if p.items.iter().any(|s| same_name(s, &name)) {
                holder = Some(p);
                done.insert(id);
                break;
            }
        }
        let Some(holder) = holder else {
            break;
        };
        if !holder.editable {
            return unchanged(content, S::Unsafe);
        }
        let mut items = holder.items.clone();
        items.retain(|s| !same_name(s, &name));
        let r = if items.is_empty() {
            remove_page_property(&current, holder.source, &holder.key)
        } else {
            set_page_property(
                &current,
                holder.source,
                &holder.key,
                &Value::StringList(items),
                kind,
            )
        };
        if r.status != S::Changed {
            return unchanged(
                content,
                if r.status == S::Unchanged {
                    S::Unsafe
                } else {
                    r.status
                },
            );
        }
        current = r.content;
        any = true;
    }
    if any {
        changed(current)
    } else {
        unchanged(content, S::NotFound)
    }
}

// ---- conversions ----------------------------------------------------------------------------------

/// The type menu: `value` ([`PageProperty::value`]) as type `to`; `None` when it cannot be kept
/// (text "abc" → Number). Text → List splits on top-level commas; List / Tags / Aliases → Text
/// joins with ", "; List ↔ Tags ↔ Aliases keep the items ('#' stripped for tags); Text → Number
/// [`parse_number_input`]; Number → Text its text; Text → Checkbox "true / tak / yes / 1" → true,
/// "false / nie / no / 0" → false; Checkbox → Text "true" / "false"; Text → Date a valid
/// "YYYY-MM-DD" (also the date of a datetime); Date → DateTime at 00:00; DateTime → Date drops the
/// time; an empty value stays empty (Null, or an empty list for a list type).
pub fn convert_property_value(
    value: &Value,
    from: PropertyType,
    to: PropertyType,
) -> Option<Value> {
    let list_from = is_list_type(from);
    if value.is_null() || (list_from && value.to_string_list().is_empty()) {
        return Some(if is_list_type(to) {
            Value::StringList(Vec::new())
        } else {
            Value::Null
        });
    }
    if from == to {
        return Some(value.clone());
    }
    // Everything as text first (lists joined), then into the target type.
    let mut items = Vec::new();
    let text = if list_from {
        items = value.to_string_list();
        items.join(", ")
    } else if from == PropertyType::Checkbox {
        if to_bool(value) { "true" } else { "false" }.to_string()
    } else if from == PropertyType::Number {
        number_text(value)
    } else {
        value.to_qstring()
    };
    match to {
        PropertyType::Text => Some(Value::String(text)),
        PropertyType::Number => {
            if from == PropertyType::Checkbox || list_from {
                return None;
            }
            parse_number_input(&text)
        }
        PropertyType::Checkbox => match to_lower(text.trim()).as_str() {
            "true" | "tak" | "yes" | "1" => Some(Value::Bool(true)),
            "false" | "nie" | "no" | "0" => Some(Value::Bool(false)),
            _ => None,
        },
        PropertyType::Date | PropertyType::DateTime => {
            let d = parse_date_text(text.trim())?;
            Some(Value::String(if to == PropertyType::Date {
                format_date(&d)
            } else {
                format_date_text(&with_time(d))
            }))
        }
        PropertyType::List | PropertyType::Tags | PropertyType::Aliases => {
            if !list_from {
                items = comma_parts(&text);
            }
            list_names(to, items).map(Value::StringList)
        }
        PropertyType::Unsupported => None,
    }
}

/// `^[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?$` (ASCII digits).
fn is_input_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let int_end = digits_from(b, i);
    let had_int = int_end > i;
    i = int_end;
    if i < b.len() && b[i] == b'.' {
        let frac_end = digits_from(b, i + 1);
        if !had_int && frac_end == i + 1 {
            return false;
        }
        i = frac_end;
    } else if !had_int {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
            i += 1;
        }
        let e_end = digits_from(b, i);
        if e_end == i {
            return false;
        }
        i = e_end;
    }
    i == b.len()
}

/// A number typed by a person: blanks (also NBSP, thin spaces) between digits are dropped; with
/// both '.' and ',' the last one is the decimal mark; a lone ',' is the decimal mark ("3,5"); then
/// `[-+]?digits[.digits][e±n]`. Int when integral and |n| < 2^53, else Double; `None` for
/// anything else (also NaN, Infinity, "1,2,3", "").
pub fn parse_number_input(text: &str) -> Option<Value> {
    let mut s = String::with_capacity(text.len());
    for c in text.trim().chars() {
        match c {
            ' ' | '\u{a0}' | '\u{2009}' | '\u{202f}' | '\u{2007}' | '\t' | '\'' => {} // thousands
            '\u{2212}' => s.push('-'),
            c => s.push(c),
        }
    }
    if s.is_empty() {
        return None;
    }
    let last_dot = s.rfind('.');
    let last_comma = s.rfind(',');
    match (last_dot, last_comma) {
        (Some(d), Some(c)) => {
            // Both: the last one is the decimal mark, the other one groups thousands.
            let (decimal, group) = if d > c { ('.', ',') } else { (',', '.') };
            if s.matches(decimal).count() != 1 {
                return None;
            }
            s = s.replace(group, "").replace(decimal, ".");
        }
        (None, Some(_)) => {
            if s.matches(',').count() != 1 {
                return None;
            }
            s = s.replace(',', ".");
        }
        (Some(_), None) if s.matches('.').count() != 1 => return None,
        _ => {}
    }
    // PCRE's `$` also matches before a final "\n"; Qt's toLongLong / toDouble skip it.
    let t = without_final_newline(&s);
    if !is_input_number(t) {
        return None;
    }
    let floating = t.contains(['.', 'e', 'E']);
    if !floating
        && let Ok(n) = t.parse::<i64>()
        && (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&n)
    {
        return Some(Value::Int(n));
    }
    let d = qt_to_double(t)?;
    if d == d.trunc() && d.abs() <= MAX_SAFE_INTEGER as f64 && floating {
        return Some(Value::Int(d as i64));
    }
    Some(Value::Double(d))
}
