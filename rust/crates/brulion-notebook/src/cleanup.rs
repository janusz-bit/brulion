//! Tidying a notebook: the notes and attachments nothing refers to (`cleanup.h`, docs/UI.md
//! "Cleaning up").

use std::collections::{HashMap, HashSet};

use brulion_dataview::ast::{CommandKind, Expr, ExprKind, Source, SourceKind};
use brulion_dataview::{Value as DvValue, parse_query};
use brulion_drawing::excalidrawmd::looks_like_excalidraw_markdown;
use brulion_index::query::{QueryFilterKind, find_query_names};
use brulion_index::{SharedPath, VaultIndex};
use brulion_markdown::frontmatter::{find_frontmatter, parse_yaml};
use brulion_markdown::inlines::parse_wiki_inner;
use brulion_markdown::lines::{
    InlineSpanKind, MaskOptions, doc_comment_ranges, fence_open, inline_spans, is_fence_close,
    quote_prefix_of,
};
use brulion_markdown::pagelook::{PAGE_COVER_KEY, PageCoverKind, parse_page_cover};
use brulion_markdown::{
    BlockKind, ParsedNote, TaskStatus, Value as MdValue, is_encrypted_note_path,
};
use brulion_periodic::{Period, periodic_note_from_path, template_path};
use brulion_qt::{
    ends_with_ignoring_case, eq_ignoring_case, percent_decoded, starts_with_ignoring_case,
    to_percent_encoding,
};
use brulion_util::paths;
use brulion_util::unicode::{is_letter_or_number, to_lower};
use brulion_vault::VaultPath;
use brulion_vault::config::VaultConfig;

/// A note or attachment nothing refers to, with what deleting it would take away.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnreferencedFile {
    pub path: VaultPath,
    pub attachment: bool,
    /// Tasks still to do (to do, in progress, deferred).
    pub open_tasks: usize,
    /// Reminders, without those on closed tasks.
    pub reminders: usize,
}

fn insert_if_other(target: SharedPath, from: &str, out: &mut HashSet<String>) {
    if !target.is_empty() && *target != *from {
        out.insert(target.to_string());
    }
}

fn insert_resolved(index: &VaultIndex, target: &str, from: &str, out: &mut HashSet<String>) {
    let target = target.trim();
    if target.is_empty() {
        return;
    }
    if let Some(resolved) = index.resolve_link(target, from) {
        insert_if_other(resolved, from, out);
    }
}

fn insert_folder_or_file(index: &VaultIndex, raw: &str, from: &str, out: &mut HashSet<String>) {
    let value = paths::normalize(raw.trim().trim_matches('/'));
    if value.is_empty() {
        return;
    }
    let file = if paths::is_markdown(&value) {
        value.clone()
    } else {
        format!("{value}.md")
    };
    let folder = format!(
        "{}/",
        index.note_folder(&value).unwrap_or_else(|| value.clone())
    );
    index.for_each_note(|path, _| {
        if path != from && (eq_ignoring_case(path, &file) || path.starts_with(&folder)) {
            out.insert(path.to_owned());
        }
    });
}

fn insert_cover_target(
    index: &VaultIndex,
    cover_val: &MdValue,
    from: &str,
    out: &mut HashSet<String>,
) {
    let cover = parse_page_cover(cover_val);
    if cover.kind != PageCoverKind::File {
        return;
    }
    insert_resolved(index, &cover.target, from, out);
    if cover.target.contains('%') {
        let decoded = percent_decoded(&cover.target);
        insert_resolved(index, &decoded, from, out);
    }
}

/// Strip a leading list marker (`- `, `* `, `+ `, `1. `, `1) `) and optional task checkbox on the
/// first line of a list item.
fn after_list_marker(line: &str) -> &str {
    let s = line.trim_start();
    let rest = if let Some(r) = s
        .strip_prefix("- ")
        .or_else(|| s.strip_prefix("* "))
        .or_else(|| s.strip_prefix("+ "))
    {
        r
    } else {
        let digits = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        let bytes = s.as_bytes();
        if digits > 0
            && digits < bytes.len()
            && matches!(bytes[digits], b'.' | b')')
            && bytes.get(digits + 1) == Some(&b' ')
        {
            &s[digits + 2..]
        } else {
            s
        }
    };
    rest.trim_start()
}

fn fence_lang_name(info: &str) -> String {
    let first = info.split_whitespace().next().unwrap_or("");
    to_lower(first)
}

/// A fenced code block found in a note (byte ranges of the body and the entire block including
/// fences).
struct FencedBlock {
    lang: String,
    body_from: usize,
    body_to: usize,
    full_from: usize,
    full_to: usize,
}

fn fenced_blocks(content: &str, note: &ParsedNote) -> Vec<FencedBlock> {
    let mut out = Vec::new();
    let lines = brulion_text::split_lines(content);
    if lines.is_empty() {
        return out;
    }
    let last_idx = lines.len() - 1;
    for b in &note.blocks {
        if b.kind != BlockKind::Code && b.kind != BlockKind::ListItem {
            continue;
        }
        let line = b.line.min(last_idx);
        let end = b.own_end_line.min(last_idx);
        if b.kind == BlockKind::Code {
            let full_from = lines[line].start;
            let full_to = lines[end].start + lines[end].text.len();
            let last_body = if end > line {
                let open = fence_open(lines[line].text).or_else(|| {
                    let qp = quote_prefix_of(lines[line].text).length;
                    fence_open(&lines[line].text[qp..])
                });
                let closes = open.is_some_and(|ref o| {
                    let qp = quote_prefix_of(lines[end].text).length;
                    is_fence_close(lines[end].text, o) || is_fence_close(&lines[end].text[qp..], o)
                });
                if closes { end - 1 } else { end }
            } else {
                end
            };
            let (body_from, body_to) = if line < last_body {
                (
                    lines[line + 1].start,
                    lines[last_body].start + lines[last_body].text.len(),
                )
            } else {
                (full_from, full_from)
            };
            out.push(FencedBlock {
                lang: to_lower(&b.lang),
                body_from,
                body_to,
                full_from,
                full_to,
            });
            continue;
        }
        let mut ln = line;
        while ln <= end {
            let raw = lines[ln].text;
            let text = if ln == line {
                after_list_marker(raw)
            } else {
                let qp = quote_prefix_of(raw).length;
                raw[qp..].trim_start()
            };
            let Some(open) = fence_open(text) else {
                ln += 1;
                continue;
            };
            let mut close = ln + 1;
            while close <= end {
                let c_raw = lines[close].text;
                let c_qp = quote_prefix_of(c_raw).length;
                if is_fence_close(c_raw, &open) || is_fence_close(&c_raw[c_qp..], &open) {
                    break;
                }
                close += 1;
            }
            let full_from = lines[ln].start;
            let full_end_ln = close.min(end);
            let full_to = lines[full_end_ln].start + lines[full_end_ln].text.len();
            let (body_from, body_to) = if ln + 1 < close && close <= end + 1 {
                let last_body = close - 1;
                (
                    lines[ln + 1].start,
                    lines[last_body].start + lines[last_body].text.len(),
                )
            } else {
                (full_from, full_from)
            };
            out.push(FencedBlock {
                lang: fence_lang_name(&open.info),
                body_from,
                body_to,
                full_from,
                full_to,
            });
            ln = close + 1;
        }
    }
    out.sort_by_key(|b| (b.full_from, b.full_to));
    out
}

fn unescape_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(next) = chars.next()
        {
            match next {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                other => out.push(other),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parse a string literal starting at `bytes[0]` (`"` or `'`). Returns `(decoded, bytes_consumed)`.
fn read_quoted_literal(s: &str) -> Option<(String, usize)> {
    let quote = s.as_bytes().first().copied()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return Some((unescape_quoted(&s[1..i]), i + 1));
        }
        i += 1;
    }
    None
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn read_wiki_at(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix("[[")?;
    let mut i = 0;
    let bytes = rest.as_bytes();
    while i + 1 < bytes.len() {
        if bytes[i] == b'[' || bytes[i] == b'\n' || bytes[i] == b'\r' {
            return None;
        }
        if bytes[i] == b']' && bytes[i + 1] == b']' {
            let inner = &rest[..i];
            let target = parse_wiki_inner(inner)?.target;
            return Some((target, 2 + i + 2));
        }
        i += 1;
    }
    None
}

/// Read up to `max_args` leading string-literal arguments from inside `(...)`.
fn read_call_string_args(s: &str, max_args: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s.trim_start();
    while out.len() < max_args {
        let Some((val, consumed)) = read_quoted_literal(rest) else {
            break;
        };
        out.push(val);
        rest = rest[consumed..].trim_start();
        let Some(after_comma) = rest.strip_prefix(',') else {
            break;
        };
        rest = after_comma.trim_start();
    }
    out
}

/// Extract wiki links (`[[Target]]`) and `link("Target")` calls from a Dataview expression
/// (inline query or fallback for unparsed Dataview blocks), ignoring string literals.
fn collect_dql_expr_refs(expr: &str, from: &str, index: &VaultIndex, out: &mut HashSet<String>) {
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if (b == b'"' || b == b'\'')
            && let Some((_, consumed)) = read_quoted_literal(&expr[i..])
        {
            i += consumed;
            continue;
        }
        if b == b'['
            && let Some((target, consumed)) = read_wiki_at(&expr[i..])
        {
            insert_resolved(index, &target, from, out);
            i += consumed;
            continue;
        }
        if (b == b'l' || b == b'L')
            && starts_with_ignoring_case(&expr[i..], "link")
            && (i == 0 || (!is_ident_byte(bytes[i - 1]) && bytes[i - 1] != b'.'))
        {
            let after_name = expr[i + 4..].trim_start();
            if let Some(after_paren) = after_name.strip_prefix('(') {
                if let Some(target) = read_call_string_args(after_paren, 1).into_iter().next() {
                    insert_resolved(index, &target, from, out);
                }
                i += 4;
                continue;
            }
        }
        i += expr[i..].chars().next().map_or(1, char::len_utf8);
    }
}

fn collect_dv_source_refs(
    source: &Source,
    from: &str,
    index: &VaultIndex,
    out: &mut HashSet<String>,
) {
    match source.kind {
        SourceKind::Tag => {
            if let Some(p) = index.resolve_tag(&source.value) {
                insert_if_other(p, from, out);
            }
        }
        SourceKind::Folder => insert_folder_or_file(index, &source.value, from, out),
        SourceKind::Link | SourceKind::Outgoing => {
            insert_resolved(index, &source.value, from, out);
        }
        SourceKind::Current => {}
        SourceKind::And | SourceKind::Or | SourceKind::Not => {
            if let Some(a) = &source.a {
                collect_dv_source_refs(a, from, index, out);
            }
            if let Some(b) = &source.b {
                collect_dv_source_refs(b, from, index, out);
            }
        }
    }
}

fn collect_dv_expr_refs(expr: &Expr, from: &str, index: &VaultIndex, out: &mut HashSet<String>) {
    match expr.kind {
        ExprKind::Link => insert_resolved(index, &expr.name, from, out),
        ExprKind::Call if eq_ignoring_case(&expr.name, "link") => {
            if let Some(first) = expr.args.first()
                && first.kind == ExprKind::Literal
                && let DvValue::String(s) = &first.value
            {
                insert_resolved(index, s.as_str(), from, out);
            }
        }
        _ => {}
    }
    for arg in &expr.args {
        collect_dv_expr_refs(arg, from, index, out);
    }
}

fn collect_dataview_refs(body: &str, from: &str, index: &VaultIndex, out: &mut HashSet<String>) {
    let Ok(query) = parse_query(body) else {
        return;
    };
    if let Some(source) = &query.from {
        collect_dv_source_refs(source, from, index, out);
    }
    for (expr, _) in &query.columns {
        collect_dv_expr_refs(expr, from, index, out);
    }
    for cmd in &query.commands {
        if let Some(expr) = &cmd.expr {
            collect_dv_expr_refs(expr, from, index, out);
        }
        if cmd.kind == CommandKind::Sort {
            for key in &cmd.sort {
                collect_dv_expr_refs(&key.expr, from, index, out);
            }
        }
    }
}

fn unwrap_wiki_or_raw(value: &str) -> String {
    let t = value.trim();
    if let Some(inner) = t.strip_prefix("[[").and_then(|s| s.strip_suffix("]]"))
        && let Some(parts) = parse_wiki_inner(inner)
        && !parts.target.is_empty()
    {
        return parts.target;
    }
    t.to_owned()
}

fn collect_base_expr_refs(expr: &str, from: &str, index: &VaultIndex, out: &mut HashSet<String>) {
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if (b == b'"' || b == b'\'')
            && let Some((_, consumed)) = read_quoted_literal(&expr[i..])
        {
            i += consumed;
            continue;
        }
        if b == b'['
            && let Some((target, consumed)) = read_wiki_at(&expr[i..])
        {
            insert_resolved(index, &target, from, out);
            i += consumed;
            continue;
        }
        if is_ident_byte(b) && (i == 0 || !is_ident_byte(bytes[i - 1])) {
            let start = i;
            while i < bytes.len() && is_ident_byte(bytes[i]) {
                i += 1;
            }
            let ident = &expr[start..i];
            let after_ident = expr[i..].trim_start();
            let preceded_by_dot = start > 0 && bytes[start - 1] == b'.';
            if let Some(after_paren) = after_ident.strip_prefix('(') {
                if eq_ignoring_case(ident, "haslink")
                    || (!preceded_by_dot && eq_ignoring_case(ident, "link"))
                {
                    if let Some(arg) = read_call_string_args(after_paren, 1).into_iter().next() {
                        let target = unwrap_wiki_or_raw(&arg);
                        insert_resolved(index, &target, from, out);
                    }
                } else if eq_ignoring_case(ident, "hastag") {
                    for arg in read_call_string_args(after_paren, 16) {
                        let tag = arg.trim();
                        let tag = tag.strip_prefix('#').unwrap_or(tag);
                        if !tag.is_empty()
                            && let Some(p) = index.resolve_tag(tag)
                        {
                            insert_if_other(p, from, out);
                        }
                    }
                } else if eq_ignoring_case(ident, "infolder")
                    && let Some(arg) = read_call_string_args(after_paren, 1).into_iter().next()
                {
                    insert_folder_or_file(index, &arg, from, out);
                }
                continue;
            }
            // Handle `file.path == "..."`, `file.path != "..."`, `file.path.startsWith("...")`,
            // `file.name == "..."`, `file.name != "..."`.
            if eq_ignoring_case(ident, "file")
                && let Some(after_dot) = after_ident.strip_prefix('.')
            {
                let after_dot = after_dot.trim_start();
                let is_path = starts_with_ignoring_case(after_dot, "path")
                    && !after_dot
                        .as_bytes()
                        .get(4)
                        .is_some_and(|&b| is_ident_byte(b));
                let is_name = starts_with_ignoring_case(after_dot, "name")
                    && !after_dot
                        .as_bytes()
                        .get(4)
                        .is_some_and(|&b| is_ident_byte(b));
                if is_path || is_name {
                    let field_len = 4;
                    let tail = after_dot[field_len..].trim_start();
                    if is_path
                        && let Some(rest) = tail.strip_prefix('.')
                        && starts_with_ignoring_case(rest.trim_start(), "startswith")
                        && !rest
                            .trim_start()
                            .as_bytes()
                            .get("startswith".len())
                            .is_some_and(|&b| is_ident_byte(b))
                    {
                        let r = rest.trim_start();
                        let after_fn = r["startswith".len()..].trim_start();
                        if let Some(after_paren) = after_fn.strip_prefix('(')
                            && let Some(arg) =
                                read_call_string_args(after_paren, 1).into_iter().next()
                        {
                            let trimmed = arg.trim().trim_matches('/');
                            if !trimmed.is_empty() {
                                insert_folder_or_file(index, trimmed, from, out);
                            }
                        }
                    } else if let Some(after_op) = tail
                        .strip_prefix("==")
                        .or_else(|| tail.strip_prefix("!="))
                        .or_else(|| tail.strip_prefix('='))
                        && let Some((val, _)) = read_quoted_literal(after_op.trim_start())
                    {
                        if val.trim_end().ends_with('/') {
                            insert_folder_or_file(index, &val, from, out);
                        } else {
                            insert_resolved(index, &val, from, out);
                            if val.contains('%') {
                                insert_resolved(index, &percent_decoded(&val), from, out);
                            }
                        }
                    }
                }
            }
            continue;
        }
        i += expr[i..].chars().next().map_or(1, char::len_utf8);
    }
}

fn collect_base_filter_values(
    value: &MdValue,
    from: &str,
    index: &VaultIndex,
    depth: usize,
    out: &mut HashSet<String>,
) {
    if depth > 64 {
        return;
    }
    match value {
        MdValue::String(s) => collect_base_expr_refs(s, from, index, out),
        MdValue::StringList(items) => {
            for item in items {
                collect_base_expr_refs(item, from, index, out);
            }
        }
        MdValue::List(items) => {
            for item in items {
                collect_base_filter_values(item, from, index, depth + 1, out);
            }
        }
        MdValue::Map(map) => {
            for key in ["and", "or", "not"] {
                if let Some(child) = map.get(key) {
                    collect_base_filter_values(child, from, index, depth + 1, out);
                }
            }
        }
        _ => {}
    }
}

/// Extract page and picture references from a Bases YAML document (a `.base` file or the body of
/// a ```` ```base ```` fenced block).
pub(crate) fn collect_base_refs(
    yaml: &str,
    from: &str,
    index: &VaultIndex,
    out: &mut HashSet<String>,
) {
    let data = parse_yaml(yaml);
    if data.is_empty() {
        return;
    }
    if let Some(filters) = data.get("filters") {
        collect_base_filter_values(filters, from, index, 0, out);
    }
    if let Some(MdValue::Map(formulas)) = data.get("formulas") {
        for expr in formulas.values() {
            if let MdValue::String(s) = expr {
                collect_base_expr_refs(s, from, index, out);
            }
        }
    }
    if let Some(MdValue::List(views)) = data.get("views") {
        for view in views {
            if let MdValue::Map(v) = view {
                if let Some(filters) = v.get("filters") {
                    collect_base_filter_values(filters, from, index, 0, out);
                }
                if let Some(image) = v.get("image") {
                    insert_cover_target(index, image, from, out);
                }
            }
        }
    }
}

fn collect_inline_query_refs(
    content: &str,
    fenced: &[FencedBlock],
    from: &str,
    index: &VaultIndex,
    out: &mut HashSet<String>,
) {
    let body_start = find_frontmatter(content).map_or(0, |fm| fm.body_start);
    let lines = brulion_text::split_lines(content);
    let mut skip: Vec<(usize, usize)> = Vec::with_capacity(fenced.len() + 4);
    if body_start > 0 {
        skip.push((0, body_start));
    }
    for b in fenced {
        skip.push((b.full_from, b.full_to));
    }
    skip.extend(doc_comment_ranges(content, &lines));
    skip.sort_by_key(|&(a, b)| (a, b));

    let opts = MaskOptions {
        comments: true,
        html_comments: true,
    };
    let mut pos = 0;
    let mut scan_chunk = |chunk: &str| {
        if !chunk.contains('`') {
            return;
        }
        for span in inline_spans(chunk, opts) {
            if span.kind != InlineSpanKind::Code {
                continue;
            }
            let inner = &chunk[span.from + span.fence..span.to - span.fence];
            let mut normalized = inner.replace("\r\n", " ").replace(['\n', '\r'], " ");
            if normalized.len() >= 2
                && normalized.starts_with(' ')
                && normalized.ends_with(' ')
                && !normalized.trim().is_empty()
            {
                normalized = normalized[1..normalized.len() - 1].to_string();
            }
            let Some(expr) = normalized.trim().strip_prefix('=').map(str::trim) else {
                continue;
            };
            if !expr.is_empty() {
                collect_dql_expr_refs(expr, from, index, out);
            }
        }
    };
    for (s_from, s_to) in skip {
        if s_from > pos {
            scan_chunk(&content[pos..s_from]);
        }
        pos = pos.max(s_to);
    }
    if pos < content.len() {
        scan_chunk(&content[pos..]);
    }
}

/// Every file referenced by a note's ```` ```query ````, ```` ```dataview ````, ```` ```base ````,
/// inline `` `= ...` `` queries, or `banner` page cover. Self-references are omitted.
pub(crate) fn collect_note_query_and_cover_refs(
    from: &str,
    content: &str,
    note: Option<&ParsedNote>,
    index: &VaultIndex,
    out: &mut HashSet<String>,
) {
    if let Some(n) = note
        && let Some(cover_val) = n.properties.get(PAGE_COVER_KEY)
    {
        insert_cover_target(index, cover_val, from, out);
    }
    if !content.contains('`') && !content.contains("~~~") {
        return;
    }
    for name in find_query_names(content, note) {
        let named: Option<SharedPath> = match name.kind {
            QueryFilterKind::Tag => index.resolve_tag(&name.value),
            QueryFilterKind::Ref | QueryFilterKind::Page => index.resolve_link(&name.value, from),
            _ => None,
        };
        if let Some(named) = named {
            insert_if_other(named, from, out);
        }
    }
    let Some(n) = note else {
        return;
    };
    let fenced = fenced_blocks(content, n);
    for b in &fenced {
        if b.body_from >= b.body_to {
            continue;
        }
        let body = &content[b.body_from..b.body_to];
        match b.lang.as_str() {
            "dataview" => collect_dataview_refs(body, from, index, out),
            "base" => collect_base_refs(body, from, index, out),
            _ => {}
        }
    }
    collect_inline_query_refs(content, &fenced, from, index, out);
}

/// Collect decoded string values from a note's properties (after YAML `\u` unescaping) for
/// attachment matching.
pub(crate) fn property_string_values(note: &ParsedNote) -> Vec<String> {
    let mut out = Vec::new();
    for val in note.properties.values() {
        match val {
            MdValue::String(s) if !s.is_empty() => out.push(s.clone()),
            MdValue::StringList(items) => {
                for s in items {
                    if !s.is_empty() {
                        out.push(s.clone());
                    }
                }
            }
            MdValue::List(items) => {
                for item in items {
                    let s = item.to_qstring();
                    if !s.is_empty() {
                        out.push(s);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Every file some note refers to, by links, `((id))` references, tags, `banner` covers,
/// inline queries and ```query / ```dataview / ```base filters; a note's references to itself do
/// not count.
fn referenced_files(index: &VaultIndex) -> HashSet<String> {
    let mut referenced: HashSet<String> = HashSet::new();
    for from in index.paths().iter() {
        for link in index.outgoing_links(from) {
            if let Some(target) = &link.target
                && !target.is_empty()
                && **target != **from
            {
                referenced.insert(target.to_string());
            }
        }
    }
    for tag in index.tags().iter() {
        if let Some(named) = index.resolve_tag(&tag.tag)
            && tag.paths.iter().any(|p| **p != *named)
        {
            referenced.insert(named.to_string());
        }
    }
    index.for_each_note(|from, note| {
        if !note.properties.contains_key(PAGE_COVER_KEY)
            && !index
                .content(from)
                .is_some_and(|c| c.contains('`') || c.contains("~~~"))
        {
            return;
        }
        let content = index.content(from).unwrap_or_default();
        collect_note_query_and_cover_refs(from, &content, Some(note), index, &mut referenced);
    });
    referenced
}

/// `QChar::isLetterOrNumber` of one UTF-16 unit: a character above U+FFFF is two units, neither
/// of them a letter.
fn unit_is_letter_or_number(c: char) -> bool {
    c.len_utf16() == 1 && is_letter_or_number(c)
}

fn scan_attachment_text(
    text: &str,
    by_name: &HashMap<String, Vec<&str>>,
    lengths_by_ext: &HashMap<String, Vec<usize>>,
    named: &mut HashSet<String>,
) {
    let lower = to_lower(text);
    for (dot, _) in lower.match_indices('.') {
        let mut end = dot + 1;
        // A name's extension may end with what percent-encoding leaves: letters, digits.
        for c in lower[end..].chars() {
            if !unit_is_letter_or_number(c) {
                break;
            }
            end += c.len_utf8();
        }
        let Some(lengths) = lengths_by_ext.get(&lower[dot + 1..end]) else {
            continue;
        };
        for &length in lengths {
            let Some(start) = end
                .checked_sub(length)
                .filter(|&s| lower.is_char_boundary(s))
            else {
                continue;
            };
            if lower[..start]
                .chars()
                .next_back()
                .is_some_and(unit_is_letter_or_number)
            {
                continue;
            }
            if let Some(files) = by_name.get(&lower[start..end]) {
                named.extend(files.iter().map(|f| (*f).to_owned()));
            }
        }
    }
}

/// The attachments of `candidates` whose file name stands in the text of a note (raw, decoded
/// frontmatter properties, or percent-decoded): one pass over each text, looking up what ends at
/// each ".extension" (a notebook may hold thousands of attachments). A name inside a longer word
/// ("plan.png" in "myplan.png") does not count.
fn attachments_named_in_text(index: &VaultIndex, candidates: &[String]) -> HashSet<String> {
    // lower-case name, also percent-encoded → files
    let mut by_name: HashMap<String, Vec<&str>> = HashMap::new();
    // lower-case extension → the names' lengths (bytes)
    let mut lengths_by_ext: HashMap<String, Vec<usize>> = HashMap::new();
    for path in candidates {
        let name = to_lower(paths::basename(path));
        let encoded = to_lower(&to_percent_encoding(name.as_bytes(), b"!$&'()*+,;=@~", b""));
        for n in [Some(&name), (encoded != name).then_some(&encoded)]
            .into_iter()
            .flatten()
        {
            // Nothing to tell the name from an ordinary word without an extension.
            let Some(dot) = n.rfind('.').filter(|&d| d > 0 && d + 1 < n.len()) else {
                continue;
            };
            by_name.entry(n.clone()).or_default().push(path);
            let lengths = lengths_by_ext.entry(n[dot + 1..].to_owned()).or_default();
            if !lengths.contains(&n.len()) {
                lengths.push(n.len());
            }
        }
    }

    let mut named: HashSet<String> = HashSet::new();
    if by_name.is_empty() {
        return named; // no name to look for: no text to read
    }
    index.for_each_note(|from, note| {
        let raw = index.content(from).unwrap_or_default();
        scan_attachment_text(&raw, &by_name, &lengths_by_ext, &mut named);
        if raw.contains('%') {
            let decoded = percent_decoded(&raw);
            scan_attachment_text(&decoded, &by_name, &lengths_by_ext, &mut named);
        }
        // Decoded frontmatter properties cover YAML `\u` escapes (including surrogate pairs) and
        // custom cover properties like `okladka: "[](assets/G\u00f3ry%201.png)"`.
        for prop_val in property_string_values(note) {
            scan_attachment_text(&prop_val, &by_name, &lengths_by_ext, &mut named);
            if prop_val.contains('%') {
                let decoded = percent_decoded(&prop_val);
                scan_attachment_text(&decoded, &by_name, &lengths_by_ext, &mut named);
            }
        }
    });
    named
}

/// A hidden file, or one in a hidden folder: a segment of its path starts with '.'.
pub(crate) fn is_hidden(path: &str) -> bool {
    path.starts_with('.') || path.contains("/.")
}

/// A file inside a top-level plugin folder (`Plugins/`, `Wtyczki/`, `Erweiterungen/`,
/// case-insensitive). Mirrors `brulion_wasm_plugins::is_wasm_plugin_folder`, which
/// `brulion-notebook` does not depend on.
fn is_plugin_folder(path: &str) -> bool {
    let norm = paths::normalize(path);
    let Some((first, rest)) = norm.split_once('/') else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    let folded = brulion_text::fold_key(first);
    matches!(folded.as_str(), "plugins" | "wtyczki" | "erweiterungen")
}

/// A note inside the notebook's templates folder or a folder "templates", in any letter case.
pub fn is_in_templates_folder(path: &str, config: &VaultConfig) -> bool {
    let configured = paths::normalize(&config.templates_folder);
    (!configured.is_empty() && is_under_folder_ci(path, &configured))
        || is_under_folder_ci(path, "templates")
}

fn is_under_folder_ci(path: &str, folder: &str) -> bool {
    let folder_segs: Vec<&str> = folder.split('/').filter(|s| !s.is_empty()).collect();
    if folder_segs.is_empty() {
        return false;
    }
    let path_segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if path_segs.len() <= folder_segs.len() {
        return false;
    }
    folder_segs
        .iter()
        .zip(path_segs.iter())
        .all(|(a, b)| to_lower(a) == to_lower(b))
}

/// Still to do: to do, in progress or deferred.
fn is_open(status: TaskStatus) -> bool {
    status != TaskStatus::Done && status != TaskStatus::Cancelled
}

/// The notes and attachments no other note refers to, notes first, each sorted by path. A file is
/// referred to by a link, an embed or a `((id))` reference of another note (also a daily note or
/// a template), and a note also by a tag that names it (carried by another note, or in a
/// ```query filter) or a ```query `ref:` / `page:` filter. An attachment is also referred to when
/// its file name (as written or percent-encoded, in any letter case) stands in the text of any
/// note: the index does not read `<img src="…">` or plugins' own syntax, and a file wrongly left
/// out costs less than one wrongly offered. Never listed, as nobody links to them on purpose:
/// daily notes, the templates folder and the journal template, plugin folders (`Plugins/`,
/// `Wtyczki/`, `Erweiterungen/`, any letter case), hidden files and folders (a sync client's
/// `.sync_….db`, `.gitignore`).
pub fn unreferenced_files(index: &VaultIndex, config: &VaultConfig) -> Vec<UnreferencedFile> {
    let referenced = referenced_files(index);
    let journals: HashSet<String> = index
        .journals()
        .iter()
        .map(|j| j.path.to_string())
        .collect();
    let templates = paths::normalize(&config.templates_folder);
    let in_templates = if templates.is_empty() {
        String::new()
    } else {
        format!("{templates}/")
    };
    let settings = config.periodic();
    let journal_template = paths::normalize(&config.journal_template);
    let weekly_template = template_path(Period::Week, &settings);
    let monthly_template = template_path(Period::Month, &settings);
    let left = |path: &str| {
        !referenced.contains(path)
            && !journals.contains(path)
            && path != journal_template
            && path != weekly_template
            && path != monthly_template
            && !is_hidden(path)
            && !is_plugin_folder(path)
            && (in_templates.is_empty() || !path.starts_with(&in_templates))
            // weekly and monthly notes, like the days
            && periodic_note_from_path(path, &settings).is_none()
    };

    let mut out = Vec::new();
    for path in index.paths().iter() {
        // The index holds canvases alongside Markdown notes so their cards are searchable and
        // linked, and Obsidian Excalidraw drawings (`*.excalidraw.md` or notes with the plugin's
        // frontmatter key) are drawings, not notes to offer as orphan pages.
        if !left(path)
            || !paths::is_markdown(path)
            || ends_with_ignoring_case(path, ".excalidraw.md")
            || index
                .content(path)
                .is_some_and(|c| looks_like_excalidraw_markdown(c.as_bytes()))
        {
            continue;
        }
        let tasks = index.tasks_of(path);
        let reminders = index.reminders_of(path);
        out.push(UnreferencedFile {
            path: path.to_string(),
            attachment: false,
            open_tasks: tasks.iter().filter(|t| is_open(t.task.status)).count(),
            // Without the reminders of closed tasks.
            reminders: reminders
                .iter()
                .filter(|r| r.task.as_ref().is_none_or(|t| is_open(t.status)))
                .count(),
        });
    }

    // The index knows standalone Bases, encrypted notes and standalone `.excalidraw` drawings by
    // name among the attachments (so links resolve to them), but they are notebook views/notes/
    // drawings, never attachments to clean up.
    let attachments: Vec<String> = index
        .attachments()
        .iter()
        .filter(|p| {
            left(p)
                && !paths::is_base_path(p)
                && !is_encrypted_note_path(p)
                && !ends_with_ignoring_case(p, ".excalidraw")
        })
        .map(|p| p.to_string())
        .collect();
    let named = attachments_named_in_text(index, &attachments);
    for path in attachments {
        if !named.contains(&path) {
            out.push(UnreferencedFile {
                path,
                attachment: true,
                ..UnreferencedFile::default()
            });
        }
    }
    out
}
