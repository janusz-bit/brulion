//! Syntax colours for code in notes — pure-Rust Blood lexer ([`blood`]).

#![forbid(unsafe_code)]

pub mod blood;

pub use blood::{
    BloodSpan, BloodState, BloodStateKind, BloodToken, MAX_COMMENT_DEPTH, blood_token_name,
    is_blood_language, lex_blood, lex_blood_line,
};
