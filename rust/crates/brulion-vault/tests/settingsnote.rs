//! `tst_settingsnote`: the note found by `brulion: settings`; its YAML keys as config.json's; merged
//! over config.json key by key — a note's invalid value keeps config.json's, warned; the migration
//! from config.json idempotent and keeping the note's own values and text; one key written in place
//! (CRLF, other lines byte for byte); malformed YAML; Polish text.

use brulion_qtjson::{Object, Value};
use brulion_vault::config::{ParsedVaultConfig, VaultConfig};
use brulion_vault::settingsnote::*;
use jiff::civil::Time;

const NOTE: &str = "---\nbrulion: settings\nweekStartsOn: 0\ndefaultReminderTime: \"08:30\"\nflashcards:\n  tags: [fiszki, słówka]\n  clozeBold: true\n---\n# Ustawienia notatnika\n\nTydzień od niedzieli.\n";

#[test]
fn names() {
    assert_eq!(
        note_names(),
        ["Notebook settings.md", "Ustawienia notatnika.md"]
    );
    assert_eq!(note_name("pl"), "Ustawienia notatnika.md");
    assert_eq!(note_name("en"), "Notebook settings.md");
    assert_eq!(note_name(""), "Notebook settings.md");
}

#[test]
fn recognised() {
    assert!(is_settings_note(NOTE));
    assert!(is_settings_note("---\r\nbrulion: Settings\r\n---\r\n"));
    assert!(!is_settings_note("---\nbrulion: document\n---\n"));
    assert!(!is_settings_note("brulion: settings\n"));
    assert!(!is_settings_note(""));
}

#[test]
fn settings_of_the_note() {
    let o = note_settings(NOTE);
    assert!(!o.contains_key("brulion"));
    assert_eq!(o.value("weekStartsOn").to_int_or(-1), 0);
    assert_eq!(o.value("defaultReminderTime").to_qstring(), "08:30");
    assert_eq!(
        o.value("flashcards").get("tags").as_array().map(Vec::len),
        Some(2)
    );
    assert!(o.value("flashcards").get("clozeBold").to_bool());
    // No frontmatter, malformed YAML: nothing.
    assert_eq!(note_settings("# Ustawienia\n"), Object::new());
    assert!(
        note_settings("---\nbrulion: settings\n: : [\n---\n")
            .value("journalsFolder")
            .is_undefined()
    );
}

#[test]
fn note_over_config_json() {
    let json = br#"{"version": 1, "journalsFolder": "Dziennik", "weekStartsOn": 1,
                    "jutroKlucz": "zostaje"}"#;
    let merged = merged_config(json, NOTE);
    assert_eq!(merged.config.journals_folder, "Dziennik"); // (config.json's: the note has none)
    assert_eq!(merged.config.week_starts_on, 7); // (the note's)
    assert_eq!(
        merged.config.default_reminder_time,
        Time::constant(8, 30, 0, 0)
    );
    assert_eq!(merged.config.flashcards.tags, ["fiszki", "słówka"]);
    assert!(merged.config.flashcards.cloze_bold);
    assert_eq!(merged.raw.value("jutroKlucz").to_qstring(), "zostaje");
    assert!(merged.warnings.is_empty(), "{:?}", merged.warnings);
    // Without the note: config.json's alone; without either: the defaults.
    assert_eq!(merged_config(json, "").config.week_starts_on, 1);
    assert_eq!(
        merged_config(b"", "").config.journals_folder,
        VaultConfig::default().journals_folder
    );
    // A note that is no settings note is not read.
    assert_eq!(
        merged_config(json, "---\nweekStartsOn: 0\n---\n")
            .config
            .week_starts_on,
        1
    );
}

// The note's journal folder: weekly and monthly notes follow it as they follow config.json's.
#[test]
fn folders_follow_the_note() {
    let merged = merged_config(
        br#"{"journalsFolder": "journals"}"#,
        "---\nbrulion: settings\njournalsFolder: Dziennik\n---\n",
    );
    assert_eq!(merged.config.journals_folder, "Dziennik");
    assert_eq!(merged.config.weekly_folder, "Dziennik");
    assert_eq!(merged.config.monthly_folder, "Dziennik");
    // Settings taken from elsewhere (no config.json): kept under the note's.
    let mut adopted = ParsedVaultConfig::default();
    adopted.config.attachments_folder = "załączniki".into();
    let over = merged_over(&adopted, "---\nbrulion: settings\nweekStartsOn: 0\n---\n");
    assert_eq!(over.config.attachments_folder, "załączniki");
    assert_eq!(over.config.week_starts_on, 7);
    assert_eq!(
        merged_over(&adopted, "# zwykła\n")
            .config
            .attachments_folder,
        "załączniki"
    );
    // What a save changes.
    let after = VaultConfig {
        week_starts_on: 5,
        ..Default::default()
    };
    let changed = changed_settings(&VaultConfig::default(), &after);
    assert_eq!(changed.keys().collect::<Vec<_>>(), ["weekStartsOn"]);
    assert!(changed_settings(&after, &after).is_empty());
}

#[test]
fn invalid_value_of_the_note() {
    let json = br#"{"weekStartsOn": 3, "journalFileFormat": "dd.MM.yyyy"}"#;
    let merged = merged_config(
        json,
        "---\nbrulion: settings\nweekStartsOn: wtorek\njournalFileFormat: x\ndefaultReminderTime: \"07:15\"\n---\n",
    );
    // (config.json's kept, never the default: a typo in the note does not reset the notebook.)
    assert_eq!(merged.config.week_starts_on, 3);
    assert_eq!(merged.config.journal_file_format, "dd.MM.yyyy");
    assert_eq!(
        merged.config.default_reminder_time,
        Time::constant(7, 15, 0, 0)
    );
    assert_eq!(merged.warnings.len(), 2);
    assert!(merged.warnings[0].starts_with("Notebook settings: "));
    assert!(merged.warnings.join(" ").contains("weekStartsOn"));
}

#[test]
fn migration() {
    let json = br#"{"version": 1, "journalsFolder": "Dziennik", "weekStartsOn": 1,
                    "templatesFolder": "templates", "flashcards": {"tags": ["fiszki"]}}"#;
    let note = migrated_note(json, "", "pl");
    assert!(is_settings_note(&note));
    assert!(note.contains("# Ustawienia notatnika"));
    let o = note_settings(&note);
    assert_eq!(o.value("journalsFolder").to_qstring(), "Dziennik");
    // (Only what differs from the defaults: Monday and "templates" are.)
    assert!(!o.contains_key("weekStartsOn"));
    assert!(!o.contains_key("templatesFolder"));
    assert!(!o.contains_key("version"));
    assert_eq!(
        o.value("flashcards").get("tags").at(0).to_qstring(),
        "fiszki"
    );
    assert_eq!(
        merged_config(json, &note).config.journals_folder,
        "Dziennik"
    );
    // Idempotent: again, nothing changes.
    assert_eq!(migrated_note(json, &note, "pl"), note);
    // An English notebook's note.
    assert!(migrated_note(json, "", "en").contains("# Notebook settings"));
}

#[test]
fn migration_keeps_the_note() {
    let json = br#"{"journalsFolder": "Dziennik", "weekStartsOn": 0}"#;
    let note =
        "---\r\nbrulion: settings\r\nweekStartsOn: 3\r\n---\r\nMoje notatki o ustawieniach.\r\n";
    let migrated = migrated_note(json, note, "pl");
    // (Its own value of weekStartsOn kept; journalsFolder added; its text and line endings kept.)
    assert_eq!(note_settings(&migrated).value("weekStartsOn").to_int(), 3);
    assert_eq!(
        note_settings(&migrated)
            .value("journalsFolder")
            .to_qstring(),
        "Dziennik"
    );
    assert!(migrated.ends_with("---\r\nMoje notatki o ustawieniach.\r\n"));
    assert!(migrated.contains("journalsFolder: Dziennik\r\n"));
    assert_eq!(migrated_note(json, &migrated, "pl"), migrated);
    // A note not yet marked as the settings note: marked, its text kept.
    let plain = migrated_note(json, "Zwykła notatka.\n", "pl");
    assert!(is_settings_note(&plain));
    assert!(plain.ends_with("Zwykła notatka.\n"));
}

#[test]
fn one_setting_written() {
    let mut note = with_setting(NOTE, "journalsFolder", &Value::from("Dziennik"));
    assert_eq!(
        note_settings(&note).value("journalsFolder").to_qstring(),
        "Dziennik"
    );
    assert!(note.ends_with("---\n# Ustawienia notatnika\n\nTydzień od niedzieli.\n"));
    note = with_setting(&note, "weekStartsOn", &Value::Integer(2));
    assert_eq!(note_settings(&note).value("weekStartsOn").to_int(), 2);
    assert_eq!(note.matches("weekStartsOn").count(), 1);
    let mut flashcards = Object::new();
    flashcards.insert("tags", Value::Array(vec![Value::from("żółw")]));
    note = with_setting(&note, "flashcards", &Value::Object(flashcards));
    assert_eq!(
        note_settings(&note)
            .value("flashcards")
            .get("tags")
            .at(0)
            .to_qstring(),
        "żółw"
    );
    note = with_setting(&note, "weekStartsOn", &Value::Undefined);
    assert!(!note_settings(&note).contains_key("weekStartsOn"));
    assert!(is_settings_note(&note));
}
