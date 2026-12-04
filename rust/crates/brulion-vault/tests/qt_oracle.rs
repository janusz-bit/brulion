//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ vault module answered: config.json files, files written over others, moment.js and
//! Qt date formats, Obsidian's settings, settings notes, their merges, migrations and edits,
//! dictionaries, flashcard values, vault paths) gives the same answer here — compared by the
//! SHA-256 of the answer, written in the format `oracle/oracle.cpp` writes. Set BRULION_VAULT_DUMP
//! to a folder to have the answers that differ written there (`NNNNN.txt`).

use std::io::Read;

use brulion_markdown::value::Value as Variant;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_vault::config::*;
use brulion_vault::obsidian::*;
use brulion_vault::settingsnote;
use brulion_vault::util;
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';
const G: char = '\u{1d}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn b(v: bool) -> String {
    if v { "1" } else { "0" }.into()
}

fn d(v: f64) -> String {
    brulion_qt::number_g(v, 17)
}

fn join(items: &[String], sep: char) -> String {
    items.join(&sep.to_string())
}

fn compact(o: &Object) -> String {
    to_json(&Value::Object(o.clone()), JsonFormat::Compact)
}

fn flashcards_text(c: &FlashcardsConfig) -> String {
    let weights: Vec<String> = c.fsrs_weights.iter().map(|&w| d(w)).collect();
    join(
        &[
            join(&c.tags, G),
            c.single_line_separator.clone(),
            c.single_line_reversed_separator.clone(),
            c.multiline_separator.clone(),
            c.multiline_reversed_separator.clone(),
            c.multiline_end_marker.clone(),
            b(c.cloze_highlights),
            b(c.cloze_bold),
            b(c.cloze_curly),
            b(c.folders_as_decks),
            b(c.clozes_as_inputs),
            b(c.open_random_note),
            join(&c.review_tags, G),
            join(&c.tags_to_ignore, G),
            join(&c.note_tags_to_ignore, G),
            join(&c.folders_to_ignore, G),
            join(&c.cloze_patterns, G),
            c.base_ease.to_string(),
            d(c.easy_bonus),
            d(c.lapses_interval_change),
            c.max_note_interval.to_string(),
            b(c.load_balance),
            join(&weights, G),
        ],
        F,
    )
}

fn mode_number(m: brulion_markdown::types::NoteMode) -> String {
    match m {
        brulion_markdown::types::NoteMode::Outline => "0",
        brulion_markdown::types::NoteMode::Document => "1",
    }
    .into()
}

fn config_text(c: &VaultConfig) -> String {
    let t = c.default_reminder_time;
    join(
        &[
            c.journals_folder.clone(),
            c.journal_file_format.clone(),
            c.new_pages_folder.clone(),
            c.attachments_folder.clone(),
            c.templates_folder.clone(),
            c.journal_template.clone(),
            format!("{:02}:{:02}", t.hour(), t.minute()),
            c.week_starts_on.to_string(),
            mode_number(c.journal_mode),
            mode_number(c.page_mode),
            c.weekly_folder.clone(),
            c.weekly_file_format.clone(),
            c.weekly_template.clone(),
            c.monthly_folder.clone(),
            c.monthly_file_format.clone(),
            c.monthly_template.clone(),
            c.theme_page.clone(),
        ],
        F,
    ) + &R.to_string()
        + &flashcards_text(&c.flashcards)
}

fn parsed_text(p: &ParsedVaultConfig) -> String {
    format!(
        "{}{R}{}{R}{}",
        config_text(&p.config),
        join(&p.warnings, G),
        compact(&p.raw)
    )
}

fn base_of(kind: &[u8]) -> VaultConfig {
    let mut c = VaultConfig::default();
    if kind == b"1" {
        c.journals_folder = "Dziennik".into();
        c.weekly_folder = "Dziennik".into();
        c.monthly_folder = "Miesiące".into();
        c.templates_folder = "Szablony".into();
        c.attachments_folder = String::new();
        c.journal_template = "Szablony/Dzień.md".into();
        c.week_starts_on = 7;
    } else if kind == b"2" {
        c.journals_folder = String::new();
        c.weekly_folder = String::new();
        c.monthly_folder = String::new();
        c.attachments_folder = "Załączniki".into();
    }
    c
}

fn file_of(field: &[u8]) -> Option<Vec<u8>> {
    field.strip_prefix(b"+").map(<[u8]>::to_vec)
}

fn text(bytes: &[u8]) -> String {
    brulion_qt::from_utf8(bytes)
}

fn list_of(field: &[u8]) -> Vec<String> {
    if field.is_empty() {
        Vec::new()
    } else {
        text(field).split(G).map(str::to_string).collect()
    }
}

/// `QJsonValue::toVariant()`, an object {"sl": [...]} as a `QStringList`.
fn variant_of(v: &Value) -> Variant {
    if let Value::Object(o) = v
        && o.keys().eq(["sl"])
    {
        return Variant::StringList(
            o.value("sl")
                .as_array()
                .map(|items| items.iter().map(Value::to_qstring).collect())
                .unwrap_or_default(),
        );
    }
    match v {
        Value::Null | Value::Undefined => Variant::Null,
        Value::Bool(x) => Variant::Bool(*x),
        Value::Integer(n) => Variant::Int(*n),
        Value::Double(x) => Variant::Double(*x),
        Value::String(s) => Variant::String(s.as_str().into()),
        Value::Array(items) => Variant::List(items.iter().map(variant_of).collect()),
        Value::Object(o) => Variant::Map(
            o.iter()
                .map(|(k, v)| (k.as_str().into(), variant_of(v)))
                .collect(),
        ),
    }
}

fn variant_text(v: &Variant) -> String {
    match v {
        Variant::String(s) => format!("s:{s}"),
        Variant::Bool(x) => format!("b:{}", b(*x)),
        Variant::Double(x) => format!("d:{}", d(*x)),
        Variant::Int(n) => format!("i:{n}"),
        Variant::StringList(l) => format!("l:{}", join(l, G)),
        Variant::List(items) => format!(
            "v:{}",
            join(&items.iter().map(variant_text).collect::<Vec<_>>(), G)
        ),
        _ => "?".into(),
    }
}

fn answer(mode: &str, input: &[u8]) -> String {
    let f: Vec<&[u8]> = input.split(|&c| c == 0x1f).collect();
    let raw = |i: usize| f.get(i).copied().unwrap_or_default();
    let at = |i: usize| text(raw(i));
    match mode {
        "config" => {
            let p = parse_vault_config(input);
            format!(
                "{}{R}{}{R}{}",
                parsed_text(&p),
                text(&serialize_vault_config(&p.config, &p.raw)),
                compact(&vault_config_to_json(&p.config))
            )
        }
        "reserialize" => {
            let a = parse_vault_config(raw(0));
            let other = parse_vault_config(raw(1));
            format!(
                "{}{R}{}",
                text(&serialize_vault_config(&a.config, &other.raw)),
                b(same_vault_config(&a.config, &other.config))
            )
        }
        "moment" => match qt_date_format_from_moment(&at(0)) {
            Some(qt) => format!("+{qt}"),
            None => "-".into(),
        },
        "usable" => b(is_usable_journal_format(&at(0))),
        "obsidian" => {
            let files = ObsidianVaultFiles {
                daily_notes: file_of(raw(0)),
                app: file_of(raw(1)),
                templates: file_of(raw(2)),
                core_plugins: file_of(raw(3)),
            };
            let a = adopt_obsidian_settings(&files, &list_of(raw(4)), &base_of(raw(5)));
            format!(
                "{}{R}{}{R}{}",
                config_text(&a.config),
                join(&a.adopted_keys, G),
                join(&a.warnings, G)
            )
        }
        "depends" => b(obsidian_adoption_depends_on(&at(0), &base_of(raw(1)))),
        "note" => format!(
            "{}{R}{}",
            b(settingsnote::is_settings_note(&at(0))),
            compact(&settingsnote::note_settings(&at(0)))
        ),
        "merged" => parsed_text(&settingsnote::merged_config(raw(0), &at(1))),
        "mergedover" => {
            let base = ParsedVaultConfig {
                config: base_of(raw(0)),
                ..Default::default()
            };
            parsed_text(&settingsnote::merged_over(&base, &at(1)))
        }
        "changed" => compact(&settingsnote::changed_settings(
            &parse_vault_config(raw(0)).config,
            &parse_vault_config(raw(1)).config,
        )),
        "migrate" => settingsnote::migrated_note(raw(0), &at(1), &at(2)),
        "with" => {
            let value = if raw(2).is_empty() {
                Value::Undefined
            } else {
                brulion_qtjson::parse(raw(2)).expect("json").at(0).clone()
            };
            settingsnote::with_setting(&at(0), &at(1), &value)
        }
        "dict" => {
            let t = at(0);
            format!(
                "{}{R}{}",
                join(&parse_dictionary(&t), G),
                serialize_dictionary(&t.split('\n').collect::<Vec<_>>())
            )
        }
        "apply" => {
            let mut c = parse_vault_config(raw(0)).config.flashcards;
            let mut values = VariantMap::new();
            if let Ok(Value::Object(o)) = brulion_qtjson::parse(raw(1)) {
                for (k, v) in o.iter() {
                    values.insert(k.as_str().into(), variant_of(v));
                }
            }
            let ok = apply_flashcards_config(&mut c, &values);
            let settings: Vec<String> = flashcards_settings(&c)
                .iter()
                .map(|(k, v)| format!("{k}={}", variant_text(v)))
                .collect();
            let tags: Vec<String> = at(2).split(G).map(str::to_string).collect();
            format!(
                "{}{R}{}{R}{}{R}{}",
                b(ok),
                flashcards_text(&c),
                join(&settings, G),
                join(&normalize_flashcard_tags(&tags), G)
            )
        }
        "paths" => {
            let (p, dir, other) = (at(0), at(1), at(2));
            let within = util::is_within(&p, &dir);
            join(
                &[
                    join(&util::ancestors(&p), G),
                    b(within),
                    b(util::is_strictly_within(&p, &dir)),
                    if within {
                        util::rebase(&p, &dir, &other)
                    } else {
                        "-".into()
                    },
                    util::insert_before_extension(&p, " 2", false),
                    util::insert_before_extension(&p, &other, true),
                    util::strip_trash_stamp(&p),
                    b(util::is_text_path(&p)),
                    b(util::is_tracked(&p)),
                    b(util::is_leftover_temp_name(&p)),
                    b(is_comment_path(&p)),
                    b(is_notebook_settings_file(&p)),
                ],
                F,
            )
        }
        "decode" => util::decode_utf8(input),
        _ => "?".into(),
    }
}

#[test]
fn every_input_as_the_cpp_module_answers_it() {
    let mut gz = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("qt_oracle.txt.gz")[..])
        .read_to_string(&mut gz)
        .expect("gzip");
    let dump = std::env::var("BRULION_VAULT_DUMP").ok();
    let mut failed: Vec<String> = Vec::new();
    let mut count = 0;
    for (i, line) in gz.lines().enumerate() {
        let mut parts = line.split('\t');
        let (mode, input, want) = (
            parts.next().expect("mode"),
            unhex(parts.next().expect("input")),
            parts.next().expect("hash"),
        );
        let got = answer(mode, &input);
        count += 1;
        if sha256_hex(got.as_bytes()) != want {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{i:05}.txt"), got.as_bytes()).expect("dump");
            }
            failed.push(format!("{i} {mode} {:?}", String::from_utf8_lossy(&input)));
        }
    }
    assert!(count > 18_000, "{count} inputs");
    assert!(
        failed.is_empty(),
        "{} of {count} differ:\n{}",
        failed.len(),
        failed
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
