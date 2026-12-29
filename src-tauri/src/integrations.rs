//! Native integrations backed by pure-Rust core crates:
//!
//! 1. **GitHub / GitLab / Codeberg (Forgejo) Repository Sync** ([`brulion_github`]),
//! 2. **CalDAV Calendar Subscriptions & Bidirectional CalDAV Tasks** ([`brulion_caldav`]), and
//! 3. **Syncthing Live Status & `.stignore` Helper** ([`brulion_sync::syncthing`]).
//!
//! All network calls run over `tauri_plugin_http::reqwest` (`rustls-tls`) inside dedicated
//! `spawn_blocking` threads with single-threaded FIFO event loops so desktop and Android stay
//! responsive without unsafe code or desktop-only dependencies. Secrets (tokens, passwords, API
//! keys) are persisted only inside `shell-state.json` (`0o600` on Unix) and are redacted from
//! `Debug` output and public IPC DTOs.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use brulion_caldav::calendarsync::{CalendarRunReport, CalendarSync};
use brulion_caldav::client::{CalDavClient, Discovery};
use brulion_caldav::eventalarms::{AlarmQuery, EventAlarmLimits, event_notifications_of_store};
use brulion_caldav::eventchange::{
    EventIntent, EventMoment, EventPatch, EventTimes, IntentKind, add_to_outbox, event_fields,
    instance_from_text, instance_text, new_event_uid, planned_change, problem_text,
};
use brulion_caldav::events::{
    CalendarData, ParseLimits, Participant, Participation, append_calendar_data, normalized_color,
    occurrences, typed_address,
};
use brulion_caldav::feed::feed_url;
use brulion_caldav::files::StdFiles;
use brulion_caldav::rrule::ExpandLimits;
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarStore, Subscription,
};
use brulion_caldav::taskmap::TodoContext;
use brulion_crypto::sha256_hex;
use brulion_dates::{DateSpec, UiLocale};
use brulion_extensions::events::Origin;
use brulion_github::address::{
    is_valid_branch_name, is_valid_owner, is_valid_repo_name, normalize_folder,
};
use brulion_github::client::{
    BranchHead, ErrorCode as GitHubErrorCode, GitHubError, RepoHost, RepoId, Repository,
};
use brulion_github::hostaddress::{HostKind, make_host};
use brulion_github::reposync::{
    ChangeKind, CommitReport, PullReport, RepoLink, RepoSync, RepoSyncEnv, change_kind_name,
};
use brulion_host::{
    Header as HostHeader, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, HttpResult,
    RequestId,
};
use brulion_index::{Links, VaultIndex, reads_text};
use brulion_notebook::dialect_config;
use brulion_qurl::{ParsingMode, Url as QUrl};
use brulion_reminders::ScheduledNotification;
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::{Callback, Post, Task};
use brulion_sync::request::NowMs;
use brulion_sync::syncthing::{
    SyncthingClient, SyncthingError, SyncthingFolder, SyncthingStatus, stignore_template,
    syncthing_default_url,
};
use brulion_util::paths as vault_paths;
use brulion_vault::{LocalStore, StdFs, SystemClock, Vault, VaultClock, VaultEvent, VaultFs};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ZonedDateTime};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_http::reqwest;

use crate::backend::AppBackend;
use crate::paths::{
    GitHostKind, PersistedCalDavAccount, PersistedCalDavConfig, PersistedGitHubConfig,
    PersistedIntegrationsState, PersistedSyncthingConfig, TEMP_PREFIX, err, io_err,
    load_integrations_state, normalize_root_str, save_integrations_state, validate_root,
};
use crate::reminders::ReminderRuntime;
use crate::rpc::SHELL_EVENT;
use crate::sync::{
    SyncEventLoop, build_http_client, current_clock_label, current_sync_time, execute_http_request,
};

/// Maximum response body size for Git host REST API calls (64 MiB).
const MAX_HOST_HTTP_BYTES: i64 = 64 * 1024 * 1024;

/// Default connection test timeout in milliseconds for CalDAV & Syncthing probes.
const PROBE_TIMEOUT_MS: i32 = 20_000;

/// Default Markdown page created/updated for bidirectional CalDAV tasks.
const DEFAULT_CALDAV_TASK_PAGE: &str = "CalDAV Tasks.md";

/// Serializes concurrent `github_sync_now` invocations.
static GITHUB_SYNC_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Serializes concurrent `caldav_sync_now` invocations.
static CALDAV_SYNC_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Monotonic counter for atomic `.stignore` writes.
static STIGNORE_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Whether a GitHub or calendar sync writes into the notebook now.
pub fn is_syncing() -> bool {
    GITHUB_SYNC_IN_FLIGHT.load(Ordering::Acquire) || CALDAV_SYNC_IN_FLIGHT.load(Ordering::Acquire)
}

struct InFlightGuard(&'static AtomicBool);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------
// Managed integration configuration state (persisted inside shell-state.json)
// ---------------------------------------------------------------------------

/// Managed Tauri state holding persisted GitHub, CalDAV, and Syncthing configs synchronized with
/// `shell-state.json` (`0o600` on Unix).
#[derive(Debug, Default)]
pub struct IntegrationsState {
    state_path: Option<PathBuf>,
    persisted: PersistedIntegrationsState,
}

impl IntegrationsState {
    /// Loads existing `github`, `caldav`, and `syncthing` configurations from `state_path` (when
    /// present).
    pub fn with_state_path(state_path: Option<PathBuf>) -> Self {
        let persisted = state_path
            .as_deref()
            .map(load_integrations_state)
            .unwrap_or_default();
        Self::from_persisted(state_path, persisted)
    }

    /// Builds the state from an already loaded section (`crate::paths::StartupShellState`).
    pub fn from_persisted(
        state_path: Option<PathBuf>,
        persisted: PersistedIntegrationsState,
    ) -> Self {
        Self {
            state_path,
            persisted,
        }
    }

    pub fn github_config(&self) -> PersistedGitHubConfig {
        self.persisted.github.clone().unwrap_or_default()
    }

    pub fn set_github_config(&mut self, mut cfg: PersistedGitHubConfig) -> Result<(), String> {
        cfg.normalize();
        self.persisted.github = Some(cfg);
        self.persist()
    }

    pub fn caldav_config(&self) -> PersistedCalDavConfig {
        self.persisted.caldav.clone().unwrap_or_default()
    }

    pub fn set_caldav_config(&mut self, mut cfg: PersistedCalDavConfig) -> Result<(), String> {
        cfg.normalize();
        self.persisted.caldav = Some(cfg);
        self.persist()
    }

    pub fn syncthing_config(&self) -> PersistedSyncthingConfig {
        self.persisted.syncthing.clone().unwrap_or_default()
    }

    pub fn set_syncthing_config(
        &mut self,
        mut cfg: PersistedSyncthingConfig,
    ) -> Result<(), String> {
        cfg.normalize();
        self.persisted.syncthing = Some(cfg);
        self.persist()
    }

    fn persist(&self) -> Result<(), String> {
        if let Some(path) = self.state_path.as_deref() {
            save_integrations_state(path, &self.persisted)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Public IPC DTOs (secrets redacted)
// ---------------------------------------------------------------------------

/// Redacted GitHub / GitLab / Forgejo configuration returned to the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubConfigDto {
    pub host_kind: GitHostKind,
    pub api_base_url: String,
    pub owner: String,
    pub repo: String,
    pub branch: String,
    pub subdir: String,
    pub has_token: bool,
    pub auto_pull_on_open: bool,
    pub commit_author_name: String,
    pub commit_author_email: String,
    pub last_synced_at: String,
    pub last_commit_sha: String,
}

impl From<&PersistedGitHubConfig> for GitHubConfigDto {
    fn from(cfg: &PersistedGitHubConfig) -> Self {
        Self {
            host_kind: cfg.host_kind,
            api_base_url: cfg.api_base_url.clone(),
            owner: cfg.owner.clone(),
            repo: cfg.repo.clone(),
            branch: cfg.branch.clone(),
            subdir: cfg.subdir.clone(),
            has_token: !cfg.token.is_empty(),
            auto_pull_on_open: cfg.auto_pull_on_open,
            commit_author_name: cfg.commit_author_name.clone(),
            commit_author_email: cfg.commit_author_email.clone(),
            last_synced_at: cfg.last_synced_at.clone(),
            last_commit_sha: cfg.last_commit_sha.clone(),
        }
    }
}

/// Payload accepted by `github_save_config` and optional draft override for
/// `github_test_connection`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveGitHubConfigArgs {
    #[serde(default)]
    pub host_kind: GitHostKind,
    #[serde(default)]
    pub api_base_url: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub subdir: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub clear_token: bool,
    #[serde(default)]
    pub auto_pull_on_open: bool,
    #[serde(default)]
    pub commit_author_name: String,
    #[serde(default)]
    pub commit_author_email: String,
}

impl fmt::Debug for SaveGitHubConfigArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaveGitHubConfigArgs")
            .field("host_kind", &self.host_kind)
            .field("api_base_url", &self.api_base_url)
            .field("owner", &self.owner)
            .field("repo", &self.repo)
            .field("branch", &self.branch)
            .field("subdir", &self.subdir)
            .field(
                "has_token_input",
                &self.token.as_deref().is_some_and(|t| !t.trim().is_empty()),
            )
            .field("clear_token", &self.clear_token)
            .field("auto_pull_on_open", &self.auto_pull_on_open)
            .field("commit_author_name", &self.commit_author_name)
            .field("commit_author_email", &self.commit_author_email)
            .finish()
    }
}

/// Sync operation requested by `github_sync_now`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitHubSyncMode {
    Pull,
    Push,
    #[default]
    Sync,
}

/// Result of `github_test_connection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubTestResultDto {
    pub ok: bool,
    pub message: String,
    pub default_branch: String,
    pub head_sha: String,
}

/// Result of `github_sync_now` / `github_commit_changes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubSyncResultDto {
    pub ok: bool,
    pub pulled_files: u32,
    pub pushed_files: u32,
    pub head_sha: String,
    pub conflicts: Vec<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal_url: Option<String>,
}

/// One uncommitted local change in a GitHub/GitLab/Forgejo linked vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubLocalChangeDto {
    pub path: String,
    /// `"added"` | `"modified"` | `"deleted"`
    pub kind: String,
    pub proposed: bool,
    pub diff_preview: String,
}

/// Result of `github_local_changes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubLocalChangesDto {
    pub has_pulled: bool,
    pub head_commit: String,
    pub changes: Vec<GitHubLocalChangeDto>,
}

/// Payload accepted by `github_commit_changes`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubCommitArgs {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub propose: bool,
    #[serde(default)]
    pub proposal_title: String,
    #[serde(default)]
    pub proposal_body: String,
}

/// Payload accepted by `github_clone_as_vault`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubCloneArgs {
    pub config: SaveGitHubConfigArgs,
    pub target_dir: String,
}

/// Result of `github_clone_as_vault`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubCloneResultDto {
    pub ok: bool,
    pub vault_path: String,
    pub pulled_files: u32,
    pub head_sha: String,
    pub message: String,
}

fn default_true_bool() -> bool {
    true
}

/// One additional redacted CalDAV account returned to the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavAccountDto {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub server_url: String,
    pub username: String,
    pub has_password: bool,
    pub email_addresses: Vec<String>,
    pub calendar_url: String,
    pub calendar_name: String,
    pub task_list_url: String,
    pub sync_tasks_bidirectional: bool,
    pub alarms_enabled: bool,
}

impl From<&PersistedCalDavAccount> for CalDavAccountDto {
    fn from(acct: &PersistedCalDavAccount) -> Self {
        Self {
            id: acct.id.clone(),
            label: acct.label.clone(),
            enabled: acct.enabled,
            server_url: acct.server_url.clone(),
            username: acct.username.clone(),
            has_password: !acct.password.is_empty(),
            email_addresses: acct.email_addresses.clone(),
            calendar_url: acct.calendar_url.clone(),
            calendar_name: acct.calendar_name.clone(),
            task_list_url: acct.task_list_url.clone(),
            sync_tasks_bidirectional: acct.sync_tasks_bidirectional,
            alarms_enabled: acct.alarms_enabled,
        }
    }
}

/// Payload for one additional CalDAV account accepted by `caldav_save_config`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCalDavAccountArgs {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true_bool")]
    pub enabled: bool,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    #[serde(default)]
    pub email_addresses: Vec<String>,
    #[serde(default)]
    pub calendar_url: String,
    #[serde(default)]
    pub calendar_name: String,
    #[serde(default)]
    pub task_list_url: String,
    #[serde(default)]
    pub sync_tasks_bidirectional: bool,
    #[serde(default = "default_true_bool")]
    pub alarms_enabled: bool,
}

impl Default for SaveCalDavAccountArgs {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            enabled: true,
            server_url: String::new(),
            username: String::new(),
            password: None,
            clear_password: false,
            email_addresses: Vec::new(),
            calendar_url: String::new(),
            calendar_name: String::new(),
            task_list_url: String::new(),
            sync_tasks_bidirectional: false,
            alarms_enabled: true,
        }
    }
}

impl fmt::Debug for SaveCalDavAccountArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaveCalDavAccountArgs")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("enabled", &self.enabled)
            .field("server_url", &self.server_url)
            .field("username", &self.username)
            .field(
                "has_password_input",
                &self.password.as_deref().is_some_and(|p| !p.is_empty()),
            )
            .field("clear_password", &self.clear_password)
            .field("email_addresses", &self.email_addresses)
            .field("calendar_url", &self.calendar_url)
            .field("calendar_name", &self.calendar_name)
            .field("task_list_url", &self.task_list_url)
            .field("sync_tasks_bidirectional", &self.sync_tasks_bidirectional)
            .field("alarms_enabled", &self.alarms_enabled)
            .finish()
    }
}

/// Redacted CalDAV / ICS configuration returned to the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavConfigDto {
    pub enabled: bool,
    pub server_url: String,
    pub username: String,
    pub has_password: bool,
    pub email_addresses: Vec<String>,
    pub calendar_url: String,
    pub task_list_url: String,
    pub ics_feed_urls: Vec<String>,
    pub sync_tasks_bidirectional: bool,
    pub alarms_enabled: bool,
    pub extra_accounts: Vec<CalDavAccountDto>,
    pub last_synced_at: String,
}

impl From<&PersistedCalDavConfig> for CalDavConfigDto {
    fn from(cfg: &PersistedCalDavConfig) -> Self {
        Self {
            enabled: cfg.enabled,
            server_url: cfg.server_url.clone(),
            username: cfg.username.clone(),
            has_password: !cfg.password.is_empty(),
            email_addresses: cfg.email_addresses.clone(),
            calendar_url: cfg.calendar_url.clone(),
            task_list_url: cfg.task_list_url.clone(),
            ics_feed_urls: cfg.ics_feed_urls.clone(),
            sync_tasks_bidirectional: cfg.sync_tasks_bidirectional,
            alarms_enabled: cfg.alarms_enabled,
            extra_accounts: cfg
                .extra_accounts
                .iter()
                .map(CalDavAccountDto::from)
                .collect(),
            last_synced_at: cfg.last_synced_at.clone(),
        }
    }
}

/// Payload accepted by `caldav_save_config` and optional draft override for
/// `caldav_test_connection`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCalDavConfigArgs {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    #[serde(default)]
    pub email_addresses: Option<Vec<String>>,
    #[serde(default)]
    pub calendar_url: String,
    #[serde(default)]
    pub task_list_url: String,
    #[serde(default)]
    pub ics_feed_urls: Vec<String>,
    #[serde(default)]
    pub sync_tasks_bidirectional: bool,
    #[serde(default)]
    pub alarms_enabled: Option<bool>,
    #[serde(default)]
    pub extra_accounts: Option<Vec<SaveCalDavAccountArgs>>,
    /// Optional saved extra-account id used by `caldav_test_connection` to reuse its stored
    /// password when testing a specific account.
    #[serde(default)]
    pub account_id: Option<String>,
}

impl fmt::Debug for SaveCalDavConfigArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaveCalDavConfigArgs")
            .field("enabled", &self.enabled)
            .field("server_url", &self.server_url)
            .field("username", &self.username)
            .field(
                "has_password_input",
                &self.password.as_deref().is_some_and(|p| !p.is_empty()),
            )
            .field("clear_password", &self.clear_password)
            .field("email_addresses", &self.email_addresses)
            .field("calendar_url", &self.calendar_url)
            .field("task_list_url", &self.task_list_url)
            .field("ics_feed_urls", &self.ics_feed_urls)
            .field("sync_tasks_bidirectional", &self.sync_tasks_bidirectional)
            .field("alarms_enabled", &self.alarms_enabled)
            .field("extra_accounts", &self.extra_accounts)
            .field("account_id", &self.account_id)
            .finish()
    }
}

/// One discovered remote CalDAV calendar or task list collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavDiscoveredCalendarDto {
    pub url: String,
    pub display_name: String,
    pub supports_events: bool,
    pub supports_tasks: bool,
}

/// Result of `caldav_test_connection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavTestResultDto {
    pub ok: bool,
    pub message: String,
    pub calendars: Vec<CalDavDiscoveredCalendarDto>,
}

/// Result of `caldav_sync_now`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavSyncResultDto {
    pub ok: bool,
    pub events_synced: u32,
    pub tasks_pulled: u32,
    pub tasks_pushed: u32,
    /// Whether tasks were part of this run (bidirectional task sync on): `tasks_pulled` and
    /// `tasks_pushed` are then real counts, even when both are 0.
    pub tasks_synced: bool,
    /// How many sources failed when the run ended without a connection error (`message` is then an
    /// English fallback; the interface words it from this count in its own language). 0 when the
    /// run succeeded or when `message` is the error text of the connection itself.
    pub failed_sources: u32,
    pub message: String,
}

/// One participant (organizer or attendee) attached to a CalDAV/ICS event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarParticipantDto {
    pub address: String,
    pub name: String,
    pub status: String,
    pub role: String,
}

/// Summary of one configured calendar or ICS subscription returned alongside `caldav_list_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavCalendarSummaryDto {
    pub id: String,
    pub name: String,
    pub account_id: String,
    pub account_label: String,
    pub read_only: bool,
    pub show_events: bool,
    pub alarms: bool,
    pub color: String,
}

/// Expanded external calendar occurrence returned by `caldav_list_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalCalendarEventDto {
    pub id: String,
    pub title: String,
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_time: Option<String>,
    pub all_day: bool,
    pub calendar_name: String,
    pub location: String,
    pub description: String,
    #[serde(default)]
    pub calendar_id: String,
    #[serde(default)]
    pub uid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub recurring: bool,
    #[serde(default)]
    pub recurrence_rule: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_minutes: Option<i32>,
    #[serde(default)]
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organizer: Option<CalendarParticipantDto>,
    #[serde(default)]
    pub attendees: Vec<CalendarParticipantDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub my_status: Option<String>,
    #[serde(default)]
    pub is_organizer: bool,
}

/// Result of `caldav_list_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavEventListDto {
    pub events: Vec<ExternalCalendarEventDto>,
    #[serde(default)]
    pub calendars: Vec<CalDavCalendarSummaryDto>,
}

/// Payload accepted by `caldav_create_event`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavCreateEventArgs {
    pub calendar_id: String,
    pub title: String,
    pub date: String,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub start_time: Option<String>,
    #[serde(default)]
    pub end_time: Option<String>,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub recurrence_rule: String,
    /// Lead-time in minutes before the event start (`-1` or `None` = no VALARM).
    #[serde(default)]
    pub reminder_minutes: Option<i32>,
    #[serde(default)]
    pub invitees: Vec<String>,
}

/// Payload accepted by `caldav_update_event`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavUpdateEventArgs {
    pub calendar_id: String,
    pub uid: String,
    /// When set, edits only this recurring occurrence (`RECURRENCE-ID` override).
    #[serde(default)]
    pub instance: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default)]
    pub all_day: Option<bool>,
    #[serde(default)]
    pub start_time: Option<String>,
    #[serde(default)]
    pub end_time: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub recurrence_rule: Option<String>,
    #[serde(default)]
    pub reminder_minutes: Option<i32>,
    #[serde(default)]
    pub invitees: Option<Vec<String>>,
}

/// Payload accepted by `caldav_delete_event`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavDeleteEventArgs {
    pub calendar_id: String,
    pub uid: String,
    /// When set, excludes only this occurrence (`EXDATE`) instead of deleting the entire series.
    #[serde(default)]
    pub instance: Option<String>,
}

/// Payload accepted by `caldav_rsvp_event`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavRsvpEventArgs {
    pub calendar_id: String,
    pub uid: String,
    #[serde(default)]
    pub instance: Option<String>,
    /// One of `"accepted"`, `"tentative"`, or `"declined"`.
    pub status: String,
}

/// Result returned by `caldav_create_event`, `caldav_update_event`, `caldav_delete_event`, and
/// `caldav_rsvp_event`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalDavEventMutationResultDto {
    pub ok: bool,
    pub synced: bool,
    pub uid: String,
    pub calendar_id: String,
    pub message: String,
}

/// Redacted Syncthing configuration returned to the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncthingConfigDto {
    pub api_url: String,
    pub folder_id: String,
    pub has_api_key: bool,
    pub has_stignore: bool,
}

impl SyncthingConfigDto {
    pub fn from_config(cfg: &PersistedSyncthingConfig, has_stignore: bool) -> Self {
        Self {
            api_url: cfg.api_url.clone(),
            folder_id: cfg.folder_id.clone(),
            has_api_key: !cfg.api_key.is_empty(),
            has_stignore,
        }
    }
}

/// Payload accepted by `syncthing_save_config` and optional draft override for `syncthing_status`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSyncthingConfigArgs {
    #[serde(default)]
    pub api_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    #[serde(default)]
    pub folder_id: String,
}

impl fmt::Debug for SaveSyncthingConfigArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaveSyncthingConfigArgs")
            .field("api_url", &self.api_url)
            .field(
                "has_api_key_input",
                &self
                    .api_key
                    .as_deref()
                    .is_some_and(|key| !key.trim().is_empty()),
            )
            .field("clear_api_key", &self.clear_api_key)
            .field("folder_id", &self.folder_id)
            .finish()
    }
}

/// Live Syncthing daemon and folder status returned by `syncthing_status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncthingStatusDto {
    pub ok: bool,
    pub state: String,
    pub folder_id: String,
    pub folder_label: String,
    pub completion_percent: f64,
    pub need_files: u64,
    pub global_files: u64,
    pub need_bytes: u64,
    pub global_bytes: u64,
    pub connected_devices: u32,
    pub errors: u32,
    pub message: String,
}

/// Result of `syncthing_write_stignore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncthingStignoreResultDto {
    pub written: bool,
    pub path: String,
    pub already_existed: bool,
}

// ---------------------------------------------------------------------------
// Config merging & validation
// ---------------------------------------------------------------------------

/// Default GitHub REST API base URL used when `PersistedGitHubConfig::api_base_url` is blank.
const DEFAULT_GITHUB_API_URL: &str = "https://api.github.com";

/// Returns the normalized ASCII origin (`scheme://host[:port]`) of an `http://` or `https://`
/// URL, or `None` for empty, malformed, schemeless, or non-HTTP(S) addresses.
pub(crate) fn http_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if parsed.host_str().is_none_or(str::is_empty) || !parsed.origin().is_tuple() {
        return None;
    }
    Some(parsed.origin().ascii_serialization())
}

/// Returns the `(host_kind, normalized_origin)` secret binding for a Git host configuration, or
/// `None` when `api_base_url` is malformed or uses a non-HTTP(S) scheme.
fn git_token_destination(
    host_kind: GitHostKind,
    api_base_url: &str,
) -> Option<(GitHostKind, String)> {
    let trimmed = api_base_url.trim();
    let effective = if trimmed.is_empty() {
        match host_kind {
            GitHostKind::Github => DEFAULT_GITHUB_API_URL,
            GitHostKind::Gitlab | GitHostKind::Forgejo => host_kind.default_server_url(),
        }
    } else {
        trimmed
    };
    http_origin(effective).map(|origin| (host_kind, origin))
}

/// Returns the normalized HTTP(S) origin a CalDAV account password is bound to: `server_url`,
/// falling back to `calendar_url` or `task_list_url` only when `server_url` is blank (matching
/// `push_account_collections` and `browserParity.ts`).
fn caldav_account_destination(
    server_url: &str,
    calendar_url: &str,
    task_list_url: &str,
) -> Option<String> {
    let target = [server_url, calendar_url, task_list_url]
        .into_iter()
        .map(str::trim)
        .find(|s| !s.is_empty())?;
    http_origin(target)
}

/// Resolves a CalDAV account password, carrying over `stored_password` only when both the stored
/// and target destinations resolve to the same valid HTTP(S) origin.
fn resolve_caldav_password(
    stored_destination: Option<String>,
    target_destination: Option<String>,
    stored_password: &str,
    input_password: Option<String>,
    clear_password: bool,
) -> String {
    if clear_password {
        return String::new();
    }
    if let Some(pwd) = input_password
        && !pwd.is_empty()
    {
        return pwd;
    }
    if stored_destination.is_some() && stored_destination == target_destination {
        stored_password.to_owned()
    } else {
        String::new()
    }
}

/// Merges a UI update into `existing`, preserving the stored GitHub/GitLab/Forgejo token only
/// when `args` targets the same `(host_kind, origin)` and no replacement or `clear_token` is set.
pub fn merge_github_config(
    existing: &PersistedGitHubConfig,
    args: SaveGitHubConfigArgs,
) -> PersistedGitHubConfig {
    let same_destination = matches!(
        (
            git_token_destination(existing.host_kind, &existing.api_base_url),
            git_token_destination(args.host_kind, &args.api_base_url),
        ),
        (Some(prev), Some(next)) if prev == next
    );
    let token = if args.clear_token {
        String::new()
    } else {
        match args.token {
            Some(tok) if !tok.trim().is_empty() => tok.trim().to_owned(),
            _ if same_destination => existing.token.clone(),
            _ => String::new(),
        }
    };
    let mut merged = PersistedGitHubConfig {
        host_kind: args.host_kind,
        api_base_url: args.api_base_url,
        owner: args.owner,
        repo: args.repo,
        branch: args.branch,
        subdir: args.subdir,
        token,
        auto_pull_on_open: args.auto_pull_on_open,
        commit_author_name: args.commit_author_name,
        commit_author_email: args.commit_author_email,
        last_synced_at: existing.last_synced_at.clone(),
        last_commit_sha: existing.last_commit_sha.clone(),
    };
    merged.normalize();
    merged
}

/// Merges a UI update into `existing`, preserving stored CalDAV passwords (primary and each extra
/// account by `id`) only when the destination origin stays the same and `clear_password` is not
/// set.
pub fn merge_caldav_config(
    existing: &PersistedCalDavConfig,
    args: SaveCalDavConfigArgs,
) -> PersistedCalDavConfig {
    let password = resolve_caldav_password(
        caldav_account_destination(
            &existing.server_url,
            &existing.calendar_url,
            &existing.task_list_url,
        ),
        caldav_account_destination(&args.server_url, &args.calendar_url, &args.task_list_url),
        &existing.password,
        args.password,
        args.clear_password,
    );
    let extra_accounts = match args.extra_accounts {
        Some(list) => list
            .into_iter()
            .map(|acct| {
                let acct_id = acct.id.trim();
                let prev = existing
                    .extra_accounts
                    .iter()
                    .find(|e| !acct_id.is_empty() && e.id.trim() == acct_id);
                let acct_password = resolve_caldav_password(
                    prev.and_then(|p| {
                        caldav_account_destination(&p.server_url, &p.calendar_url, &p.task_list_url)
                    }),
                    caldav_account_destination(
                        &acct.server_url,
                        &acct.calendar_url,
                        &acct.task_list_url,
                    ),
                    prev.map_or("", |p| p.password.as_str()),
                    acct.password,
                    acct.clear_password,
                );
                PersistedCalDavAccount {
                    id: acct.id,
                    label: acct.label,
                    enabled: acct.enabled,
                    server_url: acct.server_url,
                    username: acct.username,
                    password: acct_password,
                    email_addresses: acct.email_addresses,
                    calendar_url: acct.calendar_url,
                    calendar_name: acct.calendar_name,
                    task_list_url: acct.task_list_url,
                    sync_tasks_bidirectional: acct.sync_tasks_bidirectional,
                    alarms_enabled: acct.alarms_enabled,
                }
            })
            .collect(),
        None => existing.extra_accounts.clone(),
    };
    let mut merged = PersistedCalDavConfig {
        enabled: args.enabled,
        server_url: args.server_url,
        username: args.username,
        password,
        email_addresses: args
            .email_addresses
            .unwrap_or_else(|| existing.email_addresses.clone()),
        calendar_url: args.calendar_url,
        task_list_url: args.task_list_url,
        ics_feed_urls: args.ics_feed_urls,
        sync_tasks_bidirectional: args.sync_tasks_bidirectional,
        alarms_enabled: args.alarms_enabled.unwrap_or(existing.alarms_enabled),
        extra_accounts,
        last_synced_at: existing.last_synced_at.clone(),
    };
    merged.normalize();
    merged
}

/// Returns the normalized HTTP(S) origin a Syncthing REST API key is bound to (resolving a blank
/// `api_url` to [`syncthing_default_url`]), or `None` when `api_url` is malformed, schemeless, or
/// uses a non-HTTP(S) scheme.
fn syncthing_api_destination(api_url: &str) -> Option<String> {
    let trimmed = api_url.trim();
    if trimmed.is_empty() {
        let default_url = syncthing_default_url();
        http_origin(&default_url)
    } else {
        http_origin(trimmed)
    }
}

/// Merges a UI update into `existing`, preserving the stored Syncthing API key only when `args`
/// targets the same HTTP(S) origin (resolving a blank `api_url` to [`syncthing_default_url`]) and
/// no replacement or `clear_api_key` is set.
pub fn merge_syncthing_config(
    existing: &PersistedSyncthingConfig,
    args: SaveSyncthingConfigArgs,
) -> PersistedSyncthingConfig {
    let same_destination = matches!(
        (
            syncthing_api_destination(&existing.api_url),
            syncthing_api_destination(&args.api_url),
        ),
        (Some(prev), Some(next)) if prev == next
    );
    let api_key = if args.clear_api_key {
        String::new()
    } else {
        match args.api_key {
            Some(key) if !key.trim().is_empty() => key.trim().to_owned(),
            _ if same_destination => existing.api_key.clone(),
            _ => String::new(),
        }
    };
    let mut merged = PersistedSyncthingConfig {
        api_url: args.api_url,
        api_key,
        folder_id: args.folder_id,
    };
    merged.normalize();
    merged
}

/// Validates an HTTP/HTTPS URL and returns a cleaned string (rejecting `file://`, `ftp://`,
/// `javascript:`, etc.).
pub fn validate_http_url(raw: &str, label: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} is required"));
    }
    let lowered = trimmed.to_ascii_lowercase();
    if !trimmed.contains("://")
        && (lowered.starts_with("file:")
            || lowered.starts_with("ftp:")
            || lowered.starts_with("javascript:")
            || lowered.starts_with("data:"))
    {
        return Err(format!(
            "{label}: only https:// and http:// URLs are allowed"
        ));
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{}", trimmed.trim_start_matches('/'))
    };
    let parsed = reqwest::Url::parse(&with_scheme).map_err(|e| format!("Invalid {label} ({e})"))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(format!(
            "Unsupported URL scheme '{}': only https:// and http:// are allowed",
            parsed.scheme()
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(format!("{label} must include a host name"));
    }
    Ok(with_scheme.trim_end_matches('/').to_owned())
}

/// Converts [`GitHostKind`] to [`brulion_github::hostaddress::HostKind`].
pub const fn to_brulion_host_kind(kind: GitHostKind) -> HostKind {
    match kind {
        GitHostKind::Github => HostKind::GitHub,
        GitHostKind::Gitlab => HostKind::GitLab,
        GitHostKind::Forgejo => HostKind::Forgejo,
    }
}

/// Resolves the normalized base server [`QUrl`] for GitHub, GitLab, or Forgejo/Codeberg.
///
/// Strips trailing `/api/v4` (GitLab) or `/api/v1` (Forgejo) when entered by the user because
/// [`brulion_github::RestHost`] appends the API prefix automatically.
pub fn resolve_git_server_url(cfg: &PersistedGitHubConfig) -> Result<QUrl, String> {
    if cfg.host_kind == GitHostKind::Github {
        if !cfg.api_base_url.trim().is_empty() {
            validate_http_url(&cfg.api_base_url, "API base URL")?;
        }
        return Ok(QUrl::new("https://github.com"));
    }

    let raw = if cfg.api_base_url.trim().is_empty() {
        cfg.host_kind.default_server_url().to_owned()
    } else {
        validate_http_url(&cfg.api_base_url, "API base URL")?
    };

    let stripped = match cfg.host_kind {
        GitHostKind::Gitlab => raw
            .strip_suffix("/api/v4")
            .unwrap_or(&raw)
            .trim_end_matches('/'),
        GitHostKind::Forgejo => raw
            .strip_suffix("/api/v1")
            .unwrap_or(&raw)
            .trim_end_matches('/'),
        GitHostKind::Github => raw.as_str(),
    };
    let parsed = QUrl::parse(stripped, ParsingMode::Tolerant);
    if !parsed.is_valid() || parsed.host().is_empty() {
        return Err("API base URL is invalid".to_owned());
    }
    Ok(parsed)
}

/// Validates a Git repository sync configuration before saving or connecting.
pub fn validate_github_config(
    cfg: &PersistedGitHubConfig,
    require_repo: bool,
) -> Result<(), String> {
    if !cfg.api_base_url.trim().is_empty() || cfg.host_kind != GitHostKind::Github {
        resolve_git_server_url(cfg)?;
    }

    let owner = cfg.owner.trim();
    let repo = cfg.repo.trim();
    if require_repo || !owner.is_empty() || !repo.is_empty() {
        if owner.is_empty() {
            return Err("Repository owner / namespace is required".to_owned());
        }
        if repo.is_empty() {
            return Err("Repository name is required".to_owned());
        }
        match cfg.host_kind {
            GitHostKind::Github => {
                if !is_valid_owner(owner) {
                    return Err("Invalid GitHub owner name".to_owned());
                }
                if !is_valid_repo_name(repo) {
                    return Err("Invalid GitHub repository name".to_owned());
                }
            }
            GitHostKind::Gitlab => {
                if owner
                    .split('/')
                    .any(|seg| seg.is_empty() || seg == "." || seg == ".." || seg.contains('\\'))
                {
                    return Err("Invalid GitLab group/owner path".to_owned());
                }
                if repo.contains('/') || repo.contains('\\') || repo == "." || repo == ".." {
                    return Err("Invalid GitLab repository name".to_owned());
                }
            }
            GitHostKind::Forgejo => {
                if owner.contains('/') || owner.contains('\\') || owner == "." || owner == ".." {
                    return Err("Invalid Forgejo/Codeberg owner name".to_owned());
                }
                if repo.contains('/') || repo.contains('\\') || repo == "." || repo == ".." {
                    return Err("Invalid Forgejo/Codeberg repository name".to_owned());
                }
            }
        }
    }

    if !cfg.branch.trim().is_empty() && !is_valid_branch_name(cfg.branch.trim()) {
        return Err(format!("Invalid Git branch name '{}'", cfg.branch.trim()));
    }

    if !cfg.subdir.trim().is_empty() && normalize_folder(&cfg.subdir).is_none() {
        return Err("Repository subfolder must not contain '.', '..', or backslashes".to_owned());
    }

    Ok(())
}

/// Validates a CalDAV / ICS configuration before saving.
pub fn validate_caldav_config(cfg: &PersistedCalDavConfig) -> Result<(), String> {
    if !cfg.server_url.trim().is_empty() {
        validate_http_url(&cfg.server_url, "CalDAV server URL")?;
    }
    if !cfg.calendar_url.trim().is_empty() {
        validate_http_url(&cfg.calendar_url, "Calendar URL")?;
    }
    if !cfg.task_list_url.trim().is_empty() {
        validate_http_url(&cfg.task_list_url, "Task list URL")?;
    }
    for acct in &cfg.extra_accounts {
        if !acct.server_url.trim().is_empty() {
            validate_http_url(&acct.server_url, "CalDAV account server URL")?;
        }
        if !acct.calendar_url.trim().is_empty() {
            validate_http_url(&acct.calendar_url, "CalDAV account calendar URL")?;
        }
        if !acct.task_list_url.trim().is_empty() {
            validate_http_url(&acct.task_list_url, "CalDAV account task list URL")?;
        }
    }
    for raw in &cfg.ics_feed_urls {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        feed_url(trimmed).map_err(|e| format!("Invalid ICS feed URL '{trimmed}': {e}"))?;
    }
    Ok(())
}

/// Validates a Syncthing configuration before saving or polling.
pub fn validate_syncthing_config(cfg: &PersistedSyncthingConfig) -> Result<String, String> {
    let raw = if cfg.api_url.trim().is_empty() {
        syncthing_default_url()
    } else {
        cfg.api_url.trim().to_owned()
    };
    validate_http_url(&raw, "Syncthing API URL")
}

// ---------------------------------------------------------------------------
// Single-threaded Reqwest adapters for `brulion_host::Http` and `HttpTransport`
// ---------------------------------------------------------------------------

/// Bridges [`brulion_host::Http`] (used by [`brulion_github`]) onto `reqwest::Client` through the
/// active blocking thread's [`SyncEventLoop`].
///
/// Every callback is delivered on the event loop after `send` returns, preserving `Http::send`'s
/// non-reentrant contract and supporting cooperative `cancel(id)`.
pub(crate) struct ReqwestHostHttp {
    client: reqwest::Client,
    handle: Rc<tauri::async_runtime::RuntimeHandle>,
    post: Post,
    next_id: Cell<u64>,
    pending: Rc<RefCell<HashMap<u64, HttpCallback>>>,
}

impl ReqwestHostHttp {
    pub(crate) fn new(
        client: reqwest::Client,
        handle: Rc<tauri::async_runtime::RuntimeHandle>,
        post: Post,
    ) -> Self {
        Self {
            client,
            handle,
            post,
            next_id: Cell::new(1),
            pending: Rc::new(RefCell::new(HashMap::new())),
        }
    }
}

fn execute_host_http(
    client: &reqwest::Client,
    handle: &tauri::async_runtime::RuntimeHandle,
    request: HttpRequest,
) -> HttpResult {
    let headers: Vec<(String, String)> = request
        .headers
        .into_iter()
        .map(|h| (h.name, h.value))
        .collect();
    let timeout_ms = i32::try_from(request.timeout_ms).unwrap_or(60_000);
    let resp = handle.block_on(execute_http_request(
        client.clone(),
        request.method,
        request.url,
        headers,
        request.body,
        timeout_ms,
        MAX_HOST_HTTP_BYTES,
    ));
    if resp.timed_out {
        return Err(HttpError::Timeout);
    }
    if resp.too_large {
        return Err(HttpError::Network("Response body too large".to_owned()));
    }
    if resp.status == 0 {
        let msg = if resp.network_error.is_empty() {
            "Network request failed".to_owned()
        } else {
            resp.network_error
        };
        return Err(HttpError::Network(msg));
    }
    let status = u16::try_from(resp.status).unwrap_or(0);
    let out_headers = resp
        .headers
        .into_iter()
        .map(|(name, value)| HostHeader::new(name, value))
        .collect();
    Ok(HttpResponse {
        status,
        headers: out_headers,
        body: resp.body,
    })
}

impl Http for ReqwestHostHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1));
        self.pending.borrow_mut().insert(id, done);
        let pending = Rc::clone(&self.pending);
        let client = self.client.clone();
        let handle = Rc::clone(&self.handle);
        (self.post)(Box::new(move || {
            let Some(callback) = pending.borrow_mut().remove(&id) else {
                return;
            };
            let result = execute_host_http(&client, &handle, request);
            callback(result);
        }));
        RequestId(id)
    }

    fn cancel(&self, id: RequestId) {
        if let Some(callback) = self.pending.borrow_mut().remove(&id.0) {
            (self.post)(Box::new(move || callback(Err(HttpError::Cancelled))));
        }
    }
}

/// Optional observer called with `(request_url, response)` when [`QueuedReqwestHttpTransport`]
/// completes a request (used to read extra JSON fields such as `needFiles` / `globalFiles` from
/// Syncthing's `/rest/db/status` without issuing a second request).
pub(crate) type TransportObserver = Rc<dyn Fn(&str, &TransportResponse)>;

/// Single-threaded [`HttpTransport`] adapter backed by `reqwest::Client` that dispatches every
/// request via [`Post`] so callbacks never re-enter caller `RefCell` borrows.
pub(crate) struct QueuedReqwestHttpTransport {
    client: reqwest::Client,
    handle: Rc<tauri::async_runtime::RuntimeHandle>,
    post: Post,
    observer: Option<TransportObserver>,
}

impl QueuedReqwestHttpTransport {
    pub(crate) fn new(
        client: reqwest::Client,
        handle: Rc<tauri::async_runtime::RuntimeHandle>,
        post: Post,
        observer: Option<TransportObserver>,
    ) -> Self {
        Self {
            client,
            handle,
            post,
            observer,
        }
    }
}

impl HttpTransport for QueuedReqwestHttpTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let client = self.client.clone();
        let handle = Rc::clone(&self.handle);
        let observer = self.observer.clone();
        (self.post)(Box::new(move || {
            if request.abort.as_ref().is_some_and(|a| a.aborted()) {
                done(TransportResponse {
                    network_error: "Stopped".to_owned(),
                    ..TransportResponse::default()
                });
                return;
            }
            let url_for_observer = request.url.clone();
            let response = handle.block_on(execute_http_request(
                client,
                request.method,
                request.url,
                request.headers,
                request.body,
                request.timeout_ms,
                request.max_body_bytes,
            ));
            if let Some(obs) = observer {
                obs(&url_for_observer, &response);
            }
            done(response);
        }));
    }
}

/// Helper wrapper allowing unit tests to inspect responses from any [`HttpTransport`].
#[cfg(test)]
struct ObservingTransport {
    inner: Rc<dyn HttpTransport>,
    observer: TransportObserver,
}

#[cfg(test)]
impl HttpTransport for ObservingTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let url = request.url.clone();
        let obs = Rc::clone(&self.observer);
        self.inner.send(
            request,
            Box::new(move |response| {
                obs(&url, &response);
                done(response);
            }),
        );
    }
}

// ---------------------------------------------------------------------------
// 1. GitHub / GitLab / Forgejo (Codeberg) Repository Sync
// ---------------------------------------------------------------------------

/// Builds a [`RepoHost`] client (`GitHubClient`, `GitLabClient`, or `ForgejoClient`) for `cfg`.
pub fn build_git_host_client(
    cfg: &PersistedGitHubConfig,
    http: Rc<dyn Http>,
    post: Post,
) -> Result<Rc<dyn RepoHost>, String> {
    let server = resolve_git_server_url(cfg)?;
    let host = make_host(to_brulion_host_kind(cfg.host_kind), http, post, &server);
    if !cfg.token.trim().is_empty() {
        host.set_token(cfg.token.trim());
    }
    Ok(host)
}

fn format_github_error(err: &GitHubError) -> String {
    match err.code {
        GitHubErrorCode::Auth => {
            "Authentication failed (401): check your personal access token".to_owned()
        }
        GitHubErrorCode::Forbidden => {
            "Access denied (403): token lacks repository permissions".to_owned()
        }
        GitHubErrorCode::RateLimited => {
            "API rate limit exceeded — please wait and try again".to_owned()
        }
        GitHubErrorCode::NotFound => {
            "Repository or branch not found (404): verify owner, repository, branch, and token access"
                .to_owned()
        }
        GitHubErrorCode::EmptyRepository => {
            "Repository is empty (no commits yet)".to_owned()
        }
        GitHubErrorCode::Timeout => "Connection timed out".to_owned(),
        GitHubErrorCode::Network => {
            if err.message.is_empty() {
                "Network error: unable to reach Git host".to_owned()
            } else {
                format!("Network error: {}", err.message)
            }
        }
        _ => {
            if err.message.is_empty() {
                format!("Git host error (HTTP {})", err.status)
            } else {
                err.message.clone()
            }
        }
    }
}

fn format_github_refusal(refused: &str) -> String {
    match refused {
        "no-token" => "A personal access token is required to commit or push changes".to_owned(),
        "read-only" => "This token does not have push permission on the repository".to_owned(),
        "conflicts" => "Resolve pending sync conflicts before pushing changes".to_owned(),
        "pull-incomplete" => {
            "Pull did not complete cleanly; push was skipped to protect remote history".to_owned()
        }
        "local-empty" => {
            "Safety guard stopped push because all tracked notes disappeared locally".to_owned()
        }
        "remote-empty" => {
            "Safety guard stopped pull because the remote branch folder appears empty".to_owned()
        }
        "busy" => "Another Git repository sync operation is already running".to_owned(),
        "not-linked" => "Repository link is incomplete".to_owned(),
        "vault-unavailable" => "Active vault folder is unavailable".to_owned(),
        other => format!("Repository sync refused: {other}"),
    }
}

/// Tests connectivity, repository visibility, and branch head reachability synchronously on a
/// blocking thread.
pub fn test_github_connection_blocking(cfg: &PersistedGitHubConfig) -> GitHubTestResultDto {
    if let Err(message) = validate_github_config(cfg, true) {
        return GitHubTestResultDto {
            ok: false,
            message,
            default_branch: String::new(),
            head_sha: String::new(),
        };
    }

    let client = match build_http_client() {
        Ok(c) => c,
        Err(message) => {
            return GitHubTestResultDto {
                ok: false,
                message,
                default_branch: String::new(),
                head_sha: String::new(),
            };
        }
    };
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(ReqwestHostHttp::new(client, handle, lp.post()));
    let host = match build_git_host_client(cfg, http, lp.post()) {
        Ok(h) => h,
        Err(message) => {
            return GitHubTestResultDto {
                ok: false,
                message,
                default_branch: String::new(),
                head_sha: String::new(),
            };
        }
    };

    let repo_id = RepoId::new(cfg.owner.trim(), cfg.repo.trim());

    let repo_slot: Rc<RefCell<Option<(GitHubError, Repository)>>> = Rc::new(RefCell::new(None));
    let repo_sink = Rc::clone(&repo_slot);
    host.repository(
        &repo_id,
        Box::new(move |err, repo| {
            *repo_sink.borrow_mut() = Some((err, repo));
        }),
    );
    lp.run_until(|| repo_slot.borrow().is_some());

    let Some((repo_err, repo_info)) = repo_slot.borrow_mut().take() else {
        return GitHubTestResultDto {
            ok: false,
            message: "Repository check did not complete".to_owned(),
            default_branch: String::new(),
            head_sha: String::new(),
        };
    };
    if repo_err.is_error() {
        return GitHubTestResultDto {
            ok: false,
            message: format_github_error(&repo_err),
            default_branch: String::new(),
            head_sha: String::new(),
        };
    }

    let default_branch = if repo_info.default_branch.is_empty() {
        "main".to_owned()
    } else {
        repo_info.default_branch.clone()
    };
    let target_branch = if cfg.branch.trim().is_empty() {
        default_branch.clone()
    } else {
        cfg.branch.trim().to_owned()
    };

    if repo_info.empty {
        return GitHubTestResultDto {
            ok: true,
            message: format!(
                "Connected to {} (empty repository — first push will initialize branch '{target_branch}')",
                repo_id.full_name()
            ),
            default_branch,
            head_sha: String::new(),
        };
    }

    let branch_slot: Rc<RefCell<Option<(GitHubError, BranchHead)>>> = Rc::new(RefCell::new(None));
    let branch_sink = Rc::clone(&branch_slot);
    host.branch(
        &repo_id,
        &target_branch,
        "",
        Box::new(move |err, head, _| {
            *branch_sink.borrow_mut() = Some((err, head));
        }),
    );
    lp.run_until(|| branch_slot.borrow().is_some());

    let Some((branch_err, head)) = branch_slot.borrow_mut().take() else {
        return GitHubTestResultDto {
            ok: false,
            message: "Branch check did not complete".to_owned(),
            default_branch,
            head_sha: String::new(),
        };
    };

    if branch_err.code == GitHubErrorCode::EmptyRepository {
        return GitHubTestResultDto {
            ok: true,
            message: format!(
                "Connected to {} (empty repository — first push will initialize branch '{target_branch}')",
                repo_id.full_name()
            ),
            default_branch,
            head_sha: String::new(),
        };
    }

    if branch_err.is_error() {
        return GitHubTestResultDto {
            ok: false,
            message: format!(
                "Repository {} is reachable, but branch '{target_branch}' failed: {}",
                repo_id.full_name(),
                format_github_error(&branch_err)
            ),
            default_branch,
            head_sha: String::new(),
        };
    }

    let short_sha: String = head.commit.chars().take(8).collect();
    let access_note = if repo_info.permissions_known {
        if repo_info.can_push {
            "read/write"
        } else {
            "read-only"
        }
    } else if cfg.token.trim().is_empty() {
        "public read-only"
    } else {
        "authenticated"
    };

    GitHubTestResultDto {
        ok: true,
        message: format!(
            "Connected to {} ({target_branch} @ {short_sha}, {access_note})",
            repo_id.full_name()
        ),
        default_branch,
        head_sha: head.commit,
    }
}

/// Runs a real `brulion-github` pull, push, or bidirectional sync against `vault_root`.
///
/// `device_state_dir` should be the active notebook's device state folder
/// (`AppBackend::device_state_dir`) when syncing an open vault so replaced or merged files are
/// recorded in its version history with reason `"sync"`; pass `None` when cloning into a fresh
/// destination folder.
///
/// Returns `(result, vault_changed)`.
pub fn run_github_sync_blocking(
    vault_root: &str,
    cfg: &PersistedGitHubConfig,
    state_dir: Option<&Path>,
    device_state_dir: Option<&str>,
    mode: GitHubSyncMode,
    commit_message: Option<&str>,
) -> Result<(GitHubSyncResultDto, bool), String> {
    validate_github_config(cfg, true)?;

    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let folder = normalize_folder(&cfg.subdir).ok_or_else(|| {
        "Repository subfolder must not contain '.', '..', or backslashes".to_owned()
    })?;
    let branch = if cfg.branch.trim().is_empty() {
        "main".to_owned()
    } else {
        cfg.branch.trim().to_owned()
    };

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let device_state = device_state_dir.unwrap_or("");
    let mut vault = Vault::new(&vault_root_norm, device_state, Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for repository sync: {e}"))?;
    let vault_id = vault.id().to_owned();
    let vault = Rc::new(RefCell::new(vault));

    let store_path = state_dir
        .map(|dir| {
            dir.join("github")
                .join(&vault_id)
                .join("store.json")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let store = Rc::new(RefCell::new(LocalStore::new(fs, &store_path)));

    let http_client = build_http_client()?;
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(ReqwestHostHttp::new(http_client, handle, lp.post()));
    let host = build_git_host_client(cfg, http, lp.post())?;

    let started = Instant::now();
    let post_for_delay = lp.post();
    let post_after: Rc<dyn Fn(u32, Task)> = Rc::new(move |_ms, task| {
        post_for_delay(task);
    });
    let monotonic: Rc<dyn Fn() -> i64> =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let env = RepoSyncEnv {
        post: lp.post(),
        post_after,
        clock: Rc::new(current_sync_time),
        monotonic,
    };

    let repo_sync = RepoSync::new(&vault, &host, &store, env);
    repo_sync.set_link(&RepoLink {
        repo: RepoId::new(cfg.owner.trim(), cfg.repo.trim()),
        branch,
        folder,
    });

    let effective_mode = match mode {
        GitHubSyncMode::Sync if !host.has_token() => GitHubSyncMode::Pull,
        other => other,
    };

    let result = match effective_mode {
        GitHubSyncMode::Pull => {
            let slot: Rc<RefCell<Option<PullReport>>> = Rc::new(RefCell::new(None));
            let sink = Rc::clone(&slot);
            repo_sync.pull(Box::new(move |report| {
                *sink.borrow_mut() = Some(report);
            }));
            lp.run_until(|| slot.borrow().is_some());
            let report = slot
                .borrow_mut()
                .take()
                .ok_or_else(|| "Repository pull did not produce a report".to_owned())?;
            summarize_pull_report(&report, &repo_sync.head_commit())
        }
        GitHubSyncMode::Push | GitHubSyncMode::Sync => {
            let default_msg = "Update from Brulion";
            let msg = commit_message
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .unwrap_or(default_msg);
            let slot: Rc<RefCell<Option<CommitReport>>> = Rc::new(RefCell::new(None));
            let sink = Rc::clone(&slot);
            repo_sync.commit(
                msg,
                &[],
                Box::new(move |report| {
                    *sink.borrow_mut() = Some(report);
                }),
            );
            lp.run_until(|| slot.borrow().is_some());
            let report = slot
                .borrow_mut()
                .take()
                .ok_or_else(|| "Repository commit/sync did not produce a report".to_owned())?;
            summarize_commit_report(&report, &repo_sync.head_commit())
        }
    };

    let mut vault_changed = false;
    for ev in vault.borrow_mut().take_events() {
        if let VaultEvent::Changed { changes, .. } = ev {
            if !changes.is_empty() {
                vault_changed = true;
            }
            repo_sync.on_vault_changed(&changes);
        }
    }
    store.borrow_mut().flush();

    Ok((result, vault_changed))
}

fn summarize_pull_report(report: &PullReport, fallback_head: &str) -> GitHubSyncResultDto {
    let pulled_files = u32::try_from(
        report.downloaded.max(0)
            + report.merged.max(0)
            + report.deleted_local.max(0)
            + report.renamed.max(0),
    )
    .unwrap_or(u32::MAX);
    let head_sha = if report.commit.is_empty() {
        fallback_head.to_owned()
    } else {
        report.commit.clone()
    };
    let conflicts = report.conflicts.clone();

    if report.failed() {
        let message = if report.error.is_error() {
            format_github_error(&report.error)
        } else {
            format_github_refusal(&report.refused)
        };
        return GitHubSyncResultDto {
            ok: false,
            pulled_files,
            pushed_files: 0,
            head_sha,
            conflicts,
            message,
            proposal_url: None,
        };
    }

    if !report.errors.is_empty() {
        return GitHubSyncResultDto {
            ok: false,
            pulled_files,
            pushed_files: 0,
            head_sha,
            conflicts,
            message: format!(
                "Pull finished with {} file error(s): {}",
                report.errors.len(),
                report.errors[0].message
            ),
            proposal_url: None,
        };
    }

    let message = if !conflicts.is_empty() {
        format!(
            "Pulled {pulled_files} file(s) with {} conflict(s)",
            conflicts.len()
        )
    } else if report.up_to_date && pulled_files == 0 {
        "Already up to date".to_owned()
    } else if report.empty_repository {
        "Remote repository is empty".to_owned()
    } else {
        format!("Pulled {pulled_files} file(s)")
    };

    GitHubSyncResultDto {
        ok: true,
        pulled_files,
        pushed_files: 0,
        head_sha,
        conflicts,
        message,
        proposal_url: None,
    }
}

fn summarize_commit_report(report: &CommitReport, fallback_head: &str) -> GitHubSyncResultDto {
    let pulled_files = u32::try_from(
        report.pull.downloaded.max(0)
            + report.pull.merged.max(0)
            + report.pull.deleted_local.max(0)
            + report.pull.renamed.max(0),
    )
    .unwrap_or(u32::MAX);
    let pushed_files = u32::try_from(report.committed.len()).unwrap_or(u32::MAX);
    let head_sha = if !report.commit.is_empty() {
        report.commit.clone()
    } else if !report.pull.commit.is_empty() {
        report.pull.commit.clone()
    } else {
        fallback_head.to_owned()
    };
    let proposal_url = report
        .proposal
        .as_ref()
        .map(|p| p.url.to_encoded())
        .filter(|u| !u.is_empty());

    let mut conflicts = report.pull.conflicts.clone();
    for c in &report.conflicts_pending {
        if !conflicts.contains(c) {
            conflicts.push(c.clone());
        }
    }

    if report.failed() {
        let message = if report.error.is_error() {
            format_github_error(&report.error)
        } else if !report.refused.is_empty() {
            format_github_refusal(&report.refused)
        } else if report.pull.error.is_error() {
            format_github_error(&report.pull.error)
        } else {
            format_github_refusal(&report.pull.refused)
        };
        return GitHubSyncResultDto {
            ok: false,
            pulled_files,
            pushed_files,
            head_sha,
            conflicts,
            message,
            proposal_url,
        };
    }

    let message = if let Some(ref url) = proposal_url {
        format!("Proposal created ({pushed_files} file(s)): {url}")
    } else if report.nothing_to_commit && pulled_files == 0 {
        "Already up to date".to_owned()
    } else if report.nothing_to_commit {
        format!("Pulled {pulled_files} file(s); no local changes to push")
    } else {
        format!("Synced (↓{pulled_files} ↑{pushed_files})")
    };

    GitHubSyncResultDto {
        ok: true,
        pulled_files,
        pushed_files,
        head_sha,
        conflicts,
        message,
        proposal_url,
    }
}

fn build_file_diff_preview(vault: &mut Vault, path: &str, kind: ChangeKind) -> String {
    const MAX_PREVIEW_LINES: usize = 80;
    match kind {
        ChangeKind::Deleted => format!("--- a/{path}\n+++ /dev/null\n@@ deleted file @@"),
        ChangeKind::Added => {
            let text = vault.read_text(path).unwrap_or_default();
            let mut out = format!("--- /dev/null\n+++ b/{path}\n");
            for (idx, line) in text.lines().take(MAX_PREVIEW_LINES).enumerate() {
                if idx > 0 {
                    out.push('\n');
                }
                out.push('+');
                out.push_str(line);
            }
            out
        }
        ChangeKind::Modified => {
            let current = vault.read_text(path).unwrap_or_default();
            let base = vault
                .history()
                .and_then(|h| {
                    let entries = h.list(path);
                    entries.first().and_then(|e| h.read(&e.id))
                })
                .unwrap_or_default();
            let old_lines: Vec<String> = base.lines().map(String::from).collect();
            let new_lines: Vec<String> = current.lines().map(String::from).collect();
            let parts = brulion_sync::diff::diff_comm(
                &old_lines,
                &new_lines,
                brulion_sync::diff::DIFF_BUDGET,
            );
            let mut out = format!("--- a/{path}\n+++ b/{path}");
            let mut emitted = 0usize;
            for part in parts {
                if emitted >= MAX_PREVIEW_LINES {
                    out.push_str("\n...");
                    break;
                }
                if part.common {
                    let ctx_count = part.common_lines.len();
                    if ctx_count > 0 {
                        let first = &part.common_lines[0];
                        out.push_str("\n ");
                        out.push_str(first);
                        emitted += 1;
                    }
                } else {
                    for l in &part.a {
                        if emitted >= MAX_PREVIEW_LINES {
                            break;
                        }
                        out.push_str("\n-");
                        out.push_str(l);
                        emitted += 1;
                    }
                    for l in &part.b {
                        if emitted >= MAX_PREVIEW_LINES {
                            break;
                        }
                        out.push_str("\n+");
                        out.push_str(l);
                        emitted += 1;
                    }
                }
            }
            out
        }
    }
}

/// Inspects local uncommitted changes for a GitHub/GitLab/Forgejo linked vault without making
/// network requests.
pub fn list_github_local_changes_blocking(
    vault_root: &str,
    cfg: &PersistedGitHubConfig,
    state_dir: Option<&Path>,
) -> Result<GitHubLocalChangesDto, String> {
    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let folder = normalize_folder(&cfg.subdir).unwrap_or_default();
    let branch = if cfg.branch.trim().is_empty() {
        "main".to_owned()
    } else {
        cfg.branch.trim().to_owned()
    };

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for local changes: {e}"))?;
    let vault_id = vault.id().to_owned();
    let vault = Rc::new(RefCell::new(vault));

    let store_path = state_dir
        .map(|dir| {
            dir.join("github")
                .join(&vault_id)
                .join("store.json")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let store = Rc::new(RefCell::new(LocalStore::new(fs, &store_path)));

    let http_client = build_http_client()?;
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(ReqwestHostHttp::new(http_client, handle, lp.post()));
    let host = build_git_host_client(cfg, http, lp.post())?;

    let started = Instant::now();
    let post_for_delay = lp.post();
    let post_after: Rc<dyn Fn(u32, Task)> = Rc::new(move |_ms, task| {
        post_for_delay(task);
    });
    let monotonic: Rc<dyn Fn() -> i64> =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let env = RepoSyncEnv {
        post: lp.post(),
        post_after,
        clock: Rc::new(current_sync_time),
        monotonic,
    };

    let repo_sync = RepoSync::new(&vault, &host, &store, env);
    repo_sync.set_link(&RepoLink {
        repo: RepoId::new(cfg.owner.trim(), cfg.repo.trim()),
        branch,
        folder,
    });

    let has_pulled = repo_sync.has_pulled();
    let head_commit = repo_sync.head_commit();
    let raw_changes = repo_sync.local_changes();
    let mut vault_ref = vault.borrow_mut();
    let changes = raw_changes
        .into_iter()
        .map(|c| {
            let diff_preview = build_file_diff_preview(&mut vault_ref, &c.path, c.kind);
            GitHubLocalChangeDto {
                path: c.path,
                kind: change_kind_name(c.kind).to_string(),
                proposed: c.proposed,
                diff_preview,
            }
        })
        .collect();

    Ok(GitHubLocalChangesDto {
        has_pulled,
        head_commit,
        changes,
    })
}

/// Runs a selective `RepoSync::commit` or `RepoSync::propose` (PR/MR) for chosen paths.
pub fn run_github_commit_blocking(
    vault_root: &str,
    cfg: &PersistedGitHubConfig,
    state_dir: Option<&Path>,
    args: &GitHubCommitArgs,
) -> Result<(GitHubSyncResultDto, bool), String> {
    validate_github_config(cfg, true)?;

    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let folder = normalize_folder(&cfg.subdir).ok_or_else(|| {
        "Repository subfolder must not contain '.', '..', or backslashes".to_owned()
    })?;
    let branch = if cfg.branch.trim().is_empty() {
        "main".to_owned()
    } else {
        cfg.branch.trim().to_owned()
    };

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for repository commit: {e}"))?;
    let vault_id = vault.id().to_owned();
    let vault = Rc::new(RefCell::new(vault));

    let store_path = state_dir
        .map(|dir| {
            dir.join("github")
                .join(&vault_id)
                .join("store.json")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let store = Rc::new(RefCell::new(LocalStore::new(fs, &store_path)));

    let http_client = build_http_client()?;
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(ReqwestHostHttp::new(http_client, handle, lp.post()));
    let host = build_git_host_client(cfg, http, lp.post())?;

    let started = Instant::now();
    let post_for_delay = lp.post();
    let post_after: Rc<dyn Fn(u32, Task)> = Rc::new(move |_ms, task| {
        post_for_delay(task);
    });
    let monotonic: Rc<dyn Fn() -> i64> =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let env = RepoSyncEnv {
        post: lp.post(),
        post_after,
        clock: Rc::new(current_sync_time),
        monotonic,
    };

    let repo_sync = RepoSync::new(&vault, &host, &store, env);
    repo_sync.set_link(&RepoLink {
        repo: RepoId::new(cfg.owner.trim(), cfg.repo.trim()),
        branch,
        folder,
    });

    let slot: Rc<RefCell<Option<CommitReport>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    if args.propose {
        let title = if args.proposal_title.trim().is_empty() {
            if args.message.trim().is_empty() {
                "Update from Brulion"
            } else {
                args.message.trim()
            }
        } else {
            args.proposal_title.trim()
        };
        let body = args.proposal_body.trim();
        repo_sync.propose(
            title,
            body,
            &args.paths,
            Box::new(move |report| {
                *sink.borrow_mut() = Some(report);
            }),
        );
    } else {
        let msg = if args.message.trim().is_empty() {
            "Update from Brulion"
        } else {
            args.message.trim()
        };
        repo_sync.commit(
            msg,
            &args.paths,
            Box::new(move |report| {
                *sink.borrow_mut() = Some(report);
            }),
        );
    }
    lp.run_until(|| slot.borrow().is_some());
    let report = slot
        .borrow_mut()
        .take()
        .ok_or_else(|| "Repository commit did not produce a report".to_owned())?;
    let result = summarize_commit_report(&report, &repo_sync.head_commit());

    let mut vault_changed = false;
    for ev in vault.borrow_mut().take_events() {
        if let VaultEvent::Changed { changes, .. } = ev {
            if !changes.is_empty() {
                vault_changed = true;
            }
            repo_sync.on_vault_changed(&changes);
        }
    }
    store.borrow_mut().flush();
    Ok((result, vault_changed))
}

// ---------------------------------------------------------------------------
// 2. CalDAV Calendars, ICS Feeds & Bidirectional Tasks
// ---------------------------------------------------------------------------

fn format_caldav_error(err: &WebDavError) -> String {
    match err.code {
        WebDavErrorCode::Auth => {
            "CalDAV authentication failed (401): check username and app password".to_owned()
        }
        WebDavErrorCode::Forbidden => {
            "CalDAV access denied (403): insufficient permissions".to_owned()
        }
        WebDavErrorCode::NotFound => {
            "CalDAV server or calendar collection not found (404)".to_owned()
        }
        WebDavErrorCode::Timeout => "CalDAV connection timed out".to_owned(),
        WebDavErrorCode::Parse => {
            "Server did not return a valid CalDAV / iCalendar response".to_owned()
        }
        WebDavErrorCode::Network => {
            if err.message.is_empty() {
                "Network error: unable to reach CalDAV server".to_owned()
            } else {
                format!("Network error: {}", err.message)
            }
        }
        _ => {
            if err.message.is_empty() {
                format!("CalDAV error (HTTP {})", err.status)
            } else {
                err.message.clone()
            }
        }
    }
}

/// Resolves the device-local base directory for CalDAV calendar caches and ICS subscriptions:
/// `backend.state_dir()` (the parent of `shell-state.json`, i.e. `app_config_dir()` on Linux,
/// macOS, Windows, and Android), falling back to `app_data_dir()` and then `app_config_dir()`
/// when `backend` has no persisted state file.
///
/// CalDAV sync, calendar commands, desktop [`crate::reminders::ReminderEngine`], and Android
/// `reminders_android_caldav_alarms` all share this resolver so every writer and reader addresses
/// the same `CalendarStore` directory.
pub fn caldav_state_dir<R: Runtime>(app: &AppHandle<R>, backend: &AppBackend) -> Option<PathBuf> {
    backend.state_dir().or_else(|| {
        app.path()
            .app_data_dir()
            .or_else(|_| app.path().app_config_dir())
            .ok()
    })
}

/// Resolves the device-local directory storing CalDAV sync caches and ICS feeds for a vault.
pub fn caldav_store_dir(state_dir: Option<&Path>, vault_root: &str, vault_id: &str) -> PathBuf {
    if let Some(dir) = state_dir {
        dir.join("calendars").join(vault_id)
    } else {
        Path::new(vault_root).join(".brulion").join("calendars")
    }
}

/// Discovers CalDAV calendars and task lists using [`CalDavClient`] synchronously on a blocking
/// thread.
pub fn test_caldav_connection_blocking(cfg: &PersistedCalDavConfig) -> CalDavTestResultDto {
    if let Err(message) = validate_caldav_config(cfg) {
        return CalDavTestResultDto {
            ok: false,
            message,
            calendars: Vec::new(),
        };
    }

    let server_url = match validate_http_url(&cfg.server_url, "CalDAV server URL") {
        Ok(u) => u,
        Err(message) => {
            return CalDavTestResultDto {
                ok: false,
                message,
                calendars: Vec::new(),
            };
        }
    };

    let http_client = match build_http_client() {
        Ok(c) => c,
        Err(message) => {
            return CalDavTestResultDto {
                ok: false,
                message,
                calendars: Vec::new(),
            };
        }
    };

    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let transport: Rc<dyn HttpTransport> = Rc::new(QueuedReqwestHttpTransport::new(
        http_client,
        handle,
        lp.post(),
        None,
    ));
    let client = CalDavClient::new(
        transport,
        &QUrl::new(&server_url),
        cfg.username.trim(),
        &cfg.password,
    );
    client.set_timeout(PROBE_TIMEOUT_MS);

    let slot: Rc<RefCell<Option<Discovery>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    client.discover(move |discovery| {
        *sink.borrow_mut() = Some(discovery);
    });
    lp.run_until(|| slot.borrow().is_some());

    let Some(discovery) = slot.borrow_mut().take() else {
        return CalDavTestResultDto {
            ok: false,
            message: "CalDAV discovery did not complete".to_owned(),
            calendars: Vec::new(),
        };
    };

    if discovery.error.is_error() {
        return CalDavTestResultDto {
            ok: false,
            message: format_caldav_error(&discovery.error),
            calendars: Vec::new(),
        };
    }

    let calendars: Vec<CalDavDiscoveredCalendarDto> = discovery
        .calendars
        .iter()
        .map(|cal| CalDavDiscoveredCalendarDto {
            url: cal.url.clone(),
            display_name: if cal.name.trim().is_empty() {
                cal.url.clone()
            } else {
                cal.name.trim().to_owned()
            },
            supports_events: cal.holds_events(),
            supports_tasks: cal.holds_tasks(),
        })
        .collect();

    let message = if calendars.is_empty() {
        "Connected to CalDAV server, but no calendars were advertised".to_owned()
    } else {
        format!("Connected — discovered {} calendar(s)", calendars.len())
    };

    CalDavTestResultDto {
        ok: true,
        message,
        calendars,
    }
}

fn ensure_trailing_slash(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.ends_with('/') {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/")
    }
}

fn caldav_account_passwords(cfg: &PersistedCalDavConfig) -> HashMap<String, String> {
    let mut map = HashMap::new();
    map.insert("a-primary".to_owned(), cfg.password.clone());
    for acct in &cfg.extra_accounts {
        map.insert(acct.id.clone(), acct.password.clone());
    }
    map
}

fn caldav_has_any_sources(cfg: &PersistedCalDavConfig) -> bool {
    let primary_has = !cfg.calendar_url.trim().is_empty()
        || (cfg.sync_tasks_bidirectional && !cfg.task_list_url.trim().is_empty());
    let extra_has = cfg.extra_accounts.iter().any(|a| {
        a.enabled
            && (!a.calendar_url.trim().is_empty()
                || (a.sync_tasks_bidirectional && !a.task_list_url.trim().is_empty()))
    });
    primary_has || extra_has || cfg.ics_feed_urls.iter().any(|u| !u.trim().is_empty())
}

fn caldav_any_tasks_bidirectional(cfg: &PersistedCalDavConfig) -> bool {
    let primary_tasks = cfg.sync_tasks_bidirectional
        && (!cfg.task_list_url.trim().is_empty() || !cfg.calendar_url.trim().is_empty());
    let extra_tasks = cfg.extra_accounts.iter().any(|a| {
        a.enabled
            && a.sync_tasks_bidirectional
            && (!a.task_list_url.trim().is_empty() || !a.calendar_url.trim().is_empty())
    });
    primary_tasks || extra_tasks
}

struct AccountCollectionSpec<'a> {
    account_id: &'a str,
    account_label: &'a str,
    server: &'a str,
    username: &'a str,
    addresses: Vec<String>,
    cal_url: &'a str,
    cal_label: &'a str,
    cal_id: &'a str,
    task_url: &'a str,
    task_cal_id: &'a str,
    sync_tasks_bidirectional: bool,
    alarms_enabled: bool,
}

fn push_account_collections(
    prev: &CalendarSettings,
    next: &mut CalendarSettings,
    active_ids: &mut HashSet<String>,
    event_cal_ids: &mut Vec<String>,
    spec: AccountCollectionSpec<'_>,
) -> Result<(), String> {
    let cal_url = spec.cal_url.trim();
    let task_url = spec.task_url.trim();
    let server = spec.server.trim();
    let has_caldav_collection =
        !cal_url.is_empty() || (spec.sync_tasks_bidirectional && !task_url.is_empty());
    if !has_caldav_collection {
        return Ok(());
    }

    let account_server = if !server.is_empty() {
        validate_http_url(server, "CalDAV server URL")?
    } else if !cal_url.is_empty() {
        validate_http_url(cal_url, "Calendar URL")?
    } else {
        validate_http_url(task_url, "Task list URL")?
    };

    next.accounts.push(Account {
        id: spec.account_id.to_owned(),
        server: account_server,
        user: spec.username.trim().to_owned(),
        name: if spec.account_label.trim().is_empty() {
            "CalDAV".to_owned()
        } else {
            spec.account_label.trim().to_owned()
        },
        addresses: spec.addresses,
        ..Account::default()
    });

    let norm_cal_url = if cal_url.is_empty() {
        String::new()
    } else {
        ensure_trailing_slash(&validate_http_url(cal_url, "Calendar URL")?)
    };
    let norm_task_url = if task_url.is_empty() {
        String::new()
    } else {
        ensure_trailing_slash(&validate_http_url(task_url, "Task list URL")?)
    };

    let same_collection = spec.sync_tasks_bidirectional
        && !norm_cal_url.is_empty()
        && (norm_task_url.is_empty() || norm_task_url == norm_cal_url);

    if !norm_cal_url.is_empty() {
        let prev_cal = prev.calendar(spec.cal_id);
        let fallback_name = if !spec.cal_label.trim().is_empty() {
            spec.cal_label.trim().to_owned()
        } else if !spec.account_label.trim().is_empty() {
            spec.account_label.trim().to_owned()
        } else {
            "CalDAV".to_owned()
        };
        let resolved_name = prev_cal
            .map(|c| c.name.clone())
            .filter(|n| !n.is_empty() && n != "CalDAV")
            .unwrap_or(fallback_name);
        let color = prev_cal.map_or_else(String::new, |c| c.color.clone());
        let read_only = prev_cal.is_some_and(|c| c.read_only);
        next.calendars.push(CalendarEntry {
            id: spec.cal_id.to_owned(),
            account: spec.account_id.to_owned(),
            url: norm_cal_url,
            name: resolved_name,
            color,
            read_only,
            show_events: true,
            alarms: spec.alarms_enabled,
            sync_tasks: same_collection,
            task_page: if same_collection {
                DEFAULT_CALDAV_TASK_PAGE.to_owned()
            } else {
                String::new()
            },
            visible: true,
            ..CalendarEntry::default()
        });
        active_ids.insert(spec.cal_id.to_owned());
        event_cal_ids.push(spec.cal_id.to_owned());
    }

    if spec.sync_tasks_bidirectional && !norm_task_url.is_empty() && !same_collection {
        let prev_name = prev
            .calendar(spec.task_cal_id)
            .map(|c| c.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| {
                if spec.account_label.trim().is_empty() {
                    "CalDAV Tasks".to_owned()
                } else {
                    format!("{} Tasks", spec.account_label.trim())
                }
            });
        next.calendars.push(CalendarEntry {
            id: spec.task_cal_id.to_owned(),
            account: spec.account_id.to_owned(),
            url: norm_task_url,
            name: prev_name,
            components: vec!["VTODO".to_owned()],
            show_events: false,
            alarms: false,
            sync_tasks: true,
            task_page: DEFAULT_CALDAV_TASK_PAGE.to_owned(),
            visible: true,
            ..CalendarEntry::default()
        });
        active_ids.insert(spec.task_cal_id.to_owned());
    }

    Ok(())
}

pub fn sync_store_settings_from_config(
    store: &mut CalendarStore,
    cfg: &PersistedCalDavConfig,
) -> Result<Vec<String>, String> {
    let prev = store.settings();
    let mut next = CalendarSettings::default();
    let mut active_ids: HashSet<String> = HashSet::new();
    let mut event_cal_ids: Vec<String> = Vec::new();

    push_account_collections(
        &prev,
        &mut next,
        &mut active_ids,
        &mut event_cal_ids,
        AccountCollectionSpec {
            account_id: "a-primary",
            account_label: "CalDAV",
            server: &cfg.server_url,
            username: &cfg.username,
            addresses: cfg.primary_effective_addresses(),
            cal_url: &cfg.calendar_url,
            cal_label: "",
            cal_id: "c-events",
            task_url: &cfg.task_list_url,
            task_cal_id: "c-tasks",
            sync_tasks_bidirectional: cfg.sync_tasks_bidirectional,
            alarms_enabled: cfg.alarms_enabled,
        },
    )?;

    for acct in &cfg.extra_accounts {
        if !acct.enabled {
            continue;
        }
        let cal_id = format!("c-events-{}", acct.id);
        let task_cal_id = format!("c-tasks-{}", acct.id);
        let acct_label = if acct.label.trim().is_empty() {
            "CalDAV"
        } else {
            acct.label.trim()
        };
        push_account_collections(
            &prev,
            &mut next,
            &mut active_ids,
            &mut event_cal_ids,
            AccountCollectionSpec {
                account_id: &acct.id,
                account_label: acct_label,
                server: &acct.server_url,
                username: &acct.username,
                addresses: acct.effective_addresses(),
                cal_url: &acct.calendar_url,
                cal_label: &acct.calendar_name,
                cal_id: &cal_id,
                task_url: &acct.task_list_url,
                task_cal_id: &task_cal_id,
                sync_tasks_bidirectional: acct.sync_tasks_bidirectional,
                alarms_enabled: acct.alarms_enabled,
            },
        )?;
    }

    for raw_feed in &cfg.ics_feed_urls {
        let trimmed = raw_feed.trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = feed_url(trimmed)
            .map_err(|e| format!("Invalid ICS feed URL '{trimmed}': {e}"))?
            .to_encoded();
        let digest = sha256_hex(normalized.as_bytes());
        let id = format!("s-{}", &digest[..12]);
        if !active_ids.insert(id.clone()) {
            continue;
        }
        let prev_sub = prev.subscription(&id);
        next.subscriptions.push(Subscription {
            id,
            url: normalized,
            name: prev_sub.map_or_else(String::new, |s| s.name.clone()),
            color: prev_sub.map_or_else(String::new, |s| s.color.clone()),
            visible: true,
            alarms: cfg.alarms_enabled,
            ..Subscription::default()
        });
    }

    // Forget any calendars/subscriptions removed from settings.
    for old_cal in &prev.calendars {
        if !active_ids.contains(&old_cal.id) {
            store.forget(&old_cal.id);
        }
    }
    for old_sub in &prev.subscriptions {
        if !active_ids.contains(&old_sub.id) {
            store.forget(&old_sub.id);
        }
    }

    if !store.save_settings(&next) {
        return Err("Could not save CalDAV calendar store settings".to_owned());
    }
    Ok(event_cal_ids)
}

fn build_vault_index(vault: &mut Vault) -> VaultIndex {
    let all_files = vault.files();
    let mut index = VaultIndex::new(dialect_config(vault.config()));
    index.begin_batch(Links::Now);
    for stat in &all_files {
        if vault_paths::is_ignored(&stat.path) || vault_paths::is_conflict_copy(&stat.path) {
            continue;
        }
        if reads_text(&stat.path) {
            let text = vault.read_text(&stat.path).unwrap_or_default();
            index.update(&stat.path, &text);
        } else {
            index.update(&stat.path, "");
        }
    }
    index.end_batch(Links::Now);
    index
}

/// The English fallback text of a finished CalDAV sync (`CalDavSyncResultDto::message`). The
/// interface words the result itself in its language from the counts; this text is for readers
/// that only see the message (logs, scripts) and for the connection's error text, which it never
/// replaces.
fn caldav_sync_message(failed_sources: u32, events: u32, tasks: Option<(u32, u32)>) -> String {
    let plural = |n: u32, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    if failed_sources > 0 {
        let noun = if failed_sources == 1 {
            "source"
        } else {
            "sources"
        };
        return format!("CalDAV sync finished with {failed_sources} failed {noun}");
    }
    match tasks {
        Some((pulled, pushed)) => format!(
            "Synced {}, tasks ↓{pulled} ↑{pushed}",
            plural(events, "event", "events")
        ),
        None => format!(
            "Synced {}",
            plural(events, "calendar event", "calendar events")
        ),
    }
}

/// Syncs CalDAV calendars, ICS subscriptions, and (optionally) bidirectional CalDAV tasks against
/// `vault_root` synchronously on a blocking thread.
///
/// Returns `(result, vault_changed)`.
pub fn run_caldav_sync_blocking(
    vault_root: &str,
    cfg: &PersistedCalDavConfig,
    state_dir: Option<&Path>,
) -> Result<(CalDavSyncResultDto, bool), String> {
    validate_caldav_config(cfg)?;

    if !caldav_has_any_sources(cfg) {
        return Err(
            "Configure a CalDAV calendar URL, task list URL, or at least one ICS feed URL first"
                .to_owned(),
        );
    }

    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", fs, clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for CalDAV sync: {e}"))?;
    let vault_id = vault.id().to_owned();

    let store_dir = caldav_store_dir(state_dir, &vault_root_norm, &vault_id);
    let store_folder = store_dir.to_string_lossy().into_owned();
    let mut store = CalendarStore::new(&store_folder, Rc::new(StdFiles));
    let event_cal_ids = sync_store_settings_from_config(&mut store, cfg)?;

    // Snapshot existing VEVENT signatures so we can tell VEVENT downloads apart from VTODO task
    // downloads when one CalDAV collection holds both.
    let mut before_vevents: HashMap<(String, String), (String, usize)> = HashMap::new();
    for cal_id in &event_cal_ids {
        let st = store.state(cal_id);
        for (path, res) in &st.resources {
            if res.kind == "VEVENT" {
                before_vevents.insert(
                    (cal_id.clone(), path.clone()),
                    (res.etag.clone(), res.data.len()),
                );
            }
        }
    }

    let any_tasks_bidi = caldav_any_tasks_bidirectional(cfg);
    let index_opt = if any_tasks_bidi {
        Some(Rc::new(RefCell::new(build_vault_index(&mut vault))))
    } else {
        None
    };
    let vault_rc = Rc::new(RefCell::new(vault));
    let store_rc = Rc::new(RefCell::new(store));

    let http_client = build_http_client()?;
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let transport: Rc<dyn HttpTransport> = Rc::new(QueuedReqwestHttpTransport::new(
        http_client,
        handle,
        lp.post(),
        None,
    ));

    let sync = CalendarSync::new(Rc::clone(&store_rc), lp.post());
    sync.set_transports(Some(Rc::clone(&transport)), Some(transport));
    let passwords = caldav_account_passwords(cfg);
    sync.set_passwords(move |account_id| passwords.get(account_id).cloned().unwrap_or_default());
    sync.set_zone(Some(TimeZone::system()));
    sync.set_clock(Timestamp::now);
    if let Some(index_rc) = index_opt.as_ref() {
        sync.set_vault(Some(&vault_rc), Some(index_rc));
    }

    let report_slot: Rc<RefCell<Option<CalendarRunReport>>> = Rc::new(RefCell::new(None));
    let report_sink = Rc::clone(&report_slot);
    sync.run(true, false, move |report| {
        *report_sink.borrow_mut() = Some(report.clone());
    });
    lp.run_until(|| report_slot.borrow().is_some());

    let report = report_slot
        .borrow_mut()
        .take()
        .ok_or_else(|| "CalDAV sync did not produce a report".to_owned())?;

    let mut delta_vevents: i32 = 0;
    let mut total_events_in_store: u32 = 0;
    {
        let st_ref = store_rc.borrow();
        let settings = st_ref.settings();
        for cal in &settings.calendars {
            if !cal.show_events {
                continue;
            }
            let st = st_ref.state(&cal.id);
            let mut seen_paths: HashSet<&str> = HashSet::new();
            for (path, res) in &st.resources {
                if res.kind == "VEVENT" {
                    total_events_in_store = total_events_in_store.saturating_add(1);
                    seen_paths.insert(path.as_str());
                    let changed = before_vevents
                        .get(&(cal.id.clone(), path.clone()))
                        .is_none_or(|(etag, len)| etag != &res.etag || *len != res.data.len());
                    if changed {
                        delta_vevents += 1;
                    }
                }
            }
            for (cid, path) in before_vevents.keys() {
                if cid == &cal.id && !seen_paths.contains(path.as_str()) {
                    delta_vevents += 1;
                }
            }
        }
        for sub in &settings.subscriptions {
            let meta = st_ref.feed_meta(&sub.id);
            total_events_in_store = total_events_in_store
                .saturating_add(u32::try_from(meta.events.max(0)).unwrap_or(0));
        }
    }

    let tasks_pulled = if any_tasks_bidi {
        u32::try_from((report.downloaded - delta_vevents).max(0)).unwrap_or(0)
    } else {
        0
    };
    let tasks_pushed = if any_tasks_bidi {
        u32::try_from(report.uploaded.max(0)).unwrap_or(0)
    } else {
        0
    };
    let vault_changed = !report.changed_notes.is_empty();

    let ok = report.failed.is_empty() && !report.error.is_error();
    let failed_sources = if !ok && !report.error.is_error() {
        u32::try_from(report.failed.len()).unwrap_or(u32::MAX)
    } else {
        0
    };
    let message = if !ok && report.error.is_error() {
        format_caldav_error(&report.error)
    } else {
        caldav_sync_message(
            failed_sources,
            total_events_in_store,
            any_tasks_bidi.then_some((tasks_pulled, tasks_pushed)),
        )
    };

    Ok((
        CalDavSyncResultDto {
            ok,
            events_synced: total_events_in_store,
            tasks_pulled,
            tasks_pushed,
            tasks_synced: any_tasks_bidi,
            failed_sources,
            message,
        },
        vault_changed,
    ))
}

/// Parses an ISO `"YYYY-MM-DD"` date string into [`jiff::civil::Date`].
pub fn parse_ymd_date(raw: &str) -> Result<Date, String> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 3 {
        return Err(format!("Invalid date '{trimmed}': expected YYYY-MM-DD"));
    }
    let year: i16 = parts[0]
        .parse()
        .map_err(|_| format!("Invalid year in date '{trimmed}'"))?;
    let month: i8 = parts[1]
        .parse()
        .map_err(|_| format!("Invalid month in date '{trimmed}'"))?;
    let day: i8 = parts[2]
        .parse()
        .map_err(|_| format!("Invalid day in date '{trimmed}'"))?;
    Date::new(year, month, day).map_err(|_| format!("Out-of-range date '{trimmed}'"))
}

/// Parses a `"HH:MM"` clock time string into [`jiff::civil::Time`].
pub fn parse_hm_time(raw: &str) -> Result<Time, String> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 2 {
        return Err(format!("Invalid time '{trimmed}': expected HH:MM"));
    }
    let hour: i8 = parts[0]
        .parse()
        .map_err(|_| format!("Invalid hour in time '{trimmed}'"))?;
    let minute: i8 = parts[1]
        .parse()
        .map_err(|_| format!("Invalid minute in time '{trimmed}'"))?;
    Time::new(hour, minute, 0, 0).map_err(|_| format!("Out-of-range time '{trimmed}'"))
}

fn participation_to_str(status: Participation) -> &'static str {
    match status {
        Participation::NeedsAction => "needsAction",
        Participation::Accepted => "accepted",
        Participation::Declined => "declined",
        Participation::Tentative => "tentative",
        Participation::Delegated => "delegated",
    }
}

fn parse_participation(raw: &str) -> Result<Participation, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "accepted" | "accept" => Ok(Participation::Accepted),
        "tentative" | "maybe" => Ok(Participation::Tentative),
        "declined" | "decline" => Ok(Participation::Declined),
        other => Err(format!(
            "Unsupported RSVP status '{other}': expected accepted, tentative, or declined"
        )),
    }
}

fn participant_to_dto(p: &Participant) -> CalendarParticipantDto {
    CalendarParticipantDto {
        address: p.address.clone(),
        name: p.name.clone(),
        status: participation_to_str(p.status).to_owned(),
        role: p.role.clone(),
    }
}

fn add_one_day(date: Date) -> Option<Date> {
    date.checked_add(Span::new().try_days(1).ok()?).ok()
}

struct OccurrenceCollectContext<'a> {
    source_id: &'a str,
    calendar_name: &'a str,
    calendar_color: &'a str,
    read_only: bool,
    account_addresses: &'a [String],
    range: (Date, Date),
    tz: &'a TimeZone,
    limits: &'a ExpandLimits,
}

fn collect_occurrences(
    data: &CalendarData,
    ctx: &OccurrenceCollectContext<'_>,
    out: &mut Vec<ExternalCalendarEventDto>,
) {
    let (from, to) = ctx.range;
    let (occs, _truncated) = occurrences(data, from, to, ctx.tz, ctx.limits);
    for occ in occs {
        let Some(ev) = data.events.get(occ.event) else {
            continue;
        };
        let title = if ev.summary.trim().is_empty() {
            "(No title)".to_owned()
        } else {
            ev.summary.trim().to_owned()
        };
        let first_day = occ.start.date.max(from);
        let last_day = occ.last_day().min(to);
        let start_time = if occ.all_day {
            None
        } else {
            Some(format!(
                "{:02}:{:02}",
                occ.start.time.hour(),
                occ.start.time.minute()
            ))
        };
        let end_time = if occ.all_day {
            None
        } else {
            Some(format!(
                "{:02}:{:02}",
                occ.end.time.hour(),
                occ.end.time.minute()
            ))
        };

        let instance_str = occ.instance.as_ref().map(instance_text);
        let fields_opt = event_fields(data, &occ.uid, occ.instance.as_ref(), ctx.tz).ok();
        let recurrence_rule = fields_opt
            .as_ref()
            .map(|f| {
                if !f.edit.rule.is_empty() {
                    f.edit.rule.clone()
                } else {
                    f.rule_text.clone()
                }
            })
            .unwrap_or_else(|| ev.rrule_text.clone());
        let reminder_minutes = fields_opt
            .as_ref()
            .and_then(|f| (f.edit.reminder_minutes >= 0).then_some(f.edit.reminder_minutes));
        let event_end_date = Some(format!(
            "{:04}-{:02}-{:02}",
            occ.last_day().year(),
            occ.last_day().month(),
            occ.last_day().day()
        ));
        let color = {
            let ev_color = normalized_color(&ev.color);
            if !ev_color.is_empty() {
                ev_color
            } else {
                normalized_color(ctx.calendar_color)
            }
        };
        let organizer = if ev.organizer.address.is_empty() {
            None
        } else {
            Some(participant_to_dto(&ev.organizer))
        };
        let attendees: Vec<CalendarParticipantDto> =
            ev.attendees.iter().map(participant_to_dto).collect();
        let my_status = ev
            .attendees
            .iter()
            .find(|a| {
                ctx.account_addresses
                    .iter()
                    .any(|addr| addr.eq_ignore_ascii_case(&a.address))
            })
            .map(|a| participation_to_str(a.status).to_owned());
        let is_organizer = ev.organizer.address.is_empty()
            || ctx
                .account_addresses
                .iter()
                .any(|addr| addr.eq_ignore_ascii_case(&ev.organizer.address));

        let mut day = first_day;
        let mut steps = 0usize;
        while day <= last_day && steps < 366 {
            let date_str = format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day());
            let day_start = if day == occ.start.date {
                start_time.clone()
            } else {
                None
            };
            let day_end = if day == occ.last_day() {
                end_time.clone()
            } else {
                None
            };
            let id = format!(
                "{}:{}:{date_str}:{}",
                ctx.source_id,
                occ.uid,
                day_start.as_deref().unwrap_or("allday")
            );
            out.push(ExternalCalendarEventDto {
                id,
                title: title.clone(),
                date: date_str,
                start_time: day_start,
                end_time: day_end,
                all_day: occ.all_day || day != occ.start.date,
                calendar_name: ctx.calendar_name.to_owned(),
                location: ev.location.trim().to_owned(),
                description: ev.description.trim().to_owned(),
                calendar_id: ctx.source_id.to_owned(),
                uid: occ.uid.clone(),
                instance: instance_str.clone(),
                end_date: event_end_date.clone(),
                read_only: ctx.read_only,
                recurring: occ.recurring,
                recurrence_rule: recurrence_rule.clone(),
                reminder_minutes,
                color: color.clone(),
                organizer: organizer.clone(),
                attendees: attendees.clone(),
                my_status: my_status.clone(),
                is_organizer,
            });
            steps += 1;
            let Some(next) = add_one_day(day) else {
                break;
            };
            day = next;
        }
    }
}

/// Reads and expands cached CalDAV & ICS events (and calendar summaries) from `store_dir` within
/// `[from_date, to_date]` (inclusive).
pub fn list_caldav_events_from_store(
    store_dir: &Path,
    from_date: &str,
    to_date: &str,
    tz: &TimeZone,
) -> Result<CalDavEventListDto, String> {
    let from = parse_ymd_date(from_date)?;
    let to = parse_ymd_date(to_date)?;
    if from > to {
        return Ok(CalDavEventListDto {
            events: Vec::new(),
            calendars: Vec::new(),
        });
    }
    if !store_dir.exists() {
        return Ok(CalDavEventListDto {
            events: Vec::new(),
            calendars: Vec::new(),
        });
    }

    let folder = store_dir.to_string_lossy().into_owned();
    let store = CalendarStore::new(&folder, Rc::new(StdFiles));
    let settings = store.settings();
    let parse_limits = ParseLimits::default();
    let expand_limits = ExpandLimits::default();
    let mut events: Vec<ExternalCalendarEventDto> = Vec::new();
    let mut calendars: Vec<CalDavCalendarSummaryDto> = Vec::new();

    for cal in &settings.calendars {
        if !cal.visible || !cal.show_events {
            continue;
        }
        let acct = settings.account(&cal.account);
        let acct_label = acct
            .map(|a| a.name.trim())
            .filter(|n| !n.is_empty())
            .unwrap_or("CalDAV")
            .to_owned();
        let acct_addresses: Vec<String> = acct.map_or_else(Vec::new, |a| a.addresses.clone());
        let state = store.state(&cal.id);
        let mut data = CalendarData::default();
        for (href, res) in &state.resources {
            if res.kind == "VEVENT" || res.kind.is_empty() {
                append_calendar_data(&mut data, &res.data, href, &parse_limits);
            }
        }
        let cal_name = if !cal.name.trim().is_empty() {
            cal.name.trim().to_owned()
        } else if !data.name.trim().is_empty() {
            data.name.trim().to_owned()
        } else {
            "CalDAV".to_owned()
        };
        let cal_color = normalized_color(&cal.color);
        calendars.push(CalDavCalendarSummaryDto {
            id: cal.id.clone(),
            name: cal_name.clone(),
            account_id: cal.account.clone(),
            account_label: acct_label,
            read_only: cal.read_only,
            show_events: cal.show_events,
            alarms: cal.alarms,
            color: cal_color.clone(),
        });
        if state.resources.is_empty() {
            continue;
        }
        let ctx = OccurrenceCollectContext {
            source_id: &cal.id,
            calendar_name: &cal_name,
            calendar_color: &cal_color,
            read_only: cal.read_only,
            account_addresses: &acct_addresses,
            range: (from, to),
            tz,
            limits: &expand_limits,
        };
        collect_occurrences(&data, &ctx, &mut events);
    }

    for sub in &settings.subscriptions {
        if !sub.visible {
            continue;
        }
        let raw = store.feed_data(&sub.id);
        let mut data = CalendarData::default();
        if !raw.is_empty() {
            append_calendar_data(&mut data, &raw, "", &parse_limits);
        }
        let cal_name = if !sub.name.trim().is_empty() {
            sub.name.trim().to_owned()
        } else if !data.name.trim().is_empty() {
            data.name.trim().to_owned()
        } else {
            let host = QUrl::new(&sub.url).host();
            if host.is_empty() {
                "ICS".to_owned()
            } else {
                host
            }
        };
        let sub_color = normalized_color(&sub.color);
        calendars.push(CalDavCalendarSummaryDto {
            id: sub.id.clone(),
            name: cal_name.clone(),
            account_id: String::new(),
            account_label: "ICS".to_owned(),
            read_only: true,
            show_events: true,
            alarms: sub.alarms,
            color: sub_color.clone(),
        });
        if raw.is_empty() {
            continue;
        }
        let ctx = OccurrenceCollectContext {
            source_id: &sub.id,
            calendar_name: &cal_name,
            calendar_color: &sub_color,
            read_only: true,
            account_addresses: &[],
            range: (from, to),
            tz,
            limits: &expand_limits,
        };
        collect_occurrences(&data, &ctx, &mut events);
    }

    events.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| b.all_day.cmp(&a.all_day))
            .then_with(|| {
                a.start_time
                    .as_deref()
                    .unwrap_or("")
                    .cmp(b.start_time.as_deref().unwrap_or(""))
            })
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    Ok(CalDavEventListDto { events, calendars })
}

/// Resolves the vault's `CalendarStore` directory by opening the vault metadata to obtain its
/// stable `vault_id`. Returns `None` when `vault_root` cannot be opened.
pub fn caldav_store_dir_for_vault(state_dir: Option<&Path>, vault_root: &str) -> Option<PathBuf> {
    let vault_path = validate_root(vault_root).ok()?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", fs, clock);
    vault.open().ok()?;
    Some(caldav_store_dir(state_dir, &vault_root_norm, vault.id()))
}

/// Collects upcoming `VALARM` notifications from every CalDAV calendar and ICS subscription with
/// alarms enabled in `store_dir` within `[from, to]` (inclusive).
pub fn collect_caldav_event_alarms(
    store_dir: &Path,
    from: &ZonedDateTime,
    to: &ZonedDateTime,
    tz: &TimeZone,
    locale: UiLocale,
) -> Vec<ScheduledNotification> {
    if !store_dir.exists() {
        return Vec::new();
    }
    let folder = store_dir.to_string_lossy().into_owned();
    let store = CalendarStore::new(&folder, Rc::new(StdFiles));
    let query = AlarmQuery {
        from,
        to,
        zone: tz,
        locale,
        limits: EventAlarmLimits::default(),
    };
    event_notifications_of_store(&store, &query)
}

/// Resolves an optional `calendar_id` against `settings` (falling back to the first writable
/// event calendar when `calendar_id` is empty: not read-only, its events shown, and not a
/// task-only collection — the checks `planned_change` makes of an explicit id).
fn resolve_target_calendar<'a>(
    settings: &'a CalendarSettings,
    calendar_id: &str,
) -> Result<&'a CalendarEntry, String> {
    let trimmed = calendar_id.trim();
    if !trimmed.is_empty() {
        return settings
            .calendar(trimmed)
            .ok_or_else(|| format!("CalDAV calendar '{trimmed}' not found"));
    }
    settings
        .calendars
        .iter()
        .find(|c| {
            c.show_events
                && !c.read_only
                && (c.components.is_empty() || c.components.iter().any(|k| k == "VEVENT"))
        })
        .ok_or_else(|| "No writable CalDAV calendar is configured".to_owned())
}

/// Applies an [`EventIntent`] locally into `store` (optimistic resource update + outbox queue) and
/// returns `(resolved_calendar_id, uid)`.
pub fn apply_caldav_event_intent_in_store(
    store: &mut CalendarStore,
    mut intent: EventIntent,
    tz: &TimeZone,
    now: ZonedDateTime,
) -> Result<(String, String), String> {
    let settings = store.settings();
    let cal = resolve_target_calendar(&settings, &intent.calendar_id)?.clone();
    intent.calendar_id.clone_from(&cal.id);
    if intent.uid.trim().is_empty() {
        intent.uid = new_event_uid();
    }
    if intent.addresses.is_empty()
        && let Some(acct) = settings.account(&cal.account)
    {
        intent.addresses.clone_from(&acct.addresses);
    }
    let mut state = store.state(&cal.id);
    let ctx = TodoContext::new(now, Some(tz.clone()));
    let planned = planned_change(&cal, &state, &intent, &ctx)
        .map_err(|problem| problem_text(problem).to_owned())?;
    add_to_outbox(&mut state, planned.change);
    if !store.save_state(&cal.id, &state) {
        return Err("Could not save CalDAV calendar state".to_owned());
    }
    Ok((cal.id, intent.uid))
}

fn build_create_intent(args: &CalDavCreateEventArgs) -> Result<EventIntent, String> {
    let start_date = parse_ymd_date(&args.date)?;
    let start_time = if args.all_day {
        None
    } else {
        match args.start_time.as_deref().map(str::trim) {
            Some(raw) if !raw.is_empty() => Some(parse_hm_time(raw)?),
            _ => Some(Time::new(9, 0, 0, 0).expect("valid default time")),
        }
    };
    let end_date_opt = match args.end_date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(parse_ymd_date(raw)?),
        _ => None,
    };
    let end_time_opt = if args.all_day {
        None
    } else {
        match args.end_time.as_deref().map(str::trim) {
            Some(raw) if !raw.is_empty() => Some(parse_hm_time(raw)?),
            _ => None,
        }
    };
    let end_moment = match (end_date_opt, end_time_opt) {
        (Some(d), t) => Some(EventMoment::Day(DateSpec::new(d, t))),
        (None, Some(t)) => Some(EventMoment::Time(t)),
        (None, None) => None,
    };
    let invitees: Vec<String> = args
        .invitees
        .iter()
        .map(|s| typed_address(s))
        .filter(|s| !s.is_empty())
        .collect();
    Ok(EventIntent {
        kind: IntentKind::Create,
        calendar_id: args.calendar_id.trim().to_owned(),
        uid: new_event_uid(),
        patch: EventPatch {
            title: Some(args.title.clone()),
            location: (!args.location.trim().is_empty()).then(|| args.location.clone()),
            description: (!args.description.trim().is_empty()).then(|| args.description.clone()),
            times: EventTimes {
                start: Some(EventMoment::Day(DateSpec::new(start_date, start_time))),
                end: end_moment,
                all_day: Some(args.all_day),
            },
            rule: (!args.recurrence_rule.trim().is_empty()).then(|| args.recurrence_rule.clone()),
            reminder_minutes: args.reminder_minutes,
            invitees: (!invitees.is_empty()).then_some(invitees),
        },
        ..EventIntent::default()
    })
}

fn build_update_intent(args: &CalDavUpdateEventArgs) -> Result<EventIntent, String> {
    let instance = match args.instance.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(
            instance_from_text(raw)
                .ok_or_else(|| format!("Invalid recurrence instance key '{raw}'"))?,
        ),
        _ => None,
    };
    let start_date_opt = match args.date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(parse_ymd_date(raw)?),
        _ => None,
    };
    let start_time_opt = match args.start_time.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() && args.all_day != Some(true) => Some(parse_hm_time(raw)?),
        _ => None,
    };
    let start_moment = match (start_date_opt, start_time_opt) {
        (Some(d), t) => Some(EventMoment::Day(DateSpec::new(d, t))),
        (None, Some(t)) => Some(EventMoment::Time(t)),
        (None, None) => None,
    };
    let end_date_opt = match args.end_date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(parse_ymd_date(raw)?),
        _ => None,
    };
    let end_time_opt = match args.end_time.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() && args.all_day != Some(true) => Some(parse_hm_time(raw)?),
        _ => None,
    };
    let end_moment = match (end_date_opt, end_time_opt) {
        (Some(d), t) => Some(EventMoment::Day(DateSpec::new(d, t))),
        (None, Some(t)) => Some(EventMoment::Time(t)),
        (None, None) => None,
    };
    let invitees = args.invitees.as_ref().map(|list| {
        list.iter()
            .map(|s| typed_address(s))
            .filter(|s| !s.is_empty())
            .collect()
    });
    Ok(EventIntent {
        kind: IntentKind::Change,
        calendar_id: args.calendar_id.trim().to_owned(),
        uid: args.uid.trim().to_owned(),
        instance,
        patch: EventPatch {
            title: args.title.clone(),
            location: args.location.clone(),
            description: args.description.clone(),
            times: EventTimes {
                start: start_moment,
                end: end_moment,
                all_day: args.all_day,
            },
            rule: args.recurrence_rule.clone(),
            reminder_minutes: args.reminder_minutes,
            invitees,
        },
        ..EventIntent::default()
    })
}

fn build_delete_intent(args: &CalDavDeleteEventArgs) -> Result<EventIntent, String> {
    let instance = match args.instance.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(
            instance_from_text(raw)
                .ok_or_else(|| format!("Invalid recurrence instance key '{raw}'"))?,
        ),
        _ => None,
    };
    Ok(EventIntent {
        kind: IntentKind::Delete,
        calendar_id: args.calendar_id.trim().to_owned(),
        uid: args.uid.trim().to_owned(),
        instance,
        ..EventIntent::default()
    })
}

fn build_rsvp_intent(args: &CalDavRsvpEventArgs) -> Result<EventIntent, String> {
    let instance = match args.instance.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(
            instance_from_text(raw)
                .ok_or_else(|| format!("Invalid recurrence instance key '{raw}'"))?,
        ),
        _ => None,
    };
    let answer = parse_participation(&args.status)?;
    Ok(EventIntent {
        kind: IntentKind::Answer,
        calendar_id: args.calendar_id.trim().to_owned(),
        uid: args.uid.trim().to_owned(),
        instance,
        answer: Some(answer),
        ..EventIntent::default()
    })
}

/// Applies a CalDAV event mutation to the vault's local `CalendarStore` outbox and immediately
/// pushes the target calendar to the server via [`CalendarSync::run_one`]. If the server is
/// unreachable offline, the change remains queued in the local outbox (`synced: false`).
pub fn mutate_caldav_event_blocking(
    vault_root: &str,
    cfg: &PersistedCalDavConfig,
    state_dir: Option<&Path>,
    intent: EventIntent,
) -> Result<CalDavEventMutationResultDto, String> {
    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", fs, clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for CalDAV mutation: {e}"))?;
    let store_dir = caldav_store_dir(state_dir, &vault_root_norm, vault.id());
    let folder = store_dir.to_string_lossy().into_owned();
    let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));
    let _ = sync_store_settings_from_config(&mut store, cfg)?;

    let tz = TimeZone::system();
    let now = ZonedDateTime::new(Timestamp::now(), tz.clone());
    let (calendar_id, uid) = apply_caldav_event_intent_in_store(&mut store, intent, &tz, now)?;

    // Attempt immediate push to the remote CalDAV server; keep queued locally if offline.
    let mut synced = false;
    let mut push_note = String::new();
    if let Ok(http_client) = build_http_client() {
        let store_rc = Rc::new(RefCell::new(store));
        let handle = Rc::new(tauri::async_runtime::handle());
        let lp = SyncEventLoop::new();
        let transport: Rc<dyn HttpTransport> = Rc::new(QueuedReqwestHttpTransport::new(
            http_client,
            handle,
            lp.post(),
            None,
        ));
        let sync = CalendarSync::new(Rc::clone(&store_rc), lp.post());
        sync.set_transports(Some(Rc::clone(&transport)), Some(transport));
        let passwords = caldav_account_passwords(cfg);
        sync.set_passwords(move |account_id| {
            passwords.get(account_id).cloned().unwrap_or_default()
        });
        sync.set_zone(Some(tz));
        sync.set_clock(Timestamp::now);

        let report_slot: Rc<RefCell<Option<CalendarRunReport>>> = Rc::new(RefCell::new(None));
        let report_sink = Rc::clone(&report_slot);
        sync.run_one(&calendar_id, move |report| {
            *report_sink.borrow_mut() = Some(report.clone());
        });
        lp.run_until(|| report_slot.borrow().is_some());
        if let Some(report) = report_slot.borrow_mut().take() {
            if report.failed.is_empty() && !report.error.is_error() {
                synced = true;
            } else if report.error.is_error() {
                push_note = format_caldav_error(&report.error);
            }
        }
    }

    let message = if synced {
        "Saved and synced with CalDAV server".to_owned()
    } else if push_note.is_empty() {
        "Saved locally — queued for next CalDAV sync".to_owned()
    } else {
        format!("Saved locally (queued for sync: {push_note})")
    };

    Ok(CalDavEventMutationResultDto {
        ok: true,
        synced,
        uid,
        calendar_id,
        message,
    })
}

// ---------------------------------------------------------------------------
// 3. Syncthing Live Status & `.stignore` Helper
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Copy)]
struct SyncthingFileCounts {
    need_files: u64,
    global_files: u64,
}

fn syncthing_counts_observer(counts: Rc<RefCell<SyncthingFileCounts>>) -> TransportObserver {
    Rc::new(move |url: &str, resp: &TransportResponse| {
        if !url.contains("/rest/db/status") || !(200..300).contains(&resp.status) {
            return;
        }
        if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&resp.body) {
            let need_files = val
                .get("needFiles")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let global_files = val
                .get("globalFiles")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            *counts.borrow_mut() = SyncthingFileCounts {
                need_files,
                global_files,
            };
        }
    })
}

fn current_home_dir() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

fn query_syncthing_status_with_transport(
    cfg: &PersistedSyncthingConfig,
    vault_root: Option<&str>,
    transport: Rc<dyn HttpTransport>,
    lp: &Rc<SyncEventLoop>,
    counts: &Rc<RefCell<SyncthingFileCounts>>,
) -> SyncthingStatusDto {
    let api_url = match validate_syncthing_config(cfg) {
        Ok(u) => u,
        Err(message) => {
            return SyncthingStatusDto {
                ok: false,
                state: "offline".to_owned(),
                folder_id: cfg.folder_id.clone(),
                folder_label: String::new(),
                completion_percent: 0.0,
                need_files: 0,
                global_files: 0,
                need_bytes: 0,
                global_bytes: 0,
                connected_devices: 0,
                errors: 0,
                message,
            };
        }
    };

    let started = Instant::now();
    let now_ms: NowMs =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let client = SyncthingClient::new(
        cfg.api_key.trim(),
        Some(transport),
        &api_url,
        lp.post(),
        now_ms,
    );
    client.set_timeout(PROBE_TIMEOUT_MS);
    let home = current_home_dir();
    if !home.is_empty() {
        client.set_home(&home);
    }

    let mut folder_id = cfg.folder_id.trim().to_owned();
    let mut folder_label = String::new();

    if folder_id.is_empty()
        && let Some(root) = vault_root.filter(|r| !r.trim().is_empty())
    {
        type FolderLookupResult = (Option<SyncthingFolder>, SyncthingError);
        let slot: Rc<RefCell<Option<FolderLookupResult>>> = Rc::new(RefCell::new(None));
        let sink = Rc::clone(&slot);
        client.find_folder_for_path(
            root,
            Box::new(move |res| {
                *sink.borrow_mut() = Some(res);
            }),
        );
        lp.run_until(|| slot.borrow().is_some());
        if let Some((Some(found), err)) = slot.borrow_mut().take()
            && !err.is_error()
        {
            folder_id = found.id;
            folder_label = found.label;
        }
    }

    let status_slot: Rc<RefCell<Option<SyncthingStatus>>> = Rc::new(RefCell::new(None));
    let status_sink = Rc::clone(&status_slot);
    client.status(
        &folder_id,
        Box::new(move |st| {
            *status_sink.borrow_mut() = Some(st);
        }),
    );
    lp.run_until(|| status_slot.borrow().is_some());

    let Some(st) = status_slot.borrow_mut().take() else {
        return SyncthingStatusDto {
            ok: false,
            state: "offline".to_owned(),
            folder_id,
            folder_label,
            completion_percent: 0.0,
            need_files: 0,
            global_files: 0,
            need_bytes: 0,
            global_bytes: 0,
            connected_devices: 0,
            errors: 0,
            message: "Syncthing status request did not complete".to_owned(),
        };
    };

    let file_counts = *counts.borrow();
    let ok = st.state != "offline" && st.error.is_empty();
    let connected_devices = u32::try_from(st.connected.unwrap_or(0).max(0)).unwrap_or(0);
    let errors = u32::try_from(st.errors.max(0)).unwrap_or(0);
    let need_bytes = u64::try_from(st.need_bytes.max(0)).unwrap_or(0);
    let global_bytes = u64::try_from(st.global_bytes.max(0)).unwrap_or(0);

    let resolved_folder_id = if st.folder_id.is_empty() {
        folder_id
    } else {
        st.folder_id
    };
    let message = if !ok {
        if st.error.is_empty() {
            format!("Syncthing is not reachable at {api_url}")
        } else {
            st.error
        }
    } else if resolved_folder_id.is_empty() {
        format!(
            "Syncthing daemon reachable ({connected_devices} connected peer(s); no matching folder detected)"
        )
    } else {
        format!(
            "Folder '{resolved_folder_id}': {} ({:.1}% in sync, {connected_devices} connected peer(s))",
            st.state, st.completion
        )
    };

    SyncthingStatusDto {
        ok,
        state: st.state,
        folder_id: resolved_folder_id,
        folder_label,
        completion_percent: st.completion,
        need_files: file_counts.need_files,
        global_files: file_counts.global_files,
        need_bytes,
        global_bytes,
        connected_devices,
        errors,
        message,
    }
}

/// Polls live Syncthing daemon/folder status synchronously on a blocking thread.
pub fn query_syncthing_status_blocking(
    cfg: &PersistedSyncthingConfig,
    vault_root: Option<&str>,
) -> SyncthingStatusDto {
    let http_client = match build_http_client() {
        Ok(c) => c,
        Err(message) => {
            return SyncthingStatusDto {
                ok: false,
                state: "offline".to_owned(),
                folder_id: cfg.folder_id.clone(),
                folder_label: String::new(),
                completion_percent: 0.0,
                need_files: 0,
                global_files: 0,
                need_bytes: 0,
                global_bytes: 0,
                connected_devices: 0,
                errors: 0,
                message,
            };
        }
    };
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
    let observer = syncthing_counts_observer(Rc::clone(&counts));
    let transport: Rc<dyn HttpTransport> = Rc::new(QueuedReqwestHttpTransport::new(
        http_client,
        handle,
        lp.post(),
        Some(observer),
    ));
    query_syncthing_status_with_transport(cfg, vault_root, transport, &lp, &counts)
}

/// Returns whether `<vault>/.stignore` exists in `vault_root`.
pub fn vault_has_stignore(vault_root: Option<&str>) -> bool {
    let Some(root) = vault_root else {
        return false;
    };
    let Ok(path) = validate_root(root) else {
        return false;
    };
    path.join(".stignore").is_file()
}

/// Writes Brulion's recommended Syncthing `.stignore` template to `<vault>/.stignore`, refusing to
/// overwrite an existing file unless `overwrite` is `true`.
pub fn write_stignore_to_vault(
    vault_root: &str,
    overwrite: bool,
) -> Result<SyncthingStignoreResultDto, String> {
    let vault_path = validate_root(vault_root)?;
    let target = vault_path.join(".stignore");
    let target_str = normalize_root_str(&target.to_string_lossy());
    let already_existed = target.exists();
    if already_existed && !overwrite {
        return Ok(SyncthingStignoreResultDto {
            written: false,
            path: target_str,
            already_existed: true,
        });
    }

    let content = stignore_template();
    let pid = std::process::id();
    let mut tmp_path = None;
    let mut file = None;
    for _ in 0..32 {
        let seq = STIGNORE_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = vault_path.join(format!("{TEMP_PREFIX}stignore-{pid}-{seq}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => {
                tmp_path = Some(candidate);
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_err(&e, &candidate.to_string_lossy())),
        }
    }
    let (tmp_path, mut file) = match (tmp_path, file) {
        (Some(p), Some(f)) => (p, f),
        _ => {
            return Err(err(
                "EEXIST",
                "could not allocate temporary .stignore file",
                &target_str,
            ));
        }
    };

    let write_res = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &tmp_path.to_string_lossy()));
    }
    if let Err(e) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &target_str));
    }

    Ok(SyncthingStignoreResultDto {
        written: true,
        path: target_str,
        already_existed,
    })
}

// ---------------------------------------------------------------------------
// Shared helper to refresh AppBackend and emit `vault.changed`
// ---------------------------------------------------------------------------

async fn refresh_backend_after_external_write<R: Runtime>(
    app: &AppHandle<R>,
    vault_root: String,
) -> Result<(), String> {
    let app_for_refresh = app.clone();
    let events = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_refresh.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_external_change(&vault_root, Origin::Sync);
        backend.drain_events()
    })
    .await
    .map_err(|e| format!("Vault refresh task failed: {e}"))?;

    for ev in events {
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT}: {e}");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Tauri commands (13 total)
// ---------------------------------------------------------------------------

/// Returns the persisted GitHub / GitLab / Forgejo configuration (token redacted).
#[tauri::command]
pub async fn github_get_config<R: Runtime>(app: AppHandle<R>) -> Result<GitHubConfigDto, String> {
    let state = app.state::<Mutex<IntegrationsState>>();
    let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
    Ok(GitHubConfigDto::from(&integrations.github_config()))
}

/// Validates and persists the GitHub / GitLab / Forgejo configuration to `shell-state.json`.
#[tauri::command]
pub async fn github_save_config<R: Runtime>(
    app: AppHandle<R>,
    config: SaveGitHubConfigArgs,
) -> Result<GitHubConfigDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<IntegrationsState>>();
        let mut integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        let merged = merge_github_config(&integrations.github_config(), config);
        validate_github_config(&merged, false)?;
        integrations.set_github_config(merged.clone())?;
        Ok::<_, String>(GitHubConfigDto::from(&merged))
    })
    .await
    .map_err(|e| format!("GitHub config task failed: {e}"))?
}

/// Resolves the effective Git host configuration for `github_test_connection` without mutating
/// persisted state. Reuses the stored token only when `args` targets the same `(host_kind,
/// origin)` (via [`merge_github_config`]), and omits it if `existing` itself has a malformed or
/// non-HTTP(S) destination.
pub fn resolve_github_test_config(
    existing: &PersistedGitHubConfig,
    config: Option<SaveGitHubConfigArgs>,
) -> PersistedGitHubConfig {
    match config {
        Some(args) => merge_github_config(existing, args),
        None => {
            let mut effective = existing.clone();
            effective.normalize();
            if git_token_destination(effective.host_kind, &effective.api_base_url).is_none() {
                effective.token.clear();
            }
            effective
        }
    }
}

/// Tests repository & branch access against GitHub, GitLab, or Forgejo/Codeberg.
#[tauri::command]
pub async fn github_test_connection<R: Runtime>(
    app: AppHandle<R>,
    config: Option<SaveGitHubConfigArgs>,
) -> Result<GitHubTestResultDto, String> {
    let effective = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        let existing = integrations.github_config();
        resolve_github_test_config(&existing, config)
    };
    tauri::async_runtime::spawn_blocking(move || test_github_connection_blocking(&effective))
        .await
        .map_err(|e| format!("GitHub connection test task failed: {e}"))
}

/// Runs `brulion-github` `RepoSync` (`pull`, `push`, or `sync`) against the active vault.
#[tauri::command]
pub async fn github_sync_now<R: Runtime>(
    app: AppHandle<R>,
    mode: GitHubSyncMode,
    commit_message: Option<String>,
) -> Result<GitHubSyncResultDto, String> {
    if GITHUB_SYNC_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Git repository synchronization is already in progress".to_owned());
    }
    let _guard = InFlightGuard(&GITHUB_SYNC_IN_FLIGHT);

    let (vault_root, state_dir, device_state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let vault = backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?;
        let state_dir = backend.state_dir().or_else(|| {
            app.path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok()
        });
        let device_state_dir = backend.device_state_dir().map(str::to_owned);
        (vault, state_dir, device_state_dir)
    };

    let cfg = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        integrations.github_config()
    };

    let vault_for_sync = vault_root.clone();
    let (result, vault_changed) = tauri::async_runtime::spawn_blocking(move || {
        run_github_sync_blocking(
            &vault_for_sync,
            &cfg,
            state_dir.as_deref(),
            device_state_dir.as_deref(),
            mode,
            commit_message.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("GitHub sync worker task failed: {e}"))??;

    if result.ok {
        let app_for_meta = app.clone();
        let head_sha = result.head_sha.clone();
        let synced_at = current_clock_label();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let state = app_for_meta.state::<Mutex<IntegrationsState>>();
            let mut integrations = state.lock().unwrap_or_else(|e| e.into_inner());
            let mut updated = integrations.github_config();
            updated.last_synced_at = synced_at;
            if !head_sha.is_empty() {
                updated.last_commit_sha = head_sha;
            }
            if let Err(e) = integrations.set_github_config(updated) {
                log::warn!("cannot persist github last sync metadata: {e}");
            }
        })
        .await;
    }

    if vault_changed {
        refresh_backend_after_external_write(&app, vault_root).await?;
    }

    Ok(result)
}

/// Lists local uncommitted changes and diff previews for `GitHubCommitDialog`.
#[tauri::command]
pub async fn github_local_changes<R: Runtime>(
    app: AppHandle<R>,
) -> Result<GitHubLocalChangesDto, String> {
    let (vault_root, state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let vault = backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?;
        let state_dir = backend.state_dir().or_else(|| {
            app.path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok()
        });
        (vault, state_dir)
    };
    let cfg = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        integrations.github_config()
    };
    tauri::async_runtime::spawn_blocking(move || {
        list_github_local_changes_blocking(&vault_root, &cfg, state_dir.as_deref())
    })
    .await
    .map_err(|e| format!("GitHub local changes task failed: {e}"))?
}

/// Commits or proposes (PR/MR) selected local changes from `GitHubCommitDialog`.
#[tauri::command]
pub async fn github_commit_changes<R: Runtime>(
    app: AppHandle<R>,
    args: GitHubCommitArgs,
) -> Result<GitHubSyncResultDto, String> {
    if GITHUB_SYNC_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Git repository synchronization is already in progress".to_owned());
    }
    let _guard = InFlightGuard(&GITHUB_SYNC_IN_FLIGHT);

    let (vault_root, state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let vault = backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?;
        let state_dir = backend.state_dir().or_else(|| {
            app.path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok()
        });
        (vault, state_dir)
    };
    let cfg = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        integrations.github_config()
    };

    let vault_for_commit = vault_root.clone();
    let (result, vault_changed) = tauri::async_runtime::spawn_blocking(move || {
        run_github_commit_blocking(&vault_for_commit, &cfg, state_dir.as_deref(), &args)
    })
    .await
    .map_err(|e| format!("GitHub commit task failed: {e}"))??;

    if result.ok {
        let app_for_meta = app.clone();
        let head_sha = result.head_sha.clone();
        let synced_at = current_clock_label();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let state = app_for_meta.state::<Mutex<IntegrationsState>>();
            let mut integrations = state.lock().unwrap_or_else(|e| e.into_inner());
            let mut updated = integrations.github_config();
            updated.last_synced_at = synced_at;
            if !head_sha.is_empty() {
                updated.last_commit_sha = head_sha;
            }
            let _ = integrations.set_github_config(updated);
        })
        .await;
    }

    if vault_changed {
        refresh_backend_after_external_write(&app, vault_root).await?;
    }

    Ok(result)
}

/// Clones a remote GitHub / GitLab / Forgejo repository into a new local folder, pulls files via
/// `brulion-github` and persists its sync configuration. The window that asked opens the folder as
/// any notebook, with `vault.open`: what is typed in the open one is saved before
/// (`GitHubOpenDialog`).
#[tauri::command]
pub async fn github_clone_as_vault<R: Runtime>(
    app: AppHandle<R>,
    args: GitHubCloneArgs,
) -> Result<GitHubCloneResultDto, String> {
    if GITHUB_SYNC_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Git repository synchronization is already in progress".to_owned());
    }
    let _guard = InFlightGuard(&GITHUB_SYNC_IN_FLIGHT);

    let target_trimmed = args.target_dir.trim().to_string();
    if target_trimmed.is_empty() {
        return Err("Destination folder is required".to_owned());
    }
    let merged_cfg = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        merge_github_config(&integrations.github_config(), args.config)
    };
    validate_github_config(&merged_cfg, true)?;

    let state_dir = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.state_dir().or_else(|| {
            app.path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok()
        })
    };

    let cfg_for_clone = merged_cfg.clone();
    let dir_for_clone = target_trimmed.clone();
    let (pull_res, vault_norm) = tauri::async_runtime::spawn_blocking(move || {
        fs::create_dir_all(&dir_for_clone)
            .map_err(|e| format!("Cannot create destination folder: {e}"))?;
        let (res, _) = run_github_sync_blocking(
            &dir_for_clone,
            &cfg_for_clone,
            state_dir.as_deref(),
            None,
            GitHubSyncMode::Pull,
            None,
        )?;
        let validated = validate_root(&dir_for_clone)?;
        let norm = normalize_root_str(&validated.to_string_lossy());
        Ok::<_, String>((res, norm))
    })
    .await
    .map_err(|e| format!("GitHub clone task failed: {e}"))??;

    if !pull_res.ok {
        return Ok(GitHubCloneResultDto {
            ok: false,
            vault_path: vault_norm,
            pulled_files: pull_res.pulled_files,
            head_sha: pull_res.head_sha,
            message: pull_res.message,
        });
    }

    {
        let state = app.state::<Mutex<IntegrationsState>>();
        let mut integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        let mut persisted = merged_cfg;
        persisted.last_synced_at = current_clock_label();
        if !pull_res.head_sha.is_empty() {
            persisted.last_commit_sha = pull_res.head_sha.clone();
        }
        let _ = integrations.set_github_config(persisted);
    }

    Ok(GitHubCloneResultDto {
        ok: true,
        vault_path: vault_norm,
        pulled_files: pull_res.pulled_files,
        head_sha: pull_res.head_sha,
        message: pull_res.message,
    })
}

/// Returns the persisted CalDAV & ICS configuration (password redacted).
#[tauri::command]
pub async fn caldav_get_config<R: Runtime>(app: AppHandle<R>) -> Result<CalDavConfigDto, String> {
    let state = app.state::<Mutex<IntegrationsState>>();
    let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
    Ok(CalDavConfigDto::from(&integrations.caldav_config()))
}

/// Validates and persists the CalDAV & ICS configuration to `shell-state.json`.
#[tauri::command]
pub async fn caldav_save_config<R: Runtime>(
    app: AppHandle<R>,
    config: SaveCalDavConfigArgs,
) -> Result<CalDavConfigDto, String> {
    let app_for_save = app.clone();
    let dto = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_save.state::<Mutex<IntegrationsState>>();
        let mut integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        let merged = merge_caldav_config(&integrations.caldav_config(), config);
        validate_caldav_config(&merged)?;
        integrations.set_caldav_config(merged.clone())?;
        // Keep the open vault's CalendarStore settings synchronized immediately so newly added
        // writable calendars and VALARM settings take effect even before the next sync.
        let (vault_root, state_dir) = {
            let backend_state = app_for_save.state::<Mutex<AppBackend>>();
            let backend = backend_state.lock().unwrap_or_else(|e| e.into_inner());
            let vault = backend.active_vault_path().map(str::to_owned);
            let sd = caldav_state_dir(&app_for_save, &backend);
            (vault, sd)
        };
        if let Some(root) = vault_root
            && let Ok(vp) = validate_root(&root)
        {
            let norm = normalize_root_str(&vp.to_string_lossy());
            let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
            let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
            let mut vault = Vault::new(&norm, "", fs, clock);
            if vault.open().is_ok() {
                let store_dir = caldav_store_dir(state_dir.as_deref(), &norm, vault.id());
                let folder = store_dir.to_string_lossy().into_owned();
                let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));
                let _ = sync_store_settings_from_config(&mut store, &merged);
            }
        }
        Ok::<_, String>(CalDavConfigDto::from(&merged))
    })
    .await
    .map_err(|e| format!("CalDAV config task failed: {e}"))??;

    if let Some(rt) = app.try_state::<ReminderRuntime>() {
        rt.notify_settings_or_vault_changed(true);
    }
    Ok(dto)
}

/// Resolves the effective CalDAV configuration for `caldav_test_connection` without mutating
/// persisted state. Reuses a stored password only for the tested account (primary or matching
/// `account_id`) and only when the tested `server_url` has a valid HTTP(S) origin matching that
/// account's stored destination origin.
pub fn resolve_caldav_test_config(
    existing: &PersistedCalDavConfig,
    config: Option<SaveCalDavConfigArgs>,
) -> PersistedCalDavConfig {
    match config {
        Some(args) => {
            let test_origin = http_origin(&args.server_url);
            if let Some(acct_id) = args
                .account_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                let prev = existing
                    .extra_accounts
                    .iter()
                    .find(|a| a.id.trim() == acct_id);
                let stored_dest = prev.and_then(|a| {
                    caldav_account_destination(&a.server_url, &a.calendar_url, &a.task_list_url)
                });
                let password = resolve_caldav_password(
                    stored_dest,
                    test_origin,
                    prev.map_or("", |a| a.password.as_str()),
                    args.password,
                    args.clear_password,
                );
                let mut effective = PersistedCalDavConfig {
                    enabled: true,
                    server_url: args.server_url,
                    username: args.username,
                    password,
                    calendar_url: args.calendar_url,
                    task_list_url: args.task_list_url,
                    ..PersistedCalDavConfig::default()
                };
                effective.normalize();
                effective
            } else {
                let stored_dest = caldav_account_destination(
                    &existing.server_url,
                    &existing.calendar_url,
                    &existing.task_list_url,
                );
                let password = resolve_caldav_password(
                    stored_dest,
                    test_origin,
                    &existing.password,
                    args.password.clone(),
                    args.clear_password,
                );
                let mut effective = merge_caldav_config(existing, args);
                effective.password = password;
                effective
            }
        }
        None => {
            let mut effective = existing.clone();
            effective.normalize();
            if http_origin(&effective.server_url).is_none() {
                effective.password.clear();
            }
            effective
        }
    }
}

/// Discovers CalDAV calendars and task lists and validates credentials.
#[tauri::command]
pub async fn caldav_test_connection<R: Runtime>(
    app: AppHandle<R>,
    config: Option<SaveCalDavConfigArgs>,
) -> Result<CalDavTestResultDto, String> {
    let effective = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        let existing = integrations.caldav_config();
        resolve_caldav_test_config(&existing, config)
    };
    tauri::async_runtime::spawn_blocking(move || test_caldav_connection_blocking(&effective))
        .await
        .map_err(|e| format!("CalDAV discovery task failed: {e}"))
}

/// Syncs CalDAV calendars, ICS feeds, and (when enabled) bidirectional tasks against the active
/// vault.
#[tauri::command]
pub async fn caldav_sync_now<R: Runtime>(app: AppHandle<R>) -> Result<CalDavSyncResultDto, String> {
    if CALDAV_SYNC_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("CalDAV synchronization is already in progress".to_owned());
    }
    let _guard = InFlightGuard(&CALDAV_SYNC_IN_FLIGHT);

    let (vault_root, state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let vault = backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?;
        let state_dir = caldav_state_dir(&app, &backend);
        (vault, state_dir)
    };

    let cfg = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        integrations.caldav_config()
    };

    let vault_for_sync = vault_root.clone();
    let (result, vault_changed) = tauri::async_runtime::spawn_blocking(move || {
        run_caldav_sync_blocking(&vault_for_sync, &cfg, state_dir.as_deref())
    })
    .await
    .map_err(|e| format!("CalDAV sync worker task failed: {e}"))??;

    if result.ok {
        let app_for_meta = app.clone();
        let synced_at = current_clock_label();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let state = app_for_meta.state::<Mutex<IntegrationsState>>();
            let mut integrations = state.lock().unwrap_or_else(|e| e.into_inner());
            let mut updated = integrations.caldav_config();
            updated.last_synced_at = synced_at;
            if let Err(e) = integrations.set_caldav_config(updated) {
                log::warn!("cannot persist caldav last sync timestamp: {e}");
            }
        })
        .await;
    }

    if vault_changed {
        refresh_backend_after_external_write(&app, vault_root).await?;
    }
    if let Some(rt) = app.try_state::<ReminderRuntime>() {
        rt.notify_settings_or_vault_changed(true);
    }

    Ok(result)
}

/// Lists expanded external CalDAV & ICS calendar events for `[from_date, to_date]` (inclusive).
#[tauri::command]
pub async fn caldav_list_events<R: Runtime>(
    app: AppHandle<R>,
    from_date: String,
    to_date: String,
) -> Result<CalDavEventListDto, String> {
    let (vault_root, state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let vault = backend.active_vault_path().map(str::to_owned);
        let state_dir = caldav_state_dir(&app, &backend);
        (vault, state_dir)
    };
    let cfg = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        integrations.caldav_config()
    };

    tauri::async_runtime::spawn_blocking(move || {
        // Validate date format even if no vault is open yet.
        let _ = parse_ymd_date(&from_date)?;
        let _ = parse_ymd_date(&to_date)?;
        let Some(root) = vault_root else {
            return Ok(CalDavEventListDto {
                events: Vec::new(),
                calendars: Vec::new(),
            });
        };
        let vault_path = validate_root(&root)?;
        let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
        let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
        let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
        let mut vault = Vault::new(&vault_root_norm, "", fs, clock);
        if vault.open().is_err() {
            return Ok(CalDavEventListDto {
                events: Vec::new(),
                calendars: Vec::new(),
            });
        }
        let store_dir = caldav_store_dir(state_dir.as_deref(), &vault_root_norm, vault.id());
        if !store_dir.exists() && caldav_has_any_sources(&cfg) {
            let folder = store_dir.to_string_lossy().into_owned();
            let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));
            let _ = sync_store_settings_from_config(&mut store, &cfg);
        }
        list_caldav_events_from_store(&store_dir, &from_date, &to_date, &TimeZone::system())
    })
    .await
    .map_err(|e| format!("CalDAV event list task failed: {e}"))?
}

async fn run_caldav_mutation_command<R: Runtime>(
    app: AppHandle<R>,
    intent: EventIntent,
) -> Result<CalDavEventMutationResultDto, String> {
    let (vault_root, state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let vault = backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?;
        let state_dir = caldav_state_dir(&app, &backend);
        (vault, state_dir)
    };
    let cfg = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        integrations.caldav_config()
    };

    let result = tauri::async_runtime::spawn_blocking(move || {
        mutate_caldav_event_blocking(&vault_root, &cfg, state_dir.as_deref(), intent)
    })
    .await
    .map_err(|e| format!("CalDAV event mutation task failed: {e}"))??;

    if let Some(rt) = app.try_state::<ReminderRuntime>() {
        rt.notify_settings_or_vault_changed(true);
    }
    Ok(result)
}

/// Creates a new VEVENT in a writable CalDAV calendar (queued locally + immediate PUT).
#[tauri::command]
pub async fn caldav_create_event<R: Runtime>(
    app: AppHandle<R>,
    event: CalDavCreateEventArgs,
) -> Result<CalDavEventMutationResultDto, String> {
    let intent = build_create_intent(&event)?;
    run_caldav_mutation_command(app, intent).await
}

/// Updates an existing CalDAV event (whole series or single occurrence via `instance`).
#[tauri::command]
pub async fn caldav_update_event<R: Runtime>(
    app: AppHandle<R>,
    event: CalDavUpdateEventArgs,
) -> Result<CalDavEventMutationResultDto, String> {
    let intent = build_update_intent(&event)?;
    run_caldav_mutation_command(app, intent).await
}

/// Deletes a CalDAV event (whole series) or excludes a single occurrence (`EXDATE`) when
/// `instance` is provided.
#[tauri::command]
pub async fn caldav_delete_event<R: Runtime>(
    app: AppHandle<R>,
    event: CalDavDeleteEventArgs,
) -> Result<CalDavEventMutationResultDto, String> {
    let intent = build_delete_intent(&event)?;
    run_caldav_mutation_command(app, intent).await
}

/// Answers a CalDAV invitation (`"accepted"`, `"tentative"`, or `"declined"`) for the whole event
/// or one occurrence.
#[tauri::command]
pub async fn caldav_rsvp_event<R: Runtime>(
    app: AppHandle<R>,
    rsvp: CalDavRsvpEventArgs,
) -> Result<CalDavEventMutationResultDto, String> {
    let intent = build_rsvp_intent(&rsvp)?;
    run_caldav_mutation_command(app, intent).await
}

/// Returns the persisted Syncthing configuration (API key redacted) and `.stignore` presence.
#[tauri::command]
pub async fn syncthing_get_config<R: Runtime>(
    app: AppHandle<R>,
) -> Result<SyncthingConfigDto, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.active_vault_path().map(str::to_owned)
    };
    let cfg = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        integrations.syncthing_config()
    };
    let has_stignore = vault_has_stignore(vault_root.as_deref());
    Ok(SyncthingConfigDto::from_config(&cfg, has_stignore))
}

/// Validates and persists the Syncthing configuration to `shell-state.json`.
#[tauri::command]
pub async fn syncthing_save_config<R: Runtime>(
    app: AppHandle<R>,
    config: SaveSyncthingConfigArgs,
) -> Result<SyncthingConfigDto, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.active_vault_path().map(str::to_owned)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<IntegrationsState>>();
        let mut integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        let merged = merge_syncthing_config(&integrations.syncthing_config(), config);
        validate_syncthing_config(&merged)?;
        integrations.set_syncthing_config(merged.clone())?;
        let has_stignore = vault_has_stignore(vault_root.as_deref());
        Ok::<_, String>(SyncthingConfigDto::from_config(&merged, has_stignore))
    })
    .await
    .map_err(|e| format!("Syncthing config task failed: {e}"))?
}

/// Resolves the effective Syncthing configuration for `syncthing_status` without mutating
/// persisted state. Reuses the stored API key only when `config` targets the same HTTP(S) origin
/// as `existing` (via [`merge_syncthing_config`]), and omits it if `existing` itself has a
/// malformed or non-HTTP(S) `api_url`.
pub fn resolve_syncthing_status_config(
    existing: &PersistedSyncthingConfig,
    config: Option<SaveSyncthingConfigArgs>,
) -> PersistedSyncthingConfig {
    match config {
        Some(args) => merge_syncthing_config(existing, args),
        None => {
            let mut effective = existing.clone();
            effective.normalize();
            if syncthing_api_destination(&effective.api_url).is_none() {
                effective.api_key.clear();
            }
            effective
        }
    }
}

/// Queries live Syncthing daemon and folder sync status via `brulion_sync::syncthing`.
#[tauri::command]
pub async fn syncthing_status<R: Runtime>(
    app: AppHandle<R>,
    config: Option<SaveSyncthingConfigArgs>,
) -> Result<SyncthingStatusDto, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.active_vault_path().map(str::to_owned)
    };
    let effective = {
        let state = app.state::<Mutex<IntegrationsState>>();
        let integrations = state.lock().unwrap_or_else(|e| e.into_inner());
        let existing = integrations.syncthing_config();
        resolve_syncthing_status_config(&existing, config)
    };
    tauri::async_runtime::spawn_blocking(move || {
        query_syncthing_status_blocking(&effective, vault_root.as_deref())
    })
    .await
    .map_err(|e| format!("Syncthing status task failed: {e}"))
}

/// Writes Brulion's recommended `.stignore` template into the active vault root.
#[tauri::command]
pub async fn syncthing_write_stignore<R: Runtime>(
    app: AppHandle<R>,
    overwrite: bool,
) -> Result<SyncthingStignoreResultDto, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?
    };
    tauri::async_runtime::spawn_blocking(move || write_stignore_to_vault(&vault_root, overwrite))
        .await
        .map_err(|e| format!("Syncthing .stignore task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::caldav_sync_message;

    #[test]
    fn caldav_sync_message_has_no_bracketed_plurals() {
        for events in [0, 1, 2, 5, 12, 22] {
            for tasks in [None, Some((0, 0)), Some((3, 1))] {
                for failed in [0, 1, 2, 5] {
                    let text = caldav_sync_message(failed, events, tasks);
                    assert!(!text.contains("(s)"), "{text}");
                }
            }
        }
    }

    #[test]
    fn caldav_sync_message_pluralizes_events_and_failed_sources() {
        assert_eq!(caldav_sync_message(0, 1, None), "Synced 1 calendar event");
        assert_eq!(caldav_sync_message(0, 0, None), "Synced 0 calendar events");
        assert_eq!(
            caldav_sync_message(0, 22, None),
            "Synced 22 calendar events"
        );
        assert_eq!(
            caldav_sync_message(0, 1, Some((3, 1))),
            "Synced 1 event, tasks ↓3 ↑1"
        );
        assert_eq!(
            caldav_sync_message(0, 5, Some((0, 0))),
            "Synced 5 events, tasks ↓0 ↑0"
        );
        assert_eq!(
            caldav_sync_message(1, 9, None),
            "CalDAV sync finished with 1 failed source"
        );
        assert_eq!(
            caldav_sync_message(2, 9, Some((1, 1))),
            "CalDAV sync finished with 2 failed sources"
        );
    }

    use brulion_github::hostaddress::parse_hosted_address;
    use brulion_sync::syncthing::{completion_percent, find_folder_for_path};

    use super::*;

    struct DummyHttp;

    impl Http for DummyHttp {
        fn send(&self, _request: HttpRequest, _done: HttpCallback) -> RequestId {
            RequestId(1)
        }

        fn cancel(&self, _id: RequestId) {}
    }

    struct MockSyncthingTransport {
        vault_path: String,
    }

    impl HttpTransport for MockSyncthingTransport {
        fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
            let resp = if request.url.contains("/rest/config/folders") {
                let body = serde_json::json!([
                    {
                        "id": "brulion-notes",
                        "label": "Brulion Notes",
                        "path": self.vault_path,
                        "paused": false
                    }
                ])
                .to_string()
                .into_bytes();
                TransportResponse {
                    status: 200,
                    body,
                    ..TransportResponse::default()
                }
            } else if request.url.contains("/rest/system/connections") {
                let body = serde_json::json!({
                    "connections": {
                        "DEV-1": { "connected": true },
                        "DEV-2": { "connected": false },
                        "DEV-3": { "connected": true }
                    }
                })
                .to_string()
                .into_bytes();
                TransportResponse {
                    status: 200,
                    body,
                    ..TransportResponse::default()
                }
            } else if request.url.contains("/rest/db/status") {
                let body = serde_json::json!({
                    "state": "syncing",
                    "needFiles": 3,
                    "globalFiles": 42,
                    "needBytes": 2500,
                    "globalBytes": 10000,
                    "errors": 0,
                    "pullErrors": 0
                })
                .to_string()
                .into_bytes();
                TransportResponse {
                    status: 200,
                    body,
                    ..TransportResponse::default()
                }
            } else {
                TransportResponse {
                    status: 404,
                    ..TransportResponse::default()
                }
            };
            done(resp);
        }
    }

    #[test]
    fn dto_and_args_redact_secrets_and_preserve_on_merge() {
        let gh = PersistedGitHubConfig {
            host_kind: GitHostKind::Github,
            api_base_url: String::new(),
            owner: "jan".to_owned(),
            repo: "notes".to_owned(),
            branch: "main".to_owned(),
            subdir: "vault".to_owned(),
            token: "ghp_secret_token_xyz".to_owned(),
            auto_pull_on_open: true,
            commit_author_name: "Jan".to_owned(),
            commit_author_email: "jan@example.org".to_owned(),
            last_synced_at: "14:20".to_owned(),
            last_commit_sha: "0123456789abcdef".to_owned(),
        };
        let gh_dto = GitHubConfigDto::from(&gh);
        assert!(gh_dto.has_token);
        let gh_json = serde_json::to_string(&gh_dto).unwrap();
        assert!(!gh_json.contains("ghp_secret_token_xyz"));
        assert!(gh_json.contains("\"hasToken\":true"));

        let preserved_gh = merge_github_config(
            &gh,
            SaveGitHubConfigArgs {
                host_kind: GitHostKind::Github,
                api_base_url: "https://api.github.com".to_owned(),
                owner: "jan".to_owned(),
                repo: "wiki".to_owned(),
                branch: "main".to_owned(),
                subdir: String::new(),
                token: None,
                clear_token: false,
                auto_pull_on_open: false,
                commit_author_name: String::new(),
                commit_author_email: String::new(),
            },
        );
        assert_eq!(preserved_gh.token, "ghp_secret_token_xyz");
        assert_eq!(preserved_gh.last_commit_sha, "0123456789abcdef");

        let moved_gh = merge_github_config(
            &gh,
            SaveGitHubConfigArgs {
                host_kind: GitHostKind::Gitlab,
                api_base_url: "https://gitlab.example.com".to_owned(),
                owner: "team/sub".to_owned(),
                repo: "wiki".to_owned(),
                branch: "main".to_owned(),
                subdir: String::new(),
                token: None,
                clear_token: false,
                auto_pull_on_open: false,
                commit_author_name: String::new(),
                commit_author_email: String::new(),
            },
        );
        assert!(moved_gh.token.is_empty());
        assert_eq!(moved_gh.last_commit_sha, "0123456789abcdef");

        let cleared_gh = merge_github_config(
            &gh,
            SaveGitHubConfigArgs {
                clear_token: true,
                ..SaveGitHubConfigArgs::default()
            },
        );
        assert!(cleared_gh.token.is_empty());

        let caldav = PersistedCalDavConfig {
            enabled: true,
            server_url: "https://dav.example.org".to_owned(),
            username: "jan".to_owned(),
            password: "caldav-app-password".to_owned(),
            email_addresses: vec!["jan@example.org".to_owned()],
            calendar_url: "https://dav.example.org/calendars/jan/home/".to_owned(),
            task_list_url: "https://dav.example.org/calendars/jan/tasks/".to_owned(),
            ics_feed_urls: vec!["https://example.org/holidays.ics".to_owned()],
            sync_tasks_bidirectional: true,
            alarms_enabled: true,
            extra_accounts: Vec::new(),
            last_synced_at: "14:22".to_owned(),
        };
        let caldav_dto = CalDavConfigDto::from(&caldav);
        let caldav_json = serde_json::to_string(&caldav_dto).unwrap();
        assert!(caldav_dto.has_password);
        assert!(!caldav_json.contains("caldav-app-password"));
        assert!(caldav_json.contains("\"hasPassword\":true"));

        let st = PersistedSyncthingConfig {
            api_url: "http://127.0.0.1:8384".to_owned(),
            api_key: "st-super-secret-key".to_owned(),
            folder_id: "brulion-1".to_owned(),
        };
        let st_dto = SyncthingConfigDto::from_config(&st, true);
        let st_json = serde_json::to_string(&st_dto).unwrap();
        assert!(st_dto.has_api_key);
        assert!(st_dto.has_stignore);
        assert!(!st_json.contains("st-super-secret-key"));
        assert!(st_json.contains("\"hasApiKey\":true"));

        let args_debug = format!(
            "{:?} {:?} {:?}",
            SaveGitHubConfigArgs {
                token: Some("ghp_secret_token_xyz".to_owned()),
                ..SaveGitHubConfigArgs::default()
            },
            SaveCalDavConfigArgs {
                password: Some("caldav-app-password".to_owned()),
                ..SaveCalDavConfigArgs::default()
            },
            SaveSyncthingConfigArgs {
                api_key: Some("st-super-secret-key".to_owned()),
                ..SaveSyncthingConfigArgs::default()
            }
        );
        assert!(!args_debug.contains("ghp_secret_token_xyz"));
        assert!(!args_debug.contains("caldav-app-password"));
        assert!(!args_debug.contains("st-super-secret-key"));
    }

    #[test]
    fn github_gitlab_forgejo_address_parsing_and_host_construction() {
        let gh_addr = parse_hosted_address("https://github.com/jan/notatki/tree/main/notes")
            .expect("github address");
        assert_eq!(gh_addr.kind, Some(HostKind::GitHub));
        assert_eq!(gh_addr.repo, RepoId::new("jan", "notatki"));

        let gl_addr =
            parse_hosted_address("https://gitlab.com/team/sub/notes/-/tree/main").expect("gitlab");
        assert_eq!(gl_addr.kind, Some(HostKind::GitLab));
        assert_eq!(gl_addr.repo, RepoId::new("team/sub", "notes"));

        let cb_addr = parse_hosted_address("https://codeberg.org/jan/notatki/src/branch/main")
            .expect("codeberg");
        assert_eq!(cb_addr.kind, Some(HostKind::Forgejo));
        assert_eq!(cb_addr.repo, RepoId::new("jan", "notatki"));

        let lp = SyncEventLoop::new();
        let http: Rc<dyn Http> = Rc::new(DummyHttp);

        let gh_cfg = PersistedGitHubConfig {
            host_kind: GitHostKind::Github,
            owner: "jan".to_owned(),
            repo: "notatki".to_owned(),
            branch: "main".to_owned(),
            token: "tok".to_owned(),
            ..PersistedGitHubConfig::default()
        };
        assert!(validate_github_config(&gh_cfg, true).is_ok());
        let gh_host = build_git_host_client(&gh_cfg, Rc::clone(&http), lp.post()).unwrap();
        assert!(gh_host.has_token());
        assert!(gh_host.writes_trees());

        let gl_cfg = PersistedGitHubConfig {
            host_kind: GitHostKind::Gitlab,
            api_base_url: "https://git.example.org/api/v4".to_owned(),
            owner: "org/sub".to_owned(),
            repo: "notebook".to_owned(),
            branch: "main".to_owned(),
            ..PersistedGitHubConfig::default()
        };
        assert!(validate_github_config(&gl_cfg, true).is_ok());
        assert_eq!(
            resolve_git_server_url(&gl_cfg).unwrap().to_encoded(),
            "https://git.example.org"
        );
        let gl_host = build_git_host_client(&gl_cfg, Rc::clone(&http), lp.post()).unwrap();
        assert!(!gl_host.writes_trees());

        let fj_cfg = PersistedGitHubConfig {
            host_kind: GitHostKind::Forgejo,
            api_base_url: "https://codeberg.org/api/v1".to_owned(),
            owner: "jan".to_owned(),
            repo: "vault".to_owned(),
            branch: "main".to_owned(),
            ..PersistedGitHubConfig::default()
        };
        assert!(validate_github_config(&fj_cfg, true).is_ok());
        assert_eq!(
            resolve_git_server_url(&fj_cfg).unwrap().to_encoded(),
            "https://codeberg.org"
        );
        let fj_host = build_git_host_client(&fj_cfg, http, lp.post()).unwrap();
        assert!(!fj_host.writes_trees());

        // Reject traversal in subdir and unsupported schemes in API URL.
        let bad_subdir = PersistedGitHubConfig {
            subdir: "../secrets".to_owned(),
            ..gh_cfg.clone()
        };
        assert!(validate_github_config(&bad_subdir, true).is_err());

        let bad_scheme = PersistedGitHubConfig {
            host_kind: GitHostKind::Gitlab,
            api_base_url: "file:///etc/passwd".to_owned(),
            ..gl_cfg
        };
        assert!(validate_github_config(&bad_scheme, true).is_err());
    }

    #[test]
    fn caldav_local_ics_store_parses_and_expands_date_range() {
        let dir = tempfile::tempdir().unwrap();
        let store_dir = dir.path().join("calendars").join("vault-1");
        let folder = store_dir.to_string_lossy().into_owned();
        let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));

        let settings = CalendarSettings {
            accounts: Vec::new(),
            calendars: Vec::new(),
            subscriptions: vec![Subscription {
                id: "s-work".to_owned(),
                url: "https://example.org/work.ics".to_owned(),
                name: "Work Feed".to_owned(),
                visible: true,
                ..Subscription::default()
            }],
        };
        assert!(store.save_settings(&settings));

        let ics: &[u8] = b"BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Brulion//Test//EN\r\n\
X-WR-CALNAME:Work Feed\r\n\
BEGIN:VEVENT\r\n\
UID:evt-standup@example.org\r\n\
DTSTART:20261207T093000Z\r\n\
DTEND:20261207T100000Z\r\n\
RRULE:FREQ=DAILY;COUNT=3\r\n\
SUMMARY:Daily Standup\r\n\
LOCATION:Room 2\r\n\
DESCRIPTION:Sync team priorities\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:evt-holiday@example.org\r\n\
DTSTART;VALUE=DATE:20261210\r\n\
DTEND;VALUE=DATE:20261211\r\n\
SUMMARY:Company Holiday\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:evt-outside@example.org\r\n\
DTSTART;VALUE=DATE:20261225\r\n\
DTEND;VALUE=DATE:20261226\r\n\
SUMMARY:Outside Range\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        assert!(store.save_feed(
            "s-work",
            Some(ics),
            &brulion_caldav::store::FeedMeta {
                events: 3,
                ..Default::default()
            }
        ));

        let listed =
            list_caldav_events_from_store(&store_dir, "2026-12-07", "2026-12-12", &TimeZone::UTC)
                .unwrap();

        // 3 standup occurrences (Dec 7, 8, 9) + 1 all-day holiday (Dec 10); Dec 25 excluded.
        assert_eq!(listed.events.len(), 4);
        assert_eq!(listed.events[0].date, "2026-12-07");
        assert_eq!(listed.events[0].title, "Daily Standup");
        assert_eq!(listed.events[0].start_time.as_deref(), Some("09:30"));
        assert_eq!(listed.events[0].end_time.as_deref(), Some("10:00"));
        assert!(!listed.events[0].all_day);
        assert_eq!(listed.events[0].calendar_name, "Work Feed");
        assert_eq!(listed.events[0].location, "Room 2");
        assert_eq!(listed.events[0].description, "Sync team priorities");

        assert_eq!(listed.events[3].date, "2026-12-10");
        assert_eq!(listed.events[3].title, "Company Holiday");
        assert!(listed.events[3].all_day);
        assert_eq!(listed.events[3].start_time, None);
        assert!(listed.events[3].read_only);
        assert_eq!(listed.calendars.len(), 1);
        assert!(listed.calendars[0].read_only);
    }

    #[test]
    fn caldav_event_crud_rsvp_multi_account_and_valarm_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store_dir = dir.path().join("calendars").join("vault-multi");
        let folder = store_dir.to_string_lossy().into_owned();
        let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));

        let existing = PersistedCalDavConfig {
            enabled: true,
            server_url: "https://personal.example.org".to_owned(),
            username: "jan@personal.example.org".to_owned(),
            password: "primary-secret-password".to_owned(),
            email_addresses: vec!["jan@personal.example.org".to_owned()],
            calendar_url: "https://personal.example.org/cal/jan/home/".to_owned(),
            task_list_url: "https://personal.example.org/cal/jan/tasks/".to_owned(),
            ics_feed_urls: Vec::new(),
            sync_tasks_bidirectional: true,
            alarms_enabled: true,
            extra_accounts: vec![PersistedCalDavAccount {
                id: "work".to_owned(),
                label: "Work".to_owned(),
                enabled: true,
                server_url: "https://work.example.org".to_owned(),
                username: "jan@work.example.org".to_owned(),
                password: "work-secret-password".to_owned(),
                email_addresses: vec!["jan@work.example.org".to_owned()],
                calendar_url: "https://work.example.org/cal/jan/work/".to_owned(),
                calendar_name: "Work Calendar".to_owned(),
                task_list_url: String::new(),
                sync_tasks_bidirectional: false,
                alarms_enabled: true,
            }],
            last_synced_at: String::new(),
        };

        // Password preservation on multi-account merge & Debug redaction.
        let merged = merge_caldav_config(
            &existing,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: existing.server_url.clone(),
                username: existing.username.clone(),
                calendar_url: existing.calendar_url.clone(),
                task_list_url: existing.task_list_url.clone(),
                sync_tasks_bidirectional: true,
                extra_accounts: Some(vec![SaveCalDavAccountArgs {
                    id: "work".to_owned(),
                    label: "Work".to_owned(),
                    enabled: true,
                    server_url: "https://work.example.org".to_owned(),
                    username: "jan@work.example.org".to_owned(),
                    password: None,
                    clear_password: false,
                    email_addresses: vec!["jan@work.example.org".to_owned()],
                    calendar_url: "https://work.example.org/cal/jan/work/".to_owned(),
                    calendar_name: "Work Calendar".to_owned(),
                    task_list_url: String::new(),
                    sync_tasks_bidirectional: false,
                    alarms_enabled: true,
                }]),
                ..SaveCalDavConfigArgs::default()
            },
        );
        assert_eq!(merged.password, "primary-secret-password");
        assert_eq!(merged.extra_accounts.len(), 1);
        assert_eq!(merged.extra_accounts[0].password, "work-secret-password");
        let debug = format!("{merged:?}");
        assert!(!debug.contains("work-secret-password"));
        assert!(!debug.contains("primary-secret-password"));

        let cal_ids = sync_store_settings_from_config(&mut store, &merged).unwrap();
        assert_eq!(cal_ids, vec!["c-events", "c-events-work"]);

        let now = ZonedDateTime::new(
            Timestamp::from_millisecond(1_796_630_400_000).unwrap(),
            TimeZone::UTC,
        );

        // 1. Create recurring event with VALARM (15 min before) and invitee in secondary account.
        let create_intent = build_create_intent(&CalDavCreateEventArgs {
            calendar_id: "c-events-work".to_owned(),
            title: "Sprint Planning".to_owned(),
            date: "2026-12-09".to_owned(),
            end_date: None,
            all_day: false,
            start_time: Some("10:00".to_owned()),
            end_time: Some("11:00".to_owned()),
            location: "Room B".to_owned(),
            description: "Review sprint backlog".to_owned(),
            recurrence_rule: "every day".to_owned(),
            reminder_minutes: Some(15),
            invitees: vec!["ala@work.example.org".to_owned()],
        })
        .unwrap();
        let (cal_id, uid) = apply_caldav_event_intent_in_store(
            &mut store,
            create_intent,
            &TimeZone::UTC,
            now.clone(),
        )
        .unwrap();
        assert_eq!(cal_id, "c-events-work");

        let listed =
            list_caldav_events_from_store(&store_dir, "2026-12-09", "2026-12-11", &TimeZone::UTC)
                .unwrap();
        assert_eq!(listed.calendars.len(), 2);
        assert_eq!(listed.events.len(), 3);
        let first = &listed.events[0];
        assert_eq!(first.uid, uid);
        assert_eq!(first.calendar_id, "c-events-work");
        assert!(!first.read_only);
        assert!(first.recurring);
        assert_eq!(first.reminder_minutes, Some(15));
        assert_eq!(
            first.organizer.as_ref().map(|o| o.address.as_str()),
            Some("jan@work.example.org")
        );
        assert_eq!(first.attendees.len(), 1);
        assert_eq!(first.attendees[0].address, "ala@work.example.org");

        // 2. VALARM alarms are extracted cleanly as ScheduledNotifications.
        let from_zoned = jiff::civil::date(2026, 12, 9)
            .at(9, 0, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap();
        let to_zoned = jiff::civil::date(2026, 12, 9)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap();
        let alarms = collect_caldav_event_alarms(
            &store_dir,
            &from_zoned,
            &to_zoned,
            &TimeZone::UTC,
            UiLocale::English,
        );
        assert_eq!(alarms.len(), 1);
        assert_eq!(alarms[0].title, "Sprint Planning");
        assert_eq!(alarms[0].path, "calendar:2026-12-09");
        assert_eq!(alarms[0].at.time().hour(), 9);
        assert_eq!(alarms[0].at.time().minute(), 45);

        // 3. Edit single occurrence (Dec 10) without mutating Dec 9 or Dec 11.
        let dec10_inst = listed.events[1].instance.clone().expect("occurrence key");
        let update_intent = build_update_intent(&CalDavUpdateEventArgs {
            calendar_id: "c-events-work".to_owned(),
            uid: uid.clone(),
            instance: Some(dec10_inst),
            title: Some("Sprint Planning (Moved)".to_owned()),
            date: None,
            end_date: None,
            all_day: None,
            start_time: Some("14:00".to_owned()),
            end_time: Some("15:00".to_owned()),
            location: None,
            description: None,
            recurrence_rule: None,
            reminder_minutes: None,
            invitees: None,
        })
        .unwrap();
        apply_caldav_event_intent_in_store(&mut store, update_intent, &TimeZone::UTC, now.clone())
            .unwrap();

        let after_edit =
            list_caldav_events_from_store(&store_dir, "2026-12-09", "2026-12-11", &TimeZone::UTC)
                .unwrap();
        assert_eq!(after_edit.events[0].title, "Sprint Planning");
        assert_eq!(after_edit.events[1].title, "Sprint Planning (Moved)");
        assert_eq!(after_edit.events[1].start_time.as_deref(), Some("14:00"));
        assert_eq!(after_edit.events[2].title, "Sprint Planning");

        // 4. Delete single occurrence (Dec 11 via EXDATE).
        let dec11_inst = after_edit.events[2]
            .instance
            .clone()
            .expect("occurrence key");
        let delete_one = build_delete_intent(&CalDavDeleteEventArgs {
            calendar_id: "c-events-work".to_owned(),
            uid: uid.clone(),
            instance: Some(dec11_inst),
        })
        .unwrap();
        apply_caldav_event_intent_in_store(&mut store, delete_one, &TimeZone::UTC, now.clone())
            .unwrap();
        let after_exdate =
            list_caldav_events_from_store(&store_dir, "2026-12-09", "2026-12-11", &TimeZone::UTC)
                .unwrap();
        assert_eq!(after_exdate.events.len(), 2);

        // 5. RSVP to an incoming invitation in the primary calendar.
        let mut primary_state = store.state("c-events");
        let invite_ics = b"BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Test//EN\r\n\
BEGIN:VEVENT\r\n\
UID:invite-1@boss.example.org\r\n\
DTSTART:20261209T150000Z\r\n\
DTEND:20261209T160000Z\r\n\
SUMMARY:Design Review\r\n\
ORGANIZER;CN=Boss:mailto:boss@example.org\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;CN=Jan:mailto:jan@personal.example.org\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
        primary_state.resources.insert(
            "/cal/jan/home/invite-1.ics".to_owned(),
            brulion_caldav::store::Resource {
                etag: "\"e1\"".to_owned(),
                uid: "invite-1@boss.example.org".to_owned(),
                kind: "VEVENT".to_owned(),
                data: invite_ics.to_vec(),
            },
        );
        assert!(store.save_state("c-events", &primary_state));

        let rsvp_intent = build_rsvp_intent(&CalDavRsvpEventArgs {
            calendar_id: "c-events".to_owned(),
            uid: "invite-1@boss.example.org".to_owned(),
            instance: None,
            status: "accepted".to_owned(),
        })
        .unwrap();
        apply_caldav_event_intent_in_store(&mut store, rsvp_intent, &TimeZone::UTC, now).unwrap();

        let after_rsvp =
            list_caldav_events_from_store(&store_dir, "2026-12-09", "2026-12-09", &TimeZone::UTC)
                .unwrap();
        let invite_ev = after_rsvp
            .events
            .iter()
            .find(|e| e.uid == "invite-1@boss.example.org")
            .expect("invite event");
        assert_eq!(invite_ev.my_status.as_deref(), Some("accepted"));
        assert!(!invite_ev.is_organizer);
    }

    #[test]
    fn syncthing_stignore_generation_guard_and_status_helpers() {
        let dir = tempfile::tempdir().unwrap();
        let vault_str = dir.path().to_string_lossy().into_owned();
        assert!(!vault_has_stignore(Some(&vault_str)));

        let first = write_stignore_to_vault(&vault_str, false).unwrap();
        assert!(first.written);
        assert!(!first.already_existed);
        assert!(vault_has_stignore(Some(&vault_str)));

        let stignore_path = dir.path().join(".stignore");
        let original = fs::read_to_string(&stignore_path).unwrap();
        assert!(original.contains("/.trash"));
        assert!(original.contains(".brulion-tmp-*"));

        // Non-overwrite guard refuses to clobber custom edits.
        fs::write(&stignore_path, "// custom\n").unwrap();
        let skipped = write_stignore_to_vault(&vault_str, false).unwrap();
        assert!(!skipped.written);
        assert!(skipped.already_existed);
        assert_eq!(fs::read_to_string(&stignore_path).unwrap(), "// custom\n");

        // Explicit overwrite replaces with template.
        let replaced = write_stignore_to_vault(&vault_str, true).unwrap();
        assert!(replaced.written);
        assert!(replaced.already_existed);
        assert_eq!(
            fs::read_to_string(&stignore_path).unwrap(),
            stignore_template()
        );

        // Path matching and completion percent helpers.
        let folders = vec![
            SyncthingFolder {
                id: "other".to_owned(),
                label: "Other".to_owned(),
                path: "/home/jan/Documents".to_owned(),
                paused: Some(false),
            },
            SyncthingFolder {
                id: "vault-folder".to_owned(),
                label: "Brulion".to_owned(),
                path: "~/Documents/Brulion".to_owned(),
                paused: Some(false),
            },
        ];
        let matched = find_folder_for_path(&folders, "/home/jan/Documents/Brulion", "/home/jan")
            .expect("matching folder");
        assert_eq!(matched.id, "vault-folder");
        assert!((completion_percent(2_500, 10_000) - 75.0).abs() < f64::EPSILON);

        // End-to-end SyncthingClient status + auto-folder-detection + file counts capture.
        let lp = SyncEventLoop::new();
        let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
        let mock_inner: Rc<dyn HttpTransport> = Rc::new(MockSyncthingTransport {
            vault_path: vault_str.clone(),
        });
        let transport: Rc<dyn HttpTransport> = Rc::new(ObservingTransport {
            inner: mock_inner,
            observer: syncthing_counts_observer(Rc::clone(&counts)),
        });
        let cfg = PersistedSyncthingConfig {
            api_url: syncthing_default_url(),
            api_key: "test-key".to_owned(),
            folder_id: String::new(),
        };
        let status =
            query_syncthing_status_with_transport(&cfg, Some(&vault_str), transport, &lp, &counts);
        assert!(status.ok, "{status:?}");
        assert_eq!(status.state, "syncing");
        assert_eq!(status.folder_id, "brulion-notes");
        assert_eq!(status.folder_label, "Brulion Notes");
        assert!((status.completion_percent - 75.0).abs() < f64::EPSILON);
        assert_eq!(status.need_files, 3);
        assert_eq!(status.global_files, 42);
        assert_eq!(status.need_bytes, 2_500);
        assert_eq!(status.global_bytes, 10_000);
        assert_eq!(status.connected_devices, 2);
        assert_eq!(status.errors, 0);
    }
}

/// Offline coverage of the CalDAV, GitHub and Syncthing helpers: a temporary `CalendarStore`,
/// fixed clocks and zones, hand-built reports and transports — no network, no device.
#[cfg(test)]
mod logic_tests {
    use brulion_caldav::store::{CalendarState, EventChangeKind};

    use super::*;

    const POLISH: &str = "Zażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";

    fn warsaw() -> TimeZone {
        TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone")
    }

    fn ts(text: &str) -> Timestamp {
        text.parse().expect("RFC 3339 timestamp")
    }

    fn zoned(y: i16, m: i8, d: i8, h: i8, min: i8, tz: &TimeZone) -> ZonedDateTime {
        jiff::civil::date(y, m, d)
            .at(h, min, 0, 0)
            .to_zoned_datetime(tz.clone())
            .expect("zoned time")
    }

    fn event_entry(id: &str, account: &str) -> CalendarEntry {
        CalendarEntry {
            id: id.to_owned(),
            account: account.to_owned(),
            url: format!("https://dav.example.org/cal/jan/{id}/"),
            name: id.to_owned(),
            show_events: true,
            alarms: true,
            visible: true,
            ..CalendarEntry::default()
        }
    }

    fn account(id: &str, addresses: &[&str]) -> Account {
        Account {
            id: id.to_owned(),
            server: "https://dav.example.org".to_owned(),
            user: "jan".to_owned(),
            name: "Konto główne".to_owned(),
            addresses: addresses.iter().map(|a| (*a).to_owned()).collect(),
            ..Account::default()
        }
    }

    fn settings_of(calendars: Vec<CalendarEntry>, accounts: Vec<Account>) -> CalendarSettings {
        CalendarSettings {
            accounts,
            calendars,
            subscriptions: Vec::new(),
        }
    }

    fn temp_store(settings: &CalendarSettings) -> (tempfile::TempDir, PathBuf, CalendarStore) {
        let dir = tempfile::tempdir().expect("temp dir");
        let store_dir = dir.path().join("calendars").join("vault-ąę");
        let folder = store_dir.to_string_lossy().into_owned();
        let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));
        assert!(store.save_settings(settings));
        (dir, store_dir, store)
    }

    fn create_args(date: &str, title: &str) -> CalDavCreateEventArgs {
        CalDavCreateEventArgs {
            calendar_id: String::new(),
            title: title.to_owned(),
            date: date.to_owned(),
            end_date: None,
            all_day: false,
            start_time: None,
            end_time: None,
            location: String::new(),
            description: String::new(),
            recurrence_rule: String::new(),
            reminder_minutes: None,
            invitees: Vec::new(),
        }
    }

    fn update_args(uid: &str) -> CalDavUpdateEventArgs {
        CalDavUpdateEventArgs {
            calendar_id: "c-events".to_owned(),
            uid: uid.to_owned(),
            instance: None,
            title: None,
            date: None,
            end_date: None,
            all_day: None,
            start_time: None,
            end_time: None,
            location: None,
            description: None,
            recurrence_rule: None,
            reminder_minutes: None,
            invitees: None,
        }
    }

    fn day(y: i16, m: i8, d: i8, time: Option<(i8, i8)>) -> EventMoment {
        EventMoment::Day(DateSpec::new(
            jiff::civil::date(y, m, d),
            time.map(|(h, min)| Time::new(h, min, 0, 0).unwrap()),
        ))
    }

    fn now_utc() -> ZonedDateTime {
        ZonedDateTime::new(ts("2026-03-01T12:00:00Z"), TimeZone::UTC)
    }

    // ---------------------------------------------------------------------------------------
    // resolve_target_calendar
    // ---------------------------------------------------------------------------------------

    #[test]
    fn resolve_target_calendar_falls_back_to_first_writable_event_calendar() {
        let read_only = CalendarEntry {
            read_only: true,
            ..event_entry("c-ro", "a-primary")
        };
        let hidden_tasks = CalendarEntry {
            components: vec!["VTODO".to_owned()],
            show_events: false,
            ..event_entry("c-tasks", "a-primary")
        };
        let settings = settings_of(
            vec![
                read_only,
                hidden_tasks,
                event_entry("c-events", "a-primary"),
                event_entry("c-later", "a-primary"),
            ],
            Vec::new(),
        );
        assert_eq!(
            resolve_target_calendar(&settings, "").unwrap().id,
            "c-events"
        );
        assert_eq!(
            resolve_target_calendar(&settings, "  \t ").unwrap().id,
            "c-events"
        );
    }

    #[test]
    fn resolve_target_calendar_fallback_skips_task_only_calendars_that_show_events() {
        // `showEvents` defaults to true when a store's settings leave it out, so a task list
        // can carry `show_events: true` while holding VTODOs only.
        let task_only = CalendarEntry {
            components: vec!["VTODO".to_owned()],
            ..event_entry("c-tasks", "a-primary")
        };
        let with_events = CalendarEntry {
            components: vec!["VEVENT".to_owned(), "VTODO".to_owned()],
            ..event_entry("c-events", "a-primary")
        };
        let settings = settings_of(vec![task_only, with_events], Vec::new());
        assert_eq!(
            resolve_target_calendar(&settings, "").unwrap().id,
            "c-events"
        );
    }

    #[test]
    fn resolve_target_calendar_explicit_id_wins_and_unknown_ids_fail() {
        let settings = CalendarSettings {
            subscriptions: vec![Subscription {
                id: "s-święta".to_owned(),
                url: "https://example.org/święta.ics".to_owned(),
                ..Subscription::default()
            }],
            ..settings_of(
                vec![
                    event_entry("c-first", "a-primary"),
                    event_entry("c-drugi-łąka", "a-primary"),
                ],
                Vec::new(),
            )
        };
        assert_eq!(
            resolve_target_calendar(&settings, "c-drugi-łąka")
                .unwrap()
                .id,
            "c-drugi-łąka"
        );
        assert_eq!(
            resolve_target_calendar(&settings, "  c-drugi-łąka \n")
                .unwrap()
                .id,
            "c-drugi-łąka"
        );
        assert_eq!(
            resolve_target_calendar(&settings, "c-nieznany").unwrap_err(),
            "CalDAV calendar 'c-nieznany' not found"
        );
        // A subscription is no CalDAV calendar: it cannot be written to.
        assert_eq!(
            resolve_target_calendar(&settings, "s-święta").unwrap_err(),
            "CalDAV calendar 's-święta' not found"
        );
    }

    #[test]
    fn resolve_target_calendar_without_writable_event_calendar_is_an_error() {
        let settings = settings_of(
            vec![
                CalendarEntry {
                    read_only: true,
                    ..event_entry("c-ro", "a-primary")
                },
                CalendarEntry {
                    show_events: false,
                    ..event_entry("c-hidden", "a-primary")
                },
            ],
            Vec::new(),
        );
        assert_eq!(
            resolve_target_calendar(&settings, "").unwrap_err(),
            "No writable CalDAV calendar is configured"
        );
        assert_eq!(
            resolve_target_calendar(&settings_of(Vec::new(), Vec::new()), "").unwrap_err(),
            "No writable CalDAV calendar is configured"
        );
    }

    // ---------------------------------------------------------------------------------------
    // apply_caldav_event_intent_in_store
    // ---------------------------------------------------------------------------------------

    #[test]
    fn apply_intent_refuses_explicit_read_only_and_task_only_calendars_without_queueing() {
        let settings = settings_of(
            vec![
                CalendarEntry {
                    read_only: true,
                    ..event_entry("c-ro", "a-primary")
                },
                CalendarEntry {
                    components: vec!["VTODO".to_owned()],
                    ..event_entry("c-tasks", "a-primary")
                },
                CalendarEntry {
                    show_events: false,
                    ..event_entry("c-hidden", "a-primary")
                },
            ],
            vec![account("a-primary", &["jan@example.org"])],
        );
        let (_dir, _store_dir, mut store) = temp_store(&settings);
        for (id, reason) in [
            (
                "c-ro",
                "The server does not let this account change the calendar",
            ),
            ("c-tasks", "The calendar holds tasks only"),
            ("c-hidden", "The calendar's events are not shown"),
        ] {
            let mut args = create_args("2026-05-04", POLISH);
            args.calendar_id = id.to_owned();
            let intent = build_create_intent(&args).unwrap();
            let err = apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc())
                .unwrap_err();
            assert_eq!(err, reason, "calendar {id}");
            assert_eq!(store.state(id), CalendarState::default(), "calendar {id}");
        }
    }

    #[test]
    fn apply_intent_generates_unique_uids_and_queues_creates_in_the_outbox() {
        let settings = settings_of(
            vec![event_entry("c-events", "a-primary")],
            vec![account("a-primary", &["jan@example.org"])],
        );
        let (_dir, store_dir, mut store) = temp_store(&settings);

        let mut uids = HashSet::new();
        for n in 0..3 {
            let intent = EventIntent {
                kind: IntentKind::Create,
                calendar_id: String::new(),
                uid: "   ".to_owned(),
                patch: EventPatch {
                    title: Some(format!("{POLISH} #{n}")),
                    times: EventTimes {
                        start: Some(day(2026, 5, 4 + n, Some((10, 0)))),
                        ..EventTimes::default()
                    },
                    ..EventPatch::default()
                },
                ..EventIntent::default()
            };
            let (cal, uid) =
                apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc())
                    .unwrap();
            assert_eq!(cal, "c-events");
            let suffix = uid.strip_prefix("brulion-event-").expect("uid prefix");
            assert_eq!(suffix.len(), 16, "{uid}");
            assert!(suffix.chars().all(|c| c.is_ascii_alphanumeric()), "{uid}");
            assert!(uids.insert(uid), "UIDs must be unique");
        }

        let state = store.state("c-events");
        assert_eq!(state.outbox.len(), 3);
        for change in &state.outbox {
            assert_eq!(change.kind, EventChangeKind::Create);
            assert!(uids.contains(&change.uid));
            assert!(
                change.path.starts_with("/cal/jan/c-events/") && change.path.ends_with(".ics"),
                "{}",
                change.path
            );
            assert_eq!(state.resources[&change.path].uid, change.uid);
            assert_eq!(state.resources[&change.path].kind, "VEVENT");
        }

        let listed =
            list_caldav_events_from_store(&store_dir, "2026-05-04", "2026-05-06", &warsaw())
                .unwrap();
        let titles: Vec<&str> = listed.events.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                format!("{POLISH} #0"),
                format!("{POLISH} #1"),
                format!("{POLISH} #2")
            ]
        );
    }

    #[test]
    fn apply_intent_keeps_the_uid_and_polish_fields_of_a_built_create_intent() {
        let settings = settings_of(
            vec![event_entry("c-events", "a-primary")],
            vec![account("a-primary", &["jan@example.org"])],
        );
        let (_dir, store_dir, mut store) = temp_store(&settings);
        let mut args = create_args("2026-06-15", "Spotkanie w Łodzi — żółć");
        args.start_time = Some("17:45".to_owned());
        args.location = "Łódź, ul. Piotrkowska 1".to_owned();
        args.description = "Omówić źródła błędów: ąćęłńóśźż".to_owned();
        let intent = build_create_intent(&args).unwrap();
        let built_uid = intent.uid.clone();
        let (cal, uid) =
            apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc()).unwrap();
        assert_eq!(cal, "c-events");
        assert_eq!(uid, built_uid);

        let listed =
            list_caldav_events_from_store(&store_dir, "2026-06-15", "2026-06-15", &warsaw())
                .unwrap();
        assert_eq!(listed.events.len(), 1);
        let ev = &listed.events[0];
        assert_eq!(ev.uid, uid);
        assert_eq!(ev.title, "Spotkanie w Łodzi — żółć");
        assert_eq!(ev.location, "Łódź, ul. Piotrkowska 1");
        assert_eq!(ev.description, "Omówić źródła błędów: ąćęłńóśźż");
        assert_eq!(ev.start_time.as_deref(), Some("17:45"));
        // No end given: a timed event lasts an hour.
        assert_eq!(ev.end_time.as_deref(), Some("18:45"));
        assert!(!ev.all_day);
        assert_eq!(ev.reminder_minutes, None);
        assert!(ev.organizer.is_none());
    }

    #[test]
    fn apply_intent_fills_default_addresses_from_the_calendars_account() {
        let settings = settings_of(
            vec![
                event_entry("c-events", "a-primary"),
                event_entry("c-bare", "a-bare"),
            ],
            vec![
                account("a-primary", &["jan.kowalski@example.org"]),
                account("a-bare", &[]),
            ],
        );
        let (_dir, store_dir, mut store) = temp_store(&settings);

        let mut args = create_args("2026-07-01", "Narada zespołu");
        args.start_time = Some("08:00".to_owned());
        args.invitees = vec![
            " zofia@example.org ".to_owned(),
            "   ".to_owned(),
            "mailto:łukasz@example.org".to_owned(),
        ];
        let intent = build_create_intent(&args).unwrap();
        assert!(intent.addresses.is_empty());
        apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc()).unwrap();
        let listed =
            list_caldav_events_from_store(&store_dir, "2026-07-01", "2026-07-01", &warsaw())
                .unwrap();
        let ev = &listed.events[0];
        assert_eq!(
            ev.organizer.as_ref().map(|o| o.address.as_str()),
            Some("jan.kowalski@example.org")
        );
        assert!(ev.is_organizer);
        let attendees: Vec<&str> = ev.attendees.iter().map(|a| a.address.as_str()).collect();
        assert_eq!(attendees, vec!["zofia@example.org", "łukasz@example.org"]);

        // Explicit addresses are not replaced by the account's.
        let mut args = create_args("2026-07-02", "Inny organizator");
        args.invitees = vec!["zofia@example.org".to_owned()];
        let mut intent = build_create_intent(&args).unwrap();
        intent.addresses = vec!["sekretariat@example.org".to_owned()];
        apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc()).unwrap();
        let listed =
            list_caldav_events_from_store(&store_dir, "2026-07-02", "2026-07-02", &warsaw())
                .unwrap();
        assert_eq!(
            listed.events[0]
                .organizer
                .as_ref()
                .map(|o| o.address.as_str()),
            Some("sekretariat@example.org")
        );

        // An account without addresses cannot organize invitations.
        let mut args = create_args("2026-07-03", "Bez adresu");
        args.calendar_id = "c-bare".to_owned();
        args.invitees = vec!["zofia@example.org".to_owned()];
        let intent = build_create_intent(&args).unwrap();
        assert_eq!(
            apply_caldav_event_intent_in_store(&mut store, intent, &warsaw(), now_utc())
                .unwrap_err(),
            "The account names no address to invite people with"
        );
        assert!(store.state("c-bare").outbox.is_empty());
    }

    #[test]
    fn apply_intent_handles_change_and_delete_of_known_and_unknown_events() {
        let settings = settings_of(
            vec![event_entry("c-events", "a-primary")],
            vec![account("a-primary", &["jan@example.org"])],
        );
        let (_dir, store_dir, mut store) = temp_store(&settings);

        let unknown = build_update_intent(&update_args("brak-takiego")).unwrap();
        assert_eq!(
            apply_caldav_event_intent_in_store(&mut store, unknown, &warsaw(), now_utc())
                .unwrap_err(),
            "No event of that UID in the calendar"
        );

        let mut args = create_args("2026-08-10", "Wizyta u lekarza");
        args.start_time = Some("11:00".to_owned());
        let (_, uid) = apply_caldav_event_intent_in_store(
            &mut store,
            build_create_intent(&args).unwrap(),
            &warsaw(),
            now_utc(),
        )
        .unwrap();

        let mut change = update_args(&format!("  {uid}  "));
        change.title = Some("Wizyta u lekarza — przełożona".to_owned());
        change.start_time = Some("13:30".to_owned());
        change.end_time = Some("14:15".to_owned());
        change.location = Some("Przychodnia „Zdrój”".to_owned());
        apply_caldav_event_intent_in_store(
            &mut store,
            build_update_intent(&change).unwrap(),
            &warsaw(),
            now_utc(),
        )
        .unwrap();
        let state = store.state("c-events");
        // A change of a create never sent replaces it in the outbox: still one create.
        assert_eq!(state.outbox.len(), 1);
        assert_eq!(state.outbox[0].kind, EventChangeKind::Create);
        let listed =
            list_caldav_events_from_store(&store_dir, "2026-08-10", "2026-08-10", &warsaw())
                .unwrap();
        assert_eq!(listed.events[0].title, "Wizyta u lekarza — przełożona");
        assert_eq!(listed.events[0].start_time.as_deref(), Some("13:30"));
        assert_eq!(listed.events[0].end_time.as_deref(), Some("14:15"));
        assert_eq!(listed.events[0].location, "Przychodnia „Zdrój”");

        let delete = build_delete_intent(&CalDavDeleteEventArgs {
            calendar_id: " c-events ".to_owned(),
            uid: uid.clone(),
            instance: None,
        })
        .unwrap();
        apply_caldav_event_intent_in_store(&mut store, delete, &warsaw(), now_utc()).unwrap();
        // Deleting an event never sent drops both changes.
        let state = store.state("c-events");
        assert!(state.outbox.is_empty());
        assert!(state.resources.is_empty());
        let listed =
            list_caldav_events_from_store(&store_dir, "2026-08-10", "2026-08-10", &warsaw())
                .unwrap();
        assert!(listed.events.is_empty());
    }

    #[test]
    fn apply_intent_deletes_a_synced_event_with_an_if_match_delete() {
        let settings = settings_of(
            vec![event_entry("c-events", "a-primary")],
            vec![account("a-primary", &["jan@example.org"])],
        );
        let (_dir, _store_dir, mut store) = temp_store(&settings);
        let mut state = store.state("c-events");
        state.resources.insert(
            "/cal/jan/c-events/imieniny.ics".to_owned(),
            brulion_caldav::store::Resource {
                etag: "\"etag-ż\"".to_owned(),
                uid: "imieniny@example.org".to_owned(),
                kind: "VEVENT".to_owned(),
                data: "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//T//EN\r\nBEGIN:VEVENT\r\n\
UID:imieniny@example.org\r\nDTSTART;VALUE=DATE:20260919\r\nSUMMARY:Imieniny Grażyny\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n"
                    .as_bytes()
                    .to_vec(),
            },
        );
        assert!(store.save_state("c-events", &state));

        let delete = build_delete_intent(&CalDavDeleteEventArgs {
            calendar_id: String::new(),
            uid: "imieniny@example.org".to_owned(),
            instance: None,
        })
        .unwrap();
        let (cal, uid) =
            apply_caldav_event_intent_in_store(&mut store, delete, &warsaw(), now_utc()).unwrap();
        assert_eq!(
            (cal.as_str(), uid.as_str()),
            ("c-events", "imieniny@example.org")
        );
        let state = store.state("c-events");
        assert_eq!(state.outbox.len(), 1);
        assert_eq!(state.outbox[0].kind, EventChangeKind::Delete);
        assert_eq!(state.outbox[0].path, "/cal/jan/c-events/imieniny.ics");
        assert_eq!(state.outbox[0].if_match, "\"etag-ż\"");
        assert!(state.resources.is_empty());
    }

    // ---------------------------------------------------------------------------------------
    // Intent builders and their parsers
    // ---------------------------------------------------------------------------------------

    #[test]
    fn build_create_intent_defaults_to_nine_oclock_and_keeps_polish_text() {
        for start in [None, Some(String::new()), Some("   ".to_owned())] {
            let mut args = create_args(" 2026-03-29 ", POLISH);
            args.start_time = start.clone();
            args.calendar_id = "  c-events  ".to_owned();
            let intent = build_create_intent(&args).unwrap();
            assert_eq!(intent.kind, IntentKind::Create, "{start:?}");
            assert_eq!(intent.calendar_id, "c-events");
            assert_eq!(intent.patch.title.as_deref(), Some(POLISH));
            assert_eq!(
                intent.patch.times,
                EventTimes {
                    start: Some(day(2026, 3, 29, Some((9, 0)))),
                    end: None,
                    all_day: Some(false),
                },
                "{start:?}"
            );
            assert_eq!(intent.patch.location, None);
            assert_eq!(intent.patch.description, None);
            assert_eq!(intent.patch.rule, None);
            assert_eq!(intent.patch.invitees, None);
            assert_eq!(intent.patch.reminder_minutes, None);
            assert!(intent.uid.starts_with("brulion-event-"));
        }
        let a = build_create_intent(&create_args("2026-03-29", "a")).unwrap();
        let b = build_create_intent(&create_args("2026-03-29", "a")).unwrap();
        assert_ne!(a.uid, b.uid);
    }

    #[test]
    fn build_create_intent_explicit_times_end_and_rules() {
        let mut args = create_args("2026-10-24", "Wyjazd w Bieszczady");
        args.start_time = Some(" 7:05 ".to_owned());
        args.end_date = Some("2026-10-25".to_owned());
        args.end_time = Some("23:59".to_owned());
        args.location = "  Ustrzyki Górne  ".to_owned();
        args.description = "Zabrać śpiwór".to_owned();
        args.recurrence_rule = "co tydzień".to_owned();
        args.reminder_minutes = Some(-1);
        let intent = build_create_intent(&args).unwrap();
        assert_eq!(
            intent.patch.times,
            EventTimes {
                start: Some(day(2026, 10, 24, Some((7, 5)))),
                end: Some(day(2026, 10, 25, Some((23, 59)))),
                all_day: Some(false),
            }
        );
        // Kept as typed (not trimmed) once not blank.
        assert_eq!(intent.patch.location.as_deref(), Some("  Ustrzyki Górne  "));
        assert_eq!(intent.patch.description.as_deref(), Some("Zabrać śpiwór"));
        assert_eq!(intent.patch.rule.as_deref(), Some("co tydzień"));
        assert_eq!(intent.patch.reminder_minutes, Some(-1));

        // An end time alone is a time on the start's day; an end day alone has no time.
        let mut args = create_args("2026-10-24", "x");
        args.end_time = Some("10:30".to_owned());
        assert_eq!(
            build_create_intent(&args).unwrap().patch.times.end,
            Some(EventMoment::Time(Time::new(10, 30, 0, 0).unwrap()))
        );
        let mut args = create_args("2026-10-24", "x");
        args.end_date = Some("2026-10-26".to_owned());
        assert_eq!(
            build_create_intent(&args).unwrap().patch.times.end,
            Some(day(2026, 10, 26, None))
        );
    }

    #[test]
    fn build_create_intent_all_day_drops_times() {
        let mut args = create_args("2026-11-01", "Wszystkich Świętych");
        args.all_day = true;
        args.start_time = Some("10:00".to_owned());
        args.end_time = Some("11:00".to_owned());
        args.end_date = Some("2026-11-02".to_owned());
        let intent = build_create_intent(&args).unwrap();
        assert_eq!(
            intent.patch.times,
            EventTimes {
                start: Some(day(2026, 11, 1, None)),
                end: Some(day(2026, 11, 2, None)),
                all_day: Some(true),
            }
        );
        // Blank (white-space) location and description are left out.
        let mut blank = create_args("2026-11-01", "x");
        blank.location = " \t ".to_owned();
        blank.description = "\n".to_owned();
        blank.recurrence_rule = "  ".to_owned();
        let patch = build_create_intent(&blank).unwrap().patch;
        assert_eq!(
            (patch.location, patch.description, patch.rule),
            (None, None, None)
        );
        // Times are not even parsed for an all-day event.
        let mut args = create_args("2026-11-01", "x");
        args.all_day = true;
        args.start_time = Some("nie-godzina".to_owned());
        args.end_time = Some("99:99".to_owned());
        assert!(build_create_intent(&args).is_ok());
    }

    #[test]
    fn build_create_intent_rejects_malformed_dates_and_times_cleanly() {
        for bad_date in [
            "",
            "   ",
            "2026/03/29",
            "29-03-2026x",
            "2026-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-04-31",
            "2026-03",
            "2026-03-29-01",
            "dwa tysiące",
            "2026-0x-01",
            "99999-01-01",
            "2026-03-29T09:00",
        ] {
            let err = build_create_intent(&create_args(bad_date, "x")).unwrap_err();
            assert!(err.contains("date"), "{bad_date:?}: {err}");
        }
        for bad_time in [
            "24:00",
            "9",
            "09:60",
            "ab:cd",
            "09:00:00",
            "-1:00",
            "12:-5",
            "1200",
            "ąę:óź",
            ":",
        ] {
            let mut args = create_args("2026-03-29", "x");
            args.start_time = Some(bad_time.to_owned());
            let err = build_create_intent(&args).unwrap_err();
            assert!(err.contains("time"), "{bad_time:?}: {err}");
            let mut args = create_args("2026-03-29", "x");
            args.end_time = Some(bad_time.to_owned());
            assert!(build_create_intent(&args).is_err(), "end {bad_time:?}");
        }
        let mut args = create_args("2026-03-29", "x");
        args.end_date = Some("2026-02-30".to_owned());
        assert_eq!(
            build_create_intent(&args).unwrap_err(),
            "Out-of-range date '2026-02-30'"
        );
    }

    #[test]
    fn parse_ymd_date_and_parse_hm_time_messages_and_edges() {
        assert_eq!(
            parse_ymd_date(" 2028-02-29 ").unwrap(),
            jiff::civil::date(2028, 2, 29)
        );
        assert_eq!(
            parse_ymd_date("2026/03/29").unwrap_err(),
            "Invalid date '2026/03/29': expected YYYY-MM-DD"
        );
        assert_eq!(
            parse_ymd_date("rok-03-29").unwrap_err(),
            "Invalid year in date 'rok-03-29'"
        );
        assert_eq!(
            parse_ymd_date("2026-marzec-29").unwrap_err(),
            "Invalid month in date '2026-marzec-29'"
        );
        assert_eq!(
            parse_ymd_date("2026-03-ś").unwrap_err(),
            "Invalid day in date '2026-03-ś'"
        );
        assert_eq!(
            parse_ymd_date("2027-02-29").unwrap_err(),
            "Out-of-range date '2027-02-29'"
        );
        assert_eq!(parse_hm_time(" 00:00 ").unwrap(), Time::midnight());
        assert_eq!(
            parse_hm_time("23:59").unwrap(),
            Time::new(23, 59, 0, 0).unwrap()
        );
        assert_eq!(
            parse_hm_time("9.30").unwrap_err(),
            "Invalid time '9.30': expected HH:MM"
        );
        assert_eq!(
            parse_hm_time("dziewiąta:00").unwrap_err(),
            "Invalid hour in time 'dziewiąta:00'"
        );
        assert_eq!(
            parse_hm_time("09:pół").unwrap_err(),
            "Invalid minute in time '09:pół'"
        );
        assert_eq!(
            parse_hm_time("24:00").unwrap_err(),
            "Out-of-range time '24:00'"
        );
        assert_eq!(
            parse_hm_time("300:00").unwrap_err(),
            "Invalid hour in time '300:00'"
        );
    }

    #[test]
    fn build_update_delete_and_rsvp_intents_parse_their_fields() {
        let mut args = update_args("  uid-ż@example.org ");
        args.calendar_id = " c-events ".to_owned();
        args.date = Some("2026-03-30".to_owned());
        args.start_time = Some("08:15".to_owned());
        args.end_time = Some("09:00".to_owned());
        args.title = Some(POLISH.to_owned());
        args.invitees = Some(vec![" ala@example.org".to_owned(), String::new()]);
        let intent = build_update_intent(&args).unwrap();
        assert_eq!(intent.kind, IntentKind::Change);
        assert_eq!(intent.calendar_id, "c-events");
        assert_eq!(intent.uid, "uid-ż@example.org");
        assert_eq!(intent.patch.title.as_deref(), Some(POLISH));
        assert_eq!(
            intent.patch.times,
            EventTimes {
                start: Some(day(2026, 3, 30, Some((8, 15)))),
                end: Some(EventMoment::Time(Time::new(9, 0, 0, 0).unwrap())),
                all_day: None,
            }
        );
        assert_eq!(
            intent.patch.invitees,
            Some(vec!["ala@example.org".to_owned()])
        );

        // A time alone moves the time; all-day ignores (and does not parse) the times.
        let mut args = update_args("u");
        args.start_time = Some("18:00".to_owned());
        assert_eq!(
            build_update_intent(&args).unwrap().patch.times.start,
            Some(EventMoment::Time(Time::new(18, 0, 0, 0).unwrap()))
        );
        let mut args = update_args("u");
        args.all_day = Some(true);
        args.date = Some("2026-04-01".to_owned());
        args.start_time = Some("zła".to_owned());
        args.end_time = Some("godzina".to_owned());
        let times = build_update_intent(&args).unwrap().patch.times;
        assert_eq!(times.start, Some(day(2026, 4, 1, None)));
        assert_eq!(times.end, None);
        assert_eq!(times.all_day, Some(true));
        assert_eq!(
            build_update_intent(&update_args("u")).unwrap().patch.times,
            EventTimes::default()
        );

        for (field, value) in [("date", "2026-02-30"), ("start", "25:00"), ("end", "x")] {
            let mut args = update_args("u");
            match field {
                "date" => args.date = Some(value.to_owned()),
                "start" => args.start_time = Some(value.to_owned()),
                _ => args.end_time = Some(value.to_owned()),
            }
            assert!(build_update_intent(&args).is_err(), "{field}={value}");
        }
        let mut args = update_args("u");
        args.instance = Some("nie-data".to_owned());
        assert_eq!(
            build_update_intent(&args).unwrap_err(),
            "Invalid recurrence instance key 'nie-data'"
        );
        let mut args = update_args("u");
        args.instance = Some("20260329T090000@Europe/Warsaw".to_owned());
        let instance = build_update_intent(&args)
            .unwrap()
            .instance
            .expect("instance");
        assert_eq!(instance_text(&instance), "20260329T090000@Europe/Warsaw");

        let delete = build_delete_intent(&CalDavDeleteEventArgs {
            calendar_id: " c ".to_owned(),
            uid: " u ".to_owned(),
            instance: Some("  ".to_owned()),
        })
        .unwrap();
        assert_eq!(delete.kind, IntentKind::Delete);
        assert_eq!(
            (delete.calendar_id.as_str(), delete.uid.as_str()),
            ("c", "u")
        );
        assert!(delete.instance.is_none());
        assert!(
            build_delete_intent(&CalDavDeleteEventArgs {
                calendar_id: "c".to_owned(),
                uid: "u".to_owned(),
                instance: Some("wczoraj".to_owned()),
            })
            .is_err()
        );

        for (raw, want) in [
            ("accepted", Participation::Accepted),
            (" ACCEPT ", Participation::Accepted),
            ("maybe", Participation::Tentative),
            ("Tentative", Participation::Tentative),
            ("DECLINE", Participation::Declined),
            ("declined", Participation::Declined),
        ] {
            let rsvp = build_rsvp_intent(&CalDavRsvpEventArgs {
                calendar_id: "c".to_owned(),
                uid: "u".to_owned(),
                instance: None,
                status: raw.to_owned(),
            })
            .unwrap();
            assert_eq!(rsvp.kind, IntentKind::Answer);
            assert_eq!(rsvp.answer, Some(want), "{raw}");
        }
        for raw in ["needsAction", "", "tak", "przyjęte", "delegated"] {
            let err = build_rsvp_intent(&CalDavRsvpEventArgs {
                calendar_id: "c".to_owned(),
                uid: "u".to_owned(),
                instance: None,
                status: raw.to_owned(),
            })
            .unwrap_err();
            assert!(err.starts_with("Unsupported RSVP status"), "{raw}: {err}");
        }
        assert_eq!(
            participation_to_str(Participation::NeedsAction),
            "needsAction"
        );
        assert_eq!(participation_to_str(Participation::Delegated), "delegated");
        assert_eq!(participation_to_str(Participation::Tentative), "tentative");
    }

    // ---------------------------------------------------------------------------------------
    // collect_caldav_event_alarms across Europe/Warsaw's DST changes
    // ---------------------------------------------------------------------------------------

    fn alarm_store() -> (tempfile::TempDir, PathBuf, CalendarStore) {
        temp_store(&settings_of(
            vec![
                event_entry("c-events", "a-primary"),
                CalendarEntry {
                    alarms: false,
                    ..event_entry("c-quiet", "a-primary")
                },
            ],
            vec![account("a-primary", &["jan@example.org"])],
        ))
    }

    fn add_event(
        store: &mut CalendarStore,
        calendar: &str,
        date: &str,
        start: &str,
        title: &str,
        reminder: i32,
        rule: &str,
    ) -> String {
        let mut args = create_args(date, title);
        args.calendar_id = calendar.to_owned();
        args.start_time = Some(start.to_owned());
        args.reminder_minutes = Some(reminder);
        args.recurrence_rule = rule.to_owned();
        let intent = build_create_intent(&args).unwrap();
        apply_caldav_event_intent_in_store(store, intent, &warsaw(), now_utc())
            .unwrap()
            .1
    }

    #[test]
    fn caldav_alarms_ring_at_the_right_instant_across_spring_forward() {
        let tz = warsaw();
        let (_dir, store_dir, mut store) = alarm_store();
        // 03:30 CEST on 2026-03-29 is 01:30Z; an hour before is 00:30Z = 01:30 CET (02:30 never
        // happens that night).
        add_event(
            &mut store,
            "c-events",
            "2026-03-29",
            "03:30",
            "Pobudka po zmianie czasu",
            60,
            "",
        );
        // Daily 09:00 across the change: 08:45 wall-clock every day, its UTC hour shifting.
        add_event(
            &mut store,
            "c-events",
            "2026-03-28",
            "09:00",
            "Codzienna kawa ☕ — źdźbło",
            15,
            "every day",
        );
        // Calendars with alarms off ring nothing.
        add_event(&mut store, "c-quiet", "2026-03-29", "10:00", "Cicho", 5, "");

        let alarms = collect_caldav_event_alarms(
            &store_dir,
            &zoned(2026, 3, 28, 0, 0, &tz),
            &zoned(2026, 3, 30, 23, 59, &tz),
            &tz,
            UiLocale::Polish,
        );
        let got: Vec<(Timestamp, String, String, (i8, i8))> = alarms
            .iter()
            .map(|a| {
                (
                    a.at.timestamp(),
                    a.title.clone(),
                    a.path.clone(),
                    (a.at.hour(), a.at.minute()),
                )
            })
            .collect();
        let kawa = "Codzienna kawa ☕ — źdźbło".to_owned();
        assert_eq!(
            got,
            vec![
                (
                    ts("2026-03-28T07:45:00Z"),
                    kawa.clone(),
                    "calendar:2026-03-28".to_owned(),
                    (8, 45)
                ),
                (
                    ts("2026-03-29T00:30:00Z"),
                    "Pobudka po zmianie czasu".to_owned(),
                    "calendar:2026-03-29".to_owned(),
                    (1, 30)
                ),
                (
                    ts("2026-03-29T06:45:00Z"),
                    kawa.clone(),
                    "calendar:2026-03-29".to_owned(),
                    (8, 45)
                ),
                (
                    ts("2026-03-30T06:45:00Z"),
                    kawa,
                    "calendar:2026-03-30".to_owned(),
                    (8, 45)
                ),
            ]
        );
        assert!(alarms.iter().all(|a| a.at.time_zone() == &tz));
    }

    #[test]
    fn caldav_alarms_ring_at_the_right_instant_across_fall_back() {
        let tz = warsaw();
        let (_dir, store_dir, mut store) = alarm_store();
        // 03:30 CET on 2026-10-25 is 02:30Z. 120 min before is 00:30Z (02:30 CEST, the first
        // 02:30); 60 min before is 01:30Z (02:30 CET, the second 02:30), not the first.
        add_event(
            &mut store,
            "c-events",
            "2026-10-25",
            "03:30",
            "Zmiana czasu — godzina",
            60,
            "",
        );
        add_event(
            &mut store,
            "c-events",
            "2026-10-25",
            "03:30",
            "Zmiana czasu — dwie godziny",
            120,
            "",
        );
        add_event(
            &mut store,
            "c-events",
            "2026-10-24",
            "09:00",
            "Spacer w Żelazowej Woli",
            30,
            "every day",
        );

        let alarms = collect_caldav_event_alarms(
            &store_dir,
            &zoned(2026, 10, 24, 0, 0, &tz),
            &zoned(2026, 10, 26, 12, 0, &tz),
            &tz,
            UiLocale::Polish,
        );
        let mut got: Vec<(Timestamp, &str)> = alarms
            .iter()
            .map(|a| (a.at.timestamp(), a.title.as_str()))
            .collect();
        // Alarms at one instant are ordered by their (hashed) ids: compare by title instead.
        got.sort();
        assert_eq!(
            got,
            vec![
                (ts("2026-10-24T06:30:00Z"), "Spacer w Żelazowej Woli"),
                (ts("2026-10-25T00:30:00Z"), "Zmiana czasu — dwie godziny"),
                (ts("2026-10-25T01:30:00Z"), "Zmiana czasu — godzina"),
                (ts("2026-10-25T07:30:00Z"), "Spacer w Żelazowej Woli"),
                (ts("2026-10-26T07:30:00Z"), "Spacer w Żelazowej Woli"),
            ]
        );
        // Every walk alarm is at 08:30 wall-clock, the DST change notwithstanding.
        for a in alarms.iter().filter(|a| a.title.starts_with("Spacer")) {
            assert_eq!((a.at.hour(), a.at.minute()), (8, 30), "{}", a.at);
        }
    }

    #[test]
    fn caldav_alarms_respect_the_window_and_a_missing_store() {
        let tz = warsaw();
        let (dir, store_dir, mut store) = alarm_store();
        add_event(
            &mut store,
            "c-events",
            "2026-03-29",
            "12:00",
            "Obiad u babci",
            10,
            "",
        );

        // Inclusive at both ends: 11:50 local.
        let at = zoned(2026, 3, 29, 11, 50, &tz);
        let exact = collect_caldav_event_alarms(&store_dir, &at, &at, &tz, UiLocale::Polish);
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].title, "Obiad u babci");
        assert_eq!(exact[0].at.timestamp(), ts("2026-03-29T09:50:00Z"));
        // The window before and after the alarm holds nothing (the event itself is no alarm).
        let before = collect_caldav_event_alarms(
            &store_dir,
            &zoned(2026, 3, 29, 0, 0, &tz),
            &zoned(2026, 3, 29, 11, 49, &tz),
            &tz,
            UiLocale::Polish,
        );
        assert!(before.is_empty());
        let after = collect_caldav_event_alarms(
            &store_dir,
            &zoned(2026, 3, 29, 11, 51, &tz),
            &zoned(2026, 3, 29, 23, 0, &tz),
            &tz,
            UiLocale::Polish,
        );
        assert!(after.is_empty());

        // Without a store folder there is nothing (and nothing is created).
        let missing = dir.path().join("brak-katalogu-ąę");
        assert!(collect_caldav_event_alarms(&missing, &at, &at, &tz, UiLocale::Polish).is_empty());
        assert!(!missing.exists());
    }

    #[test]
    fn caldav_alarms_of_utc_feed_events_land_on_local_wall_clock() {
        // An ICS subscription with UTC times and a VALARM: rung in Warsaw time on both sides of
        // the spring change.
        let tz = warsaw();
        let dir = tempfile::tempdir().unwrap();
        let store_dir = dir.path().join("calendars").join("feed");
        let mut store = CalendarStore::new(&store_dir.to_string_lossy(), Rc::new(StdFiles));
        assert!(store.save_settings(&CalendarSettings {
            subscriptions: vec![Subscription {
                id: "s-feed".to_owned(),
                url: "https://example.org/święta.ics".to_owned(),
                name: "Święta".to_owned(),
                visible: true,
                alarms: true,
                ..Subscription::default()
            }],
            ..CalendarSettings::default()
        }));
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//T//EN\r\n\
BEGIN:VEVENT\r\nUID:feed-1@example.org\r\nDTSTART:20260328T090000Z\r\n\
DTEND:20260328T100000Z\r\nRRULE:FREQ=DAILY;COUNT=2\r\nSUMMARY:Wielkanocne porządki\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:x\r\nTRIGGER:-PT30M\r\nEND:VALARM\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        assert!(store.save_feed(
            "s-feed",
            Some(ics.as_bytes()),
            &brulion_caldav::store::FeedMeta::default()
        ));
        let alarms = collect_caldav_event_alarms(
            &store_dir,
            &zoned(2026, 3, 28, 0, 0, &tz),
            &zoned(2026, 3, 30, 0, 0, &tz),
            &tz,
            UiLocale::Polish,
        );
        let got: Vec<(Timestamp, (i8, i8), &str)> = alarms
            .iter()
            .map(|a| {
                (
                    a.at.timestamp(),
                    (a.at.hour(), a.at.minute()),
                    a.title.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (ts("2026-03-28T08:30:00Z"), (9, 30), "Wielkanocne porządki"),
                (ts("2026-03-29T08:30:00Z"), (10, 30), "Wielkanocne porządki"),
            ]
        );
    }

    // ---------------------------------------------------------------------------------------
    // GitHub / GitLab / Forgejo helpers
    // ---------------------------------------------------------------------------------------

    fn gh_error(code: GitHubErrorCode, status: i32, message: &str) -> GitHubError {
        GitHubError {
            code,
            status,
            message: message.to_owned(),
            ..GitHubError::default()
        }
    }

    #[test]
    fn format_github_error_maps_every_code_to_a_readable_message() {
        use GitHubErrorCode as C;
        let cases = [
            (
                C::Auth,
                401,
                "x",
                "Authentication failed (401): check your personal access token",
            ),
            (
                C::Forbidden,
                403,
                "x",
                "Access denied (403): token lacks repository permissions",
            ),
            (
                C::RateLimited,
                429,
                "x",
                "API rate limit exceeded — please wait and try again",
            ),
            (
                C::NotFound,
                404,
                "x",
                "Repository or branch not found (404): verify owner, repository, branch, and token access",
            ),
            (
                C::EmptyRepository,
                409,
                "x",
                "Repository is empty (no commits yet)",
            ),
            (C::Timeout, 0, "x", "Connection timed out"),
            (C::Network, 0, "", "Network error: unable to reach Git host"),
            (
                C::Network,
                0,
                "DNS: brak hosta żółw.example",
                "Network error: DNS: brak hosta żółw.example",
            ),
            (C::Server, 502, "", "Git host error (HTTP 502)"),
            (
                C::Validation,
                422,
                "Gałąź już istnieje",
                "Gałąź już istnieje",
            ),
            (C::Conflict, 409, "", "Git host error (HTTP 409)"),
        ];
        for (code, status, message, want) in cases {
            assert_eq!(
                format_github_error(&gh_error(code, status, message)),
                want,
                "{code:?}"
            );
        }
    }

    #[test]
    fn format_github_refusal_explains_every_known_reason_and_echoes_unknown_ones() {
        let known = [
            "no-token",
            "read-only",
            "conflicts",
            "pull-incomplete",
            "local-empty",
            "remote-empty",
            "busy",
            "not-linked",
            "vault-unavailable",
        ];
        let mut texts = HashSet::new();
        for reason in known {
            let text = format_github_refusal(reason);
            assert!(!text.starts_with("Repository sync refused:"), "{reason}");
            assert!(texts.insert(text), "{reason} shares its text");
        }
        assert_eq!(
            format_github_refusal("no-token"),
            "A personal access token is required to commit or push changes"
        );
        assert_eq!(
            format_github_refusal("remote-empty"),
            "Safety guard stopped pull because the remote branch folder appears empty"
        );
        assert_eq!(
            format_github_refusal("zajęte-ąę"),
            "Repository sync refused: zajęte-ąę"
        );
        assert_eq!(format_github_refusal(""), "Repository sync refused: ");
    }

    #[test]
    fn summarize_pull_report_counts_files_and_picks_the_message() {
        let clean = PullReport {
            commit: "abc123".to_owned(),
            downloaded: 2,
            merged: 1,
            deleted_local: 1,
            renamed: 1,
            kept: 40,
            ..PullReport::default()
        };
        let dto = summarize_pull_report(&clean, "fallback");
        assert!(dto.ok);
        assert_eq!(dto.pulled_files, 5);
        assert_eq!(dto.pushed_files, 0);
        assert_eq!(dto.head_sha, "abc123");
        assert_eq!(dto.message, "Pulled 5 file(s)");
        assert_eq!(dto.proposal_url, None);

        // Negative counters never subtract; an empty commit falls back to the known head.
        let odd = PullReport {
            downloaded: -3,
            merged: 2,
            up_to_date: false,
            ..PullReport::default()
        };
        let dto = summarize_pull_report(&odd, "head-ż");
        assert_eq!(dto.pulled_files, 2);
        assert_eq!(dto.head_sha, "head-ż");

        let up_to_date = PullReport {
            up_to_date: true,
            ..PullReport::default()
        };
        assert_eq!(
            summarize_pull_report(&up_to_date, "h").message,
            "Already up to date"
        );
        // "Up to date" with files written (a first pull of the head) still reports them.
        let first_pull = PullReport {
            up_to_date: true,
            downloaded: 2,
            ..PullReport::default()
        };
        assert_eq!(
            summarize_pull_report(&first_pull, "h").message,
            "Pulled 2 file(s)"
        );
        let empty = PullReport {
            empty_repository: true,
            ..PullReport::default()
        };
        assert_eq!(
            summarize_pull_report(&empty, "h").message,
            "Remote repository is empty"
        );

        let conflicted = PullReport {
            downloaded: 1,
            conflicts: vec![
                "Notatki/żółw.md".to_owned(),
                "Dziennik/2026-03-29.md".to_owned(),
            ],
            up_to_date: true,
            ..PullReport::default()
        };
        let dto = summarize_pull_report(&conflicted, "h");
        assert!(dto.ok);
        assert_eq!(dto.message, "Pulled 1 file(s) with 2 conflict(s)");
        assert_eq!(dto.conflicts, conflicted.conflicts);

        let file_errors = PullReport {
            downloaded: 1,
            errors: vec![brulion_github::reposync::FileProblem {
                path: "Zdjęcia/łąka.png".to_owned(),
                code: "write-failed".to_owned(),
                message: "disk full".to_owned(),
            }],
            ..PullReport::default()
        };
        let dto = summarize_pull_report(&file_errors, "h");
        assert!(!dto.ok);
        assert_eq!(dto.message, "Pull finished with 1 file error(s): disk full");

        let refused = PullReport {
            refused: "remote-empty".to_owned(),
            downloaded: 3,
            ..PullReport::default()
        };
        let dto = summarize_pull_report(&refused, "h");
        assert!(!dto.ok);
        assert_eq!(dto.pulled_files, 3);
        assert_eq!(dto.message, format_github_refusal("remote-empty"));

        // An error outranks a refusal.
        let errored = PullReport {
            refused: "busy".to_owned(),
            error: gh_error(GitHubErrorCode::Auth, 401, ""),
            ..PullReport::default()
        };
        assert_eq!(
            summarize_pull_report(&errored, "h").message,
            format_github_error(&errored.error)
        );
    }

    #[test]
    fn summarize_commit_report_merges_pull_and_push_results() {
        let synced = CommitReport {
            pull: PullReport {
                commit: "pull-sha".to_owned(),
                downloaded: 2,
                conflicts: vec!["a.md".to_owned()],
                ..PullReport::default()
            },
            commit: "push-sha".to_owned(),
            committed: vec![
                "Notatki/ćma.md".to_owned(),
                "b.md".to_owned(),
                "c.md".to_owned(),
            ],
            conflicts_pending: vec!["a.md".to_owned(), "Notatki/źrebię.md".to_owned()],
            ..CommitReport::default()
        };
        let dto = summarize_commit_report(&synced, "fallback");
        assert!(dto.ok);
        assert_eq!((dto.pulled_files, dto.pushed_files), (2, 3));
        assert_eq!(dto.head_sha, "push-sha");
        assert_eq!(dto.message, "Synced (↓2 ↑3)");
        assert_eq!(
            dto.conflicts,
            vec!["a.md".to_owned(), "Notatki/źrebię.md".to_owned()]
        );

        let pulled_only = CommitReport {
            pull: PullReport {
                commit: "pull-sha".to_owned(),
                merged: 4,
                ..PullReport::default()
            },
            nothing_to_commit: true,
            ..CommitReport::default()
        };
        let dto = summarize_commit_report(&pulled_only, "fallback");
        assert_eq!(dto.head_sha, "pull-sha");
        assert_eq!(dto.message, "Pulled 4 file(s); no local changes to push");

        let idle = CommitReport {
            nothing_to_commit: true,
            ..CommitReport::default()
        };
        let dto = summarize_commit_report(&idle, "fallback");
        assert_eq!(dto.head_sha, "fallback");
        assert_eq!(dto.message, "Already up to date");

        let proposed = CommitReport {
            committed: vec!["x.md".to_owned()],
            proposal: Some(brulion_github::reposync::Proposal {
                url: QUrl::new("https://github.com/jan/notatki/pull/7"),
                ..brulion_github::reposync::Proposal::default()
            }),
            ..CommitReport::default()
        };
        let dto = summarize_commit_report(&proposed, "h");
        assert_eq!(
            dto.proposal_url.as_deref(),
            Some("https://github.com/jan/notatki/pull/7")
        );
        assert_eq!(
            dto.message,
            "Proposal created (1 file(s)): https://github.com/jan/notatki/pull/7"
        );
        let no_url = CommitReport {
            proposal: Some(brulion_github::reposync::Proposal::default()),
            nothing_to_commit: true,
            ..CommitReport::default()
        };
        assert_eq!(summarize_commit_report(&no_url, "h").proposal_url, None);

        // Failure precedence: own error, own refusal, the pull's error, the pull's refusal.
        let mut failed = CommitReport {
            error: gh_error(GitHubErrorCode::Forbidden, 403, ""),
            refused: "read-only".to_owned(),
            pull: PullReport {
                error: gh_error(GitHubErrorCode::Timeout, 0, ""),
                refused: "busy".to_owned(),
                ..PullReport::default()
            },
            ..CommitReport::default()
        };
        let messages = [
            format_github_error(&failed.error),
            format_github_refusal("read-only"),
            format_github_error(&failed.pull.error),
            format_github_refusal("busy"),
        ];
        for (step, want) in messages.iter().enumerate() {
            let dto = summarize_commit_report(&failed, "h");
            assert!(!dto.ok, "step {step}");
            assert_eq!(&dto.message, want, "step {step}");
            match step {
                0 => failed.error = GitHubError::default(),
                1 => failed.refused.clear(),
                2 => failed.pull.error = GitHubError::default(),
                _ => {}
            }
        }
    }

    #[test]
    fn validate_http_url_accepts_http_and_rejects_other_schemes() {
        assert_eq!(
            validate_http_url("  https://dav.example.org/remote.php/// ", "X").unwrap(),
            "https://dav.example.org/remote.php"
        );
        assert_eq!(
            validate_http_url("dav.example.org/cal", "X").unwrap(),
            "https://dav.example.org/cal"
        );
        assert_eq!(
            validate_http_url("//dav.example.org", "X").unwrap(),
            "https://dav.example.org"
        );
        assert_eq!(
            validate_http_url("http://127.0.0.1:8384/", "X").unwrap(),
            "http://127.0.0.1:8384"
        );
        assert_eq!(
            validate_http_url("https://zażółć.example.pl/kalendarz", "X").unwrap(),
            "https://zażółć.example.pl/kalendarz"
        );
        assert_eq!(
            validate_http_url("   ", "Adres").unwrap_err(),
            "Adres is required"
        );
        for bad in [
            "file:/etc/passwd",
            "FTP:host",
            "javascript:alert(1)",
            "data:text/html,x",
        ] {
            assert_eq!(
                validate_http_url(bad, "Adres").unwrap_err(),
                "Adres: only https:// and http:// URLs are allowed",
                "{bad}"
            );
        }
        for bad in [
            "file:///etc/passwd",
            "ftp://example.org",
            "ws://example.org",
        ] {
            assert!(
                validate_http_url(bad, "Adres")
                    .unwrap_err()
                    .starts_with("Unsupported URL scheme"),
                "{bad}"
            );
        }
        assert!(validate_http_url("https://", "Adres").is_err());
        assert!(
            validate_http_url("https://exa mple.org", "Adres")
                .unwrap_err()
                .starts_with("Invalid Adres")
        );
    }

    fn gh_cfg(kind: GitHostKind, api: &str, owner: &str, repo: &str) -> PersistedGitHubConfig {
        PersistedGitHubConfig {
            host_kind: kind,
            api_base_url: api.to_owned(),
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            branch: "main".to_owned(),
            ..PersistedGitHubConfig::default()
        }
    }

    #[test]
    fn resolve_git_server_url_strips_api_prefixes_and_defaults_per_host() {
        let url = |cfg: &PersistedGitHubConfig| resolve_git_server_url(cfg).map(|u| u.to_encoded());
        assert_eq!(
            url(&gh_cfg(GitHostKind::Github, "", "jan", "r")).unwrap(),
            "https://github.com"
        );
        // GitHub ignores a (valid) custom address but still refuses a bad one.
        assert_eq!(
            url(&gh_cfg(
                GitHostKind::Github,
                "https://ghe.example.org/api/v3",
                "jan",
                "r"
            ))
            .unwrap(),
            "https://github.com"
        );
        assert!(url(&gh_cfg(GitHostKind::Github, "ftp://x", "jan", "r")).is_err());
        assert_eq!(
            url(&gh_cfg(GitHostKind::Gitlab, "", "jan", "r")).unwrap(),
            "https://gitlab.com"
        );
        assert_eq!(
            url(&gh_cfg(GitHostKind::Forgejo, "", "jan", "r")).unwrap(),
            "https://codeberg.org"
        );
        assert_eq!(
            url(&gh_cfg(
                GitHostKind::Gitlab,
                "git.example.org/api/v4/",
                "jan",
                "r"
            ))
            .unwrap(),
            "https://git.example.org"
        );
        assert_eq!(
            url(&gh_cfg(
                GitHostKind::Forgejo,
                "https://forgejo.example.org/sub/api/v1",
                "jan",
                "r"
            ))
            .unwrap(),
            "https://forgejo.example.org/sub"
        );
        // The other host's prefix is not stripped.
        assert_eq!(
            url(&gh_cfg(
                GitHostKind::Gitlab,
                "https://git.example.org/api/v1",
                "jan",
                "r"
            ))
            .unwrap(),
            "https://git.example.org/api/v1"
        );
        assert!(
            url(&gh_cfg(
                GitHostKind::Forgejo,
                "javascript:alert(1)",
                "jan",
                "r"
            ))
            .is_err()
        );
    }

    #[test]
    fn validate_github_config_checks_names_per_host() {
        let ok = |cfg: PersistedGitHubConfig| validate_github_config(&cfg, true);
        assert!(validate_github_config(&gh_cfg(GitHostKind::Github, "", "", ""), false).is_ok());
        assert_eq!(
            ok(gh_cfg(GitHostKind::Github, "", "", "notatki")).unwrap_err(),
            "Repository owner / namespace is required"
        );
        assert_eq!(
            ok(gh_cfg(GitHostKind::Github, "", "jan", "  ")).unwrap_err(),
            "Repository name is required"
        );
        // Not required, yet half filled in: still checked.
        assert_eq!(
            validate_github_config(&gh_cfg(GitHostKind::Github, "", "jan", ""), false).unwrap_err(),
            "Repository name is required"
        );
        assert_eq!(
            ok(gh_cfg(GitHostKind::Github, "", "jan kowalski", "r")).unwrap_err(),
            "Invalid GitHub owner name"
        );
        assert_eq!(
            ok(gh_cfg(GitHostKind::Github, "", "jan", "notatki/x")).unwrap_err(),
            "Invalid GitHub repository name"
        );
        assert!(
            ok(gh_cfg(
                GitHostKind::Gitlab,
                "",
                "grupa/podgrupa/zespół",
                "notatki"
            ))
            .is_ok()
        );
        for owner in ["grupa//x", "grupa/../x", "grupa/./x", "grupa\\x"] {
            assert_eq!(
                ok(gh_cfg(GitHostKind::Gitlab, "", owner, "r")).unwrap_err(),
                "Invalid GitLab group/owner path",
                "{owner}"
            );
        }
        for repo in ["a/b", "a\\b", ".", ".."] {
            assert_eq!(
                ok(gh_cfg(GitHostKind::Gitlab, "", "g", repo)).unwrap_err(),
                "Invalid GitLab repository name",
                "{repo}"
            );
            assert_eq!(
                ok(gh_cfg(GitHostKind::Forgejo, "", "g", repo)).unwrap_err(),
                "Invalid Forgejo/Codeberg repository name",
                "{repo}"
            );
        }
        for owner in ["a/b", "a\\b", ".", ".."] {
            assert_eq!(
                ok(gh_cfg(GitHostKind::Forgejo, "", owner, "r")).unwrap_err(),
                "Invalid Forgejo/Codeberg owner name",
                "{owner}"
            );
        }
        let mut cfg = gh_cfg(GitHostKind::Github, "", "jan", "notatki");
        cfg.branch = "zła..gałąź".to_owned();
        assert_eq!(
            ok(cfg.clone()).unwrap_err(),
            "Invalid Git branch name 'zła..gałąź'"
        );
        cfg.branch = String::new();
        assert!(ok(cfg.clone()).is_ok());
        cfg.subdir = "Notatki/Żółwie".to_owned();
        assert!(ok(cfg.clone()).is_ok());
        for subdir in ["../x", "a/../b", "a\\b", "./a"] {
            cfg.subdir = subdir.to_owned();
            assert_eq!(
                ok(cfg.clone()).unwrap_err(),
                "Repository subfolder must not contain '.', '..', or backslashes",
                "{subdir}"
            );
        }
        // A bad API address of a non-GitHub host fails before the names are looked at.
        assert!(
            ok(gh_cfg(GitHostKind::Gitlab, "file:///etc", "", ""))
                .unwrap_err()
                .starts_with("Unsupported URL scheme")
        );
    }

    #[test]
    fn merge_configs_trim_preserve_and_clear_secrets() {
        let existing = PersistedGitHubConfig {
            token: "stary-token".to_owned(),
            last_synced_at: "12:00".to_owned(),
            last_commit_sha: "sha-ą".to_owned(),
            ..gh_cfg(GitHostKind::Github, "", "jan", "notatki")
        };
        let merged = merge_github_config(
            &existing,
            SaveGitHubConfigArgs {
                host_kind: GitHostKind::Gitlab,
                api_base_url: " https://git.example.org/api/v4/ ".to_owned(),
                owner: " /grupa/zespół/ ".to_owned(),
                repo: " /notatki/ ".to_owned(),
                branch: " główna ".to_owned(),
                subdir: " Notatki ".to_owned(),
                token: Some("  nowy-token  ".to_owned()),
                commit_author_name: " Jan Kowalski ".to_owned(),
                commit_author_email: " jan@example.org ".to_owned(),
                ..SaveGitHubConfigArgs::default()
            },
        );
        assert_eq!(merged.token, "nowy-token");
        assert_eq!(merged.api_base_url, "https://git.example.org/api/v4");
        assert_eq!(merged.owner, "grupa/zespół");
        assert_eq!(merged.repo, "notatki");
        assert_eq!(merged.branch, "główna");
        assert_eq!(merged.subdir, "Notatki");
        assert_eq!(merged.commit_author_name, "Jan Kowalski");
        assert_eq!(merged.last_synced_at, "12:00");
        assert_eq!(merged.last_commit_sha, "sha-ą");
        let kept = merge_github_config(
            &existing,
            SaveGitHubConfigArgs {
                token: Some("   ".to_owned()),
                ..SaveGitHubConfigArgs::default()
            },
        );
        assert_eq!(kept.token, "stary-token");
        let cleared = merge_github_config(
            &existing,
            SaveGitHubConfigArgs {
                token: Some("nowy".to_owned()),
                clear_token: true,
                ..SaveGitHubConfigArgs::default()
            },
        );
        assert_eq!(cleared.token, "");

        let st = PersistedSyncthingConfig {
            api_url: "http://127.0.0.1:8384".to_owned(),
            api_key: "klucz".to_owned(),
            folder_id: "notatki".to_owned(),
        };
        let merged = merge_syncthing_config(
            &st,
            SaveSyncthingConfigArgs {
                api_url: "  ".to_owned(),
                api_key: Some("  ".to_owned()),
                folder_id: " folder-ż ".to_owned(),
                ..SaveSyncthingConfigArgs::default()
            },
        );
        assert_eq!(merged.api_key, "klucz");
        assert_eq!(merged.api_url, syncthing_default_url());
        assert_eq!(merged.folder_id, "folder-ż");
        let merged = merge_syncthing_config(
            &st,
            SaveSyncthingConfigArgs {
                api_url: "http://nas.local:8384///".to_owned(),
                api_key: Some(" nowy-klucz ".to_owned()),
                ..SaveSyncthingConfigArgs::default()
            },
        );
        assert_eq!(merged.api_key, "nowy-klucz");
        assert_eq!(merged.api_url, "http://nas.local:8384");
        let cleared = merge_syncthing_config(
            &st,
            SaveSyncthingConfigArgs {
                api_key: Some("nowy".to_owned()),
                clear_api_key: true,
                ..SaveSyncthingConfigArgs::default()
            },
        );
        assert_eq!(cleared.api_key, "");
    }

    fn caldav_account(id: &str, password: &str) -> PersistedCalDavAccount {
        PersistedCalDavAccount {
            id: id.to_owned(),
            label: format!("Konto {id}"),
            enabled: true,
            server_url: format!("https://{id}.example.org"),
            username: format!("jan@{id}.example.org"),
            password: password.to_owned(),
            email_addresses: Vec::new(),
            calendar_url: format!("https://{id}.example.org/cal/jan/"),
            calendar_name: String::new(),
            task_list_url: String::new(),
            sync_tasks_bidirectional: false,
            alarms_enabled: true,
        }
    }

    fn account_args(id: &str, password: Option<&str>, clear: bool) -> SaveCalDavAccountArgs {
        let a = caldav_account(id.trim(), "");
        SaveCalDavAccountArgs {
            id: id.to_owned(),
            label: a.label,
            enabled: true,
            server_url: a.server_url,
            username: a.username,
            password: password.map(str::to_owned),
            clear_password: clear,
            email_addresses: Vec::new(),
            calendar_url: a.calendar_url,
            calendar_name: String::new(),
            task_list_url: String::new(),
            sync_tasks_bidirectional: false,
            alarms_enabled: true,
        }
    }

    #[test]
    fn merge_caldav_config_keeps_each_accounts_password_by_id() {
        let existing = PersistedCalDavConfig {
            server_url: "https://dav.example.org".to_owned(),
            password: "hasło-główne".to_owned(),
            email_addresses: vec!["jan@example.org".to_owned()],
            alarms_enabled: false,
            extra_accounts: vec![
                caldav_account("praca", "hasło-praca"),
                caldav_account("dom", "hasło-dom"),
            ],
            last_synced_at: "07:15".to_owned(),
            ..PersistedCalDavConfig::default()
        };
        let merged = merge_caldav_config(
            &existing,
            SaveCalDavConfigArgs {
                server_url: "https://dav.example.org".to_owned(),
                password: Some(String::new()),
                extra_accounts: Some(vec![
                    account_args(" praca ", None, false),
                    account_args("dom", Some(""), true),
                    account_args("nowe", None, false),
                    account_args("", Some("tajne-źdźbło"), false),
                ]),
                ..SaveCalDavConfigArgs::default()
            },
        );
        assert_eq!(merged.password, "hasło-główne");
        assert_eq!(merged.email_addresses, vec!["jan@example.org".to_owned()]);
        assert!(!merged.alarms_enabled);
        assert_eq!(merged.last_synced_at, "07:15");
        let by_id: HashMap<&str, &str> = merged
            .extra_accounts
            .iter()
            .map(|a| (a.id.as_str(), a.password.as_str()))
            .collect();
        assert_eq!(by_id["praca"], "hasło-praca");
        assert_eq!(by_id["dom"], "");
        assert_eq!(by_id["nowe"], "");
        let generated = merged
            .extra_accounts
            .iter()
            .find(|a| a.id.starts_with("acct-"))
            .expect("generated id");
        assert_eq!(generated.password, "tajne-źdźbło");

        // `None` keeps the accounts; an explicit list replaces them.
        let kept = merge_caldav_config(&existing, SaveCalDavConfigArgs::default());
        assert_eq!(kept.extra_accounts.len(), 2);
        let none = merge_caldav_config(
            &existing,
            SaveCalDavConfigArgs {
                extra_accounts: Some(Vec::new()),
                clear_password: true,
                alarms_enabled: Some(true),
                email_addresses: Some(vec![" mailto:Zofia@Example.org ".to_owned()]),
                ..SaveCalDavConfigArgs::default()
            },
        );
        assert!(none.extra_accounts.is_empty());
        assert_eq!(none.password, "");
        assert!(none.alarms_enabled);
        assert_eq!(none.email_addresses, vec!["zofia@example.org".to_owned()]);
    }

    #[test]
    fn validate_caldav_and_syncthing_configs_reject_bad_addresses() {
        let mut cfg = PersistedCalDavConfig {
            server_url: "https://dav.example.org".to_owned(),
            calendar_url: "dav.example.org/cal/jan/".to_owned(),
            ics_feed_urls: vec![
                "  ".to_owned(),
                "webcal://example.org/święta.ics".to_owned(),
            ],
            extra_accounts: vec![caldav_account("praca", "")],
            ..PersistedCalDavConfig::default()
        };
        assert!(validate_caldav_config(&cfg).is_ok());
        assert!(validate_caldav_config(&PersistedCalDavConfig::default()).is_ok());
        cfg.task_list_url = "file:///etc/zadania".to_owned();
        assert!(
            validate_caldav_config(&cfg)
                .unwrap_err()
                .starts_with("Unsupported URL scheme")
        );
        cfg.task_list_url.clear();
        cfg.extra_accounts[0].calendar_url = "javascript:alert(1)".to_owned();
        assert_eq!(
            validate_caldav_config(&cfg).unwrap_err(),
            "CalDAV account calendar URL: only https:// and http:// URLs are allowed"
        );
        cfg.extra_accounts[0].calendar_url.clear();
        cfg.ics_feed_urls.push("ftp://example.org/x.ics".to_owned());
        assert!(
            validate_caldav_config(&cfg)
                .unwrap_err()
                .starts_with("Invalid ICS feed URL 'ftp://example.org/x.ics'")
        );

        let st = |url: &str| {
            validate_syncthing_config(&PersistedSyncthingConfig {
                api_url: url.to_owned(),
                ..PersistedSyncthingConfig::default()
            })
        };
        assert_eq!(
            st("").unwrap(),
            syncthing_default_url().trim_end_matches('/')
        );
        assert_eq!(
            st(" http://nas.local:8384/ ").unwrap(),
            "http://nas.local:8384"
        );
        assert_eq!(st("nas.local:8384").unwrap(), "https://nas.local:8384");
        assert!(st("ftp://nas.local").is_err());
        assert!(st("file:/rest").is_err());
    }

    #[test]
    fn build_file_diff_preview_of_added_and_deleted_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = normalize_root_str(&dir.path().to_string_lossy());
        let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
        let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
        let mut vault = Vault::new(&root, "", fs, clock);
        vault.open().unwrap();
        let body: String = (1..=100)
            .map(|n| format!("Linia {n}: ąćęłńóśźż\n"))
            .collect();
        fs::write(dir.path().join("Żółw.md"), &body).unwrap();

        let added = build_file_diff_preview(&mut vault, "Żółw.md", ChangeKind::Added);
        let lines: Vec<&str> = added.lines().collect();
        assert_eq!(lines[0], "--- /dev/null");
        assert_eq!(lines[1], "+++ b/Żółw.md");
        assert_eq!(lines[2], "+Linia 1: ąćęłńóśźż");
        // At most 80 lines of content.
        assert_eq!(lines.len(), 2 + 80);
        assert_eq!(lines[81], "+Linia 80: ąćęłńóśźż");

        assert_eq!(
            build_file_diff_preview(&mut vault, "Notatki/źrebię.md", ChangeKind::Deleted),
            "--- a/Notatki/źrebię.md\n+++ /dev/null\n@@ deleted file @@"
        );
        // A file that cannot be read previews as empty.
        assert_eq!(
            build_file_diff_preview(&mut vault, "brak.md", ChangeKind::Added),
            "--- /dev/null\n+++ b/brak.md\n"
        );
    }

    // ---------------------------------------------------------------------------------------
    // CalDAV configuration → calendar store
    // ---------------------------------------------------------------------------------------

    #[test]
    fn caldav_small_helpers() {
        assert_eq!(ensure_trailing_slash(" https://x/cal "), "https://x/cal/");
        assert_eq!(ensure_trailing_slash("https://x/cal/"), "https://x/cal/");
        assert_eq!(
            caldav_store_dir(Some(Path::new("/stan")), "/notatki", "vault-ż"),
            PathBuf::from("/stan/calendars/vault-ż")
        );
        assert_eq!(
            caldav_store_dir(None, "/notatki/Zeszyt", "vault-ż"),
            PathBuf::from("/notatki/Zeszyt/.brulion/calendars")
        );

        let mut cfg = PersistedCalDavConfig {
            password: "główne".to_owned(),
            extra_accounts: vec![caldav_account("praca", "p"), caldav_account("dom", "d")],
            ..PersistedCalDavConfig::default()
        };
        let passwords = caldav_account_passwords(&cfg);
        assert_eq!(passwords.len(), 3);
        assert_eq!(passwords["a-primary"], "główne");
        assert_eq!(passwords["praca"], "p");
        assert_eq!(passwords["dom"], "d");

        // Sources: the extra accounts count only while enabled.
        assert!(caldav_has_any_sources(&cfg));
        assert!(!caldav_any_tasks_bidirectional(&cfg));
        for a in &mut cfg.extra_accounts {
            a.enabled = false;
        }
        assert!(!caldav_has_any_sources(&cfg));
        cfg.task_list_url = "https://x/tasks/".to_owned();
        assert!(
            !caldav_has_any_sources(&cfg),
            "a task list without two-way sync is no source"
        );
        assert!(!caldav_any_tasks_bidirectional(&cfg));
        cfg.sync_tasks_bidirectional = true;
        assert!(caldav_has_any_sources(&cfg));
        assert!(caldav_any_tasks_bidirectional(&cfg));
        cfg.task_list_url.clear();
        assert!(!caldav_any_tasks_bidirectional(&cfg));
        cfg.calendar_url = "https://x/cal/".to_owned();
        assert!(
            caldav_any_tasks_bidirectional(&cfg),
            "tasks in the calendar's own collection"
        );
        cfg.calendar_url.clear();
        cfg.sync_tasks_bidirectional = false;
        cfg.ics_feed_urls = vec!["  ".to_owned()];
        assert!(!caldav_has_any_sources(&cfg));
        cfg.ics_feed_urls
            .push("https://example.org/święta.ics".to_owned());
        assert!(caldav_has_any_sources(&cfg));
        cfg.extra_accounts[1].enabled = true;
        cfg.extra_accounts[1].sync_tasks_bidirectional = true;
        assert!(caldav_any_tasks_bidirectional(&cfg));
    }

    #[test]
    fn sync_store_settings_from_config_builds_calendars_feeds_and_forgets_removed_ones() {
        let dir = tempfile::tempdir().unwrap();
        let store_dir = dir.path().join("calendars").join("v");
        let mut store = CalendarStore::new(&store_dir.to_string_lossy(), Rc::new(StdFiles));

        let mut work = caldav_account("praca", "p");
        work.calendar_name = "Kalendarz pracy".to_owned();
        work.task_list_url = "https://praca.example.org/zadania".to_owned();
        work.sync_tasks_bidirectional = true;
        let mut off = caldav_account("wyłączone", "x");
        off.enabled = false;
        let cfg = PersistedCalDavConfig {
            enabled: true,
            server_url: String::new(),
            username: "jan@example.org".to_owned(),
            calendar_url: "dav.example.org/cal/jan".to_owned(),
            sync_tasks_bidirectional: true,
            alarms_enabled: true,
            ics_feed_urls: vec![
                "https://example.org/święta.ics".to_owned(),
                " https://example.org/święta.ics ".to_owned(),
                String::new(),
            ],
            extra_accounts: vec![work, off],
            ..PersistedCalDavConfig::default()
        };
        let ids = sync_store_settings_from_config(&mut store, &cfg).unwrap();
        assert_eq!(ids, vec!["c-events", "c-events-praca"]);
        let settings = store.settings();
        let primary = settings.calendar("c-events").unwrap();
        assert_eq!(primary.url, "https://dav.example.org/cal/jan/");
        assert_eq!(primary.name, "CalDAV");
        // Tasks in the same collection as the events.
        assert!(primary.sync_tasks);
        assert_eq!(primary.task_page, DEFAULT_CALDAV_TASK_PAGE);
        assert!(primary.alarms);
        assert!(settings.calendar("c-tasks").is_none());
        let primary_account = settings.account("a-primary").unwrap();
        assert_eq!(primary_account.server, "https://dav.example.org/cal/jan");
        assert!(
            primary_account
                .addresses
                .contains(&"jan@example.org".to_owned())
        );

        let work_events = settings.calendar("c-events-praca").unwrap();
        assert_eq!(work_events.name, "Kalendarz pracy");
        assert!(!work_events.sync_tasks);
        let work_tasks = settings.calendar("c-tasks-praca").unwrap();
        assert_eq!(work_tasks.url, "https://praca.example.org/zadania/");
        assert_eq!(work_tasks.name, "Konto praca Tasks");
        assert_eq!(work_tasks.components, vec!["VTODO".to_owned()]);
        assert!(!work_tasks.show_events);
        assert!(settings.calendar("c-events-wyłączone").is_none());
        assert!(settings.account("wyłączone").is_none());

        assert_eq!(
            settings.subscriptions.len(),
            1,
            "duplicate feed URLs collapse"
        );
        let sub = &settings.subscriptions[0];
        assert!(sub.id.starts_with("s-") && sub.id.len() == 14, "{}", sub.id);
        assert!(sub.alarms);

        // The default calendar for a new event is the primary one; a renamed calendar keeps its
        // name, colour and read-only flag across a re-sync.
        assert_eq!(
            resolve_target_calendar(&settings, "").unwrap().id,
            "c-events"
        );
        let mut renamed = settings.clone();
        for c in &mut renamed.calendars {
            if c.id == "c-events" {
                c.name = "Mój kalendarz ąę".to_owned();
                c.color = "#ff8800".to_owned();
                c.read_only = true;
            }
        }
        assert!(store.save_settings(&renamed));
        let mut state = store.state("c-events-praca");
        state.ctag = "ctag-1".to_owned();
        assert!(store.save_state("c-events-praca", &state));

        let mut cfg2 = cfg.clone();
        cfg2.extra_accounts.clear();
        cfg2.ics_feed_urls.clear();
        assert_eq!(
            sync_store_settings_from_config(&mut store, &cfg2).unwrap(),
            vec!["c-events"]
        );
        let settings = store.settings();
        let primary = settings.calendar("c-events").unwrap();
        assert_eq!(primary.name, "Mój kalendarz ąę");
        assert_eq!(primary.color, "#ff8800");
        assert!(primary.read_only);
        assert!(settings.calendar("c-events-praca").is_none());
        assert!(settings.subscriptions.is_empty());
        assert_eq!(
            store.state("c-events-praca"),
            CalendarState::default(),
            "forgotten"
        );
        // With the only event calendar read-only, nothing is writable by default.
        assert!(resolve_target_calendar(&settings, "").is_err());

        // A bad feed address fails the whole update and leaves the settings as they were.
        let mut bad = cfg2.clone();
        bad.ics_feed_urls = vec!["ftp://example.org/x.ics".to_owned()];
        assert!(sync_store_settings_from_config(&mut store, &bad).is_err());
        assert_eq!(store.settings(), settings);
    }

    #[test]
    fn sync_store_settings_puts_tasks_in_the_calendar_when_both_urls_match() {
        let dir = tempfile::tempdir().unwrap();
        let store_dir = dir.path().join("calendars").join("v");
        let mut store = CalendarStore::new(&store_dir.to_string_lossy(), Rc::new(StdFiles));
        let cfg = PersistedCalDavConfig {
            server_url: "https://dav.example.org".to_owned(),
            calendar_url: "https://dav.example.org/cal/jan/osobisty".to_owned(),
            task_list_url: "https://dav.example.org/cal/jan/osobisty/".to_owned(),
            sync_tasks_bidirectional: true,
            ..PersistedCalDavConfig::default()
        };
        assert_eq!(
            sync_store_settings_from_config(&mut store, &cfg).unwrap(),
            vec!["c-events"]
        );
        let settings = store.settings();
        assert_eq!(settings.calendars.len(), 1);
        assert!(settings.calendars[0].sync_tasks);
        assert_eq!(settings.calendars[0].task_page, DEFAULT_CALDAV_TASK_PAGE);
        assert!(settings.calendar("c-tasks").is_none());
    }

    #[test]
    fn format_caldav_error_maps_codes() {
        let e = |code, status, message: &str| WebDavError {
            code,
            status,
            message: message.to_owned(),
            url: String::new(),
        };
        use WebDavErrorCode as C;
        assert!(format_caldav_error(&e(C::Auth, 401, "")).contains("(401)"));
        assert!(format_caldav_error(&e(C::Forbidden, 403, "")).contains("(403)"));
        assert!(format_caldav_error(&e(C::NotFound, 404, "")).contains("(404)"));
        assert_eq!(
            format_caldav_error(&e(C::Timeout, 0, "")),
            "CalDAV connection timed out"
        );
        assert_eq!(
            format_caldav_error(&e(C::Parse, 200, "")),
            "Server did not return a valid CalDAV / iCalendar response"
        );
        assert_eq!(
            format_caldav_error(&e(C::Network, 0, "")),
            "Network error: unable to reach CalDAV server"
        );
        assert_eq!(
            format_caldav_error(&e(C::Network, 0, "odmowa połączenia")),
            "Network error: odmowa połączenia"
        );
        assert_eq!(
            format_caldav_error(&e(C::Server, 503, "")),
            "CalDAV error (HTTP 503)"
        );
        assert_eq!(
            format_caldav_error(&e(C::Locked, 423, "zablokowane")),
            "zablokowane"
        );
    }

    // ---------------------------------------------------------------------------------------
    // Syncthing
    // ---------------------------------------------------------------------------------------

    type Responder = Box<dyn Fn(&str) -> (i32, String)>;

    struct ScriptedTransport {
        respond: Responder,
        urls: Rc<RefCell<Vec<String>>>,
    }

    impl HttpTransport for ScriptedTransport {
        fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
            self.urls.borrow_mut().push(request.url.clone());
            let (status, body) = (self.respond)(&request.url);
            done(TransportResponse {
                status,
                body: body.into_bytes(),
                ..TransportResponse::default()
            });
        }
    }

    fn syncthing_status_with(
        cfg: &PersistedSyncthingConfig,
        vault_root: Option<&str>,
        respond: Responder,
    ) -> (SyncthingStatusDto, Vec<String>) {
        let lp = SyncEventLoop::new();
        let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
        let urls = Rc::new(RefCell::new(Vec::new()));
        let inner: Rc<dyn HttpTransport> = Rc::new(ScriptedTransport {
            respond,
            urls: Rc::clone(&urls),
        });
        let transport: Rc<dyn HttpTransport> = Rc::new(ObservingTransport {
            inner,
            observer: syncthing_counts_observer(Rc::clone(&counts)),
        });
        let status =
            query_syncthing_status_with_transport(cfg, vault_root, transport, &lp, &counts);
        let urls = urls.borrow().clone();
        (status, urls)
    }

    #[test]
    fn syncthing_counts_observer_reads_only_successful_db_status_answers() {
        let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
        let observe = syncthing_counts_observer(Rc::clone(&counts));
        let resp = |status: i32, body: &str| TransportResponse {
            status,
            body: body.as_bytes().to_vec(),
            ..TransportResponse::default()
        };
        let body = r#"{"needFiles": 7, "globalFiles": 99}"#;
        observe(
            "http://127.0.0.1:8384/rest/system/connections",
            &resp(200, body),
        );
        observe(
            "http://127.0.0.1:8384/rest/db/status?folder=a",
            &resp(500, body),
        );
        observe(
            "http://127.0.0.1:8384/rest/db/status?folder=a",
            &resp(199, body),
        );
        assert_eq!(counts.borrow().need_files, 0);
        assert_eq!(counts.borrow().global_files, 0);
        observe(
            "http://127.0.0.1:8384/rest/db/status?folder=a",
            &resp(200, body),
        );
        assert_eq!(
            (counts.borrow().need_files, counts.borrow().global_files),
            (7, 99)
        );
        // Malformed JSON keeps the last counts; missing or negative fields count as 0.
        observe(
            "http://127.0.0.1:8384/rest/db/status?folder=a",
            &resp(200, "<html>błąd"),
        );
        assert_eq!(
            (counts.borrow().need_files, counts.borrow().global_files),
            (7, 99)
        );
        observe(
            "http://127.0.0.1:8384/rest/db/status?folder=a",
            &resp(299, r#"{"needFiles": -4, "globalFiles": "dużo"}"#),
        );
        assert_eq!(
            (counts.borrow().need_files, counts.borrow().global_files),
            (0, 0)
        );
    }

    #[test]
    fn syncthing_status_with_a_bad_url_is_offline_without_requests() {
        let cfg = PersistedSyncthingConfig {
            api_url: "ftp://nas.local".to_owned(),
            api_key: "k".to_owned(),
            folder_id: "notatki-ż".to_owned(),
        };
        let (status, urls) =
            syncthing_status_with(&cfg, Some("/tmp"), Box::new(|_| (200, "{}".to_owned())));
        assert!(urls.is_empty());
        assert!(!status.ok);
        assert_eq!(status.state, "offline");
        assert_eq!(status.folder_id, "notatki-ż");
        assert!(
            status.message.starts_with("Unsupported URL scheme"),
            "{}",
            status.message
        );
    }

    #[test]
    fn syncthing_status_of_an_unreachable_daemon_is_offline() {
        let cfg = PersistedSyncthingConfig {
            api_url: "http://127.0.0.1:8384".to_owned(),
            api_key: "k".to_owned(),
            folder_id: "notatki".to_owned(),
        };
        let (status, _) = syncthing_status_with(&cfg, None, Box::new(|_| (0, String::new())));
        assert!(!status.ok, "{status:?}");
        assert_eq!(status.state, "offline");
        assert_eq!(status.folder_id, "notatki");
        assert!(!status.message.is_empty());
        assert_eq!(
            (
                status.need_files,
                status.global_files,
                status.connected_devices
            ),
            (0, 0, 0)
        );
    }

    #[test]
    fn syncthing_status_with_a_configured_folder_skips_the_lookup_and_clamps_counts() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("Dokumenty").join("Notatki źdźbło");
        fs::create_dir_all(&vault).unwrap();
        let vault_str = vault.to_string_lossy().into_owned();
        let cfg = PersistedSyncthingConfig {
            api_url: "http://127.0.0.1:8384".to_owned(),
            api_key: " klucz ".to_owned(),
            folder_id: "  notatki-ąę  ".to_owned(),
        };
        let (status, urls) = syncthing_status_with(
            &cfg,
            Some(&vault_str),
            Box::new(|url| {
                if url.contains("/rest/db/status") {
                    (
                        200,
                        r#"{"state":"idle","needFiles":0,"globalFiles":12,"needBytes":-5,"globalBytes":4096,"errors":-2,"pullErrors":0}"#
                            .to_owned(),
                    )
                } else if url.contains("/rest/system/connections") {
                    (200, r#"{"connections":{}}"#.to_owned())
                } else {
                    (404, String::new())
                }
            }),
        );
        assert!(
            urls.iter().all(|u| !u.contains("/rest/config/folders")),
            "a configured folder needs no lookup: {urls:?}"
        );
        assert!(status.ok, "{status:?}");
        assert_eq!(status.folder_id, "notatki-ąę");
        assert_eq!(status.state, "idle");
        assert_eq!(status.need_bytes, 0);
        assert_eq!(status.global_bytes, 4096);
        assert_eq!(status.errors, 0);
        assert_eq!(status.global_files, 12);
        assert_eq!(status.connected_devices, 0);
        assert!(
            status
                .message
                .starts_with("Folder 'notatki-ąę': idle (100.0% in sync"),
            "{}",
            status.message
        );
    }

    #[test]
    fn syncthing_status_without_a_matching_folder_reports_the_daemon_only() {
        let dir = tempfile::tempdir().unwrap();
        let vault_str = dir
            .path()
            .join("Notatki żółwia")
            .to_string_lossy()
            .into_owned();
        let cfg = PersistedSyncthingConfig {
            api_url: "http://127.0.0.1:8384".to_owned(),
            api_key: "k".to_owned(),
            folder_id: String::new(),
        };
        let (status, urls) = syncthing_status_with(
            &cfg,
            Some(&vault_str),
            Box::new(|url| {
                if url.contains("/rest/config/folders") {
                    (
                        200,
                        r#"[{"id":"inny","label":"Inny","path":"/gdzie/indziej"}]"#.to_owned(),
                    )
                } else if url.contains("/rest/system/connections") {
                    (
                        200,
                        r#"{"connections":{"A":{"connected":true}}}"#.to_owned(),
                    )
                } else if url.contains("/rest/system/ping") || url.contains("/rest/system/status") {
                    (200, r#"{"ping":"pong"}"#.to_owned())
                } else {
                    (404, String::new())
                }
            }),
        );
        assert!(
            urls.iter().any(|u| u.contains("/rest/config/folders")),
            "{urls:?}"
        );
        assert!(status.ok, "{status:?}");
        assert_eq!(status.state, "idle");
        assert_eq!(status.folder_id, "");
        assert_eq!(status.folder_label, "");
        assert_eq!(status.connected_devices, 1);
        assert_eq!(
            status.message,
            "Syncthing daemon reachable (1 connected peer(s); no matching folder detected)"
        );
    }

    #[test]
    fn stignore_helpers_refuse_missing_vaults() {
        assert!(!vault_has_stignore(None));
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("brak-zeszytu-ąę");
        let missing_str = missing.to_string_lossy().into_owned();
        assert!(!vault_has_stignore(Some(&missing_str)));
        assert!(write_stignore_to_vault(&missing_str, true).is_err());
        assert!(!missing.exists());

        // A Polish vault path works and leaves no temporary file behind.
        let vault = dir.path().join("Zeszyt żółwia");
        fs::create_dir_all(&vault).unwrap();
        let vault_str = vault.to_string_lossy().into_owned();
        let written = write_stignore_to_vault(&vault_str, false).unwrap();
        assert!(written.written && !written.already_existed);
        assert!(
            written.path.ends_with("Zeszyt żółwia/.stignore"),
            "{}",
            written.path
        );
        let names: Vec<String> = fs::read_dir(&vault)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![".stignore".to_owned()]);
        // A directory named .stignore is not a file.
        let other = dir.path().join("inny");
        fs::create_dir_all(other.join(".stignore")).unwrap();
        assert!(!vault_has_stignore(Some(&other.to_string_lossy())));
    }

    #[test]
    fn github_merge_and_test_bind_token_to_host_kind_and_origin() {
        struct GitOriginCase {
            kind: GitHostKind,
            stored_url: &'static str,
            same_urls: &'static [&'static str],
            diff_urls: &'static [&'static str],
            other_kind: GitHostKind,
        }

        let cases = [
            GitOriginCase {
                kind: GitHostKind::Github,
                stored_url: "",
                same_urls: &[
                    "",
                    "https://api.github.com",
                    "https://API.GitHub.com:443/",
                    "https://api.github.com/v3",
                ],
                diff_urls: &[
                    "http://api.github.com",
                    "https://api.github.com:8443",
                    "https://api.github.com.żółć.pl",
                    "https://zly.example",
                    "https://github.com",
                    "nie adres",
                    "not-a-url",
                    "https://",
                    "file:///etc/passwd",
                    "ftp://api.github.com",
                    "javascript:alert(1)",
                ],
                other_kind: GitHostKind::Gitlab,
            },
            GitOriginCase {
                kind: GitHostKind::Gitlab,
                stored_url: "",
                same_urls: &["", "https://gitlab.com", "https://GitLab.com:443/api/v4/"],
                diff_urls: &[
                    "https://api.github.com",
                    "http://gitlab.com",
                    "https://gitlab.com:8443/api/v4",
                    "https://gitlab.com.żółć.pl/api/v4",
                    "https://git.inny.example/api/v4",
                    "nie adres",
                    "https://",
                    "file:///etc/passwd",
                    "ftp://gitlab.com",
                ],
                other_kind: GitHostKind::Forgejo,
            },
            GitOriginCase {
                kind: GitHostKind::Forgejo,
                stored_url: "https://forge.łąka.example/api/v1",
                same_urls: &[
                    "https://forge.łąka.example",
                    "https://FORGE.łąka.example:443/api/v1/",
                    "https://forge.łąka.example/inne/ścieżki",
                ],
                diff_urls: &[
                    "",
                    "https://codeberg.org",
                    "https://api.github.com",
                    "http://forge.łąka.example/api/v1",
                    "https://forge.łąka.example:8443/api/v1",
                    "https://forge.łąka.example.żółć.pl/api/v1",
                    "nie adres",
                    "https://",
                    "file:///etc/passwd",
                    "ftp://forge.łąka.example",
                ],
                other_kind: GitHostKind::Gitlab,
            },
            GitOriginCase {
                kind: GitHostKind::Forgejo,
                stored_url: "",
                same_urls: &[
                    "",
                    "https://codeberg.org",
                    "https://Codeberg.org:443/api/v1/",
                ],
                diff_urls: &[
                    "https://api.github.com",
                    "http://codeberg.org",
                    "https://codeberg.org:8443",
                    "https://zly.example",
                    "nie adres",
                    "file:///etc/passwd",
                ],
                other_kind: GitHostKind::Github,
            },
        ];

        for GitOriginCase {
            kind,
            stored_url,
            same_urls,
            diff_urls,
            other_kind,
        } in cases
        {
            let existing = PersistedGitHubConfig {
                host_kind: kind,
                api_base_url: stored_url.to_owned(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                branch: "main".to_owned(),
                subdir: "vault".to_owned(),
                token: "tajny-token-żółć".to_owned(),
                ..PersistedGitHubConfig::default()
            };

            // Unrelated edits with the same (host_kind, origin) keep the stored token.
            for &same in same_urls {
                for input_tok in [None, Some("   ".to_owned())] {
                    let args = SaveGitHubConfigArgs {
                        host_kind: kind,
                        api_base_url: same.to_owned(),
                        owner: "łukasz".to_owned(),
                        repo: "zażółć".to_owned(),
                        branch: "gęśla".to_owned(),
                        subdir: "jaźń".to_owned(),
                        token: input_tok,
                        clear_token: false,
                        auto_pull_on_open: true,
                        commit_author_name: "Łukasz Żółć".to_owned(),
                        commit_author_email: "lukasz@example.org".to_owned(),
                    };
                    let merged = merge_github_config(&existing, args.clone());
                    assert_eq!(
                        merged.token, "tajny-token-żółć",
                        "merge should keep token for {kind:?} {stored_url:?} -> {same:?}"
                    );
                    let tested = resolve_github_test_config(&existing, Some(args));
                    assert_eq!(
                        tested.token, "tajny-token-żółć",
                        "test should keep token for {kind:?} {stored_url:?} -> {same:?}"
                    );
                }
            }

            // Changing origin, scheme, port, or passing malformed/non-http(s) URLs drops token.
            for &diff in diff_urls {
                for input_tok in [None, Some("   ".to_owned())] {
                    let args = SaveGitHubConfigArgs {
                        host_kind: kind,
                        api_base_url: diff.to_owned(),
                        owner: "jan".to_owned(),
                        repo: "notatki".to_owned(),
                        branch: "main".to_owned(),
                        token: input_tok,
                        ..SaveGitHubConfigArgs::default()
                    };
                    let merged = merge_github_config(&existing, args.clone());
                    assert_eq!(
                        merged.token, "",
                        "merge must drop token for {kind:?} {stored_url:?} -> {diff:?}"
                    );
                    let tested = resolve_github_test_config(&existing, Some(args));
                    assert_eq!(
                        tested.token, "",
                        "test must omit token for {kind:?} {stored_url:?} -> {diff:?}"
                    );
                }
            }

            // Changing host_kind drops the token even when api_base_url stays identical.
            let kind_switch = SaveGitHubConfigArgs {
                host_kind: other_kind,
                api_base_url: stored_url.to_owned(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                branch: "main".to_owned(),
                token: None,
                ..SaveGitHubConfigArgs::default()
            };
            assert_eq!(
                merge_github_config(&existing, kind_switch.clone()).token,
                "",
                "merge must drop token on host_kind change {kind:?} -> {other_kind:?}"
            );
            assert_eq!(
                resolve_github_test_config(&existing, Some(kind_switch)).token,
                "",
                "test must omit token on host_kind change {kind:?} -> {other_kind:?}"
            );

            // Explicit new token works on new origin/host_kind; clear_token always clears.
            let replaced = SaveGitHubConfigArgs {
                host_kind: other_kind,
                api_base_url: "https://nowy.żółć.example".to_owned(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                token: Some("  nowy-token-ąę  ".to_owned()),
                clear_token: false,
                ..SaveGitHubConfigArgs::default()
            };
            assert_eq!(
                merge_github_config(&existing, replaced.clone()).token,
                "nowy-token-ąę"
            );
            assert_eq!(
                resolve_github_test_config(&existing, Some(replaced)).token,
                "nowy-token-ąę"
            );

            let cleared = SaveGitHubConfigArgs {
                host_kind: kind,
                api_base_url: stored_url.to_owned(),
                token: Some("ignored".to_owned()),
                clear_token: true,
                ..SaveGitHubConfigArgs::default()
            };
            assert_eq!(merge_github_config(&existing, cleared.clone()).token, "");
            assert_eq!(
                resolve_github_test_config(&existing, Some(cleared)).token,
                ""
            );
        }

        // Malformed or non-http(s) stored URLs must never preserve/send a stored token either.
        for bad in [
            "nie adres",
            "https://",
            "file:///etc/passwd",
            "ftp://git.example.org",
        ] {
            let malformed = PersistedGitHubConfig {
                host_kind: GitHostKind::Gitlab,
                api_base_url: bad.to_owned(),
                token: "stary-wyciek".to_owned(),
                ..PersistedGitHubConfig::default()
            };
            let same_bad_args = SaveGitHubConfigArgs {
                host_kind: GitHostKind::Gitlab,
                api_base_url: bad.to_owned(),
                token: None,
                ..SaveGitHubConfigArgs::default()
            };
            assert_eq!(
                merge_github_config(&malformed, same_bad_args.clone()).token,
                "",
                "malformed existing URL {bad:?} must not preserve stored token on merge"
            );
            assert_eq!(
                resolve_github_test_config(&malformed, Some(same_bad_args)).token,
                "",
                "malformed existing URL {bad:?} must not send stored token on draft test"
            );
            assert_eq!(
                resolve_github_test_config(&malformed, None).token,
                "",
                "malformed existing URL {bad:?} must not send stored token on saved test"
            );
        }
    }

    #[test]
    fn caldav_merge_and_test_bind_primary_password_to_origin() {
        let existing = PersistedCalDavConfig {
            enabled: true,
            server_url: "https://cal.example.org/dav/".to_owned(),
            username: "żaneta".to_owned(),
            password: "hasło-główne-żółć".to_owned(),
            email_addresses: vec!["zaneta@example.org".to_owned()],
            calendar_url: "https://cal.example.org/dav/kalendarz/".to_owned(),
            task_list_url: "https://cal.example.org/dav/zadania/".to_owned(),
            sync_tasks_bidirectional: false,
            alarms_enabled: true,
            ..PersistedCalDavConfig::default()
        };

        // Same origin (different case, default port, path) and unrelated edits keep password.
        for same in [
            "https://cal.example.org/dav/",
            "https://CAL.example.org:443/inna-ścieżka/",
            "https://cal.example.org",
        ] {
            for input_pwd in [None, Some(String::new())] {
                let args = SaveCalDavConfigArgs {
                    enabled: false,
                    server_url: same.to_owned(),
                    username: "łukasz".to_owned(),
                    password: input_pwd,
                    clear_password: false,
                    email_addresses: Some(vec!["łukasz@example.org".to_owned()]),
                    calendar_url: "https://cal.example.org/dav/nowy/".to_owned(),
                    task_list_url: "https://cal.example.org/dav/nowe-zadania/".to_owned(),
                    sync_tasks_bidirectional: true,
                    alarms_enabled: Some(false),
                    ..SaveCalDavConfigArgs::default()
                };
                assert_eq!(
                    merge_caldav_config(&existing, args.clone()).password,
                    "hasło-główne-żółć",
                    "merge should keep password for same origin {same:?}"
                );
                assert_eq!(
                    resolve_caldav_test_config(&existing, Some(args)).password,
                    "hasło-główne-żółć",
                    "test should keep password for same origin {same:?}"
                );
            }
        }
        assert_eq!(
            resolve_caldav_test_config(&existing, None).password,
            "hasło-główne-żółć"
        );

        // Changed origin, scheme, port, empty, or malformed/non-http(s) URL drops password.
        for bad_or_moved in [
            "http://cal.example.org/dav/",
            "https://cal.example.org:8443/dav/",
            "https://cal.example.org.żółć.pl/dav/",
            "https://zly.example/dav/",
            "nie adres",
            "not-a-url",
            "https://",
            "file:///etc/passwd",
            "ftp://cal.example.org/dav/",
            "javascript:alert(1)",
            "",
        ] {
            for input_pwd in [None, Some(String::new())] {
                let args = SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: bad_or_moved.to_owned(),
                    username: "żaneta".to_owned(),
                    password: input_pwd,
                    calendar_url: if bad_or_moved.is_empty() {
                        String::new()
                    } else {
                        // Even when calendar_url still points at the old origin, a changed or
                        // malformed server_url must NOT fall back and reuse the stored password.
                        "https://cal.example.org/dav/kalendarz/".to_owned()
                    },
                    ..SaveCalDavConfigArgs::default()
                };
                assert_eq!(
                    merge_caldav_config(&existing, args.clone()).password,
                    "",
                    "merge must drop primary password for {bad_or_moved:?}"
                );
                assert_eq!(
                    resolve_caldav_test_config(&existing, Some(args)).password,
                    "",
                    "test must omit primary password for {bad_or_moved:?}"
                );
            }
        }

        // Explicit replacement password works on a new origin; clear_password always clears.
        let replaced = SaveCalDavConfigArgs {
            enabled: true,
            server_url: "https://nowy.łąka.example/dav/".to_owned(),
            username: "żaneta".to_owned(),
            password: Some("nowe hasło ąę".to_owned()),
            clear_password: false,
            ..SaveCalDavConfigArgs::default()
        };
        assert_eq!(
            merge_caldav_config(&existing, replaced.clone()).password,
            "nowe hasło ąę"
        );
        assert_eq!(
            resolve_caldav_test_config(&existing, Some(replaced)).password,
            "nowe hasło ąę"
        );
        let cleared = SaveCalDavConfigArgs {
            enabled: true,
            server_url: existing.server_url.clone(),
            password: Some("ignored".to_owned()),
            clear_password: true,
            ..SaveCalDavConfigArgs::default()
        };
        assert_eq!(merge_caldav_config(&existing, cleared.clone()).password, "");
        assert_eq!(
            resolve_caldav_test_config(&existing, Some(cleared)).password,
            ""
        );

        // Fallback origin from calendar_url / task_list_url when server_url is blank.
        let cal_only = PersistedCalDavConfig {
            enabled: true,
            server_url: String::new(),
            calendar_url: "https://kal.example.org/dav/żółć/".to_owned(),
            task_list_url: String::new(),
            password: "hasło-kal".to_owned(),
            ..PersistedCalDavConfig::default()
        };
        assert_eq!(
            merge_caldav_config(
                &cal_only,
                SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: String::new(),
                    calendar_url: "https://KAL.example.org:443/dav/inne/".to_owned(),
                    password: None,
                    ..SaveCalDavConfigArgs::default()
                },
            )
            .password,
            "hasło-kal"
        );
        assert_eq!(
            resolve_caldav_test_config(
                &cal_only,
                Some(SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: "https://kal.example.org".to_owned(),
                    password: None,
                    ..SaveCalDavConfigArgs::default()
                }),
            )
            .password,
            "hasło-kal"
        );
        assert_eq!(
            merge_caldav_config(
                &cal_only,
                SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: String::new(),
                    calendar_url: "https://zly.example/dav/żółć/".to_owned(),
                    password: None,
                    ..SaveCalDavConfigArgs::default()
                },
            )
            .password,
            ""
        );

        let task_only = PersistedCalDavConfig {
            enabled: true,
            server_url: String::new(),
            calendar_url: String::new(),
            task_list_url: "https://zadania.example.org/lists/1/".to_owned(),
            password: "hasło-zadania".to_owned(),
            ..PersistedCalDavConfig::default()
        };
        assert_eq!(
            merge_caldav_config(
                &task_only,
                SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: String::new(),
                    calendar_url: String::new(),
                    task_list_url: "https://ZADANIA.example.org:443/lists/2/".to_owned(),
                    password: None,
                    ..SaveCalDavConfigArgs::default()
                },
            )
            .password,
            "hasło-zadania"
        );
        assert_eq!(
            merge_caldav_config(
                &task_only,
                SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: String::new(),
                    calendar_url: String::new(),
                    task_list_url: "http://zadania.example.org/lists/1/".to_owned(),
                    password: None,
                    ..SaveCalDavConfigArgs::default()
                },
            )
            .password,
            ""
        );

        // Malformed stored primary URL never preserves or sends its password.
        let malformed = PersistedCalDavConfig {
            enabled: true,
            server_url: "file:///etc/passwd".to_owned(),
            password: "stary-wyciek".to_owned(),
            ..PersistedCalDavConfig::default()
        };
        assert_eq!(
            merge_caldav_config(
                &malformed,
                SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: "file:///etc/passwd".to_owned(),
                    password: None,
                    ..SaveCalDavConfigArgs::default()
                },
            )
            .password,
            ""
        );
        assert_eq!(resolve_caldav_test_config(&malformed, None).password, "");
    }

    #[test]
    fn caldav_merge_and_test_bind_extra_account_passwords_to_origin() {
        let existing = PersistedCalDavConfig {
            enabled: true,
            server_url: "https://dom.example.org/dav/".to_owned(),
            username: "jan@dom.example.org".to_owned(),
            password: "hasło-główne".to_owned(),
            extra_accounts: vec![
                PersistedCalDavAccount {
                    id: "praca-łódź".to_owned(),
                    label: "Kalendarz żółć — ąćęłńóśźż".to_owned(),
                    enabled: true,
                    server_url: "https://praca.example.org/dav/".to_owned(),
                    username: "jan@praca.example.org".to_owned(),
                    password: "hasło-praca-żółć".to_owned(),
                    email_addresses: vec!["jan@praca.example.org".to_owned()],
                    calendar_url: "https://praca.example.org/dav/cal/".to_owned(),
                    calendar_name: "Kalendarz żółć".to_owned(),
                    task_list_url: String::new(),
                    sync_tasks_bidirectional: false,
                    alarms_enabled: true,
                },
                PersistedCalDavAccount {
                    id: "zadania-gdańsk".to_owned(),
                    label: "Zadania — Gdańsk".to_owned(),
                    enabled: true,
                    server_url: String::new(),
                    username: "jan@zadania.example.org".to_owned(),
                    password: "hasło-zadania-ąę".to_owned(),
                    email_addresses: Vec::new(),
                    calendar_url: String::new(),
                    calendar_name: String::new(),
                    task_list_url: "https://tasks.example.org/dav/zadania/".to_owned(),
                    sync_tasks_bidirectional: true,
                    alarms_enabled: false,
                },
            ],
            ..PersistedCalDavConfig::default()
        };

        // Same origin with changed metadata/paths preserves each extra account's password.
        let same_extra = SaveCalDavAccountArgs {
            id: " praca-łódź ".to_owned(),
            label: "Kalendarz żółć — ąćęłńóśźż (edytowany)".to_owned(),
            enabled: false,
            server_url: "https://PRACA.example.org:443/nowa-ścieżka/".to_owned(),
            username: "nowy@praca.example.org".to_owned(),
            password: None,
            clear_password: false,
            email_addresses: vec!["nowy@praca.example.org".to_owned()],
            calendar_url: "https://praca.example.org/dav/inny/".to_owned(),
            calendar_name: "Święta ąćęłńóśźż".to_owned(),
            task_list_url: String::new(),
            sync_tasks_bidirectional: true,
            alarms_enabled: false,
        };
        let same_fallback = SaveCalDavAccountArgs {
            id: "zadania-gdańsk".to_owned(),
            label: "Zadania żółć — Gdańsk".to_owned(),
            enabled: true,
            server_url: String::new(),
            username: "jan@zadania.example.org".to_owned(),
            password: Some(String::new()),
            clear_password: false,
            email_addresses: Vec::new(),
            calendar_url: String::new(),
            calendar_name: String::new(),
            task_list_url: "https://TASKS.example.org:443/dav/inne/".to_owned(),
            sync_tasks_bidirectional: true,
            alarms_enabled: true,
        };
        let merged = merge_caldav_config(
            &existing,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: existing.server_url.clone(),
                extra_accounts: Some(vec![same_extra, same_fallback]),
                ..SaveCalDavConfigArgs::default()
            },
        );
        assert_eq!(merged.extra_accounts.len(), 2);
        assert_eq!(merged.extra_accounts[0].password, "hasło-praca-żółć");
        assert_eq!(merged.extra_accounts[1].password, "hasło-zadania-ąę");

        // Extra-account connection test preserves password only for its own origin.
        assert_eq!(
            resolve_caldav_test_config(
                &existing,
                Some(SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: "https://PRACA.example.org:443/dav/".to_owned(),
                    username: "jan@praca.example.org".to_owned(),
                    password: None,
                    account_id: Some("praca-łódź".to_owned()),
                    ..SaveCalDavConfigArgs::default()
                }),
            )
            .password,
            "hasło-praca-żółć"
        );
        assert_eq!(
            resolve_caldav_test_config(
                &existing,
                Some(SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: "https://tasks.example.org".to_owned(),
                    username: "jan@zadania.example.org".to_owned(),
                    password: None,
                    account_id: Some("zadania-gdańsk".to_owned()),
                    ..SaveCalDavConfigArgs::default()
                }),
            )
            .password,
            "hasło-zadania-ąę"
        );

        // Changed origin, scheme, port, or malformed URL drops password on save AND test.
        for bad_or_moved in [
            "http://praca.example.org/dav/",
            "https://praca.example.org:8443/dav/",
            "https://praca.example.org.żółć.pl/dav/",
            "https://dom.example.org/dav/",
            "https://zly.example/dav/",
            "nie adres",
            "https://",
            "file:///etc/passwd",
            "ftp://praca.example.org/dav/",
            "javascript:alert(1)",
        ] {
            let moved_merge = merge_caldav_config(
                &existing,
                SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: existing.server_url.clone(),
                    extra_accounts: Some(vec![SaveCalDavAccountArgs {
                        id: "praca-łódź".to_owned(),
                        label: "Kalendarz żółć — ąćęłńóśźż".to_owned(),
                        server_url: bad_or_moved.to_owned(),
                        calendar_url: "https://praca.example.org/dav/cal/".to_owned(),
                        password: None,
                        ..SaveCalDavAccountArgs::default()
                    }]),
                    ..SaveCalDavConfigArgs::default()
                },
            );
            assert_eq!(
                moved_merge.extra_accounts[0].password, "",
                "merge must drop extra account password for {bad_or_moved:?}"
            );

            let moved_test = resolve_caldav_test_config(
                &existing,
                Some(SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: bad_or_moved.to_owned(),
                    calendar_url: "https://praca.example.org/dav/cal/".to_owned(),
                    password: None,
                    account_id: Some("praca-łódź".to_owned()),
                    ..SaveCalDavConfigArgs::default()
                }),
            );
            assert_eq!(
                moved_test.password, "",
                "test must omit extra account password for {bad_or_moved:?}"
            );
        }

        // Unknown account_id must never receive the primary account's password even on primary URL.
        assert_eq!(
            resolve_caldav_test_config(
                &existing,
                Some(SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: existing.server_url.clone(),
                    username: existing.username.clone(),
                    password: None,
                    account_id: Some("nieznane-konto".to_owned()),
                    ..SaveCalDavConfigArgs::default()
                }),
            )
            .password,
            ""
        );

        // Explicit new password works for extra account test & save; clear_password clears it.
        let new_pwd_test = resolve_caldav_test_config(
            &existing,
            Some(SaveCalDavConfigArgs {
                enabled: true,
                server_url: "https://nowa-praca.example.org/dav/".to_owned(),
                username: "jan@praca.example.org".to_owned(),
                password: Some("nowe-hasło-praca".to_owned()),
                account_id: Some("praca-łódź".to_owned()),
                ..SaveCalDavConfigArgs::default()
            }),
        );
        assert_eq!(new_pwd_test.password, "nowe-hasło-praca");

        let cleared_test = resolve_caldav_test_config(
            &existing,
            Some(SaveCalDavConfigArgs {
                enabled: true,
                server_url: "https://praca.example.org/dav/".to_owned(),
                password: Some("ignored".to_owned()),
                clear_password: true,
                account_id: Some("praca-łódź".to_owned()),
                ..SaveCalDavConfigArgs::default()
            }),
        );
        assert_eq!(cleared_test.password, "");

        // Connection test with blank server_url omits stored password even if calendar_url matches.
        assert_eq!(
            resolve_caldav_test_config(
                &existing,
                Some(SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: String::new(),
                    calendar_url: "https://praca.example.org/dav/cal/".to_owned(),
                    password: None,
                    account_id: Some("praca-łódź".to_owned()),
                    ..SaveCalDavConfigArgs::default()
                }),
            )
            .password,
            ""
        );

        // IPv6 host + port origin scoping works identically.
        let ipv6_existing = PersistedCalDavConfig {
            enabled: true,
            server_url: "https://[::1]:8443/dav/".to_owned(),
            password: "hasło-ipv6".to_owned(),
            ..PersistedCalDavConfig::default()
        };
        assert_eq!(
            merge_caldav_config(
                &ipv6_existing,
                SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: "https://[::1]:8443/inny/".to_owned(),
                    password: None,
                    ..SaveCalDavConfigArgs::default()
                },
            )
            .password,
            "hasło-ipv6"
        );
        assert_eq!(
            merge_caldav_config(
                &ipv6_existing,
                SaveCalDavConfigArgs {
                    enabled: true,
                    server_url: "https://[::1]:9443/dav/".to_owned(),
                    password: None,
                    ..SaveCalDavConfigArgs::default()
                },
            )
            .password,
            ""
        );
    }

    #[test]
    fn syncthing_merge_and_status_bind_api_key_to_origin() {
        struct RecordingSyncthingTransport {
            seen_api_keys: Rc<RefCell<Vec<(String, String)>>>,
        }

        impl HttpTransport for RecordingSyncthingTransport {
            fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
                let key = request
                    .headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("X-API-Key"))
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default();
                self.seen_api_keys
                    .borrow_mut()
                    .push((request.url.clone(), key));
                let body = if request.url.contains("/rest/system/connections") {
                    b"{\"connections\":{}}".to_vec()
                } else {
                    b"{\"state\":\"idle\",\"needBytes\":0,\"globalBytes\":100,\"errors\":0}"
                        .to_vec()
                };
                done(TransportResponse {
                    status: 200,
                    body,
                    ..TransportResponse::default()
                });
            }
        }

        // Case 1: Stored on default Syncthing daemon (either blank or explicit `http://127.0.0.1:8384`).
        for stored_default_url in ["", "http://127.0.0.1:8384"] {
            let existing = PersistedSyncthingConfig {
                api_url: stored_default_url.to_owned(),
                api_key: "klucz-st-żółć".to_owned(),
                folder_id: "brulion-1".to_owned(),
            };

            for same_url in [
                "",
                "   ",
                "http://127.0.0.1:8384",
                "http://127.0.0.1:8384/",
                "HTTP://127.0.0.1:8384/rest/",
            ] {
                for input_key in [None, Some("   ".to_owned())] {
                    let args = SaveSyncthingConfigArgs {
                        api_url: same_url.to_owned(),
                        api_key: input_key,
                        clear_api_key: false,
                        folder_id: "folder-żółć".to_owned(),
                    };
                    let merged = merge_syncthing_config(&existing, args.clone());
                    assert_eq!(
                        merged.api_key, "klucz-st-żółć",
                        "merge must keep api_key for {stored_default_url:?} -> {same_url:?}"
                    );
                    assert_eq!(merged.folder_id, "folder-żółć");

                    let status_cfg = resolve_syncthing_status_config(&existing, Some(args));
                    assert_eq!(
                        status_cfg.api_key, "klucz-st-żółć",
                        "status must keep api_key for {stored_default_url:?} -> {same_url:?}"
                    );
                }
            }
            assert_eq!(
                resolve_syncthing_status_config(&existing, None).api_key,
                "klucz-st-żółć"
            );

            for diff_url in [
                "https://127.0.0.1:8384",
                "http://127.0.0.1:9384",
                "http://localhost:8384",
                "http://nas.local:8384",
                "https://st.łąka.example:8443",
                "127.0.0.1:8384",
                "nie adres",
                "http://",
                "file:///etc/passwd",
                "ftp://127.0.0.1:8384",
                "javascript:alert(1)",
            ] {
                for input_key in [None, Some("   ".to_owned())] {
                    let args = SaveSyncthingConfigArgs {
                        api_url: diff_url.to_owned(),
                        api_key: input_key,
                        clear_api_key: false,
                        folder_id: "folder-żółć".to_owned(),
                    };
                    let merged = merge_syncthing_config(&existing, args.clone());
                    assert_eq!(
                        merged.api_key, "",
                        "merge must drop api_key for {stored_default_url:?} -> {diff_url:?}"
                    );

                    let status_cfg = resolve_syncthing_status_config(&existing, Some(args));
                    assert_eq!(
                        status_cfg.api_key, "",
                        "status must omit api_key for {stored_default_url:?} -> {diff_url:?}"
                    );
                }
            }
        }

        // Case 2: Stored on a custom HTTPS Syncthing server (`https://st.łąka.example:8443`).
        let custom = PersistedSyncthingConfig {
            api_url: "https://st.łąka.example:8443/gui/".to_owned(),
            api_key: "klucz-zdalny-ąćę".to_owned(),
            folder_id: "notatki".to_owned(),
        };
        for same_custom in [
            "https://st.łąka.example:8443",
            "https://ST.łąka.example:8443/inna/ścieżka/",
        ] {
            let args = SaveSyncthingConfigArgs {
                api_url: same_custom.to_owned(),
                api_key: None,
                clear_api_key: false,
                folder_id: "folder-żółć".to_owned(),
            };
            assert_eq!(
                merge_syncthing_config(&custom, args.clone()).api_key,
                "klucz-zdalny-ąćę"
            );
            assert_eq!(
                resolve_syncthing_status_config(&custom, Some(args)).api_key,
                "klucz-zdalny-ąćę"
            );
        }
        // Blank `api_url` resolves to `http://127.0.0.1:8384`, which differs from custom origin!
        for moved_custom in [
            "",
            "http://127.0.0.1:8384",
            "http://st.łąka.example:8443",
            "https://st.łąka.example:9443",
            "https://st.łąka.example.żółć.pl:8443",
            "nie adres",
            "file:///etc/passwd",
        ] {
            let args = SaveSyncthingConfigArgs {
                api_url: moved_custom.to_owned(),
                api_key: None,
                clear_api_key: false,
                folder_id: "folder-żółć".to_owned(),
            };
            assert_eq!(
                merge_syncthing_config(&custom, args.clone()).api_key,
                "",
                "merge must drop custom api_key for {moved_custom:?}"
            );
            assert_eq!(
                resolve_syncthing_status_config(&custom, Some(args)).api_key,
                "",
                "status must omit custom api_key for {moved_custom:?}"
            );
        }

        // Verify wire-level `X-API-Key` header is empty on unsaved different-origin status probe.
        let seen = Rc::new(RefCell::new(Vec::new()));
        let transport: Rc<dyn HttpTransport> = Rc::new(RecordingSyncthingTransport {
            seen_api_keys: Rc::clone(&seen),
        });
        let lp = SyncEventLoop::new();
        let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
        let unsaved_moved_cfg = resolve_syncthing_status_config(
            &custom,
            Some(SaveSyncthingConfigArgs {
                api_url: "https://evil.example.net:8384".to_owned(),
                api_key: None,
                clear_api_key: false,
                folder_id: "folder-żółć".to_owned(),
            }),
        );
        let _ = query_syncthing_status_with_transport(
            &unsaved_moved_cfg,
            None,
            Rc::clone(&transport),
            &lp,
            &counts,
        );
        assert!(
            !seen.borrow().is_empty(),
            "expected Syncthing probe HTTP requests"
        );
        for (url, sent_key) in seen.borrow().iter() {
            assert!(
                url.starts_with("https://evil.example.net:8384/"),
                "unexpected request URL {url}"
            );
            assert_eq!(
                sent_key, "",
                "X-API-Key must not be leaked to unsaved server {url}"
            );
        }

        // Explicit replacement key and `clear_api_key` work as expected.
        let replaced = SaveSyncthingConfigArgs {
            api_url: "https://nowy.żółć.example:8384".to_owned(),
            api_key: Some("  nowy-klucz-żółć  ".to_owned()),
            clear_api_key: false,
            folder_id: "folder-żółć".to_owned(),
        };
        assert_eq!(
            merge_syncthing_config(&custom, replaced.clone()).api_key,
            "nowy-klucz-żółć"
        );
        assert_eq!(
            resolve_syncthing_status_config(&custom, Some(replaced)).api_key,
            "nowy-klucz-żółć"
        );

        let cleared = SaveSyncthingConfigArgs {
            api_url: custom.api_url.clone(),
            api_key: Some("ignored".to_owned()),
            clear_api_key: true,
            folder_id: "folder-żółć".to_owned(),
        };
        assert_eq!(merge_syncthing_config(&custom, cleared.clone()).api_key, "");
        assert_eq!(
            resolve_syncthing_status_config(&custom, Some(cleared)).api_key,
            ""
        );

        // Malformed stored `existing` must never preserve or send `api_key`.
        for bad in [
            "nie adres",
            "127.0.0.1:8384",
            "file:///etc/passwd",
            "ftp://127.0.0.1:8384",
        ] {
            let malformed = PersistedSyncthingConfig {
                api_url: bad.to_owned(),
                api_key: "wyciek-klucza".to_owned(),
                folder_id: "brulion-1".to_owned(),
            };
            let same_bad = SaveSyncthingConfigArgs {
                api_url: bad.to_owned(),
                api_key: None,
                clear_api_key: false,
                folder_id: "brulion-1".to_owned(),
            };
            assert_eq!(
                merge_syncthing_config(&malformed, same_bad.clone()).api_key,
                "",
                "malformed stored api_url {bad:?} must not keep api_key on merge"
            );
            assert_eq!(
                resolve_syncthing_status_config(&malformed, Some(same_bad)).api_key,
                "",
                "malformed stored api_url {bad:?} must not send api_key on draft status"
            );
            assert_eq!(
                resolve_syncthing_status_config(&malformed, None).api_key,
                "",
                "malformed stored api_url {bad:?} must not send api_key on saved status"
            );
        }
    }

    #[test]
    fn github_sync_now_records_sync_version_history_without_watcher() {
        use std::collections::BTreeMap;
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream};
        use std::sync::atomic::AtomicBool;
        use std::thread;

        use brulion_app_shell::{HistoryListResult, HistoryReadResult, PlatformKind};
        use brulion_github::gitobjects::blob_sha;
        use brulion_vault::History;
        use serde_json::json;

        struct MockRepoState {
            head_commit: String,
            commits: HashMap<String, String>,
            trees: HashMap<String, Vec<(String, String, usize)>>,
            blobs: HashMap<String, Vec<u8>>,
        }

        impl MockRepoState {
            fn new() -> Self {
                Self {
                    head_commit: String::new(),
                    commits: HashMap::new(),
                    trees: HashMap::new(),
                    blobs: HashMap::new(),
                }
            }

            fn publish_commit(
                &mut self,
                commit_sha: &str,
                tree_sha: &str,
                files: BTreeMap<&str, &[u8]>,
            ) {
                let mut entries = Vec::with_capacity(files.len());
                for (path, bytes) in files {
                    let sha = blob_sha(bytes);
                    self.blobs
                        .entry(sha.clone())
                        .or_insert_with(|| bytes.to_vec());
                    entries.push((path.to_owned(), sha, bytes.len()));
                }
                self.trees.insert(tree_sha.to_owned(), entries);
                self.commits
                    .insert(commit_sha.to_owned(), tree_sha.to_owned());
                self.head_commit = commit_sha.to_owned();
            }
        }

        struct MockForgejoServer {
            url: String,
            addr: std::net::SocketAddr,
            state: Arc<Mutex<MockRepoState>>,
            stop: Arc<AtomicBool>,
            handle: Option<thread::JoinHandle<()>>,
        }

        impl MockForgejoServer {
            fn start(initial: MockRepoState) -> Self {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let addr = listener.local_addr().unwrap();
                let url = format!("http://127.0.0.1:{}", addr.port());
                let state = Arc::new(Mutex::new(initial));
                let stop = Arc::new(AtomicBool::new(false));
                let state_bg = Arc::clone(&state);
                let stop_bg = Arc::clone(&stop);

                let handle = thread::spawn(move || {
                    for incoming in listener.incoming() {
                        if stop_bg.load(Ordering::Acquire) {
                            break;
                        }
                        let Ok(mut stream) = incoming else {
                            continue;
                        };
                        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                        let mut buf = [0u8; 8192];
                        let Ok(n) = stream.read(&mut buf) else {
                            continue;
                        };
                        if n == 0 {
                            continue;
                        }
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let first_line = req.lines().next().unwrap_or("");
                        let raw_target = first_line.split_whitespace().nth(1).unwrap_or("");
                        let path = raw_target.split('?').next().unwrap_or("");

                        let (status, body) = {
                            let repo = state_bg.lock().unwrap_or_else(|e| e.into_inner());
                            let prefix = "/api/v1/repos/jan/notes";
                            if path == format!("{prefix}/branches/main") {
                                (
                                    "200 OK",
                                    json!({ "commit": { "id": repo.head_commit } }).to_string(),
                                )
                            } else if let Some(commit_id) =
                                path.strip_prefix(&format!("{prefix}/git/commits/"))
                            {
                                match repo.commits.get(commit_id) {
                                    Some(tree_sha) => (
                                        "200 OK",
                                        json!({ "commit": { "tree": { "sha": tree_sha } } })
                                            .to_string(),
                                    ),
                                    None => (
                                        "404 Not Found",
                                        json!({ "message": "commit" }).to_string(),
                                    ),
                                }
                            } else if let Some(tree_sha) =
                                path.strip_prefix(&format!("{prefix}/git/trees/"))
                            {
                                match repo.trees.get(tree_sha) {
                                    Some(entries) => {
                                        let items: Vec<_> = entries
                                            .iter()
                                            .map(|(p, sha, size)| {
                                                json!({
                                                    "path": p,
                                                    "mode": "100644",
                                                    "type": "blob",
                                                    "sha": sha,
                                                    "size": size,
                                                })
                                            })
                                            .collect();
                                        (
                                            "200 OK",
                                            json!({
                                                "sha": tree_sha,
                                                "truncated": false,
                                                "tree": items,
                                            })
                                            .to_string(),
                                        )
                                    }
                                    None => {
                                        ("404 Not Found", json!({ "message": "tree" }).to_string())
                                    }
                                }
                            } else if let Some(sha) =
                                path.strip_prefix(&format!("{prefix}/git/blobs/"))
                            {
                                match repo.blobs.get(sha) {
                                    Some(bytes) => (
                                        "200 OK",
                                        json!({
                                            "sha": sha,
                                            "content": brulion_qt::base64::encode(bytes),
                                            "encoding": "base64",
                                        })
                                        .to_string(),
                                    ),
                                    None => {
                                        ("404 Not Found", json!({ "message": "blob" }).to_string())
                                    }
                                }
                            } else {
                                ("404 Not Found", json!({ "message": path }).to_string())
                            }
                        };

                        let resp = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    }
                });

                Self {
                    url,
                    addr,
                    state,
                    stop,
                    handle: Some(handle),
                }
            }
        }

        impl Drop for MockForgejoServer {
            fn drop(&mut self) {
                self.stop.store(true, Ordering::Release);
                let _ = TcpStream::connect(self.addr);
                if let Some(handle) = self.handle.take() {
                    let _ = handle.join();
                }
            }
        }

        for platform in [PlatformKind::Linux, PlatformKind::Android] {
            let tmp = tempfile::tempdir().unwrap();
            let vault_dir = tmp.path().join("Notatnik zażółć");
            let state_path = tmp.path().join("config").join("shell-state.json");
            let docs_dir = tmp.path().join("docs");
            let shared_app_data = tmp.path().join("shared-app-data");
            let android_app_data = tmp.path().join("android-private-data");
            fs::create_dir_all(&vault_dir).unwrap();
            fs::create_dir_all(state_path.parent().unwrap()).unwrap();

            let replaced_page = "Zażółć gęślą.md";
            let replaced_original = "# Stara treść\nPierwszy wiersz: żółw\nDrugi wiersz: źdźbło\n";
            let replaced_remote = "# Jedna linia\n";

            let merged_page = "Wspólna ąę.md";
            let merged_base =
                "Wiersz 1: początkowy\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: koniec\n";
            let merged_local =
                "Wiersz 1: zmiana lokalna żółć\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: koniec\n";
            let merged_remote =
                "Wiersz 1: początkowy\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: zmiana zdalna gęś\n";
            let merged_expected = "Wiersz 1: zmiana lokalna żółć\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: zmiana zdalna gęś\n";

            let untouched_page = "Niezmieniona śńź.md";
            let untouched_text = "# Bez zmian\nTreść zostaje taka sama.\n";

            fs::write(vault_dir.join(replaced_page), replaced_original).unwrap();
            fs::write(vault_dir.join(merged_page), merged_base).unwrap();
            fs::write(vault_dir.join(untouched_page), untouched_text).unwrap();

            let mut repo = MockRepoState::new();
            let commit1 = "1111111111111111111111111111111111111111";
            let tree1 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
            repo.publish_commit(
                commit1,
                tree1,
                BTreeMap::from([
                    (replaced_page, replaced_original.as_bytes()),
                    (merged_page, merged_base.as_bytes()),
                    (untouched_page, untouched_text.as_bytes()),
                ]),
            );
            let server = MockForgejoServer::start(repo);

            let shared_str = shared_app_data.to_string_lossy().into_owned();
            let device_state = crate::backend::device_state_config_for_platform(
                platform,
                &shared_str,
                Some(&android_app_data),
            );
            assert!(device_state.is_some());

            let backend = AppBackend::with_persisted_and_legacy(
                Some(state_path.clone()),
                crate::paths::load_vault_state(&state_path),
                Some(vault_dir.clone()),
                Some(docs_dir),
                None,
                device_state,
            );

            let expected_base = match platform {
                PlatformKind::Android => &android_app_data,
                _ => &shared_app_data,
            };
            let device_state_dir = backend
                .device_state_dir()
                .expect("open vault must have device_state_dir")
                .to_owned();
            assert!(
                Path::new(&device_state_dir).starts_with(expected_base),
                "platform {platform:?}: device_state_dir {device_state_dir} must live under {}",
                expected_base.display()
            );

            let mut integrations = IntegrationsState::with_state_path(Some(state_path));
            integrations
                .set_github_config(PersistedGitHubConfig {
                    host_kind: GitHostKind::Forgejo,
                    api_base_url: server.url.clone(),
                    owner: "jan".to_owned(),
                    repo: "notes".to_owned(),
                    branch: "main".to_owned(),
                    token: "test-token".to_owned(),
                    ..PersistedGitHubConfig::default()
                })
                .unwrap();

            let app = tauri::test::mock_app();
            app.manage(Mutex::new(backend));
            app.manage(Mutex::new(integrations));
            let handle = app.handle().clone();

            let run_pass = || {
                tauri::async_runtime::block_on(github_sync_now(
                    handle.clone(),
                    GitHubSyncMode::Pull,
                    None,
                ))
                .expect("github_sync_now")
            };
            let list_history = |page_id: &str| -> HistoryListResult {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                serde_json::from_value(
                    backend
                        .dispatch("history.list", json!({ "pageId": page_id }))
                        .expect("history.list"),
                )
                .expect("HistoryListResult")
            };
            let read_history = |page_id: &str, snapshot_id: &str| -> HistoryReadResult {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                serde_json::from_value(
                    backend
                        .dispatch(
                            "history.read",
                            json!({ "pageId": page_id, "snapshotId": snapshot_id }),
                        )
                        .expect("history.read"),
                )
                .expect("HistoryReadResult")
            };

            // Pass 1: initial pull matching local files establishes the common base.
            let run1 = run_pass();
            assert!(
                run1.ok,
                "platform {platform:?} run1 failed: {}",
                run1.message
            );
            assert!(list_history(replaced_page).entries.is_empty());
            assert!(list_history(merged_page).entries.is_empty());
            assert!(list_history(untouched_page).entries.is_empty());

            // Pass 2: unchanged pull adds no versions.
            let run2 = run_pass();
            assert!(
                run2.ok,
                "platform {platform:?} run2 failed: {}",
                run2.message
            );
            assert_eq!(run2.pulled_files, 0);
            assert!(list_history(replaced_page).entries.is_empty());
            assert!(list_history(merged_page).entries.is_empty());
            assert!(list_history(untouched_page).entries.is_empty());

            // Pass 3: remote replaces one Polish-named page; both sides edit another page on
            // non-overlapping lines so GitHub pull performs a 3-way merge.
            {
                let mut repo = server.state.lock().unwrap_or_else(|e| e.into_inner());
                let commit2 = "2222222222222222222222222222222222222222";
                let tree2 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
                repo.publish_commit(
                    commit2,
                    tree2,
                    BTreeMap::from([
                        (replaced_page, replaced_remote.as_bytes()),
                        (merged_page, merged_remote.as_bytes()),
                        (untouched_page, untouched_text.as_bytes()),
                    ]),
                );
            }
            fs::write(vault_dir.join(merged_page), merged_local).unwrap();

            let run3 = run_pass();
            assert!(
                run3.ok,
                "platform {platform:?} run3 failed: {}",
                run3.message
            );
            assert!(
                run3.conflicts.is_empty(),
                "unexpected conflicts: {:?}",
                run3.conflicts
            );
            assert!(
                run3.pulled_files >= 2,
                "expected download + merge, got pulled_files={}",
                run3.pulled_files
            );
            assert_eq!(
                fs::read_to_string(vault_dir.join(replaced_page)).unwrap(),
                replaced_remote
            );
            assert_eq!(
                fs::read_to_string(vault_dir.join(merged_page)).unwrap(),
                merged_expected
            );

            // Both overwritten texts must be recorded with reason "sync" immediately (no watcher).
            let replaced_hist = list_history(replaced_page);
            assert_eq!(
                replaced_hist.entries.len(),
                1,
                "platform {platform:?}: expected 1 version for {replaced_page}, got {:?}",
                replaced_hist.entries
            );
            assert_eq!(replaced_hist.entries[0].reason, "sync");
            let replaced_snapshot = read_history(replaced_page, &replaced_hist.entries[0].id);
            assert_eq!(replaced_snapshot.content, replaced_original);

            let merged_hist = list_history(merged_page);
            assert_eq!(
                merged_hist.entries.len(),
                1,
                "platform {platform:?}: expected 1 version for {merged_page}, got {:?}",
                merged_hist.entries
            );
            assert_eq!(merged_hist.entries[0].reason, "sync");
            let merged_snapshot = read_history(merged_page, &merged_hist.entries[0].id);
            assert_eq!(merged_snapshot.content, merged_local);

            assert!(list_history(untouched_page).entries.is_empty());

            // Also verify directly on disk in the device state folder.
            let disk_history = History::new(
                Arc::new(StdFs::new()),
                Arc::new(SystemClock),
                &format!("{device_state_dir}/history"),
            );
            assert_eq!(disk_history.list(replaced_page).len(), 1);
            assert_eq!(disk_history.list(merged_page).len(), 1);
            assert!(disk_history.list(untouched_page).is_empty());

            // Pass 4: unchanged pull after download/merge adds no new versions.
            let run4 = run_pass();
            assert!(
                run4.ok,
                "platform {platform:?} run4 failed: {}",
                run4.message
            );
            assert_eq!(run4.pulled_files, 0);
            assert_eq!(list_history(replaced_page).entries.len(), 1);
            assert_eq!(list_history(merged_page).entries.len(), 1);
            assert!(list_history(untouched_page).entries.is_empty());

            // History stays strictly outside the notebook folder.
            assert!(!vault_dir.join(".brulion/state").exists());
            assert!(!vault_dir.join("history").exists());
        }
    }
}
