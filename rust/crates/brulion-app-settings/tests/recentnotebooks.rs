//! Port of `tests/app/shell/tst_recentnotebooks.cpp`: `is_under`, `default_temporary_roots`,
//! `display_path`, `last_opened_text` (EN/PL), `probe`, `rows_follow_the_settings`,
//! `missing_folder_is_marked_and_removed_on_request` (with incremental `RowsRemoved`),
//! `vanished_temporary_folder_leaves`, `folder_that_does_not_answer_is_unreachable`,
//! `assumed_available_is_not_checked`, and `malformed_stored_entries`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_app_settings::{
    AppSettings, MemoryEnv, MemorySecrets, MemorySettings, RecentEvent, RecentNotebooks,
    SettingValue, SettingsStore, SharedEnv, SharedSecrets, SharedSettings, default_temporary_roots,
    display_path, display_path_for, is_under, is_under_with_case, last_opened_text, probe,
};
use brulion_dates::UiLocale;
use jiff::civil::{Date, DateTime, Time};

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("brulion-recent-{label}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn folder(&self, name: &str) -> String {
        let p = self.path.join(name);
        fs::create_dir_all(&p).expect("create folder");
        brulion_qt::clean_path(&p.to_string_lossy().replace('\\', "/"))
    }

    fn file_path(&self, name: &str) -> String {
        let p = self.path.join(name);
        brulion_qt::clean_path(&p.to_string_lossy().replace('\\', "/"))
    }

    fn path_str(&self) -> String {
        brulion_qt::clean_path(&self.path.to_string_lossy().replace('\\', "/"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn missing_outside_temp(name: &str) -> String {
    format!("/brulion-test-missing-{}/{name}", std::process::id())
}

fn run_sync_probes(model: &mut RecentNotebooks, settings: &mut AppSettings) {
    let requests = model.refresh();
    for req in requests {
        let result = probe(&req.path);
        model.answer(settings, &req.path, req.generation, result);
    }
}

#[test]
fn is_under_cases() {
    let tmp = svec(&["/tmp", "/var/tmp"]);
    let cases = [
        ("/tmp/claude-1000/scratchpad/vault", tmp.clone(), true),
        ("/tmp", tmp.clone(), true),
        ("/tmp/zeszyt/", tmp.clone(), true),
        ("/tmp/../home/ala/Notatki", tmp.clone(), false),
        ("/tmpfiles/zeszyt", tmp.clone(), false),
        ("/var/tmp/żółw", tmp.clone(), true),
        ("/home/ala/Notatki", tmp.clone(), false),
        ("", tmp.clone(), false),
        ("/tmp/x", vec![], false),
        ("/home/ala", svec(&["/"]), false),
    ];
    for (path, roots, expected) in cases {
        assert_eq!(is_under(path, &roots), expected, "path={path}");
    }
    // Windows backslash & case-insensitive semantics (testable on every OS).
    assert!(is_under_with_case(
        r"C:\Users\Ala\AppData\Local\Temp\zeszyt",
        &svec(&["c:/users/ala/AppData/Local/Temp"]),
        true
    ));
}

#[test]
fn default_temporary_roots_contains_system_temp() {
    let roots = default_temporary_roots();
    let temp = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    assert!(is_under(&format!("{temp}/zeszyt"), &roots));
    if let Ok(home) = std::env::var("HOME") {
        let home_clean = home.replace('\\', "/");
        assert!(
            !is_under(&format!("{home_clean}/Dokumenty/zeszyt"), &roots)
                || is_under(&home_clean, &roots)
        );
    }
}

#[test]
fn display_path_cases() {
    let cases = [
        (
            "/home/ala/Dokumenty/Żółty zeszyt",
            "/home/ala",
            "~/Dokumenty/Żółty zeszyt",
        ),
        ("/home/ala", "/home/ala/", "~"),
        ("/home/alan/Notatki", "/home/ala", "/home/alan/Notatki"),
        (
            "/media/ala/PENDRIVE/Zeszyt",
            "/home/ala",
            "/media/ala/PENDRIVE/Zeszyt",
        ),
        ("/home/ala/Notatki", "", "/home/ala/Notatki"),
        ("/Notatki", "/", "/Notatki"),
        ("/home/ala//Notatki/./", "/home/ala", "~/Notatki"),
    ];
    for (path, home, expected) in cases {
        let native = if cfg!(windows) {
            expected.replace('/', "\\")
        } else {
            expected.to_owned()
        };
        assert_eq!(display_path(path, home), native);
    }
    assert_eq!(
        display_path_for(r"C:\Users\Ala\Notatki", "c:/users/ala", true),
        r"~\Notatki"
    );
}

#[test]
fn last_opened_text_cases() {
    let today = Date::constant(2026, 11, 20);
    let now = Some(DateTime::from_parts(today, Time::constant(18, 30, 0, 0)));
    let dt = |y, m, d, h, min, s| {
        Some(DateTime::from_parts(
            Date::new(y, m, d).unwrap(),
            Time::new(h, min, s, 0).unwrap(),
        ))
    };
    let cases = [
        (dt(2026, 11, 20, 8, 12, 0), UiLocale::English, "Today 08:12"),
        (dt(2026, 11, 20, 8, 12, 0), UiLocale::Polish, "Dziś 08:12"),
        (
            dt(2026, 11, 19, 17, 40, 59),
            UiLocale::English,
            "Yesterday 17:40",
        ),
        (
            dt(2026, 11, 19, 17, 40, 0),
            UiLocale::Polish,
            "Wczoraj 17:40",
        ),
        (dt(2026, 11, 13, 9, 0, 0), UiLocale::English, "Fri, Nov 13"),
        (dt(2026, 11, 13, 9, 0, 0), UiLocale::Polish, "Pt 13 lis"),
        (dt(2025, 10, 17, 9, 0, 0), UiLocale::English, "Oct 17, 2025"),
        (dt(2025, 10, 17, 9, 0, 0), UiLocale::Polish, "17 paź 2025"),
        (dt(2026, 11, 21, 7, 0, 0), UiLocale::Polish, "Sob 21 lis"),
        (None, UiLocale::English, ""),
    ];
    for (when, locale, expected) in cases {
        assert_eq!(last_opened_text(when, now, locale), expected);
    }
}

#[test]
fn probe_filesystem() {
    let tmp = TempDir::new("probe");
    assert_eq!(probe(&tmp.folder("jest")), "available");
    assert_eq!(probe(&tmp.file_path("nie ma")), "missing");
    let file = tmp.file_path("plik.md");
    fs::write(&file, "hi").expect("write file");
    assert_eq!(probe(&file), "missing"); // a file is no notebook
    assert_eq!(probe(""), "missing");
}

#[test]
fn rows_follow_the_settings() {
    let tmp = TempDir::new("rows");
    let mut s = AppSettings::in_memory();
    let older = tmp.folder("Praca/Notatki zespołu");
    let newer = tmp.folder("Dokumenty/Brulion");
    let opened = DateTime::from_parts(Date::constant(2026, 11, 20), Time::constant(10, 0, 0, 0));
    let clock_now = Some(DateTime::from_parts(
        Date::constant(2026, 11, 20),
        Time::constant(23, 59, 0, 0),
    ));
    s.add_recent_vault(&older, Some(opened));
    s.add_recent_vault(&newer, Some(opened));

    let mut m = RecentNotebooks::new(&s);
    m.set_language("pl");
    assert_eq!(m.count(), 2);
    // Nothing checked before refresh().
    assert_eq!(m.availability(&newer), "");
    assert!(m.checking());

    run_sync_probes(&mut m, &mut s);
    assert_eq!(m.row(0).unwrap().path, newer);
    assert_eq!(m.row_name(0).as_deref(), Some("Brulion"));
    assert_eq!(m.row_name(1).as_deref(), Some("Notatki zespołu"));
    assert!(
        m.row_last_opened_text(0, clock_now)
            .unwrap()
            .starts_with("Dziś ")
    );
    assert!(m.row(0).unwrap().temporary);
    assert_eq!(m.availability(&newer), "available");
    assert_eq!(m.availability(&older), "available");
    assert!(!m.checking());
    assert_eq!(m.unavailable_count(), 0);
    assert_eq!(m.availability("/nie/ma/takiego"), "");
    assert_eq!(m.index_of(&format!("{newer}/")), Some(0));

    // Re-opening moves a notebook to the top without changing count or forgetting known state.
    let _ = m.take_events();
    s.add_recent_vault(&older, Some(opened));
    m.reload(&s);
    assert_eq!(m.row(0).unwrap().path, older);
    assert!(!m.take_events().contains(&RecentEvent::CountChanged));
    assert_eq!(m.availability(&older), "available");

    m.set_language("en");
    assert!(
        m.row_last_opened_text(0, clock_now)
            .unwrap()
            .starts_with("Today ")
    );
    m.set_home(tmp.path_str());
    let expected_shown = if cfg!(windows) {
        r"~\Praca\Notatki zespołu"
    } else {
        "~/Praca/Notatki zespołu"
    };
    assert_eq!(m.row_display_path(0).as_deref(), Some(expected_shown));
}

#[test]
fn missing_folder_is_marked_and_removed_on_request() {
    let tmp = TempDir::new("missing");
    let mut s = AppSettings::in_memory();
    let kept = tmp.folder("istniejący");
    let usb = missing_outside_temp("Zeszyt na wyjazd");
    let last = tmp.folder("ostatni");
    s.add_recent_vault(&kept, None);
    s.add_recent_vault(&usb, None);
    s.add_recent_vault(&last, None);

    let mut m = RecentNotebooks::new(&s);
    run_sync_probes(&mut m, &mut s);
    assert!(!m.is_temporary(&usb));
    assert!(!m.checking());
    assert_eq!(m.availability(&usb), "missing");
    assert_eq!(m.availability(&kept), "available");
    assert_eq!(m.unavailable_count(), 1);
    assert_eq!(m.count(), 3);
    assert_eq!(m.drop_vanished_temporary(&mut s), 0);
    assert_eq!(m.count(), 3);

    // "Remove from list": incremental RowsRemoved, no ModelReset.
    let _ = m.take_events();
    m.remove(&mut s, &usb);
    let events = m.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, RecentEvent::RowsRemoved { first: 1, last: 1 }))
            .count(),
        1
    );
    assert!(!events.contains(&RecentEvent::ModelReset));
    assert_eq!(m.count(), 2);
    assert_eq!(s.recent_vaults().len(), 2);
    assert_eq!(m.availability(&kept), "available");
    assert_eq!(m.unavailable_count(), 0);

    m.remove(&mut s, "/nie/ma/na/liście");
    assert_eq!(m.count(), 2);
    assert!(m.take_events().is_empty());
}

#[test]
fn vanished_temporary_folder_leaves() {
    let tmp = TempDir::new("vanished");
    let mut s = AppSettings::in_memory();
    let kept = tmp.folder("zostaje");
    let gone = tmp.folder("znika");
    s.add_recent_vault(&kept, None);
    s.add_recent_vault(&gone, None);

    {
        let mut m = RecentNotebooks::new(&s);
        run_sync_probes(&mut m, &mut s);
        assert!(!m.checking());
        fs::remove_dir_all(&gone).expect("remove gone");
        assert!(m.is_temporary(&gone));
        assert_eq!(m.drop_vanished_temporary(&mut s), 1);
        assert_eq!(m.count(), 1);
        assert_eq!(m.row(0).unwrap().path, kept);
    }

    // Found missing by a probe: dropped instead of marked.
    let later = tmp.folder("znika później");
    s.add_recent_vault(&later, None);
    let mut m = RecentNotebooks::new(&s);
    run_sync_probes(&mut m, &mut s);
    assert_eq!(m.count(), 2);
    fs::remove_dir_all(&later).expect("remove later");
    run_sync_probes(&mut m, &mut s);
    assert_eq!(m.count(), 1);
    assert_eq!(s.recent_vaults().len(), 1);

    // mark_missing() drops temporary folders too.
    let third = tmp.folder("trzeci");
    s.add_recent_vault(&third, None);
    m.reload(&s);
    fs::remove_dir_all(&third).expect("remove third");
    m.mark_missing(&mut s, &third);
    assert_eq!(m.index_of(&third), None);
}

#[test]
fn folder_that_does_not_answer_is_unreachable_until_it_answers() {
    let tmp = TempDir::new("hanging");
    let mut s = AppSettings::in_memory();
    let share = missing_outside_temp("udział sieciowy");
    let local = tmp.folder("lokalny");
    s.add_recent_vault(&local, None);
    s.add_recent_vault(&share, None);

    let mut m = RecentNotebooks::new(&s);
    m.set_timeout(50);
    let reqs = m.refresh();
    assert_eq!(reqs.len(), 2);
    let share_req = reqs.iter().find(|r| r.path == share).unwrap().clone();
    let local_req = reqs.iter().find(|r| r.path == local).unwrap().clone();

    // Local answers, share hangs past timeout.
    m.answer(&mut s, &local_req.path, local_req.generation, "available");
    m.timed_out(&mut s);
    assert_eq!(m.availability(&share), "unreachable");
    assert_eq!(m.availability(&local), "available");
    assert_eq!(m.unavailable_count(), 1);

    // Refreshing again while share is still in flight does not start a second probe for share.
    let again = m.refresh();
    assert!(again.iter().all(|r| r.path != share));
    assert_eq!(m.availability(&share), "unreachable");

    // Share finally answers with its original generation.
    m.answer(&mut s, &share_req.path, share_req.generation, "available");
    assert_eq!(m.availability(&share), "available");
    assert_eq!(m.unavailable_count(), 0);
}

#[test]
fn assumed_available_is_not_checked() {
    let mut s = AppSettings::in_memory();
    let phone = missing_outside_temp("storage/emulated/0/Brulion");
    s.add_recent_vault(&phone, None);
    let mut m = RecentNotebooks::new(&s);
    let phone_clone = phone.clone();
    m.set_assume_available(move |path| path == phone_clone);
    let reqs = m.refresh();
    assert!(reqs.is_empty());
    assert_eq!(m.availability(&phone), "available");
    assert!(!m.checking());
}

#[test]
fn malformed_stored_entries() {
    let store = SharedSettings::new();
    let secrets = SharedSecrets::default();
    let env = SharedEnv::new();
    store.with_lock(|raw| {
        let mut empty_path = BTreeMap::new();
        empty_path.insert("path".to_owned(), SettingValue::String(String::new()));
        let mut with_bad_date = BTreeMap::new();
        with_bad_date.insert(
            "path".to_owned(),
            SettingValue::String("/home/ala/Notatki/".to_owned()),
        );
        with_bad_date.insert(
            "lastOpened".to_owned(),
            SettingValue::String("wczoraj".to_owned()),
        );
        let mut root_only = BTreeMap::new();
        root_only.insert("path".to_owned(), SettingValue::String("/".to_owned()));
        raw.set(
            "vaults/recent",
            SettingValue::List(vec![
                SettingValue::Map(empty_path),
                SettingValue::String("tylko tekst".to_owned()),
                SettingValue::Int(42),
                SettingValue::Map(with_bad_date),
                SettingValue::Map(root_only),
            ]),
        );
    });
    let s = AppSettings::new(Box::new(store), Box::new(secrets), Box::new(env));
    let m = RecentNotebooks::new(&s);
    assert_eq!(m.count(), 2);
    assert_eq!(m.row(0).unwrap().path, "/home/ala/Notatki");
    assert_eq!(m.row_name(0).as_deref(), Some("Notatki"));
    assert_eq!(
        m.row_last_opened_text(
            0,
            Some(DateTime::from_parts(
                Date::constant(2026, 11, 20),
                Time::constant(10, 0, 0, 0)
            ))
        )
        .as_deref(),
        Some("")
    );
    let expected_root = if cfg!(windows) { "\\" } else { "/" };
    assert_eq!(m.row_name(1).as_deref(), Some(expected_root));
    assert!(m.row(5).is_none());
}

#[test]
fn browser_mode_marks_everything_available_immediately() {
    let mut s = AppSettings::new(
        Box::new(MemorySettings::new()),
        Box::new(MemorySecrets::default()),
        Box::new(MemoryEnv::new()),
    );
    s.add_recent_vault("/indexeddb/notatki", None);
    let mut m = RecentNotebooks::new(&s);
    m.set_on_browser(true);
    let reqs = m.refresh();
    assert!(reqs.is_empty());
    assert_eq!(m.availability("/indexeddb/notatki"), "available");
    assert!(!m.checking());
}
