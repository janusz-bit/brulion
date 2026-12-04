//! `tests/core/markdown/tst_markdown_logbook.cpp`: reading CLOCK and State lines (malformed ones,
//! overlaps, daylight-saving changes in local time), the exact format written, and the file edits
//! (byte for byte elsewhere, CRLF, Polish text). Local time is Central European time, as the C++
//! test's `useCentralEuropeanTime("CET-1CEST,M3.5.0,M10.5.0/3")`.
//!
//! Functions: read, statusHistoryFields, daylightSaving, perDay, perDayStaysBounded, format,
//! startStop, parsedTask, stopBeforeStart, statusLog (+ _data), toggleLogged.

use std::sync::Arc;

use brulion_dates::TimeZone;
use brulion_markdown::*;
use jiff::civil::{DateTime, date, datetime};

fn cet() -> TimeZone {
    TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap()
}

fn at(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> DateTime {
    datetime(y, mo, d, h, mi, 0, 0)
}

fn read(text: &str) -> Logbook {
    read_logbook_in(text, &cet())
}

#[test]
fn read_rows() {
    let max = MAX_CLOCK_SECONDS;
    #[allow(clippy::type_complexity)]
    let rows: &[(&str, &str, usize, i64, bool, usize, usize)] = &[
        (
            "logseq",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00\n:END:",
            1,
            25 * 60,
            false,
            0,
            0,
        ),
        (
            "running",
            "  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]\n  :END:",
            1,
            0,
            true,
            0,
            0,
        ),
        (
            "two entries and a running one",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 08:00:00]--[2026-11-03 Tue 09:00:00] =>  01:00:00\nCLOCK: [2026-11-03 Tue 09:30:00]--[2026-11-03 Tue 09:45:30] =>  00:15:30\nCLOCK: [2026-11-03 Tue 10:00:00]\n:END:",
            3,
            3600 + 15 * 60 + 30,
            true,
            0,
            0,
        ),
        (
            "org mode, no seconds, Polish day",
            ":LOGBOOK:\nCLOCK: [2026-11-03 wt. 10:00]--[2026-11-03 wt. 11:30] =>  1:30\n:END:",
            1,
            90 * 60,
            false,
            0,
            0,
        ),
        (
            "no day name",
            ":LOGBOOK:\nCLOCK: [2026-11-03 10:00:00]--[2026-11-03 10:10:00]\n:END:",
            1,
            600,
            false,
            0,
            0,
        ),
        (
            "overlapping clocks count once",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 11:00:00] =>  01:00:00\nCLOCK: [2026-11-03 Tue 10:30:00]--[2026-11-03 Tue 11:30:00] =>  01:00:00\nCLOCK: [2026-11-03 Tue 10:40:00]--[2026-11-03 Tue 10:50:00] =>  00:10:00\n:END:",
            3,
            90 * 60,
            false,
            0,
            0,
        ),
        (
            "the same clock twice",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:20:00]\nCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:20:00]\n:END:",
            2,
            20 * 60,
            false,
            0,
            0,
        ),
        (
            "bad date",
            ":LOGBOOK:\nCLOCK: [2026-13-45 Tue 10:00:00]--[2026-11-03 Tue 10:20:00]\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "bad time",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 25:00:00]\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "garbage after the clock",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 10:00:00] zażółć\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "unclosed bracket",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 10:00:00\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "end before start, no duration",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 11:00:00]--[2026-11-03 Tue 10:00:00]\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "end before start, written duration",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 11:00:00]--[2026-11-03 Tue 10:00:00] =>  00:05:00\n:END:",
            1,
            300,
            false,
            0,
            0,
        ),
        // A clock lasts at most 366 days (MAX_CLOCK_SECONDS): no stretch of work lasts longer,
        // and the per-day split of a line spanning centuries would run over millions of days.
        (
            "366 days",
            ":LOGBOOK:\nCLOCK: [2023-01-01 Sun 00:00:00]--[2024-01-02 Tue 00:00:00] =>  8784:00:00\n:END:",
            1,
            max,
            false,
            0,
            0,
        ),
        (
            "a second more",
            ":LOGBOOK:\nCLOCK: [2023-01-01 Sun 00:00:00]--[2024-01-02 Tue 00:00:01] =>  8784:00:01\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "centuries",
            ":LOGBOOK:\nCLOCK: [0001-01-01 Mon 00:00]--[9999-12-31 Fri 00:00]\nCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:20:00] =>  00:20:00\n:END:",
            1,
            20 * 60,
            false,
            0,
            1,
        ),
        (
            "written duration of 366 days",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 11:00:00]--[2026-11-03 Tue 10:00:00] =>  8784:00:00\n:END:",
            1,
            max,
            false,
            0,
            0,
        ),
        (
            "written duration of a year and a minute",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 11:00:00]--[2026-11-03 Tue 10:00:00] =>  8784:01:00\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "written duration of a century",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 11:00:00]--[2026-11-03 Tue 10:00:00] =>  876600:00:00\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "two running clocks: the last runs",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 08:00:00]\nCLOCK: [2026-11-03 Tue 10:00:00]\n:END:",
            1,
            0,
            true,
            0,
            1,
        ),
        (
            "outside a drawer",
            "CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:20:00]",
            0,
            0,
            false,
            0,
            0,
        ),
        (
            "another drawer",
            ":PROPERTIES:\nCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:20:00]\n:END:",
            0,
            0,
            false,
            0,
            0,
        ),
        (
            "unclosed drawer",
            ":LOGBOOK:\nCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:20:00]",
            1,
            20 * 60,
            false,
            0,
            0,
        ),
        (
            "CRLF",
            ":LOGBOOK:\r\nCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:20:00] =>  00:20:00\r\n:END:\r\n",
            1,
            20 * 60,
            false,
            0,
            0,
        ),
        (
            "status history",
            ":LOGBOOK:\n- State \"DONE\"       from \"DOING\"      [2026-11-03 Tue 10:25]\n- State \"DOING\"      from \"TODO\"       [2026-11-03 Tue 10:00]\n- State \"TODO\"       [2026-11-02 Mon 09:00]\n:END:",
            0,
            0,
            false,
            3,
            0,
        ),
        (
            "status history as Brulion writes it",
            ":LOGBOOK:\nState \"DONE\"       from \"DOING\"      [2026-11-03 Tue 10:25]\n:END:",
            0,
            0,
            false,
            1,
            0,
        ),
        (
            "bad status line",
            ":LOGBOOK:\n- State \"DONE\" from \"TODO\" [wczoraj]\n:END:",
            0,
            0,
            false,
            0,
            1,
        ),
        (
            "notes are no entries",
            ":LOGBOOK:\n- Notatka: zadzwonić do Łukasza\n:END:",
            0,
            0,
            false,
            0,
            0,
        ),
        ("empty", "", 0, 0, false, 0, 0),
    ];
    for &(name, text, clocks, seconds, running, changes, malformed) in rows {
        let book = read(text);
        assert_eq!(book.clocks.len(), clocks, "{name}");
        assert_eq!(clocked_seconds(&book.clocks, &cet()), seconds, "{name}");
        assert_eq!(book.running().is_some(), running, "{name}");
        assert_eq!(book.changes.len(), changes, "{name}");
        assert_eq!(book.malformed, malformed, "{name}");
    }
}

#[test]
fn status_history_fields() {
    let book =
        read(":LOGBOOK:\n- State \"DONE\"       from \"DOING\"      [2026-11-03 Tue 10:25]\n:END:");
    assert_eq!(book.changes.len(), 1);
    assert_eq!(book.changes[0].to, "DONE");
    assert_eq!(book.changes[0].from, "DOING");
    assert_eq!(book.changes[0].at, at(2026, 11, 3, 10, 25));
    assert_eq!(book.changes[0].line, 1);
}

#[test]
fn daylight_saving() {
    // 2026-03-29: 02:00 -> 03:00 (an hour fewer), 2026-10-25: 03:00 -> 02:00 (an hour more).
    let rows: &[(&str, &str, i64)] = &[
        (
            "spring forward",
            "CLOCK: [2026-03-29 Sun 01:30:00]--[2026-03-29 Sun 03:30:00] =>  01:00:00",
            3600,
        ),
        (
            "fall back",
            "CLOCK: [2026-10-25 Sun 01:30:00]--[2026-10-25 Sun 03:30:00] =>  03:00:00",
            3 * 3600,
        ),
        (
            "fall back, written in the repeated hour",
            "CLOCK: [2026-10-25 Sun 02:50:00]--[2026-10-25 Sun 02:10:00] =>  00:20:00",
            20 * 60,
        ),
        (
            "a normal day",
            "CLOCK: [2026-10-26 Mon 01:30:00]--[2026-10-26 Mon 03:30:00] =>  02:00:00",
            2 * 3600,
        ),
    ];
    for &(name, line, seconds) in rows {
        let book = read(&format!(":LOGBOOK:\n{line}\n:END:"));
        assert_eq!(book.clocks.len(), 1, "{name}");
        assert_eq!(book.clocks[0].seconds, seconds, "{name}");
        assert_eq!(clocked_seconds(&book.clocks, &cet()), seconds, "{name}");
        // Wall-clock times are kept as written.
        assert_eq!(
            i64::from(book.clocks[0].start.hour()),
            line[23..25].parse::<i64>().unwrap(),
            "{name}"
        );
    }
}

#[test]
fn per_day() {
    // 23:30 -> 00:45 the next day, and a running clock counted up to `now`.
    let book = read(
        ":LOGBOOK:\nCLOCK: [2026-11-02 Mon 23:30:00]--[2026-11-03 Tue 00:45:00] =>  01:15:00\nCLOCK: [2026-11-03 Tue 10:00:00]\n:END:",
    );
    let days = clocked_seconds_by_day(&book.clocks, Some(at(2026, 11, 3, 10, 30)), &cet());
    assert_eq!(days.len(), 2);
    assert_eq!(days[&date(2026, 11, 2)], 30 * 60);
    assert_eq!(days[&date(2026, 11, 3)], 45 * 60 + 30 * 60);
    // Without `now` the running clock does not count.
    assert_eq!(
        clocked_seconds_by_day(&book.clocks, None, &cet())[&date(2026, 11, 3)],
        45 * 60
    );
    // A day of 25 hours.
    let long_day =
        read(":LOGBOOK:\nCLOCK: [2026-10-25 Sun 00:00:00]--[2026-10-26 Mon 00:00:00]\n:END:");
    assert_eq!(
        clocked_seconds_by_day(&long_day.clocks, None, &cet())[&date(2026, 10, 25)],
        25 * 3600
    );
}

#[test]
fn per_day_stays_bounded() {
    // Clocks spanning centuries do not read and one that has run for more than 366 days counts
    // nothing: the split covers at most 367 days a line, never millions.
    let mut text = String::from(":LOGBOOK:\n");
    for _ in 0..200 {
        text += "CLOCK: [0001-01-01 Mon 00:00]--[9999-12-31 Fri 23:59]\n";
    }
    let ages = read(&format!("{text}CLOCK: [0001-01-01 Mon 00:00]\n:END:"));
    assert_eq!(ages.malformed, 200);
    assert!(ages.running().is_some());
    assert!(clocked_seconds_by_day(&ages.clocks, Some(at(2026, 11, 3, 10, 30)), &cet()).is_empty());
    // A clock running for a year (across both daylight-saving changes) still counts.
    let year = read(":LOGBOOK:\nCLOCK: [2025-11-03 Mon 10:00:00]\n:END:");
    let days = clocked_seconds_by_day(&year.clocks, Some(at(2026, 11, 3, 10, 0)), &cet());
    assert_eq!(days.len(), 366);
    assert_eq!(*days.values().next().unwrap(), 14 * 3600);
    assert_eq!(days[&date(2026, 3, 29)], 23 * 3600);
    assert_eq!(*days.values().next_back().unwrap(), 10 * 3600);
    assert_eq!(
        clocked_seconds_by_day(&year.clocks, Some(at(2026, 11, 4, 10, 0)), &cet()).len(),
        367
    );
    assert!(
        clocked_seconds_by_day(
            &year.clocks,
            Some(datetime(2026, 11, 4, 10, 0, 1, 0)),
            &cet()
        )
        .is_empty()
    );
}

#[test]
fn format() {
    let z = cet();
    assert_eq!(
        format_clock_timestamp(at(2026, 11, 3, 10, 0), true),
        "[2026-11-03 Tue 10:00:00]"
    );
    assert_eq!(
        format_clock_timestamp(at(2026, 11, 8, 9, 5), false),
        "[2026-11-08 Sun 09:05]"
    );
    assert_eq!(
        format_clock_line(at(2026, 11, 3, 10, 0), Some(at(2026, 11, 3, 10, 25)), &z),
        "CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00"
    );
    assert_eq!(
        format_clock_line(at(2026, 11, 3, 10, 0), None, &z),
        "CLOCK: [2026-11-03 Tue 10:00:00]"
    );
    assert_eq!(format_clock_duration(123 * 3600 + 5 * 60 + 7), "123:05:07");
    assert_eq!(format_clock_duration(-5), "00:00:00");
    assert_eq!(
        format_status_change("DONE", "DOING", at(2026, 11, 3, 10, 25)),
        "State \"DONE\"       from \"DOING\"      [2026-11-03 Tue 10:25]"
    );
    assert_eq!(format_spent_time(45), "45 s");
    assert_eq!(format_spent_time(25 * 60), "25 min");
    assert_eq!(format_spent_time(3600 + 5 * 60), "1 h 05 min");
    // Written lines read back.
    let line = format_clock_line(at(2026, 3, 29, 1, 30), Some(at(2026, 3, 29, 3, 30)), &z);
    assert_eq!(
        line,
        "CLOCK: [2026-03-29 Sun 01:30:00]--[2026-03-29 Sun 03:30:00] =>  01:00:00"
    );
    assert_eq!(
        clocked_seconds(&read(&format!(":LOGBOOK:\n{line}\n:END:")).clocks, &z),
        3600
    );
}

#[test]
fn start_stop() {
    let rows: &[(&str, &str, usize, &str, &str)] = &[
        (
            "new drawer",
            "# Dziś\n- [ ] Napisać raport o żółwiach\n- [ ] inne\n",
            1,
            "# Dziś\n- [ ] Napisać raport o żółwiach\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]\n  :END:\n- [ ] inne\n",
            "# Dziś\n- [ ] Napisać raport o żółwiach\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00\n  :END:\n- [ ] inne\n",
        ),
        (
            "existing drawer, Logseq tabs",
            "- DOING zadanie\n\t:LOGBOOK:\n\tCLOCK: [2026-11-02 Mon 09:00:00]--[2026-11-02 Mon 09:30:00] =>  00:30:00\n\t:END:\n",
            0,
            "- DOING zadanie\n\t:LOGBOOK:\n\tCLOCK: [2026-11-02 Mon 09:00:00]--[2026-11-02 Mon 09:30:00] =>  00:30:00\n\tCLOCK: [2026-11-03 Tue 10:00:00]\n\t:END:\n",
            "- DOING zadanie\n\t:LOGBOOK:\n\tCLOCK: [2026-11-02 Mon 09:00:00]--[2026-11-02 Mon 09:30:00] =>  00:30:00\n\tCLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00\n\t:END:\n",
        ),
        (
            "after planning lines, nested, any line of the block",
            "- projekt\n    - TODO pod\n      SCHEDULED: <2026-11-03 Tue>\n      opis\n",
            3,
            "- projekt\n    - TODO pod\n      SCHEDULED: <2026-11-03 Tue>\n      :LOGBOOK:\n      CLOCK: [2026-11-03 Tue 10:00:00]\n      :END:\n      opis\n",
            "- projekt\n    - TODO pod\n      SCHEDULED: <2026-11-03 Tue>\n      :LOGBOOK:\n      CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00\n      :END:\n      opis\n",
        ),
        (
            "children stay below",
            "- [ ] rodzic\n  - [ ] dziecko\n",
            0,
            "- [ ] rodzic\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]\n  :END:\n  - [ ] dziecko\n",
            "- [ ] rodzic\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00\n  :END:\n  - [ ] dziecko\n",
        ),
        (
            "CRLF, no final line break",
            "- [ ] a\r\n- [ ] b",
            1,
            "- [ ] a\r\n- [ ] b\r\n  :LOGBOOK:\r\n  CLOCK: [2026-11-03 Tue 10:00:00]\r\n  :END:",
            "- [ ] a\r\n- [ ] b\r\n  :LOGBOOK:\r\n  CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00\r\n  :END:",
        ),
        (
            "ordered list",
            "12. [ ] dwanaście\n",
            0,
            "12. [ ] dwanaście\n    :LOGBOOK:\n    CLOCK: [2026-11-03 Tue 10:00:00]\n    :END:\n",
            "12. [ ] dwanaście\n    :LOGBOOK:\n    CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00\n    :END:\n",
        ),
        (
            "no task",
            "- zwykły punkt\n",
            0,
            "- zwykły punkt\n",
            "- zwykły punkt\n",
        ),
        ("a paragraph", "Akapit\n", 0, "Akapit\n", "Akapit\n"),
        ("out of range", "- [ ] a\n", 7, "- [ ] a\n", "- [ ] a\n"),
        (
            "in a quote",
            "> - [ ] cytat\n",
            0,
            "> - [ ] cytat\n",
            "> - [ ] cytat\n",
        ),
    ];
    let z = cet();
    for &(name, content, line, started, stopped) in rows {
        let a = start_task_clock(content, line, at(2026, 11, 3, 10, 0), &z);
        assert_eq!(a, started, "{name}");
        // Already running: unchanged.
        assert_eq!(
            start_task_clock(&a, line, at(2026, 11, 3, 10, 5), &z),
            a,
            "{name}"
        );
        let b = stop_task_clock(&a, line, at(2026, 11, 3, 10, 25), &z);
        assert_eq!(b, stopped, "{name}");
        // Not running: unchanged.
        assert_eq!(
            stop_task_clock(&b, line, at(2026, 11, 3, 10, 30), &z),
            b,
            "{name}"
        );
        if started != content {
            // The index reads it back.
            let note = parse_in_cet(&b);
            let block_line = task_block_line(&b, line);
            let task = note
                .blocks
                .iter()
                .filter(|bl| Some(bl.line) == block_line)
                .find_map(|bl| bl.task.clone())
                .unwrap_or_else(|| panic!("{name}"));
            assert!(task.clocked_seconds >= 25 * 60, "{name}");
            assert!(task.clock_start.is_none(), "{name}");
            assert!(!parse_in_cet(&a).tasks.is_empty(), "{name}");
        }
    }
}

fn parse_in_cet(content: &str) -> ParsedNote {
    parse_note_with(
        "a.md",
        &Arc::from(content),
        &VaultConfig::default(),
        &ParseOptions {
            time_zone: Some(cet()),
            ..ParseOptions::default()
        },
        None,
    )
}

#[test]
fn parsed_task() {
    let content = "- DOING Raport\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 09:00:00]--[2026-11-03 Tue 09:30:00] =>  00:30:00\n  CLOCK: [2026-11-03 Tue 10:00:00]\n  :END:\n";
    let note = parse_in_cet(content);
    assert_eq!(note.tasks.len(), 1);
    assert_eq!(note.tasks[0].clocked_seconds, 30 * 60);
    assert_eq!(note.tasks[0].clock_start, Some(at(2026, 11, 3, 10, 0)));
    assert_eq!(note.tasks[0].text, "Raport");
    assert_eq!(note.blocks[0].text, "Raport");
}

#[test]
fn stop_before_start() {
    // The clock went back: the entry ends where it started (never negative).
    let z = cet();
    let a = start_task_clock("- [ ] a\n", 0, at(2026, 11, 3, 10, 0), &z);
    let b = stop_task_clock(&a, 0, at(2026, 11, 3, 9, 0), &z);
    assert!(b.contains("--[2026-11-03 Tue 10:00:00] =>  00:00:00"));
}

// ---- the Rust side's own rows ---------------------------------------------------------------------

/// The parser measures clocks in the zone it is given: across the autumn change the hour
/// repeated counts (three hours from 01:30 to 03:30), in UTC it would be two.
#[test]
fn parse_measures_in_the_given_zone() {
    let content = "- DONE x\n  :LOGBOOK:\n  CLOCK: [2026-10-25 Sun 01:30:00]--[2026-10-25 Sun 03:30:00] =>  03:00:00\n  :END:\n";
    assert_eq!(parse_in_cet(content).tasks[0].clocked_seconds, 3 * 3600);
    let utc = parse_note_with(
        "a.md",
        &Arc::from(content),
        &VaultConfig::default(),
        &ParseOptions {
            time_zone: Some(TimeZone::UTC),
            ..ParseOptions::default()
        },
        None,
    );
    assert_eq!(utc.tasks[0].clocked_seconds, 2 * 3600);
}

#[test]
fn task_logbook_and_status_change() {
    let content = "- TODO pisać\n";
    let logged = log_status_change(
        content,
        0,
        TaskStatus::Todo,
        TaskStatus::Doing,
        at(2026, 11, 3, 10, 0),
    );
    assert_eq!(
        logged,
        "- TODO pisać\n  :LOGBOOK:\n  State \"DOING\"      from \"TODO\"       [2026-11-03 Tue 10:00]\n  :END:\n"
    );
    let book = task_logbook(&logged, 0, &cet());
    assert!(book.present);
    assert_eq!(book.changes.len(), 1);
    // A Logseq LATER keeps its workflow (NOW, not DOING).
    let later = log_status_change(
        "- LATER coś\n",
        0,
        TaskStatus::Todo,
        TaskStatus::Doing,
        at(2026, 11, 3, 10, 0),
    );
    assert!(later.contains("State \"NOW\"        from \"TODO\""));
    assert_eq!(task_block_line("- [ ] a\n  b", 1), Some(0));
    assert_eq!(task_block_line("Akapit", 0), None);
}

#[test]
fn status_log() {
    let clock = "CLOCK: [2026-11-03 Tue 10:00:00]";
    let rows: Vec<(&str, &str, TaskStatus, String)> = vec![
        (
            "todo -> doing starts the clock",
            "- TODO pisać\n",
            TaskStatus::Doing,
            format!(
                "- DOING pisać\n  :LOGBOOK:\n  {clock}\n  State \"DOING\"      from \"TODO\"       [2026-11-03 Tue 10:00]\n  :END:\n"
            ),
        ),
        (
            "doing -> done stops it",
            "- [/] pisać\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 09:00:00]\n  :END:\n",
            TaskStatus::Done,
            "- [x] pisać ✅ 2026-11-03\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 09:00:00]--[2026-11-03 Tue 10:00:00] =>  01:00:00\n  State \"DONE\"       from \"DOING\"      [2026-11-03 Tue 10:00]\n  :END:\n".to_string(),
        ),
        (
            "todo -> done",
            "- [ ] kupić żółty ser\n",
            TaskStatus::Done,
            "- [x] kupić żółty ser ✅ 2026-11-03\n  :LOGBOOK:\n  State \"DONE\"       from \"TODO\"       [2026-11-03 Tue 10:00]\n  :END:\n".to_string(),
        ),
        (
            "LATER keeps its workflow",
            "- LATER coś\n",
            TaskStatus::Doing,
            format!(
                "- NOW coś\n  :LOGBOOK:\n  {clock}\n  State \"NOW\"        from \"TODO\"       [2026-11-03 Tue 10:00]\n  :END:\n"
            ),
        ),
        (
            "same status: unchanged",
            "- [ ] a\n",
            TaskStatus::Todo,
            "- [ ] a\n".to_string(),
        ),
        (
            "a new task is not logged",
            "- zwykły\n",
            TaskStatus::Todo,
            "- [ ] zwykły\n".to_string(),
        ),
        (
            "recurring: the done one gets the history",
            "- [ ] podlać 🔁 every day 📅 2026-11-03\n",
            TaskStatus::Done,
            "- [ ] podlać 🔁 every day 📅 2026-11-04\n- [x] podlać 🔁 every day 📅 2026-11-03 ✅ 2026-11-03\n  :LOGBOOK:\n  State \"DONE\"       from \"TODO\"       [2026-11-03 Tue 10:00]\n  :END:\n".to_string(),
        ),
    ];
    for (name, content, status, expected) in rows {
        let mut options = StatusLogOptions {
            history: true,
            now: at(2026, 11, 3, 10, 0),
        };
        assert_eq!(
            set_task_status_logged(content, 0, status, &options, &cet()),
            expected,
            "{name}"
        );
        // Off: exactly set_task_status.
        options.history = false;
        assert_eq!(
            set_task_status_logged(content, 0, status, &options, &cet()),
            set_task_status(content, 0, status, date(2026, 11, 3)),
            "{name}"
        );
    }
}

#[test]
fn toggle_logged() {
    let options = StatusLogOptions {
        history: true,
        now: at(2026, 11, 3, 10, 0),
    };
    let done = toggle_task_logged("- [ ] a\n", 0, &options, &cet());
    assert_eq!(
        done,
        "- [x] a ✅ 2026-11-03\n  :LOGBOOK:\n  State \"DONE\"       from \"TODO\"       [2026-11-03 Tue 10:00]\n  :END:\n"
    );
    let again = toggle_task_logged(&done, 0, &options, &cet());
    assert_eq!(
        again,
        "- [ ] a\n  :LOGBOOK:\n  State \"DONE\"       from \"TODO\"       [2026-11-03 Tue 10:00]\n  State \"TODO\"       from \"DONE\"       [2026-11-03 Tue 10:00]\n  :END:\n"
    );
    assert_eq!(task_logbook(&again, 0, &cet()).changes.len(), 2);
}
