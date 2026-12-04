//! Cloze deletions inside a line (`cloze.h`; docs/SYNTAX.md "Flashcards"): Anki's and the Obsidian
//! Spaced Repetition plugin's `{{c1::answer}}` / `{{c1::answer::hint}}` and Logseq's
//! `{{cloze answer}}`. The renderer shows the answer tinted as a highlight, without the braces,
//! the number and the hint.
//!
//! ```
//! use brulion_markdown::cloze::{ClozeSpan, find_clozes};
//! assert_eq!(
//!     find_clozes("Stolicą Polski jest {{c1::Warszawa::miasto}}."),
//!     vec![ClozeSpan { from: 21, to: 45, text_from: 27, text_to: 35, number: 1, hint: Some((37, 43)) }]
//! );
//! ```
//!
//! # Differences from the C++
//!
//! * Offsets are bytes; the hint's range (`hintFrom` / `hintTo`, `-1` for none) is an `Option`.

use crate::lines::Range;

/// A cloze of [`find_clozes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClozeSpan {
    /// The whole `{{…}}`.
    pub from: usize,
    pub to: usize,
    /// The answer.
    pub text_from: usize,
    pub text_to: usize,
    /// c1 → 1, c12 → 12; Logseq's `{{cloze …}}`: 0.
    pub number: u32,
    /// After `::` in `{{c1::answer::hint}}`.
    pub hint: Option<Range>,
}

/// The clozes of `text` (one or more lines; code spans and comments are the caller's to blank
/// out), in order: `{{c<digits>::` (1 to 3 digits) or `{{cloze` followed by a space or `:`, an
/// answer of at least one character that is not white space only, no line break and no `{{` or
/// `}}` in it, then `}}`. An unclosed or empty one is text. Linear time.
pub fn find_clozes(text: &str) -> Vec<ClozeSpan> {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(found) = text.get(i..).and_then(|r| r.find("{{")) {
        let open = i + found;
        let p = open + 2;
        let mut span = ClozeSpan {
            from: open,
            ..ClozeSpan::default()
        };
        let mut head = false;
        if p < n && (b[p] == b'c' || b[p] == b'C') {
            let mut d = p + 1;
            let mut number = 0;
            while d < n && d - p - 1 < 3 && b[d].is_ascii_digit() {
                number = number * 10 + u32::from(b[d] - b'0');
                d += 1;
            }
            if d > p + 1 && b[d..].starts_with(b"::") {
                span.number = number;
                span.text_from = d + 2;
                head = true;
            } else if b[p..].starts_with(b"cloze")
                && p + 5 < n
                && matches!(b[p + 5], b' ' | b':' | b'\t')
            {
                let mut t = p + 6;
                while t < n && (b[t] == b' ' || b[t] == b'\t') {
                    t += 1;
                }
                span.text_from = t;
                head = true;
            }
        }
        if !head {
            i = open + 2;
            continue;
        }
        // The answer runs to the first "}}" of the line; another "{{" before it ends this one.
        let mut close = None;
        let mut k = span.text_from;
        while k + 1 < n {
            match (b[k], b[k + 1]) {
                (b'\n' | b'\r', _) | (b'{', b'{') => break,
                (b'}', b'}') => {
                    close = Some(k);
                    break;
                }
                _ => k += 1,
            }
        }
        let Some(close) = close else {
            i = open + 2;
            continue;
        };
        span.to = close + 2;
        span.text_to = close;
        if span.number > 0
            && let Some(hint) = text[span.text_from..close].find("::")
        {
            span.text_to = span.text_from + hint;
            span.hint = Some((span.text_to + 2, close));
        }
        if text[span.text_from..span.text_to].trim().is_empty() {
            i = open + 2;
            continue;
        }
        out.push(span);
        i = span.to;
    }
    out
}
