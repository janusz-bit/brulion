//! Math formulas (`math.h`, SYNTAX §11 "Math formulas"): where a note writes LaTeX math. The
//! dialect (Obsidian-like): inline `$…$`, display `$$…$$` and fenced ```` ```math ```` blocks.
//! `\(…\)` and `\[…\]` are no formulas: as in CommonMark, `\(` and `\[` are escaped brackets.
//! How a formula is shown: [`crate::mathrender::render_math`].

use brulion_util::unicode::is_letter_or_number;

use crate::lines::is_ascii_punct;

/// A math span of inline text: `$…$` or `$$…$$`. Byte positions in the scanned text: `[from,
/// to)` covers the delimiters, `[content_from, content_to)` the LaTeX between them. `display` is
/// set for `$$…$$`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MathSpan {
    pub from: usize,
    pub to: usize,
    pub content_from: usize,
    pub content_to: usize,
    pub display: bool,
}

/// Whether a blank line (spaces or tabs only) follows the line break at `nl`.
fn blank_line_after(b: &[u8], nl: usize) -> bool {
    for &c in &b[nl + 1..] {
        if c == b'\n' {
            return true;
        }
        if c != b' ' && c != b'\t' && c != b'\r' {
            return false;
        }
    }
    false
}

/// Whether a letter or digit ends right before `i` / starts at `i` (𝔸 is a letter like ą, an
/// emoji is neither).
fn letter_or_number_before(text: &str, i: usize) -> bool {
    text[..i]
        .chars()
        .next_back()
        .is_some_and(is_letter_or_number)
}

fn letter_or_number_at(text: &str, i: usize) -> bool {
    text.get(i..)
        .and_then(|r| r.chars().next())
        .is_some_and(is_letter_or_number)
}

/// All math spans of inline text, in order, by the rules of the dialect (SYNTAX §11):
/// - `$$…$$` ends at the next `$$` (also on a later line); content of spaces only is no span.
/// - `$…$`: the opening `$` is followed by a non-space and does not directly follow a letter or
///   digit; the closing `$` directly follows a non-space and is not followed by a letter or
///   digit. A `$` after a space never closes (it may open a later formula), and an inline span
///   does not cross a blank line (it may cross a single line break).
/// - A backslash before ASCII punctuation is an escape and never a delimiter: `\$100`, `\(`, `\[`.
/// - A delimiter without a partner is text and does not hide later formulas.
///
/// So `$5 i $10`, `15$, 10$`, `10$/h`, `$PATH:$HOME` and `Niech$x$` hold no span. Linear time.
/// Expects text with inline code and comments masked; it does not look for code spans itself.
pub fn find_math_spans(text: &str) -> Vec<MathSpan> {
    let mut spans = Vec::new();
    if !text.contains('$') {
        return spans;
    }
    let b = text.as_bytes();
    let n = b.len();
    // No `$$` closes after the current position: every later `$$` is text as well.
    let mut no_display_close = false;
    let mut i = 0;
    while i < n {
        let c = b[i];
        if c == b'\\' {
            // An escape is text: `\$` is a dollar, `\(` / `\[` are brackets (no delimiters).
            i += if i + 1 < n && is_ascii_punct(b[i + 1]) {
                2
            } else {
                1
            };
            continue;
        }
        if c != b'$' {
            i += 1;
            continue;
        }
        if i + 1 < n && b[i + 1] == b'$' {
            // Display `$$…$$`: up to the next `$$`, also over several lines.
            let open = i + 2;
            let mut end = None;
            let mut j = open;
            while !no_display_close && j + 1 < n {
                if b[j] == b'\\' && is_ascii_punct(b[j + 1]) {
                    j += 2;
                    continue;
                }
                if b[j] == b'$' && b[j + 1] == b'$' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            let Some(end) = end else {
                // A lone `$$` is text; a later `$…$` is still a formula.
                no_display_close = true;
                i = open;
                continue;
            };
            if !text[open..end].trim().is_empty() {
                spans.push(MathSpan {
                    from: i,
                    to: end + 2,
                    content_from: open,
                    content_to: end,
                    display: true,
                });
            }
            i = end + 2;
            continue;
        }
        // Inline `$…$`: the opening `$` is followed by a non-space and does not follow a letter
        // or digit ("15$", "x$" are no openings); the closing `$` follows a non-space and is not
        // followed by a letter or digit. A `$` after a space never closes and ends the attempt,
        // as does a blank line ("$5 a wzór $x$": only "$x$").
        let open = i + 1;
        let next_is_space = text[open..].chars().next().is_none_or(char::is_whitespace);
        if open >= n || next_is_space || letter_or_number_before(text, i) {
            i = open;
            continue;
        }
        let mut end = None;
        let mut j = open;
        while j < n {
            let d = b[j];
            if d == b'\\' && j + 1 < n && is_ascii_punct(b[j + 1]) {
                j += 2;
                continue;
            }
            if d == b'\n' && blank_line_after(b, j) {
                break;
            }
            if d == b'$' {
                if text[..j]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace)
                {
                    break;
                }
                if !letter_or_number_at(text, j + 1) {
                    end = Some(j);
                    break;
                }
            }
            j += 1;
        }
        let Some(end) = end else {
            // Not a formula. An opening `$` before j would meet the same end of the attempt with
            // no closing `$` either: the scan goes on from j (linear even for a hostile note).
            i = j;
            continue;
        };
        spans.push(MathSpan {
            from: i,
            to: end + 1,
            content_from: open,
            content_to: end,
            display: false,
        });
        i = end + 1;
    }
    spans
}
