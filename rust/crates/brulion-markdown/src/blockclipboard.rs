//! Copying blocks (`blockclipboard.h`; docs/UI.md "Selecting and copying"). Only
//! [`strip_inline_markup`] is here so far (the renderer needs it); the rest of blockclipboard.h
//! (`topRows`, `blocksMarkdown`, `blocksPlainText`, `withoutBlockIds`, `blockIdsOf`) follows with
//! `BlockDocument`.
//!
//! The C++ strips with `QRegularExpression`s (PCRE without Unicode properties: `\w` is
//! `[A-Za-z0-9_]`, `\s` ASCII white space); here each is a hand-written scanner giving the same
//! matches (leftmost, lazy where the pattern is lazy), in linear or near-linear time and without
//! a backtracking engine's limits.
//!
//! No differences from the C++.

use crate::encrypted::{may_contain_encrypted, replace_encrypted_fragments};
use crate::highlight::find_mark_pairs;

/// The first private-use character standing for a code span while the rest is stripped.
const PLACEHOLDER: u32 = 0xE000;
/// At most this many code spans are masked (the private-use characters U+E000…U+F7FF).
const MAX_SPANS: usize = 0x1800;

/// PCRE's `\s` without Unicode properties: ASCII white space.
#[inline]
fn is_pcre_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
}

/// PCRE's `\w` without Unicode properties.
#[inline]
fn is_pcre_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

#[inline]
fn char_at(s: &str, i: usize) -> Option<char> {
    s.get(i..).and_then(|r| r.chars().next())
}

#[inline]
fn char_before(s: &str, i: usize) -> Option<char> {
    s[..i].chars().next_back()
}

/// Length of the run of backticks at `at`.
fn backtick_run(s: &str, at: usize) -> usize {
    s.as_bytes()[at..]
        .iter()
        .take_while(|&&b| b == b'`')
        .count()
}

/// `!?\[\[(?:[^\]|\n]*\|)?([^\]\n]*)\]\]` → `\1`: a wiki link by its alias, else its target.
fn replace_wiki_links(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    while i < b.len() {
        let open = if b[i] == b'!' { i + 1 } else { i };
        if b.get(open) == Some(&b'[') && b.get(open + 1) == Some(&b'[') {
            let inner = open + 2;
            // The first ']' or line break ends the alias and the target alike.
            let end = b[inner..]
                .iter()
                .position(|&c| c == b']' || c == b'\n')
                .map_or(b.len(), |p| inner + p);
            if b.get(end) == Some(&b']') && b.get(end + 1) == Some(&b']') {
                let shown_from = b[inner..end]
                    .iter()
                    .position(|&c| c == b'|')
                    .map_or(inner, |p| inner + p + 1);
                out.push_str(&t[plain..i]);
                out.push_str(&t[shown_from..end]);
                i = end + 2;
                plain = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&t[plain..]);
    out
}

/// `!?\[([^\]\n]*)\]\([^)\n]*\)` → `\1`: a Markdown link or picture by its label.
fn replace_markdown_links(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    while i < b.len() {
        let open = if b[i] == b'!' { i + 1 } else { i };
        if b.get(open) == Some(&b'[') {
            let label = open + 1;
            let close = b[label..]
                .iter()
                .position(|&c| c == b']' || c == b'\n')
                .map_or(b.len(), |p| label + p);
            if b.get(close) == Some(&b']') && b.get(close + 1) == Some(&b'(') {
                let dest = close + 2;
                let end = b[dest..]
                    .iter()
                    .position(|&c| c == b')' || c == b'\n')
                    .map_or(b.len(), |p| dest + p);
                if b.get(end) == Some(&b')') {
                    out.push_str(&t[plain..i]);
                    out.push_str(&t[label..close]);
                    i = end + 1;
                    plain = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&t[plain..]);
    out
}

/// `(\*\*|__|~~|==)(?=\S)([^\n]*?\S)\1` → `\2`: marks in pairs around text that starts and ends
/// with a non-space (`**b**`, `==h==`); a lone or spaced-out one is text ("2**3", "a == b").
fn replace_pairs(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    'scan: while i + 1 < b.len() {
        let c = b[i];
        if matches!(c, b'*' | b'_' | b'~' | b'=') && b[i + 1] == c {
            let inner = i + 2;
            if let Some(first) = char_at(t, inner)
                && !is_pcre_space(first)
            {
                // The lazy group: the first closing pair after at least one character, its last
                // character a non-space, on the same line.
                let mut p = inner;
                while let Some(ch) = char_at(t, p) {
                    if ch == '\n' {
                        break;
                    }
                    let q = p + ch.len_utf8();
                    if !is_pcre_space(ch) && b.get(q) == Some(&c) && b.get(q + 1) == Some(&c) {
                        out.push_str(&t[plain..i]);
                        out.push_str(&t[inner..q]);
                        i = q + 2;
                        plain = i;
                        continue 'scan;
                    }
                    p = q;
                }
            }
        }
        i += char_at(t, i).map_or(1, char::len_utf8);
    }
    out.push_str(&t[plain..]);
    out
}

/// `(?<![\w*\\])([*_])(?=\S)([^*_\n]*?\S)\1(?![\w*])` → `\2`: a single `*` or `_` around a word or
/// words (not inside words: snake_case, 2*3*4 stay).
fn replace_single(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    'scan: while i < b.len() {
        let c = b[i];
        if (c == b'*' || c == b'_')
            && !char_before(t, i).is_some_and(|p| is_pcre_word(p) || p == '*' || p == '\\')
        {
            let inner = i + 1;
            if let Some(first) = char_at(t, inner)
                && !is_pcre_space(first)
            {
                // `[^*_\n]*?` then one non-space (which may be `*` or `_`), then the same mark not
                // followed by a word character or `*`.
                let mut p = inner;
                while let Some(ch) = char_at(t, p) {
                    let q = p + ch.len_utf8();
                    if !is_pcre_space(ch)
                        && b.get(q) == Some(&c)
                        && !char_at(t, q + 1).is_some_and(|n| is_pcre_word(n) || n == '*')
                    {
                        out.push_str(&t[plain..i]);
                        out.push_str(&t[inner..q]);
                        i = q + 1;
                        plain = i;
                        continue 'scan;
                    }
                    if matches!(ch, '*' | '_' | '\n') {
                        break;
                    }
                    p = q;
                }
            }
        }
        i += char_at(t, i).map_or(1, char::len_utf8);
    }
    out.push_str(&t[plain..]);
    out
}

/// ``(?<!`)(`+)(?!`)([^\n]*?[^`\n])\1(?!`)`` → `\2`: code spans as their code (used when the text
/// has the placeholders' private-use characters itself).
fn replace_code_spans(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'`' {
            i += 1;
            continue;
        }
        // A whole run (a position inside one has a backtick before it).
        let n = backtick_run(t, i);
        let inner = i + n;
        let line_end = b[inner..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(b.len(), |p| inner + p);
        // The first run of exactly n backticks after at least one character, on the same line.
        let mut j = inner;
        let mut close = None;
        while j < line_end {
            if b[j] == b'`' {
                let m = backtick_run(t, j);
                if m == n && j > inner {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(j) => {
                out.push_str(&t[plain..i]);
                out.push_str(&t[inner..j]);
                i = j + n;
                plain = i;
            }
            None => i += n,
        }
    }
    out.push_str(&t[plain..]);
    out
}

/// Inline Markdown as the text it shows: `[[a|b]]` → b, `[[a]]` → a, `[label](url)` and
/// `![alt](url)` → label / alt, emphasis marks in pairs (`**` `__` `~~` `==` around text, single
/// `*` and `_` around words) removed, and so are the tags of a coloured highlight's `<mark>` pair
/// (`highlight`); a code span is its code verbatim (`` `x == 0` `` → x == 0); an encrypted
/// fragment (`encrypted`) is a lock, "🔒", never its ciphertext. Unpaired marks ("2**3",
/// "a == b"), tags, dates and everything else stay. Lines are kept.
pub fn strip_inline_markup(raw_text: &str) -> String {
    // Encrypted fragments (docs/SYNTAX.md §11 "Encrypted text") as the lock a reader sees.
    let replaced;
    let text = if may_contain_encrypted(raw_text) {
        replaced = replace_encrypted_fragments(raw_text, "\u{1F512}");
        replaced.as_str()
    } else {
        raw_text
    };
    // Code spans (a run of backticks up to the next run as long on the same line) are what they
    // show, verbatim: each is one private-use character while the rest is stripped. (A text that
    // has such characters itself keeps its code marks instead.)
    let is_placeholder =
        |c: char| (PLACEHOLDER..PLACEHOLDER + MAX_SPANS as u32).contains(&(c as u32));
    let can_mask = !text.chars().any(is_placeholder);
    let b = text.as_bytes();
    let mut code: Vec<String> = Vec::new();
    let mut t = String::with_capacity(text.len());
    let mut plain = 0;
    let mut i = 0;
    while can_mask && i < b.len() {
        if b[i] != b'`' || code.len() >= MAX_SPANS {
            i += 1;
            continue;
        }
        let n = backtick_run(text, i);
        let mut close = None;
        let mut j = i + n;
        while j < b.len() && b[j] != b'\n' {
            let m = if b[j] == b'`' {
                backtick_run(text, j)
            } else {
                0
            };
            if m == n {
                close = Some(j);
                break;
            }
            j += m.max(1);
        }
        let Some(close) = close else {
            i += n; // no closing run: backticks as written
            continue;
        };
        let mut inner = &text[i + n..close];
        // One space on both sides is padding (`` ` `x` ` ``), unless it is all spaces.
        if inner.len() >= 2
            && inner.starts_with(' ')
            && inner.ends_with(' ')
            && !inner.trim().is_empty()
        {
            inner = &inner[1..inner.len() - 1];
        }
        t.push_str(&text[plain..i]);
        t.push(char::from_u32(PLACEHOLDER + code.len() as u32).unwrap_or('\u{E000}'));
        code.push(inner.to_string());
        i = close + n;
        plain = i;
    }
    t.push_str(&text[plain..]);
    if !can_mask {
        t = replace_code_spans(&t);
    }
    // Coloured highlights: the tags of a `<mark>` pair come off (`highlight`), the last one first
    // so the offsets of the others stay; a lone one is text.
    let marks = find_mark_pairs(&t);
    if !marks.is_empty() {
        let mut tags: Vec<(usize, usize)> = marks
            .iter()
            .flat_map(|p| [(p.open.from, p.open.to), (p.close.from, p.close.to)])
            .collect();
        tags.sort_unstable_by(|a, b| b.cmp(a));
        for (from, to) in tags {
            t.replace_range(from..to, "");
        }
    }
    t = replace_wiki_links(&t);
    t = replace_markdown_links(&t);
    // Nested pairs ("**__b__**") come off one level per pass.
    for _ in 0..4 {
        let next = replace_pairs(&t);
        if next == t {
            break;
        }
        t = next;
    }
    t = replace_single(&t);
    if code.is_empty() {
        return t;
    }
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        let k = (c as u32).wrapping_sub(PLACEHOLDER) as usize;
        if (c as u32) >= PLACEHOLDER && k < code.len() {
            out.push_str(&code[k]);
        } else {
            out.push(c);
        }
    }
    out
}
