//! A clipped page's HTML as Markdown (`article.h`, docs/CLIPPER.md "What a clip becomes"):
//! [`brulion_io::htmlmarkdown::html_to_markdown`] with the page's own address as the base of its
//! relative links and pictures, links only to http(s), mailto: and the page's own fragments,
//! embedded players as links, and every picture a token that the clip replaces once it knows
//! where the picture ended up (saved into the notebook, or left on the internet). The page's HTML
//! is never run or loaded: the parser is the crate `brulion-io`'s own.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_io::htmlmarkdown::{
    HtmlImage, HtmlToMarkdownOptions, html_to_markdown, html_to_plain_text,
};
use brulion_qt::{left, starts_with_ignoring_case, string_to_i32};
use brulion_qurl::{Url, from_percent_encoding};
use brulion_util::paths;
use regex::Regex;

/// The largest number of pictures one clip keeps track of (more are dropped from the text).
pub const MAX_PICTURES: usize = 200;

/// The character that opens a picture token (a private-use one).
pub const TOKEN_OPEN: char = '\u{E0B0}';
/// The character that closes a picture token.
pub const TOKEN_CLOSE: char = '\u{E0B1}';

/// A picture of a clip.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClipPicture {
    /// An http(s) address, or a data: URL.
    pub source: String,
    /// Its description (one line).
    pub alt: String,
}

/// The pictures of one clip (its content, selection, page picture and screenshot share them).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PictureList {
    pictures: Vec<ClipPicture>,
}

impl PictureList {
    pub fn new() -> Self {
        Self::default()
    }

    /// The token standing for `source` in Markdown; the same source gets the same token. ""
    /// when the list is full ([`MAX_PICTURES`]) or `source` is neither http(s) nor a data:
    /// picture.
    pub fn add(&mut self, source: &str, alt: &str) -> String {
        let data = starts_with_ignoring_case(source, "data:image/");
        if !data
            && !starts_with_ignoring_case(source, "http://")
            && !starts_with_ignoring_case(source, "https://")
        {
            return String::new();
        }
        if let Some(i) = self.pictures.iter().position(|p| p.source == source) {
            return picture_token(i);
        }
        if self.pictures.len() >= MAX_PICTURES {
            return String::new();
        }
        let description = without_token_chars(alt);
        // (`\s+` without UCP: ASCII white space.)
        let description = collapse_ascii_blanks(&description);
        self.pictures.push(ClipPicture {
            source: source.to_owned(),
            alt: left(description.trim(), 300).to_owned(),
        });
        picture_token(self.pictures.len() - 1)
    }

    pub fn pictures(&self) -> &[ClipPicture] {
        &self.pictures
    }

    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty()
    }
}

fn collapse_ascii_blanks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_blank = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r') {
            if !in_blank {
                out.push(' ');
            }
            in_blank = true;
        } else {
            out.push(c);
            in_blank = false;
        }
    }
    out
}

/// The token of the picture `index` (private-use characters around its number).
pub fn picture_token(index: usize) -> String {
    format!("{TOKEN_OPEN}{index}{TOKEN_CLOSE}")
}

/// `text` without the characters tokens are made of (input from a page never carries a token).
pub fn without_token_chars(text: &str) -> String {
    text.chars()
        .filter(|&c| c != TOKEN_OPEN && c != TOKEN_CLOSE)
        .collect()
}

/// `markdown` with every picture token replaced by `embed(index, in_link)`; `in_link` tells that
/// the token is a link's whole label (`[TOKEN](href)`, a picture that links somewhere): the embed
/// may then return the Markdown for the whole link. An unknown index becomes "".
pub fn replace_picture_tokens(markdown: &str, embed: &dyn Fn(usize, bool) -> String) -> String {
    if !markdown.contains(TOKEN_OPEN) {
        return markdown.to_owned();
    }
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(\[)?\x{E0B0}([0-9]{1,6})\x{E0B1}(\]\([^)\t\n\x0B\x0C\r ]*\))?")
            .expect("valid pattern")
    });
    let mut out = String::with_capacity(markdown.len());
    let mut last = 0;
    for m in TOKEN.captures_iter(markdown) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&markdown[last..whole.start()]);
        let index: usize = m[2].parse().unwrap_or(0);
        let open = m.get(1).map_or("", |g| g.as_str());
        let close = m.get(3).map_or("", |g| g.as_str());
        let in_link = !open.is_empty() && !close.is_empty();
        if in_link {
            let linked = embed(index, true);
            // The embed may give the whole link; "" keeps the link around the picture's Markdown.
            if linked.is_empty() {
                out.push_str(open);
                out.push_str(&embed(index, false));
                out.push_str(close);
            } else {
                out.push_str(&linked);
            }
        } else {
            out.push_str(open);
            out.push_str(&embed(index, false));
            out.push_str(close);
        }
        last = whole.end();
    }
    out.push_str(&markdown[last..]);
    // A token cut apart (never written by us) leaves nothing behind.
    without_token_chars(&out)
}

/// `url` resolved against `base` (a relative or protocol-relative address); `None` when the result
/// is not http(s).
pub fn resolve_web_url(raw: &str, base: &Url) -> Option<Url> {
    let mut s: String = raw
        .trim()
        .chars()
        .filter(|&c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    if s.is_empty() {
        return None;
    }
    if s.starts_with("//") {
        s.insert_str(
            0,
            if base.scheme() == "http" {
                "http:"
            } else {
                "https:"
            },
        );
    }
    let mut url = Url::new(&s);
    if url.is_relative() && base.is_valid() {
        url = base.resolved(&url);
    }
    let scheme = url.scheme();
    if !url.is_valid() || (scheme != "http" && scheme != "https") || url.host().is_empty() {
        return None;
    }
    Some(url)
}

/// The HTML of a page as Markdown, and its text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConvertedHtml {
    /// With picture tokens; ends with "\n" unless empty.
    pub markdown: String,
    /// The text alone (for `{{content:text}}`).
    pub plain_text: String,
}

/// An address as a Markdown link's destination: what would end it or start other syntax is
/// percent-encoded (the address stays the same).
fn destination(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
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

/// The index of a label that is one picture token alone, else `None`.
fn lone_token(label: &str) -> Option<usize> {
    let t = label.trim();
    let inner = t.strip_prefix(TOKEN_OPEN)?.strip_suffix(TOKEN_CLOSE)?;
    if t.chars().count() < 3 {
        return None;
    }
    usize::try_from(string_to_i32(inner)?).ok()
}

/// `html` as Markdown, its relative addresses resolved against `base` (the page's address);
/// pictures added to `pictures` (as tokens in the Markdown). Links to the page itself (`#notes`)
/// keep the page's address; links to anything but http(s), mailto: and the page keep only their
/// text. A link around a picture to the same picture (or to any picture file) is the picture
/// alone. `plain_text`: also its text alone (a second parse; only templates with `:text` need it).
pub fn convert_html(
    raw_html: &str,
    base: &Url,
    pictures: &mut PictureList,
    plain_text: bool,
) -> ConvertedHtml {
    let html = without_token_chars(raw_html);
    let list = Rc::new(RefCell::new(std::mem::take(pictures)));
    let image_base = base.clone();
    let image_list = Rc::clone(&list);
    let link_base = base.clone();
    let link_list = Rc::clone(&list);
    let options = HtmlToMarkdownOptions {
        image: Some(Rc::new(move |image: &HtmlImage| -> String {
            if starts_with_ignoring_case(&image.src, "data:image/") {
                return image_list.borrow_mut().add(&image.src, &image.alt);
            }
            match resolve_web_url(&image.src, &image_base) {
                Some(url) => image_list.borrow_mut().add(&url.to_encoded(), &image.alt),
                None => String::new(),
            }
        })),
        link: Some(Rc::new(move |href: &str, label: &str| -> Option<String> {
            Some(convert_link(href, label, &link_base, &link_list.borrow()))
        })),
        embeds_as_links: true,
        math_formulas: true,
    };
    let mut out = ConvertedHtml {
        markdown: html_to_markdown(&html, &options).markdown,
        plain_text: String::new(),
    };
    drop(options);
    if plain_text {
        out.plain_text = html_to_plain_text(&html).trim().to_owned();
    }
    if let Some(cell) = Rc::into_inner(list) {
        *pictures = cell.into_inner();
    }
    out
}

fn convert_link(href: &str, label: &str, base: &Url, pictures: &PictureList) -> String {
    let h = href.trim();
    let target = if let Some(fragment) = h.strip_prefix('#') {
        // A note, a section of the same page: on the page itself.
        if !base.is_valid() || h.len() < 2 {
            return label.to_owned();
        }
        let mut target = base.clone();
        target.set_fragment(Some(&from_percent_encoding(fragment)));
        target
    } else if starts_with_ignoring_case(h, "mailto:") {
        Url::new(h)
    } else {
        match resolve_web_url(h, base) {
            Some(url) => url,
            None => return label.to_owned(),
        }
    };
    let scheme = target.scheme();
    if !target.is_valid() || (scheme != "http" && scheme != "https" && scheme != "mailto") {
        return label.to_owned();
    }
    let address = target.to_encoded();
    // A picture that links to itself (or to a bigger copy): the picture alone.
    if let Some(index) = lone_token(label)
        && let Some(picture) = pictures.pictures().get(index)
        && (picture.source == address || paths::is_picture_path(&target.path_pretty()))
    {
        return label.trim().to_owned();
    }
    if label.trim().is_empty() {
        return if scheme == "mailto" {
            String::new()
        } else {
            format!("<{}>", destination(&address))
        };
    }
    let plain_label = label.replace('\\', "");
    if plain_label == address
        || plain_label == target.to_string_removing(false, false, false)
        || (scheme == "mailto" && format!("mailto:{plain_label}") == address)
    {
        return format!("<{}>", destination(&address));
    }
    format!("[{label}]({})", destination(&address))
}
