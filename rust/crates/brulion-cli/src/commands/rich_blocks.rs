//! Rich block extraction for `page read --rich-blocks` (and MCP `brulion_page_read` with
//! `richBlocks: true`):
//! - X / Twitter post embeds (`brulion_markdown::parse_x_embed`)
//! - Fenced `calc` blocks & inline `{= expr}` / `` `= expr` `` calculations (`brulion-calc` +
//!   `brulion-dataview` inline fallback)
//! - GFM Markdown tables with spreadsheet formulas (`brulion-calc`)
//! - Resolved block references `((block-id))` & Markdown page transclusions `![[Page]]`
//! - Parsed footnotes (`brulion_markdown::parse_footnotes`)

use std::collections::{BTreeMap, BTreeSet};

use brulion_calc::{
    CalcLocale, PageCalc, TableAlign, evaluate_calc, evaluate_inline, evaluate_table,
    find_calc_blocks, find_tables, parse_table,
};
use brulion_dataview::{
    InlineKind, Options as DataviewOptions, evaluate_inline as evaluate_dataview_inline,
};
use brulion_dates::weekday_of;
use brulion_index::VaultIndex;
use brulion_markdown::{
    BlockKind, LinkKind, MediaEmbedSourceKind, ParsedNote, SocialEmbedRun, SocialEmbedSourceKind,
    XEmbedRun, XEmbedSourceKind, YouTubeEmbedSourceKind, block_id_at_end, find_heading,
    find_inline_expressions, heading_matches, is_media_embed_url, is_social_embed_url,
    is_x_post_url, is_youtube_url, match_property_line, parse_footnotes, parse_media_embed,
    parse_social_embed, parse_x_embed, parse_youtube_embed, standalone_block_id,
};
use brulion_qtjson::{Object, Value};
use brulion_text::split_lines;
use brulion_util::paths;
use brulion_vault::Vault;
use jiff::civil::{DateTime, Weekday};
use jiff::tz::TimeZone;

use crate::commands::common::int;

const MAX_BLOCK_EXCERPT_CHARS: usize = 360;
const MAX_TRANSCLUSION_LINES: usize = 16;
const MAX_TRANSCLUSION_CHARS: usize = 1_600;

#[derive(Debug, Clone)]
struct FenceOpen {
    marker: char,
    length: usize,
}

#[derive(Debug, Clone)]
struct InlineCalcSpan {
    from: usize,
    line: usize,
    token: String,
    expression: String,
}

/// Inputs for computing the `richBlocks` JSON payload of `page read --rich-blocks`.
#[derive(Debug)]
pub(crate) struct RichBlocksRequest<'a> {
    pub page_id: &'a str,
    pub content: &'a str,
    pub note: &'a ParsedNote,
    pub locale: CalcLocale,
    pub now: DateTime,
    pub tz: &'a TimeZone,
}

/// Computes the `richBlocks` JSON object for `page read --rich-blocks`, matching the schema of
/// `brulion-app-shell`'s `PageRichBlocksResult`.
pub(crate) fn compute_rich_blocks_json(
    vault: &mut Vault,
    index: &VaultIndex,
    req: &RichBlocksRequest<'_>,
) -> Object {
    let page_calc = PageCalc::new(req.content, req.locale);
    let week_start =
        weekday_of(i32::from(vault.config().week_starts_on)).unwrap_or(Weekday::Monday);
    let fenced_lines = scan_fenced_lines(req.content);

    let mut o = Object::new();
    o.insert(
        "calcBlocks",
        evaluate_calc_blocks(req.content, &page_calc, req.locale),
    );
    o.insert(
        "inlineCalcs",
        evaluate_inline_calcs(req, &fenced_lines, &page_calc, index, week_start),
    );
    o.insert(
        "tables",
        evaluate_tables(req.content, &page_calc, req.locale),
    );
    o.insert(
        "transclusions",
        resolve_transclusions(vault, index, req.page_id, req.content, req.note),
    );
    o.insert("footnotes", extract_footnotes(req.content));
    o.insert("xEmbeds", evaluate_x_embeds(req.note));
    o.insert("youtubeEmbeds", evaluate_youtube_embeds(req.note));
    o.insert("mediaEmbeds", evaluate_media_embeds(req.note));
    o.insert("socialEmbeds", evaluate_social_embeds(req.note));
    o
}

// ---- Fence & frontmatter scanning ---------------------------------------------------------------

fn is_frontmatter_end(line: &str) -> bool {
    (line.starts_with("---") || line.starts_with("...")) && line[3..].trim().is_empty()
}

fn frontmatter_end_line(lines: &[brulion_text::Line<'_>]) -> usize {
    if lines.first().is_some_and(|l| l.text.trim() == "---")
        && let Some(end) = (1..lines.len()).find(|&i| is_frontmatter_end(lines[i].text))
    {
        return end + 1;
    }
    0
}

fn list_marker_length(s: &str) -> usize {
    let b = s.as_bytes();
    match b.first() {
        None => 0,
        Some(b'-' | b'*' | b'+') => 1,
        Some(_) => {
            let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
            if digits == 0 || digits > 9 || digits >= b.len() {
                return 0;
            }
            if b[digits] == b'.' || b[digits] == b')' {
                digits + 1
            } else {
                0
            }
        }
    }
}

fn skip_spaces(line: &str, i: usize) -> usize {
    i + (line[i..].len() - line[i..].trim_start().len())
}

fn parse_fence_open(line: &str) -> Option<FenceOpen> {
    let mut i = skip_spaces(line, 0);
    let marker = list_marker_length(&line[i..]);
    if marker > 0 && line[i + marker..].starts_with(char::is_whitespace) {
        i = skip_spaces(line, i + marker);
    }
    let fence_char = line[i..].chars().next().filter(|&c| c == '`' || c == '~')?;
    let run = line[i..]
        .bytes()
        .take_while(|&b| b == fence_char as u8)
        .count();
    if run < 3 {
        return None;
    }
    let info = line[i + run..].trim();
    if fence_char == '`' && info.contains('`') {
        return None;
    }
    Some(FenceOpen {
        marker: fence_char,
        length: run,
    })
}

fn is_fence_close(line: &str, open: &FenceOpen) -> bool {
    let t = line.trim();
    t.len() >= open.length && t.len() >= 3 && t.chars().all(|c| c == open.marker)
}

fn scan_fenced_lines(content: &str) -> BTreeSet<usize> {
    let lines = split_lines(content);
    let body_start = frontmatter_end_line(&lines);
    let mut fenced: BTreeSet<usize> = (0..body_start).collect();
    let mut open: Option<FenceOpen> = None;

    for (idx, line) in lines.iter().enumerate().skip(body_start) {
        match &open {
            None => {
                if let Some(fence) = parse_fence_open(line.text) {
                    fenced.insert(idx);
                    open = Some(fence);
                }
            }
            Some(fence) => {
                fenced.insert(idx);
                if is_fence_close(line.text, fence) {
                    open = None;
                }
            }
        }
    }
    fenced
}

// ---- Calc blocks & inline calculations ----------------------------------------------------------

fn evaluate_calc_blocks(content: &str, page_calc: &PageCalc, locale: CalcLocale) -> Vec<Value> {
    let blocks = find_calc_blocks(content);
    let mut out = Vec::with_capacity(blocks.len());
    for (index, block) in blocks.into_iter().enumerate() {
        let mut scope = page_calc.scope_at(Some(block.start_line));
        let evaluated = evaluate_calc(&block.source, &mut scope, locale);
        let mut lines = Vec::new();
        for r in evaluated {
            if r.input.trim().is_empty() {
                continue;
            }
            let mut lo = Object::new();
            lo.insert("line", int(r.line));
            lo.insert("expression", r.input.as_str());
            if !r.label.is_empty() {
                lo.insert("label", r.label.as_str());
            }
            if !r.value.is_empty() {
                lo.insert("result", r.value.as_str());
            }
            if !r.error.is_empty() {
                lo.insert("error", r.error.as_str());
            }
            lines.push(Value::Object(lo));
        }
        let mut bo = Object::new();
        bo.insert("index", int(index));
        bo.insert("startLine", int(block.start_line));
        bo.insert("source", block.source.as_str());
        bo.insert("lines", lines);
        out.push(Value::Object(bo));
    }
    out
}

fn find_brace_inline_calcs(content: &str, fenced_lines: &BTreeSet<usize>) -> Vec<InlineCalcSpan> {
    let mut spans = Vec::new();
    for (line_idx, line) in split_lines(content).iter().enumerate() {
        if fenced_lines.contains(&line_idx) || !line.text.contains("{=") {
            continue;
        }
        let text = line.text;
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'`' {
                let run = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                i += run;
                while i < bytes.len() {
                    if bytes[i] == b'`' {
                        let close_run = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                        i += close_run;
                        if close_run == run {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                continue;
            }
            if bytes[i] == b'{' && bytes.get(i + 1) == Some(&b'=') {
                let start = i;
                let expr_start = i + 2;
                let mut j = expr_start;
                let mut quote: Option<u8> = None;
                let mut depth = 0usize;
                let mut close: Option<usize> = None;
                while j < bytes.len() {
                    let b = bytes[j];
                    if let Some(q) = quote {
                        if b == b'\\' && j + 1 < bytes.len() {
                            j += 2;
                            continue;
                        }
                        if b == q {
                            quote = None;
                        }
                    } else if b == b'"' || b == b'\'' {
                        quote = Some(b);
                    } else if b == b'{' {
                        depth += 1;
                    } else if b == b'}' {
                        if depth == 0 {
                            close = Some(j);
                            break;
                        }
                        depth -= 1;
                    }
                    j += 1;
                }
                if let Some(end) = close {
                    let expr = text[expr_start..end].trim();
                    if !expr.is_empty() {
                        spans.push(InlineCalcSpan {
                            from: line.start + start,
                            line: line_idx,
                            token: text[start..=end].to_owned(),
                            expression: expr.to_owned(),
                        });
                    }
                    i = end + 1;
                    continue;
                }
            }
            i += 1;
        }
    }
    spans
}

fn evaluate_inline_calcs(
    req: &RichBlocksRequest<'_>,
    fenced_lines: &BTreeSet<usize>,
    page_calc: &PageCalc,
    index: &VaultIndex,
    week_start: Weekday,
) -> Vec<Value> {
    let mut spans = find_brace_inline_calcs(req.content, fenced_lines);
    for expr in find_inline_expressions(req.content) {
        if fenced_lines.contains(&expr.line) {
            continue;
        }
        let token = req
            .content
            .get(expr.from..expr.to)
            .map_or_else(|| format!("`= {}`", expr.expression), str::to_owned);
        spans.push(InlineCalcSpan {
            from: expr.from,
            line: expr.line,
            token,
            expression: expr.expression,
        });
    }
    spans.sort_by_key(|s| s.from);

    let dv_opts = DataviewOptions {
        now: req.now,
        week_start,
        current_path: req.page_id.to_owned(),
        time_zone: req.tz.clone(),
        ..DataviewOptions::default()
    };

    spans
        .into_iter()
        .map(|span| {
            let scope = page_calc.scope_at(Some(span.line));
            let res = evaluate_inline(&span.expression, &scope, req.locale);
            let mut o = Object::new();
            o.insert("line", int(span.line));
            o.insert("token", span.token.as_str());
            o.insert("expression", span.expression.as_str());
            if !res.value.is_empty() && res.error.is_empty() {
                o.insert("result", res.value.as_str());
                return Value::Object(o);
            }
            if let Some(dv) = evaluate_dataview_inline(&span.expression, index, &dv_opts)
                && matches!(dv.kind, InlineKind::Value | InlineKind::Null)
            {
                let val = if dv.text.is_empty() {
                    dv.markdown
                } else {
                    dv.text
                };
                o.insert("result", val.as_str());
                return Value::Object(o);
            }
            if !res.value.is_empty() {
                o.insert("result", res.value.as_str());
            }
            if !res.error.is_empty() {
                o.insert("error", res.error.as_str());
            }
            Value::Object(o)
        })
        .collect()
}

// ---- GFM Formula Tables -------------------------------------------------------------------------

fn evaluate_tables(content: &str, page_calc: &PageCalc, locale: CalcLocale) -> Vec<Value> {
    let spans = find_tables(content);
    let mut out = Vec::with_capacity(spans.len());

    for (index, span) in spans.into_iter().enumerate() {
        let Some(raw) = content.get(span.from..span.to) else {
            continue;
        };
        let Some(model) = parse_table(raw) else {
            continue;
        };
        let scope = page_calc.scope_at(Some(span.start_line));
        let eval = evaluate_table(&model, locale, &scope);
        let col_count = model
            .header
            .len()
            .max(model.rows.iter().map(Vec::len).max().unwrap_or(0));

        let mut headers = model.header.clone();
        headers.resize(col_count, String::new());

        let mut rows = Vec::with_capacity(model.rows.len());
        let mut evaluated_cells = Vec::with_capacity(model.rows.len());
        let mut has_formulas = false;

        for (r_idx, row) in model.rows.iter().enumerate() {
            let mut raw_row = Vec::with_capacity(col_count);
            let mut eval_row = Vec::with_capacity(col_count);
            for c_idx in 0..col_count {
                let raw_cell = row.get(c_idx).cloned().unwrap_or_default();
                let evaluated = eval
                    .values
                    .get(r_idx)
                    .and_then(|r| r.get(c_idx))
                    .and_then(Clone::clone);
                let error = eval
                    .errors
                    .get(r_idx)
                    .and_then(|r| r.get(c_idx))
                    .and_then(Clone::clone);
                let mut cell_o = Object::new();
                if let Some(val) = evaluated {
                    has_formulas = true;
                    cell_o.insert("value", val.as_str());
                    cell_o.insert("isFormula", true);
                    if let Some(err) = error {
                        cell_o.insert("error", err.as_str());
                    }
                } else {
                    cell_o.insert("value", raw_cell.as_str());
                    cell_o.insert("isFormula", false);
                }
                raw_row.push(Value::from(raw_cell.as_str()));
                eval_row.push(Value::Object(cell_o));
            }
            rows.push(Value::Array(raw_row));
            evaluated_cells.push(Value::Array(eval_row));
        }

        let alignments: Vec<Value> = (0..col_count)
            .map(|c| {
                let name = match model.aligns.get(c).copied().unwrap_or(TableAlign::None) {
                    TableAlign::Center => "center",
                    TableAlign::Right => "right",
                    TableAlign::Left | TableAlign::None => "left",
                };
                Value::from(name)
            })
            .collect();

        let mut to = Object::new();
        to.insert("index", int(index));
        to.insert("startLine", int(span.start_line));
        to.insert(
            "headers",
            headers
                .iter()
                .map(|h| Value::from(h.as_str()))
                .collect::<Vec<_>>(),
        );
        to.insert("alignments", alignments);
        to.insert("rows", rows);
        to.insert("evaluatedCells", evaluated_cells);
        to.insert("hasFormulas", has_formulas);
        out.push(Value::Object(to));
    }

    out
}

// ---- Transclusions & Block References -----------------------------------------------------------

fn note_display_title(index: &VaultIndex, path: &str) -> String {
    index
        .note(path)
        .map(|n| n.title.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| paths::page_title(path).to_owned())
}

fn truncate_chars_with_ellipsis(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", taken.trim_end())
    } else {
        taken
    }
}

fn clean_excerpt_line(line: &str, strip_ids: bool) -> Option<String> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let trimmed_end = line.trim_end();
    let trimmed = trimmed_end.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !strip_ids {
        return Some(trimmed_end.to_owned());
    }
    if let Some(prop) = match_property_line(trimmed)
        && prop.key.eq_ignore_ascii_case("id")
    {
        return None;
    }
    if !standalone_block_id(trimmed_end).is_empty() {
        return None;
    }
    let cleaned = if let Some(at) = block_id_at_end(trimmed_end) {
        let mut owned = trimmed_end.to_owned();
        owned.replace_range(at.from..at.to, "");
        owned.trim_end().to_owned()
    } else {
        trimmed_end.to_owned()
    };
    if cleaned.trim().is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn parse_atx_heading_line(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    (!title.is_empty()).then_some((hashes, title))
}

fn push_structured_excerpt_line(
    lines: &mut Vec<String>,
    char_count: &mut usize,
    cleaned: String,
) -> bool {
    if lines.len() >= MAX_TRANSCLUSION_LINES {
        return false;
    }
    let line_chars = cleaned.chars().count();
    let sep = usize::from(!lines.is_empty());
    if *char_count + sep + line_chars > MAX_TRANSCLUSION_CHARS {
        let remaining = MAX_TRANSCLUSION_CHARS.saturating_sub(*char_count + sep);
        if (lines.is_empty() && remaining > 0) || remaining >= 24 {
            let cut: String = cleaned.chars().take(remaining).collect();
            let trimmed = cut.trim_end();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_owned());
            }
        }
        return false;
    }
    *char_count += sep + line_chars;
    lines.push(cleaned);
    true
}

fn finish_structured_excerpt(lines: Vec<String>, truncated: bool) -> String {
    let joined = lines.join("\n");
    if truncated && !joined.is_empty() {
        format!("{}…", joined.trim_end())
    } else {
        joined
    }
}

fn block_excerpt(note: &ParsedNote, block_idx: usize) -> String {
    let Some(block) = note.blocks.get(block_idx) else {
        return String::new();
    };
    let strip_ids = block.kind != BlockKind::Code;
    let candidate = block.text.as_str().trim();
    let source = if candidate.is_empty() {
        block.raw.as_str()
    } else {
        candidate
    };
    let mut cleaned_lines = Vec::new();
    for raw_line in source.split('\n') {
        if let Some(cleaned) = clean_excerpt_line(raw_line, strip_ids) {
            cleaned_lines.push(cleaned.trim().to_owned());
        }
    }
    truncate_chars_with_ellipsis(&cleaned_lines.join("\n"), MAX_BLOCK_EXCERPT_CHARS)
}

fn note_excerpt(note: &ParsedNote, heading: &str) -> String {
    let (start_line, end_line_exclusive) = if heading.is_empty() {
        (0usize, usize::MAX)
    } else if let Some(h_idx) = find_heading(&note.headings, heading) {
        let target = &note.headings[h_idx];
        let end = note.headings[h_idx + 1..]
            .iter()
            .find(|h| h.level <= target.level)
            .map_or(usize::MAX, |h| h.line);
        (target.line, end)
    } else {
        (0usize, usize::MAX)
    };

    let mut lines = Vec::new();
    let mut char_count = 0usize;
    let mut truncated = false;

    'blocks: for block in &note.blocks {
        if block.kind == BlockKind::Frontmatter || block.line < start_line {
            continue;
        }
        if block.line >= end_line_exclusive {
            break;
        }
        let raw = block.raw.as_str();
        let source = if raw.trim().is_empty() {
            block.text.as_str()
        } else {
            raw
        };
        let strip_ids = block.kind != BlockKind::Code;
        for raw_line in source.split('\n') {
            let Some(cleaned) = clean_excerpt_line(raw_line, strip_ids) else {
                continue;
            };
            if !push_structured_excerpt_line(&mut lines, &mut char_count, cleaned) {
                truncated = true;
                break 'blocks;
            }
        }
    }

    finish_structured_excerpt(lines, truncated)
}

fn raw_text_excerpt(content: &str, heading: &str) -> String {
    let all_lines = split_lines(content);
    let body_start = frontmatter_end_line(&all_lines);
    let body_lines = &all_lines[body_start..];

    let (slice_start, slice_end) = if heading.is_empty() {
        (0usize, body_lines.len())
    } else {
        let mut fence: Option<FenceOpen> = None;
        let mut start_and_level: Option<(usize, usize)> = None;
        let mut end_idx = body_lines.len();
        for (idx, line) in body_lines.iter().enumerate() {
            if let Some(ref open) = fence {
                if is_fence_close(line.text, open) {
                    fence = None;
                }
                continue;
            }
            if let Some(open) = parse_fence_open(line.text) {
                fence = Some(open);
                continue;
            }
            if let Some((level, title)) = parse_atx_heading_line(line.text) {
                if let Some((_, target_level)) = start_and_level {
                    if level <= target_level {
                        end_idx = idx;
                        break;
                    }
                } else if heading_matches(heading, title) {
                    start_and_level = Some((idx, level));
                }
            }
        }
        match start_and_level {
            Some((start_idx, _)) => (start_idx, end_idx),
            None => (0usize, body_lines.len()),
        }
    };

    let mut lines = Vec::new();
    let mut char_count = 0usize;
    let mut truncated = false;
    let mut fence: Option<FenceOpen> = None;

    for line in &body_lines[slice_start..slice_end] {
        let in_code = if let Some(ref open) = fence {
            if is_fence_close(line.text, open) {
                fence = None;
            }
            true
        } else if let Some(open) = parse_fence_open(line.text) {
            fence = Some(open);
            true
        } else {
            false
        };
        let Some(cleaned) = clean_excerpt_line(line.text, !in_code) else {
            continue;
        };
        if !push_structured_excerpt_line(&mut lines, &mut char_count, cleaned) {
            truncated = true;
            break;
        }
    }

    finish_structured_excerpt(lines, truncated)
}

fn transclusion_object(
    kind: &str,
    token: &str,
    target_page_id: Option<&str>,
    target_title: &str,
    snippet: &str,
    found: bool,
) -> Value {
    let mut o = Object::new();
    o.insert("kind", kind);
    o.insert("token", token);
    if let Some(target_page_id) = target_page_id {
        o.insert("targetPageId", target_page_id);
    }
    o.insert("targetTitle", target_title);
    o.insert("snippet", snippet);
    o.insert("found", found);
    Value::Object(o)
}

fn resolve_transclusions(
    vault: &mut Vault,
    index: &VaultIndex,
    page_id: &str,
    content: &str,
    parsed: &ParsedNote,
) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(&str, String)> = BTreeSet::new();

    for link in &parsed.links {
        match link.kind {
            LinkKind::BlockRef | LinkKind::BlockEmbed => {
                let id = link.block_id.trim();
                if id.is_empty() {
                    continue;
                }
                let token = content.get(link.from..link.to).map_or_else(
                    || {
                        if link.kind == LinkKind::BlockEmbed {
                            format!("!(({id}))")
                        } else {
                            format!("(({id}))")
                        }
                    },
                    str::to_owned,
                );
                if !seen.insert(("block", token.clone())) {
                    continue;
                }
                if let Some(block_ref) = index.block_by_id(id) {
                    let target_path = block_ref.path.to_string();
                    let target_title = note_display_title(index, &target_path);
                    let snippet = index
                        .note(&target_path)
                        .map(|n| block_excerpt(n, block_ref.block))
                        .unwrap_or_default();
                    out.push(transclusion_object(
                        "block",
                        &token,
                        Some(&target_path),
                        &target_title,
                        &snippet,
                        true,
                    ));
                } else {
                    out.push(transclusion_object("block", &token, None, id, "", false));
                }
            }
            LinkKind::Embed => {
                if is_x_post_url(&link.target)
                    || is_youtube_url(&link.target)
                    || is_media_embed_url(&link.target)
                    || is_social_embed_url(&link.target)
                {
                    continue;
                }
                let target_ext = paths::extension(&link.target);
                if !target_ext.is_empty() && paths::is_attachment_extension(&target_ext) {
                    continue;
                }
                let token = content
                    .get(link.from..link.to)
                    .map_or_else(|| format!("![[{}]]", link.target), str::to_owned);
                let kind = if !link.block_id.is_empty() {
                    "block"
                } else {
                    "page"
                };
                let resolved = if link.target.is_empty() {
                    Some(page_id.to_owned())
                } else {
                    index
                        .resolve_link(&link.target, page_id)
                        .map(|p| p.to_string())
                };
                if let Some(target_path) = resolved {
                    if !paths::is_markdown(&target_path) {
                        continue;
                    }
                    if !seen.insert((kind, token.clone())) {
                        continue;
                    }
                    let target_title = if !link.display.is_empty() {
                        link.display.clone()
                    } else {
                        note_display_title(index, &target_path)
                    };
                    if !link.block_id.is_empty() {
                        if let Some(note) = index.note(&target_path)
                            && let Some(&b_idx) = note.block_ids.get(&link.block_id)
                        {
                            out.push(transclusion_object(
                                "block",
                                &token,
                                Some(&target_path),
                                &target_title,
                                &block_excerpt(note, b_idx),
                                true,
                            ));
                        } else {
                            out.push(transclusion_object(
                                "block",
                                &token,
                                Some(&target_path),
                                &target_title,
                                "",
                                false,
                            ));
                        }
                    } else {
                        let snippet = match index.note(&target_path) {
                            Some(note) => note_excerpt(note, &link.heading),
                            None => vault
                                .read_text(&target_path)
                                .map(|raw| raw_text_excerpt(&raw, &link.heading))
                                .unwrap_or_default(),
                        };
                        out.push(transclusion_object(
                            "page",
                            &token,
                            Some(&target_path),
                            &target_title,
                            &snippet,
                            true,
                        ));
                    }
                } else {
                    if !seen.insert((kind, token.clone())) {
                        continue;
                    }
                    let target_title = if !link.display.is_empty() {
                        link.display.clone()
                    } else if !link.target.is_empty() {
                        link.target.clone()
                    } else {
                        link.block_id.clone()
                    };
                    out.push(transclusion_object(
                        kind,
                        &token,
                        None,
                        &target_title,
                        "",
                        false,
                    ));
                }
            }
            _ => {}
        }
    }

    out
}

// ---- Footnotes ----------------------------------------------------------------------------------

fn extract_footnotes(content: &str) -> Vec<Value> {
    let doc = parse_footnotes(content);
    let def_by_id: BTreeMap<&str, (&str, usize)> = doc
        .definitions
        .iter()
        .map(|d| (d.id.as_str(), (d.text.as_str(), d.line)))
        .collect();
    doc.references
        .into_iter()
        .map(|r| {
            let def = def_by_id.get(r.id.as_str()).copied();
            let is_inline = r.inline_text.is_some();
            let text = r
                .inline_text
                .unwrap_or_else(|| def.map(|(t, _)| t.to_owned()).unwrap_or_default());
            let mut o = Object::new();
            o.insert("id", r.id.as_str());
            o.insert("index", int(r.index));
            o.insert("text", text.as_str());
            o.insert("inline", is_inline);
            o.insert("refLine", int(r.line));
            if let Some((_, def_line)) = def {
                o.insert("defLine", int(def_line));
            }
            Value::Object(o)
        })
        .collect()
}

// ---- X / Twitter Post Embeds --------------------------------------------------------------------

/// Extracts X post embeds from `note` using `brulion_markdown::parse_x_embed`, matching
/// `brulion-app-shell/src/rich_blocks.rs::evaluate_x_embeds`.
pub(crate) fn evaluate_x_embeds(note: &ParsedNote) -> Vec<Value> {
    let mut out = Vec::new();
    for block in &note.blocks {
        if !matches!(
            block.kind,
            BlockKind::Html | BlockKind::Paragraph | BlockKind::ListItem
        ) {
            continue;
        }
        let Some(embed) = parse_x_embed(&block.text) else {
            continue;
        };
        let source_kind = match embed.source_kind {
            XEmbedSourceKind::Html => "html",
            XEmbedSourceKind::MarkdownImage => "markdownImage",
        };
        let paragraphs: Vec<Value> = embed
            .paragraphs
            .into_iter()
            .map(|para| {
                let runs: Vec<Value> = para
                    .into_iter()
                    .map(|run| {
                        let mut ro = Object::new();
                        match run {
                            XEmbedRun::Text(text) => {
                                ro.insert("kind", "text");
                                ro.insert("text", text.as_str());
                            }
                            XEmbedRun::Link { label, href } => {
                                ro.insert("kind", "link");
                                ro.insert("label", label.as_str());
                                ro.insert("href", href.as_str());
                            }
                            XEmbedRun::Break => {
                                ro.insert("kind", "break");
                            }
                        }
                        Value::Object(ro)
                    })
                    .collect();
                Value::Array(runs)
            })
            .collect();

        let mut eo = Object::new();
        eo.insert("index", int(out.len()));
        eo.insert("startLine", int(block.line));
        eo.insert("source", block.text.trim());
        eo.insert("sourceKind", source_kind);
        eo.insert("statusId", embed.status_id.as_str());
        eo.insert("url", embed.url.as_str());
        if let Some(v) = &embed.author_name {
            eo.insert("authorName", v.as_str());
        }
        if let Some(v) = &embed.author_handle {
            eo.insert("authorHandle", v.as_str());
        }
        if let Some(v) = &embed.date_label {
            eo.insert("dateLabel", v.as_str());
        }
        if let Some(v) = &embed.lang {
            eo.insert("lang", v.as_str());
        }
        if let Some(v) = &embed.dir {
            eo.insert("dir", v.as_str());
        }
        if let Some(v) = &embed.caption {
            eo.insert("caption", v.as_str());
        }
        if let Some(v) = &embed.theme_hint {
            eo.insert("themeHint", v.as_str());
        }
        if embed.hide_thread {
            eo.insert("hideThread", true);
        }
        if embed.hide_cards {
            eo.insert("hideCards", true);
        }
        if !paragraphs.is_empty() {
            eo.insert("paragraphs", paragraphs);
        }
        out.push(Value::Object(eo));
    }
    out
}

// ---- YouTube Video Embeds -----------------------------------------------------------------------

/// Extracts YouTube video embeds from `note` using `brulion_markdown::parse_youtube_embed`,
/// matching `brulion-app-shell/src/rich_blocks.rs::evaluate_external_embeds`.
pub(crate) fn evaluate_youtube_embeds(note: &ParsedNote) -> Vec<Value> {
    let mut out = Vec::new();
    for block in &note.blocks {
        if !matches!(
            block.kind,
            BlockKind::Html | BlockKind::Paragraph | BlockKind::ListItem
        ) {
            continue;
        }
        let Some(embed) = parse_youtube_embed(&block.text) else {
            continue;
        };
        let source_kind = match embed.source_kind {
            YouTubeEmbedSourceKind::Html => "html",
            YouTubeEmbedSourceKind::MarkdownImage => "markdownImage",
            YouTubeEmbedSourceKind::Macro => "macro",
        };
        let mut eo = Object::new();
        eo.insert("index", int(out.len()));
        eo.insert("startLine", int(block.line));
        eo.insert("source", block.text.trim());
        eo.insert("sourceKind", source_kind);
        eo.insert("videoId", embed.video_id.as_str());
        eo.insert("url", embed.url.as_str());
        eo.insert("embedUrl", embed.embed_url.as_str());
        if let Some(v) = &embed.caption {
            eo.insert("caption", v.as_str());
        }
        if let Some(secs) = embed.start_seconds {
            eo.insert("startSeconds", i64::from(secs));
        }
        if let Some(v) = &embed.playlist_id {
            eo.insert("playlistId", v.as_str());
        }
        if embed.is_shorts {
            eo.insert("isShorts", true);
        }
        out.push(Value::Object(eo));
    }
    out
}

fn evaluate_media_embeds(parsed: &ParsedNote) -> Vec<Value> {
    let mut out = Vec::new();
    for block in &parsed.blocks {
        if !matches!(
            block.kind,
            BlockKind::Html | BlockKind::Paragraph | BlockKind::ListItem
        ) {
            continue;
        }
        let Some(embed) = parse_media_embed(&block.text) else {
            continue;
        };
        let source_kind = match embed.source_kind {
            MediaEmbedSourceKind::Html => "html",
            MediaEmbedSourceKind::MarkdownImage => "markdownImage",
            MediaEmbedSourceKind::Macro => "macro",
        };
        let mut eo = Object::new();
        eo.insert("index", int(out.len()));
        eo.insert("startLine", int(block.line));
        eo.insert("source", block.text.trim());
        eo.insert("sourceKind", source_kind);
        eo.insert("provider", embed.provider.as_str());
        eo.insert("itemId", embed.item_id.as_str());
        eo.insert("resourceKind", embed.resource_kind.as_str());
        eo.insert("url", embed.url.as_str());
        eo.insert("embedUrl", embed.embed_url.as_str());
        if let Some(v) = &embed.caption {
            eo.insert("caption", v.as_str());
        }
        if let Some(secs) = embed.start_seconds {
            eo.insert("startSeconds", i64::from(secs));
        }
        out.push(Value::Object(eo));
    }
    out
}

fn evaluate_social_embeds(parsed: &ParsedNote) -> Vec<Value> {
    let mut out = Vec::new();
    for block in &parsed.blocks {
        if !matches!(
            block.kind,
            BlockKind::Html | BlockKind::Paragraph | BlockKind::ListItem
        ) {
            continue;
        }
        let Some(embed) = parse_social_embed(&block.text) else {
            continue;
        };
        let source_kind = match embed.source_kind {
            SocialEmbedSourceKind::Html => "html",
            SocialEmbedSourceKind::MarkdownImage => "markdownImage",
        };
        let paragraphs: Vec<Value> = embed
            .paragraphs
            .into_iter()
            .map(|para| {
                let runs: Vec<Value> = para
                    .into_iter()
                    .map(|run| {
                        let mut ro = Object::new();
                        match run {
                            SocialEmbedRun::Text(text) => {
                                ro.insert("kind", "text");
                                ro.insert("text", text.as_str());
                            }
                            SocialEmbedRun::Link { label, href } => {
                                ro.insert("kind", "link");
                                ro.insert("label", label.as_str());
                                ro.insert("href", href.as_str());
                            }
                            SocialEmbedRun::Break => {
                                ro.insert("kind", "break");
                            }
                        }
                        Value::Object(ro)
                    })
                    .collect();
                Value::Array(runs)
            })
            .collect();

        let mut eo = Object::new();
        eo.insert("index", int(out.len()));
        eo.insert("startLine", int(block.line));
        eo.insert("source", block.text.trim());
        eo.insert("sourceKind", source_kind);
        eo.insert("provider", embed.provider.as_str());
        eo.insert("itemId", embed.item_id.as_str());
        eo.insert("resourceKind", embed.resource_kind.as_str());
        eo.insert("url", embed.url.as_str());
        eo.insert("embedUrl", embed.embed_url.as_str());
        if let Some(v) = &embed.title {
            eo.insert("title", v.as_str());
        }
        if let Some(v) = &embed.author_name {
            eo.insert("authorName", v.as_str());
        }
        if let Some(v) = &embed.author_handle {
            eo.insert("authorHandle", v.as_str());
        }
        if let Some(v) = &embed.community {
            eo.insert("community", v.as_str());
        }
        if let Some(v) = &embed.date_label {
            eo.insert("dateLabel", v.as_str());
        }
        if let Some(v) = &embed.lang {
            eo.insert("lang", v.as_str());
        }
        if let Some(v) = &embed.dir {
            eo.insert("dir", v.as_str());
        }
        if let Some(v) = &embed.caption {
            eo.insert("caption", v.as_str());
        }
        if !paragraphs.is_empty() {
            eo.insert("paragraphs", paragraphs);
        }
        out.push(Value::Object(eo));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_markdown::parse_note;
    use brulion_notebook::dialect_config;
    use brulion_vault::config::VaultConfig;

    #[test]
    fn extracts_html_and_markdown_x_embeds_with_polish_text() {
        let md = concat!(
            "![Komentarz żółwia](https://x.com/janusz/status/1234567890123456789)\n\n",
            "<blockquote class=\"twitter-tweet\" data-lang=\"pl\">",
            "<p lang=\"pl\" dir=\"ltr\">Zażółć gęślą jaźń!</p>&mdash; Jan (@jan) ",
            "<a href=\"https://twitter.com/jan/status/9876543210987654321\">14 paź 2026</a></blockquote>\n"
        );
        let dialect = dialect_config(&VaultConfig::default());
        let note = parse_note("Test.md", md, &dialect, &TimeZone::UTC);
        let embeds = evaluate_x_embeds(&note);
        assert_eq!(embeds.len(), 2);
        assert_eq!(embeds[0].get("sourceKind").to_qstring(), "markdownImage");
        assert_eq!(
            embeds[0].get("statusId").to_qstring(),
            "1234567890123456789"
        );
        assert_eq!(embeds[0].get("caption").to_qstring(), "Komentarz żółwia");
        assert_eq!(embeds[1].get("sourceKind").to_qstring(), "html");
        assert_eq!(
            embeds[1].get("statusId").to_qstring(),
            "9876543210987654321"
        );
        assert_eq!(embeds[1].get("authorName").to_qstring(), "Jan");
        assert_eq!(embeds[1].get("lang").to_qstring(), "pl");
    }

    #[test]
    fn extracts_media_embeds_for_all_four_providers() {
        let md = concat!(
            "![Wykład — ąćęłńóśźż](https://vimeo.com/76979871#t=1m30s)\n\n",
            "![[https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC|Ulubiony utwór]]\n\n",
            "![Podcast](https://soundcloud.com/janusz-bit/pierwszy-odcinek)\n\n",
            "{{video https://www.loom.com/share/0123456789abcdef0123456789abcdef?t=45}}\n"
        );
        let dialect = dialect_config(&VaultConfig::default());
        let note = parse_note("Media.md", md, &dialect, &TimeZone::UTC);
        let embeds = evaluate_media_embeds(&note);
        assert_eq!(embeds.len(), 4);
        assert_eq!(embeds[0].get("provider").to_qstring(), "vimeo");
        assert_eq!(embeds[0].get("sourceKind").to_qstring(), "markdownImage");
        assert_eq!(embeds[0].get("itemId").to_qstring(), "76979871");
        assert_eq!(embeds[0].get("caption").to_qstring(), "Wykład — ąćęłńóśźż");
        assert_eq!(embeds[0].get("startSeconds").to_int(), 90);
        assert!(embeds[0].get("embedUrl").to_qstring().contains("dnt=1"));

        assert_eq!(embeds[1].get("provider").to_qstring(), "spotify");
        assert_eq!(embeds[1].get("resourceKind").to_qstring(), "track");
        assert_eq!(embeds[1].get("caption").to_qstring(), "Ulubiony utwór");

        assert_eq!(embeds[2].get("provider").to_qstring(), "soundcloud");
        assert_eq!(
            embeds[2].get("itemId").to_qstring(),
            "janusz-bit/pierwszy-odcinek"
        );
        assert!(
            embeds[2]
                .get("embedUrl")
                .to_qstring()
                .contains("auto_play=false")
        );

        assert_eq!(embeds[3].get("provider").to_qstring(), "loom");
        assert_eq!(embeds[3].get("sourceKind").to_qstring(), "macro");
        assert_eq!(embeds[3].get("startSeconds").to_int(), 45);
    }

    #[test]
    fn extracts_social_embeds_for_all_four_providers() {
        let md = concat!(
            "<blockquote class=\"bluesky-embed\" data-bluesky-uri=\"at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l\"><p lang=\"pl\">Cześć — ąćęłńóśźż</p>&mdash; Bluesky (@bsky.app) <a href=\"https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l\">October 17, 2024</a></blockquote>\n",
            "<script async src=\"https://embed.bsky.app/static/embed.js\"></script>\n\n",
            "<blockquote class=\"reddit-embed-bq\"><a href=\"https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/\">Rust 2024</a><br>by <a href=\"https://www.reddit.com/user/janusz\">u/janusz</a> in <a href=\"https://www.reddit.com/r/rust/\">rust</a></blockquote>\n",
            "<script async src=\"https://embed.reddit.com/widgets.js\"></script>\n\n",
            "![[https://codepen.io/janusz/pen/AbCdEf12|Animacja CSS]]\n\n",
            "<iframe src=\"https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/Brulion?node-id=1-2\" title=\"Makieta UI\"></iframe>\n",
        );
        let dialect = dialect_config(&VaultConfig::default());
        let note = parse_note("Social.md", md, &dialect, &TimeZone::UTC);
        let embeds = evaluate_social_embeds(&note);
        assert_eq!(embeds.len(), 4);
        assert_eq!(embeds[0].get("provider").to_qstring(), "bluesky");
        assert_eq!(embeds[0].get("sourceKind").to_qstring(), "html");
        assert_eq!(embeds[0].get("authorName").to_qstring(), "Bluesky");
        assert_eq!(embeds[0].get("authorHandle").to_qstring(), "bsky.app");
        assert!(!embeds[0].get("paragraphs").to_array().is_empty());

        assert_eq!(embeds[1].get("provider").to_qstring(), "reddit");
        assert_eq!(embeds[1].get("community").to_qstring(), "r/rust");
        assert_eq!(embeds[1].get("authorHandle").to_qstring(), "janusz");
        assert_eq!(embeds[1].get("title").to_qstring(), "Rust 2024");

        assert_eq!(embeds[2].get("provider").to_qstring(), "codepen");
        assert_eq!(embeds[2].get("sourceKind").to_qstring(), "markdownImage");
        assert_eq!(embeds[2].get("caption").to_qstring(), "Animacja CSS");
        assert_eq!(
            embeds[2].get("embedUrl").to_qstring(),
            "https://codepen.io/janusz/embed/AbCdEf12?default-tab=result"
        );

        assert_eq!(embeds[3].get("provider").to_qstring(), "figma");
        assert_eq!(embeds[3].get("sourceKind").to_qstring(), "html");
        assert_eq!(embeds[3].get("resourceKind").to_qstring(), "design");
        assert_eq!(embeds[3].get("caption").to_qstring(), "Makieta UI");
        assert_eq!(
            embeds[3].get("embedUrl").to_qstring(),
            "https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?embed-host=share&node-id=1-2"
        );
    }

    #[test]
    fn skips_inline_calcs_inside_code_fences_and_backticks() {
        let md = "Real: {= 3 * 7}\nLiteral: `{= 1 + 1}`\n```md\n{= 2 + 2}\n```\n";
        let fenced = scan_fenced_lines(md);
        let spans = find_brace_inline_calcs(md, &fenced);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].expression, "3 * 7");
    }
}
