//! Task helpers the editor, the planning views and the shell share (`taskhelpers.h`, docs/SYNTAX.md
//! §5): one task clock at a time ("Time tracking and status history") — what they call before a
//! clock starts — and the renderer's view of `⛔ id` ("Dependencies").
//!
//! ```
//! use brulion_app_editor::taskhelpers::stop_task_clocks_in;
//! use jiff::civil::date;
//! use jiff::tz::TimeZone;
//!
//! let page = "- DOING Pisać\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]\n  :END:\n";
//! let now = date(2026, 11, 3).at(10, 25, 0, 0);
//! let stopped = stop_task_clocks_in(page, now, &TimeZone::UTC, None);
//! assert!(stopped.contains("--[2026-11-03 Tue 10:25:00] =>  00:25:00"));
//! ```
//!
//! # Where it matches Qt on purpose
//!
//! Nothing of Qt is used: `stopTaskClocksIn` is `markdown::stopTaskClock` over every running clock
//! of the note, bottom up ([`brulion_markdown::stop_task_clock`]), the note parsed as the C++
//! parses it (no path, the default `VaultConfig`).
//!
//! # Differences
//!
//! * The time zone the clocks are measured in is a parameter (the C++ reads the process's local
//!   zone, R7); `now` is a civil (wall-clock) date-time.
//! * `keep_line` is an `Option` (the C++'s −1: none kept).
//! * [`task_dependency_resolver`] takes the index's answer as a function (the C++ reads a
//!   `VaultIndex`, which is not in Rust yet: `notebook::firstTaskWithId`); the C++'s empty
//!   function for a null index is the caller leaving `RenderContext::task_dependency` unset.
//! * `stopTaskClocksElsewhere` is not here: it lists the running clocks of the whole notebook and
//!   reads and writes files through the host (`EditorHost::taskIndex`, `read`,
//!   `writeIfUnchanged`) — the host's, around [`stop_task_clocks_in`] for each file.

use std::rc::Rc;
use std::sync::Arc;

use brulion_markdown::inlinerenderer::Callback;
use brulion_markdown::{
    Task, TaskDependencyView, TaskStatus, VaultConfig, parse_note, stop_task_clock,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// [`brulion_markdown::RenderContext::task_dependency`] from `first_task_with_id` — the notebook
/// index's first task carrying `🆔 id` (`notebook::firstTaskWithId`), `None` when none does: the
/// task's text, and whether it still blocks (neither done nor cancelled).
pub fn task_dependency_resolver<'a, F>(
    first_task_with_id: F,
) -> Callback<'a, Option<TaskDependencyView>>
where
    F: Fn(&str) -> Option<Arc<Task>> + 'a,
{
    Rc::new(move |id: &str| {
        let task = first_task_with_id(id)?;
        Some(TaskDependencyView {
            text: task.text.clone(),
            open: task.status != TaskStatus::Done && task.status != TaskStatus::Cancelled,
        })
    })
}

/// `content` with its running clocks stopped at `now` (measured in `zone`), except the task block
/// at `keep_line` (`None`: none kept). Bottom up: stopping a clock rewrites one line in place, so
/// the lines above it never move.
pub fn stop_task_clocks_in(
    content: &str,
    now: DateTime,
    zone: &TimeZone,
    keep_line: Option<usize>,
) -> String {
    let note = parse_note("", content, &VaultConfig::default(), zone);
    let mut out = content.to_owned();
    for block in note.blocks.iter().rev() {
        let running = block.task.as_ref().is_some_and(|t| t.clock_start.is_some());
        if running && Some(block.line) != keep_line {
            out = stop_task_clock(&out, block.line, now, zone);
        }
    }
    out
}
