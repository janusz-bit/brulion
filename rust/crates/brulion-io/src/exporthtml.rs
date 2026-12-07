//! HTML exporters (`export_html.cpp`): a static site in a ZIP ("html-site": a page per note with
//! relative links, tag pages, an index of journals and pages, backlinks, CSS, optionally a search
//! box) and a single self-contained HTML document ("html-single": table of contents, links as
//! anchors, images as `data:` URIs).
//!
//! [`html_site_entries`] is the function [`crate::exporter::html_site_files`] takes (the C++'s
//! `htmlSiteEntries`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_canvas::canvas::is_canvas_path;
use brulion_chart::QueryCounts;
use brulion_index::query::{MAX_QUERY_LIMIT, QueryOptions, parse_query};
use brulion_index::tr::fill;
use brulion_index::{TagCount, run_query};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::is_space;
use regex::Regex;

use crate::exporter::{ExportInput, ExportResult, ExportedFile, Exporter, HtmlSiteOptions};
use crate::exportutil::{
    ExportVault, VaultNote, block_text, linked_heading, mime_for_path, mime_for_picture_format,
    ordered_notes, section_blocks, web_picture_file_name,
};
use crate::files::FileEntry;
use crate::htmlrender::{HtmlLinks, HtmlRenderer};
use crate::importutil::{PathClaims, safe_relative_path};
use crate::links::{encode_link_path, relative_path};
use crate::sitetext::{SEARCH_SCRIPT, STYLE_SHEET};
use brulion_markdown::BlockKind;

fn esc(s: &str) -> String {
    HtmlRenderer::escape(s)
}

/// The Dataview-like query a chart block runs, translated.
fn translated(m: &brulion_index::Tr) -> String {
    fill(&brulion_tr::translate(m.context, m.source, ""), &m.args)
}

/// The groups of a ```chart block's query in the exported vault (docs/SYNTAX.md §9 "Charts"): each
/// `group:` group's number of items, without `group:` the items of each page.
fn chart_query_counts(vault: &ExportVault, source: &str, page: &str) -> QueryCounts {
    let mut out = QueryCounts::default();
    let query = match parse_query(source) {
        Ok(q) => q,
        Err(e) => {
            out.error = translated(&e);
            return out;
        }
    };
    let Some(now) = vault.input().now else {
        return out;
    };
    let options = QueryOptions {
        current_path: page.to_owned(),
        now: Some(now.time()),
        default_limit: MAX_QUERY_LIMIT,
    };
    let week_start = brulion_dates::weekday_of(i32::from(vault.config().week_starts_on))
        .unwrap_or(brulion_dates::Weekday::Monday);
    let result = run_query(&query, vault.index(), now.date(), week_start, &options);
    if !result.groups.is_empty() {
        for g in &result.groups {
            let label = match &g.label_tr {
                Some(t) => translated(t),
                None => g.label.clone(),
            };
            out.groups.push((label, g.items.len() as f64));
        }
        return out;
    }
    let mut at: HashMap<String, usize> = HashMap::new();
    for item in &result.items {
        let title = paths::page_title(&item.path).to_owned();
        match at.get(&title) {
            None => {
                at.insert(title.clone(), out.groups.len());
                out.groups.push((title, 1.0));
            }
            Some(&i) => out.groups[i].1 += 1.0,
        }
    }
    out
}

fn page_html(
    title: &str,
    vault_name: &str,
    css_href: &str,
    header: &str,
    body: &str,
    footer: &str,
    head: &str,
) -> String {
    let shown = if title == vault_name {
        title.to_owned()
    } else {
        format!("{title} – {vault_name}")
    };
    let mut out = format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"generator\" content=\"Brulion\">\n<title>{}</title>\n",
        esc(&shown)
    );
    if css_href.is_empty() {
        out.push_str("<style>\n");
        out.push_str(STYLE_SHEET);
        out.push_str("</style>\n");
    } else {
        out.push_str(&format!(
            "<link rel=\"stylesheet\" href=\"{}\">\n",
            esc(css_href)
        ));
    }
    out.push_str(head);
    out.push_str(&format!(
        "</head>\n<body>\n<header>{header}</header>\n<main>\n{body}\n</main>\n<footer>{footer}</footer>\n</body>\n</html>\n"
    ));
    out
}

fn footer_text(input: &ExportInput) -> String {
    if !input.footer.is_empty() {
        return esc(&input.footer);
    }
    esc(&match input.now {
        Some(now) => {
            let stamp = format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                now.year(),
                now.month(),
                now.day(),
                now.hour(),
                now.minute()
            );
            tr!("IoMessages", "Exported from Brulion on %1", stamp)
        }
        None => tr!("IoMessages", "Exported from Brulion"),
    })
}

/// URL of note `to_file` (at `fragment` when it is not empty) from the output location.
type HrefFn<'a> = Box<dyn Fn(&str, &str) -> String + 'a>;
type AttachmentFn<'a> = Box<dyn Fn(&str) -> Option<String> + 'a>;
type TagHrefFn<'a> = Box<dyn Fn(&str) -> String + 'a>;

/// Renders the notes of an export, building link callbacks for one output location.
struct Site<'a> {
    vault: Rc<ExportVault>,
    note_href: HrefFn<'a>,
    attachment_url: AttachmentFn<'a>,
    tag_href: Option<TagHrefFn<'a>>,
    id_prefix: Option<TagHrefFn<'a>>,
    web_picture: Option<AttachmentFn<'a>>,
}

impl<'a> Site<'a> {
    fn new(
        vault: Rc<ExportVault>,
        note_href: HrefFn<'a>,
        attachment_url: AttachmentFn<'a>,
        tag_href: Option<TagHrefFn<'a>>,
        id_prefix: Option<TagHrefFn<'a>>,
    ) -> Site<'a> {
        Site {
            vault,
            note_href,
            attachment_url,
            tag_href,
            id_prefix,
            web_picture: None,
        }
    }

    /// src of an included copy of a picture from the internet (`HtmlLinks::web_picture`).
    fn set_web_picture(&mut self, web_picture: AttachmentFn<'a>) {
        self.web_picture = Some(web_picture);
    }

    fn prefix(&self, path: &str) -> String {
        self.id_prefix
            .as_ref()
            .map_or_else(String::new, |f| f(path))
    }

    fn fragment(&self, target: &str, heading: &str, block_id: &str) -> String {
        let prefix = self.prefix(target);
        if !block_id.is_empty() {
            return format!("{prefix}{}", HtmlRenderer::block_anchor(block_id));
        }
        if !heading.is_empty() {
            // The anchor of the heading the fragment names (a heading path, a copied fragment
            // without markup) as the heading itself gets it: its block id's, else its text's.
            let parsed = self.vault.note(target).and_then(|n| n.parsed.as_ref());
            let found = parsed.and_then(|p| linked_heading(p, heading).map(|f| (p, f)));
            let Some((p, at)) = found else {
                return format!("{prefix}{}", HtmlRenderer::heading_anchor(heading));
            };
            let b = &p.blocks[at];
            return format!(
                "{prefix}{}",
                if b.id.is_empty() {
                    HtmlRenderer::heading_anchor(&b.text)
                } else {
                    HtmlRenderer::block_anchor(&b.id)
                }
            );
        }
        String::new()
    }

    /// Links for rendering note `note_path` (links resolved from `note_path`); embeds allowed once.
    fn links<'s>(
        &'s self,
        note_path: &str,
        output_note: &str,
        allow_embeds: bool,
    ) -> HtmlLinks<'s> {
        let mut l = HtmlLinks {
            id_prefix: self.prefix(note_path),
            tag_styles: self.vault.input().tag_styles.clone(),
            ..HtmlLinks::default()
        };
        let path = note_path.to_owned();
        l.page = Some(Box::new(move |target, heading, block_id| {
            if target.is_empty() {
                return Some(format!("#{}", self.fragment(&path, heading, block_id)));
            }
            let resolved = self.vault.resolve(target, &path)?;
            if self.vault.note(&resolved).is_some() {
                return Some((self.note_href)(
                    &resolved,
                    &self.fragment(&resolved, heading, block_id),
                ));
            }
            // A canvas: its picture (`ExportVault::drawing_picture`), not its JSON.
            if is_canvas_path(&resolved)
                && let Some(picture) = self.vault.drawing_picture(&resolved)
            {
                return (self.attachment_url)(&picture);
            }
            (self.attachment_url)(&resolved)
        }));
        let path = note_path.to_owned();
        l.drawing = Some(Box::new(move |target| {
            let resolved = self.vault.resolve(target, &path)?;
            let picture = self.vault.drawing_picture(&resolved)?;
            (self.attachment_url)(&picture)
        }));
        let path = note_path.to_owned();
        l.attachment = Some(Box::new(move |target| {
            let resolved = self.vault.resolve(target, &path)?;
            if !self.vault.is_attachment(&resolved) {
                return None;
            }
            (self.attachment_url)(&resolved)
        }));
        l.tag = Some(Box::new(move |tag| self.tag_link(tag)));
        if let Some(web) = &self.web_picture {
            l.web_picture = Some(Box::new(move |url| web(url)));
        }
        if self.vault.input().now.is_some() {
            // (queries need a today)
            let vault = Rc::clone(&self.vault);
            let page = note_path.to_owned();
            l.chart_query = Some(Rc::new(move |query: &str| {
                chart_query_counts(&vault, query, &page)
            }));
        }
        l.block = Some(Box::new(move |id| {
            let (block_path, index) = self.vault.block(id)?;
            let n = self.vault.note(&block_path)?;
            let parsed = n.parsed.as_ref()?;
            Some((
                (self.note_href)(&block_path, &self.fragment(&block_path, "", id)),
                block_text(parsed, index as i64),
            ))
        }));
        if allow_embeds {
            let path = note_path.to_owned();
            let output = output_note.to_owned();
            l.embed = Some(Box::new(move |target, heading, block_id| -> String {
                let Some(resolved) = self.vault.resolve(target, &path) else {
                    return String::new();
                };
                let Some(n) = self.vault.note(&resolved) else {
                    return String::new();
                };
                let Some(parsed) = n.parsed.as_ref() else {
                    return String::new();
                };
                if resolved == path {
                    return String::new();
                }
                if let Some(picture) = self.vault.drawing_picture(&resolved) {
                    return self.drawing_html(n, &picture);
                }
                let inner = HtmlRenderer::new(self.links(&resolved, &output, false));
                let blocks: Vec<usize> = if !block_id.is_empty() {
                    parsed
                        .block_ids
                        .get(block_id)
                        .copied()
                        .into_iter()
                        .collect()
                } else if !heading.is_empty() {
                    section_blocks(parsed, heading)
                } else {
                    Vec::new()
                };
                let title = format!(
                    "<div class=\"embed-title\"><a href=\"{}\">{}</a></div>",
                    esc(&(self.note_href)(
                        &resolved,
                        &self.fragment(&resolved, heading, block_id)
                    )),
                    esc(&parsed.title)
                );
                let body = if blocks.is_empty() && heading.is_empty() && block_id.is_empty() {
                    inner.render_note(parsed)
                } else {
                    inner.render_blocks(parsed, &blocks, 0)
                };
                format!("{title}{body}")
            }));
        }
        l
    }

    fn render_note(&self, n: &VaultNote) -> String {
        // An Obsidian Excalidraw plugin drawing's page: its picture, not the plugin's Markdown.
        if let Some(picture) = self.vault.drawing_picture(&n.path) {
            return format!("<p>{}</p>", self.drawing_html(n, &picture));
        }
        let Some(parsed) = n.parsed.as_ref() else {
            return String::new();
        };
        let renderer = HtmlRenderer::new(self.links(&n.path, &n.path, true));
        renderer.render_note(parsed)
    }

    /// The picture of an Obsidian Excalidraw plugin drawing (`ExportVault::drawing_picture`).
    fn drawing_html(&self, n: &VaultNote, picture: &str) -> String {
        let Some(url) = (self.attachment_url)(picture) else {
            return String::new();
        };
        let title = n.parsed.as_ref().map_or("", |p| p.title.as_str());
        format!(
            "<img class=\"drawing\" src=\"{}\" alt=\"{}\" loading=\"lazy\">",
            esc(&url),
            esc(title)
        )
    }

    /// Where a tag leads: the page it names (SYNTAX §3) when that note is exported, else the tag's
    /// own page (when the export has them).
    fn tag_link(&self, tag: &str) -> String {
        if let Some(page) = self.vault.index().resolve_tag(tag)
            && self.vault.note(&page).is_some()
        {
            return (self.note_href)(&page, "");
        }
        self.tag_href.as_ref().map_or_else(String::new, |f| f(tag))
    }

    fn tags_line(&self, n: &VaultNote) -> String {
        let Some(parsed) = n.parsed.as_ref() else {
            return String::new();
        };
        if parsed.tags.is_empty() {
            return String::new();
        }
        let mut items: Vec<String> = Vec::new();
        for t in &parsed.tags {
            let href = self.tag_link(t);
            if href.is_empty() {
                items.push(format!("<span class=\"tag\">#{}</span>", esc(t)));
            } else {
                items.push(format!(
                    "<a class=\"tag\" href=\"{}\">#{}</a>",
                    esc(&href),
                    esc(t)
                ));
            }
        }
        format!("<p class=\"tags\">{}</p>", items.join(" "))
    }

    fn backlinks(&self, n: &VaultNote) -> String {
        let mut items = String::new();
        let mut seen: HashSet<String> = HashSet::new();
        // An item for a block (None: the page) of a note, once: its title, and the block's text
        // when `excerpt`.
        let mut add = |path: &str, block: Option<usize>, excerpt: bool| {
            let index = block.map_or(-1, |b| b as i64);
            let key = format!("{path}#{index}");
            let Some(source) = self.vault.note(path) else {
                return;
            };
            let Some(parsed) = source.parsed.as_ref() else {
                return;
            };
            if seen.contains(&key) {
                return;
            }
            seen.insert(key);
            items.push_str(&format!(
                "<li><a href=\"{}\">{}</a>",
                esc(&(self.note_href)(path, "")),
                esc(&parsed.title)
            ));
            if excerpt {
                let renderer = HtmlRenderer::new(self.links(path, &n.path, false));
                items.push_str(&format!(
                    "<span class=\"excerpt\">{}</span>",
                    renderer.render_inline(&block_text(parsed, index), false)
                ));
            }
            items.push_str("</li>");
        };
        for b in self.vault.index().backlinks(&n.path) {
            add(&b.path, b.block, true);
        }
        // Tags name pages too: the tagged blocks, and pages tagged as a whole (title only).
        for r in self.vault.index().tag_references(&n.path) {
            add(&r.path, r.block, r.block.is_some());
        }
        if items.is_empty() {
            return String::new();
        }
        format!(
            "<section class=\"backlinks\"><h2>{}</h2><ul>{items}</ul></section>",
            esc(&tr!("IoMessages", "Linked references"))
        )
    }
}

/// URL of vault file `to` from folder `from_dir` of the site. A first segment containing ':' is
/// prefixed with "./": file names may look like schemes ("javascript:alert(1).md" is a valid file
/// name), and a browser would run or open such an href instead of the file.
fn relative_href(from_dir: &str, to: &str) -> String {
    let mut href = encode_link_path(&relative_path(from_dir, to));
    let colon = href.find(':');
    let slash = href.find('/');
    if let Some(c) = colon
        && slash.is_none_or(|s| c < s)
    {
        href.insert_str(0, "./");
    }
    href
}

fn tag_relative_path(tag: &str) -> String {
    format!("tags/{}.html", safe_relative_path(tag, false))
}

static SEARCH_WIKI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"!?\[\[([^\]|]*)(?:\|([^\]]*))?\]\]").expect("the pattern is valid")
});
static SEARCH_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").expect("the pattern is valid"));
static SEARCH_MARKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[*_~=`<>|]+").expect("the pattern is valid"));
static SEARCH_SPACES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ \t\n\x0B\x0C\r]+").expect("the pattern is valid"));

/// A block's text as words for the search index: links as their text, markup characters gone.
fn search_text(markdown: &str) -> String {
    let out = SEARCH_WIKI.replace_all(markdown, "${2} ${1}");
    let out = SEARCH_LINK.replace_all(&out, "${1}");
    let out = SEARCH_MARKS.replace_all(&out, " ");
    let out = SEARCH_SPACES.replace_all(&out, " ");
    out.trim_matches(is_space).to_owned()
}

/// At most this many characters (UTF-16 units) of a page's text go to the search index.
const SEARCH_TEXT_LIMIT: usize = 20000;

/// `search-index.js`: `window.brulionSearch = {none, pages: [{t: title, u: URL from the site's
/// root, p: folder, x: text}]}`.
fn search_index(vault: &ExportVault, html_files: &HashMap<String, String>) -> Vec<u8> {
    let mut pages: Vec<Value> = Vec::new();
    for n in ordered_notes(vault) {
        let Some(parsed) = n.parsed.as_ref() else {
            continue;
        };
        let mut text = String::new();
        for b in &parsed.blocks {
            if utf16_len(&text) >= SEARCH_TEXT_LIMIT {
                break;
            }
            if b.kind == BlockKind::Code && b.lang != "calc" {
                continue;
            }
            let words = search_text(&b.text);
            if !words.is_empty() {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&words);
            }
        }
        let mut page = Object::new();
        page.insert("t", parsed.title.as_str());
        page.insert(
            "u",
            encode_link_path(html_files.get(&n.path).map_or("", String::as_str)),
        );
        let folder = paths::dirname(&n.path);
        if !folder.is_empty() {
            page.insert("p", folder);
        }
        if !text.is_empty() {
            let end = cut_length(&text, SEARCH_TEXT_LIMIT);
            page.insert("x", &text[..end]);
        }
        pages.push(Value::Object(page));
    }
    let mut data = Object::new();
    data.insert("none", tr!("IoMessages", "No pages found."));
    data.insert("pages", Value::Array(pages));
    format!(
        "window.brulionSearch={};\n",
        to_json(&Value::Object(data), JsonFormat::Compact)
    )
    .into_bytes()
}

/// The header's search box (`HtmlSiteOptions::search`).
fn search_box() -> String {
    let label = esc(&tr!("IoMessages", "Search"));
    format!(
        "<form class=\"search\" role=\"search\"><input type=\"search\" id=\"search\" placeholder=\"{label}\" aria-label=\"{label}\" autocomplete=\"off\"><ol class=\"search-results\" id=\"search-results\" hidden></ol></form>"
    )
}

/// The script of the search box for a page in folder `dir` of the site.
fn search_script_tag(dir: &str) -> String {
    let mut root = relative_path(dir, "index.html");
    root.truncate(root.len() - "index.html".len());
    format!(
        "<script src=\"{}search.js\" data-root=\"{}\" defer></script>\n",
        esc(&root),
        esc(&root)
    )
}

/// The site's index page: journals, pages and tags.
fn site_index_page(
    vault: &ExportVault,
    html_files: &HashMap<String, String>,
    tags: &[TagCount],
    tag_files: &HashMap<String, String>,
    footer: &str,
    search_header: &str,
    head: &str,
) -> String {
    let mut journals = String::new();
    let mut pages = String::new();
    for n in ordered_notes(vault) {
        let Some(parsed) = n.parsed.as_ref() else {
            continue;
        };
        let label = if n.journal.is_some() {
            parsed.title.as_str()
        } else {
            paths::strip_markdown_extension(&n.path)
        };
        let link = format!(
            "<li><a href=\"{}\">{}</a></li>",
            esc(&relative_href(
                "",
                html_files.get(&n.path).map_or("", String::as_str)
            )),
            esc(label)
        );
        if n.journal.is_some() {
            journals.push_str(&link);
        } else {
            pages.push_str(&link);
        }
    }
    let mut body = format!(
        "<article>\n<h1 class=\"title\">{}</h1>\n",
        esc(&vault.vault_name())
    );
    if !journals.is_empty() {
        body.push_str(&format!(
            "<h2>{}</h2>\n<ul>{journals}</ul>\n",
            esc(&tr!("IoMessages", "Journals"))
        ));
    }
    if !pages.is_empty() {
        body.push_str(&format!(
            "<h2>{}</h2>\n<ul>{pages}</ul>\n",
            esc(&tr!("IoMessages", "Pages"))
        ));
    }
    if !tags.is_empty() {
        let items: Vec<String> = tags
            .iter()
            .map(|t| {
                format!(
                    "<a class=\"tag\" href=\"{}\">#{}</a> <small>{}</small>",
                    esc(&relative_href(
                        "",
                        tag_files.get(&t.tag).map_or("", String::as_str)
                    )),
                    esc(&t.display),
                    t.count
                )
            })
            .collect();
        body.push_str(&format!(
            "<h2>{}</h2>\n<p>{}</p>\n",
            esc(&tr!("IoMessages", "Tags")),
            items.join(" ")
        ));
    }
    body.push_str("</article>");
    let name = vault.vault_name();
    page_html(
        &name,
        &name,
        "style.css",
        &format!("<nav>{}</nav>{search_header}", esc(&name)),
        &body,
        footer,
        head,
    )
}

fn site_entries(vault: &Rc<ExportVault>, options: &HtmlSiteOptions) -> Vec<FileEntry> {
    let input = vault.input();
    let mut claims = PathClaims::new(None);
    claims.claim("index.html");
    claims.claim("style.css");
    if options.search {
        claims.claim("search.js");
        claims.claim("search-index.js");
    }
    // Attachments and made pictures keep their paths, except one the site's own files took.
    let mut files: HashMap<String, String> = HashMap::new();
    for a in vault.attachments() {
        files.insert(a.path.clone(), claims.claim(&a.path));
    }
    for a in vault.made_pictures() {
        files.insert(a.path.clone(), claims.claim(&a.path));
    }
    let mut html_files: HashMap<String, String> = HashMap::new();
    for n in vault.notes() {
        html_files.insert(
            n.path.clone(),
            claims.claim(&format!(
                "{}.html",
                paths::strip_markdown_extension(&n.path)
            )),
        );
    }
    let tags = vault.index().tags();
    let mut tag_files: HashMap<String, String> = HashMap::new();
    for t in tags.iter() {
        tag_files.insert(t.tag.clone(), claims.claim(&tag_relative_path(&t.tag)));
    }

    let entries: RefCell<Vec<FileEntry>> = RefCell::new(Vec::new());
    let claims = RefCell::new(claims);
    let footer = footer_text(input);
    let search = if options.search {
        search_box()
    } else {
        String::new()
    };
    let head = |dir: &str| -> String {
        if options.search {
            search_script_tag(dir)
        } else {
            String::new()
        }
    };
    // Included copies of pictures from the internet: assets/web/<name>, claimed on first use.
    let web_files: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    let web_file = |url: &str| -> Option<String> {
        if let Some(found) = web_files.borrow().get(url) {
            return Some(found.clone());
        }
        let copy = input.web_pictures.get(url)?;
        if copy.data.is_empty() || mime_for_picture_format(&copy.format).is_empty() {
            return None;
        }
        let path = claims
            .borrow_mut()
            .claim(&format!("assets/web/{}", web_picture_file_name(copy)));
        web_files.borrow_mut().insert(url.to_owned(), path.clone());
        entries
            .borrow_mut()
            .push(FileEntry::new(path.clone(), copy.data.clone()));
        Some(path)
    };
    let html_ref = &html_files;
    let files_ref = &files;
    let tag_files_ref = &tag_files;
    let web_file_ref = &web_file;
    for n in ordered_notes(vault) {
        let Some(parsed) = n.parsed.as_ref() else {
            continue;
        };
        let file = html_files.get(&n.path).cloned().unwrap_or_default();
        let dir = paths::dirname(&file).to_owned();
        let dir_ref: &str = &dir;
        let mut site = Site::new(
            Rc::clone(vault),
            Box::new(move |to, fragment| {
                format!(
                    "{}{}",
                    relative_href(dir_ref, html_ref.get(to).map_or("", String::as_str)),
                    if fragment.is_empty() {
                        String::new()
                    } else {
                        format!("#{fragment}")
                    }
                )
            }),
            Box::new(move |to| {
                Some(relative_href(
                    dir_ref,
                    files_ref.get(to).map_or(to, String::as_str),
                ))
            }),
            Some(Box::new(move |tag| {
                match tag_files_ref.get(&brulion_util::unicode::to_lower(tag)) {
                    Some(f) if !f.is_empty() => relative_href(dir_ref, f),
                    _ => String::new(),
                }
            })),
            None,
        );
        site.set_web_picture(Box::new(move |url| {
            web_file_ref(url).map(|copy| relative_href(dir_ref, &copy))
        }));
        let mut header = format!(
            "<nav><a href=\"{}\">{}</a>",
            esc(&relative_href(dir_ref, "index.html")),
            esc(&vault.vault_name())
        );
        for segment in paths::dirname(&n.path).split('/').filter(|s| !s.is_empty()) {
            header.push_str(&format!(" / {}", esc(segment)));
        }
        header.push_str("</nav>");
        header.push_str(&search);
        let body = format!(
            "<article>\n<h1 class=\"title\">{}</h1>\n{}{}\n</article>\n{}",
            esc(&parsed.title),
            site.tags_line(n),
            site.render_note(n),
            site.backlinks(n)
        );
        let page = page_html(
            &parsed.title,
            &vault.vault_name(),
            &relative_href(dir_ref, "style.css"),
            &header,
            &body,
            &footer,
            &head(dir_ref),
        );
        entries
            .borrow_mut()
            .push(FileEntry::new(file, page.into_bytes()));
    }
    for t in tags.iter() {
        let file = tag_files.get(&t.tag).cloned().unwrap_or_default();
        let dir = paths::dirname(&file).to_owned();
        let mut items = String::new();
        for p in &t.paths {
            if let Some(parsed) = vault.note(p).and_then(|n| n.parsed.as_ref()) {
                items.push_str(&format!(
                    "<li><a href=\"{}\">{}</a></li>",
                    esc(&relative_href(
                        &dir,
                        html_files.get(&**p).map_or("", String::as_str)
                    )),
                    esc(&parsed.title)
                ));
            }
        }
        let title = format!("#{}", t.display);
        let header = format!(
            "<nav><a href=\"{}\">{}</a></nav>{search}",
            esc(&relative_href(&dir, "index.html")),
            esc(&vault.vault_name())
        );
        let body = format!(
            "<article><h1 class=\"title\">{}</h1><ul>{items}</ul></article>",
            esc(&title)
        );
        let page = page_html(
            &title,
            &vault.vault_name(),
            &relative_href(&dir, "style.css"),
            &header,
            &body,
            &footer,
            &head(&dir),
        );
        entries
            .borrow_mut()
            .push(FileEntry::new(file, page.into_bytes()));
    }
    let mut entries = entries.into_inner();
    entries.push(FileEntry::new(
        "index.html",
        site_index_page(
            vault,
            &html_files,
            &tags,
            &tag_files,
            &footer,
            &search,
            &head(""),
        )
        .into_bytes(),
    ));
    entries.push(FileEntry::new("style.css", STYLE_SHEET.as_bytes().to_vec()));
    if options.search {
        entries.push(FileEntry::new(
            "search.js",
            SEARCH_SCRIPT.as_bytes().to_vec(),
        ));
        entries.push(FileEntry::new(
            "search-index.js",
            search_index(vault, &html_files),
        ));
    }
    for a in vault.attachments() {
        entries.push(FileEntry::new(
            files.get(&a.path).cloned().unwrap_or_default(),
            a.data.clone(),
        ));
    }
    for a in vault.made_pictures() {
        entries.push(FileEntry::new(
            files.get(&a.path).cloned().unwrap_or_default(),
            a.data.clone(),
        ));
    }
    entries
}

/// The files of the "html-site" export of a prepared input (`htmlSiteEntries`): what
/// [`crate::exporter::html_site_files`] takes.
pub fn html_site_entries(input: &ExportInput, options: &HtmlSiteOptions) -> Vec<FileEntry> {
    let vault = Rc::new(ExportVault::new(input));
    site_entries(&vault, options)
}

/// The "html-site" exporter.
#[derive(Debug, Clone, Copy, Default)]
pub struct HtmlSiteExporter;

impl Exporter for HtmlSiteExporter {
    fn id(&self) -> &str {
        "html-site"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "HTML website (ZIP)")
    }

    fn file_extension(&self) -> String {
        ".zip".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = Rc::new(ExportVault::new(input));
        // The site in a folder named as the notebook.
        let root = format!("{}/", paths::sanitize_file_name(&vault.vault_name()));
        let mut entries = site_entries(&vault, &HtmlSiteOptions::default());
        for e in &mut entries {
            e.path.insert_str(0, &root);
        }
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("html", ".zip"),
                mime: "application/zip".to_owned(),
                data: vault.zip(&entries),
            }],
            warnings: Vec::new(),
        }
    }
}

/// The "html-single" exporter.
#[derive(Debug, Clone, Copy, Default)]
pub struct HtmlSingleExporter;

impl Exporter for HtmlSingleExporter {
    fn id(&self) -> &str {
        "html-single"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "HTML document")
    }

    fn file_extension(&self) -> String {
        ".html".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = Rc::new(ExportVault::new(input));
        let notes = ordered_notes(&vault);
        let mut anchors: HashMap<String, String> = HashMap::new();
        for (i, n) in notes.iter().enumerate() {
            anchors.insert(n.path.clone(), format!("n{}", i + 1));
        }
        let anchors_ref = &anchors;
        let vault_ref = &vault;
        let web_uris: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
        let web_ref = &web_uris;
        let mut site = Site::new(
            Rc::clone(&vault),
            Box::new(move |to, fragment| {
                format!(
                    "#{}",
                    if fragment.is_empty() {
                        anchors_ref.get(to).map_or("", String::as_str)
                    } else {
                        fragment
                    }
                )
            }),
            Box::new(move |to| {
                let a = vault_ref.attachment(to)?;
                // An HTML attachment as a data: document would run its scripts: a download.
                let mut mime = mime_for_path(to);
                if mime == "text/html" {
                    mime = "application/octet-stream";
                }
                Some(format!(
                    "data:{mime};base64,{}",
                    brulion_qt::base64::encode(&a.data)
                ))
            }),
            None,
            Some(Box::new(move |path| {
                format!("{}-", anchors_ref.get(path).map_or("", String::as_str))
            })),
        );
        // Included copies of pictures from the internet: data: URIs of their bytes (only picture
        // types: a copy is never a document that could run scripts).
        site.set_web_picture(Box::new(move |url| {
            if let Some(found) = web_ref.borrow().get(url) {
                return Some(found.clone());
            }
            let copy = input.web_pictures.get(url)?;
            let mime = mime_for_picture_format(&copy.format);
            if mime.is_empty() || copy.data.is_empty() {
                return None;
            }
            let uri = format!(
                "data:{mime};base64,{}",
                brulion_qt::base64::encode(&copy.data)
            );
            web_ref.borrow_mut().insert(url.to_owned(), uri.clone());
            Some(uri)
        }));
        let mut toc = String::new();
        let mut sections = String::new();
        for n in &notes {
            let Some(parsed) = n.parsed.as_ref() else {
                continue;
            };
            let anchor = anchors.get(&n.path).cloned().unwrap_or_default();
            let label = if n.journal.is_some() {
                parsed.title.as_str()
            } else {
                paths::strip_markdown_extension(&n.path)
            };
            toc.push_str(&format!(
                "<li><a href=\"#{anchor}\">{}</a></li>",
                esc(label)
            ));
            sections.push_str(&format!(
                "<section class=\"note\" id=\"{anchor}\">\n<h1 class=\"title\">{}</h1>\n{}{}\n</section>\n",
                esc(&parsed.title),
                site.tags_line(n),
                site.render_note(n)
            ));
        }
        let name = vault.vault_name();
        let body = format!(
            "<h1>{}</h1>\n<nav class=\"toc\"><h2>{}</h2><ul>{toc}</ul></nav>\n{sections}",
            esc(&name),
            esc(&tr!("IoMessages", "Contents"))
        );
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("", ".html"),
                mime: "text/html".to_owned(),
                data: page_html(
                    &name,
                    &name,
                    "",
                    &esc(&name),
                    &body,
                    &footer_text(input),
                    "",
                )
                .into_bytes(),
            }],
            warnings: Vec::new(),
        }
    }
}

/// The "html-site" exporter for a registry.
pub fn make_html_site_exporter() -> Box<dyn Exporter> {
    Box::new(HtmlSiteExporter)
}

/// The "html-single" exporter for a registry.
pub fn make_html_single_exporter() -> Box<dyn Exporter> {
    Box::new(HtmlSingleExporter)
}
