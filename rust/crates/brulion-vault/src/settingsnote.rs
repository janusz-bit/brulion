//! The notebook's settings in a note (`settingsnote.h`, docs/NOTEBOOK-SETTINGS.md "The settings
//! note"): the page `Notebook settings.md` / `Ustawienia notatnika.md` whose frontmatter says
//! `brulion: settings` and holds config.json's keys as YAML. Pure: texts in, texts and settings
//! out.
//!
//! # Where it matches Qt on purpose
//!
//! The note's YAML is `brulion-markdown`'s frontmatter (the C++'s `parseFrontmatter`,
//! `setFrontmatterValue`, `removeFrontmatterValue`); its values become JSON as
//! `QJsonValue::fromVariant()` makes them (a whole `qlonglong` an integer, a double through
//! `QJsonValue(double)`, a non-finite one null) and JSON values YAML as `QJsonValue::toVariant()`
//! does; values compare with `QJsonValue`'s `==` ([`value_eq`]). Checked against the C++ module
//! (`tests/qt_oracle.txt.gz`: notes, merges, migrations, single-key edits).
//!
//! # Differences
//!
//! None known.

use brulion_markdown::frontmatter::{
    parse_frontmatter, remove_frontmatter_value, set_frontmatter_value,
};
use brulion_markdown::value::Value as Variant;
use brulion_qtjson::{JsonFormat, Object, Value, qt_double, to_json, value_eq};

use crate::config::{ParsedVaultConfig, VaultConfig, parse_vault_config, vault_config_to_json};

const MARK_KEY: &str = "brulion";

/// The note's names at the notebook's root, in the order they are looked for.
pub fn note_names() -> [&'static str; 2] {
    ["Notebook settings.md", "Ustawienia notatnika.md"]
}

/// The name a new note gets in a notebook of `language` ("pl": Polish, else English).
pub fn note_name(language: &str) -> &'static str {
    if language == "pl" {
        "Ustawienia notatnika.md"
    } else {
        "Notebook settings.md"
    }
}

fn new_note_text(language: &str) -> &'static str {
    if language == "pl" {
        "---\nbrulion: settings\n---\n# Ustawienia notatnika\n\nUstawienia, które dzielą wszystkie \
         urządzenia tego notatnika (docs: Ustawienia notatnika). Zmieniaj je tutaj albo w Ustawieniach \
         → Notatnik.\n"
    } else {
        "---\nbrulion: settings\n---\n# Notebook settings\n\nThe settings every device of this notebook \
         shares. Change them here or in Settings → Notebook.\n"
    }
}

/// The frontmatter of `content` says `brulion: settings`.
pub fn is_settings_note(content: &str) -> bool {
    let data = parse_frontmatter(content).data;
    let mark = data
        .get(MARK_KEY)
        .map(Variant::to_qstring)
        .unwrap_or_default();
    brulion_qt::eq_ignoring_case(mark.trim(), "settings")
}

/// `QJsonValue::fromVariant()` of a frontmatter value.
fn json_of_variant(v: &Variant) -> Value {
    match v {
        Variant::Null => Value::Null,
        Variant::Bool(b) => Value::Bool(*b),
        Variant::Int(n) => Value::Integer(*n),
        Variant::Double(d) if d.is_finite() => qt_double(*d),
        Variant::Double(_) => Value::Null,
        Variant::String(s) => Value::from(s.as_str()),
        Variant::StringList(l) => Value::Array(l.iter().map(|s| Value::from(s.as_str())).collect()),
        Variant::List(items) => Value::Array(items.iter().map(json_of_variant).collect()),
        Variant::Map(m) => {
            let mut o = Object::new();
            for (k, v) in m {
                o.insert(k.as_str(), json_of_variant(v));
            }
            Value::Object(o)
        }
        Variant::Date(_) | Variant::DateTime(_) => {
            let s = v.to_qstring();
            if s.is_empty() {
                Value::Null
            } else {
                Value::from(s)
            }
        }
    }
}

/// `QJsonValue::toVariant()`.
fn variant_of_json(v: &Value) -> Variant {
    match v {
        Value::Null | Value::Undefined => Variant::Null,
        Value::Bool(b) => Variant::Bool(*b),
        Value::Integer(n) => Variant::Int(*n),
        Value::Double(d) => Variant::Double(*d),
        Value::String(s) => Variant::String(s.as_str().to_string()),
        Value::Array(items) => Variant::List(items.iter().map(variant_of_json).collect()),
        Value::Object(o) => Variant::Map(
            o.iter()
                .map(|(k, v)| (k.as_str().to_string(), variant_of_json(v)))
                .collect(),
        ),
    }
}

/// The settings `content`'s frontmatter holds (every key but `brulion`), as JSON.
pub fn note_settings(content: &str) -> Object {
    let mut data = parse_frontmatter(content).data;
    data.remove(MARK_KEY);
    let mut o = Object::new();
    for (k, v) in &data {
        o.insert(k.as_str(), json_of_variant(v));
    }
    o
}

fn json_bytes(o: &Object) -> Vec<u8> {
    to_json(&Value::Object(o.clone()), JsonFormat::Compact).into_bytes()
}

/// config.json's settings (`config_json`, "" none) with the note's (`note_content`, "" none) over
/// them, key by key. A key of the note whose value is not valid keeps config.json's value (or the
/// default) and is warned about ("Notebook settings: …").
pub fn merged_config(config_json: &[u8], note_content: &str) -> ParsedVaultConfig {
    merged_over(&parse_vault_config(config_json), note_content)
}

/// The keys whose values differ between `before` and `after` (vault_config_to_json()'s), with
/// `after`'s values: what a save changes in the note.
pub fn changed_settings(before: &VaultConfig, after: &VaultConfig) -> Object {
    let a = vault_config_to_json(before);
    let b = vault_config_to_json(after);
    let mut out = Object::new();
    for (key, value) in b.iter() {
        if !value_eq(a.value(key.as_str()), value) {
            out.insert(key.clone(), value.clone());
        }
    }
    out
}

/// [`merged_config`] over settings read already (config.json's, or those taken from Obsidian).
pub fn merged_over(base: &ParsedVaultConfig, note_content: &str) -> ParsedVaultConfig {
    if !is_settings_note(note_content) {
        return base.clone();
    }
    let mut combined = base.raw.clone();
    if combined.is_empty() {
        let known = vault_config_to_json(&base.config);
        let defaults = vault_config_to_json(&VaultConfig::default());
        for (key, value) in known.iter() {
            if !value_eq(defaults.value(key.as_str()), value) {
                combined.insert(key.clone(), value.clone());
            }
        }
    }
    let mut warnings = base.warnings.clone();
    let mut seen = parse_vault_config(&json_bytes(&combined)).warnings;
    let note = note_settings(note_content);
    for (key, value) in note.iter() {
        let mut candidate = combined.clone();
        candidate.insert(key.clone(), value.clone());
        let now = parse_vault_config(&json_bytes(&candidate)).warnings;
        // (An invalid value: config.json's — or the default — kept, never a reset by a typo.)
        if now.len() > seen.len() {
            for w in &now {
                if !seen.contains(w) {
                    warnings.push(format!("Notebook settings: {w}"));
                }
            }
            continue;
        }
        combined = candidate;
        seen = now;
    }
    let mut out = parse_vault_config(&json_bytes(&combined));
    out.warnings = warnings;
    out
}

/// The note after a migration from config.json: `note` ("" none yet) with every key config.json
/// has that differs from the defaults and the note lacks; a new note gets `brulion: settings`, a
/// heading and a paragraph in `language`. Running it on its own result changes nothing.
pub fn migrated_note(config_json: &[u8], note: &str, language: &str) -> String {
    let parsed = parse_vault_config(config_json);
    let defaults = vault_config_to_json(&VaultConfig::default());
    let mut out = if note.is_empty() {
        new_note_text(language).to_string()
    } else {
        note.to_string()
    };
    if !is_settings_note(&out) {
        out = with_setting(&out, MARK_KEY, &Value::from("settings"));
    }
    let has = note_settings(&out);
    for (key, value) in parsed.raw.iter() {
        let key = key.as_str();
        if key == "version" || has.contains_key(key) || value_eq(defaults.value(key), value) {
            continue;
        }
        out = with_setting(&out, key, value);
    }
    out
}

/// `note` with `key` set to `value` in its frontmatter (other lines kept byte for byte; an object
/// or a list as YAML); [`Value::Undefined`] takes the key out.
pub fn with_setting(note: &str, key: &str, value: &Value) -> String {
    if value.is_undefined() {
        return remove_frontmatter_value(note, key);
    }
    set_frontmatter_value(note, key, &variant_of_json(value))
}
