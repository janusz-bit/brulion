//! Iterative, zero-recursion, bounded RFC 8259 JSON flat-object reader and canonical writer.

use std::collections::BTreeMap;

/// Maximum nesting depth permitted when skipping nested arrays/objects inside a JSON object.
const MAX_JSON_DEPTH: usize = 32;
/// Maximum number of top-level keys accepted in a single flat JSON object.
const MAX_JSON_KEYS: usize = 256;
/// Maximum decoded byte length of any single JSON string value.
const MAX_JSON_STRING_BYTES: usize = 16 * 1024;

/// Top-level JSON scalar value extracted by [`parse_flat_object`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonScalar {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        if self.pos + 4 > self.bytes.len() {
            return None;
        }
        let mut val: u16 = 0;
        for &b in &self.bytes[self.pos..self.pos + 4] {
            let nibble = match b {
                b'0'..=b'9' => u16::from(b - b'0'),
                b'a'..=b'f' => u16::from(b - b'a' + 10),
                b'A'..=b'F' => u16::from(b - b'A' + 10),
                _ => return None,
            };
            val = (val << 4) | nibble;
        }
        self.pos += 4;
        Some(val)
    }

    fn parse_string(&mut self, max_bytes: usize) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while let Some(b) = self.peek() {
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b < 0x20 {
                return None;
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.peek()?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let first = self.parse_hex4()?;
                        let ch = if (0xD800..=0xDBFF).contains(&first) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return None;
                            }
                            self.pos += 2;
                            let second = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&second) {
                                return None;
                            }
                            let cp = 0x10000
                                + (((u32::from(first) - 0xD800) << 10)
                                    | (u32::from(second) - 0xDC00));
                            char::from_u32(cp)?
                        } else if (0xDC00..=0xDFFF).contains(&first) {
                            return None;
                        } else {
                            char::from_u32(u32::from(first))?
                        };
                        out.push(ch);
                    }
                    _ => return None,
                }
            } else if b < 0x80 {
                self.pos += 1;
                out.push(b as char);
            } else {
                // Multi-byte UTF-8 sequence.
                let rest = std::str::from_utf8(&self.bytes[self.pos..]).ok()?;
                let ch = rest.chars().next()?;
                self.pos += ch.len_utf8();
                out.push(ch);
            }
            if out.len() > max_bytes {
                return None;
            }
        }
        None
    }

    /// Skips a JSON string without allocating its decoded contents.
    fn skip_string(&mut self) -> bool {
        if self.peek() != Some(b'"') {
            return false;
        }
        self.pos += 1;
        while let Some(b) = self.peek() {
            if b == b'"' {
                self.pos += 1;
                return true;
            }
            if b < 0x20 {
                return false;
            }
            if b == b'\\' {
                self.pos += 1;
                let Some(esc) = self.peek() else {
                    return false;
                };
                self.pos += 1;
                if esc == b'u' {
                    if self.parse_hex4().is_none() {
                        return false;
                    }
                } else if !matches!(esc, b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') {
                    return false;
                }
            } else {
                self.pos += 1;
            }
        }
        false
    }

    fn consume_literal(&mut self, lit: &[u8]) -> bool {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    /// Parses a JSON number token, returning `Some(Some(i64))` for integers, `Some(None)` for
    /// valid floats/overflowing numbers, or `None` for malformed numbers.
    fn parse_number(&mut self) -> Option<Option<i64>> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => {
                self.pos += 1;
            }
            b'1'..=b'9' => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if is_float {
            Some(None)
        } else {
            let slice = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
            Some(slice.parse::<i64>().ok())
        }
    }

    /// Iteratively skips a nested JSON array or object (zero recursion, strict depth cap).
    fn skip_container(&mut self) -> bool {
        #[derive(Clone, Copy)]
        enum Frame {
            Array { need_value: bool, after_value: bool },
            Object { expect_key: bool, after_value: bool },
        }

        let Some(open) = self.peek() else {
            return false;
        };
        let first = match open {
            b'[' => Frame::Array {
                need_value: false,
                after_value: false,
            },
            b'{' => Frame::Object {
                expect_key: false,
                after_value: false,
            },
            _ => return false,
        };
        self.pos += 1;
        let mut stack: Vec<Frame> = Vec::with_capacity(8);
        stack.push(first);

        while let Some(top) = stack.last_mut() {
            self.skip_ws();
            match *top {
                Frame::Array {
                    need_value,
                    after_value,
                } => {
                    if !need_value && self.peek() == Some(b']') {
                        self.pos += 1;
                        stack.pop();
                        continue;
                    }
                    if after_value {
                        if self.peek() != Some(b',') {
                            return false;
                        }
                        self.pos += 1;
                        *top = Frame::Array {
                            need_value: true,
                            after_value: false,
                        };
                        continue;
                    }
                    *top = Frame::Array {
                        need_value: false,
                        after_value: true,
                    };
                }
                Frame::Object {
                    expect_key,
                    after_value,
                } => {
                    if !expect_key && self.peek() == Some(b'}') {
                        self.pos += 1;
                        stack.pop();
                        continue;
                    }
                    if after_value {
                        if self.peek() != Some(b',') {
                            return false;
                        }
                        self.pos += 1;
                        *top = Frame::Object {
                            expect_key: true,
                            after_value: false,
                        };
                        continue;
                    }
                    if !self.skip_string() {
                        return false;
                    }
                    self.skip_ws();
                    if self.peek() != Some(b':') {
                        return false;
                    }
                    self.pos += 1;
                    self.skip_ws();
                    *top = Frame::Object {
                        expect_key: false,
                        after_value: true,
                    };
                }
            }

            // Read one value for the current frame.
            self.skip_ws();
            match self.peek() {
                Some(b'[') => {
                    if stack.len() >= MAX_JSON_DEPTH {
                        return false;
                    }
                    self.pos += 1;
                    stack.push(Frame::Array {
                        need_value: false,
                        after_value: false,
                    });
                }
                Some(b'{') => {
                    if stack.len() >= MAX_JSON_DEPTH {
                        return false;
                    }
                    self.pos += 1;
                    stack.push(Frame::Object {
                        expect_key: false,
                        after_value: false,
                    });
                }
                Some(b'"') => {
                    if !self.skip_string() {
                        return false;
                    }
                }
                Some(b't') => {
                    if !self.consume_literal(b"true") {
                        return false;
                    }
                }
                Some(b'f') => {
                    if !self.consume_literal(b"false") {
                        return false;
                    }
                }
                Some(b'n') => {
                    if !self.consume_literal(b"null") {
                        return false;
                    }
                }
                Some(b'-' | b'0'..=b'9') => {
                    if self.parse_number().is_none() {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        true
    }
}

/// Parses a top-level RFC 8259 JSON object into scalar key-value entries.
///
/// Nested objects/arrays and floating-point numbers are validated iteratively (bounded to depth
/// 32, zero recursion) and skipped; malformed JSON or inputs exceeding `max_bytes` return `None`.
pub fn parse_flat_object(input: &[u8], max_bytes: usize) -> Option<BTreeMap<String, JsonScalar>> {
    if input.len() > max_bytes {
        return None;
    }
    let slice = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
    // Validate UTF-8 up front so all string slices are valid UTF-8.
    let _ = std::str::from_utf8(slice).ok()?;

    let mut cur = Cursor::new(slice);
    cur.skip_ws();
    if cur.peek() != Some(b'{') {
        return None;
    }
    cur.pos += 1;

    let mut map = BTreeMap::new();
    cur.skip_ws();
    if cur.peek() == Some(b'}') {
        cur.pos += 1;
        cur.skip_ws();
        return (cur.pos == cur.bytes.len()).then_some(map);
    }

    loop {
        if map.len() >= MAX_JSON_KEYS {
            return None;
        }
        cur.skip_ws();
        let key = cur.parse_string(256)?;
        cur.skip_ws();
        if cur.peek() != Some(b':') {
            return None;
        }
        cur.pos += 1;
        cur.skip_ws();

        match cur.peek()? {
            b'"' => {
                let s = cur.parse_string(MAX_JSON_STRING_BYTES)?;
                map.insert(key, JsonScalar::Str(s));
            }
            b't' => {
                if !cur.consume_literal(b"true") {
                    return None;
                }
                map.insert(key, JsonScalar::Bool(true));
            }
            b'f' => {
                if !cur.consume_literal(b"false") {
                    return None;
                }
                map.insert(key, JsonScalar::Bool(false));
            }
            b'n' => {
                if !cur.consume_literal(b"null") {
                    return None;
                }
                map.insert(key, JsonScalar::Null);
            }
            b'-' | b'0'..=b'9' => {
                let num = cur.parse_number()?;
                if let Some(int_val) = num {
                    map.insert(key, JsonScalar::Int(int_val));
                }
            }
            b'{' | b'[' => {
                if !cur.skip_container() {
                    return None;
                }
            }
            _ => return None,
        }

        cur.skip_ws();
        match cur.peek() {
            Some(b',') => {
                cur.pos += 1;
            }
            Some(b'}') => {
                cur.pos += 1;
                break;
            }
            _ => return None,
        }
    }

    cur.skip_ws();
    (cur.pos == cur.bytes.len()).then_some(map)
}

fn push_escaped_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Serializes flat key-value pairs into compact, valid RFC 8259 JSON.
pub fn write_flat_object(fields: &[(&str, JsonScalar)]) -> String {
    let mut out = String::with_capacity(256);
    out.push('{');
    for (idx, (key, val)) in fields.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        push_escaped_json_string(&mut out, key);
        out.push(':');
        match val {
            JsonScalar::Null => out.push_str("null"),
            JsonScalar::Bool(true) => out.push_str("true"),
            JsonScalar::Bool(false) => out.push_str("false"),
            JsonScalar::Int(n) => {
                use std::fmt::Write as _;
                let _ = write!(out, "{n}");
            }
            JsonScalar::Str(s) => push_escaped_json_string(&mut out, s),
        }
    }
    out.push('}');
    out
}
