//! The day plan of the side panel's journal sections (`dayplan.h`): one day's calendar entries as
//! one row per block, timed rows first by time, then the day's other rows.

use std::collections::HashMap;
use std::sync::Arc;

use brulion_markdown::TaskStatus;
use jiff::civil::{Date, Time};

use crate::calendar::{CalendarItem, CalendarKind};

/// One row of the day plan: a block with a due date, a scheduled date or reminders on the day.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DayPlanEntry {
    /// The earliest time of the block's entries on the day (none: all day).
    pub time: Option<Time>,
    pub title: String,
    pub path: Arc<str>,
    pub line: usize,
    pub status: Option<TaskStatus>,
    pub due: bool,
    pub scheduled: bool,
    pub reminder: bool,
    pub alarm: bool,
    pub recurring: bool,
}

/// The plan of `day` from calendar entries (see `dayplan.h`'s `dayPlan`).
pub fn day_plan(items: &[CalendarItem], day: Date) -> Vec<DayPlanEntry> {
    let mut out: Vec<DayPlanEntry> = Vec::new();
    let mut row_of_block: HashMap<(Arc<str>, usize), usize> = HashMap::new();
    for item in items {
        if item.date != day
            || !matches!(
                item.kind,
                CalendarKind::Due | CalendarKind::Scheduled | CalendarKind::Reminder
            )
        {
            continue;
        }
        let row = *row_of_block
            .entry((item.path.clone(), item.line))
            .or_insert_with(|| {
                out.push(DayPlanEntry {
                    time: item.time,
                    title: item.title.to_string(),
                    path: item.path.clone(),
                    line: item.line,
                    status: item.status,
                    ..DayPlanEntry::default()
                });
                out.len() - 1
            });
        let entry = &mut out[row];
        if let Some(t) = item.time
            && entry.time.is_none_or(|e| t < e)
        {
            entry.time = Some(t);
        }
        if entry.status.is_none() {
            entry.status = item.status;
        }
        entry.due |= item.kind == CalendarKind::Due;
        entry.scheduled |= item.kind == CalendarKind::Scheduled;
        entry.reminder |= item.kind == CalendarKind::Reminder;
        entry.alarm |= item.alarm;
        entry.recurring |= item.recurring;
    }
    out.sort_by(|a, b| {
        b.time
            .is_some()
            .cmp(&a.time.is_some())
            .then_with(|| a.time.cmp(&b.time))
    });
    out
}
