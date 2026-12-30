//! Pure helpers of the block editor (`src/app/editor/blocktext.h`): how a block of a
//! [`BlockDocument`] is shown and edited inline, token edits for reminders / dates / recurrence,
//! slash command texts and the detection of autocompletion triggers while typing. Everything is
//! "text in → text out".
//!
//! Inline editing never shows the parts of a block's body that the delegate draws itself:
//! * the task marker of a list item (`[ ] `, `TODO `) — the delegate draws a checkbox;
//! * the opening and closing fence lines of code / calc / query / math blocks and the `---` lines
//!   of YAML frontmatter — the delegate draws a frame with the language label; a block id line
//!   (`^id`) and `key:: value` properties after a closing fence stay hidden with it.
//!
//! [`BlockShape`] describes that split: `body = body[..edit_offset] + edit_text +
//! body[len - edit_suffix..]`.
//!
//! Text is UTF-8 and every position is a byte offset (R5). The links of the rendered text
//! (`date:FROM-TO`, the InlineRenderer's hrefs) keep the C++'s UTF-16 ranges: [`token_chip`]
//! reads them as such.
//!
//! # Where it matches Qt on purpose
//!
//! * `QString::trimmed` / `simplified` / `isSpace`: Unicode White_Space ([`str::trim`],
//!   [`brulion_qt::simplified`]).
//! * The patterns compiled with plain `QRegularExpression` (no Unicode properties: [`plain_text_of`],
//!   [`table_cell_lines`]) read `\s` and `\d` as ASCII; those built with `text::unicodeRegex`
//!   ([`completion_trigger_at`]) as Unicode. PCRE's `$` also matches before a final "\n"
//!   ([`query_info`]'s filters).
//! * Case-insensitive comparisons (`Qt::CaseInsensitive`) fold case as Qt does
//!   ([`brulion_qt::ends_with_ignoring_case`]): `x.ſvg` is a drawing.
//! * [`plain_text_of`]'s limit and the `QVariant` conversions of [`vault_config_from_map`] are
//!   Qt's: the limit counts UTF-16 units, numbers convert as `QVariant::toInt`.
//! * [`only_embeds`] and [`retarget_web_picture`] edit the text in UTF-16 units, as the C++ does:
//!   overlapping links (a picture inside a picture's alt text) give the same text as the C++.
//!
//! # Differences (pinned by tests)
//!
//! * Positions are byte offsets. [`snap_to_character`] clamps to the text's length and moves a
//!   position inside a character to the character's end (the C++: off the middle of a surrogate
//!   pair).
//! * [`TextDelta::between`] and the common ends of [`restore_line_endings`] / [`source_edit_of`]
//!   never split a character (the C++ may split a surrogate pair of two emoji sharing their high
//!   half; the texts these functions return are the same).
//! * [`plain_text_of`] cut at its limit never keeps half of a surrogate pair (the C++ keeps a lone
//!   high surrogate before the "…", which UTF-8 cannot hold; the white space before it stays, as in
//!   the C++).
//! * [`source_edit_of`] returns `None` for a position inside a character.
//! * Maps of the C++ (`QVariantMap`) are typed structs; the C++'s `tokenRefToMap` /
//!   `tokenRefFromMap` and `CompletionTrigger::toMap` / `fromMap` are not needed (the struct is
//!   the value).
//! * [`query_info`] takes the index's answer ("does this query have a view?") as a parameter, and
//!   [`filter_slash_commands`] the commands this build cannot run (the C++'s global
//!   `setUnavailableSlashCommands`).

use std::sync::LazyLock;

use brulion_markdown::{
    BlockDocument, BlockEntry, BlockKind, Heading, Link, LinkKind, NOTE_MODE_KEY, PageProperty,
    TaskStatus, TokenKind, TokenRef, Value, block_priority, block_recurrence, extract_inline,
    find_frontmatter, find_tokens, journal_link_at, markdown_destination, mask_inline_code,
    match_property_line, match_task_marker, parse_note_mode, parse_yaml_with_keys, priority_name,
    property_source_name, property_type_name, read_page_properties, standalone_block_id,
    strip_inline_markup, strip_tokens, token_at, token_ref_at,
};
use brulion_text::{Line, is_word_char, split_lines};
use brulion_util::strings::utf16_len;
use regex::Regex;

pub use brulion_markdown::{
    date_token_at, find_first_line_token, replace_token_range, set_first_line_token,
    set_reminder_alarm, set_token_date, shifted_spec,
};

// ---------------------------------------------------------------------------------------------
// Small text helpers
// ---------------------------------------------------------------------------------------------

/// The largest character boundary of `s` at or before `i` (clamped to its length).
fn floor_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// `QString::left(n)` in bytes (a cut inside a character is moved before it).
fn left(s: &str, n: usize) -> &str {
    &s[..floor_boundary(s, n)]
}

/// `QString::right(n)` in bytes (all of `s` when `n` is its length or more).
fn right(s: &str, n: usize) -> &str {
    if n >= s.len() {
        return s;
    }
    let mut start = s.len() - n;
    while !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

/// `QString::mid(pos, n)` in bytes.
fn mid(s: &str, pos: usize, n: usize) -> &str {
    let from = floor_boundary(s, pos);
    let to = floor_boundary(s, pos.saturating_add(n));
    &s[from..to.max(from)]
}

fn first_line_of(body: &str) -> &str {
    body.find('\n').map_or(body, |nl| &body[..nl])
}

fn is_space_or_tab(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// Nothing but spaces and tabs (or nothing at all).
fn is_blank(s: &str) -> bool {
    s.bytes().all(is_space_or_tab)
}

/// The index after the spaces and tabs `line` starts with.
fn indent_end(line: &str) -> usize {
    line.bytes().take_while(|&c| is_space_or_tab(c)).count()
}

/// The length of the run of `marker` at byte `from` of `line`.
fn marker_run(line: &str, from: usize, marker: u8) -> usize {
    line.as_bytes()
        .get(from..)
        .map_or(0, |rest| rest.iter().take_while(|&&c| c == marker).count())
}

fn repeat_marker(marker: char, n: usize) -> String {
    std::iter::repeat_n(marker, n).collect()
}

/// `QString::toLower()`.
fn lower(s: &str) -> String {
    brulion_util::unicode::to_lower(s)
}

/// The byte offset of UTF-16 position `units` in `s`; `None` past the end or inside a character.
fn byte_of_utf16(s: &str, units: usize) -> Option<usize> {
    let mut u = 0;
    for (i, c) in s.char_indices() {
        if u == units {
            return Some(i);
        }
        if u > units {
            return None;
        }
        u += c.len_utf16();
    }
    (u == units).then_some(s.len())
}

// ---------------------------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------------------------

/// The delegate a block is shown with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlockView {
    #[default]
    /// Paragraphs and list items: rich text.
    Text,
    /// ATX headings, also a list item's "## …".
    Heading,
    /// Fenced code of any other language.
    Code,
    /// ```` ```calc ````: a calculation.
    Calc,
    /// ```` ```query ````, ```` ```dataview ````, ```` ```base ````: a query's results.
    Query,
    /// ```` ```math ````, ```` ```latex ````, ```` ```tex ````: a formula.
    Math,
    /// ```` ```mermaid ````: a diagram.
    Mermaid,
    /// ```` ```chart ````: a chart of a table.
    Chart,
    /// A GFM table.
    Table,
    /// A block quote.
    Quote,
    /// An Obsidian callout (`> [!note]`).
    Callout,
    /// A thematic break (`---`).
    Rule,
    /// YAML frontmatter or `key:: value` page properties.
    Frontmatter,
    /// An HTML block.
    Html,
    /// A ```` ```view ```` block: an extension's view in the page (docs/SYNTAX.md §13 "View
    /// blocks").
    View,
}

/// "text", "heading", "code", "calc", "query", "math", "mermaid", "chart", "table", "quote",
/// "callout", "rule", "frontmatter", "html", "view" (the `view` role of BlockListModel).
pub fn view_name(view: BlockView) -> &'static str {
    match view {
        BlockView::Text => "text",
        BlockView::Heading => "heading",
        BlockView::Code => "code",
        BlockView::Calc => "calc",
        BlockView::Query => "query",
        BlockView::Math => "math",
        BlockView::Mermaid => "mermaid",
        BlockView::Chart => "chart",
        BlockView::Table => "table",
        BlockView::Quote => "quote",
        BlockView::Callout => "callout",
        BlockView::Rule => "rule",
        BlockView::Frontmatter => "frontmatter",
        BlockView::Html => "html",
        BlockView::View => "view",
    }
}

/// "listItem", "paragraph", "heading", "code", "table", "quote", "callout", "rule", "html",
/// "frontmatter" (the `kind` role).
pub fn kind_name(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::ListItem => "listItem",
        BlockKind::Paragraph => "paragraph",
        BlockKind::Heading => "heading",
        BlockKind::Code => "code",
        BlockKind::Table => "table",
        BlockKind::Quote => "quote",
        BlockKind::Callout => "callout",
        BlockKind::Rule => "rule",
        BlockKind::Html => "html",
        BlockKind::Frontmatter => "frontmatter",
    }
}

/// "todo", "doing", "done", "cancelled", "deferred"; "" for none.
pub fn task_status_name(status: Option<TaskStatus>) -> &'static str {
    match status {
        None => "",
        Some(TaskStatus::Todo) => "todo",
        Some(TaskStatus::Doing) => "doing",
        Some(TaskStatus::Done) => "done",
        Some(TaskStatus::Cancelled) => "cancelled",
        Some(TaskStatus::Deferred) => "deferred",
    }
}

/// The status [`task_status_name`] names (also "canceled"); `None` for anything else.
pub fn task_status_from_name(name: &str) -> Option<TaskStatus> {
    match name {
        "todo" => Some(TaskStatus::Todo),
        "doing" => Some(TaskStatus::Doing),
        "done" => Some(TaskStatus::Done),
        "cancelled" | "canceled" => Some(TaskStatus::Cancelled),
        "deferred" => Some(TaskStatus::Deferred),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Fences
// ---------------------------------------------------------------------------------------------

/// A fenced code block body (```` ```lang ```` … ```` ``` ````, also `~~~`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fence {
    /// "```calc"
    pub open_line: String,
    /// The line closing the fence ("```"); empty when the fence is not closed.
    pub close_line: String,
    /// First word of the info string, lower-case ("calc", "query", "js").
    pub lang: String,
    /// Lines between the fence lines joined by '\n' (when the fence is not closed: every line
    /// after the opening one).
    pub inner: String,
    /// Lines after the closing fence joined by '\n' (a block's `^id` line, `key:: value`
    /// properties, more text of a list item); "" when none.
    pub after: String,
    /// Byte index of `inner` in the body.
    pub inner_offset: usize,
    /// '`' or '~'.
    pub marker: char,
    /// Number of markers in the opening fence.
    pub length: usize,
    /// A closing fence line was found.
    pub closed: bool,
    /// `after` holds nothing but blank lines, standalone `^id` lines and `key:: value` properties.
    pub only_metadata_after: bool,
}

/// An opening code fence line (markdown's fenceOpen()): 3+ backticks or tildes after any spaces
/// and tabs; a backtick fence's info string has no backtick. The fence character and the run.
fn opening_fence(line: &str) -> Option<(char, usize)> {
    let k = indent_end(line);
    let marker = *line.as_bytes().get(k)?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let n = marker_run(line, k, marker);
    if n < 3 || (marker == b'`' && line[k + n..].contains('`')) {
        return None;
    }
    Some((char::from(marker), n))
}

/// The run length when `line` is a closing fence of `marker` (spaces and tabs before and after a
/// run of 3+ markers and nothing else — a no-break space makes it a code line), else 0.
fn closing_fence_run(line: &str, marker: char) -> usize {
    let k = indent_end(line);
    let run = marker_run(line, k, marker as u8);
    if run >= 3 && is_blank(&line[k + run..]) {
        run
    } else {
        0
    }
}

/// Lines a code block keeps hidden after its closing fence: blank lines, a standalone block id
/// (`^kod123`) and `key:: value` properties, indented by spaces and tabs only.
fn is_metadata_line(line: &str) -> bool {
    let t = &line[indent_end(line)..];
    t.is_empty() || !standalone_block_id(t).is_empty() || match_property_line(t).is_some()
}

/// The fence when the body's first line opens a fenced code block (3+ backticks or tildes at any
/// indentation; a backtick fence's info string has no backtick). It is closed by the first later
/// line that is a closing fence — the same character, at least as many, nothing else but spaces
/// and tabs around it — exactly where the core parser ends the block.
pub fn parse_fence(body: &str) -> Option<Fence> {
    let lines = split_lines(body);
    let first = lines[0].text;
    let (marker, length) = opening_fence(first)?;
    let info = first[indent_end(first) + length..].trim();
    let mut lang = lower(info.split(' ').find(|w| !w.is_empty()).unwrap_or(""));
    // Strip attribute braces of "{.lang}" style info strings.
    if lang.starts_with('{') {
        lang.clear();
    }
    let mut f = Fence {
        open_line: first.to_owned(),
        close_line: String::new(),
        lang,
        inner: String::new(),
        after: String::new(),
        inner_offset: if lines.len() > 1 {
            lines[1].start
        } else {
            first.len()
        },
        marker,
        length,
        closed: false,
        only_metadata_after: true,
    };
    // The first closing line ends the block, as in the core parser: lines after it are not code.
    let mut inner: Vec<&str> = Vec::new();
    let mut after: Vec<&str> = Vec::new();
    for line in &lines[1..] {
        let line = line.text;
        if f.closed {
            after.push(line);
            f.only_metadata_after = f.only_metadata_after && is_metadata_line(line);
        } else if closing_fence_run(line, f.marker) >= f.length {
            f.closed = true;
            f.close_line = line.to_owned();
        } else {
            inner.push(line);
        }
    }
    f.inner = inner.join("\n");
    f.after = after.join("\n");
    Some(f)
}

/// A fence still open after the last of `lines`.
struct OpenFence {
    marker: char,
    length: usize,
    line: usize,
}

/// The line closing the display formula that `lines[k]` opens (the core parser's rule, SYNTAX
/// §11): a line that is only `$$` runs to the next line that is only `$$` unless a blank line
/// comes first.
fn display_math_end(lines: &[Line<'_>], k: usize) -> Option<usize> {
    if lines[k].text.trim() != "$$" {
        return None;
    }
    for (j, line) in lines.iter().enumerate().skip(k + 1) {
        if is_blank(line.text) {
            return None;
        }
        if line.text.trim() == "$$" {
            return Some(j);
        }
    }
    None
}

/// Scans `lines` like the core parser: an opening fence line outside a fence (and outside a
/// display formula), the first matching closing line inside one.
fn open_fence_at_end(lines: &[Line<'_>]) -> Option<OpenFence> {
    let mut open: Option<OpenFence> = None;
    let mut i = 0;
    while i < lines.len() {
        if let Some(o) = &open {
            if closing_fence_run(lines[i].text, o.marker) >= o.length {
                open = None;
            }
        } else if let Some(end) = display_math_end(lines, i) {
            i = end;
        } else if let Some((marker, length)) = opening_fence(lines[i].text) {
            open = Some(OpenFence {
                marker,
                length,
                line: i,
            });
        }
        i += 1;
    }
    open
}

/// The closing fence line `body` lacks when it ends inside a fenced code block opened in it
/// (```` ``` ```` for "Text\n```js\ncode"), found line by line like the core parser does (a
/// fence-like line inside a display formula between `$$` lines is formula); "" when every fence
/// in it is closed.
pub fn missing_closing_fence(body: &str) -> String {
    open_fence_at_end(&split_lines(body))
        .map_or_else(String::new, |o| repeat_marker(o.marker, o.length))
}

/// The body block `entry` gets when the editor leaves it while it is only an opening fence line
/// ("```js" typed without Enter): that line and its closing fence, so the saved page never runs
/// the code on into the blocks after it. "" for any other block (a closed or multi-line fence, a
/// task's text "[ ] ```js", a quote).
pub fn lone_fence_closed(entry: &BlockEntry) -> String {
    if (entry.kind != BlockKind::Code && entry.kind != BlockKind::ListItem)
        || entry.body.contains('\n')
        || entry.body.contains('\r')
    {
        return String::new();
    }
    // One line: an opening fence there is never closed.
    opening_fence(&entry.body).map_or_else(String::new, |(marker, n)| {
        format!("{}\n{}", entry.body, repeat_marker(marker, n))
    })
}

/// Whether the lone opening fence of block `row` of `doc` ([`lone_fence_closed`]) would take the
/// blocks after it into its code when the file is read again: everything after a top-level
/// block, the children of a list item.
pub fn lone_fence_runs_on(doc: &BlockDocument, row: usize) -> bool {
    if row + 1 >= doc.count() {
        return false;
    }
    doc.at(row).kind != BlockKind::ListItem || doc.has_children(row)
}

/// The views of fenced code (code, calc, query, math, mermaid, chart, view): their fence lines
/// are hidden.
fn is_fenced_view(view: BlockView) -> bool {
    matches!(
        view,
        BlockView::Code
            | BlockView::Calc
            | BlockView::Query
            | BlockView::Math
            | BlockView::Mermaid
            | BlockView::Chart
            | BlockView::View
    )
}

/// A fence line rewritten to `length` markers, keeping its indentation and info string.
fn fence_line_with_length(line: &str, marker: char, length: usize) -> String {
    let start = indent_end(line);
    let end = start + marker_run(line, start, marker as u8);
    format!(
        "{}{}{}",
        &line[..start],
        repeat_marker(marker, length),
        &line[end..]
    )
}

/// The longest run of `marker` on a line of `inner` that would close a fence of that length or
/// shorter; the opening fence has to be longer.
fn longest_closing_fence(inner: &str, marker: char) -> usize {
    split_lines(inner)
        .iter()
        .map(|l| closing_fence_run(l.text, marker))
        .max()
        .unwrap_or(0)
}

/// `body`, the edited text of a block that was `before`, without a fence left open at its end.
/// Fence lines typed in a text block behave as a pair: an opening fence made longer lengthens the
/// closing fence after it on the last line; a removed opening fence removes the closing fence on
/// the last line; otherwise a closing fence is appended.
fn with_fence_closed(body: &str, before: &str) -> String {
    let lines = split_lines(body);
    let Some(open) = open_fence_at_end(&lines) else {
        return body.to_owned();
    };
    let last = lines.len() - 1;
    if closing_fence_run(lines[last].text, open.marker) > 0 {
        let delta = TextDelta::between(before, body);
        let last_line_kept = delta.from + delta.inserted.len() < lines[last].start;
        if open.line < last && last_line_kept {
            return format!(
                "{}{}",
                &body[..lines[last].start],
                fence_line_with_length(lines[last].text, open.marker, open.length)
            );
        }
        if open.line == last
            && last > 0
            && missing_closing_fence(before).is_empty()
            && (last_line_kept || lines.len() < split_lines(before).len())
        {
            return body[..lines[last - 1].start + lines[last - 1].text.len()].to_owned();
        }
    }
    format!("{body}\n{}", repeat_marker(open.marker, open.length))
}

// ---------------------------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------------------------

/// How a block is shown and which part of its body is edited inline.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockShape {
    /// The delegate the block is shown with.
    pub view: BlockView,
    /// Headings, also "# " list items (Logseq).
    pub heading_level: usize,
    /// Code language ("calc", "query", …).
    pub lang: String,
    /// Body bytes hidden before the edit text.
    pub edit_offset: usize,
    /// Body bytes hidden after the edit text.
    pub edit_suffix: usize,
    /// The text edited inline.
    pub edit_text: String,
    /// The task status (a list item's marker; a parsed block's own).
    pub task: Option<TaskStatus>,
    /// "note", "tip", "warning", … (callouts).
    pub callout_type: String,
    /// "> [!note]-"
    pub callout_folded: bool,
}

/// "# Title" / "### T" at the start of a text (ATX heading marker followed by a space or end).
fn atx_level(line: &str) -> usize {
    let b = line.as_bytes();
    let mut k = 0;
    while k < b.len() && k < 3 && b[k] == b' ' {
        k += 1;
    }
    let mut level = 0;
    while k < b.len() && b[k] == b'#' && level < 7 {
        level += 1;
        k += 1;
    }
    if level == 0 || level > 6 {
        return 0;
    }
    if k < b.len() && !is_space_or_tab(b[k]) {
        return 0;
    }
    level
}

/// "> [!note]- Title" → (type, folded): `^[ ]{0,3}>[ \t]?\[!([A-Za-z0-9_-]+)\]([+-]?)`.
fn callout_header(line: &str) -> Option<(String, bool)> {
    let b = line.as_bytes();
    let mut k = 0;
    while k < b.len() && k < 3 && b[k] == b' ' {
        k += 1;
    }
    if b.get(k) != Some(&b'>') {
        return None;
    }
    k += 1;
    if b.get(k).is_some_and(|&c| is_space_or_tab(c)) {
        k += 1;
    }
    if b.get(k..k + 2) != Some(b"[!") {
        return None;
    }
    k += 2;
    let start = k;
    while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_' || b[k] == b'-') {
        k += 1;
    }
    if k == start || b.get(k) != Some(&b']') {
        return None;
    }
    let kind = line[start..k].to_ascii_lowercase();
    Some((kind, b.get(k + 1) == Some(&b'-')))
}

fn all_lines_quoted(body: &str) -> bool {
    split_lines(body).iter().all(|l| {
        let t = l.text.trim();
        t.is_empty() || t.starts_with('>')
    })
}

fn looks_like_table(body: &str) -> bool {
    if !body.contains('|') {
        return false; // most list items: no lines to split
    }
    let lines = split_lines(body);
    lines.len() >= 2
        && lines[0].text.contains('|')
        && brulion_calc::parse_delimiter_row(lines[1].text).is_some()
        && brulion_calc::parse_table(body).is_some()
}

/// Shape of a block entry (list items, paragraphs, headings, code, tables, quotes, …). List items
/// whose body is a fence, a table, a heading or a quote (Logseq style "- ```calc") get the
/// matching view.
pub fn shape_of(e: &BlockEntry) -> BlockShape {
    let mut s = BlockShape {
        task: e.task_status,
        edit_text: e.body.clone(),
        heading_level: e.heading_level,
        lang: e.lang.clone(),
        ..BlockShape::default()
    };
    let fenced = |s: &mut BlockShape, f: &Fence| {
        s.lang = f.lang.clone();
        // ```math / ```latex / ```tex: a formula; ```mermaid: a diagram; ```chart: a chart;
        // ```dataview / ```base: shown like ```query; ```view: an extension's view.
        s.view = match f.lang.as_str() {
            "math" | "latex" | "tex" => BlockView::Math,
            "calc" => BlockView::Calc,
            "query" | "dataview" | "base" => BlockView::Query,
            "mermaid" => BlockView::Mermaid,
            "chart" => BlockView::Chart,
            "view" => BlockView::View,
            _ => BlockView::Code,
        };
        s.edit_offset = f.inner_offset;
        if f.closed && !f.only_metadata_after {
            // More text after the closing fence: everything after the opening line is edited as
            // it is — the closing fence included, never widened (body_with_edit_text()).
            s.edit_text = e.body[floor_boundary(&e.body, f.inner_offset)..].to_owned();
            s.edit_suffix = 0;
            return;
        }
        s.edit_text = f.inner.clone();
        // Body = open + '\n' + inner + '\n' + close + after ("```\n```": no inner line at all).
        s.edit_suffix = e.body.len().saturating_sub(f.inner_offset + f.inner.len());
    };
    // A lone opening fence ("```calc" being typed) stays text until Enter turns it into a block.
    let lone = |f: &Fence| !f.closed && !e.body.contains('\n');
    match e.kind {
        BlockKind::Heading => {
            s.view = BlockView::Heading;
            return s;
        }
        BlockKind::Code => {
            match parse_fence(&e.body) {
                None => s.view = BlockView::Code,
                Some(f) if lone(&f) => s.view = BlockView::Text,
                Some(f) => fenced(&mut s, &f),
            }
            return s;
        }
        BlockKind::Table => {
            s.view = BlockView::Table;
            return s;
        }
        BlockKind::Quote => {
            s.view = BlockView::Quote;
            return s;
        }
        BlockKind::Callout => {
            s.view = BlockView::Callout;
            if let Some((kind, folded)) = callout_header(first_line_of(&e.body)) {
                s.callout_type = kind;
                s.callout_folded = folded;
            }
            return s;
        }
        BlockKind::Rule => {
            s.view = BlockView::Rule;
            return s;
        }
        BlockKind::Html => {
            s.view = BlockView::Html;
            return s;
        }
        BlockKind::Frontmatter => {
            s.view = BlockView::Frontmatter;
            let lines = split_lines(&e.body);
            if lines.len() >= 2 && lines[0].text.trim() == "---" {
                let last = lines[lines.len() - 1].text.trim();
                let closed = last == "---" || last == "...";
                s.edit_offset = lines[0].text.len() + 1;
                let inner_end = if closed {
                    lines[lines.len() - 1].start - usize::from(lines.len() > 2)
                } else {
                    e.body.len()
                };
                if closed && lines.len() == 2 {
                    // "---\n---": empty YAML.
                    s.edit_offset = lines[0].text.len();
                    s.edit_text.clear();
                    s.edit_suffix = e.body.len() - s.edit_offset;
                } else {
                    s.edit_text = mid(
                        &e.body,
                        s.edit_offset,
                        inner_end.saturating_sub(s.edit_offset),
                    )
                    .to_owned();
                    s.edit_suffix = e
                        .body
                        .len()
                        .saturating_sub(s.edit_offset + s.edit_text.len());
                }
            }
            return s;
        }
        BlockKind::Paragraph => {
            s.view = BlockView::Text;
            return s;
        }
        BlockKind::ListItem => {}
    }

    // List items: the body may itself be a fence, a table, a heading, a quote or a callout
    // (Logseq writes everything inside list items).
    if let Some(f) = parse_fence(&e.body)
        && !lone(&f)
    {
        fenced(&mut s, &f);
        return s;
    }
    if looks_like_table(&e.body) {
        s.view = BlockView::Table;
        return s;
    }
    let first = first_line_of(&e.body);
    if first.trim().starts_with('>') && all_lines_quoted(&e.body) {
        if let Some((kind, folded)) = callout_header(first) {
            s.view = BlockView::Callout;
            s.callout_type = kind;
            s.callout_folded = folded;
        } else {
            s.view = BlockView::Quote;
        }
        return s;
    }
    if let Some(marker) = match_task_marker(&e.body, 0) {
        s.task = Some(marker.status);
        s.edit_offset = marker.content_start;
        s.edit_text = e.body[marker.content_start..].to_owned();
    }
    let level = atx_level(first_line_of(&s.edit_text));
    if level > 0 {
        s.view = BlockView::Heading;
        s.heading_level = level;
    }
    s
}

/// The block's text has a date that files a task (docs/SYNTAX.md §5): a 📅 due or ⏳ scheduled
/// token, or a Logseq `SCHEDULED:` / `DEADLINE:` line — tokens inside inline code do not count.
pub fn has_filing_date(body: &str) -> bool {
    find_tokens(&mask_inline_code(body)).iter().any(|t| {
        matches!(
            t.kind,
            TokenKind::Due | TokenKind::Scheduled | TokenKind::Planning
        )
    })
}

/// The new body for `edit_text` (the inverse of [`shape_of`]'s `edit_text`): the hidden prefix
/// and suffix of the current body are kept; the unchanged edit text gives the body itself. A task
/// marker without a trailing space gets one when text follows it. The result stays one block in
/// the saved file:
/// * in a closed code block a line that would close it is code — the hidden opening and closing
///   fences are widened past it;
/// * a fence the edit leaves open at the end of the block is closed, so the code never runs on
///   into the blocks after it: a closing fence is appended, or the one on the last line follows
///   its opening fence (lengthened with it, removed with it). Not for a body that is just an
///   opening fence line or that ended inside an open fence already.
pub fn body_with_edit_text(e: &BlockEntry, edit_text: &str) -> String {
    let s = shape_of(e);
    if edit_text == s.edit_text {
        return e.body.clone(); // nothing edited: no hidden byte is rewritten either
    }
    let mut head = left(&e.body, s.edit_offset).to_owned();
    let mut tail = right(&e.body, s.edit_suffix).to_owned();
    let mut out;
    if is_fenced_view(s.view) || s.view == BlockView::Frontmatter {
        // Every line typed between the hidden fences is code: widen the opening and closing
        // fence past the longest line that would close them. Only a fence hidden as closed.
        if let Some(f) = parse_fence(&e.body)
            && f.closed
            && f.only_metadata_after
        {
            let needed = longest_closing_fence(edit_text, f.marker) + 1;
            if needed > f.length {
                // head = the opening line + '\n'; tail = ['\n'] + the closing line + ['\n' + after].
                head = format!(
                    "{}{}",
                    fence_line_with_length(&f.open_line, f.marker, needed),
                    head.get(f.open_line.len()..).unwrap_or("")
                );
                if closing_fence_run(&f.close_line, f.marker) < needed {
                    let at = usize::from(tail.starts_with('\n'));
                    tail = format!(
                        "{}{}{}",
                        &tail[..at],
                        fence_line_with_length(&f.close_line, f.marker, needed),
                        tail.get(at + f.close_line.len()..).unwrap_or("")
                    );
                }
            }
        }
        // Keep the hidden fence lines on lines of their own.
        if !head.is_empty() && !head.ends_with('\n') {
            head.push('\n');
        }
        out = head + edit_text;
        if !tail.is_empty() {
            if !tail.starts_with('\n') {
                out.push('\n');
            }
            out.push_str(&tail);
        }
    } else {
        if !head.is_empty()
            && !edit_text.is_empty()
            && !head.ends_with(' ')
            && !head.ends_with('\t')
        {
            head.push(' ');
        }
        out = head + edit_text + &tail;
    }
    // A fence this edit leaves open is closed (with_fence_closed()). Not for a lone opening
    // fence line, for a body that ended inside an open fence already, frontmatter or HTML.
    if s.view != BlockView::Frontmatter
        && s.view != BlockView::Html
        && out.contains('\n')
        && (!e.body.contains('\n') || missing_closing_fence(&e.body).is_empty())
    {
        out = with_fence_closed(&out, &e.body);
    }
    out
}

/// Body without the leading task marker (and its spacing); unchanged when there is none.
pub fn without_task_marker(e: &BlockEntry) -> String {
    if e.kind != BlockKind::ListItem {
        return e.body.clone();
    }
    match match_task_marker(&e.body, 0) {
        Some(marker) => e.body[marker.content_start..].to_owned(),
        None => e.body.clone(),
    }
}

/// The headings of `doc` in order, for `find_heading` / `unique_heading_fragment`: each block
/// shown as a heading ("## …", also a Logseq "- ## …" item) with its level, its heading line as
/// written (without a list item's marker or task checkbox) and its document line.
pub fn document_headings(doc: &BlockDocument) -> Vec<Heading> {
    document_headings_with_rows(doc).0
}

/// [`document_headings`] and the rows of the headings (the C++'s `rows` out-parameter).
pub fn document_headings_with_rows(doc: &BlockDocument) -> (Vec<Heading>, Vec<usize>) {
    let mut out = Vec::new();
    let mut rows = Vec::new();
    for i in 0..doc.count() {
        let s = shape_of(doc.at(i));
        if s.view != BlockView::Heading || s.heading_level == 0 {
            continue;
        }
        out.push(Heading {
            level: s.heading_level,
            text: first_line_of(&s.edit_text).to_owned(),
            line: doc.at(i).line,
        });
        rows.push(i);
    }
    (out, rows)
}

static PLAIN_HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?-u:\s){0,3}#{1,6}(?-u:\s)+").expect("pattern"));
static PLAIN_QUOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(^|\n)(?-u:\s)*>(?-u:\s)?(\[![^\]]*\][+-]?(?-u:\s)*)?").expect("pattern")
});
static PLAIN_PROPS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|\n)[A-Za-z0-9_-]+::[^\n]*").expect("pattern"));

/// Plain one-line text of a body for breadcrumbs, dialog context and accessibility: markers,
/// tokens, ids and Markdown punctuation of links removed, whitespace collapsed, at most
/// `max_length` UTF-16 units (… appended when cut; 0: no limit). The C++'s default is 80.
pub fn plain_text_of(e: &BlockEntry, max_length: usize) -> String {
    let s = shape_of(e);
    if s.view == BlockView::Rule {
        return "―".to_owned();
    }
    let t = if is_fenced_view(s.view) {
        s.edit_text
    } else {
        strip_tokens(&s.edit_text)
    };
    // Heading markers, quote markers; links, emphasis and code marks; property lines.
    let t = PLAIN_HEADING.replace(&t, "").into_owned();
    let t = PLAIN_QUOTE.replace_all(&t, "${1}").into_owned();
    let t = strip_inline_markup(&t);
    let t = PLAIN_PROPS.replace_all(&t, "${1}").into_owned();
    let t = brulion_qt::simplified(&t);
    if max_length > 0 && utf16_len(&t) > max_length {
        let cut = brulion_qt::left(&t, max_length - 1);
        // A cut inside a surrogate pair: the C++ keeps the lone high surrogate (lost when the text
        // becomes UTF-8), so nothing before it is trimmed.
        if utf16_len(cut) < max_length - 1 {
            return format!("{cut}…");
        }
        return format!("{}…", cut.trim());
    }
    t
}

// ---------------------------------------------------------------------------------------------
// Derived block data for special delegates
// ---------------------------------------------------------------------------------------------

/// One `key:value` filter of a query ([`QueryInfo::filters`]): the map
/// `{ key, value, negated }` of the C++.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryFilter {
    /// Lower-case.
    pub key: String,
    /// What follows `key:` (or `key::`).
    pub value: String,
    /// Written `-key:value`.
    pub negated: bool,
}

/// The `query` role (the C++'s map `{ source, filters, terms, view }`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryInfo {
    /// The query as written.
    pub source: String,
    /// The `key:value` words.
    pub filters: Vec<QueryFilter>,
    /// Words that are no filter; a quoted phrase without its quotes.
    pub terms: Vec<String>,
    /// "query" when the query has a `view:` (drawn as a database view), else "".
    pub view: String,
}

static QUERY_FILTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(-?)([\p{L}\p{N}_-]+)::?(.+)\n?\z").expect("pattern"));

/// The `query` role: the filters and terms of a query's source. `has_view` answers whether the
/// query parses with a view (the C++: `parseQuery(source)` holds a `Query` whose `view` is not
/// `QueryView::None`, the index module); it is asked only when the source names `view:` or
/// `widok:`.
pub fn query_info(source: &str, has_view: impl Fn(&str) -> bool) -> QueryInfo {
    let mut info = QueryInfo {
        source: source.to_owned(),
        ..QueryInfo::default()
    };
    let mut add_word = |w: &str| {
        if w.is_empty() {
            return;
        }
        if let Some(m) = QUERY_FILTER.captures(w) {
            info.filters.push(QueryFilter {
                key: lower(&m[2]),
                value: m[3].to_owned(),
                negated: !m[1].is_empty(),
            });
        } else if utf16_len(w) >= 2 && w.starts_with('"') && w.ends_with('"') {
            info.terms.push(w[1..w.len() - 1].to_owned());
        } else {
            info.terms.push(w.to_owned());
        }
    };
    // Words end at whitespace outside double quotes (a quoted phrase is one word).
    let mut quoted = false;
    let mut start = 0;
    for (i, c) in source.bytes().enumerate() {
        if c == b'"' {
            quoted = !quoted;
        } else if !quoted && matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
            add_word(&source[start..i]);
            start = i + 1;
        }
    }
    add_word(&source[start..]);
    if (brulion_qt::contains_ignoring_case(source, "view:")
        || brulion_qt::contains_ignoring_case(source, "widok:"))
        && has_view(source)
    {
        info.view = "query".to_owned();
    }
    info
}

/// One page property for the editor (the C++'s `pagePropertyMap`, keys in snake case; `type` is
/// `kind`): what [`PageProperty`] says, its type and source as names.
#[derive(Debug, Clone, PartialEq)]
pub struct PagePropertyMap {
    /// As written (YAML key unquoted).
    pub key: String,
    /// One line to show (lists joined with ", ").
    pub value: String,
    /// The type's name (`property_type_name`): the map's `type`.
    pub kind: String,
    /// "yaml" | "logseq".
    pub source: String,
    /// The typed value: text, number, bool, date text, the list of items.
    pub raw: Value,
    /// List: items as written; tags / aliases: names without '#'.
    pub items: Vec<String>,
    /// No value.
    pub empty: bool,
    /// The property can be edited safely.
    pub editable: bool,
    /// A text with line breaks.
    pub multiline: bool,
    /// A Logseq date written as `[[YYYY-MM-DD]]`.
    pub link_date: bool,
}

/// One page property as the panel shows it.
pub fn page_property_map(p: &PageProperty) -> PagePropertyMap {
    PagePropertyMap {
        key: p.key.clone(),
        value: p.text.clone(),
        kind: property_type_name(p.kind).to_owned(),
        source: property_source_name(p.source).to_owned(),
        raw: p.value.clone(),
        items: p.items.clone(),
        empty: p.empty,
        editable: p.editable,
        multiline: p.multiline,
        link_date: p.link_date,
    }
}

/// `properties` role of frontmatter blocks: [`page_property_map`] of each property of the YAML
/// frontmatter or `key:: value` page properties in `body`. The note mode key `brulion` of YAML
/// frontmatter is left out: the page header's mode toggle shows it.
pub fn frontmatter_properties(body: &str) -> Vec<PagePropertyMap> {
    read_page_properties(body)
        .items
        .iter()
        .map(page_property_map)
        .collect()
}

/// `propertiesInfo` role of frontmatter blocks (the C++'s map `{ source, editable, problem,
/// canAdd }`; an empty map is `None`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmatterPropertiesInfo {
    /// "yaml" | "logseq".
    pub source: String,
    /// Keys can be set and added safely.
    pub editable: bool,
    /// "" | "notMapping" | "indented".
    pub problem: String,
    /// A property can be added (as `editable`).
    pub can_add: bool,
}

/// The block of page properties in `body` (YAML first): its source, whether it can be edited and
/// its problem; `None` when there is none.
pub fn frontmatter_properties_info(body: &str) -> Option<FrontmatterPropertiesInfo> {
    let props = read_page_properties(body);
    let block = props.yaml.as_ref().or(props.logseq.as_ref())?;
    Some(FrontmatterPropertiesInfo {
        source: property_source_name(block.source).to_owned(),
        editable: block.editable,
        problem: block.problem.to_owned(),
        can_add: block.editable,
    })
}

/// The YAML frontmatter `body` (with its `---` lines) holds nothing but the note mode key
/// `brulion` — one line at column 0, blank lines aside — a block the editor does not show.
pub fn only_note_mode_key(body: &str) -> bool {
    if !body.trim().starts_with("---") {
        return false;
    }
    let mut content = body.to_owned();
    if !content.ends_with('\n') {
        content.push('\n');
    }
    let Some(fm) = find_frontmatter(&content) else {
        return false;
    };
    let mut lines = 0;
    for l in split_lines(&fm.yaml) {
        if l.text.trim().is_empty() {
            continue;
        }
        lines += 1;
        if lines > 1 || l.text.chars().next().is_some_and(char::is_whitespace) {
            return false;
        }
    }
    let (_, keys) = parse_yaml_with_keys(&fm.yaml);
    keys.len() == 1 && keys[0] == NOTE_MODE_KEY
}

// ---------------------------------------------------------------------------------------------
// Embeds
// ---------------------------------------------------------------------------------------------

/// One image or attachment embedded in a block body: `![[photo.png]]`, `![alt](assets/a.png)`,
/// or a picture from the internet `![alt](https://example.com/a.jpg)`, `![[https://…]]` (`web`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Embed {
    /// As written (as the parser reads it: without a `#fragment`).
    pub target: String,
    /// Alt text / alias.
    pub alt: String,
    /// A picture (by its extension, or any web picture).
    pub image: bool,
    /// An http(s) picture (`is_web_url`): always an image.
    pub web: bool,
    /// The fragment after '#' of an attachment's embed (`![[wykład.pdf#page=3]]`: "page=3");
    /// "" none.
    pub fragment: String,
}

/// A Markdown picture `![x](target)` the editor shows as an embed: a path (no URL scheme) or a
/// picture from the internet; other URLs (ftp:, data:) stay text.
fn shown_picture_target(target: &str) -> bool {
    if brulion_markdown::is_x_post_url(target)
        || brulion_markdown::is_youtube_url(target)
        || brulion_markdown::is_media_embed_url(target)
        || brulion_markdown::is_social_embed_url(target)
    {
        return false;
    }
    if brulion_webpicture::is_web_url(target) {
        return true;
    }
    // A URL scheme ("ftp:", "data:", "mailto:") — not a Windows drive ("C:\").
    let b = target.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'+' | b'-' | b'.')) {
        i += 1;
    }
    !(i > 1 && i < b.len() && b[i] == b':' && b[0].is_ascii_alphabetic())
}

fn is_attachment_target(target: &str) -> bool {
    let Some(dot) = target.rfind('.') else {
        return false;
    };
    let ext = &target[dot..];
    // An Obsidian Excalidraw plugin drawing is shown as its drawing, not as a page.
    !ext.contains('/')
        && (!brulion_qt::eq_ignoring_case(ext, ".md")
            || brulion_qt::ends_with_ignoring_case(target, ".excalidraw.md"))
}

fn is_image_extension(target: &str) -> bool {
    brulion_util::paths::is_picture_path(target)
}

/// An embed's target names a drawing file by its name (docs/SYNTAX.md §2 "Drawings"): `.svg`,
/// `.excalidraw`, `.excalidraw.md`.
pub fn is_drawing_target(target: &str) -> bool {
    brulion_qt::ends_with_ignoring_case(target, ".svg")
        || brulion_qt::ends_with_ignoring_case(target, ".excalidraw")
        || brulion_qt::ends_with_ignoring_case(target, ".excalidraw.md")
}

fn starts_with_bang(body: &str, link: &Link) -> bool {
    body.as_bytes().get(link.from) == Some(&b'!')
}

/// Attachment embeds of a body (embeds of pages and blocks are not included); Markdown pictures
/// with another URL scheme than http(s) are none — they stay text. `![[Szkic.excalidraw.md]]` is
/// an attachment embed (`image` false: the editor asks its host whether it is a drawing).
pub fn embeds_of(body: &str) -> Vec<Embed> {
    let mut out = Vec::new();
    for link in extract_inline(body, 0, 0).links {
        if link.kind == LinkKind::Embed
            && (brulion_markdown::is_x_post_url(&link.target)
                || brulion_markdown::is_youtube_url(&link.target)
                || brulion_markdown::is_media_embed_url(&link.target)
                || brulion_markdown::is_social_embed_url(&link.target))
        {
            continue;
        }
        if link.kind == LinkKind::Embed && brulion_webpicture::is_web_url(&link.target) {
            out.push(Embed {
                target: link.target,
                alt: link.display,
                image: true,
                web: true,
                fragment: String::new(),
            });
        } else if link.kind == LinkKind::Embed && is_attachment_target(&link.target) {
            out.push(Embed {
                image: is_image_extension(&link.target),
                target: link.target,
                alt: link.display,
                web: false,
                fragment: link.heading,
            });
        } else if link.kind == LinkKind::Markdown
            && starts_with_bang(body, &link)
            && shown_picture_target(&link.target)
        {
            let web = brulion_webpicture::is_web_url(&link.target);
            out.push(Embed {
                image: web || is_image_extension(&link.target),
                target: link.target,
                alt: link.display,
                web,
                fragment: if web { String::new() } else { link.heading },
            });
        }
    }
    out
}

/// The pictures from the internet a paste brought: those written in `pasted` that the page shows
/// now (`after`) and did not show before (`before`), in the paste's order, each once.
pub fn pasted_web_pictures<S: AsRef<str>>(pasted: &str, before: &[S], after: &[S]) -> Vec<String> {
    let has = |list: &[S], t: &str| list.iter().any(|s| s.as_ref() == t);
    let mut out: Vec<String> = Vec::new();
    for em in embeds_of(pasted) {
        if em.web && has(after, &em.target) && !has(before, &em.target) && !out.contains(&em.target)
        {
            out.push(em.target);
        }
    }
    out
}

/// The UTF-16 units of `s` (the C++'s `QString`).
fn utf16_of(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// `QString::replace(pos, len, with)` on UTF-16 units: nothing for `pos` past the end, `len`
/// cut at the end.
fn replace16(text: &mut Vec<u16>, pos: usize, len: usize, with: &[u16]) {
    if pos > text.len() {
        return;
    }
    let end = pos + len.min(text.len() - pos);
    text.splice(pos..end, with.iter().copied());
}

/// Links sorted by their start, last first (`std::ranges::sort(…, greater, &Link::from)`), with
/// their ranges in UTF-16 units of `body`.
fn links_from_the_end(body: &str) -> Vec<(Link, usize, usize)> {
    let mut links: Vec<(Link, usize, usize)> = extract_inline(body, 0, 0)
        .links
        .into_iter()
        .map(|l| {
            let from = utf16_len(&body[..l.from.min(body.len())]);
            let to = utf16_len(&body[..l.to.min(body.len())]);
            (l, from, to)
        })
        .collect();
    links.sort_by_key(|a| std::cmp::Reverse(a.0.from));
    links
}

/// True when the body consists of nothing but attachment embeds (and whitespace); with
/// `transclusions` also page, section and block embeds count ([`transclusions_of`]).
pub fn only_embeds(body: &str, transclusions: bool) -> bool {
    if !body.contains("![") && !body.contains("!((") {
        return false; // no embed at all: no need to scan
    }
    // Blank out the embeds from the end (in UTF-16 units, as the C++).
    let mut rest = utf16_of(body);
    let mut any = false;
    for (link, from, to) in links_from_the_end(body) {
        let web = brulion_webpicture::is_web_url(&link.target);
        let attachment = (link.kind == LinkKind::Embed
            && (is_attachment_target(&link.target) || web))
            || (link.kind == LinkKind::Markdown
                && starts_with_bang(body, &link)
                && shown_picture_target(&link.target));
        let transclusion = transclusions
            && ((link.kind == LinkKind::Embed
                && !is_attachment_target(&link.target)
                && !web
                && (!link.target.is_empty()
                    || !link.heading.is_empty()
                    || !link.block_id.is_empty()))
                || link.kind == LinkKind::BlockEmbed);
        if (!attachment && !transclusion) || to > rest.len() {
            continue;
        }
        rest.drain(from..to);
        any = true;
    }
    any && strip_tokens(&String::from_utf16_lossy(&rest))
        .trim()
        .is_empty()
}

/// The Markdown pictures `![alt](url)` of `body` whose destination is the web URL `url` pointed
/// at the vault path `path` instead (a downloaded picture): `![alt](assets/Mój%20kot.jpg)` — the
/// alt text, a title and `<…>` stay; spaces, parentheses, '%', '#', '<' and '>' of the path
/// percent-encoded; an embed `![[url|alias]]` becomes `![[path|alias]]`. `url` is the target as
/// the parser reads it; only the destination is replaced. `body` unchanged when it has none.
pub fn retarget_web_picture(body: &str, url: &str, path: &str) -> String {
    if url.is_empty() || path.is_empty() || !body.contains("![") {
        return body.to_owned();
    }
    let mut encoded = String::new();
    for c in path.chars() {
        match c {
            ' ' => encoded.push_str("%20"),
            '(' => encoded.push_str("%28"),
            ')' => encoded.push_str("%29"),
            '%' => encoded.push_str("%25"),
            '#' => encoded.push_str("%23"),
            '<' => encoded.push_str("%3C"),
            '>' => encoded.push_str("%3E"),
            c => encoded.push(c),
        }
    }
    let url16 = utf16_of(url);
    let path16 = utf16_of(path);
    let encoded16 = utf16_of(&encoded);
    // Replaced in UTF-16 units at the positions of `body`, as the C++ does.
    let mut out = utf16_of(body);
    for (link, from, _) in links_from_the_end(body) {
        if link.to > body.len() || link.target.trim() != url {
            continue;
        }
        let token = &body[link.from..link.to];
        if link.kind == LinkKind::Embed {
            // `![[https://…|alias]]`: the vault path as written in wiki links (not encoded).
            if let Some(at) = token.find(url) {
                let at = utf16_len(&token[..at]);
                if at >= 3 {
                    replace16(&mut out, from + at, url16.len(), &path16);
                }
            }
            continue;
        }
        if link.kind != LinkKind::Markdown || !starts_with_bang(body, &link) {
            continue;
        }
        // Exactly the destination the parser read; a destination with escapes as a whole.
        let Some(dest) = markdown_destination(token) else {
            continue;
        };
        let a = utf16_len(&token[..dest.from]);
        let b = utf16_len(&token[..dest.to]);
        replace16(&mut out, from + a, b - a, &encoded16);
    }
    String::from_utf16_lossy(&out)
}

/// Whether a block shown as `view` shows its embeds (text, headings, quotes, callouts): in code,
/// formulas, tables and HTML a picture is text, never shown, fetched or retargeted.
pub fn shows_embeds(view: BlockView) -> bool {
    matches!(
        view,
        BlockView::Text | BlockView::Heading | BlockView::Quote | BlockView::Callout
    )
}

/// What a [`Transclusion`] embeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransclusionKind {
    #[default]
    /// A whole page.
    Page,
    /// A section: a heading and what follows it.
    Heading,
    /// One block (by its id).
    Block,
}

/// A page, section or block embedded in a block body (docs/SYNTAX.md §2, "transclusion"):
/// `![[Page]]`, `![[Page#Heading]]`, `![[Page#^id]]`, same-page `![[#Heading]]` / `![[#^id]]`
/// and Logseq's vault-wide `!((id))`. Attachments (`![[photo.png]]`) are [`Embed`]s instead.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Transclusion {
    /// What is embedded.
    pub kind: TransclusionKind,
    /// Page as written ("" = this page; empty for `!((id))`).
    pub target: String,
    /// Heading: the heading text after '#'.
    pub heading: String,
    /// Block: the id (without '^').
    pub block_id: String,
    /// Alias after '|'.
    pub display: String,
    /// Written `!((id))`: the id is looked up in the whole vault.
    pub block_ref: bool,
}

/// Transclusions of a body in order (inline code and comments are skipped).
pub fn transclusions_of(body: &str) -> Vec<Transclusion> {
    let mut out = Vec::new();
    if !body.contains("![[") && !body.contains("!((") {
        return out;
    }
    for link in extract_inline(body, 0, 0).links {
        let mut t = Transclusion::default();
        if link.kind == LinkKind::BlockEmbed {
            if link.block_id.is_empty() {
                continue;
            }
            t.kind = TransclusionKind::Block;
            t.block_id = link.block_id;
            t.block_ref = true;
        } else if link.kind == LinkKind::Embed
            && !is_attachment_target(&link.target)
            && !brulion_webpicture::is_web_url(&link.target)
        {
            t.target = link.target;
            t.display = link.display;
            if !link.block_id.is_empty() {
                t.kind = TransclusionKind::Block;
                t.block_id = link.block_id;
            } else if !link.heading.is_empty() {
                t.kind = TransclusionKind::Heading;
                t.heading = link.heading;
            } else if t.target.is_empty() {
                continue; // "![[#]]"
            }
        } else {
            continue;
        }
        out.push(t);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Token chips
// ---------------------------------------------------------------------------------------------

/// What the menu of a token link needs (DateChipMenu): the C++'s `tokenChip` map, keys in snake
/// case. Keys the C++ leaves out of the map are `None`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TokenChip {
    /// The token's range in the body (bytes).
    pub from: usize,
    /// The end of the token's range in the body (bytes).
    pub to: usize,
    /// "due" | "scheduled" | "start" | "created" | "done" | "cancelled" | "reminder" |
    /// "recurrence" | "priority" | "day".
    pub kind: String,
    /// "YYYY-MM-DD" or "YYYY-MM-DD HH:mm" (tokens with a date and day links).
    pub at: Option<String>,
    /// "YYYY-MM-DD" (tokens with a date and day links).
    pub date: Option<String>,
    /// "HH:mm", "" without one.
    pub time: Option<String>,
    /// An alarm (⏰!).
    pub alarm: bool,
    /// Canonical: the 🔁 token's, for a reminder the block's; "" = none.
    pub rule: String,
    /// Name: the token's, for a reminder the block's.
    pub priority: String,
    /// A Logseq priority.
    pub logseq: bool,
    /// The block is a task (as the caller says).
    pub is_task: bool,
    /// A day link's target as written.
    pub target: Option<String>,
    /// The token across copies of the block (not for day links). The C++'s map `ref`.
    pub token_ref: Option<TokenRef>,
}

static CHIP_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(date|reminder|recur|prio|day):([0-9]+)-([0-9]+)\n?\z").expect("pattern")
});

/// What the menu of a token link needs: the `date:`, `reminder:`, `recur:`, `prio:` or `day:`
/// link `url` of a block's rendered text, read in `body`. The link's range is in UTF-16 units of
/// the rendered text (as the InlineRenderer's hrefs), which starts at byte `offset` of `body`
/// (BlockListModel::renderOffsetAt()); the chip's range is in bytes of `body`. `None` when the
/// link names nothing there (the text changed since it was drawn).
pub fn token_chip(
    body: &str,
    url: &str,
    offset: usize,
    is_task: bool,
    config: &brulion_markdown::VaultConfig,
) -> Option<TokenChip> {
    let m = CHIP_LINK.captures(url)?;
    let scheme = &m[1];
    let rendered = body.get(offset..)?;
    let unit = |s: &str| -> Option<usize> {
        // `QString::toLongLong()`: 0 for a number too large.
        let n: usize = s.parse().unwrap_or(0);
        Some(offset + byte_of_utf16(rendered, n)?)
    };
    let from = unit(&m[2])?;
    let to = unit(&m[3])?;
    let mut out = TokenChip {
        from,
        to,
        is_task,
        ..TokenChip::default()
    };
    if scheme == "day" {
        let day = journal_link_at(body, from, to, config)?;
        let date = brulion_dates::iso_date(day.date);
        out.from = day.from;
        out.to = day.to;
        out.kind = "day".to_owned();
        out.at = Some(date.clone());
        out.date = Some(date);
        out.time = Some(String::new());
        out.target = Some(day.target);
        return Some(out);
    }
    let t = token_at(body, from, to)?;
    let kind = match t.kind {
        TokenKind::Due => "due",
        TokenKind::Scheduled => "scheduled",
        TokenKind::Start => "start",
        TokenKind::Created => "created",
        TokenKind::Done => "done",
        TokenKind::Cancelled => "cancelled",
        TokenKind::Reminder | TokenKind::ReminderCompat => "reminder",
        TokenKind::Recurrence => "recurrence",
        TokenKind::Priority | TokenKind::LogseqPriority => "priority",
        _ => return None,
    };
    out.from = t.from;
    out.to = t.to;
    out.kind = kind.to_owned();
    if t.has_date() {
        out.at = Some(t.spec().map_or_else(String::new, |s| s.to_string()));
        out.date = Some(t.date.map_or_else(String::new, brulion_dates::iso_date));
        out.time = Some(t.time.map_or_else(String::new, brulion_dates::clock_time));
        out.alarm = t.alarm;
    }
    match kind {
        "reminder" => {
            let (priority, logseq) = block_priority(body);
            out.rule = block_recurrence(body);
            out.priority = priority_name(priority).to_owned();
            out.logseq = logseq;
        }
        "recurrence" => out.rule = t.canonical.clone(),
        "priority" => {
            out.priority = priority_name(t.priority).to_owned();
            out.logseq = t.kind == TokenKind::LogseqPriority;
        }
        _ => {}
    }
    out.token_ref = token_ref_at(body, t.from, t.to);
    Some(out)
}

/// Insert `token` at `cursor` of `text` with spaces around it as needed; returns the new text and
/// the position after the token (and its trailing space, if one was added). `cursor` is clamped
/// and snapped as [`snap_to_character`] does.
pub fn insert_token_at(text: &str, cursor: usize, token: &str) -> (String, usize) {
    let c = snap_to_character(text, cursor);
    let (before, after) = text.split_at(c);
    let space_before = before
        .chars()
        .next_back()
        .is_some_and(|ch| !ch.is_whitespace());
    let space_after = after.chars().next().is_none_or(|ch| !ch.is_whitespace());
    let inserted = format!(
        "{}{token}{}",
        if space_before { " " } else { "" },
        if space_after { " " } else { "" }
    );
    let new_cursor = before.len() + inserted.len();
    (format!("{before}{inserted}{after}"), new_cursor)
}

// ---------------------------------------------------------------------------------------------
// Autocompletion triggers
// ---------------------------------------------------------------------------------------------

/// What is being completed at a cursor position of a block's edit text (the C++'s active
/// `CompletionTrigger`; an inactive one is `None` of [`completion_trigger_at`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompletionTrigger {
    /// "pages" | "blocks" | "tags" | "slash" | "date" | "macros"
    pub mode: String,
    /// Text typed so far (after `[[`, `((`, `#`, `/`, or the date phrase).
    pub filter: String,
    /// Start of the text a completion replaces (bytes).
    pub from: usize,
    /// End of the text a completion replaces (>= the cursor).
    pub to: usize,
    /// "[[", "![[", "((", "!((", "#", "/", "{{", or for dates "📅", "⏳", "🛫", "⏰", "⏰!", "@".
    pub token: String,
    /// pages / blocks / macros: "]]" / "))" / "|" / "}}" already present after the target.
    pub closing: String,
}

static MACRO_OPEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{[ \t]*((?:[Ee][Xx][Tt]:)?)([\p{L}\p{N}_\-./]*)\z").expect("pattern")
});
static MACRO_REST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([^{}\n]*)(\}\})").expect("pattern"));
static PAGE_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(!?)\[\[([^\[\]|\n]*)\z").expect("pattern"));
static PAGE_REST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([^\[\]|\n]*)(\]\]|\|)").expect("pattern"));
static BLOCK_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(!?)\(\(([^()\n]*)\z").expect("pattern"));
static BLOCK_REST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([^()\n]*)(\)\))").expect("pattern"));
static DATE_PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("(📅|⏳|🛫|⏰!?)\u{FE0F}?[ \t]+([^\n📅⏳🛫⏰✅❌➕🔁]*)\\z").expect("pattern")
});
static CANONICAL_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}").expect("pattern"));
static AT_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s(])@([^\s@][^@\n]*)?\z").expect("pattern"));
static TAG_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s(])#([\p{L}\p{N}\p{M}_\-/]*)\z").expect("pattern"));
static TAG_REST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}\p{M}_\-/]*").expect("pattern"));
static SLASH_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)/([\p{L}\p{N}\p{M}]*)\z").expect("pattern"));

/// `text::isWordChar(QChar)` of the UTF-16 unit before byte `at` of `s`: the low surrogate of an
/// astral character is none.
fn word_char_before(s: &str, at: usize) -> bool {
    s[..at]
        .chars()
        .next_back()
        .is_some_and(|c| c.len_utf16() == 1 && is_word_char(c))
}

/// Detect the completion context at `cursor` (a byte offset of `text`; only the current line
/// before the cursor matters). Nothing is detected inside inline code. Rules (docs/UI.md
/// "Autocomplete popup"):
/// * pages  `[[query` / `![[query` without a closing `]]` before the cursor
/// * blocks `((query` / `!((query` (not right after a word character)
/// * tags   `#query` after start/whitespace/`(` (a bare `#` at the very start is a heading)
/// * slash  `/query` after start/whitespace
/// * macros `{{query` / `{{ext:query` (not after a backslash)
/// * date   `📅 `, `⏳ `, `🛫 `, `⏰ `, `⏰! ` + phrase (not a canonical date yet), or `@phrase`
///   (not the `@` of a written `(@2026-10-15 09:00)` reminder)
///
/// `None` when nothing is completed there (also for a cursor past the end or inside a character).
pub fn completion_trigger_at(text: &str, cursor: usize) -> Option<CompletionTrigger> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..cursor];
    let line_end = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    let after = &text[cursor..line_end];

    // Nothing inside inline code: the masked line differs from the line at the cursor.
    if cursor > line_start {
        let k = cursor - line_start - 1;
        let line = &text[line_start..line_end];
        let masked = mask_inline_code(line);
        if masked.as_bytes()[k] != line.as_bytes()[k]
            || line.as_bytes()[..=k].iter().filter(|&&c| c == b'`').count() % 2 == 1
        {
            return None;
        }
    }

    let result =
        |mode: &str, from_in_line: usize, filter_start: usize, token: &str| CompletionTrigger {
            mode: mode.to_owned(),
            filter: before[filter_start..].to_owned(),
            from: line_start + from_in_line,
            to: cursor,
            token: token.to_owned(),
            closing: String::new(),
        };
    // Pages and blocks: the rest of the target after the cursor up to its closing `]]`, `|` or
    // `))` is replaced too.
    let target = |mode: &str, m: &regex::Captures<'_>, token: &str, rest: &Regex| {
        let g2 = m.get(2).expect("group").start();
        let token = if m[1].is_empty() {
            token.to_owned()
        } else {
            format!("!{token}")
        };
        let mut t = result(mode, g2, g2, &token);
        if let Some(r) = rest.captures(after) {
            t.to = cursor + r[1].len();
            t.closing = r[2].to_owned();
        }
        t
    };

    // {{macros of extensions; a `}}` already after the caret is kept.
    if let Some(m) = MACRO_OPEN.captures(before) {
        let at = m.get(0).expect("match").start();
        if at == 0 || before.as_bytes()[at - 1] != b'\\' {
            let mut t = result(
                "macros",
                m.get(1).expect("group").start(),
                m.get(2).expect("group").start(),
                "{{",
            );
            if let Some(r) = MACRO_REST.captures(after) {
                t.to = cursor + r[1].len();
                t.closing = r[2].to_owned();
            }
            return Some(t);
        }
    }
    // [[pages / ![[embeds
    if let Some(m) = PAGE_OPEN.captures(before) {
        return Some(target("pages", &m, "[[", &PAGE_REST));
    }
    // ((block refs
    if let Some(m) = BLOCK_OPEN.captures(before) {
        let open = m.get(0).expect("match").start();
        let after_word = open > 0 && word_char_before(before, open);
        if !after_word || !m[2].is_empty() {
            return Some(target("blocks", &m, "((", &BLOCK_REST));
        }
    }
    // Natural-language dates after a date token; after a written date the rest of the line may
    // still complete.
    if let Some(m) = DATE_PHRASE.captures(before)
        && !CANONICAL_DATE.is_match(&m[2])
    {
        let g2 = m.get(2).expect("group").start();
        return Some(result("date", g2, g2, &m[1]));
    }
    // @date
    if AT_DATE.is_match(before) {
        let at = before.rfind('@').expect("an @");
        // `(@2026-10-15 09:00)` is a written reminder, no phrase being typed.
        let written_reminder = at >= 1 && before.as_bytes()[at - 1] == b'(' && {
            let tokens = find_tokens(&before[at - 1..]);
            tokens
                .first()
                .is_some_and(|t| t.kind == TokenKind::ReminderCompat && t.from == 0)
        };
        if !written_reminder {
            return Some(result("date", at, at + 1, "@"));
        }
    }
    // #tags
    if let Some(m) = TAG_OPEN.captures(before) {
        let g1 = m.get(1).expect("group");
        let hash = g1.start() - 1;
        let at_block_start = line_start + hash == 0;
        if !(at_block_start && g1.is_empty()) {
            let mut t = result("tags", g1.start(), g1.start(), "#");
            t.to = cursor + TAG_REST.find(after).map_or(0, |r| r.len());
            return Some(t);
        }
    }
    // /slash
    if let Some(m) = SLASH_OPEN.captures(before) {
        let g1 = m.get(1).expect("group").start();
        return Some(result("slash", g1 - 1, g1, "/"));
    }
    None
}

// ---------------------------------------------------------------------------------------------
// The notebook's settings from the host
// ---------------------------------------------------------------------------------------------

/// `QVariant::toInt()`: numbers (doubles rounded half away from zero, as Qt's `qRound64`),
/// booleans, number texts (`QString::toLongLong`, then cut to 32 bits as Qt does:
/// "99999999999" is 1215752191); 0 for anything else.
fn variant_to_int(v: Option<&Value>) -> i32 {
    let wide = match v {
        Some(Value::Int(i)) => *i,
        Some(Value::Double(d)) if d.is_finite() => d.round() as i64,
        Some(Value::Bool(b)) => i64::from(*b),
        Some(Value::String(s)) => brulion_qt::string_to_i64(s).unwrap_or(0),
        _ => 0,
    };
    wide as i32
}

fn variant_to_string(v: Option<&Value>) -> String {
    v.map_or_else(String::new, Value::to_qstring)
}

/// `VaultConfig` from EditorHost::vaultConfig() (the C++'s `QVariantMap`): missing keys keep the
/// defaults; `journalMode` / `pageMode` as "outline" | "document"; `defaultReminderTime` as
/// `QTime::fromString(text, "HH:mm")` reads it; `weekStartsOn` 1 (Monday) … 7 (Sunday).
pub fn vault_config_from_map(
    m: &std::collections::BTreeMap<String, Value>,
) -> brulion_vault::config::VaultConfig {
    let mut c = brulion_vault::config::VaultConfig::default();
    // Texts a key sets (also to ""), then those only a non-empty value sets.
    for (key, field) in [
        ("journalsFolder", &mut c.journals_folder),
        ("newPagesFolder", &mut c.new_pages_folder),
        ("weeklyFileFormat", &mut c.weekly_file_format),
        ("weeklyTemplate", &mut c.weekly_template),
        ("monthlyFileFormat", &mut c.monthly_file_format),
        ("monthlyTemplate", &mut c.monthly_template),
    ] {
        if m.contains_key(key) {
            *field = variant_to_string(m.get(key));
        }
    }
    for (key, field) in [
        ("journalFileFormat", &mut c.journal_file_format),
        ("attachmentsFolder", &mut c.attachments_folder),
        ("templatesFolder", &mut c.templates_folder),
    ] {
        let value = variant_to_string(m.get(key));
        if !value.is_empty() {
            *field = value;
        }
    }
    if let Some((hour, minute)) =
        brulion_qt::time_from_hh_mm(&variant_to_string(m.get("defaultReminderTime")))
        && let Ok(t) = jiff::civil::Time::new(hour as i8, minute as i8, 0, 0)
    {
        c.default_reminder_time = t;
    }
    let ws = variant_to_int(m.get("weekStartsOn"));
    if (1..=7).contains(&ws) {
        c.week_starts_on = ws as u8;
    }
    if let Some(mode) = parse_note_mode(&variant_to_string(m.get("journalMode"))) {
        c.journal_mode = mode;
    }
    if let Some(mode) = parse_note_mode(&variant_to_string(m.get("pageMode"))) {
        c.page_mode = mode;
    }
    // Weekly and monthly notes: their folders follow the journals folder.
    c.weekly_folder = m
        .get("weeklyFolder")
        .map_or_else(|| c.journals_folder.clone(), Value::to_qstring);
    c.monthly_folder = m
        .get("monthlyFolder")
        .map_or_else(|| c.journals_folder.clone(), Value::to_qstring);
    c
}

/// The settings the Markdown functions read ([`token_chip`]'s journal links) from the notebook's.
pub fn markdown_vault_config(
    c: &brulion_vault::config::VaultConfig,
) -> brulion_markdown::VaultConfig {
    brulion_markdown::VaultConfig {
        journals_folder: c.journals_folder.clone(),
        journal_file_format: c.journal_file_format.clone(),
        default_reminder_time: c.default_reminder_time,
        week_starts_on: brulion_dates::weekday_of(i32::from(c.week_starts_on))
            .unwrap_or(brulion_dates::Weekday::Monday),
        journal_mode: c.journal_mode,
        page_mode: c.page_mode,
    }
}

// ---------------------------------------------------------------------------------------------
// Slash commands
// ---------------------------------------------------------------------------------------------

mod slashcommands;

pub use slashcommands::{
    SlashCommand, filter_slash_commands, slash_command, slash_command_rank, slash_commands,
    slash_match_rank, slash_template,
};

// ---------------------------------------------------------------------------------------------
// Text coming back from text editors; undo steps
// ---------------------------------------------------------------------------------------------

/// `pos` clamped to `text.len()` and moved off the middle of a character (to its end): a
/// character is never cut in two by a stale or computed caret position.
pub fn snap_to_character(text: &str, pos: usize) -> usize {
    let mut pos = pos.min(text.len());
    while !text.is_char_boundary(pos) {
        pos += 1;
    }
    pos
}

/// Lengths of the common prefix and (non-overlapping) common suffix of two texts, in bytes, on
/// character boundaries.
fn common_ends(a: &str, b: &str) -> (usize, usize) {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let max = ab.len().min(bb.len());
    let mut p = 0;
    while p < max && ab[p] == bb[p] {
        p += 1;
    }
    while !a.is_char_boundary(p) {
        p -= 1;
    }
    let mut s = 0;
    while s < max - p && ab[ab.len() - 1 - s] == bb[bb.len() - 1 - s] {
        s += 1;
    }
    while !a.is_char_boundary(a.len() - s) {
        s -= 1;
    }
    (p, s)
}

/// Line feeds of `middle` (a slice of `whole` starting at byte `p`) as `eol`, but for those after
/// a "\r" of `whole` (an inserted text's own "\r\n" stays).
fn with_eol(middle: &str, whole: &str, p: usize, eol: &str) -> String {
    let mut out = String::with_capacity(middle.len() + middle.len() / 16);
    for (i, c) in middle.char_indices() {
        if c == '\n' && (p + i == 0 || whole.as_bytes()[p + i - 1] != b'\r') {
            out.push_str(eol);
        } else {
            out.push(c);
        }
    }
    out
}

/// A text editor (QTextDocument) turns every "\r\n" and "\r" into "\n". Given the text it was
/// filled with (`original`) and the text it reports after an edit (`edited`), returns `edited`
/// with the original line terminators: the unchanged text before and after the edited range
/// keeps its exact bytes, line breaks inside the edited range get `eol`. Returns `original`
/// itself when nothing but the terminators differs.
pub fn restore_line_endings(original: &str, edited: &str, eol: &str) -> String {
    // `original` as the editor shows it, and where each of its bytes comes from.
    let ob = original.as_bytes();
    let mut shown = String::with_capacity(original.len());
    let mut source: Vec<usize> = Vec::with_capacity(original.len() + 1);
    let mut i = 0;
    while i < ob.len() {
        if ob[i] == b'\r' {
            source.push(i);
            shown.push('\n');
            i += if ob.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
        } else {
            let c = original[i..].chars().next().expect("a character");
            for _ in 0..c.len_utf8() {
                source.push(i);
            }
            shown.push(c);
            i += c.len_utf8();
        }
    }
    source.push(original.len());
    if shown == edited {
        return original.to_owned();
    }
    let (p, s) = common_ends(&shown, edited);
    let middle = &edited[p..edited.len() - s];
    let middle = if eol == "\n" {
        middle.to_owned()
    } else {
        with_eol(middle, edited, p, eol)
    };
    format!(
        "{}{}{}",
        &original[..source[p]],
        middle,
        &original[source[shown.len() - s]..]
    )
}

/// One edit of a text in `original`'s own terms ([`source_edit_of`]): `removed` bytes at `from`
/// replaced by `inserted`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceEdit {
    /// Byte offset in the original text.
    pub from: usize,
    /// Bytes of the original text replaced.
    pub removed: usize,
    /// What replaces them, with the original's line terminators.
    pub inserted: String,
}

/// A place in a text with its own line endings and the same place as an editor shows it.
#[derive(Debug, Clone, Copy, Default)]
struct ShownWalk {
    /// In the text.
    index: usize,
    /// As shown (every "\r\n" and lone "\r" one "\n").
    shown: usize,
}

/// Moves `walk` forward to the shown position `target`, from one "\r" to the next. False when
/// `target` is past the end.
fn walk_to(text: &[u8], walk: &mut ShownWalk, target: usize) -> bool {
    while walk.shown < target {
        let reach = text.len().min(walk.index + (target - walk.shown));
        let cr = text[walk.index..reach]
            .iter()
            .position(|&c| c == b'\r')
            .map(|k| walk.index + k);
        if cr.is_none() && reach - walk.index == target - walk.shown {
            walk.index = reach;
            walk.shown = target;
            return true;
        }
        let stop = cr.unwrap_or(text.len());
        walk.shown += stop - walk.index;
        walk.index = stop;
        if cr.is_none() {
            return false;
        }
        walk.index += if text.get(walk.index + 1) == Some(&b'\n') {
            2
        } else {
            1
        };
        walk.shown += 1;
    }
    true
}

/// [`restore_line_endings`] for one edit, without the whole text: `original` as an editor shows
/// it (every "\r\n" and "\r" one "\n") had `removed` bytes at `from` replaced by `inserted` (an
/// editor's text: line breaks "\n"). Returns that edit of `original` itself — its untouched line
/// terminators kept, the inserted line breaks as `eol` — in O(from + removed) and no copy of the
/// text. A lone "\r" never becomes one line break with a "\n" placed after it (it is written
/// "\r\n" then). `None` when the range is not in `original` or a position falls inside a
/// character.
pub fn source_edit_of(
    original: &str,
    from: usize,
    removed: usize,
    inserted: &str,
    eol: &str,
) -> Option<SourceEdit> {
    let ob = original.as_bytes();
    let mut walk = ShownWalk::default();
    if !walk_to(ob, &mut walk, from) {
        return None;
    }
    let start = walk;
    if !walk_to(ob, &mut walk, from.checked_add(removed)?) {
        return None;
    }
    if !original.is_char_boundary(start.index) || !original.is_char_boundary(walk.index) {
        return None;
    }
    // The range reported may be wider than what changed: only what differs is replaced, so the
    // line terminators around it keep their bytes.
    let was = shown_text(&original[start.index..walk.index]);
    if was == inserted {
        return Some(SourceEdit {
            from: start.index,
            removed: 0,
            inserted: String::new(),
        });
    }
    let (p, s) = common_ends(&was, inserted);
    walk = start;
    walk_to(ob, &mut walk, from + p);
    let first = walk.index;
    walk_to(ob, &mut walk, from + removed - s);
    let mut edit = SourceEdit {
        from: first,
        removed: walk.index - first,
        inserted: String::new(),
    };
    let middle = &inserted[p..inserted.len() - s];
    edit.inserted = if eol == "\n" || !middle.contains('\n') {
        middle.to_owned()
    } else {
        with_eol(middle, inserted, p, eol)
    };
    // "\r" right before "\n" would be one line break where the editor shows two.
    let end = edit.from + edit.removed;
    let next = if edit.inserted.is_empty() {
        ob.get(end).copied()
    } else {
        edit.inserted.as_bytes().first().copied()
    };
    if edit.from > 0 && ob[edit.from - 1] == b'\r' && next == Some(b'\n') {
        edit.from -= 1;
        edit.removed += 1;
        edit.inserted.insert_str(0, "\r\n");
    }
    if edit.inserted.ends_with('\r') && ob.get(end) == Some(&b'\n') {
        edit.inserted.push('\n');
    }
    Some(edit)
}

/// `text` as an editor shows it: every "\r\n" and lone "\r" a "\n".
pub fn shown_text(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// The difference between two versions of a text as one replaced range (common prefix and suffix
/// left out, never splitting a character): where an edit happened.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextDelta {
    /// Start of the replaced range (the same in both versions; bytes).
    pub from: usize,
    /// The range in the older version.
    pub removed: String,
    /// The range in the newer version.
    pub inserted: String,
}

impl TextDelta {
    /// The replaced range between `before` and `after`.
    pub fn between(before: &str, after: &str) -> TextDelta {
        let (p, s) = common_ends(before, after);
        TextDelta {
            from: p,
            removed: before[p..before.len() - s].to_owned(),
            inserted: after[p..after.len() - s].to_owned(),
        }
    }
}

static TABLE_BR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br(?-u:\s)*/?>").expect("pattern"));

/// A table cell's lines: its text split at `<br>` (also `<br/>`, `<br />`, any case) — the line
/// break of GFM tables. A cell without one is its one line.
pub fn table_cell_lines(cell: &str) -> Vec<String> {
    if !brulion_qt::contains_ignoring_case(cell, "<br") {
        return vec![cell.to_owned()];
    }
    TABLE_BR.split(cell).map(str::to_owned).collect()
}
