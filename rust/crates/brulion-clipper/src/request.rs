//! A clip as the browser extension sends it (`request.h`, docs/CLIPPER.md "Messages"): what was
//! clipped (the article, the selection, the whole page, a screenshot of the visible part, a link
//! or a picture), the page's metadata, where it goes in the notebook (a new page in a folder,
//! today's journal, the end of a heading's section) and the template. Everything here comes from
//! a web page, so it is read as hostile: unknown kinds and malformed values are refused, sizes are
//! bounded, folders and page paths with "..", hidden or absolute parts are refused, text loses
//! control characters, and links keep only http(s) (and file:, mailto:) addresses. Pure
//! functions.
//!
//! Lengths are limits in UTF-16 units, as the C++ counts them.

use std::collections::HashSet;
use std::sync::LazyLock;

use brulion_qt::{left, starts_with_ignoring_case};
use brulion_qtjson::{Object, Value};
use brulion_qurl::{ParsingMode, Url};
use brulion_util::paths;
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::{case_fold, eq_ignore_case, is_letter, is_number, is_space, to_lower};
use brulion_webpicture::is_web_url;
use regex::Regex;

/// The largest HTML of an article or a page (UTF-16 units); a longer one is refused.
pub const MAX_HTML_CHARS: usize = 24 * 1024 * 1024;
/// The largest HTML of a selection.
pub const MAX_SELECTION_CHARS: usize = 8 * 1024 * 1024;
/// The largest screenshot (its data: URL; about 30 MB of picture).
pub const MAX_SCREENSHOT_CHARS: usize = 40 * 1024 * 1024;
/// The largest template text.
pub const MAX_TEMPLATE_CHARS: usize = 64 * 1024;
/// The longest title kept (a longer one is cut, never inside a surrogate pair).
pub const MAX_TITLE_CHARS: usize = 300;
/// The longest metadata value kept (author, site, description).
pub const MAX_META_CHARS: usize = 2000;
/// The longest URL accepted.
pub const MAX_URL_CHARS: usize = 8192;
/// Most tags kept (more are dropped).
pub const MAX_TAGS: usize = 32;
/// The longest tag.
pub const MAX_TAG_CHARS: usize = 64;
/// Most parts of a folder path.
pub const MAX_FOLDER_DEPTH: usize = 12;
/// The longest part of a folder path.
pub const MAX_SEGMENT_CHARS: usize = 120;

/// What was clipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipKind {
    /// The readable content (Readability's article).
    #[default]
    Article,
    /// The selected part of the page.
    Selection,
    /// The whole page's body.
    Page,
    /// A picture of the visible part of the page.
    Screenshot,
    /// Only the page's title and address (with the selection when there is one).
    Bookmark,
    /// One picture of the page (its context menu).
    Picture,
    /// One link of the page (its context menu).
    Link,
}

const CLIP_KINDS: [(ClipKind, &str); 7] = [
    (ClipKind::Article, "article"),
    (ClipKind::Selection, "selection"),
    (ClipKind::Page, "page"),
    (ClipKind::Screenshot, "screenshot"),
    (ClipKind::Bookmark, "bookmark"),
    (ClipKind::Picture, "picture"),
    (ClipKind::Link, "link"),
];

/// The name of `kind` ("article", …).
pub fn clip_kind_name(kind: ClipKind) -> &'static str {
    CLIP_KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("article", |(_, name)| name)
}

/// The kind named `name`, letter case aside.
pub fn parse_clip_kind(name: &str) -> Option<ClipKind> {
    CLIP_KINDS
        .iter()
        .find(|(_, n)| eq_ignore_case(name, n))
        .map(|(k, _)| *k)
}

/// Where a clip goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaceKind {
    /// A new page in a folder.
    #[default]
    Page,
    /// Appended to today's daily note.
    Journal,
    /// At the end of a heading's section of an existing page.
    Heading,
}

/// The name of `kind` ("page", "journal", "heading").
pub fn place_kind_name(kind: PlaceKind) -> &'static str {
    match kind {
        PlaceKind::Page => "page",
        PlaceKind::Journal => "journal",
        PlaceKind::Heading => "heading",
    }
}

/// The place named `name`, letter case aside.
pub fn parse_place_kind(name: &str) -> Option<PlaceKind> {
    [PlaceKind::Page, PlaceKind::Journal, PlaceKind::Heading]
        .into_iter()
        .find(|k| eq_ignore_case(name, place_kind_name(*k)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipPlace {
    pub kind: PlaceKind,
    /// Page: the folder of the new page ("a/b", checked; "" = the notebook's root).
    pub folder: String,
    /// Page: no folder was given: the notebook's folder for new pages (`newPagesFolder`).
    pub default_folder: bool,
    /// Heading: the page, a vault path ("Czytelnia.md", "Projekty/Dom.md"; checked).
    pub page: String,
    /// Heading: the heading's text ("Do przeczytania", "## Do przeczytania").
    pub heading: String,
    /// Page: also a block in today's journal linking to the new page.
    pub journal_link: bool,
}

impl Default for ClipPlace {
    fn default() -> Self {
        ClipPlace {
            kind: PlaceKind::Page,
            folder: String::new(),
            default_folder: true,
            page: String::new(),
            heading: String::new(),
            journal_link: false,
        }
    }
}

/// Which template fills the clip: a built-in one, a page of the notebook, or a text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TemplateChoice {
    /// "brulion", "obsidian", "joplin", "link" (`builtin_templates`).
    pub builtin: String,
    /// A vault path in the notebook (checked like [`ClipPlace::page`]).
    pub page: String,
    /// The template itself (the extension's own templates).
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRequest {
    pub kind: ClipKind,
    /// The page's address (http, https or file; "" when none was valid).
    pub url: String,
    /// One line, control characters removed, at most [`MAX_TITLE_CHARS`].
    pub title: String,
    /// Article / Page: the HTML.
    pub html: String,
    /// The selection's HTML (also with Article: `{{selection}}`).
    pub selection_html: String,
    /// The selection as plain text (when there is no HTML of it).
    pub selection_text: String,
    /// The document's base URL (relative links and pictures); "" = `url`.
    pub base_url: String,
    pub author: String,
    pub site: String,
    /// As the page gives it ("2026-11-19T08:00:00+01:00", "19 listopada 2026").
    pub published: String,
    /// Meta description or the article's excerpt.
    pub description: String,
    /// The page's language ("pl", "en-US").
    pub language: String,
    /// The page's picture (og:image; http(s) only).
    pub image: String,
    /// Screenshot: `data:image/png|jpeg|webp;base64,…`.
    pub screenshot: String,
    /// Picture: the picture's address (http(s) or a data: URL).
    pub picture_url: String,
    /// Link: the link's address (http(s), file:, mailto:).
    pub link_url: String,
    /// Link: its text.
    pub link_text: String,
    /// Without '#', trimmed, deduplicated (case-insensitive), at most [`MAX_TAGS`].
    pub tags: Vec<String>,
    pub place: ClipPlace,
    pub templ: TemplateChoice,
    /// Save the pictures into the notebook's attachments.
    pub download_pictures: bool,
    /// The notebook (an absolute folder path; "" = the default one).
    pub vault: String,
}

impl Default for ClipRequest {
    fn default() -> Self {
        ClipRequest {
            kind: ClipKind::Article,
            url: String::new(),
            title: String::new(),
            html: String::new(),
            selection_html: String::new(),
            selection_text: String::new(),
            base_url: String::new(),
            author: String::new(),
            site: String::new(),
            published: String::new(),
            description: String::new(),
            language: String::new(),
            image: String::new(),
            screenshot: String::new(),
            picture_url: String::new(),
            link_url: String::new(),
            link_text: String::new(),
            tags: Vec::new(),
            place: ClipPlace::default(),
            templ: TemplateChoice::default(),
            download_pictures: true,
            vault: String::new(),
        }
    }
}

/// Why a request was refused: a stable code ("bad_kind", "too_large", "bad_folder", …), the JSON
/// key it is about and an English message.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RequestProblem {
    pub code: String,
    pub field: String,
    pub message: String,
}

fn problem(code: &str, field: &str, message: String) -> RequestProblem {
    RequestProblem {
        code: code.to_owned(),
        field: field.to_owned(),
        message,
    }
}

fn is_dropped_char(c: char) -> bool {
    let c = u32::from(c);
    (c < 0x20 && c != 9 && c != 10 && c != 13)
        || (0x7f..0xa0).contains(&c)
        || (0x202a..=0x202e).contains(&c)
        || (0x2066..=0x2069).contains(&c)
        || c == 0xfeff
        || c == 0xfffe
        || c == 0xffff
}

/// `text` without the characters [`is_dropped_char`] names; tabs and line breaks stay. (A lone
/// surrogate cannot be in a Rust string: a facade made it U+FFFD before.)
pub fn without_controls(text: &str) -> String {
    text.chars().filter(|&c| !is_dropped_char(c)).collect()
}

/// `text` cut to at most `max_chars` UTF-16 units, never inside a surrogate pair.
fn cut(text: &str, max_chars: usize) -> &str {
    &text[..cut_length(text, max_chars)]
}

/// ASCII white space (`\s` of a `QRegularExpression` without UCP): blank, \t \n \v \f \r.
fn is_ascii_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// `text` as one line: line breaks and tabs become spaces, other control characters and bidi
/// overrides are dropped, blanks collapsed, trimmed, cut at `max_chars` UTF-16 units.
pub fn clean_line(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_blank = false;
    for c in text.chars().filter(|&c| !is_dropped_char(c)) {
        if is_ascii_blank(c) {
            if !in_blank {
                out.push(' ');
            }
            in_blank = true;
        } else {
            out.push(c);
            in_blank = false;
        }
    }
    cut(out.trim(), max_chars).trim().to_owned()
}

/// A path's parts checked ([`checked_folder`]).
fn checked_parts(raw: &str) -> Option<Vec<String>> {
    if raw.contains('\\') || raw.starts_with('/') {
        return None;
    }
    let b = raw.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return None;
    }
    let mut parts = Vec::new();
    for piece in raw.split('/') {
        if without_controls(piece) != piece || piece.contains(['\t', '\n', '\r']) {
            return None;
        }
        let part = piece.trim();
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.starts_with('.')
            || utf16_len(part) > MAX_SEGMENT_CHARS
        {
            return None;
        }
        parts.push(part.to_owned());
    }
    if parts.len() > MAX_FOLDER_DEPTH {
        return None;
    }
    // Every name storage has for a hidden folder (".GIT", "GIT~1", ".git.") is refused too.
    if paths::is_ignored(&parts.join("/")) {
        return None;
    }
    Some(parts)
}

/// A folder typed or chosen for a clip, made a vault path: "/" separators (a backslash is
/// refused), blanks around parts trimmed, an empty part refused; ".", "..", hidden parts
/// (".git", ".brulion"), a leading "/" or a drive ("C:"), control characters and more than
/// [`MAX_FOLDER_DEPTH`] parts or [`MAX_SEGMENT_CHARS`] characters in a part are refused (`None`).
/// "" stays "" (the root).
pub fn checked_folder(folder: &str) -> Option<String> {
    if folder.trim().is_empty() {
        return Some(String::new());
    }
    checked_parts(folder).map(|parts| parts.join("/"))
}

/// A page's vault path (the same rules; ".md" added when it has no extension).
pub fn checked_page_path(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return None;
    }
    let mut joined = checked_parts(path)?.join("/");
    if paths::extension(&joined).is_empty() {
        joined.push_str(".md");
    }
    Some(joined)
}

/// The tag as Brulion writes it: `#name`, or `#[[name with spaces]]`.
pub fn tag_text(tag: &str) -> String {
    let plain = !tag.is_empty()
        && tag
            .chars()
            .all(|c| is_letter(c) || is_number(c) || matches!(c, '_' | '/' | '-'));
    if plain {
        format!("#{tag}")
    } else {
        format!("#[[{tag}]]")
    }
}

/// Clean tags: '#' and "[[ ]]" around a tag removed, blanks collapsed, empty and duplicate
/// (case-insensitive) ones dropped, at most [`MAX_TAGS`] of at most [`MAX_TAG_CHARS`] characters.
pub fn clean_tags<S: AsRef<str>>(tags: &[S]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in tags {
        let mut tag = clean_line(raw.as_ref(), 4 * MAX_TAG_CHARS);
        while tag.starts_with('#') {
            tag = tag[1..].trim().to_owned();
        }
        if tag.len() >= 4 && tag.starts_with("[[") && tag.ends_with("]]") {
            tag = tag[2..tag.len() - 2].trim().to_owned();
        }
        // What would end or break the tag's own syntax (`#[[a]]b`, `#a,b`) is no part of it.
        tag.retain(|c| !matches!(c, '[' | ']' | ','));
        let tag = cut(tag.trim(), MAX_TAG_CHARS).trim().to_owned();
        if tag.is_empty() {
            continue;
        }
        if !seen.insert(case_fold(&tag)) {
            continue;
        }
        out.push(tag);
        if out.len() >= MAX_TAGS {
            break;
        }
    }
    out
}

/// `url` when it is an address a link may lead to (http, https, file, mailto; at most
/// [`MAX_URL_CHARS`], no blanks or control characters), else "".
pub fn checked_link_url(url: &str) -> String {
    let text = url.trim();
    if text.is_empty()
        || utf16_len(text) > MAX_URL_CHARS
        || without_controls(text) != text
        || text.chars().any(is_space)
    {
        return String::new();
    }
    let parsed = Url::parse(text, ParsingMode::Strict);
    if !parsed.is_valid() {
        return String::new();
    }
    match parsed.scheme() {
        "http" | "https" => {
            if parsed.host().is_empty() {
                String::new()
            } else {
                text.to_owned()
            }
        }
        "file" | "mailto" => text.to_owned(),
        _ => String::new(),
    }
}

/// `url` when it is http(s) (`brulion_webpicture::is_web_url`), else "".
pub fn checked_web_url(url: &str) -> String {
    let text = checked_link_url(url);
    if is_web_url(&text) {
        text
    } else {
        String::new()
    }
}

/// `data:image/png|jpeg|webp|gif;base64,…` (letter case aside; the payload's alphabet and ASCII
/// blanks).
static PICTURE_DATA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^data:image/(?:png|jpeg|webp|gif);base64,[A-Za-z0-9+/= \t\n\x0B\x0C\r]+$")
        .expect("valid pattern")
});

/// Whether `url` is a data: URL of a picture (the extension's screenshots, inline pictures).
pub fn is_picture_data_url(url: &str) -> bool {
    PICTURE_DATA.is_match(url)
}

/// The string of `o[key]`: absent or null = `fallback`; another type sets `bad`.
fn string_of(o: &Object, key: &str, bad: &mut bool, fallback: &str) -> String {
    match o.value(key) {
        Value::Undefined | Value::Null => fallback.to_owned(),
        Value::String(s) => s.as_str().to_owned(),
        _ => {
            *bad = true;
            fallback.to_owned()
        }
    }
}

fn bool_of(o: &Object, key: &str, fallback: bool, bad: &mut bool) -> bool {
    match o.value(key) {
        Value::Undefined | Value::Null => fallback,
        Value::Bool(b) => *b,
        _ => {
            *bad = true;
            fallback
        }
    }
}

/// The clip of `object` (the host's `clip` and `preview` messages; brulion-cli clip's arguments
/// turned into the same keys): `{kind, url, title, html, selectionHtml, selectionText, baseUrl,
/// author, site, published, description, language, image, screenshot, pictureUrl, linkUrl,
/// linkText, tags: [..] | "a, b", place: {kind, folder, page, heading, journalLink}, template:
/// {builtin | page | text}, downloadPictures, vault}`. Missing keys take their defaults, a value
/// of the wrong type is refused (`bad_value`). `Err` with the problem when refused; of several
/// fields refused at once the last one in the order above is the one reported, as the C++ does.
pub fn parse_clip_request(o: &Object) -> Result<ClipRequest, RequestProblem> {
    let mut r = ClipRequest::default();
    let mut bad = false;
    let kind = string_of(o, "kind", &mut bad, "article");
    let parsed_kind = parse_clip_kind(&kind);
    let Some(parsed_kind) = parsed_kind.filter(|_| !bad) else {
        return Err(problem(
            "bad_kind",
            "kind",
            format!("Unknown kind of clip: {}", left(&kind, 40)),
        ));
    };
    r.kind = parsed_kind;

    // Each text is read in turn; of several refused, the last refusal is the one reported.
    let mut reader = Reader { o, refused: None };
    let url = reader.text("url", 4 * MAX_URL_CHARS);
    let title = reader.line("title", MAX_TITLE_CHARS);
    let html = reader.text("html", MAX_HTML_CHARS);
    let selection_html = reader.text("selectionHtml", MAX_SELECTION_CHARS);
    let selection_text = reader.text("selectionText", MAX_SELECTION_CHARS);
    let base_url = reader.text("baseUrl", 4 * MAX_URL_CHARS);
    let author = reader.line("author", MAX_META_CHARS);
    let site = reader.line("site", MAX_META_CHARS);
    let published = reader.line("published", 100);
    let description = reader.line("description", MAX_META_CHARS);
    let language = reader.line("language", 35);
    let image = reader.text("image", 4 * MAX_URL_CHARS);
    let screenshot = reader.text("screenshot", MAX_SCREENSHOT_CHARS);
    let picture_url = reader.text("pictureUrl", MAX_SCREENSHOT_CHARS);
    let link_url = reader.text("linkUrl", 4 * MAX_URL_CHARS);
    let link_text = reader.line("linkText", MAX_TITLE_CHARS);
    let vault = reader.text("vault", 4096);
    if let Some(refused) = reader.refused {
        return Err(refused);
    }
    let (
        Some(url),
        Some(title),
        Some(html),
        Some(selection_html),
        Some(selection_text),
        Some(base_url),
        Some(author),
        Some(site),
        Some(published),
        Some(description),
        Some(language),
        Some(image),
        Some(screenshot),
        Some(picture_url),
        Some(link_url),
        Some(link_text),
        Some(vault),
    ) = (
        url,
        title,
        html,
        selection_html,
        selection_text,
        base_url,
        author,
        site,
        published,
        description,
        language,
        image,
        screenshot,
        picture_url,
        link_url,
        link_text,
        vault,
    )
    else {
        // (Every refusal is recorded above; this cannot be reached.)
        return Err(RequestProblem::default());
    };
    r.url = checked_link_url(&url);
    if starts_with_ignoring_case(&r.url, "mailto:") {
        r.url.clear();
    }
    r.title = title;
    r.html = without_controls(&html);
    r.selection_html = without_controls(&selection_html);
    r.selection_text = without_controls(&selection_text);
    r.base_url = checked_link_url(&base_url);
    if starts_with_ignoring_case(&r.base_url, "mailto:") {
        r.base_url.clear();
    }
    r.author = author;
    r.site = site;
    r.published = published;
    r.description = description;
    r.language = language;
    r.image = checked_web_url(&image);
    r.link_url = checked_link_url(&link_url);
    r.link_text = link_text;
    r.vault = vault.trim().to_owned();

    if !screenshot.is_empty() {
        if !is_picture_data_url(&screenshot) {
            return Err(problem(
                "bad_screenshot",
                "screenshot",
                "The screenshot is not a picture's data: URL".to_owned(),
            ));
        }
        r.screenshot = screenshot;
    }
    if !picture_url.is_empty() {
        if is_picture_data_url(&picture_url) {
            r.picture_url = picture_url;
        } else if utf16_len(&picture_url) <= MAX_URL_CHARS {
            r.picture_url = checked_web_url(&picture_url);
        }
    }
    if r.kind == ClipKind::Screenshot && r.screenshot.is_empty() {
        return Err(problem(
            "no_screenshot",
            "screenshot",
            "A screenshot clip needs the screenshot".to_owned(),
        ));
    }
    if r.kind == ClipKind::Picture && r.picture_url.is_empty() {
        return Err(problem(
            "no_picture",
            "pictureUrl",
            "A picture clip needs the picture's http(s) address".to_owned(),
        ));
    }
    if r.kind == ClipKind::Link && r.link_url.is_empty() {
        return Err(problem(
            "no_link",
            "linkUrl",
            "A link clip needs the link's address".to_owned(),
        ));
    }

    // Tags: a list of strings, or one string "a, b".
    let mut raw_tags: Vec<String> = Vec::new();
    match o.value("tags") {
        Value::String(tags) => {
            raw_tags = left(tags.as_str(), MAX_TAGS * MAX_TAG_CHARS * 4)
                .split([',', ';'])
                .map(str::to_owned)
                .collect();
        }
        Value::Array(array) => {
            for tag in array {
                let Value::String(tag) = tag else {
                    return Err(problem(
                        "bad_value",
                        "tags",
                        "A tag is not a string".to_owned(),
                    ));
                };
                if raw_tags.len() < 4 * MAX_TAGS {
                    raw_tags.push(left(tag.as_str(), 4 * MAX_TAG_CHARS).to_owned());
                }
            }
        }
        Value::Undefined | Value::Null => {}
        _ => {
            return Err(problem(
                "bad_value",
                "tags",
                "tags is neither a list nor a string".to_owned(),
            ));
        }
    }
    r.tags = clean_tags(&raw_tags);

    r.download_pictures = bool_of(o, "downloadPictures", true, &mut bad);
    if bad {
        return Err(problem(
            "bad_value",
            "downloadPictures",
            "downloadPictures is not true or false".to_owned(),
        ));
    }

    // Where it goes.
    let empty = Object::new();
    let place = match o.value("place") {
        Value::Undefined | Value::Null => &empty,
        Value::Object(place) => place,
        _ => {
            return Err(problem(
                "bad_value",
                "place",
                "place is not an object".to_owned(),
            ));
        }
    };
    let place_kind = string_of(place, "kind", &mut bad, "page");
    let parsed_place = parse_place_kind(&place_kind);
    let Some(parsed_place) = parsed_place.filter(|_| !bad) else {
        return Err(problem(
            "bad_place",
            "place.kind",
            format!("Unknown place: {}", left(&place_kind, 40)),
        ));
    };
    r.place.kind = parsed_place;
    r.place.journal_link = bool_of(place, "journalLink", false, &mut bad);
    match place.value("folder") {
        Value::Undefined | Value::Null => {}
        folder => {
            let checked = match folder {
                Value::String(f) if utf16_len(f.as_str()) <= 4096 => checked_folder(f.as_str()),
                _ => None,
            };
            let Some(checked) = checked else {
                return Err(problem(
                    "bad_folder",
                    "place.folder",
                    format!(
                        "The folder is not a folder of the notebook: {}",
                        left(&folder.to_qstring(), 200)
                    ),
                ));
            };
            r.place.folder = checked;
            r.place.default_folder = false;
        }
    }
    if r.place.kind == PlaceKind::Heading {
        let page = string_of(place, "page", &mut bad, "");
        let checked = if !bad && utf16_len(&page) <= 4096 {
            checked_page_path(&page)
        } else {
            None
        };
        let Some(checked) = checked else {
            return Err(problem(
                "bad_page",
                "place.page",
                format!(
                    "The page is not a page of the notebook: {}",
                    left(&page, 200)
                ),
            ));
        };
        r.place.page = checked;
        let heading = string_of(place, "heading", &mut bad, "");
        r.place.heading = clean_line(left(&heading, 4 * MAX_TITLE_CHARS), MAX_TITLE_CHARS);
        if r.place.heading.is_empty() {
            return Err(problem(
                "no_heading",
                "place.heading",
                "Which heading? place.heading is empty".to_owned(),
            ));
        }
    }
    if bad {
        return Err(problem(
            "bad_value",
            "place",
            "A value of place has the wrong type".to_owned(),
        ));
    }

    // The template.
    match o.value("template") {
        Value::String(name) => {
            r.templ.builtin = left(&to_lower(name.as_str().trim()), 40).to_owned();
        }
        Value::Object(t) => {
            r.templ.builtin =
                left(&to_lower(string_of(t, "builtin", &mut bad, "").trim()), 40).to_owned();
            let page = string_of(t, "page", &mut bad, "");
            let text_value = string_of(t, "text", &mut bad, "");
            if bad {
                return Err(problem(
                    "bad_value",
                    "template",
                    "A value of template has the wrong type".to_owned(),
                ));
            }
            if utf16_len(&text_value) > MAX_TEMPLATE_CHARS {
                return Err(problem(
                    "too_large",
                    "template.text",
                    "The template is too large".to_owned(),
                ));
            }
            r.templ.text = without_controls(&text_value);
            if !page.trim().is_empty() {
                let checked = if utf16_len(&page) <= 4096 {
                    checked_page_path(&page)
                } else {
                    None
                };
                let Some(checked) = checked else {
                    return Err(problem(
                        "bad_template",
                        "template.page",
                        format!(
                            "The template is not a page of the notebook: {}",
                            left(&page, 200)
                        ),
                    ));
                };
                r.templ.page = checked;
            }
        }
        Value::Undefined | Value::Null => {}
        _ => {
            return Err(problem(
                "bad_value",
                "template",
                "template is neither a name nor an object".to_owned(),
            ));
        }
    }
    Ok(r)
}

/// The texts of a request read one by one.
struct Reader<'a> {
    o: &'a Object,
    refused: Option<RequestProblem>,
}

impl Reader<'_> {
    /// The string `key` holds, at most `max` UTF-16 units; a refusal is recorded.
    fn text(&mut self, key: &str, max: usize) -> Option<String> {
        let mut wrong = false;
        let value = string_of(self.o, key, &mut wrong, "");
        if wrong {
            self.refused = Some(problem("bad_value", key, format!("{key} is not a string")));
            return None;
        }
        let size = utf16_len(&value);
        if size > max {
            self.refused = Some(problem(
                "too_large",
                key,
                format!("{key} is too large ({size} characters, at most {max})"),
            ));
            return None;
        }
        Some(value)
    }

    /// Metadata longer than what is kept is cut, not refused: a page decides its own lengths.
    fn line(&mut self, key: &str, keep: usize) -> Option<String> {
        self.text(key, 64 * keep)
            .map(|value| clean_line(&value, keep))
    }
}
