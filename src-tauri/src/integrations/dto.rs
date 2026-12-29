//! Public IPC DTOs for GitHub, CalDAV, and Syncthing integrations (secrets redacted).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::paths::{
    GitHostKind, PersistedCalDavAccount, PersistedCalDavConfig, PersistedGitHubConfig,
    PersistedSyncthingConfig,
};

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
