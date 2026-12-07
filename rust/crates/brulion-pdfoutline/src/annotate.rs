//! Annotations of a PDF (ISO 32000-1 §12.5) and a scan's text layer (`pdfannotate.h`): the
//! highlights and notes made in Brulion's PDF viewer written into the file as an incremental
//! update — the file's bytes untouched, the new annotation objects, each changed page (its
//! /Annots with them), a cross-reference table and a trailer whose /Prev is the file's last one
//! appended (§7.5.6) —, and the annotations of a file read back. On the same object reader as the
//! outline: every step bounded, an encrypted PDF refused (its strings would have to be encrypted).

use std::collections::{BTreeMap, HashSet};

use brulion_qt::geom::{Point, Rect};
use brulion_qt::{from_latin1, number_f, to_hex};
use brulion_util::strings::utf16_len;
use jiff::civil::DateTime;

use crate::document::{Document, find, rfind};
use crate::object::{Dict, Object, Ref, get};
use crate::outline::text_string;
use crate::parser::{MAX_NESTING, Parser, is_delimiter};
use crate::{Annotation, Limits};

/// What a highlight or a note is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NewAnnotationKind {
    #[default]
    Highlight,
    Note,
}

/// Places on a page are fractions of its size (0…1) from its top-left corner (its /MediaBox; a
/// page's /Rotate is not turned).
#[derive(Debug, Clone, PartialEq)]
pub struct NewAnnotation {
    pub kind: NewAnnotationKind,
    /// 1-based.
    pub page: i32,
    /// A highlight's marked lines; a note: its icon at the first one's top-left.
    pub areas: Vec<Rect>,
    /// /Contents: a note's text, a highlight's comment.
    pub text: String,
    /// /T.
    pub author: String,
    /// /M, local wall-clock time; `None` writes none.
    pub when: Option<DateTime>,
    /// /C.
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

impl Default for NewAnnotation {
    fn default() -> Self {
        NewAnnotation {
            kind: NewAnnotationKind::Highlight,
            page: 1,
            areas: Vec::new(),
            text: String::new(),
            author: String::new(),
            when: None,
            red: 1.0,
            green: 0.85,
            blue: 0.2,
        }
    }
}

/// Why an annotation could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotateError {
    /// The bytes are no PDF.
    NotPdf,
    /// The PDF is encrypted.
    Encrypted,
    /// A page named is no page of the file.
    Page,
    /// No catalog or pages, or no cross-reference to continue from.
    Unreadable,
    /// An annotation named is no annotation of its page.
    Annotation,
}

impl AnnotateError {
    /// The C++'s code: "not-pdf", "encrypted", "page", "unreadable", "annotation".
    pub fn code(self) -> &'static str {
        match self {
            AnnotateError::NotPdf => "not-pdf",
            AnnotateError::Encrypted => "encrypted",
            AnnotateError::Page => "page",
            AnnotateError::Unreadable => "unreadable",
            AnnotateError::Annotation => "annotation",
        }
    }
}

/// A change of an existing annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChangeKind {
    #[default]
    Remove,
    /// Its text (/Contents) set ("" removes it).
    SetText,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnnotationChange {
    pub kind: ChangeKind,
    /// 1-based.
    pub page: i32,
    /// [`Annotation::index`].
    pub index: i32,
    pub text: String,
}

/// A word of a page's recognized text and where it is on the page (fractions from its top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerWord {
    pub text: String,
    pub area: Rect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageText {
    /// 1-based.
    pub page: i32,
    pub words: Vec<LayerWord>,
}

// ---- writing PDF syntax -----------------------------------------------------------------------

/// A number as PDF writes it: no exponent, at most four decimals, no trailing zeros.
fn number_text(v: f64) -> String {
    let mut t = number_f(if v.is_finite() { v } else { 0.0 }, 4);
    while t.contains('.') && (t.ends_with('0') || t.ends_with('.')) {
        t.pop();
    }
    if t == "-0" { "0".to_owned() } else { t }
}

/// A name with every byte outside the regular characters as #xx.
fn name_text(name: &[u8]) -> String {
    let mut out = String::from("/");
    for &b in name {
        if !(0x21..=0x7e).contains(&b) || b == b'#' || is_delimiter(b) {
            out.push_str(&format!("#{b:02x}"));
        } else {
            out.push(char::from(b));
        }
    }
    out
}

/// `o` written as PDF syntax (strings in hex: no escaping to get wrong); nesting bounded.
fn serialized(o: &Object, depth: usize) -> String {
    if depth > MAX_NESTING {
        return "null".to_owned();
    }
    match o {
        Object::Bool(b) => b.to_string(),
        Object::Number(n) => number_text(*n),
        Object::Str(s) => format!("<{}>", to_hex(s)),
        Object::Name(n) => name_text(n),
        Object::Ref(r) => format!("{} {} R", r.num, r.generation),
        Object::Array(items) => {
            let parts: Vec<String> = items.iter().map(|i| serialized(i, depth + 1)).collect();
            format!("[{}]", parts.join(" "))
        }
        Object::Dict(d) => {
            let mut out = String::from("<<");
            for (key, value) in d.iter() {
                out.push_str(&name_text(key));
                out.push(' ');
                out.push_str(&serialized(value, depth + 1));
                out.push(' ');
            }
            out + ">>"
        }
        Object::Null => "null".to_owned(),
    }
}

fn number(v: f64) -> Object {
    Object::Number(v)
}

/// A text string: UTF-16BE with its byte order mark.
fn text_object(text: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::Str(bytes.into())
}

fn set(d: &mut Dict, key: &str, value: Object) {
    d.insert(key.as_bytes().to_vec(), value);
}

// ---- pages -------------------------------------------------------------------------------------

/// A page: its reference, its dictionary and its /MediaBox (inherited).
struct PageRef {
    ref_: Ref,
    dict: Object,
    /// In PDF units, y up.
    box_: Rect,
}

/// The /MediaBox of node `o`, else `inherited`.
fn media_box(doc: &mut Document<'_>, o: &Object, inherited: Rect) -> Rect {
    let media = doc.resolve(&get(o.dict(), "MediaBox"));
    let Some(b) = media.array().filter(|b| b.len() == 4) else {
        return inherited;
    };
    let at = |i: usize| b[i].number().unwrap_or(0.0);
    let (x0, y0, x1, y1) = (at(0), at(1), at(2), at(3));
    if x1 == x0 || y1 == y0 {
        return inherited;
    }
    Rect::from_points(
        Point::new(x0.min(x1), y0.min(y1)),
        Point::new(x0.max(x1), y0.max(y1)),
    )
}

/// The pages of `doc` in order (bounded as the outline's reader is).
fn read_pages(doc: &mut Document<'_>, limits: &Limits, root: &Object) -> Vec<PageRef> {
    let mut out: Vec<PageRef> = Vec::new();
    let mut seen: HashSet<i32> = HashSet::new();
    let mut stack = vec![(get(root.dict(), "Pages"), Rect::new(0.0, 0.0, 612.0, 792.0))];
    while let Some((node, inherited)) = stack.pop() {
        let Some(r) = node.reference() else {
            continue;
        };
        if seen.contains(&r.num) || out.len() >= limits.max_pages {
            continue;
        }
        seen.insert(r.num);
        let o = doc.resolve(&node);
        if o.dict().is_none() {
            continue;
        }
        let box_ = media_box(doc, &o, inherited);
        let kids = doc.resolve(&get(o.dict(), "Kids"));
        if let Some(list) = kids.array() {
            for kid in list.iter().rev() {
                stack.push((kid.clone(), box_));
            }
        } else {
            out.push(PageRef {
                ref_: r,
                dict: o,
                box_,
            });
        }
    }
    out
}

/// A fraction of `box_` from its top-left as PDF's rectangle [x0 y0 x1 y1].
fn pdf_rect(f: &Rect, box_: &Rect) -> [f64; 4] {
    let x0 = box_.left() + f.left() * box_.width();
    let x1 = box_.left() + f.right() * box_.width();
    let y1 = box_.bottom() - f.top() * box_.height();
    let y0 = box_.bottom() - f.bottom() * box_.height();
    [x0, y0, x1, y1]
}

/// PDF's rectangle [x0 y0 x1 y1] as a fraction of `box_` from its top-left.
fn fraction_of(rect: &[Object], box_: &Rect) -> Rect {
    if rect.len() != 4 || box_.width() <= 0.0 || box_.height() <= 0.0 {
        return Rect::default();
    }
    let at = |i: usize| rect[i].number().unwrap_or(0.0);
    let (x0, y0, x1, y1) = (at(0), at(1), at(2), at(3));
    let left = (x0.min(x1) - box_.left()) / box_.width();
    let top = (box_.bottom() - y0.max(y1)) / box_.height();
    Rect::new(
        left,
        top,
        (x1 - x0).abs() / box_.width(),
        (y1 - y0).abs() / box_.height(),
    )
}

fn rect_array(r: [f64; 4]) -> Object {
    Object::array_of(r.iter().map(|&v| number(v)).collect())
}

/// The dictionary of a new annotation on `page`.
fn annotation_dict(a: &NewAnnotation, page: &PageRef, serial: i32) -> Object {
    let mut d = Dict::new();
    let note = a.kind == NewAnnotationKind::Note;
    set(&mut d, "Type", Object::name_of("Annot"));
    set(
        &mut d,
        "Subtype",
        Object::name_of(if note { "Text" } else { "Highlight" }),
    );
    let mut all = Rect::default();
    let mut quads: Vec<Object> = Vec::new();
    for area in &a.areas {
        all = if all.is_null() {
            *area
        } else {
            all.united(area)
        };
        // (QuadPoints: top-left, top-right, bottom-left, bottom-right)
        let r = pdf_rect(area, &page.box_);
        quads.extend([r[0], r[3], r[2], r[3], r[0], r[1], r[2], r[1]].map(number));
    }
    if note {
        let r = pdf_rect(
            &Rect::from_size(all.top_left(), Default::default()),
            &page.box_,
        );
        set(
            &mut d,
            "Rect",
            Object::array_of(vec![
                number(r[0]),
                number(r[3] - 20.0),
                number(r[0] + 20.0),
                number(r[3]),
            ]),
        );
        set(&mut d, "Name", Object::name_of("Comment"));
    } else {
        set(&mut d, "Rect", rect_array(pdf_rect(&all, &page.box_)));
        set(&mut d, "QuadPoints", Object::array_of(quads));
    }
    set(
        &mut d,
        "C",
        Object::array_of(vec![number(a.red), number(a.green), number(a.blue)]),
    );
    set(&mut d, "F", number(4.0)); // print
    set(&mut d, "P", Object::Ref(page.ref_));
    set(&mut d, "NM", text_object(&format!("brulion-{serial}")));
    if !a.text.is_empty() {
        set(&mut d, "Contents", text_object(&a.text));
    }
    if !a.author.is_empty() {
        set(&mut d, "T", text_object(&a.author));
    }
    if let Some(when) = a.when {
        let stamp = format!("D:{}", when.strftime("%Y%m%d%H%M%S"));
        set(&mut d, "M", Object::Str(stamp.into_bytes().into()));
    }
    Object::dict_of(d)
}

// ---- the update --------------------------------------------------------------------------------

/// The offset after "startxref" at the file's end (where its last cross-reference section is).
fn last_xref(data: &[u8]) -> Option<i64> {
    let at = rfind(data, b"startxref")?;
    let mut p = Parser::new(data, at as i64 + 9);
    let offset = brulion_qt::bytes_to_i64(p.word(false))?;
    (offset >= 0 && (offset as u64) < data.len() as u64).then_some(offset)
}

/// Writes the update: the new objects after the file, each remembered for the table.
struct Update {
    body: Vec<u8>,
    base: usize,
    /// Object number → (offset, generation).
    written: BTreeMap<i32, (usize, i32)>,
}

impl Update {
    fn new(pdf: &[u8]) -> Self {
        Update {
            body: Vec::new(),
            base: pdf.len() + usize::from(!pdf.ends_with(b"\n")),
            written: BTreeMap::new(),
        }
    }

    fn object(&mut self, num: i32, generation: i32, text: &str) {
        self.written
            .insert(num, (self.base + self.body.len(), generation));
        self.body
            .extend_from_slice(format!("{num} {generation} obj\n{text}\nendobj\n").as_bytes());
    }

    /// The cross-reference table of what is written (generation 0 for new objects, the page's own
    /// for changed pages), consecutive numbers in one subsection.
    fn xref_table(&self) -> Vec<u8> {
        let mut out = String::from("xref\n");
        let entries: Vec<(&i32, &(usize, i32))> = self.written.iter().collect();
        let mut i = 0;
        while i < entries.len() {
            let start = i64::from(*entries[i].0);
            let mut count = 1;
            while i + count < entries.len()
                && i64::from(*entries[i + count].0) == start + count as i64
            {
                count += 1;
            }
            out.push_str(&format!("{start} {count}\n"));
            for (_, (offset, generation)) in &entries[i..i + count] {
                out.push_str(&format!("{offset:010} {generation:05} n\r\n"));
            }
            i += count;
        }
        out.into_bytes()
    }
}

/// What an update needs of the file: its pages, its trailer's /Size, its last section.
struct Target {
    pages: Vec<PageRef>,
    size: i32,
    prev: i64,
}

/// The file's target, or the reason it cannot be annotated.
fn target_of(pdf: &[u8], doc: &mut Document<'_>, limits: &Limits) -> Result<Target, AnnotateError> {
    if find(pdf, b"%PDF", 0).is_none() {
        return Err(AnnotateError::NotPdf);
    }
    let trailer = doc.trailer();
    if trailer.dict().is_some() && !get(trailer.dict(), "Encrypt").is_null() {
        return Err(AnnotateError::Encrypted);
    }
    let root = doc.resolve(&get(trailer.dict(), "Root"));
    let pages = if root.dict().is_some() {
        read_pages(doc, limits, &root)
    } else {
        Vec::new()
    };
    let size = get(trailer.dict(), "Size").number();
    let prev = last_xref(pdf);
    let (Some(size), Some(prev)) = (size, prev) else {
        return Err(AnnotateError::Unreadable);
    };
    if pages.is_empty() || get(trailer.dict(), "Root").reference().is_none() {
        return Err(AnnotateError::Unreadable);
    }
    Ok(Target {
        pages,
        size: size as i32,
        prev,
    })
}

/// The update's trailer: the new /Size, the file's /Root, /Info and /ID, /Prev its last section.
fn trailer_of(trailer: &Object, size: i32, prev: i64) -> String {
    let mut d = Dict::new();
    set(&mut d, "Size", number(f64::from(size)));
    set(&mut d, "Prev", number(prev as f64));
    for key in ["Root", "Info", "ID"] {
        let v = get(trailer.dict(), key);
        if !v.is_null() {
            set(&mut d, key, v);
        }
    }
    serialized(&Object::dict_of(d), 0)
}

/// `pdf` with `update` appended: its objects, their cross-reference table and the trailer.
fn finished(pdf: &[u8], update: &Update, trailer: &Object, size: i32, prev: i64) -> Vec<u8> {
    let xref_at = update.base + update.body.len();
    let mut out = pdf.to_vec();
    if !pdf.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(&update.body);
    out.extend_from_slice(&update.xref_table());
    out.extend_from_slice(b"trailer\n");
    out.extend_from_slice(trailer_of(trailer, size, prev).as_bytes());
    out.extend_from_slice(format!("\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    out
}

/// `page` written again with its /Annots as `edit` leaves them (false from `edit`: not written).
fn rewrite_page(
    update: &mut Update,
    doc: &mut Document<'_>,
    page: &PageRef,
    edit: impl FnOnce(&mut Update, &mut Document<'_>, &mut Vec<Object>) -> bool,
) -> bool {
    let mut changed: Dict = page.dict.dict().cloned().unwrap_or_default();
    let own = doc.resolve(&get(Some(&changed), "Annots"));
    let mut list: Vec<Object> = own.array().map(<[Object]>::to_vec).unwrap_or_default();
    if !edit(update, doc, &mut list) {
        return false;
    }
    set(&mut changed, "Annots", Object::array_of(list));
    update.object(
        page.ref_.num,
        page.ref_.generation,
        &serialized(&Object::dict_of(changed), 0),
    );
    true
}

/// `pdf` with `annotations` added (an incremental update appended to it). No annotations: `pdf`
/// as it is.
pub fn add_annotations(
    pdf: &[u8],
    annotations: &[NewAnnotation],
    limits: &Limits,
) -> Result<Vec<u8>, AnnotateError> {
    if annotations.is_empty() {
        return Ok(pdf.to_vec());
    }
    let mut doc = Document::new(pdf, limits);
    let t = target_of(pdf, &mut doc, limits)?;
    if annotations
        .iter()
        .any(|a| a.page < 1 || a.page as usize > t.pages.len())
    {
        return Err(AnnotateError::Page);
    }
    let mut update = Update::new(pdf);
    let mut next = t.size;
    // Page index → the references of its new annotations.
    let mut added: BTreeMap<usize, Vec<Object>> = BTreeMap::new();
    for a in annotations {
        let num = next;
        next = next.wrapping_add(1);
        let page = a.page as usize - 1;
        update.object(
            num,
            0,
            &serialized(&annotation_dict(a, &t.pages[page], num), 0),
        );
        added
            .entry(page)
            .or_default()
            .push(Object::Ref(Ref { num, generation: 0 }));
    }
    for (page, refs) in &added {
        rewrite_page(&mut update, &mut doc, &t.pages[*page], |_, _, list| {
            list.extend(refs.iter().cloned());
            true
        });
    }
    Ok(finished(pdf, &update, &doc.trailer(), next, t.prev))
}

/// `annotation` (a dictionary) with its /Contents `text` ("" none).
fn with_text(annotation: &Object, text: &str) -> Object {
    let mut d: Dict = annotation.dict().cloned().unwrap_or_default();
    if text.is_empty() {
        d.remove(b"Contents".as_slice());
    } else {
        set(&mut d, "Contents", text_object(text));
    }
    Object::dict_of(d)
}

/// One page's changes applied to its /Annots `list`: texts set (an object of its own written
/// again into `update`, one written in the list changed there), removals from the last index
/// down. False when one names no annotation.
fn apply_changes(
    update: &mut Update,
    doc: &mut Document<'_>,
    list: &mut Vec<Object>,
    changes: &[AnnotationChange],
) -> bool {
    // (A stable sort: changes of one index keep the order they were given in.)
    let mut changes = changes.to_vec();
    changes.sort_by_key(|c| std::cmp::Reverse(c.index));
    for c in &changes {
        let Ok(index) = usize::try_from(c.index) else {
            return false;
        };
        if index >= list.len() || doc.resolve(&list[index]).dict().is_none() {
            return false;
        }
        if c.kind == ChangeKind::Remove {
            list.remove(index);
        } else if let Some(r) = list[index].reference() {
            let resolved = doc.resolve(&list[index]);
            update.object(
                r.num,
                r.generation,
                &serialized(&with_text(&resolved, &c.text), 0),
            );
        } else {
            list[index] = with_text(&list[index], &c.text);
        }
    }
    true
}

/// `pdf` with `changes` made (an incremental update appended): annotations removed, or their
/// text (/Contents) set ("" removes it). A page's removals are made from its last index down, so
/// the indexes are those [`read_annotations`] gave.
pub fn change_annotations(
    pdf: &[u8],
    changes: &[AnnotationChange],
    limits: &Limits,
) -> Result<Vec<u8>, AnnotateError> {
    if changes.is_empty() {
        return Ok(pdf.to_vec());
    }
    let mut doc = Document::new(pdf, limits);
    let t = target_of(pdf, &mut doc, limits)?;
    let mut by_page: BTreeMap<usize, Vec<AnnotationChange>> = BTreeMap::new();
    for c in changes {
        if c.page < 1 || c.page as usize > t.pages.len() {
            return Err(AnnotateError::Page);
        }
        by_page
            .entry(c.page as usize - 1)
            .or_default()
            .push(c.clone());
    }
    let mut update = Update::new(pdf);
    for (page, page_changes) in &by_page {
        let ok = rewrite_page(&mut update, &mut doc, &t.pages[*page], |u, d, list| {
            apply_changes(u, d, list, page_changes)
        });
        if !ok {
            return Err(AnnotateError::Annotation);
        }
    }
    Ok(finished(pdf, &update, &doc.trailer(), t.size, t.prev))
}

// ---- a scan's text layer -----------------------------------------------------------------------

/// The text layer's font: Helvetica in WinAnsiEncoding, codes 128–143 the Polish letters it lacks.
const POLISH_LETTERS: [char; 16] = [
    'ą', 'Ą', 'ć', 'Ć', 'ę', 'Ę', 'ł', 'Ł', 'ń', 'Ń', 'ś', 'Ś', 'ź', 'Ź', 'ż', 'Ż',
];
const POLISH_GLYPHS: [&str; 16] = [
    "aogonek",
    "Aogonek",
    "cacute",
    "Cacute",
    "eogonek",
    "Eogonek",
    "lslash",
    "Lslash",
    "nacute",
    "Nacute",
    "sacute",
    "Sacute",
    "zacute",
    "Zacute",
    "zdotaccent",
    "Zdotaccent",
];

fn font_object() -> Object {
    let mut differences = vec![number(128.0)];
    differences.extend(POLISH_GLYPHS.iter().map(|g| Object::name_of(g)));
    let mut encoding = Dict::new();
    set(&mut encoding, "Type", Object::name_of("Encoding"));
    set(
        &mut encoding,
        "BaseEncoding",
        Object::name_of("WinAnsiEncoding"),
    );
    set(&mut encoding, "Differences", Object::array_of(differences));
    let mut font = Dict::new();
    set(&mut font, "Type", Object::name_of("Font"));
    set(&mut font, "Subtype", Object::name_of("Type1"));
    set(&mut font, "BaseFont", Object::name_of("Helvetica"));
    set(&mut font, "Encoding", Object::dict_of(encoding));
    Object::dict_of(font)
}

/// The font's code of a UTF-16 unit: ASCII and Latin-1 as they are, a Polish letter 128–143,
/// else "?".
fn font_code(unit: u16) -> u8 {
    if let Some(polish) =
        char::from_u32(u32::from(unit)).and_then(|c| POLISH_LETTERS.iter().position(|&p| p == c))
    {
        return 128 + polish as u8;
    }
    if (0x20..0x7f).contains(&unit) || (0xa0..=0xff).contains(&unit) {
        unit as u8
    } else {
        b'?'
    }
}

/// `text` in the font's encoding as a PDF literal string (one code a UTF-16 unit): bytes from 128
/// and ( ) \ escaped.
fn encoded_string(text: &str) -> String {
    let mut out = String::from("(");
    for unit in text.encode_utf16() {
        let code = font_code(unit);
        if matches!(code, b'(' | b')' | b'\\') {
            out.push('\\');
            out.push(char::from(code));
        } else if code >= 128 {
            out.push_str(&format!("\\{code:o}"));
        } else {
            out.push(char::from(code));
        }
    }
    out + ")"
}

/// A stream object's text: its dictionary with /Length, then its data.
fn stream_text(data: &str) -> String {
    format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len())
}

/// The invisible words of a page over its `box_` (rendering mode 3, each stretched to its width by
/// Tz with Helvetica's average advance taken as half the size).
fn layer_content(words: &[LayerWord], box_: &Rect) -> String {
    let mut out = String::from("Q\nBT\n3 Tr\n");
    for w in words {
        if w.text.is_empty() || w.area.width() <= 0.0 || w.area.height() <= 0.0 {
            continue;
        }
        let r = pdf_rect(&w.area, box_);
        let size = (r[3] - r[1]).max(1.0);
        let natural = 0.5 * size * utf16_len(&w.text) as f64;
        out.push_str(&format!(
            "/BrulionOcr {} Tf {} Tz 1 0 0 1 {} {} Tm {} Tj\n",
            number_text(size),
            number_text(100.0 * (r[2] - r[0]) / natural),
            number_text(r[0]),
            number_text(r[1] + 0.2 * size),
            encoded_string(&w.text),
        ));
    }
    out + "ET\n"
}

/// The page's resources (its own, else the nearest parent's; a reference resolved), as a
/// dictionary.
fn resources_of(doc: &mut Document<'_>, page: &Object) -> Dict {
    let mut node = page.clone();
    for _ in 0..32 {
        let Some(d) = node.dict() else {
            break;
        };
        let resources = doc.resolve(&get(Some(d), "Resources"));
        if let Some(r) = resources.dict() {
            return r.clone();
        }
        let parent = get(Some(d), "Parent");
        node = doc.resolve(&parent);
    }
    Dict::new()
}

/// `resources` with the layer's font named /BrulionOcr in its /Font.
fn with_layer_font(doc: &mut Document<'_>, mut resources: Dict, font: Ref) -> Object {
    let fonts = doc.resolve(&get(Some(&resources), "Font"));
    let mut f: Dict = fonts.dict().cloned().unwrap_or_default();
    set(&mut f, "BrulionOcr", Object::Ref(font));
    set(&mut resources, "Font", Object::dict_of(f));
    Object::dict_of(resources)
}

/// The page's content as an array with `before` first and `after` last.
fn contents_around(doc: &mut Document<'_>, page: &Dict, before: Ref, after: Ref) -> Object {
    let mut contents = vec![Object::Ref(before)];
    let own = get(Some(page), "Contents");
    let resolved = doc.resolve(&own);
    if let Some(list) = resolved.array() {
        contents.extend(list.iter().cloned());
    } else if !own.is_null() {
        contents.push(own);
    }
    contents.push(Object::Ref(after));
    Object::array_of(contents)
}

/// `pdf` made searchable: each page's `words` written over it as invisible text (rendering mode
/// 3, Helvetica with the Polish letters in its encoding's /Differences, each word stretched to
/// its box), after the page's own content wrapped in q … Q — an incremental update again.
/// Characters the encoding has not are "?".
pub fn add_text_layer(
    pdf: &[u8],
    pages: &[PageText],
    limits: &Limits,
) -> Result<Vec<u8>, AnnotateError> {
    if pages.is_empty() {
        return Ok(pdf.to_vec());
    }
    let mut doc = Document::new(pdf, limits);
    let t = target_of(pdf, &mut doc, limits)?;
    if pages
        .iter()
        .any(|p| p.page < 1 || p.page as usize > t.pages.len())
    {
        return Err(AnnotateError::Page);
    }
    let mut update = Update::new(pdf);
    let mut next = t.size;
    let font = Ref {
        num: next,
        generation: 0,
    };
    next = next.wrapping_add(1);
    update.object(font.num, 0, &serialized(&font_object(), 0));
    let open = Ref {
        num: next,
        generation: 0,
    };
    next = next.wrapping_add(1);
    update.object(open.num, 0, &stream_text("q"));
    for text in pages {
        let page = &t.pages[text.page as usize - 1];
        let words = Ref {
            num: next,
            generation: 0,
        };
        next = next.wrapping_add(1);
        update.object(
            words.num,
            0,
            &stream_text(&layer_content(&text.words, &page.box_)),
        );
        let mut changed: Dict = page.dict.dict().cloned().unwrap_or_default();
        let resources = resources_of(&mut doc, &page.dict);
        set(
            &mut changed,
            "Resources",
            with_layer_font(&mut doc, resources, font),
        );
        let contents = contents_around(&mut doc, &changed, open, words);
        set(&mut changed, "Contents", contents);
        update.object(
            page.ref_.num,
            page.ref_.generation,
            &serialized(&Object::dict_of(changed), 0),
        );
    }
    Ok(finished(pdf, &update, &doc.trailer(), next, t.prev))
}

// ---- reading the annotations back --------------------------------------------------------------

/// A text string's text ("" when `o` is none).
fn text_of(o: &Object) -> String {
    o.string().map(text_string).unwrap_or_default()
}

/// The annotation `item` of `page` (`None`: no dictionary with a /Subtype).
fn annotation_of(doc: &mut Document<'_>, item: &Object, page: &PageRef) -> Option<Annotation> {
    let a = doc.resolve(item);
    let subtype = get(a.dict(), "Subtype");
    let subtype = subtype.name()?;
    let rect = doc.resolve(&get(a.dict(), "Rect"));
    let contents = doc.resolve(&get(a.dict(), "Contents"));
    let author = doc.resolve(&get(a.dict(), "T"));
    Some(Annotation {
        page: 0,
        index: 0,
        kind: from_latin1(subtype),
        area: rect
            .array()
            .map_or_else(Rect::default, |r| fraction_of(r, &page.box_)),
        text: text_of(&contents),
        author: text_of(&author),
    })
}

/// The annotations of `pdf`, by page then in each page's order (an encrypted file: none).
pub fn read_annotations(pdf: &[u8], limits: &Limits) -> Vec<Annotation> {
    if find(pdf, b"%PDF", 0).is_none() {
        return Vec::new();
    }
    let mut doc = Document::new(pdf, limits);
    let trailer = doc.trailer();
    let Some(trailer) = trailer.dict() else {
        return Vec::new();
    };
    if !get(Some(trailer), "Encrypt").is_null() {
        return Vec::new();
    }
    let root = doc.resolve(&get(Some(trailer), "Root"));
    if root.dict().is_none() {
        return Vec::new();
    }
    let mut out: Vec<Annotation> = Vec::new();
    let pages = read_pages(&mut doc, limits, &root);
    for (i, page) in pages.iter().enumerate() {
        if out.len() >= limits.max_items {
            break;
        }
        let annots = doc.resolve(&get(page.dict.dict(), "Annots"));
        let list: Vec<Object> = annots.array().map(<[Object]>::to_vec).unwrap_or_default();
        for (k, item) in list.iter().enumerate() {
            if let Some(mut a) = annotation_of(&mut doc, item, page) {
                a.page = i + 1;
                a.index = k;
                out.push(a);
            }
        }
    }
    out
}
