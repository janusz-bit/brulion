//! Logseq exporter (`export_logseq.cpp`): a graph folder in a ZIP — `pages/a___b.md`,
//! `journals/yyyy_MM_dd.md`, `assets/`, `logseq/config.edn`. Every block becomes a bullet,
//! checkboxes become TODO/DOING/DONE/CANCELED/WAITING, 📅/⏳ become DEADLINE/SCHEDULED planning
//! lines (🔁 as repeater), priorities `[#A]`–`[#C]`, block ids `id::` UUIDs (deterministic) with
//! references rewritten, embeds `{{embed …}}`, frontmatter page properties.

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_dates::{DateSpec, parse_recurrence, rule_to_repeater};
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::tasks::{TaskMarkerKind, match_task_marker_masked};
use brulion_markdown::tokens::RECURRENCE;
use brulion_markdown::{
    Block, BlockKind, LinkKind, ParsedNote, Priority, TagForm, TaskStatus, TokenKind, Value,
    block_id_at_end, find_note_tags, find_tokens, standalone_block_id, tag_syntax,
};
use brulion_text::split_lines;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::{eq_ignore_case, is_letter_or_number, is_space, nfc, to_lower};
use regex::Regex;

use crate::exporter::{ExportInput, ExportResult, ExportedFile, Exporter};
use crate::exportutil::{ExportVault, VaultNote, logseq_uuid};
use crate::files::FileEntry;
use crate::importutil::PathClaims;
use crate::links::{FoundLink, encode_link_path, markdown_link, replace_links};
use crate::logseq::{logseq_file_name_for_page, logseq_timestamp};
use crate::rendercommon::{MAX_LIST_LEVELS, listed_items};

/// ASCII white space, what PCRE's `\s` is without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";

fn visual_column(line: &str, end: usize) -> usize {
    let mut col = 0;
    for (at, c) in line.char_indices() {
        if at >= end {
            break;
        }
        if c == '\t' {
            col = col + 4 - (col % 4);
        } else {
            col += c.len_utf16();
        }
    }
    col
}

/// Remove up to `columns` columns of leading whitespace.
fn dedent(line: &str, columns: usize) -> &str {
    let mut i = 0;
    let mut col = 0;
    let b = line.as_bytes();
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') && col < columns {
        col = if b[i] == b'\t' {
            col + 4 - (col % 4)
        } else {
            col + 1
        };
        i += 1;
    }
    &line[i..]
}

fn keyword(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Todo => "TODO",
        TaskStatus::Doing => "DOING",
        TaskStatus::Done => "DONE",
        TaskStatus::Cancelled => "CANCELED",
        TaskStatus::Deferred => "WAITING",
    }
}

fn priority_letter(p: Priority) -> &'static str {
    match p {
        Priority::High => "A",
        Priority::Medium => "B",
        Priority::Low => "C",
        Priority::Highest | Priority::Lowest | Priority::None => "",
    }
}

/// A Logseq property key: lower case, `[a-z0-9_-]` only.
fn property_key(key: &str) -> String {
    let mut out = String::new();
    for c in to_lower(key.trim_matches(is_space)).chars() {
        if is_letter_or_number(c) || c == '_' || c == '-' {
            out.push(c);
        } else if is_space(c) {
            out.push('-');
        }
    }
    out
}

fn property_value(value: &Value, tags: bool) -> String {
    let mut items: Vec<String> = Vec::new();
    match value {
        Value::StringList(list) => {
            items.extend(list.iter().map(|v| v.trim_matches(is_space).to_owned()));
        }
        Value::List(list) => {
            for v in list {
                if matches!(v, Value::Map(_) | Value::List(_)) {
                    continue;
                }
                items.push(v.to_qstring().trim_matches(is_space).to_owned());
            }
        }
        Value::Map(_) | Value::Null => return String::new(),
        Value::Bool(b) => return if *b { "true" } else { "false" }.to_owned(),
        other => items.push(other.to_qstring().trim_matches(is_space).to_owned()),
    }
    items.retain(|i| !i.is_empty());
    if tags {
        for t in &mut items {
            if t.starts_with('#') {
                t.remove(0);
            }
            if t.contains(' ') || t.contains(',') {
                *t = format!("[[{t}]]");
            }
        }
    }
    items.join(", ")
}

/// First line of a block outside lists written as a bullet: a leading `[ ]` or `TODO` would make
/// the bullet a task (in Logseq and in Brulion), so the space after the marker becomes a
/// no-break space — the same text on screen, no task in either app.
fn without_task_marker(line: &str) -> String {
    let Some(marker) = match_task_marker_masked(line, &mask_inline_code(line), 0) else {
        return line.to_owned();
    };
    let mut out = line.to_owned();
    if marker.to < out.len() && matches!(out.as_bytes()[marker.to], b' ' | b'\t') {
        out.replace_range(marker.to..marker.to + 1, "\u{a0}");
    } else {
        out.insert(marker.to, '\u{a0}');
    }
    out
}

#[derive(Debug, Default)]
struct ConvertedLine {
    /// The bullet's first line (without "- ").
    text: String,
    /// SCHEDULED: / DEADLINE: lines.
    planning: Vec<String>,
    /// Block id removed from the line.
    id: String,
}

/// First line of a list item: task marker → keyword, emoji dates → planning, priority → `[#X]`.
fn convert_first_line(content: &str) -> ConvertedLine {
    let mut out = ConvertedLine::default();
    let mut content = content;
    if let Some(caret) = block_id_at_end(content) {
        out.id = caret.id;
        content = &content[..caret.from];
    }
    let masked = mask_inline_code(content);
    let Some(marker) = match_task_marker_masked(content, &masked, 0) else {
        out.text = content.to_owned();
        return out;
    };
    let word = if marker.kind == TaskMarkerKind::Keyword {
        marker.marker.clone()
    } else {
        keyword(marker.status).to_owned()
    };
    let mut rest = content[marker.content_start..].to_owned();

    // (from, to) of what is cut out of `rest`.
    let mut removals: Vec<(usize, usize)> = Vec::new();
    let mut due: Option<DateSpec> = None;
    let mut scheduled: Option<DateSpec> = None;
    let mut repeater = String::new();
    let mut priority = Priority::None;
    for t in find_tokens(&mask_inline_code(&rest)) {
        match t.kind {
            TokenKind::Due => {
                if due.is_none() {
                    due = t.spec();
                    removals.push((t.from, t.to));
                }
            }
            TokenKind::Scheduled => {
                if scheduled.is_none() {
                    scheduled = t.spec();
                    removals.push((t.from, t.to));
                }
            }
            TokenKind::Priority => {
                // Logseq knows A/B/C only: 🔺 / ⏬ stay as written (shown as text, read back
                // exactly).
                if priority == Priority::None
                    && t.priority != Priority::Highest
                    && t.priority != Priority::Lowest
                {
                    priority = t.priority;
                    removals.push((t.from, t.to));
                }
            }
            TokenKind::Recurrence => {
                let text = if t.value.is_empty() {
                    &t.canonical
                } else {
                    &t.value
                };
                let rep = parse_recurrence(text)
                    .map(|rule| rule_to_repeater(&rule))
                    .unwrap_or_default();
                if !rep.is_empty() && repeater.is_empty() {
                    repeater = rep;
                    removals.push((t.from, t.to));
                }
            }
            _ => {}
        }
    }
    // A repeater needs a date; without one the 🔁 token stays as text.
    if due.is_none() && scheduled.is_none() && !repeater.is_empty() {
        repeater.clear();
        removals.retain(|&(from, _)| !rest[from..].starts_with(RECURRENCE));
    }
    removals.sort_by_key(|r| std::cmp::Reverse(r.0));
    for (r_from, r_to) in removals {
        let mut from = r_from;
        if from > 0 && rest.as_bytes()[from - 1] == b' ' {
            from -= 1;
        }
        rest.replace_range(from..r_to, "");
    }
    let rest = rest.trim_matches(is_space);
    let letter = priority_letter(priority);
    out.text = format!(
        "{word}{}{}",
        if letter.is_empty() {
            String::new()
        } else {
            format!(" [#{letter}]")
        },
        if rest.is_empty() {
            String::new()
        } else {
            format!(" {rest}")
        }
    );
    if let Some(s) = scheduled {
        out.planning
            .push(format!("SCHEDULED: {}", logseq_timestamp(s, &repeater)));
    }
    if let Some(d) = due {
        let own = if scheduled.is_some() { "" } else { &repeater };
        out.planning
            .push(format!("DEADLINE: {}", logseq_timestamp(d, own)));
    }
    out
}

static BULLET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([ \t]*)([-*+]|([0-9]{1,9})[.)])([ \t]+|$)").expect("the bullet pattern is valid")
});

static ID_PROPERTY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!("(?i)^id::{WS}*([^ \\t\\n\\x0B\\x0C\\r]+){WS}*$"))
        .expect("the id pattern is valid")
});

struct Context<'v> {
    vault: &'v ExportVault,
    /// Vault path → "assets/<flat name>".
    assets: HashMap<String, String>,
}

fn page_name(vault: &ExportVault, path: &str) -> String {
    if let Some(d) = vault.note(path).and_then(|n| n.journal) {
        return format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
    }
    paths::strip_markdown_extension(path).to_owned()
}

fn convert(ctx: &Context, note: &VaultNote) -> String {
    let Some(parsed) = note.parsed.as_ref() else {
        return "\n".to_owned();
    };
    let content: &str = &note.content;
    let lines: Vec<&str> = split_lines(content).iter().map(|l| l.text).collect();
    let mut out: Vec<String> = Vec::new();
    page_properties(parsed, &lines, &mut out);
    for (i, b) in parsed.blocks.iter().enumerate() {
        if b.parent.is_some() || b.kind == BlockKind::Frontmatter {
            continue;
        }
        if b.kind == BlockKind::ListItem {
            emit_item(parsed, i, &lines, 0, &mut out);
        } else {
            emit_loose(b, &lines, 0, &mut out);
        }
    }
    let text = rewrite_links(ctx, note, &out.join("\n"));
    format!("{}\n", rewrite_tags(ctx, &text))
}

fn page_properties(parsed: &ParsedNote, lines: &[&str], out: &mut Vec<String>) {
    // Logseq-style page properties (frontmatter without "---"): already in the right syntax.
    for b in &parsed.blocks {
        if b.kind != BlockKind::Frontmatter || b.parent.is_some() || b.raw.starts_with("---") {
            continue;
        }
        let mut l = b.line;
        while l <= b.own_end_line && l < lines.len() {
            let line = lines[l].trim_matches(is_space);
            if !line.is_empty() {
                out.push(line.to_owned());
            }
            l += 1;
        }
    }
    let fm = &parsed.frontmatter;
    let mut keys: Vec<&String> = fm.keys().collect();
    let order = |k: &str| -> u8 {
        if k == "aliases" || k == "alias" {
            0
        } else if k == "tags" || k == "tag" {
            1
        } else {
            2
        }
    };
    keys.sort_by_key(|k| order(k)); // (stable)
    for key in keys {
        let tags = key == "tags" || key == "tag";
        let name = if key == "aliases" || key == "alias" {
            "alias".to_owned()
        } else if tags {
            "tags".to_owned()
        } else {
            property_key(key)
        };
        let value = property_value(&fm[key], tags);
        if !name.is_empty() && !value.is_empty() {
            out.push(format!("{name}:: {value}"));
        }
    }
    if !out.is_empty() {
        out.push(String::new());
    }
}

fn emit_item(
    parsed: &ParsedNote,
    index: usize,
    lines: &[&str],
    depth: usize,
    out: &mut Vec<String>,
) {
    let b = &parsed.blocks[index];
    if b.line >= lines.len() {
        return;
    }
    let first_raw = lines[b.line];
    let m = BULLET.captures(first_raw);
    let content_start = m.as_ref().map_or(0, |c| c.get(0).map_or(0, |g| g.end()));
    let content_col = visual_column(first_raw, content_start);
    let ordered = m
        .as_ref()
        .and_then(|c| c.get(3))
        .is_some_and(|g| !g.as_str().is_empty());
    let first = convert_first_line(&first_raw[content_start..]);
    let mut id = first.id.clone();
    let mut rest: Vec<String> = Vec::new();
    let mut l = b.line + 1;
    while l <= b.own_end_line && l < lines.len() {
        let mut line = dedent(lines[l], content_col).to_owned();
        if id.is_empty()
            && l == b.own_end_line
            && let Some(caret) = block_id_at_end(&line)
        {
            id = caret.id;
            line.truncate(caret.from);
        }
        if !b.id.is_empty() && standalone_block_id(&line) == b.id {
            id = b.id.clone();
            l += 1;
            continue;
        }
        rest.push(line);
        l += 1;
    }
    if id.is_empty() && !b.id.is_empty() && !b.properties.contains_key("id") {
        id = b.id.clone();
    }
    let indent = "\t".repeat(depth);
    out.push(format!("{indent}- {}", first.text));
    let cont = format!("{indent}  ");
    if ordered {
        out.push(format!("{cont}logseq.order-list-type:: number"));
    }
    if !id.is_empty() {
        out.push(format!("{cont}id:: {}", logseq_uuid(&id)));
    }
    for p in &first.planning {
        out.push(format!("{cont}{p}"));
    }
    for line in &rest {
        // An existing `id::` gets the same UUID as references to it.
        if let Some(pm) = ID_PROPERTY.captures(line.trim_matches(is_space)) {
            out.push(format!("{cont}id:: {}", logseq_uuid(&pm[1])));
            continue;
        }
        if line.trim_matches(is_space).is_empty() {
            out.push(String::new());
        } else {
            out.push(format!("{cont}{line}"));
        }
    }
    // As in the renderers: on the deepest list level the descendants follow, on that level.
    if depth + 1 >= MAX_LIST_LEVELS {
        return;
    }
    for child in listed_items(parsed, &b.children, depth + 1) {
        if parsed.blocks[child].kind == BlockKind::ListItem {
            emit_item(parsed, child, lines, depth + 1, out);
        } else {
            emit_loose(&parsed.blocks[child], lines, depth + 1, out);
        }
    }
}

/// A block outside lists (paragraph, heading, code, table, quote, …) as one bullet.
fn emit_loose(b: &Block, lines: &[&str], depth: usize, out: &mut Vec<String>) {
    let mut source: Vec<String> = Vec::new();
    let mut l = b.line;
    while l <= b.end_line && l < lines.len() {
        source.push(lines[l].to_owned());
        l += 1;
    }
    let mut id = String::new();
    while source
        .last()
        .is_some_and(|s| s.trim_matches(is_space).is_empty())
    {
        source.pop();
    }
    if !source.is_empty() && !b.id.is_empty() {
        let last = source.len() - 1;
        if standalone_block_id(&source[last]) == b.id {
            source.pop();
            id = b.id.clone();
        } else if let Some(caret) = block_id_at_end(&source[last])
            && caret.id == b.id
        {
            source[last].truncate(caret.from);
            id = b.id.clone();
        } else if let Some(head) = block_id_at_end(&source[0])
            && head.id == b.id
        {
            source[0].truncate(head.from);
            id = b.id.clone();
        }
    }
    if source.is_empty() {
        return;
    }
    let mut common: Option<usize> = None;
    for s in &source {
        if s.trim_matches(is_space).is_empty() {
            continue;
        }
        let k = s.bytes().take_while(|&c| c == b' ' || c == b'\t').count();
        let col = visual_column(s, k);
        common = Some(common.map_or(col, |c| c.min(col)));
    }
    let common = common.unwrap_or(0);
    let indent = "\t".repeat(depth);
    out.push(format!(
        "{indent}- {}",
        without_task_marker(dedent(&source[0], common))
    ));
    let cont = format!("{indent}  ");
    // The id property follows a title line; inside a code fence, a table, HTML or a quote it
    // would become content, so there it goes after the block (as Logseq writes it).
    let id_after = matches!(
        b.kind,
        BlockKind::Code
            | BlockKind::Table
            | BlockKind::Html
            | BlockKind::Quote
            | BlockKind::Callout
    );
    if !id.is_empty() && !id_after {
        out.push(format!("{cont}id:: {}", logseq_uuid(&id)));
    }
    for s in &source[1..] {
        if s.trim_matches(is_space).is_empty() {
            out.push(String::new());
        } else {
            out.push(format!("{cont}{}", dedent(s, common)));
        }
    }
    if !id.is_empty() && id_after {
        out.push(format!("{cont}id:: {}", logseq_uuid(&id)));
    }
}

/// A tag names a page (SYNTAX §3): when Logseq knows that page under another name (a page in a
/// folder is the namespace "Projekty/Dom"), the tag says it — `#[[Projekty/Dom]]`, a `tags::` item
/// `[[Projekty/Dom]]`. Aliases stay (Logseq resolves the exported `alias::`).
fn rewrite_tags(ctx: &Context, text: &str) -> String {
    let vault = ctx.vault;
    let mut out = String::new();
    let mut last = 0usize;
    for t in find_note_tags(text) {
        if t.from < last || t.form == TagForm::Frontmatter {
            continue;
        }
        let Some(page) = vault.index().resolve_tag(&t.name) else {
            continue;
        };
        let Some(target) = vault.note(&page) else {
            continue;
        };
        let Some(parsed) = target.parsed.as_ref() else {
            continue;
        };
        let key = to_lower(&t.name);
        let alias = parsed.aliases.iter().any(|a| to_lower(&nfc(a)) == key);
        let name = page_name(vault, &page);
        if alias || eq_ignore_case(&name, &t.name) || tag_syntax(&name).is_empty() {
            continue;
        }
        let property = t.form == TagForm::Property;
        out.push_str(&text[last..t.from]);
        out.push_str(if property { "[[" } else { "#[[" });
        out.push_str(&name);
        out.push_str("]]");
        last = t.to;
    }
    if last == 0 {
        return text.to_owned();
    }
    out.push_str(&text[last..]);
    out
}

fn rewrite_links(ctx: &Context, note: &VaultNote, text: &str) -> String {
    let vault = ctx.vault;
    let asset = |path: &str| -> String {
        format!("../{}", ctx.assets.get(path).map_or("", String::as_str))
    };
    replace_links(text, &|l: &FoundLink| -> Option<String> {
        match l.kind {
            LinkKind::BlockRef => Some(format!("(({}))", logseq_uuid(&l.target))),
            LinkKind::BlockEmbed => Some(format!("{{{{embed (({}))}}}}", logseq_uuid(&l.target))),
            LinkKind::Wiki | LinkKind::Embed => {
                let embed = l.kind == LinkKind::Embed;
                if !l.block_id.is_empty() {
                    let reference = format!("(({}))", logseq_uuid(&l.block_id));
                    return Some(if embed {
                        format!("{{{{embed {reference}}}}}")
                    } else {
                        reference
                    });
                }
                if l.target.is_empty() {
                    return Some(if l.display.is_empty() {
                        l.heading.clone()
                    } else {
                        l.display.clone()
                    });
                }
                let resolved = vault.resolve(&l.target, &note.path);
                if let Some(r) = resolved.as_deref().filter(|r| vault.is_attachment(r)) {
                    let label = if l.display.is_empty() {
                        paths::basename(r).to_owned()
                    } else {
                        l.display.clone()
                    };
                    return Some(markdown_link(
                        &label,
                        &encode_link_path(&asset(r)),
                        embed,
                        "",
                    ));
                }
                let page = match &resolved {
                    Some(r) => page_name(vault, r),
                    None => paths::strip_markdown_extension(&l.target).to_owned(),
                };
                if embed {
                    return Some(format!("{{{{embed [[{page}]]}}}}"));
                }
                if !l.display.is_empty() && !eq_ignore_case(&l.display, &page) {
                    return Some(format!("[{}]([[{page}]])", l.display));
                }
                Some(format!("[[{page}]]"))
            }
            LinkKind::Markdown => {
                if l.has_url_scheme {
                    return None;
                }
                let resolved = vault.resolve(&l.target, &note.path)?;
                if vault.is_attachment(&resolved) {
                    return Some(markdown_link(
                        &l.display,
                        &encode_link_path(&asset(&resolved)),
                        l.image,
                        &l.title,
                    ));
                }
                let page = page_name(vault, &resolved);
                let shown = l.display.trim_matches(is_space);
                if shown.is_empty() || eq_ignore_case(shown, &page) {
                    return Some(format!("[[{page}]]"));
                }
                Some(format!("[{}]([[{page}]])", l.display))
            }
            _ => None,
        }
    })
}

fn config_edn() -> Vec<u8> {
    b"{:meta/version 1\n :preferred-format \"Markdown\"\n :journal/page-title-format \"yyyy-MM-dd\"\n :journal/file-name-format \"yyyy_MM_dd\"\n :file/name-format :triple-lowbar}\n".to_vec()
}

/// The "logseq-zip" exporter.
#[derive(Debug, Clone, Copy, Default)]
pub struct LogseqZipExporter;

impl Exporter for LogseqZipExporter {
    fn id(&self) -> &str {
        "logseq-zip"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "Logseq (ZIP)")
    }

    fn file_extension(&self) -> String {
        ".zip".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = ExportVault::new(input);
        let mut ctx = Context {
            vault: &vault,
            assets: HashMap::new(),
        };
        let mut claims = PathClaims::new(None);
        let attachments_prefix =
            format!("{}/", paths::normalize(&vault.config().attachments_folder));
        for a in vault.attachments() {
            let mut rel = a.path.as_str();
            if attachments_prefix.len() > 1
                && let Some(stripped) = rel.strip_prefix(attachments_prefix.as_str())
            {
                rel = stripped;
            }
            let claimed = claims.claim(&format!("assets/{}", rel.replace('/', "_")));
            ctx.assets.insert(a.path.clone(), claimed);
        }
        let root = format!("{}/", paths::sanitize_file_name(&vault.vault_name()));
        let mut entries: Vec<FileEntry> = Vec::new();
        let mut page_files = PathClaims::new(None);
        for n in vault.notes() {
            let file = match n.journal {
                Some(d) => format!(
                    "journals/{:04}_{:02}_{:02}.md",
                    d.year(),
                    d.month(),
                    d.day()
                ),
                None => format!(
                    "pages/{}.md",
                    logseq_file_name_for_page(paths::strip_markdown_extension(&n.path))
                ),
            };
            entries.push(FileEntry::new(
                format!("{root}{}", page_files.claim(&file)),
                convert(&ctx, n).into_bytes(),
            ));
        }
        for a in vault.attachments() {
            let target = ctx.assets.get(&a.path).cloned().unwrap_or_default();
            entries.push(FileEntry::new(format!("{root}{target}"), a.data.clone()));
        }
        entries.push(FileEntry::new(
            format!("{root}logseq/config.edn"),
            config_edn(),
        ));
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("logseq", ".zip"),
                mime: "application/zip".to_owned(),
                data: vault.zip(&entries),
            }],
            warnings: Vec::new(),
        }
    }
}

/// The "logseq-zip" exporter for a registry.
pub fn make_logseq_zip_exporter() -> Box<dyn Exporter> {
    Box::new(LogseqZipExporter)
}
