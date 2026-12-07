//! The commands of the command palette (`src/app/shell/commandmodel.h/.cpp`, Ctrl+K):
//! navigation, journals, new page, quick capture, editor modes and links, encryption, extensions,
//! Code mode and project scripts, theme, language, sync, tabs, backups, settings and about.
//!
//! All app/workspace/settings queries and actions go through the narrow [`CommandHost`] trait
//! (R7); model change notifications are [`CommandModelEvent`]s taken with
//! [`CommandModel::take_events`]. Interface texts use [`brulion_tr::tr!`] in the exact C++
//! context `"brulion::shell::CommandModel"`.

use std::collections::HashSet;

use brulion_dates::{UiLocale, language_code, language_name, ui_locale_or, ui_locales};
use brulion_qt::{left, simplified};
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_util::paths;

use crate::navigation::{Route, Value, route_string, route_view};
use crate::shortcutmap::{ShortcutAction, ShortcutMap};

/// Special project id representing conversations about the notebook (`CodeProjects::NotesId`).
pub const NOTES_PROJECT_ID: &str = ":notes";

/// Extension command descriptor (`extensions::CommandInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtensionCommandInfo {
    pub extension: String,
    pub name: String,
    pub label: String,
    pub key: String,
    pub palette: bool,
    pub needs_block: bool,
}

/// Extension view descriptor (`extensions::ViewInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtensionViewInfo {
    pub extension: String,
    pub name: String,
    pub label: String,
    pub icon: String,
}

/// Code project script descriptor (`CodeProjects::scripts`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProjectScriptInfo {
    pub id: String,
    pub name: String,
    pub command: String,
    pub icon_name: String,
    pub shortcut: String,
}

/// Where an agent thread lives (`WorkspaceChats::threadPlace`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ThreadPlace {
    pub project: String,
}

/// One row of [`CommandModel::commands`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub shortcut: String,
    pub enabled: bool,
    pub keywords: String,
}

/// One group of [`CommandModel::start_groups`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartGroup {
    pub title: String,
    pub ids: Vec<String>,
}

/// One row of [`CommandModel::argument_rows`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgumentRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub argument: String,
}

/// Events emitted by [`CommandModel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandModelEvent {
    CommandsChanged,
}

/// Narrow host seam for [`CommandModel`] (replaces `AppController`, `Workspace`, `AppSettings`).
pub trait CommandHost {
    // ---- App / navigation state ----
    fn is_ready(&self) -> bool;
    fn current_route(&self) -> Route;
    fn can_go_back(&self) -> bool;
    fn can_go_forward(&self) -> bool;
    fn tab_count(&self) -> usize;
    fn split_tab(&self) -> i32;
    fn focused_tab(&self) -> i32;
    fn side_panel_allowed(&self) -> bool;
    fn side_panel_visible(&self) -> bool;
    fn windows_allowed(&self) -> bool;
    fn source_mode_shown(&self) -> bool;
    fn interface_scale_supported(&self) -> bool;
    fn sync_available(&self) -> bool;
    fn in_docs_vault(&self) -> bool;
    fn docs_vault_path(&self) -> String;
    fn media_supported(&self) -> bool;
    /// ISO date string `"YYYY-MM-DD"` of today shifted by `offset_days`.
    fn today(&self, offset_days: i32) -> String;

    // ---- Settings ----
    fn language(&self) -> String;
    fn theme_mode(&self) -> String;
    fn system_color_scheme_light(&self) -> bool;
    fn focus_mode(&self) -> bool;
    fn reading_mode(&self) -> bool;
    fn typewriter_scrolling(&self) -> bool;
    fn vim_mode(&self) -> bool;
    fn assistant_enabled(&self) -> bool;
    fn app_mode(&self) -> String;
    fn new_look(&self) -> bool;
    fn last_code_project(&self) -> String;

    // ---- Workspace ----
    fn is_favorite(&self, path: &str) -> bool;
    fn exists(&self, path: &str) -> bool;
    fn journal_file_for(&self, date: &str) -> String;
    fn journal_date(&self, path: &str) -> String;
    fn is_picture(&self, path: &str) -> bool;
    fn page_title(&self, path: &str) -> String;
    /// Text of the first currently running task clock (`None` if no timer runs).
    fn running_clock_first_text(&self) -> Option<String>;
    fn has_calendars(&self) -> bool;
    fn has_writable_calendars(&self) -> bool;
    fn backups_available(&self) -> bool;

    // ---- Encryption & lock ----
    fn is_encrypted_path(&self, path: &str) -> bool;
    fn is_page_unlocked(&self, path: &str) -> bool;
    fn any_page_unlocked(&self) -> bool;
    fn app_lock_enabled(&self) -> bool;
    fn app_lock_locked(&self) -> bool;

    // ---- Extensions ----
    fn habits_enabled(&self) -> bool;
    fn gym_enabled(&self) -> bool;
    fn flashcards_enabled(&self) -> bool;
    fn flashcards_due(&self) -> i32;
    fn extension_commands(&self) -> Vec<ExtensionCommandInfo>;
    fn extension_views(&self) -> Vec<ExtensionViewInfo>;
    fn extension_title(&self, extension: &str) -> String;
    fn extension_view_title(&self, extension: &str, name: &str) -> String;

    // ---- Code mode projects ----
    fn project_ids(&self) -> Vec<String>;
    fn project_exists(&self, id: &str) -> bool;
    fn project_is_scratch(&self, id: &str) -> bool;
    fn project_name(&self, id: &str) -> String;
    fn project_scripts(&self, id: &str) -> Vec<ProjectScriptInfo>;
    fn git_available(&self) -> bool;
    fn thread_place(&self, path: &str) -> Option<ThreadPlace>;

    // ---- Actions invoked by `CommandModel::run` ----
    fn request_ui_action(&mut self, action: &str);
    fn navigate(&mut self, route: Route);
    fn open_today(&mut self);
    fn open_journal(&mut self, date: &str);
    fn open_periodic_note(&mut self, kind: &str, date: &str, offset: i32);
    fn quick_capture(&mut self);
    fn lock_all_encrypted(&mut self);
    fn lock_app_now(&mut self);
    fn create_canvas(&mut self, folder: &str) -> String;
    fn create_extension(&mut self) -> String;
    fn open_page(&mut self, path: &str);
    fn set_app_mode(&mut self, mode: &str);
    fn reload_extensions(&mut self);
    fn clear_extension_selection(&mut self);
    fn run_extension_command(&mut self, extension: &str, name: &str, page_path: &str);
    fn toggle_favorite(&mut self, path: &str);
    fn set_focus_mode(&mut self, on: bool);
    fn set_reading_mode(&mut self, on: bool);
    fn set_typewriter_scrolling(&mut self, on: bool);
    fn set_vim_mode(&mut self, on: bool);
    fn zoom_interface(&mut self, delta: i32);
    fn set_theme_mode(&mut self, mode: &str);
    fn stop_task_clocks(&mut self);
    fn back(&mut self);
    fn forward(&mut self);
    fn set_side_panel_visible(&mut self, visible: bool);
    fn request_sync(&mut self);
    fn refresh_calendars(&mut self);
    fn create_backup_now(&mut self);
    fn set_language(&mut self, code: &str);
    fn toggle_docs_vault(&mut self);
    fn close_vault(&mut self);
    fn new_tab(&mut self);
    fn open_tab(&mut self, route: Route);
    fn close_tab(&mut self, id: i32);
    fn next_tab(&mut self);
    fn previous_tab(&mut self);
    fn split_view(&mut self);
    fn close_split(&mut self);
    fn open_window(&mut self, route: Route);
}

#[derive(Debug, Clone)]
struct Command {
    id: String,
    title: String,
    subtitle: String,
    icon: String,
    shortcut: String,
    enabled: bool,
    scope: String,
}

impl Command {
    fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        icon: impl Into<String>,
        shortcut: impl Into<String>,
        enabled: bool,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            icon: icon.into(),
            shortcut: shortcut.into(),
            enabled,
            scope: String::new(),
        }
    }

    fn with_scope(mut self, scope: impl Into<String>) -> Self {
        self.scope = scope.into();
        self
    }
}

fn next_language(language: &str) -> UiLocale {
    let all = ui_locales();
    let cur = ui_locale_or(language);
    let idx = all.iter().position(|&l| l == cur).unwrap_or(0);
    all[(idx + 1) % all.len()]
}

fn effective_dark(host: &dyn CommandHost) -> bool {
    let mode = host.theme_mode();
    if mode != "system" {
        return mode == "dark";
    }
    !host.system_color_scheme_light()
}

fn combine_keywords(english: &str, translated: String) -> String {
    if translated == english {
        translated
    } else {
        format!("{translated}, {english}")
    }
}

/// The command's search words: the interface language's and the English ones (`""` for none).
fn keywords_of(id: &str) -> String {
    match id {
        "theme.toggle" | "theme.system" => combine_keywords(
            "theme, dark, light, mode, night, day, appearance, colors, color scheme",
            tr!(
                "brulion::shell::CommandModel",
                "theme, dark, light, mode, night, day, appearance, colors, color scheme"
            ),
        ),
        "settings.appearance" => combine_keywords(
            "theme, dark, light, appearance, accent, colors, font, text size, look, style",
            tr!(
                "brulion::shell::CommandModel",
                "theme, dark, light, appearance, accent, colors, font, text size, look, style"
            ),
        ),
        "go.settings" => combine_keywords(
            "preferences, options, configuration, setup",
            tr!(
                "brulion::shell::CommandModel",
                "preferences, options, configuration, setup"
            ),
        ),
        "settings.shortcuts" | "shortcuts.sheet" => combine_keywords(
            "keys, hotkeys, keybindings, bindings, cheat sheet, help",
            tr!(
                "brulion::shell::CommandModel",
                "keys, hotkeys, keybindings, bindings, cheat sheet, help"
            ),
        ),
        "page.new" => combine_keywords(
            "note, create, add, file, document",
            tr!(
                "brulion::shell::CommandModel",
                "note, create, add, file, document"
            ),
        ),
        "page.switch" => combine_keywords(
            "open, find, quick switcher, jump, note",
            tr!(
                "brulion::shell::CommandModel",
                "open, find, quick switcher, jump, note"
            ),
        ),
        "journal.today" => combine_keywords(
            "daily note, diary, day, today, date",
            tr!(
                "brulion::shell::CommandModel",
                "daily note, diary, day, today, date"
            ),
        ),
        "capture" => combine_keywords(
            "inbox, jot, quick note, add",
            tr!(
                "brulion::shell::CommandModel",
                "inbox, jot, quick note, add"
            ),
        ),
        "go.search" | "page.find" => combine_keywords(
            "find, look up, full-text, grep",
            tr!(
                "brulion::shell::CommandModel",
                "find, look up, full-text, grep"
            ),
        ),
        "go.tasks" => combine_keywords(
            "todo, to-do, checklist, due, agenda",
            tr!(
                "brulion::shell::CommandModel",
                "todo, to-do, checklist, due, agenda"
            ),
        ),
        "go.calendar" => combine_keywords(
            "month, week, schedule, events, dates",
            tr!(
                "brulion::shell::CommandModel",
                "month, week, schedule, events, dates"
            ),
        ),
        "go.graph" => combine_keywords(
            "map, network, links, connections",
            tr!(
                "brulion::shell::CommandModel",
                "map, network, links, connections"
            ),
        ),
        "go.trash" => combine_keywords(
            "deleted, bin, restore, recycle",
            tr!(
                "brulion::shell::CommandModel",
                "deleted, bin, restore, recycle"
            ),
        ),
        "page.trash" => combine_keywords(
            "delete, remove",
            tr!("brulion::shell::CommandModel", "delete, remove"),
        ),
        "page.rename" => combine_keywords(
            "title, name",
            tr!("brulion::shell::CommandModel", "title, name"),
        ),
        "page.source" => combine_keywords(
            "raw, code, plain text, edit source",
            tr!(
                "brulion::shell::CommandModel",
                "raw, code, plain text, edit source"
            ),
        ),
        "page.mode" => combine_keywords(
            "outline, outliner, document, bullets, blocks",
            tr!(
                "brulion::shell::CommandModel",
                "outline, outliner, document, bullets, blocks"
            ),
        ),
        "page.export" | "page.print" => combine_keywords(
            "pdf, docx, html, save as, print",
            tr!(
                "brulion::shell::CommandModel",
                "pdf, docx, html, save as, print"
            ),
        ),
        "go.sync" | "sync.now" => combine_keywords(
            "syncthing, nextcloud, webdav, cloud, devices",
            tr!(
                "brulion::shell::CommandModel",
                "syncthing, nextcloud, webdav, cloud, devices"
            ),
        ),
        "view.zoomIn" | "view.zoomOut" | "view.zoomReset" => combine_keywords(
            "zoom, scale, font size, text size, bigger, smaller",
            tr!(
                "brulion::shell::CommandModel",
                "zoom, scale, font size, text size, bigger, smaller"
            ),
        ),
        "view.focus" => combine_keywords(
            "zen, distraction-free, full screen, writing",
            tr!(
                "brulion::shell::CommandModel",
                "zen, distraction-free, full screen, writing"
            ),
        ),
        "view.reading" => combine_keywords(
            "read-only, preview, view",
            tr!("brulion::shell::CommandModel", "read-only, preview, view"),
        ),
        "panel.toggle" => combine_keywords(
            "sidebar, backlinks, outline, context, right panel",
            tr!(
                "brulion::shell::CommandModel",
                "sidebar, backlinks, outline, context, right panel"
            ),
        ),
        "language.switch" => combine_keywords(
            "locale, translation, english, polish, german",
            tr!(
                "brulion::shell::CommandModel",
                "locale, translation, english, polish, german"
            ),
        ),
        "vault.switch" => combine_keywords(
            "vault, folder, workspace",
            tr!("brulion::shell::CommandModel", "vault, folder, workspace"),
        ),
        "go.chat" | "ai.newChat" => combine_keywords(
            "assistant, ask, chatbot, llm",
            tr!(
                "brulion::shell::CommandModel",
                "assistant, ask, chatbot, llm"
            ),
        ),
        "about" => combine_keywords(
            "version, license, credits",
            tr!("brulion::shell::CommandModel", "version, license, credits"),
        ),
        "vault.docs" => combine_keywords(
            "help, guide, manual, documentation",
            tr!(
                "brulion::shell::CommandModel",
                "help, guide, manual, documentation"
            ),
        ),
        "go.allPages" => combine_keywords(
            "notes, files, list, index",
            tr!("brulion::shell::CommandModel", "notes, files, list, index"),
        ),
        "go.tags" => combine_keywords(
            "labels, hashtags, categories",
            tr!(
                "brulion::shell::CommandModel",
                "labels, hashtags, categories"
            ),
        ),
        "page.favorite" => combine_keywords(
            "star, bookmark, pin",
            tr!("brulion::shell::CommandModel", "star, bookmark, pin"),
        ),
        "tab.new" | "view.split" => combine_keywords(
            "tab, pane, split, side by side",
            tr!(
                "brulion::shell::CommandModel",
                "tab, pane, split, side by side"
            ),
        ),
        _ => String::new(),
    }
}

fn ui_action_of(id: &str) -> Option<&'static str> {
    match id {
        "page.new" => Some("newPage"),
        "page.newIn" => Some("newPageDialog"),
        "page.switch" => Some("switcher"),
        "page.find" => Some("findInNote"),
        "page.replace" => Some("replaceInNote"),
        "page.rename" => Some("renamePage"),
        "page.export" => Some("exportPage"),
        "page.print" => Some("printPage"),
        "page.source" => Some("toggleSourceMode"),
        "page.mode" => Some("toggleNoteMode"),
        "page.addProperty" => Some("addProperty"),
        "page.saveWebPictures" => Some("saveWebPictures"),
        "page.copyLink" => Some("copyLink:page"),
        "page.qrCode" => Some("qrCode"),
        "voice.record" => Some("recordVoiceNote"),
        "block.copyRef" => Some("copyLink:blockRef"),
        "block.copyLink" => Some("copyLink:blockLink"),
        "heading.copyLink" => Some("copyLink:heading"),
        "task.clock" => Some("taskClock"),
        "task.addDependency" => Some("taskDependency"),
        "ai.rewrite" => Some("writing:rewrite"),
        "ai.continue" => Some("writing:continue"),
        "ai.summarize" => Some("writing:summarize"),
        "folder.new" => Some("newFolder"),
        "page.move" => Some("movePage"),
        "page.reveal" => Some("revealInTree"),
        "page.trash" => Some("trashPage"),
        "encrypt.selection" => Some("encryptSelection"),
        "encrypt.page" => Some("encryptPage"),
        "encrypt.password" => Some("changePagePassword"),
        "encrypt.decrypt" => Some("decryptPage"),
        "encrypt.newPage" => Some("newEncryptedPage"),
        "theme.toggle" => Some("toggleTheme"),
        "shortcuts.sheet" => Some("shortcutsSheet"),
        "about" => Some("about"),
        "terminal.toggle" => Some("terminal:toggle"),
        "terminal.new" => Some("terminal:new"),
        "terminal.splitRight" => Some("terminal:splitRight"),
        "terminal.splitDown" => Some("terminal:splitDown"),
        "terminal.close" => Some("terminal:close"),
        "terminal.next" => Some("terminal:next"),
        "terminal.previous" => Some("terminal:previous"),
        _ => None,
    }
}

fn period_offset(id: &str) -> i32 {
    if id.starts_with("journal.last") {
        -1
    } else if id.starts_with("journal.next") {
        1
    } else {
        0
    }
}

fn insert_after(list: &mut Vec<Command>, id: &str, commands: Vec<Command>) {
    let at = list
        .iter()
        .position(|c| c.id == id)
        .map_or(list.len(), |pos| pos + 1);
    list.splice(at..at, commands);
}

fn build_commands(host: &dyn CommandHost) -> Vec<Command> {
    let ready = host.is_ready();
    let route = host.current_route();
    let view = route_string(&route, "view");
    let on_page = ready && view == "page";
    let in_editor = ready && (on_page || view == "journal" || view == "journals");
    let page_path = route_string(&route, "path");
    let favorite = on_page && host.is_favorite(&page_path);
    let next_lang_name = language_name(next_language(&host.language()));
    let dark = effective_dark(host);

    vec![
        Command::new(
            "journal.today",
            tr!("brulion::shell::CommandModel", "Today's journal"),
            "",
            "notebook-pen",
            "Ctrl+J",
            ready,
        ),
        Command::new(
            "journal.yesterday",
            tr!("brulion::shell::CommandModel", "Yesterday's journal"),
            "",
            "calendar-days",
            "",
            ready,
        ),
        Command::new(
            "journal.tomorrow",
            tr!("brulion::shell::CommandModel", "Tomorrow's journal"),
            "",
            "calendar-plus",
            "",
            ready,
        ),
        Command::new(
            "journal.week",
            tr!("brulion::shell::CommandModel", "This week's note"),
            tr!("brulion::shell::CommandModel", "Weekly note"),
            "calendar-range",
            "Ctrl+Alt+W",
            ready,
        ),
        Command::new(
            "journal.lastWeek",
            tr!("brulion::shell::CommandModel", "Last week's note"),
            tr!("brulion::shell::CommandModel", "Weekly note"),
            "calendar-range",
            "",
            ready,
        ),
        Command::new(
            "journal.nextWeek",
            tr!("brulion::shell::CommandModel", "Next week's note"),
            tr!("brulion::shell::CommandModel", "Weekly note"),
            "calendar-range",
            "",
            ready,
        ),
        Command::new(
            "journal.month",
            tr!("brulion::shell::CommandModel", "This month's note"),
            tr!("brulion::shell::CommandModel", "Monthly note"),
            "calendar-days",
            "Ctrl+Alt+M",
            ready,
        ),
        Command::new(
            "journal.lastMonth",
            tr!("brulion::shell::CommandModel", "Last month's note"),
            tr!("brulion::shell::CommandModel", "Monthly note"),
            "calendar-days",
            "",
            ready,
        ),
        Command::new(
            "journal.nextMonth",
            tr!("brulion::shell::CommandModel", "Next month's note"),
            tr!("brulion::shell::CommandModel", "Monthly note"),
            "calendar-days",
            "",
            ready,
        ),
        Command::new(
            "page.new",
            tr!("brulion::shell::CommandModel", "New page"),
            tr!(
                "brulion::shell::CommandModel",
                "Shift+Enter: choose its folder and mode"
            ),
            "square-pen",
            "Ctrl+N",
            ready,
        ),
        Command::new(
            "page.newIn",
            tr!("brulion::shell::CommandModel", "New page in a folder…"),
            tr!(
                "brulion::shell::CommandModel",
                "Choose its folder and note mode"
            ),
            "folder-plus",
            "",
            ready,
        ),
        Command::new(
            "page.switch",
            tr!("brulion::shell::CommandModel", "Go to page…"),
            "",
            "file-text",
            "Ctrl+O",
            ready,
        ),
        Command::new(
            "capture",
            tr!("brulion::shell::CommandModel", "Quick capture"),
            tr!(
                "brulion::shell::CommandModel",
                "Add a note to today's journal"
            ),
            "plus",
            "Ctrl+Shift+N",
            ready,
        ),
        Command::new(
            "voice.record",
            tr!("brulion::shell::CommandModel", "Record voice note"),
            tr!(
                "brulion::shell::CommandModel",
                "Into the note on screen, or today's journal; transcribed on this device"
            ),
            "mic",
            "",
            ready && host.media_supported(),
        ),
        Command::new(
            "go.journals",
            tr!("brulion::shell::CommandModel", "Journals"),
            "",
            "book-open",
            "",
            ready,
        ),
        Command::new(
            "go.calendar",
            tr!("brulion::shell::CommandModel", "Calendar"),
            "",
            "calendar",
            "",
            ready,
        ),
        Command::new(
            "go.tasks",
            tr!("brulion::shell::CommandModel", "Tasks"),
            "",
            "list-todo",
            "",
            ready,
        ),
        Command::new(
            "go.habits",
            tr!("brulion::shell::CommandModel", "Habits"),
            tr!(
                "brulion::shell::CommandModel",
                "Tick today's habits, streaks, month view"
            ),
            "flame",
            "",
            ready,
        ),
        Command::new(
            "go.allPages",
            tr!("brulion::shell::CommandModel", "All pages"),
            "",
            "files",
            "",
            ready,
        ),
        Command::new(
            "go.tags",
            tr!("brulion::shell::CommandModel", "Tags"),
            "",
            "tags",
            "",
            ready,
        ),
        Command::new(
            "go.graph",
            tr!("brulion::shell::CommandModel", "Graph"),
            "",
            "waypoints",
            "",
            ready,
        ),
        Command::new(
            "go.search",
            tr!("brulion::shell::CommandModel", "Search"),
            "",
            "search",
            "Ctrl+Shift+F",
            ready,
        ),
        Command::new(
            "page.find",
            tr!("brulion::shell::CommandModel", "Find in note"),
            tr!("brulion::shell::CommandModel", "And replace"),
            "search",
            "Ctrl+F",
            in_editor,
        ),
        Command::new(
            "page.replace",
            tr!("brulion::shell::CommandModel", "Find and replace in note"),
            "",
            "search",
            "Ctrl+H",
            in_editor,
        ),
        Command::new(
            "go.replace",
            tr!("brulion::shell::CommandModel", "Replace in notebook"),
            tr!(
                "brulion::shell::CommandModel",
                "Find and replace in every note, with a preview"
            ),
            "search",
            "",
            ready && !host.in_docs_vault(),
        ),
        Command::new(
            "page.favorite",
            if favorite {
                tr!("brulion::shell::CommandModel", "Remove from favorites")
            } else {
                tr!("brulion::shell::CommandModel", "Add to favorites")
            },
            "",
            "star",
            "",
            on_page,
        ),
        Command::new(
            "page.history",
            tr!("brulion::shell::CommandModel", "Page history"),
            "",
            "history",
            "",
            on_page,
        ),
        Command::new(
            "page.export",
            tr!("brulion::shell::CommandModel", "Export page…"),
            tr!("brulion::shell::CommandModel", "Markdown, HTML, PDF, Word"),
            "share",
            "",
            on_page,
        ),
        Command::new(
            "page.print",
            tr!("brulion::shell::CommandModel", "Print page…"),
            tr!("brulion::shell::CommandModel", "Or save it as PDF"),
            "printer",
            "Ctrl+P",
            on_page,
        ),
        Command::new(
            "page.publish",
            tr!("brulion::shell::CommandModel", "Publish page…"),
            tr!(
                "brulion::shell::CommandModel",
                "GitHub Pages, Nextcloud, your own server"
            ),
            "globe",
            "",
            on_page && !host.in_docs_vault(),
        ),
        Command::new(
            "page.rename",
            tr!("brulion::shell::CommandModel", "Rename page…"),
            "",
            "pencil",
            "F2",
            on_page,
        ),
        Command::new(
            "page.source",
            tr!("brulion::shell::CommandModel", "Markdown source"),
            tr!(
                "brulion::shell::CommandModel",
                "Switch between blocks and the page's text"
            ),
            "code",
            "Ctrl+E",
            in_editor,
        ),
        Command::new(
            "nav.back",
            tr!("brulion::shell::CommandModel", "Back"),
            "",
            "arrow-left",
            "Alt+Left",
            host.can_go_back(),
        ),
        Command::new(
            "nav.forward",
            tr!("brulion::shell::CommandModel", "Forward"),
            "",
            "arrow-right",
            "Alt+Right",
            host.can_go_forward(),
        ),
        Command::new(
            "panel.toggle",
            tr!("brulion::shell::CommandModel", "Toggle side panel"),
            "",
            "panel-right",
            "Ctrl+\\",
            ready,
        ),
        Command::new(
            "view.focus",
            if host.focus_mode() {
                tr!("brulion::shell::CommandModel", "Leave focus mode")
            } else {
                tr!("brulion::shell::CommandModel", "Focus mode")
            },
            tr!(
                "brulion::shell::CommandModel",
                "Only the text, without side bars and toolbars"
            ),
            "maximize",
            "F8",
            true,
        ),
        Command::new(
            "view.reading",
            if host.reading_mode() {
                tr!("brulion::shell::CommandModel", "Leave reading mode")
            } else {
                tr!("brulion::shell::CommandModel", "Reading mode")
            },
            tr!(
                "brulion::shell::CommandModel",
                "Read notes without changing them by accident"
            ),
            if host.reading_mode() { "pencil" } else { "eye" },
            "Ctrl+Shift+E",
            true,
        ),
        Command::new(
            "view.typewriter",
            if host.typewriter_scrolling() {
                tr!(
                    "brulion::shell::CommandModel",
                    "Turn off typewriter scrolling"
                )
            } else {
                tr!("brulion::shell::CommandModel", "Typewriter scrolling")
            },
            tr!(
                "brulion::shell::CommandModel",
                "Keep the line being written in the middle of the screen"
            ),
            "text-select",
            "",
            true,
        ),
        Command::new(
            "view.vim",
            if host.vim_mode() {
                tr!("brulion::shell::CommandModel", "Turn off Vim keys")
            } else {
                tr!("brulion::shell::CommandModel", "Vim keys")
            },
            tr!(
                "brulion::shell::CommandModel",
                "Normal, insert and visual mode in the blocks and the Markdown source"
            ),
            "keyboard",
            "",
            true,
        ),
        Command::new(
            "view.zoomIn",
            tr!("brulion::shell::CommandModel", "Larger interface"),
            tr!("brulion::shell::CommandModel", "Text, buttons and icons"),
            "zoom-in",
            "Ctrl+Alt+=",
            host.interface_scale_supported(),
        ),
        Command::new(
            "view.zoomOut",
            tr!("brulion::shell::CommandModel", "Smaller interface"),
            tr!("brulion::shell::CommandModel", "Text, buttons and icons"),
            "zoom-out",
            "Ctrl+Alt+-",
            host.interface_scale_supported(),
        ),
        Command::new(
            "view.zoomReset",
            tr!("brulion::shell::CommandModel", "Interface size: automatic"),
            tr!("brulion::shell::CommandModel", "As the screen suggests"),
            "monitor",
            "Ctrl+Alt+0",
            host.interface_scale_supported(),
        ),
        Command::new(
            "sync.now",
            tr!("brulion::shell::CommandModel", "Sync now"),
            tr!("brulion::shell::CommandModel", "Nextcloud"),
            "refresh-cw",
            "",
            ready && host.sync_available(),
        ),
        Command::new(
            "go.sync",
            tr!("brulion::shell::CommandModel", "Sync center"),
            "",
            "folder-sync",
            "",
            ready,
        ),
        Command::new(
            "calendars.open",
            tr!("brulion::shell::CommandModel", "Calendars"),
            tr!(
                "brulion::shell::CommandModel",
                "Subscriptions and CalDAV accounts"
            ),
            "calendar-range",
            "",
            ready,
        ),
        Command::new(
            "calendars.refresh",
            tr!("brulion::shell::CommandModel", "Refresh calendars"),
            tr!(
                "brulion::shell::CommandModel",
                "Subscriptions and CalDAV accounts"
            ),
            "refresh-cw",
            "",
            ready && host.has_calendars(),
        ),
        Command::new(
            "calendars.newEvent",
            tr!("brulion::shell::CommandModel", "New event…"),
            tr!("brulion::shell::CommandModel", "In a CalDAV calendar"),
            "calendar-plus",
            "",
            ready && host.has_writable_calendars(),
        ),
        Command::new(
            "go.importExport",
            tr!("brulion::shell::CommandModel", "Import and export"),
            "",
            "import",
            "",
            ready,
        ),
        Command::new(
            "publish.open",
            tr!("brulion::shell::CommandModel", "Publish…"),
            tr!(
                "brulion::shell::CommandModel",
                "Pages on the web: the publishing targets"
            ),
            "globe",
            "",
            ready && !host.in_docs_vault(),
        ),
        Command::new(
            "go.trash",
            tr!("brulion::shell::CommandModel", "Trash"),
            "",
            "trash-2",
            "",
            ready,
        ),
        Command::new(
            "mode.code",
            tr!("brulion::shell::CommandModel", "Code mode"),
            tr!(
                "brulion::shell::CommandModel",
                "Projects and AI agents' threads, as in T3 Code"
            ),
            "code",
            "Ctrl+Shift+L",
            ready && host.app_mode() != "code",
        ),
        Command::new(
            "mode.notes",
            tr!("brulion::shell::CommandModel", "Notes mode"),
            tr!(
                "brulion::shell::CommandModel",
                "The notebook: journal, pages, tasks"
            ),
            "notebook-pen",
            "",
            ready && host.app_mode() == "code",
        ),
        Command::new(
            "code.newThread",
            tr!("brulion::shell::CommandModel", "New thread"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: an AI agent's new thread in a project"
            ),
            "plus",
            "Ctrl+Shift+O",
            ready && (!host.project_ids().is_empty() || host.new_look()),
        )
        .with_scope("code"),
        Command::new(
            "code.addProject",
            tr!("brulion::shell::CommandModel", "Add a project…"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: a folder AI agents work in"
            ),
            "folder-plus",
            "",
            ready,
        ),
        Command::new(
            "code.cloneRepository",
            tr!("brulion::shell::CommandModel", "Clone a repository…"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: a project from GitHub or any git address"
            ),
            "download",
            "",
            ready && host.git_available(),
        ),
        Command::new(
            "code.findFile",
            tr!("brulion::shell::CommandModel", "Go to file…"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: a file of the project by its name"
            ),
            "file-text",
            "",
            ready && view == "code",
        ),
        Command::new(
            "code.search",
            tr!("brulion::shell::CommandModel", "Search in the project"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: text in the project's files"
            ),
            "search",
            "",
            ready && view == "code",
        ),
        Command::new(
            "go.notifications",
            tr!("brulion::shell::CommandModel", "Notifications"),
            tr!(
                "brulion::shell::CommandModel",
                "Reminders, AI answers, agents and extensions that told you something"
            ),
            "bell",
            "",
            ready,
        ),
        Command::new(
            "go.cleanup",
            tr!("brulion::shell::CommandModel", "Clean up"),
            tr!(
                "brulion::shell::CommandModel",
                "Notes and attachments without links"
            ),
            "sparkles",
            "",
            ready,
        ),
        Command::new(
            "theme.toggle",
            if dark {
                tr!("brulion::shell::CommandModel", "Switch to light theme")
            } else {
                tr!("brulion::shell::CommandModel", "Switch to dark theme")
            },
            tr!("brulion::shell::CommandModel", "Appearance"),
            if dark { "theme:light" } else { "theme:dark" },
            "",
            true,
        ),
        Command::new(
            "theme.system",
            tr!("brulion::shell::CommandModel", "Follow the system theme"),
            tr!(
                "brulion::shell::CommandModel",
                "Light or dark as the system is set"
            ),
            "theme:system",
            "",
            host.theme_mode() != "system",
        ),
        Command::new(
            "settings.appearance",
            tr!("brulion::shell::CommandModel", "Appearance settings"),
            tr!(
                "brulion::shell::CommandModel",
                "Theme, accent color, text size, fonts"
            ),
            "palette",
            "",
            ready,
        ),
        Command::new(
            "language.switch",
            tr!("brulion::shell::CommandModel", "Change language"),
            next_lang_name,
            "keyboard",
            "",
            true,
        ),
        Command::new(
            "go.settings",
            tr!("brulion::shell::CommandModel", "Settings"),
            "",
            "settings",
            "Ctrl+,",
            ready,
        ),
        Command::new(
            "shortcuts.sheet",
            tr!("brulion::shell::CommandModel", "Show keyboard shortcuts"),
            tr!("brulion::shell::CommandModel", "Every key at a glance"),
            "keyboard",
            "Ctrl+/",
            true,
        ),
        Command::new(
            "settings.shortcuts",
            tr!("brulion::shell::CommandModel", "Keyboard shortcuts"),
            tr!("brulion::shell::CommandModel", "Change them in Settings"),
            "keyboard",
            "",
            ready,
        ),
        Command::new(
            "vault.docs",
            if host.in_docs_vault() {
                tr!("brulion::shell::CommandModel", "Back to my notebook")
            } else {
                tr!("brulion::shell::CommandModel", "Brulion Documentation")
            },
            tr!("brulion::shell::CommandModel", "Switch notebook"),
            "circle-help",
            "Ctrl+Shift+B",
            !host.docs_vault_path().is_empty(),
        ),
        Command::new(
            "vault.switch",
            tr!("brulion::shell::CommandModel", "Open another notebook…"),
            "",
            "folder-open",
            "",
            ready,
        ),
        Command::new(
            "about",
            tr!("brulion::shell::CommandModel", "About Brulion"),
            "",
            "info",
            "",
            true,
        ),
    ]
}

fn backup_commands(host: &dyn CommandHost) -> Vec<Command> {
    let usable = host.is_ready() && host.backups_available();
    vec![
        Command::new(
            "backup.open",
            tr!("brulion::shell::CommandModel", "Backups"),
            tr!(
                "brulion::shell::CommandModel",
                "Copies of this notebook; restore one"
            ),
            "hard-drive",
            "",
            usable,
        ),
        Command::new(
            "backup.now",
            tr!("brulion::shell::CommandModel", "Create a backup now"),
            "",
            "hard-drive",
            "",
            usable,
        ),
    ]
}

fn folder_commands(host: &dyn CommandHost) -> Vec<Command> {
    let ready = host.is_ready();
    let route = host.current_route();
    let view = route_string(&route, "view");
    let path = route_string(&route, "path");
    let on_page = ready && view == "page";
    let journal_path = if !path.is_empty() {
        path
    } else {
        host.journal_file_for(&route_string(&route, "date"))
    };
    let on_file = on_page || (ready && view == "journal" && host.exists(&journal_path));
    vec![
        Command::new(
            "folder.new",
            tr!("brulion::shell::CommandModel", "New folder…"),
            tr!("brulion::shell::CommandModel", "At the notebook root"),
            "folder-plus",
            "",
            ready,
        ),
        Command::new(
            "page.move",
            tr!("brulion::shell::CommandModel", "Move to…"),
            tr!(
                "brulion::shell::CommandModel",
                "Move the page to another folder"
            ),
            "folder-input",
            "",
            on_page,
        ),
        Command::new(
            "page.reveal",
            tr!("brulion::shell::CommandModel", "Show in tree"),
            tr!(
                "brulion::shell::CommandModel",
                "The page in the sidebar's folders"
            ),
            "folder-tree",
            "",
            on_file,
        ),
        Command::new(
            "page.trash",
            tr!("brulion::shell::CommandModel", "Move to trash"),
            tr!(
                "brulion::shell::CommandModel",
                "The open page or file; you can restore it from the trash"
            ),
            "trash-2",
            "",
            on_file,
        ),
    ]
}

fn tab_commands(host: &dyn CommandHost) -> Vec<Command> {
    let ready = host.is_ready();
    let several = ready && host.tab_count() > 1;
    let wide = ready && host.side_panel_allowed();
    vec![
        Command::new(
            "tab.new",
            tr!("brulion::shell::CommandModel", "New tab"),
            "",
            "plus",
            "Ctrl+T",
            ready,
        ),
        Command::new(
            "tab.duplicate",
            tr!("brulion::shell::CommandModel", "Open in new tab"),
            tr!(
                "brulion::shell::CommandModel",
                "The view shown, in a tab of its own"
            ),
            "copy",
            "",
            ready,
        ),
        Command::new(
            "tab.close",
            tr!("brulion::shell::CommandModel", "Close tab"),
            "",
            "x",
            "Ctrl+W",
            ready,
        ),
        Command::new(
            "tab.next",
            tr!("brulion::shell::CommandModel", "Next tab"),
            "",
            "chevron-right",
            "Ctrl+Tab",
            several,
        ),
        Command::new(
            "tab.previous",
            tr!("brulion::shell::CommandModel", "Previous tab"),
            "",
            "chevron-left",
            "Ctrl+Shift+Tab",
            several,
        ),
        Command::new(
            "view.split",
            tr!("brulion::shell::CommandModel", "Split view"),
            tr!(
                "brulion::shell::CommandModel",
                "A second pane beside this one"
            ),
            "columns-2",
            "",
            wide && host.split_tab() == 0,
        ),
        Command::new(
            "view.closeSplit",
            tr!("brulion::shell::CommandModel", "Close split view"),
            "",
            "square",
            "",
            wide && host.split_tab() != 0,
        ),
        Command::new(
            "window.open",
            tr!("brulion::shell::CommandModel", "Open in new window"),
            tr!(
                "brulion::shell::CommandModel",
                "The view shown, in a window of its own"
            ),
            "app-window",
            "",
            ready && host.windows_allowed(),
        ),
    ]
}

fn editor_commands(host: &dyn CommandHost, editor: bool) -> Vec<Command> {
    let route = host.current_route();
    let picture =
        route_string(&route, "view") == "page" && host.is_picture(&route_string(&route, "path"));
    let in_editor = editor && !picture;
    let blocks = in_editor && !host.source_mode_shown();
    let running = host.running_clock_first_text();
    let mut out = vec![
        Command::new(
            "page.mode",
            tr!("brulion::shell::CommandModel", "Toggle note mode"),
            tr!(
                "brulion::shell::CommandModel",
                "Document (like Obsidian) or outline (like Logseq)"
            ),
            "file-text",
            "",
            in_editor,
        ),
        Command::new(
            "page.addProperty",
            tr!("brulion::shell::CommandModel", "Add page property"),
            tr!(
                "brulion::shell::CommandModel",
                "Status, date, tags, aliases… in the page's properties"
            ),
            "plus",
            "Ctrl+;",
            blocks,
        ),
        Command::new(
            "page.copyLink",
            tr!("brulion::shell::CommandModel", "Copy link to page"),
            "[[…]]",
            "link",
            "",
            in_editor,
        ),
        Command::new(
            "page.qrCode",
            tr!("brulion::shell::CommandModel", "Share as QR code…"),
            tr!(
                "brulion::shell::CommandModel",
                "The note's text for another phone's camera, no internet needed"
            ),
            "qr-code",
            "",
            in_editor,
        ),
        Command::new(
            "block.copyRef",
            tr!("brulion::shell::CommandModel", "Copy block reference"),
            "((…))",
            "link",
            "Ctrl+Shift+C",
            blocks,
        ),
        Command::new(
            "block.copyLink",
            tr!("brulion::shell::CommandModel", "Copy link to block"),
            "[[…#^…]]",
            "link",
            "",
            blocks,
        ),
        Command::new(
            "heading.copyLink",
            tr!("brulion::shell::CommandModel", "Copy link to heading"),
            "[[…#…]]",
            "heading",
            "",
            blocks,
        ),
        Command::new(
            "task.clock",
            tr!("brulion::shell::CommandModel", "Start or stop task timer"),
            tr!(
                "brulion::shell::CommandModel",
                "The task at the cursor; the time goes to its LOGBOOK"
            ),
            "clock",
            "",
            blocks,
        ),
        Command::new(
            "task.addDependency",
            tr!("brulion::shell::CommandModel", "Add task dependency…"),
            tr!(
                "brulion::shell::CommandModel",
                "The task at the cursor waits for another one (⛔)"
            ),
            "link",
            "",
            blocks,
        ),
        Command::new(
            "task.stopClocks",
            tr!("brulion::shell::CommandModel", "Stop task timer"),
            running
                .clone()
                .unwrap_or_else(|| tr!("brulion::shell::CommandModel", "No timer runs")),
            "square",
            "",
            running.is_some(),
        ),
        Command::new(
            "page.saveWebPictures",
            tr!(
                "brulion::shell::CommandModel",
                "Save pictures from the internet to notebook"
            ),
            tr!(
                "brulion::shell::CommandModel",
                "Copies in the attachments folder instead of web addresses"
            ),
            "download",
            "",
            blocks,
        ),
    ];
    if host.assistant_enabled() {
        out.push(Command::new(
            "ai.rewrite",
            tr!("brulion::shell::CommandModel", "AI: Rewrite…"),
            tr!(
                "brulion::shell::CommandModel",
                "The selection or the block: shorter, clearer, corrected, translated…"
            ),
            "sparkles",
            "Ctrl+Shift+A",
            in_editor,
        ));
        out.push(Command::new(
            "ai.continue",
            tr!("brulion::shell::CommandModel", "AI: Continue writing"),
            tr!(
                "brulion::shell::CommandModel",
                "The next sentences after the caret"
            ),
            "pencil",
            "",
            in_editor,
        ));
        out.push(Command::new(
            "ai.summarize",
            tr!("brulion::shell::CommandModel", "AI: Summarize"),
            tr!(
                "brulion::shell::CommandModel",
                "A short summary under the selection or the block"
            ),
            "scroll-text",
            "",
            in_editor,
        ));
    }
    out
}

fn extension_icon(extension: &str) -> &'static str {
    match extension {
        "silownia" => "dumbbell",
        "nawyki" => "flame",
        "fiszki" => "layers",
        _ => "puzzle",
    }
}

fn extension_commands(host: &dyn CommandHost, blocks: bool) -> Vec<Command> {
    let mut out = Vec::new();
    let ready = host.is_ready();
    let route = host.current_route();
    if host.gym_enabled() {
        out.push(Command::new(
            "go.gym",
            tr!("brulion::shell::CommandModel", "Gym"),
            tr!(
                "brulion::shell::CommandModel",
                "Today's workout, plans, progress"
            ),
            "dumbbell",
            "",
            ready,
        ));
    }
    if host.flashcards_enabled() {
        let due = host.flashcards_due();
        let subtitle = if due > 0 {
            tr!("brulion::shell::CommandModel", "%n card(s) to study now")
                .replace("%n", &due.to_string())
        } else {
            tr!(
                "brulion::shell::CommandModel",
                "Decks, a review session, statistics"
            )
        };
        out.push(Command::new(
            "go.flashcards",
            tr!("brulion::shell::CommandModel", "Flashcards"),
            subtitle,
            "layers",
            "",
            ready,
        ));
        out.push(Command::new(
            "flashcards.reviewPage",
            tr!("brulion::shell::CommandModel", "Review this page's cards"),
            tr!(
                "brulion::shell::CommandModel",
                "Flashcards: a session of the cards on this page"
            ),
            "layers",
            "",
            ready
                && route_string(&route, "view") == "page"
                && !route_string(&route, "path").is_empty(),
        ));
    }
    for c in host.extension_commands() {
        if c.palette {
            out.push(Command::new(
                format!("ext.{}.{}", c.extension, c.name),
                c.label,
                host.extension_title(&c.extension),
                extension_icon(&c.extension),
                c.key,
                ready && (!c.needs_block || blocks),
            ));
        }
    }
    for v in host.extension_views() {
        if !v.label.is_empty()
            && v.extension != "silownia"
            && v.extension != "nawyki"
            && v.extension != "fiszki"
        {
            let icon = if v.icon.is_empty() {
                extension_icon(&v.extension).to_owned()
            } else {
                v.icon
            };
            out.push(Command::new(
                format!("extview.{}.{}", v.extension, v.name),
                v.label,
                host.extension_title(&v.extension),
                icon,
                "",
                ready,
            ));
        }
    }
    if host.assistant_enabled() {
        out.push(Command::new(
            "ai.newChat",
            tr!("brulion::shell::CommandModel", "AI: new conversation"),
            tr!(
                "brulion::shell::CommandModel",
                "Ask about your notes, or ask to do something in them"
            ),
            "sparkles",
            "",
            ready,
        ));
        out.push(Command::new(
            "go.chat",
            tr!("brulion::shell::CommandModel", "AI chat"),
            tr!(
                "brulion::shell::CommandModel",
                "Conversations with the AI assistant"
            ),
            "message-square",
            "",
            ready,
        ));
    }
    if route_string(&route, "view") == "chat" {
        out.push(Command::new(
            "ai.copyPromptLink",
            tr!("brulion::shell::CommandModel", "AI: Copy prompt link"),
            tr!(
                "brulion::shell::CommandModel",
                "A link that opens a new conversation with this prompt, never sending it"
            ),
            "link",
            "",
            ready,
        ));
    }
    out.push(Command::new(
        "go.console",
        tr!("brulion::shell::CommandModel", "Luau console"),
        tr!(
            "brulion::shell::CommandModel",
            "Evaluate Luau with the notebook's API; what extensions print"
        ),
        "terminal",
        "",
        ready,
    ));
    out.push(Command::new(
        "extensions.runBlock",
        tr!("brulion::shell::CommandModel", "Run Luau block"),
        tr!(
            "brulion::shell::CommandModel",
            "The ```luau block under the cursor, in the console"
        ),
        "play",
        "",
        ready && blocks,
    ));
    out.push(Command::new(
        "extensions.new",
        tr!("brulion::shell::CommandModel", "New extension"),
        tr!(
            "brulion::shell::CommandModel",
            "A page of Luau code that adds commands and views"
        ),
        "puzzle",
        "",
        ready,
    ));
    out.push(Command::new(
        "extensions.reload",
        tr!("brulion::shell::CommandModel", "Reload extensions"),
        tr!(
            "brulion::shell::CommandModel",
            "Start the extensions again from their pages"
        ),
        "refresh-cw",
        "",
        ready,
    ));
    out.push(Command::new(
        "extensions.settings",
        tr!("brulion::shell::CommandModel", "Extensions"),
        tr!(
            "brulion::shell::CommandModel",
            "Settings: built-in extensions and the notebook's own"
        ),
        "puzzle",
        "",
        true,
    ));
    out
}

fn encryption_commands(host: &dyn CommandHost, editor: bool) -> Vec<Command> {
    let route = host.current_route();
    let path = if route_string(&route, "view") == "page" {
        route_string(&route, "path")
    } else {
        String::new()
    };
    let encrypted_page = host.is_encrypted_path(&path);
    let unlocked_page = encrypted_page && host.is_page_unlocked(&path);
    let blocks = editor && !host.source_mode_shown();
    vec![
        Command::new(
            "encrypt.selection",
            tr!("brulion::shell::CommandModel", "Encrypt selection…"),
            tr!(
                "brulion::shell::CommandModel",
                "The selected text under a password, readable in Obsidian with Meld Encrypt"
            ),
            "lock",
            "",
            blocks,
        ),
        Command::new(
            "encrypt.page",
            tr!("brulion::shell::CommandModel", "Encrypt page…"),
            tr!(
                "brulion::shell::CommandModel",
                "The whole page under a password (a .mdenc file, as Meld Encrypt writes it)"
            ),
            "lock",
            "",
            editor && paths::is_markdown(&path) && host.journal_date(&path).is_empty(),
        ),
        Command::new(
            "encrypt.password",
            tr!("brulion::shell::CommandModel", "Change page password…"),
            tr!(
                "brulion::shell::CommandModel",
                "The encrypted page under a new password"
            ),
            "key-round",
            "",
            unlocked_page,
        ),
        Command::new(
            "encrypt.decrypt",
            tr!("brulion::shell::CommandModel", "Decrypt page permanently…"),
            tr!(
                "brulion::shell::CommandModel",
                "The encrypted page becomes an ordinary Markdown page"
            ),
            "lock-open",
            "",
            unlocked_page,
        ),
        Command::new(
            "encrypt.lockAll",
            tr!("brulion::shell::CommandModel", "Lock encrypted notes"),
            tr!(
                "brulion::shell::CommandModel",
                "Forget the passwords typed, lock the open encrypted pages"
            ),
            "lock",
            "",
            host.any_page_unlocked(),
        ),
    ]
}

fn code_project(host: &dyn CommandHost) -> String {
    let route = host.current_route();
    if route_string(&route, "view") != "code" {
        return String::new();
    }
    let path = route_string(&route, "path");
    let mut id = if path.is_empty() {
        route_string(&route, "project")
    } else {
        host.thread_place(&path)
            .map(|p| p.project)
            .unwrap_or_default()
    };
    if id.is_empty() && path.is_empty() {
        id = host.last_code_project();
    }
    if !host.project_exists(&id)
        && path.is_empty()
        && let Some(first) = host.project_ids().into_iter().next()
    {
        id = first;
    }
    if host.project_exists(&id) {
        id
    } else {
        String::new()
    }
}

fn code_commands(host: &dyn CommandHost) -> Vec<Command> {
    let ready = host.is_ready();
    let route = host.current_route();
    let has_projects = !host.project_ids().is_empty();
    let in_code = ready && route_string(&route, "view") == "code" && has_projects;
    let thread = in_code && !route_string(&route, "path").is_empty();
    let mut out = vec![
        Command::new(
            "code.newLocalThread",
            tr!("brulion::shell::CommandModel", "New local thread"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: a new thread in the project's own folder"
            ),
            "hard-drive",
            "Ctrl+Shift+N",
            ready && has_projects,
        )
        .with_scope("code"),
        Command::new(
            "code.previousThread",
            tr!("brulion::shell::CommandModel", "Previous thread"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "arrow-up",
            "Ctrl+Shift+[",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "code.nextThread",
            tr!("brulion::shell::CommandModel", "Next thread"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "arrow-down",
            "Ctrl+Shift+]",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "code.renameThread",
            tr!("brulion::shell::CommandModel", "Rename thread"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "pencil",
            "F2",
            thread,
        )
        .with_scope("code"),
        Command::new(
            "code.branches",
            tr!("brulion::shell::CommandModel", "Branches…"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: switch or create a branch, check out a pull request"
            ),
            "git-branch",
            "Ctrl+Shift+G",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "code.environment",
            tr!(
                "brulion::shell::CommandModel",
                "Where the new thread works…"
            ),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: local, a new worktree or this worktree"
            ),
            "folder-tree",
            "Ctrl+Shift+X",
            in_code && !thread,
        )
        .with_scope("code"),
        Command::new(
            "code.openInEditor",
            tr!("brulion::shell::CommandModel", "Open in editor"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: the thread's folder in your editor"
            ),
            "code",
            "Ctrl+O",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "code.toggleChanges",
            tr!("brulion::shell::CommandModel", "Show or hide the changes"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: the Changes panel"
            ),
            "git-compare",
            "Ctrl+D",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "terminal.toggle",
            tr!("brulion::shell::CommandModel", "Show or hide the terminal"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "terminal",
            "Ctrl+J",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "terminal.new",
            tr!("brulion::shell::CommandModel", "New terminal"),
            tr!(
                "brulion::shell::CommandModel",
                "Code mode: a shell in the thread's folder"
            ),
            "plus",
            "Ctrl+Shift+T",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "terminal.splitRight",
            tr!("brulion::shell::CommandModel", "Split terminal right"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "columns-2",
            "Ctrl+Shift+D",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "terminal.splitDown",
            tr!("brulion::shell::CommandModel", "Split terminal down"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "rows-2",
            "Ctrl+Alt+Shift+D",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "terminal.close",
            tr!("brulion::shell::CommandModel", "Close terminal"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "x",
            "Ctrl+Shift+W",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "terminal.next",
            tr!("brulion::shell::CommandModel", "Next terminal"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "chevron-right",
            "Ctrl+Alt+]",
            in_code,
        )
        .with_scope("code"),
        Command::new(
            "terminal.previous",
            tr!("brulion::shell::CommandModel", "Previous terminal"),
            tr!("brulion::shell::CommandModel", "Code mode"),
            "chevron-left",
            "Ctrl+Alt+[",
            in_code,
        )
        .with_scope("code"),
    ];
    if in_code {
        let project = code_project(host);
        if !project.is_empty() {
            let name = host.project_name(&project);
            for script in host.project_scripts(&project) {
                let cmd_preview = simplified(&script.command);
                out.push(
                    Command::new(
                        format!("code.script.{project}.{}", script.id),
                        tr!(
                            "brulion::shell::CommandModel",
                            "Run: %1 — %2",
                            script.name,
                            name
                        ),
                        left(&cmd_preview, 120),
                        script.icon_name,
                        script.shortcut,
                        true,
                    )
                    .with_scope("code"),
                );
            }
        }
    }
    out
}

fn all_commands(host: &dyn CommandHost) -> Vec<Command> {
    let mut out = build_commands(host);
    insert_after(&mut out, "code.newThread", code_commands(host));
    let editor = out
        .iter()
        .find(|c| c.id == "page.source")
        .is_some_and(|c| c.enabled);
    insert_after(&mut out, "page.source", editor_commands(host, editor));
    insert_after(
        &mut out,
        "go.habits",
        extension_commands(host, editor && !host.source_mode_shown()),
    );
    if !host.habits_enabled() {
        out.retain(|c| c.id != "go.habits");
    }
    insert_after(
        &mut out,
        "go.sync",
        vec![Command::new(
            "go.logs",
            tr!("brulion::shell::CommandModel", "Event log"),
            tr!(
                "brulion::shell::CommandModel",
                "Logs, diagnostics, sync problems"
            ),
            "scroll-text",
            "",
            host.is_ready(),
        )],
    );
    insert_after(&mut out, "page.new", folder_commands(host));
    insert_after(
        &mut out,
        "page.new",
        vec![Command::new(
            "canvas.new",
            tr!("brulion::shell::CommandModel", "New canvas"),
            tr!(
                "brulion::shell::CommandModel",
                "A whiteboard of cards, notes, files and connections (JSON Canvas)"
            ),
            "layout-dashboard",
            "",
            host.is_ready(),
        )],
    );
    insert_after(&mut out, "page.qrCode", encryption_commands(host, editor));
    insert_after(
        &mut out,
        "page.trash",
        vec![
            Command::new(
                "encrypt.newPage",
                tr!("brulion::shell::CommandModel", "New encrypted page…"),
                tr!(
                    "brulion::shell::CommandModel",
                    "A page readable only with its password (Meld Encrypt's format)"
                ),
                "lock",
                "",
                host.is_ready(),
            ),
            Command::new(
                "app.lock",
                tr!("brulion::shell::CommandModel", "Lock Brulion"),
                tr!(
                    "brulion::shell::CommandModel",
                    "The lock screen until the PIN or the phone's lock"
                ),
                "lock-keyhole",
                "",
                host.app_lock_enabled() && !host.app_lock_locked(),
            ),
        ],
    );
    insert_after(&mut out, "nav.forward", tab_commands(host));
    out.extend(backup_commands(host));
    out
}

fn run_tab_command(host: &mut dyn CommandHost, id: &str) -> bool {
    match id {
        "tab.new" => host.new_tab(),
        "tab.duplicate" => {
            let r = host.current_route();
            host.open_tab(r);
        }
        "tab.close" => {
            let focused = host.focused_tab();
            host.close_tab(focused);
        }
        "tab.next" => host.next_tab(),
        "tab.previous" => host.previous_tab(),
        "view.split" => host.split_view(),
        "view.closeSplit" => host.close_split(),
        "window.open" => {
            let r = host.current_route();
            host.open_window(r);
        }
        _ => return false,
    }
    true
}

/// Command palette model: builds commands, shortcut actions, start groups, argument rows, and
/// dispatches command execution through [`CommandHost`].
#[derive(Debug, Default)]
pub struct CommandModel {
    events: Vec<CommandModelEvent>,
}

impl CommandModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take_events(&mut self) -> Vec<CommandModelEvent> {
        std::mem::take(&mut self.events)
    }

    /// Notify that any upstream state affecting commands changed (emits
    /// [`CommandModelEvent::CommandsChanged`]).
    pub fn notify_changed(&mut self) {
        self.events.push(CommandModelEvent::CommandsChanged);
    }

    /// Refresh `shortcuts`' action list if the set of actions (or their titles / defaults / scopes)
    /// changed.
    pub fn refresh_shortcut_actions(
        &mut self,
        host: &dyn CommandHost,
        shortcuts: &mut ShortcutMap,
    ) {
        let actions = self.shortcut_actions(host);
        if actions != shortcuts.actions() {
            shortcuts.set_actions(actions);
        }
    }

    /// Notify language change: rebuilds shortcut actions unconditionally and emits
    /// [`CommandModelEvent::CommandsChanged`].
    pub fn on_language_changed(&mut self, host: &dyn CommandHost, shortcuts: &mut ShortcutMap) {
        let actions = self.shortcut_actions(host);
        shortcuts.set_actions(actions);
        self.events.push(CommandModelEvent::CommandsChanged);
    }

    /// All commands for the palette, with active shortcuts from `shortcuts` (if provided).
    pub fn commands(
        &self,
        host: &dyn CommandHost,
        shortcuts: Option<&ShortcutMap>,
    ) -> Vec<CommandItem> {
        all_commands(host)
            .into_iter()
            .map(|c| {
                let shortcut = match shortcuts {
                    Some(map) if !map.title(&c.id).is_empty() => map.sequence(&c.id).to_owned(),
                    _ => c.shortcut,
                };
                let keywords = keywords_of(&c.id);
                CommandItem {
                    id: c.id,
                    title: c.title,
                    subtitle: c.subtitle,
                    icon: c.icon,
                    shortcut,
                    enabled: c.enabled,
                    keywords,
                }
            })
            .collect()
    }

    /// Ids of all commands in palette order.
    pub fn ids(&self, host: &dyn CommandHost) -> Vec<String> {
        all_commands(host).into_iter().map(|c| c.id).collect()
    }

    /// The groups shown in the palette before anything is typed.
    pub fn start_groups(&self, recent: &[String]) -> Vec<StartGroup> {
        let group = |title: String, ids: &[&str]| StartGroup {
            title,
            ids: ids.iter().map(|&s| s.to_owned()).collect(),
        };
        vec![
            StartGroup {
                title: tr!("brulion::shell::CommandModel", "Recent"),
                ids: recent.to_vec(),
            },
            group(
                tr!("brulion::shell::CommandModel", "Go to"),
                &[
                    "journal.today",
                    "page.switch",
                    "go.search",
                    "go.tasks",
                    "go.calendar",
                ],
            ),
            group(
                tr!("brulion::shell::CommandModel", "Create"),
                &["page.new", "capture", "code.newThread"],
            ),
            group(
                tr!("brulion::shell::CommandModel", "Appearance"),
                &["theme.toggle", "settings.appearance"],
            ),
        ]
    }

    /// The actions [`ShortcutMap`] offers: `"palette"` first, then every command with its default
    /// shortcut and scope.
    pub fn shortcut_actions(&self, host: &dyn CommandHost) -> Vec<ShortcutAction> {
        let mut out = vec![ShortcutAction::new(
            "palette",
            tr!("brulion::shell::CommandModel", "Command palette"),
            "Ctrl+K",
        )];
        let commands = all_commands(host);
        let mut taken: HashSet<String> = HashSet::new();
        taken.insert("Ctrl+K".to_owned());
        for c in &commands {
            if !c.id.starts_with("ext.") && !c.shortcut.is_empty() && c.scope.is_empty() {
                taken.insert(ShortcutMap::normalize(&c.shortcut));
            }
        }
        for c in commands {
            let mut title = match c.id.as_str() {
                "page.favorite" => {
                    tr!(
                        "brulion::shell::CommandModel",
                        "Add to or remove from favorites"
                    )
                }
                "vault.docs" => tr!(
                    "brulion::shell::CommandModel",
                    "Brulion Documentation or back to my notebook"
                ),
                "view.focus" => tr!("brulion::shell::CommandModel", "Focus mode"),
                "view.typewriter" => {
                    tr!("brulion::shell::CommandModel", "Typewriter scrolling")
                }
                "view.vim" => tr!("brulion::shell::CommandModel", "Vim keys"),
                "theme.toggle" => tr!(
                    "brulion::shell::CommandModel",
                    "Switch between light and dark theme"
                ),
                _ => c.title,
            };
            let mut shortcut = c.shortcut;
            if c.scope == "code" && !c.id.starts_with("code.script.") {
                title = tr!("brulion::shell::CommandModel", "Code mode: %1", title);
            }
            if c.id.starts_with("code.script.") {
                let n = ShortcutMap::normalize(&shortcut);
                shortcut = if n.is_empty()
                    || ShortcutMap::types_text(&n)
                    || !ShortcutMap::reserved_in(&n, &c.scope).is_empty()
                {
                    String::new()
                } else {
                    n
                };
            }
            if c.id.starts_with("ext.") {
                title = format!("{}: {title}", c.subtitle);
                let n = ShortcutMap::normalize(&shortcut);
                shortcut = if n.is_empty()
                    || ShortcutMap::types_text(&n)
                    || !ShortcutMap::reserved_use(&n).is_empty()
                    || taken.contains(&n)
                {
                    String::new()
                } else {
                    n
                };
                if !shortcut.is_empty() {
                    taken.insert(shortcut.clone());
                }
            }
            out.push(ShortcutAction {
                id: c.id,
                title,
                default_sequence: shortcut,
                scope: c.scope,
            });
        }
        out
    }

    /// Where `"code.newThread"` starts a thread now: the project shown (a thread's too), else the
    /// last one used, else the first; [`NOTES_PROJECT_ID`] for a conversation about the notebook
    /// shown in Agents; `""` for none.
    pub fn new_thread_project(&self, host: &dyn CommandHost) -> String {
        let now = host.current_route();
        if host.new_look()
            && route_string(&now, "view") == "code"
            && route_string(&now, "path").is_empty()
            && route_string(&now, "project").is_empty()
        {
            let last = host.last_code_project();
            if host.project_exists(&last) || last == NOTES_PROJECT_ID {
                return last;
            }
            for id in host.project_ids() {
                if !host.project_is_scratch(&id) {
                    return id;
                }
            }
            return NOTES_PROJECT_ID.to_owned();
        }
        let mut project = code_project(host);
        if project.is_empty() {
            project = route_string(&now, "project");
        }
        let shown = route_string(&now, "path");
        if project.is_empty()
            && !shown.is_empty()
            && route_string(&now, "view") == "code"
            && host.thread_place(&shown).is_none()
        {
            project = NOTES_PROJECT_ID.to_owned();
        }
        project
    }

    /// Palette rows for a command typed with its argument (e.g. `"new page Ideas"`,
    /// `"nowa strona Żółw"`, `"neue Seite Ideen"`, `"new page: Ideas"`).
    pub fn argument_rows(&self, host: &dyn CommandHost, query: &str) -> Vec<ArgumentRow> {
        let all = all_commands(host);
        let Some(cmd) = all.iter().find(|c| c.id == "page.new") else {
            return Vec::new();
        };
        if !cmd.enabled {
            return Vec::new();
        }
        let translated_name = tr!("brulion::shell::CommandModel", "New page");
        let names = [
            "new page",
            "nowa strona",
            "neue seite",
            translated_name.as_str(),
        ];
        let query_chars = query.chars().count();
        for name in names {
            let n = name.chars().count();
            if query_chars <= n + 1 {
                continue;
            }
            let Some((split_at, _)) = query.char_indices().nth(n) else {
                continue;
            };
            let (prefix, mut rest) = query.split_at(split_at);
            if fold_key(prefix) != fold_key(name) {
                continue;
            }
            if let Some(after) = rest.strip_prefix(':') {
                rest = after;
            }
            if !rest.starts_with(char::is_whitespace) {
                continue;
            }
            let argument = rest.trim();
            if argument.is_empty() {
                continue;
            }
            return vec![ArgumentRow {
                id: cmd.id.clone(),
                title: tr!("brulion::shell::CommandModel", "New page “%1”", argument),
                subtitle: tr!(
                    "brulion::shell::CommandModel",
                    "Create it and start writing"
                ),
                icon: cmd.icon.clone(),
                argument: argument.to_owned(),
            }];
        }
        Vec::new()
    }

    /// Run command `id`; returns `false` when unknown, disabled, or creation failed.
    pub fn run(&self, host: &mut dyn CommandHost, id: &str) -> bool {
        let all = all_commands(host);
        let Some(cmd) = all.iter().find(|c| c.id == id) else {
            return false;
        };
        if !cmd.enabled {
            return false;
        }

        if let Some(action) = ui_action_of(id) {
            host.request_ui_action(action);
            return true;
        }

        match id {
            "journal.today" => host.open_today(),
            "journal.yesterday" => {
                let d = host.today(-1);
                host.open_journal(&d);
            }
            "journal.tomorrow" => {
                let d = host.today(1);
                host.open_journal(&d);
            }
            "journal.week" | "journal.lastWeek" | "journal.nextWeek" => {
                host.open_periodic_note("week", "", period_offset(id));
            }
            "journal.month" | "journal.lastMonth" | "journal.nextMonth" => {
                host.open_periodic_note("month", "", period_offset(id));
            }
            "capture" => host.quick_capture(),
            "encrypt.lockAll" => host.lock_all_encrypted(),
            "app.lock" => host.lock_app_now(),
            "canvas.new" => {
                let path = host.create_canvas("");
                if path.is_empty() {
                    return false;
                }
                host.open_page(&path);
            }
            "extensions.runBlock" => host.request_ui_action("extension:*/run"),
            "extensions.new" => {
                let path = host.create_extension();
                if path.is_empty() {
                    return false;
                }
                host.open_page(&path);
            }
            "mode.code" => host.set_app_mode("code"),
            "mode.notes" => host.set_app_mode("notes"),
            "code.newThread" | "code.newLocalThread" => {
                let project = self.new_thread_project(host);
                host.set_app_mode("code");
                let mut route = route_view("code");
                route.insert("new".to_owned(), Value::Bool(true));
                route.insert("project".to_owned(), Value::String(project));
                if id == "code.newLocalThread" {
                    route.insert("env".to_owned(), Value::String("local".to_owned()));
                }
                host.navigate(route);
            }
            "code.addProject" | "code.cloneRepository" => {
                host.set_app_mode("code");
                let mut route = route_view("code");
                let key = if id == "code.addProject" {
                    "addProject"
                } else {
                    "cloneRepository"
                };
                route.insert(key.to_owned(), Value::Bool(true));
                host.navigate(route);
            }
            "ai.newChat" => {
                let path = route_string(&host.current_route(), "path");
                let page = if path.is_empty() {
                    String::new()
                } else {
                    host.page_title(&path)
                };
                let mut route = route_view("chat");
                route.insert("new".to_owned(), Value::Bool(true));
                route.insert("page".to_owned(), Value::String(page));
                host.navigate(route);
            }
            "ai.copyPromptLink" => host.request_ui_action("chat:copyPromptLink"),
            "flashcards.reviewPage" => {
                let path = route_string(&host.current_route(), "path");
                let deck = format!("page:{}", host.page_title(&path));
                let mut route = route_view("flashcards");
                route.insert("tab".to_owned(), Value::String("review".to_owned()));
                route.insert("deck".to_owned(), Value::String(deck));
                host.navigate(route);
            }
            "extensions.reload" => host.reload_extensions(),
            "extensions.settings" => {
                let mut route = route_view("settings");
                route.insert("section".to_owned(), Value::String("extensions".to_owned()));
                host.navigate(route);
            }
            "page.favorite" => {
                let path = route_string(&host.current_route(), "path");
                host.toggle_favorite(&path);
            }
            "page.publish" => {
                let path = route_string(&host.current_route(), "path");
                let mut route = route_view("importExport");
                route.insert("tab".to_owned(), Value::String("publish".to_owned()));
                route.insert("add".to_owned(), Value::String("page".to_owned()));
                route.insert("path".to_owned(), Value::String(path));
                host.navigate(route);
            }
            "publish.open" => {
                let mut route = route_view("importExport");
                route.insert("tab".to_owned(), Value::String("publish".to_owned()));
                host.navigate(route);
            }
            "page.history" => {
                let path = route_string(&host.current_route(), "path");
                let mut route = route_view("history");
                route.insert("path".to_owned(), Value::String(path));
                host.navigate(route);
            }
            "view.focus" => host.set_focus_mode(!host.focus_mode()),
            "view.reading" => host.set_reading_mode(!host.reading_mode()),
            "view.typewriter" => host.set_typewriter_scrolling(!host.typewriter_scrolling()),
            "view.vim" => host.set_vim_mode(!host.vim_mode()),
            "view.zoomIn" => host.zoom_interface(1),
            "view.zoomOut" => host.zoom_interface(-1),
            "view.zoomReset" => host.zoom_interface(0),
            "settings.shortcuts" => {
                let mut route = route_view("settings");
                route.insert("section".to_owned(), Value::String("shortcuts".to_owned()));
                host.navigate(route);
            }
            "settings.appearance" => {
                let mut route = route_view("settings");
                route.insert("section".to_owned(), Value::String("appearance".to_owned()));
                host.navigate(route);
            }
            "theme.system" => host.set_theme_mode("system"),
            "task.stopClocks" => host.stop_task_clocks(),
            "nav.back" => host.back(),
            "nav.forward" => host.forward(),
            "panel.toggle" => {
                if !host.side_panel_allowed() {
                    host.request_ui_action("toggleContextDrawer");
                } else {
                    host.set_side_panel_visible(!host.side_panel_visible());
                }
            }
            "sync.now" => host.request_sync(),
            "calendars.open" => {
                let mut route = route_view("sync");
                route.insert("tab".to_owned(), Value::String("calendars".to_owned()));
                host.navigate(route);
            }
            "calendars.refresh" => host.refresh_calendars(),
            "calendars.newEvent" => {
                let mut route = route_view("calendar");
                route.insert("open".to_owned(), Value::String("event".to_owned()));
                host.navigate(route);
            }
            "backup.open" => {
                let mut route = route_view("settings");
                route.insert("section".to_owned(), Value::String("backups".to_owned()));
                host.navigate(route);
            }
            "backup.now" => host.create_backup_now(),
            "language.switch" => {
                let next = language_code(next_language(&host.language()));
                host.set_language(next);
            }
            "vault.docs" => host.toggle_docs_vault(),
            "vault.switch" => host.close_vault(),
            _ => {
                if let Some(rest) = id.strip_prefix("code.script.") {
                    let script_id = rest.split_once('.').map_or("", |(_, s)| s);
                    host.request_ui_action(&format!("code:script:{script_id}"));
                } else if let Some(rest) = id.strip_prefix("code.") {
                    host.request_ui_action(&format!("code:{rest}"));
                } else if let Some(rest) = id.strip_prefix("extview.") {
                    let (extension, name) = rest.split_once('.').unwrap_or((rest, ""));
                    if extension == "silownia" {
                        let mut route = route_view("gym");
                        route.insert("tab".to_owned(), Value::String(name.to_owned()));
                        host.navigate(route);
                        return true;
                    }
                    let title = host.extension_view_title(extension, name);
                    let mut route = route_view("extension");
                    route.insert("extension".to_owned(), Value::String(extension.to_owned()));
                    route.insert("name".to_owned(), Value::String(name.to_owned()));
                    route.insert("title".to_owned(), Value::String(title));
                    host.navigate(route);
                } else if let Some(rest) = id.strip_prefix("ext.") {
                    let (extension, name) = rest.split_once('.').unwrap_or((rest, ""));
                    let commands = host.extension_commands();
                    let Some(info) = commands
                        .iter()
                        .find(|info| info.extension == extension && info.name == name)
                    else {
                        return false;
                    };
                    if info.needs_block {
                        host.request_ui_action(&format!("extension:{extension}/{name}"));
                    } else {
                        host.clear_extension_selection();
                        host.request_ui_action("offerSelection");
                        let path = route_string(&host.current_route(), "path");
                        host.run_extension_command(extension, name, &path);
                    }
                } else if let Some(rest) = id.strip_prefix("go.") {
                    host.navigate(route_view(rest));
                } else {
                    return run_tab_command(host, id);
                }
            }
        }
        true
    }
}
