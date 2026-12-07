//! Changes of CalDAV events as one decision, for the app's event dialog and for brulion-cli alike
//! (docs/UI.md "Calendars", docs/CLI.md "Calendar events"): what is asked ([`EventIntent`] —
//! create an event, change it or delete it, the whole series or one occurrence, only the fields
//! given), what the event is now ([`event_fields`]: the dialog's fields of an event or of one
//! occurrence, on the device's clock), what the change makes of it ([`edited_fields`],
//! [`planned_change`]: the [`EventChange`] a run sends) and how it waits in the calendar's state
//! ([`add_to_outbox`]). Pure functions — but the inbox: brulion-cli leaves an intent as a file of
//! its own ([`post_intent`]), and only the app's run (`CalendarSync::take_inbox`) applies it to the
//! calendar and deletes it, so the device's calendar state keeps one writer (`eventchange.h`,
//! `eventchange.cpp`).

use std::sync::LazyLock;

use brulion_dates::{
    DateSpec, UiLocale, canonical_recurrence, days_to, format_recurrence, iso_date,
};
use brulion_io::ical::{self, DateTimeValue, Property, parse_date_time};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::Url;
use brulion_util::unicode::is_letter_or_number;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use regex::Regex;

use crate::eventedit::{
    EventEdit, answer_invitation, answer_occurrence, exclude_occurrence, format_date_time_value,
    new_event, patch_event, patch_occurrence, rename_instances,
};
use crate::events::{
    CalendarData, Event, MAX_ADDRESS_LENGTH, MAX_ATTENDEES, Occurrence, Participation,
    append_calendar_data, occurrences, participant_address,
};
use crate::files::CalendarFiles;
use crate::rrule::{ExpandLimits, NaiveDateTime, secs_of_day, time_of_secs};
use crate::store::{
    CalendarEntry, CalendarSettings, CalendarState, EventChange, EventChangeKind, Resource,
};
use crate::taskmap::TodoContext;
use crate::util::{add_days_or, format_iso_ms, parse_iso_ms};

const INTENT_VERSION: i32 = 1;
const MAX_TITLE: usize = 2000;
const MAX_LOCATION: usize = 2000;
const MAX_DESCRIPTION: usize = 20_000;
const MAX_UID: usize = 1000;
const MAX_REMINDER_MINUTES: f64 = (366 * 1440) as f64;
const MAX_INTENT_BYTES: u64 = 1 << 20;
/// The addresses an answer intent carries at most.
pub const MAX_ANSWER_ADDRESSES: usize = 100;

/// A day (with or without a time), or a time alone: on the event's own day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventMoment {
    Day(DateSpec),
    Time(Time),
}

/// The times an edit sets; each one not given is kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventTimes {
    /// The first day and the start time. A day without a time keeps the event's time of day (an
    /// all-day event stays all-day, a new one is all-day); a time alone keeps the day.
    pub start: Option<EventMoment>,
    /// The last day (all-day: inclusive) and the end time; a time alone is on the start's day (the
    /// next one when it is before the start). Not given: the event keeps its length (a new one: an
    /// hour, or its one day).
    pub end: Option<EventMoment>,
    /// `true`: the days without times; `false`: at a time (the start's, else 09:00).
    pub all_day: Option<bool>,
}

/// The fields an edit sets; each one not given is kept as the event has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventPatch {
    pub title: Option<String>,
    /// "" removes it.
    pub location: Option<String>,
    /// "" removes it.
    pub description: Option<String>,
    pub times: EventTimes,
    /// Brulion's rule ("every week", "co tydzień"); "" none.
    pub rule: Option<String>,
    /// A reminder this long before the start; -1 none.
    pub reminder_minutes: Option<i32>,
    /// The people invited (e-mail addresses; [] nobody); the account its organizer.
    pub invitees: Option<Vec<String>>,
}

/// What an intent asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IntentKind {
    Create,
    #[default]
    Change,
    Delete,
    Answer,
}

/// An event to create, change or delete in a CalDAV calendar, or the account's answer to an
/// invitation.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EventIntent {
    pub kind: IntentKind,
    /// Its inbox file's name ([`new_intent_id`]).
    pub id: String,
    pub calendar_id: String,
    pub uid: String,
    /// One occurrence of a series: its original start (`Occurrence::instance`); none: the whole
    /// event.
    pub instance: Option<DateTimeValue>,
    pub patch: EventPatch,
    /// Answer: the account's answer to the invitation (Accepted, Declined, Tentative), for the
    /// whole event (a series: every occurrence) — [`answer_invitation`] —, or with `instance` for
    /// that occurrence only — [`answer_occurrence`].
    pub answer: Option<Participation>,
    /// Answer: how invitations name the account (`Account::addresses`; at most 100). With
    /// `patch.invitees`: the same, its first one the organizer of an event that has none.
    pub addresses: Vec<String>,
    /// When it was asked: the newer change wins a conflict.
    pub at: Option<Timestamp>,
}

/// Why an intent cannot be carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventProblem {
    #[default]
    None,
    /// No calendar of that id.
    NoCalendar,
    /// An ICS subscription: a copy of another program's feed, read only.
    Subscription,
    /// The server does not let the account write the calendar.
    ReadOnly,
    /// The calendar holds tasks only.
    NoEvents,
    /// Its events are not shown (the calendar's "Events in the calendar" is off).
    EventsHidden,
    /// No event of that UID in the calendar.
    NotFound,
    /// The series has no occurrence that started there.
    NoOccurrence,
    NoTitle,
    /// A new event needs its day.
    NoStart,
    EndBeforeStart,
    /// All-day, yet a time given.
    AllDayWithTime,
    /// The recurrence is not understood.
    UnknownRule,
    /// One occurrence has no recurrence of its own.
    OccurrenceRule,
    /// An answer, yet the event does not invite the account.
    NotInvited,
    /// An answer without one.
    NoAnswer,
    /// Invitees given, yet someone else organizes the event.
    NotOrganizer,
    /// Invitees given, yet the account names no address to organize it with.
    NoAddress,
}

/// One row per [`EventProblem`], in its order: the code and the text.
const PROBLEMS: [(&str, &str); 18] = [
    ("", ""),
    ("no_calendar", "No calendar of that id on this device"),
    (
        "subscription",
        "An ICS subscription is a read-only copy of a feed another program publishes",
    ),
    (
        "read_only",
        "The server does not let this account change the calendar",
    ),
    ("no_events", "The calendar holds tasks only"),
    ("events_hidden", "The calendar's events are not shown"),
    ("not_found", "No event of that UID in the calendar"),
    (
        "no_occurrence",
        "The series has no occurrence that started then",
    ),
    ("no_title", "An event needs a title"),
    ("no_start", "A new event needs its day"),
    ("end_before_start", "The end is before the start"),
    ("all_day_with_time", "An all-day event has no times"),
    ("unknown_rule", "The recurrence is not understood"),
    (
        "occurrence_rule",
        "One occurrence has no recurrence of its own",
    ),
    ("not_invited", "The event does not invite this account"),
    ("no_answer", "An answer needs accept, decline or tentative"),
    (
        "not_organizer",
        "Someone else organizes the event: its invitees are theirs to change",
    ),
    (
        "no_address",
        "The account names no address to invite people with",
    ),
];

/// "no_calendar", "subscription", "read_only", "end_before_start" …: stable (the `reason` of
/// brulion-cli's errors).
pub fn problem_code(problem: EventProblem) -> &'static str {
    PROBLEMS[problem as usize].0
}

/// The problem in English words (the log's technical text).
pub fn problem_text(problem: EventProblem) -> &'static str {
    PROBLEMS[problem as usize].1
}

fn entry_problem(calendar: &CalendarEntry) -> EventProblem {
    if calendar.read_only {
        return EventProblem::ReadOnly;
    }
    if !calendar.components.is_empty() && !calendar.components.iter().any(|c| c == "VEVENT") {
        return EventProblem::NoEvents;
    }
    if !calendar.show_events {
        return EventProblem::EventsHidden;
    }
    EventProblem::None
}

/// Whether events can be created and changed in the calendar `id`: `None`, or why not
/// (NoCalendar, Subscription, ReadOnly, NoEvents, EventsHidden).
pub fn writable_problem(settings: &CalendarSettings, id: &str) -> EventProblem {
    if let Some(c) = settings.calendar(id) {
        return entry_problem(c);
    }
    if settings.subscription(id).is_some() {
        EventProblem::Subscription
    } else {
        EventProblem::NoCalendar
    }
}

/// An event (or one occurrence of a series) as the event dialog shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct EventFields {
    /// Its fields on the device's clock (`rule_changed`, `reminder_changed` false).
    pub edit: EventEdit,
    /// RRULE as written ("" none); `edit.rule` is "" when it is not representable.
    pub rule_text: String,
    /// Its CalDAV resource ("" for a subscription's).
    pub path: String,
    /// Its index in the data: the occurrence's override, else the series.
    pub event: usize,
    pub recurring: bool,
}

/// Wall-clock arithmetic: a date and time carried in UTC, which has no gaps — never a zone's.
fn naive(date: Date, time: Time) -> NaiveDateTime {
    NaiveDateTime { date, time }
}

fn same_instance(a: &DateTimeValue, b: &DateTimeValue) -> bool {
    a.date == b.date && a.time == b.time
}

// ---- an event's fields ---------------------------------------------------------------------------

/// The one occurrence event `index` has on its own (its recurrence left aside): its own start and
/// end on the clock of `zone`; `None` when it shows none (cancelled).
fn own_occurrence(data: &CalendarData, index: usize, zone: &TimeZone) -> Option<Occurrence> {
    let mut one = CalendarData {
        zones: data.zones.clone(),
        ..CalendarData::default()
    };
    let mut e = data.events[index].clone();
    e.rrule = None;
    e.rrule_text.clear();
    e.rdates.clear();
    e.exdates.clear();
    e.recurrence_id = None;
    e.this_and_future = false;
    let date = e.start.date;
    one.events.push(e);
    let (list, _) = occurrences(
        &one,
        add_days_or(date, -2),
        add_days_or(date, 2),
        zone,
        &ExpandLimits::default(),
    );
    list.into_iter().next()
}

/// The occurrence of series `master` that started at `instance`, when the series has it.
fn series_occurrence(
    data: &CalendarData,
    master: usize,
    instance: &DateTimeValue,
    zone: &TimeZone,
) -> Option<Occurrence> {
    let (list, _) = occurrences(
        data,
        add_days_or(instance.date, -2),
        add_days_or(instance.date, 2),
        zone,
        &ExpandLimits::default(),
    );
    list.into_iter().find(|o| {
        o.event == master
            && o.instance
                .as_ref()
                .is_some_and(|i| same_instance(i, instance))
    })
}

/// Brulion's form of a series' rule; "" none or not representable.
fn rule_of(e: &Event) -> String {
    if e.rrule.is_none() || e.rrule_text.is_empty() {
        return String::new();
    }
    let mut dropped: Vec<String> = Vec::new();
    match ical::parse_rrule(&e.rrule_text, &mut dropped) {
        Some(rule) if dropped.is_empty() => format_recurrence(&rule, UiLocale::English),
        _ => String::new(),
    }
}

/// The first reminder the dialog can show: a display alarm before the start; -1 none.
fn reminder_of(e: &Event) -> i32 {
    for a in &e.alarms {
        if let Some(rel) = &a.relative
            && !a.from_end
            && !a.audio
        {
            return (-(rel.days * 1440 + rel.seconds / 60)) as i32;
        }
    }
    -1
}

fn fields_from(data: &CalendarData, index: usize, o: &Occurrence) -> EventFields {
    let e = &data.events[index];
    let mut edit = EventEdit::new(&e.summary, o.start.date);
    edit.location = e.location.clone();
    edit.description = e.description.clone();
    if o.all_day {
        edit.end_date = Some(o.start.date.max(add_days_or(o.end.date, -1)));
    } else {
        edit.start_time = Some(o.start.time);
        edit.end_date = Some(o.end.date);
        edit.end_time = Some(o.end.time);
    }
    edit.rule = rule_of(e);
    edit.rule_changed = false;
    edit.reminder_minutes = reminder_of(e);
    edit.reminder_changed = false;
    edit.invitees = e.attendees.iter().map(|a| a.address.clone()).collect();
    edit.organizer = e.organizer.address.clone();
    EventFields {
        edit,
        rule_text: e.rrule_text.clone(),
        path: e.href.clone(),
        event: index,
        recurring: e.rrule.is_some() || !e.rdates.is_empty() || e.recurrence_id.is_some(),
    }
}

/// The series of `uid` and the override of `instance` in `data`.
#[derive(Default)]
struct Members {
    master: Option<usize>,
    r#override: Option<usize>,
    any: Option<usize>,
}

fn members_of(data: &CalendarData, uid: &str, instance: Option<&DateTimeValue>) -> Members {
    let mut m = Members::default();
    for (i, e) in data.events.iter().enumerate() {
        if e.uid != uid {
            continue;
        }
        if m.any.is_none() {
            m.any = Some(i);
        }
        match &e.recurrence_id {
            None => {
                if m.master.is_none() {
                    m.master = Some(i);
                }
            }
            Some(rid) => {
                if instance.is_some_and(|inst| same_instance(rid, inst)) {
                    m.r#override = Some(i);
                }
            }
        }
    }
    m
}

/// The occurrence an edit is about: the override of `instance`, else the series' occurrence there,
/// else (no instance) the event's own — a lone override's too (an invitation to one meeting).
fn chosen_occurrence(
    data: &CalendarData,
    m: &Members,
    instance: Option<&DateTimeValue>,
    zone: &TimeZone,
) -> Option<(usize, Occurrence)> {
    if let Some(o) = m.r#override {
        return own_occurrence(data, o, zone).map(|occ| (o, occ));
    }
    let Some(instance) = instance else {
        let index = m.master.or(m.any)?;
        return own_occurrence(data, index, zone).map(|occ| (index, occ));
    };
    let master = m.master?;
    series_occurrence(data, master, instance, zone).map(|occ| (master, occ))
}

// ---- times -----------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Times {
    start_date: Date,
    start_time: Option<Time>,
    end_date: Date,
    end_time: Option<Time>,
}

/// The start an edit gives: its day (none when only a time) and its time (none when only a day).
#[derive(Debug, Clone, Copy, Default)]
struct GivenStart {
    date: Option<Date>,
    time: Option<Time>,
}

fn given_start(start: &Option<EventMoment>) -> GivenStart {
    match start {
        None => GivenStart::default(),
        Some(EventMoment::Time(t)) => GivenStart {
            date: None,
            time: Some(*t),
        },
        Some(EventMoment::Day(d)) => GivenStart {
            date: Some(d.date),
            time: d.time,
        },
    }
}

fn timed(cur: Option<&EventEdit>) -> bool {
    cur.is_some_and(|c| !c.all_day())
}

/// A timed event's length: its own, else an hour.
fn length_of(cur: Option<&EventEdit>) -> i64 {
    let Some(c) = cur.filter(|c| !c.all_day()) else {
        return 3600;
    };
    let start_time = c.start_time.unwrap_or(Time::midnight());
    let end = c.end_time.unwrap_or(start_time);
    let end_date = c.end_date.unwrap_or(c.start_date);
    naive(c.start_date, start_time)
        .secs_to(&naive(end_date, end))
        .max(0)
}

/// The end time of an end given as a day: its own, else the event's, else an hour after `start`.
fn end_time_for(cur: Option<&EventEdit>, end: &DateSpec, start: Time) -> Time {
    end.time
        .or(if timed(cur) {
            cur.and_then(|c| c.end_time)
        } else {
            None
        })
        .unwrap_or_else(|| time_of_secs(secs_of_day(start) + 3600))
}

/// A timed event's end as `end` gives it — a time alone on the start's day (the next one when it is
/// earlier) —, else its length kept.
fn timed_end_of(
    cur: Option<&EventEdit>,
    end: &Option<EventMoment>,
    start: &NaiveDateTime,
) -> Option<NaiveDateTime> {
    match end {
        None => start.add_secs(length_of(cur)),
        Some(EventMoment::Time(alone)) => {
            let date = if *alone < start.time {
                brulion_dates::add_days(start.date, 1)?
            } else {
                start.date
            };
            Some(naive(date, *alone))
        }
        Some(EventMoment::Day(d)) => Some(naive(d.date, end_time_for(cur, d, start.time))),
    }
}

fn timed_end(
    cur: Option<&EventEdit>,
    end: &Option<EventMoment>,
    mut t: Times,
) -> Result<Times, EventProblem> {
    let start = naive(t.start_date, t.start_time.unwrap_or(Time::midnight()));
    let Some(e) = timed_end_of(cur, end, &start).filter(|e| *e >= start) else {
        return Err(EventProblem::EndBeforeStart);
    };
    t.end_date = e.date;
    t.end_time = Some(e.time);
    Ok(t)
}

/// The last day of an all-day event: as given, else as many days as it had.
fn all_day_end(
    cur: Option<&EventEdit>,
    end: &Option<EventMoment>,
    mut t: Times,
) -> Result<Times, EventProblem> {
    match end {
        Some(EventMoment::Day(d)) if d.time.is_none() => t.end_date = d.date,
        Some(_) => return Err(EventProblem::AllDayWithTime),
        None => {
            let days = cur.map_or(0, |c| {
                days_to(c.start_date, c.end_date.unwrap_or(c.start_date)).max(0)
            });
            t.end_date =
                brulion_dates::add_days(t.start_date, days).ok_or(EventProblem::EndBeforeStart)?;
        }
    }
    if t.end_date < t.start_date {
        return Err(EventProblem::EndBeforeStart);
    }
    Ok(t)
}

/// Whether the edited event is all-day: as given, timed when a start time is given, else as it was
/// (a new one: all-day).
fn all_day_of(cur: Option<&EventEdit>, given: &EventTimes, start: &GivenStart) -> bool {
    if let Some(all_day) = given.all_day {
        return all_day;
    }
    if start.time.is_some() {
        return false;
    }
    cur.is_none_or(EventEdit::all_day)
}

fn start_time_of(cur: Option<&EventEdit>, start: &GivenStart) -> Time {
    start
        .time
        .or(if timed(cur) {
            cur.and_then(|c| c.start_time)
        } else {
            None
        })
        .unwrap_or(Time::new(9, 0, 0, 0).expect("a time"))
}

fn resolve_times(cur: Option<&EventEdit>, given: &EventTimes) -> Result<Times, EventProblem> {
    let start = given_start(&given.start);
    let Some(start_date) = start.date.or(cur.map(|c| c.start_date)) else {
        return Err(EventProblem::NoStart);
    };
    let t = Times {
        start_date,
        start_time: None,
        end_date: start_date,
        end_time: None,
    };
    if !all_day_of(cur, given, &start) {
        let t = Times {
            start_time: Some(start_time_of(cur, &start)),
            ..t
        };
        return timed_end(cur, &given.end, t);
    }
    if start.time.is_some() {
        return Err(EventProblem::AllDayWithTime);
    }
    all_day_end(cur, &given.end, t)
}

/// What an edit starts from: the event's fields (its rule and reminder not rewritten unless given),
/// or a new event's.
fn base_of(current: Option<&EventFields>) -> EventEdit {
    match current {
        None => EventEdit::new("", Date::new(1970, 1, 1).expect("a date")),
        Some(c) => {
            let mut e = c.edit.clone();
            e.rule_changed = false;
            e.reminder_changed = false;
            e
        }
    }
}

fn apply_texts(patch: &EventPatch, e: &mut EventEdit) {
    if let Some(title) = &patch.title {
        e.title.clone_from(title);
    }
    if let Some(location) = &patch.location {
        e.location.clone_from(location);
    }
    if let Some(description) = &patch.description {
        e.description.clone_from(description);
    }
}

/// The organizer `e` invites with (when its invitees changed): the event's own, which must be one
/// of the account's `addresses` (else NotOrganizer), or for one without the account's first address
/// (NoAddress when it names none and anyone is invited).
fn apply_organizer(e: &mut EventEdit, addresses: &[String]) -> EventProblem {
    if !e.invitees_changed {
        return EventProblem::None;
    }
    let mine: Vec<String> = addresses.iter().map(|a| participant_address(a)).collect();
    if !e.organizer.is_empty() {
        return if mine.contains(&participant_address(&e.organizer)) {
            EventProblem::None
        } else {
            EventProblem::NotOrganizer
        };
    }
    let Some(first) = mine.first() else {
        return if e.invitees.is_empty() {
            EventProblem::None
        } else {
            EventProblem::NoAddress
        };
    };
    e.organizer.clone_from(first);
    EventProblem::None
}

/// The rule (in its canonical form) and the reminder given; UnknownRule when the rule is none.
fn apply_rule_and_reminder(patch: &EventPatch, e: &mut EventEdit) -> EventProblem {
    if let Some(minutes) = patch.reminder_minutes {
        e.reminder_minutes = minutes.max(-1);
        e.reminder_changed = true;
    }
    let Some(rule) = &patch.rule else {
        return EventProblem::None;
    };
    let none = rule.trim().is_empty();
    e.rule = if none {
        String::new()
    } else {
        canonical_recurrence(rule)
    };
    e.rule_changed = true;
    if !none && e.rule.is_empty() {
        EventProblem::UnknownRule
    } else {
        EventProblem::None
    }
}

/// Where an occurrence of a series that started at `old` (the device's clock; `was_day`: a date)
/// starts once the series moved from `from` to `to`: as much later on the wall clock, at the new
/// time of day when the kind changed.
fn shifted_start(old: &NaiveDateTime, was_day: bool, from: &EventEdit, to: &EventEdit) -> DateSpec {
    let days = days_to(from.start_date, to.start_date);
    let moved_day = add_days_or(old.date, days);
    if to.all_day() {
        return DateSpec::day(moved_day);
    }
    if was_day || from.all_day() {
        return DateSpec::new(moved_day, to.start_time);
    }
    let (Some(from_time), Some(to_time)) = (from.start_time, to.start_time) else {
        return DateSpec::new(moved_day, to.start_time);
    };
    let shift = naive(from.start_date, from_time).secs_to(&naive(to.start_date, to_time));
    let t = old.add_secs(shift).unwrap_or(*old);
    DateSpec::new(t.date, Some(t.time))
}

/// The series' new ICS with its EXDATEs and exceptions moved along with its start.
fn moved_along(
    ics: Vec<u8>,
    uid: &str,
    data: &CalendarData,
    from: &EventEdit,
    to: &EventEdit,
    context: &TodoContext,
) -> Vec<u8> {
    if from.start_date == to.start_date && from.start_time == to.start_time {
        return ics;
    }
    let zone = context.zone_or_system();
    rename_instances(
        &ics,
        uid,
        &|old: &DateTimeValue| {
            shifted_start(
                &data.zones.to_target(old, &zone),
                old.time.is_none(),
                from,
                to,
            )
        },
        context,
    )
}

fn new_change(
    calendar: &CalendarEntry,
    intent: &EventIntent,
    context: &TodoContext,
    mut change: EventChange,
) -> Result<Planned, EventProblem> {
    let mut edit = edited_fields(None, &intent.patch)?;
    let why = apply_organizer(&mut edit, &intent.addresses);
    if why != EventProblem::None {
        return Err(why);
    }
    change.kind = EventChangeKind::Create;
    change.path = new_event_path(calendar, &intent.uid);
    change.data = new_event(&intent.uid, &edit, context);
    Ok(Planned {
        change,
        result: Some(edit),
    })
}

/// The invitation of `ics` answered as `intent` says (the whole event: [`answer_invitation`]; one
/// occurrence: [`answer_occurrence`]).
fn answer_change(
    ics: &[u8],
    intent: &EventIntent,
    context: &TodoContext,
    mut change: EventChange,
) -> Result<Planned, EventProblem> {
    let Some(answer) = intent.answer else {
        return Err(EventProblem::NoAnswer);
    };
    change.data = match &intent.instance {
        Some(instance) => answer_occurrence(
            ics,
            &intent.uid,
            instance,
            &intent.addresses,
            answer,
            context,
        ),
        None => answer_invitation(ics, &intent.uid, &intent.addresses, answer, context),
    };
    if change.data.is_empty() {
        return Err(EventProblem::NotInvited);
    }
    Ok(Planned {
        change,
        result: None,
    })
}

/// The event (`one`: the occurrence) `current` of `ics` changed as `intent` says.
fn edit_change(
    data: &CalendarData,
    ics: &[u8],
    current: &EventFields,
    one: bool,
    intent: &EventIntent,
    context: &TodoContext,
    mut change: EventChange,
) -> Result<Planned, EventProblem> {
    let mut edit = edited_fields(Some(current), &intent.patch)?;
    let why = apply_organizer(&mut edit, &intent.addresses);
    if why != EventProblem::None {
        return Err(why);
    }
    change.data = match (&intent.instance, one) {
        (Some(instance), true) => patch_occurrence(ics, &intent.uid, instance, &edit, context),
        _ => moved_along(
            patch_event(ics, &intent.uid, &edit, context),
            &intent.uid,
            data,
            &current.edit,
            &edit,
            context,
        ),
    };
    Ok(Planned {
        change,
        result: Some(edit),
    })
}

fn existing_change(
    data: &CalendarData,
    state: &CalendarState,
    intent: &EventIntent,
    context: &TodoContext,
    mut change: EventChange,
) -> Result<Planned, EventProblem> {
    let zone = context.zone_or_system();
    let current = event_fields(data, &intent.uid, intent.instance.as_ref(), &zone)?;
    let ics = state
        .resources
        .get(&change.path)
        .map(|r| r.data.clone())
        .unwrap_or_default();
    let one = intent.instance.is_some() && members_of(data, &intent.uid, None).master.is_some();
    change.kind = EventChangeKind::Update;
    if intent.kind == IntentKind::Delete {
        match (&intent.instance, one) {
            (Some(instance), true) => {
                change.data = exclude_occurrence(&ics, &intent.uid, instance, context);
            }
            _ => change.kind = EventChangeKind::Delete,
        }
        return Ok(Planned {
            change,
            result: None,
        });
    }
    if intent.kind == IntentKind::Answer {
        return answer_change(&ics, intent, context, change);
    }
    edit_change(data, &ics, &current, one, intent, context, change)
}

/// The change waiting for the same member taken out of `state`'s outbox, its kind (still new to the
/// server) and ETag carried over to `change`; false when both go (an event deleted before it was
/// ever sent).
fn replace_earlier(state: &mut CalendarState, change: &mut EventChange) -> bool {
    let Some(at) = state.outbox.iter().position(|c| c.path == change.path) else {
        return true;
    };
    let earlier = state.outbox.remove(at);
    let never_sent = earlier.kind == EventChangeKind::Create;
    change.if_match = earlier.if_match;
    if never_sent && change.kind == EventChangeKind::Delete {
        return false;
    }
    if never_sent {
        change.kind = EventChangeKind::Create;
    }
    true
}

fn path_of(data: &CalendarData, uid: &str) -> String {
    data.events
        .iter()
        .find(|e| e.uid == uid)
        .map_or_else(String::new, |e| e.href.clone())
}

// ---- JSON ------------------------------------------------------------------------------------------

fn moment_text(m: &EventMoment) -> String {
    match m {
        EventMoment::Time(t) => format!("{:02}:{:02}", t.hour(), t.minute()),
        EventMoment::Day(d) => match d.time {
            Some(t) => format!("{}T{:02}:{:02}", iso_date(d.date), t.hour(), t.minute()),
            None => iso_date(d.date),
        },
    }
}

static TIME_ONLY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{2}):([0-9]{2})\n?$").expect("the time pattern is valid"));
static DAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{4})-([0-9]{2})-([0-9]{2})(?:T([0-9]{2}):([0-9]{2}))?\n?$")
        .expect("the day pattern is valid")
});
static SAFE_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9A-Za-z-]{1,80}\n?$").expect("the id pattern is valid"));
static INSTANCE_FORM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{8}(?:T[0-9]{6}Z?)?)(?:@([^@ \t\n\x0B\x0C\r]+))?\n?$")
        .expect("the instance pattern is valid")
});

fn clock(h: &str, m: &str) -> Option<Time> {
    Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

fn moment_from(text: &str) -> Option<EventMoment> {
    if let Some(m) = TIME_ONLY.captures(text) {
        return clock(&m[1], &m[2]).map(EventMoment::Time);
    }
    let m = DAY.captures(text)?;
    let date = Date::new(m[1].parse().ok()?, m[2].parse().ok()?, m[3].parse().ok()?).ok()?;
    if date.year() < 1 {
        return None;
    }
    let mut d = DateSpec::day(date);
    if let (Some(h), Some(min)) = (m.get(4), m.get(5)) {
        d.time = Some(clock(h.as_str(), min.as_str())?);
    }
    Some(EventMoment::Day(d))
}

fn intent_kind_name(kind: IntentKind) -> &'static str {
    match kind {
        IntentKind::Create => "create",
        IntentKind::Change => "change",
        IntentKind::Delete => "delete",
        IntentKind::Answer => "answer",
    }
}

/// The answers an intent carries, by their JSON names.
const ANSWER_NAMES: [(&str, Participation); 3] = [
    ("accepted", Participation::Accepted),
    ("declined", Participation::Declined),
    ("tentative", Participation::Tentative),
];

fn answer_name(answer: Participation) -> &'static str {
    ANSWER_NAMES
        .iter()
        .find(|(_, v)| *v == answer)
        .map_or("", |(name, _)| name)
}

/// A list of addresses `key` of `json` into `out` (absent: nothing); false when it is no list of at
/// most `max` strings of at most [`MAX_ADDRESS_LENGTH`].
fn read_addresses(json: &Object, key: &str, max: usize, out: &mut Vec<String>) -> bool {
    let v = json.value(key);
    if v.is_undefined() {
        return true;
    }
    let Some(list) = v.as_array() else {
        return false;
    };
    if list.len() > max {
        return false;
    }
    for a in list {
        let Some(text) = a.as_str() else {
            return false;
        };
        if brulion_util::strings::utf16_len(text) > MAX_ADDRESS_LENGTH {
            return false;
        }
        out.push(text.to_owned());
    }
    true
}

/// An answer intent's answer from `json`; false when it is none of the known names.
fn read_answer(json: &Object, i: &mut EventIntent) -> bool {
    let answer = json.value("answer").to_qstring();
    for (name, value) in ANSWER_NAMES {
        if answer == name {
            i.answer = Some(value);
        }
    }
    i.answer.is_some()
}

/// The invitees and the account's addresses of `json`; false when malformed.
fn read_invitation(json: &Object, i: &mut EventIntent) -> bool {
    if !read_addresses(json, "addresses", MAX_ANSWER_ADDRESSES, &mut i.addresses) {
        return false;
    }
    if !json.contains_key("invitees") {
        return true;
    }
    let mut invitees = Vec::new();
    if !json.value("invitees").is_array()
        || !read_addresses(json, "invitees", MAX_ATTENDEES, &mut invitees)
    {
        return false;
    }
    i.patch.invitees = Some(invitees);
    true
}

/// A text field of `json` into `out`: absent is fine; false when it is no string or too long.
fn read_text(json: &Object, key: &str, max: usize, out: &mut Option<String>) -> bool {
    let v = json.value(key);
    if v.is_undefined() {
        return true;
    }
    match v.as_str() {
        Some(text) if brulion_util::strings::utf16_len(text) <= max => {
            *out = Some(text.to_owned());
            true
        }
        _ => false,
    }
}

fn read_moment(json: &Object, key: &str, out: &mut Option<EventMoment>) -> bool {
    let v = json.value(key);
    if v.is_undefined() {
        return true;
    }
    *out = v.as_str().and_then(moment_from);
    out.is_some()
}

fn read_all_day(json: &Object, patch: &mut EventPatch) -> bool {
    let v = json.value("allDay");
    if v.is_undefined() {
        return true;
    }
    if v.is_bool() {
        patch.times.all_day = Some(v.to_bool());
    }
    v.is_bool()
}

fn read_reminder(json: &Object, patch: &mut EventPatch) -> bool {
    let v = json.value("reminderMinutes");
    if v.is_undefined() {
        return true;
    }
    if !v.is_double() {
        return false;
    }
    let minutes = v.to_double();
    if minutes != (minutes as i64) as f64 || !(-1.0..=MAX_REMINDER_MINUTES).contains(&minutes) {
        return false;
    }
    patch.reminder_minutes = Some(minutes as i32);
    true
}

fn read_patch(json: &Object, patch: &mut EventPatch) -> bool {
    if !read_text(json, "title", MAX_TITLE, &mut patch.title)
        || !read_text(json, "location", MAX_LOCATION, &mut patch.location)
        || !read_text(json, "description", MAX_DESCRIPTION, &mut patch.description)
        || !read_text(json, "rule", MAX_TITLE, &mut patch.rule)
    {
        return false;
    }
    if !read_moment(json, "start", &mut patch.times.start)
        || !read_moment(json, "end", &mut patch.times.end)
    {
        return false;
    }
    read_all_day(json, patch) && read_reminder(json, patch)
}

fn safe_id(id: &str) -> bool {
    SAFE_ID.is_match(id)
}

fn sized_id(id: &str) -> bool {
    !id.trim().is_empty() && brulion_util::strings::utf16_len(id) <= MAX_UID
}

/// The kind, ids and time of an intent; false when one is missing or malformed.
fn read_header(json: &Object, i: &mut EventIntent) -> bool {
    const KINDS: [IntentKind; 4] = [
        IntentKind::Create,
        IntentKind::Change,
        IntentKind::Delete,
        IntentKind::Answer,
    ];
    let kind = json.value("kind").to_qstring();
    let Some(found) = KINDS.iter().find(|k| intent_kind_name(**k) == kind) else {
        return false;
    };
    i.kind = *found;
    i.id = json.value("id").to_qstring();
    i.calendar_id = json.value("calendar").to_qstring();
    i.uid = json.value("uid").to_qstring();
    i.at = parse_iso_ms(&json.value("at").to_qstring());
    safe_id(&i.id) && sized_id(&i.calendar_id) && sized_id(&i.uid) && i.at.is_some()
}

// ---- EventIntent -----------------------------------------------------------------------------------

/// The fields `patch` gives into `o` (those not given left out: kept).
fn insert_patch(o: &mut Object, patch: &EventPatch) {
    for (key, value) in [
        ("title", &patch.title),
        ("location", &patch.location),
        ("description", &patch.description),
        ("rule", &patch.rule),
    ] {
        if let Some(value) = value {
            o.insert(key, value.as_str());
        }
    }
    if let Some(start) = &patch.times.start {
        o.insert("start", moment_text(start));
    }
    if let Some(end) = &patch.times.end {
        o.insert("end", moment_text(end));
    }
    if let Some(all_day) = patch.times.all_day {
        o.insert("allDay", all_day);
    }
    if let Some(minutes) = patch.reminder_minutes {
        o.insert("reminderMinutes", minutes);
    }
    if let Some(invitees) = &patch.invitees {
        o.insert("invitees", string_array(invitees));
    }
}

fn string_array(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

impl EventIntent {
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("version", INTENT_VERSION);
        o.insert("id", self.id.as_str());
        o.insert("kind", intent_kind_name(self.kind));
        o.insert("calendar", self.calendar_id.as_str());
        o.insert("uid", self.uid.as_str());
        o.insert("at", self.at.map_or_else(String::new, format_iso_ms));
        if let Some(instance) = &self.instance {
            o.insert("instance", instance_text(instance));
        }
        insert_patch(&mut o, &self.patch);
        if self.kind == IntentKind::Answer {
            o.insert("answer", self.answer.map_or("", answer_name));
        }
        if self.kind == IntentKind::Answer || self.patch.invitees.is_some() {
            o.insert("addresses", string_array(&self.addresses));
        }
        o
    }

    /// `None` when `json` is no intent: an unknown kind or version, no calendar or UID, a
    /// malformed date, time or occurrence, a text longer than the limits.
    pub fn from_json(json: &Object) -> Option<EventIntent> {
        let mut i = EventIntent::default();
        if json.value("version").to_int_or(-1) != INTENT_VERSION || !read_header(json, &mut i) {
            return None;
        }
        let v = json.value("instance");
        if !v.is_undefined() {
            i.instance = instance_from_text(&v.to_qstring());
            i.instance.as_ref()?;
        }
        if !read_patch(json, &mut i.patch)
            || !read_invitation(json, &mut i)
            || (i.kind == IntentKind::Answer && !read_answer(json, &mut i))
        {
            return None;
        }
        Some(i)
    }
}

// ---- fields and changes ------------------------------------------------------------------------------

/// What `uid` (one occurrence of it: `instance`) is in `data` on the clock of `zone`; `Err` with
/// `NotFound` (no such UID) or `NoOccurrence` (the series has none there: left out, cancelled,
/// never one).
pub fn event_fields(
    data: &CalendarData,
    uid: &str,
    instance: Option<&DateTimeValue>,
    zone: &TimeZone,
) -> Result<EventFields, EventProblem> {
    let m = members_of(data, uid, instance);
    if m.any.is_none() {
        return Err(EventProblem::NotFound);
    }
    let Some((index, o)) = chosen_occurrence(data, &m, instance, zone) else {
        return Err(EventProblem::NoOccurrence);
    };
    Ok(fields_from(data, index, &o))
}

/// The fields `current` (`None`: a new event) has after `patch` — times as [`EventTimes`] says, the
/// rule and the reminder marked changed when given. `Err` when that is no event: no title, no
/// start, the end before the start, a time on an all-day event, a rule not understood.
pub fn edited_fields(
    current: Option<&EventFields>,
    patch: &EventPatch,
) -> Result<EventEdit, EventProblem> {
    let mut e = base_of(current);
    apply_texts(patch, &mut e);
    if let Some(invitees) = &patch.invitees {
        e.invitees.clone_from(invitees);
        e.invitees_changed = true;
    }
    let mut why = apply_rule_and_reminder(patch, &mut e);
    if why == EventProblem::None && e.title.trim().is_empty() {
        why = EventProblem::NoTitle;
    }
    if why != EventProblem::None {
        return Err(why);
    }
    let t = resolve_times(current.map(|c| &c.edit), &patch.times)?;
    e.start_date = t.start_date;
    e.start_time = t.start_time;
    e.end_date = Some(t.end_date);
    e.end_time = t.end_time;
    Ok(e)
}

/// What [`planned_change`] decided: the change and, after a create or change, the event's fields.
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub change: EventChange,
    /// The event's fields after a create or change.
    pub result: Option<EventEdit>,
}

/// The change `intent` makes of `calendar` as `state` holds it: the [`EventChange`] to queue
/// (`CalendarSync::queue_event`; its path and time set). A new event (a UID the calendar already
/// has: that event changed — an intent taken twice makes one event), the event or one occurrence
/// changed (an override), the event deleted or one occurrence left out (EXDATE). `Err` when it
/// cannot be done.
pub fn planned_change(
    calendar: &CalendarEntry,
    state: &CalendarState,
    intent: &EventIntent,
    context: &TodoContext,
) -> Result<Planned, EventProblem> {
    let p = entry_problem(calendar);
    if p != EventProblem::None {
        return Err(p);
    }
    if intent.instance.is_some() && intent.patch.rule.is_some() {
        return Err(EventProblem::OccurrenceRule);
    }
    let data = events_of(state);
    let mut change = EventChange {
        uid: intent.uid.clone(),
        at: Some(intent.at.unwrap_or_else(|| context.now.timestamp())),
        path: path_of(&data, &intent.uid),
        ..EventChange::default()
    };
    // (a UID the calendar has — a creation taken twice too: that event, changed)
    if !change.path.is_empty() {
        return existing_change(&data, state, intent, context, change);
    }
    if intent.kind != IntentKind::Create {
        return Err(EventProblem::NotFound);
    }
    new_change(calendar, intent, context, change)
}

/// `state` with `change` waiting to be sent, as `CalendarSync::queue_event` keeps it: shown at once
/// (its resources), one change per member (a later one takes an earlier one's place; deleting an
/// event never sent drops both). `change.path` must be set.
pub fn add_to_outbox(state: &mut CalendarState, mut change: EventChange) {
    let etag = state
        .resources
        .get(&change.path)
        .map_or_else(String::new, |r| r.etag.clone());
    if change.kind != EventChangeKind::Create && change.if_match.is_empty() {
        change.if_match.clone_from(&etag);
    }
    if !replace_earlier(state, &mut change) {
        state.resources.remove(&change.path);
        return;
    }
    if change.kind == EventChangeKind::Delete {
        state.resources.remove(&change.path);
    } else {
        state.resources.insert(
            change.path.clone(),
            Resource {
                etag,
                uid: change.uid.clone(),
                kind: "VEVENT".to_owned(),
                data: change.data.clone(),
            },
        );
    }
    state.outbox.push(change);
}

/// `state` of `calendar` as it will be once the app's run took `intents` in their order (those of
/// other calendars and those that cannot be made left out): what brulion-cli shows, and checks a
/// new intent against, while the app has not taken the ones it left before.
pub fn with_intents(
    mut state: CalendarState,
    calendar: &CalendarEntry,
    intents: &[EventIntent],
    context: &TodoContext,
) -> CalendarState {
    for i in intents {
        if i.calendar_id != calendar.id {
            continue;
        }
        if let Ok(planned) = planned_change(calendar, &state, i, context) {
            add_to_outbox(&mut state, planned.change);
        }
    }
    state
}

/// The events of a CalDAV calendar as `state` holds them (its VEVENT members, with their paths).
pub fn events_of(state: &CalendarState) -> CalendarData {
    let mut data = CalendarData::default();
    for (path, r) in &state.resources {
        if r.kind == "VEVENT" {
            append_calendar_data(&mut data, &r.data, path, &Default::default());
        }
    }
    data
}

/// Where a new event of `calendar` goes on the server (its path, from the UID).
pub fn new_event_path(calendar: &CalendarEntry, uid: &str) -> String {
    let mut folder = Url::new(&calendar.url).path_decoded();
    if !folder.ends_with('/') {
        folder.push('/');
    }
    let mut name: String = uid
        .chars()
        .map(|c| {
            if is_letter_or_number(c) || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if name.is_empty() {
        name = "event".to_owned();
    }
    format!("{folder}{}.ics", brulion_qt::left(&name, 120))
}

/// A new event's UID ("brulion-event-" and 16 random letters and digits).
pub fn new_event_uid() -> String {
    format!("brulion-event-{}", crate::ids::random_id(16))
}

/// An occurrence's original start as text — the app's event keys, `calendar events`' instance and
/// `calendar edit --occurrence`: "20261118T093000@Europe/Warsaw", "20261118T083000Z", "20261118".
pub fn instance_text(instance: &DateTimeValue) -> String {
    let mut text = format_date_time_value(instance);
    if !instance.tzid.is_empty() {
        text.push('@');
        text.push_str(&instance.tzid);
    }
    text
}

/// The value back; `None` when `text` is none.
pub fn instance_from_text(text: &str) -> Option<DateTimeValue> {
    let m = INSTANCE_FORM.captures(text)?;
    let mut p = Property {
        name: "RECURRENCE-ID".to_owned(),
        value: m[1].to_owned(),
        ..Property::default()
    };
    if let Some(tz) = m.get(2) {
        p.params.insert("TZID".to_owned(), tz.as_str().to_owned());
    }
    parse_date_time(&p) // (eight digits: a date)
}

// ---- the inbox ---------------------------------------------------------------------------------------

/// The changes brulion-cli asks for, waiting for the app: `<calendars folder>/inbox`.
pub fn inbox_folder(calendars_folder: &str) -> String {
    format!("{calendars_folder}/inbox")
}

/// A new intent's id, ordered by time: "20261127T091500123-k3j9x0qa" (`at` in UTC).
pub fn new_intent_id(at: Timestamp) -> String {
    let z = at.to_zoned_datetime(TimeZone::UTC);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}{:03}-{}",
        z.year(),
        z.month(),
        z.day(),
        z.hour(),
        z.minute(),
        z.second(),
        z.millisecond(),
        crate::ids::random_id(8)
    )
}

/// Leave `intent` for the app's run: `<inbox>/<intent.id>.json`, written once and atomically,
/// owner-only; never written again (the run deletes it). False when it could not be written.
pub fn post_intent(
    files: &dyn CalendarFiles,
    calendars_folder: &str,
    intent: &EventIntent,
) -> bool {
    if calendars_folder.is_empty() || !safe_id(&intent.id) {
        return false;
    }
    let folder = inbox_folder(calendars_folder);
    if !files.make_private_folder(calendars_folder) || !files.make_private_folder(&folder) {
        return false;
    }
    let path = format!("{folder}/{}.json", intent.id);
    if files.exists(&path) {
        return false; // written once
    }
    files.write_private(
        &path,
        to_json(&Value::Object(intent.to_json()), JsonFormat::Compact).as_bytes(),
    )
}

/// One file of the inbox.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingIntent {
    /// Its name in the inbox.
    pub file: String,
    /// `None`: the file is no intent (broken, too big).
    pub intent: Option<EventIntent>,
}

/// The intents waiting in the inbox, oldest first (at most `max`). Reads only.
pub fn pending_intents(
    files: &dyn CalendarFiles,
    calendars_folder: &str,
    max: usize,
) -> Vec<PendingIntent> {
    let mut out = Vec::new();
    if calendars_folder.is_empty() {
        return out;
    }
    let folder = inbox_folder(calendars_folder);
    let mut names = files.list_json(&folder);
    names.sort();
    names.truncate(max);
    for name in names {
        let path = format!("{folder}/{name}");
        let mut p = PendingIntent {
            file: name,
            intent: None,
        };
        if files
            .size(&path)
            .is_some_and(|size| size <= MAX_INTENT_BYTES)
            && let Some(bytes) = files.read(&path)
            && let Ok(doc) = parse(&bytes)
            && doc.is_object()
        {
            p.intent = EventIntent::from_json(&doc.to_object());
        }
        out.push(p);
    }
    out
}
