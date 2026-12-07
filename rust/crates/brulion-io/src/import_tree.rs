//! Importers of Markdown trees: plain Markdown / text folders, Obsidian vaults and Bear exports
//! (TextBundles) (`import_tree.cpp`).

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_markdown::VariantMap;
use brulion_qt::{ends_with_ignoring_case, eq_ignoring_case, starts_with_ignoring_case};
use brulion_util::paths;
use fancy_regex::Regex;

use crate::files::InputFile;
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, PageLinks, TreeImport, any_path, import_tree, map_lines_outside_code,
    note_with_frontmatter, strip_common_root, wall_clock,
};
use crate::isotime::iso_instant;

fn is_text_page(path: &str) -> bool {
    matches!(
        paths::extension(path).as_str(),
        ".md" | ".markdown" | ".txt"
    )
}

// --- Markdown -------------------------------------------------------------------------------------

struct MarkdownImporter;

impl Importer for MarkdownImporter {
    fn id(&self) -> &str {
        "markdown"
    }
    fn name(&self) -> String {
        "Markdown".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.md", "*.markdown", "*.txt", "*.zip"]
            .map(String::from)
            .to_vec()
    }
    fn detect(&self, files: &[InputFile]) -> i32 {
        if any_path(files, &is_text_page) {
            20
        } else {
            0
        }
    }
    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let tree = TreeImport {
            is_page: Some(&is_text_page),
            ..TreeImport::default()
        };
        import_tree(&strip_common_root(files, None), &mut ctx, &tree);
        ctx.take()
    }
}

// --- Obsidian -------------------------------------------------------------------------------------

/// Folder containing ".obsidian/" (shortest), or `None`.
fn obsidian_root(files: &[InputFile]) -> Option<String> {
    let mut best: Option<String> = None;
    for f in files {
        let segments: Vec<&str> = f.path.split('/').collect();
        let Some(k) = segments.iter().position(|s| *s == ".obsidian") else {
            continue;
        };
        let root = segments[..k].join("/");
        if best.as_ref().is_none_or(|b| {
            brulion_util::strings::utf16_len(&root) < brulion_util::strings::utf16_len(b)
        }) {
            best = Some(root);
        }
    }
    best
}

struct ObsidianImporter;

impl Importer for ObsidianImporter {
    fn id(&self) -> &str {
        "obsidian"
    }
    fn name(&self) -> String {
        "Obsidian".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.zip", "*.md"].map(String::from).to_vec()
    }
    fn detect(&self, files: &[InputFile]) -> i32 {
        if obsidian_root(files).is_some() {
            95
        } else {
            0
        }
    }
    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let vault: Vec<InputFile> = match obsidian_root(files).filter(|root| !root.is_empty()) {
            Some(root) => {
                let prefix = format!("{root}/");
                files
                    .iter()
                    .filter(|f| f.path.starts_with(&prefix))
                    .map(|f| InputFile {
                        path: f.path[prefix.len()..].to_owned(),
                        ..f.clone()
                    })
                    .collect()
            }
            None => files.to_vec(),
        };
        import_tree(&vault, &mut ctx, &TreeImport::default());
        ctx.take()
    }
}

// --- Bear -----------------------------------------------------------------------------------------

const TEXT_BUNDLE_EXTENSION: &str = ".textbundle";

/// "Folder/Note.textbundle" for a path inside a TextBundle (not for the bundle itself), else empty.
fn bundle_of(path: &str) -> String {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(.*?\.textbundle)/").expect("valid pattern"));
    match RE.captures(path) {
        Ok(Some(c)) => c[1].to_owned(),
        _ => String::new(),
    }
}

fn is_bundle_text(path: &str) -> bool {
    let bundle = bundle_of(path);
    if bundle.is_empty() {
        return false;
    }
    let rest = brulion_util::unicode::to_lower(&path[bundle.len() + 1..]);
    rest == "text.md" || rest == "text.markdown" || rest == "text.txt"
}

/// Bear syntax → Brulion: `#multi word tags#` → `#[[multi word tags]]`, `::highlight::` →
/// `==highlight==` (outside code).
fn convert_bear(content: &str) -> String {
    static MULTI_TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?<![^ \t\n\x0B\x0C\r(])#([^ \t\n\x0B\x0C\r#\[\]][^#\n\[\]]*?[ \t\n\x0B\x0C\r][^#\n\[\]]*?[^ \t\n\x0B\x0C\r#\[\]])#(?![\p{L}\p{N}_#])",
        )
        .expect("valid pattern")
    });
    static HIGHLIGHT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"::(?=[^ \t\n\x0B\x0C\r])([^:\n]+?)(?<=[^ \t\n\x0B\x0C\r])::")
            .expect("valid pattern")
    });
    map_lines_outside_code(content, &|line, masked| {
        // (from, to, text)
        let mut hits: Vec<(usize, usize, String)> = Vec::new();
        for m in MULTI_TAG.captures_iter(masked).flatten() {
            let whole = m.get(0).expect("group 0");
            let inner = m.get(1).expect("group 1");
            hits.push((
                whole.start(),
                whole.end(),
                format!("#[[{}]]", line[inner.start()..inner.end()].trim()),
            ));
        }
        for m in HIGHLIGHT.captures_iter(masked).flatten() {
            let whole = m.get(0).expect("group 0");
            let inner = m.get(1).expect("group 1");
            hits.push((
                whole.start(),
                whole.end(),
                format!("=={}==", &line[inner.start()..inner.end()]),
            ));
        }
        if hits.is_empty() {
            return line.to_owned();
        }
        hits.sort_by_key(|h| h.0);
        let mut out = String::new();
        let mut last = 0;
        for (from, to, text) in &hits {
            if *from < last {
                continue;
            }
            out.push_str(&line[last..*from]);
            out.push_str(text);
            last = *to;
        }
        out.push_str(&line[last..]);
        out
    })
}

/// The info.json files of the TextBundles, by bundle folder (case-folded).
fn bundle_info_files(files: &[InputFile]) -> HashMap<String, &InputFile> {
    let mut out = HashMap::new();
    for f in files {
        let bundle = bundle_of(&f.path);
        if !bundle.is_empty() && eq_ignoring_case(&f.path, &format!("{bundle}/info.json")) {
            out.entry(brulion_util::unicode::case_fold(&bundle))
                .or_insert(f);
        }
    }
    out
}

/// created / updated from a TextBundle's info.json (Bear's "net.shinyfrog.bear" section).
fn bundle_info(
    info_files: &HashMap<String, &InputFile>,
    bundle: &str,
    zone: &jiff::tz::TimeZone,
) -> VariantMap {
    let mut out = VariantMap::new();
    let Some(f) = info_files.get(&brulion_util::unicode::case_fold(bundle)) else {
        return out;
    };
    let document = brulion_qtjson::parse(&f.data).unwrap_or_default();
    let bear = document.to_object().value("net.shinyfrog.bear").to_object();
    let stamp = |key: &str| -> String {
        iso_instant(&bear.value(key).to_qstring())
            .map(|t| wall_clock(&t, zone))
            .unwrap_or_default()
    };
    let created = stamp("creationDate");
    if !created.is_empty() {
        out.insert("created".to_owned(), created.into());
    }
    let updated = stamp("modificationDate");
    if !updated.is_empty() {
        out.insert("updated".to_owned(), updated.into());
    }
    out
}

struct BearImporter;

impl Importer for BearImporter {
    fn id(&self) -> &str {
        "bear"
    }
    fn name(&self) -> String {
        "Bear".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.bear2bk", "*.textpack", "*.zip", "*.md"]
            .map(String::from)
            .to_vec()
    }
    fn detect(&self, files: &[InputFile]) -> i32 {
        if any_path(files, &|p| !bundle_of(p).is_empty()) {
            90
        } else {
            0
        }
    }
    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let input = strip_common_root(
            files,
            Some(&|folder: &str| ends_with_ignoring_case(folder, TEXT_BUNDLE_EXTENSION)),
        );
        let is_page = |p: &str| {
            if bundle_of(p).is_empty() {
                is_text_page(p)
            } else {
                is_bundle_text(p)
            }
        };
        let skip = |p: &str| {
            let bundle = bundle_of(p);
            !bundle.is_empty() && eq_ignoring_case(p, &format!("{bundle}/info.json"))
        };
        let page_relative = |p: &str| -> String {
            let bundle = bundle_of(p);
            if bundle.is_empty() {
                let mut stem = paths::strip_markdown_extension(p).to_owned();
                if ends_with_ignoring_case(&stem, ".txt") {
                    stem.truncate(stem.len() - 4);
                }
                return stem;
            }
            bundle[..bundle.len() - TEXT_BUNDLE_EXTENSION.len()].to_owned()
        };
        let attachment_relative = |p: &str| -> String {
            let bundle = bundle_of(p);
            if bundle.is_empty() {
                return p.to_owned();
            }
            // "Note.textbundle/assets/x.png" -> "Note/x.png"
            let mut rest = &p[bundle.len() + 1..];
            if starts_with_ignoring_case(rest, "assets/") {
                rest = &rest[7..];
            }
            format!(
                "{}/{rest}",
                paths::basename(&bundle[..bundle.len() - TEXT_BUNDLE_EXTENSION.len()])
            )
        };
        let info_files = bundle_info_files(&input);
        let convert = |content: &str, source: &str| -> String {
            let body = convert_bear(content);
            let info = bundle_info(&info_files, &bundle_of(source), &options.time_zone);
            if info.is_empty() {
                body
            } else {
                note_with_frontmatter(&info, &["created".to_owned(), "updated".to_owned()], &body)
            }
        };
        let tree = TreeImport {
            is_page: Some(&is_page),
            skip: Some(&skip),
            page_relative: Some(&page_relative),
            attachment_relative: Some(&attachment_relative),
            convert: Some(&convert),
            links: PageLinks::Keep,
        };
        import_tree(&input, &mut ctx, &tree);
        ctx.take()
    }
}

pub fn make_markdown_importer() -> Box<dyn Importer> {
    Box::new(MarkdownImporter)
}

pub fn make_obsidian_importer() -> Box<dyn Importer> {
    Box::new(ObsidianImporter)
}

pub fn make_bear_importer() -> Box<dyn Importer> {
    Box::new(BearImporter)
}
