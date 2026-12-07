//! ZIP-based document formats (`documenttext.cpp`): DOCX, PPTX, XLSX, ODT, ODS, ODP and EPUB,
//! plus [`read_document_picture`].
//!
//! Pure over `Read + Seek` and `brulion-qxml` (Qt 6.12's `QXmlStreamReader`): the whole file is
//! never read into memory, central directory / entry count / per-part / total-unpacked / deflate
//! expansion ratio / text budgets are enforced before allocating, DTD entity declarations stop
//! parsing of the part, and damaged XML keeps the text read before the damage.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

use brulion_qt::{
    ends_with_ignoring_case, eq_ignoring_case, from_utf8, left, percent_decoded, simplified,
    string_to_i32,
};
use brulion_qxml::{ReadElementText, Reader, TokenType};
use brulion_util::strings::{utf16_cmp, utf16_len};
use flate2::Crc;
use flate2::read::DeflateDecoder;

use crate::formats::{
    DocumentFormat, DocumentLimits, DocumentPicture, DocumentStatus, DocumentText,
};
use crate::record::MAX_PAGES;

/// More than any deflate stream can expand (about 1032:1), with room for headers.
const MAX_DEFLATE_RATIO: u64 = 1100;
/// The most of the central directory read into memory (10,000 entries with long names fit).
const MAX_DIRECTORY_BYTES: u64 = 16 << 20;
/// The shared strings of a workbook kept (a hostile file listing millions: the rest are none).
const MAX_SHARED_STRINGS: usize = 1_000_000;
/// The tail searched for the end-of-central-directory record (its comment is at most 65,535 bytes).
const END_RECORD_SEARCH: u64 = 65_557;
/// The most spaces one ODF `text:s` stands for.
const MAX_ODF_SPACES: i32 = 1000;
/// Tokens between two asks of `cancelled`.
const CANCEL_EVERY: usize = 4096;
/// The pictures one part may name (each a few bytes of XML: a hostile part naming millions).
const MAX_PICTURE_REFS: usize = 10_000;

const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;
const CHUNK_BYTES: usize = 64 * 1024;

// ---- Where the text goes ------------------------------------------------------------------------

/// Paragraphs collected under the text limit of a whole document (counted in UTF-16 code units).
struct TextBudget {
    left: isize,
    truncated: bool,
}

impl TextBudget {
    fn new(max_chars: usize) -> Self {
        Self {
            left: max_chars.min(isize::MAX as usize) as isize,
            truncated: false,
        }
    }

    fn exhausted(&self) -> bool {
        self.left <= 0
    }

    /// `text` cut to what is left (in UTF-16 units).
    fn take(&mut self, text: &str) -> String {
        let units = utf16_len(text);
        let cap = self.left.max(0) as usize;
        let out = if units > cap {
            self.truncated = true;
            left(text, cap).to_owned()
        } else {
            text.to_owned()
        };
        self.left -= utf16_len(&out) as isize;
        out
    }
}

/// The paragraphs of one part of the document being read, in order.
struct Paragraphs<'a> {
    list: Vec<String>,
    budget: &'a mut TextBudget,
    /// OpenDocument: a sheet (`table:table`) or a slide (`draw:page`) ends a page of its own;
    /// `breaks` are the indexes of `list` where one ended.
    page_per_part: bool,
    breaks: Vec<usize>,
    /// Pictures are noted (the document's own text; not its headers, footers or notes).
    collect_pictures: bool,
    /// The pictures seen: the index in `list` of the paragraph each is in, and its entry (while a
    /// part is read: the part's own reference — a relationship id, a path — resolved by
    /// `read_part`).
    pictures: Vec<(usize, String)>,
}

impl<'a> Paragraphs<'a> {
    fn new(budget: &'a mut TextBudget) -> Self {
        Self {
            list: Vec::new(),
            budget,
            page_per_part: false,
            breaks: Vec::new(),
            collect_pictures: false,
            pictures: Vec::new(),
        }
    }

    fn full(&self) -> bool {
        self.budget.exhausted()
    }

    fn add(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() || self.full() {
            return;
        }
        let kept = self.budget.take(trimmed);
        self.list.push(kept);
        self.budget.left -= 1; // (the line break between paragraphs)
    }
}

/// Pages and the index of the paragraph each starts with.
struct Pages {
    pages: Vec<String>,
    starts: Vec<usize>,
}

/// Pages of about `target` UTF-16 code units: paragraphs are joined by `"\n"` and a page ends at
/// the first paragraph end past `target`. `first` is the index of `paragraphs`' first item.
fn paginated(paragraphs: &[String], target: usize, first: usize) -> Pages {
    let mut out = Pages {
        pages: Vec::new(),
        starts: Vec::new(),
    };
    let mut page = String::new();
    let mut units = 0usize;
    for (i, p) in paragraphs.iter().enumerate() {
        if page.is_empty() {
            out.starts.push(first + i);
        } else {
            page.push('\n');
            units += 1;
        }
        page.push_str(p);
        units += utf16_len(p);
        if units >= target {
            out.pages.push(std::mem::take(&mut page));
            units = 0;
        }
    }
    if !page.is_empty() {
        out.pages.push(page);
    }
    out
}

/// Picture files OCR can read (not EMF / WMF / SVG, not GIF: an animation, an icon).
pub(crate) fn is_picture_name(entry: &str) -> bool {
    const SUFFIXES: [&str; 7] = [".png", ".jpg", ".jpeg", ".bmp", ".webp", ".tif", ".tiff"];
    SUFFIXES
        .iter()
        .any(|suffix| ends_with_ignoring_case(entry, suffix))
}

/// Places `paragraphs`' pictures onto `result`'s pages: `starts` (`Pages::starts`) of the pages
/// from `first_page` (0-based) on; a picture before any text goes on the first of them, one past
/// the pages gets a page `""` (a document of pictures only). Each picture once a page, at most
/// `max`.
fn place_pictures(
    result: &mut DocumentText,
    paragraphs: &Paragraphs<'_>,
    starts: &[usize],
    first_page: usize,
    max: usize,
) {
    for (paragraph, entry) in &paragraphs.pictures {
        if result.pictures.len() >= max {
            return;
        }
        let after = starts.partition_point(|&s| s <= *paragraph);
        let page = first_page + after.max(1);
        while result.pages.len() < page {
            result.pages.push(String::new());
        }
        let picture = DocumentPicture {
            page,
            entry: entry.clone(),
        };
        if !result.pictures.contains(&picture) {
            result.pictures.push(picture);
        }
    }
}

// ---- The archive --------------------------------------------------------------------------------

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn read_exact_at<D: Read + Seek>(device: &mut D, offset: u64, out: &mut [u8]) -> bool {
    if offset > i64::MAX as u64 || device.seek(SeekFrom::Start(offset)).is_err() {
        return false;
    }
    let mut done = 0usize;
    while done < out.len() {
        match device.read(&mut out[done..]) {
            Ok(0) | Err(_) => return false,
            Ok(n) => done += n,
        }
    }
    true
}

struct RangeReader<'a, D: Read + Seek> {
    device: &'a mut D,
    pos: u64,
    end: u64,
}

impl<D: Read + Seek> Read for RangeReader<'_, D> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.end || buf.is_empty() {
            return Ok(0);
        }
        let want = (self.end - self.pos).min(buf.len() as u64) as usize;
        self.device.seek(SeekFrom::Start(self.pos))?;
        let n = self.device.read(&mut buf[..want])?;
        self.pos += n as u64;
        Ok(n)
    }
}

enum Part {
    Ok(Vec<u8>),
    Missing,
    Locked,
    Refused,
}

#[derive(Clone, Copy)]
struct CentralEntry {
    method: u16,
    crc: u32,
    comp: u64,
    uncomp: u64,
    local_offset: u64,
    is_encrypted: bool,
    is_supported: bool,
    is_directory: bool,
}

/// A ZIP archive read through a random-access device: entries indexed by normalized name, one part
/// unpacked at a time within `DocumentLimits`.
struct Archive<'a, D: Read + Seek> {
    limits: DocumentLimits,
    device: &'a mut D,
    size: u64,
    spent: bool,
    total: u64,
    entries: Vec<CentralEntry>,
    index: HashMap<String, usize>,
}

impl<'a, D: Read + Seek> Archive<'a, D> {
    /// `None` for a file that is no ZIP archive or names too many entries.
    fn open(device: &'a mut D, size: u64, limits: &DocumentLimits) -> Option<Self> {
        if size < 22 || size > limits.max_file_bytes {
            return None;
        }
        let tail_len = size.min(END_RECORD_SEARCH);
        let mut tail = vec![0u8; tail_len as usize];
        if !read_exact_at(device, size - tail_len, &mut tail) {
            return None;
        }
        let end_at = (0..=tail.len() - 22)
            .rev()
            .find(|&i| le32(&tail, i) == END_SIGNATURE)?;
        let record = &tail[end_at..];
        let (disk, dir_disk) = (le16(record, 4), le16(record, 6));
        let (on_this_disk, total) = (le16(record, 8), le16(record, 10));
        let (dir_size_raw, dir_offset_raw) = (le32(record, 12), le32(record, 16));
        // (65,535 entries / a 4 GB directory: a ZIP64 archive, none of the documents.)
        if total == 0xFFFF
            || dir_size_raw == 0xFFFF_FFFF
            || usize::from(total) > limits.max_entries
            || u64::from(dir_size_raw) > MAX_DIRECTORY_BYTES.min(size)
        {
            return None;
        }
        if disk != 0 || dir_disk != 0 || on_this_disk != total {
            return None;
        }
        let (dir_size, dir_offset) = (u64::from(dir_size_raw), u64::from(dir_offset_raw));
        if dir_size < u64::from(total) * 46 || dir_offset.saturating_add(dir_size) > size {
            return None;
        }
        let mut directory = vec![0u8; dir_size as usize];
        if !read_exact_at(device, dir_offset, &mut directory) {
            return None;
        }
        let mut entries = Vec::with_capacity(usize::from(total));
        let mut index = HashMap::with_capacity(usize::from(total));
        let mut at = 0usize;
        for i in 0..usize::from(total) {
            if directory.len() - at < 46 || le32(&directory, at) != CENTRAL_SIGNATURE {
                return None;
            }
            let h = &directory[at..];
            let ver_made_by = le16(h, 4);
            let flags = le16(h, 8);
            let method = le16(h, 10);
            let crc = le32(h, 16);
            let comp = u64::from(le32(h, 20));
            let uncomp = u64::from(le32(h, 24));
            let name_len = usize::from(le16(h, 28));
            let extra_len = usize::from(le16(h, 30));
            let comment_len = usize::from(le16(h, 32));
            let disk_start = le16(h, 34);
            let ext_attr = le32(h, 38);
            let local_offset = u64::from(le32(h, 42));
            let total_len = 46 + name_len + extra_len + comment_len;
            if h.len() < total_len || disk_start != 0 {
                return None;
            }
            let raw_name = &h[46..46 + name_len];
            let is_encrypted = (flags & (1 | 64)) != 0;
            let is_supported = (flags & (1 | 32 | 64)) == 0 && (method == 0 || method == 8);
            let is_directory = ((ver_made_by >> 8) == 0 && (ext_attr & 0x10) != 0)
                || raw_name.ends_with(b"/")
                || raw_name.ends_with(b"\\");
            entries.push(CentralEntry {
                method,
                crc,
                comp,
                uncomp,
                local_offset,
                is_encrypted,
                is_supported,
                is_directory,
            });
            if !raw_name.is_empty() {
                let norm = normalize_entry_name(&from_utf8(raw_name));
                if !norm.is_empty() && !norm.ends_with('/') {
                    index.entry(norm).or_insert(i);
                }
            }
            at += total_len;
        }
        Some(Self {
            limits: *limits,
            device,
            size,
            spent: false,
            total: 0,
            entries,
            index,
        })
    }

    fn contains(&self, name: &str) -> bool {
        self.index.contains_key(&normalize_entry_name(name))
    }

    /// The entries' names in archive order.
    fn names(&self) -> Vec<String> {
        let mut sorted: Vec<(usize, &str)> = self
            .index
            .iter()
            .map(|(name, &idx)| (idx, name.as_str()))
            .collect();
        sorted.sort_unstable_by_key(|&(idx, _)| idx);
        sorted
            .into_iter()
            .map(|(_, name)| name.to_owned())
            .collect()
    }

    fn budget_spent(&self) -> bool {
        self.spent
    }

    /// Unpacks the bytes of the part `name`.
    fn read(&mut self, name: &str) -> Part {
        let Some(&idx) = self.index.get(&normalize_entry_name(name)) else {
            return Part::Missing;
        };
        let entry = self.entries[idx];
        if entry.is_encrypted {
            return Part::Locked;
        }
        if !entry.is_supported || entry.is_directory {
            return Part::Refused;
        }
        // A size its compressed bytes cannot give (a forged header): no memory is set aside for it.
        let forged = if entry.method == 0 {
            entry.uncomp != entry.comp
        } else {
            entry.uncomp
                > entry
                    .comp
                    .saturating_add(1)
                    .saturating_mul(MAX_DEFLATE_RATIO)
        };
        if forged {
            return Part::Refused;
        }
        if entry.uncomp > self.limits.max_part_bytes {
            return Part::Refused;
        }
        if self.total.saturating_add(entry.uncomp) > self.limits.max_total_bytes {
            self.spent = true;
            return Part::Refused;
        }
        let mut local = [0u8; 30];
        if !read_exact_at(self.device, entry.local_offset, &mut local)
            || le32(&local, 0) != LOCAL_SIGNATURE
        {
            return Part::Refused;
        }
        let data_start = entry
            .local_offset
            .saturating_add(30)
            .saturating_add(u64::from(le16(&local, 26)))
            .saturating_add(u64::from(le16(&local, 28)));
        let data_end = data_start.saturating_add(entry.comp);
        if data_end > self.size {
            return Part::Refused;
        }
        if entry.uncomp == 0 {
            if entry.method == 0 {
                if entry.crc != 0 {
                    return Part::Refused;
                }
                return Part::Ok(Vec::new());
            }
            let reader = RangeReader {
                device: &mut *self.device,
                pos: data_start,
                end: data_end,
            };
            let mut inflater = DeflateDecoder::new(reader);
            let mut probe = [0u8; 1];
            return match inflater.read(&mut probe) {
                Ok(0) if entry.crc == 0 => Part::Ok(Vec::new()),
                _ => Part::Refused,
            };
        }
        let mut out = Vec::with_capacity((entry.uncomp as usize).min(CHUNK_BYTES));
        let mut crc = Crc::new();
        let mut buf = vec![0u8; CHUNK_BYTES];
        if entry.method == 0 {
            let mut at = data_start;
            while at < data_end {
                let n = (CHUNK_BYTES as u64).min(data_end - at) as usize;
                if !read_exact_at(self.device, at, &mut buf[..n]) {
                    return Part::Refused;
                }
                crc.update(&buf[..n]);
                out.extend_from_slice(&buf[..n]);
                at += n as u64;
            }
        } else {
            let reader = RangeReader {
                device: &mut *self.device,
                pos: data_start,
                end: data_end,
            };
            let mut inflater = DeflateDecoder::new(reader);
            loop {
                match inflater.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if (out.len() as u64).saturating_add(n as u64) > entry.uncomp {
                            return Part::Refused;
                        }
                        crc.update(&buf[..n]);
                        out.extend_from_slice(&buf[..n]);
                    }
                    Err(_) => return Part::Refused,
                }
            }
        }
        if out.len() as u64 != entry.uncomp || crc.sum() != entry.crc {
            return Part::Refused;
        }
        self.total += out.len() as u64;
        Part::Ok(out)
    }
}

/// `"\\"` → `"/"`, no leading `"/"`, `"."` and `".."` resolved inside the archive.
fn normalize_entry_name(name: &str) -> String {
    let replaced = name.replace('\\', "/");
    let mut kept: Vec<&str> = Vec::new();
    for segment in replaced.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            kept.pop();
            continue;
        }
        kept.push(segment);
    }
    let mut out = kept.join("/");
    if replaced.ends_with('/') {
        out.push('/');
    }
    out
}

// ---- XML ----------------------------------------------------------------------------------------

fn eq_ascii(units: &[u16], ascii: &str) -> bool {
    units.len() == ascii.len()
        && units
            .iter()
            .zip(ascii.bytes())
            .all(|(&u, b)| u == u16::from(b))
}

fn contains_ascii(units: &[u16], needle: &str) -> bool {
    let bytes = needle.as_bytes();
    if bytes.is_empty() {
        return true;
    }
    units
        .windows(bytes.len())
        .any(|w| w.iter().zip(bytes).all(|(&u, &b)| u == u16::from(b)))
}

fn text_string(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// A reader that never reads anything outside the part: no external entity, the DTD's own entities
/// refused.
fn configure_xml(data: &[u8]) -> Reader {
    let mut xml = Reader::from_bytes(data);
    xml.set_entity_expansion_limit(256);
    xml.set_namespace_processing(true);
    xml
}

/// The value of the attribute `name` (its local name; any namespace).
fn attribute(xml: &Reader, name: &str) -> String {
    for a in xml.attributes() {
        if eq_ascii(&a.name, name) {
            return text_string(&a.value);
        }
    }
    String::new()
}

/// The value of the attribute `name` whose namespace holds `namespace_part` (`r:id` among `id`s).
fn attribute_in(xml: &Reader, name: &str, namespace_part: &str) -> String {
    for a in xml.attributes() {
        if eq_ascii(&a.name, name) && contains_ascii(&a.namespace_uri, namespace_part) {
            return text_string(&a.value);
        }
    }
    String::new()
}

fn in_namespace(xml: &Reader, part: &str) -> bool {
    contains_ascii(xml.namespace_uri(), part)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Token {
    Start,
    End,
    Text,
    Other,
}

/// The next token of `xml`: an element's start or end, text, or anything else; `None` at the end,
/// on an error, or at a DOCTYPE declaring entities.
fn next_token(xml: &mut Reader) -> Option<Token> {
    if xml.at_end() {
        return None;
    }
    match xml.read_next() {
        TokenType::StartElement => Some(Token::Start),
        TokenType::EndElement => Some(Token::End),
        TokenType::Characters => Some(Token::Text),
        TokenType::Dtd => (!xml.has_entity_declarations()).then_some(Token::Other),
        TokenType::Invalid => None,
        _ => Some(Token::Other),
    }
}

/// What an entity of HTML 4 that XML does not know stands for (an EPUB 2's XHTML names them
/// without declaring them: the reader cannot resolve them).
fn html_entity(name: &[u16]) -> &'static str {
    const KNOWN: [(&str, &str); 30] = [
        ("nbsp", " "),
        ("shy", ""),
        ("ensp", " "),
        ("emsp", " "),
        ("thinsp", " "),
        ("ndash", "–"),
        ("mdash", "—"),
        ("hellip", "…"),
        ("laquo", "«"),
        ("raquo", "»"),
        ("ldquo", "“"),
        ("rdquo", "”"),
        ("lsquo", "‘"),
        ("rsquo", "’"),
        ("bdquo", "„"),
        ("copy", "©"),
        ("reg", "®"),
        ("trade", "™"),
        ("deg", "°"),
        ("middot", "·"),
        ("bull", "•"),
        ("times", "×"),
        ("eacute", "é"),
        ("egrave", "è"),
        ("agrave", "à"),
        ("ouml", "ö"),
        ("uuml", "ü"),
        ("auml", "ä"),
        ("szlig", "ß"),
        ("ccedil", "ç"),
    ];
    KNOWN
        .iter()
        .find(|&&(k, _)| eq_ascii(name, k))
        .map_or("", |&(_, v)| v)
}

// ---- DOCX / PPTX / ODT: paragraphs --------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialect {
    Word,
    Slide,
    OpenDocument,
}

/// Does the OpenDocument element ending at `xml` end a page of its own (a sheet or a slide, when
/// `out` pages them)?
fn ends_part(xml: &Reader, out: &Paragraphs<'_>) -> bool {
    let name = xml.name();
    out.page_per_part
        && ((eq_ascii(name, "table") && in_namespace(xml, "opendocument:xmlns:table"))
            || (eq_ascii(name, "page") && in_namespace(xml, "opendocument:xmlns:drawing")))
}

/// The reference of a picture starting at `xml`: a relationship id (DrawingML's `a:blip r:embed`,
/// VML's `v:imagedata r:id`) or OpenDocument's `draw:image xlink:href`; `""` for any other element.
fn picture_ref(xml: &Reader, dialect: Dialect) -> String {
    let name = xml.name();
    if dialect == Dialect::OpenDocument {
        return if eq_ascii(name, "image") && in_namespace(xml, "opendocument:xmlns:drawing") {
            attribute_in(xml, "href", "xlink")
        } else {
            String::new()
        };
    }
    if eq_ascii(name, "blip") && in_namespace(xml, "drawingml") {
        return attribute_in(xml, "embed", "relationships");
    }
    if eq_ascii(name, "imagedata") && in_namespace(xml, "vml") {
        return attribute_in(xml, "id", "relationships");
    }
    String::new()
}

const WORD_TEXTS: [(&str, &str); 4] = [
    ("tab", "\t"),
    ("br", "\n"),
    ("cr", "\n"),
    ("noBreakHyphen", "-"),
];
const SLIDE_TEXTS: [(&str, &str); 1] = [("br", "\n")];
const ODF_TEXTS: [(&str, &str); 2] = [("tab", "\t"), ("line-break", "\n")];

fn text_of<'a>(elements: &[(&str, &'a str)], name: &[u16]) -> Option<&'a str> {
    elements
        .iter()
        .find(|&&(k, _)| eq_ascii(name, k))
        .map(|&(_, v)| v)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadEnd {
    Done,
    Stopped,
    Cancelled,
}

trait TokenConsumer {
    fn full(&self) -> bool;
    fn start(&mut self, xml: &mut Reader);
    fn end(&mut self, xml: &Reader);
    fn characters(&mut self, xml: &Reader);
    fn entity(&mut self, xml: &Reader);
}

fn read_tokens<C: TokenConsumer>(
    xml: &mut Reader,
    consumer: &mut C,
    cancelled: &mut dyn FnMut() -> bool,
) -> ReadEnd {
    let mut tokens = 0usize;
    while !xml.at_end() && !consumer.full() {
        tokens += 1;
        if tokens.is_multiple_of(CANCEL_EVERY) && cancelled() {
            return ReadEnd::Cancelled;
        }
        match xml.read_next() {
            TokenType::Dtd => {
                if xml.has_entity_declarations() {
                    return ReadEnd::Stopped;
                }
            }
            TokenType::StartElement => consumer.start(xml),
            TokenType::EndElement => consumer.end(xml),
            TokenType::Characters => consumer.characters(xml),
            TokenType::EntityReference => consumer.entity(xml),
            _ => {}
        }
    }
    ReadEnd::Done
}

/// The paragraphs of an Office Open XML or OpenDocument part: a stack of open paragraphs (a text
/// box or a footnote inside one nests), the text pieces by dialect.
struct ParagraphConsumer<'a, 'b> {
    dialect: Dialect,
    out: &'a mut Paragraphs<'b>,
    open: Vec<String>,
}

impl ParagraphConsumer<'_, '_> {
    fn note_picture(&mut self, xml: &Reader) {
        if !self.out.collect_pictures || self.out.pictures.len() >= MAX_PICTURE_REFS {
            return;
        }
        let r = picture_ref(xml, self.dialect);
        if !r.is_empty() {
            self.out.pictures.push((self.out.list.len(), r));
        }
    }

    fn office_start(&mut self, xml: &mut Reader, space: &str, texts: &[(&str, &str)]) {
        if !in_namespace(xml, space) {
            return;
        }
        let name = xml.name();
        if eq_ascii(name, "p") {
            self.open.push(String::new());
        } else if eq_ascii(name, "t") {
            let text = text_string(&xml.read_element_text(ReadElementText::SkipChildElements));
            self.append(&text);
        } else if let Some(text) = text_of(texts, name) {
            self.append(text);
        }
    }

    fn is_odf_paragraph(name: &[u16]) -> bool {
        eq_ascii(name, "p") || eq_ascii(name, "h")
    }

    fn skips_odf(name: &[u16], text_space: bool) -> bool {
        const OUTSIDE: [&str; 3] = ["creator", "date", "date-string"];
        const INSIDE: [&str; 2] = ["tracked-changes", "note-citation"];
        if text_space {
            INSIDE.iter().any(|&k| eq_ascii(name, k))
        } else {
            OUTSIDE.iter().any(|&k| eq_ascii(name, k))
        }
    }

    fn open_document_start(&mut self, xml: &mut Reader) {
        let text_space = in_namespace(xml, "opendocument:xmlns:text");
        if Self::skips_odf(xml.name(), text_space) {
            xml.skip_current_element();
            return;
        }
        if !text_space {
            return;
        }
        if Self::is_odf_paragraph(xml.name()) {
            self.open.push(String::new());
        } else if eq_ascii(xml.name(), "s") {
            let count = string_to_i32(&attribute(xml, "c"))
                .map_or(1, |n| n.clamp(1, MAX_ODF_SPACES)) as usize;
            self.append(&" ".repeat(count));
        } else if let Some(text) = text_of(&ODF_TEXTS, xml.name()) {
            self.append(text);
        }
    }

    fn ends_paragraph(&self, xml: &Reader) -> bool {
        let name = xml.name();
        if self.dialect == Dialect::OpenDocument {
            return in_namespace(xml, "opendocument:xmlns:text") && Self::is_odf_paragraph(name);
        }
        let space = if self.dialect == Dialect::Word {
            "wordprocessingml"
        } else {
            "drawingml"
        };
        eq_ascii(name, "p") && in_namespace(xml, space)
    }

    fn append(&mut self, text: &str) {
        if let Some(last) = self.open.last_mut() {
            last.push_str(text);
        } else {
            self.out.add(text); // (text outside any paragraph: its own)
        }
    }
}

impl TokenConsumer for ParagraphConsumer<'_, '_> {
    fn full(&self) -> bool {
        self.out.full()
    }

    fn start(&mut self, xml: &mut Reader) {
        if in_namespace(xml, "markup-compatibility") && eq_ascii(xml.name(), "Fallback") {
            xml.skip_current_element(); // (the same text again, for programs that lack the first)
            return;
        }
        self.note_picture(xml);
        match self.dialect {
            Dialect::Word => self.office_start(xml, "wordprocessingml", &WORD_TEXTS),
            Dialect::Slide => self.office_start(xml, "drawingml", &SLIDE_TEXTS),
            Dialect::OpenDocument => self.open_document_start(xml),
        }
    }

    fn end(&mut self, xml: &Reader) {
        if self.ends_paragraph(xml)
            && let Some(text) = self.open.pop()
        {
            self.out.add(&text);
        }
        if self.dialect == Dialect::OpenDocument && ends_part(xml, self.out) {
            self.out.breaks.push(self.out.list.len());
        }
    }

    fn characters(&mut self, xml: &Reader) {
        // Only the OpenDocument text is loose in its paragraphs; the others' is in w:t / a:t.
        if self.dialect == Dialect::OpenDocument
            && let Some(last) = self.open.last_mut()
        {
            last.push_str(&text_string(xml.text()));
        }
    }

    fn entity(&mut self, _xml: &Reader) {}
}

/// The paragraphs of an Office Open XML or OpenDocument part. False: stopped by `cancelled`.
fn read_paragraphs(
    data: &[u8],
    dialect: Dialect,
    out: &mut Paragraphs<'_>,
    cancelled: &mut dyn FnMut() -> bool,
) -> bool {
    let mut xml = configure_xml(data);
    let mut consumer = ParagraphConsumer {
        dialect,
        out,
        open: Vec::new(),
    };
    let ended = read_tokens(&mut xml, &mut consumer, cancelled);
    // A cut part: the paragraphs still open keep the text they have.
    while ended == ReadEnd::Done && !consumer.out.full() {
        let Some(text) = consumer.open.pop() else {
            break;
        };
        consumer.out.add(&text);
    }
    ended != ReadEnd::Cancelled
}

// ---- Relationships and the EPUB package --------------------------------------------------------

/// The part `target` names from the part `base` (a path in the archive): `"/x"` from the root,
/// others relative to `base`'s folder; a fragment or a query dropped, percent-decoding undone.
fn resolve_target(base: &str, target: &str) -> String {
    let mut cut = target;
    for mark in ['#', '?'] {
        if let Some(at) = cut.find(mark) {
            cut = &cut[..at];
        }
    }
    let decoded = percent_decoded(cut);
    if let Some(rest) = decoded.strip_prefix('/') {
        return rest.to_owned();
    }
    match base.rfind('/') {
        Some(slash) => format!("{}{decoded}", &base[..=slash]),
        None => decoded,
    }
}

struct Relationship {
    id: String,
    kind: String,
    target: String,
    /// `TargetMode="External"`: a link outside the archive.
    external: bool,
}

fn read_relationships(data: &[u8]) -> Vec<Relationship> {
    let mut out = Vec::new();
    let mut xml = configure_xml(data);
    while !xml.at_end() && out.len() < 5000 {
        let tok = xml.read_next();
        if tok == TokenType::Dtd && xml.has_entity_declarations() {
            break;
        }
        if tok == TokenType::StartElement && eq_ascii(xml.name(), "Relationship") {
            out.push(Relationship {
                id: attribute(&xml, "Id"),
                kind: attribute(&xml, "Type"),
                target: attribute(&xml, "Target"),
                external: eq_ignoring_case(&attribute(&xml, "TargetMode"), "External"),
            });
        }
    }
    out
}

/// The part of a relationships file next to `part` (`"ppt/presentation.xml"` →
/// `"ppt/_rels/presentation.xml.rels"`).
fn relationships_of(part: &str) -> String {
    match part.rfind('/') {
        Some(slash) => format!("{}_rels/{}.rels", &part[..=slash], &part[slash + 1..]),
        None => format!("_rels/{part}.rels"),
    }
}

// ---- The formats --------------------------------------------------------------------------------

struct Context<'a, 'b, D: Read + Seek> {
    archive: Archive<'a, D>,
    limits: DocumentLimits,
    cancelled: &'b mut dyn FnMut() -> bool,
    budget: TextBudget,
    cancelled_now: bool,
    locked: bool,
}

/// The entry a picture reference of the part `part` names (`""` none: outside the archive, no
/// picture OCR reads, an unknown id): OpenDocument's a path from the part, the others' a
/// relationship id.
fn picture_entry(part: &str, r: &str, dialect: Dialect, rels: &[Relationship]) -> String {
    let target = if dialect == Dialect::OpenDocument {
        if r.contains(':') {
            String::new() // (a scheme: outside the archive)
        } else {
            resolve_target(part, r)
        }
    } else if let Some(rel) = rels.iter().find(|rel| rel.id == r && !rel.external) {
        resolve_target(part, &rel.target)
    } else {
        String::new()
    };
    let normalized = normalize_entry_name(&target);
    if is_picture_name(&normalized) {
        normalized
    } else {
        String::new()
    }
}

/// The pictures `out` noted from `from` on in the part `part`: their entries, the others dropped.
fn resolve_pictures<D: Read + Seek>(
    archive: &mut Archive<'_, D>,
    part: &str,
    dialect: Dialect,
    out: &mut Paragraphs<'_>,
    from: usize,
) {
    if out.pictures.len() <= from {
        return;
    }
    let rels = if dialect != Dialect::OpenDocument {
        match archive.read(&relationships_of(part)) {
            Part::Ok(data) => read_relationships(&data),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let mut kept = out.pictures[..from].to_vec();
    for (paragraph, raw_ref) in &out.pictures[from..] {
        let entry = picture_entry(part, raw_ref, dialect, &rels);
        if !entry.is_empty() {
            kept.push((*paragraph, entry));
        }
    }
    out.pictures = kept;
}

/// A part's paragraphs (an unreadable part: none) and, when `out` collects them, its pictures.
fn read_part<D: Read + Seek>(
    archive: &mut Archive<'_, D>,
    cancelled: &mut dyn FnMut() -> bool,
    cancelled_now: &mut bool,
    name: &str,
    dialect: Dialect,
    out: &mut Paragraphs<'_>,
) -> PartStatus {
    let data = match archive.read(name) {
        Part::Ok(data) => data,
        Part::Missing => return PartStatus::Missing,
        Part::Locked => return PartStatus::Locked,
        Part::Refused => return PartStatus::Refused,
    };
    let pictures = out.pictures.len();
    if !read_paragraphs(&data, dialect, out, cancelled) {
        *cancelled_now = true;
    }
    resolve_pictures(archive, name, dialect, out, pictures);
    PartStatus::Ok
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PartStatus {
    Ok,
    Missing,
    Locked,
    Refused,
}

/// `parts` read after each other into `paragraphs` (until cancelled or full).
fn read_parts<D: Read + Seek>(
    archive: &mut Archive<'_, D>,
    cancelled: &mut dyn FnMut() -> bool,
    cancelled_now: &mut bool,
    parts: &[String],
    paragraphs: &mut Paragraphs<'_>,
) {
    for part in parts {
        if *cancelled_now || paragraphs.full() {
            return;
        }
        read_part(
            archive,
            cancelled,
            cancelled_now,
            part,
            Dialect::Word,
            paragraphs,
        );
    }
}

/// The comments, headers and footers `main`'s relationships name, in that order, each once (a
/// header several sections use is one part).
fn word_side_parts<D: Read + Seek>(archive: &mut Archive<'_, D>, main: &str) -> Vec<String> {
    let Part::Ok(rels) = archive.read(&relationships_of(main)) else {
        return Vec::new();
    };
    let all = read_relationships(&rels);
    let mut out = Vec::new();
    for kind in ["/comments", "/header", "/footer"] {
        for r in &all {
            let target = resolve_target(main, &r.target);
            if r.kind.ends_with(kind) && !r.target.is_empty() && !out.contains(&target) {
                out.push(target);
            }
        }
    }
    out
}

/// The office document `_rels/.rels` names (its `officeDocument` relationship), else `fallback`.
fn office_document<D: Read + Seek>(archive: &mut Archive<'_, D>, fallback: &str) -> String {
    let Part::Ok(rels) = archive.read("_rels/.rels") else {
        return fallback.to_owned();
    };
    for r in read_relationships(&rels) {
        if r.kind.ends_with("/officeDocument") && !r.target.is_empty() {
            return resolve_target("", &r.target);
        }
    }
    fallback.to_owned()
}

fn read_word<D: Read + Seek>(c: &mut Context<'_, '_, D>) -> DocumentText {
    let mut result = DocumentText::default();
    let main = office_document(&mut c.archive, "word/document.xml");
    let mut paragraphs = Paragraphs::new(&mut c.budget);
    paragraphs.collect_pictures = true;
    let status = read_part(
        &mut c.archive,
        c.cancelled,
        &mut c.cancelled_now,
        &main,
        Dialect::Word,
        &mut paragraphs,
    );
    paragraphs.collect_pictures = false;
    if status == PartStatus::Locked {
        c.locked = true;
    }
    if status != PartStatus::Ok {
        return result; // (unreadable)
    }
    result.status = DocumentStatus::Ok;
    // The footnotes and endnotes after the text (the parts a main part's relationships name: in
    // Word's own layout they are next to it).
    let folder = match main.rfind('/') {
        Some(slash) => &main[..=slash],
        None => "",
    };
    let mut side = vec![
        format!("{folder}footnotes.xml"),
        format!("{folder}endnotes.xml"),
    ];
    side.extend(word_side_parts(&mut c.archive, &main));
    read_parts(
        &mut c.archive,
        c.cancelled,
        &mut c.cancelled_now,
        &side,
        &mut paragraphs,
    );
    let pages = paginated(&paragraphs.list, c.limits.part_chars, 0);
    result.pages = pages.pages;
    place_pictures(
        &mut result,
        &paragraphs,
        &pages.starts,
        0,
        c.limits.max_pictures,
    );
    result
}

/// The speaker notes of `slide` (its relationship of type `…/notesSlide`), `""` none.
fn speaker_notes<D: Read + Seek>(c: &mut Context<'_, '_, D>, slide: &str) -> String {
    let Part::Ok(rels) = c.archive.read(&relationships_of(slide)) else {
        return String::new();
    };
    for r in read_relationships(&rels) {
        if !r.kind.ends_with("/notesSlide") {
            continue;
        }
        let target = resolve_target(slide, &r.target);
        let mut notes = Paragraphs::new(&mut c.budget);
        read_part(
            &mut c.archive,
            c.cancelled,
            &mut c.cancelled_now,
            &target,
            Dialect::Slide,
            &mut notes,
        );
        return notes.list.join("\n");
    }
    String::new()
}

/// The relationships of `part` by id: their targets resolved (`None`: unreadable).
fn relationship_targets<D: Read + Seek>(
    archive: &mut Archive<'_, D>,
    part: &str,
) -> Option<HashMap<String, String>> {
    let Part::Ok(rels) = archive.read(&relationships_of(part)) else {
        return None;
    };
    let mut targets = HashMap::new();
    for r in read_relationships(&rels) {
        targets.insert(r.id, resolve_target(part, &r.target));
    }
    Some(targets)
}

/// The parts `list` names in its order: its `element`s' relationship ids through the list's own
/// relationships (empty: the list or its relationships unreadable).
fn listed_parts<D: Read + Seek>(
    archive: &mut Archive<'_, D>,
    list: &str,
    element: &str,
) -> Vec<String> {
    let mut parts = Vec::new();
    let targets = relationship_targets(archive, list);
    let Part::Ok(data) = archive.read(list) else {
        return parts;
    };
    let Some(targets) = targets else {
        return parts;
    };
    let mut xml = configure_xml(&data);
    while parts.len() < MAX_PAGES {
        let Some(token) = next_token(&mut xml) else {
            break;
        };
        if token != Token::Start || !eq_ascii(xml.name(), element) {
            continue;
        }
        let id = attribute_in(&xml, "id", "relationships");
        if let Some(target) = targets.get(&id)
            && !target.is_empty()
            && !parts.contains(target)
        {
            parts.push(target.clone());
        }
    }
    parts
}

/// The archive's parts whose names match `prefix + digits + suffix`, sorted by that number.
fn parts_by_number<D: Read + Seek>(
    archive: &Archive<'_, D>,
    prefix: &str,
    suffix: &str,
) -> Vec<String> {
    let mut numbered: Vec<(i32, String)> = Vec::new();
    for name in archive.names() {
        if let Some(mid) = name
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
            && !mid.is_empty()
            && mid.bytes().all(|b| b.is_ascii_digit())
        {
            numbered.push((string_to_i32(mid).unwrap_or(0), name));
        }
    }
    numbered.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| utf16_cmp(&a.1, &b.1)));
    numbered.into_iter().map(|(_, name)| name).collect()
}

/// A slide's page onto `result`: its paragraphs, then (after a blank line) its speaker notes; its
/// pictures.
fn add_slide_page<D: Read + Seek>(
    c: &mut Context<'_, '_, D>,
    slide: &str,
    result: &mut DocumentText,
) {
    let (mut page, pictures) = {
        let mut paragraphs = Paragraphs::new(&mut c.budget);
        paragraphs.collect_pictures = true;
        if read_part(
            &mut c.archive,
            c.cancelled,
            &mut c.cancelled_now,
            slide,
            Dialect::Slide,
            &mut paragraphs,
        ) == PartStatus::Locked
        {
            c.locked = true;
        }
        (paragraphs.list.join("\n"), paragraphs.pictures)
    };
    let notes = speaker_notes(c, slide);
    if !notes.is_empty() {
        page.push_str("\n\n");
        page.push_str(&notes);
    }
    result.pages.push(page);
    let first_page = result.pages.len() - 1;
    let mut pic_holder = Paragraphs::new(&mut c.budget);
    pic_holder.pictures = pictures;
    place_pictures(result, &pic_holder, &[], first_page, c.limits.max_pictures);
}

fn read_slides<D: Read + Seek>(c: &mut Context<'_, '_, D>) -> DocumentText {
    let mut result = DocumentText::default();
    let presentation = office_document(&mut c.archive, "ppt/presentation.xml");
    let mut slides = listed_parts(&mut c.archive, &presentation, "sldId");
    // No (readable) list: the slide files in the order of their numbers.
    if slides.is_empty() {
        slides = parts_by_number(&c.archive, "ppt/slides/slide", ".xml");
    }
    if slides.is_empty() && !c.archive.contains(&presentation) {
        return result; // (no presentation at all)
    }
    result.status = DocumentStatus::Ok;
    for part in &slides {
        if c.cancelled_now || result.pages.len() >= MAX_PAGES {
            break;
        }
        add_slide_page(c, part, &mut result);
    }
    result
}

/// The shared strings of a workbook as they are read: each `si`'s text — its `t` elements, not
/// those of its phonetic runs (`rPh`).
struct SharedStrings {
    list: Vec<String>,
    current: String,
    phonetic: i32,
    in_text: bool,
}

impl SharedStrings {
    fn element(&mut self, name: &[u16], start: bool) {
        if eq_ascii(name, "si") {
            if start {
                self.current.clear();
            } else {
                self.list.push(std::mem::take(&mut self.current));
            }
        } else if eq_ascii(name, "rPh") {
            self.phonetic += if start { 1 } else { -1 };
        } else if eq_ascii(name, "t") {
            self.in_text = start;
        }
    }

    fn text(&mut self, t: &[u16]) {
        if self.in_text && self.phonetic == 0 {
            self.current.push_str(&text_string(t));
        }
    }
}

fn shared_strings<D: Read + Seek>(archive: &mut Archive<'_, D>) -> Vec<String> {
    let Part::Ok(data) = archive.read("xl/sharedStrings.xml") else {
        return Vec::new();
    };
    let mut xml = configure_xml(&data);
    let mut out = SharedStrings {
        list: Vec::new(),
        current: String::new(),
        phonetic: 0,
        in_text: false,
    };
    while out.list.len() < MAX_SHARED_STRINGS {
        let Some(token) = next_token(&mut xml) else {
            break;
        };
        if token == Token::Text {
            out.text(xml.text());
        } else if token != Token::Other {
            out.element(xml.name(), token == Token::Start);
        }
    }
    out.list
}

/// The sheet parts of a workbook in its order, else `xl/worksheets/sheetN.xml` by number.
fn sheet_parts<D: Read + Seek>(archive: &mut Archive<'_, D>) -> Vec<String> {
    let sheets = listed_parts(archive, "xl/workbook.xml", "sheet");
    if sheets.is_empty() {
        parts_by_number(archive, "xl/worksheets/sheet", ".xml")
    } else {
        sheets
    }
}

/// A sheet's cells as they are read: a line per row, its cells' texts by tabs — a shared string
/// (`t="s"`), an inline string (`t="inlineStr"`), else the value as written (a number, a formula's
/// cached result, a boolean, an error).
struct SheetRows<'a, 'b, 'c> {
    shared: &'a [String],
    out: &'b mut Paragraphs<'c>,
    cells: Vec<String>,
    cell_type: String,
    value: String,
    in_value: bool,
}

impl SheetRows<'_, '_, '_> {
    fn element(&mut self, name: &[u16], start: bool, xml: &Reader) {
        if eq_ascii(name, "row") && !start {
            let line = self.cells.join("\t");
            self.out.add(&line);
            self.cells.clear();
        } else if eq_ascii(name, "c") {
            if start {
                self.cell_type = attribute(xml, "t");
                self.value.clear();
            } else {
                self.cell_ends();
            }
        } else if eq_ascii(name, "v") || (eq_ascii(name, "t") && self.cell_type == "inlineStr") {
            self.in_value = start;
        }
    }

    fn cell_ends(&mut self) {
        let raw = if self.cell_type == "s" {
            let idx = string_to_i32(self.value.trim()).unwrap_or(0);
            usize::try_from(idx)
                .ok()
                .and_then(|i| self.shared.get(i))
                .map_or("", String::as_str)
        } else {
            self.value.as_str()
        };
        let text = raw.trim();
        if !text.is_empty() {
            self.cells.push(text.to_owned());
        }
    }
}

fn read_sheet(data: &[u8], shared: &[String], out: &mut Paragraphs<'_>) {
    let mut xml = configure_xml(data);
    let mut rows = SheetRows {
        shared,
        out,
        cells: Vec::new(),
        cell_type: String::new(),
        value: String::new(),
        in_value: false,
    };
    while !rows.out.full() {
        let Some(token) = next_token(&mut xml) else {
            break;
        };
        if token == Token::Text && rows.in_value {
            rows.value.push_str(&text_string(xml.text()));
        } else if matches!(token, Token::Start | Token::End) {
            rows.element(xml.name(), token == Token::Start, &xml);
        }
    }
}

fn read_workbook<D: Read + Seek>(c: &mut Context<'_, '_, D>) -> DocumentText {
    let mut result = DocumentText::default();
    let sheets = sheet_parts(&mut c.archive);
    if sheets.is_empty() {
        return result;
    }
    let shared = shared_strings(&mut c.archive);
    result.status = DocumentStatus::Ok;
    for sheet in &sheets {
        if c.cancelled_now || result.pages.len() >= MAX_PAGES {
            break;
        }
        if (c.cancelled)() {
            c.cancelled_now = true;
            break;
        }
        let mut rows = Paragraphs::new(&mut c.budget);
        if let Part::Ok(data) = c.archive.read(sheet) {
            read_sheet(&data, &shared, &mut rows);
        }
        result.pages.push(rows.list.join("\n"));
    }
    result
}

/// `paragraphs` cut at `breaks` (each part's own pages, an empty part none), else as one text.
fn paginate_parts(paragraphs: &[String], breaks: &[usize], target: usize) -> Pages {
    let mut out = Pages {
        pages: Vec::new(),
        starts: Vec::new(),
    };
    let mut from = 0usize;
    let total = paragraphs.len();
    for &end in breaks.iter().chain(std::iter::once(&total)) {
        let end = end.clamp(from, paragraphs.len());
        let part = paginated(&paragraphs[from..end], target, from);
        out.pages.extend(part.pages);
        out.starts.extend(part.starts);
        from = end;
    }
    out
}

fn read_open_document_parts<D: Read + Seek>(
    c: &mut Context<'_, '_, D>,
    page_per_part: bool,
) -> DocumentText {
    let mut result = DocumentText::default();
    if let Part::Ok(manifest) = c.archive.read("META-INF/manifest.xml")
        && manifest
            .windows(b"encryption-data".len())
            .any(|w| w == b"encryption-data")
    {
        c.locked = true; // (encrypted parts: their bytes would be no XML)
        return result;
    }
    let mut paragraphs = Paragraphs::new(&mut c.budget);
    paragraphs.page_per_part = page_per_part;
    paragraphs.collect_pictures = true;
    let status = read_part(
        &mut c.archive,
        c.cancelled,
        &mut c.cancelled_now,
        "content.xml",
        Dialect::OpenDocument,
        &mut paragraphs,
    );
    paragraphs.collect_pictures = false;
    if status == PartStatus::Locked {
        c.locked = true;
    }
    if status != PartStatus::Ok {
        return result;
    }
    result.status = DocumentStatus::Ok;
    // The master pages' headers and footers (their only paragraphs in styles.xml), after the text.
    if !c.cancelled_now && !paragraphs.full() {
        read_part(
            &mut c.archive,
            c.cancelled,
            &mut c.cancelled_now,
            "styles.xml",
            Dialect::OpenDocument,
            &mut paragraphs,
        );
    }
    let pages = paginate_parts(&paragraphs.list, &paragraphs.breaks, c.limits.part_chars);
    result.pages = pages.pages;
    place_pictures(
        &mut result,
        &paragraphs,
        &pages.starts,
        0,
        c.limits.max_pictures,
    );
    result
}

/// XHTML elements that end a paragraph (before and after them).
fn is_block(name: &[u16]) -> bool {
    const BLOCKS: [&str; 37] = [
        "p",
        "div",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "li",
        "ul",
        "ol",
        "dl",
        "dt",
        "dd",
        "tr",
        "td",
        "th",
        "table",
        "caption",
        "blockquote",
        "section",
        "article",
        "aside",
        "header",
        "footer",
        "nav",
        "pre",
        "hr",
        "br",
        "figure",
        "figcaption",
        "address",
        "body",
        "title",
        "main",
        "details",
        "summary",
    ];
    BLOCKS.iter().any(|&b| eq_ascii(name, b))
}

/// XHTML elements whose text is no part of the book's (and SVG's: a picture's).
fn is_skipped_xhtml(name: &[u16]) -> bool {
    const SKIPPED: [&str; 7] = [
        "script", "style", "head", "svg", "rp", "noscript", "template",
    ];
    SKIPPED.iter().any(|&s| eq_ascii(name, s))
}

/// The body's text of an XHTML part, a paragraph at every block element; its pictures (`img src`).
struct XhtmlConsumer<'a, 'b> {
    out: &'a mut Paragraphs<'b>,
    current: String,
}

impl XhtmlConsumer<'_, '_> {
    fn flush(&mut self) {
        if self.current.is_empty() {
            return;
        }
        let s = simplified(&self.current);
        self.out.add(&s);
        self.current.clear();
    }
}

impl TokenConsumer for XhtmlConsumer<'_, '_> {
    fn full(&self) -> bool {
        self.out.full()
    }

    fn start(&mut self, xml: &mut Reader) {
        let name = xml.name();
        if is_skipped_xhtml(name) {
            xml.skip_current_element();
            return;
        }
        if is_block(name) {
            self.flush();
        }
        if eq_ascii(name, "img")
            && self.out.collect_pictures
            && self.out.pictures.len() < MAX_PICTURE_REFS
        {
            self.out
                .pictures
                .push((self.out.list.len(), attribute(xml, "src")));
        }
    }

    fn end(&mut self, xml: &Reader) {
        if is_block(xml.name()) {
            self.flush();
        }
    }

    fn characters(&mut self, xml: &Reader) {
        self.current.push_str(&text_string(xml.text()));
    }

    fn entity(&mut self, xml: &Reader) {
        self.current.push_str(html_entity(xml.name()));
    }
}

fn read_xhtml(data: &[u8], out: &mut Paragraphs<'_>, cancelled: &mut dyn FnMut() -> bool) -> bool {
    let mut xml = configure_xml(data);
    let mut consumer = XhtmlConsumer {
        out,
        current: String::new(),
    };
    let ended = read_tokens(&mut xml, &mut consumer, cancelled);
    if ended == ReadEnd::Done {
        consumer.flush();
    }
    ended != ReadEnd::Cancelled
}

/// The package (OPF) `META-INF/container.xml` names (`""` none).
fn epub_package<D: Read + Seek>(archive: &mut Archive<'_, D>) -> String {
    let Part::Ok(bytes) = archive.read("META-INF/container.xml") else {
        return String::new();
    };
    let mut xml = configure_xml(&bytes);
    while let Some(token) = next_token(&mut xml) {
        if token == Token::Start && eq_ascii(xml.name(), "rootfile") {
            return resolve_target("", &attribute(&xml, "full-path"));
        }
    }
    String::new()
}

struct EpubItem {
    href: String,
    media_type: String,
}

impl EpubItem {
    fn is_text(&self) -> bool {
        self.media_type.is_empty()
            || self.media_type.contains("html")
            || self.media_type.contains("dtbook")
    }
}

fn spine_files(
    package: &str,
    manifest: &HashMap<String, EpubItem>,
    spine: &[String],
) -> Vec<String> {
    let mut files = Vec::new();
    for id in spine {
        let Some(item) = manifest.get(id) else {
            continue;
        };
        let file = if item.href.is_empty() {
            String::new()
        } else {
            resolve_target(package, &item.href)
        };
        if item.is_text() && !file.is_empty() && !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

/// The package's text files in its spine's order (empty: unreadable).
fn epub_spine<D: Read + Seek>(archive: &mut Archive<'_, D>, package: &str) -> Vec<String> {
    if package.is_empty() {
        return Vec::new();
    }
    let Part::Ok(bytes) = archive.read(package) else {
        return Vec::new();
    };
    let mut manifest: HashMap<String, EpubItem> = HashMap::new();
    let mut spine: Vec<String> = Vec::new();
    let mut xml = configure_xml(&bytes);
    while manifest.len() < 100_000 && spine.len() < 100_000 {
        let Some(token) = next_token(&mut xml) else {
            break;
        };
        if token != Token::Start {
            continue;
        }
        if eq_ascii(xml.name(), "item") {
            manifest.insert(
                attribute(&xml, "id"),
                EpubItem {
                    href: attribute(&xml, "href"),
                    media_type: attribute(&xml, "media-type"),
                },
            );
        } else if eq_ascii(xml.name(), "itemref") {
            spine.push(attribute(&xml, "idref"));
        }
    }
    spine_files(package, &manifest, &spine)
}

/// Without a readable package: every XHTML file by its name.
fn epub_files_by_name<D: Read + Seek>(archive: &Archive<'_, D>) -> Vec<String> {
    let mut files: Vec<String> = archive
        .names()
        .into_iter()
        .filter(|name| {
            ends_with_ignoring_case(name, ".xhtml")
                || ends_with_ignoring_case(name, ".html")
                || ends_with_ignoring_case(name, ".htm")
        })
        .collect();
    files.sort_by(|a, b| utf16_cmp(a, b));
    files
}

/// One XHTML file's pages (one over `epub_unit_chars` is cut) and pictures onto `result`.
fn read_epub_file<D: Read + Seek>(
    c: &mut Context<'_, '_, D>,
    file: &str,
    result: &mut DocumentText,
) {
    let data = match c.archive.read(file) {
        Part::Ok(data) => data,
        Part::Locked => {
            c.locked = true;
            return;
        }
        Part::Missing | Part::Refused => return, // (a part missing or refused: the rest is read)
    };
    let mut paragraphs = Paragraphs::new(&mut c.budget);
    paragraphs.collect_pictures = true;
    if !read_xhtml(&data, &mut paragraphs, c.cancelled) {
        c.cancelled_now = true;
    }
    if paragraphs.list.is_empty() {
        return; // (a cover, a title page of pictures: no page for it)
    }
    // (img's src: a path from the file, as OpenDocument's references are.)
    resolve_pictures(
        &mut c.archive,
        file,
        Dialect::OpenDocument,
        &mut paragraphs,
        0,
    );
    let first = result.pages.len();
    let pages = paginated(&paragraphs.list, c.limits.epub_unit_chars, 0);
    result.pages.extend(pages.pages);
    place_pictures(
        result,
        &paragraphs,
        &pages.starts,
        first,
        c.limits.max_pictures,
    );
}

fn read_epub<D: Read + Seek>(c: &mut Context<'_, '_, D>) -> DocumentText {
    let mut result = DocumentText::default();
    let package = epub_package(&mut c.archive);
    let mut files = epub_spine(&mut c.archive, &package);
    if files.is_empty() {
        if package.is_empty() && !c.archive.contains("mimetype") {
            return result; // (no EPUB at all)
        }
        files = epub_files_by_name(&c.archive);
    }
    result.status = DocumentStatus::Ok;
    for file in &files {
        if c.cancelled_now || c.budget.exhausted() || result.pages.len() >= MAX_PAGES {
            break;
        }
        read_epub_file(c, file, &mut result);
    }
    result
}

// ---- Public entry points (called from formats.rs) ----------------------------------------------

pub(crate) fn extract_zip_document<D: Read + Seek>(
    device: &mut D,
    size: u64,
    format: DocumentFormat,
    limits: &DocumentLimits,
    cancelled: &mut dyn FnMut() -> bool,
) -> Option<DocumentText> {
    let Some(archive) = Archive::open(device, size, limits) else {
        return Some(DocumentText::default());
    };
    let mut context = Context {
        archive,
        limits: *limits,
        cancelled,
        budget: TextBudget::new(limits.max_text_chars),
        cancelled_now: false,
        locked: false,
    };
    let mut result = match format {
        DocumentFormat::Docx => read_word(&mut context),
        DocumentFormat::Pptx => read_slides(&mut context),
        DocumentFormat::Xlsx => read_workbook(&mut context),
        DocumentFormat::Odt => read_open_document_parts(&mut context, false),
        DocumentFormat::Ods | DocumentFormat::Odp => read_open_document_parts(&mut context, true),
        DocumentFormat::Epub => read_epub(&mut context),
        DocumentFormat::Rtf | DocumentFormat::Doc | DocumentFormat::Ppt => DocumentText::default(),
    };
    if context.cancelled_now || (context.cancelled)() {
        return None;
    }
    if context.locked && result.status != DocumentStatus::Ok {
        result.status = DocumentStatus::Locked;
    }
    result.truncated = context.budget.truncated || context.archive.budget_spent();
    Some(result)
}

/// The bytes of the picture `entry` (`DocumentText::pictures`) of the document read from `device`,
/// within `limits` as the text (`max_part_bytes`, the "zip bomb" checks); `None` for an entry that
/// is missing, refused or no picture's name, or a file that is no such archive.
pub fn read_document_picture<D: Read + Seek>(
    device: &mut D,
    entry: &str,
    limits: &DocumentLimits,
) -> Option<Vec<u8>> {
    if !is_picture_name(entry) {
        return None;
    }
    let position = device.stream_position().ok()?;
    let size = device.seek(SeekFrom::End(0)).ok()?;
    device.seek(SeekFrom::Start(position)).ok()?;
    if size > limits.max_file_bytes {
        return None;
    }
    let mut archive = Archive::open(device, size, limits)?;
    match archive.read(entry) {
        Part::Ok(bytes) => Some(bytes),
        _ => None,
    }
}
