//! YAML frontmatter (docs/SYNTAX.md §4 "Page properties"; `frontmatter.h`, `frontmatter_p.h`) — a
//! small, dependency-free YAML subset parser, a matching serializer and pure edits of single
//! frontmatter keys.
//!
//! Supported: block mappings (any nesting), block sequences (`- a`, `- key: v`), flow sequences
//! and mappings (`[a, "b c"]`, `{a: 1}`, also spanning lines), plain / single- / double-quoted
//! scalars, `|` and `>` block scalars (with `-` / `+` chomping), comments, `null`/`~`, booleans
//! and numbers. Dates stay strings. Anchors, aliases, tags and multi-document streams are not
//! supported (read as plain text). Malformed input never fails: unparseable lines are skipped.
//!
//! Value mapping: string → [`Value::String`], integer (|n| < 2^53) → [`Value::Int`], other
//! number → [`Value::Double`], true/false → [`Value::Bool`], null/~/empty → [`Value::Null`],
//! sequence → [`Value::List`], mapping → [`Value::Map`].
//!
//! Numbers are read as Qt's `QString::toLongLong` / `toDouble` read them (a leading `+`, `1.`,
//! `.5`; an overflow or an underflow of a non-zero number to zero is no number: the text stays a
//! string) and written as `QString::number` writes them ([`qt_number`]).
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * Positions ([`FrontmatterBlock`], [`FrontmatterResult`], [`YamlKeyLine`],
//!   [`yaml_comment_start`]) are byte offsets; indentation columns (a tab counts 2) are the
//!   C++'s.
//! * A `\uD83D\uDE00` pair of escapes in a double-quoted scalar gives the astral character, as
//!   in the C++; an escape of a lone surrogate (which the C++ keeps as a lone UTF-16 unit) gives
//!   nothing — what `QString::toUtf8` makes of the C++'s string (so `"\uD800"` and `""` are one
//!   key here, two in the C++).

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use brulion_dates::iso_date;
use brulion_text::{Line, detect_eol, split_lines};
use brulion_util::strings::utf16_len;

use crate::lines::{
    byte_at, char_at, indent_of, is_ascii_digit, is_blank, is_line_break, is_space_or_tab,
    trim_end, trim_end_blanks,
};
use crate::types::VariantMap;
use crate::value::{Value, qt_number};

const MAX_DEPTH: usize = 64;
const MAX_FLOW_LINES: usize = 500;
/// Largest integer kept as a number (JavaScript's Number.MAX_SAFE_INTEGER, as in v1).
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// U+FEFF.
pub const BYTE_ORDER_MARK: char = '\u{feff}';

/// The document starts with a byte order mark (internal, `frontmatter_p.h`).
pub fn starts_with_bom(content: &str) -> bool {
    content.starts_with(BYTE_ORDER_MARK)
}

fn line_end(s: &str, from: usize) -> usize {
    let b = s.as_bytes();
    let mut i = from;
    while i < b.len() && !is_line_break(b[i]) {
        i += 1;
    }
    i
}

fn next_line_start(s: &str, end: usize) -> usize {
    let b = s.as_bytes();
    if end >= b.len() {
        return b.len();
    }
    if b[end] == b'\r' && byte_at(s, end + 1) == b'\n' {
        end + 2
    } else {
        end + 1
    }
}

/// Location of a frontmatter block in a document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FrontmatterBlock {
    /// Line of the closing `---` / `...`.
    pub end_line: usize,
    /// YAML source between the delimiters (with its line breaks).
    pub yaml: String,
    /// Byte offset where the YAML source starts.
    pub yaml_start: usize,
    /// Byte offset of the first character after the block.
    pub body_start: usize,
    /// Line where the body starts.
    pub body_start_line: usize,
}

/// Locate frontmatter: the document (after an optional BOM) must start with a `---` line and
/// contain a closing `---` or `...` line. Trailing spaces on the delimiters are allowed.
pub fn find_frontmatter(content: &str) -> Option<FrontmatterBlock> {
    let start = if starts_with_bom(content) {
        BYTE_ORDER_MARK.len_utf8()
    } else {
        0
    };
    let mut end = line_end(content, start);
    if trim_end(&content[start..end]) != "---" || end >= content.len() {
        return None;
    }
    let mut pos = next_line_start(content, end);
    let yaml_start = pos;
    let mut line = 1;
    loop {
        end = line_end(content, pos);
        let text = trim_end(&content[pos..end]);
        if text == "---" || text == "..." {
            return Some(FrontmatterBlock {
                end_line: line,
                yaml: content[yaml_start..pos].to_string(),
                yaml_start,
                body_start: next_line_start(content, end),
                body_start_line: line + 1,
            });
        }
        if end >= content.len() {
            return None;
        }
        pos = next_line_start(content, end);
        line += 1;
    }
}

/// Parsed frontmatter of a document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrontmatterResult {
    pub data: VariantMap,
    /// Top-level keys in document order.
    pub keys: Vec<String>,
    /// Byte offset of the body; 0 when there is no frontmatter.
    pub body_start: usize,
    pub body_start_line: usize,
}

/// Parse the YAML frontmatter at the start of `content` (empty data without frontmatter).
pub fn parse_frontmatter(content: &str) -> FrontmatterResult {
    let Some(fm) = find_frontmatter(content) else {
        return FrontmatterResult::default();
    };
    let (data, keys) = parse_yaml_with_keys(&fm.yaml);
    FrontmatterResult {
        data,
        keys,
        body_start: fm.body_start,
        body_start_line: fm.body_start_line,
    }
}

/// Parse a YAML subset document into a mapping; non-mapping documents give an empty map.
pub fn parse_yaml(yaml: &str) -> VariantMap {
    YamlParser::new(yaml).parse_root(None)
}

/// [`parse_yaml`] and the top-level keys in document order (`parseYaml(yaml, &keys)`).
pub fn parse_yaml_with_keys(yaml: &str) -> (VariantMap, Vec<String>) {
    let mut keys = Vec::new();
    let map = YamlParser::new(yaml).parse_root(Some(&mut keys));
    (map, keys)
}

// ---------------------------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct YLine<'a> {
    raw: &'a str,
    indent: usize,
    /// After indentation, trailing whitespace removed.
    content: &'a str,
}

fn to_yline(raw: &str) -> YLine<'_> {
    let b = raw.as_bytes();
    let mut indent = 0;
    let mut i = 0;
    while i < b.len() && is_space_or_tab(b[i]) {
        indent += if b[i] == b'\t' { 2 } else { 1 };
        i += 1;
    }
    YLine {
        raw,
        indent,
        content: trim_end(&raw[i..]),
    }
}

fn is_skippable(l: &YLine<'_>) -> bool {
    l.content.is_empty() || l.content.starts_with('#')
}

fn is_seq_item(content: &str) -> bool {
    content == "-" || content.starts_with("- ") || content.starts_with("-\t")
}

fn hex_digit(c: u8) -> Option<u32> {
    (c as char).to_digit(16)
}

/// UTF-16 units appended one by one (the C++'s `QString`), so that escapes of surrogate halves
/// pair up; a lone half is dropped, as `QString::toUtf8` drops it.
struct Utf16Out {
    s: String,
    high: Option<u32>,
}

impl Utf16Out {
    fn new() -> Self {
        Utf16Out {
            s: String::new(),
            high: None,
        }
    }

    fn push(&mut self, c: char) {
        self.high = None; // a high half not followed by a low one is dropped
        self.s.push(c);
    }

    fn push_code(&mut self, code: u32) {
        match code {
            0xd800..=0xdbff => self.high = Some(code),
            0xdc00..=0xdfff => {
                if let Some(high) = self.high.take() {
                    let c = 0x10000 + ((high - 0xd800) << 10) + (code - 0xdc00);
                    self.s.extend(char::from_u32(c));
                }
            }
            _ => self.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)),
        }
    }

    fn finish(self) -> String {
        self.s
    }
}

/// A quoted scalar starting at byte `pos` (which holds the quote): its value and the byte offset
/// after the closing quote; `None` when unterminated.
fn read_quoted(s: &str, pos: usize) -> Option<(String, usize)> {
    let q = byte_at(s, pos);
    let b = s.as_bytes();
    let mut i = pos + 1;
    if q == b'\'' {
        let mut out = String::new();
        let mut run = i;
        while i < b.len() {
            if b[i] == b'\'' {
                out.push_str(&s[run..i]);
                if byte_at(s, i + 1) == b'\'' {
                    out.push('\'');
                    i += 2;
                    run = i;
                    continue;
                }
                return Some((out, i + 1));
            }
            i += 1;
        }
        return None;
    }
    if q != b'"' {
        return None;
    }
    let mut out = Utf16Out::new();
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            return Some((out.finish(), i + 1));
        }
        if c != b'\\' {
            let ch = char_at(s, i);
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let e = char_at(s, i + 1);
        let simple = match e {
            'n' => Some('\n'),
            't' => Some('\t'),
            'r' => Some('\r'),
            '0' => Some('\0'),
            'b' => Some('\u{8}'),
            'f' => Some('\u{c}'),
            'e' => Some('\u{1b}'),
            'a' => Some('\u{7}'),
            'v' => Some('\u{b}'),
            '"' => Some('"'),
            '\\' => Some('\\'),
            '/' => Some('/'),
            ' ' => Some(' '),
            '\t' => Some('\t'),
            'N' => Some('\u{85}'),
            '_' => Some('\u{a0}'),
            'L' => Some('\u{2028}'),
            'P' => Some('\u{2029}'),
            _ => None,
        };
        if let Some(simple) = simple {
            out.push(simple);
            i += 2;
            continue;
        }
        let hex_len = match e {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        if hex_len > 0 && i + 2 + hex_len <= b.len() {
            let mut code: u32 = 0;
            let mut ok = true;
            for k in 0..hex_len {
                match hex_digit(b[i + 2 + k]) {
                    Some(d) => code = code.wrapping_mul(16).wrapping_add(d),
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            // Eight hex digits cannot overflow a u32; the C++ compares the same value.
            if ok && code <= 0x10ffff {
                out.push_code(code);
                i += 2 + hex_len;
                continue;
            }
        }
        // An unknown escape keeps its character (a NUL, as the C++'s null QChar, is dropped).
        if e != '\0' {
            out.push(e);
        }
        i += 1 + e.len_utf8();
    }
    None
}

/// `^[-+]?(?:(?:0|[1-9]\d*)(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?$`
fn is_yaml_number(t: &str) -> bool {
    let b = t.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let mut i = 0;
    if at(i) == b'-' || at(i) == b'+' {
        i += 1;
    }
    if at(i) == b'.' {
        i += 1;
        let d0 = i;
        while is_ascii_digit(at(i)) {
            i += 1;
        }
        if i == d0 {
            return false;
        }
    } else {
        if at(i) == b'0' {
            i += 1;
        } else if is_ascii_digit(at(i)) {
            while is_ascii_digit(at(i)) {
                i += 1;
            }
        } else {
            return false;
        }
        if at(i) == b'.' {
            i += 1;
            while is_ascii_digit(at(i)) {
                i += 1;
            }
        }
    }
    if at(i) == b'e' || at(i) == b'E' {
        i += 1;
        if at(i) == b'-' || at(i) == b'+' {
            i += 1;
        }
        let d0 = i;
        while is_ascii_digit(at(i)) {
            i += 1;
        }
        if i == d0 {
            return false;
        }
    }
    i == b.len()
}

/// `QString::toDouble` of a text [`is_yaml_number`] accepts: `None` on an overflow (infinite) or
/// when a non-zero number underflows to zero (Qt's `qt_asciiToDouble` fails both).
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

/// Resolve a plain scalar: null, booleans, numbers; everything else (dates too) is a string.
fn resolve_plain(s: &str) -> Value {
    let t = s.trim();
    match t {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    if is_yaml_number(t) {
        if !t.contains(['.', 'e', 'E']) {
            if let Ok(n) = t.parse::<i64>()
                && (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&n)
            {
                return Value::Int(n);
            }
        } else if let Some(d) = qt_to_double(t) {
            return Value::Double(d);
        }
    }
    Value::String(t.to_string())
}

/// Remove a ` #comment` from a plain scalar.
fn strip_comment(s: &str) -> String {
    if s.starts_with('#') {
        return String::new();
    }
    let b = s.as_bytes();
    for i in 0..b.len().saturating_sub(1) {
        if is_space_or_tab(b[i]) && b[i + 1] == b'#' {
            return s[..i].trim().to_string();
        }
    }
    s.trim().to_string()
}

struct KeyValue<'a> {
    key: String,
    rest: &'a str,
    /// Byte offset of the colon after the key.
    colon: usize,
}

/// Split `key: rest` (plain or quoted key); `None` when the line is not a mapping entry.
fn split_key(content: &str) -> Option<KeyValue<'_>> {
    let b = content.as_bytes();
    let &c0 = b.first()?;
    if c0 == b'#' {
        return None;
    }
    if c0 == b'"' || c0 == b'\'' {
        let (key, end) = read_quoted(content, 0)?;
        let mut j = end;
        while is_space_or_tab(byte_at(content, j)) {
            j += 1;
        }
        if byte_at(content, j) != b':' {
            return None;
        }
        let after = byte_at(content, j + 1);
        if after != 0 && !is_space_or_tab(after) {
            return None;
        }
        return Some(KeyValue {
            key,
            rest: content[j + 1..].trim(),
            colon: j,
        });
    }
    if matches!(c0, b'[' | b'{' | b'|' | b'>' | b'%' | b'@' | b'`') || is_seq_item(content) {
        return None;
    }
    for k in 0..b.len() {
        let c = b[k];
        if c == b':' {
            let after = byte_at(content, k + 1);
            if after == 0 || is_space_or_tab(after) {
                let key = content[..k].trim();
                if key.is_empty() {
                    return None;
                }
                return Some(KeyValue {
                    key: key.to_string(),
                    rest: content[k + 1..].trim(),
                    colon: k,
                });
            }
        } else if is_space_or_tab(c) && byte_at(content, k + 1) == b'#' {
            return None;
        }
    }
    None
}

/// True when `[`/`{` brackets outside quotes are balanced.
fn flow_balanced(s: &str) -> bool {
    let b = s.as_bytes();
    let mut depth: i64 = 0;
    let mut quote = 0u8;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if quote == b'"' && c == b'\\' {
                i += 1;
            } else if c == quote {
                quote = 0;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' | b'\'' => quote = c,
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            b'#' if (i == 0 || b[i - 1] == b' ') && depth <= 0 => break,
            _ => {}
        }
        i += 1;
    }
    depth <= 0
}

/// Recursive-descent parser for flow collections (`None` = not a valid flow collection).
struct FlowParser<'a> {
    s: &'a str,
    i: usize,
    depth: usize,
}

impl<'a> FlowParser<'a> {
    fn new(s: &'a str) -> Self {
        FlowParser { s, i: 0, depth: 0 }
    }

    fn parse(mut self) -> Option<Value> {
        let v = self.value()?;
        self.ws();
        if self.i < self.s.len() && self.at() != b'#' {
            return None;
        }
        Some(v)
    }

    fn at(&self) -> u8 {
        byte_at(self.s, self.i)
    }

    fn ws(&mut self) {
        while self.i < self.s.len() {
            let c = char_at(self.s, self.i);
            if !c.is_whitespace() {
                break;
            }
            self.i += c.len_utf8();
        }
    }

    fn value(&mut self) -> Option<Value> {
        self.ws();
        let c = self.at();
        if c == b'[' || c == b'{' {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return None;
            }
            let v = if c == b'[' { self.seq() } else { self.map() };
            self.depth -= 1;
            return v;
        }
        if c == b'"' || c == b'\'' {
            let (value, end) = read_quoted(self.s, self.i)?;
            self.i = end;
            return Some(Value::String(value));
        }
        Some(resolve_plain(self.plain(false)))
    }

    fn plain(&mut self, is_key: bool) -> &'a str {
        let s = self.s;
        let start = self.i;
        while self.i < s.len() {
            let c = char_at(s, self.i);
            if matches!(c, ',' | ']' | '}' | '[' | '{') {
                break;
            }
            if c == ':' {
                let next = if self.i + 1 < s.len() {
                    char_at(s, self.i + 1)
                } else {
                    ' '
                };
                if is_key || next.is_whitespace() || matches!(next, ',' | ']' | '}') {
                    break;
                }
            }
            self.i += c.len_utf8();
        }
        s[start..self.i].trim()
    }

    fn seq(&mut self) -> Option<Value> {
        self.i += 1; // [
        let mut out = Vec::new();
        loop {
            self.ws();
            if self.at() == b']' {
                self.i += 1;
                return Some(Value::List(out));
            }
            if self.i >= self.s.len() {
                return None;
            }
            let start = self.i;
            let v = self.value()?;
            self.ws();
            if self.at() == b':' {
                // single-pair mapping inside a sequence: [a: 1]
                self.i += 1;
                let pv = self.value()?;
                let mut obj = BTreeMap::new();
                obj.insert(v.to_qstring(), pv);
                out.push(Value::Map(obj));
            } else if self.i > start || !v.is_null() {
                out.push(v);
            }
            self.ws();
            if self.at() == b',' {
                self.i += 1;
            } else if self.at() != b']' {
                return None;
            }
        }
    }

    fn map(&mut self) -> Option<Value> {
        self.i += 1; // {
        let mut out = BTreeMap::new();
        loop {
            self.ws();
            if self.at() == b'}' {
                self.i += 1;
                return Some(Value::Map(out));
            }
            if self.i >= self.s.len() {
                return None;
            }
            let c = self.at();
            let key = if c == b'"' || c == b'\'' {
                let (key, end) = read_quoted(self.s, self.i)?;
                self.i = end;
                key
            } else {
                self.plain(true).to_string()
            };
            self.ws();
            let mut v = Value::Null;
            if self.at() == b':' {
                self.i += 1;
                v = self.value()?;
            }
            out.insert(key, v);
            self.ws();
            if self.at() == b',' {
                self.i += 1;
            } else if self.at() != b'}' {
                return None;
            }
        }
    }
}

/// YAML line folding for `>` scalars: single breaks become spaces, blank lines newlines.
fn fold_lines(raw: &[String]) -> String {
    let mut body = raw.first().cloned().unwrap_or_default();
    for k in 1..raw.len() {
        let cur = &raw[k];
        let prev = &raw[k - 1];
        if cur.is_empty() {
            body.push('\n');
        } else if prev.is_empty() {
            body.push_str(cur);
        } else if is_space_or_tab(byte_at(cur, 0)) || is_space_or_tab(byte_at(prev, 0)) {
            body.push('\n');
            body.push_str(cur);
        } else {
            body.push(' ');
            body.push_str(cur);
        }
    }
    body
}

fn slice_indent(raw: &str, n: usize) -> &str {
    let b = raw.as_bytes();
    let mut col = 0;
    let mut i = 0;
    while i < b.len() && col < n && is_space_or_tab(b[i]) {
        col += if b[i] == b'\t' { 2 } else { 1 };
        i += 1;
    }
    &raw[i..]
}

/// The block scalar header `^([|>])([+-]?)(\d?)([+-]?)[ \t]*(?:#.*)?$`: the chomping indicator.
fn block_scalar_header(rest: &str) -> Option<&str> {
    let b = rest.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    if !matches!(at(0), b'|' | b'>') {
        return None;
    }
    let mut i = 1;
    let chomp1 = if matches!(at(i), b'+' | b'-') {
        i += 1;
        &rest[i - 1..i]
    } else {
        ""
    };
    if at(i).is_ascii_digit() {
        i += 1;
    }
    let chomp2 = if matches!(at(i), b'+' | b'-') {
        i += 1;
        &rest[i - 1..i]
    } else {
        ""
    };
    while is_space_or_tab(at(i)) {
        i += 1;
    }
    if i < b.len() && b[i] != b'#' {
        return None;
    }
    Some(if chomp1.is_empty() { chomp2 } else { chomp1 })
}

struct YamlParser<'a> {
    lines: Vec<YLine<'a>>,
    i: usize,
}

impl<'a> YamlParser<'a> {
    fn new(src: &'a str) -> Self {
        let mut lines = Vec::new();
        let mut pos = 0;
        loop {
            let end = line_end(src, pos);
            lines.push(to_yline(&src[pos..end]));
            if end >= src.len() {
                break;
            }
            pos = next_line_start(src, end);
        }
        // The break ending the last line does not start another (blank) line (matters for `|+`).
        if lines.len() > 1 && lines.last().is_some_and(|l| l.raw.is_empty()) {
            lines.pop();
        }
        YamlParser { lines, i: 0 }
    }

    fn parse_root(mut self, mut keys: Option<&mut Vec<String>>) -> VariantMap {
        let mut root = BTreeMap::new();
        while let Some(line) = self.peek() {
            if split_key(line.content).is_some() {
                self.parse_map_into(&mut root, line.indent, 0, keys.as_deref_mut());
            } else {
                self.i += 1; // a top-level sequence/scalar is not frontmatter: skip
            }
        }
        root
    }

    fn peek(&mut self) -> Option<YLine<'a>> {
        while self.i < self.lines.len() && is_skippable(&self.lines[self.i]) {
            self.i += 1;
        }
        self.line_at(self.i)
    }

    fn line_at(&self, i: usize) -> Option<YLine<'a>> {
        self.lines.get(i).copied()
    }

    fn parse_map_into(
        &mut self,
        obj: &mut VariantMap,
        indent: usize,
        depth: usize,
        mut keys: Option<&mut Vec<String>>,
    ) {
        while let Some(line) = self.peek() {
            if line.indent < indent {
                return;
            }
            self.i += 1;
            // A deeper line here (malformed) or a line that is no `key: value` entry is skipped.
            let Some(kv) = (if line.indent == indent {
                split_key(line.content)
            } else {
                None
            }) else {
                continue;
            };
            let value = self.parse_value(kv.rest, indent, depth + 1, true);
            if let Some(keys) = keys.as_deref_mut()
                && !obj.contains_key(&kv.key)
            {
                keys.push(kv.key.clone());
            }
            obj.insert(kv.key, value);
        }
    }

    fn parse_value(
        &mut self,
        rest: &str,
        indent: usize,
        depth: usize,
        allow_same_indent_seq: bool,
    ) -> Value {
        if depth > MAX_DEPTH {
            self.skip_deeper(indent);
            return Value::Null;
        }
        if rest.is_empty() || rest.starts_with('#') {
            return self.parse_nested(indent, depth, allow_same_indent_seq);
        }
        let c = rest.as_bytes()[0];
        if (c == b'|' || c == b'>')
            && let Some(chomp) = block_scalar_header(rest)
        {
            return self.parse_block_scalar(c == b'>', chomp, indent);
        }
        if c == b'[' || c == b'{' {
            return self.parse_flow_value(rest, indent);
        }
        if c == b'"' || c == b'\'' {
            return self.parse_quoted_value(rest, indent);
        }
        self.parse_plain_value(rest, indent)
    }

    fn skip_deeper(&mut self, indent: usize) {
        while let Some(l) = self.peek() {
            if l.indent <= indent {
                break;
            }
            self.i += 1;
        }
    }

    fn parse_nested(&mut self, indent: usize, depth: usize, allow_same_indent_seq: bool) -> Value {
        let Some(next) = self.peek() else {
            return Value::Null;
        };
        if next.indent > indent {
            return self.parse_block(next.indent, depth);
        }
        if allow_same_indent_seq && next.indent == indent && is_seq_item(next.content) {
            return self.parse_seq(indent, depth);
        }
        Value::Null
    }

    fn parse_block(&mut self, indent: usize, depth: usize) -> Value {
        let Some(line) = self.peek() else {
            return Value::Null;
        };
        if is_seq_item(line.content) {
            return self.parse_seq(indent, depth);
        }
        if split_key(line.content).is_some() {
            let mut obj = BTreeMap::new();
            self.parse_map_into(&mut obj, indent, depth, None);
            return Value::Map(obj);
        }
        self.i += 1;
        // `indent` > 0 here: the block is deeper than its key.
        self.parse_plain_value(line.content, indent.saturating_sub(1))
    }

    fn parse_seq(&mut self, indent: usize, depth: usize) -> Value {
        let mut arr = Vec::new();
        while let Some(line) = self.peek() {
            if line.indent != indent || !is_seq_item(line.content) {
                break;
            }
            self.i += 1;
            let after_dash = &line.content[1..];
            let rest = after_dash.trim(); // the line has no trailing whitespace
            // A quoted scalar here is a value, never a key.
            let lead = byte_at(rest, 0);
            let kv = if lead == b'"' || lead == b'\'' {
                None
            } else {
                split_key(rest)
            };
            if let Some(kv) = kv {
                // "- key: value" starts a mapping whose keys are aligned with "key".
                let skipped = &after_dash[..after_dash.len() - rest.len()];
                let item_indent = indent + 1 + utf16_len(skipped);
                let mut obj = BTreeMap::new();
                let v = self.parse_value(kv.rest, item_indent, depth + 1, true);
                obj.insert(kv.key, v);
                self.parse_map_into(&mut obj, item_indent, depth + 1, None);
                arr.push(Value::Map(obj));
            } else if is_seq_item(rest) {
                // "- - a": nested sequence on the same line (rare) — a one-element list.
                arr.push(Value::List(vec![resolve_plain(&strip_comment(&rest[1..]))]));
            } else {
                arr.push(self.parse_value(rest, indent, depth + 1, false));
            }
        }
        Value::List(arr)
    }

    fn parse_block_scalar(&mut self, folded: bool, chomp: &str, indent: usize) -> Value {
        let mut raw: Vec<String> = Vec::new();
        let mut content_indent: Option<usize> = None;
        while self.i < self.lines.len() {
            let l = self.lines[self.i];
            if l.content.is_empty() {
                raw.push(String::new());
                self.i += 1;
                continue;
            }
            if content_indent.is_none() && l.indent > indent {
                content_indent = Some(l.indent); // the first line with content sets the indentation
            }
            match content_indent {
                Some(ci) if l.indent >= ci => raw.push(slice_indent(l.raw, ci).to_string()),
                _ => break,
            }
            self.i += 1;
        }
        let mut trailing = 0;
        while raw.last().is_some_and(String::is_empty) {
            raw.pop();
            trailing += 1;
        }
        if raw.is_empty() {
            return Value::String(String::new());
        }
        let mut body = if folded {
            fold_lines(&raw)
        } else {
            raw.join("\n")
        };
        match chomp {
            "-" => {}
            "+" => body.extend(std::iter::repeat_n('\n', trailing + 1)),
            _ => body.push('\n'),
        }
        Value::String(body)
    }

    fn parse_flow_value(&mut self, rest: &str, indent: usize) -> Value {
        let mut text = rest.to_string();
        let mut guard = 0;
        while !flow_balanced(&text) && guard < MAX_FLOW_LINES {
            guard += 1;
            let Some(next) = self.line_at(self.i) else {
                break;
            };
            // Deeper lines continue the collection; a closing bracket may sit at the key's indent.
            let closing = next.content.starts_with(']') || next.content.starts_with('}');
            if next.indent <= indent && !next.content.is_empty() && !closing {
                break;
            }
            text.push(' ');
            text.push_str(next.content);
            self.i += 1;
        }
        FlowParser::new(&text)
            .parse()
            .unwrap_or_else(|| Value::String(strip_comment(&text)))
    }

    fn parse_quoted_value(&mut self, rest: &str, indent: usize) -> Value {
        let mut text = rest.to_string();
        let mut q = read_quoted(&text, 0);
        let mut guard = 0;
        while q.is_none() && guard < MAX_FLOW_LINES {
            guard += 1;
            let next = self.line_at(self.i);
            let Some(next) = next.filter(|n| n.indent > indent || n.content.is_empty()) else {
                break;
            };
            if next.content.is_empty() {
                text.push('\n');
            } else {
                if !text.ends_with('\n') {
                    text.push(' ');
                }
                text.push_str(next.content);
            }
            self.i += 1;
            q = read_quoted(&text, 0);
        }
        Value::String(match q {
            Some((value, _)) => value,
            None => strip_comment(&text),
        })
    }

    fn parse_plain_value(&mut self, rest: &str, indent: usize) -> Value {
        let mut text = strip_comment(rest);
        // Plain multi-line scalars: deeper lines continue the value.
        while let Some(next) = self.line_at(self.i) {
            if next.content.is_empty() || next.indent <= indent || next.content.starts_with('#') {
                break;
            }
            text.push(' ');
            text.push_str(&strip_comment(next.content));
            self.i += 1;
        }
        resolve_plain(&text)
    }
}

// ---------------------------------------------------------------------------------------------
// Serializer (its pieces are shared, internal: `frontmatter_p.h`)
// ---------------------------------------------------------------------------------------------

/// A double-quoted (JSON) string, the form v1 wrote with `JSON.stringify` (internal).
pub fn yaml_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Plain scalars that other YAML readers (YAML 1.1 such as Obsidian's, or full YAML 1.2) would
/// turn into booleans or numbers.
static FOREIGN: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    brulion_text::unicode_regex(
        r"^(?:y|Y|yes|Yes|YES|n|N|no|No|NO|on|On|ON|off|Off|OFF|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN)|[-+]?0[0-7_]+|[-+]?0[xX][0-9a-fA-F_]+|[-+]?0[oO][0-7_]+|[-+]?0[bB][01_]+|[-+]?[0-9][0-9_]*(?:\.[0-9_]*)?(?:[eE][-+]?[0-9]+)?|[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+(?:\.[0-9_]*)?)$",
    )
});

fn needs_quotes(s: &str) -> bool {
    if s.is_empty() || s != s.trim() {
        return true;
    }
    if b"-?:,[]{}#&*!|>'\"%@`".contains(&s.as_bytes()[0]) {
        return true;
    }
    if s.contains(": ") || s.ends_with(':') || s.contains(" #") || s.contains('\t') {
        return true;
    }
    if s.chars()
        .any(|c| (c as u32) < 0x20 || matches!(c, '\u{7f}' | '\u{2028}' | '\u{2029}' | '\u{feff}'))
    {
        return true;
    }
    // No line break is left: PCRE's `$` (also before a final "\n") is the regex crate's here.
    if FOREIGN.is_match(s).unwrap_or(false) {
        return true;
    }
    !matches!(resolve_plain(s), Value::String(r) if r == s)
}

/// A string as a YAML scalar: plain, or double-quoted when another YAML reader (also YAML 1.1)
/// could read it differently (internal).
pub fn yaml_string(s: &str) -> String {
    if needs_quotes(s) {
        yaml_quoted(s)
    } else {
        s.to_string()
    }
}

/// A string as an item of a flow collection (`[a, "b, c"]`): also quoted when it holds `,[]{}`
/// (internal).
pub fn yaml_flow_string(s: &str) -> String {
    if s.contains([',', '[', ']', '{', '}']) || needs_quotes(s) {
        yaml_quoted(s)
    } else {
        s.to_string()
    }
}

/// The lines of a `|` / `|-` / `|+` block scalar (header first, then the lines with `indent`)
/// for a multi-line string, or `None` when quoting is safer (internal).
pub fn yaml_block_scalar(s: &str, indent: &str) -> Option<Vec<String>> {
    if is_space_or_tab(byte_at(s, 0)) {
        return None;
    }
    if s.chars()
        .any(|c| ((c as u32) < 0x20 && c != '\n' && c != '\t') || c == '\u{7f}')
    {
        return None; // also a '\r'
    }
    let body = s.trim_end_matches('\n');
    let trailing = s.len() - body.len();
    if body.is_empty() {
        return None;
    }
    let header = match trailing {
        0 => "|-",
        1 => "|",
        _ => "|+",
    };
    let mut out = vec![header.to_string()];
    for l in body.split('\n') {
        out.push(if l.is_empty() {
            String::new()
        } else {
            format!("{indent}{l}")
        });
    }
    for _ in 1..trailing {
        out.push(String::new());
    }
    Some(out)
}

fn format_double(d: f64) -> String {
    if !d.is_finite() {
        return yaml_quoted(if d.is_nan() {
            "NaN"
        } else if d > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        });
    }
    qt_number(d)
}

/// Scalar in flow / inline position; `None` for collections.
fn format_scalar(v: &Value) -> Option<String> {
    Some(match v {
        Value::Null => "null".into(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Int(n) => n.to_string(),
        Value::Double(d) => format_double(*d),
        Value::String(s) => yaml_string(s),
        Value::Date(d) => iso_date(*d),
        Value::DateTime(dt) => {
            let date = iso_date(dt.date());
            if dt.hour() == 0 && dt.minute() == 0 {
                date
            } else {
                format!("{date} {:02}:{:02}", dt.hour(), dt.minute())
            }
        }
        Value::StringList(_) | Value::List(_) | Value::Map(_) => return None,
    })
}

/// A scalar (string, number, bool, null, date, date-time) in inline position; `None` for a
/// collection (internal).
pub fn yaml_scalar(v: &Value) -> Option<String> {
    format_scalar(v)
}

/// The items of a list (`QVariant::toList()` of a `QVariantList` or `QStringList`).
fn list_items(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::List(items) => Some(items.clone()),
        Value::StringList(items) => Some(items.iter().map(|s| Value::String(s.clone())).collect()),
        _ => None,
    }
}

fn format_flow(v: &Value) -> String {
    if let Some(items) = list_items(v) {
        let parts: Vec<String> = items.iter().map(format_flow).collect();
        return format!("[{}]", parts.join(", "));
    }
    if let Value::Map(map) = v {
        let parts: Vec<String> = map
            .iter()
            .map(|(k, v)| format!("{}: {}", yaml_flow_string(k), format_flow(v)))
            .collect();
        return format!("{{{}}}", parts.join(", "));
    }
    // Inside a flow collection a comma or bracket anywhere in a plain string would end it.
    if let Value::String(s) = v {
        return yaml_flow_string(s);
    }
    format_scalar(v).unwrap_or_else(|| "null".into())
}

fn spaces(n: usize) -> String {
    " ".repeat(n)
}

fn emit_entry(key: &str, value: &Value, indent: usize, out: &mut Vec<String>) {
    let head = format!("{}{}:", spaces(indent), yaml_string(key));
    if let Some(list) = list_items(value) {
        out.push(if list.is_empty() {
            format!("{head} []")
        } else {
            head
        });
        emit_seq(&list, indent + 2, out);
    } else if let Value::Map(map) = value {
        out.push(if map.is_empty() {
            format!("{head} {{}}")
        } else {
            head
        });
        for (k, v) in map {
            emit_entry(k, v, indent + 2, out);
        }
    } else if value.is_null() {
        out.push(head);
    } else if let Value::String(s) = value
        && s.contains('\n')
    {
        match yaml_block_scalar(s, &spaces(indent + 2)) {
            Some(mut block) => {
                block[0] = format!("{head} {}", block[0]);
                out.extend(block);
            }
            None => out.push(format!("{head} {}", yaml_quoted(s))),
        }
    } else if let Some(s) = format_scalar(value) {
        out.push(format!("{head} {s}"));
    }
}

fn emit_seq(arr: &[Value], indent: usize, out: &mut Vec<String>) {
    let dash = format!("{}- ", spaces(indent));
    for item in arr {
        if item.is_list() {
            out.push(format!("{dash}{}", format_flow(item)));
        } else if let Value::Map(map) = item {
            let mut inner = Vec::new();
            for (k, v) in map {
                emit_entry(k, v, indent + 2, &mut inner);
            }
            // The first entry goes on the dash line (in place of its indentation).
            match inner.split_first() {
                None => out.push(format!("{dash}{{}}")),
                Some((first, rest)) => {
                    out.push(format!("{dash}{}", &first[indent + 2..]));
                    out.extend_from_slice(rest);
                }
            }
        } else if let Value::String(s) = item
            && s.contains('\n')
        {
            out.push(format!("{dash}{}", yaml_quoted(s)));
        } else {
            out.push(format!(
                "{dash}{}",
                format_scalar(item).unwrap_or_else(|| "null".into())
            ));
        }
    }
}

fn ordered_keys<'m>(data: &'m VariantMap, key_order: &[String]) -> Vec<&'m str> {
    let mut keys: Vec<&str> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for k in key_order {
        if let Some((key, _)) = data.get_key_value(k)
            && seen.insert(key)
        {
            keys.push(key);
        }
    }
    keys.extend(
        data.keys()
            .map(String::as_str)
            .filter(|k| !seen.contains(k)),
    );
    keys
}

/// Serialize a mapping as YAML (block style, 2-space indent, Obsidian-like block lists).
/// Top-level keys listed in `key_order` come first in that order, the rest by key. Strings are
/// quoted whenever another YAML reader (also YAML 1.1) could read them differently.
pub fn stringify_yaml(data: &VariantMap, key_order: &[String]) -> String {
    let mut out = Vec::new();
    for key in ordered_keys(data, key_order) {
        emit_entry(key, &data[key], 0, &mut out);
    }
    if out.is_empty() {
        String::new()
    } else {
        out.join("\n") + "\n"
    }
}

/// A complete frontmatter block `---\n<yaml>---\n`, or an empty string when there is nothing
/// to write. Readable back with [`parse_frontmatter`].
pub fn stringify_frontmatter(data: &VariantMap, key_order: &[String]) -> String {
    let yaml = stringify_yaml(data, key_order);
    if yaml.is_empty() {
        String::new()
    } else {
        format!("---\n{yaml}---\n")
    }
}

// ---------------------------------------------------------------------------------------------
// Single-key edits
// ---------------------------------------------------------------------------------------------

/// Set one top-level frontmatter key (content in → content out): the key's lines are replaced
/// in place (other keys, comments and formatting untouched), a new key is appended before the
/// closing delimiter, and a document without frontmatter gets one. [`Value::Null`] writes
/// `key:` (null). Line endings follow the document.
pub fn set_frontmatter_value(content: &str, key: &str, value: &Value) -> String {
    if key.is_empty() {
        return content.to_string();
    }
    let mut entry = Vec::new();
    emit_entry(key, value, 0, &mut entry);
    let eol = detect_eol(content).as_str();
    let Some(fm) = find_frontmatter(content) else {
        let bom = if starts_with_bom(content) {
            BYTE_ORDER_MARK.len_utf8()
        } else {
            0
        };
        return format!(
            "{}---{eol}{}{eol}---{eol}{}",
            &content[..bom],
            entry.join(eol),
            &content[bom..]
        );
    };
    // The key's last entry is replaced; a new key goes before the closing delimiter.
    let lines = split_lines(content);
    let found = frontmatter_entries_of(&lines, fm.end_line, key);
    let replacement = if entry.is_empty() {
        String::new()
    } else {
        entry.join(eol) + eol
    };
    match found.last() {
        None => rebuild_lines(&lines, &[], Some(fm.end_line), &replacement),
        Some(last) => rebuild_lines(
            &lines,
            std::slice::from_ref(last),
            Some(last.first),
            &replacement,
        ),
    }
}

/// Remove one top-level frontmatter key (and its nested lines); the frontmatter block itself is
/// kept even when it becomes empty. Unchanged content when the key is absent.
pub fn remove_frontmatter_value(content: &str, key: &str) -> String {
    let Some(fm) = find_frontmatter(content).filter(|_| !key.is_empty()) else {
        return content.to_string();
    };
    let lines = split_lines(content);
    let found = frontmatter_entries_of(&lines, fm.end_line, key);
    match found.last() {
        None => content.to_string(),
        Some(last) => rebuild_lines(&lines, std::slice::from_ref(last), None, ""),
    }
}

// ---------------------------------------------------------------------------------------------
// Internal helpers (frontmatter_p.h)
// ---------------------------------------------------------------------------------------------

/// Document lines `[first, last)` of one top-level entry of the frontmatter (internal).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FrontmatterEntry {
    /// As [`parse_yaml`] reads it (quotes removed).
    pub key: String,
    pub first: usize,
    pub last: usize,
}

/// The top-level entries between the opening delimiter (line 0) and the closing one
/// (`end_line`), the way [`parse_yaml`] reads them: a key line starts at column 0 and is read
/// with the YAML parser itself (quoted keys, `key :`); the entry continues with indented lines,
/// `- ` items at column 0 (a block sequence value) and a flow collection's closing bracket at
/// column 0, blank lines only when more of the entry follows (internal).
pub fn frontmatter_entries(lines: &[Line<'_>], end_line: usize) -> Vec<FrontmatterEntry> {
    let mut out = Vec::new();
    let end_line = end_line.min(lines.len());
    let mut i = 1;
    while i < end_line {
        let t = lines[i].text;
        if is_blank(t)
            || is_space_or_tab(t.as_bytes()[0])
            || t.starts_with('#')
            || is_seq_item(trim_end_blanks(t))
        {
            i += 1;
            continue;
        }
        let (_, keys) = parse_yaml_with_keys(t);
        let Some(key) = keys.into_iter().next() else {
            i += 1;
            continue;
        };
        let mut last = i + 1;
        for (j, line) in lines.iter().enumerate().take(end_line).skip(i + 1) {
            let n = trim_end(line.text); // as the parser reads it: any whitespace
            if n.is_empty() {
                continue;
            }
            if is_space_or_tab(n.as_bytes()[0]) || is_seq_item(n) || n.starts_with([']', '}']) {
                last = j + 1;
            } else {
                break;
            }
        }
        out.push(FrontmatterEntry {
            key,
            first: i,
            last,
        });
        i = last;
    }
    out
}

/// [`frontmatter_entries`] of one key (exact spelling; internal).
pub fn frontmatter_entries_of(
    lines: &[Line<'_>],
    end_line: usize,
    key: &str,
) -> Vec<FrontmatterEntry> {
    let mut out = frontmatter_entries(lines, end_line);
    out.retain(|e| e.key == key);
    out
}

/// `lines` joined, with the lines of `entries` (in document order) dropped and `replacement`
/// (with its terminators) put at line `at` (an entry start, or the closing delimiter for an
/// insertion; `None`: nowhere; internal).
pub fn rebuild_lines(
    lines: &[Line<'_>],
    entries: &[FrontmatterEntry],
    at: Option<usize>,
    replacement: &str,
) -> String {
    let mut out = String::new();
    let mut next = 0;
    for (i, line) in lines.iter().enumerate() {
        if at == Some(i) {
            out.push_str(replacement);
        }
        while next < entries.len() && i >= entries[next].last {
            next += 1;
        }
        if next < entries.len() && i >= entries[next].first {
            continue;
        }
        out.push_str(line.text);
        out.push_str(line.eol.as_str());
    }
    out
}

/// The frontmatter is a YAML mapping a key can be added to: it has top-level keys, or nothing
/// but blank lines and comments. A root sequence, scalar or flow collection is not one — nor
/// plain text between a note's first `---` and a later one (horizontal rules; internal).
pub fn is_yaml_mapping(yaml: &str) -> bool {
    !parse_yaml(yaml).is_empty()
        || split_lines(yaml).iter().all(|l| {
            let t = l.text.trim();
            t.is_empty() || t.starts_with('#')
        })
}

/// Byte offset of the end of `s` before a ` #comment` (a '#' at `from` or after a blank,
/// outside quotes; internal).
pub fn yaml_comment_start(s: &str, from: usize) -> usize {
    let b = s.as_bytes();
    let mut quote = 0u8;
    for i in from..b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
            continue;
        }
        if (c == b'"' || c == b'\'')
            && (i == from || is_space_or_tab(b[i - 1]) || b[i - 1] == b'[' || b[i - 1] == b',')
        {
            quote = c;
        } else if c == b'#' && (i == from || is_space_or_tab(b[i - 1])) {
            return i;
        }
    }
    b.len()
}

/// A top-level key line split at its key (internal).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct YamlKeyLine {
    /// The key as the parser reads it.
    pub key: String,
    /// Byte offset of the colon: `line[..colon]` is the key part as written (quotes, `key :`).
    pub colon: usize,
    /// Byte offset of the value (after the blanks following the colon; the line's length when
    /// nothing follows).
    pub rest: usize,
}

/// A top-level key line split at its key (internal).
pub fn split_yaml_key_line(line: &str) -> Option<YamlKeyLine> {
    let kv = split_key(trim_end(line))?;
    // The value starts after the blanks following the colon.
    let after_colon = kv.colon + 1;
    Some(YamlKeyLine {
        key: kv.key,
        colon: kv.colon,
        rest: after_colon + indent_of(&line[after_colon..]).chars,
    })
}
