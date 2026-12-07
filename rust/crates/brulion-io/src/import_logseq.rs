//! Logseq importer: a Logseq graph folder (pages/, journals/, assets/, logseq/config.edn) or a ZIP
//! of it (`import_logseq.cpp`).

use std::sync::LazyLock;

use brulion_dates::Date;
use brulion_markdown::properties::{parse_property_value, unique_case_insensitive};
use brulion_markdown::{LinkKind, Value, VariantMap};
use brulion_tr::tr;
use brulion_util::paths;
use regex::Regex;

use crate::files::InputFile;
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, SourceTree, VaultPath, any_path, decode_text, note_with_frontmatter, tag_name,
};
use crate::links::{replace_links, wiki_link};
use crate::logseq::{
    JournalTitleFormat, LogbookDrawers, LogseqPageProperties, logseq_blocks_to_brulion,
    logseq_page_name_from_file, parse_journal_title, take_logseq_page_properties,
};

/// Folder of the graph: the part before "logseq/config.edn", "pages/" or "journals/".
fn graph_root(files: &[InputFile]) -> String {
    let mut best: Option<String> = None;
    for f in files {
        let segments: Vec<&str> = f.path.split('/').collect();
        for k in 0..segments.len().saturating_sub(1) {
            let s = segments[k];
            let marker = s == "pages"
                || s == "journals"
                || (s == "logseq" && segments[k + 1] == "config.edn");
            if !marker {
                continue;
            }
            let root = segments[..k].join("/");
            if best.as_ref().is_none_or(|b| {
                brulion_util::strings::utf16_len(&root) < brulion_util::strings::utf16_len(b)
            }) {
                best = Some(root);
            }
            break;
        }
    }
    best.unwrap_or_default()
}

/// config.edn without `;` comments (outside strings) — Logseq's template and users comment out old
/// values next to the active ones.
fn strip_edn_comments(edn: &str) -> String {
    let mut out = String::with_capacity(edn.len());
    let mut in_string = false;
    let mut in_comment = false;
    let mut chars = edn.chars();
    while let Some(c) = chars.next() {
        if in_comment {
            if c == '\n' {
                in_comment = false;
                out.push(c);
            }
            continue;
        }
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == ';' {
            in_comment = true;
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        out.push(c);
    }
    out
}

/// `:key "value"` from comment-free config.edn (good enough for the string settings we need).
fn edn_string(edn: &str, key: &str) -> String {
    let re = Regex::new(&format!(
        "{}[ \\t\\n\\x0B\\x0C\\r]+\"([^\"]*)\"",
        regex::escape(key)
    ))
    .expect("valid pattern");
    re.captures(edn)
        .map(|c| c[1].to_owned())
        .unwrap_or_default()
}

/// Date of a journal file name in the first of `formats` that reads it.
fn journal_file_date(stem: &str, formats: &[JournalTitleFormat]) -> Option<Date> {
    formats.iter().find_map(|f| f.parse(stem))
}

struct Source<'a> {
    file: &'a InputFile,
    /// Path inside the graph.
    relative: String,
    journal: Option<Date>,
    /// Destination.
    path: VaultPath,
    props: LogseqPageProperties,
    /// Logseq page name when it could not be kept as file name.
    original_title: String,
}

struct LogseqImporter;

impl Importer for LogseqImporter {
    fn id(&self) -> &str {
        "logseq"
    }
    fn name(&self) -> String {
        "Logseq".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.zip", "*.md"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        if any_path(files, &|p| {
            p == "logseq/config.edn" || p.ends_with("/logseq/config.edn")
        }) {
            return 95;
        }
        static JOURNAL: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(^|/)journals/[0-9]{4}_[0-9]{2}_[0-9]{2}\.md$").expect("valid pattern")
        });
        if !any_path(files, &|p| JOURNAL.is_match(p)) {
            return 0;
        }
        let pages = any_path(files, &|p| p.starts_with("pages/") || p.contains("/pages/"));
        if pages { 75 } else { 50 }
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let root = graph_root(files);
        let prefix = if root.is_empty() {
            String::new()
        } else {
            format!("{root}/")
        };

        let mut edn = String::new();
        let config_path = format!("{prefix}logseq/config.edn");
        for f in files {
            if f.path == config_path {
                edn = strip_edn_comments(&decode_text(&f.data));
            }
        }
        // Journal file names: in the graph's format ("yyyy_MM_dd" by default) or a common one.
        let file_format = edn_string(&edn, ":journal/file-name-format");
        let mut file_formats: Vec<JournalTitleFormat> = Vec::new();
        for f in [file_format.as_str(), "yyyy_MM_dd", "yyyy-MM-dd", "yyyyMMdd"] {
            if !f.is_empty() {
                file_formats.push(JournalTitleFormat::new(f));
            }
        }
        let mut title_formats: Vec<JournalTitleFormat> = Vec::new();
        let mut title_format = edn_string(&edn, ":journal/page-title-format");
        if title_format.is_empty() {
            title_format = edn_string(&edn, ":date-formatter"); // the older name of the setting
        }
        if !title_format.is_empty() {
            title_formats.push(JournalTitleFormat::new(&title_format));
        }
        title_formats.push(JournalTitleFormat::new("MMM do, yyyy"));

        let mut pages: Vec<Source> = Vec::new();
        let mut attachments: Vec<Source> = Vec::new();
        let mut org_warned = false;
        for f in files {
            if !prefix.is_empty() && !f.path.starts_with(&prefix) {
                continue;
            }
            let mut s = Source {
                file: f,
                relative: f.path[prefix.len()..].to_owned(),
                journal: None,
                path: String::new(),
                props: LogseqPageProperties::default(),
                original_title: String::new(),
            };
            if paths::is_ignored(&s.relative) {
                continue; // logseq/ (config, backups), .git/, …
            }
            let ext = paths::extension(&s.relative);
            if ext == ".org" && !org_warned {
                ctx.warn(&tr!(
                    "IoMessages",
                    "Org-mode pages are not converted; they were imported as attachments."
                ));
                org_warned = true;
            }
            if ext != ".md" && ext != ".markdown" {
                attachments.push(s);
                continue;
            }
            if paths::dirname(&s.relative) == "journals" {
                s.journal = journal_file_date(paths::page_title(&s.relative), &file_formats);
            }
            s.props = take_logseq_page_properties(&decode_text(&f.data));
            pages.push(s);
        }

        // Destinations.
        let mut tree = SourceTree::new();
        for s in &mut pages {
            if let Some(journal) = s.journal {
                s.path = ctx.journal_path(journal);
            } else {
                let folder = paths::dirname(&s.relative);
                let mut page_name = s
                    .props
                    .values
                    .get("title")
                    .map(|v| v.trim().to_owned())
                    .unwrap_or_default();
                if page_name.is_empty() {
                    page_name = if folder == "pages" || folder == "journals" {
                        logseq_page_name_from_file(paths::basename(&s.relative))
                    } else {
                        paths::strip_markdown_extension(&s.relative).to_owned()
                    };
                }
                s.path = ctx.claim_page(&page_name);
                if !brulion_qt::eq_ignoring_case(
                    paths::page_title(&s.path),
                    paths::basename(&page_name),
                ) {
                    s.original_title = page_name;
                }
            }
            tree.add(&s.relative, &s.path);
        }
        for a in &mut attachments {
            let relative = a.relative.strip_prefix("assets/").unwrap_or(&a.relative);
            a.path = ctx.claim_attachment(relative);
            tree.add(&a.relative, &a.path);
        }

        for s in &pages {
            let mut body = logseq_blocks_to_brulion(&s.props.body, LogbookDrawers::Keep);
            body = convert_journal_links(&body, &title_formats, &ctx);
            body = tree.rewrite(&body, &s.relative, Default::default());
            let content = note_with_frontmatter(
                &frontmatter(s),
                &["aliases".to_owned(), "tags".to_owned()],
                &body,
            );
            match s.journal {
                Some(date) => {
                    ctx.add_journal(date, &content);
                }
                None => ctx.add_page(&s.path, &content),
            }
        }
        for a in &attachments {
            ctx.add_input_file(&a.path, a.file);
        }
        ctx.take()
    }
}

/// `[[Oct 14th, 2026]]` → `[[2026-10-14]]` (the vault's journal page name).
fn convert_journal_links(
    body: &str,
    formats: &[JournalTitleFormat],
    ctx: &ImportContext,
) -> String {
    replace_links(body, &|l| {
        if l.kind != LinkKind::Wiki && l.kind != LinkKind::Embed {
            return None;
        }
        let date = parse_journal_title(&l.target, formats)?;
        Some(wiki_link(
            &ctx.journal_link_target(date),
            &l.heading,
            &l.block_id,
            &l.display,
            l.kind == LinkKind::Embed,
        ))
    })
}

/// Page properties as frontmatter: alias:: → aliases, tags:: → tags, title:: dropped (the file
/// name), other keys as written.
fn frontmatter(s: &Source) -> VariantMap {
    let mut fm = VariantMap::new();
    let mut aliases: Vec<String> = Vec::new();
    for key in &s.props.keys {
        if key == "title" {
            continue;
        }
        let raw = s.props.values.get(key).cloned().unwrap_or_default();
        if key == "alias" || key == "aliases" {
            aliases.extend(parse_property_value("alias", &raw).to_string_list());
        } else if key == "tags" || key == "tag" {
            let mut tags = fm
                .get("tags")
                .map(Value::to_string_list)
                .unwrap_or_default();
            for t in parse_property_value("tags", &raw).to_string_list() {
                let name = tag_name(&t);
                if !name.is_empty() {
                    tags.push(name);
                }
            }
            if !tags.is_empty() {
                fm.insert("tags".to_owned(), Value::StringList(tags));
            }
        } else if key != "id" && key != "collapsed" {
            fm.insert(key.clone(), Value::String(raw));
        }
    }
    if !s.original_title.is_empty() {
        aliases.insert(0, s.original_title.clone());
    }
    let aliases = unique_case_insensitive(&aliases);
    if !aliases.is_empty() {
        fm.insert("aliases".to_owned(), Value::StringList(aliases));
    }
    fm
}

pub fn make_logseq_importer() -> Box<dyn Importer> {
    Box::new(LogseqImporter)
}
