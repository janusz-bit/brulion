//! Time spent on tasks (docs/SYNTAX.md §5 "Time tracking and status history", `tasktime.h`): the
//! `CLOCK:` entries of their `:LOGBOOK:` drawers summed per day, page, tag or task.
//!
//! Local wall-clock times are measured in a time zone passed in (the C++ reads the process's).

use std::collections::{BTreeMap, BTreeSet};

use brulion_markdown::{MAX_CLOCK_SECONDS, ParsedNote, Task};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use crate::vaultindex::{TaskRef, VaultIndex, page_level_tags};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeGroup {
    Day,
    Page,
    Tag,
    Task,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimeSummaryRow {
    /// Day: "YYYY-MM-DD"; Page: the note's path; Tag: the tag key ("" for tasks without tags);
    /// Task: "path:line".
    pub key: String,
    /// Day: the ISO date; Page: the note's title; Tag: the tag; Task: its text.
    pub label: String,
    pub seconds: i64,
    /// Tasks with time in the row.
    pub tasks: usize,
    /// Page and Task rows.
    pub path: String,
    /// Task rows: the task's first line.
    pub line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimeSummary {
    /// Day: by date; the others: most time first (ties by label).
    pub rows: Vec<TimeSummaryRow>,
    /// Every task's time once.
    pub total: i64,
    /// Tasks with time.
    pub tasks: usize,
}

/// The tags of a block as queries see them: its own, its ancestors' and the page's.
fn effective_tags(note: &ParsedNote, block: usize) -> Vec<String> {
    let mut out = page_level_tags(note);
    let mut b = Some(block);
    while let Some(i) = b.filter(|&i| i < note.blocks.len()) {
        for t in &note.blocks[i].tags {
            if !out.contains(t) {
                out.push(t.clone());
            }
        }
        b = note.blocks[i].parent;
    }
    out
}

fn seconds_between(start: DateTime, end: DateTime, zone: &TimeZone) -> i64 {
    brulion_markdown::logbook::epoch_seconds(end, zone)
        - brulion_markdown::logbook::epoch_seconds(start, zone)
}

/// Seconds a task has: its closed entries and a running clock up to `now`.
pub fn task_spent_seconds(task: &Task, now: Option<DateTime>, zone: &TimeZone) -> i64 {
    let running = match (task.clock_start, now) {
        (Some(start), Some(now)) => seconds_between(start, now, zone),
        _ => 0,
    };
    task.clocked_seconds
        + if running > 0 && running <= MAX_CLOCK_SECONDS {
            running
        } else {
            0
        }
}

fn iso(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

/// The time of `tasks` clocked on the local days `from..=to` (`None`: unbounded) grouped by
/// `group` (see `tasktime.h`).
pub fn summarize_time(
    index: &VaultIndex,
    tasks: &[TaskRef],
    group: TimeGroup,
    from: Option<Date>,
    to: Option<Date>,
    now: Option<DateTime>,
    zone: &TimeZone,
) -> TimeSummary {
    let mut out = TimeSummary::default();
    let mut row_of: BTreeMap<String, usize> = BTreeMap::new();
    let mut counted: Vec<BTreeSet<String>> = Vec::new();
    let mut add = |out: &mut TimeSummary,
                   key: &str,
                   label: &str,
                   seconds: i64,
                   task: &str,
                   path: &str,
                   line: Option<usize>| {
        let at = *row_of.entry(key.to_owned()).or_insert_with(|| {
            out.rows.push(TimeSummaryRow {
                key: key.to_owned(),
                label: label.to_owned(),
                path: path.to_owned(),
                line,
                ..Default::default()
            });
            counted.push(BTreeSet::new());
            out.rows.len() - 1
        });
        out.rows[at].seconds += seconds;
        if counted[at].insert(task.to_owned()) {
            out.rows[at].tasks += 1;
        }
    };
    for r in tasks {
        if r.task.clocked_seconds <= 0 && r.task.clock_start.is_none() {
            continue;
        }
        let Some(note) = index.note(&r.path) else {
            continue;
        };
        let Some(block) = note.blocks.get(r.block) else {
            continue;
        };
        let book = brulion_markdown::read_logbook_in(block.raw.as_str(), zone);
        let days = brulion_markdown::clocked_seconds_by_day(&book.clocks, now, zone);
        let mut seconds = 0;
        let task_key = format!("{}:{}", r.path, block.line);
        for (day, day_seconds) in days {
            if from.is_some_and(|f| day < f) || to.is_some_and(|t| day > t) {
                continue;
            }
            seconds += day_seconds;
            if group == TimeGroup::Day {
                let d = iso(day);
                add(&mut out, &d, &d, day_seconds, &task_key, "", None);
            }
        }
        if seconds <= 0 {
            continue;
        }
        out.total += seconds;
        out.tasks += 1;
        match group {
            TimeGroup::Day => {}
            TimeGroup::Page => add(
                &mut out,
                &r.path,
                &note.title,
                seconds,
                &task_key,
                &r.path,
                None,
            ),
            TimeGroup::Task => add(
                &mut out,
                &task_key,
                &r.task.text,
                seconds,
                &task_key,
                &r.path,
                Some(block.line),
            ),
            TimeGroup::Tag => {
                let tags = effective_tags(note, r.block);
                if tags.is_empty() {
                    add(&mut out, "", "", seconds, &task_key, "", None);
                }
                for t in &tags {
                    add(&mut out, t, t, seconds, &task_key, "", None);
                }
            }
        }
    }
    use brulion_util::strings::utf16_cmp;
    if group == TimeGroup::Day {
        out.rows.sort_by(|a, b| utf16_cmp(&a.key, &b.key));
    } else {
        out.rows.sort_by(|a, b| {
            b.seconds
                .cmp(&a.seconds)
                .then_with(|| utf16_cmp(&a.label, &b.label))
                .then_with(|| utf16_cmp(&a.key, &b.key))
        });
    }
    out
}
