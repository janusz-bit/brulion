//! Brulion's calendars of other programs — the Rust side of `src/core/caldav`: ICS subscriptions
//! shown in the calendar and CalDAV calendars synced both ways (docs/UI.md "Calendars",
//! docs/SYNTAX.md §5 "Tasks synced with CalDAV"). HTTP only through the host's `HttpTransport`
//! (R7); the clock and the device's zone are passed in; the files of the state folder are lent as
//! [`files::CalendarFiles`].
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`rrule`] (`rrule.h`) | [`rrule::RRule`], [`rrule::parse_rrule`] / [`rrule::format_rrule`], [`rrule::expand_rrule`] (RFC 5545 §3.3.10 in full, bounded: [`rrule::ExpandLimits`]), [`rrule::NaiveDateTime`] |
//! | [`zones`] (`zones.h`) | [`zones::ZoneDefinition`] (a VTIMEZONE), [`zones::parse_vtimezone`], [`zones::parse_utc_offset`], [`zones::system_zone_for`], [`zones::ZoneTable`] |
//! | [`events`] (`events.h`) | [`events::Event`], [`events::CalendarData`], [`events::append_calendar_data`] / [`events::parse_calendar_data`], [`events::occurrences`], [`events::normalized_color`], participants |
//! | [`freebusy`] (`freebusy.h`) | the free/busy REPORT body, the VFREEBUSY request, [`freebusy::parse_free_busy`], [`freebusy::parse_schedule_response`], [`freebusy::merged_busy`] |
//! | [`davxml`] (`davxml_p.h`) | WebDAV / CalDAV XML request bodies and tolerant 207 Multi-Status parser |
//! | [`client`] (`client.h`) | [`client::CalDavClient`] (discovery, `sync-collection`, `calendar-multiget`, conditional PUT/DELETE, Basic and Digest auth, free/busy), [`client::may_carry_credentials`] |
//! | [`feed`] (`feed.h`) | [`feed::feed_url`], [`feed::looks_like_calendar`], [`feed::FeedFetcher`] (conditional GET, hand-followed redirects, size limit, CORS flag) |
//! | [`taskmap`] (`taskmap.h`) | [`taskmap::TaskFields`] ↔ task lines and VTODOs |
//! | [`eventedit`] (`eventedit.h`) | [`eventedit::EventEdit`], new / patched / answered events, [`eventedit::format_date_time_value`] |
//! | [`eventchange`] (`eventchange.h`) | [`eventchange::EventIntent`], [`eventchange::planned_change`], the inbox |
//! | [`eventalarms`] (`eventalarms.h`) | the VALARMs of events as the reminders' notifications |
//! | [`store`] (`store.h`) | [`store::CalendarStore`] |
//! | [`tasksync`] (`tasksync_p.h`) | [`tasksync::TaskReconciler`] (three-way per-field reconciliation between VTODOs and task lines, subtask nesting, mass-deletion guard) |
//! | [`calendarsync`] (`calendarsync.h`) | [`calendarsync::CalendarSync`] (`SyncRunner` over [`brulion_sync::http::HttpTransport`], [`brulion_sync::remote::Post`], [`brulion_sync::remote::StoreLocker`]), [`calendarsync::CalendarRunReport`], [`calendarsync::BusyCheck`] |
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * Dates are `jiff::civil::Date` (years 1–9999, year 0 refused as `QDate` has none); zones are
//!   `jiff::tz::TimeZone`s (the system's database through jiff, P17): a fixed-offset id Qt reads
//!   ("UTC+01:00") is an unknown zone here. `QTimeZone()` (invalid) is `None`.
//! * Instants (`QDateTime`) are `jiff::Timestamp`s, `None` for an invalid one; a text without a
//!   zone is read as UTC (the crate reads no system zone).
//! * Problems are `Err` values, not out-parameters; `EventProblem::None` stays for the code table.
//! * `BusyPeriod::kind` is an enum where the C++ keeps FBTYPE's text.
//! * Positions are byte offsets (R5).
//! * `FeedHttpTransport` (over `QNetworkAccessManager`) and `QLockFile` stay with the host;
//!   [`feed::FeedFetcher`], [`client::CalDavClient`] and [`calendarsync::CalendarSync`] run over
//!   `brulion_sync::http::HttpTransport`, `brulion_sync::remote::Post` and `StoreLocker`
//!   (single-threaded, R7), with listener callbacks in place of Qt signals.
//! * [`calendarsync::CalendarRunReport::to_sync_report`] takes the device's `TimeZone` for
//!   converting `started`/`finished` into `brulion_qt::IsoDateTime`s.

#![forbid(unsafe_code)]

pub mod calendarsync;
pub mod client;
pub mod davxml;
pub mod digest;
pub mod eventalarms;
pub mod eventchange;
pub mod eventedit;
pub mod events;
pub mod feed;
pub mod files;
pub mod freebusy;
pub mod ids;
pub mod rrule;
pub mod store;
pub mod taskmap;
pub mod tasksync;
pub mod urls;
mod util;
pub mod zones;
