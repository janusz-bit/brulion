//! Brulion's reminders (`src/core/reminders`): notifications for `⏰` reminders and `⏰!` alarms,
//! the reminder scheduler's logic, calendar entries, the day plan and snoozing (docs/SYNTAX.md
//! §5-§7).
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`notifications`] | `notifications.h` | [`ScheduledNotification`], [`NotificationSink`], [`upcoming_notifications`], [`notifications_between`], [`NotificationCache`], ids |
//! | [`scheduler`] | `scheduler.h` | [`ReminderScheduler`]: what goes to the sink, what fires when, missed reminders, its state in the `LocalStore` — the timers are the host's (R7; see the module) |
//! | [`calendar`] | `calendar.h` | [`CalendarItem`], [`calendar_items`], [`CalendarCache`] |
//! | [`dayplan`] | `dayplan.h` | [`DayPlanEntry`], [`day_plan`] |
//! | [`snooze`] | `snooze.h` | [`snooze_reminder`] |
//!
//! Reminders are local wall-clock times, never converted through UTC: the local zone is the
//! index's ([`brulion_index::VaultIndex::time_zone`]); a wall-clock time resolves as a local
//! `QDateTime` does (a gap: later by the gap, an overlap: the earlier), and an instant given in
//! another zone is read in the local one. Positions are UTF-8 bytes (R5); lengths of titles are
//! counted in UTF-16 units as the C++ does.

#![forbid(unsafe_code)]

pub mod calendar;
pub mod dayplan;
pub mod notifications;
pub mod scheduler;
pub mod snooze;
mod support;

pub use calendar::{CalendarCache, CalendarItem, CalendarKind, SharedText, calendar_items};
pub use dayplan::{DayPlanEntry, day_plan};
pub use notifications::{
    DEFAULT_RING_MINUTES, MAX_TITLE_LENGTH, NotificationCache, NotificationSink,
    ScheduledNotification, Upcoming, assign_native_ids, merge_notifications, native_id_for,
    notification_id, notifications_between, upcoming_notifications, without_note_text,
};
pub use scheduler::{Clock, ExtraSource, ReminderScheduler, SchedulerEnv, SchedulerEvent};
pub use snooze::snooze_reminder;
pub use support::{
    MAX_HORIZON_DAYS, MAX_OCCURRENCES, elide, format_stamp, local, parse_stamp, plain_text,
    probe_native_id,
};
