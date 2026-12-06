//! `tst_notebook_periodic`: weekly and monthly notes in a vault — where a period's note is (the
//! configured folder, another letter case of it, a file that just arrived), its text from the
//! period's template ({{date}} its first day, {{end}} its last, {{week}}, {{title}}, {{month}}, in
//! Polish or English), created once and never over a note another program wrote, without a
//! template empty; the files cleanup never proposes.

mod common;

use brulion_dates::UiLocale;
use brulion_index::VaultIndex;
use brulion_notebook::{
    dialect_config, ensure_periodic_note, existing_periodic_note, new_periodic_text,
    periodic_file_for, unreferenced_files,
};
use brulion_periodic::{Period, period_end};
use brulion_vault::ChangeSource;
use brulion_vault::config::VaultConfig;
use common::{Fixture, now_at};
use jiff::civil::{Date, date};

fn now() -> brulion_dates::Now {
    now_at(date(2026, 11, 3).at(10, 30, 0, 0))
}

const TEMPLATES: [(&str, &str); 2] = [
    (
        "templates/weekly.md",
        "# Tydzień {{week}}: {{date:d.MM}}–{{end:d.MM.yyyy}} ({{title}})\n- \n",
    ),
    (
        "templates/monthly.md",
        "## {{month}} {{date:yyyy}}: {{date:d}}–{{end:d}} ({{weekday}})\n- \n",
    ),
];

#[test]
fn from_the_template() {
    // (name, period, date, English, path, text)
    let rows: Vec<(&str, Period, Date, bool, &str, &str)> = vec![
        (
            "week",
            Period::Week,
            date(2026, 11, 5),
            false,
            "journals/2026-W45.md",
            "# Tydzień 45: 2.11–8.11.2026 (2026-W45)\n- \n",
        ),
        (
            "week 53 across the year",
            Period::Week,
            date(2027, 1, 2),
            false,
            "journals/2026-W53.md",
            "# Tydzień 53: 28.12–3.01.2027 (2026-W53)\n- \n",
        ),
        (
            "month",
            Period::Month,
            date(2026, 2, 14),
            false,
            "journals/2026-02.md",
            "## luty 2026: 1–28 (niedziela)\n- \n",
        ),
        (
            "month in English",
            Period::Month,
            date(2024, 2, 14),
            true,
            "journals/2024-02.md",
            "## February 2024: 1–29 (Thursday)\n- \n",
        ),
    ];
    for (name, period, day, english, path, text) in rows {
        let mut f = Fixture::open(&TEMPLATES);
        let locale = if english {
            UiLocale::English
        } else {
            UiLocale::Polish
        };
        assert_eq!(periodic_file_for(&mut f.vault, period, day), path, "{name}");
        assert!(
            existing_periodic_note(&f.vault, period, day).is_empty(),
            "{name}"
        );
        assert_eq!(
            new_periodic_text(&mut f.vault, period, day, &now(), locale),
            text,
            "{name}"
        );
        let note = ensure_periodic_note(
            &mut f.vault,
            period,
            day,
            &now(),
            locale,
            ChangeSource::User,
        );
        assert_eq!(note.path, path, "{name}");
        assert!(note.created, "{name}");
        assert!(note.error.is_empty(), "{name}");
        assert_eq!(f.read_str(path), text, "{name}");
        // Again (any day of the period): it exists, nothing written.
        f.write_behind(path, b"- moje\n");
        let end = period_end(period, day).expect("an end");
        let again = ensure_periodic_note(
            &mut f.vault,
            period,
            end,
            &now(),
            locale,
            ChangeSource::User,
        );
        assert_eq!(again.path, path, "{name}");
        assert!(!again.created, "{name}");
        assert_eq!(f.read_raw(path), b"- moje\n", "{name}");
        assert_eq!(
            existing_periodic_note(&f.vault, period, day),
            path,
            "{name}"
        );
    }
}

#[test]
fn without_template_empty() {
    let mut f = Fixture::open(&[]);
    let day = date(2026, 11, 3);
    assert_eq!(
        new_periodic_text(&mut f.vault, Period::Week, day, &now(), UiLocale::Polish),
        ""
    );
    let note = ensure_periodic_note(
        &mut f.vault,
        Period::Month,
        day,
        &now(),
        UiLocale::Polish,
        ChangeSource::User,
    );
    assert_eq!(note.path, "journals/2026-11.md");
    assert!(note.created);
    assert!(f.exists_behind("journals/2026-11.md"));
    assert_eq!(f.read_raw("journals/2026-11.md"), b"");
}

#[test]
fn configured_folder_and_format() {
    let mut f = Fixture::open(&[
        (
            ".brulion/config.json",
            r#"{"journalsFolder": "Dziennik", "weeklyFolder": "Dziennik/Tygodnie", "weeklyFileFormat": "yyyy/'Tydzień' ww", "monthlyFileFormat": "MMMM yyyy", "weeklyTemplate": "szablony/tydzień.md"}"#,
        ),
        (
            "szablony/tydzień.md",
            "Od {{date:dddd d MMMM}} do {{end:dddd d MMMM}}\n",
        ),
    ]);
    let day = date(2026, 11, 3);
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Week, day),
        "Dziennik/Tygodnie/2026/Tydzień 45.md"
    );
    assert_eq!(
        new_periodic_text(&mut f.vault, Period::Week, day, &now(), UiLocale::Polish),
        "Od poniedziałek 2 listopada do niedziela 8 listopada\n"
    );
    // The monthly notes follow the journals folder; the default template is not there.
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Month, day),
        "Dziennik/November 2026.md"
    );
    assert_eq!(
        new_periodic_text(&mut f.vault, Period::Month, day, &now(), UiLocale::Polish),
        ""
    );
    let week = ensure_periodic_note(
        &mut f.vault,
        Period::Week,
        date(2026, 11, 8),
        &now(),
        UiLocale::Polish,
        ChangeSource::User,
    );
    assert!(week.created);
    assert!(f.exists_behind("Dziennik/Tygodnie/2026/Tydzień 45.md"));
}

#[test]
fn existing_under_other_names() {
    // A Polish month name and a capitalised folder from another device: no second note.
    let mut f = Fixture::open(&[
        (
            ".brulion/config.json",
            r#"{"monthlyFileFormat": "MMMM yyyy"}"#,
        ),
        ("Journals/listopad 2026.md", "- z innego urządzenia\n"),
        ("Journals/2026-W45.md", "- tydzień\n"),
    ]);
    assert_eq!(
        existing_periodic_note(&f.vault, Period::Month, date(2026, 11, 20)),
        "Journals/listopad 2026.md"
    );
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Month, date(2026, 11, 20)),
        "Journals/listopad 2026.md"
    );
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Week, date(2026, 11, 2)),
        "Journals/2026-W45.md"
    );
    let note = ensure_periodic_note(
        &mut f.vault,
        Period::Month,
        date(2026, 11, 1),
        &now(),
        UiLocale::Polish,
        ChangeSource::User,
    );
    assert_eq!(note.path, "Journals/listopad 2026.md");
    assert!(!note.created);
    // The configured spelling wins when both are there.
    f.write_behind("journals/2026-W45.md", b"- tu\n");
    let _ = f.vault.rescan();
    f.vault.process_pending_events();
    assert_eq!(
        existing_periodic_note(&f.vault, Period::Week, date(2026, 11, 2)),
        "journals/2026-W45.md"
    );
}

#[test]
fn file_that_just_arrived() {
    let mut f = Fixture::open(&[]);
    // Synced in a moment ago: the vault has not listed it yet, it is not written over.
    f.write_behind("journals/2026-W45.md", b"- z Syncthinga\n");
    let day = date(2026, 11, 3);
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Week, day),
        "journals/2026-W45.md"
    );
    let note = ensure_periodic_note(
        &mut f.vault,
        Period::Week,
        day,
        &now(),
        UiLocale::Polish,
        ChangeSource::User,
    );
    assert!(!note.created);
    assert_eq!(f.read_raw("journals/2026-W45.md"), b"- z Syncthinga\n");
}

#[test]
fn cleanup_keeps_them() {
    // Weekly and monthly notes and their templates are no files "nothing refers to".
    // The templates themselves are outside the templates folder.
    let config = VaultConfig {
        templates_folder: "szablony".into(),
        ..VaultConfig::default()
    };
    let mut index = VaultIndex::default();
    index.set_config(dialect_config(&config));
    for path in [
        "journals/2026-W45.md",
        "journals/2026-11.md",
        "templates/weekly.md",
        "templates/monthly.md",
        "Samotna.md",
    ] {
        index.update(path, "- tekst\n");
    }
    let left: Vec<String> = unreferenced_files(&index, &config)
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(left, vec!["Samotna.md".to_owned()]);
}
