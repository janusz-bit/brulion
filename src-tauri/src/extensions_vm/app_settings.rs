//! Notebook and safe device settings registry, validation, and conversion for `brulion.app`.

use brulion_extensions::appapi::{
    normalized_theme_color, notebook_setting, notebook_setting_change,
};
use brulion_extensions::themepage::is_theme_page;
use brulion_extensions::{Variant, VariantExt, VariantMap};
use brulion_index::VaultIndex;
use brulion_markdown::types::NoteMode;
use brulion_notebook::vault_config_json;
use brulion_qtjson::Value as StoreValue;
use brulion_util::paths as vault_paths;
use brulion_util::strings::utf16_len;
use brulion_vault::Vault;
use brulion_vault::config::{
    VaultConfig, apply_flashcards_config, is_usable_journal_format, parse_vault_config,
};
use jiff::civil::Time;
use serde_json::Value as JsonValue;

use super::convert::serde_json_to_variant;

pub(super) fn is_restricted_app_setting(raw_key: &str) -> bool {
    let norm: String = raw_key
        .trim()
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | '.' | '/' | ' '))
        .flat_map(char::to_lowercase)
        .collect();
    if norm.is_empty() {
        return false;
    }
    const EXACT: &[&str] = &[
        "biometricunlock",
        "screensecurity",
        "backgroundlockminutes",
        "encryptionkeytimeoutminutes",
        "applock",
        "applockpin",
        "pin",
        "pinhash",
        "lock",
        "lockpin",
        "encryption",
        "passphrase",
        "recoverykey",
        "encryptionkey",
        "encryptionpassphrase",
        "keyring",
        "secret",
        "secrets",
        "ai",
        "aiprovider",
        "aiapikey",
        "apikey",
        "aiendpoint",
        "aibaseurl",
        "aiurl",
        "aikey",
        "aitoken",
        "aimodel",
        "openaikey",
        "anthropickey",
        "geminikey",
        "openrouterkey",
        "sync",
        "syncaccount",
        "syncaccounts",
        "syncurl",
        "syncusername",
        "syncpassword",
        "synctoken",
        "synckey",
        "webdavurl",
        "webdavusername",
        "webdavpassword",
        "nextcloud",
        "nextcloudurl",
        "nextcloudpassword",
        "githubtoken",
        "caldavurl",
        "caldavusername",
        "caldavpassword",
        "syncthingapikey",
        "syncthingurl",
        "e2eepassphrase",
        "e2eekey",
        "remotecontrol",
        "ipcenabled",
        "ipcsocket",
        "ipctoken",
        "mcp",
        "mcpenabled",
        "mcppassword",
        "mcptoken",
        "acp",
        "acpenabled",
        "acptoken",
        "acphost",
        "webhook",
        "webhooks",
        "automationkey",
        "uripolicy",
        "followsoutsidelinks",
        "webpicturesshown",
        "restrictedmode",
        "sidebarwidth",
        "bloodtoolchainpath",
        "bloodbinarypath",
        "bloodpath",
        "bloodbin",
        "bloodwasmld",
    ];
    if EXACT.contains(&norm.as_str()) {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "applock",
        "biometric",
        "encryptionkey",
        "remotecontrol",
        "syncaccount",
        "syncpassword",
        "synctoken",
        "webdav",
        "caldav",
        "syncthing",
        "e2ee",
        "aiapi",
        "apikey",
        "githubtoken",
        "automationkey",
        "mcppassword",
        "mcptoken",
        "acptoken",
        "bloodtoolchain",
        "bloodbinary",
        "bloodpath",
        "bloodbin",
        "bloodwasmld",
    ];
    PREFIXES.iter().any(|p| norm.starts_with(p))
}

#[allow(clippy::needless_range_loop)]
pub(super) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        curr[0] = i;
        for j in 1..=b.len() {
            let same = a[i - 1].to_lowercase().eq(b[j - 1].to_lowercase());
            let cost = usize::from(!same);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

pub(super) fn nearest_name<'a>(
    needle: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let mut best = None;
    let mut best_dist = 4usize;
    for candidate in candidates {
        let d = edit_distance(needle, candidate);
        if d < best_dist {
            best_dist = d;
            best = Some(candidate);
        }
    }
    best
}

pub(super) fn qt_json_to_variant(val: &StoreValue) -> Variant {
    match val {
        StoreValue::Null | StoreValue::Undefined => Variant::Null,
        StoreValue::Bool(b) => Variant::Bool(*b),
        StoreValue::Integer(n) => Variant::Int(*n),
        StoreValue::Double(d) => Variant::Double(*d),
        StoreValue::String(s) => Variant::String(s.as_str().to_owned()),
        StoreValue::Array(items) => Variant::List(items.iter().map(qt_json_to_variant).collect()),
        StoreValue::Object(obj) => {
            let mut map = VariantMap::new();
            for (k, v) in obj.iter() {
                map.insert(k.as_str().to_owned(), qt_json_to_variant(v));
            }
            Variant::Map(map)
        }
    }
}

pub(super) fn vault_config_variant_map(config: &VaultConfig) -> VariantMap {
    let obj = vault_config_json(config);
    let mut map = VariantMap::new();
    for (k, v) in obj.iter() {
        map.insert(k.as_str().to_owned(), qt_json_to_variant(v));
    }
    map
}

pub(super) fn parse_hh_mm(raw: &str) -> Option<(i8, i8)> {
    let (h, m) = raw.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    if !h.bytes().all(|b| b.is_ascii_digit()) || !m.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hh: i8 = h.parse().ok()?;
    let mm: i8 = m.parse().ok()?;
    if (0..=23).contains(&hh) && (0..=59).contains(&mm) {
        Some((hh, mm))
    } else {
        None
    }
}

pub(super) fn is_valid_periodic_format(key: &str, fmt: &str) -> bool {
    let trimmed = fmt.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return false;
    }
    let probe = serde_json::json!({ key: trimmed }).to_string();
    let parsed = parse_vault_config(probe.as_bytes());
    parsed.warnings.is_empty()
}

pub(super) fn validate_and_apply_notebook_setting(
    vault: &mut Vault,
    index: &VaultIndex,
    key: &str,
    value: &Variant,
) -> Result<bool, String> {
    let Some(setting) = notebook_setting(key) else {
        return Ok(false);
    };
    let normalized = match setting.kind {
        "toggle" => match value {
            Variant::Bool(b) => Variant::Bool(*b),
            _ => return Err(format!("“{key}” is true or false")),
        },
        "choice" => match value {
            Variant::String(s) if setting.options.contains(&s.as_str()) => {
                Variant::String(s.clone())
            }
            _ => {
                return Err(format!("“{key}” is one of {}", setting.options.join(", ")));
            }
        },
        "path" => {
            let Variant::String(raw) = value else {
                return Err(format!(
                    "“{key}” is a path in the notebook, from its root (\"\": the root)"
                ));
            };
            let path = vault_paths::normalize(raw);
            let has_parent = raw.split(['/', '\\']).any(|part| part == "..");
            let has_abs = raw.starts_with('/')
                || raw.starts_with('\\')
                || (raw.len() >= 2 && raw.as_bytes()[1] == b':');
            if raw.contains('\n')
                || raw.contains('\r')
                || utf16_len(raw) > 300
                || has_parent
                || has_abs
                || (!path.is_empty() && vault_paths::is_ignored(&path))
            {
                return Err(format!(
                    "“{key}” is a path in the notebook, from its root (\"\": the root)"
                ));
            }
            if key == "themePage" && !path.is_empty() {
                let valid_theme = index.note(&path).is_some_and(is_theme_page);
                if !valid_theme {
                    return Err(
                        "“themePage” is \"\" or the path of a theme page (a page tagged #theme)"
                            .to_owned(),
                    );
                }
            }
            Variant::String(path)
        }
        _ => {
            let Variant::String(s) = value else {
                return Err(format!(
                    "“{key}” is one line of text (at most 200 characters)"
                ));
            };
            if utf16_len(s) > 200 || s.contains('\n') || s.contains('\r') {
                return Err(format!(
                    "“{key}” is one line of text (at most 200 characters)"
                ));
            }
            Variant::String(s.clone())
        }
    };

    let patch = notebook_setting_change(setting, &normalized);
    let mut next = vault.config().clone();
    for (p_key, p_val) in &patch {
        match p_key.as_str() {
            "journalsFolder" => next.journals_folder = vault_paths::normalize(&p_val.to_qstring()),
            "journalFileFormat" => {
                let raw = p_val.to_qstring();
                let fmt = raw.trim();
                if !is_usable_journal_format(fmt) {
                    return Err(format!(
                        "“journalFileFormat” must name a distinct file for every day (not “{fmt}”)"
                    ));
                }
                next.journal_file_format = fmt.to_owned();
            }
            "newPagesFolder" => {
                next.new_pages_folder = vault_paths::normalize(&p_val.to_qstring());
            }
            "attachmentsFolder" => {
                next.attachments_folder = vault_paths::normalize(&p_val.to_qstring());
            }
            "templatesFolder" => {
                next.templates_folder = vault_paths::normalize(&p_val.to_qstring());
            }
            "journalTemplate" => {
                next.journal_template = vault_paths::normalize(&p_val.to_qstring());
            }
            "weeklyFolder" => next.weekly_folder = vault_paths::normalize(&p_val.to_qstring()),
            "weeklyFileFormat" => {
                let raw = p_val.to_qstring();
                let fmt = raw.trim();
                if !is_valid_periodic_format("weeklyFileFormat", fmt) {
                    return Err(format!(
                        "“weeklyFileFormat” must name a distinct file for every week (not “{fmt}”)"
                    ));
                }
                next.weekly_file_format = fmt.to_owned();
            }
            "weeklyTemplate" => {
                next.weekly_template = vault_paths::normalize(&p_val.to_qstring());
            }
            "monthlyFolder" => next.monthly_folder = vault_paths::normalize(&p_val.to_qstring()),
            "monthlyFileFormat" => {
                let raw = p_val.to_qstring();
                let fmt = raw.trim();
                if !is_valid_periodic_format("monthlyFileFormat", fmt) {
                    return Err(format!(
                        "“monthlyFileFormat” must name a distinct file for every month (not “{fmt}”)"
                    ));
                }
                next.monthly_file_format = fmt.to_owned();
            }
            "monthlyTemplate" => {
                next.monthly_template = vault_paths::normalize(&p_val.to_qstring());
            }
            "defaultReminderTime" => {
                let raw = p_val.to_qstring();
                let trimmed = raw.trim();
                let Some((hh, mm)) = parse_hh_mm(trimmed) else {
                    return Err(format!(
                        "“defaultReminderTime” must be \"HH:mm\" (not “{trimmed}”)"
                    ));
                };
                next.default_reminder_time = Time::new(hh, mm, 0, 0).map_err(|e| e.to_string())?;
            }
            "weekStartsOn" => {
                let day = p_val.to_i64();
                if !(1..=7).contains(&day) {
                    return Err("“weekStartsOn” must be monday … sunday".to_owned());
                }
                next.week_starts_on = day as u8;
            }
            "journalMode" => match p_val.to_qstring().to_lowercase().as_str() {
                "outline" => next.journal_mode = NoteMode::Outline,
                "document" => next.journal_mode = NoteMode::Document,
                other => {
                    return Err(format!(
                        "“journalMode” is outline or document (not “{other}”)"
                    ));
                }
            },
            "pageMode" => match p_val.to_qstring().to_lowercase().as_str() {
                "outline" => next.page_mode = NoteMode::Outline,
                "document" => next.page_mode = NoteMode::Document,
                other => {
                    return Err(format!("“pageMode” is outline or document (not “{other}”)"));
                }
            },
            "flashcards" => {
                let Variant::Map(fc_map) = p_val else {
                    return Err("invalid flashcards setting value".to_owned());
                };
                if !apply_flashcards_config(&mut next.flashcards, fc_map) {
                    return Err("invalid flashcards setting value".to_owned());
                }
            }
            "themePage" => {
                let path = vault_paths::normalize(&p_val.to_qstring());
                if !path.is_empty() && !vault_paths::is_markdown(&path) {
                    return Err(
                        "“themePage” is \"\" or the path of a theme page (a page tagged #theme)"
                            .to_owned(),
                    );
                }
                next.theme_page = path;
            }
            other => return Err(format!("unknown notebook setting “{other}”")),
        }
    }
    if !vault.save_config(&next) {
        let err = vault.error_string().to_owned();
        return Err(if err.is_empty() {
            format!("failed to save notebook setting “{key}”")
        } else {
            err
        });
    }
    Ok(true)
}

#[derive(Clone, Copy)]
pub(super) enum DeviceSettingSource {
    SettingsPatch(&'static str),
    Layout(&'static str),
    SpellEnabled,
    BuiltinExtension(&'static str),
}

pub(super) struct SafeDeviceSettingSpec {
    pub(super) key: &'static str,
    pub(super) aliases: &'static [&'static str],
    pub(super) group: &'static str,
    pub(super) kind: &'static str,
    pub(super) label: &'static str,
    pub(super) options: &'static [&'static str],
    pub(super) min: Option<i64>,
    pub(super) max: Option<i64>,
    pub(super) source: DeviceSettingSource,
}

pub(super) const SAFE_DEVICE_SETTINGS: &[SafeDeviceSettingSpec] = &[
    SafeDeviceSettingSpec {
        key: "theme",
        aliases: &["themeMode", "theme_mode"],
        group: "appearance",
        kind: "choice",
        label: "Theme",
        options: &["system", "light", "dark"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("themeMode"),
    },
    SafeDeviceSettingSpec {
        key: "dark",
        aliases: &[],
        group: "appearance",
        kind: "toggle",
        label: "Dark theme",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("dark"),
    },
    SafeDeviceSettingSpec {
        key: "accent",
        aliases: &[],
        group: "appearance",
        kind: "choice",
        label: "Accent color",
        options: &[
            "coral", "red", "blue", "green", "teal", "violet", "graphite", "custom",
        ],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("accent"),
    },
    SafeDeviceSettingSpec {
        key: "customAccent",
        aliases: &["custom_accent", "accentColor"],
        group: "appearance",
        kind: "color",
        label: "Custom accent color",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("customAccent"),
    },
    SafeDeviceSettingSpec {
        key: "lightSurface",
        aliases: &["light_surface"],
        group: "appearance",
        kind: "choice",
        label: "Light surface",
        options: &["papier2", "paper", "white"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("lightSurface"),
    },
    SafeDeviceSettingSpec {
        key: "darkSurface",
        aliases: &["dark_surface"],
        group: "appearance",
        kind: "choice",
        label: "Dark surface",
        options: &["nocny2", "graphite", "ink", "black", "slate"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("darkSurface"),
    },
    SafeDeviceSettingSpec {
        key: "density",
        aliases: &[],
        group: "appearance",
        kind: "choice",
        label: "Density",
        options: &["compact", "comfortable", "spacious"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("density"),
    },
    SafeDeviceSettingSpec {
        key: "fontScale",
        aliases: &["interfaceScale", "interface_scale"],
        group: "appearance",
        kind: "number",
        label: "Interface scale",
        options: &[],
        min: Some(85),
        max: Some(125),
        source: DeviceSettingSource::SettingsPatch("interfaceScale"),
    },
    SafeDeviceSettingSpec {
        key: "uiFont",
        aliases: &["ui_font", "fontUi"],
        group: "appearance",
        kind: "text",
        label: "UI font",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("uiFont"),
    },
    SafeDeviceSettingSpec {
        key: "readingFont",
        aliases: &["reading_font", "fontEditor"],
        group: "appearance",
        kind: "text",
        label: "Reading font",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("readingFont"),
    },
    SafeDeviceSettingSpec {
        key: "monoFont",
        aliases: &["mono_font", "fontMono"],
        group: "appearance",
        kind: "text",
        label: "Monospace font",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("monoFont"),
    },
    SafeDeviceSettingSpec {
        key: "reducedMotion",
        aliases: &["reduceMotion", "reduce_motion"],
        group: "appearance",
        kind: "toggle",
        label: "Reduce motion",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("reduceMotion"),
    },
    SafeDeviceSettingSpec {
        key: "outlineStyle",
        aliases: &["outline_style"],
        group: "appearance",
        kind: "choice",
        label: "Outline style",
        options: &["dots", "lines"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("outlineStyle"),
    },
    SafeDeviceSettingSpec {
        key: "language",
        aliases: &["ui/language"],
        group: "general",
        kind: "choice",
        label: "Language",
        options: &["en", "pl", "de"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("language"),
    },
    SafeDeviceSettingSpec {
        key: "sidebarHidden",
        aliases: &["sidebar_hidden"],
        group: "layout",
        kind: "toggle",
        label: "Hide sidebar",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::Layout("sidebarHidden"),
    },
    SafeDeviceSettingSpec {
        key: "railExpands",
        aliases: &["rail_expands"],
        group: "layout",
        kind: "toggle",
        label: "Expand navigation rail",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::Layout("railExpands"),
    },
    SafeDeviceSettingSpec {
        key: "defaultNoteMode",
        aliases: &["default_note_mode"],
        group: "editor",
        kind: "choice",
        label: "Default note mode",
        options: &["outline", "document"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("defaultNoteMode"),
    },
    SafeDeviceSettingSpec {
        key: "sourceMode",
        aliases: &["editorSourceMode", "editor_source_mode"],
        group: "editor",
        kind: "toggle",
        label: "Markdown source mode",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("editorSourceMode"),
    },
    SafeDeviceSettingSpec {
        key: "editorFont",
        aliases: &["editor_font", "editorFontFamily"],
        group: "editor",
        kind: "text",
        label: "Editor font",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("editorFont"),
    },
    SafeDeviceSettingSpec {
        key: "editorFontSize",
        aliases: &["editor_font_size"],
        group: "editor",
        kind: "number",
        label: "Editor font size",
        options: &[],
        min: Some(11),
        max: Some(28),
        source: DeviceSettingSource::SettingsPatch("editorFontSize"),
    },
    SafeDeviceSettingSpec {
        key: "lineSpacing",
        aliases: &["editorLineSpacing", "editor_line_spacing"],
        group: "editor",
        kind: "number",
        label: "Line spacing",
        options: &[],
        min: Some(110),
        max: Some(240),
        source: DeviceSettingSource::SettingsPatch("editorLineSpacing"),
    },
    SafeDeviceSettingSpec {
        key: "editorWidth",
        aliases: &["editor_width"],
        group: "editor",
        kind: "choice",
        label: "Editor width",
        options: &["narrow", "normal", "wide", "full"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("editorWidth"),
    },
    SafeDeviceSettingSpec {
        key: "wordCount",
        aliases: &["wordCountShown", "word_count_shown"],
        group: "editor",
        kind: "toggle",
        label: "Show word count",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("wordCountShown"),
    },
    SafeDeviceSettingSpec {
        key: "typewriter",
        aliases: &["typewriterScrolling", "typewriter_scrolling"],
        group: "editor",
        kind: "toggle",
        label: "Typewriter scrolling",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("typewriterScrolling"),
    },
    SafeDeviceSettingSpec {
        key: "pictureFrames",
        aliases: &["picture_frames"],
        group: "editor",
        kind: "toggle",
        label: "Picture frames",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("pictureFrames"),
    },
    SafeDeviceSettingSpec {
        key: "lightPictureBacking",
        aliases: &["light_picture_backing"],
        group: "editor",
        kind: "toggle",
        label: "Light backing for pictures",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("lightPictureBacking"),
    },
    SafeDeviceSettingSpec {
        key: "codeLineNumbers",
        aliases: &["code_line_numbers"],
        group: "editor",
        kind: "toggle",
        label: "Code line numbers",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("codeLineNumbers"),
    },
    SafeDeviceSettingSpec {
        key: "propertiesExpanded",
        aliases: &["properties_expanded"],
        group: "editor",
        kind: "toggle",
        label: "Expand note properties",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("propertiesExpanded"),
    },
    SafeDeviceSettingSpec {
        key: "taskStatusHistory",
        aliases: &["task_status_history"],
        group: "editor",
        kind: "toggle",
        label: "Task status history",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("taskStatusHistory"),
    },
    SafeDeviceSettingSpec {
        key: "vim",
        aliases: &["vimMode", "vim_mode"],
        group: "editor",
        kind: "toggle",
        label: "Vim mode",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("vimMode"),
    },
    SafeDeviceSettingSpec {
        key: "spellCheck",
        aliases: &["spell_check"],
        group: "editor",
        kind: "toggle",
        label: "Spell check",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SpellEnabled,
    },
    SafeDeviceSettingSpec {
        key: "remindersEnabled",
        aliases: &["reminders_enabled"],
        group: "reminders",
        kind: "toggle",
        label: "Reminders enabled",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("remindersEnabled"),
    },
    SafeDeviceSettingSpec {
        key: "snoozeMinutes",
        aliases: &["snooze_minutes"],
        group: "reminders",
        kind: "number",
        label: "Snooze minutes",
        options: &[],
        min: Some(1),
        max: Some(120),
        source: DeviceSettingSource::SettingsPatch("snoozeMinutes"),
    },
    SafeDeviceSettingSpec {
        key: "alarmRingMinutes",
        aliases: &["alarm_ring_minutes"],
        group: "reminders",
        kind: "number",
        label: "Alarm ring minutes",
        options: &[],
        min: Some(1),
        max: Some(60),
        source: DeviceSettingSource::SettingsPatch("alarmRingMinutes"),
    },
    SafeDeviceSettingSpec {
        key: "notifyMissed",
        aliases: &["notify_missed"],
        group: "reminders",
        kind: "toggle",
        label: "Notify missed reminders",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("notifyMissed"),
    },
    SafeDeviceSettingSpec {
        key: "backgroundCheckMinutes",
        aliases: &["background_check_minutes"],
        group: "reminders",
        kind: "number",
        label: "Background reminder check minutes",
        options: &[],
        min: Some(0),
        max: Some(60),
        source: DeviceSettingSource::SettingsPatch("backgroundCheckMinutes"),
    },
    SafeDeviceSettingSpec {
        key: "extensionNotifications",
        aliases: &["extension_notifications"],
        group: "extensions",
        kind: "toggle",
        label: "Extension notifications",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("extensionNotifications"),
    },
    SafeDeviceSettingSpec {
        key: "gym",
        aliases: &["silownia"],
        group: "extensions",
        kind: "toggle",
        label: "Gym extension",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::BuiltinExtension("silownia"),
    },
    SafeDeviceSettingSpec {
        key: "habits",
        aliases: &["nawyki"],
        group: "extensions",
        kind: "toggle",
        label: "Habits extension",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::BuiltinExtension("nawyki"),
    },
    SafeDeviceSettingSpec {
        key: "flashcards",
        aliases: &["fiszki"],
        group: "extensions",
        kind: "toggle",
        label: "Flashcards extension",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::BuiltinExtension("fiszki"),
    },
    SafeDeviceSettingSpec {
        key: "assistant",
        aliases: &["asystent"],
        group: "extensions",
        kind: "toggle",
        label: "Assistant extension",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::BuiltinExtension("asystent"),
    },
];

pub(super) fn find_safe_device_setting(raw_key: &str) -> Option<&'static SafeDeviceSettingSpec> {
    let key = raw_key.trim();
    SAFE_DEVICE_SETTINGS
        .iter()
        .find(|s| s.key == key || s.aliases.contains(&key))
}

pub(super) fn validate_safe_device_setting_value(
    spec: &SafeDeviceSettingSpec,
    value: &Variant,
) -> Result<JsonValue, String> {
    match spec.kind {
        "toggle" => match value {
            Variant::Bool(b) => Ok(JsonValue::Bool(*b)),
            _ => Err(format!("“{}” is true or false", spec.key)),
        },
        "choice" => match value {
            Variant::String(s) if spec.options.contains(&s.as_str()) => {
                Ok(JsonValue::String(s.clone()))
            }
            _ => Err(format!(
                "“{}” is one of {}",
                spec.key,
                spec.options.join(", ")
            )),
        },
        "number" => {
            let num = match value {
                Variant::Int(n) => Some(*n as f64),
                Variant::Double(d) if d.is_finite() => Some(*d),
                _ => None,
            };
            let min = spec.min.unwrap_or(i64::MIN);
            let max = spec.max.unwrap_or(i64::MAX);
            match num {
                Some(d) if d == d.floor() && (d as i64) >= min && (d as i64) <= max => {
                    Ok(JsonValue::from(d as i64))
                }
                _ => Err(format!(
                    "“{}” is a whole number from {min} to {max}",
                    spec.key
                )),
            }
        }
        "color" => match value {
            Variant::String(s) if s.trim().is_empty() => Ok(JsonValue::String(String::new())),
            Variant::String(s) => {
                let norm = normalized_theme_color(s);
                if norm.len() == 7 {
                    Ok(JsonValue::String(norm))
                } else {
                    Err(format!("“{}” is a colour \"#rrggbb\" or \"\"", spec.key))
                }
            }
            _ => Err(format!("“{}” is a colour \"#rrggbb\" or \"\"", spec.key)),
        },
        _ => match value {
            Variant::String(s) if !s.contains('\n') && !s.contains('\r') && utf16_len(s) <= 100 => {
                Ok(JsonValue::String(s.trim().to_owned()))
            }
            _ => Err(format!(
                "“{}” is one line of text (at most 100 characters)",
                spec.key
            )),
        },
    }
}

pub(super) fn read_safe_device_setting_value(
    spec: &SafeDeviceSettingSpec,
    settings_json: &JsonValue,
    layout_json: &JsonValue,
    spell_json: &JsonValue,
    ext_list_json: &JsonValue,
) -> Variant {
    match spec.source {
        DeviceSettingSource::SettingsPatch(field) => settings_json
            .get(field)
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Null),
        DeviceSettingSource::Layout(field) => layout_json
            .get(field)
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Bool(false)),
        DeviceSettingSource::SpellEnabled => spell_json
            .get("enabled")
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Bool(false)),
        DeviceSettingSource::BuiltinExtension(ext_id) => {
            let enabled = ext_list_json
                .get("extensions")
                .and_then(JsonValue::as_array)
                .and_then(|arr| arr.iter().find(|e| e["id"].as_str() == Some(ext_id)))
                .and_then(|e| e["enabled"].as_bool())
                .unwrap_or(true);
            Variant::Bool(enabled)
        }
    }
}

#[cfg(test)]
mod stage5_blood_settings_tests {
    use super::is_restricted_app_setting;

    #[test]
    fn blood_toolchain_keys_are_restricted_in_tauri_vm() {
        for key in [
            "bloodToolchainPath",
            "blood_toolchain_path",
            "bloodBinaryPath",
            "blood_binary_path",
            "bloodPath",
            "blood_path",
            "bloodBin",
            "blood_bin",
            "bloodWasmLd",
            "blood_wasm_ld",
            "bloodToolchainOverride",
        ] {
            assert!(
                is_restricted_app_setting(key),
                "setting key `{key}` must be restricted from extensions"
            );
        }
        assert!(!is_restricted_app_setting("themeMode"));
    }
}
