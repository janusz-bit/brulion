//! Events written by Brulion (docs/UI.md "Calendars" — the event dialog): a new VEVENT, the
//! server's one changed (only what the dialog shows; everything else of it kept), one occurrence of
//! a series changed (an override with its RECURRENCE-ID) or left out (EXDATE). Wall-clock times are
//! written with the device's zone (TZID and a VTIMEZONE) (`eventedit.h`; its implementation is in
//! the C++'s `taskmap.cpp`).

use brulion_dates::{DateSpec, parse_recurrence};
use brulion_io::ical::{
    self, Component, DateTimeValue, escape_text, format_date, format_local_date_time,
    parse_date_time,
};
use brulion_qt::{left, simplified};
use jiff::civil::{Date, Time};

use crate::events::{
    MAX_ADDRESS_LENGTH, MAX_ATTENDEES, Participation, participant_address, typed_address,
};
use crate::rrule::{secs_of_day, time_of_secs};
use crate::taskmap::{
    TodoContext, date_property, ensure_timezone, make_property, normalized_description,
    remove_property, serialize, set_date, set_property, stamp,
};
use crate::util::{add_days_or, trimmed_upper};

/// What the event dialog edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventEdit {
    pub title: String,
    pub location: String,
    pub description: String,
    pub start_date: Date,
    /// `None`: an all-day event.
    pub start_time: Option<Time>,
    /// The last day (all-day: inclusive); `None` (the C++'s invalid date) means the start's.
    pub end_date: Option<Date>,
    pub end_time: Option<Time>,
    /// Brulion's rule ("every week"), "" none.
    pub rule: String,
    /// `false`: the RRULE stays as the server has it.
    pub rule_changed: bool,
    /// A DISPLAY alarm this long before the start; -1 none.
    pub reminder_minutes: i32,
    pub reminder_changed: bool,
    /// The people invited (addresses, "mailto:" optional), the account's address their organizer
    /// (written only with one); the server's scheduling (RFC 6638) sends them the invitation.
    /// Written when `invitees_changed`: those still invited keep their answers.
    pub invitees: Vec<String>,
    pub organizer: String,
    pub invitees_changed: bool,
}

impl EventEdit {
    /// An edit of a one-day event with everything else as the C++'s defaults.
    pub fn new(title: &str, start_date: Date) -> EventEdit {
        EventEdit {
            title: title.to_owned(),
            location: String::new(),
            description: String::new(),
            start_date,
            start_time: None,
            end_date: None,
            end_time: None,
            rule: String::new(),
            rule_changed: true,
            reminder_minutes: -1,
            reminder_changed: true,
            invitees: Vec::new(),
            organizer: String::new(),
            invitees_changed: false,
        }
    }

    pub fn all_day(&self) -> bool {
        self.start_time.is_none()
    }
}

/// The ATTENDEE of `event` whose address is one of `addresses`: its index among the properties.
fn attendee_in(event: &Component, addresses: &[String]) -> Option<usize> {
    event
        .properties
        .iter()
        .position(|p| p.name == "ATTENDEE" && addresses.contains(&participant_address(&p.value)))
}

fn is_brulion_alarm(a: &Component) -> bool {
    if a.name != "VALARM" {
        return false;
    }
    let action = trimmed_upper(&a.text("ACTION"));
    action.is_empty() || action == "DISPLAY" || action == "AUDIO"
}

fn write_event_fields(
    e: &mut Component,
    edit: &EventEdit,
    ctx: &TodoContext,
    used_zone: &mut bool,
) {
    let zone = ctx.zone.as_ref();
    set_property(
        e,
        "SUMMARY",
        &escape_text(&simplified(&edit.title)),
        Default::default(),
    );
    if edit.location.trim().is_empty() {
        remove_property(e, "LOCATION");
    } else {
        set_property(
            e,
            "LOCATION",
            &escape_text(&simplified(&edit.location)),
            Default::default(),
        );
    }
    if edit.description.trim().is_empty() {
        remove_property(e, "DESCRIPTION");
    } else {
        set_property(
            e,
            "DESCRIPTION",
            &escape_text(&normalized_description(&edit.description)),
            Default::default(),
        );
    }
    remove_property(e, "DURATION");
    match edit.start_time {
        None => {
            set_date(
                e,
                "DTSTART",
                &DateSpec::day(edit.start_date),
                zone,
                used_zone,
            );
            let last = edit
                .end_date
                .filter(|end| *end >= edit.start_date)
                .unwrap_or(edit.start_date);
            // exclusive
            set_date(
                e,
                "DTEND",
                &DateSpec::day(add_days_or(last, 1)),
                zone,
                used_zone,
            );
        }
        Some(start_time) => {
            set_date(
                e,
                "DTSTART",
                &DateSpec::new(edit.start_date, Some(start_time)),
                zone,
                used_zone,
            );
            let mut end_day = edit.end_date.unwrap_or(edit.start_date);
            // QTime::addSecs wraps around midnight.
            let mut end_time = edit
                .end_time
                .unwrap_or_else(|| time_of_secs(secs_of_day(start_time) + 3600));
            if (end_day, end_time) < (edit.start_date, start_time) {
                end_day = edit.start_date;
                end_time = start_time;
            }
            set_date(
                e,
                "DTEND",
                &DateSpec::new(end_day, Some(end_time)),
                zone,
                used_zone,
            );
        }
    }
    if edit.reminder_changed {
        e.children.retain(|a| !is_brulion_alarm(a));
        if edit.reminder_minutes >= 0 {
            let mut alarm = Component {
                name: "VALARM".to_owned(),
                ..Component::default()
            };
            alarm
                .properties
                .push(make_property("ACTION", &[], "DISPLAY"));
            alarm.properties.push(make_property(
                "DESCRIPTION",
                &[],
                &escape_text(&simplified(&edit.title)),
            ));
            let trigger = if edit.reminder_minutes == 0 {
                "PT0S".to_owned()
            } else {
                format!("-PT{}M", edit.reminder_minutes)
            };
            alarm
                .properties
                .push(make_property("TRIGGER", &[], &trigger));
            e.children.push(alarm);
        }
    }
}

/// The addresses `edit` invites: each once, in `participant_address()` form, not the organizer's
/// own, at most [`MAX_ATTENDEES`]; none without an organizer (an account naming no address invites
/// nobody).
fn invitees_of(edit: &EventEdit) -> Vec<String> {
    let organizer = participant_address(&edit.organizer);
    let mut out: Vec<String> = Vec::new();
    for a in &edit.invitees {
        let address = if a.trim().is_empty() {
            String::new()
        } else {
            left(&typed_address(a), MAX_ADDRESS_LENGTH).to_owned()
        };
        if !organizer.is_empty()
            && !address.is_empty()
            && address != organizer
            && !out.contains(&address)
            && out.len() < MAX_ATTENDEES
        {
            out.push(address);
        }
    }
    out
}

/// `e`'s invitation as `edit` says (when it changed them): the ATTENDEEs still invited kept as they
/// are (their answers), the others removed, the new ones added asked for an answer; ORGANIZER the
/// account while anyone is invited, gone with the last one.
fn write_invitees(e: &mut Component, edit: &EventEdit) {
    if !edit.invitees_changed {
        return;
    }
    let wanted = invitees_of(edit);
    let organizer = participant_address(&edit.organizer);
    // (The organizer's own ATTENDEE, as some programs write it, stays while anyone is invited.)
    e.properties.retain(|p| {
        let address = participant_address(&p.value);
        !(p.name == "ATTENDEE"
            && !wanted.contains(&address)
            && (wanted.is_empty() || address != organizer))
    });
    if wanted.is_empty() {
        remove_property(e, "ORGANIZER");
        return;
    }
    if e.property("ORGANIZER").is_none() {
        e.properties.push(make_property(
            "ORGANIZER",
            &[],
            &format!("mailto:{}", participant_address(&edit.organizer)),
        ));
    }
    for address in &wanted {
        if attendee_in(e, std::slice::from_ref(address)).is_none() {
            e.properties.push(make_property(
                "ATTENDEE",
                &[
                    ("ROLE", "REQ-PARTICIPANT"),
                    ("PARTSTAT", "NEEDS-ACTION"),
                    ("RSVP", "TRUE"),
                ],
                &format!("mailto:{address}"),
            ));
        }
    }
}

fn write_rule(e: &mut Component, edit: &EventEdit) {
    if !edit.rule_changed {
        return;
    }
    let rule = if edit.rule.is_empty() {
        None
    } else {
        parse_recurrence(&edit.rule)
    };
    match rule {
        Some(rule) => set_property(e, "RRULE", &ical::format_rrule(&rule), Default::default()),
        None => remove_property(e, "RRULE"),
    }
}

/// The series' component and its calendar in `roots`: their indices.
fn master_of(roots: &[Component], uid: &str) -> Option<(usize, usize)> {
    for (ri, root) in roots.iter().enumerate() {
        if root.name != "VCALENDAR" {
            continue;
        }
        for (ci, c) in root.children.iter().enumerate() {
            if c.name == "VEVENT"
                && c.text("UID").trim() == uid
                && c.property("RECURRENCE-ID").is_none()
            {
                return Some((ri, ci));
            }
        }
    }
    None
}

fn same_instance(rid: &brulion_io::ical::Property, instance: &DateTimeValue) -> bool {
    parse_date_time(rid).is_some_and(|v| v.date == instance.date && v.time == instance.time)
}

/// A DATE / DATE-TIME value as RECURRENCE-ID and EXDATE write it ("20261120T090000" with its TZID).
pub fn format_date_time_value(v: &DateTimeValue) -> String {
    let Some(time) = v.time else {
        return format_date(v.date);
    };
    let mut text = format_local_date_time(v.date, time);
    if v.utc {
        text.push('Z');
    }
    text
}

/// Whether an EXDATE of `master` already names `instance`.
fn excluded(master: &Component, instance: &DateTimeValue) -> bool {
    for p in &master.properties {
        if p.name != "EXDATE" {
            continue;
        }
        for value in p.value.split(',') {
            let mut one = p.clone();
            one.value = value.trim().to_owned();
            if same_instance(&one, instance) {
                return true;
            }
        }
    }
    false
}

fn params_of(v: &DateTimeValue) -> Vec<(&'static str, String)> {
    let mut params = Vec::new();
    if v.time.is_none() {
        params.push(("VALUE", "DATE".to_owned()));
    } else if !v.utc && !v.tzid.is_empty() {
        params.push(("TZID", v.tzid.clone()));
    }
    params
}

fn property_of_instance(name: &str, instance: &DateTimeValue) -> brulion_io::ical::Property {
    let params = params_of(instance);
    let borrowed: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
    make_property(name, &borrowed, &format_date_time_value(instance))
}

/// A VCALENDAR with one new VEVENT.
pub fn new_event(uid: &str, edit: &EventEdit, context: &TodoContext) -> Vec<u8> {
    let mut cal = Component {
        name: "VCALENDAR".to_owned(),
        ..Component::default()
    };
    cal.properties.push(make_property("VERSION", &[], "2.0"));
    cal.properties
        .push(make_property("PRODID", &[], &context.prod_id));
    let mut e = Component {
        name: "VEVENT".to_owned(),
        ..Component::default()
    };
    e.properties
        .push(make_property("UID", &[], &escape_text(uid)));
    e.properties.push(make_property(
        "CREATED",
        &[],
        &ical::format_utc(&context.now),
    ));
    let mut used_zone = false;
    write_event_fields(&mut e, edit, context, &mut used_zone);
    write_rule(&mut e, edit);
    write_invitees(&mut e, edit);
    stamp(&mut e, context, false);
    cal.children.push(e);
    if used_zone {
        ensure_timezone(&mut cal, context);
    }
    serialize(&[cal])
}

fn parse(ics: &[u8]) -> Vec<Component> {
    let mut warnings: Vec<String> = Vec::new();
    ical::parse(ics, &mut warnings)
}

/// `ics` with the series (or single event) `uid` changed as `edit` says; empty when it has none.
pub fn patch_event(ics: &[u8], uid: &str, edit: &EventEdit, context: &TodoContext) -> Vec<u8> {
    let mut roots = parse(ics);
    let mut at = master_of(&roots, uid);
    if at.is_none() {
        // A single override without its series (an invitation to one meeting): that one.
        for (ri, root) in roots.iter().enumerate() {
            for (ci, c) in root.children.iter().enumerate() {
                if c.name == "VEVENT" && c.text("UID").trim() == uid {
                    at = Some((ri, ci));
                }
            }
        }
        if at.is_none() {
            return Vec::new();
        }
    }
    let Some((ri, ci)) = at else {
        return Vec::new();
    };
    let cal = &mut roots[ri];
    let mut used_zone = false;
    write_event_fields(&mut cal.children[ci], edit, context, &mut used_zone);
    write_rule(&mut cal.children[ci], edit);
    write_invitees(&mut cal.children[ci], edit);
    stamp(&mut cal.children[ci], context, true);
    if used_zone {
        ensure_timezone(cal, context);
    }
    serialize(&roots)
}

fn partstat_name(answer: Participation) -> &'static str {
    match answer {
        Participation::Accepted => "ACCEPTED",
        Participation::Declined => "DECLINED",
        Participation::Tentative => "TENTATIVE",
        Participation::NeedsAction | Participation::Delegated => "",
    }
}

/// `ics` with the answer `answer` (Accepted, Declined or Tentative) of the attendee whose address
/// is one of `addresses` (`participant_address()` form) to the event `uid`: its ATTENDEE's PARTSTAT
/// set in the series and in each override naming it, RSVP dropped, DTSTAMP now, SEQUENCE kept (an
/// attendee's change: RFC 5546 §2.1.4) — on a CalDAV server with scheduling (RFC 6638) that is the
/// reply the organizer gets. Empty when there is no such event or attendee, or `answer` is none.
pub fn answer_invitation(
    ics: &[u8],
    uid: &str,
    addresses: &[String],
    answer: Participation,
    context: &TodoContext,
) -> Vec<u8> {
    let partstat = partstat_name(answer);
    if partstat.is_empty() {
        return Vec::new();
    }
    let mut roots = parse(ics);
    let mut answered = false;
    for root in &mut roots {
        for c in &mut root.children {
            if c.name != "VEVENT" || c.text("UID").trim() != uid {
                continue;
            }
            let Some(me) = attendee_in(c, addresses) else {
                continue;
            };
            c.properties[me]
                .params
                .insert("PARTSTAT".to_owned(), partstat.to_owned());
            c.properties[me].params.remove("RSVP");
            stamp(c, context, false);
            answered = true;
        }
    }
    if answered {
        serialize(&roots)
    } else {
        Vec::new()
    }
}

/// The override of `instance` of the series `master` in `cal`: the one there, or a copy of the
/// series without its recurrence, with that RECURRENCE-ID, added. Its index among `cal`'s children.
fn occurrence_of(
    cal: &mut Component,
    master: &Component,
    uid: &str,
    instance: &DateTimeValue,
) -> usize {
    for (i, c) in cal.children.iter().enumerate() {
        if c.name != "VEVENT" || c.text("UID").trim() != uid {
            continue;
        }
        if c.property("RECURRENCE-ID")
            .is_some_and(|rid| same_instance(rid, instance))
        {
            return i;
        }
    }
    let mut copy = master.clone();
    remove_property(&mut copy, "RRULE");
    remove_property(&mut copy, "RDATE");
    remove_property(&mut copy, "EXDATE");
    copy.properties
        .push(property_of_instance("RECURRENCE-ID", instance));
    cal.children.push(copy);
    cal.children.len() - 1
}

/// `ics` with the answer to one occurrence of the series `uid` — the one that started at
/// `instance` —: its override (made from the series when there is none) with the attendee's
/// PARTSTAT set, RSVP dropped, DTSTAMP now; the series and the other occurrences as they were.
/// Empty as [`answer_invitation`]'s.
pub fn answer_occurrence(
    ics: &[u8],
    uid: &str,
    instance: &DateTimeValue,
    addresses: &[String],
    answer: Participation,
    context: &TodoContext,
) -> Vec<u8> {
    let partstat = partstat_name(answer);
    let mut roots = parse(ics);
    let Some((ri, mi)) = master_of(&roots, uid) else {
        return Vec::new();
    };
    if partstat.is_empty() {
        return Vec::new();
    }
    let master = roots[ri].children[mi].clone();
    // (no series: the event itself)
    if master.property("RRULE").is_none() && master.property("RDATE").is_none() {
        return answer_invitation(ics, uid, addresses, answer, context);
    }
    let cal = &mut roots[ri];
    let target = occurrence_of(cal, &master, uid, instance);
    let Some(me) = attendee_in(&cal.children[target], addresses) else {
        return Vec::new();
    };
    cal.children[target].properties[me]
        .params
        .insert("PARTSTAT".to_owned(), partstat.to_owned());
    cal.children[target].properties[me].params.remove("RSVP");
    stamp(&mut cal.children[target], context, false);
    serialize(&roots)
}

/// `ics` with one occurrence of the series `uid` (its original start `instance`) changed: its
/// override written (or changed); empty when the series is not there.
pub fn patch_occurrence(
    ics: &[u8],
    uid: &str,
    instance: &DateTimeValue,
    edit: &EventEdit,
    context: &TodoContext,
) -> Vec<u8> {
    let mut roots = parse(ics);
    let Some((ri, mi)) = master_of(&roots, uid) else {
        return Vec::new();
    };
    let master = roots[ri].children[mi].clone();
    let cal = &mut roots[ri];
    let target = occurrence_of(cal, &master, uid, instance);
    let mut one = edit.clone();
    one.rule_changed = false;
    let mut used_zone = false;
    write_event_fields(&mut cal.children[target], &one, context, &mut used_zone);
    stamp(&mut cal.children[target], context, true);
    if used_zone {
        ensure_timezone(cal, context);
    }
    serialize(&roots)
}

/// `ics` without one occurrence of the series `uid`: an EXDATE on the series, its override (if any)
/// removed; empty when the series is not there.
pub fn exclude_occurrence(
    ics: &[u8],
    uid: &str,
    instance: &DateTimeValue,
    context: &TodoContext,
) -> Vec<u8> {
    let mut roots = parse(ics);
    let Some((ri, mi)) = master_of(&roots, uid) else {
        return Vec::new();
    };
    let cal = &mut roots[ri];
    // (left out once: the same text again)
    if !excluded(&cal.children[mi], instance) {
        cal.children[mi]
            .properties
            .push(property_of_instance("EXDATE", instance));
    }
    stamp(&mut cal.children[mi], context, true);
    cal.children.retain(|c| {
        if c.name != "VEVENT" || c.text("UID").trim() != uid {
            return true;
        }
        !c.property("RECURRENCE-ID")
            .is_some_and(|rid| same_instance(rid, instance))
    });
    serialize(&roots)
}

/// `master`'s properties with its EXDATEs, one value each, renamed.
fn renamed_exdates(
    master: &Component,
    rename: &dyn Fn(&DateTimeValue) -> DateSpec,
    context: &TodoContext,
    used_zone: &mut bool,
) -> Vec<brulion_io::ical::Property> {
    let mut out = Vec::new();
    for p in &master.properties {
        if p.name != "EXDATE" {
            out.push(p.clone());
            continue;
        }
        for value in p.value.split(',') {
            let mut one = p.clone();
            one.value = value.trim().to_owned();
            if let Some(v) = parse_date_time(&one) {
                out.push(date_property(
                    "EXDATE",
                    &rename(&v),
                    context.zone.as_ref(),
                    used_zone,
                ));
            }
        }
    }
    out
}

/// `ics` with the left-out occurrences (EXDATE) and the exceptions (RECURRENCE-ID) of the series
/// `uid` named anew: `rename` gives each one's new start on the device's clock, written the way
/// DTSTART is. A series whose start moved keeps them naming its occurrences. `ics` as it was when
/// the series is not there.
pub fn rename_instances(
    ics: &[u8],
    uid: &str,
    rename: &dyn Fn(&DateTimeValue) -> DateSpec,
    context: &TodoContext,
) -> Vec<u8> {
    let mut roots = parse(ics);
    let Some((ri, mi)) = master_of(&roots, uid) else {
        return ics.to_vec();
    };
    let mut used_zone = false;
    let cal = &mut roots[ri];
    cal.children[mi].properties =
        renamed_exdates(&cal.children[mi], rename, context, &mut used_zone);
    for c in &mut cal.children {
        let of_series = c.name == "VEVENT" && c.text("UID").trim() == uid;
        let value = if of_series {
            c.property("RECURRENCE-ID").and_then(parse_date_time)
        } else {
            None
        };
        if let Some(v) = value {
            set_date(
                c,
                "RECURRENCE-ID",
                &rename(&v),
                context.zone.as_ref(),
                &mut used_zone,
            );
        }
    }
    if used_zone {
        ensure_timezone(cal, context);
    }
    serialize(&roots)
}
