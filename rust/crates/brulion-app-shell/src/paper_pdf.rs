//! Pure-Rust PDF 1.4 Paper Renderer (`#![forbid(unsafe_code)]`) implementing
//! [`brulion_io::paperdoc::PaperRenderer`].
//!
//! Shared between `brulion-app-shell` (WASM browser export & `ContentExportDialog`) and
//! `src-tauri` (native PDF export) so every platform generates real multi-page vector `.pdf`
//! documents with A4/Letter/Legal/A5 layouts, configurable margins, optional Table of Contents,
//! page numbers, headings, task checkboxes, code blocks, tables, and embedded JPEG images.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;

use brulion_io::htmldom::{Document as HtmlDoc, NodeKind};
use brulion_io::paperdoc::{
    PaperDocument, PaperPicture, PaperRenderer, RenderedPdf, SharedRenderer,
};
use brulion_io::paperhtml::{CHECKED_MARK, UNCHECKED_MARK};
use brulion_io::paperpicture::PicturePreparer;
use flate2::Compression;
use flate2::write::ZlibEncoder;

/// Configurable options for [`PaperPdfRenderer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaperPdfOptions {
    /// Override page margins in millimetres (`None` keeps the `PaperLayout` default of 20 mm).
    pub margin_mm: Option<f64>,
    /// Prepend a Table of Contents page listing every heading with its target page number.
    pub include_toc: bool,
    /// Render `"n / N"` page numbers centered in the bottom margin when there is > 1 page (or always).
    pub page_numbers: bool,
}

impl Default for PaperPdfOptions {
    fn default() -> Self {
        Self {
            margin_mm: None,
            include_toc: false,
            page_numbers: true,
        }
    }
}

/// Pure-Rust implementation of [`PaperRenderer`] emitting compressed PDF 1.4 documents.
#[derive(Debug, Clone, Default)]
pub struct PaperPdfRenderer {
    pub options: PaperPdfOptions,
}

impl PaperPdfRenderer {
    pub fn new(options: PaperPdfOptions) -> Self {
        Self { options }
    }

    pub fn shared(options: PaperPdfOptions) -> SharedRenderer {
        Rc::new(Self::new(options))
    }
}

impl PaperRenderer for PaperPdfRenderer {
    fn picture_preparer(&self) -> Option<PicturePreparer> {
        None
    }

    fn render_pdf(&self, document: &PaperDocument) -> Option<RenderedPdf> {
        Some(render_paper_document_to_pdf(document, self.options))
    }
}

// ---- Intermediate layout blocks extracted from PaperHtml ----------------------------------------

#[derive(Debug, Clone)]
enum PdfBlock {
    PageBreak,
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        text: String,
        indent_pt: f64,
    },
    ListItem {
        marker: String,
        text: String,
        indent_pt: f64,
    },
    Blockquote {
        text: String,
        indent_pt: f64,
    },
    CodeBlock {
        lines: Vec<String>,
        indent_pt: f64,
    },
    Table {
        rows: Vec<Vec<String>>,
        has_header: bool,
    },
    HorizontalRule,
    Image {
        resource: String,
        alt: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FontSlot {
    Regular,
    Bold,
    Italic,
    Mono,
}

impl FontSlot {
    const fn pdf_name(self) -> &'static str {
        match self {
            Self::Regular => "/F1",
            Self::Bold => "/F2",
            Self::Italic => "/F3",
            Self::Mono => "/F4",
        }
    }

    const fn avg_char_width_factor(self) -> f64 {
        match self {
            Self::Regular => 0.50,
            Self::Bold => 0.54,
            Self::Italic => 0.50,
            Self::Mono => 0.60,
        }
    }
}

#[derive(Debug, Clone)]
struct TocEntry {
    level: u8,
    title: String,
    page_number: usize,
}

#[derive(Debug, Clone)]
struct EmbeddedImage {
    pdf_name: String,
    width_px: u32,
    height_px: u32,
    data: Vec<u8>,
}

/// Renders a [`PaperDocument`] directly into a valid PDF 1.4 binary document.
pub fn render_paper_document_to_pdf(
    document: &PaperDocument,
    options: PaperPdfOptions,
) -> RenderedPdf {
    let (page_w, page_h) = document.layout().page_points();
    let margin_mm = options
        .margin_mm
        .unwrap_or(document.layout().margin_millimetres)
        .clamp(8.0, 50.0);
    let margin_pt = margin_mm / 25.4 * 72.0;

    let html_doc = HtmlDoc::parse(document.paper_html().html(), 128);
    let mut blocks = Vec::new();
    let root = html_doc.find("body", 0).unwrap_or(0);
    collect_blocks(&html_doc, root, 0.0, &mut blocks);

    if blocks.is_empty() && !document.title().is_empty() {
        blocks.push(PdfBlock::Heading {
            level: 1,
            text: document.title().to_string(),
        });
    }

    let mut warnings = Vec::new();
    let embedded_images = prepare_jpeg_images(document.pictures(), &mut warnings);

    let mut layouter = PageLayouter::new(page_w, page_h, margin_pt, &embedded_images);
    layouter.layout_blocks(&blocks);

    let mut toc_entries = std::mem::take(&mut layouter.toc_entries);
    let mut pages = layouter.finish();

    if options.include_toc && !toc_entries.is_empty() {
        let toc_pages = build_toc_pages(page_w, page_h, margin_pt, &toc_entries);
        let offset = toc_pages.len();
        for entry in &mut toc_entries {
            entry.page_number += offset;
        }
        // Re-render TOC pages with adjusted final page numbers.
        let final_toc_pages = build_toc_pages(page_w, page_h, margin_pt, &toc_entries);
        let mut combined = final_toc_pages;
        combined.extend(pages);
        pages = combined;
    }

    if pages.is_empty() {
        pages.push(String::new());
    }

    let total_pages = pages.len();
    if options.page_numbers && total_pages > 1 {
        for (idx, stream) in pages.iter_mut().enumerate() {
            let label = format!("{} / {}", idx + 1, total_pages);
            let label_width = estimate_text_width(&label, 9.0, FontSlot::Regular);
            let x = ((page_w - label_width) / 2.0).max(margin_pt);
            let y = (margin_pt * 0.45).max(18.0);
            stream.push_str(&format!(
                "q 0.45 0.45 0.48 rg BT /F1 9 Tf 1 0 0 1 {x:.2} {y:.2} Tm ({}) Tj ET Q\n",
                encode_pdf_string(&label)
            ));
        }
    }

    let data = write_pdf_document(document.title(), page_w, page_h, &pages, &embedded_images);
    RenderedPdf {
        data,
        pages: total_pages,
        warnings,
    }
}

// ---- HTML DOM -> PDF Block extraction -----------------------------------------------------------

fn collect_blocks(doc: &HtmlDoc, idx: usize, indent_pt: f64, out: &mut Vec<PdfBlock>) {
    let node = doc.node(idx);
    if node.kind == NodeKind::Text {
        let trimmed = normalize_inline_ws(&node.text);
        if !trimmed.is_empty() {
            out.push(PdfBlock::Paragraph {
                text: trimmed,
                indent_pt,
            });
        }
        return;
    }

    let tag = node.name.as_str();
    if matches!(tag, "head" | "style" | "script" | "title" | "meta" | "link") {
        return;
    }

    if let Some(style) = node.attribute("style")
        && style
            .to_ascii_lowercase()
            .replace(' ', "")
            .contains("page-break-before:always")
        && !out.is_empty()
    {
        out.push(PdfBlock::PageBreak);
    }

    match tag {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = tag[1..].parse::<u8>().unwrap_or(2).clamp(1, 4);
            let text = normalize_inline_ws(&doc.text_of(idx));
            if !text.is_empty() {
                out.push(PdfBlock::Heading { level, text });
            }
        }
        "hr" => out.push(PdfBlock::HorizontalRule),
        "pre" => {
            let raw = doc.text_of(idx);
            let lines: Vec<String> = raw
                .replace("\r\n", "\n")
                .split('\n')
                .map(ToString::to_string)
                .collect();
            if !lines.is_empty() {
                out.push(PdfBlock::CodeBlock { lines, indent_pt });
            }
        }
        "blockquote" => {
            let text = normalize_inline_ws(&doc.text_of(idx));
            if !text.is_empty() {
                out.push(PdfBlock::Blockquote { text, indent_pt });
            }
        }
        "ul" | "ol" => {
            let ordered = tag == "ol";
            let next_indent = (indent_pt + 14.0).min(84.0);
            let mut item_no = 0usize;
            for &child_idx in &node.children {
                let child = doc.node(child_idx);
                if child.is_element("li") {
                    item_no += 1;
                    collect_list_item(doc, child_idx, ordered, item_no, next_indent, out);
                } else {
                    collect_blocks(doc, child_idx, next_indent, out);
                }
            }
        }
        "table" => {
            let mut rows = Vec::new();
            let mut has_header = false;
            collect_table_rows(doc, idx, &mut rows, &mut has_header);
            if !rows.is_empty() {
                out.push(PdfBlock::Table { rows, has_header });
            }
        }
        "img" => {
            if let Some(src) = node.attribute("src") {
                out.push(PdfBlock::Image {
                    resource: src.to_string(),
                    alt: node.attribute("alt").unwrap_or_default().to_string(),
                });
            }
        }
        "p" => {
            // Check if the paragraph contains embedded <img> children.
            let mut inline_buf = String::new();
            let mut had_img = false;
            for &child_idx in &node.children {
                let child = doc.node(child_idx);
                if child.is_element("img") {
                    had_img = true;
                    let text = normalize_inline_ws(&inline_buf);
                    if !text.is_empty() {
                        out.push(PdfBlock::Paragraph { text, indent_pt });
                        inline_buf.clear();
                    }
                    if let Some(src) = child.attribute("src") {
                        out.push(PdfBlock::Image {
                            resource: src.to_string(),
                            alt: child.attribute("alt").unwrap_or_default().to_string(),
                        });
                    }
                } else {
                    inline_buf.push_str(&doc.text_of(child_idx));
                }
            }
            if !had_img {
                let text = normalize_inline_ws(&doc.text_of(idx));
                if !text.is_empty() {
                    out.push(PdfBlock::Paragraph { text, indent_pt });
                }
            } else {
                let text = normalize_inline_ws(&inline_buf);
                if !text.is_empty() {
                    out.push(PdfBlock::Paragraph { text, indent_pt });
                }
            }
        }
        _ => {
            for &child_idx in &node.children {
                collect_blocks(doc, child_idx, indent_pt, out);
            }
        }
    }
}

fn collect_list_item(
    doc: &HtmlDoc,
    li_idx: usize,
    ordered: bool,
    item_no: usize,
    indent_pt: f64,
    out: &mut Vec<PdfBlock>,
) {
    let li = doc.node(li_idx);
    let mut own_text = String::new();
    let mut nested = Vec::new();
    for &child_idx in &li.children {
        let child = doc.node(child_idx);
        if matches!(
            child.name.as_str(),
            "ul" | "ol" | "pre" | "table" | "blockquote"
        ) && child.kind == NodeKind::Element
        {
            nested.push(child_idx);
        } else {
            own_text.push_str(&doc.text_of(child_idx));
        }
    }
    let cleaned = normalize_inline_ws(&own_text);
    if !cleaned.is_empty() {
        let (marker, text) = if let Some(rest) = cleaned.strip_prefix(CHECKED_MARK) {
            ("[x]".to_string(), rest.trim_start().to_string())
        } else if let Some(rest) = cleaned.strip_prefix(UNCHECKED_MARK) {
            ("[ ]".to_string(), rest.trim_start().to_string())
        } else if ordered {
            (format!("{item_no}."), cleaned)
        } else {
            ("-".to_string(), cleaned)
        };
        out.push(PdfBlock::ListItem {
            marker,
            text,
            indent_pt,
        });
    }
    for nested_idx in nested {
        collect_blocks(doc, nested_idx, indent_pt, out);
    }
}

fn collect_table_rows(
    doc: &HtmlDoc,
    idx: usize,
    rows: &mut Vec<Vec<String>>,
    has_header: &mut bool,
) {
    let node = doc.node(idx);
    if node.is_element("tr") {
        let mut cells = Vec::new();
        for &c_idx in &node.children {
            let cell = doc.node(c_idx);
            if cell.is_element("th") {
                *has_header = true;
                cells.push(normalize_inline_ws(&doc.text_of(c_idx)));
            } else if cell.is_element("td") {
                cells.push(normalize_inline_ws(&doc.text_of(c_idx)));
            }
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
        return;
    }
    for &c_idx in &node.children {
        collect_table_rows(doc, c_idx, rows, has_header);
    }
}

fn normalize_inline_ws(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

// ---- Embedded JPEG helper -----------------------------------------------------------------------

fn prepare_jpeg_images(
    pictures: &HashMap<String, PaperPicture>,
    warnings: &mut Vec<String>,
) -> HashMap<String, EmbeddedImage> {
    let mut out = HashMap::new();
    let mut keys: Vec<&String> = pictures.keys().collect();
    keys.sort();
    for (idx, key) in keys.into_iter().enumerate() {
        let pic = &pictures[key];
        if pic.format.eq_ignore_ascii_case("jpeg") || pic.format.eq_ignore_ascii_case("jpg") {
            let (w, h) = jpeg_dimensions(&pic.data)
                .unwrap_or(((pic.size.0.max(1.0) as u32), (pic.size.1.max(1.0) as u32)));
            out.insert(
                key.clone(),
                EmbeddedImage {
                    pdf_name: format!("/Im{}", idx + 1),
                    width_px: w.max(1),
                    height_px: h.max(1),
                    data: pic.data.clone(),
                },
            );
        } else if !pic.data.is_empty() {
            warnings.push(format!(
                "Image {} ({}) rendered as alt caption in vector PDF",
                if pic.alt.is_empty() {
                    key.as_str()
                } else {
                    pic.alt.as_str()
                },
                pic.format
            ));
        }
    }
    out
}

fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 8 < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = data[i + 1];
        if matches!(
            marker,
            0xC0 | 0xC1
                | 0xC2
                | 0xC3
                | 0xC5
                | 0xC6
                | 0xC7
                | 0xC9
                | 0xCA
                | 0xCB
                | 0xCD
                | 0xCE
                | 0xCF
        ) {
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]);
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]);
            return Some((u32::from(w), u32::from(h)));
        }
        if i + 3 >= data.len() {
            break;
        }
        let len = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
        if len < 2 {
            break;
        }
        i += 2 + len;
    }
    None
}

// ---- Page Layouter ------------------------------------------------------------------------------

struct PageLayouter<'a> {
    page_w: f64,
    page_h: f64,
    margin: f64,
    pages: Vec<String>,
    current: String,
    y: f64,
    toc_entries: Vec<TocEntry>,
    images: &'a HashMap<String, EmbeddedImage>,
}

impl<'a> PageLayouter<'a> {
    fn new(
        page_w: f64,
        page_h: f64,
        margin: f64,
        images: &'a HashMap<String, EmbeddedImage>,
    ) -> Self {
        Self {
            page_w,
            page_h,
            margin,
            pages: Vec::new(),
            current: String::new(),
            y: page_h - margin,
            toc_entries: Vec::new(),
            images,
        }
    }

    fn content_width(&self) -> f64 {
        (self.page_w - 2.0 * self.margin).max(120.0)
    }

    fn current_page_number(&self) -> usize {
        self.pages.len() + 1
    }

    fn start_new_page(&mut self) {
        if !self.current.is_empty() {
            let finished = std::mem::take(&mut self.current);
            self.pages.push(finished);
        }
        self.y = self.page_h - self.margin;
    }

    fn ensure_space(&mut self, height_pt: f64) {
        if self.y - height_pt < self.margin && !self.current.is_empty() {
            self.start_new_page();
        }
    }

    fn finish(mut self) -> Vec<String> {
        if !self.current.is_empty() || self.pages.is_empty() {
            self.pages.push(self.current);
        }
        self.pages
    }

    fn draw_text_line(&mut self, x: f64, font: FontSlot, size: f64, gray: f64, text: &str) {
        self.current.push_str(&format!(
            "q {gray:.2} {gray:.2} {gray:.2} rg BT {} {size:.1} Tf 1 0 0 1 {x:.2} {:.2} Tm ({}) Tj ET Q\n",
            font.pdf_name(),
            self.y - size,
            encode_pdf_string(text)
        ));
    }

    fn layout_blocks(&mut self, blocks: &[PdfBlock]) {
        for block in blocks {
            match block {
                PdfBlock::PageBreak => self.start_new_page(),
                PdfBlock::Heading { level, text } => {
                    let (size, gap_before, gap_after) = match level {
                        1 => (18.0, 10.0, 8.0),
                        2 => (14.5, 9.0, 6.0),
                        3 => (12.0, 7.0, 4.0),
                        _ => (11.0, 6.0, 4.0),
                    };
                    let leading = size * 1.32;
                    let lines = wrap_text(text, self.content_width(), size, FontSlot::Bold);
                    self.ensure_space(gap_before + leading * 1.5);
                    if self.y < self.page_h - self.margin {
                        self.y -= gap_before;
                    }
                    self.toc_entries.push(TocEntry {
                        level: *level,
                        title: text.clone(),
                        page_number: self.current_page_number(),
                    });
                    for line in lines {
                        self.ensure_space(leading);
                        self.draw_text_line(self.margin, FontSlot::Bold, size, 0.10, &line);
                        self.y -= leading;
                    }
                    if *level == 1 {
                        self.current.push_str(&format!(
                            "q 0.80 0.80 0.84 RG 0.6 w {:.2} {:.2} m {:.2} {:.2} l S Q\n",
                            self.margin,
                            self.y + 2.0,
                            self.page_w - self.margin,
                            self.y + 2.0
                        ));
                    }
                    self.y -= gap_after;
                }
                PdfBlock::Paragraph { text, indent_pt } => {
                    let size = 10.5;
                    let leading = 14.5;
                    let max_w = (self.content_width() - indent_pt).max(80.0);
                    let lines = wrap_text(text, max_w, size, FontSlot::Regular);
                    for line in lines {
                        self.ensure_space(leading);
                        self.draw_text_line(
                            self.margin + indent_pt,
                            FontSlot::Regular,
                            size,
                            0.14,
                            &line,
                        );
                        self.y -= leading;
                    }
                    self.y -= 4.5;
                }
                PdfBlock::ListItem {
                    marker,
                    text,
                    indent_pt,
                } => {
                    let size = 10.5;
                    let leading = 14.2;
                    let marker_w =
                        (estimate_text_width(marker, size, FontSlot::Bold) + 6.0).max(14.0);
                    let max_w = (self.content_width() - indent_pt - marker_w).max(80.0);
                    let lines = wrap_text(text, max_w, size, FontSlot::Regular);
                    for (idx, line) in lines.iter().enumerate() {
                        self.ensure_space(leading);
                        if idx == 0 {
                            self.draw_text_line(
                                self.margin + indent_pt,
                                FontSlot::Bold,
                                size,
                                0.28,
                                marker,
                            );
                        }
                        self.draw_text_line(
                            self.margin + indent_pt + marker_w,
                            FontSlot::Regular,
                            size,
                            0.14,
                            line,
                        );
                        self.y -= leading;
                    }
                    self.y -= 2.5;
                }
                PdfBlock::Blockquote { text, indent_pt } => {
                    let size = 10.0;
                    let leading = 14.0;
                    let left = self.margin + indent_pt + 10.0;
                    let max_w = (self.page_w - self.margin - left).max(80.0);
                    let lines = wrap_text(text, max_w, size, FontSlot::Italic);
                    for line in lines {
                        self.ensure_space(leading);
                        self.current.push_str(&format!(
                            "q 0.72 0.74 0.78 RG 2 w {:.2} {:.2} m {:.2} {:.2} l S Q\n",
                            left - 6.0,
                            self.y,
                            left - 6.0,
                            self.y - leading + 2.0
                        ));
                        self.draw_text_line(left, FontSlot::Italic, size, 0.30, &line);
                        self.y -= leading;
                    }
                    self.y -= 5.0;
                }
                PdfBlock::CodeBlock { lines, indent_pt } => {
                    let size = 8.8;
                    let leading = 12.2;
                    let left = self.margin + indent_pt;
                    let box_w = (self.content_width() - indent_pt).max(80.0);
                    let mut wrapped = Vec::new();
                    for raw in lines {
                        if raw.is_empty() {
                            wrapped.push(String::new());
                        } else {
                            wrapped.extend(wrap_text(raw, box_w - 12.0, size, FontSlot::Mono));
                        }
                    }
                    self.y -= 2.0;
                    for line in wrapped {
                        self.ensure_space(leading + 2.0);
                        self.current.push_str(&format!(
                            "q 0.95 0.95 0.97 rg {:.2} {:.2} {:.2} {:.2} re f Q\n",
                            left,
                            self.y - leading,
                            box_w,
                            leading
                        ));
                        if !line.is_empty() {
                            self.draw_text_line(left + 6.0, FontSlot::Mono, size, 0.15, &line);
                        }
                        self.y -= leading;
                    }
                    self.y -= 6.0;
                }
                PdfBlock::Table { rows, has_header } => {
                    let col_count = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                    let col_w = self.content_width() / (col_count as f64);
                    let size = 9.0;
                    let row_h = 16.0;
                    for (r_idx, row) in rows.iter().enumerate() {
                        self.ensure_space(row_h + 2.0);
                        let is_head = *has_header && r_idx == 0;
                        if is_head {
                            self.current.push_str(&format!(
                                "q 0.93 0.94 0.96 rg {:.2} {:.2} {:.2} {:.2} re f Q\n",
                                self.margin,
                                self.y - row_h,
                                self.content_width(),
                                row_h
                            ));
                        }
                        self.current.push_str(&format!(
                            "q 0.80 0.82 0.85 RG 0.5 w {:.2} {:.2} m {:.2} {:.2} l S Q\n",
                            self.margin,
                            self.y - row_h,
                            self.page_w - self.margin,
                            self.y - row_h
                        ));
                        for (c_idx, cell) in row.iter().enumerate() {
                            let cx = self.margin + (c_idx as f64) * col_w + 3.0;
                            let clipped = truncate_to_width(
                                cell,
                                (col_w - 6.0).max(20.0),
                                size,
                                if is_head {
                                    FontSlot::Bold
                                } else {
                                    FontSlot::Regular
                                },
                            );
                            self.draw_text_line(
                                cx,
                                if is_head {
                                    FontSlot::Bold
                                } else {
                                    FontSlot::Regular
                                },
                                size,
                                0.14,
                                &clipped,
                            );
                        }
                        self.y -= row_h;
                    }
                    self.y -= 6.0;
                }
                PdfBlock::HorizontalRule => {
                    self.ensure_space(12.0);
                    self.y -= 5.0;
                    self.current.push_str(&format!(
                        "q 0.78 0.78 0.82 RG 0.7 w {:.2} {:.2} m {:.2} {:.2} l S Q\n",
                        self.margin,
                        self.y,
                        self.page_w - self.margin,
                        self.y
                    ));
                    self.y -= 7.0;
                }
                PdfBlock::Image { resource, alt } => {
                    if let Some(img) = self.images.get(resource) {
                        let max_w = self.content_width();
                        let max_h = (self.page_h - 2.0 * self.margin) * 0.55;
                        let aspect = (img.height_px as f64) / (img.width_px as f64);
                        let mut draw_w = (img.width_px as f64 * 0.75).min(max_w);
                        let mut draw_h = draw_w * aspect;
                        if draw_h > max_h {
                            draw_h = max_h;
                            draw_w = (draw_h / aspect).min(max_w);
                        }
                        self.ensure_space(draw_h + 10.0);
                        let bottom_y = self.y - draw_h;
                        self.current.push_str(&format!(
                            "q {draw_w:.2} 0 0 {draw_h:.2} {:.2} {bottom_y:.2} cm {} Do Q\n",
                            self.margin, img.pdf_name
                        ));
                        self.y = bottom_y - 8.0;
                    } else if !alt.is_empty() {
                        let caption = format!("[Image: {alt}]");
                        self.ensure_space(14.0);
                        self.draw_text_line(self.margin, FontSlot::Italic, 9.5, 0.42, &caption);
                        self.y -= 14.0;
                    }
                }
            }
        }
    }
}

fn build_toc_pages(page_w: f64, page_h: f64, margin: f64, entries: &[TocEntry]) -> Vec<String> {
    let empty_images = HashMap::new();
    let mut layouter = PageLayouter::new(page_w, page_h, margin, &empty_images);
    layouter.draw_text_line(margin, FontSlot::Bold, 16.0, 0.10, "Table of Contents");
    layouter.y -= 24.0;
    let leading = 14.5;
    for entry in entries {
        layouter.ensure_space(leading);
        let indent = f64::from(entry.level.saturating_sub(1)) * 12.0;
        let pg = entry.page_number.to_string();
        let pg_w = estimate_text_width(&pg, 10.0, FontSlot::Regular);
        let title_max = (layouter.content_width() - indent - pg_w - 16.0).max(60.0);
        let title = truncate_to_width(&entry.title, title_max, 10.0, FontSlot::Regular);
        layouter.draw_text_line(margin + indent, FontSlot::Regular, 10.0, 0.16, &title);
        layouter.draw_text_line(page_w - margin - pg_w, FontSlot::Regular, 10.0, 0.40, &pg);
        layouter.y -= leading;
    }
    layouter.finish()
}

// ---- Text measurement, wrapping & Polish/German WinAnsi+Differences encoding --------------------

fn estimate_text_width(text: &str, font_size: f64, font: FontSlot) -> f64 {
    (text.chars().count() as f64) * font_size * font.avg_char_width_factor()
}

fn truncate_to_width(text: &str, max_width: f64, font_size: f64, font: FontSlot) -> String {
    let char_w = (font_size * font.avg_char_width_factor()).max(1.0);
    let max_chars = (max_width / char_w).floor().max(3.0) as usize;
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

fn wrap_text(text: &str, max_width: f64, font_size: f64, font: FontSlot) -> Vec<String> {
    let char_w = (font_size * font.avg_char_width_factor()).max(1.0);
    let max_chars = (max_width / char_w).floor().max(12.0) as usize;
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;

    for word in text.split_whitespace() {
        let wlen = word.chars().count();
        if current_len == 0 {
            if wlen <= max_chars {
                current.push_str(word);
                current_len = wlen;
            } else {
                // Hard-wrap long unbroken tokens (URLs, code identifiers).
                for ch in word.chars() {
                    if current_len >= max_chars {
                        lines.push(std::mem::take(&mut current));
                        current_len = 0;
                    }
                    current.push(ch);
                    current_len += 1;
                }
            }
        } else if current_len + 1 + wlen <= max_chars {
            current.push(' ');
            current.push_str(word);
            current_len += 1 + wlen;
        } else {
            lines.push(std::mem::take(&mut current));
            current_len = 0;
            if wlen <= max_chars {
                current.push_str(word);
                current_len = wlen;
            } else {
                for ch in word.chars() {
                    if current_len >= max_chars {
                        lines.push(std::mem::take(&mut current));
                        current_len = 0;
                    }
                    current.push(ch);
                    current_len += 1;
                }
            }
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

/// Maps UTF-8 text into our custom WinAnsi + Polish `/Differences` byte encoding and escapes PDF
/// literal string delimiters.
fn encode_pdf_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for ch in text.chars() {
        let byte: u8 = match ch {
            // Polish diacritics mapped into unused WinAnsi slots 128..=143 via `/Differences`.
            'ą' => 128,
            'ć' => 129,
            'ę' => 130,
            'ł' => 131,
            'ń' => 132,
            'ś' => 133,
            'ź' => 134,
            'ż' => 135,
            'Ą' => 136,
            'Ć' => 137,
            'Ę' => 138,
            'Ł' => 139,
            'Ń' => 140,
            'Ś' => 141,
            'Ź' => 142,
            'Ż' => 143,
            // Common typography in WinAnsiEncoding
            '€' => 0x80, // remapped below only if needed; fallback ASCII for safety
            '–' => 0x96,
            '—' => 0x97,
            '…' => 0x85,
            '•' => 0x95,
            '„' => 0x84,
            '“' => 0x93,
            '”' => 0x94,
            '‘' => 0x91,
            '’' => 0x92,
            '\u{00A0}' => b' ',
            c if (0x20..=0x7E).contains(&(c as u32)) => c as u8,
            // Standard Latin-1 (includes German äöüßÄÖÜ, Polish ó/Ó, French, Spanish)
            c if (0xA1..=0xFF).contains(&(c as u32)) => c as u8,
            _ => b'?',
        };
        // Avoid collision with our custom slots 128..=143 (0x80..=0x8F).
        let safe_byte = match ch {
            '€' => b'E',
            '…' => b'.',
            '„' => b'"',
            _ => byte,
        };
        match safe_byte {
            b'\\' => out.push_str("\\\\"),
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b if (0x20..=0x7E).contains(&b) => out.push(b as char),
            b => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out
}

// ---- PDF 1.4 binary serialization ---------------------------------------------------------------

fn push_pdf_obj(offsets: &mut Vec<usize>, buf: &mut Vec<u8>, body: &[u8]) -> usize {
    let id = offsets.len();
    offsets.push(buf.len());
    let header = format!("{id} 0 obj\n");
    buf.extend_from_slice(header.as_bytes());
    buf.extend_from_slice(body);
    buf.extend_from_slice(b"\nendobj\n");
    id
}

#[allow(clippy::too_many_lines)]
fn write_pdf_document(
    title: &str,
    page_w: f64,
    page_h: f64,
    page_streams: &[String],
    images: &HashMap<String, EmbeddedImage>,
) -> Vec<u8> {
    let mut pdf = Vec::with_capacity(8192);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = vec![0]; // 1-indexed object table (index 0 = free head)

    // Object 1: Custom Encoding (WinAnsi + Polish diacritics in 128..=143)
    let enc_id = push_pdf_obj(
        &mut offsets,
        &mut pdf,
        b"<< /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [ 128 /aogonek /cacute /eogonek /lslash /nacute /sacute /zacute /zdotaccent /Aogonek /Cacute /Eogonek /Lslash /Nacute /Sacute /Zacute /Zdotaccent ] >>",
    );

    // Objects 2..5: Core Type1 fonts
    let f1_id = push_pdf_obj(
        &mut offsets,
        &mut pdf,
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding {enc_id} 0 R >>")
            .as_bytes(),
    );
    let f2_id = push_pdf_obj(
        &mut offsets,
        &mut pdf,
        format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding {enc_id} 0 R >>"
        )
        .as_bytes(),
    );
    let f3_id = push_pdf_obj(
        &mut offsets,
        &mut pdf,
        format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique /Encoding {enc_id} 0 R >>"
        )
        .as_bytes(),
    );
    let f4_id = push_pdf_obj(
        &mut offsets,
        &mut pdf,
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding {enc_id} 0 R >>")
            .as_bytes(),
    );

    // Embedded JPEG XObjects
    let mut image_entries = Vec::new();
    let mut sorted_imgs: Vec<&EmbeddedImage> = images.values().collect();
    sorted_imgs.sort_by(|a, b| a.pdf_name.cmp(&b.pdf_name));
    for img in sorted_imgs {
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            img.width_px,
            img.height_px,
            img.data.len()
        )
        .into_bytes();
        body.extend_from_slice(&img.data);
        body.extend_from_slice(b"\nendstream");
        let img_id = push_pdf_obj(&mut offsets, &mut pdf, &body);
        image_entries.push(format!("{} {img_id} 0 R", img.pdf_name));
    }

    let xobj_dict = if image_entries.is_empty() {
        String::new()
    } else {
        format!(" /XObject << {} >>", image_entries.join(" "))
    };

    // Content stream objects for every page
    let mut content_ids = Vec::with_capacity(page_streams.len());
    for stream in page_streams {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        let _ = encoder.write_all(stream.as_bytes());
        let compressed = encoder
            .finish()
            .unwrap_or_else(|_| stream.as_bytes().to_vec());
        let mut body = format!(
            "<< /Length {} /Filter /FlateDecode >>\nstream\n",
            compressed.len()
        )
        .into_bytes();
        body.extend_from_slice(&compressed);
        body.extend_from_slice(b"\nendstream");
        content_ids.push(push_pdf_obj(&mut offsets, &mut pdf, &body));
    }

    // Reserve Pages object id so Page objects can reference `/Parent`
    let pages_id = offsets.len() + page_streams.len();
    let mut page_ids = Vec::with_capacity(page_streams.len());
    for &content_id in &content_ids {
        let page_body = format!(
            "<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {page_w:.2} {page_h:.2}] /Resources << /Font << /F1 {f1_id} 0 R /F2 {f2_id} 0 R /F3 {f3_id} 0 R /F4 {f4_id} 0 R >>{xobj_dict} >> /Contents {content_id} 0 R >>"
        );
        page_ids.push(push_pdf_obj(&mut offsets, &mut pdf, page_body.as_bytes()));
    }

    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    let actual_pages_id = push_pdf_obj(
        &mut offsets,
        &mut pdf,
        format!(
            "<< /Type /Pages /Kids [ {kids} ] /Count {} >>",
            page_ids.len()
        )
        .as_bytes(),
    );
    debug_assert_eq!(actual_pages_id, pages_id);

    let catalog_id = push_pdf_obj(
        &mut offsets,
        &mut pdf,
        format!("<< /Type /Catalog /Pages {pages_id} 0 R >>").as_bytes(),
    );
    let info_id = push_pdf_obj(
        &mut offsets,
        &mut pdf,
        format!(
            "<< /Title ({}) /Creator (Brulion) /Producer (Brulion Paper PDF Engine) >>",
            encode_pdf_string(title)
        )
        .as_bytes(),
    );

    let xref_offset = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for &offset in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {catalog_id} 0 R /Info {info_id} 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );

    pdf
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_io::exporter::{ExportInput, prepare_export_input};
    use brulion_io::exportpaper::make_pdf_exporter;
    use brulion_io::files::FileEntry;

    #[test]
    fn renders_valid_multipage_pdf_with_toc_and_polish_german_text() {
        let mut input = ExportInput {
            vault_name: "Brulion Test".into(),
            paper_size: "a4".into(),
            files: vec![
                FileEntry::new(
                    "Notes/Pierwsza.md",
                    b"# Za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87 g\xC4\x99\xC5\x9Bl\xC4\x85 ja\xC5\xBA\xC5\x84\n\n- [ ] Kupi\xC4\x87 farb\xC4\x99\n- [x] \xC3\x9Cbung f\xC3\xBCr \xC3\x96kologie\n\n```rust\nfn main() {}\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n"
                        .to_vec(),
                ),
                FileEntry::new(
                    "Notes/Druga.md",
                    b"# Druga strona\n\nDruga notatka po podziale strony.".to_vec(),
                ),
            ],
            ..ExportInput::default()
        };
        let prepared = prepare_export_input("pdf", &input);
        let exporter = make_pdf_exporter(Some(PaperPdfRenderer::shared(PaperPdfOptions {
            margin_mm: Some(18.0),
            include_toc: true,
            page_numbers: true,
        })));
        let res = exporter.run(&prepared);
        assert_eq!(res.files.len(), 1);
        let bytes = &res.files[0].data;
        assert!(bytes.starts_with(b"%PDF-1.4\n"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        assert!(String::from_utf8_lossy(bytes).contains("/BaseFont /Helvetica-Bold"));
        assert!(String::from_utf8_lossy(bytes).contains("/aogonek"));

        // Verify Letter layout works too.
        input.paper_size = "letter".into();
        let letter_res = exporter.run(&prepare_export_input("pdf", &input));
        assert!(String::from_utf8_lossy(&letter_res.files[0].data).contains("612.00 792.00"));
    }
}
