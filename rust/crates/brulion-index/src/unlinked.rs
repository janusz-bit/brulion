//! Unlinked references (`unlinked_p.h`): plain-text mentions of a page's title or aliases in other
//! notes — whole words (Unicode boundaries), case-insensitive, never inside code, links, URLs, tags
//! or frontmatter.
//!
//! The note is masked one space per byte (the offsets stay the text's); the line a mention is
//! looked for in is masked one space per UTF-16 unit, as the C++ masks it, so on a line whose NFC
//! form differs (NFD text) the match's place — and the excerpt cut around it — is the C++'s (found
//! by the vault oracle). The patterns are `regex`'s (Unicode `\s`, simple case folding: what
//! PCRE2 does with `UCP` and `CASELESS`).

use std::collections::HashSet;

use brulion_markdown::{BlockKind, ParsedNote};
use brulion_text::split_lines;

use brulion_util::strings::utf16_len;

use crate::textutil::{EXCERPT_LENGTH, line_excerpt_units, lower, nfc};

/// Shortest page name worth looking for (code points).
const MIN_NAME_LENGTH: usize = 2;

/// A compiled page name to look for.
#[derive(Debug, Clone)]
pub struct MentionMatcher {
    /// Lower-cased NFC first word (a cheap pre-filter on lower-cased content).
    pub first_word: String,
    /// The name, case-insensitive, any white-space run between its words.
    pub re: regex::Regex,
    /// The name's length in UTF-16 units (longer names win ties).
    pub length: usize,
}

/// Matchers for a page's names (title + aliases): NFC, deduplicated case-insensitively, longest
/// first; names shorter than two characters dropped.
pub fn mention_matchers(names: &[String]) -> Vec<MentionMatcher> {
    let mut out: Vec<MentionMatcher> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw in names {
        let name = nfc(raw).trim().to_owned();
        if name.chars().count() < MIN_NAME_LENGTH {
            continue;
        }
        let low = lower(&name);
        if !seen.insert(low.clone()) {
            continue;
        }
        let parts: Vec<&str> = name
            .split(char::is_whitespace)
            .filter(|p| !p.is_empty())
            .collect();
        let first_word = parts.first().map_or(low.clone(), |p| lower(p));
        let pattern = parts
            .iter()
            .map(|p| regex::escape(p))
            .collect::<Vec<_>>()
            .join(r"\s+");
        let Ok(re) = regex::RegexBuilder::new(&pattern)
            .case_insensitive(true)
            .size_limit(1 << 24)
            .build()
        else {
            continue;
        };
        out.push(MentionMatcher {
            first_word,
            re,
            length: brulion_util::strings::utf16_len(&name),
        });
    }
    out.sort_by_key(|m| std::cmp::Reverse(m.length));
    out
}

/// One mention: 0-based line and an excerpt around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub line: usize,
    pub excerpt: String,
}

/// Replaces the bytes `from..to` of `s` by spaces, keeping line breaks.
fn blank(s: &mut [u8], from: usize, to: usize) {
    let from = from.min(s.len());
    let to = to.clamp(from, s.len());
    for b in &mut s[from..to] {
        if *b != b'\n' && *b != b'\r' {
            *b = b' ';
        }
    }
}

/// Blanks every byte of `masked` (from `offset`) that `mask` (the same length as `original`) made a
/// space.
fn apply_mask(masked: &mut [u8], offset: usize, original: &str, mask: &str) {
    if mask.len() != original.len() {
        return;
    }
    let (m, o) = (mask.as_bytes(), original.as_bytes());
    for i in 0..m.len() {
        if m[i] == b' ' && o[i] != b' ' {
            blank(masked, offset + i, offset + i + 1);
        }
    }
}

/// The note with code spans, comments and every link replaced by spaces (the same byte length).
fn masked_content(content: &str, lines: &[brulion_text::Line<'_>], note: &ParsedNote) -> Vec<u8> {
    let mut masked = content.as_bytes().to_vec();
    if content.contains("%%") || content.contains("<!--") {
        let no_backticks = content.replace('`', "'");
        let mask = brulion_markdown::lines::mask_inline_code(&no_backticks);
        apply_mask(&mut masked, 0, &no_backticks, &mask);
    }
    if content.contains('`') {
        for b in &note.blocks {
            if b.own_end_line < b.line || b.own_end_line >= lines.len() {
                continue;
            }
            let from = lines[b.line].start;
            let to = lines[b.own_end_line].start + lines[b.own_end_line].text.len();
            let own = &content[from..to];
            if own.contains('`') {
                let mask = brulion_markdown::lines::mask_inline_code(own);
                apply_mask(&mut masked, from, own, &mask);
            }
        }
    }
    for l in &note.links {
        blank(&mut masked, l.from, l.to);
    }
    masked
}

/// `line` with each character whose bytes `masked` (the line's bytes, masked) turned into spaces
/// written as one space per UTF-16 unit.
fn unit_masked(line: &str, masked: &[u8]) -> String {
    let mut out = String::with_capacity(line.len());
    for (i, c) in line.char_indices() {
        if c != ' ' && masked.get(i) == Some(&b' ') {
            for _ in 0..c.len_utf16() {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Lines of code, HTML and frontmatter blocks, which never hold mentions.
fn skipped_lines(note: &ParsedNote) -> HashSet<usize> {
    let mut out = HashSet::new();
    for b in &note.blocks {
        if !matches!(
            b.kind,
            BlockKind::Code | BlockKind::Html | BlockKind::Frontmatter
        ) {
            continue;
        }
        for l in b.line..=b.own_end_line {
            out.insert(l);
        }
    }
    out
}

/// The earliest whole-word match of any matcher in `line` (longer names win ties).
fn first_match(line: &str, matchers: &[MentionMatcher]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for m in matchers {
        let mut offset = 0;
        while offset <= line.len() {
            let Some(hit) = m.re.find_at(line, offset) else {
                break;
            };
            let (s, e) = (hit.start(), hit.end());
            if best.is_some_and(|b| s >= b.0) {
                break;
            }
            if e > s && brulion_text::is_whole_word(line, s, e) {
                best = Some((s, e));
                break;
            }
            offset = s + line[s..].chars().next().map_or(1, char::len_utf8);
        }
    }
    best
}

/// Mentions of `matchers` in one note, at most `max`, one per line. `content` must be the text
/// `note` was parsed from.
pub fn find_mentions(
    content: &str,
    note: &ParsedNote,
    matchers: &[MentionMatcher],
    max: usize,
) -> Vec<Mention> {
    let mut out = Vec::new();
    if max == 0 || matchers.is_empty() {
        return out;
    }
    let lines = split_lines(content);
    let masked = masked_content(content, &lines, note);
    let skip = skipped_lines(note);
    for (i, l) in lines.iter().enumerate() {
        if out.len() >= max {
            break;
        }
        if skip.contains(&i) {
            continue;
        }
        let mut bytes = masked[l.start..l.start + l.text.len()].to_vec();
        // The masked line is the original with whole characters' bytes turned into spaces.
        let mut text = String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| String::from_utf8_lossy(&bytes).into_owned());
        for tag in brulion_markdown::find_tags(&text) {
            blank(&mut bytes, tag.from, tag.to);
        }
        // The C++ masks a character with one space per UTF-16 unit: the line spelled so, for the
        // offsets of a match in its NFC form (which may differ from the original's) to be the C++'s.
        text = unit_masked(l.text, &bytes);
        if text.trim().is_empty() {
            continue;
        }
        let orig = nfc(l.text);
        if orig != l.text {
            text = nfc(&text).into_owned();
        }
        if let Some((s, e)) = first_match(&text, matchers) {
            let (s, e) = (utf16_len(&text[..s]), utf16_len(&text[..e]));
            out.push(Mention {
                line: i,
                excerpt: line_excerpt_units(&orig, s, e, EXCERPT_LENGTH),
            });
        }
    }
    out
}
