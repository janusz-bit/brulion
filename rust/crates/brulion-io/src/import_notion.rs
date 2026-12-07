//! Notion importer: the "Markdown & CSV" export (a ZIP, possibly with nested part ZIPs). Notion
//! appends a 32-hex id to every page / database / folder name; the ids are stripped, links are
//! rewritten to wiki links, and CSV databases become pages with a GFM table
//! (`import_notion.cpp`).

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_markdown::{LinkKind, Value, VariantMap};
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use regex::Regex;

use crate::csv::parse_csv;
use crate::files::InputFile;
use crate::htmlmarkdown::escape_markdown_text;
use crate::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN, escape_text_formulas};
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, PageLinks, SourceTree, VaultPath, any_path, decode_text, normalize_newlines,
    note_with_frontmatter, page_segment, path_key, strip_common_root, tag_name,
};
use crate::links::{replace_links, wiki_link};

/// `\s` of PCRE without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";

/// A path segment without Notion's id, and the id (lower case; empty when there is none):
/// "Plan 0123…cdef.md" → "Plan.md", "DB 0123…_all.csv" → "DB.csv".
struct Segment {
    name: String,
    id: String,
}

fn split_segment(segment: &str) -> Segment {
    static ID_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"^(.*?){WS}+([0-9a-fA-F]{{32}})(_all)?$")).expect("valid pattern")
    });
    let dot = segment.rfind('.').filter(|&d| d > 0);
    let has_extension = dot.is_some_and(|d| utf16_len(&segment[d..]) <= 10);
    let stem = match dot {
        Some(d) if has_extension => &segment[..d],
        _ => segment,
    };
    match ID_SUFFIX.captures(stem) {
        Some(m) if !m[1].is_empty() => Segment {
            name: format!(
                "{}{}",
                &m[1],
                if has_extension {
                    &segment[dot.unwrap_or(0)..]
                } else {
                    ""
                }
            ),
            id: m[2].to_lowercase(),
        },
        _ => Segment {
            name: segment.to_owned(),
            id: String::new(),
        },
    }
}

fn strip_path(path: &str) -> String {
    path.split('/')
        .map(|s| split_segment(s).name)
        .collect::<Vec<_>>()
        .join("/")
}

fn has_notion_id(path: &str) -> bool {
    path.split('/').any(|s| !split_segment(s).id.is_empty())
}

/// Leading "# Title" line removed when it repeats the page title.
fn without_title_heading<'a>(content: &'a str, title: &str) -> &'a str {
    let pos = content
        .find(|c| c != '\n' && c != '\r')
        .unwrap_or(content.len());
    let eol = content[pos..].find('\n').map(|e| pos + e);
    let first = content[pos..eol.unwrap_or(content.len())].trim();
    if !first.starts_with("# ") {
        return content;
    }
    let heading = first[2..].trim();
    if !brulion_qt::eq_ignoring_case(heading, title)
        && !brulion_qt::eq_ignoring_case(&page_segment(heading), title)
    {
        return content;
    }
    match eol {
        Some(e) => &content[e + 1..],
        None => "",
    }
}

/// "Key: Value" lines at the top of a database row page → frontmatter (removed from `body`).
fn take_row_properties(body: &mut String) -> VariantMap {
    static PROP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([^:#>!\[|*\-\x20\t\n\x0B\x0C\r][^:\n]{0,79}?):[ \t\n\x0B\x0C\r]+(.*)$")
            .expect("valid pattern")
    });
    let normalized = normalize_newlines(body);
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut k = 0;
    while k < lines.len() && lines[k].trim().is_empty() {
        k += 1;
    }
    let mut found: Vec<(String, String)> = Vec::new();
    while k < lines.len() && !lines[k].trim().is_empty() {
        let Some(m) = PROP.captures(lines[k]) else {
            return VariantMap::new();
        };
        found.push((m[1].trim().to_owned(), m[2].trim().to_owned()));
        k += 1;
    }
    if found.is_empty() {
        return VariantMap::new();
    }
    let mut fm = VariantMap::new();
    for (key, value) in &found {
        let lower = brulion_util::unicode::to_lower(key);
        if matches!(lower.as_str(), "tags" | "tagi" | "labels" | "etykiety") {
            let tags: Vec<String> = value
                .split(',')
                .filter(|t| !t.is_empty())
                .map(tag_name)
                .filter(|n| !n.is_empty())
                .collect();
            if !tags.is_empty() {
                fm.insert("tags".to_owned(), Value::StringList(tags));
            }
        } else {
            fm.insert(key.clone(), Value::String(value.clone()));
        }
    }
    *body = lines[k..].join("\n");
    fm
}

fn table_cell(text: &str) -> String {
    text.replace("\r\n", " ")
        .replace(['\n', '\r'], " ")
        .replace('|', "\\|")
        .trim()
        .to_owned()
}

struct Entry<'a> {
    file: &'a InputFile,
    /// Input path.
    source: String,
    /// Path without ids.
    stripped: String,
    path: VaultPath,
}

struct NotionImporter;

impl Importer for NotionImporter {
    fn id(&self) -> &str {
        "notion"
    }
    fn name(&self) -> String {
        "Notion".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        vec!["*.zip".to_owned()]
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        let notion_file = |p: &str| {
            let ext = paths::extension(p);
            (ext == ".md" || ext == ".csv") && has_notion_id(p)
        };
        if any_path(files, &notion_file) { 90 } else { 0 }
    }

    fn run(&self, raw_files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let files = strip_common_root(raw_files, None);
        let mut pages: Vec<Entry> = Vec::new();
        let mut databases: Vec<Entry> = Vec::new();
        let mut attachments: Vec<Entry> = Vec::new();
        // id → source path (pages and databases)
        let mut source_by_id: HashMap<String, String> = HashMap::new();
        let mut database_by_stripped: HashMap<String, usize> = HashMap::new();

        for f in &files {
            if paths::is_ignored(&f.path) {
                continue;
            }
            let e = Entry {
                file: f,
                source: f.path.clone(),
                stripped: strip_path(&f.path),
                path: String::new(),
            };
            let id = split_segment(paths::basename(&f.path)).id;
            let ext = paths::extension(&f.path);
            if ext == ".md" {
                if !id.is_empty() {
                    source_by_id.insert(id, f.path.clone());
                }
                pages.push(e);
            } else if ext == ".csv" && !id.is_empty() {
                let key = path_key(&e.stripped);
                let base = paths::basename(&f.path);
                let all = base[..base.len() - 4].ends_with("_all");
                if let Some(&at) = database_by_stripped.get(&key) {
                    if all {
                        databases[at] = e; // prefer the "_all" variant (every view's rows)
                    }
                    continue;
                }
                database_by_stripped.insert(key, databases.len());
                databases.push(e);
                source_by_id.insert(id, f.path.clone());
            } else {
                attachments.push(e);
            }
        }

        let mut tree = SourceTree::new();
        // page title key → number of pages with that title
        let mut title_count: HashMap<String, usize> = HashMap::new();
        for p in &mut pages {
            p.path = ctx.claim_page(paths::strip_markdown_extension(&p.stripped));
            tree.add(&p.source, &p.path);
            *title_count
                .entry(path_key(paths::page_title(&p.path)))
                .or_default() += 1;
        }
        for d in &mut databases {
            d.path = ctx.claim_page(&d.stripped[..d.stripped.len() - 4]);
            tree.add(&d.source, &d.path);
            *title_count
                .entry(path_key(paths::page_title(&d.path)))
                .or_default() += 1;
        }
        // Rows link to the CSV under both names (with and without "_all").
        for f in &files {
            if paths::extension(&f.path) == ".csv"
                && !tree.contains(&f.path)
                && let Some(&at) = database_by_stripped.get(&path_key(&strip_path(&f.path)))
            {
                tree.add(&f.path, &databases[at].path);
            }
        }
        for a in &mut attachments {
            a.path = ctx.claim_attachment(&a.stripped);
            tree.add(&a.source, &a.path);
        }

        let link_target = |path: &str| -> String {
            let title = paths::page_title(path);
            if title_count.get(&path_key(title)).copied().unwrap_or(0) > 1 {
                paths::strip_markdown_extension(path).to_owned()
            } else {
                title.to_owned()
            }
        };

        for p in &pages {
            let decoded = decode_text(&p.file.data);
            let mut body =
                without_title_heading(&decoded, paths::page_title(&p.stripped)).to_owned();
            let mut fm = VariantMap::new();
            if database_by_stripped
                .contains_key(&path_key(&format!("{}.csv", paths::dirname(&p.stripped))))
            {
                fm = take_row_properties(&mut body);
            }
            body = notion_urls_to_wiki(&body, &source_by_id, &tree, &link_target);
            body = tree.rewrite(&body, &p.source, PageLinks::Wiki);
            ctx.add_page(
                &p.path,
                &note_with_frontmatter(&fm, &["tags".to_owned()], &body),
            );
        }
        for d in &databases {
            let page = database_page(d, &pages, &link_target);
            ctx.add_page(&d.path, &page);
        }
        for a in &attachments {
            ctx.add_input_file(&a.path, a.file);
        }
        ctx.take()
    }
}

/// Links to notion.so pages that were exported too become wiki links.
fn notion_urls_to_wiki(
    body: &str,
    source_by_id: &HashMap<String, String>,
    tree: &SourceTree,
    link_target: &dyn Fn(&str) -> String,
) -> String {
    static NOTION_URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^https?://(?:www\.)?notion\.(?:so|site)/.*?([0-9a-fA-F]{8}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{12})(?:[?#].*)?$",
        )
        .expect("valid pattern")
    });
    replace_links(body, &|l| {
        if l.kind != LinkKind::Markdown || !l.has_url_scheme || l.image {
            return None;
        }
        let m = NOTION_URL.captures(&l.target)?;
        let id: String = m[1].chars().filter(|&c| c != '-').collect();
        let source = source_by_id.get(&brulion_util::unicode::to_lower(&id))?;
        let target = link_target(&tree.destination(source));
        let mut label = l.display.trim().to_owned();
        if label.contains('|')
            || label.contains('[')
            || brulion_qt::eq_ignoring_case(&label, paths::basename(&target))
        {
            label.clear();
        }
        Some(wiki_link(&target, "", "", &label, false))
    })
}

/// A database page: the CSV as a GFM table, the first column linking to the row pages.
fn database_page(db: &Entry, pages: &[Entry], link_target: &dyn Fn(&str) -> String) -> String {
    let rows = parse_csv(&decode_text(&db.file.data), ',');
    if rows.is_empty() {
        return String::new();
    }
    let row_folder = path_key(&db.stripped[..db.stripped.len() - 4]);
    // title key → row page
    let mut row_pages: HashMap<String, &str> = HashMap::new();
    for p in pages {
        if path_key(paths::dirname(&p.stripped)) == row_folder {
            row_pages.insert(path_key(paths::page_title(&p.stripped)), &p.path);
        }
    }
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut lines: Vec<String> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let mut cells: Vec<String> = Vec::new();
        for c in 0..columns {
            let mut cell = row.get(c).cloned().unwrap_or_default();
            if r > 0
                && c == 0
                && !cell.trim().is_empty()
                && let Some(page) = row_pages.get(&path_key(&page_segment(&cell)))
            {
                cells.push(wiki_link(&link_target(page), "", "", "", false));
                continue;
            }
            // Without the private-use formula marks (htmlutil): only an importer's own formulas may
            // use them, and in the cell they would shield its dollars.
            cell.retain(|ch| ch != FORMULA_OPEN && ch != FORMULA_CLOSE);
            cells.push(table_cell(&if r == 0 {
                cell
            } else {
                escape_markdown_text(&cell, false, false)
            }));
        }
        lines.push(format!("| {} |", cells.join(" | ")));
        if r == 0 {
            lines.push(format!("|{}|", vec![" --- "; columns].join("|")));
        }
    }
    // CSV cells are plain text: their dollars never make formulas ("$x$", "Cena $10, 15$").
    escape_text_formulas(&format!("{}\n", lines.join("\n")))
}

pub fn make_notion_importer() -> Box<dyn Importer> {
    Box::new(NotionImporter)
}
