//! The text of the old binary Office files (`officebinary_p.h`): Word 97–2003 (DOC: the FIB, the
//! piece table, paragraphs at their marks, fields' codes left out) and PowerPoint 97–2003 (PPT:
//! the current user, the last edit, the persist directory, the slide list; a slide's text atoms,
//! then its notes'), both compound files. Texts are counted in UTF-16 units, as the C++ does.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};

use brulion_text::{TextEncoding, decode_text_as};

use crate::compound::CompoundFile;
use crate::formats::DocumentStatus;
use crate::record::MAX_PAGES;
use crate::rtf::{string16, trimmed16};

/// What a binary file gave: DOC paragraphs, or PPT a slide each.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BinaryText {
    pub status: DocumentStatus,
    pub parts: Vec<String>,
    pub truncated: bool,
}

fn le16(d: &[u8], at: i64) -> u16 {
    if at < 0 || at + 2 > d.len() as i64 {
        return 0;
    }
    let a = at as usize;
    u16::from_le_bytes([d[a], d[a + 1]])
}

fn le32(d: &[u8], at: i64) -> u32 {
    if at < 0 || at + 4 > d.len() as i64 {
        return 0;
    }
    let a = at as usize;
    u32::from_le_bytes([d[a], d[a + 1], d[a + 2], d[a + 3]])
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Paragraphs under the limit of characters.
struct Collected {
    parts: Vec<Vec<u16>>,
    left: i64,
    truncated: bool,
}

impl Collected {
    fn add(&mut self, text: &[u16]) {
        let mut t = trimmed16(text).to_vec();
        if t.is_empty() || self.left <= 0 {
            return;
        }
        if t.len() as i64 > self.left {
            t.truncate(self.left as usize);
            self.truncated = true;
        }
        self.left -= t.len() as i64 + 1;
        self.parts.push(t);
    }
}

// ---- Word -----------------------------------------------------------------------------------

const WORD_IDENT: u16 = 0xA5EC;
const WORD97_FIB: u16 = 0xC1;
const FLAG_WHICH_TABLE: u16 = 0x0200;
const FLAG_ENCRYPTED: u16 = 0x0100;
const FLAG_OBFUSCATED: u16 = 0x8000;
const MAX_PIECES: u32 = 1_000_000;

struct WordFib {
    encrypted: bool,
    table: &'static str,
    characters: i64,
    clx_at: u32,
    clx_size: u32,
}

fn word_fib(word: &[u8]) -> Option<WordFib> {
    if le16(word, 0) != WORD_IDENT || le16(word, 2) < WORD97_FIB {
        return None;
    }
    let flags = le16(word, 10);
    let rg_lw = 34 + i64::from(le16(word, 32)) * 2 + 2;
    let mut characters = 0i64;
    let mut at = 12;
    while at <= 40 {
        characters += i64::from((le32(word, rg_lw + at) as i32).max(0));
        at += 4;
    }
    let rg_fc_lcb = rg_lw + i64::from(le16(word, rg_lw - 2)) * 4 + 2;
    Some(WordFib {
        encrypted: flags & (FLAG_ENCRYPTED | FLAG_OBFUSCATED) != 0,
        table: if flags & FLAG_WHICH_TABLE != 0 {
            "1Table"
        } else {
            "0Table"
        },
        characters,
        clx_at: le32(word, rg_fc_lcb + 33 * 8),
        clx_size: le32(word, rg_fc_lcb + 33 * 8 + 4),
    })
}

struct Piece {
    from: u32,
    to: u32,
    fc: u32,
    compressed: bool,
}

fn pieces(clx: &[u8]) -> Vec<Piece> {
    let mut at: i64 = 0;
    let n = clx.len() as i64;
    while at < n && clx[at as usize] == 1 {
        at += 3 + i64::from(le16(clx, at + 1));
    }
    if at >= n || clx[at as usize] != 2 {
        return Vec::new();
    }
    let size = le32(clx, at + 1);
    let plc = at + 5;
    if size < 4 || plc + i64::from(size) > n {
        return Vec::new();
    }
    let count = ((size - 4) / 12).min(MAX_PIECES);
    (0..count)
        .map(|i| {
            let i = i64::from(i);
            let fc = le32(clx, plc + (i64::from(count) + 1) * 4 + i * 8 + 2);
            let compressed = fc & 0x4000_0000 != 0;
            let raw = fc & 0x3FFF_FFFF;
            Piece {
                from: le32(clx, plc + i * 4),
                to: le32(clx, plc + (i + 1) * 4),
                fc: if compressed { raw / 2 } else { raw },
                compressed,
            }
        })
        .collect()
}

fn piece_text(word: &[u8], piece: &Piece, left: i64) -> Vec<u16> {
    let count = (i64::from(piece.to) - i64::from(piece.from)).min(left);
    if count <= 0 || piece.fc as usize >= word.len() {
        return Vec::new();
    }
    let bytes =
        (count * if piece.compressed { 1 } else { 2 }).min(word.len() as i64 - i64::from(piece.fc));
    let raw = &word[piece.fc as usize..(i64::from(piece.fc) + bytes) as usize];
    let encoding = if piece.compressed {
        TextEncoding::Windows1252
    } else {
        TextEncoding::Utf16Le
    };
    units(&decode_text_as(raw, encoding))
}

struct WordParagraphs {
    out: Collected,
    paragraph: Vec<u16>,
    fields: Vec<bool>,
    last: u16,
}

impl WordParagraphs {
    fn add(&mut self, text: &[u16]) {
        for &c in text {
            self.character(c);
        }
    }

    fn full(&self) -> bool {
        self.out.left <= 0
    }

    fn character(&mut self, c: u16) {
        let before = self.last;
        self.last = c;
        match c {
            0x13 => {
                self.fields.push(true);
                return;
            }
            0x14 => {
                if let Some(f) = self.fields.last_mut() {
                    *f = false;
                }
                return;
            }
            0x15 => {
                self.fields.pop();
                return;
            }
            _ => {}
        }
        if self.fields.contains(&true) {
            return;
        }
        if c == u16::from(b'\r') || c == 0x0C || (c == 0x07 && before == 0x07) {
            self.end_paragraph();
            return;
        }
        match c {
            0x07 => self.paragraph.push(u16::from(b'\t')),
            0x0B => self.paragraph.push(u16::from(b'\n')),
            0x1E => self.paragraph.push(u16::from(b'-')),
            0x09 => self.paragraph.push(0x09),
            c if c >= 0x20 && c != 0x1F => self.paragraph.push(c),
            _ => {}
        }
    }

    fn end_paragraph(&mut self) {
        let p = std::mem::take(&mut self.paragraph);
        self.out.add(&p);
    }
}

fn with_status(status: DocumentStatus) -> BinaryText {
    BinaryText {
        status,
        ..BinaryText::default()
    }
}

/// A DOC's paragraphs (`None`: `cancelled` said true).
pub fn read_word_binary<D: Read + Seek>(
    device: &mut D,
    max_part_bytes: u64,
    max_text_chars: usize,
    cancelled: &mut dyn FnMut() -> bool,
) -> Option<BinaryText> {
    let mut file = CompoundFile::new(device, max_part_bytes);
    let word = if file.open() {
        file.stream("WordDocument")
    } else {
        None
    };
    let fib = word.as_deref().and_then(word_fib);
    let fib = match fib {
        None => return Some(with_status(DocumentStatus::Unreadable)),
        Some(f) if f.encrypted => return Some(with_status(DocumentStatus::Locked)),
        Some(f) => f,
    };
    let word = word.unwrap_or_default();
    let Some(table) = file.stream(fib.table) else {
        return Some(with_status(DocumentStatus::Unreadable));
    };
    if u64::from(fib.clx_at) + u64::from(fib.clx_size) > table.len() as u64 {
        return Some(with_status(DocumentStatus::Unreadable));
    }
    let clx = &table[fib.clx_at as usize..(fib.clx_at + fib.clx_size) as usize];
    let mut paragraphs = WordParagraphs {
        out: Collected {
            parts: Vec::new(),
            left: max_text_chars as i64,
            truncated: false,
        },
        paragraph: Vec::new(),
        fields: Vec::new(),
        last: 0,
    };
    let mut left = fib.characters;
    for piece in pieces(clx) {
        if left <= 0 || paragraphs.full() {
            break;
        }
        if cancelled() {
            return None;
        }
        let text = piece_text(&word, &piece, left);
        paragraphs.add(&text);
        left -= i64::from(piece.to) - i64::from(piece.from);
    }
    let full = paragraphs.full();
    paragraphs.end_paragraph();
    Some(BinaryText {
        status: DocumentStatus::Ok,
        truncated: full || paragraphs.out.truncated,
        parts: paragraphs.out.parts.iter().map(|p| string16(p)).collect(),
    })
}

// ---- PowerPoint -----------------------------------------------------------------------------

const CURRENT_USER_TOKEN: u32 = 0xE391_C05F;
const ENCRYPTED_TOKEN: u32 = 0xF3D1_C4DF;
const USER_EDIT_ATOM: u16 = 0x0FF5;
const PERSIST_DIRECTORY_ATOM: u16 = 0x1772;
const DOCUMENT_CONTAINER: u16 = 0x03E8;
const SLIDE_LIST_WITH_TEXT: u16 = 0x0FF0;
const SLIDE_PERSIST_ATOM: u16 = 0x03F3;
const SLIDE_ATOM: u16 = 0x03EF;
const TEXT_CHARS_ATOM: u16 = 0x0FA0;
const TEXT_BYTES_ATOM: u16 = 0x0FA8;
const MAX_EDITS: usize = 1000;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy)]
struct PptRecord {
    version: u16,
    instance: u16,
    kind: u16,
    body: i64,
    end: i64,
}

fn record_at(s: &[u8], at: i64) -> Option<PptRecord> {
    if at < 0 || at + 8 > s.len() as i64 {
        return None;
    }
    let vi = le16(s, at);
    let r = PptRecord {
        version: vi & 0xF,
        instance: vi >> 4,
        kind: le16(s, at + 2),
        body: at + 8,
        end: at + 8 + i64::from(le32(s, at + 4)),
    };
    (r.end <= s.len() as i64).then_some(r)
}

fn children(s: &[u8], parent: &PptRecord) -> Vec<PptRecord> {
    let mut out = Vec::new();
    let mut at = parent.body;
    while at < parent.end {
        let Some(r) = record_at(s, at) else { break };
        if r.end > parent.end {
            break;
        }
        out.push(r);
        at = r.end;
    }
    out
}

fn text_of(s: &[u8], r: &PptRecord, depth: usize, out: &mut Vec<Vec<u16>>) {
    let body = &s[r.body as usize..r.end as usize];
    if r.kind == TEXT_CHARS_ATOM {
        out.push(units(&decode_text_as(body, TextEncoding::Utf16Le)));
    } else if r.kind == TEXT_BYTES_ATOM {
        out.push(body.iter().map(|&b| u16::from(b)).collect());
    } else if r.version == 0xF && depth < MAX_DEPTH {
        for child in children(s, r) {
            text_of(s, &child, depth + 1, out);
        }
    }
}

fn record_text(s: &[u8], at: i64) -> Vec<u16> {
    let Some(r) = record_at(s, at) else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    text_of(s, &r, 0, &mut parts);
    let mut text: Vec<u16> = parts.join(&u16::from(b'\n'));
    for u in &mut text {
        if *u == u16::from(b'\r') || *u == 0x0B {
            *u = u16::from(b'\n');
        }
    }
    trimmed16(&text).to_vec()
}

fn read_persist_atom(s: &[u8], at: i64, out: &mut HashMap<u32, u32>) {
    let Some(dir) = record_at(s, at) else { return };
    if dir.kind != PERSIST_DIRECTORY_ATOM {
        return;
    }
    let mut p = dir.body;
    while p + 4 <= dir.end {
        let head = le32(s, p);
        let first = head & 0xFFFFF;
        let count = head >> 20;
        let mut k = 0u32;
        while k < count && p + 8 + i64::from(k) * 4 <= dir.end {
            let v = le32(s, p + 4 + i64::from(k) * 4);
            out.entry(first + k).or_insert(v);
            k += 1;
        }
        p += 4 + i64::from(count) * 4;
    }
}

fn persist_directory(s: &[u8], mut edit: i64, document: &mut u32) -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    let mut seen = HashSet::new();
    let mut n = 0;
    while n < MAX_EDITS && edit > 0 && !seen.contains(&edit) {
        seen.insert(edit);
        let Some(user) = record_at(s, edit) else {
            break;
        };
        if user.kind != USER_EDIT_ATOM {
            break;
        }
        if n == 0 {
            *document = le32(s, user.body + 16);
        }
        read_persist_atom(s, i64::from(le32(s, user.body + 12)), &mut out);
        edit = i64::from(le32(s, user.body + 8));
        n += 1;
    }
    out
}

fn slide_list(s: &[u8], document: &PptRecord, instance: u16) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for list in children(s, document) {
        if list.kind != SLIDE_LIST_WITH_TEXT || list.instance != instance {
            continue;
        }
        for atom in children(s, &list) {
            if atom.kind == SLIDE_PERSIST_ATOM {
                out.push((le32(s, atom.body), le32(s, atom.body + 12)));
            }
        }
    }
    out
}

fn notes_id_of(s: &[u8], slide: i64) -> u32 {
    let Some(r) = record_at(s, slide) else {
        return 0;
    };
    children(s, &r)
        .iter()
        .find(|c| c.kind == SLIDE_ATOM)
        .map_or(0, |c| le32(s, c.body + 16))
}

/// A PPT's slides, a page each (`None`: `cancelled` said true).
pub fn read_power_point_binary<D: Read + Seek>(
    device: &mut D,
    max_part_bytes: u64,
    max_text_chars: usize,
    cancelled: &mut dyn FnMut() -> bool,
) -> Option<BinaryText> {
    let mut file = CompoundFile::new(device, max_part_bytes);
    let user = if file.open() {
        file.stream("Current User")
    } else {
        None
    };
    let s = if user.is_some() {
        file.stream("PowerPoint Document")
    } else {
        None
    };
    let token = match (&user, &s) {
        (Some(u), Some(_)) => le32(u, 12),
        _ => 0,
    };
    if token != CURRENT_USER_TOKEN {
        return Some(with_status(if token == ENCRYPTED_TOKEN {
            DocumentStatus::Locked
        } else {
            DocumentStatus::Unreadable
        }));
    }
    let (user, s) = (user.unwrap_or_default(), s.unwrap_or_default());
    let mut document_id = 0;
    let persist = persist_directory(&s, i64::from(le32(&user, 16)), &mut document_id);
    let at = |id: u32| i64::from(*persist.get(&id).unwrap_or(&u32::MAX));
    let Some(document) = record_at(&s, at(document_id)).filter(|d| d.kind == DOCUMENT_CONTAINER)
    else {
        return Some(with_status(DocumentStatus::Unreadable));
    };
    let mut notes: HashMap<u32, u32> = HashMap::new();
    for (persist_id, slide_id) in slide_list(&s, &document, 2) {
        notes.insert(slide_id, persist_id);
    }
    let mut result = with_status(DocumentStatus::Ok);
    let mut left = max_text_chars as i64;
    for (persist_id, _) in slide_list(&s, &document, 0) {
        if left <= 0 || result.parts.len() >= MAX_PAGES {
            break;
        }
        if cancelled() {
            return None;
        }
        let offset = at(persist_id);
        let text = record_text(&s, offset);
        let said = notes
            .get(&notes_id_of(&s, offset))
            .map_or(Vec::new(), |&n| record_text(&s, at(n)));
        let page: Vec<u16> = if text.is_empty() || said.is_empty() {
            [text, said].concat()
        } else {
            [text, units("\n\n"), said].concat()
        };
        let keep = page.len().min(left.max(0) as usize);
        result.parts.push(string16(&page[..keep]));
        result.truncated = result.truncated || page.len() as i64 > left;
        left -= page.len() as i64 + 1;
    }
    Some(result)
}
