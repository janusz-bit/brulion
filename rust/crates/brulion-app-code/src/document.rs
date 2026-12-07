//! The file viewer's model — the port of `CodeFileDocument` (`src/app/codefiles/codefiledocument.cpp`,
//! docs/CODE-FILES.md "The file viewer"): one file of a project read off the main thread
//! (`brulion_codefiles::read_for_viewer`: at most 2 MiB, cut at a line; binary files and pictures
//! told apart) and lexed for its colours, a row per line.
//!
//! Roles of a row ([`DocRow`]): `number` (1-based), `html` (the line as StyledText: escaped, tabs
//! as spaces, each span in its palette colour; at most 2 000 characters), `text`, `segments`.
//! `kind`: "" nothing, "loading" (another file being read: the same one read again keeps its rows
//! until the new ones come), "text", "picture", "binary", "missing", "folder", "unreadable",
//! "outside" (a path that leaves the folder: never read).
//!
//! Events instead of signals ([`DocEvent`], `take_events()`), the read as work for the host's
//! [`Background`]. Spans and matches are byte ranges of their line (R5); the facade maps them to
//! UTF-16 where QML sees positions.
//!
//! # Differences from the C++
//!
//! * The palette is `{token name: colour text}` (QML colours as their text); a colour is read as
//!   `QColor::fromString` reads it.
//! * A ZIP listing and the rendering of Markdown / HTML are the host's ([`CodeFs::zip_listing`],
//!   [`DocServices`]); the C++ called `io` directly.
//! * The size of an archived file is written as `QLocale::c().formattedDataSize(…, 1,
//!   DataSizeTraditionalFormat)` writes it, in [`format_data_size`].
//! * "… and more files (%n listed)" is one text, not a plural: `%n` is replaced by the count.

use brulion_codefiles::{
    CodeSpan, CodeState, CodeToken, FileKind, MAX_VIEW_BYTES, SearchOptions, TextShape,
    code_token_name, encode_edited, language_for_path, lex_code_line, match_ranges, pattern_error,
    read_for_viewer, search_expression,
};
use brulion_tr::tr;
use brulion_util::colors::{color_hex, parse_color};
use sha1::{Digest, Sha1};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use crate::files;
use crate::highlighter::ALL_TOKENS;
use crate::host::{CodeFs, DocServices, ZipListing};
use crate::runtime::{Background, ModelEvent, on_background};

/// The longest part of a line shown (UTF-16 units).
pub const MAX_LINE_LENGTH: usize = 2000;
/// The most files of an archive listed.
pub const MAX_ARCHIVE_LINES: usize = 10_000;
/// The most matches of the find bar.
pub const MAX_MATCHES: usize = 10_000;

/// A line as shown, in pieces of one colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineSegment {
    pub text: String,
    /// "" the text's colour.
    pub colour: String,
    /// A match of the find bar covers it.
    pub matched: bool,
}

/// One row of the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocRow {
    pub number: usize,
    pub html: String,
    pub text: String,
    pub segments: Vec<LineSegment>,
}

/// What the document tells (the C++'s signals; the model's changes as [`ModelEvent`]s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocEvent {
    FolderChanged,
    PathChanged,
    PaletteChanged,
    TabWidthChanged,
    /// A read finished (or was refused): kind and the rows are new.
    Loaded,
    FindChanged,
    Model(ModelEvent),
}

fn columns_of(line: &str, tab_width: usize) -> usize {
    let mut columns = 0;
    for c in brulion_qt::left(line, MAX_LINE_LENGTH).chars() {
        columns = if c == '\t' {
            (columns / tab_width + 1) * tab_width
        } else {
            columns + c.len_utf16()
        };
    }
    columns
}

/// `text` as shown from column `*column` on: tabs to the next stop of `tab_width`, control
/// characters as nothing (counted all the same, as StyledText did).
fn shown_text(text: &str, tab_width: usize, column: &mut usize) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\t' {
            let to = (*column / tab_width + 1) * tab_width;
            out.push_str(&" ".repeat(to - *column));
            *column = to;
            continue;
        }
        if (c as u32) >= 0x20 || (c as u32) == 0x1b {
            out.push(c);
        }
        *column += c.len_utf16();
    }
    out
}

fn colour_at(spans: &[CodeSpan], colours: &HashMap<CodeToken, String>, at: usize) -> String {
    for s in spans {
        if at >= s.from && at < s.from + s.length {
            return colours.get(&s.kind).cloned().unwrap_or_default();
        }
    }
    String::new()
}

fn matched_at(matches: &[(usize, usize)], at: usize) -> bool {
    matches
        .iter()
        .any(|&(from, length)| at >= from && at < from + length)
}

/// Where a line of `size` bytes changes colour or match: its ends and every span's and match's.
fn segment_edges(size: usize, spans: &[CodeSpan], matches: &[(usize, usize)]) -> Vec<usize> {
    let mut edges = vec![0, size];
    for s in spans {
        edges.push(s.from);
        edges.push(s.from + s.length);
    }
    for &(from, length) in matches {
        edges.push(from);
        edges.push(from + length);
    }
    edges.sort_unstable();
    edges.dedup();
    edges.retain(|&e| e <= size);
    edges
}

/// A line as shown, in pieces of one colour: its text (tabs expanded to the next stop of
/// `tab_width`, control characters dropped), its colour ("" the text's), whether a match of the
/// find bar covers it; a line cut at [`MAX_LINE_LENGTH`] ends in "…". `matches` are `(from,
/// length)` byte ranges.
pub fn line_segments(
    line: &str,
    spans: &[CodeSpan],
    colours: &HashMap<CodeToken, String>,
    tab_width: i32,
    matches: &[(usize, usize)],
    match_colour: &str,
) -> Vec<LineSegment> {
    let tab = tab_width.max(1) as usize;
    let shown = brulion_qt::left(line, MAX_LINE_LENGTH);
    let mut out = Vec::new();
    let mut column = 0usize;
    let edges = segment_edges(shown.len(), spans, matches);
    for pair in edges.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let matched = matched_at(matches, from);
        let colour = if matched && !match_colour.is_empty() {
            match_colour.to_string()
        } else {
            colour_at(spans, colours, from)
        };
        out.push(LineSegment {
            text: shown_text(shown.get(from..to).unwrap_or(""), tab, &mut column),
            colour,
            matched,
        });
    }
    if shown.len() < line.len() {
        out.push(LineSegment {
            text: "…".to_string(),
            colour: String::new(),
            matched: false,
        });
    }
    out
}

/// StyledText of the segments: escaped (a space as `&nbsp;`: StyledText folds runs of them),
/// colours as `<font>`, matches bold.
pub fn segments_html(segments: &[LineSegment]) -> String {
    let mut out = String::new();
    for s in segments {
        if s.matched {
            out.push_str("<b>");
        }
        if !s.colour.is_empty() {
            out.push_str("<font color=\"");
            out.push_str(&s.colour);
            out.push_str("\">");
        }
        for c in s.text.chars() {
            match c {
                ' ' => out.push_str("&nbsp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '&' => out.push_str("&amp;"),
                '"' => out.push_str("&quot;"),
                c => out.push(c),
            }
        }
        if !s.colour.is_empty() {
            out.push_str("</font>");
        }
        if s.matched {
            out.push_str("</b>");
        }
    }
    out
}

/// The StyledText of `line` with `spans` in `colours` (tabs to `tab_width` spaces), the `matches`
/// bold in `match_colour` ("" bold only): [`line_segments`] written out.
pub fn line_html(
    line: &str,
    spans: &[CodeSpan],
    colours: &HashMap<CodeToken, String>,
    tab_width: i32,
    matches: &[(usize, usize)],
    match_colour: &str,
) -> String {
    segments_html(&line_segments(
        line,
        spans,
        colours,
        tab_width,
        matches,
        match_colour,
    ))
}

/// `QLocale::c().formattedDataSize(bytes, 1, DataSizeTraditionalFormat)`: "3 bytes", "2.0 kB",
/// "1.5 MB" (base 1024, one decimal).
pub fn format_data_size(bytes: i64) -> String {
    let magnitude = bytes.unsigned_abs();
    let power = if magnitude == 0 {
        0
    } else {
        (63 - magnitude.leading_zeros() as usize) / 10
    };
    if power == 0 {
        return format!("{bytes} bytes");
    }
    let units = ["kB", "MB", "GB", "TB", "PB", "EB"];
    let unit = units[(power - 1).min(units.len() - 1)];
    format!("{:.1} {unit}", bytes as f64 / 1024f64.powi(power as i32))
}

/// The lines of an archive's listing: "<size, right-aligned>  <path>" a file, " (encrypted)" after
/// one that is, and a last line when there are more than listed.
pub fn archive_lines(listing: &ZipListing) -> Vec<String> {
    let mut out = Vec::new();
    for e in &listing.entries {
        let size = format_data_size(e.size);
        let encrypted = if e.encrypted {
            tr!("brulion::codefiles::CodeFileDocument", " (encrypted)")
        } else {
            String::new()
        };
        out.push(format!("{size:>10}  {}{encrypted}", e.path));
    }
    if listing.cut {
        out.push(
            tr!(
                "brulion::codefiles::CodeFileDocument",
                "… and more files (%n listed)"
            )
            .replace("%n", &listing.entries.len().to_string()),
        );
    }
    out
}

/// What a read gave.
#[derive(Default)]
struct Loaded {
    path: String,
    kind: String,
    truncated: bool,
    size: i64,
    language: String,
    max_columns: usize,
    lines: Vec<String>,
    spans: Vec<Vec<CodeSpan>>,
    shape: TextShape,
    hash: Vec<u8>,
    archive: bool,
}

fn kind_name(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Text => "text",
        FileKind::Picture => "picture",
        FileKind::Binary => "binary",
        FileKind::Missing => "missing",
        FileKind::Folder => "folder",
        FileKind::Unreadable => "unreadable",
    }
}

fn lex_lines(text: &str, tab_width: usize, l: &mut Loaded) {
    let mut state = CodeState::default();
    let b = text.as_bytes();
    let n = b.len();
    let mut start = 0;
    while start <= n {
        let mut end = start;
        while end < n && b[end] != b'\n' && b[end] != b'\r' {
            end += 1;
        }
        let line = &text[start..end];
        l.lines.push(line.to_string());
        l.spans.push(lex_code_line(&l.language, line, &mut state));
        l.max_columns = l.max_columns.max(columns_of(line, tab_width));
        if end >= n {
            break;
        }
        start = end
            + if b[end] == b'\r' && end + 1 < n && b[end + 1] == b'\n' {
                2
            } else {
                1
            };
    }
}

fn read_file(fs: &dyn CodeFs, abs: &str, tab_width: usize) -> Loaded {
    let mut l = Loaded {
        path: abs.to_string(),
        ..Loaded::default()
    };
    let file = read_for_viewer(fs, abs, MAX_VIEW_BYTES);
    l.kind = kind_name(file.kind).to_string();
    l.truncated = file.truncated;
    l.size = file.size;
    l.shape = file.shape.clone();
    l.hash = file.hash.clone();
    if file.kind == FileKind::Binary {
        if let Some(listing) = fs.zip_listing(abs, MAX_ARCHIVE_LINES) {
            // (A ZIP archive: its files listed as the lines, nothing to edit — no hash.)
            l.kind = "text".to_string();
            l.archive = true;
            l.hash.clear();
            lex_lines(&archive_lines(&listing).join("\n"), tab_width, &mut l);
        }
        return l;
    }
    if file.kind != FileKind::Text {
        return l;
    }
    l.language = language_for_path(abs).to_string();
    let mut text = file.text.as_str();
    // (A last line break ends the last line: no empty line after it.)
    if let Some(rest) = text.strip_suffix("\r\n") {
        text = rest;
    } else if let Some(rest) = text.strip_suffix(['\n', '\r']) {
        text = rest;
    }
    lex_lines(text, tab_width, &mut l);
    l
}

fn suffix_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or("");
    match name.rfind('.') {
        Some(i) => brulion_util::unicode::to_lower(&name[i + 1..]),
        None => String::new(),
    }
}

#[derive(Clone, Copy)]
struct Match {
    row: usize,
    from: usize,
    length: usize,
}

struct Inner {
    fs: Arc<dyn CodeFs>,
    background: Rc<dyn Background>,
    services: Rc<dyn DocServices>,
    folder: String,
    path: String,
    /// The absolute path the rows are of ("" none).
    loaded_path: String,
    palette: HashMap<String, String>,
    colours: HashMap<CodeToken, String>,
    tab_width: i32,
    kind: String,
    truncated: bool,
    archive: bool,
    size: i64,
    language: String,
    max_columns: usize,
    lines: Vec<String>,
    shape: TextShape,
    hash: Vec<u8>,
    spans: Vec<Vec<CodeSpan>>,
    generation: u64,
    find_pattern: String,
    find_case: bool,
    find_word: bool,
    find_regex: bool,
    matches: Vec<Match>,
    find_error: String,
    events: Vec<DocEvent>,
}

impl Inner {
    fn emit(&mut self, e: DocEvent) {
        self.events.push(e);
    }

    fn matches_of(&self, row: usize) -> Vec<(usize, usize)> {
        self.matches
            .iter()
            .filter(|m| m.row == row)
            .map(|m| (m.from, m.length))
            .collect()
    }

    fn segments_of(&self, row: usize) -> Vec<LineSegment> {
        let matches = if self.matches.is_empty() {
            Vec::new()
        } else {
            self.matches_of(row)
        };
        line_segments(
            &self.lines[row],
            self.spans.get(row).map_or(&[][..], |s| s.as_slice()),
            &self.colours,
            self.tab_width,
            &matches,
            self.palette.get("match").map_or("", |s| s.as_str()),
        )
    }

    fn absolute_path(&self) -> String {
        if self.folder.is_empty() || self.path.is_empty() {
            String::new()
        } else {
            files::absolute_path(&self.folder, &self.path)
        }
    }

    fn pdf(&self) -> bool {
        (self.kind == "binary" || self.kind == "text") && suffix_of(&self.path) == "pdf"
    }

    fn editable(&self) -> bool {
        self.kind == "text"
            && !self.truncated
            && !self.shape.lossy
            && !self.hash.is_empty()
            && !self.pdf()
    }

    fn renderable(&self) -> bool {
        let suffix = suffix_of(&self.path);
        self.kind == "text"
            && !self.archive
            && matches!(suffix.as_str(), "md" | "markdown" | "html" | "htm")
    }

    fn refind(&mut self) {
        let before = std::mem::take(&mut self.matches);
        self.find_error.clear();
        if !self.find_pattern.is_empty() {
            let options = SearchOptions {
                pattern: self.find_pattern.clone(),
                case_sensitive: self.find_case,
                whole_word: self.find_word,
                regex: self.find_regex,
                ..SearchOptions::default()
            };
            let expression = search_expression(&options);
            if !expression.is_valid() {
                self.find_error = pattern_error(&options);
            } else {
                let mut out: Vec<Match> = Vec::new();
                for (row, line) in self.lines.iter().enumerate() {
                    if out.len() >= MAX_MATCHES {
                        break;
                    }
                    for (from, end) in match_ranges(line, &expression, MAX_MATCHES) {
                        out.push(Match {
                            row,
                            from,
                            length: end - from,
                        });
                    }
                }
                self.matches = out;
            }
        }
        // (The rows that had or have a match show it, or no longer.)
        let mut rows: Vec<usize> = before
            .iter()
            .chain(self.matches.iter())
            .map(|m| m.row)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        for row in rows {
            if row < self.lines.len() {
                self.emit(DocEvent::Model(ModelEvent::Changed {
                    first: row,
                    last: row,
                    roles: vec!["html", "segments"],
                }));
            }
        }
        self.emit(DocEvent::FindChanged);
    }

    fn apply(&mut self, l: Loaded) {
        self.loaded_path = l.path;
        self.kind = l.kind;
        self.truncated = l.truncated;
        self.size = l.size;
        self.language = l.language;
        self.max_columns = l.max_columns;
        self.lines = l.lines;
        self.spans = l.spans;
        self.shape = l.shape;
        self.hash = l.hash;
        self.archive = l.archive;
        self.matches.clear();
        self.emit(DocEvent::Model(ModelEvent::Reset));
        self.emit(DocEvent::Loaded);
        if !self.find_pattern.is_empty() {
            self.refind();
        }
    }
}

/// The file viewer's model.
pub struct CodeFileDocument {
    inner: Rc<RefCell<Inner>>,
}

impl std::fmt::Debug for CodeFileDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let i = self.inner.borrow();
        f.debug_struct("CodeFileDocument")
            .field("path", &i.path)
            .field("kind", &i.kind)
            .field("lines", &i.lines.len())
            .finish()
    }
}

impl CodeFileDocument {
    pub fn new(
        fs: Arc<dyn CodeFs>,
        background: Rc<dyn Background>,
        services: Rc<dyn DocServices>,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                fs,
                background,
                services,
                folder: String::new(),
                path: String::new(),
                loaded_path: String::new(),
                palette: HashMap::new(),
                colours: HashMap::new(),
                tab_width: 4,
                kind: String::new(),
                truncated: false,
                archive: false,
                size: 0,
                language: String::new(),
                max_columns: 0,
                lines: Vec::new(),
                shape: TextShape::default(),
                hash: Vec::new(),
                spans: Vec::new(),
                generation: 0,
                find_pattern: String::new(),
                find_case: false,
                find_word: false,
                find_regex: false,
                matches: Vec::new(),
                find_error: String::new(),
                events: Vec::new(),
            })),
        }
    }

    /// The events since the last call, in the order the C++ emits its signals.
    pub fn take_events(&self) -> Vec<DocEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    pub fn folder(&self) -> String {
        self.inner.borrow().folder.clone()
    }

    pub fn set_folder(&self, folder: &str) {
        {
            let mut i = self.inner.borrow_mut();
            if i.folder == folder {
                return;
            }
            i.folder = folder.to_string();
            i.emit(DocEvent::FolderChanged);
            i.emit(DocEvent::PathChanged);
        }
        self.load();
    }

    pub fn path(&self) -> String {
        self.inner.borrow().path.clone()
    }

    pub fn set_path(&self, path: &str) {
        {
            let mut i = self.inner.borrow_mut();
            if i.path == path {
                return;
            }
            i.path = path.to_string();
            i.emit(DocEvent::PathChanged);
        }
        self.load();
    }

    pub fn palette(&self) -> HashMap<String, String> {
        self.inner.borrow().palette.clone()
    }

    /// `{token name: colour text}`; a kind without a valid colour is drawn in the text's.
    pub fn set_palette(&self, palette: HashMap<String, String>) {
        let mut i = self.inner.borrow_mut();
        i.colours.clear();
        for kind in ALL_TOKENS {
            if let Some(c) = palette
                .get(code_token_name(kind))
                .and_then(|v| parse_color(v))
            {
                i.colours.insert(kind, color_hex(&c));
            }
        }
        i.palette = palette;
        i.emit(DocEvent::PaletteChanged);
        if !i.lines.is_empty() {
            let last = i.lines.len() - 1;
            i.emit(DocEvent::Model(ModelEvent::Changed {
                first: 0,
                last,
                roles: vec!["html", "segments"],
            }));
        }
    }

    pub fn tab_width(&self) -> i32 {
        self.inner.borrow().tab_width
    }

    pub fn set_tab_width(&self, width: i32) {
        let width = width.clamp(1, 16);
        {
            let mut i = self.inner.borrow_mut();
            if width == i.tab_width {
                return;
            }
            i.tab_width = width;
            i.emit(DocEvent::TabWidthChanged);
        }
        self.load();
    }

    pub fn kind(&self) -> String {
        self.inner.borrow().kind.clone()
    }

    pub fn truncated(&self) -> bool {
        self.inner.borrow().truncated
    }

    pub fn size(&self) -> i64 {
        self.inner.borrow().size
    }

    pub fn line_count(&self) -> usize {
        self.inner.borrow().lines.len()
    }

    /// The longest line's length in columns (tabs expanded; at most [`MAX_LINE_LENGTH`]).
    pub fn max_columns(&self) -> usize {
        self.inner.borrow().max_columns
    }

    /// `language_for_path`'s name ("" none).
    pub fn language(&self) -> String {
        self.inner.borrow().language.clone()
    }

    /// The file's absolute path ("" when no folder or path, or it leaves the folder).
    pub fn absolute_path(&self) -> String {
        self.inner.borrow().absolute_path()
    }

    /// Row `row` as the model's roles give it.
    pub fn row(&self, row: usize) -> Option<DocRow> {
        let i = self.inner.borrow();
        let text = i.lines.get(row)?.clone();
        let segments = i.segments_of(row);
        Some(DocRow {
            number: row + 1,
            html: segments_html(&segments),
            text,
            segments,
        })
    }

    /// Read the file again (it changed).
    pub fn reload(&self) {
        self.load();
    }

    pub fn editable(&self) -> bool {
        self.inner.borrow().editable()
    }

    /// The whole text to edit (its lines joined with "\n", a last one when the file has it); ""
    /// when not [`editable`](Self::editable).
    pub fn edit_text(&self) -> String {
        let i = self.inner.borrow();
        if !i.editable() {
            return String::new();
        }
        let mut text = i.lines.join("\n");
        if i.shape.final_newline {
            text.push('\n');
        }
        text
    }

    /// Writes `text` (any line breaks) into the file as it was read — its breaks, byte order mark
    /// and last break — atomically, unless the file changed on disk since it was read; then reads
    /// it again. "" saved, else why not.
    pub fn save(&self, text: &str) -> String {
        let (fs, abs, bytes) = {
            let i = self.inner.borrow();
            if !i.editable() {
                return tr!(
                    "brulion::codefiles::CodeFileDocument",
                    "This file cannot be edited here."
                );
            }
            let abs = i.absolute_path();
            let unchanged =
                i.fs.read_all(&abs)
                    .is_some_and(|current| Sha1::digest(&current).as_slice() == i.hash.as_slice());
            if !unchanged {
                return tr!(
                    "brulion::codefiles::CodeFileDocument",
                    "The file changed on disk since it was opened: reload it, then edit it again."
                );
            }
            (Arc::clone(&i.fs), abs, encode_edited(text, &i.shape))
        };
        if let Err(why) = fs.write_atomic(&abs, &bytes) {
            return tr!(
                "brulion::codefiles::CodeFileDocument",
                "The file could not be saved: %1",
                why
            );
        }
        self.inner.borrow_mut().hash = Sha1::digest(&bytes).to_vec();
        self.load();
        String::new()
    }

    pub fn renderable(&self) -> bool {
        self.inner.borrow().renderable()
    }

    /// A ZIP archive was read: its lines list its files, nothing to edit.
    pub fn archive(&self) -> bool {
        self.inner.borrow().archive
    }

    pub fn pdf(&self) -> bool {
        self.inner.borrow().pdf()
    }

    /// A [`renderable`](Self::renderable) file as rich text (an HTML file through Markdown
    /// first); "" when it is not one.
    pub fn rendered_html(&self) -> String {
        let i = self.inner.borrow();
        if !i.renderable() {
            return String::new();
        }
        let text = i.lines.join("\n");
        if suffix_of(&i.path).starts_with("htm") {
            i.services
                .render_markdown(&i.services.html_to_markdown(&text))
        } else {
            i.services.render_markdown(&text)
        }
    }

    /// Lines `from` … `to` (1-based, either order, clamped) joined with "\n".
    pub fn lines_text(&self, from: i32, to: i32) -> String {
        let i = self.inner.borrow();
        if i.lines.is_empty() {
            return String::new();
        }
        let (from, to) = if to < from { (to, from) } else { (from, to) };
        let n = i.lines.len() as i32;
        let from = from.clamp(1, n) as usize;
        let to = to.clamp(1, n) as usize;
        i.lines[from - 1..to].join("\n")
    }

    /// One line's text (1-based; "" out of range).
    pub fn line_text(&self, line: i32) -> String {
        let i = self.inner.borrow();
        if line >= 1 && (line as usize) <= i.lines.len() {
            i.lines[line as usize - 1].clone()
        } else {
            String::new()
        }
    }

    /// Finds `pattern` in the lines (the project search's options; at most [`MAX_MATCHES`]): their
    /// rows show the matches bold in the palette's "match" colour. "" clears.
    pub fn find(&self, pattern: &str, case_sensitive: bool, whole_word: bool, regex: bool) {
        let mut i = self.inner.borrow_mut();
        i.find_pattern = pattern.to_string();
        i.find_case = case_sensitive;
        i.find_word = whole_word;
        i.find_regex = regex;
        i.refind();
    }

    pub fn match_count(&self) -> usize {
        self.inner.borrow().matches.len()
    }

    /// Why the pattern is no expression ("" it is one).
    pub fn find_error(&self) -> String {
        self.inner.borrow().find_error.clone()
    }

    /// The line (1-based) of match `index` (0 for none).
    pub fn match_line(&self, index: i32) -> i32 {
        let i = self.inner.borrow();
        if index >= 0 && (index as usize) < i.matches.len() {
            i.matches[index as usize].row as i32 + 1
        } else {
            0
        }
    }

    /// The match after (`delta` 1) or before (-1) match `index` (-1: from the start / the end),
    /// wrapping around; -1 when there is none.
    pub fn next_match(&self, index: i32, delta: i32) -> i32 {
        let n = self.inner.borrow().matches.len() as i32;
        if n == 0 {
            return -1;
        }
        if index < 0 {
            return if delta < 0 { n - 1 } else { 0 };
        }
        (((index + if delta < 0 { -1 } else { 1 }) % n) + n) % n
    }

    fn load(&self) {
        let (generation, fs, background, abs, tab_width) = {
            let mut i = self.inner.borrow_mut();
            i.generation += 1;
            let generation = i.generation;
            if i.folder.is_empty() || i.path.is_empty() {
                i.apply(Loaded::default());
                return;
            }
            let abs = i.absolute_path();
            if abs.is_empty() {
                i.apply(Loaded {
                    kind: "outside".to_string(),
                    ..Loaded::default()
                });
                return;
            }
            // (The same file read again keeps its lines shown until the new ones are there.)
            if i.kind != "loading" && abs != i.loaded_path {
                i.kind = "loading".to_string();
                i.emit(DocEvent::Loaded);
            }
            (
                generation,
                Arc::clone(&i.fs),
                Rc::clone(&i.background),
                abs,
                i.tab_width.max(1) as usize,
            )
        };
        let weak: Weak<RefCell<Inner>> = Rc::downgrade(&self.inner);
        on_background(
            background.as_ref(),
            move || read_file(fs.as_ref(), &abs, tab_width),
            move |loaded| {
                if let Some(inner) = weak.upgrade() {
                    let mut i = inner.borrow_mut();
                    if i.generation == generation {
                        i.apply(loaded);
                    }
                }
            },
        );
    }
}
