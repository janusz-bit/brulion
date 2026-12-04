//! `tst_media.cpp` ported function by function, every row: which files play, `#t=` fragments
//! read and written, the player's times, voice notes' names.

use brulion_media::*;

#[test]
fn kind_of_rows() {
    let rows = [
        ("mp3", "assets/Nagranie 2026-11-20 18.30.mp3", Kind::Audio),
        ("m4a, upper case", "Wykład ŻÓŁW.M4A", Kind::Audio),
        ("ogg", "głos.ogg", Kind::Audio),
        ("mp4", "film.mp4", Kind::Video),
        ("webm", "ekran.webm", Kind::Video),
        ("mkv in a folder", "Wakacje/Zakopane ąę.mkv", Kind::Video),
        ("picture", "okładka.png", Kind::None),
        ("note", "nagranie.mp3.md", Kind::None),
        ("empty", "", Kind::None),
    ];
    for (name, path, kind) in rows {
        assert_eq!(kind_of(path), kind, "{name}");
    }
}

#[test]
fn parse_time_fragment_rows() {
    let rows: [(&str, &str, i64, i64); 52] = [
        ("seconds", "t=83", 83000, -1),
        ("fraction", "t=83.5", 83500, -1),
        ("milliseconds", "t=1.234", 1234, -1),
        ("only a fraction", "t=.5", 500, -1),
        ("zero", "t=0", 0, -1),
        ("mm:ss", "t=01:23", 83000, -1),
        ("m:ss (lenient)", "t=1:23", 83000, -1),
        ("hh:mm:ss", "t=1:02:03", 3_723_000, -1),
        ("hh:mm:ss.f", "t=00:01:02.5", 62500, -1),
        ("long minutes", "t=90:00", 5_400_000, -1),
        ("npt prefix", "t=npt:10", 10000, -1),
        ("NPT, key in upper case", "T=NPT:10", 10000, -1),
        ("start and end", "t=10,20", 10000, 20000),
        ("only an end", "t=,20", -1, 20000),
        ("start, open end", "t=10,", 10000, -1),
        ("times with colons", "t=1:00,1:30", 60000, 90000),
        ("spaces", " t = 12 ", 12000, -1),
        ("percent-encoded", "t=1%3A23%2C1%3A30", 83000, 90000),
        ("1m23s", "t=1m23s", 83000, -1),
        ("1h2m3s", "t=1h2m3s", 3_723_000, -1),
        ("90s", "t=90s", 90000, -1),
        ("5m", "t=5m", 300_000, -1),
        ("2h", "t=2H", 7_200_000, -1),
        ("fractional seconds unit", "t=1.5s", 1500, -1),
        ("with other keys", "autoplay=1&t=42&loop", 42000, -1),
        ("last valid wins", "t=10&t=20", 20000, -1),
        ("an invalid one after a valid one", "t=10&t=abc", 10000, -1),
        ("empty", "", -1, -1),
        ("a heading", "Notatki", -1, -1),
        ("a PDF page", "page=3", -1, -1),
        ("no value", "t=", -1, -1),
        ("only a comma", "t=,", -1, -1),
        ("letters", "t=abc", -1, -1),
        ("negative", "t=-5", -1, -1),
        ("end before start", "t=20,10", -1, -1),
        ("end equals start", "t=10,10", -1, -1),
        ("60 seconds after a colon", "t=1:60", -1, -1),
        ("60 minutes with hours", "t=1:60:00", -1, -1),
        ("four fields", "t=1:2:3:4", -1, -1),
        ("three values", "t=1,2,3", -1, -1),
        ("SMPTE", "t=smpte-30:0:02:00", -1, -1),
        ("clock time", "t=clock:2026-11-20T18:30:00Z", -1, -1),
        ("more than a day", "t=90000", -1, -1),
        ("units out of order", "t=3s2m", -1, -1),
        ("a unit twice", "t=1m2m", -1, -1),
        ("fractional minutes", "t=1.5m", -1, -1),
        ("Arabic-Indic digits", "t=٣", -1, -1),
        ("full-width digits", "t=３", -1, -1),
        ("a word with t", "tt=10", -1, -1),
        // (Rust only) a unit that is no ASCII letter, a Kelvin sign before "npt".
        ("a non-ASCII unit", "t=5ſ", -1, -1),
        ("a long fraction", "t=1.23456789", 1235, -1),
        ("whole seconds with nine digits", "t=86400", 86_400_000, -1),
    ];
    for (name, fragment, start, end) in rows {
        let r = parse_time_fragment(fragment);
        let open = |v: i64| (v >= 0).then_some(v);
        assert_eq!(r.start_ms, open(start), "{name}");
        assert_eq!(r.end_ms, open(end), "{name}");
        assert_eq!(r.is_valid(), start >= 0 || end >= 0, "{name}");
    }
}

#[test]
fn time_fragment_rows() {
    let rows: [(&str, i64, i64, &str); 8] = [
        ("whole seconds", 83000, -1, "t=83"),
        ("tenths", 83500, -1, "t=83.5"),
        ("milliseconds", 1234, -1, "t=1.234"),
        ("zero", 0, -1, "t=0"),
        ("range", 10000, 20000, "t=10,20"),
        ("only an end", -1, 20000, "t=,20"),
        ("nothing", -1, -1, ""),
        ("end before start", 20000, 10000, ""),
    ];
    for (name, start, end, text) in rows {
        let open = |v: i64| (v >= 0).then_some(v);
        let range = TimeRange {
            start_ms: open(start),
            end_ms: open(end),
        };
        assert_eq!(time_fragment(&range), text, "{name}");
        // Written and read back: the same range.
        if !text.is_empty() {
            assert_eq!(parse_time_fragment(text), range, "{name}");
        }
    }
}

#[test]
fn format_time_rows() {
    let rows: [(&str, i64, i64, &str); 9] = [
        ("start", 0, -1, "0:00"),
        ("seconds", 7400, -1, "0:07"),
        ("minute", 83000, -1, "1:23"),
        ("ten minutes", 725_999, -1, "12:05"),
        ("an hour", 3_723_000, -1, "1:02:03"),
        ("hours from the total", 83000, 3_600_000, "0:01:23"),
        ("just under an hour", 3_599_000, 3_599_999, "59:59"),
        ("negative", -500, -1, "0:00"),
        ("long", 36_000_000, -1, "10:00:00"),
    ];
    for (name, ms, total, text) in rows {
        assert_eq!(format_time(ms, total), text, "{name}");
    }
}

#[test]
fn recording_name_rows() {
    let when_text = "2026-11-20 18.30";
    let rows = [
        (
            "Polish",
            "Nagranie",
            "m4a",
            format!("Nagranie {when_text}.m4a"),
        ),
        (
            "English, dot, upper case",
            "Recording",
            ".OGG",
            format!("Recording {when_text}.ogg"),
        ),
        (
            "wav",
            "Nagranie",
            "wav",
            format!("Nagranie {when_text}.wav"),
        ),
        (
            "no extension",
            "Nagranie",
            "",
            format!("Nagranie {when_text}"),
        ),
        (
            "characters a file cannot hold",
            "Notatka: głos/ćwiczenie?",
            "m4a",
            format!("Notatka głos ćwiczenie {when_text}.m4a"),
        ),
        ("no prefix", "", "m4a", format!("{when_text}.m4a")),
    ];
    let when = jiff::civil::date(2026, 11, 20).at(18, 30, 42, 0);
    for (name, prefix, extension, expected) in rows {
        assert_eq!(recording_name(prefix, when, extension), expected, "{name}");
    }
}
