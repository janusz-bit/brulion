//! HTML → Brulion Markdown (docs/SYNTAX.md) for importers (Evernote ENML, HTML files, rich text of
//! other apps) (`htmlmarkdown.h`, `htmlmarkdown.cpp`).
//!
//! The HTML is parsed by the crate's own parser ([`crate::htmldom`]: never loading any resource —
//! no files, no network; scripts and styles are dropped) and Markdown is written from its tree:
//! headings, paragraphs (`<div>` lines stay lines), bullet / numbered / nested lists, checkboxes,
//! **bold**, *italic*, ~~strike~~, ==highlight==, `code`, fenced code (with its language), block
//! quotes, rules, GFM tables (`|` escaped), links and images (a lazily loaded picture by its
//! `data-src`, … or the largest `srcset` candidate). Text is escaped so it is not read as Markdown
//! syntax, also where its dollars would pair into a formula; lines are never wrapped; code blocks
//! keep their lines exactly.
//!
//! Differences from the C++ (pinned by tests): positions are bytes; tag names in the string
//! passes (`<img`, `</mark`) are matched ASCII case-insensitively.

use std::rc::Rc;
use std::sync::LazyLock;

use brulion_qt::{string_to_i32, to_double, to_html_escaped};
use brulion_qurl::Url;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{is_letter, is_letter_or_number, is_space, to_lower};
use regex::Regex;

use crate::htmldom::{Document, Node, NodeKind};
use crate::htmlmath::{MATH_SLOT_CLOSE, MATH_SLOT_OPEN, MathFormula, extract_math};
use crate::htmlutil::{
    FORMULA_CLOSE, FORMULA_OPEN, WS, code_fence_for, escape_text_dollars, escape_text_formulas,
    find_ci, html_attribute, is_tag_name_char, longest_run, remove_elements, replace_all_with,
    start_tag_end,
};

// Private-use characters carrying information through the prepared HTML (`prepare`).
const UNCHECKED_BOX: char = '\u{E000}';
const CHECKED_BOX: char = '\u{E001}';
const LANG_OPEN: char = '\u{E002}';
const LANG_CLOSE: char = '\u{E003}';
const IMAGE_SCHEME: &str = "brulion-img:";
const LINE_SEPARATOR: char = '\u{2028}';
const NBSP: char = '\u{A0}';

/// An `<img>` met while converting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HtmlImage {
    /// As written: a relative path, a URL or a data: URI.
    pub src: String,
    pub alt: String,
}

type ImageHook = Rc<dyn Fn(&HtmlImage) -> String>;
type LinkHook = Rc<dyn Fn(&str, &str) -> Option<String>>;

/// What the conversion may be told (`HtmlToMarkdownOptions`).
#[derive(Clone, Default)]
pub struct HtmlToMarkdownOptions {
    /// Markdown written for an image. Default: `![alt](src)` for http(s) and relative sources;
    /// data: URIs and other schemes are dropped. Return an empty string to drop the image.
    pub image: Option<ImageHook>,
    /// Markdown for a link with target `href` (as written) and already converted label; `None` for
    /// the default (`[label](href)`, a bare URL when the label is the URL; javascript:/data:/
    /// vbscript: links keep only their label).
    pub link: Option<LinkHook>,
    /// Embedded players and frames — `<iframe>`, `<video>`, `<audio>` with an http(s) source (also
    /// a `<source>` inside), a YouTube or Vimeo player — become a paragraph with a link to them
    /// (its label: the element's `title`, else the address); off: they are dropped with their
    /// content (the Web Clipper turns it on).
    pub embeds_as_links: bool,
    /// Math formulas of web pages — KaTeX, MathJax 2 and 3, Wikipedia's and any `<math>` (MathML
    /// converted to TeX) — become `$…$` (inline) and `$$…$$` (display, a paragraph of its own) with
    /// their TeX source, the rendering they come with dropped (docs/CLIPPER.md "Math formulas");
    /// off: `<math>` is dropped with its content. A formula the editor would not read as one (TeX
    /// with a backtick, a closing `$` before a letter…) is put in a code span; a letter or digit
    /// touching a formula gets a space. The formula marks that callbacks return are removed from
    /// the result when this is on.
    pub math_formulas: bool,
}

impl std::fmt::Debug for HtmlToMarkdownOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HtmlToMarkdownOptions")
            .field("image", &self.image.is_some())
            .field("link", &self.link.is_some())
            .field("embeds_as_links", &self.embeds_as_links)
            .field("math_formulas", &self.math_formulas)
            .finish()
    }
}

/// What [`html_to_markdown`] gives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HtmlMarkdown {
    /// Ends with "\n" unless empty.
    pub markdown: String,
    /// The document's `<title>`, empty when none.
    pub title: String,
}

fn ci(pattern: &str) -> Regex {
    Regex::new(&format!("(?i){pattern}")).expect("valid pattern")
}

fn char_at(s: &str, at: usize) -> Option<char> {
    s.get(at..).and_then(|rest| rest.chars().next())
}

fn attribute(attrs: &str, name: &str) -> Option<String> {
    html_attribute(attrs, name)
}

fn attribute_or_empty(attrs: &str, name: &str) -> String {
    attribute(attrs, name).unwrap_or_default()
}

/// Replace every start tag `<name …>` / `<name …/>` by `f(attributeText)`. Quoted attribute values
/// may contain '>' (`alt="a > b"`, inline SVG data URIs); a quote that is never closed does not
/// swallow the rest: the first '>' ends that tag, as for an unquoted value. Linear time.
fn replace_tags(html: &str, name: &str, f: &mut dyn FnMut(&str) -> String) -> String {
    let mut out = String::new();
    let mut last = 0usize;
    let mut pos = 0usize;
    let open = format!("<{name}");
    while pos < html.len() {
        let Some(start) = find_ci(html, &open, pos) else {
            break;
        };
        let attrs = start + open.len();
        if char_at(html, attrs).is_some_and(is_tag_name_char) {
            pos = attrs; // "<imgx", not "<img"
            continue;
        }
        let Some(end) = start_tag_end(html, attrs) else {
            break; // no tag can end any more
        };
        let mut text = &html[attrs..end];
        if let Some(stripped) = text.strip_suffix('/') {
            text = stripped;
        }
        out.push_str(&html[last..start]);
        out.push_str(&f(text));
        last = end + 1;
        pos = end + 1;
    }
    if last == 0 {
        return html.to_owned();
    }
    out.push_str(&html[last..]);
    out
}

struct Prepared {
    html: String,
    images: Vec<HtmlImage>,
    /// What the math slots of `html` stand for.
    formulas: Vec<MathFormula>,
}

/// The address of the largest candidate of a `srcset` — by its width (`800w`), else its density
/// (`2x`) — or "". Parsed as the HTML standard does: a URL runs to whitespace (commas at its end
/// end the candidate), its descriptors to the next comma, so URLs with commas inside stay whole.
fn largest_srcset_candidate(srcset: &str) -> String {
    let mut best_width = String::new();
    let mut best_density = String::new();
    let mut width = -1.0f64;
    let mut density = -1.0f64;
    let b = srcset.as_bytes();
    let n = b.len();
    let space_at = |i: usize| char_at(srcset, i).is_some_and(is_space);
    let mut i = 0;
    while i < n {
        while i < n && (space_at(i) || b[i] == b',') {
            i += char_at(srcset, i).map_or(1, char::len_utf8);
        }
        let start = i;
        while i < n && !space_at(i) {
            i += char_at(srcset, i).map_or(1, char::len_utf8);
        }
        let mut url = &srcset[start..i];
        let mut ended = false;
        while let Some(stripped) = url.strip_suffix(',') {
            url = stripped;
            ended = true;
        }
        if url.is_empty() {
            continue;
        }
        let mut w = -1.0f64;
        let mut x = 1.0f64;
        if !ended {
            let descriptors = i;
            while i < n && b[i] != b',' {
                i += 1;
            }
            let text = srcset[descriptors..i].trim();
            for d in text.split(' ').filter(|d| !d.is_empty()) {
                let value = d.get(..d.len() - 1).and_then(to_double);
                if let Some(value) = value {
                    if d.ends_with('w') {
                        w = value;
                    } else if d.ends_with('x') {
                        x = value;
                    }
                }
            }
        }
        if w >= 0.0 && w > width {
            width = w;
            best_width = url.to_owned();
        } else if w < 0.0 && x > density {
            density = x;
            best_density = url.to_owned();
        }
    }
    if best_width.is_empty() {
        best_density
    } else {
        best_width
    }
}

/// The picture an `<img>` shows: its `src`, or — when that is empty or a small data: placeholder of
/// a lazily loaded picture — what a script would put there (data-src, …), else the largest `srcset`
/// candidate.
fn picture_source(attrs: &str) -> String {
    let src = attribute_or_empty(attrs, "src").trim().to_owned();
    let is_data = |s: &str| s.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("data:"));
    if !src.is_empty() && !(is_data(&src) && utf16_len(&src) < 512) {
        return src;
    }
    for lazy in [
        "data-src",
        "data-lazy-src",
        "data-original",
        "data-actualsrc",
        "data-hi-res-src",
        "data-full-src",
    ] {
        let value = attribute_or_empty(attrs, lazy).trim().to_owned();
        if !value.is_empty() && !is_data(&value) {
            return value;
        }
    }
    for set in ["srcset", "data-srcset", "data-lazy-srcset"] {
        let best = largest_srcset_candidate(&attribute_or_empty(attrs, set));
        if !best.is_empty() {
            return best;
        }
    }
    src
}

static LANGUAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?:^|{WS})(?:language|lang|highlight-source)-([A-Za-z0-9_+#.-]+)"
    ))
    .expect("valid pattern")
});
static SAFE_LANGUAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_+#.-]{1,40}$").expect("valid pattern"));

/// The language of a code block named by the attributes of its `<pre>` or `<code>`: a class
/// `language-x` / `lang-x` / `highlight-source-x`, `data-lang`, `data-language`; "" when none.
fn code_language(attrs: &str) -> String {
    let class = attribute_or_empty(attrs, "class");
    if let Some(m) = LANGUAGE.captures(&class) {
        return m[1].to_owned();
    }
    for name in ["data-lang", "data-language"] {
        let value = attribute_or_empty(attrs, name).trim().to_owned();
        if SAFE_LANGUAGE.is_match(&value) {
            return value;
        }
    }
    String::new()
}

static YOUTUBE: LazyLock<Regex> = LazyLock::new(|| {
    ci(r"^https?://(?:www\.)?youtube(?:-nocookie)?\.com/embed/([A-Za-z0-9_-]{6,20})")
});
static VIMEO: LazyLock<Regex> =
    LazyLock::new(|| ci(r"^https?://player\.vimeo\.com/video/([0-9]{1,20})"));

/// The address an embedded player is watched at: a YouTube or Vimeo player's page, a
/// protocol-relative address with https:; "" for anything but http(s) or a relative address.
fn embed_address(raw: &str) -> String {
    let mut src: String = raw
        .trim()
        .chars()
        .filter(|&c| c != '\t' && c != '\n' && c != '\r')
        .collect();
    if src.starts_with("//") {
        src.insert_str(0, "https:");
    }
    let scheme = Url::new(&src).scheme().to_owned();
    if src.is_empty() || (!scheme.is_empty() && scheme != "http" && scheme != "https") {
        return String::new();
    }
    if let Some(m) = YOUTUBE.captures(&src) {
        return format!("https://www.youtube.com/watch?v={}", &m[1]);
    }
    if let Some(m) = VIMEO.captures(&src) {
        return format!("https://vimeo.com/{}", &m[1]);
    }
    src
}

/// A paragraph linking to an embedded player ("" when it has no usable address).
fn embed_link(src: &str, title: &str) -> String {
    let address = embed_address(src);
    if address.is_empty() {
        return String::new();
    }
    // Its title, else the file it plays ("zolw.mp4"), else the address.
    let path = Url::new(&address).path_decoded();
    let file = path.rsplit('/').next().unwrap_or("").to_owned();
    let label = if !title.trim().is_empty() {
        brulion_qt::simplified(title)
    } else if file.contains('.') {
        file
    } else {
        address.clone()
    };
    format!(
        "<p><a href=\"{}\">{}</a></p>",
        to_html_escaped(&address),
        to_html_escaped(&label)
    )
}

/// `<iframe>`, `<video>` and `<audio>` with a source as links to it, in front of the element
/// (`remove_elements` then drops the element with its content).
fn embeds_as_links(html: &str) -> String {
    let mut s = replace_tags(html, "iframe", &mut |attrs| {
        let title = attribute_or_empty(attrs, "title");
        embed_link(&attribute_or_empty(attrs, "src"), &title) + "<iframe>"
    });
    // A video's or a sound's address: its own src, else the first <source src> inside it.
    for tag in ["video", "audio"] {
        let mut out = String::new();
        let mut last = 0usize;
        let mut changed = false;
        let open = format!("<{tag}");
        let close = format!("</{tag}");
        let mut next = find_ci(&s, &open, 0);
        while let Some(at) = next {
            let attrs = at + open.len();
            let advance = |s: &str, at: usize| find_ci(s, &open, at + 1);
            if char_at(&s, attrs).is_some_and(is_tag_name_char) {
                next = advance(&s, at);
                continue;
            }
            let Some(end) = start_tag_end(&s, attrs) else {
                break;
            };
            let attr_text = s[attrs..end].to_owned();
            let mut src = attribute_or_empty(&attr_text, "src");
            if src.trim().is_empty() {
                let stop = find_ci(&s, &close, end);
                let inside = &s[end + 1..stop.unwrap_or(s.len()).max(end + 1)];
                if let Some(source) = find_ci(inside, "<source", 0)
                    && let Some(source_end) = inside[source..].find('>').map(|p| p + source)
                    && source_end > source
                {
                    src = attribute_or_empty(&inside[source + 7..source_end], "src");
                }
            }
            let link = embed_link(&src, &attribute_or_empty(&attr_text, "title"));
            if link.is_empty() {
                next = advance(&s, at);
                continue;
            }
            out.push_str(&s[last..at]);
            out.push_str(&link);
            last = at;
            changed = true;
            next = advance(&s, at);
        }
        if changed {
            out.push_str(&s[last..]);
            s = out;
        }
    }
    s
}

static MARK_CLOSE: LazyLock<Regex> = LazyLock::new(|| ci(&format!(r"</mark{WS}*>")));
static PRE_CODE: LazyLock<Regex> =
    LazyLock::new(|| ci(&format!(r"<pre(?-u:\b)([^>]*)>{WS}*<code(?-u:\b)([^>]*)>")));
static GITHUB_PRE: LazyLock<Regex> = LazyLock::new(|| {
    ci(&format!(
        r"<div(?-u:\b)([^>]*(?-u:\b)highlight-source-[A-Za-z0-9_+#.-]+[^>]*)>{WS}*<pre(?-u:\b)[^>]*>"
    ))
});
static BLOCK_CLOSE: LazyLock<Regex> = LazyLock::new(|| {
    ci(&format!(
        r"</(?:article|section|header|footer|nav|aside|main|figure|details|address|hgroup|search){WS}*>"
    ))
});
static FIGCAPTION_CLOSE: LazyLock<Regex> = LazyLock::new(|| ci(&format!(r"</figcaption{WS}*>")));
static SUMMARY_CLOSE: LazyLock<Regex> = LazyLock::new(|| ci(&format!(r"</summary{WS}*>")));

fn prepare(html: &str, options: &HtmlToMarkdownOptions) -> Prepared {
    let mut p = Prepared {
        html: String::new(),
        images: Vec::new(),
        formulas: Vec::new(),
    };
    // The marker characters must only ever come from us (icon fonts use private-use code points).
    let mut s: String = html
        .chars()
        .filter(|&c| !(UNCHECKED_BOX..=LANG_CLOSE).contains(&c))
        .collect();
    if options.math_formulas {
        // The marks and slots must only ever come from us.
        s.retain(|c| {
            c != FORMULA_OPEN && c != FORMULA_CLOSE && c != MATH_SLOT_OPEN && c != MATH_SLOT_CLOSE
        });
        let math = extract_math(&s);
        s = math.html;
        p.formulas = math.formulas;
    }
    if options.embeds_as_links {
        s = embeds_as_links(&s);
    }
    s = remove_elements(
        &s,
        &[
            "script", "style", "noscript", "template", "iframe", "object", "embed", "svg", "math",
            "canvas", "video", "audio",
        ],
    )
    .0;
    for dropped in [
        "link", "meta", "base", "script", "style", "iframe", "object", "embed", "source", "track",
        "param",
    ] {
        s = replace_tags(&s, dropped, &mut |_| String::new());
    }
    // HTML5's sections and groups: blocks, so their texts never run together. A figure's caption is a
    // paragraph of its own, in italics.
    for block in [
        "article", "section", "header", "footer", "nav", "aside", "main", "figure", "details",
        "address", "hgroup", "search",
    ] {
        s = replace_tags(&s, block, &mut |_| "<div>".to_owned());
    }
    s = BLOCK_CLOSE.replace_all(&s, "</div>").into_owned();
    s = replace_tags(&s, "figcaption", &mut |_| "<p><em>".to_owned());
    s = FIGCAPTION_CLOSE.replace_all(&s, "</em></p>").into_owned();
    s = replace_tags(&s, "summary", &mut |_| "<p><b>".to_owned());
    s = SUMMARY_CLOSE.replace_all(&s, "</b></p>").into_owned();
    s = replace_tags(&s, "input", &mut |attrs| {
        if !attribute_or_empty(attrs, "type").eq_ignore_ascii_case("checkbox") {
            return String::new();
        }
        let mark = if attribute(attrs, "checked").is_some() {
            CHECKED_BOX
        } else {
            UNCHECKED_BOX
        };
        format!("{mark} ")
    });
    let mut images: Vec<HtmlImage> = Vec::new();
    s = replace_tags(&s, "img", &mut |attrs| {
        images.push(HtmlImage {
            src: picture_source(attrs),
            alt: attribute_or_empty(attrs, "alt").trim().to_owned(),
        });
        format!("<img src=\"{IMAGE_SCHEME}{}\">", images.len() - 1)
    });
    p.images = images;
    s = replace_tags(&s, "mark", &mut |_| {
        "<span style=\"background-color:#fff59d\">".to_owned()
    });
    s = MARK_CLOSE.replace_all(&s, "</span>").into_owned();
    // GitHub: <div class="highlight highlight-source-python"><pre>…
    s = replace_all_with(&s, &GITHUB_PRE, &|m| {
        let lang = code_language(&m[1]);
        let mut out = "<div><pre>".to_owned();
        if !lang.is_empty() {
            out.push(LANG_OPEN);
            out.push_str(&lang);
            out.push(LANG_CLOSE);
        }
        out
    });
    s = replace_all_with(&s, &PRE_CODE, &|m| {
        let mut lang = code_language(&m[2]);
        if lang.is_empty() {
            lang = code_language(&m[1]);
        }
        let mut out = "<pre><code>".to_owned();
        if !lang.is_empty() {
            out.push(LANG_OPEN);
            out.push_str(&lang);
            out.push(LANG_CLOSE);
        }
        out
    });
    // A <pre> without <code> that names its language itself.
    s = replace_tags(&s, "pre", &mut |attrs| {
        let lang = code_language(attrs);
        if lang.is_empty() {
            "<pre>".to_owned()
        } else {
            format!("<pre>{LANG_OPEN}{lang}{LANG_CLOSE}")
        }
    });
    p.html = s;
    p
}

fn is_monospace_family(family: &str) -> bool {
    const MONO: [&str; 16] = [
        "monospace",
        "courier",
        "courier new",
        "consolas",
        "menlo",
        "monaco",
        "source code pro",
        "dejavu sans mono",
        "liberation mono",
        "lucida console",
        "fira code",
        "fira mono",
        "jetbrains mono",
        "sf mono",
        "ubuntu mono",
        "roboto mono",
    ];
    let name: String = to_lower(family.trim())
        .chars()
        .filter(|&c| c != '"' && c != '\'')
        .collect();
    MONO.contains(&name.as_str())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    highlight: bool,
    href: String,
}

#[derive(Debug, Clone, Default)]
struct Run {
    style: Style,
    text: String,
    /// Index into the prepared images (text is then empty).
    image: Option<usize>,
}

/// A link or image destination as written in Markdown. Tabs and line breaks are dropped (browsers
/// drop them too), so schemes are checked on the result: `java&#9;script:` is `javascript:`.
fn encode_destination(href: &str) -> String {
    let mut out = String::new();
    for c in href.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '\n' | '\r' | '\t' => {}
            c => out.push(c),
        }
    }
    out
}

fn code_span(text: &str) -> String {
    let run = longest_run(text, '`');
    if run == 0 {
        return format!("`{text}`");
    }
    let ticks = "`".repeat(run + 1);
    format!("{ticks} {text} {ticks}")
}

struct InlineWriter<'a> {
    images: &'a [HtmlImage],
    options: &'a HtmlToMarkdownOptions,
}

impl InlineWriter<'_> {
    /// Markdown of runs of text and images (a block's content, however it was read).
    fn write(&self, runs: Vec<Run>) -> String {
        self.write_task(runs).0
    }

    /// [`write`](Self::write), and the state of the checkbox the runs start with.
    fn write_task(&self, mut runs: Vec<Run>) -> (String, Option<bool>) {
        let task = take_checkbox(&mut runs);
        let mut out = String::new();
        let mut i = 0;
        while i < runs.len() {
            let href = runs[i].style.href.clone();
            let mut j = i + 1;
            if !href.is_empty() {
                while j < runs.len() && runs[j].style.href == href {
                    j += 1;
                }
            }
            let mut label = String::new();
            for run in &runs[i..j] {
                let piece = self.render(run, out.is_empty() && label.is_empty(), !href.is_empty());
                append_collapsed(&mut label, &piece);
            }
            let piece = if href.is_empty() {
                label
            } else {
                self.link_markdown(&href, &label)
            };
            append_collapsed(&mut out, &piece);
            i = j;
        }
        (out, task)
    }

    /// `link_label`: the run is part of a link's label (brackets escaped).
    fn render(&self, run: &Run, at_start: bool, link_label: bool) -> String {
        if let Some(image) = run.image {
            return self.image_markdown(image);
        }
        let text = run
            .text
            .replace(UNCHECKED_BOX, "[ ]")
            .replace(CHECKED_BOX, "[x]")
            .replace(NBSP, " ");
        let lines: Vec<String> = text
            .split(LINE_SEPARATOR)
            .enumerate()
            .map(|(k, line)| styled(&run.style, line, at_start || k > 0, link_label))
            .collect();
        lines.join("\n")
    }

    fn image_markdown(&self, index: usize) -> String {
        let Some(image) = self.images.get(index) else {
            return String::new();
        };
        if let Some(hook) = &self.options.image {
            return hook(image);
        }
        let destination = encode_destination(&image.src);
        let scheme = Url::new(&destination).scheme().to_owned();
        if image.src.is_empty() || (!scheme.is_empty() && scheme != "http" && scheme != "https") {
            return String::new();
        }
        format!(
            "![{}]({destination})",
            escape_markdown_text(&image.alt, false, true)
        )
    }

    fn link_markdown(&self, href: &str, label: &str) -> String {
        if let Some(hook) = &self.options.link
            && let Some(custom) = hook(href, label)
        {
            return custom;
        }
        let trimmed_href = href.trim();
        let destination = encode_destination(trimmed_href);
        let scheme = Url::new(&destination).scheme().to_owned();
        if trimmed_href.is_empty()
            || trimmed_href.starts_with('#')
            || matches!(scheme.as_str(), "javascript" | "vbscript" | "data" | "file")
        {
            return label.to_owned();
        }
        let plain_label: String = label.chars().filter(|&c| c != '\\').collect();
        if label.trim().is_empty()
            || plain_label == trimmed_href
            || (scheme == "mailto" && format!("mailto:{plain_label}") == trimmed_href)
        {
            return if scheme.is_empty() {
                label.to_owned()
            } else {
                format!("<{destination}>")
            };
        }
        format!("[{label}]({destination})")
    }
}

/// Append without doubling a space where a dropped element (an image) left two.
fn append_collapsed(out: &mut String, piece: &str) {
    match piece.strip_prefix(' ') {
        Some(rest) if out.ends_with(' ') => out.push_str(rest),
        _ => out.push_str(piece),
    }
}

fn take_checkbox(runs: &mut [Run]) -> Option<bool> {
    for r in runs.iter_mut() {
        if r.image.is_some() {
            return None;
        }
        let Some((i, c)) = r.text.char_indices().find(|&(_, c)| !is_space(c)) else {
            continue;
        };
        if c != UNCHECKED_BOX && c != CHECKED_BOX {
            return None;
        }
        let mut end = i + c.len_utf8();
        while r.text.as_bytes().get(end) == Some(&b' ') {
            end += 1;
        }
        r.text.replace_range(..end, "");
        return Some(c == CHECKED_BOX);
    }
    None
}

fn styled(style: &Style, text: &str, line_start: bool, link_label: bool) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return if text.is_empty() {
            String::new()
        } else {
            " ".to_owned()
        };
    }
    let lead = text.len() - text.trim_start().len();
    let before = if lead > 0 { " " } else { "" };
    let after = if text.len() > lead + trimmed.len() {
        " "
    } else {
        ""
    };
    if style.code {
        return format!("{before}{}{after}", code_span(trimmed));
    }
    let mut open = String::new();
    let mut close = String::new();
    if style.bold {
        open.push_str("**");
        close.insert_str(0, "**");
    }
    if style.italic {
        open.push('*');
        close.insert(0, '*');
    }
    if style.strike {
        open.push_str("~~");
        close.insert_str(0, "~~");
    }
    if style.highlight {
        open.push_str("==");
        close.insert_str(0, "==");
    }
    let escaped = escape_markdown_text(
        trimmed,
        line_start && before.is_empty() && open.is_empty(),
        link_label,
    );
    format!("{before}{open}{escaped}{close}{after}")
}

// --- blocks ------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Paragraph,
    Heading,
    List,
    Code,
    Table,
    Rule,
    Blank,
}

#[derive(Debug, Clone, Default)]
struct OutBlock {
    kind: Kind,
    lines: Vec<String>,
    quote: i32,
    /// No top margin (a `<div>` line).
    tight_top: bool,
    /// No bottom margin.
    tight_bottom: bool,
    /// A code block's last line had a bottom margin.
    code_end: bool,
    /// Code blocks: language of the fence.
    lang: String,
}

/// The marker of a task list item.
fn task_marker(checked: bool) -> &'static str {
    if checked { "- [x] " } else { "- [ ] " }
}

/// A table's cell: its paragraphs' runs (`None`: covered by a span).
type Cell = Option<Vec<Vec<Run>>>;
type TableRows = Vec<Vec<Cell>>;

/// What the tree reader writes to: Markdown ([`BlockWriter`]) or plain text ([`PlainSink`]).
trait Sink {
    fn rule(&mut self, quote: i32);
    fn heading(&mut self, level: usize, runs: Vec<Run>, quote: i32);
    fn paragraph(&mut self, runs: Vec<Run>, quote: i32, tight_top: bool, tight_bottom: bool);
    fn list_item(
        &mut self,
        runs: Vec<Run>,
        number: Option<i64>,
        indent: i32,
        checkbox: Option<bool>,
        quote: i32,
    );
    fn code_lines(&mut self, text: String, quote: i32, top_margin: bool, bottom_margin: bool);
    fn table(&mut self, rows: &TableRows);
}

struct MarkdownLine {
    text: String,
    /// A line inside a code block: kept exactly as written.
    code: bool,
}

struct BlockWriter<'a> {
    inline: InlineWriter<'a>,
    blocks: Vec<OutBlock>,
}

impl<'a> BlockWriter<'a> {
    fn new(images: &'a [HtmlImage], options: &'a HtmlToMarkdownOptions) -> Self {
        BlockWriter {
            inline: InlineWriter { images, options },
            blocks: Vec::new(),
        }
    }

    fn markdown(&self) -> String {
        let mut lines: Vec<MarkdownLine> = Vec::new();
        let mut prev: Option<&OutBlock> = None;
        let mut pending_blank = false;
        for b in &self.blocks {
            if b.kind == Kind::Blank {
                pending_blank = prev.is_some();
                continue;
            }
            if let Some(p) = prev {
                let tight = !pending_blank
                    && ((p.kind == Kind::List && b.kind == Kind::List)
                        || (p.kind == Kind::Paragraph
                            && b.kind == Kind::Paragraph
                            && p.tight_bottom
                            && b.tight_top
                            && p.quote == b.quote));
                if !tight {
                    let text = if p.quote > 0 && b.quote > 0 {
                        ">".repeat(p.quote.min(b.quote) as usize)
                    } else {
                        String::new()
                    };
                    lines.push(MarkdownLine { text, code: false });
                }
            }
            let prefix = if b.quote > 0 {
                format!("{} ", ">".repeat(b.quote as usize))
            } else {
                String::new()
            };
            let code = b.kind == Kind::Code;
            let mut block_lines = b.lines.clone();
            if code {
                // The line break before `</code></pre>` ends the last line (a browser shows no empty
                // line there); a blank line before it is kept.
                if block_lines.len() > 1 && block_lines.last().is_some_and(String::is_empty) {
                    block_lines.pop();
                }
                let fence = code_fence_for(&block_lines.join("\n"));
                block_lines.insert(0, format!("{fence}{}", b.lang));
                block_lines.push(fence);
            }
            let count = block_lines.len();
            for (k, l) in block_lines.iter().enumerate() {
                let text = if l.is_empty() && !prefix.is_empty() {
                    prefix.trim().to_owned()
                } else {
                    format!("{prefix}{l}")
                };
                lines.push(MarkdownLine {
                    text,
                    code: code && k > 0 && k + 1 < count,
                });
            }
            prev = Some(b);
            pending_blank = false;
        }
        // Outside code: no trailing whitespace, no runs of blank lines, no blank lines at the ends.
        let mut out: Vec<String> = Vec::new();
        let mut last_blank = true;
        for mut l in lines {
            if !l.code {
                let trimmed = l.text.trim_end_matches([' ', '\t']).len();
                l.text.truncate(trimmed);
                if out.is_empty() {
                    let lead = l.text.len() - l.text.trim_start().len();
                    l.text.replace_range(..lead, "");
                }
                let blank = l.text.is_empty();
                if blank && last_blank {
                    continue;
                }
                last_blank = blank;
            } else {
                last_blank = false;
            }
            out.push(l.text);
        }
        while out.last().is_some_and(String::is_empty) {
            out.pop();
        }
        if out.is_empty() {
            String::new()
        } else {
            format!("{}\n", out.join("\n"))
        }
    }

    /// A list item: `marker` before its first line, its other lines indented under it.
    fn add_item(&mut self, quote: i32, indent: &str, marker: &str, text: &str) {
        let mut item = OutBlock {
            kind: Kind::List,
            quote,
            ..OutBlock::default()
        };
        for (k, line) in text.split('\n').enumerate() {
            let lead = if k == 0 { marker } else { "  " };
            item.lines.push(format!("{indent}{lead}{}", line.trim()));
        }
        self.blocks.push(item);
    }
}

impl Sink for BlockWriter<'_> {
    fn rule(&mut self, quote: i32) {
        self.blocks.push(OutBlock {
            kind: Kind::Rule,
            lines: vec!["---".to_owned()],
            quote,
            ..OutBlock::default()
        });
    }

    /// A heading's content (bold is implied there).
    fn heading(&mut self, level: usize, runs: Vec<Run>, quote: i32) {
        let text = self.inline.write(runs).replace('\n', " ").trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.blocks.push(OutBlock {
            kind: Kind::Heading,
            lines: vec![format!("{} {text}", "#".repeat(level))],
            quote,
            ..OutBlock::default()
        });
    }

    /// A paragraph (a task when it starts with a checkbox); `tight_top` / `tight_bottom`: no margin
    /// there (a `<div>` line).
    fn paragraph(&mut self, runs: Vec<Run>, quote: i32, tight_top: bool, tight_bottom: bool) {
        let (text, task) = self.inline.write_task(runs);
        if let Some(checked) = task {
            self.add_item(quote, "", task_marker(checked), &text);
            return;
        }
        if text.trim().is_empty() {
            self.blocks.push(OutBlock {
                kind: Kind::Blank,
                quote,
                ..OutBlock::default()
            });
            return;
        }
        self.blocks.push(OutBlock {
            kind: Kind::Paragraph,
            lines: text.split('\n').map(str::to_owned).collect(),
            quote,
            tight_top,
            tight_bottom,
            ..OutBlock::default()
        });
    }

    /// A list item: `number` for an ordered list's, `None` for a bullet; `indent` its nesting (1
    /// the outermost); `checkbox` a marker the item carries itself.
    fn list_item(
        &mut self,
        runs: Vec<Run>,
        number: Option<i64>,
        indent: i32,
        checkbox: Option<bool>,
        quote: i32,
    ) {
        let (text, task) = self.inline.write_task(runs);
        let mut marker = match (task, number) {
            (Some(checked), _) => task_marker(checked).to_owned(),
            (None, Some(n)) => format!("{n}. "),
            (None, None) => "- ".to_owned(),
        };
        if let Some(checked) = checkbox {
            marker = task_marker(checked).to_owned();
        }
        let tabs = "\t".repeat((indent.clamp(1, 16) - 1) as usize);
        self.add_item(quote, &tabs, &marker, &text);
    }

    /// A line (or lines) of a code block: joined to the block before unless a language starts a new
    /// one, the quote differs, or the last ended (`bottom_margin`) and this one begins
    /// (`top_margin`).
    fn code_lines(&mut self, text: String, quote: i32, top_margin: bool, bottom_margin: bool) {
        let mut text = text
            .replace(UNCHECKED_BOX, "[ ]")
            .replace(CHECKED_BOX, "[x]");
        let mut lang = String::new();
        if text.starts_with(LANG_OPEN)
            && let Some(close) = text.find(LANG_CLOSE).filter(|&c| c > 0)
        {
            lang = text[LANG_OPEN.len_utf8()..close].to_owned();
            text.replace_range(..close + LANG_CLOSE.len_utf8(), "");
        }
        if lang.is_empty()
            && let Some(last) = self.blocks.last_mut()
            && last.kind == Kind::Code
            && last.quote == quote
            && !(last.code_end && top_margin)
        {
            last.lines.extend(text.split('\n').map(str::to_owned));
            last.code_end = bottom_margin;
            return;
        }
        self.blocks.push(OutBlock {
            kind: Kind::Code,
            lines: text.split('\n').map(str::to_owned).collect(),
            quote,
            code_end: bottom_margin,
            lang,
            ..OutBlock::default()
        });
    }

    /// A table: rows of cells, each cell its paragraphs' runs (`None`: covered by a span); the
    /// first row's bold is implied.
    fn table(&mut self, rows: &TableRows) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if rows.is_empty() || cols == 0 {
            return;
        }
        let mut out = OutBlock {
            kind: Kind::Table,
            ..OutBlock::default()
        };
        for (r, row_cells) in rows.iter().enumerate() {
            let mut row = String::from("|");
            for c in 0..cols {
                let mut text = String::new(); // its paragraphs, joined by spaces
                if let Some(Some(paragraphs)) = row_cells.get(c) {
                    for runs in paragraphs {
                        let mut runs = runs.clone();
                        if r == 0 {
                            for run in &mut runs {
                                run.style.bold = false;
                            }
                        }
                        let part = self.inline.write(runs).replace('\n', " ").trim().to_owned();
                        if !part.is_empty() {
                            if !text.is_empty() {
                                text.push(' ');
                            }
                            text.push_str(&part);
                        }
                    }
                }
                row.push(' ');
                row.push_str(&text.replace('|', "\\|"));
                row.push_str(" |");
            }
            out.lines.push(row);
            if r == 0 {
                out.lines.push(format!("|{}", " --- |".repeat(cols)));
            }
        }
        self.blocks.push(out);
    }
}

// --- the own HTML tree's reader --------------------------------------------------------------------
//
// Reads the prepared HTML (`prepare`: images as brulion-img:N, checkboxes and code languages as
// private-use characters, quotes as margins, marks as backgrounds) parsed by `htmldom` into the
// writers' blocks and runs, as QTextDocument's reading of the same HTML gave them: block elements
// end the block before them and start their own, text is collapsed as HTML collapses it (none in
// <pre>), inline elements and their styles become the runs' styles.

/// Plain text of the blocks the tree reader reads ([`html_to_plain_text`]): each block a line (or
/// lines), list items without markers, a table's cells each a line, images left out, as
/// QTextDocument's toPlainText() gave it.
#[derive(Default)]
struct PlainSink {
    lines: Vec<String>,
}

impl PlainSink {
    fn text_of(runs: &[Run]) -> String {
        runs.iter().map(|r| r.text.as_str()).collect()
    }

    fn line(&mut self, text: &str) {
        let text = text
            .replace(NBSP, " ")
            .replace(LINE_SEPARATOR, "\n")
            .replace(UNCHECKED_BOX, "[ ]")
            .replace(CHECKED_BOX, "[x]");
        self.lines.push(text);
    }
}

impl Sink for PlainSink {
    fn rule(&mut self, _quote: i32) {
        self.line("");
    }

    fn heading(&mut self, _level: usize, runs: Vec<Run>, _quote: i32) {
        self.line(&Self::text_of(&runs));
    }

    fn paragraph(&mut self, runs: Vec<Run>, _quote: i32, _tight_top: bool, _tight_bottom: bool) {
        self.line(&Self::text_of(&runs));
    }

    fn list_item(
        &mut self,
        runs: Vec<Run>,
        _number: Option<i64>,
        _indent: i32,
        _checkbox: Option<bool>,
        _quote: i32,
    ) {
        self.line(&Self::text_of(&runs));
    }

    fn code_lines(&mut self, text: String, _quote: i32, _top: bool, _bottom: bool) {
        // (A code block's language is no text of it.)
        let mut text = text;
        if text.starts_with(LANG_OPEN)
            && let Some(close) = text.find(LANG_CLOSE).filter(|&c| c > 0)
        {
            text.replace_range(..close + LANG_CLOSE.len_utf8(), "");
        }
        self.line(&text);
    }

    fn table(&mut self, rows: &TableRows) {
        for row in rows {
            for cell in row.iter().flatten() {
                for paragraph in cell {
                    self.line(&Self::text_of(paragraph));
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum BlockType {
    #[default]
    Paragraph,
    Heading,
    Item,
}

struct List {
    ordered: bool,
    next: i64,
}

#[derive(Default)]
struct Block {
    kind: BlockType,
    /// A heading's.
    level: usize,
    quote: i32,
    /// A `<div>`'s or a bare text's: no margins.
    tight_top: bool,
    tight_bottom: bool,
    /// An element of its own: an empty one is a blank block.
    explicit_empty: bool,
    /// An ordered list item's.
    number: Option<i64>,
    /// An item's list (index into the open lists).
    list: Option<usize>,
    /// An item's own (`<li class="checked">`: Qt's HTML).
    checkbox: Option<bool>,
    indent: i32,
    runs: Vec<Run>,
    // Ended by its end tag, but not yet followed by another block: QTextDocument puts an image
    // after it into it, and text too after a <div> (no margins) — not after the others.
    closed: bool,
    joins_text: bool,
}

fn block_of(kind: BlockType, quote: i32, margins: bool) -> Block {
    Block {
        kind,
        quote,
        tight_top: !margins,
        tight_bottom: !margins,
        ..Block::default()
    }
}

fn is_dropped(tag: &str) -> bool {
    const DROPPED: [&str; 19] = [
        "script", "style", "noscript", "template", "iframe", "object", "embed", "svg", "math",
        "canvas", "video", "audio", "head", "title", "select", "textarea", "button", "noframes",
        "noembed",
    ];
    DROPPED.contains(&tag)
}

fn is_paragraph_like(tag: &str) -> bool {
    const BLOCKS: [&str; 12] = [
        "p", "div", "center", "dt", "dd", "dl", "body", "html", "caption", "form", "fieldset",
        "legend",
    ];
    BLOCKS.contains(&tag)
}

fn starts_block(tag: &str) -> bool {
    const BLOCKS: [&str; 23] = [
        "p",
        "div",
        "ul",
        "ol",
        "li",
        "table",
        "pre",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "hr",
        "dl",
        "dt",
        "dd",
        "menu",
        "dir",
        "center",
        "blockquote",
        "form",
        "fieldset",
    ];
    BLOCKS.contains(&tag)
}

/// The style an inline element (and its `style` attribute) adds.
fn node_style(n: &Node, mut s: Style) -> Style {
    let t = n.name.as_str();
    match t {
        "b" | "strong" | "th" => s.bold = true,
        "i" | "em" | "cite" | "dfn" | "var" => s.italic = true,
        "s" | "strike" | "del" => s.strike = true,
        "code" | "tt" | "kbd" | "samp" => s.code = true,
        "a" => {
            if let Some(href) = n.attribute("href") {
                s.href = href.to_owned();
            }
        }
        _ => {}
    }
    if let Some(css) = n.attribute("style") {
        for decl in css.split(';') {
            let Some(colon) = decl.find(':') else {
                continue;
            };
            let prop = to_lower(decl[..colon].trim());
            let value = to_lower(decl[colon + 1..].trim());
            match prop.as_str() {
                "font-weight" => {
                    s.bold = value == "bold"
                        || value == "bolder"
                        || string_to_i32(&value).unwrap_or(0) >= 600;
                }
                "font-style" => s.italic = value == "italic" || value == "oblique",
                "text-decoration" | "text-decoration-line" => {
                    s.strike = s.strike || value.contains("line-through")
                }
                "font-family" => s.code = s.code || value.split(',').any(is_monospace_family),
                "background-color" | "background" => {
                    s.highlight = !value.is_empty()
                        && value != "transparent"
                        && value != "white"
                        && value != "#fff"
                        && value != "#ffffff"
                        && value != "inherit"
                        && value != "none"
                        && !value.starts_with("rgba(0, 0, 0, 0")
                        && !value.starts_with("rgba(255, 255, 255");
                }
                _ => {}
            }
        }
    }
    s
}

fn code_style() -> Style {
    Style {
        code: true,
        ..Style::default()
    }
}

fn is_html_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

struct TreeReader<'a, S: Sink> {
    doc: &'a Document,
    writer: &'a mut S,
    block: Block,
    quote: i32,
    lists: Vec<List>,
    pre: bool,
    pre_text: String,
    /// A table cell's paragraphs, while one is read.
    cell: Option<Vec<Vec<Run>>>,
}

impl<'a, S: Sink> TreeReader<'a, S> {
    fn new(doc: &'a Document, writer: &'a mut S) -> Self {
        TreeReader {
            doc,
            writer,
            block: block_of(BlockType::Paragraph, 0, false),
            quote: 0,
            lists: Vec::new(),
            pre: false,
            pre_text: String::new(),
            cell: None,
        }
    }

    fn read(mut self) {
        self.block = block_of(BlockType::Paragraph, 0, false);
        self.walk(0, &Style::default(), 0);
        self.flush();
    }

    /// What follows a closed block: into it (`join`), or into a new bare block.
    fn reopen(&mut self, join: bool) {
        if !self.block.closed {
            return;
        }
        if join {
            self.block.closed = false;
            return;
        }
        self.flush();
        self.block = block_of(BlockType::Paragraph, self.quote, false);
    }

    fn append_text(&mut self, raw: &str, style: &Style) {
        if self.block.closed {
            if raw.chars().all(is_html_space) {
                return;
            }
            let join = self.block.joins_text;
            self.reopen(join);
        }
        let mut t = String::with_capacity(raw.len());
        for c in raw.chars() {
            if !is_html_space(c) {
                t.push(c);
                continue;
            }
            if t.ends_with(' ') {
                continue;
            }
            if t.is_empty() && self.at_block_start_or_space() {
                continue;
            }
            t.push(' ');
        }
        self.append_run(&t, style);
    }

    fn at_block_start_or_space(&self) -> bool {
        for r in self.block.runs.iter().rev() {
            if r.image.is_some() {
                return false;
            }
            if !r.text.is_empty() {
                return r.text.ends_with(' ') || r.text.ends_with(LINE_SEPARATOR);
            }
        }
        true
    }

    fn append_run(&mut self, t: &str, style: &Style) {
        if t.is_empty() {
            return;
        }
        if let Some(last) = self.block.runs.last_mut()
            && last.image.is_none()
            && last.style == *style
        {
            last.text.push_str(t);
            return;
        }
        self.block.runs.push(Run {
            style: style.clone(),
            text: t.to_owned(),
            image: None,
        });
    }

    fn has_content(b: &Block) -> bool {
        b.runs
            .iter()
            .any(|r| r.image.is_some() || !r.text.is_empty())
    }

    /// The block read so far, to the writer (or the table cell being read).
    fn flush(&mut self) {
        let fresh = block_of(BlockType::Paragraph, self.quote, false);
        let mut b = std::mem::replace(&mut self.block, fresh);
        let content = Self::has_content(&b);
        // (An empty list item is no item: QTextDocument numbers only those with something in.)
        if !content && (!b.explicit_empty || b.kind == BlockType::Item) {
            return;
        }
        if b.kind == BlockType::Item
            && let Some(list) = b.list.and_then(|l| self.lists.get_mut(l))
            && list.ordered
        {
            b.number = Some(list.next);
            list.next += 1;
        }
        if b.kind == BlockType::Heading {
            // (bold is implied there)
            for r in &mut b.runs {
                r.style.bold = false;
            }
        }
        if let Some(cell) = &mut self.cell {
            cell.push(b.runs);
            return;
        }
        match b.kind {
            BlockType::Heading => self.writer.heading(b.level, b.runs, b.quote),
            BlockType::Item => self
                .writer
                .list_item(b.runs, b.number, b.indent, b.checkbox, b.quote),
            BlockType::Paragraph => {
                self.writer
                    .paragraph(b.runs, b.quote, b.tight_top, b.tight_bottom)
            }
        }
    }

    fn start_block(&mut self, b: Block) {
        self.flush();
        self.block = b;
    }

    /// After a block element's end tag: the block stays open to what QTextDocument would put in it
    /// (see [`Block::closed`]); `joins_text` for a <div>'s.
    fn end_block(&mut self, joins_text: bool) {
        self.block.closed = true;
        self.block.joins_text = joins_text;
    }

    fn walk(&mut self, index: usize, style: &Style, depth: usize) {
        let doc = self.doc;
        let n = doc.node(index);
        if n.kind == NodeKind::Text {
            if self.pre {
                self.pre_text.push_str(&n.text);
            } else {
                self.append_text(&n.text, style);
            }
            return;
        }
        let t = n.name.as_str();
        if index != 0 && is_dropped(t) {
            return;
        }
        if self.pre {
            if t == "br" {
                self.pre_text.push('\n');
            }
            for &c in &n.children {
                self.walk(c, style, depth + 1);
            }
            return;
        }
        if t == "br" {
            let join = self.block.joins_text;
            self.reopen(join);
            self.append_run(&LINE_SEPARATOR.to_string(), style);
            return;
        }
        if t == "img" {
            self.reopen(true);
            let src = n.attribute("src").unwrap_or("");
            let image = src
                .strip_prefix(IMAGE_SCHEME)
                .and_then(string_to_i32)
                .and_then(|n| usize::try_from(n).ok());
            self.block.runs.push(Run {
                style: style.clone(),
                text: String::new(),
                image,
            });
            return;
        }
        if t == "hr" {
            self.flush();
            self.writer.rule(self.quote);
            self.block = block_of(BlockType::Paragraph, self.quote, false);
            return;
        }
        if t == "pre" {
            self.flush();
            self.pre = true;
            self.pre_text.clear();
            for &c in &n.children {
                self.walk(c, style, depth + 1);
            }
            self.pre = false;
            let mut text = std::mem::take(&mut self.pre_text);
            // (A line break right after <pre> is no line of it.)
            if text.starts_with("\r\n") {
                text.replace_range(..2, "");
            } else if text.starts_with('\n') {
                text.replace_range(..1, "");
            }
            let text = text
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .replace(NBSP, " ");
            if let Some(cell) = &mut self.cell {
                cell.push(vec![Run {
                    style: code_style(),
                    text: text.replace('\n', " "),
                    image: None,
                }]);
            } else {
                self.writer.code_lines(text, self.quote, true, true);
            }
            self.block = block_of(BlockType::Paragraph, self.quote, false);
            return;
        }
        if t == "table" {
            self.table(index, style, depth);
            return;
        }
        if matches!(t, "ul" | "ol" | "menu" | "dir") {
            self.flush();
            let start = n
                .attribute("start")
                .map_or(Some(1), brulion_qt::string_to_i64)
                .unwrap_or(0);
            self.lists.push(List {
                ordered: t == "ol",
                next: start,
            });
            for &c in &n.children {
                self.walk(c, style, depth + 1);
            }
            self.lists.pop();
            self.end_block(false);
            return;
        }
        if t == "li" {
            let mut item = block_of(BlockType::Item, self.quote, false);
            item.indent = self.lists.len() as i32;
            item.list = self.lists.len().checked_sub(1);
            let cls = n.attribute("class").unwrap_or("");
            if cls == "checked" || cls == "unchecked" {
                item.checkbox = Some(cls == "checked");
            }
            self.start_block(item);
            for &c in &n.children {
                self.walk(c, style, depth + 1);
            }
            self.flush(); // (numbered while its list is the one open)
            self.end_block(false);
            return;
        }
        if t.len() == 2 && t.starts_with('h') && matches!(t.as_bytes()[1], b'1'..=b'6') {
            let mut heading = block_of(BlockType::Heading, self.quote, false);
            heading.level = usize::from(t.as_bytes()[1] - b'0');
            self.start_block(heading);
            for &c in &n.children {
                self.walk(c, style, depth + 1);
            }
            self.end_block(false);
            return;
        }
        if t == "blockquote" {
            self.flush();
            let outer = self.quote;
            self.quote = (self.quote + 1).min(8);
            self.block = block_of(BlockType::Paragraph, self.quote, true);
            for &c in &n.children {
                self.walk(c, style, depth + 1);
            }
            self.flush();
            self.quote = outer;
            self.block = block_of(BlockType::Paragraph, self.quote, false);
            return;
        }
        if index != 0 && is_paragraph_like(t) {
            // A <p> or <div> right inside a list item with nothing yet: the item's own text.
            if self.block.kind == BlockType::Item
                && !self.block.closed
                && !Self::has_content(&self.block)
            {
                let inner = node_style(n, style.clone());
                for &c in &n.children {
                    self.walk(c, &inner, depth + 1);
                }
                return;
            }
            let margins = t == "p";
            let mut paragraph = block_of(BlockType::Paragraph, self.quote, margins);
            // (An element with no block inside it: an empty one is a blank block.)
            paragraph.explicit_empty = (t == "p" || t == "div")
                && !n.children.iter().any(|&c| {
                    let child = doc.node(c);
                    child.kind == NodeKind::Element && starts_block(&child.name)
                });
            self.start_block(paragraph);
            let inner = node_style(n, style.clone());
            for &c in &n.children {
                self.walk(c, &inner, depth + 1);
            }
            self.end_block(t == "div" || t == "center");
            return;
        }
        let inner = if index == 0 {
            style.clone()
        } else {
            node_style(n, style.clone())
        };
        for &c in &n.children {
            self.walk(c, &inner, depth + 1);
        }
    }

    fn table(&mut self, index: usize, style: &Style, depth: usize) {
        let doc = self.doc;
        self.flush();
        let mut rows_out: TableRows = Vec::new();
        // Rows in order, whether in thead / tbody / tfoot or not.
        let mut rows: Vec<usize> = Vec::new();
        let mut stack = vec![index];
        while let Some(i) = stack.pop() {
            let n = doc.node(i);
            for &c in n.children.iter().rev() {
                let child = doc.node(c);
                if child.is_element("tr") {
                    rows.push(c);
                } else if child.is_element("thead")
                    || child.is_element("tbody")
                    || child.is_element("tfoot")
                {
                    stack.push(c);
                }
            }
        }
        rows.sort_unstable();
        // Spans: cells covered by a rowspan from above, per column.
        let mut covered_below: Vec<i32> = Vec::new();
        for r in rows {
            let mut row: Vec<Cell> = Vec::new();
            let mut col = 0usize;
            let skip_covered =
                |row: &mut Vec<Cell>, col: &mut usize, covered_below: &mut Vec<i32>| {
                    while *col < covered_below.len() && covered_below[*col] > 0 {
                        covered_below[*col] -= 1;
                        row.push(None);
                        *col += 1;
                    }
                };
            for &c in &doc.node(r).children {
                let cell = doc.node(c);
                if !cell.is_element("td") && !cell.is_element("th") {
                    continue;
                }
                skip_covered(&mut row, &mut col, &mut covered_below);
                let saved = self.cell.replace(Vec::new());
                let saved_block = std::mem::replace(
                    &mut self.block,
                    block_of(BlockType::Paragraph, self.quote, false),
                );
                let inner = node_style(cell, style.clone());
                for &k in &cell.children {
                    self.walk(k, &inner, depth + 1);
                }
                self.flush();
                let paragraphs = std::mem::replace(&mut self.cell, saved).unwrap_or_default();
                self.block = saved_block;
                row.push(Some(paragraphs));
                let colspan = cell
                    .attribute("colspan")
                    .map_or(1, |v| string_to_i32(v).unwrap_or(0))
                    .clamp(1, 64);
                let rowspan = cell
                    .attribute("rowspan")
                    .map_or(1, |v| string_to_i32(v).unwrap_or(0))
                    .clamp(1, 1000);
                if covered_below.len() < col + colspan as usize {
                    covered_below.resize(col + colspan as usize, 0);
                }
                covered_below[col] = rowspan - 1;
                for k in 1..colspan as usize {
                    row.push(None);
                    covered_below[col + k] = rowspan - 1;
                }
                col += colspan as usize;
            }
            skip_covered(&mut row, &mut col, &mut covered_below);
            rows_out.push(row);
        }
        if let Some(cell) = &mut self.cell {
            // (a table in a cell: its text joins the cell's)
            for row in &rows_out {
                for paragraphs in row.iter().flatten() {
                    for paragraph in paragraphs {
                        cell.push(paragraph.clone());
                    }
                }
            }
        } else {
            self.writer.table(&rows_out);
        }
        self.block = block_of(BlockType::Paragraph, self.quote, false);
    }
}

fn is_ascii_punctuation(c: char) -> bool {
    matches!(c, '!'..='/' | ':'..='@' | '['..='`' | '{'..='~')
}

static ORDERED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"^([0-9]{{1,9}})([.)])(?:{WS}|$)")).expect("valid pattern")
});
static RULE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:-[ \t]*){3,}|(?:_[ \t]*){3,}|(?:\\\*[ \t]*){3,})$").expect("valid pattern")
});
// Any one character in brackets is a task's checkbox (`[?]`, `[…]`: custom states).
static CHECKBOX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^\[[^\]\r\n\x{{10000}}-\x{{10FFFF}}]\](?:{WS}|$)"
    ))
    .expect("valid pattern")
});

/// Escape plain text for Markdown: characters that would start emphasis, code, links, embeds, block
/// references, comments, highlights or HTML are backslash-escaped, and so are the dollars that
/// would make a formula of the text (docs/SYNTAX.md §11): the opening `$` of "Cena $10, Netflix
/// 15$" or "$x$" (the closing one when the opening one is in a bare URL) — dollars that pair with
/// nothing ("$5 i $10") stay as they are. With `line_start` also block syntax at the start
/// (headings, list markers, quotes, fences, rules, task checkboxes). With `link_label` every `[`
/// and `]` is escaped too (text inside `[…](…)` or `![…](…)`). Dollars of several pieces put
/// together can still pair across them: importers check the whole note ([`html_to_markdown`] does
/// so for its result).
pub fn escape_markdown_text(text: &str, line_start: bool, link_label: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    for (i, &c) in chars.iter().enumerate() {
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let next = chars.get(i + 1).copied();
        let space = |c: Option<char>| c.is_some_and(is_space);
        let escape = match c {
            '\\' => next.is_none_or(is_ascii_punctuation),
            '`' => true,
            '*' => (prev.is_some() && !space(prev)) || (next.is_some() && !space(next)),
            '_' => {
                (!prev.is_some_and(is_letter_or_number) || !next.is_some_and(is_letter_or_number))
                    && ((prev.is_some() && !space(prev)) || (next.is_some() && !space(next)))
            }
            '[' => {
                link_label
                    || next == Some('[')
                    || next == Some('^')
                    || prev == Some('!')
                    || prev == Some('[')
            }
            ']' => link_label || next == Some('(') || next == Some(']') || prev == Some(']'),
            '<' => next.is_some_and(is_letter) || matches!(next, Some('/' | '!' | '?')),
            '~' => next == Some('~') && prev != Some('~'),
            '=' => next == Some('=') && prev != Some('='),
            '%' => next == Some('%') && prev != Some('%'),
            '(' => next == Some('(') && prev != Some('('),
            '^' => prev.is_none() || space(prev),
            _ => false,
        };
        if escape {
            out.push('\\');
        }
        out.push(c);
    }
    let out = escape_text_dollars(out);
    if !line_start || out.is_empty() {
        return out;
    }
    // Block syntax at the start of a line.
    let mut it = out.chars();
    let first = it.next().unwrap_or(' ');
    let second = it.next();
    let alone = second.is_none();
    let bullet = matches!(first, '-' | '+' | '*') && (alone || second.is_some_and(is_space));
    let heading = first == '#' && (alone || second == Some('#') || second.is_some_and(is_space));
    if bullet
        || heading
        || first == '>'
        || out.starts_with("~~~")
        || RULE_LINE.is_match(&out)
        || CHECKBOX.is_match(&out)
    {
        return format!("\\{out}");
    }
    if let Some(m) = ORDERED.captures(&out) {
        let number = m.get(1).expect("group 1");
        return format!("{}\\{}", number.as_str(), &out[number.end()..]);
    }
    out
}

/// Plain text of HTML: block boundaries and `<br>` become line breaks, entities are decoded,
/// images and scripts dropped. Parsed like [`html_to_markdown`] (no resource is ever loaded).
pub fn html_to_plain_text(html: &str) -> String {
    let prepared = prepare(html, &HtmlToMarkdownOptions::default());
    let tree = Document::parse(&prepared.html, 256);
    let mut sink = PlainSink::default();
    TreeReader::new(&tree, &mut sink).read();
    sink.lines.join("\n")
}

// --- math formulas of a page ---------------------------------------------------------------------

/// `tex` for a table cell: a bar would end the cell, so it becomes `\vert` (`\|` `\Vert`).
fn tex_without_bars(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len() + 8);
    let chars: Vec<char> = tex.chars().collect();
    let command = |out: &mut String, name: &str, next: Option<char>| {
        out.push_str(name);
        if next.is_some_and(is_letter) {
            out.push(' ');
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            if chars[i + 1] == '|' {
                command(&mut out, "\\Vert", chars.get(i + 2).copied());
            } else {
                out.push(c);
                out.push(chars[i + 1]);
            }
            i += 2;
        } else if c == '|' {
            command(&mut out, "\\vert", chars.get(i + 1).copied());
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The formula as Markdown: `$…$` / `$$…$$` between the formula marks when the editor reads the
/// whole as one formula (the second result is true), else a code span with its TeX.
fn formula_markdown(formula: &MathFormula, in_table: bool) -> (String, bool) {
    let tex = if in_table {
        tex_without_bars(&formula.tex).trim().to_owned()
    } else {
        formula.tex.clone()
    };
    let source = if formula.display {
        format!("$${tex}$$")
    } else {
        format!("${tex}$")
    };
    if !tex.contains('`') && brulion_markdown::lines::mask_inline_code(&source) == source {
        let spans = brulion_markdown::math::find_math_spans(&source);
        if let [span] = spans.as_slice()
            && span.from == 0
            && span.to == source.len()
        {
            return (format!("{FORMULA_OPEN}{source}{FORMULA_CLOSE}"), true);
        }
    }
    (
        code_span(&if in_table {
            formula.tex.replace('|', "\\|")
        } else {
            formula.tex.clone()
        }),
        false,
    )
}

/// `markdown` with the math slots of `extract_math` replaced by their formulas between the formula
/// marks. A letter, a digit or a dollar touching a formula is parted from it by a space ("Niech$x$"
/// and "$x$ów" are no formulas), a formula in a table row has no bars.
fn put_formulas(markdown: &str, formulas: &[MathFormula]) -> String {
    if !markdown.contains(MATH_SLOT_OPEN) {
        return markdown.to_owned();
    }
    let touches = |c: char| is_letter_or_number(c) || c == '$' || c == FORMULA_CLOSE;
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut rest = markdown;
    while let Some(c) = rest.chars().next() {
        if c == MATH_SLOT_CLOSE {
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if c != MATH_SLOT_OPEN {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let after_open = &rest[c.len_utf8()..];
        let Some(close) = after_open.find(MATH_SLOT_CLOSE) else {
            break;
        };
        let index = string_to_i32(&after_open[..close]);
        rest = &after_open[close + MATH_SLOT_CLOSE.len_utf8()..];
        let Some(formula) = index
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| formulas.get(i))
        else {
            continue;
        };
        let line_start = out.rfind('\n').map_or(0, |p| p + 1);
        let (text, is_formula) = formula_markdown(formula, out[line_start..].starts_with('|'));
        if is_formula && out.chars().next_back().is_some_and(touches) {
            out.push(' ');
        }
        out.push_str(&text);
        if is_formula && rest.chars().next().is_some_and(touches) {
            out.push(' ');
        }
    }
    out
}

/// Convert HTML to Markdown (see the module's text).
pub fn html_to_markdown(html: &str, options: &HtmlToMarkdownOptions) -> HtmlMarkdown {
    let prepared = prepare(html, options);
    let tree = Document::parse(&prepared.html, 256);
    let mut writer = BlockWriter::new(&prepared.images, options);
    TreeReader::new(&tree, &mut writer).read();
    let mut markdown = escape_text_formulas(&put_formulas(&writer.markdown(), &prepared.formulas));
    if options.math_formulas {
        markdown.retain(|c| c != FORMULA_OPEN && c != FORMULA_CLOSE);
    }
    HtmlMarkdown {
        markdown,
        title: tree.title(),
    }
}

// --- rich-text paste ------------------------------------------------------------------------------

/// What [`pasted_html_to_markdown`] gives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PastedMarkdown {
    /// The Markdown; ends with "\n" unless empty.
    pub markdown: String,
    /// Pictures left out: anything but an absolute http(s) address (`data:`, `file:`, relative,
    /// `cid:`…).
    pub dropped_images: usize,
}

static START_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[A-Za-z][^>]*>").expect("valid"));
static BACKGROUND_DECLARATION: LazyLock<Regex> =
    LazyLock::new(|| ci(r#"(?-u:\b)background(?:-color)?\s*:[^;"'>]*;?"#));

/// `html` with the `background` and `background-color` declarations taken out of its start tags.
fn without_background_styles(html: &str) -> String {
    START_TAG
        .replace_all(html, |m: &regex::Captures<'_>| {
            BACKGROUND_DECLARATION.replace_all(&m[0], "").into_owned()
        })
        .into_owned()
}

/// Whether `destination` (from [`encode_destination`]) is an absolute address with a scheme in
/// `allowed` and, unless it is `mailto:`, a host.
fn allowed_paste_address(destination: &str, allowed: &[&str]) -> bool {
    let url = Url::new(destination);
    let scheme = url.scheme();
    if !url.is_valid() || !allowed.contains(&scheme) {
        return false;
    }
    scheme == "mailto" || !url.host().is_empty()
}

/// A link of pasted HTML: only http, https and mailto keep their target; any other link
/// (`javascript:`, `data:`, `file:`, relative, `#fragment`, `obsidian:`, `tel:`…) keeps its label.
fn paste_link_markdown(href: &str, label: &str) -> String {
    let trimmed_href = href.trim();
    let destination = encode_destination(trimmed_href);
    if !allowed_paste_address(&destination, &["http", "https", "mailto"]) {
        return label.to_owned();
    }
    let mailto = Url::new(&destination).scheme() == "mailto";
    let plain_label: String = label.chars().filter(|&c| c != '\\').collect();
    if label.trim().is_empty() {
        return if mailto {
            String::new()
        } else {
            format!("<{destination}>")
        };
    }
    if plain_label == trimmed_href || (mailto && format!("mailto:{plain_label}") == trimmed_href) {
        return format!("<{destination}>");
    }
    format!("[{label}]({destination})")
}

/// Convert HTML from the clipboard (text copied from a browser, an office suite, a mail client) to
/// Markdown for the editor. The HTML is untrusted: it is parsed like [`html_to_markdown`] (nothing
/// is ever loaded, scripts and styles are dropped, text is escaped so `<script>` stays text), with
/// a stricter policy than an import has, since a paste has no page or folder its addresses could be
/// relative to:
///
/// * links keep their target only for http, https and mailto (the Web Clipper's policy);
/// * pictures stay only with an absolute http(s) address; the others are dropped and counted;
/// * embedded players become links, math formulas `$…$` (as in the Web Clipper);
/// * CSS background colours are not highlights: browsers write the page's computed background
///   (white, a dark theme's grey, a code editor's) on what they copy, so all of it would read as
///   `==…==`. `<mark>` stays a highlight.
pub fn pasted_html_to_markdown(html: &str) -> PastedMarkdown {
    let html = without_background_styles(html);
    let dropped = Rc::new(std::cell::Cell::new(0usize));
    let counter = Rc::clone(&dropped);
    let options = HtmlToMarkdownOptions {
        image: Some(Rc::new(move |image: &HtmlImage| -> String {
            let destination = encode_destination(image.src.trim());
            if !allowed_paste_address(&destination, &["http", "https"]) {
                counter.set(counter.get() + 1);
                return String::new();
            }
            format!(
                "![{}]({destination})",
                escape_markdown_text(&image.alt, false, true)
            )
        })),
        link: Some(Rc::new(|href: &str, label: &str| {
            Some(paste_link_markdown(href, label))
        })),
        embeds_as_links: true,
        math_formulas: true,
    };
    let markdown = html_to_markdown(&html, &options).markdown;
    drop(options);
    PastedMarkdown {
        markdown,
        dropped_images: dropped.get(),
    }
}
