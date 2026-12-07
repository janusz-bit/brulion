//! Polish translation verification for `brulion-app-calendars` (R12).
//!
//! Kept in its own integration-test binary because `brulion_tr::set_translator` is process-global.

use std::sync::Arc;

use brulion_app_calendars::{
    CalendarsState, attendees_problem_text, error_text, log_row, saving_problem_text,
    status_text_for,
};
use brulion_caldav::eventchange::EventProblem;
use brulion_caldav::store::{LogEntry, LogKind};
use brulion_dates::UiLocale;
use brulion_tr::set_translator;
use jiff::civil::{date, time};
use jiff::tz::TimeZone;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw bundled")
}

fn polish(context: &str, text: &str, _disambiguation: &str) -> Option<String> {
    if context != "brulion::shell::WorkspaceCalendars" {
        return None;
    }
    let translated = match text {
        "The server refused the user name or password." => {
            "Serwer odrzucił nazwę użytkownika albo hasło."
        }
        "Nothing was found at this address." => "Pod tym adresem nic nie znaleziono.",
        "The calendar could not be updated (%1)." => "Nie udało się zaktualizować kalendarza (%1).",
        "An event needs a title and a date." => "Wydarzenie musi mieć tytuł i datę.",
        "The server does not tell others' free/busy (no scheduling), or the account was added before Brulion asked it: add the account again." => {
            "Serwer nie podaje zajętości innych osób (brak planowania) albo konto dodano, zanim Brulion o nią pytał: dodaj konto ponownie."
        }
        "No calendars" => "Brak kalendarzy",
        "Updating calendars…" => "Aktualizowanie kalendarzy…",
        "Offline — calendars wait for the network" => "Offline — kalendarze czekają na sieć",
        "Calendars updated %1" => "Kalendarze zaktualizowano %1",
        "Calendars not updated yet" => "Kalendarzy jeszcze nie zaktualizowano",
        "Changed on both sides: “%1” — both versions kept" => {
            "Zmienione po obu stronach: „%1” — zachowano obie wersje"
        }
        "%1 received, %2 sent, %3 deleted" => "odebrano %1, wysłano %2, usunięto %3",
        _ => return None,
    };
    Some(translated.to_owned())
}

#[test]
fn polish_translations_match_catalog_context() {
    set_translator(Some(Arc::new(polish)));
    let tz = warsaw();
    let today = date(2026, 11, 20);
    let ts = date(2026, 11, 20)
        .to_datetime(time(10, 30, 0, 0))
        .to_zoned_datetime(tz.clone())
        .unwrap()
        .timestamp();

    assert_eq!(
        error_text("auth"),
        "Serwer odrzucił nazwę użytkownika albo hasło."
    );
    assert_eq!(
        error_text("not-found"),
        "Pod tym adresem nic nie znaleziono."
    );
    assert_eq!(
        error_text("dziwny-kod"),
        "Nie udało się zaktualizować kalendarza (dziwny-kod)."
    );
    assert_eq!(
        saving_problem_text(EventProblem::NoTitle),
        "Wydarzenie musi mieć tytuł i datę."
    );
    assert!(attendees_problem_text("no-outbox").contains("planowania"));

    assert_eq!(
        status_text_for(
            CalendarsState::Disabled,
            "",
            None,
            &tz,
            UiLocale::Polish,
            today
        ),
        "Brak kalendarzy"
    );
    assert_eq!(
        status_text_for(
            CalendarsState::Syncing,
            "",
            None,
            &tz,
            UiLocale::Polish,
            today
        ),
        "Aktualizowanie kalendarzy…"
    );
    assert_eq!(
        status_text_for(
            CalendarsState::Offline,
            "",
            None,
            &tz,
            UiLocale::Polish,
            today
        ),
        "Offline — kalendarze czekają na sieć"
    );
    assert_eq!(
        status_text_for(
            CalendarsState::Idle,
            "",
            Some(ts),
            &tz,
            UiLocale::Polish,
            today
        ),
        "Kalendarze zaktualizowano dziś 10:30"
    );
    assert_eq!(
        status_text_for(CalendarsState::Idle, "", None, &tz, UiLocale::Polish, today),
        "Kalendarzy jeszcze nie zaktualizowano"
    );

    let synced = log_row(
        &LogEntry {
            at: Some(ts),
            kind: LogKind::Synced,
            name: "Praca".to_owned(),
            downloaded: 2,
            uploaded: 1,
            deleted: 0,
            ..LogEntry::default()
        },
        &tz,
        UiLocale::Polish,
        today,
    );
    assert_eq!(synced.text, "odebrano 2, wysłano 1, usunięto 0");

    let conflict = log_row(
        &LogEntry {
            at: Some(ts),
            kind: LogKind::Conflict,
            name: "Zadania".to_owned(),
            code: "both".to_owned(),
            text: "Kupić żółć".to_owned(),
            ..LogEntry::default()
        },
        &tz,
        UiLocale::Polish,
        today,
    );
    assert_eq!(
        conflict.text,
        "Zmienione po obu stronach: „Kupić żółć” — zachowano obie wersje"
    );

    set_translator(None);
}
