//! What brulion:// addresses write into a note, as pure functions (content in → content out)
//! (`edits.h`): a block added at the end or the start of a page, of a heading's section or of a
//! block's children, and the task line an address describes (natural-language dates through
//! [`brulion_dates::parse_natural_date`]). Every byte the edit does not touch stays as it was —
//! line endings, a BOM, the frontmatter.
//!
//! ```
//! use brulion_automation::{InsertSpec, Place, insert_block};
//! let done = insert_block(
//!     "# Zakupy\n\n## Dziś\n- chleb\n\n## Jutro\n",
//!     &InsertSpec { block: "- mleko".into(), place: Place::End, heading: "Dziś".into(), block_id: String::new() },
//! );
//! assert_eq!(done.content, "# Zakupy\n\n## Dziś\n- chleb\n- mleko\n\n## Jutro\n");
//! ```

use std::sync::LazyLock;

use brulion_dates::{
    Date, DateSpec, Now, Time, UiLocale, Weekday, canonical_recurrence, parse_date_spec,
    parse_iso_date, parse_natural_date,
};
use brulion_markdown::linkformat::find_heading;
use brulion_markdown::tokens::{self, format_reminder_token, priority_emoji};
use brulion_markdown::types::{BlockKind, Heading, Priority};
use brulion_markdown::{BlockDocument, BlockEntry};
use brulion_notebook::{CaptureKind, append_block, build_capture_line, priority_from_name};
use brulion_text::{Eol, Line, detect_eol, split_lines};
use regex::Regex;

use crate::qt::{first_section, left, trimmed};

/// Where in the page, the section or among the children the block goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    #[default]
    End,
    Start,
}

/// What to insert and where.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InsertSpec {
    /// The block, lines joined with "\n" (a list item "- …" with its continuation lines indented
    /// by two spaces: `brulion_notebook::block_from_text`, [`build_task`]).
    pub block: String,
    pub place: Place,
    /// A heading of the page ("Dziś", "## Dziś", an Obsidian path "Plan#Dziś":
    /// `find_heading`): the block ends (Start: begins) its section. "" = the page itself.
    pub heading: String,
    /// A block id (with or without "^" / "(( ))"): the block becomes its last (Start: first)
    /// child.
    pub block_id: String,
}

/// [`insert_block`]'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inserted {
    pub ok: bool,
    /// The new text (`ok`).
    pub content: String,
    /// The block's first line in it (0-based); `None` when unknown.
    pub line: Option<usize>,
    /// "heading_not_found", "block_not_found", "empty" (a blank block) when not `ok`.
    pub error: String,
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this module compiles")
}

// (PCRE2 without UCP: `\d` is ASCII and `\s` is the six ASCII white-space characters.)
static ITEM_MARKER: LazyLock<Regex> = LazyLock::new(|| regex(r"^(?:[-*+]|[0-9]+[.)])[ \t]+"));
static ONE_LINE_MARKER: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[ \t\n\x0B\x0C\r]*(?:[-*+]|[0-9]+[.)])[ \t\n\x0B\x0C\r]+"));
static CHECKBOX: LazyLock<Regex> = LazyLock::new(|| regex(r"^\[[ xX/>\-]\][ \t\n\x0B\x0C\r]*"));
static BREAKS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"[ \t\n\x0B\x0C\r]*[\r\n]+[ \t\n\x0B\x0C\r]*"));

/// A block's text as the body of a new list item: no marker, continuation lines unindented
/// (`BlockDocument::insert_after` writes them with the item's own indentation).
fn item_body(block: &str) -> String {
    let cleaned = block.replace('\r', "");
    let mut lines: Vec<String> = cleaned.split('\n').map(str::to_owned).collect();
    if let Some(first) = lines.first_mut() {
        *first = ITEM_MARKER.replace(first, "").into_owned();
    }
    for line in lines.iter_mut().skip(1) {
        if let Some(rest) = line.strip_prefix("  ") {
            *line = rest.to_owned();
        }
    }
    lines.join("\n")
}

/// "^abc", "((abc))", "abc" → "abc".
fn bare_block_id(raw: &str) -> String {
    let mut id = trimmed(raw);
    if let Some(inner) = id.strip_prefix("((").and_then(|r| r.strip_suffix("))")) {
        id = trimmed(inner);
    }
    if let Some(rest) = id.strip_prefix('^') {
        id = rest;
    }
    trimmed(id).to_owned()
}

/// The text as one line of a list item: line breaks become spaces, no marker or checkbox of its
/// own (the task gets its own "- [ ] ").
fn one_line(text: &str) -> String {
    let t = BREAKS.replace_all(text, " ").into_owned();
    let t = trimmed(&t);
    let t = ONE_LINE_MARKER.replace(t, "").into_owned();
    let t = CHECKBOX.replace(&t, "").into_owned();
    trimmed(&t).to_owned()
}

/// A date phrase: ISO ("2026-11-21", "2026-11-21 18:00") or the first natural-language date of it.
fn phrase_date(phrase: &str, now: &Now, week_start: Weekday, locale: UiLocale) -> Option<DateSpec> {
    let t = trimmed(phrase);
    if t.is_empty() {
        return None;
    }
    if let Some(spec) = parse_date_spec(t) {
        return Some(spec);
    }
    if brulion_qt::eq_ignoring_case(t, "today") {
        return Some(DateSpec::day(now.date()));
    }
    parse_natural_date(t, now, week_start, locale).map(|found| found.spec)
}

/// Line breaks in a block's trailing blank lines (`BlockEntry::trailing`).
fn blank_lines(trailing: &str) -> i64 {
    let lf = trailing.matches('\n').count();
    i64::try_from(if lf > 0 {
        lf
    } else {
        trailing.matches('\r').count()
    })
    .unwrap_or(i64::MAX)
}

/// The lines of `content` as `split_lines` gives them, without the empty line after a final line
/// break.
fn lines_of(content: &str) -> Vec<Line<'_>> {
    let mut lines = split_lines(content);
    if lines
        .last()
        .is_some_and(|l| l.text.is_empty() && l.eol == Eol::None)
    {
        lines.pop();
    }
    lines
}

fn to_i64(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The last line of block `i` (before its trailing blank lines).
fn last_line_of(doc: &BlockDocument, i: usize, line_count: usize) -> i64 {
    let next = if i + 1 < doc.count() {
        to_i64(doc.at(i + 1).line)
    } else {
        to_i64(line_count)
    };
    to_i64(doc.at(i).line).max(next - 1 - blank_lines(&doc.at(i).trailing))
}

/// `content` with `block` (lines joined with "\n") inserted as whole lines before line `line` (the
/// line count: at the end), in the note's own line ending; a blank line before or after it where
/// a list item would otherwise run into other text.
fn insert_at_line(
    content: &str,
    line: usize,
    block: &str,
    blank_before: bool,
    blank_after: bool,
) -> Inserted {
    let lines = lines_of(content);
    let eol = detect_eol(content).as_str();
    let offset = lines.get(line).map_or(content.len(), |l| l.start);
    let mut piece = block.replace('\r', "").replace('\n', eol) + eol;
    if blank_before {
        piece.insert_str(0, eol);
    }
    if blank_after {
        piece.push_str(eol);
    }
    if offset == content.len()
        && !content.is_empty()
        && !content.ends_with('\n')
        && !content.ends_with('\r')
    {
        piece.insert_str(0, eol);
    }
    Inserted {
        ok: true,
        content: format!("{}{}{}", &content[..offset], piece, &content[offset..]),
        line: Some(line + usize::from(blank_before)),
        error: String::new(),
    }
}

fn is_list_item(doc: &BlockDocument, i: i64) -> bool {
    usize::try_from(i)
        .ok()
        .is_some_and(|i| i < doc.count() && doc.at(i).kind == BlockKind::ListItem)
}

fn failure(error: &str) -> Inserted {
    Inserted {
        error: error.to_owned(),
        ..Inserted::default()
    }
}

/// `content` with `spec.block` added (see [`InsertSpec`]):
///
/// * the page's end: `brulion_notebook::append_block` (a template's empty last bullet is filled,
///   trailing blank lines go, the note's own line ending);
/// * the page's start: the first block after the frontmatter, the page's properties and a title
///   heading (a level-1 heading that opens the page);
/// * a heading: the end of its section (before the next heading of its level or higher) or right
///   under the heading;
/// * a block: its last or first child (one level deeper).
pub fn insert_block(content: &str, spec: &InsertSpec) -> Inserted {
    if trimmed(&spec.block).is_empty() {
        return failure("empty");
    }
    let heading = trimmed(&spec.heading);
    let block_id = bare_block_id(&spec.block_id);
    let mut doc = BlockDocument::new(content);
    // The first block after the frontmatter and the page's properties.
    let mut first = 0;
    while first < doc.count() && doc.at(first).kind == BlockKind::Frontmatter {
        first += 1;
    }

    if block_id.is_empty()
        && heading.is_empty()
        && (spec.place == Place::End || first >= doc.count())
    {
        // The page's end (also its start when it has nothing to put the block before).
        let new_content = append_block(content, &spec.block);
        let break_char = if detect_eol(&new_content) == Eol::Cr {
            '\r'
        } else {
            '\n'
        };
        let block_lines = spec.block.replace('\r', "").matches('\n').count() + 1;
        let line = new_content
            .chars()
            .filter(|&c| c == break_char)
            .count()
            .checked_sub(block_lines);
        return Inserted {
            ok: true,
            content: new_content,
            line,
            error: String::new(),
        };
    }
    let line_count = lines_of(content).len();

    if !block_id.is_empty() {
        // A block's child: the outline's own insertion (indentation and marker of its children).
        let Some(target) = (0..doc.count()).find(|&i| doc.at(i).block_id == block_id) else {
            return failure("block_not_found");
        };
        let entry: &BlockEntry = doc.at(target);
        let (kind, depth) = (entry.kind, entry.depth);
        if kind != BlockKind::ListItem {
            // A paragraph or heading with an id has no children: the block goes right after it.
            let last = last_line_of(&doc, target, line_count);
            let blank_after = is_blank_after(&doc, target);
            return insert_at_line(
                content,
                usize::try_from(last + 1).unwrap_or(0),
                &spec.block,
                true,
                blank_after,
            );
        }
        let after = if spec.place == Place::Start {
            target
        } else {
            doc.subtree_range(target).map_or(target, |r| r.last())
        };
        let edit = doc.insert_after(Some(after), &item_body(&spec.block), depth + 1, true);
        if !edit.changed() {
            return failure("empty");
        }
        let line = edit.focus.map(|f| doc.at(f).line);
        return Inserted {
            ok: true,
            content: doc.text(),
            line,
            error: String::new(),
        };
    }

    // The heading (or the page's title) the block goes under, and the first block after its
    // section.
    let anchor: i64;
    let mut end = to_i64(doc.count());
    if !heading.is_empty() {
        let mut headings: Vec<Heading> = Vec::new();
        let mut rows: Vec<usize> = Vec::new();
        for i in 0..doc.count() {
            let e = doc.at(i);
            if e.heading_level > 0 {
                headings.push(Heading {
                    level: e.heading_level,
                    text: first_section(&e.body, '\n').to_owned(),
                    line: e.line,
                });
                rows.push(i);
            }
        }
        let fragment = heading.trim_start_matches('#');
        let Some(h) = find_heading(&headings, trimmed(fragment)) else {
            return failure("heading_not_found");
        };
        let row = rows[h];
        anchor = to_i64(row);
        let level = doc.at(row).heading_level;
        for i in row + 1..doc.count() {
            let e = doc.at(i);
            if e.heading_level > 0 && e.prefix.is_empty() && e.heading_level <= level {
                end = to_i64(i);
                break;
            }
        }
    } else {
        // The page's start: after a title heading that opens the page.
        anchor = if first < doc.count()
            && doc.at(first).heading_level == 1
            && doc.at(first).prefix.is_empty()
        {
            to_i64(first)
        } else {
            to_i64(first) - 1
        };
    }

    let doc_count = to_i64(doc.count());
    if spec.place == Place::Start {
        let next = anchor + 1;
        if next < end && next < doc_count {
            // Before the section's first block; a paragraph after a list item needs a blank line.
            let at = usize::try_from(next).unwrap_or(0);
            return insert_at_line(
                content,
                doc.at(at).line,
                &spec.block,
                false,
                !is_list_item(&doc, next),
            );
        }
        // An empty section: right under the heading.
        let line = if anchor >= 0 {
            last_line_of(&doc, usize::try_from(anchor).unwrap_or(0), line_count) + 1
        } else {
            0
        };
        return insert_at_line(
            content,
            usize::try_from(line).unwrap_or(0),
            &spec.block,
            false,
            false,
        );
    }
    // The section's end: after its last block (its blank lines stay after the new block).
    let last = end - 1;
    if last <= anchor {
        let line = if anchor >= 0 {
            last_line_of(&doc, usize::try_from(anchor).unwrap_or(0), line_count) + 1
        } else {
            0
        };
        return insert_at_line(
            content,
            usize::try_from(line).unwrap_or(0),
            &spec.block,
            false,
            false,
        );
    }
    let last_row = usize::try_from(last).unwrap_or(0);
    insert_at_line(
        content,
        usize::try_from(last_line_of(&doc, last_row, line_count) + 1).unwrap_or(0),
        &spec.block,
        !is_list_item(&doc, last),
        false,
    )
}

/// A blank line goes after a block that is not followed by a list item and has no blank line of
/// its own.
fn is_blank_after(doc: &BlockDocument, target: usize) -> bool {
    target + 1 < doc.count()
        && !is_list_item(doc, to_i64(target + 1))
        && blank_lines(&doc.at(target).trailing) == 0
}

/// The task an address describes. A date phrase is ISO ("2026-11-21", "2026-11-21 18:00") or
/// natural (Polish or English: "jutro o 18", "next friday"); words around it are ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSpec {
    pub text: String,
    /// 📅
    pub due: String,
    /// ⏳
    pub scheduled: String,
    /// 🛫
    pub start: String,
    /// ⏰ (a date without a time gets the notebook's default reminder time).
    pub remind: String,
    /// The reminder rings as an alarm (⏰!).
    pub alarm: bool,
    /// 🔁 a recurrence ("co tydzień", "every weekday").
    pub every: String,
    /// highest … lowest (najwyższy … najniższy, höchste … niedrigste): the words of
    /// `brulion_notebook::priority_from_name`.
    pub priority: String,
    /// No date given: a date phrase in the text makes the reminder (with a time) or the due
    /// date, as quick capture reads it (`build_capture_line`).
    pub parse_text: bool,
}

impl Default for TaskSpec {
    fn default() -> Self {
        Self {
            text: String::new(),
            due: String::new(),
            scheduled: String::new(),
            start: String::new(),
            remind: String::new(),
            alarm: false,
            every: String::new(),
            priority: String::new(),
            parse_text: true,
        }
    }
}

/// [`build_task`]'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuiltTask {
    /// "- [ ] Text 📅 …" ("" on error).
    pub block: String,
    /// "missing_text", "date_not_understood", "recurrence_not_understood", "bad_priority" when
    /// the block is empty.
    pub error: String,
    /// The parameter or phrase that was wrong.
    pub detail: String,
    /// The reminder written (`None`: none).
    pub reminder: Option<DateSpec>,
    /// It is an alarm.
    pub alarm: bool,
    /// The due date written.
    pub due: Option<Date>,
}

fn built_failure(error: &str, detail: &str) -> BuiltTask {
    BuiltTask {
        error: error.to_owned(),
        detail: detail.to_owned(),
        ..BuiltTask::default()
    }
}

/// The task line of `spec` at `now` (dates relative to it). `default_time`: a reminder's time
/// when its phrase has none.
pub fn build_task(
    spec: &TaskSpec,
    now: &Now,
    week_start: Weekday,
    locale: UiLocale,
    default_time: Time,
) -> BuiltTask {
    let mut out = BuiltTask::default();
    let text = one_line(&spec.text);
    if text.is_empty() {
        return built_failure("missing_text", "text");
    }

    // Priority and recurrence, after the dates.
    let mut extra = String::new();
    if !trimmed(&spec.priority).is_empty() {
        let Some(p) = priority_from_name(trimmed(&spec.priority)) else {
            return built_failure("bad_priority", left(trimmed(&spec.priority), 64));
        };
        if p != Priority::None {
            extra.push(' ');
            extra.push_str(priority_emoji(p));
        }
    }
    if !trimmed(&spec.every).is_empty() {
        let rule = canonical_recurrence(trimmed(&spec.every));
        if rule.is_empty() {
            return built_failure("recurrence_not_understood", left(trimmed(&spec.every), 200));
        }
        extra.push(' ');
        extra.push_str(tokens::RECURRENCE);
        extra.push(' ');
        extra.push_str(&rule);
    }

    let dated = !trimmed(&spec.due).is_empty()
        || !trimmed(&spec.scheduled).is_empty()
        || !trimmed(&spec.start).is_empty()
        || !trimmed(&spec.remind).is_empty();
    if !dated && spec.parse_text {
        // As quick capture reads it: "jutro o 18" in the text is the reminder, "w piątek" the due
        // date.
        let line = build_capture_line(&text, Some(now), week_start, locale);
        let mut block;
        if line.kind == CaptureKind::Reminder || line.kind == CaptureKind::Due {
            block = first_section(&line.block, '\n').to_owned();
            if line.kind == CaptureKind::Reminder {
                out.reminder = line.when;
                if spec.alarm {
                    // The reminder token becomes an alarm's.
                    if let Some(when) = &line.when {
                        let plain = format_reminder_token(when, false);
                        let loud = format_reminder_token(when, true);
                        if let Some(at) = block.rfind(&plain) {
                            block.replace_range(at..at + plain.len(), &loud);
                        }
                    }
                    out.alarm = true;
                }
            } else {
                out.due = line.when.map(|w| w.date);
            }
        } else {
            block = format!("- [ ] {text}");
        }
        out.block = block + &extra;
        return out;
    }

    let mut line = format!("- [ ] {text}");
    let days: [(&str, &str, &str); 3] = [
        (spec.start.as_str(), tokens::START, "start"),
        (spec.scheduled.as_str(), tokens::SCHEDULED, "scheduled"),
        (spec.due.as_str(), tokens::DUE, "due"),
    ];
    for (phrase, token, name) in days {
        if trimmed(phrase).is_empty() {
            continue;
        }
        let Some(when) = phrase_date(phrase, now, week_start, locale) else {
            return built_failure("date_not_understood", name);
        };
        line.push(' ');
        line.push_str(token);
        line.push(' ');
        line.push_str(&DateSpec::day(when.date).to_string());
        if name == "due" {
            out.due = Some(when.date);
        }
    }
    if !trimmed(&spec.remind).is_empty() {
        let Some(mut when) = phrase_date(&spec.remind, now, week_start, locale) else {
            return built_failure(
                "date_not_understood",
                if spec.alarm { "alarm" } else { "remind" },
            );
        };
        if when.time.is_none() {
            when.time = Some(default_time);
        }
        line.push(' ');
        line.push_str(&format_reminder_token(&when, spec.alarm));
        out.reminder = Some(when);
        out.alarm = spec.alarm;
    }
    out.block = line + &extra;
    out
}

/// A date phrase that names a day, nothing else ("dziś", "wczoraj", "w piątek", "2026-11-21",
/// "today"); `None` when it has other words or names no day.
pub fn day_of(raw_phrase: &str, now: &Now, week_start: Weekday, locale: UiLocale) -> Option<Date> {
    let phrase = trimmed(raw_phrase);
    if phrase.is_empty() {
        return None;
    }
    if let Some(iso) = parse_iso_date(phrase) {
        return Some(iso);
    }
    if brulion_qt::eq_ignoring_case(phrase, "today") {
        return Some(now.date());
    }
    let found = parse_natural_date(phrase, now, week_start, locale)?;
    let before = phrase.get(..found.start)?;
    let after = phrase.get(found.end()..)?;
    if !trimmed(before).is_empty() || !trimmed(after).is_empty() {
        return None;
    }
    Some(found.spec.date)
}
