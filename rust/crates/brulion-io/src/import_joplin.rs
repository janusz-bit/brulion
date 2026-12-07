//! Joplin importer: JEX archives / RAW exports (one "<id>.md" per item with a metadata footer:
//! notes type 1, notebooks 2, resources 4, tags 5, note-tag links 6) and the "MD - Markdown +
//! Front Matter" export (notebook folders, _resources/) (`import_joplin.cpp`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use brulion_markdown::frontmatter::parse_frontmatter;
use brulion_markdown::tokens;
use brulion_markdown::{Value, VariantMap};
use brulion_qt::{eq_ignoring_case, string_to_i32, string_to_i64, to_double};
use brulion_tr::tr;
use brulion_util::paths;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use regex::{Captures, Regex};

use crate::files::InputFile;
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, TreeImport, VaultPath, add_title_alias, any_path, attachment_link, decode_text,
    extension_for_mime, import_tree, normalize_newlines, note_with_frontmatter, page_segment,
    path_key, strip_common_root, tag_name, wall_clock,
};
use crate::isotime::iso_instant;
use crate::links::wiki_link;

const NOTE_TYPE: i32 = 1;
const FOLDER_TYPE: i32 = 2;
const RESOURCE_TYPE: i32 = 4;
const TAG_TYPE: i32 = 5;
const NOTE_TAG_TYPE: i32 = 6;

#[derive(Debug, Default)]
struct Item {
    id: String,
    kind: i32,
    title: String,
    body: String,
    meta: HashMap<String, String>,
}

impl Item {
    fn meta(&self, key: &str) -> &str {
        self.meta.get(key).map_or("", String::as_str)
    }
}

/// An item file of a RAW export: "<32 hex digits>.md".
fn is_raw_item(path: &str) -> bool {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(^|/)[0-9a-fA-F]{32}\.md$").expect("valid pattern"));
    RE.is_match(path)
}

/// Parse a RAW item: title line, blank line, body, blank line, `key: value` metadata.
fn parse_item(content: &str) -> Option<Item> {
    static META_LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([a-z_]+): ?(.*)$").expect("valid pattern"));
    let unified = content.replace("\r\n", "\n");
    let lines: Vec<&str> = unified.split('\n').collect();
    let mut end = lines.len();
    while end > 0 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    let mut start = end;
    let mut item = Item::default();
    while start > 0 {
        let Some(m) = META_LINE.captures(lines[start - 1]) else {
            break;
        };
        item.meta.insert(m[1].to_owned(), m[2].to_owned());
        start -= 1;
    }
    if !item.meta.contains_key("id") || !item.meta.contains_key("type_") {
        return None;
    }
    item.id = brulion_util::unicode::to_lower(item.meta("id").trim());
    item.kind = string_to_i32(item.meta("type_")).unwrap_or(0);
    if start > 0 {
        item.title = lines[0].trim().to_owned();
        // Body: after the title and its blank line, up to the blank line before the metadata.
        let mut body_end = start;
        if body_end > 0 && lines[body_end - 1].trim().is_empty() {
            body_end -= 1;
        }
        item.body = if body_end > 2 {
            lines[2..body_end].join("\n")
        } else {
            String::new()
        };
    }
    Some(item)
}

fn iso_time(value: &str) -> Option<Timestamp> {
    let mut v: Vec<char> = value.trim().chars().collect();
    if v.len() > 10 && v[10] == ' ' {
        v[10] = 'T';
    }
    iso_instant(&v.into_iter().collect::<String>())
}

/// A note or notebook in Joplin's trash (deleted_time set, Joplin 3).
fn is_deleted(item: &Item) -> bool {
    string_to_i64(item.meta("deleted_time").trim()).unwrap_or(0) > 0
}

fn ms_time(value: &str) -> Option<Timestamp> {
    let ms = string_to_i64(value.trim()).unwrap_or(0);
    if ms > 0 {
        Timestamp::from_millisecond(ms).ok()
    } else {
        None
    }
}

/// `text` with each match of `re` replaced by `replacement(match)`.
fn replace_each(
    text: &str,
    re: &Regex,
    replacement: &mut dyn FnMut(&Captures) -> String,
) -> String {
    let mut out = String::new();
    let mut last = 0;
    for m in re.captures_iter(text) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&text[last..whole.start()]);
        out.push_str(&replacement(&m));
        last = whole.end();
    }
    out.push_str(&text[last..]);
    out
}

fn task_line(
    title: &str,
    done: bool,
    due: Option<Timestamp>,
    completed: Option<Timestamp>,
    zone: &TimeZone,
) -> String {
    let mut line = format!("{}{title}", if done { "- [x] " } else { "- [ ] " });
    if let Some(due) = due {
        line.push_str(&format!(" {} {}", tokens::REMINDER, wall_clock(&due, zone)));
    }
    if done && let Some(completed) = completed {
        line.push_str(&format!(
            " {} {}",
            tokens::DONE,
            brulion_dates::iso_date(completed.to_zoned_datetime(zone.clone()).date())
        ));
    }
    line
}

/// The notebook `folder_id` names and the notebooks above it, innermost first (a cycle of parents
/// ends the chain).
fn folder_chain<'i>(folders: &HashMap<String, &'i Item>, folder_id: &str) -> Vec<&'i Item> {
    let mut chain: Vec<&'i Item> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut id = brulion_util::unicode::to_lower(folder_id.trim());
    while !id.is_empty() && folders.contains_key(&id) && !seen.contains(&id) {
        seen.insert(id.clone());
        let folder = folders[&id];
        chain.push(folder);
        id = brulion_util::unicode::to_lower(folder.meta("parent_id").trim());
    }
    chain
}

struct JoplinImporter;

impl Importer for JoplinImporter {
    fn id(&self) -> &str {
        "joplin"
    }
    fn name(&self) -> String {
        "Joplin".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.jex", "*.zip", "*.md"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        if files
            .iter()
            .any(|f| is_raw_item(&f.path) && f.data.windows(8).any(|w| w == b"\ntype_: "))
        {
            return 95;
        }
        let resources = any_path(files, &|p| {
            p.starts_with("_resources/") || p.contains("/_resources/")
        });
        if resources && any_path(files, &paths::is_markdown) {
            60
        } else {
            0
        }
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let mut items: Vec<Item> = Vec::new();
        for f in files {
            if !is_raw_item(&f.path) {
                continue;
            }
            if let Some(item) = parse_item(&decode_text(&f.data)) {
                items.push(item);
            }
        }
        if items.is_empty() {
            import_markdown_export(files, &mut ctx);
        } else {
            import_raw(&items, files, &mut ctx);
        }
        ctx.take()
    }
}

fn import_raw(items: &[Item], files: &[InputFile], ctx: &mut ImportContext) {
    static MD_LINK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(!?)\[([^\]\n]*)\]\(:/([0-9a-fA-F]{32})\)").expect("valid pattern")
    });
    static HTML_IMG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)<img\b[^>]*\bsrc=["']:/([0-9a-fA-F]{32})["'][^>]*>"#)
            .expect("valid pattern")
    });
    let zone = ctx.options().time_zone.clone();
    let mut folders: HashMap<String, &Item> = HashMap::new();
    let mut resources: HashMap<String, &Item> = HashMap::new();
    let mut tag_names: HashMap<String, String> = HashMap::new();
    let mut note_tags: HashMap<String, Vec<String>> = HashMap::new();
    let mut notes: Vec<&Item> = Vec::new();
    // Joplin 3 trash
    let mut deleted_folders: HashSet<String> = HashSet::new();
    for it in items {
        if it.kind != FOLDER_TYPE {
            continue;
        }
        folders.insert(it.id.clone(), it);
        if is_deleted(it) {
            deleted_folders.insert(it.id.clone());
        }
    }
    // A note in the trash, or in a notebook (or sub-notebook) in the trash.
    let in_trash = |it: &Item| {
        is_deleted(it)
            || folder_chain(&folders, it.meta("parent_id"))
                .iter()
                .any(|folder| deleted_folders.contains(&folder.id))
    };
    for it in items {
        match it.kind {
            NOTE_TYPE => {
                if !in_trash(it) {
                    notes.push(it);
                }
            }
            RESOURCE_TYPE => {
                resources.insert(it.id.clone(), it);
            }
            TAG_TYPE => {
                tag_names.insert(it.id.clone(), it.title.clone());
            }
            NOTE_TAG_TYPE => {
                note_tags
                    .entry(brulion_util::unicode::to_lower(it.meta("note_id").trim()))
                    .or_default()
                    .push(brulion_util::unicode::to_lower(it.meta("tag_id").trim()));
            }
            _ => {}
        }
    }
    // Resource data files: "resources/<id>.<ext>" (or without extension).
    let mut resource_files: HashMap<String, &InputFile> = HashMap::new();
    for f in files {
        let base = paths::basename(&f.path);
        let stem = brulion_util::unicode::to_lower(base.split('.').next().unwrap_or(""));
        if resources.contains_key(&stem) && !is_raw_item(&f.path) {
            resource_files.insert(stem, f);
        }
    }
    let folder_path = |folder_id: &str| -> String {
        let mut segments: Vec<String> = Vec::new();
        for folder in folder_chain(&folders, folder_id) {
            segments.insert(0, page_segment(&folder.title));
        }
        segments.join("/")
    };

    // Pages first, so links between notes can be resolved.
    let mut note_paths: HashMap<String, VaultPath> = HashMap::new();
    let mut title_count: HashMap<String, usize> = HashMap::new();
    for n in &notes {
        let folder = folder_path(n.meta("parent_id"));
        let title = page_segment(&if n.title.is_empty() {
            tr!("IoMessages", "Untitled")
        } else {
            n.title.clone()
        });
        let path = ctx.claim_page(&if folder.is_empty() {
            title
        } else {
            format!("{folder}/{title}")
        });
        *title_count
            .entry(path_key(paths::page_title(&path)))
            .or_default() += 1;
        note_paths.insert(n.id.clone(), path);
    }
    let mut resource_paths: HashMap<String, VaultPath> = HashMap::new();
    let mut resource_path = |ctx: &mut ImportContext, id: &str| -> Option<VaultPath> {
        if let Some(found) = resource_paths.get(id) {
            return Some(found.clone());
        }
        let res = resources.get(id)?;
        let file = resource_files.get(id)?;
        let mut file_name = res.meta("filename").trim().to_owned();
        if file_name.is_empty() {
            file_name = res.title.clone();
        }
        let ext = res.meta("file_extension").trim().to_owned();
        if file_name.is_empty() {
            file_name = format!(
                "{id}{}",
                if ext.is_empty() {
                    extension_for_mime(res.meta("mime"))
                } else {
                    format!(".{ext}")
                }
            );
        } else if paths::extension(&file_name).is_empty() && !ext.is_empty() {
            file_name.push_str(&format!(".{ext}"));
        }
        let path = ctx.add_attachment_file(paths::basename(&file_name), file);
        resource_paths.insert(id.to_owned(), path.clone());
        Some(path)
    };
    let note_target = |path: &str| -> String {
        let title = paths::page_title(path);
        if title_count.get(&path_key(title)).copied().unwrap_or(0) > 1 {
            paths::strip_markdown_extension(path).to_owned()
        } else {
            title.to_owned()
        }
    };

    let mut missing = false;
    for n in &notes {
        let mut body = replace_each(&n.body, &MD_LINK, &mut |m| {
            let id = brulion_util::unicode::to_lower(&m[3]);
            let label = &m[2];
            if let Some(note) = note_paths.get(&id) {
                let target = note_target(note);
                let same_label = label.is_empty()
                    || eq_ignoring_case(label, paths::basename(&target))
                    || label.contains('|');
                return wiki_link(&target, "", "", if same_label { "" } else { label }, false);
            }
            if let Some(res) = resource_path(ctx, &id) {
                let same_label = label.is_empty()
                    || label.contains('|')
                    || eq_ignoring_case(label, paths::basename(&res));
                return if m[1].is_empty() {
                    wiki_link(&res, "", "", if same_label { "" } else { label }, false)
                } else {
                    attachment_link(&res, "")
                };
            }
            missing = true;
            label.to_owned()
        });
        body = normalize_newlines(&replace_each(&body, &HTML_IMG, &mut |m| {
            if let Some(res) = resource_path(ctx, &brulion_util::unicode::to_lower(&m[1])) {
                return attachment_link(&res, "");
            }
            missing = true;
            String::new()
        }));

        if n.meta("is_todo").trim() == "1" {
            let completed = ms_time(n.meta("todo_completed"));
            let line = task_line(
                &n.title,
                completed.is_some(),
                ms_time(n.meta("todo_due")),
                completed,
                &zone,
            );
            body = format!(
                "{line}{}",
                if body.is_empty() {
                    String::new()
                } else {
                    format!("\n\n{body}")
                }
            );
        }
        let mut fm = VariantMap::new();
        let created = n
            .meta
            .get("user_created_time")
            .map_or_else(|| n.meta("created_time"), String::as_str);
        if let Some(c) = iso_time(created) {
            fm.insert("created".to_owned(), Value::String(wall_clock(&c, &zone)));
        }
        let updated = n
            .meta
            .get("user_updated_time")
            .map_or_else(|| n.meta("updated_time"), String::as_str);
        if let Some(u) = iso_time(updated) {
            fm.insert("updated".to_owned(), Value::String(wall_clock(&u, &zone)));
        }
        let mut tags: Vec<String> = Vec::new();
        for tag_id in note_tags.get(&n.id).map_or(&[][..], Vec::as_slice) {
            let name = tag_name(tag_names.get(tag_id).map_or("", String::as_str));
            if !name.is_empty() {
                tags.push(name);
            }
        }
        if !tags.is_empty() {
            fm.insert("tags".to_owned(), Value::StringList(tags));
        }
        let src = n.meta("source_url").trim();
        if !src.is_empty() {
            fm.insert("source".to_owned(), Value::String(src.to_owned()));
        }
        let author = n.meta("author").trim();
        if !author.is_empty() {
            fm.insert("author".to_owned(), Value::String(author.to_owned()));
        }
        add_title_alias(&mut fm, &n.title);
        let path = note_paths.get(&n.id).cloned().unwrap_or_default();
        ctx.add_page(
            &path,
            &note_with_frontmatter(
                &fm,
                &[
                    "aliases".to_owned(),
                    "created".to_owned(),
                    "updated".to_owned(),
                    "tags".to_owned(),
                    "source".to_owned(),
                    "author".to_owned(),
                ],
                &body,
            ),
        );
    }
    if missing {
        ctx.warn(&tr!(
            "IoMessages",
            "Some attachments referenced by notes are missing in the export."
        ));
    }
}

/// The number a property holds, as `QVariant::toDouble()` reads it.
fn variant_to_double(value: &Value) -> f64 {
    match value {
        Value::Int(n) => *n as f64,
        Value::Double(d) => *d,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::String(s) => to_double(s).unwrap_or(0.0),
        _ => 0.0,
    }
}

fn import_markdown_export(files: &[InputFile], ctx: &mut ImportContext) {
    let zone = ctx.options().time_zone.clone();
    let attachment_relative = |p: &str| -> String {
        const RESOURCES: &str = "_resources/";
        match p.find(RESOURCES) {
            Some(k) => p[k + RESOURCES.len()..].to_owned(),
            None => p.to_owned(),
        }
    };
    let convert = |content: &str, _source: &str| -> String {
        let fm = parse_frontmatter(content);
        if fm.data.is_empty() {
            return content.to_owned();
        }
        let mut out = VariantMap::new();
        let mut order: Vec<String> = Vec::new();
        for key in &fm.keys {
            if key == "title" || key == "completed?" || key == "due" {
                continue;
            }
            let value = fm.data.get(key).cloned().unwrap_or_default();
            if key == "created" || key == "updated" {
                let wc = iso_time(&value.to_qstring())
                    .map(|t| wall_clock(&t, &zone))
                    .unwrap_or_default();
                out.insert(
                    key.clone(),
                    if wc.is_empty() {
                        value
                    } else {
                        Value::String(wc)
                    },
                );
            } else if (key == "latitude" || key == "longitude" || key == "altitude")
                && variant_to_double(&value) == 0.0
            {
                continue;
            } else {
                out.insert(key.clone(), value);
            }
            order.push(key.clone());
        }
        let mut body = normalize_newlines(&content[fm.body_start..]);
        // A to-do: its task line above the text.
        let completed = brulion_util::unicode::to_lower(
            fm.data
                .get("completed?")
                .map(Value::to_qstring)
                .unwrap_or_default()
                .trim(),
        );
        if !completed.is_empty() {
            let done = completed == "yes" || completed == "true";
            let due = fm
                .data
                .get("due")
                .map(Value::to_qstring)
                .unwrap_or_default();
            body = format!(
                "{}\n\n{body}",
                task_line(
                    &fm.data
                        .get("title")
                        .map(Value::to_qstring)
                        .unwrap_or_default(),
                    done,
                    iso_time(&due),
                    None,
                    &zone,
                )
            );
        }
        note_with_frontmatter(&out, &order, &body)
    };
    let tree = TreeImport {
        attachment_relative: Some(&attachment_relative),
        convert: Some(&convert),
        ..TreeImport::default()
    };
    import_tree(&strip_common_root(files, None), ctx, &tree);
}

pub fn make_joplin_importer() -> Box<dyn Importer> {
    Box::new(JoplinImporter)
}
