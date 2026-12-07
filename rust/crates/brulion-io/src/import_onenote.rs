//! OneNote importer (docs/IMPORT.md "OneNote"): the notebooks Brulion's Microsoft Graph download
//! wrote (the cloudimport module): `onenote.json` `{"brulion": "onenote-export", "version": 1,
//! "notebooks": [{"id", "name", "groups": [{"id", "name", "groups": […], "sections": […]}],
//! "sections": [{"id", "name", "pages": [{"id", "guid", "title", "level", "order", "created",
//! "modified", "file": "pages/…html"}]}]}], "resources": {"<Graph resource URL>": {"file":
//! "resources/…", "name"?, "type"?}}}` next to the pages' HTML and the downloaded resources.
//!
//! Notebooks, section groups and sections become folders; pages become pages, a page's subpages
//! (OneNote's page levels) a folder with its name next to it ("Plan.md" and
//! "Plan/Szczegóły.md"). The page HTML (Graph's output HTML) is converted with
//! [`html_to_markdown`]: to-do tags become tasks (`- [ ]` / `- [x]`), other note tags tags
//! (#important), pictures (the full-resolution ones) and attached files attachments, links to
//! other pages of the import wiki links, embedded videos links; OneNote's OCR text of pictures is
//! dropped (`import_onenote.cpp`).
//!
//! The converter's callbacks are `'static`, so the resource files the manifest names are copied
//! once for the run (the C++ points at the input); the pages are read from the input.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_markdown::{Value, VariantMap};
use brulion_qt::{simplified, starts_with_ignoring_case};
use brulion_qtjson::{Object, Value as Json};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::case_fold;
use regex::Regex;

use crate::files::InputFile;
use crate::htmlmarkdown::{HtmlImage, HtmlToMarkdownOptions, html_to_markdown};
use crate::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN, decode_html_entities, html_attribute};
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, VaultPath, add_title_alias, attachment_link, decode_text, extension_for_mime,
    note_with_frontmatter, page_segment, tag_name, wall_clock,
};
use crate::iomsg::plural;
use crate::isotime::iso_instant;
use crate::links::{percent_decode, wiki_link};

/// Pages larger than this are not converted (a link to the HTML file instead).
const MAX_PAGE_HTML: usize = 8 * 1024 * 1024;
/// Deepest nesting of section groups followed.
const MAX_GROUP_DEPTH: usize = 16;

fn is_manifest(o: &Object) -> bool {
    o.value("brulion").to_qstring() == "onenote-export" && o.value("notebooks").is_array()
}

/// A page-id GUID from a OneNote link ("…&page-id={3A…}&end", "page-id=3a…").
fn page_guid(href: &str) -> String {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"page-id=\{?([0-9a-fA-F-]{36})\}?").expect("valid pattern"));
    RE.captures(href)
        .map(|m| brulion_util::unicode::to_lower(&m[1]))
        .unwrap_or_default()
}

/// The page title of a onenote: link ("…Sekcja.one#Strona&section-id=…").
fn link_title(href: &str) -> String {
    let Some(hash) = href.find('#') else {
        return String::new();
    };
    let end = href[hash + 1..]
        .find('&')
        .map_or(href.len(), |e| hash + 1 + e);
    simplified(&percent_decode(&href[hash + 1..end]))
}

#[derive(Debug, Clone, Default)]
struct PageRef {
    guid: String,
    title: String,
    level: usize,
    file: String,
    created: String,
    modified: String,
    path: VaultPath,
}

#[derive(Debug, Default)]
struct SectionRef {
    name: String,
    /// Relative to the target folder.
    folder: String,
    pages: Vec<PageRef>,
}

struct Run {
    ctx: Rc<RefCell<ImportContext>>,
    /// Folder of onenote.json in the input.
    root: String,
    files: Rc<HashMap<String, Rc<InputFile>>>,
    resources: Object,
    sections: Vec<SectionRef>,
    page_by_guid: HashMap<String, VaultPath>,
    /// Folded title → the first page.
    page_by_title: HashMap<String, VaultPath>,
    /// Resource URL → vault path.
    attachments: HashMap<String, VaultPath>,
    missing_resources: i64,
    unresolved_links: i64,
    large_pages: i64,
    missing_pages: i64,
}

fn input_path(root: &str, relative: &str) -> Option<String> {
    if relative.is_empty() {
        return None;
    }
    Some(if root.is_empty() {
        relative.to_owned()
    } else {
        format!("{root}/{relative}")
    })
}

/// Sections of a notebook or section group (and of its groups) in order.
fn collect(container: &Json, folder: &str, depth: usize, run: &mut Run) {
    for s in container.get("sections").items() {
        let mut section = SectionRef {
            name: simplified(&s.get("name").to_qstring()),
            ..SectionRef::default()
        };
        section.folder = format!(
            "{folder}/{}",
            page_segment(&if section.name.is_empty() {
                tr!("IoMessages", "Section")
            } else {
                section.name.clone()
            })
        );
        let mut ordered: Vec<(i32, PageRef)> = Vec::new();
        for (i, p) in s.get("pages").items().iter().enumerate() {
            let reference = PageRef {
                guid: brulion_util::unicode::to_lower(&p.get("guid").to_qstring())
                    .replace(['{', '}'], ""),
                title: simplified(&p.get("title").to_qstring()),
                level: p.get("level").to_int().clamp(0, 16) as usize,
                file: p.get("file").to_qstring(),
                created: p.get("created").to_qstring(),
                modified: p.get("modified").to_qstring(),
                path: String::new(),
            };
            let order = if p.as_object().is_some_and(|o| o.contains_key("order")) {
                p.get("order").to_int()
            } else {
                i as i32
            };
            ordered.push((order, reference));
        }
        ordered.sort_by_key(|o| o.0);
        section.pages = ordered.into_iter().map(|o| o.1).collect();
        run.sections.push(section);
    }
    if depth >= MAX_GROUP_DEPTH {
        return;
    }
    for g in container.get("groups").items() {
        let name = simplified(&g.get("name").to_qstring());
        collect(
            g,
            &format!(
                "{folder}/{}",
                page_segment(&if name.is_empty() {
                    tr!("IoMessages", "Section group")
                } else {
                    name
                })
            ),
            depth + 1,
            run,
        );
    }
}

/// Paths of a section's pages: a page's subpages (the next pages one level deeper) go into a
/// folder named after it.
fn place_pages(section: &mut SectionRef, run: &mut Run) {
    // Segments of the pages above, by level.
    let mut parents: Vec<String> = Vec::new();
    for p in &mut section.pages {
        let title = if p.title.is_empty() {
            tr!("IoMessages", "Untitled page")
        } else {
            p.title.clone()
        };
        let level = p.level.min(parents.len());
        parents.truncate(level);
        let mut segments = vec![section.folder.clone()];
        segments.extend(parents.iter().cloned());
        segments.push(page_segment(&title));
        p.path = run.ctx.borrow_mut().claim_page(&segments.join("/"));
        parents.push(paths::page_title(&p.path).to_owned());
        if !p.guid.is_empty() {
            run.page_by_guid.insert(p.guid.clone(), p.path.clone());
        }
        run.page_by_title
            .entry(case_fold(&title))
            .or_insert_with(|| p.path.clone());
    }
}

/// The vault path of a resource (added once), "" when it was not downloaded.
fn resource(url: &str, fallback_name: &str, run: &mut Run) -> String {
    if let Some(found) = run.attachments.get(url) {
        return found.clone();
    }
    let r = run.resources.value(url).to_object();
    let file = input_path(&run.root, &r.value("file").to_qstring())
        .and_then(|p| run.files.get(&p).cloned());
    let Some(f) = file else {
        run.missing_resources += 1;
        return String::new();
    };
    let mut name = r.value("name").to_qstring().trim().to_owned();
    if name.is_empty() {
        name = fallback_name.to_owned();
    }
    if name.is_empty() {
        name = paths::basename(&f.path).to_owned();
    } else if paths::extension(&name).is_empty() {
        name.push_str(&extension_for_mime(&r.value("type").to_qstring()));
    }
    let path = run.ctx.borrow_mut().add_attachment_file(&name, &f);
    run.attachments.insert(url.to_owned(), path.clone());
    path
}

/// Graph's page HTML made ready for `html_to_markdown`: to-do tags as checkboxes, other tags as
/// markers, attached files as links, the full-resolution pictures, no OCR alt texts.
fn prepare(html: &str, object_names: &mut HashMap<String, String>) -> String {
    static TAGGED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"<([a-zA-Z][a-zA-Z0-9]*)\b([^>]*?\bdata-tag[ \t\n\x0B\x0C\r]*=[ \t\n\x0B\x0C\r]*"([^"]*)"[^>]*)>"#,
        )
        .expect("valid pattern")
    });
    static OBJECT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<object\b([^>]*?)/?>(?:[ \t\n\x0B\x0C\r]*</object>)?")
            .expect("valid pattern")
    });
    static IMG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<img\b([^>]*)>").expect("valid pattern"));
    let html: String = html
        .chars()
        .filter(|&c| c != FORMULA_OPEN && c != FORMULA_CLOSE)
        .collect();
    // Tags: data-tag="to-do", "to-do:completed", "important,question".
    let mut out = String::new();
    let mut last = 0;
    for m in TAGGED.captures_iter(&html) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&html[last..whole.end()]);
        last = whole.end();
        let mut insert = String::new();
        for raw in m[3].split(',') {
            let tag = brulion_util::unicode::to_lower(raw.trim());
            if tag == "to-do" {
                insert.insert_str(0, "<input type=\"checkbox\">");
            } else if tag == "to-do:completed" {
                insert.insert_str(0, "<input type=\"checkbox\" checked>");
            } else if !tag.is_empty() {
                let hex: String = tag.bytes().map(|b| format!("{b:02x}")).collect();
                insert.push_str(&format!("BRULIONTAG{hex}END "));
            }
        }
        out.push_str(&insert);
    }
    out.push_str(&html[last..]);
    let html = std::mem::take(&mut out);
    // <object data-attachment="Plan.pdf" type="application/pdf" data="…/resources/…/$value"/>
    last = 0;
    for m in OBJECT.captures_iter(&html) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&html[last..whole.start()]);
        last = whole.end();
        let attrs = &m[1];
        let url = decode_html_entities(&html_attribute(attrs, "data").unwrap_or_default());
        let name =
            decode_html_entities(&html_attribute(attrs, "data-attachment").unwrap_or_default());
        if url.is_empty() {
            continue;
        }
        object_names.insert(url.clone(), name.clone());
        out.push_str(&format!(
            "<p><a href=\"{}\">{}</a></p>",
            brulion_qt::to_html_escaped(&url),
            brulion_qt::to_html_escaped(if name.is_empty() { &url } else { &name })
        ));
    }
    out.push_str(&html[last..]);
    let html = std::mem::take(&mut out);
    // <img src="…" data-fullres-src="…" alt="OCR text">: the full resolution, no alt.
    last = 0;
    for m in IMG.captures_iter(&html) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&html[last..whole.start()]);
        last = whole.end();
        let attrs = &m[1];
        let mut src = html_attribute(attrs, "data-fullres-src").unwrap_or_default();
        if src.is_empty() {
            src = html_attribute(attrs, "src").unwrap_or_default();
        }
        // A paragraph of its own: after a list it would join the list's last item.
        out.push_str(&format!("<p><img src=\"{src}\"></p>"));
    }
    out.push_str(&html[last..]);
    out
}

fn tags_back(markdown: &str) -> String {
    static MARKER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"BRULIONTAG([0-9a-f]+)END ?").expect("valid pattern"));
    let mut out = String::new();
    let mut last = 0;
    for m in MARKER.captures_iter(markdown) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&markdown[last..whole.start()]);
        last = whole.end();
        let hex = &m[1];
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
            .collect();
        let tag = tag_name(&brulion_qt::from_utf8(&bytes).replace(':', "-"));
        if !tag.is_empty() {
            out.push_str(&format!("#{tag} "));
        }
    }
    out.push_str(&markdown[last..]);
    out
}

fn write_page(
    p: &PageRef,
    run: &Rc<RefCell<Run>>,
    by_path: &HashMap<&str, &InputFile>,
    importer_name: &str,
) {
    let (file, ctx, zone) = {
        let r = run.borrow();
        let file =
            input_path(&r.root, &p.file).and_then(|path| by_path.get(path.as_str()).copied());
        let zone = r.ctx.borrow().options().time_zone.clone();
        (file, Rc::clone(&r.ctx), zone)
    };
    let Some(f) = file else {
        run.borrow_mut().missing_pages += 1;
        return;
    };
    let mut fm = VariantMap::new();
    if let Some(c) = iso_instant(&p.created) {
        fm.insert("created".to_owned(), Value::String(wall_clock(&c, &zone)));
    }
    if let Some(u) = iso_instant(&p.modified) {
        fm.insert("updated".to_owned(), Value::String(wall_clock(&u, &zone)));
    }
    fm.insert("source".to_owned(), Value::String(importer_name.to_owned()));
    add_title_alias(&mut fm, &p.title);
    let order = [
        "aliases".to_owned(),
        "created".to_owned(),
        "updated".to_owned(),
        "source".to_owned(),
    ];
    if f.data.len() > MAX_PAGE_HTML {
        run.borrow_mut().large_pages += 1;
        let html = ctx
            .borrow_mut()
            .add_attachment(&format!("{}.html", paths::page_title(&p.path)), &f.data);
        ctx.borrow_mut().add_page(
            &p.path,
            &note_with_frontmatter(&fm, &order, &attachment_link(&html, "")),
        );
        return;
    }
    let mut object_names: HashMap<String, String> = HashMap::new();
    let html = prepare(&decode_text(&f.data), &mut object_names);
    let object_names = Rc::new(object_names);
    let picture_name = paths::page_title(&p.path).to_owned();
    let image = {
        let run = Rc::clone(run);
        Rc::new(move |image: &HtmlImage| -> String {
            if !run.borrow().resources.contains_key(&image.src) {
                let scheme = Url::new(&image.src).scheme().to_lowercase();
                if scheme == "https" || scheme == "http" {
                    return format!("![]({})", image.src.replace(' ', "%20"));
                }
                return String::new();
            }
            let path = resource(&image.src, &picture_name, &mut run.borrow_mut());
            if path.is_empty() {
                String::new()
            } else {
                format!("![[{path}]]")
            }
        })
    };
    let link = {
        let run = Rc::clone(run);
        let object_names = Rc::clone(&object_names);
        Rc::new(move |href: &str, label: &str| -> Option<String> {
            let name = object_names.get(href).cloned().unwrap_or_default();
            if run.borrow().resources.contains_key(href) {
                let path = resource(href, &name, &mut run.borrow_mut());
                if path.is_empty() {
                    return Some(label.to_owned());
                }
                return Some(attachment_link(&path, &name));
            }
            if starts_with_ignoring_case(href, "onenote:") || href.contains("page-id=") {
                let mut r = run.borrow_mut();
                let mut target = r
                    .page_by_guid
                    .get(&page_guid(href))
                    .cloned()
                    .unwrap_or_default();
                if target.is_empty() {
                    target = r
                        .page_by_title
                        .get(&case_fold(&link_title(href)))
                        .cloned()
                        .unwrap_or_default();
                }
                if target.is_empty() {
                    r.unresolved_links += 1;
                    return Some(label.to_owned());
                }
                return Some(wiki_link(
                    paths::strip_markdown_extension(&target),
                    "",
                    "",
                    if label == paths::page_title(&target) {
                        ""
                    } else {
                        label
                    },
                    false,
                ));
            }
            None
        })
    };
    let o = HtmlToMarkdownOptions {
        embeds_as_links: true,
        image: Some(image),
        link: Some(link),
        ..HtmlToMarkdownOptions::default()
    };
    let mut body = html_to_markdown(&html, &o).markdown;
    body = tags_back(&body);
    ctx.borrow_mut()
        .add_page(&p.path, &note_with_frontmatter(&fm, &order, &body));
}

fn import_manifest(
    manifest: &Json,
    root: &str,
    files: &[InputFile],
    ctx: &Rc<RefCell<ImportContext>>,
    importer_name: &str,
) {
    // The manifest's resources, copied once.
    let mut wanted: HashMap<String, Rc<InputFile>> = HashMap::new();
    let by_path: HashMap<&str, &InputFile> = files.iter().map(|f| (f.path.as_str(), f)).collect();
    let resources = manifest.get("resources").to_object();
    for (_, r) in resources.iter() {
        if let Some(path) = input_path(root, &r.get("file").to_qstring())
            && let Some(f) = by_path.get(path.as_str())
        {
            wanted.insert(path, Rc::new((*f).clone()));
        }
    }
    let mut run = Run {
        ctx: Rc::clone(ctx),
        root: root.to_owned(),
        files: Rc::new(HashMap::new()),
        resources,
        sections: Vec::new(),
        page_by_guid: HashMap::new(),
        page_by_title: HashMap::new(),
        attachments: HashMap::new(),
        missing_resources: 0,
        unresolved_links: 0,
        large_pages: 0,
        missing_pages: 0,
    };
    for nb in manifest.get("notebooks").items() {
        let name = simplified(&nb.get("name").to_qstring());
        collect(
            nb,
            &page_segment(&if name.is_empty() {
                tr!("IoMessages", "Notebook")
            } else {
                name
            }),
            0,
            &mut run,
        );
    }
    run.files = Rc::new(wanted);
    // Paths first (links between pages need them), then the pages.
    let mut sections = std::mem::take(&mut run.sections);
    for s in &mut sections {
        place_pages(s, &mut run);
    }
    let run = Rc::new(RefCell::new(run));
    for s in &sections {
        for p in &s.pages {
            write_page(p, &run, &by_path, importer_name);
        }
    }
    let r = run.borrow();
    let mut c = ctx.borrow_mut();
    if r.missing_resources > 0 {
        c.warn(&plural(
            "%n picture(s) or file(s) were not downloaded and were left out.",
            r.missing_resources,
        ));
    }
    if r.unresolved_links > 0 {
        c.warn(&plural(
            "%n link(s) lead to OneNote pages outside the import; their text was kept.",
            r.unresolved_links,
        ));
    }
    if r.large_pages > 0 {
        c.warn(&plural(
            "%n page(s) are too large to convert; they were saved as HTML files.",
            r.large_pages,
        ));
    }
    if r.missing_pages > 0 {
        c.warn(&plural(
            "%n page(s) were not downloaded and were left out.",
            r.missing_pages,
        ));
    }
}

struct OneNoteImporter;

impl Importer for OneNoteImporter {
    fn id(&self) -> &str {
        "onenote"
    }
    fn name(&self) -> String {
        "OneNote".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.json", "*.zip"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        for f in files {
            if paths::basename(&f.path) == "onenote.json"
                && f.data.windows(14).any(|w| w == b"onenote-export")
                && brulion_qtjson::parse(&f.data).is_ok_and(|d| is_manifest(&d.to_object()))
            {
                return 95;
            }
        }
        0
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let ctx = Rc::new(RefCell::new(ImportContext::new(options, &self.name())));
        let mut manifests = 0;
        for f in files {
            if paths::basename(&f.path) != "onenote.json" {
                continue;
            }
            let parsed = brulion_qtjson::parse(&f.data);
            let o = parsed.as_ref().map(|d| d.to_object()).unwrap_or_default();
            if parsed.is_err() || !is_manifest(&o) {
                ctx.borrow_mut().warn(&tr!(
                    "IoMessages",
                    "“%1” is not a OneNote download and was skipped.",
                    f.path
                ));
                continue;
            }
            manifests += 1;
            import_manifest(
                &Json::Object(o),
                paths::dirname(&f.path),
                files,
                &ctx,
                &self.name(),
            );
        }
        if manifests == 0 {
            ctx.borrow_mut().warn(&tr!(
                "IoMessages",
                "No OneNote download was found: sign in to Microsoft to download the notebooks."
            ));
        }
        ctx.borrow_mut().take()
    }
}

pub fn make_onenote_importer() -> Box<dyn Importer> {
    Box::new(OneNoteImporter)
}
