//! The tokenizer of calc expressions (`calc/lexer_p.h`, `lexer.cpp`). Positions are byte offsets
//! in the lexed text.

use brulion_util::unicode::eq_ignore_case;

use crate::CalcLocale;
use crate::util::{is_ident_part, is_ident_start};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenKind {
    /// `text` = canonical digits ("12.5"), `number` = value.
    Number,
    /// `text` = name (NFC); also "°C", "°F", "°", "∞".
    Ident,
    /// `text` = content without quotes, escapes resolved.
    String,
    /// `text` = canonical operator: + - * / ^ % ! = == != < <= > >= ? : √ and or
    Operator,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Semicolon,
    /// A currency symbol character: € $ £
    Currency,
    /// ² ³ ⁻¹ … — `number` = the exponent.
    Superscript,
    /// Any other character.
    Unknown,
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub kind: TokenKind,
    pub text: String,
    /// The byte offset in the lexed text.
    pub pos: usize,
    /// The byte length in the lexed text.
    pub length: usize,
    pub number: f64,
    /// A string without its closing quote.
    pub unterminated: bool,
    /// The LParen of a call like `round(2,5)`, where a ',' between digits could be a decimal comma
    /// as well as an argument separator, and the function takes both counts.
    pub ambiguous_comma: bool,
}

impl Token {
    fn new(kind: TokenKind, text: String, pos: usize, length: usize, number: f64) -> Self {
        Token {
            kind,
            text,
            pos,
            length,
            number,
            unterminated: false,
            ambiguous_comma: false,
        }
    }

    pub fn is_operator(&self, op: &str) -> bool {
        self.kind == TokenKind::Operator && self.text == op
    }

    pub fn end(&self) -> usize {
        self.pos + self.length
    }
}

/// A bracket, separator or operator as written and the token it gives (`canonical` = its text).
/// Brackets and separators first (the most frequent), then the operators: a longer spelling
/// before the shorter ones it starts with.
const SYMBOLS: [(&str, &str, TokenKind); 39] = [
    ("(", "(", TokenKind::LParen),
    (")", ")", TokenKind::RParen),
    ("[", "[", TokenKind::LBracket),
    ("]", "]", TokenKind::RBracket),
    (",", ",", TokenKind::Comma),
    (";", ";", TokenKind::Semicolon),
    ("**", "^", TokenKind::Operator),
    ("==", "==", TokenKind::Operator),
    ("!=", "!=", TokenKind::Operator),
    ("<>", "!=", TokenKind::Operator),
    ("<=", "<=", TokenKind::Operator),
    (">=", ">=", TokenKind::Operator),
    ("&&", "and", TokenKind::Operator),
    ("||", "or", TokenKind::Operator),
    ("+", "+", TokenKind::Operator),
    ("-", "-", TokenKind::Operator),
    ("*", "*", TokenKind::Operator),
    ("/", "/", TokenKind::Operator),
    ("^", "^", TokenKind::Operator),
    ("%", "%", TokenKind::Operator),
    ("!", "!", TokenKind::Operator),
    ("=", "=", TokenKind::Operator),
    ("<", "<", TokenKind::Operator),
    (">", ">", TokenKind::Operator),
    ("?", "?", TokenKind::Operator),
    (":", ":", TokenKind::Operator),
    ("×", "*", TokenKind::Operator),
    ("·", "*", TokenKind::Operator),
    ("÷", "/", TokenKind::Operator),
    ("−", "-", TokenKind::Operator),
    ("√", "√", TokenKind::Operator),
    // ⋅ ∙ ✕ ∶ – ≤ ≥ ≠
    ("\u{22c5}", "*", TokenKind::Operator),
    ("\u{2219}", "*", TokenKind::Operator),
    ("\u{2715}", "*", TokenKind::Operator),
    ("\u{2236}", "/", TokenKind::Operator),
    ("\u{2013}", "-", TokenKind::Operator),
    ("\u{2264}", "<=", TokenKind::Operator),
    ("\u{2265}", ">=", TokenKind::Operator),
    ("\u{2260}", "!=", TokenKind::Operator),
];

/// The value of a superscript digit or minus: '²' → 2, '⁻' → -1 (a marker), None for none.
fn superscript_value(c: char) -> Option<i32> {
    match c {
        '\u{2070}' => Some(0),
        '\u{00b9}' => Some(1),
        '\u{00b2}' => Some(2),
        '\u{00b3}' => Some(3),
        '\u{207b}' => Some(-1),
        '\u{2074}'..='\u{2079}' => Some(c as i32 - 0x2070),
        _ => None,
    }
}

fn is_currency_symbol(c: char) -> bool {
    matches!(c, '€' | '$' | '£')
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `^\d{3}(\.\d+)?$` on a canonical number text.
fn is_three_digit_group(s: &str) -> bool {
    let (integer, fraction) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    integer.len() == 3 && all_digits(integer) && fraction.is_none_or(all_digits)
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    tokens: Vec<Token>,
}

impl Lexer<'_> {
    fn peek(&self, offset_chars: usize) -> Option<char> {
        self.src[self.pos..].chars().nth(offset_chars)
    }

    fn run(mut self) -> Vec<Token> {
        while let Some(c) = self.peek(0) {
            if c.is_whitespace() {
                self.pos += c.len_utf8();
                continue;
            }
            if c == '#' || (c == '/' && self.peek(1) == Some('/')) {
                break; // a comment
            }
            if c == '"' || (c == '\'' && !self.is_apostrophe()) {
                self.read_string(c);
            } else if c.is_ascii_digit()
                || (c == '.' && self.peek(1).is_some_and(|d| d.is_ascii_digit()))
            {
                self.read_number();
            } else if !self.read_symbol(c) {
                self.read_other(c);
            }
        }
        self.tokens
    }

    /// A `'` directly after a word, number or closing bracket is an apostrophe ("Jan's").
    fn is_apostrophe(&self) -> bool {
        let Some(last) = self.tokens.last() else {
            return false;
        };
        last.end() == self.pos
            && matches!(
                last.kind,
                TokenKind::Ident
                    | TokenKind::Number
                    | TokenKind::RParen
                    | TokenKind::RBracket
                    | TokenKind::Unknown
            )
    }

    fn push(&mut self, kind: TokenKind, text: String, start: usize, length: usize, number: f64) {
        self.tokens
            .push(Token::new(kind, text, start, length, number));
    }

    /// A token of the next `length` bytes, which it consumes.
    fn take(&mut self, kind: TokenKind, text: String, length: usize) {
        self.push(kind, text, self.pos, length, 0.0);
        self.pos += length;
    }

    fn read_string(&mut self, quote: char) {
        let start = self.pos;
        self.pos += quote.len_utf8();
        let mut content = String::new();
        let mut closed = false;
        let mut chars = self.src[self.pos..].char_indices();
        let mut consumed = 0;
        while let Some((i, c)) = chars.next() {
            consumed = i + c.len_utf8();
            if c == '\\' {
                if let Some((j, escaped)) = chars.next() {
                    content.push(escaped);
                    consumed = j + escaped.len_utf8();
                    continue;
                }
                content.push(c);
            } else if c == quote {
                closed = true;
                break;
            } else {
                content.push(c);
            }
        }
        self.pos += consumed;
        let mut token = Token::new(TokenKind::String, content, start, self.pos - start, 0.0);
        token.unterminated = !closed;
        self.tokens.push(token);
    }

    fn read_number(&mut self) {
        let start = self.pos;
        let b = self.src.as_bytes();
        let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
        while digit(self.pos) {
            self.pos += 1;
        }
        if b.get(self.pos) == Some(&b'.') && digit(self.pos + 1) {
            self.pos += 1;
            while digit(self.pos) {
                self.pos += 1;
            }
        }
        if matches!(b.get(self.pos), Some(b'e' | b'E')) {
            let digits_at = if matches!(b.get(self.pos + 1), Some(b'+' | b'-')) {
                2
            } else {
                1
            };
            if digit(self.pos + digits_at) {
                self.pos += digits_at;
                while digit(self.pos) {
                    self.pos += 1;
                }
            }
        }
        let text = self.src[start..self.pos].to_string();
        let number = text.parse::<f64>().unwrap_or(0.0);
        self.push(TokenKind::Number, text, start, self.pos - start, number);
    }

    /// Identifiers, degree signs, superscripts, currencies, brackets and operators.
    fn read_symbol(&mut self, c: char) -> bool {
        if is_ident_start(c) {
            self.read_identifier();
        } else if superscript_value(c).is_some() {
            self.read_superscript();
        } else if c == '°' {
            // °, °C, °F
            let next = self.peek(1);
            let unit_follows =
                matches!(next, Some('C' | 'F')) && !self.peek(2).is_some_and(is_ident_part);
            let length = if unit_follows {
                c.len_utf8() + 1
            } else {
                c.len_utf8()
            };
            let text = self.src[self.pos..self.pos + length].to_string();
            self.take(TokenKind::Ident, text, length);
        } else if c == '\u{2103}' || c == '\u{2109}' {
            // ℃ ℉
            self.take(
                TokenKind::Ident,
                if c == '\u{2103}' { "°C" } else { "°F" }.to_string(),
                c.len_utf8(),
            );
        } else if c == '∞' {
            self.take(TokenKind::Ident, "∞".to_string(), c.len_utf8());
        } else if is_currency_symbol(c) {
            self.take(TokenKind::Currency, c.to_string(), c.len_utf8());
        } else {
            return self.read_punctuation();
        }
        true
    }

    fn read_identifier(&mut self) {
        let start = self.pos;
        let len: usize = self.src[start..]
            .chars()
            .take_while(|&c| is_ident_part(c))
            .map(char::len_utf8)
            .sum();
        self.pos += len;
        self.push(
            TokenKind::Ident,
            self.src[start..self.pos].to_string(),
            start,
            len,
            0.0,
        );
    }

    fn read_superscript(&mut self) {
        let start = self.pos;
        let (mut negative, mut any, mut value) = (false, false, 0.0f64);
        for c in self.src[start..].chars() {
            let Some(v) = superscript_value(c) else { break };
            if v == -1 && (any || negative) {
                break;
            }
            if v == -1 {
                negative = true;
            } else {
                value = value * 10.0 + f64::from(v);
                any = true;
            }
            self.pos += c.len_utf8();
        }
        let kind = if any {
            TokenKind::Superscript
        } else {
            TokenKind::Unknown
        };
        let text = self.src[start..self.pos].to_string();
        self.push(
            kind,
            text,
            start,
            self.pos - start,
            if negative { -value } else { value },
        );
    }

    /// Brackets, separators and operators (SYMBOLS).
    fn read_punctuation(&mut self) -> bool {
        let rest = &self.src[self.pos..];
        match SYMBOLS
            .iter()
            .find(|(spelling, _, _)| rest.starts_with(spelling))
        {
            Some((spelling, canonical, kind)) => {
                self.take(*kind, canonical.to_string(), spelling.len());
                true
            }
            None => false,
        }
    }

    fn read_other(&mut self, c: char) {
        self.take(TokenKind::Unknown, c.to_string(), c.len_utf8());
    }
}

/// Splits an NFC-normalised expression into tokens; a `#` or `//` outside strings starts a
/// comment (the rest is dropped). Strings use "…" or '…', but a `'` right after a word, number or
/// closing bracket is an apostrophe ("Jan's": an Unknown token). Never fails.
pub(crate) fn lex(input: &str) -> Vec<Token> {
    Lexer {
        src: input,
        pos: 0,
        tokens: Vec::new(),
    }
    .run()
}

// --- number normalisation -------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Frame {
    kind: TokenKind,
    call: bool,
    semicolon: bool,
    /// The index of the opening bracket.
    open: usize,
    /// ',' directly inside.
    commas: i32,
    /// Of them: between digits without spaces ("2,5").
    glued: i32,
    /// Two of those in a row ("1,2,3"): a list of numbers, not decimals.
    chained: bool,
    /// A call whose glued commas are decimal commas (decided by arity).
    decimal: bool,
    /// A call whose glued commas fit its function both ways (`round(2,5)`).
    ambiguous: bool,
}

/// The bracket frames of a token list.
struct BracketFrames {
    frames: Vec<Frame>,
    /// The innermost frame of each token (None = top level); a bracket belongs to the frame it
    /// delimits.
    frame_of: Vec<Option<usize>>,
}

impl BracketFrames {
    fn opened_at(&self, i: usize) -> Option<&Frame> {
        self.frame_of[i].map(|f| &self.frames[f])
    }

    /// A ',' between digits at token `i` is a decimal comma (not an argument or item separator).
    fn comma_is_decimal(&self, i: usize) -> bool {
        match self.frame_of[i] {
            None => true,
            Some(f) => {
                let frame = &self.frames[f];
                frame.kind == TokenKind::LParen && (!frame.call || frame.semicolon || frame.decimal)
            }
        }
    }
}

/// An identifier directly before '(' that names a function (`max(`, `mod(`), not an operator
/// word or "of" (`20% z (…)`).
fn is_call_target(t: &Token) -> bool {
    if t.kind != TokenKind::Ident || is_of_word(&t.text) {
        return false;
    }
    !is_operator_word(&t.text) || eq_ignore_case(&t.text, "mod")
}

fn adjacent(a: &Token, b: &Token) -> bool {
    a.end() == b.pos
}

/// A ',' at `i` written between digits without spaces ("2,5", "1,000.5").
fn comma_between_digits(tokens: &[Token], i: usize) -> bool {
    if i < 1 || i + 1 >= tokens.len() || tokens[i].kind != TokenKind::Comma {
        return false;
    }
    let (before, after) = (&tokens[i - 1], &tokens[i + 1]);
    before.kind == TokenKind::Number
        && all_digits(&before.text)
        && after.kind == TokenKind::Number
        && after.text.starts_with(|c: char| c.is_ascii_digit())
        && adjacent(before, &tokens[i])
        && adjacent(&tokens[i], after)
}

/// Such a comma without a decimal point after it ("2,5"): a decimal comma or a separator.
fn glued_comma(tokens: &[Token], i: usize) -> bool {
    comma_between_digits(tokens, i) && !tokens[i + 1].text.contains('.')
}

/// The bracket frames of `tokens`.
fn compute_frames(tokens: &[Token]) -> BracketFrames {
    let mut out = BracketFrames {
        frames: Vec::new(),
        frame_of: Vec::with_capacity(tokens.len()),
    };
    let mut stack: Vec<usize> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        if matches!(t.kind, TokenKind::LParen | TokenKind::LBracket) {
            let call = t.kind == TokenKind::LParen && i > 0 && is_call_target(&tokens[i - 1]);
            out.frames.push(Frame {
                kind: t.kind,
                call,
                semicolon: false,
                open: i,
                commas: 0,
                glued: 0,
                chained: false,
                decimal: false,
                ambiguous: false,
            });
            stack.push(out.frames.len() - 1);
        }
        let top = stack.last().copied();
        out.frame_of.push(top);
        match t.kind {
            TokenKind::RParen | TokenKind::RBracket => {
                stack.pop();
            }
            TokenKind::Semicolon => {
                if let Some(top) = top {
                    out.frames[top].semicolon = true;
                }
            }
            TokenKind::Comma => {
                if let Some(top) = top {
                    let f = &mut out.frames[top];
                    f.commas += 1;
                    if glued_comma(tokens, i) {
                        f.glued += 1;
                        f.chained = f.chained || (i >= 2 && glued_comma(tokens, i - 2));
                    }
                }
            }
            _ => {}
        }
    }
    // `sqrt(2,25)` is sqrt(2.25): two arguments would be too many. `pow(2,5)` keeps two, and
    // `round(2,5)` fits both readings.
    for f in &mut out.frames {
        if !f.call || f.semicolon || f.glued == 0 || f.chained {
            continue;
        }
        // (A function of the notebook, or an unknown one: the arguments as written.)
        let Some((min, max)) = crate::evaluator::builtin_arity(&tokens[f.open - 1].text) else {
            continue;
        };
        let fits = |count: i32| count >= min && (max < 0 || count <= max);
        let decimal_fits = fits(f.commas + 1 - f.glued);
        let separated_fits = fits(f.commas + 1);
        f.decimal = decimal_fits && !separated_fits;
        f.ambiguous = decimal_fits && separated_fits;
    }
    out
}

fn merged_number(first: &Token, last: &Token, code: String) -> Token {
    let number = code.parse::<f64>().unwrap_or(0.0);
    Token::new(
        TokenKind::Number,
        code,
        first.pos,
        last.end() - first.pos,
        number,
    )
}

fn merge_decimal_commas(tokens: &[Token], locale: CalcLocale) -> Vec<Token> {
    let brackets = compute_frames(tokens);
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        if t.kind == TokenKind::LParen && brackets.opened_at(i).is_some_and(|f| f.ambiguous) {
            let mut t = t.clone();
            t.ambiguous_comma = true;
            out.push(t);
            i += 1;
            continue;
        }
        if !comma_between_digits(tokens, i + 1) || !brackets.comma_is_decimal(i + 1) {
            out.push(t.clone());
            i += 1;
            continue;
        }
        let next = &tokens[i + 2];
        if locale == CalcLocale::English && t.text.len() <= 3 && is_three_digit_group(&next.text) {
            // English thousands separators: 1,000 / 12,345,678.5
            let mut digits = t.text.clone();
            let mut j = i + 1;
            while j + 1 < tokens.len()
                && tokens[j].kind == TokenKind::Comma
                && tokens[j + 1].kind == TokenKind::Number
                && is_three_digit_group(&tokens[j + 1].text)
                && adjacent(&tokens[j - 1], &tokens[j])
                && adjacent(&tokens[j], &tokens[j + 1])
            {
                digits.push_str(&tokens[j + 1].text);
                j += 2;
                if digits.contains('.') {
                    break;
                }
            }
            out.push(merged_number(t, &tokens[j - 1], digits));
            i = j;
        } else if next.text.contains('.') {
            out.push(t.clone());
            i += 1;
        } else {
            out.push(merged_number(t, next, format!("{}.{}", t.text, next.text)));
            i += 3;
        }
    }
    out
}

fn is_group_space(c: char) -> bool {
    matches!(c, ' ' | '\u{00a0}' | '\u{2009}' | '\u{202f}')
}

fn merge_space_groups(tokens: &[Token], source: &str) -> Vec<Token> {
    let group_space_between = |a: &Token, b: &Token| {
        let gap = a.end();
        source[gap..]
            .chars()
            .next()
            .is_some_and(|c| is_group_space(c) && b.pos == gap + c.len_utf8())
    };
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        if t.kind == TokenKind::Number && t.text.len() <= 3 && all_digits(&t.text) {
            let mut code = t.text.clone();
            let mut j = i + 1;
            while j < tokens.len()
                && tokens[j].kind == TokenKind::Number
                && group_space_between(&tokens[j - 1], &tokens[j])
                && is_three_digit_group(&tokens[j].text)
            {
                code.push_str(&tokens[j].text);
                j += 1;
                if code.contains('.') {
                    break;
                }
            }
            if j > i + 1 {
                out.push(merged_number(t, &tokens[j - 1], code));
                i = j;
                continue;
            }
        }
        out.push(t.clone());
        i += 1;
    }
    out
}

/// Merges number tokens written with separators, by context and locale: "12,5" (a decimal
/// comma — outside function arguments and lists, or inside calls that use ';'), English
/// "1,000,000.5", and "1 000 000" / "12 345,5" (groups of three digits separated by one space,
/// no-break space or thin space). See `calc/lexer_p.h` for the commas inside calls.
pub(crate) fn normalize_numbers(
    tokens: Vec<Token>,
    source: &str,
    locale: CalcLocale,
) -> Vec<Token> {
    merge_space_groups(&merge_decimal_commas(&tokens, locale), source)
}

/// Words that are always operators: to, mod, and, or, xor, not (case-insensitive).
pub(crate) fn is_operator_word(word: &str) -> bool {
    ["to", "mod", "and", "or", "xor", "not"]
        .iter()
        .any(|w| eq_ignore_case(word, w))
}

/// Words meaning "of" after a percentage: of, z, od, von.
pub(crate) fn is_of_word(word: &str) -> bool {
    eq_ignore_case(word, "of")
        || word == "z"
        || eq_ignore_case(word, "od")
        || eq_ignore_case(word, "von")
}

#[cfg(test)]
mod tests {
    //! The tokenizer rows of `tests/core/calc/tst_calc_engine.cpp`.
    use super::*;

    /// "kind:text" of every token after number normalisation.
    fn tokens_in(src: &str, locale: CalcLocale) -> Vec<String> {
        normalize_numbers(lex(src), src, locale)
            .iter()
            .map(|t| {
                let kind = match t.kind {
                    TokenKind::Number => "num",
                    TokenKind::Ident => "id",
                    TokenKind::String => "str",
                    TokenKind::Operator => "op",
                    TokenKind::LParen
                    | TokenKind::RParen
                    | TokenKind::LBracket
                    | TokenKind::RBracket => "br",
                    TokenKind::Comma => "comma",
                    TokenKind::Semicolon => "semi",
                    TokenKind::Currency => "cur",
                    TokenKind::Superscript => "sup",
                    TokenKind::Unknown => "?",
                };
                format!("{kind}:{}", t.text)
            })
            .collect()
    }

    fn tokens(src: &str) -> Vec<String> {
        tokens_in(src, CalcLocale::Polish)
    }

    #[test]
    fn lex_simple() {
        assert_eq!(tokens("cena * 2"), ["id:cena", "op:*", "num:2"]);
        assert_eq!(tokens("ilość + żółć_2"), ["id:ilość", "op:+", "id:żółć_2"]);
        assert_eq!(
            tokens("1e5 + .5 + 1.25 + 2E-3"),
            [
                "num:1e5", "op:+", "num:.5", "op:+", "num:1.25", "op:+", "num:2E-3"
            ]
        );
        assert_eq!(tokens("2em"), ["num:2", "id:em"]);
    }

    #[test]
    fn lex_comments() {
        assert_eq!(tokens("2 + 3 # suma"), ["num:2", "op:+", "num:3"]);
        assert_eq!(tokens("2 + 3 // suma"), ["num:2", "op:+", "num:3"]);
        assert_eq!(tokens("\"a#b\" + 'c//d'"), ["str:a#b", "op:+", "str:c//d"]);
        assert_eq!(tokens("6 / 3"), ["num:6", "op:/", "num:3"]);
    }

    #[test]
    fn lex_symbols() {
        assert_eq!(
            tokens("2 × 3 ÷ 4 − 1"),
            ["num:2", "op:*", "num:3", "op:/", "num:4", "op:-", "num:1"]
        );
        assert_eq!(
            tokens("a ≤ b ≥ c ≠ d <> e ** f"),
            [
                "id:a", "op:<=", "id:b", "op:>=", "id:c", "op:!=", "id:d", "op:!=", "id:e", "op:^",
                "id:f"
            ]
        );
        assert_eq!(tokens("m²"), ["id:m", "sup:²"]);
        assert_eq!(
            tokens("20°C 90° 5℃ ∞ 2π"),
            [
                "num:20", "id:°C", "num:90", "id:°", "num:5", "id:°C", "id:∞", "num:2", "id:π"
            ]
        );
        assert_eq!(
            tokens("$12 + 5€ + £1"),
            [
                "cur:$", "num:12", "op:+", "num:5", "cur:€", "op:+", "cur:£", "num:1"
            ]
        );
        assert_eq!(tokens("2 @ 3 😀"), ["num:2", "?:@", "num:3", "?:😀"]);
        assert_eq!(
            tokens("a && b || c"),
            ["id:a", "op:and", "id:b", "op:or", "id:c"]
        );
    }

    #[test]
    fn lex_strings() {
        let t = lex("\"abc");
        assert_eq!(t.len(), 1);
        assert!(t[0].unterminated);
        assert_eq!(t[0].text, "abc");
        assert!(!lex("\"a\\\"b\"")[0].unterminated);
        assert_eq!(lex("\"a\\\"b\"")[0].text, "a\"b");
    }

    #[test]
    fn lex_apostrophes() {
        // An apostrophe right after a word is not a string quote ("Jan's"), as in the v1 engine.
        assert_eq!(tokens("Jan's share"), ["id:Jan", "?:'", "id:s", "id:share"]);
        assert_eq!(tokens("x' + 1"), ["id:x", "?:'", "op:+", "num:1"]);
        assert_eq!(
            tokens("concat('a','b')"),
            ["id:concat", "br:(", "str:a", "comma:,", "str:b", "br:)"]
        );
        assert_eq!(tokens("x = 'tekst'"), ["id:x", "op:=", "str:tekst"]);
    }

    #[test]
    fn lex_never_fails() {
        // (A lone surrogate cannot be a Rust string; U+FFFD stands for it.)
        for s in [
            "", "((((", "]]]", "\"", "'", "\\", "#", "//", "⁻", "°", "\u{FFFD}",
        ] {
            lex(s);
        }
    }

    #[test]
    fn numbers() {
        let rows = [
            ("12,5 + 1", "num:12.5 op:+ num:1"),
            ("(12,5 + 1) * 2", "br:( num:12.5 op:+ num:1 br:) op:* num:2"),
            ("max(1,5)", "id:max br:( num:1 comma:, num:5 br:)"),
            ("max(1,5; 2,5)", "id:max br:( num:1.5 semi:; num:2.5 br:)"),
            (
                "round(2,3456; 2)",
                "id:round br:( num:2.3456 semi:; num:2 br:)",
            ),
            ("[1,5]", "br:[ num:1 comma:, num:5 br:]"),
            ("1 000 000", "num:1000000"),
            ("1 000,5", "num:1000.5"),
            ("1 000 + 2 500", "num:1000 op:+ num:2500"),
            ("12 5", "num:12 num:5"),
            ("1, 5", "num:1 comma:, num:5"),
            ("1,5e3", "num:1.5e3"),
            ("1  000", "num:1 num:000"),
            ("20% z (12,5)", "num:20 op:% id:z br:( num:12.5 br:)"),
            // decimalCommaTokens
            ("sqrt(2,25)", "id:sqrt br:( num:2.25 br:)"),
            ("round(2,5)", "id:round br:( num:2 comma:, num:5 br:)"),
            ("pow(2,5)", "id:pow br:( num:2 comma:, num:5 br:)"),
            (
                "sum(1,2,3)",
                "id:sum br:( num:1 comma:, num:2 comma:, num:3 br:)",
            ),
        ];
        for (source, expected) in rows {
            assert_eq!(tokens(source).join(" "), expected, "{source}");
        }
    }

    #[test]
    fn english_numbers() {
        let rows = [
            ("1,000,000.5", "num:1000000.5"),
            ("1,000 + 2", "num:1000 op:+ num:2"),
            ("max(1,000)", "id:max br:( num:1 comma:, num:000 br:)"),
            ("12,5", "num:12.5"),
            ("1 000", "num:1000"),
        ];
        for (source, expected) in rows {
            assert_eq!(
                tokens_in(source, CalcLocale::English).join(" "),
                expected,
                "{source}"
            );
        }
    }
}
