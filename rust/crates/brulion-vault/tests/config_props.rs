//! Property tests of the settings: no config.json, Obsidian file or note (they come from anywhere:
//! sync, imports) makes a parser panic; what is written reads back as the same settings and is
//! written again byte for byte; the migration is idempotent; one key written keeps the note's body
//! and line endings; a trash stamp inserted comes off again; the dictionary is a fixed point.

use brulion_qtjson::Value;
use brulion_vault::config::*;
use brulion_vault::obsidian::*;
use brulion_vault::settingsnote::*;
use brulion_vault::util;
use proptest::prelude::*;

/// JSON made of config.json's pieces: keys, values valid and not, structure and garbage.
fn jsonish() -> impl Strategy<Value = Vec<u8>> {
    let piece = prop::sample::select(vec![
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        " ",
        "\n",
        "\"journalsFolder\"",
        "\"weekStartsOn\"",
        "\"flashcards\"",
        "\"tags\"",
        "\"fsrsWeights\"",
        "\"baseEase\"",
        "\"journalFileFormat\"",
        "\"defaultReminderTime\"",
        "\"pageMode\"",
        "\"themePage\"",
        "\"weeklyFileFormat\"",
        "\"Dziennik\"",
        "\"żółw\"",
        "\"dd.MM.yyyy\"",
        "\"8:30\"",
        "\"outline\"",
        "0",
        "1",
        "7",
        "1.5",
        "-2",
        "1e300",
        "true",
        "null",
        "\"#Fiszki, słówka\"",
        "\"\\u017c\"",
        "\"\\ud800\"",
        "\u{feff}",
        "\"a\\nb\"",
        "\"🦕\"",
    ]);
    prop::collection::vec(piece, 0..40).prop_map(|p| p.concat().into_bytes())
}

/// A config.json that parses: an object of known keys with values of every kind.
fn config_json() -> impl Strategy<Value = Vec<u8>> {
    let key = prop::sample::select(vec![
        "journalsFolder",
        "journalFileFormat",
        "newPagesFolder",
        "attachmentsFolder",
        "templatesFolder",
        "journalTemplate",
        "defaultReminderTime",
        "weekStartsOn",
        "journalMode",
        "pageMode",
        "weeklyFolder",
        "weeklyFileFormat",
        "monthlyFileFormat",
        "themePage",
        "version",
        "przyszłość",
    ]);
    let value = prop::sample::select(vec![
        "\"Dziennik\"",
        "\"./a//b/\"",
        "\"dd.MM.yyyy\"",
        "\"yyyy\"",
        "\"07:05\"",
        "\"24:00\"",
        "0",
        "3",
        "8",
        "1.5",
        "\"document\"",
        "\"kanban\"",
        "\"Motywy/Sepia.md\"",
        "\"a.png\"",
        "null",
        "true",
        "[1, 2]",
        "{\"a\": 1}",
        "\"yyyy-'W'ww\"",
        "\"MM.yyyy\"",
        "\"żółw\"",
    ]);
    let flash = prop::sample::select(vec![
        "",
        "\"tags\": \"#Fiszki, Słówka\"",
        "\"clozeBold\": true",
        "\"baseEase\": 300",
        "\"easyBonus\": 9",
        "\"singleLineSeparator\": \" → \"",
        "\"przyszłość\": [1]",
        "\"foldersToIgnore\": \"a, b, a\"",
        "\"fsrsWeights\": [500,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,5]",
    ]);
    (
        prop::collection::vec((key, value), 0..8),
        prop::collection::vec(flash, 0..3),
    )
        .prop_map(|(pairs, fc)| {
            let mut members: Vec<String> =
                pairs.iter().map(|(k, v)| format!("\"{k}\": {v}")).collect();
            let fc: Vec<&str> = fc.into_iter().filter(|s| !s.is_empty()).collect();
            if !fc.is_empty() {
                members.push(format!("\"flashcards\": {{{}}}", fc.join(", ")));
            }
            format!("{{{}}}", members.join(", ")).into_bytes()
        })
}

fn noteish() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "---",
        "\n",
        "\r\n",
        "brulion: settings",
        "brulion: Settings",
        "weekStartsOn: 0",
        "weekStartsOn: wtorek",
        "journalsFolder: Dziennik",
        "flashcards:",
        "  tags: [fiszki, słówka]",
        "  clozeBold: true",
        "- x",
        ": :",
        "# Ustawienia",
        "Zwykła notatka.",
        "\u{feff}",
        "a: [",
        "defaultReminderTime: \"08:30\"",
        " ",
    ]);
    prop::collection::vec(piece, 0..24).prop_map(|p| p.concat())
}

fn value() -> impl Strategy<Value = Value> {
    prop::sample::select(vec![
        Value::from("Dziennik"),
        Value::Integer(2),
        Value::Bool(true),
        Value::Null,
        Value::Double(1.5),
        Value::from("a: b"),
        Value::from("żółw\nżaba"),
        Value::Array(vec![Value::from("x"), Value::Integer(1)]),
        Value::Undefined,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn parsers_never_panic(json in jsonish(), note in noteish()) {
        let parsed = parse_vault_config(&json);
        let _ = serialize_vault_config(&parsed.config, &parsed.raw);
        let files = ObsidianVaultFiles {
            daily_notes: Some(json.clone()),
            app: Some(json.clone()),
            templates: Some(json.clone()),
            core_plugins: Some(json.clone()),
        };
        let _ = adopt_obsidian_settings(&files, &["2026-10-27.md".into()], &VaultConfig::default());
        let _ = merged_config(&json, &note);
        let _ = migrated_note(&json, &note, "pl");
        let _ = qt_date_format_from_moment(&note);
    }

    /// What is written reads back as the same settings, without a warning, and is written again
    /// byte for byte.
    #[test]
    fn written_settings_read_back(json in config_json()) {
        let parsed = parse_vault_config(&json);
        let written = serialize_vault_config(&parsed.config, &parsed.raw);
        let again = parse_vault_config(&written);
        prop_assert!(same_vault_config(&again.config, &parsed.config), "{}", String::from_utf8_lossy(&written));
        prop_assert!(again.warnings.is_empty(), "{:?}", again.warnings);
        prop_assert_eq!(serialize_vault_config(&again.config, &again.raw), written);
    }

    #[test]
    fn migration_is_idempotent(json in config_json(), note in noteish(), pl in any::<bool>()) {
        let lang = if pl { "pl" } else { "en" };
        let once = migrated_note(&json, &note, lang);
        prop_assert!(is_settings_note(&once));
        prop_assert_eq!(migrated_note(&json, &once, lang), once);
    }

    /// One key written keeps the note's body byte for byte (its line endings included).
    #[test]
    fn one_key_keeps_the_body(
        body in "[a-zżółć \\-#\\[\\]]{0,30}(\r?\n[a-zżółć ]{0,20}){0,3}",
        crlf in any::<bool>(),
        key in prop::sample::select(vec!["journalsFolder", "weekStartsOn", "flashcards", "nowy"]),
        v in value(),
    ) {
        let eol = if crlf { "\r\n" } else { "\n" };
        let note = format!("---{eol}brulion: settings{eol}weekStartsOn: 3{eol}---{eol}{body}");
        let written = with_setting(&note, key, &v);
        let tail = format!("---{eol}{body}");
        prop_assert!(written.ends_with(&tail), "{written:?}");
        prop_assert!(is_settings_note(&written));
        if !crlf {
            prop_assert!(!written.contains('\r') || body.contains('\r'));
        }
    }

    /// A trash stamp inserted before the extension comes off again.
    #[test]
    fn trash_stamp_comes_off(name in "[a-zA-Ząęż. ]{1,16}", is_dir in any::<bool>(), n in 0u32..5) {
        let stamp = if n == 0 { " (20261014-101112)".to_string() } else { format!(" (20261014-101112) {}", n + 1) };
        let stamped = util::insert_before_extension(&name, &stamp, is_dir);
        // (Only where the stamp lands before the last extension or at the end.)
        let rest = &stamped[stamped.find(&stamp).expect("inserted") + stamp.len()..];
        prop_assume!(rest.is_empty() || (rest.starts_with('.') && !rest[1..].contains('.')));
        prop_assert_eq!(util::strip_trash_stamp(&stamped), name);
    }

    #[test]
    fn dictionary_is_a_fixed_point(words in prop::collection::vec("[a-zA-ZąęŁŻ🦕 ]{0,8}", 0..12)) {
        let text = serialize_dictionary(&words);
        let parsed = parse_dictionary(&text);
        prop_assert_eq!(serialize_dictionary(&parsed), text.clone());
        prop_assert!(text.is_empty() || text.ends_with('\n'));
        prop_assert_eq!(parse_dictionary(&words.join("\n")), parsed);
    }
}
