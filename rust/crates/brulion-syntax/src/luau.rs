//! Luau syntax colours (docs/UI.md "The block editor": ```` ```luau ```` blocks;
//! docs/EXTENSIONS.md): a lexer that splits one line of Luau into coloured spans, carrying what a
//! line leaves open — a long string `[[…]]` / `[=[…]=]` of any level, a long comment `--[[…]]`, a
//! backtick string continued by `\`, a quoted string continued by `\` or `\z` — to the next line
//! as a small state. (The C++ highlighter ended a quoted string with its line; carrying it is a
//! deliberate improvement, and `brulion-codefiles`'s oracle test pins the new answer.) Pure
//! functions: the editor paints the spans, tests check them.
//!
//! ```
//! use brulion_syntax::luau::{LuauState, lex_luau_line};
//! let mut state = LuauState::default(); // the first line's
//! for line in ["local s = [[", "w środku", "]] .. 1"] {
//!     let spans = lex_luau_line(line, &mut state); // state: what the next line starts in
//!     assert!(!spans.is_empty());
//! }
//! ```
//!
//! What is a span: keywords (`local`, `function`, `if` … `continue`), the constants `nil`,
//! `true`, `false`, the standard library's globals (`string`, `table`, `print`, `pairs` …) and
//! Brulion's `brulion`, a field of `brulion` (`brulion.command`: "command"), the name a
//! `function` statement defines, numbers (`42`, `0x1F`, `0b1010`, `1_000`, `2.5e-3`), strings
//! (quoted, long, backtick — the `{…}` of an interpolation is code again, its braces their own
//! span), and comments (`--` to the end of the line, long comments). Everything else (names,
//! operators, punctuation) has no span. Malformed code never fails: an unclosed quote runs to the
//! end of its line (unless a `\` or `\z` continues it), an unclosed long string or comment to the
//! end of the text, nesting deeper than 32 braces of interpolation is a string.
//!
//! Positions are byte offsets into the UTF-8 line (R5); the C++ counts UTF-16 units. Every
//! decision is about an ASCII character, so a span always starts and ends between characters and
//! the spans are the same characters as the C++'s. (An escape skips the whole character after its
//! `\`; a UTF-8 continuation byte is never ASCII, so even a byte step could not end a span inside
//! one.)

/// Braces of `{…}` inside `` `…{…}…` `` strings, nested.
const MAX_INTERPOLATION: usize = 32;

/// The highest long-bracket level [`LuauState::pack`] keeps (13 bits: a packed state fits 16).
pub const MAX_PACKED_LEVEL: u32 = (1 << 13) - 1;

/// A span's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LuauToken {
    Keyword,
    /// `nil`, `true`, `false`.
    Constant,
    /// A global of the standard library, and `brulion`.
    Builtin,
    /// A field of `brulion`: the "command" of `brulion.command`, the "ui" of `brulion.ui.text`.
    Api,
    /// The name a `function` statement defines (`local function walk`, `function M.go`).
    Function,
    Number,
    String,
    /// The braces of `{…}` inside a backtick string.
    Interpolation,
    Comment,
}

/// One coloured span: `length` bytes from the byte offset `from`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LuauSpan {
    pub from: usize,
    pub length: usize,
    pub kind: LuauToken,
}

/// What a line leaves open for the next one: its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LuauStateKind {
    #[default]
    Code = 0,
    /// Inside `[[ … ]]` or `[=…=[ … ]=…=]`.
    LongString = 1,
    /// Inside `--[[ … ]]`.
    LongComment = 2,
    /// A `` `…` `` string whose line ended with a backslash.
    Backtick = 3,
    /// A `"…"` string whose line ended with a `\` (or a `\z` and blanks: `level` 1 while it
    /// still skips white space).
    DoubleQuoted = 4,
    /// A `'…'` string continued the same way.
    SingleQuoted = 5,
}

/// What a line leaves open for the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LuauState {
    pub kind: LuauStateKind,
    /// The number of `=` of the long bracket (any; packing keeps up to [`MAX_PACKED_LEVEL`]); for
    /// a quoted string, 1 while a `\z` skips white space over lines, else 0.
    pub level: u32,
}

impl LuauState {
    pub const fn new(kind: LuauStateKind, level: u32) -> Self {
        Self { kind, level }
    }

    /// The state as a small number (0 … 65535: the kind in 3 bits, the level in 13 — the C++'s
    /// layout had 2 and 8), and back (the highlighter keeps 16 bits per line). A level above
    /// [`MAX_PACKED_LEVEL`] is kept at it.
    pub fn pack(&self) -> i32 {
        self.kind as i32 | (self.level.min(MAX_PACKED_LEVEL) as i32) << 3
    }

    pub fn unpack(packed: i32) -> Self {
        let kind = match packed & 0x7 {
            1 => LuauStateKind::LongString,
            2 => LuauStateKind::LongComment,
            3 => LuauStateKind::Backtick,
            4 => LuauStateKind::DoubleQuoted,
            5 => LuauStateKind::SingleQuoted,
            _ => LuauStateKind::Code,
        };
        Self {
            kind,
            level: ((packed >> 3) as u32) & MAX_PACKED_LEVEL,
        }
    }
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident_part(c: u8) -> bool {
    is_ident_start(c) || c.is_ascii_digit()
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "and"
            | "break"
            | "do"
            | "else"
            | "elseif"
            | "end"
            | "for"
            | "function"
            | "if"
            | "in"
            | "local"
            | "not"
            | "or"
            | "repeat"
            | "return"
            | "then"
            | "until"
            | "while"
            | "continue"
    )
}

/// Luau's globals in Brulion's sandbox (docs/EXTENSIONS.md "Luau in Brulion"), and `brulion`.
fn is_builtin(word: &str) -> bool {
    matches!(
        word,
        "brulion"
            | "b"
            | "string"
            | "table"
            | "math"
            | "utf8"
            | "bit32"
            | "buffer"
            | "vector"
            | "coroutine"
            | "os"
            | "debug"
            | "print"
            | "assert"
            | "error"
            | "getmetatable"
            | "setmetatable"
            | "ipairs"
            | "pairs"
            | "next"
            | "pcall"
            | "xpcall"
            | "rawequal"
            | "rawget"
            | "rawset"
            | "rawlen"
            | "select"
            | "tonumber"
            | "tostring"
            | "type"
            | "typeof"
            | "unpack"
            | "gcinfo"
            | "newproxy"
            | "self"
    )
}

/// The length of a long bracket's opening `[==[` at `at` and its `=` count, `None` when there is
/// none.
fn long_bracket_open(s: &[u8], at: usize) -> Option<(usize, u32)> {
    if s.get(at) != Some(&b'[') {
        return None;
    }
    let mut i = at + 1;
    while s.get(i) == Some(&b'=') {
        i += 1;
    }
    if s.get(i) != Some(&b'[') {
        return None;
    }
    let level = u32::try_from(i - at - 1).unwrap_or(u32::MAX);
    Some((i - at + 1, level))
}

/// The end (after its last `]`) of the long bracket of `level` closing at or after `from`; `None`
/// when it does not close on this line.
fn long_bracket_close(s: &[u8], from: usize, level: u32) -> Option<usize> {
    let mut i = from;
    while let Some(found) = s
        .get(i..)
        .and_then(|rest| rest.iter().position(|&c| c == b']'))
    {
        let close = i + found;
        let mut j = close + 1;
        let mut n = 0;
        while s.get(j) == Some(&b'=') && n < level {
            j += 1;
            n += 1;
        }
        if n == level && s.get(j) == Some(&b']') {
            return Some(j + 1);
        }
        i = close + 1;
    }
    None
}

struct Lexer<'a> {
    line: &'a str,
    s: &'a [u8],
    state: &'a mut LuauState,
    spans: Vec<LuauSpan>,
}

impl Lexer<'_> {
    fn run(mut self) -> Vec<LuauSpan> {
        let mut pos = 0;
        let start = *self.state;
        *self.state = LuauState::default();
        match start.kind {
            LuauStateKind::LongString | LuauStateKind::LongComment => {
                let kind = if start.kind == LuauStateKind::LongString {
                    LuauToken::String
                } else {
                    LuauToken::Comment
                };
                match long_bracket_close(self.s, 0, start.level) {
                    None => {
                        self.add(0, self.s.len(), kind);
                        *self.state = start;
                        return self.spans;
                    }
                    Some(end) => {
                        self.add(0, end, kind);
                        pos = end;
                    }
                }
            }
            LuauStateKind::Backtick => pos = self.backtick(0, 0, true),
            LuauStateKind::DoubleQuoted | LuauStateKind::SingleQuoted => {
                let quote = if start.kind == LuauStateKind::DoubleQuoted {
                    b'"'
                } else {
                    b'\''
                };
                pos = self.quoted_rest(0, 0, quote, start.level != 0, 0);
            }
            LuauStateKind::Code => {}
        }
        self.code(pos, 0, false);
        self.spans
    }

    fn len(&self) -> usize {
        self.s.len()
    }

    fn add(&mut self, from: usize, to: usize, kind: LuauToken) {
        if to <= from {
            return;
        }
        // Adjacent spans of one kind are one (a string around an escaped brace).
        if let Some(last) = self.spans.last_mut()
            && last.kind == kind
            && last.from + last.length == from
        {
            last.length += to - from;
            return;
        }
        self.spans.push(LuauSpan {
            from,
            length: to - from,
            kind,
        });
    }

    /// The byte at `i`, 0 past the end (as the C++'s null `QChar`).
    fn at(&self, i: usize) -> u8 {
        self.s.get(i).copied().unwrap_or(0)
    }

    /// The previous non-blank character before `i` (0 at the start).
    fn before(&self, mut i: usize) -> u8 {
        while i > 0 && (self.s[i - 1] == b' ' || self.s[i - 1] == b'\t') {
            i -= 1;
        }
        if i > 0 { self.s[i - 1] } else { 0 }
    }

    /// The name at `i` is a field: after a `.` (not the `..` of a concatenation) or a `:`.
    fn is_field(&self, mut i: usize) -> bool {
        while i > 0 && (self.s[i - 1] == b' ' || self.s[i - 1] == b'\t') {
            i -= 1;
        }
        if i == 0 {
            return false;
        }
        if self.s[i - 1] == b':' {
            return true;
        }
        self.s[i - 1] == b'.' && (i < 2 || self.s[i - 2] != b'.')
    }

    /// After the `\` at `i`: the end of its escape (past the whole character it escapes).
    fn escape_end(&self, i: usize) -> usize {
        let next = self.line[i + 1..].chars().next().map_or(0, char::len_utf8);
        (i + 1 + next).min(self.len())
    }

    /// A quoted string from its quote at `pos`, `depth` interpolations deep: its end (after the
    /// closing quote, else the line's).
    fn quoted(&mut self, pos: usize, depth: usize) -> usize {
        self.quoted_rest(pos, pos + 1, self.s[pos], false, depth)
    }

    /// The rest of a quoted string from `i` (its span from `from`), first skipping white space
    /// when a `\z` before the line break is still `skipping`: its end. A `\` that ends the line,
    /// or a `\z` followed only by white space, carries the string to the next line (outside an
    /// interpolation, as a backtick string's), as in Luau; a line that ends without one ends it.
    fn quoted_rest(
        &mut self,
        from: usize,
        mut i: usize,
        quote: u8,
        skipping: bool,
        depth: usize,
    ) -> usize {
        let carry = |this: &mut Self, skipping: bool| {
            this.add(from, this.len(), LuauToken::String);
            if depth == 0 {
                let kind = if quote == b'"' {
                    LuauStateKind::DoubleQuoted
                } else {
                    LuauStateKind::SingleQuoted
                };
                *this.state = LuauState::new(kind, u32::from(skipping));
            }
            this.len()
        };
        if skipping {
            i = self.skip_space(i);
            if i >= self.len() {
                return carry(self, true);
            }
        }
        while i < self.len() {
            if self.s[i] == b'\\' {
                if i + 1 >= self.len() {
                    return carry(self, false);
                }
                if self.s[i + 1] == b'z' {
                    i = self.skip_space(i + 2);
                    if i >= self.len() {
                        return carry(self, true);
                    }
                    continue;
                }
                i = self.escape_end(i);
                continue;
            }
            if self.s[i] == quote {
                self.add(from, i + 1, LuauToken::String);
                return i + 1;
            }
            i += 1;
        }
        self.add(from, self.len(), LuauToken::String);
        self.len()
    }

    /// Past the white space from `i` that a `\z` skips (Lua's `isspace`).
    fn skip_space(&self, mut i: usize) -> usize {
        while i < self.len() && matches!(self.s[i], b' ' | b'\t' | 0x0b | 0x0c) {
            i += 1;
        }
        i
    }

    /// A backtick string from `pos` (its opening backtick, or the line's start when
    /// `continued`): its end. `{…}` inside is code again (`depth` interpolations deep).
    fn backtick(&mut self, pos: usize, depth: usize, continued: bool) -> usize {
        let mut i = if continued { pos } else { pos + 1 };
        let mut run_start = pos;
        while i < self.len() {
            let c = self.s[i];
            if c == b'\\' {
                if i + 1 >= self.len() {
                    // A line break in the string: it goes on.
                    self.add(run_start, self.len(), LuauToken::String);
                    if depth == 0 {
                        *self.state = LuauState::new(LuauStateKind::Backtick, 0);
                    }
                    return self.len();
                }
                i = self.escape_end(i);
                continue;
            }
            if c == b'`' {
                self.add(run_start, i + 1, LuauToken::String);
                return i + 1;
            }
            if c == b'{' && depth < MAX_INTERPOLATION {
                self.add(run_start, i, LuauToken::String);
                self.add(i, i + 1, LuauToken::Interpolation);
                let close = self.code(i + 1, depth + 1, true);
                if close >= self.len() {
                    return self.len(); // the line ended inside the interpolation
                }
                self.add(close, close + 1, LuauToken::Interpolation);
                i = close + 1;
                run_start = i;
                continue;
            }
            i += 1;
        }
        self.add(run_start, self.len(), LuauToken::String);
        self.len()
    }

    /// A number from `pos`: its end.
    fn number(&mut self, pos: usize) -> usize {
        let s = self.s;
        let mut i = pos;
        let run = |mut i: usize, accept: fn(u8) -> bool| {
            while i < s.len() && accept(s[i]) {
                i += 1;
            }
            i
        };
        if s[i] == b'0' && matches!(self.at(i + 1), b'x' | b'X') {
            i = run(i + 2, |c| c.is_ascii_hexdigit() || c == b'_');
        } else if s[i] == b'0' && matches!(self.at(i + 1), b'b' | b'B') {
            i = run(i + 2, |c| matches!(c, b'0' | b'1' | b'_'));
        } else {
            i = run(i, |c| c.is_ascii_digit() || c == b'_');
            if self.at(i) == b'.' && self.at(i + 1) != b'.' {
                i = run(i + 1, |c| c.is_ascii_digit() || c == b'_');
            }
            if matches!(self.at(i), b'e' | b'E')
                && (self.at(i + 1).is_ascii_digit()
                    || (matches!(self.at(i + 1), b'+' | b'-') && self.at(i + 2).is_ascii_digit()))
            {
                i = run(i + 2, |c| c.is_ascii_digit());
            }
        }
        self.add(pos, i, LuauToken::Number);
        i
    }

    /// Code from `pos`; inside an interpolation (`closing`) it stops at the `}` that closes it and
    /// returns its position, else at the line's end.
    fn code(&mut self, pos: usize, depth: usize, closing: bool) -> usize {
        let mut braces = 0;
        let mut after_function = false; // the name a `function` statement defines comes next
        let mut after_b = false; // a field of `brulion` comes next (after its `.`)
        let mut i = pos;
        while i < self.len() {
            let c = self.s[i];
            if c == b' ' || c == b'\t' {
                i += 1;
                continue;
            }
            if c == b'-' && self.at(i + 1) == b'-' {
                if let Some((open, level)) = long_bracket_open(self.s, i + 2) {
                    match long_bracket_close(self.s, i + 2 + open, level) {
                        None => {
                            self.add(i, self.len(), LuauToken::Comment);
                            if depth == 0 {
                                *self.state = LuauState::new(LuauStateKind::LongComment, level);
                            }
                            return self.len();
                        }
                        Some(end) => {
                            self.add(i, end, LuauToken::Comment);
                            i = end;
                            continue;
                        }
                    }
                }
                self.add(i, self.len(), LuauToken::Comment);
                return self.len();
            }
            if c == b'[' {
                if let Some((open, level)) = long_bracket_open(self.s, i) {
                    match long_bracket_close(self.s, i + open, level) {
                        None => {
                            self.add(i, self.len(), LuauToken::String);
                            if depth == 0 {
                                *self.state = LuauState::new(LuauStateKind::LongString, level);
                            }
                            return self.len();
                        }
                        Some(end) => {
                            self.add(i, end, LuauToken::String);
                            i = end;
                            continue;
                        }
                    }
                }
                i += 1;
                after_function = false;
                after_b = false;
                continue;
            }
            if c == b'"' || c == b'\'' {
                i = self.quoted(i, depth);
                after_function = false;
                after_b = false;
                continue;
            }
            if c == b'`' {
                i = self.backtick(i, depth, false);
                after_function = false;
                after_b = false;
                continue;
            }
            if c.is_ascii_digit()
                || (c == b'.' && self.at(i + 1).is_ascii_digit() && self.before(i) != b'.')
            {
                i = self.number(i);
                after_function = false;
                after_b = false;
                continue;
            }
            if is_ident_start(c) {
                let mut j = i + 1;
                while j < self.len() && is_ident_part(self.s[j]) {
                    j += 1;
                }
                let line = self.line;
                let word = &line[i..j];
                let field = self.is_field(i);
                if after_function {
                    // The name and its fields: `function M.walk`, `function obj:method`.
                    let mut end = j;
                    while matches!(self.at(end), b'.' | b':') && is_ident_start(self.at(end + 1)) {
                        end += 1;
                        while end < self.len() && is_ident_part(self.s[end]) {
                            end += 1;
                        }
                    }
                    self.add(i, end, LuauToken::Function);
                    i = end;
                    after_function = false;
                    after_b = false;
                    continue;
                }
                if field {
                    if after_b {
                        self.add(i, j, LuauToken::Api);
                    }
                } else if is_keyword(word) {
                    self.add(i, j, LuauToken::Keyword);
                    after_function = word == "function";
                    after_b = false;
                    i = j;
                    continue;
                } else if matches!(word, "nil" | "true" | "false") {
                    self.add(i, j, LuauToken::Constant);
                } else if is_builtin(word) {
                    self.add(i, j, LuauToken::Builtin);
                }
                // `brulion.ui.text`: every field of the chain after `brulion` is the API's.
                after_b = (matches!(word, "brulion" | "b") && !field) || (field && after_b);
                after_function = false;
                i = j;
                continue;
            }
            if c == b'.' || c == b':' {
                // brulion.command: the dot keeps `after_b`; `..` (concatenation) ends it.
                if self.at(i + 1) == b'.' {
                    after_b = false;
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
            if closing {
                if c == b'{' {
                    braces += 1;
                } else if c == b'}' {
                    if braces == 0 {
                        return i;
                    }
                    braces -= 1;
                }
            }
            after_function = false;
            after_b = false;
            i += 1;
        }
        self.len()
    }
}

/// The coloured spans of `line` (no line break in it), in order and never overlapping; `state`
/// is what the line starts in and, on return, what the next one starts in.
pub fn lex_luau_line(line: &str, state: &mut LuauState) -> Vec<LuauSpan> {
    Lexer {
        line,
        s: line.as_bytes(),
        state,
        spans: Vec::new(),
    }
    .run()
}

/// The spans of a whole text (lines separated by `\n`, `\r\n` or `\r`), positions in the text.
pub fn lex_luau(text: &str) -> Vec<LuauSpan> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut state = LuauState::default();
    let mut start = 0;
    loop {
        let mut end = start;
        while end < bytes.len() && bytes[end] != b'\n' && bytes[end] != b'\r' {
            end += 1;
        }
        for mut span in lex_luau_line(&text[start..end], &mut state) {
            span.from += start;
            out.push(span);
        }
        if end >= bytes.len() {
            break;
        }
        let crlf = bytes[end] == b'\r' && bytes.get(end + 1) == Some(&b'\n');
        start = end + if crlf { 2 } else { 1 };
    }
    out
}

/// "keyword", "constant", "builtin", "api", "function", "number", "string", "interpolation",
/// "comment": a span's kind as the highlighter's palette names its colour.
pub fn luau_token_name(kind: LuauToken) -> &'static str {
    match kind {
        LuauToken::Keyword => "keyword",
        LuauToken::Constant => "constant",
        LuauToken::Builtin => "builtin",
        LuauToken::Api => "api",
        LuauToken::Function => "function",
        LuauToken::Number => "number",
        LuauToken::String => "string",
        LuauToken::Interpolation => "interpolation",
        LuauToken::Comment => "comment",
    }
}

/// True for a fence language that is Luau code: "luau", "lua" (any case).
pub fn is_luau_language(language: &str) -> bool {
    language.eq_ignore_ascii_case("luau") || language.eq_ignore_ascii_case("lua")
}
