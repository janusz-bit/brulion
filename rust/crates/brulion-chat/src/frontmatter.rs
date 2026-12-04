//! The frontmatter's entries the chat reads and writes: the lists of reported and hidden
//! messages, the list's marks, single fields.

use regex::Regex;

use crate::qt::{S, trimmed};
use crate::text::{is_blank, pattern, re, split_lines};
use crate::{Flag, Mark};
use brulion_qt::eq_ignoring_case as eq_ci;
use brulion_util::unicode::to_lower as lower;
use std::sync::LazyLock;

/// A line of a page: where it starts, where the next one starts (its line break included) and
/// its text without the line break.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Span<'a> {
    pub start: usize,
    pub end: usize,
    pub text: &'a str,
}

/// The frontmatter of a page: its lines between the `---` lines, and where its closing line
/// (`---` or `...`) starts; `None` for a page without one, or with one that never closes.
#[derive(Debug, Clone)]
pub(crate) struct Frontmatter<'a> {
    pub lines: Vec<Span<'a>>,
    pub closing: usize,
}

/// The line starting at `from`: its end (after its line break) and its text without line
/// breaks.
pub(crate) fn line_at(content: &str, from: usize) -> Span<'_> {
    let end = content[from..]
        .find('\n')
        .map_or(content.len(), |nl| from + nl + 1);
    let text = content[from..end].trim_end_matches(['\n', '\r']);
    Span {
        start: from,
        end,
        text,
    }
}

pub(crate) fn is_fence_line(text: &str) -> bool {
    let t = trimmed(text);
    t == "---" || t == "..."
}

pub(crate) fn frontmatter_of(content: &str) -> Option<Frontmatter<'_>> {
    if content.is_empty() || trimmed(line_at(content, 0).text) != "---" {
        return None;
    }
    let mut lines = Vec::new();
    let mut at = line_at(content, 0).end;
    while at < content.len() {
        let line = line_at(content, at);
        if is_fence_line(line.text) {
            return Some(Frontmatter { lines, closing: at });
        }
        lines.push(line);
        at = line.end;
    }
    None
}

/// An entry of the frontmatter that lists marked messages: `zgłoszone: [2, 5]`, a block list
/// under its key (`ukryte:` and `  - 4` lines), its key as written.
#[derive(Debug, Clone)]
pub(crate) struct FlagEntry<'a> {
    pub flag: Flag,
    pub start: usize,
    /// After its last line's line break.
    pub end: usize,
    /// As written ("Zgłoszone").
    pub key: &'a str,
    /// Its first line's line break ("\r\n", "\n").
    pub ending: &'a str,
    pub numbers: Vec<i32>,
}

pattern!(SEPARATORS, format!("[,{S}]+"));

/// The message numbers a list's text names: `[2, 5]`, `2, 5`, `- 2` lines, quoted items; what
/// is no whole number from 1 on (a word, `-3`, `2.5`) is left out, a comment (`# …`) too.
pub(crate) fn numbers_in(text: &str) -> Vec<i32> {
    let mut s = String::new();
    for line in split_lines(text) {
        let mut l = line;
        if let Some(hash) = l.find('#') {
            l = &l[..hash];
        }
        l = trimmed(l);
        if l.starts_with('-') && (l.len() == 1 || matches!(l.as_bytes()[1], b' ' | b'\t')) {
            l = &l[1..]; // (a block list's item)
        }
        s.push_str(l);
        s.push(',');
    }
    let s: String = s.chars().filter(|&c| c != '[' && c != ']').collect();
    let mut out = Vec::new();
    for item in SEPARATORS.split(&s).filter(|i| !i.is_empty()) {
        let mut item = item;
        let b = item.as_bytes();
        if item.chars().count() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
            item = &item[1..item.len() - 1];
        }
        if (1..=9).contains(&item.len()) && item.bytes().all(|c| c.is_ascii_digit()) {
            let n: i32 = item.parse().expect("nine digits");
            if n >= 1 && !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

pattern!(
    FLAG_KEY,
    r"(?i)^(zgłoszone|reported|ukryte|hidden)[ \t]*:(?:[ \t]+(.*))?$"
);

pub(crate) fn flag_entries<'a>(
    content: &'a str,
    fm: Option<&Frontmatter<'a>>,
) -> Vec<FlagEntry<'a>> {
    let mut out = Vec::new();
    let Some(fm) = fm else {
        return out;
    };
    let mut i = 0;
    while i < fm.lines.len() {
        let line = fm.lines[i];
        let Some(m) = FLAG_KEY.captures(line.text) else {
            i += 1;
            continue;
        };
        let key = m.get(1).expect("key").as_str();
        let name = lower(key);
        let mut e = FlagEntry {
            flag: if name == "zgłoszone" || name == "reported" {
                Flag::Reported
            } else {
                Flag::Hidden
            },
            start: line.start,
            end: line.end,
            key,
            ending: &content[line.start + line.text.len()..line.end],
            numbers: Vec::new(),
        };
        // Its value, and the lines under it that belong to it (indented; a block list's `- `
        // items also at the key's own indentation, as YAML allows).
        let mut value = m.get(2).map_or("", |g| g.as_str()).to_owned();
        if let Some(hash) = value.find('#') {
            value.truncate(hash);
        }
        let block = trimmed(&value).is_empty();
        let mut j = i + 1;
        while j < fm.lines.len() {
            let next = fm.lines[j].text;
            let nb = next.as_bytes();
            let indented = !next.is_empty() && matches!(nb[0], b' ' | b'\t') && !is_blank(next);
            let item =
                block && next.starts_with('-') && (nb.len() == 1 || matches!(nb[1], b' ' | b'\t'));
            if !indented && !item {
                break;
            }
            value.push('\n');
            value.push_str(next);
            e.end = fm.lines[j].end;
            i = j;
            j += 1;
        }
        e.numbers = numbers_in(&value);
        out.push(e);
        i += 1;
    }
    out
}

/// "[2, 5]": the numbers in order.
pub(crate) fn flow_list(numbers: &[i32]) -> String {
    let mut numbers = numbers.to_vec();
    numbers.sort_unstable();
    let items: Vec<String> = numbers.iter().map(i32::to_string).collect();
    format!("[{}]", items.join(", "))
}

/// The keys of a frontmatter's mark, Polish first.
pub(crate) fn mark_keys(mark: Mark) -> (&'static str, &'static str) {
    match mark {
        Mark::Pinned => ("przypięta", "pinned"),
        Mark::Archived => ("zarchiwizowana", "archived"),
    }
}

/// The value after `line`'s key when the key is one of `mark`'s (at the line's start, any
/// letter case; spaces before the colon allowed); `None` when it is no line of the mark.
fn mark_value(line: &str, mark: Mark) -> Option<&str> {
    let colon = line.find(':')?;
    if colon == 0 {
        return None;
    }
    let key = &line[..colon];
    if key.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let (pl, en) = mark_keys(mark);
    let bare = trimmed(key);
    if !eq_ci(bare, pl) && !eq_ci(bare, en) {
        return None;
    }
    Some(trimmed(&line[colon + 1..]))
}

/// Whether a frontmatter line of `mark` says it is on (true / yes / tak / 1 / on, quoted or
/// not); `None` when the line is none of the mark's.
pub(crate) fn mark_on(line: &str, mark: Mark) -> Option<bool> {
    let mut v = mark_value(line, mark)?;
    let b = v.as_bytes();
    if v.chars().count() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        v = trimmed(&v[1..v.len() - 1]);
    }
    Some(
        ["true", "yes", "tak", "1", "on"]
            .iter()
            .any(|yes| eq_ci(v, yes)),
    )
}

pattern!(POLISH, r"(?mi)^(?:[ \t]+czas::|zadania:)");
pattern!(ENGLISH, r"(?mi)^(?:[ \t]+time::|tasks:)");

/// The language a conversation page is written in, by what it has: a time's key, else its
/// frontmatter's word for the tasks; "" when it says nothing.
pub(crate) fn language_of(content: &str) -> &'static str {
    let pl = POLISH.find(content).map(|m| m.start());
    let en = ENGLISH.find(content).map(|m| m.start());
    match (pl, en) {
        (None, None) => "",
        (None, Some(_)) => "en",
        (Some(_), None) => "pl",
        (Some(p), Some(e)) => {
            if p < e {
                "pl"
            } else {
                "en"
            }
        }
    }
}

/// The line ending a page uses: "\r\n" when it has one anywhere, else "\n".
pub(crate) fn newline_of(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// A key's line at the start of a frontmatter line (`^key:` or `^key[ \t]*:`), any letter case.
pub(crate) fn key_pattern(name: &str, spaces_before_colon: bool) -> Regex {
    re(&format!(
        "(?i)^{}{}:",
        regex::escape(name),
        if spaces_before_colon { "[ \\t]*" } else { "" }
    ))
}
