//! Pure-Rust, Tauri-independent application backend (`AppBackend`) wired directly to the
//! `brulion-*` workspace crates (`brulion-vault`, `brulion-index`, `brulion-notebook`,
//! `brulion-markdown`, `brulion-reminders`, `brulion-dates`, `brulion-app-ui`,
//! `brulion-app-navigation`, `brulion-app-settings`).
//!
//! No Tauri runtime or webview types appear here: Tauri commands in `commands.rs` and `watch.rs` lock
//! `Mutex<AppBackend>`, call [`AppBackend::dispatch`] (or [`AppBackend::on_external_fs_events`]),
//! and emit drained [`ShellEvent`]s on `"brulion:event"`.

#![forbid(unsafe_code)]

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use brulion_app_navigation::{Route, TabSet, fuzzy_match, route_view};
use brulion_app_settings::default_presets;
use brulion_app_ui::palette::ThemeColors;
use brulion_dates::{Now, UiLocale, iso_date, parse_iso_date, sanitize_week_start, ui_locale_or};
use brulion_index::{VaultIndex, reads_text};
use brulion_markdown::tasks::match_task_marker;
use brulion_markdown::types::TaskStatus;
use brulion_markdown::{parse_note, parse_note_mode, set_task_status, toggle_task};
use brulion_notebook::{
    PathProblem, PathProblemKind, append_block, build_capture_line, content_hash, create_page,
    delete_path, dialect_config, ensure_journal, folder_paths, follow_events, journal_file_for,
    link_kind_name, notification_json, rename_page, search_hit_json, task_json,
    task_status_from_name, vault_config_json,
};
use brulion_reminders::{calendar_items, upcoming_notifications};
use brulion_util::paths as vault_paths;
use brulion_vault::{ChangeSource, StdFs, SystemClock, Vault, VaultFs};
use jiff::ZonedDateTime;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::paths::validate_root;
use crate::rpc::{RpcError, ShellEvent, qtjson_object_to_serde};

const MAX_RECENT_VAULTS: usize = 20;
const MAX_RECENT_PAGES: usize = 20;

/// Metadata about a recently opened vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentVault {
    pub path: String,
    pub name: String,
}

/// Shell-level application settings stored in memory (ready to delegate to `brulion-app-shell`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellSettings {
    pub language: String,
    pub dark: bool,
    pub new_look: bool,
    pub accent: String,
    pub custom_accent: String,
    pub light_surface: String,
    pub dark_surface: String,
    pub close_to_tray: bool,
    pub font_size: u32,
}

impl Default for ShellSettings {
    fn default() -> Self {
        Self {
            language: "pl".into(),
            dark: true,
            new_look: true,
            accent: "coral".into(),
            custom_accent: String::new(),
            light_surface: "papier2".into(),
            dark_surface: "nocny2".into(),
            close_to_tray: true,
            font_size: 15,
        }
    }
}

struct OpenVault {
    root: String,
    name: String,
    vault: Vault,
    index: VaultIndex,
}

impl OpenVault {
    fn open(root: &str, state_dir: &str) -> Result<Self, RpcError> {
        let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
        let clean = brulion_qt::clean_path(root);
        let Some(meta) = fs.metadata(&clean).filter(|m| m.exists()) else {
            return Err(RpcError::not_found(format!(
                "No notebook folder at {clean}"
            )));
        };
        if !meta.is_dir() {
            return Err(RpcError::invalid_params(format!("{clean} is not a folder")));
        }

        let clock = Arc::new(SystemClock);
        let mut vault = Vault::new(&clean, state_dir, fs, clock);
        vault.open().map_err(RpcError::io)?;
        let _ = vault.take_events();

        let mut index = VaultIndex::new(dialect_config(vault.config()));
        index.set_time_zone(TimeZone::system());
        for f in vault.files() {
            if vault_paths::is_ignored(&f.path) {
                continue;
            }
            let text = if reads_text(&f.path) {
                vault.read_text(&f.path).unwrap_or_default()
            } else {
                String::new()
            };
            index.update(&f.path, &text);
        }
        index.flush_search();

        let name = vault_display_name(&clean);
        Ok(Self {
            root: clean,
            name,
            vault,
            index,
        })
    }

    fn sync(&mut self) {
        let events = self.vault.take_events();
        let _ = follow_events(&mut self.vault, &mut self.index, events);
        self.index.flush_search();
    }

    fn status_json(&mut self) -> Value {
        self.sync();
        let cfg = qtjson_object_to_serde(&vault_config_json(self.vault.config()));
        json!({
            "open": true,
            "vaultPath": self.root,
            "vaultName": self.name,
            "noteCount": self.index.note_count(),
            "journalCount": self.index.journal_count(),
            "taskCount": self.index.tasks().len(),
            "config": cfg,
        })
    }
}

/// Core stateful backend driving Tauri RPC requests and emitting push events.
pub struct AppBackend {
    platform: String,
    theme: ThemeColors,
    settings: ShellSettings,
    open: Option<OpenVault>,
    recent_vaults: Vec<RecentVault>,
    favorites: Vec<String>,
    recent_pages: Vec<String>,
    tabs: TabSet,
    events: Vec<ShellEvent>,
}

impl fmt::Debug for AppBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppBackend")
            .field("platform", &self.platform)
            .field("vault", &self.open.as_ref().map(|v| v.root.as_str()))
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl Default for AppBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AppBackend {
    /// Creates a new backend initialized with Brulion's Nocny 2 dark palette.
    pub fn new() -> Self {
        let settings = ShellSettings::default();
        let mut theme = ThemeColors::new();
        apply_settings_to_theme(&mut theme, &settings);
        let _ = theme.take_events();
        Self {
            platform: current_platform().to_owned(),
            theme,
            settings,
            open: None,
            recent_vaults: Vec::new(),
            favorites: Vec::new(),
            recent_pages: Vec::new(),
            tabs: TabSet::default(),
            events: Vec::new(),
        }
    }

    /// Drains all events queued since the previous call.
    pub fn take_events(&mut self) -> Vec<ShellEvent> {
        std::mem::take(&mut self.events)
    }

    /// Called by the filesystem watcher when external changes arrive under `root`.
    pub fn on_external_fs_events(&mut self, root: &str) {
        let clean = brulion_qt::clean_path(root);
        let Some(ov) = self.open.as_mut() else {
            return;
        };
        if ov.root != clean {
            return;
        }
        let changes = ov.vault.rescan();
        ov.sync();
        if !changes.is_empty() {
            let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
            self.events.push(ShellEvent::new(
                "vault.changed",
                json!({
                    "open": true,
                    "vaultPath": ov.root,
                    "vaultName": ov.name,
                    "reason": "external",
                    "paths": paths,
                }),
            ));
        }
    }

    /// Dispatches a single typed RPC request by method name and JSON parameters.
    pub fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        match method {
            "app.bootstrap" => Ok(self.rpc_bootstrap()),
            "theme.getCssVariables" => Ok(self.theme_payload()),
            "theme.setAppearance" => Ok(self.rpc_theme_set_appearance(&params)),
            "vault.open" => self.rpc_vault_open(&params),
            "vault.create" => self.rpc_vault_create(&params),
            "vault.close" => Ok(self.rpc_vault_close()),
            "vault.status" => Ok(self.rpc_vault_status()),
            "tree.list" => self.rpc_tree_list(),
            "journal.list" => self.rpc_journal_list(&params),
            "page.read" => self.rpc_page_read(&params),
            "page.write" => self.rpc_page_write(&params),
            "page.create" => self.rpc_page_create(&params),
            "page.rename" => self.rpc_page_rename(&params),
            "page.delete" => self.rpc_page_delete(&params),
            "page.backlinks" => self.rpc_page_backlinks(&params),
            "page.outline" => self.rpc_page_outline(&params),
            "tasks.list" => self.rpc_tasks_list(&params),
            "tasks.toggle" => self.rpc_tasks_toggle(&params),
            "tasks.add" => self.rpc_tasks_add(&params),
            "calendar.range" => self.rpc_calendar_range(&params),
            "search.query" => self.rpc_search_query(&params),
            "tags.list" => self.rpc_tags_list(),
            "graph.data" => self.rpc_graph_data(&params),
            "commands.list" => Ok(self.rpc_commands_list(&params)),
            "tabs.state" => Ok(self.rpc_tabs_state()),
            "tabs.navigate" => self.rpc_tabs_navigate(&params),
            "settings.get" => Ok(self.rpc_settings_get()),
            "settings.set" => Ok(self.rpc_settings_set(&params)),
            "sync.status" => Ok(self.rpc_sync_status()),
            "agents.list" => Ok(self.rpc_agents_list()),
            _ => Err(RpcError::method_not_found(method)),
        }
    }

    // ---- Bootstrap & Theme ------------------------------------------------------------------

    fn theme_payload(&self) -> Value {
        json!({
            "cssVars": self.theme.css_variables(),
            "dark": self.theme.dark(),
            "newLook": self.theme.new_look(),
            "accent": self.theme.accent_name(),
            "customAccent": self.theme.custom_accent(),
            "lightSurface": self.theme.light_surface(),
            "darkSurface": self.theme.dark_surface(),
        })
    }

    fn rpc_bootstrap(&self) -> Value {
        let (vault_path, vault_name) = match &self.open {
            Some(ov) => (Some(ov.root.as_str()), Some(ov.name.as_str())),
            None => (None, None),
        };
        json!({
            "platform": self.platform,
            "language": self.settings.language,
            "themeCssVars": self.theme.css_variables(),
            "dark": self.theme.dark(),
            "newLook": self.theme.new_look(),
            "accent": self.theme.accent_name(),
            "vaultPath": vault_path,
            "vaultName": vault_name,
            "recentVaults": self.recent_vaults,
        })
    }

    fn rpc_theme_set_appearance(&mut self, params: &Value) -> Value {
        if let Some(dark) = opt_bool(params, "dark") {
            self.settings.dark = dark;
        }
        if let Some(new_look) = opt_bool(params, "newLook") {
            self.settings.new_look = new_look;
        }
        if let Some(accent) = opt_str(params, "accent") {
            self.settings.accent = accent.to_owned();
        }
        if let Some(custom_accent) = opt_str(params, "customAccent") {
            self.settings.custom_accent = custom_accent.to_owned();
        }
        if let Some(light_surface) = opt_str(params, "lightSurface") {
            self.settings.light_surface = light_surface.to_owned();
        }
        if let Some(dark_surface) = opt_str(params, "darkSurface") {
            self.settings.dark_surface = dark_surface.to_owned();
        }
        apply_settings_to_theme(&mut self.theme, &self.settings);
        let _ = self.theme.take_events();
        let payload = self.theme_payload();
        self.events
            .push(ShellEvent::new("theme.changed", payload.clone()));
        payload
    }

    // ---- Vault lifecycle --------------------------------------------------------------------

    fn rpc_vault_open(&mut self, params: &Value) -> Result<Value, RpcError> {
        let path = require_str(params, "path")?;
        let state_dir = opt_str(params, "stateDir").unwrap_or("");
        self.open_vault_at(path, state_dir, "opened")
    }

    fn rpc_vault_create(&mut self, params: &Value) -> Result<Value, RpcError> {
        let path = require_str(params, "path")?;
        let state_dir = opt_str(params, "stateDir").unwrap_or("");
        let root_path = validate_root(path).map_err(RpcError::invalid_params)?;
        std::fs::create_dir_all(&root_path)
            .map_err(|e| RpcError::io(format!("Cannot create vault folder {path}: {e}")))?;
        let mut status = self.open_vault_at(path, state_dir, "created")?;
        if let Some(ov) = self.open.as_mut() {
            let cfg = ov.vault.config().clone();
            let _ = ov.vault.save_config(&cfg);
            status = ov.status_json();
        }
        Ok(status)
    }

    fn open_vault_at(
        &mut self,
        path: &str,
        state_dir: &str,
        reason: &str,
    ) -> Result<Value, RpcError> {
        let mut ov = OpenVault::open(path, state_dir)?;
        let root = ov.root.clone();
        let name = ov.name.clone();
        let status = ov.status_json();
        self.open = Some(ov);
        self.recent_pages.clear();
        self.tabs = TabSet::default();
        self.record_recent_vault(&root, &name);
        self.events.push(ShellEvent::new(
            "vault.changed",
            json!({
                "open": true,
                "vaultPath": root,
                "vaultName": name,
                "reason": reason,
            }),
        ));
        Ok(status)
    }

    fn rpc_vault_close(&mut self) -> Value {
        self.open = None;
        self.recent_pages.clear();
        self.tabs = TabSet::default();
        self.events.push(ShellEvent::new(
            "vault.changed",
            json!({
                "open": false,
                "vaultPath": Value::Null,
                "vaultName": Value::Null,
                "reason": "closed",
            }),
        ));
        json!({
            "open": false,
            "vaultPath": Value::Null,
            "vaultName": Value::Null,
        })
    }

    fn rpc_vault_status(&mut self) -> Value {
        match self.open.as_mut() {
            Some(ov) => ov.status_json(),
            None => json!({
                "open": false,
                "vaultPath": Value::Null,
                "vaultName": Value::Null,
                "noteCount": 0,
                "journalCount": 0,
                "taskCount": 0,
                "config": Value::Null,
            }),
        }
    }

    fn record_recent_vault(&mut self, path: &str, name: &str) {
        self.recent_vaults.retain(|v| v.path != path);
        self.recent_vaults.insert(
            0,
            RecentVault {
                path: path.to_owned(),
                name: name.to_owned(),
            },
        );
        self.recent_vaults.truncate(MAX_RECENT_VAULTS);
    }

    fn record_recent_page(&mut self, path: &str) {
        self.recent_pages.retain(|p| p != path);
        self.recent_pages.insert(0, path.to_owned());
        self.recent_pages.truncate(MAX_RECENT_PAGES);
    }

    // ---- Tree & Journal ---------------------------------------------------------------------

    fn rpc_tree_list(&mut self) -> Result<Value, RpcError> {
        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();
        let today = now_zoned().date();

        let folders: Vec<Value> = folder_paths(&ov.vault)
            .into_iter()
            .map(|path| {
                let name = vault_paths::basename(&path).to_owned();
                let parent = vault_paths::dirname(&path).to_owned();
                json!({
                    "path": path,
                    "name": name,
                    "parent": parent,
                })
            })
            .collect();

        let all_tasks = ov.index.tasks();
        let mut open_tasks = 0usize;
        let mut overdue_tasks = 0usize;
        for t in all_tasks.iter() {
            if is_open_status(t.task.status) {
                open_tasks += 1;
                if t.task.due.is_some_and(|d| d.date < today) {
                    overdue_tasks += 1;
                }
            }
        }

        let paths = ov.index.paths();
        let mut pages = Vec::with_capacity(paths.len());
        for p in paths.iter() {
            let note = ov.index.note(p);
            let title = note.map_or_else(
                || vault_paths::page_title(p).to_owned(),
                |n| n.title.clone(),
            );
            let is_journal = note.is_some_and(|n| n.journal_date.is_some());
            let tags: Vec<String> = note.map(|n| n.tags.clone()).unwrap_or_default();
            let page_open_tasks = note.map_or(0, |n| {
                n.tasks.iter().filter(|t| is_open_status(t.status)).count()
            });
            pages.push(json!({
                "path": &**p,
                "title": title,
                "folder": vault_paths::dirname(p),
                "isJournal": is_journal,
                "tags": tags,
                "openTasks": page_open_tasks,
            }));
        }

        let favorites: Vec<&str> = self
            .favorites
            .iter()
            .map(String::as_str)
            .filter(|p| ov.index.contains(p))
            .collect();
        let recent: Vec<&str> = self
            .recent_pages
            .iter()
            .map(String::as_str)
            .filter(|p| ov.index.contains(p))
            .collect();

        Ok(json!({
            "folders": folders,
            "pages": pages,
            "counts": {
                "pages": paths.len(),
                "journals": ov.index.journal_count(),
                "folders": folders.len(),
                "openTasks": open_tasks,
                "overdueTasks": overdue_tasks,
            },
            "favorites": favorites,
            "recent": recent,
        }))
    }

    fn rpc_journal_list(&mut self, params: &Value) -> Result<Value, RpcError> {
        let locale = self.ui_locale();
        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let limit = opt_usize(params, "limit").unwrap_or(60);
        let now_z = now_zoned();
        let today = now_z.date();
        let today_path = journal_file_for(&mut ov.vault, today);
        let today_exists = ov.vault.exists(&today_path);

        let all_tasks = ov.index.tasks();
        let mut overdue_count = 0usize;
        let mut today_task_count = 0usize;
        for t in all_tasks.iter() {
            if !is_open_status(t.task.status) {
                continue;
            }
            if t.task.due.is_some_and(|d| d.date < today) {
                overdue_count += 1;
            }
            if t.task.due.is_some_and(|d| d.date == today)
                || t.task.scheduled.is_some_and(|d| d.date == today)
            {
                today_task_count += 1;
            }
        }

        let upcoming = upcoming_notifications(&ov.index, &now_z, 14, 16, locale);
        let next_reminder = upcoming
            .notifications
            .first()
            .map(|n| qtjson_object_to_serde(&notification_json(n)));
        let next_alarm = upcoming
            .notifications
            .iter()
            .find(|n| n.alarm)
            .map(|n| qtjson_object_to_serde(&notification_json(n)));

        let mut journals = ov.index.journals().as_ref().clone();
        journals.sort_by_key(|j| std::cmp::Reverse(j.date));
        journals.truncate(limit);

        let days: Vec<Value> = journals
            .into_iter()
            .map(|j| {
                let note = ov.index.note(&j.path);
                let title = note.map_or_else(
                    || vault_paths::page_title(&j.path).to_owned(),
                    |n| n.title.clone(),
                );
                let excerpt = note
                    .and_then(|n| {
                        n.blocks
                            .iter()
                            .find(|b| !b.text.trim().is_empty())
                            .map(|b| b.text.as_str().to_owned())
                    })
                    .unwrap_or_default();
                let task_count = note.map_or(0, |n| n.tasks.len());
                let open_task_count = note.map_or(0, |n| {
                    n.tasks.iter().filter(|t| is_open_status(t.status)).count()
                });
                json!({
                    "date": iso_date(j.date),
                    "path": &*j.path,
                    "title": title,
                    "excerpt": excerpt,
                    "taskCount": task_count,
                    "openTaskCount": open_task_count,
                })
            })
            .collect();

        Ok(json!({
            "today": iso_date(today),
            "todayPath": today_path,
            "todayExists": today_exists,
            "overdueCount": overdue_count,
            "todayTaskCount": today_task_count,
            "nextAlarm": next_alarm,
            "nextReminder": next_reminder,
            "days": days,
        }))
    }

    // ---- Pages ------------------------------------------------------------------------------

    fn rpc_page_read(&mut self, params: &Value) -> Result<Value, RpcError> {
        let raw_path = require_str(params, "path")?;
        let norm = vault_paths::normalize(raw_path);
        if norm.is_empty() {
            return Err(RpcError::invalid_params("Page path must not be empty"));
        }

        let (content, hash, parsed) = {
            let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
            ov.sync();
            let Some(content) = ov.vault.read_text(&norm) else {
                return Err(RpcError::not_found(format!("Page not found: {norm}")));
            };
            let hash = content_hash(content.as_bytes());
            let dialect = dialect_config(ov.vault.config());
            let parsed = parse_note(&norm, &content, &dialect, &TimeZone::system());
            (content, hash, parsed)
        };

        self.record_recent_page(&norm);

        let headings: Vec<Value> = parsed
            .headings
            .iter()
            .map(|h| {
                json!({
                    "level": h.level,
                    "text": h.text,
                    "line": h.line,
                })
            })
            .collect();
        let blocks: Vec<Value> = parsed
            .blocks
            .iter()
            .map(|b| qtjson_object_to_serde(&brulion_notebook::block_json(b)))
            .collect();
        let tasks: Vec<Value> = parsed
            .tasks
            .iter()
            .map(|t| {
                let mut obj = task_value_map(t);
                obj.insert("line".into(), json!(t.line));
                Value::Object(obj)
            })
            .collect();

        Ok(json!({
            "path": norm,
            "title": parsed.title,
            "folder": vault_paths::dirname(&norm),
            "content": content,
            "hash": hash,
            "tags": parsed.tags,
            "aliases": parsed.aliases,
            "headings": headings,
            "blocks": blocks,
            "tasks": tasks,
            "journalDate": parsed.journal_date.map(iso_date),
        }))
    }

    fn rpc_page_write(&mut self, params: &Value) -> Result<Value, RpcError> {
        let raw_path = require_str(params, "path")?;
        let content = require_str(params, "content")?;
        let expect_hash = opt_str(params, "expectHash");

        let norm = vault_paths::normalize(raw_path);
        if norm.is_empty() || vault_paths::is_ignored(&norm) {
            return Err(RpcError::invalid_params(format!(
                "Invalid page path: {raw_path}"
            )));
        }

        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        if let Some(expected) = expect_hash
            && !expected.is_empty()
            && let Some(existing) = ov.vault.read_text(&norm)
        {
            let actual = content_hash(existing.as_bytes());
            if actual != expected {
                return Err(RpcError::conflict(format!(
                    "Page {norm} changed on disk (expected {expected}, found {actual})"
                )));
            }
        }

        if !ov.vault.write_text(&norm, content, ChangeSource::User) {
            return Err(RpcError::io(ov.vault.error_string().to_owned()));
        }
        ov.sync();
        let hash = content_hash(content.as_bytes());

        self.events.push(ShellEvent::new(
            "page.changed",
            json!({
                "path": norm,
                "action": "write",
                "hash": hash,
            }),
        ));

        Ok(json!({
            "path": norm,
            "hash": hash,
            "written": true,
        }))
    }

    fn rpc_page_create(&mut self, params: &Value) -> Result<Value, RpcError> {
        let title = require_str(params, "title")?;
        let folder = opt_str(params, "folder");
        let content = opt_str(params, "content").unwrap_or("");
        let mode = match opt_str(params, "mode") {
            Some(m) if !m.trim().is_empty() => Some(
                parse_note_mode(m)
                    .ok_or_else(|| RpcError::invalid_params(format!("Unknown note mode: {m}")))?,
            ),
            _ => None,
        };

        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();
        let created = create_page(
            &mut ov.vault,
            title,
            folder,
            mode,
            content,
            ChangeSource::User,
        );
        if created.path.is_empty() {
            return Err(path_problem_error(&created.problem));
        }
        ov.sync();

        let page_title = vault_paths::page_title(&created.path).to_owned();
        let root = ov.root.clone();
        let name = ov.name.clone();
        self.events.push(ShellEvent::new(
            "page.changed",
            json!({
                "path": created.path,
                "action": "create",
            }),
        ));
        self.events.push(ShellEvent::new(
            "vault.changed",
            json!({
                "open": true,
                "vaultPath": root,
                "vaultName": name,
                "reason": "page_created",
            }),
        ));

        Ok(json!({
            "path": created.path,
            "wanted": created.wanted,
            "existing": created.existing,
            "title": page_title,
        }))
    }

    fn rpc_page_rename(&mut self, params: &Value) -> Result<Value, RpcError> {
        let raw_path = require_str(params, "path")?;
        let new_title = require_str(params, "newTitle")?;
        let slash_moves = opt_bool(params, "slashMoves").unwrap_or(false);
        let old_path = vault_paths::normalize(raw_path);

        let (reloc, root, name) = {
            let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
            ov.sync();
            let reloc = rename_page(
                &mut ov.vault,
                Some(&ov.index),
                &old_path,
                new_title,
                slash_moves,
                ChangeSource::User,
                None,
            );
            if reloc.path.is_empty() {
                return Err(path_problem_error(&reloc.problem));
            }
            ov.sync();
            (reloc, ov.root.clone(), ov.name.clone())
        };

        for slot in &mut self.recent_pages {
            if *slot == old_path {
                *slot = reloc.path.clone();
            }
        }
        for slot in &mut self.favorites {
            if *slot == old_path {
                *slot = reloc.path.clone();
            }
        }

        self.events.push(ShellEvent::new(
            "page.changed",
            json!({
                "oldPath": old_path,
                "path": reloc.path,
                "action": "rename",
            }),
        ));
        self.events.push(ShellEvent::new(
            "vault.changed",
            json!({
                "open": true,
                "vaultPath": root,
                "vaultName": name,
                "reason": "page_renamed",
            }),
        ));

        Ok(json!({
            "oldPath": old_path,
            "path": reloc.path,
            "rewritten": reloc.rewritten,
            "moving": reloc.moving,
        }))
    }

    fn rpc_page_delete(&mut self, params: &Value) -> Result<Value, RpcError> {
        let raw_path = require_str(params, "path")?;
        let norm = vault_paths::normalize(raw_path);

        let (deleted, root, name) = {
            let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
            ov.sync();
            let deleted = delete_path(&mut ov.vault, &norm, ChangeSource::User);
            if deleted.trash_path.is_empty() {
                return Err(path_problem_error(&deleted.problem));
            }
            ov.sync();
            (deleted, ov.root.clone(), ov.name.clone())
        };

        self.recent_pages.retain(|p| *p != norm);
        self.favorites.retain(|p| *p != norm);

        self.events.push(ShellEvent::new(
            "page.changed",
            json!({
                "path": norm,
                "action": "delete",
            }),
        ));
        self.events.push(ShellEvent::new(
            "vault.changed",
            json!({
                "open": true,
                "vaultPath": root,
                "vaultName": name,
                "reason": "page_deleted",
            }),
        ));

        Ok(json!({
            "path": norm,
            "trashPath": deleted.trash_path,
            "folder": deleted.folder,
        }))
    }

    fn rpc_page_backlinks(&mut self, params: &Value) -> Result<Value, RpcError> {
        let raw_path = require_str(params, "path")?;
        let norm = vault_paths::normalize(raw_path);
        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let backlinks: Vec<Value> = ov
            .index
            .backlinks(&norm)
            .into_iter()
            .map(|b| {
                let note = ov.index.note(&b.path);
                let title = note.map_or_else(
                    || vault_paths::page_title(&b.path).to_owned(),
                    |n| n.title.clone(),
                );
                let excerpt = b
                    .block
                    .and_then(|idx| note.and_then(|n| n.blocks.get(idx)))
                    .map(|blk| blk.text.as_str().to_owned())
                    .unwrap_or_default();
                json!({
                    "path": &*b.path,
                    "title": title,
                    "line": b.link.line,
                    "target": b.link.target,
                    "display": b.link.display,
                    "kind": link_kind_name(b.link.kind),
                    "excerpt": excerpt,
                })
            })
            .collect();

        let unlinked: Vec<Value> = ov
            .index
            .unlinked_references(&norm)
            .into_iter()
            .map(|u| {
                let title = ov.index.note(&u.path).map_or_else(
                    || vault_paths::page_title(&u.path).to_owned(),
                    |n| n.title.clone(),
                );
                json!({
                    "path": &*u.path,
                    "title": title,
                    "line": u.line,
                    "excerpt": u.excerpt,
                })
            })
            .collect();

        Ok(json!({
            "path": norm,
            "backlinks": backlinks,
            "unlinked": unlinked,
        }))
    }

    fn rpc_page_outline(&mut self, params: &Value) -> Result<Value, RpcError> {
        let raw_path = require_str(params, "path")?;
        let norm = vault_paths::normalize(raw_path);
        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let headings: Vec<Value> = if let Some(note) = ov.index.note(&norm) {
            note.headings
                .iter()
                .map(|h| {
                    json!({
                        "level": h.level,
                        "text": h.text,
                        "line": h.line,
                    })
                })
                .collect()
        } else if let Some(content) = ov.vault.read_text(&norm) {
            let parsed = parse_note(
                &norm,
                &content,
                &dialect_config(ov.vault.config()),
                &TimeZone::system(),
            );
            parsed
                .headings
                .iter()
                .map(|h| {
                    json!({
                        "level": h.level,
                        "text": h.text,
                        "line": h.line,
                    })
                })
                .collect()
        } else {
            return Err(RpcError::not_found(format!("Page not found: {norm}")));
        };

        Ok(json!({
            "path": norm,
            "headings": headings,
        }))
    }

    // ---- Tasks ------------------------------------------------------------------------------

    fn rpc_tasks_list(&mut self, params: &Value) -> Result<Value, RpcError> {
        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let filter = opt_str(params, "filter").unwrap_or("all");
        let path_filter = opt_str(params, "path").map(vault_paths::normalize);
        let tag_filter = opt_str(params, "tag")
            .map(|t| t.trim().trim_start_matches('#').to_lowercase())
            .filter(|t| !t.is_empty());
        let today = now_zoned().date();

        let refs = match &path_filter {
            Some(p) if !p.is_empty() => ov.index.tasks_of(p),
            _ => ov.index.tasks().as_ref().clone(),
        };

        let mut open_count = 0usize;
        let mut overdue_count = 0usize;
        let mut items = Vec::new();

        for tref in &refs {
            let is_open = is_open_status(tref.task.status);
            let overdue = is_open && tref.task.due.is_some_and(|d| d.date < today);
            if is_open {
                open_count += 1;
            }
            if overdue {
                overdue_count += 1;
            }

            let matches_filter = match filter {
                "all" | "" => true,
                "open" => is_open,
                "done" => matches!(tref.task.status, TaskStatus::Done | TaskStatus::Cancelled),
                "overdue" => overdue,
                "today" => {
                    is_open
                        && (tref.task.due.is_some_and(|d| d.date == today)
                            || tref.task.scheduled.is_some_and(|d| d.date == today))
                }
                other => {
                    return Err(RpcError::invalid_params(format!(
                        "Unknown task filter: {other}"
                    )));
                }
            };
            if !matches_filter {
                continue;
            }

            if let Some(tag) = &tag_filter {
                let note = ov.index.note(&tref.path);
                let has_tag = note.is_some_and(|n| {
                    n.tags.iter().any(|t| t == tag)
                        || n.blocks
                            .get(tref.block)
                            .is_some_and(|b| b.tags.iter().any(|t| t == tag))
                });
                if !has_tag {
                    continue;
                }
            }

            let title = ov.index.note(&tref.path).map_or_else(
                || vault_paths::page_title(&tref.path).to_owned(),
                |n| n.title.clone(),
            );
            let mut obj = task_value_map(&tref.task);
            obj.insert("path".into(), json!(&*tref.path));
            obj.insert("title".into(), json!(title));
            obj.insert("folder".into(), json!(vault_paths::dirname(&tref.path)));
            obj.insert("line".into(), json!(tref.task.line));
            obj.insert("block".into(), json!(tref.block));
            obj.insert("overdue".into(), json!(overdue));
            items.push(Value::Object(obj));
        }

        let total = items.len();
        Ok(json!({
            "tasks": items,
            "total": total,
            "openCount": open_count,
            "overdueCount": overdue_count,
        }))
    }

    fn rpc_tasks_toggle(&mut self, params: &Value) -> Result<Value, RpcError> {
        let raw_path = require_str(params, "path")?;
        let line = require_usize(params, "line")?;
        let status_override = opt_str(params, "status");
        let norm = vault_paths::normalize(raw_path);
        let today = now_zoned().date();

        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let Some(content) = ov.vault.read_text(&norm) else {
            return Err(RpcError::not_found(format!("Page not found: {norm}")));
        };

        let updated = match status_override {
            Some(name) if !name.trim().is_empty() => {
                let st = task_status_from_name(name).ok_or_else(|| {
                    RpcError::invalid_params(format!("Unknown task status: {name}"))
                })?;
                set_task_status(&content, line, st, today)
            }
            _ => toggle_task(&content, line, today),
        };

        let changed = updated != content;
        if changed {
            if !ov.vault.write_text(&norm, &updated, ChangeSource::User) {
                return Err(RpcError::io(ov.vault.error_string().to_owned()));
            }
            ov.sync();
        }

        let task_val = ov
            .index
            .tasks_of(&norm)
            .into_iter()
            .find(|t| t.task.line == line)
            .map(|t| {
                let mut obj = task_value_map(&t.task);
                obj.insert("path".into(), json!(&*t.path));
                obj.insert("line".into(), json!(t.task.line));
                Value::Object(obj)
            });

        if changed {
            self.events.push(ShellEvent::new(
                "page.changed",
                json!({ "path": norm, "action": "task_toggle", "line": line }),
            ));
            self.events.push(ShellEvent::new(
                "tasks.changed",
                json!({ "path": norm, "line": line }),
            ));
        }

        Ok(json!({
            "path": norm,
            "line": line,
            "changed": changed,
            "task": task_val,
        }))
    }

    fn rpc_tasks_add(&mut self, params: &Value) -> Result<Value, RpcError> {
        let raw_text = require_str(params, "text")?;
        if raw_text.trim().is_empty() {
            return Err(RpcError::invalid_params("Task text must not be empty"));
        }
        let target_path_param = opt_str(params, "path");
        let date_param = opt_str(params, "date");
        let locale = self.ui_locale();

        let now_z = now_zoned();
        let now = Now::from(&now_z);
        let day: Date = match date_param {
            Some(d) if !d.trim().is_empty() => parse_iso_date(d.trim())
                .ok_or_else(|| RpcError::invalid_params(format!("Invalid ISO date: {d}")))?,
            _ => now.date(),
        };

        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let week_start = sanitize_week_start(i64::from(ov.vault.config().week_starts_on));
        let captured = build_capture_line(raw_text, Some(&now), week_start, locale);
        let block = ensure_task_checkbox(&captured.block);

        let target_path = match target_path_param {
            Some(p) if !p.trim().is_empty() => {
                let norm = vault_paths::normalize(p);
                if norm.is_empty() || vault_paths::is_ignored(&norm) {
                    return Err(RpcError::invalid_params(format!(
                        "Invalid target path: {p}"
                    )));
                }
                norm
            }
            _ => {
                let ensured = ensure_journal(&mut ov.vault, day, &now, locale, ChangeSource::User);
                if ensured.path.is_empty() {
                    return Err(RpcError::io(if ensured.error.is_empty() {
                        "Failed to create daily journal note".into()
                    } else {
                        ensured.error
                    }));
                }
                ensured.path
            }
        };

        let existing = ov.vault.read_text(&target_path).unwrap_or_default();
        let updated = append_block(&existing, &block);
        if !ov
            .vault
            .write_text(&target_path, &updated, ChangeSource::User)
        {
            return Err(RpcError::io(ov.vault.error_string().to_owned()));
        }
        ov.sync();

        let added = ov.index.tasks_of(&target_path).pop();
        let line = added.as_ref().map_or(0, |t| t.task.line);
        let task_val = added.map(|t| {
            let mut obj = task_value_map(&t.task);
            obj.insert("path".into(), json!(&*t.path));
            obj.insert("line".into(), json!(t.task.line));
            Value::Object(obj)
        });

        self.events.push(ShellEvent::new(
            "page.changed",
            json!({ "path": target_path, "action": "task_add", "line": line }),
        ));
        self.events.push(ShellEvent::new(
            "tasks.changed",
            json!({ "path": target_path, "line": line }),
        ));

        Ok(json!({
            "path": target_path,
            "line": line,
            "block": block,
            "task": task_val,
        }))
    }

    // ---- Calendar, Search, Tags, Graph ------------------------------------------------------

    fn rpc_calendar_range(&mut self, params: &Value) -> Result<Value, RpcError> {
        let from_str = require_str(params, "from")?;
        let to_str = require_str(params, "to")?;
        let from = parse_iso_date(from_str.trim())
            .ok_or_else(|| RpcError::invalid_params(format!("Invalid 'from' date: {from_str}")))?;
        let to = parse_iso_date(to_str.trim())
            .ok_or_else(|| RpcError::invalid_params(format!("Invalid 'to' date: {to_str}")))?;

        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let items: Vec<Value> = calendar_items(&ov.index, from, to)
            .iter()
            .map(|item| qtjson_object_to_serde(&brulion_notebook::calendar_item_json(item)))
            .collect();

        Ok(json!({
            "from": iso_date(from),
            "to": iso_date(to),
            "items": items,
        }))
    }

    fn rpc_search_query(&mut self, params: &Value) -> Result<Value, RpcError> {
        let query = opt_str(params, "query").unwrap_or("");
        let limit = opt_usize(params, "limit").unwrap_or(50);

        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let dialect = dialect_config(ov.vault.config());
        let hits: Vec<Value> = ov
            .index
            .search(query, limit)
            .iter()
            .map(|hit| qtjson_object_to_serde(&search_hit_json(hit, &dialect)))
            .collect();

        let suggestions: Vec<Value> = ov
            .index
            .suggest_pages(query, 10)
            .into_iter()
            .map(|s| {
                json!({
                    "path": &*s.path,
                    "title": s.title,
                    "alias": s.alias,
                })
            })
            .collect();

        Ok(json!({
            "query": query,
            "hits": hits,
            "suggestions": suggestions,
        }))
    }

    fn rpc_tags_list(&mut self) -> Result<Value, RpcError> {
        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let tags: Vec<Value> = ov
            .index
            .tags()
            .iter()
            .map(|t| {
                let paths: Vec<&str> = t.paths.iter().map(|p| &**p).collect();
                json!({
                    "tag": t.tag,
                    "display": t.display,
                    "count": t.count,
                    "paths": paths,
                })
            })
            .collect();

        Ok(json!({ "tags": tags }))
    }

    fn rpc_graph_data(&mut self, params: &Value) -> Result<Value, RpcError> {
        let include_tags = opt_bool(params, "includeTags").unwrap_or(false);
        let include_missing = opt_bool(params, "includeMissing").unwrap_or(false);

        let ov = self.open.as_mut().ok_or_else(RpcError::no_vault)?;
        ov.sync();

        let g = ov.index.graph(include_tags, include_missing);
        let nodes: Vec<Value> = g
            .nodes
            .into_iter()
            .map(|n| {
                json!({
                    "id": n.id,
                    "title": n.title,
                    "degree": n.degree,
                    "isTag": n.is_tag,
                    "isMissing": n.is_missing,
                })
            })
            .collect();
        let edges: Vec<Value> = g
            .edges
            .into_iter()
            .map(|e| {
                json!({
                    "source": e.source,
                    "target": e.target,
                })
            })
            .collect();

        Ok(json!({
            "nodes": nodes,
            "edges": edges,
        }))
    }

    // ---- Commands, Tabs, Settings, Sync, Agents ---------------------------------------------

    fn rpc_commands_list(&self, params: &Value) -> Value {
        let query = opt_str(params, "query").unwrap_or("").trim();
        let catalog = [
            ("journal.today", "Today's journal", "Navigation", "Ctrl+J"),
            ("page.new", "New page", "Notes", "Ctrl+N"),
            (
                "search.open",
                "Search notebook",
                "Navigation",
                "Ctrl+Shift+F",
            ),
            ("tasks.open", "Tasks", "Planning", "Ctrl+T"),
            ("calendar.open", "Calendar", "Planning", "Ctrl+Shift+C"),
            ("graph.open", "Graph view", "Navigation", "Ctrl+G"),
            ("theme.toggle", "Toggle dark/light theme", "Appearance", ""),
            ("vault.open", "Open notebook folder", "Vault", "Ctrl+O"),
            ("settings.open", "Settings", "Application", "Ctrl+,"),
        ];

        let mut ranked: Vec<(i32, Value)> = Vec::new();
        for (id, title, category, shortcut) in catalog {
            let score = if query.is_empty() {
                1
            } else {
                fuzzy_match(query, title).score
            };
            if score > 0 {
                ranked.push((
                    score,
                    json!({
                        "id": id,
                        "title": title,
                        "category": category,
                        "shortcut": shortcut,
                    }),
                ));
            }
        }
        ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
        let commands: Vec<Value> = ranked.into_iter().map(|(_, v)| v).collect();
        json!({ "commands": commands })
    }

    fn rpc_tabs_state(&self) -> Value {
        let serialize_tab = |id: i32| -> Option<Value> {
            let tab = self.tabs.tab(id)?;
            Some(json!({
                "id": tab.id,
                "windowed": tab.windowed,
                "route": route_to_json(tab.history.current()),
                "canBack": tab.history.can_go_back(),
                "canForward": tab.history.can_go_forward(),
            }))
        };
        let bar: Vec<Value> = self
            .tabs
            .bar()
            .into_iter()
            .filter_map(serialize_tab)
            .collect();
        let windows: Vec<Value> = self
            .tabs
            .windows()
            .into_iter()
            .filter_map(serialize_tab)
            .collect();
        json!({
            "active": self.tabs.active(),
            "main": self.tabs.main_tab(),
            "split": self.tabs.split_tab(),
            "splitFocused": self.tabs.split_focused(),
            "bar": bar,
            "windows": windows,
        })
    }

    fn rpc_tabs_navigate(&mut self, params: &Value) -> Result<Value, RpcError> {
        let view = require_str(params, "view")?;
        let tab_id = opt_i32(params, "tabId").unwrap_or(0);
        let mut route = route_view(view);
        if let Some(path) = opt_str(params, "path") {
            route.insert(
                "path".into(),
                brulion_app_navigation::Value::String(path.to_owned()),
            );
        }
        self.tabs.navigate(tab_id, &route);
        let state = self.rpc_tabs_state();
        self.events
            .push(ShellEvent::new("tabs.changed", state.clone()));
        Ok(state)
    }

    fn rpc_settings_get(&self) -> Value {
        let vault_cfg = self
            .open
            .as_ref()
            .map(|ov| qtjson_object_to_serde(&vault_config_json(ov.vault.config())));
        json!({
            "app": self.settings,
            "vault": vault_cfg,
        })
    }

    fn rpc_settings_set(&mut self, params: &Value) -> Value {
        let mut appearance_changed = false;
        if let Some(lang) = opt_str(params, "language") {
            self.settings.language = lang.to_owned();
        }
        if let Some(dark) = opt_bool(params, "dark") {
            self.settings.dark = dark;
            appearance_changed = true;
        }
        if let Some(new_look) = opt_bool(params, "newLook") {
            self.settings.new_look = new_look;
            appearance_changed = true;
        }
        if let Some(accent) = opt_str(params, "accent") {
            self.settings.accent = accent.to_owned();
            appearance_changed = true;
        }
        if let Some(custom_accent) = opt_str(params, "customAccent") {
            self.settings.custom_accent = custom_accent.to_owned();
            appearance_changed = true;
        }
        if let Some(light_surface) = opt_str(params, "lightSurface") {
            self.settings.light_surface = light_surface.to_owned();
            appearance_changed = true;
        }
        if let Some(dark_surface) = opt_str(params, "darkSurface") {
            self.settings.dark_surface = dark_surface.to_owned();
            appearance_changed = true;
        }
        if let Some(close_to_tray) = opt_bool(params, "closeToTray") {
            self.settings.close_to_tray = close_to_tray;
        }
        if let Some(font_size) = opt_u32(params, "fontSize") {
            self.settings.font_size = font_size.clamp(10, 32);
        }

        if appearance_changed {
            apply_settings_to_theme(&mut self.theme, &self.settings);
            let _ = self.theme.take_events();
            self.events
                .push(ShellEvent::new("theme.changed", self.theme_payload()));
        }

        let state = self.rpc_settings_get();
        self.events
            .push(ShellEvent::new("settings.changed", state.clone()));
        state
    }

    fn rpc_sync_status(&self) -> Value {
        json!({
            "configured": false,
            "syncing": false,
            "state": "idle",
            "provider": Value::Null,
            "lastSyncAt": Value::Null,
            "pendingChanges": 0,
            "vaultOpen": self.open.is_some(),
        })
    }

    fn rpc_agents_list(&self) -> Value {
        let presets: Vec<Value> = default_presets()
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "command": p.command,
                    "tools": p.tools,
                })
            })
            .collect();
        json!({
            "agents": [],
            "presets": presets,
        })
    }

    fn ui_locale(&self) -> UiLocale {
        ui_locale_or(&self.settings.language)
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn current_platform() -> &'static str {
    #[cfg(target_os = "android")]
    {
        "android"
    }
    #[cfg(target_os = "ios")]
    {
        "ios"
    }
    #[cfg(target_os = "macos")]
    {
        "macos"
    }
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "windows"
    )))]
    {
        "linux"
    }
}

fn now_zoned() -> ZonedDateTime {
    jiff::Timestamp::now().to_zoned_datetime(TimeZone::system())
}

fn apply_settings_to_theme(theme: &mut ThemeColors, s: &ShellSettings) {
    theme.set_dark(s.dark);
    theme.set_new_look(s.new_look);
    theme.set_accent_name(&s.accent);
    theme.set_custom_accent(&s.custom_accent);
    theme.set_light_surface(&s.light_surface);
    theme.set_dark_surface(&s.dark_surface);
}

fn vault_display_name(clean_root: &str) -> String {
    Path::new(clean_root)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Brulion")
        .to_owned()
}

fn is_open_status(status: TaskStatus) -> bool {
    matches!(
        status,
        TaskStatus::Todo | TaskStatus::Doing | TaskStatus::Deferred
    )
}

fn task_value_map(task: &brulion_markdown::Task) -> Map<String, Value> {
    match qtjson_object_to_serde(&task_json(task)) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn route_to_json(route: &Route) -> Value {
    let mut map = Map::new();
    for (k, v) in route {
        let json_val = match v {
            brulion_app_navigation::Value::Null => Value::Null,
            brulion_app_navigation::Value::Bool(b) => Value::Bool(*b),
            brulion_app_navigation::Value::Int(n) => Value::from(*n),
            brulion_app_navigation::Value::Double(d) => {
                serde_json::Number::from_f64(*d).map_or(Value::Null, Value::Number)
            }
            other => Value::String(other.to_qstring()),
        };
        map.insert(k.clone(), json_val);
    }
    Value::Object(map)
}

/// Ensures a captured markdown bullet starts with a task checkbox (`- [ ] `) if it has no task
/// marker yet.
fn ensure_task_checkbox(block: &str) -> String {
    let mut lines = block.lines();
    let Some(first) = lines.next() else {
        return "- [ ] ".into();
    };
    let rest: Vec<&str> = lines.collect();
    let (prefix, content) = if let Some(after) = first.strip_prefix("- ") {
        ("- ", after)
    } else if let Some(after) = first.strip_prefix("* ") {
        ("* ", after)
    } else if let Some(after) = first.strip_prefix("+ ") {
        ("+ ", after)
    } else {
        ("- ", first.trim_start())
    };
    let first_line = if match_task_marker(content, 0).is_some() {
        format!("{prefix}{content}")
    } else {
        format!("{prefix}[ ] {content}")
    };
    if rest.is_empty() {
        first_line
    } else {
        format!("{first_line}\n{}", rest.join("\n"))
    }
}

fn path_problem_error(problem: &PathProblem) -> RpcError {
    match problem.kind {
        PathProblemKind::Missing => RpcError::not_found(format!("Not found: {}", problem.name)),
        PathProblemKind::NoName => RpcError::invalid_params("Name must not be empty"),
        PathProblemKind::IntoItself => RpcError::invalid_params("Cannot move a folder into itself"),
        PathProblemKind::HiddenPath | PathProblemKind::HiddenFolder => {
            RpcError::invalid_params(format!("Hidden or ignored path segment: {}", problem.name))
        }
        PathProblemKind::NotAFolder => {
            RpcError::invalid_params(format!("Not a folder: {}", problem.name))
        }
        PathProblemKind::FolderExists
        | PathProblemKind::PageExists
        | PathProblemKind::FileExists => {
            RpcError::conflict(format!("Already exists: {}", problem.name))
        }
        PathProblemKind::Failed | PathProblemKind::None => {
            RpcError::io(if problem.detail.is_empty() {
                format!("Filesystem operation failed for {}", problem.name)
            } else {
                problem.detail.clone()
            })
        }
    }
}

fn require_str<'a>(params: &'a Value, key: &str) -> Result<&'a str, RpcError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params(format!("Missing required string param '{key}'")))
}

fn opt_str<'a>(params: &'a Value, key: &str) -> Option<&'a str> {
    params.get(key).and_then(Value::as_str)
}

fn opt_bool(params: &Value, key: &str) -> Option<bool> {
    params.get(key).and_then(Value::as_bool)
}

fn opt_usize(params: &Value, key: &str) -> Option<usize> {
    params
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
}

fn require_usize(params: &Value, key: &str) -> Result<usize, RpcError> {
    opt_usize(params, key)
        .ok_or_else(|| RpcError::invalid_params(format!("Missing required integer param '{key}'")))
}

fn opt_u32(params: &Value, key: &str) -> Option<u32> {
    params
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

fn opt_i32(params: &Value, key: &str) -> Option<i32> {
    params
        .get(key)
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
}

// ---------------------------------------------------------------------------
// Integration & unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_backend_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<AppBackend>();
    }

    #[test]
    fn bootstrap_and_theme_roundtrip_nocny2_to_papier2() {
        let mut backend = AppBackend::new();
        let boot = backend.dispatch("app.bootstrap", json!({})).unwrap();
        assert_eq!(boot["dark"], true);
        assert_eq!(boot["newLook"], true);
        assert_eq!(boot["vaultPath"], Value::Null);
        let vars = boot["themeCssVars"].as_object().unwrap();
        assert_eq!(vars["--brulion-bg"], "#000000");
        assert_eq!(vars["--brulion-bg-rail"], "#08080a");
        assert_eq!(vars["--brulion-bg-pane"], "#0e0e11");
        assert_eq!(vars["--brulion-accent"], "#ff7a66");

        let light = backend
            .dispatch("theme.setAppearance", json!({ "dark": false }))
            .unwrap();
        assert_eq!(light["dark"], false);
        assert_eq!(light["cssVars"]["--brulion-bg"], "#fbfcfd");
        assert_eq!(light["cssVars"]["--brulion-accent"], "#b8461c");

        let events = backend.take_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event, "theme.changed");
        assert_eq!(events[0].payload["dark"], false);

        let current = backend
            .dispatch("theme.getCssVariables", json!({}))
            .unwrap();
        assert_eq!(current["dark"], false);
        assert_eq!(current["cssVars"]["--brulion-bg"], "#fbfcfd");
    }

    #[test]
    fn vault_pages_backlinks_tasks_search_tags_journal_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("MojeNotatki");
        let vault_path = vault_dir.to_str().unwrap();

        let mut backend = AppBackend::new();

        // Commands needing a vault fail cleanly while closed.
        let err = backend.dispatch("tree.list", json!({})).unwrap_err();
        assert_eq!(err.code, "NO_VAULT");

        // Create and open a real vault on disk.
        let created = backend
            .dispatch("vault.create", json!({ "path": vault_path }))
            .unwrap();
        assert_eq!(created["open"], true);
        assert_eq!(created["vaultName"], "MojeNotatki");
        assert!(vault_dir.join(".brulion/config.json").is_file());
        let events = backend.take_events();
        assert!(events.iter().any(|e| e.event == "vault.changed"));

        // Close and reopen it via vault.open.
        let closed = backend.dispatch("vault.close", json!({})).unwrap();
        assert_eq!(closed["open"], false);
        let _ = backend.take_events();

        let opened = backend
            .dispatch("vault.open", json!({ "path": vault_path }))
            .unwrap();
        assert_eq!(opened["open"], true);
        let _ = backend.take_events();

        // Create two pages and link them with wikilinks, headings, and tags.
        let p1 = backend
            .dispatch(
                "page.create",
                json!({
                    "title": "Projekt Alfa",
                    "content": "# Projekt Alfa\n\n## Plan\n\nZobacz [[Notatka B]] #praca\n"
                }),
            )
            .unwrap();
        let p1_path = p1["path"].as_str().unwrap().to_owned();
        assert!(p1_path.ends_with("Projekt Alfa.md"));

        let p2 = backend
            .dispatch(
                "page.create",
                json!({
                    "title": "Notatka B",
                    "content": "# Notatka B\n\nSzczegóły projektu #praca #ważne\n"
                }),
            )
            .unwrap();
        let p2_path = p2["path"].as_str().unwrap().to_owned();
        let _ = backend.take_events();

        // Read & outline.
        let read = backend
            .dispatch("page.read", json!({ "path": &p1_path }))
            .unwrap();
        assert_eq!(read["title"], "Projekt Alfa");
        assert!(read["content"].as_str().unwrap().contains("[[Notatka B]]"));
        let orig_hash = read["hash"].as_str().unwrap().to_owned();
        assert!(!orig_hash.is_empty());

        let outline = backend
            .dispatch("page.outline", json!({ "path": &p1_path }))
            .unwrap();
        assert_eq!(outline["headings"].as_array().unwrap().len(), 2);
        assert_eq!(outline["headings"][1]["text"], "Plan");

        // Backlinks on Notatka B must include Projekt Alfa.
        let bl = backend
            .dispatch("page.backlinks", json!({ "path": &p2_path }))
            .unwrap();
        let links = bl["backlinks"].as_array().unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0]["path"], p1_path);

        // Write with matching expectHash succeeds; stale hash fails with CONFLICT.
        let written = backend
            .dispatch(
                "page.write",
                json!({
                    "path": &p1_path,
                    "content": "# Projekt Alfa\n\n## Plan\n\nZaktualizowano [[Notatka B]] #praca\n",
                    "expectHash": &orig_hash
                }),
            )
            .unwrap();
        assert_eq!(written["written"], true);
        let stale = backend
            .dispatch(
                "page.write",
                json!({
                    "path": &p1_path,
                    "content": "overwrite",
                    "expectHash": &orig_hash
                }),
            )
            .unwrap_err();
        assert_eq!(stale.code, "CONFLICT");

        // Tasks: add into today's journal, list, and toggle done.
        let added = backend
            .dispatch("tasks.add", json!({ "text": "Kupić kawę do biura" }))
            .unwrap();
        let task_path = added["path"].as_str().unwrap().to_owned();
        let task_line = added["line"].as_u64().unwrap();
        assert_eq!(added["task"]["status"], "todo");

        let open_tasks = backend
            .dispatch("tasks.list", json!({ "filter": "open" }))
            .unwrap();
        assert_eq!(open_tasks["total"], 1);
        assert_eq!(open_tasks["tasks"][0]["text"], "Kupić kawę do biura");

        let toggled = backend
            .dispatch(
                "tasks.toggle",
                json!({ "path": &task_path, "line": task_line }),
            )
            .unwrap();
        assert_eq!(toggled["changed"], true);
        assert_eq!(toggled["task"]["status"], "done");

        let open_after = backend
            .dispatch("tasks.list", json!({ "filter": "open" }))
            .unwrap();
        assert_eq!(open_after["total"], 0);

        // Journal list now contains today's daily note.
        let journal = backend.dispatch("journal.list", json!({})).unwrap();
        assert_eq!(journal["todayExists"], true);
        assert!(!journal["days"].as_array().unwrap().is_empty());

        // Search finds Polish text across notes.
        let search = backend
            .dispatch("search.query", json!({ "query": "Zaktualizowano" }))
            .unwrap();
        let hits = search["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["path"], p1_path);

        // Tags list contains #praca and #ważne.
        let tags = backend.dispatch("tags.list", json!({})).unwrap();
        let tag_names: Vec<&str> = tags["tags"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["tag"].as_str())
            .collect();
        assert!(tag_names.contains(&"praca"));
        assert!(tag_names.contains(&"ważne"));

        // Graph has nodes and the edge from Projekt Alfa -> Notatka B.
        let graph = backend.dispatch("graph.data", json!({})).unwrap();
        assert!(graph["nodes"].as_array().unwrap().len() >= 2);
        assert!(
            graph["edges"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["source"] == p1_path && e["target"] == p2_path)
        );

        // Tree list reports pages & counts.
        let tree = backend.dispatch("tree.list", json!({})).unwrap();
        assert!(tree["counts"]["pages"].as_u64().unwrap() >= 3);

        // Calendar range around today returns the journal entry.
        let today = journal["today"].as_str().unwrap();
        let cal = backend
            .dispatch("calendar.range", json!({ "from": today, "to": today }))
            .unwrap();
        assert!(!cal["items"].as_array().unwrap().is_empty());

        // Rename Notatka B -> Notatka C rewrites link in Projekt Alfa.
        let renamed = backend
            .dispatch(
                "page.rename",
                json!({ "path": &p2_path, "newTitle": "Notatka C" }),
            )
            .unwrap();
        let p2_new = renamed["path"].as_str().unwrap().to_owned();
        assert!(p2_new.ends_with("Notatka C.md"));
        let p1_after = backend
            .dispatch("page.read", json!({ "path": &p1_path }))
            .unwrap();
        assert!(p1_after["content"].as_str().unwrap().contains("Notatka C"));

        // Delete moves to trash.
        let deleted = backend
            .dispatch("page.delete", json!({ "path": &p2_new }))
            .unwrap();
        assert!(
            deleted["trashPath"]
                .as_str()
                .unwrap()
                .starts_with(".trash/")
        );

        // Commands, tabs, settings, sync, agents.
        let cmds = backend
            .dispatch("commands.list", json!({ "query": "search" }))
            .unwrap();
        assert!(!cmds["commands"].as_array().unwrap().is_empty());

        let tabs = backend.dispatch("tabs.state", json!({})).unwrap();
        assert_eq!(tabs["bar"].as_array().unwrap().len(), 1);

        let settings = backend
            .dispatch("settings.set", json!({ "language": "en", "fontSize": 16 }))
            .unwrap();
        assert_eq!(settings["app"]["language"], "en");
        assert_eq!(settings["app"]["fontSize"], 16);

        let sync = backend.dispatch("sync.status", json!({})).unwrap();
        assert_eq!(sync["vaultOpen"], true);

        let agents = backend.dispatch("agents.list", json!({})).unwrap();
        assert!(!agents["presets"].as_array().unwrap().is_empty());
    }

    #[test]
    fn unknown_method_returns_method_not_found() {
        let mut backend = AppBackend::new();
        let err = backend.dispatch("no.such.method", json!({})).unwrap_err();
        assert_eq!(err.code, "METHOD_NOT_FOUND");
    }
}
