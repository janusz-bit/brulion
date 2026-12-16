//! `QJsonDocument::fromJson()`: Qt 6.12's `QJsonPrivate::Parser`, step by step.

use crate::value::{JsonString, Object, Value, whole_i64};

/// The deepest nesting Qt reads.
const NESTING_LIMIT: usize = 1024;

/// Why a document was refused (`QJsonParseError::ParseError`, with Qt's numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParseErrorKind {
    UnterminatedObject = 1,
    MissingNameSeparator = 2,
    UnterminatedArray = 3,
    MissingValueSeparator = 4,
    IllegalValue = 5,
    TerminationByNumber = 6,
    IllegalNumber = 7,
    IllegalEscapeSequence = 8,
    IllegalUtf8String = 9,
    UnterminatedString = 10,
    MissingObject = 11,
    DeepNesting = 12,
    DocumentTooLarge = 13,
    GarbageAtEnd = 14,
}

/// A refused document (`QJsonParseError`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub error: ParseErrorKind,
    /// `QJsonParseError::offset`: the byte where the parser stood when it gave up (0 for a lone
    /// value that is no container, as `QJsonDocument::fromJson()` sets it).
    pub offset: usize,
}

impl ParseError {
    /// `QJsonParseError::errorString()`: Qt's English text.
    pub fn error_string(&self) -> &'static str {
        match self.error {
            ParseErrorKind::UnterminatedObject => "unterminated object",
            ParseErrorKind::MissingNameSeparator => "missing name separator",
            ParseErrorKind::UnterminatedArray => "unterminated array",
            ParseErrorKind::MissingValueSeparator => "missing value separator",
            ParseErrorKind::IllegalValue => "illegal value",
            ParseErrorKind::TerminationByNumber => "invalid termination by number",
            ParseErrorKind::IllegalNumber => "illegal number",
            ParseErrorKind::IllegalEscapeSequence => "invalid escape sequence",
            ParseErrorKind::IllegalUtf8String => "invalid UTF8 string",
            ParseErrorKind::UnterminatedString => "unterminated string",
            ParseErrorKind::MissingObject => "object is missing after a comma",
            ParseErrorKind::DeepNesting => "too deeply nested document",
            ParseErrorKind::DocumentTooLarge => "too large document",
            ParseErrorKind::GarbageAtEnd => "garbage at the end of the document",
        }
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.error_string())
    }
}

impl std::error::Error for ParseError {}

/// The document `json` holds: an object or an array (`QJsonDocument::fromJson()`); a lone value
/// that is no container is [`ParseErrorKind::IllegalValue`], as in Qt.
pub fn parse(json: &[u8]) -> Result<Value, ParseError> {
    let mut parser = Parser {
        json,
        pos: 0,
        nesting: 0,
    };
    let value = parser.parse().map_err(|error| ParseError {
        error,
        offset: parser.pos,
    })?;
    match value {
        Value::Array(_) | Value::Object(_) => Ok(value),
        _ => Err(ParseError {
            error: ParseErrorKind::IllegalValue,
            offset: 0,
        }),
    }
}

type Result<T, E = ParseErrorKind> = std::result::Result<T, E>;

const SPACE: u8 = 0x20;
const TAB: u8 = 0x09;
const LINE_FEED: u8 = 0x0a;
const RETURN: u8 = 0x0d;

/// A container being read: its values so far (an object's with the key whose value comes next).
enum Open {
    Array(Vec<Value>),
    Object(Vec<(JsonString, Value)>, JsonString),
}

struct Parser<'a> {
    json: &'a [u8],
    pos: usize,
    nesting: usize,
}

impl Parser<'_> {
    fn byte(&self) -> u8 {
        self.json[self.pos]
    }

    fn remaining(&self) -> usize {
        self.json.len() - self.pos
    }

    fn eat_bom(&mut self) {
        if self.remaining() > 3 && self.json[self.pos..].starts_with(&[0xef, 0xbb, 0xbf]) {
            self.pos += 3;
        }
    }

    /// Skips JSON's white space; true when something follows.
    fn eat_space(&mut self) -> bool {
        while self.pos < self.json.len() {
            match self.byte() {
                SPACE | TAB | LINE_FEED | RETURN => self.pos += 1,
                _ => break,
            }
        }
        self.pos < self.json.len()
    }

    /// The next structural character (consumed), 0 for anything else (consumed too) or the end.
    fn next_token(&mut self) -> u8 {
        if !self.eat_space() {
            return 0;
        }
        let token = self.byte();
        self.pos += 1;
        match token {
            b'[' | b'{' | b':' | b',' | b']' | b'}' | b'"' => token,
            _ => 0,
        }
    }

    fn parse(&mut self) -> Result<Value> {
        self.eat_bom();
        if !self.eat_space() {
            return Err(ParseErrorKind::IllegalValue);
        }
        let value = if self.byte() == b'"' {
            self.pos += 1;
            Value::String(self.parse_string()?)
        } else {
            self.parse_value()?
        };
        self.eat_space();
        if self.pos < self.json.len() {
            return Err(ParseErrorKind::GarbageAtEnd);
        }
        Ok(value)
    }

    /// Opens a container: one level deeper, refused beyond Qt's limit.
    fn enter(&mut self) -> Result<()> {
        self.nesting += 1;
        if self.nesting > NESTING_LIMIT {
            return Err(ParseErrorKind::DeepNesting);
        }
        Ok(())
    }

    /// A member's key (after its opening quote) and its name separator, up to its value.
    fn member_key(&mut self) -> Result<JsonString> {
        let key = self.parse_string()?;
        if self.next_token() != b':' {
            return Err(ParseErrorKind::MissingNameSeparator);
        }
        if !self.eat_space() {
            return Err(ParseErrorKind::UnterminatedObject);
        }
        Ok(key)
    }

    /// `true`, `false`, `null`, a string or a number: a whole value; `[` or `{`: a container
    /// opened (its first member or element is next, or it is already closed when empty).
    fn begin_value(&mut self, open: &mut Vec<Open>) -> Result<Option<Value>> {
        let c = self.byte();
        self.pos += 1;
        match c {
            b'n' => self.literal(b"ull", Value::Null).map(Some),
            b't' => self.literal(b"rue", Value::Bool(true)).map(Some),
            b'f' => self.literal(b"alse", Value::Bool(false)).map(Some),
            b'"' => Ok(Some(Value::String(self.parse_string()?))),
            b'[' => {
                self.enter()?;
                if !self.eat_space() {
                    return Err(ParseErrorKind::UnterminatedArray);
                }
                if self.byte() == b']' {
                    self.next_token();
                    self.nesting -= 1;
                    return Ok(Some(Value::Array(Vec::new())));
                }
                open.push(Open::Array(Vec::new()));
                Ok(None)
            }
            b'{' => {
                self.enter()?;
                match self.next_token() {
                    b'"' => {
                        let key = self.member_key()?;
                        open.push(Open::Object(Vec::new(), key));
                        Ok(None)
                    }
                    b'}' => {
                        self.nesting -= 1;
                        Ok(Some(Value::Object(Object::from_parsed(Vec::new()))))
                    }
                    _ => Err(ParseErrorKind::UnterminatedObject),
                }
            }
            b',' => Err(ParseErrorKind::IllegalValue),
            b'}' | b']' => Err(ParseErrorKind::MissingObject),
            _ => {
                self.pos -= 1;
                self.parse_number().map(Some)
            }
        }
    }

    /// A value at the position (white space already skipped): Qt's recursive descent
    /// (`parseValue()`, `parseArray()`, `parseObject()`) with its own stack of open containers
    /// instead of the thread's, so that the deepest nesting Qt reads fits any thread's stack.
    fn parse_value(&mut self) -> Result<Value> {
        let mut open: Vec<Open> = Vec::new();
        'values: loop {
            let Some(mut value) = self.begin_value(&mut open)? else {
                continue;
            };
            // A whole value: into the container it is in, closing those it ends.
            loop {
                let Some(container) = open.last_mut() else {
                    return Ok(value);
                };
                match container {
                    Open::Array(values) => {
                        values.push(value);
                        match self.next_token() {
                            b']' => {}
                            b',' => {
                                if !self.eat_space() {
                                    return Err(ParseErrorKind::UnterminatedArray);
                                }
                                continue 'values;
                            }
                            _ => {
                                return Err(if self.eat_space() {
                                    ParseErrorKind::MissingValueSeparator
                                } else {
                                    ParseErrorKind::UnterminatedArray
                                });
                            }
                        }
                    }
                    Open::Object(members, key) => {
                        members.push((std::mem::take(key), value));
                        let mut token = self.next_token();
                        if token == b',' {
                            token = self.next_token();
                            if token == b'}' {
                                return Err(ParseErrorKind::MissingObject);
                            }
                            if token == b'"' {
                                *key = self.member_key()?;
                                continue 'values;
                            }
                        }
                        if token != b'}' {
                            return Err(ParseErrorKind::UnterminatedObject);
                        }
                    }
                }
                self.nesting -= 1;
                value = match open.pop() {
                    Some(Open::Array(values)) => Value::Array(values),
                    Some(Open::Object(members, _)) => Value::Object(Object::from_parsed(members)),
                    None => unreachable!("a container was open"),
                };
            }
        }
    }

    /// `rest` follows (after the letter already read), else an illegal value.
    fn literal(&mut self, rest: &[u8], value: Value) -> Result<Value> {
        if self.remaining() < rest.len() {
            return Err(ParseErrorKind::IllegalValue);
        }
        for &expected in rest {
            let got = self.byte();
            self.pos += 1;
            if got != expected {
                return Err(ParseErrorKind::IllegalValue);
            }
        }
        Ok(value)
    }

    fn digit_here(&self) -> bool {
        self.pos < self.json.len() && self.byte().is_ascii_digit()
    }

    fn parse_number(&mut self) -> Result<Value> {
        let start = self.pos;
        let mut is_int = true;
        if self.pos < self.json.len() && self.byte() == b'-' {
            self.pos += 1;
        }
        if self.pos < self.json.len() && self.byte() == b'0' {
            self.pos += 1;
        } else {
            while self.digit_here() {
                self.pos += 1;
            }
        }
        if self.pos < self.json.len() && self.byte() == b'.' {
            self.pos += 1;
            while self.digit_here() {
                is_int = is_int && self.byte() == b'0';
                self.pos += 1;
            }
        }
        if self.pos < self.json.len() && matches!(self.byte(), b'e' | b'E') {
            is_int = false;
            self.pos += 1;
            if self.pos < self.json.len() && matches!(self.byte(), b'-' | b'+') {
                self.pos += 1;
            }
            while self.digit_here() {
                self.pos += 1;
            }
        }
        // (Only ASCII digits, '-', '+', '.', 'e' and 'E' were taken: valid UTF-8.)
        let number = std::str::from_utf8(&self.json[start..self.pos]).unwrap_or_default();
        if is_int && let Ok(n) = number.parse::<i64>() {
            return Ok(Value::Integer(n));
        }
        // `QByteArray::toDouble()`: refused when it overflows to infinity or underflows to zero.
        let d: f64 = number.parse().map_err(|_| ParseErrorKind::IllegalNumber)?;
        let mantissa = number.split(['e', 'E']).next().unwrap_or_default();
        let underflow = d == 0.0 && mantissa.bytes().any(|b| (b'1'..=b'9').contains(&b));
        if !d.is_finite() || underflow {
            return Err(ParseErrorKind::IllegalNumber);
        }
        Ok(match whole_i64(d) {
            Some(n) => Value::Integer(n),
            None => Value::Double(d),
        })
    }

    /// The UTF-8 character at the position (moved past it), `None` when the bytes are none.
    fn utf8_char(&mut self) -> Option<char> {
        let rest = &self.json[self.pos..];
        let len = match rest[0] {
            0x00..=0x7f => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => return None,
        };
        let c = std::str::from_utf8(rest.get(..len)?).ok()?.chars().next()?;
        self.pos += len;
        Some(c)
    }

    /// A string after its opening quote, up to and past its closing one.
    fn parse_string(&mut self) -> Result<JsonString> {
        let start = self.pos;
        // Without escapes: the UTF-8 as it is.
        let mut escaped = false;
        while self.pos < self.json.len() {
            match self.byte() {
                b'"' => break,
                b'\\' => {
                    escaped = true;
                    break;
                }
                _ => {
                    if self.utf8_char().is_none() {
                        return Err(ParseErrorKind::IllegalUtf8String);
                    }
                }
            }
        }
        if !escaped {
            if self.pos >= self.json.len() {
                // (Qt steps past the end first: the error's offset is one beyond it.)
                self.pos += 1;
                return Err(ParseErrorKind::UnterminatedString);
            }
            let text = std::str::from_utf8(&self.json[start..self.pos]).unwrap_or_default();
            self.pos += 1;
            return Ok(JsonString::unescaped(text));
        }
        // With escapes: UTF-16, as Qt keeps such a string (a lone `\uD800` stays one).
        self.pos = start;
        let mut units: Vec<u16> = Vec::new();
        while self.pos < self.json.len() {
            match self.byte() {
                b'"' => break,
                b'\\' => {
                    let ch = self
                        .escape_sequence()
                        .ok_or(ParseErrorKind::IllegalEscapeSequence)?;
                    push_ucs4(&mut units, ch);
                }
                _ => {
                    let c = self.utf8_char().ok_or(ParseErrorKind::IllegalUtf8String)?;
                    push_ucs4(&mut units, u32::from(c));
                }
            }
        }
        self.pos += 1;
        if self.pos > self.json.len() {
            return Err(ParseErrorKind::UnterminatedString);
        }
        Ok(JsonString::from_utf16(&units))
    }

    /// The code point of the escape at the position (its backslash), moved past it.
    fn escape_sequence(&mut self) -> Option<u32> {
        self.pos += 1;
        if self.pos >= self.json.len() {
            return None;
        }
        let escaped = self.byte();
        self.pos += 1;
        Some(match escaped {
            b'"' => 0x22,
            b'\\' => 0x5c,
            b'/' => 0x2f,
            b'b' => 0x08,
            b'f' => 0x0c,
            b'n' => 0x0a,
            b'r' => 0x0d,
            b't' => 0x09,
            b'u' => {
                if self.remaining() < 4 {
                    return None;
                }
                let mut ch = 0u32;
                for _ in 0..4 {
                    ch = ch << 4 | char::from(self.byte()).to_digit(16)?;
                    self.pos += 1;
                }
                ch
            }
            // (Not as strict as it could be: "allows for more JSON files to be parsed".)
            other => u32::from(other),
        })
    }
}

/// `QChar::fromUcs4()` appended: one unit, or a surrogate pair above U+FFFF.
fn push_ucs4(units: &mut Vec<u16>, ch: u32) {
    if ch <= 0xffff {
        units.push(ch as u16);
    } else if let Some(c) = char::from_u32(ch) {
        let mut buffer = [0u16; 2];
        units.extend_from_slice(c.encode_utf16(&mut buffer));
    }
}
