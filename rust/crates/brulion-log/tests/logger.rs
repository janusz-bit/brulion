//! The rows of `tests/core/log/tst_log_logger.cpp` that are logic: the ring, collapsing
//! repeats, rate limits, concurrent writers (behind the host's mutex), the verbosity's rules,
//! the notification's work, export, clear, the rotating file with session lines, an
//! unwritable folder, earlier sessions, and a secret that never reaches the ring, the files or
//! the export. The files are an in-memory folder lent as `LogFiles`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use brulion_log::*;
use jiff::tz::TimeZone;

fn zone() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the zone database")
}

fn start() -> i64 {
    parse_time("2026-10-18 14:00:00.000", &zone()).expect("stamp")
}

fn registry() -> &'static SecretRegistry {
    Box::leak(Box::new(SecretRegistry::new()))
}

/// A folder in memory, shared with the test (`Arc`) so it can look after the logger wrote.
#[derive(Debug, Default, Clone)]
struct Folder {
    inner: Arc<Mutex<FolderState>>,
}

#[derive(Debug, Default)]
struct FolderState {
    files: HashMap<&'static str, Vec<u8>>,
    open: bool,
    made: bool,
    owner_only: bool,
    /// A file where the folder should be.
    blocked: bool,
}

impl Folder {
    fn text(&self, f: LogFileName) -> String {
        let s = self.inner.lock().unwrap();
        String::from_utf8_lossy(s.files.get(f.name()).map_or(&[][..], Vec::as_slice)).into_owned()
    }

    fn put(&self, f: LogFileName, text: &str) {
        self.inner
            .lock()
            .unwrap()
            .files
            .insert(f.name(), text.as_bytes().to_vec());
    }
}

impl LogFiles for Folder {
    fn make_folder(&mut self) -> Result<(), String> {
        let mut s = self.inner.lock().unwrap();
        if s.blocked {
            return Err("cannot create /tmp/x/logs".into());
        }
        s.made = true;
        s.owner_only = true;
        Ok(())
    }
    fn open(&mut self, truncate: bool) -> Result<(), String> {
        let mut s = self.inner.lock().unwrap();
        let file = s.files.entry("brulion.log").or_default();
        if truncate {
            file.clear();
        }
        s.open = true;
        Ok(())
    }
    fn close(&mut self) {
        self.inner.lock().unwrap().open = false;
    }
    fn is_open(&self) -> bool {
        self.inner.lock().unwrap().open
    }
    fn size(&self) -> u64 {
        self.inner
            .lock()
            .unwrap()
            .files
            .get("brulion.log")
            .map_or(0, |f| f.len() as u64)
    }
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let mut s = self.inner.lock().unwrap();
        s.files
            .entry("brulion.log")
            .or_default()
            .extend_from_slice(data);
        Ok(())
    }
    fn remove(&mut self, file: LogFileName) {
        self.inner.lock().unwrap().files.remove(file.name());
    }
    fn rename_current_to_rotated(&mut self) {
        let mut s = self.inner.lock().unwrap();
        if let Some(current) = s.files.remove("brulion.log") {
            s.files.insert("brulion.log.1", current);
        }
    }
    fn exists(&self, file: LogFileName) -> bool {
        self.inner.lock().unwrap().files.contains_key(file.name())
    }
    fn read(&self, file: LogFileName) -> Option<Vec<u8>> {
        self.inner.lock().unwrap().files.get(file.name()).cloned()
    }
}

fn options() -> LoggerOptions {
    LoggerOptions {
        session_info: "tst".into(),
        pid: 4242,
        zone: zone(),
        ..LoggerOptions::default()
    }
}

fn memory_logger(o: LoggerOptions, now: i64) -> Logger<Folder> {
    Logger::with_registry(o, None, now, registry())
}

fn messages(entries: &[Entry]) -> Vec<String> {
    entries.iter().map(|e| e.message.clone()).collect()
}

#[test]
fn handler_chain_part() {
    // The message handler is the host's; what it hands the logger: the redacted text, an empty
    // category as "default", warnings counted as problems.
    let mut now = start();
    let mut logger = memory_logger(options(), now);
    now += 1;
    logger.append(
        Level::Warning,
        "brulion.sync",
        "PUT https://jan:tajne@chmura.example.pl/x.md: Authorization: Basic amFuOnRham5l",
        now,
    );
    logger.append(Level::Info, "", "zażółć gęślą jaźń", now);
    let entries = logger.entries(0);
    assert_eq!(entries.last().unwrap().message, "zażółć gęślą jaźń");
    assert_eq!(entries.last().unwrap().category, "default");
    let warning = &entries[entries.len() - 2];
    assert_eq!(warning.level, Level::Warning);
    assert_eq!(warning.category, "brulion.sync");
    assert_eq!(
        warning.message,
        "PUT https://***@chmura.example.pl/x.md: Authorization: ***"
    );
    assert_eq!(logger.problem_count(), 1);
}

#[test]
fn ring() {
    let mut now = start();
    let mut logger = memory_logger(
        LoggerOptions {
            capacity: 16,
            ..options()
        },
        now,
    );
    assert_eq!(logger.entries(0).len(), 1); // session start
    assert!(
        logger.entries(0)[0]
            .message
            .starts_with("=== session start: tst, pid 4242, UTC+02:00 ===")
    );
    for i in 1..=40 {
        now += 1000;
        logger.append(Level::Warning, "brulion.sync", &format!("wpis {i}"), now);
    }
    let entries = logger.entries(0);
    assert_eq!(entries.len(), 16);
    assert_eq!(entries[0].message, "wpis 25");
    assert_eq!(entries.last().unwrap().message, "wpis 40");
    assert_eq!(logger.last_seq(), 41);
    for w in entries.windows(2) {
        assert_eq!(w[1].seq, w[0].seq + 1);
    }
    assert_eq!(
        messages(&logger.entries(38)),
        ["wpis 38", "wpis 39", "wpis 40"]
    );
    assert!(logger.entries(41).is_empty());
    // At least 16 kept.
    assert_eq!(
        memory_logger(
            LoggerOptions {
                capacity: 3,
                ..options()
            },
            now
        )
        .capacity(),
        16
    );
}

#[test]
fn collapse() {
    let folder = Folder::default();
    let mut now = start();
    let mut logger = Logger::with_registry(
        LoggerOptions {
            repeat_window_ms: 10_000,
            ..options()
        },
        Some(folder.clone()),
        now,
        registry(),
    );
    for _ in 0..5 {
        now += 1000;
        logger.append(
            Level::Warning,
            "brulion.sync",
            "Brak połączenia z serwerem",
            now,
        );
    }
    let entries = logger.entries(0);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].repeat, 5);
    assert_eq!(logger.problem_count(), 1);
    // Another category or level is a new entry.
    logger.append(
        Level::Info,
        "brulion.sync",
        "Brak połączenia z serwerem",
        now,
    );
    assert_eq!(logger.entries(0).len(), 3);
    // After the window the same text starts a new entry.
    now += 20_000;
    logger.append(
        Level::Info,
        "brulion.sync",
        "Brak połączenia z serwerem",
        now,
    );
    let entries = logger.entries(0);
    assert_eq!(entries.len(), 4);
    assert_eq!(entries.last().unwrap().repeat, 1);
    assert!(logger.flush());
    let text = folder.text(LogFileName::Current);
    assert_eq!(text.matches("Brak połączenia z serwerem").count(), 3);
    assert!(
        text.contains("\tW\tbrulion.sync\t(previous message repeated 4 more times)"),
        "{text}"
    );
}

#[test]
fn rate_limit() {
    let mut now = start();
    let mut logger = memory_logger(
        LoggerOptions {
            burst: 10,
            per_second: 2,
            ..options()
        },
        now,
    );
    for i in 0..30 {
        logger.append(Level::Debug, "brulion.net", &format!("żądanie {i}"), now);
    }
    for i in 0..30 {
        logger.append(Level::Warning, "brulion.net", &format!("błąd {i}"), now); // never dropped
    }
    let entries = logger.entries(0);
    assert_eq!(
        entries.iter().filter(|e| e.level == Level::Debug).count(),
        10
    );
    assert_eq!(
        entries.iter().filter(|e| e.level == Level::Warning).count(),
        30
    );
    // Another category has its own bucket.
    logger.append(Level::Debug, "brulion.sync", "inna kategoria", now);
    assert_eq!(logger.entries(0).last().unwrap().message, "inna kategoria");
    // Tokens come back with time; the next admitted line is preceded by the note.
    now += 5000;
    logger.append(Level::Debug, "brulion.net", "znowu", now);
    let entries = logger.entries(0);
    assert_eq!(entries.last().unwrap().message, "znowu");
    assert_eq!(
        entries[entries.len() - 2].message,
        "(dropped 20 lines of brulion.net: too many at once)"
    );
}

#[test]
fn concurrent_writers() {
    let now = start();
    let logger = Mutex::new(memory_logger(
        LoggerOptions {
            capacity: 10_000,
            ..options()
        },
        now,
    ));
    std::thread::scope(|s| {
        for t in 0..8 {
            let logger = &logger;
            s.spawn(move || {
                for i in 0..1000 {
                    logger.lock().unwrap().append(
                        Level::Warning,
                        "brulion.sync",
                        &format!("wątek {t} wpis {i}"),
                        now + i,
                    );
                }
            });
        }
    });
    let logger = logger.into_inner().unwrap();
    let entries = logger.entries(0);
    assert_eq!(entries.len(), 8001);
    for w in entries.windows(2) {
        assert!(w[1].seq > w[0].seq);
    }
    assert_eq!(logger.problem_count(), 8000);
}

#[test]
fn verbosity() {
    let rules = Verbosity::Normal.filter_rules();
    assert!(rules.starts_with("brulion.app.debug=false\nbrulion.sync.debug=false\n"));
    assert!(rules.contains("brulion.notify.*.debug=false"));
    assert!(!rules.contains("touchflick"));
    assert_eq!(rules.lines().count(), 12);
    assert!(
        Verbosity::Detailed
            .filter_rules()
            .contains("brulion.net.debug=true")
    );
    assert_eq!(Verbosity::from_name("detailed"), Some(Verbosity::Detailed));
    assert_eq!(
        Verbosity::from_name(Verbosity::Normal.name()),
        Some(Verbosity::Normal)
    );
    assert_eq!(Verbosity::from_name("loud"), None);
}

#[test]
fn appended_coalesced_work() {
    // The timer is the host's; what the notification does: notes of refilled buckets, the repeat
    // note once the window passed, and the last seq.
    let folder = Folder::default();
    let mut now = start();
    let mut logger = Logger::with_registry(
        LoggerOptions {
            burst: 2,
            per_second: 1,
            repeat_window_ms: 1000,
            ..options()
        },
        Some(folder.clone()),
        now,
        registry(),
    );
    for i in 0..5 {
        logger.append(Level::Info, "brulion.net", &format!("wpis {i}"), now);
    }
    assert_eq!(logger.tick(now), 3); // nothing refilled yet
    now += 2000;
    assert_eq!(logger.tick(now), 4);
    assert_eq!(
        logger.entries(0).last().unwrap().message,
        "(dropped 3 lines of brulion.net: too many at once)"
    );
    logger.append(Level::Warning, "brulion.app", "powtórka", now);
    logger.append(Level::Warning, "brulion.app", "powtórka", now + 10);
    logger.tick(now + 20); // inside the window: no note yet
    assert!(!folder.text(LogFileName::Current).contains("repeated"));
    logger.tick(now + 5000);
    assert!(
        folder
            .text(LogFileName::Current)
            .contains("\t(previous message repeated 1 more times)")
    );
}

#[test]
fn export_cap() {
    let mut now = start();
    let mut logger = memory_logger(options(), now);
    for i in 0..200 {
        now += 10;
        logger.append(
            Level::Warning,
            "brulion.sync",
            &format!("wiersz {i} zażółć\ndruga linia"),
            now,
        );
    }
    let header = ["Brulion — rejestr zdarzeń", "Nie zawiera haseł."];
    let full = logger.export_text(&header, EXPORT_MAX_BYTES);
    assert!(full.starts_with("Brulion — rejestr zdarzeń\nNie zawiera haseł.\n----\n"));
    assert!(full.contains("=== session start"));
    assert!(!full.contains("(older entries left out)"));
    let capped = logger.export_text(&header, 2000);
    assert!(capped.len() <= 2000 + 40);
    assert!(capped.contains("(older entries left out)\n2026-"));
    assert!(capped.trim().ends_with("wiersz 199 zażółć\n\tdruga linia"));
    assert!(!capped.contains("wiersz 0 "));
}

#[test]
fn clear_log() {
    let folder = Folder::default();
    let now = start();
    let mut logger = Logger::with_registry(options(), Some(folder.clone()), now, registry());
    logger.append(Level::Error, "brulion.sync", "błąd", now);
    logger.clear(now);
    assert_eq!(messages(&logger.entries(0)), ["Log cleared"]);
    assert_eq!(logger.problem_count(), 0);
    logger.flush();
    let text = folder.text(LogFileName::Current);
    assert!(!text.contains("błąd"));
    assert!(text.contains("Log cleared"));
}

#[test]
fn file_rotation() {
    let folder = Folder::default();
    let mut now = start();
    let mut logger = Logger::with_registry(
        LoggerOptions {
            max_file_bytes: 4096,
            ..options()
        },
        Some(folder.clone()),
        now,
        registry(),
    );
    assert!(logger.has_file());
    for i in 0..300 {
        now += 1000;
        logger.append(
            Level::Warning,
            "brulion.sync",
            &format!("linia {i} — zażółć gęślą jaźń, trochę dłuższy tekst"),
            now,
        );
        logger.flush();
    }
    assert_eq!(logger.files(), [LogFileName::Rotated, LogFileName::Current]);
    for f in logger.files() {
        assert!(folder.text(f).len() < 4096 + 512, "{f:?}");
    }
    assert!(folder.inner.lock().unwrap().owner_only);
    // The newest line is in brulion.log, readable as UTF-8.
    assert!(
        folder
            .text(LogFileName::Current)
            .contains("linia 299 — zażółć gęślą jaźń")
    );
    assert!(!folder.text(LogFileName::Rotated).contains("linia 0 —")); // rotated away twice
    logger.set_max_file_bytes(3 * 1024 * 1024);
    assert_eq!(logger.max_file_bytes(), 3 * 1024 * 1024);
    logger.set_max_file_bytes(10);
    assert_eq!(logger.max_file_bytes(), 4096);
}

#[test]
fn session_lines() {
    let folder = Folder::default();
    let now = start();
    let o = LoggerOptions {
        session_info: "Brulion 9.9 (test)".into(),
        ..options()
    };
    {
        let mut logger = Logger::with_registry(o.clone(), Some(folder.clone()), now, registry());
        logger.append(Level::Info, "brulion.app", "praca", now);
        logger.end_session(now);
        logger.end_session(now); // once
    }
    let text = folder.text(LogFileName::Current);
    assert!(text.contains("\tI\tbrulion.app\t=== session start: Brulion 9.9 (test), pid "));
    assert!(text.contains(", UTC"));
    assert_eq!(text.matches("=== session end ===").count(), 1);
    // A clean previous session: no note at the next start.
    let second = Logger::with_registry(o, Some(folder.clone()), now + 1, registry());
    assert!(second.has_earlier_entries());
    assert!(
        !messages(&second.entries(0))
            .join("\n")
            .contains("Previous session")
    );
}

#[test]
fn unclosed_session() {
    let folder = Folder::default();
    folder.put(
        LogFileName::Current,
        "2026-10-17 09:00:00.000\tI\tbrulion.app\t=== session end ===\n\
         2026-10-17 10:00:00.000\tI\tbrulion.app\t=== session start: Brulion (old), pid 1, UTC+02:00 ===\n\
         2026-10-17 10:05:00.250\tW\tbrulion.sync\t#7 no answer from the server for 20 s\n",
    );
    let logger = Logger::with_registry(options(), Some(folder), start(), registry());
    let all = messages(&logger.entries(0)).join("\n");
    assert!(
        all.contains("Previous session (started 2026-10-17 10:00:00.000) ended without closing"),
        "{all}"
    );
    assert!(all.contains("its last entry: 2026-10-17 10:05:00.250"));
}

#[test]
fn end_session_is_not_dropped_by_rate_limit() {
    let folder = Folder::default();
    let now = start();
    let o = LoggerOptions {
        burst: 5,
        per_second: 1,
        session_info: "Brulion 9.9 (rate-limit test)".into(),
        ..options()
    };
    {
        let mut logger = Logger::with_registry(o.clone(), Some(folder.clone()), now, registry());
        for i in 0..12 {
            logger.append(
                Level::Info,
                "brulion.app",
                &format!("burst line {i} zażółć gęślą jaźń"),
                now,
            );
        }
        logger.end_session(now);
        logger.end_session(now);
    }
    let text = folder.text(LogFileName::Current);
    assert_eq!(
        text.matches("=== session end ===").count(),
        1,
        "end_session must write closing marker even when brulion.app Info bucket is empty:\n{text}"
    );
    let second = Logger::with_registry(o, Some(folder), now + 1, registry());
    assert!(second.has_earlier_entries());
    let all = messages(&second.entries(0)).join("\n");
    assert!(
        !all.contains("ended without closing") && !all.contains("Previous session"),
        "unexpected unclean-exit warning after clean end_session:\n{all}"
    );
}

#[test]
fn unwritable_folder() {
    let folder = Folder::default();
    folder.inner.lock().unwrap().blocked = true;
    let now = start();
    let mut logger = Logger::with_registry(options(), Some(folder), now, registry());
    assert!(!logger.has_file());
    assert!(logger.files().is_empty());
    assert_eq!(
        logger.take_warnings(),
        ["Brulion: the event log file cannot be opened: cannot create /tmp/x/logs"]
    );
    logger.append(Level::Warning, "brulion.sync", "nadal działa", now);
    assert!(!logger.flush());
    assert_eq!(logger.entries(0).last().unwrap().message, "nadal działa");
    assert!(
        logger
            .export_text(&["h"], EXPORT_MAX_BYTES)
            .contains("nadal działa")
    );
}

#[test]
fn earlier_sessions() {
    let folder = Folder::default();
    folder.put(
        LogFileName::Rotated,
        "2026-10-16 08:00:00.000\tI\tbrulion.app\tnajstarszy\n",
    );
    folder.put(
        LogFileName::Current,
        "2026-10-17 08:00:00.000\tW\tbrulion.sync\twczorajszy błąd\n\
         2026-10-17 08:00:01.000\tI\tbrulion.app\t=== session end ===\n",
    );
    let now = start();
    let mut logger = Logger::with_registry(options(), Some(folder), now, registry());
    logger.append(Level::Info, "brulion.app", "dzisiaj", now);
    let earlier = logger.earlier_entries(5000);
    assert_eq!(
        messages(&earlier),
        ["najstarszy", "wczorajszy błąd", "=== session end ==="]
    );
    assert_eq!(earlier[1].level, Level::Warning);
    assert_eq!(earlier[0].seq, 0);
    assert_eq!(logger.earlier_entries(1).len(), 1);
    assert!(logger.has_earlier_entries());
    logger.clear(now);
    assert!(!logger.has_earlier_entries());
    assert!(logger.earlier_entries(5000).is_empty());
}

#[test]
fn secret_never_leaks() {
    let r = registry();
    let secret = "Zażółć-Gęślą-Jaźń-42!";
    let folder = Folder::default();
    let now = start();
    let mut logger = Logger::with_registry(options(), Some(folder.clone()), now, r);
    r.add(secret);
    let encoded: String = secret
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    logger.append(
        Level::Warning,
        "brulion.sync",
        &format!("PUT https://jan:{encoded}@chmura.example.pl/x.md failed"),
        now,
    );
    logger.append(
        Level::Debug,
        "brulion.net",
        "headers: Authorization: Basic amFuOlphxbzDs8WCxIctR8SZxZtsxIUtSmHFusWELTQyIQ==",
        now,
    );
    logger.append(Level::Warning, "default", &format!("hasło {secret}"), now);
    logger.append(
        Level::Info,
        "brulion.app",
        &format!("{{\"password\":\"{secret}\"}}"),
        now,
    );
    logger.append(
        Level::Error,
        "brulion.sync",
        &format!("direct {secret}"),
        now,
    );
    r.remove(secret); // gone from the registry: the stored text stays redacted
    logger.flush();
    let ring = messages(&logger.entries(0)).join("\n");
    let files = folder.text(LogFileName::Current);
    let exported = logger.export_text(&["header"], EXPORT_MAX_BYTES);
    for place in [&ring, &files, &exported] {
        assert!(!place.contains(secret), "{place}");
        assert!(!place.contains(&encoded), "{place}");
        assert!(!place.contains("Authorization: Basic"), "{place}");
        assert!(
            place.contains("https://***@chmura.example.pl/x.md"),
            "{place}"
        );
    }
    assert!(ring.contains("direct ***"));
}
