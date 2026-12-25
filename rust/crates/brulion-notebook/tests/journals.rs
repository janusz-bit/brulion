//! `tst_notebook_journals`: appending a block keeps every other byte (line endings, a BOM, no
//! final newline) and fills a template's empty last bullet; free text becomes one block; the note
//! of a day is found under any name the journal folder accepts and created from the journal
//! template (in Polish or English, with the configured file name format; `new_journal_text`
//! without writing), never over a note another program created a moment ago.

mod common;

use brulion_dates::{UiLocale, ui_locale_or};
use brulion_notebook::{
    DayNote, EncryptedDay, EncryptedDays, append_block, block_from_text, day_note,
    encrypted_day_at, ensure_journal, existing_journal, journal_file_for, new_journal_text,
    template_text,
};
use brulion_vault::{ChangeSource, VaultFs};
use common::{Fixture, now};
use jiff::ToSpan;
use jiff::civil::date;

#[test]
fn append_block_rows() {
    // (name, content, block, expected)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        ("empty note", "", "- [ ] Kupić mleko", "- [ ] Kupić mleko\n"),
        ("LF", "- a\n", "- b", "- a\n- b\n"),
        (
            "CRLF",
            "- a\r\n- b\r\n",
            "- c\n  dalej",
            "- a\r\n- b\r\n- c\r\n  dalej\r\n",
        ),
        ("no final newline", "- a", "- b", "- a\n- b\n"),
        (
            "no final newline, CRLF",
            "- a\r\n- b",
            "- c",
            "- a\r\n- b\r\n- c\r\n",
        ),
        ("trailing blank lines", "- a\n\n\n", "- b", "- a\n- b\n"),
        (
            "template's empty bullet",
            "## Plan dnia\n- \n",
            "- [ ] Zadzwonić do Łukasza",
            "## Plan dnia\n- [ ] Zadzwonić do Łukasza\n",
        ),
        (
            "empty bullet with CRLF",
            "# Środa\r\n-\r\n\r\n",
            "- notatka",
            "# Środa\r\n- notatka\r\n",
        ),
        ("a BOM stays", "\u{FEFF}- a\n", "- ż", "\u{FEFF}- a\n- ż\n"),
        ("lone CR", "- a\r- b\r", "- c", "- a\r- b\r- c\r"),
        ("blank block", "- a\n", "  \n", "- a\n"),
        ("only blank lines", "\n\n", "- x", "- x\n"),
    ];
    for (name, content, block, expected) in rows {
        assert_eq!(append_block(content, block), expected, "{name}");
    }
}

#[test]
fn block_from_text_rows() {
    let rows: Vec<(&str, &str, &str)> = vec![
        ("one line", "Pomysł na prezent", "- Pomysł na prezent"),
        ("list marker kept", "* gwiazdka", "* gwiazdka"),
        ("numbered", "1. pierwszy", "1. pierwszy"),
        ("task", "- [ ] zadanie", "- [ ] zadanie"),
        (
            "more lines",
            "\n  Zakupy:\r\nmleko\n  chleb \n\n",
            "- Zakupy:\n  mleko\n  chleb",
        ),
        ("blank", " \n\t\n", ""),
        ("dash without space is text", "-5 stopni", "- -5 stopni"),
    ];
    for (name, text, block) in rows {
        assert_eq!(block_from_text(text), block, "{name}");
    }
}

/// What a new daily note starts with (a dry run shows it): the template filled for its day.
#[test]
fn new_journal_text_fills_the_template() {
    let mut f = Fixture::open(&[("templates/journal.md", "# {{weekday}} {{date}}\n- \n")]);
    let day = date(2026, 10, 15);
    assert_eq!(
        new_journal_text(&mut f.vault, day, &now(), UiLocale::Polish),
        "# czwartek 2026-10-15\n- \n"
    );
    assert_eq!(
        new_journal_text(&mut f.vault, day, &now(), UiLocale::English),
        "# Thursday 2026-10-15\n- \n"
    );
    assert!(!f.exists_behind("journals")); // never writes
    let mut plain = Fixture::open(&[]);
    assert_eq!(
        new_journal_text(&mut plain.vault, day, &now(), UiLocale::Polish),
        ""
    );
}

#[test]
fn ensure_journal_from_the_template() {
    for (language, expected) in [
        ("pl", "# środa 2026-10-14\n- \n"),
        ("en", "# Wednesday 2026-10-14\n- \n"),
    ] {
        let mut f = Fixture::open(&[("templates/journal.md", "# {{weekday}} {{date}}\n- \n")]);
        let day = date(2026, 10, 14);
        let j = ensure_journal(
            &mut f.vault,
            day,
            &now(),
            ui_locale_or(language),
            ChangeSource::User,
        )
        .expect("not encrypted");
        assert_eq!(j.path, "journals/2026-10-14.md", "{language}");
        assert!(j.created, "{language}");
        assert_eq!(f.read_str("journals/2026-10-14.md"), expected, "{language}");
        // Again: it exists, nothing written.
        f.write_behind("journals/2026-10-14.md", b"- moje\n");
        let again = ensure_journal(
            &mut f.vault,
            day,
            &now(),
            ui_locale_or(language),
            ChangeSource::User,
        )
        .expect("not encrypted");
        assert_eq!(again.path, j.path, "{language}");
        assert!(!again.created, "{language}");
        assert_eq!(
            f.read_raw("journals/2026-10-14.md"),
            b"- moje\n",
            "{language}"
        );
    }
}

#[test]
fn journal_file_format_and_folder() {
    let mut f = Fixture::open(&[
        (
            ".brulion/config.json",
            r#"{"journalsFolder": "Dziennik", "journalFileFormat": "dd.MM.yyyy"}"#,
        ),
        ("templates/journal.md", "- {{date:dddd, d MMMM yyyy}}\n"),
    ]);
    let day = date(2026, 10, 14);
    assert_eq!(
        journal_file_for(&mut f.vault, day),
        "Dziennik/14.10.2026.md"
    );
    let j = ensure_journal(
        &mut f.vault,
        day,
        &now(),
        UiLocale::Polish,
        ChangeSource::User,
    )
    .expect("not encrypted");
    assert_eq!(j.path, "Dziennik/14.10.2026.md");
    assert_eq!(
        f.read_str("Dziennik/14.10.2026.md"),
        "- środa, 14 października 2026\n"
    );
}

#[test]
fn existing_notes_under_other_names() {
    // Logseq's name and a capitalised folder from another device: no second note for the day.
    let mut f = Fixture::open(&[
        ("journals/2026_10_14.md", "- z Logseqa\n"),
        ("Journals/2026-10-13.md", "- inny\n"),
    ]);
    let d14 = date(2026, 10, 14);
    assert_eq!(
        journal_file_for(&mut f.vault, d14),
        "journals/2026_10_14.md"
    );
    assert_eq!(existing_journal(&f.vault, d14), "journals/2026_10_14.md");
    let j = ensure_journal(
        &mut f.vault,
        d14,
        &now(),
        UiLocale::Polish,
        ChangeSource::User,
    )
    .expect("not encrypted");
    assert_eq!(j.path, "journals/2026_10_14.md");
    assert!(!j.created);
    assert_eq!(f.read_raw("journals/2026_10_14.md"), b"- z Logseqa\n");
    assert_eq!(
        journal_file_for(&mut f.vault, date(2026, 10, 13)),
        "Journals/2026-10-13.md"
    );
    assert!(existing_journal(&f.vault, date(2026, 10, 12)).is_empty());
    assert_eq!(
        journal_file_for(&mut f.vault, date(2026, 10, 12)),
        "journals/2026-10-12.md"
    );
}

/// The encrypted page of a day is its note, under every name a daily note may have, listed by the
/// vault or just arrived: a writer of plain text gets no path, and no plain file appears.
#[test]
fn an_encrypted_day_is_no_place_for_plain_text() {
    let day = date(2026, 12, 24);
    for (config, encrypted, plain) in [
        ("{}", "journals/2026-12-24.mdenc", "journals/2026-12-24.md"),
        ("{}", "journals/2026-12-24.MDENC", "journals/2026-12-24.md"),
        (
            "{}",
            "journals/2026-12-24.encrypted",
            "journals/2026-12-24.md",
        ),
        ("{}", "journals/2026_12_24.mdenc", "journals/2026-12-24.md"),
        ("{}", "Journals/2026-12-24.mdenc", "journals/2026-12-24.md"),
        (
            r#"{"journalsFolder": "Dziennik/Świąteczny", "journalFileFormat": "dd.MM.yyyy"}"#,
            "Dziennik/Świąteczny/24.12.2026.mdenc",
            "Dziennik/Świąteczny/24.12.2026.md",
        ),
        (
            r#"{"journalsFolder": ""}"#,
            "2026-12-24.mdenc",
            "2026-12-24.md",
        ),
    ] {
        let mut f = Fixture::open(&[
            (".brulion/config.json", config),
            ("templates/journal.md", "# {{date}}\n- \n"),
            (encrypted, "{}"),
        ]);
        let expected = EncryptedDay {
            path: encrypted.to_owned(),
        };
        let found = day_note(&mut f.vault, day);
        assert_eq!(found, DayNote::Encrypted(expected.clone()));
        assert_eq!(found.to_open(), encrypted);
        assert_eq!(found.to_write(), Err(expected.clone()));
        let refused = ensure_journal(
            &mut f.vault,
            day,
            &now(),
            UiLocale::Polish,
            ChangeSource::User,
        );
        assert_eq!(refused, Err(expected.clone()));
        assert!(!f.exists_behind(plain), "{encrypted}: {plain} was made");
        assert_eq!(f.read_raw(encrypted), b"{}");
        assert_eq!(
            encrypted_day_at(&mut f.vault, plain),
            Some(expected),
            "{plain}"
        );
    }

    // Ones that a sync wrote a moment ago, which the vault has not listed: the disk has the names
    // their own devices gave them, in another letter case, Unicode form or format.
    for (folder, arrived) in [
        ("journals", "journals/2026-12-24.mdenc"),
        ("journals", "journals/2026-12-24.MDENC"),
        ("journals", "journals/2026_12_24.mdenc"),
        ("journals", "Journals/2026-12-24.encrypted"),
        (
            "Świąteczny/Dziennik",
            "S\u{301}wia\u{328}teczny/Dziennik/2026-12-24.mdenc",
        ),
    ] {
        let config = format!(r#"{{"journalsFolder": "{folder}"}}"#);
        let mut f = Fixture::open(&[(".brulion/config.json", &config)]);
        f.write_behind(arrived, b"{}");
        let expected = brulion_util::paths::normalize(arrived);
        assert_eq!(day_note(&mut f.vault, day).to_open(), expected);
        let refused = ensure_journal(
            &mut f.vault,
            day,
            &now(),
            UiLocale::Polish,
            ChangeSource::User,
        );
        assert_eq!(
            refused,
            Err(EncryptedDay {
                path: expected.clone()
            })
        );
        // The name it is answered by is the one it is read by.
        assert_eq!(f.vault.read_binary(&expected), Some(b"{}".to_vec()));
    }

    // One the vault lists and another device took away since is no page of the day any more.
    let mut f = Fixture::open(&[("journals/2026-12-24.mdenc", "{}")]);
    let gone = format!("{}/journals/2026-12-24.mdenc", f.vault.root_path());
    assert!(f.fs.remove_file(&gone));
    assert_eq!(
        day_note(&mut f.vault, day),
        DayNote::Plain("journals/2026-12-24.md".to_owned())
    );
}

/// An import of years of days asks once what is encrypted, and hears of each day what a writer of
/// that day alone hears.
#[test]
fn the_encrypted_days_of_an_import_are_looked_up_once() {
    let mut f = Fixture::open(&[
        ("journals/2026_12_24.mdenc", "{}"),
        ("journals/2026-12-22.mdenc", "{}"),
        ("journals/2026_12_22.md", "- jawne\n"),
        ("Projekty/2026-12-21.mdenc", "{}"),
    ]);
    f.write_behind("Journals/2026-12-23.encrypted", b"{}");
    let mut days = EncryptedDays::new(&f.vault);
    for path in [
        "journals/2026-12-24.md",
        "journals/2026-12-23.md",
        "journals/2026-12-22.md",
        "journals/2026_12_22.md",
        "journals/2026-12-21.md",
        "Projekty/2026-12-21.md",
        "assets/zdjęcie.png",
    ] {
        let alone = encrypted_day_at(&mut f.vault, path);
        assert_eq!(days.at(&mut f.vault, path), alone, "{path}");
    }
    assert!(days.at(&mut f.vault, "journals/2026-12-24.md").is_some());
    assert!(days.at(&mut f.vault, "journals/2026-12-23.md").is_some());

    // An encrypted page the import itself brings.
    assert_eq!(days.at(&mut f.vault, "journals/2026-12-20.mdenc"), None);
    f.write_behind("journals/2026-12-20.mdenc", b"{}");
    assert!(days.at(&mut f.vault, "journals/2026_12_20.md").is_some());

    let listings = f.fs.listings();
    for day in date(2020, 1, 1).series(1.day()).take(500) {
        let path = day.strftime("journals/%Y_%m_%d.md").to_string();
        assert_eq!(days.at(&mut f.vault, &path), None);
    }
    assert_eq!(f.fs.listings(), listings);

    // A plain page on the list that a sync has put the encrypted one in the place of, in a folder
    // no new page would go into.
    let config = r#"{"journalFileFormat": "yyyy/MMMM/dd"}"#;
    let mut f = Fixture::open(&[
        (".brulion/config.json", config),
        ("journals/2026/grudnia/24.md", "- jawne\n"),
    ]);
    f.write_behind("journals/2026/grudnia/24.mdenc", b"{}");
    f.fs.remove_file(&f.abs("journals/2026/grudnia/24.md"));
    let mut days = EncryptedDays::new(&f.vault);
    let path = "journals/2026/December/24.md";
    let alone = encrypted_day_at(&mut f.vault, path);
    assert!(alone.is_some());
    assert_eq!(days.at(&mut f.vault, path), alone);

    // A format with folders of its own: each is read once.
    let config = r#"{"journalFileFormat": "yyyy/yyyy-MM-dd"}"#;
    let mut f = Fixture::open(&[(".brulion/config.json", config)]);
    f.write_behind("journals/2026/2026-12-24.mdenc", b"{}");
    let mut days = EncryptedDays::new(&f.vault);
    for (path, is_encrypted) in [
        ("journals/2026/2026-12-23.md", false),
        ("journals/2026/2026-12-24.md", true),
    ] {
        let alone = encrypted_day_at(&mut f.vault, path);
        assert_eq!(alone.is_some(), is_encrypted, "{path}");
        assert_eq!(days.at(&mut f.vault, path), alone, "{path}");
    }
}

/// A day that just arrived encrypted lies in the journals' folder itself, and new pages go into
/// folders below it.
#[test]
fn an_import_finds_an_encrypted_day_above_the_folders_of_new_pages() {
    let config = r#"{"journalFileFormat": "yyyy/MM/dd"}"#;
    let mut f = Fixture::open(&[(".brulion/config.json", config)]);
    f.write_behind("journals/2026-12-22.mdenc", b"{}");
    let mut days = EncryptedDays::new(&f.vault);
    let path = "journals/2026/12/22.md";
    let alone = encrypted_day_at(&mut f.vault, path);
    assert!(alone.is_some());
    assert_eq!(days.at(&mut f.vault, path), alone);
}

/// macOS and Windows keep the letter case of a name and ignore it: the day is answered by the name
/// its file has, the one its key is kept under.
#[test]
fn an_encrypted_day_has_the_name_of_its_file_where_case_is_ignored() {
    let day = date(2026, 12, 24);
    let mut listed = Fixture::open(&[]);
    listed.fs.set_case_insensitive(true);
    listed.write_behind("Journals/2026-12-24.mdenc", b"{}");
    assert_eq!(
        day_note(&mut listed.vault, day).to_open(),
        "Journals/2026-12-24.mdenc"
    );
    assert!(listed.vault.open().is_ok());
    assert_eq!(
        day_note(&mut listed.vault, day).to_open(),
        "Journals/2026-12-24.mdenc"
    );
}

/// A folder that is a link to outside the notebook is not the notebook's, whatever Unicode form its
/// name has: what is in it is no page of the day.
#[test]
fn a_linked_folder_has_no_page_of_the_day() {
    let config = r#"{"journalsFolder": "Świąteczny"}"#;
    for name in ["Świąteczny", "S\u{301}wia\u{328}teczny"] {
        let mut f = Fixture::open(&[(".brulion/config.json", config)]);
        let root = f.vault.root_path().to_owned();
        f.fs.mkdir_p("/poza/dziennik");
        f.fs.write_file("/poza/dziennik/2026-12-24.mdenc", b"{}", None);
        assert!(f.fs.symlink("/poza/dziennik", &format!("{root}/{name}")));
        assert_eq!(
            day_note(&mut f.vault, date(2026, 12, 24)),
            DayNote::Plain("Świąteczny/2026-12-24.md".to_owned()),
            "{name:?}"
        );
    }
}

#[test]
fn a_day_with_both_files_is_its_plain_one() {
    let day = date(2026, 12, 24);
    // (Also when the plain one has another name than a new one would get.)
    for plain in ["journals/2026-12-24.md", "journals/2026_12_24.md"] {
        let mut f = Fixture::open(&[
            (plain, "- jawne\n"),
            ("journals/2026-12-24.mdenc", "{}"),
            ("Projekty/2026-12-24.mdenc", "{}"),
        ]);
        assert_eq!(
            day_note(&mut f.vault, day),
            DayNote::Plain(plain.to_owned())
        );
        let ensured = ensure_journal(
            &mut f.vault,
            day,
            &now(),
            UiLocale::Polish,
            ChangeSource::User,
        )
        .expect("the plain page");
        assert_eq!(ensured.path, plain);
        assert!(!ensured.created);
        assert_eq!(encrypted_day_at(&mut f.vault, plain), None);
    }
    // An encrypted page that is no day's stands in nobody's way.
    let mut f = Fixture::open(&[("Projekty/2026-12-24.mdenc", "{}"), ("Dom.mdenc", "{}")]);
    assert_eq!(
        day_note(&mut f.vault, day),
        DayNote::Plain("journals/2026-12-24.md".to_owned())
    );
    assert_eq!(encrypted_day_at(&mut f.vault, "Dom.md"), None);
}

#[test]
fn never_over_a_journal_created_meanwhile() {
    let mut f = Fixture::open(&[("templates/journal.md", "## Plan\n- \n")]);
    // Created on disk by another program after the vault listed the folder: kept.
    f.write_behind("journals/2026-10-15.md", b"- z telefonu\n");
    let day = date(2026, 10, 15);
    let j = ensure_journal(
        &mut f.vault,
        day,
        &now(),
        UiLocale::Polish,
        ChangeSource::User,
    )
    .expect("not encrypted");
    assert_eq!(j.path, "journals/2026-10-15.md");
    assert!(!j.created);
    assert_eq!(f.read_raw("journals/2026-10-15.md"), b"- z telefonu\n");
    // Without a template the note starts empty.
    let mut bare = Fixture::open(&[]);
    let empty = ensure_journal(
        &mut bare.vault,
        day,
        &now(),
        UiLocale::Polish,
        ChangeSource::User,
    )
    .expect("not encrypted");
    assert!(empty.created);
    assert_eq!(bare.vault.read_text(&empty.path).unwrap_or_default(), "");
}

#[test]
fn template_text_fills_a_template() {
    let mut f = Fixture::open(&[(
        "templates/Spotkanie.md",
        "# {{title}}\n- {{date}} {{time}}{{cursor}}\n",
    )]);
    let when = date(2026, 10, 14).at(10, 30, 0, 0);
    assert_eq!(
        template_text(
            &mut f.vault,
            "templates/Spotkanie.md",
            when,
            "Zebranie",
            UiLocale::Polish
        ),
        "# Zebranie\n- 2026-10-14 10:30\n"
    );
    assert!(
        template_text(
            &mut f.vault,
            "templates/brak.md",
            when,
            "x",
            UiLocale::Polish
        )
        .is_empty()
    );
}
