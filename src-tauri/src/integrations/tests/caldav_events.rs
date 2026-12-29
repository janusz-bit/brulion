//! Tests for CalDAV event querying, occurrence expansion, intent builders, and DST alarms.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use brulion_caldav::eventchange::{
    EventIntent, EventMoment, EventPatch, EventTimes, IntentKind, instance_text,
};
use brulion_caldav::events::Participation;
use brulion_caldav::files::StdFiles;
use brulion_caldav::store::{
    CalendarEntry, CalendarSettings, CalendarState, CalendarStore, EventChangeKind, Subscription,
};
use brulion_dates::UiLocale;
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use crate::paths::{PersistedCalDavAccount, PersistedCalDavConfig};

use super::super::caldav::sync_store_settings_from_config;
use super::super::caldav_events::{
    apply_caldav_event_intent_in_store, build_create_intent, build_delete_intent,
    build_rsvp_intent, build_update_intent, collect_caldav_event_alarms,
    list_caldav_events_from_store, parse_hm_time, parse_ymd_date, participation_to_str,
    resolve_target_calendar,
};
use super::super::config::merge_caldav_config;
use super::super::dto::{
    CalDavCreateEventArgs, CalDavDeleteEventArgs, CalDavRsvpEventArgs, CalDavUpdateEventArgs,
    SaveCalDavAccountArgs, SaveCalDavConfigArgs,
};
use super::{
    POLISH, account, create_args, day, event_entry, now_utc, settings_of, temp_store, ts,
    update_args, warsaw, zoned,
};

#[test]
fn caldav_local_ics_store_parses_and_expands_date_range() {
    let dir = tempfile::tempdir().unwrap();
    let store_dir = dir.path().join("calendars").join("vault-1");
    let folder = store_dir.to_string_lossy().into_owned();
    let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));

    let settings = CalendarSettings {
        accounts: Vec::new(),
        calendars: Vec::new(),
        subscriptions: vec![Subscription {
            id: "s-work".to_owned(),
            url: "https://example.org/work.ics".to_owned(),
            name: "Work Feed".to_owned(),
            visible: true,
            ..Subscription::default()
        }],
    };
    assert!(store.save_settings(&settings));

    let ics: &[u8] = b"BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Brulion//Test//EN\r\n\
X-WR-CALNAME:Work Feed\r\n\
BEGIN:VEVENT\r\n\
UID:evt-standup@example.org\r\n\
DTSTART:20261207T093000Z\r\n\
DTEND:20261207T100000Z\r\n\
RRULE:FREQ=DAILY;COUNT=3\r\n\
SUMMARY:Daily Standup\r\n\
LOCATION:Room 2\r\n\
DESCRIPTION:Sync team priorities\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:evt-holiday@example.org\r\n\
DTSTART;VALUE=DATE:20261210\r\n\
DTEND;VALUE=DATE:20261211\r\n\
SUMMARY:Company Holiday\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:evt-outside@example.org\r\n\
DTSTART;VALUE=DATE:20261225\r\n\
DTEND;VALUE=DATE:20261226\r\n\
SUMMARY:Outside Range\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    assert!(store.save_feed(
        "s-work",
        Some(ics),
        &brulion_caldav::store::FeedMeta {
            events: 3,
            ..Default::default()
        }
    ));

    let listed =
        list_caldav_events_from_store(&store_dir, "2026-12-07", "2026-12-12", &TimeZone::UTC)
            .unwrap();

    // 3 standup occurrences (Dec 7, 8, 9) + 1 all-day holiday (Dec 10); Dec 25 excluded.
    assert_eq!(listed.events.len(), 4);
    assert_eq!(listed.events[0].date, "2026-12-07");
    assert_eq!(listed.events[0].title, "Daily Standup");
    assert_eq!(listed.events[0].start_time.as_deref(), Some("09:30"));
    assert_eq!(listed.events[0].end_time.as_deref(), Some("10:00"));
    assert!(!listed.events[0].all_day);
    assert_eq!(listed.events[0].calendar_name, "Work Feed");
    assert_eq!(listed.events[0].location, "Room 2");
    assert_eq!(listed.events[0].description, "Sync team priorities");

    assert_eq!(listed.events[3].date, "2026-12-10");
    assert_eq!(listed.events[3].title, "Company Holiday");
    assert!(listed.events[3].all_day);
    assert_eq!(listed.events[3].start_time, None);
    assert!(listed.events[3].read_only);
    assert_eq!(listed.calendars.len(), 1);
    assert!(listed.calendars[0].read_only);
}

#[test]
fn caldav_event_crud_rsvp_multi_account_and_valarm_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let store_dir = dir.path().join("calendars").join("vault-multi");
    let folder = store_dir.to_string_lossy().into_owned();
    let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));

    let existing = PersistedCalDavConfig {
        enabled: true,
        server_url: "https://personal.example.org".to_owned(),
        username: "jan@personal.example.org".to_owned(),
        password: "primary-secret-password".to_owned(),
        email_addresses: vec!["jan@personal.example.org".to_owned()],
        calendar_url: "https://personal.example.org/cal/jan/home/".to_owned(),
        task_list_url: "https://personal.example.org/cal/jan/tasks/".to_owned(),
        ics_feed_urls: Vec::new(),
        sync_tasks_bidirectional: true,
        alarms_enabled: true,
        extra_accounts: vec![PersistedCalDavAccount {
            id: "work".to_owned(),
            label: "Work".to_owned(),
            enabled: true,
            server_url: "https://work.example.org".to_owned(),
            username: "jan@work.example.org".to_owned(),
            password: "work-secret-password".to_owned(),
            email_addresses: vec!["jan@work.example.org".to_owned()],
            calendar_url: "https://work.example.org/cal/jan/work/".to_owned(),
            calendar_name: "Work Calendar".to_owned(),
            task_list_url: String::new(),
            sync_tasks_bidirectional: false,
            alarms_enabled: true,
        }],
        last_synced_at: String::new(),
    };

    // Password preservation on multi-account merge & Debug redaction.
    let merged = merge_caldav_config(
        &existing,
        SaveCalDavConfigArgs {
            enabled: true,
            server_url: existing.server_url.clone(),
            username: existing.username.clone(),
            calendar_url: existing.calendar_url.clone(),
            task_list_url: existing.task_list_url.clone(),
            sync_tasks_bidirectional: true,
            extra_accounts: Some(vec![SaveCalDavAccountArgs {
                id: "work".to_owned(),
                label: "Work".to_owned(),
                enabled: true,
                server_url: "https://work.example.org".to_owned(),
                username: "jan@work.example.org".to_owned(),
                password: None,
                clear_password: false,
                email_addresses: vec!["jan@work.example.org".to_owned()],
                calendar_url: "https://work.example.org/cal/jan/work/".to_owned(),
                calendar_name: "Work Calendar".to_owned(),
                task_list_url: String::new(),
                sync_tasks_bidirectional: false,
                alarms_enabled: true,
            }]),
            ..SaveCalDavConfigArgs::default()
        },
    );
    assert_eq!(merged.password, "primary-secret-password");
    assert_eq!(merged.extra_accounts.len(), 1);
    assert_eq!(merged.extra_accounts[0].password, "work-secret-password");
    let debug = format!("{merged:?}");
    assert!(!debug.contains("work-secret-password"));
    assert!(!debug.contains("primary-secret-password"));

    let cal_ids = sync_store_settings_from_config(&mut store, &merged).unwrap();
    assert_eq!(cal_ids, vec!["c-events", "c-events-work"]);

    let now = ZonedDateTime::new(
        Timestamp::from_millisecond(1_796_630_400_000).unwrap(),
        TimeZone::UTC,
    );

    // 1. Create recurring event with VALARM (15 min before) and invitee in secondary account.
    let create_intent = build_create_intent(&CalDavCreateEventArgs {
        calendar_id: "c-events-work".to_owned(),
        title: "Sprint Planning".to_owned(),
        date: "2026-12-09".to_owned(),
        end_date: None,
        all_day: false,
        start_time: Some("10:00".to_owned()),
        end_time: Some("11:00".to_owned()),
        location: "Room B".to_owned(),
        description: "Review sprint backlog".to_owned(),
        recurrence_rule: "every day".to_owned(),
        reminder_minutes: Some(15),
        invitees: vec!["ala@work.example.org".to_owned()],
    })
    .unwrap();
    let (cal_id, uid) =
        apply_caldav_event_intent_in_store(&mut store, create_intent, &TimeZone::UTC, now.clone())
            .unwrap();
    assert_eq!(cal_id, "c-events-work");

    let listed =
        list_caldav_events_from_store(&store_dir, "2026-12-09", "2026-12-11", &TimeZone::UTC)
            .unwrap();
    assert_eq!(listed.calendars.len(), 2);
    assert_eq!(listed.events.len(), 3);
    let first = &listed.events[0];
    assert_eq!(first.uid, uid);
    assert_eq!(first.calendar_id, "c-events-work");
    assert!(!first.read_only);
    assert!(first.recurring);
    assert_eq!(first.reminder_minutes, Some(15));
    assert_eq!(
        first.organizer.as_ref().map(|o| o.address.as_str()),
        Some("jan@work.example.org")
    );
    assert_eq!(first.attendees.len(), 1);
    assert_eq!(first.attendees[0].address, "ala@work.example.org");

    // 2. VALARM alarms are extracted cleanly as ScheduledNotifications.
    let from_zoned = jiff::civil::date(2026, 12, 9)
        .at(9, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap();
    let to_zoned = jiff::civil::date(2026, 12, 9)
        .at(12, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap();
    let alarms = collect_caldav_event_alarms(
        &store_dir,
        &from_zoned,
        &to_zoned,
        &TimeZone::UTC,
        UiLocale::English,
    );
    assert_eq!(alarms.len(), 1);
    assert_eq!(alarms[0].title, "Sprint Planning");
    assert_eq!(alarms[0].path, "calendar:2026-12-09");
    assert_eq!(alarms[0].at.time().hour(), 9);
    assert_eq!(alarms[0].at.time().minute(), 45);

    // 3. Edit single occurrence (Dec 10) without mutating Dec 9 or Dec 11.
    let dec10_inst = listed.events[1].instance.clone().expect("occurrence key");
    let update_intent = build_update_intent(&CalDavUpdateEventArgs {
        calendar_id: "c-events-work".to_owned(),
        uid: uid.clone(),
        instance: Some(dec10_inst),
        title: Some("Sprint Planning (Moved)".to_owned()),
        date: None,
        end_date: None,
        all_day: None,
        start_time: Some("14:00".to_owned()),
        end_time: Some("15:00".to_owned()),
        location: None,
        description: None,
        recurrence_rule: None,
        reminder_minutes: None,
        invitees: None,
    })
    .unwrap();
    apply_caldav_event_intent_in_store(&mut store, update_intent, &TimeZone::UTC, now.clone())
        .unwrap();

    let after_edit =
        list_caldav_events_from_store(&store_dir, "2026-12-09", "2026-12-11", &TimeZone::UTC)
            .unwrap();
    assert_eq!(after_edit.events[0].title, "Sprint Planning");
    assert_eq!(after_edit.events[1].title, "Sprint Planning (Moved)");
    assert_eq!(after_edit.events[1].start_time.as_deref(), Some("14:00"));
    assert_eq!(after_edit.events[2].title, "Sprint Planning");

    // 4. Delete single occurrence (Dec 11 via EXDATE).
    let dec11_inst = after_edit.events[2]
        .instance
        .clone()
        .expect("occurrence key");
    let delete_one = build_delete_intent(&CalDavDeleteEventArgs {
        calendar_id: "c-events-work".to_owned(),
        uid: uid.clone(),
        instance: Some(dec11_inst),
    })
    .unwrap();
    apply_caldav_event_intent_in_store(&mut store, delete_one, &TimeZone::UTC, now.clone())
        .unwrap();
    let after_exdate =
        list_caldav_events_from_store(&store_dir, "2026-12-09", "2026-12-11", &TimeZone::UTC)
            .unwrap();
    assert_eq!(after_exdate.events.len(), 2);

    // 5. RSVP to an incoming invitation in the primary calendar.
    let mut primary_state = store.state("c-events");
    let invite_ics = b"BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Test//EN\r\n\
BEGIN:VEVENT\r\n\
UID:invite-1@boss.example.org\r\n\
DTSTART:20261209T150000Z\r\n\
DTEND:20261209T160000Z\r\n\
SUMMARY:Design Review\r\n\
ORGANIZER;CN=Boss:mailto:boss@example.org\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;CN=Jan:mailto:jan@personal.example.org\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    primary_state.resources.insert(
        "/cal/jan/home/invite-1.ics".to_owned(),
        brulion_caldav::store::Resource {
            etag: "\"e1\"".to_owned(),
            uid: "invite-1@boss.example.org".to_owned(),
            kind: "VEVENT".to_owned(),
            data: invite_ics.to_vec(),
        },
    );
    assert!(store.save_state("c-events", &primary_state));

    let rsvp_intent = build_rsvp_intent(&CalDavRsvpEventArgs {
        calendar_id: "c-events".to_owned(),
        uid: "invite-1@boss.example.org".to_owned(),
        instance: None,
        status: "accepted".to_owned(),
    })
    .unwrap();
    apply_caldav_event_intent_in_store(&mut store, rsvp_intent, &TimeZone::UTC, now).unwrap();

    let after_rsvp =
        list_caldav_events_from_store(&store_dir, "2026-12-09", "2026-12-09", &TimeZone::UTC)
            .unwrap();
    let invite_ev = after_rsvp
        .events
        .iter()
        .find(|e| e.uid == "invite-1@boss.example.org")
        .expect("invite event");
    assert_eq!(invite_ev.my_status.as_deref(), Some("accepted"));
    assert!(!invite_ev.is_organizer);
}

// ---------------------------------------------------------------------------------------
// resolve_target_calendar
// ---------------------------------------------------------------------------------------

#[test]
fn resolve_target_calendar_falls_back_to_first_writable_event_calendar() {
    let read_only = CalendarEntry {
        read_only: true,
        ..event_entry("c-ro", "a-primary")
    };
    let hidden_tasks = CalendarEntry {
        components: vec!["VTODO".to_owned()],
        show_events: false,
        ..event_entry("c-tasks", "a-primary")
    };
    let settings = settings_of(
        vec![
            read_only,
            hidden_tasks,
            event_entry("c-events", "a-primary"),
            event_entry("c-later", "a-primary"),
        ],
        Vec::new(),
    );
    assert_eq!(
        resolve_target_calendar(&settings, "").unwrap().id,
        "c-events"
    );
    assert_eq!(
        resolve_target_calendar(&settings, "  \t ").unwrap().id,
        "c-events"
    );
}

#[test]
fn resolve_target_calendar_fallback_skips_task_only_calendars_that_show_events() {
    // `showEvents` defaults to true when a store's settings leave it out, so a task list
    // can carry `show_events: true` while holding VTODOs only.
    let task_only = CalendarEntry {
        components: vec!["VTODO".to_owned()],
        ..event_entry("c-tasks", "a-primary")
    };
    let with_events = CalendarEntry {
        components: vec!["VEVENT".to_owned(), "VTODO".to_owned()],
        ..event_entry("c-events", "a-primary")
    };
    let settings = settings_of(vec![task_only, with_events], Vec::new());
    assert_eq!(
        resolve_target_calendar(&settings, "").unwrap().id,
        "c-events"
    );
}

#[test]
fn resolve_target_calendar_explicit_id_wins_and_unknown_ids_fail() {
    let settings = CalendarSettings {
        subscriptions: vec![Subscription {
            id: "s-święta".to_owned(),
            url: "https://example.org/święta.ics".to_owned(),
            ..Subscription::default()
        }],
        ..settings_of(
            vec![
                event_entry("c-first", "a-primary"),
                event_entry("c-drugi-łąka", "a-primary"),
            ],
            Vec::new(),
        )
    };
    assert_eq!(
        resolve_target_calendar(&settings, "c-drugi-łąka")
            .unwrap()
            .id,
        "c-drugi-łąka"
    );
    assert_eq!(
        resolve_target_calendar(&settings, "  c-drugi-łąka \n")
            .unwrap()
            .id,
        "c-drugi-łąka"
    );
    assert_eq!(
        resolve_target_calendar(&settings, "c-nieznany").unwrap_err(),
        "CalDAV calendar 'c-nieznany' not found"
    );
    // A subscription is no CalDAV calendar: it cannot be written to.
    assert_eq!(
        resolve_target_calendar(&settings, "s-święta").unwrap_err(),
        "CalDAV calendar 's-święta' not found"
    );
}

#[test]
fn resolve_target_calendar_without_writable_event_calendar_is_an_error() {
    let settings = settings_of(
        vec![
            CalendarEntry {
                read_only: true,
                ..event_entry("c-ro", "a-primary")
            },
            CalendarEntry {
                show_events: false,
                ..event_entry("c-hidden", "a-primary")
            },
        ],
        Vec::new(),
    );
    assert_eq!(
        resolve_target_calendar(&settings, "").unwrap_err(),
        "No writable CalDAV calendar is configured"
    );
    assert_eq!(
        resolve_target_calendar(&settings_of(Vec::new(), Vec::new()), "").unwrap_err(),
        "No writable CalDAV calendar is configured"
    );
}

// ---------------------------------------------------------------------------------------
// apply_caldav_event_intent_in_store
// ---------------------------------------------------------------------------------------

#[test]
fn apply_intent_refuses_explicit_read_only_and_task_only_calendars_without_queueing() {
    let settings = settings_of(
        vec![
            CalendarEntry {
                read_only: true,
                ..event_entry("c-ro", "a-primary")
            },
            CalendarEntry {
                components: vec!["VTODO".to_owned()],
                ..event_entry("c-tasks", "a-primary")
            },
            CalendarEntry {
                show_events: false,
                ..event_entry("c-hidden", "a-primary")
            },
        ],
        vec![account("a-primary", &["jan@example.org"])],
    );
    let (_dir, _store_dir, mut store) = temp_store(&settings);
    for (id, reason) in [
        (
            "c-ro",
            "The server does not let this account change the calendar",
        ),
        ("c-tasks", "The calendar holds tasks only"),
        ("c-hidden", "The calendar's events are not shown"),
    ] {
        let mut args = create_args("2026-05-04", POLISH);
        args.calendar_id = id.to_owned();
        let intent = build_create_intent(&args).unwrap();
        let err = apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc())
            .unwrap_err();
        assert_eq!(err, reason, "calendar {id}");
        assert_eq!(store.state(id), CalendarState::default(), "calendar {id}");
    }
}

#[test]
fn apply_intent_generates_unique_uids_and_queues_creates_in_the_outbox() {
    let settings = settings_of(
        vec![event_entry("c-events", "a-primary")],
        vec![account("a-primary", &["jan@example.org"])],
    );
    let (_dir, store_dir, mut store) = temp_store(&settings);

    let mut uids = HashSet::new();
    for n in 0..3 {
        let intent = EventIntent {
            kind: IntentKind::Create,
            calendar_id: String::new(),
            uid: "   ".to_owned(),
            patch: EventPatch {
                title: Some(format!("{POLISH} #{n}")),
                times: EventTimes {
                    start: Some(day(2026, 5, 4 + n, Some((10, 0)))),
                    ..EventTimes::default()
                },
                ..EventPatch::default()
            },
            ..EventIntent::default()
        };
        let (cal, uid) =
            apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc()).unwrap();
        assert_eq!(cal, "c-events");
        let suffix = uid.strip_prefix("brulion-event-").expect("uid prefix");
        assert_eq!(suffix.len(), 16, "{uid}");
        assert!(suffix.chars().all(|c| c.is_ascii_alphanumeric()), "{uid}");
        assert!(uids.insert(uid), "UIDs must be unique");
    }

    let state = store.state("c-events");
    assert_eq!(state.outbox.len(), 3);
    for change in &state.outbox {
        assert_eq!(change.kind, EventChangeKind::Create);
        assert!(uids.contains(&change.uid));
        assert!(
            change.path.starts_with("/cal/jan/c-events/") && change.path.ends_with(".ics"),
            "{}",
            change.path
        );
        assert_eq!(state.resources[&change.path].uid, change.uid);
        assert_eq!(state.resources[&change.path].kind, "VEVENT");
    }

    let listed =
        list_caldav_events_from_store(&store_dir, "2026-05-04", "2026-05-06", &warsaw()).unwrap();
    let titles: Vec<&str> = listed.events.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(
        titles,
        vec![
            format!("{POLISH} #0"),
            format!("{POLISH} #1"),
            format!("{POLISH} #2")
        ]
    );
}

#[test]
fn apply_intent_keeps_the_uid_and_polish_fields_of_a_built_create_intent() {
    let settings = settings_of(
        vec![event_entry("c-events", "a-primary")],
        vec![account("a-primary", &["jan@example.org"])],
    );
    let (_dir, store_dir, mut store) = temp_store(&settings);
    let mut args = create_args("2026-06-15", "Spotkanie w Łodzi — żółć");
    args.start_time = Some("17:45".to_owned());
    args.location = "Łódź, ul. Piotrkowska 1".to_owned();
    args.description = "Omówić źródła błędów: ąćęłńóśźż".to_owned();
    let intent = build_create_intent(&args).unwrap();
    let built_uid = intent.uid.clone();
    let (cal, uid) =
        apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc()).unwrap();
    assert_eq!(cal, "c-events");
    assert_eq!(uid, built_uid);

    let listed =
        list_caldav_events_from_store(&store_dir, "2026-06-15", "2026-06-15", &warsaw()).unwrap();
    assert_eq!(listed.events.len(), 1);
    let ev = &listed.events[0];
    assert_eq!(ev.uid, uid);
    assert_eq!(ev.title, "Spotkanie w Łodzi — żółć");
    assert_eq!(ev.location, "Łódź, ul. Piotrkowska 1");
    assert_eq!(ev.description, "Omówić źródła błędów: ąćęłńóśźż");
    assert_eq!(ev.start_time.as_deref(), Some("17:45"));
    // No end given: a timed event lasts an hour.
    assert_eq!(ev.end_time.as_deref(), Some("18:45"));
    assert!(!ev.all_day);
    assert_eq!(ev.reminder_minutes, None);
    assert!(ev.organizer.is_none());
}

#[test]
fn apply_intent_fills_default_addresses_from_the_calendars_account() {
    let settings = settings_of(
        vec![
            event_entry("c-events", "a-primary"),
            event_entry("c-bare", "a-bare"),
        ],
        vec![
            account("a-primary", &["jan.kowalski@example.org"]),
            account("a-bare", &[]),
        ],
    );
    let (_dir, store_dir, mut store) = temp_store(&settings);

    let mut args = create_args("2026-07-01", "Narada zespołu");
    args.start_time = Some("08:00".to_owned());
    args.invitees = vec![
        " zofia@example.org ".to_owned(),
        "   ".to_owned(),
        "mailto:łukasz@example.org".to_owned(),
    ];
    let intent = build_create_intent(&args).unwrap();
    assert!(intent.addresses.is_empty());
    apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc()).unwrap();
    let listed =
        list_caldav_events_from_store(&store_dir, "2026-07-01", "2026-07-01", &warsaw()).unwrap();
    let ev = &listed.events[0];
    assert_eq!(
        ev.organizer.as_ref().map(|o| o.address.as_str()),
        Some("jan.kowalski@example.org")
    );
    assert!(ev.is_organizer);
    let attendees: Vec<&str> = ev.attendees.iter().map(|a| a.address.as_str()).collect();
    assert_eq!(attendees, vec!["zofia@example.org", "łukasz@example.org"]);

    // Explicit addresses are not replaced by the account's.
    let mut args = create_args("2026-07-02", "Inny organizator");
    args.invitees = vec!["zofia@example.org".to_owned()];
    let mut intent = build_create_intent(&args).unwrap();
    intent.addresses = vec!["sekretariat@example.org".to_owned()];
    apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc()).unwrap();
    let listed =
        list_caldav_events_from_store(&store_dir, "2026-07-02", "2026-07-02", &warsaw()).unwrap();
    assert_eq!(
        listed.events[0]
            .organizer
            .as_ref()
            .map(|o| o.address.as_str()),
        Some("sekretariat@example.org")
    );

    // An account without addresses cannot organize invitations.
    let mut args = create_args("2026-07-03", "Bez adresu");
    args.calendar_id = "c-bare".to_owned();
    args.invitees = vec!["zofia@example.org".to_owned()];
    let intent = build_create_intent(&args).unwrap();
    assert_eq!(
        apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc()).unwrap_err(),
        "The account names no address to invite people with"
    );
    assert!(store.state("c-bare").outbox.is_empty());
}

#[test]
fn apply_intent_handles_change_and_delete_of_known_and_unknown_events() {
    let settings = settings_of(
        vec![event_entry("c-events", "a-primary")],
        vec![account("a-primary", &["jan@example.org"])],
    );
    let (_dir, store_dir, mut store) = temp_store(&settings);

    let unknown = build_update_intent(&update_args("brak-takiego")).unwrap();
    assert_eq!(
        apply_caldav_event_intent_in_store(&mut store, unknown, &warsaw(), now_utc()).unwrap_err(),
        "No event of that UID in the calendar"
    );

    let mut args = create_args("2026-08-10", "Wizyta u lekarza");
    args.start_time = Some("11:00".to_owned());
    let (_, uid) = apply_caldav_event_intent_in_store(
        &mut store,
        build_create_intent(&args).unwrap(),
        &warsaw(),
        now_utc(),
    )
    .unwrap();

    let mut change = update_args(&format!("  {uid}  "));
    change.title = Some("Wizyta u lekarza — przełożona".to_owned());
    change.start_time = Some("13:30".to_owned());
    change.end_time = Some("14:15".to_owned());
    change.location = Some("Przychodnia „Zdrój”".to_owned());
    apply_caldav_event_intent_in_store(
        &mut store,
        build_update_intent(&change).unwrap(),
        &warsaw(),
        now_utc(),
    )
    .unwrap();
    let state = store.state("c-events");
    // A change of a create never sent replaces it in the outbox: still one create.
    assert_eq!(state.outbox.len(), 1);
    assert_eq!(state.outbox[0].kind, EventChangeKind::Create);
    let listed =
        list_caldav_events_from_store(&store_dir, "2026-08-10", "2026-08-10", &warsaw()).unwrap();
    assert_eq!(listed.events[0].title, "Wizyta u lekarza — przełożona");
    assert_eq!(listed.events[0].start_time.as_deref(), Some("13:30"));
    assert_eq!(listed.events[0].end_time.as_deref(), Some("14:15"));
    assert_eq!(listed.events[0].location, "Przychodnia „Zdrój”");

    let delete = build_delete_intent(&CalDavDeleteEventArgs {
        calendar_id: " c-events ".to_owned(),
        uid: uid.clone(),
        instance: None,
    })
    .unwrap();
    apply_caldav_event_intent_in_store(&mut store, delete, &warsaw(), now_utc()).unwrap();
    // Deleting an event never sent drops both changes.
    let state = store.state("c-events");
    assert!(state.outbox.is_empty());
    assert!(state.resources.is_empty());
    let listed =
        list_caldav_events_from_store(&store_dir, "2026-08-10", "2026-08-10", &warsaw()).unwrap();
    assert!(listed.events.is_empty());
}

#[test]
fn apply_intent_deletes_a_synced_event_with_an_if_match_delete() {
    let settings = settings_of(
        vec![event_entry("c-events", "a-primary")],
        vec![account("a-primary", &["jan@example.org"])],
    );
    let (_dir, _store_dir, mut store) = temp_store(&settings);
    let mut state = store.state("c-events");
    state.resources.insert(
        "/cal/jan/c-events/imieniny.ics".to_owned(),
        brulion_caldav::store::Resource {
            etag: "\"etag-ż\"".to_owned(),
            uid: "imieniny@example.org".to_owned(),
            kind: "VEVENT".to_owned(),
            data: "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//T//EN\r\nBEGIN:VEVENT\r\n\
UID:imieniny@example.org\r\nDTSTART;VALUE=DATE:20260919\r\nSUMMARY:Imieniny Grażyny\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n"
                .as_bytes()
                .to_vec(),
        },
    );
    assert!(store.save_state("c-events", &state));

    let delete = build_delete_intent(&CalDavDeleteEventArgs {
        calendar_id: String::new(),
        uid: "imieniny@example.org".to_owned(),
        instance: None,
    })
    .unwrap();
    let (cal, uid) =
        apply_caldav_event_intent_in_store(&mut store, delete, &warsaw(), now_utc()).unwrap();
    assert_eq!(
        (cal.as_str(), uid.as_str()),
        ("c-events", "imieniny@example.org")
    );
    let state = store.state("c-events");
    assert_eq!(state.outbox.len(), 1);
    assert_eq!(state.outbox[0].kind, EventChangeKind::Delete);
    assert_eq!(state.outbox[0].path, "/cal/jan/c-events/imieniny.ics");
    assert_eq!(state.outbox[0].if_match, "\"etag-ż\"");
    assert!(state.resources.is_empty());
}

// ---------------------------------------------------------------------------------------
// Intent builders and their parsers
// ---------------------------------------------------------------------------------------

#[test]
fn build_create_intent_defaults_to_nine_oclock_and_keeps_polish_text() {
    for start in [None, Some(String::new()), Some("   ".to_owned())] {
        let mut args = create_args(" 2026-03-29 ", POLISH);
        args.start_time = start.clone();
        args.calendar_id = "  c-events  ".to_owned();
        let intent = build_create_intent(&args).unwrap();
        assert_eq!(intent.kind, IntentKind::Create, "{start:?}");
        assert_eq!(intent.calendar_id, "c-events");
        assert_eq!(intent.patch.title.as_deref(), Some(POLISH));
        assert_eq!(
            intent.patch.times,
            EventTimes {
                start: Some(day(2026, 3, 29, Some((9, 0)))),
                end: None,
                all_day: Some(false),
            },
            "{start:?}"
        );
        assert_eq!(intent.patch.location, None);
        assert_eq!(intent.patch.description, None);
        assert_eq!(intent.patch.rule, None);
        assert_eq!(intent.patch.invitees, None);
        assert_eq!(intent.patch.reminder_minutes, None);
        assert!(intent.uid.starts_with("brulion-event-"));
    }
    let a = build_create_intent(&create_args("2026-03-29", "a")).unwrap();
    let b = build_create_intent(&create_args("2026-03-29", "a")).unwrap();
    assert_ne!(a.uid, b.uid);
}

#[test]
fn build_create_intent_explicit_times_end_and_rules() {
    let mut args = create_args("2026-10-24", "Wyjazd w Bieszczady");
    args.start_time = Some(" 7:05 ".to_owned());
    args.end_date = Some("2026-10-25".to_owned());
    args.end_time = Some("23:59".to_owned());
    args.location = "  Ustrzyki Górne  ".to_owned();
    args.description = "Zabrać śpiwór".to_owned();
    args.recurrence_rule = "co tydzień".to_owned();
    args.reminder_minutes = Some(-1);
    let intent = build_create_intent(&args).unwrap();
    assert_eq!(
        intent.patch.times,
        EventTimes {
            start: Some(day(2026, 10, 24, Some((7, 5)))),
            end: Some(day(2026, 10, 25, Some((23, 59)))),
            all_day: Some(false),
        }
    );
    // Kept as typed (not trimmed) once not blank.
    assert_eq!(intent.patch.location.as_deref(), Some("  Ustrzyki Górne  "));
    assert_eq!(intent.patch.description.as_deref(), Some("Zabrać śpiwór"));
    assert_eq!(intent.patch.rule.as_deref(), Some("co tydzień"));
    assert_eq!(intent.patch.reminder_minutes, Some(-1));

    // An end time alone is a time on the start's day; an end day alone has no time.
    let mut args = create_args("2026-10-24", "x");
    args.end_time = Some("10:30".to_owned());
    assert_eq!(
        build_create_intent(&args).unwrap().patch.times.end,
        Some(EventMoment::Time(Time::new(10, 30, 0, 0).unwrap()))
    );
    let mut args = create_args("2026-10-24", "x");
    args.end_date = Some("2026-10-26".to_owned());
    assert_eq!(
        build_create_intent(&args).unwrap().patch.times.end,
        Some(day(2026, 10, 26, None))
    );
}

#[test]
fn build_create_intent_all_day_drops_times() {
    let mut args = create_args("2026-11-01", "Wszystkich Świętych");
    args.all_day = true;
    args.start_time = Some("10:00".to_owned());
    args.end_time = Some("11:00".to_owned());
    args.end_date = Some("2026-11-02".to_owned());
    let intent = build_create_intent(&args).unwrap();
    assert_eq!(
        intent.patch.times,
        EventTimes {
            start: Some(day(2026, 11, 1, None)),
            end: Some(day(2026, 11, 2, None)),
            all_day: Some(true),
        }
    );
    // Blank (white-space) location and description are left out.
    let mut blank = create_args("2026-11-01", "x");
    blank.location = " \t ".to_owned();
    blank.description = "\n".to_owned();
    blank.recurrence_rule = "  ".to_owned();
    let patch = build_create_intent(&blank).unwrap().patch;
    assert_eq!(
        (patch.location, patch.description, patch.rule),
        (None, None, None)
    );
    // Times are not even parsed for an all-day event.
    let mut args = create_args("2026-11-01", "x");
    args.all_day = true;
    args.start_time = Some("nie-godzina".to_owned());
    args.end_time = Some("99:99".to_owned());
    assert!(build_create_intent(&args).is_ok());
}

#[test]
fn build_create_intent_rejects_malformed_dates_and_times_cleanly() {
    for bad_date in [
        "",
        "   ",
        "2026/03/29",
        "29-03-2026x",
        "2026-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-04-31",
        "2026-03",
        "2026-03-29-01",
        "dwa tysiące",
        "2026-0x-01",
        "99999-01-01",
        "2026-03-29T09:00",
    ] {
        let err = build_create_intent(&create_args(bad_date, "x")).unwrap_err();
        assert!(err.contains("date"), "{bad_date:?}: {err}");
    }
    for bad_time in [
        "24:00",
        "9",
        "09:60",
        "ab:cd",
        "09:00:00",
        "-1:00",
        "12:-5",
        "1200",
        "ąę:óź",
        ":",
    ] {
        let mut args = create_args("2026-03-29", "x");
        args.start_time = Some(bad_time.to_owned());
        let err = build_create_intent(&args).unwrap_err();
        assert!(err.contains("time"), "{bad_time:?}: {err}");
        let mut args = create_args("2026-03-29", "x");
        args.end_time = Some(bad_time.to_owned());
        assert!(build_create_intent(&args).is_err(), "end {bad_time:?}");
    }
    let mut args = create_args("2026-03-29", "x");
    args.end_date = Some("2026-02-30".to_owned());
    assert_eq!(
        build_create_intent(&args).unwrap_err(),
        "Out-of-range date '2026-02-30'"
    );
}

#[test]
fn parse_ymd_date_and_parse_hm_time_messages_and_edges() {
    assert_eq!(
        parse_ymd_date(" 2028-02-29 ").unwrap(),
        jiff::civil::date(2028, 2, 29)
    );
    assert_eq!(
        parse_ymd_date("2026/03/29").unwrap_err(),
        "Invalid date '2026/03/29': expected YYYY-MM-DD"
    );
    assert_eq!(
        parse_ymd_date("rok-03-29").unwrap_err(),
        "Invalid year in date 'rok-03-29'"
    );
    assert_eq!(
        parse_ymd_date("2026-marzec-29").unwrap_err(),
        "Invalid month in date '2026-marzec-29'"
    );
    assert_eq!(
        parse_ymd_date("2026-03-ś").unwrap_err(),
        "Invalid day in date '2026-03-ś'"
    );
    assert_eq!(
        parse_ymd_date("2027-02-29").unwrap_err(),
        "Out-of-range date '2027-02-29'"
    );
    assert_eq!(parse_hm_time(" 00:00 ").unwrap(), Time::midnight());
    assert_eq!(
        parse_hm_time("23:59").unwrap(),
        Time::new(23, 59, 0, 0).unwrap()
    );
    assert_eq!(
        parse_hm_time("9.30").unwrap_err(),
        "Invalid time '9.30': expected HH:MM"
    );
    assert_eq!(
        parse_hm_time("dziewiąta:00").unwrap_err(),
        "Invalid hour in time 'dziewiąta:00'"
    );
    assert_eq!(
        parse_hm_time("09:pół").unwrap_err(),
        "Invalid minute in time '09:pół'"
    );
    assert_eq!(
        parse_hm_time("24:00").unwrap_err(),
        "Out-of-range time '24:00'"
    );
    assert_eq!(
        parse_hm_time("300:00").unwrap_err(),
        "Invalid hour in time '300:00'"
    );
}

#[test]
fn build_update_delete_and_rsvp_intents_parse_their_fields() {
    let mut args = update_args("  uid-ż@example.org ");
    args.calendar_id = " c-events ".to_owned();
    args.date = Some("2026-03-30".to_owned());
    args.start_time = Some("08:15".to_owned());
    args.end_time = Some("09:00".to_owned());
    args.title = Some(POLISH.to_owned());
    args.invitees = Some(vec![" ala@example.org".to_owned(), String::new()]);
    let intent = build_update_intent(&args).unwrap();
    assert_eq!(intent.kind, IntentKind::Change);
    assert_eq!(intent.calendar_id, "c-events");
    assert_eq!(intent.uid, "uid-ż@example.org");
    assert_eq!(intent.patch.title.as_deref(), Some(POLISH));
    assert_eq!(
        intent.patch.times,
        EventTimes {
            start: Some(day(2026, 3, 30, Some((8, 15)))),
            end: Some(EventMoment::Time(Time::new(9, 0, 0, 0).unwrap())),
            all_day: None,
        }
    );
    assert_eq!(
        intent.patch.invitees,
        Some(vec!["ala@example.org".to_owned()])
    );

    // A time alone moves the time; all-day ignores (and does not parse) the times.
    let mut args = update_args("u");
    args.start_time = Some("18:00".to_owned());
    assert_eq!(
        build_update_intent(&args).unwrap().patch.times.start,
        Some(EventMoment::Time(Time::new(18, 0, 0, 0).unwrap()))
    );
    let mut args = update_args("u");
    args.all_day = Some(true);
    args.date = Some("2026-04-01".to_owned());
    args.start_time = Some("zła".to_owned());
    args.end_time = Some("godzina".to_owned());
    let times = build_update_intent(&args).unwrap().patch.times;
    assert_eq!(times.start, Some(day(2026, 4, 1, None)));
    assert_eq!(times.end, None);
    assert_eq!(times.all_day, Some(true));
    assert_eq!(
        build_update_intent(&update_args("u")).unwrap().patch.times,
        EventTimes::default()
    );

    for (field, value) in [("date", "2026-02-30"), ("start", "25:00"), ("end", "x")] {
        let mut args = update_args("u");
        match field {
            "date" => args.date = Some(value.to_owned()),
            "start" => args.start_time = Some(value.to_owned()),
            _ => args.end_time = Some(value.to_owned()),
        }
        assert!(build_update_intent(&args).is_err(), "{field}={value}");
    }
    let mut args = update_args("u");
    args.instance = Some("nie-data".to_owned());
    assert_eq!(
        build_update_intent(&args).unwrap_err(),
        "Invalid recurrence instance key 'nie-data'"
    );
    let mut args = update_args("u");
    args.instance = Some("20260329T090000@Europe/Warsaw".to_owned());
    let instance = build_update_intent(&args)
        .unwrap()
        .instance
        .expect("instance");
    assert_eq!(instance_text(&instance), "20260329T090000@Europe/Warsaw");

    let delete = build_delete_intent(&CalDavDeleteEventArgs {
        calendar_id: " c ".to_owned(),
        uid: " u ".to_owned(),
        instance: Some("  ".to_owned()),
    })
    .unwrap();
    assert_eq!(delete.kind, IntentKind::Delete);
    assert_eq!(
        (delete.calendar_id.as_str(), delete.uid.as_str()),
        ("c", "u")
    );
    assert!(delete.instance.is_none());
    assert!(
        build_delete_intent(&CalDavDeleteEventArgs {
            calendar_id: "c".to_owned(),
            uid: "u".to_owned(),
            instance: Some("wczoraj".to_owned()),
        })
        .is_err()
    );

    for (raw, want) in [
        ("accepted", Participation::Accepted),
        (" ACCEPT ", Participation::Accepted),
        ("maybe", Participation::Tentative),
        ("Tentative", Participation::Tentative),
        ("DECLINE", Participation::Declined),
        ("declined", Participation::Declined),
    ] {
        let rsvp = build_rsvp_intent(&CalDavRsvpEventArgs {
            calendar_id: "c".to_owned(),
            uid: "u".to_owned(),
            instance: None,
            status: raw.to_owned(),
        })
        .unwrap();
        assert_eq!(rsvp.kind, IntentKind::Answer);
        assert_eq!(rsvp.answer, Some(want), "{raw}");
    }
    for raw in ["needsAction", "", "tak", "przyjęte", "delegated"] {
        let err = build_rsvp_intent(&CalDavRsvpEventArgs {
            calendar_id: "c".to_owned(),
            uid: "u".to_owned(),
            instance: None,
            status: raw.to_owned(),
        })
        .unwrap_err();
        assert!(err.starts_with("Unsupported RSVP status"), "{raw}: {err}");
    }
    assert_eq!(
        participation_to_str(Participation::NeedsAction),
        "needsAction"
    );
    assert_eq!(participation_to_str(Participation::Delegated), "delegated");
    assert_eq!(participation_to_str(Participation::Tentative), "tentative");
}

// ---------------------------------------------------------------------------------------
// collect_caldav_event_alarms across Europe/Warsaw's DST changes
// ---------------------------------------------------------------------------------------

fn alarm_store() -> (tempfile::TempDir, PathBuf, CalendarStore) {
    temp_store(&settings_of(
        vec![
            event_entry("c-events", "a-primary"),
            CalendarEntry {
                alarms: false,
                ..event_entry("c-quiet", "a-primary")
            },
        ],
        vec![account("a-primary", &["jan@example.org"])],
    ))
}

fn add_event(
    store: &mut CalendarStore,
    calendar: &str,
    date: &str,
    start: &str,
    title: &str,
    reminder: i32,
    rule: &str,
) -> String {
    let mut args = create_args(date, title);
    args.calendar_id = calendar.to_owned();
    args.start_time = Some(start.to_owned());
    args.reminder_minutes = Some(reminder);
    args.recurrence_rule = rule.to_owned();
    let intent = build_create_intent(&args).unwrap();
    apply_caldav_event_intent_in_store(store, intent, &warsaw(), now_utc())
        .unwrap()
        .1
}

#[test]
fn caldav_alarms_ring_at_the_right_instant_across_spring_forward() {
    let tz = warsaw();
    let (_dir, store_dir, mut store) = alarm_store();
    // 03:30 CEST on 2026-03-29 is 01:30Z; an hour before is 00:30Z = 01:30 CET (02:30 never
    // happens that night).
    add_event(
        &mut store,
        "c-events",
        "2026-03-29",
        "03:30",
        "Pobudka po zmianie czasu",
        60,
        "",
    );
    // Daily 09:00 across the change: 08:45 wall-clock every day, its UTC hour shifting.
    add_event(
        &mut store,
        "c-events",
        "2026-03-28",
        "09:00",
        "Codzienna kawa ☕ — źdźbło",
        15,
        "every day",
    );
    // Calendars with alarms off ring nothing.
    add_event(&mut store, "c-quiet", "2026-03-29", "10:00", "Cicho", 5, "");

    let alarms = collect_caldav_event_alarms(
        &store_dir,
        &zoned(2026, 3, 28, 0, 0, &tz),
        &zoned(2026, 3, 30, 23, 59, &tz),
        &tz,
        UiLocale::Polish,
    );
    let got: Vec<(Timestamp, String, String, (i8, i8))> = alarms
        .iter()
        .map(|a| {
            (
                a.at.timestamp(),
                a.title.clone(),
                a.path.clone(),
                (a.at.hour(), a.at.minute()),
            )
        })
        .collect();
    let kawa = "Codzienna kawa ☕ — źdźbło".to_owned();
    assert_eq!(
        got,
        vec![
            (
                ts("2026-03-28T07:45:00Z"),
                kawa.clone(),
                "calendar:2026-03-28".to_owned(),
                (8, 45)
            ),
            (
                ts("2026-03-29T00:30:00Z"),
                "Pobudka po zmianie czasu".to_owned(),
                "calendar:2026-03-29".to_owned(),
                (1, 30)
            ),
            (
                ts("2026-03-29T06:45:00Z"),
                kawa.clone(),
                "calendar:2026-03-29".to_owned(),
                (8, 45)
            ),
            (
                ts("2026-03-30T06:45:00Z"),
                kawa,
                "calendar:2026-03-30".to_owned(),
                (8, 45)
            ),
        ]
    );
    assert!(alarms.iter().all(|a| a.at.time_zone() == &tz));
}

#[test]
fn caldav_alarms_ring_at_the_right_instant_across_fall_back() {
    let tz = warsaw();
    let (_dir, store_dir, mut store) = alarm_store();
    // 03:30 CET on 2026-10-25 is 02:30Z. 120 min before is 00:30Z (02:30 CEST, the first
    // 02:30); 60 min before is 01:30Z (02:30 CET, the second 02:30), not the first.
    add_event(
        &mut store,
        "c-events",
        "2026-10-25",
        "03:30",
        "Zmiana czasu — godzina",
        60,
        "",
    );
    add_event(
        &mut store,
        "c-events",
        "2026-10-25",
        "03:30",
        "Zmiana czasu — dwie godziny",
        120,
        "",
    );
    add_event(
        &mut store,
        "c-events",
        "2026-10-24",
        "09:00",
        "Spacer w Żelazowej Woli",
        30,
        "every day",
    );

    let alarms = collect_caldav_event_alarms(
        &store_dir,
        &zoned(2026, 10, 24, 0, 0, &tz),
        &zoned(2026, 10, 26, 12, 0, &tz),
        &tz,
        UiLocale::Polish,
    );
    let mut got: Vec<(Timestamp, &str)> = alarms
        .iter()
        .map(|a| (a.at.timestamp(), a.title.as_str()))
        .collect();
    // Alarms at one instant are ordered by their (hashed) ids: compare by title instead.
    got.sort();
    assert_eq!(
        got,
        vec![
            (ts("2026-10-24T06:30:00Z"), "Spacer w Żelazowej Woli"),
            (ts("2026-10-25T00:30:00Z"), "Zmiana czasu — dwie godziny"),
            (ts("2026-10-25T01:30:00Z"), "Zmiana czasu — godzina"),
            (ts("2026-10-25T07:30:00Z"), "Spacer w Żelazowej Woli"),
            (ts("2026-10-26T07:30:00Z"), "Spacer w Żelazowej Woli"),
        ]
    );
    // Every walk alarm is at 08:30 wall-clock, the DST change notwithstanding.
    for a in alarms.iter().filter(|a| a.title.starts_with("Spacer")) {
        assert_eq!((a.at.hour(), a.at.minute()), (8, 30), "{}", a.at);
    }
}

#[test]
fn caldav_alarms_respect_the_window_and_a_missing_store() {
    let tz = warsaw();
    let (dir, store_dir, mut store) = alarm_store();
    add_event(
        &mut store,
        "c-events",
        "2026-03-29",
        "12:00",
        "Obiad u babci",
        10,
        "",
    );

    // Inclusive at both ends: 11:50 local.
    let at = zoned(2026, 3, 29, 11, 50, &tz);
    let exact = collect_caldav_event_alarms(&store_dir, &at, &at, &tz, UiLocale::Polish);
    assert_eq!(exact.len(), 1);
    assert_eq!(exact[0].title, "Obiad u babci");
    assert_eq!(exact[0].at.timestamp(), ts("2026-03-29T09:50:00Z"));
    // The window before and after the alarm holds nothing (the event itself is no alarm).
    let before = collect_caldav_event_alarms(
        &store_dir,
        &zoned(2026, 3, 29, 0, 0, &tz),
        &zoned(2026, 3, 29, 11, 49, &tz),
        &tz,
        UiLocale::Polish,
    );
    assert!(before.is_empty());
    let after = collect_caldav_event_alarms(
        &store_dir,
        &zoned(2026, 3, 29, 11, 51, &tz),
        &zoned(2026, 3, 29, 23, 0, &tz),
        &tz,
        UiLocale::Polish,
    );
    assert!(after.is_empty());

    // Without a store folder there is nothing (and nothing is created).
    let missing = dir.path().join("brak-katalogu-ąę");
    assert!(collect_caldav_event_alarms(&missing, &at, &at, &tz, UiLocale::Polish).is_empty());
    assert!(!missing.exists());
}

#[test]
fn caldav_alarms_of_utc_feed_events_land_on_local_wall_clock() {
    // An ICS subscription with UTC times and a VALARM: rung in Warsaw time on both sides of
    // the spring change.
    let tz = warsaw();
    let dir = tempfile::tempdir().unwrap();
    let store_dir = dir.path().join("calendars").join("feed");
    let mut store = CalendarStore::new(&store_dir.to_string_lossy(), Rc::new(StdFiles));
    assert!(store.save_settings(&CalendarSettings {
        subscriptions: vec![Subscription {
            id: "s-feed".to_owned(),
            url: "https://example.org/święta.ics".to_owned(),
            name: "Święta".to_owned(),
            visible: true,
            alarms: true,
            ..Subscription::default()
        }],
        ..CalendarSettings::default()
    }));
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//T//EN\r\n\
BEGIN:VEVENT\r\nUID:feed-1@example.org\r\nDTSTART:20260328T090000Z\r\n\
DTEND:20260328T100000Z\r\nRRULE:FREQ=DAILY;COUNT=2\r\nSUMMARY:Wielkanocne porządki\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:x\r\nTRIGGER:-PT30M\r\nEND:VALARM\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
    assert!(store.save_feed(
        "s-feed",
        Some(ics.as_bytes()),
        &brulion_caldav::store::FeedMeta::default()
    ));
    let alarms = collect_caldav_event_alarms(
        &store_dir,
        &zoned(2026, 3, 28, 0, 0, &tz),
        &zoned(2026, 3, 30, 0, 0, &tz),
        &tz,
        UiLocale::Polish,
    );
    let got: Vec<(Timestamp, (i8, i8), &str)> = alarms
        .iter()
        .map(|a| {
            (
                a.at.timestamp(),
                (a.at.hour(), a.at.minute()),
                a.title.as_str(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (ts("2026-03-28T08:30:00Z"), (9, 30), "Wielkanocne porządki"),
            (ts("2026-03-29T08:30:00Z"), (10, 30), "Wielkanocne porządki"),
        ]
    );
}
