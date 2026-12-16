//! Time tracking and status history of tasks in Logseq's `:LOGBOOK:` drawer (`logbook.h`,
//! docs/SYNTAX.md §5 "Time tracking and status history").
//!
//! ```text
//!   - DOING Napisać raport
//!     :LOGBOOK:
//!     CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00
//!     CLOCK: [2026-11-03 Tue 11:00:00]
//!     State "DOING"      from "TODO"       [2026-11-03 Tue 11:00]
//!     :END:
//! ```
//!
//! A `CLOCK:` line with one timestamp is a running clock. Timestamps are local wall-clock time
//! (`jiff::civil::DateTime`, never converted through UTC to be stored); the day name is written in
//! English and ignored when read. Elapsed time is measured between the two local times in the time
//! zone passed in (the C++ uses the process's local zone), so a clock across a daylight-saving
//! change counts the hours that really passed; a local time in a gap or a fold reads as Qt's
//! `QDateTime` reads it (jiff's "compatible" disambiguation). The written `=> HH:MM:SS` is read
//! only when the timestamps give none. Overlapping entries of one task count once.
//!
//! Edits are "content in -> content out" on a whole file and the task block at `line` (any line
//! of it): only the drawer's lines change (or the drawer is added after the block's first line and
//! its planning / property lines), line endings and every other byte stay as they were.
//!
//! [`set_task_status_logged`] / [`toggle_task_logged`] are [`crate::set_task_status`] /
//! [`crate::toggle_task`] that also write the history ([`StatusLogOptions`]).
//!
//! Difference from the C++: [`StatusLogOptions::now`] is always a valid time (the C++ accepts an
//! invalid `QDateTime`, which writes an empty `✅` date).

use std::collections::BTreeMap;

use brulion_dates::{Date, TimeZone};
use brulion_text::{Eol, Line, preferred_eol, split_lines};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::is_digit;
use jiff::civil::{DateTime, Time};
use jiff::{Timestamp, ToSpan};

use crate::edit::{set_task_status, toggle_task};
use crate::lines::{byte_at, is_ascii_digit, is_space_or_tab, leading_whitespace};
use crate::parse::{block_at_line, parse_note};
use crate::structure::{StructureOptions, parse_structure};
use crate::tasks::{keyword_for, status_from_keyword};
use crate::types::{BlockKind, ParsedNote, TaskStatus, VaultConfig};

/// The longest a clock can be (366 days): a closed entry longer than that does not read, a
/// running one that has run longer counts nothing.
pub const MAX_CLOCK_SECONDS: i64 = 366 * 24 * 3600;

/// One `CLOCK:` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockEntry {
    /// Local time.
    pub start: DateTime,
    /// Local time; `None` while the clock runs.
    pub end: Option<DateTime>,
    /// Elapsed seconds of a closed entry.
    pub seconds: i64,
    /// Line of the scanned text (0-based).
    pub line: usize,
}

impl ClockEntry {
    pub fn running(&self) -> bool {
        self.end.is_none()
    }
}

/// One status change line: org mode's `State "DONE" from "TODO" [2026-11-03 Tue 10:25]` (written
/// without org's leading "- "; read with or without it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusChange {
    /// The keyword as written ("DONE").
    pub to: String,
    /// "" when the line names none.
    pub from: String,
    /// Local time.
    pub at: DateTime,
    pub line: usize,
}

/// What a block's `:LOGBOOK:` drawers hold.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Logbook {
    /// A `:LOGBOOK:` drawer was found.
    pub present: bool,
    pub clocks: Vec<ClockEntry>,
    pub changes: Vec<StatusChange>,
    /// `CLOCK:` / `State` lines that do not read: bad timestamps, an end before the start without
    /// a `=>` duration, a clock longer than [`MAX_CLOCK_SECONDS`], a running clock before the
    /// last one (only the last of them runs).
    pub malformed: usize,
}

impl Logbook {
    /// The running entry (the last one without an end).
    pub fn running(&self) -> Option<&ClockEntry> {
        self.clocks.iter().rev().find(|c| c.running())
    }
}

const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn is_logbook_start(line: &str) -> bool {
    line.trim() == ":LOGBOOK:"
}

fn is_drawer_end_line(line: &str) -> bool {
    line.trim() == ":END:"
}

/// Seconds since the epoch of the local time `dt` in `zone` (a time in a gap or a fold as Qt
/// reads it). Out of jiff's range (years near ±9999): the wall-clock time as if in UTC.
pub fn epoch_seconds(dt: DateTime, zone: &TimeZone) -> i64 {
    match zone.to_ambiguous_timestamp(dt).compatible() {
        Ok(t) => t.as_second(),
        Err(_) => {
            let days = dt
                .date()
                .since(jiff::civil::date(1970, 1, 1))
                .map_or(0, |s| i64::from(s.get_days()));
            days * 86400
                + i64::from(dt.hour()) * 3600
                + i64::from(dt.minute()) * 60
                + i64::from(dt.second())
        }
    }
}

/// `QDateTime::secsTo` of two local times.
fn secs_to(a: DateTime, b: DateTime, zone: &TimeZone) -> i64 {
    epoch_seconds(b, zone) - epoch_seconds(a, zone)
}

fn digits_at(s: &str, i: usize, n: usize) -> Option<u32> {
    let b = s.as_bytes();
    if i + n > b.len() || !b[i..i + n].iter().all(|&c| is_ascii_digit(c)) {
        return None;
    }
    s[i..i + n].parse().ok()
}

fn skip_blanks(s: &str, mut i: usize) -> usize {
    while is_space_or_tab(byte_at(s, i)) {
        i += 1;
    }
    i
}

/// PCRE's `\s` (no Unicode properties).
fn is_pcre_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// The inside of `[2026-11-03 Tue 10:00:00]`:
/// `^[ \t]*(\d{4})-(\d{2})-(\d{2})(?:[ \t]+[^\d\s\]]+)?[ \t]+(\d{1,2}):(\d{2})(?::(\d{2}))?[ \t]*$`.
/// Invalid dates or times: `None`.
fn parse_stamp(inner: &str) -> Option<DateTime> {
    let b = inner.as_bytes();
    let mut i = skip_blanks(inner, 0);
    let y = digits_at(inner, i, 4)?;
    if byte_at(inner, i + 4) != b'-' {
        return None;
    }
    let mo = digits_at(inner, i + 5, 2)?;
    if byte_at(inner, i + 7) != b'-' {
        return None;
    }
    let d = digits_at(inner, i + 8, 2)?;
    i += 10;
    // An optional day name (any word without digits, also a Polish "wt.").
    let j = skip_blanks(inner, i);
    if j > i && j < b.len() && !is_ascii_digit(b[j]) && !is_pcre_space(b[j]) && b[j] != b']' {
        let mut k = j;
        while k < b.len() && !is_ascii_digit(b[k]) && !is_pcre_space(b[k]) && b[k] != b']' {
            k += 1;
        }
        i = k;
    }
    let t = skip_blanks(inner, i);
    if t == i {
        return None;
    }
    let mut k = t;
    while k < b.len() && is_ascii_digit(b[k]) && k - t < 3 {
        k += 1;
    }
    if !(1..=2).contains(&(k - t)) || byte_at(inner, k) != b':' {
        return None;
    }
    let h: u32 = inner[t..k].parse().ok()?;
    let mi = digits_at(inner, k + 1, 2)?;
    let mut end = k + 3;
    let mut sec = 0;
    if byte_at(inner, end) == b':'
        && let Some(s) = digits_at(inner, end + 1, 2)
        && inner[end + 3..].bytes().all(is_space_or_tab)
    {
        sec = s;
        end += 3;
    }
    if !inner[end..].bytes().all(is_space_or_tab) {
        return None;
    }
    // QDate has no year 0.
    if y == 0 || h > 23 || mi > 59 || sec > 59 {
        return None;
    }
    let date = Date::new(
        i16::try_from(y).ok()?,
        i8::try_from(mo).ok()?,
        i8::try_from(d).ok()?,
    )
    .ok()?;
    let time = Time::new(h as i8, mi as i8, sec as i8, 0).ok()?;
    Some(date.to_datetime(time))
}

/// `[…]` at `i` (no `]`, CR or LF inside): the inside's range and the index after `]`.
fn bracket_at(s: &str, i: usize) -> Option<(usize, usize, usize)> {
    if byte_at(s, i) != b'[' {
        return None;
    }
    let b = s.as_bytes();
    let mut k = i + 1;
    while k < b.len() && !matches!(b[k], b']' | b'\r' | b'\n') {
        k += 1;
    }
    (byte_at(s, k) == b']').then_some((i + 1, k, k + 1))
}

fn blanks_to_end(s: &str, i: usize) -> bool {
    s[i..].bytes().all(is_space_or_tab)
}

/// The written duration `(\d+):(\d{2})(?::(\d{2}))?` at `i` followed by blanks to the end: the
/// hours' text, minutes, seconds.
fn written_duration(s: &str, i: usize) -> Option<(&str, u32, u32)> {
    let b = s.as_bytes();
    let mut k = i;
    while k < b.len() && is_ascii_digit(b[k]) {
        k += 1;
    }
    if k == i || byte_at(s, k) != b':' {
        return None;
    }
    let m = digits_at(s, k + 1, 2)?;
    let after = k + 3;
    if byte_at(s, after) == b':'
        && let Some(sec) = digits_at(s, after + 1, 2)
        && blanks_to_end(s, after + 3)
    {
        return Some((&s[i..k], m, sec));
    }
    blanks_to_end(s, after).then_some((&s[i..k], m, 0))
}

/// The parts of a `CLOCK:` line:
/// `^[ \t]*CLOCK:[ \t]*\[([^\]\r\n]*)\](?:[ \t]*--[ \t]*\[([^\]\r\n]*)\](?:[ \t]*=>[ \t]*(\d+):(\d{2})(?::(\d{2}))?)?)?[ \t]*$`
struct ClockMatch<'s> {
    start: &'s str,
    end: Option<&'s str>,
    duration: Option<(&'s str, u32, u32)>,
}

fn match_clock(line: &str) -> Option<ClockMatch<'_>> {
    let i = skip_blanks(line, 0);
    if !line[i..].starts_with("CLOCK:") {
        return None;
    }
    let (s0, s1, after1) = bracket_at(line, skip_blanks(line, i + 6))?;
    let start = &line[s0..s1];
    // With an end.
    let d = skip_blanks(line, after1);
    if line[d..].starts_with("--")
        && let Some((e0, e1, after2)) = bracket_at(line, skip_blanks(line, d + 2))
    {
        let end = &line[e0..e1];
        let a = skip_blanks(line, after2);
        if line[a..].starts_with("=>")
            && let Some(duration) = written_duration(line, skip_blanks(line, a + 2))
        {
            return Some(ClockMatch {
                start,
                end: Some(end),
                duration: Some(duration),
            });
        }
        if blanks_to_end(line, after2) {
            return Some(ClockMatch {
                start,
                end: Some(end),
                duration: None,
            });
        }
    }
    blanks_to_end(line, after1).then_some(ClockMatch {
        start,
        end: None,
        duration: None,
    })
}

/// A `CLOCK:` line as the entry of line `index`; `None` when it does not read.
fn clock_entry(line: &str, index: usize, zone: &TimeZone) -> Option<ClockEntry> {
    let m = match_clock(line)?;
    let start = parse_stamp(m.start)?;
    let mut e = ClockEntry {
        start,
        end: None,
        seconds: 0,
        line: index,
    };
    let Some(end_text) = m.end else {
        return Some(e); // a running clock
    };
    let end = parse_stamp(end_text)?;
    e.end = Some(end);
    e.seconds = secs_to(start, end, zone);
    if e.seconds < 0 {
        // The timestamps give no duration (an hour repeated when the clocks went back, a hand
        // edit): the written one, else the line does not count.
        let (hours, minutes, seconds) = m.duration?;
        let hours: i64 = hours.parse().ok()?;
        if hours > MAX_CLOCK_SECONDS / 3600 {
            return None;
        }
        e.seconds = hours * 3600 + i64::from(minutes) * 60 + i64::from(seconds);
    }
    if e.seconds > MAX_CLOCK_SECONDS {
        return None;
    }
    Some(e)
}

/// `^[ \t]*(?:[-+*][ \t]+)?State[ \t]+"([^"\r\n]*)"(?:[ \t]+from(?:[ \t]+"([^"\r\n]*)")?)?[ \t]+\[([^\]\r\n]*)\][ \t]*(?:\\\\)?[ \t]*$`:
/// to, from, the timestamp's inside.
fn match_state(line: &str) -> Option<(&str, &str, &str)> {
    let mut i = skip_blanks(line, 0);
    if matches!(byte_at(line, i), b'-' | b'+' | b'*') && is_space_or_tab(byte_at(line, i + 1)) {
        i = skip_blanks(line, i + 1);
    }
    if !line[i..].starts_with("State") {
        return None;
    }
    let q = skip_blanks(line, i + 5);
    if q == i + 5 {
        return None;
    }
    let quoted = |at: usize| -> Option<(usize, usize, usize)> {
        if byte_at(line, at) != b'"' {
            return None;
        }
        let b = line.as_bytes();
        let mut k = at + 1;
        while k < b.len() && !matches!(b[k], b'"' | b'\r' | b'\n') {
            k += 1;
        }
        (byte_at(line, k) == b'"').then_some((at + 1, k, k + 1))
    };
    let (t0, t1, after_to) = quoted(q)?;
    let to = &line[t0..t1];
    // The timestamp and the end: `[ \t]+\[…\][ \t]*(?:\\\\)?[ \t]*$` at `at`.
    let tail = |at: usize| -> Option<&str> {
        let b0 = skip_blanks(line, at);
        if b0 == at {
            return None;
        }
        let (s0, s1, after) = bracket_at(line, b0)?;
        let mut e = skip_blanks(line, after);
        if line[e..].starts_with("\\\\") {
            e += 2;
        }
        blanks_to_end(line, e).then_some(&line[s0..s1])
    };
    let f = skip_blanks(line, after_to);
    if f > after_to && line[f..].starts_with("from") {
        let after_from = f + 4;
        let g = skip_blanks(line, after_from);
        if g > after_from
            && let Some((g0, g1, after_quote)) = quoted(g)
            && let Some(stamp) = tail(after_quote)
        {
            return Some((to, &line[g0..g1], stamp));
        }
        if let Some(stamp) = tail(after_from) {
            return Some((to, "", stamp));
        }
    }
    tail(after_to).map(|stamp| (to, "", stamp))
}

/// One logbook line read into `out`.
fn read_line(line: &str, index: usize, out: &mut Logbook, zone: &TimeZone) {
    let t = line.trim();
    if t.starts_with("CLOCK:") {
        match clock_entry(line, index, zone) {
            Some(entry) => out.clocks.push(entry),
            None => out.malformed += 1,
        }
        return;
    }
    if t.starts_with("State ")
        || t.starts_with("- State")
        || t.starts_with("+ State")
        || t.starts_with("* State")
    {
        match match_state(line).and_then(|(to, from, stamp)| Some((to, from, parse_stamp(stamp)?)))
        {
            Some((to, from, at)) => out.changes.push(StatusChange {
                to: to.to_string(),
                from: from.to_string(),
                at,
                line: index,
            }),
            None => out.malformed += 1,
        }
    }
}

/// Read the `:LOGBOOK:` drawers (`:LOGBOOK:` … `:END:`, upper case as the parser's drawers) of
/// `text` — a block's lines ("\n", "\r\n"); other drawers and lines outside drawers are ignored.
/// Closed clocks' durations are measured in `zone`.
pub fn read_logbook_in(text: &str, zone: &TimeZone) -> Logbook {
    let mut out = Logbook::default();
    let mut inside = false;
    for (index, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !inside {
            if is_logbook_start(line) {
                inside = true;
                out.present = true;
            }
        } else if is_drawer_end_line(line) {
            inside = false;
        } else {
            read_line(line, index, &mut out, zone);
        }
    }
    // Only the last clock without an end runs; earlier ones were never closed (one pass: a drawer
    // of a hostile note may hold thousands of them).
    if let Some(keep) = out.running().map(|c| c.line) {
        let before = out.clocks.len();
        out.clocks.retain(|c| !c.running() || c.line == keep);
        out.malformed += before - out.clocks.len();
    }
    out
}

/// Closed intervals [start, end) of the entries as instants (seconds since the epoch), merged
/// where they overlap. A running clock counts up to `now`, unless it has run longer than a clock
/// can be.
fn merged_intervals(
    clocks: &[ClockEntry],
    now: Option<DateTime>,
    zone: &TimeZone,
) -> Vec<(i64, i64)> {
    let mut spans: Vec<(i64, i64)> = Vec::new();
    let now_s = now.map(|n| epoch_seconds(n, zone));
    for c in clocks {
        let s = epoch_seconds(c.start, zone);
        if c.running() {
            if let Some(n) = now_s
                && n > s
                && n - s <= MAX_CLOCK_SECONDS
            {
                spans.push((s, n));
            }
        } else if c.seconds > 0 {
            spans.push((s, s + c.seconds));
        }
    }
    spans.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::with_capacity(spans.len());
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.0 <= last.1 => last.1 = last.1.max(span.1),
            _ => merged.push(span),
        }
    }
    merged
}

/// Seconds clocked by the closed entries, overlapping ones counted once (in `zone`).
pub fn clocked_seconds(clocks: &[ClockEntry], zone: &TimeZone) -> i64 {
    merged_intervals(clocks, None, zone)
        .iter()
        .map(|(s, e)| e - s)
        .sum()
}

/// The same per local day (entries split at midnight); a running entry counts up to `now` when
/// given, after its start and no more than [`MAX_CLOCK_SECONDS`] after it. Days without time are
/// left out.
pub fn clocked_seconds_by_day(
    clocks: &[ClockEntry],
    now: Option<DateTime>,
    zone: &TimeZone,
) -> BTreeMap<Date, i64> {
    let mut out: BTreeMap<Date, i64> = BTreeMap::new();
    let local_date =
        |s: i64| -> Option<Date> { Some(zone.to_datetime(Timestamp::from_second(s).ok()?).date()) };
    for (s, e) in merged_intervals(clocks, now, zone) {
        let (Some(first), Some(last)) = (local_date(s), local_date(e)) else {
            continue;
        };
        let mut day = first;
        while day <= last {
            let Ok(next) = day.checked_add(1.day()) else {
                break;
            };
            // The day's own midnights in local time (23 or 25 hours on a daylight-saving change).
            let day_start = epoch_seconds(day.to_datetime(Time::midnight()), zone);
            let day_end = epoch_seconds(next.to_datetime(Time::midnight()), zone);
            let seconds = e.min(day_end) - s.max(day_start);
            if seconds > 0 {
                *out.entry(day).or_insert(0) += seconds;
            }
            day = next;
        }
    }
    out
}

/// `[2026-11-03 Tue 10:00:00]` (with `seconds` false `[2026-11-03 Tue 10:00]`, org mode's form).
pub fn format_clock_timestamp(local: DateTime, seconds: bool) -> String {
    let d = local.date();
    let day = DAY_NAMES[d.weekday().to_monday_zero_offset() as usize];
    let mut out = format!(
        "[{:04}-{:02}-{:02} {} {:02}:{:02}",
        d.year(),
        d.month(),
        d.day(),
        day,
        local.hour(),
        local.minute()
    );
    if seconds {
        out.push_str(&format!(":{:02}", local.second()));
    }
    out.push(']');
    out
}

/// `00:25:00`; hours grow past two digits (`123:05:00`); negative counts as 0.
pub fn format_clock_duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    )
}

/// `CLOCK: [start]--[end] =>  HH:MM:SS`, or `CLOCK: [start]` without an end (a running clock).
pub fn format_clock_line(start: DateTime, end: Option<DateTime>, zone: &TimeZone) -> String {
    let mut out = format!("CLOCK: {}", format_clock_timestamp(start, true));
    if let Some(end) = end {
        out.push_str(&format!(
            "--{} =>  {}",
            format_clock_timestamp(end, true),
            format_clock_duration(secs_to(start, end, zone))
        ));
    }
    out
}

/// `State "DONE"       from "TODO"       [2026-11-03 Tue 10:25]` (org mode's padding).
pub fn format_status_change(to: &str, from: &str, at: DateTime) -> String {
    let quoted = |s: &str| {
        let mut q = format!("\"{s}\"");
        let width = utf16_len(&q);
        if width < 12 {
            q.extend(std::iter::repeat_n(' ', 12 - width));
        }
        q
    };
    format!(
        "State {} from {} {}",
        quoted(to),
        quoted(from),
        format_clock_timestamp(at, false)
    )
}

/// "1 h 05 min", "25 min", "45 s" (short, for chips and lists; no translation needed).
pub fn format_spent_time(seconds: i64) -> String {
    let seconds = seconds.max(0);
    if seconds < 60 {
        return format!("{seconds} s");
    }
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    if h == 0 {
        return format!("{m} min");
    }
    format!("{h} h {m:02} min")
}

// ---- edits ------------------------------------------------------------------------------------

/// Where a task block's logbook is (or goes) in the file's lines.
#[derive(Debug, Clone, Default)]
struct DrawerPlace {
    /// The task's block (index into ParsedNote::blocks).
    block: usize,
    /// The `:LOGBOOK:` line, `None` when there is none, and its `:END:` line.
    start: Option<usize>,
    end: Option<usize>,
    /// Where a new drawer goes (before this line index).
    insert_at: usize,
    /// Of the drawer's lines.
    indent: String,
    /// The block's own lines (children excluded).
    own: Vec<usize>,
}

/// `^[ \t]*(?:(?:SCHEDULED|DEADLINE):[ \t]*<|[A-Za-z0-9_-]+::(?:[ \t]|$))`
fn is_planning_or_property(line: &str) -> bool {
    let i = skip_blanks(line, 0);
    let rest = &line[i..];
    for kw in ["SCHEDULED:", "DEADLINE:"] {
        if let Some(r) = rest.strip_prefix(kw) {
            return byte_at(r, skip_blanks(r, 0)) == b'<';
        }
    }
    let b = rest.as_bytes();
    let mut k = 0;
    while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_' || b[k] == b'-') {
        k += 1;
    }
    k > 0 && rest[k..].starts_with("::") && (k + 2 == b.len() || is_space_or_tab(b[k + 2]))
}

/// The indentation of a list item's continuation lines: the first line's indentation and the
/// marker ("- ", "12. ") as spaces.
fn continuation_indent(first: &str) -> String {
    let indent = leading_whitespace(first);
    let rest = &first[indent.len()..];
    let mut units = 0; // UTF-16 units of the marker, as the C++ counts them
    let mut chars = rest.chars().peekable();
    match chars.peek() {
        Some('-' | '*' | '+') => units = 1,
        _ => {
            while let Some(&c) = chars.peek() {
                if !is_digit(c) {
                    break;
                }
                units += c.len_utf16();
                chars.next();
            }
            if matches!(chars.peek(), Some('.' | ')')) {
                units += 1;
            }
        }
    }
    let mut out = indent.to_string();
    out.extend(std::iter::repeat_n(' ', units + 1));
    out
}

fn drawer_place(
    content: &str,
    lines: &[Line<'_>],
    note: &ParsedNote,
    line: usize,
) -> Option<DrawerPlace> {
    let b = block_at_line(note, line)?;
    let block = &note.blocks[b];
    if block.kind != BlockKind::ListItem || block.task.is_none() || block.line >= lines.len() {
        return None;
    }
    let first = lines[block.line].text;
    if first.trim().starts_with('>') {
        return None; // inside a quote: its prefixes are not written here
    }
    let mut p = DrawerPlace {
        block: b,
        ..DrawerPlace::default()
    };
    // Only the lines the parser reads as text: a drawer in fenced code or in a `%%comment%%` is
    // none of the task's (a comment's text is blanked here).
    let st = parse_structure(content, StructureOptions::default());
    let texts = st.text_lines();
    let mut masked: Vec<&str> = Vec::new();
    for l in block.line..=block.own_end_line.min(lines.len().saturating_sub(1)) {
        let in_child = block.children.iter().any(|&c| {
            let child = &note.blocks[c];
            child.line <= l && l <= child.end_line
        });
        if in_child {
            continue;
        }
        match texts.get(l).copied().flatten() {
            Some(t) => masked.push(t),
            None if l == block.line => masked.push(first),
            None => continue,
        }
        p.own.push(l);
    }
    for (k, &l) in p.own.iter().enumerate().skip(1) {
        let t = masked[k];
        if p.start.is_none() && is_logbook_start(t) {
            p.start = Some(l);
        } else if p.start.is_some() && is_drawer_end_line(t) {
            p.end = Some(l);
            break;
        }
    }
    if p.start.is_some() && p.end.is_none() {
        return None; // an unclosed drawer: left alone
    }
    // The indentation: an existing continuation line's, else past the list marker.
    for &l in p.own.iter().skip(1) {
        let t = lines[l].text;
        if !t.trim().is_empty() {
            p.indent = leading_whitespace(t).to_string();
            if !p.indent.is_empty() {
                break;
            }
        }
    }
    if p.indent.is_empty() {
        p.indent = continuation_indent(first);
    }
    // A new drawer: after the first line and the planning / property lines right after it.
    let mut k = 1;
    while k < p.own.len() && p.own[k] == p.own[k - 1] + 1 && is_planning_or_property(masked[k]) {
        k += 1;
    }
    p.insert_at = p.own[k - 1] + 1;
    Some(p)
}

/// Insert `new_lines` before line `at` (each with the document's terminator; at the end of a
/// document without a final line break the previous line gets one).
fn insert_lines(lines: &[Line<'_>], at: usize, new_lines: &[String]) -> String {
    let eol = preferred_eol(lines, at.saturating_sub(1)).as_str();
    let at = at.min(lines.len());
    // At the end of a document without a final line break, the new last line goes without one.
    let at_end = at > 0 && lines[at - 1].eol == Eol::None;
    let mut out = String::new();
    for (k, l) in lines.iter().enumerate() {
        if k == at {
            for nl in new_lines {
                out.push_str(nl);
                out.push_str(eol);
            }
        }
        out.push_str(l.text);
        if k + 1 == at && at_end {
            out.push_str(eol);
        } else {
            out.push_str(l.eol.as_str());
        }
    }
    if at == lines.len() {
        for (k, nl) in new_lines.iter().enumerate() {
            out.push_str(nl);
            if !(at_end && k + 1 == new_lines.len()) {
                out.push_str(eol);
            }
        }
    }
    out
}

/// Add `new_line` at the end of the task's logbook at `place` (a new drawer when it has none).
fn append_to_logbook(lines: &[Line<'_>], place: &DrawerPlace, new_line: &str) -> String {
    if let (Some(start), Some(end)) = (place.start, place.end) {
        let line = format!("{}{new_line}", leading_whitespace(lines[start].text));
        return insert_lines(lines, end, &[line]);
    }
    let i = &place.indent;
    insert_lines(
        lines,
        place.insert_at,
        &[
            format!("{i}:LOGBOOK:"),
            format!("{i}{new_line}"),
            format!("{i}:END:"),
        ],
    )
}

/// The task's logbook as the file has it: where its drawer is, what it holds and the file line of
/// each scanned line.
struct FileLogbook {
    place: DrawerPlace,
    book: Logbook,
    /// File line of each scanned line (index = ClockEntry::line).
    file_lines: Vec<usize>,
}

fn file_logbook(
    content: &str,
    lines: &[Line<'_>],
    note: &ParsedNote,
    line: usize,
    zone: &TimeZone,
) -> Option<FileLogbook> {
    let place = drawer_place(content, lines, note, line)?;
    let mut out = FileLogbook {
        place,
        book: Logbook::default(),
        file_lines: Vec::new(),
    };
    let (Some(start), Some(end)) = (out.place.start, out.place.end) else {
        return Some(out);
    };
    let mut scanned = String::new();
    for &l in &out.place.own {
        if l < start || l > end {
            continue;
        }
        if !out.file_lines.is_empty() {
            scanned.push('\n');
        }
        scanned.push_str(lines[l].text);
        out.file_lines.push(l);
    }
    out.book = read_logbook_in(&scanned, zone);
    Some(out)
}

fn parse_plain(content: &str) -> ParsedNote {
    parse_note("", content, &VaultConfig::default(), &TimeZone::UTC)
}

/// The logbook of the task block at `line` as the file has it now (empty for a line that holds
/// no task).
pub fn task_logbook(content: &str, line: usize, zone: &TimeZone) -> Logbook {
    file_logbook(
        content,
        &split_lines(content),
        &parse_plain(content),
        line,
        zone,
    )
    .map(|b| b.book)
    .unwrap_or_default()
}

/// The first line of the task block containing `line`, `None` when there is none (a list item
/// that is a task; code, quotes and other blocks are not).
pub fn task_block_line(content: &str, line: usize) -> Option<usize> {
    let note = parse_plain(content);
    let b = block_at_line(&note, line)?;
    let block = &note.blocks[b];
    (block.kind == BlockKind::ListItem && block.task.is_some()).then_some(block.line)
}

/// Start a clock on the task at `line`: `CLOCK: [now]` at the end of its `:LOGBOOK:` drawer (the
/// drawer added when missing). A clock already running there, or no task: unchanged.
pub fn start_task_clock(content: &str, line: usize, now: DateTime, zone: &TimeZone) -> String {
    let lines = split_lines(content);
    match file_logbook(content, &lines, &parse_plain(content), line, zone) {
        Some(book) if book.book.running().is_none() => {
            append_to_logbook(&lines, &book.place, &format_clock_line(now, None, zone))
        }
        _ => content.to_string(),
    }
}

/// Stop the running clock of the task at `line` at `now` (not before its start): its line gets
/// `--[now] =>  HH:MM:SS`. No running clock: unchanged.
pub fn stop_task_clock(content: &str, line: usize, now: DateTime, zone: &TimeZone) -> String {
    let lines = split_lines(content);
    let Some(book) = file_logbook(content, &lines, &parse_plain(content), line, zone) else {
        return content.to_string();
    };
    let Some(running) = book.book.running() else {
        return content.to_string();
    };
    let Some(&file_line) = book.file_lines.get(running.line) else {
        return content.to_string();
    };
    let text = lines[file_line].text;
    let Some(at) = text.find("CLOCK:") else {
        return content.to_string();
    };
    let end = if epoch_seconds(now, zone) > epoch_seconds(running.start, zone) {
        now
    } else {
        running.start
    };
    let new_text = format!(
        "{}{}",
        &text[..at],
        format_clock_line(running.start, Some(end), zone)
    );
    let mut out = String::with_capacity(content.len() + 40);
    for (k, l) in lines.iter().enumerate() {
        out.push_str(if k == file_line { &new_text } else { l.text });
        out.push_str(l.eol.as_str());
    }
    out
}

/// Append a status change line (Logseq keywords: [`keyword_for`]) to the task's drawer.
pub fn log_status_change(
    content: &str,
    line: usize,
    from: TaskStatus,
    to: TaskStatus,
    now: DateTime,
) -> String {
    let note = parse_plain(content);
    let lines = split_lines(content);
    let Some(place) = drawer_place(content, &lines, &note, line) else {
        return content.to_string();
    };
    // The new keyword follows the workflow of the task's own one (LATER / NOW vs TODO / DOING).
    let marker = note.blocks[place.block]
        .task
        .as_ref()
        .map_or("", |t| t.marker.as_str());
    let previous = if status_from_keyword(marker).is_some() {
        marker
    } else {
        ""
    };
    append_to_logbook(
        &lines,
        &place,
        &format_status_change(&keyword_for(to, previous), &keyword_for(from, ""), now),
    )
}

/// How status changes are written (the app's "Log task status changes" setting).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusLogOptions {
    /// Write the history and Logseq's clock ([`set_task_status_logged`]).
    pub history: bool,
    /// Local time of the change; its date is [`set_task_status`]'s `today`.
    pub now: DateTime,
}

/// [`set_task_status`] and, with `options.history` on a block that was a task before: a status
/// change line, and as Logseq does — becoming doing starts the clock, leaving doing stops it.
pub fn set_task_status_logged(
    content: &str,
    line: usize,
    status: TaskStatus,
    options: &StatusLogOptions,
    zone: &TimeZone,
) -> String {
    let today = options.now.date();
    if !options.history {
        return set_task_status(content, line, status, today);
    }
    let note = parse_plain(content);
    let task = block_at_line(&note, line).and_then(|b| {
        let block = &note.blocks[b];
        (block.kind == BlockKind::ListItem)
            .then(|| block.task.as_ref().map(|t| (block.line, t.status)))
            .flatten()
    });
    let out = set_task_status(content, line, status, today);
    let Some((first, before)) = task else {
        return out;
    };
    if out == content || before == status {
        return out;
    }
    // A recurring task's next occurrence is inserted above it: the task moved down.
    let moved = split_lines(&out)
        .len()
        .saturating_sub(split_lines(content).len());
    let at = first + moved;
    let out = if status == TaskStatus::Doing {
        start_task_clock(&out, at, options.now, zone)
    } else if before == TaskStatus::Doing {
        stop_task_clock(&out, at, options.now, zone)
    } else {
        out
    };
    log_status_change(&out, at, before, status, options.now)
}

/// [`toggle_task`] with the logging of [`set_task_status_logged`].
pub fn toggle_task_logged(
    content: &str,
    line: usize,
    options: &StatusLogOptions,
    zone: &TimeZone,
) -> String {
    let note = parse_plain(content);
    let status = block_at_line(&note, line)
        .and_then(|b| note.blocks[b].task.as_ref())
        .map(|t| t.status);
    match status {
        Some(s) if options.history => {
            let closed = matches!(s, TaskStatus::Done | TaskStatus::Cancelled);
            let to = if closed {
                TaskStatus::Todo
            } else {
                TaskStatus::Done
            };
            set_task_status_logged(content, line, to, options, zone)
        }
        _ => toggle_task(content, line, options.now.date()),
    }
}
