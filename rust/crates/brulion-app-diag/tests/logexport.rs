//! Ports `tests/app/diag/tst_diag_logexport.cpp` (header, file name, clipboard cap, controller
//! without logger, full controller export & redaction path) plus Android, WebAssembly, and
//! desktop action edge cases.

use std::rc::Rc;

use brulion_app_diag::testing::{FakeDiagHost, MemoryLogFiles};
use brulion_app_diag::{
    DEFAULT_CLIPBOARD_CAP_BYTES, DETAILED_FILE_BYTES, DownloadResult, ExportInfo, LocalTime,
    LogController, LogControllerEvent, LogModel, LoggerSource, NORMAL_FILE_BYTES, PlatformKind,
    cap_for_clipboard, export_header, format_utc_offset, local_file_url, suggested_file_name,
};
use brulion_log::{Level, Logger, LoggerOptions, SecretRegistry, parse_time};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("tzdb")
}

fn sample_info() -> ExportInfo {
    ExportInfo {
        version: "0.2.1".to_owned(),
        device: "Android 15, arm64".to_owned(),
        qt_version: "6.11.2".to_owned(),
        created: LocalTime::new(
            DateTime::from_parts(Date::constant(2026, 10, 18), Time::constant(14, 5, 12, 0)),
            2 * 3600,
        ),
        detailed: false,
        recent_syncs: vec!["#43 2026-10-18 14:03 · scheduled · No changes · 1.1 s".to_owned()],
    }
}

fn fresh_registry() -> &'static SecretRegistry {
    Box::leak(Box::new(SecretRegistry::new()))
}

#[test]
fn header() {
    let lines = export_header(&sample_info());
    assert_eq!(lines[0], "Brulion — event log");
    assert_eq!(lines[1], "Version 0.2.1 · Android 15, arm64 · Qt 6.11.2");
    assert_eq!(
        lines[2],
        "Created 2026-10-18 14:05:12 (UTC+02:00) · detail: normal"
    );
    let all = lines.join("\n");
    assert!(
        all.contains(
            "Does not contain: passwords, app passwords, tokens, cookies or note contents"
        )
    );
    assert!(all.contains("names and paths of the notes"));
    assert!(
        all.ends_with("Recent syncs:\n  #43 2026-10-18 14:03 · scheduled · No changes · 1.1 s")
    );

    let mut detailed = sample_info();
    detailed.detailed = true;
    detailed.recent_syncs.clear();
    let detailed_lines = export_header(&detailed);
    assert!(detailed_lines[2].ends_with("detail: detailed"));
    assert!(!detailed_lines.join("\n").contains("Recent syncs"));

    // Negative and fractional UTC offsets.
    assert_eq!(format_utc_offset(0), "UTC+00:00");
    assert_eq!(format_utc_offset(-5 * 3600), "UTC-05:00");
    assert_eq!(format_utc_offset(5 * 3600 + 30 * 60), "UTC+05:30");
    assert_eq!(format_utc_offset(-3 * 3600 - 30 * 60), "UTC-03:30");
}

#[test]
fn file_name() {
    let dt = DateTime::from_parts(Date::constant(2026, 10, 18), Time::constant(14, 3, 0, 0));
    assert_eq!(
        suggested_file_name(dt),
        "brulion-event-log-2026-10-18-1403.txt"
    );
}

#[test]
fn clipboard_cap() {
    let mut text = String::from("Nagłówek\nDruga linia\n----\n");
    for i in 0..2000 {
        text.push_str(&format!(
            "2026-10-18 14:00:{:02}.000\tI\tbrulion.sync\twpis {i} zażółć\n\tciąg dalszy\n",
            i % 60
        ));
    }
    assert_eq!(
        cap_for_clipboard("krótki", DEFAULT_CLIPBOARD_CAP_BYTES),
        "krótki"
    );
    let capped = cap_for_clipboard(&text, 4096);
    assert!(capped.len() <= 4096);
    assert!(capped.starts_with("Nagłówek\nDruga linia\n----\n(older entries left out"));
    assert!(capped.ends_with("wpis 1999 zażółć\n\tciąg dalszy\n"));
    // Never starts in the middle of an entry or on a continuation line.
    let lines: Vec<&str> = capped.split('\n').collect();
    assert!(
        lines[4].starts_with("2026-10-18 "),
        "got line: {:?}",
        lines[4]
    );

    // Without a header separator and with a tiny cap: emits note without panicking.
    let tiny = cap_for_clipboard("linia 1 zażółć\nlinia 2 gęślą\n", 10);
    assert!(tiny.starts_with("(older entries left out"));
}

#[test]
fn controller_without_logger() {
    let host = Rc::new(FakeDiagHost::new());
    let mut logs = LogController::new(None, host);
    assert!(!logs.available());
    assert!(!logs.copy(None));
    assert_eq!(logs.export_text(), "");
    assert!(!logs.detailed());
    logs.set_detailed(true); // nothing to switch
    assert!(!logs.detailed());
    assert!(logs.actions().contains(&"copy"));
    assert!(!logs.actions().contains(&"openFolder"));
    assert_eq!(logs.location(), "");
}

#[test]
fn controller_export() {
    let zone = warsaw();
    let now_ms = parse_time("2026-10-18 14:03:00.000", &zone).expect("stamp");
    let reg = fresh_registry();
    let secret = "Zażółć-Gęślą-Jaźń-42!";
    reg.add(secret);

    let files = MemoryLogFiles::new();
    let logger = Logger::with_registry(
        LoggerOptions {
            session_info: "tst".to_owned(),
            pid: 123,
            zone: zone.clone(),
            ..LoggerOptions::default()
        },
        Some(files),
        now_ms,
        reg,
    );
    let source = Rc::new(LoggerSource::new(
        logger,
        "/tmp/brulion-logs".to_owned(),
        zone,
        now_ms,
    ));
    source.append(
        Level::Warning,
        "brulion.sync",
        &format!("PUT https://jan:{secret}@chmura.example.pl/x.md failed"),
    );
    source.append(
        Level::Info,
        "brulion.net",
        "Authorization: Basic amFuOnRham5l",
    );

    let host = Rc::new(FakeDiagHost::new());
    host.now.set(LocalTime::new(
        DateTime::from_parts(Date::constant(2026, 10, 18), Time::constant(14, 3, 0, 0)),
        2 * 3600,
    ));
    *host.recent_syncs.borrow_mut() = vec!["#7 ok".to_owned()];

    let mut logs = LogController::new(Some(source.clone()), host.clone());
    assert!(logs.available());
    assert_eq!(logs.problem_count(), 1);
    assert_eq!(logs.actions(), vec!["copy", "saveAs", "openFolder"]);

    logs.set_detailed(true);
    assert!(logs.detailed());
    assert_eq!(host.persisted_verbosity.borrow().as_slice(), &["detailed"]);
    assert_eq!(
        source.with_logger_mut(|l| l.max_file_bytes()),
        DETAILED_FILE_BYTES
    );
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::DetailedChanged]
    );

    logs.set_detailed(false);
    assert_eq!(
        host.persisted_verbosity.borrow().as_slice(),
        &["detailed", "normal"]
    );
    assert_eq!(
        source.with_logger_mut(|l| l.max_file_bytes()),
        NORMAL_FILE_BYTES
    );
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::DetailedChanged]
    );

    assert_eq!(
        logs.suggested_file_name(),
        "brulion-event-log-2026-10-18-1403.txt"
    );
    assert!(
        logs.suggested_save_file_path()
            .ends_with("/brulion-event-log-2026-10-18-1403.txt")
    );
    assert!(
        logs.suggested_save_file_url()
            .ends_with("/brulion-event-log-2026-10-18-1403.txt")
    );

    let text = logs.export_text();
    assert!(text.starts_with("Brulion — event log\n"));
    assert!(text.contains("  #7 ok\n----\n"));
    assert!(text.contains("https://***@chmura.example.pl/x.md"));
    assert!(!text.contains(secret));
    assert!(!text.contains("amFuOnRham5l"));

    // Saving to a file: the same redacted text.
    let target = local_file_url("/tmp/eksport.txt");
    assert!(logs.save_to(&target));
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Done("Saved the event log.".to_owned())]
    );
    let saved_bytes = host
        .written_urls
        .borrow()
        .get(&target)
        .expect("written")
        .clone();
    let saved_text = String::from_utf8(saved_bytes).expect("utf8");
    assert!(!saved_text.contains(secret));
    assert!(saved_text.contains("Does not contain"));

    // Failing save emits Failed.
    let bad_target = local_file_url("/tmp/plik/eksport.txt");
    host.fail_write_urls
        .borrow_mut()
        .insert(bad_target.clone(), "Not a directory".to_owned());
    assert!(!logs.save_to(&bad_target));
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Failed(
            "Could not save the event log: Not a directory".to_owned()
        )]
    );

    // Clipboard: everything, or what a filtered model shows.
    assert!(logs.copy(None));
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Done("Copied the event log.".to_owned())]
    );
    let clip = host.clipboard_text.borrow().clone().expect("clipboard");
    assert!(!clip.contains(secret));
    assert!(clip.contains("----\n"));

    let mut model = LogModel::with_logger(source.clone());
    model.set_group("net");
    assert!(logs.copy(Some(&model)));
    let model_clip = host.clipboard_text.borrow().clone().expect("clipboard");
    assert!(model_clip.contains("Authorization: ***"));
    assert!(!model_clip.contains("chmura.example.pl"));
    let _ = logs.take_events();

    // copy_text writes without emitting toast.
    assert!(logs.copy_text("linia zażółć"));
    assert_eq!(
        host.clipboard_text.borrow().as_deref(),
        Some("linia zażółć")
    );
    assert!(logs.take_events().is_empty());

    // open_folder emits local file URL.
    logs.open_folder();
    assert_eq!(
        host.opened_folders.borrow().as_slice(),
        &["file:///tmp/brulion-logs"]
    );

    // Clear resets counts and clears entries.
    logs.clear();
    let events = logs.take_events();
    assert!(events.contains(&LogControllerEvent::CountsChanged));
    assert!(events.contains(&LogControllerEvent::Done(
        "The event log was cleared.".to_owned()
    )));
    assert_eq!(logs.problem_count(), 0);
    assert!(!logs.export_text().contains("chmura"));
}

#[test]
fn android_and_wasm_actions_and_clipboard_errors() {
    let zone = warsaw();
    let now_ms = parse_time("2026-10-18 14:03:00.000", &zone).expect("stamp");
    let logger = Logger::with_registry(
        LoggerOptions {
            session_info: "tst".to_owned(),
            zone: zone.clone(),
            ..LoggerOptions::default()
        },
        None::<MemoryLogFiles>,
        now_ms,
        fresh_registry(),
    );
    let source = Rc::new(LoggerSource::new(logger, String::new(), zone, now_ms));

    // Android platform.
    let host = Rc::new(FakeDiagHost::new());
    host.platform.set(PlatformKind::Android);
    host.now.set(LocalTime::new(
        DateTime::from_parts(Date::constant(2026, 10, 18), Time::constant(14, 3, 0, 0)),
        2 * 3600,
    ));
    let mut logs = LogController::new(Some(source.clone()), host.clone());
    assert_eq!(logs.location(), "");
    assert_eq!(logs.actions(), vec!["copy", "share", "downloads", "saveAs"]);

    // Share succeeds.
    assert!(logs.share());
    assert_eq!(host.shares.borrow().len(), 1);
    assert_eq!(host.shares.borrow()[0].mime, "text/plain");
    assert_eq!(host.shares.borrow()[0].subject, "Brulion — event log");

    // Share prepare failure.
    host.fail_prepare_share.set(true);
    assert!(!logs.share());
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Failed(
            "Could not prepare the event log for sharing.".to_owned()
        )]
    );
    host.fail_prepare_share.set(false);

    // Share sheet open failure.
    host.share_succeeds.set(false);
    assert!(!logs.share());
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Failed(
            "Could not open the share menu.".to_owned()
        )]
    );

    // MediaStore save succeeds.
    assert!(logs.save_to_downloads());
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Done(
            "Saved “brulion-event-log-2026-10-18-1403.txt” in Downloads.".to_owned()
        )]
    );

    // MediaStore unsupported (Android 9 fallback).
    *host.download_result.borrow_mut() = DownloadResult {
        ok: false,
        unsupported: true,
        name: String::new(),
        error: String::new(),
    };
    assert!(logs.save_to_downloads());
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Done(
            "Saved “brulion-event-log-2026-10-18-1403.txt” in Downloads.".to_owned()
        )]
    );

    // MediaStore error.
    *host.download_result.borrow_mut() = DownloadResult {
        ok: false,
        unsupported: false,
        name: String::new(),
        error: "permission denied".to_owned(),
    };
    assert!(!logs.save_to_downloads());
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Failed(
            "Could not save the event log: permission denied".to_owned()
        )]
    );

    // Clipboard unavailable.
    host.clipboard_available.set(false);
    assert!(!logs.copy(None));
    assert_eq!(
        logs.take_events(),
        vec![LogControllerEvent::Failed(
            "The clipboard is not available.".to_owned()
        )]
    );

    // WebAssembly platform.
    host.platform.set(PlatformKind::Wasm);
    assert_eq!(logs.actions(), vec!["copy", "download"]);
    assert!(!logs.share());
    assert!(!logs.save_to_downloads());
    logs.download();
    assert_eq!(host.browser_downloads.borrow().len(), 1);
    assert_eq!(
        host.browser_downloads.borrow()[0].file_name,
        "brulion-event-log-2026-10-18-1403.txt"
    );
}
