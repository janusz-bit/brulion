//! The differential test of `date_time_from_iso` and `date_from_iso`: every text of
//! `qt_isodatetime.txt` (written by `oracle/isodatetime.py` from what Qt 6.12's
//! `QDateTime::fromString(text, Qt::ISODate)` and `QDate::fromString(text, Qt::ISODate)` answered,
//! with TZ=UTC) must give Qt's fields, zone and date.

use brulion_qt::{IsoZone, date_from_iso, date_time_from_iso};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

/// `QDate`'s "yyyy" as `toString()` writes it: four digits, a "+" before a fifth.
fn year(y: i32) -> String {
    if y > 9999 {
        format!("+{y}")
    } else {
        format!("{y:04}")
    }
}

fn answer(text: &str) -> String {
    let t = match date_time_from_iso(text) {
        None => "INVALID".to_owned(),
        Some(t) => {
            let (spec, offset) = match t.zone {
                IsoZone::Local => ('L', 0),
                IsoZone::Utc => ('U', 0),
                IsoZone::Offset(s) => ('O', s),
            };
            format!(
                "{}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03} {spec} {offset}",
                year(t.year),
                t.month,
                t.day,
                t.hour,
                t.minute,
                t.second,
                t.msec
            )
        }
    };
    let d = date_from_iso(text).map_or("INVALID".to_owned(), |(y, m, d)| {
        format!("{}-{m:02}-{d:02}", year(y))
    });
    format!("{t} {d}")
}

#[test]
fn every_text_as_qt_reads_it() {
    let mut failures = Vec::new();
    let mut checked = 0;
    for line in include_str!("qt_isodatetime.txt").lines() {
        let (input, expected) = line.split_once('\t').expect("a tab");
        let text = String::from_utf8(unhex(input)).expect("UTF-8");
        let ours = answer(&text);
        if ours != expected {
            failures.push(format!("{text:?}: qt {expected:?}, ours {ours:?}"));
        }
        checked += 1;
    }
    assert_eq!(checked, 5121);
    assert!(
        failures.is_empty(),
        "{} of {checked} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn polish_and_edge_rows() {
    let t = date_time_from_iso("2026-11-29T10:12:05.9995+01:00").unwrap();
    assert_eq!((t.hour, t.minute, t.second, t.msec), (10, 12, 6, 0));
    assert_eq!(t.offset_seconds(), Some(3600));
    assert_eq!(date_time_from_iso("2026-11-29T24:00").unwrap().day, 30);
    assert!(date_time_from_iso("2026-11-29Tżółw").is_none());
    assert_eq!(date_from_iso("2026—11—29"), Some((2026, 11, 29)));
    let end = date_time_from_iso("9999-12-31T24:00").unwrap();
    assert_eq!((end.year, end.month, end.day), (10000, 1, 1));
}

#[test]
fn milliseconds_since_the_epoch() {
    let ms = |text: &str, local: i32| date_time_from_iso(text).unwrap().utc_ms(local);
    assert_eq!(ms("1970-01-01T00:00:00Z", 0), 0);
    assert_eq!(ms("2026-11-22T18:00:00Z", 0), 1_795_370_400_000);
    assert_eq!(ms("2026-11-22T18:00:00.413+00:00", 0), 1_795_370_400_413);
    assert_eq!(ms("2026-11-22T19:00:00+01:00", 0), 1_795_370_400_000);
    assert_eq!(
        ms("2026-11-22T18:00:00-05:30", 0),
        1_795_370_400_000 + 19_800_000
    );
    // A local time takes the zone the caller gives.
    assert_eq!(ms("2026-11-22T19:00:00", 3600), 1_795_370_400_000);
    assert_eq!(ms("2026-11-22T18:00:00", 0), 1_795_370_400_000);
    assert_eq!(ms("1969-12-31T23:59:59.999Z", 0), -1);
    assert_eq!(ms("2024-02-29T00:00:00Z", 0), 1_709_164_800_000);
}
