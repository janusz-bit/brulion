//! The paper HTML ([`crate::paperhtml`]) as an Office Open XML word processing document, written
//! by Brulion (no Pandoc, no LibreOffice) — `docx_p.h`, `docx.cpp`: a ZIP with `word/document.xml`
//! (paragraphs; headings as the "heading 1…6" styles, code as "Source Code", quotes as "Quote";
//! lists with numbering — bullets, numbers that start where the note's do, checkboxes ☐ / ☑ of
//! tasks; bold, italic, strikeout, code, superscript and subscript, colours of dates and tags;
//! links to the web and mail as hyperlinks; tables with their header rows; pictures as embedded
//! PNG / JPEG media), `styles.xml`, `numbering.xml`, `settings.xml`, the relationships and the
//! document's properties. Word allows 63 columns: a wider table keeps its first 63 (a warning);
//! list levels deeper than nine are the ninth.

use std::collections::HashMap;

use brulion_tr::tr;
use brulion_util::unicode::{is_space, to_lower};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::docxtext::{
    APP_PROPERTIES, CONTENT_TYPES, CORE_HEAD, DOCUMENT_HEAD, DOCUMENT_RELS_HEAD, NUMBERING_HEAD,
    PACKAGE_RELS, SETTINGS, STYLES_HEAD, STYLES_TAIL,
};
use crate::files::FileEntry;
use crate::htmldom::{Document, Node, NodeKind};
use crate::paperhtml::{MAX_LIST_INDENT, PaperHtml};
use crate::papersize::PaperSize;
use crate::picturefile::picture_turn;
use crate::zip::{ZipWriteOptions, write_zip};

/// What a DOCX is written with.
#[derive(Debug, Clone, Default)]
pub struct DocxOptions {
    pub title: String,
    /// The document's creation time (`docProps/core.xml`) and the ZIP entries' time.
    pub created: Option<DateTime>,
    pub paper: PaperSize,
}

/// Word's limit of a table's columns.
pub const MAX_DOCX_COLUMNS: usize = 63;

const TWIPS_PER_CSS_PIXEL: f64 = 15.0; // 1440 per inch, 96 px per inch
const EMU_PER_CSS_PIXEL: f64 = 9525.0; // 914400 per inch

const BULLET_NUM: usize = 1;
const UNCHECKED_NUM: usize = 2;
const CHECKED_NUM: usize = 3;
const FIRST_ORDERED_NUM: usize = 4;

/// Text for XML: escaped, without the characters XML 1.0 forbids (control characters, U+FFFE /
/// U+FFFF).
fn xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{FFFE}' | '\u{FFFF}' => {}
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn is_external_link(href: &str) -> bool {
    let lower = to_lower(href);
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

const BOLD: u32 = 1;
const ITALIC: u32 = 2;
const STRIKE: u32 = 4;
const UNDERLINE: u32 = 8;
const MONO: u32 = 16;
const SUP: u32 = 32;
const SUB: u32 = 64;
/// Inside `<pre>`: white space kept, a paragraph a line.
const CODE: u32 = 128;

/// The paper style sheet (`paperdoc.cpp`'s `styleSheet()`) for the tags and classes the paper
/// document's HTML holds — Brulion's own HTML renderer writes it, notes bring no tags of their own
/// (docs/SYNTAX.md) —: what an element of that tag or class adds.
struct Rule {
    name: &'static str,
    flags: u32,
    color: &'static str,
    font_pt: f64,
    block_background: &'static str,
    align: &'static str,
}

const fn rule(
    name: &'static str,
    flags: u32,
    color: &'static str,
    font_pt: f64,
    block_background: &'static str,
    align: &'static str,
) -> Rule {
    Rule {
        name,
        flags,
        color,
        font_pt,
        block_background,
        align,
    }
}

const TAG_RULES: [Rule; 10] = [
    rule("b", BOLD, "", 0.0, "", ""),
    rule("strong", BOLD, "", 0.0, "", ""),
    rule("th", BOLD, "", 0.0, "f3eee2", ""),
    rule("i", ITALIC, "", 0.0, "", ""),
    rule("em", ITALIC, "", 0.0, "", ""),
    rule("s", STRIKE, "", 0.0, "", ""),
    rule("sup", SUP, "", 0.0, "", ""),
    rule("sub", SUB, "", 0.0, "", ""),
    rule("code", MONO, "", 0.0, "", ""),
    rule("pre", MONO | CODE, "", 9.0, "f3eee2", ""),
];

const CLASS_RULES: [Rule; 17] = [
    rule("link", 0, "2c6aa3", 0.0, "", ""),
    rule("missing", 0, "7a5ea3", 0.0, "", ""),
    rule("callout", 0, "", 0.0, "f6f2e8", ""),
    rule("callout-title", BOLD, "", 0.0, "", ""),
    rule("tags", 0, "2c6aa3", 0.0, "", ""),
    rule("chip", 0, "535a6a", 9.0, "", ""),
    rule("due", 0, "2b5f8f", 0.0, "", ""),
    rule("scheduled", 0, "6a4f93", 0.0, "", ""),
    rule("reminder", 0, "7a4f00", 0.0, "", ""),
    rule("alarm", BOLD, "7a4f00", 0.0, "", ""),
    rule("recurrence", 0, "2a6e44", 0.0, "", ""),
    rule("prop", 0, "535a6a", 9.0, "", ""),
    rule("cancelled", STRIKE, "535a6a", 0.0, "", ""),
    rule("done", 0, "535a6a", 0.0, "", ""),
    rule("footnote", 0, "535a6a", 0.0, "", ""),
    rule("embed-title", BOLD, "535a6a", 0.0, "", ""),
    rule("picture", 0, "", 0.0, "", "center"),
];

const BLOCK_TAGS: [&str; 19] = [
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "pre",
    "blockquote",
    "ul",
    "ol",
    "table",
    "hr",
    "body",
    "html",
    "figure",
    "figcaption",
];

/// A numbered list: the level it sits on and the number it starts at.
#[derive(Debug, Clone, Copy)]
struct OrderedList {
    level: usize,
    start: i32,
}

struct Writer<'a> {
    document: &'a PaperHtml,
    options: &'a DocxOptions,
    warnings: &'a mut Vec<String>,
    relations: String,
    next_relation: usize,
    links: HashMap<String, String>,
    media: Vec<FileEntry>,
    drawings: usize,
    /// The numbered lists: `w:numId` `FIRST_ORDERED_NUM` + index.
    ordered: Vec<OrderedList>,
}

/// What the cascade gives an element (the paper style sheet, its own style, its tag).
#[derive(Debug, Clone, Default)]
struct Context {
    flags: u32,
    /// Hex, lower case ("" none).
    color: String,
    /// An inline element's (char) background.
    background: String,
    block_background: String,
    /// 0: the default.
    font_pt: f64,
    href: String,
    heading: usize,
    quote: bool,
    align: String,
    page_break: bool,
}

impl Context {
    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }
}

#[derive(Debug, Clone)]
struct Run {
    c: Context,
    /// With \n for `<br>`.
    text: String,
    /// A picture's name (text empty).
    picture: String,
    /// A picture's (CSS px).
    size: (f64, f64),
}

#[derive(Debug, Clone)]
struct List {
    ordered: bool,
    start: i32,
    id: usize,
}

/// An item: `w:numId` (0 outside lists) and its level.
#[derive(Debug, Clone, Copy, Default)]
struct Item {
    id: usize,
    level: usize,
}

fn apply_rule(rule: &Rule, c: &mut Context) {
    c.flags |= rule.flags;
    if !rule.color.is_empty() {
        c.color = rule.color.to_owned();
    }
    if !rule.block_background.is_empty() {
        c.block_background = rule.block_background.to_owned();
    }
    if !rule.align.is_empty() {
        c.align = rule.align.to_owned();
    }
    if rule.font_pt > 0.0 {
        c.font_pt = rule.font_pt;
    }
}

fn lower(s: &str) -> String {
    to_lower(s.trim_matches(is_space))
}

/// The style sheet's and the element's own properties over `c`.
fn apply(n: &Node, c: &mut Context, block: bool) {
    for rule in &TAG_RULES {
        if n.name == rule.name {
            apply_rule(rule, c);
        }
    }
    apply_special_tags(n, c);
    apply_classes(n, c);
    if let Some(a) = n.attribute("align") {
        c.align = lower(a);
    }
    if let Some(css) = n.attribute("style") {
        apply_style(css, c, block);
    }
}

fn apply_classes(n: &Node, c: &mut Context) {
    let classes: Vec<&str> = n
        .attribute("class")
        .unwrap_or("")
        .split(' ')
        .filter(|s| !s.is_empty())
        .collect();
    for rule in &CLASS_RULES {
        if classes.contains(&rule.name) {
            apply_rule(rule, c);
        }
    }
    if n.name == "div" && classes.contains(&"math") {
        c.align = "center".to_owned();
    }
}

/// h1 … h6's level, 0 for any other tag.
fn heading_level(t: &str) -> usize {
    ["h1", "h2", "h3", "h4", "h5", "h6"]
        .iter()
        .position(|h| *h == t)
        .map_or(0, |i| i + 1)
}

/// The tags with more than the rules' properties: links, headings, quotes.
fn apply_special_tags(n: &Node, c: &mut Context) {
    let t = n.name.as_str();
    if t == "a"
        && let Some(href) = n.attribute("href")
    {
        c.href = href.to_owned();
        c.color = "2c6aa3".to_owned();
        c.flags |= UNDERLINE;
    } else if heading_level(t) > 0 {
        c.heading = heading_level(t);
        c.flags |= BOLD;
    } else if t == "blockquote" {
        c.color = "535a6a".to_owned();
        c.quote = true; // (the paper HTML's quotes are one level: "> >" is one quote)
    }
}

/// An element's style attribute: the declarations the paper HTML writes (a tag's tint, a highlight,
/// alignment, the page break before each note after the first).
fn apply_style(css: &str, c: &mut Context, block: bool) {
    for decl in css.split(';') {
        let (prop, value) = match decl.find(':') {
            Some(colon) => (lower(&decl[..colon]), lower(&decl[colon + 1..])),
            None => (lower(""), lower(decl)),
        };
        match prop.as_str() {
            "background-color" => {
                let hex = css_hex(&value);
                if block {
                    c.block_background = hex;
                } else {
                    c.background = hex;
                }
            }
            "text-align" => c.align = value,
            "page-break-before" => c.page_break = value == "always",
            _ => {}
        }
    }
}

/// A colour of the paper HTML's (`#rrggbb`, or `rgba(r,g,b,a)`: a tag's tint, a highlight) as hex,
/// over the white page — Word has no transparency (alpha in Qt's whole 1/255 steps: the colours
/// `QTextDocument` gave).
fn css_hex(value: &str) -> String {
    if let Some(hex) = value.strip_prefix('#') {
        return hex.to_owned();
    }
    let inner = value
        .get(5..value.len().saturating_sub(1).max(5))
        .unwrap_or("");
    let parts: Vec<&str> = inner.split(',').collect();
    let part = |k: usize| parts.get(k).copied().unwrap_or("").trim_matches(is_space);
    let alpha = part(3).parse::<f64>().unwrap_or(0.0).clamp(0.0, 1.0);
    let a = f64::from((alpha * 255.0) as i32) / 255.0;
    let mut flat = String::new();
    for k in 0..3 {
        let channel = part(k).parse::<i32>().unwrap_or(0).clamp(0, 255);
        let v = q_round(255.0 - f64::from(255 - channel) * a);
        flat.push_str(&format!("{v:02x}"));
    }
    flat
}

/// Qt's `qRound`: halves away from zero.
fn q_round(d: f64) -> i64 {
    if d >= 0.0 {
        (d + 0.5) as i64
    } else {
        (d - 0.5) as i64
    }
}

fn is_block(t: &str) -> bool {
    BLOCK_TAGS.contains(&t)
}

fn paragraph_style(c: &Context) -> String {
    if c.heading > 0 {
        return format!("Heading{}", c.heading);
    }
    if c.has(CODE) {
        return "SourceCode".to_owned();
    }
    String::from(if c.quote { "Quote" } else { "" })
}

fn run_properties(c: &Context, link: bool, heading: bool) -> String {
    let out = format!(
        "{}{}{}{}{}{}",
        run_style(c, link),
        toggles(c, link, heading),
        run_colour(c, link),
        run_size(c, heading),
        run_shading(c),
        vertical_alignment(c)
    );
    if out.is_empty() {
        String::new()
    } else {
        format!("<w:rPr>{out}</w:rPr>")
    }
}

fn run_style(c: &Context, link: bool) -> String {
    if link {
        return "<w:rStyle w:val=\"Hyperlink\"/>".to_owned();
    }
    if c.has(MONO) {
        "<w:rStyle w:val=\"VerbatimChar\"/>".to_owned()
    } else {
        String::new()
    }
}

/// Bold, italic, strike-through, underline — not a heading's bold nor a hyperlink's underline
/// (their styles have them).
fn toggles(c: &Context, link: bool, heading: bool) -> String {
    let mut flags = c.flags;
    if heading {
        flags &= !BOLD;
    }
    if link {
        flags &= !UNDERLINE;
    }
    let mut out = String::new();
    for (flag, xml) in [
        (BOLD, "<w:b/>"),
        (ITALIC, "<w:i/>"),
        (STRIKE, "<w:strike/>"),
        (UNDERLINE, "<w:u w:val=\"single\"/>"),
    ] {
        if flags & flag != 0 {
            out.push_str(xml);
        }
    }
    out
}

fn run_colour(c: &Context, link: bool) -> String {
    if link || c.color.is_empty() || c.color == "1f2430" {
        // (the text's own colour)
        return String::new();
    }
    format!("<w:color w:val=\"{}\"/>", c.color.to_uppercase())
}

fn run_size(c: &Context, heading: bool) -> String {
    if heading || c.font_pt == 0.0 {
        // (the style sheet's smaller sizes: 9 pt)
        return String::new();
    }
    format!("<w:sz w:val=\"{}\"/>", q_round(c.font_pt * 2.0))
}

fn run_shading(c: &Context) -> String {
    if c.has(MONO) || c.background.is_empty() {
        // (code's character style has its own)
        return String::new();
    }
    format!(
        "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
        c.background.to_uppercase()
    )
}

fn vertical_alignment(c: &Context) -> String {
    if c.has(SUP) {
        return "<w:vertAlign w:val=\"superscript\"/>".to_owned();
    }
    if c.has(SUB) {
        "<w:vertAlign w:val=\"subscript\"/>".to_owned()
    } else {
        String::new()
    }
}

/// `raw` with HTML's white space collapsed: runs of spaces one space, none at a line's start
/// (`at_start`).
fn collapsed(raw: &str, at_start: bool) -> String {
    let mut t = String::new();
    for ch in raw.chars() {
        if !matches!(ch, ' ' | '\t' | '\n' | '\r') {
            t.push(ch);
            continue;
        }
        let nothing_to_separate = if t.is_empty() {
            at_start
        } else {
            t.ends_with(' ')
        };
        if !nothing_to_separate {
            t.push(' ');
        }
    }
    t
}

/// The paper HTML's tree read into Word paragraphs.
struct TreeBody<'d> {
    doc: &'d Document,
    open: bool,
    block: Context,
    container: Context,
    runs: Vec<Run>,
    lists: Vec<List>,
    item: Item,
}

struct Rows {
    rows: Vec<usize>,
    header: usize,
    columns: usize,
}

impl<'d> TreeBody<'d> {
    fn new(doc: &'d Document) -> TreeBody<'d> {
        TreeBody {
            doc,
            open: false,
            block: Context::default(),
            container: Context::default(),
            runs: Vec::new(),
            lists: Vec::new(),
            item: Item::default(),
        }
    }

    fn write(&mut self, w: &mut Writer) -> String {
        let mut out = String::new();
        let root = Context {
            color: "1f2430".to_owned(),
            ..Context::default()
        };
        // (<body> a block: its end wrote the last paragraph)
        let doc = self.doc;
        self.children(doc.node(0), &root, &mut out, w);
        out
    }

    // --- paragraphs

    fn flush(&mut self, out: &mut String, w: &mut Writer) {
        if !self.open {
            return;
        }
        self.open = false;
        self.take_checkbox();
        let runs = std::mem::take(&mut self.runs);
        let block = self.block.clone();
        self.write_paragraph(&block, &runs, out, w);
    }

    /// A task: its checkbox (the item's first characters) as the item's marker.
    fn take_checkbox(&mut self) {
        if self.item.id == 0 {
            return;
        }
        let Some(first) = self.runs.first_mut() else {
            return;
        };
        if !first.picture.is_empty() {
            return;
        }
        let checked = first.text.starts_with("☑ ");
        if checked || first.text.starts_with("☐ ") {
            first.text.replace_range(.."☑ ".len(), "");
            self.item.id = if checked { CHECKED_NUM } else { UNCHECKED_NUM };
        }
    }

    fn start(&mut self, c: &Context, out: &mut String, w: &mut Writer) {
        self.flush(out, w);
        self.block = c.clone();
        self.open = true;
    }

    fn open_paragraph(&mut self, out: &mut String, w: &mut Writer) {
        if !self.open {
            let container = self.container.clone();
            self.start(&container, out, w);
        }
    }

    /// A quote's indent: the style sheet's 18 px margin (a list item's is its numbering's, code's
    /// none).
    fn indent(&self, c: &Context) -> String {
        if self.item.id != 0 || !c.quote || c.has(CODE) {
            return String::new();
        }
        format!(
            "<w:ind w:left=\"{}\"/>",
            (18.0 * TWIPS_PER_CSS_PIXEL) as i64
        )
    }

    fn paragraph_properties(&self, c: &Context) -> String {
        let mut properties = String::new();
        let style = paragraph_style(c);
        if !style.is_empty() {
            properties.push_str(&format!("<w:pStyle w:val=\"{style}\"/>"));
        }
        if c.page_break {
            properties.push_str("<w:pageBreakBefore/>");
        }
        if self.item.id != 0 {
            properties.push_str(&format!(
                "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>",
                self.item.level, self.item.id
            ));
        }
        if !c.block_background.is_empty() && style.is_empty() {
            properties.push_str(&format!(
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
                c.block_background.to_uppercase()
            ));
        }
        properties.push_str(&self.indent(c));
        if c.align == "center" || c.align == "right" {
            properties.push_str(&format!("<w:jc w:val=\"{}\"/>", c.align));
        }
        properties
    }

    fn write_paragraph(&mut self, c: &Context, runs: &[Run], out: &mut String, w: &mut Writer) {
        let properties = self.paragraph_properties(c);
        out.push_str("<w:p>");
        if !properties.is_empty() {
            out.push_str(&format!("<w:pPr>{properties}</w:pPr>"));
        }
        for r in runs {
            self.write_run(r, c.heading > 0, out, w);
        }
        out.push_str("</w:p>");
        self.item = Item::default();
    }

    fn write_run(&self, r: &Run, heading: bool, out: &mut String, w: &mut Writer) {
        if !r.picture.is_empty() {
            out.push_str(&w.drawing(&r.picture, r.size));
            return;
        }
        let link = is_external_link(&r.c.href);
        let r_pr = run_properties(&r.c, link, heading);
        let mut runs = String::new();
        let mut pending = String::new();
        let flush_text = |runs: &mut String, pending: &mut String| {
            if !pending.is_empty() {
                runs.push_str(&format!(
                    "<w:r>{r_pr}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
                    xml_text(pending)
                ));
            }
            pending.clear();
        };
        for ch in r.text.chars() {
            if ch == '\n' || ch == '\t' {
                flush_text(&mut runs, &mut pending);
                runs.push_str(&format!(
                    "<w:r>{r_pr}{}</w:r>",
                    if ch == '\n' { "<w:br/>" } else { "<w:tab/>" }
                ));
            } else {
                pending.push(ch);
            }
        }
        flush_text(&mut runs, &mut pending);
        if link {
            out.push_str(&format!(
                "<w:hyperlink r:id=\"{}\" w:history=\"1\">{runs}</w:hyperlink>",
                w.link_relation(&r.c.href)
            ));
        } else {
            out.push_str(&runs);
        }
    }

    fn text(&mut self, raw: &str, c: &Context, out: &mut String, w: &mut Writer) {
        if !c.has(CODE) {
            let t = collapsed(raw, self.at_start());
            if !t.is_empty() {
                self.open_paragraph(out, w);
                self.append(&t, c);
            }
            return;
        }
        // (<pre>: each line a paragraph of its own.)
        self.open_paragraph(out, w);
        for (k, line) in raw.split('\n').enumerate() {
            if k > 0 {
                let block = self.block.clone();
                self.start(&block, out, w);
            }
            self.append(line, c);
        }
    }

    /// Is the paragraph so far empty or ending in white space (where a space shows nothing)?
    fn at_start(&self) -> bool {
        for r in self.runs.iter().rev() {
            if !r.picture.is_empty() {
                return false;
            }
            if !r.text.is_empty() {
                return r.text.ends_with(' ') || r.text.ends_with('\n');
            }
        }
        true
    }

    fn append(&mut self, t: &str, c: &Context) {
        if t.is_empty() {
            return;
        }
        if let Some(last) = self.runs.last_mut()
            && last.picture.is_empty()
            && same_run(&last.c, c)
        {
            last.text.push_str(t);
            return;
        }
        self.runs.push(Run {
            c: c.clone(),
            text: t.to_owned(),
            picture: String::new(),
            size: (0.0, 0.0),
        });
    }

    // --- the walk

    fn children(&mut self, n: &Node, c: &Context, out: &mut String, w: &mut Writer) {
        for &ch in &n.children {
            self.walk(ch, c.clone(), out, w);
        }
    }

    fn walk(&mut self, index: usize, mut c: Context, out: &mut String, w: &mut Writer) {
        let doc = self.doc;
        let n = doc.node(index);
        if n.kind == NodeKind::Text {
            self.text(&n.text, &c, out, w);
            return;
        }
        let t = n.name.as_str();
        let block = is_block(t);
        apply(n, &mut c, block);
        match t {
            "br" => self.line_break(&c, out, w),
            "img" => self.picture(n, &c, out, w),
            "hr" => out.push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BDB6A6\"/></w:pBdr></w:pPr></w:p>"),
            "table" => self.table(n, &c, out, w),
            "ul" | "ol" => self.list_element(n, &c, out, w),
            _ if block => self.block_element(n, &c, out, w),
            _ => self.children(n, &c, out, w),
        }
    }

    fn line_break(&mut self, c: &Context, out: &mut String, w: &mut Writer) {
        self.open_paragraph(out, w);
        self.append("\n", c);
    }

    fn picture(&mut self, n: &Node, c: &Context, out: &mut String, w: &mut Writer) {
        self.open_paragraph(out, w);
        let number = |name: &str| {
            n.attribute(name)
                .unwrap_or("")
                .parse::<f64>()
                .unwrap_or(0.0)
        };
        self.runs.push(Run {
            c: c.clone(),
            text: String::new(),
            picture: n.attribute("src").unwrap_or("").to_owned(),
            size: (number("width"), number("height")),
        });
    }

    fn list_element(&mut self, n: &Node, c: &Context, out: &mut String, w: &mut Writer) {
        self.lists.push(List {
            ordered: n.name == "ol",
            start: n
                .attribute("start")
                .unwrap_or("1")
                .parse::<i32>()
                .unwrap_or(0)
                .max(1),
            id: 0,
        });
        self.children(n, c, out, w);
        self.lists.pop();
        self.flush(out, w);
    }

    /// A block of its own (li: an item of the innermost list; the paper HTML has no other).
    fn block_element(&mut self, n: &Node, c: &Context, out: &mut String, w: &mut Writer) {
        let saved = self.container.clone();
        self.flush(out, w);
        self.container = c.clone();
        if n.name == "li" {
            self.start_item(c, w);
        }
        self.children(n, c, out, w);
        self.flush(out, w);
        self.container = saved;
    }

    /// An item's paragraph (`block_element` has written the one before it) and its numbering.
    fn start_item(&mut self, c: &Context, w: &mut Writer) {
        self.block = c.clone();
        self.open = true;
        let depth = self.lists.len();
        let Some(list) = self.lists.last_mut() else {
            return;
        };
        let level = (depth - 1).min(MAX_LIST_INDENT - 1);
        if list.ordered && list.id == 0 {
            list.id = FIRST_ORDERED_NUM + w.ordered.len();
            w.ordered.push(OrderedList {
                level,
                start: list.start,
            });
        }
        self.item = Item {
            id: if list.ordered { list.id } else { BULLET_NUM },
            level,
        };
    }

    // --- tables (the paper HTML's: <thead> with the header row, <tbody>, cells without spans)

    fn rows_of(&self, t: &Node) -> Rows {
        let mut r = Rows {
            rows: Vec::new(),
            header: 0,
            columns: 0,
        };
        for &ch in &t.children {
            let part = self.doc.node(ch);
            for &row in &part.children {
                if (part.is_element("thead") || part.is_element("tbody"))
                    && self.doc.node(row).is_element("tr")
                {
                    r.rows.push(row);
                    r.columns = r.columns.max(self.cells_of(self.doc.node(row)).len());
                    r.header += usize::from(part.is_element("thead"));
                }
            }
        }
        r
    }

    fn cells_of(&self, row: &Node) -> Vec<usize> {
        row.children
            .iter()
            .copied()
            .filter(|&ch| self.doc.node(ch).is_element("td") || self.doc.node(ch).is_element("th"))
            .collect()
    }

    fn table(&mut self, t: &Node, c: &Context, out: &mut String, w: &mut Writer) {
        self.flush(out, w);
        let rows = self.rows_of(t);
        let shown = rows.columns.min(MAX_DOCX_COLUMNS);
        if rows.columns > MAX_DOCX_COLUMNS {
            w.warnings.push(tr!(
                "IoMessages",
                "A table has more columns than Word allows: only its first %1 are in the document.",
                MAX_DOCX_COLUMNS
            ));
        }
        let column_width = ((w.document.text_width() * TWIPS_PER_CSS_PIXEL) as i64
            / i64::try_from(shown.max(1)).unwrap_or(1))
        .max(1);
        let border = "w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BDB6A6\"";
        out.push_str(&format!(
            "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders><w:top {border}/><w:left {border}/><w:bottom {border}/><w:right {border}/><w:insideH {border}/><w:insideV {border}/></w:tblBorders><w:tblCellMar><w:left w:w=\"80\" w:type=\"dxa\"/><w:right w:w=\"80\" w:type=\"dxa\"/></w:tblCellMar><w:tblLook w:val=\"04A0\" w:firstRow=\"1\" w:lastRow=\"0\" w:firstColumn=\"0\" w:lastColumn=\"0\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>"
        ));
        for _ in 0..shown {
            out.push_str(&format!("<w:gridCol w:w=\"{column_width}\"/>"));
        }
        out.push_str("</w:tblGrid>");
        for (r, &row) in rows.rows.iter().enumerate() {
            self.table_row(
                self.doc.node(row),
                r < rows.header,
                shown,
                column_width,
                c,
                out,
                w,
            );
        }
        out.push_str("</w:tbl>");
    }

    #[allow(clippy::too_many_arguments)]
    fn table_row(
        &self,
        row: &Node,
        header: bool,
        shown: usize,
        column_width: i64,
        c: &Context,
        out: &mut String,
        w: &mut Writer,
    ) {
        out.push_str(if header {
            "<w:tr><w:trPr><w:tblHeader/></w:trPr>"
        } else {
            "<w:tr>"
        });
        let cells = self.cells_of(row);
        for col in 0..shown {
            out.push_str(&format!(
                "<w:tc><w:tcPr><w:tcW w:w=\"{column_width}\" w:type=\"dxa\"/>"
            ));
            if header {
                out.push_str("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3EEE2\"/>");
            }
            out.push_str("</w:tcPr>");
            match cells.get(col) {
                Some(&cell) => out.push_str(&self.cell_content(self.doc.node(cell), c.clone(), w)),
                None => out.push_str("<w:p/>"),
            }
            out.push_str("</w:tc>");
        }
        out.push_str("</w:tr>");
    }

    /// A cell's paragraphs, written by a reader of its own (Word needs at least one).
    fn cell_content(&self, cell: &Node, mut c: Context, w: &mut Writer) -> String {
        let mut content = String::new();
        let mut inner = TreeBody::new(self.doc);
        inner.lists = self.lists.clone();
        apply(cell, &mut c, true);
        inner.container = c.clone();
        inner.children(cell, &c, &mut content, w);
        inner.flush(&mut content, w);
        if content.ends_with("</w:p>") {
            content
        } else {
            content + "<w:p/>"
        }
    }
}

/// Do two pieces of a paragraph look alike in Word (one run)?
fn same_run(a: &Context, b: &Context) -> bool {
    a.href == b.href && run_properties(a, false, false) == run_properties(b, false, false)
}

impl Writer<'_> {
    fn link_relation(&mut self, href: &str) -> String {
        if let Some(id) = self.links.get(href) {
            return id.clone();
        }
        let id = format!("rId{}", self.next_relation);
        self.next_relation += 1;
        self.relations.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            xml_text(href)
        ));
        self.links.insert(href.to_owned(), id.clone());
        id
    }

    /// A picture of the document by its resource name (each shown picture has one of its own), at
    /// `size` CSS px (its `<img>`'s width and height).
    fn drawing(&mut self, name: &str, size: (f64, f64)) -> String {
        let Some(picture) = self.document.pictures().get(name) else {
            return String::new();
        };
        if picture.data.is_empty() {
            return String::new();
        }
        let relation = format!("rId{}", self.next_relation);
        self.next_relation += 1;
        let file = format!(
            "image{}{}",
            self.media.len() + 1,
            if picture.format == "jpeg" {
                ".jpeg"
            } else {
                ".png"
            }
        );
        self.media.push(FileEntry::new(
            format!("word/media/{file}"),
            picture.data.clone(),
        ));
        self.relations.push_str(&format!(
            "<Relationship Id=\"{relation}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{file}\"/>"
        ));
        // (A picture embedded as it is with an EXIF orientation: the shape turned — both extents
        // its pixels', the effect extent the room the turned picture takes on the line.)
        let turn = picture_turn(picture.orientation);
        let shown_x = ((size.0 * EMU_PER_CSS_PIXEL).round() as i64).max(1);
        let shown_y = ((size.1 * EMU_PER_CSS_PIXEL).round() as i64).max(1);
        let cx = if turn.sideways() { shown_y } else { shown_x };
        let cy = if turn.sideways() { shown_x } else { shown_y };
        let effect = if turn.sideways() {
            format!(
                "<wp:effectExtent l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"/>",
                (shown_x - shown_y) / 2,
                (shown_y - shown_x) / 2,
                (shown_x - shown_y) / 2,
                (shown_y - shown_x) / 2
            )
        } else {
            String::new()
        };
        let mut xfrm = "<a:xfrm".to_owned();
        if turn.degrees != 0 {
            xfrm.push_str(&format!(" rot=\"{}\"", i64::from(turn.degrees) * 60000));
        }
        if turn.flip {
            xfrm.push_str(" flipH=\"1\"");
        }
        xfrm.push('>');
        self.drawings += 1;
        let id = self.drawings;
        format!(
            "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/>{effect}<wp:docPr id=\"{id}\" name=\"Picture {id}\" descr=\"{}\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"Picture {id}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{relation}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>{xfrm}<a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>",
            xml_text(&picture.alt)
        )
    }

    fn run(&mut self) -> Vec<u8> {
        let doc = Document::parse(self.document.html(), 256);
        let body = TreeBody::new(&doc).write(self);
        let letter = self.options.paper == PaperSize::Letter; // else A4; the page's size in twips below
        let document = format!(
            "{DOCUMENT_HEAD}{body}<w:sectPr><w:pgSz w:w=\"{}\" w:h=\"{}\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
            if letter { 12240 } else { 11906 },
            if letter { 15840 } else { 16838 }
        );
        let mut entries = vec![
            FileEntry::new("[Content_Types].xml", CONTENT_TYPES.as_bytes().to_vec()),
            FileEntry::new("_rels/.rels", PACKAGE_RELS.as_bytes().to_vec()),
            FileEntry::new("docProps/core.xml", self.core_properties().into_bytes()),
            FileEntry::new("docProps/app.xml", APP_PROPERTIES.as_bytes().to_vec()),
            FileEntry::new("word/document.xml", document.into_bytes()),
            FileEntry::new("word/styles.xml", styles().into_bytes()),
            FileEntry::new("word/numbering.xml", self.numbering().into_bytes()),
            FileEntry::new("word/settings.xml", SETTINGS.as_bytes().to_vec()),
            FileEntry::new(
                "word/_rels/document.xml.rels",
                format!("{DOCUMENT_RELS_HEAD}{}</Relationships>", self.relations).into_bytes(),
            ),
        ];
        entries.append(&mut self.media);
        // Every entry deflated: LibreOffice refuses a package with stored entries that have data
        // descriptors (what the writer gives pictures it stores).
        write_zip(
            &entries,
            &ZipWriteOptions {
                store_compressed_formats: false,
                modified: self.options.created,
                ..ZipWriteOptions::default()
            },
        )
    }

    fn core_properties(&self) -> String {
        let mut out = format!("{CORE_HEAD}{}</dc:title>", xml_text(&self.options.title));
        if let Some(created) = self.options.created {
            // (a local time: the system's zone, as the C++'s `toUTC()`)
            let utc = created
                .to_zoned_datetime(TimeZone::system())
                .map_or(created, |z| z.with_time_zone(TimeZone::UTC).datetime());
            let when = format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                utc.year(),
                utc.month(),
                utc.day(),
                utc.hour(),
                utc.minute(),
                utc.second()
            );
            out.push_str(&format!(
                "<dcterms:created xsi:type=\"dcterms:W3CDTF\">{when}</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{when}</dcterms:modified>"
            ));
        }
        out.push_str("</cp:coreProperties>");
        out
    }

    fn numbering(&self) -> String {
        let symbols = "Segoe UI Symbol"; // has the checkboxes
        let mut out = NUMBERING_HEAD.to_owned();
        out.push_str(&abstract_num(
            0,
            "bullet",
            |level| ["•", "◦", "▪"][level % 3].to_owned(),
            "",
        ));
        out.push_str(&abstract_num(
            1,
            "decimal",
            |level| format!("%{}.", level + 1),
            "",
        ));
        out.push_str(&abstract_num(2, "bullet", |_| "☐".to_owned(), symbols));
        out.push_str(&abstract_num(3, "bullet", |_| "☑".to_owned(), symbols));
        out.push_str(
            "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"2\"/></w:num><w:num w:numId=\"3\"><w:abstractNumId w:val=\"3\"/></w:num>",
        );
        for (i, list) in self.ordered.iter().enumerate() {
            out.push_str(&format!(
                "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"{}\"><w:startOverride w:val=\"{}\"/></w:lvlOverride></w:num>",
                FIRST_ORDERED_NUM + i,
                list.level,
                list.start
            ));
        }
        out.push_str("</w:numbering>");
        out
    }
}

fn styles() -> String {
    let mut headings = String::new();
    const SIZES: [i32; 6] = [36, 30, 26, 23, 21, 21];
    for level in 1..=6usize {
        headings.push_str(&format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{level}\"><w:name w:val=\"heading {level}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before=\"{}\" w:after=\"100\"/><w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"1F2430\"/><w:sz w:val=\"{}\"/></w:rPr></w:style>",
            if level <= 2 { 280 } else { 200 },
            level - 1,
            SIZES[level - 1]
        ));
    }
    format!("{STYLES_HEAD}{headings}{STYLES_TAIL}")
}

/// Abstract numbering `id`: nine levels of `format` ("bullet", "decimal") whose text is
/// `text(level)`, in font `font` (none: the paragraph's).
fn abstract_num(id: usize, format: &str, text: fn(usize) -> String, font: &str) -> String {
    let run_font = if font.is_empty() {
        String::new()
    } else {
        format!("<w:rPr><w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:cs=\"{font}\"/></w:rPr>")
    };
    let mut out = format!(
        "<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"
    );
    for i in 0..9usize {
        out.push_str(&format!(
            "<w:lvl w:ilvl=\"{i}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{format}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr>{run_font}</w:lvl>",
            text(i),
            720 * (i + 1)
        ));
    }
    out.push_str("</w:abstractNum>");
    out
}

/// The DOCX of the paper HTML `document`; problems (a table too wide for Word) are appended to
/// `warnings`.
pub fn write_docx(
    document: &PaperHtml,
    options: &DocxOptions,
    warnings: &mut Vec<String>,
) -> Vec<u8> {
    Writer {
        document,
        options,
        warnings,
        relations: String::new(),
        next_relation: 10,
        links: HashMap::new(),
        media: Vec::new(),
        drawings: 0,
        ordered: Vec::new(),
    }
    .run()
}
