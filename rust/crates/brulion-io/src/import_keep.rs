//! Google Keep importer: Google Takeout's Keep folder (one JSON file per note, attachments next to
//! them) (`import_keep.cpp`).

use std::collections::HashMap;

use brulion_markdown::{Value, VariantMap};
use brulion_qt::{simplified, string_to_i64};
use brulion_qtjson::{Object, Value as Json};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::case_fold;
use jiff::Timestamp;

use crate::files::InputFile;
use crate::htmlmarkdown::escape_markdown_text;
use crate::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN, escape_text_formulas};
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, add_title_alias, attachment_link, normalize_newlines, note_with_frontmatter,
    page_segment, path_key, tag_name, title_from_text, wall_clock,
};
use crate::links::encode_link_path;

const MAX_DETECT_FILES: usize = 40;

fn is_keep_note(o: &Object) -> bool {
    (o.contains_key("textContent") || o.contains_key("listContent"))
        && (o.contains_key("userEditedTimestampUsec")
            || o.contains_key("createdTimestampUsec")
            || o.contains_key("isTrashed"))
}

fn from_usec(v: &Json) -> Option<Timestamp> {
    let mut usec = string_to_i64(&v.to_qstring()).unwrap_or(0);
    // (A number beyond qint64, from a damaged file, would make the conversion undefined.)
    let number = v.to_double();
    if number > 0.0 && number < 9e18 {
        usec = number as i64;
    }
    if usec <= 0 {
        return None;
    }
    Timestamp::from_millisecond(usec / 1000).ok()
}

/// What `QString::section('.', 0, -2)` gives: everything before the last dot, "" without one.
fn before_last_dot(s: &str) -> &str {
    s.rfind('.').map_or("", |d| &s[..d])
}

/// The input files by path, by file name and by stem, built once (an export has thousands of
/// notes and attachments — no linear search per attachment).
struct AttachmentFinder<'a> {
    by_path: HashMap<String, &'a InputFile>,
    /// First file with that name.
    by_name: HashMap<String, &'a InputFile>,
    /// First non-JSON file with that stem.
    by_stem: HashMap<String, &'a InputFile>,
}

impl<'a> AttachmentFinder<'a> {
    fn new(files: &'a [InputFile]) -> Self {
        let mut f = AttachmentFinder {
            by_path: HashMap::new(),
            by_name: HashMap::new(),
            by_stem: HashMap::new(),
        };
        for file in files {
            let base = paths::basename(&file.path);
            f.by_path.insert(path_key(&file.path), file);
            f.by_name.entry(case_fold(base)).or_insert(file);
            let stem = before_last_dot(base);
            if !stem.is_empty() && paths::extension(&file.path) != ".json" {
                f.by_stem.entry(case_fold(stem)).or_insert(file);
            }
        }
        f
    }

    /// Input file of an attachment: next to the JSON, else anywhere by name; Takeout sometimes
    /// names the file ".jpeg" while the JSON says ".jpg" (and the other way round).
    fn find(&self, json_path: &str, file_path: &str) -> Option<&'a InputFile> {
        if let Some(f) = self.by_path.get(&path_key(&paths::join(
            paths::dirname(json_path),
            file_path,
        ))) {
            return Some(*f);
        }
        let name = paths::basename(file_path);
        if let Some(f) = self.by_name.get(&case_fold(name)) {
            return Some(*f);
        }
        let stem = before_last_dot(name);
        if stem.is_empty() {
            None
        } else {
            self.by_stem.get(&case_fold(stem)).copied()
        }
    }
}

/// Keep's text without the private-use formula marks of `escape_text_formulas` (htmlutil): only an
/// importer's own formulas may use them, and in the text they would shield its dollars.
fn without_formula_marks(text: &str) -> String {
    text.chars()
        .filter(|&c| c != FORMULA_OPEN && c != FORMULA_CLOSE)
        .collect()
}

fn list_item(text: &str, checked: bool) -> String {
    let normalized = normalize_newlines(text);
    let mut lines = normalized.split('\n');
    let mut out = format!(
        "{}{}",
        if checked { "- [x] " } else { "- [ ] " },
        lines.next().unwrap_or("")
    );
    for line in lines {
        out.push_str("\n  ");
        out.push_str(line);
    }
    out
}

struct KeepImporter;

impl Importer for KeepImporter {
    fn id(&self) -> &str {
        "keep"
    }
    fn name(&self) -> String {
        "Google Keep".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.zip", "*.json"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        let mut checked = 0;
        for f in files {
            if paths::extension(&f.path) != ".json" {
                continue;
            }
            let object = brulion_qtjson::parse(&f.data)
                .map(|d| d.to_object())
                .unwrap_or_default();
            if is_keep_note(&object) {
                return 95;
            }
            checked += 1;
            if checked >= MAX_DETECT_FILES {
                break;
            }
        }
        0
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let finder = AttachmentFinder::new(files);
        for f in files {
            if paths::extension(&f.path) != ".json" {
                continue;
            }
            let Ok(doc) = brulion_qtjson::parse(&f.data) else {
                ctx.warn(&tr!(
                    "IoMessages",
                    "“%1” is not valid JSON and was skipped.",
                    f.path
                ));
                continue;
            };
            let o = doc.to_object();
            if !is_keep_note(&o) || o.value("isTrashed").to_bool() {
                continue;
            }
            import_note(&o, f, &finder, &mut ctx);
        }
        ctx.take()
    }
}

fn import_note(o: &Object, json: &InputFile, finder: &AttachmentFinder, ctx: &mut ImportContext) {
    let zone = ctx.options().time_zone.clone();
    let text = without_formula_marks(&o.value("textContent").to_qstring());
    let mut items: Vec<String> = Vec::new();
    let mut first_item = String::new();
    for v in o.value("listContent").items() {
        let item_text = without_formula_marks(&v.get("text").to_qstring());
        if first_item.is_empty() {
            first_item = item_text.clone();
        }
        items.push(list_item(&item_text, v.get("isChecked").to_bool()));
    }

    let mut title = simplified(&o.value("title").to_qstring());
    if title.is_empty() {
        title = title_from_text(if text.is_empty() { &first_item } else { &text }, 80);
    }
    if title.is_empty() {
        title = paths::page_title(&format!("{}.md", before_last_dot(&json.path))).to_owned();
    }
    let path = ctx.claim_page(&page_segment(&title));

    let mut parts: Vec<String> = Vec::new();
    if !text.trim().is_empty() {
        parts.push(normalize_newlines(&text));
    }
    if !items.is_empty() {
        parts.push(items.join("\n"));
    }
    let mut media: Vec<String> = Vec::new();
    for v in o.value("attachments").items() {
        let file_path = v.get("filePath").to_qstring();
        if file_path.is_empty() {
            continue;
        }
        let Some(file) = finder.find(&json.path, &file_path) else {
            ctx.warn(&tr!(
                "IoMessages",
                "Some attachments referenced by notes are missing in the export."
            ));
            continue;
        };
        let stored = ctx.add_attachment_file(paths::basename(&file.path), file);
        media.push(attachment_link(&stored, ""));
    }
    if !media.is_empty() {
        parts.push(media.join("\n"));
    }
    let mut links: Vec<String> = Vec::new();
    for a in o.value("annotations").items() {
        let url = a.get("url").to_qstring().trim().to_owned();
        if url.is_empty() {
            continue;
        }
        let label = simplified(&a.get("title").to_qstring());
        if label.is_empty() {
            links.push(format!("- <{}>", encode_link_path(&url)));
        } else {
            links.push(format!(
                "- [{}]({})",
                escape_markdown_text(&label, false, true),
                encode_link_path(&url)
            ));
        }
    }
    if !links.is_empty() {
        parts.push(links.join("\n"));
    }

    let mut fm = VariantMap::new();
    if let Some(c) = from_usec(o.value("createdTimestampUsec")) {
        fm.insert("created".to_owned(), Value::String(wall_clock(&c, &zone)));
    }
    if let Some(u) = from_usec(o.value("userEditedTimestampUsec")) {
        fm.insert("updated".to_owned(), Value::String(wall_clock(&u, &zone)));
    }
    let tags: Vec<String> = o
        .value("labels")
        .items()
        .iter()
        .map(|v| tag_name(&v.get("name").to_qstring()))
        .filter(|n| !n.is_empty())
        .collect();
    if !tags.is_empty() {
        fm.insert("tags".to_owned(), Value::StringList(tags));
    }
    if o.value("isPinned").to_bool() {
        fm.insert("pinned".to_owned(), Value::Bool(true));
    }
    if o.value("isArchived").to_bool() {
        fm.insert("archived".to_owned(), Value::Bool(true));
    }
    let color = brulion_util::unicode::to_lower(&o.value("color").to_qstring());
    if !color.is_empty() && color != "default" {
        fm.insert("color".to_owned(), Value::String(color));
    }
    add_title_alias(&mut fm, &simplified(&o.value("title").to_qstring()));
    // Keep's text is written as it is, but its dollars never make formulas ("Cena $10, Netflix
    // 15$"): Keep has none.
    ctx.add_page(
        &path,
        &note_with_frontmatter(
            &fm,
            &[
                "aliases".to_owned(),
                "created".to_owned(),
                "updated".to_owned(),
                "tags".to_owned(),
                "pinned".to_owned(),
                "archived".to_owned(),
                "color".to_owned(),
            ],
            &escape_text_formulas(&parts.join("\n\n")),
        ),
    );
}

pub fn make_keep_importer() -> Box<dyn Importer> {
    Box::new(KeepImporter)
}
