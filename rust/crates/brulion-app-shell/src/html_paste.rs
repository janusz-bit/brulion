//! `editor.pasteHtml`: rich text from the clipboard (`text/html`) to Markdown for the editor.
//!
//! Pure and vault-free (it works before a notebook is open, in the desktop app, on Android and in
//! the browser). The HTML is untrusted: [`brulion_io::htmlmarkdown::pasted_html_to_markdown`]
//! parses it without loading anything, keeps only http(s) and mailto links and absolute http(s)
//! pictures, and escapes text so it never becomes raw HTML. The checks run in this order:
//!
//! 1. more than [`MAX_PASTE_HTML_BYTES`] of HTML or of text: `tooLarge`;
//! 2. Brulion's own copy: `ownCopy` (its text is the Markdown it was made from);
//! 3. plain text that already reads as Markdown (Obsidian, a code editor): `textIsMarkdown`;
//! 4. conversion; nothing left: `empty`;
//! 5. the Markdown says nothing the plain text does not (the same words once its escapes are
//!    gone — a code editor's coloured spans): `noStructure`, so the plain text keeps its
//!    indentation and gains no backslashes;
//! 6. otherwise `converted`, without the trailing line break.
//!
//! In the cases other than `converted` the editor keeps the plain text.

use brulion_app_editor::controller::selection::{is_own_html, looks_like_markdown};
use brulion_io::htmlmarkdown::pasted_html_to_markdown;

use crate::protocol::{EditorPasteHtmlParams, EditorPasteHtmlResult, PasteHtmlOutcome};

/// The most HTML (and the most plain text) one paste converts, in UTF-8 bytes.
pub const MAX_PASTE_HTML_BYTES: usize = 4 * 1024 * 1024;

/// Answer `editor.pasteHtml`.
pub fn paste_html(params: &EditorPasteHtmlParams) -> EditorPasteHtmlResult {
    let answer = |outcome| EditorPasteHtmlResult {
        outcome,
        markdown: None,
        dropped_images: 0,
    };
    if params.html.len() > MAX_PASTE_HTML_BYTES || params.text.len() > MAX_PASTE_HTML_BYTES {
        return answer(PasteHtmlOutcome::TooLarge);
    }
    if is_own_html(&params.html) {
        return answer(PasteHtmlOutcome::OwnCopy);
    }
    if !params.text.trim().is_empty() && looks_like_markdown(&params.text) {
        return answer(PasteHtmlOutcome::TextIsMarkdown);
    }
    let pasted = pasted_html_to_markdown(&params.html);
    let dropped_images = u32::try_from(pasted.dropped_images).unwrap_or(u32::MAX);
    let markdown = pasted.markdown.trim_end_matches('\n');
    if markdown.trim().is_empty() {
        return EditorPasteHtmlResult {
            dropped_images,
            ..answer(PasteHtmlOutcome::Empty)
        };
    }
    if same_words(&without_escapes(markdown), &params.text) {
        return EditorPasteHtmlResult {
            dropped_images,
            ..answer(PasteHtmlOutcome::NoStructure)
        };
    }
    EditorPasteHtmlResult {
        outcome: PasteHtmlOutcome::Converted,
        markdown: Some(markdown.to_owned()),
        dropped_images,
    }
}

/// `markdown` without the backslashes that escape ASCII punctuation.
fn without_escapes(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut chars = markdown.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation) {
            continue;
        }
        out.push(c);
    }
    out
}

/// Whether two texts hold the same words in the same order (any run of whitespace is one break).
fn same_words(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_go_but_other_backslashes_stay() {
        assert_eq!(without_escapes(r"\# a \* b \ż c\\d"), r"# a * b \ż c\d");
    }

    #[test]
    fn words_ignore_how_they_are_spaced() {
        assert!(same_words("a  b\n\tc", " a b c "));
        assert!(!same_words("a b", "a  bc"));
        assert!(same_words("", "  "));
    }
}
