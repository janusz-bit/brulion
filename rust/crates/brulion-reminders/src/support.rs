//! Internal helpers (`reminders_p.h`, `support.cpp`): where a reminder takes its text and task
//! from, the dates of a reminder or a series, plain-text titles, the scheduler's timestamps and
//! native-id probing.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use brulion_dates::{DateSpec, RecurrenceRule, occurrences_between, parse_recurrence};
use brulion_index::{ReminderRef, VaultIndex};
use brulion_markdown::{BlockKind, Link, LinkKind, ParsedNote, Reminder, Task, TaskStatus};
use brulion_util::unicode::{is_letter_or_number, is_space};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{ToSpan, ZonedDateTime};

use crate::notifications::MAX_TITLE_LENGTH;

/// Largest horizon of `upcoming_notifications()` and the scheduler's horizon (ten years).
pub const MAX_HORIZON_DAYS: i32 = 3660;
/// Most dates a series contributes.
pub const MAX_OCCURRENCES: usize = 500;

/// The text, task and page a reminder belongs to (`ReminderSource`).
#[derive(Debug, Clone, Default)]
pub(crate) struct ReminderSource {
    /// Markdown text of the reminder's block; for a bare reminder bullet the text of the nearest
    /// enclosing list item with text or a task (through further bare bullets).
    pub text: String,
    pub task: Option<Arc<Task>>,
    pub page_title: String,
}

/// A reminder with its place, borrowed: `ReminderRef`'s fields without copying them. Every
/// reminder of a block carries the block's text, so copying a reminder costs the block's size —
/// a block of thousands of reminders made the calendar quadratic (`QString` shares it in the C++).
#[derive(Clone, Copy)]
pub(crate) struct ReminderView<'a> {
    pub path: &'a Arc<str>,
    pub block: usize,
    pub reminder: &'a Reminder,
    pub task: Option<&'a Arc<Task>>,
}

impl<'a> From<&'a ReminderRef> for ReminderView<'a> {
    fn from(r: &'a ReminderRef) -> Self {
        ReminderView {
            path: &r.path,
            block: r.block,
            reminder: &r.reminder,
            task: r.task.as_ref(),
        }
    }
}

/// The source of `r` in its note (`None`: unknown note).
pub(crate) fn source_of(note: Option<&ParsedNote>, r: ReminderView<'_>) -> ReminderSource {
    let mut src = ReminderSource {
        text: r.reminder.text.clone(),
        task: r.task.cloned(),
        page_title: String::new(),
    };
    let Some(note) = note else {
        return src;
    };
    src.page_title = note.title.clone();
    // A bare "- ⏰ …" bullet belongs to its parent item — through further bare bullets — but not
    // to a quote or callout that merely contains the list.
    let mut b = r.block;
    while src.task.is_none() && src.text.trim().is_empty() && b < note.blocks.len() {
        let block = &note.blocks[b];
        let Some(p) = block.parent else { break };
        if block.kind != BlockKind::ListItem || p >= b {
            break;
        }
        let parent = &note.blocks[p];
        if parent.kind != BlockKind::ListItem {
            break;
        }
        src.text = parent.text.to_string();
        src.task = parent.task.clone();
        b = p;
    }
    src
}

/// May the reminder have a date within [from, to]?
pub(crate) fn may_occur_within(r: &Reminder, from: Date, to: Date) -> bool {
    !r.recurrence.is_empty() || (r.at.date >= from && r.at.date <= to)
}

/// The reminders of a note that may have a date within [from, to] (blocks in document order).
pub(crate) fn reminders_of<'a>(
    path: &'a Arc<str>,
    note: &'a ParsedNote,
    from: Date,
    to: Date,
) -> Vec<ReminderView<'a>> {
    let mut out = Vec::new();
    if !note.reminders.iter().any(|r| may_occur_within(r, from, to)) {
        return out;
    }
    for (i, block) in note.blocks.iter().enumerate() {
        for r in &block.reminders {
            if may_occur_within(r, from, to) {
                out.push(ReminderView {
                    path,
                    block: i,
                    reminder: r,
                    task: block.task.as_ref(),
                });
            }
        }
    }
    out
}

/// The same for every note, from the index's reminder list (notes by path).
pub(crate) fn for_each_note_reminders(
    index: &VaultIndex,
    from: Date,
    to: Date,
    visit: &mut dyn FnMut(&Arc<str>, &[ReminderView<'_>]),
) {
    let all = index.reminders();
    let mut refs: Vec<ReminderView<'_>> = Vec::new();
    let mut i = 0;
    while i < all.len() {
        let path = &all[i].path;
        refs.clear();
        while i < all.len() && all[i].path == *path {
            if may_occur_within(&all[i].reminder, from, to) {
                refs.push(ReminderView::from(&all[i]));
            }
            i += 1;
        }
        if !refs.is_empty() {
            visit(path, &refs);
        }
    }
}

/// Done or cancelled: reminders of such tasks never fire, recurring tasks stop expanding.
pub(crate) fn is_closed(task: &Task) -> bool {
    matches!(task.status, TaskStatus::Done | TaskStatus::Cancelled)
}

pub(crate) fn is_closed_opt(task: &Option<Arc<Task>>) -> bool {
    task.as_deref().is_some_and(is_closed)
}

/// The parsed rule of a canonical recurrence text.
pub(crate) fn rule_of(recurrence: &str) -> Option<RecurrenceRule> {
    if recurrence.trim().is_empty() {
        return None;
    }
    parse_recurrence(recurrence)
}

/// The date a recurring task's series follows: due, else scheduled, else start.
pub(crate) fn series_reference(task: &Task) -> Option<DateSpec> {
    task.due.or(task.scheduled).or(task.start)
}

fn add_days(date: Date, days: i64) -> Option<Date> {
    date.checked_add(days.days()).ok()
}

/// Dates of `date` within [from, to] (see `reminders_p.h`'s `datesWithin`).
pub(crate) fn dates_within(
    date: DateSpec,
    rule: Option<&RecurrenceRule>,
    from: Date,
    to: Date,
    reference: Option<DateSpec>,
) -> Vec<DateSpec> {
    if from > to {
        return Vec::new();
    }
    let Some(rule) = rule else {
        if date.date >= from && date.date <= to {
            return vec![date];
        }
        return Vec::new();
    };
    let base = reference.map_or(date.date, |r| r.date);
    let offset = days_between(base, date.date);
    let (Some(base_from), Some(base_to)) = (add_days(from, -offset), add_days(to, -offset)) else {
        return Vec::new();
    };
    occurrences_between(
        rule,
        &DateSpec::new(base, date.time),
        base_from,
        base_to,
        MAX_OCCURRENCES,
    )
    .into_iter()
    .filter_map(|o| add_days(o.date, offset).map(|d| DateSpec::new(d, date.time)))
    .collect()
}

/// `QDate::daysTo`.
pub(crate) fn days_between(a: Date, b: Date) -> i64 {
    i64::from((b - a).get_days())
}

/// The dates of a reminder within [from, to]: one-off, or (when `expand` and the block has a
/// valid rule) its series.
pub(crate) fn reminder_dates(
    r: ReminderView<'_>,
    expand: bool,
    from: Date,
    to: Date,
) -> Vec<DateSpec> {
    let rule = if expand {
        rule_of(&r.reminder.recurrence)
    } else {
        None
    };
    let reference = match (&rule, r.task) {
        (Some(_), Some(task)) if !task.recurrence.trim().is_empty() => series_reference(task),
        _ => None,
    };
    dates_within(r.reminder.at, rule.as_ref(), from, to, reference)
}

// ---- plain text ---------------------------------------------------------------------------------

/// Most UTF-16 units of a referenced block's Markdown read for its text in a title.
const MAX_REF_SOURCE: usize = 1000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharRole {
    Text,
    Verbatim,
    Drop,
}

/// Code spans: a backtick run is closed by the next run of the same length.
fn mark_code_spans(text: &[char], roles: &mut [CharRole]) {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i] != '`' || roles[i] != CharRole::Text {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < text.len() && text[j] == '`' && roles[j] == CharRole::Text {
            j += 1;
        }
        runs.push((i, j));
        i = j;
    }
    let mut next = vec![None; runs.len()];
    let mut later_by_length: HashMap<usize, usize> = HashMap::new();
    for r in (0..runs.len()).rev() {
        let length = runs[r].1 - runs[r].0;
        next[r] = later_by_length.get(&length).copied();
        later_by_length.insert(length, r);
    }
    let mut r = 0;
    while r < runs.len() {
        let Some(n) = next[r] else {
            r += 1;
            continue;
        };
        let (open, close) = (runs[r], runs[n]);
        roles[open.0..open.1].fill(CharRole::Drop);
        roles[open.1..close.0].fill(CharRole::Verbatim);
        roles[close.0..close.1].fill(CharRole::Drop);
        r = n + 1;
    }
}

/// `QChar::isSpace` of the UTF-16 unit at a position: an astral character's halves are none.
fn unit_space(c: char) -> bool {
    (c as u32) < 0x10000 && is_space(c)
}

fn unit_word(c: char) -> bool {
    (c as u32) < 0x10000 && is_letter_or_number(c)
}

/// Emphasis pairs (`**`, `__`, `~~`, `==`) on one line.
fn mark_emphasis(text: &[char], roles: &mut [CharRole]) {
    const MARKERS: [char; 4] = ['*', '_', '~', '='];
    let mut open: [Option<usize>; 4] = [None; 4];
    // A neighbour of a marker: `i` may be before the text (None) or past it.
    let space_at = |i: Option<usize>| i.and_then(|i| text.get(i)).is_none_or(|&c| unit_space(c));
    let word_at = |i: Option<usize>| i.and_then(|i| text.get(i)).is_some_and(|&c| unit_word(c));
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if c == '\n' || c == '\r' {
            open = [None; 4];
            i += 1;
            continue;
        }
        let kind = MARKERS.iter().position(|&m| m == c);
        let Some(kind) = kind else {
            i += 1;
            continue;
        };
        if i + 1 >= text.len()
            || text[i + 1] != c
            || roles[i] != CharRole::Text
            || roles[i + 1] != CharRole::Text
        {
            i += 1;
            continue;
        }
        let underscore = c == '_';
        let before = i.checked_sub(1);
        match open[kind] {
            Some(opener)
                if !space_at(before) && i > opener + 2 && !(underscore && word_at(Some(i + 2))) =>
            {
                roles[opener] = CharRole::Drop;
                roles[opener + 1] = CharRole::Drop;
                roles[i] = CharRole::Drop;
                roles[i + 1] = CharRole::Drop;
                open[kind] = None;
            }
            None if !space_at(Some(i + 2)) && !(underscore && word_at(before)) => {
                open[kind] = Some(i);
            }
            _ => {}
        }
        i += 2;
    }
}

/// `text` without code span backticks and emphasis markers; `verbatim` (char ranges) kept.
fn strip_inline_markup(text: &str, verbatim: &[(usize, usize)]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut roles = vec![CharRole::Text; chars.len()];
    for &(from, to) in verbatim {
        roles[from..to].fill(CharRole::Verbatim);
    }
    mark_code_spans(&chars, &mut roles);
    mark_emphasis(&chars, &mut roles);
    chars
        .iter()
        .zip(&roles)
        .filter(|(_, r)| **r != CharRole::Drop)
        .map(|(c, _)| *c)
        .collect()
}

/// The text a link shows in a plain-text title (inserted verbatim).
fn link_text(link: &Link, source: &str, index: Option<&VaultIndex>) -> String {
    match link.kind {
        LinkKind::Wiki | LinkKind::Embed => {
            if !link.display.is_empty() {
                return strip_inline_markup(&link.display, &[]);
            }
            if !link.target.is_empty() {
                return if link.heading.is_empty() {
                    link.target.clone()
                } else {
                    format!("{} > {}", link.target, link.heading)
                };
            }
            return link.heading.clone();
        }
        LinkKind::Markdown => {
            return if link.display.is_empty() {
                link.target.clone()
            } else {
                strip_inline_markup(&link.display, &[])
            };
        }
        LinkKind::BlockRef | LinkKind::BlockEmbed => {
            if let Some(index) = index
                && let Some(r) = index.block_by_id(&link.block_id)
                && let Some(note) = index.note(&r.path)
                && let Some(block) = note.blocks.get(r.block)
            {
                // One level only, and a title's worth.
                let text = brulion_qt::left(&block.text, MAX_REF_SOURCE);
                return elide(&plain_text(text, None), MAX_TITLE_LENGTH);
            }
        }
        LinkKind::Url => return link.target.clone(),
    }
    source[link.from..link.to].to_owned()
}

/// Plain text of inline Markdown for titles (see `reminders_p.h`'s `plainText`).
pub fn plain_text(raw: &str, index: Option<&VaultIndex>) -> String {
    let unlocked;
    let markdown = if brulion_markdown::encrypted::may_contain_encrypted(raw) {
        unlocked = brulion_markdown::encrypted::replace_encrypted_fragments(raw, "\u{1F512}");
        unlocked.as_str()
    } else {
        raw
    };
    let scan = brulion_markdown::inlines::extract_inline(markdown, 0, 0);
    let mut out = String::with_capacity(markdown.len());
    let mut links = Vec::new(); // char ranges of link texts in `out`
    let mut out_chars = 0usize;
    let mut pos = 0;
    for link in &scan.links {
        if link.from < pos || link.to > markdown.len() || link.from >= link.to {
            continue;
        }
        let before = &markdown[pos..link.from];
        out.push_str(before);
        out_chars += before.chars().count();
        let from = out_chars;
        let text = link_text(link, markdown, index);
        out_chars += text.chars().count();
        out.push_str(&text);
        links.push((from, out_chars));
        pos = link.to;
    }
    out.push_str(&markdown[pos..]);
    brulion_qt::simplified(&strip_inline_markup(&out, &links))
}

/// `text` cut to at most `max` UTF-16 units with "…" (never splitting a surrogate pair).
pub fn elide(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= max {
        return text.to_owned();
    }
    let mut cut = max - 1;
    if cut > 0 && (0xD800..0xDC00).contains(&units[cut - 1]) {
        cut -= 1;
    }
    let mut s = String::from_utf16_lossy(&units[..cut]);
    while s.ends_with(is_space) {
        s.pop();
    }
    s.push('…');
    s
}

// ---- time ---------------------------------------------------------------------------------------

/// A local wall-clock time as a local `QDateTime` resolves it (a gap: the time read with the
/// offset before it, so later; an overlap: the earlier). `None` outside jiff's range.
pub fn local(dt: DateTime, tz: &TimeZone) -> Option<ZonedDateTime> {
    tz.to_ambiguous_zoned_datetime(dt).compatible().ok()
}

/// `DateSpec::toLocalDateTime()` (no time: midnight).
pub(crate) fn spec_local(spec: &DateSpec, tz: &TimeZone) -> Option<ZonedDateTime> {
    local(
        spec.date.to_datetime(spec.time.unwrap_or(Time::midnight())),
        tz,
    )
}

/// `QDateTime::addDays` of a local time: the wall-clock date moves, the time stays. A time the
/// new date has twice or not at all resolves as Qt's `massageAdjustedDateTime` does: forward
/// (`days` ≥ 0) relative to before the transition (a gap: later; an overlap: the earlier, as
/// [`local`]), backward relative to after it (a gap: earlier; an overlap: the later).
pub(crate) fn add_local_days(t: &ZonedDateTime, days: i64) -> Option<ZonedDateTime> {
    let date = add_days(t.date(), days)?;
    let dt = date.to_datetime(t.time());
    if days >= 0 {
        return local(dt, t.time_zone());
    }
    let ambiguous = t.time_zone().to_ambiguous_zoned_datetime(dt);
    let resolved = if ambiguous.is_ambiguous() {
        if matches!(ambiguous.offset(), jiff::tz::AmbiguousOffset::Gap { .. }) {
            ambiguous.earlier()
        } else {
            ambiguous.later()
        }
    } else {
        ambiguous.compatible()
    };
    resolved.ok()
}

/// `QDateTime::addSecs`.
pub(crate) fn add_secs(t: &ZonedDateTime, secs: i64) -> Option<ZonedDateTime> {
    t.checked_add(jiff::SignedDuration::from_secs(secs)).ok()
}

/// Local "yyyy-MM-ddTHH:mm:ss.zzz" (no zone: wall-clock time).
pub fn format_stamp(t: &ZonedDateTime) -> String {
    let d = t.datetime();
    format!(
        "{}T{:02}:{:02}:{:02}.{:03}",
        brulion_dates::iso_date(d.date()),
        d.hour(),
        d.minute(),
        d.second(),
        d.subsec_nanosecond() / 1_000_000
    )
}

/// [`format_stamp`]'s text back as a local time in `tz`; `None` when unparseable.
pub fn parse_stamp(text: &str, tz: &TimeZone) -> Option<ZonedDateTime> {
    let (date, time) = text.split_once('T')?;
    let date = brulion_dates::parse_iso_date(date)?;
    let time = parse_iso_time_ms(time)?;
    local(date.to_datetime(time), tz)
}

/// `QTime::fromString(text, Qt::ISODateWithMs)`: "HH:mm", "HH:mm:ss", "HH:mm:ss.zzz" (a
/// fraction of any length, rounded to milliseconds), "HH:mm:ss,zzz".
fn parse_iso_time_ms(text: &str) -> Option<Time> {
    let b = text.as_bytes();
    let two = |i: usize| -> Option<i8> {
        let d = b.get(i..i + 2)?;
        if !d.iter().all(u8::is_ascii_digit) {
            return None;
        }
        Some(((d[0] - b'0') * 10 + (d[1] - b'0')) as i8)
    };
    if b.len() < 5 || b[2] != b':' {
        return None;
    }
    let (h, m) = (two(0)?, two(3)?);
    if b.len() == 5 {
        return Time::new(h, m, 0, 0).ok();
    }
    if b[5] != b':' {
        return None;
    }
    let s = two(6)?;
    if b.len() == 8 {
        return Time::new(h, m, s, 0).ok();
    }
    if b[8] != b'.' && b[8] != b',' {
        return None;
    }
    let frac = &text[9..];
    if frac.is_empty() || !frac.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let value: f64 = format!("0.{frac}").parse().ok()?;
    let ms = (value * 1000.0).round() as i32;
    if ms >= 1000 {
        // Qt rounds 59.9996 up to the next second; never needed for its own stamps.
        return Time::new(h, m, s, 999_000_000).ok();
    }
    Time::new(h, m, s, ms * 1_000_000).ok()
}

/// First value ≥ `candidate` (wrapping from 2^31-1 to 1) not in `used`.
pub fn probe_native_id(candidate: i32, used: &HashSet<i32>) -> i32 {
    const MAX: i32 = 0x7FFF_FFFF;
    let mut value = candidate.max(1);
    while used.contains(&value) {
        value = if value == MAX { 1 } else { value + 1 };
    }
    value
}
