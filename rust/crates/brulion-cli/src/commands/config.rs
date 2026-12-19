//! Offline notebook settings (`.brulion/config.json`) commands:
//! - `config get [<key>]`
//! - `config set <key> <value>`
//! - Shared extension / WASM enablement toggle persistence in `.brulion/config.json`.

use std::collections::BTreeSet;

use brulion_markdown::types::NoteMode;
use brulion_markdown::value::Value as Variant;
use brulion_periodic::{Period, is_usable_format as is_usable_period_format};
use brulion_qtjson::{JsonFormat, Object, Value, parse as parse_json, to_json};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::config::{
    VAULT_CONFIG_PATH, VaultConfig, apply_flashcards_config, is_usable_journal_format,
    parse_vault_config, serialize_vault_config, vault_config_to_json,
};
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::Time;

use crate::context::Call;
use crate::notes::trimmed;
use crate::output::unified_diff;
use crate::types::{CommandResult, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_USAGE};

/// JSON array key in `.brulion/config.json` listing explicitly enabled extension / plugin IDs.
pub(crate) const ENABLED_EXTENSIONS_KEY: &str = "enabledExtensions";

/// JSON array key in `.brulion/config.json` listing explicitly disabled extension / plugin IDs.
pub(crate) const DISABLED_EXTENSIONS_KEY: &str = "disabledExtensions";

/// All supported top-level `VaultConfig` setting keys for `config set`.
const KNOWN_TOP_KEYS: &[&str] = &[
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
    "weeklyTemplate",
    "monthlyFolder",
    "monthlyFileFormat",
    "monthlyTemplate",
    "themePage",
];

const KNOWN_FLASHCARD_KEYS: &[&str] = &[
    "tags",
    "reviewTags",
    "tagsToIgnore",
    "noteTagsToIgnore",
    "singleLineSeparator",
    "singleLineReversedSeparator",
    "multilineSeparator",
    "multilineReversedSeparator",
    "multilineEndMarker",
    "clozeHighlights",
    "clozeBold",
    "clozeCurly",
    "foldersAsDecks",
    "loadBalance",
    "clozesAsInputs",
    "openRandomNote",
    "baseEase",
    "easyBonus",
    "lapsesIntervalChange",
    "maxNoteInterval",
    "foldersToIgnore",
    "clozePatterns",
    "fsrsWeights",
];

const FLASHCARD_BOOL_KEYS: &[&str] = &[
    "clozeHighlights",
    "clozeBold",
    "clozeCurly",
    "foldersAsDecks",
    "loadBalance",
    "clozesAsInputs",
    "openRandomNote",
];

const FLASHCARD_NUMBER_KEYS: &[&str] = &[
    "baseEase",
    "easyBonus",
    "lapsesIntervalChange",
    "maxNoteInterval",
];

fn all_valid_keys_value() -> Value {
    let mut keys: Vec<Value> = KNOWN_TOP_KEYS.iter().map(|k| Value::from(*k)).collect();
    for k in KNOWN_FLASHCARD_KEYS {
        keys.push(Value::from(format!("flashcards.{k}")));
    }
    Value::Array(keys)
}

fn validate_safe_vault_path(raw: &str, allow_empty: bool) -> Result<String, String> {
    let clean = trimmed(raw);
    if clean.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err(tr!("brulion::cli", "Path cannot be empty"))
        };
    }
    if clean.contains('\0')
        || clean.chars().any(char::is_control)
        || clean.starts_with('/')
        || clean.starts_with('\\')
        || clean.contains('\\')
        || clean.as_bytes().get(1) == Some(&b':')
        || clean.split('/').any(|seg| seg == "..")
    {
        return Err(tr!(
            "brulion::cli",
            "Path must stay inside the notebook: %1",
            clean
        ));
    }
    let norm = paths::normalize(clean);
    if !norm.is_empty() && paths::is_ignored(&norm) {
        return Err(tr!(
            "brulion::cli",
            "Path cannot point into a hidden/system folder: %1",
            norm
        ));
    }
    Ok(norm)
}

fn parse_time_hhmm(raw: &str) -> Option<Time> {
    let text = trimmed(raw);
    let (h, m) = text.split_once(':')?;
    if h.is_empty()
        || h.len() > 2
        || m.len() != 2
        || !h.bytes().all(|b| b.is_ascii_digit())
        || !m.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

/// Parses `weekStartsOn` as integer 0..=7 (0/7 = Sunday, 1 = Monday..6 = Saturday) or an
/// English/Polish/German day name, returning `VaultConfig::week_starts_on` (1 = Mon .. 7 = Sun).
fn parse_week_starts_on(raw: &str) -> Option<u8> {
    let lower = to_lower(trimmed(raw));
    match lower.as_str() {
        "1" | "monday" | "mon" | "poniedziałek" | "poniedzialek" | "montag" => Some(1),
        "2" | "tuesday" | "tue" | "wtorek" | "dienstag" => Some(2),
        "3" | "wednesday" | "wed" | "środa" | "sroda" | "mittwoch" => Some(3),
        "4" | "thursday" | "thu" | "czwartek" | "donnerstag" => Some(4),
        "5" | "friday" | "fri" | "piątek" | "piatek" | "freitag" => Some(5),
        "6" | "saturday" | "sat" | "sobota" | "samstag" => Some(6),
        "0" | "7" | "sunday" | "sun" | "niedziela" | "sonntag" => Some(7),
        _ => None,
    }
}

fn parse_note_mode_strict(raw: &str) -> Option<NoteMode> {
    match to_lower(trimmed(raw)).as_str() {
        "outline" => Some(NoteMode::Outline),
        "document" => Some(NoteMode::Document),
        _ => None,
    }
}

fn parse_bool_strict(raw: &str) -> Option<bool> {
    match to_lower(trimmed(raw)).as_str() {
        "true" | "1" | "yes" | "on" | "tak" | "ja" => Some(true),
        "false" | "0" | "no" | "off" | "nie" | "nein" => Some(false),
        _ => None,
    }
}

fn effective_config_object(vault: &Vault) -> Object {
    let bytes = vault.config_json();
    match parse_json(&bytes) {
        Ok(Value::Object(obj)) => obj,
        _ => vault_config_to_json(vault.config()),
    }
}

fn read_config_value(obj: &Object, config: &VaultConfig, key: &str) -> Option<Value> {
    if let Some(subkey) = key.strip_prefix("flashcards.") {
        if !KNOWN_FLASHCARD_KEYS.contains(&subkey) {
            return None;
        }
        if let Some(fc_obj) = obj.get("flashcards").and_then(Value::as_object)
            && let Some(val) = fc_obj.get(subkey)
        {
            return Some(val.clone());
        }
        // Return the effective default when omitted from the sparse `flashcards` JSON object.
        let fc = &config.flashcards;
        return Some(match subkey {
            "tags" => string_array(&fc.tags),
            "reviewTags" => string_array(&fc.review_tags),
            "tagsToIgnore" => string_array(&fc.tags_to_ignore),
            "noteTagsToIgnore" => string_array(&fc.note_tags_to_ignore),
            "singleLineSeparator" => Value::from(fc.single_line_separator.as_str()),
            "singleLineReversedSeparator" => {
                Value::from(fc.single_line_reversed_separator.as_str())
            }
            "multilineSeparator" => Value::from(fc.multiline_separator.as_str()),
            "multilineReversedSeparator" => Value::from(fc.multiline_reversed_separator.as_str()),
            "multilineEndMarker" => Value::from(fc.multiline_end_marker.as_str()),
            "clozeHighlights" => Value::Bool(fc.cloze_highlights),
            "clozeBold" => Value::Bool(fc.cloze_bold),
            "clozeCurly" => Value::Bool(fc.cloze_curly),
            "foldersAsDecks" => Value::Bool(fc.folders_as_decks),
            "loadBalance" => Value::Bool(fc.load_balance),
            "clozesAsInputs" => Value::Bool(fc.clozes_as_inputs),
            "openRandomNote" => Value::Bool(fc.open_random_note),
            "baseEase" => Value::Integer(i64::from(fc.base_ease)),
            "easyBonus" => Value::Double(fc.easy_bonus),
            "lapsesIntervalChange" => Value::Double(fc.lapses_interval_change),
            "maxNoteInterval" => Value::Integer(i64::from(fc.max_note_interval)),
            "foldersToIgnore" => string_array(&fc.folders_to_ignore),
            "clozePatterns" => string_array(&fc.cloze_patterns),
            "fsrsWeights" => {
                Value::Array(fc.fsrs_weights.iter().map(|&w| Value::Double(w)).collect())
            }
            _ => return None,
        });
    }

    if let Some(val) = obj.get(key) {
        return Some(val.clone());
    }
    match key {
        "themePage" => Some(Value::from(config.theme_page.as_str())),
        "flashcards" => Some(Value::Object(Object::new())),
        ENABLED_EXTENSIONS_KEY | DISABLED_EXTENSIONS_KEY => Some(Value::Array(Vec::new())),
        _ => None,
    }
}

fn string_array(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| Value::from(s.as_str())).collect())
}

fn format_value_text(val: &Value) -> String {
    match val {
        Value::String(s) => s.as_str().to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Integer(n) => n.to_string(),
        Value::Double(d) => d.to_string(),
        Value::Null | Value::Undefined => String::new(),
        other => to_json(other, JsonFormat::Compact),
    }
}

/// `config get [<key>]`.
pub(super) fn config_get(call: &mut Call<'_>) -> CommandResult {
    let key = trimmed(&call.str("key")).to_owned();
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let obj = effective_config_object(vault);

    if key.is_empty() {
        let mut res = Object::new();
        res.insert("path", VAULT_CONFIG_PATH);
        if !vault.settings_note().is_empty() {
            res.insert("settingsNote", vault.settings_note());
        }
        res.insert("config", obj.clone());
        res.insert("warnings", string_array(vault.config_warnings()));
        res.insert(
            "adoptedFromObsidian",
            string_array(vault.config_adopted_from_obsidian()),
        );
        let text = to_json(&Value::Object(obj), JsonFormat::Indented);
        return call.ok(res, &text);
    }

    let Some(val) = read_config_value(&obj, vault.config(), &key) else {
        let mut details = Object::new();
        details.insert("key", key.as_str());
        details.insert("keys", all_valid_keys_value());
        return call.fail(
            EXIT_NOT_FOUND,
            "unknown_config_key",
            &tr!("brulion::cli", "Unknown config key: %1", key),
            details,
        );
    };

    let text = format!("{}\n", format_value_text(&val));
    let mut res = Object::new();
    res.insert("path", VAULT_CONFIG_PATH);
    res.insert("key", key.as_str());
    res.insert("value", val);
    call.ok(res, &text)
}

/// Applies one validated `(key, value)` assignment to `cfg`.
fn apply_config_key(
    cfg: &mut VaultConfig,
    key: &str,
    raw_value: &str,
) -> Result<(), (&'static str, String)> {
    if let Some(subkey) = key.strip_prefix("flashcards.") {
        if !KNOWN_FLASHCARD_KEYS.contains(&subkey) {
            return Err((
                "unknown_config_key",
                tr!("brulion::cli", "Unknown config key: %1", key),
            ));
        }
        let variant = if FLASHCARD_BOOL_KEYS.contains(&subkey) {
            let Some(b) = parse_bool_strict(raw_value) else {
                return Err((
                    "invalid_value",
                    tr!("brulion::cli", "%1 expects true or false", key),
                ));
            };
            Variant::Bool(b)
        } else if FLASHCARD_NUMBER_KEYS.contains(&subkey) {
            let Some(n) = brulion_qt::to_double(&trimmed(raw_value).replace(',', "."))
                .filter(|v| v.is_finite())
            else {
                return Err((
                    "invalid_value",
                    tr!("brulion::cli", "%1 expects a valid number", key),
                ));
            };
            Variant::Double(n)
        } else {
            Variant::String(raw_value.to_owned())
        };
        let mut map = brulion_vault::config::VariantMap::new();
        map.insert(subkey.to_owned(), variant);
        if !apply_flashcards_config(&mut cfg.flashcards, &map) {
            return Err((
                "invalid_value",
                tr!("brulion::cli", "Invalid value for %1: %2", key, raw_value),
            ));
        }
        return Ok(());
    }

    match key {
        "journalsFolder" => {
            cfg.journals_folder =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "newPagesFolder" => {
            cfg.new_pages_folder =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "attachmentsFolder" => {
            cfg.attachments_folder =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "templatesFolder" => {
            cfg.templates_folder =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "journalTemplate" => {
            cfg.journal_template =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "weeklyFolder" => {
            cfg.weekly_folder =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "weeklyTemplate" => {
            cfg.weekly_template =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "monthlyFolder" => {
            cfg.monthly_folder =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "monthlyTemplate" => {
            cfg.monthly_template =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
        }
        "themePage" => {
            let norm =
                validate_safe_vault_path(raw_value, true).map_err(|m| ("invalid_value", m))?;
            if !norm.is_empty() && !paths::is_markdown(&norm) {
                return Err((
                    "invalid_value",
                    tr!(
                        "brulion::cli",
                        "themePage must be a Markdown (.md) note path or empty"
                    ),
                ));
            }
            cfg.theme_page = norm;
        }
        "journalFileFormat" => {
            let fmt = trimmed(raw_value);
            if !is_usable_journal_format(fmt) {
                return Err((
                    "invalid_value",
                    tr!(
                        "brulion::cli",
                        "journalFileFormat must distinguish days, months, and years (e.g. yyyy-MM-dd)"
                    ),
                ));
            }
            cfg.journal_file_format = fmt.to_owned();
        }
        "weeklyFileFormat" => {
            let fmt = trimmed(raw_value);
            if !is_usable_period_format(Period::Week, fmt) {
                return Err((
                    "invalid_value",
                    tr!(
                        "brulion::cli",
                        "weeklyFileFormat must distinguish ISO weeks and years (e.g. yyyy-'W'ww)"
                    ),
                ));
            }
            cfg.weekly_file_format = fmt.to_owned();
        }
        "monthlyFileFormat" => {
            let fmt = trimmed(raw_value);
            if !is_usable_period_format(Period::Month, fmt) {
                return Err((
                    "invalid_value",
                    tr!(
                        "brulion::cli",
                        "monthlyFileFormat must distinguish months and years (e.g. yyyy-MM)"
                    ),
                ));
            }
            cfg.monthly_file_format = fmt.to_owned();
        }
        "defaultReminderTime" => {
            let Some(t) = parse_time_hhmm(raw_value) else {
                return Err((
                    "invalid_value",
                    tr!(
                        "brulion::cli",
                        "defaultReminderTime must be HH:mm (e.g. 09:00)"
                    ),
                ));
            };
            cfg.default_reminder_time = t;
        }
        "weekStartsOn" => {
            let Some(day) = parse_week_starts_on(raw_value) else {
                return Err((
                    "invalid_value",
                    tr!(
                        "brulion::cli",
                        "weekStartsOn must be 0..7 or a weekday name (monday..sunday)"
                    ),
                ));
            };
            cfg.week_starts_on = day;
        }
        "journalMode" => {
            let Some(mode) = parse_note_mode_strict(raw_value) else {
                return Err((
                    "invalid_value",
                    tr!("brulion::cli", "journalMode must be outline or document"),
                ));
            };
            cfg.journal_mode = mode;
        }
        "pageMode" => {
            let Some(mode) = parse_note_mode_strict(raw_value) else {
                return Err((
                    "invalid_value",
                    tr!("brulion::cli", "pageMode must be outline or document"),
                ));
            };
            cfg.page_mode = mode;
        }
        _ => {
            return Err((
                "unknown_config_key",
                tr!("brulion::cli", "Unknown config key: %1", key),
            ));
        }
    }
    Ok(())
}

/// `config set <key> <value>`.
pub(super) fn config_set(call: &mut Call<'_>) -> CommandResult {
    let key = trimmed(&call.str("key")).to_owned();
    let value = call.str("value");
    if key.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "key_required",
            &tr!("brulion::cli", "Specify a setting key"),
            Object::new(),
        );
    }

    let dry = call.dry_run();
    let want_diff = call.ctx.globals.diff;

    let (previous_val, before_text, next_cfg, after_text, new_val) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        let before_bytes = vault.config_json();
        let before_text = String::from_utf8_lossy(&before_bytes).into_owned();
        let raw_obj = match parse_json(&before_bytes) {
            Ok(Value::Object(o)) => o,
            _ => Object::new(),
        };
        let previous = read_config_value(&raw_obj, vault.config(), &key).unwrap_or(Value::Null);
        let mut next = vault.config().clone();
        if let Err((code, msg)) = apply_config_key(&mut next, &key, &value) {
            let mut details = Object::new();
            details.insert("key", key.as_str());
            if code == "unknown_config_key" {
                details.insert("keys", all_valid_keys_value());
            }
            return call.fail(EXIT_USAGE, code, &msg, details);
        }
        let after_bytes = serialize_vault_config(&next, &raw_obj);
        let after_text = String::from_utf8_lossy(&after_bytes).into_owned();
        let after_obj = match parse_json(&after_bytes) {
            Ok(Value::Object(o)) => o,
            _ => vault_config_to_json(&next),
        };
        let new_val = read_config_value(&after_obj, &next, &key).unwrap_or(Value::Null);
        (previous, before_text, next, after_text, new_val)
    };

    let changed = before_text != after_text;
    let diff = unified_diff(&before_text, &after_text, VAULT_CONFIG_PATH, "");

    if dry {
        let mut res = Object::new();
        res.insert("path", VAULT_CONFIG_PATH);
        res.insert("key", key.as_str());
        res.insert("previous", previous_val);
        res.insert("value", new_val.clone());
        res.insert("changed", changed);
        res.insert("dryRun", true);
        res.insert("diff", diff.as_str());
        return call.ok(res, &format!("{key} = {}\n", format_value_text(&new_val)));
    }

    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    if !vault.save_config(&next_cfg) {
        let err = vault.error_string().to_owned();
        let msg = if err.is_empty() {
            tr!("brulion::cli", "Could not save .brulion/config.json")
        } else {
            err
        };
        return call.fail(EXIT_INTERNAL, "write_failed", &msg, Object::new());
    }

    let mut res = Object::new();
    res.insert("path", VAULT_CONFIG_PATH);
    res.insert("key", key.as_str());
    res.insert("previous", previous_val);
    res.insert("value", new_val.clone());
    res.insert("changed", changed);
    if want_diff {
        res.insert("diff", diff.as_str());
    }
    call.ok(res, &format!("{key} = {}\n", format_value_text(&new_val)))
}

// ---- Shared Extension / WASM Toggle Persistence in `.brulion/config.json` -----------------------

/// Canonicalizes well-known built-in extension/WASM plugin aliases onto their Rust IDs.
pub(crate) fn canonical_builtin_alias(raw: &str) -> &str {
    match to_lower(trimmed(raw)).as_str() {
        "ext-gym" | "gym" | "silownia" | "siłownia" => "silownia",
        "ext-habits" | "habits" | "nawyki" => "nawyki",
        "ext-flashcards" | "flashcards" | "fiszki" => "fiszki",
        "ext-assistant" | "assistant" | "asystent" => "asystent",
        _ => raw.trim(),
    }
}

fn read_id_set(obj: &Object, key: &str) -> BTreeSet<String> {
    obj.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Reads `(enabledExtensions, disabledExtensions)` from the vault's `.brulion/config.json`.
pub(crate) fn read_extension_toggles(vault: &Vault) -> (BTreeSet<String>, BTreeSet<String>) {
    let obj = effective_config_object(vault);
    (
        read_id_set(&obj, ENABLED_EXTENSIONS_KEY),
        read_id_set(&obj, DISABLED_EXTENSIONS_KEY),
    )
}

/// Updates `enabledExtensions` and `disabledExtensions` in `.brulion/config.json` for `id`,
/// honoring `--dry-run`, `--diff`, and `call.lock()`.
pub(crate) fn apply_extension_toggle(
    call: &mut Call<'_>,
    id: &str,
    enable: bool,
    builtin: bool,
) -> CommandResult {
    let dry = call.dry_run();
    let want_diff = call.ctx.globals.diff;

    let (before_text, after_text, enabled_list, disabled_list) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        let disk_bytes = vault
            .read_binary(VAULT_CONFIG_PATH)
            .unwrap_or_else(|| vault.config_json());
        let parsed = parse_vault_config(&disk_bytes);
        let before_bytes = serialize_vault_config(vault.config(), &parsed.raw);
        let before_text = String::from_utf8_lossy(&before_bytes).into_owned();

        let mut raw = parsed.raw;
        let mut enabled_set = read_id_set(&raw, ENABLED_EXTENSIONS_KEY);
        let mut disabled_set = read_id_set(&raw, DISABLED_EXTENSIONS_KEY);

        if enable {
            disabled_set.remove(id);
            enabled_set.insert(id.to_owned());
        } else {
            enabled_set.remove(id);
            disabled_set.insert(id.to_owned());
        }

        let enabled_vec: Vec<String> = enabled_set.into_iter().collect();
        let disabled_vec: Vec<String> = disabled_set.into_iter().collect();

        if enabled_vec.is_empty() {
            raw.remove(ENABLED_EXTENSIONS_KEY);
        } else {
            raw.insert(ENABLED_EXTENSIONS_KEY, string_array(&enabled_vec));
        }
        if disabled_vec.is_empty() {
            raw.remove(DISABLED_EXTENSIONS_KEY);
        } else {
            raw.insert(DISABLED_EXTENSIONS_KEY, string_array(&disabled_vec));
        }

        let after_bytes = serialize_vault_config(vault.config(), &raw);
        let after_text = String::from_utf8_lossy(&after_bytes).into_owned();
        (before_text, after_text, enabled_vec, disabled_vec)
    };

    let changed = before_text != after_text;
    let diff = unified_diff(&before_text, &after_text, VAULT_CONFIG_PATH, "");
    let state_word = if enable { "enabled" } else { "disabled" };

    if dry {
        let mut res = Object::new();
        res.insert("id", id);
        res.insert("builtin", builtin);
        res.insert("enabled", enable);
        res.insert("path", VAULT_CONFIG_PATH);
        res.insert("changed", changed);
        res.insert("dryRun", true);
        res.insert("diff", diff.as_str());
        res.insert(ENABLED_EXTENSIONS_KEY, string_array(&enabled_list));
        res.insert(DISABLED_EXTENSIONS_KEY, string_array(&disabled_list));
        return call.ok(res, &format!("{id}: {state_word} (dry-run)\n"));
    }

    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    if !vault.write_text(VAULT_CONFIG_PATH, &after_text, ChangeSource::User) {
        let err = vault.error_string().to_owned();
        let msg = if err.is_empty() {
            tr!("brulion::cli", "Could not write .brulion/config.json")
        } else {
            err
        };
        return call.fail(EXIT_INTERNAL, "write_failed", &msg, Object::new());
    }

    let mut res = Object::new();
    res.insert("id", id);
    res.insert("builtin", builtin);
    res.insert("enabled", enable);
    res.insert("path", VAULT_CONFIG_PATH);
    res.insert("changed", changed);
    res.insert(ENABLED_EXTENSIONS_KEY, string_array(&enabled_list));
    res.insert(DISABLED_EXTENSIONS_KEY, string_array(&disabled_list));
    if want_diff {
        res.insert("diff", diff.as_str());
    }
    call.ok(res, &format!("{id}: {state_word}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_paths_times_weekdays_and_modes() {
        assert!(validate_safe_vault_path("../outside", true).is_err());
        assert!(validate_safe_vault_path("/abs/path", true).is_err());
        assert!(validate_safe_vault_path(".brulion/secret", true).is_err());
        assert_eq!(
            validate_safe_vault_path("Dziennik żółwia", true).unwrap(),
            "Dziennik żółwia"
        );
        assert_eq!(parse_week_starts_on("niedziela"), Some(7));
        assert_eq!(parse_week_starts_on("0"), Some(7));
        assert_eq!(parse_week_starts_on("poniedziałek"), Some(1));
        assert_eq!(parse_week_starts_on("Montag"), Some(1));
        assert_eq!(parse_week_starts_on("9"), None);
        assert_eq!(parse_time_hhmm("08:30"), Some(Time::constant(8, 30, 0, 0)));
        assert_eq!(parse_time_hhmm("25:00"), None);
        assert_eq!(parse_note_mode_strict("OUTLINE"), Some(NoteMode::Outline));
        assert_eq!(parse_note_mode_strict("invalid"), None);
    }

    #[test]
    fn canonicalizes_builtin_aliases() {
        assert_eq!(canonical_builtin_alias("flashcards"), "fiszki");
        assert_eq!(canonical_builtin_alias("Siłownia"), "silownia");
        assert_eq!(canonical_builtin_alias("habits"), "nawyki");
        assert_eq!(canonical_builtin_alias("ext-assistant"), "asystent");
    }
}
