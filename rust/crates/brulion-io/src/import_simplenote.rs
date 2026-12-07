//! Simplenote importer: the export ZIP's notes.json ("activeNotes"; trashed notes are skipped)
//! (`import_simplenote.cpp`).

use std::sync::LazyLock;

use brulion_markdown::{Value, VariantMap};
use brulion_qt::{eq_ignoring_case, left};
use brulion_qtjson::Object;
use brulion_tr::tr;
use brulion_util::paths;
use regex::Regex;

use crate::files::InputFile;
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, normalize_newlines, note_with_frontmatter, page_segment, tag_name,
    title_from_text, wall_clock,
};
use crate::isotime::iso_instant;

fn is_notes_json(f: &InputFile) -> bool {
    eq_ignoring_case(paths::basename(&f.path), "notes.json")
}

/// The note without its first non-empty line when that line is just `title` ("Title" or
/// "# Title"); otherwise — a longer line shortened for the title, a task, a list item — the whole
/// note, so nothing is lost.
fn body_without_title(content: &str, title: &str) -> String {
    static HEADING_MARKS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^#{1,6}[ \t\n\x0B\x0C\r]+").expect("valid pattern"));
    let normalized = normalize_newlines(content);
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut k = 0;
    while k < lines.len() && lines[k].trim().is_empty() {
        k += 1;
    }
    if k == lines.len() {
        return String::new();
    }
    let first = lines[k].trim();
    let first = HEADING_MARKS.replace(first, "");
    if first.trim() != title {
        return content.to_owned();
    }
    lines[k + 1..].join("\n")
}

struct SimplenoteImporter;

impl Importer for SimplenoteImporter {
    fn id(&self) -> &str {
        "simplenote"
    }
    fn name(&self) -> String {
        "Simplenote".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.zip", "notes.json"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        for f in files {
            if is_notes_json(f)
                && brulion_qtjson::parse(&f.data)
                    .is_ok_and(|d| d.to_object().contains_key("activeNotes"))
            {
                return 95;
            }
        }
        0
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let mut found = false;
        for f in files {
            if !is_notes_json(f) {
                continue;
            }
            let root = match brulion_qtjson::parse(&f.data) {
                Ok(doc) if doc.to_object().contains_key("activeNotes") => doc.to_object(),
                _ => {
                    ctx.warn(&tr!(
                        "IoMessages",
                        "“%1” is not a Simplenote export and was skipped.",
                        f.path
                    ));
                    continue;
                }
            };
            found = true;
            for v in root.value("activeNotes").items() {
                import_note(&v.to_object(), &mut ctx);
            }
        }
        if !found {
            ctx.warn(&tr!(
                "IoMessages",
                "No Simplenote notes (notes.json) were found."
            ));
        }
        ctx.take()
    }
}

fn import_note(n: &Object, ctx: &mut ImportContext) {
    let zone = ctx.options().time_zone.clone();
    let content = n.value("content").to_qstring();
    let created = iso_instant(&n.value("creationDate").to_qstring());
    let modified = iso_instant(&n.value("lastModified").to_qstring());
    let mut title = title_from_text(&content, 80);
    let body = if title.is_empty() {
        content.clone()
    } else {
        body_without_title(&content, &title)
    };
    if title.is_empty() {
        title = format!(
            "Simplenote {}",
            match &created {
                Some(c) => {
                    let local = c.to_zoned_datetime(zone.clone());
                    format!(
                        "{:04}-{:02}-{:02} {:02}-{:02}",
                        local.year(),
                        local.month(),
                        local.day(),
                        local.hour(),
                        local.minute()
                    )
                }
                None => left(&n.value("id").to_qstring(), 8).to_owned(),
            }
        );
    }
    let mut fm = VariantMap::new();
    if let Some(c) = &created {
        fm.insert("created".to_owned(), Value::String(wall_clock(c, &zone)));
    }
    if let Some(m) = &modified {
        fm.insert("updated".to_owned(), Value::String(wall_clock(m, &zone)));
    }
    let tags: Vec<String> = n
        .value("tags")
        .items()
        .iter()
        .map(|t| tag_name(&t.to_qstring()))
        .filter(|name| !name.is_empty())
        .collect();
    if !tags.is_empty() {
        fm.insert("tags".to_owned(), Value::StringList(tags));
    }
    if n.value("pinned").to_bool() {
        fm.insert("pinned".to_owned(), Value::Bool(true));
    }
    let path = ctx.claim_page(&page_segment(&title));
    ctx.add_page(
        &path,
        &note_with_frontmatter(
            &fm,
            &[
                "created".to_owned(),
                "updated".to_owned(),
                "tags".to_owned(),
                "pinned".to_owned(),
            ],
            &body,
        ),
    );
}

pub fn make_simplenote_importer() -> Box<dyn Importer> {
    Box::new(SimplenoteImporter)
}
