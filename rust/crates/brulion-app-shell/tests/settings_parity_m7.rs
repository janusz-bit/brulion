//! Integration tests for Milestone 7 Settings, Themes, Layout DSL, Extension Source & Media Models.

use std::sync::Arc;

use brulion_app_shell::{
    AccentName, AppSettingsSnapshot, AppShell, ExtensionApprovalReviewResult,
    ExtensionSourceResult, FlashcardsSettingsDto, HotkeysListResult, JournalListResult,
    MediaModelsStatusResult, NoteMode, PeriodicListResult, ScreenSecurityMode, ShellConfig,
    TabsState, ThemeMode, ThemeResponse, TreeListResult, UiDensity, UiLayoutSnapshot,
    VaultConfigDto,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

fn make_shell() -> AppShell {
    let fs = Arc::new(MemFs::new());
    let dt = jiff::civil::date(2026, 12, 9).at(10, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_810_400_000));
    let mut shell = AppShell::new(fs, clock, ShellConfig::default());
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "Test Vault", "path": "/vault-m7" }),
        )
        .expect("create vault");
    let _ = shell.drain_events();
    shell
}

#[test]
fn vault_config_get_set_validates_formats_and_mirrors_obsidian() {
    let mut shell = make_shell();
    let initial: VaultConfigDto =
        serde_json::from_value(shell.handle_rpc("vault.getConfig", json!({})).unwrap()).unwrap();
    assert_eq!(initial.journals_folder, "journals");
    assert_eq!(initial.journal_file_format, "yyyy-MM-dd");
    assert_eq!(initial.week_starts_on, 1);
    assert_eq!(initial.journal_mode, NoteMode::Outline);
    assert_eq!(initial.page_mode, NoteMode::Document);
    assert!(!initial.journal_preview.is_empty());
    assert!(!initial.weekly_preview.is_empty());
    assert!(!initial.monthly_preview.is_empty());

    let updated: VaultConfigDto = serde_json::from_value(
        shell
            .handle_rpc(
                "vault.setConfig",
                json!({
                    "journalsFolder": "daily",
                    "journalFileFormat": "yyyy/MM/yyyy-MM-dd",
                    "templatesFolder": "tpl",
                    "attachmentsFolder": "media",
                    "newPagesFolder": "notes",
                    "defaultReminderTime": "08:30",
                    "weekStartsOn": 7,
                    "journalMode": "document",
                    "pageMode": "outline",
                    "saveObsidianSettings": true,
                    "followsOutsideLinks": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(updated.journals_folder, "daily");
    assert_eq!(updated.templates_folder, "tpl");
    assert_eq!(updated.attachments_folder, "media");
    assert_eq!(updated.new_pages_folder, "notes");
    assert_eq!(updated.default_reminder_time, "08:30");
    assert_eq!(updated.week_starts_on, 7);
    assert_eq!(updated.journal_mode, NoteMode::Document);
    assert_eq!(updated.page_mode, NoteMode::Outline);
    assert!(updated.save_obsidian_settings);
    assert!(updated.follows_outside_links);
    assert!(updated.journal_preview.starts_with("daily/"));

    // Invalid format produces warning and keeps previous valid value.
    let warned: VaultConfigDto = serde_json::from_value(
        shell
            .handle_rpc(
                "vault.setConfig",
                json!({ "journalFileFormat": "yyyy", "defaultReminderTime": "99:99" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(warned.journal_file_format, "yyyy/MM/yyyy-MM-dd");
    assert_eq!(warned.default_reminder_time, "08:30");
    assert_eq!(warned.warnings.len(), 2);
}

#[test]
fn themes_surfaces_custom_accent_and_reset_look_work_end_to_end() {
    let mut shell = make_shell();
    let custom: ThemeResponse = serde_json::from_value(
        shell
            .handle_rpc(
                "theme.setAppearance",
                json!({
                    "themeMode": "light",
                    "lightSurface": "paper",
                    "accent": "custom",
                    "customAccent": "#2b6cb0",
                    "interfaceScale": 110,
                    "density": "compact",
                    "uiFont": "Inter",
                    "readingFont": "Newsreader",
                    "monoFont": "JetBrains Mono"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!custom.dark);
    assert_eq!(custom.theme_mode, ThemeMode::Light);
    assert_eq!(custom.light_surface, "paper");
    assert!(!custom.new_look);
    assert_eq!(custom.accent, AccentName::Custom);
    assert_eq!(custom.custom_accent, "#2b6cb0");
    assert_eq!(custom.interface_scale, 110);
    assert_eq!(custom.density, UiDensity::Compact);
    assert_eq!(custom.ui_font, "Inter");
    assert_eq!(custom.reading_font, "Newsreader");
    assert_eq!(custom.mono_font, "JetBrains Mono");
    assert!(custom.accent_contrast.unwrap_or(0.0) >= 4.5);

    let reset: ThemeResponse =
        serde_json::from_value(shell.handle_rpc("theme.resetLook", json!({})).unwrap()).unwrap();
    assert!(reset.dark);
    assert_eq!(reset.theme_mode, ThemeMode::System);
    assert!(reset.new_look);
    assert_eq!(reset.dark_surface, "nocny2");
    assert_eq!(reset.light_surface, "papier2");
    assert_eq!(reset.accent, AccentName::Coral);
    assert_eq!(reset.interface_scale, 100);
    assert_eq!(reset.density, UiDensity::Comfortable);
    assert!(reset.ui_font.is_empty());

    // System mode preserves `ThemeMode::System` when syncing resolved OS light/dark state,
    // while toggling `dark` without `themeMode` switches explicitly to Light/Dark.
    let sys_light: ThemeResponse = serde_json::from_value(
        shell
            .handle_rpc(
                "theme.setAppearance",
                json!({ "themeMode": "system", "dark": false }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(sys_light.theme_mode, ThemeMode::System);
    assert!(!sys_light.dark);

    let explicit_dark: ThemeResponse = serde_json::from_value(
        shell
            .handle_rpc("theme.setAppearance", json!({ "dark": true }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(explicit_dark.theme_mode, ThemeMode::Dark);
    assert!(explicit_dark.dark);
}

#[test]
fn settings_editor_media_privacy_and_flashcards_full_roundtrip() {
    let mut shell = make_shell();
    let updated: AppSettingsSnapshot = serde_json::from_value(
        shell
            .handle_rpc(
                "settings.set",
                json!({
                    "patch": {
                        "editorSourceMode": true,
                        "editorFont": "IBM Plex Sans",
                        "editorFontSize": 18,
                        "editorLineSpacing": 180,
                        "editorWidth": "wide",
                        "taskStatusHistory": false,
                        "wordCountShown": false,
                        "typewriterScrolling": true,
                        "pictureFrames": false,
                        "lightPictureBacking": true,
                        "codeLineNumbers": false,
                        "webPicturesShown": false,
                        "propertiesExpanded": true,
                        "vimMode": true,
                        "ocrEnabled": true,
                        "ocrFormats": ["png", "pdf", "jpeg"],
                        "ocrLanguages": "pol+eng+deu",
                        "semanticModel": "multilingual-e5-small-q4",
                        "semanticAutoIndex": false,
                        "whisperModel": "medium",
                        "whisperLanguage": "pl",
                        "whisperAutoTranscribe": true,
                        "whisperLiveDictation": true,
                        "extensionNotifications": false,
                        "biometricUnlock": true,
                        "screenSecurity": "always",
                        "backgroundLockMinutes": 5,
                        "encryptionKeyTimeoutMinutes": -1
                    }
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(updated.editor_source_mode);
    assert_eq!(updated.editor_font, "IBM Plex Sans");
    assert_eq!(updated.editor_font_size, 18);
    assert_eq!(updated.editor_line_spacing, 180);
    assert_eq!(updated.editor_width, "wide");
    assert!(!updated.task_status_history);
    assert!(updated.typewriter_scrolling);
    assert!(updated.light_picture_backing);
    assert!(updated.vim_mode);
    assert!(updated.ocr_enabled);
    assert_eq!(updated.ocr_formats, vec!["png", "pdf", "jpg"]);
    assert_eq!(updated.semantic_model, "multilingual-e5-small-q4");
    assert_eq!(updated.whisper_model, "medium");
    assert!(!updated.extension_notifications);
    assert!(updated.biometric_unlock);
    assert_eq!(updated.screen_security, ScreenSecurityMode::Always);
    assert_eq!(updated.background_lock_minutes, 5);
    assert_eq!(updated.encryption_key_timeout_minutes, -1);

    let fc: FlashcardsSettingsDto = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.saveSettings",
                json!({
                    "multilineEndMarker": "---",
                    "openRandomNote": true,
                    "reviewTags": ["review", "study"],
                    "tagsToIgnore": ["draft"],
                    "noteTagsToIgnore": ["archive"],
                    "foldersToIgnore": ["templates", "assets"],
                    "clozePatterns": ["{{c1::answer}}"],
                    "baseEase": 270,
                    "easyBonus": 1.5,
                    "lapsesIntervalChange": 0.4,
                    "maxNoteInterval": 1825,
                    "loadBalance": false
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(fc.multiline_end_marker, "---");
    assert!(fc.open_random_note);
    assert_eq!(fc.review_tags, vec!["review", "study"]);
    assert_eq!(fc.tags_to_ignore, vec!["draft"]);
    assert_eq!(fc.note_tags_to_ignore, vec!["archive"]);
    assert_eq!(fc.folders_to_ignore, vec!["templates", "assets"]);
    assert_eq!(fc.cloze_patterns, vec!["{{c1::answer}}"]);
    assert_eq!(fc.base_ease, 270);
    assert!((fc.easy_bonus - 1.5).abs() < 1e-6);
    assert!((fc.lapses_interval_change - 0.4).abs() < 1e-6);
    assert_eq!(fc.max_note_interval, 1825);
    assert!(!fc.load_balance);
}

#[test]
fn layout_extensions_source_hotkeys_reset_and_media_models_work() {
    let mut shell = make_shell();

    // Layout set & reset
    let layout: UiLayoutSnapshot = serde_json::from_value(
        shell
            .handle_rpc(
                "layout.set",
                json!({
                    "sidebarHidden": true,
                    "railExpands": true,
                    "tabBar": false,
                    "bottomNavTabs": ["journals", "tasks", "calendar"]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(layout.sidebar_hidden);
    assert!(layout.rail_expands);
    assert!(!layout.tab_bar);
    assert_eq!(
        layout.bottom_nav_tabs,
        vec!["journals", "tasks", "calendar"]
    );

    let reset_layout: UiLayoutSnapshot =
        serde_json::from_value(shell.handle_rpc("layout.reset", json!({})).unwrap()).unwrap();
    assert!(!reset_layout.sidebar_hidden);
    assert!(reset_layout.tab_bar);
    assert_eq!(reset_layout.bottom_nav_tabs.len(), 5);

    // Extension source edit & restore built-in (built-ins are compiled WASM with no embedded Luau source)
    let orig: ExtensionSourceResult = serde_json::from_value(
        shell
            .handle_rpc("extensions.getSource", json!({ "id": "nawyki" }))
            .unwrap(),
    )
    .unwrap();
    assert!(orig.built_in);
    assert!(!orig.customized);
    assert!(orig.source.is_empty());
    assert!(orig.default_source.is_empty());

    let clean_review: ExtensionApprovalReviewResult = serde_json::from_value(
        shell
            .handle_rpc("extensions.approvalReview", json!({ "id": "nawyki" }))
            .unwrap(),
    )
    .unwrap();
    assert!(clean_review.approved);

    let edited: ExtensionSourceResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.saveSource",
                json!({ "id": "nawyki", "source": "-- custom habits\nreturn {}" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(edited.customized);
    assert!(edited.source.contains("custom habits"));

    let restored: ExtensionSourceResult = serde_json::from_value(
        shell
            .handle_rpc("extensions.restoreBuiltIn", json!({ "id": "nawyki" }))
            .unwrap(),
    )
    .unwrap();
    assert!(!restored.customized);
    assert!(restored.source.is_empty());
    assert_eq!(restored.source, orig.default_source);

    // Hotkeys resetAll
    shell
        .handle_rpc(
            "hotkeys.set",
            json!({ "commandId": "new-page", "keys": "Ctrl+Alt+N" }),
        )
        .unwrap();
    let cleared: HotkeysListResult =
        serde_json::from_value(shell.handle_rpc("hotkeys.resetAll", json!({})).unwrap()).unwrap();
    assert!(cleared.bindings.is_empty());

    // Media models status & actions
    let status: MediaModelsStatusResult = serde_json::from_value(
        shell
            .handle_rpc(
                "media.modelAction",
                json!({ "kind": "semantic", "modelId": "bge-small-en-v1.5-q4", "action": "download" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        status
            .semantic_models
            .iter()
            .any(|m| m.id == "bge-small-en-v1.5-q4" && m.installed)
    );
}

#[test]
fn settings_language_switch_relocalizes_tabs_periodic_labels_and_backend_slices() {
    let mut shell = make_shell();

    // Open a destination tab (Settings) and a custom page tab alongside default Journal tab.
    shell
        .handle_rpc(
            "tabs.open",
            json!({ "target": { "destination": "settings" } }),
        )
        .unwrap();
    let created_page = shell
        .handle_rpc("page.create", json!({ "title": "My Custom Note" }))
        .unwrap();
    let page_id = created_page["id"].as_str().unwrap().to_string();
    shell
        .handle_rpc(
            "tabs.open",
            json!({ "target": { "destination": "page", "pageId": page_id } }),
        )
        .unwrap();

    // Switch Polish -> English
    shell
        .handle_rpc("settings.set", json!({ "patch": { "language": "en" } }))
        .unwrap();

    let tabs_en: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    let titles_en: Vec<&str> = tabs_en.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles_en, vec!["Journal", "Settings", "My Custom Note"]);

    let periodic_en: PeriodicListResult =
        serde_json::from_value(shell.handle_rpc("periodic.list", json!({})).unwrap()).unwrap();
    assert_eq!(periodic_en.current_weekly.label, "Week 50 (Dec 7–13, 2026)");
    assert_eq!(periodic_en.current_monthly.label, "December 2026");

    // Switch English -> German
    shell
        .handle_rpc("settings.set", json!({ "patch": { "language": "de" } }))
        .unwrap();

    let tabs_de: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    let titles_de: Vec<&str> = tabs_de.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(
        titles_de,
        vec!["Tagebuch", "Einstellungen", "My Custom Note"]
    );

    let periodic_de: PeriodicListResult =
        serde_json::from_value(shell.handle_rpc("periodic.list", json!({})).unwrap()).unwrap();
    assert_eq!(
        periodic_de.current_weekly.label,
        "Woche 50 (7.–13. Dez. 2026)"
    );
    assert_eq!(periodic_de.current_monthly.label, "Dezember 2026");

    let tree_de: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    assert!(tree_de.folders.iter().any(|f| f.name == "Seiten"));

    let journal_de: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    assert!(
        journal_de
            .days
            .iter()
            .any(|d| d.is_today && d.heading.contains("Dezember 2026"))
    );

    // Switch German -> Polish
    shell
        .handle_rpc("settings.set", json!({ "patch": { "language": "pl" } }))
        .unwrap();

    let tabs_pl: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    let titles_pl: Vec<&str> = tabs_pl.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles_pl, vec!["Dziennik", "Ustawienia", "My Custom Note"]);

    let periodic_pl: PeriodicListResult =
        serde_json::from_value(shell.handle_rpc("periodic.list", json!({})).unwrap()).unwrap();
    assert_eq!(
        periodic_pl.current_weekly.label,
        "Tydzień 50 (7–13 grudnia 2026)"
    );
    assert_eq!(periodic_pl.current_monthly.label, "Grudzień 2026");
}

#[test]
fn tabs_open_replace_updates_unpinned_active_tab_and_respects_pinned_and_duplicates() {
    let mut shell = make_shell();

    let created = shell
        .handle_rpc("page.create", json!({ "title": "Żółty plan ąę" }))
        .unwrap();
    let page_id = created["id"].as_str().unwrap().to_string();

    // Initial state: single default Journal tab.
    let initial: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    assert_eq!(initial.tabs.len(), 1);
    let first_tab_id = initial.active_tab_id.clone();

    // 1. replace: true on an unpinned active tab replaces target + title in place and keeps its id.
    let replaced: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.open",
                json!({
                    "target": { "destination": "tasks" },
                    "replace": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(replaced.tabs.len(), 1);
    assert_eq!(replaced.active_tab_id, first_tab_id);
    assert_eq!(replaced.tabs[0].id, first_tab_id);
    assert_eq!(replaced.tabs[0].title, "Zadania");
    assert_eq!(
        replaced.tabs[0].target.destination,
        brulion_app_shell::DestinationKind::Tasks
    );

    // Replace again with a page containing Polish diacritics.
    let replaced_page: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.open",
                json!({
                    "target": { "destination": "page", "pageId": page_id },
                    "replace": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(replaced_page.tabs.len(), 1);
    assert_eq!(replaced_page.active_tab_id, first_tab_id);
    assert_eq!(replaced_page.tabs[0].id, first_tab_id);
    assert_eq!(replaced_page.tabs[0].title, "Żółty plan ąę");
    assert_eq!(
        replaced_page.tabs[0].target.page_id.as_deref(),
        Some(page_id.as_str())
    );

    // 2. replace omitted pushes a new tab (existing behaviour).
    let with_calendar: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.open",
                json!({ "target": { "destination": "calendar" } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(with_calendar.tabs.len(), 2);
    let calendar_tab_id = with_calendar.active_tab_id.clone();
    assert_ne!(calendar_tab_id, first_tab_id);

    // 3. replace: false also pushes a new tab (existing behaviour).
    let with_search: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.open",
                json!({
                    "target": { "destination": "search" },
                    "replace": false
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(with_search.tabs.len(), 3);
    let search_tab_id = with_search.active_tab_id.clone();
    assert_ne!(search_tab_id, calendar_tab_id);

    // 4. replace: true when another tab already shows the same target activates that existing tab
    //    and leaves the previously active tab untouched.
    let activated_existing: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.open",
                json!({
                    "target": { "destination": "calendar" },
                    "replace": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(activated_existing.tabs.len(), 3);
    assert_eq!(activated_existing.active_tab_id, calendar_tab_id);
    assert!(activated_existing.tabs.iter().any(|t| t.id == search_tab_id
        && t.target.destination == brulion_app_shell::DestinationKind::Search));

    // 5. replace: true when the active tab is pinned leaves the pinned tab intact and opens a new tab.
    let pinned_state: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.pin",
                json!({ "tabId": calendar_tab_id, "pinned": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(pinned_state.active_tab_id, calendar_tab_id);
    assert_eq!(
        pinned_state
            .tabs
            .iter()
            .find(|t| t.id == calendar_tab_id)
            .unwrap()
            .pinned,
        Some(true)
    );

    let after_pinned_replace: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.open",
                json!({
                    "target": { "destination": "settings" },
                    "replace": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(after_pinned_replace.tabs.len(), 4);
    assert_ne!(after_pinned_replace.active_tab_id, calendar_tab_id);
    assert_eq!(
        after_pinned_replace
            .tabs
            .iter()
            .find(|t| t.id == calendar_tab_id)
            .unwrap()
            .target
            .destination,
        brulion_app_shell::DestinationKind::Calendar
    );
    let active_settings = after_pinned_replace
        .tabs
        .iter()
        .find(|t| t.id == after_pinned_replace.active_tab_id)
        .unwrap();
    assert_eq!(
        active_settings.target.destination,
        brulion_app_shell::DestinationKind::Settings
    );
}

#[test]
fn builtin_approval_review_requires_review_for_unapproved_override() {
    let fs = Arc::new(MemFs::new());
    let dt = jiff::civil::date(2026, 12, 9).at(10, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_810_400_000));
    let mut shell = AppShell::new(fs.clone(), clock, ShellConfig::default());
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "Test Vault", "path": "/vault-override" }),
        )
        .expect("create vault");

    // Clean built-in WASM extension with no override file needs no review.
    let clean: ExtensionApprovalReviewResult = serde_json::from_value(
        shell
            .handle_rpc("extensions.approvalReview", json!({ "id": "nawyki" }))
            .unwrap(),
    )
    .unwrap();
    assert!(clean.approved);
    assert!(!clean.before);
    assert!(clean.builtin.is_empty());

    // An unapproved `.brulion/extensions/nawyki.luau` override written externally MUST require review.
    fs.write_file(
        "/vault-override/.brulion/extensions/nawyki.luau",
        b"-- synced override\nreturn {}",
        None,
    );
    let review: ExtensionApprovalReviewResult = serde_json::from_value(
        shell
            .handle_rpc("extensions.approvalReview", json!({ "id": "nawyki" }))
            .unwrap(),
    )
    .unwrap();
    assert!(!review.approved);
    assert!(!review.before);
    assert!(!review.builtin.is_empty());
    assert!(review.added > 0);
}
