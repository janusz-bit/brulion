//! The project search (`codefiles/search.h`): the argument lists of ripgrep and git grep, their
//! output parsed, Brulion's own search of one file's text, the matched ranges of a line. The
//! host runs the programs (no I/O here, R7). Lines are 1-based; ranges are byte ranges of the
//! match's text (R5). A line longer than [`MAX_LINE_LENGTH`] UTF-16 units is cut around its first
//! match ("…" at a cut end).

use brulion_qtjson::Value;
use fancy_regex::Regex;

use crate::fileindex::clean_relative_path;
use crate::qchar::{self, units};

/// What is searched for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchOptions {
    pub pattern: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// At most this many matches in all.
    pub max_matches: usize,
    /// At most this many in one file.
    pub max_per_file: usize,
    /// Files bigger than this are not searched (bytes).
    pub max_file_size: i64,
}

impl Default for SearchOptions {
    fn default() -> Self {
        SearchOptions {
            pattern: String::new(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            max_matches: 2000,
            max_per_file: 200,
            max_file_size: 4 * 1024 * 1024,
        }
    }
}

/// One match.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchMatch {
    /// Relative to the folder, "/"-separated.
    pub path: String,
    pub line: i32,
    pub text: String,
    /// Byte ranges in `text`.
    pub ranges: Vec<(usize, usize)>,
}

/// The longest line kept whole (UTF-16 units).
pub const MAX_LINE_LENGTH: usize = 400;

/// The expression that finds the pattern in a line (`None`: invalid, it finds nothing).
#[derive(Debug, Clone)]
pub struct SearchExpression(Option<Regex>);

impl SearchExpression {
    pub fn is_valid(&self) -> bool {
        self.0.is_some()
    }
}

fn build(pattern: &str, case_sensitive: bool) -> Result<Regex, fancy_regex::Error> {
    let pattern = if case_sensitive {
        pattern.to_owned()
    } else {
        format!("(?i){pattern}")
    };
    fancy_regex::RegexBuilder::new(&pattern)
        .backtrack_limit(brulion_text::BACKTRACK_LIMIT)
        .build()
}

/// Why the options cannot be searched for ("" they can): an empty pattern, a regular expression
/// the engine refuses (its message — fancy-regex's words, not PCRE2's).
pub fn pattern_error(options: &SearchOptions) -> String {
    if options.pattern.is_empty() {
        return "empty".into();
    }
    if options.regex
        && let Err(e) = build(&options.pattern, true)
    {
        return e.to_string();
    }
    String::new()
}

/// The expression of the options (also for a literal pattern).
pub fn search_expression(options: &SearchOptions) -> SearchExpression {
    if options.pattern.is_empty() {
        return SearchExpression(None);
    }
    let mut pattern = if options.regex {
        options.pattern.clone()
    } else {
        fancy_regex::escape(&options.pattern).into_owned()
    };
    if options.whole_word {
        pattern = format!(
            "{}(?:{pattern}){}",
            brulion_text::word_start_assertion(),
            brulion_text::word_end_assertion()
        );
    }
    SearchExpression(build(&pattern, options.case_sensitive).ok())
}

/// The expression's matches in `line` (byte ranges), at most `limit`; empty ones skipped.
pub fn match_ranges(
    line: &str,
    expression: &SearchExpression,
    limit: usize,
) -> Vec<(usize, usize)> {
    let Some(re) = &expression.0 else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in re.find_iter(line) {
        if out.len() >= limit {
            break;
        }
        let Ok(m) = m else {
            break;
        };
        if m.end() > m.start() {
            out.push((m.start(), m.end()));
        }
    }
    out
}

/// [`match_ranges`] of the options' expression.
pub fn match_ranges_of(line: &str, options: &SearchOptions, limit: usize) -> Vec<(usize, usize)> {
    match_ranges(line, &search_expression(options), limit)
}

/// `rg --json …` for the options, to run in the project's folder.
pub fn ripgrep_arguments(options: &SearchOptions) -> Vec<String> {
    let mut args: Vec<String> = [
        "--json",
        "--no-config",
        "--no-messages",
        "--hidden",
        "--glob=!.git/",
        "--sort=path",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    args.push(format!("--max-filesize={}", options.max_file_size));
    args.push(format!("--max-count={}", options.max_per_file.max(1)));
    args.push(
        if options.case_sensitive {
            "--case-sensitive"
        } else {
            "--ignore-case"
        }
        .into(),
    );
    if !options.regex {
        args.push("--fixed-strings".into());
    }
    if options.whole_word {
        args.push("--word-regexp".into());
    }
    args.push(format!("--regexp={}", options.pattern));
    args.push("--".into());
    args.push(".".into());
    args
}

/// `grep -n -I --untracked --no-color -z --column …` for `git -C <folder>`.
pub fn git_grep_arguments(options: &SearchOptions) -> Vec<String> {
    let mut args: Vec<String> = [
        "grep",
        "-n",
        "-I",
        "--untracked",
        "--no-color",
        "-z",
        "--column",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    args.push(if options.regex { "-E" } else { "-F" }.into());
    if !options.case_sensitive {
        args.push("-i".into());
    }
    if options.whole_word {
        args.push("-w".into());
    }
    args.push("-e".into());
    args.push(options.pattern.clone());
    args
}

/// `QByteArray::fromBase64` (standard alphabet; anything else, '=' too, skipped).
fn from_base64(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let d = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        buf = (buf << 6) | u32::from(d);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    out
}

/// A "data" of rg's JSON: its "text", else its "bytes" (base64).
fn data_bytes(v: &Value) -> Vec<u8> {
    match v.as_object().and_then(|o| o.get("text")) {
        Some(text) => text.to_qstring().into_bytes(),
        None => from_base64(v.get("bytes").as_str().unwrap_or_default()),
    }
}

fn without_line_end(s: &str) -> &str {
    s.trim_end_matches(['\n', '\r'])
}

/// A match counted in UTF-16 units, as the C++ clips it.
struct Units {
    path: String,
    line: i32,
    text: Vec<u16>,
    ranges: Vec<(usize, usize)>,
}

fn clipped_units(mut m: Units) -> Units {
    let size = m.text.len();
    if size <= MAX_LINE_LENGTH {
        return m;
    }
    let first = m.ranges.first().map_or(0, |r| r.0);
    let from = first.saturating_sub(MAX_LINE_LENGTH / 4);
    let to = size.min(from + MAX_LINE_LENGTH);
    let mut from = to.saturating_sub(MAX_LINE_LENGTH);
    let mut to = to;
    if from > 0 && qchar::is_low_surrogate(m.text[from]) {
        from += 1;
    }
    if to < size && to > 0 && qchar::is_high_surrogate(m.text[to - 1]) {
        to -= 1;
    }
    let prefix: &[u16] = if from > 0 { &[0x2026] } else { &[] };
    let suffix: &[u16] = if to < size { &[0x2026] } else { &[] };
    let ranges = m
        .ranges
        .iter()
        .filter_map(|&(a, b)| {
            let (ca, cb) = (a.max(from), b.min(to));
            (cb > ca).then(|| (ca - from + prefix.len(), cb - from + prefix.len()))
        })
        .collect();
    let mut text = prefix.to_vec();
    text.extend_from_slice(&m.text[from..to]);
    text.extend_from_slice(suffix);
    m.text = text;
    m.ranges = ranges;
    m
}

fn to_units(m: SearchMatch) -> Units {
    let ranges = m
        .ranges
        .iter()
        .map(|&(a, b)| (qchar::unit_at(&m.text, a), qchar::unit_at(&m.text, b)))
        .collect();
    Units {
        path: m.path,
        line: m.line,
        text: units(&m.text),
        ranges,
    }
}

fn from_units(m: Units) -> SearchMatch {
    let text = qchar::text(&m.text);
    let ranges = m
        .ranges
        .iter()
        .map(|&(a, b)| (qchar::byte_at(&text, a), qchar::byte_at(&text, b)))
        .collect();
    SearchMatch {
        path: m.path,
        line: m.line,
        text,
        ranges,
    }
}

/// A match whose line is longer than [`MAX_LINE_LENGTH`], cut around its first range.
pub fn clipped(m: SearchMatch) -> SearchMatch {
    from_units(clipped_units(to_units(m)))
}

/// One line of `rg --json`: its match (path, line, text, the submatches as ranges), `None` for
/// its other messages and for garbage.
pub fn parse_ripgrep_line(line: &[u8]) -> Option<SearchMatch> {
    if line.is_empty() || !line.windows(7).any(|w| w == b"\"match\"") {
        return None;
    }
    let doc = brulion_qtjson::parse(line).ok()?;
    doc.as_object()?;
    if doc.get("type").as_str() != Some("match") {
        return None;
    }
    let data = doc.get("data");
    let path_data = data.get("path");
    let path_text = match path_data.as_object().and_then(|o| o.get("text")) {
        Some(text) => text.to_qstring(),
        None => qchar::from_utf8(&from_base64(
            path_data.get("bytes").as_str().unwrap_or_default(),
        )),
    };
    let path = clean_relative_path(&path_text);
    let line_number = data.get("line_number").to_int();
    if path.is_empty() || line_number <= 0 {
        return None;
    }
    let bytes = data_bytes(data.get("lines"));
    let text = without_line_end(&qchar::from_utf8(&bytes)).to_owned();
    let text_units = units(&text);
    let utf16 = |offset: i64| -> usize {
        let cut = usize::try_from(offset.clamp(0, bytes.len() as i64)).unwrap_or(0);
        units(&qchar::from_utf8(&bytes[..cut])).len()
    };
    let mut ranges = Vec::new();
    if let Some(submatches) = data.get("submatches").as_array() {
        for s in submatches {
            let from = utf16(s.get("start").to_integer()).min(text_units.len());
            let to = utf16(s.get("end").to_integer()).min(text_units.len());
            if to > from {
                ranges.push((from, to));
            }
        }
    }
    Some(from_units(clipped_units(Units {
        path,
        line: line_number,
        text: text_units,
        ranges,
    })))
}

/// `QByteArrayView::toInt`: ASCII white space around, a sign, decimal digits, in `int`'s range.
fn bytes_to_int(b: &[u8]) -> Option<i32> {
    let s = std::str::from_utf8(b).ok()?;
    let t = s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r'));
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    t.strip_prefix('+').unwrap_or(t).parse().ok()
}

/// git grep's output with -n -z --column ("path\0line\0column\0text\n" each), the ranges found
/// again with `options`; at most `limit`. A last line without its "\n" counts.
pub fn parse_git_grep(output: &[u8], options: &SearchOptions, limit: usize) -> Vec<SearchMatch> {
    let expression = search_expression(options);
    let mut out = Vec::new();
    let n = output.len();
    let find = |byte: u8, from: usize| {
        output[from.min(n)..]
            .iter()
            .position(|&b| b == byte)
            .map(|p| from + p)
    };
    let mut at = 0;
    while at < n && out.len() < limit {
        let Some(path_end) = find(0, at) else {
            break;
        };
        let Some(line_end) = find(0, path_end + 1) else {
            break;
        };
        let mut text_start = line_end + 1;
        let column_end = find(0, text_start);
        let record_end = find(b'\n', text_start).unwrap_or(n);
        if let Some(c) = column_end
            && c < record_end
        {
            text_start = c + 1;
        }
        let path = clean_relative_path(&qchar::from_utf8(&output[at..path_end]));
        let line = bytes_to_int(&output[path_end + 1..line_end]);
        let text = without_line_end(&qchar::from_utf8(
            &output[text_start.min(record_end)..record_end],
        ))
        .to_owned();
        at = record_end + 1;
        let Some(line) = line.filter(|&l| l > 0) else {
            continue;
        };
        if path.is_empty() {
            continue;
        }
        let ranges = match_ranges(&text, &expression, 50);
        out.push(clipped(SearchMatch {
            path,
            line,
            text,
            ranges,
        }));
    }
    out
}

/// The matches of `expression` in a file's `text` (lines split at \n, \r\n, \r), at most
/// `limit`.
pub fn search_text(
    path: &str,
    text: &str,
    expression: &SearchExpression,
    limit: usize,
) -> Vec<SearchMatch> {
    let mut out = Vec::new();
    if !expression.is_valid() || limit == 0 {
        return out;
    }
    let b = text.as_bytes();
    let n = b.len();
    let (mut line, mut start) = (1, 0);
    while start <= n && out.len() < limit {
        let mut end = start;
        while end < n && b[end] != b'\n' && b[end] != b'\r' {
            end += 1;
        }
        let l = &text[start..end];
        if !l.is_empty() {
            let ranges = match_ranges(l, expression, 50);
            if !ranges.is_empty() {
                out.push(clipped(SearchMatch {
                    path: path.to_owned(),
                    line,
                    text: l.to_owned(),
                    ranges,
                }));
            }
        }
        if end >= n {
            break;
        }
        start = end
            + if b[end] == b'\r' && end + 1 < n && b[end + 1] == b'\n' {
                2
            } else {
                1
            };
        line += 1;
    }
    out
}
