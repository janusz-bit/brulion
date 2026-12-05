//! The text of an RTF file (`rtftext.h`): paragraphs in reading order, bounded (groups nested at
//! most 256 deep, the text at most `max_chars` UTF-16 units), destinations that are no text left
//! out, `\'hh` bytes in the file's code page (`\ansicpg1250`: windows-1250, else windows-1252),
//! `\uN` with its `\ucN` fallback skipped.
//!
//! The text is kept in UTF-16 units while it is read, as the C++ counts it; a `\uN` that makes a
//! lone surrogate is dropped when the paragraphs become `String`s (as Qt's `toUtf8` drops it).

use brulion_text::{TextEncoding, decode_text_as};

const MAX_DEPTH: usize = 256;
const CHECK_EVERY: usize = 65_536;

const SKIPPED: [&[u8]; 30] = [
    b"fonttbl",
    b"colortbl",
    b"stylesheet",
    b"info",
    b"pict",
    b"object",
    b"fldinst",
    b"themedata",
    b"datastore",
    b"listtable",
    b"listoverridetable",
    b"rsidtbl",
    b"generator",
    b"xmlnstbl",
    b"latentstyles",
    b"mmathPr",
    b"filetbl",
    b"revtbl",
    b"bkmkstart",
    b"bkmkend",
    b"header",
    b"footer",
    b"headerl",
    b"headerr",
    b"headerf",
    b"footerl",
    b"footerr",
    b"footerf",
    b"nonshppict",
    b"shppict",
];

const WORD_TEXTS: [(&[u8], &str); 13] = [
    (b"line", "\n"),
    (b"tab", "\t"),
    (b"cell", "\t"),
    (b"emdash", "—"),
    (b"endash", "–"),
    (b"bullet", "•"),
    (b"lquote", "‘"),
    (b"rquote", "’"),
    (b"ldblquote", "“"),
    (b"rdblquote", "”"),
    (b"emspace", "\u{2003}"),
    (b"enspace", "\u{2002}"),
    (b"qmspace", "\u{2005}"),
];

const PARAGRAPH_ENDS: [&[u8]; 4] = [b"par", b"sect", b"page", b"row"];

pub(crate) fn unit_space(u: u16) -> bool {
    char::from_u32(u32::from(u)).is_some_and(brulion_util::unicode::is_space)
}

/// `QString::trimmed` of UTF-16 units.
pub(crate) fn trimmed16(s: &[u16]) -> &[u16] {
    let start = s.iter().position(|&u| !unit_space(u)).unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|&u| !unit_space(u))
        .map_or(start, |e| e + 1);
    &s[start..end]
}

/// UTF-16 units as text, a lone surrogate dropped (Qt's `toUtf8`).
pub(crate) fn string16(u: &[u16]) -> String {
    char::decode_utf16(u.iter().copied())
        .filter_map(Result::ok)
        .collect()
}

/// `QByteArray::toInt(&ok, 16)` of two bytes.
fn hex_value(b: &[u8]) -> Option<i32> {
    let sp = brulion_qt::ascii_space;
    let mut p = 0;
    while p < b.len() && sp(b[p]) {
        p += 1;
    }
    let negative = p < b.len() && b[p] == b'-';
    if negative || (p < b.len() && b[p] == b'+') {
        p += 1;
    }
    if p + 1 < b.len() && b[p] == b'0' && matches!(b[p + 1], b'x' | b'X') {
        p += 2;
    }
    let start = p;
    let mut v = 0i32;
    while p < b.len() && b[p].is_ascii_hexdigit() {
        v = v * 16 + char::from(b[p]).to_digit(16)? as i32;
        p += 1;
    }
    if p == start {
        return None;
    }
    while p < b.len() && sp(b[p]) {
        p += 1;
    }
    (p == b.len()).then_some(if negative { -v } else { v })
}

#[derive(Clone, Copy)]
struct Group {
    skip: bool,
    uc: i32,
}

struct Reader<'a> {
    data: &'a [u8],
    max: usize,
    pos: usize,
    groups: Vec<Group>,
    group_start: bool,
    code_page: i32,
    bytes: Vec<u8>,
    paragraph: Vec<u16>,
    out: Vec<Vec<u16>>,
    chars: usize,
    full: bool,
}

impl Reader<'_> {
    fn top(&mut self) -> &mut Group {
        self.groups.last_mut().expect("a group")
    }

    fn step(&mut self) {
        let c = self.data[self.pos];
        if c == b'{' || c == b'}' {
            self.pos += 1;
            self.group(c == b'{');
        } else if c == b'\\' {
            self.control();
        } else {
            self.pos += 1;
            self.group_start = false;
            if c != b'\r' && c != b'\n' {
                self.byte(c);
            }
        }
    }

    fn group(&mut self, opens: bool) {
        if opens && self.groups.len() < MAX_DEPTH {
            let last = *self.top();
            self.groups.push(last);
        } else if !opens && self.groups.len() > 1 {
            self.groups.pop();
        }
        self.group_start = opens;
    }

    fn control(&mut self) {
        self.pos += 1;
        if self.pos >= self.data.len() {
            return;
        }
        let c = self.data[self.pos];
        let first = self.group_start;
        self.group_start = false;
        if !c.is_ascii_alphabetic() {
            self.pos += 1;
            self.symbol(c, first);
            return;
        }
        let start = self.pos;
        while self.pos < self.data.len() && self.data[self.pos].is_ascii_alphabetic() {
            self.pos += 1;
        }
        let word = &self.data[start..self.pos];
        let param = self.parameter();
        if self.pos < self.data.len() && self.data[self.pos] == b' ' {
            self.pos += 1;
        }
        if first && SKIPPED.contains(&word) {
            self.top().skip = true;
        } else {
            self.control_word(word, param);
        }
    }

    fn parameter(&mut self) -> Option<i32> {
        let start = self.pos;
        let d = self.data;
        if self.pos >= d.len() || (d[self.pos] != b'-' && !d[self.pos].is_ascii_digit()) {
            return None;
        }
        self.pos += 1;
        while self.pos < d.len() && d[self.pos].is_ascii_digit() && self.pos - start < 11 {
            self.pos += 1;
        }
        Some(brulion_qt::bytes_to_i32(&d[start..self.pos]).unwrap_or(0))
    }

    fn symbol(&mut self, c: u8, first: bool) {
        if c == b'*' && first {
            self.top().skip = true;
        } else if c == b'\'' {
            self.hex_byte();
        } else if c == b'~' {
            self.text("\u{A0}");
        } else if c == b'_' {
            self.text("\u{2011}");
        } else if c == b'{' || c == b'}' || c == b'\\' {
            self.byte(c);
        } else if c == b'\n' || c == b'\r' {
            self.end_paragraph();
        }
    }

    fn hex_byte(&mut self) {
        if self.pos + 2 > self.data.len() {
            return;
        }
        let v = hex_value(&self.data[self.pos..self.pos + 2]);
        self.pos += 2;
        if let Some(v) = v {
            self.byte(v as u8);
        }
    }

    fn control_word(&mut self, word: &[u8], param: Option<i32>) {
        if let Some((_, t)) = WORD_TEXTS.iter().find(|(w, _)| *w == word) {
            self.text(t);
        } else if PARAGRAPH_ENDS.contains(&word) {
            self.end_paragraph();
        } else if word == b"ansicpg" {
            self.code_page = param.unwrap_or(1252);
        } else if word == b"uc" {
            self.top().uc = param.unwrap_or(1).clamp(0, 8);
        } else if word == b"u"
            && let Some(v) = param
        {
            self.unicode(v);
        }
    }

    fn unicode(&mut self, value: i32) {
        self.flush_bytes();
        if !self.top().skip {
            let v = if value < 0 {
                i64::from(value) + 65536
            } else {
                i64::from(value)
            };
            self.paragraph.push(v as u16);
        }
        let uc = self.top().uc;
        self.skip_fallback(uc);
    }

    fn skip_fallback(&mut self, mut count: i32) {
        while count > 0 && self.pos < self.data.len() {
            let c = self.data[self.pos];
            if c == b'{' || c == b'}' {
                return;
            }
            let hex =
                c == b'\\' && self.pos + 1 < self.data.len() && self.data[self.pos + 1] == b'\'';
            self.pos += if hex { 4 } else { 1 };
            count -= 1;
        }
    }

    fn byte(&mut self, c: u8) {
        if !self.top().skip {
            self.bytes.push(c);
        }
    }

    fn text(&mut self, t: &str) {
        self.flush_bytes();
        if !self.top().skip {
            self.paragraph.extend(t.encode_utf16());
        }
    }

    fn flush_bytes(&mut self) {
        if self.bytes.is_empty() {
            return;
        }
        let encoding = if self.code_page == 1250 {
            TextEncoding::Windows1250
        } else {
            TextEncoding::Windows1252
        };
        self.paragraph
            .extend(decode_text_as(&self.bytes, encoding).encode_utf16());
        self.bytes.clear();
        self.full = self.chars + self.paragraph.len() >= self.max;
    }

    fn end_paragraph(&mut self) {
        self.flush_bytes();
        let t = trimmed16(&self.paragraph).to_vec();
        self.paragraph.clear();
        if t.is_empty() || self.chars >= self.max {
            return;
        }
        let keep = t.len().min(self.max - self.chars);
        self.chars += keep + 1;
        self.out.push(t[..keep].to_vec());
        self.full = self.chars >= self.max;
    }
}

/// The paragraphs of `rtf` (`None`: it does not start "{\rtf") and whether `max_chars` cut it;
/// `cancelled` is asked now and then (true: the paragraphs read so far).
pub fn rtf_paragraphs(
    rtf: &[u8],
    max_chars: usize,
    cancelled: &mut dyn FnMut() -> bool,
) -> Option<(Vec<String>, bool)> {
    rtf_paragraphs16(rtf, max_chars, cancelled)
        .map(|(p, t)| (p.iter().map(|p| string16(p)).collect(), t))
}

/// [`rtf_paragraphs`] in UTF-16 units, lone surrogates kept (pages are counted with them).
pub(crate) fn rtf_paragraphs16(
    rtf: &[u8],
    max_chars: usize,
    cancelled: &mut dyn FnMut() -> bool,
) -> Option<(Vec<Vec<u16>>, bool)> {
    if !rtf.starts_with(b"{\\rtf") {
        return None;
    }
    let mut r = Reader {
        data: rtf,
        max: max_chars,
        pos: 0,
        groups: vec![Group { skip: false, uc: 1 }],
        group_start: false,
        code_page: 1252,
        bytes: Vec::new(),
        paragraph: Vec::new(),
        out: Vec::new(),
        chars: 0,
        full: false,
    };
    while r.pos < r.data.len() && !r.full {
        if r.pos.is_multiple_of(CHECK_EVERY) && cancelled() {
            break;
        }
        r.step();
    }
    r.end_paragraph();
    Some((r.out, r.full))
}
