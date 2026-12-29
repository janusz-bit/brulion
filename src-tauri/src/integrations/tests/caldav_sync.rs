//! Tests for CalDAV sync message pluralization, config-to-store sync, and error mapping.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use brulion_caldav::files::StdFiles;
use brulion_caldav::store::{CalendarState, CalendarStore};
use brulion_sync::errors::{WebDavError, WebDavErrorCode};

use crate::paths::PersistedCalDavConfig;

use super::super::DEFAULT_CALDAV_TASK_PAGE;
use super::super::caldav::{
    caldav_account_passwords, caldav_any_tasks_bidirectional, caldav_has_any_sources,
    caldav_store_dir, caldav_sync_message, ensure_trailing_slash, format_caldav_error,
    sync_store_settings_from_config,
};
use super::super::caldav_events::resolve_target_calendar;
use super::config_and_dto::caldav_account;

#[test]
fn caldav_sync_message_has_no_bracketed_plurals() {
    for events in [0, 1, 2, 5, 12, 22] {
        for tasks in [None, Some((0, 0)), Some((3, 1))] {
            for failed in [0, 1, 2, 5] {
                let text = caldav_sync_message(failed, events, tasks);
                assert!(!text.contains("(s)"), "{text}");
            }
        }
    }
}

#[test]
fn caldav_sync_message_pluralizes_events_and_failed_sources() {
    assert_eq!(caldav_sync_message(0, 1, None), "Synced 1 calendar event");
    assert_eq!(caldav_sync_message(0, 0, None), "Synced 0 calendar events");
    assert_eq!(
        caldav_sync_message(0, 22, None),
        "Synced 22 calendar events"
    );
    assert_eq!(
        caldav_sync_message(0, 1, Some((3, 1))),
        "Synced 1 event, tasks ↓3 ↑1"
    );
    assert_eq!(
        caldav_sync_message(0, 5, Some((0, 0))),
        "Synced 5 events, tasks ↓0 ↑0"
    );
    assert_eq!(
        caldav_sync_message(1, 9, None),
        "CalDAV sync finished with 1 failed source"
    );
    assert_eq!(
        caldav_sync_message(2, 9, Some((1, 1))),
        "CalDAV sync finished with 2 failed sources"
    );
}

// ---------------------------------------------------------------------------------------
// CalDAV configuration → calendar store
// ---------------------------------------------------------------------------------------

#[test]
fn caldav_small_helpers() {
    assert_eq!(ensure_trailing_slash(" https://x/cal "), "https://x/cal/");
    assert_eq!(ensure_trailing_slash("https://x/cal/"), "https://x/cal/");
    assert_eq!(
        caldav_store_dir(Some(Path::new("/stan")), "/notatki", "vault-ż"),
        PathBuf::from("/stan/calendars/vault-ż")
    );
    assert_eq!(
        caldav_store_dir(None, "/notatki/Zeszyt", "vault-ż"),
        PathBuf::from("/notatki/Zeszyt/.brulion/calendars")
    );

    let mut cfg = PersistedCalDavConfig {
        password: "główne".to_owned(),
        extra_accounts: vec![caldav_account("praca", "p"), caldav_account("dom", "d")],
        ..PersistedCalDavConfig::default()
    };
    let passwords = caldav_account_passwords(&cfg);
    assert_eq!(passwords.len(), 3);
    assert_eq!(passwords["a-primary"], "główne");
    assert_eq!(passwords["praca"], "p");
    assert_eq!(passwords["dom"], "d");

    // Sources: the extra accounts count only while enabled.
    assert!(caldav_has_any_sources(&cfg));
    assert!(!caldav_any_tasks_bidirectional(&cfg));
    for a in &mut cfg.extra_accounts {
        a.enabled = false;
    }
    assert!(!caldav_has_any_sources(&cfg));
    cfg.task_list_url = "https://x/tasks/".to_owned();
    assert!(
        !caldav_has_any_sources(&cfg),
        "a task list without two-way sync is no source"
    );
    assert!(!caldav_any_tasks_bidirectional(&cfg));
    cfg.sync_tasks_bidirectional = true;
    assert!(caldav_has_any_sources(&cfg));
    assert!(caldav_any_tasks_bidirectional(&cfg));
    cfg.task_list_url.clear();
    assert!(!caldav_any_tasks_bidirectional(&cfg));
    cfg.calendar_url = "https://x/cal/".to_owned();
    assert!(
        caldav_any_tasks_bidirectional(&cfg),
        "tasks in the calendar's own collection"
    );
    cfg.calendar_url.clear();
    cfg.sync_tasks_bidirectional = false;
    cfg.ics_feed_urls = vec!["  ".to_owned()];
    assert!(!caldav_has_any_sources(&cfg));
    cfg.ics_feed_urls
        .push("https://example.org/święta.ics".to_owned());
    assert!(caldav_has_any_sources(&cfg));
    cfg.extra_accounts[1].enabled = true;
    cfg.extra_accounts[1].sync_tasks_bidirectional = true;
    assert!(caldav_any_tasks_bidirectional(&cfg));
}

#[test]
fn sync_store_settings_from_config_builds_calendars_feeds_and_forgets_removed_ones() {
    let dir = tempfile::tempdir().unwrap();
    let store_dir = dir.path().join("calendars").join("v");
    let mut store = CalendarStore::new(&store_dir.to_string_lossy(), Rc::new(StdFiles));

    let mut work = caldav_account("praca", "p");
    work.calendar_name = "Kalendarz pracy".to_owned();
    work.task_list_url = "https://praca.example.org/zadania".to_owned();
    work.sync_tasks_bidirectional = true;
    let mut off = caldav_account("wyłączone", "x");
    off.enabled = false;
    let cfg = PersistedCalDavConfig {
        enabled: true,
        server_url: String::new(),
        username: "jan@example.org".to_owned(),
        calendar_url: "dav.example.org/cal/jan".to_owned(),
        sync_tasks_bidirectional: true,
        alarms_enabled: true,
        ics_feed_urls: vec![
            "https://example.org/święta.ics".to_owned(),
            " https://example.org/święta.ics ".to_owned(),
            String::new(),
        ],
        extra_accounts: vec![work, off],
        ..PersistedCalDavConfig::default()
    };
    let ids = sync_store_settings_from_config(&mut store, &cfg).unwrap();
    assert_eq!(ids, vec!["c-events", "c-events-praca"]);
    let settings = store.settings();
    let primary = settings.calendar("c-events").unwrap();
    assert_eq!(primary.url, "https://dav.example.org/cal/jan/");
    assert_eq!(primary.name, "CalDAV");
    // Tasks in the same collection as the events.
    assert!(primary.sync_tasks);
    assert_eq!(primary.task_page, DEFAULT_CALDAV_TASK_PAGE);
    assert!(primary.alarms);
    assert!(settings.calendar("c-tasks").is_none());
    let primary_account = settings.account("a-primary").unwrap();
    assert_eq!(primary_account.server, "https://dav.example.org/cal/jan");
    assert!(
        primary_account
            .addresses
            .contains(&"jan@example.org".to_owned())
    );

    let work_events = settings.calendar("c-events-praca").unwrap();
    assert_eq!(work_events.name, "Kalendarz pracy");
    assert!(!work_events.sync_tasks);
    let work_tasks = settings.calendar("c-tasks-praca").unwrap();
    assert_eq!(work_tasks.url, "https://praca.example.org/zadania/");
    assert_eq!(work_tasks.name, "Konto praca Tasks");
    assert_eq!(work_tasks.components, vec!["VTODO".to_owned()]);
    assert!(!work_tasks.show_events);
    assert!(settings.calendar("c-events-wyłączone").is_none());
    assert!(settings.account("wyłączone").is_none());

    assert_eq!(
        settings.subscriptions.len(),
        1,
        "duplicate feed URLs collapse"
    );
    let sub = &settings.subscriptions[0];
    assert!(sub.id.starts_with("s-") && sub.id.len() == 14, "{}", sub.id);
    assert!(sub.alarms);

    // The default calendar for a new event is the primary one; a renamed calendar keeps its
    // name, colour and read-only flag across a re-sync.
    assert_eq!(
        resolve_target_calendar(&settings, "").unwrap().id,
        "c-events"
    );
    let mut renamed = settings.clone();
    for c in &mut renamed.calendars {
        if c.id == "c-events" {
            c.name = "Mój kalendarz ąę".to_owned();
            c.color = "#ff8800".to_owned();
            c.read_only = true;
        }
    }
    assert!(store.save_settings(&renamed));
    let mut state = store.state("c-events-praca");
    state.ctag = "ctag-1".to_owned();
    assert!(store.save_state("c-events-praca", &state));

    let mut cfg2 = cfg.clone();
    cfg2.extra_accounts.clear();
    cfg2.ics_feed_urls.clear();
    assert_eq!(
        sync_store_settings_from_config(&mut store, &cfg2).unwrap(),
        vec!["c-events"]
    );
    let settings = store.settings();
    let primary = settings.calendar("c-events").unwrap();
    assert_eq!(primary.name, "Mój kalendarz ąę");
    assert_eq!(primary.color, "#ff8800");
    assert!(primary.read_only);
    assert!(settings.calendar("c-events-praca").is_none());
    assert!(settings.subscriptions.is_empty());
    assert_eq!(
        store.state("c-events-praca"),
        CalendarState::default(),
        "forgotten"
    );
    // With the only event calendar read-only, nothing is writable by default.
    assert!(resolve_target_calendar(&settings, "").is_err());

    // A bad feed address fails the whole update and leaves the settings as they were.
    let mut bad = cfg2.clone();
    bad.ics_feed_urls = vec!["ftp://example.org/x.ics".to_owned()];
    assert!(sync_store_settings_from_config(&mut store, &bad).is_err());
    assert_eq!(store.settings(), settings);
}

#[test]
fn sync_store_settings_puts_tasks_in_the_calendar_when_both_urls_match() {
    let dir = tempfile::tempdir().unwrap();
    let store_dir = dir.path().join("calendars").join("v");
    let mut store = CalendarStore::new(&store_dir.to_string_lossy(), Rc::new(StdFiles));
    let cfg = PersistedCalDavConfig {
        server_url: "https://dav.example.org".to_owned(),
        calendar_url: "https://dav.example.org/cal/jan/osobisty".to_owned(),
        task_list_url: "https://dav.example.org/cal/jan/osobisty/".to_owned(),
        sync_tasks_bidirectional: true,
        ..PersistedCalDavConfig::default()
    };
    assert_eq!(
        sync_store_settings_from_config(&mut store, &cfg).unwrap(),
        vec!["c-events"]
    );
    let settings = store.settings();
    assert_eq!(settings.calendars.len(), 1);
    assert!(settings.calendars[0].sync_tasks);
    assert_eq!(settings.calendars[0].task_page, DEFAULT_CALDAV_TASK_PAGE);
    assert!(settings.calendar("c-tasks").is_none());
}

#[test]
fn format_caldav_error_maps_codes() {
    let e = |code, status, message: &str| WebDavError {
        code,
        status,
        message: message.to_owned(),
        url: String::new(),
    };
    use WebDavErrorCode as C;
    assert!(format_caldav_error(&e(C::Auth, 401, "")).contains("(401)"));
    assert!(format_caldav_error(&e(C::Forbidden, 403, "")).contains("(403)"));
    assert!(format_caldav_error(&e(C::NotFound, 404, "")).contains("(404)"));
    assert_eq!(
        format_caldav_error(&e(C::Timeout, 0, "")),
        "CalDAV connection timed out"
    );
    assert_eq!(
        format_caldav_error(&e(C::Parse, 200, "")),
        "Server did not return a valid CalDAV / iCalendar response"
    );
    assert_eq!(
        format_caldav_error(&e(C::Network, 0, "")),
        "Network error: unable to reach CalDAV server"
    );
    assert_eq!(
        format_caldav_error(&e(C::Network, 0, "odmowa połączenia")),
        "Network error: odmowa połączenia"
    );
    assert_eq!(
        format_caldav_error(&e(C::Server, 503, "")),
        "CalDAV error (HTTP 503)"
    );
    assert_eq!(
        format_caldav_error(&e(C::Locked, 423, "zablokowane")),
        "zablokowane"
    );
}
