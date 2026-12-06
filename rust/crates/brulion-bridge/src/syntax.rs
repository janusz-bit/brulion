//! Syntax colours of code in notes (brulion-syntax) across the bridge: `lexLuauLine`, `lexLuau`,
//! `luauTokenName` and `isLuauLanguage` in src/core/syntax/luau.cpp are facades over these.
//! Spans cross as UTF-8 byte offsets (R5); the facade converts them to the QString's UTF-16
//! positions (`bridge::Utf8Text`).

use brulion_syntax as syntax;

#[cxx::bridge(namespace = "brulion::rs::syntax")]
mod ffi {
    /// A span's kind.
    #[derive(Debug)]
    #[repr(u8)]
    enum LuauToken {
        Keyword = 0,
        Constant = 1,
        Builtin = 2,
        Api = 3,
        Function = 4,
        Number = 5,
        String = 6,
        Interpolation = 7,
        Comment = 8,
    }

    /// What a line leaves open for the next one.
    #[derive(Debug)]
    #[repr(u8)]
    enum LuauStateKind {
        Code = 0,
        LongString = 1,
        LongComment = 2,
        Backtick = 3,
    }

    /// A line's state: its kind and the `=` count of a long bracket.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct LuauState {
        kind: LuauStateKind,
        level: i32,
    }

    /// One coloured span: `length` bytes from the byte offset `from`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct LuauSpan {
        from: usize,
        length: usize,
        kind: LuauToken,
    }

    /// A line's spans and the state the next line starts in.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct LineSpans {
        spans: Vec<LuauSpan>,
        state: LuauState,
    }

    extern "Rust" {
        /// The coloured spans of `line` (no line break in it) starting in `state`.
        fn lex_luau_line(line: &str, state: LuauState) -> LineSpans;
        /// The spans of a whole text (lines separated by \n, \r\n or \r), positions in the text.
        fn lex_luau(text: &str) -> Vec<LuauSpan>;
        fn luau_token_name(kind: LuauToken) -> String;
        /// True for a fence language that is Luau code: "luau", "lua" (any case).
        fn is_luau_language(language: &str) -> bool;
    }
}

use ffi::{LineSpans, LuauSpan, LuauState, LuauStateKind, LuauToken};

fn token_to(kind: syntax::LuauToken) -> LuauToken {
    match kind {
        syntax::LuauToken::Keyword => LuauToken::Keyword,
        syntax::LuauToken::Constant => LuauToken::Constant,
        syntax::LuauToken::Builtin => LuauToken::Builtin,
        syntax::LuauToken::Api => LuauToken::Api,
        syntax::LuauToken::Function => LuauToken::Function,
        syntax::LuauToken::Number => LuauToken::Number,
        syntax::LuauToken::String => LuauToken::String,
        syntax::LuauToken::Interpolation => LuauToken::Interpolation,
        syntax::LuauToken::Comment => LuauToken::Comment,
    }
}

fn token_of(kind: LuauToken) -> syntax::LuauToken {
    match kind {
        LuauToken::Constant => syntax::LuauToken::Constant,
        LuauToken::Builtin => syntax::LuauToken::Builtin,
        LuauToken::Api => syntax::LuauToken::Api,
        LuauToken::Function => syntax::LuauToken::Function,
        LuauToken::Number => syntax::LuauToken::Number,
        LuauToken::String => syntax::LuauToken::String,
        LuauToken::Interpolation => syntax::LuauToken::Interpolation,
        LuauToken::Comment => syntax::LuauToken::Comment,
        _ => syntax::LuauToken::Keyword,
    }
}

fn state_of(state: LuauState) -> syntax::LuauState {
    let kind = match state.kind {
        LuauStateKind::LongString => syntax::LuauStateKind::LongString,
        LuauStateKind::LongComment => syntax::LuauStateKind::LongComment,
        LuauStateKind::Backtick => syntax::LuauStateKind::Backtick,
        _ => syntax::LuauStateKind::Code,
    };
    syntax::LuauState::new(kind, u32::try_from(state.level).unwrap_or(0))
}

fn state_to(state: syntax::LuauState) -> LuauState {
    LuauState {
        kind: match state.kind {
            syntax::LuauStateKind::Code => LuauStateKind::Code,
            syntax::LuauStateKind::LongString => LuauStateKind::LongString,
            syntax::LuauStateKind::LongComment => LuauStateKind::LongComment,
            syntax::LuauStateKind::Backtick => LuauStateKind::Backtick,
        },
        level: i32::try_from(state.level).unwrap_or(i32::MAX),
    }
}

fn span_to(span: syntax::LuauSpan) -> LuauSpan {
    LuauSpan {
        from: span.from,
        length: span.length,
        kind: token_to(span.kind),
    }
}

fn lex_luau_line(line: &str, state: LuauState) -> LineSpans {
    let mut state = state_of(state);
    let spans = syntax::lex_luau_line(line, &mut state)
        .into_iter()
        .map(span_to)
        .collect();
    LineSpans {
        spans,
        state: state_to(state),
    }
}

fn lex_luau(text: &str) -> Vec<LuauSpan> {
    syntax::lex_luau(text).into_iter().map(span_to).collect()
}

fn luau_token_name(kind: LuauToken) -> String {
    syntax::luau_token_name(token_of(kind)).to_owned()
}

fn is_luau_language(language: &str) -> bool {
    syntax::is_luau_language(language)
}
