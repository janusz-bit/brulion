//! Port of the journal functions of `tests/core/markdown/tst_markdown_edit.cpp`: journalPaths,
//! journalDates, journalDatesOfLinkTargets, journalRoundTrip (+ _data), journalNestedDisagreement,
//! journalPolishNames. (The file's other functions — task edits, block ids, renames, templates,
//! endToEnd — belong to other modules' ports.)

use brulion_dates::QtLocale;
use brulion_markdown::{
    VaultConfig, journal_date_from_link_target, journal_date_from_path, journal_path_for_date,
};
use jiff::civil::date;

fn config(format: &str, folder: &str) -> VaultConfig {
    VaultConfig {
        journal_file_format: format.to_string(),
        journals_folder: folder.to_string(),
        ..VaultConfig::default()
    }
}

fn journals(format: &str) -> VaultConfig {
    config(format, "journals")
}

#[test]
fn journal_paths() {
    let def = VaultConfig::default();
    let c = QtLocale::C;
    assert_eq!(
        journal_path_for_date(date(2026, 10, 14), &def, c),
        "journals/2026-10-14.md"
    );
    assert_eq!(
        journal_path_for_date(date(2026, 10, 14), &journals("yyyy_MM_dd"), c),
        "journals/2026_10_14.md"
    );
    assert_eq!(
        journal_path_for_date(
            date(2026, 1, 5),
            &config("yyyy/MM/yyyy-MM-dd", "Dziennik/"),
            c
        ),
        "Dziennik/2026/01/2026-01-05.md"
    );
    assert_eq!(
        journal_path_for_date(date(2026, 10, 14), &config("yyyy-MM-dd", ""), c),
        "2026-10-14.md"
    );
    assert_eq!(
        journal_path_for_date(date(2026, 10, 4), &journals("d MMM yyyy"), c),
        "journals/4 Oct 2026.md"
    );
    assert_eq!(
        journal_path_for_date(
            date(2026, 10, 14),
            &journals("yyyy-MM-dd dddd"),
            QtLocale::Polish
        ),
        "journals/2026-10-14 środa.md"
    );
    // Formats that do not round-trip fall back to yyyy-MM-dd.
    assert_eq!(
        journal_path_for_date(date(2026, 10, 14), &journals("MM-dd"), c),
        "journals/2026-10-14.md"
    );
    assert_eq!(
        journal_path_for_date(date(2026, 10, 14), &journals(""), c),
        "journals/2026-10-14.md"
    );
}

#[test]
fn journal_dates() {
    let def = VaultConfig::default();
    let d = Some(date(2026, 10, 14));
    assert_eq!(journal_date_from_path("journals/2026-10-14.md", &def), d);
    assert_eq!(journal_date_from_path("Journals/2026-10-14.md", &def), d);
    assert_eq!(journal_date_from_path("journals/2026_10_14.md", &def), d);
    for p in [
        "pages/2026-10-14.md",
        "journals/2026-10-14.png",
        "journals/2026-02-30.md",
        "journals/2026-1-5.md",
        "journals/Notatki.md",
        "journals/sub/2026-10-14.md",
        "journals2026-10-14.md",
    ] {
        assert!(journal_date_from_path(p, &def).is_none(), "{p}");
    }
    let root = config("yyyy-MM-dd", "");
    assert_eq!(journal_date_from_path("2026-10-14.md", &root), d);
    assert!(journal_date_from_path("Projekt.md", &root).is_none());
}

#[test]
fn journal_dates_of_link_targets() {
    let def = VaultConfig::default();
    let d = Some(date(2026, 10, 14));
    assert_eq!(journal_date_from_link_target("2026-10-14", &def), d);
    assert_eq!(journal_date_from_link_target(" 2026-10-14.md ", &def), d);
    assert_eq!(
        journal_date_from_link_target("journals/2026-10-14", &def),
        d
    );
    assert_eq!(journal_date_from_link_target("2026_10_14", &def), d); // Logseq's names
    for t in [
        "Żółw",
        "2026-02-30",
        "2026-1-5",
        "Projekty/2026-10-14",
        "",
        "2026",
        "14.10.2026",
    ] {
        assert!(journal_date_from_link_target(t, &def).is_none(), "{t}");
    }
    // The vault's own format: links as its daily notes are named.
    let dots = config("dd.MM.yyyy", "Dziennik");
    assert_eq!(journal_date_from_link_target("14.10.2026", &dots), d);
    assert_eq!(
        journal_date_from_link_target("Dziennik/14.10.2026", &dots),
        d
    );
    assert_eq!(journal_date_from_link_target("2026-10-14", &dots), d); // ISO always
    let polish = journals("d MMMM yyyy");
    assert_eq!(
        journal_date_from_link_target("4 października 2026", &polish),
        Some(date(2026, 10, 4))
    );
}

#[test]
fn journal_round_trip() {
    for format in [
        "yyyy-MM-dd",
        "yyyy_MM_dd",
        "dd.MM.yyyy",
        "yyyy/MM/dd",
        "MMM d, yyyy",
        "yyyy/MM/yyyy-MM-dd",
        "yyyy/MM-MMMM/yyyy-MM-dd-dddd",
        "yyyy/yyyy-MM-dd dddd",
    ] {
        let c = journals(format);
        for d in [
            date(2026, 1, 1),
            date(2026, 1, 5),
            date(2026, 2, 28),
            date(2028, 2, 29),
            date(2026, 10, 14),
            date(2026, 12, 31),
        ] {
            let p = journal_path_for_date(d, &c, QtLocale::C);
            assert_eq!(journal_date_from_path(&p, &c), Some(d), "{format}: {p}");
        }
    }
}

#[test]
fn journal_nested_disagreement() {
    let c = journals("yyyy/MM/yyyy-MM-dd");
    assert!(journal_date_from_path("journals/2025/10/2026-10-14.md", &c).is_none());
    assert!(journal_date_from_path("journals/2026/11/2026-10-14.md", &c).is_none());
}

#[test]
fn journal_polish_names() {
    let c = journals("yyyy-MM-dd dddd");
    let d = Some(date(2026, 10, 14));
    assert_eq!(
        journal_date_from_path("journals/2026-10-14 środa.md", &c),
        d
    );
    assert_eq!(
        journal_date_from_path("journals/2026-10-14 Wednesday.md", &c),
        d
    );
    assert!(journal_date_from_path("journals/2026-10-14 czwartek.md", &c).is_none());
    let months = journals("d MMMM yyyy");
    assert_eq!(
        journal_date_from_path("journals/14 października 2026.md", &months),
        d
    );
}
