//! `tst_vault_paths`' config.json rows (parse, merge over the defaults, invalid documents and
//! values, week starts, note modes, the weekly and monthly notes' keys, the flashcards' settings,
//! the theme page, the round trip, sanitising, usable journal formats) and the dictionary.

use brulion_markdown::types::NoteMode;
use brulion_markdown::value::Value as Variant;
use brulion_qtjson::{Object, Value};
use brulion_vault::config::*;
use jiff::civil::Time;

fn n(v: f64) -> String {
    brulion_qt::number_g(v, 6)
}

#[test]
fn parse_empty_object() {
    let parsed = parse_vault_config(b"{}");
    assert!(same_vault_config(&parsed.config, &VaultConfig::default()));
    assert!(parsed.warnings.is_empty());
    assert!(parsed.raw.is_empty());
}

#[test]
fn parse_merges_over_defaults() {
    let parsed = parse_vault_config(
        br#"{"version":1,"journalsFolder":"Dziennik","weekStartsOn":0,"defaultReminderTime":"8:30","future":{"on":true}}"#,
    );
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    let expected = VaultConfig {
        journals_folder: "Dziennik".into(),
        weekly_folder: "Dziennik".into(), // weekly and monthly notes follow the daily ones
        monthly_folder: "Dziennik".into(),
        week_starts_on: 7,
        default_reminder_time: Time::constant(8, 30, 0, 0),
        ..Default::default()
    };
    assert!(same_vault_config(&parsed.config, &expected));
    assert!(parsed.raw.value("future").get("on").to_bool());
}

#[test]
fn parse_syntax_sample() {
    // The example of docs/SYNTAX.md §1 equals the defaults.
    let json = "{\"version\": 1, \"journalsFolder\": \"journals\", \"journalFileFormat\": \"yyyy-MM-dd\", \
                \"newPagesFolder\": \"\", \"attachmentsFolder\": \"assets\", \"templatesFolder\": \"templates\", \
                \"journalTemplate\": \"templates/journal.md\", \"defaultReminderTime\": \"09:00\", \
                \"weekStartsOn\": 1, \"journalMode\": \"outline\", \"pageMode\": \"document\"}";
    let parsed = parse_vault_config(json.as_bytes());
    assert!(parsed.warnings.is_empty());
    assert!(same_vault_config(&parsed.config, &VaultConfig::default()));
}

#[test]
fn parse_invalid_document() {
    let rows: [(&str, &[u8], &str); 4] = [
        (
            "not json",
            b"{ to nie jest JSON",
            "Invalid JSON in .brulion/config.json: unterminated object (offset 3)",
        ),
        (
            "array",
            b"[1, 2]",
            ".brulion/config.json must contain a JSON object",
        ),
        (
            "string",
            b"\"journals\"",
            "Invalid JSON in .brulion/config.json: illegal value (offset 0)",
        ),
        (
            "empty",
            b"",
            "Invalid JSON in .brulion/config.json: illegal value (offset 0)",
        ),
    ];
    for (name, json, warning) in rows {
        let parsed = parse_vault_config(json);
        assert!(
            same_vault_config(&parsed.config, &VaultConfig::default()),
            "{name}"
        );
        assert_eq!(parsed.warnings, [warning], "{name}");
        assert!(parsed.raw.is_empty(), "{name}");
    }
}

#[test]
fn parse_invalid_values() {
    let rows = [
        (
            "folder number",
            r#"{"journalsFolder": 5}"#,
            "journalsFolder",
        ),
        (
            "format without day",
            r#"{"journalFileFormat": "yyyy-MM"}"#,
            "journalFileFormat",
        ),
        (
            "format empty",
            r#"{"journalFileFormat": "  "}"#,
            "journalFileFormat",
        ),
        (
            "time 24:00",
            r#"{"defaultReminderTime": "24:00"}"#,
            "defaultReminderTime",
        ),
        (
            "time no minutes",
            r#"{"defaultReminderTime": "9"}"#,
            "defaultReminderTime",
        ),
        (
            "time number",
            r#"{"defaultReminderTime": 900}"#,
            "defaultReminderTime",
        ),
        ("week 8", r#"{"weekStartsOn": 8}"#, "weekStartsOn"),
        ("week fraction", r#"{"weekStartsOn": 1.5}"#, "weekStartsOn"),
        ("week string", r#"{"weekStartsOn": "1"}"#, "weekStartsOn"),
        ("version 2", r#"{"version": 2}"#, "version"),
        (
            "template null",
            r#"{"journalTemplate": null}"#,
            "journalTemplate",
        ),
        (
            "journal mode unknown",
            r#"{"journalMode": "kanban"}"#,
            "journalMode",
        ),
        (
            "journal mode empty",
            r#"{"journalMode": ""}"#,
            "journalMode",
        ),
        ("page mode number", r#"{"pageMode": 1}"#, "pageMode"),
        ("page mode bool", r#"{"pageMode": true}"#, "pageMode"),
        (
            "page mode polish",
            r#"{"pageMode": "dokument"}"#,
            "pageMode",
        ),
        ("page mode null", r#"{"pageMode": null}"#, "pageMode"),
        // (Beyond the C++ rows: digits that are no ASCII, a time with seconds.)
        (
            "full-width digits",
            r#"{"defaultReminderTime": "１２:00"}"#,
            "defaultReminderTime",
        ),
        (
            "time with seconds",
            r#"{"defaultReminderTime": "09:00:00"}"#,
            "defaultReminderTime",
        ),
    ];
    for (name, json, key) in rows {
        let parsed = parse_vault_config(json.as_bytes());
        assert!(
            same_vault_config(&parsed.config, &VaultConfig::default()),
            "{name}"
        );
        assert_eq!(parsed.warnings.len(), 1, "{name}");
        assert!(
            parsed.warnings[0].contains(key),
            "{name}: {}",
            parsed.warnings[0]
        );
    }
    assert_eq!(
        parse_vault_config(br#"{"weekStartsOn": "1"}"#).warnings,
        [r#"Invalid value for "weekStartsOn": "1""#]
    );
}

#[test]
fn parse_valid_values() {
    let json = "\u{feff}{\"journalsFolder\":\"./Dziennik//2026/\",\"newPagesFolder\":\"Strony\\\\Nowe\",\
                \"journalFileFormat\":\" dd.MM.yyyy \",\"templatesFolder\":\"Szablony\",\
                \"journalTemplate\":\"Szablony/dzień.md\",\"attachmentsFolder\":\"Załączniki\",\
                \"weekStartsOn\":6,\"defaultReminderTime\":\"07:05\"}";
    let parsed = parse_vault_config(json.as_bytes());
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    let c = &parsed.config;
    assert_eq!(c.journals_folder, "Dziennik/2026");
    assert_eq!(c.new_pages_folder, "Strony/Nowe");
    assert_eq!(c.journal_file_format, "dd.MM.yyyy");
    assert_eq!(c.templates_folder, "Szablony");
    assert_eq!(c.journal_template, "Szablony/dzień.md");
    assert_eq!(c.attachments_folder, "Załączniki");
    assert_eq!(c.week_starts_on, 6);
    assert_eq!(c.default_reminder_time, Time::constant(7, 5, 0, 0));
}

#[test]
fn parse_week_start() {
    let rows = [
        ("0 = Sunday (v1 convention)", 0, 7),
        ("1 = Monday", 1, 1),
        ("3 = Wednesday", 3, 3),
        ("6 = Saturday", 6, 6),
        ("7 = Sunday (Qt)", 7, 7),
    ];
    for (name, value, expected) in rows {
        let mut o = Object::new();
        o.insert("weekStartsOn", Value::Integer(value));
        let json = brulion_qtjson::to_json(&Value::Object(o), brulion_qtjson::JsonFormat::Indented);
        let parsed = parse_vault_config(json.as_bytes());
        assert!(parsed.warnings.is_empty(), "{name}");
        assert_eq!(parsed.config.week_starts_on, expected, "{name}");
    }
}

#[test]
fn parse_note_modes() {
    use NoteMode::*;
    let rows = [
        ("defaults", "{}", Outline, Document),
        (
            "swapped",
            r#"{"journalMode":"document","pageMode":"outline"}"#,
            Document,
            Outline,
        ),
        (
            "explicit defaults",
            r#"{"journalMode":"outline","pageMode":"document"}"#,
            Outline,
            Document,
        ),
        (
            "case and spaces",
            r#"{"journalMode":" Document ","pageMode":"OUTLINE"}"#,
            Document,
            Outline,
        ),
        (
            "only page mode",
            r#"{"pageMode":"outline"}"#,
            Outline,
            Outline,
        ),
    ];
    for (name, json, journal, page) in rows {
        let parsed = parse_vault_config(json.as_bytes());
        assert!(parsed.warnings.is_empty(), "{name}: {:?}", parsed.warnings);
        assert_eq!(parsed.config.journal_mode, journal, "{name}");
        assert_eq!(parsed.config.page_mode, page, "{name}");
    }
}

#[test]
fn note_modes_round_trip() {
    let config = VaultConfig {
        journal_mode: NoteMode::Document,
        page_mode: NoteMode::Outline,
        ..Default::default()
    };
    assert!(!same_vault_config(&config, &VaultConfig::default()));
    // An unknown value read from a newer device falls back to the default; unknown keys stay.
    let old = parse_vault_config(r#"{"pageMode":"kanban","przyszłość":"żółw"}"#.as_bytes());
    assert_eq!(old.config.page_mode, NoteMode::Document);
    let json = String::from_utf8(serialize_vault_config(&config, &old.raw)).expect("utf-8");
    assert!(json.contains("\"journalMode\": \"document\""));
    assert!(json.contains("\"pageMode\": \"outline\""));
    let parsed = parse_vault_config(json.as_bytes());
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    assert!(same_vault_config(&parsed.config, &config));
    assert_eq!(parsed.raw.value("przyszłość").to_qstring(), "żółw");
    let journal_only = VaultConfig {
        journal_mode: NoteMode::Document,
        ..Default::default()
    };
    assert!(!same_vault_config(&journal_only, &VaultConfig::default()));
    let page_only = VaultConfig {
        page_mode: NoteMode::Outline,
        ..Default::default()
    };
    assert!(!same_vault_config(&page_only, &VaultConfig::default()));
}

#[test]
fn periodic_keys() {
    let parsed = parse_vault_config(
        r#"{"journalsFolder":"Dziennik","weeklyFolder":"Dziennik/Tygodnie","weeklyFileFormat":" 'Tydzień' ww yyyy ","weeklyTemplate":"szablony/tydzień.md","monthlyFileFormat":"yyyy-MM-dd","monthlyTemplate":"szablony/miesiąc.md"}"#.as_bytes(),
    );
    let c = &parsed.config;
    assert_eq!(c.weekly_folder, "Dziennik/Tygodnie");
    assert_eq!(c.weekly_file_format, "'Tydzień' ww yyyy");
    assert_eq!(c.weekly_template, "szablony/tydzień.md");
    assert_eq!(c.monthly_folder, "Dziennik");
    assert_eq!(c.monthly_file_format, "yyyy-MM");
    assert_eq!(c.monthly_template, "szablony/miesiąc.md");
    assert_eq!(parsed.warnings.len(), 1);
    assert!(parsed.warnings[0].contains("monthlyFileFormat"));
    // Written back and read again; each key takes part in the comparison.
    let again = parse_vault_config(&serialize_vault_config(&parsed.config, &parsed.raw));
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    assert!(same_vault_config(&again.config, &parsed.config));
    let fields: [fn(&mut VaultConfig) -> &mut String; 6] = [
        |c| &mut c.weekly_folder,
        |c| &mut c.weekly_file_format,
        |c| &mut c.weekly_template,
        |c| &mut c.monthly_folder,
        |c| &mut c.monthly_file_format,
        |c| &mut c.monthly_template,
    ];
    for field in fields {
        let mut other = parsed.config.clone();
        field(&mut other).push('x');
        assert!(!same_vault_config(&other, &parsed.config));
    }
    // An unusable format set in memory is written as the default.
    let broken = VaultConfig {
        weekly_file_format: "ww".into(),
        ..Default::default()
    };
    assert_eq!(
        vault_config_to_json(&broken)
            .value("weeklyFileFormat")
            .to_qstring(),
        "yyyy-'W'ww"
    );
}

#[test]
fn flashcards_defaults() {
    let parsed = parse_vault_config(b"{}");
    let fc = &parsed.config.flashcards;
    assert!(fc.tags.is_empty());
    assert_eq!(fc.single_line_separator, "::");
    assert_eq!(fc.single_line_reversed_separator, ":::");
    assert_eq!(fc.multiline_separator, "?");
    assert_eq!(fc.multiline_reversed_separator, "??");
    assert_eq!(fc.multiline_end_marker, "");
    assert!(fc.cloze_highlights);
    assert!(!fc.cloze_bold);
    assert!(!fc.cloze_curly);
    assert!(!fc.folders_as_decks);
    assert!(fc.review_tags.is_empty()); // #review
    assert_eq!(fc.base_ease, 250);
    assert_eq!(fc.easy_bonus, 1.3);
    assert_eq!(fc.lapses_interval_change, 0.5);
    assert_eq!(fc.max_note_interval, 36525);
    assert!(fc.load_balance);
    // Nothing of it in a file that never set it.
    let saved =
        String::from_utf8(serialize_vault_config(&parsed.config, &parsed.raw)).expect("utf-8");
    assert!(!saved.contains("flashcards"));
    assert!(!vault_config_to_json(&parsed.config).contains_key("flashcards"));
}

fn flag(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

fn flashcards_field(fc: &FlashcardsConfig, field: &str) -> String {
    match field {
        "tags" => fc.tags.join(","),
        "single" => fc.single_line_separator.clone(),
        "singleReversed" => fc.single_line_reversed_separator.clone(),
        "multi" => fc.multiline_separator.clone(),
        "endMarker" => fc.multiline_end_marker.clone(),
        "bold" => flag(fc.cloze_bold).into(),
        "clozes" => [fc.cloze_highlights, fc.cloze_bold, fc.cloze_curly]
            .map(flag)
            .join(","),
        "folders" => flag(fc.folders_as_decks).into(),
        "clozesAsInputs" => flag(fc.clozes_as_inputs).into(),
        "openRandomNote" => flag(fc.open_random_note).into(),
        "reviewTags" => fc.review_tags.join(","),
        "tagsToIgnore" => fc.tags_to_ignore.join(","),
        "noteTagsToIgnore" => fc.note_tags_to_ignore.join(","),
        "clozePatterns" => fc.cloze_patterns.join("|"),
        "foldersToIgnore" => fc.folders_to_ignore.join("|"),
        "weights" => fc
            .fsrs_weights
            .iter()
            .map(|&w| n(w))
            .collect::<Vec<_>>()
            .join(","),
        "algorithm" => [
            fc.base_ease.to_string(),
            n(fc.easy_bonus),
            n(fc.lapses_interval_change),
            fc.max_note_interval.to_string(),
            flag(fc.load_balance).into(),
        ]
        .join(","),
        _ => panic!("{field}"),
    }
}

#[test]
fn flashcards_parse() {
    let w = "[0.212,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658";
    let rows: Vec<(&str, String, usize, &str, &str)> = vec![
        ("tags as a list", r##"{"flashcards":{"tags":["#Fiszki"," flashcards/Język ","fiszki","a b"]}}"##.into(), 0, "tags", "fiszki,flashcards/język"),
        ("tags as a text", r##"{"flashcards":{"tags":"#Fiszki, żółwie  #słówka"}}"##.into(), 0, "tags", "fiszki,żółwie,słówka"),
        ("tags of numbers", r##"{"flashcards":{"tags":[1,2]}}"##.into(), 1, "tags", ""),
        ("an empty list is none", r##"{"flashcards":{"tags":[]}}"##.into(), 0, "tags", ""),
        ("a single-line separator", r##"{"flashcards":{"singleLineSeparator":" → "}}"##.into(), 0, "single", " → "),
        ("a separator switched off", r##"{"flashcards":{"singleLineReversedSeparator":""}}"##.into(), 0, "singleReversed", ""),
        ("a multi-line separator is trimmed", r##"{"flashcards":{"multilineSeparator":" ?? "}}"##.into(), 0, "multi", "??"),
        ("an end marker", r##"{"flashcards":{"multilineEndMarker":" --- "}}"##.into(), 0, "endMarker", "---"),
        ("a line break in a separator", r##"{"flashcards":{"multilineSeparator":"a\nb"}}"##.into(), 1, "multi", "?"),
        ("a separator of 41 characters", format!(r#"{{"flashcards":{{"singleLineSeparator":"{}"}}}}"#, "x".repeat(41)), 1, "single", "::"),
        ("a separator that is no text", r##"{"flashcards":{"singleLineSeparator":5}}"##.into(), 1, "single", "::"),
        ("not an object", r##"{"flashcards":[1]}"##.into(), 1, "single", "::"),
        ("a flag that is no flag", r##"{"flashcards":{"clozeBold":"yes"}}"##.into(), 1, "bold", "false"),
        ("clozes", r##"{"flashcards":{"clozeBold":true,"clozeCurly":true,"clozeHighlights":false}}"##.into(), 0, "clozes", "false,true,true"),
        ("folders", r##"{"flashcards":{"foldersAsDecks":true}}"##.into(), 0, "folders", "true"),
        ("clozes as inputs", r##"{"flashcards":{"clozesAsInputs":true}}"##.into(), 0, "clozesAsInputs", "true"),
        ("a random note", r##"{"flashcards":{"openRandomNote":true}}"##.into(), 0, "openRandomNote", "true"),
        ("review tags as a list", r##"{"flashcards":{"reviewTags":["#Powtórka","review","review"]}}"##.into(), 0, "reviewTags", "powtórka,review"),
        ("review tags as a text", r##"{"flashcards":{"reviewTags":"#Nauka, żółw"}}"##.into(), 0, "reviewTags", "nauka,żółw"),
        ("review tags that are none", r##"{"flashcards":{"reviewTags":5}}"##.into(), 1, "reviewTags", ""),
        ("the algorithm", r##"{"flashcards":{"baseEase":300,"easyBonus":1.5,"lapsesIntervalChange":0.8,"maxNoteInterval":365,"loadBalance":false}}"##.into(), 0, "algorithm", "300,1.5,0.8,365,false"),
        ("the algorithm at its limits", r##"{"flashcards":{"baseEase":130,"easyBonus":5,"lapsesIntervalChange":0.1,"maxNoteInterval":1}}"##.into(), 0, "algorithm", "130,5,0.1,1,true"),
        ("the algorithm out of range", r##"{"flashcards":{"baseEase":129,"easyBonus":0.9,"lapsesIntervalChange":1.1,"maxNoteInterval":36526}}"##.into(), 4, "algorithm", "250,1.3,0.5,36525,true"),
        ("the algorithm in words", r##"{"flashcards":{"baseEase":"dużo","loadBalance":"tak"}}"##.into(), 2, "algorithm", "250,1.3,0.5,36525,true"),
        ("tags to ignore", r##"{"flashcards":{"tagsToIgnore":"#Szkic, plan/Stary"}}"##.into(), 0, "tagsToIgnore", "szkic,plan/stary"),
        ("note tags to ignore", r##"{"flashcards":{"noteTagsToIgnore":["#Wstrzymane"]}}"##.into(), 0, "noteTagsToIgnore", "wstrzymane"),
        ("folders to ignore", r##"{"flashcards":{"foldersToIgnore":[" Archiwum ","**/*.excalidraw.md","Archiwum"]}}"##.into(), 0, "foldersToIgnore", "Archiwum|**/*.excalidraw.md"),
        ("cloze patterns", r##"{"flashcards":{"clozePatterns":["<<[123;;]answer[;;hint]>>","|[123;;]answer[;;hint]|"]}}"##.into(), 0, "clozePatterns", "<<[123;;]answer[;;hint]>>||[123;;]answer[;;hint]|"),
        ("folders to ignore that are none", r##"{"flashcards":{"foldersToIgnore":[1]}}"##.into(), 1, "foldersToIgnore", ""),
        ("FSRS parameters", format!(r#"{{"flashcards":{{"fsrsWeights":{w},0.2]}}}}"#), 0, "weights",
         "0.212,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,0.2"),
        ("FSRS parameters out of bounds",
         r##"{"flashcards":{"fsrsWeights":[500,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,5]}}"##.into(),
         0, "weights", "100,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,0.8"),
        ("twenty FSRS parameters", format!(r#"{{"flashcards":{{"fsrsWeights":{w}]}}}}"#), 1, "weights", ""),
        ("an FSRS parameter in words", format!(r#"{{"flashcards":{{"fsrsWeights":{w},"dużo"]}}}}"#), 1, "weights", ""),
        ("no FSRS parameters", r##"{"flashcards":{"fsrsWeights":[]}}"##.into(), 0, "weights", ""),
        ("FSRS parameters as a text", r##"{"flashcards":{"fsrsWeights":"0.2"}}"##.into(), 1, "weights", ""),
        ("a fraction of a whole ease", r##"{"flashcards":{"baseEase":250.5}}"##.into(), 1, "algorithm", "250,1.3,0.5,36525,true"),
        // (Beyond the C++ rows: a separator of 20 emoji is 40 UTF-16 units, 21 are 42.)
        ("a separator of 20 emoji", format!(r#"{{"flashcards":{{"singleLineSeparator":"{}"}}}}"#, "🦕".repeat(20)), 0, "single", "🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕"),
        ("a separator of 21 emoji", format!(r#"{{"flashcards":{{"singleLineSeparator":"{}"}}}}"#, "🦕".repeat(21)), 1, "single", "::"),
    ];
    for (name, json, warnings, field, expected) in rows {
        let parsed = parse_vault_config(json.as_bytes());
        assert_eq!(
            parsed.warnings.len(),
            warnings,
            "{name}: {:?}",
            parsed.warnings
        );
        assert_eq!(
            flashcards_field(&parsed.config.flashcards, field),
            expected,
            "{name}"
        );
    }
}

#[test]
fn flashcards_round_trip() {
    let mut config = VaultConfig::default();
    let weights = vec![
        0.3, 1.2931, 4.5, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
        0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.25,
    ];
    {
        let fc = &mut config.flashcards;
        fc.tags = vec!["fiszki".into(), "słówka/łatwe".into()];
        fc.single_line_separator = " => ".into();
        fc.multiline_separator.clear(); // off
        fc.multiline_end_marker = "---".into();
        fc.cloze_highlights = false;
        fc.cloze_bold = true;
        fc.folders_as_decks = true;
        fc.review_tags = vec!["powtórka".into()];
        fc.base_ease = 230;
        fc.easy_bonus = 1.2;
        fc.load_balance = false;
        fc.fsrs_weights = weights.clone();
    }
    // A key of a newer version stays, and so does everything else of the file.
    let old = parse_vault_config(
        r#"{"flashcards":{"przyszłość":[1,2],"clozeCurly":true},"inne":"żółw"}"#.as_bytes(),
    );
    assert!(old.config.flashcards.cloze_curly);
    let json = serialize_vault_config(&config, &old.raw);
    let parsed = parse_vault_config(&json);
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    assert!(same_vault_config(&parsed.config, &config));
    assert!(!parsed.config.flashcards.cloze_curly); // the config's value, not the old file's
    let o = parsed
        .raw
        .value("flashcards")
        .as_object()
        .expect("object")
        .clone();
    assert_eq!(o.value("przyszłość").as_array().map(Vec::len), Some(2));
    assert_eq!(parsed.raw.value("inne").to_qstring(), "żółw");
    assert!(!o.contains_key("singleLineReversedSeparator")); // the default is not written
    assert!(!o.contains_key("clozeCurly"));
    assert_eq!(o.value("baseEase").to_int(), 230);
    assert_eq!(o.value("easyBonus").to_double(), 1.2);
    assert!(!o.value("loadBalance").to_bool_or(true));
    assert!(!o.contains_key("lapsesIntervalChange")); // the defaults are not written
    assert!(!o.contains_key("maxNoteInterval"));
    assert_eq!(o.value("fsrsWeights").as_array().map(Vec::len), Some(21));
    assert_eq!(o.value("fsrsWeights").at(2).to_double(), 4.5);
    assert_eq!(parsed.config.flashcards.review_tags, ["powtórka"]);
    assert_eq!(
        o.value("reviewTags"),
        &Value::Array(vec![Value::from("powtórka")])
    );
    assert_eq!(o.value("multilineSeparator").to_qstring(), ""); // "off" is written
    assert!(o.contains_key("multilineSeparator"));
    // Back to the defaults: the object goes, with nothing else of its own left in it.
    let plain = parse_vault_config(&serialize_vault_config(
        &VaultConfig::default(),
        &parse_vault_config(&json).raw,
    ));
    assert_eq!(
        plain
            .raw
            .value("flashcards")
            .as_object()
            .map(|o| o.keys().map(str::to_string).collect::<Vec<_>>()),
        Some(vec!["przyszłość".to_string()])
    );
    let own_only = parse_vault_config(br#"{"flashcards":{"clozeBold":true}}"#);
    assert!(
        !String::from_utf8(serialize_vault_config(
            &VaultConfig::default(),
            &own_only.raw
        ))
        .expect("utf-8")
        .contains("flashcards")
    );
    // A "flashcards" that is no object is left alone unless something is to be written.
    let broken = parse_vault_config(br#"{"flashcards":"x"}"#);
    assert_eq!(
        parse_vault_config(&serialize_vault_config(&broken.config, &broken.raw))
            .raw
            .value("flashcards")
            .to_qstring(),
        "x"
    );
    // Each field takes part in the comparison.
    let flags: [fn(&mut FlashcardsConfig) -> &mut bool; 4] = [
        |c| &mut c.cloze_highlights,
        |c| &mut c.cloze_bold,
        |c| &mut c.cloze_curly,
        |c| &mut c.folders_as_decks,
    ];
    for f in flags {
        let mut other = VaultConfig::default();
        let v = f(&mut other.flashcards);
        *v = !*v;
        assert!(!same_vault_config(&other, &VaultConfig::default()));
    }
    let texts: [fn(&mut FlashcardsConfig) -> &mut String; 5] = [
        |c| &mut c.single_line_separator,
        |c| &mut c.single_line_reversed_separator,
        |c| &mut c.multiline_separator,
        |c| &mut c.multiline_reversed_separator,
        |c| &mut c.multiline_end_marker,
    ];
    for f in texts {
        let mut other = VaultConfig::default();
        f(&mut other.flashcards).push('x');
        assert!(!same_vault_config(&other, &VaultConfig::default()));
    }
    let mut tagged = VaultConfig::default();
    tagged.flashcards.tags = vec!["x".into()];
    assert!(!same_vault_config(&tagged, &VaultConfig::default()));
    let mut reviewed = VaultConfig::default();
    reviewed.flashcards.review_tags = vec!["x".into()];
    assert!(!same_vault_config(&reviewed, &VaultConfig::default()));
    let mut eased = VaultConfig::default();
    eased.flashcards.lapses_interval_change = 0.7;
    assert!(!same_vault_config(&eased, &VaultConfig::default()));
    eased = VaultConfig::default();
    eased.flashcards.max_note_interval = 30;
    assert!(!same_vault_config(&eased, &VaultConfig::default()));
    eased = VaultConfig::default();
    eased.flashcards.fsrs_weights = weights;
    assert!(!same_vault_config(&eased, &VaultConfig::default()));
    assert!(
        !String::from_utf8(serialize_vault_config(
            &VaultConfig::default(),
            &Object::new()
        ))
        .expect("utf-8")
        .contains("fsrsWeights")
    );
}

fn map(items: &[(&str, Variant)]) -> VariantMap {
    items
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

fn s(text: &str) -> Variant {
    Variant::String(text.into())
}

#[test]
fn flashcards_apply_and_settings() {
    let mut c = FlashcardsConfig::default();
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[
            ("tags", s("#Fiszki, Języki")),
            ("clozeBold", Variant::Bool(true)),
            ("multilineEndMarker", s(" ---")),
        ])
    ));
    assert_eq!(c.tags, ["fiszki", "języki"]);
    assert!(c.cloze_bold);
    assert_eq!(c.multiline_end_marker, "---");
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[("tags", Variant::StringList(vec!["#A".into(), "b".into()]))])
    ));
    assert_eq!(c.tags, ["a", "b"]);
    // One bad value, an unknown key or a value of the wrong kind: nothing changes.
    let before = c.clone();
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[
            ("clozeCurly", Variant::Bool(true)),
            ("singleLineSeparator", s("a\nb"))
        ])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("clozeCurly", s("yes"))])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("nope", Variant::Int(1))])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("singleLineSeparator", Variant::Int(5))])
    ));
    assert_eq!(c, before);
    // What the extension gets: every setting, the tags only when the notebook has any.
    let m = flashcards_settings(&c);
    assert_eq!(m["tags"].to_qstring(), "a, b");
    assert_eq!(m["singleLineSeparator"].to_qstring(), "::");
    assert_eq!(m["multilineEndMarker"].to_qstring(), "---");
    assert_eq!(m["clozeBold"], Variant::Bool(true));
    assert!(!flashcards_settings(&FlashcardsConfig::default()).contains_key("tags"));
    assert!(!flashcards_settings(&FlashcardsConfig::default()).contains_key("reviewTags"));
    // The tags of notes to review the same way.
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[("reviewTags", s("#Powtórka, nauka"))])
    ));
    assert_eq!(c.review_tags, ["powtórka", "nauka"]);
    assert_eq!(
        flashcards_settings(&c)["reviewTags"].to_qstring(),
        "powtórka, nauka"
    );
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[("reviewTags", s(""))])
    ));
    assert!(c.review_tags.is_empty());
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("reviewTags", Variant::Int(5))])
    ));
    // The note-review algorithm: numbers in their ranges (an integer ease and interval), a flag.
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[
            ("baseEase", Variant::Int(280)),
            ("easyBonus", Variant::Double(1.6)),
            ("lapsesIntervalChange", Variant::Double(0.4)),
            ("maxNoteInterval", Variant::Int(3650)),
            ("loadBalance", Variant::Bool(false)),
        ])
    ));
    assert_eq!(c.base_ease, 280);
    assert_eq!(c.easy_bonus, 1.6);
    assert_eq!(c.lapses_interval_change, 0.4);
    assert_eq!(c.max_note_interval, 3650);
    assert!(!c.load_balance);
    let algorithm = flashcards_settings(&c);
    assert_eq!(algorithm["baseEase"], Variant::Double(280.0));
    assert_eq!(algorithm["easyBonus"], Variant::Double(1.6));
    assert_eq!(algorithm["lapsesIntervalChange"], Variant::Double(0.4));
    assert_eq!(algorithm["maxNoteInterval"], Variant::Double(3650.0));
    assert_eq!(algorithm["loadBalance"], Variant::Bool(false));
    let eased = c.clone();
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("baseEase", Variant::Int(1001))])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("easyBonus", s("dużo"))])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("maxNoteInterval", Variant::Int(0))])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("loadBalance", Variant::Int(1))])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("baseEase", Variant::Bool(true))])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("clozeBold", s("true"))])
    ));
    assert_eq!(c, eased);
    // A number as a settings field types it: a dot or a comma.
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[("easyBonus", s(" 1,45 ")), ("baseEase", s("260"))])
    ));
    assert_eq!(c.easy_bonus, 1.45);
    assert_eq!(c.base_ease, 260);
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("baseEase", s("260,5"))])
    ));
    // Folders to ignore: a text of them (by commas) or a list; given to the extension as a list.
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[
            ("foldersToIgnore", s("Archiwum, Kursy/*/*.md")),
            ("tagsToIgnore", s("#Szkic"))
        ])
    ));
    assert_eq!(c.folders_to_ignore, ["Archiwum", "Kursy/*/*.md"]);
    assert_eq!(
        flashcards_settings(&c)["foldersToIgnore"],
        Variant::StringList(c.folders_to_ignore.clone())
    );
    assert_eq!(
        flashcards_settings(&c)["tagsToIgnore"].to_qstring(),
        "szkic"
    );
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[("foldersToIgnore", s("")), ("tagsToIgnore", s(""))])
    ));
    assert!(c.folders_to_ignore.is_empty() && c.tags_to_ignore.is_empty());
    assert!(!flashcards_settings(&c).contains_key("foldersToIgnore"));
    // Cloze patterns: a text of them one per line.
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[(
            "clozePatterns",
            s("<<[123;;]answer[;;hint]>>\n\n|[123;;]answer[;;hint]|")
        )])
    ));
    assert_eq!(c.cloze_patterns.len(), 2);
    assert_eq!(
        flashcards_settings(&c)["clozePatterns"],
        Variant::StringList(c.cloze_patterns.clone())
    );
    // FSRS's parameters: 21 numbers (a list, or a text), clipped to FSRS's bounds; an empty one is
    // the defaults again.
    let weights: Vec<Variant> = [
        0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796,
        1.4835, 0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.9,
    ]
    .into_iter()
    .map(Variant::Double)
    .collect();
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[("fsrsWeights", Variant::List(weights))])
    ));
    assert_eq!(c.fsrs_weights.len(), 21);
    assert_eq!(c.fsrs_weights.last(), Some(&0.8));
    match &flashcards_settings(&c)["fsrsWeights"] {
        Variant::List(items) => assert_eq!(items.len(), 21),
        other => panic!("{other:?}"),
    }
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[(
            "fsrsWeights",
            s(
                "0.3, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835, 0.0614, \
               0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.2"
            )
        )])
    ));
    assert_eq!(c.fsrs_weights.first(), Some(&0.3));
    let fitted = c.clone();
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[(
            "fsrsWeights",
            Variant::List(vec![Variant::Int(1), Variant::Int(2), Variant::Int(3)])
        )])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("fsrsWeights", s("1, 2, dużo"))])
    ));
    assert!(!apply_flashcards_config(
        &mut c,
        &map(&[("fsrsWeights", Variant::Int(5))])
    ));
    assert_eq!(c, fitted);
    assert!(apply_flashcards_config(
        &mut c,
        &map(&[("fsrsWeights", s(""))])
    ));
    assert!(c.fsrs_weights.is_empty());
    assert!(!flashcards_settings(&c).contains_key("fsrsWeights"));
    assert_eq!(
        normalize_flashcard_tags(&["#Żółw", "  ", "#", "a b", "żółw"]),
        ["żółw"]
    );
}

#[test]
fn theme_page() {
    let rows = [
        ("none", "{}", "", 0),
        (
            "a page",
            r#"{"themePage":"Motywy/Sepia ciepła.md"}"#,
            "Motywy/Sepia ciepła.md",
            0,
        ),
        (
            "normalised",
            r#"{"themePage":"./Motywy//Żółty.md"}"#,
            "Motywy/Żółty.md",
            0,
        ),
        ("empty", r#"{"themePage":""}"#, "", 0),
        ("not a page", r#"{"themePage":"Motywy/obraz.png"}"#, "", 1),
        (
            "hidden folder",
            r#"{"themePage":".obsidian/theme.md"}"#,
            "",
            1,
        ),
        (
            "kept in the notebook",
            r#"{"themePage":"../inny/Motyw.md"}"#,
            "inny/Motyw.md",
            0,
        ),
        ("a number", r#"{"themePage":3}"#, "", 1),
    ];
    for (name, json, theme, warnings) in rows {
        let parsed = parse_vault_config(json.as_bytes());
        assert_eq!(parsed.config.theme_page, theme, "{name}");
        assert_eq!(parsed.warnings.len(), warnings, "{name}");
        // Written back only while there is one; a file's invalid value goes with the save.
        let saved = serialize_vault_config(&parsed.config, &parsed.raw);
        assert_eq!(
            String::from_utf8_lossy(&saved).contains("themePage"),
            !theme.is_empty(),
            "{name}"
        );
        let again = parse_vault_config(&saved);
        assert_eq!(again.config.theme_page, theme, "{name}");
        assert!(again.warnings.is_empty(), "{name}");
        let mut other = parsed.config.clone();
        other.theme_page = "Motywy/Inny.md".into();
        assert!(!same_vault_config(&other, &parsed.config), "{name}");
        // Cleared: gone from the file, whatever it held.
        other.theme_page.clear();
        assert!(
            !String::from_utf8_lossy(&serialize_vault_config(&other, &again.raw))
                .contains("themePage")
        );
    }
}

#[test]
fn serialize_round_trip() {
    let config = VaultConfig {
        journals_folder: "Dziennik".into(),
        journal_file_format: "dd.MM.yyyy".into(),
        new_pages_folder: "Strony".into(),
        default_reminder_time: Time::constant(8, 30, 0, 0),
        week_starts_on: 7,
        ..Default::default()
    };
    let mut plugin = Object::new();
    plugin.insert("on", true);
    let mut raw = Object::new();
    raw.insert("pluginX", plugin);
    raw.insert("journalsFolder", "stary");
    let json = serialize_vault_config(&config, &raw);
    assert!(json.ends_with(b"\n"));
    assert!(String::from_utf8_lossy(&json).contains("\n    \"")); // indented
    let parsed = parse_vault_config(&json);
    assert!(parsed.warnings.is_empty());
    assert!(same_vault_config(&parsed.config, &config));
    assert_eq!(parsed.raw.value("version").to_int(), 1);
    assert_eq!(parsed.raw.value("weekStartsOn").to_int(), 0);
    assert_eq!(
        parsed.raw.value("defaultReminderTime").to_qstring(),
        "08:30"
    );
    assert!(parsed.raw.value("pluginX").get("on").to_bool());
    // The bytes as Qt writes them.
    assert_eq!(
        String::from_utf8(json).expect("utf-8"),
        "{\n    \"attachmentsFolder\": \"assets\",\n    \"defaultReminderTime\": \"08:30\",\n    \
         \"journalFileFormat\": \"dd.MM.yyyy\",\n    \"journalMode\": \"outline\",\n    \
         \"journalTemplate\": \"templates/journal.md\",\n    \"journalsFolder\": \"Dziennik\",\n    \
         \"monthlyFileFormat\": \"yyyy-MM\",\n    \"monthlyFolder\": \"journals\",\n    \
         \"monthlyTemplate\": \"templates/monthly.md\",\n    \"newPagesFolder\": \"Strony\",\n    \
         \"pageMode\": \"document\",\n    \"pluginX\": {\n        \"on\": true\n    },\n    \
         \"templatesFolder\": \"templates\",\n    \"version\": 1,\n    \"weekStartsOn\": 0,\n    \
         \"weeklyFileFormat\": \"yyyy-'W'ww\",\n    \"weeklyFolder\": \"journals\",\n    \
         \"weeklyTemplate\": \"templates/weekly.md\"\n}\n"
    );
}

#[test]
fn serialize_sanitises() {
    // (The C++ row's invalid QTime and NoteMode values cannot be made in Rust: a jiff Time is always
    // valid, a NoteMode always one of two.)
    let config = VaultConfig {
        journal_file_format: "yyyy".into(), // not usable: one file per year
        week_starts_on: 0,
        journals_folder: "/Dziennik/../Dni/".into(),
        ..Default::default()
    };
    let json = vault_config_to_json(&config);
    assert_eq!(json.value("journalFileFormat").to_qstring(), "yyyy-MM-dd");
    assert_eq!(json.value("defaultReminderTime").to_qstring(), "09:00");
    assert_eq!(json.value("weekStartsOn").to_int(), 1);
    assert_eq!(json.value("journalsFolder").to_qstring(), "Dni");
    assert_eq!(json.value("journalMode").to_qstring(), "outline");
    assert_eq!(json.value("pageMode").to_qstring(), "document");
    assert_eq!(json.len(), 17); // with the weekly and monthly notes' six
    let sunday = VaultConfig {
        week_starts_on: 8,
        ..Default::default()
    };
    assert_eq!(
        vault_config_to_json(&sunday).value("weekStartsOn").to_int(),
        1
    );
}

#[test]
fn usable_journal_format() {
    let rows = [
        ("iso", "yyyy-MM-dd", true),
        ("polish", "dd.MM.yyyy", true),
        ("underscores", "yyyy_MM_dd", true),
        ("month names", "MMM d, yyyy", true),
        ("nested folders", "yyyy/MM/dd", true),
        ("no year", "dd.MM", false),
        ("literal", "'dziennik'", false),
        ("empty", "", false),
    ];
    for (name, format, usable) in rows {
        assert_eq!(is_usable_journal_format(format), usable, "{name}");
    }
}

#[test]
fn config_path() {
    assert_eq!(VAULT_CONFIG_PATH, ".brulion/config.json");
    assert_eq!(VAULT_DICTIONARY_PATH, ".brulion/dictionary.txt");
    assert_eq!(COMMENTS_FOLDER, ".brulion/comments");
    assert!(is_notebook_settings_file(".brulion/config.json"));
    assert!(is_notebook_settings_file(".brulion/dictionary.txt"));
    assert!(!is_notebook_settings_file(".brulion/encryption.json"));
}

#[test]
fn notebook_data_file_predicate() {
    for path in [
        ".brulion/config.json",
        ".brulion/dictionary.txt",
        ".brulion/comments/20261129-101200-ania-k3f9.md",
        ".brulion/comments/zażółć-gęślą-jaźń.md",
        ".brulion/comments/20261129-101200-ania-k3f9.conflict-telefon-20261014-100000.md",
    ] {
        assert!(is_notebook_data_file(path), "expected true: {path:?}");
        assert!(
            brulion_vault::is_notebook_data_file(path),
            "re-export true: {path:?}"
        );
    }
    for path in [
        "",
        "Notatka.md",
        ".brulion/comments",
        ".brulion/comments/",
        ".brulion/comments/.md",
        ".brulion/comments/.ukryty.md",
        ".brulion/comments/.brulion-tmp-0123456789abcdef.md",
        ".brulion/comments/a.txt",
        ".brulion/comments/a.MD",
        ".brulion/comments/x/a.md",
        ".brulion/comments/../../poza.md",
        ".brulion/comments/../dictionary.txt",
        ".brulion/comments/..\\..\\poza.md",
        ".brulion/comments/a\\..\\..\\poza.md",
        ".brulion/comments/a\\b.md",
        ".brulion/comments\\a.md",
        ".brulion/Comments/a.md",
        ".Brulion/config.json",
        ".Brulion/dictionary.txt",
        ".BRULION/comments/a.md",
        ".brulion/DICTIONARY.TXT",
        ".brulion/dictionary.txt/x.md",
        ".brulion/chats/wątek.json",
        ".brulion/state.json",
        "Dziennik/.brulion/config.json",
        "Dziennik/.brulion/comments/a.md",
    ] {
        assert!(!is_notebook_data_file(path), "expected false: {path:?}");
    }
}

#[test]
fn chat_data_file_predicate() {
    assert_eq!(CHATS_FOLDER, ".brulion/chats");
    for path in [
        ".brulion/chats/watek-1.json",
        ".brulion/chats/wątek-zażółć-gęślą-jaźń.json",
        ".brulion/chats/watek-1.conflict-telefon-20261014-100000.json",
        ".brulion/chats/ai-note-0123456789abcdef.json",
    ] {
        assert!(is_chat_data_file(path), "expected true: {path:?}");
        assert!(is_chat_thread_path(path), "thread path: {path:?}");
        assert!(!is_notebook_data_file(path), "not notebook data: {path:?}");
    }
    for path in [
        "",
        "Notatka.json",
        ".brulion/chats",
        ".brulion/chats/",
        ".brulion/chats/.json",
        ".brulion/chats/.watek-1.json.tmp",
        ".brulion/chats/.ukryty.json",
        ".brulion/chats/watek.json.tmp",
        ".brulion/chats/watek.md",
        ".brulion/chats/watek.JSON",
        ".brulion/chats/archiwum/stary.json",
        ".brulion/chats/../config.json",
        ".brulion/chats/../../poza.json",
        ".brulion/chats/..\\..\\poza.json",
        ".brulion/chats/a\\b.json",
        ".brulion/chats\\a.json",
        ".brulion/Chats/a.json",
        ".BRULION/chats/a.json",
        ".brulion/chats-old.json",
        ".brulion/comments/a.json",
        "Dziennik/.brulion/chats/a.json",
    ] {
        assert!(!is_chat_data_file(path), "expected false: {path:?}");
    }
    // The folder itself is a chat path (the vault tracks it), never a data file.
    assert!(is_chat_thread_path(CHATS_FOLDER));
}

#[test]
fn dictionary() {
    // One word per line, trimmed, blank lines, duplicates and lines over 100 UTF-16 units left out,
    // sorted by code unit (letter case counts).
    let text = "kraków\r\n  Kraków \n\nżółw\nźdźbło\nżółw\nAla\n🦕🦕\n".to_string()
        + &"x".repeat(101)
        + "\n"
        + &"y".repeat(100);
    let words = parse_dictionary(&text);
    assert_eq!(
        words,
        [
            "Ala",
            "Kraków",
            "kraków",
            "y".repeat(100).as_str(),
            "źdźbło",
            "żółw",
            "🦕🦕"
        ]
    );
    assert_eq!(parse_dictionary(""), Vec::<String>::new());
    assert_eq!(parse_dictionary(&"🦕".repeat(50)).len(), 1); // 100 units
    assert!(parse_dictionary(&"🦕".repeat(51)).is_empty()); // 102 units
    // A character beyond the BMP sorts before U+E000 (UTF-16's order, not the code points').
    assert_eq!(
        parse_dictionary("\u{e000}\n\u{1f995}"),
        ["\u{1f995}", "\u{e000}"]
    );
    assert_eq!(
        serialize_dictionary(&["żółw", " Ala", "", "żółw", "Kraków"]),
        "Ala\nKraków\nżółw\n"
    );
    assert_eq!(serialize_dictionary::<&str>(&[]), "");
}
