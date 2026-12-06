//! The planning views' logic — the Rust side of `src/app/planning` (docs/UI.md "Calendars",
//! "Tasks", "Graph"; docs/RUST.md Phase 7 "the planning area's logic"): no Qt, no drawing, no I/O
//! or clock of its own. What the C++ host gives (the open vault's index, the clock, what the shell
//! computes for the views) comes through the [`host::PlanningHost`] trait; the C++'s signals are
//! returned events.
//!
//! Text is UTF-8 and every position is a byte offset (R5). Dates are civil dates (local wall-clock
//! time, never UTC).
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`util`] (`planningutil.h`) | [`util::plain_text`], [`util::render_inline`], [`util::palette_from_map`], [`util::task_line`] / [`util::reminder_line`] / [`util::append_block`], [`util::parse_quick_add`], [`util::query_value`], names and dates for QML |
//! | [`host`] (`PlanningContext`, `EditorHost`'s part) | [`host::PlanningHost`], [`host::read_index`] |
//! | [`eventsource`] (`eventsource.h`) | [`eventsource::EventSource`], [`eventsource::ExternalEvent`] |
//! | [`events`] (`QAbstractItemModel`'s signals) | [`events::ModelEvent`] |
//! | [`actions`] (`planningactions.h`) | [`actions::PlanningActions`]: toggles, statuses, clocks, dependencies, undo, token edits, dates, reminders, links, the lines the views write |
//! | [`calendar`] (`calendarmodel.h`) | [`calendar::CalendarModel`], [`calendar::CalendarEntry`], [`calendar::OverdueCache`], [`calendar::merge_reminders`], the grids' lists |
//! | [`tasks`] (`tasklistmodel.h`) | [`tasks::TaskListModel`], [`tasks::TaskListRow`], [`tasks::TaskRole`], sections, filters, the equivalent query, sorting, subtasks and folding, choices, time summary |
//! | [`graph`] (`graphmodel.h`, `forcelayout.h`, `graphsimulation.h`, `graphgeometry.h`, `graphframe.h`) | [`graph::model::GraphModel`], [`graph::forcelayout::ForceLayout`], [`graph::simulation::GraphSimulation`], [`graph::geometry`] (meshes, label placement), [`graph::frame`] (camera, frame, hit test, labels) |
//! | [`fake_host`] (the tests' `planningtest.h`) | [`fake_host::FakePlanningHost`]: an in-memory vault index and a clock the test moves |
//!
//! # Differences
//!
//! `QVariantMap`s are typed structs, -1 / an invalid date are `None`, the C++'s clock and index
//! are the host's, signals are events taken with `take_events()`, timers are state the host
//! drives (each module lists its own).

#![forbid(unsafe_code)]

pub mod actions;
pub mod calendar;
pub mod events;
pub mod eventsource;
pub mod fake_host;
pub mod graph;
pub mod host;
pub mod tasks;
pub mod util;
