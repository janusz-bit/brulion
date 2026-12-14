//! Calendars of other programs (`commands_calendar.cpp`, docs/UI.md "Calendars", docs/CLI.md
//! "Calendar events"): `calendar list` and `calendar events` read what the app's last sync kept
//! on this device (`<device state>/calendars`); `calendar add`, `edit`, `delete` and `answer`
//! validate against the pending view and leave an intent in `<device state>/calendars/inbox` for
//! the app.

use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;

use brulion_caldav::eventchange::{
    EventIntent, EventMoment, EventPatch, EventProblem, IntentKind, events_of, inbox_folder,
    instance_from_text, instance_text, new_event_uid, new_intent_id, pending_intents,
    planned_change, post_intent, problem_code, with_intents, writable_problem,
};
use brulion_caldav::eventedit::EventEdit;
use brulion_caldav::events::{
    CalendarData, Event, Occurrence, ParseLimits, Participation, addresses_in,
    append_calendar_data, occurrences, parse_calendar_data,
};
use brulion_caldav::files::StdFiles;
use brulion_caldav::rrule::{ExpandLimits, NaiveDateTime};
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore,
};
use brulion_caldav::taskmap::TodoContext;
use brulion_dates::{DateSpec, add_days, canonical_recurrence, clock_time, days_to, iso_date};
use brulion_io::ical::DateTimeValue;
use brulion_qt::simplified;
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_util::unicode::to_lower;
use brulion_vault::{StdFs, Vault};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::commands::app::is_app_running;
use crate::context::Call;
use crate::notes::trimmed;
use crate::types::{
    CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_REFUSED,
    EXIT_UNAVAILABLE, EXIT_USAGE,
};

const MAX_PENDING_INTENTS: usize = 1000;

/// The calendars the app set up on this device, or `None` (no state folder, never set up). Read
/// only: the app is the one writer of their state.
fn store_of(call: &Call<'_>) -> Option<CalendarStore> {
    let state = call.ctx.state_dir();
    if state.is_empty() {
        return None;
    }
    let folder = format!("{state}/calendars");
    if !Path::new(&format!("{folder}/calendars.json")).exists() {
        return None;
    }
    Some(CalendarStore::new(&folder, Rc::new(StdFiles)))
}

fn context_of(call: &Call<'_>) -> TodoContext {
    let zone = TimeZone::system();
    let zoned = call
        .ctx
        .now()
        .datetime
        .to_zoned_datetime(zone.clone())
        .unwrap_or_else(|_| Timestamp::now().to_zoned_datetime(zone.clone()));
    TodoContext::new(zoned, Some(zone))
}

/// The changes left for the app that it has not taken yet, oldest first.
fn pending_of(store: &CalendarStore) -> Vec<EventIntent> {
    pending_intents(store.files().as_ref(), store.folder(), MAX_PENDING_INTENTS)
        .into_iter()
        .filter_map(|p| p.intent)
        .collect()
}

/// A CalDAV calendar's state as it will be once the app took the changes left for it.
fn view_of(
    store: &CalendarStore,
    entry: &CalendarEntry,
    pending: &[EventIntent],
    context: &TodoContext,
) -> CalendarState {
    with_intents(store.state(&entry.id), entry, pending, context)
}

/// One source of events: a subscription or a CalDAV calendar.
struct Source {
    id: String,
    kind: &'static str, // "subscription" | "caldav"
    name: String,
    color: String,
    account: String,
    visible: bool,
    read_only: bool,
    events: bool,
    tasks: bool,
    alarms: bool,
    synced_at: Option<Timestamp>,
    error: String,
}

fn sources_of(store: &CalendarStore) -> Vec<Source> {
    let mut out = Vec::new();
    let settings = store.settings();
    for sub in &settings.subscriptions {
        let meta = store.feed_meta(&sub.id);
        out.push(Source {
            id: sub.id.clone(),
            kind: "subscription",
            name: sub.name.clone(),
            color: sub.color.clone(),
            account: String::new(),
            visible: sub.visible,
            read_only: true,
            events: true,
            tasks: false,
            alarms: false,
            synced_at: meta.fetched_at,
            error: meta.error,
        });
    }
    for c in &settings.calendars {
        let account = settings
            .account(&c.account)
            .map(|a| {
                if a.name.is_empty() {
                    a.user.clone()
                } else {
                    a.name.clone()
                }
            })
            .unwrap_or_default();
        let st = store.state(&c.id);
        out.push(Source {
            id: c.id.clone(),
            kind: "caldav",
            name: c.name.clone(),
            color: c.color.clone(),
            account,
            visible: c.visible,
            read_only: c.read_only,
            events: c.show_events,
            tasks: c.sync_tasks,
            alarms: c.alarms,
            synced_at: st.synced_at,
            error: st.error,
        });
    }
    out
}

fn time_text(t: &NaiveDateTime, all_day: bool) -> String {
    if all_day {
        iso_date(t.date)
    } else {
        format!("{}T{}", iso_date(t.date), clock_time(t.time))
    }
}

fn format_synced_at(ts: Option<Timestamp>) -> Value {
    match ts {
        Some(at) => {
            let z = at.to_zoned_datetime(TimeZone::UTC);
            Value::from(format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                z.year(),
                z.month(),
                z.day(),
                z.hour(),
                z.minute(),
                z.second()
            ))
        }
        None => Value::Null,
    }
}

fn no_calendars_text() -> String {
    tr!(
        "brulion::cli",
        "No calendars: they are set up in the app (Sync center, Calendars)"
    )
}

/// `calendar list`.
pub(super) fn calendar_list(call: &mut Call<'_>) -> CommandResult {
    let store = store_of(call);
    let mut list = Vec::new();
    let mut text = String::new();
    if let Some(store) = &store {
        for x in sources_of(store) {
            let mut o = Object::new();
            o.insert("id", x.id.as_str());
            o.insert("kind", x.kind);
            o.insert("name", x.name.as_str());
            o.insert("color", x.color.as_str());
            o.insert("visible", x.visible);
            o.insert("readOnly", x.read_only);
            o.insert("events", x.events);
            if x.kind == "caldav" {
                o.insert("account", x.account.as_str());
                o.insert("tasks", x.tasks);
                o.insert("alarms", x.alarms);
            }
            o.insert("syncedAt", format_synced_at(x.synced_at));
            if !x.error.is_empty() {
                o.insert("error", x.error.as_str());
            }
            list.push(Value::Object(o));
            let dot = if x.visible { "● " } else { "○ " };
            let kind_label = if x.kind == "caldav" {
                let caldav = tr!("brulion::cli", "CalDAV");
                if x.account.is_empty() {
                    caldav
                } else {
                    format!("{caldav} {}", x.account)
                }
            } else {
                tr!("brulion::cli", "subscription")
            };
            let err_suffix = if x.error.is_empty() {
                String::new()
            } else {
                format!(" — {}", tr!("brulion::cli", "error: %1", x.error))
            };
            text.push_str(&format!("{dot}{} — {kind_label}{err_suffix}\n", x.name));
        }
    }
    if list.is_empty() {
        text = format!("{}\n", no_calendars_text());
    }
    let mut result = Object::new();
    result.insert("calendars", list);
    call.ok(result, &text)
}

/// The events of one source: a subscription's feed, or a CalDAV calendar's members with pending
/// changes applied. `pending_uids` receives the UIDs those changes touch.
fn data_of(
    store: &CalendarStore,
    source: &Source,
    pending: &[EventIntent],
    context: &TodoContext,
    pending_uids: &mut HashSet<String>,
) -> CalendarData {
    let mut data = CalendarData::default();
    if source.kind == "subscription" {
        append_calendar_data(
            &mut data,
            &store.feed_data(&source.id),
            "",
            &ParseLimits::default(),
        );
        return data;
    }
    let settings = store.settings();
    for intent in pending {
        if intent.calendar_id == source.id {
            pending_uids.insert(intent.uid.clone());
        }
    }
    match settings.calendar(&source.id) {
        Some(entry) => events_of(&view_of(store, entry, pending, context)),
        None => data,
    }
}

struct EventRow {
    sort_key: (Date, Time),
    json: Object,
    line: String,
}

/// `"2026-10-14 08:00–08:15 Title (Calendar) — place"`.
fn line_of(source: &Source, event: &Event, occ: &Occurrence) -> String {
    let mut line = if occ.all_day {
        iso_date(occ.start.date)
    } else {
        format!(
            "{} {}–{}",
            iso_date(occ.start.date),
            clock_time(occ.start.time),
            clock_time(occ.end.time)
        )
    };
    let title = if event.summary.is_empty() {
        tr!("brulion::cli", "(no title)")
    } else {
        event.summary.clone()
    };
    line.push_str(&format!(" {title} ({})", source.name));
    if !event.location.is_empty() {
        line.push_str(" — ");
        line.push_str(&event.location);
    }
    line
}

fn row_of(source: &Source, event: &Event, occ: &Occurrence, pending: bool) -> EventRow {
    let mut j = Object::new();
    j.insert("calendar", source.name.as_str());
    j.insert("calendarId", source.id.as_str());
    j.insert("uid", event.uid.as_str());
    j.insert("title", event.summary.as_str());
    j.insert("start", time_text(&occ.start, occ.all_day));
    j.insert(
        "end",
        if occ.all_day {
            iso_date(occ.last_day())
        } else {
            time_text(&occ.end, false)
        },
    );
    j.insert("allDay", occ.all_day);
    j.insert("recurring", occ.recurring);
    if let Some(instance) = &occ.instance {
        j.insert("instance", instance_text(instance));
    }
    if pending {
        j.insert("pending", true);
    }
    if !event.location.is_empty() {
        j.insert("location", event.location.as_str());
    }
    if !event.description.is_empty() {
        j.insert("description", event.description.as_str());
    }
    if !event.status.is_empty() {
        j.insert("status", event.status.as_str());
    }
    let sort_time = if occ.all_day {
        Time::midnight()
    } else {
        occ.start.time
    };
    EventRow {
        sort_key: (occ.start.date, sort_time),
        json: j,
        line: line_of(source, event, occ),
    }
}

fn rows_of(
    store: &CalendarStore,
    filter: &str,
    from: Date,
    last: Date,
    context: &TodoContext,
    truncated: &mut bool,
) -> Vec<EventRow> {
    let mut rows = Vec::new();
    let pending = pending_of(store);
    let filter_lower = to_lower(filter);
    let zone = context.zone.clone().unwrap_or_else(TimeZone::system);
    for source in sources_of(store) {
        let named =
            filter.is_empty() || source.id == filter || to_lower(&source.name) == filter_lower;
        if !named || !source.events {
            continue;
        }
        let mut pending_uids = HashSet::new();
        let data = data_of(store, &source, &pending, context, &mut pending_uids);
        let (list, cut) = occurrences(&data, from, last, &zone, &ExpandLimits::default());
        for occ in &list {
            let event = &data.events[occ.event];
            rows.push(row_of(
                &source,
                event,
                occ,
                pending_uids.contains(&event.uid),
            ));
        }
        *truncated = *truncated || cut;
    }
    rows.sort_by_key(|r| r.sort_key);
    rows
}

fn range_of(call: &mut Call<'_>) -> Option<(Date, Date)> {
    let from_str = call.str("from");
    let from = call.date(&from_str)?;
    let to = if call.has("to") {
        let to_str = call.str("to");
        Some(call.date(&to_str)?)
    } else {
        None
    };
    let last = match to {
        Some(day) => day,
        None => add_days(from, 6).unwrap_or(from),
    };
    if last < from {
        call.set_error(
            EXIT_USAGE,
            "bad_range",
            &tr!("brulion::cli", "--to is before --from"),
            Object::new(),
        );
        return None;
    }
    if days_to(from, last) > 800 {
        call.set_error(
            EXIT_USAGE,
            "bad_range",
            &tr!("brulion::cli", "At most 800 days at a time"),
            Object::new(),
        );
        return None;
    }
    Some((from, last))
}

/// `calendar events`.
pub(super) fn calendar_events(call: &mut Call<'_>) -> CommandResult {
    let Some((from, last)) = range_of(call) else {
        return call.failed();
    };
    let limit = usize::try_from(call.integer("limit", 200).clamp(1, 5000)).unwrap_or(200);
    let store = store_of(call);
    let mut truncated = false;
    let mut rows = if let Some(store) = &store {
        let filter = trimmed(&call.str("calendar")).to_owned();
        rows_of(
            store,
            &filter,
            from,
            last,
            &context_of(call),
            &mut truncated,
        )
    } else {
        Vec::new()
    };
    if rows.len() > limit {
        rows.truncate(limit);
        truncated = true;
    }
    let mut events = Vec::new();
    let mut text = String::new();
    for row in rows {
        events.push(Value::Object(row.json));
        text.push_str(&row.line);
        text.push('\n');
    }
    if events.is_empty() {
        text = if store.is_some() {
            format!("{}\n", tr!("brulion::cli", "No events in these days"))
        } else {
            format!("{}\n", no_calendars_text())
        };
    }
    let mut result = Object::new();
    result.insert("from", iso_date(from));
    result.insert("to", iso_date(last));
    result.insert("events", events);
    result.insert("truncated", truncated);
    call.ok(result, &text)
}

// ---- changes ------------------------------------------------------------------------------------

fn refusal(call: &Call<'_>, problem: EventProblem, calendar: &str, uid: &str) -> CommandResult {
    let (exit, code, message) = match problem {
        EventProblem::None => (
            EXIT_INTERNAL,
            "internal",
            tr!("brulion::cli", "Something went wrong"),
        ),
        EventProblem::NoCalendar => (
            EXIT_NOT_FOUND,
            "calendar_not_found",
            tr!(
                "brulion::cli",
                "No calendar “%1” (calendar list shows them)",
                calendar
            ),
        ),
        EventProblem::Subscription => (
            EXIT_REFUSED,
            "calendar_read_only",
            tr!(
                "brulion::cli",
                "“%1” is an ICS subscription: Brulion only reads the copy it fetches from the calendar's address, so its events are changed where the calendar is published. Add the event to a CalDAV calendar instead (calendar list: kind caldav)",
                calendar
            ),
        ),
        EventProblem::ReadOnly => (
            EXIT_REFUSED,
            "calendar_read_only",
            tr!(
                "brulion::cli",
                "“%1” is read-only on its server: this account may not change it",
                calendar
            ),
        ),
        EventProblem::NoEvents => (
            EXIT_REFUSED,
            "calendar_read_only",
            tr!(
                "brulion::cli",
                "“%1” holds tasks only (they are task lines of the notes)",
                calendar
            ),
        ),
        EventProblem::EventsHidden => (
            EXIT_REFUSED,
            "calendar_read_only",
            tr!(
                "brulion::cli",
                "The app does not show the events of “%1” (its “Events in the calendar” is off in the Sync center)",
                calendar
            ),
        ),
        EventProblem::NotFound => (
            EXIT_NOT_FOUND,
            "event_not_found",
            tr!(
                "brulion::cli",
                "No such event in “%1” (calendar events shows each one's uid)",
                calendar
            ),
        ),
        EventProblem::NoOccurrence => (
            EXIT_NOT_FOUND,
            "occurrence_not_found",
            tr!(
                "brulion::cli",
                "The event has no occurrence there in “%1” (calendar events shows each one's instance)",
                calendar
            ),
        ),
        EventProblem::NoTitle => (
            EXIT_USAGE,
            "no_title",
            tr!("brulion::cli", "An event needs a title"),
        ),
        EventProblem::NoStart => (
            EXIT_USAGE,
            "no_start",
            tr!(
                "brulion::cli",
                "A new event needs its day: --start (jutro 10:00, 2026-12-01)"
            ),
        ),
        EventProblem::EndBeforeStart => (
            EXIT_USAGE,
            "end_before_start",
            tr!("brulion::cli", "The end is before the start"),
        ),
        EventProblem::AllDayWithTime => (
            EXIT_USAGE,
            "all_day_with_time",
            tr!(
                "brulion::cli",
                "An all-day event has no times: give its days alone, or leave out --all-day"
            ),
        ),
        EventProblem::UnknownRule => (
            EXIT_PARSE,
            "recurrence_not_understood",
            tr!("brulion::cli", "The recurrence is not understood"),
        ),
        EventProblem::OccurrenceRule => (
            EXIT_USAGE,
            "occurrence_rule",
            tr!(
                "brulion::cli",
                "One occurrence has no recurrence of its own: leave out --occurrence to change the series"
            ),
        ),
        EventProblem::NotInvited => (
            EXIT_REFUSED,
            "not_invited",
            tr!(
                "brulion::cli",
                "The event does not invite this account (or “%1” does not know the account's addresses: add the account again in the app)",
                calendar
            ),
        ),
        EventProblem::NoAnswer => (
            EXIT_USAGE,
            "no_answer",
            tr!("brulion::cli", "An answer is accept, decline or tentative"),
        ),
        EventProblem::NotOrganizer => (
            EXIT_REFUSED,
            "not_organizer",
            tr!(
                "brulion::cli",
                "Someone else organizes this event: only they can change whom it invites"
            ),
        ),
        EventProblem::NoAddress => (
            EXIT_REFUSED,
            "no_address",
            tr!(
                "brulion::cli",
                "The account of “%1” names no address to invite people with (its server gives none, or the account was added before Brulion asked: add it again in the app)",
                calendar
            ),
        ),
    };
    let mut details = Object::new();
    details.insert("reason", problem_code(problem));
    details.insert("calendar", calendar);
    if !uid.is_empty() {
        details.insert("uid", uid);
    }
    call.fail(exit, code, &message, details)
}

/// A time alone (`"10:30"`, `"9.15"`): it keeps the event's day.
fn bare_time(text: &str) -> Option<Time> {
    let sep = text.find([':', '.'])?;
    let h_str = &text[..sep];
    let m_str = &text[sep + 1..];
    if !(1..=2).contains(&h_str.len())
        || m_str.len() != 2
        || !h_str.bytes().all(|b| b.is_ascii_digit())
        || !m_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let hour: i8 = h_str.parse().ok()?;
    let minute: i8 = m_str.parse().ok()?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) {
        return None;
    }
    Time::new(hour, minute, 0, 0).ok()
}

fn moment_arg(
    call: &mut Call<'_>,
    name: &str,
    day_needed: bool,
    out: &mut Option<EventMoment>,
) -> bool {
    if !call.has(name) {
        return true;
    }
    let text = trimmed(&call.str(name)).to_owned();
    if !day_needed && let Some(time) = bare_time(&text) {
        *out = Some(EventMoment::Time(time));
        return true;
    }
    match call.date_spec(&text, name) {
        Some(spec) => {
            *out = Some(EventMoment::Day(spec));
            true
        }
        None => false,
    }
}

fn none_word(text: &str) -> bool {
    let lower = to_lower(text);
    lower.is_empty() || matches!(lower.as_str(), "none" | "brak" | "off" | "nie" | "no")
}

/// `--reminder`: minutes before the start (`"15"`, `"15m"`, `"1h"`, `"2 d"`, `"1w"`; Polish units
/// too), or `Some(-1)` for none.
fn reminder_of(raw: &str) -> Option<i32> {
    let text = to_lower(trimmed(raw));
    if none_word(&text) {
        return Some(-1);
    }
    let digits = text.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 6 {
        return None;
    }
    let num: i64 = text[..digits].parse().ok()?;
    let unit = trimmed(&text[digits..]);
    let mult: i64 = match unit {
        "" | "m" | "min" | "minut" | "minuty" => 1,
        "h" | "godz" | "godzina" | "godziny" => 60,
        "d" | "dni" | "dzień" => 1440,
        "w" | "tyg" | "tydzień" | "tygodnie" => 10_080,
        _ => return None,
    };
    let minutes = num.saturating_mul(mult);
    if minutes > 366 * 1440 {
        None
    } else {
        i32::try_from(minutes).ok()
    }
}

fn text_args(call: &mut Call<'_>, kind: IntentKind, patch: &mut EventPatch) {
    if call.args.contains_key("title") {
        patch.title = Some(simplified(&call.str("title")));
    }
    if call.args.contains_key("location") {
        patch.location = Some(simplified(&call.str("location")));
    }
    if call.args.contains_key("description")
        || (call.ctx.globals.stdin_text && kind != IntentKind::Delete)
    {
        patch.description = Some(call.text("description"));
    }
}

fn rule_args(call: &mut Call<'_>, patch: &mut EventPatch) -> bool {
    if call.args.contains_key("every") {
        let every = trimmed(&call.str("every")).to_owned();
        let rule = if none_word(&every) {
            String::new()
        } else {
            canonical_recurrence(&every)
        };
        if rule.is_empty() && !none_word(&every) {
            let mut details = Object::new();
            details.insert(
                "examples",
                vec![
                    Value::from("co tydzień"),
                    Value::from("every 2 weeks"),
                    Value::from("every weekday"),
                    Value::from("jede Woche"),
                    Value::from("jeden Werktag"),
                    Value::from("none"),
                ],
            );
            call.set_error(
                EXIT_PARSE,
                "recurrence_not_understood",
                &tr!("brulion::cli", "Not a recurrence: %1", every),
                details,
            );
            return false;
        }
        patch.rule = Some(rule);
    }
    if call.args.contains_key("reminder") {
        let raw = call.str("reminder");
        let Some(minutes) = reminder_of(&raw) else {
            let mut details = Object::new();
            details.insert(
                "examples",
                vec![
                    Value::from("15"),
                    Value::from("1h"),
                    Value::from("2d"),
                    Value::from("none"),
                ],
            );
            call.set_error(
                EXIT_PARSE,
                "reminder_not_understood",
                &tr!("brulion::cli", "Not a reminder: %1", raw),
                details,
            );
            return false;
        };
        patch.reminder_minutes = Some(minutes);
    }
    true
}

fn patch_args(call: &mut Call<'_>, kind: IntentKind, patch: &mut EventPatch) -> bool {
    if call.flag("allDay") && call.flag("timed") {
        call.set_error(
            EXIT_USAGE,
            "bad_arguments",
            &tr!("brulion::cli", "--all-day and --timed exclude each other"),
            Object::new(),
        );
        return false;
    }
    if call.flag("allDay") || call.flag("timed") {
        patch.times.all_day = Some(call.flag("allDay"));
    }
    text_args(call, kind, patch);
    if call.args.contains_key("invite") {
        patch.invitees = Some(addresses_in(&call.str("invite")));
    }
    let creating = kind == IntentKind::Create;
    moment_arg(call, "start", creating, &mut patch.times.start)
        && moment_arg(call, "end", false, &mut patch.times.end)
        && rule_args(call, patch)
}

fn calendars_named(settings: &CalendarSettings, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = to_lower(name);
    for sub in &settings.subscriptions {
        if sub.id == name || to_lower(&sub.name) == lower {
            out.push(sub.id.clone());
        }
    }
    for c in &settings.calendars {
        if c.id == name || to_lower(&c.name) == lower {
            out.push(c.id.clone());
        }
    }
    out
}

fn holding(
    store: &CalendarStore,
    pending: &[EventIntent],
    context: &TodoContext,
    uid: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    let settings = store.settings();
    for sub in &settings.subscriptions {
        let data = parse_calendar_data(&store.feed_data(&sub.id), &ParseLimits::default());
        if data.events.iter().any(|e| e.uid == uid) {
            out.push(sub.id.clone());
        }
    }
    for c in &settings.calendars {
        let view = view_of(store, c, pending, context);
        if view.resources.values().any(|r| r.uid == uid) {
            out.push(c.id.clone());
        }
    }
    out
}

fn name_of(settings: &CalendarSettings, id: &str) -> String {
    if let Some(c) = settings.calendar(id) {
        return c.name.clone();
    }
    settings
        .subscription(id)
        .map_or_else(|| id.to_owned(), |sub| sub.name.clone())
}

fn candidates_for(
    call: &Call<'_>,
    store: &CalendarStore,
    pending: &[EventIntent],
    context: &TodoContext,
    intent: &EventIntent,
) -> Vec<String> {
    let settings = store.settings();
    let given = trimmed(&call.str("calendar")).to_owned();
    if !given.is_empty() {
        return calendars_named(&settings, &given);
    }
    if intent.kind != IntentKind::Create {
        return holding(store, pending, context, &intent.uid);
    }
    settings
        .calendars
        .iter()
        .filter(|c| writable_problem(&settings, &c.id) == EventProblem::None)
        .map(|c| c.id.clone())
        .collect()
}

fn no_single_calendar(
    call: &mut Call<'_>,
    settings: &CalendarSettings,
    ids: &[String],
    intent: &EventIntent,
) {
    let given = trimmed(&call.str("calendar")).to_owned();
    if !ids.is_empty() {
        let names: Vec<Value> = ids
            .iter()
            .map(|id| Value::from(name_of(settings, id)))
            .collect();
        let mut details = Object::new();
        details.insert("calendars", names);
        call.set_error(
            EXIT_CONFLICT,
            "calendar_required",
            &tr!(
                "brulion::cli",
                "Several calendars could take it: name one with --calendar"
            ),
            details,
        );
    } else if !given.is_empty() {
        call.set_error(
            EXIT_NOT_FOUND,
            "calendar_not_found",
            &tr!(
                "brulion::cli",
                "No calendar “%1” (calendar list shows them)",
                given
            ),
            Object::new(),
        );
    } else if intent.kind == IntentKind::Create {
        call.set_error(
            EXIT_REFUSED,
            "calendar_read_only",
            &tr!(
                "brulion::cli",
                "No calendar takes new events: add a CalDAV account in the app (Sync center, Calendars)"
            ),
            Object::new(),
        );
    } else {
        call.set_error(
            EXIT_NOT_FOUND,
            "event_not_found",
            &tr!(
                "brulion::cli",
                "No calendar holds the event %1 (calendar events shows each one's uid)",
                intent.uid
            ),
            Object::new(),
        );
    }
}

fn calendar_of(
    call: &mut Call<'_>,
    store: &CalendarStore,
    pending: &[EventIntent],
    context: &TodoContext,
    intent: &EventIntent,
) -> Option<String> {
    let ids = candidates_for(call, store, pending, context, intent);
    if ids.len() == 1 {
        return ids.into_iter().next();
    }
    no_single_calendar(call, &store.settings(), &ids, intent);
    None
}

fn occurrences_on(
    data: &CalendarData,
    uid: &str,
    day: &DateSpec,
    zone: &TimeZone,
) -> Vec<DateTimeValue> {
    let (list, _) = occurrences(data, day.date, day.date, zone, &ExpandLimits::default());
    list.into_iter()
        .filter_map(|occ| {
            let at_time = day.time.is_none_or(|t| occ.start.time == t);
            if occ.uid == uid && occ.start.date == day.date && at_time {
                occ.instance
            } else {
                None
            }
        })
        .collect()
}

fn occurrence_of(
    call: &mut Call<'_>,
    data: &CalendarData,
    uid: &str,
    zone: &TimeZone,
) -> Option<DateTimeValue> {
    let text = trimmed(&call.str("occurrence")).to_owned();
    if let Some(v) = instance_from_text(&text) {
        return Some(v);
    }
    let day = call.date_spec(&text, "occurrence")?;
    let found = occurrences_on(data, uid, &day, zone);
    if found.len() == 1 {
        return found.into_iter().next();
    }
    if found.is_empty() {
        call.set_error(
            EXIT_NOT_FOUND,
            "occurrence_not_found",
            &tr!(
                "brulion::cli",
                "The event has no occurrence on %1 (calendar events shows each one's instance)",
                text
            ),
            Object::new(),
        );
    } else {
        let instances: Vec<Value> = found
            .iter()
            .map(|v| Value::from(instance_text(v)))
            .collect();
        let mut details = Object::new();
        details.insert("instances", instances);
        call.set_error(
            EXIT_CONFLICT,
            "ambiguous_occurrence",
            &tr!(
                "brulion::cli",
                "Several occurrences start on %1: give its time or its instance",
                text
            ),
            details,
        );
    }
    None
}

fn moment_json(date: Date, time: Option<Time>) -> String {
    match time {
        Some(t) => format!("{}T{}", iso_date(date), clock_time(t)),
        None => iso_date(date),
    }
}

fn event_json(e: &EventEdit) -> Object {
    let end_date = e.end_date.unwrap_or(e.start_date);
    let mut o = Object::new();
    o.insert("title", e.title.as_str());
    o.insert("start", moment_json(e.start_date, e.start_time));
    o.insert("end", moment_json(end_date, e.end_time));
    o.insert("allDay", e.all_day());
    if !e.location.is_empty() {
        o.insert("location", e.location.as_str());
    }
    if !e.description.is_empty() {
        o.insert("description", e.description.as_str());
    }
    if !e.rule.is_empty() {
        o.insert("rule", e.rule.as_str());
    }
    if e.reminder_minutes >= 0 {
        o.insert("reminderMinutes", e.reminder_minutes);
    }
    if !e.invitees.is_empty() {
        o.insert(
            "invitees",
            Value::Array(e.invitees.iter().map(|a| Value::from(a.as_str())).collect()),
        );
    }
    o
}

/// What a person reads: `"“Zebranie” 2026-12-01 10:00–11:00"`.
fn event_line(e: &EventEdit) -> String {
    let end_date = e.end_date.unwrap_or(e.start_date);
    let mut when = iso_date(e.start_date);
    if let Some(start_time) = e.start_time {
        let end_time = e.end_time.unwrap_or(start_time);
        when.push(' ');
        when.push_str(&clock_time(start_time));
        when.push('–');
        if end_date != e.start_date {
            when.push_str(&iso_date(end_date));
            when.push(' ');
        }
        when.push_str(&clock_time(end_time));
    } else if end_date != e.start_date {
        when.push_str(" – ");
        when.push_str(&iso_date(end_date));
    }
    format!("“{}” {when}", simplified(&e.title))
}

fn app_json(call: &Call<'_>) -> Object {
    let running = is_app_running(call.ctx);
    let current = call.ctx.settings_value("vaults/current");
    let fs = StdFs::new();
    let same = !current.is_empty()
        && Vault::id_for_path(&fs, &current) == Vault::id_for_path(&fs, call.ctx.vault_root());
    let mut o = Object::new();
    o.insert("running", running);
    o.insert("sameNotebook", same);
    o
}

fn queued_text(app: &Object) -> String {
    if app.value("running").to_bool() && app.value("sameNotebook").to_bool() {
        tr!(
            "brulion::cli",
            "The app takes it now, shows it and sends it to the server."
        )
    } else {
        tr!(
            "brulion::cli",
            "Brulion takes it when it has this notebook open (at once while it runs), shows it and sends it to the server."
        )
    }
}

fn target_of<'a>(
    call: &mut Call<'_>,
    settings: &'a CalendarSettings,
    store: &CalendarStore,
    pending: &[EventIntent],
    context: &TodoContext,
    intent: &mut EventIntent,
) -> Option<&'a CalendarEntry> {
    intent.uid = if intent.kind == IntentKind::Create {
        new_event_uid()
    } else {
        trimmed(&call.str("uid")).to_owned()
    };
    intent.calendar_id = calendar_of(call, store, pending, context, intent)?;
    let problem = writable_problem(settings, &intent.calendar_id);
    if problem != EventProblem::None {
        call.error = refusal(
            call,
            problem,
            &name_of(settings, &intent.calendar_id),
            &intent.uid,
        )
        .error;
        return None;
    }
    let entry = settings.calendar(&intent.calendar_id)?;
    if call.has("occurrence") {
        let data = events_of(&view_of(store, entry, pending, context));
        let zone = context.zone.clone().unwrap_or_else(TimeZone::system);
        intent.instance = Some(occurrence_of(call, &data, &intent.uid, &zone)?);
    }
    Some(entry)
}

/// When a change is asked: now on the real clock (never `--now`'s), and after every change left
/// before it — the app takes them in that order.
fn asked_at(pending: &[EventIntent]) -> Timestamp {
    let mut at = Timestamp::now();
    for intent in pending {
        if let Some(prev) = intent.at
            && let Ok(next) = prev.checked_add(SignedDuration::from_millis(1))
            && next > at
        {
            at = next;
        }
    }
    at
}

fn answer_arg(call: &mut Call<'_>, intent: &mut EventIntent) -> bool {
    let raw = call.text("answer");
    let word = to_lower(trimmed(&raw));
    let parsed = match word.as_str() {
        "accept" | "accepted" | "yes" | "tak" => Some(Participation::Accepted),
        "decline" | "declined" | "no" | "nie" => Some(Participation::Declined),
        "tentative" | "maybe" | "może" => Some(Participation::Tentative),
        _ => None,
    };
    match parsed {
        Some(answer) => {
            intent.answer = Some(answer);
            true
        }
        None => {
            call.set_error(
                EXIT_USAGE,
                "no_answer",
                &tr!("brulion::cli", "An answer is accept, decline or tentative"),
                Object::new(),
            );
            false
        }
    }
}

fn answer_text(intent: &EventIntent) -> String {
    match intent.answer.unwrap_or(Participation::NeedsAction) {
        Participation::Accepted => tr!("brulion::cli", "invitation accepted"),
        Participation::Declined => tr!("brulion::cli", "invitation declined"),
        Participation::Tentative => tr!("brulion::cli", "invitation answered: maybe"),
        Participation::NeedsAction | Participation::Delegated => String::new(),
    }
}

fn no_reply_text() -> String {
    tr!(
        "brulion::cli",
        "The account's server was not seen sending answers to organizers (no scheduling, RFC 6638): your answer is kept in the calendar, but tell the organizer yourself. (An account added before Brulion asked its server sends them once added again.)"
    )
}

fn change_answer(
    call: &Call<'_>,
    entry: &CalendarEntry,
    intent: &EventIntent,
    result: Option<&EventEdit>,
    reply_sent: bool,
) -> CommandResult {
    let kind_name = match intent.kind {
        IntentKind::Create => "create",
        IntentKind::Change => "change",
        IntentKind::Delete => "delete",
        IntentKind::Answer => "answer",
    };
    let app = app_json(call);
    let mut o = Object::new();
    o.insert("queued", !call.dry_run());
    o.insert("id", intent.id.as_str());
    o.insert("kind", kind_name);
    o.insert("calendar", entry.name.as_str());
    o.insert("calendarId", entry.id.as_str());
    o.insert("uid", intent.uid.as_str());
    o.insert("app", app.clone());
    if let Some(instance) = &intent.instance {
        o.insert("instance", instance_text(instance));
    }
    let mut text = format!("{}: ", entry.name);
    if intent.kind == IntentKind::Answer {
        o.insert("answer", intent.to_json().value("answer").clone());
        o.insert("replySent", reply_sent);
        text.push_str(&answer_text(intent));
        if !reply_sent {
            text.push('\n');
            text.push_str(&no_reply_text());
        }
    } else if let Some(edit) = result {
        o.insert("event", event_json(edit));
        text.push_str(&event_line(edit));
    } else if intent.instance.is_some() {
        text.push_str(&tr!("brulion::cli", "one occurrence left out"));
    } else {
        text.push_str(&tr!("brulion::cli", "deleted"));
    }
    if call.dry_run() {
        o.insert("dryRun", true);
    }
    text.push('\n');
    if call.dry_run() {
        text.push_str(&tr!(
            "brulion::cli",
            "Dry run: nothing was left for the app."
        ));
    } else {
        text.push_str(&queued_text(&app));
    }
    text.push('\n');
    call.ok(o, &text)
}

fn posted(
    call: &Call<'_>,
    store: &CalendarStore,
    entry: &CalendarEntry,
    intent: &EventIntent,
    result: Option<&EventEdit>,
    reply_sent: bool,
) -> CommandResult {
    if !call.dry_run() && !post_intent(store.files().as_ref(), store.folder(), intent) {
        return call.fail(
            EXIT_INTERNAL,
            "io_error",
            &tr!(
                "brulion::cli",
                "The change could not be left for the app in %1",
                inbox_folder(store.folder())
            ),
            Object::new(),
        );
    }
    let fields = matches!(intent.kind, IntentKind::Create | IntentKind::Change);
    change_answer(
        call,
        entry,
        intent,
        if fields { result } else { None },
        reply_sent,
    )
}

fn intent_of(
    call: &mut Call<'_>,
    kind: IntentKind,
    pending: &[EventIntent],
    intent: &mut EventIntent,
) -> bool {
    let at = asked_at(pending);
    intent.kind = kind;
    intent.at = Some(at);
    intent.id = new_intent_id(at);
    if kind == IntentKind::Answer {
        answer_arg(call, intent)
    } else {
        patch_args(call, kind, &mut intent.patch)
    }
}

fn change(call: &mut Call<'_>, kind: IntentKind) -> CommandResult {
    let Some(store) = store_of(call) else {
        return call.fail(
            EXIT_UNAVAILABLE,
            "no_calendars",
            &no_calendars_text(),
            Object::new(),
        );
    };
    let context = context_of(call);
    let pending = pending_of(&store);
    let mut intent = EventIntent::default();
    if !intent_of(call, kind, &pending, &mut intent) {
        return call.failed();
    }
    let settings = store.settings();
    let Some(entry) = target_of(call, &settings, &store, &pending, &context, &mut intent) else {
        return call.failed();
    };
    let account = settings.account(&entry.account);
    if let Some(acc) = account
        && (kind == IntentKind::Answer || intent.patch.invitees.is_some())
    {
        intent.addresses = acc.addresses.clone();
    }
    let view = view_of(&store, entry, &pending, &context);
    let planned = match planned_change(entry, &view, &intent, &context) {
        Ok(planned) => planned,
        Err(why) => return refusal(call, why, &entry.name, &intent.uid),
    };
    let reply_sent = account.is_some_and(Account::sends_replies);
    posted(
        call,
        &store,
        entry,
        &intent,
        planned.result.as_ref(),
        reply_sent,
    )
}

/// `calendar add`.
pub(super) fn calendar_add(call: &mut Call<'_>) -> CommandResult {
    change(call, IntentKind::Create)
}

/// `calendar edit`.
pub(super) fn calendar_edit(call: &mut Call<'_>) -> CommandResult {
    change(call, IntentKind::Change)
}

/// `calendar delete`.
pub(super) fn calendar_delete(call: &mut Call<'_>) -> CommandResult {
    change(call, IntentKind::Delete)
}

/// `calendar answer`.
pub(super) fn calendar_answer(call: &mut Call<'_>) -> CommandResult {
    change(call, IntentKind::Answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_times_parse_colon_and_dot() {
        assert_eq!(bare_time("9:15"), Some(Time::new(9, 15, 0, 0).expect("t")));
        assert_eq!(bare_time("09.30"), Some(Time::new(9, 30, 0, 0).expect("t")));
        assert_eq!(
            bare_time("23:59"),
            Some(Time::new(23, 59, 0, 0).expect("t"))
        );
        assert_eq!(bare_time("0:00"), Some(Time::new(0, 0, 0, 0).expect("t")));
        for bad in ["", "24:00", "10:60", "10:5", "100:00", "10:00:00", "jutro"] {
            assert_eq!(bare_time(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn reminder_durations_in_english_and_polish() {
        let rows = [
            ("none", Some(-1)),
            ("brak", Some(-1)),
            ("OFF", Some(-1)),
            ("15", Some(15)),
            ("15m", Some(15)),
            ("15 min", Some(15)),
            ("1h", Some(60)),
            ("2 godz", Some(120)),
            ("1d", Some(1440)),
            ("2 dni", Some(2880)),
            ("1 dzień", Some(1440)),
            ("1w", Some(10_080)),
            ("2 tygodnie", Some(20_160)),
            ("0", Some(0)),
            ("400d", None),
            ("abc", None),
            ("15x", None),
        ];
        for (input, want) in rows {
            assert_eq!(reminder_of(input), want, "{input:?}");
        }
    }
}
