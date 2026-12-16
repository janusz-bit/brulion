//! Syntax colours for code in notes — the port of the C++ core module `syntax`
//! (`src/core/syntax`). It holds the Luau lexer ([`luau`]).

#![forbid(unsafe_code)]

pub mod luau;

pub use luau::{
    LuauSpan, LuauState, LuauStateKind, LuauToken, MAX_PACKED_LEVEL, is_luau_language, lex_luau,
    lex_luau_line, luau_token_name,
};
