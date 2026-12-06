//! Events the calendar views show that are not in the notes (`eventsource.h`): the occurrences of
//! ICS subscriptions and CalDAV calendars, in the device's wall clock, one entry per day an
//! occurrence covers. Implemented by the shell (`Workspace.calendars`); a `CalendarModel` given
//! one merges its entries into its days and is told `events_changed()` when they change.

use jiff::civil::{Date, Time};

/// One day of an event occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalEvent {
    /// Stable within a revision: calendar | event | instance.
    pub key: String,
    pub calendar_id: String,
    pub calendar_name: String,
    /// "#rrggbb" of its calendar (or its own COLOR).
    pub color: String,
    pub title: String,
    pub location: String,
    /// The day this entry is shown on.
    pub date: Date,
    /// The occurrence's first and last day (multi-day events).
    pub first_day: Date,
    pub last_day: Date,
    /// On its first day (`None`: all-day).
    pub start: Option<Time>,
    /// On its last day (`None`: all-day, or it ends at midnight).
    pub end: Option<Time>,
    pub all_day: bool,
    pub recurring: bool,
    /// A subscription, or a calendar without the write privilege.
    pub read_only: bool,
}

impl ExternalEvent {
    /// An all-day, read-only event on one day with the given key and title.
    pub fn on(date: Date, key: &str, title: &str) -> Self {
        ExternalEvent {
            key: key.to_owned(),
            calendar_id: String::new(),
            calendar_name: String::new(),
            color: String::new(),
            title: title.to_owned(),
            location: String::new(),
            date,
            first_day: date,
            last_day: date,
            start: None,
            end: None,
            all_day: true,
            recurring: false,
            read_only: true,
        }
    }
}

/// Where the events come from.
pub trait EventSource {
    /// The entries of the days `from` … `to`, each day's in order (all-day first, then by time).
    fn events_between(&self, from: Date, to: Date) -> Vec<ExternalEvent>;
}
