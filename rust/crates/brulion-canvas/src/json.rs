//! A JSON reader that keeps where everything is (`json_p.h`, `json.cpp`): every value with its span
//! in the text, objects with their members in the order written (duplicates too), arrays with their
//! items — what writing a canvas back byte for byte needs. Bounded: nesting depth and the number of
//! values are limited, so a hostile file cannot make it allocate without end. Plus JSON.stringify's
//! writing of strings and numbers. Positions are byte offsets (R5).

/// Deepest nesting read (a canvas needs 3: the root, its arrays, the items; unknown values of
/// plugins a few more).
pub const MAX_JSON_DEPTH: usize = 64;
/// Most values read in one text (every number, string, array and object counts).
pub const MAX_JSON_VALUES: usize = 400_000;

/// A member of an object: `"key": value` with the whitespace before it.
#[derive(Debug, Clone)]
pub struct JsonMember {
    /// Decoded.
    pub key: String,
    /// The whitespace before the key starts here (after `{` or `,`).
    pub lead_from: usize,
    /// The key's opening quote.
    pub key_from: usize,
    /// After its closing quote.
    pub key_to: usize,
    pub value: JsonValue,
}

/// The kind of a [`JsonValue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JsonKind {
    #[default]
    Null,
    Bool,
    Number,
    String,
    Array,
    Object,
}

/// A value with its span.
#[derive(Debug, Clone, Default)]
pub struct JsonValue {
    pub kind: JsonKind,
    /// The value's first byte.
    pub from: usize,
    /// After its last one.
    pub to: usize,
    pub boolean: bool,
    pub number: f64,
    /// Decoded (strings).
    pub string: String,
    /// Arrays: the items.
    pub items: Vec<JsonValue>,
    /// Where each item's leading whitespace starts (after `[` or `,`), arrays only.
    pub item_leads: Vec<usize>,
    /// Objects: the members.
    pub members: Vec<JsonMember>,
    /// Where the whitespace before the closing bracket starts (arrays and objects).
    pub close_from: usize,
}

impl JsonValue {
    pub fn is_string(&self) -> bool {
        self.kind == JsonKind::String
    }
    pub fn is_number(&self) -> bool {
        self.kind == JsonKind::Number
    }
    pub fn is_object(&self) -> bool {
        self.kind == JsonKind::Object
    }
    pub fn is_array(&self) -> bool {
        self.kind == JsonKind::Array
    }
    /// The last member named `key` (JSON.parse keeps the last of duplicates).
    pub fn member(&self, key: &str) -> Option<&JsonMember> {
        self.members.iter().rev().find(|m| m.key == key)
    }
}

/// Why a text could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonError {
    Syntax,
    TooDeep,
    TooLarge,
}

/// A parsed text.
#[derive(Debug, Clone)]
pub struct JsonDocument {
    pub root: JsonValue,
    /// Where the root value starts (after whitespace and a BOM).
    pub root_from: usize,
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

fn hex_value(b: u8) -> Option<u32> {
    (b as char).to_digit(16)
}

struct Parser<'a> {
    text: &'a str,
    b: &'a [u8],
    pos: usize,
    values: usize,
    error: Option<JsonError>,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self.pos < self.b.len() && is_space(self.b[self.pos]) {
            self.pos += 1;
        }
    }

    fn fail<T>(&mut self, e: JsonError) -> Option<T> {
        if self.error.is_none() {
            self.error = Some(e);
        }
        None
    }

    /// A syntax error: false.
    fn err(&mut self) -> bool {
        self.fail::<()>(JsonError::Syntax);
        false
    }

    fn at(&self, b: u8) -> bool {
        self.pos < self.b.len() && self.b[self.pos] == b
    }

    fn value(&mut self, depth: usize) -> Option<JsonValue> {
        if depth > MAX_JSON_DEPTH {
            return self.fail(JsonError::TooDeep);
        }
        self.values += 1;
        if self.values > MAX_JSON_VALUES {
            return self.fail(JsonError::TooLarge);
        }
        if self.pos >= self.b.len() {
            return self.fail(JsonError::Syntax);
        }
        let mut v = JsonValue {
            from: self.pos,
            ..JsonValue::default()
        };
        let ok = match self.b[self.pos] {
            b'{' => self.object(&mut v, depth),
            b'[' => self.array(&mut v, depth),
            b'"' => {
                v.kind = JsonKind::String;
                match self.string() {
                    Some(s) => {
                        v.string = s;
                        true
                    }
                    None => false,
                }
            }
            b't' => self.literal("true", &mut v, JsonKind::Bool, true),
            b'f' => self.literal("false", &mut v, JsonKind::Bool, false),
            b'n' => self.literal("null", &mut v, JsonKind::Null, false),
            _ => self.number(&mut v),
        };
        if !ok {
            return None;
        }
        v.to = self.pos;
        Some(v)
    }

    fn literal(&mut self, word: &str, v: &mut JsonValue, kind: JsonKind, b: bool) -> bool {
        if !self.b[self.pos..].starts_with(word.as_bytes()) {
            return self.err();
        }
        self.pos += word.len();
        v.kind = kind;
        v.boolean = b;
        true
    }

    fn digits(&mut self) -> usize {
        let s = self.pos;
        while self.pos < self.b.len() && self.b[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        self.pos - s
    }

    fn number(&mut self, v: &mut JsonValue) -> bool {
        let start = self.pos;
        if self.at(b'-') {
            self.pos += 1;
        }
        if self.digits() == 0 {
            return self.err();
        }
        if self.at(b'.') {
            self.pos += 1;
            if self.digits() == 0 {
                return self.err();
            }
        }
        if self.at(b'e') || self.at(b'E') {
            self.pos += 1;
            if self.at(b'+') || self.at(b'-') {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return self.err();
            }
        }
        v.kind = JsonKind::Number;
        // `QLocale::c().toDouble()`: an overflow (1e999) or an underflow (1e-999) is no number to
        // it; the C++ then takes infinity with the text's sign (out of every limit).
        v.number = brulion_qt::to_double(&self.text[start..self.pos]).unwrap_or(
            if self.b[start] == b'-' {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            },
        );
        true
    }

    /// A string from its opening quote; `\u` escapes of a surrogate pair become one character, a
    /// lone surrogate U+FFFD (the C++ keeps it in its UTF-16).
    fn string(&mut self) -> Option<String> {
        self.pos += 1; // the opening quote
        let start = self.pos;
        while self.pos < self.b.len() && self.b[self.pos] != b'"' && self.b[self.pos] != b'\\' {
            self.pos += 1;
        }
        let mut out = self.text[start..self.pos].to_owned();
        if self.at(b'"') {
            self.pos += 1;
            return Some(out);
        }
        let mut high: Option<u32> = None; // a high surrogate escape waiting for its pair
        loop {
            if self.pos >= self.b.len() {
                return self.fail(JsonError::Syntax); // no closing quote
            }
            let c = self.b[self.pos];
            let low = if c == b'\\' && self.b.get(self.pos + 1) == Some(&b'u') {
                self.unit_at(self.pos + 2)
                    .filter(|u| (0xDC00..0xE000).contains(u))
            } else {
                None
            };
            if let Some(h) = high.take() {
                if let Some(l) = low {
                    self.pos += 6;
                    let cp = 0x10000 + ((h - 0xD800) << 10) + (l - 0xDC00);
                    out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                    continue;
                }
                out.push('\u{FFFD}');
            }
            if c == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if c != b'\\' {
                let next = self.text[self.pos..].chars().next().unwrap_or('\u{FFFD}');
                out.push(next);
                self.pos += next.len_utf8();
                continue;
            }
            self.pos += 1;
            if self.pos >= self.b.len() {
                return self.fail(JsonError::Syntax);
            }
            let e = self.b[self.pos];
            self.pos += 1;
            match e {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\u{8}'),
                b'f' => out.push('\u{c}'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let Some(code) = self.unit_at(self.pos) else {
                        return self.fail(JsonError::Syntax);
                    };
                    self.pos += 4;
                    if (0xD800..0xDC00).contains(&code) {
                        high = Some(code);
                    } else if (0xDC00..0xE000).contains(&code) {
                        out.push('\u{FFFD}');
                    } else {
                        out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    }
                }
                _ => return self.fail(JsonError::Syntax),
            }
        }
    }

    /// The four hex digits at `at` as a UTF-16 unit.
    fn unit_at(&self, at: usize) -> Option<u32> {
        if at + 4 > self.b.len() {
            return None;
        }
        let mut code = 0;
        for i in 0..4 {
            code = code * 16 + hex_value(self.b[at + i])?;
        }
        Some(code)
    }

    fn array(&mut self, v: &mut JsonValue, depth: usize) -> bool {
        v.kind = JsonKind::Array;
        self.pos += 1; // [
        let mut lead = self.pos;
        self.skip_space();
        if self.at(b']') {
            v.close_from = lead;
            self.pos += 1;
            return true;
        }
        loop {
            let Some(item) = self.value(depth + 1) else {
                return false;
            };
            v.items.push(item);
            v.item_leads.push(lead);
            let after_item = self.pos;
            self.skip_space();
            if self.pos >= self.b.len() {
                return self.err();
            }
            if self.at(b',') {
                self.pos += 1;
                lead = self.pos;
                self.skip_space();
                continue;
            }
            if self.at(b']') {
                v.close_from = after_item;
                self.pos += 1;
                return true;
            }
            return self.err();
        }
    }

    fn object(&mut self, v: &mut JsonValue, depth: usize) -> bool {
        v.kind = JsonKind::Object;
        self.pos += 1; // {
        let mut lead = self.pos;
        self.skip_space();
        if self.at(b'}') {
            v.close_from = lead;
            self.pos += 1;
            return true;
        }
        loop {
            if !self.at(b'"') {
                return self.err();
            }
            let key_from = self.pos;
            let Some(key) = self.string() else {
                return false;
            };
            let key_to = self.pos;
            self.skip_space();
            if !self.at(b':') {
                return self.err();
            }
            self.pos += 1;
            self.skip_space();
            let Some(value) = self.value(depth + 1) else {
                return false;
            };
            v.members.push(JsonMember {
                key,
                lead_from: lead,
                key_from,
                key_to,
                value,
            });
            let after_value = self.pos;
            self.skip_space();
            if self.pos >= self.b.len() {
                return self.err();
            }
            if self.at(b',') {
                self.pos += 1;
                lead = self.pos;
                self.skip_space();
                continue;
            }
            if self.at(b'}') {
                v.close_from = after_value;
                self.pos += 1;
                return true;
            }
            return self.err();
        }
    }
}

/// Parse `text` (one JSON value, whitespace around it allowed; a leading BOM skipped).
pub fn parse_json(text: &str) -> Result<JsonDocument, JsonError> {
    let mut p = Parser {
        text,
        b: text.as_bytes(),
        pos: 0,
        values: 0,
        error: None,
    };
    if text.starts_with('\u{FEFF}') {
        p.pos = 3;
    }
    p.skip_space();
    let root_from = p.pos;
    let root = p.value(0);
    match root {
        Some(root) => {
            p.skip_space();
            if p.pos != p.b.len() {
                return Err(p.error.unwrap_or(JsonError::Syntax));
            }
            Ok(JsonDocument { root, root_from })
        }
        None => Err(p.error.unwrap_or(JsonError::Syntax)),
    }
}

/// `s` as JSON.stringify writes it (quotes included; non-ASCII written as it is, control
/// characters escaped). A lone surrogate cannot reach Rust (the C++ writes it as `\udXXX`).
pub fn json_string(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let u = c as usize;
                out.push_str("\\u00");
                out.push(HEX[(u >> 4) & 0xf] as char);
                out.push(HEX[u & 0xf] as char);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A number as JSON.stringify writes it: integers without a fraction, others in their shortest
/// form ("1.5e-7", "1e+21" beyond the fixed range); non-finite numbers as 0 (JSON has none).
pub fn json_number(v: f64) -> String {
    if !v.is_finite() || v == 0.0 {
        return "0".into(); // (also -0, as JSON.stringify)
    }
    let a = v.abs();
    if a < 1e21 && v.floor() == v {
        return brulion_qt::number_f(v, 0);
    }
    if (1e-6..1e21).contains(&a) {
        return brulion_qt::number_f_shortest(v);
    }
    // JavaScript's exponent form: "1.5e-7", "1e+21".
    let e = brulion_qt::number_e_shortest(v);
    let Some(at) = e.find('e') else {
        return e;
    };
    let mantissa = &e[..at];
    let mut exponent = &e[at + 1..];
    let mut sign = '+';
    if let Some(rest) = exponent.strip_prefix('-') {
        sign = '-';
        exponent = rest;
    } else if let Some(rest) = exponent.strip_prefix('+') {
        exponent = rest;
    }
    while exponent.len() > 1 && exponent.starts_with('0') {
        exponent = &exponent[1..];
    }
    format!("{mantissa}e{sign}{exponent}")
}
