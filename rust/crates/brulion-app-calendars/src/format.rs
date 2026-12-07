//! Pure formatting, parsing, translation (`tr!`), and event-patch helpers for
//! [`crate::WorkspaceCalendars`] (`src/app/shell/workspacecalendars.cpp`).

use std::collections::HashSet;

use brulion_caldav::calendarsync::BusyCheck;
use brulion_caldav::client::CalendarInfo;
use brulion_caldav::eventchange::{EventMoment, EventPatch, EventProblem, EventTimes};
use brulion_caldav::eventedit::EventEdit;
use brulion_caldav::events::{Event, Participation, addresses_in, normalized_color};
use brulion_caldav::freebusy::{AttendeeBusy, BusyPeriod, merged_busy};
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, FeedMeta, LogEntry, LogKind,
    Subscription,
};
use brulion_caldav::taskmap::line_safe_text;
use brulion_dates::{
    DateSpec, UiLocale, add_days, canonical_recurrence, clock_time, format_date_short,
    format_human, iso_date, parse_iso_date,
};
use brulion_qt::{date_from_iso, left, simplified, time_from_hh_mm};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths::sanitize_file_name;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use crate::types::{
    AttendeeDetail, CalendarKind, CalendarRow, CalendarsState, DiscoveredCalendarRow, EventDetails,
    EventSaveInput, LogRow, PALETTE, SubscriptionUpdate,
};

/// Colours offered to new calendars (`WorkspaceCalendars::palette`).
pub fn palette() -> Vec<String> {
    PALETTE.iter().map(|&c| c.to_owned()).collect()
}

/// Returns `true` when calendar `entry` holds `component` (`"VEVENT"` or `"VTODO"`; empty means
/// all components).
pub fn holds(entry: &CalendarEntry, component: &str) -> bool {
    entry.components.is_empty() || entry.components.iter().any(|c| c == component)
}

/// Stable lower-case name for [`Participation`].
pub fn answer_name(p: Participation) -> &'static str {
    match p {
        Participation::NeedsAction => "needs-action",
        Participation::Accepted => "accepted",
        Participation::Declined => "declined",
        Participation::Tentative => "tentative",
        Participation::Delegated => "delegated",
    }
}

/// Parses `"accepted"`, `"declined"`, or `"tentative"` into a [`Participation`] answer.
pub fn answer_of(name: &str) -> Option<Participation> {
    match name {
        "accepted" => Some(Participation::Accepted),
        "declined" => Some(Participation::Declined),
        "tentative" => Some(Participation::Tentative),
        _ => None,
    }
}

/// Whether the account may invite people to `event`: it names at least one address and the event
/// has no organizer yet or is organized by one of the account's addresses.
pub fn may_invite(event: &Event, mine: &[String]) -> bool {
    !mine.is_empty()
        && (event.organizer.address.is_empty()
            || mine.iter().any(|a| a == &event.organizer.address))
}

/// Invitation fields projected for [`EventDetails`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct InvitationProjection {
    pub organizer: String,
    pub attendees: Vec<AttendeeDetail>,
    pub my_answer: String,
    pub can_answer: bool,
    pub answer_reaches_organizer: bool,
    pub invitees: String,
    pub can_invite: bool,
}

pub(crate) fn invitation_details(
    event: &Event,
    account: Option<&Account>,
    writable: bool,
) -> InvitationProjection {
    let mine: &[String] = account.map_or(&[], |a| a.addresses.as_slice());
    let mut attendees = Vec::with_capacity(event.attendees.len());
    let mut my_answer = String::new();
    let mut invitees = Vec::new();
    for a in &event.attendees {
        if a.address != event.organizer.address {
            invitees.push(a.address.clone());
        }
        let me = mine.iter().any(|m| m == &a.address);
        if me {
            my_answer = answer_name(a.status).to_owned();
        }
        attendees.push(AttendeeDetail {
            name: if a.name.is_empty() {
                a.address.clone()
            } else {
                a.name.clone()
            },
            address: a.address.clone(),
            answer: answer_name(a.status).to_owned(),
            role: a.role.clone(),
            me,
        });
    }
    let organizer = if event.organizer.name.is_empty() {
        event.organizer.address.clone()
    } else {
        event.organizer.name.clone()
    };
    let can_answer = writable && !my_answer.is_empty();
    let answer_reaches_organizer = account.is_some_and(Account::sends_replies);
    let can_invite = writable && may_invite(event, mine);
    InvitationProjection {
        organizer,
        attendees,
        my_answer,
        can_answer,
        answer_reaches_organizer,
        invitees: invitees.join(", "),
        can_invite,
    }
}

/// Applies plain fields (`name`, `color`, `refresh_minutes`, `alarms`) of `values` into `sub`
/// (`applySubscriptionValues`).
pub fn apply_subscription_values(sub: &mut Subscription, values: &SubscriptionUpdate) {
    if let Some(name) = &values.name {
        sub.name = simplified(name);
    }
    if let Some(color) = &values.color {
        let norm = normalized_color(color);
        if !norm.is_empty() {
            sub.color = norm;
        }
    }
    if let Some(minutes) = values.refresh_minutes {
        sub.refresh_minutes = minutes.clamp(15, 10_080);
    }
    if let Some(alarms) = values.alarms {
        sub.alarms = alarms;
    }
}

/// Parses `"yyyy-MM-dd"` from the first 10 UTF-16 units (`QDate::fromString(s.left(10), "yyyy-MM-dd")`).
pub fn parse_date(s: &str) -> Option<Date> {
    parse_iso_date(left(s, 10))
}

/// Parses `"HH:mm"` after trimming (`QTime::fromString(s.trimmed(), "HH:mm")`).
pub fn parse_time(s: &str) -> Option<Time> {
    let (h, m) = time_from_hh_mm(s.trim())?;
    Time::new(h as i8, m as i8, 0, 0).ok()
}

/// Parses `"H:mm"` or `"HH:mm"` without surrounding whitespace (`QTime::fromString(s, "H:mm")`).
pub fn parse_h_mm(s: &str) -> Option<Time> {
    let b = s.as_bytes();
    let colon = b.iter().position(|&c| c == b':')?;
    if !(1..=2).contains(&colon) || b.len() != colon + 3 {
        return None;
    }
    if !b[..colon].iter().all(u8::is_ascii_digit) || !b[colon + 1..].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let hour = if colon == 1 {
        b[0] - b'0'
    } else {
        (b[0] - b'0') * 10 + (b[1] - b'0')
    };
    let minute = (b[colon + 1] - b'0') * 10 + (b[colon + 2] - b'0');
    if hour > 23 || minute > 59 {
        return None;
    }
    Time::new(hour as i8, minute as i8, 0, 0).ok()
}

/// Parses dialog times into [`EventTimes`] (`dialogTimes`).
pub fn dialog_times(values: &EventSaveInput) -> EventTimes {
    let all_day = values.all_day;
    let start_date = parse_date(&values.start_date);
    let end_date = parse_date(&values.end_date);
    let (start_time, end_time) = if all_day {
        (None, None)
    } else {
        let default_start = Time::new(9, 0, 0, 0).expect("09:00 is a valid time");
        (
            Some(parse_time(&values.start_time).unwrap_or(default_start)),
            parse_time(&values.end_time),
        )
    };
    let start = start_date.map(|d| EventMoment::Day(DateSpec::new(d, start_time)));
    let end = end_date
        .filter(|&ed| start_date.is_none_or(|sd| ed >= sd))
        .map(|d| EventMoment::Day(DateSpec::new(d, end_time)));
    EventTimes {
        start,
        end,
        all_day: Some(all_day),
    }
}

fn times_changed(values: &EventSaveInput, before: &EventDetails) -> bool {
    let moved = values.start_date != before.start_date
        || values.end_date != before.end_date
        || (!values.all_day
            && (values.start_time != before.start_time || values.end_time != before.end_time));
    moved || values.all_day != before.all_day
}

fn dialog_invitees(values: &EventSaveInput, before: Option<&EventDetails>) -> Option<Vec<String>> {
    let invite = values.invite?;
    if let Some(prev) = before
        && !prev.can_invite
    {
        return None;
    }
    let wanted = if invite {
        addresses_in(&values.invitees)
    } else {
        Vec::new()
    };
    let previous = before.map_or_else(Vec::new, |prev| addresses_in(&prev.invitees));
    if wanted == previous {
        return None;
    }
    Some(wanted)
}

/// Builds an [`EventPatch`] containing only the fields changed compared to `before` (`None` for a
/// new event: every field). One occurrence has no rule of its own.
pub fn dialog_patch(
    values: &EventSaveInput,
    before: Option<&EventDetails>,
    one_occurrence: bool,
) -> EventPatch {
    let location = if before.is_none_or(|b| values.location != b.location) {
        Some(values.location.clone())
    } else {
        None
    };
    let description = if before.is_none_or(|b| values.description != b.description) {
        Some(values.description.clone())
    } else {
        None
    };
    let title = if before.is_none_or(|b| values.title != b.title) {
        Some(simplified(&values.title))
    } else {
        None
    };
    let times = if before.is_none_or(|b| times_changed(values, b)) {
        dialog_times(values)
    } else {
        EventTimes::default()
    };
    let rule = if !one_occurrence && before.is_none_or(|b| values.rule != b.rule) {
        Some(canonical_recurrence(&values.rule))
    } else {
        None
    };
    let reminder_minutes = if before.is_none_or(|b| values.reminder_minutes != b.reminder_minutes) {
        Some(values.reminder_minutes)
    } else {
        None
    };
    let invitees = dialog_invitees(values, before);
    EventPatch {
        title,
        location,
        description,
        times,
        rule,
        reminder_minutes,
        invitees,
    }
}

/// Formats `whenText` ("Fri, Nov 20, 14:00–15:30") in `locale` relative to `current_year`.
pub fn when_text(edit: &EventEdit, locale: UiLocale, current_year: i32) -> String {
    let mut when = format_date_short(edit.start_date, locale, Some(current_year));
    let end_date = edit.end_date.unwrap_or(edit.start_date);
    if let Some(start_time) = edit.start_time {
        when.push_str(", ");
        when.push_str(&clock_time(start_time));
        when.push('–');
        if end_date != edit.start_date {
            when.push_str(&format_date_short(end_date, locale, Some(current_year)));
            when.push(' ');
        }
        when.push_str(&clock_time(edit.end_time.unwrap_or(start_time)));
    } else if end_date != edit.start_date {
        when.push_str(" – ");
        when.push_str(&format_date_short(end_date, locale, Some(current_year)));
    }
    when
}

/// Formats a journal bullet line for an event (`WorkspaceCalendars::journalLine`).
pub fn journal_line_from_details(e: &EventDetails) -> String {
    let mut line = String::from("- ");
    if !e.start_time.is_empty() {
        line.push_str(&e.start_time);
        if !e.end_time.is_empty() && e.end_time != e.start_time && e.end_date == e.start_date {
            line.push('–');
            line.push_str(&e.end_time);
        }
        line.push(' ');
    }
    line.push_str(&line_safe_text(&e.title));
    if !e.calendar_name.is_empty() {
        line.push_str(" (");
        line.push_str(&e.calendar_name);
        line.push(')');
    }
    let where_str = simplified(&e.location);
    if !where_str.is_empty() {
        line.push_str("\n  location:: ");
        line.push_str(&where_str);
    }
    line
}

/// Converts the free/busy dialog's start/end strings into local zoned bounds in `zone`
/// (`WorkspaceCalendars::busyRange`). All-day events span `[first 00:00, (last + 1 day) 00:00)`.
pub fn busy_range(
    start_date: &str,
    start_time: &str,
    end_date: &str,
    end_time: &str,
    all_day: bool,
    zone: &TimeZone,
) -> Option<(ZonedDateTime, ZonedDateTime)> {
    let (y1, m1, d1) = date_from_iso(start_date)?;
    let (y2, m2, d2) = date_from_iso(end_date)?;
    let first = Date::new(y1 as i16, m1 as i8, d1 as i8).ok()?;
    let last = Date::new(y2 as i16, m2 as i8, d2 as i8).ok()?;
    let from = if all_day {
        Time::midnight()
    } else {
        parse_h_mm(start_time)?
    };
    let to = if all_day {
        Time::midnight()
    } else {
        parse_h_mm(end_time)?
    };
    let end_day = if all_day { add_days(last, 1)? } else { last };
    let start_zdt = first
        .to_datetime(from)
        .to_zoned_datetime(zone.clone())
        .ok()?;
    let end_zdt = end_day
        .to_datetime(to)
        .to_zoned_datetime(zone.clone())
        .ok()?;
    Some((start_zdt, end_zdt))
}

/// Formats busy periods in `zone` relative to `day` ("09:00–10:30, 13:00–14:00"; another day than
/// `day` includes its `yyyy-MM-dd` date).
pub fn periods_text(periods: &[BusyPeriod], day: Date, zone: &TimeZone) -> String {
    let mut out = Vec::with_capacity(periods.len());
    for p in periods {
        let a = p.start.to_zoned_datetime(zone.clone());
        let b = p.end.to_zoned_datetime(zone.clone());
        let at = if a.date() == day {
            format!("{:02}:{:02}", a.hour(), a.minute())
        } else {
            format!("{} {:02}:{:02}", iso_date(a.date()), a.hour(), a.minute())
        };
        let until = if b.date() == a.date() {
            format!("{:02}:{:02}", b.hour(), b.minute())
        } else {
            format!("{} {:02}:{:02}", iso_date(b.date()), b.hour(), b.minute())
        };
        out.push(format!("{at}–{until}"));
    }
    out.join(", ")
}

/// Translates an attendee's free/busy entry into a sentence (`WorkspaceCalendars::attendeeText`).
pub fn attendee_text(attendee: &AttendeeBusy, day: Date, zone: &TimeZone) -> String {
    if !attendee.known {
        return tr!(
            "brulion::shell::WorkspaceCalendars",
            "%1: unknown (%2).",
            attendee.address,
            attendee.status
        );
    }
    if attendee.periods.is_empty() {
        return tr!(
            "brulion::shell::WorkspaceCalendars",
            "%1: free.",
            attendee.address
        );
    }
    let periods = periods_text(&merged_busy(attendee.periods.clone()), day, zone);
    tr!(
        "brulion::shell::WorkspaceCalendars",
        "%1: busy %2.",
        attendee.address,
        periods
    )
}

/// Translates an attendees free/busy error code (`WorkspaceCalendars::attendeesProblemText`).
pub fn attendees_problem_text(code: &str) -> String {
    match code {
        "no-outbox" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The server does not tell others' free/busy (no scheduling), or the account was added before Brulion asked it: add the account again."
        ),
        "no-address" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The account has no address to ask others' free/busy with."
        ),
        _ => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The invitees' free/busy could not be asked (%1).",
            code
        ),
    }
}

/// Formats a [`BusyCheck`] answer into translated sentences (`WorkspaceCalendars::busyText`).
pub fn busy_text(check: &BusyCheck, calendar_name: &str, day: Date, zone: &TimeZone) -> String {
    if !check.problem.is_empty() {
        return error_text(&check.problem);
    }
    let mut out = Vec::new();
    if !check.calendar_problem.is_empty() {
        out.push(tr!(
            "brulion::shell::WorkspaceCalendars",
            "%1 tells no free/busy.",
            calendar_name
        ));
    } else if check.calendar.is_empty() {
        out.push(tr!(
            "brulion::shell::WorkspaceCalendars",
            "%1 is free then.",
            calendar_name
        ));
    } else {
        let periods = periods_text(&check.calendar, day, zone);
        out.push(tr!(
            "brulion::shell::WorkspaceCalendars",
            "%1 is busy %2.",
            calendar_name,
            periods
        ));
    }
    for a in &check.attendees {
        out.push(attendee_text(a, day, zone));
    }
    if !check.attendees_problem.is_empty() {
        out.push(attendees_problem_text(&check.attendees_problem));
    }
    out.join(" ")
}

/// Translates an [`EventProblem`] into the event dialog's error message
/// (`WorkspaceCalendars::savingProblemText`).
pub fn saving_problem_text(why: EventProblem) -> String {
    match why {
        EventProblem::NoTitle | EventProblem::NoStart => tr!(
            "brulion::shell::WorkspaceCalendars",
            "An event needs a title and a date."
        ),
        EventProblem::NotOrganizer => tr!(
            "brulion::shell::WorkspaceCalendars",
            "Someone else organizes this event: only they can change whom it invites."
        ),
        EventProblem::NoAddress => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The account names no address to invite people with: add it again in the sync center."
        ),
        _ => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The event could not be saved."
        ),
    }
}

/// Translates a calendar error code into user-facing text (`WorkspaceCalendars::errorText`).
pub fn error_text(code: &str) -> String {
    match code {
        "" => String::new(),
        "auth" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The server refused the user name or password."
        ),
        "not-found" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "Nothing was found at this address."
        ),
        "network" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The server cannot be reached. Check the address and the connection."
        ),
        "timeout" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The server did not answer in time."
        ),
        "parse" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The answer is not a calendar (perhaps a login page)."
        ),
        "oversized" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The calendar is too large."
        ),
        "forbidden" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The server does not allow this."
        ),
        "server" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The server had a problem. It is tried again later."
        ),
        "cors" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The server does not let other websites read the calendar (CORS). The apps for Linux, Windows and Android can."
        ),
        "not-ready" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "Calendars are not ready."
        ),
        "cli-change" => tr!(
            "brulion::shell::WorkspaceCalendars",
            "A change of an event asked for from the command line or by an AI agent could not be made."
        ),
        other => tr!(
            "brulion::shell::WorkspaceCalendars",
            "The calendar could not be updated (%1).",
            other
        ),
    }
}

/// Formats `time` in `zone` as human-friendly text relative to `today`
/// (`WorkspaceCalendars::human`).
pub fn format_human_timestamp(
    time: Option<Timestamp>,
    zone: &TimeZone,
    locale: UiLocale,
    today: Date,
) -> String {
    let Some(ts) = time else {
        return String::new();
    };
    let local = ts.to_zoned_datetime(zone.clone());
    let hm = Time::new(local.hour(), local.minute(), 0, 0).ok();
    format_human(&DateSpec::new(local.date(), hm), locale, Some(today))
}

/// Formats `at` as `yyyy-MM-ddTHH:mm:ssZ` (`QDateTime::toString(Qt::ISODate)` on UTC instants),
/// or `""` when `None`.
pub fn format_iso_utc_secs(at: Option<Timestamp>) -> String {
    let Some(ts) = at else {
        return String::new();
    };
    let z = ts.to_zoned_datetime(TimeZone::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        z.year(),
        z.month(),
        z.day(),
        z.hour(),
        z.minute(),
        z.second(),
    )
}

/// Default URL selection in the account discovery dialog (`WorkspaceCalendars::defaultChoice`):
/// URLs of calendars holding events (`tasks == false`), or of calendars holding tasks only
/// (`tasks == true`).
pub fn default_choice(found: &[DiscoveredCalendarRow], tasks: bool) -> Vec<String> {
    found
        .iter()
        .filter(|m| {
            if tasks {
                m.tasks && !m.events
            } else {
                m.events
            }
        })
        .map(|m| m.url.clone())
        .collect()
}

/// Default task page path for a calendar (`"Kalendarze/Praca.md"` or `"Calendars/Work.md"`).
///
/// Mirrors `WorkspaceCalendars::defaultTaskPage`: passes `simplified(calendar_name)` through
/// `brulion_util::paths::sanitize_file_name`, which itself falls back to `"Untitled"` when no
/// safe characters remain (keeping exact parity with C++ `paths::sanitizeFileName`).
pub fn default_task_page(calendar_name: &str, task_folder: &str, language: &str) -> String {
    let folder = if !task_folder.is_empty() {
        task_folder
    } else if language == "pl" {
        "Kalendarze"
    } else {
        "Calendars"
    };
    let mut name = sanitize_file_name(&simplified(calendar_name));
    if name.is_empty() {
        name = if language == "pl" {
            "Zadania".to_owned()
        } else {
            "Tasks".to_owned()
        };
    }
    format!("{folder}/{name}.md")
}

/// Extracts the host of a user-typed server address (`QUrl::fromUserInput(server).host()`).
pub fn host_from_user_input(server: &str) -> String {
    let trimmed = server.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let url = if trimmed.contains("://") {
        Url::new(trimmed)
    } else {
        Url::new(&format!("https://{trimmed}"))
    };
    url.host()
}

/// Extracts `path.section('/', -2, -2)` (second-to-last `'/'`-delimited segment, `""` if absent).
pub fn path_second_to_last_section(path: &str) -> &str {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 2 {
        parts[parts.len() - 2]
    } else {
        ""
    }
}

/// Picks the next unused colour from [`PALETTE`], wrapping around from the start once all colours
/// are in `used`.
pub fn next_palette_color(used: &HashSet<String>, next: &mut usize) -> String {
    while *next < PALETTE.len() && used.contains(PALETTE[*next]) {
        *next += 1;
    }
    let color = PALETTE[*next % PALETTE.len()];
    *next += 1;
    color.to_owned()
}

/// Converts discovered [`CalendarInfo`] entries into [`DiscoveredCalendarRow`]s, assigning unused
/// palette colours and default task pages (`WorkspaceCalendars::discoveredRows`).
pub fn discovered_rows(
    found: &[CalendarInfo],
    existing_colors: &HashSet<String>,
    task_folder: &str,
    language: &str,
) -> Vec<DiscoveredCalendarRow> {
    let mut used = existing_colors.clone();
    for c in found {
        used.insert(c.color.clone());
    }
    let mut next = 0usize;
    let mut rows = Vec::with_capacity(found.len());
    for c in found {
        let color = if c.color.is_empty() {
            next_palette_color(&used, &mut next)
        } else {
            c.color.clone()
        };
        let name = if c.name.is_empty() {
            let decoded = Url::new(&c.url).path_decoded();
            path_second_to_last_section(&decoded).to_owned()
        } else {
            c.name.clone()
        };
        let task_page = default_task_page(&name, task_folder, language);
        rows.push(DiscoveredCalendarRow {
            url: c.url.clone(),
            name,
            color,
            events: c.holds_events(),
            tasks: c.holds_tasks(),
            read_only: c.read_only,
            components: c.components.clone(),
            task_page,
        });
    }
    rows
}

/// Builds a [`CalendarRow`] for a subscription (`WorkspaceCalendars::subscriptionRow`).
pub fn subscription_row(
    sub: &Subscription,
    meta: &FeedMeta,
    zone: &TimeZone,
    locale: UiLocale,
    today: Date,
) -> CalendarRow {
    let code = if meta.cors {
        "cors".to_owned()
    } else {
        meta.error.clone()
    };
    let status_text = if meta.fetched_at.is_some() {
        let when = format_human_timestamp(meta.fetched_at, zone, locale, today);
        tr!("brulion::shell::WorkspaceCalendars", "Updated %1", when)
    } else if meta.error.is_empty() {
        tr!("brulion::shell::WorkspaceCalendars", "Not fetched yet")
    } else {
        String::new()
    };
    let name = if sub.name.is_empty() {
        Url::new(&sub.url).host()
    } else {
        sub.name.clone()
    };
    CalendarRow {
        id: sub.id.clone(),
        kind: CalendarKind::Subscription,
        name,
        color: sub.color.clone(),
        visible: sub.visible,
        read_only: true,
        events: true,
        alarms: sub.alarms,
        tasks: false,
        holds_events: true,
        holds_tasks: false,
        task_page: String::new(),
        account: String::new(),
        url: sub.url.clone(),
        error_text: error_text(&code),
        error: code,
        status_text,
        cors: meta.cors,
        refresh_minutes: sub.refresh_minutes,
        event_count: meta.events,
        task_count: 0,
        outbox: 0,
    }
}

/// Builds a [`CalendarRow`] for a CalDAV calendar (`WorkspaceCalendars::calendarRow`).
pub fn calendar_row(
    settings: &CalendarSettings,
    entry: &CalendarEntry,
    state: &CalendarState,
    zone: &TimeZone,
    locale: UiLocale,
    today: Date,
) -> CalendarRow {
    let account = settings.account(&entry.account);
    let status_text = if state.synced_at.is_some() && state.error.is_empty() {
        let when = format_human_timestamp(state.synced_at, zone, locale, today);
        tr!("brulion::shell::WorkspaceCalendars", "Synced %1", when)
    } else if state.synced_at.is_none() {
        tr!("brulion::shell::WorkspaceCalendars", "Not synced yet")
    } else {
        String::new()
    };
    let tasks = state
        .resources
        .values()
        .filter(|res| res.kind == "VTODO")
        .count() as i32;
    CalendarRow {
        id: entry.id.clone(),
        kind: CalendarKind::CalDav,
        name: entry.name.clone(),
        color: entry.color.clone(),
        visible: entry.visible,
        read_only: entry.read_only,
        events: entry.show_events,
        alarms: entry.alarms,
        tasks: entry.sync_tasks,
        holds_events: holds(entry, "VEVENT"),
        holds_tasks: holds(entry, "VTODO"),
        task_page: entry.task_page.clone(),
        account: account.map_or_else(String::new, |a| a.name.clone()),
        url: entry.url.clone(),
        error: state.error.clone(),
        error_text: error_text(&state.error),
        status_text,
        cors: false,
        refresh_minutes: account.map_or(15, |a| a.interval_minutes),
        event_count: state.resources.len() as i32 - tasks,
        task_count: tasks,
        outbox: state.outbox.len() as i32,
    }
}

/// Builds one [`LogRow`] for a stored [`LogEntry`] (`WorkspaceCalendars::log`).
pub fn log_row(entry: &LogEntry, zone: &TimeZone, locale: UiLocale, today: Date) -> LogRow {
    let (kind, tone, text) = match entry.kind {
        LogKind::Refreshed => (
            "refreshed",
            "success",
            tr!("brulion::shell::WorkspaceCalendars", "Updated: %n event(s)")
                .replace("%n", &entry.downloaded.to_string()),
        ),
        LogKind::Synced => (
            "synced",
            "success",
            tr!(
                "brulion::shell::WorkspaceCalendars",
                "%1 received, %2 sent, %3 deleted",
                entry.downloaded,
                entry.uploaded,
                entry.deleted
            ),
        ),
        LogKind::Conflict => {
            let text = match entry.code.as_str() {
                "both" => tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "Changed on both sides: “%1” — both versions kept",
                    entry.text
                ),
                "restored" => tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "Changed on one side and deleted on the other: “%1” kept",
                    entry.text
                ),
                _ => tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "Changed on both sides: “%1” — the newer version kept",
                    entry.text
                ),
            };
            ("conflict", "warning", text)
        }
        LogKind::Deleted => {
            let template = tr!(
                "brulion::shell::WorkspaceCalendars",
                "%n deletion(s) wait for a confirmation: %1"
            )
            .replace("%n", &entry.deleted.to_string());
            (
                "deleted",
                "warning",
                brulion_tr::arg(&template, &[&entry.text as &dyn std::fmt::Display]),
            )
        }
        LogKind::Error => ("error", "danger", error_text(&entry.code)),
    };
    LogRow {
        when: format_iso_utc_secs(entry.at),
        when_text: format_human_timestamp(entry.at, zone, locale, today),
        kind: kind.to_owned(),
        tone: tone.to_owned(),
        name: entry.name.clone(),
        text,
        detail: if entry.kind == LogKind::Error {
            entry.text.clone()
        } else {
            String::new()
        },
    }
}

/// Computes the translated overall status string (`WorkspaceCalendars::statusText`).
pub fn status_text_for(
    state: CalendarsState,
    last_error: &str,
    last_run: Option<Timestamp>,
    zone: &TimeZone,
    locale: UiLocale,
    today: Date,
) -> String {
    match state {
        CalendarsState::Disabled => tr!("brulion::shell::WorkspaceCalendars", "No calendars"),
        CalendarsState::Syncing => {
            tr!("brulion::shell::WorkspaceCalendars", "Updating calendars…")
        }
        CalendarsState::Offline => tr!(
            "brulion::shell::WorkspaceCalendars",
            "Offline — calendars wait for the network"
        ),
        CalendarsState::Error => error_text(last_error),
        CalendarsState::Idle => {
            if last_run.is_some() {
                let when = format_human_timestamp(last_run, zone, locale, today);
                tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "Calendars updated %1",
                    when
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "Calendars not updated yet"
                )
            }
        }
    }
}
