//! Inline expressions (`inlineexpr.h`) — code spans whose text starts with `=`: an inline
//! calculation (`` `= cena * 2` ``, SYNTAX §9 "Inline calculations") or, when the calculator has
//! no value for it, an inline Dataview query (`` `= this.file.name` ``, §10 "Inline queries").
//! The editor renders them through its render context; the documents made from a note (exports)
//! put their values in place of them with these functions.

use crate::lines::{InlineSpanKind, MaskOptions, inline_spans};

/// One inline expression of a note.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InlineExpression {
    /// The code span, backticks included: `[from, to)` in the note's text (bytes).
    pub from: usize,
    pub to: usize,
    /// Its line (0-based).
    pub line: usize,
    /// The code after the `=`, trimmed ("cena * 2").
    pub expression: String,
}

/// The inline expressions of a whole note — code spans on one line whose text starts with `=`
/// (blanks before it allowed) followed by an expression — outside fenced code (a line of three
/// or more backticks or tildes, a list item's indented fence too, to one of the same character at
/// least as long) and comments.
pub fn find_inline_expressions(content: &str) -> Vec<InlineExpression> {
    let mut out = Vec::new();
    let mut fence = '\0';
    let mut fence_length = 0;
    let mut start = 0;
    for (number, line) in content.split('\n').enumerate() {
        let trimmed = line.trim();
        let marker = if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            trimmed[2..].trim()
        } else {
            trimmed
        };
        let first = marker.chars().next().unwrap_or('\0');
        let run = if first == '`' || first == '~' {
            marker.bytes().take_while(|&b| b == first as u8).count()
        } else {
            0
        };
        if fence_length > 0 {
            if first == fence && run >= fence_length && marker[run..].trim().is_empty() {
                fence_length = 0;
            }
        } else if run >= 3 {
            fence = first;
            fence_length = run;
        } else if line.contains('`') {
            for span in inline_spans(line, MaskOptions::default()) {
                if span.kind != InlineSpanKind::Code {
                    continue;
                }
                let code = line[span.from + span.fence..span.to - span.fence].trim();
                let Some(rest) = code.strip_prefix('=') else {
                    continue;
                };
                let expression = rest.trim();
                if expression.is_empty() {
                    continue;
                }
                out.push(InlineExpression {
                    from: start + span.from,
                    to: start + span.to,
                    line: number,
                    expression: expression.to_string(),
                });
            }
        }
        start += line.len() + 1;
    }
    out
}

/// `content` with each inline expression [`find_inline_expressions`] finds replaced by
/// `value(e)` (Markdown) — or kept as written when it gives `None`. Everything else stays byte
/// for byte.
pub fn replace_inline_expressions<F>(content: &str, mut value: F) -> String
where
    F: FnMut(&InlineExpression) -> Option<String>,
{
    let mut out = String::with_capacity(content.len());
    let mut last = 0;
    for e in find_inline_expressions(content) {
        let Some(text) = value(&e) else {
            continue;
        };
        out.push_str(&content[last..e.from]);
        out.push_str(&text);
        last = e.to;
    }
    out.push_str(&content[last..]);
    out
}

/// Plain text as Markdown that shows it as written: Markdown's punctuation escaped with a
/// backslash (`\*`, `\[`, `\$` …), line breaks as blanks.
pub fn escaped_markdown_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\`*_[]#<>~=|$!{}%".contains(c) {
            out.push('\\');
        }
        out.push(if c == '\n' || c == '\r' { ' ' } else { c });
    }
    out
}
