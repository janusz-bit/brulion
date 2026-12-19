//! Markdown parsers for Obsidian Spaced Repetition cards (`::`, `:::`, `?`, `??`, clozes),
//! Logseq `#card` blocks, scheduling comments (`<!--SR:...-->`), Logseq properties, and
//! whole-note review YAML frontmatter (`sr-due`, `sr-interval`, `sr-ease`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use brulion_plugin_sdk::brulion;

use crate::fsrs::{
    Memory, clamp_d, clamp_s, fnv1a32, fnv1a32_update, fnv1a32_usize, js_round, round_even,
};
use crate::i18n::{
    WRITTEN_EN, WRITTEN_PL, day_of, fold, format_fsrs_number, is_lua_space, lower, minutes_of,
    stamp_of, trim, trim_end, valid_day,
};
use crate::settings::{InlineSep, Settings};

use crate::occlusion::{Mask, groups as occlusion_groups, image_of_line, mask_of_line};

pub const NEW_SEGMENT: &str = "2000-01-01,1,250";
pub const LOGSEQ_KEYS: [&str; 7] = [
    "card-last-interval",
    "card-repeats",
    "card-ease-factor",
    "card-next-schedule",
    "card-last-reviewed",
    "card-last-score",
    "card-fsrs",
];
pub const NOTE_KEYS: [&str; 3] = ["sr-due", "sr-interval", "sr-ease"];
pub const MAX_CARDS: usize = 50_000;

#[derive(Debug, Clone)]
pub struct Line {
    pub text: String,
    pub r#ref: String,
}

#[derive(Debug, Clone)]
pub struct Found {
    pub kind: &'static str,
    /// 1-based inclusive line index
    pub first: usize,
    /// 1-based inclusive line index
    pub last: usize,
    pub sep_idx: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Deletion {
    /// 0-based inclusive byte offset
    pub from: usize,
    /// 0-based exclusive byte offset
    pub to: usize,
    pub answer: String,
    pub number: usize,
    pub hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    /// 1-based line index
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Card {
    pub id: Rc<str>,
    pub base_id: Rc<str>,
    /// Streaming FNV-1a hash of `"{path}\n{body}\n"`, ready to append `sibling` (and `"\n{n}"` on collision).
    pub key_hash: u32,
    pub kind: &'static str,
    pub sibling: usize,
    pub siblings: usize,
    pub question: String,
    pub answer: String,
    pub context: Rc<str>,
    pub page: Rc<str>,
    pub path: Rc<str>,
    pub line: usize,
    pub last_line: usize,
    pub decks: Rc<Vec<String>>,
    pub folder_deck: bool,
    pub folder: Rc<str>,
    pub memory: Memory,
    pub state_ref: String,
    pub state_text: String,
    pub state_line: usize,
    pub state_own: bool,
    pub segments: Vec<String>,
    pub logseq: bool,
    pub block_ref: Option<String>,
    pub props: Option<HashMap<String, String>>,
    /// A picture occlusion card's picture and masks.
    pub occlusion: Option<Rc<CardOcclusion>>,
}

/// The picture of a picture occlusion card (`crate::occlusion`).
#[derive(Debug, Clone, PartialEq)]
pub struct CardOcclusion {
    pub image: String,
    /// 0-based line of the picture.
    pub image_line: usize,
    /// The group this card asks.
    pub group: u32,
    pub masks: Vec<Mask>,
    pub caption: String,
}

/// Splits raw note text identically to `NotebookHost::lines` (CRLF, LF, CR; drops trailing empty
/// line after a final line break; strips a leading UTF-8 BOM on line 0).
pub fn split_content_lines(content: &str) -> Vec<&str> {
    let bytes = content.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let mut ended_with_eol = false;
    while i < bytes.len() {
        let step = match bytes[i] {
            b'\n' => 1,
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => 2,
            b'\r' => 1,
            _ => {
                i += 1;
                continue;
            }
        };
        lines.push(&content[start..i]);
        i += step;
        start = i;
        ended_with_eol = true;
    }
    if start < bytes.len() || !ended_with_eol {
        lines.push(&content[start..]);
    }
    if let Some(first) = lines.first_mut() {
        *first = first.strip_prefix('\u{FEFF}').unwrap_or(first);
    }
    lines
}

#[derive(Debug, Clone)]
pub struct NoteState {
    /// Day number since 1970-01-01
    pub due: i64,
    pub interval: f64,
    pub ease: f64,
}

#[derive(Debug, Clone)]
pub struct NoteRow {
    pub name: String,
    pub path: String,
    pub state: Option<NoteState>,
    pub sig: String,
    /// The note's PageRank in the notebook's link graph (0 until weighed): a day's notes and the
    /// new notes are reviewed highest first (`notegraph`).
    pub rank: f64,
    /// A new note's starting ease from its links and cards (`NoteGraph::new_note_ease`); `None`
    /// until weighed: the base ease.
    pub start_ease: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Part {
    pub head: String,
    pub quote: String,
    pub value: String,
    pub tail: String,
}

// ---- Scheduling state parsing & formatting -----------------------------------------------------

pub fn from_iso(text: &str) -> Option<i64> {
    if text.is_empty() || text == "-" || text == "nil" {
        return None;
    }
    let local = brulion::from_utc(text).ok()??;
    minutes_of(&local)
}

pub fn to_iso(minutes: i64) -> Result<String, String> {
    brulion::to_utc(&stamp_of(minutes))
}

/// Fast `f64` parser: handles ASCII unsigned integers directly to avoid invoking `f64::from_str`
/// on every SM-2 interval/ease field in wasm, falling back to `str::parse::<f64>()` otherwise.
fn parse_fast_f64(raw: &str) -> Option<f64> {
    let s = trim(raw);
    let b = s.as_bytes();
    if !b.is_empty() && b.len() <= 15 && b.iter().all(u8::is_ascii_digit) {
        let mut acc: u64 = 0;
        for &c in b {
            acc = acc * 10 + u64::from(c - b'0');
        }
        return Some(acc as f64);
    }
    s.parse::<f64>().ok().filter(|x| x.is_finite())
}

fn parse_f64_or_zero(s: Option<&&str>) -> f64 {
    s.and_then(|v| parse_fast_f64(v)).unwrap_or(0.0)
}

/// Parses FSRS fields (after `"fsrs,"`): due, interval, stability, difficulty, state, reps,
/// lapses, learning steps, last review.
pub fn parse_fsrs(f: &[&str]) -> Option<Memory> {
    let due = from_iso(trim(f.first().copied().unwrap_or("")))?;
    let state = (parse_f64_or_zero(f.get(4)).floor() as i32).clamp(0, 3);
    if state == 0 {
        return Some(Memory::default());
    }
    let ivl = (parse_f64_or_zero(f.get(1)).floor() as i64).max(0);
    let mut s = parse_f64_or_zero(f.get(2));
    let mut d = parse_f64_or_zero(f.get(3));
    let reps = (parse_f64_or_zero(f.get(5)).floor() as i64).max(0);
    let lapses = (parse_f64_or_zero(f.get(6)).floor() as i64).max(0);
    let step = (parse_f64_or_zero(f.get(7)).floor() as i64).max(0);
    let last = from_iso(trim(f.get(8).copied().unwrap_or("")));
    if s <= 0.0 {
        s = (ivl.max(1)) as f64;
    }
    if d <= 0.0 {
        d = 5.0;
    }
    Some(Memory {
        state,
        step,
        s: clamp_s(s),
        d: clamp_d(d),
        due,
        last,
        reps,
        lapses,
        ivl,
    })
}

/// Parses an SM-2 segment `"2026-11-23,3,250"` into an FSRS `Memory` via `from_sm2`.
pub fn parse_sm2(st: &Settings, segment: &str) -> Option<Memory> {
    let mut parts = segment.split(',');
    let due_text = trim(parts.next().unwrap_or(""));
    if due_text == "2000-01-01" {
        return None;
    }
    let due_day = day_of(due_text)?;
    let ivl = parts
        .next()
        .and_then(parse_fast_f64)
        .map(|x| (x.floor() as i64).max(0))
        .unwrap_or(0);
    let mut ease = parts.next().and_then(parse_fast_f64).unwrap_or(250.0) / 100.0;
    if !ease.is_finite() || ease <= 0.0 {
        ease = 2.5;
    }
    let (s, d) = st.weights.memory_from_sm2(ease, ivl as f64);
    let due = due_day * 1440;
    let last = due - ivl * 1440;
    let reps = round_even(((ivl + 1) as f64).log2()).max(1);
    Some(Memory {
        state: 2,
        step: 0,
        s,
        d,
        due,
        last: Some(last),
        reps,
        lapses: 0,
        ivl,
    })
}

pub fn parse_segment(st: &Settings, segment: &str) -> Option<Memory> {
    if let Some(rest) = segment.strip_prefix("fsrs,") {
        let parts: Vec<&str> = rest.split(',').collect();
        parse_fsrs(&parts)
    } else {
        parse_sm2(st, segment)
    }
}

pub fn format_fsrs(m: &Memory) -> Result<String, String> {
    let due_iso = to_iso(m.due)?;
    let last_iso = match m.last {
        Some(l) => to_iso(l)?,
        None => "-".to_string(),
    };
    Ok(format!(
        "{due_iso},{},{},{},{},{},{},{},{last_iso}",
        m.ivl,
        format_fsrs_number(m.s),
        format_fsrs_number(m.d),
        m.state,
        m.reps,
        m.lapses,
        m.step
    ))
}

/// Returns byte `(start, end)` of the first `<!--SR:...-->` comment on `line` without allocating.
pub fn comment_span(line: &str) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    if !bytes.contains(&b'<') {
        return None;
    }
    let start = find_bytes(bytes, b"<!--SR:", 0)?;
    let stop = find_bytes(bytes, b"-->", start + 7)?;
    Some((start, stop + 3))
}

fn parse_segments_in(inner: &str) -> Vec<String> {
    let mut segments = Vec::new();
    for part in inner.split('!') {
        let t = trim(part);
        if !t.is_empty() {
            segments.push(t.to_string());
        }
    }
    segments
}

/// Returns `(comment_text, byte_start, segments)` for the first `<!--SR:...-->` comment on `line`.
pub fn comment_of(line: &str) -> Option<(&str, usize, Vec<String>)> {
    let (start, end) = comment_span(line)?;
    let inner = &line[start + 7..end - 3];
    Some((&line[start..end], start, parse_segments_in(inner)))
}

pub fn without_comment(line: &str) -> String {
    let Some((start, end)) = comment_span(line) else {
        return line.to_string();
    };
    let mut before = &line[..start];
    let after = &line[end..];
    if let Some(stripped) = before.strip_suffix(' ') {
        before = stripped;
    }
    let mut out = String::with_capacity(before.len() + after.len());
    out.push_str(before);
    out.push_str(after);
    out
}

/// Splits trailing ` ^block-id ` (with optional trailing spaces) from `line`.
pub fn split_trailing_block_id(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let end_non_ws = trim_end(line).len();
    let mut id_start = end_non_ws;
    while id_start > 0 {
        let b = bytes[id_start - 1];
        if b.is_ascii_alphanumeric() || b == b'-' {
            id_start -= 1;
        } else {
            break;
        }
    }
    if id_start == end_non_ws || id_start == 0 || bytes[id_start - 1] != b'^' {
        return None;
    }
    let caret = id_start - 1;
    if caret == 0 || !is_lua_space(bytes[caret - 1]) {
        return None;
    }
    let mut ws_start = caret;
    while ws_start > 0 && is_lua_space(bytes[ws_start - 1]) {
        ws_start -= 1;
    }
    Some((&line[..ws_start], &line[ws_start..]))
}

pub fn with_comment(line: &str, comment: &str) -> String {
    if let Some((start, end)) = comment_span(line) {
        let mut out = String::with_capacity(line.len() - (end - start) + comment.len());
        out.push_str(&line[..start]);
        out.push_str(comment);
        out.push_str(&line[end..]);
        return out;
    }
    if let Some((body, id)) = split_trailing_block_id(line) {
        return format!("{body} {comment}{id}");
    }
    format!("{} {comment}", trim_end(line))
}

pub fn logseq_memory(st: &Settings, props: &HashMap<String, String>) -> Memory {
    let m = props.get("card-fsrs").and_then(|fsrs| {
        let parts: Vec<&str> = fsrs.split(',').collect();
        parse_fsrs(&parts)
    });
    let logseq_last = props.get("card-last-reviewed").and_then(|s| from_iso(s));
    if let Some(ref mem) = m
        && (logseq_last.is_none() || mem.last.is_some_and(|ml| ml >= logseq_last.unwrap()))
    {
        return mem.clone();
    }
    let repeats = props
        .get("card-repeats")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(0.0);
    let Some(last_rev) = logseq_last else {
        return m.unwrap_or_default();
    };
    if repeats < 1.0 {
        return m.unwrap_or_default();
    }
    let ivl = props
        .get("card-last-interval")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(0.0)
        .max(0.0);
    let mut ease = props
        .get("card-ease-factor")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(2.5);
    if !ease.is_finite() || ease <= 0.0 {
        ease = 2.5;
    }
    let (s, d) = st.weights.memory_from_sm2(ease, ivl);
    let ivl_days = js_round(ivl);
    let due = props
        .get("card-next-schedule")
        .and_then(|s| from_iso(s))
        .unwrap_or(last_rev + ivl_days * 1440);
    Memory {
        state: 2,
        step: 0,
        s,
        d,
        due,
        last: Some(last_rev),
        reps: repeats.floor() as i64,
        lapses: 0,
        ivl: ivl_days,
    }
}

const LOGSEQ_SCORES: [i32; 4] = [1, 3, 5, 5];

pub fn logseq_properties(m: &Memory, g: i32, now: i64) -> Result<Vec<(String, String)>, String> {
    let ease = if m.d > 0.0 {
        1.3 + (10.0 - m.d) / 9.0 * 1.7
    } else {
        2.5
    };
    let ease_rounded = (ease * 100.0 + 0.5).floor() / 100.0;
    Ok(vec![
        ("card-last-interval".to_string(), m.ivl.to_string()),
        ("card-repeats".to_string(), m.reps.to_string()),
        (
            "card-ease-factor".to_string(),
            format_fsrs_number(ease_rounded),
        ),
        ("card-next-schedule".to_string(), to_iso(m.due)?),
        ("card-last-reviewed".to_string(), to_iso(now)?),
        (
            "card-last-score".to_string(),
            LOGSEQ_SCORES[(g - 1) as usize].to_string(),
        ),
        ("card-fsrs".to_string(), format_fsrs(m)?),
    ])
}

// ---- Card parsing ------------------------------------------------------------------------------

pub fn is_property(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut start = 0;
    while start < bytes.len() && is_lua_space(bytes[start]) {
        start += 1;
    }
    let Some(colon_abs) = find_bytes(bytes, b"::", start) else {
        return false;
    };
    let key_bytes = &bytes[start..colon_abs];
    if key_bytes.is_empty() || key_bytes.iter().any(|&b| is_lua_space(b) || b == b':') {
        return false;
    }
    let after = &bytes[colon_abs + 2..];
    if !after.is_empty() && !is_lua_space(after[0]) {
        return false;
    }
    if key_bytes.len() == 1 && matches!(key_bytes[0], b'-' | b'*' | b'+') {
        return false;
    }
    !(key_bytes.len() >= 2
        && matches!(key_bytes[key_bytes.len() - 1], b'.' | b')')
        && key_bytes[..key_bytes.len() - 1]
            .iter()
            .all(u8::is_ascii_digit))
}

/// Whether byte offset `at` in `line` is inside inline code (odd number of backticks before & after).
pub fn in_code(line: &str, at: usize) -> bool {
    let bytes = line.as_bytes();
    if !bytes.contains(&b'`') {
        return false;
    }
    let at = at.min(bytes.len());
    let before = bytes[..at].iter().filter(|&&b| b == b'`').count();
    let after = bytes[at..].iter().filter(|&&b| b == b'`').count();
    before % 2 == 1 && after % 2 == 1
}

/// Finds subslice `needle` in `haystack` starting at byte index `from`.
fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from + needle.len() > haystack.len() {
        return None;
    }
    let first = needle[0];
    let mut i = from;
    let limit = haystack.len() - needle.len();
    while i <= limit {
        if haystack[i] == first && &haystack[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Checks if `b` starts with `[cC]?\d+::`, returning the byte length of that prefix.
fn anki_prefix_len(b: &[u8]) -> Option<usize> {
    let mut i = 0;
    if i < b.len() && (b[i] == b'c' || b[i] == b'C') {
        i += 1;
    }
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start || i + 2 > b.len() || &b[i..i + 2] != b"::" {
        return None;
    }
    Some(i + 2)
}

/// Replaces Anki cloze spans `{{[cC]?\d+::.*?}}` with equal-length ASCII spaces.
fn blank_anki_clozes(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0;
    while let Some(pos) = find_bytes(bytes, b"{{", i) {
        if let Some(pref) = anki_prefix_len(&bytes[pos + 2..])
            && let Some(close) = find_bytes(bytes, b"}}", pos + 2 + pref)
        {
            for slot in &mut out[pos..close + 2] {
                *slot = b' ';
            }
            i = close + 2;
            continue;
        }
        i = pos + 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| line.to_string())
}

/// Blanks inline code spans ``(`+)(.-)%1`` with equal-length ASCII spaces.
fn blank_inline_code(line: &str) -> Vec<u8> {
    let bytes = line.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let mut run_end = i;
        while run_end < bytes.len() && bytes[run_end] == b'`' {
            run_end += 1;
        }
        let max_len = run_end - i;
        let mut matched = false;
        for k in (1..=max_len).rev() {
            let needle = &bytes[i..i + k];
            if let Some(close) = find_bytes(bytes, needle, i + k) {
                for slot in &mut out[i..close + k] {
                    *slot = b' ';
                }
                i = close + k;
                matched = true;
                break;
            }
        }
        if !matched {
            i += 1;
        }
    }
    out
}

/// Blanks inline code spans ``(`+)(.-)%1``, HTML comments `<!--...-->`, Obsidian `%%...%%`,
/// and `$...$` / `$$...$$` math spans (SYNTAX §11) with equal-length ASCII spaces.
fn blank_non_card_spans(line: &str) -> Vec<u8> {
    let mut out = if line.as_bytes().contains(&b'`') {
        blank_inline_code(line)
    } else {
        line.as_bytes().to_vec()
    };

    // Blank HTML comments `<!-- ... -->`.
    let mut i = 0;
    while let Some(start) = find_bytes(&out, b"<!--", i) {
        let Some(stop) = find_bytes(&out, b"-->", start + 4) else {
            break;
        };
        for slot in &mut out[start..stop + 3] {
            *slot = b' ';
        }
        i = stop + 3;
    }

    // Blank Obsidian comments `%% ... %%`.
    let mut i = 0;
    while let Some(start) = find_bytes(&out, b"%%", i) {
        let Some(stop) = find_bytes(&out, b"%%", start + 2) else {
            break;
        };
        for slot in &mut out[start..stop + 2] {
            *slot = b' ';
        }
        i = stop + 2;
    }

    // Blank math spans `$$...$$` and `$...$` (SYNTAX §11).
    if out.contains(&b'$') {
        let n = out.len();
        let mut idx = 0;
        let mut no_display_close = false;
        while idx < n {
            if out[idx] == b'\\' {
                idx += if idx + 1 < n && out[idx + 1].is_ascii_punctuation() {
                    2
                } else {
                    1
                };
                continue;
            }
            if out[idx] != b'$' {
                idx += 1;
                continue;
            }
            if idx + 1 < n && out[idx + 1] == b'$' {
                let open = idx + 2;
                let mut end = None;
                let mut j = open;
                while !no_display_close && j + 1 < n {
                    if out[j] == b'\\' && out[j + 1].is_ascii_punctuation() {
                        j += 2;
                        continue;
                    }
                    if out[j] == b'$' && out[j + 1] == b'$' {
                        end = Some(j);
                        break;
                    }
                    j += 1;
                }
                let Some(end) = end else {
                    no_display_close = true;
                    idx = open;
                    continue;
                };
                if out[open..end].iter().any(|&b| !is_lua_space(b)) {
                    for slot in &mut out[idx..end + 2] {
                        *slot = b' ';
                    }
                }
                idx = end + 2;
                continue;
            }
            let open = idx + 1;
            let prev_alnum = idx > 0
                && line.is_char_boundary(idx)
                && line[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
            let next_space = open >= n || is_lua_space(out[open]);
            if prev_alnum || next_space {
                idx = open;
                continue;
            }
            let mut end = None;
            let mut j = open;
            while j < n {
                if out[j] == b'\\' && j + 1 < n && out[j + 1].is_ascii_punctuation() {
                    j += 2;
                    continue;
                }
                if out[j] == b'$' {
                    if is_lua_space(out[j - 1]) {
                        break;
                    }
                    let next_alnum = j + 1 < n
                        && line.is_char_boundary(j + 1)
                        && line[j + 1..]
                            .chars()
                            .next()
                            .is_some_and(char::is_alphanumeric);
                    if !next_alnum {
                        end = Some(j);
                        break;
                    }
                }
                j += 1;
            }
            if let Some(end) = end {
                for slot in &mut out[idx..=end] {
                    *slot = b' ';
                }
                idx = end + 1;
            } else {
                idx = j;
            }
        }
    }

    out
}

pub fn is_display_math_open(trimmed: &str) -> bool {
    trimmed
        .strip_prefix("$$")
        .is_some_and(|rest| !rest.contains("$$"))
}

pub fn is_atx_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    let b = trimmed.as_bytes();
    let mut hashes = 0;
    while hashes < b.len() && b[hashes] == b'#' {
        hashes += 1;
    }
    (1..=6).contains(&hashes) && (hashes == b.len() || b[hashes] == b' ' || b[hashes] == b'\t')
}

fn inline_separator_unchecked<'a>(st: &'a Settings, line: &str) -> Option<(usize, &'a InlineSep)> {
    if line.starts_with("<!--SR:") {
        return None;
    }
    let cow;
    let scan = if find_bytes(line.as_bytes(), b"{{", 0).is_some() {
        cow = blank_anki_clozes(line);
        cow.as_str()
    } else {
        line
    };
    let scan_bytes = scan.as_bytes();
    let needs_mask = scan_bytes
        .iter()
        .any(|&b| matches!(b, b'`' | b'<' | b'%' | b'$'));
    let masked_buf;
    let masked: &[u8] = if needs_mask {
        masked_buf = blank_non_card_spans(scan);
        &masked_buf
    } else {
        scan_bytes
    };
    for (idx, s) in st.inline.iter().enumerate() {
        let sb = s.sep.as_bytes();
        if let Some(at) = find_bytes(scan_bytes, sb, 0)
            && !in_code(scan, at)
            && at + sb.len() <= masked.len()
            && &masked[at..at + sb.len()] == sb
        {
            return Some((idx, s));
        }
    }
    None
}

pub fn deletion_inside(inner: &str, pattern: usize) -> (String, usize, Option<String>) {
    let sep = if pattern == 2 { "::" } else { ";;" };
    let (number, rest) = if pattern == 2 {
        let b = inner.as_bytes();
        if let Some(pref) = anki_prefix_len(b)
            && pref < b.len()
        {
            let digits_start = usize::from(b[0] == b'c' || b[0] == b'C');
            let n = inner[digits_start..pref - 2].parse::<usize>().unwrap_or(0);
            (n, &inner[pref..])
        } else {
            (0, inner)
        }
    } else {
        let b = inner.as_bytes();
        let mut i = 0;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i > 0 && i + 2 < b.len() && &b[i..i + 2] == b";;" {
            let n = inner[..i].parse::<usize>().unwrap_or(0);
            (n, &inner[i + 2..])
        } else {
            (0, inner)
        }
    };
    if let Some(h) = rest.find(sep) {
        (
            rest[..h].to_string(),
            number,
            Some(rest[h + sep.len()..].to_string()),
        )
    } else {
        (rest.to_string(), number, None)
    }
}

pub fn deletions_of(st: &Settings, line: &str) -> Vec<Deletion> {
    let mut out = Vec::new();
    if !(st.cloze_highlights
        || st.cloze_bold
        || st.cloze_curly
        || !st.cloze_patterns.is_empty()
        || line.contains("{{"))
    {
        return out;
    }
    let scan_buf;
    let scan: &[u8] = if line
        .as_bytes()
        .iter()
        .any(|&b| matches!(b, b'`' | b'<' | b'%' | b'$'))
    {
        scan_buf = blank_non_card_spans(line);
        &scan_buf
    } else {
        line.as_bytes()
    };

    let mut delimited = |open: &str, close: &str, pattern: usize| {
        let ob = open.as_bytes();
        let cb = close.as_bytes();
        let mut at = 0;
        while let Some(a) = find_bytes(scan, ob, at) {
            let Some(z) = find_bytes(scan, cb, a + ob.len() + 1) else {
                break;
            };
            let inner_start = a + ob.len();
            if line.is_char_boundary(inner_start)
                && line.is_char_boundary(z)
                && line.is_char_boundary(a)
                && line.is_char_boundary(z + cb.len())
            {
                let (answer, number, hint) = deletion_inside(&line[inner_start..z], pattern);
                if !trim(&answer).is_empty() {
                    out.push(Deletion {
                        from: a,
                        to: z + cb.len(),
                        answer,
                        number,
                        hint,
                    });
                }
            }
            at = z + cb.len();
        }
    };

    if st.cloze_highlights {
        delimited("==", "==", 1);
    }
    if st.cloze_bold {
        delimited("**", "**", 3);
    }
    for (k, p) in st.cloze_patterns.iter().enumerate() {
        delimited(&p.open, &p.close, 5 + k);
    }

    let mut at = 0;
    while let Some(a) = find_bytes(scan, b"{{", at) {
        let Some(z) = find_bytes(scan, b"}}", a + 2) else {
            break;
        };
        if line.is_char_boundary(a + 2) && line.is_char_boundary(z) {
            let inner = &line[a + 2..z];
            let ib = inner.as_bytes();
            if let Some(pref) = anki_prefix_len(ib)
                && pref < ib.len()
            {
                let (answer, number, hint) = deletion_inside(inner, 2);
                if !trim(&answer).is_empty() {
                    out.push(Deletion {
                        from: a,
                        to: z + 2,
                        answer,
                        number,
                        hint,
                    });
                }
            } else if st.cloze_curly
                && !(ib.starts_with(b"cloze")
                    && ib.get(5).is_some_and(|&c| is_lua_space(c) || c == b':'))
            {
                let (answer, number, hint) = deletion_inside(inner, 4);
                if !trim(&answer).is_empty() {
                    out.push(Deletion {
                        from: a,
                        to: z + 2,
                        answer,
                        number,
                        hint,
                    });
                }
            }
        }
        at = z + 2;
    }

    out.sort_by_key(|d| d.from);
    let mut kept = Vec::with_capacity(out.len());
    let mut stop = 0;
    for d in out {
        if d.from >= stop {
            stop = d.to;
            kept.push(d);
        }
    }
    kept
}

pub fn is_fence(line: &str) -> Option<String> {
    let b = line.as_bytes();
    if b.len() < 3 {
        return None;
    }
    let ch = b[0];
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let mut n = 0;
    while n < b.len() && b[n] == ch {
        n += 1;
    }
    if n >= 3 {
        Some(line[..n].to_string())
    } else {
        None
    }
}

pub fn find_cards(st: &Settings, lines: &[&str], from: usize, skip: &HashSet<usize>) -> Vec<Found> {
    let mut found = Vec::new();
    let n = lines.len();
    let mut kind: Option<&'static str> = None;
    let mut first = from;
    let mut count: usize = 0;
    let marker = st.end_marker.as_str();

    let close = |found: &mut Vec<Found>,
                 kind: &mut Option<&'static str>,
                 count: &mut usize,
                 first: usize,
                 mut last: usize| {
        if let Some(k) = *kind
            && *count > 0
        {
            while last > first && trim(lines[last - 1]).is_empty() {
                last -= 1;
            }
            found.push(Found {
                kind: k,
                first,
                last,
                sep_idx: None,
            });
        }
        *kind = None;
        *count = 0;
    };

    let mut i = from;
    while i <= n {
        let line = lines[i - 1];
        let t = trim(line);
        if skip.contains(&i) || is_property(line) || (!marker.is_empty() && t == marker) {
            close(&mut found, &mut kind, &mut count, first, i - 1);
            first = i + 1;
            i += 1;
            continue;
        }
        if t.is_empty() {
            if kind.is_some() && !marker.is_empty() {
                count += 1;
            } else {
                close(&mut found, &mut kind, &mut count, first, i - 1);
                first = i + 1;
            }
            i += 1;
            continue;
        }
        if line.starts_with("<!--") && !line.starts_with("<!--SR:") {
            while i <= n && !lines[i - 1].contains("-->") {
                i += 1;
            }
            close(&mut found, &mut kind, &mut count, first, i - 1);
            first = i + 1;
            i += 1;
            continue;
        }
        if kind.is_none() && is_atx_heading(line) {
            close(&mut found, &mut kind, &mut count, first, i - 1);
            first = i + 1;
            i += 1;
            continue;
        }
        if count == 0 {
            first = i;
        }
        count += 1;
        if mask_of_line(line).is_some() {
            if matches!(kind, None | Some("cloze")) {
                kind = Some("occlusion");
            }
            i += 1;
            continue;
        }
        if let Some((sep_idx, inline)) = inline_separator_unchecked(st, line) {
            let mut last = i;
            if i < n && lines[i].starts_with("<!--SR:") {
                last = i + 1;
            }
            found.push(Found {
                kind: inline.kind,
                first: i,
                last,
                sep_idx: Some(sep_idx),
            });
            kind = None;
            count = 0;
            i = last + 1;
            first = i;
            continue;
        }
        let fence = is_fence(line);
        if !st.multi.is_empty() && t == st.multi {
            if count > 1 {
                kind = Some("multiline");
            }
        } else if !st.multi_rev.is_empty() && t == st.multi_rev {
            if count > 1 {
                kind = Some("multireversed");
            }
        } else if let Some(ref f) = fence {
            while i < n && !lines[i].starts_with(f.as_str()) {
                i += 1;
                count += 1;
            }
            if i < n {
                i += 1;
                count += 1;
            }
        } else if is_display_math_open(t) {
            while i < n && !lines[i].contains("$$") {
                i += 1;
                count += 1;
            }
            if i < n {
                i += 1;
                count += 1;
            }
        } else if kind.is_none() && !deletions_of(st, line).is_empty() {
            kind = Some("cloze");
        }
        i += 1;
    }
    close(&mut found, &mut kind, &mut count, first, n);
    found
}

fn is_tag_break(b: u8) -> bool {
    is_lua_space(b)
        || matches!(
            b,
            b'#' | b'[' | b']' | b'(' | b')' | b',' | b';' | b'!' | b'?' | b'"' | b'\''
        )
}

pub fn tags_of(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let masked_buf;
    let scan: &[u8] = if bytes
        .iter()
        .any(|&b| matches!(b, b'`' | b'<' | b'%' | b'$'))
    {
        masked_buf = blank_non_card_spans(line);
        &masked_buf
    } else {
        bytes
    };
    let mut i = 0;
    while i < scan.len() {
        if scan[i] == b'#' {
            let prev_ok = i == 0
                || is_lua_space(scan[i - 1])
                || matches!(scan[i - 1], b'(' | b'[' | b',' | b';');
            if prev_ok {
                let mut end = i + 1;
                while end < scan.len() && !is_tag_break(scan[end]) {
                    end += 1;
                }
                if end > i + 1 && !in_code(line, i) {
                    let raw = line[i + 1..end].trim_end_matches(['.', ':', '/']);
                    let t = lower(raw);
                    if !t.is_empty() && !t.bytes().all(|b| b.is_ascii_digit()) {
                        out.push(t);
                    }
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

pub fn is_card_tag(st: &Settings, tag: &str) -> bool {
    for t in &st.tags {
        if tag == t
            || (tag.len() > t.len()
                && tag.starts_with(t.as_str())
                && tag.as_bytes()[t.len()] == b'/')
        {
            return true;
        }
    }
    false
}

fn is_list_marker_line(line: &str) -> bool {
    let b = line.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && is_lua_space(b[1]) {
        return true;
    }
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    i > 0 && i + 1 < b.len() && matches!(b[i], b'.' | b')') && is_lua_space(b[i + 1])
}

fn strip_leading_list_marker(line: &str) -> &str {
    // 1. ^[-*+]\s+\[.\]\s+
    let b = line.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && is_lua_space(b[1]) {
        let mut i = 1;
        while i < b.len() && is_lua_space(b[i]) {
            i += 1;
        }
        if i + 3 < b.len() && b[i] == b'[' {
            // Check 1 UTF-8 char inside [...]
            if let Some(ch) = line[i + 1..].chars().next() {
                let close = i + 1 + ch.len_utf8();
                if close < b.len()
                    && b[close] == b']'
                    && close + 1 < b.len()
                    && is_lua_space(b[close + 1])
                {
                    let mut j = close + 1;
                    while j < b.len() && is_lua_space(b[j]) {
                        j += 1;
                    }
                    return &line[j..];
                }
            }
        }
        // 2. ^[-*+]\s+
        return &line[i..];
    }
    // 3. ^\d+[.)]\s+
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i + 1 < b.len() && matches!(b[i], b'.' | b')') && is_lua_space(b[i + 1]) {
        let mut j = i + 1;
        while j < b.len() && is_lua_space(b[j]) {
            j += 1;
        }
        return &line[j..];
    }
    line
}

pub fn dedent(texts: &[String]) -> Vec<String> {
    if texts.len() == 1 {
        let line = &texts[0];
        let first = line.as_bytes().first().copied();
        if first.is_none_or(|b| !matches!(b, b' ' | b'\t' | b'-' | b'*' | b'+' | b'0'..=b'9')) {
            return texts.to_vec();
        }
    }
    let mut indent: Option<usize> = None;
    for t in texts {
        if !trim(t).is_empty() {
            let w = t
                .as_bytes()
                .iter()
                .take_while(|&&b| b == b' ' || b == b'\t')
                .count();
            indent = Some(indent.map_or(w, |cur| cur.min(w)));
        }
    }
    let ind = indent.unwrap_or(0);
    let mut items = 0;
    for t in texts {
        let sliced = t.get(ind..).unwrap_or("");
        if is_list_marker_line(sliced) {
            items += 1;
        }
    }
    let mut out = Vec::with_capacity(texts.len());
    for (i, t) in texts.iter().enumerate() {
        let mut line = t.get(ind..).unwrap_or("");
        if i == 0 && items <= 1 {
            line = strip_leading_list_marker(line);
        }
        out.push(line.to_string());
    }
    out
}

fn strip_card_tags(st: &Settings, line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let mut end = i + 1;
            while end < bytes.len() && !is_tag_break(bytes[end]) {
                end += 1;
            }
            if end > i + 1 {
                let t2 = lower(&line[i + 1..end]);
                if is_card_tag(st, &t2) || t2 == "card" {
                    // Remove one preceding ASCII whitespace byte if present (matches `(%s?)#(...)`)
                    if out.as_bytes().last().is_some_and(|&b| is_lua_space(b)) {
                        out.pop();
                    }
                    i = end;
                    continue;
                }
            }
            out.push_str(&line[i..end]);
            i = end;
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn clean_side(st: &Settings, texts: &[String]) -> String {
    let mut out = Vec::new();
    for t in dedent(texts) {
        if is_property(&t) {
            continue;
        }
        let mut line = t;
        if comment_span(&line).is_some() {
            line = without_comment(&line);
        }
        if line.as_bytes().contains(&b'^')
            && let Some((body, _)) = split_trailing_block_id(&line)
        {
            line = body.to_string();
        }
        if line.as_bytes().contains(&b'#') {
            line = strip_card_tags(st, &line);
        }
        if line.as_bytes().last().is_some_and(|&b| is_lua_space(b)) {
            line = trim_end(&line).to_string();
        }
        out.push(line);
    }
    while out.last().is_some_and(|s| trim(s).is_empty()) {
        out.pop();
    }
    let start = out
        .iter()
        .position(|s| !trim(s).is_empty())
        .unwrap_or(out.len());
    out[start..].join("\n")
}

pub fn cloze_side(
    st: &Settings,
    texts: &[String],
    wanted: impl Fn(&Deletion, usize) -> bool,
    answer_side: bool,
) -> Vec<String> {
    let mut out = Vec::with_capacity(texts.len());
    let mut ordinal = 0usize;
    for t in texts {
        let ds = deletions_of(st, t);
        if ds.is_empty() {
            out.push(t.clone());
            continue;
        }
        let mut built = String::with_capacity(t.len() + 16);
        let mut at = 0usize;
        for d in &ds {
            ordinal += 1;
            built.push_str(&t[at..d.from]);
            if wanted(d, ordinal) {
                if answer_side {
                    built.push_str("==");
                    built.push_str(trim(&d.answer));
                    built.push_str("==");
                } else if let Some(ref hint) = d.hint
                    && !trim(hint).is_empty()
                {
                    built.push_str("**[");
                    built.push_str(trim(hint));
                    built.push_str("]**");
                } else {
                    built.push_str("**[…]**");
                }
            } else {
                built.push_str(&d.answer);
            }
            at = d.to;
        }
        built.push_str(&t[at..]);
        out.push(built);
    }
    out
}

pub fn context_of(page: &str, headings: &[Heading], line: usize) -> String {
    let mut stack: Vec<(usize, &str)> = Vec::new();
    for h in headings {
        if h.line >= line {
            break;
        }
        while stack.last().is_some_and(|(lvl, _)| *lvl >= h.level) {
            stack.pop();
        }
        stack.push((h.level, h.text.as_str()));
    }
    let mut parts = vec![page];
    let page_folded = if stack.is_empty() {
        String::new()
    } else {
        fold(page)
    };
    for (k, (_, text)) in stack.iter().enumerate() {
        if !(k == 0 && fold(text) == page_folded) {
            parts.push(*text);
        }
    }
    parts.join(" › ")
}

pub fn folder_of(path: &str) -> String {
    match path.rfind('/') {
        Some(pos) => path[..pos].to_string(),
        None => String::new(),
    }
}

pub fn hex_rc(n: u32) -> Rc<str> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut buf = [0u8; 8];
    for (i, slot) in buf.iter_mut().enumerate() {
        let shift = (7 - i) * 4;
        *slot = HEX[((n >> shift) & 0xf) as usize];
    }
    Rc::from(std::str::from_utf8(&buf).unwrap_or(""))
}

fn clean_single_line(st: &Settings, raw: &str) -> String {
    let mut s = raw;
    if let Some(&first) = s.as_bytes().first()
        && matches!(first, b' ' | b'\t' | b'-' | b'*' | b'+' | b'0'..=b'9')
    {
        if !trim(s).is_empty() {
            let ind = s
                .as_bytes()
                .iter()
                .take_while(|&&b| b == b' ' || b == b'\t')
                .count();
            s = &s[ind..];
        }
        s = strip_leading_list_marker(s);
    }
    if is_property(s) {
        return String::new();
    }
    let mut owned;
    if comment_span(s).is_some() {
        owned = without_comment(s);
        s = owned.as_str();
    }
    if s.as_bytes().contains(&b'^')
        && let Some((body, _)) = split_trailing_block_id(s)
    {
        s = body;
    }
    let final_str = if s.as_bytes().contains(&b'#') {
        owned = strip_card_tags(st, s);
        trim_end(&owned).to_string()
    } else {
        trim_end(s).to_string()
    };
    if trim(&final_str).is_empty() {
        String::new()
    } else {
        final_str
    }
}

#[allow(clippy::too_many_arguments)]
pub fn cards_of_found(
    st: &Settings,
    page: &Rc<str>,
    path: &Rc<str>,
    folder: &Rc<str>,
    lines: &[&str],
    f: &Found,
    mut decks: Rc<Vec<String>>,
    folder_deck: bool,
    context: &Rc<str>,
    out: &mut Vec<Rc<Card>>,
) {
    let last_clamped = f.last.min(lines.len());

    let mut state_line = f.last;
    let mut own = false;
    let mut found_span: Option<(usize, usize)> = None;
    if lines[f.last - 1].starts_with("<!--SR:") && f.last > f.first {
        own = true;
        found_span = comment_span(lines[f.last - 1]);
    } else {
        for i in (f.first..=f.last).rev() {
            if let Some((cs, ce)) = comment_span(lines[i - 1]) {
                state_line = i;
                found_span = Some((cs, ce));
                own = trim(&lines[i - 1][..cs]).is_empty() && trim(&lines[i - 1][ce..]).is_empty();
                break;
            }
        }
    }
    let segments = match found_span {
        Some((cs, ce)) => parse_segments_in(&lines[state_line - 1][cs + 7..ce - 3]),
        None => Vec::new(),
    };

    // Fast path for single-line basic/reversed cards (by far the most common case)
    if (f.kind == "basic" || f.kind == "reversed")
        && let Some(sep_idx) = f.sep_idx
    {
        let sep = st.inline[sep_idx].sep.as_str();
        let body_idx = if own && state_line == f.first {
            None
        } else {
            Some(f.first - 1)
        };
        if let Some(bidx) = body_idx
            && let Some(at) = find_bytes(lines[bidx].as_bytes(), sep.as_bytes(), 0)
        {
            let line = lines[bidx];
            let mut q_slice = &line[..at];
            let q_trimmed = trim(q_slice);
            if let Some(after_hash) = q_trimmed.strip_prefix('#') {
                let end = after_hash
                    .as_bytes()
                    .iter()
                    .position(|&b| is_lua_space(b) || b == b'#')
                    .unwrap_or(after_hash.len());
                let lead = &after_hash[..end];
                if !lead.is_empty() {
                    let lead_lower = lower(lead);
                    if is_card_tag(st, &lead_lower) {
                        if !folder_deck {
                            decks = Rc::new(vec![lead_lower]);
                        }
                        let rest = &after_hash[end..];
                        let rest_start = rest
                            .as_bytes()
                            .iter()
                            .position(|&b| !is_lua_space(b))
                            .unwrap_or(rest.len());
                        q_slice = &rest[rest_start..];
                    }
                }
            }
            let question = clean_single_line(st, q_slice);
            let ans_start = at + sep.len();
            // If the comment sits at the end of this line with nothing after it, slice it off directly.
            let ans_raw = &line[ans_start..];
            let answer = if state_line == bidx + 1
                && let Some((cs, ce)) = found_span
                && cs >= ans_start
                && ce == line.len()
            {
                let mut before = &line[ans_start..cs];
                if let Some(stripped) = before.strip_suffix(' ') {
                    before = stripped;
                }
                clean_single_line(st, before)
            } else {
                clean_single_line(st, ans_raw)
            };

            let mut key_hash = fnv1a32_update(fnv1a32(path), b"\n");
            if state_line == bidx + 1
                && let Some((cs, ce)) = found_span
            {
                let mut before = &line[..cs];
                if let Some(stripped) = before.strip_suffix(' ') {
                    before = stripped;
                }
                key_hash = fnv1a32_update(key_hash, before.as_bytes());
                key_hash = fnv1a32_update(key_hash, &line.as_bytes()[ce..]);
            } else {
                key_hash = fnv1a32_update(key_hash, line.as_bytes());
            }
            key_hash = fnv1a32_update(key_hash, b"\n");

            if f.kind == "basic" {
                if out.len() >= MAX_CARDS || trim(&question).is_empty() {
                    return;
                }
                let memory = segments
                    .first()
                    .and_then(|seg| parse_segment(st, seg))
                    .unwrap_or_default();
                let id = hex_rc(fnv1a32_usize(key_hash, 1));
                out.push(Rc::new(Card {
                    id: id.clone(),
                    base_id: id,
                    key_hash,
                    kind: f.kind,
                    sibling: 1,
                    siblings: 1,
                    question,
                    answer,
                    context: context.clone(),
                    page: page.clone(),
                    path: path.clone(),
                    line: f.first,
                    last_line: f.last,
                    decks,
                    folder_deck,
                    folder: folder.clone(),
                    memory,
                    state_ref: String::new(),
                    state_text: lines[state_line - 1].to_string(),
                    state_line,
                    state_own: own,
                    segments,
                    logseq: false,
                    block_ref: None,
                    props: None,
                    occlusion: None,
                }));
                return;
            }

            let sides = [(question.clone(), answer.clone()), (answer, question)];
            for (idx, (q, a)) in sides.into_iter().enumerate() {
                if out.len() >= MAX_CARDS {
                    return;
                }
                if trim(&q).is_empty() {
                    continue;
                }
                let k = idx + 1;
                let memory = segments
                    .get(idx)
                    .and_then(|seg| parse_segment(st, seg))
                    .unwrap_or_default();
                let id = hex_rc(fnv1a32_usize(key_hash, k));
                out.push(Rc::new(Card {
                    id: id.clone(),
                    base_id: id,
                    key_hash,
                    kind: f.kind,
                    sibling: k,
                    siblings: 2,
                    question: q,
                    answer: a,
                    context: context.clone(),
                    page: page.clone(),
                    path: path.clone(),
                    line: f.first,
                    last_line: f.last,
                    decks: decks.clone(),
                    folder_deck,
                    folder: folder.clone(),
                    memory,
                    state_ref: String::new(),
                    state_text: lines[state_line - 1].to_string(),
                    state_line,
                    state_own: own,
                    segments: segments.clone(),
                    logseq: false,
                    block_ref: None,
                    props: None,
                    occlusion: None,
                }));
            }
            return;
        }
    }

    let texts = &lines[f.first - 1..last_clamped];
    let mut body: Vec<String> = Vec::with_capacity(texts.len());
    for (idx, t) in texts.iter().enumerate() {
        if !(own && f.first + idx == state_line) {
            body.push((*t).to_string());
        }
    }

    let mut sides: Vec<(String, String)> = Vec::new();
    let mut occlusions: Vec<Rc<CardOcclusion>> = Vec::new();
    if f.kind == "occlusion" {
        let in_card: Vec<usize> = (f.first..=last_clamped)
            .filter(|&i| !(own && i == state_line))
            .collect();
        if let Some((image_line, image)) = in_card
            .iter()
            .find_map(|&i| image_of_line(lines[i - 1]).map(|img| (i, img)))
        {
            let masks: Vec<Mask> = in_card
                .iter()
                .filter(|&&i| i > image_line)
                .filter_map(|&i| mask_of_line(lines[i - 1]))
                .collect();
            let mut caption: Vec<String> = in_card
                .iter()
                .filter(|&&i| i != image_line && mask_of_line(lines[i - 1]).is_none())
                .map(|&i| lines[i - 1].to_string())
                .collect();
            if let Some(first) = caption.first()
                && let Some(lead) = trim(first).strip_prefix('#')
            {
                let end = lead
                    .as_bytes()
                    .iter()
                    .position(|&b| is_lua_space(b) || b == b'#')
                    .unwrap_or(lead.len());
                let tag = lower(&lead[..end]);
                if !tag.is_empty() && is_card_tag(st, &tag) {
                    if !folder_deck {
                        decks = Rc::new(vec![tag]);
                    }
                    caption[0] = trim(&lead[end..]).to_string();
                }
            }
            let caption = clean_side(st, &caption);
            let picture = trim(lines[image_line - 1]).to_string();
            let region = crate::i18n::ui().occlusion_region;
            for group in occlusion_groups(&masks) {
                let of_group: Vec<&Mask> = masks.iter().filter(|m| m.group == group).collect();
                let labels: Vec<&str> = of_group
                    .iter()
                    .filter(|m| !m.label.is_empty())
                    .map(|m| m.label.as_str())
                    .collect();
                let hints: Vec<&str> = of_group
                    .iter()
                    .filter(|m| !m.hint.is_empty())
                    .map(|m| m.hint.as_str())
                    .collect();
                let mut q = String::new();
                if !caption.is_empty() {
                    q.push_str(&caption);
                    q.push_str("\n\n");
                }
                q.push_str(&picture);
                q.push_str(&format!("\n\n*{region} {group}*"));
                if !hints.is_empty() {
                    q.push_str(&format!(" ({})", hints.join(", ")));
                }
                let a = if labels.is_empty() {
                    format!("{region} {group}")
                } else {
                    labels.join(", ")
                };
                sides.push((q, a));
                occlusions.push(Rc::new(CardOcclusion {
                    image: image.clone(),
                    image_line: image_line - 1,
                    group,
                    masks: masks.clone(),
                    caption: caption.clone(),
                }));
            }
        }
    } else if f.kind == "multiline" || f.kind == "multireversed" {
        let mark = if f.kind == "multireversed" {
            st.multi_rev.as_str()
        } else {
            st.multi.as_str()
        };
        let split_idx = body
            .iter()
            .position(|t| trim(t) == mark)
            .unwrap_or(body.len().saturating_sub(1));
        let qs: Vec<String> = body[..split_idx].to_vec();
        let as_: Vec<String> = if split_idx + 1 < body.len() {
            body[split_idx + 1..].to_vec()
        } else {
            Vec::new()
        };
        let question = clean_side(st, &qs);
        let answer = clean_side(st, &as_);
        sides.push((question.clone(), answer.clone()));
        if f.kind == "multireversed" {
            sides.push((answer, question));
        }
    } else if f.kind == "cloze" {
        let mut all = Vec::new();
        let mut numbered = false;
        for t in &body {
            for d in deletions_of(st, t) {
                numbered = numbered || d.number > 0;
                all.push(d);
            }
        }
        if numbered {
            let top = all.iter().map(|d| d.number).max().unwrap_or(0).min(100);
            for k in 1..=top {
                let q = clean_side(st, &cloze_side(st, &body, |d, _| d.number == k, false));
                let a = clean_side(st, &cloze_side(st, &body, |d, _| d.number == k, true));
                sides.push((q, a));
            }
        } else {
            let count = all.len().min(100);
            for k in 1..=count {
                let q = clean_side(st, &cloze_side(st, &body, |_, ord| ord == k, false));
                let a = clean_side(st, &cloze_side(st, &body, |_, ord| ord == k, true));
                sides.push((q, a));
            }
        }
    }

    let joined = body.join("\n");
    let body_clean = if comment_span(&joined).is_some() {
        without_comment(&joined)
    } else {
        joined
    };
    let key_hash = fnv1a32_update(
        fnv1a32_update(fnv1a32_update(fnv1a32(path), b"\n"), body_clean.as_bytes()),
        b"\n",
    );
    let total_siblings = sides.len();

    for (idx, (q, a)) in sides.into_iter().enumerate() {
        if out.len() >= MAX_CARDS {
            return;
        }
        let k = idx + 1;
        if trim(&q).is_empty() || (f.kind == "cloze" && q == a) {
            continue;
        }
        let memory = segments
            .get(idx)
            .and_then(|seg| parse_segment(st, seg))
            .unwrap_or_default();
        let id = hex_rc(fnv1a32_usize(key_hash, k));
        out.push(Rc::new(Card {
            id: id.clone(),
            base_id: id,
            key_hash,
            kind: f.kind,
            sibling: k,
            siblings: total_siblings,
            question: q,
            answer: a,
            context: context.clone(),
            page: page.clone(),
            path: path.clone(),
            line: f.first,
            last_line: f.last,
            decks: decks.clone(),
            folder_deck,
            folder: folder.clone(),
            memory,
            state_ref: String::new(),
            state_text: lines[state_line - 1].to_string(),
            state_line,
            state_own: own,
            segments: segments.clone(),
            logseq: false,
            block_ref: None,
            props: None,
            occlusion: occlusions.get(idx).cloned(),
        }));
    }
}

/// Renders Logseq `{{cloze answer \\ cue}}` spans.
pub fn logseq_clozes(text: &str, answer_side: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    while let Some(rel) = text[at..].find("{{cloze") {
        let start = at + rel;
        let after_kw = start + 7;
        let rest_bytes = text.as_bytes();
        // Must have >= 1 ASCII whitespace after "{{cloze"
        if after_kw >= rest_bytes.len() || !is_lua_space(rest_bytes[after_kw]) {
            out.push_str(&text[at..after_kw]);
            at = after_kw;
            continue;
        }
        let mut inner_start = after_kw;
        while inner_start < rest_bytes.len() && is_lua_space(rest_bytes[inner_start]) {
            inner_start += 1;
        }
        let Some(close_rel) = text[inner_start..].find("}}") else {
            break;
        };
        let close = inner_start + close_rel;
        out.push_str(&text[at..start]);
        let inner = &text[inner_start..close];
        let (answer, cue) = match inner.rfind("\\\\") {
            Some(pos) => (&inner[..pos], Some(&inner[pos + 2..])),
            None => (inner, None),
        };
        if answer_side {
            out.push_str("==");
            out.push_str(trim(answer));
            out.push_str("==");
        } else if let Some(c) = cue
            && !trim(c).is_empty()
        {
            out.push_str("**(");
            out.push_str(trim(c));
            out.push_str(")**");
        } else {
            out.push_str("**[…]**");
        }
        at = close + 2;
    }
    out.push_str(&text[at..]);
    out
}

pub fn indent_of(text: &str) -> usize {
    let mut width = 0;
    for &b in text.as_bytes() {
        if b == b' ' {
            width += 1;
        } else if b == b'\t' {
            width += 4;
        } else {
            break;
        }
    }
    width
}

pub fn is_bullet_line(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() && is_lua_space(b[i]) {
        i += 1;
    }
    i + 1 < b.len() && matches!(b[i], b'-' | b'*' | b'+') && is_lua_space(b[i + 1])
}

/// Strips trailing ` #tag ` tokens from the end of a Logseq card block's first line.
pub fn strip_trailing_tags(line: &str) -> String {
    let mut cur = line;
    loop {
        let trimmed = trim_end(cur);
        let bytes = trimmed.as_bytes();
        // Walk backwards over non-space, non-'#' bytes
        let mut tag_start = bytes.len();
        while tag_start > 0 && !is_lua_space(bytes[tag_start - 1]) && bytes[tag_start - 1] != b'#' {
            tag_start -= 1;
        }
        if tag_start == bytes.len() || tag_start == 0 || bytes[tag_start - 1] != b'#' {
            return cur.to_string();
        }
        let hash_pos = tag_start - 1;
        if hash_pos == 0 || !is_lua_space(bytes[hash_pos - 1]) {
            return cur.to_string();
        }
        let mut ws_start = hash_pos;
        while ws_start > 0 && is_lua_space(bytes[ws_start - 1]) {
            ws_start -= 1;
        }
        cur = &trimmed[..ws_start];
    }
}

pub fn is_log_page(path: &str) -> bool {
    for w in [&WRITTEN_PL, &WRITTEN_EN] {
        let prefix = format!("{}/{}", w.log_folder, w.log_page_prefix);
        if path.starts_with(&prefix) && folder_of(path) == w.log_folder {
            return true;
        }
    }
    false
}

pub fn tag_in(tags: &[String], tag: &str) -> bool {
    let t = lower(tag.strip_prefix('#').unwrap_or(tag));
    for x in tags {
        if t == *x
            || (t.len() > x.len() && t.starts_with(x.as_str()) && t.as_bytes()[x.len()] == b'/')
        {
            return true;
        }
    }
    false
}

/// Glob matcher: `**` matches any chars (including `/`), `*` matches any chars except `/`,
/// `?` matches a single char other than `/`.
pub fn glob_matches(glob: &str, text: &str) -> bool {
    #[derive(Clone, Copy)]
    enum Tok {
        DoubleStar,
        Star,
        Quest,
        Lit(char),
    }
    let mut toks = Vec::new();
    let chars: Vec<char> = glob.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '*' {
            if i + 1 < chars.len() && chars[i + 1] == '*' {
                toks.push(Tok::DoubleStar);
                i += 2;
            } else {
                toks.push(Tok::Star);
                i += 1;
            }
        } else if chars[i] == '?' {
            toks.push(Tok::Quest);
            i += 1;
        } else {
            toks.push(Tok::Lit(chars[i]));
            i += 1;
        }
    }
    let tc: Vec<char> = text.chars().collect();
    let n = toks.len();
    let m = tc.len();
    let mut dp = vec![false; m + 1];
    dp[0] = true;
    for tok in toks.iter().take(n) {
        let mut next = vec![false; m + 1];
        match *tok {
            Tok::DoubleStar => {
                let mut any = false;
                for j in 0..=m {
                    any = any || dp[j];
                    next[j] = any;
                }
            }
            Tok::Star => {
                for j in 0..=m {
                    if dp[j] {
                        next[j] = true;
                        let mut k = j;
                        while k < m && tc[k] != '/' {
                            k += 1;
                            next[k] = true;
                        }
                    }
                }
            }
            Tok::Quest => {
                for j in 0..m {
                    if dp[j] && tc[j] != '/' {
                        next[j + 1] = true;
                    }
                }
            }
            Tok::Lit(c) => {
                for j in 0..m {
                    if dp[j] && tc[j] == c {
                        next[j + 1] = true;
                    }
                }
            }
        }
        dp = next;
    }
    dp[m]
}

pub fn in_folders(folders: &[String], path: &str) -> bool {
    for f in folders {
        if path.starts_with(f.as_str()) || glob_matches(f, path) {
            return true;
        }
    }
    false
}

// ---- Whole-note review frontmatter parsing -----------------------------------------------------

/// Returns 1-based inclusive `(first, last)` lines of YAML frontmatter (`---` up to `---` or `...`).
pub fn front_of(texts: &[String]) -> Option<(usize, usize)> {
    let first = texts.first()?;
    if !matches_dash_line(first, "---") {
        return None;
    }
    for (idx, line) in texts.iter().enumerate().skip(1) {
        if matches_dash_line(line, "---") || matches_dash_line(line, "...") {
            return Some((1, idx + 1));
        }
    }
    None
}

fn matches_dash_line(line: &str, marker: &str) -> bool {
    let Some(rest) = line.strip_prefix(marker) else {
        return false;
    };
    rest.as_bytes().iter().all(|&b| is_lua_space(b))
}

pub fn parts_of(text: &str, key: &str) -> Option<Part> {
    let rest = text.strip_prefix(key)?;
    let rb = rest.as_bytes();
    let mut gap_end = 0;
    while gap_end < rb.len() && (rb[gap_end] == b' ' || rb[gap_end] == b'\t') {
        gap_end += 1;
    }
    if gap_end >= rb.len() || rb[gap_end] != b':' {
        return None;
    }
    let gap = &rest[..gap_end];
    let after = &rest[gap_end + 1..];
    let ab = after.as_bytes();
    let mut lead_end = 0;
    while lead_end < ab.len() && (ab[lead_end] == b' ' || ab[lead_end] == b'\t') {
        lead_end += 1;
    }
    let lead = &after[..lead_end];
    let body = &after[lead_end..];
    let head = format!("{key}{gap}:{lead}");

    if let Some(first_byte) = body.as_bytes().first().copied()
        && (first_byte == b'"' || first_byte == b'\'')
        && let Some(close_rel) = body[1..].find(first_byte as char)
    {
        let close = 1 + close_rel;
        return Some(Part {
            head,
            quote: (first_byte as char).to_string(),
            value: body[1..close].to_string(),
            tail: body[close + 1..].to_string(),
        });
    }

    // Match ^(.-)(%s+#.*)$ else ^(.-)(%s*)$
    let bb = body.as_bytes();
    let mut comment_split = None;
    let mut i = 0;
    while i < bb.len() {
        if is_lua_space(bb[i]) {
            let ws_start = i;
            while i < bb.len() && is_lua_space(bb[i]) {
                i += 1;
            }
            if i < bb.len() && bb[i] == b'#' {
                comment_split = Some(ws_start);
                break;
            }
        } else {
            i += 1;
        }
    }
    let (value, tail) = if let Some(pos) = comment_split {
        (&body[..pos], &body[pos..])
    } else {
        let end = trim_end(body).len();
        (&body[..end], &body[end..])
    };
    Some(Part {
        head,
        quote: String::new(),
        value: value.to_string(),
        tail: tail.to_string(),
    })
}

fn month_abbr(m: &str) -> Option<i64> {
    match m {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

/// Parses YYYY-MM-DD, DD-MM-YYYY, or `"ddd MMM DD YYYY"`.
pub fn note_day(text: &str) -> Option<i64> {
    if let Some(iso) = day_of(text) {
        return Some(iso);
    }
    // ^(\d{1,2})-(\d{1,2})-(\d{4})
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() && i < 2 && b[i].is_ascii_digit() {
        i += 1;
    }
    if i >= 1 && i < b.len() && b[i] == b'-' {
        let d: i64 = text[..i].parse().ok()?;
        let m_start = i + 1;
        let mut j = m_start;
        while j < b.len() && j - m_start < 2 && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > m_start && j < b.len() && b[j] == b'-' && j + 5 <= b.len() {
            let m: i64 = text[m_start..j].parse().ok()?;
            let y_slice = &text[j + 1..j + 5];
            if y_slice.bytes().all(|c| c.is_ascii_digit()) {
                let y: i64 = y_slice.parse().ok()?;
                return valid_day(y, m, d);
            }
        }
    }
    // ^[A-Za-z]+ ([A-Za-z]{3}) (\d{1,2}) (\d{4})
    let mut p = 0;
    while p < b.len() && b[p].is_ascii_alphabetic() {
        p += 1;
    }
    if p >= 1 && p + 5 < b.len() && b[p] == b' ' {
        let mon_start = p + 1;
        if b[mon_start..mon_start + 3]
            .iter()
            .all(u8::is_ascii_alphabetic)
            && b[mon_start + 3] == b' '
        {
            let mon = month_abbr(&text[mon_start..mon_start + 3].to_ascii_lowercase())?;
            let d_start = mon_start + 4;
            let mut d_end = d_start;
            while d_end < b.len() && d_end - d_start < 2 && b[d_end].is_ascii_digit() {
                d_end += 1;
            }
            if d_end > d_start && d_end + 5 <= b.len() && b[d_end] == b' ' {
                let d: i64 = text[d_start..d_end].parse().ok()?;
                let y_slice = &text[d_end + 1..d_end + 5];
                if y_slice.bytes().all(|c| c.is_ascii_digit()) {
                    let y: i64 = y_slice.parse().ok()?;
                    return valid_day(y, mon, d);
                }
            }
        }
    }
    None
}

/// JavaScript `parseFloat`-style prefix float parser.
pub fn float_of(text: &str) -> Option<f64> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() && is_lua_space(b[i]) {
        i += 1;
    }
    let start = i;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let digits_before = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let has_before = i > digits_before;
    let mut has_after = false;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let digits_after = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        has_after = i > digits_after;
    }
    if !has_before && !has_after {
        return None;
    }
    text[start..i].parse::<f64>().ok().filter(|x| x.is_finite())
}

pub fn state_of(texts: &[String]) -> (Option<NoteState>, String) {
    let Some((first, last)) = front_of(texts) else {
        return (None, String::new());
    };
    let mut found: HashMap<&str, Part> = HashMap::new();
    let mut signature = Vec::new();
    for line in &texts[first..last - 1] {
        for &key in &NOTE_KEYS {
            if !found.contains_key(key)
                && let Some(p) = parts_of(line, key)
            {
                found.insert(key, p);
                signature.push(line.as_str());
            }
        }
    }
    let sig = signature.join("\n");
    let (Some(due), Some(interval), Some(ease)) = (
        found.get("sr-due"),
        found.get("sr-interval"),
        found.get("sr-ease"),
    ) else {
        return (None, sig);
    };
    let Some(day) = note_day(&due.value) else {
        return (None, sig);
    };
    let (Some(ivl), Some(ez)) = (float_of(&interval.value), float_of(&ease.value)) else {
        return (None, sig);
    };
    if ivl == 0.0 || ez == 0.0 {
        return (None, sig);
    }
    (
        Some(NoteState {
            due: day,
            interval: ivl,
            ease: ez,
        }),
        sig,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsrs::FsrsWeights;

    fn test_settings() -> Settings {
        Settings {
            tags: vec!["flashcards".into(), "fiszki".into()],
            new_per_day: 20,
            retention: 0.9,
            max_interval: 36500,
            learning: vec![1.0, 10.0],
            relearning: vec![10.0],
            fuzz: false,
            type_answer: false,
            clozes_as_inputs: false,
            inline: vec![
                InlineSep {
                    sep: ":::".into(),
                    kind: "reversed",
                },
                InlineSep {
                    sep: "::".into(),
                    kind: "basic",
                },
            ],
            multi: "?".into(),
            multi_rev: "??".into(),
            end_marker: String::new(),
            cloze_highlights: true,
            cloze_bold: false,
            cloze_curly: false,
            cloze_patterns: Vec::new(),
            folders_as_decks: false,
            parse_key: String::new(),
            review_tags: vec!["review".into()],
            tags_to_ignore: Vec::new(),
            note_tags_to_ignore: Vec::new(),
            folders_to_ignore: Vec::new(),
            open_random_note: false,
            base_ease: 250,
            easy_bonus: 1.3,
            lapses_interval_change: 0.5,
            max_note_interval: 36525,
            load_balance: true,
            weights: FsrsWeights::default(),
            tracked: None,
        }
    }

    #[test]
    fn find_cards_ignores_inline_code_fences_comments_math_and_splits_at_headings() {
        let st = test_settings();
        let content = "\
# Hiszpański

Słówka na pierwszy tydzień. Każdy wiersz z `::` to fiszka — otwórz **Fiszki** na pasku bocznym, żeby się ich uczyć. Wiersz `:::` działa w obie strony, a pytanie z wierszem `?` i odpowiedzią pod nim to fiszka z kilku wierszy.
Tekst <!-- ukryte::komentarz --> oraz $f :: A \\to B$ i $x == y$ nie tworzą fiszek.

```rust
let x = std::mem::size_of::<u8>();
pytanie::odpowiedź
```

$$
g :: X \\to Y
?
odpowiedź
$$

## Zwierzęta
el perro::pies <!--SR:!2026-12-10,4,250-->
el gato::kot <!--SR:!2026-12-11,6,260-->
la tortuga:::żółw
el caballo::koń

## Zwroty
¿Cómo estás?
?
Jak się masz? — odpowiedz: *Estoy bien, gracias.*

Hiszpańskie ==ser== to „być” na stałe, a ==estar== — „być” chwilowo.

## Liczby
#fiszki/hiszpański/liczby

uno::jeden
dos::dwa
tres::trzy
";
        let lines = split_content_lines(content);
        let found = find_cards(&st, &lines, 1, &HashSet::new());
        let kinds: Vec<&str> = found.iter().map(|f| f.kind).collect();
        assert_eq!(
            kinds,
            vec![
                "basic",
                "basic",
                "reversed",
                "basic",
                "multiline",
                "cloze",
                "basic",
                "basic",
                "basic",
            ]
        );
        // Multiline card starts at `¿Cómo estás?`, not `## Zwroty`.
        assert_eq!(lines[found[4].first - 1], "¿Cómo estás?");
        // Cloze line has 2 deletions (`ser`, `estar`).
        let cloze_line = lines[found[5].first - 1];
        let ds = deletions_of(&st, cloze_line);
        let answers: Vec<&str> = ds.iter().map(|d| d.answer.as_str()).collect();
        assert_eq!(answers, vec!["ser", "estar"]);
    }

    fn parse_cards_from(
        st: &Settings,
        content: &str,
        page: &str,
        path: &str,
        decks: Vec<String>,
        folder_deck: bool,
    ) -> Vec<Rc<Card>> {
        let lines = split_content_lines(content);
        let found = find_cards(st, &lines, 1, &HashSet::new());
        let page_rc: Rc<str> = Rc::from(page);
        let path_rc: Rc<str> = Rc::from(path);
        let folder_rc: Rc<str> = Rc::from(folder_of(path));
        let decks_rc = Rc::new(decks);
        let ctx_rc: Rc<str> = Rc::from(page);
        let mut out = Vec::new();
        for f in &found {
            cards_of_found(
                st,
                &page_rc,
                &path_rc,
                &folder_rc,
                &lines,
                f,
                decks_rc.clone(),
                folder_deck,
                &ctx_rc,
                &mut out,
            );
        }
        out
    }

    #[test]
    fn split_content_lines_handles_line_endings_bom_empty_and_polish_utf8() {
        assert_eq!(split_content_lines(""), vec![""]);
        assert_eq!(split_content_lines("\u{FEFF}Zażółć"), vec!["Zażółć"]);
        assert_eq!(
            split_content_lines("\u{FEFF}ąćę\r\nłńó\rśźż\n"),
            vec!["ąćę", "łńó", "śźż"]
        );
        assert_eq!(
            split_content_lines("pierwsza\n\ntrzecia"),
            vec!["pierwsza", "", "trzecia"]
        );
        // Trailing blank line before final EOL is preserved; only the empty tail after final EOL is dropped.
        assert_eq!(split_content_lines("a\n\n"), vec!["a", ""]);
    }

    #[test]
    fn single_line_basic_and_bidirectional_cards_handle_polish_tags_comments_and_malformed() {
        let st = test_settings();
        let content = "\
- Zażółć gęślą jaźń::ĄĆĘŁŃÓŚŹŻ <!--SR:!2026-12-20,5,260-->
- [x] Przód:::Tył ^blok-123
#fiszki/język/polski Świt::Poranek #fiszki
<!--SR:!2026-12-21,3,250-->
::brak pytania
Samo pytanie::
Tylko::tekst
<!--SR:!2026-12-22,7,270-->
";
        let cards = parse_cards_from(
            &st,
            content,
            "Słówka",
            "Nauka/Słówka.md",
            vec!["fiszki".into()],
            false,
        );
        // Expected cards:
        // 1. Zażółć gęślą jaźń -> ĄĆĘŁŃÓŚŹŻ (basic, scheduled)
        // 2-3. Przód <-> Tył (reversed -> 2 siblings, block id stripped)
        // 4. Świt -> Poranek (basic, deck overridden by leading #fiszki/język/polski, next-line SR comment)
        // (`::brak pytania` is skipped because question is empty!)
        // 5. Samo pytanie -> "" (basic, empty answer allowed)
        // 6. Tylko -> tekst (basic, next-line SR comment)
        assert_eq!(cards.len(), 6);

        assert_eq!(cards[0].kind, "basic");
        assert_eq!(cards[0].question, "Zażółć gęślą jaźń");
        assert_eq!(cards[0].answer, "ĄĆĘŁŃÓŚŹŻ");
        assert_eq!(cards[0].memory.state, 2);
        assert_eq!(cards[0].memory.ivl, 5);
        assert!(!cards[0].state_own);
        assert_eq!(cards[0].folder.as_ref(), "Nauka");

        assert_eq!(cards[1].kind, "reversed");
        assert_eq!(cards[1].sibling, 1);
        assert_eq!(cards[1].siblings, 2);
        assert_eq!(cards[1].question, "Przód");
        assert_eq!(cards[1].answer, "Tył");
        assert_eq!(cards[2].kind, "reversed");
        assert_eq!(cards[2].sibling, 2);
        assert_eq!(cards[2].question, "Tył");
        assert_eq!(cards[2].answer, "Przód");
        assert_ne!(cards[1].id, cards[2].id);

        assert_eq!(cards[3].question, "Świt");
        assert_eq!(cards[3].answer, "Poranek");
        assert_eq!(*cards[3].decks, vec!["fiszki/język/polski".to_string()]);
        assert!(cards[3].state_own);
        assert_eq!(cards[3].memory.ivl, 3);

        assert_eq!(cards[4].question, "Samo pytanie");
        assert_eq!(cards[4].answer, "");

        assert_eq!(cards[5].question, "Tylko");
        assert_eq!(cards[5].answer, "tekst");
        assert!(cards[5].state_own);
        assert_eq!(cards[5].memory.ivl, 7);
    }

    #[test]
    fn single_line_folder_deck_is_not_overridden_by_inline_leading_tag() {
        let st = test_settings();
        let cards = parse_cards_from(
            &st,
            "#fiszki/inna Pytanie::Odpowiedź\n",
            "Notatka",
            "Folder/Notatka.md",
            vec!["folder".into()],
            true,
        );
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].question, "Pytanie");
        assert_eq!(*cards[0].decks, vec!["folder".to_string()]);
        assert!(cards[0].folder_deck);
    }

    #[test]
    fn multiline_and_multireversed_cards_support_end_marker_fences_and_skip_lines() {
        let mut st = test_settings();
        st.end_marker = "---".into();
        let content = "\
Pytanie wielolinijkowe
z akapitem po pustym wierszu?
?
Pierwsza linia odpowiedzi

```python
# separator wewnątrz kodu nie kończy fiszki
?
```
Druga linia: ąćęłńóśźż
---
Strona A (dwukierunkowa)
??
Strona B (odwrócona)
---
Samotny znak zapytania na początku bloku nie robi fiszki:
";
        let cards = parse_cards_from(
            &st,
            content,
            "Test",
            "Test.md",
            vec!["fiszki".into()],
            false,
        );
        assert_eq!(cards.len(), 3);

        assert_eq!(cards[0].kind, "multiline");
        assert_eq!(
            cards[0].question,
            "Pytanie wielolinijkowe\nz akapitem po pustym wierszu?"
        );
        assert!(cards[0].answer.contains("Pierwsza linia odpowiedzi"));
        assert!(cards[0].answer.contains("```python"));
        assert!(cards[0].answer.contains("Druga linia: ąćęłńóśźż"));

        assert_eq!(cards[1].kind, "multireversed");
        assert_eq!(cards[1].question, "Strona A (dwukierunkowa)");
        assert_eq!(cards[1].answer, "Strona B (odwrócona)");
        assert_eq!(cards[2].kind, "multireversed");
        assert_eq!(cards[2].question, "Strona B (odwrócona)");
        assert_eq!(cards[2].answer, "Strona A (dwukierunkowa)");

        // `?` alone on the first line of a block (count == 1) is malformed and must not emit a card.
        let orphan_sep =
            split_content_lines("?\nOdpowiedź bez pytania\n\n??\nRównież bez pytania\n");
        let found_orphan = find_cards(&st, &orphan_sep, 1, &HashSet::new());
        assert!(found_orphan.is_empty());

        // Skipped line indices split cards and omit skipped lines.
        let mut skip = HashSet::new();
        skip.insert(2);
        let skip_lines = split_content_lines("a::1\nb::2\nc::3\n");
        let found_skip = find_cards(&st, &skip_lines, 1, &skip);
        assert_eq!(found_skip.len(), 2);
        assert_eq!(found_skip[0].first, 1);
        assert_eq!(found_skip[1].first, 3);
    }

    #[test]
    fn cloze_deletions_handle_highlights_bold_curly_anki_numbered_custom_and_malformed() {
        let mut st = test_settings();
        st.cloze_highlights = true;
        st.cloze_bold = true;
        st.cloze_curly = true;
        st.cloze_patterns = vec![crate::settings::ClozePattern {
            open: "[(".into(),
            close: ")]".into(),
        }];

        // Anki numbered clozes with hints, uppercase C, Polish diacritics, and grouped numbers.
        let anki_line = "Stolicą Polski jest {{c1::Warszawa::miasto nad Wisłą}}, a rzeką {{C1::Wisła}} oraz {{c2::Odra}}.";
        let ds = deletions_of(&st, anki_line);
        assert_eq!(ds.len(), 3);
        assert_eq!(ds[0].number, 1);
        assert_eq!(ds[0].answer, "Warszawa");
        assert_eq!(ds[0].hint.as_deref(), Some("miasto nad Wisłą"));
        assert_eq!(ds[1].number, 1);
        assert_eq!(ds[1].answer, "Wisła");
        assert_eq!(ds[1].hint, None);
        assert_eq!(ds[2].number, 2);
        assert_eq!(ds[2].answer, "Odra");

        // `cards_of_found` groups both c1 deletions into sibling 1 and c2 into sibling 2.
        let anki_cards = parse_cards_from(
            &st,
            anki_line,
            "Geografia",
            "Geo.md",
            vec!["fiszki".into()],
            false,
        );
        assert_eq!(anki_cards.len(), 2);
        assert_eq!(anki_cards[0].kind, "cloze");
        assert_eq!(
            anki_cards[0].question,
            "Stolicą Polski jest **[miasto nad Wisłą]**, a rzeką **[…]** oraz Odra."
        );
        assert_eq!(
            anki_cards[0].answer,
            "Stolicą Polski jest ==Warszawa==, a rzeką ==Wisła== oraz Odra."
        );
        assert_eq!(
            anki_cards[1].question,
            "Stolicą Polski jest Warszawa, a rzeką Wisła oraz **[…]**."
        );
        assert_eq!(
            anki_cards[1].answer,
            "Stolicą Polski jest Warszawa, a rzeką Wisła oraz ==Odra==."
        );

        // Highlights with numbered syntax `1;;ans;;hint`, bold, curly, and custom pattern.
        let mixed = "==1;;żółć;;podpowiedź== **gęślą** {{jaźń}} [(ćma)]";
        let ds_mixed = deletions_of(&st, mixed);
        assert_eq!(ds_mixed.len(), 4);
        assert_eq!(ds_mixed[0].answer, "żółć");
        assert_eq!(ds_mixed[0].number, 1);
        assert_eq!(ds_mixed[0].hint.as_deref(), Some("podpowiedź"));
        assert_eq!(ds_mixed[1].answer, "gęślą");
        assert_eq!(ds_mixed[2].answer, "jaźń");
        assert_eq!(ds_mixed[3].answer, "ćma");

        // Logseq `{{cloze ...}}` must NOT be captured as an Obsidian curly cloze.
        let logseq_only = "To jest {{cloze ukryta odpowiedź}} w Logseq.";
        assert!(deletions_of(&st, logseq_only).is_empty());

        // Unclosed delimiters produce no deletions.
        assert!(deletions_of(&st, "Niedomknięte ==brak i {{c1::brak").is_empty());

        // Whitespace-only deletions and spans inside inline code/comments/math are ignored.
        let ignored =
            "`==w kodzie==` <!-- ==komentarz== --> %% ==obs== %% $==matma==$ ==   == {{c1::   }}";
        assert!(deletions_of(&st, ignored).is_empty());

        // Overlapping spans keep the earlier span only (`==...==` starts before `**...**`).
        let overlap = "==zewnętrzny **wewnętrzny** koniec==";
        let ds_overlap = deletions_of(&st, overlap);
        assert_eq!(ds_overlap.len(), 1);
        assert_eq!(ds_overlap[0].answer, "zewnętrzny **wewnętrzny** koniec");

        // Currency amounts like `$100` must not swallow subsequent clozes as math.
        let currency = "Koszt to $100 za ==książkę== lub $200 za ==słownik==.";
        let ds_curr = deletions_of(&st, currency);
        let curr_answers: Vec<&str> = ds_curr.iter().map(|d| d.answer.as_str()).collect();
        assert_eq!(curr_answers, vec!["książkę", "słownik"]);
    }

    #[test]
    fn inline_code_multi_backticks_and_escaped_dollars_do_not_create_false_cards() {
        let st = test_settings();
        let content = "\
Kod z podwójnym backtickiem ``foo `::` bar`` nie tworzy fiszki.
Ucieknięty dolar \\$nie jest matmą::prawdziwa fiszka
Obsidian %% ukryta::fiszka %% bez karty.
~~~md
wewnątrz tyld::nie jest fiszką
~~~
";
        let lines = split_content_lines(content);
        let found = find_cards(&st, &lines, 1, &HashSet::new());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, "basic");
        assert_eq!(found[0].first, 2);
        assert!(in_code("przed `a::b` po", 8));
        assert!(!in_code("przed `a::b` po", 1));
        assert!(!in_code("jeden `niezamknięty::separator", 10));
    }

    #[test]
    fn picture_occlusion_cards_group_masks_labels_hints_and_polish_captions() {
        let st = test_settings();
        let content = "\
#fiszki/anatomia Budowa serca — żółć
![[Serce.png|400]]
%%occlusion 1 10 20 30 15;;Komora lewa;;główna pompa%%
%%occlusion 1 40 20 20 15;;Aorta;;tętnica główna%%
%%occlusion 2 50 60 25 10%%
";
        let cards = parse_cards_from(
            &st,
            content,
            "Anatomia",
            "Medycyna/Anatomia.md",
            vec!["fiszki".into()],
            false,
        );
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].kind, "occlusion");
        assert_eq!(*cards[0].decks, vec!["fiszki/anatomia".to_string()]);
        assert!(cards[0].question.contains("Budowa serca — żółć"));
        assert!(cards[0].question.contains("![[Serce.png|400]]"));
        assert!(cards[0].question.contains("(główna pompa, tętnica główna)"));
        assert_eq!(cards[0].answer, "Komora lewa, Aorta");
        let occ0 = cards[0].occlusion.as_ref().expect("occlusion metadata");
        assert_eq!(occ0.image, "Serce.png");
        assert_eq!(occ0.group, 1);
        assert_eq!(occ0.masks.len(), 3);

        // Group 2 has no label -> falls back to region label.
        assert_eq!(cards[1].kind, "occlusion");
        let occ1 = cards[1].occlusion.as_ref().expect("occlusion metadata");
        assert_eq!(occ1.group, 2);
        assert!(cards[1].answer.ends_with(" 2"));
    }

    #[test]
    fn logseq_clozes_render_questions_answers_cues_and_malformed_spans() {
        let src = "Język {{cloze polski \\\\ ojczysty}} ma znaki {{cloze ąćęłńóśźż}} i {{cloze bez_wskazówki \\\\   }}.";
        assert_eq!(
            logseq_clozes(src, false),
            "Język **(ojczysty)** ma znaki **[…]** i **[…]**."
        );
        assert_eq!(
            logseq_clozes(src, true),
            "Język ==polski== ma znaki ==ąćęłńóśźż== i ==bez_wskazówki==."
        );
        // Malformed: missing space after `{{cloze` or unclosed `}}` left verbatim.
        assert_eq!(
            logseq_clozes("{{clozeBezSpacji}} i {{cloze niedomknięte", false),
            "{{clozeBezSpacji}} i {{cloze niedomknięte"
        );
    }

    #[test]
    fn properties_comments_block_ids_and_sm2_segments_parse_accurately() {
        let st = test_settings();
        // `is_property` vs inline card vs list markers
        assert!(is_property("tags:: #fiszki"));
        assert!(is_property("  card-last-interval:: 4"));
        assert!(is_property("klucz::"));
        assert!(!is_property("pytanie::odpowiedź"));
        assert!(!is_property("- :: nie właściwość"));
        assert!(!is_property("1. :: nie właściwość"));
        assert!(!is_property("2) :: nie właściwość"));
        assert!(!is_property("zły:klucz:: wartość"));
        assert!(!is_property(":: puste"));

        // Scheduling comments & trailing block IDs
        let line = "Żółw::gęś <!--SR:!2026-12-20,4,250!2000-01-01,1,250--> ^id-99 ";
        let (raw, start, segs) = comment_of(line).expect("SR comment");
        assert_eq!(raw, "<!--SR:!2026-12-20,4,250!2000-01-01,1,250-->");
        assert!(start > 0);
        assert_eq!(segs, vec!["2026-12-20,4,250", "2000-01-01,1,250"]);
        assert_eq!(without_comment(line), "Żółw::gęś ^id-99 ");
        assert_eq!(
            with_comment("Żółw::gęś ^id-99", "<!--SR:!2026-12-25,8,260-->"),
            "Żółw::gęś <!--SR:!2026-12-25,8,260--> ^id-99"
        );
        assert_eq!(
            with_comment(line, "<!--SR:!2026-12-30,10,270-->"),
            "Żółw::gęś <!--SR:!2026-12-30,10,270--> ^id-99 "
        );
        assert_eq!(
            with_comment("Zwykła linia   ", "<!--SR:!2026-12-30,10,270-->"),
            "Zwykła linia <!--SR:!2026-12-30,10,270-->"
        );

        // `split_trailing_block_id` edge cases
        assert_eq!(
            split_trailing_block_id("tekst ^abc-1"),
            Some(("tekst", " ^abc-1"))
        );
        assert_eq!(split_trailing_block_id("tekst^abc"), None);
        assert_eq!(split_trailing_block_id("tekst ^"), None);
        assert_eq!(split_trailing_block_id("tekst ^zły_id"), None);

        // `parse_sm2` / `parse_segment`
        assert!(parse_sm2(&st, NEW_SEGMENT).is_none());
        let mem = parse_segment(&st, "2026-12-20,4,260").expect("valid SM-2");
        assert_eq!(mem.state, 2);
        assert_eq!(mem.ivl, 4);
        assert!(mem.s > 0.0 && mem.d > 0.0);
        // Zero / negative ease falls back to 2.5 rather than producing NaN.
        let mem_bad_ease = parse_sm2(&st, "2026-12-20,3,0").expect("ease fallback");
        assert!(mem_bad_ease.s.is_finite() && mem_bad_ease.d.is_finite());
        assert!(parse_sm2(&st, "nie-data,3,250").is_none());
        assert!(parse_sm2(&st, "").is_none());
        // `from_iso` sentinel values return None.
        assert_eq!(from_iso(""), None);
        assert_eq!(from_iso("-"), None);
        assert_eq!(from_iso("nil"), None);
    }

    #[test]
    fn tags_dedent_clean_side_context_and_glob_matching_handle_polish_and_edge_cases() {
        let st = test_settings();
        let tags = tags_of("Notatka (#Fiszki/Żółć., #12345, `#ignoruj`, <!-- #kom -->) #Nauka/Pl:");
        assert_eq!(tags, vec!["fiszki/żółć", "nauka/pl"]);

        assert!(is_card_tag(&st, "fiszki"));
        assert!(is_card_tag(&st, "fiszki/polski"));
        assert!(!is_card_tag(&st, "fiszki2"));

        assert!(tag_in(&["nauka".into()], "#Nauka/Polski"));
        assert!(!tag_in(&["nauka".into()], "#nauka2"));

        assert_eq!(
            strip_trailing_tags("Tekst z #środkiem i końcem #card #fiszki/pl  "),
            "Tekst z #środkiem i końcem"
        );
        assert_eq!(strip_trailing_tags("#tylko-tag"), "#tylko-tag");

        // Single list item strips marker; multi-item list keeps all markers.
        assert_eq!(
            dedent(&["  - [x] Jedyny punkt".into()]),
            vec!["Jedyny punkt".to_string()]
        );
        assert_eq!(
            dedent(&["  - Pierwszy".into(), "  - Drugi".into()]),
            vec!["- Pierwszy".to_string(), "- Drugi".to_string()]
        );

        let cleaned = clean_side(
            &st,
            &[
                "  - Treść #fiszki/test <!--SR:!2026-12-10,1,250--> ^blk-1".into(),
                "  tags:: ukryta".into(),
                "   ".into(),
            ],
        );
        assert_eq!(cleaned, "Treść");

        // Heading context skips H1 matching page name (case/diacritic folded) and pops deeper headings.
        let headings = vec![
            Heading {
                level: 1,
                text: "Zażółć".into(),
                line: 1,
            },
            Heading {
                level: 2,
                text: "Dział A".into(),
                line: 3,
            },
            Heading {
                level: 3,
                text: "Poddział".into(),
                line: 5,
            },
            Heading {
                level: 2,
                text: "Dział B".into(),
                line: 8,
            },
            Heading {
                level: 3,
                text: "Po karcie".into(),
                line: 20,
            },
        ];
        assert_eq!(
            context_of("zażółć", &headings, 6),
            "zażółć › Dział A › Poddział"
        );
        assert_eq!(context_of("zażółć", &headings, 12), "zażółć › Dział B");
        assert_eq!(context_of("Inna", &headings, 2), "Inna › Zażółć");

        // Glob matching: `*` does not cross `/`, `**` does, `?` matches single char (including UTF-8).
        assert!(glob_matches("Nauka/*.md", "Nauka/Żółć.md"));
        assert!(!glob_matches("Nauka/*.md", "Nauka/Pod/Żółć.md"));
        assert!(glob_matches("Nauka/**/*.md", "Nauka/Pod/Żółć.md"));
        assert!(glob_matches("ż?łw", "żółw"));
        assert!(!glob_matches("ż?łw", "ż/łw"));
        assert!(in_folders(
            &["Arch/*".into(), "Kosz/".into()],
            "Kosz/stara.md"
        ));
        assert!(in_folders(&["Arch/*".into()], "Arch/notatka.md"));
        assert!(!in_folders(&["Arch/*".into()], "Notatki/bieżąca.md"));

        assert!(is_log_page("Fiszki/Powtórki 2026-12.md"));
        assert!(is_log_page("Flashcards/Reviews 2026-12.md"));
        assert!(!is_log_page("Fiszki/Pod/Powtórki 2026-12.md"));
        assert!(!is_log_page("Inne/Powtórki 2026-12.md"));
        assert_eq!(indent_of("\t  tekst"), 6);
        assert!(is_bullet_line("  - element"));
        assert!(!is_bullet_line("  -bez-spacji"));
    }

    #[test]
    fn frontmatter_note_review_state_parses_formats_and_rejects_malformed() {
        let texts: Vec<String> = vec![
            "---".into(),
            "title: \"Zażółć gęślą jaźń\"".into(),
            "sr-due: '19-12-2026' # komentarz".into(),
            "sr-interval: 14d # dni".into(),
            "sr-ease: 250".into(),
            "...".into(),
            "Treść notatki".into(),
        ];
        assert_eq!(front_of(&texts), Some((1, 6)));
        let part = parts_of("sr-due : \"2026-12-19\" # uwaga", "sr-due").expect("part");
        assert_eq!(part.quote, "\"");
        assert_eq!(part.value, "2026-12-19");
        assert_eq!(part.tail, " # uwaga");

        let (state, sig) = state_of(&texts);
        let st = state.expect("valid note review state");
        assert_eq!(st.due, note_day("2026-12-19").unwrap());
        assert_eq!(st.interval, 14.0);
        assert_eq!(st.ease, 250.0);
        assert!(sig.contains("sr-due:"));

        // Supported date formats and rejections.
        assert_eq!(note_day("2026-12-19"), note_day("19-12-2026"));
        assert_eq!(note_day("2026-12-19"), note_day("Sat Dec 19 2026"));
        assert_eq!(note_day("2026-02-30"), None);
        assert_eq!(note_day("32-01-2026"), None);
        assert_eq!(note_day("Mon Xyz 10 2026"), None);
        assert_eq!(note_day("nie-data"), None);

        // JS parseFloat-style numbers.
        assert_eq!(float_of("  -12.5px"), Some(-12.5));
        assert_eq!(float_of(".75"), Some(0.75));
        assert_eq!(float_of("+3"), Some(3.0));
        assert_eq!(float_of("."), None);
        assert_eq!(float_of("abc"), None);

        // Missing closing delimiter or zero interval/ease must return None state.
        let unclosed: Vec<String> = vec!["---".into(), "sr-due: 2026-12-19".into()];
        assert_eq!(front_of(&unclosed), None);
        let zero_ease: Vec<String> = vec![
            "---".into(),
            "sr-due: 2026-12-19".into(),
            "sr-interval: 5".into(),
            "sr-ease: 0".into(),
            "---".into(),
        ];
        assert!(state_of(&zero_ease).0.is_none());
    }
}
