//! Home-screen widgets logic — the Rust side of `src/app/widgets` (docs/ANDROID.md "Widgets";
//! docs/RUST.md Phase 7): no Qt, no direct I/O, no timers or threads of its own (R7).
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`actions`] (`widgetactions.h`) | [`actions::WidgetAction`], [`actions::WidgetActionKind`], [`actions::widget_action_from_json`], [`actions::widget_action_to_json`], [`actions::widget_actions`], [`actions::widget_action_block`], [`actions::widget_actions_added_message`], [`actions::widget_action_failed_message`] |
//! | [`snapshot`] (`widgetsnapshot.h`) | [`snapshot::SNAPSHOT_VERSION`], [`snapshot::PageRef`], [`snapshot::CaptureDay`], [`snapshot::SnapshotCaches`], [`snapshot::SnapshotOptions`], [`snapshot::IndexPlanningHost`], [`snapshot::build_snapshot`], [`snapshot::empty_snapshot`], [`snapshot::locked_snapshot`], [`snapshot::capture_days`], [`snapshot::snapshot_to_json_indented`], [`snapshot::snapshot_to_json_compact`] |
//! | [`host`] (`AppController`/`Workspace`/`AndroidBridge` slice) | [`host::WidgetHost`], [`host::FakeWidgetHost`] |
//! | [`publisher`] (`widgetpublisher.h`) | [`publisher::WidgetPublisher`], [`publisher::PublisherEvent`], [`publisher::DEBOUNCE_MS`], [`publisher::CAPTURE_DAYS`] |
//!
//! # JSON format (R8)
//!
//! Snapshots and widget actions use [`brulion_qtjson`] (`Object`, `Value`, `JsonFormat::Indented` /
//! `JsonFormat::Compact`) so serialized output matches Qt's `QJsonDocument` byte for byte
//! (including sorted keys, 4-space indentation, and empty-container formatting against
//! `tests/data/widgets/snapshot-v1.json`).
//!
//! # Differences from the C++
//!
//! * [`snapshot::build_snapshot`] takes `Rc<dyn PlanningHost>` (matching `brulion-app-planning`'s
//!   `TaskListModel` and `CalendarModel`); [`snapshot::IndexPlanningHost`] wraps an
//!   `Rc<RefCell<VaultIndex>>` for callers holding an index directly.
//! * `QDate`/`QTime` invalid sentinels become `Option<Date>` / `Option<Time>`.
//! * [`publisher::WidgetPublisher`] takes a narrow [`host::WidgetHost`] trait, reports timer and
//!   publish transitions via [`publisher::WidgetPublisher::take_events`], and relies on the host
//!   to fire `fire_debounce()` and `fire_midnight()`.
//! * Plural message `"%n entry(ies) added from the widget to today's journal."` uses `tr!` in
//!   context `brulion::widgets::WidgetActions` with `%n` substituted directly (matching
//!   `brulion-app-code` and `brulion-cloudimport`).

#![forbid(unsafe_code)]

pub mod actions;
pub mod host;
pub mod publisher;
pub mod snapshot;

/// The text of a task (`Task::text`) as the snapshot shows it, for finding a widget's task again.
pub use brulion_app_planning::util::plain_text as snapshot_task_text;

pub use actions::{
    WidgetAction, WidgetActionKind, widget_action_block, widget_action_failed_message,
    widget_action_from_json, widget_action_to_json, widget_actions, widget_actions_added_message,
};
pub use host::{FakeWidgetHost, WidgetHost};
pub use publisher::{CAPTURE_DAYS, DEBOUNCE_MS, PublisherEvent, WidgetPublisher};
pub use snapshot::{
    CaptureDay, IndexPlanningHost, MAX_TASK_REMINDERS, PageRef, SNAPSHOT_VERSION, SnapshotCaches,
    SnapshotOptions, build_snapshot, capture_days, empty_snapshot, locked_snapshot,
    snapshot_to_json_compact, snapshot_to_json_indented,
};
