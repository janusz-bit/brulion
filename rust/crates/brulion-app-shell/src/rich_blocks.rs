//! Live Rich Note Blocks evaluator shared identically by Desktop, Android, and Rust+WASM:
//! - `calc` fenced blocks & inline `{= expr}` / `` `= expr` `` calculations (`brulion-calc`)
//! - GFM Markdown tables with spreadsheet formulas (`brulion-calc`)
//! - Live Dataview `TABLE` / `LIST` / `TASK` / `CALENDAR` queries (`brulion-dataview`)
//! - Mermaid diagrams rendered to theme-matched SVG (`brulion-diagram`)
//! - Charts rendered to theme-matched SVG (`brulion-chart`)
//! - Block references `((block-id))` & Markdown page transclusions `![[Page]]`

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use brulion_calc::{
    CalcLocale, PageCalc, TableAlign, evaluate_calc, evaluate_inline, evaluate_table,
    find_calc_blocks, find_tables, parse_table,
};
use brulion_chart::{
    LayoutOptions as ChartLayoutOptions, QueryCounts, SourceKind as ChartSourceKind,
    describe_chart, english as chart_english, page_sources, parse_spec, render as render_chart,
    type_name as chart_type_name,
};
use brulion_dataview::{
    InlineKind, Options as DataviewOptions, QueryType as DataviewQueryType,
    evaluate_inline as evaluate_dataview_inline, parse_query as parse_dataview_query,
    run_query as run_dataview_query,
};
use brulion_dates::{iso_date, weekday_of};
use brulion_diagram::svg::{SvgOptions as DiagramSvgOptions, to_svg as diagram_to_svg};
use brulion_diagram::{
    Error as DiagramError, ErrorCode as DiagramErrorCode, Palette as DiagramPalette,
    ThemeColors as DiagramThemeColors, approximate_metrics, render_extended as render_diagram,
    themed_palette,
};
use brulion_index::VaultIndex;
use brulion_index::query::{
    DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT, QueryItem as IndexQueryItem,
    QueryOptions as IndexQueryOptions, QueryType as IndexQueryType, QueryView as IndexQueryView,
    parse_query as parse_index_query,
};
use brulion_index::run_query as run_index_query;
use brulion_markdown::{
    BlockKind, LinkKind, MediaEmbedProvider, MediaEmbedSourceKind, ParsedNote, SocialEmbedProvider,
    SocialEmbedRun, SocialEmbedSourceKind, TaskStatus, XEmbedRun, XEmbedSourceKind,
    YouTubeEmbedSourceKind, block_id_at_end, find_heading, find_inline_expressions,
    heading_matches, is_media_embed_url, is_social_embed_url, is_x_post_url, is_youtube_url,
    match_property_line, parse_footnotes, parse_media_embed, parse_note, parse_social_embed,
    parse_x_embed, parse_youtube_embed, standalone_block_id,
};
use brulion_notebook::dialect_config;
use brulion_text::split_lines;
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::Vault;
use brulion_views::{ViewOptions, build_query_view};
use jiff::civil::{DateTime, Weekday};
use jiff::tz::TimeZone;

use crate::obsidian_features::evaluate_base_yaml;
use crate::protocol::{
    AccentName, PageFootnoteDto, PageRichBlocksResult, RichBaseBlock, RichCalcBlock, RichCalcLine,
    RichCellValue, RichChartBlock, RichDataviewBlock, RichDataviewItem, RichDataviewKind,
    RichDiagramBlock, RichExtensionViewBlock, RichInlineCalc, RichMediaEmbedBlock,
    RichMediaEmbedProvider, RichMediaEmbedSourceKind, RichSocialEmbedBlock,
    RichSocialEmbedProvider, RichSocialEmbedRun, RichSocialEmbedSourceKind, RichTableBlock,
    RichTableCell, RichTransclusion, RichTransclusionKind, RichXEmbedBlock, RichXEmbedRun,
    RichXEmbedSourceKind, RichYouTubeEmbedBlock, RichYouTubeEmbedSourceKind, UiLanguage,
};
use crate::theme::compute_css_variables;

const MAX_BLOCK_EXCERPT_CHARS: usize = 360;
const MAX_TRANSCLUSION_LINES: usize = 16;
const MAX_TRANSCLUSION_CHARS: usize = 1_600;

/// Theme, locale, and wall-clock context needed to evaluate a page's rich blocks.
#[derive(Debug, Clone)]
pub(crate) struct RichBlocksContext {
    pub now: DateTime,
    pub tz: TimeZone,
    pub language: UiLanguage,
    pub dark: bool,
    pub new_look: bool,
    pub accent: AccentName,
}

#[derive(Debug, Clone)]
struct FencedBlock {
    lang: String,
    start_line: usize,
    source: String,
}

#[derive(Debug, Clone)]
struct FenceOpen {
    marker: char,
    length: usize,
    indent: usize,
    lang: String,
}

#[derive(Debug, Clone)]
struct InlineCalcSpan {
    from: usize,
    line: usize,
    token: String,
    expression: String,
}

struct RichEnv<'a> {
    index: &'a VaultIndex,
    page_id: &'a str,
    ctx: &'a RichBlocksContext,
    week_start: Weekday,
    palette: &'a DiagramPalette,
}

/// Evaluate every rich block on a page (calc, inline `{=}` / `` `=` ``, formula tables,
/// dataview queries, Mermaid diagrams, charts, block refs, page transclusions, and X embeds).
pub(crate) fn compute_page_rich_blocks(
    vault: &mut Vault,
    index: &VaultIndex,
    page_id: &str,
    content: &str,
    ctx: &RichBlocksContext,
) -> PageRichBlocksResult {
    let locale = ctx.language.to_dates_locale();
    let page_calc = PageCalc::new(content, locale);
    let week_start =
        weekday_of(i32::from(vault.config().week_starts_on)).unwrap_or(Weekday::Monday);
    let palette = build_diagram_palette(ctx);
    let (fenced_blocks, fenced_lines) = scan_fenced_blocks(content);
    let env = RichEnv {
        index,
        page_id,
        ctx,
        week_start,
        palette: &palette,
    };

    let calc_blocks = evaluate_calc_blocks(content, &page_calc, locale);
    let inline_calcs = evaluate_inline_calcs(content, &fenced_lines, &page_calc, locale, &env);
    let tables = evaluate_tables(content, &page_calc, locale);
    let dataviews = evaluate_dataviews(&fenced_blocks, &env);
    let diagrams = evaluate_diagrams(&fenced_blocks, env.palette);
    let charts = evaluate_charts(&fenced_blocks, content, &env);
    let transclusions = resolve_transclusions(vault, index, page_id, content, &ctx.tz);
    let bases = evaluate_base_blocks(vault, &fenced_blocks, content, &env);
    let extension_views = evaluate_extension_view_blocks(&fenced_blocks);
    let footnotes = extract_page_footnotes(content);
    let (x_embeds, youtube_embeds, media_embeds, social_embeds) =
        evaluate_external_embeds(vault, page_id, content, &ctx.tz);

    PageRichBlocksResult {
        page_id: page_id.to_owned(),
        calc_blocks,
        inline_calcs,
        tables,
        dataviews,
        diagrams,
        charts,
        transclusions,
        bases,
        extension_views,
        footnotes,
        x_embeds,
        youtube_embeds,
        media_embeds,
        social_embeds,
    }
}

// ---- Theme palette for SVG diagrams & charts ----------------------------------------------------

fn build_diagram_palette(ctx: &RichBlocksContext) -> DiagramPalette {
    let vars = compute_css_variables(ctx.dark, ctx.new_look, ctx.accent);
    let get = |key: &str| vars.get(key).cloned().unwrap_or_default();
    let theme = DiagramThemeColors {
        background: get("--brulion-bg-sunken"),
        text: get("--brulion-fg"),
        muted_text: get("--brulion-fg-muted"),
        border: get("--brulion-border-strong"),
        accent: get("--brulion-accent"),
        dark: ctx.dark,
    };
    themed_palette(&theme)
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

fn leading_ws_len(line: &str) -> usize {
    line.bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count()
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
    let word = info.split(char::is_whitespace).next().unwrap_or("");
    Some(FenceOpen {
        marker: fence_char,
        length: run,
        indent: i,
        lang: to_lower(word),
    })
}

fn is_fence_close(line: &str, open: &FenceOpen) -> bool {
    let t = line.trim();
    t.len() >= open.length && t.len() >= 3 && t.chars().all(|c| c == open.marker)
}

fn scan_fenced_blocks(content: &str) -> (Vec<FencedBlock>, HashSet<usize>) {
    let lines = split_lines(content);
    let body_start = frontmatter_end_line(&lines);
    let mut fenced_lines: HashSet<usize> = (0..body_start).collect();
    let mut blocks = Vec::new();
    let mut open: Option<(FenceOpen, usize, Vec<String>)> = None;

    for (idx, line) in lines.iter().enumerate().skip(body_start) {
        match &mut open {
            None => {
                if let Some(fence) = parse_fence_open(line.text) {
                    fenced_lines.insert(idx);
                    open = Some((fence, idx, Vec::new()));
                }
            }
            Some((fence, start, body)) => {
                fenced_lines.insert(idx);
                if is_fence_close(line.text, fence) {
                    let lang = fence.lang.clone();
                    let start_line = *start;
                    let source = body.join("\n");
                    blocks.push(FencedBlock {
                        lang,
                        start_line,
                        source,
                    });
                    open = None;
                } else {
                    let cut = fence.indent.min(leading_ws_len(line.text));
                    body.push(line.text[cut..].to_owned());
                }
            }
        }
    }

    if let Some((fence, start_line, body)) = open {
        blocks.push(FencedBlock {
            lang: fence.lang,
            start_line,
            source: body.join("\n"),
        });
    }

    (blocks, fenced_lines)
}

// ---- Calc blocks & Inline calculations ----------------------------------------------------------

fn evaluate_calc_blocks(
    content: &str,
    page_calc: &PageCalc,
    locale: CalcLocale,
) -> Vec<RichCalcBlock> {
    let blocks = find_calc_blocks(content);
    let mut out = Vec::with_capacity(blocks.len());
    for (index, block) in blocks.into_iter().enumerate() {
        let mut scope = page_calc.scope_at(Some(block.start_line));
        let evaluated = evaluate_calc(&block.source, &mut scope, locale);
        let lines = evaluated
            .into_iter()
            .filter(|r| !r.input.trim().is_empty())
            .map(|r| RichCalcLine {
                line: r.line,
                expression: r.input,
                label: (!r.label.is_empty()).then_some(r.label),
                result: (!r.value.is_empty()).then_some(r.value),
                error: (!r.error.is_empty()).then_some(r.error),
            })
            .collect();
        out.push(RichCalcBlock {
            index,
            start_line: block.start_line,
            source: block.source,
            lines,
        });
    }
    out
}

fn find_brace_inline_calcs(content: &str, fenced_lines: &HashSet<usize>) -> Vec<InlineCalcSpan> {
    let mut spans = Vec::new();
    for (line_idx, line) in split_lines(content).iter().enumerate() {
        if fenced_lines.contains(&line_idx) || !line.text.contains("{=") {
            continue;
        }
        let text = line.text;
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            // Skip inline code spans so `{= ...}` inside backticks is left literal.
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
    content: &str,
    fenced_lines: &HashSet<usize>,
    page_calc: &PageCalc,
    locale: CalcLocale,
    env: &RichEnv<'_>,
) -> Vec<RichInlineCalc> {
    let mut spans = find_brace_inline_calcs(content, fenced_lines);

    for expr in find_inline_expressions(content) {
        if fenced_lines.contains(&expr.line) {
            continue;
        }
        let token = content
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
        now: env.ctx.now,
        week_start: env.week_start,
        current_path: env.page_id.to_owned(),
        time_zone: env.ctx.tz.clone(),
        ..DataviewOptions::default()
    };

    spans
        .into_iter()
        .map(|span| {
            let scope = page_calc.scope_at(Some(span.line));
            let res = evaluate_inline(&span.expression, &scope, locale);
            if !res.value.is_empty() && res.error.is_empty() {
                return RichInlineCalc {
                    line: span.line,
                    token: span.token,
                    expression: span.expression,
                    result: Some(res.value),
                    error: None,
                };
            }
            // Fallback to Obsidian Dataview inline expression (`= this.file.name`, `= this.prop`, etc.)
            if let Some(dv) = evaluate_dataview_inline(&span.expression, env.index, &dv_opts) {
                match dv.kind {
                    InlineKind::Value | InlineKind::Null => {
                        return RichInlineCalc {
                            line: span.line,
                            token: span.token,
                            expression: span.expression,
                            result: Some(if dv.text.is_empty() {
                                dv.markdown
                            } else {
                                dv.text
                            }),
                            error: None,
                        };
                    }
                    InlineKind::Error => {}
                }
            }
            RichInlineCalc {
                line: span.line,
                token: span.token,
                expression: span.expression,
                result: (!res.value.is_empty()).then_some(res.value),
                error: (!res.error.is_empty()).then_some(res.error),
            }
        })
        .collect()
}

/// Parse a ```` ```view ```` fenced block (`<extension>/<view>` on first non-empty line,
/// followed by `key: value` params). Preserves UTF-8 / Polish diacritics.
pub(crate) fn parse_extension_view_block(
    source: &str,
) -> (
    String,
    String,
    std::collections::BTreeMap<String, String>,
    Option<String>,
) {
    let mut params = std::collections::BTreeMap::new();
    let mut lines = source.lines().map(str::trim).filter(|l| !l.is_empty());
    let Some(header) = lines.next() else {
        return (
            String::new(),
            String::new(),
            params,
            Some("Missing extension/view header.".to_string()),
        );
    };
    let Some((raw_ext, raw_view)) = header.split_once('/') else {
        return (
            header.to_string(),
            String::new(),
            params,
            Some("Expected <extension>/<view> on the first line.".to_string()),
        );
    };
    let ext_id = raw_ext.trim().to_string();
    let view_id = raw_view.trim().to_string();
    if ext_id.is_empty() || view_id.is_empty() {
        return (
            ext_id,
            view_id,
            params,
            Some("Expected <extension>/<view> on the first line.".to_string()),
        );
    }
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            if !key.is_empty() {
                params.insert(key.to_string(), v.trim().to_string());
            }
        }
    }
    (ext_id, view_id, params, None)
}

fn evaluate_extension_view_blocks(fenced_blocks: &[FencedBlock]) -> Vec<RichExtensionViewBlock> {
    let mut out = Vec::new();
    for block in fenced_blocks {
        if block.lang != "view" {
            continue;
        }
        let (extension_id, view_id, params, error) = parse_extension_view_block(&block.source);
        out.push(RichExtensionViewBlock {
            index: out.len(),
            start_line: block.start_line,
            source: block.source.clone(),
            extension_id,
            view_id,
            params,
            error,
        });
    }
    out
}

fn evaluate_base_blocks(
    vault: &mut Vault,
    fenced_blocks: &[FencedBlock],
    content: &str,
    env: &RichEnv<'_>,
) -> Vec<RichBaseBlock> {
    let new_pages_folder = vault.config().new_pages_folder.clone();
    let mut out = Vec::new();

    for block in fenced_blocks {
        if block.lang != "base" {
            continue;
        }
        let idx = out.len();
        out.push(evaluate_base_yaml(
            env.index,
            &block.source,
            "Base",
            None,
            idx,
            block.start_line,
            None,
            None,
            env.page_id,
            env.ctx.now,
            env.ctx.tz.clone(),
            env.week_start,
            &new_pages_folder,
            None,
        ));
    }

    // Also evaluate embedded `![[Something.base]]` or `![[Something.base#View]]`
    for (line_idx, line) in split_lines(content).iter().enumerate() {
        let mut rest = line.text;
        while let Some(pos) = rest.find("![[") {
            let after = &rest[pos + 3..];
            let Some(end) = after.find("]]") else {
                break;
            };
            let inner = &after[..end];
            rest = &after[end + 2..];
            let target_part = inner.split('|').next().unwrap_or("").trim();
            let (raw_file, view_name) = match target_part.split_once('#') {
                Some((f, v)) => (f.trim(), Some(v.trim())),
                None => (target_part, None),
            };
            if !raw_file.to_ascii_lowercase().ends_with(".base") {
                continue;
            }
            let norm = paths::normalize(raw_file);
            let found_path = if vault.exists(&norm) {
                Some(norm)
            } else {
                vault
                    .files()
                    .into_iter()
                    .find(|f| {
                        paths::basename(&f.path).eq_ignore_ascii_case(paths::basename(raw_file))
                    })
                    .map(|f| f.path)
            };
            if let Some(base_path) = found_path
                && let Some(yaml) = vault.read_text(&base_path)
            {
                let idx = out.len();
                let title = paths::basename(&base_path)
                    .trim_end_matches(".base")
                    .to_string();
                out.push(evaluate_base_yaml(
                    env.index,
                    &yaml,
                    &title,
                    Some(base_path),
                    idx,
                    line_idx,
                    view_name,
                    None,
                    env.page_id,
                    env.ctx.now,
                    env.ctx.tz.clone(),
                    env.week_start,
                    &new_pages_folder,
                    None,
                ));
            }
        }
    }

    out
}

fn extract_page_footnotes(content: &str) -> Vec<PageFootnoteDto> {
    let doc = parse_footnotes(content);
    let def_by_id: HashMap<&str, (&str, usize)> = doc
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
                .unwrap_or_else(|| def.map(|(t, _)| t.to_string()).unwrap_or_default());
            PageFootnoteDto {
                id: r.id,
                index: r.index,
                text,
                inline: is_inline,
                ref_line: r.line,
                def_line: def.map(|(_, l)| l),
            }
        })
        .collect()
}

// ---- GFM Formula Tables -------------------------------------------------------------------------

fn evaluate_tables(content: &str, page_calc: &PageCalc, locale: CalcLocale) -> Vec<RichTableBlock> {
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
                if let Some(val) = evaluated {
                    has_formulas = true;
                    eval_row.push(RichTableCell {
                        value: val,
                        is_formula: true,
                        error,
                    });
                } else {
                    eval_row.push(RichTableCell {
                        value: raw_cell.clone(),
                        is_formula: false,
                        error: None,
                    });
                }
                raw_row.push(raw_cell);
            }
            rows.push(raw_row);
            evaluated_cells.push(eval_row);
        }

        let alignments: Vec<String> = (0..col_count)
            .map(|c| {
                match model.aligns.get(c).copied().unwrap_or(TableAlign::None) {
                    TableAlign::Center => "center",
                    TableAlign::Right => "right",
                    TableAlign::Left | TableAlign::None => "left",
                }
                .to_owned()
            })
            .collect();

        out.push(RichTableBlock {
            index,
            start_line: span.start_line,
            headers,
            alignments,
            rows,
            evaluated_cells,
            has_formulas,
        });
    }

    out
}

// ---- Dataview & Native Brulion Queries ----------------------------------------------------------

fn query_item_to_dataview_item(
    kind: IndexQueryType,
    item: &IndexQueryItem,
    group_label: Option<String>,
    index: &VaultIndex,
) -> RichDataviewItem {
    let item_page_id =
        (!item.path.is_empty() && index.note(&item.path).is_some()).then(|| item.path.to_string());
    let page_title = note_display_title(index, &item.path);

    let block_text = || {
        item.block
            .and_then(|b_idx| index.note(&item.path).map(|n| block_excerpt(n, b_idx)))
            .filter(|t| !t.is_empty())
    };

    match kind {
        IndexQueryType::Tasks => {
            let (text, done, date) = match &item.task {
                Some(task) => {
                    let trimmed = task.text.trim();
                    let text = if !trimmed.is_empty() {
                        trimmed.to_owned()
                    } else {
                        block_text().unwrap_or_else(|| page_title.clone())
                    };
                    let done = matches!(task.status, TaskStatus::Done | TaskStatus::Cancelled);
                    let date = task.due.or(task.scheduled).map(|d| iso_date(d.date));
                    (text, Some(done), date)
                }
                None => (
                    block_text().unwrap_or_else(|| page_title.clone()),
                    Some(false),
                    None,
                ),
            };
            let resolved_group =
                group_label.or_else(|| (!page_title.is_empty()).then_some(page_title));
            RichDataviewItem {
                text,
                page_id: item_page_id,
                group_label: resolved_group,
                date,
                done,
            }
        }
        IndexQueryType::Pages => {
            let date = index
                .note(&item.path)
                .and_then(|n| n.journal_date)
                .map(iso_date);
            RichDataviewItem {
                text: page_title,
                page_id: item_page_id,
                group_label,
                date,
                done: None,
            }
        }
        IndexQueryType::Reminders => {
            let (text, date) = match &item.reminder {
                Some(rem) => {
                    let trimmed = rem.text.trim();
                    let text = if !trimmed.is_empty() {
                        trimmed.to_owned()
                    } else {
                        block_text().unwrap_or_else(|| page_title.clone())
                    };
                    let date = match rem.at.time {
                        Some(time) => format!(
                            "{} {:02}:{:02}",
                            iso_date(rem.at.date),
                            time.hour(),
                            time.minute()
                        ),
                        None => iso_date(rem.at.date),
                    };
                    (text, Some(date))
                }
                None => (block_text().unwrap_or_else(|| page_title.clone()), None),
            };
            let resolved_group =
                group_label.or_else(|| (!page_title.is_empty()).then_some(page_title));
            RichDataviewItem {
                text,
                page_id: item_page_id,
                group_label: resolved_group,
                date,
                done: None,
            }
        }
        IndexQueryType::Blocks => {
            let text = block_text().unwrap_or_else(|| page_title.clone());
            let resolved_group =
                group_label.or_else(|| (!page_title.is_empty()).then_some(page_title));
            RichDataviewItem {
                text,
                page_id: item_page_id,
                group_label: resolved_group,
                date: None,
                done: None,
            }
        }
    }
}

fn evaluate_query_block(
    dv_idx: usize,
    block: &FencedBlock,
    env: &RichEnv<'_>,
) -> RichDataviewBlock {
    let index = env.index;
    let page_id = env.page_id;
    let query = match parse_index_query(&block.source) {
        Ok(q) => q,
        Err(msg) => {
            return RichDataviewBlock {
                index: dv_idx,
                start_line: block.start_line,
                source: block.source.clone(),
                kind: RichDataviewKind::Error,
                columns: Vec::new(),
                rows: Vec::new(),
                items: Vec::new(),
                total: 0,
                error: Some(msg.english()),
            };
        }
    };

    let options = IndexQueryOptions {
        current_path: page_id.to_owned(),
        now: Some(env.ctx.now.time()),
        default_limit: if query.view == IndexQueryView::Calendar {
            MAX_QUERY_LIMIT
        } else {
            DEFAULT_QUERY_LIMIT
        },
    };
    let result = run_index_query(&query, index, env.ctx.now.date(), env.week_start, &options);

    if matches!(query.view, IndexQueryView::Table | IndexQueryView::Calendar) {
        let view_options = ViewOptions {
            today: env.ctx.now.date(),
            now: Some(env.ctx.now),
            week_start: env.week_start,
            current_path: page_id.to_owned(),
            time_zone: env.ctx.tz.clone(),
            ..ViewOptions::default()
        };
        match build_query_view(&query, &result, index, &view_options) {
            Ok(view) if query.view == IndexQueryView::Table => {
                let columns = view.columns.iter().map(|c| c.label.clone()).collect();
                let rows = view
                    .rows
                    .iter()
                    .map(|row| {
                        row.cells
                            .iter()
                            .enumerate()
                            .map(|(col_idx, cell)| {
                                let raw = if cell.markdown.is_empty() {
                                    cell.text.as_str()
                                } else {
                                    cell.markdown.as_str()
                                };
                                cell_value_from_markdown(
                                    raw,
                                    &row.path,
                                    col_idx == 0,
                                    index,
                                    page_id,
                                )
                            })
                            .collect()
                    })
                    .collect();
                return RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::Table,
                    columns,
                    rows,
                    items: Vec::new(),
                    total: view.total,
                    error: None,
                };
            }
            Ok(view) => {
                let items = view
                    .rows
                    .iter()
                    .map(|row| {
                        let item_page_id = (!row.path.is_empty()
                            && index.note(&row.path).is_some())
                        .then(|| row.path.clone());
                        let text = row
                            .task
                            .as_ref()
                            .map(|t| t.text.trim().to_owned())
                            .filter(|t| !t.is_empty())
                            .or_else(|| {
                                row.cells
                                    .first()
                                    .map(|c| c.text.trim().to_owned())
                                    .filter(|t| !t.is_empty())
                            })
                            .unwrap_or_else(|| row.title.clone());
                        RichDataviewItem {
                            text,
                            page_id: item_page_id,
                            group_label: None,
                            date: row.date.map(iso_date),
                            done: row.task.as_ref().map(|t| {
                                matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled)
                            }),
                        }
                    })
                    .collect();
                return RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::Calendar,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    items,
                    total: view.total,
                    error: None,
                };
            }
            Err(msg) => {
                return RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::Error,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    items: Vec::new(),
                    total: 0,
                    error: Some(msg),
                };
            }
        }
    }

    let mut items = Vec::new();
    if !result.groups.is_empty() {
        for group in &result.groups {
            let label = group
                .label_tr
                .as_ref()
                .map_or_else(|| group.label.clone(), brulion_index::Tr::english);
            let group_label = (!label.is_empty()).then_some(label);
            for item in &group.items {
                items.push(query_item_to_dataview_item(
                    result.kind,
                    item,
                    group_label.clone(),
                    index,
                ));
            }
        }
    } else {
        for item in &result.items {
            items.push(query_item_to_dataview_item(result.kind, item, None, index));
        }
    }

    let kind = match result.kind {
        IndexQueryType::Tasks => RichDataviewKind::Task,
        IndexQueryType::Pages | IndexQueryType::Blocks | IndexQueryType::Reminders => {
            RichDataviewKind::List
        }
    };

    RichDataviewBlock {
        index: dv_idx,
        start_line: block.start_line,
        source: block.source.clone(),
        kind,
        columns: Vec::new(),
        rows: Vec::new(),
        items,
        total: result.total,
        error: None,
    }
}

fn note_display_title(index: &VaultIndex, path: &str) -> String {
    index
        .note(path)
        .map(|n| n.title.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| paths::page_title(path).to_owned())
}

fn parse_wikilink_token(
    raw_inner: &str,
    index: &VaultIndex,
    current_page: &str,
) -> (String, Option<String>) {
    let (target_part, display_opt) = match raw_inner.split_once('|') {
        Some((t, d)) => (t.trim(), Some(d.trim())),
        None => (raw_inner.trim(), None),
    };
    let page_part = target_part.split('#').next().unwrap_or("").trim();
    let page_id = if page_part.is_empty() {
        None
    } else {
        index
            .resolve_link(page_part, current_page)
            .map(|p| p.to_string())
    };
    let text = match display_opt {
        Some(d) if !d.is_empty() => d.to_owned(),
        _ => page_id.as_deref().map_or_else(
            || target_part.to_owned(),
            |pid| note_display_title(index, pid),
        ),
    };
    (text, page_id)
}

fn cell_value_from_markdown(
    cell: &str,
    row_path: &str,
    fallback_to_row_path: bool,
    index: &VaultIndex,
    current_page: &str,
) -> RichCellValue {
    let trimmed = cell.trim();
    if trimmed.starts_with("[[")
        && trimmed.ends_with("]]")
        && trimmed.len() >= 4
        && !trimmed[2..trimmed.len() - 2].contains("[[")
    {
        let (text, resolved) =
            parse_wikilink_token(&trimmed[2..trimmed.len() - 2], index, current_page);
        let page_id = resolved.or_else(|| {
            (fallback_to_row_path && !row_path.is_empty() && index.note(row_path).is_some())
                .then(|| row_path.to_owned())
        });
        return RichCellValue { text, page_id };
    }

    // Handle LIST rows rendered by Dataview as `[[Page]]: value`.
    if let Some(after_open) = trimmed.strip_prefix("[[")
        && let Some((inner, rest)) = after_open.split_once("]]:")
    {
        let (label, resolved) = parse_wikilink_token(inner, index, current_page);
        let page_id = resolved.or_else(|| {
            (fallback_to_row_path && !row_path.is_empty() && index.note(row_path).is_some())
                .then(|| row_path.to_owned())
        });
        let rest_trimmed = rest.trim();
        let text = if rest_trimmed.is_empty() {
            label
        } else {
            format!("{label}: {rest_trimmed}")
        };
        return RichCellValue { text, page_id };
    }

    let page_id = (fallback_to_row_path && !row_path.is_empty() && index.note(row_path).is_some())
        .then(|| row_path.to_owned());
    RichCellValue {
        text: trimmed.to_owned(),
        page_id,
    }
}

fn evaluate_dataviews(fenced_blocks: &[FencedBlock], env: &RichEnv<'_>) -> Vec<RichDataviewBlock> {
    let index = env.index;
    let page_id = env.page_id;
    let mut out = Vec::new();
    let options = DataviewOptions {
        current_path: page_id.to_owned(),
        now: env.ctx.now,
        week_start: env.week_start,
        time_zone: env.ctx.tz.clone(),
        ..DataviewOptions::default()
    };

    for (dv_idx, block) in fenced_blocks
        .iter()
        .filter(|b| b.lang == "dataview" || b.lang == "query")
        .enumerate()
    {
        if block.lang == "query" {
            out.push(evaluate_query_block(dv_idx, block, env));
            continue;
        }
        let query = match parse_dataview_query(&block.source) {
            Ok(q) => q,
            Err(msg) => {
                out.push(RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::Error,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    items: Vec::new(),
                    total: 0,
                    error: Some(msg.english()),
                });
                continue;
            }
        };

        let result = match run_dataview_query(&query, index, &options) {
            Ok(r) => r,
            Err(msg) => {
                out.push(RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::Error,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    items: Vec::new(),
                    total: 0,
                    error: Some(msg.english()),
                });
                continue;
            }
        };

        let total = usize::try_from(result.total.max(0)).unwrap_or(0);
        match result.kind {
            DataviewQueryType::Table => {
                let rows = result
                    .rows
                    .iter()
                    .map(|row| {
                        row.cells
                            .iter()
                            .enumerate()
                            .map(|(col_idx, cell)| {
                                cell_value_from_markdown(
                                    cell,
                                    &row.path,
                                    col_idx == 0 && !query.without_id,
                                    index,
                                    page_id,
                                )
                            })
                            .collect()
                    })
                    .collect();
                out.push(RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::Table,
                    columns: result.headers,
                    rows,
                    items: Vec::new(),
                    total,
                    error: None,
                });
            }
            DataviewQueryType::List => {
                let mut items = Vec::new();
                if !result.groups.is_empty() {
                    for group in &result.groups {
                        let group_label = (!group.label.is_empty()).then(|| group.label.clone());
                        for row in &group.rows {
                            let raw = row.cells.first().map_or("", String::as_str);
                            let val = cell_value_from_markdown(
                                raw,
                                &row.path,
                                !query.without_id,
                                index,
                                page_id,
                            );
                            items.push(RichDataviewItem {
                                text: val.text,
                                page_id: val.page_id,
                                group_label: group_label.clone(),
                                date: None,
                                done: None,
                            });
                        }
                    }
                } else {
                    for row in &result.rows {
                        let raw = row.cells.first().map_or("", String::as_str);
                        let val = cell_value_from_markdown(
                            raw,
                            &row.path,
                            !query.without_id,
                            index,
                            page_id,
                        );
                        items.push(RichDataviewItem {
                            text: val.text,
                            page_id: val.page_id,
                            group_label: None,
                            date: None,
                            done: None,
                        });
                    }
                }
                out.push(RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::List,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    items,
                    total,
                    error: None,
                });
            }
            DataviewQueryType::Task => {
                let mut items = Vec::new();
                for group in &result.groups {
                    let group_label = (!group.label.is_empty()).then(|| group.label.clone());
                    for row in &group.rows {
                        let (text, done, date) = match &row.task {
                            Some(task) => (
                                task.text.clone(),
                                Some(matches!(
                                    task.status,
                                    TaskStatus::Done | TaskStatus::Cancelled
                                )),
                                task.due.map(|d| iso_date(d.date)),
                            ),
                            None => (String::new(), Some(false), None),
                        };
                        let item_page_id = (!row.path.is_empty()
                            && index.note(&row.path).is_some())
                        .then(|| row.path.clone());
                        items.push(RichDataviewItem {
                            text,
                            page_id: item_page_id,
                            group_label: group_label.clone(),
                            date,
                            done,
                        });
                    }
                }
                out.push(RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::Task,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    items,
                    total,
                    error: None,
                });
            }
            DataviewQueryType::Calendar => {
                let items = result
                    .rows
                    .iter()
                    .map(|row| {
                        let raw = row.cells.first().map_or("", String::as_str);
                        let val = cell_value_from_markdown(raw, &row.path, true, index, page_id);
                        RichDataviewItem {
                            text: val.text,
                            page_id: val.page_id,
                            group_label: (!result.date_field.is_empty())
                                .then(|| result.date_field.clone()),
                            date: row.date.map(iso_date),
                            done: None,
                        }
                    })
                    .collect();
                out.push(RichDataviewBlock {
                    index: dv_idx,
                    start_line: block.start_line,
                    source: block.source.clone(),
                    kind: RichDataviewKind::Calendar,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    items,
                    total,
                    error: None,
                });
            }
        }
    }

    out
}

// ---- Mermaid Diagrams ---------------------------------------------------------------------------

fn format_diagram_error(err: &DiagramError) -> String {
    let base = match err.code {
        DiagramErrorCode::Empty => "Diagram block is empty.".to_owned(),
        DiagramErrorCode::UnknownType => "Unknown Mermaid diagram type.".to_owned(),
        DiagramErrorCode::Unsupported => {
            if err.detail.is_empty() {
                "Unsupported Mermaid diagram type.".to_owned()
            } else {
                format!("Unsupported Mermaid diagram type: {}", err.detail)
            }
        }
        DiagramErrorCode::Syntax => {
            if err.detail.is_empty() {
                "Mermaid syntax error.".to_owned()
            } else {
                format!("Syntax error near \"{}\".", err.detail)
            }
        }
        DiagramErrorCode::UnterminatedText => "Unterminated quote or bracket.".to_owned(),
        DiagramErrorCode::UnexpectedEnd => "Unexpected 'end' without an open block.".to_owned(),
        DiagramErrorCode::UnclosedBlock => "Unclosed subgraph or sequence block.".to_owned(),
        DiagramErrorCode::InvalidValue => "Pie slice value must be a valid number.".to_owned(),
        DiagramErrorCode::NoData => "Pie chart requires at least one positive value.".to_owned(),
        DiagramErrorCode::TooLarge => "Diagram exceeds safe size limits.".to_owned(),
    };
    if err.line > 0 {
        format!("Line {}: {base}", err.line)
    } else {
        base
    }
}

fn evaluate_diagrams(
    fenced_blocks: &[FencedBlock],
    palette: &DiagramPalette,
) -> Vec<RichDiagramBlock> {
    let mut out = Vec::new();
    let svg_options = DiagramSvgOptions::default();

    for (index, block) in fenced_blocks
        .iter()
        .filter(|b| b.lang == "mermaid")
        .enumerate()
    {
        let rendered = render_diagram(&block.source, &approximate_metrics(14.0));
        if rendered.ok() {
            let svg = diagram_to_svg(&rendered.scene, palette, None, &svg_options);
            out.push(RichDiagramBlock {
                index,
                start_line: block.start_line,
                source: block.source.clone(),
                svg: Some(svg),
                error: None,
            });
        } else {
            let error = rendered.error.as_ref().map(format_diagram_error);
            out.push(RichDiagramBlock {
                index,
                start_line: block.start_line,
                source: block.source.clone(),
                svg: None,
                error,
            });
        }
    }

    out
}

// ---- Charts -------------------------------------------------------------------------------------

fn run_chart_query(
    index: &VaultIndex,
    source: &str,
    page_id: &str,
    now: DateTime,
    week_start: Weekday,
) -> QueryCounts {
    let mut out = QueryCounts::default();
    let query = match parse_index_query(source) {
        Ok(q) => q,
        Err(err) => {
            out.error = err.english();
            return out;
        }
    };
    let options = IndexQueryOptions {
        current_path: page_id.to_owned(),
        now: Some(now.time()),
        default_limit: MAX_QUERY_LIMIT,
    };
    let result = run_index_query(&query, index, now.date(), week_start, &options);
    if !result.groups.is_empty() {
        for group in &result.groups {
            let label = group
                .label_tr
                .as_ref()
                .map_or_else(|| group.label.clone(), brulion_index::Tr::english);
            out.groups.push((label, group.items.len() as f64));
        }
        return out;
    }
    let mut by_title: HashMap<String, usize> = HashMap::new();
    for item in &result.items {
        let title = note_display_title(index, &item.path);
        match by_title.entry(title) {
            Entry::Vacant(slot) => {
                let idx = out.groups.len();
                out.groups.push((slot.key().clone(), 1.0));
                slot.insert(idx);
            }
            Entry::Occupied(slot) => {
                out.groups[*slot.get()].1 += 1.0;
            }
        }
    }
    out
}

fn evaluate_charts(
    fenced_blocks: &[FencedBlock],
    content: &str,
    env: &RichEnv<'_>,
) -> Vec<RichChartBlock> {
    let locale = env.ctx.language.to_dates_locale();
    let mut out = Vec::new();

    for (chart_idx, block) in fenced_blocks
        .iter()
        .filter(|b| b.lang == "chart")
        .enumerate()
    {
        let mut sources = page_sources(content, block.start_line, locale);
        let parsed = parse_spec(&block.source);
        if parsed.error.is_none() && parsed.spec.source == ChartSourceKind::Query {
            let counts = run_chart_query(
                env.index,
                &parsed.spec.query,
                env.page_id,
                env.ctx.now,
                env.week_start,
            );
            sources.run_query = Some(Box::new(move |_| counts.clone()));
        }

        let layout_options = ChartLayoutOptions {
            locale,
            ..ChartLayoutOptions::default()
        };
        let rendered = render_chart(&block.source, &sources, &layout_options);
        if rendered.ok() {
            let fallback_title = chart_type_name(rendered.spec.chart_type, &chart_english);
            let title = if rendered.spec.title.is_empty() {
                fallback_title
            } else {
                rendered.spec.title.clone()
            };
            let description =
                describe_chart(&rendered.spec, &rendered.data, locale, 1000, &chart_english);
            let svg_options = DiagramSvgOptions {
                fallback_title: title.clone(),
                ..DiagramSvgOptions::default()
            };
            let svg = diagram_to_svg(&rendered.scene, env.palette, None, &svg_options);
            out.push(RichChartBlock {
                index: chart_idx,
                start_line: block.start_line,
                source: block.source.clone(),
                title: Some(title),
                description: Some(description),
                svg: Some(svg),
                error: None,
            });
        } else {
            let error = rendered.error.map(|e| e.message(&chart_english));
            out.push(RichChartBlock {
                index: chart_idx,
                start_line: block.start_line,
                source: block.source.clone(),
                title: None,
                description: None,
                svg: None,
                error,
            });
        }
    }

    out
}

// ---- Block references `((block-id))` & Page transclusions `![[Page]]` ---------------------------

fn truncate_chars_with_ellipsis(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", taken.trim_end())
    } else {
        taken
    }
}

/// Cleans one raw Markdown source line for a transclusion snippet:
/// - preserves leading indentation and inline Markdown (`**bold**`, `*italic*`, `` `code` ``,
///   `[[links]]`, `#tags`, checkboxes, headings)
/// - skips blank lines, standalone `^block-id` lines, and `id:: ...` property lines
/// - strips trailing ` ^block-id` markers outside code blocks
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

fn resolve_transclusions(
    vault: &mut Vault,
    index: &VaultIndex,
    page_id: &str,
    content: &str,
    tz: &TimeZone,
) -> Vec<RichTransclusion> {
    let fallback_parsed = if index.note(page_id).is_none() {
        let dialect = dialect_config(vault.config());
        Some(parse_note(page_id, content, &dialect, tz))
    } else {
        None
    };
    let parsed = index.note(page_id).unwrap_or_else(|| {
        fallback_parsed
            .as_ref()
            .expect("fallback parsed note must exist")
    });

    let mut out = Vec::new();
    let mut seen: HashSet<(RichTransclusionKind, String)> = HashSet::new();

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
                if !seen.insert((RichTransclusionKind::Block, token.clone())) {
                    continue;
                }
                if let Some(block_ref) = index.block_by_id(id) {
                    let target_path = block_ref.path.to_string();
                    let target_title = note_display_title(index, &target_path);
                    let snippet = index
                        .note(&target_path)
                        .map(|n| block_excerpt(n, block_ref.block))
                        .unwrap_or_default();
                    out.push(RichTransclusion {
                        kind: RichTransclusionKind::Block,
                        token,
                        target_page_id: Some(target_path),
                        target_title,
                        snippet,
                        found: true,
                    });
                } else {
                    out.push(RichTransclusion {
                        kind: RichTransclusionKind::Block,
                        token,
                        target_page_id: None,
                        target_title: id.to_owned(),
                        snippet: String::new(),
                        found: false,
                    });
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
                    RichTransclusionKind::Block
                } else {
                    RichTransclusionKind::Page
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
                            out.push(RichTransclusion {
                                kind: RichTransclusionKind::Block,
                                token,
                                target_page_id: Some(target_path),
                                target_title,
                                snippet: block_excerpt(note, b_idx),
                                found: true,
                            });
                        } else {
                            out.push(RichTransclusion {
                                kind: RichTransclusionKind::Block,
                                token,
                                target_page_id: Some(target_path),
                                target_title,
                                snippet: String::new(),
                                found: false,
                            });
                        }
                    } else {
                        let snippet = match index.note(&target_path) {
                            Some(note) => note_excerpt(note, &link.heading),
                            None => vault
                                .read_text(&target_path)
                                .map(|raw| raw_text_excerpt(&raw, &link.heading))
                                .unwrap_or_default(),
                        };
                        out.push(RichTransclusion {
                            kind: RichTransclusionKind::Page,
                            token,
                            target_page_id: Some(target_path),
                            target_title,
                            snippet,
                            found: true,
                        });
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
                    out.push(RichTransclusion {
                        kind,
                        token,
                        target_page_id: None,
                        target_title,
                        snippet: String::new(),
                        found: false,
                    });
                }
            }
            _ => {}
        }
    }

    out
}

fn evaluate_external_embeds(
    vault: &Vault,
    page_id: &str,
    content: &str,
    tz: &TimeZone,
) -> (
    Vec<RichXEmbedBlock>,
    Vec<RichYouTubeEmbedBlock>,
    Vec<RichMediaEmbedBlock>,
    Vec<RichSocialEmbedBlock>,
) {
    let dialect = dialect_config(vault.config());
    let parsed = parse_note(page_id, content, &dialect, tz);
    let mut x_out = Vec::new();
    let mut yt_out = Vec::new();
    let mut media_out = Vec::new();
    let mut social_out = Vec::new();
    for block in &parsed.blocks {
        if !matches!(
            block.kind,
            BlockKind::Html | BlockKind::Paragraph | BlockKind::ListItem
        ) {
            continue;
        }
        if let Some(embed) = parse_x_embed(&block.text) {
            let source_kind = match embed.source_kind {
                XEmbedSourceKind::Html => RichXEmbedSourceKind::Html,
                XEmbedSourceKind::MarkdownImage => RichXEmbedSourceKind::MarkdownImage,
            };
            let paragraphs = embed
                .paragraphs
                .into_iter()
                .map(|para| {
                    para.into_iter()
                        .map(|run| match run {
                            XEmbedRun::Text(text) => RichXEmbedRun::Text { text },
                            XEmbedRun::Link { label, href } => RichXEmbedRun::Link { label, href },
                            XEmbedRun::Break => RichXEmbedRun::Break,
                        })
                        .collect()
                })
                .collect();
            x_out.push(RichXEmbedBlock {
                index: x_out.len(),
                start_line: block.line,
                source: block.text.trim().to_owned(),
                source_kind,
                status_id: embed.status_id,
                url: embed.url,
                author_name: embed.author_name,
                author_handle: embed.author_handle,
                date_label: embed.date_label,
                lang: embed.lang,
                dir: embed.dir,
                caption: embed.caption,
                theme_hint: embed.theme_hint,
                hide_thread: embed.hide_thread.then_some(true),
                hide_cards: embed.hide_cards.then_some(true),
                paragraphs,
            });
            continue;
        }
        if let Some(embed) = parse_youtube_embed(&block.text) {
            let source_kind = match embed.source_kind {
                YouTubeEmbedSourceKind::Html => RichYouTubeEmbedSourceKind::Html,
                YouTubeEmbedSourceKind::MarkdownImage => RichYouTubeEmbedSourceKind::MarkdownImage,
                YouTubeEmbedSourceKind::Macro => RichYouTubeEmbedSourceKind::Macro,
            };
            yt_out.push(RichYouTubeEmbedBlock {
                index: yt_out.len(),
                start_line: block.line,
                source: block.text.trim().to_owned(),
                source_kind,
                video_id: embed.video_id,
                url: embed.url,
                embed_url: embed.embed_url,
                caption: embed.caption,
                start_seconds: embed.start_seconds,
                playlist_id: embed.playlist_id,
                is_shorts: embed.is_shorts.then_some(true),
            });
            continue;
        }
        if let Some(embed) = parse_media_embed(&block.text) {
            let source_kind = match embed.source_kind {
                MediaEmbedSourceKind::Html => RichMediaEmbedSourceKind::Html,
                MediaEmbedSourceKind::MarkdownImage => RichMediaEmbedSourceKind::MarkdownImage,
                MediaEmbedSourceKind::Macro => RichMediaEmbedSourceKind::Macro,
            };
            let provider = match embed.provider {
                MediaEmbedProvider::Vimeo => RichMediaEmbedProvider::Vimeo,
                MediaEmbedProvider::Spotify => RichMediaEmbedProvider::Spotify,
                MediaEmbedProvider::SoundCloud => RichMediaEmbedProvider::SoundCloud,
                MediaEmbedProvider::Loom => RichMediaEmbedProvider::Loom,
            };
            media_out.push(RichMediaEmbedBlock {
                index: media_out.len(),
                start_line: block.line,
                source: block.text.trim().to_owned(),
                source_kind,
                provider,
                item_id: embed.item_id,
                resource_kind: embed.resource_kind,
                url: embed.url,
                embed_url: embed.embed_url,
                caption: embed.caption,
                start_seconds: embed.start_seconds,
            });
            continue;
        }
        if let Some(embed) = parse_social_embed(&block.text) {
            let source_kind = match embed.source_kind {
                SocialEmbedSourceKind::Html => RichSocialEmbedSourceKind::Html,
                SocialEmbedSourceKind::MarkdownImage => RichSocialEmbedSourceKind::MarkdownImage,
            };
            let provider = match embed.provider {
                SocialEmbedProvider::Bluesky => RichSocialEmbedProvider::Bluesky,
                SocialEmbedProvider::Reddit => RichSocialEmbedProvider::Reddit,
                SocialEmbedProvider::CodePen => RichSocialEmbedProvider::CodePen,
                SocialEmbedProvider::Figma => RichSocialEmbedProvider::Figma,
            };
            let paragraphs = embed
                .paragraphs
                .into_iter()
                .map(|para| {
                    para.into_iter()
                        .map(|run| match run {
                            SocialEmbedRun::Text(text) => RichSocialEmbedRun::Text { text },
                            SocialEmbedRun::Link { label, href } => {
                                RichSocialEmbedRun::Link { label, href }
                            }
                            SocialEmbedRun::Break => RichSocialEmbedRun::Break,
                        })
                        .collect()
                })
                .collect();
            social_out.push(RichSocialEmbedBlock {
                index: social_out.len(),
                start_line: block.line,
                source: block.text.trim().to_owned(),
                source_kind,
                provider,
                item_id: embed.item_id,
                resource_kind: embed.resource_kind,
                url: embed.url,
                embed_url: embed.embed_url,
                title: embed.title,
                author_name: embed.author_name,
                author_handle: embed.author_handle,
                community: embed.community,
                date_label: embed.date_label,
                lang: embed.lang,
                dir: embed.dir,
                caption: embed.caption,
                paragraphs,
            });
        }
    }
    (x_out, yt_out, media_out, social_out)
}
