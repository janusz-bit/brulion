//! Importers of Markdown trees: plain Markdown / text folders, Obsidian vaults and Bear exports
//! (TextBundles) (`import_tree.cpp`).

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_canvas::{is_canvas_path, rewrite_canvas};
use brulion_markdown::VariantMap;
use brulion_qt::{ends_with_ignoring_case, eq_ignoring_case, starts_with_ignoring_case};
use brulion_qtjson::{JsonFormat, Object as QtJsonObject, Value as QtJsonValue, to_json};
use brulion_util::paths;
use fancy_regex::Regex;

use crate::files::InputFile;
use crate::importer::{ImportOptions, ImportResult, Importer, MAX_CONFIG_IMPORT_BYTES};
use crate::importutil::{
    ImportContext, PageLinks, SourceTree, TreeImport, any_path, attachment_file_name, import_tree,
    map_lines_outside_code, note_with_frontmatter, strip_common_root, wall_clock,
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

/// Non-Markdown Obsidian vault documents that stay alongside notes under `target_folder` instead
/// of being moved into `assets/`.
fn is_obsidian_vault_file(path: &str) -> bool {
    is_canvas_path(path)
        || ends_with_ignoring_case(path, ".base")
        || ends_with_ignoring_case(path, ".excalidraw")
}

/// Resolve a file path referenced inside an Obsidian `.canvas` (`file` or `group.background`)
/// through `tree`, preserving the original path when unresolved (e.g. external or missing target).
fn resolve_canvas_node_path(raw_path: &str, canvas_source: &str, tree: &SourceTree) -> String {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return raw_path.to_owned();
    }
    if let Some(src) = tree.resolve(trimmed, canvas_source, true) {
        let dest = tree.destination(&src);
        if !dest.is_empty() {
            return dest;
        }
    }
    raw_path.to_owned()
}

/// Rewrite folder/path literals inside an Obsidian `.base` file when imported into a non-empty
/// `target_folder` (preserving YAML formatting and comments verbatim).
fn rewrite_base_paths(content: &str, tree: &SourceTree, target_folder: &str) -> String {
    static BASE_INFOLDER_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(file\.inFolder\(\s*)(["'])([^"']*)(["']\s*\))"#)
            .expect("valid pattern")
    });
    static BASE_FIELD_EQ_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(file\.(folder|path)\s*(?:==|!=)\s*)(["'])([^"']*)(["'])"#)
            .expect("valid pattern")
    });

    if target_folder.is_empty() && !content.contains("file.path") {
        return content.to_owned();
    }

    let after_in_folder = BASE_INFOLDER_RE
        .replace_all(content, |caps: &regex::Captures<'_>| {
            let prefix = &caps[1];
            let open_q = &caps[2];
            let raw_dir = &caps[3];
            let suffix = &caps[4];
            if target_folder.is_empty() {
                return caps[0].to_owned();
            }
            let norm = paths::normalize(raw_dir);
            let updated = if norm.is_empty() {
                target_folder.to_owned()
            } else {
                paths::join(target_folder, &norm)
            };
            format!("{prefix}{open_q}{updated}{suffix}")
        })
        .into_owned();

    BASE_FIELD_EQ_RE
        .replace_all(&after_in_folder, |caps: &regex::Captures<'_>| {
            let prefix = &caps[1];
            let field = &caps[2];
            let open_q = &caps[3];
            let raw_val = &caps[4];
            let close_q = &caps[5];
            let updated = if field == "path" {
                if let Some(src) = tree.resolve(raw_val, "", true) {
                    let dest = tree.destination(&src);
                    if !dest.is_empty() {
                        dest
                    } else if target_folder.is_empty() {
                        raw_val.to_owned()
                    } else {
                        paths::join(target_folder, &paths::normalize(raw_val))
                    }
                } else if target_folder.is_empty() {
                    raw_val.to_owned()
                } else {
                    paths::join(target_folder, &paths::normalize(raw_val))
                }
            } else if target_folder.is_empty() {
                raw_val.to_owned()
            } else {
                let norm = paths::normalize(raw_val);
                if norm.is_empty() {
                    target_folder.to_owned()
                } else {
                    paths::join(target_folder, &norm)
                }
            };
            format!("{prefix}{open_q}{updated}{close_q}")
        })
        .into_owned()
}

fn rewrite_obsidian_vault_file(
    content: &str,
    source: &str,
    tree: &SourceTree,
    target_folder: &str,
) -> String {
    if is_canvas_path(source) {
        let mut text_fn = |t: &str| tree.rewrite(t, source, PageLinks::Keep);
        let mut path_fn = |p: &str| resolve_canvas_node_path(p, source, tree);
        if let Some((rewritten, _)) = rewrite_canvas(content, &mut text_fn, &mut path_fn) {
            return rewritten;
        }
        return content.to_owned();
    }
    if ends_with_ignoring_case(source, ".base") {
        return rewrite_base_paths(content, tree, target_folder);
    }
    content.to_owned()
}

fn parse_obsidian_json(bytes: &[u8]) -> Option<QtJsonValue> {
    let trimmed = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    brulion_qtjson::parse(trimmed).ok()
}

fn rewrite_bookmark_item(
    item: &QtJsonValue,
    tree: &SourceTree,
    target_folder: &str,
) -> QtJsonValue {
    let Some(obj) = item.as_object() else {
        return item.clone();
    };
    let mut out = obj.clone();
    let kind = obj.value("type").as_str().unwrap_or_default().to_owned();
    if let Some(raw_path) = obj.value("path").as_str() {
        let trimmed = raw_path.trim();
        if !trimmed.is_empty() {
            let updated = if kind == "folder" {
                let norm = paths::normalize(trimmed);
                if target_folder.is_empty() {
                    norm
                } else if norm.is_empty() {
                    target_folder.to_owned()
                } else {
                    paths::join(target_folder, &norm)
                }
            } else if let Some(src) = tree.resolve(trimmed, "", true) {
                let dest = tree.destination(&src);
                if dest.is_empty() {
                    trimmed.to_owned()
                } else {
                    dest
                }
            } else if target_folder.is_empty() {
                trimmed.to_owned()
            } else {
                paths::join(target_folder, &paths::normalize(trimmed))
            };
            out.insert("path", updated.as_str());
        }
    }
    if let Some(children) = obj.value("items").as_array() {
        let rewritten: Vec<QtJsonValue> = children
            .iter()
            .map(|c| rewrite_bookmark_item(c, tree, target_folder))
            .collect();
        out.insert("items", QtJsonValue::Array(rewritten));
    }
    QtJsonValue::Object(out)
}

fn prefix_graph_path_query(query: &str, target_folder: &str) -> String {
    if target_folder.is_empty() || !query.contains("path:") {
        return query.to_owned();
    }
    static GRAPH_PATH_QUOTED: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(path:")([^"]+)(")"#).expect("valid pattern"));
    static GRAPH_PATH_BARE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(path:)([^\s")]+)"#).expect("valid pattern"));

    let step1 = GRAPH_PATH_QUOTED
        .replace_all(query, |caps: &regex::Captures<'_>| {
            let norm = paths::normalize(&caps[2]);
            let prefixed = if norm.is_empty() {
                target_folder.to_owned()
            } else {
                paths::join(target_folder, &norm)
            };
            format!("{}{prefixed}{}", &caps[1], &caps[3])
        })
        .into_owned();
    GRAPH_PATH_BARE
        .replace_all(&step1, |caps: &regex::Captures<'_>| {
            let norm = paths::normalize(&caps[2]);
            if norm.is_empty() {
                caps[0].to_owned()
            } else {
                let prefixed = paths::join(target_folder, &norm);
                if prefixed.contains(' ') {
                    format!("path:\"{prefixed}\"")
                } else {
                    format!("path:{prefixed}")
                }
            }
        })
        .into_owned()
}

fn rewrite_graph_json(val: &QtJsonValue, target_folder: &str) -> QtJsonValue {
    let Some(obj) = val.as_object() else {
        return val.clone();
    };
    let mut out = obj.clone();
    if let Some(search) = obj.value("search").as_str() {
        let updated = prefix_graph_path_query(search, target_folder);
        out.insert("search", updated.as_str());
    }
    if let Some(groups) = obj.value("colorGroups").as_array() {
        let rewritten: Vec<QtJsonValue> = groups
            .iter()
            .map(|g| {
                if let Some(gobj) = g.as_object() {
                    let mut go = gobj.clone();
                    if let Some(q) = gobj.value("query").as_str() {
                        let updated = prefix_graph_path_query(q, target_folder);
                        go.insert("query", updated.as_str());
                    }
                    QtJsonValue::Object(go)
                } else {
                    g.clone()
                }
            })
            .collect();
        out.insert("colorGroups", QtJsonValue::Array(rewritten));
    }
    QtJsonValue::Object(out)
}

/// Extract `.obsidian/` settings, bookmarks, property types, graph config, hotkeys, workspaces,
/// unique-note config, appearance, and CSS snippets into allowlisted `.brulion/` config files.
fn import_obsidian_config(
    vault: &[InputFile],
    ctx: &mut ImportContext,
    tree: &SourceTree,
    target_folder: &str,
) {
    let mut compat = QtJsonObject::new();
    let mut has_compat = false;
    if !target_folder.is_empty() {
        compat.insert("importedTargetFolder", target_folder);
    }

    for f in vault {
        if f.on_disk() || f.data.len() > MAX_CONFIG_IMPORT_BYTES {
            continue;
        }
        let norm = paths::normalize(&f.path);
        let Some(rest) = norm.strip_prefix(".obsidian/") else {
            continue;
        };

        if let Some(snippet) = rest.strip_prefix("snippets/") {
            if !snippet.contains('/')
                && !snippet.starts_with('.')
                && ends_with_ignoring_case(snippet, ".css")
            {
                let safe_name = attachment_file_name(snippet);
                if ends_with_ignoring_case(&safe_name, ".css") {
                    ctx.add_config_file(&format!(".brulion/snippets/{safe_name}"), f.data.clone());
                }
            }
            continue;
        }

        if eq_ignoring_case(rest, "types.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && val.is_object()
            {
                ctx.add_config_file(
                    ".brulion/types.json",
                    to_json(&val, JsonFormat::Indented).into_bytes(),
                );
            }
        } else if eq_ignoring_case(rest, "bookmarks.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && let Some(obj) = val.as_object()
            {
                let mut out = obj.clone();
                if let Some(items) = obj.value("items").as_array() {
                    let rewritten: Vec<QtJsonValue> = items
                        .iter()
                        .map(|it| rewrite_bookmark_item(it, tree, target_folder))
                        .collect();
                    out.insert("items", QtJsonValue::Array(rewritten));
                }
                ctx.add_config_file(
                    ".brulion/bookmarks.json",
                    to_json(&QtJsonValue::Object(out), JsonFormat::Indented).into_bytes(),
                );
            }
        } else if eq_ignoring_case(rest, "graph.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && val.is_object()
            {
                let rewritten = rewrite_graph_json(&val, target_folder);
                ctx.add_config_file(
                    ".brulion/graph.json",
                    to_json(&rewritten, JsonFormat::Indented).into_bytes(),
                );
            }
        } else if eq_ignoring_case(rest, "hotkeys.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && val.is_object()
            {
                ctx.add_config_file(
                    ".brulion/hotkeys.json",
                    to_json(&val, JsonFormat::Indented).into_bytes(),
                );
            }
        } else if eq_ignoring_case(rest, "zk-prefixer.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && let Some(obj) = val.as_object()
            {
                let mut out = obj.clone();
                if !target_folder.is_empty()
                    && let Some(folder) = obj.value("folder").as_str()
                {
                    let norm_f = paths::normalize(folder);
                    let updated = if norm_f.is_empty() {
                        target_folder.to_owned()
                    } else {
                        paths::join(target_folder, &norm_f)
                    };
                    out.insert("folder", updated.as_str());
                }
                ctx.add_config_file(
                    ".brulion/unique-note.json",
                    to_json(&QtJsonValue::Object(out), JsonFormat::Indented).into_bytes(),
                );
            }
        } else if eq_ignoring_case(rest, "workspaces.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && val.is_object()
            {
                ctx.add_config_file(
                    ".brulion/workspaces.json",
                    to_json(&val, JsonFormat::Indented).into_bytes(),
                );
            }
        } else if eq_ignoring_case(rest, "appearance.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && val.is_object()
            {
                ctx.add_config_file(
                    ".brulion/appearance.json",
                    to_json(&val, JsonFormat::Indented).into_bytes(),
                );
            }
        } else if eq_ignoring_case(rest, "app.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && val.is_object()
            {
                compat.insert("app", val);
                has_compat = true;
            }
        } else if eq_ignoring_case(rest, "daily-notes.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && val.is_object()
            {
                compat.insert("dailyNotes", val);
                has_compat = true;
            }
        } else if eq_ignoring_case(rest, "templates.json") {
            if let Some(val) = parse_obsidian_json(&f.data)
                && val.is_object()
            {
                compat.insert("templates", val);
                has_compat = true;
            }
        } else if eq_ignoring_case(rest, "core-plugins.json")
            && let Some(val) = parse_obsidian_json(&f.data)
            && (val.is_object() || val.is_array())
        {
            compat.insert("corePlugins", val);
            has_compat = true;
        }
    }

    if has_compat {
        ctx.add_config_file(
            ".brulion/obsidian-compat.json",
            to_json(&QtJsonValue::Object(compat), JsonFormat::Indented).into_bytes(),
        );
    }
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
        let target_folder = ctx.options().target_folder.clone();
        let rewrite_vf = |content: &str, source: &str, tree: &SourceTree| -> String {
            rewrite_obsidian_vault_file(content, source, tree, &target_folder)
        };
        let tree_opts = TreeImport {
            is_vault_file: Some(&is_obsidian_vault_file),
            rewrite_vault_file: Some(&rewrite_vf),
            ..TreeImport::default()
        };
        let tree = import_tree(&vault, &mut ctx, &tree_opts);
        import_obsidian_config(&vault, &mut ctx, &tree, &target_folder);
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
            ..TreeImport::default()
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
