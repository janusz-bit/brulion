//! Syntax colours of a code block in a chat answer — the logic of `CodeHighlighter`
//! (`src/app/codefiles/codehighlighter.cpp`, docs/UI.md "AI chat"). The `QSyntaxHighlighter` and
//! the `QTextDocument` are the facade's (C++ until Phase 9): it asks [`CodeHighlighter::set_text`]
//! what to write into the document ([`TextChange`]) and calls [`CodeHighlighter::highlight_block`]
//! for each block Qt wants coloured, with the state of the block before it.
//!
//! A text that only grows (the usual stream) is appended, and Qt lexes again only its last line
//! and the new ones, each starting in the state the line before left (`QTextBlock::userState`).
//! Spans are byte ranges of the line (R5); the facade converts them to UTF-16.

use brulion_codefiles::{
    CodeSpan, CodeState, CodeToken, code_token_name, language_for_fence, lex_code_line,
};
use brulion_util::colors::parse_color;
use std::collections::HashMap;

/// Every token kind, in the order the C++ builds its formats.
pub const ALL_TOKENS: [CodeToken; 15] = [
    CodeToken::Keyword,
    CodeToken::Type,
    CodeToken::Constant,
    CodeToken::Builtin,
    CodeToken::Function,
    CodeToken::Number,
    CodeToken::String,
    CodeToken::Comment,
    CodeToken::Preprocessor,
    CodeToken::Tag,
    CodeToken::Attribute,
    CodeToken::Property,
    CodeToken::Variable,
    CodeToken::Inserted,
    CodeToken::Deleted,
];

/// How a kind of token is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenFormat {
    /// The foreground colour as "#rrggbb" ("#aarrggbb" when not opaque); `None`: the text's own.
    pub colour: Option<String>,
    /// Comments are set in italics.
    pub italic: bool,
}

/// A run of added or removed lines of a diff (0-based lines).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tint {
    pub from: usize,
    pub count: usize,
    /// "inserted" or "deleted".
    pub kind: &'static str,
}

/// What the facade writes into the `QTextDocument`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextChange {
    /// The document already holds the text.
    None,
    /// This is added at the end.
    Append(String),
    /// The document's whole text is this.
    Replace(String),
}

/// The state of the block before the first one (-1) and a state packed as `QTextBlock::userState`.
pub const NO_STATE: i32 = -1;

/// `CodeState` as a block's user state.
pub fn pack_state(state: CodeState) -> i32 {
    (i32::from(state.kind) << 16) | i32::from(state.data)
}

/// The state a block's user state holds (-1, a block not lexed yet: nothing open).
pub fn unpack_state(state: i32) -> CodeState {
    if state < 0 {
        return CodeState::default();
    }
    CodeState {
        kind: (state >> 16) as u8,
        data: (state & 0xffff) as u16,
    }
}

/// A chat answer's code block.
#[derive(Debug, Default)]
pub struct CodeHighlighter {
    language: String,
    lexer: String,
    text: String,
    /// The text the document holds (what the last write left).
    written: String,
    palette: HashMap<String, String>,
    formats: HashMap<CodeToken, TokenFormat>,
    tints: Vec<Tint>,
    lines_lexed: usize,
}

impl CodeHighlighter {
    pub fn new() -> Self {
        Self::default()
    }

    /// A document was attached holding `document_text`: the counting starts again and the text is
    /// written into it.
    pub fn attach(&mut self, document_text: &str) -> TextChange {
        self.lines_lexed = 0;
        self.written = document_text.to_string();
        self.write_text()
    }

    /// No document any more.
    pub fn detach(&mut self) {
        self.lines_lexed = 0;
        self.written.clear();
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    /// `language_for_fence` of the language ("" no colours).
    pub fn lexer(&self) -> &str {
        &self.lexer
    }

    /// The fence's language; true when the lexer changed (the facade then re-highlights; the
    /// tints are up to date).
    pub fn set_language(&mut self, language: &str) -> bool {
        if self.language == language {
            return false;
        }
        self.language = language.to_string();
        let lexer = language_for_fence(language);
        let relex = lexer != self.lexer;
        self.lexer = lexer;
        if relex {
            self.update_tints();
        }
        relex
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The block's text; what to write into the document.
    pub fn set_text(&mut self, text: &str) -> TextChange {
        if self.text == text {
            return TextChange::None;
        }
        self.text = text.to_string();
        self.write_text()
    }

    fn write_text(&mut self) -> TextChange {
        let mut change = TextChange::None;
        if self.written != self.text {
            change = if !self.written.is_empty() && self.text.starts_with(&self.written) {
                // The stream grew: append (Qt lexes the blocks that changed, the last line and
                // the new ones, and goes on only while a line's state changes).
                TextChange::Append(self.text[self.written.len()..].to_string())
            } else {
                TextChange::Replace(self.text.clone())
            };
            self.written = self.text.clone();
        }
        self.update_tints();
        change
    }

    /// `{token name: colour text}`: a kind without a valid colour keeps the text's colour
    /// ("comment" is set in italics anyway). The facade re-highlights.
    pub fn set_palette(&mut self, palette: HashMap<String, String>) -> bool {
        if self.palette == palette {
            return false;
        }
        self.palette = palette;
        self.rebuild_formats();
        true
    }

    fn rebuild_formats(&mut self) {
        self.formats.clear();
        for kind in ALL_TOKENS {
            let colour = self
                .palette
                .get(code_token_name(kind))
                .and_then(|v| parse_color(v))
                .map(|c| brulion_util::colors::color_hex(&c));
            let italic = kind == CodeToken::Comment;
            if colour.is_some() || italic {
                self.formats.insert(kind, TokenFormat { colour, italic });
            }
        }
    }

    /// The format of a kind of token (`None`: drawn as the text).
    pub fn format_of(&self, kind: CodeToken) -> Option<&TokenFormat> {
        self.formats.get(&kind)
    }

    /// `highlightBlock(line)`: the coloured spans of the line (byte ranges, with the format each
    /// is drawn in) and the state the block leaves, for `previous_state` (the block before's;
    /// [`NO_STATE`] for the first).
    pub fn highlight_block(
        &mut self,
        line: &str,
        previous_state: i32,
    ) -> (Vec<(CodeSpan, TokenFormat)>, i32) {
        self.lines_lexed += 1;
        let mut state = unpack_state(previous_state);
        if self.lexer.is_empty() {
            return (Vec::new(), NO_STATE);
        }
        let mut out = Vec::new();
        for span in lex_code_line(&self.lexer, line, &mut state) {
            if let Some(format) = self.formats.get(&span.kind) {
                out.push((span, format.clone()));
            }
        }
        (out, pack_state(state))
    }

    pub fn tints(&self) -> &[Tint] {
        &self.tints
    }

    /// Lines lexed since the document was attached (a growing text lexes only what is new).
    pub fn lines_lexed(&self) -> usize {
        self.lines_lexed
    }

    fn update_tints(&mut self) {
        self.tints = diff_tints(&self.lexer, &self.text);
    }
}

fn close(out: &mut Vec<Tint>, from: Option<usize>, sign: Option<char>, end: usize) {
    if let Some(from) = from {
        out.push(Tint {
            from,
            count: end - from,
            kind: if sign == Some('+') {
                "inserted"
            } else {
                "deleted"
            },
        });
    }
}

/// The runs of added / removed lines of `text` lexed as `language` ("diff" only, else none); a
/// file's header, "--- a/x" / "+++ b/x", is no change.
pub fn diff_tints(language: &str, text: &str) -> Vec<Tint> {
    let mut out = Vec::new();
    if language != "diff" {
        return out;
    }
    let mut line = 0usize;
    let mut run_from: Option<usize> = None;
    let mut run_sign: Option<char> = None;
    let mut at = 0usize;
    loop {
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
        let l = &text[at..end];
        let header = l.starts_with("+++ ") || l.starts_with("--- ") || l == "+++" || l == "---";
        let sign = match l.chars().next() {
            Some(c @ ('+' | '-')) if !header => Some(c),
            _ => None,
        };
        if sign != run_sign {
            close(&mut out, run_from, run_sign, line);
            run_from = sign.map(|_| line);
            run_sign = sign;
        }
        at = end + 1;
        line += 1;
        if at > text.len() {
            break;
        }
    }
    close(&mut out, run_from, run_sign, line);
    out
}
