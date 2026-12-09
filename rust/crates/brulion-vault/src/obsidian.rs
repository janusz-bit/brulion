//! An Obsidian vault's settings as Brulion's defaults (`obsidiansettings.h`, docs/IMPORT.md
//! "Obsidian folder without importing").
//!
//! A notebook opened in an Obsidian vault without `.brulion/config.json` takes the journal folder,
//! file name format and template from `.obsidian/daily-notes.json`, the templates folder from
//! `.obsidian/templates.json` and the attachments folder from `.obsidian/app.json` — in memory
//! (the vault never writes them). Pure: the vault reads the files and passes their bytes.
//!
//! Rules
//! * daily-notes.json {"folder", "format", "template"}: the folder normalised ("" and "/" = the top
//!   of the notebook); the format converted from moment.js (empty = "YYYY-MM-DD"; a format with a
//!   token Qt lacks is not used, with a warning); the template normalised with ".md" appended
//!   (empty = no template, unless Brulion's own template file is there).
//! * No daily-notes.json: Obsidian's defaults are taken only when the daily notes core plugin is
//!   not switched off and the top of the notebook holds a "yyyy-MM-dd.md" file.
//! * app.json "attachmentFolderPath": missing, "" or "/" = the top of the notebook; "./…" (next to
//!   the note) has no Brulion equivalent: the default stays, with a warning.
//! * templates.json "folder": the templates folder.
//! * Guards: nothing journal-related is taken while the default journals folder holds a Markdown
//!   file, the attachments folder while the default one holds a file, the templates folder while
//!   the default one holds a file — not counting Obsidian's own folder for that setting.
//! * Invalid JSON, a non-object or a value of the wrong type: a warning, that value skipped.
//!
//! # Where it matches Qt on purpose
//!
//! * The moment.js format is walked by UTF-16 unit: a letter beyond the BMP is two surrogates to
//!   `QChar::isLetter()`, so no letter — copied, not refused. Folders match in any letter case
//!   through `QString::startsWith(…, Qt::CaseInsensitive)` (`brulion-qt`); PCRE2's `$` of the day
//!   at the top of the notebook (`^\d{4}-\d{2}-\d{2}\.md$`) also matches before a final "\n".
//! * Checked against the C++ module with config.json's (`tests/qt_oracle.txt.gz`).
//!
//! # Differences
//!
//! * A `\` escape of a character beyond the BMP takes the whole character as the literal; the C++
//!   takes one UTF-16 unit (half of it) and copies the other half as a lone surrogate — a broken
//!   format either way (`tests/obsidian.rs` pins the Rust one; the oracle's corpus leaves it out).

use brulion_qtjson::{Object, Value};
use brulion_util::paths;

use crate::config::{VaultConfig, compact_json, is_usable_journal_format};

/// ".obsidian/daily-notes.json"
pub const OBSIDIAN_DAILY_NOTES_PATH: &str = ".obsidian/daily-notes.json";
/// ".obsidian/app.json"
pub const OBSIDIAN_APP_PATH: &str = ".obsidian/app.json";
/// ".obsidian/templates.json"
pub const OBSIDIAN_TEMPLATES_PATH: &str = ".obsidian/templates.json";
/// ".obsidian/core-plugins.json"
pub const OBSIDIAN_CORE_PLUGINS_PATH: &str = ".obsidian/core-plugins.json";

/// The raw bytes of Obsidian's settings files; `None` = the file is absent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ObsidianVaultFiles {
    pub daily_notes: Option<Vec<u8>>,
    pub app: Option<Vec<u8>>,
    pub templates: Option<Vec<u8>>,
    pub core_plugins: Option<Vec<u8>>,
}

/// What [`adopt_obsidian_settings`] took.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ObsidianAdoption {
    /// The base with the adopted fields replaced.
    pub config: VaultConfig,
    /// config.json keys whose value was taken from Obsidian and differs from the base, in the
    /// order of the settings page.
    pub adopted_keys: Vec<String>,
    /// English.
    pub warnings: Vec<String>,
}

/// A moment.js date format converted to a Qt QDate format.
struct QtDateFormat {
    format: String,
    /// It writes month or day names.
    names: bool,
}

fn qt_literal(text: &str) -> String {
    if text.is_empty() {
        String::new()
    } else {
        format!("'{text}'")
    }
}

/// `QChar::isLetter()` of one UTF-16 unit: a character beyond the BMP is two surrogates, neither
/// a letter.
fn is_qchar_letter(c: char) -> bool {
    (c as u32) <= 0xffff && brulion_util::unicode::is_letter(c)
}

fn convert_moment(moment: &str) -> Option<QtDateFormat> {
    // Qt writes a "'" (as "''") but does not read such file names back as dates.
    if moment.is_empty() || moment.contains('\'') {
        return None;
    }
    let chars: Vec<char> = moment.chars().collect();
    let mut out = QtDateFormat {
        format: String::new(),
        names: false,
    };
    // Adjacent literals ([a][b], \a\b) form one quoted run: "'a''b'" would write a "'".
    let mut literal = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '[' {
            let close = chars[i + 1..].iter().position(|&x| x == ']')? + i + 1;
            literal.extend(&chars[i + 1..close]);
            i = close + 1;
            continue;
        }
        if c == '\\' {
            if let Some(&next) = chars.get(i + 1) {
                literal.push(next);
            }
            i += 2;
            continue;
        }
        out.format.push_str(&qt_literal(&literal));
        literal.clear();
        if !is_qchar_letter(c) {
            out.format.push(c);
            i += 1;
            continue;
        }
        let mut n = 1;
        while i + n < chars.len() && chars[i + n] == c {
            n += 1;
        }
        let run: String = chars[i..i + n].iter().collect();
        match (c, n) {
            ('Y', 4) => out.format.push_str("yyyy"),
            ('Y', 2) => out.format.push_str("yy"),
            ('M', 1..=4) => {
                out.format.push_str(&run);
                out.names = out.names || n >= 3;
            }
            ('D', 1) => out.format.push('d'),
            ('D', 2) => out.format.push_str("dd"),
            ('d', 3 | 4) => {
                out.format.push_str(&run);
                out.names = true;
            }
            // Do, DDD(D), d/dd/e/E, w/W/gggg/GGGG, Q, X/x, times, and letters that are no token.
            _ => return None,
        }
        i += n;
    }
    out.format.push_str(&qt_literal(&literal));
    Some(out)
}

/// A moment.js date format (Obsidian's daily notes) as a Qt QDate format, or `None` when it uses a
/// token Qt cannot write, an unknown letter, an unclosed `[literal]` or a "'". `[text]` and `\c`
/// become quoted Qt literals.
pub fn qt_date_format_from_moment(moment: &str) -> Option<String> {
    convert_moment(moment).map(|f| f.format)
}

/// The JSON object (or array) of a settings file; `None` with a warning when invalid.
fn parse_settings(
    bytes: &[u8],
    path: &str,
    array_allowed: bool,
    warnings: &mut Vec<String>,
) -> Option<Value> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match brulion_qtjson::parse(bytes) {
        Err(error) => {
            warnings.push(format!(
                "Invalid JSON in {path}: {} (offset {})",
                error.error_string(),
                error.offset
            ));
            None
        }
        Ok(doc) if doc.is_object() || (array_allowed && doc.is_array()) => Some(doc),
        Ok(_) => {
            warnings.push(format!("{path} must contain a JSON object"));
            None
        }
    }
}

/// The string at `key`, trimmed; "" when missing or null, `None` with a warning when not a
/// string.
fn string_value(o: &Object, key: &str, path: &str, warnings: &mut Vec<String>) -> Option<String> {
    let v = o.value(key);
    if v.is_undefined() || v.is_null() {
        return Some(String::new());
    }
    match v.as_str() {
        Some(s) => Some(s.trim().to_string()),
        None => {
            warnings.push(format!(
                "Invalid value for \"{key}\" in {path}: {}",
                compact_json(v)
            ));
            None
        }
    }
}

fn settings_object(
    bytes: &Option<Vec<u8>>,
    path: &str,
    warnings: &mut Vec<String>,
) -> Option<Object> {
    let doc = parse_settings(bytes.as_ref()?, path, false, warnings)?;
    doc.as_object().cloned()
}

/// True when a tracked file (a Markdown file when `markdown_only`) lies in `folder` or below, not
/// counting those in Obsidian's own folder `obsidian_folder` or below when it is not the top.
fn holds_files(
    tracked: &[String],
    folder: &str,
    markdown_only: bool,
    obsidian_folder: &str,
) -> bool {
    let prefix = format!("{folder}/");
    let obsidian_prefix = format!("{obsidian_folder}/");
    tracked.iter().any(|p| {
        let inside = if folder.is_empty() {
            !p.contains('/')
        } else {
            brulion_qt::starts_with_ignoring_case(p, &prefix)
        };
        inside
            && (!markdown_only || paths::is_markdown(p))
            && (obsidian_folder.is_empty()
                || !brulion_qt::starts_with_ignoring_case(p, &obsidian_prefix))
    })
}

/// True unless core-plugins.json switches the daily notes plugin off.
fn daily_notes_plugin_enabled(bytes: &Option<Vec<u8>>, warnings: &mut Vec<String>) -> bool {
    let Some(bytes) = bytes else {
        return true;
    };
    let Some(doc) = parse_settings(bytes, OBSIDIAN_CORE_PLUGINS_PATH, true, warnings) else {
        return true;
    };
    if let Some(items) = doc.as_array() {
        return brulion_qtjson::array_contains(items, &Value::from("daily-notes"));
    }
    !matches!(doc.get("daily-notes"), Value::Bool(false))
}

/// `^\d{4}-\d{2}-\d{2}\.md$` (ASCII digits; `$` also before a final "\n").
fn is_top_day(path: &str) -> bool {
    let p = path.strip_suffix('\n').unwrap_or(path).as_bytes();
    p.len() == 13
        && p[..4].iter().all(u8::is_ascii_digit)
        && p[4] == b'-'
        && p[5..7].iter().all(u8::is_ascii_digit)
        && p[7] == b'-'
        && p[8..10].iter().all(u8::is_ascii_digit)
        && &p[10..] == b".md"
}

fn adopt_journals(
    files: &ObsidianVaultFiles,
    tracked: &[String],
    base: &VaultConfig,
    out: &mut ObsidianAdoption,
) {
    let path = OBSIDIAN_DAILY_NOTES_PATH;
    let mut found = Vec::new();
    let daily = settings_object(&files.daily_notes, path, &mut found);
    let folder = daily
        .as_ref()
        .and_then(|d| string_value(d, "folder", path, &mut found));
    let obsidian_folder = folder.as_deref().map(paths::normalize).unwrap_or_default();
    if holds_files(tracked, &base.journals_folder, true, &obsidian_folder) {
        return;
    }
    out.warnings.extend(found);
    let c = &mut out.config;
    let w = &mut out.warnings;
    let Some(daily) = daily else {
        if files.daily_notes.is_none()
            && daily_notes_plugin_enabled(&files.core_plugins, w)
            && tracked.iter().any(|p| is_top_day(p))
        {
            c.journals_folder.clear();
            c.journal_file_format = "yyyy-MM-dd".into();
        }
        return;
    };
    if folder.is_some() {
        c.journals_folder = obsidian_folder;
    }
    if let Some(moment) = string_value(&daily, "format", path, w) {
        let format = if moment.is_empty() {
            Some(QtDateFormat {
                format: "yyyy-MM-dd".into(),
                names: false,
            })
        } else {
            convert_moment(&moment)
        };
        match format {
            Some(format) if is_usable_journal_format(&format.format) => {
                c.journal_file_format = format.format;
                if format.names {
                    w.push(format!(
                        "Obsidian's daily note format {moment} has month or day names: Brulion writes them in English"
                    ));
                }
            }
            _ => w.push(format!(
                "Obsidian's daily note format {moment} has no Brulion equivalent; set the journal file names in the settings"
            )),
        }
    }
    if let Some(value) = string_value(&daily, "template", path, w) {
        let templ = paths::normalize(&value);
        if !templ.is_empty() {
            c.journal_template = if paths::is_markdown(&templ) {
                templ
            } else {
                format!("{templ}.md")
            };
        } else if !tracked.contains(&base.journal_template) {
            c.journal_template.clear(); // Obsidian: no template
        }
    }
}

/// `tracked_files`: the vault's tracked file paths (for the guards).
pub fn adopt_obsidian_settings(
    files: &ObsidianVaultFiles,
    tracked_files: &[String],
    base: &VaultConfig,
) -> ObsidianAdoption {
    let mut out = ObsidianAdoption {
        config: base.clone(),
        ..Default::default()
    };
    adopt_journals(files, tracked_files, base, &mut out);

    // Weekly and monthly notes stay next to the daily ones (unless they had a folder of their own).
    if base.weekly_folder == base.journals_folder {
        out.config.weekly_folder = out.config.journals_folder.clone();
    }
    if base.monthly_folder == base.journals_folder {
        out.config.monthly_folder = out.config.journals_folder.clone();
    }

    // Templates folder (the Templates core plugin).
    {
        let path = OBSIDIAN_TEMPLATES_PATH;
        let mut found = Vec::new();
        let o = settings_object(&files.templates, path, &mut found);
        let value = o.and_then(|o| string_value(&o, "folder", path, &mut found));
        let folder = value.as_deref().map(paths::normalize).unwrap_or_default();
        if !holds_files(tracked_files, &base.templates_folder, false, &folder) {
            out.warnings.extend(found);
            if !folder.is_empty() {
                out.config.templates_folder = folder;
            }
        }
    }

    // Attachments folder: "" or "/" = the top of the notebook, "./…" = next to the note.
    {
        let path = OBSIDIAN_APP_PATH;
        let mut found = Vec::new();
        let o = settings_object(&files.app, path, &mut found);
        let value = o.and_then(|o| string_value(&o, "attachmentFolderPath", path, &mut found));
        let next_to_note = value
            .as_deref()
            .is_some_and(|v| v == "." || v.starts_with("./"));
        let folder = match &value {
            Some(v) if !next_to_note => paths::normalize(v),
            _ => String::new(),
        };
        if !holds_files(tracked_files, &base.attachments_folder, false, &folder) {
            out.warnings.extend(found);
            if next_to_note {
                out.warnings.push(format!(
                    "Obsidian keeps attachments next to the note ({}); Brulion puts them into one folder: {}",
                    value.as_deref().unwrap_or_default(),
                    if base.attachments_folder.is_empty() {
                        "/"
                    } else {
                        &base.attachments_folder
                    }
                ));
            } else if value.is_some() {
                out.config.attachments_folder = folder;
            }
        }
    }

    // The config.json keys of the adopted values, in the order of the settings page.
    let c = &out.config;
    let adoptable: [(&str, &String, &String); 5] = [
        ("journalsFolder", &c.journals_folder, &base.journals_folder),
        (
            "journalFileFormat",
            &c.journal_file_format,
            &base.journal_file_format,
        ),
        (
            "journalTemplate",
            &c.journal_template,
            &base.journal_template,
        ),
        (
            "templatesFolder",
            &c.templates_folder,
            &base.templates_folder,
        ),
        (
            "attachmentsFolder",
            &c.attachments_folder,
            &base.attachments_folder,
        ),
    ];
    let keys: Vec<String> = adoptable
        .iter()
        .filter(|(_, now, was)| now != was)
        .map(|(key, _, _)| key.to_string())
        .collect();
    out.adopted_keys = keys;
    out
}

/// True when a tracked file at `path` coming or going can change what [`adopt_obsidian_settings`]
/// takes with that `base`.
pub fn obsidian_adoption_depends_on(path: &str, base: &VaultConfig) -> bool {
    if !path.contains('/') {
        return true; // a day at the top of the notebook
    }
    for folder in [
        &base.journals_folder,
        &base.templates_folder,
        &base.attachments_folder,
    ] {
        if folder.is_empty() || brulion_qt::starts_with_ignoring_case(path, &format!("{folder}/")) {
            return true;
        }
    }
    path == base.journal_template
}

/// Extended Obsidian vault compatibility metadata read from `.obsidian/` when opening or importing
/// an Obsidian vault (additive API — keeps [`adopt_obsidian_settings`] byte-for-byte compatible
/// with existing oracle tests).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ObsidianExtendedCompat {
    /// Raw `attachmentFolderPath` from `.obsidian/app.json`, including relative `"."` / `"./..."`.
    pub attachment_folder_path: Option<String>,
    /// `"shortest"` | `"relative"` | `"absolute"` from `.obsidian/app.json` (`newLinkFormat`).
    pub new_link_format: Option<String>,
    /// `useMarkdownLinks` from `.obsidian/app.json`.
    pub use_markdown_links: Option<bool>,
    /// `strictLineBreaks` from `.obsidian/app.json`.
    pub strict_line_breaks: Option<bool>,
    /// `newFileLocation`: `"root"` | `"current"` | `"folder"`.
    pub new_file_location: Option<String>,
    /// `newFileFolderPath` when `newFileLocation == "folder"`.
    pub new_file_folder_path: Option<String>,
    /// `userIgnoreFilters` patterns from `.obsidian/app.json`.
    pub excluded_files: Vec<String>,
    /// Global property name → Obsidian type (`text`, `multitext`, `number`, `checkbox`, `date`,
    /// `datetime`, `aliases`, `tags`) from `.obsidian/types.json`.
    pub property_types: std::collections::BTreeMap<String, String>,
    /// Enabled CSS snippet stems from `.obsidian/appearance.json` (`enabledCssSnippets`).
    pub enabled_css_snippets: Vec<String>,
    /// Optional font families & base font size from `.obsidian/appearance.json`.
    pub interface_font: Option<String>,
    pub text_font: Option<String>,
    pub monospace_font: Option<String>,
    pub base_font_size: Option<u32>,
    pub accent_color: Option<String>,
    /// Unique Note Creator settings from `.obsidian/zk-prefixer.json`.
    pub unique_note_folder: Option<String>,
    pub unique_note_format: Option<String>,
    pub unique_note_template: Option<String>,
}

/// Parse extended Obsidian configuration files (`app.json`, `types.json`, `appearance.json`,
/// `zk-prefixer.json`) without mutating `.obsidian/`.
pub fn parse_obsidian_extended_compat(
    app_json: Option<&[u8]>,
    types_json: Option<&[u8]>,
    appearance_json: Option<&[u8]>,
    zk_prefixer_json: Option<&[u8]>,
) -> ObsidianExtendedCompat {
    let mut out = ObsidianExtendedCompat::default();
    let parse_obj = |bytes: Option<&[u8]>| -> Option<Object> {
        let raw = bytes?;
        let trimmed = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
        brulion_qtjson::parse(trimmed).ok()?.as_object().cloned()
    };

    if let Some(app) = parse_obj(app_json) {
        if let Some(v) = app.value("attachmentFolderPath").as_str() {
            out.attachment_folder_path = Some(v.trim().to_owned());
        }
        if let Some(v) = app.value("newLinkFormat").as_str() {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                out.new_link_format = Some(trimmed.to_owned());
            }
        }
        if let Value::Bool(b) = app.value("useMarkdownLinks") {
            out.use_markdown_links = Some(*b);
        }
        if let Value::Bool(b) = app.value("strictLineBreaks") {
            out.strict_line_breaks = Some(*b);
        }
        if let Some(v) = app.value("newFileLocation").as_str() {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                out.new_file_location = Some(trimmed.to_owned());
            }
        }
        if let Some(v) = app.value("newFileFolderPath").as_str() {
            let trimmed = paths::normalize(v);
            if !trimmed.is_empty() {
                out.new_file_folder_path = Some(trimmed);
            }
        }
        if let Some(arr) = app.value("userIgnoreFilters").as_array() {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        out.excluded_files.push(trimmed.to_owned());
                    }
                }
            }
        }
    }

    if let Some(types_doc) = parse_obj(types_json) {
        let map_obj = types_doc.value("types").as_object().unwrap_or(&types_doc);
        for (k, v) in map_obj.iter() {
            if let Some(t) = v.as_str() {
                let tk = k.as_str().trim();
                let tv = t.trim();
                if !tk.is_empty() && !tv.is_empty() {
                    out.property_types.insert(tk.to_owned(), tv.to_owned());
                }
            }
        }
    }

    if let Some(app_ui) = parse_obj(appearance_json) {
        if let Some(arr) = app_ui.value("enabledCssSnippets").as_array() {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        out.enabled_css_snippets.push(trimmed.to_owned());
                    }
                }
            }
        }
        if let Some(s) = app_ui.value("interfaceFontFamily").as_str()
            && !s.trim().is_empty()
        {
            out.interface_font = Some(s.trim().to_owned());
        }
        if let Some(s) = app_ui.value("textFontFamily").as_str()
            && !s.trim().is_empty()
        {
            out.text_font = Some(s.trim().to_owned());
        }
        if let Some(s) = app_ui.value("monospaceFontFamily").as_str()
            && !s.trim().is_empty()
        {
            out.monospace_font = Some(s.trim().to_owned());
        }
        match app_ui.value("baseFontSize") {
            Value::Integer(n) if (10..=36).contains(n) => {
                out.base_font_size = Some(*n as u32);
            }
            Value::Double(n) if (10.0..=36.0).contains(n) => {
                out.base_font_size = Some(n.round() as u32);
            }
            _ => {}
        }
        if let Some(s) = app_ui.value("accentColor").as_str()
            && !s.trim().is_empty()
        {
            out.accent_color = Some(s.trim().to_owned());
        }
    }

    if let Some(zk) = parse_obj(zk_prefixer_json) {
        if let Some(s) = zk.value("folder").as_str() {
            out.unique_note_folder = Some(paths::normalize(s));
        }
        if let Some(s) = zk.value("format").as_str()
            && !s.trim().is_empty()
        {
            out.unique_note_format = Some(s.trim().to_owned());
        }
        if let Some(s) = zk.value("template").as_str()
            && !s.trim().is_empty()
        {
            out.unique_note_template = Some(paths::normalize(s));
        }
    }

    out
}
