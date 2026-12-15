//! The text of a PDF's pages read from the file's own bytes, for the search of attachments
//! (`crate::attachment_search`): pure Rust, so the desktop, Android and browser builds read the
//! same text with no PDF library on the device.
//!
//! | Module | What |
//! |---|---|
//! | `reader` | objects, cross-reference tables and streams, object streams, stream filters |
//! | `fonts` | a font's codes as text (/ToUnicode, encodings, glyph names) and its widths |
//! | here | the page tree, a page's content streams and form XObjects, words and lines |
//!
//! A page's text comes in the order its content stream shows it; a new line starts where the
//! text moves off the baseline, a space where two runs are further apart than kerning puts them.
//!
//! Not read: an encrypted file ([`PdfTextStatus::Locked`] — also one with an owner password
//! only), text drawn as pictures or outlines (a scan needs OCR), and a composite font with
//! neither a /ToUnicode map nor a Unicode CMap (its codes are glyph numbers).
//!
//! The file comes from anywhere (an import, a sync): every step is bounded — objects, decoded
//! bytes, pages, nesting, the text kept of a page — and nothing in it can panic or recurse
//! without an end.

mod fonts;
mod reader;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use fonts::Font;
use reader::{Dict, Document, Limits, Object, Parser, Token, find, get};

/// Pages read of one file (a record of the attachments' cache keeps as many).
pub(crate) const MAX_PDF_PAGES: usize = brulion_attachments::MAX_PAGES;
/// UTF-16 units of text kept of one page (as a record keeps).
const MAX_PAGE_UNITS: usize = brulion_attachments::MAX_PAGE_TEXT;
/// Nodes of the page tree looked at.
const MAX_TREE_NODES: usize = 4 * MAX_PDF_PAGES;
/// Depth of the page tree.
const MAX_TREE_DEPTH: usize = 64;
/// Form XObjects drawn inside each other.
const MAX_FORM_DEPTH: usize = 8;
/// Form XObjects drawn by one page.
const MAX_FORMS_PER_PAGE: usize = 400;
/// Saved graphics states.
const MAX_SAVED_STATES: usize = 64;
/// Operands kept before an operator.
const MAX_OPERANDS: usize = 64;
/// Fonts of one file.
const MAX_FONTS: usize = 4096;

/// How reading a PDF ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PdfTextStatus {
    Ok,
    /// Encrypted: its text cannot be read without the password.
    Locked,
    /// No PDF, or one without a page tree.
    Unreadable,
}

/// The text of a PDF: one string per page, in the pages' order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PdfText {
    pub status: PdfTextStatus,
    pub pages: Vec<String>,
}

impl PdfText {
    fn failed(status: PdfTextStatus) -> Self {
        PdfText {
            status,
            pages: Vec::new(),
        }
    }
}

/// Reads the text of every page of `data`.
pub(crate) fn extract_pdf_text(data: &[u8]) -> PdfText {
    let limits = Limits {
        max_objects: 1_000_000,
        max_stream_bytes: 64 << 20,
        max_total_bytes: 512 << 20,
    };
    extract_within(data, &limits)
}

fn extract_within(data: &[u8], limits: &Limits) -> PdfText {
    // "%PDF-" within the first kilobyte (a file may start with a few bytes of something else).
    if find(&data[..data.len().min(1024)], b"%PDF-", 0).is_none() {
        return PdfText::failed(PdfTextStatus::Unreadable);
    }
    let mut doc = Document::new(data, limits);
    let trailer = doc.trailer();
    if !get(trailer.dict(), "Encrypt").is_null() {
        return PdfText::failed(PdfTextStatus::Locked);
    }
    let root = doc.value(trailer.dict(), "Root");
    let pages = page_list(&mut doc, &get(root.dict(), "Pages"));
    if pages.is_empty() {
        return PdfText::failed(PdfTextStatus::Unreadable);
    }
    let mut fonts = FontCache::default();
    let pages = pages
        .iter()
        .map(|page| page_text(&mut doc, &mut fonts, page))
        .collect();
    PdfText {
        status: PdfTextStatus::Ok,
        pages,
    }
}

/// A page: its dictionary and the /Resources it has or inherits.
struct PageNode {
    page: Object,
    resources: Object,
}

/// The pages of the tree at `root`, in order: walked over a stack (a chain of nodes a million
/// long cannot overflow the thread's), each node once.
fn page_list(doc: &mut Document<'_>, root: &Object) -> Vec<PageNode> {
    let mut out = Vec::new();
    let mut seen: HashSet<i32> = HashSet::new();
    let mut looked = 0usize;
    // (node, inherited resources, depth)
    let mut stack: Vec<(Object, Object, usize)> = vec![(root.clone(), Object::Null, 0)];
    while let Some((node, inherited, depth)) = stack.pop() {
        looked += 1;
        if looked > MAX_TREE_NODES || out.len() >= MAX_PDF_PAGES {
            break;
        }
        if let Some(r) = node.reference()
            && !seen.insert(r.num)
        {
            continue;
        }
        let resolved = doc.resolve(&node);
        let Some(d) = resolved.dict() else {
            continue;
        };
        let own = doc.value(Some(d), "Resources");
        let resources = if own.dict().is_some() { own } else { inherited };
        let kids = doc.value(Some(d), "Kids");
        match kids.array() {
            Some(kids) if depth < MAX_TREE_DEPTH => {
                for kid in kids.iter().rev() {
                    stack.push((kid.clone(), resources.clone(), depth + 1));
                }
            }
            Some(_) => {}
            None => out.push(PageNode {
                page: resolved.clone(),
                resources,
            }),
        }
    }
    out
}

/// The fonts of a file by their object's number, read once.
#[derive(Default)]
struct FontCache {
    by_number: HashMap<i32, Rc<Font>>,
}

impl FontCache {
    fn font(&mut self, doc: &mut Document<'_>, font: &Object) -> Option<Rc<Font>> {
        let number = font.reference().map(|r| r.num);
        if let Some(n) = number
            && let Some(known) = self.by_number.get(&n)
        {
            return Some(Rc::clone(known));
        }
        let resolved = doc.resolve(font);
        let read = Rc::new(Font::read(doc, resolved.dict()?));
        if let Some(n) = number
            && self.by_number.len() < MAX_FONTS
        {
            self.by_number.insert(n, Rc::clone(&read));
        }
        Some(read)
    }
}

/// The decoded content of a page: its /Contents stream, or the streams of the array joined.
fn page_content(doc: &mut Document<'_>, page: Option<&Dict>) -> Vec<u8> {
    let contents = get(page, "Contents");
    let parts: Vec<Object> = match doc.resolve(&contents) {
        Object::Array(items) => items.iter().take(4096).cloned().collect(),
        _ => vec![contents],
    };
    let mut out = Vec::new();
    for part in parts {
        if let Some(r) = part.reference()
            && let Some(data) = doc.stream_data(r.num)
        {
            out.extend_from_slice(&data);
            // (An operator never runs from one stream into the next.)
            out.push(b'\n');
        }
    }
    out
}

fn page_text(doc: &mut Document<'_>, fonts: &mut FontCache, node: &PageNode) -> String {
    let content = page_content(doc, node.page.dict());
    let mut reading = PageReading {
        doc,
        fonts,
        out: TextOut::default(),
        forms: 0,
    };
    reading.run(&content, &node.resources, IDENTITY, 0);
    reading.out.finish()
}

type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `a` then `b` (a point through `a`, then through `b`).
fn concat(a: &Matrix, b: &Matrix) -> Matrix {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn matrix_of(operands: &[Object]) -> Option<Matrix> {
    let numbers: Vec<f64> = operands.iter().filter_map(Object::number).collect();
    let m: Matrix = numbers.try_into().ok()?;
    m.iter().all(|v| v.is_finite()).then_some(m)
}

/// The text state of a content stream (ISO 32000-1 §9.3).
#[derive(Clone)]
struct TextState {
    font: Option<Rc<Font>>,
    size: f64,
    char_spacing: f64,
    word_spacing: f64,
    /// /Tz as a factor (1 = 100 %).
    scale: f64,
    leading: f64,
}

impl Default for TextState {
    fn default() -> Self {
        TextState {
            font: None,
            size: 0.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            scale: 1.0,
            leading: 0.0,
        }
    }
}

/// Where a run of text ended.
#[derive(Clone, Copy)]
struct RunEnd {
    x: f64,
    y: f64,
    /// The height of an em on the page.
    em: f64,
    /// The end is measured by the font's widths (not guessed).
    measured: bool,
}

/// The text of a page as it is put together.
#[derive(Default)]
struct TextOut {
    text: String,
    units: usize,
    last: Option<RunEnd>,
}

impl TextOut {
    fn full(&self) -> bool {
        self.units >= MAX_PAGE_UNITS
    }

    fn push(&mut self, c: char) {
        if !self.full() {
            self.text.push(c);
            self.units += c.len_utf16();
        }
    }

    fn ends_with_space(&self) -> bool {
        self.text
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace)
    }

    /// A run starts at (`x`, `y`) on a baseline going along the unit vector `along`: a new line
    /// when it is off the last run's baseline, a space when it is apart from its end.
    fn start_run(&mut self, x: f64, y: f64, along: (f64, f64), em: f64, repositioned: bool) {
        let Some(last) = self.last else {
            return;
        };
        if self.text.is_empty() {
            return;
        }
        let (dx, dy) = (x - last.x, y - last.y);
        let forward = dx * along.0 + dy * along.1;
        let off = (dy * along.0 - dx * along.1).abs();
        let em = em.max(last.em).max(1e-6);
        if off > 0.6 * em {
            if !self.text.ends_with('\n') {
                self.push('\n');
            }
            return;
        }
        let apart = if last.measured {
            forward > 0.18 * em || forward < -0.3 * em
        } else {
            repositioned
        };
        if apart && !self.ends_with_space() {
            self.push(' ');
        }
    }

    fn finish(self) -> String {
        // Lines without their trailing spaces, no empty lines at the ends.
        let mut out = String::with_capacity(self.text.len());
        for line in self.text.lines() {
            let line = line.trim_end();
            if line.is_empty() && (out.is_empty() || out.ends_with("\n\n")) {
                continue;
            }
            out.push_str(line);
            out.push('\n');
        }
        out.truncate(out.trim_end().len());
        out
    }
}

struct PageReading<'d, 'a> {
    doc: &'d mut Document<'a>,
    fonts: &'d mut FontCache,
    out: TextOut,
    /// Form XObjects drawn so far.
    forms: usize,
}

impl PageReading<'_, '_> {
    /// Runs the operators of `content` with `resources`, the page's space reached through `ctm`.
    fn run(&mut self, content: &[u8], resources: &Object, ctm: Matrix, depth: usize) {
        let mut p = Parser::tokens(content);
        let mut operands: Vec<Object> = Vec::new();
        let mut ctm = ctm;
        let mut saved: Vec<(Matrix, TextState)> = Vec::new();
        let mut state = TextState::default();
        let mut tm = IDENTITY;
        let mut line = IDENTITY;
        // A positioning operator came since the last run.
        let mut repositioned = true;
        loop {
            if self.out.full() {
                return;
            }
            let op = match p.token() {
                Token::End => return,
                Token::Operand(o) => {
                    if operands.len() < MAX_OPERANDS {
                        operands.push(o);
                    }
                    continue;
                }
                Token::Operator(op) => op,
            };
            let number = |i: usize| operands.get(i).and_then(Object::number);
            match op {
                b"q" => {
                    if saved.len() < MAX_SAVED_STATES {
                        saved.push((ctm, state.clone()));
                    }
                }
                b"Q" => {
                    if let Some((m, s)) = saved.pop() {
                        ctm = m;
                        state = s;
                    }
                }
                b"cm" => {
                    if let Some(m) = matrix_of(&operands) {
                        ctm = concat(&m, &ctm);
                    }
                }
                b"BT" => {
                    tm = IDENTITY;
                    line = IDENTITY;
                    repositioned = true;
                }
                b"Tf" => {
                    state.size = number(1).unwrap_or(0.0);
                    state.font = operands
                        .first()
                        .and_then(Object::name)
                        .and_then(|name| self.font_named(resources, name));
                }
                b"Tc" => state.char_spacing = number(0).unwrap_or(0.0),
                b"Tw" => state.word_spacing = number(0).unwrap_or(0.0),
                b"Tz" => state.scale = number(0).unwrap_or(100.0) / 100.0,
                b"TL" => state.leading = number(0).unwrap_or(0.0),
                b"Td" | b"TD" => {
                    let (tx, ty) = (number(0).unwrap_or(0.0), number(1).unwrap_or(0.0));
                    if op == b"TD" {
                        state.leading = -ty;
                    }
                    line = concat(&[1.0, 0.0, 0.0, 1.0, tx, ty], &line);
                    tm = line;
                    repositioned = true;
                }
                b"Tm" => {
                    if let Some(m) = matrix_of(&operands) {
                        line = m;
                        tm = m;
                        repositioned = true;
                    }
                }
                b"T*" => {
                    line = concat(&[1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], &line);
                    tm = line;
                    repositioned = true;
                }
                b"Tj" => {
                    if let Some(text) = operands.first().and_then(Object::string) {
                        self.show(text, &state, &mut tm, &ctm, repositioned);
                        repositioned = false;
                    }
                }
                b"'" | b"\"" => {
                    // " sets the word and character spacing first.
                    if op == b"\"" {
                        state.word_spacing = number(0).unwrap_or(0.0);
                        state.char_spacing = number(1).unwrap_or(0.0);
                    }
                    line = concat(&[1.0, 0.0, 0.0, 1.0, 0.0, -state.leading], &line);
                    tm = line;
                    if let Some(text) = operands.last().and_then(Object::string) {
                        self.show(text, &state, &mut tm, &ctm, true);
                        repositioned = false;
                    }
                }
                b"TJ" => {
                    for item in operands.first().and_then(Object::array).unwrap_or_default() {
                        match item {
                            Object::Str(text) => {
                                self.show(text, &state, &mut tm, &ctm, repositioned);
                                repositioned = false;
                            }
                            // Thousandths of the size, back along the line.
                            Object::Number(n) if n.is_finite() => {
                                let tx = -n / 1000.0 * state.size * state.scale;
                                tm = concat(&[1.0, 0.0, 0.0, 1.0, tx, 0.0], &tm);
                            }
                            _ => {}
                        }
                    }
                }
                b"Do" => {
                    if let Some(name) = operands.first().and_then(Object::name) {
                        self.draw_form(resources, name, &ctm, depth);
                    }
                }
                // An inline image: its data is no operators.
                b"BI" => skip_inline_image(&mut p, content),
                _ => {}
            }
            operands.clear();
        }
    }

    fn font_named(&mut self, resources: &Object, name: &[u8]) -> Option<Rc<Font>> {
        let fonts = self.doc.value(resources.dict(), "Font");
        let font = fonts.dict()?.get(name)?.clone();
        self.fonts.font(self.doc, &font)
    }

    /// Draws the form XObject `name`: its content with its own resources (the caller's when it
    /// has none) and its /Matrix.
    fn draw_form(&mut self, resources: &Object, name: &[u8], ctm: &Matrix, depth: usize) {
        if depth >= MAX_FORM_DEPTH || self.forms >= MAX_FORMS_PER_PAGE {
            return;
        }
        let objects = self.doc.value(resources.dict(), "XObject");
        let Some(form) = objects.dict().and_then(|d| d.get(name)).cloned() else {
            return;
        };
        let Some(r) = form.reference() else {
            return;
        };
        let resolved = self.doc.resolve(&form);
        let d = resolved.dict();
        if !get(d, "Subtype").is_name("Form") {
            return;
        }
        self.forms += 1;
        let Some(content) = self.doc.stream_data(r.num) else {
            return;
        };
        let own = self.doc.value(d, "Resources");
        let resources = if own.dict().is_some() {
            own
        } else {
            resources.clone()
        };
        let matrix = self.doc.value(d, "Matrix");
        let ctm = match matrix.array().and_then(matrix_of) {
            Some(m) => concat(&m, ctm),
            None => *ctm,
        };
        self.run(&content, &resources, ctm, depth + 1);
    }

    /// Shows the string `bytes` at the text matrix `tm`, which moves past it.
    fn show(
        &mut self,
        bytes: &[u8],
        state: &TextState,
        tm: &mut Matrix,
        ctm: &Matrix,
        repositioned: bool,
    ) {
        let Some(font) = state.font.as_deref() else {
            return;
        };
        let on_page = concat(tm, ctm);
        if !on_page.iter().all(|v| v.is_finite()) {
            return;
        }
        // The baseline's direction and an em's height on the page.
        let length = on_page[0].hypot(on_page[1]);
        let along = if length > 1e-9 {
            (on_page[0] / length, on_page[1] / length)
        } else {
            (1.0, 0.0)
        };
        let area = (on_page[0] * on_page[3] - on_page[1] * on_page[2]).abs();
        let em = state.size.abs() * area.sqrt();
        self.out
            .start_run(on_page[4], on_page[5], along, em, repositioned);

        let mut advance = 0.0f64;
        let mut measured = true;
        let out = &mut self.out;
        font.glyphs(bytes, &mut |glyph| {
            for c in glyph.text.chars() {
                match c {
                    // Ligatures as their letters (what a search types).
                    '\u{FB00}' => "ff".chars().for_each(|c| out.push(c)),
                    '\u{FB01}' => "fi".chars().for_each(|c| out.push(c)),
                    '\u{FB02}' => "fl".chars().for_each(|c| out.push(c)),
                    '\u{FB03}' => "ffi".chars().for_each(|c| out.push(c)),
                    '\u{FB04}' => "ffl".chars().for_each(|c| out.push(c)),
                    // A tab or a line end inside a string is a space of the line.
                    c if c.is_control() => {
                        if !out.ends_with_space() {
                            out.push(' ');
                        }
                    }
                    c => out.push(c),
                }
            }
            let width = match glyph.width {
                Some(w) => f64::from(w),
                None => {
                    measured = false;
                    500.0
                }
            };
            let mut step = width / 1000.0 * state.size + state.char_spacing;
            if glyph.is_space_code {
                step += state.word_spacing;
            }
            advance += step * state.scale;
        });
        if advance.is_finite() {
            *tm = concat(&[1.0, 0.0, 0.0, 1.0, advance, 0.0], tm);
        }
        let end = concat(tm, ctm);
        self.out.last = Some(RunEnd {
            x: end[4],
            y: end[5],
            em,
            measured,
        });
    }
}

/// After "BI": past the image's dictionary and its data, to after the "EI" that ends it.
fn skip_inline_image(p: &mut Parser<'_>, content: &[u8]) {
    let Some(data) = find(content, b"ID", p.pos()) else {
        p.set_pos(content.len());
        return;
    };
    let space = |c: Option<&u8>| c.is_none_or(|c| matches!(c, b' ' | b'\n' | b'\r' | b'\t' | 0));
    let mut from = data + 2;
    loop {
        let Some(at) = find(content, b"EI", from) else {
            p.set_pos(content.len());
            return;
        };
        // "EI" alone between white space (the data may hold the two letters).
        if space(content.get(at.wrapping_sub(1))) && space(content.get(at + 2)) {
            p.set_pos(at + 2);
            return;
        }
        from = at + 2;
    }
}

#[cfg(test)]
mod tests;
