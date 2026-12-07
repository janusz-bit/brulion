//! Syntax colours of code for the file viewer (`codefiles/highlight.h`): one line at a time
//! into coloured spans, carrying what a line leaves open (a block comment, a string over lines,
//! an HTML comment, fenced code in Markdown) to the next as a small state. A table of languages
//! drives one lexer for the C family, scripts and the like; markup, JSON, YAML, TOML/INI,
//! Markdown, diffs, .gitignore and CSS have their own; Luau and Lua are `brulion-syntax`'s. The
//! lexers walk UTF-16 units as the C++ does; spans come back as byte ranges (R5).

// (The lexers walk positions as the C++ does: indexes on purpose.)
#![allow(clippy::needless_range_loop)]

use brulion_syntax::{LuauState, LuauStateKind, LuauToken, lex_luau_line};

use crate::languages::{LanguageSpec, Lexer, language_spec};
use crate::qchar::{self, units};
use crate::viewer::language_for_path;

/// A span's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodeToken {
    Keyword,
    /// A built-in type, a capitalised name where a language uses them for types.
    Type,
    /// true, false, null, nil, None …; ALL_CAPS names in some languages.
    Constant,
    /// A standard library function or global.
    Builtin,
    /// A name followed by "(", the name a definition gives.
    Function,
    Number,
    String,
    Comment,
    /// #include, #define; decorators and attributes.
    Preprocessor,
    /// Markup tags; Markdown and INI headings / sections.
    Tag,
    /// Markup attributes.
    Attribute,
    /// JSON / YAML / TOML / INI keys, CSS properties.
    Property,
    /// Shell and Makefile variables, PHP / Perl sigils.
    Variable,
    /// A diff's added line.
    Inserted,
    /// A diff's removed line.
    Deleted,
}

/// A coloured span: a byte range of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeSpan {
    pub from: usize,
    pub length: usize,
    pub kind: CodeToken,
}

/// What a line leaves open for the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct CodeState {
    /// 0 nothing open; the others are the lexer's.
    pub kind: u8,
    pub data: u16,
}

const PLAIN: u8 = 0;
const BLOCK_COMMENT: u8 = 1;
const TRIPLE_STRING: u8 = 2;
const BACKTICK: u8 = 3;
const CPP_RAW: u8 = 4;
const RUST_RAW: u8 = 5;
const NIX_STRING: u8 = 6;
const LUAU_OPEN: u8 = 7;
const MARKUP_COMMENT: u8 = 8;
const MARKUP_TAG: u8 = 9;
const MARKDOWN_FENCE: u8 = 10;
const CDATA: u8 = 11;

/// The longest part of a line lexed (UTF-16 units).
const MAX_LEXED_LENGTH: usize = 10_000;

fn st(kind: u8, data: u16) -> CodeState {
    CodeState { kind, data }
}

#[derive(Default)]
struct Out {
    /// (from, length, kind) in UTF-16 units.
    spans: Vec<(usize, usize, CodeToken)>,
}

impl Out {
    fn add(&mut self, from: usize, to: usize, kind: CodeToken) {
        if to <= from {
            return;
        }
        if let Some(last) = self.spans.last_mut()
            && last.2 == kind
            && last.0 + last.1 == from
        {
            last.1 += to - from;
            return;
        }
        self.spans.push((from, to - from, kind));
    }
}

const fn u(c: u8) -> u16 {
    c as u16
}

fn starts_at(line: &[u16], i: usize, what: &[u16]) -> bool {
    qchar::starts_at(line, i, what)
}

fn is_ident_start(c: u16) -> bool {
    qchar::is_letter(c) || c == u(b'_')
}

fn is_ident_char(c: u16) -> bool {
    qchar::is_letter_or_number(c) || c == u(b'_') || qchar::is_mark(c)
}

fn skip_spaces(line: &[u16], mut i: usize) -> usize {
    while i < line.len() && qchar::is_space(line[i]) {
        i += 1;
    }
    i
}

fn only_spaces_before(line: &[u16], i: usize) -> bool {
    line[..i].iter().all(|&c| qchar::is_space(c))
}

fn ident_end(line: &[u16], i: usize, dashes: bool) -> usize {
    let n = line.len();
    let mut j = i;
    while j < n
        && (is_ident_char(line[j])
            || (dashes && line[j] == u(b'-') && j + 1 < n && is_ident_char(line[j + 1])))
    {
        j += 1;
    }
    j
}

fn is_hex(c: u16) -> bool {
    qchar::is_digit(c) || (u(b'a')..=u(b'f')).contains(&c) || (u(b'A')..=u(b'F')).contains(&c)
}

fn number_end(line: &[u16], i: usize) -> usize {
    let n = line.len();
    let mut j = i;
    if line[j] == u(b'0') && j + 1 < n && qchar::is_ascii_unit(line[j + 1], "xXbBoO") {
        j += 2;
        while j < n && (is_hex(line[j]) || line[j] == u(b'_') || line[j] == u(b'\'')) {
            j += 1;
        }
    } else {
        let mut dot = false;
        while j < n {
            let c = line[j];
            if qchar::is_digit(c)
                || c == u(b'_')
                || (c == u(b'\'') && j + 1 < n && qchar::is_digit(line[j + 1]))
            {
                j += 1;
            } else if c == u(b'.') && !dot && j + 1 < n && qchar::is_digit(line[j + 1]) {
                dot = true;
                j += 1;
            } else if (c == u(b'e') || c == u(b'E'))
                && j + 1 < n
                && (qchar::is_digit(line[j + 1])
                    || ((line[j + 1] == u(b'+') || line[j + 1] == u(b'-'))
                        && j + 2 < n
                        && qchar::is_digit(line[j + 2])))
            {
                j += 2;
            } else {
                break;
            }
        }
    }
    while j < n && (qchar::is_letter_or_number(line[j]) || line[j] == u(b'_') || line[j] == u(b'%'))
    {
        j += 1;
    }
    j
}

fn string_end(line: &[u16], from: usize, quote: u16, escapes: bool, doubled: bool) -> usize {
    let n = line.len();
    let mut j = from;
    while j < n {
        let c = line[j];
        if escapes && c == u(b'\\') {
            j += 2;
            continue;
        }
        if c == quote {
            if doubled && j + 1 < n && line[j + 1] == quote {
                j += 2;
                continue;
            }
            return j + 1;
        }
        j += 1;
    }
    n
}

fn closing_quote(line: &[u16], from: usize, quote: u16, escapes: bool) -> Option<usize> {
    let mut j = from;
    while j < line.len() {
        if escapes && line[j] == u(b'\\') {
            j += 2;
            continue;
        }
        if line[j] == quote {
            return Some(j + 1);
        }
        j += 1;
    }
    None
}

fn continue_open(s: &LanguageSpec, line: &[u16], from: usize, state: &mut CodeState) -> usize {
    let n = line.len();
    match state.kind {
        BLOCK_COMMENT | MARKUP_COMMENT => {
            let mut depth = i32::from(state.data).max(1);
            let open = units(s.block_open);
            let close = units(s.block_close);
            let mut j = from;
            while j < n {
                if starts_at(line, j, &close) {
                    j += close.len();
                    depth -= 1;
                    if depth == 0 {
                        *state = CodeState::default();
                        return j;
                    }
                } else if s.nested_blocks && starts_at(line, j, &open) {
                    j += open.len();
                    depth += 1;
                } else {
                    j += 1;
                }
            }
            state.data = depth.min(255) as u16;
            n
        }
        TRIPLE_STRING => {
            let q = state.data;
            let close = [q, q, q];
            let mut j = from;
            while j < n {
                if line[j] == u(b'\\') {
                    j += 2;
                    continue;
                }
                if starts_at(line, j, &close) {
                    *state = CodeState::default();
                    return j + 3;
                }
                j += 1;
            }
            n
        }
        BACKTICK => match closing_quote(line, from, u(b'`'), state.data != 0) {
            None => n,
            Some(end) => {
                *state = CodeState::default();
                end
            }
        },
        CPP_RAW => {
            let len = usize::from(state.data);
            for j in from..n {
                if line[j] != u(b')') || j + 1 + len >= n || line[j + 1 + len] != u(b'"') {
                    continue;
                }
                let ok = line[j + 1..j + 1 + len]
                    .iter()
                    .all(|&k| !qchar::is_space(k) && k != u(b'(') && k != u(b')') && k != u(b'\\'));
                if ok {
                    *state = CodeState::default();
                    return j + 2 + len;
                }
            }
            n
        }
        RUST_RAW => {
            let hashes = usize::from(state.data);
            for j in from..n {
                if line[j] != u(b'"') {
                    continue;
                }
                let mut k = j + 1;
                while k < n && k - j - 1 < hashes && line[k] == u(b'#') {
                    k += 1;
                }
                if k - j - 1 == hashes {
                    *state = CodeState::default();
                    return k;
                }
            }
            n
        }
        NIX_STRING => {
            let mut j = from;
            while j + 1 < n {
                if line[j] != u(b'\'') || line[j + 1] != u(b'\'') {
                    j += 1;
                    continue;
                }
                if j + 2 < n && qchar::is_ascii_unit(line[j + 2], "$'\\") {
                    j += 3;
                    continue;
                }
                *state = CodeState::default();
                return j + 2;
            }
            n
        }
        CDATA => match qchar::index_of(line, &units("]]>"), from) {
            None => n,
            Some(end) => {
                *state = CodeState::default();
                end + 3
            }
        },
        _ => {
            *state = CodeState::default();
            from
        }
    }
}

fn open_kind(kind: u8) -> CodeToken {
    if kind == BLOCK_COMMENT || kind == MARKUP_COMMENT {
        CodeToken::Comment
    } else {
        CodeToken::String
    }
}

fn variable_end(line: &[u16], i: usize) -> usize {
    let n = line.len();
    if i + 1 >= n {
        return i + 1;
    }
    let c = line[i + 1];
    if c == u(b'{') {
        return qchar::index_of_unit(line, u(b'}'), i + 2).map_or(n, |close| close + 1);
    }
    if c == u(b'(') {
        let mut j = i + 2;
        while j < n
            && j - i < 48
            && (is_ident_char(line[j]) || line[j] == u(b'.') || line[j] == u(b'-'))
        {
            j += 1;
        }
        return if j < n && line[j] == u(b')') {
            j + 1
        } else {
            i + 2
        };
    }
    if is_ident_char(c) {
        return ident_end(line, i + 1, false);
    }
    if qchar::is_ascii_unit(c, "@#?$!*-") {
        return i + 2;
    }
    i + 1
}

fn all_caps(word: &[u16]) -> bool {
    let mut letter = false;
    for &c in word {
        if qchar::is_lower(c) {
            return false;
        }
        letter = letter || qchar::is_letter(c);
    }
    letter && word.len() >= 2
}

fn quotes_contain(s: &LanguageSpec, c: u16) -> bool {
    qchar::is_ascii_unit(c, s.quotes)
}

fn eq(word: &[u16], what: &str) -> bool {
    word.iter().copied().eq(what.encode_utf16())
}

fn lex_code(s: &LanguageSpec, line: &[u16], state: &mut CodeState, out: &mut Out) {
    let n = line.len();
    let mut i = 0;
    if state.kind != PLAIN {
        let kind = state.kind;
        i = continue_open(s, line, 0, state);
        out.add(0, i, open_kind(kind));
    }
    let block_open = units(s.block_open);
    let line_comments: Vec<Vec<u16>> = s.line_comments.iter().map(|c| units(c)).collect();
    let mut last_keyword = String::new();
    while i < n {
        let c = line[i];
        if qchar::is_space(c) {
            i += 1;
            continue;
        }
        let mut comment = false;
        for (start, text) in line_comments.iter().zip(&s.line_comments) {
            if !starts_at(line, i, start) {
                continue;
            }
            if s.hash_comment_at_word_start
                && *text == "#"
                && i > 0
                && !qchar::is_space(line[i - 1])
            {
                continue;
            }
            comment = true;
            break;
        }
        if comment {
            out.add(i, n, CodeToken::Comment);
            return;
        }
        if starts_at(line, i, &block_open) {
            *state = st(BLOCK_COMMENT, 1);
            let end = continue_open(s, line, i + block_open.len(), state);
            out.add(i, end, CodeToken::Comment);
            i = end;
            continue;
        }
        if s.hash_preprocessor && c == u(b'#') && only_spaces_before(line, i) {
            let mut j = skip_spaces(line, i + 1);
            let word_start = j;
            j = ident_end(line, j, false);
            out.add(i, j, CodeToken::Preprocessor);
            let directive = &line[word_start..j];
            if eq(directive, "include") || eq(directive, "import") {
                let k = skip_spaces(line, j);
                if k < n && (line[k] == u(b'<') || line[k] == u(b'"')) {
                    let close_char = if line[k] == u(b'<') { u(b'>') } else { u(b'"') };
                    let end = qchar::index_of_unit(line, close_char, k + 1).map_or(n, |c| c + 1);
                    out.add(k, end, CodeToken::String);
                    j = end;
                }
            }
            i = j;
            continue;
        }
        if s.rust_attributes
            && c == u(b'#')
            && i + 1 < n
            && (line[i + 1] == u(b'[')
                || (line[i + 1] == u(b'!') && i + 2 < n && line[i + 2] == u(b'[')))
        {
            let end = qchar::index_of_unit(line, u(b']'), i).map_or(n, |c| c + 1);
            out.add(i, end, CodeToken::Preprocessor);
            i = end;
            continue;
        }
        if s.decorators && c == u(b'@') && i + 1 < n && is_ident_start(line[i + 1]) {
            let mut j = ident_end(line, i + 1, false);
            while j + 1 < n && line[j] == u(b'.') && is_ident_start(line[j + 1]) {
                j = ident_end(line, j + 1, false);
            }
            out.add(i, j, CodeToken::Preprocessor);
            i = j;
            continue;
        }
        if s.triple_quotes && quotes_contain(s, c) && starts_at(line, i, &[c, c, c]) {
            *state = st(TRIPLE_STRING, c);
            let end = continue_open(s, line, i + 3, state);
            out.add(i, end, CodeToken::String);
            i = end;
            continue;
        }
        if s.backtick_strings && c == u(b'`') {
            let close = closing_quote(line, i + 1, u(b'`'), s.backtick_escapes);
            if close.is_none() {
                *state = st(BACKTICK, u16::from(s.backtick_escapes));
            }
            let end = close.unwrap_or(n);
            out.add(i, end, CodeToken::String);
            i = end;
            continue;
        }
        if s.nix_strings && c == u(b'\'') && i + 1 < n && line[i + 1] == u(b'\'') {
            *state = st(NIX_STRING, 0);
            let end = continue_open(s, line, i + 2, state);
            out.add(i, end, CodeToken::String);
            i = end;
            continue;
        }
        if quotes_contain(s, c) {
            if s.lifetimes && c == u(b'\'') {
                let character = (i + 1 < n && line[i + 1] == u(b'\\'))
                    || (i + 2 < n && line[i + 2] == u(b'\''))
                    || (i + 3 < n
                        && qchar::is_high_surrogate(line[i + 1])
                        && line[i + 3] == u(b'\''));
                if !character {
                    let j = ident_end(line, i + 1, false);
                    out.add(i, j, CodeToken::Variable);
                    i = j.max(i + 1);
                    continue;
                }
            }
            let end = string_end(line, i + 1, c, true, s.doubled_quote_escapes);
            out.add(i, end, CodeToken::String);
            i = end;
            continue;
        }
        if s.variables && c == u(b'$') {
            let end = variable_end(line, i);
            if end > i + 1 {
                out.add(i, end, CodeToken::Variable);
            }
            i = end;
            continue;
        }
        if s.sigils
            && (c == u(b'$') || c == u(b'@') || c == u(b'%'))
            && i + 1 < n
            && is_ident_start(line[i + 1])
            && (c == u(b'$') || i == 0 || !is_ident_char(line[i - 1]))
        {
            let end = ident_end(line, i + 1, false);
            out.add(i, end, CodeToken::Variable);
            i = end;
            continue;
        }
        if s.backslash_commands && c == u(b'\\') {
            let mut j = i + 1;
            while j < n && qchar::is_letter(line[j]) {
                j += 1;
            }
            if j == i + 1 && j < n {
                j += 1;
            }
            out.add(i, j, CodeToken::Keyword);
            i = j;
            continue;
        }
        if qchar::is_digit(c) || (c == u(b'.') && i + 1 < n && qchar::is_digit(line[i + 1])) {
            let end = number_end(line, i);
            out.add(i, end, CodeToken::Number);
            i = end;
            continue;
        }
        if is_ident_start(c) {
            let j = ident_end(line, i, s.dash_in_names);
            let word = &line[i..j];
            if s.cpp_raw_strings
                && j < n
                && line[j] == u(b'"')
                && ["R", "u8R", "uR", "UR", "LR"].iter().any(|w| eq(word, w))
                && let Some(paren) = qchar::index_of_unit(line, u(b'('), j + 1)
                && paren - j - 1 <= 16
            {
                *state = st(CPP_RAW, (paren - j - 1) as u16);
                let end = continue_open(s, line, paren + 1, state);
                out.add(i, end, CodeToken::String);
                i = end;
                continue;
            }
            if s.rust_raw_strings
                && (eq(word, "r") || eq(word, "br"))
                && j < n
                && (line[j] == u(b'#') || line[j] == u(b'"'))
            {
                let mut k = j;
                while k < n && line[k] == u(b'#') {
                    k += 1;
                }
                if k < n && line[k] == u(b'"') {
                    *state = st(RUST_RAW, (k - j) as u16);
                    let end = continue_open(s, line, k + 1, state);
                    out.add(i, end, CodeToken::String);
                    i = end;
                    continue;
                }
            }
            if j < n
                && quotes_contain(s, line[j])
                && word.len() <= 2
                && word.iter().all(|&p| qchar::is_ascii_unit(p, "rRbBfFuUL8"))
            {
                out.add(i, j, CodeToken::String);
                i = j;
                continue;
            }
            let word_text = qchar::text(word);
            let key = if s.case_insensitive {
                qchar::text(&word.iter().map(|&c| qchar::to_lower(c)).collect::<Vec<_>>())
            } else {
                word_text
            };
            let definer = std::mem::take(&mut last_keyword);
            let kind = if s.keywords.contains(&key) {
                last_keyword = key.clone();
                Some(CodeToken::Keyword)
            } else if s.colon_properties
                && j < n
                && line[j] == u(b':')
                && !(j + 1 < n && line[j + 1] == u(b':'))
            {
                Some(CodeToken::Property)
            } else if s.types.contains(&key) {
                Some(CodeToken::Type)
            } else if s.constants.contains(&key) {
                Some(CodeToken::Constant)
            } else if s.builtins.contains(&key) {
                Some(CodeToken::Builtin)
            } else if !definer.is_empty() && s.function_definers.contains(&definer) {
                Some(CodeToken::Function)
            } else if !definer.is_empty() && s.type_definers.contains(&definer) {
                Some(CodeToken::Type)
            } else if skip_spaces(line, j) < n && line[skip_spaces(line, j)] == u(b'(') {
                Some(CodeToken::Function)
            } else if s.upper_constants && all_caps(word) {
                Some(CodeToken::Constant)
            } else if s.capital_types && qchar::is_upper(word[0]) {
                Some(CodeToken::Type)
            } else {
                None
            };
            if let Some(kind) = kind {
                out.add(i, j, kind);
            }
            i = j;
            continue;
        }
        i += 1;
    }
}

fn lex_tag_body(line: &[u16], mut i: usize, state: &mut CodeState, out: &mut Out) -> usize {
    let n = line.len();
    let mut after_equals = false;
    while i < n {
        let c = line[i];
        if qchar::is_space(c) {
            i += 1;
            continue;
        }
        if c == u(b'>') {
            out.add(i, i + 1, CodeToken::Tag);
            *state = CodeState::default();
            return i + 1;
        }
        if (c == u(b'/') || c == u(b'?')) && i + 1 < n && line[i + 1] == u(b'>') {
            out.add(i, i + 2, CodeToken::Tag);
            *state = CodeState::default();
            return i + 2;
        }
        if c == u(b'"') || c == u(b'\'') {
            let end = string_end(line, i + 1, c, false, false);
            out.add(i, end, CodeToken::String);
            i = end;
            after_equals = false;
            continue;
        }
        if c == u(b'=') {
            after_equals = true;
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n
            && !qchar::is_space(line[j])
            && !qchar::is_ascii_unit(line[j], "=>\"'")
            && !(line[j] == u(b'/') && j + 1 < n && line[j + 1] == u(b'>'))
        {
            j += 1;
        }
        if j == i {
            j = i + 1;
        }
        out.add(
            i,
            j,
            if after_equals {
                CodeToken::String
            } else {
                CodeToken::Attribute
            },
        );
        after_equals = false;
        i = j;
    }
    n
}

fn lex_markup(s: &LanguageSpec, line: &[u16], state: &mut CodeState, out: &mut Out) {
    let n = line.len();
    let mut i = 0;
    if state.kind == MARKUP_COMMENT || state.kind == CDATA {
        let kind = state.kind;
        i = continue_open(s, line, 0, state);
        out.add(
            0,
            i,
            if kind == CDATA {
                CodeToken::String
            } else {
                CodeToken::Comment
            },
        );
    } else if state.kind == MARKUP_TAG {
        i = lex_tag_body(line, 0, state, out);
    }
    while i < n {
        let c = line[i];
        if c == u(b'<') {
            if starts_at(line, i, &units("<!--")) {
                *state = st(MARKUP_COMMENT, 1);
                let end = continue_open(s, line, i + 4, state);
                out.add(i, end, CodeToken::Comment);
                i = end;
                continue;
            }
            if starts_at(line, i, &units("<![CDATA[")) {
                *state = st(CDATA, 0);
                let end = continue_open(s, line, i + 9, state);
                out.add(i, end, CodeToken::String);
                i = end;
                continue;
            }
            if i + 1 < n && (line[i + 1] == u(b'!') || line[i + 1] == u(b'?')) {
                let end = qchar::index_of_unit(line, u(b'>'), i).map_or(n, |c| c + 1);
                out.add(i, end, CodeToken::Preprocessor);
                i = end;
                continue;
            }
            let mut j = i + 1;
            if j < n && line[j] == u(b'/') {
                j += 1;
            }
            let name_start = j;
            while j < n && (is_ident_char(line[j]) || qchar::is_ascii_unit(line[j], ":.-")) {
                j += 1;
            }
            if j > name_start {
                out.add(i, j, CodeToken::Tag);
                *state = st(MARKUP_TAG, 0);
                i = lex_tag_body(line, j, state, out);
                continue;
            }
            i += 1;
            continue;
        }
        if c == u(b'&') {
            let mut j = i + 1;
            while j < n
                && j - i <= 12
                && (qchar::is_letter_or_number(line[j]) || line[j] == u(b'#'))
            {
                j += 1;
            }
            if j < n && j > i + 1 && line[j] == u(b';') {
                out.add(i, j + 1, CodeToken::Constant);
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
}

fn scalar_kind(s: &LanguageSpec, word: &[u16]) -> Option<CodeToken> {
    if word.is_empty() {
        return None;
    }
    let text = qchar::text(word);
    if s.constants.contains(&text) {
        return Some(CodeToken::Constant);
    }
    if brulion_qt::to_double(&text).is_some()
        || ((text.starts_with("0x") || text.starts_with("0o") || text.starts_with("0b"))
            && word.len() > 2)
    {
        return Some(CodeToken::Number);
    }
    None
}

fn lex_values(
    s: &LanguageSpec,
    line: &[u16],
    mut i: usize,
    state: &mut CodeState,
    out: &mut Out,
    yaml: bool,
) {
    let n = line.len();
    while i < n {
        let c = line[i];
        if qchar::is_space(c) || qchar::is_ascii_unit(c, ",[]{}=") {
            i += 1;
            continue;
        }
        if (c == u(b'#') || (!yaml && c == u(b';'))) && (i == 0 || qchar::is_space(line[i - 1])) {
            out.add(i, n, CodeToken::Comment);
            return;
        }
        if !yaml
            && s.triple_quotes
            && (c == u(b'"') || c == u(b'\''))
            && starts_at(line, i, &[c, c, c])
        {
            *state = st(TRIPLE_STRING, c);
            let end = continue_open(s, line, i + 3, state);
            out.add(i, end, CodeToken::String);
            i = end;
            continue;
        }
        if c == u(b'"') || c == u(b'\'') {
            let end = string_end(line, i + 1, c, c == u(b'"'), c == u(b'\'') && yaml);
            out.add(i, end, CodeToken::String);
            i = end;
            continue;
        }
        if yaml && (c == u(b'&') || c == u(b'*') || c == u(b'!')) {
            let mut j = i + 1;
            while j < n && !qchar::is_space(line[j]) && !qchar::is_ascii_unit(line[j], ",[]{}") {
                j += 1;
            }
            out.add(
                i,
                j,
                if c == u(b'!') {
                    CodeToken::Type
                } else {
                    CodeToken::Variable
                },
            );
            i = j;
            continue;
        }
        if yaml && (c == u(b'|') || c == u(b'>')) && skip_spaces(line, i + 1) >= n {
            out.add(i, i + 1, CodeToken::Keyword);
            return;
        }
        let mut j = i;
        while j < n && !qchar::is_space(line[j]) && !qchar::is_ascii_unit(line[j], ",[]{}") {
            j += 1;
        }
        if let Some(kind) = scalar_kind(s, &line[i..j]) {
            out.add(i, j, kind);
        }
        i = j;
    }
}

fn lex_json(s: &LanguageSpec, line: &[u16], state: &mut CodeState, out: &mut Out) {
    let n = line.len();
    let mut i = 0;
    if state.kind == BLOCK_COMMENT {
        i = continue_open(s, line, 0, state);
        out.add(0, i, CodeToken::Comment);
    }
    while i < n {
        let c = line[i];
        if starts_at(line, i, &units("//")) {
            out.add(i, n, CodeToken::Comment);
            return;
        }
        if starts_at(line, i, &units("/*")) {
            *state = st(BLOCK_COMMENT, 1);
            let end = continue_open(s, line, i + 2, state);
            out.add(i, end, CodeToken::Comment);
            i = end;
            continue;
        }
        if c == u(b'"') {
            let end = string_end(line, i + 1, u(b'"'), true, false);
            let next = skip_spaces(line, end);
            out.add(
                i,
                end,
                if next < n && line[next] == u(b':') {
                    CodeToken::Property
                } else {
                    CodeToken::String
                },
            );
            i = end;
            continue;
        }
        if qchar::is_digit(c) || (c == u(b'-') && i + 1 < n && qchar::is_digit(line[i + 1])) {
            let end = number_end(line, if c == u(b'-') { i + 1 } else { i });
            out.add(i, end, CodeToken::Number);
            i = end;
            continue;
        }
        if qchar::is_letter(c) {
            let j = ident_end(line, i, false);
            if s.constants.contains(&qchar::text(&line[i..j])) {
                out.add(i, j, CodeToken::Constant);
            }
            i = j;
            continue;
        }
        i += 1;
    }
}

fn lex_yaml(s: &LanguageSpec, line: &[u16], state: &mut CodeState, out: &mut Out) {
    let n = line.len();
    let mut i = skip_spaces(line, 0);
    if i >= n {
        return;
    }
    if line[i] == u(b'#') {
        out.add(i, n, CodeToken::Comment);
        return;
    }
    if i == 0 && (starts_at(line, 0, &units("---")) || starts_at(line, 0, &units("..."))) {
        out.add(0, 3, CodeToken::Keyword);
        lex_values(s, line, 3, state, out, true);
        return;
    }
    while i + 1 < n && line[i] == u(b'-') && line[i + 1] == u(b' ') {
        out.add(i, i + 1, CodeToken::Keyword);
        i = skip_spaces(line, i + 1);
    }
    if i < n && line[i] == u(b'-') && i + 1 == n {
        out.add(i, n, CodeToken::Keyword);
        return;
    }
    let mut key_end: Option<usize> = None;
    let mut value_start = i;
    if i < n && (line[i] == u(b'"') || line[i] == u(b'\'')) {
        let end = string_end(line, i + 1, line[i], line[i] == u(b'"'), false);
        let after = skip_spaces(line, end);
        if after < n
            && line[after] == u(b':')
            && (after + 1 == n || qchar::is_space(line[after + 1]))
        {
            key_end = Some(end);
            value_start = after + 1;
        }
    } else {
        for k in i..n {
            let c = line[k];
            if c == u(b':') && (k + 1 == n || qchar::is_space(line[k + 1])) {
                key_end = Some(k);
                value_start = k + 1;
                break;
            }
            if (c == u(b'#') && k > i && qchar::is_space(line[k - 1]))
                || qchar::is_ascii_unit(c, "\"'{[")
            {
                break;
            }
        }
    }
    if let Some(key_end) = key_end.filter(|&e| e > i) {
        out.add(i, key_end, CodeToken::Property);
    }
    lex_values(s, line, value_start, state, out, true);
}

fn lex_ini(s: &LanguageSpec, line: &[u16], state: &mut CodeState, out: &mut Out) {
    let n = line.len();
    if state.kind == TRIPLE_STRING {
        let i = continue_open(s, line, 0, state);
        out.add(0, i, CodeToken::String);
        if state.kind != PLAIN {
            return;
        }
        lex_values(s, line, i, state, out, false);
        return;
    }
    let i = skip_spaces(line, 0);
    if i >= n {
        return;
    }
    let c = line[i];
    if c == u(b'#') || c == u(b';') {
        out.add(i, n, CodeToken::Comment);
        return;
    }
    if c == u(b'[') {
        let close = match line.iter().rposition(|&x| x == u(b']')) {
            Some(close) if close >= i => close,
            _ => n - 1,
        };
        out.add(i, close + 1, CodeToken::Tag);
        lex_values(s, line, close + 1, state, out, false);
        return;
    }
    let mut eq = None;
    for k in i..n {
        if line[k] == u(b'=') || line[k] == u(b':') {
            eq = Some(k);
            break;
        }
        if line[k] == u(b'"') || line[k] == u(b'\'') {
            break;
        }
    }
    if let Some(eq) = eq.filter(|&e| e > i) {
        let mut key_end = eq;
        while key_end > i && qchar::is_space(line[key_end - 1]) {
            key_end -= 1;
        }
        out.add(i, key_end, CodeToken::Property);
        lex_values(s, line, eq + 1, state, out, false);
        return;
    }
    lex_values(s, line, i, state, out, false);
}

fn lex_markdown_inline(line: &[u16], mut i: usize, out: &mut Out) {
    let n = line.len();
    while i < n {
        let c = line[i];
        if c == u(b'`') {
            let mut run = i;
            while run < n && line[run] == u(b'`') {
                run += 1;
            }
            let ticks = line[i..run].to_vec();
            if let Some(close) = qchar::index_of(line, &ticks, run) {
                out.add(i, close + ticks.len(), CodeToken::String);
                i = close + ticks.len();
                continue;
            }
            i = run;
            continue;
        }
        if c == u(b']')
            && i + 1 < n
            && line[i + 1] == u(b'(')
            && let Some(close) = qchar::index_of_unit(line, u(b')'), i + 2).filter(|&c| c > i + 2)
        {
            out.add(i + 2, close, CodeToken::Attribute);
            i = close + 1;
            continue;
        }
        if c == u(b'<')
            && (starts_at(line, i, &units("<http://")) || starts_at(line, i, &units("<https://")))
            && let Some(close) = qchar::index_of_unit(line, u(b'>'), i).filter(|&c| c > i)
        {
            out.add(i + 1, close, CodeToken::Attribute);
            i = close + 1;
            continue;
        }
        i += 1;
    }
}

fn lex_markdown(line: &[u16], state: &mut CodeState, out: &mut Out) {
    let n = line.len();
    let mut i = 0;
    while i < n && i < 3 && line[i] == u(b' ') {
        i += 1;
    }
    let fence = i + 2 < n
        && (line[i] == u(b'`') || line[i] == u(b'~'))
        && line[i + 1] == line[i]
        && line[i + 2] == line[i];
    if state.kind == MARKDOWN_FENCE {
        let f = if state.data & 0x100 != 0 {
            u(b'~')
        } else {
            u(b'`')
        };
        let len = usize::from(state.data & 0xff);
        let mut run = i;
        while run < n && line[run] == f {
            run += 1;
        }
        if fence && line[i] == f && run - i >= len && skip_spaces(line, run) >= n {
            out.add(0, n, CodeToken::Comment);
            *state = CodeState::default();
        } else {
            out.add(0, n, CodeToken::String);
        }
        return;
    }
    if fence {
        let mut run = i;
        while run < n && line[run] == line[i] {
            run += 1;
        }
        *state = st(
            MARKDOWN_FENCE,
            (run - i).min(255) as u16 | if line[i] == u(b'~') { 0x100 } else { 0 },
        );
        out.add(0, n, CodeToken::Comment);
        return;
    }
    if i < n && line[i] == u(b'#') {
        let mut run = i;
        while run < n && line[run] == u(b'#') {
            run += 1;
        }
        if run - i <= 6 && (run == n || line[run] == u(b' ')) {
            out.add(i, n, CodeToken::Tag);
            return;
        }
    }
    if i < n && line[i] == u(b'>') {
        out.add(i, i + 1, CodeToken::Keyword);
        i += 1;
    }
    i = skip_spaces(line, i);
    if i + 1 < n && qchar::is_ascii_unit(line[i], "-*+") && line[i + 1] == u(b' ') {
        out.add(i, i + 1, CodeToken::Keyword);
        i += 2;
    } else {
        let mut d = i;
        while d < n && qchar::is_digit(line[d]) {
            d += 1;
        }
        if d > i
            && d + 1 < n
            && (line[d] == u(b'.') || line[d] == u(b')'))
            && line[d + 1] == u(b' ')
        {
            out.add(i, d + 1, CodeToken::Keyword);
            i = d + 2;
        }
    }
    lex_markdown_inline(line, i, out);
}

fn lex_diff(line: &[u16], out: &mut Out) {
    let n = line.len();
    if n == 0 {
        return;
    }
    let starts = |p: &str| starts_at(line, 0, &units(p));
    if [
        "diff ",
        "index ",
        "--- ",
        "+++ ",
        "new file",
        "deleted file",
        "similarity ",
        "rename ",
        "old mode",
        "new mode",
    ]
    .iter()
    .any(|p| starts(p))
    {
        out.add(0, n, CodeToken::Keyword);
        return;
    }
    if starts("@@") {
        let close = qchar::index_of(line, &units("@@"), 2);
        out.add(0, close.map_or(n, |c| c + 2), CodeToken::Function);
        return;
    }
    if line[0] == u(b'+') {
        out.add(0, n, CodeToken::Inserted);
    } else if line[0] == u(b'-') {
        out.add(0, n, CodeToken::Deleted);
    }
}

fn lex_gitignore(line: &[u16], out: &mut Out) {
    let i = skip_spaces(line, 0);
    if i < line.len() && line[i] == u(b'#') {
        out.add(i, line.len(), CodeToken::Comment);
    } else if i < line.len() && line[i] == u(b'!') {
        out.add(i, i + 1, CodeToken::Keyword);
    }
}

fn lex_css(s: &LanguageSpec, language: &str, line: &[u16], state: &mut CodeState, out: &mut Out) {
    let n = line.len();
    let slash_comments = language != "css";
    let mut i = 0;
    if state.kind == BLOCK_COMMENT {
        i = continue_open(s, line, 0, state);
        out.add(0, i, CodeToken::Comment);
    }
    while i < n {
        let c = line[i];
        if qchar::is_space(c) {
            i += 1;
            continue;
        }
        if starts_at(line, i, &units("/*")) {
            *state = st(BLOCK_COMMENT, 1);
            let end = continue_open(s, line, i + 2, state);
            out.add(i, end, CodeToken::Comment);
            i = end;
            continue;
        }
        if slash_comments && starts_at(line, i, &units("//")) {
            out.add(i, n, CodeToken::Comment);
            return;
        }
        if c == u(b'"') || c == u(b'\'') {
            let end = string_end(line, i + 1, c, true, false);
            out.add(i, end, CodeToken::String);
            i = end;
            continue;
        }
        if (c == u(b'@') || c == u(b'$'))
            && i + 1 < n
            && (is_ident_start(line[i + 1]) || line[i + 1] == u(b'-'))
        {
            let end = ident_end(line, i + 1, true);
            let next = skip_spaces(line, end);
            let rule = c == u(b'@')
                && (language != "less" || end >= n || next >= n || line[next] != u(b':'));
            out.add(
                i,
                end,
                if rule {
                    CodeToken::Keyword
                } else {
                    CodeToken::Variable
                },
            );
            i = end;
            continue;
        }
        if c == u(b'!') && starts_at(line, i, &units("!important")) {
            out.add(i, i + 10, CodeToken::Keyword);
            i += 10;
            continue;
        }
        if c == u(b'#') {
            let mut j = i + 1;
            while j < n && is_hex(line[j]) {
                j += 1;
            }
            let len = j - i - 1;
            if matches!(len, 3 | 4 | 6 | 8) && (j >= n || !is_ident_char(line[j])) {
                out.add(i, j, CodeToken::Number);
                i = j;
                continue;
            }
            let end = ident_end(line, i + 1, true);
            out.add(i, end, CodeToken::Function);
            i = end.max(i + 1);
            continue;
        }
        if c == u(b'.') && i + 1 < n && is_ident_start(line[i + 1]) {
            let end = ident_end(line, i + 1, true);
            out.add(i, end, CodeToken::Type);
            i = end;
            continue;
        }
        if qchar::is_digit(c)
            || (c == u(b'.') && i + 1 < n && qchar::is_digit(line[i + 1]))
            || (c == u(b'-') && i + 1 < n && qchar::is_digit(line[i + 1]))
        {
            let end = number_end(line, if c == u(b'-') { i + 1 } else { i });
            out.add(i, end, CodeToken::Number);
            i = end;
            continue;
        }
        if is_ident_start(c)
            || (c == u(b'-')
                && i + 1 < n
                && (is_ident_start(line[i + 1]) || line[i + 1] == u(b'-')))
        {
            let mut j = i;
            while j < n && line[j] == u(b'-') {
                j += 1;
            }
            j = ident_end(line, j, true);
            let word = &line[i..j];
            let next = skip_spaces(line, j);
            let colon =
                next < n && line[next] == u(b':') && !(next + 1 < n && line[next + 1] == u(b':'));
            let property = colon
                && (next + 1 >= n
                    || qchar::is_space(line[next + 1])
                    || qchar::is_digit(line[next + 1])
                    || qchar::is_ascii_unit(line[next + 1], "#\"'-$@"));
            if starts_at(word, 0, &units("--")) {
                out.add(i, j, CodeToken::Variable);
            } else if property {
                out.add(i, j, CodeToken::Property);
            } else if next < n && line[next] == u(b'(') {
                out.add(i, j, CodeToken::Function);
            } else if s.constants.contains(&qchar::text(word)) {
                out.add(i, j, CodeToken::Constant);
            }
            i = j;
            continue;
        }
        i += 1;
    }
}

fn lex_luau(line: &[u16], state: &mut CodeState, out: &mut Out) {
    let mut luau = if state.kind == LUAU_OPEN {
        LuauState::unpack(i32::from(state.data))
    } else {
        LuauState::default()
    };
    let text = qchar::text(line);
    for s in lex_luau_line(&text, &mut luau) {
        let kind = match s.kind {
            LuauToken::Keyword => CodeToken::Keyword,
            LuauToken::Constant => CodeToken::Constant,
            LuauToken::Builtin => CodeToken::Builtin,
            LuauToken::Api | LuauToken::Function => CodeToken::Function,
            LuauToken::Number => CodeToken::Number,
            LuauToken::String | LuauToken::Interpolation => CodeToken::String,
            LuauToken::Comment => CodeToken::Comment,
        };
        let from = qchar::unit_at(&text, s.from);
        let to = qchar::unit_at(&text, s.from + s.length);
        out.add(from, to, kind);
    }
    *state = if luau.kind == LuauStateKind::Code {
        CodeState::default()
    } else {
        st(LUAU_OPEN, luau.pack() as u16)
    };
}

/// Where a shell session's prompt ends ("$ ", "user@host:~/x$ ", "% ", "❯ "): the command's
/// start, `None` for a line that has none (output). The prompt is one word that ends in its sign.
fn prompt_end(line: &[u16]) -> Option<usize> {
    let mut i = 0;
    while i < line.len() && line[i] == u(b' ') {
        i += 1;
    }
    for j in i..line.len() {
        let c = line[j];
        if c == u(b' ') || c == u(b'\t') {
            return None;
        }
        if (c == u(b'$') || c == u(b'%') || c == 0x276F)
            && (j + 1 == line.len() || line[j + 1] == u(b' '))
        {
            return Some((j + 2).min(line.len()));
        }
    }
    None
}

/// A shell session (```console): the prompt faint, the command as a shell's, its output plain; a
/// "# " line a comment; what the shell's lexer leaves open goes on in the next line.
fn lex_console(line: &[u16], state: &mut CodeState, out: &mut Out) {
    let mut from = 0;
    if state.kind == PLAIN {
        let first = line.iter().position(|&c| !qchar::is_space(c));
        if first.is_some_and(|i| line[i] == u(b'#')) {
            let hash = line.iter().position(|&c| c == u(b'#')).unwrap_or(0);
            out.add(hash, line.len(), CodeToken::Comment);
            return;
        }
        let Some(end) = prompt_end(line) else { return };
        from = end;
        out.add(0, from, CodeToken::Comment);
    }
    for (at, length, kind) in lex_units("sh", &line[from..], state) {
        out.spans.push((at + from, length, kind));
    }
}

/// The lexer knows `language`.
pub fn has_syntax(language: &str) -> bool {
    !language.is_empty() && (language == "console" || language_spec(language).is_some())
}

/// The usual aliases of a Markdown fence's language (to the lexer's names).
const FENCE_ALIASES: &[(&str, &str)] = &[
    ("py", "python"),
    ("py3", "python"),
    ("python3", "python"),
    ("gyp", "python"),
    ("javascript", "js"),
    ("node", "js"),
    ("typescript", "ts"),
    ("shell", "sh"),
    ("bash", "sh"),
    ("zsh", "sh"),
    ("ksh", "sh"),
    ("shellscript", "sh"),
    ("console", "console"),
    ("shell-session", "console"),
    ("shellsession", "console"),
    ("sh-session", "console"),
    ("terminal", "console"),
    ("patch", "diff"),
    ("udiff", "diff"),
    ("c++", "cpp"),
    ("cxx", "cpp"),
    ("objc", "objectivec"),
    ("objective-c", "objectivec"),
    ("c#", "cs"),
    ("csharp", "cs"),
    ("golang", "go"),
    ("rs", "rust"),
    ("kt", "kotlin"),
    ("rb", "ruby"),
    ("ps", "powershell"),
    ("ps1", "powershell"),
    ("pwsh", "powershell"),
    ("docker", "dockerfile"),
    ("make", "makefile"),
    ("mk", "makefile"),
    ("yml", "yaml"),
    ("json5", "jsonc"),
    ("md", "markdown"),
    ("terraform", "hcl"),
    ("tf", "hcl"),
    ("htm", "html"),
    ("xhtml", "html"),
    ("svg", "xml"),
    ("hs", "haskell"),
    ("ml", "ocaml"),
    ("ex", "elixir"),
    ("exs", "elixir"),
    ("erl", "erlang"),
    ("clj", "clojure"),
    ("jl", "julia"),
    ("tex", "latex"),
    ("proto", "protobuf"),
    ("gql", "graphql"),
    ("vimscript", "vim"),
    ("viml", "vim"),
    ("bat", "bat"),
    ("cmd", "bat"),
    ("batch", "bat"),
    ("git-ignore", "gitignore"),
    ("ignore", "gitignore"),
];

/// The language of a Markdown fence's info string (```` ```py ````, ```` ```TypeScript ````,
/// ```` ```{.bash} ````, ```` ```console ````) as [`lex_code_line`] names it: its first word, its
/// usual aliases (py, ts, js, sh, shell, zsh, yml, rs, c++, patch, shell-session …), a file
/// extension ("h", "mjs") or a file's name ("Dockerfile"); "" for one the lexer does not know
/// (text, plain).
pub fn language_for_fence(info: &str) -> String {
    // The first word: "python title=x.py" → "python"; Pandoc's "{.python}" and "{python}" too.
    let units = units(info);
    let mut start = 0;
    let mut end_of_text = units.len();
    while start < end_of_text && qchar::is_space(units[start]) {
        start += 1;
    }
    while end_of_text > start && qchar::is_space(units[end_of_text - 1]) {
        end_of_text -= 1;
    }
    let mut word = &units[start..end_of_text];
    while let Some(&c) = word.first() {
        if c != u(b'{') && c != u(b'.') {
            break;
        }
        word = &word[1..];
    }
    let end = word
        .iter()
        .position(|&c| {
            qchar::is_space(c) || c == u(b'{') || c == u(b'}') || c == u(b',') || c == u(b':')
        })
        .unwrap_or(word.len());
    let name = brulion_util::unicode::to_lower(&qchar::text(&word[..end]));
    if name.is_empty() {
        return String::new();
    }
    if let Some((_, language)) = FENCE_ALIASES.iter().find(|(alias, _)| *alias == name) {
        return (*language).to_owned();
    }
    if has_syntax(&name) {
        return name;
    }
    // An extension ("h", "mjs", "pyi") or a file's name ("Dockerfile", "CMakeLists.txt").
    for path in [format!("x.{name}"), name] {
        let language = language_for_path(&path);
        if has_syntax(language) {
            return language.to_owned();
        }
    }
    String::new()
}

/// The spans over UTF-16 units of the line (what the C++ gives).
pub(crate) fn lex_units(
    language: &str,
    line: &[u16],
    state: &mut CodeState,
) -> Vec<(usize, usize, CodeToken)> {
    let mut out = Out::default();
    if language == "console" {
        lex_console(&line[..line.len().min(MAX_LEXED_LENGTH)], state, &mut out);
        return out.spans;
    }
    let Some(spec) = (if language.is_empty() {
        None
    } else {
        language_spec(language)
    }) else {
        return out.spans;
    };
    let lexed = &line[..line.len().min(MAX_LEXED_LENGTH)];
    match spec.lexer {
        Lexer::Code => lex_code(spec, lexed, state, &mut out),
        Lexer::Markup => lex_markup(spec, lexed, state, &mut out),
        Lexer::Json => lex_json(spec, lexed, state, &mut out),
        Lexer::Yaml => lex_yaml(spec, lexed, state, &mut out),
        Lexer::Ini => lex_ini(spec, lexed, state, &mut out),
        Lexer::Markdown => lex_markdown(lexed, state, &mut out),
        Lexer::Diff => lex_diff(lexed, &mut out),
        Lexer::Gitignore => lex_gitignore(lexed, &mut out),
        Lexer::Css => lex_css(spec, language, lexed, state, &mut out),
        Lexer::Luau => lex_luau(lexed, state, &mut out),
    }
    out.spans
}

/// The coloured spans of `line` (no line break in it) in `language` ([`crate::language_for_path`]'s
/// names), in order, never overlapping, as byte ranges; `state` is what the line starts in and,
/// on return, what the next one starts in. An unknown language: no spans, the state unchanged.
pub fn lex_code_line(language: &str, line: &str, state: &mut CodeState) -> Vec<CodeSpan> {
    lex_units(language, &units(line), state)
        .into_iter()
        .map(|(from, length, kind)| {
            let start = qchar::byte_at(line, from);
            let end = qchar::byte_at(line, from + length);
            CodeSpan {
                from: start,
                length: end - start,
                kind,
            }
        })
        .collect()
}

/// The language of a Markdown fence's info string (```` ```py ````, ```` ```TypeScript ````,
/// ```` ```{.bash} ````, ```` ```console ````) as [`lex_code_line`] names it: its first word, its
/// usual aliases (py, ts, js, sh, shell, zsh, yml, rs, c++, patch, shell-session …), a file
/// extension ("h", "mjs") or a file's name ("Dockerfile"); "" for one the lexer does not know
/// (text, plain). `languageForFence`.
pub fn language_for_fence(info: &str) -> String {
    // The first word: "python title=x.py" → "python"; Pandoc's "{.python}" and "{python}" too.
    let mut word = info.trim_matches(brulion_util::unicode::is_space);
    while word.starts_with(['{', '.']) {
        word = &word[1..];
    }
    let end = word
        .find(|c: char| brulion_util::unicode::is_space(c) || matches!(c, '{' | '}' | ',' | ':'))
        .unwrap_or(word.len());
    let name = brulion_util::unicode::to_lower(&word[..end]);
    if name.is_empty() {
        return String::new();
    }
    let alias = match name.as_str() {
        "py" | "py3" | "python3" | "gyp" => "python",
        "javascript" | "node" => "js",
        "typescript" => "ts",
        "shell" | "bash" | "zsh" | "ksh" | "shellscript" => "sh",
        "console" | "shell-session" | "shellsession" | "sh-session" | "terminal" => "console",
        "patch" | "udiff" => "diff",
        "c++" | "cxx" => "cpp",
        "objc" | "objective-c" => "objectivec",
        "c#" | "csharp" => "cs",
        "golang" => "go",
        "rs" => "rust",
        "kt" => "kotlin",
        "rb" => "ruby",
        "ps" | "ps1" | "pwsh" => "powershell",
        "docker" => "dockerfile",
        "make" | "mk" => "makefile",
        "yml" => "yaml",
        "json5" => "jsonc",
        "md" => "markdown",
        "terraform" | "tf" => "hcl",
        "htm" | "xhtml" => "html",
        "svg" => "xml",
        "hs" => "haskell",
        "ml" => "ocaml",
        "ex" | "exs" => "elixir",
        "erl" => "erlang",
        "clj" => "clojure",
        "jl" => "julia",
        "tex" => "latex",
        "proto" => "protobuf",
        "gql" => "graphql",
        "vimscript" | "viml" => "vim",
        "bat" | "cmd" | "batch" => "bat",
        "git-ignore" | "ignore" => "gitignore",
        _ => "",
    };
    if !alias.is_empty() {
        return alias.to_string();
    }
    if has_syntax(&name) {
        return name;
    }
    // An extension ("h", "mjs", "pyi") or a file's name ("Dockerfile", "CMakeLists.txt").
    for path in [format!("x.{name}"), name] {
        let language = crate::viewer::language_for_path(&path);
        if has_syntax(language) {
            return language.to_string();
        }
    }
    String::new()
}

/// "keyword", "type", "constant", … for a token.
pub fn code_token_name(kind: CodeToken) -> &'static str {
    match kind {
        CodeToken::Keyword => "keyword",
        CodeToken::Type => "type",
        CodeToken::Constant => "constant",
        CodeToken::Builtin => "builtin",
        CodeToken::Function => "function",
        CodeToken::Number => "number",
        CodeToken::String => "string",
        CodeToken::Comment => "comment",
        CodeToken::Preprocessor => "preprocessor",
        CodeToken::Tag => "tag",
        CodeToken::Attribute => "attribute",
        CodeToken::Property => "property",
        CodeToken::Variable => "variable",
        CodeToken::Inserted => "inserted",
        CodeToken::Deleted => "deleted",
    }
}
