//! Canonical CLI setting keys, `set` parameter parsing, and `settings` response formatting.

use brulion_app_shell::AppSettingsPatch;
use brulion_ipc::protocol::control_error;

/// Maps a CLI setting key (including Qt aliases and snake_case) to its canonical
/// `AppSettingsPatch` camelCase field name.
pub fn canonical_setting_key(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "language" | "ui/language" => Some("language"),
        "dark" => Some("dark"),
        "themeMode" | "theme_mode" | "theme" => Some("themeMode"),
        "newLook" | "new_look" => Some("newLook"),
        "accent" => Some("accent"),
        "customAccent" | "custom_accent" | "accentColor" => Some("customAccent"),
        "lightSurface" | "light_surface" => Some("lightSurface"),
        "darkSurface" | "dark_surface" => Some("darkSurface"),
        "outlineStyle" | "outline_style" => Some("outlineStyle"),
        "reduceMotion" | "reduce_motion" => Some("reduceMotion"),
        "interfaceScale" | "interface_scale" => Some("interfaceScale"),
        "sidebarWidth" | "sidebar_width" => Some("sidebarWidth"),
        "showAllFileTypes" | "show_all_file_types" => Some("showAllFileTypes"),
        "density" => Some("density"),
        "uiFont" | "ui_font" | "fontUi" => Some("uiFont"),
        "readingFont" | "reading_font" | "fontEditor" => Some("readingFont"),
        "monoFont" | "mono_font" | "fontMono" => Some("monoFont"),
        "defaultNoteMode" | "default_note_mode" => Some("defaultNoteMode"),
        "remindersEnabled" | "reminders_enabled" => Some("remindersEnabled"),
        "snoozeMinutes" | "snooze_minutes" => Some("snoozeMinutes"),
        "alarmRingMinutes" | "alarm_ring_minutes" => Some("alarmRingMinutes"),
        "notifyMissed" | "notify_missed" => Some("notifyMissed"),
        "backgroundCheckMinutes" | "background_check_minutes" => Some("backgroundCheckMinutes"),
        "reminderSound" | "reminder_sound" => Some("reminderSound"),
        "alarmSound" | "alarm_sound" => Some("alarmSound"),
        "editorSourceMode" | "editor_source_mode" | "sourceMode" => Some("editorSourceMode"),
        "editorFont" | "editor_font" => Some("editorFont"),
        "editorFontSize" | "editor_font_size" => Some("editorFontSize"),
        "editorLineSpacing" | "editor_line_spacing" | "lineSpacing" => Some("editorLineSpacing"),
        "editorWidth" | "editor_width" => Some("editorWidth"),
        "taskStatusHistory" | "task_status_history" => Some("taskStatusHistory"),
        "wordCountShown" | "word_count_shown" => Some("wordCountShown"),
        "typewriterScrolling" | "typewriter_scrolling" => Some("typewriterScrolling"),
        "pictureFrames" | "picture_frames" => Some("pictureFrames"),
        "lightPictureBacking" | "light_picture_backing" => Some("lightPictureBacking"),
        "codeLineNumbers" | "code_line_numbers" => Some("codeLineNumbers"),
        "webPicturesShown" | "web_pictures_shown" => Some("webPicturesShown"),
        "autoLoadXEmbeds" | "auto_load_x_embeds" => Some("autoLoadXEmbeds"),
        "autoLoadYouTubeEmbeds" | "auto_load_youtube_embeds" | "autoLoadYoutubeEmbeds" => {
            Some("autoLoadYouTubeEmbeds")
        }
        "autoLoadMediaEmbeds" | "auto_load_media_embeds" => Some("autoLoadMediaEmbeds"),
        "autoLoadSocialEmbeds" | "auto_load_social_embeds" => Some("autoLoadSocialEmbeds"),
        "autoLoadLinkPreviews" | "auto_load_link_previews" => Some("autoLoadLinkPreviews"),
        "autoSaveLinksOffline" | "auto_save_links_offline" => Some("autoSaveLinksOffline"),
        "propertiesExpanded" | "properties_expanded" => Some("propertiesExpanded"),
        "vimMode" | "vim_mode" | "vim" => Some("vimMode"),
        "ocrEnabled" | "ocr_enabled" => Some("ocrEnabled"),
        "ocrFormats" | "ocr_formats" => Some("ocrFormats"),
        "ocrLanguages" | "ocr_languages" => Some("ocrLanguages"),
        "semanticModel" | "semantic_model" => Some("semanticModel"),
        "semanticAutoIndex" | "semantic_auto_index" => Some("semanticAutoIndex"),
        "whisperModel" | "whisper_model" => Some("whisperModel"),
        "whisperLanguage" | "whisper_language" => Some("whisperLanguage"),
        "whisperAutoTranscribe" | "whisper_auto_transcribe" => Some("whisperAutoTranscribe"),
        "whisperLiveDictation" | "whisper_live_dictation" => Some("whisperLiveDictation"),
        "extensionNotifications" | "extension_notifications" => Some("extensionNotifications"),
        "biometricUnlock" | "biometric_unlock" => Some("biometricUnlock"),
        "screenSecurity" | "screen_security" => Some("screenSecurity"),
        "backgroundLockMinutes" | "background_lock_minutes" => Some("backgroundLockMinutes"),
        "encryptionKeyTimeoutMinutes" | "encryption_key_timeout_minutes" => {
            Some("encryptionKeyTimeoutMinutes")
        }
        _ => None,
    }
}

/// Validates `{ key, value }` for `app set` against [`AppSettingsPatch`] and returns the
/// canonical key and patch payload `{ "patch": { key: value } }`.
pub fn parse_set_params(
    params: &serde_json::Value,
) -> Result<(&'static str, serde_json::Value), (String, String)> {
    let raw_key = params
        .get("key")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "set requires `key`".to_owned(),
            )
        })?;
    let value = params.get("value").cloned().ok_or_else(|| {
        (
            control_error::BAD_PARAMS.to_owned(),
            "set requires `value`".to_owned(),
        )
    })?;
    let Some(canonical) = canonical_setting_key(raw_key) else {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            format!("Unknown setting `{raw_key}`"),
        ));
    };
    let mut patch_obj = serde_json::Map::new();
    patch_obj.insert(canonical.to_owned(), value);
    let patch_val = serde_json::Value::Object(patch_obj);
    if let Err(err) = serde_json::from_value::<AppSettingsPatch>(patch_val.clone()) {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            format!("Invalid value for setting `{canonical}`: {err}"),
        ));
    }
    Ok((canonical, patch_val))
}

/// Formats `settings.get` (`AppSettingsSnapshot`) into the CLI's `{ settings: [...] }` list.
pub fn format_settings_response(snapshot: &serde_json::Value) -> serde_json::Value {
    struct EntryMeta {
        key: &'static str,
        group: &'static str,
        kind: &'static str,
        label: &'static str,
        options: &'static [&'static str],
    }
    const META: &[EntryMeta] = &[
        EntryMeta {
            key: "language",
            group: "general",
            kind: "enum",
            label: "Language",
            options: &["pl", "en", "de"],
        },
        EntryMeta {
            key: "themeMode",
            group: "appearance",
            kind: "enum",
            label: "Theme mode",
            options: &["system", "light", "dark"],
        },
        EntryMeta {
            key: "dark",
            group: "appearance",
            kind: "bool",
            label: "Dark theme",
            options: &[],
        },
        EntryMeta {
            key: "accent",
            group: "appearance",
            kind: "enum",
            label: "Accent color",
            options: &[
                "coral", "red", "blue", "green", "teal", "violet", "graphite", "custom",
            ],
        },
        EntryMeta {
            key: "customAccent",
            group: "appearance",
            kind: "string",
            label: "Custom accent color",
            options: &[],
        },
        EntryMeta {
            key: "lightSurface",
            group: "appearance",
            kind: "string",
            label: "Light surface",
            options: &[],
        },
        EntryMeta {
            key: "darkSurface",
            group: "appearance",
            kind: "string",
            label: "Dark surface",
            options: &[],
        },
        EntryMeta {
            key: "newLook",
            group: "appearance",
            kind: "bool",
            label: "New look",
            options: &[],
        },
        EntryMeta {
            key: "density",
            group: "appearance",
            kind: "enum",
            label: "Density",
            options: &["compact", "comfortable", "spacious"],
        },
        EntryMeta {
            key: "interfaceScale",
            group: "appearance",
            kind: "integer",
            label: "Interface scale",
            options: &[],
        },
        EntryMeta {
            key: "sidebarWidth",
            group: "appearance",
            kind: "integer",
            label: "Sidebar width",
            options: &[],
        },
        EntryMeta {
            key: "showAllFileTypes",
            group: "appearance",
            kind: "bool",
            label: "Show all file types",
            options: &[],
        },
        EntryMeta {
            key: "outlineStyle",
            group: "appearance",
            kind: "enum",
            label: "Outline style",
            options: &["dots", "lines"],
        },
        EntryMeta {
            key: "reduceMotion",
            group: "appearance",
            kind: "bool",
            label: "Reduce motion",
            options: &[],
        },
        EntryMeta {
            key: "uiFont",
            group: "appearance",
            kind: "string",
            label: "UI font",
            options: &[],
        },
        EntryMeta {
            key: "readingFont",
            group: "appearance",
            kind: "string",
            label: "Reading font",
            options: &[],
        },
        EntryMeta {
            key: "monoFont",
            group: "appearance",
            kind: "string",
            label: "Monospace font",
            options: &[],
        },
        EntryMeta {
            key: "defaultNoteMode",
            group: "editor",
            kind: "enum",
            label: "Default note mode",
            options: &["outline", "document"],
        },
        EntryMeta {
            key: "editorSourceMode",
            group: "editor",
            kind: "bool",
            label: "Editor source mode",
            options: &[],
        },
        EntryMeta {
            key: "editorFont",
            group: "editor",
            kind: "string",
            label: "Editor font",
            options: &[],
        },
        EntryMeta {
            key: "editorFontSize",
            group: "editor",
            kind: "integer",
            label: "Editor font size",
            options: &[],
        },
        EntryMeta {
            key: "editorLineSpacing",
            group: "editor",
            kind: "integer",
            label: "Editor line spacing",
            options: &[],
        },
        EntryMeta {
            key: "editorWidth",
            group: "editor",
            kind: "string",
            label: "Editor width",
            options: &[],
        },
        EntryMeta {
            key: "taskStatusHistory",
            group: "editor",
            kind: "bool",
            label: "Task status history",
            options: &[],
        },
        EntryMeta {
            key: "vimMode",
            group: "editor",
            kind: "bool",
            label: "Vim mode",
            options: &[],
        },
        EntryMeta {
            key: "wordCountShown",
            group: "editor",
            kind: "bool",
            label: "Show word count",
            options: &[],
        },
        EntryMeta {
            key: "typewriterScrolling",
            group: "editor",
            kind: "bool",
            label: "Typewriter scrolling",
            options: &[],
        },
        EntryMeta {
            key: "pictureFrames",
            group: "editor",
            kind: "bool",
            label: "Picture frames",
            options: &[],
        },
        EntryMeta {
            key: "lightPictureBacking",
            group: "editor",
            kind: "bool",
            label: "Light picture backing",
            options: &[],
        },
        EntryMeta {
            key: "codeLineNumbers",
            group: "editor",
            kind: "bool",
            label: "Code line numbers",
            options: &[],
        },
        EntryMeta {
            key: "webPicturesShown",
            group: "editor",
            kind: "bool",
            label: "Show remote web pictures",
            options: &[],
        },
        EntryMeta {
            key: "autoLoadXEmbeds",
            group: "editor",
            kind: "bool",
            label: "Auto-load embedded X posts",
            options: &[],
        },
        EntryMeta {
            key: "autoLoadYouTubeEmbeds",
            group: "editor",
            kind: "bool",
            label: "Auto-load embedded YouTube videos",
            options: &[],
        },
        EntryMeta {
            key: "autoLoadMediaEmbeds",
            group: "editor",
            kind: "bool",
            label: "Auto-load Vimeo, Spotify, SoundCloud, and Loom embeds",
            options: &[],
        },
        EntryMeta {
            key: "autoLoadSocialEmbeds",
            group: "editor",
            kind: "bool",
            label: "Auto-load Bluesky, Reddit, CodePen, and Figma embeds",
            options: &[],
        },
        EntryMeta {
            key: "autoLoadLinkPreviews",
            group: "editor",
            kind: "bool",
            label: "Auto-load rich link preview cards",
            options: &[],
        },
        EntryMeta {
            key: "autoSaveLinksOffline",
            group: "editor",
            kind: "bool",
            label: "Auto-save pasted and shared links offline",
            options: &[],
        },
        EntryMeta {
            key: "propertiesExpanded",
            group: "editor",
            kind: "bool",
            label: "Expand note properties",
            options: &[],
        },
        EntryMeta {
            key: "remindersEnabled",
            group: "reminders",
            kind: "bool",
            label: "Reminders enabled",
            options: &[],
        },
        EntryMeta {
            key: "snoozeMinutes",
            group: "reminders",
            kind: "integer",
            label: "Snooze minutes",
            options: &[],
        },
        EntryMeta {
            key: "alarmRingMinutes",
            group: "reminders",
            kind: "integer",
            label: "Alarm ring minutes",
            options: &[],
        },
        EntryMeta {
            key: "notifyMissed",
            group: "reminders",
            kind: "bool",
            label: "Notify missed reminders",
            options: &[],
        },
        EntryMeta {
            key: "backgroundCheckMinutes",
            group: "reminders",
            kind: "integer",
            label: "Background reminder check minutes",
            options: &[],
        },
        EntryMeta {
            key: "reminderSound",
            group: "reminders",
            kind: "object",
            label: "Reminder sound",
            options: &[],
        },
        EntryMeta {
            key: "alarmSound",
            group: "reminders",
            kind: "object",
            label: "Alarm sound",
            options: &[],
        },
        EntryMeta {
            key: "ocrEnabled",
            group: "search",
            kind: "bool",
            label: "Attachment OCR enabled",
            options: &[],
        },
        EntryMeta {
            key: "ocrFormats",
            group: "search",
            kind: "array",
            label: "Attachment OCR formats",
            options: &[],
        },
        EntryMeta {
            key: "ocrLanguages",
            group: "search",
            kind: "string",
            label: "Attachment OCR languages",
            options: &[],
        },
        EntryMeta {
            key: "semanticModel",
            group: "search",
            kind: "string",
            label: "Semantic search model",
            options: &[],
        },
        EntryMeta {
            key: "semanticAutoIndex",
            group: "search",
            kind: "bool",
            label: "Semantic search auto-index",
            options: &[],
        },
        EntryMeta {
            key: "whisperModel",
            group: "speech",
            kind: "string",
            label: "Whisper speech model",
            options: &[],
        },
        EntryMeta {
            key: "whisperLanguage",
            group: "speech",
            kind: "string",
            label: "Whisper speech language",
            options: &[],
        },
        EntryMeta {
            key: "whisperAutoTranscribe",
            group: "speech",
            kind: "bool",
            label: "Auto-transcribe audio recordings",
            options: &[],
        },
        EntryMeta {
            key: "whisperLiveDictation",
            group: "speech",
            kind: "bool",
            label: "Whisper live dictation",
            options: &[],
        },
        EntryMeta {
            key: "extensionNotifications",
            group: "extensions",
            kind: "bool",
            label: "Extension notifications",
            options: &[],
        },
        EntryMeta {
            key: "biometricUnlock",
            group: "security",
            kind: "bool",
            label: "Biometric unlock",
            options: &[],
        },
        EntryMeta {
            key: "screenSecurity",
            group: "security",
            kind: "enum",
            label: "Screen security",
            options: &["off", "whileLocked", "always"],
        },
        EntryMeta {
            key: "backgroundLockMinutes",
            group: "security",
            kind: "integer",
            label: "Background lock timeout minutes",
            options: &[],
        },
        EntryMeta {
            key: "encryptionKeyTimeoutMinutes",
            group: "security",
            kind: "integer",
            label: "Encryption key timeout minutes",
            options: &[],
        },
    ];

    let mut list = Vec::with_capacity(META.len());
    for meta in META {
        if let Some(value) = snapshot.get(meta.key) {
            let mut item = serde_json::Map::new();
            item.insert("key".to_owned(), serde_json::Value::from(meta.key));
            item.insert("scope".to_owned(), serde_json::Value::from("device"));
            item.insert("group".to_owned(), serde_json::Value::from(meta.group));
            item.insert("kind".to_owned(), serde_json::Value::from(meta.kind));
            item.insert("label".to_owned(), serde_json::Value::from(meta.label));
            item.insert("value".to_owned(), value.clone());
            if !meta.options.is_empty() {
                item.insert(
                    "options".to_owned(),
                    serde_json::Value::Array(
                        meta.options
                            .iter()
                            .map(|o| serde_json::Value::from(*o))
                            .collect(),
                    ),
                );
            }
            list.push(serde_json::Value::Object(item));
        }
    }
    serde_json::json!({ "settings": list })
}
