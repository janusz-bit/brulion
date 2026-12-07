//! UI-free CommandModel tests ported from `tests/app/shell/tst_navigation.cpp`
//! (`commands`, `codeModeCommands`, `agentsOpenTheLastThread` / `newThreadProject`,
//! `splitView` commands, extensions & encryption).

use std::collections::{HashMap, HashSet};

use brulion_app_navigation::{
    CommandHost, CommandItem, CommandModel, CommandModelEvent, ExtensionCommandInfo,
    ExtensionViewInfo, NOTES_PROJECT_ID, ProjectScriptInfo, Route, ShortcutMap, TabSet,
    ThreadPlace, Value, route_page, route_string, route_view,
};
use brulion_util::paths;

struct FakeCommandHost {
    ready: bool,
    tabs: TabSet,
    side_panel_allowed: bool,
    side_panel_visible: bool,
    windows_allowed: bool,
    source_mode_shown: bool,
    interface_scale_supported: bool,
    sync_available: bool,
    in_docs_vault: bool,
    docs_vault_path: String,
    media_supported: bool,
    language: String,
    theme_mode: String,
    system_light: bool,
    focus_mode: bool,
    reading_mode: bool,
    typewriter_scrolling: bool,
    vim_mode: bool,
    assistant_enabled: bool,
    app_mode: String,
    new_look: bool,
    last_code_project: String,
    favorites: HashSet<String>,
    existing_files: HashSet<String>,
    running_clock: Option<String>,
    has_calendars: bool,
    has_writable_calendars: bool,
    backups_available: bool,
    unlocked_pages: HashSet<String>,
    app_lock_enabled: bool,
    app_lock_locked: bool,
    habits_enabled: bool,
    gym_enabled: bool,
    flashcards_enabled: bool,
    flashcards_due: i32,
    ext_commands: Vec<ExtensionCommandInfo>,
    ext_views: Vec<ExtensionViewInfo>,
    ext_titles: HashMap<String, String>,
    projects: Vec<(String, String, bool)>, // (id, name, scratch)
    project_scripts: HashMap<String, Vec<ProjectScriptInfo>>,
    git_available: bool,
    thread_places: HashMap<String, ThreadPlace>,
    ui_actions: Vec<String>,
    ext_runs: Vec<(String, String, String)>,
    canvas_counter: usize,
    sync_requested: usize,
    backups_created: usize,
    calendars_refreshed: usize,
    clocks_stopped: usize,
    vault_closed: usize,
    docs_toggled: usize,
}

impl Default for FakeCommandHost {
    fn default() -> Self {
        Self {
            ready: true,
            tabs: TabSet::default(),
            side_panel_allowed: true,
            side_panel_visible: false,
            windows_allowed: true,
            source_mode_shown: false,
            interface_scale_supported: true,
            sync_available: false,
            in_docs_vault: false,
            docs_vault_path: "/docs/Brulion Documentation".to_owned(),
            media_supported: true,
            language: "en".to_owned(),
            theme_mode: "dark".to_owned(),
            system_light: false,
            focus_mode: false,
            reading_mode: false,
            typewriter_scrolling: false,
            vim_mode: false,
            assistant_enabled: true,
            app_mode: "notes".to_owned(),
            new_look: false,
            last_code_project: String::new(),
            favorites: HashSet::new(),
            existing_files: HashSet::new(),
            running_clock: None,
            has_calendars: false,
            has_writable_calendars: false,
            backups_available: true,
            unlocked_pages: HashSet::new(),
            app_lock_enabled: false,
            app_lock_locked: false,
            habits_enabled: true,
            gym_enabled: true,
            flashcards_enabled: true,
            flashcards_due: 0,
            ext_commands: Vec::new(),
            ext_views: Vec::new(),
            ext_titles: HashMap::new(),
            projects: Vec::new(),
            project_scripts: HashMap::new(),
            git_available: true,
            thread_places: HashMap::new(),
            ui_actions: Vec::new(),
            ext_runs: Vec::new(),
            canvas_counter: 0,
            sync_requested: 0,
            backups_created: 0,
            calendars_refreshed: 0,
            clocks_stopped: 0,
            vault_closed: 0,
            docs_toggled: 0,
        }
    }
}

impl FakeCommandHost {
    fn current_view(&self) -> String {
        route_string(&self.current_route(), "view")
    }
}

impl CommandHost for FakeCommandHost {
    fn is_ready(&self) -> bool {
        self.ready
    }
    fn current_route(&self) -> Route {
        self.tabs.route(self.tabs.active())
    }
    fn can_go_back(&self) -> bool {
        self.tabs.history(0).is_some_and(|h| h.can_go_back())
    }
    fn can_go_forward(&self) -> bool {
        self.tabs.history(0).is_some_and(|h| h.can_go_forward())
    }
    fn tab_count(&self) -> usize {
        self.tabs.bar().len()
    }
    fn split_tab(&self) -> i32 {
        self.tabs.split_tab()
    }
    fn focused_tab(&self) -> i32 {
        self.tabs.focused_bar_tab()
    }
    fn side_panel_allowed(&self) -> bool {
        self.side_panel_allowed
    }
    fn side_panel_visible(&self) -> bool {
        self.side_panel_visible
    }
    fn windows_allowed(&self) -> bool {
        self.windows_allowed
    }
    fn source_mode_shown(&self) -> bool {
        self.source_mode_shown
    }
    fn interface_scale_supported(&self) -> bool {
        self.interface_scale_supported
    }
    fn sync_available(&self) -> bool {
        self.sync_available
    }
    fn in_docs_vault(&self) -> bool {
        self.in_docs_vault
    }
    fn docs_vault_path(&self) -> String {
        self.docs_vault_path.clone()
    }
    fn media_supported(&self) -> bool {
        self.media_supported
    }
    fn today(&self, offset_days: i32) -> String {
        match offset_days {
            -1 => "2026-10-13".to_owned(),
            1 => "2026-10-15".to_owned(),
            _ => "2026-10-14".to_owned(),
        }
    }
    fn language(&self) -> String {
        self.language.clone()
    }
    fn theme_mode(&self) -> String {
        self.theme_mode.clone()
    }
    fn system_color_scheme_light(&self) -> bool {
        self.system_light
    }
    fn focus_mode(&self) -> bool {
        self.focus_mode
    }
    fn reading_mode(&self) -> bool {
        self.reading_mode
    }
    fn typewriter_scrolling(&self) -> bool {
        self.typewriter_scrolling
    }
    fn vim_mode(&self) -> bool {
        self.vim_mode
    }
    fn assistant_enabled(&self) -> bool {
        self.assistant_enabled
    }
    fn app_mode(&self) -> String {
        self.app_mode.clone()
    }
    fn new_look(&self) -> bool {
        self.new_look
    }
    fn last_code_project(&self) -> String {
        self.last_code_project.clone()
    }
    fn is_favorite(&self, path: &str) -> bool {
        self.favorites.contains(path)
    }
    fn exists(&self, path: &str) -> bool {
        self.existing_files.contains(path)
    }
    fn journal_file_for(&self, date: &str) -> String {
        format!("journals/{date}.md")
    }
    fn journal_date(&self, path: &str) -> String {
        if let Some(rest) = path.strip_prefix("journals/") {
            rest.strip_suffix(".md").unwrap_or("").to_owned()
        } else {
            String::new()
        }
    }
    fn is_picture(&self, path: &str) -> bool {
        paths::is_picture_path(path)
    }
    fn page_title(&self, path: &str) -> String {
        paths::page_title(path).to_owned()
    }
    fn running_clock_first_text(&self) -> Option<String> {
        self.running_clock.clone()
    }
    fn has_calendars(&self) -> bool {
        self.has_calendars
    }
    fn has_writable_calendars(&self) -> bool {
        self.has_writable_calendars
    }
    fn backups_available(&self) -> bool {
        self.backups_available
    }
    fn is_encrypted_path(&self, path: &str) -> bool {
        brulion_markdown::is_encrypted_note_path(path)
    }
    fn is_page_unlocked(&self, path: &str) -> bool {
        self.unlocked_pages.contains(path)
    }
    fn any_page_unlocked(&self) -> bool {
        !self.unlocked_pages.is_empty()
    }
    fn app_lock_enabled(&self) -> bool {
        self.app_lock_enabled
    }
    fn app_lock_locked(&self) -> bool {
        self.app_lock_locked
    }
    fn habits_enabled(&self) -> bool {
        self.habits_enabled
    }
    fn gym_enabled(&self) -> bool {
        self.gym_enabled
    }
    fn flashcards_enabled(&self) -> bool {
        self.flashcards_enabled
    }
    fn flashcards_due(&self) -> i32 {
        self.flashcards_due
    }
    fn extension_commands(&self) -> Vec<ExtensionCommandInfo> {
        self.ext_commands.clone()
    }
    fn extension_views(&self) -> Vec<ExtensionViewInfo> {
        self.ext_views.clone()
    }
    fn extension_title(&self, extension: &str) -> String {
        self.ext_titles
            .get(extension)
            .cloned()
            .unwrap_or_else(|| extension.to_owned())
    }
    fn extension_view_title(&self, extension: &str, name: &str) -> String {
        format!("{extension}:{name}")
    }
    fn project_ids(&self) -> Vec<String> {
        self.projects.iter().map(|(id, _, _)| id.clone()).collect()
    }
    fn project_exists(&self, id: &str) -> bool {
        self.projects.iter().any(|(pid, _, _)| pid == id)
    }
    fn project_is_scratch(&self, id: &str) -> bool {
        self.projects
            .iter()
            .find(|(pid, _, _)| pid == id)
            .is_some_and(|(_, _, scratch)| *scratch)
    }
    fn project_name(&self, id: &str) -> String {
        self.projects
            .iter()
            .find(|(pid, _, _)| pid == id)
            .map(|(_, name, _)| name.clone())
            .unwrap_or_default()
    }
    fn project_scripts(&self, id: &str) -> Vec<ProjectScriptInfo> {
        self.project_scripts.get(id).cloned().unwrap_or_default()
    }
    fn git_available(&self) -> bool {
        self.git_available
    }
    fn thread_place(&self, path: &str) -> Option<ThreadPlace> {
        self.thread_places.get(path).cloned()
    }
    fn request_ui_action(&mut self, action: &str) {
        self.ui_actions.push(action.to_owned());
    }
    fn navigate(&mut self, route: Route) {
        self.tabs.navigate(0, &route);
    }
    fn open_today(&mut self) {
        let d = self.today(0);
        self.open_journal(&d);
    }
    fn open_journal(&mut self, date: &str) {
        let mut r = route_view("journal");
        r.insert("date".to_owned(), Value::from(date));
        r.insert("path".to_owned(), Value::from(self.journal_file_for(date)));
        self.tabs.navigate(0, &r);
    }
    fn open_periodic_note(&mut self, kind: &str, _date: &str, offset: i32) {
        self.tabs
            .navigate(0, &route_page(format!("periodic/{kind}-{offset}.md")));
    }
    fn quick_capture(&mut self) {
        self.ui_actions.push("capture".to_owned());
    }
    fn lock_all_encrypted(&mut self) {
        self.unlocked_pages.clear();
    }
    fn lock_app_now(&mut self) {
        self.app_lock_locked = true;
    }
    fn create_canvas(&mut self, _folder: &str) -> String {
        self.canvas_counter += 1;
        let p = format!("Untitled canvas {}.canvas", self.canvas_counter);
        self.existing_files.insert(p.clone());
        p
    }
    fn create_extension(&mut self) -> String {
        let p = "extensions/New.md".to_owned();
        self.existing_files.insert(p.clone());
        p
    }
    fn open_page(&mut self, path: &str) {
        self.tabs.navigate(0, &route_page(path));
    }
    fn set_app_mode(&mut self, mode: &str) {
        self.app_mode = mode.to_owned();
    }
    fn reload_extensions(&mut self) {}
    fn clear_extension_selection(&mut self) {}
    fn run_extension_command(&mut self, extension: &str, name: &str, page_path: &str) {
        self.ext_runs
            .push((extension.to_owned(), name.to_owned(), page_path.to_owned()));
    }
    fn toggle_favorite(&mut self, path: &str) {
        if !self.favorites.remove(path) {
            self.favorites.insert(path.to_owned());
        }
    }
    fn set_focus_mode(&mut self, on: bool) {
        self.focus_mode = on;
    }
    fn set_reading_mode(&mut self, on: bool) {
        self.reading_mode = on;
    }
    fn set_typewriter_scrolling(&mut self, on: bool) {
        self.typewriter_scrolling = on;
    }
    fn set_vim_mode(&mut self, on: bool) {
        self.vim_mode = on;
    }
    fn zoom_interface(&mut self, _delta: i32) {}
    fn set_theme_mode(&mut self, mode: &str) {
        self.theme_mode = mode.to_owned();
    }
    fn stop_task_clocks(&mut self) {
        self.running_clock = None;
        self.clocks_stopped += 1;
    }
    fn back(&mut self) {
        self.tabs.back(0);
    }
    fn forward(&mut self) {
        self.tabs.forward(0);
    }
    fn set_side_panel_visible(&mut self, visible: bool) {
        self.side_panel_visible = visible;
    }
    fn request_sync(&mut self) {
        self.sync_requested += 1;
    }
    fn refresh_calendars(&mut self) {
        self.calendars_refreshed += 1;
    }
    fn create_backup_now(&mut self) {
        self.backups_created += 1;
    }
    fn set_language(&mut self, code: &str) {
        self.language = code.to_owned();
    }
    fn toggle_docs_vault(&mut self) {
        self.in_docs_vault = !self.in_docs_vault;
        self.docs_toggled += 1;
    }
    fn close_vault(&mut self) {
        self.vault_closed += 1;
    }
    fn new_tab(&mut self) {
        self.tabs.open(&Route::new(), true);
    }
    fn open_tab(&mut self, route: Route) {
        self.tabs.open(&route, true);
    }
    fn close_tab(&mut self, id: i32) {
        self.tabs.close(id);
    }
    fn next_tab(&mut self) {
        let id = self.tabs.neighbour(1);
        self.tabs.select(id);
    }
    fn previous_tab(&mut self) {
        let id = self.tabs.neighbour(-1);
        self.tabs.select(id);
    }
    fn split_view(&mut self) {
        self.tabs.split(0);
    }
    fn close_split(&mut self) {
        self.tabs.close_split();
    }
    fn open_window(&mut self, route: Route) {
        self.tabs.open_window(&route);
    }
}

fn find_cmd(
    model: &CommandModel,
    host: &FakeCommandHost,
    shortcuts: Option<&ShortcutMap>,
    id: &str,
) -> CommandItem {
    model
        .commands(host, shortcuts)
        .into_iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("missing command {id}"))
}

#[test]
fn commands_and_shortcuts_invariants() {
    let mut host = FakeCommandHost::default();
    let mut model = CommandModel::new();
    let mut shortcuts = ShortcutMap::default();
    model.refresh_shortcut_actions(&host, &mut shortcuts);

    let ids = model.ids(&host);
    let unique: HashSet<&String> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());

    for c in model.commands(&host, Some(&shortcuts)) {
        assert!(!c.title.is_empty(), "empty title for {}", c.id);
        assert!(!c.icon.is_empty(), "empty icon for {}", c.id);
    }

    // Navigation & back.
    assert!(model.run(&mut host, "go.tasks"));
    assert_eq!(host.current_view(), "tasks");
    assert!(model.run(&mut host, "nav.back"));
    assert_eq!(host.current_view(), "journals");
    assert!(!model.run(&mut host, "page.history")); // not on a page

    // Editor commands at home (today's journal).
    assert!(model.run(&mut host, "page.source"));
    assert_eq!(host.ui_actions.last().unwrap(), "toggleSourceMode");
    assert!(model.run(&mut host, "page.mode"));
    assert_eq!(host.ui_actions.last().unwrap(), "toggleNoteMode");
    assert!(model.run(&mut host, "page.addProperty"));
    assert_eq!(host.ui_actions.last().unwrap(), "addProperty");
    let pos_mode = ids.iter().position(|id| id == "page.mode").unwrap();
    let pos_prop = ids.iter().position(|id| id == "page.addProperty").unwrap();
    assert_eq!(pos_prop, pos_mode + 1);

    for (cmd, action) in [
        ("page.copyLink", "copyLink:page"),
        ("block.copyRef", "copyLink:blockRef"),
        ("block.copyLink", "copyLink:blockLink"),
        ("heading.copyLink", "copyLink:heading"),
    ] {
        assert!(ids.iter().any(|i| i == cmd));
        assert!(model.run(&mut host, cmd));
        assert_eq!(host.ui_actions.last().unwrap(), action);
    }
    let pos_copy = ids.iter().position(|id| id == "page.copyLink").unwrap();
    let pos_qr = ids.iter().position(|id| id == "page.qrCode").unwrap();
    assert_eq!(pos_qr, pos_copy + 1);
    assert!(model.run(&mut host, "page.qrCode"));
    assert_eq!(host.ui_actions.last().unwrap(), "qrCode");
    assert_eq!(
        find_cmd(&model, &host, Some(&shortcuts), "block.copyRef").shortcut,
        "Ctrl+Shift+C"
    );

    // Every shortcut action has a valid, non-typing, non-reserved, scope-unique default.
    let actions = model.shortcut_actions(&host);
    assert_eq!(actions[0].id, "palette");
    assert_eq!(actions.len(), ids.len() + 1);
    let mut defaults = HashSet::new();
    for a in &actions {
        assert!(!a.title.is_empty(), "empty action title: {}", a.id);
        if a.default_sequence.is_empty() {
            continue;
        }
        assert_eq!(
            ShortcutMap::normalize(&a.default_sequence),
            a.default_sequence,
            "not normalized: {}",
            a.id
        );
        assert!(
            !ShortcutMap::types_text(&a.default_sequence),
            "types text: {}",
            a.id
        );
        assert!(
            ShortcutMap::reserved_in(&a.default_sequence, &a.scope).is_empty(),
            "reserved: {} ({})",
            a.id,
            a.default_sequence
        );
        let key = format!("{}|{}", a.scope, a.default_sequence);
        assert!(defaults.insert(key), "duplicate default for {}", a.id);
    }

    assert_eq!(shortcuts.sequence("view.focus"), "F8");
    assert!(shortcuts.assign("journal.today", "Ctrl+Alt+J", false));
    assert_eq!(
        find_cmd(&model, &host, Some(&shortcuts), "journal.today").shortcut,
        "Ctrl+Alt+J"
    );
    shortcuts.reset_all();
    assert_eq!(
        find_cmd(&model, &host, Some(&shortcuts), "journal.today").shortcut,
        "Ctrl+J"
    );
}

#[test]
fn argument_rows_and_start_groups() {
    let host = FakeCommandHost::default();
    let model = CommandModel::new();
    let ids = model.ids(&host);

    for (typed, name) in [
        ("new page Ideas", "Ideas"),
        ("New Page   Pomysły na weekend ", "Pomysły na weekend"),
        ("nowa strona Żółw", "Żółw"),
        ("NOWA STRONA Łąka", "Łąka"),
        ("neue Seite Ideen", "Ideen"),
        ("new page: Ideas", "Ideas"),
    ] {
        let rows = model.argument_rows(&host, typed);
        assert_eq!(rows.len(), 1, "typed: {typed}");
        assert_eq!(rows[0].id, "page.new", "typed: {typed}");
        assert_eq!(rows[0].argument, name, "typed: {typed}");
        assert!(rows[0].title.contains(name), "typed: {typed}");
        assert!(!rows[0].icon.is_empty(), "typed: {typed}");
    }
    for typed in [
        "new page",
        "new page ",
        "new pages",
        "new pageIdeas",
        "theme",
        "",
        "new",
        "new page:",
        "new page: ",
    ] {
        assert!(
            model.argument_rows(&host, typed).is_empty(),
            "typed: {typed}"
        );
    }

    let groups = model.start_groups(&["theme.toggle".to_owned()]);
    assert!(groups.len() >= 3);
    assert!(!groups[0].title.is_empty());
    assert_eq!(groups[0].ids, vec!["theme.toggle"]);
    let mut listed = 0;
    for g in &groups {
        assert!(!g.title.is_empty());
        for id in &g.ids {
            assert!(ids.contains(id), "unknown start group id: {id}");
            listed += 1;
        }
    }
    assert!(listed <= 15);
}

#[test]
fn theme_modes_source_pictures_and_folders() {
    let mut host = FakeCommandHost::default();
    let model = CommandModel::new();

    // Theme titles & keywords.
    host.theme_mode = "dark".to_owned();
    assert_eq!(
        find_cmd(&model, &host, None, "theme.toggle").title,
        "Switch to light theme"
    );
    host.theme_mode = "light".to_owned();
    assert_eq!(
        find_cmd(&model, &host, None, "theme.toggle").title,
        "Switch to dark theme"
    );
    let kw = find_cmd(&model, &host, None, "theme.toggle").keywords;
    for word in ["theme", "dark", "light", "appearance"] {
        assert!(kw.contains(word), "missing keyword {word}");
    }
    assert!(
        find_cmd(&model, &host, None, "settings.appearance")
            .keywords
            .contains("theme")
    );
    assert!(find_cmd(&model, &host, None, "theme.system").enabled);
    assert!(model.run(&mut host, "theme.system"));
    assert_eq!(host.theme_mode, "system");
    assert!(!find_cmd(&model, &host, None, "theme.system").enabled);
    assert!(
        find_cmd(&model, &host, None, "block.copyRef")
            .keywords
            .is_empty()
    );

    // Focus, typewriter, vim toggles.
    assert!(model.run(&mut host, "view.focus"));
    assert!(host.focus_mode);
    assert_eq!(
        find_cmd(&model, &host, None, "view.focus").title,
        "Leave focus mode"
    );
    assert!(model.run(&mut host, "view.focus"));
    assert!(!host.focus_mode);

    assert!(model.run(&mut host, "view.typewriter"));
    assert!(host.typewriter_scrolling);
    assert!(model.run(&mut host, "view.vim"));
    assert!(host.vim_mode);
    assert_eq!(
        find_cmd(&model, &host, None, "view.vim").title,
        "Turn off Vim keys"
    );

    // Task clocks.
    assert!(!model.run(&mut host, "task.stopClocks"));
    host.running_clock = Some("Napisać testy".to_owned());
    assert_eq!(
        find_cmd(&model, &host, None, "task.stopClocks").subtitle,
        "Napisać testy"
    );
    assert!(model.run(&mut host, "task.stopClocks"));
    assert_eq!(host.clocks_stopped, 1);

    // Source mode disables block/property commands, keeps page link/QR/source.
    host.source_mode_shown = true;
    for cmd in [
        "block.copyRef",
        "block.copyLink",
        "heading.copyLink",
        "page.addProperty",
    ] {
        assert!(!find_cmd(&model, &host, None, cmd).enabled, "{cmd}");
        assert!(!model.run(&mut host, cmd), "{cmd}");
    }
    for cmd in ["page.copyLink", "page.qrCode", "page.source"] {
        assert!(find_cmd(&model, &host, None, cmd).enabled, "{cmd}");
    }
    host.source_mode_shown = false;

    // Picture attachment: page.source works, page.mode and block commands are off.
    host.open_page("assets/łąka.svg");
    assert!(!model.run(&mut host, "page.mode"));
    assert!(model.run(&mut host, "page.source"));
    assert!(!model.run(&mut host, "block.copyRef"));
    assert!(!model.run(&mut host, "page.addProperty"));

    // Order of canvas, folder, encryption, lock commands after page.new.
    host.open_page("Strona.md");
    let order = model.ids(&host);
    let pos_new = order.iter().position(|i| i == "page.new").unwrap();
    assert_eq!(
        &order[pos_new + 1..pos_new + 6],
        &[
            "canvas.new",
            "folder.new",
            "page.move",
            "page.reveal",
            "page.trash"
        ]
    );
    let pos_trash = order.iter().position(|i| i == "page.trash").unwrap();
    assert_eq!(
        &order[pos_trash + 1..pos_trash + 3],
        &["encrypt.newPage", "app.lock"]
    );

    // New canvas creates and opens in canvas view.
    assert!(model.run(&mut host, "canvas.new"));
    assert_eq!(host.current_view(), "canvas");
    assert!(route_string(&host.current_route(), "path").ends_with(".canvas"));

    // Journal reveal only when file exists; move off for journal route, on for page route.
    host.open_journal("2026-10-13");
    assert!(!model.run(&mut host, "page.reveal"));
    host.existing_files
        .insert("journals/2026-10-12.md".to_owned());
    host.open_journal("2026-10-12");
    assert!(model.run(&mut host, "page.reveal"));
    assert!(!model.run(&mut host, "page.move"));
    host.open_page("journals/2026-10-12.md");
    assert!(model.run(&mut host, "page.reveal"));
    assert!(model.run(&mut host, "page.move"));

    // Language switch cycles en -> pl -> de -> en.
    assert_eq!(host.language, "en");
    assert!(model.run(&mut host, "language.switch"));
    assert_eq!(host.language, "pl");
    assert!(model.run(&mut host, "language.switch"));
    assert_eq!(host.language, "de");
    assert!(model.run(&mut host, "language.switch"));
    assert_eq!(host.language, "en");
}

#[test]
fn code_mode_commands_and_new_thread_project() {
    let mut host = FakeCommandHost::default();
    host.projects
        .push(("proj1".to_owned(), "Kalkulator żółwia".to_owned(), false));
    host.projects
        .push(("scratch".to_owned(), "No project".to_owned(), true));
    host.project_scripts.insert(
        "proj1".to_owned(),
        vec![
            ProjectScriptInfo {
                id: "testy".to_owned(),
                name: "Testy".to_owned(),
                command: "ctest".to_owned(),
                icon_name: "circle-check".to_owned(),
                shortcut: "Ctrl+Alt+T".to_owned(),
            },
            ProjectScriptInfo {
                id: "budowanie".to_owned(),
                name: "Budowanie".to_owned(),
                command: "make".to_owned(),
                icon_name: "hammer".to_owned(),
                shortcut: String::new(),
            },
        ],
    );

    let mut model = CommandModel::new();
    let mut shortcuts = ShortcutMap::default();

    // New look new_thread_project skips scratch and falls back to :notes when no project exists.
    host.new_look = true;
    host.navigate(route_view("code"));
    assert_eq!(model.new_thread_project(&host), "proj1");
    host.projects.retain(|(id, _, _)| id != "proj1");
    assert_eq!(model.new_thread_project(&host), NOTES_PROJECT_ID);
    host.projects.insert(
        0,
        ("proj1".to_owned(), "Kalkulator żółwia".to_owned(), false),
    );
    host.new_look = false;

    host.app_mode = "code".to_owned();
    let mut r = route_view("code");
    r.insert("new".to_owned(), Value::Bool(true));
    r.insert("project".to_owned(), Value::from("proj1"));
    host.navigate(r);
    model.refresh_shortcut_actions(&host, &mut shortcuts);

    assert!(model.ids(&host).contains(&"code.newLocalThread".to_owned()));
    assert_eq!(shortcuts.sequence("code.openInEditor"), "Ctrl+O");
    assert_eq!(shortcuts.sequence("page.switch"), "Ctrl+O");
    assert_eq!(shortcuts.scope_of("code.openInEditor"), "code");
    assert_eq!(shortcuts.sequence("code.toggleChanges"), "Ctrl+D");
    assert_eq!(shortcuts.sequence("code.newThread"), "Ctrl+Shift+O");
    assert_eq!(shortcuts.sequence("code.renameThread"), "F2");
    assert_eq!(shortcuts.sequence("page.rename"), "F2");
    assert!(shortcuts.title("code.branches").starts_with("Code mode: "));

    let testy = "code.script.proj1.testy";
    let build = "code.script.proj1.budowanie";
    assert!(model.ids(&host).contains(&testy.to_owned()));
    assert!(model.ids(&host).contains(&build.to_owned()));
    assert_eq!(shortcuts.sequence(testy), "Ctrl+Alt+T");

    let testy_item = find_cmd(&model, &host, Some(&shortcuts), testy);
    assert_eq!(testy_item.title, "Run: Testy — Kalkulator żółwia");
    assert_eq!(testy_item.shortcut, "Ctrl+Alt+T");
    assert_eq!(testy_item.icon, "circle-check");

    host.ui_actions.clear();
    assert!(model.run(&mut host, "code.branches"));
    assert!(model.run(&mut host, testy));
    assert!(model.run(&mut host, "code.toggleChanges"));
    assert!(!model.run(&mut host, "code.renameThread")); // new thread: no path yet
    assert_eq!(
        host.ui_actions,
        vec!["code:branches", "code:script:testy", "code:toggleChanges"]
    );

    assert!(model.run(&mut host, "code.newLocalThread"));
    assert_eq!(route_string(&host.current_route(), "env"), "local");
    assert_eq!(route_string(&host.current_route(), "project"), "proj1");

    // In Notes mode: no project scripts, code.branches off.
    host.app_mode = "notes".to_owned();
    host.navigate(route_view("tasks"));
    assert!(!model.ids(&host).contains(&testy.to_owned()));
    assert!(!model.run(&mut host, "code.branches"));
}

#[test]
fn tab_split_extension_and_language_events() {
    let mut host = FakeCommandHost::default();
    let mut model = CommandModel::new();
    let mut shortcuts = ShortcutMap::default();

    // Split & tab commands.
    assert!(model.run(&mut host, "view.split"));
    assert_ne!(host.split_tab(), 0);
    assert!(!model.run(&mut host, "view.split")); // already split
    assert!(model.run(&mut host, "view.closeSplit"));
    assert_eq!(host.split_tab(), 0);
    assert!(model.run(&mut host, "tab.new"));
    assert_eq!(host.tab_count(), 3);
    assert!(model.run(&mut host, "tab.previous"));
    assert!(model.run(&mut host, "tab.next"));
    assert!(model.run(&mut host, "tab.close"));
    assert_eq!(host.tab_count(), 2);
    assert!(model.run(&mut host, "tab.duplicate"));
    assert_eq!(host.tab_count(), 3);
    assert!(model.run(&mut host, "window.open"));
    assert_eq!(host.tabs.windows().len(), 1);

    // Extension command shortcut deduplication & execution.
    host.ext_titles
        .insert("licznik".to_owned(), "Licznik słów".to_owned());
    host.ext_commands.push(ExtensionCommandInfo {
        extension: "licznik".to_owned(),
        name: "count".to_owned(),
        label: "Policz słowa".to_owned(),
        key: "Ctrl+Alt+K".to_owned(),
        palette: true,
        needs_block: false,
    });
    host.ext_commands.push(ExtensionCommandInfo {
        extension: "licznik".to_owned(),
        name: "clash".to_owned(),
        label: "Konflikt".to_owned(),
        key: "Ctrl+J".to_owned(), // already taken by journal.today
        palette: true,
        needs_block: false,
    });
    model.on_language_changed(&host, &mut shortcuts);
    assert_eq!(
        model.take_events(),
        vec![CommandModelEvent::CommandsChanged]
    );
    assert_eq!(
        shortcuts.title("ext.licznik.count"),
        "Licznik słów: Policz słowa"
    );
    assert_eq!(shortcuts.sequence("ext.licznik.count"), "Ctrl+Alt+K");
    assert_eq!(shortcuts.sequence("ext.licznik.clash"), "");

    host.open_page("Notatka.md");
    assert!(model.run(&mut host, "ext.licznik.count"));
    assert_eq!(
        host.ext_runs,
        vec![(
            "licznik".to_owned(),
            "count".to_owned(),
            "Notatka.md".to_owned()
        )]
    );
}
