//! Full-text search as you type (`searchmodel.h/.cpp`; `VaultIndex::search`: folded words, prefix
//! for the last word, fuzzy, title ×3, aliases ×2) and of the notebook's PDFs and pictures (the
//! host's attachment search: their text layers and OCR, one row per file at its best page), best
//! first — what was typed before typo-tolerant matches, then by score, notes and attachments
//! merged —, with the positions of the matched words for highlighting and simple filters.
//!
//! `scope`: "all" (default) | "pages" (no daily notes) | "journals" (only daily notes) |
//! "attachments" (PDFs and pictures); the query's own filters (`in:pdf`, `in:pictures`,
//! `in:attachments`, `in:notes`, `in:pages`, `in:journals`, also `type:` and the Polish `w:` /
//! `typ:`) narrow it further; `folder`: only results inside this folder (and below).
//!
//! Search by meaning: the host's [`SemanticAnswer`] fuses the notes' and attachments' full-text
//! hits with the notes closest in meaning (and up to a few notes without the query's words,
//! `byMeaning`). The query's vector comes from another thread: the list waits for it a moment
//! ([`SearchResultModel::MEANING_WAIT_MS`], a timer the host drives), then shows the full-text
//! results and is sorted again when it arrives ([`SearchResultModel::on_semantic_query_ready`]).
//!
//! Roles: `path`, `title`, `folder`, `line` (0-based first matching body line; -1 when only the
//! title or an alias matched), `excerpt` (plain text around the match), `excerptMatches` /
//! `titleMatches` (byte offsets of matched characters), `journalDate`, `score`, `kind` ("note" |
//! "pdf" | "picture" | "document" | "presentation"), `page` (an attachment's best page, 1-based;
//! 0 for a note and a picture), `pageCount`, `matchedPages`, `ocr`, `find`, `byMeaning`,
//! `excerptHtml` (a note's excerpt rendered as the note renders it; "" for an attachment and
//! without a `palette`), `excerptHtmlMatches`, `excerptMarkedHtml` (that html with the query's
//! words tinted), `moreMatches` (a note's other lines with the query's words).

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use brulion_attachments::{
    ATTACHMENT_SCOPES, Kind, NOTE_SCOPES, SCOPE_JOURNALS, SCOPE_PAGES, kind_name,
    parse_search_filters,
};
use brulion_dates::ui_locale_or;
use brulion_index::VaultIndex;
use brulion_markdown::InlineRenderer;
use brulion_markdown::inlinerenderer::RenderContext;
use brulion_markdown::renderedtext::runs_to_html;
use brulion_util::paths;

use crate::events::{ListView, ModelEvent};
use crate::host::{ContentHost, SemanticAnswer};
use crate::listcore::{ListBase, WorkspaceList};
use crate::util::{
    compare_names, effective_today, iso_date, match_positions, one_line, palette_from_map,
    plain_text, render_context, search_terms,
};

pub const ROLES: &[&str] = &[
    "path",
    "title",
    "folder",
    "line",
    "excerpt",
    "excerptMatches",
    "titleMatches",
    "journalDate",
    "score",
    "kind",
    "page",
    "pageCount",
    "matchedPages",
    "ocr",
    "find",
    "byMeaning",
    "excerptHtml",
    "excerptHtmlMatches",
    "moreMatches",
    "excerptMarkedHtml",
];

/// A row: a note or an attachment found.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchRow {
    pub path: String,
    pub title: String,
    pub folder: String,
    /// The first matching body line; -1 when only the title or an alias matched.
    pub line: i64,
    pub excerpt: String,
    pub excerpt_matches: Vec<usize>,
    pub title_matches: Vec<usize>,
    pub journal_date: String,
    pub score: f64,
    pub kind: String,
    pub page: usize,
    pub page_count: i64,
    pub matched_pages: usize,
    pub ocr: bool,
    pub find: String,
    pub by_meaning: bool,
    pub excerpt_html: String,
    pub excerpt_html_matches: Vec<usize>,
    /// `excerpt_html` with the query's words on a tinted span.
    pub excerpt_marked_html: String,
    pub more_matches: usize,
    /// (Merging notes and attachments: how many terms were found as typed.)
    pub literal: usize,
}

impl Default for SearchRow {
    fn default() -> Self {
        SearchRow {
            path: String::new(),
            title: String::new(),
            folder: String::new(),
            line: -1,
            excerpt: String::new(),
            excerpt_matches: Vec::new(),
            title_matches: Vec::new(),
            journal_date: String::new(),
            score: 0.0,
            kind: "note".to_string(),
            page: 0,
            page_count: 0,
            matched_pages: 0,
            ocr: false,
            find: String::new(),
            by_meaning: false,
            excerpt_html: String::new(),
            excerpt_html_matches: Vec::new(),
            excerpt_marked_html: String::new(),
            more_matches: 0,
            literal: 0,
        }
    }
}

/// The results' top-level folders: ("" = the notebook's root, count).
pub type FolderCount = (String, usize);

/// One of a note's other lines with the query's words (`moreMatchLines`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoreLine {
    /// 0-based.
    pub line: usize,
    /// Plain, one line.
    pub excerpt: String,
    /// Rendered with the words marked; "" where it cannot be drawn.
    pub html: String,
}

/// A table row's line as its cells ("| Paint | 45 | =[Price]*[Qty] |" → "Paint · 45"): a
/// formula cell (its result is not known here) and empty cells left out; a delimiter row
/// ("|---|:--:|") is nothing. Other lines as they are.
pub fn readable_table_line(line: &str) -> String {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') {
        return line.to_string();
    }
    let mut cells: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut delimiter_only = true;
    let mut flush = |cell: &mut String| {
        let c = cell.trim().to_string();
        cell.clear();
        if c.is_empty() {
            return;
        }
        if !c.chars().all(|ch| ch == '-' || ch == ':') {
            delimiter_only = false;
        }
        if !c.starts_with('=') {
            cells.push(c);
        }
    };
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() && chars[i + 1] == '|' {
            cell.push('|');
            i += 1;
        } else if c == '|' {
            flush(&mut cell);
        } else {
            cell.push(c);
        }
        i += 1;
    }
    flush(&mut cell);
    if delimiter_only {
        String::new()
    } else {
        cells.join(" · ")
    }
}

/// [`readable_table_line`] for every line of `text`.
pub fn readable_tables(text: &str) -> String {
    if !text.contains('|') {
        return text.to_string();
    }
    text.split('\n')
        .map(readable_table_line)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The lines of `content` besides `line` (0-based) where one of `terms` is found.
fn other_matching_lines(content: &str, line: usize, terms: &[String]) -> usize {
    content
        .split('\n')
        .enumerate()
        .filter(|(at, l)| *at != line && !match_positions(l, terms, true).is_empty())
        .count()
}

/// A note's excerpt rendered as the note renders it (its chips, its tags) and its matches
/// (positions in `excerpt`) in the rendered text: a match in verbatim text where it is shown, one
/// inside a construct (a chip, a tag) the construct whole. Nothing for what the item cannot draw.
fn rendered_excerpt(
    excerpt: &str,
    matches: &[usize],
    context: &RenderContext<'_>,
) -> (String, Vec<usize>) {
    let rt = InlineRenderer::new(context.clone()).render_runs(excerpt);
    if !rt.valid || !rt.drawable {
        return (String::new(), Vec::new());
    }
    let mut shown: Vec<usize> = Vec::new();
    for at in matches {
        let len = excerpt[*at..].chars().next().map_or(1, char::len_utf8);
        if let Some((from, to)) = rt.display_range(*at, at + len)
            && from <= to
            && to <= rt.text.len()
            && rt.text.is_char_boundary(from)
            && rt.text.is_char_boundary(to)
        {
            for (i, _) in rt.text[from..to].char_indices() {
                shown.push(from + i);
            }
        }
    }
    shown.sort_unstable();
    shown.dedup();
    (runs_to_html(&rt), shown)
}

#[derive(Debug)]
pub struct SearchResultModel {
    base: ListBase,
    rows: Vec<SearchRow>,
    /// The query whose vector the list waits for, and that wait (a timer the host drives).
    meaning_wait: String,
    meaning_timer: bool,
    query: String,
    scope: String,
    folder: String,
    limit: usize,
    total: usize,
    terms: Vec<String>,
    folders: Vec<FolderCount>,
    query_filtered: bool,
    attachment_count: usize,
    palette_map: BTreeMap<String, String>,
    locale: String,
}

impl Default for SearchResultModel {
    fn default() -> Self {
        SearchResultModel::new()
    }
}

impl SearchResultModel {
    /// How long a new query's results wait for its vector (search by meaning) before the
    /// full-text ones show.
    pub const MEANING_WAIT_MS: u32 = 150;

    pub fn new() -> Self {
        SearchResultModel {
            base: ListBase::new(300),
            rows: Vec::new(),
            meaning_wait: String::new(),
            meaning_timer: false,
            query: String::new(),
            scope: "all".to_string(),
            folder: String::new(),
            limit: 100,
            total: 0,
            terms: Vec::new(),
            folders: Vec::new(),
            query_filtered: false,
            attachment_count: 0,
            palette_map: BTreeMap::new(),
            locale: String::new(),
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, query: &str) {
        if self.query == query {
            return;
        }
        self.query = query.to_string();
        self.base.core.signal("queryChanged");
        self.schedule_refresh(0);
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn set_scope(&mut self, scope: &str) {
        let s = if ["pages", "journals", "attachments"].contains(&scope) {
            scope
        } else {
            "all"
        };
        if self.scope == s {
            return;
        }
        self.scope = s.to_string();
        self.base.core.signal("scopeChanged");
        self.schedule_refresh(0);
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn set_folder(&mut self, folder: &str) {
        let f = paths::normalize(folder);
        if self.folder == f {
            return;
        }
        self.folder = f;
        self.base.core.signal("folderChanged");
        self.schedule_refresh(0);
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn set_limit(&mut self, limit: usize) {
        let limit = limit.clamp(1, 1000);
        if self.limit == limit {
            return;
        }
        self.limit = limit;
        self.base.core.signal("limitChanged");
        self.schedule_refresh(0);
    }

    pub fn palette(&self) -> &BTreeMap<String, String> {
        &self.palette_map
    }

    /// Renderer colours of `excerptHtml`; empty (the default): the excerpts are not rendered.
    pub fn set_palette(&mut self, palette: &BTreeMap<String, String>) {
        if self.palette_map == *palette {
            return;
        }
        self.palette_map = palette.clone();
        self.base.core.signal("paletteChanged");
        self.schedule_refresh(0);
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_string();
        self.base.core.signal("localeChanged");
        self.schedule_refresh(0);
    }

    /// Results before the scope / folder filters (for "3 of 12" and empty-filter hints).
    pub fn total_count(&self) -> usize {
        self.total
    }

    /// The folded words of the query that are highlighted.
    pub fn terms(&self) -> &[String] {
        &self.terms
    }

    /// The results' top-level folders ("" = the notebook's root), most first.
    pub fn folders(&self) -> &[FolderCount] {
        &self.folders
    }

    /// The query has filters of its own (`in:pdf` …): the view says what they keep.
    pub fn query_filtered(&self) -> bool {
        self.query_filtered
    }

    /// Attachments among the results before the filters (the scope's "Attachments" count).
    pub fn attachment_count(&self) -> usize {
        self.attachment_count
    }

    pub fn row(&self, row: usize) -> Option<&SearchRow> {
        self.rows.get(row)
    }

    /// The attachments' text arrived (or OCR's later): the results follow.
    pub fn on_attachments_changed(&mut self) {
        if !self.query.trim().is_empty() {
            self.mark_content_changed();
        }
    }

    /// Notes embedded, the model turned on or off: the results follow.
    pub fn on_semantic_changed(&mut self) {
        if !self.query.trim().is_empty() {
            self.mark_content_changed();
        }
    }

    /// The query's vector came: the list sorted by meaning at once.
    pub fn on_semantic_query_ready(&mut self, text: &str) {
        let key = brulion_qt::simplified(&parse_search_filters(&self.query).text);
        if text == key {
            self.schedule_refresh(0);
        }
    }

    /// The wait for the query's vector is running (the timer, [`Self::MEANING_WAIT_MS`]).
    pub fn meaning_timer_active(&self) -> bool {
        self.meaning_timer
    }

    /// The wait for the vector ended: the full-text results show.
    pub fn fire_meaning_timer(&mut self) {
        if self.meaning_timer {
            self.meaning_timer = false;
            self.schedule_refresh(0);
        }
    }

    fn render_excerpts(
        &self,
        host: &dyn ContentHost,
        idx: &VaultIndex,
        hits: &mut [SearchRow],
        terms: &[String],
    ) {
        if self.palette_map.is_empty() {
            return;
        }
        let palette = palette_from_map(&self.palette_map);
        let today = effective_today("", host.now());
        for hit in hits.iter_mut() {
            if hit.kind != "note" {
                continue;
            }
            let mut context = render_context(
                Some(host),
                Some(idx),
                &hit.path,
                Some(today),
                ui_locale_or(&self.locale),
                palette.clone(),
            );
            context.task_checkbox = false;
            let (html, matches) = rendered_excerpt(&hit.excerpt, &hit.excerpt_matches, &context);
            hit.excerpt_html = html;
            hit.excerpt_html_matches = matches;
            hit.excerpt_marked_html = hit.excerpt_html.clone();
            let tint = self
                .palette_map
                .get("highlightBackground")
                .cloned()
                .unwrap_or_default();
            let ink = self
                .palette_map
                .get("highlightForeground")
                .cloned()
                .unwrap_or_default();
            for term in terms {
                if !hit.excerpt_marked_html.is_empty() && !tint.is_empty() {
                    hit.excerpt_marked_html = InlineRenderer::with_find_highlight(
                        &hit.excerpt_marked_html,
                        term,
                        false,
                        false,
                        false,
                        &tint,
                        &ink,
                    );
                }
            }
        }
    }

    /// Row `row`'s other lines with the query's words (the "+3 more in this note" unfolded):
    /// in the note's order, at most `limit`. Empty for an attachment, a hit by meaning alone or
    /// a row out of range.
    pub fn more_match_lines(&self, row: usize, limit: usize) -> Vec<MoreLine> {
        let mut out = Vec::new();
        let Some(host) = self.host() else {
            return out;
        };
        let Some(idx) = host.index() else {
            return out;
        };
        let Some(hit) = self.rows.get(row) else {
            return out;
        };
        if limit == 0 || hit.kind != "note" || hit.line < 0 || hit.more_matches == 0 {
            return out;
        }
        let terms = self.terms.clone();
        let palette = palette_from_map(&self.palette_map);
        let today = effective_today("", host.now());
        let mut context = render_context(
            Some(host.as_ref()),
            Some(&idx),
            &hit.path,
            Some(today),
            ui_locale_or(&self.locale),
            palette,
        );
        context.task_checkbox = false;
        let tint = self
            .palette_map
            .get("highlightBackground")
            .cloned()
            .unwrap_or_default();
        let ink = self
            .palette_map
            .get("highlightForeground")
            .cloned()
            .unwrap_or_default();
        static MARKER: OnceLock<regex::Regex> = OnceLock::new();
        let marker = MARKER.get_or_init(|| {
            regex::Regex::new(r"^[ \t\n\x0b\x0c\r]*(?:[-*+]|\d+[.)])[ \t\n\x0b\x0c\r]+(?:\[[ xX/-]\][ \t\n\x0b\x0c\r]+)?")
                .expect("a fixed pattern")
        });
        let idx_ref: &VaultIndex = &idx;
        let content = idx_ref.content(&hit.path).unwrap_or_default();
        for (line, text) in content.split('\n').enumerate() {
            if line as i64 == hit.line {
                continue;
            }
            if match_positions(text, &terms, true).is_empty() {
                continue;
            }
            // (Its text without the list's marker or a task's box: as a block shows it.)
            let without = marker.replace(&readable_tables(text), "").into_owned();
            let excerpt = one_line(&plain_text(&without, Some(idx_ref)), 260);
            let mut html = String::new();
            if !self.palette_map.is_empty() {
                html =
                    rendered_excerpt(&excerpt, &match_positions(&excerpt, &terms, true), &context)
                        .0;
                for term in &terms {
                    if !html.is_empty() && !tint.is_empty() {
                        html = InlineRenderer::with_find_highlight(
                            &html, term, false, false, false, &tint, &ink,
                        );
                    }
                }
            }
            out.push(MoreLine {
                line,
                excerpt,
                html,
            });
            if out.len() >= limit {
                break;
            }
        }
        out
    }
}

impl WorkspaceList for SearchResultModel {
    fn base(&self) -> &ListBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ListBase {
        &mut self.base
    }

    fn rows(&self) -> usize {
        self.rows.len()
    }

    fn refresh(&mut self) {
        let mut next: Vec<SearchRow> = Vec::new();
        let mut total = 0usize;
        let mut attachment_total = 0usize;
        let mut folder_counts: HashMap<String, usize> = HashMap::new();
        // The query's own filters (in:pdf …) and its words.
        let filters = parse_search_filters(&self.query);
        let text = filters.text.clone();
        let terms = search_terms(&text);
        let host = self.host();
        if let Some(host) = host.as_ref()
            && host.is_open()
            && !text.trim().is_empty()
            && let Some(idx) = host.index()
        {
            let filtered = self.scope != "all" || !self.folder.is_empty() || filters.filtered;
            // Filters drop hits: ask for more so the list still fills up.
            let want = if filtered {
                (self.limit * 4).min(1000)
            } else {
                self.limit
            };
            let mut found: Vec<SearchRow> = Vec::new();
            if filters.scopes & NOTE_SCOPES != 0 {
                for hit in idx.search(&text, want) {
                    let note = idx.note(&hit.path);
                    let journal = note.is_some_and(|n| n.journal_date.is_some());
                    let bit = if journal { SCOPE_JOURNALS } else { SCOPE_PAGES };
                    if filters.scopes & bit == 0 {
                        continue;
                    }
                    let title = if hit.title.is_empty() {
                        paths::page_title(&hit.path).to_string()
                    } else {
                        hit.title.clone()
                    };
                    // Readable text: [[Page|text]] shows as "text" (positions are computed on
                    // this).
                    let excerpt =
                        one_line(&plain_text(&readable_tables(&hit.excerpt), Some(&idx)), 260);
                    let mut row = SearchRow {
                        path: hit.path.to_string(),
                        title,
                        folder: paths::dirname(&hit.path).to_string(),
                        line: hit.line.map_or(-1, |l| l as i64),
                        excerpt,
                        journal_date: note
                            .and_then(|n| n.journal_date)
                            .map(iso_date)
                            .unwrap_or_default(),
                        score: hit.score,
                        literal: hit.literal,
                        ..SearchRow::default()
                    };
                    if let Some(line) = hit.line {
                        row.more_matches = other_matching_lines(
                            &idx.content(&hit.path).unwrap_or_default(),
                            line,
                            &terms,
                        );
                    }
                    found.push(row);
                }
            }
            let kinds = filters.scopes & ATTACHMENT_SCOPES;
            if kinds != 0 {
                for hit in host.search_attachments(&text, want, kinds) {
                    found.push(SearchRow {
                        title: paths::basename(&hit.path).to_string(),
                        folder: paths::dirname(&hit.path).to_string(),
                        excerpt: one_line(&hit.excerpt, 260),
                        score: hit.score,
                        kind: kind_name(hit.kind).to_string(),
                        // (A picture has no pages; a document's are slides, files of a book or
                        // parts of a text.)
                        page: if hit.kind == Kind::Picture {
                            0
                        } else {
                            hit.page
                        },
                        page_count: i64::from(hit.page_count),
                        matched_pages: hit.matched_pages,
                        ocr: hit.ocr,
                        find: hit.find.clone(),
                        literal: hit.literal,
                        path: hit.path.clone(),
                        ..SearchRow::default()
                    });
                }
            }
            // Hits come in each index's order — what the user typed (also as a prefix,
            // diacritics ignored: "zolw" in "żółwia") before typo-tolerant matches — notes and
            // attachments merge by that, then by score.
            found.sort_by(|a, b| {
                b.literal.cmp(&a.literal).then_with(|| {
                    b.score
                        .partial_cmp(&a.score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            });
            // By meaning too: the hits fused with the notes closest in meaning, a few notes
            // without the words among them. Its vector a moment late: the list waits for it,
            // else shows the words' order and is sorted again when it comes.
            if filters.scopes & NOTE_SCOPES != 0 && self.scope != "attachments" {
                let key = brulion_qt::simplified(&text);
                let lexical: Vec<(String, f64)> =
                    found.iter().map(|h| (h.path.clone(), h.score)).collect();
                match host.semantic_search(&key, &lexical, want) {
                    SemanticAnswer::Inactive => {}
                    SemanticAnswer::Waiting => {
                        if self.meaning_wait != key {
                            self.meaning_wait = key;
                            self.meaning_timer = true;
                            return; // (the rows stay as they are a moment)
                        }
                        if self.meaning_timer {
                            return;
                        }
                    }
                    SemanticAnswer::Fused(fused) => {
                        self.meaning_timer = false;
                        let by_path: HashMap<String, usize> = found
                            .iter()
                            .enumerate()
                            .map(|(i, h)| (h.path.clone(), i))
                            .collect();
                        let mut sorted: Vec<SearchRow> = Vec::with_capacity(fused.len());
                        for h in &fused {
                            if let Some(i) = by_path.get(&h.id) {
                                let mut row = found[*i].clone();
                                row.score = h.score;
                                sorted.push(row);
                                continue;
                            }
                            // Found by meaning alone: where its closest chunk starts.
                            let Some(note) = idx.note(&h.id) else {
                                continue;
                            };
                            let journal = note.journal_date.is_some();
                            let bit = if journal { SCOPE_JOURNALS } else { SCOPE_PAGES };
                            if filters.scopes & bit == 0 {
                                continue;
                            }
                            sorted.push(SearchRow {
                                path: h.id.clone(),
                                title: if note.title.is_empty() {
                                    paths::page_title(&h.id).to_string()
                                } else {
                                    note.title.clone()
                                },
                                folder: paths::dirname(&h.id).to_string(),
                                line: h.line.map_or(-1, |l| l as i64),
                                excerpt: one_line(&plain_text(&h.passage, Some(&idx)), 260),
                                journal_date: note.journal_date.map(iso_date).unwrap_or_default(),
                                score: h.score,
                                by_meaning: true,
                                ..SearchRow::default()
                            });
                        }
                        found = sorted;
                    }
                }
            }
            for mut hit in found {
                total += 1;
                let attachment = hit.kind != "note";
                if attachment {
                    attachment_total += 1;
                }
                *folder_counts
                    .entry(hit.folder.split('/').next().unwrap_or("").to_string())
                    .or_insert(0) += 1;
                let journal = !hit.journal_date.is_empty();
                if (self.scope == "pages" && (journal || attachment))
                    || (self.scope == "journals" && !journal)
                    || (self.scope == "attachments" && !attachment)
                {
                    continue;
                }
                if !self.folder.is_empty()
                    && hit.folder != self.folder
                    && !hit.folder.starts_with(&format!("{}/", self.folder))
                {
                    continue;
                }
                if next.len() >= self.limit {
                    continue;
                }
                hit.excerpt_matches = match_positions(&hit.excerpt, &terms, true);
                hit.title_matches = match_positions(&hit.title, &terms, true);
                next.push(hit);
            }
            self.render_excerpts(host.as_ref(), &idx, &mut next, &terms);
        }
        self.base
            .core
            .apply_rows(&mut self.rows, next, |h| h.path.clone(), |a, b| a == b);

        let mut sorted: Vec<FolderCount> = folder_counts.into_iter().collect();
        sorted.sort_by(|a, b| {
            if a.1 != b.1 {
                b.1.cmp(&a.1)
            } else {
                compare_names(&a.0, &b.0)
            }
        });
        if total != self.total
            || terms != self.terms
            || sorted != self.folders
            || filters.filtered != self.query_filtered
            || attachment_total != self.attachment_count
        {
            self.total = total;
            self.terms = terms;
            self.folders = sorted;
            self.query_filtered = filters.filtered;
            self.attachment_count = attachment_total;
            self.base.core.signal("resultsChanged");
        }
    }
}

impl ListView for SearchResultModel {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn role_names(&self) -> &'static [&'static str] {
        ROLES
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(h) = self.rows.get(row) else {
            return String::new();
        };
        match role {
            0 => h.path.clone(),
            1 => h.title.clone(),
            2 => h.folder.clone(),
            3 => h.line.to_string(),
            4 => h.excerpt.clone(),
            5 => format!("{:?}", h.excerpt_matches),
            6 => format!("{:?}", h.title_matches),
            7 => h.journal_date.clone(),
            8 => format!("{:?}", h.score),
            9 => h.kind.clone(),
            10 => h.page.to_string(),
            11 => h.page_count.to_string(),
            12 => h.matched_pages.to_string(),
            13 => h.ocr.to_string(),
            14 => h.find.clone(),
            15 => h.by_meaning.to_string(),
            16 => h.excerpt_html.clone(),
            17 => format!("{:?}", h.excerpt_html_matches),
            18 => h.more_matches.to_string(),
            19 => h.excerpt_marked_html.clone(),
            _ => String::new(),
        }
    }

    fn events(&self) -> &[ModelEvent] {
        self.base.core.events()
    }
}
