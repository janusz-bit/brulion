//! HTML importer: .html / .htm files (also a saved web page or a ZIP of a site) converted to
//! Markdown; images (data: URIs and local files) and links to other imported files become
//! attachments and wiki links (`import_html.cpp`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use brulion_qt::{eq_ignoring_case, starts_with_ignoring_case};
use brulion_qurl::Url;
use brulion_text::{TextEncoding, decode_text_as, encoding_from_name};
use brulion_tr::tr;
use brulion_util::paths;

use crate::files::InputFile;
use crate::htmlmarkdown::{
    HtmlImage, HtmlToMarkdownOptions, escape_markdown_text, html_to_markdown,
};
use crate::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN};
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, SourceTree, VaultPath, any_path, attachment_link, decode_data_uri, decode_text,
    extension_for_mime, note_with_frontmatter, page_segment, path_key, strip_common_root,
};
use crate::links::{encode_link_path, percent_decode, wiki_link};
use brulion_markdown::{Value, VariantMap};

fn is_html(path: &str) -> bool {
    matches!(paths::extension(path).as_str(), ".html" | ".htm" | ".xhtml")
}

/// What `QStringConverter::encodingForHtml` reads from the first 1024 bytes of a page: its
/// `<meta ... charset=...>`.
fn declared_charset(data: &[u8]) -> Option<TextEncoding> {
    let head = &data[..data.len().min(1024)];
    let lower: Vec<u8> = head.to_ascii_lowercase();
    let find = |needle: &[u8], from: usize| -> Option<usize> {
        if lower.len() < needle.len() {
            return None;
        }
        (from..=lower.len() - needle.len()).find(|&i| &lower[i..i + needle.len()] == needle)
    };
    let meta = find(b"meta ", 0)?;
    let at = find(b"charset=", meta)? + "charset=".len();
    // The attribute can be closed with a quote or ">" (none valid in a charset name).
    let mut end = at;
    while end < lower.len() {
        let c = lower[end];
        if c == b'"' || c == b'\'' || c == b'>' {
            break;
        }
        end += 1;
    }
    if end >= lower.len() {
        return None;
    }
    let name = std::str::from_utf8(&lower[at..end]).ok()?;
    encoding_from_name(name.trim())
}

/// Text of an HTML file: a BOM or valid UTF-8 wins; otherwise the charset the page declares
/// (`<meta charset>`, e.g. windows-1250 / ISO-8859-2 of old Polish pages) when it is known, else
/// Latin-1 / the detected 8-bit text ([`decode_text`]).
fn decode_html(data: &[u8]) -> String {
    let bom = data.starts_with(b"\xEF\xBB\xBF")
        || data.starts_with(b"\xFF\xFE")
        || data.starts_with(b"\xFE\xFF");
    if !bom {
        if let Ok(text) = std::str::from_utf8(data) {
            return text.to_owned();
        }
        if let Some(declared) = declared_charset(data)
            && declared != TextEncoding::Utf8
        {
            return decode_text_as(data, declared);
        }
    }
    decode_text(data)
}

/// A relative reference ("img/a b.png?x#y" → "img/a b.png"); empty for URLs with a scheme.
fn relative_reference(reference: &str) -> String {
    let mut r = reference.trim().to_owned();
    if r.is_empty()
        || r.starts_with('#')
        || r.starts_with("//")
        || !Url::new(&r).scheme().is_empty()
    {
        return String::new();
    }
    if let Some(cut) = r.find(['?', '#']) {
        r.truncate(cut);
    }
    percent_decode(&r)
}

/// A wiki link to the imported file `local` (a link, unlike an image, never embeds the file) with
/// the link's `label` (Markdown), unless it only repeats the page title or file name or cannot be a
/// wiki link's label.
fn file_link(local: &str, label: &str) -> String {
    let page = paths::is_markdown(local);
    let mut plain = label.replace('\\', "").trim().to_owned();
    if plain.contains('|')
        || plain.contains('[')
        || eq_ignoring_case(
            &plain,
            if page {
                paths::page_title(local)
            } else {
                paths::basename(local)
            },
        )
    {
        plain.clear();
    }
    wiki_link(
        if page {
            paths::strip_markdown_extension(local)
        } else {
            local
        },
        "",
        "",
        &plain,
        false,
    )
}

struct HtmlImporter;

impl Importer for HtmlImporter {
    fn id(&self) -> &str {
        "html"
    }
    fn name(&self) -> String {
        "HTML".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.html", "*.htm", "*.zip"].map(String::from).to_vec()
    }
    fn detect(&self, files: &[InputFile]) -> i32 {
        if any_path(files, &is_html) { 40 } else { 0 }
    }

    fn run(&self, raw_files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let ctx = Rc::new(RefCell::new(ImportContext::new(options, &self.name())));
        let files: Rc<Vec<InputFile>> = Rc::new(strip_common_root(raw_files, None));
        let mut pages = SourceTree::new();
        let mut by_source: HashMap<String, usize> = HashMap::new();
        let mut html_files: Vec<(usize, VaultPath)> = Vec::new();
        for (i, f) in files.iter().enumerate() {
            by_source.insert(path_key(&f.path), i);
            if !is_html(&f.path) || paths::is_ignored(&f.path) {
                continue;
            }
            // (`left(lastIndexOf('.'))`: the whole path without a dot.)
            let stem = f
                .path
                .rfind('.')
                .map_or(f.path.as_str(), |dot| &f.path[..dot]);
            let path = ctx.borrow_mut().claim_page(stem);
            pages.add(&f.path, &path);
            html_files.push((i, path));
        }
        let pages = Rc::new(pages);
        let by_source = Rc::new(by_source);
        // source key → vault path
        let attachments: Rc<RefCell<HashMap<String, VaultPath>>> = Rc::default();
        let missing = Rc::new(RefCell::new(false));
        for (index, path) in &html_files {
            let file = &files[*index];
            let dir = paths::dirname(&file.path).to_owned();
            let page_title = paths::page_title(path).to_owned();
            let image_number = Rc::new(RefCell::new(0i32));
            type LocalFileResolver = Rc<dyn Fn(&str) -> Option<VaultPath>>;
            type HtmlImageRenderer = Rc<dyn Fn(&HtmlImage) -> String>;
            type HtmlLinkRenderer = Rc<dyn Fn(&str, &str) -> Option<String>>;
            let local_file: LocalFileResolver = {
                let (ctx, files, by_source, pages, attachments) = (
                    Rc::clone(&ctx),
                    Rc::clone(&files),
                    Rc::clone(&by_source),
                    Rc::clone(&pages),
                    Rc::clone(&attachments),
                );
                Rc::new(move |reference: &str| {
                    let rel = relative_reference(reference);
                    if rel.is_empty() {
                        return None;
                    }
                    let key = path_key(&if rel.starts_with('/') {
                        paths::normalize(&rel)
                    } else {
                        paths::join(&dir, &rel)
                    });
                    let target = &files[*by_source.get(&key)?];
                    if is_html(&target.path) {
                        return Some(pages.destination(&target.path));
                    }
                    if let Some(found) = attachments.borrow().get(&key) {
                        return Some(found.clone());
                    }
                    let stored = ctx
                        .borrow_mut()
                        .add_attachment_file(paths::basename(&target.path), target);
                    attachments.borrow_mut().insert(key, stored.clone());
                    Some(stored)
                })
            };
            let image: HtmlImageRenderer = {
                let (ctx, missing, local_file, image_number) = (
                    Rc::clone(&ctx),
                    Rc::clone(&missing),
                    Rc::clone(&local_file),
                    Rc::clone(&image_number),
                );
                Rc::new(move |img: &HtmlImage| -> String {
                    if starts_with_ignoring_case(&img.src, "data:") {
                        let Some((mime, bytes)) = decode_data_uri(&img.src) else {
                            return String::new();
                        };
                        let ext = extension_for_mime(&mime);
                        *image_number.borrow_mut() += 1;
                        let name = format!(
                            "{page_title}-{}{}",
                            image_number.borrow(),
                            if ext.is_empty() { ".bin" } else { &ext }
                        );
                        let stored = ctx.borrow_mut().add_attachment(&name, &bytes);
                        return attachment_link(&stored, "");
                    }
                    let scheme = Url::new(img.src.trim()).scheme().to_lowercase();
                    if scheme == "http" || scheme == "https" {
                        return format!(
                            "![{}]({})",
                            escape_markdown_text(&img.alt, false, true),
                            encode_link_path(img.src.trim())
                        );
                    }
                    if let Some(local) = local_file(&img.src) {
                        return attachment_link(&local, "");
                    }
                    *missing.borrow_mut() = true;
                    if img.alt.is_empty() {
                        String::new()
                    } else {
                        escape_markdown_text(&img.alt, false, false)
                    }
                })
            };
            let link: HtmlLinkRenderer = {
                let local_file = Rc::clone(&local_file);
                Rc::new(move |href: &str, label: &str| {
                    local_file(href).map(|local| file_link(&local, label))
                })
            };
            let o = HtmlToMarkdownOptions {
                image: Some(image),
                link: Some(link),
                ..HtmlToMarkdownOptions::default()
            };
            let mut html = decode_html(&file.data);
            html.retain(|c| c != FORMULA_OPEN && c != FORMULA_CLOSE); // only importers write them
            let converted = html_to_markdown(&html, &o);
            let mut body = converted.markdown;
            let mut title = converted.title;
            if body.starts_with("# ") {
                let eol = body.find('\n');
                let h1 = body[2..eol.unwrap_or(body.len())].trim().to_owned();
                if title.is_empty() || eq_ignoring_case(&h1, &title) {
                    title = h1;
                    body = match eol {
                        Some(e) => body[e + 1..].to_owned(),
                        None => String::new(),
                    };
                }
            }
            let mut fm = VariantMap::new();
            if !title.is_empty()
                && !eq_ignoring_case(&page_segment(&title), paths::page_title(path))
            {
                fm.insert("aliases".to_owned(), Value::StringList(vec![title]));
            }
            ctx.borrow_mut()
                .add_page(path, &note_with_frontmatter(&fm, &[], &body));
        }
        if *missing.borrow() {
            ctx.borrow_mut().warn(&tr!(
                "IoMessages",
                "Some images referenced by the HTML files are missing and were left out."
            ));
        }
        ctx.borrow_mut().take()
    }
}

pub fn make_html_importer() -> Box<dyn Importer> {
    Box::new(HtmlImporter)
}
