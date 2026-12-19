//! Block and page properties (docs/SYNTAX.md §4; `properties.h`): `key:: value` lines (Logseq /
//! Dataview), YAML frontmatter conversion, page tags and aliases.
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * [`PropertyLine`]'s positions are byte offsets.
//! * [`frontmatter_get`] gives `None` where the C++ gives an invalid `QVariant` (a key found with
//!   a null value gives `Some(&Value::Null)`, which the C++ cannot tell from a missing key).
//! * A string with a lone surrogate (only a YAML escape such as `\uD800` makes one in the C++)
//!   makes Qt's regular expressions fail, so the C++'s [`names_from`] splits no tag string with
//!   one on white space; here the lone half is already gone (see [`crate::frontmatter`]) and the
//!   string is split.

use std::collections::BTreeSet;

use brulion_util::unicode::{is_letter_or_number, is_mark, nfc, to_lower};

use crate::lines::{byte_at, is_ascii_digit, is_ascii_letter, is_space_or_tab, trim_end_blanks};
use crate::types::{Properties, VariantMap};
use crate::value::{Value, qt_number};

/// A `key:: value` line (`^([A-Za-z0-9_-]+)::(?:[ \t]+(.*?))?[ \t]*$`): byte positions in the
/// line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PropertyLine {
    /// As written (callers lower-case it).
    pub key: String,
    pub key_from: usize,
    /// Start of the (trimmed) value; `== value_to` when empty.
    pub value_from: usize,
    pub value_to: usize,
}

/// Match a property line; `line` must start with the key (no indentation).
pub fn match_property_line(line: &str) -> Option<PropertyLine> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len()
        && (is_ascii_letter(b[i]) || is_ascii_digit(b[i]) || b[i] == b'_' || b[i] == b'-')
    {
        i += 1;
    }
    if i == 0 || byte_at(line, i) != b':' || byte_at(line, i + 1) != b':' {
        return None;
    }
    let after_colons = i + 2;
    let tail = trim_end_blanks(&line[after_colons..]);
    let mut out = PropertyLine {
        key: line[..i].to_string(),
        ..Default::default()
    };
    if tail.is_empty() {
        out.value_from = after_colons;
        out.value_to = after_colons;
        return Some(out);
    }
    if !is_space_or_tab(tail.as_bytes()[0]) {
        return None;
    }
    let mut v = after_colons;
    while is_space_or_tab(byte_at(line, v)) {
        v += 1;
    }
    out.value_from = v;
    out.value_to = after_colons + tail.len();
    Some(out)
}

fn is_list_key(key: &str) -> bool {
    matches!(key, "tags" | "tag" | "alias" | "aliases")
}

/// `[\p{L}\p{N}\p{M}_\-/]`, and any astral character (the C++ takes each surrogate half).
fn is_tag_body_char(c: char) -> bool {
    is_letter_or_number(c) || is_mark(c) || matches!(c, '_' | '-' | '/') || (c as u32) > 0xffff
}

/// [`split_top_level_commas`] as slices of `s` (the parser only reads the parts).
fn comma_parts(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if quoted {
            if c == b'"' {
                quoted = false;
            }
            i += 1;
            continue;
        }
        let next = byte_at(s, i + 1);
        if c == b'"' {
            quoted = true;
        } else if (c == b'[' && next == b'[') || (c == b'(' && next == b'(') {
            depth += 1;
            i += 1;
        } else if ((c == b']' && next == b']') || (c == b')' && next == b')')) && depth > 0 {
            depth -= 1;
            i += 1;
        } else if c == b',' && depth == 0 {
            out.push(&s[start..i]);
            start = i + 1;
        }
        i += 1;
    }
    out.push(&s[start..]);
    out
}

/// Split on commas outside `[[…]]`, `((…))` and double quotes (internal, `detail::`).
pub fn split_top_level_commas(s: &str) -> Vec<String> {
    comma_parts(s).into_iter().map(str::to_string).collect()
}

/// `[[Page]]` → "Page", `#tag` → "tag", `#[[multi word]]` → "multi word"; empty otherwise
/// (internal, `detail::`).
pub fn ref_name(part: &str) -> String {
    let t = part.trim();
    // ^#?\[\[([^[\]]+)\]\]$
    let inner = t.strip_prefix('#').unwrap_or(t);
    if inner.starts_with("[[") && inner.ends_with("]]") && inner.len() > 4 {
        let name = &inner[2..inner.len() - 2];
        if !name.contains(['[', ']']) {
            return name.trim().to_string();
        }
        return String::new();
    }
    // ^#([\p{L}\p{N}\p{M}_\-/]+)$ with at least one non-digit
    if t.len() < 2 || !t.starts_with('#') {
        return String::new();
    }
    let body = &t[1..];
    let mut all_digits = true;
    for c in body.chars() {
        if !is_tag_body_char(c) {
            return String::new();
        }
        if !c.is_ascii_digit() {
            all_digits = false;
        }
    }
    if all_digits {
        String::new()
    } else {
        body.to_string()
    }
}

/// Strip `#`, `[[`/`]]` and surrounding quotes / whitespace from a loose list item (internal,
/// `detail::`).
pub fn clean_name(part: &str) -> String {
    let mut t = part.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t = t[1..t.len() - 1].trim();
    }
    if let Some(rest) = t.strip_prefix('#') {
        t = rest;
    }
    if t.starts_with("[[") && t.ends_with("]]") && t.len() >= 4 {
        t = &t[2..t.len() - 2];
    }
    t.trim().to_string()
}

/// Interpret a `key:: value` value. `tags`/`tag`/`alias`/`aliases` always give a
/// [`Value::StringList`] (comma separated, `#`/`[[ ]]`/quotes stripped). For other keys a value
/// whose comma-separated parts are all `[[links]]` or `#tags` becomes a [`Value::StringList`] of
/// names; anything else stays a [`Value::String`] (trimmed).
pub fn parse_property_value(key: &str, raw: &str) -> Value {
    let value = raw.trim();
    if is_list_key(key) {
        let out: Vec<String> = comma_parts(value)
            .into_iter()
            .map(clean_name)
            .filter(|n| !n.is_empty())
            .collect();
        return Value::StringList(out);
    }
    if value.is_empty() {
        return Value::String(String::new());
    }
    let mut names = Vec::new();
    for part in comma_parts(value) {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let name = ref_name(p);
        if name.is_empty() {
            return Value::String(value.to_string());
        }
        names.push(name);
    }
    if names.is_empty() {
        return Value::String(value.to_string());
    }
    Value::StringList(names)
}

/// A frontmatter value as a property value; `None` for unsupported values.
fn frontmatter_value(v: &Value) -> Option<Value> {
    match v {
        Value::String(_) | Value::Int(_) => Some(Value::String(v.to_qstring())),
        Value::Bool(b) => Some(Value::String(if *b { "true" } else { "false" }.into())),
        Value::Double(d) => Some(Value::String(qt_number(*d))),
        Value::StringList(items) => Some(Value::StringList(items.clone())),
        Value::List(items) => {
            let mut out = Vec::new();
            for item in items {
                if let Value::List(inner) = item {
                    // An unquoted `[[Page]]` in YAML parses as a nested list: keep it as a wiki link.
                    if let [Value::String(s)] = inner.as_slice() {
                        out.push(format!("[[{s}]]"));
                    }
                } else if !item.is_null()
                    && !item.is_map()
                    && let Some(Value::String(s)) = frontmatter_value(item)
                {
                    out.push(s);
                }
            }
            Some(Value::StringList(out))
        }
        _ => None,
    }
}

/// Page properties from frontmatter data: keys lower-cased; scalars as strings, lists as
/// [`Value::StringList`] (an unquoted `[[Page]]` — a nested YAML list — becomes `"[[Page]]"`);
/// maps and nulls skipped.
pub fn frontmatter_properties(data: &VariantMap) -> Properties {
    let mut out = Properties::new();
    for (key, value) in data {
        if let Some(pv) = frontmatter_value(value) {
            out.insert(to_lower(key), pv);
        }
    }
    out
}

/// PCRE's `\s` without Unicode properties: ASCII white space.
fn is_pcre_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// `^#\S+(\s+#\S+)+$`: several tags in one string.
fn is_several_tags(s: &str) -> bool {
    if s.is_empty() || s.starts_with(is_pcre_space) || s.ends_with(is_pcre_space) {
        return false;
    }
    let mut count = 0;
    for word in s.split(is_pcre_space).filter(|w| !w.is_empty()) {
        if word.len() < 2 || !word.starts_with('#') {
            return false;
        }
        count += 1;
    }
    count >= 2
}

/// Names from a frontmatter / property value: lists item by item, strings split on commas
/// (and, for tags, on whitespace); decoration (`#`, `[[ ]]`, quotes) stripped.
pub fn names_from(value: &Value, split_whitespace: bool) -> Vec<String> {
    let mut out = Vec::new();
    let add = |out: &mut Vec<String>, s: &str| {
        let n = clean_name(s);
        if !n.is_empty() {
            out.push(n);
        }
    };
    let add_string = |out: &mut Vec<String>, s: &str| {
        for part in comma_parts(s) {
            let t = part.trim();
            if split_whitespace && !t.starts_with("[[") && !t.starts_with("#[[") {
                for w in t.split(is_pcre_space).filter(|w| !w.is_empty()) {
                    add(out, w);
                }
            } else {
                add(out, t);
            }
        }
    };
    let scalar_text = |v: &Value| {
        frontmatter_value(v)
            .map(|v| v.to_qstring())
            .unwrap_or_default()
    };
    match value {
        Value::String(s) => add_string(&mut out, s),
        Value::Int(_) | Value::Double(_) => add(&mut out, &scalar_text(value)),
        Value::List(_) | Value::StringList(_) => {
            let items: Vec<Value> = match value {
                Value::List(items) => items.clone(),
                Value::StringList(items) => {
                    items.iter().map(|s| Value::String(s.clone())).collect()
                }
                _ => Vec::new(),
            };
            for item in &items {
                match item {
                    Value::String(s) => {
                        let s = s.trim();
                        // "#a #b" as one list item: several tags.
                        if split_whitespace && is_several_tags(s) {
                            add_string(&mut out, s);
                        } else {
                            add(&mut out, s);
                        }
                    }
                    Value::Int(_) | Value::Double(_) => add(&mut out, &scalar_text(item)),
                    Value::List(inner) => {
                        if let [Value::String(s)] = inner.as_slice() {
                            add(&mut out, s);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    out
}

/// Value of a frontmatter key looked up case-insensitively (the first of `keys` found; each
/// compared with the lower-cased key).
pub fn frontmatter_get<'a>(data: &'a VariantMap, keys: &[&str]) -> Option<&'a Value> {
    for want in keys {
        for (key, value) in data {
            if to_lower(key) == *want {
                return Some(value);
            }
        }
    }
    None
}

/// Deduplicate case-insensitively (NFC), keeping the first spelling.
pub fn unique_case_insensitive<S: AsRef<str>>(items: &[S]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for s in items {
        let s = s.as_ref();
        if seen.insert(to_lower(&nfc(s))) {
            out.push(s.to_string());
        }
    }
    out
}
