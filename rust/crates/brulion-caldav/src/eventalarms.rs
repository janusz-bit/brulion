//! The VALARMs of events as notifications (docs/UI.md "Calendars"): a reminder of an event of a
//! CalDAV calendar rings in Brulion like a `⏰` of a note does — the reminder scheduler takes these
//! as an extra source and hands them to the platform's notification sink (`eventalarms.h`,
//! `eventalarms.cpp`).
//!
//! The times are `ZonedDateTime`s in the device's zone (the C++'s local-time `QDateTime`s): `from`,
//! `to` and each notification's `at` are compared as instants.

use std::collections::HashSet;

use brulion_dates::{DateSpec, UiLocale, format_human};
use brulion_qt::left;
use brulion_reminders::{MAX_TITLE_LENGTH, ScheduledNotification, notification_id};
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp, ZonedDateTime};

use crate::eventedit::format_date_time_value;
use crate::events::{CalendarData, Event, append_calendar_data, occurrences, parse_calendar_data};
use crate::rrule::{ExpandLimits, NaiveDateTime};
use crate::store::CalendarStore;
use crate::util::add_days_or;

/// The prefix of the path of an event's notification ("calendar:2026-11-20": the day of the event;
/// tapping it opens the calendar there).
pub const EVENT_NOTIFICATION_PREFIX: &str = "calendar:";

/// Limits of one computation: a hostile or broken calendar cannot make the scheduler's work grow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventAlarmLimits {
    /// The first alarms of an event (the ones after are not rung).
    pub max_per_event: usize,
    /// Notifications of one computation.
    pub max_total: usize,
    /// A trigger further than this from the start / end is ignored.
    pub max_lead_days: i64,
}

impl Default for EventAlarmLimits {
    fn default() -> Self {
        EventAlarmLimits {
            max_per_event: 5,
            max_total: 2000,
            max_lead_days: 31,
        }
    }
}

/// A wall-clock time of the occurrence's clock (the device's) as a `ZonedDateTime` in `zone`.
fn in_zone(t: &NaiveDateTime, zone: &TimeZone) -> Option<ZonedDateTime> {
    t.date
        .to_datetime(t.time)
        .to_zoned_datetime(zone.clone())
        .ok()
}

fn instance_key_text(v: &Option<brulion_io::ical::DateTimeValue>) -> String {
    v.as_ref().map_or_else(String::new, format_date_time_value)
}

fn sort_notifications(out: &mut [ScheduledNotification]) {
    out.sort_by(|a, b| {
        a.at.timestamp()
            .cmp(&b.at.timestamp())
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// What to compute: the window [from, to] (inclusive, local wall-clock time of `zone` — the
/// device's), the interface language and the limits.
#[derive(Debug, Clone)]
pub struct AlarmQuery<'a> {
    pub from: &'a ZonedDateTime,
    pub to: &'a ZonedDateTime,
    pub zone: &'a TimeZone,
    pub locale: UiLocale,
    pub limits: EventAlarmLimits,
}

/// The notifications of the alarms of `data`'s events (the calendar `calendar_id`, shown as
/// `calendar_name`) that ring within the query's window, sorted by time then id, native ids not assigned.
///
/// * every occurrence of a series has its own alarms (an override's VALARMs replace the series');
///   cancelled events and instances ring nothing;
/// * a TRIGGER relative to the start (or, RELATED=END, the end) rings that long before / after it —
///   measured in exact time, a trigger in days on the wall clock; an absolute TRIGGER rings once
///   and only for an event that does not recur;
/// * ACTION DISPLAY (or none) is a reminder, AUDIO a loud alarm (`⏰!`); EMAIL and the like ring
///   nothing;
/// * title: the event's title; body: the calendar, when the event is ("today 17:00") and where;
///   path: [`EVENT_NOTIFICATION_PREFIX`] + the event's first day; id: stable for one alarm of one
///   occurrence.
pub fn event_notifications(
    data: &CalendarData,
    calendar_id: &str,
    calendar_name: &str,
    query: &AlarmQuery,
) -> Vec<ScheduledNotification> {
    let AlarmQuery {
        from,
        to,
        zone,
        locale,
        limits,
    } = query;
    let (from, to, zone, locale) = (*from, *to, *zone, *locale);
    let mut out: Vec<ScheduledNotification> = Vec::new();
    if from > to || data.events.is_empty() {
        return out;
    }
    if !data.events.iter().any(|e| !e.alarms.is_empty()) {
        return out;
    }
    let lead = limits.max_lead_days.clamp(0, 366);
    let first_day = add_days_or(from.with_time_zone(zone.clone()).date(), -lead - 1);
    let last_day = add_days_or(to.with_time_zone(zone.clone()).date(), lead + 1);
    if brulion_dates::days_to(first_day, last_day) > 800 {
        return out;
    }
    let (list, _) = occurrences(data, first_day, last_day, zone, &ExpandLimits::default());
    let no_title = if locale == UiLocale::Polish {
        "(bez tytułu)"
    } else {
        "(no title)"
    };
    let mut seen: HashSet<String> = HashSet::new();
    'occurrences: for o in &list {
        let e: &Event = &data.events[o.event];
        let mut taken = 0usize;
        let mut i = 0usize;
        while i < e.alarms.len() && taken < limits.max_per_event {
            let index = i;
            i += 1;
            let a = &e.alarms[index];
            if !a.action.is_empty() && a.action != "DISPLAY" && a.action != "AUDIO" {
                continue;
            }
            taken += 1;
            let ring = if let Some(rel) = &a.relative {
                if rel.days.abs() > lead || rel.seconds.abs() > (lead + 1) * 86_400 {
                    continue;
                }
                let (instant, base) = if a.from_end {
                    (o.end_instant, &o.end)
                } else {
                    (o.start_instant, &o.start)
                };
                let Some(zoned) = instant
                    .map(|ts| ts.to_zoned_datetime(zone.clone()))
                    .or_else(|| in_zone(base, zone))
                else {
                    continue;
                };
                let Ok(span) = Span::new().try_days(rel.days) else {
                    continue;
                };
                let Ok(moved) = zoned.checked_add(span) else {
                    continue;
                };
                match moved.checked_add(SignedDuration::from_secs(rel.seconds)) {
                    Ok(ring) => ring,
                    Err(_) => continue,
                }
            } else if let Some(abs) = a.absolute.as_ref().filter(|_| !o.recurring) {
                match data.zones.instant(abs) {
                    Some(ms) => match Timestamp::from_millisecond(ms) {
                        Ok(ts) => ts.to_zoned_datetime(zone.clone()),
                        Err(_) => continue,
                    },
                    None => {
                        let at = NaiveDateTime {
                            date: abs.date,
                            time: abs.time.unwrap_or(Time::midnight()),
                        };
                        match in_zone(&at, zone) {
                            Some(z) => z,
                            None => continue,
                        }
                    }
                }
            } else {
                continue;
            };
            // The ring time with the seconds of its local wall-clock time dropped (what the
            // reminders module calls local time), as an instant: subtracting them keeps the
            // offset, so a ring in the repeated hour of a fall-back stays in the right one of the
            // two (a round trip through a civil date-time would pick the earlier offset).
            let ring = ring.with_time_zone(zone.clone());
            let local = ring.datetime();
            let Ok(at) = ring.checked_sub(SignedDuration::new(
                i64::from(local.second()),
                local.subsec_nanosecond(),
            )) else {
                continue;
            };
            if at < *from || at > *to {
                continue;
            }
            let title = if e.summary.is_empty() {
                no_title.to_owned()
            } else {
                e.summary.clone()
            };
            let title = if brulion_util::strings::utf16_len(&title) > MAX_TITLE_LENGTH {
                format!("{}…", left(&title, MAX_TITLE_LENGTH - 1))
            } else {
                title
            };
            let when = DateSpec::new(o.start.date, (!o.all_day).then_some(o.start.time));
            let mut body = if calendar_name.is_empty() {
                String::new()
            } else {
                format!("{calendar_name} · ")
            };
            body.push_str(&format_human(&when, locale, Some(at.date())));
            if !e.location.is_empty() {
                body.push_str(" · ");
                body.push_str(&e.location);
            }
            let day = brulion_dates::iso_date(o.start.date);
            let path = format!("{EVENT_NOTIFICATION_PREFIX}{day}");
            let text = format!(
                "{calendar_id}|{}|{}|{day}T{:02}:{:02}|{index}",
                e.uid,
                instance_key_text(&o.instance),
                o.start.time.hour(),
                o.start.time.minute()
            );
            let id = notification_id(&path, &at, &text, zone);
            if seen.contains(&id) {
                continue;
            }
            seen.insert(id.clone());
            let mut n = ScheduledNotification::new(id, at);
            n.alarm = a.audio;
            n.title = title;
            n.body = body;
            n.path = path;
            n.line = 0;
            out.push(n);
            if out.len() >= limits.max_total {
                break;
            }
        }
        if out.len() >= limits.max_total {
            break 'occurrences;
        }
    }
    sort_notifications(&mut out);
    out
}

/// The same for every CalDAV calendar of `store` that shows events and has its alarms on, read from
/// the members the last sync kept, and every subscription with its alarms on, read from the feed as
/// last fetched (the Android background check, which has no calendar view loaded).
pub fn event_notifications_of_store(
    store: &CalendarStore,
    query: &AlarmQuery,
) -> Vec<ScheduledNotification> {
    let mut out: Vec<ScheduledNotification> = Vec::new();
    let settings = store.settings();
    for c in &settings.calendars {
        if !c.show_events || !c.alarms {
            continue;
        }
        let state = store.state(&c.id);
        let mut data = CalendarData::default();
        for (href, resource) in &state.resources {
            if resource.kind == "VEVENT" {
                append_calendar_data(&mut data, &resource.data, href, &Default::default());
            }
        }
        out.extend(event_notifications(&data, &c.id, &c.name, query));
    }
    for sub in &settings.subscriptions {
        if sub.alarms {
            let data = parse_calendar_data(&store.feed_data(&sub.id), &Default::default());
            out.extend(event_notifications(&data, &sub.id, &sub.name, query));
        }
    }
    sort_notifications(&mut out);
    out
}
