//! Top-level application shell controller (`src/app/shell/appcontroller.{h,cpp}`):
//! lifecycle (`boot` → `onboarding` / `loading` → `ready` / `error`), vault opening (user,
//! recent, demo, documentation), tabs & split view & detached windows ([`TabSet`]), side panel
//! routing, CLI launch option parsing, single-instance message handling (stripping untrusted
//! `"dir"` on `"share"`), toast queue with action callbacks, tray calendar state & reopen guard,
//! permissions summary, remote-control status, sync status seam, and incoming shares
//! ([`ShareManager`]).
//!
//! Designed as a UI-free state machine over a narrow [`AppHost`] trait so it drives Tauri v2,
//! WASM, CLI, and unit tests cleanly without Qt dependencies.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use brulion_host::Clock;
use brulion_notebook::session::{docs_notebook_folder, docs_notebook_language};
use brulion_notebook::share::{opened_files_share, shared_content_to_json};
use brulion_qt::{clean_path, eq_ignoring_case};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::Vault;
use jiff::civil::Date;

use crate::appshare::{
    PendingShareView, SaveShareChoice, SaveShareResult, ShareAction, ShareFs, ShareManager,
    ShareWorkspace,
};
use crate::navigation::{Route, home_route, normalize_route, same_route, view_route};
use crate::remotecontrol::RemoteControlInfo;
use crate::tabs::TabSet;
use crate::traypopup::{
    Point, Rect, Size, TrayScreen, tray_popup_position_on_screen, tray_popup_should_reopen,
};

/// Application platform kind (`AppController::platform`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    Linux,
    MacOs,
    Windows,
    Android,
    Wasm,
}

impl Platform {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::MacOs => "macos",
            Self::Windows => "windows",
            Self::Android => "android",
            Self::Wasm => "wasm",
        }
    }

    pub const fn is_desktop(self) -> bool {
        matches!(self, Self::Linux | Self::MacOs | Self::Windows)
    }

    pub const fn is_android(self) -> bool {
        matches!(self, Self::Android)
    }

    pub const fn is_wasm(self) -> bool {
        matches!(self, Self::Wasm)
    }

    pub const fn is_touch(self) -> bool {
        matches!(self, Self::Android)
    }
}

/// Top-level app status (`"boot" | "onboarding" | "loading" | "ready" | "error"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppStatus {
    Boot,
    Onboarding,
    Loading,
    Ready,
    Error,
}

impl AppStatus {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Boot => "boot",
            Self::Onboarding => "onboarding",
            Self::Loading => "loading",
            Self::Ready => "ready",
            Self::Error => "error",
        }
    }
}

/// Parsed command-line launch options (`AppController::Options`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchOptions {
    pub vault: String,
    pub demo: bool,
    pub sample_language: String,
    pub onboarding: bool,
    pub intro: bool,
    pub route: String,
    pub popup: String,
    pub share_json: String,
    pub share_query: String,
    pub update_available: String,
    pub hidden: bool,
    pub capture: bool,
    pub today: bool,
    pub open_files: Vec<String>,
}

/// Parse launch arguments (`--vault`, `--demo`, `--sample-language`, `--onboarding`, `--intro`,
/// `--route`, `--popup`, `--share`, `--share-query`, `--update-available`, `--hidden`,
/// `--capture`, `--today`, `--open <file>...`).
pub fn parse_launch_options(args: &[String]) -> LaunchOptions {
    let mut opts = LaunchOptions::default();
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        let next = |idx: &mut usize| -> String {
            if *idx + 1 < args.len() {
                *idx += 1;
                args[*idx].clone()
            } else {
                String::new()
            }
        };
        match arg {
            "--vault" => opts.vault = next(&mut i),
            "--demo" => opts.demo = true,
            "--sample-language" => opts.sample_language = next(&mut i),
            "--onboarding" => opts.onboarding = true,
            "--intro" => opts.intro = true,
            "--route" => opts.route = next(&mut i),
            "--popup" => opts.popup = next(&mut i),
            "--share" => opts.share_json = next(&mut i),
            "--share-query" => opts.share_query = next(&mut i),
            "--update-available" => opts.update_available = next(&mut i),
            "--hidden" => opts.hidden = true,
            "--capture" => opts.capture = true,
            "--today" => opts.today = true,
            "--open" => {
                opts.open_files.extend(args[i + 1..].iter().cloned());
                break;
            }
            _ => {}
        }
        i += 1;
    }
    opts
}

/// Parse `--route <view|json>` into a normalized [`Route`] (empty if invalid).
pub fn parse_route_option(raw: &str) -> Route {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Route::new();
    }
    if trimmed.starts_with('{')
        && let Ok(Value::Object(obj)) = parse(trimmed.as_bytes())
    {
        return normalize_route(&obj);
    }
    normalize_route(&view_route(trimmed))
}

/// Format an auto-archive / auto-settle untouched period (`"a day"`, `"a week"`, `"%n day(s)"`).
pub fn untouched_period_text(days: i32) -> String {
    if days == 1 {
        tr!(
            "brulion::shell::AppController",
            "a day",
            disambiguation = "untouched for …"
        )
    } else if days == 7 {
        tr!(
            "brulion::shell::AppController",
            "a week",
            disambiguation = "untouched for …"
        )
    } else {
        tr!(
            "brulion::shell::AppController",
            "%n day(s)",
            disambiguation = "untouched for …"
        )
        .replace("%n", &days.to_string())
    }
}

/// Platform permission summary (`AppController::permissions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionsState {
    pub all_files_access: bool,
    pub notifications: bool,
    pub exact_alarms: bool,
    pub full_screen_alarms: bool,
    pub storage_permission_needed: bool,
    pub notifications_supported: bool,
    pub exact_alarms_needed: bool,
    pub full_screen_needed: bool,
}

impl Default for PermissionsState {
    fn default() -> Self {
        Self {
            all_files_access: true,
            notifications: true,
            exact_alarms: true,
            full_screen_alarms: true,
            storage_permission_needed: false,
            notifications_supported: true,
            exact_alarms_needed: false,
            full_screen_needed: false,
        }
    }
}

/// Sync status seam (`AppController::syncStatus`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncStatus {
    /// `"disabled" | "idle" | "syncing" | "error" | "offline"`.
    pub state: String,
    pub text: String,
    pub last_sync: String,
}

impl Default for SyncStatus {
    fn default() -> Self {
        Self {
            state: "disabled".to_owned(),
            text: String::new(),
            last_sync: String::new(),
        }
    }
}

/// Toast notification emitted by [`AppController`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastItem {
    pub id: i32,
    pub text: String,
    pub kind: String,
    pub action_label: String,
}

/// Signals emitted by [`AppController`] (drained with [`AppController::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    StatusChanged(AppStatus),
    CurrentRouteChanged,
    HistoryChanged,
    TabsChanged,
    WindowTabsChanged,
    TabRouteChanged(i32),
    SidePanelRouteChanged,
    SidePanelVisibleChanged(bool),
    PendingShareChanged,
    RemoteControlChanged,
    SyncStatusChanged,
    PermissionsChanged,
    ToastShown(ToastItem),
    ShowWindow,
    HideToTray,
    RequestUiAction(String),
    NotificationRequested { title: String, body: String },
    Quitting,
}

/// Narrow host interface supplying storage, vault operations, settings, and OS integration to
/// [`AppController`].
pub trait AppHost {
    fn platform(&self) -> Platform;
    fn version(&self) -> String;
    fn data_dir(&self) -> String;
    fn default_vault_path(&self) -> String;
    fn app_storage_vault_path(&self) -> String;
    fn ui_language(&self) -> String;
    fn today(&self) -> Date;
    fn tray_available(&self) -> bool {
        self.platform().is_desktop()
    }
    fn permissions(&self) -> PermissionsState {
        PermissionsState::default()
    }

    // ---- Persistent settings & per-notebook tabs
    fn intro_done(&self) -> bool;
    fn set_intro_done(&mut self, done: bool);
    fn last_vault(&self) -> String;
    fn set_last_vault(&mut self, path: &str);
    fn last_user_vault(&self) -> String;
    fn set_last_user_vault(&mut self, path: &str);
    fn load_saved_tabs(&self, vault_id: &str) -> Option<Vec<u8>>;
    fn save_tabs(&mut self, vault_id: &str, json: &[u8]);
    fn close_to_tray_enabled(&self) -> bool {
        false
    }
    fn tray_hint_shown(&self) -> bool {
        true
    }
    fn set_tray_hint_shown(&mut self, shown: bool) {
        let _ = shown;
    }

    // ---- Vault / workspace operations
    fn is_vault_open(&self) -> bool;
    fn open_vault_root(&self) -> String;
    fn open_vault_id(&self) -> String;
    fn folder_exists(&self, path: &str) -> bool;
    fn needs_storage_permission(&self, path: &str) -> bool {
        let _ = path;
        false
    }
    fn open_vault_folder(&mut self, path: &str, create_if_missing: bool) -> Result<(), String>;
    fn seed_demo_vault(&mut self, path: &str, language: &str) -> Result<(), String>;
    fn seed_docs_vault(&mut self, path: &str, language: &str) -> Result<(), String>;
    fn close_vault_folder(&mut self);
    fn append_journal_blocks(&mut self, markdown: &str) -> String;
    fn capture_to_journal(&mut self, text: &str) -> String;
    fn vault_mut(&mut self) -> Option<&mut Vault>;
}

struct AppShareWorkspace<'a> {
    status: &'static str,
    in_docs: bool,
    host: &'a mut dyn AppHost,
    open_recent: Option<String>,
}

impl ShareWorkspace for AppShareWorkspace<'_> {
    fn status(&self) -> &str {
        self.status
    }

    fn is_open(&self) -> bool {
        self.host.is_vault_open()
    }

    fn in_docs_vault(&self) -> bool {
        self.in_docs
    }

    fn last_user_vault(&self) -> String {
        self.host.last_user_vault()
    }

    fn open_recent_vault(&mut self, path: &str) -> bool {
        if path.is_empty() || !self.host.folder_exists(path) {
            return false;
        }
        self.open_recent = Some(path.to_owned());
        true
    }

    fn append_journal_blocks(&mut self, markdown: &str) -> String {
        self.host.append_journal_blocks(markdown)
    }

    fn capture_to_journal(&mut self, text: &str) -> String {
        self.host.capture_to_journal(text)
    }

    fn vault_mut(&mut self) -> Option<&mut Vault> {
        self.host.vault_mut()
    }
}

/// Top-level application shell controller (`src/app/shell/appcontroller.h`).
pub struct AppController {
    clock: Arc<dyn Clock>,
    options: LaunchOptions,
    status: AppStatus,
    intro_pending: bool,
    error_string: String,
    failed_vault_path: String,
    pending_vault_path: String,
    tabs: TabSet,
    side_panel_route: Route,
    side_panel_visible: bool,
    side_panel_allowed: bool,
    status_bar_shown: bool,
    source_mode_shown: bool,
    quitting: bool,
    remote_control: RemoteControlInfo,
    sync_available: bool,
    sync_status: SyncStatus,
    shares: ShareManager,
    next_toast_id: i32,
    toast_actions: HashMap<i32, String>,
    tray_hidden_at_ms: Option<u64>,
    tray_cursor_at_hide: Option<Point>,
    events: Vec<AppEvent>,
}

impl fmt::Debug for AppController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppController")
            .field("status", &self.status)
            .field("intro_pending", &self.intro_pending)
            .field("active_tab", &self.tabs.active())
            .field("tab_count", &self.tabs.size())
            .field("quitting", &self.quitting)
            .finish_non_exhaustive()
    }
}

impl AppController {
    pub fn new(clock: Arc<dyn Clock>, options: LaunchOptions, data_dir: impl Into<String>) -> Self {
        Self {
            clock,
            options,
            status: AppStatus::Boot,
            intro_pending: false,
            error_string: String::new(),
            failed_vault_path: String::new(),
            pending_vault_path: String::new(),
            tabs: TabSet::new(home_route()),
            side_panel_route: Route::new(),
            side_panel_visible: false,
            side_panel_allowed: false,
            status_bar_shown: false,
            source_mode_shown: false,
            quitting: false,
            remote_control: RemoteControlInfo::default(),
            sync_available: false,
            sync_status: SyncStatus::default(),
            shares: ShareManager::new(data_dir),
            next_toast_id: 1,
            toast_actions: HashMap::new(),
            tray_hidden_at_ms: None,
            tray_cursor_at_hide: None,
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<AppEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn status(&self) -> AppStatus {
        self.status
    }

    pub fn status_name(&self) -> &'static str {
        self.status.name()
    }

    pub fn intro_pending(&self) -> bool {
        self.intro_pending
    }

    pub fn error_string(&self) -> &str {
        &self.error_string
    }

    pub fn failed_vault_path(&self) -> &str {
        &self.failed_vault_path
    }

    pub fn pending_vault_path(&self) -> &str {
        &self.pending_vault_path
    }

    pub fn quitting(&self) -> bool {
        self.quitting
    }

    pub fn options(&self) -> &LaunchOptions {
        &self.options
    }

    pub fn dev_popup(&self) -> &str {
        &self.options.popup
    }

    pub fn start_hidden(&self, host: &dyn AppHost) -> bool {
        self.options.hidden && host.tray_available()
    }

    pub fn remote_control_info(&self) -> &RemoteControlInfo {
        &self.remote_control
    }

    pub fn set_remote_control_info(&mut self, info: RemoteControlInfo) {
        if self.remote_control == info {
            return;
        }
        self.remote_control = info;
        self.events.push(AppEvent::RemoteControlChanged);
    }

    pub fn sync_available(&self) -> bool {
        self.sync_available
    }

    pub fn sync_status(&self) -> &SyncStatus {
        &self.sync_status
    }

    pub fn set_sync_status(&mut self, available: bool, status: SyncStatus) {
        if self.sync_available == available && self.sync_status == status {
            return;
        }
        self.sync_available = available;
        self.sync_status = status;
        self.events.push(AppEvent::SyncStatusChanged);
    }

    // ---- Vault paths & docs detection ----------------------------------------------------------

    /// Language used for the sample and documentation notebooks (`--sample-language` or UI language).
    pub fn notebooks_language(&self, host: &dyn AppHost) -> String {
        let override_lang = self.options.sample_language.trim();
        let lang = if override_lang.is_empty() {
            host.ui_language()
        } else {
            override_lang.to_owned()
        };
        if lang.to_ascii_lowercase().starts_with("pl") {
            "pl".to_owned()
        } else {
            "en".to_owned()
        }
    }

    pub fn demo_vault_path(&self, host: &dyn AppHost) -> String {
        let lang = self.notebooks_language(host);
        let folder = if lang == "pl" {
            "Przykładowy brulion"
        } else {
            "Sample notebook"
        };
        clean_path(&format!("{}/{folder}", host.data_dir().replace('\\', "/")))
    }

    pub fn docs_vault_path(&self, host: &dyn AppHost) -> String {
        let lang = self.notebooks_language(host);
        let folder = docs_notebook_folder(&lang);
        clean_path(&format!("{}/{folder}", host.data_dir().replace('\\', "/")))
    }

    pub fn in_docs_vault(&self, host: &dyn AppHost) -> bool {
        if !host.is_vault_open() {
            return false;
        }
        let root = clean_path(&host.open_vault_root().replace('\\', "/"));
        let data = clean_path(&host.data_dir().replace('\\', "/"));
        for lang in ["pl", "en"] {
            let candidate = clean_path(&format!("{data}/{}", docs_notebook_folder(lang)));
            let matched = if cfg!(windows) {
                eq_ignoring_case(&root, &candidate)
            } else {
                root == candidate
            };
            if matched {
                return true;
            }
        }
        !docs_notebook_language(&data, &root).is_empty()
    }

    // ---- Startup & vault lifecycle -------------------------------------------------------------

    fn set_status(&mut self, status: AppStatus, error: String) {
        if self.status == status && self.error_string == error {
            return;
        }
        self.status = status;
        self.error_string = error;
        self.events.push(AppEvent::StatusChanged(status));
    }

    /// Run initial startup sequence (`AppController::start`).
    pub fn start(&mut self, host: &mut dyn AppHost, share_fs: &dyn ShareFs) {
        if self.options.onboarding {
            self.intro_pending = false;
            self.set_status(AppStatus::Onboarding, String::new());
            return;
        }
        if self.options.intro {
            self.intro_pending = true;
            self.set_status(AppStatus::Onboarding, String::new());
            return;
        }
        if self.options.demo {
            let target = if self.options.vault.is_empty() {
                self.demo_vault_path(host)
            } else {
                self.options.vault.clone()
            };
            self.open_demo_vault_at(host, share_fs, &target);
            return;
        }
        if !self.options.vault.is_empty() {
            let path = self.options.vault.clone();
            self.open_vault(host, share_fs, &path);
            return;
        }
        if host.platform().is_wasm() {
            let path = host.default_vault_path();
            self.open_vault(host, share_fs, &path);
            return;
        }
        let last = host.last_vault();
        if !last.is_empty() && host.folder_exists(&last) {
            self.open_vault(host, share_fs, &last);
            return;
        }
        if !last.is_empty() {
            self.toast(
                tr!(
                    "brulion::shell::AppController",
                    "The notebook folder %1 is not available.",
                    last
                ),
                "warning",
            );
        }
        self.intro_pending = !host.intro_done();
        self.set_status(AppStatus::Onboarding, String::new());
    }

    pub fn finish_intro(&mut self, host: &mut dyn AppHost) {
        host.set_intro_done(true);
        self.intro_pending = false;
    }

    pub fn open_vault(
        &mut self,
        host: &mut dyn AppHost,
        share_fs: &dyn ShareFs,
        raw_path: &str,
    ) -> bool {
        let path = clean_path(&raw_path.trim().replace('\\', "/"));
        if path.is_empty() {
            self.toast(
                tr!(
                    "brulion::shell::AppController",
                    "Choose a folder for the notebook."
                ),
                "warning",
            );
            return false;
        }
        if host.needs_storage_permission(&path) {
            self.pending_vault_path = path;
            self.events.push(AppEvent::PermissionsChanged);
            return false;
        }
        self.open_vault_inner(host, share_fs, &path, true, false, false)
    }

    pub fn open_recent_vault(
        &mut self,
        host: &mut dyn AppHost,
        share_fs: &dyn ShareFs,
        raw_path: &str,
    ) -> bool {
        let path = clean_path(&raw_path.trim().replace('\\', "/"));
        if path.is_empty() || !host.folder_exists(&path) {
            self.toast(
                tr!(
                    "brulion::shell::AppController",
                    "The notebook folder %1 is not available.",
                    raw_path
                ),
                "warning",
            );
            return false;
        }
        self.open_vault_inner(host, share_fs, &path, false, false, false)
    }

    pub fn open_demo_vault(&mut self, host: &mut dyn AppHost, share_fs: &dyn ShareFs) -> bool {
        let path = self.demo_vault_path(host);
        self.open_demo_vault_at(host, share_fs, &path)
    }

    fn open_demo_vault_at(
        &mut self,
        host: &mut dyn AppHost,
        share_fs: &dyn ShareFs,
        path: &str,
    ) -> bool {
        let lang = self.notebooks_language(host);
        if let Err(err) = host.seed_demo_vault(path, &lang) {
            self.toast(
                tr!(
                    "brulion::shell::AppController",
                    "Could not write all sample notes: %1",
                    err
                ),
                "error",
            );
        }
        self.open_vault_inner(host, share_fs, path, true, false, true)
    }

    pub fn open_docs_vault(&mut self, host: &mut dyn AppHost, share_fs: &dyn ShareFs) -> bool {
        let path = self.docs_vault_path(host);
        let lang = self.notebooks_language(host);
        if let Err(err) = host.seed_docs_vault(&path, &lang) {
            self.toast(
                tr!(
                    "brulion::shell::AppController",
                    "Could not update the documentation: %1",
                    err
                ),
                "error",
            );
        }
        self.open_vault_inner(host, share_fs, &path, true, true, false)
    }

    pub fn toggle_docs_vault(&mut self, host: &mut dyn AppHost, share_fs: &dyn ShareFs) -> bool {
        if self.in_docs_vault(host) {
            let back = host.last_user_vault();
            if !back.is_empty() && host.folder_exists(&back) {
                return self.open_recent_vault(host, share_fs, &back);
            }
            self.close_vault(host);
            return true;
        }
        self.open_docs_vault(host, share_fs)
    }

    pub fn retry_open_vault(&mut self, host: &mut dyn AppHost, share_fs: &dyn ShareFs) -> bool {
        if self.failed_vault_path.is_empty() {
            return false;
        }
        let path = self.failed_vault_path.clone();
        self.open_vault(host, share_fs, &path)
    }

    pub fn close_vault(&mut self, host: &mut dyn AppHost) {
        self.save_current_tabs(host);
        host.close_vault_folder();
        self.tabs.reset();
        self.side_panel_route = Route::new();
        self.side_panel_visible = false;
        self.failed_vault_path.clear();
        self.set_status(AppStatus::Onboarding, String::new());
        self.events.push(AppEvent::TabsChanged);
        self.events.push(AppEvent::CurrentRouteChanged);
    }

    fn open_vault_inner(
        &mut self,
        host: &mut dyn AppHost,
        share_fs: &dyn ShareFs,
        path: &str,
        create_if_missing: bool,
        is_docs: bool,
        _is_demo: bool,
    ) -> bool {
        self.save_current_tabs(host);
        self.pending_vault_path.clear();
        self.failed_vault_path.clear();
        self.set_status(AppStatus::Loading, String::new());

        match host.open_vault_folder(path, create_if_missing) {
            Ok(()) => {
                if !is_docs {
                    host.set_last_vault(path);
                    host.set_last_user_vault(path);
                }
                self.finish_opening(host, share_fs);
                true
            }
            Err(error) => {
                self.failed_vault_path = path.to_owned();
                let msg = tr!(
                    "brulion::shell::AppController",
                    "Could not open the notebook %1: %2",
                    path,
                    error
                );
                self.set_status(AppStatus::Error, msg);
                false
            }
        }
    }

    fn finish_opening(&mut self, host: &mut dyn AppHost, share_fs: &dyn ShareFs) {
        let vault_id = host.open_vault_id();
        if !vault_id.is_empty()
            && let Some(saved) = host.load_saved_tabs(&vault_id)
        {
            self.tabs.restore(&saved);
        } else {
            self.tabs.reset();
        }
        self.side_panel_route = Route::new();
        self.side_panel_visible = false;
        self.set_status(AppStatus::Ready, String::new());
        self.events.push(AppEvent::TabsChanged);
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);

        // Apply one-shot launch options.
        let route_opt = std::mem::take(&mut self.options.route);
        if !route_opt.is_empty() {
            let route = parse_route_option(&route_opt);
            if !route.is_empty() {
                self.navigate(&route, false);
            }
        }
        if std::mem::take(&mut self.options.today) {
            self.open_today(host);
        }
        if std::mem::take(&mut self.options.capture) {
            self.request_quick_capture(host);
        }
        let share_json = std::mem::take(&mut self.options.share_json);
        if !share_json.is_empty() {
            self.receive_share_json(host, share_fs, share_json.as_bytes());
        }
        let share_query = std::mem::take(&mut self.options.share_query);
        if !share_query.is_empty() {
            self.receive_share_query(host, share_fs, &share_query);
        }
        let open_files = std::mem::take(&mut self.options.open_files);
        if !open_files.is_empty() {
            let share = opened_files_share(&open_files, "");
            let obj = shared_content_to_json(&share);
            self.receive_share(host, share_fs, &obj);
        }
        self.apply_pending_share(host, share_fs);
    }

    fn save_current_tabs(&self, host: &mut dyn AppHost) {
        if !host.is_vault_open() || self.status != AppStatus::Ready {
            return;
        }
        let id = host.open_vault_id();
        if !id.is_empty() {
            host.save_tabs(&id, &self.tabs.save());
        }
    }

    // ---- Navigation & Tabs ---------------------------------------------------------------------

    pub fn tabs(&self) -> &TabSet {
        &self.tabs
    }

    pub fn current_route(&self) -> Route {
        self.tabs.route(self.tabs.focused_bar_tab())
    }

    pub fn current_view(&self) -> String {
        self.current_route().value("view").to_qstring()
    }

    pub fn can_go_back(&self) -> bool {
        self.tabs
            .history(self.tabs.focused_bar_tab())
            .is_some_and(|h| h.can_go_back())
    }

    pub fn can_go_forward(&self) -> bool {
        self.tabs
            .history(self.tabs.focused_bar_tab())
            .is_some_and(|h| h.can_go_forward())
    }

    pub fn at_home(&self) -> bool {
        same_route(&self.current_route(), self.tabs.home())
    }

    pub fn side_panel_route(&self) -> &Route {
        &self.side_panel_route
    }

    pub fn side_panel_visible(&self) -> bool {
        self.side_panel_visible
    }

    pub fn set_side_panel_visible(&mut self, visible: bool) {
        if self.side_panel_visible == visible {
            return;
        }
        self.side_panel_visible = visible;
        self.events.push(AppEvent::SidePanelVisibleChanged(visible));
    }

    pub fn side_panel_allowed(&self) -> bool {
        self.side_panel_allowed
    }

    pub fn set_side_panel_allowed(&mut self, allowed: bool) {
        self.side_panel_allowed = allowed;
    }

    pub fn status_bar_shown(&self) -> bool {
        self.status_bar_shown
    }

    pub fn set_status_bar_shown(&mut self, shown: bool) {
        self.status_bar_shown = shown;
    }

    pub fn source_mode_shown(&self) -> bool {
        self.source_mode_shown
    }

    pub fn set_source_mode_shown(&mut self, shown: bool) {
        self.source_mode_shown = shown;
    }

    pub fn navigate(&mut self, route: &Route, new_pane: bool) -> bool {
        let normalized = normalize_route(route);
        if normalized.is_empty() {
            return false;
        }
        if new_pane && self.side_panel_allowed {
            let changed = !same_route(&self.side_panel_route, &normalized);
            self.side_panel_route = normalized;
            if changed {
                self.events.push(AppEvent::SidePanelRouteChanged);
            }
            self.set_side_panel_visible(true);
            return true;
        }
        let active = self.tabs.active();
        if !self.tabs.navigate(active, &normalized) {
            return false;
        }
        self.events.push(AppEvent::TabRouteChanged(active));
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
        true
    }

    pub fn replace_route(&mut self, route: &Route) -> bool {
        let active = self.tabs.active();
        if !self.tabs.replace(active, route) {
            return false;
        }
        self.events.push(AppEvent::TabRouteChanged(active));
        self.events.push(AppEvent::CurrentRouteChanged);
        true
    }

    pub fn back(&mut self) -> bool {
        let active = self.tabs.active();
        if !self.tabs.back(active) {
            return false;
        }
        self.events.push(AppEvent::TabRouteChanged(active));
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
        true
    }

    pub fn forward(&mut self) -> bool {
        let active = self.tabs.active();
        if !self.tabs.forward(active) {
            return false;
        }
        self.events.push(AppEvent::TabRouteChanged(active));
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
        true
    }

    pub fn go_home(&mut self) -> bool {
        let active = self.tabs.active();
        if !self.tabs.go_home(active) {
            return false;
        }
        self.events.push(AppEvent::TabRouteChanged(active));
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
        true
    }

    /// Android back key: returns `true` if handled (went back or returned home), `false` if app
    /// should close/minimize.
    pub fn handle_back_key(&mut self) -> bool {
        if self.back() {
            return true;
        }
        if !self.at_home() {
            return self.go_home();
        }
        false
    }

    pub fn open_page(&mut self, path: &str, line: Option<i32>, new_pane: bool) -> bool {
        let mut r = Object::new();
        r.insert("view", "page");
        r.insert("path", paths::normalize(path));
        if let Some(l) = line
            && l >= 0
        {
            r.insert("line", l);
        }
        self.navigate(&r, new_pane)
    }

    pub fn open_journal(&mut self, date: Date, new_pane: bool) -> bool {
        let mut r = Object::new();
        r.insert("view", "journal");
        r.insert(
            "date",
            format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day()),
        );
        self.navigate(&r, new_pane)
    }

    pub fn open_today(&mut self, host: &dyn AppHost) -> bool {
        self.open_journal(host.today(), false)
    }

    pub fn open_tag(&mut self, tag: &str, new_pane: bool) -> bool {
        let mut r = Object::new();
        r.insert("view", "tag");
        r.insert("tag", tag.trim());
        self.navigate(&r, new_pane)
    }

    pub fn open_tab(&mut self, route: &Route, select: bool) -> i32 {
        let id = self.tabs.open(route, select);
        if id == 0 {
            self.toast(
                tr!(
                    "brulion::shell::AppController",
                    "Too many tabs are open: close some first."
                ),
                "warning",
            );
            return 0;
        }
        self.events.push(AppEvent::TabsChanged);
        if select {
            self.events.push(AppEvent::CurrentRouteChanged);
            self.events.push(AppEvent::HistoryChanged);
        }
        id
    }

    pub fn open_window(&mut self, route: &Route) -> i32 {
        let id = self.tabs.open_window(route);
        if id == 0 {
            self.toast(
                tr!(
                    "brulion::shell::AppController",
                    "Too many tabs are open: close some first."
                ),
                "warning",
            );
            return 0;
        }
        self.events.push(AppEvent::WindowTabsChanged);
        self.events.push(AppEvent::TabsChanged);
        id
    }

    pub fn close_tab(&mut self, id: i32) -> bool {
        if !self.tabs.close(id) {
            return false;
        }
        self.events.push(AppEvent::TabsChanged);
        self.events.push(AppEvent::WindowTabsChanged);
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
        true
    }

    pub fn select_tab(&mut self, id: i32) -> bool {
        if !self.tabs.select(id) {
            return false;
        }
        self.events.push(AppEvent::TabsChanged);
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
        true
    }

    pub fn split_view(&mut self, id: i32) -> bool {
        if !self.tabs.split(id) {
            return false;
        }
        self.events.push(AppEvent::TabsChanged);
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
        true
    }

    pub fn close_split(&mut self) -> bool {
        if !self.tabs.close_split() {
            return false;
        }
        self.events.push(AppEvent::TabsChanged);
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
        true
    }

    /// Follow a page rename across all tabs and the side panel.
    pub fn on_path_renamed(&mut self, old_path: &str, new_path: &str) {
        let rewrite = |r: &mut Route| {
            let cur = r.value("path").to_qstring();
            if cur == old_path {
                r.insert("path", new_path);
            }
        };
        self.tabs.transform(rewrite);
        if self.side_panel_route.value("path").to_qstring() == old_path {
            self.side_panel_route.insert("path", new_path);
            self.events.push(AppEvent::SidePanelRouteChanged);
        }
        self.events.push(AppEvent::CurrentRouteChanged);
    }

    /// Drop routes referring to a deleted path across all tabs and the side panel.
    pub fn on_path_removed(&mut self, path: &str) {
        let (changed, _) = self
            .tabs
            .remove_if(|r| r.value("path").to_qstring() == path);
        if self.side_panel_route.value("path").to_qstring() == path {
            self.side_panel_route = Route::new();
            self.events.push(AppEvent::SidePanelRouteChanged);
        }
        for id in changed {
            self.events.push(AppEvent::TabRouteChanged(id));
        }
        self.events.push(AppEvent::CurrentRouteChanged);
        self.events.push(AppEvent::HistoryChanged);
    }

    // ---- Quick capture, toasts, window/tray, quit ----------------------------------------------

    pub fn request_quick_capture(&mut self, host: &dyn AppHost) {
        if self.status != AppStatus::Ready || self.in_docs_vault(host) {
            self.toast(
                tr!(
                    "brulion::shell::AppController",
                    "Quick capture writes into your own notebook. Open or create one first."
                ),
                "warning",
            );
            return;
        }
        self.events
            .push(AppEvent::RequestUiAction("capture".to_owned()));
    }

    pub fn toast(&mut self, text: impl Into<String>, kind: impl Into<String>) -> i32 {
        self.toast_with_action(text, kind, "")
    }

    pub fn toast_with_action(
        &mut self,
        text: impl Into<String>,
        kind: impl Into<String>,
        action_label: impl Into<String>,
    ) -> i32 {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        let label = action_label.into();
        if !label.is_empty() {
            self.toast_actions.insert(id, label.clone());
        }
        self.events.push(AppEvent::ToastShown(ToastItem {
            id,
            text: text.into(),
            kind: kind.into(),
            action_label: label,
        }));
        id
    }

    pub fn toast_action_label(&self, id: i32) -> Option<&str> {
        self.toast_actions.get(&id).map(String::as_str)
    }

    /// Handle window close request: hides to tray if close-to-tray is enabled and not quitting,
    /// returning `true` when the close should be vetoed (hidden to tray).
    pub fn handle_window_close(&mut self, host: &mut dyn AppHost) -> bool {
        if self.quitting || !host.tray_available() || !host.close_to_tray_enabled() {
            self.save_current_tabs(host);
            return false;
        }
        self.events.push(AppEvent::HideToTray);
        if !host.tray_hint_shown() {
            host.set_tray_hint_shown(true);
            self.events.push(AppEvent::NotificationRequested {
                title: tr!("brulion::shell::AppController", "Brulion is still running"),
                body: tr!(
                    "brulion::shell::AppController",
                    "Reminders keep working. To quit, use “Quit” in the tray icon's menu."
                ),
            });
        }
        true
    }

    pub fn quit(&mut self, host: &mut dyn AppHost) {
        if self.quitting {
            return;
        }
        self.save_current_tabs(host);
        self.quitting = true;
        self.events.push(AppEvent::Quitting);
    }

    // ---- Tray popup reopen guard & positioning -------------------------------------------------

    pub fn mark_tray_popup_hidden(&mut self, cursor: Option<Point>) {
        self.tray_hidden_at_ms = Some(self.clock.monotonic_ms());
        self.tray_cursor_at_hide = cursor;
    }

    pub fn tray_popup_should_reopen(&self, icon: Rect, cursor_at_click: Option<Point>) -> bool {
        let ms = match self.tray_hidden_at_ms {
            Some(at) => self.clock.monotonic_ms().saturating_sub(at) as i64,
            None => -1,
        };
        tray_popup_should_reopen(ms, self.tray_cursor_at_hide, icon, cursor_at_click)
    }

    pub fn tray_popup_position(
        &self,
        icon: Rect,
        cursor: Option<Point>,
        screens: &[TrayScreen],
        popup: Size,
        margin: i32,
    ) -> Point {
        tray_popup_position_on_screen(icon, cursor, screens, popup, margin)
    }

    // ---- Single-instance messages --------------------------------------------------------------

    /// Handle a single-instance IPC message (`"show"`, `"capture"`, `"today"`, `"open"`, `"share"`).
    /// On `"share"`, strips untrusted `"dir"` from the payload so a second instance can never ask
    /// the running app to delete an arbitrary folder.
    pub fn handle_instance_message(
        &mut self,
        host: &mut dyn AppHost,
        share_fs: &dyn ShareFs,
        command: &str,
        payload: &Object,
    ) {
        match command {
            "show" => self.events.push(AppEvent::ShowWindow),
            "capture" => {
                self.events.push(AppEvent::ShowWindow);
                self.request_quick_capture(host);
            }
            "today" => {
                self.events.push(AppEvent::ShowWindow);
                self.open_today(host);
            }
            "open" => {
                self.events.push(AppEvent::ShowWindow);
                let vault = payload.value("vault").to_qstring();
                if !vault.is_empty() && host.is_vault_open() {
                    let current = clean_path(&host.open_vault_root().replace('\\', "/"));
                    let wanted = clean_path(&vault.replace('\\', "/"));
                    let same = if cfg!(windows) {
                        eq_ignoring_case(&current, &wanted)
                    } else {
                        current == wanted
                    };
                    if !same {
                        self.toast(
                            tr!(
                                "brulion::shell::AppController",
                                "The command line asked to open a page of another notebook (%1).",
                                vault
                            ),
                            "warning",
                        );
                        return;
                    }
                }
                let path = payload.value("path").to_qstring();
                let line = payload.get("line").map(Value::to_int);
                if !path.is_empty() {
                    self.open_page(&path, line, false);
                }
            }
            "share" => {
                // Strip "dir": another process must never name a folder for this instance to delete.
                let mut clean = payload.clone();
                clean.remove("dir");
                self.receive_share(host, share_fs, &clean);
            }
            _ => {}
        }
    }

    // ---- Incoming shares (appshare.cpp) --------------------------------------------------------

    pub fn share_inbox_path(&self) -> String {
        self.shares.share_inbox_path()
    }

    pub fn has_pending_share(&self) -> bool {
        self.shares.has_pending_share()
    }

    pub fn pending_share(&self) -> Option<PendingShareView> {
        self.shares.pending_share()
    }

    pub fn shared_for_extensions(&self, edited_text: &str) -> Object {
        self.shares.shared_for_extensions(edited_text)
    }

    pub fn receive_share_json(
        &mut self,
        host: &mut dyn AppHost,
        share_fs: &dyn ShareFs,
        json: &[u8],
    ) {
        let open_recent = {
            let mut ws = AppShareWorkspace {
                status: self.status.name(),
                in_docs: self.in_docs_vault(host),
                host,
                open_recent: None,
            };
            self.shares.receive_share_json(share_fs, &mut ws, json);
            ws.open_recent
        };
        self.drain_share_actions(host);
        if let Some(path) = open_recent {
            self.open_recent_vault(host, share_fs, &path);
        }
    }

    pub fn receive_share_query(
        &mut self,
        host: &mut dyn AppHost,
        share_fs: &dyn ShareFs,
        query: &str,
    ) {
        let open_recent = {
            let mut ws = AppShareWorkspace {
                status: self.status.name(),
                in_docs: self.in_docs_vault(host),
                host,
                open_recent: None,
            };
            self.shares.receive_share_query(share_fs, &mut ws, query);
            ws.open_recent
        };
        self.drain_share_actions(host);
        if let Some(path) = open_recent {
            self.open_recent_vault(host, share_fs, &path);
        }
    }

    pub fn receive_share(&mut self, host: &mut dyn AppHost, share_fs: &dyn ShareFs, map: &Object) {
        let open_recent = {
            let mut ws = AppShareWorkspace {
                status: self.status.name(),
                in_docs: self.in_docs_vault(host),
                host,
                open_recent: None,
            };
            self.shares.receive_share(share_fs, &mut ws, map);
            ws.open_recent
        };
        self.drain_share_actions(host);
        if let Some(path) = open_recent {
            self.open_recent_vault(host, share_fs, &path);
        }
    }

    pub fn apply_pending_share(&mut self, host: &mut dyn AppHost, share_fs: &dyn ShareFs) {
        let open_recent = {
            let mut ws = AppShareWorkspace {
                status: self.status.name(),
                in_docs: self.in_docs_vault(host),
                host,
                open_recent: None,
            };
            self.shares.apply_pending_share(share_fs, &mut ws);
            ws.open_recent
        };
        self.drain_share_actions(host);
        if let Some(path) = open_recent {
            self.open_recent_vault(host, share_fs, &path);
        }
    }

    pub fn save_share(
        &mut self,
        host: &mut dyn AppHost,
        share_fs: &dyn ShareFs,
        choice: &SaveShareChoice,
    ) -> SaveShareResult {
        let result = {
            let mut ws = AppShareWorkspace {
                status: self.status.name(),
                in_docs: self.in_docs_vault(host),
                host,
                open_recent: None,
            };
            self.shares.save_share(share_fs, &mut ws, choice)
        };
        self.drain_share_actions(host);
        result
    }

    pub fn dismiss_share(&mut self, share_fs: &dyn ShareFs) {
        self.shares.dismiss_share(share_fs);
        for action in self.shares.take_actions() {
            if matches!(action, ShareAction::PendingShareChanged) {
                self.events.push(AppEvent::PendingShareChanged);
            }
        }
    }

    fn drain_share_actions(&mut self, host: &dyn AppHost) {
        for action in self.shares.take_actions() {
            match action {
                ShareAction::PendingShareChanged => {
                    self.events.push(AppEvent::PendingShareChanged);
                }
                ShareAction::ShowWindow => {
                    self.events.push(AppEvent::ShowWindow);
                }
                ShareAction::RequestUiAction(name) => {
                    self.events.push(AppEvent::RequestUiAction(name));
                }
                ShareAction::Toast { message, kind } => {
                    self.toast(message, kind);
                }
                ShareAction::OpenToday => {
                    self.open_today(host);
                }
                ShareAction::OpenPage(path) => {
                    self.open_page(&path, None, false);
                }
            }
        }
    }

    /// Encode a JSON payload object as compact JSON bytes (helper for tests and hosts).
    pub fn encode_json(obj: &Object) -> Vec<u8> {
        to_json(&Value::Object(obj.clone()), JsonFormat::Compact).into_bytes()
    }
}
