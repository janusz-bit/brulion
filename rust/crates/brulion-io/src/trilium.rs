//! Trilium Notes import, content part: the note content of Trilium's ZIP exports in the Brulion
//! dialect (docs/SYNTAX.md). Text notes of the HTML export hold CKEditor 5 markup (to-do lists
//! with task states, admonitions, math, footnotes, collapsible blocks, include-note boxes, link
//! previews, code blocks with MIME classes); the Markdown export holds Turndown's Markdown with
//! HTML islands. References into the export are resolved by the importer
//! ([`crate::import_trilium`]) through [`Resolver`] (`trilium.cpp`, `trilium_p.h`).
//!
//! Positions are byte offsets (the C++ counts UTF-16 units); the regular expressions are
//! `fancy-regex`'s where the C++ patterns look around, with PCRE's ASCII `\s`; tag names are
//! matched ASCII-insensitively.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_qt::{eq_ignoring_case, simplified};
use brulion_util::unicode::{is_letter_or_number, is_space, to_lower};
use fancy_regex::Regex;

use crate::htmlmarkdown::{HtmlToMarkdownOptions, escape_markdown_text, html_to_markdown};
use crate::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN, decode_html_entities, html_attribute};
use crate::importutil::map_lines_outside_code;
use crate::links::replace_links;

/// `\s` of PCRE without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|e| panic!("valid pattern {pattern}: {e}"))
}

/// Callback resolving a link `(href, label_markdown, is_reference_link)`.
pub type LinkResolver = Rc<dyn Fn(&str, &str, bool) -> Option<String>>;
/// Callback resolving an image `(src, alt)`.
pub type ImageResolver = Rc<dyn Fn(&str, &str) -> String>;
/// Callback resolving an include-note box (`note_id`).
pub type IncludeResolver = Rc<dyn Fn(&str) -> String>;

/// The importer's side of a conversion: what references found in a note become.
#[derive(Clone, Default)]
pub struct Resolver {
    /// Markdown for a link to `href` as written in the export (a relative, percent-encoded path, a
    /// raw attachment name, "#root/…/<noteId>") with the converted label `label_markdown`;
    /// `reference`: CKEditor's reference link (its text is a snapshot of the target's title).
    /// `None`: not a reference into the export (an external URL) — the link is written as usual.
    pub link: Option<LinkResolver>,
    /// Markdown for an image `src` as written (a file of the export, a URL, a data: URI).
    pub image: Option<ImageResolver>,
    /// Markdown embedding the note `note_id` (an include-note box); empty to drop the box.
    pub include: Option<IncludeResolver>,
}

impl std::fmt::Debug for Resolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resolver")
            .field("link", &self.link.is_some())
            .field("image", &self.image.is_some())
            .field("include", &self.include.is_some())
            .finish()
    }
}

// --- code languages ----------------------------------------------------------------------------

/// Trilium's code MIME types (packages/commons/src/lib/mime_type.ts) and their fence languages.
/// Types missing here get a language from their subtype ([`language_from_subtype`]).
const MIME_LANGUAGES: &[(&str, &str)] = &[
    ("text/plain", ""),
    ("text/x-trilium-log", ""),
    ("text/x-abap", "abap"),
    ("application/x-bat", "bat"),
    ("text/x-csrc", "c"),
    ("text/x-csharp", "csharp"),
    ("text/x-c++src", "cpp"),
    ("text/x-clojure", "clojure"),
    ("text/x-cmake", "cmake"),
    ("text/coffeescript", "coffeescript"),
    ("text/x-common-lisp", "lisp"),
    ("text/css", "css"),
    ("application/dart", "dart"),
    ("text/x-diff", "diff"),
    ("text/x-dockerfile", "dockerfile"),
    ("text/x-elixir", "elixir"),
    ("text/x-erlang", "erlang"),
    ("text/x-fsharp", "fsharp"),
    ("text/x-fortran", "fortran"),
    ("text/x-feature", "gherkin"),
    ("text/x-gfm", "markdown"),
    ("text/x-go", "go"),
    ("text/x-groovy", "groovy"),
    ("text/x-haskell", "haskell"),
    ("text/html", "html"),
    ("message/http", "http"),
    ("application/x-jsp", "java"),
    ("text/x-java", "java"),
    ("text/javascript", "javascript"),
    ("application/javascript", "javascript"),
    ("application/x-javascript", "javascript"),
    ("application/javascript;env=backend", "javascript"),
    ("application/javascript;env=frontend", "javascript"),
    ("application/json", "json"),
    ("application/ld+json", "json"),
    ("text/jsx", "jsx"),
    ("text/x-julia", "julia"),
    ("text/x-kotlin", "kotlin"),
    ("text/x-latex", "latex"),
    ("text/x-stex", "latex"),
    ("text/x-less", "less"),
    ("text/x-lua", "lua"),
    ("text/x-markdown", "markdown"),
    ("text/markdown", "markdown"),
    ("text/x-mariadb", "sql"),
    ("text/x-mssql", "sql"),
    ("text/x-mysql", "sql"),
    ("text/x-plsql", "sql"),
    ("text/x-pgsql", "sql"),
    ("text/x-sql", "sql"),
    ("text/x-sqlite", "sql"),
    ("text/x-sqlite;schema=trilium", "sql"),
    ("text/x-nginx-conf", "nginx"),
    ("text/x-nix", "nix"),
    ("text/x-objectivec", "objectivec"),
    ("text/x-ocaml", "ocaml"),
    ("text/x-pascal", "pascal"),
    ("text/x-perl", "perl"),
    ("text/x-php", "php"),
    ("application/x-powershell", "powershell"),
    ("text/x-properties", "properties"),
    ("text/x-protobuf", "protobuf"),
    ("text/x-python", "python"),
    ("text/x-rsrc", "r"),
    ("text/x-ruby", "ruby"),
    ("text/x-rustsrc", "rust"),
    ("text/x-sass", "sass"),
    ("text/x-scala", "scala"),
    ("text/x-scheme", "scheme"),
    ("text/x-scss", "scss"),
    ("text/x-sh", "sh"),
    ("text/x-swift", "swift"),
    ("text/x-tcl", "tcl"),
    ("text/x-hcl", "hcl"),
    ("text/x-toml", "toml"),
    ("application/typescript", "typescript"),
    ("text/typescript-jsx", "tsx"),
    ("text/x-vb", "vbnet"),
    ("text/vbscript", "vbscript"),
    ("text/x-verilog", "verilog"),
    ("text/x-vhdl", "vhdl"),
    ("text/x-vue", "vue"),
    ("text/xml", "xml"),
    ("application/xml", "xml"),
    ("text/x-yaml", "yaml"),
    ("text/vnd.mermaid", "mermaid"),
    ("text/mermaid", "mermaid"),
];

/// Trilium's `normalizeMimeTypeForCKEditor()`: lower case, every run of characters other than
/// [a-z0-9] → "-".
fn ckeditor_class(mime: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in mime.chars() {
        let l = brulion_util::unicode::to_lower_char(c);
        if l.is_ascii_lowercase() || l.is_ascii_digit() {
            out.push(l);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    out
}

struct LanguageTables {
    /// MIME type → language.
    by_mime: HashMap<String, String>,
    /// CKEditor class suffix → language.
    by_class: HashMap<String, String>,
    /// Every language of the table.
    languages: HashSet<String>,
}

fn language_tables() -> &'static LanguageTables {
    static TABLES: LazyLock<LanguageTables> = LazyLock::new(|| {
        let mut t = LanguageTables {
            by_mime: HashMap::new(),
            by_class: HashMap::new(),
            languages: HashSet::new(),
        };
        for (mime, language) in MIME_LANGUAGES {
            t.by_mime.insert((*mime).to_owned(), (*language).to_owned());
            t.by_class
                .insert(ckeditor_class(mime), (*language).to_owned());
            if !language.is_empty() {
                t.languages.insert((*language).to_owned());
            }
        }
        for plain in ["text-x-trilium-auto", "plain", "plaintext", "text", "txt"] {
            t.by_class.insert(plain.to_owned(), String::new());
        }
        t
    });
    &TABLES
}

/// "x-rustsrc" → "rust", "x-python" → "python", "vnd.mermaid" → "mermaid".
fn language_from_subtype(subtype: &str) -> String {
    let mut s = subtype.to_owned();
    for prefix in ["x-", "vnd."] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_owned();
        }
    }
    s = s.replace("c++", "cpp");
    if brulion_util::strings::utf16_len(&s) > 3 && s.ends_with("src") {
        s.truncate(s.len() - 3);
    }
    let out: String = s
        .chars()
        .filter(|&c| is_letter_or_number(c) || matches!(c, '+' | '#' | '-' | '.'))
        .collect();
    if out == "plain" {
        return String::new();
    }
    brulion_qt::left(&out, 32).to_owned()
}

/// Line endings "\n", trailing spaces removed outside fenced code (a hard break "  " stays), blank
/// lines at both ends removed. Code keeps its lines exactly.
fn tidy(text: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    let t = map_lines_outside_code(&unified, &|line: &str, _masked: &str| -> String {
        let mut l = line;
        while (l.ends_with(' ') || l.ends_with('\t')) && !l.ends_with("  ") {
            l = &l[..l.len() - 1];
        }
        if l.trim().is_empty() {
            String::new()
        } else {
            l.to_owned()
        }
    });
    t.trim_matches('\n').to_owned()
}

/// `text` with each match of `re` in `masked` (`text` with code blanked, same length; or `text`
/// itself) replaced by `f(match)`; matches touching code stay as they are.
fn replace_matches(
    text: &str,
    masked: &str,
    re: &Regex,
    f: &mut dyn FnMut(&fancy_regex::Captures<'_, str>) -> String,
) -> String {
    let mut out = String::new();
    let mut last = 0;
    for m in re.captures_iter(masked).flatten() {
        let whole = m.get(0).expect("group 0");
        if masked.get(whole.start()..whole.end()) != text.get(whole.start()..whole.end()) {
            continue; // touches code
        }
        out.push_str(&text[last..whole.start()]);
        out.push_str(&f(&m));
        last = whole.end();
    }
    if last == 0 {
        return text.to_owned();
    }
    out.push_str(&text[last..]);
    out
}

// --- HTML elements -----------------------------------------------------------------------------

fn is_tag_name_char(c: char) -> bool {
    is_letter_or_number(c) || matches!(c, '-' | ':' | '_')
}

/// Index of the '>' ending the start tag whose attributes begin at `from`: quoted values may
/// contain '>'; an unclosed quote ends at the first '>'. `None` when the tag never ends.
fn start_tag_end(html: &str, from: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in html[from..].char_indices() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                } else if c == '>' {
                    return Some(from + i);
                }
            }
        }
    }
    if quote.is_none() {
        None
    } else {
        html[from..].find('>').map(|i| from + i)
    }
}

/// Next `<name` / `</name` at or after `from` and before `limit` (whole tag name,
/// ASCII-insensitive), or `None`; the second result: whether it is an end tag.
fn find_tag(html: &str, name: &str, from: usize, limit: usize) -> Option<(usize, bool)> {
    let bytes = html.as_bytes();
    let mut i = html.get(from..)?.find('<').map(|p| from + p);
    while let Some(at) = i {
        if at >= limit {
            return None;
        }
        let mut k = at + 1;
        let close = bytes.get(k) == Some(&b'/');
        if close {
            k += 1;
        }
        let matches_name = bytes
            .get(k..k + name.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(name.as_bytes()));
        if matches_name {
            let after = k + name.len();
            let continues = html
                .get(after..)
                .and_then(|r| r.chars().next())
                .is_some_and(is_tag_name_char);
            if !continues {
                return Some((at, close));
            }
        }
        i = html[at + 1..].find('<').map(|p| at + 1 + p);
    }
    None
}

#[derive(Debug, Clone, Default)]
struct Element {
    /// '<' of the start tag.
    start: usize,
    /// Just after the start tag.
    content_start: usize,
    /// '<' of the end tag (the end of the text when unclosed).
    content_end: usize,
    /// Just after the end tag.
    end: usize,
    /// An end tag was found (or the element is void / self-closing).
    closed: bool,
    /// Attribute text of the start tag.
    attributes: String,
}

/// All elements `name` of `html` in document order (by start tag), nested ones of the same name
/// balanced; an element never closed ends with the text. `is_void`: elements without content
/// (`<img>`, `<br>`). One pass over the text, however deep the nesting.
fn elements_of(html: &str, name: &str, is_void: bool) -> Vec<Element> {
    let mut out: Vec<Element> = Vec::new();
    // Indices into `out`.
    let mut open: Vec<usize> = Vec::new();
    let mut next = find_tag(html, name, 0, usize::MAX);
    while let Some((i, closing)) = next {
        let mut resume = i + 1;
        if closing {
            if !is_void && let Some(index) = open.pop() {
                let gt = html[i..].find('>').map(|p| i + p);
                let e = &mut out[index];
                e.content_end = i;
                e.end = gt.map_or(html.len(), |g| g + 1);
                e.closed = true;
            }
            // (A stray end tag is skipped.)
        } else {
            let attrs_from = i + 1 + name.len();
            let Some(gt) = start_tag_end(html, attrs_from) else {
                break;
            };
            let mut attrs = &html[attrs_from..gt];
            let self_closing = attrs.ends_with('/');
            if self_closing {
                attrs = &attrs[..attrs.len() - 1];
            }
            let mut e = Element {
                start: i,
                attributes: attrs.to_owned(),
                content_start: gt + 1,
                ..Element::default()
            };
            if is_void || self_closing {
                e.content_end = e.content_start;
                e.end = e.content_start;
                e.closed = true;
            } else {
                e.content_end = html.len();
                e.end = html.len();
                open.push(out.len());
            }
            out.push(e);
            resume = gt + 1;
        }
        next = find_tag(html, name, resume, usize::MAX);
    }
    out
}

/// Replace elements `name` by `f(element, inner HTML)`; where `f` returns `None` the element
/// stays and its content is searched for further elements. Replacements are not searched again.
fn transform_elements(
    html: &str,
    name: &str,
    f: &mut dyn FnMut(&Element, &str) -> Option<String>,
) -> String {
    let mut out = String::new();
    let mut last = 0;
    for e in elements_of(html, name, false) {
        if e.start < last {
            continue; // inside a replaced element
        }
        if let Some(replacement) = f(&e, &html[e.content_start..e.content_end]) {
            out.push_str(&html[last..e.start]);
            out.push_str(&replacement);
            last = e.end;
        }
    }
    if last == 0 {
        return html.to_owned();
    }
    out.push_str(&html[last..]);
    out
}

/// Replace every start tag `<name …>` by `f(attributes)` (`None`: kept as written).
fn replace_start_tags(html: &str, name: &str, f: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut last = 0;
    let mut next = find_tag(html, name, 0, usize::MAX);
    while let Some((i, closing)) = next {
        let mut resume = i + 1;
        if !closing {
            let attrs_from = i + 1 + name.len();
            let Some(gt) = start_tag_end(html, attrs_from) else {
                break;
            };
            let mut attrs = &html[attrs_from..gt];
            if attrs.ends_with('/') {
                attrs = &attrs[..attrs.len() - 1];
            }
            if let Some(replacement) = f(attrs) {
                out.push_str(&html[last..i]);
                out.push_str(&replacement);
                last = gt + 1;
                resume = gt + 1;
            }
        }
        next = find_tag(html, name, resume, usize::MAX);
    }
    if last == 0 {
        return html.to_owned();
    }
    out.push_str(&html[last..]);
    out
}

/// Rename the elements `from` to `to` (`<figure class=x>` → `<div>`), attributes dropped;
/// `end_tag` matches their end tags.
fn rename_elements(html: &str, from: &str, to: &str, end_tag: &Regex) -> String {
    let out = replace_start_tags(html, from, &mut |_| Some(format!("<{to}>")));
    end_tag
        .replace_all(&out, format!("</{to}>").as_str())
        .into_owned()
}

fn classes_of(attributes: &str) -> Vec<String> {
    simplified(&html_attribute(attributes, "class").unwrap_or_default())
        .split(' ')
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .collect()
}

fn has_class(attributes: &str, cls: &str) -> bool {
    classes_of(attributes)
        .iter()
        .any(|c| eq_ignoring_case(c, cls))
}

/// `html` without its elements `name` of the class `cls`.
fn drop_elements(html: &str, name: &str, cls: &str) -> String {
    transform_elements(html, name, &mut |e, _| {
        has_class(&e.attributes, cls).then(String::new)
    })
}

/// The first element `name` (with the class `cls`, when given).
fn first_element(html: &str, name: &str, cls: &str) -> Option<Element> {
    elements_of(html, name, false)
        .into_iter()
        .find(|e| cls.is_empty() || has_class(&e.attributes, cls))
}

/// The elements `name` of `html` that are not inside another one of them (`<li>` of a list, not
/// those of its nested lists).
fn outermost_elements(html: &str, name: &str) -> Vec<Element> {
    let mut out = Vec::new();
    let mut covered = 0;
    for e in elements_of(html, name, false) {
        if e.start < covered {
            continue;
        }
        covered = e.end;
        out.push(e);
    }
    out
}

/// Is `pos` inside one of `elements` ([`outermost_elements`], in document order)?
fn inside_any(elements: &[Element], pos: usize) -> bool {
    let at = elements.partition_point(|e| e.start <= pos);
    at > 0 && pos < elements[at - 1].end
}

/// Text of an HTML fragment without its tags (entities decoded, whitespace collapsed).
fn plain_text(html: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"<[^>]*>"));
    let stripped = TAG.replace_all(html, " ");
    simplified(&decode_html_entities(&stripped).replace('\u{A0}', " "))
}

fn code_span(text: &str) -> String {
    let ticks = "`".repeat(crate::htmlutil::longest_run(text, '`') + 1);
    let pad = text.starts_with('`') || text.ends_with('`') || ticks.len() > 1;
    let space = if pad { " " } else { "" };
    format!("{ticks}{space}{text}{space}{ticks}")
}

/// `\(E=mc^2\)` → inline math, `\[…\]` → display math (the TeX source and whether it is display).
fn math_source(text: &str) -> (String, bool) {
    let t = text.trim();
    let units = brulion_util::strings::utf16_len(t);
    if t.starts_with("\\[") && t.ends_with("\\]") && units >= 4 {
        return (t[2..t.len() - 2].trim().to_owned(), true);
    }
    if t.starts_with("\\(") && t.ends_with("\\)") && units >= 4 {
        return (t[2..t.len() - 2].trim().to_owned(), false);
    }
    (t.to_owned(), false)
}

// A formula the importer writes travels between the formula marks FORMULA_OPEN and FORMULA_CLOSE
// (htmlutil; removed from the input first) until `finish_formulas` has checked it in its
// paragraph. `html_to_markdown` leaves it alone and escapes the dollars of the text around it that
// would pair with it or with each other (`escape_text_formulas`).

/// `source` (`$…$`, `$$…$$`) between the formula marks when the editor sees it as one formula
/// covering the whole string, otherwise a code span. TeX that Markdown would break (a backtick, a
/// `$`, a trailing backslash) keeps the old behaviour: a code span with the LaTeX source as
/// written.
fn formula_or_code(source: &str) -> String {
    let masked = brulion_markdown::lines::mask_inline_code(source);
    if masked == source && !source.contains('`') {
        let spans = brulion_markdown::find_math_spans(&masked);
        if spans.len() == 1 && spans[0].from == 0 && spans[0].to == source.len() {
            return format!("{FORMULA_OPEN}{source}{FORMULA_CLOSE}");
        }
    }
    code_span(source)
}

fn inline_math(tex: &str) -> String {
    formula_or_code(&format!("${tex}$"))
}

/// Display math that is not a block of its own (inside a line, a table cell): `$$…$$`, with the
/// same fallback as [`inline_math`].
fn inline_display_math(tex: &str) -> String {
    formula_or_code(&format!("$${tex}$$"))
}

fn display_math(tex: &str) -> String {
    let f = crate::htmlutil::code_fence_for(tex);
    format!("{f}math\n{tex}\n{f}")
}

/// Code spans and the importer's formulas (between the formula marks) blanked: their text is
/// neither Markdown nor HTML to convert (a `<b>` or `#tag` inside a formula is part of the
/// formula). Text that only looks like a formula to the editor ("10$/h #pilne … 15$/h") is text.
fn mask_code_and_math(line: &str) -> String {
    let masked = brulion_markdown::lines::mask_inline_code(line);
    let mut out = String::with_capacity(masked.len());
    let mut rest = masked.as_str();
    while let Some(open) = rest.find(FORMULA_OPEN) {
        let Some(close) = rest[open..].find(FORMULA_CLOSE).map(|c| open + c) else {
            break;
        };
        out.push_str(&rest[..open]);
        let blank_to = close + FORMULA_CLOSE.len_utf8();
        out.push_str(&" ".repeat(blank_to - open));
        rest = &rest[blank_to..];
    }
    out.push_str(rest);
    out
}

const RAW_SCHEME: &str = "trilium-raw:";
const REF_SCHEME: &str = "trilium-ref:";
/// A block written as Markdown of its own (callouts, quotes, lists, display math) travels through
/// the HTML as a paragraph holding only BLOCK_OPEN <number> BLOCK_CLOSE (private-use characters,
/// removed from the note first) and is put in place afterwards (`expand_blocks`).
const BLOCK_OPEN: char = '\u{E0F0}';
const BLOCK_CLOSE: char = '\u{E0F1}';
/// Nested conversions (callouts in callouts, lists in lists, footnotes) and element recursion
/// together deeper than this are converted plainly: bounded time and stack.
const MAX_DEPTH: usize = 16;
/// Element nesting kept for the conversion.
const MAX_HTML_DEPTH: usize = 64;
/// List items converted as such; later ones become paragraphs. (The importer keeps notes with
/// more items as files.)
const MAX_LIST_ITEMS: usize = 5_000;
/// Longer lines of the Markdown export are not searched for HTML (only escaped).
const MAX_ISLAND_LINE: usize = 200_000;
/// HTML islands of the Markdown export converted per note; later ones stay as escaped text.
const MAX_ISLANDS: usize = 2_000;
const MAX_HTML_BLOCK_LINES: usize = 5_000;

/// The label of a footnote (`[^label]`) of CKEditor's markup (`attributes`: of its element): its
/// number, else its id (letters, digits, "-"), else `counter`.
fn footnote_label(attributes: &str, counter: i32) -> String {
    let index = html_attribute(attributes, "data-footnote-index").unwrap_or_default();
    let index = index.trim();
    if (1..=6).contains(&index.len()) && index.bytes().all(|b| b.is_ascii_digit()) {
        return index.to_owned();
    }
    let id = html_attribute(attributes, "data-footnote-id").unwrap_or_default();
    let clean: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if clean.is_empty() {
        counter.to_string()
    } else {
        brulion_qt::left(&clean, 32).to_owned()
    }
}

/// Elements HTML never closes (they hold no content).
fn is_void_element(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Block-level elements as list item content (lists themselves aside).
fn is_block_element(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "pre"
            | "table"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "blockquote"
            | "figure"
            | "section"
            | "aside"
            | "details"
            | "dl"
            | "address"
            | "article"
            | "header"
            | "footer"
            | "nav"
            | "main"
            | "fieldset"
            | "form"
            | "center"
    )
}

/// A top-level element of an HTML fragment.
#[derive(Debug, Clone)]
struct Child {
    /// Lower case.
    name: String,
    start: usize,
    /// Just after its end tag (the end of the fragment when unclosed).
    end: usize,
}

/// The top-level elements of `html` in order (text between them is not listed); `None` when the
/// nesting is too deep to follow.
fn top_level_elements(html: &str) -> Option<Vec<Child>> {
    let mut out: Vec<Child> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut top_start = 0;
    let bytes = html.as_bytes();
    let mut i = html.find('<');
    while let Some(at) = i {
        let mut resume = at + 1;
        if html[at..].starts_with("<!--") {
            let Some(end) = html[at + 4..].find("-->") else {
                break;
            };
            i = html[at + 4 + end + 2..]
                .find('<')
                .map(|p| at + 4 + end + 2 + p);
            continue;
        }
        let mut k = at + 1;
        let closing = bytes.get(k) == Some(&b'/');
        if closing {
            k += 1;
        }
        let is_letter = html
            .get(k..)
            .and_then(|r| r.chars().next())
            .is_some_and(brulion_util::unicode::is_letter);
        if is_letter {
            let name_end = k + html[k..]
                .char_indices()
                .find(|&(_, c)| !is_tag_name_char(c))
                .map_or(html.len() - k, |(p, _)| p);
            let name = to_lower(&html[k..name_end]);
            let Some(gt) = start_tag_end(html, name_end) else {
                break;
            };
            if !closing {
                let empty = is_void_element(&name) || bytes[gt - 1] == b'/';
                if open.is_empty() {
                    if empty {
                        out.push(Child {
                            name,
                            start: at,
                            end: gt + 1,
                        });
                    } else {
                        top_start = at;
                        open.push(name);
                    }
                } else if !empty {
                    if open.len() >= MAX_HTML_DEPTH {
                        return None;
                    }
                    open.push(name);
                }
            } else if let Some(j) = open.iter().rposition(|tag| tag == &name) {
                if j == 0 {
                    out.push(Child {
                        name: open[0].clone(),
                        start: top_start,
                        end: gt + 1,
                    });
                }
                open.truncate(j);
            }
            resume = gt + 1;
        }
        i = html[resume..].find('<').map(|p| resume + p);
    }
    if !open.is_empty() {
        out.push(Child {
            name: open[0].clone(),
            start: top_start,
            end: html.len(),
        });
    }
    Some(out)
}

/// Does an item's content (`<li>` inside, its top-level `children`) hold blocks the converter
/// would move out of the list: several blocks, a block after text, or a block other than a
/// paragraph (code, image, quote, table, a callout …)? Nested lists are fine.
fn item_needs_own_conversion(content: &str, children: &[Child]) -> bool {
    let mut blocks = 0;
    let mut inline_content = false;
    let mut last = 0;
    let text = |from: usize, to: usize, inline_content: &mut bool| {
        if to > from && !plain_text(&content[from..to]).is_empty() {
            *inline_content = true;
        }
    };
    for c in children {
        text(last, c.start, &mut inline_content);
        last = c.end;
        if c.name == "ul" || c.name == "ol" {
            continue;
        }
        if !is_block_element(&c.name) {
            inline_content = true;
            continue;
        }
        let element = &content[c.start..c.end];
        if (c.name != "p" && c.name != "div") || element.contains(BLOCK_OPEN) {
            return true;
        }
        blocks += 1;
    }
    text(last, content.len(), &mut inline_content);
    blocks >= 2 || (blocks == 1 && inline_content)
}

// --- ASCII-insensitive searches ----------------------------------------------------------------

/// `haystack` from `from` on: where `needle` (ASCII) starts, ASCII-insensitively.
fn find_ci(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() || from > h.len() - n.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    find_ci(haystack, needle, 0).is_some()
}

/// `s` with the ASCII `from` replaced by `to`, ASCII-insensitively.
fn replace_ci(s: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    while let Some(at) = find_ci(s, from, last) {
        out.push_str(&s[last..at]);
        out.push_str(to);
        last = at + from.len();
    }
    out.push_str(&s[last..]);
    out
}

// --- The HTML export ---------------------------------------------------------------------------

/// What the conversion shares between a note's parts (the callouts, footnotes and list items
/// converted separately): the inline markers, the block markers and the footnote ids.
#[derive(Debug, Default)]
struct Shared {
    /// The inline markers of the whole note.
    raws: Vec<String>,
    /// The block markers of the whole note.
    blocks: Vec<String>,
    /// Footnote id → label (notes imported from Markdown).
    footnote_ids: HashMap<String, String>,
}

/// CKEditor markup of Trilium → HTML that `html_to_markdown` understands. Markdown that the HTML
/// cannot express (footnotes, math, embeds, task states) travels as an image with a
/// "trilium-raw:<n>" source, written back by the image callback; whole blocks (callouts, quotes,
/// lists the converter would break, display math) as block markers ([`Prepass::expand_blocks`]).
struct Prepass {
    resolver: Resolver,
    shared: Rc<std::cell::RefCell<Shared>>,
    nested: bool,
    depth: usize,
    element_depth: usize,
    footnotes: Vec<String>,
    references: i32,
}

fn raw_of(shared: &Rc<std::cell::RefCell<Shared>>, src: &str) -> Option<String> {
    let rest = src.strip_prefix(RAW_SCHEME)?;
    let index = brulion_qt::string_to_i32(rest).filter(|&i| i >= 0);
    let raws = &shared.borrow().raws;
    Some(
        index
            .and_then(|i| raws.get(i as usize))
            .cloned()
            .unwrap_or_default(),
    )
}

impl Prepass {
    fn new(resolver: &Resolver) -> Prepass {
        Prepass {
            resolver: resolver.clone(),
            shared: Rc::default(),
            nested: false,
            depth: 0,
            element_depth: 0,
            footnotes: Vec::new(),
            references: 0,
        }
    }

    /// A conversion of a part of the note (a callout, a footnote, a list item): it shares the
    /// markers.
    fn part(&self, depth: usize) -> Prepass {
        Prepass {
            resolver: self.resolver.clone(),
            shared: Rc::clone(&self.shared),
            nested: true,
            depth,
            element_depth: 0,
            footnotes: Vec::new(),
            references: 0,
        }
    }

    /// Nesting of this conversion: enclosing conversions and the elements being recursed into.
    fn depth(&self) -> usize {
        self.depth + self.element_depth
    }

    /// Markdown of a note's HTML (`prepass`: Trilium's markup prepared first; false for a part
    /// nested too deeply).
    fn convert(&mut self, html: &str, prepass: bool) -> String {
        let prepared = if prepass {
            self.run(html)
        } else {
            html.to_owned()
        };
        let image = {
            let shared = Rc::clone(&self.shared);
            let image = self.resolver.image.clone();
            Rc::new(move |img: &crate::htmlmarkdown::HtmlImage| -> String {
                if let Some(markdown) = raw_of(&shared, &img.src) {
                    return markdown;
                }
                image
                    .as_ref()
                    .map_or_else(String::new, |f| f(&img.src, &img.alt))
            })
        };
        let link = {
            let link = self.resolver.link.clone();
            Rc::new(move |href: &str, label: &str| -> Option<String> {
                let reference = href.starts_with(REF_SCHEME);
                let target = if reference {
                    &href[REF_SCHEME.len()..]
                } else {
                    href
                };
                if let Some(f) = &link
                    && let Some(md) = f(target, label, reference)
                {
                    return Some(md);
                }
                // A reference link outside the export that is no URL either: its text.
                reference.then(|| label.to_owned())
            })
        };
        let o = HtmlToMarkdownOptions {
            image: Some(image),
            link: Some(link),
            ..HtmlToMarkdownOptions::default()
        };
        let mut md = tidy(&self.expand_blocks(&html_to_markdown(&prepared, &o).markdown));
        if !self.footnotes.is_empty() {
            if !md.is_empty() {
                md.push_str("\n\n");
            }
            md.push_str(&self.footnotes.join("\n"));
        }
        md
    }

    fn nested(&mut self, html: &str) -> String {
        let depth = self.depth() + 1;
        let mut part = self.part(depth);
        // Pathological nesting: the part without Trilium's markup prepared.
        part.convert(html, depth < MAX_DEPTH)
    }

    fn run(&mut self, html: &str) -> String {
        static FIGURE_END: LazyLock<Regex> = LazyLock::new(|| re(&format!("(?i)</figure{WS}*>")));
        static CAPTION_END: LazyLock<Regex> =
            LazyLock::new(|| re(&format!("(?i)</figcaption{WS}*>")));
        static LANGUAGE: LazyLock<Regex> =
            LazyLock::new(|| re(&format!("(?:^|{WS})language-([^ \\t\\n\\x0B\\x0C\\r]+)")));
        static AFTER_PRE: LazyLock<Regex> = LazyLock::new(|| re(&format!("(?i)</pre{WS}*>{WS}+")));
        let mut s = html.to_owned();
        if !self.nested {
            // Only our own markers may use the schemes and the block characters.
            s = replace_ci(&s, RAW_SCHEME, "trilium-raw-:");
            s = replace_ci(&s, REF_SCHEME, "trilium-ref-:");
            s.retain(|c| !matches!(c, BLOCK_OPEN | BLOCK_CLOSE | FORMULA_OPEN | FORMULA_CLOSE));
            s = self.limit_list_items(&crate::htmlutil::limit_nesting(&s, MAX_HTML_DEPTH));
        }
        s = self.footnote_links(&s);
        s = self.footnote_sections(&s);
        s = transform_elements(&s, "span", &mut |e, inner| self.span(e, inner));
        s = self.sections(&s);
        s = self.callouts(&s);
        s = self.blockquotes(&s);
        s = drop_elements(&s, "div", "page-break");
        s = rename_elements(&s, "figure", "div", &FIGURE_END);
        s = rename_elements(&s, "figcaption", "p", &CAPTION_END);
        s = self.drop_empty_tasks(&s);
        s = self.task_states(&s);
        s = replace_start_tags(&s, "code", &mut |attrs| {
            let class = html_attribute(attrs, "class").unwrap_or_default();
            let m = LANGUAGE.captures(class.as_str()).ok().flatten()?;
            let lang = language_for_code_class(m.get(1).map_or("", |g| g.as_str()));
            Some(if lang.is_empty() {
                "<code>".to_owned()
            } else {
                format!("<code class=\"language-{lang}\">")
            })
        });
        s = replace_start_tags(&s, "a", &mut |attrs| {
            let href = html_attribute(attrs, "href")?;
            if !has_class(attrs, "reference-link") {
                return None;
            }
            Some(format!(
                "<a href=\"{}\">",
                brulion_qt::to_html_escaped(&format!("{REF_SCHEME}{href}"))
            ))
        });
        // Pretty-printed pages: the line break and indentation after a code block would end up in
        // its last line.
        s = AFTER_PRE.replace_all(&s, "</pre>").into_owned();
        self.lists(&s)
    }

    /// The list items after the first [`MAX_LIST_ITEMS`] as paragraphs (their text stays).
    fn limit_list_items(&self, html: &str) -> String {
        let mut out = String::new();
        let mut last = 0;
        let mut items = 0;
        let mut next = find_tag(html, "li", 0, usize::MAX);
        while let Some((i, closing)) = next {
            let mut resume = i + 1;
            let keep = if closing {
                items <= MAX_LIST_ITEMS
            } else {
                items += 1;
                items <= MAX_LIST_ITEMS
            };
            if !keep {
                let Some(gt) = start_tag_end(html, i + if closing { 4 } else { 3 }) else {
                    break;
                };
                out.push_str(&html[last..i]);
                out.push_str(if closing { "</p>" } else { "<p>" });
                last = gt + 1;
                resume = gt + 1;
            }
            next = find_tag(html, "li", resume, usize::MAX);
        }
        if last == 0 {
            return html.to_owned();
        }
        out.push_str(&html[last..]);
        out
    }

    /// Markdown within a line (a footnote reference, inline math, an embed, a task state).
    fn marker(&self, markdown: &str) -> String {
        let mut shared = self.shared.borrow_mut();
        shared.raws.push(markdown.to_owned());
        format!("<img src=\"{RAW_SCHEME}{}\">", shared.raws.len() - 1)
    }

    /// Markdown blocks (lines) standing for an element: a paragraph of their own.
    fn block(&self, markdown: &str) -> String {
        let mut shared = self.shared.borrow_mut();
        shared.blocks.push(markdown.to_owned());
        format!(
            "<p>{BLOCK_OPEN}{}{BLOCK_CLOSE}</p>",
            shared.blocks.len() - 1
        )
    }

    /// The Markdown of `html_to_markdown` with the block markers replaced by their blocks: further
    /// lines indented like the marker's line (a list item's continuation, a quote), inside a table
    /// row joined into one line.
    fn expand_blocks(&self, markdown: &str) -> String {
        static TOKEN: LazyLock<Regex> =
            LazyLock::new(|| re(&format!("{BLOCK_OPEN}([0-9]{{1,9}}){BLOCK_CLOSE}")));
        if !markdown.contains(BLOCK_OPEN) {
            return markdown.to_owned();
        }
        let shared = self.shared.borrow();
        let mut out: Vec<String> = Vec::new();
        for line in markdown.split('\n') {
            if !line.contains(BLOCK_OPEN) {
                out.push(line.to_owned());
                continue;
            }
            let table_row = line.trim().starts_with('|');
            let mut lines: Vec<String> = vec![String::new()];
            let mut continuation = String::new();
            let mut last = 0;
            for m in TOKEN.captures_iter(line).flatten() {
                let whole = m.get(0).expect("group 0");
                let before = &line[last..whole.start()];
                lines.last_mut().expect("a line").push_str(before);
                if last == 0 {
                    // The text before the first block: quote markers repeat, anything else (a list
                    // marker) becomes indentation.
                    for c in before.chars() {
                        continuation.push(if c == '>' || is_space(c) { c } else { ' ' });
                    }
                }
                let index = brulion_qt::string_to_i32(&m[1]);
                let block_markdown = index
                    .and_then(|i| usize::try_from(i).ok())
                    .and_then(|i| shared.blocks.get(i))
                    .cloned()
                    .unwrap_or_default();
                if table_row {
                    lines
                        .last_mut()
                        .expect("a line")
                        .push_str(&block_markdown.replace('\n', " ").replace('|', "\\|"));
                } else {
                    let block_lines: Vec<&str> = block_markdown.split('\n').collect();
                    lines.last_mut().expect("a line").push_str(block_lines[0]);
                    for l in &block_lines[1..] {
                        lines.push(if l.is_empty() {
                            continuation.replace([' ', '\t'], "")
                        } else {
                            format!("{continuation}{l}")
                        });
                    }
                }
                last = whole.end();
            }
            lines.last_mut().expect("a line").push_str(&line[last..]);
            out.extend(lines);
        }
        out.join("\n")
    }

    /// Footnote references of notes Trilium imported from Markdown (`<a href="#fn…"><sup>[1]</sup>
    /// </a>`, also `<sup><a href="#fn…">[1]</a></sup>`) → `[^1]`; their ids are remembered for the
    /// definitions.
    fn footnote_links(&self, html: &str) -> String {
        static REF: LazyLock<Regex> = LazyLock::new(|| {
            re(&format!(
                "(?i)<a\\b[^>]*?\\bhref{WS}*={WS}*\"#fn(?!ref)([^\"]*)\"[^>]*>{WS}*<sup\\b[^>]*>{WS}*\\[([0-9]{{1,6}})\\]{WS}*</sup>{WS}*</a>|<sup\\b[^>]*>{WS}*<a\\b[^>]*?\\bhref{WS}*={WS}*\"#fn(?!ref)([^\"]*)\"[^>]*>{WS}*\\[([0-9]{{1,6}})\\]{WS}*</a>{WS}*</sup>"
            ))
        });
        if !html.contains("#fn") {
            return html.to_owned();
        }
        replace_matches(html, html, &REF, &mut |m| {
            let group = |i: usize| m.get(i).map_or("", |g| g.as_str());
            let number = format!("{}{}", group(2), group(4));
            self.shared
                .borrow_mut()
                .footnote_ids
                .insert(format!("{}{}", group(1), group(3)), number.clone());
            self.marker(&format!("[^{number}]"))
        })
    }

    /// A footnote definition `[^label]: …` of the item content `html` (continuation lines
    /// indented).
    fn add_footnote(&mut self, label: &str, html: &str) {
        let converted = self.nested(html);
        let lines: Vec<&str> = converted.split('\n').collect();
        let mut def = format!("[^{label}]: {}", lines[0]);
        for l in &lines[1..] {
            if l.is_empty() {
                def.push('\n');
            } else {
                def.push_str(&format!("\n    {l}"));
            }
        }
        self.footnotes.push(def);
    }

    /// The footnotes at the end of a note: CKEditor's `<ol class="footnote-section">`, or (notes
    /// imported from Markdown) a list whose every item starts with a back link
    /// `<a href="#fnref…">^</a>`.
    fn footnote_sections(&mut self, html: &str) -> String {
        static BACK_LINK: LazyLock<Regex> = LazyLock::new(|| {
            re(&format!(
                "(?i)^{WS}*(?:<p\\b[^>]*>{WS}*)?(<a\\b[^>]*?\\bhref{WS}*={WS}*\"#fnref([^\"]*)\"[^>]*>)"
            ))
        });
        if !contains_ci(html, "footnote-section") && !html.contains("#fnref") {
            return html.to_owned();
        }
        transform_elements(html, "ol", &mut |e, inner| {
            if has_class(&e.attributes, "footnote-section") {
                for item in outermost_elements(inner, "li") {
                    let content = &inner[item.content_start..item.content_end];
                    let label = footnote_label(&item.attributes, self.footnotes.len() as i32 + 1);
                    match first_element(content, "div", "footnote-content") {
                        Some(div) => {
                            self.add_footnote(&label, &content[div.content_start..div.content_end])
                        }
                        None => {
                            let dropped = drop_elements(content, "span", "footnote-back-link");
                            self.add_footnote(&label, &dropped);
                        }
                    }
                }
                return Some(String::new());
            }
            let items = outermost_elements(inner, "li");
            if items.is_empty() {
                return None;
            }
            let mut links: Vec<(usize, usize, String)> = Vec::new();
            for item in &items {
                let content = &inner[item.content_start..item.content_end];
                let m = BACK_LINK.captures(content).ok().flatten()?;
                let g1 = m.get(1)?;
                links.push((g1.start(), g1.end(), m[2].to_owned()));
            }
            let start = brulion_qt::string_to_i32(
                &html_attribute(&e.attributes, "start").unwrap_or_default(),
            );
            for (k, (item, (from, to, id))) in items.iter().zip(&links).enumerate() {
                let content = &inner[item.content_start..item.content_end];
                // The back link (`^`) goes with its anchor element.
                let close = find_ci(content, "</a", *to);
                let close_end = close.and_then(|c| content[c..].find('>').map(|g| c + g));
                let text = format!(
                    "{}{}",
                    &content[..*from],
                    close_end.map_or("", |c| &content[c + 1..])
                );
                // 64 bits: no overflow whatever `start` the note gives.
                let number = (start.map_or(1, i64::from) + k as i64).to_string();
                let label = self
                    .shared
                    .borrow()
                    .footnote_ids
                    .get(id)
                    .cloned()
                    .unwrap_or(number);
                self.add_footnote(&label, &text);
            }
            Some(String::new())
        })
    }

    fn span(&mut self, e: &Element, inner: &str) -> Option<String> {
        let classes = classes_of(&e.attributes);
        let has = |cls: &str| classes.iter().any(|c| eq_ignoring_case(c, cls));
        if has("footnote-reference") {
            self.references += 1;
            return Some(self.marker(&format!(
                "[^{}]",
                footnote_label(&e.attributes, self.references)
            )));
        }
        if has("math-tex") {
            let (tex, display) = math_source(&plain_text(inner));
            if tex.is_empty() {
                return Some(String::new());
            }
            return Some(if display {
                self.block(&display_math(&tex))
            } else {
                self.marker(&inline_math(&tex))
            });
        }
        if has("tn-icon") {
            return Some(String::new());
        }
        if has("link-mention") {
            return Some(preview_link(&e.attributes, inner));
        }
        None
    }

    fn sections(&mut self, html: &str) -> String {
        transform_elements(html, "section", &mut |e, inner| self.section_fn(e, inner))
    }

    fn section_fn(&mut self, e: &Element, inner: &str) -> Option<String> {
        if has_class(&e.attributes, "include-note") {
            let id = html_attribute(&e.attributes, "data-note-id")
                .unwrap_or_default()
                .trim()
                .to_owned();
            let embed = match &self.resolver.include {
                Some(f) if !id.is_empty() => f(&id),
                _ => String::new(),
            };
            return Some(if embed.is_empty() {
                String::new()
            } else {
                format!("<p>{}</p>", self.marker(&embed))
            });
        }
        if has_class(&e.attributes, "link-embed") {
            return Some(format!("<p>{}</p>", preview_link(&e.attributes, inner)));
        }
        Some(self.nested_div(inner, "section", &mut |this, e, i| this.section_fn(e, i)))
    }

    /// A `<div>` with `inner`, its elements `name` replaced by `f` (left as they are when nested
    /// too deeply).
    fn nested_div(
        &mut self,
        inner: &str,
        name: &str,
        f: &mut dyn FnMut(&mut Prepass, &Element, &str) -> Option<String>,
    ) -> String {
        let mut body = inner.to_owned();
        if self.depth() < MAX_DEPTH {
            self.element_depth += 1;
            body = transform_elements(&body, name, &mut |e, i| f(self, e, i));
            self.element_depth -= 1;
        }
        format!("<div>{body}</div>")
    }

    /// Admonitions (`<aside class="admonition tip">`) → `> [!tip]`, collapsible blocks
    /// (`<details><summary>S</summary>…`) → `> [!note]- S` (`+` when open).
    fn callouts(&mut self, html: &str) -> String {
        let after_aside =
            transform_elements(html, "aside", &mut |e, inner| self.aside_fn(e, inner));
        transform_elements(&after_aside, "details", &mut |e, inner| {
            let mut summary = String::new();
            let mut body = inner.to_owned();
            if let Some(s) = first_element(inner, "summary", "") {
                summary = plain_text(&inner[s.content_start..s.content_end]);
                body = format!("{}{}", &inner[..s.start], &inner[s.end..]);
            }
            let mut header = if html_attribute(&e.attributes, "open").is_some() {
                "[!note]+".to_owned()
            } else {
                "[!note]-".to_owned()
            };
            if !summary.is_empty() {
                header.push(' ');
                header.push_str(&escape_markdown_text(&summary, false, false));
            }
            Some(self.callout(&header, &body))
        })
    }

    fn aside_fn(&mut self, e: &Element, inner: &str) -> Option<String> {
        let classes = classes_of(&e.attributes);
        if !classes.iter().any(|c| eq_ignoring_case(c, "admonition")) {
            return Some(self.nested_div(inner, "aside", &mut |this, e, i| this.aside_fn(e, i)));
        }
        // The type: the first class besides "admonition".
        let kind = classes
            .iter()
            .find(|c| !eq_ignoring_case(c, "admonition"))
            .map_or_else(|| "note".to_owned(), |c| to_lower(c));
        Some(self.callout(&format!("[!{kind}]"), inner))
    }

    /// Markdown lines `prefix + line` of converted HTML (`> ` quotes; blank lines `>`).
    fn quoted(&mut self, first_line: &str, body_html: &str) -> String {
        let mut lines: Vec<String> = Vec::new();
        if !first_line.is_empty() {
            lines.push(format!("> {first_line}"));
        }
        let body = self.nested(body_html);
        if !body.is_empty() {
            for l in body.split('\n') {
                lines.push(if l.is_empty() {
                    ">".to_owned()
                } else {
                    format!("> {l}")
                });
            }
        }
        lines.join("\n")
    }

    /// A callout written as Markdown of its own (its content converted separately, so callouts
    /// next to quotes stay separate blocks and callouts may nest).
    fn callout(&mut self, header: &str, body_html: &str) -> String {
        let q = self.quoted(header, body_html);
        self.block(&q)
    }

    /// Quotes as Markdown of their own: the converter merges quotes next to each other and moves a
    /// quote out of a list item. Quotes in tables stay as they are (a cell holds one line).
    fn blockquotes(&mut self, html: &str) -> String {
        if !contains_ci(html, "<blockquote") {
            return html.to_owned();
        }
        let tables = outermost_elements(html, "table");
        transform_elements(html, "blockquote", &mut |e, inner| {
            if inside_any(&tables, e.start) {
                return None;
            }
            let markdown = self.quoted("", inner);
            Some(if markdown.is_empty() {
                String::new()
            } else {
                self.block(&markdown)
            })
        })
    }

    /// To-do items without text (the empty checkbox of a day template) are left out.
    fn drop_empty_tasks(&self, html: &str) -> String {
        if !contains_ci(html, "<input") {
            return html.to_owned();
        }
        let mut out = String::new();
        let mut last = 0;
        for item in elements_of(html, "li", false) {
            if item.start < last || !item.closed {
                continue;
            }
            let content = &html[item.content_start..item.content_end];
            if !contains_ci(content, "<input")
                || !contains_ci(content, "checkbox")
                || contains_ci(content, "<img")
                || contains_ci(content, "<ul")
                || contains_ci(content, "<ol")
                || !plain_text(content).is_empty()
            {
                continue;
            }
            out.push_str(&html[last..item.start]);
            last = item.end;
        }
        if last == 0 {
            return html.to_owned();
        }
        out.push_str(&html[last..]);
        out
    }

    /// To-do items in progress / cancelled (`<li data-trilium-task-state="doing">`): their
    /// checkbox becomes `[/]` / `[-]` (done, open and other states keep the checkbox: `[x]`,
    /// `[ ]`).
    fn task_states(&self, html: &str) -> String {
        static ITEM: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)<li\b"));
        let mut out = String::new();
        let mut last = 0;
        for m in ITEM.find_iter(html).flatten() {
            if m.start() < last {
                continue;
            }
            let Some(gt) = start_tag_end(html, m.end()) else {
                break;
            };
            let attrs = &html[m.end()..gt];
            let state = to_lower(
                html_attribute(attrs, "data-trilium-task-state")
                    .unwrap_or_default()
                    .trim(),
            );
            let symbol = match state.as_str() {
                "doing" => "/",
                "cancelled" => "-",
                _ => continue,
            };
            // The item's own checkbox: right after the start tag, before any nested list or item.
            let Some((input, closing)) = find_tag(html, "input", gt, gt + 2000) else {
                continue;
            };
            if closing {
                continue;
            }
            let before = |tag: &str| find_tag(html, tag, gt, input).is_some();
            if before("li") || before("ul") || before("ol") {
                continue;
            }
            let Some(input_end) = start_tag_end(html, input + 6) else {
                continue;
            };
            out.push_str(&html[last..input]);
            out.push_str(&self.marker(&format!("[{symbol}] ")));
            last = input_end + 1;
        }
        if last == 0 {
            return html.to_owned();
        }
        out.push_str(&html[last..]);
        out
    }

    /// Lists the converter cannot keep: an item holding blocks besides its text (code, images,
    /// quotes, more paragraphs …) — they would leave the list —, or a list right after another one
    /// of the same kind (Markdown would merge them; it gets the other marker, `*` / `1)`). Such a
    /// list is written as Markdown of its own. Lists in tables stay as they are.
    fn lists(&mut self, html: &str) -> String {
        if !contains_ci(html, "<ul") && !contains_ci(html, "<ol") {
            return html.to_owned();
        }
        let mut all: Vec<(Element, bool)> = Vec::new();
        for e in outermost_elements(html, "ul") {
            all.push((e, false));
        }
        for e in outermost_elements(html, "ol") {
            all.push((e, true));
        }
        all.sort_by_key(|(e, _)| e.start);
        let tables = outermost_elements(html, "table");
        let mut out = String::new();
        let mut last = 0;
        let mut covered = 0;
        let mut previous_end: Option<usize> = None;
        let mut previous_ordered = false;
        let mut previous_alternate = false;
        for (e, ordered) in &all {
            if e.start < covered {
                continue; // a list in a list
            }
            covered = e.end;
            if inside_any(&tables, e.start) {
                previous_end = None;
                continue;
            }
            let adjacent = previous_end.is_some_and(|p| {
                *ordered == previous_ordered
                    && !html[p..e.start].contains('<')
                    && plain_text(&html[p..e.start]).is_empty()
            });
            let alternate = adjacent && !previous_alternate;
            previous_end = Some(e.end);
            previous_ordered = *ordered;
            previous_alternate = alternate;
            let inner = &html[e.content_start..e.content_end];
            if !alternate && !list_needs_own_conversion(inner, 0) {
                continue;
            }
            out.push_str(&html[last..e.start]);
            let lines = self.list_markdown(inner, *ordered, list_start(e), 0, alternate);
            if !lines.is_empty() {
                out.push_str(&self.block(&lines.join("\n")));
            }
            last = e.end;
        }
        if last == 0 {
            return html.to_owned();
        }
        out.push_str(&html[last..]);
        out
    }

    /// Markdown lines of a list (`inner`: the HTML inside `<ul>` / `<ol>`) at nesting `level`:
    /// every item's first block on the marker line, its other blocks below it (a blank line before
    /// each), indented past the marker; nested lists indented by a tab per level.
    fn list_markdown(
        &mut self,
        inner: &str,
        ordered: bool,
        start: i32,
        level: usize,
        alternate: bool,
    ) -> Vec<String> {
        fn add_block(
            item_lines: &mut Vec<String>,
            indent: &str,
            marker: &str,
            continuation: &str,
            markdown: &str,
        ) {
            if markdown.trim().is_empty() {
                return;
            }
            let md_lines: Vec<&str> = markdown.split('\n').collect();
            let mut k = 0;
            if item_lines.is_empty() {
                item_lines.push(format!("{indent}{marker}{}", md_lines[0]));
                k = 1;
            } else {
                item_lines.push(String::new());
            }
            for l in &md_lines[k..] {
                item_lines.push(if l.is_empty() {
                    String::new()
                } else {
                    format!("{continuation}{l}")
                });
            }
        }
        let mut lines: Vec<String> = Vec::new();
        let indent = "\t".repeat(level);
        let mut number = i64::from(start);
        for item in outermost_elements(inner, "li") {
            let mut content = inner[item.content_start..item.content_end].to_owned();
            let checkbox = take_checkbox(&mut content);
            let mut marker = if ordered && checkbox.is_none() {
                format!("{number}{}", if alternate { ") " } else { ". " })
            } else if alternate {
                "* ".to_owned()
            } else {
                "- ".to_owned()
            };
            // Continuation lines are indented past the list marker (a checkbox is content).
            let continuation = format!("{indent}{}", " ".repeat(marker.chars().count()));
            if let Some(checked) = checkbox {
                marker.push_str(if checked { "[x] " } else { "[ ] " });
            }
            let mut item_lines: Vec<String> = Vec::new();
            match top_level_elements(&content) {
                None => {
                    let md = self.nested(&content);
                    add_block(&mut item_lines, &indent, &marker, &continuation, &md);
                }
                Some(children) => {
                    // Inline content not converted yet.
                    let mut run_start = 0;
                    for c in &children {
                        let is_list = c.name == "ul" || c.name == "ol";
                        if !is_list && !is_block_element(&c.name) {
                            continue; // inline: part of the run
                        }
                        let run = &content[run_start..c.start];
                        if !run.trim().is_empty() {
                            let md = self.nested(run);
                            add_block(&mut item_lines, &indent, &marker, &continuation, &md);
                        }
                        if is_list {
                            let list = &content[c.start..c.end];
                            if item_lines.is_empty() {
                                item_lines.push(format!("{indent}{}", marker.trim()));
                            }
                            if self.depth() + 1 >= MAX_DEPTH {
                                // Pathological nesting: converted plainly.
                                let converted = self.nested(list);
                                for l in converted.split('\n') {
                                    item_lines.push(if l.is_empty() {
                                        String::new()
                                    } else {
                                        format!("{continuation}{l}")
                                    });
                                }
                            } else if let Some(e) = first_element(list, &c.name, "") {
                                self.element_depth += 1;
                                let sub = self.list_markdown(
                                    &list[e.content_start..e.content_end],
                                    c.name == "ol",
                                    list_start(&e),
                                    level + 1,
                                    false,
                                );
                                self.element_depth -= 1;
                                item_lines.extend(sub);
                            }
                        } else {
                            let md = self.nested(&content[c.start..c.end]);
                            add_block(&mut item_lines, &indent, &marker, &continuation, &md);
                        }
                        run_start = c.end;
                    }
                    let run = &content[run_start..];
                    if !run.trim().is_empty() {
                        let md = self.nested(run);
                        add_block(&mut item_lines, &indent, &marker, &continuation, &md);
                    }
                }
            }
            if item_lines.is_empty() {
                continue; // an empty item
            }
            lines.extend(item_lines);
            number += 1;
        }
        lines
    }
}

/// A link preview (opengraph card, mention) as an ordinary link to its URL.
fn preview_link(attrs: &str, inner: &str) -> String {
    let url = html_attribute(attrs, "data-url").unwrap_or_default();
    let url = url.trim();
    let mut title = simplified(&html_attribute(attrs, "data-title").unwrap_or_default());
    if title.is_empty() {
        title = plain_text(inner);
    }
    if url.is_empty() {
        return brulion_qt::to_html_escaped(&title).into_owned();
    }
    if title.is_empty() {
        title = url.to_owned();
    }
    format!(
        "<a href=\"{}\">{}</a>",
        brulion_qt::to_html_escaped(url),
        brulion_qt::to_html_escaped(&title)
    )
}

fn list_start(list: &Element) -> i32 {
    match brulion_qt::string_to_i32(
        html_attribute(&list.attributes, "start")
            .unwrap_or_default()
            .trim(),
    ) {
        Some(start) if (0..1_000_000_000).contains(&start) => start,
        _ => 1,
    }
}

/// Has the list `inner` (or a list nested in it) an item [`item_needs_own_conversion`]? Each level
/// reads only its own items: linear per level, however the items nest.
fn list_needs_own_conversion(inner: &str, level: usize) -> bool {
    for item in outermost_elements(inner, "li") {
        let content = &inner[item.content_start..item.content_end];
        let Some(children) = top_level_elements(content) else {
            continue;
        };
        if item_needs_own_conversion(content, &children) {
            return true;
        }
        if level + 1 >= MAX_HTML_DEPTH {
            continue;
        }
        for c in &children {
            if c.name != "ul" && c.name != "ol" {
                continue;
            }
            let list = &content[c.start..c.end];
            if let Some(e) = first_element(list, &c.name, "")
                && list_needs_own_conversion(&list[e.content_start..e.content_end], level + 1)
            {
                return true;
            }
        }
    }
    false
}

/// The checkbox of a to-do item (`<label><input type="checkbox" checked>…`), removed from
/// `content`: checked or not; `None` when the item has none before its text.
fn take_checkbox(content: &mut String) -> Option<bool> {
    let (input, closing) = find_tag(content, "input", 0, 4000)?;
    if closing {
        return None;
    }
    let before = &content[..input];
    if !plain_text(before).is_empty()
        || contains_ci(before, "<img")
        || contains_ci(before, "<ul")
        || contains_ci(before, "<ol")
    {
        return None;
    }
    let gt = start_tag_end(content, input + 6)?;
    let attrs = &content[input + 6..gt];
    if !eq_ignoring_case(
        &html_attribute(attrs, "type").unwrap_or_default(),
        "checkbox",
    ) {
        return None;
    }
    let checked = html_attribute(attrs, "checked").is_some();
    content.replace_range(input..gt + 1, "");
    Some(checked)
}

// --- Markdown export ---------------------------------------------------------------------------

/// HTML that Turndown leaves inline in a line (reference links, images, `<sub>`, spans, …).
fn is_inline_tag(name: &str) -> bool {
    matches!(
        name,
        "a" | "img"
            | "span"
            | "sup"
            | "sub"
            | "kbd"
            | "u"
            | "mark"
            | "br"
            | "small"
            | "abbr"
            | "cite"
            | "q"
            | "s"
            | "del"
            | "ins"
            | "em"
            | "strong"
            | "i"
            | "b"
            | "big"
            | "time"
            | "var"
            | "samp"
    )
}

/// HTML that Turndown leaves as a block (figures, include-note boxes, `<details>`, tables).
fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "figure"
            | "section"
            | "details"
            | "table"
            | "aside"
            | "div"
            | "ul"
            | "ol"
            | "blockquote"
            | "p"
            | "dl"
            | "figcaption"
    )
}

/// Tag name right after `<` at `pos` (lower case), empty when none.
fn tag_name_at(text: &str, pos: usize) -> String {
    let rest = &text[pos + 1..];
    let end = rest
        .char_indices()
        .find(|&(_, c)| !(is_letter_or_number(c) || c == '-'))
        .map_or(rest.len(), |(i, _)| i);
    to_lower(&rest[..end])
}

fn escaped_at(text: &str, pos: usize) -> bool {
    !text.as_bytes()[..pos]
        .iter()
        .rev()
        .take_while(|&&b| b == b'\\')
        .count()
        .is_multiple_of(2)
}

/// `s` cut at most `max` bytes, on a character boundary.
fn window(s: &str, from: usize, max: usize) -> &str {
    let mut end = (from + max).min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[from..end]
}

/// Markdown of a piece of HTML within a line (one line).
fn inline_html(html: &str, resolver: &Resolver) -> String {
    html_note_to_markdown(html, resolver)
        .replace('\n', " ")
        .trim()
        .to_owned()
}

/// Markdown of an `<img>` element through `resolver`.
fn image_markdown(img: &Element, resolver: &Resolver) -> String {
    let Some(f) = &resolver.image else {
        return String::new();
    };
    f(
        html_attribute(&img.attributes, "src")
            .unwrap_or_default()
            .trim(),
        html_attribute(&img.attributes, "alt")
            .unwrap_or_default()
            .trim(),
    )
}

/// The islands Turndown leaves most often, when they hold plain text only: written directly.
/// `None`: needs the full conversion.
fn simple_inline(name: &str, e: &Element, line: &str, resolver: &Resolver) -> Option<String> {
    if name == "img" {
        // A void element: no content.
        return Some(image_markdown(e, resolver));
    }
    let inner = &line[e.content_start..e.content_end];
    if inner.contains('<') {
        return None;
    }
    let text = simplified(&decode_html_entities(inner).replace('\u{A0}', " "));
    if name == "a" {
        let href = html_attribute(&e.attributes, "href")?;
        let link = resolver.link.as_ref()?;
        // (An external link: the full conversion writes it.)
        return link(
            &href,
            &escape_markdown_text(&text, false, true),
            has_class(&e.attributes, "reference-link"),
        );
    }
    if name == "kbd" || name == "samp" {
        return Some(if text.is_empty() {
            String::new()
        } else {
            code_span(&text)
        });
    }
    if name == "span" {
        if has_class(&e.attributes, "tn-icon") {
            return Some(String::new());
        }
        if contains_ci(&e.attributes, "background") || e.attributes.contains("class") {
            return None; // a highlight, a Trilium widget
        }
        return Some(escape_markdown_text(&text, false, true));
    }
    // Brackets escaped: `[<sup>[1]</sup>](…)` must not become a wiki link `[[1]]`.
    if matches!(
        name,
        "sub" | "sup" | "u" | "small" | "big" | "abbr" | "cite" | "time" | "var" | "ins"
    ) {
        return Some(escape_markdown_text(&text, false, true));
    }
    None
}

/// A figure inside a line (a table row of the Markdown export): its image and caption. `None`:
/// anything else in it (the full conversion writes it).
fn figure_inline(e: &Element, line: &str, resolver: &Resolver) -> Option<String> {
    let mut inner = line[e.content_start..e.content_end].to_owned();
    let mut caption = String::new();
    if let Some(c) = first_element(&inner, "figcaption", "") {
        caption = plain_text(&inner[c.content_start..c.content_end]);
        inner = format!("{}{}", &inner[..c.start], &inner[c.end..]);
    }
    let images = elements_of(&inner, "img", true);
    if images.len() != 1 {
        return None;
    }
    let img = &images[0];
    if !plain_text(&inner[..img.start]).is_empty() || !plain_text(&inner[img.end..]).is_empty() {
        return None;
    }
    let mut md = image_markdown(img, resolver);
    if !caption.is_empty() {
        if !md.is_empty() {
            md.push(' ');
        }
        md.push_str(&escape_markdown_text(&caption, false, false));
    }
    Some(md)
}

/// A text segment of a Markdown line with `<` that would start HTML escaped (old exports wrote `<`
/// of the text unescaped; Brulion shows raw HTML as text anyway). Autolinks stay.
fn escape_angles(text: &str, masked: &str) -> String {
    static AUTOLINK: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"^<(?:[A-Za-z][A-Za-z0-9+.-]{1,31}:[^ \t\n\x0B\x0C\r<>]*|[^ \t\n\x0B\x0C\r<>@]+@[^ \t\n\x0B\x0C\r<>@]+)>",
        )
    });
    let mut out = String::with_capacity(text.len() + 4);
    for (i, c) in text.char_indices() {
        if c == '<'
            && masked.as_bytes().get(i) == Some(&b'<')
            && let Some(next) = text[i + 1..].chars().next()
        {
            // A short window: the whole subject is checked on every match.
            if (brulion_util::unicode::is_letter(next) || matches!(next, '/' | '!' | '?'))
                && !escaped_at(text, i)
                && !AUTOLINK.is_match(window(text, i, 2048)).unwrap_or(false)
            {
                out.push('\\');
            }
        }
        out.push(c);
    }
    out
}

/// One line of the Markdown export (outside code blocks): HTML islands converted (at most `budget`
/// more), math as code.
fn convert_line(line: &str, resolver: &Resolver, budget: &mut i32) -> String {
    static FOOTNOTE_REF: LazyLock<Regex> = LazyLock::new(|| {
        re(&format!(
            "(?i)^<sup>{WS}*<a{WS}+href=\"#fn([^\"]*)\"{WS}*>{WS}*\\[([0-9]{{1,6}})\\]{WS}*</a>{WS}*</sup>"
        ))
    });
    let masked = mask_code_and_math(line);
    if line.len() > MAX_ISLAND_LINE || !masked.contains('<') {
        return escape_angles(line, &masked);
    }
    // Per tag name, found once per line (in `masked`: no "<b" of inline code taken for a tag).
    let mut elements: HashMap<String, Vec<Element>> = HashMap::new();
    let mut out = String::new();
    let mut last = 0;
    let mut next = masked.find('<');
    while let Some(i) = next {
        next = masked[i + 1..].find('<').map(|p| i + 1 + p);
        if i < last || escaped_at(line, i) {
            continue;
        }
        if let Ok(Some(m)) = FOOTNOTE_REF.captures(window(line, i, 512)) {
            out.push_str(&escape_angles(&line[last..i], &masked[last..i]));
            out.push_str(&format!("[^{}]", &m[2]));
            last = i + m.get(0).map_or(0, |w| w.end());
            next = masked[last..].find('<').map(|p| last + p);
            continue;
        }
        let name = tag_name_at(line, i);
        let figure = name == "figure" || name == "figcaption";
        if !figure && !is_inline_tag(&name) {
            continue;
        }
        let list = elements
            .entry(name.clone())
            .or_insert_with(|| elements_of(&masked, &name, name == "img" || name == "br"));
        let at = list.partition_point(|e| e.start < i);
        let Some(e) = list.get(at).filter(|e| e.start == i && e.closed).cloned() else {
            continue;
        };
        let simple = if figure {
            figure_inline(&e, line, resolver)
        } else {
            simple_inline(&name, &e, line, resolver)
        };
        if simple.is_none() {
            if *budget <= 0 {
                continue; // stays as (escaped) text
            }
            *budget -= 1;
        }
        out.push_str(&escape_angles(&line[last..i], &masked[last..i]));
        let md = simple.unwrap_or_else(|| inline_html(&line[i..e.end], resolver));
        out.push_str(&md);
        last = e.end;
        // A dropped element (an icon) leaves no double space.
        if md.is_empty() && out.ends_with(' ') && line[last..].starts_with(' ') {
            last += 1;
        }
        next = masked[last..].find('<').map(|p| last + p);
    }
    out.push_str(&escape_angles(&line[last..], &masked[last..]));
    out
}

/// Text with Markdown's backslash escapes removed: 0.6x's Turndown escaped the TeX of math
/// (`\\int\_0` → `\int_0`).
fn unescape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(&n) = chars.peek()
        {
            let u = n as u32;
            if (0x21..=0x2F).contains(&u)
                || (0x3A..=0x40).contains(&u)
                || (0x5B..=0x60).contains(&u)
                || (0x7B..=0x7E).contains(&u)
            {
                out.push(n);
                chars.next();
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Inline math of the Markdown export → a formula: `$…$` and `$$…$$` (0.10x, the TeX as written),
/// `\\(…\\)` and `\\\[…\\\]` (0.6x: the TeX escaped by Turndown). A `$` before a digit does not
/// close math ("$5 i $10"). TeX that Markdown would break stays a code span.
fn convert_inline_math(line: &str) -> String {
    static MATH: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?<![\\$A-Za-z0-9_])\$\$([^$\n]+?)\$\$(?![$0-9])|(?<![\\$A-Za-z0-9_])\$(?=[^ \t\n\x0B\x0C\r$])([^$\n]*?[^ \t\n\x0B\x0C\r$\\])\$(?![$0-9])|\\\\\((.+?)\\\\\)|\\\\\\?\[(.+?)\\\\\\?\]",
        )
    });
    if !line.contains('$') && !line.contains("\\\\") {
        return line.to_owned();
    }
    let masked = brulion_markdown::lines::mask_inline_code(line);
    replace_matches(line, &masked, &MATH, &mut |m| {
        let group = |i: usize| m.get(i).map_or("", |g| g.as_str());
        if !group(1).is_empty() {
            return inline_display_math(group(1).trim());
        }
        if !group(2).is_empty() {
            return inline_math(group(2));
        }
        if !group(3).is_empty() {
            return inline_math(unescape_markdown(group(3)).trim());
        }
        inline_display_math(unescape_markdown(group(4)).trim())
    })
}

/// A line holding only display math — `$$…$$` (several: one block each) or 0.6x's `\\\[…\\\]`
/// (escaped TeX) — after quote markers: the prefix and the TeX of each block; `None` for any
/// other line. Linear (no backtracking over the segments).
fn display_math_line(line: &str) -> Option<(String, Vec<String>)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'>') {
        i += 1;
    }
    let prefix = line[..i].to_owned();
    let mut blocks: Vec<String> = Vec::new();
    loop {
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let rest = &line[i..];
        if rest.starts_with("$$") {
            let end = line[i + 2..].find("$$").map(|p| i + 2 + p)?;
            let tex = line[i + 2..end].trim();
            if tex.is_empty() || tex.contains('$') {
                return None;
            }
            blocks.push(tex.to_owned());
            i = end + 2;
            continue;
        }
        if rest.starts_with("\\\\[") || rest.starts_with("\\\\\\[") {
            let open = if rest.starts_with("\\\\[") { 3 } else { 4 };
            let mut end = line[i + open..].find("\\\\\\]").map(|p| i + open + p);
            let mut close_length = 4;
            let short_end = line[i + open..].find("\\\\]").map(|p| i + open + p);
            if let Some(s) = short_end
                && end.is_none_or(|e| s < e)
            {
                end = Some(s);
                close_length = 3;
            }
            let end = end?;
            let tex = unescape_markdown(&line[i + open..end]).trim().to_owned();
            if tex.is_empty() {
                return None;
            }
            blocks.push(tex);
            i = end + close_length;
            continue;
        }
        return None;
    }
    if blocks.is_empty() {
        return None;
    }
    Some((prefix, blocks))
}

/// Strikethrough with single tildes (old exports: `~text~`) → `~~text~~`.
fn convert_strike(line: &str) -> String {
    static STRIKE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?<![~\\A-Za-z0-9_])~(?=[^ \t\n\x0B\x0C\r~])([^~\n]*?[^ \t\n\x0B\x0C\r~\\])~(?![~A-Za-z0-9_])",
        )
    });
    if !line.contains('~') {
        return line.to_owned();
    }
    replace_matches(line, &mask_code_and_math(line), &STRIKE, &mut |m| {
        format!("~~{}~~", m.get(1).map_or("", |g| g.as_str()))
    })
}

/// Callout types lower-cased (`> [!TIP]` → `> [!tip]`), task states the dialect lacks (`[?]`
/// maybe, custom symbols) → `[ ]`.
fn convert_markers(line: &str) -> String {
    static CALLOUT: LazyLock<Regex> =
        LazyLock::new(|| re(r"^((?:[ \t]*>)+[ \t]*)\[!([A-Za-z]+)\]"));
    static TASK: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"^([ \t]*(?:>[ \t]*)*(?:[-*+]|[0-9]{1,9}[.)])[ \t]+)\[([^\]\n])\](?=[ \t\n\x0B\x0C\r]|$)",
        )
    });
    if let Ok(Some(m)) = CALLOUT.captures(line) {
        let end = m.get(0).map_or(0, |w| w.end());
        return format!("{}[!{}]{}", &m[1], to_lower(&m[2]), &line[end..]);
    }
    if let Ok(Some(m)) = TASK.captures(line) {
        const KNOWN: &str = " xX/->";
        if !KNOWN.contains(&m[2]) {
            let end = m.get(0).map_or(0, |w| w.end());
            return format!("{}[ ]{}", &m[1], &line[end..]);
        }
    }
    line.to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fence {
    ch: char,
    length: usize,
}

/// A fence opening (or closing) line: prefix (quotes, list marker), fence and info string.
struct FenceLine {
    prefix: String,
    fence: Fence,
    info: String,
    rest: String,
}

fn fence_line(line: &str) -> Option<FenceLine> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"^([ \t]*(?:>[ \t]*)*(?:(?:[-*+]|[0-9]{1,9}[.)])[ \t]+)?)(`{3,}|~{3,})[ \t]*([^` \t\n\x0B\x0C\r]*)(.*)$",
        )
    });
    let m = RE.captures(line).ok().flatten()?;
    Some(FenceLine {
        prefix: m[1].to_owned(),
        fence: Fence {
            ch: m[2].chars().next()?,
            length: m[2].len(),
        },
        info: m[3].to_owned(),
        rest: m[4].to_owned(),
    })
}

/// Does `line` close the fenced code that `fence` opened?
fn closes_fence(line: &str, fence: &Fence) -> bool {
    fence_line(line).is_some_and(|f| {
        f.fence.ch == fence.ch
            && f.fence.length >= fence.length
            && f.info.is_empty()
            && f.rest.trim().is_empty()
    })
}

/// The number of spaces and tabs `line` starts with.
fn indent_of(line: &str) -> usize {
    line.bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count()
}

/// Footnote references of notes Trilium imported from Markdown, as its Markdown export writes
/// them (`[<sup>[1]</sup>](#fn…)`) → `[^1]`.
fn convert_footnote_refs(line: &str) -> String {
    static REF: LazyLock<Regex> = LazyLock::new(|| {
        re(r"(?i)\[<sup>\[([0-9]{1,6})\]</sup>\]\(#fn(?!ref)[^) \t\n\x0B\x0C\r]*\)")
    });
    if !line.contains("](#fn") {
        return line.to_owned();
    }
    replace_matches(line, &mask_code_and_math(line), &REF, &mut |m| {
        format!("[^{}]", m.get(1).map_or("", |g| g.as_str()))
    })
}

/// A text line of the Markdown export (outside code blocks): footnote references, math (first, so
/// its TeX is code), HTML islands (at most `budget` more), single-tilde strikethrough.
fn convert_text(line: &str, resolver: &Resolver, budget: &mut i32) -> String {
    convert_strike(&convert_line(
        &convert_inline_math(&convert_footnote_refs(line)),
        resolver,
        budget,
    ))
}

/// Ordered lists that follow each other with only blank lines between them (Turndown writes two
/// lists like one loose list): the later one gets the other delimiter (`5)`), so they stay apart.
/// A list is new when its first number does not continue the previous item's.
fn separate_ordered_lists(mut lines: Vec<String>) -> Vec<String> {
    static ITEM: LazyLock<Regex> = LazyLock::new(|| re(r"^([ \t]*)([0-9]{1,9})([.)])(?=[ \t]|$)"));
    struct Last {
        indent: usize,
        number: i64,
        /// The delimiter the list is written with.
        written: char,
        original: char,
    }
    let mut last: Option<Last> = None;
    let mut blank = false;
    let mut fence: Option<Fence> = None;
    for line in &mut lines {
        if let Some(f) = &fence {
            if closes_fence(line, f) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = fence_line(line) {
            fence = Some(f.fence);
            if last.as_ref().is_some_and(|l| indent_of(line) <= l.indent) {
                last = None;
            }
            continue;
        }
        if line.trim().is_empty() {
            blank = true;
            continue;
        }
        let Some((indent, number, delimiter, delim_at)) =
            ITEM.captures(line.as_str()).ok().flatten().map(|m| {
                (
                    m.get(1).map_or(0, |g| g.as_str().len()),
                    m.get(2)
                        .and_then(|g| g.as_str().parse::<i64>().ok())
                        .unwrap_or(0),
                    m.get(3)
                        .and_then(|g| g.as_str().chars().next())
                        .unwrap_or('.'),
                    m.get(3).map_or(0, |g| g.start()),
                )
            })
        else {
            // Text at the list's indentation (or left of it) ends the list; indented text belongs
            // to an item.
            if last.as_ref().is_some_and(|l| indent_of(line) <= l.indent) {
                last = None;
            }
            blank = false;
            continue;
        };
        if last.as_ref().is_some_and(|l| indent > l.indent) {
            blank = false; // a nested item
            continue;
        }
        let mut written = delimiter;
        if let Some(l) = &last
            && indent == l.indent
        {
            let new_list = (blank && number != l.number + 1) || delimiter != l.original;
            written = if new_list {
                if l.written == '.' { ')' } else { '.' }
            } else {
                l.written
            };
        }
        if written != delimiter {
            line.replace_range(delim_at..delim_at + 1, &written.to_string());
        }
        last = Some(Last {
            indent,
            number,
            written,
            original: delimiter,
        });
        blank = false;
    }
    lines
}

/// Is `text` at `pos` the body of a tag (`#tag`, `#[[tag]]`): tag characters with a non-digit?
fn tag_body_at(text: &str, pos: usize) -> bool {
    if text[pos..].starts_with("[[") {
        return true;
    }
    let mut non_digit = false;
    let mut k = pos;
    for c in text[pos..].chars() {
        if !(is_letter_or_number(c)
            || brulion_util::unicode::is_mark(c)
            || matches!(c, '_' | '-' | '/'))
        {
            break;
        }
        if !brulion_util::unicode::is_digit(c) {
            non_digit = true;
        }
        k += c.len_utf8();
    }
    k > pos && non_digit
}

/// `#` before a tag-like word escaped (`\#archived`): Trilium has no inline tags, so "#node.js", a
/// colour "#a13d5f" or "#archived" in the text are no tags in Brulion either. Code, wiki links and
/// link destinations are left alone.
fn escape_hashtags(markdown: &str) -> String {
    if !markdown.contains('#') {
        return markdown.to_owned();
    }
    map_lines_outside_code(markdown, &|line: &str, masked: &str| -> String {
        if !masked.contains('#') {
            return line.to_owned();
        }
        let plain = mask_code_and_math(line);
        let pb = plain.as_bytes();
        let mut out = String::new();
        let mut last = 0;
        let mut changed = false;
        let mut wiki = false;
        let mut i = 0;
        while i < pb.len() {
            let c = pb[i];
            if c == b'[' && pb.get(i + 1) == Some(&b'[') {
                wiki = true;
                i += 2;
                continue;
            }
            if c == b']' && pb.get(i + 1) == Some(&b']') {
                wiki = false;
                i += 2;
                continue;
            }
            if c != b'#' || wiki {
                i += 1;
                continue;
            }
            let prev = line[..i].chars().next_back();
            if prev.is_some_and(|p| !is_space(p) && p != '(') {
                i += 1;
                continue;
            }
            if prev == Some('(') && line[..i - 1].ends_with(']') {
                i += 1;
                continue; // a link destination `](#…)`
            }
            if !tag_body_at(line, i + 1) {
                i += 1;
                continue;
            }
            out.push_str(&line[last..i]);
            out.push('\\');
            last = i;
            changed = true;
            i += 1;
        }
        if !changed {
            return line.to_owned();
        }
        out.push_str(&line[last..]);
        out
    })
}

/// `line` with each of the importer's formulas as a code span with its LaTeX source (the output
/// before Brulion had formulas), the formula marks removed.
fn formulas_as_code(line: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    while let Some(open) = line[last..].find(FORMULA_OPEN).map(|p| last + p) {
        let Some(close) = line[open..].find(FORMULA_CLOSE).map(|p| open + p) else {
            break;
        };
        out.push_str(&line[last..open]);
        out.push_str(&code_span(&line[open + FORMULA_OPEN.len_utf8()..close]));
        last = close + FORMULA_CLOSE.len_utf8();
    }
    out.push_str(&line[last..]);
    out
}

/// The importer's formulas in lines [from, to) of a paragraph (lines without a blank one between
/// them) checked as the editor reads them: each must be exactly one formula of the paragraph's
/// text (`find_math_spans` with code masked, SYNTAX §11). `html_to_markdown` has escaped the
/// dollars of the text that would pair with them ("Cena $5,$x$" → "Cena \$5,$x$"); a letter or
/// digit right after one ("$x$2") still pairs the delimiters differently: then the formulas of
/// that line become code spans. Bounded: after two such rounds all of them do.
fn check_formulas(lines: &mut [String], from: usize, to: usize) {
    for round in 0.. {
        let mut text = String::new();
        // (from, to, line)
        let mut formulas: Vec<(usize, usize, usize)> = Vec::new();
        for (offset, line) in lines[from..to].iter().enumerate() {
            let k = from + offset;
            if offset > 0 {
                text.push('\n');
            }
            let mut open: Option<usize> = None;
            for c in line.chars() {
                if c == FORMULA_OPEN {
                    open = Some(text.len());
                } else if c == FORMULA_CLOSE {
                    if let Some(o) = open {
                        formulas.push((o, text.len(), k));
                    }
                    open = None;
                } else {
                    text.push(c);
                }
            }
        }
        if formulas.is_empty() {
            return;
        }
        let spans: HashSet<(usize, usize)> =
            brulion_markdown::find_math_spans(&brulion_markdown::lines::mask_inline_code(&text))
                .iter()
                .map(|s| (s.from, s.to))
                .collect();
        let wrong: HashSet<usize> = formulas
            .iter()
            .filter(|(f, t, _)| round >= 2 || !spans.contains(&(*f, *t)))
            .map(|(_, _, k)| *k)
            .collect();
        if wrong.is_empty() {
            return;
        }
        for k in wrong {
            lines[k] = formulas_as_code(&lines[k]);
        }
    }
}

/// The importer's formulas checked in their paragraphs ([`check_formulas`]), the formula marks
/// removed. Fenced code is left alone.
fn finish_formulas(markdown: &str) -> String {
    let remove_marks = |s: &str| -> String {
        s.chars()
            .filter(|&c| c != FORMULA_OPEN && c != FORMULA_CLOSE)
            .collect()
    };
    if !markdown.contains(FORMULA_OPEN) {
        return remove_marks(markdown);
    }
    let mut lines: Vec<String> = markdown.split('\n').map(str::to_owned).collect();
    let mut fence: Option<Fence> = None;
    // First line of the current paragraph.
    let mut paragraph: Option<usize> = None;
    for k in 0..=lines.len() {
        let mut is_text = false;
        if k < lines.len() {
            let line = &lines[k];
            if let Some(f) = &fence {
                if closes_fence(line, f) {
                    fence = None;
                }
            } else if let Some(f) = fence_line(line) {
                fence = Some(f.fence);
            } else {
                is_text = !line.trim().is_empty();
            }
        }
        if is_text {
            paragraph.get_or_insert(k);
            continue;
        }
        if let Some(p) = paragraph {
            check_formulas(&mut lines, p, k);
        }
        paragraph = None;
    }
    remove_marks(&lines.join("\n"))
}

/// Markdown for a Markdown link (an image when `image`) of the export to `dest` labelled `label`,
/// through `resolver`; `None`: written as it is.
fn resolve_link(resolver: &Resolver, image: bool, dest: &str, label: &str) -> Option<String> {
    if image {
        return resolver
            .image
            .as_ref()
            .map(|f| f(dest, &label.replace('\\', "")));
    }
    resolver.link.as_ref().and_then(|f| f(dest, label, false))
}

/// `markdown` with the links CommonMark does not accept resolved: old exports wrote attachment
/// names with spaces raw (`[lista zakupów.txt](Ogród planbudżet_lista zakupów.txt)`).
fn resolve_loose_links(markdown: &str, resolver: &Resolver) -> String {
    static LOOSE: LazyLock<Regex> = LazyLock::new(|| re(r"(!?)\[([^\]\n]*)\]\(([^()\n]+)\)"));
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z][A-Za-z0-9+.-]{1,31}:"));
    map_lines_outside_code(markdown, &|line: &str, masked: &str| -> String {
        if !masked.contains("](") {
            return line.to_owned();
        }
        let mut result = String::new();
        let mut last = 0;
        for m in LOOSE.captures_iter(masked).flatten() {
            let whole = m.get(0).expect("group 0");
            let (g2, g3) = (m.get(2).expect("group 2"), m.get(3).expect("group 3"));
            let dest = line[g3.start()..g3.end()].trim();
            if SCHEME.is_match(dest).unwrap_or(false) || escaped_at(line, whole.start()) {
                continue;
            }
            let image = m.get(1).is_some_and(|g| !g.as_str().is_empty());
            let Some(md) = resolve_link(resolver, image, dest, &line[g2.start()..g2.end()]) else {
                continue;
            };
            result.push_str(&line[last..whole.start()]);
            result.push_str(&md);
            last = whole.end();
        }
        if last == 0 {
            return line.to_owned();
        }
        result.push_str(&line[last..]);
        result
    })
}

/// Fence language of a code note's MIME type: "text/x-python" → "python",
/// "application/javascript;env=frontend" → "javascript"; "" for plain text.
pub fn language_for_mime(mime: &str) -> String {
    let t = language_tables();
    let m: String = to_lower(mime.trim()).replace(' ', "");
    if let Some(l) = t.by_mime.get(&m) {
        return l.clone();
    }
    let base = m.split(';').next().unwrap_or("");
    if let Some(l) = t.by_mime.get(base) {
        return l.clone();
    }
    language_from_subtype(base.rsplit('/').next().unwrap_or(""))
}

/// Fence language of a CKEditor code-block class suffix or a fence info string of Trilium's
/// Markdown export: "text-x-python" → "python", "csrc" → "c", "text-x-trilium-auto" → "".
pub fn language_for_code_class(cls: &str) -> String {
    let t = language_tables();
    let mut c = to_lower(cls.trim());
    if let Some(l) = t.by_class.get(&c) {
        return l.clone();
    }
    if t.languages.contains(&c) {
        return c;
    }
    if c.starts_with("application-javascript") {
        return "javascript".to_owned();
    }
    for prefix in ["text-x-", "application-x-", "text-", "application-"] {
        if let Some(rest) = c.strip_prefix(prefix) {
            c = rest.to_owned();
            break;
        }
    }
    if let Some(env) = c.find("-env-").filter(|&e| e > 0) {
        c.truncate(env);
    }
    language_from_subtype(&c)
}

/// The content of a text note's page of the HTML export: the inside of `<div class="ck-content">`
/// (else of `<body>`, else everything — a note whose content is a whole HTML document).
pub fn note_body(page: &str) -> String {
    if let Some(content) = first_element(page, "div", "ck-content") {
        return page[content.content_start..content.content_end].to_owned();
    }
    if let Some(body) = first_element(page, "body", "") {
        let inner = &page[body.content_start..body.content_end];
        // The title heading of a page without the content wrapper.
        return transform_elements(inner, "h1", &mut |h, _| {
            html_attribute(&h.attributes, "data-trilium-h1")
                .is_some()
                .then(String::new)
        });
    }
    page.to_owned()
}

/// HTML of a text note ([`note_body`]) in the dialect: to-do items `- [ ]` / `- [x]` / `- [/]`
/// (doing) / `- [-]` (cancelled), empty ones left out, admonitions `> [!tip]`, collapsible blocks
/// `> [!note]- Summary`, every quote a block of its own, footnotes `[^1]` (also those of notes
/// Trilium imported from Markdown) with their definitions at the end, inline math as a formula
/// `$E=mc^2$` (docs/SYNTAX.md §11) — as code `` `$E=mc^2$` `` when the editor would not read
/// exactly that formula in its paragraph (a `$` of the text around it, a digit right after it, TeX
/// with a backtick) — and display math as a ```` ```math ```` block, include-note boxes and links
/// through `resolver`, link previews as links, code blocks with the language of their MIME class,
/// icons dropped. List items holding several blocks (code, images, quotes, paragraphs) keep them,
/// indented below the marker; lists next to each other stay apart (`-` / `*`, `1.` / `1)`). `#`
/// before tag-like words outside code and formulas is escaped (Trilium has no inline tags).
/// Everything else as `html_to_markdown` writes it (sanitised, escaped).
pub fn html_note_to_markdown(html: &str, resolver: &Resolver) -> String {
    let mut prepass = Prepass::new(resolver);
    finish_formulas(&escape_hashtags(&prepass.convert(html, true)))
}

/// A note of the Markdown export (or a Markdown code note) in the dialect: the title line Trilium
/// adds removed (when it is `# <title>`), the HTML Turndown kept (reference links, figures — also
/// inside table rows —, include-note boxes, footnotes, `<details>`, `<sub>` …) converted like
/// [`html_note_to_markdown`], links and images resolved, math (0.6x: its TeX unescaped), task
/// states and hashtags as above, admonition types lower-cased, fence languages mapped, stray `<`
/// escaped (old exports wrote `<` of the text unescaped), ordered lists that follow each other kept
/// apart.
pub fn markdown_note_to_markdown(markdown: &str, title: &str, resolver: &Resolver) -> String {
    // The footnotes of the export: "1.  <sup><strong><a href="#fnref…">^</a></strong></sup>", or
    // for notes imported from Markdown "1.  [**<sup>^</sup>**](#fnref…)", the text indented below.
    static FOOTNOTE_ITEM: LazyLock<Regex> = LazyLock::new(|| {
        re(&format!(
            "(?i)^{WS}*([0-9]{{1,6}})\\.{WS}+(?:<sup>{WS}*<strong>{WS}*<a{WS}+href=\"#fnref[^\"]*\"{WS}*>{WS}*\\^{WS}*</a>{WS}*</strong>{WS}*</sup>|\\[\\*\\*<sup>\\^</sup>\\*\\*\\]\\(#fnref[^) \\t\\n\\x0B\\x0C\\r]*\\)){WS}*(.*)$"
        ))
    });
    static EMPTY_TASK: LazyLock<Regex> = LazyLock::new(|| {
        re(&format!(
            r"^([ \t]*(?:[-*+]|[0-9]{{1,9}}[.)]))[ \t]+\[[ xX]\][ \t\n\x0B\x0C\r{}]*$",
            '\u{00A0}'
        ))
    });

    let mut text = markdown.replace("\r\n", "\n").replace('\r', "\n");
    text.retain(|c| c != FORMULA_OPEN && c != FORMULA_CLOSE); // only the importer's own marks
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    if !title.is_empty() && !lines.is_empty() && lines[0].trim() == format!("# {}", title.trim()) {
        lines.remove(0);
    }

    let mut out: Vec<String> = Vec::new();
    let mut fence: Option<Fence> = None;
    let mut islands = MAX_ISLANDS as i32;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].clone();
        if let Some(f) = &fence {
            if closes_fence(&line, f) {
                fence = None;
            }
            out.push(line);
            i += 1;
            continue;
        }
        if let Some(f) = fence_line(&line) {
            out.push(format!(
                "{}{}{}{}",
                f.prefix,
                f.fence.ch.to_string().repeat(f.fence.length),
                language_for_code_class(&f.info),
                f.rest
            ));
            fence = Some(f.fence);
            i += 1;
            continue;
        }
        if let Ok(Some(m)) = FOOTNOTE_ITEM.captures(line.as_str()) {
            let mut body: Vec<String> = Vec::new();
            let first = m.get(2).map_or("", |g| g.as_str()).trim();
            if !first.is_empty() {
                body.push(first.to_owned());
            }
            let mut j = i + 1;
            while j < lines.len() {
                let next = &lines[j];
                if next.trim().is_empty() {
                    body.push(String::new());
                    j += 1;
                    continue;
                }
                if !next.starts_with("    ") && !next.starts_with('\t') {
                    break;
                }
                body.push(
                    if let Some(rest) = next.strip_prefix('\t') {
                        rest
                    } else {
                        &next[4..]
                    }
                    .to_owned(),
                );
                j += 1;
            }
            let number = m.get(1).map_or("", |g| g.as_str()).to_owned();
            i = j;
            let normalized = crate::importutil::normalize_newlines(&body.join("\n"));
            let def_lines: Vec<&str> = normalized.split('\n').collect();
            let mut def = format!(
                "[^{number}]: {}",
                convert_text(def_lines[0], resolver, &mut islands)
            );
            for l in &def_lines[1..] {
                if l.is_empty() {
                    def.push('\n');
                } else {
                    def.push_str(&format!(
                        "\n    {}",
                        convert_text(l, resolver, &mut islands)
                    ));
                }
            }
            out.push(def);
            continue;
        }
        // A block of HTML (figure, include-note box, <details>, table): converted as a whole.
        let trimmed = line.trim();
        let name = if trimmed.starts_with('<') {
            tag_name_at(trimmed, 0)
        } else {
            String::new()
        };
        if is_block_tag(&name) {
            // The block ends with the line that closes its first element.
            let depth_change = |part: &str| -> i32 {
                let mut d = 0;
                let mut next = find_tag(part, &name, 0, usize::MAX);
                while let Some((t, closing)) = next {
                    d += if closing { -1 } else { 1 };
                    next = find_tag(part, &name, t + 1, usize::MAX);
                }
                d
            };
            let mut html = trimmed.to_owned();
            let mut j = i;
            let mut depth = depth_change(trimmed);
            while depth > 0 && j + 1 < lines.len() && j - i < MAX_HTML_BLOCK_LINES {
                j += 1;
                html.push('\n');
                html.push_str(&lines[j]);
                depth += depth_change(&lines[j]);
            }
            i = j;
            let first = trimmed.chars().next().unwrap_or('<');
            let prefix = &line[..line.find(first).unwrap_or(0)];
            let md = html_note_to_markdown(&html, resolver);
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push(String::new());
            }
            for l in md.split('\n') {
                out.push(if l.is_empty() {
                    String::new()
                } else {
                    format!("{prefix}{l}")
                });
            }
            if i + 1 < lines.len() && !lines[i + 1].trim().is_empty() {
                out.push(String::new());
            }
            i += 1;
            continue;
        }
        if let Some((prefix, blocks)) = display_math_line(&line) {
            for (k, block) in blocks.iter().enumerate() {
                if k > 0 {
                    out.push(prefix.replace([' ', '\t'], ""));
                }
                for l in display_math(block).split('\n') {
                    out.push(format!("{prefix}{l}"));
                }
            }
            i += 1;
            continue;
        }
        // A to-do item without text (the empty checkbox of a day template) is left out; with
        // nested items below it, it stays as a plain item.
        if let Ok(Some(m)) = EMPTY_TASK.captures(line.as_str()) {
            let mut next = i + 1;
            while next < lines.len() && lines[next].trim().is_empty() {
                next += 1;
            }
            if next < lines.len() && indent_of(&lines[next]) > indent_of(&line) {
                out.push(m.get(1).map_or("", |g| g.as_str()).to_owned());
            }
            i += 1;
            continue;
        }
        out.push(convert_markers(&convert_text(
            &line,
            resolver,
            &mut islands,
        )));
        i += 1;
    }
    let mut text = separate_ordered_lists(out).join("\n");

    // Markdown links and images into the export.
    text = replace_links(&text, &|l| {
        if l.kind != brulion_markdown::LinkKind::Markdown || l.has_url_scheme {
            return None;
        }
        let mut dest = l.destination.as_str();
        if dest.starts_with('<') && dest.ends_with('>') && dest.len() >= 2 {
            dest = &dest[1..dest.len() - 1];
        }
        resolve_link(resolver, l.image, dest, &l.display)
    });
    finish_formulas(&escape_hashtags(&tidy(&resolve_loose_links(
        &text, resolver,
    ))))
}
