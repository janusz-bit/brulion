//! `tst_notebook_periodic`: weekly and monthly notes in a vault — where a period's note is (the
//! configured folder, another letter case of it, a file that just arrived), its text from the
//! period's template ({{date}} its first day, {{end}} its last, {{week}}, {{title}}, {{month}}, in
//! Polish or English), created once and never over a note another program wrote, without a
//! template empty; the files cleanup never proposes.

mod common;

use brulion_dates::UiLocale;
use brulion_index::VaultIndex;
use brulion_notebook::periodicnotes::{
    EncryptedPeriod, PeriodicNoteFile, encrypted_periodic_at, periodic_note,
};
use brulion_notebook::{
    dialect_config, ensure_periodic_note, existing_periodic_note, new_periodic_text,
    periodic_file_for, unreferenced_files,
};
use brulion_periodic::{Period, period_end};
use brulion_vault::config::VaultConfig;
use brulion_vault::{ChangeSource, VaultFs};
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
        )
        .expect("not encrypted");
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
        )
        .expect("not encrypted");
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
    )
    .expect("not encrypted");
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
    )
    .expect("not encrypted");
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
    )
    .expect("not encrypted");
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
    )
    .expect("not encrypted");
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

#[test]
fn an_encrypted_period_is_never_given_a_plain_sibling() {
    let week_day = date(2026, 12, 24); // ISO week 2026-W52
    let month_day = date(2026, 12, 24); // 2026-12

    for (period, day, config, encrypted, plain) in [
        (
            Period::Week,
            week_day,
            "{}",
            "journals/2026-W52.mdenc",
            "journals/2026-W52.md",
        ),
        (
            Period::Week,
            week_day,
            "{}",
            "journals/2026-W52.MDENC",
            "journals/2026-W52.md",
        ),
        (
            Period::Week,
            week_day,
            "{}",
            "journals/2026-W52.encrypted",
            "journals/2026-W52.md",
        ),
        (
            Period::Week,
            week_day,
            "{}",
            "Journals/2026-W52.mdenc",
            "journals/2026-W52.md",
        ),
        (
            Period::Week,
            week_day,
            r#"{"weeklyFolder": "Dziennik/Świąteczny", "weeklyFileFormat": "yyyy/'Tydzień' ww"}"#,
            "Dziennik/Świąteczny/2026/Tydzień 52.mdenc",
            "Dziennik/Świąteczny/2026/Tydzień 52.md",
        ),
        (
            Period::Month,
            month_day,
            "{}",
            "journals/2026-12.mdenc",
            "journals/2026-12.md",
        ),
        (
            Period::Month,
            month_day,
            "{}",
            "journals/2026-12.MDENC",
            "journals/2026-12.md",
        ),
        (
            Period::Month,
            month_day,
            "{}",
            "journals/2026-12.encrypted",
            "journals/2026-12.md",
        ),
        (
            Period::Month,
            month_day,
            "{}",
            "Journals/2026-12.mdenc",
            "journals/2026-12.md",
        ),
        (
            Period::Month,
            month_day,
            r#"{"monthlyFolder": "Dziennik/Świąteczny", "monthlyFileFormat": "MMMM yyyy"}"#,
            "Dziennik/Świąteczny/grudzień 2026.mdenc",
            "Dziennik/Świąteczny/December 2026.md",
        ),
    ] {
        let mut f = Fixture::open(&[
            (".brulion/config.json", config),
            ("templates/weekly.md", "# Tydzień {{week}}\n- \n"),
            ("templates/monthly.md", "# {{month}}\n- \n"),
            (encrypted, "{}"),
        ]);
        let expected = EncryptedPeriod {
            period,
            path: encrypted.to_owned(),
        };
        let found = periodic_note(&mut f.vault, period, day);
        assert_eq!(found, PeriodicNoteFile::Encrypted(expected.clone()));
        assert_eq!(found.to_open(), encrypted);
        assert_eq!(found.to_write(), Err(expected.clone()));
        assert_eq!(
            existing_periodic_note(&f.vault, period, day),
            encrypted,
            "existing_periodic_note({period:?}, {encrypted})"
        );
        assert_eq!(
            periodic_file_for(&mut f.vault, period, day),
            encrypted,
            "periodic_file_for({period:?}, {encrypted})"
        );
        assert_eq!(
            ensure_periodic_note(
                &mut f.vault,
                period,
                day,
                &now(),
                UiLocale::Polish,
                ChangeSource::User,
            ),
            Err(expected.clone()),
            "ensure_periodic_note({period:?}, {encrypted})"
        );
        assert_eq!(
            encrypted_periodic_at(&mut f.vault, plain),
            Some(expected),
            "encrypted_periodic_at({plain})"
        );
        assert!(!f.exists_behind(plain), "{encrypted}: {plain} was made");
        assert_eq!(f.read_raw(encrypted), b"{}");
    }

    // Newly arrived on disk before rescan, in case/NFD/legacy spellings.
    for (period, day, folder_key, folder, arrived) in [
        (
            Period::Week,
            week_day,
            "weeklyFolder",
            "journals",
            "journals/2026-W52.mdenc",
        ),
        (
            Period::Week,
            week_day,
            "weeklyFolder",
            "journals",
            "journals/2026-W52.MDENC",
        ),
        (
            Period::Week,
            week_day,
            "weeklyFolder",
            "journals",
            "Journals/2026-W52.encrypted",
        ),
        (
            Period::Week,
            week_day,
            "weeklyFolder",
            "Świąteczny/Dziennik",
            "S\u{301}wia\u{328}teczny/Dziennik/2026-W52.mdenc",
        ),
        (
            Period::Month,
            month_day,
            "monthlyFolder",
            "journals",
            "journals/2026-12.mdenc",
        ),
        (
            Period::Month,
            month_day,
            "monthlyFolder",
            "journals",
            "Journals/2026-12.encrypted",
        ),
        (
            Period::Month,
            month_day,
            "monthlyFolder",
            "Świąteczny/Dziennik",
            "S\u{301}wia\u{328}teczny/Dziennik/2026-12.mdenc",
        ),
    ] {
        let config = format!(r#"{{"{folder_key}": "{folder}"}}"#);
        let mut f = Fixture::open(&[(".brulion/config.json", &config)]);
        f.write_behind(arrived, b"{}");
        let expected = brulion_util::paths::normalize(arrived);
        assert_eq!(
            periodic_file_for(&mut f.vault, period, day),
            expected,
            "arrived {arrived}"
        );
        assert_eq!(
            f.vault.read_binary(&expected),
            Some(b"{}".to_vec()),
            "readable {expected}"
        );
    }

    // A plain note that was listed and then replaced on disk by an encrypted one.
    let mut f = Fixture::open(&[("journals/2026-W52.md", "- jawne\n")]);
    f.write_behind("journals/2026-W52.mdenc", b"{}");
    assert!(f.fs.remove_file(&f.abs("journals/2026-W52.md")));
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Week, week_day),
        "journals/2026-W52.mdenc"
    );

    // An encrypted note that was removed from disk is no longer the period's note.
    let mut f = Fixture::open(&[("journals/2026-W52.mdenc", "{}")]);
    assert!(f.fs.remove_file(&f.abs("journals/2026-W52.mdenc")));
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Week, week_day),
        "journals/2026-W52.md"
    );

    // Case-insensitive filesystem preserves the file's actual casing.
    let mut f = Fixture::open(&[]);
    f.fs.set_case_insensitive(true);
    f.write_behind("Journals/2026-W52.mdenc", b"{}");
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Week, week_day),
        "Journals/2026-W52.mdenc"
    );
    assert!(f.vault.open().is_ok());
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Week, week_day),
        "Journals/2026-W52.mdenc"
    );

    // Symlink escape folder is ignored (NFC and NFD).
    let config = r#"{"weeklyFolder": "Świąteczny"}"#;
    for name in ["Świąteczny", "S\u{301}wia\u{328}teczny"] {
        let mut f = Fixture::open(&[(".brulion/config.json", config)]);
        let root = f.vault.root_path().to_owned();
        f.fs.mkdir_p("/poza/tydzien");
        f.fs.write_file("/poza/tydzien/2026-W52.mdenc", b"{}", None);
        assert!(f.fs.symlink("/poza/tydzien", &format!("{root}/{name}")));
        assert_eq!(
            periodic_file_for(&mut f.vault, Period::Week, week_day),
            "Świąteczny/2026-W52.md",
            "{name:?}"
        );
    }

    // Both plain and encrypted exist: plain wins, matching day_note.
    let mut f = Fixture::open(&[
        ("journals/2026-W52.md", "- jawne\n"),
        ("journals/2026-W52.mdenc", "{}"),
        ("journals/2026-12.md", "- jawny miesiąc\n"),
        ("journals/2026-12.mdenc", "{}"),
    ]);
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Week, week_day),
        "journals/2026-W52.md"
    );
    assert_eq!(
        periodic_file_for(&mut f.vault, Period::Month, month_day),
        "journals/2026-12.md"
    );
}
