//! The objects of a PDF file (ISO 32000-1 §7.2–7.5) for the text reader: the lexer and parser of
//! objects and of a content stream's tokens, the cross-reference tables (with /Prev and /XRefStm)
//! and streams, object streams, and a stream's data through its filters (Flate, LZW, ASCII85,
//! ASCIIHex, RunLength; PNG predictors). A broken or missing table: the file is scanned for
//! "n g obj" (the last one of a number wins, as a viewer's repair does).
//!
//! The same reading as `brulion-pdfoutline`'s (whose reader is private to its outline and
//! annotations); every step is bounded by the [`Limits`] — the file comes from anywhere.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::rc::Rc;

use brulion_qt::{bytes_to_i32, bytes_to_i64, from_hex};

/// Nesting of arrays and dictionaries.
const MAX_NESTING: usize = 64;
/// Filters of one stream.
const MAX_FILTERS: usize = 4;
/// Sections of the cross-reference followed through /Prev.
const MAX_XREF_SECTIONS: usize = 64;
/// Unpacked object streams kept together (past it the kept ones are let go).
const MAX_KEPT_OBJECT_STREAM_BYTES: usize = 64 << 20;

/// The bounds of reading one file.
#[derive(Debug, Clone)]
pub(super) struct Limits {
    /// Objects of one file looked at.
    pub max_objects: usize,
    /// One decoded stream.
    pub max_stream_bytes: usize,
    /// All the streams decoded for one file together.
    pub max_total_bytes: usize,
}

/// An indirect reference "num generation R".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Ref {
    pub num: i32,
}

pub(super) type Dict = BTreeMap<Vec<u8>, Object>;

/// A PDF object: cheap to clone (strings, arrays and dictionaries are shared); a stream is its
/// dictionary (its data is read by the document).
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum Object {
    #[default]
    Null,
    Bool(bool),
    Number(f64),
    Str(Rc<[u8]>),
    Name(Rc<[u8]>),
    Array(Rc<Vec<Object>>),
    Dict(Rc<Dict>),
    Ref(Ref),
}

impl Object {
    pub fn dict(&self) -> Option<&Dict> {
        match self {
            Object::Dict(d) => Some(d),
            _ => None,
        }
    }

    pub fn array(&self) -> Option<&[Object]> {
        match self {
            Object::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn reference(&self) -> Option<Ref> {
        match self {
            Object::Ref(r) => Some(*r),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            Object::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn name(&self) -> Option<&[u8]> {
        match self {
            Object::Name(n) => Some(n),
            _ => None,
        }
    }

    pub fn string(&self) -> Option<&[u8]> {
        match self {
            Object::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Object::Null)
    }

    pub fn is_name(&self, name: &str) -> bool {
        self.name() == Some(name.as_bytes())
    }
}

/// `d[key]`, null when there is none (or no dictionary).
pub(super) fn get(d: Option<&Dict>, key: &str) -> Object {
    d.and_then(|d| d.get(key.as_bytes()))
        .cloned()
        .unwrap_or_default()
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t' | 0x0c | 0)
}

fn is_delimiter(c: u8) -> bool {
    b"()<>[]{}/%".contains(&c)
}

/// A PDF number: an optional sign, digits and at most one point ("4.", ".5", "+17", "-0.25").
fn number_of(word: &[u8]) -> Option<f64> {
    if word.is_empty()
        || word.len() > 40
        || !word.iter().any(u8::is_ascii_digit)
        || !word
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.'))
    {
        return None;
    }
    std::str::from_utf8(word).ok()?.parse::<f64>().ok()
}

/// What a content stream (or a CMap) holds next.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token<'a> {
    Operand(Object),
    Operator(&'a [u8]),
    End,
}

/// Reads objects from `data` at a position.
pub(super) struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
    /// "n g R" is a reference (a file's objects); a content stream has none.
    refs: bool,
}

impl<'a> Parser<'a> {
    /// (`pos` comes from the file — an offset of its tables, an object stream's header —: one
    /// outside the data is its end.)
    pub fn new(data: &'a [u8], pos: i64) -> Self {
        let pos = usize::try_from(pos.max(0)).map_or(data.len(), |p| p.min(data.len()));
        Parser {
            data,
            pos,
            refs: true,
        }
    }

    /// The tokens of a content stream or a CMap: operands and operators, no references.
    pub fn tokens(data: &'a [u8]) -> Self {
        Parser {
            data,
            pos: 0,
            refs: false,
        }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn set_pos(&mut self, pos: usize) {
        self.pos = pos.min(self.data.len());
    }

    pub fn at_end(&mut self) -> bool {
        self.skip_space();
        self.pos >= self.data.len()
    }

    /// The next operand or operator; a stray delimiter is passed over.
    pub fn token(&mut self) -> Token<'a> {
        loop {
            if self.at_end() {
                return Token::End;
            }
            let c = self.data[self.pos];
            let starts_object =
                matches!(c, b'/' | b'(' | b'<' | b'[' | b'+' | b'-' | b'.') || c.is_ascii_digit();
            if starts_object {
                let at = self.pos;
                match self.object(0) {
                    Some(o) => return Token::Operand(o),
                    None => {
                        // Malformed: on from where its reading stopped (never back, so a
                        // stream of unclosed strings is still read once), at least a byte.
                        self.pos = self.pos.max(at + 1);
                        continue;
                    }
                }
            }
            if is_delimiter(c) {
                self.pos += 1;
                continue;
            }
            return match self.word(false) {
                b"true" => Token::Operand(Object::Bool(true)),
                b"false" => Token::Operand(Object::Bool(false)),
                b"null" => Token::Operand(Object::Null),
                word => Token::Operator(word),
            };
        }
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
            b'<' => {
                if self.data.get(self.pos + 1) == Some(&b'<') {
                    self.dictionary(depth)
                } else {
                    self.hex_string()
                }
            }
            b'[' => self.array(depth),
            b'+' | b'-' | b'.' => self.number_or_ref(),
            c if c.is_ascii_digit() => self.number_or_ref(),
            _ => match self.word(false) {
                b"null" => Some(Object::Null),
                b"true" => Some(Object::Bool(true)),
                b"false" => Some(Object::Bool(false)),
                _ => None,
            },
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
                && let Some(byte) = hex_pair(self.data[self.pos + 1], self.data[self.pos + 2])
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
            b'0'..=b'7' => {
                let mut v = u32::from(c - b'0');
                for _ in 0..2 {
                    match self.data.get(self.pos) {
                        Some(&d @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(d - b'0');
                            self.pos += 1;
                        }
                        _ => break,
                    }
                }
                out.push((v & 0xff) as u8);
            }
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
                return Some(Object::Array(Rc::new(out)));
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
                    return Some(Object::Dict(Rc::new(out)));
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
        let n = number_of(self.word(false))?;
        if !self.refs {
            return Some(Object::Number(n));
        }
        // "n g R": a reference.
        let back = self.pos;
        let generation = bytes_to_i32(self.word(false));
        if generation.is_some()
            && n == n.floor()
            && (0.0..=f64::from(i32::MAX)).contains(&n)
            && self.word(false) == b"R"
        {
            return Some(Object::Ref(Ref { num: n as i32 }));
        }
        self.pos = back;
        Some(Object::Number(n))
    }
}

fn hex_digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

fn hex_pair(high: u8, low: u8) -> Option<u8> {
    Some(hex_digit(high)? << 4 | hex_digit(low)?)
}

/// `data.indexOf(needle, from)`.
pub(super) fn find(data: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > data.len() || needle.is_empty() {
        return None;
    }
    data[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

fn rfind(data: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    data.windows(needle.len()).rposition(|w| w == needle)
}

/// Where an object is: at an offset of the file, or in an object stream (found by its number in
/// the stream's header).
#[derive(Debug, Clone, Copy)]
struct Location {
    offset: i64,
    stream: i32,
}

const NOWHERE: Location = Location {
    offset: -1,
    stream: 0,
};

/// An object stream unpacked once: its data and where each of its objects starts in it (a file
/// of thousands of objects keeps them a few hundred to a stream, and every one is asked for).
struct ObjectStream {
    data: Vec<u8>,
    at: HashMap<i32, usize>,
}

/// /W of a cross-reference stream: the width of each field and of a row.
struct XrefWidths {
    w: [usize; 3],
    row: usize,
}

pub(super) struct Document<'a> {
    data: &'a [u8],
    limits: Limits,
    xref: HashMap<i32, Location>,
    scanned: HashMap<i32, usize>,
    scanned_done: bool,
    cache: HashMap<i32, Object>,
    /// Stream object → its data's offset.
    streams: HashMap<i32, usize>,
    loading: HashSet<i32>,
    trailer: Object,
    /// Bytes of streams decoded so far (`Limits::max_total_bytes`).
    decoded: usize,
    object_streams: HashMap<i32, Rc<ObjectStream>>,
    object_stream_bytes: usize,
    /// Bytes that may still be looked through for the "endstream" of streams whose /Length is
    /// wrong (a file of streams that never end must not be searched to its end for each).
    search_left: usize,
}

impl<'a> Document<'a> {
    pub fn new(data: &'a [u8], limits: &Limits) -> Self {
        let mut doc = Document {
            data,
            limits: limits.clone(),
            xref: HashMap::new(),
            scanned: HashMap::new(),
            scanned_done: false,
            cache: HashMap::new(),
            streams: HashMap::new(),
            loading: HashSet::new(),
            trailer: Object::Null,
            decoded: 0,
            object_streams: HashMap::new(),
            object_stream_bytes: 0,
            search_left: data.len().saturating_mul(8).saturating_add(1 << 20),
        };
        doc.read_xref();
        doc
    }

    /// The trailer's dictionary (null when there is none).
    pub fn trailer(&self) -> Object {
        self.trailer.clone()
    }

    /// `o` with its references followed (a chain of them at most a few long); null when none.
    pub fn resolve(&mut self, o: &Object) -> Object {
        let mut current = o.clone();
        let mut depth = 0;
        loop {
            let Some(r) = current.reference() else {
                return current;
            };
            if depth > 8 {
                return Object::Null;
            }
            current = self.object_number(r.num);
            depth += 1;
        }
    }

    /// `d[key]` with its references followed.
    pub fn value(&mut self, d: Option<&Dict>, key: &str) -> Object {
        let o = get(d, key);
        self.resolve(&o)
    }

    pub fn object_number(&mut self, num: i32) -> Object {
        if let Some(o) = self.cache.get(&num) {
            return o.clone();
        }
        if self.cache.len() >= self.limits.max_objects || self.loading.contains(&num) {
            return Object::Null;
        }
        self.loading.insert(num);
        let o = self.load(num);
        self.loading.remove(&num);
        self.cache.insert(num, o.clone());
        o
    }

    fn load(&mut self, num: i32) -> Object {
        let at = self.xref.get(&num).copied().unwrap_or(NOWHERE);
        if at.stream > 0 {
            return self.object_from_stream(at.stream, num);
        }
        if at.offset >= 0
            && let Some(o) = self.object_at(at.offset, num)
        {
            return o;
        }
        // The table is wrong (or there is none): the file's own "n g obj".
        self.scan_once();
        if let Some(&offset) = self.scanned.get(&num)
            && i64::try_from(offset).ok() != Some(at.offset)
            && let Some(o) = self.object_at(offset as i64, num)
        {
            return o;
        }
        Object::Null
    }

    /// The object "num g obj …" at `offset` (`None` when that is not there); a stream's data
    /// offset remembered for [`Self::stream_data`].
    fn object_at(&mut self, offset: i64, num: i32) -> Option<Object> {
        let mut p = Parser::new(self.data, offset);
        if bytes_to_i32(p.word(false)) != Some(num) {
            return None;
        }
        p.word(false); // the generation
        if p.word(false) != b"obj" {
            return None;
        }
        let o = p.object(0);
        if let Some(object) = &o
            && object.dict().is_some()
            && p.word(true) == b"stream"
        {
            p.word(false);
            let mut start = p.pos();
            if self.data.get(start) == Some(&b'\r') {
                start += 1;
            }
            if self.data.get(start) == Some(&b'\n') {
                start += 1;
            }
            self.streams.insert(num, start);
        }
        o
    }

    fn scan_once(&mut self) {
        if self.scanned_done {
            return;
        }
        self.scanned_done = true;
        // "n g obj" at the start of a line (or the file): the last one of a number wins.
        let mut from = find(self.data, b"obj", 0);
        while let Some(at) = from {
            if self.scanned.len() > self.limits.max_objects {
                break;
            }
            if let Some((num, start)) = self.object_header_before(at) {
                self.scanned.insert(num, start);
            }
            from = find(self.data, b"obj", at + 3);
        }
        if self.trailer.dict().is_none()
            && let Some(at) = rfind(self.data, b"trailer")
        {
            let mut p = Parser::new(self.data, at as i64 + 7);
            if let Some(o) = p.object(0)
                && o.dict().is_some()
            {
                self.trailer = o;
            }
        }
        if self.trailer.dict().is_none() {
            self.scan_for_catalog();
        }
    }

    /// No trailer anywhere (a file cut short whose cross-reference was a stream): the last
    /// object that is a /Catalog stands for its /Root.
    fn scan_for_catalog(&mut self) {
        let mut numbers: Vec<i32> = self.scanned.keys().copied().collect();
        numbers.sort_unstable();
        for num in numbers.into_iter().rev().take(self.limits.max_objects) {
            let o = self.object_number(num);
            if get(o.dict(), "Type").is_name("Catalog") {
                let mut trailer = Dict::new();
                trailer.insert(b"Root".to_vec(), Object::Ref(Ref { num }));
                self.trailer = Object::Dict(Rc::new(trailer));
                return;
            }
        }
    }

    /// Back from the "obj" at `at` over "num gen ": the number and where it starts.
    fn object_header_before(&self, at: usize) -> Option<(i32, usize)> {
        let back = |mut s: isize, what: fn(u8) -> bool| {
            while s >= 0 && what(self.data[s as usize]) {
                s -= 1;
            }
            s
        };
        let digit = |c: u8| c.is_ascii_digit();
        // spaces, the generation, spaces
        let mut s = back(at as isize - 1, is_space);
        s = back(s, digit);
        s = back(s, is_space);
        let num_end = s + 1;
        s = back(s, digit);
        let num = bytes_to_i32(&self.data[(s + 1) as usize..num_end as usize])?;
        (s < 0 || is_space(self.data[s as usize])).then_some((num, (s + 1) as usize))
    }

    /// The decoded data of stream object `num`; `None` when it is no stream, uses a filter this
    /// reader has not, or the file's budget of decoded bytes is spent.
    pub fn stream_data(&mut self, num: i32) -> Option<Vec<u8>> {
        let o = self.object_number(num);
        let d = o.dict()?;
        let start = *self.streams.get(&num)?;
        let length = self.stream_length(d, start)?;
        let filters = self.names_of(d, "Filter");
        let parms = self.value(Some(d), "DecodeParms");
        if filters.len() > MAX_FILTERS {
            return None;
        }
        let budget = self
            .limits
            .max_stream_bytes
            .min(self.limits.max_total_bytes.saturating_sub(self.decoded));
        if budget == 0 {
            return None;
        }
        let mut data = self.data[start..start + length].to_vec();
        for (i, filter) in filters.iter().enumerate() {
            let parms_of = match parms.array() {
                Some(list) => self.resolve(list.get(i).unwrap_or(&Object::Null)),
                None if i == 0 => parms.clone(),
                None => Object::Null,
            };
            data = decode_filter(&data, filter, budget)?;
            data = unpredicted(data, parms_of.dict());
        }
        data.truncate(budget);
        self.decoded = self.decoded.saturating_add(data.len());
        Some(data)
    }

    /// The names of `d[key]`: one name or an array of them.
    fn names_of(&mut self, d: &Dict, key: &str) -> Vec<Vec<u8>> {
        let value = self.value(Some(d), key);
        if let Some(name) = value.name() {
            return vec![name.to_vec()];
        }
        let Some(items) = value.array() else {
            return Vec::new();
        };
        let items: Vec<Object> = items.iter().take(MAX_FILTERS + 1).cloned().collect();
        items
            .iter()
            .filter_map(|item| self.resolve(item).name().map(<[u8]>::to_vec))
            .collect()
    }

    /// A stream's length: its /Length, else up to "endstream" (`None`: neither fits the file).
    fn stream_length(&mut self, d: &Dict, start: usize) -> Option<usize> {
        let length = self
            .value(Some(d), "Length")
            .number()
            .map_or(-1, |n| n as i64);
        if let Ok(length) = usize::try_from(length)
            && let Some(end) = start.checked_add(length)
            && end <= self.data.len()
            // (A wrong /Length is common in files written by hand: the keyword decides.)
            && Parser::new(self.data, end as i64).word(true) == b"endstream"
        {
            return Some(length);
        }
        if start > self.data.len() {
            return None;
        }
        let window = &self.data[start..start.saturating_add(self.search_left).min(self.data.len())];
        let found = find(window, b"endstream", 0);
        self.search_left = self
            .search_left
            .saturating_sub(found.unwrap_or(window.len()));
        found
    }

    fn object_from_stream(&mut self, stream: i32, num: i32) -> Object {
        let Some(unpacked) = self.object_stream(stream) else {
            return Object::Null;
        };
        match unpacked.at.get(&num) {
            Some(&at) => Parser::new(&unpacked.data, at as i64)
                .object(0)
                .unwrap_or_default(),
            None => Object::Null,
        }
    }

    /// The object stream `stream` unpacked, its header ("number offset" pairs) read: once for
    /// all the objects in it.
    fn object_stream(&mut self, stream: i32) -> Option<Rc<ObjectStream>> {
        if let Some(known) = self.object_streams.get(&stream) {
            return Some(Rc::clone(known));
        }
        let data = self.stream_data(stream)?;
        let o = self.object_number(stream);
        let d = o.dict()?;
        let count = get(Some(d), "N").number().unwrap_or(0.0) as i64;
        let first = get(Some(d), "First").number().unwrap_or(0.0) as i64;
        let mut at = HashMap::new();
        let mut header = Parser::new(&data, 0);
        for _ in 0..count.clamp(0, self.limits.max_objects as i64) {
            let n = bytes_to_i32(header.word(false));
            let offset = bytes_to_i64(header.word(false));
            let (Some(n), Some(offset)) = (n, offset) else {
                break;
            };
            // (Named twice, the first one is the object.)
            if let Ok(place) = usize::try_from(first.saturating_add(offset)) {
                at.entry(n).or_insert(place);
            }
        }
        let unpacked = Rc::new(ObjectStream { data, at });
        if self.object_stream_bytes.saturating_add(unpacked.data.len())
            > MAX_KEPT_OBJECT_STREAM_BYTES
        {
            self.object_streams.clear();
            self.object_stream_bytes = 0;
        }
        self.object_stream_bytes += unpacked.data.len();
        self.object_streams.insert(stream, Rc::clone(&unpacked));
        Some(unpacked)
    }

    fn read_xref(&mut self) {
        let tail = self.data.len().saturating_sub(1024);
        let mut seen: HashSet<i64> = HashSet::new();
        if let Some(at) = rfind(&self.data[tail..], b"startxref") {
            let mut p = Parser::new(self.data, (tail + at) as i64 + 9);
            let mut offset = bytes_to_i64(p.word(false));
            while let Some(off) = offset
                && off >= 0
                && (off as u64) < self.data.len() as u64
                && !seen.contains(&off)
                && seen.len() < MAX_XREF_SECTIONS
            {
                seen.insert(off);
                offset = self.read_section(off);
            }
        }
        if self.trailer.dict().is_none() {
            self.scan_once();
        }
    }

    /// The table or stream at `offset` into the cross-reference (entries already known stay:
    /// newer first); its /Prev (`None`: none or unreadable).
    fn read_section(&mut self, offset: i64) -> Option<i64> {
        let mut p = Parser::new(self.data, offset);
        let read = if p.word(true) == b"xref" {
            self.table_section(&mut p)
        } else {
            self.read_stream_at(offset)
        }?;
        if self.trailer.dict().is_none() {
            self.trailer = read.clone();
        }
        get(read.dict(), "Prev").number().map(|prev| prev as i64)
    }

    /// A classic table and its trailer (whose /XRefStm, a hybrid file's stream, is read too).
    fn table_section(&mut self, p: &mut Parser<'_>) -> Option<Object> {
        p.word(false);
        // Subsections "first count" and their rows, up to the word "trailer".
        while let Some(start) = bytes_to_i32(p.word(true)) {
            p.word(false);
            let count = bytes_to_i32(p.word(false))?;
            if count < 0 || count as usize > self.limits.max_objects {
                return None;
            }
            for i in 0..count {
                let offset = bytes_to_i64(p.word(false))?;
                p.word(false); // generation
                let kind = p.word(false);
                let num = start.wrapping_add(i);
                if kind == b"n" {
                    self.xref
                        .entry(num)
                        .or_insert(Location { offset, stream: 0 });
                }
            }
        }
        if p.word(false) != b"trailer" {
            return None;
        }
        let t = p.object(0)?;
        t.dict()?;
        if let Some(stm) = get(t.dict(), "XRefStm").number() {
            self.read_stream_at(stm as i64);
        }
        Some(t)
    }

    /// The cross-reference stream at `offset`: its entries into the cross-reference, its
    /// dictionary.
    fn read_stream_at(&mut self, offset: i64) -> Option<Object> {
        let num = bytes_to_i32(Parser::new(self.data, offset).word(true))?;
        let o = self.object_at(offset, num)?;
        if !get(o.dict(), "Type").is_name("XRef") {
            return None;
        }
        self.cache.insert(num, o.clone());
        let data = self.stream_data(num)?;
        let widths = xref_widths(o.dict())?;
        let index = xref_index(o.dict());
        let mut at = 0;
        for &[first, count] in index.as_chunks::<2>().0 {
            let mut i = 0;
            while i < count && at + widths.row <= data.len() {
                self.add_xref_row(first.wrapping_add(i), &data, at, &widths);
                i += 1;
                at += widths.row;
            }
        }
        Some(o)
    }

    /// The row of object `n` at `at` into the cross-reference (an entry already known stays:
    /// newer first).
    fn add_xref_row(&mut self, n: i32, data: &[u8], at: usize, w: &XrefWidths) {
        let kind = xref_field(data, at, w, 0, 1);
        if self.xref.contains_key(&n) || self.xref.len() >= self.limits.max_objects {
            return;
        }
        let field = xref_field(data, at, w, 1, 0);
        match kind {
            1 => {
                self.xref.insert(
                    n,
                    Location {
                        offset: field,
                        stream: 0,
                    },
                );
            }
            2 => {
                self.xref.insert(
                    n,
                    Location {
                        offset: -1,
                        stream: i32::try_from(field).unwrap_or(0),
                    },
                );
            }
            _ => {}
        }
    }
}

/// /W of a cross-reference stream (each field 0…8 bytes); `None` when it is none.
fn xref_widths(d: Option<&Dict>) -> Option<XrefWidths> {
    let w = get(d, "W");
    let w = w.array().filter(|w| w.len() == 3)?;
    let mut out = XrefWidths { w: [0; 3], row: 0 };
    for (i, item) in w.iter().enumerate() {
        out.w[i] = (item.number().unwrap_or(0.0) as i32).clamp(0, 8) as usize;
        out.row += out.w[i];
    }
    (out.row > 0).then_some(out)
}

/// /Index of a cross-reference stream: pairs of first number and count (default: 0 and /Size).
fn xref_index(d: Option<&Dict>) -> Vec<i32> {
    let index = get(d, "Index");
    match index.array() {
        None => vec![0, get(d, "Size").number().unwrap_or(0.0) as i32],
        Some(items) => items
            .iter()
            .map(|v| v.number().unwrap_or(0.0) as i32)
            .collect(),
    }
}

/// Field `which` of the row at `at` (big-endian; a field of no bytes: `fallback`).
fn xref_field(data: &[u8], at: usize, w: &XrefWidths, which: usize, fallback: i64) -> i64 {
    if w.w[which] == 0 {
        return fallback;
    }
    let from = at + w.w[..which].iter().sum::<usize>();
    data[from..from + w.w[which]]
        .iter()
        .fold(0i64, |v, &b| (v.wrapping_shl(8)) | i64::from(b))
}

/// `data` through one filter, at most `max` bytes of it; `None` for a filter this reader has
/// not (an image's, a crypt filter).
fn decode_filter(data: &[u8], filter: &[u8], max: usize) -> Option<Vec<u8>> {
    match filter {
        b"FlateDecode" | b"Fl" => Some(inflate(data, max)),
        b"LZWDecode" | b"LZW" => Some(lzw(data, max)),
        b"ASCIIHexDecode" | b"AHx" => Some(ascii_hex(data, max)),
        b"ASCII85Decode" | b"A85" => Some(ascii85(data, max)),
        b"RunLengthDecode" | b"RL" => Some(run_length(data, max)),
        _ => None,
    }
}

/// A zlib stream's data: what it gives up to `max` bytes or to where it is damaged (a file cut
/// short still gives the text before the cut).
fn inflate(data: &[u8], max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut decoder = flate2::read::ZlibDecoder::new(data).take(max as u64);
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match decoder.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&chunk[..n]),
        }
    }
    out
}

/// LZW as PDF writes it (TIFF's: codes 9 to 12 bits, most significant bit first, 256 clears the
/// table, 257 ends the data, the code grows one entry early).
fn lzw(data: &[u8], max: usize) -> Vec<u8> {
    const CLEAR: usize = 256;
    const END: usize = 257;
    let mut out = Vec::new();
    // Each entry: the entry before it and its last byte; an entry's bytes are read backwards.
    let mut prefix: Vec<u16> = Vec::with_capacity(4096);
    let mut last: Vec<u8> = Vec::with_capacity(4096);
    let reset = |prefix: &mut Vec<u16>, last: &mut Vec<u8>| {
        prefix.clear();
        last.clear();
        for b in 0..=255u8 {
            prefix.push(u16::MAX);
            last.push(b);
        }
        // 256 and 257 take a place each.
        prefix.extend([u16::MAX, u16::MAX]);
        last.extend([0, 0]);
    };
    reset(&mut prefix, &mut last);
    let mut width = 9;
    let mut previous: Option<usize> = None;
    let (mut bits, mut have) = (0u32, 0u32);
    let mut entry = Vec::new();
    for &byte in data {
        bits = (bits << 8) | u32::from(byte);
        have += 8;
        while have >= width {
            let code = ((bits >> (have - width)) & ((1 << width) - 1)) as usize;
            have -= width;
            if code == END || out.len() >= max {
                return out;
            }
            if code == CLEAR {
                reset(&mut prefix, &mut last);
                width = 9;
                previous = None;
                continue;
            }
            entry.clear();
            let known = code < prefix.len();
            let mut at = if known {
                code
            } else if let Some(p) = previous {
                p
            } else {
                return out; // damaged
            };
            if !known && code != prefix.len() {
                return out; // damaged
            }
            loop {
                entry.push(last[at]);
                if prefix[at] == u16::MAX {
                    break;
                }
                at = usize::from(prefix[at]);
            }
            entry.reverse();
            if !known {
                // The entry being defined: the one before and its own first byte.
                entry.push(entry[0]);
            }
            out.extend_from_slice(&entry);
            if let Some(p) = previous
                && prefix.len() < 4096
            {
                prefix.push(p as u16);
                last.push(entry[0]);
            }
            previous = Some(code);
            width = match prefix.len() {
                n if n >= 2047 => 12,
                n if n >= 1023 => 11,
                n if n >= 511 => 10,
                _ => 9,
            };
        }
    }
    out
}

fn ascii_hex(data: &[u8], max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut high: Option<u8> = None;
    for &c in data {
        if c == b'>' || out.len() >= max {
            break;
        }
        let Some(digit) = hex_digit(c) else {
            continue;
        };
        match high.take() {
            Some(h) => out.push(h << 4 | digit),
            None => high = Some(digit),
        }
    }
    if let Some(h) = high {
        out.push(h << 4);
    }
    out
}

fn ascii85(data: &[u8], max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut group = [0u8; 5];
    let mut n = 0;
    for &c in data {
        if out.len() >= max {
            break;
        }
        match c {
            b'~' => break,
            b'z' if n == 0 => out.extend_from_slice(&[0; 4]),
            b'!'..=b'u' => {
                group[n] = c - b'!';
                n += 1;
                if n == 5 {
                    let v = group
                        .iter()
                        .fold(0u32, |v, &d| v.wrapping_mul(85).wrapping_add(u32::from(d)));
                    out.extend_from_slice(&v.to_be_bytes());
                    n = 0;
                }
            }
            _ => {}
        }
    }
    if n > 1 {
        // A last group of n characters gives n − 1 bytes (padded with "u").
        for slot in group.iter_mut().skip(n) {
            *slot = 84;
        }
        let v = group
            .iter()
            .fold(0u32, |v, &d| v.wrapping_mul(85).wrapping_add(u32::from(d)));
        out.extend_from_slice(&v.to_be_bytes()[..n - 1]);
    }
    out
}

fn run_length(data: &[u8], max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() && out.len() < max {
        let length = data[at];
        at += 1;
        match length {
            128 => break,
            0..=127 => {
                let end = (at + usize::from(length) + 1).min(data.len());
                out.extend_from_slice(&data[at..end]);
                at = end;
            }
            _ => {
                let Some(&byte) = data.get(at) else {
                    break;
                };
                out.extend(std::iter::repeat_n(byte, 257 - usize::from(length)));
                at += 1;
            }
        }
    }
    out
}

/// `data` without its PNG predictor (/Predictor 10…15, /Columns).
fn unpredicted(data: Vec<u8>, parms: Option<&Dict>) -> Vec<u8> {
    let predictor = get(parms, "Predictor").number().unwrap_or(1.0) as i32;
    if predictor < 10 {
        return data;
    }
    let columns = (get(parms, "Columns").number().unwrap_or(1.0) as i32).clamp(1, 1 << 16) as usize;
    let mut out = Vec::with_capacity(data.len());
    let mut above = vec![0u8; columns];
    let mut row = vec![0u8; columns];
    let mut at = 0;
    while at < data.len() {
        row.fill(0);
        if let Some(rest) = data.get(at + 1..) {
            let n = rest.len().min(columns);
            row[..n].copy_from_slice(&rest[..n]);
        }
        unpredict_row(&mut row, &above, data[at]);
        out.extend_from_slice(&row);
        std::mem::swap(&mut above, &mut row);
        at += columns + 1;
    }
    out
}

/// One row of PNG filter `kind` (0 None, 1 Sub, 2 Up, 3 Average, 4 Paeth) back to its bytes.
#[allow(clippy::needless_range_loop)] // (the row, the one above it and the left neighbour)
fn unpredict_row(row: &mut [u8], above: &[u8], kind: u8) {
    for i in 0..row.len() {
        let left = if i > 0 { i32::from(row[i - 1]) } else { 0 };
        let up_left = if i > 0 { i32::from(above[i - 1]) } else { 0 };
        let predicted = match kind {
            1 => left,
            2 => i32::from(above[i]),
            3 => (left + i32::from(above[i])) / 2,
            4 => {
                let up = i32::from(above[i]);
                let p = left + up - up_left;
                let (pa, pb, pc) = ((p - left).abs(), (p - up).abs(), (p - up_left).abs());
                if pa <= pb && pa <= pc {
                    left
                } else if pb <= pc {
                    up
                } else {
                    up_left
                }
            }
            _ => 0,
        };
        row[i] = row[i].wrapping_add(predicted as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_pdf_writes_them() {
        assert_eq!(number_of(b"4."), Some(4.0));
        assert_eq!(number_of(b".5"), Some(0.5));
        assert_eq!(number_of(b"-0.25"), Some(-0.25));
        assert_eq!(number_of(b"+17"), Some(17.0));
        assert_eq!(number_of(b"-"), None);
        assert_eq!(number_of(b"1e5"), None);
        assert_eq!(number_of(b"--5"), None);
    }

    #[test]
    fn tokens_of_a_content_stream() {
        let mut p =
            Parser::tokens(b"BT /F1 12 Tf (Za\\277\\363\\263\\346) Tj [(a) -250 <62>] TJ T* ) ET");
        let mut seen = Vec::new();
        loop {
            match p.token() {
                Token::End => break,
                Token::Operator(op) => seen.push(String::from_utf8_lossy(op).into_owned()),
                Token::Operand(Object::Name(n)) => {
                    seen.push(format!("/{}", String::from_utf8_lossy(&n)));
                }
                Token::Operand(Object::Number(n)) => seen.push(n.to_string()),
                Token::Operand(Object::Str(s)) => seen.push(format!("({})", s.len())),
                Token::Operand(Object::Array(a)) => seen.push(format!("[{}]", a.len())),
                Token::Operand(other) => seen.push(format!("{other:?}")),
            }
        }
        assert_eq!(
            seen,
            [
                "BT", "/F1", "12", "Tf", "(6)", "Tj", "[3]", "TJ", "T*", "ET"
            ]
        );
    }

    #[test]
    fn filters_decode_and_stop_at_their_limit() {
        assert_eq!(ascii_hex(b"48 65 6C6c 6F>junk", 100), b"Hello");
        assert_eq!(ascii_hex(b"7", 100), b"p");
        // "Man " and "sure." in ASCII85 (the format's own example).
        assert_eq!(ascii85(b"9jqo^~>", 100), b"Man ");
        assert_eq!(ascii85(b"F*2M7/c~>", 100), b"sure.");
        assert_eq!(ascii85(b"z~>", 100), [0, 0, 0, 0]);
        assert_eq!(
            run_length(&[2, b'a', b'b', b'c', 254, b'x', 128, 9], 100),
            b"abcxxx"
        );
        // The LZW example of ISO 32000-1 §7.4.4.2.
        let packed = [0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01];
        assert_eq!(lzw(&packed, 100), [45, 45, 45, 45, 45, 65, 45, 45, 45, 66]);
        assert!(lzw(&[0xFF; 64], 16).len() <= 16 + 4096);
        assert!(run_length(&[255, b'x', 255, b'x', 255, b'x'], 4).len() <= 4 + 2);
    }

    #[test]
    fn a_damaged_zlib_stream_gives_what_came_before_the_damage() {
        use std::io::Write;
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::none());
        packed.write_all(&[b'a'; 4000]).unwrap();
        let mut bytes = packed.finish().unwrap();
        bytes.truncate(bytes.len() - 600);
        let read = inflate(&bytes, 1 << 20);
        assert!(!read.is_empty() && read.len() < 4000, "{}", read.len());
        assert!(read.iter().all(|&b| b == b'a'));
        assert_eq!(inflate(&bytes, 10).len(), 10);
    }
}
