//! `parse_note` — turns a note into the [`ParsedNote`] model of `types.h` (`parse.h`, `parse_p.h`;
//! docs/SYNTAX.md §1–§7, §11): block tree with text, properties, tasks, reminders, tags and ids,
//! plus page-level properties, aliases, tags, links and headings.
//!
//! Blocks are listed in document pre-order ([`ParsedNote::blocks`]), the tree is given by
//! [`Block::parent`] / [`Block::children`] (indices). [`Block::text`] has the list marker,
//! checkbox, block id, property / planning / drawer lines, metadata tokens and `%%comments%%`
//! removed; inline Markdown is kept. Code and HTML blocks are never interpreted (their text is the
//! source). Headings lists the top-level headings only (not those inside callouts or quotes).
//! Property keys are lower-cased; a callout block also gets "callouttype" (and "calloutfold":
//! "+"/"-").
//!
//! The blocks' texts share the note: one `Arc<str>` of the content per parse
//! ([`parse_note_shared`] takes the caller's), sliced by [`SharedText`] where a text is one piece
//! of the note; a task is one `Arc<Task>` in both its block and [`ParsedNote::tasks`].
//!
//! Differences from the C++ (see also the crate's list):
//! * No interned strings (`internedString()`): Rust strings are owned; the pool only saved the
//!   C++ index cache memory.
//! * The time zone of `:LOGBOOK:` clocks (the elapsed time of a clock across a daylight-saving
//!   change, `Task::clocked_seconds`) is the caller's — a parameter of [`parse_note`] and
//!   [`parse_note_shared`], [`ParseOptions::time_zone`] — where the C++ reads the process's local
//!   time: the crate reads nothing of its environment (R7).
//! * Text read from a masked line keeps one space per byte of a masked multi-byte character (the
//!   crate-wide masking difference): a 🔁 rule the parser cannot read, kept as written, that runs
//!   over a formula or code span with such characters has more spaces than the C++'s
//!   (`known_difference_masked_width_in_rule_text`).
//! * Positions are moved to character boundaries where the C++ could end inside a masked astral
//!   character (see [`crate::structure`]); the comment is removed from the text either way.

use std::collections::BTreeSet;
use std::sync::Arc;

use brulion_dates::{DateSpec, Time, TimeZone, UiLocale, format_recurrence, repeater_to_rule};
use brulion_util::paths::page_title;

use crate::frontmatter::{FrontmatterBlock, parse_yaml};
use crate::inlines::{Segments, TagHit, scan_inline, segments_for_text, tag_key};
use crate::journal::journal_date_from_path;
use crate::lines::{
    MaskOptions, Range, indent_of, inline_spans, is_drawer_end, is_drawer_start, is_line_break,
    is_space_or_tab, mask_inline, trim_end, trim_end_blanks,
};
use crate::logbook::{clocked_seconds, read_logbook_in};
use crate::math::{MathSpan, find_math_spans};
use crate::notetags::property_tag_items;
use crate::properties::{
    frontmatter_get, frontmatter_properties, match_property_line, names_from, parse_property_value,
    unique_case_insensitive,
};
use crate::structure::{
    LineRole, Node, OwnLine, Structure, StructureOptions, ends_with_lf, parse_structure, pre_order,
};
use crate::tasks::{TaskMarker, match_task_marker_masked};
use crate::tokens::{Token, TokenKind, block_id_at_end, find_tokens, recurrence_of, remove_ranges};
use crate::types::{
    Block, BlockKind, Heading, Link, LinkKind, ParsedNote, Priority, Properties, Reminder,
    SharedText, Task, VaultConfig,
};
use crate::value::Value;

/// The version of `parse_note`'s output (`markdown::ParserVersion`): the index cache keys parsed
/// notes by it so devices re-parse cached notes after a parser change.
pub const PARSER_VERSION: i32 = 4;

/// How a tag occurrence is written (see [`crate::find_note_tags`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TagForm {
    /// `#tag` in the text (also in a property value: `tags:: #a`, `typ:: #b`)
    #[default]
    Hash,
    /// `#[[tag with spaces]]`
    Bracketed,
    /// An item of a `tags::` / `tag::` value that is no `#tag` (`tags:: a, b`)
    Property,
    /// An item of the frontmatter `tags:` / `tag:` value (`tags: [a, "b"]`)
    Frontmatter,
}

/// One tag occurrence of a note ([`crate::find_note_tags`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteTag {
    /// As written, NFC, without '#' and decoration (key: lower-cased name).
    pub name: String,
    /// Document byte range: Hash / Bracketed from the '#' to the end of the tag (a trailing '/'
    /// excluded, `]]` included); Property / Frontmatter the name only (no quotes, no '#').
    pub from: usize,
    pub to: usize,
    /// 0-based line of `from`.
    pub line: usize,
    pub form: TagForm,
}

/// Options of [`parse_note_with`] (`parseNoteWith`'s structure options, plus the time zone).
#[derive(Debug, Clone)]
pub struct ParseOptions {
    /// What may start the document (a block parsed on its own: neither).
    pub structure: StructureOptions,
    /// The local time zone `:LOGBOOK:` clocks are measured in (the elapsed time of a clock across
    /// a change of the clocks). Required: the crate reads no zone of its environment (R7); a
    /// caller that reads no clock passes any (`TimeZone::UTC`).
    pub time_zone: TimeZone,
}

impl ParseOptions {
    /// A whole note's options, clocks measured in `time_zone`.
    pub fn in_zone(time_zone: TimeZone) -> Self {
        Self {
            structure: StructureOptions::default(),
            time_zone,
        }
    }
}

/// Parse a note. `path` gives the title (file base name) and, with `config`, the journal date;
/// `config.default_reminder_time` completes date-only reminders; `time_zone` is the local zone
/// `:LOGBOOK:` clocks are measured in (`Task::clocked_seconds`). Never fails for any input and
/// runs in linear time.
pub fn parse_note(
    path: &str,
    content: &str,
    config: &VaultConfig,
    time_zone: &TimeZone,
) -> ParsedNote {
    parse_note_shared(path, &Arc::from(content), config, time_zone)
}

/// [`parse_note`] on a shared text: the blocks' texts share `content` instead of a copy of it.
pub fn parse_note_shared(
    path: &str,
    content: &Arc<str>,
    config: &VaultConfig,
    time_zone: &TimeZone,
) -> ParsedNote {
    parse_note_with(
        path,
        content,
        config,
        &ParseOptions::in_zone(time_zone.clone()),
        None,
    )
}

/// `parseNoteWith()`: [`parse_note_shared`] with options (a block parsed on its own). With `tags`,
/// every inline and property tag occurrence is appended to it ([`crate::find_note_tags`] adds
/// the frontmatter's). Internal.
pub fn parse_note_with(
    path: &str,
    content: &Arc<str>,
    config: &VaultConfig,
    options: &ParseOptions,
    tags: Option<&mut Vec<NoteTag>>,
) -> ParsedNote {
    let st = parse_structure(content, options.structure);
    parse_note_of(path, content, &st, config, &options.time_zone, tags)
}

/// [`parse_note_with`], given the structure `st` of `content`.
pub(crate) fn parse_note_of(
    path: &str,
    content: &Arc<str>,
    st: &Structure<'_>,
    config: &VaultConfig,
    time_zone: &TimeZone,
    tags: Option<&mut Vec<NoteTag>>,
) -> ParsedNote {
    let mut ctx = Ctx {
        st,
        buf: content,
        default_time: config.default_reminder_time,
        zone: time_zone,
        links: Vec::new(),
        tags,
    };

    let mut note = ParsedNote {
        path: path.to_string(),
        title: page_title(path).to_string(),
        ..ParsedNote::default()
    };
    if let Some(fm) = &st.frontmatter {
        note.frontmatter = parse_yaml(&fm.yaml);
        ctx.links.extend(frontmatter_links(fm));
    }
    let fm_props = frontmatter_properties(&note.frontmatter);
    note.properties = fm_props.clone();
    let mut logseq_props = Properties::new();

    let mut block_of_node: Vec<usize> = vec![usize::MAX; st.nodes.len()];
    let mut all_tags: Vec<String> = Vec::new();
    let order = pre_order(st);
    note.blocks.reserve_exact(order.len());
    for (n, parent_node) in order {
        let node = &st.nodes[n];
        let mut block = build_block(node, &mut ctx);
        let index = note.blocks.len();
        block_of_node[n] = index;
        let parent = parent_node.map(|p| block_of_node[p]);
        block.parent = parent;
        if node.kind == BlockKind::Frontmatter {
            if node.own.first().is_some_and(|l| l.role == LineRole::Code) {
                block.properties = fm_props.clone();
            } else {
                for (key, value) in &block.properties {
                    logseq_props.insert(key.clone(), value.clone());
                    note.properties.insert(key.clone(), value.clone());
                }
            }
        }
        if block.kind == BlockKind::Heading && parent.is_none() && block.heading_level > 0 {
            note.headings.push(Heading {
                level: block.heading_level,
                text: block.text.to_string(),
                line: block.line,
            });
        }
        if let Some(task) = &block.task {
            note.tasks.push(Arc::clone(task));
        }
        note.reminders.extend(block.reminders.iter().cloned());
        if !block.id.is_empty() && !note.block_ids.contains_key(&block.id) {
            note.block_ids.insert(block.id.clone(), index);
        }
        all_tags.extend(block.tags.iter().cloned());
        note.blocks.push(block);
        if let Some(p) = parent {
            note.blocks[p].children.push(index);
        }
    }

    let mut aliases = names_from(
        frontmatter_get(&note.frontmatter, &["aliases", "alias"]).unwrap_or(&Value::Null),
        false,
    );
    aliases.extend(names_from(
        first_of(&logseq_props, "alias", "aliases"),
        false,
    ));
    note.aliases = unique_case_insensitive(&aliases);

    let mut tags = names_from(
        frontmatter_get(&note.frontmatter, &["tags", "tag"]).unwrap_or(&Value::Null),
        true,
    );
    tags.extend(names_from(first_of(&logseq_props, "tags", "tag"), false));
    tags.extend(all_tags);
    note.tags = unique_tag_keys(&tags);

    note.links = std::mem::take(&mut ctx.links);
    note.links.sort_by_key(|l| l.from);
    note.journal_date = journal_date_from_path(path, config);

    // No growth slack in what the index keeps (docs/PERFORMANCE.md, L8).
    note.links.shrink_to_fit();
    note.headings.shrink_to_fit();
    note.tasks.shrink_to_fit();
    note.reminders.shrink_to_fit();
    for b in &mut note.blocks {
        b.children.shrink_to_fit();
        b.reminders.shrink_to_fit();
    }
    note
}

/// Index (into `note.blocks`) of the innermost block whose line range contains `line`.
pub fn block_at_line(note: &ParsedNote, line: usize) -> Option<usize> {
    let roots: Vec<usize> = (0..note.blocks.len())
        .filter(|&i| note.blocks[i].parent.is_none())
        .collect();
    let mut best = None;
    let mut level: &[usize] = &roots;
    loop {
        let hit = level.iter().copied().find(|&b| {
            let block = &note.blocks[b];
            block.line <= line && line <= block.end_line
        });
        match hit {
            None => return best,
            Some(h) => {
                best = Some(h);
                level = &note.blocks[h].children;
            }
        }
    }
}

// --- internals ----------------------------------------------------------------------------------

/// How a block line is used after classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineClass {
    Text,
    Property,
    Planning,
    Drawer,
    Code,
    Blank,
    Meta,
}

/// Per-line analysis of a block.
struct LineInfo<'n> {
    own: &'n OwnLine,
    cls: LineClass,
    /// Text lines: start of the line's inline-masked text in the block's masked text
    /// ([`Scan::masked`]; same length as the view).
    mpos: usize,
    tokens: Vec<Token>,
    /// Ranges (line coordinates) removed from the text besides tokens.
    extra: Vec<Range>,
}

/// Shared per-note state while building blocks.
struct Ctx<'c, 'a> {
    st: &'c Structure<'a>,
    buf: &'c Arc<str>,
    default_time: Time,
    zone: &'c TimeZone,
    links: Vec<Link>,
    /// Collects tag occurrences (find_note_tags) when set.
    tags: Option<&'c mut Vec<NoteTag>>,
}

/// The next character boundary of `s` at or after `i` (at most `s.len()`).
fn ceil_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// `^[ \t]*(?:(?:SCHEDULED|DEADLINE):[ \t]*<[^>\r\n]*>[ \t]*)+$`
fn is_planning_line(content: &str) -> bool {
    let b = content.as_bytes();
    let mut i = 0;
    let mut items = 0;
    loop {
        while i < b.len() && is_space_or_tab(b[i]) {
            i += 1;
        }
        if i == b.len() {
            return items > 0;
        }
        let rest = &content[i..];
        if rest.starts_with("SCHEDULED:") {
            i += 10;
        } else if rest.starts_with("DEADLINE:") {
            i += 9;
        } else {
            return false;
        }
        while i < b.len() && is_space_or_tab(b[i]) {
            i += 1;
        }
        if i >= b.len() || b[i] != b'<' {
            return false;
        }
        match content[i..].find('>') {
            Some(k) => i += k + 1,
            None => return false,
        }
        items += 1;
    }
}

/// Classify own lines: Logseq drawers (`:LOGBOOK:` … `:END:`) and roles.
fn classify_lines<'n>(st: &Structure<'_>, node: &'n Node) -> Vec<LineInfo<'n>> {
    let mut infos = Vec::with_capacity(node.own.len());
    let drawers = matches!(node.kind, BlockKind::ListItem | BlockKind::Paragraph);
    let mut in_drawer = false;
    for (k, l) in node.own.iter().enumerate() {
        let cls = match l.role {
            LineRole::Fence | LineRole::Code => LineClass::Code,
            LineRole::Blank => LineClass::Blank,
            LineRole::Meta => LineClass::Meta,
            LineRole::Text => {
                let m = st.masked_text(&l.view);
                let mut cls = LineClass::Text;
                if drawers && (in_drawer || (k > 0 && m.contains(':'))) {
                    let content = &m[ceil_boundary(m, l.start)..];
                    if in_drawer {
                        cls = LineClass::Drawer;
                        if is_drawer_end(content) {
                            in_drawer = false;
                        }
                    } else if is_drawer_start(content) && !is_drawer_end(content) {
                        cls = LineClass::Drawer;
                        in_drawer = true;
                    }
                }
                cls
            }
        };
        infos.push(LineInfo {
            own: l,
            cls,
            mpos: 0,
            tokens: Vec::new(),
            extra: Vec::new(),
        });
    }
    infos
}

/// The scanned (Text) lines of a block joined with '\n': the source, the masked text and where
/// each line is.
struct Scan<'a> {
    orig: std::borrow::Cow<'a, str>,
    /// Inline-masked (and, after [`mask_formulas`], formula-masked) text.
    masked: String,
    seg: Segments,
    /// Indices into the block's infos of the scanned lines, in the order of `seg`.
    lines: Vec<usize>,
}

/// Join the scanned lines, mask inline code across them and store each line's masked position.
fn mask_scanned_lines<'a>(st: &Structure<'a>, infos: &mut [LineInfo<'_>]) -> Scan<'a> {
    let mut seg = Segments::default();
    let mut lines = Vec::new();
    let mut joined = String::new();
    let mut pos = 0;
    // The source as one piece of the note where the lines are consecutive "\n"-separated views.
    let mut contiguous: Option<(usize, usize)> = None;
    let mut piece = true;
    for (k, info) in infos.iter_mut().enumerate() {
        if info.cls != LineClass::Text {
            continue;
        }
        let v = &info.own.view;
        if !lines.is_empty() {
            joined.push('\n');
        }
        seg.pos.push(pos);
        seg.offset.push(v.offset);
        seg.line.push(v.line);
        match contiguous {
            None => contiguous = Some((v.offset, v.offset + v.length)),
            Some((from, to)) => {
                if piece && v.offset == to + 1 && st.content.as_bytes().get(to) == Some(&b'\n') {
                    contiguous = Some((from, v.offset + v.length));
                } else {
                    piece = false;
                }
            }
        }
        // Container syntax before the block's content (indentation, list marker, quote marker) is
        // blanked, so `>#tag` is a tag like `> #tag`.
        let m = st.masked_text(v);
        let start = ceil_boundary(m, info.own.start);
        joined.extend(std::iter::repeat_n(' ', start));
        joined.push_str(&m[start..]);
        info.mpos = pos;
        lines.push(k);
        pos += v.length + 1;
    }
    let orig = if piece {
        match contiguous {
            Some((from, to)) => std::borrow::Cow::Borrowed(&st.content[from..to]),
            None => std::borrow::Cow::Borrowed(""),
        }
    } else {
        let mut s = String::with_capacity(joined.len());
        for (n, &k) in lines.iter().enumerate() {
            if n > 0 {
                s.push('\n');
            }
            s.push_str(st.text(&infos[k].own.view));
        }
        std::borrow::Cow::Owned(s)
    };
    // (Most blocks have no code span or comment: their joined text is the masked one.)
    let masked = if inline_spans(&joined, MaskOptions::default()).is_empty() {
        joined
    } else {
        mask_inline(&joined, MaskOptions::default())
    };
    Scan {
        orig,
        masked,
        seg,
        lines,
    }
}

impl Scan<'_> {
    fn line_masked<'s>(&'s self, info: &LineInfo<'_>) -> &'s str {
        &self.masked[info.mpos..info.mpos + info.own.view.length]
    }
}

/// The formulas of a block's scanned text (find_math_spans, SYNTAX §11) as the editor finds them
/// in the block's body: where the scan leaves lines out (blank lines, code, drawers), the body has
/// lines that end an inline formula like a blank line, so a blank line stands in for them.
fn block_formulas(scan: &Scan<'_>) -> Vec<MathSpan> {
    if !scan.masked.contains('$') {
        return Vec::new();
    }
    let seg = &scan.seg;
    let mut added: Vec<usize> = Vec::new();
    for k in 1..seg.pos.len() {
        if seg.line[k] != seg.line[k - 1] + 1 {
            added.push(k);
        }
    }
    if added.is_empty() {
        return find_math_spans(&scan.masked);
    }
    let mut text = String::with_capacity(scan.masked.len() + added.len());
    let mut at: Vec<usize> = Vec::with_capacity(added.len()); // positions in `text` of the added breaks
    for k in 0..seg.pos.len() {
        if k > 0 && seg.line[k] != seg.line[k - 1] + 1 {
            at.push(text.len());
            text.push('\n');
        }
        let from = seg.pos[k];
        let to = if k + 1 < seg.pos.len() {
            seg.pos[k + 1]
        } else {
            scan.masked.len()
        };
        text.push_str(&scan.masked[from..to]);
    }
    let back = |p: usize| p - at.partition_point(|&a| a < p);
    let mut spans = find_math_spans(&text);
    for s in &mut spans {
        s.from = back(s.from);
        s.to = back(s.to);
        s.content_from = back(s.content_from);
        s.content_to = back(s.content_to);
    }
    spans
}

/// The formulas of a table's rows: each cell is rendered on its own (a formula never spans cells
/// or rows: "| $15 |" and "| 10$ |" are prices), a formula cell (`=…`) shows its result.
fn cell_formulas(scan: &Scan<'_>) -> Vec<MathSpan> {
    let mut out = Vec::new();
    if !scan.masked.contains('$') {
        return out;
    }
    let masked = scan.masked.as_str();
    let b = masked.as_bytes();
    let seg = &scan.seg;
    for k in 0..seg.pos.len() {
        let row_from = seg.pos[k];
        let row_to = if k + 1 < seg.pos.len() {
            seg.pos[k + 1] - 1
        } else {
            masked.len()
        };
        let mut from = row_from;
        while from < row_to {
            let mut to = from;
            // A `|` directly after a `\` is escaped, whatever precedes the backslash (as in
            // `split_table_row`).
            while to < row_to && (b[to] != b'|' || (to > row_from && b[to - 1] == b'\\')) {
                to += 1;
            }
            let cell = &masked[from..ceil_boundary(masked, to)];
            if !cell.trim().starts_with('=') {
                for mut s in find_math_spans(cell) {
                    s.from += from;
                    s.to += from;
                    s.content_from += from;
                    s.content_to += from;
                    out.push(s);
                }
            }
            from = to + 1;
        }
    }
    out
}

/// Blank the formulas `formulas` (positions in the scanned text) in the scanned text: metadata
/// tokens and properties are not read inside formulas (SYNTAX §11). A block's identity and
/// folding are: an `id::` or `collapsed::` line and a block id `^id` at the end of a line stay
/// readable.
fn mask_formulas(scan: &mut Scan<'_>, infos: &[LineInfo<'_>], formulas: &[MathSpan]) {
    if formulas.is_empty() {
        return;
    }
    let before = scan.masked.as_bytes();
    let mut masked: Vec<u8> = before.to_vec();
    for f in formulas {
        for c in &mut masked[f.from..f.to.min(before.len())] {
            if !is_line_break(*c) {
                *c = b' ';
            }
        }
    }
    let mut restore = |from: usize, to: usize| {
        masked[from..to].copy_from_slice(&before[from..to]);
    };
    for &k in &scan.lines {
        let info = &infos[k];
        let from = info.mpos;
        let line = &scan.masked[from..from + info.own.view.length];
        if let Some(pm) = match_property_line(&line[indent_of(line).chars..]) {
            let key = pm.key.to_ascii_lowercase();
            if key == "id" || key == "collapsed" {
                restore(from, from + line.len());
                continue;
            }
        }
        if let Some(id) = block_id_at_end(line) {
            restore(from + id.from, from + id.to);
        }
    }
    if let Ok(m) = String::from_utf8(masked) {
        scan.masked = m;
    }
}

/// Block id at the end of the first or last text line (Obsidian `^id`); records its removal.
fn find_block_id(scan: &Scan<'_>, infos: &mut [LineInfo<'_>]) -> String {
    let (Some(&first), Some(&last)) = (scan.lines.first(), scan.lines.last()) else {
        return String::new();
    };
    for k in [first, last] {
        let masked = scan.line_masked(&infos[k]);
        if !masked.contains('^') {
            continue;
        }
        if let Some(hit) = block_id_at_end(masked)
            && masked.rfind('^').is_some_and(|c| c >= infos[k].own.start)
        {
            infos[k].extra.push((hit.from, hit.to));
            return hit.id;
        }
    }
    String::new()
}

/// The task of a list item with `marker`: metadata from the first line's tokens, then the Logseq
/// SCHEDULED: / DEADLINE: items of every line (they only fill the dates the tokens left unset).
fn build_task(marker: &TaskMarker, infos: &[LineInfo<'_>], text: String, line: usize) -> Task {
    let mut task = Task {
        status: marker.status,
        marker: marker.marker.clone(),
        text,
        line,
        ..Task::default()
    };
    let mut logseq_priority = Priority::None;
    for t in &infos[0].tokens {
        match t.kind {
            TokenKind::Due if task.due.is_none() => task.due = t.spec(),
            TokenKind::Scheduled if task.scheduled.is_none() => task.scheduled = t.spec(),
            TokenKind::Start if task.start.is_none() => task.start = t.spec(),
            TokenKind::Created if task.created.is_none() => task.created = t.date,
            TokenKind::Done if task.done_date.is_none() => task.done_date = t.date,
            TokenKind::Cancelled if task.cancelled_date.is_none() => task.cancelled_date = t.date,
            TokenKind::Recurrence if task.recurrence.is_empty() => {
                task.recurrence = recurrence_of(t).to_string();
            }
            TokenKind::Priority if task.priority == Priority::None => task.priority = t.priority,
            TokenKind::LogseqPriority if logseq_priority == Priority::None => {
                logseq_priority = t.priority;
            }
            TokenKind::TaskId if task.id.is_empty() => task.id = t.value.clone(),
            TokenKind::DependsOn => {
                for part in t.value.split(',') {
                    let id = part.trim();
                    if !id.is_empty() && !task.depends_on.iter().any(|d| d == id) {
                        task.depends_on.push(id.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    if task.priority == Priority::None {
        task.priority = logseq_priority;
    }
    let mut repeater: &str = "";
    for info in infos {
        for t in &info.tokens {
            if t.kind != TokenKind::Planning {
                continue;
            }
            let field = if t.field == TokenKind::Due {
                &mut task.due
            } else {
                &mut task.scheduled
            };
            if field.is_none() {
                *field = t.spec();
            }
            if !t.repeater.is_empty() && repeater.is_empty() {
                repeater = &t.repeater;
            }
        }
    }
    if task.recurrence.is_empty()
        && !repeater.is_empty()
        && let Some(rule) = repeater_to_rule(repeater)
    {
        task.recurrence = format_recurrence(&rule, UiLocale::English);
    }
    task
}

/// The clock of a task from its block's drawer lines (Logseq's `:LOGBOOK:`, [`crate::logbook`]).
fn task_clock_from_drawers(ctx: &mut Ctx<'_, '_>, infos: &[LineInfo<'_>], task: &mut Task) {
    let mut drawers = String::new();
    for info in infos {
        if info.cls != LineClass::Drawer {
            continue;
        }
        if !drawers.is_empty() {
            drawers.push('\n');
        }
        drawers.push_str(ctx.st.text(&info.own.view));
    }
    if drawers.is_empty() || !drawers.contains("CLOCK:") {
        return;
    }
    let zone = ctx.zone;
    let book = read_logbook_in(&drawers, zone);
    task.clocked_seconds = clocked_seconds(&book.clocks, zone);
    if let Some(running) = book.running() {
        task.clock_start = Some(running.start);
    }
}

/// Ranges (line coordinates, from `begin`) hidden by document-level `%%comments%%` — where the
/// comment-masked view is blank but the text is not.
fn comment_runs(st: &Structure<'_>, info: &LineInfo<'_>, begin: usize) -> Vec<Range> {
    let mut runs = Vec::new();
    if st.comments.is_empty() && !(st.bom && info.own.view.offset == 0) {
        return runs;
    }
    let t = st.text(&info.own.view).as_bytes();
    let m = st.masked_text(&info.own.view).as_bytes();
    if t == m {
        return runs;
    }
    let mut i = begin;
    while i < t.len() {
        if m[i] != b' ' || t[i] == b' ' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < t.len() && m[j] == b' ' && t[j] != b' ' {
            j += 1;
        }
        runs.push((i, j));
        i = j + 1;
    }
    runs
}

/// Text of one text line: content after `begin` without tokens / extra ranges / comments.
fn clean_line(st: &Structure<'_>, info: &LineInfo<'_>, begin: usize) -> String {
    let text = st.text(&info.own.view);
    let begin = ceil_boundary(text, begin);
    let comments = comment_runs(st, info, begin);
    if info.tokens.is_empty() && info.extra.is_empty() && comments.is_empty() {
        return trim_end(&text[begin..]).to_string();
    }
    let mut ranges: Vec<Range> =
        Vec::with_capacity(info.tokens.len() + info.extra.len() + comments.len());
    for t in &info.tokens {
        if t.from >= begin {
            ranges.push((t.from - begin, t.to - begin));
        }
    }
    for r in &info.extra {
        if r.0 >= begin {
            ranges.push((r.0 - begin, r.1 - begin));
        }
    }
    for r in &comments {
        ranges.push((r.0 - begin, r.1 - begin));
    }
    let mut removed = remove_ranges(&text[begin..], ranges);
    let keep = trim_end(&removed).len();
    removed.truncate(keep);
    removed
}

fn is_whitespace_only(s: &str) -> bool {
    s.chars().all(char::is_whitespace)
}

/// Drop leading/trailing empty lines and trim the outer whitespace.
fn join_text(mut parts: Vec<String>) -> String {
    let mut a = 0;
    let mut b = parts.len();
    while a < b && is_whitespace_only(&parts[a]) {
        a += 1;
    }
    while b > a && is_whitespace_only(&parts[b - 1]) {
        b -= 1;
    }
    let mut out = if b - a == 1 {
        std::mem::take(&mut parts[a])
    } else {
        parts[a..b].join("\n")
    };
    let end = out.trim_end().len();
    out.truncate(end);
    let lead = out.len() - out.trim_start().len();
    if lead > 0 {
        out.drain(..lead);
    }
    out
}

/// Closing sequence of an ATX heading: `(?:^|[ \t]+)#+[ \t]*$`.
fn strip_closing_hashes(line: String) -> String {
    let b = line.as_bytes();
    let end = trim_end_blanks(&line).len();
    let mut k = end;
    while k > 0 && b[k - 1] == b'#' {
        k -= 1;
    }
    if k == end {
        return line;
    }
    if k == 0 {
        return String::new();
    }
    if !is_space_or_tab(b[k - 1]) {
        return line;
    }
    while k > 0 && is_space_or_tab(b[k - 1]) {
        k -= 1;
    }
    let mut line = line;
    line.truncate(k);
    line
}

fn block_shell(ctx: &Ctx<'_, '_>, node: &Node) -> Block {
    let st = ctx.st;
    let mut block = Block {
        kind: node.kind,
        line: node.line,
        end_line: node.end_line,
        own_end_line: node.own_end_line,
        depth: node.depth,
        heading_level: node.heading_level,
        lang: node.lang.clone(),
        ..Block::default()
    };
    // Own lines that are one piece of the note (consecutive, each but the last ending in "\n"):
    // a slice of its text; else a copy joined with '\n' (docs/PERFORMANCE.md, L8).
    let own = &node.own;
    let slice = !own.is_empty()
        && own
            .windows(2)
            .all(|w| w[1].view.line == w[0].view.line + 1 && ends_with_lf(st, w[0].view.line));
    if slice {
        let first = &st.lines[own[0].view.line];
        let last = &st.lines[own[own.len() - 1].view.line];
        block.raw = SharedText::slice(ctx.buf, first.start, last.start + last.text.len());
    } else if !own.is_empty() {
        let mut raw = String::new();
        for (k, l) in own.iter().enumerate() {
            if k > 0 {
                raw.push('\n');
            }
            raw.push_str(st.lines[l.view.line].text);
        }
        block.raw = SharedText::own(raw);
    }
    if !node.callout_type.is_empty() {
        block.properties.insert(
            "callouttype".to_string(),
            Value::String(node.callout_type.clone()),
        );
        if !node.callout_fold.is_empty() {
            block.properties.insert(
                "calloutfold".to_string(),
                Value::String(node.callout_fold.clone()),
            );
        }
    }
    block
}

/// Source of a code / HTML block (fences excluded).
fn code_text(st: &Structure<'_>, node: &Node) -> String {
    let mut out = String::new();
    let mut first = true;
    for l in &node.own {
        if l.role == LineRole::Code || (node.kind == BlockKind::Html && l.role == LineRole::Text) {
            if !first {
                out.push('\n');
            }
            first = false;
            out.push_str(st.text(&l.view));
        }
    }
    out
}

/// A table's text is its source rows (formulas and cells kept), without a trailing `^id` line.
fn table_text(st: &Structure<'_>, node: &Node) -> String {
    let mut out = String::new();
    let mut first = true;
    for l in &node.own {
        if l.role == LineRole::Meta && Some(l.view.line) == node.trailing_id_line {
            continue;
        }
        if !first {
            out.push('\n');
        }
        first = false;
        out.push_str(st.text(&l.view).trim());
    }
    out
}

fn is_tag_key(key: &str) -> bool {
    key == "tags" || key == "tag"
}

/// A `tags::` / `tag::` value as written (find_note_tags): document offset of value[0], line.
struct TagValue {
    offset: usize,
    line: usize,
    value: String,
}

struct LineScan {
    id: String,
    extra_tags: Vec<String>,
    tag_values: Vec<TagValue>,
}

/// Read `key:: value` property lines (into `props`), mark Logseq planning lines and find the
/// metadata tokens of every text line. Returns a Logseq `id::` (when no `^id` was found) and
/// tags given by `tags::` properties.
fn read_lines(
    st: &Structure<'_>,
    node: &Node,
    scan: &Scan<'_>,
    infos: &mut [LineInfo<'_>],
    marker: Option<&TaskMarker>,
    props: &mut Properties,
    id: String,
) -> LineScan {
    let mut out = LineScan {
        id,
        extra_tags: Vec::new(),
        tag_values: Vec::new(),
    };
    let property_kinds = !matches!(
        node.kind,
        BlockKind::Table | BlockKind::Heading | BlockKind::Callout
    );
    for (k, info) in infos.iter_mut().enumerate() {
        if info.cls != LineClass::Text {
            continue;
        }
        let m = scan.line_masked(info);
        info.tokens = find_tokens(m);
        let first_with_marker = k == 0 && marker.is_some();
        let property_candidate = property_kinds && !first_with_marker && m.contains("::");
        let planning_candidate = k > 0 && (m.contains("SCHEDULED") || m.contains("DEADLINE"));
        if !property_candidate && !planning_candidate {
            continue;
        }
        let begin = match marker {
            Some(mk) if first_with_marker => mk.content_start,
            _ => info.own.start,
        };
        let begin = ceil_boundary(m, begin);
        let content = &m[begin..];
        let lead = content.len() - content.trim_start().len();
        let pm = if property_candidate {
            match_property_line(&content[lead..])
        } else {
            None
        };
        if let Some(pm) = pm {
            let key = pm.key.to_ascii_lowercase();
            let text = st.text(&info.own.view);
            let value_start = begin + lead + pm.key.len() + 2;
            let mut value_end = text.len();
            for r in &info.extra {
                if r.0 >= value_start && r.0 < value_end {
                    value_end = r.0;
                }
            }
            let raw_value = text
                .get(value_start..value_end.max(value_start))
                .unwrap_or("")
                .trim()
                .to_string();
            let value = parse_property_value(&key, &raw_value);
            if key == "id"
                && !raw_value.is_empty()
                && out.id.is_empty()
                && node.kind != BlockKind::Frontmatter
            {
                out.id = raw_value;
            }
            if is_tag_key(&key)
                && let Value::StringList(names) = &value
            {
                out.extra_tags.extend(names.iter().cloned());
                let from = value_start.min(value_end);
                out.tag_values.push(TagValue {
                    offset: info.own.view.offset + from,
                    line: info.own.view.line,
                    value: text[from..value_end].to_string(),
                });
            }
            props.insert(key, value);
            info.cls = LineClass::Property;
        } else if planning_candidate && is_planning_line(content) {
            info.cls = LineClass::Planning;
        }
    }
    out
}

/// The block text `text` as a slice of the note's text where it is one piece of it: starting at
/// document offset `hint`, or after the blanks there (docs/PERFORMANCE.md); else its own string.
fn note_slice(ctx: &Ctx<'_, '_>, hint: Option<usize>, text: String) -> SharedText {
    let Some(hint) = hint else {
        return SharedText::own(text);
    };
    if text.is_empty() {
        return SharedText::own(text);
    }
    let doc = ctx.st.content.as_bytes();
    let mut at = hint.min(doc.len());
    for _ in 0..2 {
        if doc.len() - at >= text.len() && &doc[at..at + text.len()] == text.as_bytes() {
            return SharedText::slice(ctx.buf, at, at + text.len());
        }
        let before = at;
        while at < doc.len() && is_space_or_tab(doc[at]) {
            at += 1;
        }
        if at == before {
            break;
        }
    }
    SharedText::own(text)
}

/// The document offset where the first own line of `node` with `role` (or any, if none) starts
/// its content.
fn first_line_offset(node: &Node, role: Option<LineRole>) -> Option<usize> {
    node.own
        .iter()
        .find(|l| role.is_none_or(|r| l.role == r))
        .map(|l| l.view.offset)
}

struct TextParts {
    text: String,
    first: String,
    /// Document offset of the first part (note_slice).
    hint: Option<usize>,
}

/// Block text from its lines (a table's: table_text); also the cleaned first line (task text).
fn block_text(
    st: &Structure<'_>,
    node: &Node,
    infos: &[LineInfo<'_>],
    marker: Option<&TaskMarker>,
) -> TextParts {
    if node.kind == BlockKind::Table {
        return TextParts {
            text: table_text(st, node),
            first: String::new(),
            hint: first_line_offset(node, None),
        };
    }
    let mut parts: Vec<String> = Vec::with_capacity(infos.len());
    let mut out = TextParts {
        text: String::new(),
        first: String::new(),
        hint: None,
    };
    for (k, info) in infos.iter().enumerate() {
        match info.cls {
            LineClass::Blank => parts.push(String::new()),
            LineClass::Code => {
                if node.kind == BlockKind::ListItem {
                    if out.hint.is_none() {
                        out.hint =
                            Some(info.own.view.offset + info.own.start.min(info.own.view.length));
                    }
                    let t = st.text(&info.own.view);
                    parts.push(t[ceil_boundary(t, info.own.start)..].to_string());
                }
            }
            LineClass::Text => {
                let begin = match marker {
                    Some(mk) if k == 0 => mk.content_start,
                    _ => info.own.start,
                };
                if out.hint.is_none() {
                    out.hint = Some(info.own.view.offset + begin.min(info.own.view.length));
                }
                let mut line = clean_line(st, info, begin);
                if node.kind == BlockKind::Heading {
                    line = strip_closing_hashes(line);
                }
                if parts.is_empty() {
                    let lead = line.len() - line.trim_start().len();
                    if lead > 0 {
                        line.drain(..lead);
                    }
                }
                if k == 0 {
                    out.first = line.trim().to_string();
                }
                parts.push(line);
            }
            _ => {}
        }
    }
    out.text = join_text(parts);
    out
}

/// Lower-cased NFC tag keys of `names`, empty ones and duplicates left out.
fn unique_tag_keys(names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for n in names {
        let k = tag_key(n);
        if k.is_empty() || seen.contains(&k) {
            continue;
        }
        seen.insert(k.clone());
        out.push(k);
    }
    out
}

/// The recurrence of a block's reminders: its task's, else that of its first 🔁 token.
fn reminder_recurrence(infos: &[LineInfo<'_>], block: &Block) -> String {
    if let Some(task) = &block.task
        && !task.recurrence.is_empty()
    {
        return task.recurrence.clone();
    }
    for info in infos {
        for t in &info.tokens {
            if t.kind == TokenKind::Recurrence && !t.value.is_empty() {
                let rule = recurrence_of(t);
                if !rule.is_empty() {
                    return rule.to_string();
                }
            }
        }
    }
    String::new()
}

/// Reminders of a block (any text line, including property lines); `text` is the block's text.
fn block_reminders(infos: &[LineInfo<'_>], block: &mut Block, text: &str, ctx: &Ctx<'_, '_>) {
    let mut recurrence: Option<String> = None; // looked up at the first reminder
    for info in infos {
        for t in &info.tokens {
            if t.kind != TokenKind::Reminder && t.kind != TokenKind::ReminderCompat {
                continue;
            }
            let Some(date) = t.date else {
                continue;
            };
            let rec = recurrence
                .get_or_insert_with(|| reminder_recurrence(infos, block))
                .clone();
            block.reminders.push(Reminder {
                at: DateSpec {
                    date,
                    time: Some(t.time.unwrap_or(ctx.default_time)),
                },
                alarm: t.alarm,
                recurrence: rec,
                text: text.to_string(),
                line: info.own.view.line,
            });
        }
    }
}

/// find_note_tags: a block's inline tags and the items of its `tags::` values.
fn collect_tags(hits: &[TagHit], lines: &LineScan, ctx: &mut Ctx<'_, '_>) {
    let content = ctx.st.content.as_bytes();
    let Some(tags) = ctx.tags.as_deref_mut() else {
        return;
    };
    let mut hashes: BTreeSet<usize> = BTreeSet::new();
    for t in hits {
        hashes.insert(t.from);
        let bracketed = content.get(t.from + 1) == Some(&b'[');
        tags.push(NoteTag {
            name: t.name.clone(),
            from: t.from,
            to: t.to,
            line: t.line,
            form: if bracketed {
                TagForm::Bracketed
            } else {
                TagForm::Hash
            },
        });
    }
    for v in &lines.tag_values {
        tags.extend(property_tag_items(&v.value, v.offset, v.line, &|p| {
            hashes.contains(&p)
        }));
    }
}

/// Build one Block (without tree links) from a structural node.
fn build_block(node: &Node, ctx: &mut Ctx<'_, '_>) -> Block {
    let st = ctx.st;
    let mut block = block_shell(ctx, node);
    if matches!(node.kind, BlockKind::Code | BlockKind::Html) {
        let role = if node.kind == BlockKind::Code {
            LineRole::Code
        } else {
            LineRole::Text
        };
        block.text = note_slice(
            ctx,
            first_line_offset(node, Some(role)),
            code_text(st, node),
        );
        block.id = node.trailing_id.clone();
        return block;
    }
    if node.kind == BlockKind::Frontmatter
        && node.own.first().is_some_and(|l| l.role == LineRole::Code)
    {
        return block; // YAML: page-level only
    }

    let mut infos = classify_lines(st, node);
    let mut scan = mask_scanned_lines(st, &mut infos);
    // Links and tags; what starts inside a formula is part of the formula (SYNTAX §11), for the
    // tokens, properties and block ids of the lines too.
    let formulas = if node.kind == BlockKind::Table {
        cell_formulas(&scan)
    } else {
        block_formulas(&scan)
    };
    let inl = scan_inline(&scan.orig, &scan.masked, &scan.seg, &formulas);
    mask_formulas(&mut scan, &infos, &inl.formulas);
    let mut marker: Option<TaskMarker> = None;
    if node.kind == BlockKind::ListItem && infos.first().is_some_and(|i| i.cls == LineClass::Text) {
        let first = &infos[0];
        marker = match_task_marker_masked(
            st.text(&first.own.view),
            scan.line_masked(first),
            first.own.start,
        );
        if let Some(mk) = &marker {
            infos[0].extra.push((mk.from, mk.content_start));
        }
    }

    // Block id: `^id` on the first/last line, a standalone `^id` after the block, or `id::`.
    let mut caret_id = if node.kind == BlockKind::Frontmatter {
        String::new()
    } else {
        find_block_id(&scan, &mut infos)
    };
    if caret_id.is_empty() {
        caret_id = node.trailing_id.clone();
    }
    let lines = read_lines(
        st,
        node,
        &scan,
        &mut infos,
        marker.as_ref(),
        &mut block.properties,
        caret_id,
    );
    block.id = lines.id.clone();

    if ctx.tags.is_some() {
        collect_tags(&inl.tags, &lines, ctx);
    }
    if !inl.tags.is_empty() || !lines.extra_tags.is_empty() {
        let mut names: Vec<String> = inl.tags.iter().map(|t| t.name.clone()).collect();
        names.extend(lines.extra_tags.iter().cloned());
        block.tags = unique_tag_keys(&names);
    }
    ctx.links.extend(inl.links);

    let text = block_text(st, node, &infos, marker.as_ref());
    if let Some(mk) = &marker {
        // A one-line task's text is the block's.
        let task_text = if text.first == text.text {
            text.text.clone()
        } else {
            text.first.clone()
        };
        let mut task = build_task(mk, &infos, task_text, node.line);
        task_clock_from_drawers(ctx, &infos, &mut task);
        block.task = Some(Arc::new(task));
    }
    blocks_reminders_and_text(&infos, &mut block, text, ctx);
    block
}

fn blocks_reminders_and_text(
    infos: &[LineInfo<'_>],
    block: &mut Block,
    text: TextParts,
    ctx: &Ctx<'_, '_>,
) {
    block_reminders(infos, block, &text.text, ctx);
    block.text = note_slice(ctx, text.hint, text.text);
}

/// Wiki links / embeds written in YAML frontmatter values (`related: "[[Page]]"`).
fn frontmatter_links(fm: &FrontmatterBlock) -> Vec<Link> {
    let masked = mask_inline(
        &fm.yaml,
        MaskOptions {
            comments: true,
            html_comments: false,
        },
    );
    let mut links = scan_inline(
        &fm.yaml,
        &masked,
        &segments_for_text(&fm.yaml, fm.yaml_start, 1),
        &[],
    )
    .links;
    links.retain(|l| matches!(l.kind, LinkKind::Wiki | LinkKind::Embed));
    links
}

fn first_of<'p>(props: &'p Properties, a: &str, b: &str) -> &'p Value {
    props
        .get(a)
        .or_else(|| props.get(b))
        .unwrap_or(&Value::Null)
}
