//! The outline of a PDF (ISO 32000-1 §12.3.3): every entry visited once (a loop of /First, /Next
//! ends there), at most [`Limits::max_items`] entries and [`Limits::max_depth`] levels; where an
//! entry leads: /Dest or a /GoTo action's /D — an explicit destination (a page object or number,
//! /XYZ, /FitH, /FitBH, /FitR's top) or a name looked up in the catalog's /Dests or its /Names
//! /Dests tree; the page by its place in the /Pages tree, the top as a fraction of the page's
//! height (its /MediaBox, inherited) from the top; titles: UTF-16BE (with its BOM), UTF-8 (with its
//! BOM) or PDFDocEncoding.
//!
//! The walks of the /Pages tree, the outline and the name tree are loops over a stack, not
//! recursions: a hostile file cannot overflow the stack with a long chain.

use std::collections::{HashMap, HashSet};

use brulion_qt::from_utf8;

use crate::document::{Document, find};
use crate::object::{Object, get};
use crate::{Entry, Limits};

/// PDFDocEncoding's codes 0x80…0xA0 that are not Latin-1 (ISO 32000-1 Annex D), in their order.
const PDF_DOC_HIGH: [char; 33] = [
    '•', '†', '‡', '…', '—', '–', 'ƒ', '⁄', '‹', '›', '−', '‰', '„', '“', '”', '‘', '’', '‚', '™',
    'ﬁ', 'ﬂ', 'Ł', 'Œ', 'Š', 'Ÿ', 'Ž', 'ı', 'ł', 'œ', 'š', 'ž', '\u{FFFD}', '€',
];

fn pdf_doc_char(c: u8) -> char {
    match c {
        0x80..=0xA0 => PDF_DOC_HIGH[usize::from(c - 0x80)],
        c => char::from(c),
    }
}

/// UTF-16BE code units (a text string after its BOM), two bytes each; an odd last byte is
/// dropped; a lone surrogate is U+FFFD (a Rust string cannot hold one).
fn utf16be(bytes: &[u8]) -> String {
    char::decode_utf16(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_be_bytes),
    )
    .map(|c| c.unwrap_or('\u{FFFD}'))
    .collect()
}

/// A text string (ISO 32000-1 §7.9.2.2): UTF-16BE with its BOM, UTF-8 with its BOM, or
/// PDFDocEncoding.
pub(crate) fn text_string(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16be(rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return from_utf8(rest);
    }
    bytes.iter().map(|&c| pdf_doc_char(c)).collect()
}

#[derive(Debug, Clone, Copy)]
struct PageInfo {
    /// 1-based.
    index: usize,
    height: f64,
}

struct Reader<'a> {
    doc: Document<'a>,
    limits: Limits,
    catalog: Object,
    pages: HashMap<i32, PageInfo>,
    order: Vec<i32>,
    seen_pages: HashSet<i32>,
    seen: HashSet<i32>,
    out: Vec<Entry>,
}

impl Reader<'_> {
    fn run(mut self) -> Vec<Entry> {
        let trailer = self.doc.trailer();
        let Some(trailer) = trailer.dict() else {
            return Vec::new();
        };
        if !get(Some(trailer), "Encrypt").is_null() {
            return Vec::new();
        }
        self.catalog = self.doc.resolve(&get(Some(trailer), "Root"));
        let Some(catalog) = self.catalog.dict() else {
            return Vec::new();
        };
        let pages = get(Some(catalog), "Pages");
        let outlines = get(Some(catalog), "Outlines");
        self.read_pages(pages);
        let outlines = self.doc.resolve(&outlines);
        self.walk(get(outlines.dict(), "First"));
        self.out
    }

    /// The /Pages tree: its leaves numbered in reading order, with the height of their media box.
    fn read_pages(&mut self, root: Object) {
        let mut stack = vec![(root, 0.0)];
        while let Some((node, inherited)) = stack.pop() {
            let Some(r) = node.reference() else {
                continue;
            };
            if self.seen_pages.contains(&r.num) || self.pages.len() >= self.limits.max_pages {
                continue;
            }
            self.seen_pages.insert(r.num);
            let o = self.doc.resolve(&node);
            let Some(d) = o.dict() else {
                continue;
            };
            let mut height = inherited;
            let media_box = self.doc.resolve(&get(Some(d), "MediaBox"));
            if let Some(b) = media_box.array()
                && b.len() == 4
            {
                height = (b[3].number().unwrap_or(0.0) - b[1].number().unwrap_or(0.0)).abs();
            }
            let kids = self.doc.resolve(&get(Some(d), "Kids"));
            if let Some(list) = kids.array() {
                for kid in list.iter().rev() {
                    stack.push((kid.clone(), height));
                }
            } else {
                self.pages.insert(
                    r.num,
                    PageInfo {
                        index: self.pages.len() + 1,
                        height,
                    },
                );
                self.order.push(r.num);
            }
        }
    }

    /// The outline's entries from `first` on: each entry, then its children, then its next.
    fn walk(&mut self, first: Object) {
        let mut stack = vec![(first, 0usize)];
        while let Some((item, level)) = stack.pop() {
            let Some(r) = item.reference() else {
                continue;
            };
            if self.seen.contains(&r.num)
                || self.out.len() >= self.limits.max_items
                || level >= self.limits.max_depth
            {
                continue;
            }
            self.seen.insert(r.num);
            let o = self.doc.resolve(&item);
            let Some(d) = o.dict() else {
                continue;
            };
            let title = self.doc.resolve(&get(Some(d), "Title"));
            let mut e = Entry {
                title: title.string().map(text_string).unwrap_or_default(),
                level,
                page: 0,
                top: -1.0,
            };
            let dest = self.destination_of(d);
            self.place(&mut e, &dest);
            self.out.push(e);
            stack.push((get(Some(d), "Next"), level));
            stack.push((get(Some(d), "First"), level + 1));
        }
    }

    /// The explicit destination an entry leads to (an array), or null.
    fn destination_of(&mut self, d: &crate::object::Dict) -> Object {
        let mut dest = self.doc.resolve(&get(Some(d), "Dest"));
        if dest.is_null() {
            let action = self.doc.resolve(&get(Some(d), "A"));
            if get(action.dict(), "S").name() != Some(b"GoTo".as_slice()) {
                return Object::Null;
            }
            dest = self.doc.resolve(&get(action.dict(), "D"));
        }
        let name = dest.name().or(dest.string()).map(<[u8]>::to_vec);
        if let Some(name) = name {
            dest = self.named(&name);
        }
        let wrapped = dest.dict().map(|w| get(Some(w), "D"));
        if let Some(inner) = wrapped {
            dest = self.doc.resolve(&inner);
        }
        dest
    }

    /// A named destination: the catalog's /Dests, else its /Names /Dests tree.
    fn named(&mut self, name: &[u8]) -> Object {
        let old = self.doc.resolve(&get(self.catalog.dict(), "Dests"));
        if let Some(d) = old.dict()
            && let Some(value) = d.get(name)
        {
            return self.doc.resolve(value);
        }
        let names = self.doc.resolve(&get(self.catalog.dict(), "Names"));
        self.in_tree(get(names.dict(), "Dests"), name)
    }

    /// The value of `name` in a name tree (/Names pairs at a node, /Kids below), first found in
    /// reading order; null when it is not there.
    fn in_tree(&mut self, root: Object, name: &[u8]) -> Object {
        let mut seen: HashSet<i32> = HashSet::new();
        let mut stack = vec![(root, 0usize)];
        while let Some((node, depth)) = stack.pop() {
            if let Some(r) = node.reference()
                && !seen.insert(r.num)
            {
                continue;
            }
            let o = self.doc.resolve(&node);
            let Some(d) = o.dict() else {
                continue;
            };
            if depth > self.limits.max_depth {
                continue;
            }
            let names = self.doc.resolve(&get(Some(d), "Names"));
            let found = self.in_names(names.array(), name);
            if !found.is_null() {
                return found;
            }
            let kids = self.doc.resolve(&get(Some(d), "Kids"));
            if let Some(list) = kids.array() {
                for kid in list.iter().rev() {
                    stack.push((kid.clone(), depth + 1));
                }
            }
        }
        Object::Null
    }

    /// The value of `name` in a name tree node's /Names [key value …] (null: not there).
    fn in_names(&mut self, pairs: Option<&[Object]>, name: &[u8]) -> Object {
        let pairs = pairs.unwrap_or_default();
        for [key, value] in pairs.as_chunks::<2>().0 {
            if key.string() == Some(name) {
                return self.doc.resolve(value);
            }
        }
        Object::Null
    }

    /// The page and top of the explicit destination `dest` into `e`.
    fn place(&self, e: &mut Entry, dest: &Object) {
        let Some(a) = dest.array() else {
            return;
        };
        let Some(page) = a.first().and_then(|target| self.page_of(target)) else {
            return;
        };
        e.page = page.index;
        if let Some(top) = top_of(a)
            && page.height > 0.0
        {
            e.top = (1.0 - top / page.height).clamp(0.0, 1.0);
        }
    }

    /// The page a destination names: a page object, or its 0-based number.
    fn page_of(&self, target: &Object) -> Option<PageInfo> {
        if let Some(r) = target.reference() {
            return self.pages.get(&r.num).copied();
        }
        let n = target.number()?;
        if n < 0.0 || n >= self.order.len() as f64 {
            return None;
        }
        self.pages.get(&self.order[n as usize]).copied()
    }
}

/// The top (in points from the bottom) an explicit destination asks for: /XYZ left top zoom,
/// /FitH top, /FitBH top, /FitR left bottom right top; `None` for the others or none.
fn top_of(a: &[Object]) -> Option<f64> {
    let at = match a.get(1)?.name()? {
        b"XYZ" => 3,
        b"FitH" | b"FitBH" => 2,
        b"FitR" => 5,
        _ => return None,
    };
    a.get(at)?.number()
}

/// The outline of the PDF `pdf` (its whole file) in reading order; empty when it has none, is
/// encrypted or cannot be read.
pub fn read_outline(pdf: &[u8], limits: &Limits) -> Vec<Entry> {
    if find(pdf, b"%PDF", 0).is_none() {
        return Vec::new();
    }
    Reader {
        doc: Document::new(pdf, limits),
        limits: limits.clone(),
        catalog: Object::Null,
        pages: HashMap::new(),
        order: Vec::new(),
        seen_pages: HashSet::new(),
        seen: HashSet::new(),
        out: Vec::new(),
    }
    .run()
}
