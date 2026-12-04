//! The vault's settings: `tst_vault.cpp`'s config tests (config.json merged over the defaults,
//! unknown keys kept, the settings note over config.json, the `.brulion` folder deleted) and the
//! eleven `tst_vault_obsidian.cpp` tests that open a vault in an Obsidian vault without
//! `.brulion/config.json`.

mod common;

use brulion_vault::config::{
    VAULT_CONFIG_PATH, VaultConfig, parse_vault_config, same_vault_config,
};
use brulion_vault::{ChangeSource, VaultEvent};
use common::*;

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

fn config_changes(f: &mut Fixture) -> usize {
    f.pump();
    f.events
        .iter()
        .filter(|e| matches!(e, VaultEvent::ConfigChanged))
        .count()
}

// ---- tst_vault.cpp: config ---------------------------------------------------------------------

#[test]
fn default_config_when_missing() {
    let mut f = Fixture::new();
    assert!(f.open());
    assert!(same_vault_config(f.v().config(), &VaultConfig::default()));
    assert!(f.v().config_warnings().is_empty());
}

#[test]
fn config_merged_over_defaults() {
    let mut f = Fixture::new();
    f.write(
        VAULT_CONFIG_PATH,
        r#"{"journalsFolder":"Dziennik","weekStartsOn":0,"future":true}"#,
    );
    assert!(f.open());
    let expected = VaultConfig {
        journals_folder: "Dziennik".into(),
        weekly_folder: "Dziennik".into(), // weekly and monthly notes follow the daily ones
        monthly_folder: "Dziennik".into(),
        week_starts_on: 7,
        ..VaultConfig::default()
    };
    assert!(same_vault_config(f.v().config(), &expected));
    assert!(f.text(VAULT_CONFIG_PATH).contains("Dziennik"));
    assert!(!f.files().contains(&VAULT_CONFIG_PATH.to_string()));
}

#[test]
fn invalid_config_falls_back_to_defaults() {
    let mut f = Fixture::new();
    f.write(VAULT_CONFIG_PATH, "{ to nie jest JSON");
    assert!(f.open());
    assert!(same_vault_config(f.v().config(), &VaultConfig::default()));
    assert_eq!(f.v().config_warnings().len(), 1);
    assert!(f.v().config_warnings()[0].contains("Invalid JSON"));
}

#[test]
fn save_config_keeps_unknown_keys() {
    let mut f = Fixture::new();
    f.write(VAULT_CONFIG_PATH, r#"{"pluginX":{"on":true}}"#);
    assert!(f.open());
    let mut config = f.v().config().clone();
    config.journals_folder = "Dziennik".into();
    config.default_reminder_time = jiff::civil::time(8, 30, 0, 0);
    assert!(f.v().save_config(&config));
    let saved = brulion_qtjson::parse(&f.read(VAULT_CONFIG_PATH)).unwrap();
    assert_eq!(saved.get("journalsFolder").as_str(), Some("Dziennik"));
    assert_eq!(saved.get("defaultReminderTime").as_str(), Some("08:30"));
    assert!(saved.get("pluginX").get("on").to_bool());
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    assert_eq!(f.changes(), strings(&["modify:.brulion/config.json@user"]));
    assert_eq!(config_changes(&mut f), 1);
    assert!(!f.files().contains(&VAULT_CONFIG_PATH.to_string()));
    assert!(f.v().save_config(&config)); // unchanged: nothing written or reported
    assert_eq!(f.reports(), 1);
    assert_eq!(config_changes(&mut f), 1);
}

#[test]
fn save_config_creates_the_file() {
    let mut f = Fixture::new();
    assert!(f.open());
    let config = VaultConfig {
        week_starts_on: 7,
        ..VaultConfig::default()
    };
    assert!(f.v().save_config(&config));
    let parsed = parse_vault_config(&f.read(VAULT_CONFIG_PATH));
    assert!(same_vault_config(&parsed.config, &config));
    assert_eq!(parsed.raw.value("weekStartsOn").to_int(), 0);
    assert_eq!(f.changes(), strings(&["create:.brulion/config.json@user"]));
    assert!(f.v().exists(VAULT_CONFIG_PATH));
    assert!(f.folders().is_empty()); // ".brulion" is not a vault folder
}

#[test]
fn settings_note_over_config_json() {
    let mut f = Fixture::new();
    f.write(
        VAULT_CONFIG_PATH,
        r#"{"journalsFolder":"Dziennik","weekStartsOn":1}"#,
    );
    f.write(
        "Ustawienia notatnika.md",
        "---\nbrulion: settings\nweekStartsOn: 0\n---\n# Ustawienia\n",
    );
    assert!(f.open());
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    assert_eq!(f.v().config().week_starts_on, 7);
    assert_eq!(f.v().settings_note(), "Ustawienia notatnika.md");
    // The note changed by another program: the settings follow.
    f.clock.advance_ms(1000);
    f.write(
        "Ustawienia notatnika.md",
        "---\nbrulion: settings\nweekStartsOn: 6\n---\n# Ustawienia\n",
    );
    f.v().rescan();
    assert_eq!(f.v().config().week_starts_on, 6);
    assert!(config_changes(&mut f) >= 1);
    // Only its text changed (a layout block, a comment): told too.
    let before = config_changes(&mut f);
    f.clock.advance_ms(1000);
    f.write(
        "Ustawienia notatnika.md",
        "---\nbrulion: settings\nweekStartsOn: 6\n---\n# Ustawienia\n\n```brulion-layout\n#rail(tasks)\n```\n",
    );
    f.v().rescan();
    assert!(config_changes(&mut f) > before);
    assert!(f.v().settings_note_text().contains("#rail(tasks)"));
    // Gone: config.json's alone.
    assert!(f.v().remove("Ustawienia notatnika.md", ChangeSource::User));
    assert_eq!(f.v().config().week_starts_on, 1);
    assert_eq!(f.v().settings_note(), "");
}

#[test]
fn settings_note_written_with_config_json() {
    let mut f = Fixture::new();
    f.write(
        "Notebook settings.md",
        "---\r\nbrulion: settings\r\nweekStartsOn: 0\r\n---\r\nMine.\r\n",
    );
    assert!(f.open());
    let mut config = f.v().config().clone();
    assert_eq!(config.week_starts_on, 7);
    config.journals_folder = "Dziennik".into();
    config.week_starts_on = 2;
    assert!(f.v().save_config(&config));
    // Both written: the note's changed keys in place, config.json for older versions.
    let note = f.text("Notebook settings.md");
    assert!(note.contains("weekStartsOn: 2\r\n"), "{note}");
    assert!(note.contains("journalsFolder: Dziennik\r\n"), "{note}");
    assert!(note.ends_with("---\r\nMine.\r\n"), "{note}");
    let json = parse_vault_config(&f.read(VAULT_CONFIG_PATH));
    assert_eq!(json.config.week_starts_on, 2);
    assert_eq!(json.config.journals_folder, "Dziennik");
    assert_eq!(f.v().config().week_starts_on, 2);
    // A page of that name that is no settings note is an ordinary page.
    let mut g = Fixture::new();
    g.write("Notebook settings.md", "---\nweekStartsOn: 0\n---\n");
    assert!(g.open());
    assert_eq!(g.v().config().week_starts_on, 1);
    assert_eq!(g.v().settings_note(), "");
    let mut other = g.v().config().clone();
    other.week_starts_on = 5;
    assert!(g.v().save_config(&other));
    assert_eq!(
        g.text("Notebook settings.md"),
        "---\nweekStartsOn: 0\n---\n"
    );
}

#[test]
fn deleting_the_brulion_folder_resets_the_config() {
    let mut f = Fixture::new();
    f.write(VAULT_CONFIG_PATH, r#"{"journalsFolder":"Dziennik"}"#);
    f.write("a.md", "a");
    assert!(f.open());
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    assert!(f.v().remove(".brulion", ChangeSource::User));
    assert!(same_vault_config(f.v().config(), &VaultConfig::default()));
    assert!(!f.v().exists(VAULT_CONFIG_PATH));
    assert_eq!(f.changes(), strings(&["delete:.brulion/config.json@user"]));
    assert_eq!(config_changes(&mut f), 1);
}

// ---- tst_vault_obsidian.cpp: a vault in an Obsidian vault ---------------------------------------

#[test]
fn vault_adopts_without_config_json() {
    let mut f = Fixture::new();
    let daily = r#"{"folder":"Dziennik","format":"DD.MM.YYYY","template":"Szablony/Dzień"}"#;
    let app = r#"{"attachmentFolderPath":"Załączniki"}"#;
    f.write(".obsidian/daily-notes.json", daily);
    f.write(".obsidian/app.json", app);
    f.write(".obsidian/workspace.json", "{}");
    f.write("Dziennik/27.10.2026.md", "- dzień");
    assert!(f.open());
    assert_eq!(
        fields(f.v().config()),
        "journals=Dziennik|format=dd.MM.yyyy|template=Szablony/Dzień.md|templates=templates|attachments=Załączniki"
    );
    assert_eq!(
        f.v().config_adopted_from_obsidian(),
        strings(&[
            "journalsFolder",
            "journalFileFormat",
            "journalTemplate",
            "attachmentsFolder"
        ])
    );
    assert!(f.v().config_warnings().is_empty());
    // Nothing written: no config.json, Obsidian's files untouched and not listed.
    assert!(!f.v().exists(VAULT_CONFIG_PATH));
    assert_eq!(
        f.disk_files(),
        strings(&[
            ".obsidian/app.json",
            ".obsidian/daily-notes.json",
            ".obsidian/workspace.json",
            "Dziennik/27.10.2026.md"
        ])
    );
    assert_eq!(f.read(".obsidian/daily-notes.json"), daily.as_bytes());
    assert_eq!(f.read(".obsidian/app.json"), app.as_bytes());
    assert_eq!(f.files(), strings(&["Dziennik/27.10.2026.md"]));
    assert!(f.v().rescan().is_empty());
    assert!(f.changes().is_empty());
}

#[test]
fn config_json_wins() {
    let mut f = Fixture::new();
    f.write(".obsidian/daily-notes.json", r#"{"folder":"Dziennik"}"#);
    f.write(VAULT_CONFIG_PATH, r#"{"weekStartsOn":0}"#);
    assert!(f.open());
    assert!(f.v().config_adopted_from_obsidian().is_empty());
    assert_eq!(f.v().config().journals_folder, "journals");
    assert_eq!(f.v().config().week_starts_on, 7);
}

#[test]
fn no_obsidian_folder_no_adoption() {
    let mut f = Fixture::new();
    f.write("2026-10-27.md", "- dzień"); // a day at the top, but no .obsidian/
    assert!(f.open());
    assert!(same_vault_config(f.v().config(), &VaultConfig::default()));
    assert!(f.v().config_adopted_from_obsidian().is_empty());
}

#[test]
fn brulion_vault_keeps_its_folders() {
    let mut f = Fixture::new();
    f.write(
        ".obsidian/daily-notes.json",
        r#"{"folder":"Dziennik","format":"DD.MM.YYYY"}"#,
    );
    f.write(".obsidian/app.json", r#"{"attachmentFolderPath":"/"}"#);
    f.write("journals/2026-10-26.md", "- wczoraj");
    f.write("assets/zdjęcie.png", "PNG");
    assert!(f.open());
    assert!(same_vault_config(f.v().config(), &VaultConfig::default()));
    assert!(f.v().config_adopted_from_obsidian().is_empty());
}

#[test]
fn oversized_settings_are_skipped() {
    let mut f = Fixture::new();
    let mut app = r#"{"attachmentFolderPath":"Załączniki","x":""#.as_bytes().to_vec();
    app.extend(std::iter::repeat_n(b'a', 1100 * 1024));
    app.extend(br#""}"#);
    f.write(".obsidian/app.json", app);
    f.write(".obsidian/templates.json", r#"{"folder":"Szablony"}"#);
    assert!(f.open());
    assert_eq!(f.v().config().attachments_folder, "assets");
    assert_eq!(f.v().config().templates_folder, "Szablony");
    assert_eq!(f.v().config_warnings().len(), 1);
    assert!(f.v().config_warnings()[0].contains(".obsidian/app.json"));
    assert!(f.v().config_warnings()[0].contains("is too big"));
}

#[test]
fn warnings_logged_once_per_change() {
    let mut f = Fixture::new();
    f.write(".obsidian/app.json", r#"{"attachmentFolderPath":"./"}"#);
    assert!(f.open());
    assert_eq!(f.v().config_warnings().len(), 1);
    assert!(f.v().config_warnings()[0].contains("next to the note"));
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.v().config_warnings().len(), 1);
}

#[test]
fn save_config_stores_the_adopted_values() {
    let mut f = Fixture::new();
    f.write(
        ".obsidian/daily-notes.json",
        r#"{"folder":"Dziennik","format":"DD.MM.YYYY"}"#,
    );
    f.write(
        ".obsidian/app.json",
        r#"{"attachmentFolderPath":"Załączniki"}"#,
    );
    assert!(f.open());
    let config = f.v().config().clone();
    assert!(f.v().save_config(&config));
    let saved = brulion_qtjson::parse(&f.read(VAULT_CONFIG_PATH)).unwrap();
    assert_eq!(saved.get("journalsFolder").as_str(), Some("Dziennik"));
    assert_eq!(saved.get("journalFileFormat").as_str(), Some("dd.MM.yyyy"));
    assert_eq!(saved.get("journalTemplate").as_str().unwrap_or(""), "");
    assert_eq!(saved.get("attachmentsFolder").as_str(), Some("Załączniki"));
    assert_eq!(f.changes(), strings(&["create:.brulion/config.json@user"]));
    // Now the file's values: the same config, nothing adopted any more.
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    assert!(f.v().config_adopted_from_obsidian().is_empty());
    assert_eq!(config_changes(&mut f), 1);
    // Obsidian's later changes no longer count.
    f.write(".obsidian/app.json", r#"{"attachmentFolderPath":"Inne"}"#);
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.v().config().attachments_folder, "Załączniki");
    assert_eq!(config_changes(&mut f), 1);
}

#[test]
fn deleting_config_json_adopts_again() {
    let mut f = Fixture::new();
    f.write(".obsidian/daily-notes.json", r#"{"folder":"Dziennik"}"#);
    f.write(VAULT_CONFIG_PATH, r#"{"journalsFolder":"Notatnik"}"#);
    assert!(f.open());
    assert_eq!(f.v().config().journals_folder, "Notatnik");
    assert!(
        f.v()
            .remove_permanently(VAULT_CONFIG_PATH, ChangeSource::User)
    );
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    assert_eq!(
        f.v().config_adopted_from_obsidian(),
        strings(&["journalsFolder", "journalTemplate"])
    );
    assert_eq!(config_changes(&mut f), 1);
}

#[test]
fn arriving_files_check_the_guard_again() {
    // A new device: .obsidian/ synced before Brulion's journals/.
    let mut f = Fixture::new();
    f.write(
        ".obsidian/daily-notes.json",
        r#"{"folder":"Dziennik","format":"DD.MM.YYYY"}"#,
    );
    assert!(f.open());
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    // A file elsewhere: nothing to check.
    assert!(
        !f.v()
            .create("Projekty/Dom.md", "- ściana", ChangeSource::Sync)
            .is_empty()
    );
    assert_eq!(config_changes(&mut f), 0);
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    // Brulion's day arrives: the guard, at once (no rescan).
    assert!(
        !f.v()
            .create("journals/2026-10-26.md", "- wczoraj", ChangeSource::Sync)
            .is_empty()
    );
    assert_eq!(config_changes(&mut f), 1);
    assert!(same_vault_config(f.v().config(), &VaultConfig::default()));
    assert!(f.v().config_adopted_from_obsidian().is_empty());
    // And goes: Obsidian's settings again.
    assert!(
        f.v()
            .remove_permanently("journals/2026-10-26.md", ChangeSource::Sync)
    );
    assert_eq!(config_changes(&mut f), 2);
    assert_eq!(f.v().config().journals_folder, "Dziennik");
    assert_eq!(f.v().config().journal_file_format, "dd.MM.yyyy");
}

#[test]
fn warning_only_change_is_signalled() {
    let mut f = Fixture::new();
    f.write(
        ".obsidian/daily-notes.json",
        r#"{"folder":"Dziennik","format":"YYYY-MM-DD"}"#,
    );
    assert!(f.open());
    assert!(f.v().config_warnings().is_empty());
    // The same config (the format falls back to yyyy-MM-dd), only a new warning.
    f.write(
        ".obsidian/daily-notes.json",
        r#"{"folder":"Dziennik","format":"Do MMMM YYYY"}"#,
    );
    assert!(f.v().rescan().is_empty());
    assert_eq!(config_changes(&mut f), 1);
    assert_eq!(f.v().config().journal_file_format, "yyyy-MM-dd");
    assert_eq!(f.v().config_warnings().len(), 1);
    assert!(f.v().config_warnings()[0].contains("no Brulion equivalent"));
    assert!(f.v().rescan().is_empty());
    assert_eq!(config_changes(&mut f), 1); // nothing new
}

#[test]
fn rescan_takes_in_obsidian_changes() {
    let mut f = Fixture::new();
    f.write(".obsidian/daily-notes.json", r#"{"folder":"Dziennik"}"#);
    assert!(f.open());
    assert!(f.v().rescan().is_empty());
    assert_eq!(config_changes(&mut f), 0); // nothing changed
    f.write(
        ".obsidian/daily-notes.json",
        r#"{"folder":"Życie/Dni","format":"DD.MM.YYYY"}"#,
    );
    assert!(f.v().rescan().is_empty()); // .obsidian/ is ignored: no change reported
    assert_eq!(config_changes(&mut f), 1);
    assert_eq!(f.v().config().journals_folder, "Życie/Dni");
    assert_eq!(f.v().config().journal_file_format, "dd.MM.yyyy");
    // Brulion's journals folder in use again (synced from another device): the guard.
    f.write("journals/2026-10-27.md", "- dzień");
    f.v().rescan();
    assert_eq!(config_changes(&mut f), 2);
    assert!(same_vault_config(f.v().config(), &VaultConfig::default()));
    assert!(f.v().config_adopted_from_obsidian().is_empty());
}
