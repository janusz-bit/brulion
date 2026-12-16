//! Pure content edits (`edit.h`): content in → content out. Only the affected lines change;
//! everything else, including `"\r\n"` / `"\n"` line endings, is preserved byte for byte.
//!
//! * [`set_task_status`] / [`toggle_task`] — a task's status, with `✅` / `❌` dates and the next
//!   occurrence of a recurring task inserted above it (Obsidian Tasks semantics);
//! * [`remove_task_marker`] — "no status": the checkbox or Logseq keyword goes;
//! * [`ensure_block_id`] / [`generate_block_id`] — a block's `^id`, added where missing;
//! * [`list_item_range`] — a list item's byte range with its children.
//!
//! Lines are 0-based; a line past the end (the C++'s negative lines too) leaves the content
//! unchanged. Positions are byte offsets.
//!
//! # Differences from the C++
//!
//! * A checkbox's character may be several bytes (`[ą]`): it is replaced by its byte range.
//! * Where a multi-line `%%comment%%` starts in a plain line's indentation (`"  %%x\ny%%"`, also
//!   after quote markers or a byte order mark) the C++ slices past the line's visible part
//!   (`QString::first()` beyond its size: an assertion in debug builds); the Rust writes the task
//!   marker at the start of the visible part and keeps the indentation with the comment
//!   (`"- [ ]   %%x\ny%%"`). Pinned by a test.

use brulion_dates::{
    DateSpec, NameForm, RecurrenceRule, UiLocale, add_days, day_of_week, days_to,
    is_supported_date, iso_date, next_occurrence, next_occurrence_in_series, parse_recurrence,
    repeater_to_rule, weekday_name,
};
use brulion_text::{Line, preferred_eol};
use brulion_util::strings::random_text;
use brulion_util::unicode::is_letter;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::lines::{
    MaskOptions, Range, fence_open, indent_of, is_blank, is_space_or_tab, mask_inline,
    quote_prefix_of, trim_end, trim_end_blanks,
};
use crate::parse::{block_at_line, parse_note};
use crate::structure::{
    LineRole, Node, OwnLine, Structure, StructureOptions, match_list_marker, node_at_line,
    parse_structure, pre_order,
};
use crate::tasks::{
    TaskMarker, TaskMarkerKind, checkbox_char_for, keyword_for, match_task_marker_masked,
    status_char,
};
use crate::tokens::{Token, TokenKind, block_id_at_end, find_tokens};
use crate::types::{Block, BlockKind, TaskStatus, VaultConfig};

/// The alphabet of generated block ids.
const ID_ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

/// A text replacement in line coordinates.
#[derive(Debug, Clone)]
struct Edit {
    from: usize,
    to: usize,
    insert: String,
}

fn mask(s: &str) -> String {
    mask_inline(s, MaskOptions::default())
}

/// Apply non-overlapping edits (any order).
fn apply_edits(text: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|e| e.from);
    let mut out = String::with_capacity(text.len() + 32);
    let mut last = 0;
    for e in &edits {
        if e.from < last || e.to < e.from || e.to > text.len() {
            continue;
        }
        out.push_str(&text[last..e.from]);
        out.push_str(&e.insert);
        last = e.to;
    }
    out.push_str(&text[last.min(text.len())..]);
    out
}

/// A removal of `[from, to)` that also swallows the whitespace before it.
fn removal(text: &str, from: usize, to: usize) -> Edit {
    Edit {
        from: trim_end_blanks(&text[..from]).len(),
        to,
        insert: String::new(),
    }
}

/// Replace document line `line` by `new_lines` (joined with the line's terminator).
fn replace_line(content: &str, lines: &[Line<'_>], line: usize, new_lines: &[String]) -> String {
    let start = lines[line].start;
    let end = start + lines[line].text.len();
    let eol = preferred_eol(lines, line);
    let mut out = String::with_capacity(content.len() + 64);
    out.push_str(&content[..start]);
    out.push_str(&new_lines.join(eol.as_str()));
    out.push_str(&content[end..]);
    out
}

fn quote_prefix(text: &str) -> &str {
    &text[..quote_prefix_of(text).length]
}

/// Where a status change applies: a document line as seen by its container.
struct Target<'a> {
    st: Structure<'a>,
    node: Option<usize>,
    /// Document line to rewrite.
    line: usize,
    /// That line inside its container (quote prefixes removed).
    text: &'a str,
    /// Comment-masked `text`.
    masked: String,
    /// Document offset of `text[0]`.
    offset: usize,
    /// Bytes of container prefix before `text` in the line.
    prefix: usize,
    /// Where `- [ ] ` goes for a plain line (index in `text`).
    insert_at: usize,
}

/// The part of a target a rewrite sees (the visible part of its line).
struct View<'t> {
    text: &'t str,
    masked: &'t str,
    insert_at: usize,
}

fn own_line_at(node: &Node, line: usize) -> Option<&OwnLine> {
    node.own.iter().find(|l| l.view.line == line)
}

fn is_code_line(node: &Node, line: usize) -> bool {
    if matches!(node.kind, BlockKind::Code | BlockKind::Html) {
        return true;
    }
    own_line_at(node, line).is_some_and(|o| matches!(o.role, LineRole::Code | LineRole::Fence))
}

/// Lines that must not become tasks: headings, rules, table rows, a callout's header line and
/// syntax-only lines (setext underlines, standalone `^id` lines).
fn is_structural_line(node: &Node, line: usize) -> bool {
    if matches!(
        node.kind,
        BlockKind::Heading | BlockKind::Rule | BlockKind::Table
    ) {
        return true;
    }
    if node.kind == BlockKind::Callout && line == node.line {
        return true;
    }
    own_line_at(node, line).is_some_and(|o| o.role == LineRole::Meta)
}

/// Is the fenced code block closed by a fence line (not by the end of its container)?
fn is_closed_fence(node: &Node) -> bool {
    node.own
        .iter()
        .filter(|o| o.role == LineRole::Fence)
        .count()
        >= 2
}

/// Is blank `line` part of an unclosed fenced code block (which runs to the end of its
/// container; the parser leaves its trailing blank lines out of the block's range)?
fn in_unclosed_fence(st: &Structure<'_>, line: usize) -> bool {
    let mut prev: Option<usize> = None;
    let mut prev_parent: Option<usize> = None;
    for (n, parent) in pre_order(st) {
        let node = &st.nodes[n];
        if node.end_line < line && prev.is_none_or(|p| node.end_line >= st.nodes[p].end_line) {
            prev = Some(n);
            prev_parent = parent;
        }
    }
    let Some(prev) = prev else {
        return false;
    };
    let code = &st.nodes[prev];
    code.kind == BlockKind::Code
        && !is_closed_fence(code)
        && prev_parent.is_none_or(|p| st.nodes[p].end_line >= line)
}

fn inside_comment(comments: &[Range], pos: usize) -> bool {
    for r in comments {
        if r.0 >= pos {
            return false;
        }
        if pos < r.1 {
            return true;
        }
    }
    false
}

/// Resolve the line a task edit applies to (a list item's first line), or `None`.
fn resolve_target(content: &str, line: usize) -> Option<Target<'_>> {
    let st = parse_structure(content, StructureOptions::default());
    if line >= st.lines.len() {
        return None;
    }
    let node_idx = node_at_line(&st, line);
    let node = node_idx.map(|n| &st.nodes[n]);
    if let Some(n) = node
        && (n.kind == BlockKind::Frontmatter
            || is_code_line(n, line)
            || is_structural_line(n, line))
    {
        return None;
    }
    let line_masked = st.masked_text(&st.line_view(line));
    if is_blank(&line_masked[quote_prefix_of(line_masked).length..]) && in_unclosed_fence(&st, line)
    {
        return None;
    }
    let target_line = match node {
        Some(n) if n.kind == BlockKind::ListItem => n.line,
        _ => line,
    };
    let own = node.and_then(|n| own_line_at(n, target_line));
    let view = own.map_or_else(|| st.line_view(target_line), |o| o.view);
    let text = st.text(&view);
    let masked = st.masked_text(&view).to_string();
    let offset = view.offset;
    let prefix = view.offset - st.lines[target_line].start;
    // Plain lines get `- [ ] ` after their quote markers (all nesting levels) and indentation,
    // and after a byte order mark (it must stay the first character of the file).
    let bom = if offset == 0 && text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let quote_start = match (own, node) {
        (Some(o), Some(n)) if n.kind == BlockKind::Quote => o.start,
        _ => 0,
    };
    let from = quote_start.max(bom);
    let q = from + quote_prefix_of(&text[from..]).length;
    let insert_at = q + indent_of(&text[q..]).chars;
    // A plain line inside a multi-line `%%comment%%` is hidden: a task there would be invisible.
    if match_list_marker(&mask(&masked)).is_none()
        && inside_comment(&st.comments, offset + insert_at)
    {
        return None;
    }
    Some(Target {
        node: node_idx,
        line: target_line,
        text,
        masked,
        offset,
        prefix,
        insert_at,
        st,
    })
}

/// Index in the target's text where a `%%comment%%` that continues past the end of the line
/// starts (including the whitespace before it), or the text length.
fn hidden_tail_start(t: &Target<'_>) -> usize {
    let line_end = t.offset + t.text.len();
    for r in &t.st.comments {
        if r.0 >= line_end {
            break;
        }
        if r.0 >= t.offset && r.1 > line_end {
            return trim_end_blanks(&t.text[..r.0 - t.offset]).len();
        }
    }
    t.text.len()
}

/// Document line `t.line` with the target's text before `tail_at` ([`hidden_tail_start`])
/// replaced by `visible`; a space keeps it apart from the hidden comment after it.
fn with_hidden_tail(t: &Target<'_>, tail_at: usize, visible: &str) -> String {
    let tail = &t.text[tail_at..];
    let glue = !tail.is_empty()
        && visible
            .as_bytes()
            .last()
            .is_none_or(|&c| !is_space_or_tab(c))
        && !is_space_or_tab(tail.as_bytes()[0]);
    let mut out = String::with_capacity(t.prefix + visible.len() + tail.len() + 1);
    out.push_str(&t.st.lines[t.line].text[..t.prefix]);
    out.push_str(visible);
    if glue {
        out.push(' ');
    }
    out.push_str(tail);
    out
}

fn marker_of(text: &str, masked: &str) -> Option<TaskMarker> {
    let m = mask(masked);
    let lm = match_list_marker(&m)?;
    match_task_marker_masked(text, &m, lm.content_start)
}

/// Append a token at the end of a line, before a trailing block id.
fn append_token(text: &str, token: &str) -> String {
    if let Some(id) = block_id_at_end(&mask(text)) {
        return format!(
            "{} {} {}",
            trim_end(&text[..id.from]),
            token,
            text[id.from..].trim()
        );
    }
    format!("{} {}", trim_end(text), token)
}

/// Rewriting a line normalises its 🔁 rule to the canonical English form (SYNTAX §7).
fn canonical_recurrence_edit(t: &Token) -> Option<Edit> {
    if t.kind != TokenKind::Recurrence || t.canonical.is_empty() || t.canonical == t.value {
        return None;
    }
    Some(Edit {
        from: t.value_from?,
        to: t.value_to?,
        insert: t.canonical.clone(),
    })
}

/// The ✅ / ❌ dates for a change to another status: the old ones go, becoming done or cancelled
/// adds today's (and the rule is canonicalised).
fn update_completion_dates(text: &str, status: TaskStatus, today: Date) -> String {
    let mut edits = Vec::new();
    for t in find_tokens(&mask(text)) {
        if matches!(t.kind, TokenKind::Done | TokenKind::Cancelled) {
            edits.push(removal(text, t.from, t.to));
        } else if let Some(e) = canonical_recurrence_edit(&t) {
            edits.push(e);
        }
    }
    let out = apply_edits(text, edits);
    match status {
        TaskStatus::Done => append_token(
            &out,
            &format!("{} {}", crate::tokens::DONE, iso_date(today)),
        ),
        TaskStatus::Cancelled => append_token(
            &out,
            &format!("{} {}", crate::tokens::CANCELLED, iso_date(today)),
        ),
        _ => out,
    }
}

/// Rewrite the marker of a line (or turn the line into a task) for a status other than the
/// marker's, and update completion dates.
fn rewrite_status(
    v: &View<'_>,
    marker: Option<&TaskMarker>,
    status: TaskStatus,
    today: Date,
) -> String {
    let text = v.text;
    let out = match marker {
        Some(m) if m.kind == TaskMarkerKind::Checkbox => {
            let previous = m.marker.chars().next().unwrap_or(' ');
            // The checkbox's character: [from + 1, to - 1) (several bytes for `[ą]`).
            format!(
                "{}{}{}",
                &text[..m.from + 1],
                checkbox_char_for(status, Some(previous)),
                &text[m.to - 1..]
            )
        }
        Some(m) => format!(
            "{}{}{}",
            &text[..m.from],
            keyword_for(status, &m.marker),
            &text[m.to..]
        ),
        None => {
            let bx = format!("[{}] ", status_char(status));
            if let Some(lm) = match_list_marker(v.masked) {
                let sep = if lm.content_start == lm.marker_end {
                    " "
                } else {
                    ""
                };
                format!(
                    "{}{}{}{}",
                    &text[..lm.content_start],
                    sep,
                    bx,
                    &text[lm.content_start..]
                )
            } else {
                let at = v.insert_at;
                let sep = if at > 0 && text.as_bytes()[at - 1] == b'>' {
                    " "
                } else {
                    ""
                };
                format!("{}{}- {}{}", &text[..at], sep, bx, &text[at..])
            }
        }
    };
    update_completion_dates(&out, status, today)
}

/// A planning line (SCHEDULED: / DEADLINE:) of a list item with its planning tokens.
struct PlanningLine<'a> {
    text: &'a str,
    tokens: Vec<Token>,
}

/// How a recurring task repeats.
struct Repeat {
    rule: RecurrenceRule,
    /// Logseq `++` repeater: move on until the date is after today.
    catch_up: bool,
}

fn recurrence_rule_of(line_tokens: &[Token], planning: &[PlanningLine<'_>]) -> Option<Repeat> {
    for t in line_tokens {
        if t.kind == TokenKind::Recurrence && !t.value.is_empty() {
            return parse_recurrence(&t.value).map(|rule| Repeat {
                rule,
                catch_up: false,
            });
        }
    }
    for p in planning {
        for k in &p.tokens {
            if k.repeater.is_empty() {
                continue;
            }
            if let Some(rule) = repeater_to_rule(&k.repeater) {
                return Some(Repeat {
                    rule,
                    catch_up: k.repeater.starts_with("++"),
                });
            }
        }
    }
    None
}

/// Upper bound of catch-up steps (a daily `++1d` repeater ~27 years behind).
const MAX_CATCH_UP: usize = 10_000;

/// The task's next date after `from`, completed on `today`. A `++` catch-up keeps stepping until
/// the date is after today; every step keeps `from`'s day of month (monthly rules) or month and
/// day (yearly rules) as the series anchor, as the calendar's `occurrences_between` does — so
/// Jan 31 monthly caught up past Mar 5 lands on Mar 31, not Mar 28. A `when_done` rule counts
/// from the completion date and inherits no anchor. A single step is the same either way: the
/// stored date is the only anchor Markdown keeps.
fn next_date(repeat: &Repeat, from: &DateSpec, today: Date) -> Option<DateSpec> {
    let step = |d: &DateSpec| {
        if repeat.rule.when_done {
            next_occurrence(&repeat.rule, d, Some(today))
        } else {
            next_occurrence_in_series(&repeat.rule, from.date, d, Some(today))
        }
    };
    let mut next = step(from);
    let mut k = 0;
    while repeat.catch_up && k < MAX_CATCH_UP {
        let Some(n) = next else { break };
        if n.date > today {
            break;
        }
        match step(&n) {
            Some(after) if after != n => next = Some(after),
            _ => break,
        }
        k += 1;
    }
    next
}

/// `^[ \t>]*(?:(?:SCHEDULED|DEADLINE):[ \t]*<[^>]*>[ \t]*)+$`
fn is_planning_line(m: &str) -> bool {
    let b = m.as_bytes();
    let n = b.len();
    let mut i = 0;
    while i < n && matches!(b[i], b' ' | b'\t' | b'>') {
        i += 1;
    }
    let skip_blanks = |mut i: usize| {
        while i < n && is_space_or_tab(b[i]) {
            i += 1;
        }
        i
    };
    let mut items = 0;
    loop {
        let rest = &b[i..];
        if rest.starts_with(b"SCHEDULED:") {
            i += 10;
        } else if rest.starts_with(b"DEADLINE:") {
            i += 9;
        } else {
            break;
        }
        i = skip_blanks(i);
        if i >= n || b[i] != b'<' {
            return false;
        }
        let Some(close) = b[i + 1..].iter().position(|&c| c == b'>') else {
            return false;
        };
        i = skip_blanks(i + 1 + close + 1);
        items += 1;
    }
    items > 0 && i == n
}

/// Planning lines of the target's list item.
fn planning_lines_of<'a>(t: &Target<'a>) -> Vec<PlanningLine<'a>> {
    let mut out = Vec::new();
    let Some(n) = t.node else {
        return out;
    };
    let node = &t.st.nodes[n];
    if node.kind != BlockKind::ListItem {
        return out;
    }
    for own in node.own.iter().skip(1) {
        if own.role != LineRole::Text {
            continue;
        }
        let doc_text = t.st.lines[own.view.line].text;
        let masked = mask(doc_text);
        if !is_planning_line(&masked) {
            continue;
        }
        let tokens = find_tokens(&masked)
            .into_iter()
            .filter(|tok| tok.kind == TokenKind::Planning)
            .collect();
        out.push(PlanningLine {
            text: doc_text,
            tokens,
        });
    }
    out
}

fn shift_spec(spec: DateSpec, days: i64) -> Option<DateSpec> {
    let date = add_days(spec.date, days)?;
    is_supported_date(date).then_some(DateSpec {
        date,
        time: spec.time,
    })
}

/// `^(\s*\d{4}-\d{2}-\d{2}\s+)(\p{L}+\.?)` (PCRE's ASCII `\s` and `\d`): the byte range of the
/// weekday name.
fn weekday_after_date(inner: &str) -> Option<(usize, usize)> {
    let b = inner.as_bytes();
    let is_ws = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let mut i = 0;
    while i < b.len() && is_ws(b[i]) {
        i += 1;
    }
    for (k, &want_digit) in [true, true, true, true, false, true, true, false, true, true]
        .iter()
        .enumerate()
    {
        let c = *b.get(i + k)?;
        if want_digit != c.is_ascii_digit() || (!want_digit && c != b'-') {
            return None;
        }
    }
    i += 10;
    let ws = i;
    while i < b.len() && is_ws(b[i]) {
        i += 1;
    }
    if i == ws {
        return None;
    }
    let start = i;
    let letters = inner[start..]
        .char_indices()
        .find(|&(_, c)| !is_letter(c))
        .map_or(inner.len() - start, |(k, _)| k);
    if letters == 0 {
        return None;
    }
    let mut end = start + letters;
    if b.get(end) == Some(&b'.') {
        end += 1;
    }
    Some((start, end))
}

/// A planning line with the date inside each Logseq timestamp shifted by `days`, updating an
/// English weekday name.
fn shift_planning(p: &PlanningLine<'_>, days: i64) -> String {
    let mut edits = Vec::new();
    for tok in &p.tokens {
        let (Some(vf), Some(vt), Some(date)) = (tok.value_from, tok.value_to, tok.date) else {
            continue;
        };
        let Some(shifted) = shift_spec(DateSpec::day(date), days) else {
            continue;
        };
        let mut inner = p.text[vf..vt].to_string();
        if let Some(at) = inner.find(tok.value.as_str()) {
            inner.replace_range(at..at + tok.value.len(), &shifted.to_string());
        }
        if let Some((from, to)) = weekday_after_date(&inner) {
            let wd = weekday_name(
                i64::from(day_of_week(shifted.date)),
                UiLocale::English,
                NameForm::Short,
            );
            inner.replace_range(from..to, wd);
        }
        edits.push(Edit {
            from: vf,
            to: vt,
            insert: inner,
        });
    }
    apply_edits(p.text, edits)
}

/// Next occurrence of a recurring task (Obsidian Tasks semantics): the reference date (due,
/// else scheduled, else start, else the first reminder) moves to the rule's next date and every
/// other date keeps its distance to it. Returns the new lines (task line + copied planning
/// lines) or `None`.
fn next_instance(
    t: &Target<'_>,
    text: &str,
    repeat: &Repeat,
    planning: &[PlanningLine<'_>],
    today: Date,
) -> Option<Vec<String>> {
    let masked = mask(text);
    let marker = marker_of(text, text);
    let line_tokens = find_tokens(&masked);
    let first = |kind: TokenKind| {
        line_tokens
            .iter()
            .find(|k| k.kind == kind && k.date.is_some())
    };
    let plan = |field: TokenKind| {
        planning
            .iter()
            .flat_map(|p| p.tokens.iter())
            .find(|k| k.field == field && k.date.is_some())
    };
    let reference = first(TokenKind::Due)
        .or_else(|| plan(TokenKind::Due))
        .or_else(|| first(TokenKind::Scheduled))
        .or_else(|| plan(TokenKind::Scheduled))
        .or_else(|| first(TokenKind::Start))
        .or_else(|| first(TokenKind::Reminder))
        .or_else(|| first(TokenKind::ReminderCompat));
    let mut days = 0;
    if let Some(r) = reference {
        let ref_value = r.spec()?;
        let next = next_date(repeat, &ref_value, today)?;
        if next == ref_value {
            return None;
        }
        days = days_to(ref_value.date, next.date);
    }
    let mut edits = Vec::new();
    match &marker {
        Some(m) if m.kind == TaskMarkerKind::Checkbox => edits.push(Edit {
            from: m.from + 1,
            to: m.to - 1,
            insert: status_char(TaskStatus::Todo).to_string(),
        }),
        Some(m) => edits.push(Edit {
            from: m.from,
            to: m.to,
            insert: keyword_for(TaskStatus::Todo, &m.marker),
        }),
        None => {}
    }
    for k in &line_tokens {
        match k.kind {
            TokenKind::Recurrence => {
                if let Some(e) = canonical_recurrence_edit(k) {
                    edits.push(e);
                }
            }
            // No ✅ / ❌ of the completed one — and no 🆔: an id is one task's, and a second open
            // task with it would keep everything that waits for it blocked (as Obsidian Tasks).
            TokenKind::Done | TokenKind::Cancelled | TokenKind::TaskId => {
                edits.push(removal(text, k.from, k.to));
            }
            TokenKind::Created => {
                if let (Some(from), Some(to)) = (k.value_from, k.value_to) {
                    edits.push(Edit {
                        from,
                        to,
                        insert: iso_date(today),
                    });
                }
            }
            TokenKind::Due
            | TokenKind::Scheduled
            | TokenKind::Start
            | TokenKind::Reminder
            | TokenKind::ReminderCompat => {
                let shifted = shift_spec(k.spec()?, days)?;
                if let (Some(from), Some(to)) = (k.value_from, k.value_to) {
                    edits.push(Edit {
                        from,
                        to,
                        insert: shifted.to_string(),
                    });
                }
            }
            _ => {}
        }
    }
    if let Some(id) = block_id_at_end(&masked) {
        edits.push(removal(text, id.from, id.to));
    }
    let mut first_line = t.st.lines[t.line].text[..t.prefix].to_string();
    first_line.push_str(trim_end(&apply_edits(text, edits)));
    let mut out = vec![first_line];
    out.extend(planning.iter().map(|p| shift_planning(p, days)));
    Some(out)
}

/// A line that is only `$$` (after its list marker): it opens a display formula (SYNTAX §11) and
/// never becomes a task — "- [ ] $$" opens none, and the formula's lines would become blocks.
fn is_display_math_line(t: &Target<'_>) -> bool {
    let start = match_list_marker(&t.masked).map_or(t.insert_at, |lm| lm.content_start);
    t.masked[start..].trim() == "$$"
}

/// Rewrite the target's line for `status` (plus the next occurrence of a recurring task).
fn apply_status(
    content: &str,
    t: &Target<'_>,
    marker: Option<&TaskMarker>,
    status: TaskStatus,
    today: Date,
) -> String {
    let unchanged = match marker {
        Some(m) => m.status == status,
        None => is_display_math_line(t),
    };
    if unchanged {
        return content.to_string();
    }
    // Edit only the visible part of the line; a comment running past its end is kept as is.
    let tail_at = hidden_tail_start(t);
    if marker.is_some_and(|m| m.to > tail_at) {
        return content.to_string();
    }
    let vt = View {
        text: &t.text[..tail_at],
        masked: &t.masked[..tail_at],
        insert_at: t.insert_at.min(tail_at),
    };
    let visible = rewrite_status(&vt, marker, status, today);
    let mut out = vec![with_hidden_tail(t, tail_at, &visible)];
    if status == TaskStatus::Done {
        let planning = planning_lines_of(t);
        if let Some(repeat) = recurrence_rule_of(&find_tokens(&mask(vt.text)), &planning) {
            // A line that only now became a task is copied in its converted form.
            let source = if marker.is_some() { vt.text } else { &visible };
            if let Some(mut inst) = next_instance(t, source, &repeat, &planning, today) {
                inst.append(&mut out);
                out = inst;
            }
        }
    }
    replace_line(content, &t.st.lines, t.line, &out)
}

/// Set the status of the task at `line` (any line of a list item targets the item's first
/// line). Checkboxes get the status character, Logseq keywords the matching keyword (same
/// workflow: TODO/DOING or LATER/NOW). Becoming done appends `✅ today`, becoming cancelled
/// `❌ today` (before a trailing block id); leaving those states removes them; a Polish 🔁 rule
/// on the line is rewritten in canonical English. Completing a recurring task (`🔁` or a Logseq
/// repeater on a SCHEDULED/DEADLINE line) inserts its next occurrence directly above it — same
/// indentation, status todo, dates shifted by the rule from the due (else scheduled, start,
/// reminder) date or from `today` for "when done" rules, ➕ set to today, no ✅/❌/block id and no
/// 🆔 (the id stays the completed task's: what waits for it is released) — like Obsidian Tasks. A
/// non-task line becomes a task (`[ ] ` after its list marker, or a `- [ ] `
/// prefix). Lines in code, frontmatter, tables, headings, rules, callout headers, hidden
/// comments, a line that is only `$$` and out-of-range lines leave the content unchanged.
pub fn set_task_status(content: &str, line: usize, status: TaskStatus, today: Date) -> String {
    match resolve_target(content, line) {
        Some(t) => {
            let marker = marker_of(t.text, &t.masked);
            apply_status(content, &t, marker.as_ref(), status, today)
        }
        None => content.to_string(),
    }
}

/// Toggle the task at `line`: todo / doing / deferred → done; done / cancelled → todo. A line
/// that is not a task becomes a todo task.
pub fn toggle_task(content: &str, line: usize, today: Date) -> String {
    let Some(t) = resolve_target(content, line) else {
        return content.to_string();
    };
    let marker = marker_of(t.text, &t.masked);
    let open = marker
        .as_ref()
        .is_some_and(|m| !matches!(m.status, TaskStatus::Done | TaskStatus::Cancelled));
    let status = if open {
        TaskStatus::Done
    } else {
        TaskStatus::Todo
    };
    apply_status(content, &t, marker.as_ref(), status, today)
}

/// Remove the task marker of the task at `line` ("no status"; any line of a list item targets the
/// item's first line): the checkbox or Logseq keyword and the space after it go, so do the ✅ / ❌
/// dates; the list item and the rest of its text stay (`- [x] a ✅ 2026-10-14` → `- a`,
/// "- TODO a" → "- a"); text that would then open a code fence or a lone `$$` formula over the
/// lines after it gets its first character escaped ("- [ ] ```js" → "- \```js"). Lines that are
/// not tasks (and every line [`set_task_status`] leaves alone) give the content unchanged.
pub fn remove_task_marker(content: &str, line: usize) -> String {
    let Some(t) = resolve_target(content, line) else {
        return content.to_string();
    };
    let Some(marker) = marker_of(t.text, &t.masked) else {
        return content.to_string();
    };
    // Edit only the visible part of the line; a comment running past its end is kept as is.
    let tail_at = hidden_tail_start(&t);
    if marker.content_start > tail_at {
        return content.to_string();
    }
    let visible = &t.text[..tail_at];
    let mut edits = vec![Edit {
        from: marker.from,
        to: marker.content_start,
        insert: String::new(),
    }];
    for tok in find_tokens(&mask(visible)) {
        if !matches!(tok.kind, TokenKind::Done | TokenKind::Cancelled) {
            continue;
        }
        let mut e = removal(visible, tok.from, tok.to);
        if e.from <= marker.content_start {
            // A date right after the marker: the whitespace before it is the marker's own (it
            // goes with the marker), so the whitespace after it goes with the date.
            e.from = marker.content_start;
            e.to += indent_of(&visible[e.to..]).chars;
        }
        edits.push(e);
    }
    let mut out = apply_edits(visible, edits);
    // The text left must not open a block over the lines after it: "- [ ] ```js" as "- ```js"
    // would take the item's children into a code block, "- [ ] $$" a formula up to a later `$$`
    // line (their tasks and reminders gone). Its first character is escaped instead, so the item
    // keeps its text as text ("- \```js").
    let rest = &out[marker.from..];
    if fence_open(rest).is_some() || rest.trim() == "$$" {
        let at = marker.from + indent_of(rest).chars;
        out.insert(at, '\\');
    }
    replace_line(
        content,
        &t.st.lines,
        t.line,
        &[with_hidden_tail(&t, tail_at, &out)],
    )
}

/// Random 6-character block id `[a-z0-9]` (uniform).
pub fn generate_block_id() -> String {
    random_text(ID_ALPHABET, 6)
}

/// The result of [`ensure_block_id`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnsuredBlockId {
    pub content: String,
    /// Empty when the block cannot carry an id.
    pub id: String,
}

/// Prefix of the container around a quote whose lines start with `prefix` (one '>' less).
fn outer_prefix(prefix: &str) -> String {
    let p = &prefix[..prefix.rfind('>').unwrap_or(0)];
    if p.contains('>') {
        p.to_string()
    } else {
        String::new()
    }
}

/// Candidate documents with `^id` written for the block, in order of preference.
fn id_placements(content: &str, block: &Block, id: &str) -> Vec<String> {
    let st = parse_structure(content, StructureOptions::default());
    let lines = &st.lines;
    let node = node_at_line(&st, block.line).map(|n| &st.nodes[n]);
    let mut out = Vec::new();
    let at_line_end = |out: &mut Vec<String>, ln: usize| {
        out.push(replace_line(
            content,
            lines,
            ln,
            &[format!("{} ^{}", trim_end(lines[ln].text), id)],
        ));
    };
    // At the end of line `preferred`, else of line `other`.
    let at_either_end = |out: &mut Vec<String>, preferred: usize, other: usize| {
        at_line_end(out, preferred);
        if other != preferred {
            at_line_end(out, other);
        }
    };
    // `^id` on its own line after line `last` (optionally after a blank line), then a blank
    // line before following text.
    let id_line_after = |out: &mut Vec<String>, last: usize, prefix: &str, blank_before: bool| {
        let blank = trim_end(prefix).to_string();
        let mut id_lines = vec![lines[last].text.to_string()];
        if blank_before {
            id_lines.push(blank.clone());
        }
        id_lines.push(format!("{prefix}^{id}"));
        if let Some(next) = lines.get(last + 1) {
            let next = next.text.trim();
            if !next.is_empty() && next != prefix.trim() {
                id_lines.push(blank);
            }
        }
        out.push(replace_line(content, lines, last, &id_lines));
    };
    let prefix = match node {
        Some(n) if !n.own.is_empty() => {
            let first = &n.own[0].view;
            let l = &lines[first.line];
            &l.text[..first.offset - l.start]
        }
        _ => "",
    };
    match block.kind {
        BlockKind::ListItem => {
            if let Some(n) = node
                && n.own.first().is_some_and(|o| o.role == LineRole::Fence)
            {
                // First line opens a code fence: the id goes on its own line after the item's
                // content.
                let last = block.own_end_line;
                let indent = " ".repeat(n.content_col);
                let doc_text = lines[last].text;
                out.push(replace_line(
                    content,
                    lines,
                    last,
                    &[
                        doc_text.to_string(),
                        format!("{}{}^{}", quote_prefix(doc_text), indent, id),
                    ],
                ));
            } else {
                at_either_end(&mut out, block.line, block.own_end_line);
            }
        }
        BlockKind::Heading | BlockKind::Callout => at_line_end(&mut out, block.line),
        BlockKind::Quote if !block.children.is_empty() => {
            // A line right after the quote would be a lazy continuation of its last block.
            let outer = outer_prefix(quote_prefix(lines[block.line].text));
            id_line_after(&mut out, block.end_line, &outer, true);
        }
        BlockKind::Quote | BlockKind::Paragraph => {
            at_either_end(&mut out, block.own_end_line, block.line);
        }
        // HTML blocks of CommonMark types 6/7 only end at a blank line.
        BlockKind::Html => id_line_after(&mut out, block.end_line, prefix, true),
        BlockKind::Code => {
            // An id line after an unclosed fence would be code.
            if node.is_some_and(is_closed_fence) {
                id_line_after(&mut out, block.end_line, prefix, false);
            }
        }
        BlockKind::Frontmatter => {}
        BlockKind::Table | BlockKind::Rule => {
            id_line_after(&mut out, block.end_line, prefix, false);
            id_line_after(&mut out, block.end_line, prefix, true);
        }
    }
    out
}

/// [`ensure_block_id_with`] avoiding only the ids of this content.
pub fn ensure_block_id(content: &str, line: usize) -> EnsuredBlockId {
    ensure_block_id_with(content, line, |_| false)
}

/// The id of the block at `line`, adding one when missing (SYNTAX §4): ` ^abc123` at the end of
/// a list item's / heading's / callout's first line or of a paragraph's / quote's last line; a
/// separate `^abc123` line after code blocks, tables, HTML, rules and quotes with nested blocks.
/// Every placement is verified by re-parsing (the other end of the block is used when the
/// preferred one does not work, e.g. inside a `%%comment%%`). Existing `^id` and Logseq `id::`
/// ids are returned unchanged. Blank lines, frontmatter and blocks that cannot carry an id (an
/// unclosed code fence) give the unchanged content and an empty id. `is_taken` lets callers
/// avoid ids used elsewhere (e.g. vault-wide); ids of this content are always avoided.
pub fn ensure_block_id_with(
    content: &str,
    line: usize,
    mut is_taken: impl FnMut(&str) -> bool,
) -> EnsuredBlockId {
    let unchanged = || EnsuredBlockId {
        content: content.to_string(),
        id: String::new(),
    };
    let config = VaultConfig::default();
    let note = parse_note("", content, &config, &TimeZone::UTC);
    let Some(b) = block_at_line(&note, line) else {
        return unchanged();
    };
    let block = &note.blocks[b];
    if block.kind == BlockKind::Frontmatter {
        return unchanged();
    }
    if !block.id.is_empty() {
        return EnsuredBlockId {
            content: content.to_string(),
            id: block.id.clone(),
        };
    }
    let mut id = generate_block_id();
    while note.block_ids.contains_key(&id) || is_taken(&id) {
        id = generate_block_id();
    }
    for candidate in id_placements(content, block, &id) {
        let parsed = parse_note("", &candidate, &config, &TimeZone::UTC);
        let Some(&i) = parsed.block_ids.get(&id) else {
            continue;
        };
        let found = &parsed.blocks[i];
        if found.line == block.line && found.kind == block.kind {
            return EnsuredBlockId {
                content: candidate,
                id,
            };
        }
    }
    unchanged()
}

/// Byte range `[from, to)` of a list item with all its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextRange {
    pub from: usize,
    pub to: usize,
}

/// Byte range of the list item at `line` together with all its children: from the start of the
/// item's first line to the end of its last line (terminator excluded). `None` when `line` is not
/// inside a list item.
pub fn list_item_range(content: &str, line: usize) -> Option<TextRange> {
    let st = parse_structure(content, StructureOptions::default());
    if line >= st.lines.len() {
        return None;
    }
    // The innermost list item on the path from a root down to the line.
    let contains = |n: usize| st.nodes[n].line <= line && line <= st.nodes[n].end_line;
    let mut item = None;
    let mut level: &[usize] = &st.roots;
    while let Some(hit) = level.iter().copied().find(|&n| contains(n)) {
        if st.nodes[hit].kind == BlockKind::ListItem {
            item = Some(hit);
        }
        level = &st.nodes[hit].children;
    }
    let n = &st.nodes[item?];
    let last = &st.lines[n.end_line];
    Some(TextRange {
        from: st.lines[n.line].start,
        to: last.start + last.text.len(),
    })
}
