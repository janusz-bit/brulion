//! Integration tests for `WorkspaceCalendars` — ports all 10 UI-free test cases from
//! `tests/app/shell/tst_workspace_calendars.cpp` plus coverage for automatic sync scheduling,
//! task-page change tracking, account/calendar updates, mass-deletion guard confirmation,
//! conflicts, offline/browser CORS, language switching, `EventSource`/`ExtraSource` integration,
//! `VaultCalendarFiles`, and JSON codecs.

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_calendars::fake_host::FakeCalendarsHost;
use brulion_app_calendars::{
    AccountUpdate, CalendarKind, CalendarUpdate, CalendarsEvent, CalendarsHost, CalendarsState,
    ConflictPolicy, EventSaveInput, EventScope, HttpTransport, KEY_SEP, START_DELAY_MS,
    SubscriptionUpdate, VaultCalendarFiles, WorkspaceCalendars,
};
use brulion_app_planning::calendar::CalendarModel;
use brulion_app_planning::fake_host::FakePlanningHost;
use brulion_app_planning::host::PlanningHost;
use brulion_caldav::eventchange::{
    EventIntent, EventMoment, IntentKind, new_event_uid, new_intent_id, pending_intents,
    post_intent,
};
use brulion_caldav::files::CalendarFiles;
use brulion_dates::{DateSpec, UiLocale, format_date_short};
use brulion_qtjson::{Object, Value};
use brulion_sync::http::TransportResponse;
use brulion_vault::{ChangeSource, ChangeType, MemFs, VaultChange};
use common::{
    FEED, FakeCalDav, FakeCalendar, TestWorkspace, utc_ts, vevent, vtodo, warsaw, warsaw_ts,
    warsaw_zdt,
};
use jiff::Timestamp;
use jiff::civil::{date, time};

fn body_contains(data: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(data).contains(needle)
}

fn body_count(data: &[u8], needle: &str) -> usize {
    String::from_utf8_lossy(data).matches(needle).count()
}

// -------------------------------------------------------------------------------------------------
// 1. Port of `TestWorkspaceCalendars::subscription`
// -------------------------------------------------------------------------------------------------

#[test]
fn subscription() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.feeds.set_body(FEED);

    cal.take_events();
    assert!(cal.add_subscription("ftp://zle", "", "").is_empty());
    let errors: Vec<_> = cal
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, CalendarsEvent::ErrorOccurred(_)))
        .collect();
    assert_eq!(errors.len(), 1);

    let id = cal.add_subscription("webcal://example.pl/swieta.ics", "", "");
    assert!(!id.is_empty());
    // Before its first fetch: named by its host, said to be waiting.
    let before_fetch = cal.subscriptions();
    assert_eq!(before_fetch[0].name, "example.pl");
    assert_eq!(before_fetch[0].status_text, "Not fetched yet");

    ws.wait_idle();
    assert!(
        cal.add_subscription("https://example.pl/swieta.ics", "", "")
            .is_empty()
    ); // the same again
    let evs = cal.take_events();
    assert!(
        evs.iter()
            .any(|e| matches!(e, CalendarsEvent::EventsChanged))
    );

    let list = cal.events_between(date(2026, 11, 1), date(2026, 11, 30));
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "Święto Niepodległości");
    assert_eq!(list[0].calendar_name, "Święta");
    assert!(list[0].all_day);
    assert!(list[0].read_only);
    assert_eq!(list[0].color, WorkspaceCalendars::palette()[0]);

    let details = cal.event_details(&list[0].key).expect("event details");
    assert_eq!(details.title, "Święto Niepodległości");
    assert!(!details.can_edit);
    assert!(details.read_only);
    assert_eq!(details.rule, "every year");

    // Not to be edited or deleted: refused without a word (the dialog offers neither).
    cal.take_events();
    let mut edit = details.to_save_input();
    edit.title = "Inne święto".to_owned();
    assert!(!cal.save_event(&edit));
    assert!(!cal.delete_event(&list[0].key, false));
    assert!(!cal.delete_event("nie-klucz", false));
    assert!(
        !cal.take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::ErrorOccurred(_)))
    );

    assert_eq!(
        cal.journal_line(&list[0].key),
        "- Święto Niepodległości (Święta)"
    );
    assert_eq!(cal.calendars().len(), 1);
    assert!(!cal.calendars()[0].status_text.is_empty());

    // Hidden: no events; colour; removed.
    cal.set_calendar_visible(&id, false);
    assert!(
        cal.events_between(date(2026, 11, 1), date(2026, 11, 30))
            .is_empty()
    );
    cal.set_calendar_visible(&id, true);
    assert!(cal.update_subscription(
        &id,
        &SubscriptionUpdate {
            color: Some("#123456".to_owned()),
            ..SubscriptionUpdate::default()
        }
    ));
    assert_eq!(
        cal.events_between(date(2026, 11, 1), date(2026, 11, 30))[0].color,
        "#123456"
    );

    // Its events' VALARMs ring once asked for (someone else's calendar: off at first).
    let eve = warsaw_zdt(2026, 11, 10, 0, 0);
    let eve_end = warsaw_zdt(2026, 11, 10, 23, 59);
    assert!(cal.event_alarms_between(&eve, &eve_end).is_empty());
    let subs = cal.subscriptions();
    let sub_row = &subs[0];
    assert!(!sub_row.alarms);
    assert!(sub_row.read_only);
    assert!(sub_row.events);
    assert!(!sub_row.tasks);
    assert_eq!(sub_row.refresh_minutes, 360);

    assert!(cal.update_subscription(
        &id,
        &SubscriptionUpdate {
            alarms: Some(true),
            ..SubscriptionUpdate::default()
        }
    ));
    assert!(cal.subscriptions()[0].alarms);
    let ring = cal.event_alarms_between(&eve, &eve_end);
    assert_eq!(ring.len(), 2);
    assert_eq!(ring[0].at, warsaw_zdt(2026, 11, 10, 8, 0)); // (in time order)
    assert!(ring[0].alarm);
    assert_eq!(ring[1].title, "Święto Niepodległości");
    assert_eq!(ring[1].at, warsaw_zdt(2026, 11, 10, 9, 0));
    assert!(!ring[1].alarm);
    assert_eq!(ring[1].body, "Święta · jutro"); // (the notebook's language)
    assert_eq!(ring[1].path, "calendar:2026-11-11");

    assert!(cal.update_subscription(
        &id,
        &SubscriptionUpdate {
            alarms: Some(false),
            ..SubscriptionUpdate::default()
        }
    ));
    assert!(cal.event_alarms_between(&eve, &eve_end).is_empty());

    // Another address: refused when it is none (said), else fetched from there; the same one
    // fetches nothing again.
    cal.take_events();
    assert!(!cal.update_subscription(
        &id,
        &SubscriptionUpdate {
            url: Some("ftp://zle".to_owned()),
            ..SubscriptionUpdate::default()
        }
    ));
    let bad_address: Vec<_> = cal
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, CalendarsEvent::ErrorOccurred(_)))
        .collect();
    assert_eq!(bad_address.len(), 1);
    assert_eq!(cal.subscriptions()[0].url, "https://example.pl/swieta.ics");

    let fetched = ws.feeds.asked();
    assert!(cal.update_subscription(
        &id,
        &SubscriptionUpdate {
            url: Some("webcal://example.pl/swieta.ics".to_owned()),
            ..SubscriptionUpdate::default()
        }
    ));
    ws.wait_idle();
    assert_eq!(ws.feeds.asked(), fetched);

    assert!(cal.update_subscription(
        &id,
        &SubscriptionUpdate {
            url: Some("https://example.pl/inne.ics".to_owned()),
            ..SubscriptionUpdate::default()
        }
    ));
    ws.wait_idle();
    assert_eq!(cal.subscriptions()[0].url, "https://example.pl/inne.ics");
    assert!(ws.feeds.asked() > fetched);
    assert_eq!(
        cal.events_between(date(2026, 11, 1), date(2026, 11, 30))
            .len(),
        1
    );
    assert!(!cal.update_subscription(
        "s-nie-ma",
        &SubscriptionUpdate {
            alarms: Some(true),
            ..SubscriptionUpdate::default()
        }
    ));

    // Its name (spaces tidied) and how often (clamped to a quarter of an hour at least).
    assert!(cal.update_subscription(
        &id,
        &SubscriptionUpdate {
            name: Some("  Święta   szkolne ".to_owned()),
            refresh_minutes: Some(1),
            ..SubscriptionUpdate::default()
        }
    ));
    assert_eq!(cal.subscriptions()[0].name, "Święta szkolne");
    assert_eq!(cal.subscriptions()[0].refresh_minutes, 15);

    // A server error: said in words, the copy stays.
    ws.feeds.set_status(404);
    cal.refresh(&id);
    ws.wait_idle();
    let subs = cal.subscriptions();
    let row = &subs[0];
    assert_eq!(row.error, "not-found");
    assert!(!row.error_text.is_empty());
    assert_eq!(
        cal.events_between(date(2026, 11, 1), date(2026, 11, 30))
            .len(),
        1
    );
    assert!(!cal.log().is_empty());

    assert!(cal.remove_calendar(&id));
    assert!(!cal.has_calendars());
    assert!(
        cal.events_between(date(2026, 11, 1), date(2026, 11, 30))
            .is_empty()
    );
}

// -------------------------------------------------------------------------------------------------
// 2. Port of `TestWorkspaceCalendars::busyInTheEventDialog`
// -------------------------------------------------------------------------------------------------

#[test]
fn busy_in_the_event_dialog() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.server
        .add_calendar("praca", FakeCalendar::named("Praca"));

    let password = ws.server.options().password;
    let (ok, msg, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok, "{msg}");
    let url = found[0].url.clone();
    assert!(
        !cal.add_account(&ws.server.url("/"), "jan", &password, &[url], &[])
            .is_empty()
    );
    ws.wait_idle();

    // Asked again without a password: the account's saved one is used.
    let (ok2, msg2, _) = ws.discover_sync(&ws.server.url("/"), " jan ", "");
    assert!(ok2, "{msg2}");

    let calendar_id = cal.accounts()[0].calendars[0].id.clone();

    ws.server.set_hook(|request, path| {
        if request.method == "REPORT" && body_contains(&request.body, "free-busy-query") {
            return Some(TransportResponse {
                status: 200,
                body: b"BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\n\
                        FREEBUSY:20261130T080000Z/PT1H30M\r\n\
                        END:VFREEBUSY\r\nEND:VCALENDAR\r\n"
                    .to_vec(),
                ..TransportResponse::default()
            });
        }
        if request.method == "POST" && path.contains("/outbox/") {
            return Some(TransportResponse {
                status: 200,
                body: b"<C:schedule-response xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
                        <C:response><C:recipient><D:href>mailto:ala@example.pl</D:href></C:recipient>\
                        <C:request-status>2.0</C:request-status><C:calendar-data>BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\n\
                        FREEBUSY:20261130T120000Z/PT1H\r\nEND:VFREEBUSY\r\nEND:VCALENDAR\r\n</C:calendar-data></C:response>\
                        <C:response><C:recipient><D:href>mailto:ola@example.pl</D:href></C:recipient>\
                        <C:request-status>2.0</C:request-status><C:calendar-data>BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\n\
                        END:VFREEBUSY\r\nEND:VCALENDAR\r\n</C:calendar-data></C:response>\
                        <C:response><C:recipient><D:href>mailto:nikt@example.pl</D:href></C:recipient>\
                        <C:request-status>3.7;Invalid calendar user</C:request-status></C:response></C:schedule-response>"
                    .to_vec(),
                ..TransportResponse::default()
            });
        }
        None
    });

    let take_busy = || -> String {
        ws.host.drain();
        cal.take_events()
            .into_iter()
            .find_map(|e| match e {
                CalendarsEvent::BusyChecked(t) => Some(t),
                _ => None,
            })
            .expect("expected BusyChecked")
    };

    cal.take_events();
    cal.check_busy(
        &calendar_id,
        "ala@example.pl, ola@example.pl; nikt@example.pl",
        "2026-11-30",
        "08:00",
        "2026-11-30",
        "18:00",
        false,
    );
    let text = take_busy();
    assert!(text.contains("Praca is busy 09:00–10:30."), "{text}");
    assert!(text.contains("ala@example.pl: busy 13:00–14:00."), "{text}");
    assert!(text.contains("ola@example.pl: free."), "{text}");
    assert!(
        text.contains("nikt@example.pl: unknown (3.7;Invalid calendar user)."),
        "{text}"
    );

    // No one invited, an all-day event: the calendar alone, the whole day.
    cal.check_busy(&calendar_id, "", "2026-11-30", "", "2026-11-30", "", true);
    assert_eq!(take_busy(), "Praca is busy 09:00–10:30.");

    // An unknown calendar: said.
    cal.check_busy(
        "brak",
        "",
        "2026-11-30",
        "08:00",
        "2026-11-30",
        "09:00",
        false,
    );
    assert!(!take_busy().is_empty());

    // The outbox refuses: the calendar's busy times still, and why the invitees' are missing.
    ws.server.set_hook(|request, path| {
        if request.method == "POST" && path.contains("/outbox/") {
            return Some(TransportResponse {
                status: 403,
                ..TransportResponse::default()
            });
        }
        if request.method == "REPORT" && body_contains(&request.body, "free-busy-query") {
            return Some(TransportResponse {
                status: 200,
                body: b"BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\nEND:VFREEBUSY\r\nEND:VCALENDAR\r\n"
                    .to_vec(),
                ..TransportResponse::default()
            });
        }
        None
    });
    cal.check_busy(
        &calendar_id,
        "ala@example.pl",
        "2026-11-30",
        "08:00",
        "2026-11-30",
        "18:00",
        false,
    );
    let text4 = take_busy();
    assert!(
        text4.contains("The invitees' free/busy could not be asked ("),
        "{text4}"
    );
    ws.server.clear_hook();
}

// -------------------------------------------------------------------------------------------------
// 3. Port of `TestWorkspaceCalendars::answerOneOccurrence`
// -------------------------------------------------------------------------------------------------

#[test]
fn answer_one_occurrence() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.server
        .add_calendar("praca", FakeCalendar::named("Praca"));
    ws.server.put_member(
        "praca",
        "seria.ics",
        &vevent(
            "seria",
            "DTSTART;TZID=Europe/Warsaw:20261123T100000\r\n\
             DTEND;TZID=Europe/Warsaw:20261123T110000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n\
             SUMMARY:Planowanie\r\nORGANIZER:mailto:lucja@example.pl\r\n\
             ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\n",
        ),
    );
    let password = ws.server.options().password;
    let (ok, msg, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok, "{msg}");
    let url = found[0].url.clone();
    assert!(
        !cal.add_account(&ws.server.url("/"), "jan", &password, &[url], &[])
            .is_empty()
    );
    ws.wait_idle();

    let second = cal.events_between(date(2026, 11, 30), date(2026, 11, 30));
    assert_eq!(second.len(), 1);
    assert!(cal.answer_event(&second[0].key, "declined", true));
    let second_details = cal.event_details(&second[0].key).expect("second details");
    assert_eq!(second_details.my_answer, "declined");
    assert!(second_details.answer_reaches_organizer);

    let first = cal.events_between(date(2026, 11, 23), date(2026, 11, 23));
    assert_eq!(
        cal.event_details(&first[0].key).expect("first").my_answer,
        "needs-action"
    );

    ws.wait_idle();
    let stored = ws
        .server
        .member("praca", "seria.ics")
        .expect("seria.ics")
        .data;
    assert!(body_contains(&stored, "RECURRENCE-ID"));
    assert_eq!(body_count(&stored, "PARTSTAT=DECLINED"), 1);
    assert_eq!(body_count(&stored, "PARTSTAT=NEEDS-ACTION"), 1);
}

// -------------------------------------------------------------------------------------------------
// 4. Port of `TestWorkspaceCalendars::answerWithoutScheduling`
// -------------------------------------------------------------------------------------------------

#[test]
fn answer_without_scheduling() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.server.set_options(|o| o.outbox = false);
    ws.server
        .add_calendar("praca", FakeCalendar::named("Praca"));
    ws.server.put_member(
        "praca",
        "raz.ics",
        &vevent(
            "raz",
            "DTSTART;TZID=Europe/Warsaw:20261124T100000\r\n\
             SUMMARY:Spotkanie\r\nORGANIZER:mailto:lucja@example.pl\r\n\
             ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:jan@example.pl\r\n",
        ),
    );
    let password = ws.server.options().password;
    let (ok, msg, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok, "{msg}");
    let url = found[0].url.clone();
    assert!(
        !cal.add_account(&ws.server.url("/"), "jan", &password, &[url], &[])
            .is_empty()
    );
    ws.wait_idle();

    let events = cal.events_between(date(2026, 11, 24), date(2026, 11, 24));
    assert_eq!(events.len(), 1);
    let details = cal.event_details(&events[0].key).expect("details");
    assert!(details.can_answer);
    assert!(!details.answer_reaches_organizer);
    assert!(cal.answer_event(&events[0].key, "accepted", false));
    ws.wait_idle();
    let stored = ws.server.member("praca", "raz.ics").expect("raz.ics").data;
    assert!(body_contains(&stored, "PARTSTAT=ACCEPTED"));

    // Someone else's event: nobody to invite from here, and saving it (the dialog's switch off)
    // leaves its invitation alone.
    assert!(!details.can_invite);
    let mut edited = cal
        .event_details(&events[0].key)
        .expect("edited")
        .to_save_input();
    edited.title = "Spotkanie (moje)".to_owned();
    edited.invite = Some(false);
    assert!(cal.save_event(&edited));
    ws.wait_idle();
    let stored = ws.server.member("praca", "raz.ics").expect("raz.ics").data;
    assert!(body_contains(&stored, "Spotkanie (moje)"));
    assert!(body_contains(&stored, "ORGANIZER"));
}

// -------------------------------------------------------------------------------------------------
// 5. Port of `TestWorkspaceCalendars::invitePeople`
// -------------------------------------------------------------------------------------------------

#[test]
fn invite_people() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.server
        .add_calendar("praca", FakeCalendar::named("Praca"));
    let password = ws.server.options().password;
    let (ok, msg, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok, "{msg}");
    let url = found[0].url.clone();
    assert!(
        !cal.add_account(&ws.server.url("/"), "jan", &password, &[url], &[])
            .is_empty()
    );
    ws.wait_idle();

    let calendar_id = cal.writable_calendars()[0].id.clone();
    assert!(cal.can_invite(&calendar_id));
    assert!(!cal.can_invite("brak"));

    let values = EventSaveInput {
        calendar_id,
        title: "Przegląd".to_owned(),
        start_date: "2026-11-30".to_owned(),
        start_time: "10:00".to_owned(),
        end_date: "2026-11-30".to_owned(),
        end_time: "11:00".to_owned(),
        invite: Some(true),
        invitees: "Ala@example.pl; ola@example.pl".to_owned(),
        ..EventSaveInput::default()
    };
    assert!(cal.save_event(&values));
    let monday = cal.events_between(date(2026, 11, 30), date(2026, 11, 30));
    assert_eq!(monday.len(), 1);
    let details = cal.event_details(&monday[0].key).expect("details");
    assert_eq!(details.invitees, "ala@example.pl, ola@example.pl");
    assert!(details.can_invite);
    assert_eq!(details.organizer, "jan.kowalski@example.pl");

    ws.wait_idle();
    let stored = || -> Vec<u8> {
        ws.server
            .member_names("praca")
            .into_iter()
            .next()
            .and_then(|name| ws.server.member("praca", &name))
            .map(|m| m.data)
            .unwrap_or_default()
    };
    let data = stored();
    assert!(body_contains(&data, "ATTENDEE"));
    assert!(body_contains(
        &data,
        "ORGANIZER:mailto:jan.kowalski@example.pl"
    ));
    assert_eq!(body_count(&data, "ATTENDEE"), 2);

    // Switched off: nobody invited any more.
    let mut off = details.to_save_input();
    off.invite = Some(false);
    assert!(cal.save_event(&off));
    ws.wait_idle();
    let data_after = stored();
    assert!(!body_contains(&data_after, "ATTENDEE"));
    assert!(!body_contains(&data_after, "ORGANIZER"));
    assert!(
        cal.event_details(&monday[0].key)
            .expect("after")
            .invitees
            .is_empty()
    );
}

// -------------------------------------------------------------------------------------------------
// 6. Port of `TestWorkspaceCalendars::accountTasksAndEvents`
// -------------------------------------------------------------------------------------------------

#[test]
fn account_tasks_and_events() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;

    let mut praca = FakeCalendar::named("Praca");
    praca.color = "#e53935".to_owned();
    ws.server.add_calendar("praca", praca);

    let mut zakupy = FakeCalendar::named("Zakupy");
    zakupy.components = vec!["VTODO".to_owned()];
    ws.server.add_calendar("zakupy", zakupy);

    ws.server.put_member(
        "praca",
        "standup.ics",
        &vevent(
            "standup",
            "DTSTART;TZID=Europe/Warsaw:20261116T093000\r\n\
             DTEND;TZID=Europe/Warsaw:20261116T094500\r\nRRULE:FREQ=DAILY;COUNT=10\r\n\
             SUMMARY:Stand-up\r\n",
        ),
    );
    ws.server.put_member(
        "praca",
        "zaproszenie.ics",
        &vevent(
            "zaproszenie",
            "DTSTART;TZID=Europe/Warsaw:20261126T150000\r\n\
             DTEND;TZID=Europe/Warsaw:20261126T160000\r\nSUMMARY:Planowanie\r\n\
             ORGANIZER;CN=Łucja Żółć:mailto:lucja@example.pl\r\n\
             ATTENDEE;CN=Łucja Żółć;PARTSTAT=ACCEPTED;ROLE=CHAIR:mailto:lucja@example.pl\r\n\
             ATTENDEE;CN=Jan;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\n\
             ATTENDEE;PARTSTAT=DECLINED:mailto:ola@example.pl\r\n",
        ),
    );
    ws.server.put_member(
        "zakupy",
        "mleko.ics",
        &vtodo("mleko", "SUMMARY:Mleko\r\nDUE;VALUE=DATE:20261121\r\n"),
    );

    // Discovery with a wrong password: said in words.
    let (ok_bad, msg_bad, _) = ws.discover_sync(&ws.server.url("/"), "jan", "złe");
    assert!(!ok_bad);
    assert!(!msg_bad.is_empty());

    let password = ws.server.options().password;
    let (ok, msg, calendars) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok, "{msg}");
    assert_eq!(calendars.len(), 2);
    assert_eq!(cal.default_choice(&calendars, false).len(), 1); // Praca: events
    assert_eq!(cal.default_choice(&calendars, true).len(), 1); // Zakupy: tasks only

    let praca_url = calendars
        .iter()
        .find(|c| c.name == "Praca")
        .expect("Praca")
        .url
        .clone();
    let zakupy_row_disc = calendars
        .iter()
        .find(|c| c.name == "Zakupy")
        .expect("Zakupy");
    assert_eq!(zakupy_row_disc.task_page, "Kalendarze/Zakupy.md");
    let zakupy_url = zakupy_row_disc.url.clone();

    let account = cal.add_account(
        &ws.server.url("/"),
        "jan",
        &password,
        &[praca_url],
        &[zakupy_url],
    );
    assert!(!account.is_empty());

    // How invitations name the account: kept from the discovery (an answer finds its attendee).
    let settings_bytes = ws
        .host
        .calendar_files()
        .read("/state/calendars/calendars.json")
        .expect("calendars.json");
    assert!(body_contains(&settings_bytes, "jan.kowalski@example.pl"));
    assert_eq!(cal.accounts()[0].calendars[0].status_text, "Not synced yet");

    // The password: in the secrets folder, not in the settings.
    let secret = format!("/secrets/caldav-{account}");
    assert!(ws.host.calendar_files().exists(&secret));
    assert!(!body_contains(&settings_bytes, "hasło"));

    ws.wait_idle();
    assert!(ws.note_exists("Kalendarze/Zakupy.md"));
    assert!(
        ws.read_note("Kalendarze/Zakupy.md")
            .starts_with("- [ ] Mleko 📅 2026-11-21 ^c")
    );
    assert_eq!(cal.accounts().len(), 1);
    assert!(cal.accounts()[0].has_password);
    assert_eq!(cal.writable_calendars().len(), 1);

    // The calendars' rows: what each holds and counts, the account's interval.
    let accounts = cal.accounts();
    let acc_row = &accounts[0];
    let praca_row = acc_row
        .calendars
        .iter()
        .find(|c| c.name == "Praca")
        .expect("Praca row");
    let zakupy_row = acc_row
        .calendars
        .iter()
        .find(|c| c.name == "Zakupy")
        .expect("Zakupy row");

    assert_eq!(praca_row.kind, CalendarKind::CalDav);
    assert!(praca_row.holds_events);
    assert!(praca_row.holds_tasks);
    assert_eq!(praca_row.event_count, 2); // (the stand-up, the invitation)
    assert_eq!(praca_row.task_count, 0);
    assert_eq!(praca_row.outbox, 0);
    assert!(!praca_row.cors);
    assert_eq!(praca_row.refresh_minutes, acc_row.interval_minutes);
    assert!(!praca_row.status_text.is_empty());

    assert!(!zakupy_row.holds_events);
    assert!(zakupy_row.holds_tasks);
    assert_eq!(zakupy_row.event_count, 0);
    assert_eq!(zakupy_row.task_count, 1);

    // An invitation: who organizes it and who is invited, with their answers; the account answers
    // it (its attendee found by the account's addresses), shown at once and sent to the server.
    let thursday = cal.events_between(date(2026, 11, 26), date(2026, 11, 26));
    let invitation = thursday
        .iter()
        .find(|e| e.title == "Planowanie")
        .expect("Planowanie");
    let invited = cal.event_details(&invitation.key).expect("invited");
    assert_eq!(invited.organizer, "Łucja Żółć");
    assert_eq!(invited.attendees.len(), 3);
    assert_eq!(invited.attendees[0].name, "Łucja Żółć");
    assert_eq!(invited.attendees[0].answer, "accepted");
    assert!(!invited.attendees[0].me);
    assert!(invited.attendees[1].me);
    assert_eq!(invited.attendees[2].name, "ola@example.pl"); // (no CN: the address)
    assert_eq!(invited.attendees[2].answer, "declined");
    assert!(invited.can_answer);
    assert_eq!(invited.my_answer, "needs-action");

    assert!(!cal.answer_event(&invitation.key, "może", false));
    assert!(cal.answer_event(&invitation.key, "accepted", false));
    assert_eq!(
        cal.event_details(&invitation.key).expect("after").my_answer,
        "accepted"
    );
    ws.wait_idle();
    let inv_data = ws
        .server
        .member("praca", "zaproszenie.ics")
        .expect("zaproszenie.ics")
        .data;
    assert!(body_contains(
        &inv_data,
        "PARTSTAT=ACCEPTED:mailto:jan@example.pl"
    ));

    // An event without an invitation: nothing to answer.
    let mon = cal.events_between(date(2026, 11, 16), date(2026, 11, 16));
    let standup_details = cal.event_details(&mon[0].key).expect("standup");
    assert!(!standup_details.can_answer);
    assert!(standup_details.attendees.is_empty());
    assert!(!cal.answer_event(&mon[0].key, "accepted", false));

    // The stand-up's occurrences, in its calendar's colour.
    let week = cal.events_between(date(2026, 11, 16), date(2026, 11, 22));
    assert_eq!(week.len(), 7);
    assert_eq!(week[0].color, "#e53935");
    assert_eq!(week[0].start, Some(time(9, 30, 0, 0)));
    assert_eq!(week[0].end, Some(time(9, 45, 0, 0)));
    assert!(week[0].recurring);
    assert!(!week[0].read_only);

    // One occurrence left out: the series gets an EXDATE on the server.
    assert!(cal.delete_event(&week[2].key, true));
    assert_eq!(
        cal.events_between(date(2026, 11, 16), date(2026, 11, 22))
            .len(),
        6
    );
    ws.wait_idle();
    let standup_data = ws
        .server
        .member("praca", "standup.ics")
        .expect("standup.ics")
        .data;
    assert!(body_contains(
        &standup_data,
        "EXDATE;TZID=Europe/Warsaw:20261118T093000"
    ));

    // A new event: shown at once, on the server after the run.
    let calendar_id = cal.writable_calendars()[0].id.clone();
    assert!(cal.save_event(&EventSaveInput {
        calendar_id: calendar_id.clone(),
        title: "Obiad z Zosią".to_owned(),
        location: "Kraków".to_owned(),
        start_date: "2026-11-21".to_owned(),
        start_time: "13:00".to_owned(),
        end_date: "2026-11-21".to_owned(),
        end_time: "14:30".to_owned(),
        reminder_minutes: 15,
        ..EventSaveInput::default()
    }));
    let saturday = cal.events_between(date(2026, 11, 21), date(2026, 11, 21));
    assert_eq!(saturday.len(), 2);

    // Its reminder rings (the reminder scheduler's extra source) — and not once the calendar's
    // alarms are off.
    let day_start = warsaw_zdt(2026, 11, 21, 0, 0);
    let day_end = warsaw_zdt(2026, 11, 21, 23, 59);
    let ring = cal.event_alarms_between(&day_start, &day_end);
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].title, "Obiad z Zosią");
    assert_eq!(ring[0].at, warsaw_zdt(2026, 11, 21, 12, 45));
    assert!(ring[0].body.starts_with("Praca"));
    assert!(ring[0].body.ends_with("Kraków"));
    assert_eq!(ring[0].path, "calendar:2026-11-21");

    assert!(
        cal.event_alarms_between(&day_start, &warsaw_zdt(2026, 11, 21, 12, 44))
            .is_empty()
    );
    let ring_at = warsaw_zdt(2026, 11, 21, 12, 45);
    assert_eq!(cal.event_alarms_between(&ring_at, &ring_at).len(), 1); // (both ends included)
    assert!(cal.event_alarms_between(&day_end, &day_start).is_empty());

    assert!(cal.calendars()[0].alarms);
    cal.take_events();
    assert!(cal.update_calendar(
        &calendar_id,
        &CalendarUpdate {
            alarms: Some(false),
            ..CalendarUpdate::default()
        }
    ));
    ws.host.drain();
    assert!(
        cal.take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::EventsChanged))
    );
    assert!(cal.event_alarms_between(&day_start, &day_end).is_empty());
    assert!(!cal.calendars()[0].alarms);
    assert!(cal.update_calendar(
        &calendar_id,
        &CalendarUpdate {
            alarms: Some(true),
            ..CalendarUpdate::default()
        }
    ));
    assert_eq!(cal.event_alarms_between(&day_start, &day_end).len(), 1);

    ws.wait_idle();
    let mut on_server = false;
    for name in ws.server.member_names("praca") {
        let data = ws.server.member("praca", &name).expect("member").data;
        if body_contains(&data, "SUMMARY:Obiad z Zosią") {
            on_server = true;
            assert!(body_contains(
                &data,
                "DTSTART;TZID=Europe/Warsaw:20261121T130000"
            ));
            assert!(body_contains(&data, "TRIGGER:-PT15M"));
            assert!(body_contains(&data, "LOCATION:Kraków"));
        }
    }
    assert!(on_server);

    // Its details, edited for all: the server's copy changes.
    let saturday = cal.events_between(date(2026, 11, 21), date(2026, 11, 21));
    let key = saturday
        .iter()
        .find(|e| e.title == "Obiad z Zosią")
        .expect("Obiad")
        .key
        .clone();
    let details = cal.event_details(&key).expect("details");
    assert_eq!(details.start_time, "13:00");
    assert_eq!(details.reminder_minutes, 15);
    assert!(details.can_edit);
    assert_eq!(
        cal.journal_line(&key),
        "- 13:00–14:30 Obiad z Zosią (Praca)\n  location:: Kraków"
    );

    let mut edit = details.to_save_input();
    edit.title = "Obiad z Zosią i Kubą".to_owned();
    assert!(cal.save_event(&edit));
    ws.wait_idle();
    let changed = ws.server.member_names("praca").iter().any(|name| {
        ws.server
            .member("praca", name)
            .is_some_and(|m| body_contains(&m.data, "SUMMARY:Obiad z Zosią i Kubą"))
    });
    assert!(changed);

    // An event needs a title.
    cal.take_events();
    assert!(!cal.save_event(&EventSaveInput {
        calendar_id,
        start_date: "2026-11-21".to_owned(),
        ..EventSaveInput::default()
    }));
    let err_count = cal
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, CalendarsEvent::ErrorOccurred(_)))
        .count();
    assert_eq!(err_count, 1);

    // The account goes with its password.
    assert!(cal.remove_account(&account));
    assert!(!ws.host.calendar_files().exists(&secret));
    assert!(
        cal.events_between(date(2026, 11, 16), date(2026, 11, 22))
            .is_empty()
    );
    // The notes stay.
    assert!(ws.read_note("Kalendarze/Zakupy.md").contains("Mleko"));
}

// -------------------------------------------------------------------------------------------------
// 7. Port of `TestWorkspaceCalendars::changesFromTheCommandLine`
// -------------------------------------------------------------------------------------------------

#[test]
fn changes_from_the_command_line() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    let calendar_id = ws.add_praca(&vevent(
        "stand",
        "DTSTART;TZID=Europe/Warsaw:20261116T093000\r\n\
         DTEND;TZID=Europe/Warsaw:20261116T094500\r\n\
         RRULE:FREQ=DAILY;COUNT=10\r\nSUMMARY:Stand-up\r\n",
    ));
    assert!(!calendar_id.is_empty());

    // The dialog: one occurrence changed alone — an exception of its own, the others as they were.
    let week = cal.events_between(date(2026, 11, 16), date(2026, 11, 22));
    assert_eq!(week.len(), 7);
    let mut edit = cal
        .event_details(&week[1].key)
        .expect("week[1]")
        .to_save_input();
    assert_eq!(edit.start_time, "09:30");
    edit.start_time = "11:00".to_owned();
    edit.end_time = "11:30".to_owned();
    edit.title = "Stand-up — później".to_owned();
    edit.scope = EventScope::This;
    assert!(cal.save_event(&edit));

    let three = cal.events_between(date(2026, 11, 16), date(2026, 11, 18));
    assert_eq!(three.len(), 3);
    assert_eq!(three[1].title, "Stand-up — później");
    assert_eq!(three[1].start, Some(time(11, 0, 0, 0)));
    assert_eq!(three[2].start, Some(time(9, 30, 0, 0)));
    ws.wait_idle();
    assert!(body_contains(
        &ws.server
            .member("praca", "stand.ics")
            .expect("stand.ics")
            .data,
        "RECURRENCE-ID;TZID=Europe/Warsaw:20261117T093000"
    ));

    // All of them renamed from the fourth: the series still starts on the 16th; a repeat chosen
    // for one occurrence alone is no change of it.
    let week = cal.events_between(date(2026, 11, 16), date(2026, 11, 22));
    let mut all = cal
        .event_details(&week[3].key)
        .expect("week[3]")
        .to_save_input();
    all.title = "Poranny stand-up".to_owned();
    all.scope = EventScope::All;
    assert!(cal.save_event(&all));
    let week = cal.events_between(date(2026, 11, 16), date(2026, 11, 22));
    assert_eq!(week[0].date, date(2026, 11, 16));
    assert_eq!(week[0].title, "Poranny stand-up");

    let mut one = cal
        .event_details(&week[4].key)
        .expect("week[4]")
        .to_save_input();
    one.rule = "every day".to_owned();
    one.location = "Sala Żółta".to_owned();
    one.scope = EventScope::This;
    assert!(cal.save_event(&one));
    let fri = cal.events_between(date(2026, 11, 20), date(2026, 11, 20));
    assert_eq!(
        cal.event_details(&fri[0].key).expect("fri").location,
        "Sala Żółta"
    );

    // A new weekly event without a reminder; an edit to no title is said in words.
    assert!(cal.save_event(&EventSaveInput {
        calendar_id: calendar_id.clone(),
        title: "Basen".to_owned(),
        start_date: "2026-11-22".to_owned(),
        start_time: "07:00".to_owned(),
        end_date: "2026-11-22".to_owned(),
        end_time: "08:00".to_owned(),
        rule: "every week".to_owned(),
        ..EventSaveInput::default()
    }));
    let sun = cal.events_between(date(2026, 11, 22), date(2026, 11, 22));
    let basen = sun
        .iter()
        .find(|e| e.title == "Basen")
        .expect("Basen")
        .key
        .clone();
    let swim = cal.event_details(&basen).expect("swim");
    assert_eq!(swim.rule, "every week");
    assert_eq!(swim.reminder_minutes, -1);

    cal.take_events();
    let mut bad_swim = swim.to_save_input();
    bad_swim.title = "  ".to_owned();
    assert!(!cal.save_event(&bad_swim));
    assert_eq!(
        cal.take_events()
            .into_iter()
            .filter(|e| matches!(e, CalendarsEvent::ErrorOccurred(_)))
            .count(),
        1
    );

    // Several days: when it is says both ends.
    ws.server.put_member(
        "praca",
        "urlop.ics",
        &vevent(
            "urlop",
            "DTSTART;VALUE=DATE:20261123\r\nDTEND;VALUE=DATE:20261126\r\nSUMMARY:Urlop\r\n",
        ),
    );
    ws.server.put_member(
        "praca",
        "noc.ics",
        &vevent(
            "noc",
            "DTSTART;TZID=Europe/Warsaw:20261127T220000\r\n\
             DTEND;TZID=Europe/Warsaw:20261128T020000\r\nSUMMARY:Nocny dyżur\r\n",
        ),
    );
    ws.wait_idle();
    cal.refresh(&calendar_id);
    ws.wait_idle();

    let span = cal.events_between(date(2026, 11, 23), date(2026, 11, 27));
    let urlop = span
        .iter()
        .find(|e| e.title == "Urlop")
        .expect("Urlop")
        .key
        .clone();
    let noc = span
        .iter()
        .find(|e| e.title == "Nocny dyżur")
        .expect("Nocny dyżur")
        .key
        .clone();
    let day = |d: i8| format_date_short(date(2026, 11, d), UiLocale::Polish, Some(2026));
    assert_eq!(
        cal.event_details(&urlop).expect("urlop").when_text,
        format!("{} – {}", day(23), day(25))
    );
    assert_eq!(
        cal.event_details(&noc).expect("noc").when_text,
        format!("{}, 22:00–{} 02:00", day(27), day(28))
    );

    // brulion-cli left a meeting and a change that cannot be made: the app takes them at once,
    // shows the meeting, sends it, and says in the log what was refused.
    ws.advance(150);
    ws.wait_idle();

    let create_at = utc_ts(2026, 11, 20, 9, 0);
    let mut create = EventIntent {
        kind: IntentKind::Create,
        id: new_intent_id(create_at),
        calendar_id,
        uid: new_event_uid(),
        at: Some(create_at),
        ..EventIntent::default()
    };
    create.patch.title = Some("Obiad z Zosią".to_owned());
    create.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 11, 21),
        Some(time(13, 0, 0, 0)),
    )));

    let missing_at = Timestamp::from_second(create_at.as_second() + 1).expect("ts+1");
    let mut missing = create.clone();
    missing.kind = IntentKind::Change;
    missing.uid = "brak".to_owned();
    missing.at = Some(missing_at);
    missing.id = new_intent_id(missing_at);

    let folder = "/state/calendars";
    let files = ws.host.calendar_files();
    cal.take_events();
    assert!(post_intent(files.as_ref(), folder, &create));
    assert!(post_intent(files.as_ref(), folder, &missing));

    ws.advance(150);
    ws.wait_idle();

    assert_eq!(
        cal.events_between(date(2026, 11, 21), date(2026, 11, 21))
            .len(),
        2
    );
    assert!(pending_intents(files.as_ref(), folder, 100).is_empty());
    assert!(
        cal.take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::LogChanged))
    );
    let refused = cal
        .log()
        .into_iter()
        .find(|row| row.kind == "error")
        .expect("refused log row");
    assert_eq!(refused.name, "Praca");
    assert!(!refused.text.contains("cli-change")); // said in words
    assert!(refused.detail.contains("brak"));

    let member = ws
        .server
        .member("praca", &format!("{}.ics", create.uid))
        .expect("uploaded event");
    assert!(body_contains(&member.data, "SUMMARY:Obiad z Zosią"));
}

// -------------------------------------------------------------------------------------------------
// 8. Port of `TestWorkspaceCalendars::inboxOfTheOpenNotebook`
// -------------------------------------------------------------------------------------------------

#[test]
fn inbox_of_the_open_notebook() {
    let mut ws = TestWorkspace::new();
    ws.add_praca(&vevent(
        "stand",
        "DTSTART;TZID=Europe/Warsaw:20261116T093000\r\nSUMMARY:Stand-up\r\n",
    ));
    let first = ws.cal.writable_calendars()[0].id.clone();

    ws.open("/drugi", "/state-drugi");
    let password = ws.server.options().password;
    let (ok, msg, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok, "{msg}");
    let url = found[0].url.clone();
    assert!(
        !ws.cal
            .add_account(&ws.server.url("/"), "jan", &password, &[url], &[])
            .is_empty()
    );
    ws.wait_idle();
    assert_eq!(
        ws.host.files().watched_folders(),
        vec!["/state-drugi/calendars/inbox".to_owned()]
    );

    ws.open("/notes", "/state");
    ws.advance(150);
    ws.wait_idle();
    assert_eq!(
        ws.host.files().watched_folders(),
        vec!["/state/calendars/inbox".to_owned()]
    );

    let at = utc_ts(2026, 11, 20, 9, 0);
    let mut create = EventIntent {
        kind: IntentKind::Create,
        id: new_intent_id(at),
        calendar_id: first,
        uid: new_event_uid(),
        at: Some(at),
        ..EventIntent::default()
    };
    create.patch.title = Some("Znowu w pierwszym".to_owned());
    create.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 11, 24),
        Some(time(8, 0, 0, 0)),
    )));
    let folder = "/state/calendars";
    let files = ws.host.calendar_files();
    assert!(post_intent(files.as_ref(), folder, &create));

    ws.advance(150);
    ws.wait_idle();

    assert!(pending_intents(files.as_ref(), folder, 100).is_empty());
    let day = ws
        .cal
        .events_between(date(2026, 11, 24), date(2026, 11, 24));
    assert_eq!(day.len(), 1);
    assert_eq!(day[0].title, "Znowu w pierwszym");
}

// -------------------------------------------------------------------------------------------------
// 9. Port of `TestWorkspaceCalendars::noNotebook`
// -------------------------------------------------------------------------------------------------

#[test]
fn no_notebook() {
    let host = FakeCalendarsHost::new(warsaw_ts(2026, 11, 20, 10, 0), Some(warsaw()));
    let alone = WorkspaceCalendars::new(Rc::clone(&host) as Rc<dyn CalendarsHost>);
    assert!(!alone.available());
    assert_eq!(alone.state(), CalendarsState::Disabled);
    assert!(!alone.save_event(&EventSaveInput {
        title: "Nigdzie".to_owned(),
        start_date: "2026-11-21".to_owned(),
        ..EventSaveInput::default()
    }));
    let key = format!("a{KEY_SEP}b{KEY_SEP}");
    assert!(!alone.delete_event(&key, false));
    assert!(alone.event_details(&key).is_none());
    assert!(alone.journal_line(&key).is_empty());
    assert!(
        alone
            .add_subscription("https://example.pl/a.ics", "", "")
            .is_empty()
    );
    alone.discover("https://example.pl", "jan", "secret");
    assert!(
        alone
            .take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::Discovered { ok: false, .. }))
    );
}

// -------------------------------------------------------------------------------------------------
// 10. Port of `TestWorkspaceCalendars::discoveryAndAccounts`
// -------------------------------------------------------------------------------------------------

#[test]
fn discovery_and_accounts() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    let server = FakeCalDav::with_defaults(ws.host.timers_wheel().clone());
    cal.set_transports(
        Some(Rc::clone(&server) as Rc<dyn HttpTransport>),
        Some(Rc::clone(&ws.feeds) as Rc<dyn HttpTransport>),
    );

    let password = server.options().password;
    let (ok0, msg0, _) = ws.discover_sync(&server.url("/"), "jan", &password);
    assert!(!ok0);
    assert!(!msg0.is_empty());

    // Two calendars without a colour, the palette's third used: its first two, one each.
    let palette = WorkspaceCalendars::palette();
    ws.feeds.set_body(FEED);
    assert!(
        !cal.add_subscription("https://example.pl/swieta.ics", "Święta", &palette[2])
            .is_empty()
    );
    ws.wait_idle();

    server.add_calendar("jeden", FakeCalendar::named("Jeden"));
    server.add_calendar("dwa", FakeCalendar::named("Dwa"));

    let colors_found = || -> (bool, Vec<String>, Vec<String>, Vec<String>) {
        let (ok, _, rows) = ws.discover_sync(&server.url("/"), "jan", &password);
        let mut colors: Vec<String> = rows.iter().map(|r| r.color.clone()).collect();
        colors.sort();
        let names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
        let urls: Vec<String> = rows.iter().map(|r| r.url.clone()).collect();
        (ok, colors, names, urls)
    };

    let mut expected = vec![palette[0].clone(), palette[1].clone()];
    expected.sort();
    assert_eq!(colors_found().1, expected);

    // A calendar with its own colour (the palette's first) and one without a name: neither colour
    // given twice, whichever comes first; the nameless one named by its address.
    let mut own = FakeCalendar::named("Własny");
    own.color = palette[0].clone();
    server.add_calendar("wlasny", own);
    server.add_calendar("bez-nazwy", FakeCalendar::named(""));
    expected = vec![
        palette[0].clone(),
        palette[1].clone(),
        palette[3].clone(),
        palette[4].clone(),
    ];
    expected.sort();
    let (_, got_colors, got_names, _) = colors_found();
    assert_eq!(got_colors, expected);
    assert!(
        got_names.iter().any(|n| n == "bez-nazwy"),
        "{}",
        got_names.join(", ")
    );
    server.remove_calendar("wlasny");
    server.remove_calendar("bez-nazwy");

    // More calendars than colours: every unused one, then the palette again from its start.
    for i in 0..(palette.len() - 1) {
        server.add_calendar(&format!("k{i}"), FakeCalendar::named(&format!("K{i}")));
    }
    expected = palette.clone();
    expected.remove(2);
    expected.push(palette[0].clone());
    expected.push(palette[1].clone());
    expected.sort();
    let (ok_many, got_many, _, urls) = colors_found();
    assert!(ok_many);
    assert_eq!(got_many, expected);

    let first = cal.add_account(&server.url("/"), "jan", &password, &urls[0..2], &[]);
    assert!(!first.is_empty());
    ws.wait_idle();
    assert_eq!(
        cal.add_account(&server.url("/"), "jan", "", &urls[1..3], &[]),
        first
    );
    ws.wait_idle();
    assert_eq!(cal.accounts().len(), 1);
    assert_eq!(cal.accounts()[0].calendars.len(), 3);

    let other = format!("{}?inny", server.url("/"));
    let second = cal.add_account(&other, "jan", &password, &[], &[]);
    assert!(!second.is_empty() && second != first);
    assert_eq!(cal.accounts().len(), 2);
}

// -------------------------------------------------------------------------------------------------
// 11. Automatic sync start timer, task-page `notify_changes`, and `set_app_active`
// -------------------------------------------------------------------------------------------------

#[test]
fn automatic_sync_and_notify_changes() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    let mut praca = FakeCalendar::named("Praca");
    praca.components = vec!["VTODO".to_owned()];
    ws.server.add_calendar("praca", praca);
    ws.server.put_member(
        "praca",
        "t1.ics",
        &vtodo("t1", "SUMMARY:Raport\r\nDUE;VALUE=DATE:20261125\r\n"),
    );

    let password = ws.server.options().password;
    let (ok, _, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok);
    let url = found[0].url.clone();

    cal.set_automatic(true);
    let account = cal.add_account(&ws.server.url("/"), "jan", &password, &[], &[url]);
    assert!(!account.is_empty());
    ws.wait_idle();
    assert!(ws.read_note("Kalendarze/Praca.md").contains("Raport"));

    // Scheduler starts after START_DELAY_MS (1500 ms).
    assert!(!cal.scheduler().expect("sched").is_active());
    ws.advance(START_DELAY_MS - 1);
    assert!(!cal.scheduler().expect("sched").is_active());
    ws.advance(1);
    ws.wait_idle();
    assert!(cal.scheduler().expect("sched").is_active());

    // Editing an unrelated note does not trigger a sync; editing the task page does (after 20 s debounce).
    ws.server.clear_log();
    ws.write_note("Inne.md", "# Notatka\n", ChangeSource::User);
    ws.advance(25_000);
    ws.wait_idle();
    assert!(ws.server.requests().is_empty());

    // Sync-originated changes are ignored.
    cal.notify_changes(&[VaultChange::new(
        ChangeType::Modified,
        "Kalendarze/Praca.md",
        ChangeSource::Sync,
    )]);
    ws.advance(25_000);
    ws.wait_idle();
    assert!(ws.server.requests().is_empty());

    // User edit of the task page schedules a debounced sync and pushes the change.
    let updated = ws
        .read_note("Kalendarze/Praca.md")
        .replace("Raport", "Raport końcowy");
    ws.write_note("Kalendarze/Praca.md", &updated, ChangeSource::User);
    // Going to the background with pending debounced edits syncs right away.
    assert!(cal.app_active());
    cal.set_app_active(false);
    assert!(!cal.app_active());
    ws.wait_idle();
    assert!(body_contains(
        &ws.server.member("praca", "t1.ics").expect("t1").data,
        "SUMMARY:Raport końcowy"
    ));

    // Coming back to the foreground after >= ACTIVE_SYNC_GAP_MS triggers a sync.
    ws.server.clear_log();
    ws.advance(5 * 60_000 + 1_000);
    cal.set_app_active(true);
    assert!(cal.app_active());
    ws.wait_idle();
    assert!(!ws.server.requests().is_empty());

    // Deleting a note while tracked blocks exist notifies the scheduler.
    ws.server.clear_log();
    cal.notify_changes(&[VaultChange::new(
        ChangeType::Deleted,
        "Usunieta.md",
        ChangeSource::User,
    )]);
    ws.advance(21_000);
    ws.wait_idle();
    assert!(!ws.server.requests().is_empty());
}

// -------------------------------------------------------------------------------------------------
// 12. Account and calendar updates (clamping, password write error, task page, subscription fallback)
// -------------------------------------------------------------------------------------------------

#[test]
fn account_and_calendar_updates() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.feeds.set_body(FEED);
    let sub_id = cal.add_subscription("https://example.pl/swieta.ics", "Święta", "");
    ws.wait_idle();

    // `update_calendar` on a subscription id falls back to `update_subscription`.
    assert!(cal.update_calendar(
        &sub_id,
        &CalendarUpdate {
            name: Some("  Dni  wolne ".to_owned()),
            refresh_minutes: Some(99_999),
            alarms: Some(true),
            ..CalendarUpdate::default()
        }
    ));
    assert_eq!(cal.subscriptions()[0].name, "Dni wolne");
    assert_eq!(cal.subscriptions()[0].refresh_minutes, 10_080);
    assert!(cal.subscriptions()[0].alarms);

    ws.server
        .add_calendar("praca", FakeCalendar::named("Praca"));
    ws.server
        .put_member("praca", "m.ics", &vtodo("m", "SUMMARY:Zadanie\r\n"));
    let password = ws.server.options().password;
    let (ok, _, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok);
    let url = found[0].url.clone();
    let acc_id = cal.add_account(&ws.server.url("/"), "jan", &password, &[url], &[]);
    ws.wait_idle();
    let cal_id = cal.accounts()[0].calendars[0].id.clone();

    // Update account conflict policy and interval (clamped to [5, 1440]).
    assert!(!cal.update_account("nie-ma", &AccountUpdate::default()));
    assert!(cal.update_account(
        &acc_id,
        &AccountUpdate {
            conflicts: Some(ConflictPolicy::KeepBoth),
            interval_minutes: Some(1),
            password: None,
        }
    ));
    assert_eq!(cal.accounts()[0].conflicts, "both");
    assert_eq!(cal.accounts()[0].interval_minutes, 5);

    assert!(cal.update_account(
        &acc_id,
        &AccountUpdate {
            interval_minutes: Some(5000),
            ..AccountUpdate::default()
        }
    ));
    assert_eq!(cal.accounts()[0].interval_minutes, 1440);

    // Password write failure emits ErrorOccurred and returns false.
    ws.host.set_fail_secret_writes(true);
    cal.take_events();
    assert!(!cal.update_account(
        &acc_id,
        &AccountUpdate {
            password: Some("nowe-hasło".to_owned()),
            ..AccountUpdate::default()
        }
    ));
    assert!(
        cal.take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::ErrorOccurred(_)))
    );
    ws.host.set_fail_secret_writes(false);

    // Update calendar: taskPage appends `.md`, enabling `sync_tasks` triggers immediate sync.
    assert!(cal.update_calendar(
        &cal_id,
        &CalendarUpdate {
            name: Some("  Biuro  ".to_owned()),
            color: Some("#43a047".to_owned()),
            sync_tasks: Some(true),
            task_page: Some("Zadania/Biuro".to_owned()),
            ..CalendarUpdate::default()
        }
    ));
    ws.wait_idle();
    let accounts = cal.accounts();
    let row = &accounts[0].calendars[0];
    assert_eq!(row.name, "Biuro");
    assert_eq!(row.color, "#43a047");
    assert_eq!(row.task_page, "Zadania/Biuro.md");
    assert!(ws.read_note("Zadania/Biuro.md").contains("Zadanie"));

    assert!(!cal.remove_calendar("brak"));
    assert!(!cal.remove_account("brak"));
    assert!(cal.remove_calendar(&cal_id));
    assert!(cal.accounts()[0].calendars.is_empty());
}

// -------------------------------------------------------------------------------------------------
// 13. Mass-deletion guard and `confirm_deletions`
// -------------------------------------------------------------------------------------------------

#[test]
fn mass_deletion_guard_and_confirm_deletions() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    let mut praca = FakeCalendar::named("Praca");
    praca.components = vec!["VTODO".to_owned()];
    ws.server.add_calendar("praca", praca);
    for i in 0..10 {
        ws.server.put_member(
            "praca",
            &format!("t{i}.ics"),
            &vtodo(&format!("t{i}"), &format!("SUMMARY:Zadanie {i}\r\n")),
        );
    }
    let password = ws.server.options().password;
    let (ok, _, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok);
    let url = found[0].url.clone();
    assert!(
        !cal.add_account(&ws.server.url("/"), "jan", &password, &[], &[url])
            .is_empty()
    );
    ws.wait_idle();
    assert_eq!(ws.server.member_names("praca").len(), 10);

    // Emptying the task page holds all 10 deletions behind the mass-deletion guard.
    ws.write_note("Kalendarze/Praca.md", "# Praca\n", ChangeSource::User);
    cal.take_events();
    cal.sync_now();
    ws.wait_idle();

    assert!(cal.needs_confirmation());
    assert_eq!(cal.pending_deletions().len(), 10);
    assert_eq!(ws.server.member_names("praca").len(), 10);
    assert!(
        cal.take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::DeletionsHeld(10)))
    );
    let del_row = cal
        .log()
        .into_iter()
        .find(|r| r.kind == "deleted")
        .expect("deleted log row");
    assert_eq!(del_row.tone, "warning");
    assert!(del_row.text.contains("10"));

    // Confirming clears the guard and deletes the 10 tasks on the server.
    cal.confirm_deletions();
    ws.wait_idle();
    assert!(!cal.needs_confirmation());
    assert!(cal.pending_deletions().is_empty());
    assert!(ws.server.member_names("praca").is_empty());
}

/// An event calendar with more than 5 events whose full listing (a server without
/// `sync-collection`) comes back empty: held for a confirmation like the task guard — the events
/// stay visible, `DeletionsHeld` is emitted, no error — and `confirm_deletions` empties it.
#[test]
fn emptied_event_calendar_is_held_until_confirmed() {
    const KNOWN: usize = 8;
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.server.set_options(|o| o.sync_collection = false);
    let event = |i: usize| {
        vevent(
            &format!("z{i}"),
            &format!(
                "DTSTART;TZID=Europe/Warsaw:202611{:02}T100000\r\n\
                 DTEND;TZID=Europe/Warsaw:202611{:02}T110000\r\n\
                 SUMMARY:Spotkanie {i} ąćęłńóśźż\r\n",
                i + 2,
                i + 2
            ),
        )
    };
    let calendar_id = ws.add_praca(&event(0));
    for i in 1..KNOWN {
        ws.server
            .put_member("praca", &format!("zdarzenie-{i}-żółć.ics"), &event(i));
    }
    cal.sync_now();
    ws.wait_idle();
    let visible = || {
        cal.events_between(date(2026, 11, 1), date(2026, 11, 30))
            .len()
    };
    assert_eq!(visible(), KNOWN);

    for name in ws.server.member_names("praca") {
        ws.server.remove_member("praca", &name);
    }
    cal.take_events();
    cal.sync_now();
    ws.wait_idle();

    assert!(cal.needs_confirmation());
    let mut pending = cal.pending_deletions();
    pending.sort();
    let mut expected: Vec<String> = (0..KNOWN)
        .map(|i| format!("Spotkanie {i} ąćęłńóśźż"))
        .collect();
    expected.sort();
    assert_eq!(pending, expected);
    assert!(
        cal.take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::DeletionsHeld(n) if *n == KNOWN))
    );
    assert_eq!(visible(), KNOWN);
    let accounts = cal.accounts();
    let row = accounts[0]
        .calendars
        .iter()
        .find(|c| c.id == calendar_id)
        .expect("calendar row");
    assert!(row.error.is_empty(), "{}", row.error);
    let held_row = cal
        .log()
        .into_iter()
        .find(|r| r.kind == "deleted")
        .expect("deleted log row");
    assert_eq!(held_row.tone, "warning");
    assert!(held_row.text.contains("ąćęłńóśźż"), "{}", held_row.text);

    cal.confirm_deletions();
    ws.wait_idle();
    assert!(!cal.needs_confirmation());
    assert!(cal.pending_deletions().is_empty());
    assert_eq!(visible(), 0);
}

// -------------------------------------------------------------------------------------------------
// 14. Conflicts found and conflict log rows
// -------------------------------------------------------------------------------------------------

#[test]
fn conflicts_found_and_conflict_log_rows() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    let mut praca = FakeCalendar::named("Praca");
    praca.components = vec!["VTODO".to_owned()];
    ws.server.add_calendar("praca", praca);
    ws.server
        .put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Pierwsze\r\n"));

    let password = ws.server.options().password;
    let (ok, _, found) = ws.discover_sync(&ws.server.url("/"), "jan", &password);
    assert!(ok);
    let url = found[0].url.clone();
    let acc_id = cal.add_account(&ws.server.url("/"), "jan", &password, &[], &[url]);
    ws.wait_idle();

    assert!(cal.update_account(
        &acc_id,
        &AccountUpdate {
            conflicts: Some(ConflictPolicy::KeepBoth),
            ..AccountUpdate::default()
        }
    ));

    let text = ws
        .read_note("Kalendarze/Praca.md")
        .replace("Pierwsze", "Pierwsze (notatki)");
    ws.write_note("Kalendarze/Praca.md", &text, ChangeSource::User);
    ws.server.put_member(
        "praca",
        "a.ics",
        &vtodo("a", "SUMMARY:Pierwsze (serwer)\r\n"),
    );

    cal.take_events();
    cal.sync_now();
    ws.wait_idle();

    let conflict_ev = cal
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            CalendarsEvent::ConflictsFound(titles) => Some(titles),
            _ => None,
        })
        .expect("ConflictsFound event");
    assert_eq!(conflict_ev.len(), 1);

    let conflict_row = cal
        .log()
        .into_iter()
        .find(|r| r.kind == "conflict")
        .expect("conflict log row");
    assert_eq!(conflict_row.tone, "warning");
    assert!(conflict_row.text.contains("both versions kept"));
}

// -------------------------------------------------------------------------------------------------
// 15. Offline state, browser CORS, language switching, clear_log, detach
// -------------------------------------------------------------------------------------------------

#[test]
fn offline_browser_cors_and_language_switching() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.feeds.set_body(FEED);
    let sub_id = cal.add_subscription("https://example.pl/swieta.ics", "Święta", "");
    ws.wait_idle();
    assert_eq!(cal.state(), CalendarsState::Idle);
    assert_eq!(cal.state_name(), "idle");

    // Offline check switches state and status_text.
    let online = Rc::new(Cell::new(false));
    let online_cb = Rc::clone(&online);
    cal.set_online_check(move || online_cb.get());
    assert_eq!(cal.state(), CalendarsState::Offline);
    assert_eq!(cal.state_name(), "offline");
    assert!(cal.status_text().contains("Offline"));
    online.set(true);
    assert_eq!(cal.state(), CalendarsState::Idle);

    // Language switch updates default_task_page and schedules EventsChanged.
    // (`sanitize_file_name("")` yields `"Untitled"`, matching C++ `paths::sanitizeFileName`.)
    assert_eq!(cal.default_task_page("Praca"), "Kalendarze/Praca.md");
    assert_eq!(cal.default_task_page(""), "Kalendarze/Untitled.md");
    cal.take_events();
    let rev_before = cal.revision();
    cal.set_language("en");
    ws.host.drain();
    assert_eq!(cal.default_task_page("Work"), "Calendars/Work.md");
    assert_eq!(cal.default_task_page(""), "Calendars/Untitled.md");
    assert!(cal.revision() > rev_before);
    assert!(
        cal.take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::EventsChanged))
    );

    // Browser mode: status 0 on feed sets CORS error & text, and disables inbox watching.
    cal.set_browser(true);
    assert!(cal.browser());
    ws.feeds.set_status(0);
    ws.feeds.set_network_error("TypeError: Failed to fetch");
    cal.refresh(&sub_id);
    ws.wait_idle();
    let subs = cal.subscriptions();
    let sub = &subs[0];
    assert!(sub.cors);
    assert_eq!(sub.error, "cors");
    assert!(sub.error_text.contains("CORS"));
    assert!(ws.host.files().watched_folders().is_empty());
    assert!(!cal.take_diagnostics().is_empty());

    // clear_log empties the log and emits LogChanged.
    assert!(!cal.log().is_empty());
    cal.take_events();
    cal.clear_log();
    assert!(cal.log().is_empty());
    assert!(
        cal.take_events()
            .iter()
            .any(|e| matches!(e, CalendarsEvent::LogChanged))
    );

    // detach clears availability and events.
    cal.detach();
    assert!(!cal.available());
    assert_eq!(cal.state(), CalendarsState::Disabled);
    assert!(
        cal.events_between(date(2026, 11, 1), date(2026, 11, 30))
            .is_empty()
    );
}

// -------------------------------------------------------------------------------------------------
// 16. `EventSource` (`CalendarModel`) and `ExtraSource` (`as_alarm_source`) integration
// -------------------------------------------------------------------------------------------------

#[test]
fn event_source_and_alarm_source_integration() {
    let ws = TestWorkspace::new();
    let cal = &ws.cal;
    ws.feeds.set_body(FEED);
    let sub_id = cal.add_subscription("https://example.pl/swieta.ics", "", "");
    ws.wait_idle();
    assert!(cal.update_subscription(
        &sub_id,
        &SubscriptionUpdate {
            alarms: Some(true),
            ..SubscriptionUpdate::default()
        }
    ));

    // >800-day range guard and inverted range return empty.
    assert!(
        cal.events_between(date(2026, 1, 1), date(2029, 1, 1))
            .is_empty()
    );
    assert!(
        cal.events_between(date(2026, 11, 30), date(2026, 11, 1))
            .is_empty()
    );

    // Cache hit for a sub-range of an already queried range.
    let month = cal.events_between(date(2026, 11, 1), date(2026, 11, 30));
    let sub_range = cal.events_between(date(2026, 11, 10), date(2026, 11, 12));
    assert_eq!(month.len(), 1);
    assert_eq!(sub_range, month);

    // Plug into `brulion_app_planning::CalendarModel`.
    let planning_host = Rc::new(FakePlanningHost::new(&[]));
    planning_host.set_today(date(2026, 11, 20));
    let mut model = CalendarModel::new(Rc::clone(&planning_host) as Rc<dyn PlanningHost>);
    model.set_events(Some(cal.as_event_source()));
    let row = model.row_for_date("2026-11-11").expect("Nov 11 row");
    let items = model.items_of(row);
    assert!(
        items
            .iter()
            .any(|item| item.kind == "event" && item.title == "Święto Niepodległości")
    );

    // Alarm source returns the VALARMs and becomes inert once `WorkspaceCalendars` is dropped.
    let mut alarm_source = cal.as_alarm_source();
    let eve = warsaw_zdt(2026, 11, 10, 0, 0);
    let eve_end = warsaw_zdt(2026, 11, 10, 23, 59);
    assert_eq!(alarm_source(&eve, &eve_end).len(), 2);

    drop(model);
    drop(ws);
    assert!(alarm_source(&eve, &eve_end).is_empty());
}

// -------------------------------------------------------------------------------------------------
// 17. `VaultCalendarFiles` adapter over `MemFs` and JSON codecs
// -------------------------------------------------------------------------------------------------

#[test]
fn vault_calendar_files_and_json_codecs() {
    let mem = Arc::new(MemFs::new());
    let files = VaultCalendarFiles::new(Arc::clone(&mem) as Arc<dyn brulion_vault::VaultFs>);
    assert!(files.make_private_folder("/state/calendars/inbox"));
    assert!(files.write_private("/state/calendars/inbox/a.json", b"{\"ok\":true}"));
    assert!(files.write_private("/state/calendars/inbox/note.txt", b"ignored"));
    assert!(files.exists("/state/calendars/inbox/a.json"));
    assert_eq!(files.size("/state/calendars/inbox/a.json"), Some(11));
    assert_eq!(
        files.read("/state/calendars/inbox/a.json").as_deref(),
        Some(&b"{\"ok\":true}"[..])
    );
    assert_eq!(
        files.list_json("/state/calendars/inbox"),
        vec!["a.json".to_owned()]
    );
    files.remove("/state/calendars/inbox/a.json");
    assert!(!files.exists("/state/calendars/inbox/a.json"));
    assert!(files.list_json("/state/calendars/inbox").is_empty());

    // JSON codecs on updates & inputs.
    let mut sub_obj = Object::new();
    sub_obj.insert("name", "Święta");
    sub_obj.insert("color", "#123456");
    sub_obj.insert("refreshMinutes", 30);
    sub_obj.insert("alarms", true);
    sub_obj.insert("url", "webcal://example.pl/a.ics");
    let sub_upd = SubscriptionUpdate::from_json(&sub_obj);
    assert_eq!(sub_upd.name.as_deref(), Some("Święta"));
    assert_eq!(sub_upd.refresh_minutes, Some(30));
    assert_eq!(sub_upd.alarms, Some(true));

    let mut acc_obj = Object::new();
    acc_obj.insert("conflicts", "both");
    acc_obj.insert("intervalMinutes", 20);
    acc_obj.insert("password", "sekret");
    let acc_upd = AccountUpdate::from_json(&acc_obj);
    assert_eq!(acc_upd.conflicts, Some(ConflictPolicy::KeepBoth));
    assert_eq!(acc_upd.interval_minutes, Some(20));
    assert_eq!(acc_upd.password.as_deref(), Some("sekret"));

    let mut save_obj = Object::new();
    save_obj.insert("calendarId", "c-1");
    save_obj.insert("title", "Spotkanie");
    save_obj.insert("startDate", "2026-11-30");
    save_obj.insert("scope", "this");
    save_obj.insert("invite", Value::Bool(true));
    let save_in = EventSaveInput::from_json(&save_obj);
    assert_eq!(save_in.scope, EventScope::This);
    assert_eq!(save_in.reminder_minutes, -1);
    assert_eq!(save_in.invite, Some(true));
}
