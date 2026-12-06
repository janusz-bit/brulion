//! Rendering of notes as Pandoc Markdown for the "pandoc" exporter (`pandocrender_p.h`,
//! `pandocrender.cpp`): the blocks of a [`ParsedNote`] become what `pandoc -f markdown` reads with
//! its default extensions — ATX headings with identifiers, tight and loose lists, task lists, pipe
//! tables, fenced code, `$…$` / `$$…$$` TeX math (also from ```math blocks), fenced divs for
//! callouts and embeds, bracketed spans for block ids (`[]{#id}`), tags, dates and properties,
//! footnotes. Brulion's own syntax (wiki links, block references, emoji metadata, `==highlight==`,
//! statuses other than todo / done) is translated; text is escaped so that pandoc reads it
//! literally (no raw HTML, citations, sub/superscripts).

use std::cell::Cell;
use std::fmt;
use std::sync::LazyLock;

use brulion_markdown::highlight::{HighlightColor, highlight_color_name};
use brulion_markdown::inlines::{extract_inline, find_tags};
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::math::find_math_spans;
use brulion_markdown::tokens::{Token, TokenKind, block_id_at_end, find_tokens, recurrence_of};
use brulion_markdown::{Block, BlockKind, Link, LinkKind, ParsedNote, Priority, TaskStatus, Value};
use brulion_text::split_lines;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::{utf16_cmp, utf16_len};
use brulion_util::unicode::{is_digit, is_letter_or_number, is_space, to_lower};
use regex::Regex;

use crate::htmlrender::{BlockUrl, EmbedHtml, HtmlRenderer, PageUrl, UrlOf};
use crate::rendercommon::{
    InlineAtom, MAX_LIST_LEVELS, MediaKind, callout_title, code_and_comment_atoms, has_scheme,
    is_ascii_punct, is_attachment_target, is_math_fence, is_ordered_item, is_web_picture_target,
    item_fence, listed_items, mark_atoms, media_kind, render_atoms, safe_external, table_cells,
    visible_text,
};

const MAX_INLINE_DEPTH: i32 = 2;

/// How links of the rendered note are written (all optional; an unset callback: plain text).
pub struct PandocLinks<'a> {
    /// Destination of a page link ("#anchor"); `None` when the page is missing, "" when it is
    /// exported but has no anchor (the link is its text).
    pub page: Option<PageUrl<'a>>,
    /// Destination of an attachment (a relative, encoded path); `None` when missing.
    pub attachment: Option<UrlOf<'a>>,
    /// Destination and text of a referenced block; `None` when unknown.
    pub block: Option<BlockUrl<'a>>,
    /// Destination of the page a tag names; `None`: the tag is a span.
    pub tag: Option<UrlOf<'a>>,
    /// Destination of the picture of an Obsidian Excalidraw plugin drawing an embed names
    /// (`![[Szkic.excalidraw]]`, `![[Szkic.excalidraw.md]]`: `ExportVault::drawing_picture`);
    /// `None` or unset: none.
    pub drawing: Option<UrlOf<'a>>,
    /// Pandoc Markdown of an embedded page (`![[Page]]` alone in a block); empty when unavailable.
    pub embed: Option<EmbedHtml<'a>>,
    /// Destination (a relative, encoded path) of the copy of a picture from the internet (the URL
    /// as the link target gives it) the export includes; `None` or unset: the picture keeps its
    /// URL.
    pub web_picture: Option<UrlOf<'a>>,
    /// Prefix of identifiers (several notes in one document need distinct ones).
    pub id_prefix: String,
    /// Prefix of footnote labels, for the same reason.
    pub footnote_prefix: String,
    /// Write identifiers of headings and blocks (an embedded copy must not repeat them).
    pub ids: bool,
    /// Added to every heading level (notes under a title heading), clamped to 1…6.
    pub heading_shift: i32,
    /// A block not rendered (the note's first heading when it is the note's title).
    pub skip_block: Option<usize>,
}

impl Default for PandocLinks<'_> {
    fn default() -> Self {
        PandocLinks {
            page: None,
            attachment: None,
            block: None,
            tag: None,
            drawing: None,
            embed: None,
            web_picture: None,
            id_prefix: String::new(),
            footnote_prefix: String::new(),
            ids: true,
            heading_shift: 0,
            skip_block: None,
        }
    }
}

impl fmt::Debug for PandocLinks<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PandocLinks")
            .field("id_prefix", &self.id_prefix)
            .field("footnote_prefix", &self.footnote_prefix)
            .field("ids", &self.ids)
            .field("heading_shift", &self.heading_shift)
            .field("skip_block", &self.skip_block)
            .finish_non_exhaustive()
    }
}

/// Qt's `QString::trimmed()`.
fn trimmed(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// Plain text between atoms: escaped, line breaks as hard breaks.
fn plain_text(s: &str) -> String {
    PandocRenderer::escape(s)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\\\n")
}

fn pandoc_marks(ch: char, count: i32) -> (String, String) {
    if ch == '~' {
        return ("~~".into(), "~~".into());
    }
    if ch == '=' {
        return ("[".into(), "]{.mark}".into());
    }
    if count == 2 {
        ("**".into(), "**".into())
    } else {
        ("*".into(), "*".into())
    }
}

/// A line of inline output that pandoc would read as block syntax at its start (a heading, a
/// quote, a list item, a definition, a table row, a setext underline) gets that character
/// escaped; leading spaces (an indented code block) are dropped.
fn guard_line_starts(text: &str) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let line = line.trim_start_matches([' ', '\t']);
            let Some(first) = line.chars().next() else {
                return String::new();
            };
            if "#>:+-=|%".contains(first) {
                return format!("\\{line}");
            }
            let digits: usize = line
                .chars()
                .take_while(|&c| c.len_utf16() == 1 && is_digit(c))
                .map(char::len_utf8)
                .sum();
            if digits > 0 && line[digits..].starts_with(['.', ')']) {
                return format!("{}\\{}", &line[..digits], &line[digits..]);
            }
            line.to_owned()
        })
        .collect();
    lines.join("\n")
}

fn fenced_div(attributes: &str, body: &str) -> String {
    format!("::: {{{attributes}}}\n{body}\n:::")
}

/// `![alt](destination)`.
fn picture_link(alt: &str, destination: &str) -> String {
    format!("![{alt}]({destination})")
}

/// `code` as a code span (a backtick fence longer than any run inside).
fn code_span(code: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in code.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest + 1);
    let pad = code.starts_with('`') || code.ends_with('`') || code.is_empty();
    let space = if pad { " " } else { "" };
    format!("{fence}{space}{code}{space}{fence}")
}

/// A fenced code block; fenced math becomes display TeX math (pandoc renders it in every format),
/// with blank lines dropped (pandoc's `$$` cannot hold them).
fn code_block(lang: &str, code: &str, id: &str) -> String {
    if is_math_fence(lang) {
        let lines: Vec<&str> = code
            .split('\n')
            .filter(|line| !trimmed(line).is_empty())
            .collect();
        let math = format!("$$\n{}\n$$", lines.join("\n"));
        return if id.is_empty() {
            math
        } else {
            fenced_div(&format!("#{id}"), &math)
        };
    }
    let mut longest = 0;
    for line in code.split('\n') {
        let n = trimmed(line).chars().take_while(|&c| c == '`').count();
        longest = longest.max(n);
    }
    let cls: String = lang
        .chars()
        .filter(|&c| is_letter_or_number(c) || "-_+#.".contains(c))
        .collect();
    let fence = "`".repeat(3.max(longest + 1));
    let info = if id.is_empty() {
        cls
    } else {
        format!(
            "{{#{id}{}}}",
            if cls.is_empty() {
                String::new()
            } else {
                format!(" .{cls}")
            }
        )
    };
    format!(
        "{fence}{info}\n{code}{}{fence}",
        if code.is_empty() { "" } else { "\n" }
    )
}

/// A span of text with a class: `[text]{.cls}`.
fn class_span(cls: &str, text: &str) -> String {
    format!("[{}]{{.{cls}}}", PandocRenderer::escape(text))
}

/// External URL as a link destination: characters that end or confuse one are encoded.
fn url_destination(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            _ => out.push(c),
        }
    }
    out
}

/// An identifier pandoc accepts (letters, digits, `-_:.`).
fn identifier(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.len_utf16() == 2 {
            out.push_str("--"); // (each half of a surrogate pair is no letter)
        } else if is_letter_or_number(c) || matches!(c, '-' | '_' | ':' | '.') {
            out.push(c);
        } else {
            out.push('-');
        }
    }
    out
}

fn priority_text(p: Priority) -> String {
    match p {
        Priority::Highest => tr!("IoMessages", "highest"),
        Priority::High => tr!("IoMessages", "high"),
        Priority::Medium => tr!("IoMessages", "medium"),
        Priority::Low => tr!("IoMessages", "low"),
        Priority::Lowest => tr!("IoMessages", "lowest"),
        Priority::None => String::new(),
    }
}

fn when(t: &Token) -> String {
    let mut out = t.date.map(brulion_dates::iso_date).unwrap_or_default();
    if let Some(time) = t.time {
        out.push_str(&format!(" {:02}:{:02}", time.hour(), time.minute()));
    }
    out
}

/// A metadata token as words in a span ("due: 2026-10-20") — emoji would not survive every output
/// format (pdflatex stops at them); empty for tokens an export leaves out.
fn token_span(t: &Token) -> String {
    match t.kind {
        TokenKind::Due => class_span("due", &tr!("IoMessages", "due: %1", when(t))),
        TokenKind::Scheduled => {
            class_span("scheduled", &tr!("IoMessages", "scheduled: %1", when(t)))
        }
        TokenKind::Start => class_span("start", &tr!("IoMessages", "starts: %1", when(t))),
        TokenKind::Done => class_span("done", &tr!("IoMessages", "done: %1", when(t))),
        TokenKind::Cancelled => {
            class_span("cancelled", &tr!("IoMessages", "cancelled: %1", when(t)))
        }
        TokenKind::Planning => {
            if t.field == TokenKind::Due {
                class_span("due", &tr!("IoMessages", "due: %1", when(t)))
            } else {
                class_span("scheduled", &tr!("IoMessages", "scheduled: %1", when(t)))
            }
        }
        TokenKind::Recurrence => {
            let value = trimmed(&t.value);
            let rule = if value.is_empty() {
                recurrence_of(t)
            } else {
                value
            };
            class_span("recurrence", &tr!("IoMessages", "repeats: %1", rule))
        }
        TokenKind::Priority | TokenKind::LogseqPriority => {
            if t.priority == Priority::None {
                String::new()
            } else {
                class_span(
                    "priority",
                    &tr!("IoMessages", "priority: %1", priority_text(t.priority)),
                )
            }
        }
        TokenKind::Reminder | TokenKind::ReminderCompat => {
            if t.alarm {
                class_span("alarm", &tr!("IoMessages", "alarm: %1", when(t)))
            } else {
                class_span("reminder", &tr!("IoMessages", "reminder: %1", when(t)))
            }
        }
        _ => String::new(),
    }
}

/// `body` with every line after the first indented by `width` spaces (blank lines stay empty).
fn indent_rest(body: &str, width: usize) -> String {
    let pad = " ".repeat(width);
    let lines: Vec<String> = body
        .split('\n')
        .enumerate()
        .map(|(i, line)| {
            if i > 0 && !line.is_empty() {
                format!("{pad}{line}")
            } else {
                line.to_owned()
            }
        })
        .collect();
    lines.join("\n")
}

/// `body` as a block quote.
fn quoted(body: &str) -> String {
    let lines: Vec<String> = body
        .split('\n')
        .map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect();
    lines.join("\n")
}

thread_local! {
    static INLINE_DEPTH: Cell<i32> = const { Cell::new(0) };
}

/// Counts one level of inline rendering; the level ends when the guard is dropped.
struct DepthGuard;

impl DepthGuard {
    fn enter() -> Option<DepthGuard> {
        let depth = INLINE_DEPTH.with(Cell::get);
        if depth > MAX_INLINE_DEPTH {
            return None;
        }
        INLINE_DEPTH.with(|d| d.set(depth + 1));
        Some(DepthGuard)
    }
}

impl Drop for DepthGuard {
    fn drop(&mut self) {
        INLINE_DEPTH.with(|d| d.set(d.get() - 1));
    }
}

static ONLY_EMBED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^!\[\[([^\]|#]+)(?:#(\^?)([^\]|]+))?(?:\|[^\]]*)?\]\]$").expect("valid pattern")
});

static FOOTNOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[\^([^\]\s]+)\]:[ \t]*").expect("valid pattern"));

/// Renders notes as Pandoc Markdown.
#[derive(Debug, Default)]
pub struct PandocRenderer<'a> {
    links: PandocLinks<'a>,
}

impl<'a> PandocRenderer<'a> {
    pub fn new(links: PandocLinks<'a>) -> PandocRenderer<'a> {
        PandocRenderer { links }
    }

    /// Text escaped so that pandoc reads it literally.
    pub fn escape(text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 8);
        for c in text.chars() {
            if "\\`*_~^$@<[]&#|".contains(c) {
                out.push('\\');
            }
            out.push(c);
        }
        out
    }

    /// Identifier of a heading, without prefix — the one `HtmlRenderer` gives it.
    pub fn heading_anchor(heading: &str) -> String {
        identifier(&HtmlRenderer::heading_anchor(heading))
    }

    /// Identifier of a block ("block-abc123"), without prefix.
    pub fn block_anchor(id: &str) -> String {
        identifier(&HtmlRenderer::block_anchor(id))
    }

    /// `#tag` as Pandoc Markdown.
    pub fn tag_span(tag: &str) -> String {
        format!("[#{}]{{.tag}}", Self::escape(tag))
    }

    fn link(label: &str, destination: Option<&str>) -> String {
        match destination {
            None => format!("[{label}]{{.missing}}"),
            Some("") => label.to_owned(),
            Some(dest) => format!("[{label}]({dest})"),
        }
    }

    fn page_url(&self, l: &Link) -> Option<String> {
        self.links
            .page
            .as_ref()
            .and_then(|f| f(&l.target, &l.heading, &l.block_id))
    }

    /// Destination of a picture from the internet: its copy's (`PandocLinks::web_picture`) or the
    /// URL.
    fn web_picture_destination(&self, url: &str) -> String {
        match self.links.web_picture.as_ref().and_then(|f| f(url)) {
            Some(copy) => copy,
            None => url_destination(url),
        }
    }

    /// Inline Markdown of the Brulion dialect as Pandoc Markdown; line breaks become hard breaks
    /// (`\` at the line end). `inside_link`: the text sits in a link label (no links or tags).
    pub fn render_inline(&self, text: &str, inside_link: bool) -> String {
        if text.is_empty() {
            return String::new();
        }
        let Some(_guard) = DepthGuard::enter() else {
            return guard_line_starts(&plain_text(text));
        };
        let masked = mask_inline_code(text);
        let mut atoms: Vec<InlineAtom> = Vec::new();
        code_and_comment_atoms(text, &masked, &mut atoms, &code_span);
        // Coloured highlights: pandoc's highlight span with Highlightr's class for the colour.
        mark_atoms(&masked, &mut atoms, &|color: HighlightColor| {
            let close = if color == HighlightColor::Default {
                "]{.mark}".to_owned()
            } else {
                format!("]{{.mark .hltr-{}}}", highlight_color_name(color))
            };
            ("[".to_owned(), close)
        });

        // Formulas (docs/SYNTAX.md §11) as pandoc's TeX math: no space inside the dollars.
        for span in find_math_spans(&masked) {
            let tex = text[span.content_from..span.content_to]
                .replace("\r\n", " ")
                .replace(['\n', '\r'], " ");
            let tex = trimmed(&tex);
            let dollars = if span.display { "$$" } else { "$" };
            let out = if tex.is_empty() {
                plain_text(&text[span.from..span.to])
            } else {
                format!("{dollars}{tex}{dollars}")
            };
            atoms.push(InlineAtom::new(span.from, span.to, out));
        }

        // Links, embeds, block references, URLs.
        let scan = extract_inline(text, 0, 0);
        for l in &scan.links {
            let (from, to) = (l.from, l.to);
            if from >= to || to > text.len() {
                continue;
            }
            let source = &text[from..to];
            if inside_link {
                atoms.push(InlineAtom::new(
                    from,
                    to,
                    Self::escape(&visible_text(l, source)),
                ));
                continue;
            }
            atoms.push(InlineAtom::new(from, to, self.link_atom(l, source)));
        }

        // Tags: exactly the ones the parser sees (SYNTAX §3); none inside link labels.
        if !inside_link {
            for tag in find_tags(text) {
                let page = self.links.tag.as_ref().and_then(|f| f(&tag.name));
                let out = match page {
                    Some(page) if !page.is_empty() => {
                        format!("[#{}]({page}){{.tag}}", Self::escape(&tag.name))
                    }
                    _ => Self::tag_span(&tag.name),
                };
                atoms.push(InlineAtom::new(tag.from, tag.to, out));
            }
        }

        // Metadata tokens as words.
        for t in find_tokens(&masked) {
            atoms.push(InlineAtom::new(t.from, t.to, token_span(&t)));
        }

        // Block ids at line ends (hidden), footnote references, backslash escapes.
        for line in split_lines(&masked) {
            if let Some(id) = block_id_at_end(line.text) {
                atoms.push(InlineAtom::new(
                    line.start + id.from,
                    line.start + id.to,
                    String::new(),
                ));
            }
        }
        let bytes = masked.as_bytes();
        let mut search = 0;
        while let Some(rel) = masked[search..].find("[^") {
            let i = search + rel;
            let mut j = i + 2;
            for c in masked[j..].chars() {
                if c == ']' || is_space(c) {
                    break;
                }
                j += c.len_utf8();
            }
            if j > i + 2
                && j < bytes.len()
                && bytes[j] == b']'
                && (j + 1 >= bytes.len() || bytes[j + 1] != b':')
            {
                let label = format!("{}{}", self.links.footnote_prefix, &text[i + 2..j]);
                atoms.push(InlineAtom::new(
                    i,
                    j + 1,
                    format!("[^{}]", identifier(&label)),
                ));
            }
            search = i + 2;
        }
        let mut i = 0;
        while i + 1 < bytes.len() {
            if bytes[i] == b'\\'
                && bytes[i + 1].is_ascii()
                && is_ascii_punct(char::from(bytes[i + 1]))
            {
                atoms.push(InlineAtom::new(i, i + 2, &text[i..i + 2]));
                i += 1;
            }
            i += 1;
        }

        let mut out = render_atoms(text, atoms, &pandoc_marks, &plain_text);
        while out.ends_with("\\\n") {
            out.truncate(out.len() - 2);
        }
        guard_line_starts(&out)
    }

    /// One link of inline text (`source`: as written) in Pandoc Markdown.
    fn link_atom(&self, l: &Link, source: &str) -> String {
        match l.kind {
            LinkKind::Wiki => {
                let mut label = l.display.clone();
                if label.is_empty() {
                    let frag = if !l.heading.is_empty() {
                        l.heading.clone()
                    } else if !l.block_id.is_empty() {
                        format!("^{}", l.block_id)
                    } else {
                        String::new()
                    };
                    label = if l.target.is_empty() {
                        frag
                    } else if frag.is_empty() {
                        l.target.clone()
                    } else {
                        format!("{} > {}", l.target, frag)
                    };
                }
                Self::link(&Self::escape(&label), self.page_url(l).as_deref())
            }
            LinkKind::Embed => {
                let web = is_web_picture_target(&l.target);
                let drawing = if web {
                    None
                } else {
                    self.links.drawing.as_ref().and_then(|f| f(&l.target))
                };
                if let Some(drawing) = drawing {
                    // An Obsidian Excalidraw plugin drawing: its picture.
                    let label = if l.display.is_empty() {
                        paths::basename(&l.target)
                    } else {
                        &l.display
                    };
                    picture_link(&Self::escape(label), &drawing)
                } else if web {
                    // `![[https://…/kot.jpg]]`: a picture from the internet, like
                    // `![](https://…)`.
                    picture_link(
                        &Self::escape(&l.display),
                        &self.web_picture_destination(&l.target),
                    )
                } else if is_attachment_target(&l.target) {
                    let url = self.links.attachment.as_ref().and_then(|f| f(&l.target));
                    let label = Self::escape(if l.display.is_empty() {
                        paths::basename(&l.target)
                    } else {
                        &l.display
                    });
                    match &url {
                        Some(url) if media_kind(&l.target) == MediaKind::Image => {
                            picture_link(&label, url)
                        }
                        _ => Self::link(&label, url.as_deref()),
                    }
                } else {
                    Self::link(
                        &Self::escape(if l.display.is_empty() {
                            &l.target
                        } else {
                            &l.display
                        }),
                        self.page_url(l).as_deref(),
                    )
                }
            }
            LinkKind::Markdown => {
                let image = source.starts_with('!');
                if has_scheme(&l.target) {
                    if !safe_external(&l.target) {
                        return plain_text(source);
                    }
                    if image {
                        let dest = if is_web_picture_target(&l.target) {
                            self.web_picture_destination(&l.target)
                        } else {
                            url_destination(&l.target)
                        };
                        return picture_link(&Self::escape(&l.display), &dest);
                    }
                    let mut shown = self.render_inline(&l.display, true);
                    if shown.is_empty() {
                        shown = Self::escape(&l.target);
                    }
                    return format!("[{shown}]({})", url_destination(&l.target));
                }
                let mut url: Option<String> = if image || is_attachment_target(&l.target) {
                    None
                } else {
                    self.page_url(l)
                };
                if url.is_none() {
                    if let Some(attachment) = &self.links.attachment {
                        url = attachment(&l.target);
                    }
                }
                if url.is_none() && !image {
                    url = self.page_url(l);
                }
                let mut shown = if image {
                    Self::escape(&l.display)
                } else {
                    self.render_inline(&l.display, true)
                };
                if shown.is_empty() && (!image || url.is_none()) {
                    shown = Self::escape(if l.display.is_empty() {
                        paths::basename(&l.target)
                    } else {
                        &l.display
                    });
                }
                match &url {
                    Some(url) if image && media_kind(&l.target) == MediaKind::Image => {
                        picture_link(&shown, url)
                    }
                    _ => Self::link(&shown, url.as_deref()),
                }
            }
            LinkKind::BlockRef | LinkKind::BlockEmbed => {
                match self.links.block.as_ref().and_then(|f| f(&l.target)) {
                    Some((href, text)) => Self::link(&self.render_inline(&text, true), Some(&href)),
                    None => Self::link(&Self::escape(&format!("(({}))", l.target)), None),
                }
            }
            LinkKind::Url => {
                if safe_external(&l.target) {
                    format!("<{}>", url_destination(&l.target))
                } else {
                    plain_text(source)
                }
            }
        }
    }

    /// The block's identifier with prefix (empty without ids or a block id).
    fn anchor_id(&self, block: &Block) -> String {
        if self.links.ids && !block.id.is_empty() {
            format!("{}{}", self.links.id_prefix, Self::block_anchor(&block.id))
        } else {
            String::new()
        }
    }

    fn id_span(&self, block: &Block) -> String {
        let id = self.anchor_id(block);
        if id.is_empty() {
            String::new()
        } else {
            format!("[]{{#{id}}}")
        }
    }

    fn meta_spans(&self, block: &Block) -> String {
        let mut spans: Vec<String> = Vec::new();
        let mut recurrence = false;
        // The tokens as written in the block's own lines (tasks and other blocks alike; reminders
        // come from the parsed block, with the default time filled in).
        for t in find_tokens(&mask_inline_code(&block.raw)) {
            if t.kind == TokenKind::Reminder || t.kind == TokenKind::ReminderCompat {
                continue;
            }
            recurrence = recurrence || t.kind == TokenKind::Recurrence;
            let span = token_span(&t);
            if !span.is_empty() {
                spans.push(span);
            }
        }
        if let Some(task) = &block.task {
            if !recurrence && !task.recurrence.is_empty() {
                // a Logseq repeater
                spans.push(class_span(
                    "recurrence",
                    &tr!("IoMessages", "repeats: %1", task.recurrence),
                ));
            }
        }
        for r in &block.reminders {
            spans.push(if r.alarm {
                class_span("alarm", &tr!("IoMessages", "alarm: %1", r.at))
            } else {
                class_span("reminder", &tr!("IoMessages", "reminder: %1", r.at))
            });
        }
        let mut props: Vec<String> = Vec::new();
        for (key, value) in &block.properties {
            if matches!(
                key.as_str(),
                "id" | "collapsed" | "callouttype" | "calloutfold"
            ) {
                continue;
            }
            let shown = match value {
                Value::StringList(list) => list.join(", "),
                other => other.to_qstring(),
            };
            props.push(class_span("property", &format!("{key}: {shown}")));
        }
        props.sort_by(|a, b| utf16_cmp(a, b));
        spans.extend(props);
        if spans.is_empty() {
            String::new()
        } else {
            format!(" {}", spans.join(" "))
        }
    }

    /// The note's blocks (frontmatter is not rendered), separated by blank lines.
    pub fn render_note(&self, note: &ParsedNote) -> String {
        let roots: Vec<usize> = note
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.parent.is_none())
            .map(|(i, _)| i)
            .collect();
        self.render_blocks(note, &roots, 0)
    }

    /// Blocks `indices` (siblings, in order) of `note` with their children; `level`: their list
    /// level (0: not inside a list; lists nest up to `MAX_LIST_LEVELS`).
    pub fn render_blocks(&self, note: &ParsedNote, indices: &[usize], level: usize) -> String {
        let blocks = listed_items(note, indices, level);
        let mut parts: Vec<String> = Vec::new();
        let mut k = 0;
        while k < blocks.len() {
            let idx = blocks[k];
            let b = &note.blocks[idx];
            if self.links.skip_block == Some(idx) {
                k += 1;
                continue;
            }
            if b.kind != BlockKind::ListItem {
                let block = self.render_block(note, idx);
                if !block.is_empty() {
                    parts.push(block);
                }
                k += 1;
                continue;
            }
            // One list: items of the same kind, one per line (a tight list unless an item holds
            // blank lines itself).
            let ordered = is_ordered_item(b);
            let mut items: Vec<String> = Vec::new();
            while k < blocks.len()
                && note.blocks[blocks[k]].kind == BlockKind::ListItem
                && is_ordered_item(&note.blocks[blocks[k]]) == ordered
            {
                items.push(self.render_list_item(note, blocks[k], level));
                k += 1;
            }
            parts.push(items.join("\n"));
        }
        parts.join("\n\n")
    }

    fn render_list_item(&self, note: &ParsedNote, index: usize, level: usize) -> String {
        let b = &note.blocks[index];
        let mut marker = "-".to_owned();
        if is_ordered_item(b) {
            let first = trimmed(&b.raw);
            let digits: usize = first
                .chars()
                .take_while(|&c| c.len_utf16() == 1 && is_digit(c))
                .map(char::len_utf8)
                .sum();
            marker = first[..digits + 1].to_owned();
        }
        // A list item that is one fenced block (`/Math formula` in an outline or a journal writes
        // "- ```math") is that block, like the editor shows it.
        let fence = if b.task.is_some() {
            None
        } else {
            item_fence(&b.text)
        };
        let embedded = if b.task.is_some() || fence.is_some() {
            String::new()
        } else {
            self.embedded_content(&b.text)
        };
        let mut content = if let Some((lang, code)) = &fence {
            code_block(lang, code, &self.anchor_id(b))
        } else if !embedded.is_empty() {
            embedded
        } else {
            let mut text = self.render_inline(&b.text, false);
            let mut boxed = "";
            let mut status = String::new();
            if let Some(task) = &b.task {
                match task.status {
                    TaskStatus::Todo => boxed = "[ ] ",
                    TaskStatus::Done => boxed = "[x] ",
                    TaskStatus::Cancelled => {
                        boxed = "[x] ";
                        if !text.is_empty() {
                            text = format!("~~{text}~~");
                        }
                    }
                    TaskStatus::Doing => {
                        boxed = "[ ] ";
                        status = format!(
                            " {}",
                            class_span("status", &tr!("IoMessages", "in progress"))
                        );
                    }
                    TaskStatus::Deferred => {
                        boxed = "[ ] ";
                        status =
                            format!(" {}", class_span("status", &tr!("IoMessages", "deferred")));
                    }
                }
            }
            format!(
                "{boxed}{}{text}{status}{}",
                self.id_span(b),
                self.meta_spans(b)
            )
        };
        if !b.children.is_empty() && level + 1 < MAX_LIST_LEVELS {
            // (else `listed_items` lists them after it)
            let lists = b
                .children
                .iter()
                .all(|&c| note.blocks[c].kind == BlockKind::ListItem);
            let children = self.render_blocks(note, &b.children, level + 1);
            if !children.is_empty() {
                let separator = if content.is_empty() {
                    ""
                } else if lists {
                    "\n"
                } else {
                    "\n\n"
                };
                content.push_str(separator);
                content.push_str(&children);
            }
        }
        indent_rest(&format!("{marker} {content}"), utf16_len(&marker) + 1)
    }

    fn embedded_content(&self, text: &str) -> String {
        let Some(embed) = &self.links.embed else {
            return String::new();
        };
        let Some(m) = ONLY_EMBED.captures(trimmed(text)) else {
            return String::new();
        };
        let target = m.get(1).map_or("", |c| c.as_str());
        if is_attachment_target(target) {
            return String::new();
        }
        let is_block = m.get(2).is_some_and(|c| !c.as_str().is_empty());
        let frag = m.get(3).map_or("", |c| c.as_str());
        let content = embed(
            trimmed(target),
            if is_block { "" } else { frag },
            if is_block { frag } else { "" },
        );
        if content.is_empty() {
            String::new()
        } else {
            fenced_div(".embed", &content)
        }
    }

    fn render_table(&self, source: &str) -> String {
        let rows: Vec<&str> = source.split('\n').filter(|r| !r.is_empty()).collect();
        if rows.is_empty() {
            return String::new();
        }
        let header = table_cells(rows[0]);
        // (parsed once, not per column)
        let second = if rows.len() > 1 {
            table_cells(rows[1])
        } else {
            Vec::new()
        };
        let has_delimiter = !second.is_empty()
            && trimmed(&second.concat().replace('-', "").replace(':', "")).is_empty();
        let delimiter: Vec<&str> = (0..header.len())
            .map(|c| {
                let cell = if has_delimiter {
                    second.get(c).map_or("", String::as_str)
                } else {
                    ""
                };
                let left = cell.starts_with(':');
                let right = cell.ends_with(':');
                if left && right {
                    ":-:"
                } else if right {
                    "--:"
                } else if left {
                    ":--"
                } else {
                    "---"
                }
            })
            .collect();
        let row = |cells: &[String]| -> String {
            let out: Vec<String> = cells
                .iter()
                .map(|cell| {
                    let content = if cell.starts_with('=') {
                        code_span(cell)
                    } else {
                        self.render_inline(cell, false)
                    };
                    // Every '|' of the cell escaped once (text escapes its own; code and links
                    // may hold some).
                    content
                        .replace('\n', " ")
                        .replace("\\|", "|")
                        .replace('|', "\\|")
                })
                .collect();
            format!("| {} |", out.join(" | "))
        };
        let mut out = vec![row(&header), format!("|{}|", delimiter.join("|"))];
        for r in rows.iter().skip(if has_delimiter { 2 } else { 1 }) {
            out.push(row(&table_cells(r)));
        }
        out.join("\n")
    }

    fn render_block(&self, note: &ParsedNote, index: usize) -> String {
        let b = &note.blocks[index];
        let id = self.anchor_id(b);
        let with_id = |body: String| -> String {
            if id.is_empty() {
                body
            } else {
                fenced_div(&format!("#{id}"), &body)
            }
        };
        match b.kind {
            BlockKind::Frontmatter => String::new(),
            BlockKind::Heading => {
                let level = (b.heading_level as i64 + i64::from(self.links.heading_shift))
                    .clamp(1, 6) as usize;
                let mut out = format!(
                    "{} {}{}",
                    "#".repeat(level),
                    self.render_inline(&b.text, false),
                    self.meta_spans(b)
                );
                if self.links.ids {
                    out.push_str(&format!(
                        " {{#{}{}}}",
                        self.links.id_prefix,
                        if b.id.is_empty() {
                            Self::heading_anchor(&b.text)
                        } else {
                            Self::block_anchor(&b.id)
                        }
                    ));
                }
                out
            }
            BlockKind::Paragraph => {
                // A paragraph that is only a page embed shows the embedded page.
                let embedded = self.embedded_content(&b.text);
                if !embedded.is_empty() {
                    return with_id(embedded);
                }
                // Footnote definitions, one per line that starts with "[^label]:".
                if FOOTNOTE.is_match(&b.text) {
                    let mut notes: Vec<String> = Vec::new();
                    let mut label = String::new();
                    let mut lines: Vec<String> = Vec::new();
                    for line in b.text.split('\n') {
                        if let Some(m) = FOOTNOTE.captures(line) {
                            self.flush_footnote(&mut notes, &label, &mut lines);
                            label = m.get(1).map_or("", |c| c.as_str()).to_owned();
                            let end = m.get(0).map_or(0, |c| c.end());
                            lines.push(line[end..].to_owned());
                        } else {
                            lines.push(line.to_owned());
                        }
                    }
                    self.flush_footnote(&mut notes, &label, &mut lines);
                    return notes.join("\n\n");
                }
                format!(
                    "{}{}{}",
                    self.id_span(b),
                    self.render_inline(&b.text, false),
                    self.meta_spans(b)
                )
            }
            BlockKind::Code => code_block(b.lang.split(' ').next().unwrap_or(""), &b.text, &id),
            BlockKind::Table => with_id(self.render_table(&b.text)),
            BlockKind::Quote => {
                if !b.children.is_empty() {
                    return with_id(quoted(&self.render_blocks(note, &b.children, 0)));
                }
                let mut paragraphs: Vec<String> = Vec::new();
                let mut current: Vec<&str> = Vec::new();
                for line in b.text.split('\n') {
                    let mut v = trimmed(line);
                    while v.starts_with('>') {
                        v = trimmed(&v[1..]);
                    }
                    if v.is_empty() {
                        if !current.is_empty() {
                            paragraphs.push(self.render_inline(&current.join("\n"), false));
                        }
                        current.clear();
                    } else {
                        current.push(v);
                    }
                }
                if !current.is_empty() {
                    paragraphs.push(self.render_inline(&current.join("\n"), false));
                }
                with_id(quoted(&paragraphs.join("\n\n")))
            }
            BlockKind::Callout => {
                let mut ty = to_lower(
                    &b.properties
                        .get("callouttype")
                        .map(Value::to_qstring)
                        .unwrap_or_default(),
                );
                if ty.is_empty() {
                    ty = "note".to_owned();
                }
                let ty = identifier(&ty);
                let mut parts: Vec<String> = Vec::new();
                let title = self.render_inline(&callout_title(b), false);
                if !title.is_empty() {
                    parts.push(if title.contains("**") {
                        format!("[{title}]{{.callout-title}}")
                    } else {
                        format!("**{title}**")
                    });
                }
                let rest = b.text.split_once('\n').map_or("", |(_, rest)| rest);
                if !trimmed(rest).is_empty() {
                    parts.push(self.render_inline(trimmed(rest), false));
                }
                if !b.children.is_empty() {
                    parts.push(self.render_blocks(note, &b.children, 0));
                }
                fenced_div(
                    &format!(
                        "{}.callout .callout-{ty}",
                        if id.is_empty() {
                            String::new()
                        } else {
                            format!("#{id} ")
                        }
                    ),
                    &parts.join("\n\n"),
                )
            }
            BlockKind::Rule => "* * *".to_owned(),
            BlockKind::Html => code_block("", &b.text, &id),
            BlockKind::ListItem => self.render_list_item(note, index, 0),
        }
    }

    /// Adds the footnote `label` made of `lines` to `notes` (nothing without a label) and empties
    /// `lines`.
    fn flush_footnote(&self, notes: &mut Vec<String>, label: &str, lines: &mut Vec<String>) {
        if !label.is_empty() {
            notes.push(format!(
                "[^{}]: {}",
                identifier(&format!("{}{label}", self.links.footnote_prefix)),
                indent_rest(&self.render_inline(&lines.join("\n"), false), 4)
            ));
        }
        lines.clear();
    }
}
