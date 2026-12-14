//! The warnings of Todoist's token import in Polish and German: with the built-in catalog's
//! translator set, `TokenImport` hands over the downloaded export with the warnings about
//! completed tasks and their comments in the interface's language. The translator is global, so
//! these tests live in a binary of their own and take turns.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_app_io::testing::{FakeTransport, FixedClock, ManualLoop};
use brulion_app_io::tokenimport::{TokenImport, TokenImportEvent, TokenImportState, TokenService};
use brulion_sync::http::TransportResponse;
use brulion_tr::{CatalogLanguage, catalog_text, catalog_translator, set_translator};
use jiff::civil::DateTime;

static SERIAL: Mutex<()> = Mutex::new(());

const POLISH_LETTERS: &str = "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ";
const GERMAN_LETTERS: &str = "äöüßÄÖÜ";

const SYNC: &str = r#"{"sync_token":"x","user":{"joined_at":"2026-09-01T00:00:00Z"},"projects":[{"id":"p","name":"Dom"}],"items":[{"id":"i","project_id":"p","content":"Wynieść śmieci"}]}"#;
const DONE_URL: &str = "https://api.todoist.com/api/v1/tasks/completed/by_completion_date?since=2026-09-01T00:00:00Z&until=2026-10-27T09:00:01Z&limit=200";

const COMPLETED_FAILED: &str =
    "Todoist's completed tasks could not be downloaded: only the active tasks were imported.";
const COMMENTS_FAILED: &str = "Some of Todoist's comments of completed tasks could not be downloaded: the ones downloaded before were kept.";
const ARCHIVED_FAILED: &str =
    "Todoist's archived projects could not be downloaded: their completed tasks were left out.";

/// Which of Todoist's endpoints fails.
#[derive(Clone, Copy)]
enum Failing {
    Archived,
    Completed,
    Comments,
}

/// The warnings `TokenImport` hands over after a Todoist download whose `failing` endpoint
/// answers with a server error.
fn warnings_of_import(failing: Failing) -> Vec<String> {
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 10, 27, 9, 0, 0, 0),
        1_793_091_600_000,
    ));
    let loop_ = ManualLoop::new();
    let transport = FakeTransport::new(move |req| {
        let url = req.url.as_str();
        let failed = TransportResponse::with_status(503, b"Service Unavailable");
        if url == "https://api.todoist.com/api/v1/sync" {
            TransportResponse::with_status(200, SYNC.as_bytes())
        } else if url.contains("/projects/archived") {
            match failing {
                Failing::Archived => failed,
                _ => TransportResponse::with_status(200, br#"{"results":[]}"#),
            }
        } else if url == DONE_URL {
            match failing {
                Failing::Completed => failed,
                Failing::Archived => TransportResponse::with_status(200, br#"{"items":[]}"#),
                Failing::Comments => TransportResponse::with_status(
                    200,
                    r#"{"items":[{"id":"d1","project_id":"p","content":"Umyć okna — ąćęłńóśźż","completed_at":"2026-10-20T12:00:00Z","note_count":1}]}"#.as_bytes(),
                ),
            }
        } else {
            failed
        }
    });
    let transport: Rc<FakeTransport> = transport;
    let mut t = TokenImport::new(transport.cloud_host(&loop_, &clock));
    t.set_time_unit_ms(1);
    t.set_service(TokenService::Todoist);
    t.set_token("todoist-secret-token-0123456789");
    t.connect_service();
    for _ in 0..64 {
        transport.run_pending();
        loop_.run_all();
        t.poll();
        for e in t.take_events() {
            if let TokenImportEvent::Downloaded(d) = e {
                assert_eq!(t.state(), TokenImportState::Idle, "{}", t.error_text());
                return d.warnings;
            }
        }
    }
    panic!("the Todoist download never finished: {}", t.error_text());
}

/// The one warning of a download whose `failing` endpoint fails, under the catalog's translator
/// of `tag` (none for English).
fn warning_in(tag: &str, failing: Failing) -> String {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    set_translator(catalog_translator(tag));
    let warnings = warnings_of_import(failing);
    set_translator(None);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    warnings.into_iter().next().unwrap_or_default()
}

const CASES: [(Failing, &str); 3] = [
    (Failing::Archived, ARCHIVED_FAILED),
    (Failing::Completed, COMPLETED_FAILED),
    (Failing::Comments, COMMENTS_FAILED),
];

#[test]
fn todoist_warnings_stay_english_without_a_catalog() {
    for (failing, english) in CASES {
        assert_eq!(warning_in("en", failing), english);
        assert_eq!(warning_in("fr", failing), english);
    }
}

#[test]
fn todoist_completed_task_and_comment_warnings_in_polish() {
    for (failing, english) in CASES {
        let warning = warning_in("pl-PL", failing);
        assert_ne!(warning, english, "still English");
        let want = catalog_text(CatalogLanguage::Polish, "CloudMessages", english, "")
            .unwrap_or_else(|| panic!("no Polish for {english:?}"));
        assert_eq!(warning, want);
        assert!(warning.contains("Todoist"), "{warning:?}");
        assert!(
            warning.contains(|c| POLISH_LETTERS.contains(c)),
            "{warning:?}"
        );
    }
    assert_eq!(
        warning_in("pl", Failing::Completed),
        "Nie udało się pobrać ukończonych zadań z Todoist: zaimportowano tylko aktywne zadania."
    );
    assert_eq!(
        warning_in("pl", Failing::Comments),
        "Nie udało się pobrać części komentarzy do ukończonych zadań z Todoist: wcześniej pobrane zostały zachowane."
    );
}

#[test]
fn todoist_completed_task_and_comment_warnings_in_german() {
    for (failing, english) in CASES {
        let warning = warning_in("de_DE.UTF-8", failing);
        assert_ne!(warning, english, "still English");
        let want = catalog_text(CatalogLanguage::German, "CloudMessages", english, "")
            .unwrap_or_else(|| panic!("no German for {english:?}"));
        assert_eq!(warning, want);
        assert!(warning.contains("Todoist"), "{warning:?}");
        assert!(
            warning.contains(|c| GERMAN_LETTERS.contains(c)),
            "{warning:?}"
        );
    }
    assert_eq!(
        warning_in("de", Failing::Completed),
        "Die erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Nur die aktiven Aufgaben wurden importiert."
    );
    assert_eq!(
        warning_in("de", Failing::Comments),
        "Einige Kommentare zu erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Die zuvor heruntergeladenen wurden behalten."
    );
}
