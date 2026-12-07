//! Port of `tests/app/shell/tst_settings.cpp`: defaults, validation, Polish diacritics,
//! persistence across INI reloads, layout language, bottomNav & editorWidth migrations, focus &
//! stats, shortcuts, appearance edits, newLook, per-notebook Nextcloud sync + 0.3.0 shared +
//! 0.3.1–0.3.5 legacy hash migration + symlinks, device folder links, intro, recent vaults,
//! password/MCP secret files (including owner-only Unix permissions), ACP agents, and recent
//! searches.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_app_settings::{
    AppSettings, DeviceFolderLink, FlashcardsSettings, MAX_RECENT_VAULTS, MemoryEnv, MemorySecrets,
    MemorySettings, SettingValue, SettingsEvent, SettingsStore, SharedEnv, SharedSecrets,
    SharedSettings, StdSecrets, nextcloud_remote, nextcloud_remote_folder,
};
use jiff::civil::{Date, DateTime, Time};

const SERVER: &str = "https://chmura.example.pl";

fn remote_of(folder: &str) -> String {
    format!("jan@https://chmura.example.pl/remote.php/dav/files/jan/{folder}")
}

fn sv(s: &str) -> SettingValue {
    SettingValue::String(s.to_owned())
}

fn sv_list(items: &[&str]) -> SettingValue {
    SettingValue::StringList(items.iter().map(|s| (*s).to_owned()).collect())
}

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn count_event(events: &[SettingsEvent], target: &SettingsEvent) -> usize {
    events.iter().filter(|e| *e == target).count()
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-app-settings-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path_str(&self) -> String {
        self.path.to_string_lossy().replace('\\', "/")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn make_shared() -> (SharedSettings, SharedSecrets, SharedEnv) {
    (
        SharedSettings::new(),
        SharedSecrets::new("/app-data"),
        SharedEnv::new(),
    )
}

fn open_shared(store: &SharedSettings, secrets: &SharedSecrets, env: &SharedEnv) -> AppSettings {
    AppSettings::new(
        Box::new(store.clone()),
        Box::new(secrets.clone()),
        Box::new(env.clone()),
    )
}

fn old_settings(
    current: &str,
    enabled: Option<bool>,
    folder: Option<&str>,
) -> (SharedSettings, SharedSecrets, SharedEnv) {
    let (store, secrets, env) = make_shared();
    store.with_lock(|m| {
        if let Some(en) = enabled {
            m.set("sync/nextcloud/enabled", SettingValue::Bool(en));
        }
        if let Some(f) = folder {
            m.set("sync/nextcloud/folder", sv(f));
        }
        m.set("sync/nextcloud/url", sv(SERVER));
        m.set("sync/nextcloud/user", sv("jan"));
        if !current.is_empty() {
            m.set("vaults/current", sv(current));
        }
    });
    (store, secrets, env)
}

#[test]
fn save_memory() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(!s.save_memory());
        s.set_save_memory(true);
        s.set_save_memory(true);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::SaveMemoryChanged),
            1
        );
    }
    let again = open_shared(&store, &secrets, &env);
    assert!(again.save_memory());
}

#[test]
fn atrament_paused_draws_with_qt() {
    assert!(AppSettings::atrament_paused());
    let (store, secrets, env) = make_shared();
    store.with_lock(|m| {
        m.set("views/atrament", SettingValue::Bool(true));
        m.set("editor/atrament", SettingValue::Bool(true));
        m.set("code/terminalAtrament", SettingValue::Bool(true));
    });
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(!s.views_atrament());
        assert!(!s.editor_atrament());
        assert!(!s.terminal_atrament());
        s.set_views_atrament(false);
        s.set_editor_atrament(true);
        s.set_terminal_atrament(true);
        assert!(!s.views_atrament() && !s.editor_atrament() && !s.terminal_atrament());
        assert!(s.take_events().is_empty());
    }
    assert!(!AppSettings::in_memory().views_atrament());
    // Stored values are preserved untouched for when Atrament resumes.
    assert_eq!(
        store.with_lock(|m| m.get("views/atrament").map(|v| v.to_bool_qt(false))),
        Some(true)
    );
}

#[test]
fn defaults() {
    let s = AppSettings::in_memory();
    assert_eq!(s.theme_mode(), "system");
    assert_eq!(s.language(), "en");
    assert!(!s.intro_done());
    assert!(s.new_notebook_config().is_empty());
    assert_eq!(s.font_scale(), 1.0);
    assert_eq!(s.interface_scale(), 0.0);
    assert_eq!(s.editor_font(), "sans");
    assert_eq!(s.editor_font_size(), 16);
    assert_eq!(s.editor_width(), 680);
    assert!(!s.editor_source_mode());
    assert!(s.current_vault().is_empty());
    assert!(s.recent_vaults().is_empty());
    assert!(s.close_to_tray());
    assert_eq!(s.tray_click(), "calendar");
    assert_eq!(s.tray_click(), AppSettings::default_tray_click());
    assert!(s.reminders_enabled());
    assert_eq!(s.snooze_minutes(), 10);
    assert_eq!(s.alarm_ring_minutes(), 10);
    assert!(!s.nextcloud_enabled());
    assert_eq!(s.nextcloud_folder(), "Brulion");
    assert_eq!(s.sync_interval_minutes(), 15);
    assert!(!s.has_nextcloud_password());
    assert_eq!(s.accent_color(), "coral");
    assert_eq!(s.custom_accent(), "");
    assert_eq!(s.light_surface(), "paper");
    assert_eq!(s.dark_surface(), "graphite");
    assert_eq!(s.ui_font_family(), "");
    assert_eq!(s.editor_font_family(), "");
    assert_eq!(s.editor_mono_family(), "");
    assert_eq!(s.editor_line_spacing(), "normal");
    assert_eq!(s.density(), "comfortable");
    assert!(s.sidebar_hidden().is_empty());
    assert_eq!(
        s.sidebar_sections(),
        svec(&["pages", "favorites", "recent"])
    );
    assert_eq!(
        s.bottom_nav_tabs(),
        svec(&["journals", "allPages", "search", "tasks", "calendar"])
    );
    assert!(s.rail_expands());
    assert!(!s.task_status_history());
    assert!(!s.follows_outside_links());
}

#[test]
fn gym_is_off_until_switched_on() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(!s.gym_enabled());
        assert_eq!(s.enabled_extensions(), svec(&["nawyki", "fiszki"]));
        s.set_gym_enabled(true);
        s.set_gym_enabled(true);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::GymEnabledChanged),
            1
        );
        assert_eq!(
            s.enabled_extensions(),
            svec(&["silownia", "nawyki", "fiszki"])
        );
        assert!(AppSettings::sidebar_items().contains(&"gym".to_owned()));
        assert!(AppSettings::bottom_nav_views().contains(&"gym".to_owned()));
    }
    let again = open_shared(&store, &secrets, &env);
    assert!(again.gym_enabled());
}

#[test]
fn habits_are_on_until_switched_off() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(s.habits_enabled());
        s.set_habits_enabled(false);
        s.set_habits_enabled(false);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::HabitsEnabledChanged),
            1
        );
        assert_eq!(s.enabled_extensions(), svec(&["fiszki"]));
        assert!(AppSettings::sidebar_items().contains(&"habits".to_owned()));
    }
    let mut again = open_shared(&store, &secrets, &env);
    assert!(!again.habits_enabled());
    again.set_habits_enabled(true);
    assert_eq!(again.enabled_extensions(), svec(&["nawyki", "fiszki"]));
}

#[test]
fn flashcards() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(s.flashcards_enabled());
        assert_eq!(s.flashcards_new_per_day(), 20);
        assert_eq!(s.flashcards_retention(), 90);
        assert_eq!(s.flashcards_tags(), "flashcards, fiszki");

        s.set_flashcards_new_per_day(50);
        s.set_flashcards_new_per_day(50);
        s.set_flashcards_retention(120);
        s.set_flashcards_tags("  fiszki,   słówka ");
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::FlashcardsSettingsChanged),
            3
        );
        assert_eq!(s.flashcards_retention(), 99);
        assert_eq!(
            s.flashcards_settings(),
            FlashcardsSettings {
                tags: "fiszki, słówka".to_owned(),
                new_per_day: 50,
                retention: 0.99,
                type_answer: false,
            }
        );
        assert!(!s.flashcards_type_answer());
        s.set_flashcards_type_answer(true);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::FlashcardsSettingsChanged),
            1
        );
        assert!(s.flashcards_settings().type_answer);
        s.set_flashcards_tags("   ");
        assert_eq!(s.flashcards_tags(), "flashcards, fiszki");
        s.set_flashcards_enabled(false);
        assert!(!s.enabled_extensions().contains(&"fiszki".to_owned()));
        assert!(AppSettings::sidebar_items().contains(&"flashcards".to_owned()));
        assert!(AppSettings::bottom_nav_views().contains(&"flashcards".to_owned()));
    }
    let again = open_shared(&store, &secrets, &env);
    assert!(!again.flashcards_enabled());
    assert_eq!(again.flashcards_new_per_day(), 50);
}

#[test]
fn the_model_on_the_device() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.ai_provider(), "anthropic");
        assert_eq!(s.ai_local_model(), "");
        s.set_ai_provider("local");
        assert_eq!(s.ai_provider(), "local");
        s.set_ai_local_model("lfm3-1.7b");
        assert_eq!(s.ai_local_model(), "lfm3-1.7b");
        assert_eq!(count_event(&s.take_events(), &SettingsEvent::AiChanged), 2);
        s.set_ai_local_model("lfm3-1.7b");
        assert_eq!(count_event(&s.take_events(), &SettingsEvent::AiChanged), 0);
        s.set_ai_model("claude-haiku-5-5");
        assert_eq!(s.ai_local_model(), "lfm3-1.7b");
    }
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.ai_provider(), "local");
        assert_eq!(s.ai_local_model(), "lfm3-1.7b");
        assert_eq!(s.ai_model(), "claude-haiku-5-5");
        s.set_ai_local_model("gpt-9");
        assert_eq!(s.ai_local_model(), "");
        s.set_ai_provider("skynet");
        assert_eq!(s.ai_provider(), "anthropic");
    }
    store.with_lock(|m| {
        m.set("ai/localModel", sv("a-model-of-tomorrow"));
        m.set("ai/provider", sv("local"));
    });
    let s = open_shared(&store, &secrets, &env);
    assert_eq!(s.ai_provider(), "local");
    assert_eq!(s.ai_local_model(), "");
}

#[test]
fn the_chats_notifications() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.ai_chat_notify(), "background");
        s.set_ai_chat_notify("always");
        assert_eq!(s.ai_chat_notify(), "always");
        s.set_ai_chat_notify("always");
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::AiChatNotifyChanged),
            1
        );
    }
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.ai_chat_notify(), "always");
        s.set_ai_chat_notify("never");
        assert_eq!(s.ai_chat_notify(), "never");
        s.set_ai_chat_notify("czasem");
        assert_eq!(s.ai_chat_notify(), "background");
    }
    store.with_lock(|m| m.set("ai/chatNotify", sv("głośno")));
    let s = open_shared(&store, &secrets, &env);
    assert_eq!(s.ai_chat_notify(), "background");
}

#[test]
fn the_chats_auto_archive() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.ai_chat_auto_archive(), "never");
        assert_eq!(s.ai_chat_auto_archive_days(), 0);
        s.set_ai_chat_auto_archive("7");
        s.set_ai_chat_auto_archive("7");
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::AiChatAutoArchiveChanged),
            1
        );
        assert_eq!(s.ai_chat_auto_archive_days(), 7);
    }
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.ai_chat_auto_archive(), "7");
        s.set_ai_chat_auto_archive("30");
        assert_eq!(s.ai_chat_auto_archive_days(), 30);
        s.set_ai_chat_auto_archive("2");
        assert_eq!(s.ai_chat_auto_archive(), "never");
    }
    store.with_lock(|m| m.set("ai/chatAutoArchive", sv("tydzień")));
    let s = open_shared(&store, &secrets, &env);
    assert_eq!(s.ai_chat_auto_archive_days(), 0);
}

#[test]
fn layout_as_text() {
    let (store, secrets, env) = make_shared();
    let mut s = open_shared(&store, &secrets, &env);
    assert_eq!(
        s.layout_text(),
        "#rail(journals, calendar, tasks, |, habits, gym, flashcards, |, allPages, tags, graph, |, search)\n\
         #panel(pages, favorites, recent)\n\
         #bottom(journals, allPages, search, tasks, calendar)\n\
         #tabs(bar)\n\
         #more(favorite, rename, move, history, find, replace, newTab, newWindow, splitView, \
         sidePanel, otherApp, reveal, qrCode, pictureText, addProperty, ignoreTasks, noteMode, \
         noteOptions, notifications, importNotes, trash)\n"
    );
    assert_eq!(s.rail_views()[0], "code");
    assert_eq!(s.rail_group("journals"), 0);
    assert_eq!(s.rail_group("gym"), 1);
    assert_eq!(s.rail_group("search"), 3);

    let warnings = s.apply_layout_text(
        "// mój\n#rail(tasks, journals, |, search, -graph, żółw)\n\
         #panel(recent, -favorites)\n#bottom(tasks, journals, search, calendar, graph)\n",
    );
    assert_eq!(warnings, svec(&["line 2: “żółw” is no item of rail"]));
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::RailOrderChanged),
        1
    );
    assert_eq!(
        &s.rail_views()[..5],
        &svec(&["code", "tasks", "journals", "search", "graph"])[..]
    );
    assert_eq!(s.rail_group("tasks"), 0);
    assert_eq!(s.rail_group("search"), 1);
    assert_eq!(s.rail_group("calendar"), 2);
    assert!(s.sidebar_hidden().contains(&"graph".to_owned()));
    assert!(s.sidebar_hidden().contains(&"favorites".to_owned()));
    assert_eq!(
        &s.sidebar_sections()[..2],
        &svec(&["recent", "favorites"])[..]
    );
    assert_eq!(
        s.bottom_nav_tabs(),
        svec(&["tasks", "journals", "search", "calendar", "graph"])
    );
    assert!(
        s.layout_text()
            .starts_with("#rail(tasks, journals, |, search, -graph, |, calendar")
    );
    assert!(
        s.layout_text()
            .contains("#panel(recent, -favorites, pages)")
    );

    assert!(s.more_shown("qrCode"));
    assert!(
        s.apply_layout_text("#more(-qrCode, favorite, -history)")
            .is_empty()
    );
    assert!(!s.more_shown("qrCode") && !s.more_shown("history") && s.more_shown("favorite"));
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::MoreHiddenChanged),
        1
    );
    assert!(!s.layout_text().contains("history, -history"));
    assert!(s.layout_text().contains("move, -history, find"));
    assert!(!open_shared(&store, &secrets, &env).more_shown("qrCode"));
    assert!(s.apply_layout_text("#more(qrCode, history)").is_empty());
    assert!(s.more_shown("qrCode") && s.more_shown("history"));

    assert!(s.tab_bar());
    assert!(s.apply_layout_text("#tabs(-bar)").is_empty());
    assert!(!s.tab_bar());
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::TabBarChanged),
        1
    );
    assert!(s.layout_text().contains("#tabs(-bar)\n"));
    assert!(!open_shared(&store, &secrets, &env).tab_bar());
    assert!(s.apply_layout_text("#tabs(bar)").is_empty());
    assert!(s.tab_bar());

    assert!(s.apply_layout_text("#rail(graph)").is_empty());
    assert!(!s.sidebar_hidden().contains(&"graph".to_owned()));
    assert!(s.sidebar_hidden().contains(&"favorites".to_owned()));

    assert!(!s.layout_follows_notebook());
    s.set_layout_follows_notebook(true);
    s.set_layout_follows_notebook(true);
    assert_eq!(
        count_event(
            &s.take_events(),
            &SettingsEvent::LayoutFollowsNotebookChanged
        ),
        1
    );
    assert!(s.layout_follows_notebook());

    s.set_rail_order(&[]);
    assert_eq!(s.rail_group("gym"), 1);
}

#[test]
fn code_mode_settling() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.code_auto_settle(), "7");
        assert_eq!(s.code_auto_settle_days(), 7);
        assert_eq!(s.code_worktree_cleanup(), "never");
        s.set_code_auto_settle("never");
        s.set_code_auto_settle("never");
        s.set_code_worktree_cleanup("merged");
        s.set_code_worktree_cleanup("merged");
        let events = s.take_events();
        assert_eq!(
            count_event(&events, &SettingsEvent::CodeAutoSettleChanged),
            1
        );
        assert_eq!(
            count_event(&events, &SettingsEvent::CodeWorktreeCleanupChanged),
            1
        );
        assert_eq!(s.code_auto_settle_days(), 0);
    }
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.code_auto_settle(), "never");
        assert_eq!(s.code_worktree_cleanup(), "merged");
        s.set_code_worktree_cleanup("30");
        assert_eq!(s.code_worktree_cleanup(), "30");
        s.set_code_worktree_cleanup("po scaleniu");
        assert_eq!(s.code_worktree_cleanup(), "never");
        s.set_code_auto_settle("3");
        assert_eq!(s.code_auto_settle_days(), 3);
        assert_eq!(s.code_worktree_idle(), "never");
        let _ = s.take_events();
        s.set_code_worktree_idle("90");
        s.set_code_worktree_idle("90");
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::CodeWorktreeIdleChanged),
            1
        );
        assert_eq!(s.code_worktree_idle_days(), 90);
        s.set_code_worktree_idle("45");
        assert_eq!(s.code_worktree_idle(), "never");
        assert_eq!(s.code_worktree_idle_days(), 0);
    }
    store.with_lock(|m| m.set("code/autoSettle", sv("tydzień")));
    let s = open_shared(&store, &secrets, &env);
    assert_eq!(s.code_auto_settle_days(), 0);
}

#[test]
fn follows_outside_links_persists() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        s.set_follows_outside_links(true);
        s.set_follows_outside_links(true);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::FollowsOutsideLinksChanged),
            1
        );
    }
    {
        let mut again = open_shared(&store, &secrets, &env);
        assert!(again.follows_outside_links());
        again.set_follows_outside_links(false);
    }
    assert!(!open_shared(&store, &secrets, &env).follows_outside_links());
}

#[test]
fn recent_commands_persist() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(s.recent_commands().is_empty());
        for id in [
            "journal.today",
            "theme.toggle",
            "page.new",
            "go.tasks",
            "go.calendar",
            "go.search",
            "theme.toggle",
        ] {
            s.note_command_used(id);
        }
        s.note_command_used("  ");
        s.note_command_used("theme.toggle"); // already first: no change
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::RecentCommandsChanged),
            7
        );
    }
    assert_eq!(
        open_shared(&store, &secrets, &env).recent_commands(),
        svec(&[
            "theme.toggle",
            "go.search",
            "go.calendar",
            "go.tasks",
            "page.new"
        ])
    );
}

#[test]
fn task_status_history_persists() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        s.set_task_status_history(true);
        s.set_task_status_history(true);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::TaskStatusHistoryChanged),
            1
        );
    }
    assert!(open_shared(&store, &secrets, &env).task_status_history());
}

#[test]
fn persistence_and_ini_reload() {
    let (store, secrets, env) = make_shared();
    let other_tray = if AppSettings::default_tray_click() == "calendar" {
        "window"
    } else {
        "calendar"
    };
    {
        let mut s = open_shared(&store, &secrets, &env);
        s.set_current_vault("/home/łucja/Notatki");
        s.set_theme_mode("light");
        s.set_language("pl");
        s.set_font_scale(1.15);
        s.set_reduced_motion(true);
        s.set_editor_font("serif");
        s.set_editor_font_size(19);
        s.set_editor_width(0);
        s.set_editor_source_mode(true);
        s.set_close_to_tray(false);
        s.set_tray_click(other_tray);
        s.set_reminders_enabled(false);
        s.set_snooze_minutes(15);
        s.set_alarm_ring_minutes(5);
        s.set_notify_missed(false);
        s.set_nextcloud_enabled(true);
        s.set_nextcloud_url("https://chmura.example.pl/");
        s.set_nextcloud_user(" Łucja ");
        s.set_nextcloud_folder("/Notatki/Brulion/");
        s.set_sync_interval_minutes(30);
        s.set_value("views/tasks/showDone", SettingValue::Bool(true));
        s.set_accent_color("custom");
        s.set_custom_accent("#A1B2C3");
        s.set_light_surface("white");
        s.set_dark_surface("slate");
        s.set_ui_font_family("Łódź Sans");
        s.set_editor_font_family("Źródło Serif Pro");
        s.set_editor_mono_family("  Zażółć Mono  ");
        s.set_editor_line_spacing("relaxed");
        s.set_density("compact");
        s.set_sidebar_hidden(&svec(&["graph"]));
        s.set_bottom_nav_tabs(&svec(&["tags", "journals", "graph", "allPages"]));
        let _ = s.take_events();
        s.set_rail_expands(false);
        s.set_rail_expands(false);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::RailExpandsChanged),
            1
        );
    }
    // Simulate QSettings INI reload (typed values -> text, 1-element list -> plain string).
    let store = store.simulate_ini_reload();

    let s = open_shared(&store, &secrets, &env);
    assert_eq!(s.theme_mode(), "light");
    assert_eq!(s.language(), "pl");
    assert!((s.font_scale() - 1.15).abs() < 1e-9);
    assert!(s.reduced_motion());
    assert_eq!(s.editor_font(), "serif");
    assert_eq!(s.editor_font_size(), 19);
    assert_eq!(s.editor_width(), 0);
    assert!(s.editor_source_mode());
    assert!(!s.close_to_tray());
    assert_eq!(s.tray_click(), other_tray);
    assert!(!s.reminders_enabled());
    assert_eq!(s.snooze_minutes(), 15);
    assert_eq!(s.alarm_ring_minutes(), 5);
    assert!(!s.notify_missed());
    assert!(s.nextcloud_enabled());
    assert_eq!(s.nextcloud_url(), "https://chmura.example.pl");
    assert_eq!(s.nextcloud_user(), "Łucja");
    assert_eq!(s.nextcloud_folder(), "Notatki/Brulion");
    assert_eq!(s.sync_interval_minutes(), 30);
    assert!(s.value_bool("views/tasks/showDone", false));
    assert_eq!(s.value_i32("views/missing", 7), 7);
    assert_eq!(s.accent_color(), "custom");
    assert_eq!(s.custom_accent(), "#a1b2c3");
    assert_eq!(s.light_surface(), "white");
    assert_eq!(s.dark_surface(), "slate");
    assert_eq!(s.ui_font_family(), "Łódź Sans");
    assert_eq!(s.editor_font_family(), "Źródło Serif Pro");
    assert_eq!(s.editor_mono_family(), "Zażółć Mono");
    assert_eq!(s.editor_line_spacing(), "relaxed");
    assert_eq!(s.density(), "compact");
    assert_eq!(s.sidebar_hidden(), svec(&["graph"]));
    assert_eq!(
        s.bottom_nav_tabs(),
        svec(&["tags", "journals", "graph", "allPages", "search"])
    );
    assert!(!s.rail_expands());
}

#[test]
fn appearance_validation() {
    // Accent color
    for (input, expected) in [
        ("blue", "blue"),
        ("custom", "custom"),
        ("", "coral"),
        ("Czerwony", "coral"),
        ("BLUE ", "coral"),
        ("#12345", "coral"),
    ] {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        s.set_accent_color(input);
        assert_eq!(s.accent_color(), expected, "set accent {input}");
        store.with_lock(|m| m.set("ui/accent", sv(input)));
        assert_eq!(
            open_shared(&store, &secrets, &env).accent_color(),
            expected,
            "raw accent {input}"
        );
    }

    // Custom accent
    for (input, expected) in [
        ("#A1B2C3", "#a1b2c3"),
        (" #00ff7f ", "#00ff7f"),
        ("zielony", ""),
        ("#ggg000", ""),
        ("#abc", ""),
        ("#ąęćźżó", ""),
    ] {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        s.set_custom_accent(input);
        assert_eq!(s.custom_accent(), expected, "set customAccent {input}");
        store.with_lock(|m| m.set("ui/customAccent", sv(input)));
        assert_eq!(
            open_shared(&store, &secrets, &env).custom_accent(),
            expected,
            "raw customAccent {input}"
        );
    }

    // Surfaces
    for (input, expected) in [("white", "white"), ("black", "paper")] {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        s.set_light_surface(input);
        assert_eq!(s.light_surface(), expected);
        store.with_lock(|m| m.set("ui/lightSurface", sv(input)));
        assert_eq!(
            open_shared(&store, &secrets, &env).light_surface(),
            expected
        );
    }
    for (input, expected) in [
        ("black", "black"),
        ("slate", "slate"),
        ("ink", "ink"),
        ("graphite", "graphite"),
        ("white", "graphite"),
        ("grafitowe", "graphite"),
    ] {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        s.set_dark_surface(input);
        assert_eq!(s.dark_surface(), expected);
        store.with_lock(|m| m.set("ui/darkSurface", sv(input)));
        assert_eq!(open_shared(&store, &secrets, &env).dark_surface(), expected);
    }

    // Interface scale
    for (input, expected) in [
        (0.0, 0.0),
        (1.25, 1.25),
        (1.23, 1.25),
        (0.3, 0.8),
        (9.0, 2.0),
        (-1.0, 0.0),
    ] {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        s.set_interface_scale(input);
        assert!((s.interface_scale() - expected).abs() < 1e-9);
        store.with_lock(|m| m.set("ui/interfaceScale", SettingValue::Double(input)));
        assert!((open_shared(&store, &secrets, &env).interface_scale() - expected).abs() < 1e-9);
    }

    // Font families (including 128 Polish chars vs 300 Polish chars and U+2028)
    let long_z = "ż".repeat(300);
    let exact_l = "ł".repeat(128);
    let font_cases: [(&str, &str, &str); 7] = [
        ("ui/fontFamily", "  DejaVu Serif  ", "DejaVu Serif"),
        ("editor/fontFamily", "Źródło Serif Pro", "Źródło Serif Pro"),
        ("editor/fontFamily", &long_z, ""),
        ("editor/monoFamily", &exact_l, &exact_l),
        ("editor/monoFamily", "A\nB", ""),
        ("ui/fontFamily", "A\tB", ""),
        ("ui/fontFamily", "A\u{2028}B", ""),
    ];
    for (key, input, expected) in font_cases {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        match key {
            "ui/fontFamily" => {
                s.set_ui_font_family(input);
                assert_eq!(s.ui_font_family(), expected);
            }
            "editor/fontFamily" => {
                s.set_editor_font_family(input);
                assert_eq!(s.editor_font_family(), expected);
            }
            _ => {
                s.set_editor_mono_family(input);
                assert_eq!(s.editor_mono_family(), expected);
            }
        }
        store.with_lock(|m| m.set(key, sv(input)));
        let raw = open_shared(&store, &secrets, &env);
        let got = match key {
            "ui/fontFamily" => raw.ui_font_family(),
            "editor/fontFamily" => raw.editor_font_family(),
            _ => raw.editor_mono_family(),
        };
        assert_eq!(got, expected);
    }

    // Line spacing & density
    for (input, expected) in [("compact", "compact"), ("ciasny", "normal")] {
        let mut s = AppSettings::in_memory();
        s.set_editor_line_spacing(input);
        assert_eq!(s.editor_line_spacing(), expected);
    }
    for (input, expected) in [("compact", "compact"), ("zwarta", "comfortable")] {
        let mut s = AppSettings::in_memory();
        s.set_density(input);
        assert_eq!(s.density(), expected);
    }

    // Sidebar hidden / sections / bottom nav tabs
    for (input, expected) in [
        (
            vec!["graph", "graph", "śmieci", "tags"],
            vec!["graph", "tags"],
        ),
        (
            vec!["recent", "favorites", "pages"],
            vec!["recent", "favorites"],
        ),
        (vec![], vec![]),
    ] {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        s.set_sidebar_hidden(&svec(&input));
        assert_eq!(s.sidebar_hidden(), svec(&expected));
        store.with_lock(|m| m.set("ui/sidebar/hidden", sv_list(&input)));
        assert_eq!(
            open_shared(&store, &secrets, &env).sidebar_hidden(),
            svec(&expected)
        );
    }

    for (input, expected) in [
        (vec![], vec!["pages", "favorites", "recent"]),
        (
            vec!["pages", "recent", "favorites"],
            vec!["pages", "recent", "favorites"],
        ),
        (vec!["pages"], vec!["pages", "favorites", "recent"]),
        (
            vec!["recent", "ulubione", "recent", "graph", "favorites"],
            vec!["recent", "favorites", "pages"],
        ),
    ] {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        s.set_sidebar_sections(&svec(&input));
        assert_eq!(s.sidebar_sections(), svec(&expected));
        store.with_lock(|m| m.set("ui/sidebar/sections", sv_list(&input)));
        assert_eq!(
            open_shared(&store, &secrets, &env).sidebar_sections(),
            svec(&expected)
        );
    }

    for (input, expected) in [
        (
            vec![],
            vec!["journals", "allPages", "search", "tasks", "calendar"],
        ),
        (
            vec!["tags", "tags", "menu", "capture"],
            vec!["tags", "journals", "allPages", "search", "tasks"],
        ),
        (
            vec!["graph", "tags", "allPages", "tasks", "search", "habits"],
            vec!["graph", "tags", "allPages", "tasks", "search"],
        ),
        (
            vec!["zadania", "settings", "graph"],
            vec!["graph", "journals", "allPages", "search", "tasks"],
        ),
    ] {
        let (store, secrets, env) = make_shared();
        let mut s = open_shared(&store, &secrets, &env);
        s.set_bottom_nav_tabs(&svec(&input));
        assert_eq!(s.bottom_nav_tabs(), svec(&expected));
        store.with_lock(|m| m.set("ui/bottomNav/tabs", sv_list(&input)));
        assert_eq!(
            open_shared(&store, &secrets, &env).bottom_nav_tabs(),
            svec(&expected)
        );
    }
}

#[test]
fn bottom_nav_from_four_slots() {
    let cases = [
        (
            vec!["journals", "calendar", "search", "tasks"],
            vec!["journals", "allPages", "search", "tasks", "calendar"],
        ),
        (
            vec!["calendar", "journals", "search", "tasks"],
            vec!["calendar", "journals", "search", "tasks", "allPages"],
        ),
        (
            vec!["journals", "calendar", "search", "habits"],
            vec!["journals", "calendar", "search", "habits", "allPages"],
        ),
        (
            vec!["allPages", "journals", "tags", "graph"],
            vec!["allPages", "journals", "tags", "graph", "search"],
        ),
    ];
    for (stored, expected) in cases {
        let (store, secrets, env) = make_shared();
        store.with_lock(|m| m.set("ui/bottomNav/tabs", sv_list(&stored)));
        {
            let mut s = open_shared(&store, &secrets, &env);
            assert_eq!(s.bottom_nav_tabs(), svec(&expected));
            s.set_bottom_nav_tab(1, "graph");
        }
        let again = open_shared(&store, &secrets, &env);
        assert_eq!(again.bottom_nav_tabs().len(), 5);
        assert_eq!(again.bottom_nav_tabs()[1], "graph");
    }
}

#[test]
fn nav_pill_tabs() {
    let new_look = vec!["journals", "tasks", "search", "code"];
    let cases = [
        (vec![], new_look.clone()),
        (
            vec!["journals", "allPages", "search", "tasks", "calendar"],
            new_look.clone(),
        ),
        (vec!["journals", "calendar", "search", "tasks"], new_look),
        (
            vec!["graph", "allPages", "search", "tasks", "journals"],
            vec!["graph", "allPages", "search", "tasks"],
        ),
        (
            vec!["tasks", "journals", "allPages", "search", "calendar"],
            vec!["tasks", "journals", "allPages", "search"],
        ),
    ];
    for (stored, expected) in cases {
        let (store, secrets, env) = make_shared();
        if !stored.is_empty() {
            store.with_lock(|m| m.set("ui/bottomNav/tabs", sv_list(&stored)));
        }
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.nav_pill_tabs(), svec(&expected));
        s.set_bottom_nav_tab(0, "habits");
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::BottomNavTabsChanged),
            1
        );
        assert_eq!(s.nav_pill_tabs(), s.bottom_nav_tabs()[..4].to_vec());
        assert_eq!(s.nav_pill_tabs()[0], "habits");
        s.set_bottom_nav_tab(1, "code");
        assert!(!s.bottom_nav_tabs().contains(&"code".to_owned()));
    }
}

#[test]
fn editor_width_stored() {
    let cases: [(Option<SettingValue>, i32); 14] = [
        (None, 680),
        (Some(SettingValue::Int(760)), 680),
        (Some(SettingValue::Int(640)), 600),
        (Some(sv("760")), 680),
        (Some(SettingValue::Int(600)), 600),
        (Some(SettingValue::Int(680)), 680),
        (Some(SettingValue::Int(960)), 960),
        (Some(SettingValue::Int(0)), 0),
        (Some(SettingValue::Int(-5)), 0),
        (Some(SettingValue::Int(700)), 700),
        (Some(SettingValue::Int(761)), 761),
        (Some(SettingValue::Int(200)), 480),
        (Some(SettingValue::Int(5000)), 1600),
        (Some(sv("szeroko")), 680),
    ];
    for (stored, expected) in cases {
        let (store, secrets, env) = make_shared();
        if let Some(val) = stored {
            store.with_lock(|m| m.set("editor/maxWidth", val));
        }
        let mut s = open_shared(&store, &secrets, &env);
        assert_eq!(s.editor_width(), expected);
        s.set_editor_width(expected);
        assert_eq!(s.editor_width(), expected);
    }
}

#[test]
fn focus_and_stats() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(s.word_count_shown());
        assert!(!s.focus_mode());
        assert!(!s.typewriter_scrolling());
        assert!(!s.reading_mode());
        assert!(!s.vim_mode());
        assert!(!s.picture_frames());
        s.set_picture_frames(true);
        s.set_picture_frames(true);
        assert!(s.light_picture_backing());
        s.set_light_picture_backing(false);
        s.set_light_picture_backing(false);
        assert!(!s.code_line_numbers());
        s.set_code_line_numbers(true);
        s.set_code_line_numbers(true);
        assert!(!s.terminal_atrament());
        s.set_vim_mode(true);
        s.set_vim_mode(true);
        s.set_focus_mode(true);
        s.set_focus_mode(true);
        s.set_reading_mode(true);
        s.set_reading_mode(true);
        let events = s.take_events();
        assert_eq!(
            count_event(&events, &SettingsEvent::PictureFramesChanged),
            1
        );
        assert_eq!(
            count_event(&events, &SettingsEvent::LightPictureBackingChanged),
            1
        );
        assert_eq!(
            count_event(&events, &SettingsEvent::CodeLineNumbersChanged),
            1
        );
        assert_eq!(count_event(&events, &SettingsEvent::VimModeChanged), 1);
        assert_eq!(count_event(&events, &SettingsEvent::FocusModeChanged), 1);
        assert_eq!(count_event(&events, &SettingsEvent::ReadingModeChanged), 1);

        s.set_typewriter_scrolling(true);
        s.set_word_count_shown(false);
        s.set_shortcut_override("journal.today", Some("Ctrl+Alt+J"));
        s.set_shortcut_override("palette", Some(""));
        s.set_shortcut_override("go.settings", Some("Ctrl+Shift+,"));
        s.set_shortcut_override("bad/id", Some("Ctrl+1")); // ignored
    }
    let store = store.simulate_ini_reload();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(s.focus_mode());
        assert!(s.reading_mode());
        assert!(s.typewriter_scrolling());
        assert!(s.vim_mode());
        assert!(!s.word_count_shown());
        assert!(s.picture_frames());
        assert!(!s.light_picture_backing());
        assert!(s.code_line_numbers());
        assert!(!s.terminal_atrament());

        let shortcuts = s.shortcut_overrides();
        assert_eq!(shortcuts.len(), 3);
        assert_eq!(shortcuts.get("journal.today"), Some(&sv("Ctrl+Alt+J")));
        assert_eq!(shortcuts.get("palette"), Some(&sv("")));
        assert_eq!(shortcuts.get("go.settings"), Some(&sv("Ctrl+Shift+,")));

        s.set_shortcut_override("journal.today", None);
        assert_eq!(s.shortcut_overrides().len(), 2);
        s.clear_shortcut_overrides();
        assert!(s.shortcut_overrides().is_empty());
        assert!(s.focus_mode());
    }
    store.with_lock(|m| {
        m.set("ui/focusMode", sv("zażółć"));
        m.set("ui/readingMode", sv("źdźbło"));
        m.set("editor/wordCountShown", sv("false"));
    });
    let s = open_shared(&store, &secrets, &env);
    assert!(!s.focus_mode());
    assert!(!s.reading_mode());
    assert!(!s.word_count_shown());
}

#[test]
fn appearance_edits() {
    let mut s = AppSettings::in_memory();
    s.set_sidebar_item_shown("graph", false);
    s.set_sidebar_item_shown("graph", false);
    s.set_sidebar_item_shown("recent", false);
    s.set_sidebar_item_shown("kosz", false);
    assert_eq!(s.sidebar_hidden(), svec(&["graph", "recent"]));
    s.set_sidebar_item_shown("graph", true);
    assert_eq!(s.sidebar_hidden(), svec(&["recent"]));
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::SidebarHiddenChanged),
        3
    );

    s.move_sidebar_section("pages", 1);
    assert_eq!(
        s.sidebar_sections(),
        svec(&["favorites", "pages", "recent"])
    );
    s.move_sidebar_section("pages", 1);
    assert_eq!(
        s.sidebar_sections(),
        svec(&["favorites", "recent", "pages"])
    );
    s.move_sidebar_section("pages", 1);
    s.move_sidebar_section("favorites", -1);
    s.move_sidebar_section("ostatnie", 1);
    s.move_sidebar_section("recent", 0);
    assert_eq!(
        s.sidebar_sections(),
        svec(&["favorites", "recent", "pages"])
    );
    s.move_sidebar_section("recent", -5);
    assert_eq!(
        s.sidebar_sections(),
        svec(&["recent", "favorites", "pages"])
    );
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::SidebarSectionsChanged),
        3
    );

    s.set_bottom_nav_tab(4, "graph");
    assert_eq!(
        s.bottom_nav_tabs(),
        svec(&["journals", "allPages", "search", "tasks", "graph"])
    );
    s.set_bottom_nav_tab(0, "graph");
    assert_eq!(
        s.bottom_nav_tabs(),
        svec(&["graph", "allPages", "search", "tasks", "journals"])
    );
    s.set_bottom_nav_tab(5, "tags");
    s.set_bottom_nav_tab(-1, "tags");
    s.set_bottom_nav_tab(1, "menu");
    s.set_bottom_nav_tab(1, "capture");
    s.set_bottom_nav_tab(1, "kalendarz");
    s.set_bottom_nav_tab(2, "search");
    assert_eq!(
        s.bottom_nav_tabs(),
        svec(&["graph", "allPages", "search", "tasks", "journals"])
    );
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::BottomNavTabsChanged),
        2
    );

    s.set_accent_color("violet");
    s.set_custom_accent("#123456");
    s.set_dark_surface("black");
    s.set_light_surface("white");
    s.set_ui_font_family("Łato");
    s.set_editor_font_family("Łato");
    s.set_editor_mono_family("Łato Mono");
    s.set_editor_line_spacing("compact");
    s.set_density("compact");
    s.set_font_scale(1.3);
    s.set_interface_scale(1.5);
    s.set_editor_font("serif");
    s.set_editor_font_size(20);
    s.set_rail_expands(false);
    s.set_outline_style("lines");
    let _ = s.take_events();

    s.reset_appearance();
    assert_eq!(s.accent_color(), "coral");
    assert_eq!(s.custom_accent(), "#123456");
    assert_eq!(s.light_surface(), "paper");
    assert_eq!(s.dark_surface(), "graphite");
    assert_eq!(s.ui_font_family(), "");
    assert_eq!(s.editor_font_family(), "");
    assert_eq!(s.editor_mono_family(), "");
    assert_eq!(s.editor_line_spacing(), "normal");
    assert_eq!(s.density(), "comfortable");
    assert_eq!(s.font_scale(), 1.0);
    assert_eq!(s.interface_scale(), 0.0);
    assert_eq!(s.editor_font(), "sans");
    assert_eq!(s.editor_font_size(), 16);
    assert!(!s.rail_expands());
    assert_eq!(s.outline_style(), "dots");
    assert_eq!(s.sidebar_hidden(), svec(&["recent"]));
    assert_eq!(
        s.sidebar_sections(),
        svec(&["recent", "favorites", "pages"])
    );
    let events = s.take_events();
    assert_eq!(count_event(&events, &SettingsEvent::AccentChanged), 1);
    assert_eq!(count_event(&events, &SettingsEvent::FontFamiliesChanged), 3);
}

#[test]
fn new_look_and_outline_style() {
    let (store, secrets, env) = make_shared();
    let mut s = open_shared(&store, &secrets, &env);
    assert!(!s.new_look());
    assert_eq!(s.outline_style(), "dots");
    assert_eq!(s.editor_font(), "sans");

    s.set_new_look(true);
    assert!(s.new_look());
    assert_eq!(s.editor_font(), "serif");
    let events = s.take_events();
    assert_eq!(count_event(&events, &SettingsEvent::NewLookChanged), 1);
    assert_eq!(count_event(&events, &SettingsEvent::EditorFontChanged), 1);

    s.set_new_look(true);
    assert!(s.take_events().is_empty());

    s.set_editor_font("sans");
    s.set_new_look(false);
    s.set_new_look(true);
    assert_eq!(s.editor_font(), "sans");

    s.reset_appearance();
    assert!(s.new_look());
    assert_eq!(s.editor_font(), "serif");

    let _ = s.take_events();
    s.set_outline_style("lines");
    assert_eq!(s.outline_style(), "lines");
    s.set_outline_style("tramwaje");
    assert_eq!(s.outline_style(), "dots");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::OutlineStyleChanged),
        2
    );

    s.set_outline_style("lines");
    let again = open_shared(&store, &secrets, &env);
    assert!(again.new_look());
    assert_eq!(again.outline_style(), "lines");
}

#[test]
fn nextcloud_belongs_to_notebook() {
    let mut s = AppSettings::in_memory();
    s.set_current_vault("/notes/a");
    s.set_nextcloud_url(SERVER);
    s.set_nextcloud_enabled(true);
    s.set_nextcloud_folder("Notatki");
    assert!(s.nextcloud_enabled());
    let _ = s.take_events();

    s.set_current_vault("/notes/b");
    assert!(count_event(&s.take_events(), &SettingsEvent::NextcloudChanged) >= 1);
    assert!(!s.nextcloud_enabled());
    assert_eq!(s.nextcloud_folder(), "Brulion");
    assert_eq!(s.nextcloud_url(), SERVER);

    s.set_nextcloud_folder("Zażółć");
    s.set_current_vault("/notes/a");
    assert!(s.nextcloud_enabled());
    assert_eq!(s.nextcloud_folder(), "Notatki");
    s.set_current_vault("/notes/b");
    assert_eq!(s.nextcloud_folder(), "Zażółć");
    assert!(!s.nextcloud_enabled());
}

#[test]
fn encrypted_sync_belongs_to_notebook() {
    let (store, secrets, env) = make_shared();
    let mut s = open_shared(&store, &secrets, &env);
    s.set_current_vault("/notes/szyfrowany");
    assert!(!s.nextcloud_encrypted());
    assert!(!s.has_nextcloud_notebook_key());

    let key = vec![0x5au8; 32];
    let _ = s.take_events();
    assert!(s.set_nextcloud_notebook_key(&key));
    s.set_nextcloud_encrypted(true);
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::NextcloudChanged),
        2
    );
    assert!(s.nextcloud_encrypted());
    assert_eq!(s.nextcloud_notebook_key(), key);

    // Key is never stored inside settings store.
    let b64 = brulion_qt::base64::encode(&key);
    store.with_lock(|m| {
        for v in m.entries().values() {
            assert!(!v.to_qstring().contains(&b64));
        }
    });

    s.set_current_vault("/notes/inny");
    assert!(!s.nextcloud_encrypted());
    assert!(s.nextcloud_notebook_key().is_empty());

    s.set_current_vault("/notes/szyfrowany");
    assert_eq!(s.nextcloud_notebook_key(), key);

    s.turn_off_nextcloud_encryption("Notatki jawne");
    assert!(!s.nextcloud_encrypted());
    assert!(!s.has_nextcloud_notebook_key());
    assert_eq!(s.nextcloud_folder(), "Notatki jawne");
}

#[test]
fn device_folder_belongs_to_notebook() {
    let (store, secrets, env) = make_shared();
    let mut s = open_shared(&store, &secrets, &env);
    let uri = "content://com.android.externalstorage.documents/tree/primary%3ASyncthing%2FNotatki";
    s.set_current_vault("/data/Brulion/Folders/Notatki");
    assert!(!s.device_folder_linked());
    let _ = s.take_events();

    let link = DeviceFolderLink {
        address: uri.to_owned(),
        name: "Notatki".to_owned(),
        place: "primary:Syncthing/Notatki".to_owned(),
    };
    s.set_device_folder_link(&s.current_vault(), &link);
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::DeviceFolderChanged),
        1
    );
    assert!(s.device_folder_linked());
    assert_eq!(s.device_folder_name(), "Notatki");
    assert_eq!(s.device_folder_where(), "Phone storage › Syncthing/Notatki");
    assert_eq!(
        AppSettings::device_folder_place("1A2B-3C4D:Notatki/Łódź"),
        "Memory card › Notatki/Łódź"
    );
    assert_eq!(
        AppSettings::device_folder_place("/home/jan/Notatki"),
        "/home/jan/Notatki"
    );
    assert_eq!(AppSettings::device_folder_place(""), "");
    assert_eq!(
        s.device_folder_notebook(uri),
        "/data/Brulion/Folders/Notatki"
    );
    assert!(s.device_folder_notebook(&format!("{uri}2")).is_empty());

    // Setting the same link emits nothing.
    s.set_device_folder_link(&s.current_vault(), &link);
    assert!(s.take_events().is_empty());

    s.set_current_vault("/data/Brulion/Brulion");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::DeviceFolderChanged),
        1
    );
    assert!(!s.device_folder_linked());
    s.set_current_vault("/data/Brulion/Folders/Notatki");
    assert!(s.device_folder_linked());

    // Persists across reload.
    {
        let again = open_shared(&store, &secrets, &env);
        assert_eq!(
            again
                .device_folder_link("/data/Brulion/Folders/Notatki")
                .address,
            uri
        );
    }

    s.set_device_folder_link(&s.current_vault(), &DeviceFolderLink::default());
    assert!(!s.device_folder_linked());
    assert!(s.device_folder_notebook(uri).is_empty());
    s.set_device_folder_link("", &link);
    assert!(s.device_folder_notebook(uri).is_empty());
}

#[test]
fn nextcloud_needs_a_notebook() {
    let (store, secrets, env) = old_settings("", Some(true), Some("Notatki"));
    let mut s = open_shared(&store, &secrets, &env);
    assert!(s.current_vault().is_empty());
    assert!(!s.nextcloud_enabled());
    assert_eq!(s.nextcloud_folder(), "Brulion");

    s.set_nextcloud_enabled(true);
    s.set_nextcloud_folder("Gdzie indziej");
    assert!(s.take_events().is_empty());
    assert!(!s.nextcloud_enabled());

    assert_eq!(
        store.with_lock(|m| m.get("sync/nextcloud/enabled").map(|v| v.to_bool_qt(false))),
        Some(true)
    );
    assert_eq!(
        store.with_lock(|m| m.get("sync/nextcloud/folder").map(|v| v.to_qstring())),
        Some("Notatki".to_owned())
    );
    assert!(store.with_lock(|m| m.child_groups("sync/nextcloud/notebooks").is_empty()));
}

#[test]
fn shared_nextcloud_waits_for_its_notebook() {
    let a = "/media/karta/Notatnik A";
    let (store, secrets, env) = old_settings(a, Some(true), Some("Notatki"));
    env.with_lock(|e| e.add_dir("/tmp/C-nowy"));
    let mut s = open_shared(&store, &secrets, &env);
    assert!(s.has_shared_nextcloud());
    let cur = s.current_vault();
    s.record_shared_nextcloud_owner(&cur);
    assert!(!s.nextcloud_enabled());

    let c = "/tmp/C-nowy";
    s.set_current_vault(c);
    s.notebook_opened(c, "");
    assert!(!s.nextcloud_enabled());
    assert!(s.has_shared_nextcloud());
    assert!(!s.has_own_nextcloud_folder());
    s.record_shared_nextcloud_owner(c);
    s.notebook_opened(c, "");
    assert!(!s.nextcloud_enabled());

    s.set_current_vault(a);
    let _ = s.take_events();
    s.notebook_opened(a, "");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::NextcloudChanged),
        1
    );
    assert!(s.nextcloud_enabled());
    assert_eq!(s.nextcloud_folder(), "Notatki");
    assert!(!s.has_shared_nextcloud());

    s.set_current_vault(c);
    s.notebook_opened(c, &remote_of("Notatki"));
    assert!(!s.nextcloud_enabled());
}

#[test]
fn shared_nextcloud_goes_to_the_synced_notebook() {
    let cases = [
        (Some("Notatki"), remote_of("Notatki"), true),
        (
            Some("Zażółć gęślą"),
            remote_of("Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85"),
            true,
        ),
        (None, remote_of("Brulion"), true),
        (Some("Notatki"), remote_of("Notatki/Praca"), false),
        (
            Some("Notatki"),
            "ola@https://chmura.example.pl/remote.php/dav/files/ola/Notatki".to_owned(),
            false,
        ),
        (
            Some("Notatki"),
            "jan@https://inna.example.pl/remote.php/dav/files/jan/Notatki".to_owned(),
            false,
        ),
        (Some("Notatki"), String::new(), false),
    ];
    for (idx, (folder, remote, claims)) in cases.into_iter().enumerate() {
        let (store, secrets, env) = old_settings("", Some(true), folder);
        let n = format!("/tmp/zsynchronizowany-{idx}");
        env.with_lock(|e| e.add_dir(&n));
        let mut s = open_shared(&store, &secrets, &env);
        s.record_shared_nextcloud_owner("");
        s.set_current_vault(&n);
        s.notebook_opened(&n, &remote);
        assert_eq!(s.nextcloud_enabled(), claims, "case {idx}");
        assert_eq!(s.has_shared_nextcloud(), !claims, "case {idx}");
        if claims {
            assert!(s.has_own_nextcloud_folder());
            assert_eq!(s.nextcloud_folder(), folder.unwrap_or("Brulion"));
            assert_eq!(s.proposed_nextcloud_folder(), s.nextcloud_folder());
        }
    }
}

#[test]
fn sample_notebook_takes_its_sync_back() {
    let sample = "/tmp/data/Przykładowy brulion";
    let (store, secrets, env) = old_settings(sample, Some(true), Some("Notatki"));
    env.with_lock(|e| e.add_dir(sample));
    let mut s = open_shared(&store, &secrets, &env);
    s.record_shared_nextcloud_owner(sample);
    s.set_current_vault(sample);
    s.notebook_opened(sample, "");
    assert!(s.nextcloud_enabled());
    assert_eq!(s.nextcloud_folder(), "Notatki");
}

#[test]
fn shared_folder_already_taken() {
    let a = "/media/karta/A";
    let c = "/tmp/C-zajęty";
    let (store, secrets, env) = old_settings(a, Some(true), Some("Notatki"));
    env.with_lock(|e| e.add_dir(c));
    let mut s = open_shared(&store, &secrets, &env);
    s.record_shared_nextcloud_owner(a);
    s.set_current_vault(c);
    s.set_nextcloud_folder("notatki/");
    s.set_nextcloud_enabled(true);
    s.set_current_vault(a);
    s.notebook_opened(a, "");
    assert!(!s.has_shared_nextcloud());
    assert!(!s.nextcloud_enabled());
    assert_eq!(s.nextcloud_folder(), "Notatki");
}

#[test]
fn notebook_keeps_the_folder_it_synced_with() {
    let cases = [
        (remote_of("Notatki"), "Notatki"),
        (remote_of("Dom/Pi%C4%99tro"), "Dom/Piętro"),
        (
            "ola@https://chmura.example.pl/remote.php/dav/files/ola/Notatki".to_owned(),
            "",
        ),
        ("jan@".to_owned(), ""),
        (String::new(), ""),
    ];
    for (idx, (remote, expected_folder)) in cases.into_iter().enumerate() {
        let (store, secrets, env) = make_shared();
        let n = format!("/tmp/dawny-{idx}");
        env.with_lock(|e| e.add_dir(&n));
        let mut s = open_shared(&store, &secrets, &env);
        s.set_nextcloud_url(SERVER);
        s.set_nextcloud_user("jan");
        s.set_current_vault(&n);
        s.notebook_opened(&n, &remote);
        assert!(!s.nextcloud_enabled());
        assert_eq!(s.has_own_nextcloud_folder(), !expected_folder.is_empty());
        assert_eq!(
            s.proposed_nextcloud_folder(),
            if expected_folder.is_empty() {
                format!("dawny-{idx}")
            } else {
                expected_folder.to_owned()
            }
        );
        s.set_nextcloud_folder("Wybrany");
        s.notebook_opened(&n, &remote_of("Notatki"));
        assert_eq!(s.nextcloud_folder(), "Wybrany");
    }
}

#[test]
fn nextcloud_remote_round_trip() {
    let cases = [
        ("https://chmura.example.pl", "jan", "Notatki", remote_of("Notatki")),
        ("chmura.example.pl/", " jan ", "", remote_of("Brulion")),
        (
            "https://chmura.example.pl",
            "jan",
            "/Notatki/Dom/",
            remote_of("Notatki/Dom"),
        ),
        (
            "https://example.pl/nextcloud/",
            "Łucja",
            "Zażółć",
            "Łucja@https://example.pl/nextcloud/remote.php/dav/files/%C5%81ucja/Za%C5%BC%C3%B3%C5%82%C4%87".to_owned(),
        ),
        ("", "jan", "Notatki", String::new()),
    ];
    for (url, user, folder, remote) in cases {
        assert_eq!(nextcloud_remote(url, user, folder), remote);
        if !remote.is_empty() {
            let back = nextcloud_remote_folder(url, user, &remote);
            let want = if folder.is_empty() {
                "Brulion".to_owned()
            } else {
                brulion_qt::clean_path(folder)
                    .trim_start_matches('/')
                    .to_owned()
            };
            assert_eq!(back, want);
        }
    }
}

#[test]
fn notebook_settings_follow_the_folder_across_symlinks_and_relative_paths() {
    let (store, secrets, env) = make_shared();
    let root = "/work";
    let real = "/work/Dropbox/Notatnik źródłowy";
    let link = "/work/Notatnik-skrót";
    env.with_lock(|e| {
        e.add_dir(real);
        e.add_symlink(link, real);
        e.set_cwd(root);
    });
    let legacy = format!(
        "sync/nextcloud/notebooks/{}",
        brulion_text::fnv1a64_hex(link.as_bytes())
    );
    store.with_lock(|m| {
        m.set(&format!("{legacy}/enabled"), SettingValue::Bool(true));
        m.set(&format!("{legacy}/folder"), sv("Notatki"));
        m.set("vaults/current", sv(link));
    });
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(s.nextcloud_enabled());
        assert_eq!(s.nextcloud_folder(), "Notatki");
        s.set_current_vault(real);
        assert!(s.nextcloud_enabled());
        assert_eq!(s.nextcloud_folder(), "Notatki");
        s.set_current_vault("Dropbox/Notatnik źródłowy");
        assert!(s.nextcloud_enabled());
        s.set_current_vault(link);
        s.set_nextcloud_folder("Notatki/Nowe");
        s.set_current_vault(real);
        assert_eq!(s.nextcloud_folder(), "Notatki/Nowe");
    }
    assert!(!store.with_lock(|m| m.contains(&format!("{legacy}/enabled"))));
    let groups = store.with_lock(|m| m.child_groups("sync/nextcloud/notebooks"));
    assert_eq!(groups.len(), 1);
    let stored_path = store.with_lock(|m| {
        m.get(&format!("sync/nextcloud/notebooks/{}/path", groups[0]))
            .map(|v| v.to_qstring())
    });
    assert_eq!(stored_path.as_deref(), Some(real));
}

#[test]
fn proposed_folder() {
    type Case<'a> = (bool, &'a str, Vec<&'a str>, Option<&'a str>, &'a str);
    let cases: [Case<'_>; 13] = [
        (false, "Praca", vec![], None, "Notatki"),
        (false, "Praca", vec!["Notatki"], None, "Notatki 2"),
        (true, "Praca", vec!["Notatki"], None, "Praca"),
        (true, "Zażółć gęślą jaźń", vec![], None, "Zażółć gęślą jaźń"),
        (true, "Plan: 2026*27?", vec![], None, "Plan 2026 27"),
        (true, " .notatki. ", vec![], None, "notatki"),
        (true, "...", vec![], None, "Notatki"),
        (true, "Praca", vec!["Praca"], None, "Praca 2"),
        (true, "Praca", vec!["/praca/"], None, "Praca 2"),
        (true, "Praca", vec!["Praca", "Praca 2"], None, "Praca 3"),
        (true, "Praca", vec!["Praca/Archiwum"], None, "Praca 2"),
        (true, "Brulion", vec![""], None, "Brulion 2"),
        (true, "Notatki", vec![], Some("Notatki"), "Notatki 2"),
    ];
    for (idx, (account, name, others, shared, expected)) in cases.into_iter().enumerate() {
        let (store, secrets, env) = match shared {
            Some(sh) => old_settings("/media/karta/A", Some(true), Some(sh)),
            None => make_shared(),
        };
        let mut s = open_shared(&store, &secrets, &env);
        if account {
            s.set_nextcloud_url(SERVER);
        } else {
            s.set_nextcloud_url("");
        }
        for (i, other) in others.iter().enumerate() {
            s.set_current_vault(&format!("/tmp/inne-{idx}-{i}"));
            s.set_nextcloud_folder(other);
        }
        s.set_current_vault(&format!("/tmp/propozycja-{idx}/{name}"));
        assert!(!s.has_own_nextcloud_folder(), "case {idx}");
        assert_eq!(s.proposed_nextcloud_folder(), expected, "case {idx}");
        s.set_nextcloud_folder("Mój");
        assert_eq!(s.proposed_nextcloud_folder(), "Mój");
    }
}

#[test]
fn folder_used_by_another_notebook() {
    let cases = [
        ("Notatki", true, true, "Notatki", true),
        ("Notatki", true, true, "/notatki/", true),
        ("Zażółć", true, true, "ZAŻÓŁĆ", true),
        ("Notatki", true, true, "Notatki/Praca", true),
        ("Notatki/Dom", true, true, "Notatki", true),
        ("", true, true, "Brulion", true),
        ("Notatki", true, true, "Notatki 2", false),
        ("Notatki", false, true, "Notatki", false),
        ("Notatki", true, false, "Notatki", false),
    ];
    for (idx, (theirs, theirs_on, theirs_exists, mine, conflict)) in cases.into_iter().enumerate() {
        let (store, secrets, env) = make_shared();
        let other = format!("/tmp/ich-{idx}");
        let me = format!("/tmp/moj-{idx}");
        env.with_lock(|e| {
            if theirs_exists {
                e.add_dir(&other);
            }
            e.add_dir(&me);
        });
        let mut s = open_shared(&store, &secrets, &env);
        s.set_current_vault(&other);
        if !theirs.is_empty() {
            s.set_nextcloud_folder(theirs);
        }
        s.set_nextcloud_enabled(theirs_on);
        s.set_current_vault(&me);
        assert_eq!(
            s.nextcloud_folder_user(mine),
            if conflict { other.as_str() } else { "" },
            "case {idx}"
        );
        s.set_current_vault(&other);
        assert_eq!(s.nextcloud_folder_user(mine), "");
        assert_eq!(
            s.nextcloud_folder_user_except(mine, &me),
            if conflict { other.as_str() } else { "" }
        );
    }
}

#[test]
fn disable_nextcloud_everywhere() {
    let (store, secrets, env) = old_settings("/media/karta/A", Some(true), Some("Notatki"));
    let notebooks = ["/tmp/wszędzie-1", "/tmp/wszędzie-2", "/nie/ma/takiego"];
    env.with_lock(|e| {
        e.add_dir(notebooks[0]);
        e.add_dir(notebooks[1]);
    });
    let mut s = open_shared(&store, &secrets, &env);
    s.record_shared_nextcloud_owner("/media/karta/A");
    for n in notebooks {
        s.set_current_vault(n);
        let name = n.rsplit('/').next().unwrap();
        s.set_nextcloud_folder(name);
        s.set_nextcloud_enabled(true);
    }
    s.disable_nextcloud_everywhere(true);
    assert!(s.nextcloud_enabled()); // current kept
    s.set_current_vault(notebooks[0]);
    assert!(!s.nextcloud_enabled());

    let _ = s.take_events();
    s.set_current_vault(notebooks[2]);
    s.disable_nextcloud_everywhere(false);
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::NextcloudChanged),
        2
    );
    for n in notebooks {
        s.set_current_vault(n);
        assert!(!s.nextcloud_enabled());
        assert_eq!(s.nextcloud_folder(), n.rsplit('/').next().unwrap());
    }
    s.set_current_vault("/media/karta/A");
    s.notebook_opened("/media/karta/A", "");
    assert!(!s.nextcloud_enabled());
    assert_eq!(s.nextcloud_folder(), "Notatki");
}

#[test]
fn intro() {
    let (store, secrets, env) = make_shared();
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(!s.intro_done());
        s.set_intro_done(true);
        s.set_intro_done(true);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::IntroDoneChanged),
            1
        );

        let mut cfg = BTreeMap::new();
        cfg.insert("journalMode".to_owned(), sv("document"));
        cfg.insert("pageMode".to_owned(), sv("outline"));
        cfg.insert("weekStartsOn".to_owned(), SettingValue::Int(7));
        cfg.insert("defaultReminderTime".to_owned(), sv(" 7:30 "));
        cfg.insert("journalFileFormat".to_owned(), sv("dd.MM.yyyy"));
        cfg.insert("journalsFolder".to_owned(), sv("Dziennik/Żółw"));
        s.set_new_notebook_config(&cfg);
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::NewNotebookConfigChanged),
            1
        );
    }
    {
        let mut s = open_shared(&store, &secrets, &env);
        assert!(s.intro_done());
        let cfg = s.new_notebook_config();
        assert_eq!(cfg.len(), 5);
        assert_eq!(cfg.get("journalMode"), Some(&sv("document")));
        assert_eq!(cfg.get("pageMode"), Some(&sv("outline")));
        assert_eq!(cfg.get("weekStartsOn"), Some(&SettingValue::Int(7)));
        assert_eq!(cfg.get("defaultReminderTime"), Some(&sv("07:30")));
        assert_eq!(cfg.get("journalFileFormat"), Some(&sv("dd.MM.yyyy")));
        assert!(!cfg.contains_key("journalsFolder"));

        let mut bad = BTreeMap::new();
        bad.insert("journalMode".to_owned(), sv("konspekt"));
        bad.insert("weekStartsOn".to_owned(), SettingValue::Int(3));
        bad.insert("defaultReminderTime".to_owned(), sv("25:00"));
        bad.insert("journalFileFormat".to_owned(), sv("yyyy"));
        bad.insert("pageMode".to_owned(), sv("document"));
        s.set_new_notebook_config(&bad);
        assert_eq!(
            s.new_notebook_config(),
            BTreeMap::from([("pageMode".to_owned(), sv("document"))])
        );

        let _ = s.take_events();
        s.set_new_notebook_config(&BTreeMap::new());
        assert!(s.new_notebook_config().is_empty());
        s.set_new_notebook_config(&BTreeMap::new());
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::NewNotebookConfigChanged),
            1
        );
    }
    {
        let mut s = AppSettings::in_memory();
        s.set_current_vault("/tmp/Notatnik Łucji");
        assert!(s.intro_done());
        s.set_intro_done(false);
        assert!(!s.intro_done());
    }
}

#[test]
fn validation() {
    let mut s = AppSettings::in_memory();
    s.set_theme_mode("system");
    assert_eq!(s.theme_mode(), "system");
    s.set_theme_mode("purple");
    assert_eq!(s.theme_mode(), "system");
    s.set_theme_mode("ciemny");
    assert_eq!(s.theme_mode(), "system");
    s.set_language("pl");
    assert_eq!(s.language(), "pl");
    s.set_language("de");
    assert_eq!(s.language(), "de");
    s.set_language("fr");
    assert_eq!(s.language(), "en");
    s.set_language("polski");
    assert_eq!(s.language(), "en");
    s.set_font_scale(5.0);
    assert_eq!(s.font_scale(), 1.4);
    s.set_font_scale(0.1);
    assert_eq!(s.font_scale(), 0.85);
    s.set_editor_font("comic");
    assert_eq!(s.editor_font(), "sans");
    s.set_editor_font_size(100);
    assert_eq!(s.editor_font_size(), 28);
    s.set_editor_width(100);
    assert_eq!(s.editor_width(), 480);
    s.set_editor_width(1601);
    assert_eq!(s.editor_width(), 1600);
    s.set_snooze_minutes(0);
    assert_eq!(s.snooze_minutes(), 1);
    s.set_alarm_ring_minutes(600);
    assert_eq!(s.alarm_ring_minutes(), 60);
    s.set_sync_interval_minutes(-5);
    assert_eq!(s.sync_interval_minutes(), 0);
}

#[test]
fn tray_click() {
    let cases = [
        ("window", "window"),
        ("calendar", "calendar"),
        ("kalendarz", ""),
        ("Calendar", ""),
        ("", ""),
        (" window ", ""),
        ("zażółć", ""),
    ];
    for (stored, expected) in cases {
        let want = if expected.is_empty() {
            AppSettings::default_tray_click()
        } else {
            expected
        };
        let (store, secrets, env) = make_shared();
        store.with_lock(|m| m.set("app/trayClick", sv(stored)));
        assert_eq!(open_shared(&store, &secrets, &env).tray_click(), want);

        let mut s = AppSettings::in_memory();
        s.set_tray_click(stored);
        assert_eq!(s.tray_click(), want);
        let expected_events = usize::from(want != AppSettings::default_tray_click());
        assert_eq!(
            count_event(&s.take_events(), &SettingsEvent::TrayClickChanged),
            expected_events
        );
        s.set_tray_click(want);
        assert!(s.take_events().is_empty());
    }
}

#[test]
fn chat_tool_calls() {
    let cases = [
        ("folded", "folded"),
        ("all", "all"),
        ("hideFinished", "hideFinished"),
        ("hideAll", "hideAll"),
        ("zwinięte", "folded"),
        ("hidefinished", "folded"),
        ("Folded", "folded"),
        ("", "folded"),
        (" hideAll ", "folded"),
        ("zażółć", "folded"),
    ];
    for (stored, expected) in cases {
        let (store, secrets, env) = make_shared();
        store.with_lock(|m| m.set("ai/chatToolCalls", sv(stored)));
        assert_eq!(
            open_shared(&store, &secrets, &env).chat_tool_calls(),
            expected
        );

        let (store2, secrets2, env2) = make_shared();
        {
            let mut s = open_shared(&store2, &secrets2, &env2);
            assert_eq!(s.chat_tool_calls(), "folded");
            s.set_chat_tool_calls(stored);
            assert_eq!(s.chat_tool_calls(), expected);
            let want_events = usize::from(expected != "folded");
            assert_eq!(
                count_event(&s.take_events(), &SettingsEvent::ChatToolCallsChanged),
                want_events
            );
            s.set_chat_tool_calls(expected);
            assert!(s.take_events().is_empty());
        }
        assert_eq!(
            open_shared(&store2, &secrets2, &env2).chat_tool_calls(),
            expected
        );
    }
}

#[test]
fn generic_values_keep_their_type() {
    let (store, secrets, env) = make_shared();
    store.with_lock(|m| {
        m.set("ui/sidebar/visible", sv("false"));
        m.set("views/tasks/limit", sv("25"));
        m.set("views/tasks/zoom", sv("1.5"));
        m.set("views/tasks/name", sv("Zażółć"));
        m.set("views/tasks/bad", sv("dużo"));
    });
    let s = open_shared(&store, &secrets, &env);
    assert_eq!(
        s.value("ui/sidebar/visible", SettingValue::Bool(true)),
        SettingValue::Bool(false)
    );
    assert_eq!(
        s.value("views/tasks/limit", SettingValue::Int(10)),
        SettingValue::Int(25)
    );
    assert_eq!(
        s.value("views/tasks/zoom", SettingValue::Double(1.0)),
        SettingValue::Double(1.5)
    );
    assert_eq!(s.value("views/tasks/name", sv("")), sv("Zażółć"));
    assert_eq!(
        s.value("views/tasks/bad", SettingValue::Int(10)),
        SettingValue::Int(10)
    );
    assert_eq!(
        s.value("views/tasks/name", SettingValue::Null),
        sv("Zażółć")
    );
    assert_eq!(s.value("views/tasks/limit", SettingValue::Null), sv("25"));
}

#[test]
fn signals_only_on_change() {
    let mut s = AppSettings::in_memory();
    s.set_theme_mode("system");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::ThemeModeChanged),
        0
    );
    s.set_theme_mode("light");
    s.set_theme_mode("light");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::ThemeModeChanged),
        1
    );

    s.set_nextcloud_url("https://a.example");
    s.set_nextcloud_url("https://a.example/");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::NextcloudChanged),
        1
    );

    s.set_accent_color("coral");
    s.set_accent_color("Purpurowy");
    s.set_custom_accent("nie kolor");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::AccentChanged),
        0
    );
    s.set_custom_accent("#ABCDEF");
    s.set_custom_accent("#abcdef");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::AccentChanged),
        1
    );

    s.set_bottom_nav_tabs(&svec(&[
        "journals", "allPages", "search", "tasks", "calendar", "graph",
    ]));
    s.set_bottom_nav_tabs(&[]);
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::BottomNavTabsChanged),
        0
    );

    s.set_value("x/y", SettingValue::Int(1));
    s.set_value("x/y", SettingValue::Int(1));
    assert_eq!(
        count_event(
            &s.take_events(),
            &SettingsEvent::ValueChanged("x/y".to_owned())
        ),
        1
    );
}

#[test]
fn recent_vaults() {
    let mut s = AppSettings::in_memory();
    s.add_recent_vault("/home/ala/Notatki", None);
    s.add_recent_vault("/home/ala/Żółta teczka/", None);
    s.add_recent_vault("/home/ala/Notatki", None);
    let events = s.take_events();
    assert_eq!(count_event(&events, &SettingsEvent::RecentVaultsChanged), 3);
    assert_eq!(count_event(&events, &SettingsEvent::CurrentVaultChanged), 3);

    let list = s.recent_vaults();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].path, "/home/ala/Notatki");
    assert_eq!(list[1].name, "Żółta teczka");
    assert!(!list[0].last_opened.is_empty());
    assert_eq!(s.current_vault(), "/home/ala/Notatki");

    let when = DateTime::from_parts(Date::constant(2026, 10, 14), Time::constant(10, 0, 0, 0));
    s.add_recent_vault("/home/ala/Żółta teczka", Some(when));
    assert_eq!(s.recent_vaults()[0].last_opened, "2026-10-14T10:00:00");

    assert_eq!(MAX_RECENT_VAULTS, 12);
    for i in 0..15 {
        s.add_recent_vault(&format!("/v/{i}"), None);
    }
    let list = s.recent_vaults();
    assert_eq!(list.len(), MAX_RECENT_VAULTS);
    assert_eq!(list.first().unwrap().path, "/v/14");
    assert_eq!(list.last().unwrap().path, "/v/3");

    let _ = s.take_events();
    s.forget_recent_vault("/v/14");
    assert_eq!(s.recent_vaults()[0].path, "/v/13");
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::RecentVaultsChanged),
        1
    );
    s.forget_recent_vault("/not/there");
    assert!(s.take_events().is_empty());
}

#[test]
fn password_file_with_std_secrets() {
    let dir = TempDir::new("pwd");
    let store = SharedSettings::new();
    let env = SharedEnv::new();
    let mut s = AppSettings::new(
        Box::new(store.clone()),
        Box::new(StdSecrets::new(dir.path_str())),
        Box::new(env.clone()),
    );
    s.set_nextcloud_user("ala");
    let _ = s.take_events();
    assert!(s.set_nextcloud_password("hasło-zażółć-123"));
    assert!(s.has_nextcloud_password());
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::NextcloudPasswordChanged),
        1
    );
    assert_eq!(s.nextcloud_password(), "hasło-zażółć-123");
    assert_eq!(
        s.password_file(),
        format!("{}/secrets/nextcloud-password", dir.path_str())
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file_mode = fs::metadata(s.password_file())
            .expect("password file exists")
            .permissions()
            .mode();
        assert_eq!(file_mode & 0o077, 0);
        let dir_mode = fs::metadata(format!("{}/secrets", dir.path_str()))
            .expect("secrets dir exists")
            .permissions()
            .mode();
        assert_eq!(dir_mode & 0o077, 0);
    }

    store.with_lock(|m| {
        for v in m.entries().values() {
            assert!(!v.to_qstring().contains("123"));
        }
    });

    let other = AppSettings::new(
        Box::new(store.clone()),
        Box::new(StdSecrets::new(dir.path_str())),
        Box::new(env.clone()),
    );
    assert_eq!(other.nextcloud_password(), "hasło-zażółć-123");
    assert_eq!(
        StdSecrets::stored_nextcloud_password(&dir.path_str()),
        "hasło-zażółć-123"
    );
    assert!(s.set_nextcloud_password("nowe"));
    assert_eq!(other.nextcloud_password(), "nowe");
    assert!(s.set_nextcloud_password(""));
    assert!(!s.has_nextcloud_password());
    assert!(!fs::exists(s.password_file()).unwrap_or(false));
    assert!(s.set_nextcloud_password(""));
}

#[test]
fn mcp_server() {
    let dir = TempDir::new("mcp");
    let store = SharedSettings::new();
    let env = SharedEnv::new();
    let mut s = AppSettings::new(
        Box::new(store.clone()),
        Box::new(StdSecrets::new(dir.path_str())),
        Box::new(env.clone()),
    );
    assert!(!s.mcp_server_enabled());
    assert_eq!(s.mcp_server_port(), 8780);
    assert_eq!(s.mcp_server_public_url(), "");
    assert!(!s.mcp_server_read_only());
    assert!(!s.has_mcp_server_password());

    s.set_mcp_server_enabled(true);
    s.set_mcp_server_enabled(true);
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::McpServerChanged),
        1
    );

    s.set_mcp_server_port(80);
    s.set_mcp_server_port(70000);
    assert_eq!(s.mcp_server_port(), 8780);
    s.set_mcp_server_port(8443);
    assert_eq!(s.mcp_server_port(), 8443);

    s.set_mcp_server_public_url("  https://notatki.example.pl/brulion// ");
    assert_eq!(
        s.mcp_server_public_url(),
        "https://notatki.example.pl/brulion"
    );
    s.set_mcp_server_read_only(true);
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::McpServerChanged),
        3
    );

    // 7 Unicode chars (8 UTF-8 bytes!) must be rejected (< 8 chars).
    assert!(!s.set_mcp_server_password("krótkie"));
    assert!(!s.has_mcp_server_password());
    assert!(s.set_mcp_server_password("zażółć gęślą jaźń"));
    assert!(s.has_mcp_server_password());
    assert_eq!(
        count_event(&s.take_events(), &SettingsEvent::McpServerChanged),
        1
    );
    assert_eq!(
        s.mcp_server_password_file(),
        format!("{}/secrets/mcp-password", dir.path_str())
    );
    assert_eq!(
        fs::read_to_string(s.mcp_server_password_file()).expect("read mcp secret"),
        "zażółć gęślą jaźń"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(s.mcp_server_password_file())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }

    store.with_lock(|m| {
        for v in m.entries().values() {
            assert!(!v.to_qstring().contains("gęślą"));
        }
    });

    let other = AppSettings::new(
        Box::new(store.clone()),
        Box::new(StdSecrets::new(dir.path_str())),
        Box::new(env.clone()),
    );
    assert!(other.mcp_server_enabled());
    assert_eq!(other.mcp_server_port(), 8443);
    assert!(other.mcp_server_read_only());
    assert!(other.has_mcp_server_password());

    assert!(s.set_mcp_server_password(""));
    assert!(!s.has_mcp_server_password());
    assert!(!fs::exists(s.mcp_server_password_file()).unwrap_or(false));
}

#[test]
fn recent_searches_and_acp_agents() {
    let mut s = AppSettings::new(
        Box::new(MemorySettings::new()),
        Box::new(MemorySecrets::default()),
        Box::new(MemoryEnv::new()),
    );
    assert!(s.recent_searches().is_empty());
    s.remember_search("  zażółć  ");
    s.remember_search("drugie");
    s.remember_search("ZAŻÓŁĆ"); // case-insensitive dedupe moves to front
    assert_eq!(s.recent_searches(), svec(&["ZAŻÓŁĆ", "drugie"]));
    s.clear_recent_searches();
    assert!(s.recent_searches().is_empty());

    let id = s.add_acp_agent("claude");
    assert!(!id.is_empty());
    assert_eq!(s.acp_agents().len(), 1);
    assert_eq!(s.acp_agents()[0].name, "Claude Code");
    s.set_acp_agent_name(&id, "Mój agent");
    s.set_acp_agent_tools(&id, false);
    assert_eq!(s.acp_agents()[0].name, "Mój agent");
    assert!(!s.acp_agents()[0].tools);
    assert_eq!(s.acp_agent_rows().len(), 1);
    s.remove_acp_agent(&id);
    assert!(s.acp_agents().is_empty());
}
