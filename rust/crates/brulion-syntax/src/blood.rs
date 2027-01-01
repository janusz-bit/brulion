//! Pure-Rust Blood syntax lexer for code blocks and files (`docs/PLUGIN-KERNEL.md`).
//!
//! Recognises Blood keywords, algebraic effect/handler keywords, primitive types, constants,
//! comments (`//`, nested `/* ... */`), strings (`"..."`), character literals (`'a'`), numbers
//! (decimal, hex, binary, octal, floats with separators), and function/identifier tokens.

#![forbid(unsafe_code)]

/// Token category emitted by [`lex_blood_line`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BloodToken {
    Keyword,
    Constant,
    Builtin,
    Function,
    Number,
    String,
    Comment,
}

/// Byte span of a token within a single line of Blood source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BloodSpan {
    /// UTF-8 byte offset within the line.
    pub from: usize,
    /// UTF-8 byte length.
    pub length: usize,
    pub kind: BloodToken,
}

/// Multi-line lexer state carried between lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BloodStateKind {
    #[default]
    Code,
    BlockComment,
    String,
}

/// Packed state between lines for incremental highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BloodState {
    pub kind: BloodStateKind,
    /// Nesting depth for `/* ... */` block comments (clamped to `MAX_COMMENT_DEPTH`).
    pub depth: u8,
}

pub const MAX_COMMENT_DEPTH: u8 = 63;

impl BloodState {
    pub fn pack(self) -> i32 {
        match self.kind {
            BloodStateKind::Code => 0,
            BloodStateKind::BlockComment => 1 | (i32::from(self.depth.min(MAX_COMMENT_DEPTH)) << 2),
            BloodStateKind::String => 2,
        }
    }

    pub fn unpack(bits: i32) -> Self {
        match bits & 0b11 {
            1 => BloodState {
                kind: BloodStateKind::BlockComment,
                depth: ((bits >> 2) & 0x3f) as u8,
            },
            2 => BloodState {
                kind: BloodStateKind::String,
                depth: 0,
            },
            _ => BloodState::default(),
        }
    }
}

pub fn blood_token_name(kind: BloodToken) -> &'static str {
    match kind {
        BloodToken::Keyword => "keyword",
        BloodToken::Constant => "constant",
        BloodToken::Builtin => "builtin",
        BloodToken::Function => "function",
        BloodToken::Number => "number",
        BloodToken::String => "string",
        BloodToken::Comment => "comment",
    }
}

pub fn is_blood_language(language: &str) -> bool {
    matches!(
        language.trim().to_ascii_lowercase().as_str(),
        "blood" | "bl"
    )
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "as" | "break"
            | "const"
            | "continue"
            | "crate"
            | "deep"
            | "effect"
            | "else"
            | "enum"
            | "extern"
            | "fn"
            | "for"
            | "handler"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "mut"
            | "op"
            | "perform"
            | "pub"
            | "ref"
            | "resume"
            | "return"
            | "shallow"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "with"
            | "handle"
            | "pure"
            | "linear"
            | "affine"
            | "region"
            | "module"
    )
}

fn is_constant(word: &str) -> bool {
    matches!(word, "true" | "false" | "None" | "Some" | "Ok" | "Err")
}

fn is_builtin(word: &str) -> bool {
    matches!(
        word,
        "bool"
            | "char"
            | "str"
            | "String"
            | "Vec"
            | "Option"
            | "Result"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "f32"
            | "f64"
            | "unit"
            | "never"
            | "Self"
            | "println"
            | "print"
            | "eprintln"
            | "assert"
            | "panic"
            | "brulion"
    )
}

/// Lexes a single line of Blood source, updating `state` for subsequent lines.
pub fn lex_blood_line(line: &str, state: &mut BloodState) -> Vec<BloodSpan> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = Vec::new();

    if state.kind == BloodStateKind::BlockComment {
        let start = i;
        while i < len {
            if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                state.depth = state.depth.saturating_add(1).min(MAX_COMMENT_DEPTH);
                i += 2;
            } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                i += 2;
                if state.depth <= 1 {
                    state.kind = BloodStateKind::Code;
                    state.depth = 0;
                    break;
                }
                state.depth -= 1;
            } else {
                i += 1;
            }
        }
        if i > start {
            out.push(BloodSpan {
                from: start,
                length: i - start,
                kind: BloodToken::Comment,
            });
        }
    } else if state.kind == BloodStateKind::String {
        let start = i;
        while i < len {
            if bytes[i] == b'\\' && i + 1 < len {
                i += 2;
            } else if bytes[i] == b'"' {
                i += 1;
                state.kind = BloodStateKind::Code;
                break;
            } else {
                i += 1;
            }
        }
        if i > start {
            out.push(BloodSpan {
                from: start,
                length: i - start,
                kind: BloodToken::String,
            });
        }
    }

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment `//`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            out.push(BloodSpan {
                from: i,
                length: len - i,
                kind: BloodToken::Comment,
            });
            break;
        }
        // Nested block comment `/* ... */`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            let mut depth: u8 = 1;
            let mut closed = false;
            while i < len {
                if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth = depth.saturating_add(1).min(MAX_COMMENT_DEPTH);
                    i += 2;
                } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    if depth <= 1 {
                        closed = true;
                        break;
                    }
                    depth -= 1;
                } else {
                    i += 1;
                }
            }
            if !closed {
                state.kind = BloodStateKind::BlockComment;
                state.depth = depth;
            }
            out.push(BloodSpan {
                from: start,
                length: i - start,
                kind: BloodToken::Comment,
            });
            continue;
        }
        // Double-quoted string literal
        if b == b'"' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    closed = true;
                    break;
                } else {
                    i += 1;
                }
            }
            if !closed {
                state.kind = BloodStateKind::String;
            }
            out.push(BloodSpan {
                from: start,
                length: i - start,
                kind: BloodToken::String,
            });
            continue;
        }
        // Character literal `'a'` / `'\n'`
        if b == b'\'' {
            let start = i;
            i += 1;
            if i < len && bytes[i] == b'\\' {
                i += 1;
                if i < len {
                    i += 1;
                }
            } else if i < len {
                // Advance one UTF-8 character safely
                let ch = line[i..].chars().next().unwrap_or('\0');
                i += ch.len_utf8();
            }
            if i < len && bytes[i] == b'\'' {
                i += 1;
                out.push(BloodSpan {
                    from: start,
                    length: i - start,
                    kind: BloodToken::String,
                });
            }
            continue;
        }
        // Number literal
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                if bytes[i] == b'.' && i + 1 < len && bytes[i + 1] == b'.' {
                    break;
                }
                i += 1;
            }
            out.push(BloodSpan {
                from: start,
                length: i - start,
                kind: BloodToken::Number,
            });
            continue;
        }
        // Identifiers, keywords, builtins, constants, function calls
        if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < len && is_ident_cont(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if is_keyword(word) {
                Some(BloodToken::Keyword)
            } else if is_constant(word) {
                Some(BloodToken::Constant)
            } else if is_builtin(word) {
                Some(BloodToken::Builtin)
            } else if i < len && (bytes[i] == b'(' || bytes[i] == b'!') {
                Some(BloodToken::Function)
            } else {
                None
            };
            if let Some(kind) = kind {
                out.push(BloodSpan {
                    from: start,
                    length: i - start,
                    kind,
                });
            }
            continue;
        }
        // Advance one UTF-8 scalar safely for non-ASCII identifiers/punctuation
        let ch = line[i..].chars().next().unwrap_or('\0');
        i += ch.len_utf8();
    }

    out
}

/// Lexes an entire multi-line Blood snippet.
pub fn lex_blood(source: &str) -> Vec<Vec<BloodSpan>> {
    let mut state = BloodState::default();
    source
        .split('\n')
        .map(|line| lex_blood_line(line, &mut state))
        .collect()
}
