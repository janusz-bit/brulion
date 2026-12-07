//! Polish catalog translations for `brulion-app-diag` (ports `TestDiagLogExport::headerPolish`
//! and verifies Polish file name, clipboard note, and controller toasts in their own test binary
//! because `brulion_tr::set_translator` is process-global).

use std::rc::Rc;
use std::sync::Arc;

use brulion_app_diag::testing::{FakeDiagHost, MemoryLogFiles};
use brulion_app_diag::{
    ExportInfo, LocalTime, LogController, LogControllerEvent, LoggerSource, cap_for_clipboard,
    export_header, suggested_file_name,
};
use brulion_log::{Logger, LoggerOptions, SecretRegistry, parse_time};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

fn polish_translator(context: &str, text: &str, _disambiguation: &str) -> Option<String> {
    let translated = match (context, text) {
        ("brulion::diag::LogExport", "Brulion — event log") => "Brulion — rejestr zdarzeń",
        ("brulion::diag::LogExport", "Version %1 · %2 · Qt %3") => "Wersja %1 · %2 · Qt %3",
        ("brulion::diag::LogExport", "Created %1 (%2) · detail: %3") => {
            "Utworzono %1 (%2) · szczegółowość: %3"
        }
        ("brulion::diag::LogExport", "detailed") => "szczegółowa",
        ("brulion::diag::LogExport", "normal") => "normalna",
        (
            "brulion::diag::LogExport",
            "Contains: the Nextcloud server address and user name, names and paths of the notes that changes and errors concern, the notebook folder, device and app versions.",
        ) => {
            "Zawiera: adres serwera i nazwę użytkownika Nextcloud, nazwy i ścieżki notatek, których dotyczą zmiany i błędy, folder notatnika, wersje urządzenia i aplikacji."
        }
        (
            "brulion::diag::LogExport",
            "Does not contain: passwords, app passwords, tokens, cookies or note contents — Brulion removes them before anything is written to the log.",
        ) => {
            "Nie zawiera: haseł, haseł aplikacji, tokenów, ciasteczek ani treści notatek — Brulion usuwa je, zanim cokolwiek trafi do rejestru."
        }
        (
            "brulion::diag::LogExport",
            "The log stays on this device; Brulion never sends it anywhere.",
        ) => "Rejestr zostaje na tym urządzeniu; Brulion nigdy go nigdzie nie wysyła.",
        ("brulion::diag::LogExport", "Recent syncs:") => "Ostatnie synchronizacje:",
        ("brulion::diag::LogExport", "brulion-event-log") => "brulion-rejestr-zdarzen",
        (
            "brulion::diag::LogExport",
            "(older entries left out — use “Save” or “Share” for the whole log)",
        ) => "(starsze wpisy pominięto — cały rejestr: „Zapisz” albo „Udostępnij”)",
        ("brulion::diag::LogController", "Copied the event log.") => "Skopiowano rejestr zdarzeń.",
        ("brulion::diag::LogController", "The event log was cleared.") => {
            "Wyczyszczono rejestr zdarzeń."
        }
        _ => return None,
    };
    Some(translated.to_owned())
}

#[test]
fn header_file_name_and_controller_in_polish() {
    brulion_tr::set_translator(Some(Arc::new(polish_translator)));

    let dt = DateTime::from_parts(Date::constant(2026, 10, 18), Time::constant(14, 5, 12, 0));
    let info = ExportInfo {
        version: "0.2.1".to_owned(),
        device: "Android 15, arm64".to_owned(),
        qt_version: "6.11.2".to_owned(),
        created: LocalTime::new(dt, 2 * 3600),
        detailed: false,
        recent_syncs: vec!["#43 ok".to_owned()],
    };
    let all = export_header(&info).join("\n");
    assert!(all.starts_with("Brulion — rejestr zdarzeń"), "{all}");
    assert!(all.contains("Nie zawiera"));
    assert!(all.contains("haseł"));
    assert!(all.contains("Ostatnie synchronizacje:\n  #43 ok"));

    assert_eq!(
        suggested_file_name(DateTime::from_parts(
            Date::constant(2026, 10, 18),
            Time::constant(14, 3, 0, 0),
        )),
        "brulion-rejestr-zdarzen-2026-10-18-1403.txt"
    );

    let capped = cap_for_clipboard(
        "Nagłówek\n----\n2026-10-18 14:00:00.000\tI\tbrulion.app\tzażółć\n",
        10,
    );
    assert!(
        capped.contains("(starsze wpisy pominięto — cały rejestr: „Zapisz” albo „Udostępnij”)")
    );

    let zone = TimeZone::get("Europe/Warsaw").expect("tzdb");
    let now_ms = parse_time("2026-10-18 14:03:00.000", &zone).expect("stamp");
    let reg = Box::leak(Box::new(SecretRegistry::new()));
    let logger = Logger::with_registry(
        LoggerOptions {
            session_info: "tst".to_owned(),
            zone: zone.clone(),
            ..LoggerOptions::default()
        },
        None::<MemoryLogFiles>,
        now_ms,
        reg,
    );
    let source = Rc::new(LoggerSource::new(logger, String::new(), zone, now_ms));
    let host = Rc::new(FakeDiagHost::new());
    let mut controller = LogController::new(Some(source), host);
    assert!(controller.copy(None));
    assert_eq!(
        controller.take_events(),
        vec![LogControllerEvent::Done(
            "Skopiowano rejestr zdarzeń.".to_owned()
        )]
    );
    controller.clear();
    assert!(controller.take_events().contains(&LogControllerEvent::Done(
        "Wyczyszczono rejestr zdarzeń.".to_owned()
    )));

    brulion_tr::set_translator(None);
}
