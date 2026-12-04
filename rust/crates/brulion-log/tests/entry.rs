//! The rows of `tests/core/log/tst_log_entry.cpp`: levels, the line format and parsing it back
//! (Polish text, tabs and newlines in messages, CRLF, a byte order mark, truncated and garbage
//! lines), truncation; the categories' UI groups; the size and duration texts.

use brulion_log::*;
use jiff::tz::TimeZone;

fn zone() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the zone database")
}

fn at(local: &str) -> i64 {
    parse_time(local, &zone()).expect("a valid stamp")
}

#[test]
fn levels() {
    assert_eq!(Level::from_qt(0), Level::Debug);
    assert_eq!(Level::from_qt(4), Level::Info);
    assert_eq!(Level::from_qt(1), Level::Warning);
    assert_eq!(Level::from_qt(2), Level::Error);
    assert_eq!(Level::from_qt(3), Level::Fatal);
    for l in Level::ALL {
        assert_eq!(Level::from_letter(l.letter()), Some(l));
        assert_eq!(Level::from_name(l.name()), Some(l));
    }
    assert_eq!(Level::from_letter('X'), None);
    assert_eq!(Level::from_name("WARNING"), Some(Level::Warning));
    assert_eq!(Level::from_name("nope"), None);
}

#[test]
fn round_trip() {
    let rows: [(&str, &str, &str, Level); 5] = [
        (
            "polish",
            "brulion.sync",
            "#42 PUT Dziennik/Zażółć gęślą jaźń.md failed: HTTP 423",
            Level::Warning,
        ),
        ("tabs", "qml", "a\tb\tc", Level::Info),
        (
            "multi-line",
            "default",
            "pierwsza linia\ndruga\n\ttrzecia z tabem",
            Level::Error,
        ),
        ("empty message", "brulion.app", "", Level::Debug),
        (
            "looks like a header",
            "brulion.app",
            "x\n2026-10-18 14:03:22.517\tI\tfake\tno",
            Level::Info,
        ),
    ];
    for (name, category, message, level) in rows {
        let e = Entry {
            time: at("2026-10-18 14:03:22.517"),
            level,
            category: category.into(),
            message: message.into(),
            ..Entry::default()
        };
        let line = format_line(&e, &zone());
        assert!(line.starts_with("2026-10-18 14:03:22.517\t"), "{name}");
        let parsed = parse_lines(&(line + "\n"), &zone());
        assert_eq!(parsed, vec![e], "{name}");
    }
}

#[test]
fn repeat_line() {
    let e = Entry {
        seq: 7,
        time: at("2026-10-18 14:03:22.517"),
        level: Level::Warning,
        category: "brulion.sync".into(),
        message: "Brak sieci".into(),
        repeat: 37,
        last_time: at("2026-10-18 14:05:01.002"),
    };
    let line = format_line(&e, &zone());
    assert_eq!(
        line,
        "2026-10-18 14:03:22.517\tW\tbrulion.sync\tBrak sieci\n\
         2026-10-18 14:05:01.002\tW\tbrulion.sync\t(previous message repeated 36 more times)"
    );
    let parsed = parse_lines(&line, &zone());
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].repeat, 37);
    assert_eq!(parsed[0].last_time, e.last_time);
    assert_eq!(format_repeat_line(&Entry::default(), &zone()), "");
}

#[test]
fn parse_robust() {
    let text = "\u{feff}garbage before\r\n\
                2026-10-18 14:03:22.517\tI\tbrulion.app\tstart\r\n\
                \tcontinued\r\n\
                not a header line\n\
                2026-13-45 99:99:99.999\tI\tbad\ttime\n\
                \n\
                2026-10-18 14:03:23.000\tQ\tbrulion.app\tbad level\n\
                2026-10-18 14:03:24.000\tW\tbrulion.sync\ttruncated la";
    let entries = parse_lines(text, &zone());
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].category, "log");
    assert_eq!(entries[0].message, "garbage before");
    assert_eq!(
        entries[1].message,
        "start\ncontinued\nnot a header line\n2026-13-45 99:99:99.999\tI\tbad\ttime\n\
         2026-10-18 14:03:23.000\tQ\tbrulion.app\tbad level"
    );
    assert_eq!(entries[2].level, Level::Warning);
    assert_eq!(entries[2].message, "truncated la");
    assert!(parse_lines("", &zone()).is_empty());
    // Invalid UTF-8 became U+FFFD before it got here (the host's QString::fromUtf8).
    assert_eq!(
        parse_lines(&String::from_utf8_lossy(b"\xff\xfe broken \xc5"), &zone()).len(),
        1
    );
}

#[test]
fn truncation() {
    assert_eq!(truncate_message("krótki"), "krótki");
    let long_text = "ż".repeat(MAX_MESSAGE_CHARS + 10);
    let cut = truncate_message(&long_text);
    assert!(cut.starts_with(&"ż".repeat(MAX_MESSAGE_CHARS)));
    assert!(cut.ends_with("… [+10 chars]"));
    // Never between the halves of a surrogate pair.
    let emoji = "a".repeat(MAX_MESSAGE_CHARS - 1) + "😀😀";
    let cut_emoji = truncate_message(&emoji);
    assert_eq!(cut_emoji.chars().nth(MAX_MESSAGE_CHARS - 1), Some('…'));
    assert!(cut_emoji.ends_with("… [+4 chars]"));
}

#[test]
fn groups() {
    let rows = [
        ("brulion.sync", "sync"),
        ("brulion.sync.webdav", "sync"),
        ("brulion.net", "net"),
        ("qt.network.ssl", "net"),
        ("brulion.vault", "vault"),
        ("brulion.workspace", "vault"),
        ("brulion.index", "index"),
        ("brulion.reminders", "reminders"),
        ("brulion.notify.android", "reminders"),
        ("brulion.io", "io"),
        ("brulion.app", "app"),
        ("brulion.android", "app"),
        ("brulion.syncthingx", "app"),
        ("qml", "system"),
        ("default", "system"),
        ("brulionx", "system"),
    ];
    for (category, group) in rows {
        assert_eq!(category_group(category), group, "{category}");
        assert!(category_groups().contains(&group));
    }
    assert_eq!(CATEGORIES[1], "brulion.sync");
    assert_eq!(CATEGORIES[2], "brulion.net");
    assert!(!verbosity_categories().contains(&"brulion.touchflick"));
}

#[test]
fn formats() {
    let rows: [(i64, &str, &str); 7] = [
        (0, "0 B", "0 ms"),
        (-5, "0 B", "0 ms"),
        (312, "312 B", "312 ms"),
        (14200, "13.9 KB", "14.2 s"),
        (185_000, "180.7 KB", "3 min 05 s"),
        (3_720_000, "3.5 MB", "1 h 02 min"),
        (2 * 1024 * 1024 * 1024, "2.0 GB", "596 h 31 min"),
    ];
    for (value, bytes, ms) in rows {
        assert_eq!(format_bytes(value), bytes, "{value}");
        assert_eq!(format_ms(value), ms, "{value}");
    }
    assert_eq!(
        slow_scope_text("LocalStore flush", 840, "18.4 MB"),
        "LocalStore flush took 840 ms (18.4 MB)"
    );
    assert_eq!(slow_scope_text("x", 14200, ""), "x took 14.2 s");
    assert!(slow_scope_is_slow(100, 100) && !slow_scope_is_slow(99, 100));
}

#[test]
fn time_stamps_in_gaps_and_folds() {
    let z = zone();
    // 2026-03-29 02:30 does not exist in Warsaw: QDateTime moves on by the gap (03:30).
    assert_eq!(
        format_time(at("2026-03-29 02:30:00.000"), &z),
        "2026-03-29 03:30:00.000"
    );
    // 2026-10-25 02:30 happens twice: the first (summer time).
    assert_eq!(
        at("2026-10-25 02:30:00.000") + 7_200_000,
        at("2026-10-25 03:30:00.000")
    );
    for bad in [
        "0000-01-01 00:00:00.000",
        "2026-02-29 00:00:00.000",
        "2026-10-18 24:00:00.000",
        "2026-10-18 14:03:22.51",
        "2026-10-18T14:03:22.517",
        "２026-10-18 14:03:22.517",
    ] {
        assert_eq!(parse_time(bad, &z), None, "{bad}");
    }
}
