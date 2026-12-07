//! Ports all 8 test functions and 7 `_data()` rows of `tests/app/diag/tst_diag_logmodel.cpp`,
//! with a `ViewMirror` checking every `LogModelEvent` against the live model state after every
//! mutation (matching Qt's `QAbstractItemModelTester`).

use std::rc::Rc;

use brulion_app_diag::testing::MemoryLogFiles;
use brulion_app_diag::{LogModel, LogModelEvent, LogRole, LogRow, LogSource, LoggerSource};
use brulion_log::{Level, LogFileName, Logger, LoggerOptions, SecretRegistry, parse_time};
use jiff::tz::TimeZone;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("tzdb")
}

fn start_ms() -> i64 {
    parse_time("2026-10-18 14:00:00.000", &warsaw()).expect("stamp")
}

fn fresh_registry() -> &'static SecretRegistry {
    Box::leak(Box::new(SecretRegistry::new()))
}

fn make_source(files: Option<MemoryLogFiles>, capacity: usize) -> Rc<LoggerSource<MemoryLogFiles>> {
    let zone = warsaw();
    let now = start_ms();
    let logger = Logger::with_registry(
        LoggerOptions {
            capacity,
            session_info: "tst".to_owned(),
            zone: zone.clone(),
            ..LoggerOptions::default()
        },
        files,
        now,
        fresh_registry(),
    );
    Rc::new(LoggerSource::new(logger, String::new(), zone, now))
}

fn messages(model: &LogModel) -> Vec<String> {
    model.rows().into_iter().map(|r| r.message).collect()
}

/// Mirrors a view driven solely by `LogModelEvent`s and asserts exact parity with `model.rows()`.
struct ViewMirror {
    rows: Vec<LogRow>,
}

impl ViewMirror {
    fn attach(model: &mut LogModel) -> Self {
        let _ = model.take_events();
        Self { rows: model.rows() }
    }

    fn apply_and_check(&mut self, model: &mut LogModel) -> Vec<LogModelEvent> {
        let events = model.take_events();
        for ev in &events {
            match ev {
                LogModelEvent::Reset => {
                    self.rows = model.rows();
                }
                LogModelEvent::RowsInserted { first, last } => {
                    assert!(first <= last);
                    assert_eq!(*first, self.rows.len());
                    for row in *first..=*last {
                        self.rows.push(model.row(row).expect("inserted row exists"));
                    }
                }
                LogModelEvent::DataChanged { first, last, roles } => {
                    assert!(first <= last);
                    assert!(!roles.is_empty());
                    for (offset, stored) in self.rows[*first..=*last].iter_mut().enumerate() {
                        let current = model.row(*first + offset).expect("changed row exists");
                        for role in roles {
                            match role {
                                LogRole::Repeat => stored.repeat = current.repeat,
                                _ => *stored = current.clone(),
                            }
                        }
                    }
                }
                LogModelEvent::CountChanged | LogModelEvent::FilterChanged => {}
            }
        }
        assert_eq!(self.rows, model.rows());
        events
    }
}

#[test]
fn filters() {
    let source = make_source(None, 5000);
    source.append(Level::Info, "brulion.sync", "#1 started (edit)");
    source.append(
        Level::Debug,
        "brulion.net",
        "#1 PROPFIND Dziennik/ -> 207 in 312 ms",
    );
    source.append(
        Level::Warning,
        "brulion.sync",
        "#1 PUT Dziennik/x.md failed: locked (HTTP 423)",
    );
    source.append(Level::Error, "brulion.vault", "Nie można zapisać pliku");
    source.append(Level::Warning, "qt.network.ssl", "SSL handshake failed");

    let mut model = LogModel::with_logger(source);
    let mut mirror = ViewMirror::attach(&mut model);
    assert_eq!(model.row_count(), 6); // + session start
    assert!(!model.filtered());

    let mut filter_changes = 0;
    let count_filter = |events: &[LogModelEvent]| {
        events
            .iter()
            .filter(|e| matches!(e, LogModelEvent::FilterChanged))
            .count()
    };

    model.set_group("sync");
    filter_changes += count_filter(&mirror.apply_and_check(&mut model));
    assert_eq!(
        messages(&model),
        vec![
            "#1 started (edit)",
            "#1 PUT Dziennik/x.md failed: locked (HTTP 423)",
        ]
    );
    assert!(model.filtered());

    model.set_group("net");
    filter_changes += count_filter(&mirror.apply_and_check(&mut model));
    assert_eq!(model.row_count(), 2); // brulion.net + qt.network

    model.set_group("");
    filter_changes += count_filter(&mirror.apply_and_check(&mut model));

    model.set_min_level("warning");
    filter_changes += count_filter(&mirror.apply_and_check(&mut model));
    assert_eq!(model.row_count(), 3);

    model.set_min_level("error");
    filter_changes += count_filter(&mirror.apply_and_check(&mut model));
    assert_eq!(messages(&model), vec!["Nie można zapisać pliku"]);
    assert_eq!(model.min_level(), "error");

    model.set_min_level("nonsense"); // -> debug (everything)
    filter_changes += count_filter(&mirror.apply_and_check(&mut model));
    assert_eq!(model.row_count(), 6);
    assert_eq!(model.total_count(), 6);
    assert_eq!(filter_changes, 6);
}

#[test]
fn search_rows() {
    let cases = [
        ("no diacritics", "zazolc", 1),
        ("upper case", "ŻÓŁW", 1),
        ("category", "brulion.vault", 1),
        ("spaces trimmed", "  gęślą  ", 1),
        ("several", "dziennik", 2),
        ("nothing", "nie ma takiego", 0),
        ("empty", "", 5),
    ];
    for (name, query, expected_rows) in cases {
        let source = make_source(None, 5000);
        source.append(Level::Info, "brulion.sync", "Zażółć gęślą jaźń");
        source.append(Level::Info, "brulion.sync", "Notatka: Żółw.md");
        source.append(Level::Info, "brulion.vault", "Dziennik/2026-10-18.md");
        source.append(Level::Info, "brulion.sync", "PUT DZIENNIK/a.md");
        let mut model = LogModel::with_logger(source);
        model.set_search(query);
        assert_eq!(model.row_count(), expected_rows, "case: {name}");
    }
}

#[test]
fn time_window() {
    let source = make_source(None, 5000);
    let start = start_ms();
    for i in 0..10 {
        source.set_now_ms(start + i * 60_000);
        source.append(Level::Warning, "brulion.sync", &format!("minuta {i}"));
    }
    let mut model = LogModel::with_logger(source);
    model.set_from_ms(start + 3 * 60_000);
    model.set_to_ms(start + 5 * 60_000);
    assert_eq!(messages(&model), vec!["minuta 3", "minuta 4", "minuta 5"]);
    model.set_from_ms(0);
    model.set_to_ms(0);
    assert_eq!(model.row_count(), 11);
}

#[test]
fn follows() {
    let source = make_source(None, 5000);
    let mut model = LogModel::with_logger(source.clone());
    model.set_group("sync");
    let mut mirror = ViewMirror::attach(&mut model);

    source.append(Level::Info, "brulion.sync", "nowy");
    source.append(Level::Info, "brulion.app", "inny obszar");
    model.on_appended();
    let events = mirror.apply_and_check(&mut model);
    assert_eq!(model.row_count(), 1);
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, LogModelEvent::RowsInserted { .. }))
            .count(),
        1
    );
    assert_eq!(model.total_count(), 3);
    let line = model.line_at(0);
    let after_first_tab = line.split_once('\t').map(|(_, rest)| rest).unwrap_or("");
    assert_eq!(after_first_tab, "I\tbrulion.sync\tnowy");
    assert_eq!(model.line_at(5), "");
}

#[test]
fn repeat_updates_row() {
    let source = make_source(None, 5000);
    source.append(Level::Warning, "brulion.sync", "Brak sieci");
    let mut model = LogModel::with_logger(source.clone());
    let mut mirror = ViewMirror::attach(&mut model);
    assert_eq!(model.row_count(), 2);

    source.set_now_ms(start_ms() + 1000);
    source.append(Level::Warning, "brulion.sync", "Brak sieci");
    source.set_now_ms(start_ms() + 2000);
    source.append(Level::Warning, "brulion.sync", "Brak sieci");
    model.on_appended();
    let events = mirror.apply_and_check(&mut model);
    assert_eq!(model.row(1).expect("row").repeat, 3);
    assert!(events.iter().any(|e| matches!(
        e,
        LogModelEvent::DataChanged {
            first: 1,
            last: 1,
            roles
        } if roles.as_slice() == [LogRole::Repeat]
    )));
    assert_eq!(model.row_count(), 2);
    assert!(
        model
            .visible_text()
            .contains("(previous message repeated 2 more times)")
    );
}

#[test]
fn earlier_and_clear() {
    let files = MemoryLogFiles::new();
    files.seed(
        LogFileName::Current,
        b"2026-10-17 08:00:00.000\tW\tbrulion.sync\twczoraj: timeout\n\
          2026-10-17 08:00:01.000\tI\tbrulion.app\t=== session end ===\n",
    );
    let source = make_source(Some(files), 5000);
    let mut model = LogModel::with_logger(source.clone());
    let mut mirror = ViewMirror::attach(&mut model);
    assert_eq!(model.row_count(), 1);

    model.set_include_earlier(true);
    let events = mirror.apply_and_check(&mut model);
    assert!(events.contains(&LogModelEvent::FilterChanged));
    assert_eq!(model.row_count(), 3);
    assert!(model.row(0).expect("row 0").earlier);
    assert_eq!(model.row(0).expect("row 0").message, "wczoraj: timeout");
    assert!(!model.row(2).expect("row 2").earlier);

    source.clear();
    model.on_cleared();
    let events = mirror.apply_and_check(&mut model);
    assert!(events.contains(&LogModelEvent::FilterChanged));
    assert_eq!(messages(&model), vec!["Log cleared"]);
    assert!(!model.include_earlier());
}

#[test]
fn roles() {
    let source = make_source(None, 5000);
    source.append(Level::Error, "brulion.sync", "tekst\ndruga linia");
    let model = LogModel::with_logger(source);
    let row = model.row(1).expect("row 1");
    assert_eq!(row.level, "error");
    assert_eq!(row.letter, 'E');
    assert_eq!(row.group, "sync");
    assert_eq!(row.category, "brulion.sync");
    assert_eq!(row.time_text, "14:00:00.000");
    assert_eq!(row.day, "2026-10-18");
    assert_eq!(row.seq, 2);
    assert_eq!(row.message, "tekst\ndruga linia");
    assert!(model.row(7).is_none());
    assert_eq!(LogRole::TimeText.name(), "timeText");
    assert_eq!(
        model.line_at(1),
        "2026-10-18 14:00:00.000\tE\tbrulion.sync\ttekst\n\tdruga linia"
    );
}

#[test]
fn without_logger() {
    let mut model = LogModel::new();
    assert_eq!(model.row_count(), 0);
    model.set_search("x");
    model.reload();
    assert_eq!(model.visible_text(), "");
}

#[test]
fn ring_wrap_triggers_reload() {
    let source = make_source(None, 16);
    let mut model = LogModel::with_logger(source.clone());
    let mut mirror = ViewMirror::attach(&mut model);
    // Append more than capacity without notifying in between so the ring overwrites unseen entries.
    for i in 0..30 {
        source.append(Level::Warning, "brulion.sync", &format!("wpis {i}"));
    }
    model.on_appended();
    let events = mirror.apply_and_check(&mut model);
    assert!(events.contains(&LogModelEvent::Reset));
    assert_eq!(model.row_count(), 16);
    assert_eq!(model.row(15).expect("last").message, "wpis 29");
}
