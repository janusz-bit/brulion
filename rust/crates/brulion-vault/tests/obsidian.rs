//! `tst_vault_obsidian`'s pure rows: the moment.js → Qt date format conversion,
//! adopt_obsidian_settings() and obsidian_adoption_depends_on(). (Its Vault tests — the vault
//! taking the settings while config.json is missing — are the vault core's.)

use brulion_dates::qt_format::{QtLocale, format_date, parse_date};
use brulion_vault::config::VaultConfig;
use brulion_vault::obsidian::*;

/// The adoptable fields of `c`.
fn fields(c: &VaultConfig) -> String {
    format!(
        "journals={}|format={}|template={}|templates={}|attachments={}",
        c.journals_folder,
        c.journal_file_format,
        c.journal_template,
        c.templates_folder,
        c.attachments_folder
    )
}

#[test]
fn moment_to_qt() {
    let rows: &[(&str, &str, &str, &str)] = &[
        ("iso", "YYYY-MM-DD", "yyyy-MM-dd", "2026-10-07"),
        ("polish", "DD.MM.YYYY", "dd.MM.yyyy", "07.10.2026"),
        (
            "nested",
            "YYYY/MM/YYYY-MM-DD",
            "yyyy/MM/yyyy-MM-dd",
            "2026/10/2026-10-07",
        ),
        ("short", "D.M.YY", "d.M.yy", "7.10.26"),
        ("compact", "YYYYMMDD", "yyyyMMdd", "20261007"),
        ("month name", "D MMMM YYYY", "d MMMM yyyy", "7 October 2026"),
        (
            "short names",
            "ddd, D MMM YYYY",
            "ddd, d MMM yyyy",
            "Wed, 7 Oct 2026",
        ),
        (
            "weekday",
            "dddd, DD.MM.YYYY",
            "dddd, dd.MM.yyyy",
            "Wednesday, 07.10.2026",
        ),
        (
            "literal",
            "[Dzień] YYYY-MM-DD",
            "'Dzień' yyyy-MM-dd",
            "Dzień 2026-10-07",
        ),
        (
            "literal letters",
            "[Notatka z] DD.MM.YY",
            "'Notatka z' dd.MM.yy",
            "Notatka z 07.10.26",
        ),
        (
            "backslash escape",
            "YYYY-MM-DD \\Ż",
            "yyyy-MM-dd 'Ż'",
            "2026-10-07 Ż",
        ),
        ("empty literal", "YYYY[]-MM-DD", "yyyy-MM-dd", "2026-10-07"),
        (
            "adjacent literals",
            "[Dzień][ z] DD.MM.YYYY",
            "'Dzień z' dd.MM.yyyy",
            "Dzień z 07.10.2026",
        ),
        (
            "adjacent escapes",
            "\\D\\z DD.MM.YYYY",
            "'Dz' dd.MM.yyyy",
            "Dz 07.10.2026",
        ),
        (
            "literal then escape",
            "[Ł]\\ó YYYY-MM-DD",
            "'Łó' yyyy-MM-dd",
            "Łó 2026-10-07",
        ),
        (
            "literals apart",
            "[a]-[b] YYYY-MM-DD",
            "'a'-'b' yyyy-MM-dd",
            "a-b 2026-10-07",
        ),
        ("ordinal", "Do MMMM YYYY", "", ""),
        ("iso week", "gggg-[W]ww", "", ""),
        ("week number", "YYYY-[W]WW", "", ""),
        ("time", "YYYY-MM-DD HH:mm", "", ""),
        ("unix", "X", "", ""),
        ("day of year", "YYYY-DDDD", "", ""),
        ("weekday number", "YYYY-MM-DD d", "", ""),
        ("quarter", "YYYY-Q", "", ""),
        ("one Y", "Y-MM-DD", "", ""),
        ("unknown letter", "YYYY-MM-DD-ź", "", ""),
        ("quote in literal", "[l'été] YYYY-MM-DD", "", ""),
        ("bare quote", "YYYY'MM'DD", "", ""),
        ("unclosed literal", "[niezamknięty YYYY", "", ""),
        ("empty", "", "", ""),
    ];
    let day = jiff::civil::date(2026, 10, 7);
    for (name, moment, qt, example) in rows {
        let converted = qt_date_format_from_moment(moment);
        if qt.is_empty() {
            assert_eq!(converted, None, "{name}");
            continue;
        }
        let converted = converted.unwrap_or_else(|| panic!("{name}: not converted"));
        assert_eq!(converted, *qt, "{name}");
        assert_eq!(
            format_date(day, &converted, QtLocale::C),
            *example,
            "{name}"
        );
        // Read back as the journal reads file names.
        assert_eq!(
            parse_date(example, &converted, QtLocale::C, 2000),
            Some(day),
            "{name}"
        );
    }
}

/// A difference of the port (docs: the crate's "Differences"): the C++ escapes one UTF-16 unit —
/// half of a character beyond the BMP, the other half then copied as a lone surrogate —, here the
/// whole character is the literal.
#[test]
fn moment_escape_of_a_character_beyond_the_bmp() {
    assert_eq!(
        qt_date_format_from_moment("YY\\🦕").as_deref(),
        Some("yy'🦕'")
    );
    // A letter beyond the BMP is two surrogates to the C++, no letter: copied.
    assert_eq!(
        qt_date_format_from_moment("YYYY-MM-DD𝐀").as_deref(),
        Some("yyyy-MM-dd𝐀")
    );
}

fn files(
    daily: Option<&str>,
    app: Option<&str>,
    templates: Option<&str>,
    core: Option<&str>,
) -> ObsidianVaultFiles {
    let b = |s: Option<&str>| s.map(|s| s.as_bytes().to_vec());
    ObsidianVaultFiles {
        daily_notes: b(daily),
        app: b(app),
        templates: b(templates),
        core_plugins: b(core),
    }
}

#[test]
fn adopt() {
    let defaults = fields(&VaultConfig::default());
    let root = "journals=|format=yyyy-MM-dd|template=templates/journal.md|templates=templates|attachments=assets";
    let top = "journals=journals|format=yyyy-MM-dd|template=templates/journal.md|templates=templates|attachments=";
    type Row<'a> = (
        &'a str,
        ObsidianVaultFiles,
        &'a [&'a str],
        String,
        &'a [&'a str],
        usize,
    );
    let d = |daily: &str| files(Some(daily), None, None, None);
    let s = |x: &str| x.to_string();
    let rows: Vec<Row> = vec![
        (
            "nothing",
            files(None, None, None, None),
            &[],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "full daily notes",
            d(r#"{"folder":"Dziennik/","format":"DD.MM.YYYY","template":"Szablony/Dzień"}"#),
            &[],
            s(
                "journals=Dziennik|format=dd.MM.yyyy|template=Szablony/Dzień.md|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalFileFormat", "journalTemplate"],
            0,
        ),
        (
            "folder with leading slash",
            d(r#"{"folder":"/Życie/Dziennik","format":"YYYY-MM-DD"}"#),
            &[],
            s(
                "journals=Życie/Dziennik|format=yyyy-MM-dd|template=|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalTemplate"],
            0,
        ),
        (
            "root as slash",
            d(r#"{"folder":"/","format":"","template":""}"#),
            &[],
            s("journals=|format=yyyy-MM-dd|template=|templates=templates|attachments=assets"),
            &["journalsFolder", "journalTemplate"],
            0,
        ),
        (
            "empty object",
            d("{}"),
            &[],
            s("journals=|format=yyyy-MM-dd|template=|templates=templates|attachments=assets"),
            &["journalsFolder", "journalTemplate"],
            0,
        ),
        (
            "template with extension",
            d(r#"{"folder":"Dziennik","template":"Szablony/Dzień.md"}"#),
            &[],
            s(
                "journals=Dziennik|format=yyyy-MM-dd|template=Szablony/Dzień.md|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalTemplate"],
            0,
        ),
        (
            "no template keeps Brulion's own file",
            d(r#"{"folder":"Dziennik"}"#),
            &["templates/journal.md"],
            s(
                "journals=Dziennik|format=yyyy-MM-dd|template=templates/journal.md|templates=templates|attachments=assets",
            ),
            &["journalsFolder"],
            0,
        ),
        (
            "month names warn",
            d(r#"{"folder":"Dziennik","format":"D MMMM YYYY"}"#),
            &[],
            s(
                "journals=Dziennik|format=d MMMM yyyy|template=|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalFileFormat", "journalTemplate"],
            1,
        ),
        (
            "unconvertible format",
            d(r#"{"folder":"Dziennik","format":"Do MMMM YYYY"}"#),
            &[],
            s(
                "journals=Dziennik|format=yyyy-MM-dd|template=|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalTemplate"],
            1,
        ),
        (
            "format without a year",
            d(r#"{"folder":"Dziennik","format":"DD.MM"}"#),
            &[],
            s(
                "journals=Dziennik|format=yyyy-MM-dd|template=|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalTemplate"],
            1,
        ),
        (
            "invalid JSON",
            d("{ zepsuty"),
            &[],
            defaults.clone(),
            &[],
            1,
        ),
        (
            "JSON array",
            d(r#"["Dziennik"]"#),
            &[],
            defaults.clone(),
            &[],
            1,
        ),
        (
            "wrong types",
            d(r#"{"folder":5,"format":true,"template":["a"]}"#),
            &[],
            defaults.clone(),
            &[],
            3,
        ),
        (
            "wrong type of the folder only",
            d(r#"{"folder":{"a":1},"format":"DD.MM.YYYY","template":""}"#),
            &[],
            s(
                "journals=journals|format=dd.MM.yyyy|template=|templates=templates|attachments=assets",
            ),
            &["journalFileFormat", "journalTemplate"],
            1,
        ),
        (
            "BOM",
            d("\u{feff}{\"folder\":\"Dziennik\",\"format\":\"YYYY-MM-DD\"}"),
            &[],
            s(
                "journals=Dziennik|format=yyyy-MM-dd|template=|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalTemplate"],
            0,
        ),
        (
            "guard: Brulion's journals",
            d(r#"{"folder":"Dziennik","format":"DD.MM.YYYY","template":"Szablony/Dzień"}"#),
            &["journals/2026-10-01.md"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "guard: case of the folder",
            d(r#"{"folder":"Dziennik"}"#),
            &["Journals/2026-10-01.md"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "Obsidian's days in journals/",
            d(r#"{"folder":"journals","format":"DD.MM.YYYY","template":"Szablony/Dzień"}"#),
            &["journals/26.10.2026.md"],
            s(
                "journals=journals|format=dd.MM.yyyy|template=Szablony/Dzień.md|templates=templates|attachments=assets",
            ),
            &["journalFileFormat", "journalTemplate"],
            0,
        ),
        (
            "Obsidian's days in Journals/",
            d(r#"{"folder":"Journals"}"#),
            &["Journals/2026-10-01.md"],
            s(
                "journals=Journals|format=yyyy-MM-dd|template=|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalTemplate"],
            0,
        ),
        (
            "guard: Brulion's days next to Obsidian's subfolder",
            d(r#"{"folder":"journals/Obsidian","format":"DD.MM.YYYY"}"#),
            &["journals/Obsidian/26.10.2026.md", "journals/2026-10-01.md"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "guard: wrong folder type",
            d(r#"{"folder":7,"format":"DD.MM.YYYY"}"#),
            &["journals/2026-10-01.md"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "guard ignores other files",
            d(r#"{"folder":"Dziennik"}"#),
            &["journals/zdjęcie.png", "journalsy/a.md"],
            s(
                "journals=Dziennik|format=yyyy-MM-dd|template=|templates=templates|attachments=assets",
            ),
            &["journalsFolder", "journalTemplate"],
            0,
        ),
        // No daily-notes.json: Obsidian's defaults only with a day at the top of the notebook.
        (
            "day at the top",
            files(None, None, None, None),
            &["2026-10-27.md", "Zakupy.md"],
            s(root),
            &["journalsFolder"],
            0,
        ),
        (
            "no day at the top",
            files(None, None, None, None),
            &["Zakupy.md", "Archiwum/2026-10-27.md"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "plugin off (object)",
            files(
                None,
                None,
                None,
                Some(r#"{"daily-notes":false,"templates":true}"#),
            ),
            &["2026-10-27.md"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "plugin on (object)",
            files(None, None, None, Some(r#"{"daily-notes":true}"#)),
            &["2026-10-27.md"],
            s(root),
            &["journalsFolder"],
            0,
        ),
        (
            "plugin off (array)",
            files(None, None, None, Some(r#"["file-explorer","templates"]"#)),
            &["2026-10-27.md"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "plugin on (array)",
            files(None, None, None, Some(r#"["file-explorer","daily-notes"]"#)),
            &["2026-10-27.md"],
            s(root),
            &["journalsFolder"],
            0,
        ),
        (
            "invalid core plugins",
            files(None, None, None, Some("nie JSON")),
            &["2026-10-27.md"],
            s(root),
            &["journalsFolder"],
            1,
        ),
        (
            "day at the top, Brulion's journals",
            files(None, None, None, None),
            &["2026-10-27.md", "journals/2026-10-26.md"],
            defaults.clone(),
            &[],
            0,
        ),
        // Attachments.
        (
            "attachments slash",
            files(None, Some(r#"{"attachmentFolderPath":"/"}"#), None, None),
            &[],
            s(top),
            &["attachmentsFolder"],
            0,
        ),
        (
            "attachments empty",
            files(None, Some(r#"{"attachmentFolderPath":""}"#), None, None),
            &[],
            s(top),
            &["attachmentsFolder"],
            0,
        ),
        (
            "attachments key missing",
            files(None, Some(r#"{"promptDelete":false}"#), None, None),
            &[],
            s(top),
            &["attachmentsFolder"],
            0,
        ),
        (
            "attachments folder",
            files(
                None,
                Some(r#"{"attachmentFolderPath":"Załączniki/"}"#),
                None,
                None,
            ),
            &[],
            format!("{top}Załączniki"),
            &["attachmentsFolder"],
            0,
        ),
        (
            "attachments next to the note",
            files(None, Some(r#"{"attachmentFolderPath":"./"}"#), None, None),
            &[],
            defaults.clone(),
            &[],
            1,
        ),
        (
            "attachments in a subfolder of the note",
            files(
                None,
                Some(r#"{"attachmentFolderPath":"./obrazy"}"#),
                None,
                None,
            ),
            &[],
            defaults.clone(),
            &[],
            1,
        ),
        (
            "attachments wrong type",
            files(None, Some(r#"{"attachmentFolderPath":null}"#), None, None),
            &[],
            s(top),
            &["attachmentsFolder"],
            0,
        ),
        (
            "guard: Brulion's assets",
            files(
                None,
                Some(r#"{"attachmentFolderPath":"Załączniki"}"#),
                None,
                None,
            ),
            &["assets/zdjęcie.png"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "Obsidian's attachments in Assets/",
            files(
                None,
                Some(r#"{"attachmentFolderPath":"Assets"}"#),
                None,
                None,
            ),
            &["Assets/żaba.png"],
            format!("{top}Assets"),
            &["attachmentsFolder"],
            0,
        ),
        (
            "attachments number",
            files(None, Some(r#"{"attachmentFolderPath":3}"#), None, None),
            &[],
            defaults.clone(),
            &[],
            1,
        ),
        (
            "app.json invalid",
            files(None, Some("[1, 2"), None, None),
            &[],
            defaults.clone(),
            &[],
            1,
        ),
        // Templates folder.
        (
            "templates folder",
            files(None, None, Some(r#"{"folder":"Szablony"}"#), None),
            &[],
            s(
                "journals=journals|format=yyyy-MM-dd|template=templates/journal.md|templates=Szablony|attachments=assets",
            ),
            &["templatesFolder"],
            0,
        ),
        (
            "templates folder unset",
            files(None, None, Some(r#"{"folder":""}"#), None),
            &[],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "guard: Brulion's templates",
            files(None, None, Some(r#"{"folder":"Szablony"}"#), None),
            &["templates/spotkanie.md"],
            defaults.clone(),
            &[],
            0,
        ),
        (
            "Obsidian's templates in Templates/",
            files(None, None, Some(r#"{"folder":"Templates"}"#), None),
            &["Templates/Spotkanie.md"],
            s(
                "journals=journals|format=yyyy-MM-dd|template=templates/journal.md|templates=Templates|attachments=assets",
            ),
            &["templatesFolder"],
            0,
        ),
        (
            "everything",
            files(
                Some(
                    r#"{"folder":"Dziennik","format":"YYYY/MM/DD.MM.YYYY","template":"Szablony/Dzień"}"#,
                ),
                Some(r#"{"attachmentFolderPath":"Załączniki","newFileLocation":"folder"}"#),
                Some(r#"{"folder":"Szablony"}"#),
                Some(r#"{"daily-notes":true}"#),
            ),
            &["Dziennik/2026/10/27.10.2026.md", "Załączniki/żaba.jpg"],
            s(
                "journals=Dziennik|format=yyyy/MM/dd.MM.yyyy|template=Szablony/Dzień.md|templates=Szablony|attachments=Załączniki",
            ),
            &[
                "journalsFolder",
                "journalFileFormat",
                "journalTemplate",
                "templatesFolder",
                "attachmentsFolder",
            ],
            0,
        ),
        (
            "same as Brulion's defaults",
            files(
                Some(
                    r#"{"folder":"journals","format":"YYYY-MM-DD","template":"templates/journal"}"#,
                ),
                Some(r#"{"attachmentFolderPath":"assets"}"#),
                Some(r#"{"folder":"templates"}"#),
                None,
            ),
            &[],
            defaults.clone(),
            &[],
            0,
        ),
    ];
    let base = VaultConfig::default();
    for (name, files, tracked, expected, adopted, warnings) in rows {
        let tracked: Vec<String> = tracked.iter().map(|s| s.to_string()).collect();
        let a = adopt_obsidian_settings(&files, &tracked, &base);
        assert_eq!(fields(&a.config), expected, "{name}");
        assert_eq!(a.adopted_keys, adopted, "{name}");
        assert_eq!(a.warnings.len(), warnings, "{name}: {:?}", a.warnings);
        // Fields Obsidian has no say in stay as they were.
        assert_eq!(a.config.new_pages_folder, base.new_pages_folder, "{name}");
        assert_eq!(
            a.config.default_reminder_time, base.default_reminder_time,
            "{name}"
        );
        assert_eq!(a.config.week_starts_on, base.week_starts_on, "{name}");
    }
}

#[test]
fn depends_on() {
    let rows = [
        ("day at the top", "2026-10-27.md", true),
        ("journals", "journals/2026-10-27.md", true),
        ("Journals", "Journals/Październik/27.10.2026.md", true),
        ("assets", "assets/żaba.png", true),
        ("templates", "templates/journal.md", true),
        ("other folder", "Dziennik/27.10.2026.md", false),
        ("prefix only", "journalsy/a.md", false),
    ];
    for (name, path, depends) in rows {
        assert_eq!(
            obsidian_adoption_depends_on(path, &VaultConfig::default()),
            depends,
            "{name}"
        );
    }
}

#[test]
fn adopt_keeps_other_base_fields() {
    let base = VaultConfig {
        week_starts_on: 7,
        new_pages_folder: "Strony".into(),
        ..Default::default()
    };
    let a = adopt_obsidian_settings(
        &files(Some(r#"{"folder":"Dziennik"}"#), None, None, None),
        &[],
        &base,
    );
    assert_eq!(a.config.journals_folder, "Dziennik");
    assert_eq!(a.config.week_starts_on, 7);
    assert_eq!(a.config.new_pages_folder, "Strony");
}
