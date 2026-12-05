//! What one attachment says, as the device's cache keeps it (`record.h`): one file per content
//! hash, written and read byte for byte as the C++ does (R8). The format, all integers
//! little-endian:
//!
//! ```text
//! "BRAT"  u32 FormatVersion  u32 extractor  u8 kind  u8 flags (1 locked, 2 unreadable)  u16 0
//! u32 pageCount  u32 storedPages (≤ MAX_PAGES)
//! storedPages × { u32 offset  u32 size  u8 source  u8 0  u16 0 }
//! u32 FNV-1a 32 of everything above
//! then each page:  u16 languages' length + UTF-8   u32 text's length + UTF-8
//!                  u32 words  × { u32 start  u32 length (UTF-16 units of the text)
//!                                 u16 left top right bottom (fractions of the page × 65535) }
//!                  u32 FNV-1a 32 of the page's bytes before it
//! ```
//!
//! Anything malformed makes no record (`None`), never a panic or a huge allocation. A word's
//! range stays in UTF-16 units of its page's text, as the file keeps it.

use std::io::{Read, Seek, SeekFrom};

use brulion_qt::geom::{Point, Rect};

use crate::codec::*;

/// Bump when the format changes (an older file is then no record).
pub const RECORD_FORMAT_VERSION: u32 = 1;
/// The most pages a record keeps.
pub const MAX_PAGES: usize = 20_000;
/// The most UTF-16 units of text a page keeps.
pub const MAX_PAGE_TEXT: usize = 200_000;
/// The most OCR words a page keeps.
pub const MAX_PAGE_WORDS: usize = 50_000;
/// The largest record written: pages beyond it keep no text (Unread).
pub const MAX_RECORD_BYTES: u64 = 1_000_000_000;

/// What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
#[repr(u8)]
pub enum Kind {
    #[default]
    Pdf = 1,
    Picture = 2,
    Docx = 3,
    Pptx = 4,
    Odt = 5,
    Epub = 6,
    Xlsx = 7,
    Ods = 8,
    Odp = 9,
    Rtf = 10,
    Doc = 11,
    Ppt = 12,
}

impl Kind {
    pub fn from_u8(v: u8) -> Option<Kind> {
        Some(match v {
            1 => Kind::Pdf,
            2 => Kind::Picture,
            3 => Kind::Docx,
            4 => Kind::Pptx,
            5 => Kind::Odt,
            6 => Kind::Epub,
            7 => Kind::Xlsx,
            8 => Kind::Ods,
            9 => Kind::Odp,
            10 => Kind::Rtf,
            11 => Kind::Doc,
            12 => Kind::Ppt,
            _ => return None,
        })
    }
}

/// Where a page's text came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum PageSource {
    #[default]
    Unread = 0,
    TextLayer = 1,
    NeedsOcr = 2,
    Ocr = 3,
    OcrFailed = 4,
}

impl PageSource {
    fn from_u8(v: u8) -> Option<PageSource> {
        Some(match v {
            0 => PageSource::Unread,
            1 => PageSource::TextLayer,
            2 => PageSource::NeedsOcr,
            3 => PageSource::Ocr,
            4 => PageSource::OcrFailed,
            _ => return None,
        })
    }
}

/// A word OCR recognised: a range of the page's text (UTF-16 units) and its box in fractions of
/// the page.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Word {
    pub start: i32,
    pub length: i32,
    pub bounds: Rect,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub source: PageSource,
    pub text: String,
    /// The OCR languages ("pol+eng") of an Ocr / OcrFailed page.
    pub ocr_languages: String,
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Record {
    pub kind: Kind,
    pub extractor: u32,
    pub page_count: i32,
    pub locked: bool,
    pub unreadable: bool,
    pub pages: Vec<Page>,
}

/// What a record says without its texts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RecordInfo {
    pub kind: Kind,
    pub extractor: u32,
    pub page_count: i32,
    pub locked: bool,
    pub unreadable: bool,
    pub sources: Vec<PageSource>,
}

const MAGIC: &[u8; 4] = b"BRAT";
const FIXED_HEADER: usize = 24;
const TABLE_ENTRY: usize = 12;
const FLAG_LOCKED: u8 = 1;
const FLAG_UNREADABLE: u8 = 2;
const MAX_PAGE_BYTES: u64 = (MAX_PAGE_TEXT * 3 + MAX_PAGE_WORDS * 16 + 1024) as u64;

fn utf16_len(s: &str) -> usize {
    brulion_util::strings::utf16_len(s)
}

fn to_fraction(v: f64) -> u16 {
    if !v.is_finite() {
        return 0;
    }
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}

fn from_fraction(v: u16) -> f64 {
    f64::from(v) / 65535.0
}

fn word_inside(w: &Word, text_units: usize) -> bool {
    w.start >= 0 && w.length > 0 && w.start as i64 + w.length as i64 <= text_units as i64
}

fn encode_page(page: &Page) -> Vec<u8> {
    let mut out = Vec::new();
    let text = brulion_qt::left(&page.text, MAX_PAGE_TEXT);
    let units = utf16_len(text);
    let languages = brulion_qt::left(&page.ocr_languages, 64).as_bytes();
    put_u16(&mut out, languages.len() as u16);
    out.extend_from_slice(languages);
    put_u32(&mut out, text.len() as u32);
    out.extend_from_slice(text.as_bytes());
    let words: Vec<&Word> = page
        .words
        .iter()
        .filter(|w| word_inside(w, units))
        .take(MAX_PAGE_WORDS)
        .collect();
    put_u32(&mut out, words.len() as u32);
    for w in words {
        put_u32(&mut out, w.start as u32);
        put_u32(&mut out, w.length as u32);
        put_u16(&mut out, to_fraction(w.bounds.left()));
        put_u16(&mut out, to_fraction(w.bounds.top()));
        put_u16(&mut out, to_fraction(w.bounds.right()));
        put_u16(&mut out, to_fraction(w.bounds.bottom()));
    }
    let sum = fnv1a32(&out);
    put_u32(&mut out, sum);
    out
}

fn decode_page(bytes: &[u8], source: PageSource) -> Option<Page> {
    if bytes.len() < 4 {
        return None;
    }
    let (body, tail) = bytes.split_at(bytes.len() - 4);
    if Reader::new(tail).u32() != fnv1a32(body) {
        return None;
    }
    let mut r = Reader::new(body);
    let languages = r.u16();
    let ocr_languages = brulion_qt::from_utf8(r.bytes(usize::from(languages)));
    let text_bytes = r.u32();
    if !r.ok() || text_bytes as usize > MAX_PAGE_TEXT * 3 {
        return None;
    }
    let text = brulion_qt::from_utf8(r.bytes(text_bytes as usize));
    let units = utf16_len(&text);
    let words = r.u32();
    if !r.ok() || words as usize > MAX_PAGE_WORDS || words as usize * 16 > r.remaining() {
        return None;
    }
    let mut page = Page {
        source,
        text,
        ocr_languages,
        words: Vec::with_capacity(words as usize),
    };
    for _ in 0..words {
        let start = r.u32() as i32;
        let length = r.u32() as i32;
        let left = from_fraction(r.u16());
        let top = from_fraction(r.u16());
        let right = from_fraction(r.u16());
        let bottom = from_fraction(r.u16());
        let w = Word {
            start,
            length,
            bounds: Rect::from_points(Point::new(left, top), Point::new(right, bottom))
                .normalized(),
        };
        if !r.ok() || !word_inside(&w, units) {
            return None;
        }
        page.words.push(w);
    }
    if !r.ok() || r.remaining() != 0 {
        return None;
    }
    Some(page)
}

struct Header {
    info: RecordInfo,
    entries: Vec<(u32, u32)>,
    size: usize,
}

fn plausible(kind: u8, page_count: u32, stored: u32) -> bool {
    Kind::from_u8(kind).is_some()
        && stored as usize <= MAX_PAGES
        && page_count <= 100_000_000
        && stored <= page_count
}

fn decode_fixed(bytes: &[u8]) -> Option<Header> {
    if bytes.len() < FIXED_HEADER || &bytes[..4] != MAGIC {
        return None;
    }
    let mut r = Reader::new(&bytes[4..]);
    if r.u32() != RECORD_FORMAT_VERSION {
        return None;
    }
    let extractor = r.u32();
    let kind = r.u8();
    let flags = r.u8();
    r.u16();
    let page_count = r.u32();
    let stored = r.u32();
    if !r.ok() || !plausible(kind, page_count, stored) {
        return None;
    }
    Some(Header {
        info: RecordInfo {
            kind: Kind::from_u8(kind)?,
            extractor,
            page_count: page_count as i32,
            locked: flags & FLAG_LOCKED != 0,
            unreadable: flags & FLAG_UNREADABLE != 0,
            sources: vec![PageSource::Unread; stored as usize],
        },
        entries: vec![(0, 0); stored as usize],
        size: FIXED_HEADER + stored as usize * TABLE_ENTRY + 4,
    })
}

fn decode_table(bytes: &[u8], h: &mut Header, file_size: u64) -> bool {
    if bytes.len() < h.size {
        return false;
    }
    if Reader::new(&bytes[h.size - 4..h.size]).u32() != fnv1a32(&bytes[..h.size - 4]) {
        return false;
    }
    let mut r = Reader::new(&bytes[FIXED_HEADER..h.size - 4]);
    for i in 0..h.entries.len() {
        let offset = r.u32();
        let size = r.u32();
        let source = r.u8();
        r.u8();
        r.u16();
        let Some(source) = PageSource::from_u8(source) else {
            return false;
        };
        if !r.ok()
            || (offset as usize) < h.size
            || u64::from(size) > MAX_PAGE_BYTES
            || u64::from(offset) + u64::from(size) > file_size
        {
            return false;
        }
        h.entries[i] = (offset, size);
        h.info.sources[i] = source;
    }
    r.ok()
}

fn decode_header(bytes: &[u8]) -> Option<Header> {
    let mut h = decode_fixed(bytes)?;
    decode_table(bytes, &mut h, bytes.len() as u64).then_some(h)
}

fn read_header<D: Read + Seek>(device: &mut D) -> Option<Header> {
    let size = device.seek(SeekFrom::End(0)).ok()?;
    device.seek(SeekFrom::Start(0)).ok()?;
    let fixed = read_up_to(device, FIXED_HEADER)?;
    let mut h = decode_fixed(&fixed)?;
    let mut all = fixed;
    all.extend(read_up_to(device, h.size - FIXED_HEADER)?);
    decode_table(&all, &mut h, size).then_some(h)
}

/// At most `n` bytes from the device's position (`QIODevice::read(n)`).
fn read_up_to<D: Read>(device: &mut D, n: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    device.take(n as u64).read_to_end(&mut out).ok()?;
    Some(out)
}

pub fn encode_record(record: &Record) -> Vec<u8> {
    let stored = record.pages.len().min(MAX_PAGES);
    let mut pages = Vec::with_capacity(stored);
    let mut cut = Vec::with_capacity(stored);
    let mut total: u64 = 0;
    for page in &record.pages[..stored] {
        let mut bytes = encode_page(page);
        let over = total + bytes.len() as u64 > MAX_RECORD_BYTES;
        if over {
            bytes = encode_page(&Page::default());
        }
        total += bytes.len() as u64;
        pages.push(bytes);
        cut.push(over);
    }
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    put_u32(&mut out, RECORD_FORMAT_VERSION);
    put_u32(&mut out, record.extractor);
    put_u8(&mut out, record.kind as u8);
    put_u8(
        &mut out,
        (if record.locked { FLAG_LOCKED } else { 0 })
            | (if record.unreadable {
                FLAG_UNREADABLE
            } else {
                0
            }),
    );
    put_u16(&mut out, 0);
    put_u32(
        &mut out,
        i64::from(record.page_count).max(stored as i64) as u32,
    );
    put_u32(&mut out, stored as u32);
    let mut offset = FIXED_HEADER + stored * TABLE_ENTRY + 4;
    for i in 0..stored {
        put_u32(&mut out, offset as u32);
        put_u32(&mut out, pages[i].len() as u32);
        let source = if cut[i] {
            PageSource::Unread
        } else {
            record.pages[i].source
        };
        put_u8(&mut out, source as u8);
        put_u8(&mut out, 0);
        put_u16(&mut out, 0);
        offset += pages[i].len();
    }
    let sum = fnv1a32(&out);
    put_u32(&mut out, sum);
    for p in pages {
        out.extend(p);
    }
    out
}

pub fn decode_record(bytes: &[u8]) -> Option<Record> {
    let h = decode_header(bytes)?;
    let mut pages = Vec::with_capacity(h.entries.len());
    for (i, &(offset, size)) in h.entries.iter().enumerate() {
        let (o, s) = (offset as usize, size as usize);
        pages.push(decode_page(&bytes[o..o + s], h.info.sources[i])?);
    }
    Some(Record {
        kind: h.info.kind,
        extractor: h.info.extractor,
        page_count: h.info.page_count,
        locked: h.info.locked,
        unreadable: h.info.unreadable,
        pages,
    })
}

/// Page `page` (1-based) of an encoded record.
pub fn decode_record_page(bytes: &[u8], page: usize) -> Option<Page> {
    let h = decode_header(bytes)?;
    if page < 1 || page > h.entries.len() {
        return None;
    }
    let (o, s) = h.entries[page - 1];
    decode_page(
        &bytes[o as usize..(o + s) as usize],
        h.info.sources[page - 1],
    )
}

/// The same from a random-access reader: only the header and that page are read.
pub fn read_record_page<D: Read + Seek>(device: &mut D, page: usize) -> Option<Page> {
    let h = read_header(device)?;
    if page < 1 || page > h.entries.len() {
        return None;
    }
    let (o, s) = h.entries[page - 1];
    device.seek(SeekFrom::Start(u64::from(o))).ok()?;
    let bytes = read_up_to(device, s as usize)?;
    if bytes.len() != s as usize {
        return None;
    }
    decode_page(&bytes, h.info.sources[page - 1])
}

/// The header alone, from a random-access reader.
pub fn read_record_info<D: Read + Seek>(device: &mut D) -> Option<RecordInfo> {
    read_header(device).map(|h| h.info)
}

pub fn decode_record_info(bytes: &[u8]) -> Option<RecordInfo> {
    decode_header(bytes).map(|h| h.info)
}

/// A box for every UTF-16 unit of an Ocr page's text (see `record.h`'s `ocrCharBoxes`).
pub fn ocr_char_boxes(page: &Page) -> Vec<Rect> {
    if page.words.is_empty() {
        return Vec::new();
    }
    let units = utf16_len(&page.text);
    let mut out = vec![Rect::default(); units];
    for w in &page.words {
        if !word_inside(w, units) {
            continue;
        }
        let step = w.bounds.width() / f64::from(w.length);
        for i in 0..w.length {
            out[(w.start + i) as usize] = Rect::new(
                w.bounds.left() + step * f64::from(i),
                w.bounds.top(),
                step,
                w.bounds.height(),
            );
        }
    }
    out
}

/// The page's text from OCR words in reading order (see `record.h`'s `joinOcrWords`): `words`
/// get their ranges in it (UTF-16 units), empty words are dropped.
pub fn join_ocr_words(
    texts: &[String],
    lines: &[i32],
    blocks: &[i32],
    words: &mut Vec<Word>,
) -> String {
    let n = texts
        .len()
        .min(lines.len())
        .min(blocks.len())
        .min(words.len());
    words.truncate(n);
    let mut out = String::new();
    let mut units = 0usize;
    for i in 0..n {
        if i > 0 {
            let sep = if blocks[i] != blocks[i - 1] {
                "\n\n"
            } else if lines[i] != lines[i - 1] {
                "\n"
            } else {
                " "
            };
            out.push_str(sep);
            units += sep.len();
        }
        words[i].start = units as i32;
        let len = utf16_len(&texts[i]);
        words[i].length = len as i32;
        out.push_str(&texts[i]);
        units += len;
    }
    words.retain(|w| w.length > 0);
    out
}
