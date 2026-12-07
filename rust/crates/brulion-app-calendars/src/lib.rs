//! Brulion's workspace calendars controller without Qt and without UI (Phase 7 port of
//! `src/app/shell/workspacecalendars.{h,cpp}`; docs/RUST.md).
//!
//! Manages ICS subscriptions, CalDAV accounts and discovery, two-way task-list sync orchestration
//! over [`brulion_caldav::calendarsync::CalendarSync`] and [`brulion_sync::scheduler::SyncScheduler`],
//! event listing ([`EventSource`]), creation/editing/deletion, invitation replies, free/busy
//! queries, cached VALARM event alarm scheduling, CLI inbox watching, and translated UI rows.
//!
//! # Architecture (R7)
//!
//! * No Qt, no GUI, no async runtime, and no direct OS I/O or system clock reads.
//! * Platform services are lent through [`host::CalendarsHost`] (file storage via
//!   [`brulion_caldav::files::CalendarFiles`] or [`host::VaultCalendarFiles`] over `VaultFs`,
//!   event-loop posting via `Post`, one-shot timers and clock via `SchedulerTimers`, HTTP via
//!   `HttpTransport`, inter-process locks via `StoreLocker`, secret storage, and directory
//!   watching).
//! * Qt signals become typed [`types::CalendarsEvent`] values drained via
//!   [`WorkspaceCalendars::take_events`].
//! * User-facing strings go through `brulion-tr`'s `tr!` macro under context
//!   `"brulion::shell::WorkspaceCalendars"`, reusing the existing `i18n/*.ts` translations (R12).
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * `QVariantMap` / `QVariantList` inputs and outputs are typed structs (`CalendarRow`,
//!   `AccountRow`, `WritableCalendarRow`, `DiscoveredCalendarRow`, `LogRow`, `EventDetails`,
//!   `SubscriptionUpdate`, `AccountUpdate`, `CalendarUpdate`, `EventSaveInput`) with
//!   `to_json()` / `from_json()` codecs over `brulion-qtjson`.
//! * `QTimeZone()` (invalid) is `None`, `QDateTime` instants are `jiff::Timestamp`, and local
//!   wall-clock alarm windows are `jiff::ZonedDateTime`.
//! * Plural log strings (`"Updated: %n event(s)"`, `"%n deletion(s) wait for a confirmation: %1"`)
//!   substitute `%n` directly until the catalog plural evaluator moves to Rust.
//! * `teardown()` clears `last_run` and `last_error` so switching notebooks starts clean.

#![forbid(unsafe_code)]

pub mod calendars;
pub mod fake_host;
pub mod format;
pub mod host;
pub mod types;

pub use brulion_app_planning::eventsource::{EventSource, ExternalEvent};
pub use brulion_caldav::store::ConflictPolicy;
pub use brulion_sync::http::HttpTransport;

pub use calendars::{
    ACTIVE_SYNC_GAP_MS, EVENTS_COALESCE_MS, INBOX_DEBOUNCE_MS, MAX_EVENTS_SPAN_DAYS, RETRY_BASE_MS,
    START_DELAY_MS, WorkspaceCalendars,
};
pub use format::{
    answer_name, answer_of, attendee_text, attendees_problem_text, busy_range, busy_text,
    calendar_row, default_choice, default_task_page, dialog_patch, dialog_times, discovered_rows,
    error_text, format_human_timestamp, format_iso_utc_secs, holds, host_from_user_input,
    journal_line_from_details, log_row, may_invite, next_palette_color, palette, parse_date,
    parse_h_mm, parse_time, path_second_to_last_section, periods_text, saving_problem_text,
    status_text_for, subscription_row, when_text,
};
pub use host::{
    CalendarsHost, Clock, VaultCalendarFiles, WatchHandle, password_file_path, read_secret_file,
    write_secret_file,
};
pub use types::{
    AccountRow, AccountUpdate, AttendeeDetail, CalendarKind, CalendarRow, CalendarUpdate,
    CalendarsEvent, CalendarsState, DiagnosticMessage, DiscoveredCalendarRow, EventDetails,
    EventSaveInput, EventScope, KEY_SEP, LogRow, PALETTE, SubscriptionUpdate, WritableCalendarRow,
};
