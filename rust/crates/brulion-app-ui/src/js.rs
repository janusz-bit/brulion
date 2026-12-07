//! Pure string, number, regular expression, list, map, and JSON stringify helpers
//! (`src/app/ui/jshelper.{h,cpp}`), without QML engine or system-clock dependencies.
//!
//! # UTF-8 vs UTF-16 (docs/RUST.md R5)
//!
//! * Search offsets ([`index_of`], [`index_of_from`], [`last_index_of`], [`search`]) are UTF-8
//!   byte offsets (`Option<usize>`).
//! * Character-indexed slicing and padding ([`slice`], [`slice_from`], [`substring`],
//!   [`substring_from`], [`char_at`], [`char_code_at`], [`pad_start`], [`pad_end`], [`split`] with
//!   `""`, [`replace_all`] with `""`) count Unicode scalar values so they never split a multi-byte
//!   character.

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

use brulion_qtjson::{JsonFormat, Value as JsonValue, to_json};
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::{is_space, to_lower, to_upper};
use fancy_regex::{Captures, Regex as FancyRegex};
use regex::Regex;

fn is_js_space(c: char) -> bool {
    is_space(c) || c == '\u{FEFF}'
}

fn digit_value(b: u8) -> u32 {
    match b {
        b'0'..=b'9' => u32::from(b - b'0'),
        b'a'..=b'z' => u32::from(b - b'a' + 10),
        b'A'..=b'Z' => u32::from(b - b'A' + 10),
        _ => 99,
    }
}

fn floor_char_boundary(s: &str, mut byte_pos: usize) -> usize {
    byte_pos = byte_pos.min(s.len());
    while byte_pos > 0 && !s.is_char_boundary(byte_pos) {
        byte_pos -= 1;
    }
    byte_pos
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices().nth(char_idx).map_or(s.len(), |(b, _)| b)
}

fn relative_char_index(i: isize, count: usize) -> usize {
    if i < 0 {
        (count as isize + i).max(0) as usize
    } else {
        (i as usize).min(count)
    }
}

fn padding(count: usize, fill: &str) -> String {
    if count == 0 || fill.is_empty() {
        return String::new();
    }
    let fill_chars = fill.chars().count();
    let repeats = count.div_ceil(fill_chars);
    let mut out = String::with_capacity(fill.len() * repeats);
    for _ in 0..repeats {
        out.push_str(fill);
    }
    let cut = char_to_byte(&out, count);
    out.truncate(cut);
    out
}

// ---- String helpers -------------------------------------------------------------------------

/// First UTF-8 byte offset of `search` in `s`, or `None`.
pub fn index_of(s: &str, search: &str) -> Option<usize> {
    s.find(search)
}

/// First UTF-8 byte offset of `search` in `s` starting at byte offset `from` (clamped to
/// `0..=s.len()` and rounded down to a char boundary).
pub fn index_of_from(s: &str, search: &str, from: isize) -> Option<usize> {
    let clamped = if from <= 0 {
        0
    } else {
        floor_char_boundary(s, from as usize)
    };
    if search.is_empty() {
        return Some(clamped);
    }
    s[clamped..].find(search).map(|i| clamped + i)
}

/// Last UTF-8 byte offset of `search` in `s` (`Some(s.len())` when `search` is empty).
pub fn last_index_of(s: &str, search: &str) -> Option<usize> {
    if search.is_empty() {
        Some(s.len())
    } else {
        s.rfind(search)
    }
}

pub fn includes(s: &str, search: &str) -> bool {
    s.contains(search)
}

pub fn starts_with(s: &str, prefix: &str) -> bool {
    s.starts_with(prefix)
}

pub fn starts_with_at(s: &str, prefix: &str, position: isize) -> bool {
    let start = if position <= 0 {
        0
    } else {
        floor_char_boundary(s, position as usize)
    };
    s[start..].starts_with(prefix)
}

pub fn ends_with(s: &str, suffix: &str) -> bool {
    s.ends_with(suffix)
}

/// `s.slice(start)` by character index (negative counts from the end).
pub fn slice_from(s: &str, start: isize) -> &str {
    let count = s.chars().count();
    let from = char_to_byte(s, relative_char_index(start, count));
    &s[from..]
}

/// `s.slice(start, end)` by character index (negative counts from the end).
pub fn slice(s: &str, start: isize, end: isize) -> &str {
    let count = s.chars().count();
    let from = relative_char_index(start, count);
    let to = relative_char_index(end, count);
    if to <= from {
        return "";
    }
    &s[char_to_byte(s, from)..char_to_byte(s, to)]
}

/// `s.substring(start, end)` by character index (clamped, swapped if `start > end`).
pub fn substring(s: &str, start: isize, end: isize) -> &str {
    let count = s.chars().count();
    let mut from = start.clamp(0, count as isize) as usize;
    let mut to = end.clamp(0, count as isize) as usize;
    if from > to {
        std::mem::swap(&mut from, &mut to);
    }
    &s[char_to_byte(s, from)..char_to_byte(s, to)]
}

/// `s.substring(start)` by character index.
pub fn substring_from(s: &str, start: isize) -> &str {
    let count = s.chars().count();
    let from = start.clamp(0, count as isize) as usize;
    &s[char_to_byte(s, from)..]
}

/// `s.charAt(i)` (`""` out of range).
pub fn char_at(s: &str, i: isize) -> String {
    if i < 0 {
        return String::new();
    }
    s.chars()
        .nth(i as usize)
        .map_or_else(String::new, |c| c.to_string())
}

/// Unicode scalar value at character index `i` (`None` out of range).
pub fn char_code_at(s: &str, i: isize) -> Option<u32> {
    if i < 0 {
        return None;
    }
    s.chars().nth(i as usize).map(u32::from)
}

pub fn to_lower_case(s: &str) -> String {
    to_lower(s)
}

pub fn to_upper_case(s: &str) -> String {
    to_upper(s)
}

/// `s.trim()` — Unicode white space (including U+0085) and U+FEFF.
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

pub fn trim_start(s: &str) -> &str {
    s.trim_start_matches(is_js_space)
}

pub fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_space)
}

/// `s.split(separator)` — `""` splits into characters (empty string → empty vec).
pub fn split(s: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        return s.chars().map(|c| c.to_string()).collect();
    }
    s.split(separator).map(str::to_string).collect()
}

/// First literal occurrence replaced (`replacement` taken literally, no `$&`).
pub fn replace(s: &str, search: &str, replacement: &str) -> String {
    match s.find(search) {
        Some(at) => {
            let mut out = String::with_capacity(s.len() - search.len() + replacement.len());
            out.push_str(&s[..at]);
            out.push_str(replacement);
            out.push_str(&s[at + search.len()..]);
            out
        }
        None => s.to_string(),
    }
}

/// All literal occurrences replaced (`""` inserts `replacement` between characters and at ends).
pub fn replace_all(s: &str, search: &str, replacement: &str) -> String {
    if search.is_empty() {
        let mut out = String::with_capacity(s.len() + replacement.len() * (s.chars().count() + 1));
        out.push_str(replacement);
        for c in s.chars() {
            out.push(c);
            out.push_str(replacement);
        }
        return out;
    }
    s.replace(search, replacement)
}

pub fn repeat(s: &str, count: isize) -> String {
    if count <= 0 {
        String::new()
    } else {
        s.repeat(count as usize)
    }
}

pub fn pad_start(s: &str, length: isize, fill: &str) -> String {
    let cur = s.chars().count();
    let target = length.max(0) as usize;
    if target <= cur {
        return s.to_string();
    }
    let mut out = padding(target - cur, fill);
    out.push_str(s);
    out
}

pub fn pad_end(s: &str, length: isize, fill: &str) -> String {
    let cur = s.chars().count();
    let target = length.max(0) as usize;
    if target <= cur {
        return s.to_string();
    }
    let mut out = s.to_string();
    out.push_str(&padding(target - cur, fill));
    out
}

/// `encodeURIComponent(s)`: UTF-8 percent-encoding of all but `A-Z a-z 0-9 - _ . ! ~ * ' ( )`.
pub fn encode_uri_component(s: &str) -> String {
    brulion_qt::to_percent_encoding(s.as_bytes(), b"!*'()", b"")
}

/// `decodeURIComponent(s)`: every `%XX` with two hex digits decoded as UTF-8; malformed escapes
/// stay verbatim.
pub fn decode_uri_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = digit_value(bytes[i + 1]);
            let lo = digit_value(bytes[i + 2]);
            if hi < 16 && lo < 16 {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    match String::from_utf8(out) {
        Ok(valid) => valid,
        Err(err) => brulion_qt::from_utf8(err.as_bytes()),
    }
}

/// `format.arg(a, b)` in a single pass.
pub fn arg2(format: &str, a: &str, b: &str) -> String {
    brulion_qt::arg(format, &[a, b])
}

// ---- Number helpers -------------------------------------------------------------------------

fn decimal_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$")
            .expect("valid decimal regex")
    })
}

fn float_prefix_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[+-]?(?:Infinity|(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)")
            .expect("valid float prefix regex")
    })
}

/// `Number(s)`: trimmed decimal or `0x`/`0o`/`0b` literal, `""` → `0.0`, `"Infinity"`, else `NaN`.
pub fn to_number(s: &str) -> f64 {
    let t = trim(s);
    if t.is_empty() {
        return 0.0;
    }
    if t == "Infinity" || t == "+Infinity" {
        return f64::INFINITY;
    }
    if t == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    let bytes = t.as_bytes();
    if bytes.len() > 2 && bytes[0] == b'0' {
        let base = match bytes[1].to_ascii_lowercase() {
            b'x' => 16,
            b'o' => 8,
            b'b' => 2,
            _ => 0,
        };
        if base != 0 {
            let mut value = 0.0;
            for &b in &bytes[2..] {
                let d = digit_value(b);
                if d >= base {
                    return f64::NAN;
                }
                value = value * f64::from(base) + f64::from(d);
            }
            return value;
        }
    }
    if !decimal_regex().is_match(t) {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `parseInt(s)`: leading integer (hexadecimal after `"0x"`/`"0X"`), `NaN` when none.
pub fn parse_int(s: &str) -> f64 {
    let trimmed = trim_start(s);
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    let sign = if bytes.first() == Some(&b'-') {
        -1.0
    } else {
        1.0
    };
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let mut base = 10u32;
    if i + 1 < bytes.len() && bytes[i] == b'0' && matches!(bytes[i + 1], b'x' | b'X') {
        base = 16;
        i += 2;
    }
    let mut value = 0.0;
    let mut any = false;
    while i < bytes.len() {
        let d = digit_value(bytes[i]);
        if d >= base {
            break;
        }
        value = value * f64::from(base) + f64::from(d);
        any = true;
        i += 1;
    }
    if any { sign * value } else { f64::NAN }
}

/// `parseFloat(s)`: leading decimal number (or `Infinity`), `NaN` when none.
pub fn parse_float(s: &str) -> f64 {
    let t = trim_start(s);
    match float_prefix_regex().find(t) {
        Some(m) => to_number(m.as_str()),
        None => f64::NAN,
    }
}

pub fn is_nan(x: f64) -> bool {
    x.is_nan()
}

pub fn is_finite(x: f64) -> bool {
    x.is_finite()
}

/// ECMAScript `Number::toString(x)` from the shortest round-trip digits.
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x == 0.0 {
        return "0".to_string();
    }
    if x < 0.0 {
        return format!("-{}", number_to_string(-x));
    }
    if x.is_infinite() {
        return "Infinity".to_string();
    }
    let (raw_digits, n) = brulion_qt::shortest_digits(x);
    let digits: String = raw_digits.iter().map(|&d| char::from(b'0' + d)).collect();
    let k = digits.len() as i32;
    if (k..=21).contains(&n) {
        let mut out = digits;
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
        return out;
    }
    if (1..=21).contains(&n) {
        return format!("{}.{}", &digits[..n as usize], &digits[n as usize..]);
    }
    if (-5..=0).contains(&n) {
        let mut out = String::from("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(&digits);
        return out;
    }
    let mut out = digits[..1].to_string();
    if k > 1 {
        out.push('.');
        out.push_str(&digits[1..]);
    }
    out.push_str(if n > 0 { "e+" } else { "e-" });
    out.push_str(&(n - 1).abs().to_string());
    out
}

/// `x.toFixed(digits)` (`0..=100` digits; `"NaN"`, `"Infinity"` like JavaScript).
pub fn to_fixed(x: f64, digits: i32) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.abs() >= 1e21 {
        return number_to_string(x);
    }
    brulion_qt::number_f(
        if x == 0.0 { 0.0 } else { x },
        digits.clamp(0, 100) as usize,
    )
}

pub fn atan2(y: f64, x: f64) -> f64 {
    y.atan2(x)
}

// ---- Regular expressions --------------------------------------------------------------------

fn convert_js_pattern(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::with_capacity(pattern.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            let n = chars[i + 1];
            if n == 'u' && i + 2 < chars.len() && chars[i + 2] == '{' {
                if let Some(rel) = chars[i + 3..].iter().position(|&ch| ch == '}') {
                    let close = i + 3 + rel;
                    out.push_str("\\x{");
                    for &h in &chars[i + 3..close] {
                        out.push(h);
                    }
                    out.push('}');
                    i = close + 1;
                    continue;
                }
            } else if n == 'u' && i + 5 < chars.len() {
                let hex: String = chars[i + 2..i + 6].iter().collect();
                if hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    out.push_str("\\x{");
                    out.push_str(&hex);
                    out.push('}');
                    i += 6;
                    continue;
                }
            }
            out.push(c);
            out.push(n);
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn compile_js_regex(pattern: &str, flags: &str) -> Option<FancyRegex> {
    let converted = convert_js_pattern(pattern);
    let mut prefix = String::new();
    if flags.contains('i') {
        prefix.push('i');
    }
    if flags.contains('m') {
        prefix.push('m');
    }
    if flags.contains('s') {
        prefix.push('s');
    }
    let full = if prefix.is_empty() {
        converted
    } else {
        format!("(?{prefix}:{converted})")
    };
    FancyRegex::new(&full).ok()
}

fn expand_replacement(replacement: &str, caps: &Captures<'_, str>, s: &str) -> String {
    if !replacement.contains('$') {
        return replacement.to_string();
    }
    let groups = caps.len().saturating_sub(1);
    let full_match = caps.get(0);
    let chars: Vec<char> = replacement.chars().collect();
    let mut out = String::with_capacity(replacement.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c != '$' || i + 1 >= chars.len() {
            out.push(c);
            i += 1;
            continue;
        }
        let n = chars[i + 1];
        match n {
            '$' => {
                out.push('$');
                i += 2;
            }
            '&' => {
                if let Some(m) = full_match {
                    out.push_str(m.as_str());
                }
                i += 2;
            }
            '`' => {
                if let Some(m) = full_match {
                    out.push_str(&s[..m.start()]);
                }
                i += 2;
            }
            '\'' => {
                if let Some(m) = full_match {
                    out.push_str(&s[m.end()..]);
                }
                i += 2;
            }
            d if d.is_ascii_digit() => {
                let first = (d as u8 - b'0') as usize;
                let second = chars
                    .get(i + 2)
                    .filter(|ch| ch.is_ascii_digit())
                    .map(|&ch| (ch as u8 - b'0') as usize);
                let two = second.map(|sec| first * 10 + sec);
                if let Some(two) = two
                    && (1..=groups).contains(&two)
                {
                    if let Some(g) = caps.get(two) {
                        out.push_str(g.as_str());
                    }
                    i += 3;
                    continue;
                }
                if (1..=groups).contains(&first) {
                    if let Some(g) = caps.get(first) {
                        out.push_str(g.as_str());
                    }
                    i += 2;
                } else {
                    out.push(c);
                    i += 1;
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// `/pattern/flags.test(s)`. Invalid patterns return `false`.
pub fn test(s: &str, pattern: &str, flags: &str) -> bool {
    compile_js_regex(pattern, flags).is_some_and(|re| re.is_match(s).unwrap_or(false))
}

/// `s.search(/pattern/flags)`: UTF-8 byte offset of first match, or `None`.
pub fn search(s: &str, pattern: &str, flags: &str) -> Option<usize> {
    let re = compile_js_regex(pattern, flags)?;
    re.find(s).ok().flatten().map(|m| m.start())
}

/// `s.match(/pattern/flags)`: without `g` returns `[match, group1, …]` (`""` for unmatched
/// groups), empty when no match; with `g` returns every match.
pub fn match_regex(s: &str, pattern: &str, flags: &str) -> Vec<String> {
    let Some(re) = compile_js_regex(pattern, flags) else {
        return Vec::new();
    };
    if flags.contains('g') {
        let mut out = Vec::new();
        for m in re.find_iter(s).flatten() {
            out.push(m.as_str().to_string());
        }
        return out;
    }
    let Ok(Some(caps)) = re.captures(s) else {
        return Vec::new();
    };
    (0..caps.len())
        .map(|i| {
            caps.get(i)
                .map_or_else(String::new, |m| m.as_str().to_string())
        })
        .collect()
}

/// `s.replace(/pattern/flags, replacement)` with JS `$` substitution patterns (`$$`, `$&`, `` $` ``,
/// `$'`, `$1`…`$99`).
pub fn replace_regex(s: &str, pattern: &str, flags: &str, replacement: &str) -> String {
    let Some(re) = compile_js_regex(pattern, flags) else {
        return s.to_string();
    };
    let mut out = String::new();
    let mut last = 0usize;
    let mut matched = false;
    if flags.contains('g') {
        for caps in re.captures_iter(s).flatten() {
            let Some(m) = caps.get(0) else { continue };
            matched = true;
            out.push_str(&s[last..m.start()]);
            out.push_str(&expand_replacement(replacement, &caps, s));
            last = m.end();
        }
    } else if let Ok(Some(caps)) = re.captures(s)
        && let Some(m) = caps.get(0)
    {
        matched = true;
        out.push_str(&s[last..m.start()]);
        out.push_str(&expand_replacement(replacement, &caps, s));
        last = m.end();
    }
    if !matched {
        return s.to_string();
    }
    out.push_str(&s[last..]);
    out
}

/// `s.split(/pattern/flags)` following ECMAScript `@@split` (including captured groups).
pub fn split_regex(s: &str, pattern: &str, flags: &str) -> Vec<String> {
    let Some(re) = compile_js_regex(pattern, flags) else {
        return vec![s.to_string()];
    };
    if s.is_empty() {
        let matched = re.find(s).ok().flatten().is_some();
        return if matched {
            Vec::new()
        } else {
            vec![String::new()]
        };
    }
    let mut out = Vec::new();
    let mut p = 0usize;
    let mut q = 0usize;
    while q < s.len() {
        let Ok(Some(caps)) = re.captures_from_pos(s, q) else {
            break;
        };
        let Some(m) = caps.get(0) else {
            break;
        };
        if m.start() >= s.len() {
            break;
        }
        if m.end() == p {
            let step = s[m.start()..].chars().next().map_or(1, char::len_utf8);
            q = m.start() + step;
            continue;
        }
        out.push(s[p..m.start()].to_string());
        for i in 1..caps.len() {
            out.push(
                caps.get(i)
                    .map_or_else(String::new, |g| g.as_str().to_string()),
            );
        }
        p = m.end();
        if m.end() == m.start() {
            let step = s[m.start()..].chars().next().map_or(1, char::len_utf8);
            q = m.start() + step;
        } else {
            q = p;
        }
    }
    out.push(s[p..].to_string());
    out
}

// ---- List & object helpers ------------------------------------------------------------------

pub fn appended<T: Clone>(list: &[T], value: T) -> Vec<T> {
    let mut out = list.to_vec();
    out.push(value);
    out
}

pub fn concat<T: Clone>(list: &[T], other: &[T]) -> Vec<T> {
    let mut out = Vec::with_capacity(list.len() + other.len());
    out.extend_from_slice(list);
    out.extend_from_slice(other);
    out
}

pub fn removed_at<T: Clone>(list: &[T], index: isize) -> Vec<T> {
    let mut out = list.to_vec();
    if index >= 0 && (index as usize) < out.len() {
        out.remove(index as usize);
    }
    out
}

pub fn inserted_at<T: Clone>(list: &[T], index: isize, value: T) -> Vec<T> {
    let mut out = list.to_vec();
    let pos = index.clamp(0, out.len() as isize) as usize;
    out.insert(pos, value);
    out
}

pub fn reversed<T: Clone>(list: &[T]) -> Vec<T> {
    let mut out = list.to_vec();
    out.reverse();
    out
}

pub fn without_string(list: &[String], value: &str) -> Vec<String> {
    list.iter()
        .filter(|s| s.as_str() != value)
        .cloned()
        .collect()
}

/// `list.slice().sort()` in JavaScript's UTF-16 code-unit order.
pub fn sorted_strings(list: &[String]) -> Vec<String> {
    let mut out = list.to_vec();
    out.sort_by(|a, b| utf16_cmp(a, b));
    out
}

/// Unique strings preserving first-seen order.
pub fn unique_strings(list: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for s in list {
        if seen.insert(s.as_str()) {
            out.push(s.clone());
        }
    }
    out
}

pub fn non_empty_strings(list: &[String]) -> Vec<String> {
    list.iter().filter(|s| !s.is_empty()).cloned().collect()
}

pub fn join_non_empty(parts: &[String], separator: &str) -> String {
    non_empty_strings(parts).join(separator)
}

pub fn trimmed_strings(list: &[String]) -> Vec<String> {
    list.iter().map(|s| trim(s).to_string()).collect()
}

pub fn filled<T: Clone>(count: isize, value: T) -> Vec<T> {
    if count <= 0 {
        Vec::new()
    } else {
        vec![value; count as usize]
    }
}

pub fn range(count: isize) -> Vec<i32> {
    if count <= 0 {
        Vec::new()
    } else {
        (0..count as i32).collect()
    }
}

pub fn keys<V>(map: &BTreeMap<String, V>) -> Vec<String> {
    map.keys().cloned().collect()
}

pub fn merged<V: Clone>(
    map: &BTreeMap<String, V>,
    changes: &BTreeMap<String, V>,
) -> BTreeMap<String, V> {
    let mut out = map.clone();
    for (k, v) in changes {
        out.insert(k.clone(), v.clone());
    }
    out
}

pub fn with_key<V: Clone>(
    map: &BTreeMap<String, V>,
    key: impl Into<String>,
    value: V,
) -> BTreeMap<String, V> {
    let mut out = map.clone();
    out.insert(key.into(), value);
    out
}

pub fn without_key<V: Clone>(map: &BTreeMap<String, V>, key: &str) -> BTreeMap<String, V> {
    let mut out = map.clone();
    out.remove(key);
    out
}

pub fn has_key<V>(map: &BTreeMap<String, V>, key: &str) -> bool {
    map.contains_key(key)
}

/// `JSON.stringify(value)` matching Qt's compact `QJsonDocument` serialisation (`""` for
/// [`JsonValue::Undefined`]).
pub fn stringify(value: &JsonValue) -> String {
    if matches!(value, JsonValue::Undefined) {
        return String::new();
    }
    to_json(value, JsonFormat::Compact)
}
