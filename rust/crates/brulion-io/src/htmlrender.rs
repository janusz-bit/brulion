//! Full HTML rendering of notes for the HTML exporters (`htmlrender_p.h`, `htmlrender.cpp`):
//! blocks of a [`ParsedNote`] become semantic HTML (headings, paragraphs, nested lists, task
//! checkboxes, code, Mermaid diagrams and charts as SVG with their source, tables, quotes,
//! callouts, rules), inline Markdown of the Brulion dialect becomes
//! `<strong>`/`<em>`/`<del>`/`<mark>`/`<code>`, links, images, tags, block references and date
//! chips. Everything not recognised is escaped — raw HTML in notes is shown as text, never
//! interpreted.

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_calc::CalcLocale;
use brulion_calc::parse_table;
use brulion_chart::{PageSources, QueryCounts, SourceCalc, SourceTable};
use brulion_dates::iso_date;
use brulion_diagram::svg::SvgOptions as DiagramSvgOptions;
use brulion_diagram::{Scene, approximate_metrics, dark_palette, light_palette};
use brulion_markdown::highlight::{HighlightColor, mark_open_tag};
use brulion_markdown::inlines::{extract_inline, find_tags};
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::math::find_math_spans;
use brulion_markdown::tokens::{
    Token, TokenKind, block_id_at_end, find_tokens, priority_emoji, recurrence_of,
};
use brulion_markdown::{
    Block, BlockKind, Link, LinkKind, ParsedNote, Priority, TagStyle, TagStyles, TaskStatus, Value,
    render_math, tag_style_of,
};
use brulion_text::split_lines;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::{is_letter_or_number, is_space, to_lower};
use regex::Regex;

use crate::rendercommon::{
    InlineAtom, MAX_LIST_LEVELS, MediaKind, callout_title, code_and_comment_atoms, has_scheme,
    is_ascii_punct, is_attachment_target, is_math_fence, is_ordered_item, is_web_picture_target,
    item_fence, listed_items, mark_atoms, media_kind, render_atoms, safe_external, table_cells,
    visible_text,
};

const MAX_INLINE_DEPTH: i32 = 2;

/// href of a page link (target as written, heading / block id fragment); `None` when the page
/// does not exist.
pub type PageUrl<'a> = Box<dyn Fn(&str, &str, &str) -> Option<String> + 'a>;
/// URL of something by one text (an attachment, a drawing's picture, a copy of a web picture);
/// `None` when there is none.
pub type UrlOf<'a> = Box<dyn Fn(&str) -> Option<String> + 'a>;
/// A text by one text (the href of a tag page).
pub type TextOf<'a> = Box<dyn Fn(&str) -> String + 'a>;
/// href and text of a referenced block (an empty href: the text alone); `None` when unknown.
pub type BlockUrl<'a> = Box<dyn Fn(&str) -> Option<(String, String)> + 'a>;
/// HTML of an embedded page (target, heading, block id); empty when unavailable.
pub type EmbedHtml<'a> = Box<dyn Fn(&str, &str, &str) -> String + 'a>;
/// The groups of a ```chart block's `query:` run in the note's vault.
pub type ChartQuery = Rc<dyn Fn(&str) -> QueryCounts>;

/// How links of the rendered note are turned into URLs (all optional).
#[derive(Default)]
pub struct HtmlLinks<'a> {
    /// href of a page link; `None` when the page does not exist (rendered as a "missing" span). An
    /// empty target is a same-page link.
    pub page: Option<PageUrl<'a>>,
    /// URL of an attachment (target as written); `None` when missing.
    pub attachment: Option<UrlOf<'a>>,
    /// href of a tag page; unset: tags are plain spans.
    pub tag: Option<TextOf<'a>>,
    /// href and text of a referenced block.
    pub block: Option<BlockUrl<'a>>,
    /// src of the picture of an Obsidian Excalidraw plugin drawing an embed names
    /// (`![[Szkic.excalidraw]]`, `![[Szkic.excalidraw.md]]`: `ExportVault::drawing_picture`).
    pub drawing: Option<UrlOf<'a>>,
    /// HTML of an embedded page (`![[Page]]` alone in a block); empty when unavailable.
    pub embed: Option<EmbedHtml<'a>>,
    /// src of the copy of a picture from the internet (the URL as the link target gives it) the
    /// export includes; `None` or unset: the picture keeps its URL.
    pub web_picture: Option<UrlOf<'a>>,
    /// Prefix of element ids (several notes in one document need distinct ids).
    pub id_prefix: String,
    /// Pictures, audio and video as links to them instead of `<img>` / `<audio>` / `<video>` (the
    /// clipboard: [`crate::clipboardhtml::clipboard_html`]).
    pub media_as_links: bool,
    /// ```mermaid and ```chart blocks as their source (`<pre>`) instead of the diagram's SVG (the
    /// clipboard: apps a copy is pasted into seldom show inline SVG).
    pub diagrams_as_source: bool,
    /// The groups of a ```chart block's `query:` run in the note's vault; unset: such a chart
    /// stays its source. (The closure owns what it reads: an exporter holds its vault in an `Rc`.)
    pub chart_query: Option<ChartQuery>,
    /// Extensions' styles of blocks by tag (`ExportInput::tag_styles`): a styled block gets them as
    /// its element's style ([`tint_style`]).
    pub tag_styles: TagStyles,
}

impl fmt::Debug for HtmlLinks<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HtmlLinks")
            .field("id_prefix", &self.id_prefix)
            .field("media_as_links", &self.media_as_links)
            .field("diagrams_as_source", &self.diagrams_as_source)
            .finish_non_exhaustive()
    }
}

fn esc(s: &str) -> String {
    HtmlRenderer::escape(s)
}

/// Qt's `QString::trimmed()`.
fn trimmed(s: &str) -> &str {
    s.trim_matches(is_space)
}

fn escape_with_breaks(s: &str) -> String {
    esc(s)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "<br>")
}

fn attr(value: &str) -> String {
    format!("\"{}\"", esc(value))
}

fn chip(cls: &str, text: &str) -> String {
    format!("<span class=\"chip {cls}\">{}</span>", esc(text))
}

/// A link to `href` showing `content` (HTML).
fn anchor_tag(cls: &str, href: &str, content: &str) -> String {
    format!("<a class=\"{cls}\" href={}>{content}</a>", attr(href))
}

/// A link to the external `url` showing `content` (HTML).
fn external_anchor_tag(url: &str, content: &str) -> String {
    format!(
        "<a class=\"external\" href={} rel=\"noopener\">{content}</a>",
        attr(url)
    )
}

/// What a link to something that does not exist shows.
fn missing(label: &str) -> String {
    format!("<span class=\"missing\">{}</span>", esc(label))
}

fn image_tag(src: &str, alt: &str) -> String {
    let dims = brulion_markdown::parse_embed_size(alt);
    let effective_alt = if dims.width.is_some() {
        dims.alt.as_str()
    } else {
        alt
    };
    let mut size_attrs = String::new();
    if let Some(w) = dims.width {
        size_attrs.push_str(&format!(" width=\"{w}\""));
    }
    if let Some(h) = dims.height {
        size_attrs.push_str(&format!(" height=\"{h}\""));
    }
    format!(
        "<img src={} alt={}{size_attrs} loading=\"lazy\">",
        attr(src),
        attr(effective_alt)
    )
}

/// An attachment as `<img>` / `<audio>` / `<video>` / link; the kind comes from `file_name`.
fn media_html(url: &str, label: &str, file_name: &str) -> String {
    match media_kind(file_name) {
        MediaKind::Image => image_tag(url, label),
        MediaKind::Audio => format!("<audio controls src={}></audio>", attr(url)),
        MediaKind::Video => format!("<video controls src={}></video>", attr(url)),
        MediaKind::Other => anchor_tag("attachment", url, &esc(label)),
    }
}

fn html_marks(ch: char, count: i32) -> (String, String) {
    if ch == '~' {
        return ("<del>".into(), "</del>".into());
    }
    if ch == '=' {
        return ("<mark>".into(), "</mark>".into());
    }
    if count == 2 {
        ("<strong>".into(), "</strong>".into())
    } else {
        ("<em>".into(), "</em>".into())
    }
}

fn priority_name(p: Priority) -> &'static str {
    match p {
        Priority::Highest => "highest",
        Priority::High => "high",
        Priority::Medium => "medium",
        Priority::Low => "low",
        Priority::Lowest => "lowest",
        Priority::None => "",
    }
}

fn status_name(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

fn priority_chip(p: Priority) -> String {
    format!(
        "<span class=\"chip priority priority-{}\">{}</span>",
        priority_name(p),
        esc(priority_emoji(p))
    )
}

/// The chip class of a metadata token of inline text.
fn chip_class(t: &Token) -> &'static str {
    match t.kind {
        TokenKind::Due => "due",
        TokenKind::Scheduled | TokenKind::Start => "scheduled",
        TokenKind::Reminder | TokenKind::ReminderCompat => {
            if t.alarm {
                "alarm"
            } else {
                "reminder"
            }
        }
        TokenKind::Recurrence => "recurrence",
        TokenKind::Planning => {
            if t.field == TokenKind::Due {
                "due"
            } else {
                "scheduled"
            }
        }
        _ => "meta",
    }
}

/// `scene` as SVG: light, and dark when the reader's browser prefers dark (`brulion_diagram::svg`).
fn svg_html(scene: &Scene, fallback_title: &str) -> String {
    let dark = dark_palette();
    let options = DiagramSvgOptions {
        fallback_title: fallback_title.to_owned(),
        ..DiagramSvgOptions::default()
    };
    brulion_diagram::svg::to_svg(scene, &light_palette(), Some(&dark), &options)
}

/// A fenced code block as HTML: fenced math (```math, latex, tex) is display-only, so the export
/// shows the formula, not its LaTeX source (docs/SYNTAX.md §11); a ```mermaid diagram Brulion
/// draws is its SVG (light, and dark when the reader's browser prefers dark) with the source
/// folded under it (docs/SYNTAX.md §11 "Mermaid diagrams") — one it cannot draw (a mistake, a type
/// it does not draw yet) and every diagram with `diagrams_as_source` stay code. `id`: attribute
/// text or empty.
fn code_block_html(lang: &str, code: &str, id: &str, diagrams_as_source: bool) -> String {
    if is_math_fence(lang) {
        return format!("<div class=\"math\"{id}>{}</div>", render_math(code, true));
    }
    if !diagrams_as_source && to_lower(lang) == "mermaid" {
        let r = brulion_diagram::render(code, &approximate_metrics(14.0));
        if r.ok() {
            return format!(
                "<figure class=\"mermaid\"{id}>{}<details><summary>{}</summary><pre><code class=\"language-mermaid\">{}</code></pre></details></figure>",
                svg_html(&r.scene, &tr!("IoMessages", "Diagram")),
                esc(&tr!("IoMessages", "Diagram source")),
                esc(code)
            );
        }
    }
    let cls = if lang.is_empty() {
        String::new()
    } else {
        format!(" class={}", attr(&format!("language-{lang}")))
    };
    format!("<pre{id}><code{cls}>{}</code></pre>", esc(code))
}

/// A tint's colour as red, green and blue (0–255).
#[derive(Debug, Clone, Copy)]
struct Rgb {
    red: u32,
    green: u32,
    blue: u32,
}

impl Rgb {
    fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.red, self.green, self.blue)
    }
}

static HEX_TINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^#[0-9a-fA-F]{6}$").expect("valid pattern"));

/// The colour of a block's tint: the export's palette for the theme's names (as the stylesheet's
/// links, callouts and dates), "#rrggbb" as written; `None` for anything else.
fn tint_color(tint: &str) -> Option<Rgb> {
    let named = |red, green, blue| Some(Rgb { red, green, blue });
    match tint {
        "accent" => return named(0x2c, 0x6a, 0xa3),
        "success" => return named(0x2a, 0x6e, 0x44),
        "danger" => return named(0xb2, 0x3c, 0x31),
        "warning" => return named(0xc2, 0x7c, 0x0e),
        "info" => return named(0x2a, 0x7d, 0x9c),
        "neutral" => return named(0x6b, 0x72, 0x80),
        _ => {}
    }
    if !HEX_TINT.is_match(tint) {
        return None;
    }
    let channel = |at: usize| u32::from_str_radix(&tint[at..at + 2], 16).unwrap_or(0);
    named(channel(1), channel(3), channel(5))
}

/// The style attribute (` style="…"`, "" for none) of a block drawn in `style`: a light
/// background (the tint at 14 %, also on a dark page), a 3 px bar at the left edge. The tint is one
/// of the theme's names (the export's palette) or "#rrggbb"; anything else draws nothing — what
/// reaches CSS is only a colour of ours.
pub fn tint_style(style: &TagStyle) -> String {
    let Some(color) = tint_color(&style.tint) else {
        return String::new();
    };
    if !style.fill && !style.bar {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    if style.fill {
        parts.push(format!(
            "background-color:rgba({},{},{},0.14)",
            color.red, color.green, color.blue
        ));
    }
    if style.bar {
        parts.push(format!("border-left:3px solid {}", color.hex()));
        parts.push("padding-left:.5em".to_owned());
    }
    format!(" style=\"{}\"", parts.join(";"))
}

thread_local! {
    static INLINE_DEPTH: Cell<i32> = const { Cell::new(0) };
}

/// Counts one level of inline rendering (links inside links render their label again); the
/// level ends when the guard is dropped.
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

/// Translates the chart's texts (context "ChartMessages", the C++'s).
fn chart_text(source: &'static str) -> String {
    brulion_tr::translate("ChartMessages", source, "")
}

/// Renders notes as HTML.
#[derive(Debug, Default)]
pub struct HtmlRenderer<'a> {
    links: HtmlLinks<'a>,
}

impl<'a> HtmlRenderer<'a> {
    pub fn new(links: HtmlLinks<'a>) -> HtmlRenderer<'a> {
        HtmlRenderer { links }
    }

    /// HTML escaping of text (& < > " ').
    pub fn escape(text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 16);
        for c in text.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#39;"),
                _ => out.push(c),
            }
        }
        out
    }

    /// Element id of a heading ("Plan na jutro" -> "plan-na-jutro"), without prefix.
    pub fn heading_anchor(heading: &str) -> String {
        let mut out = String::new();
        let mut dash = false;
        for c in to_lower(heading).chars() {
            // (`QChar::isLetterOrNumber()` is false for the halves of a surrogate pair.)
            if c.len_utf16() == 1 && (is_letter_or_number(c) || c == '_') {
                if dash && !out.is_empty() {
                    out.push('-');
                }
                out.push(c);
                dash = false;
            } else {
                dash = true;
            }
        }
        if out.is_empty() {
            "section".to_owned()
        } else {
            out
        }
    }

    /// Element id of a block ("block-abc123"), without prefix.
    pub fn block_anchor(id: &str) -> String {
        format!("block-{id}")
    }

    /// href of the page `link` names (`HtmlLinks::page`); `None` when it is missing or unset.
    fn page_url(&self, link: &Link) -> Option<String> {
        self.links
            .page
            .as_ref()
            .and_then(|f| f(&link.target, &link.heading, &link.block_id))
    }

    /// A picture from the internet (`url` an http(s) URL): `<img>` of the URL or of its copy
    /// (`HtmlLinks::web_picture`), a link with `media_as_links`.
    fn web_picture_html(&self, url: &str, alt: &str) -> String {
        if self.links.media_as_links {
            return media_html(url, if alt.is_empty() { url } else { alt }, "");
        }
        let copy = self.links.web_picture.as_ref().and_then(|f| f(url));
        image_tag(copy.as_deref().unwrap_or(url), alt)
    }

    /// Inline Markdown as HTML (line breaks -> `<br>`). `inside_link`: the text sits inside a
    /// link (a link label, a block reference): links show their visible text without an anchor and
    /// tags are plain text — the parser sees no tags there and anchors must not nest.
    pub fn render_inline(&self, text: &str, inside_link: bool) -> String {
        if text.is_empty() {
            return String::new();
        }
        let Some(_guard) = DepthGuard::enter() else {
            return escape_with_breaks(text);
        };
        let masked = mask_inline_code(text);
        let mut atoms: Vec<InlineAtom> = Vec::new();
        code_and_comment_atoms(text, &masked, &mut atoms, &|content: &str| {
            format!("<code>{}</code>", esc(content))
        });
        // Coloured highlights: `<mark>` with the palette's colour as Brulion writes it
        // (Highlightr's).
        mark_atoms(&masked, &mut atoms, &|color: HighlightColor| {
            let open = if color == HighlightColor::Default {
                "<mark>".to_owned()
            } else {
                mark_open_tag(color)
            };
            (open, "</mark>".to_owned())
        });

        // Formulas: $…$ and $$…$$ (docs/SYNTAX.md §11). The scan runs on the masked text, so a
        // formula inside code or a comment is not one; a link label gets one through
        // `render_inline` of the label.
        for span in find_math_spans(&masked) {
            let cls = if span.display { "math display" } else { "math" };
            atoms.push(InlineAtom::new(
                span.from,
                span.to,
                format!(
                    "<span class=\"{cls}\">{}</span>",
                    render_math(&text[span.content_from..span.content_to], span.display)
                ),
            ));
        }

        // Links, embeds, block references, URLs; inside a link only their visible text.
        let scan = extract_inline(text, 0, 0);
        for l in &scan.links {
            if l.from >= l.to || l.to > text.len() {
                continue;
            }
            let source = &text[l.from..l.to];
            let out = if inside_link {
                esc(&visible_text(l, source))
            } else {
                self.link_html(l, source)
            };
            atoms.push(InlineAtom::new(l.from, l.to, out));
        }

        // Tags: exactly the ones the parser sees (SYNTAX §3); none inside link labels.
        let tags = if inside_link {
            Vec::new()
        } else {
            find_tags(text)
        };
        for tag in &tags {
            let href = self
                .links
                .tag
                .as_ref()
                .map(|f| f(&tag.name))
                .unwrap_or_default();
            let shown = format!("#{}", esc(&tag.name));
            let out = if href.is_empty() {
                format!("<span class=\"tag\">{shown}</span>")
            } else {
                anchor_tag("tag", &href, &shown)
            };
            atoms.push(InlineAtom::new(tag.from, tag.to, out));
        }

        // Metadata tokens as chips.
        for t in find_tokens(&masked) {
            atoms.push(InlineAtom::new(
                t.from,
                t.to,
                chip(chip_class(&t), &text[t.from..t.to]),
            ));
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
                atoms.push(InlineAtom::new(
                    i,
                    j + 1,
                    format!("<sup class=\"footnote\">{}</sup>", esc(&text[i + 2..j])),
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
                atoms.push(InlineAtom::new(i, i + 2, esc(&text[i + 1..i + 2])));
                i += 1;
            }
            i += 1;
        }

        let mut out = render_atoms(text, atoms, &html_marks, &escape_with_breaks);
        while out.ends_with("<br>") {
            out.truncate(out.len() - 4);
        }
        out
    }

    /// A link of inline text (`source`: as written) as HTML.
    fn link_html(&self, l: &Link, source: &str) -> String {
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
                        format!("{} › {}", l.target, frag)
                    };
                }
                match self.page_url(l) {
                    Some(href) => anchor_tag("internal", &href, &esc(&label)),
                    None => missing(&label),
                }
            }
            LinkKind::Embed => {
                if let Some(xurl) = brulion_markdown::parse_x_post_url(&l.target) {
                    let label = if l.display.is_empty() {
                        xurl.canonical_url.as_str()
                    } else {
                        &l.display
                    };
                    return external_anchor_tag(&xurl.canonical_url, &esc(label));
                }
                if let Some(yturl) = brulion_markdown::parse_youtube_url(&l.target) {
                    let label = if l.display.is_empty() {
                        yturl.canonical_url.as_str()
                    } else {
                        &l.display
                    };
                    return external_anchor_tag(&yturl.canonical_url, &esc(label));
                }
                if let Some(murl) = brulion_markdown::parse_media_embed_url(&l.target) {
                    let label = if l.display.is_empty() {
                        murl.canonical_url.as_str()
                    } else {
                        &l.display
                    };
                    return external_anchor_tag(&murl.canonical_url, &esc(label));
                }
                if let Some(surl) = brulion_markdown::parse_social_embed_url(&l.target) {
                    let label = if l.display.is_empty() {
                        surl.canonical_url.as_str()
                    } else {
                        &l.display
                    };
                    return external_anchor_tag(&surl.canonical_url, &esc(label));
                }
                // `![[https://…/kot.jpg]]`: a picture from the internet, like `![](https://…)` —
                // never a missing attachment for its extension.
                if is_web_picture_target(&l.target) {
                    return self.web_picture_html(&l.target, &l.display);
                }
                let label = if l.display.is_empty() {
                    paths::basename(&l.target).to_owned()
                } else {
                    l.display.clone()
                };
                // An Obsidian Excalidraw plugin drawing: its picture.
                if let Some(drawing) = self.links.drawing.as_ref().and_then(|f| f(&l.target)) {
                    return if self.links.media_as_links {
                        media_html(&drawing, &label, "")
                    } else {
                        format!(
                            "<img class=\"drawing\" src={} alt={} loading=\"lazy\">",
                            attr(&drawing),
                            attr(&label)
                        )
                    };
                }
                if is_attachment_target(&l.target) {
                    let url = self.links.attachment.as_ref().and_then(|f| f(&l.target));
                    return match url {
                        Some(url) => media_html(
                            &url,
                            &label,
                            if self.links.media_as_links {
                                ""
                            } else {
                                &l.target
                            },
                        ),
                        None => missing(&label),
                    };
                }
                let page_label = format!(
                    "⧉ {}",
                    if l.display.is_empty() {
                        &l.target
                    } else {
                        &l.display
                    }
                );
                match self.page_url(l) {
                    Some(href) => anchor_tag("embed-link", &href, &esc(&page_label)),
                    None => missing(&page_label),
                }
            }
            LinkKind::Markdown => self.markdown_link_html(l, source),
            LinkKind::BlockRef | LinkKind::BlockEmbed => {
                let Some((href, text)) = self.links.block.as_ref().and_then(|f| f(&l.target))
                else {
                    return missing(&format!("(({}))", l.target));
                };
                let cls = if l.kind == LinkKind::BlockRef {
                    "block-ref"
                } else {
                    "block-embed"
                };
                let content = self.render_inline(&text, true);
                if href.is_empty() {
                    format!("<span class=\"{cls}\">{content}</span>")
                } else {
                    anchor_tag(cls, &href, &content)
                }
            }
            LinkKind::Url => {
                if !safe_external(&l.target) {
                    return esc(source);
                }
                // `<https://…>` shows the URL between the brackets.
                let shown = if source.starts_with('<') && source.len() >= 2 {
                    &source[1..source.len() - 1]
                } else {
                    &l.target
                };
                external_anchor_tag(&l.target, &esc(shown))
            }
        }
    }

    fn markdown_link_html(&self, l: &Link, source: &str) -> String {
        let image = source.starts_with('!');
        // The label as HTML, else the target.
        let shown = || {
            let label = self.render_inline(&l.display, true);
            if label.is_empty() {
                esc(&l.target)
            } else {
                label
            }
        };
        if has_scheme(&l.target) {
            if !safe_external(&l.target) {
                return esc(source);
            }
            if image && let Some(xurl) = brulion_markdown::parse_x_post_url(&l.target) {
                let label = if l.display.is_empty() {
                    xurl.canonical_url.as_str()
                } else {
                    &l.display
                };
                return external_anchor_tag(&xurl.canonical_url, &esc(label));
            }
            if image && let Some(yturl) = brulion_markdown::parse_youtube_url(&l.target) {
                let label = if l.display.is_empty() {
                    yturl.canonical_url.as_str()
                } else {
                    &l.display
                };
                return external_anchor_tag(&yturl.canonical_url, &esc(label));
            }
            if image && let Some(murl) = brulion_markdown::parse_media_embed_url(&l.target) {
                let label = if l.display.is_empty() {
                    murl.canonical_url.as_str()
                } else {
                    &l.display
                };
                return external_anchor_tag(&murl.canonical_url, &esc(label));
            }
            if image && let Some(surl) = brulion_markdown::parse_social_embed_url(&l.target) {
                let label = if l.display.is_empty() {
                    surl.canonical_url.as_str()
                } else {
                    &l.display
                };
                return external_anchor_tag(&surl.canonical_url, &esc(label));
            }
            if image && is_web_picture_target(&l.target) {
                return self.web_picture_html(&l.target, &l.display);
            }
            if image && self.links.media_as_links {
                let label = if l.display.is_empty() {
                    &l.target
                } else {
                    &l.display
                };
                return media_html(&l.target, label, "");
            }
            return if image {
                image_tag(&l.target, &l.display)
            } else {
                external_anchor_tag(&l.target, &shown())
            };
        }
        let mut url: Option<String> = None;
        if !image && !is_attachment_target(&l.target) {
            url = self.page_url(l);
        }
        if url.is_none() {
            url = self.links.attachment.as_ref().and_then(|f| f(&l.target));
        }
        if url.is_none() && !image {
            url = self.page_url(l);
        }
        let Some(url) = url else {
            return missing(if l.display.is_empty() {
                &l.target
            } else {
                &l.display
            });
        };
        if !image {
            return anchor_tag("internal", &url, &shown());
        }
        if self.links.media_as_links {
            let label = if l.display.is_empty() {
                paths::basename(&l.target)
            } else {
                &l.display
            };
            return media_html(&url, label, "");
        }
        media_html(&url, &l.display, &l.target)
    }

    fn meta_chips(&self, block: &Block) -> String {
        let mut chips: Vec<String> = Vec::new();
        if let Some(t) = &block.task {
            if t.priority != Priority::None {
                chips.push(priority_chip(t.priority));
            }
            if let Some(start) = &t.start {
                chips.push(chip("scheduled", &format!("🛫 {start}")));
            }
            if let Some(scheduled) = &t.scheduled {
                chips.push(chip("scheduled", &format!("⏳ {scheduled}")));
            }
            if let Some(due) = &t.due {
                chips.push(chip("due", &format!("📅 {due}")));
            }
            if !t.recurrence.is_empty() {
                chips.push(chip("recurrence", &format!("🔁 {}", t.recurrence)));
            }
            if let Some(done) = t.done_date {
                chips.push(chip("done", &format!("✅ {}", iso_date(done))));
            }
            if let Some(cancelled) = t.cancelled_date {
                chips.push(chip("done", &format!("❌ {}", iso_date(cancelled))));
            }
        } else {
            // A block that is no task keeps the dates, recurrence and priority written in it (the
            // parsed note has them for tasks only; its text lost them with the other tokens).
            for tok in find_tokens(&mask_inline_code(&block.raw)) {
                let mut when = tok.date.map(iso_date).unwrap_or_default();
                if let Some(time) = tok.time {
                    when.push_str(&format!(" {:02}:{:02}", time.hour(), time.minute()));
                }
                match tok.kind {
                    TokenKind::Priority => {
                        if tok.priority != Priority::None {
                            chips.push(priority_chip(tok.priority));
                        }
                    }
                    TokenKind::Start => chips.push(chip("scheduled", &format!("🛫 {when}"))),
                    TokenKind::Scheduled => chips.push(chip("scheduled", &format!("⏳ {when}"))),
                    TokenKind::Due => chips.push(chip("due", &format!("📅 {when}"))),
                    TokenKind::Done => chips.push(chip("done", &format!("✅ {when}"))),
                    TokenKind::Cancelled => chips.push(chip("done", &format!("❌ {when}"))),
                    // (with reminders, the reminder's chip has it)
                    TokenKind::Recurrence if block.reminders.is_empty() => {
                        chips.push(chip("recurrence", &format!("🔁 {}", recurrence_of(&tok))));
                    }
                    _ => {}
                }
            }
        }
        for r in &block.reminders {
            let mut text = format!("{}{}", if r.alarm { "⏰! " } else { "⏰ " }, r.at);
            if !r.recurrence.is_empty() && block.task.is_none() {
                text.push_str(&format!(" 🔁 {}", r.recurrence));
            }
            chips.push(chip(if r.alarm { "alarm" } else { "reminder" }, &text));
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
            props.push(format!(
                "<span class=\"prop\"><span class=\"key\">{}</span> {}</span>",
                esc(key),
                esc(&shown)
            ));
        }
        props.sort_by(|a, b| utf16_cmp(a, b));
        chips.extend(props);
        if chips.is_empty() {
            String::new()
        } else {
            format!(" <span class=\"meta\">{}</span>", chips.join(" "))
        }
    }

    /// The note's blocks as HTML (no `<html>`/`<body>`; frontmatter is not rendered).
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
        let mut out = String::new();
        let mut k = 0;
        while k < blocks.len() {
            let idx = blocks[k];
            let b = &note.blocks[idx];
            if b.kind != BlockKind::ListItem {
                out.push_str(&self.render_block(note, idx));
                k += 1;
                continue;
            }
            let ordered = is_ordered_item(b);
            out.push_str(if ordered { "<ol>" } else { "<ul>" });
            while k < blocks.len()
                && note.blocks[blocks[k]].kind == BlockKind::ListItem
                && is_ordered_item(&note.blocks[blocks[k]]) == ordered
            {
                out.push_str(&self.render_list_item(note, blocks[k], level));
                k += 1;
            }
            out.push_str(if ordered { "</ol>" } else { "</ul>" });
        }
        out
    }

    fn render_list_item(&self, note: &ParsedNote, index: usize, level: usize) -> String {
        let b = &note.blocks[index];
        let mut out = String::from("<li");
        if let Some(task) = &b.task {
            out.push_str(&format!(" class=\"task {}\"", status_name(task.status)));
        }
        if !b.id.is_empty() {
            out.push_str(&format!(
                " id={}",
                attr(&format!(
                    "{}{}",
                    self.links.id_prefix,
                    Self::block_anchor(&b.id)
                ))
            ));
        }
        out.push_str(&self.tint_of(b));
        out.push('>');
        if let Some(task) = &b.task {
            let checked = task.status == TaskStatus::Done || task.status == TaskStatus::Cancelled;
            out.push_str(&format!(
                "<input type=\"checkbox\" disabled{}> ",
                if checked { " checked" } else { "" }
            ));
        }
        // A list item that is one fenced block (`/Math formula` in an outline or a journal writes
        // "- ```math") is shown as that block, like the editor does.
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
        if let Some((lang, code)) = &fence {
            out.push_str(&self.fence_html(note, b.line, lang, code, ""));
        } else if !embedded.is_empty() {
            out.push_str(&format!("<div class=\"embed\">{embedded}</div>"));
        } else {
            out.push_str(&self.render_inline(&b.text, false));
            out.push_str(&self.meta_chips(b));
        }
        if !b.children.is_empty() && level + 1 < MAX_LIST_LEVELS {
            // (else `listed_items` lists them after it)
            out.push_str(&self.render_blocks(note, &b.children, level + 1));
        }
        out.push_str("</li>");
        out
    }

    /// HTML of the page embedded by `text` when it is a single page embed (`![[Page]]`), else "".
    fn embedded_content(&self, text: &str) -> String {
        let Some(embed) = &self.links.embed else {
            return String::new();
        };
        let Some(m) = ONLY_EMBED.captures(trimmed(text)) else {
            return String::new();
        };
        let target = m.get(1).map_or("", |c| c.as_str());
        if is_attachment_target(target)
            || brulion_markdown::is_x_post_url(target)
            || brulion_markdown::is_youtube_url(target)
            || brulion_markdown::is_media_embed_url(target)
            || brulion_markdown::is_social_embed_url(target)
        {
            return String::new();
        }
        let is_block = m.get(2).is_some_and(|c| !c.as_str().is_empty());
        let frag = m.get(3).map_or("", |c| c.as_str());
        embed(
            trimmed(target),
            if is_block { "" } else { frag },
            if is_block { frag } else { "" },
        )
    }

    fn render_table(&self, source: &str) -> String {
        let rows: Vec<&str> = source.split('\n').filter(|r| !r.is_empty()).collect();
        if rows.is_empty() {
            return String::new();
        }
        let delimiter = if rows.len() > 1 {
            table_cells(rows[1])
        } else {
            Vec::new()
        };
        let has_delimiter =
            rows.len() > 1 && trimmed(&delimiter.concat().replace(['-', ':'], "")).is_empty();
        let mut aligns: Vec<&'static str> = Vec::new();
        if has_delimiter {
            for cell in &delimiter {
                let left = cell.starts_with(':');
                let right = cell.ends_with(':');
                aligns.push(if left && right {
                    "center"
                } else if right {
                    "right"
                } else if left {
                    "left"
                } else {
                    ""
                });
            }
        }
        let cell_html = |tag: &str, cell: &str, column: usize| -> String {
            let align = aligns.get(column).copied().unwrap_or("");
            let style = if align.is_empty() {
                String::new()
            } else {
                format!(" style=\"text-align:{align}\"")
            };
            let content = if cell.starts_with('=') {
                format!("<code>{}</code>", esc(cell))
            } else {
                self.render_inline(cell, false)
            };
            format!("<{tag}{style}>{content}</{tag}>")
        };
        let mut out = String::from("<table><thead><tr>");
        for (c, cell) in table_cells(rows[0]).iter().enumerate() {
            out.push_str(&cell_html("th", cell, c));
        }
        out.push_str("</tr></thead><tbody>");
        for row in rows.iter().skip(if has_delimiter { 2 } else { 1 }) {
            out.push_str("<tr>");
            for (c, cell) in table_cells(row).iter().enumerate() {
                out.push_str(&cell_html("td", cell, c));
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table>");
        out
    }

    /// A fenced block (`lang`, `code`, at `line` of `note`; `id`: attribute text or empty) as
    /// HTML: a ```chart as SVG with its data and source folded under it, else — also when it
    /// cannot be drawn — as code, a formula or a Mermaid diagram.
    fn fence_html(
        &self,
        note: &ParsedNote,
        line: usize,
        lang: &str,
        code: &str,
        id: &str,
    ) -> String {
        if self.links.diagrams_as_source || to_lower(lang) != "chart" {
            return code_block_html(lang, code, id, self.links.diagrams_as_source);
        }
        // The page's tables and calc blocks, also those of list items (formulas see the calc
        // blocks above them).
        let mut page = PageSources {
            chart_line: line,
            ..PageSources::default()
        };
        for other in &note.blocks {
            match other.kind {
                BlockKind::Table => page.tables.push(SourceTable {
                    line: other.line,
                    text: other.text.to_string(),
                }),
                BlockKind::Code => {
                    if to_lower(other.lang.split(' ').next().unwrap_or("")) == "calc" {
                        page.calcs.push(SourceCalc {
                            line: other.line,
                            source: other.text.to_string(),
                        });
                    }
                }
                BlockKind::ListItem if other.task.is_none() => {
                    if let Some((fence_lang, fence_code)) = item_fence(&other.text) {
                        if to_lower(&fence_lang) == "calc" {
                            page.calcs.push(SourceCalc {
                                line: other.line,
                                source: fence_code,
                            });
                        }
                    } else if other.text.starts_with('|') && parse_table(&other.text).is_some() {
                        page.tables.push(SourceTable {
                            line: other.line,
                            text: other.text.to_string(),
                        });
                    }
                }
                _ => {}
            }
        }
        if let Some(run) = &self.links.chart_query {
            let run = Rc::clone(run);
            page.run_query = Some(Box::new(move |query: &str| run(query)));
        }
        let options = brulion_chart::LayoutOptions {
            tr: &chart_text,
            ..brulion_chart::LayoutOptions::default()
        };
        let r = brulion_chart::render(code, &page, &options);
        if !r.ok() {
            return code_block_html(lang, code, id, self.links.diagrams_as_source);
        }
        // The values in words and the source under the chart.
        format!(
            "<figure class=\"mermaid chart\"{id}>{}<details><summary>{}</summary><p>{}</p><pre><code class=\"language-chart\">{}</code></pre></details></figure>",
            svg_html(
                &r.scene,
                &brulion_chart::type_name(r.spec.chart_type, &chart_text)
            ),
            esc(&tr!("IoMessages", "Chart data and source")),
            esc(&brulion_chart::describe_chart(
                &r.spec,
                &r.data,
                CalcLocale::Polish,
                2000,
                &chart_text
            )),
            esc(code)
        )
    }

    /// `tint_style` of the block's style by its tags (`tag_style_of`), "" for none.
    fn tint_of(&self, block: &Block) -> String {
        if self.links.tag_styles.is_empty() {
            return String::new();
        }
        tag_style_of(block.kind, &block.text, &self.links.tag_styles)
            .map(|style| tint_style(&style))
            .unwrap_or_default()
    }

    fn render_block(&self, note: &ParsedNote, index: usize) -> String {
        let b = &note.blocks[index];
        let tint = self.tint_of(b);
        let id = format!(
            "{}{tint}",
            if b.id.is_empty() {
                String::new()
            } else {
                format!(
                    " id={}",
                    attr(&format!(
                        "{}{}",
                        self.links.id_prefix,
                        Self::block_anchor(&b.id)
                    ))
                )
            }
        );
        match b.kind {
            BlockKind::Frontmatter => String::new(),
            BlockKind::Heading => {
                let level = b.heading_level.clamp(1, 6);
                let anchor = format!(
                    "{}{}",
                    self.links.id_prefix,
                    if b.id.is_empty() {
                        Self::heading_anchor(&b.text)
                    } else {
                        Self::block_anchor(&b.id)
                    }
                );
                format!(
                    "<h{level} id={}{tint}>{}{}</h{level}>",
                    attr(&anchor),
                    self.render_inline(&b.text, false),
                    self.meta_chips(b)
                )
            }
            BlockKind::Paragraph => {
                // A paragraph that is only a page embed shows the embedded page.
                let embedded = self.embedded_content(&b.text);
                if !embedded.is_empty() {
                    return format!("<div class=\"embed\"{id}>{embedded}</div>");
                }
                if let Some(xembed) = brulion_markdown::parse_x_embed_markdown_image(&b.text) {
                    return render_x_embed_html(&xembed, &id);
                }
                if let Some(ytembed) = brulion_markdown::parse_youtube_embed_markdown_image(&b.text)
                    .or_else(|| brulion_markdown::parse_youtube_embed_macro(&b.text))
                {
                    return render_youtube_embed_html(&ytembed, &id);
                }
                if let Some(membed) = brulion_markdown::parse_media_embed_markdown_image(&b.text)
                    .or_else(|| brulion_markdown::parse_media_embed_macro(&b.text))
                {
                    return render_media_embed_html(&membed, &id);
                }
                if let Some(sembed) = brulion_markdown::parse_social_embed_markdown_image(&b.text) {
                    return render_social_embed_html(&sembed, &id);
                }
                format!(
                    "<p{id}>{}{}</p>",
                    self.render_inline(&b.text, false),
                    self.meta_chips(b)
                )
            }
            BlockKind::Code => self.fence_html(
                note,
                b.line,
                b.lang.split(' ').next().unwrap_or(""),
                &b.text,
                &id,
            ),
            BlockKind::Table => format!(
                "<div class=\"table\"{id}>{}</div>",
                self.render_table(&b.text)
            ),
            BlockKind::Quote => {
                if !b.children.is_empty() {
                    return format!(
                        "<blockquote{id}>{}</blockquote>",
                        self.render_blocks(note, &b.children, 0)
                    );
                }
                // The lines without their quote marks; a blank one ends a paragraph.
                let mut out = format!("<blockquote{id}>");
                let mut paragraph: Vec<&str> = Vec::new();
                let end_paragraph = |paragraph: &mut Vec<&str>, out: &mut String| {
                    if !paragraph.is_empty() {
                        out.push_str(&format!(
                            "<p>{}</p>",
                            self.render_inline(&paragraph.join("\n"), false)
                        ));
                    }
                    paragraph.clear();
                };
                for line in b.text.split('\n') {
                    let mut v = trimmed(line);
                    while let Some(rest) = v.strip_prefix('>') {
                        v = trimmed(rest);
                    }
                    if v.is_empty() {
                        end_paragraph(&mut paragraph, &mut out);
                    } else {
                        paragraph.push(v);
                    }
                }
                end_paragraph(&mut paragraph, &mut out);
                out.push_str("</blockquote>");
                out
            }
            BlockKind::Callout => {
                let ty = b
                    .properties
                    .get("callouttype")
                    .map(Value::to_qstring)
                    .unwrap_or_default();
                let fold = b
                    .properties
                    .get("calloutfold")
                    .map(Value::to_qstring)
                    .unwrap_or_default();
                let kind_class = esc(if ty.is_empty() { "note" } else { &ty });
                let title_html = self.render_inline(&callout_title(b), false);
                let mut body = String::new();
                let rest = b.text.split_once('\n').map_or("", |(_, rest)| rest);
                if !trimmed(rest).is_empty() {
                    body.push_str(&format!(
                        "<p>{}</p>",
                        self.render_inline(trimmed(rest), false)
                    ));
                }
                if !b.children.is_empty() {
                    body.push_str(&self.render_blocks(note, &b.children, 0));
                }
                if fold == "+" || fold == "-" {
                    let open_attr = if fold == "+" { " open" } else { "" };
                    format!(
                        "<details class=\"callout callout-{kind_class}\"{id}{open_attr}><summary class=\"callout-title\">{title_html}</summary>{body}</details>"
                    )
                } else {
                    format!(
                        "<div class=\"callout callout-{kind_class}\"{id}><div class=\"callout-title\">{title_html}</div>{body}</div>"
                    )
                }
            }
            BlockKind::Rule => "<hr>".to_owned(),
            BlockKind::Html => {
                if let Some(xembed) = brulion_markdown::parse_x_embed_html(&b.text) {
                    render_x_embed_html(&xembed, &id)
                } else if let Some(ytembed) = brulion_markdown::parse_youtube_embed_html(&b.text) {
                    render_youtube_embed_html(&ytembed, &id)
                } else if let Some(membed) = brulion_markdown::parse_media_embed_html(&b.text) {
                    render_media_embed_html(&membed, &id)
                } else if let Some(sembed) = brulion_markdown::parse_social_embed_html(&b.text) {
                    render_social_embed_html(&sembed, &id)
                } else {
                    format!("<pre class=\"raw-html\"{id}>{}</pre>", esc(&b.text))
                }
            }
            BlockKind::ListItem => {
                format!("<ul>{}</ul>", self.render_list_item(note, index, 0))
            }
        }
    }
}

fn render_x_embed_html(embed: &brulion_markdown::XPostEmbed, id: &str) -> String {
    let mut out = format!("<figure class=\"x-embed\"{id}>");
    if embed.author_name.is_some() || embed.author_handle.is_some() {
        out.push_str("<div class=\"x-embed-head\">");
        if let Some(name) = &embed.author_name {
            out.push_str(&format!(
                "<span class=\"x-embed-author\">{}</span>",
                esc(name)
            ));
        }
        if let Some(handle) = &embed.author_handle {
            out.push_str(&format!(
                "<span class=\"x-embed-handle\">@{}</span>",
                esc(handle)
            ));
        }
        out.push_str("</div>");
    }
    if !embed.paragraphs.is_empty() {
        let lang_attr = embed
            .lang
            .as_deref()
            .map(|l| format!(" lang={}", attr(l)))
            .unwrap_or_default();
        let dir_attr = embed
            .dir
            .as_deref()
            .map(|d| format!(" dir={}", attr(d)))
            .unwrap_or_default();
        out.push_str(&format!(
            "<div class=\"x-embed-body\"{lang_attr}{dir_attr}>"
        ));
        for para in &embed.paragraphs {
            out.push_str("<p>");
            for run in para {
                match run {
                    brulion_markdown::XEmbedRun::Text(t) => out.push_str(&esc(t)),
                    brulion_markdown::XEmbedRun::Link { label, href } => {
                        out.push_str(&external_anchor_tag(href, &esc(label)));
                    }
                    brulion_markdown::XEmbedRun::Break => out.push_str("<br>"),
                }
            }
            out.push_str("</p>");
        }
        out.push_str("</div>");
    } else if let Some(caption) = &embed.caption {
        out.push_str(&format!(
            "<div class=\"x-embed-body\"><p>{}</p></div>",
            esc(caption)
        ));
    }
    out.push_str("<figcaption class=\"x-embed-foot\">");
    if let Some(date) = &embed.date_label {
        out.push_str(&format!(
            "<span class=\"x-embed-date\">{}</span>",
            esc(date)
        ));
    }
    out.push_str(&external_anchor_tag(&embed.url, &esc(&embed.url)));
    out.push_str("</figcaption></figure>");
    out
}

fn render_youtube_embed_html(embed: &brulion_markdown::YouTubeEmbed, id: &str) -> String {
    let platform = if embed.is_shorts {
        "YouTube Shorts"
    } else {
        "YouTube"
    };
    let mut out = format!("<figure class=\"youtube-embed\"{id}>");
    out.push_str("<div class=\"youtube-embed-head\">");
    let title = embed.caption.as_deref().unwrap_or(platform);
    out.push_str(&format!(
        "<span class=\"youtube-embed-title\">{}</span>",
        esc(title)
    ));
    if let Some(secs) = embed.start_seconds {
        out.push_str(&format!(
            "<span class=\"youtube-embed-meta\">{}</span>",
            esc(&brulion_markdown::format_youtube_timestamp(secs))
        ));
    }
    out.push_str("</div>");
    out.push_str("<figcaption class=\"youtube-embed-foot\">");
    out.push_str(&format!(
        "<span class=\"youtube-embed-meta\">{platform} · {}</span>",
        esc(&embed.video_id)
    ));
    out.push_str(&external_anchor_tag(&embed.url, &esc(&embed.url)));
    out.push_str("</figcaption></figure>");
    out
}

fn render_media_embed_html(embed: &brulion_markdown::MediaEmbed, id: &str) -> String {
    let provider_slug = embed.provider.as_str();
    let provider_label = embed.provider.display_name();
    let title = embed.caption.as_deref().unwrap_or(embed.item_id.as_str());
    let mut out = format!("<figure class=\"media-embed media-embed-{provider_slug}\"{id}>");
    out.push_str("<div class=\"media-embed-head\">");
    out.push_str(&format!(
        "<span class=\"media-embed-badge\">{}</span>",
        esc(provider_label)
    ));
    out.push_str(&format!(
        "<span class=\"media-embed-title\">{}</span>",
        esc(title)
    ));
    if let Some(secs) = embed.start_seconds {
        out.push_str(&format!(
            "<span class=\"media-embed-meta\">{}</span>",
            esc(&brulion_markdown::format_youtube_timestamp(secs))
        ));
    }
    out.push_str("</div>");
    out.push_str("<figcaption class=\"media-embed-foot\">");
    let provider_meta = if embed.provider.is_audio() {
        format!(
            "{provider_label} · {} · {}",
            embed.resource_kind, embed.item_id
        )
    } else {
        format!("{provider_label} · {}", embed.item_id)
    };
    out.push_str(&format!(
        "<span class=\"media-embed-meta\">{}</span>",
        esc(&provider_meta)
    ));
    out.push_str(&external_anchor_tag(&embed.url, &esc(&embed.url)));
    out.push_str("</figcaption></figure>");
    out
}

fn render_social_embed_html(embed: &brulion_markdown::SocialEmbed, id: &str) -> String {
    let provider_slug = embed.provider.as_str();
    let provider_label = embed.provider.display_name();
    let mut out = format!("<figure class=\"social-embed social-embed-{provider_slug}\"{id}>");
    out.push_str("<div class=\"social-embed-head\">");
    out.push_str(&format!(
        "<span class=\"social-embed-badge\">{}</span>",
        esc(provider_label)
    ));
    if let Some(community) = &embed.community {
        out.push_str(&format!(
            "<span class=\"social-embed-meta\">{}</span>",
            esc(community)
        ));
    }
    if let Some(name) = &embed.author_name {
        out.push_str(&format!(
            "<span class=\"social-embed-author\">{}</span>",
            esc(name)
        ));
    }
    if let Some(handle) = &embed.author_handle {
        let formatted = match embed.provider {
            brulion_markdown::SocialEmbedProvider::Reddit => format!("u/{handle}"),
            _ => format!("@{handle}"),
        };
        out.push_str(&format!(
            "<span class=\"social-embed-handle\">{}</span>",
            esc(&formatted)
        ));
    }
    out.push_str("</div>");
    if let Some(title) = &embed.title {
        out.push_str(&format!(
            "<div class=\"social-embed-title\">{}</div>",
            esc(title)
        ));
    }
    if !embed.paragraphs.is_empty() {
        let lang_attr = embed
            .lang
            .as_deref()
            .map(|l| format!(" lang={}", attr(l)))
            .unwrap_or_default();
        let dir_attr = embed
            .dir
            .as_deref()
            .map(|d| format!(" dir={}", attr(d)))
            .unwrap_or_default();
        out.push_str(&format!(
            "<div class=\"social-embed-body\"{lang_attr}{dir_attr}>"
        ));
        for para in &embed.paragraphs {
            out.push_str("<p>");
            for run in para {
                match run {
                    brulion_markdown::SocialEmbedRun::Text(t) => out.push_str(&esc(t)),
                    brulion_markdown::SocialEmbedRun::Link { label, href } => {
                        if safe_external(href) {
                            out.push_str(&external_anchor_tag(href, &esc(label)));
                        } else {
                            out.push_str(&esc(label));
                        }
                    }
                    brulion_markdown::SocialEmbedRun::Break => out.push_str("<br>"),
                }
            }
            out.push_str("</p>");
        }
        out.push_str("</div>");
    } else if let Some(caption) = &embed.caption {
        out.push_str(&format!(
            "<div class=\"social-embed-body\"><p>{}</p></div>",
            esc(caption)
        ));
    }
    out.push_str("<figcaption class=\"social-embed-foot\">");
    if let Some(date) = &embed.date_label {
        out.push_str(&format!(
            "<span class=\"social-embed-meta\">{}</span>",
            esc(date)
        ));
    } else {
        let provider_meta = format!(
            "{provider_label} · {} · {}",
            embed.resource_kind, embed.item_id
        );
        out.push_str(&format!(
            "<span class=\"social-embed-meta\">{}</span>",
            esc(&provider_meta)
        ));
    }
    out.push_str(&external_anchor_tag(&embed.url, &esc(&embed.url)));
    out.push_str("</figcaption></figure>");
    out
}
