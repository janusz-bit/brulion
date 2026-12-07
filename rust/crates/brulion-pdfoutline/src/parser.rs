//! The lexer and parser of PDF objects (ISO 32000-1 §7.2–7.3): every step bounded — nesting of
//! arrays and dictionaries, a position outside the data is its end.

use brulion_qt::{bytes_to_i32, from_hex, from_latin1, to_double};

use crate::object::{Dict, Object, Ref};

/// Nesting of arrays and dictionaries.
pub(crate) const MAX_NESTING: usize = 64;

pub(crate) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t' | 0x0c | 0)
}

pub(crate) fn is_delimiter(c: u8) -> bool {
    b"()<>[]{}/%".contains(&c)
}

pub(crate) fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

/// The byte a name's "#xx" stands for: `QByteArray::toInt(&ok, 16)` of the two bytes (a sign, white
/// space and the "0x" prefix are read as Qt reads them).
fn hex_escape(two: &[u8]) -> Option<u8> {
    if let [b'-', digit] = two {
        let d = char::from(*digit).to_digit(16)?;
        return Some((-(d as i32)) as u8);
    }
    brulion_qt::bytes_to_u32(two, 16).map(|v| v as u8)
}

/// Reads objects from `data` at a position.
pub(crate) struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    /// (`pos` comes from the file — an offset of its tables, an object stream's header —: one
    /// outside the data is its end.)
    pub fn new(data: &'a [u8], pos: i64) -> Self {
        let pos = usize::try_from(pos.max(0)).map_or(data.len(), |p| p.min(data.len()));
        Parser { data, pos }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn at_end(&mut self) -> bool {
        self.skip_space();
        self.pos >= self.data.len()
    }

    /// The next object; `None` at the end, on a malformed or too deeply nested one.
    pub fn object(&mut self, depth: usize) -> Option<Object> {
        if depth > MAX_NESTING || self.at_end() {
            return None;
        }
        let c = self.data[self.pos];
        match c {
            b'/' => Some(Object::Name(self.name().into())),
            b'(' => self.literal(),
            b'<' => self.angle(depth),
            b'[' => self.array(depth),
            b'+' | b'-' | b'.' => self.number_or_ref(),
            c if is_digit(c) => self.number_or_ref(),
            _ => self.keyword(),
        }
    }

    /// "<<": a dictionary, "<": a hexadecimal string.
    fn angle(&mut self, depth: usize) -> Option<Object> {
        if self.data.get(self.pos + 1) == Some(&b'<') {
            self.dictionary(depth)
        } else {
            self.hex_string()
        }
    }

    /// true, false or null; `None` for any other word.
    fn keyword(&mut self) -> Option<Object> {
        match self.word(false) {
            b"null" => Some(Object::Null),
            b"true" => Some(Object::Bool(true)),
            b"false" => Some(Object::Bool(false)),
            _ => None,
        }
    }

    /// The next word (keyword, number) without moving past it when `peek`.
    pub fn word(&mut self, peek: bool) -> &'a [u8] {
        self.skip_space();
        let mut end = self.pos;
        while end < self.data.len() && !is_space(self.data[end]) && !is_delimiter(self.data[end]) {
            end += 1;
        }
        let w = &self.data[self.pos..end];
        if !peek {
            self.pos = end;
        }
        w
    }

    pub fn skip_space(&mut self) {
        while self.pos < self.data.len() {
            let c = self.data[self.pos];
            if is_space(c) {
                self.pos += 1;
            } else if c == b'%' {
                while self.pos < self.data.len()
                    && self.data[self.pos] != b'\n'
                    && self.data[self.pos] != b'\r'
                {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn name(&mut self) -> Vec<u8> {
        self.pos += 1;
        let mut out = Vec::new();
        while self.pos < self.data.len()
            && !is_space(self.data[self.pos])
            && !is_delimiter(self.data[self.pos])
        {
            if self.data[self.pos] == b'#'
                && self.pos + 2 < self.data.len()
                && let Some(byte) = hex_escape(&self.data[self.pos + 1..self.pos + 3])
            {
                out.push(byte);
                self.pos += 3;
                continue;
            }
            out.push(self.data[self.pos]);
            self.pos += 1;
        }
        out
    }

    fn literal(&mut self) -> Option<Object> {
        self.pos += 1;
        let mut out = Vec::new();
        let mut open = 1;
        while self.pos < self.data.len() {
            let c = self.data[self.pos];
            self.pos += 1;
            match c {
                b'\\' => self.escape(&mut out),
                b'(' => {
                    open += 1;
                    out.push(c);
                }
                b')' => {
                    open -= 1;
                    if open == 0 {
                        return Some(Object::Str(out.into()));
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        None // unterminated
    }

    /// After a backslash of a literal string: its escape into `out`.
    fn escape(&mut self, out: &mut Vec<u8>) {
        let Some(&c) = self.data.get(self.pos) else {
            return;
        };
        self.pos += 1;
        match c {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'b' => out.push(0x08),
            b'f' => out.push(0x0c),
            b'(' | b')' | b'\\' => out.push(c),
            b'0'..=b'7' => out.push(self.octal(i32::from(c - b'0'))),
            b'\r' => {
                // a continued line
                if self.data.get(self.pos) == Some(&b'\n') {
                    self.pos += 1;
                }
            }
            b'\n' => {}
            _ => out.push(c), // an unknown escape: the character itself
        }
    }

    /// An octal escape's character, its first digit `v` read (up to two more follow).
    fn octal(&mut self, mut v: i32) -> u8 {
        for _ in 0..2 {
            match self.data.get(self.pos) {
                Some(&d @ b'0'..=b'7') => {
                    v = v * 8 + i32::from(d - b'0');
                    self.pos += 1;
                }
                _ => break,
            }
        }
        (v & 0xff) as u8
    }

    fn hex_string(&mut self) -> Option<Object> {
        self.pos += 1;
        let mut hex = Vec::new();
        while self.pos < self.data.len() && self.data[self.pos] != b'>' {
            if !is_space(self.data[self.pos]) {
                hex.push(self.data[self.pos]);
            }
            self.pos += 1;
        }
        if self.pos >= self.data.len() {
            return None;
        }
        self.pos += 1;
        if hex.len() % 2 == 1 {
            hex.push(b'0');
        }
        Some(Object::Str(from_hex(&hex).into()))
    }

    fn array(&mut self, depth: usize) -> Option<Object> {
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            if self.at_end() {
                return None;
            }
            if self.data[self.pos] == b']' {
                self.pos += 1;
                return Some(Object::array_of(out));
            }
            out.push(self.object(depth + 1)?);
        }
    }

    fn dictionary(&mut self, depth: usize) -> Option<Object> {
        self.pos += 2;
        let mut out = Dict::new();
        loop {
            if self.at_end() {
                return None;
            }
            match self.data[self.pos] {
                b'>' => {
                    if self.data.get(self.pos + 1) != Some(&b'>') {
                        return None;
                    }
                    self.pos += 2;
                    return Some(Object::dict_of(out));
                }
                b'/' => {
                    let key = self.name();
                    let value = self.object(depth + 1)?;
                    out.insert(key, value);
                }
                _ => return None,
            }
        }
    }

    fn number_or_ref(&mut self) -> Option<Object> {
        let n = to_double(&from_latin1(self.word(false)))?;
        // "n g R": a reference.
        let back = self.pos;
        let generation = bytes_to_i32(self.word(false));
        if let Some(g) = generation
            && n == n.floor()
            && n >= 0.0
            && self.word(false) == b"R"
        {
            return Some(Object::Ref(Ref {
                num: n as i32,
                generation: g,
            }));
        }
        self.pos = back;
        Some(Object::Number(n))
    }
}
